//! Runtime API tests for M3 `specula-gpu` additions:
//! - `AdapterInfo::vendor_name()`
//! - `Gpu::system_info()` + `SystemInfo::to_json()`
//! - `Gpu::builtin_shader_names()`, `builtin_shader_overrides()`, `reload_builtin_shader()`, `reset_builtin_shader()`
//! - `Gpu::register_custom_shader()`, `unregister_custom_shader()`, `custom_shaders()`,
//!   `set_active_custom_surface()`, `set_active_custom_post()`
//! - Atomic rollback on invalid SPIR-V / incompatible reflection, `created_after_warm == 0`,
//!   zero leaked handles, and zero Vulkan validation errors.

mod common;

use common::{cube, gpu_or_skip, look_at_rh, mul, perspective_vk_reverse_z, pixel, translation, validation_errors};
use specula_core::json::Json;
use specula_gpu::{
    AdapterInfo, AdapterKind, AdapterPreference, BloomSettings, CustomShaderKind, DrawItem, Environment, FrameDesc, Gpu,
    Material, MaterialTextures, MeshStreams, Surface, TextureFormat,
};
use specula_shader::ast::StageKind;
use specula_shader::ir::Reflection;
use specula_shader::resolve::{DirLoader, EmptyLoader};
use specula_shader::{compile_source, CompileOptions};
use std::collections::BTreeSet;
use std::path::Path;

#[test]
fn adapter_vendor_name_mapping() {
    let make = |vendor_id| AdapterInfo {
        index: 0,
        name: "Test".into(),
        vendor_id,
        device_id: 1,
        kind: AdapterKind::Discrete,
        api_version: (1, 3, 0),
        driver_version: 1,
    };
    assert_eq!(make(0x10DE).vendor_name(), "NVIDIA");
    assert_eq!(make(0x8086).vendor_name(), "Intel");
    assert_eq!(make(0x1002).vendor_name(), "AMD");
    assert_eq!(make(0x106B).vendor_name(), "Apple");
    assert_eq!(make(0x5143).vendor_name(), "Qualcomm");
    assert_eq!(make(0x13B5).vendor_name(), "ARM");
    assert_eq!(make(0x1010).vendor_name(), "ImgTec");
    assert_eq!(make(0x1414).vendor_name(), "Microsoft");
    assert_eq!(make(0xBEEF).vendor_name(), "Unknown");
}

#[test]
fn system_info_and_builtin_names() {
    let names = Gpu::builtin_shader_names();
    assert_eq!(names.len(), 60);
    assert!(names.contains(&"mesh.frag"));
    assert!(names.contains(&"hair.frag"));
    assert!(names.contains(&"hair_tex.frag"));
    assert!(names.contains(&"fxaa.frag"));

    let Some(gpu) = gpu_or_skip("system_info_and_builtin_names", AdapterPreference::HighPerformance) else {
        return;
    };
    let info = gpu.system_info();
    assert_eq!(info.os, std::env::consts::OS);
    assert_eq!(info.arch, std::env::consts::ARCH);
    assert_eq!(info.gpu_backend, "vulkan");
    assert_eq!(info.shader_target, "spirv-1.6");
    assert_eq!(info.adapter_name, gpu.adapter().name);
    assert_eq!(info.vendor_id, gpu.adapter().vendor_id);
    assert_eq!(info.vendor_name, gpu.adapter().vendor_name());
    assert_eq!(info.device_id, gpu.adapter().device_id);
    assert_eq!(info.adapter_kind, gpu.adapter().kind);
    assert_eq!(info.api_version, gpu.adapter().api_version);
    assert_eq!(info.driver_version, gpu.adapter().driver_version);

    let json = info.to_json();
    assert_eq!(json.get("gpu_backend"), Some(&Json::from("vulkan")));
    assert_eq!(json.get("shader_target"), Some(&Json::from("spirv-1.6")));
    assert_eq!(json.get("vendor_name"), Some(&Json::from(info.vendor_name)));
    assert_eq!(json.get("adapter_name"), Some(&Json::from(info.adapter_name.as_str())));

    let errors = validation_errors("system_info_and_builtin_names", gpu);
    assert!(errors.is_empty(), "validation errors: {errors:?}");
}

#[test]
fn builtin_hot_reload_rollback_and_reset() {
    let Some(mut gpu) = gpu_or_skip("builtin_hot_reload_rollback_and_reset", AdapterPreference::HighPerformance) else {
        return;
    };
    let shaders_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("shaders");
    let loader = DirLoader::new(&shaders_dir);
    let opts = CompileOptions {
        features: BTreeSet::new(),
        emit_msl: false,
        validate_spirv: true,
    };

    let green_sky_src = r#"
use frame::*;
#[spec(0)] const FEATURES: u32 = 0u;
#[push]
struct Push {
    frame: Frame,
    src: u32,
    src2: u32,
    texel: vec2,
    mode: u32,
    pad: u32,
    params: vec4,
}
#[in(0)] v_uv: vec2;
#[in(1)] v_near: vec4;
#[in(2)] v_mid: vec4;
#[out(0)] out_color: vec4;
#[stage(fragment)]
fn main() {
    out_color = vec4(0.0, 1.0, 0.0, 1.0);
}
"#;
    let compiled_green = compile_source("sky.frag.spesh", green_sky_src, &opts, &loader).expect("compile override sky");

    let target = gpu.create_target(64, 64).expect("create_target");
    let mut env = Environment::default();
    env.sky.enabled = true;
    env.tonemap = false;
    let view_proj = mul(&perspective_vk_reverse_z(1.0, 1.0, 0.1), &look_at_rh([0.0, 0.0, 3.0], [0.0, 0.0, 0.0], [0.0, 1.0, 0.0]));

    let frame = FrameDesc {
        view_proj,
        reverse_z: true,
        clear_color: [0.0, 0.0, 0.0, 1.0],
        environment: env,
        ..Default::default()
    };

    // Initial render builds Sky pipeline before mark_warm.
    gpu.render(target, &frame).expect("initial render");
    let base_rgba = gpu.read_rgba8(target).expect("read_rgba8");
    let base_px = pixel(&base_rgba, 64, 32, 32);
    assert_ne!(base_px, [0, 255, 0, 255], "default sky should not be pure green");

    gpu.mark_warm();

    // Hot-reload `sky.frag` with pure green shader.
    gpu.reload_builtin_shader("sky.frag", &compiled_green.spirv)
        .expect("reload_builtin_shader");
    assert_eq!(gpu.builtin_shader_overrides().get("sky.frag").copied(), Some(compiled_green.spirv.len()));
    assert_eq!(gpu.last_frame_stats().pipelines.created_after_warm, 0);

    gpu.render(target, &frame).expect("render after reload");
    let green_rgba = gpu.read_rgba8(target).expect("read_rgba8 green");
    assert_eq!(pixel(&green_rgba, 64, 32, 32), [0, 255, 0, 255]);
    assert_eq!(gpu.last_frame_stats().pipelines.created_after_warm, 0);

    // Invalid SPIR-V and unknown stage name must fail atomically without breaking the active override.
    assert!(gpu.reload_builtin_shader("sky.frag", b"not-spirv").is_err());
    assert!(gpu.reload_builtin_shader("no_such_stage.frag", &compiled_green.spirv).is_err());
    assert_eq!(gpu.builtin_shader_overrides().get("sky.frag").copied(), Some(compiled_green.spirv.len()));

    gpu.render(target, &frame).expect("render after failed reload");
    let still_green = gpu.read_rgba8(target).expect("read_rgba8 still green");
    assert_eq!(pixel(&still_green, 64, 32, 32), [0, 255, 0, 255]);

    // Reset restores built-in sky and removes the override entry.
    gpu.reset_builtin_shader("sky.frag").expect("reset_builtin_shader");
    assert!(gpu.builtin_shader_overrides().is_empty());
    assert_eq!(gpu.last_frame_stats().pipelines.created_after_warm, 0);

    gpu.render(target, &frame).expect("render after reset");
    let reset_rgba = gpu.read_rgba8(target).expect("read_rgba8 reset");
    assert_eq!(pixel(&reset_rgba, 64, 32, 32), base_px);

    gpu.destroy_target(target);
    let errors = validation_errors("builtin_hot_reload_rollback_and_reset", gpu);
    assert!(errors.is_empty(), "validation errors: {errors:?}");
}

#[test]
fn custom_surface_and_post_shaders_render_and_rollback() {
    let Some(mut gpu) = gpu_or_skip("custom_surface_and_post_shaders_render_and_rollback", AdapterPreference::HighPerformance) else {
        return;
    };
    let loader = EmptyLoader;
    let opts = CompileOptions {
        features: BTreeSet::new(),
        emit_msl: false,
        validate_spirv: true,
    };

    // Custom surface shader emitting unlit pure red-blue magenta (emissive=1,0,1).
    let custom_surface_src = r#"
#[shader(surface)]
fn surface(ctx: SurfaceInput) -> SurfaceOutput {
    return SurfaceOutput {
        albedo: vec3(0.0, 0.0, 0.0),
        emissive: vec3(1.0, 0.0, 1.0),
        roughness: 1.0,
        metallic: 0.0,
        specular: 0.0,
        opacity: 1.0,
        alpha_discard: false,
    };
}
"#;
    let compiled_surface = compile_source("magenta.spesh", custom_surface_src, &opts, &loader).expect("compile custom surface");

    // Custom post shader sampling the scene and swapping R and G channels (magenta (1,0,1) -> cyan (0,1,1)).
    let custom_post_src = r#"
#[shader(post)]
fn post(ctx: PostInput) -> vec4 {
    let c: vec4 = sample_scene(ctx.uv);
    return vec4(c.g, c.r, c.b, 1.0);
}
"#;
    let compiled_post = compile_source("swap_rg.spesh", custom_post_src, &opts, &loader).expect("compile custom post");

    let (verts, indices) = cube();
    let mesh = gpu.upload_mesh(&verts, &indices).expect("upload_mesh");
    let target = gpu.create_target(64, 64).expect("create_target");

    let mut env = Environment { tonemap: false, ..Default::default() };
    env.sky.enabled = false;
    let view_proj = mul(&perspective_vk_reverse_z(1.0, 1.0, 0.1), &look_at_rh([0.0, 0.0, 2.2], [0.0, 0.0, 0.0], [0.0, 1.0, 0.0]));
    let draws = [DrawItem {
        mesh,
        model: translation([0.0, 0.0, 0.0]),
        color: [0.5, 0.5, 0.5, 1.0],
        material: Material::Lit,
        surface: Surface::default(),
        skin: None,
        bounds: None,
    }];
    let frame = FrameDesc {
        view_proj,
        reverse_z: true,
        clear_color: [0.0, 0.0, 0.0, 1.0],
        draws: &draws,
        environment: env,
        ..Default::default()
    };

    // Baseline render before mark_warm.
    gpu.render(target, &frame).expect("baseline render");
    let base_rgba = gpu.read_rgba8(target).expect("read baseline");
    let base_center = pixel(&base_rgba, 64, 32, 32);

    gpu.mark_warm();

    // Register custom surface and custom post shaders.
    gpu.register_custom_shader("magenta", CustomShaderKind::Surface, &compiled_surface.spirv, &compiled_surface.reflection)
        .expect("register custom surface");
    gpu.register_custom_shader("swap_rg", CustomShaderKind::Post, &compiled_post.spirv, &compiled_post.reflection)
        .expect("register custom post");

    assert_eq!(
        gpu.custom_shaders(),
        vec![
            ("magenta".to_string(), CustomShaderKind::Surface),
            ("swap_rg".to_string(), CustomShaderKind::Post),
        ]
    );
    assert_eq!(gpu.last_frame_stats().pipelines.created_after_warm, 0);

    // Invalid SPIR-V or mismatched stage/reflection must fail cleanly without overwriting "magenta".
    assert!(gpu
        .register_custom_shader("magenta", CustomShaderKind::Surface, b"bad", &compiled_surface.reflection)
        .is_err());
    let mut bad_refl: Reflection = compiled_post.reflection.clone();
    bad_refl.stage = StageKind::Vertex;
    assert!(gpu
        .register_custom_shader("bad_stage", CustomShaderKind::Post, &compiled_post.spirv, &bad_refl)
        .is_err());
    assert!(gpu.set_active_custom_surface(Some("swap_rg")).is_err());
    assert!(gpu.set_active_custom_post(Some("magenta")).is_err());
    assert!(gpu.set_active_custom_surface(Some("missing")).is_err());

    // Activate custom surface -> center pixel turns magenta (255, 0, 255, 255).
    gpu.set_active_custom_surface(Some("magenta")).expect("activate custom surface");
    gpu.render(target, &frame).expect("render custom surface");
    let surf_rgba = gpu.read_rgba8(target).expect("read custom surface");
    assert_eq!(pixel(&surf_rgba, 64, 32, 32), [255, 0, 255, 255]);
    assert_eq!(pixel(&surf_rgba, 64, 2, 2), [0, 0, 0, 255]);
    assert_eq!(gpu.last_frame_stats().pipelines.created_after_warm, 0);

    // Activate custom post -> center magenta swaps R<->G into cyan (0, 255, 255, 255).
    gpu.set_active_custom_post(Some("swap_rg")).expect("activate custom post");
    gpu.render(target, &frame).expect("render custom surface + post");
    let post_rgba = gpu.read_rgba8(target).expect("read custom post");
    assert_eq!(pixel(&post_rgba, 64, 32, 32), [0, 255, 255, 255]);
    assert_eq!(gpu.last_frame_stats().pipelines.created_after_warm, 0);

    // Unregister clears active hooks and restores baseline rendering.
    gpu.unregister_custom_shader("magenta");
    gpu.unregister_custom_shader("swap_rg");
    assert!(gpu.custom_shaders().is_empty());

    gpu.render(target, &frame).expect("render after unregister");
    let restored = gpu.read_rgba8(target).expect("read restored");
    assert_eq!(pixel(&restored, 64, 32, 32), base_center);

    gpu.destroy_target(target);
    gpu.destroy_mesh(mesh);
    let errors = validation_errors("custom_surface_and_post_shaders_render_and_rollback", gpu);
    assert!(errors.is_empty(), "validation errors: {errors:?}");
}

#[test]
fn stage_mismatch_and_location4_guards() {
    let Some(mut gpu) = gpu_or_skip("stage_mismatch_and_location4_guards", AdapterPreference::HighPerformance) else {
        return;
    };
    let shaders_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("shaders");
    let loader = DirLoader::new(&shaders_dir);
    let opts = CompileOptions {
        features: BTreeSet::new(),
        emit_msl: false,
        validate_spirv: true,
    };

    let vert_src = std::fs::read_to_string(shaders_dir.join("mesh.vert.spesh")).expect("read mesh.vert.spesh");
    let frag_src = std::fs::read_to_string(shaders_dir.join("mesh.frag.spesh")).expect("read mesh.frag.spesh");
    let mesh_vert = compile_source("mesh.vert.spesh", &vert_src, &opts, &loader).expect("compile mesh.vert");
    let mesh_frag = compile_source("mesh.frag.spesh", &frag_src, &opts, &loader).expect("compile mesh.frag");

    // Stage mismatch on builtin reload: Vertex SPIR-V into `.frag`, Fragment SPIR-V into `.vert`.
    assert!(gpu.reload_builtin_shader("mesh.frag", &mesh_vert.spirv).is_err());
    assert!(gpu.reload_builtin_shader("mesh.vert", &mesh_frag.spirv).is_err());
    assert!(gpu.builtin_shader_overrides().is_empty());

    // Stage mismatch on custom shaders even with spoofed `Reflection { stage: StageKind::Fragment }`.
    let custom_post = compile_source(
        "post.spesh",
        "#[shader(post)]\nfn post(ctx: PostInput) -> vec4 { return vec4(1.0); }\n",
        &opts,
        &EmptyLoader,
    )
    .expect("compile post");
    let mut spoofed_post_refl = custom_post.reflection.clone();
    spoofed_post_refl.stage = StageKind::Fragment;
    assert!(gpu
        .register_custom_shader("bad_post_stage", CustomShaderKind::Post, &mesh_vert.spirv, &spoofed_post_refl)
        .is_err());

    let custom_surf = compile_source(
        "surf.spesh",
        "#[shader(surface)]\nfn surface(ctx: SurfaceInput) -> SurfaceOutput {\n    return SurfaceOutput { albedo: vec3(1.0), emissive: vec3(0.0), roughness: 1.0, metallic: 0.0, specular: 0.0, opacity: 1.0, alpha_discard: false };\n}\n",
        &opts,
        &EmptyLoader,
    )
    .expect("compile surf");
    let mut spoofed_surf_refl = custom_surf.reflection.clone();
    spoofed_surf_refl.stage = StageKind::Fragment;
    assert!(gpu
        .register_custom_shader("lava", CustomShaderKind::Surface, &mesh_vert.spirv, &spoofed_surf_refl)
        .is_err());
    assert!(gpu
        .register_custom_surface("lava", &mesh_vert.spirv, &spoofed_surf_refl, &custom_surf.spirv, &custom_surf.reflection)
        .is_err());

    // Location 4 (`v_tint`) MUST be rejected unconditionally on arbitrary surface shader names like "lava"
    // even if Reflection inputs are spoofed to hide loc 4.
    let loc4_src = r#"
use frame::*;
#[push]
struct Push {
    frame: Frame,
    draws: Draws,
    material: u32,
    pass: u32,
    bones: Bones,
}
#[in(0)] v_world: vec3;
#[in(1)] v_normal: vec3;
#[in(2)] v_local: vec3;
#[in(3)] #[flat] v_draw: u32;
#[in(4)] v_tint: vec4;
#[out(0)] out_color: vec4;
#[stage(fragment)]
fn main() {
    out_color = v_tint;
}
"#;
    let loc4_spv = compile_source("lava.frag.spesh", loc4_src, &opts, &loader).expect("compile loc4 frag");
    assert!(gpu
        .register_custom_shader("lava", CustomShaderKind::Surface, &loc4_spv.spirv, &custom_surf.reflection)
        .is_err());
    assert!(gpu
        .register_custom_surface(
            "lava",
            &loc4_spv.spirv,
            &custom_surf.reflection,
            &custom_surf.spirv,
            &custom_surf.reflection,
        )
        .is_err());
    assert!(gpu.custom_shaders().is_empty());

    let errors = validation_errors("stage_mismatch_and_location4_guards", gpu);
    assert!(errors.is_empty(), "validation errors: {errors:?}");
}

#[test]
fn register_custom_surface_untextured_textured_and_blended() {
    let Some(mut gpu) = gpu_or_skip("register_custom_surface_untextured_textured_and_blended", AdapterPreference::HighPerformance) else {
        return;
    };
    let surface_src = r#"
#[shader(surface)]
fn surface(ctx: SurfaceInput) -> SurfaceOutput {
    return SurfaceOutput {
        albedo: vec3(0.0, 0.0, 0.0),
        emissive: vec3(ctx.uv.x, ctx.uv.y, 0.25),
        roughness: 1.0,
        metallic: 0.0,
        specular: 0.0,
        opacity: 0.5,
        alpha_discard: false,
    };
}
"#;
    let untex_opts = CompileOptions {
        features: BTreeSet::new(),
        emit_msl: false,
        validate_spirv: true,
    };
    let mut tex_features = BTreeSet::new();
    tex_features.insert("TEXTURED".to_string());
    let tex_opts = CompileOptions {
        features: tex_features,
        emit_msl: false,
        validate_spirv: true,
    };
    let untex = compile_source("uv_surface.spesh", surface_src, &untex_opts, &EmptyLoader).expect("compile untex");
    let tex = compile_source("uv_surface.spesh", surface_src, &tex_opts, &EmptyLoader).expect("compile tex");

    let (verts, indices) = cube();
    let plain_mesh = gpu.upload_mesh(&verts, &indices).expect("upload plain mesh");
    let uvs = vec![[0.8f32, 0.6f32]; verts.len()];
    let tex_mesh = gpu
        .upload_mesh_with(&verts, &indices, &MeshStreams { uvs: Some(&uvs), ..Default::default() })
        .expect("upload textured mesh");
    let white_tex = gpu
        .upload_texture(1, 1, TextureFormat::Rgba8Srgb, &[255, 255, 255, 255])
        .expect("upload white tex");
    // Ensure textured variants are ready before mark_warm.
    gpu.prepare_variants(false, true).expect("prepare textured variants");

    let target = gpu.create_target(64, 64).expect("create_target");
    let mut env = Environment { tonemap: false, ..Default::default() };
    env.sky.enabled = false;
    let view_proj = mul(&perspective_vk_reverse_z(1.0, 1.0, 0.1), &look_at_rh([0.0, 0.0, 2.2], [0.0, 0.0, 0.0], [0.0, 1.0, 0.0]));

    gpu.mark_warm();
    gpu.register_custom_surface("uv_pair", &untex.spirv, &untex.reflection, &tex.spirv, &tex.reflection)
        .expect("register_custom_surface");
    gpu.set_active_custom_surface(Some("uv_pair")).expect("set_active_custom_surface");
    assert_eq!(gpu.last_frame_stats().pipelines.created_after_warm, 0);

    // 1. Opaque untextured Material::Lit -> ctx.uv == (0, 0), emissive = (0, 0, 0.25).
    let untex_draws = [DrawItem {
        mesh: plain_mesh,
        model: translation([0.0, 0.0, 0.0]),
        color: [1.0; 4],
        material: Material::Lit,
        surface: Surface::default(),
        skin: None,
        bounds: None,
    }];
    let untex_frame = FrameDesc {
        view_proj,
        reverse_z: true,
        clear_color: [0.0, 0.0, 0.0, 1.0],
        draws: &untex_draws,
        environment: env,
        ..Default::default()
    };
    gpu.render(target, &untex_frame).expect("render untextured");
    let untex_rgba = gpu.read_rgba8(target).expect("read untex");
    let p_untex = pixel(&untex_rgba, 64, 32, 32);
    assert!(p_untex[0] == 0 && p_untex[1] == 0 && p_untex[2] > 100, "expected blue-only untextured emissive, got {p_untex:?}");

    // 2. Opaque textured Material::Lit -> ctx.uv == (0.8, 0.6), emissive = (0.8, 0.6, 0.25).
    let tex_draws = [DrawItem {
        mesh: tex_mesh,
        model: translation([0.0, 0.0, 0.0]),
        color: [1.0; 4],
        material: Material::Lit,
        surface: Surface {
            textures: MaterialTextures { base_color: Some(white_tex), ..MaterialTextures::NONE },
            ..Default::default()
        },
        skin: None,
        bounds: None,
    }];
    let tex_frame = FrameDesc {
        view_proj,
        reverse_z: true,
        clear_color: [0.0, 0.0, 0.0, 1.0],
        draws: &tex_draws,
        environment: env,
        ..Default::default()
    };
    gpu.render(target, &tex_frame).expect("render textured");
    let tex_rgba = gpu.read_rgba8(target).expect("read tex");
    let p_tex = pixel(&tex_rgba, 64, 32, 32);
    assert!(p_tex[0] > 200 && p_tex[1] > 150 && p_tex[2] > 100, "expected UV-driven RGB emissive, got {p_tex:?}");

    // 3. Blended draw over pure green clear color -> alpha=0.5 blends (0,0,0.25) over (0,1,0).
    let blended_draws = [DrawItem {
        mesh: plain_mesh,
        model: translation([0.0, 0.0, 0.0]),
        color: [1.0, 1.0, 1.0, 0.5],
        material: Material::Glass,
        surface: Surface::default(),
        skin: None,
        bounds: None,
    }];
    let blended_frame = FrameDesc {
        view_proj,
        reverse_z: true,
        clear_color: [0.0, 1.0, 0.0, 1.0],
        draws: &blended_draws,
        environment: env,
        ..Default::default()
    };
    gpu.render(target, &blended_frame).expect("render blended custom surface");
    let blend_rgba = gpu.read_rgba8(target).expect("read blended");
    let p_blend = pixel(&blend_rgba, 64, 32, 32);
    assert!(
        p_blend[0] == 0 && p_blend[1] > 20 && p_blend[1] < 230 && p_blend[2] > 100,
        "expected blended green+blue, got {p_blend:?}"
    );
    assert_eq!(gpu.last_frame_stats().pipelines.created_after_warm, 0);

    gpu.destroy_target(target);
    gpu.destroy_mesh(plain_mesh);
    gpu.destroy_mesh(tex_mesh);
    gpu.destroy_texture(white_tex);
    let errors = validation_errors("register_custom_surface_untextured_textured_and_blended", gpu);
    assert!(errors.is_empty(), "validation errors: {errors:?}");
}

#[test]
fn builtin_vertex_reload_rebuilds_custom_post_and_hdr_fxaa() {
    let Some(mut gpu) = gpu_or_skip("builtin_vertex_reload_rebuilds_custom_post_and_hdr_fxaa", AdapterPreference::HighPerformance) else {
        return;
    };
    let shaders_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("shaders");
    let loader = DirLoader::new(&shaders_dir);
    let opts = CompileOptions {
        features: BTreeSet::new(),
        emit_msl: false,
        validate_spirv: true,
    };

    let custom_post_src = r#"
#[shader(post)]
fn post(ctx: PostInput) -> vec4 {
    let c: vec4 = sample_scene(ctx.uv);
    return vec4(c.r, 0.0, 1.0, 1.0);
}
"#;
    let compiled_post = compile_source("force_blue.spesh", custom_post_src, &opts, &EmptyLoader).expect("compile post");
    let fv_src = std::fs::read_to_string(shaders_dir.join("fullscreen.vert.spesh")).expect("read fullscreen.vert.spesh");
    let compiled_fv = compile_source("fullscreen.vert.spesh", &fv_src, &opts, &loader).expect("compile fullscreen.vert");

    let target = gpu.create_target(64, 64).expect("create_target");
    let mut env = Environment {
        tonemap: true,
        fxaa: true,
        bloom: BloomSettings { enabled: true, ..Default::default() },
        ..Default::default()
    };
    env.sky.enabled = false;
    let view_proj = mul(&perspective_vk_reverse_z(1.0, 1.0, 0.1), &look_at_rh([0.0, 0.0, 2.2], [0.0, 0.0, 0.0], [0.0, 1.0, 0.0]));
    let frame = FrameDesc {
        view_proj,
        reverse_z: true,
        clear_color: [0.5, 0.5, 0.5, 1.0],
        environment: env,
        ..Default::default()
    };

    gpu.mark_warm();
    gpu.register_custom_shader("force_blue", CustomShaderKind::Post, &compiled_post.spirv, &compiled_post.reflection)
        .expect("register custom post");
    gpu.set_active_custom_post(Some("force_blue")).expect("activate custom post");
    gpu.render(target, &frame).expect("render hdr+fxaa+custom_post");
    let before = pixel(&gpu.read_rgba8(target).expect("read before"), 64, 32, 32);
    assert_eq!((before[1], before[2]), (0, 255), "expected custom post green=0, blue=255");

    // Reloading `fullscreen.vert` must atomically rebuild `force_blue` custom post pipeline too.
    gpu.reload_builtin_shader("fullscreen.vert", &compiled_fv.spirv)
        .expect("reload fullscreen.vert");
    gpu.render(target, &frame).expect("render after fullscreen.vert reload");
    let after = pixel(&gpu.read_rgba8(target).expect("read after"), 64, 32, 32);
    assert_eq!(after, before);

    gpu.reset_builtin_shader("fullscreen.vert").expect("reset fullscreen.vert");
    gpu.render(target, &frame).expect("render after fullscreen.vert reset");
    assert_eq!(gpu.last_frame_stats().pipelines.created_after_warm, 0);

    gpu.destroy_target(target);
    let errors = validation_errors("builtin_vertex_reload_rebuilds_custom_post_and_hdr_fxaa", gpu);
    assert!(errors.is_empty(), "validation errors: {errors:?}");
}

#[test]
fn uv_surface_spesh_with_pipeline_cache_and_textured_variants() {
    struct DirCleanup(std::path::PathBuf);
    impl Drop for DirCleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let dir = std::env::temp_dir().join(format!("specula-gpu-cache-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let _cleanup = DirCleanup(dir.clone());
    if !specula_gpu::is_available() {
        eprintln!("uv_surface_spesh_with_pipeline_cache_and_textured_variants: SKIPPED — Vulkan unavailable");
        return;
    }
    let mut gpu = match specula_gpu::Gpu::new(&specula_gpu::GpuOptions {
        validation: specula_gpu::Validation::Auto,
        adapter: AdapterPreference::HighPerformance,
        pipeline_cache: None,
        pipeline_cache_dir: Some(dir),
    }) {
        Ok(g) => g,
        Err(e) => {
            eprintln!("uv_surface_spesh_with_pipeline_cache_and_textured_variants: SKIPPED — {e}");
            return;
        }
    };

    let shaders_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("shaders");
    let loader = DirLoader::new(&shaders_dir);
    let opts = CompileOptions { features: BTreeSet::new(), emit_msl: false, validate_spirv: true };
    let mesh_frag_src = std::fs::read_to_string(shaders_dir.join("mesh.frag.spesh")).unwrap();
    let mesh_frag = compile_source("mesh.frag.spesh", &mesh_frag_src, &opts, &loader).unwrap();
    gpu.reload_builtin_shader("mesh.frag", &mesh_frag.spirv).unwrap();
    gpu.reset_builtin_shader("mesh.frag").unwrap();

    let uv_surface_spesh = r#"
#[shader(surface)]
fn surface(ctx: SurfaceInput) -> SurfaceOutput {
    let checker: f32 = step(0.5, fract(ctx.uv.x * 4.0 + ctx.uv.y * 4.0));
    return SurfaceOutput {
        albedo: mix(ctx.color.rgb, vec3(0.2, 0.7, 0.9), checker * 0.5),
        emissive: vec3(0.0),
        roughness: 0.45,
        metallic: 0.1,
        specular: 0.4,
        opacity: 1.0,
        alpha_discard: false,
    };
}
"#;
    let untex_opts = CompileOptions {
        features: BTreeSet::new(),
        emit_msl: false,
        validate_spirv: true,
    };
    let mut tex_features = BTreeSet::new();
    tex_features.insert("TEXTURED".to_string());
    let tex_opts = CompileOptions {
        features: tex_features,
        emit_msl: false,
        validate_spirv: true,
    };
    let untex = compile_source("uv_surface.spesh", uv_surface_spesh, &untex_opts, &EmptyLoader).expect("compile untex");
    let tex = compile_source("uv_surface.spesh", uv_surface_spesh, &tex_opts, &EmptyLoader).expect("compile tex");

    let (verts, indices) = cube();
    let plain_mesh = gpu.upload_mesh(&verts, &indices).unwrap();
    let uvs = vec![[0.5f32, 0.5f32]; verts.len()];
    let tex_mesh = gpu.upload_mesh_with(&verts, &indices, &MeshStreams { uvs: Some(&uvs), ..Default::default() }).unwrap();

    let valid_surface_spesh = r#"
#[shader(surface)]
fn surface(ctx: SurfaceInput) -> SurfaceOutput {
    return SurfaceOutput {
        albedo: clamp(ctx.color.rgb + vec3(0.25), vec3(0.0), vec3(1.0)),
        emissive: vec3(0.0),
        roughness: 0.5,
        metallic: 0.0,
        specular: 0.2,
        opacity: 1.0,
        alpha_discard: false,
    };
}
"#;
    let vs_untex = compile_source("valid_surface.spesh", valid_surface_spesh, &untex_opts, &EmptyLoader).unwrap();
    let vs_tex = compile_source("valid_surface.spesh", valid_surface_spesh, &tex_opts, &EmptyLoader).unwrap();
    let target = gpu.create_target(64, 64).unwrap();
    let draw = [DrawItem::new(plain_mesh, translation([0.0, 0.0, 0.0]), [1.0; 4])];
    let frame = FrameDesc {
        view_proj: mul(&perspective_vk_reverse_z(1.0, 1.0, 0.1), &look_at_rh([0.0, 0.0, 2.2], [0.0, 0.0, 0.0], [0.0, 1.0, 0.0])),
        reverse_z: true,
        draws: &draw,
        ..Default::default()
    };
    gpu.register_custom_surface("custom_surface", &vs_untex.spirv, &vs_untex.reflection, &vs_tex.spirv, &vs_tex.reflection).unwrap();
    gpu.set_active_custom_surface(Some("custom_surface")).unwrap();
    gpu.render(target, &frame).unwrap();
    gpu.register_custom_surface("custom_surface_b", &vs_untex.spirv, &vs_untex.reflection, &vs_tex.spirv, &vs_tex.reflection).unwrap();
    gpu.register_custom_surface("custom_surface", &vs_untex.spirv, &vs_untex.reflection, &vs_tex.spirv, &vs_tex.reflection).unwrap();
    gpu.unregister_custom_shader("custom_surface_b");
    gpu.render(target, &frame).unwrap();

    gpu.register_custom_surface("uv_surface", &untex.spirv, &untex.reflection, &tex.spirv, &tex.reflection)
        .expect("register uv_surface");
    gpu.set_active_custom_surface(Some("uv_surface")).expect("activate uv_surface");
    gpu.render(target, &frame).unwrap();
    gpu.destroy_target(target);
    gpu.destroy_mesh(plain_mesh);
    gpu.destroy_mesh(tex_mesh);
    let errors = validation_errors("uv_surface_spesh_with_pipeline_cache_and_textured_variants", gpu);
    assert!(errors.is_empty(), "validation errors: {errors:?}");
}
