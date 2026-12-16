//! GPU integration tests for skin subsurface scattering (`EXT_SKIN_SSS`), dual-lobe sebum
//! specular and baked ORM cavity AO (`EXT_ORM_AO`) on `Material::Lit` (Part 11c, Wave A).
//!
//! Skips cleanly when Vulkan is unavailable; verifies zero Vulkan validation errors when run.

mod common;

use common::{gpu_or_skip, look_at_rh, mul, perspective_vk_reverse_z, pixel, validation_errors, IDENTITY};
use specula_gpu::{
    AdapterPreference, DrawItem, Environment, FrameDesc, Material, MaterialExt, MaterialTextures, MeshStreams,
    SkinStyle, Surface, TextureFormat, TextureSampler, Vertex,
};

fn uv_sphere(stacks: u32, slices: u32, radius: f32) -> (Vec<Vertex>, Vec<[f32; 2]>, Vec<u32>) {
    let mut verts = Vec::new();
    let mut uvs = Vec::new();
    let mut idx = Vec::new();
    for i in 0..=stacks {
        let v = i as f32 / stacks as f32;
        let (st, ct) = (v * std::f32::consts::PI).sin_cos();
        for j in 0..=slices {
            let u = j as f32 / slices as f32;
            let (sp, cp) = (u * std::f32::consts::TAU).sin_cos();
            let (nx, ny, nz) = (st * cp, ct, st * sp);
            verts.push(Vertex::new([nx * radius, ny * radius, nz * radius], [nx, ny, nz]));
            uvs.push([u, v]);
        }
    }
    let stride = slices + 1;
    for i in 0..stacks {
        for j in 0..slices {
            let (a, b, c, d) = (i * stride + j, i * stride + j + 1, (i + 1) * stride + j, (i + 1) * stride + j + 1);
            idx.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }
    (verts, uvs, idx)
}

#[test]
fn skin_sss_terminator_backlit_dual_lobe_and_orm_ao() {
    let Some(mut gpu) = gpu_or_skip("skin_sss_terminator_backlit_dual_lobe_and_orm_ao", AdapterPreference::HighPerformance) else {
        return;
    };
    let (verts, uvs, idx) = uv_sphere(24, 32, 0.85);
    let mesh = gpu.upload_mesh_with(&verts, &idx, &MeshStreams { uvs: Some(&uvs), ..Default::default() }).expect("upload sphere");
    gpu.prepare_variants(false, true).expect("prepare textured");
    let target = gpu.create_target(96, 96).expect("create target");
    let view_proj = mul(&perspective_vk_reverse_z(0.9, 1.0, 0.05), &look_at_rh([0.0, 0.0, 2.4], [0.0, 0.0, 0.0], [0.0, 1.0, 0.0]));

    let base_tex = gpu
        .upload_material_texture(4, 4, TextureFormat::Rgba8Srgb, &[215, 165, 138, 255].repeat(16), TextureSampler::default())
        .expect("upload skin base");
    let mr_dark_ao = gpu
        .upload_material_texture(4, 4, TextureFormat::Rgba8Unorm, &[40, 135, 0, 255].repeat(16), TextureSampler::default())
        .expect("upload orm dark ao");
    let mr_full_ao = gpu
        .upload_material_texture(4, 4, TextureFormat::Rgba8Unorm, &[255, 135, 0, 255].repeat(16), TextureSampler::default())
        .expect("upload orm full ao");

    let render = |gpu: &mut specula_gpu::Gpu, env: Environment, surface: Surface| -> Vec<u8> {
        let draw = [DrawItem {
            mesh,
            model: IDENTITY,
            color: [0.84, 0.65, 0.54, 1.0],
            material: Material::Lit,
            surface,
            skin: None,
            bounds: None,
        }];
        let frame = FrameDesc {
            view_proj,
            reverse_z: true,
            clear_color: [0.0, 0.0, 0.0, 1.0],
            draws: &draw,
            environment: env,
            ..Default::default()
        };
        gpu.render(target, &frame).expect("render");
        gpu.read_rgba8(target).expect("read")
    };

    // 1. Side-lit terminator: skin SSS wraps light past N·L=0 with hemoglobin warmth (higher R/B).
    let side_env = Environment {
        sun_direction: [1.0, 0.0, 0.0],
        sun_color: [1.0, 1.0, 1.0],
        sun_intensity: 1.4,
        ambient_color: [1.0, 1.0, 1.0],
        ambient_intensity: 0.05,
        tonemap: true,
        ..Default::default()
    };
    let lit_plain = render(&mut gpu, side_env, Surface { roughness: 0.55, specular: 1.0, ..Surface::default() });
    let lit_skin = render(
        &mut gpu,
        side_env,
        Surface { roughness: 0.55, specular: 1.0, ext: MaterialExt::Skin(SkinStyle::preset("fitzpatrick_2").unwrap()), ..Surface::default() },
    );
    // Just past the terminator (x=45, y=48: normal tilts slightly left away from +X sun).
    let p_plain = pixel(&lit_plain, 96, 45, 48);
    let p_skin = pixel(&lit_skin, 96, 45, 48);
    assert!(p_skin[0] > p_plain[0] + 5, "skin terminator must wrap warmer red: plain={p_plain:?} skin={p_skin:?}");
    let r_over_b_plain = (p_plain[0] as f32 + 1.0) / (p_plain[2] as f32 + 1.0);
    let r_over_b_skin = (p_skin[0] as f32 + 1.0) / (p_skin[2] as f32 + 1.0);
    assert!(r_over_b_skin > r_over_b_plain, "terminator R/B ratio must warm under hemoglobin SSS: {r_over_b_plain:.2} -> {r_over_b_skin:.2}");

    // 2. Back-lit rim translucency: sun behind the sphere warms and brightens the silhouette rim.
    let back_env = Environment { sun_direction: [0.0, 0.0, -1.0], ..side_env };
    let back_plain = render(&mut gpu, back_env, Surface { roughness: 0.55, specular: 1.0, ..Surface::default() });
    let back_skin = render(
        &mut gpu,
        back_env,
        Surface { roughness: 0.55, specular: 1.0, ext: MaterialExt::Skin(SkinStyle::preset("fitzpatrick_1").unwrap()), ..Surface::default() },
    );
    // Near the sphere silhouette (x=24, y=48).
    let b_plain = pixel(&back_plain, 96, 24, 48);
    let b_skin = pixel(&back_skin, 96, 24, 48);
    assert!(b_skin[0] > b_plain[0] + 8, "backlit skin rim must show red translucency: plain={b_plain:?} skin={b_skin:?}");

    // 3. Dual-lobe specular: raising dual_spec_lobe sharpens the highlight right at the specular peak.
    let front_env = Environment { sun_direction: [0.0, 0.0, 1.0], ambient_intensity: 0.02, ..side_env };
    let lobe_off = render(
        &mut gpu,
        front_env,
        Surface { roughness: 0.58, specular: 1.0, ext: MaterialExt::Skin(SkinStyle { dual_spec_lobe: 0.0, ..Default::default() }), ..Surface::default() },
    );
    let lobe_on = render(
        &mut gpu,
        front_env,
        Surface { roughness: 0.58, specular: 1.0, ext: MaterialExt::Skin(SkinStyle { dual_spec_lobe: 0.9, ..Default::default() }), ..Surface::default() },
    );
    let c_off = pixel(&lobe_off, 96, 48, 48);
    let c_on = pixel(&lobe_on, 96, 48, 48);
    assert!(c_on[2] > c_off[2] + 6, "tight sebum lobe should brighten normal-incidence highlight: off={c_off:?} on={c_on:?}");

    // 4. Baked ORM cavity AO (`EXT_ORM_AO`): dark red channel darkens ambient only when enabled.
    let amb_env = Environment { sun_intensity: 0.0, ambient_color: [1.0, 1.0, 1.0], ambient_intensity: 0.9, tonemap: true, ..Default::default() };
    let tex_surf = |mr, ext| Surface {
        roughness: 1.0,
        specular: 0.5,
        textures: MaterialTextures { base_color: Some(base_tex), metallic_roughness: Some(mr), ..Default::default() },
        ext,
        ..Surface::default()
    };
    let ao_on = render(&mut gpu, amb_env, tex_surf(mr_dark_ao, MaterialExt::OrmAo));
    let ao_off = render(&mut gpu, amb_env, tex_surf(mr_dark_ao, MaterialExt::None));
    let ao_full = render(&mut gpu, amb_env, tex_surf(mr_full_ao, MaterialExt::OrmAo));
    let p_ao_on = pixel(&ao_on, 96, 48, 48);
    let p_ao_off = pixel(&ao_off, 96, 48, 48);
    let p_ao_full = pixel(&ao_full, 96, 48, 48);
    assert!(p_ao_on[0] + 20 < p_ao_off[0], "EXT_ORM_AO with mr.r=40 must darken ambient: on={p_ao_on:?} off={p_ao_off:?}");
    assert_eq!(p_ao_off, p_ao_full, "non-ORM draw ignores mr.r and matches mr.r=255 bit-for-bit");

    gpu.destroy_target(target);
    gpu.destroy_texture(base_tex);
    gpu.destroy_texture(mr_dark_ao);
    gpu.destroy_texture(mr_full_ao);
    gpu.destroy_mesh(mesh);
    let errors = validation_errors("skin_sss_terminator_backlit_dual_lobe_and_orm_ao", gpu);
    assert!(errors.is_empty(), "validation errors: {errors:?}");
}
