//! Sight v4 Wave 1 GPU & shader tests (`S4-2` GPU/shader half):
//! - `FormView::{GeoNormals, GeoClay, Orm}` (modes 10..=12),
//! - `GeoClay` / `GeoNormals` ignoring baked normal maps while `Clay` / `Normals` reflect them,
//! - Alpha-blended hair card fringes remaining visible across all `FormView` modes (`1..=12`),
//! - `render_with_ids_depth` + bounded ROI `read_ids_rect` / `read_ids_roi` / `read_depth_rect`
//!   with analytical reversed-Z depth verification and 0 Vulkan validation warnings/errors.

mod common;

use common::*;
use specula_gpu::{
    AdapterPreference, DrawItem, Environment, ErrorReason, FormView, FrameDesc, Gpu, GpuOptions, HairStyle,
    Material, MaterialExt, MaterialTextures, MeshStreams, Surface, TextureFormat, TextureSampler, Vertex,
};

const SIZE: u32 = 128;

fn unit_quad(z: f32, half: f32) -> (Vec<Vertex>, Vec<[f32; 2]>, Vec<u32>) {
    let n = [0.0, 0.0, 1.0];
    let verts = vec![
        Vertex::new([-half, -half, z], n),
        Vertex::new([half, -half, z], n),
        Vertex::new([half, half, z], n),
        Vertex::new([-half, half, z], n),
    ];
    let uvs = vec![[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];
    let idx = vec![0, 1, 2, 0, 2, 3];
    (verts, uvs, idx)
}

#[test]
fn form_view_discriminants_and_helpers() {
    assert_eq!(FormView::World as u8, 0);
    assert_eq!(FormView::Specular as u8, 9);
    assert_eq!(FormView::GeoNormals as u8, 10);
    assert_eq!(FormView::GeoClay as u8, 11);
    assert_eq!(FormView::Orm as u8, 12);
    assert_eq!(FormView::GeoNormals.name(), "geo_normals");
    assert_eq!(FormView::GeoClay.name(), "geo_clay");
    assert_eq!(FormView::Orm.name(), "orm");
    assert!(!FormView::GeoNormals.is_lit_aov());
    assert!(!FormView::GeoClay.is_lit_aov());
    assert!(!FormView::Orm.is_lit_aov());
    assert!(FormView::DiffuseSss.is_lit_aov());
    assert!(FormView::Specular.is_lit_aov());
    assert!(FormView::GeoNormals.is_geo_or_clay());
    assert!(FormView::GeoClay.is_geo_or_clay());
    assert!(FormView::Clay.is_geo_or_clay());
    assert!(!FormView::Orm.is_geo_or_clay());
    assert!(!FormView::World.is_geo_or_clay());
}

#[test]
fn null_backend_ids_depth_and_roi_bounds() {
    let mut gpu = Gpu::new_null(&GpuOptions::default()).unwrap();
    let (verts, _, idx) = unit_quad(0.0, 1.0);
    let mesh = gpu.upload_mesh(&verts, &idx).unwrap();
    let target = gpu.create_target(32, 32).unwrap();
    let view_proj = mul(
        &perspective_vk_reverse_z(40f32.to_radians(), 1.0, 0.05),
        &look_at_rh([0.0, 0.0, 4.0], [0.0; 3], [0.0, 1.0, 0.0]),
    );
    let draws = [DrawItem::new(mesh, IDENTITY, [1.0; 4])];
    let frame = FrameDesc { view_proj, reverse_z: true, draws: &draws, ..Default::default() };

    // Plain render_with_ids does not provide depth readback.
    gpu.render_with_ids(target, &frame, &[42]).unwrap();
    assert!(gpu.read_depth_rect(target, 0, 0, 4, 4).is_err());

    // Wrong ids length errors cleanly with DataLength.
    let err = gpu.render_with_ids_depth(target, &frame, &[]).unwrap_err();
    assert!(matches!(err.reason, Some(ErrorReason::DataLength { given: 0, expected: 1 })));

    // Depth readback succeeds and validates ROI bounds.
    gpu.render_with_ids_depth(target, &frame, &[42]).unwrap();
    let ids = gpu.read_ids_roi(target, 14, 14, 4, 4).unwrap();
    let depth = gpu.read_depth_rect(target, 14, 14, 4, 4).unwrap();
    assert_eq!(ids.len(), 16);
    assert_eq!(depth.len(), 16);
    assert!(ids.contains(&42));
    assert!(depth.contains(&0.5));
    assert!(gpu.read_ids_roi(target, 30, 0, 4, 4).is_err());
    let oob = gpu.read_depth_rect(target, 0, 30, 4, 4).unwrap_err();
    assert!(matches!(oob.reason, Some(ErrorReason::RegionOutside { .. })));
}

#[test]
fn geo_views_orm_hair_fringe_and_depth_roi_on_every_adapter() {
    if !specula_gpu::is_available() {
        eprintln!("geo_views_orm_hair_fringe_and_depth_roi_on_every_adapter: SKIPPED — Vulkan is not available");
        return;
    }
    let adapters = specula_gpu::enumerate_adapters().expect("enumerate_adapters");
    for a in &adapters {
        let test = format!("sight_v4_gpu[{}]", a.index);
        let Some(mut gpu) = gpu_or_skip(&test, AdapterPreference::Index(a.index)) else { continue };
        gpu.prepare_variants(false, true).expect("prepare textured");
        gpu.prepare_form_pipelines().expect("prepare form");
        gpu.mark_warm();

        let (qv, quv, qi) = unit_quad(0.0, 1.2);
        let quad = gpu
            .upload_mesh_with(&qv, &qi, &MeshStreams { uvs: Some(&quv), ..Default::default() })
            .expect("upload quad");
        let target = gpu.create_target(SIZE, SIZE).expect("target");
        let mid = SIZE / 2;
        let near = 0.05f32;
        let view_proj = mul(
            &perspective_vk_reverse_z(40f32.to_radians(), 1.0, near),
            &look_at_rh([0.0, 0.0, 4.0], [0.0; 3], [0.0, 1.0, 0.0]),
        );

        // Strongly tilted tangent-space normal map: (+0.85, 0.0, 0.527) -> RGB ~(236, 128, 195).
        let tilted_nrm = gpu
            .upload_material_texture(4, 4, TextureFormat::Rgba8Unorm, &[236, 128, 195, 255].repeat(16), TextureSampler::default())
            .expect("tilted_nrm");
        // ORM texture: R = cavity AO (96), G = roughness (160), B = metallic (210).
        let orm_tex = gpu
            .upload_material_texture(4, 4, TextureFormat::Rgba8Unorm, &[96, 160, 210, 255].repeat(16), TextureSampler::default())
            .expect("orm_tex");

        let mapped_surf = Surface {
            roughness: 1.0,
            metallic: 1.0,
            specular: 1.0,
            textures: MaterialTextures {
                normal: Some(tilted_nrm),
                normal_scale: 1.0,
                metallic_roughness: Some(orm_tex),
                ..Default::default()
            },
            ext: MaterialExt::OrmAo,
            ..Default::default()
        };
        let flat_surf = Surface {
            roughness: 1.0,
            metallic: 1.0,
            specular: 1.0,
            textures: MaterialTextures { metallic_roughness: Some(orm_tex), ..Default::default() },
            ext: MaterialExt::OrmAo,
            ..Default::default()
        };

        let shoot_form = |gpu: &mut Gpu, form: FormView, surface: Surface| -> Vec<u8> {
            let draws = [DrawItem {
                mesh: quad,
                model: IDENTITY,
                color: [1.0; 4],
                material: Material::Lit,
                surface,
                skin: None,
                bounds: None,
            }];
            let frame = FrameDesc {
                view_proj,
                reverse_z: true,
                draws: &draws,
                environment: Environment::default(),
                form,
                ..Default::default()
            };
            gpu.render(target, &frame).expect("render form");
            gpu.read_rgba8(target).expect("read form")
        };

        // 1. GeoNormals ignores the tilted normal map (stays +Z = ~(128, 128, 255)), while
        //    Normals reflects the tilted normal map (R >> 170).
        let nrm = shoot_form(&mut gpu, FormView::Normals, mapped_surf);
        let geo_nrm = shoot_form(&mut gpu, FormView::GeoNormals, mapped_surf);
        let [nr, _, _, _] = pixel(&nrm, SIZE, mid, mid);
        let [gr, gg, gb, _] = pixel(&geo_nrm, SIZE, mid, mid);
        assert!(nr > 175, "{test}: Normals must reflect normal map tilt, got R={nr}");
        assert!(
            gr.abs_diff(128) <= 2 && gg.abs_diff(128) <= 2 && gb >= 253,
            "{test}: GeoNormals must ignore normal map and stay +Z, got ({gr},{gg},{gb})"
        );

        // 2. GeoClay ignores the normal map (matches flat-surface Clay), while Clay with the
        //    tilted normal map shifts brightness noticeably.
        let flat_clay = shoot_form(&mut gpu, FormView::Clay, flat_surf);
        let mapped_clay = shoot_form(&mut gpu, FormView::Clay, mapped_surf);
        let mapped_geo_clay = shoot_form(&mut gpu, FormView::GeoClay, mapped_surf);
        let flat_px = pixel(&flat_clay, SIZE, mid, mid);
        let mapped_px = pixel(&mapped_clay, SIZE, mid, mid);
        let geo_px = pixel(&mapped_geo_clay, SIZE, mid, mid);
        let geo_vs_flat = flat_px[0].abs_diff(geo_px[0]).max(flat_px[1].abs_diff(geo_px[1]));
        let mapped_vs_flat = flat_px[0].abs_diff(mapped_px[0]).max(flat_px[1].abs_diff(mapped_px[1]));
        assert!(geo_vs_flat <= 2, "{test}: GeoClay must match flat Clay ({geo_px:?} vs {flat_px:?})");
        assert!(mapped_vs_flat >= 20, "{test}: Clay must reflect tilted normal map ({mapped_px:?} vs {flat_px:?})");

        // 3. Orm packs (cavity_ao=96, roughness=160, metallic=210) into RGB in one pass.
        let orm = shoot_form(&mut gpu, FormView::Orm, mapped_surf);
        let [or, og, ob, _] = pixel(&orm, SIZE, mid, mid);
        assert!(
            or.abs_diff(96) <= 2 && og.abs_diff(160) <= 2 && ob.abs_diff(210) <= 2,
            "{test}: Orm AOV expected ~(96,160,210), got ({or},{og},{ob})"
        );

        // 4. Hair card with alpha-blended wisp fringe (alpha = 115, strictly inside Pass 2
        //    `0.04 < a < 0.72`) stays visible in Clay, GeoClay, GeoNormals, and Orm!
        let hair_fringe_tex = gpu
            .upload_material_texture(4, 4, TextureFormat::Rgba8Srgb, &[200, 170, 140, 115].repeat(16), TextureSampler::default())
            .expect("hair_fringe_tex");
        let hair_surf = Surface {
            roughness: 0.5,
            specular: 1.0,
            textures: MaterialTextures { base_color: Some(hair_fringe_tex), alpha_cutoff: 0.35, ..Default::default() },
            ext: MaterialExt::Hair(HairStyle { alpha_cutoff: 0.35, ..HairStyle::default() }),
            ..Default::default()
        };
        let hair_draw = [DrawItem {
            mesh: quad,
            model: IDENTITY,
            color: [0.6, 0.45, 0.3, 1.0],
            material: Material::Hair,
            surface: hair_surf,
            skin: None,
            bounds: None,
        }];
        for mode in [FormView::Clay, FormView::Normals, FormView::GeoClay, FormView::GeoNormals, FormView::Orm] {
            let hf = FrameDesc {
                view_proj,
                reverse_z: true,
                clear_color: [0.0, 0.0, 0.0, 1.0],
                draws: &hair_draw,
                environment: Environment::default(),
                form: mode,
                ..Default::default()
            };
            gpu.render(target, &hf).expect("render hair fringe form");
            let px = pixel(&gpu.read_rgba8(target).expect("read hair fringe"), SIZE, mid, mid);
            assert!(
                px[0] > 10 || px[1] > 10 || px[2] > 10,
                "{test}: alpha-blended hair card fringe vanished in {}: {px:?}",
                mode.name()
            );
        }

        // 5. render_with_ids_depth + read_ids_rect + read_ids_roi + read_depth_rect:
        //    two walls at z = 0.0 (dist = 4.0) on left and z = -4.0 (dist = 8.0) on right.
        let (lv, _, li) = unit_quad(0.0, 1.0);
        let left_mesh = gpu.upload_mesh(&lv, &li).expect("left_mesh");
        let draws = [
            DrawItem::new(left_mesh, translation([-1.1, 0.0, 0.0]), [0.9, 0.2, 0.2, 1.0]),
            DrawItem::new(left_mesh, translation([1.1, 0.0, -4.0]), [0.2, 0.9, 0.2, 1.0]),
        ];
        let id_frame = FrameDesc { view_proj, reverse_z: true, draws: &draws, ..Default::default() };
        gpu.render_with_ids_depth(target, &id_frame, &[101, 202]).expect("render_with_ids_depth");

        let (lx, ly) = project(&view_proj, [-1.1, 0.0, 0.0], SIZE, SIZE);
        let (rx, ry) = project(&view_proj, [1.1, 0.0, -4.0], SIZE, SIZE);
        let (lx, ly) = (lx.round() as u32, ly.round() as u32);
        let (rx, ry) = (rx.round() as u32, ry.round() as u32);

        let left_ids_img = gpu.read_ids_rect(target, [lx - 1, ly - 1, lx + 2, ly + 2]).expect("read_ids_rect left");
        let left_ids_roi = gpu.read_ids_roi(target, lx - 1, ly - 1, 3, 3).expect("read_ids_roi left");
        assert_eq!(left_ids_img.ids, left_ids_roi);
        assert!(left_ids_roi.iter().all(|&id| id == 101), "{test}: left wall IDs: {left_ids_roi:?}");

        let right_ids_roi = gpu.read_ids_roi(target, rx - 1, ry - 1, 3, 3).expect("read_ids_roi right");
        assert!(right_ids_roi.iter().all(|&id| id == 202), "{test}: right wall IDs: {right_ids_roi:?}");

        let left_depth = gpu.read_depth_rect(target, lx - 1, ly - 1, 3, 3).expect("read_depth_rect left");
        let right_depth = gpu.read_depth_rect(target, rx - 1, ry - 1, 3, 3).expect("read_depth_rect right");
        let bg_depth = gpu.read_depth_rect(target, 0, 0, 2, 2).expect("read_depth_rect bg");

        // Reversed-Z infinite far plane: z_ndc = near / eye_distance.
        let want_left = near / 4.0;
        let want_right = near / 8.0;
        for &d in &left_depth {
            assert!((d - want_left).abs() < 1e-4, "{test}: left depth {d} vs analytical {want_left}");
        }
        for &d in &right_depth {
            assert!((d - want_right).abs() < 1e-4, "{test}: right depth {d} vs analytical {want_right}");
        }
        assert!(bg_depth.iter().all(|&d| d == 0.0), "{test}: background reversed-Z depth must be 0.0, got {bg_depth:?}");

        assert_eq!(gpu.last_frame_stats().pipelines.created_after_warm, 0, "{test}: zero pipelines created after warm");

        gpu.destroy_mesh(left_mesh);
        gpu.destroy_texture(hair_fringe_tex);
        gpu.destroy_texture(tilted_nrm);
        gpu.destroy_texture(orm_tex);
        gpu.destroy_mesh(quad);
        gpu.destroy_target(target);
        let errors = validation_errors(&test, gpu);
        assert!(errors.is_empty(), "{test}: validation errors: {errors:#?}");
    }
}
