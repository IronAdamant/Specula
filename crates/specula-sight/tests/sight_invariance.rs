//! Stratified SE(3) / Scale / Mirror / Hostile & Scene-Covariant Invariance Suite for `specula-sight`.
//!
//! - **Tier A (Strict SE(3) + Scale `±10 m` + X-mirror + Hostile Fail-Closed):**
//!   `dihedral_fairness`, `spec_check_arc`, `hand_proportions`, `seam_cone`, `taper_profile`,
//!   `loop_buckling`, `elastic_audit`.
//! - **Tier B (Scene-Covariant):**
//!   `contact_graph`, `camera_framing` (`frame_landmark_camera`), `zebra_isophote`, `lit_shelf`.

use core::f32::consts::PI;
use std::collections::BTreeMap;

use specula_asset_ir::{
    AssetIR, GeometryIR, HandleKind, JointIR, MaterialSlotIR, ProvenanceEntry, ProvenanceTableIR,
    SkeletonIR, SkinWeightsIR, SocketIR, SubmeshIR,
};
use specula_core::math::{Mat4, Vec3, Vec4};
use specula_core::{dmath, Json};
use specula_model::math3;
use specula_sight::{
    analyze_polyline_taper, audit_contact_graph, audit_dihedral_fairness, audit_facial_elasticity,
    audit_hand_proportions, audit_lit_shadow_shelf, audit_mesh_loop_buckling,
    audit_multi_angle_silhouette_3d, audit_seam_cone, audit_zebra_isophote, evaluate_spec_sheet,
    frame_landmark_camera, ContactGraphConfig, ContactPartMesh, DihedralFairnessConfig,
    ExpectedContactRule, HandProportionsConfig, HandProportionsInput, LandmarkCameraOptions,
    LandmarkCameraTarget, LitShelfConfig, MeasureSpace, MeshLoopBucklingConfig,
    MultiAngleSilhouetteConfig, Projection, SeamConeOptions, SeamExpectation, SpecRule,
    SpecRuleKind, SpecSheetV1, SpecSubjectMesh, TaperBounds, ZebraIsophoteConfig, GROUND_PART_NAME,
};

const OBLIQUE: [f32; 3] = [37.0, -23.0, 61.0];
const SHIFT_A: [f32; 3] = [9.7, -8.3, 10.0];
const SHIFT_B: [f32; 3] = [-10.0, 7.5, -9.2];
const TIER_A_CASES: [([f32; 3], [f32; 3], f32, bool); 6] = [
    (OBLIQUE, SHIFT_A, 1.0, false), ([90.0, 0.0, 0.0], SHIFT_B, 1.0, false),
    ([0.0, 90.0, 0.0], [0.0; 3], 1.0, false), (OBLIQUE, SHIFT_A, 0.5, false),
    (OBLIQUE, SHIFT_B, 2.0, false), ([0.0; 3], SHIFT_A, 1.0, true),
];

fn rot_mat(deg: [f32; 3]) -> [[f32; 3]; 3] {
    let ((sx, cx), (sy, cy), (sz, cz)) = (dmath::sin_cos(deg[0].to_radians()), dmath::sin_cos(deg[1].to_radians()), dmath::sin_cos(deg[2].to_radians()));
    let ap = |v: [f32; 3]| {
        let a = [v[0], v[1] * cx - v[2] * sx, v[1] * sx + v[2] * cx];
        let b = [a[0] * cy + a[2] * sy, a[1], -a[0] * sy + a[2] * cy];
        [b[0] * cz - b[1] * sz, b[0] * sz + b[1] * cz, b[2]]
    };
    [ap([1.0, 0.0, 0.0]), ap([0.0, 1.0, 0.0]), ap([0.0, 0.0, 1.0])]
}

fn mul_m(m: [[f32; 3]; 3], v: [f32; 3]) -> [f32; 3] { [m[0][0] * v[0] + m[1][0] * v[1] + m[2][0] * v[2], m[0][1] * v[0] + m[1][1] * v[1] + m[2][1] * v[2], m[0][2] * v[0] + m[1][2] * v[1] + m[2][2] * v[2]] }
fn xf_pt(p: [f32; 3], rot: [[f32; 3]; 3], tr: [f32; 3], sc: f32, mir: bool) -> [f32; 3] { math3::add(mul_m(rot, [if mir { -p[0] } else { p[0] } * sc, p[1] * sc, p[2] * sc]), tr) }
fn xf_dir(n: [f32; 3], rot: [[f32; 3]; 3], mir: bool) -> [f32; 3] { math3::normalize(mul_m(rot, [if mir { -n[0] } else { n[0] }, n[1], n[2]])) }
fn xf_idx(idx: &[u32], mir: bool) -> Vec<u32> { let mut out = idx.to_vec(); if mir { for t in out.as_chunks_mut::<3>().0 { t.swap(1, 2); } } out }
fn xf_asset(a: &AssetIR, rot: [[f32; 3]; 3], tr: [f32; 3], sc: f32, mir: bool) -> AssetIR {
    let mut b = a.clone();
    for p in &mut b.geometry.positions { *p = xf_pt(*p, rot, tr, sc, mir); }
    for n in &mut b.geometry.normals { *n = xf_dir(*n, rot, mir); }
    b.geometry.indices = xf_idx(&a.geometry.indices, mir);
    for s in &mut b.sockets { s.position = xf_pt(s.position, rot, tr, sc, mir); }
    b
}
fn assert_rel(actual: f32, expected: f32, rel_tol: f32, tag: &str) {
    assert!(actual.is_finite() && expected.is_finite(), "{tag}: non-finite {actual} vs {expected}");
    let err = (actual - expected).abs() / expected.abs().max(1.0);
    assert!(err <= rel_tol, "{tag}: actual={actual:.6} expected={expected:.6} rel_err={err:.6} > {rel_tol}");
}
fn assert_json_clean(j: &Json, tag: &str) { let s = j.to_string(); assert!(!s.contains("NaN") && !s.contains("inf") && !s.contains("Inf"), "{tag}: {s}"); }

fn make_box(name: &str, lo: [f32; 3], hi: [f32; 3]) -> ContactPartMesh {
    let ([x0, y0, z0], [x1, y1, z1], mut pos, mut nrm, mut idx) = (lo, hi, Vec::new(), Vec::new(), Vec::new());
    for (q, n) in [([[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]], [0.0, 0.0, 1.0]), ([[x1, y0, z0], [x0, y0, z0], [x0, y1, z0], [x1, y1, z0]], [0.0, 0.0, -1.0]), ([[x0, y1, z1], [x1, y1, z1], [x1, y1, z0], [x0, y1, z0]], [0.0, 1.0, 0.0]), ([[x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]], [0.0, -1.0, 0.0]), ([[x1, y0, z1], [x1, y0, z0], [x1, y1, z0], [x1, y1, z1]], [1.0, 0.0, 0.0]), ([[x0, y0, z0], [x0, y0, z1], [x0, y1, z1], [x0, y1, z0]], [-1.0, 0.0, 0.0])] {
        let b = pos.len() as u32; pos.extend_from_slice(&q); nrm.extend_from_slice(&[n; 4]); idx.extend_from_slice(&[b, b + 1, b + 2, b, b + 2, b + 3]);
    }
    ContactPartMesh { name: name.into(), positions: pos, normals: nrm, indices: idx }
}
fn push_quad(a: &mut AssetIR, name: &str, mat_idx: usize, pts: [[f32; 3]; 4]) {
    let (b, f, n) = (a.geometry.positions.len() as u32, a.geometry.indices.len() as u32, math3::normalize(math3::tri_normal(pts[0], pts[1], pts[2])));
    a.geometry.positions.extend_from_slice(&pts); a.geometry.normals.extend_from_slice(&[n; 4]);
    a.geometry.indices.extend_from_slice(&[b, b + 1, b + 2, b, b + 2, b + 3]);
    a.geometry.submeshes.push(SubmeshIR { name: name.into(), material_index: mat_idx, first_index: f, index_count: 6, zone_bit: None });
}

fn make_ellipsoid(rx: f32, ry: f32, rz: f32) -> AssetIR {
    let (st, sl, mut g) = (28usize, 44usize, GeometryIR::default());
    for i in 0..=st {
        let (sp, cp) = dmath::sin_cos((i as f32 / st as f32) * PI);
        for j in 0..=sl {
            let (st2, ct2) = dmath::sin_cos(if j == sl { 0.0 } else { (j as f32 / sl as f32) * 2.0 * PI });
            g.positions.push([rx * sp * st2, ry * cp, rz * sp * ct2]);
            g.normals.push(math3::normalize([sp * st2 / rx, cp / ry, sp * ct2 / rz]));
        }
    }
    let s = (sl + 1) as u32;
    for i in 0..st as u32 { for j in 0..sl as u32 {
        let a = i * s + j;
        if i > 0 { g.indices.extend_from_slice(&[a, a + s, a + 1]); }
        if (i as usize) + 1 < st { g.indices.extend_from_slice(&[a + 1, a + s, a + s + 1]); }
    } }
    g.submeshes.push(SubmeshIR { name: "skin:ear".into(), material_index: 0, first_index: 0, index_count: g.indices.len() as u32, zone_bit: None });
    let mut a = AssetIR::new("ellipsoid");
    a.geometry = g; a.materials.push(MaterialSlotIR { name: "skin".into(), ..Default::default() }); a
}

#[test]
fn tier_a_dihedral_fairness_se3_scale_mirror_and_hostile() {
    let (s38, c38) = dmath::sin_cos(38.0f32.to_radians());
    let mut a = AssetIR::new("uv_crease");
    a.geometry.positions = vec![
        [0.0, 0.0, 0.0], [0.05, 0.0, 0.0], [0.025, -0.05, 0.0],
        [0.0, 0.0, 2e-6], [0.05, 0.0, 2e-6], [0.025, 0.05 * c38, -0.05 * s38],
    ];
    a.geometry.normals = vec![math3::normalize([0.0, s38, 1.0 + c38]); 6];
    a.geometry.indices = vec![0, 1, 2, 4, 3, 5];
    a.geometry.submeshes.push(SubmeshIR { name: "skin:body".into(), material_index: 0, first_index: 0, index_count: 6, zone_bit: None });
    a.materials.push(MaterialSlotIR { name: "skin".into(), ..Default::default() });
    let cfg = DihedralFairnessConfig::default();
    let base = audit_dihedral_fairness(&a, &a.geometry.positions, None, &cfg);
    assert_eq!((base.manifold_edge_count, base.sharp_edge_count), (1, 1));
    for (deg, tr, sc, mir) in TIER_A_CASES.into_iter().chain([([0.0, 0.0, 90.0], [5e-6; 3], 1.0, false)]) {
        let b = xf_asset(&a, rot_mat(deg), tr, sc, mir);
        let r = audit_dihedral_fairness(&b, &b.geometry.positions, None, &cfg);
        assert_eq!((r.manifold_edge_count, r.sharp_edge_count, r.passed), (base.manifold_edge_count, base.sharp_edge_count, base.passed));
        assert_rel(r.max_dihedral_deg, base.max_dihedral_deg, 1e-3, "dihedral_max");
    }
    let ell = make_ellipsoid(0.03, 0.08, 0.05);
    let scfg = MultiAngleSilhouetteConfig { size: 192, ..Default::default() };
    let s0 = audit_multi_angle_silhouette_3d(&ell, &ell.geometry.positions, [0.0; 3], 0.08, &scfg);
    let ell_r = xf_asset(&ell, rot_mat(OBLIQUE), SHIFT_A, 1.0, false);
    let s1 = audit_multi_angle_silhouette_3d(&ell_r, &ell_r.geometry.positions, SHIFT_A, 0.08, &scfg);
    assert!(s0.passed && s1.passed, "turntable invariance: s0={:?} s1={:?}", s0.failures, s1.failures);
    for (v0, v1) in s0.views.iter().zip(&s1.views) { assert_rel(v1.max_corner_deg, v0.max_corner_deg, 1e-3, "turntable_corner"); }
    let mut bad = AssetIR::new("hostile");
    assert!(!audit_dihedral_fairness(&bad, &[], None, &cfg).passed);
    bad.geometry.positions = vec![[f32::NAN, 0.0, 0.0], [f32::INFINITY, 0.0, 0.0], [0.0; 3], [0.0; 3]];
    bad.geometry.indices = vec![0, 1, 2, 2, 3, 2];
    let hb = audit_dihedral_fairness(&bad, &bad.geometry.positions, None, &cfg);
    assert!(!hb.passed); assert_json_clean(&hb.to_json(), "dihedral_hostile");
}

#[test]
fn tier_a_spec_check_arc_se3_scale_mirror_and_hostile() {
    let (mut pos, mut idx, mut eye_v) = (Vec::new(), Vec::new(), Vec::new());
    for iy in 0..=4 { for ix in 0..=4 { eye_v.push(pos.len()); pos.push([-0.02 + 0.01 * ix as f32, -0.02 + 0.01 * iy as f32, 0.0]); } }
    for iy in 0..4u32 { for ix in 0..4u32 { let a = iy * 5 + ix; idx.extend_from_slice(&[a, a + 1, a + 6, a, a + 6, a + 5]); } }
    let push_row = |pos: &mut Vec<[f32; 3]>, y: f32, z: f32| -> Vec<u32> {
        (0..8).map(|k| { let id = pos.len() as u32; pos.push([-0.014 + 0.004 * k as f32, y, z]); id }).collect()
    };
    let (r_sock, r_b0, r_b1, r_sh, r_ant) = (
        push_row(&mut pos, 0.004, 0.0005), push_row(&mut pos, 0.002, 0.0030),
        push_row(&mut pos, 0.002, 0.0030 + 2e-6), push_row(&mut pos, 0.002, 0.0052), push_row(&mut pos, 0.008, 0.0052),
    );
    let mut strip = |a: &[u32], b: &[u32]| -> Vec<usize> {
        (0..7).flat_map(|k| {
            let t0 = idx.len() / 3; idx.extend_from_slice(&[a[k], a[k + 1], b[k + 1], a[k], b[k + 1], b[k]]);
            [t0, t0 + 1]
        }).collect()
    };
    let (sock_t, mut lid_t) = (strip(&r_sock, &r_b0), strip(&r_b1, &r_sh));
    lid_t.extend(strip(&r_sh, &r_ant));
    let mk = |deg: [f32; 3], tr: [f32; 3], sc: f32, mir: bool| SpecSubjectMesh {
        name: "eye_arc".into(), positions: pos.iter().map(|&p| xf_pt(p, rot_mat(deg), tr, sc, mir)).collect(),
        indices: xf_idx(&idx, mir), part_verts: BTreeMap::from([("eyeball".into(), eye_v.clone())]),
        loop_tris: BTreeMap::from([("lid".into(), lid_t.clone()), ("sock".into(), sock_t.clone())]), ..Default::default()
    };
    let sheet = SpecSheetV1 {
        name: "arc_inv".into(),
        rules: vec![
            SpecRule { id: "G".into(), label: "gap".into(), kind: SpecRuleKind::ArcGapProfileMm { a: "loop:lid".into(), b: "part:eyeball".into(), border_with: Some("loop:sock".into()), samples: 24, max_p95_mm: 5.0, max_worst_mm: 5.0 } },
            SpecRule { id: "T".into(), label: "thick".into(), kind: SpecRuleKind::MarginThicknessMm { a: "loop:lid".into(), border_with: "loop:sock".into(), min_mm: 0.5, max_mm: 10.0 } },
        ],
    };
    let base = evaluate_spec_sheet(&mk([0.0; 3], [0.0; 3], 1.0, false), &sheet);
    assert!(base.passed && base.space == MeasureSpace::Posed);
    for (deg, tr, sc, mir) in TIER_A_CASES {
        let r = evaluate_spec_sheet(&mk(deg, tr, sc, mir), &sheet);
        assert_rel(r.results[0].actual, base.results[0].actual * sc, 1e-3, "arc_gap");
        assert_rel(r.results[1].actual, base.results[1].actual * sc, 1e-3, "margin_thick");
    }
    let hr = evaluate_spec_sheet(&SpecSubjectMesh { name: "bad".into(), positions: vec![[f32::NAN; 3], [0.0; 3]], indices: vec![0, 1, 0], ..Default::default() }, &sheet);
    assert!(!hr.passed && !hr.hotspots.is_empty()); assert_json_clean(&hr.to_json(), "spec_arc_hostile");
}

#[test]
fn tier_a_hand_proportions_se3_scale_mirror_order_and_hostile() {
    let (mut pos, mut idx, mut sj, mut sw, mut names, mut heads, mut tails) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut add_b = |n: &str, h: [f32; 3], t: [f32; 3]| { let id = names.len() as u16; names.push(n.into()); heads.push(h); tails.push(t); id };
    let hand_id = add_b("hand_l", [0.0; 3], [0.0, 0.106, 0.0]);
    for yi in 0..=4 {
        let y = 0.106 * (0.20 + 0.72 * yi as f32 / 4.0);
        for &(x, z) in &[(-0.044, -0.015), (0.0, -0.015), (0.044, -0.015), (0.044, 0.015), (0.0, 0.015), (-0.044, 0.015)] {
            pos.push([x, y, z]); sj.push([hand_id, 0, 0, 0]); sw.push([1.0, 0.0, 0.0, 0.0]);
        }
    }
    let mut add_d = |dn: &str, base: [f32; 3], segs: [f32; 3], r0: f32, r1: f32, th: bool| {
        let (mut p, mut bs, mut pts) = (base, [0u16; 3], [base; 4]);
        for s in 0..3 {
            let nxt = math3::add(p, math3::scale(if th && s == 0 { math3::normalize([0.55, 0.80, -0.22]) } else { [0.0, 1.0, 0.0] }, segs[s]));
            bs[s] = add_b(&format!("{dn}_{}_l", s + 1), p, nxt); pts[s] = p; pts[s + 1] = nxt; p = nxt;
        }
        let (vb, tot, nseg, mut rings) = (pos.len(), segs[0] + segs[1] + segs[2], 10usize, 0usize);
        for si in 0..3 {
            let ax = math3::normalize(math3::sub(pts[si + 1], pts[si]));
            let uv = if th && si == 0 { math3::normalize(math3::cross(ax, [0.0, 0.0, 1.0])) } else { [1.0, 0.0, 0.0] };
            let (vv, s0): ([f32; 3], f32) = (math3::normalize(math3::cross(ax, uv)), segs[..si].iter().sum());
            for st in (if si == 0 { 0 } else { 1 })..=4 {
                let (rad, ctr) = (r0 + (r1 - r0) * ((s0 + segs[si] * st as f32 / 4.0) / tot).clamp(0.0, 1.0), math3::lerp(pts[si], pts[si + 1], st as f32 / 4.0));
                for k in 0..nseg {
                    let (sn, cs) = dmath::sin_cos((k as f32 / nseg as f32) * 2.0 * PI);
                    pos.push(math3::add(ctr, math3::add(math3::scale(uv, rad * cs), math3::scale(vv, rad * sn))));
                    sj.push([bs[si], 0, 0, 0]); sw.push([1.0, 0.0, 0.0, 0.0]);
                }
                rings += 1;
            }
        }
        for ri in 0..(rings - 1) { for k in 0..nseg { let (a, b, c, d) = ((vb + ri * nseg + k) as u32, (vb + ri * nseg + (k + 1) % nseg) as u32, (vb + (ri + 1) * nseg + (k + 1) % nseg) as u32, (vb + (ri + 1) * nseg + k) as u32); idx.extend_from_slice(&[a, b, c, a, c, d]); } }
    };
    add_d("thumb", [0.024, 0.023, -0.004], [0.042, 0.032, 0.022], 0.0125, 0.0070, true);
    add_d("index", [0.030, 0.106, 0.0], [0.0405, 0.0243, 0.018], 0.0085, 0.0063, false);
    add_d("middle", [0.010, 0.106, 0.0], [0.0441, 0.0270, 0.0189], 0.0085, 0.0063, false);
    add_d("ring", [-0.010, 0.106, 0.0], [0.0423, 0.0252, 0.018], 0.0085, 0.0063, false);
    add_d("pinky", [-0.030, 0.106, 0.0], [0.0342, 0.0198, 0.0144], 0.0075, 0.0052, false);

    let eval = |deg: [f32; 3], tr: [f32; 3], sc: f32, mir: bool, rev: bool| {
        let r = rot_mat(deg);
        let (mut p2, mut sj2, mut sw2, mut i2) = (pos.iter().map(|&p| xf_pt(p, r, tr, sc, mir)).collect::<Vec<_>>(), sj.clone(), sw.clone(), xf_idx(&idx, mir));
        if rev { let n = p2.len(); p2.reverse(); sj2.reverse(); sw2.reverse(); for v in &mut i2 { *v = (n - 1) as u32 - *v; } }
        let (h2, t2) = (heads.iter().map(|&p| xf_pt(p, r, tr, sc, mir)).collect::<Vec<_>>(), tails.iter().map(|&p| xf_pt(p, r, tr, sc, mir)).collect::<Vec<_>>());
        audit_hand_proportions(&HandProportionsInput { label: "h", positions: &p2, indices: &i2, skin_joints: &sj2, skin_weights: &sw2, bone_names: &names, bone_heads: &h2, bone_tails: &t2 }, &HandProportionsConfig { side: "l".into(), r_bound_m: 0.022 * sc, ..Default::default() })
    };
    let base = eval([0.0; 3], [0.0; 3], 1.0, false, false);
    assert!(base.passed && base.space == MeasureSpace::Posed);
    for (ci, (deg, tr, sc, mir)) in TIER_A_CASES.into_iter().enumerate() {
        let r = eval(deg, tr, sc, mir, ci == 2);
        assert_rel(r.palm_len_mm, base.palm_len_mm * sc, 1e-3, "palm_len");
        assert_rel(r.palm_thick_to_width, base.palm_thick_to_width, 1e-3, "palm_ratio");
        assert_rel(r.middle_to_palm_ratio, base.middle_to_palm_ratio, 1e-3, "mid_palm");
        assert_rel(r.inter_finger_web_gap_mm, base.inter_finger_web_gap_mm * sc, 1e-3, "web_gap");
        if mir { assert!(r.frame_z_dorsal[2] > 0.9, "mirrored dorsal must remain +Z: {:?}", r.frame_z_dorsal); }
    }
    let bad = audit_hand_proportions(&HandProportionsInput { label: "e", positions: &[[f32::NAN; 3]], indices: &[], skin_joints: &[], skin_weights: &[], bone_names: &[], bone_heads: &[], bone_tails: &[] }, &HandProportionsConfig::default());
    assert!(!bad.passed); assert_json_clean(&bad.to_json(), "hand_hostile");
}

#[test]
fn tier_a_seam_cone_obb_localization_se3_scale_mirror_and_hostile() {
    let mut a = AssetIR::new("seam_inv");
    a.materials = vec![MaterialSlotIR { name: "skin".into(), ..Default::default() }, MaterialSlotIR { name: "cav".into(), ..Default::default() }];
    push_quad(&mut a, "upper_lip", 0, [[-0.02, 0.001, 0.002], [0.02, 0.001, 0.002], [0.02, 0.02, 0.002], [-0.02, 0.02, 0.002]]);
    push_quad(&mut a, "lower_lip", 0, [[-0.02, -0.02, 0.0], [0.02, -0.02, 0.0], [0.02, -0.001, 0.0], [-0.02, -0.001, 0.0]]);
    push_quad(&mut a, "oral_cavity", 1, [[-0.016, -0.010, -0.006], [0.016, -0.010, -0.006], [0.016, 0.010, -0.006], [-0.016, 0.010, -0.006]]);
    let exp = SeamExpectation::SealedOccluder { occluder_a: "upper_lip".into(), occluder_b: "lower_lip".into(), interior_target: "oral_cavity".into(), min_target_area_px: 80 };
    let opts = SeamConeOptions { tile_size: 160, min_px_per_mm: 1.0, ..Default::default() };
    let base = audit_seam_cone(&a, &a.geometry.positions, &exp, &opts);
    assert!(!base.passed && base.worst_leak_px > 0 && base.hotspots.iter().any(|h| h.gate == "cone_leak" && h.px.is_some() && !h.verts.is_empty()));
    assert!(base.hotspots.iter().any(|h| h.gate == "rim_gap" && !h.verts.is_empty()));
    assert!((math3::length(base.basis.n) - 1.0).abs() < 1e-4 && (math3::length(base.basis.yaw_pos) - 1.0).abs() < 1e-4);
    for (deg, tr, sc, mir) in TIER_A_CASES {
        let b = xf_asset(&a, rot_mat(deg), tr, sc, mir);
        let r = audit_seam_cone(&b, &b.geometry.positions, &exp, &opts);
        assert_rel(r.px_per_mm, base.px_per_mm / sc, 1e-3, "seam_obb_px_per_mm");
        assert_rel(r.rim_gap_mm, base.rim_gap_mm * sc, 1e-3, "seam_rim_gap");
        assert_rel(r.rim_min_gap_mm, base.rim_min_gap_mm * sc, 1e-3, "seam_min_gap");
        assert_eq!(r.passed, base.passed);
    }
    let mut nf = AssetIR::new("flip");
    nf.materials = vec![MaterialSlotIR { name: "skin".into(), ..Default::default() }];
    nf.geometry.positions = vec![
        [-0.02, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 0.02, 0.0], [-0.02, 0.02, 0.0],
        [0.02, 0.0, 0.0], [0.02, 0.02, 0.0],
        [-0.02, -0.02, 0.003], [0.02, -0.02, 0.003], [0.02, 0.0, 0.003], [-0.02, 0.0, 0.003],
    ];
    nf.geometry.indices = vec![0, 1, 2, 0, 2, 3, 1, 4, 5, 1, 2, 5, 6, 7, 8, 6, 8, 9];
    nf.geometry.submeshes = vec![SubmeshIR { name: "part_a".into(), material_index: 0, first_index: 0, index_count: 12, zone_bit: None }, SubmeshIR { name: "part_b".into(), material_index: 0, first_index: 12, index_count: 6, zone_bit: None }];
    let nrep = audit_seam_cone(&nf, &nf.geometry.positions, &SeamExpectation::ContactBand { part_a: "part_a".into(), part_b: "part_b".into(), max_gap_mm: 5.0, max_pen_mm: 5.0 }, &opts);
    assert!(nrep.normal_flip_count >= 1 && nrep.hotspots.iter().any(|h| h.gate == "normal_flip" && h.verts.len() == 2 && h.delta < -0.85));
    assert!(nrep.signed_border_depth_step_mm > 1.5);
    let hr = audit_seam_cone(&AssetIR::new("empty"), &[[f32::NAN; 3]], &exp, &SeamConeOptions { min_px_per_mm: f32::NAN, ..opts });
    assert!(!hr.passed); assert_json_clean(&hr.to_json(), "seam_hostile");
}

#[test]
fn tier_a_taper_loop_buckling_and_elastic_se3_scale_mirror_and_hostile() {
    // 1. Taper profile
    let (mut tpos, mut tidx, n_r, n_s) = (Vec::new(), Vec::new(), 10usize, 16usize);
    for i in 0..=n_r {
        let (y, rad) = ((i as f32 / n_r as f32) * 0.10, 0.012 - 0.0035 * (i as f32 / n_r as f32));
        for j in 0..n_s { let (sn, cs) = dmath::sin_cos((j as f32 / n_s as f32) * 2.0 * PI); tpos.push([1.15 * rad * cs, y, 0.85 * rad * sn]); }
    }
    for i in 0..n_r { for j in 0..n_s {
        let jn = (j + 1) % n_s;
        tidx.extend_from_slice(&[(i * n_s + j) as u32, (i * n_s + jn) as u32, ((i + 1) * n_s + jn) as u32, (i * n_s + j) as u32, ((i + 1) * n_s + jn) as u32, ((i + 1) * n_s + j) as u32]);
    } }
    let (axis, tb) = ([[0.0, 0.0, 0.0], [0.0, 0.10, 0.0]], TaperBounds::default());
    let t0 = analyze_polyline_taper("cyl", &tpos, &tidx, &axis, 12, 0.025, &tb);
    assert!(t0.passed);
    for (deg, tr, sc, mir) in TIER_A_CASES {
        let r = rot_mat(deg);
        let trp = analyze_polyline_taper("cyl", &tpos.iter().map(|&p| xf_pt(p, r, tr, sc, mir)).collect::<Vec<_>>(), &xf_idx(&tidx, mir), &axis.iter().map(|&p| xf_pt(p, r, tr, sc, mir)).collect::<Vec<_>>(), 12, 0.025 * sc, &tb);
        assert_rel(trp.proximal_width_mm, t0.proximal_width_mm * sc, 1e-3, "taper_w");
        assert_rel(trp.proximal_to_distal_taper_ratio, t0.proximal_to_distal_taper_ratio, 1e-3, "taper_ratio");
    }
    assert!(!analyze_polyline_taper("bad", &[[f32::NAN; 3]], &[0, 0, 0], &axis, 8, 0.02, &tb).passed);

    // 2. Mesh loop buckling
    let (mut lpos, mut lidx, mut lnrm, n_ring) = (Vec::new(), Vec::new(), Vec::new(), 36usize);
    for i in 0..n_ring {
        let th = (i as f32 / n_ring as f32) * 2.0 * PI;
        let (sn, cs) = dmath::sin_cos(th);
        lpos.extend_from_slice(&[[0.03 * cs, 0.03 * sn, 0.0025 * dmath::sin(th * 6.0)], [0.04 * cs, 0.04 * sn, 0.0]]);
        lnrm.extend_from_slice(&[[0.0, 0.0, 1.0]; 2]);
        let j = (i + 1) % n_ring;
        lidx.extend_from_slice(&[(i * 2) as u32, (i * 2 + 1) as u32, (j * 2 + 1) as u32, (i * 2) as u32, (j * 2 + 1) as u32, (j * 2) as u32]);
    }
    let lloop: Vec<u32> = (0..n_ring).map(|i| (i * 2) as u32).collect();
    let lb0 = audit_mesh_loop_buckling(&lpos, &lidx, Some(&lnrm), Some(std::slice::from_ref(&lloop)), None, &MeshLoopBucklingConfig::default());
    assert!(!lb0.passed && lb0.pleat_amp_mm > 1.5);
    for (deg, tr, sc, mir) in TIER_A_CASES {
        let r = rot_mat(deg);
        let lbr = audit_mesh_loop_buckling(&lpos.iter().map(|&p| xf_pt(p, r, tr, sc, mir)).collect::<Vec<_>>(), &xf_idx(&lidx, mir), Some(&lnrm.iter().map(|&n| xf_dir(n, r, mir)).collect::<Vec<_>>()), Some(std::slice::from_ref(&lloop)), None, &MeshLoopBucklingConfig { kappa_eps: 0.25 / sc, ..Default::default() });
        assert_rel(lbr.pleat_amp_mm, lb0.pleat_amp_mm * sc, 1e-3, "buckling_pleat");
        assert_rel(lbr.hf_energy_ratio, lb0.hf_energy_ratio, 1e-3, "buckling_hf");
        assert_eq!(lbr.sign_flip_count, lb0.sign_flip_count);
    }
    let h_lb = audit_mesh_loop_buckling(&[[f32::NAN; 3]], &[0, 0, 0], None, None, None, &MeshLoopBucklingConfig { max_pleat_amp_mm: f32::NAN, ..Default::default() });
    assert!(!h_lb.passed); assert_json_clean(&h_lb.to_json(), "buckling_hostile");

    // 3. Elastic audit
    let (mut ea, mut epos, mut eidx) = (AssetIR::new("elastic_inv"), Vec::new(), Vec::new());
    for iy in 0..=1 { for ix in 0..=4 { epos.push([0.02 + ix as f32 * 0.01, 1.56 + iy as f32 * 0.01, 0.085]); } }
    for ix in 0..4u32 { eidx.extend_from_slice(&[ix, ix + 1, ix + 6, ix, ix + 6, ix + 5]); }
    let (skin_ic, tb_v) = (eidx.len() as u32, epos.len() as u32);
    epos.extend_from_slice(&[[0.018, 1.558, 0.080], [0.042, 1.558, 0.080], [0.042, 1.572, 0.080], [0.018, 1.572, 0.080]]);
    eidx.extend_from_slice(&[tb_v, tb_v + 1, tb_v + 2, tb_v, tb_v + 2, tb_v + 3]);
    ea.geometry.positions = epos.clone(); ea.geometry.indices = eidx;
    ea.geometry.submeshes = vec![SubmeshIR { name: "head_skin".into(), material_index: 0, first_index: 0, index_count: skin_ic, zone_bit: None }, SubmeshIR { name: "teeth_upper".into(), material_index: 1, first_index: skin_ic, index_count: 6, zone_bit: None }];
    ea.materials = vec![MaterialSlotIR { name: "skin".into(), ..Default::default() }, MaterialSlotIR { name: "teeth".into(), ..Default::default() }];
    ea.provenance = Some(ProvenanceTableIR { entries: vec![
        ProvenanceEntry { handle: HandleKind::DrivenBy("loop::mouth_commissure".into()), triangle_ranges: vec![(0, 4)], vertex_ranges: vec![], triangle_count: 4, vertex_count: 0 },
        ProvenanceEntry { handle: HandleKind::DrivenBy("loop::cheek_buccal".into()), triangle_ranges: vec![(4, 8)], vertex_ranges: vec![], triangle_count: 4, vertex_count: 0 },
    ]});
    let mut eposed = epos.clone();
    for p in eposed.iter_mut().take(10) { p[0] = 0.02 + (p[0] - 0.02) * 1.25; }
    let e0 = audit_facial_elasticity(&ea, &epos, &eposed);
    assert!(e0.passed_strain_gate && e0.space == MeasureSpace::Posed && !e0.hotspots.is_empty());
    for (deg, tr, sc, mir) in TIER_A_CASES {
        let r = rot_mat(deg);
        let er = audit_facial_elasticity(&xf_asset(&ea, r, tr, sc, mir), &epos.iter().map(|&p| xf_pt(p, r, tr, sc, mir)).collect::<Vec<_>>(), &eposed.iter().map(|&p| xf_pt(p, r, tr, sc, mir)).collect::<Vec<_>>());
        assert_rel(er.max_edge_strain_pct, e0.max_edge_strain_pct, 1e-3, "elastic_strain");
        assert_rel(er.min_tri_area_ratio, e0.min_tri_area_ratio, 1e-3, "elastic_area");
        assert_rel(er.buccal_cheek_mean_disp_mm, e0.buccal_cheek_mean_disp_mm * sc, 1e-3, "elastic_disp");
        assert_rel(er.dental_arch_mean_clear_mm, e0.dental_arch_mean_clear_mm * sc, 1e-3, "elastic_dental");
    }
    let he = audit_facial_elasticity(&ea, &vec![[f32::NAN; 3]; epos.len()], &eposed);
    assert!(!he.passed_strain_gate); assert_json_clean(&he.to_json(), "elastic_hostile");
}

#[test]
fn tier_b_contact_graph_covariant_and_order_invariant() {
    let (mut sole, r_tilt) = (make_box("sole", [-0.05, 0.0, -0.10], [0.05, 0.04, 0.12]), rot_mat([11.0, 0.0, 0.0]));
    for p in &mut sole.positions { *p = mul_m(r_tilt, *p); }
    for n in &mut sole.normals { *n = mul_m(r_tilt, *n); }
    let min_y = sole.positions.iter().map(|p| p[1]).fold(f32::INFINITY, f32::min);
    for p in &mut sole.positions { p[1] -= min_y; }
    let host = make_box("host", [-0.08, 0.06, -0.08], [0.08, 0.24, 0.08]);
    let mk_cfg = |gn: [f32; 3]| ContactGraphConfig {
        ground_y: Some(0.0), ground_normal: gn,
        expected_contacts: vec![ExpectedContactRule { part_a: "sole".into(), part_b: GROUND_PART_NAME.into(), min_contact_pct: 5.0, max_gap_mm: 50.0, max_pen_mm: 0.5, max_support_tilt_deg: Some(3.0) }],
        ..Default::default()
    };
    let r0 = audit_contact_graph(&[sole.clone(), host.clone()], &mk_cfg([0.0, 1.0, 0.0]));
    assert!(!r0.passed && r0.space == MeasureSpace::World && !r0.hotspots.is_empty());
    let rot = rot_mat(OBLIQUE);
    let rot_rev = |m: &ContactPartMesh| {
        let (mut p, mut n, mut idx) = (m.positions.iter().map(|&v| mul_m(rot, v)).collect::<Vec<_>>(), m.normals.iter().map(|&v| mul_m(rot, v)).collect::<Vec<_>>(), m.indices.clone());
        let len = p.len(); p.reverse(); n.reverse(); for v in &mut idx { *v = (len - 1) as u32 - *v; }
        ContactPartMesh { name: m.name.clone(), positions: p, normals: n, indices: idx }
    };
    let r1 = audit_contact_graph(&[rot_rev(&sole), rot_rev(&host)], &mk_cfg(mul_m(rot, [0.0, 1.0, 0.0])));
    assert_eq!(r1.passed, r0.passed);
    assert_rel(r1.pairs[0].support_tilt_deg.unwrap(), r0.pairs[0].support_tilt_deg.unwrap(), 1e-3, "cg_tilt");
    assert_rel(r1.pairs[0].mean_gap_mm, r0.pairs[0].mean_gap_mm, 1e-3, "cg_gap");
}

#[test]
fn tier_b_landmark_camera_framing_covariant_and_gimbal_safe() {
    let mut ir = AssetIR::new("cam_test");
    ir.geometry.positions = vec![[-0.02, 1.60, 0.08], [0.02, 1.60, 0.08], [0.02, 1.64, 0.08], [-0.02, 1.64, 0.08]];
    ir.geometry.indices = vec![0, 1, 2, 0, 2, 3];
    ir.sockets = vec![
        SocketIR { name: "eye.inner".into(), parent_joint: None, position: [-0.015, 1.62, 0.08], rotation: [0.0, 0.0, 0.0, 1.0], scale: [1.0; 3], radius_m: 0.0, sweep_envelope: None, tags: BTreeMap::new() },
        SocketIR { name: "eye.outer".into(), parent_joint: None, position: [0.015, 1.62, 0.08], rotation: [0.0, 0.0, 0.0, 1.0], scale: [1.0; 3], radius_m: 0.0, sweep_envelope: None, tags: BTreeMap::new() },
    ];
    ir.provenance = Some(ProvenanceTableIR { entries: vec![ProvenanceEntry { handle: HandleKind::DrivenBy("loop::face.eye".into()), triangle_ranges: vec![(0, 2)], vertex_ranges: vec![], triangle_count: 2, vertex_count: 0 }] });
    ir.skeleton = Some(SkeletonIR { joints: vec![JointIR { name: "head".into(), parent: None, bind_translation: [0.0, 1.62, 0.08], bind_rotation: [0.0, 0.0, 0.0, 1.0], bind_scale: [1.0; 3], tail_hint: None, inverse_bind_matrix: [1.0,0.0,0.0,0.0, 0.0,1.0,0.0,0.0, 0.0,0.0,1.0,0.0, 0.0,0.0,0.0,1.0] }] });
    ir.geometry.skin = Some(SkinWeightsIR::Four { joints: vec![[0; 4]; 4], weights: vec![[1.0, 0.0, 0.0, 0.0]; 4] });
    let opts = LandmarkCameraOptions { azimuth_deg: 25.0, elevation_deg: 15.0, fill_fraction: 0.6, min_px_per_mm: Some(2.5), viewport_height_px: 256, ..Default::default() };
    let c_lm = frame_landmark_camera(&ir, &LandmarkCameraTarget::Landmarks(vec!["eye.inner".into(), "eye.outer".into()]), &opts).expect("lm");
    let c_lp = frame_landmark_camera(&ir, &LandmarkCameraTarget::TriLoop("face.eye".into()), &opts).expect("lp");
    let c_bn = frame_landmark_camera(&ir, &LandmarkCameraTarget::BoneChain(vec!["head".into()]), &opts).expect("bn");
    assert!(c_lm.px_per_mm >= 2.49 && !c_lm.under_resolved && c_lp.px_per_mm >= 2.49 && c_bn.px_per_mm >= 2.49);
    for el in [90.0f32, -90.0] {
        let g = frame_landmark_camera(&ir, &LandmarkCameraTarget::TriLoop("face.eye".into()), &LandmarkCameraOptions { elevation_deg: el, ..opts.clone() }).expect("gimbal");
        assert!(g.up.iter().all(|v| v.is_finite()) && (math3::length(g.up) - 1.0).abs() < 1e-4 && math3::dot(g.up, g.camera.forward).abs() < 1e-4);
    }
    let rot = rot_mat(OBLIQUE);
    let c_rot = frame_landmark_camera(&xf_asset(&ir, rot, SHIFT_A, 1.0, false), &LandmarkCameraTarget::TriLoop("face.eye".into()), &LandmarkCameraOptions { local_basis: Some(rot), ..opts }).expect("rot");
    assert_rel(c_rot.px_per_mm, c_lp.px_per_mm, 1e-3, "cam_ppm");
    assert!(math3::length(math3::sub(c_rot.camera.eye, xf_pt(c_lp.camera.eye, rot, SHIFT_A, 1.0, false))) < 1e-4);
}

#[test]
fn tier_b_zebra_isophote_and_lit_shelf_scene_covariant() {
    let (w, h, half_h) = (128u32, 128u32, 0.08f32);
    let render = |rot: [[f32; 3]; 3]| {
        let (eye, tgt, up) = (mul_m(rot, [0.0, 0.0, 0.6]), [0.0; 3], mul_m(rot, [0.0, 1.0, 0.0]));
        let (cr, cb, sun) = (mul_m(rot, [1.0, 0.0, 0.0]), mul_m(rot, [0.0, 0.0, 1.0]), math3::normalize(mul_m(rot, [0.15, 0.92, 0.36])));
        let vp = Mat4::orthographic_vk_reverse_z(-half_h, half_h, -half_h, half_h, 0.05, 5.0) * Mat4::look_at_rh(Vec3::new(eye[0], eye[1], eye[2]), Vec3::new(tgt[0], tgt[1], tgt[2]), Vec3::new(up[0], up[1], up[2]));
        let inv_vp = vp.inverse().expect("inv_vp").cols;
        let (mut geo, mut pbr, mut dep, mut did) = (vec![0u8; (w * h * 4) as usize], vec![0u8; (w * h * 4) as usize], vec![0.0f32; (w * h) as usize], vec![0u32; (w * h) as usize]);
        for py in 0..h {
            let v = (0.5 - (py as f32 + 0.5) / h as f32) * 2.0 * half_h;
            for px in 0..w {
                let u = ((px as f32 + 0.5) / w as f32 - 0.5) * 2.0 * half_h;
                let n_loc = math3::normalize([u * 2.5, v * 2.5 + if v > -0.006 && v < 0.006 { -0.38 } else { 0.0 }, 1.0]);
                let (pw, nw) = (mul_m(rot, [u, v, -0.5 * (u * u + v * v) * 2.5]), math3::normalize(mul_m(rot, n_loc)));
                let clip = vp.mul_vec4(Vec4::new(pw[0], pw[1], pw[2], 1.0));
                let (i, o) = ((py * w + px) as usize, (py * w + px) as usize * 4);
                dep[i] = (clip.z / clip.w).clamp(1e-4, 0.999); did[i] = 1;
                for k in 0..3 { geo[o + k] = dmath::round((nw[k] * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0) as u8; }
                geo[o + 3] = 255;
                let b = dmath::round((0.18 + 0.78 * math3::dot(nw, sun).max(0.0)).clamp(0.0, 1.0) * 255.0) as u8;
                pbr[o..o + 4].copy_from_slice(&[b, b, b, 255]);
            }
        }
        (
            audit_zebra_isophote(w, h, &geo, &dep, Some(&did), &inv_vp, &ZebraIsophoteConfig { eye, target: tgt, projection: Projection::Ortho { half_height: half_h, near: 0.05, far: 5.0 }, ..Default::default() }),
            audit_lit_shadow_shelf(w, h, &pbr, &geo, &dep, &did, &inv_vp, &LitShelfConfig { sun_dir: sun, camera_right: cr, camera_up: up, camera_back: Some(cb), ..Default::default() }),
        )
    };
    let ((z0, l0), (z1, l1)) = (render([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]), render(rot_mat(OBLIQUE)));
    assert!(!z0.passed && !z1.passed && (z0.max_kink_deg - z1.max_kink_deg).abs() <= 2.0);
    assert!(!l0.passed && !l1.passed && (l0.max_geo_shelf_contrast - l1.max_geo_shelf_contrast).abs() <= 0.02);
}
