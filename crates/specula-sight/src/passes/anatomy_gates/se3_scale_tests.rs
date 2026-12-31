//! SE(3) rotation, translation, and scale invariance unit tests for Gates G1, G2-geo, and G4.

use super::*;
use specula_asset_ir::{GeometryIR, HandleKind, MaterialSlotIR, ProvenanceEntry, ProvenanceTableIR, SocketIR, SubmeshIR};
use specula_core::math::{Quat, Vec3};

#[inline] fn sq(x: f32) -> f32 { x * x }
fn sock(n: &str, p: [f32; 3]) -> SocketIR { SocketIR { name: n.into(), parent_joint: None, position: p, rotation: [0.0, 0.0, 0.0, 1.0], scale: [1.0; 3], radius_m: 0.0, sweep_envelope: None, tags: BTreeMap::new() } }

fn grid(g: &mut GeometryIR, nx: usize, ny: usize, f: &dyn Fn(usize, usize) -> [f32; 3]) -> (u32, u32) {
    let (i0, base, cols) = (g.indices.len() as u32, g.positions.len() as u32, (nx + 1) as u32);
    for iy in 0..=ny { for ix in 0..=nx { g.positions.push(f(ix, iy)); } }
    for iy in 0..ny as u32 { for ix in 0..nx as u32 { let v = base + iy * cols + ix; g.indices.extend_from_slice(&[v, v + 1, v + cols + 1, v, v + cols + 1, v + cols]); } }
    (i0, g.indices.len() as u32 - i0)
}

fn build_full_head_gates_fixture() -> (AssetIR, Vec<[f32; 3]>) {
    let mut g = GeometryIR::default();
    let mut entries = Vec::new();
    // 1. Forehead (`face.forehead`, above eyelid crease window so forehead vertices don't overlap eyelid strip)
    let (fh0, fhn) = grid(&mut g, 15, 12, &|ix, iy| {
        let (x, y) = (-0.06 + 0.12 * (ix as f32 / 15.0), 1.666 + 0.074 * (iy as f32 / 12.0));
        [x, y, 0.094 + 0.0048 * dmath::exp(-0.5 * sq((y - 1.668) / 0.010)) - 0.002 * sq(x / 0.06)]
    });
    entries.push(ProvenanceEntry { handle: HandleKind::DrivenBy("loop::face.forehead".into()), triangle_ranges: vec![(fh0 / 3, (fh0 + fhn) / 3)], vertex_ranges: vec![], triangle_count: (fhn / 3) as usize, vertex_count: 0 });
    // 2. Left periorbital eyelids (`face.eyelid_upper`, `face.eyelid_lower`)
    let (eye_c, r_s) = ([0.032f32, 1.645, 0.082], 0.01235f32);
    let (y_up, y_lo) = (eye_c[1] + 0.0045, eye_c[1] - 0.0045);
    let (u0, un) = grid(&mut g, 12, 14, &|ix, iy| {
        let (x, dy) = (eye_c[0] - 0.009 + 0.018 * (ix as f32 / 12.0), 0.015 * (iy as f32 / 14.0));
        let y = y_up + dy;
        let ro = if iy == 0 { 0.00045 } else { (0.0022 + 0.0024 * 0.3 * dmath::exp(-0.5 * sq((dy - 0.0025) / 0.0018)) - 0.0017 * dmath::exp(-0.5 * sq((dy - 0.0065) / 0.0016)) + 0.0042 * 0.55 * dmath::exp(-0.5 * sq((dy - 0.0120) / 0.0026))).max(0.0007) };
        let rr = r_s + ro;
        [x, y, eye_c[2] + (rr * rr - sq(x - eye_c[0]) - sq(y - eye_c[1])).max(1e-6).sqrt()]
    });
    let (l0, ln) = grid(&mut g, 10, 10, &|ix, iy| {
        let (x, dy) = (eye_c[0] - 0.008 + 0.016 * (ix as f32 / 10.0), 0.011 * (iy as f32 / 10.0));
        let (y, rr) = (y_lo - dy, r_s + 0.0018 + 0.0014 * dmath::exp(-0.5 * sq((dy - 0.0035) / 0.0015)));
        [x, y, eye_c[2] + (rr * rr - sq(x - eye_c[0]) - sq(y - eye_c[1])).max(1e-6).sqrt()]
    });
    entries.push(ProvenanceEntry { handle: HandleKind::DrivenBy("loop::face.eyelid_upper".into()), triangle_ranges: vec![(u0 / 3, (u0 + un) / 3)], vertex_ranges: vec![], triangle_count: (un / 3) as usize, vertex_count: 0 });
    entries.push(ProvenanceEntry { handle: HandleKind::DrivenBy("loop::face.eyelid_lower".into()), triangle_ranges: vec![(l0 / 3, (l0 + ln) / 3)], vertex_ranges: vec![], triangle_count: (ln / 3) as usize, vertex_count: 0 });
    // 3. Left sculpted ear (`face.ear` + `face.cheek_buccal` seam)
    let ear_v_base = g.positions.len() as u32;
    let (er0, ern) = grid(&mut g, 20, 20, &|iy, iz| {
        let (u, v) = (iz as f32 / 20.0, iy as f32 / 20.0);
        let x = if v < 0.22 { 0.075 + 0.0075 * dmath::sin(u * PI).max(0.45) } else {
            0.075 + (0.0085 + 0.0155 * dmath::exp(-0.5 * sq((u - 0.08) / 0.09)) - 0.0042 * dmath::exp(-0.5 * sq((u - 0.26) / 0.07))
                + 0.0145 * dmath::exp(-0.5 * sq((u - 0.48) / 0.09)) - 0.0075 * dmath::exp(-0.5 * sq((u - 0.72) / 0.11))
                + if (0.34..=0.52).contains(&v) { 0.0095 * dmath::exp(-0.5 * sq((u - 0.90) / 0.08)) } else { 0.0 }
                + if (0.24..=0.31).contains(&v) && u > 0.70 { -0.0055 } else { 0.0 }).max(0.0005)
        };
        [x, 1.590 + v * 0.063, -0.025 + u * 0.035]
    });
    let sm0 = g.indices.len() as u32;
    for iy in 4..20usize {
        let (ev0, ev1, c0) = (ear_v_base + iy as u32, ear_v_base + (iy + 1) as u32, g.positions.len() as u32);
        g.positions.push([0.071, g.positions[ev0 as usize][1], -0.031]);
        g.positions.push([0.071, g.positions[ev1 as usize][1], -0.031]);
        g.indices.extend_from_slice(&[ev0, c0, ev1, ev1, c0, c0 + 1]);
    }
    let sm_end = g.indices.len() as u32;
    entries.push(ProvenanceEntry { handle: HandleKind::DrivenBy("loop::face.ear".into()), triangle_ranges: vec![(er0 / 3, (er0 + ern) / 3)], vertex_ranges: vec![], triangle_count: (ern / 3) as usize, vertex_count: 0 });
    entries.push(ProvenanceEntry { handle: HandleKind::DrivenBy("loop::face.cheek_buccal".into()), triangle_ranges: vec![(sm0 / 3, sm_end / 3)], vertex_ranges: vec![], triangle_count: ((sm_end - sm0) / 3) as usize, vertex_count: 0 });
    g.submeshes.push(SubmeshIR { name: "skin:head".into(), material_index: 0, first_index: 0, index_count: sm_end, zone_bit: None });

    // 4. Eye globe
    let (e_i0, e_vb) = (g.indices.len() as u32, g.positions.len() as u32);
    for i in 0..=18usize {
        let th = (i as f32 / 18.0) * PI;
        let (sth, cth) = dmath::sin_cos(th);
        let r = r_s + if th < 0.50 { 0.00085 * sq(dmath::cos((th / 0.50) * (PI * 0.5))) } else { 0.0 };
        for j in 0..=28usize { let (sph, cph) = dmath::sin_cos((j as f32 / 28.0) * core::f32::consts::TAU); g.positions.push([eye_c[0] + r * sth * cph, eye_c[1] + r * sth * sph, eye_c[2] + r * cth]); }
    }
    for i in 0..18u32 { for j in 0..28u32 { let a = e_vb + i * 29 + j; g.indices.extend_from_slice(&[a, a + 29, a + 1, a + 1, a + 29, a + 30]); } }
    g.submeshes.push(SubmeshIR { name: "__specula_eyes".into(), material_index: 1, first_index: e_i0, index_count: g.indices.len() as u32 - e_i0, zone_bit: None });

    // 5. Hairline & brows
    let (h0, hn) = grid(&mut g, 4, 2, &|ix, iy| [-0.04 + 0.08 * (ix as f32 / 4.0), 1.716 + 0.02 * iy as f32, 0.090]);
    g.submeshes.push(SubmeshIR { name: "hair_cap".into(), material_index: 2, first_index: h0, index_count: hn, zone_bit: None });
    let (bi0, bv0) = (g.indices.len() as u32, g.positions.len());
    for sgn in [1.0f32, -1.0] { grid(&mut g, 8, 3, &|ix, iy| [sgn * (0.0075 + 0.042 * (ix as f32 / 8.0)), 1.664 + 0.0085 * (iy as f32 / 3.0), 0.098]); }
    let bv1 = g.positions.len();
    g.submeshes.push(SubmeshIR { name: "brow_cards".into(), material_index: 3, first_index: bi0, index_count: g.indices.len() as u32 - bi0, zone_bit: None });

    let mut fury = g.positions.clone();
    for v in bv0..bv1 {
        let (u, sgn) = (((g.positions[v][0].abs() - 0.0075) / 0.042).clamp(0.0, 1.0), g.positions[v][0].signum());
        fury[v][1] += -0.0105 * (1.0 - u) + 0.0035 * u;
        fury[v][0] -= sgn * 0.0045 * (1.0 - u);
        fury[v][2] += 0.0032 * (1.0 - u);
    }
    let mut a = AssetIR::new("se3_head_gates");
    a.geometry = g;
    a.materials = vec![
        MaterialSlotIR { name: "skin".into(), ..Default::default() },
        MaterialSlotIR { name: "eye".into(), ..Default::default() },
        MaterialSlotIR { name: "hair+__pilus_mass_01".into(), ..Default::default() },
        MaterialSlotIR { name: "brow+__pilus_cards_01".into(), ..Default::default() },
    ];
    a.provenance = Some(ProvenanceTableIR { entries });
    a.sockets = vec![
        sock("head.vertex", [0.0, 1.7615, 0.020]),
        sock("head.face.glabella", [0.0, 1.660, 0.095]),
        sock("head.face.menton", [0.0, 1.530, 0.080]),
        sock("head.eye_l.center", eye_c),
        sock("head.eye_l.upper", [eye_c[0], y_up, eye_c[2] + r_s]),
        sock("head.eye_l.lower", [eye_c[0], y_lo, eye_c[2] + r_s]),
        sock("head.face.tragion_l", [0.072, 1.620, 0.0]),
        sock("head.face.tragion_r", [-0.072, 1.620, 0.0]),
    ];
    (a, fury)
}

#[test]
fn anatomy_gates_g1_g2_g4_are_se3_and_scale_invariant_below_1e4() {
    let (base_ir, base_fury) = build_full_head_gates_fixture();
    let g1_0 = audit_forehead_brow_fury(&base_ir, &base_ir.geometry.positions, Some(&base_fury), &ForeheadBrowFuryConfig::default());
    let g2_0 = audit_eyelid_cornea_geo(&base_ir, &base_ir.geometry.positions, &EyelidCorneaGeoConfig::default());
    let g4_0 = audit_ear_morphology(&base_ir, &base_ir.geometry.positions, &EarMorphologyConfig::default());
    assert!(g1_0.passed && g2_0.passed && g4_0.passed, "base G1={:?} G2={:?} G4={:?}", g1_0.failures, g2_0.failures, g4_0.failures);

    for (lbl, yaw, pitch, tr, scl) in [
        ("se3_37y_22p_10m", 37.0f32, 22.0f32, [-10.0f32, 4.0, 7.0], 1.0f32),
        ("scale_0.25x", 37.0, 22.0, [-2.5, 1.0, 1.75], 0.25),
        ("scale_2.5x", -35.0, 24.0, [7.0, -3.0, 9.0], 2.5),
    ] {
        let q = Quat::from_euler_xyz_deg(pitch, yaw, 13.0);
        let xf = |p: [f32; 3]| { let v = q.rotate(Vec3::new(p[0] * scl, p[1] * scl, p[2] * scl)); [v.x + tr[0], v.y + tr[1], v.z + tr[2]] };
        let mut xir = base_ir.clone();
        for p in &mut xir.geometry.positions { *p = xf(*p); }
        for s in &mut xir.sockets { s.position = xf(s.position); s.rotation = [q.x, q.y, q.z, q.w]; }
        let xfury: Vec<[f32; 3]> = base_fury.iter().map(|&p| xf(p)).collect();

        let g1 = audit_forehead_brow_fury(&xir, &xir.geometry.positions, Some(&xfury), &ForeheadBrowFuryConfig::default());
        let g2 = audit_eyelid_cornea_geo(&xir, &xir.geometry.positions, &EyelidCorneaGeoConfig::default());
        let g4 = audit_ear_morphology(&xir, &xir.geometry.positions, &EarMorphologyConfig::default());
        assert!(g1.passed && g2.passed && g4.passed, "{lbl} failed: G1={:?} G2={:?} G4={:?}", g1.failures, g2.failures, g4.failures);

        for (k, a, b, denom) in [
            ("g1.third", g1_0.trichion_third_ratio, g1.trichion_third_ratio, 1.0),
            ("g1.overhang", g1_0.brow_overhang_over_cornea_mm, g1.brow_overhang_over_cornea_mm / scl, 231.5),
            ("g1.fury_drop", g1_0.fury_medial_brow_drop_mm, g1.fury_medial_brow_drop_mm / scl, g1_0.fury_medial_brow_drop_mm),
            ("g1.fury_tilt", g1_0.fury_brow_v_tilt_deg, g1.fury_brow_v_tilt_deg, g1_0.fury_brow_v_tilt_deg),
            ("g2.sclera", g2_0.sclera_radius_mm, g2.sclera_radius_mm / scl, g2_0.sclera_radius_mm),
            ("g2.supra", g2_0.supratarsal_concavity_mm, g2.supratarsal_concavity_mm / scl, g2_0.sclera_radius_mm),
            ("g4.ear_h", g4_0.ear_height_mm, g4.ear_height_mm / scl, g4_0.ear_height_mm),
            ("g4.ear_aspect", g4_0.ear_aspect, g4.ear_aspect, g4_0.ear_aspect),
            ("g4.concha", g4_0.concha_depth_mm, g4.concha_depth_mm / scl, g4_0.concha_depth_mm),
        ] {
            let rel = (a - b).abs() / denom.abs().max(1.0);
            assert!(rel < 1e-4, "{lbl}/{k}: base={a:.6} got={b:.6} rel={rel:.7} >= 1e-4");
        }
    }
}
