#![cfg(feature = "agent")]
#![forbid(unsafe_code)]

//! Cross-domain Sight v4 verification across hard-surface vehicle, organic foliage on sloped
//! terrain, Spearman 9-view wink seam cone + tongue, and live Vulkan multi-agent MCP `sight_lab`.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use specula::launch_client::Client;
use specula::sight_measure::{measure_mesh_to_heightfield, measure_meshes, MeasureMesh};
use specula_anim::facial::{preset_au, solve_blendshape_weights, Au, AuState, FaceBones, SideMask};
use specula_anim::math::Affine;
use specula_anim::Skeleton;
use specula_asset_ir::{AlphaModeIR, AssetIR, GeometryIR, MaterialSlotIR, SubmeshIR};
use specula_core::math::Mat4;
use specula_core::{dmath, Json};
use specula_model::math3;
use specula_model::recipe::{build, BuildParams};
use specula_model::style::Style;
use specula_sight::geom::{resolve_socket_world, skin_positions_live};
use specula_sight::passes::diagnostic_board::RealtimeFrame;
use specula_sight::{
    audit_contour_mode, audit_lod_chain, audit_seam_cone, audit_semantic_optical,
    classify_semantic_submesh, ContourMode, SeamConeOptions, SeamExpectation, SemanticClass,
};

fn mat_rgba(name: &str, rgba: [f32; 4], blend: bool) -> MaterialSlotIR {
    MaterialSlotIR {
        name: name.into(), base_color_factor: rgba,
        alpha_mode: if blend { AlphaModeIR::Blend } else { AlphaModeIR::Opaque },
        ..MaterialSlotIR::default()
    }
}

fn push_chamfer_panel(g: &mut GeometryIR, name: &str, mat: usize, lo: [f32; 3], hi: [f32; 3], bev: f32) {
    let (first, [x0, y0, z0], [x1, y1, z1]) = (g.indices.len() as u32, lo, hi);
    let (bx0, bx1, by0, by1, bz1) = (x0 + bev, x1 - bev, y0 + bev, y1 - bev, z1 - bev);
    for q in [
        [[bx0, by0, z1], [bx1, by0, z1], [bx1, by1, z1], [bx0, by1, z1]], [[x0, y0, bz1], [x1, y0, bz1], [bx1, by0, z1], [bx0, by0, z1]],
        [[bx0, by1, z1], [bx1, by1, z1], [x1, y1, bz1], [x0, y1, bz1]], [[x0, y0, bz1], [bx0, by0, z1], [bx0, by1, z1], [x0, y1, bz1]],
        [[bx1, by0, z1], [x1, y0, bz1], [x1, y1, bz1], [bx1, by1, z1]], [[x1, y0, z0], [x0, y0, z0], [x0, y1, z0], [x1, y1, z0]],
        [[x1, y0, bz1], [x1, y0, z0], [x1, y1, z0], [x1, y1, bz1]], [[x0, y0, z0], [x0, y0, bz1], [x0, y1, bz1], [x0, y1, z0]],
        [[x0, y1, bz1], [x1, y1, bz1], [x1, y1, z0], [x0, y1, z0]], [[x0, y0, z0], [x1, y0, z0], [x1, y0, bz1], [x0, y0, bz1]],
    ] {
        let (b, n) = (g.positions.len() as u32, math3::normalize(math3::tri_normal(q[0], q[1], q[2])));
        g.positions.extend_from_slice(&q); g.normals.extend_from_slice(&[n; 4]); g.indices.extend_from_slice(&[b, b + 1, b + 2, b, b + 2, b + 3]);
    }
    g.submeshes.push(SubmeshIR { name: name.into(), material_index: mat, first_index: first, index_count: g.indices.len() as u32 - first, zone_bit: None });
}

fn push_wheel_z(g: &mut GeometryIR, name: &str, mat: usize, cen: [f32; 3], r: f32, hw: f32, segs: usize) {
    let (first, b_side) = (g.indices.len() as u32, g.positions.len() as u32);
    for i in 0..=segs {
        let (s, c) = dmath::sin_cos(2.0 * core::f32::consts::PI * (i as f32 / segs as f32));
        for z in [cen[2] - hw, cen[2] + hw] { g.positions.push([cen[0] + r * c, cen[1] + r * s, z]); g.normals.push([c, s, 0.0]); }
    }
    for i in 0..segs as u32 { let k = b_side + i * 2; g.indices.extend_from_slice(&[k, k + 2, k + 3, k, k + 3, k + 1]); }
    for (sign, z) in [(-1.0f32, cen[2] - hw), (1.0f32, cen[2] + hw)] {
        let c_idx = g.positions.len() as u32;
        g.positions.push([cen[0], cen[1], z]); g.normals.push([0.0, 0.0, sign]);
        let rim = g.positions.len() as u32;
        for i in 0..=segs {
            let (s, c) = dmath::sin_cos(2.0 * core::f32::consts::PI * (i as f32 / segs as f32));
            g.positions.push([cen[0] + r * c, cen[1] + r * s, z]); g.normals.push([0.0, 0.0, sign]);
        }
        for i in 0..segs as u32 { g.indices.extend_from_slice(&if sign > 0.0 { [c_idx, rim + i, rim + i + 1] } else { [c_idx, rim + i + 1, rim + i] }); }
    }
    g.submeshes.push(SubmeshIR { name: name.into(), material_index: mat, first_index: first, index_count: g.indices.len() as u32 - first, zone_bit: None });
}

fn submesh_to_measure(ir: &AssetIR, name: &str) -> MeasureMesh {
    let sm = ir.geometry.submeshes.iter().find(|s| s.name == name).expect("submesh");
    let (s, e) = (sm.first_index as usize, (sm.first_index + sm.index_count) as usize);
    MeasureMesh { name: name.into(), positions: ir.geometry.positions.clone(), indices: ir.geometry.indices[s..e].to_vec(), world_xform: Mat4::IDENTITY }
}

fn build_vehicle_ir(gap_m: f32) -> AssetIR {
    let mut a = AssetIR::new("vehicle_assembly");
    a.materials = vec![mat_rgba("paint", [0.22, 0.34, 0.48, 1.0], false), mat_rgba("tire", [0.12, 0.12, 0.13, 1.0], false), mat_rgba("road", [0.24, 0.24, 0.25, 1.0], false)];
    push_chamfer_panel(&mut a.geometry, "chassis_panel", 0, [-0.042, 0.22, -0.012], [0.0, 0.30, 0.012], 0.0002);
    push_chamfer_panel(&mut a.geometry, "door_panel", 0, [gap_m, 0.22, -0.012], [0.042 + gap_m, 0.30, 0.012], 0.0002);
    push_wheel_z(&mut a.geometry, "wheel", 1, [0.0, 0.1604, -0.14], 0.16, 0.042, 60);
    push_chamfer_panel(&mut a.geometry, "ground_slab", 2, [-0.02, -0.025, -0.182], [0.02, 0.0, -0.098], 0.0001);
    a
}

#[test]
fn domain1_hard_surface_mechanical_vehicle_assembly() {
    let veh = build_vehicle_ir(0.003);
    let (_, ctr) = audit_contour_mode(&veh, &veh.geometry.positions, ContourMode::HardSurface { crease_angle_deg: 30.0 }, 256);
    println!("DOMAIN1 contour: passed={} patches={} creases={} kink={:.2}deg g2={:.2}deg zebra={:.4}",
        ctr.passed, ctr.smooth_patch_count, ctr.crease_edge_count, ctr.max_intra_patch_kink_deg, ctr.max_intra_patch_g2_jump_deg, ctr.max_zebra_kink_ratio);
    assert!(ctr.passed && ctr.crease_edge_count > 0 && ctr.smooth_patch_count > 0, "hard-surface failed: {:?}", ctr.failure_reasons);

    let shut_exp = SeamExpectation::GapBand { part_a: "chassis_panel".into(), part_b: "door_panel".into(), min_gap_mm: 2.0, max_gap_mm: 5.0 };
    let shut_opts = SeamConeOptions {
        tile_size: 256, min_px_per_mm: 2.0, seam_normal: Some([0.0, 0.0, 1.0]), seam_tangent: Some([0.0, 1.0, 0.0]),
        zone_box: Some(([-0.045, 0.215, -0.016], [0.048, 0.305, 0.016])), ..Default::default()
    };
    let gap_ok = audit_seam_cone(&veh, &veh.geometry.positions, &shut_exp, &shut_opts);
    println!("DOMAIN1 shutline_3mm: passed={} min_gap={:.2}mm rim_gap={:.2}mm px/mm={:.2}", gap_ok.passed, gap_ok.rim_min_gap_mm, gap_ok.rim_gap_mm, gap_ok.px_per_mm);
    assert!(gap_ok.passed && gap_ok.px_per_mm >= 2.0, "3mm shutline failed: {:?}", gap_ok.failure_reasons);

    let veh_tight = build_vehicle_ir(0.0005);
    let gap_bad = audit_seam_cone(&veh_tight, &veh_tight.geometry.positions, &shut_exp, &shut_opts);
    println!("DOMAIN1 shutline_0.5mm_neg: passed={} min_gap={:.2}mm", gap_bad.passed, gap_bad.rim_min_gap_mm);
    assert!(!gap_bad.passed, "0.5mm shutline negative control must fail");

    let c_exp = SeamExpectation::ContactBand { part_a: "wheel".into(), part_b: "ground_slab".into(), max_gap_mm: 2.0, max_pen_mm: 0.5 };
    let c_opts = SeamConeOptions {
        tile_size: 256, min_px_per_mm: 2.0, seam_normal: Some([0.0, 0.0, 1.0]), seam_tangent: Some([1.0, 0.0, 0.0]),
        zone_box: Some(([-0.022, -0.028, -0.186], [0.022, 0.028, -0.095])), ..Default::default()
    };
    let contact = audit_seam_cone(&veh, &veh.geometry.positions, &c_exp, &c_opts);
    let cal = measure_meshes(&submesh_to_measure(&veh, "wheel"), &submesh_to_measure(&veh, "ground_slab"));
    println!("DOMAIN1 wheel_ground: cone_pass={} rim_gap={:.2}mm px/mm={:.2} | caliper dist={:.3}mm x_tris={}",
        contact.passed, contact.rim_gap_mm, contact.px_per_mm, cal.min_distance_mm, cal.intersecting_tri_pairs);
    assert!(contact.passed && contact.px_per_mm >= 2.0, "wheel contact failed: {:?}", contact.failure_reasons);
    assert!(cal.min_distance_mm < 1.0 && cal.intersecting_tri_pairs == 0);
}

fn terrain_y(x: f32, z: f32) -> f32 { 0.25 * x - 0.15 * z }

fn build_tree_ir(su: usize, sv: usize, root_off: f32) -> AssetIR {
    let mut a = AssetIR::new(format!("tree_{su}x{sv}"));
    a.materials = vec![mat_rgba("bark", [0.28, 0.20, 0.14, 1.0], false), mat_rgba("foliage", [0.18, 0.34, 0.15, 1.0], false)];
    let (g, row, cx, cz) = (&mut a.geometry, (su + 1) as u32, 0.6f32, -0.4f32);
    let (first_t, b0) = (g.indices.len() as u32, g.positions.len() as u32);
    for r in 0..=6usize {
        let (t, rad) = (r as f32 / 6.0, 0.11 * (1.0 - 0.42 * (r as f32 / 6.0)));
        for i in 0..=su {
            let (s, c) = dmath::sin_cos(2.0 * core::f32::consts::PI * (i as f32 / su as f32));
            let (x, z) = (cx + rad * c, cz + rad * s);
            g.positions.push([x, terrain_y(x, z) + root_off + t * 1.15, z]);
            g.normals.push([c, 0.0, s]);
        }
    }
    for r in 0..6u32 { for i in 0..su as u32 { let k = b0 + r * row + i; g.indices.extend_from_slice(&[k, k + 1, k + row + 1, k, k + row + 1, k + row]); } }
    g.submeshes.push(SubmeshIR { name: "trunk".into(), material_index: 0, first_index: first_t, index_count: g.indices.len() as u32 - first_t, zone_bit: None });
    let (first_c, bc, cy) = (g.indices.len() as u32, g.positions.len() as u32, terrain_y(cx, cz) + root_off + 1.50);
    for iv in 0..=sv {
        let (sp, cp) = dmath::sin_cos(core::f32::consts::PI * (iv as f32 / sv as f32));
        for iu in 0..=su {
            let th = 2.0 * core::f32::consts::PI * (iu as f32 / su as f32);
            let (st, ct) = dmath::sin_cos(th);
            let r = 0.52 * (1.0 + 0.06 * dmath::sin(3.0 * th) * sp + 0.04 * dmath::cos(5.0 * th + 1.1) * sp);
            g.positions.push([cx + r * sp * ct, cy + r * cp * 0.85, cz + r * sp * st]);
            g.normals.push(math3::normalize([sp * ct, cp, sp * st]));
        }
    }
    for iv in 0..sv as u32 { for iu in 0..su as u32 { let k = bc + iv * row + iu; g.indices.extend_from_slice(&[k, k + row, k + row + 1, k, k + row + 1, k + 1]); } }
    g.submeshes.push(SubmeshIR { name: "canopy".into(), material_index: 1, first_index: first_c, index_count: g.indices.len() as u32 - first_c, zone_bit: None });
    a
}

fn build_feathered_foliage_ir() -> AssetIR {
    let freqs: [(f32, f32, f32); 12] = [
        (3.0, 0.032, 0.4), (5.0, 0.028, 1.7), (7.0, 0.024, 2.9), (10.0, 0.021, 0.8),
        (13.0, 0.019, 4.1), (17.0, 0.017, 2.2), (21.0, 0.015, 5.0), (26.0, 0.014, 1.1),
        (31.0, 0.013, 3.6), (37.0, 0.012, 0.3), (43.0, 0.011, 2.7), (51.0, 0.010, 4.4),
    ];
    let layers = [("core", 1.00, 0.38, 0.04), ("mid_a", 0.78, 0.43, 0.02), ("mid_b", 0.56, 0.48, 0.0), ("outer", 0.34, 0.53, -0.02), ("tips", 0.16, 0.58, -0.04)];
    let mut a = AssetIR::new("organic_foliage");
    for (li, &(name, alpha, base_r, z)) in layers.iter().enumerate() {
        a.materials.push(mat_rgba(name, [0.22, 0.42, 0.18, alpha], alpha < 0.99));
        let (first, c_idx) = (a.geometry.indices.len() as u32, a.geometry.positions.len() as u32);
        a.geometry.positions.push([0.0, 0.0, z]);
        a.geometry.normals.push([0.0, 0.0, 1.0]);
        let rim = a.geometry.positions.len() as u32;
        for i in 0..=192usize {
            let ang = 2.0 * core::f32::consts::PI * (i as f32 / 192.0);
            let r = (base_r + freqs.iter().map(|&(f, amp, ph)| dmath::sin(ang * f + ph) * amp).sum::<f32>()).max(0.05);
            let (s, c) = dmath::sin_cos(ang);
            a.geometry.positions.push([r * c, r * s, z]);
            a.geometry.normals.push([0.0, 0.0, 1.0]);
        }
        for i in 0..192u32 { a.geometry.indices.extend_from_slice(&[c_idx, rim + i, rim + i + 1]); }
        a.geometry.submeshes.push(SubmeshIR { name: name.into(), material_index: li, first_index: first, index_count: a.geometry.indices.len() as u32 - first, zone_bit: None });
    }
    a
}

#[test]
fn domain2_organic_tree_foliage_on_sloped_terrain() {
    let measure_at = |off: f32| {
        let ir = build_tree_ir(24, 12, off);
        measure_mesh_to_heightfield(&MeasureMesh { name: "tree".into(), positions: ir.geometry.positions, indices: ir.geometry.indices, world_xform: Mat4::IDENTITY }, "hill", |x, z| Some(terrain_y(x, z)))
    };
    let (grounded, floating, buried) = (measure_at(0.0004), measure_at(0.150), measure_at(-0.040));
    println!("DOMAIN2 terrain: grounded={:.2}mm(x={}) floating={:.2}mm(x={}) buried={:.2}mm(pen={:.2}mm,x={})",
        grounded.terrain_clearance_mm.unwrap(), grounded.intersecting_tri_pairs, floating.terrain_clearance_mm.unwrap(),
        floating.intersecting_tri_pairs, buried.terrain_clearance_mm.unwrap(), buried.max_penetration_mm, buried.intersecting_tri_pairs);
    assert!((0.0..=1.0).contains(&grounded.terrain_clearance_mm.unwrap()) && grounded.intersecting_tri_pairs == 0);
    assert!((floating.terrain_clearance_mm.unwrap() - 150.0).abs() < 0.5 && floating.intersecting_tri_pairs == 0);
    assert!(buried.terrain_clearance_mm.unwrap() < -35.0 && buried.intersecting_tri_pairs > 0);

    let fol = build_feathered_foliage_ir();
    let (_, org) = audit_contour_mode(&fol, &fol.geometry.positions, ContourMode::Organic, 224);
    println!("DOMAIN2 organic: passed={} oct={} ent={:.3} peak={:.3} rms={:.2}px grad={:.3}",
        org.passed, org.active_octaves, org.spectral_entropy, org.max_spectral_peak_ratio, org.boundary_rms_px, org.max_alpha_grad);
    assert!(org.passed && org.active_octaves >= 2, "organic failed: {:?}", org.failure_reasons);

    let (lod0, lod1) = (build_tree_ir(32, 16, 0.0), build_tree_ir(24, 12, 0.0));
    let (_, lod) = audit_lod_chain(&[("LOD0", &lod0), ("LOD1", &lod1)], 256);
    println!("DOMAIN2 lod_chain: passed={} rms={:.2}mm haus={:.2}mm iou={:.1}% nrm_p95={:.2}deg",
        lod.passed, lod.worst_rms_surface_delta_mm, lod.levels[0].hausdorff_max_mm, lod.worst_silhouette_iou_pct, lod.worst_p95_normal_drift_deg);
    assert!(lod.passed, "LOD chain failed: {:?}", lod.levels[0].failure_reasons);
}

const SPEARMAN_STYLE: &str = r##"{"palette":{"skin":"#b3907c"},"materials":{"skin_warrior":{"color":"#b3907c","roughness":0.98,"specular":0.22,"skin":{"preset":"fitzpatrick_3","scatter_strength":0.45,"dual_spec_lobe":0.20}}}}"##;
const SPEARMAN_RECIPE: &str = r##"{"name":"ancient_spearman_sight","rig":{"homo":{"sex":"male","stature":1.80,"build":-0.25,"age":20,"traits":{"shoulders":0.58,"chest":1.10,"waist":-1.35,"hips":-0.75,"biceps":1.15,"neck":0.85,"thighs":0.65,"calves":0.85},"overrides":{"torso_waist":0.91,"torso_hips":0.92,"eye.spacing":0.064,"eye.opening":0.0288,"eye.height":0.0104,"eye.tilt":3.5,"nose.length":0.054,"nose.projection":0.0160,"nose.breadth":0.035,"nose.root":0.014,"mouth.breadth":0.052,"mouth.red_upper":0.0095,"mouth.red_lower":0.0120,"mouth.upper_protrusion":0.0067,"mouth.lower_protrusion":0.0030,"mouth.sulcus_depth":0.0052,"jaw.breadth":0.114,"brow.ridge":0.009,"brow.length":0.0442,"cheek.prominence":0.013,"ear.length":0.0642,"ear.tilt":15.0,"ear.protrusion":0.018,"iris_ratio":0.475},"expressions_full":true,"hands":true}},"parts":[{"name":"body","material":"skin_warrior","shape":{"op":"homo_body","sex":"male","stature":1.80,"build":-0.25,"age":20,"traits":{"shoulders":0.58,"chest":1.10,"waist":-1.35,"hips":-0.75,"biceps":1.15,"neck":0.85,"thighs":0.65,"calves":0.85},"overrides":{"torso_waist":0.91,"torso_hips":0.92,"eye.spacing":0.064,"eye.opening":0.0288,"eye.height":0.0104,"eye.tilt":3.5,"nose.length":0.054,"nose.projection":0.0160,"nose.breadth":0.035,"nose.root":0.014,"mouth.breadth":0.052,"mouth.red_upper":0.0095,"mouth.red_lower":0.0120,"mouth.upper_protrusion":0.0067,"mouth.lower_protrusion":0.0030,"mouth.sulcus_depth":0.0052,"jaw.breadth":0.114,"brow.ridge":0.009,"brow.length":0.0442,"cheek.prominence":0.013,"ear.length":0.0642,"ear.tilt":15.0,"ear.protrusion":0.018,"iris_ratio":0.475},"subdiv":1,"head_detail":true,"muscle":0.85,"stubble":0.72,"expressions_full":true,"hands":true,"colors":{"skin":"#b3907c","lip":"#916658","iris":"#3c2616"},"surface_tier":"atlas","atlas_size":512}}]}"##;

fn pose_spearman(ir: &AssetIR, lib: &specula_model::morph::BlendshapeLibrary, skel: &Skeleton, st: &AuState) -> Vec<[f32; 3]> {
    let (mut morphed, mut nrms) = (ir.clone(), ir.geometry.normals.clone());
    let wmap = solve_blendshape_weights(st, [0.0; 2], [0.0; 2]).to_weight_map(1e-4);
    lib.eval_library_cpu(&wmap, &mut morphed.geometry.positions, Some(&mut nrms));
    morphed.geometry.normals = nrms;
    let (mut deltas, mut pose) = (Vec::new(), skel.rest_pose());
    FaceBones::of(skel).solve_hybrid(st, None, &mut deltas);
    FaceBones::apply_to_pose(&deltas, &mut pose);
    let (mut mb, mut skin) = (Vec::with_capacity(skel.len()), Vec::with_capacity(skel.len()));
    skel.model_space(&pose, &mut mb);
    skel.skin_matrices(&mb, &mut skin);
    skin_positions_live(&morphed, &skin.iter().map(Affine::to_cols_array).collect::<Vec<_>>(), Affine::IDENTITY.to_cols_array())
}

fn world_landmarks(ir: &AssetIR) -> BTreeMap<String, [f32; 3]> {
    ir.sockets.iter().map(|s| (s.name.clone(), resolve_socket_world(ir, s).0)).collect()
}

fn split_left_eye_submeshes(ir: &AssetIR, y_seam: f32) -> AssetIR {
    let tris = ir.geometry.indices.as_chunks::<3>().0;
    let t_loop: Vec<Option<String>> = ir.provenance.as_ref().map_or_else(
        || vec![None; tris.len()],
        |p| p.tri_to_loop_map(tris.len()).into_iter().map(|o| o.map(str::to_owned)).collect(),
    );
    let mut buckets: [Vec<u32>; 4] = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
    for sm in &ir.geometry.submeshes {
        let mn = ir.materials.get(sm.material_index).map_or("", |m| m.name.as_str());
        let cls = classify_semantic_submesh(&sm.name, mn);
        let (s, e) = ((sm.first_index as usize) / 3, ((sm.first_index + sm.index_count) as usize) / 3);
        for (ti, &t) in tris.iter().enumerate().take(e.min(tris.len())).skip(s) {
            let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
            let cen = math3::scale(math3::add(math3::add(ir.geometry.positions[a], ir.geometry.positions[b]), ir.geometry.positions[c]), 1.0 / 3.0);
            let lp = t_loop.get(ti).and_then(|o| o.as_deref());
            let bi = if cls == SemanticClass::Eye && cen[0] > 0.005 { 2 }
            else if cls == SemanticClass::Skin && cen[0] > 0.005 {
                match lp {
                    Some("face.eyelid_upper") => 0,
                    Some("face.eyelid_lower") => 1,
                    Some("face.eye_socket") => 3,
                    _ => if cen[1] >= y_seam { 0 } else { 1 },
                }
            } else { 3 };
            buckets[bi].extend_from_slice(&t);
        }
    }
    let mut out = ir.clone();
    out.geometry.indices.clear();
    out.geometry.submeshes.clear();
    for (name, idxs) in [("upper_lid_l", &buckets[0]), ("lower_lid_l", &buckets[1]), ("eyeball_l", &buckets[2]), ("other", &buckets[3])] {
        if idxs.is_empty() { continue; }
        let first = out.geometry.indices.len() as u32;
        out.geometry.indices.extend_from_slice(idxs);
        out.geometry.submeshes.push(SubmeshIR { name: name.into(), material_index: 0, first_index: first, index_count: idxs.len() as u32, zone_bit: None });
    }
    out
}

#[test]
fn domain3_spearman_nine_view_wink_seam_cone_and_tongue() {
    let style = Style::parse(SPEARMAN_STYLE).expect("style");
    let built = build(SPEARMAN_RECIPE, &BuildParams::new(&style)).expect("build spearman");
    let skel = Skeleton::from_rig(built.rig.as_ref().expect("rig")).expect("skel");
    let ir = AssetIR::from_specula_model(&built, Some(&skel)).expect("AssetIR");
    let lib = built.extras.blendshapes.as_ref().expect("73-shape blendshapes");
    let lm = world_landmarks(&ir);
    let pupil_l = lm.get("head.eye_l.pupil").copied().expect("head.eye_l.pupil landmark");
    let stom = lm.get("head.mouth.stomion").copied().expect("head.mouth.stomion landmark");

    let tongue_sms: Vec<&str> = ir.geometry.submeshes.iter().filter_map(|sm| {
        let mn = ir.materials.get(sm.material_index).map_or("", |m| m.name.as_str());
        if sm.name.contains("__specula_mouth_tongue") || mn.contains("__specula_mouth_tongue") {
            assert_eq!(classify_semantic_submesh(&sm.name, mn), SemanticClass::MouthInterior);
            assert_ne!(classify_semantic_submesh(&sm.name, mn), SemanticClass::Teeth);
            Some(sm.name.as_str())
        } else { None }
    }).collect();
    assert!(!tongue_sms.is_empty(), "Spearman must carry __specula_mouth_tongue");

    let mut shout_au = preset_au("angry").expect("angry");
    for (au, v) in [(Au::Au17, 0.55), (Au::Au23, 0.0), (Au::Au24, 0.0), (Au::Au10, 1.0), (Au::Au16, 1.0), (Au::Au20, 0.95), (Au::Au25, 1.0), (Au::Au26, 0.75), (Au::Au27, 1.0)] { shout_au.set(au, v); }
    shout_au.clamp_all();
    let shout_pos = pose_spearman(&ir, lib, &skel, &shout_au);
    let dummy = vec![128u8; 256 * 256 * 4];
    let frame = RealtimeFrame { rgba: &dummy, width: 256, height: 256, caption: "" };
    let (eye, tgt) = ([stom[0], stom[1] - 0.002, stom[2] + 0.16], [stom[0], stom[1] - 0.004, stom[2] - 0.02]);
    let rest_opt = audit_semantic_optical(&ir, &ir.geometry.positions, frame, eye, tgt, 24.0);
    let shout_opt = audit_semantic_optical(&ir, &shout_pos, frame, eye, tgt, 24.0);
    let tg_px = |r: &specula_sight::SemanticOpticalReport| -> u32 { r.per_submesh.iter().filter(|(k, _)| tongue_sms.contains(&k.as_str())).map(|(_, v)| v.pixel_count).sum() };
    let (rest_tg, shout_tg) = (tg_px(&rest_opt), tg_px(&shout_opt));
    println!("DOMAIN3 tongue: submeshes={tongue_sms:?} rest_px={rest_tg} shout_px={shout_tg} shout_teeth_px={} shout_mouth_int_px={}", shout_opt.teeth_pixel_count, shout_opt.mouth_interior_pixel_count);
    assert_eq!(rest_tg, 0, "tongue must be 0 px at closed rest");
    assert!(shout_tg > 0 && shout_opt.teeth_pixel_count > 0, "tongue & teeth must be visible in shouting_rage");

    let mut wink_au = AuState::zero();
    wink_au.set_masked(Au::Au46, SideMask::Left, 1.0);
    let wink_pos = pose_spearman(&ir, lib, &skel, &wink_au);
    let ei_l = lm.get("head.eye_l.inner").copied().expect("head.eye_l.inner");
    let eo_l = lm.get("head.eye_l.outer").copied().expect("head.eye_l.outer");
    let eu_l = lm.get("head.eye_l.upper").copied().expect("head.eye_l.upper");
    let el_l = lm.get("head.eye_l.lower").copied().expect("head.eye_l.lower");
    let y_seam = 0.24 * eu_l[1] + 0.76 * el_l[1];
    let wink_ir = split_left_eye_submeshes(&ir, y_seam);
    let exp = SeamExpectation::SealedOccluder { occluder_a: "upper_lid_l".into(), occluder_b: "lower_lid_l".into(), interior_target: "eyeball_l".into(), min_target_area_px: 100 };
    let opts = SeamConeOptions {
        tile_size: 256, min_px_per_mm: 2.0, seam_normal: Some([0.0, 0.0, 1.0]), seam_tangent: Some([1.0, 0.0, 0.0]),
        zone_box: Some(([ei_l[0] + 0.001, y_seam - 0.0009, pupil_l[2] - 0.007], [eo_l[0] - 0.001, y_seam + 0.0009, pupil_l[2] + 0.010])),
        ..Default::default()
    };
    let cone = audit_seam_cone(&wink_ir, &wink_pos, &exp, &opts);
    println!("DOMAIN3 wink_9view (pupil_l={pupil_l:?} ei_l={ei_l:?} eo_l={eo_l:?}): passed={} worst_leak_px={} worst_view={} rim_min_gap={:.3}mm rim_gap={:.3}mm rim_max_pen={:.3}mm border_step={:.3}mm px/mm={:.2} unocc_target_px={} reasons={:?} hotspots={:?}",
        cone.passed, cone.worst_leak_px, cone.worst_leak_view, cone.rim_min_gap_mm, cone.rim_gap_mm, cone.rim_max_pen_mm, cone.border_depth_step_mm, cone.px_per_mm, cone.min_unoccluded_target_area_px, cone.failure_reasons, cone.hotspots);
    for v in &cone.views {
        println!("  view {:10} (yaw={:+5.1}, pitch={:+5.1}): leak_px={} unocc_px={} step={:.2}mm", v.label, v.yaw_deg, v.pitch_deg, v.leak_px, v.unoccluded_target_area_px, v.border_depth_step_mm);
    }
    assert!(cone.px_per_mm >= 2.0, "under-resolved: {:.2}px/mm", cone.px_per_mm);
    assert_eq!(cone.worst_leak_px, 0, "9-view wink leaked {} px at {}", cone.worst_leak_px, cone.worst_leak_view);
    assert!(cone.passed, "9-view wink seam cone failed: {:?}", cone.failure_reasons);
}

const LIVE_STYLE: &str = r##"{"palette":{"stone":"#7c7266","bronze":"#9e7744"},"materials":{"carved_stone":{"color":"#7c7266","roughness":0.84,"specular":0.14},"brushed_bronze":{"color":"#9e7744","roughness":0.34,"metallic":0.82,"specular":0.72}}}"##;
const LIVE_RECIPE: &str = r##"{"recipe":1,"name":"audit_pedestal","lods":[],"textures":{"stone_tex":{"texgraph":1,"name":"stone_tex","size":128,"seed":7,"nodes":{"n":{"op":"noise","kind":"fbm","scale":8,"octaves":3,"seed":7},"c":{"op":"blend","a":{"color":"#585148"},"b":{"color":"#9a8f80"},"mode":"mix","mask":"n"},"r":{"op":"levels","in":"n","out_range":[0.42,0.92]}},"outputs":{"base_color":"c","height":"n","normal_strength":1.8,"roughness":"r","metallic":0,"ao":{"radius":2,"strength":0.25}}}},"parts":[{"name":"plinth","material":"carved_stone","texture":"stone_tex","shape":{"op":"box","size":[1.2,0.6,1.2]}},{"name":"totem","material":"brushed_bronze","shape":{"op":"cylinder","radius":0.28,"height":0.9,"sides":24},"ops":[{"op":"move","by":[0,0.6,0]}]}]}"##;
const LIVE_SEAM_RECIPE: &str = r##"{"recipe":1,"name":"seam_pair","lods":[],"parts":[{"name":"lower_panel","material":"carved_stone","shape":{"op":"box","size":[0.04,0.02,0.008]}},{"name":"upper_panel","material":"brushed_bronze","shape":{"op":"box","size":[0.04,0.02,0.008]},"ops":[{"op":"move","by":[0,0.0202,0]}]}]}"##;

struct LiveServer { child: Child, port: u16, dir: PathBuf, stderr: std::sync::Arc<std::sync::Mutex<Vec<String>>> }

impl LiveServer {
    fn start(tag: &str) -> Option<Self> {
        if !specula_gpu::is_available() { eprintln!("SKIPPED live_vulkan_sight_lab: Vulkan unavailable"); return None; }
        let dir = std::env::temp_dir().join(format!("sp-sightv4-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let proj = dir.join("project");
        for (rel, txt) in [("assets/style.json", LIVE_STYLE), ("assets/recipes/pedestal.json", LIVE_RECIPE), ("assets/recipes/seam_pair.json", LIVE_SEAM_RECIPE)] {
            let p = proj.join(rel); std::fs::create_dir_all(p.parent().unwrap()).unwrap(); std::fs::write(p, txt).unwrap();
        }
        let at = |n: &str| dir.join(n).display().to_string();
        let mut child = Command::new(env!("CARGO_BIN_EXE_specula"))
            .args(["--headless", "--port", "0", "--tools-default", "core", "--response-format", "detailed", "--reviewer", "sk1", "--settings", &at("settings"), "--captures", &at("captures"), "--worlds", &at("worlds"), "--cache", &at("cache"), "--trace", &at("trace"), "--project"])
            .arg(&proj).current_dir(&dir).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().expect("spawn specula");
        let ((tx, rx), stderr_buf) = (mpsc::channel::<String>(), std::sync::Arc::new(std::sync::Mutex::new(Vec::new())));
        let (sink, stderr) = (stderr_buf.clone(), child.stderr.take().unwrap());
        std::thread::spawn(move || { for l in BufReader::new(stderr).lines().map_while(Result::ok) { if let Ok(mut g) = sink.lock() { g.push(l.clone()); } let _ = tx.send(l); } });
        let deadline = Instant::now() + Duration::from_secs(180);
        let port = loop {
            if let Ok(Some(_)) = child.try_wait() { return None; }
            let rem = deadline.saturating_duration_since(Instant::now());
            if rem.is_zero() { let _ = child.kill(); let _ = child.wait(); return None; }
            if let Ok(line) = rx.recv_timeout(rem.min(Duration::from_millis(200))) {
                if let Some(pos) = line.find("MCP at http://127.0.0.1:") {
                    if let Ok(p) = line[pos + 24..].chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse::<u16>() {
                        std::thread::spawn(move || for _ in rx {}); break p;
                    }
                }
            }
        };
        Some(Self { child, port, dir, stderr: stderr_buf })
    }
}

impl Drop for LiveServer {
    fn drop(&mut self) {
        if std::thread::panicking() {
            eprintln!("--- ENGINE EXIT: {:?} ---", self.child.try_wait());
            if let Ok(g) = self.stderr.lock() { eprintln!("--- ENGINE STDERR ---\n{}", g.join("\n")); }
        }
        let _ = self.child.kill(); let _ = self.child.wait(); let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn call_ok(c: &mut Client, tool: &str, args: Json) -> Json {
    let ans = c.call(tool, args).expect("MCP call");
    assert!(!ans.is_error, "{tool} returned error: {}", ans.text);
    Json::parse(&ans.text).unwrap_or_else(|e| panic!("{tool} non-JSON ({e:?}): {}", ans.text))
}

fn has_tool(c: &mut Client, name: &str) -> bool {
    c.tools().expect("tools/list").iter().any(|t| t.get("name").and_then(Json::as_str) == Some(name))
}

#[test]
fn live_vulkan_sight_lab_multistream_probe_aov_clarify() {
    let Some(srv) = LiveServer::start("lab") else { return };
    let (mut b1, mut sk1) = (Client::new(srv.port, false, Duration::from_secs(90)), Client::new(srv.port, false, Duration::from_secs(90)));
    b1.connect("builder_client").expect("b1 connect");
    sk1.connect("skeptic_client").expect("sk1 connect");

    call_ok(&mut b1, "agent_hello", Json::obj([("name", Json::from("b1")), ("role", Json::from("builder"))]));
    call_ok(&mut sk1, "agent_hello", Json::obj([("name", Json::from("sk1")), ("role", Json::from("sight_skeptic"))]));
    assert!(!has_tool(&mut b1, "sight_probe"), "builder must NOT auto-list sight_lab");
    assert!(has_tool(&mut sk1, "sight_probe") && has_tool(&mut sk1, "sight_stream"), "sight_skeptic must auto-list sight_lab");
    call_ok(&mut b1, "tools_activate", Json::obj([("tools", Json::arr([Json::from("sight_lab")]))]));
    assert!(has_tool(&mut b1, "sight_probe") && has_tool(&mut b1, "sight_stream"));

    call_ok(&mut b1, "world_env", Json::obj([("sun_direction", Json::arr([Json::from(-0.5), Json::from(-0.8), Json::from(-0.4)])), ("shadow", Json::obj([("enabled", Json::Bool(true))]))]));
    call_ok(&mut b1, "model_build", Json::obj([("recipe", Json::from("recipes/pedestal.json"))]));
    call_ok(&mut b1, "model_build", Json::obj([("recipe", Json::from("recipes/seam_pair.json"))]));
    call_ok(&mut b1, "world_spawn", Json::obj([("name", Json::from("ground")), ("shape", Json::from("cube")), ("position", Json::arr([Json::from(0.0), Json::from(-0.05), Json::from(0.0)])), ("scale", Json::arr([Json::from(2.0), Json::from(0.1), Json::from(2.0)])), ("color", Json::from("#58524a"))]));
    call_ok(&mut b1, "world_spawn", Json::obj([("name", Json::from("key_light")), ("shape", Json::from("group")), ("position", Json::arr([Json::from(2.4), Json::from(3.2), Json::from(2.4)])), ("light", Json::obj([("color", Json::from("#fff2dc")), ("intensity", Json::from(2.4)), ("range", Json::from(14.0))]))]));
    call_ok(&mut b1, "world_spawn", Json::obj([("name", Json::from("pedestal")), ("shape", Json::from("model")), ("recipe", Json::from("recipes/pedestal.json")), ("position", Json::arr([Json::from(0.0), Json::from(0.0), Json::from(0.0)]))]));
    call_ok(&mut b1, "world_spawn", Json::obj([("name", Json::from("seam_pair")), ("shape", Json::from("model")), ("recipe", Json::from("recipes/seam_pair.json")), ("position", Json::arr([Json::from(5.0), Json::from(0.0), Json::from(0.0)]))]));

    let cam = || vec![
        ("width", Json::from(256)), ("height", Json::from(256)), ("fov_y_deg", Json::from(45.0)),
        ("eye", Json::arr([Json::from(0.0), Json::from(1.0), Json::from(3.2)])),
        ("target", Json::arr([Json::from(0.0), Json::from(0.65), Json::from(0.0)])),
    ];

    let mut p_args = cam();
    p_args.extend([("pixels", Json::arr([Json::arr([Json::from(128), Json::from(128)])])), ("include_aov", Json::Bool(true))]);
    let probe = call_ok(&mut sk1, "sight_probe", Json::obj(p_args));
    let hit = &probe.get("hits").and_then(Json::as_array).expect("hits")[0];
    println!("LIVE sight_probe: {hit}");
    assert_eq!(hit.get("hit").and_then(Json::as_bool), Some(true));
    assert!(hit.get("world_pos_m").and_then(Json::as_array).is_some_and(|w| w.len() == 3 && w.iter().all(|v| v.as_f64().is_some_and(f64::is_finite))));
    assert!(hit.get("triangle_idx").and_then(Json::as_u64).is_some());
    assert!(hit.get("barycentrics").and_then(Json::as_array).is_some_and(|a| a.len() == 3));
    assert!(hit.get("geo_normal").and_then(Json::as_array).is_some_and(|a| a.len() == 3));
    let prov = hit.get("provenance_handle").and_then(Json::as_str).unwrap_or("");
    assert!(!prov.is_empty());

    let mut a_args = cam();
    a_args.push(("channels", Json::arr(["pbr", "geo_clay", "clay", "geo_normals", "normals", "albedo", "orm", "diffuse_sss", "specular"].map(Json::from))));
    let aov = call_ok(&mut sk1, "sight_aov", Json::obj(a_args));
    let audit = aov.get("audit").expect("audit");
    let (fg_px, iou) = (audit.get("foreground_px").and_then(Json::as_u64).unwrap_or(0), audit.get("clay_lit_silhouette_iou").and_then(Json::as_f64).unwrap_or(0.0));
    let aov_path = aov.get("image").and_then(|i| i.get("path")).and_then(Json::as_str).unwrap_or("");
    println!("LIVE sight_aov: passed={:?} fg_px={fg_px} iou={iou:.4} path={aov_path}", audit.get("passed"));
    assert_eq!(audit.get("passed").and_then(Json::as_bool), Some(true), "sight_aov failed: {audit}");
    assert!(fg_px > 0 && iou > 0.85 && !aov_path.is_empty() && Path::new(aov_path).is_file());

    let mut c_args = cam();
    c_args.push(("roi", Json::arr([Json::from(96), Json::from(96), Json::from(64), Json::from(64)])));
    let clarify = call_ok(&mut sk1, "sight_clarify", Json::obj(c_args));
    let (cl, ascii) = (clarify.get("clarify").expect("clarify"), clarify.get("diff_ascii").expect("diff_ascii"));
    let primary = cl.get("primary_cause").and_then(Json::as_str).unwrap_or("");
    println!("LIVE sight_clarify: primary={primary:?} shadow={:?} geo={:?} nmap={:?} ssaa={:?} cone_leak={:?}",
        cl.get("shadow_delta"), cl.get("geo_normal_delta"), cl.get("normal_map_delta"), cl.get("ssaa_alias_delta"), cl.get("cone_class_leak_px"));
    for k in ["shadow_delta", "geo_normal_delta", "normal_map_delta", "ssaa_alias_delta", "cone_class_leak_px", "primary_cause"] { assert!(cl.get(k).is_some(), "missing {k}"); }
    assert_ne!(primary, "perspective_seam_leak", "clean pedestal must NEVER classify as perspective_seam_leak: {cl}");
    assert_eq!((ascii.get("cols").and_then(Json::as_u64), ascii.get("rows").and_then(Json::as_u64)), (Some(16), Some(16)));

    // Exercise the remaining 4 live MCP tools: sight_seam_cone, sight_contour, sight_measure, sight_lod_diff.
    let sc = call_ok(&mut sk1, "sight_seam_cone", Json::obj([
        ("path", Json::from("/seam_pair")),
        ("tile_size", Json::from(256)),
        ("min_px_per_mm", Json::from(2.0)),
        ("zone_box", Json::arr([-0.025, -0.005, -0.01, 0.025, 0.045, 0.01].map(Json::from))),
        ("seam_normal", Json::arr([0.0, 0.0, 1.0].map(Json::from))),
        ("seam_tangent", Json::arr([1.0, 0.0, 0.0].map(Json::from))),
        ("expectation", Json::obj([
            ("kind", Json::from("contact_band")),
            ("part_a", Json::from("carved_stone")),
            ("part_b", Json::from("brushed_bronze")),
            ("max_gap_mm", Json::from(1.0)),
            ("max_pen_mm", Json::from(0.5)),
        ])),
    ]));
    let sc_rep = sc.get("seam_cone").expect("seam_cone");
    println!("LIVE sight_seam_cone: {sc_rep}");
    assert_eq!(sc_rep.get("passed").and_then(Json::as_bool), Some(true), "sight_seam_cone failed: {sc_rep}");

    let ctr = call_ok(&mut sk1, "sight_contour", Json::obj([
        ("path", Json::from("/pedestal")), ("mode", Json::from("hard_surface")), ("crease_angle_deg", Json::from(30.0)), ("size", Json::from(256)),
    ]));
    let ctr_rep = ctr.get("contour").expect("contour");
    println!("LIVE sight_contour: {ctr_rep}");
    assert_eq!(ctr_rep.get("passed").and_then(Json::as_bool), Some(true), "sight_contour failed: {ctr_rep}");

    let meas = call_ok(&mut sk1, "sight_measure", Json::obj([
        ("target_a", Json::from("/pedestal")), ("target_b", Json::from("/seam_pair")), ("lod", Json::from(0)),
    ]));
    println!("LIVE sight_measure: {meas}");
    assert!(meas.get("min_distance_mm").and_then(Json::as_f64).is_some_and(|d| d > 500.0));
    assert_eq!(meas.get("intersecting_tri_pairs").and_then(Json::as_u64), Some(0));

    let ld = call_ok(&mut sk1, "sight_lod_diff", Json::obj([("path", Json::from("/pedestal")), ("size", Json::from(256))]));
    let ld_rep = ld.get("lod_diff").expect("lod_diff");
    println!("LIVE sight_lod_diff: {ld_rep}");
    assert_eq!(ld_rep.get("passed").and_then(Json::as_bool), Some(true), "sight_lod_diff failed: {ld_rep}");
    let self_rms = ld_rep.get("levels").and_then(Json::as_array).and_then(|a| a.first()).and_then(|l| l.get("rms_normal_drift_deg")).and_then(Json::as_f64).unwrap_or(99.0);
    assert!(self_rms < 0.05, "SELF_BASELINE rms_normal_drift_deg must be ~0.0, got {self_rms}");

    // Multi-agent & multi-tenant stream isolation: b1 opens, operator-granted reviewer sk1 syncs/verdicts,
    // foreign plain agent b2 is denied list/sync/open/close on b1's stream.
    let mut o_args = cam();
    o_args.extend([("action", Json::from("open")), ("name", Json::from("audit_cam")), ("channels", Json::arr([Json::from("pbr")]))]);
    call_ok(&mut b1, "sight_stream", Json::obj(o_args));

    let mut b2 = Client::new(srv.port, false, Duration::from_secs(90));
    b2.connect("foreign_builder").expect("b2 connect");
    call_ok(&mut b2, "agent_hello", Json::obj([("name", Json::from("b2")), ("role", Json::from("builder"))]));
    call_ok(&mut b2, "tools_activate", Json::obj([("tools", Json::arr([Json::from("sight_lab")]))]));
    let b2_list = call_ok(&mut b2, "sight_stream", Json::obj([("action", Json::from("list"))]));
    assert!(b2_list.get("streams").and_then(Json::as_array).is_some_and(|a| a.is_empty()), "foreign agent must not see b1's stream: {b2_list}");
    let b2_sync = b2.call("sight_stream", Json::obj([("action", Json::from("sync")), ("name", Json::from("audit_cam"))])).expect("b2 sync");
    assert!(b2_sync.is_error && b2_sync.text.contains("stream_access_denied"), "foreign agent sync must be denied: {}", b2_sync.text);
    let b2_pin = b2.call("sight_stream", Json::obj([("action", Json::from("pin")), ("name", Json::from("audit_cam")), ("pixel_uv", Json::arr([Json::from(0.5), Json::from(0.5)]))])).expect("b2 pin");
    assert!(b2_pin.is_error && b2_pin.text.contains("stream_access_denied"), "foreign agent pin must be denied: {}", b2_pin.text);
    let b2_verdict = b2.call("sight_stream", Json::obj([("action", Json::from("verdict")), ("name", Json::from("audit_cam")), ("pin_id", Json::from(1)), ("decision", Json::from("corroborate"))])).expect("b2 verdict");
    assert!(b2_verdict.is_error && b2_verdict.text.contains("stream_access_denied"), "foreign agent verdict must be denied: {}", b2_verdict.text);
    let b2_audit = b2.call("sight_stream", Json::obj([("action", Json::from("auto_audit")), ("name", Json::from("audit_cam")), ("preset", Json::from("general"))])).expect("b2 auto_audit");
    assert!(b2_audit.is_error && b2_audit.text.contains("stream_access_denied"), "foreign agent auto_audit must be denied: {}", b2_audit.text);
    let b2_close = b2.call("sight_stream", Json::obj([("action", Json::from("close")), ("name", Json::from("audit_cam"))])).expect("b2 close");
    assert!(b2_close.is_error && b2_close.text.contains("stream_access_denied"), "foreign agent close must be denied: {}", b2_close.text);
    let mut b2_overwrite = cam();
    b2_overwrite.extend([("action", Json::from("open")), ("name", Json::from("audit_cam")), ("refresh", Json::Bool(true))]);
    let b2_ov = b2.call("sight_stream", Json::obj(b2_overwrite)).expect("b2 overwrite");
    assert!(b2_ov.is_error && b2_ov.text.contains("stream_access_denied"), "foreign agent overwrite must be denied: {}", b2_ov.text);

    // Operator-granted reviewer sk1 activates reviewer authority and inspects b1's stream.
    call_ok(&mut sk1, "agent_hello", Json::obj([("name", Json::from("sk1")), ("role", Json::from("reviewer"))]));
    let sync = call_ok(&mut sk1, "sight_stream", Json::obj([
        ("action", Json::from("sync")), ("name", Json::from("audit_cam")),
        ("channels", Json::arr([Json::from("ascii"), Json::from("nodes"), Json::from("numbers")])),
    ]));
    let grid = sync.get("ascii").expect("ascii");
    assert_eq!((grid.get("cols").and_then(Json::as_u64), grid.get("rows").and_then(Json::as_u64)), (Some(48), Some(24)));
    assert_eq!((grid.get("col_range").and_then(Json::as_str), grid.get("row_range").and_then(Json::as_str)), (Some("c00..c47"), Some("r00..r23")));

    let pin = call_ok(&mut b1, "sight_stream", Json::obj([
        ("action", Json::from("pin")), ("name", Json::from("audit_cam")), ("pixel_uv", Json::arr([Json::from(0.5), Json::from(0.5)])),
        ("provenance_handle", Json::from(prov)), ("defect_class", Json::from("seam_check")), ("note", Json::from("verify plinth")),
    ]));
    assert_eq!(pin.get("by_authority").and_then(Json::as_str), Some("agent"));
    let pin_id = pin.get("pin_id").and_then(Json::as_u64).expect("pin_id");
    let verdict = call_ok(&mut sk1, "sight_stream", Json::obj([
        ("action", Json::from("verdict")), ("name", Json::from("audit_cam")), ("pin_id", Json::from(pin_id)), ("decision", Json::from("corroborate")),
        ("agent_reported", Json::obj([("foreground_px", Json::from(fg_px)), ("iou", Json::from(iou))])), ("note", Json::from("engine metrics confirmed")),
    ]));
    println!("LIVE sight_stream verdict: {verdict}");
    assert_eq!((verdict.get("by_authority").and_then(Json::as_str), verdict.get("decision").and_then(Json::as_str)), (Some("reviewer"), Some("corroborate")));
    assert!(verdict.get("agent_reported").is_some() && verdict.get("measured").is_none());

    call_ok(&mut b1, "world_set", Json::obj([("name", Json::from("pedestal")), ("position", Json::arr([Json::from(0.05), Json::from(0.0), Json::from(0.0)]))]));
    let stale = sk1.call("sight_stream", Json::obj([("action", Json::from("sync")), ("name", Json::from("audit_cam")), ("channels", Json::arr([Json::from("aov")]))])).expect("stale sync");
    println!("LIVE sight_stream stale_sync: is_error={} text={}", stale.is_error, stale.text);
    assert!(stale.is_error && stale.text.contains("snapshot_superseded"), "expected snapshot_superseded, got: {}", stale.text);

    assert_eq!(call_ok(&mut b1, "sight_stream", Json::obj([("action", Json::from("close")), ("name", Json::from("audit_cam"))])).get("closed").and_then(Json::as_bool), Some(true));
    b2.close();
    b1.close();
    sk1.close();
}
