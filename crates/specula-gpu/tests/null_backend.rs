//! Cross-OS contract test suite for `Gpu::new_null` (`backend/null.rs`).
//!
//! Runs with zero OS or graphics-driver FFI on Windows, Linux, and macOS, exercising the real
//! CPU pipeline (`check_frame`, frustum culling/instancing, shadow planning, `prepare_frame`,
//! `declare_frame`, `RenderGraph::compile` hazard validator, streaming, targets, async readback,
//! fault injection, custom shader hot-reload/rollback, and `Material::Hair`).

mod common;

use common::{look_at_rh, mul, perspective_vk, translation, IDENTITY};
use specula_gpu::{
    BackendKind, BackgroundFault, BloomSettings, CustomShaderKind, Decal, DrawItem, Effects, Environment, ErrorReason,
    FogSettings, FrameDesc, FramePath, Gpu, GpuOptions, GradingSettings, HairStyle, IdKind, Limit, Material,
    MaterialExt, MaterialTextures, MeshId, MeshStreams, OverlayQuad, Particle, ParticleMaterial, PointLight,
    ShaderTarget, ShadowSettings, SkinVertex, SkySettings, SsaoSettings, Surface, TextureFormat,
    TextureSampler, Validation, Vertex, WaterStyle, MAX_ID_OCCLUDERS, MAX_POINT_LIGHTS,
};
use specula_shader::resolve::{DirLoader, EmptyLoader};
use specula_shader::{compile_source, CompileOptions};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::ptr;
use std::time::Instant;

fn unit_triangle() -> ([Vertex; 3], [u32; 3]) {
    let verts = [
        Vertex::new([-0.5, -0.5, 0.0], [0.0, 0.0, 1.0]),
        Vertex::new([0.5, -0.5, 0.0], [0.0, 0.0, 1.0]),
        Vertex::new([0.0, 0.5, 0.0], [0.0, 0.0, 1.0]),
    ];
    (verts, [0, 1, 2])
}

fn camera_vp(aspect: f32) -> [f32; 16] {
    let view = look_at_rh([0.0, 0.0, 3.0], [0.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
    let proj = perspective_vk(60f32.to_radians(), aspect, 0.1, 100.0);
    mul(&proj, &view)
}

fn identity() -> [f32; 16] {
    IDENTITY
}

fn shaders_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("shaders")
}

#[test]
fn null_system_info_and_lifecycle() {
    let mut gpu = Gpu::new_null(&GpuOptions { validation: Validation::On, ..Default::default() }).unwrap();
    assert_eq!(gpu.backend_kind(), BackendKind::Null);
    assert_eq!(gpu.shader_target(), ShaderTarget::Null);
    assert!(gpu.validation_enabled());
    assert!(gpu.last_null_trace().is_none());
    assert!(gpu.last_graph().is_none());

    let info = gpu.system_info();
    assert_eq!(info.gpu_backend, "null");
    assert_eq!(info.shader_target, "null");
    assert_eq!(info.adapter_name, "Specula Null Backend");
    let json = info.to_json().to_string();
    assert!(json.contains("\"gpu_backend\":\"null\""), "{json}");
    assert!(json.contains("\"shader_target\":\"null\""), "{json}");

    assert!(gpu.take_validation_messages().is_empty());
    assert!(gpu.close().is_empty());
}

#[test]
fn null_culling_instancing_hair_and_warm_graph_reuse() {
    let mut gpu = Gpu::new_null(&GpuOptions::default()).unwrap();
    let (verts, idx) = unit_triangle();
    let uvs = [[0.0, 0.0], [1.0, 0.0], [0.5, 1.0]];
    let mesh = gpu
        .upload_mesh_with(&verts, &idx, &MeshStreams { uvs: Some(&uvs), ..Default::default() })
        .unwrap();
    let tex = gpu
        .upload_texture(2, 2, TextureFormat::Rgba8Srgb, &[255u8; 16])
        .unwrap();
    let target = gpu.create_target(128, 64).unwrap();

    // Two identical visible Lit draws merge into one instanced batch; one Hair draw uses
    // Material::Hair + HairStyle; one off-frustum draw is culled.
    let far_behind = translation([0.0, 0.0, 50.0]);
    let mut hair_surface = Surface {
        ext: MaterialExt::Hair(HairStyle::preset("auburn").unwrap()),
        ..Surface::default()
    };
    hair_surface.textures = MaterialTextures { base_color: Some(tex), alpha_cutoff: 0.4, ..Default::default() };

    let draws = [
        DrawItem::new(mesh, identity(), [0.8, 0.2, 0.2, 1.0]),
        DrawItem::new(mesh, translation([0.2, 0.0, 0.0]), [0.2, 0.8, 0.2, 1.0]),
        DrawItem {
            mesh,
            model: translation([-0.2, 0.0, 0.0]),
            color: [1.0, 0.9, 0.8, 1.0],
            material: Material::Hair,
            surface: hair_surface,
            skin: None,
            bounds: None,
        },
        DrawItem::new(mesh, far_behind, [1.0; 4]),
    ];

    let frame = FrameDesc {
        view_proj: camera_vp(2.0),
        clear_color: [0.1, 0.2, 0.3, 1.0],
        draws: &draws,
        ..Default::default()
    };

    gpu.render(target, &frame).unwrap();
    let t1 = gpu.last_null_trace().expect("trace after render");
    assert!(t1.recompiled, "first render compiles the graph");
    assert_eq!(t1.culled, 1, "behind-camera draw must be culled");
    assert_eq!(t1.draws, 2, "2 Lit draws merge into 1 batch + 1 Hair batch");
    assert_eq!(t1.instances, 3, "2 Lit + 1 Hair visible");
    assert_eq!(t1.hair_draws, 1, "one visible Material::Hair draw");
    assert_eq!(t1.triangles, 3);
    assert!(t1.passes.contains(&"scene"), "{:?}", t1.passes);
    assert!(gpu.last_graph().is_some());

    // Identical second frame reuses the compiled graph without recompiling.
    gpu.render(target, &frame).unwrap();
    let t2 = gpu.last_null_trace().expect("trace after second render");
    assert!(!t2.recompiled, "warm second frame must not recompile render graph");
    assert_eq!(t2.barriers, t1.barriers);

    // Readback returns deterministic RGBA8 bytes of the target dimensions.
    let rgba = gpu.read_rgba8(target).unwrap();
    assert_eq!(rgba.len(), 128 * 64 * 4);
}

#[test]
fn null_full_post_shadow_ssao_water_effects_topology() {
    let mut gpu = Gpu::new_null(&GpuOptions::default()).unwrap();
    gpu.prepare_terrain_pipelines().unwrap();
    let (verts, idx) = unit_triangle();
    let mesh = gpu.upload_mesh(&verts, &idx).unwrap();
    let tex = gpu.upload_texture(4, 4, TextureFormat::Rgba8Srgb, &[255u8; 64]).unwrap();
    let target = gpu.create_target(128, 128).unwrap();

    let draws = [
        DrawItem::new(mesh, identity(), [0.7, 0.7, 0.7, 1.0]),
        DrawItem {
            mesh,
            model: identity(),
            color: [0.2, 0.5, 0.8, 0.8],
            material: Material::Water,
            surface: Surface { ext: MaterialExt::Water(WaterStyle::default()), ..Surface::default() },
            skin: None,
            bounds: None,
        },
        DrawItem {
            mesh,
            model: translation([0.0, 0.0, 0.5]),
            color: [0.9, 0.9, 1.0, 0.5],
            material: Material::Glass,
            surface: Surface::default(),
            skin: None,
            bounds: None,
        },
        DrawItem {
            mesh,
            model: translation([0.1, 0.0, 0.0]),
            color: [0.6, 0.4, 0.2, 1.0],
            material: Material::Hair,
            surface: Surface { ext: MaterialExt::Hair(HairStyle::default()), ..Surface::default() },
            skin: None,
            bounds: None,
        },
    ];
    let p_mats = [ParticleMaterial { texture: Some(tex), ..Default::default() }];
    let particles = [Particle {
        position: [0.0, 0.0, 0.0],
        size: 0.2,
        rotation: 0.0,
        color: [1.0, 1.0, 1.0, 0.5],
        stretch: [0.0; 3],
        additive: 0.0,
        material: 0,
        frame: 0,
        facing: [0.0; 3],
        capsule: false,
    }];
    let decals = [Decal {
        model: identity(),
        albedo: Some(tex),
        color: [1.0; 4],
        ..Default::default()
    }];
    let overlay = [OverlayQuad::solid([4.0, 4.0, 20.0, 10.0], [1.0, 0.0, 0.0, 0.5])];

    let env = Environment {
        tonemap: true,
        fxaa: true,
        shadow: ShadowSettings { enabled: true, cascades: 2, resolution: 512, ..Default::default() },
        bloom: BloomSettings { enabled: true, levels: 3, ..Default::default() },
        sky: SkySettings { enabled: true, ..Default::default() },
        fog: FogSettings { enabled: true, ..Default::default() },
        grading: GradingSettings { enabled: true, contrast: 1.15, ..Default::default() },
        ssao: SsaoSettings { enabled: true, ..Default::default() },
        ..Default::default()
    };

    // Prewarm predicts and realizes transients before the first render.
    assert!(gpu.prewarm_target(target, &env, false, None, Instant::now()).unwrap());
    assert_eq!(gpu.target_images_missing(target), 0);

    let frame = FrameDesc {
        view_proj: camera_vp(1.0),
        draws: &draws,
        environment: env,
        overlay: &overlay,
        effects: Effects { particles: &particles, materials: &p_mats, decals: &decals },
        ..Default::default()
    };

    gpu.render(target, &frame).unwrap();
    let trace = gpu.last_null_trace().unwrap();
    assert!(trace.passes.contains(&"shadow"), "{:?}", trace.passes);
    assert!(trace.passes.contains(&"scene"), "{:?}", trace.passes);
    assert!(trace.passes.contains(&"ssao"), "{:?}", trace.passes);
    assert!(trace.passes.contains(&"water"), "{:?}", trace.passes);
    assert!(trace.passes.contains(&"decals"), "{:?}", trace.passes);
    assert!(trace.passes.contains(&"scene_blend"), "{:?}", trace.passes);
    assert!(trace.passes.contains(&"particles"), "{:?}", trace.passes);
    assert!(trace.passes.contains(&"post_tonemap"), "{:?}", trace.passes);
    assert!(trace.passes.contains(&"post_fxaa"), "{:?}", trace.passes);
    assert!(trace.passes.contains(&"overlay"), "{:?}", trace.passes);
    assert!(trace.barriers > 0);
    assert!(trace.transients > 0);
    assert_eq!(trace.shadow_cascades, 2);
    assert_eq!(trace.hair_draws, 1);

    let stats = gpu.last_frame_stats_of(FramePath::Offscreen).unwrap();
    assert_eq!(stats.draws.overlay_quads, 1);
    assert_eq!(stats.draws.particles, 1);
    assert_eq!(stats.draws.decals, 1);
    assert!(stats.draws.shadow_instances >= 2, "Lit + Hair both cast shadows");
}

#[test]
fn null_streaming_uploads_retire_and_flush() {
    let mut gpu = Gpu::new_null(&GpuOptions::default()).unwrap();
    let (verts, idx) = unit_triangle();
    assert!(gpu.upload_slot_free());
    assert!(!gpu.mesh_growing());

    let (free0, total0, _) = gpu.mesh_space();
    assert!(gpu.mesh_fits(1024));
    let m = gpu.queue_mesh(&verts, &idx, &MeshStreams::default()).unwrap();
    let t = gpu.queue_texture(2, 2, TextureFormat::Rgba8Srgb, &[255u8; 16]).unwrap();
    let mip0 = [255u8; 16];
    let mip1 = [255u8; 4];
    let tm = gpu
        .queue_texture_levels(2, 2, TextureFormat::Rgba8Unorm, &[&mip0, &mip1], TextureSampler::default())
        .unwrap();
    assert!(gpu.has_texture(t));
    assert!(gpu.has_texture(tm));

    gpu.flush_uploads().unwrap();
    let st = gpu.upload_stats();
    assert_eq!(st.batches, 1);
    assert!(st.bytes > 0);
    assert_eq!(st.freed, 0);

    gpu.retire_mesh(m);
    gpu.retire_texture(t);
    gpu.retire_texture(tm);
    assert!(!gpu.has_texture(t));
    gpu.flush_uploads().unwrap();
    assert_eq!(gpu.upload_stats().freed, 3);

    gpu.grow_mesh_space().unwrap();
    let (free1, total1, _) = gpu.mesh_space();
    assert!(total1 > total0 && free1 > free0);
}

#[test]
fn null_async_readback_ids_and_fault_injection() {
    let mut gpu = Gpu::new_null(&GpuOptions::default()).unwrap();
    let (verts, idx) = unit_triangle();
    let mesh = gpu.upload_mesh(&verts, &idx).unwrap();
    let target = gpu.create_target(32, 32).unwrap();

    // Reading before render errors cleanly.
    assert!(gpu.read_rgba8(target).is_err());

    let draws = [DrawItem::new(mesh, identity(), [0.5, 0.5, 0.5, 1.0])];
    let frame = FrameDesc { view_proj: camera_vp(1.0), draws: &draws, ..Default::default() };

    // Async render with IDs: pending until settled.
    gpu.render_async(target, &frame, Some((&[7], &[]))).unwrap();
    assert!(gpu.offscreen_pending());
    assert_eq!(gpu.offscreen_pending_target(), Some(target));
    assert!(gpu.read_landed(target).unwrap().is_none());
    assert!(gpu.id_coverage(target, 8).is_err());
    assert_eq!(gpu.readbacks().gpu_copies, 1);

    assert!(gpu.settle_offscreen(true).unwrap());
    assert!(!gpu.offscreen_pending());
    let (pixels, ids) = gpu.read_landed(target).unwrap().expect("landed after settle");
    assert_eq!(pixels.len(), 32 * 32 * 4);
    assert_eq!((ids.width, ids.height), (32, 32));
    assert!(ids.ids.contains(&7));

    let cov = gpu.id_coverage(target, 8).unwrap();
    assert!(cov.per_id[6].opaque_pixels > 0);
    assert_eq!(cov.per_id[6].rasterized, Some(true));
    let sub = gpu.read_ids_rect(target, [10, 10, 22, 22]).unwrap();
    assert_eq!((sub.width, sub.height), (12, 12));
    assert_eq!(gpu.last_colour_draws().0, vec![0]);

    // debug_skip_colour_draws skips matching mesh draws in last_colour_draws.
    gpu.debug_skip_colour_draws(&[0]);
    gpu.render_with_ids(target, &frame, &[7]).unwrap();
    assert!(gpu.last_colour_draws().0.is_empty());
    gpu.debug_skip_colour_draws(&[]);

    // Timings-only async render does not copy back until read_rgba8.
    let copies_before = gpu.readbacks().gpu_copies;
    gpu.render_async_timings(target, &frame).unwrap();
    assert_eq!(gpu.readbacks().gpu_copies, copies_before);
    assert!(gpu.settle_offscreen(true).unwrap());
    assert!(gpu.read_landed(target).is_err());
    let _ = gpu.read_rgba8(target).unwrap();
    assert_eq!(gpu.readbacks().gpu_copies, copies_before + 1);

    // Fault injection surfaces device_lost() on settle.
    gpu.inject_offscreen_fault();
    gpu.render_async(target, &frame, None).unwrap();
    let err = gpu.settle_offscreen(true).unwrap_err();
    assert!(err.device_lost(), "expected device_lost(), got {err}");
    assert!(!gpu.offscreen_pending());
}

#[test]
fn null_window_present_and_variants_fault_retry() {
    let mut gpu = Gpu::new_null(&GpuOptions::default()).unwrap();
    let frame = FrameDesc { view_proj: camera_vp(16.0 / 9.0), ..Default::default() };

    assert!(gpu.present(&frame).is_err(), "present before attach fails");
    gpu.attach_window(ptr::null_mut(), ptr::null_mut(), 160, 90).unwrap();
    gpu.present(&frame).unwrap();
    let trace = gpu.last_null_trace().unwrap();
    assert!(trace.passes.contains(&"scene"));
    assert!(trace.passes.contains(&"flash_state"));
    assert_eq!(gpu.last_window_timing().0, 1);
    assert!(gpu.last_frame_stats_of(FramePath::Window).is_some());

    // Minimized 0x0 skips cleanly without advancing frame counter.
    gpu.resize_window(0, 0).unwrap();
    gpu.present(&frame).unwrap();
    assert_eq!(gpu.last_window_timing().0, 1);

    // Background variant fault & retry.
    gpu.mark_warm();
    gpu.inject_background_fault(BackgroundFault::FormError);
    gpu.request_form_pipelines();
    let v = gpu.pipeline_variants();
    assert!(!v.form);
    assert!(v.failed.is_some_and(|f| f.form));
    assert!(gpu.retry_failed_variants());
    let v2 = gpu.pipeline_variants();
    assert!(v2.form);
    assert!(v2.failed.is_none());
}

#[test]
fn null_shader_hot_reload_and_atomic_rollback() {
    let mut gpu = Gpu::new_null(&GpuOptions::default()).unwrap();
    let dir = shaders_dir();
    let loader = DirLoader::new(&dir);
    let opts = CompileOptions { features: BTreeSet::new(), emit_msl: false, validate_spirv: true };

    // Valid built-in reload succeeds, corrupt SPIR-V fails without losing previous override.
    let src = std::fs::read_to_string(dir.join("mesh.frag.spesh")).unwrap();
    let compiled = compile_source("mesh.frag.spesh", &src, &opts, &loader).unwrap();
    gpu.reload_builtin_shader("mesh.frag", &compiled.spirv).unwrap();
    assert_eq!(gpu.builtin_shader_overrides().get("mesh.frag"), Some(&compiled.spirv.len()));

    assert!(gpu.reload_builtin_shader("mesh.frag", &[0u8; 16]).is_err());
    assert_eq!(
        gpu.builtin_shader_overrides().get("mesh.frag"),
        Some(&compiled.spirv.len()),
        "failed reload must preserve prior override"
    );
    gpu.reset_builtin_shader("mesh.frag").unwrap();
    assert!(gpu.builtin_shader_overrides().is_empty());
    assert!(gpu.reset_builtin_shader("does_not_exist.frag").is_err());

    // Custom surface shader registration & rollback.
    let surf_src = r#"
#[shader(surface)]
fn surface(ctx: SurfaceInput) -> SurfaceOutput {
    return SurfaceOutput {
        albedo: vec3(0.2, 0.4, 0.6),
        emissive: vec3(0.0, 0.0, 0.0),
        roughness: 0.5,
        metallic: 0.0,
        specular: 0.5,
        opacity: 1.0,
        alpha_discard: false,
    };
}
"#;
    let surf = compile_source("null_surf.spesh", surf_src, &opts, &EmptyLoader).unwrap();
    gpu.register_custom_surface(
        "null_surf",
        &surf.spirv,
        &surf.reflection,
        &surf.spirv,
        &surf.reflection,
    )
    .unwrap();
    gpu.set_active_custom_surface(Some("null_surf")).unwrap();
    assert!(gpu.set_active_custom_post(Some("null_surf")).is_err(), "surface shader cannot bind as post");

    // Custom post shader registration + graph pass activation.
    let post_src = r#"
#[shader(post)]
fn post(ctx: PostInput) -> vec4 {
    return sample_scene(ctx.uv);
}
"#;
    let post = compile_source("null_post.spesh", post_src, &opts, &EmptyLoader).unwrap();
    gpu.register_custom_shader("null_post", CustomShaderKind::Post, &post.spirv, &post.reflection)
        .unwrap();
    assert!(gpu
        .register_custom_shader("null_post", CustomShaderKind::Post, &[1, 2, 3], &post.reflection)
        .is_err());
    gpu.set_active_custom_post(Some("null_post")).unwrap();

    let target = gpu.create_target(64, 64).unwrap();
    let frame = FrameDesc { view_proj: camera_vp(1.0), ..Default::default() };
    gpu.render(target, &frame).unwrap();
    assert!(gpu.last_null_trace().unwrap().passes.contains(&"post_custom"));

    gpu.unregister_custom_shader("null_post");
    gpu.unregister_custom_shader("null_surf");
    assert!(gpu.custom_shaders().is_empty());
}

#[test]
fn null_validation_errors_match_contract() {
    let mut gpu = Gpu::new_null(&GpuOptions::default()).unwrap();
    let (verts, idx) = unit_triangle();
    let mesh = gpu.upload_mesh(&verts, &idx).unwrap();
    let target = gpu.create_target(32, 32).unwrap();

    // Unknown mesh in draw list.
    let bad_draw = [DrawItem::new(MeshId(9999), identity(), [1.0; 4])];
    let err = gpu.render(target, &FrameDesc { draws: &bad_draw, ..Default::default() }).unwrap_err();
    assert_eq!(err.reason, Some(ErrorReason::UnknownId { kind: IdKind::Mesh, id: 9999 }));

    // Too many point lights.
    let lights = vec![
        PointLight { position: [0.0; 3], color: [1.0; 3], intensity: 1.0, range: 5.0 };
        MAX_POINT_LIGHTS + 1
    ];
    let err = gpu.render(target, &FrameDesc { lights: &lights, ..Default::default() }).unwrap_err();
    assert_eq!(err.limit.map(|l| l.what), Some(Limit::PointLights));

    // Skin vertex with joint 255 rejected.
    let bad_skin = [
        SkinVertex { joints: [255, 0, 0, 0], weights: [255, 0, 0, 0] },
        SkinVertex { joints: [0, 0, 0, 0], weights: [255, 0, 0, 0] },
        SkinVertex { joints: [0, 0, 0, 0], weights: [255, 0, 0, 0] },
    ];
    assert!(gpu.upload_mesh_with(&verts, &idx, &MeshStreams { skin: Some(&bad_skin), ..Default::default() }).is_err());

    // ID buffer length mismatch & occluder limit.
    let draws = [DrawItem::new(mesh, identity(), [1.0; 4])];
    let frame = FrameDesc { draws: &draws, ..Default::default() };
    let err = gpu.render_with_ids(target, &frame, &[1, 2]).unwrap_err();
    assert!(matches!(err.reason, Some(ErrorReason::DataLength { given: 2, expected: 1 })));
    let too_many_occ = vec![[0u32, 0, 1, 1]; MAX_ID_OCCLUDERS + 1];
    let err = gpu.render_with_ids_occluded(target, &frame, &[1], &too_many_occ).unwrap_err();
    assert_eq!(err.limit.map(|l| l.what), Some(Limit::IdOccluders));

    // Texture update region outside bounds.
    let tex = gpu.upload_texture(4, 4, TextureFormat::R8, &[0u8; 16]).unwrap();
    let err = gpu.update_texture(tex, 3, 0, 2, 2, &[0u8; 4]).unwrap_err();
    assert!(matches!(err.reason, Some(ErrorReason::RegionOutside { .. })));

    // Terrain validation rejects missing terrain material.
    let bad_terrain = [DrawItem {
        mesh,
        model: identity(),
        color: [1.0; 4],
        material: Material::Terrain,
        surface: Surface::default(),
        skin: None,
        bounds: None,
    }];
    let err = gpu.render(target, &FrameDesc { draws: &bad_terrain, ..Default::default() }).unwrap_err();
    assert!(matches!(err.reason, Some(ErrorReason::TerrainOutside { .. })));
}
