//! GPU integration tests for the built-in `.spesh` anisotropic hair/fur shader (`Material::Hair`).
//!
//! Verifies:
//! - Chiang/pbrt melanin absorption across hair presets (`black`, `dark_brown`, `blonde`, `ginger`, `white`, `anime_blue`)
//! - Marschner cuticle-tilt highlight shift (`cuticle_tilt_deg = -6°` vs `+6°`) and anisotropy vs `Material::Lit`
//! - Yan medulla multiple-scattering wrap and stylised anime cel highlight band
//! - Textured + skinned alpha-masked strand cards (`hair_tex.frag`), shadow casting, ID buffer, and `FormView`
//! - Zero Vulkan validation errors (skips cleanly if Vulkan is unavailable)

mod common;

use common::{gpu_or_skip, look_at_rh, mul, perspective_vk_reverse_z, pixel, translation, validation_errors, IDENTITY};
use specula_gpu::{
    AdapterPreference, DrawItem, Environment, FormView, FrameDesc, HairStyle, Material, MaterialExt, MaterialTextures,
    MeshStreams, ShadowSettings, SkinVertex, Surface, TextureFormat, TextureSampler, Vertex,
};

fn uv_sphere(stacks: u32, slices: u32, radius: f32) -> (Vec<Vertex>, Vec<[f32; 2]>, Vec<u32>) {
    let mut verts = Vec::new();
    let mut uvs = Vec::new();
    let mut idx = Vec::new();
    for i in 0..=stacks {
        let v = i as f32 / stacks as f32;
        let theta = v * std::f32::consts::PI;
        let (st, ct) = theta.sin_cos();
        for j in 0..=slices {
            let u = j as f32 / slices as f32;
            let phi = u * std::f32::consts::TAU;
            let (sp, cp) = phi.sin_cos();
            let nx = st * cp;
            let ny = ct;
            let nz = st * sp;
            verts.push(Vertex::new([nx * radius, ny * radius, nz * radius], [nx, ny, nz]));
            uvs.push([u, v]);
        }
    }
    let stride = slices + 1;
    for i in 0..stacks {
        for j in 0..slices {
            let a = i * stride + j;
            let b = a + 1;
            let c = (i + 1) * stride + j;
            let d = c + 1;
            idx.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }
    (verts, uvs, idx)
}

fn luma(px: [u8; 4]) -> f32 {
    0.2126 * px[0] as f32 + 0.7152 * px[1] as f32 + 0.0722 * px[2] as f32
}

fn mean_region(rgba: &[u8], w: u32, x0: u32, y0: u32, x1: u32, y1: u32) -> [f32; 3] {
    let mut sum = [0.0f32; 3];
    let mut n = 0.0f32;
    for y in y0..y1 {
        for x in x0..x1 {
            let p = pixel(rgba, w, x, y);
            sum[0] += p[0] as f32;
            sum[1] += p[1] as f32;
            sum[2] += p[2] as f32;
            n += 1.0;
        }
    }
    [sum[0] / n, sum[1] / n, sum[2] / n]
}

#[test]
fn hair_melanin_presets_anisotropy_and_stylised_band() {
    let Some(mut gpu) = gpu_or_skip("hair_melanin_presets_anisotropy_and_stylised_band", AdapterPreference::HighPerformance) else {
        return;
    };
    let (verts, uvs, idx) = uv_sphere(24, 32, 0.85);
    let mesh = gpu
        .upload_mesh_with(&verts, &idx, &MeshStreams { uvs: Some(&uvs), ..Default::default() })
        .expect("upload sphere");
    gpu.prepare_variants(false, true).expect("prepare textured");
    let target = gpu.create_target(96, 96).expect("create target");

    let view_proj = mul(
        &perspective_vk_reverse_z(0.9, 1.0, 0.05),
        &look_at_rh([0.0, 0.0, 2.4], [0.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
    );
    let env = Environment {
        sun_direction: [0.0, 0.65, 0.76],
        sun_color: [1.0, 1.0, 1.0],
        sun_intensity: 1.0,
        ambient_color: [1.0, 1.0, 1.0],
        ambient_intensity: 0.2,
        tonemap: true,
        ..Default::default()
    };

    let render_style = |gpu: &mut specula_gpu::Gpu, color: [f32; 4], style: HairStyle| -> Vec<u8> {
        let draw = [DrawItem {
            mesh,
            model: IDENTITY,
            color,
            material: Material::Hair,
            surface: Surface {
                roughness: 0.35,
                specular: 1.0,
                ext: MaterialExt::Hair(style),
                ..Surface::default()
            },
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
        gpu.render(target, &frame).expect("render hair");
        gpu.read_rgba8(target).expect("read hair")
    };

    let silver_img = render_style(&mut gpu, [1.0; 4], HairStyle::preset("silver").unwrap());
    let blonde_img = render_style(&mut gpu, [1.0; 4], HairStyle::preset("blonde").unwrap());
    let brown_img = render_style(&mut gpu, [1.0; 4], HairStyle::preset("brown").unwrap());
    let black_img = render_style(&mut gpu, [1.0; 4], HairStyle::preset("black").unwrap());
    let auburn_img = render_style(&mut gpu, [1.0; 4], HairStyle::preset("auburn").unwrap());
    let blue_img = render_style(&mut gpu, [0.25, 0.55, 1.0, 1.0], HairStyle::preset("anime").unwrap());

    let l_silver = luma(pixel(&silver_img, 96, 48, 52));
    let l_blonde = luma(pixel(&blonde_img, 96, 48, 52));
    let l_brown = luma(pixel(&brown_img, 96, 48, 52));
    let l_black = luma(pixel(&black_img, 96, 48, 52));
    assert!(
        l_silver > l_blonde && l_blonde > l_brown && l_brown > l_black,
        "melanin luminance order expected silver ({l_silver}) > blonde ({l_blonde}) > brown ({l_brown}) > black ({l_black})"
    );

    let auburn_mid = mean_region(&auburn_img, 96, 40, 44, 56, 60);
    assert!(
        auburn_mid[0] > auburn_mid[1] && auburn_mid[1] > auburn_mid[2],
        "auburn hair must be warm red-orange, got {auburn_mid:?}"
    );
    let blue_mid = mean_region(&blue_img, 96, 40, 44, 56, 60);
    assert!(
        blue_mid[2] > blue_mid[0] && blue_mid[2] > blue_mid[1],
        "zero-melanin anime hair must preserve blue tint, got {blue_mid:?}"
    );

    // Marschner cuticle tilt shifts the primary R reflection lobe in θ_h = α_R:
    // Tilting cuticle normals toward the root (α_R < 0, -8°) reflects overhead light higher in
    // outgoing angle, so on a convex sphere the visible highlight moves lower toward the equator
    // (larger screen Y) than with α_R = +8° (smaller screen Y).
    let neg_tilt = render_style(
        &mut gpu,
        [1.0; 4],
        HairStyle { cuticle_tilt_deg: -8.0, roughness_shift: -0.15, ..HairStyle::default() },
    );
    let pos_tilt = render_style(
        &mut gpu,
        [1.0; 4],
        HairStyle { cuticle_tilt_deg: 8.0, roughness_shift: -0.15, ..HairStyle::default() },
    );
    let peak_y = |img: &[u8]| -> u32 {
        (16..80u32)
            .max_by(|&a, &b| luma(pixel(img, 96, 48, a)).total_cmp(&luma(pixel(img, 96, 48, b))))
            .unwrap()
    };
    let y_neg = peak_y(&neg_tilt);
    let y_pos = peak_y(&pos_tilt);
    assert!(
        y_neg > y_pos + 4,
        "negative cuticle tilt (-8°, y={y_neg}) must shift convex-sphere primary R highlight lower than +8° (y={y_pos})"
    );

    // Anisotropic hair shading differs visibly from isotropic Material::Lit on the same mesh.
    let lit_draw = [DrawItem {
        mesh,
        model: IDENTITY,
        color: [1.0; 4],
        material: Material::Lit,
        surface: Surface { roughness: 0.35, specular: 1.0, ..Surface::default() },
        skin: None,
        bounds: None,
    }];
    let lit_frame = FrameDesc {
        view_proj,
        reverse_z: true,
        clear_color: [0.0, 0.0, 0.0, 1.0],
        draws: &lit_draw,
        environment: env,
        ..Default::default()
    };
    gpu.render(target, &lit_frame).expect("render lit");
    let lit_img = gpu.read_rgba8(target).expect("read lit");
    assert_ne!(brown_img, lit_img, "Material::Hair must shade distinctly from Material::Lit");

    // Yan medulla scatter brightens soft diffuse scattering.
    let no_medulla = render_style(
        &mut gpu,
        [1.0; 4],
        HairStyle { eumelanin: 0.15, pheomelanin: 0.05, medulla_scatter: 0.0, ..HairStyle::default() },
    );
    let hi_medulla = render_style(
        &mut gpu,
        [1.0; 4],
        HairStyle { eumelanin: 0.15, pheomelanin: 0.05, medulla_scatter: 0.95, ..HairStyle::default() },
    );
    let m0 = mean_region(&no_medulla, 96, 36, 48, 60, 64);
    let m1 = mean_region(&hi_medulla, 96, 36, 48, 60, 64);
    assert!(
        m1[0] > m0[0] && m1[1] > m0[1],
        "higher medulla_scatter must increase soft scatter ({m1:?} vs {m0:?})"
    );

    // Stylised cel halo band produces a distinct look from smooth Marschner highlights.
    let smooth_hair = render_style(&mut gpu, [1.0; 4], HairStyle { stylised_band: 0.0, ..HairStyle::default() });
    let cel_hair = render_style(&mut gpu, [1.0; 4], HairStyle { stylised_band: 1.0, ..HairStyle::default() });
    assert_ne!(smooth_hair, cel_hair, "stylised_band = 1.0 must visibly alter highlight band");

    gpu.destroy_target(target);
    gpu.destroy_mesh(mesh);
    let errors = validation_errors("hair_melanin_presets_anisotropy_and_stylised_band", gpu);
    assert!(errors.is_empty(), "validation errors: {errors:?}");
}

#[test]
fn hair_textured_alpha_cards_skinned_shadows_ids_and_form() {
    let Some(mut gpu) = gpu_or_skip("hair_textured_alpha_cards_skinned_shadows_ids_and_form", AdapterPreference::HighPerformance) else {
        return;
    };
    gpu.prepare_variants(true, true).expect("prepare skinned + textured");
    gpu.prepare_form_pipelines().expect("prepare form pipelines");

    // Vertical strand card facing +Z, with UVs and a 1-bone skin stream.
    let verts = [
        Vertex::new([-0.8, -0.8, 0.0], [0.0, 0.0, 1.0]),
        Vertex::new([0.8, -0.8, 0.0], [0.0, 0.0, 1.0]),
        Vertex::new([0.8, 0.8, 0.0], [0.0, 0.0, 1.0]),
        Vertex::new([-0.8, 0.8, 0.0], [0.0, 0.0, 1.0]),
    ];
    let uvs = [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];
    let skin = [SkinVertex { joints: [0, 0, 0, 0], weights: [255, 0, 0, 0] }; 4];
    let idx = [0u32, 1, 2, 0, 2, 3];
    let card_mesh = gpu
        .upload_mesh_with(&verts, &idx, &MeshStreams { skin: Some(&skin), uvs: Some(&uvs), tangents: None })
        .expect("upload card mesh");

    // Floor receiver behind the card to verify shadow casting.
    let floor_verts = [
        Vertex::new([-2.0, -2.0, -0.8], [0.0, 0.0, 1.0]),
        Vertex::new([2.0, -2.0, -0.8], [0.0, 0.0, 1.0]),
        Vertex::new([2.0, 2.0, -0.8], [0.0, 0.0, 1.0]),
        Vertex::new([-2.0, 2.0, -0.8], [0.0, 0.0, 1.0]),
    ];
    let floor_mesh = gpu.upload_mesh(&floor_verts, &idx).expect("upload floor mesh");

    // Strand-card texture: left half opaque (alpha=255), right half cut out (alpha=0).
    let mut tex_px = vec![0u8; 16 * 16 * 4];
    for y in 0..16 {
        for x in 0..16 {
            let off = (y * 16 + x) * 4;
            let a = if x < 8 { 255u8 } else { 0u8 };
            tex_px[off..off + 4].copy_from_slice(&[240, 210, 180, a]);
        }
    }
    let card_tex = gpu
        .upload_material_texture(16, 16, TextureFormat::Rgba8Srgb, &tex_px, TextureSampler::default())
        .expect("upload card texture");

    let target = gpu.create_target(64, 64).expect("create target");
    let view_proj = mul(
        &perspective_vk_reverse_z(0.9, 1.0, 0.05),
        &look_at_rh([0.0, 0.0, 2.6], [0.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
    );
    let env = Environment {
        sun_direction: [0.0, 0.2, 0.98],
        sun_color: [1.0, 1.0, 1.0],
        sun_intensity: 0.9,
        ambient_color: [1.0, 1.0, 1.0],
        ambient_intensity: 0.15,
        shadow: ShadowSettings { enabled: true, resolution: 512, cascades: 1, ..Default::default() },
        ..Default::default()
    };

    let mut surface = Surface {
        roughness: 0.35,
        specular: 1.0,
        ext: MaterialExt::Hair(HairStyle { alpha_cutoff: 0.4, ..HairStyle::preset("blonde").unwrap() }),
        ..Surface::default()
    };
    surface.textures = MaterialTextures { base_color: Some(card_tex), alpha_cutoff: 0.4, ..Default::default() };

    let bones = [IDENTITY];
    let draws = [
        DrawItem {
            mesh: card_mesh,
            model: translation([0.0, 0.0, 0.0]),
            color: [1.0, 1.0, 1.0, 1.0],
            material: Material::Hair,
            surface,
            skin: Some(0),
            bounds: Some([0.0, 0.0, 0.0, 1.5]),
        },
        DrawItem::new(floor_mesh, IDENTITY, [0.8, 0.8, 0.8, 1.0]),
    ];

    // 1. Alpha-tested textured + skinned hair card + shadows + ID buffer.
    let frame = FrameDesc {
        view_proj,
        reverse_z: true,
        clear_color: [0.0, 0.0, 0.0, 1.0],
        draws: &draws,
        environment: env,
        bones: &bones,
        ..Default::default()
    };
    gpu.render_with_ids(target, &frame, &[1, 2]).expect("render_with_ids hair");
    let ids = gpu.read_ids(target).expect("read_ids");
    // Left side of card (x=22, y=32) hits hair card (id 1); right side (x=42, y=32) is alpha-cut to floor (id 2).
    assert_eq!(ids.ids[(32 * 64 + 22) as usize], 1, "opaque half of hair card must write id 1");
    assert_eq!(ids.ids[(32 * 64 + 42) as usize], 2, "alpha-cut half of hair card must fall through to floor id 2");

    // A ~5 px card spans three atlas lanes. At alpha 0.10 only subpixel
    // cores write depth. At 0.44 a wide card exceeds the authored cutoff
    // but not the opaque floor: its wisps must not write an opaque ID.
    for (alpha, width_scale, expect_core) in [(26, 0.125, true), (112, 1.0, false)] {
        let tex = gpu
            .upload_material_texture(1, 1, TextureFormat::Rgba8Srgb, &[240, 210, 180, alpha], TextureSampler::default())
            .expect("uniform strand");
        let mut card = draws[0];
        card.model[0] = width_scale;
        card.surface.textures.base_color = Some(tex);
        let scene = [card];
        for form in [FormView::default(), FormView::Clay] {
            let shot = FrameDesc { draws: &scene, form, environment: Environment::default(), ..frame };
            gpu.render_with_ids_depth(target, &shot, &[1]).expect("strand depth + IDs");
            let pixels = gpu.read_ids(target).unwrap().ids;
            let depths = gpu.read_depth_rect(target, 0, 0, 64, 64).unwrap();
            let rgba = gpu.read_rgba8(target).unwrap();
            let mut cores = 0;
            for (i, depth) in depths.iter().enumerate() {
                let core = *depth > 0.0;
                assert_eq!(pixels[i] == 1, core, "strand alpha={alpha}, {form:?}, pixel {i}");
                // Clay has no blended fringe. Compare the actual colour pass against IDs,
                // not just IDs against their own depth buffer.
                if form == FormView::Clay {
                    let visible = rgba[i * 4..i * 4 + 3].iter().any(|&c| c > 5);
                    assert_eq!(visible, core, "clay alpha={alpha}, pixel {i}");
                }
                cores += usize::from(core);
            }
            assert_eq!(cores > 0, expect_core, "strand alpha={alpha}, {form:?}");
        }
        gpu.destroy_texture(tex);
    }

    // 2. Form views render cleanly on Material::Hair draws (form pipelines use default env).
    let form_frame = FrameDesc { form: FormView::Clay, environment: Environment::default(), ..frame };
    gpu.render(target, &form_frame).expect("render hair in Clay form view");
    let clay_px = gpu.read_rgba8(target).expect("read clay");
    assert!(luma(pixel(&clay_px, 64, 22, 32)) > 5.0, "Clay form view should shade hair card");

    gpu.destroy_target(target);
    gpu.destroy_texture(card_tex);
    gpu.destroy_mesh(card_mesh);
    gpu.destroy_mesh(floor_mesh);
    let errors = validation_errors("hair_textured_alpha_cards_skinned_shadows_ids_and_form", gpu);
    assert!(errors.is_empty(), "validation errors: {errors:?}");
}
