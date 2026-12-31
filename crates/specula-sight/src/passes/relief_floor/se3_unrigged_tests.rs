//! SE(3) rotation, scale invariance, and `DISC-D3` unrigged provenance fallback tests
//! for [`super::audit_relief_floor`].

use super::*;
use specula_asset_ir::{ProvenanceEntry, ProvenanceTableIR, SocketIR};
use specula_core::math::{Quat, Vec3};

#[test]
fn relief_floor_se3_scale_invariance_and_disc_d3_unrigged_provenance_fallback() {
    let base_ir = build_tagged_body(true);
    let cfg = ReliefFloorConfig { muscle: 0.90, ..Default::default() };
    let r0 = audit_relief_floor(&base_ir, &base_ir.geometry.positions, &cfg);
    assert!(r0.passed, "baseline body must pass: {:?}", r0.failures);

    // 1. DISC-D3 fallback: strip skeleton & skin weights completely -> limb relief MUST STILL evaluate!
    let mut unrigged = base_ir.clone();
    unrigged.skeleton = None;
    unrigged.geometry.skin = None;
    let ru = audit_relief_floor(&unrigged, &unrigged.geometry.positions, &cfg);
    assert!(ru.passed, "unrigged body must pass via provenance+sockets: {:?}", ru.failures);
    assert!(ru.biceps_to_forearm_width_ratio >= 0.92 && ru.quad_rectus_relief_mm >= 3.0 && ru.gastroc_bilobe_cleft_mm >= 1.5);

    let mut bad_unrigged = build_tagged_body(false);
    bad_unrigged.skeleton = None;
    bad_unrigged.geometry.skin = None;
    let rbu = audit_relief_floor(&bad_unrigged, &bad_unrigged.geometry.positions, &cfg);
    assert!(!rbu.passed && rbu.failures.iter().any(|f| f.contains("quad_rectus_relief_mm")), "unrigged smooth limbs MUST fail instead of silently skipping: {:?}", rbu.failures);

    // 2. SE(3) rotation + translation (`37°` yaw + `22°` pitch + `[-10, 4, 7] m`) & `0.25x` / `2.5x` scale invariance.
    for (lbl, yaw, pitch, tr, scl) in [
        ("se3_37y_22p_10m", 37.0f32, 22.0f32, [-10.0f32, 4.0, 7.0], 1.0f32),
        ("scale_0.25x", 37.0, 22.0, [-2.5, 1.0, 1.75], 0.25),
        ("scale_2.5x", -29.0, 17.0, [8.0, -4.0, 6.0], 2.5),
    ] {
        let xir = xform_unrigged(&unrigged, yaw, pitch, tr, scl);
        let rx = audit_relief_floor(&xir, &xir.geometry.positions, &cfg);
        assert!(rx.passed, "{lbl} must pass unmodified ReliefFloorConfig: {:?}", rx.failures);
        for (k, a, b) in [
            ("pec", ru.pec_belly_proj_mm, rx.pec_belly_proj_mm / scl),
            ("stern", ru.sternal_cleft_depth_mm, rx.sternal_cleft_depth_mm / scl),
            ("spine", ru.spinal_furrow_depth_mm, rx.spinal_furrow_depth_mm / scl),
            ("bic_fa", ru.biceps_to_forearm_width_ratio, rx.biceps_to_forearm_width_ratio),
            ("el_bic", ru.elbow_to_biceps_girth_ratio, rx.elbow_to_biceps_girth_ratio),
            ("quad", ru.quad_rectus_relief_mm, rx.quad_rectus_relief_mm / scl),
            ("gastroc", ru.gastroc_bilobe_cleft_mm, rx.gastroc_bilobe_cleft_mm / scl),
        ] {
            let rel = (a - b).abs() / a.abs().max(1.0);
            assert!(rel < 1e-4, "{lbl}/{k}: base={a:.6} got={b:.6} rel={rel:.7} >= 1e-4");
        }
    }
}

fn xform_unrigged(ir: &AssetIR, yaw: f32, pitch: f32, tr: [f32; 3], scl: f32) -> AssetIR {
    let q = Quat::from_euler_xyz_deg(pitch, yaw, 11.0);
    let xf = |p: [f32; 3]| { let v = q.rotate(Vec3::new(p[0] * scl, p[1] * scl, p[2] * scl)); [v.x + tr[0], v.y + tr[1], v.z + tr[2]] };
    let mut out = ir.clone();
    for p in &mut out.geometry.positions { *p = xf(*p); }
    for s in &mut out.sockets {
        s.position = xf(s.position);
        s.rotation = [q.x, q.y, q.z, q.w];
    }
    out
}

fn build_tagged_body(muscular: bool) -> AssetIR {
    use specula_asset_ir::{GeometryIR, MaterialSlotIR, SubmeshIR};
    #[inline] fn sq(x: f32) -> f32 { x * x }
    let mut g = GeometryIR::default();
    let mut entries = Vec::new();
    let (rows, cols) = (28usize, 48usize);
    for r in 0..=rows {
        let y = 0.96 + 0.54 * (r as f32 / rows as f32);
        for c in 0..cols {
            let (st, ct) = dmath::sin_cos((c as f32 / cols as f32) * core::f32::consts::TAU);
            let exp_s = 2.0 / 2.8;
            let x = 0.165 * st.signum() * dmath::pow(st.abs(), exp_s);
            let mut z = 0.115 * ct.signum() * dmath::pow(ct.abs(), exp_s);
            if muscular {
                if ct > 0.0 {
                    let (py, px) = (sq((y - 1.34) / 0.036), sq((x.abs() - 0.078) / 0.042));
                    z += 0.0095 * dmath::exp(-0.5 * (px + py)) - 0.0038 * dmath::exp(-0.5 * (sq(x / 0.022) + py)) - 0.0040 * dmath::exp(-0.5 * (px + sq((y - 1.285) / 0.012)));
                } else {
                    let by = sq((y - 1.20) / 0.18);
                    z += 0.0055 * dmath::exp(-0.5 * (sq(x / 0.018) + by)) - 0.0055 * dmath::exp(-0.5 * (sq((x.abs() - 0.050) / 0.024) + by));
                }
            }
            g.positions.push([x, y, z]);
        }
    }
    for r in 0..rows as u32 { for c in 0..cols as u32 { let cn = (c + 1) % cols as u32; let (a, b, d, e) = (r * cols as u32 + c, r * cols as u32 + cn, (r + 1) * cols as u32 + c, (r + 1) * cols as u32 + cn); g.indices.extend_from_slice(&[a, b, e, a, e, d]); } }
    let t_end = (g.indices.len() / 3) as u32;
    entries.push(ProvenanceEntry { handle: HandleKind::DrivenBy("loop::torso.chest".into()), triangle_ranges: vec![(0, t_end)], vertex_ranges: vec![], triangle_count: t_end as usize, vertex_count: 0 });

    let mut add_tube = |lp: &str, cx: f32, y0: f32, y1: f32, nr: usize, nc: usize, rf: &dyn Fn(f32, f32) -> (f32, f32)| {
        let (t0, base) = ((g.indices.len() / 3) as u32, g.positions.len() as u32);
        for r in 0..=nr {
            let t = r as f32 / nr as f32; let y = y0 + (y1 - y0) * t;
            for c in 0..nc { let th = (c as f32 / nc as f32) * core::f32::consts::TAU; let (st, ct) = dmath::sin_cos(th); let (rx, rz) = rf(t, th); g.positions.push([cx + rx * st, y, rz * ct]); }
        }
        for r in 0..nr as u32 { for c in 0..nc as u32 { let cn = (c + 1) % nc as u32; let (a, b, d, e) = (base + r * nc as u32 + c, base + r * nc as u32 + cn, base + (r + 1) * nc as u32 + c, base + (r + 1) * nc as u32 + cn); g.indices.extend_from_slice(&[a, e, b, a, d, e]); } }
        let t1 = (g.indices.len() / 3) as u32;
        entries.push(ProvenanceEntry { handle: HandleKind::DrivenBy(format!("loop::{lp}")), triangle_ranges: vec![(t0, t1)], vertex_ranges: vec![], triangle_count: (t1 - t0) as usize, vertex_count: 0 });
    };
    add_tube("limb.upper_arm", 0.21, 1.42, 1.12, 14, 24, &|t, _| { let r = if t > 0.80 { 0.052 + (0.045 - 0.052) * ((t - 0.80) / 0.20) } else { 0.052 }; (r, r) });
    add_tube("limb.forearm", 0.21, 1.12, 0.86, 12, 24, &|t, _| { let r = if t < 0.15 { 0.045 + (0.048 - 0.045) * (t / 0.15) } else { 0.048 * (1.0 - 0.35 * ((t - 0.15) / 0.85)) }; (r, r) });
    add_tube("limb.thigh", 0.10, 0.94, 0.50, 16, 32, &|t, th| {
        let br = 0.082 * (1.0 - 0.25 * t);
        if muscular { let (st, ct) = dmath::sin_cos(th); let dr = (0.0055 * dmath::exp(-0.5 * sq(st / 0.30)) * sq(ct.max(0.0)) - 0.0025 * dmath::exp(-0.5 * sq((st.abs() - 0.55) / 0.16)) * ct.max(0.0)) * dmath::exp(-0.5 * sq((t - 0.50) / 0.26)); (br + dr, br + dr) } else { (br, br) }
    });
    add_tube("limb.calf", 0.10, 0.50, 0.08, 16, 32, &|t, th| {
        let br = 0.056 * (1.0 - 0.35 * t);
        if muscular { let (st, ct) = dmath::sin_cos(th); let env = (-ct).max(0.0) * dmath::exp(-0.5 * sq((t - 0.32) / 0.16)); (br, br + (0.0050 * dmath::exp(-0.5 * sq((st.abs() - 0.45) / 0.22)) - 0.0030 * dmath::exp(-0.5 * sq(st / 0.16))) * env) } else { (br, br) }
    });
    g.submeshes.push(SubmeshIR { name: "body:skin".into(), material_index: 0, first_index: 0, index_count: g.indices.len() as u32, zone_bit: None });
    let sk = |n: &str, p: [f32; 3]| SocketIR { name: n.into(), parent_joint: None, position: p, rotation: [0.0, 0.0, 0.0, 1.0], scale: [1.0; 3], radius_m: 0.0, sweep_envelope: None, tags: BTreeMap::new() };
    let mut a = AssetIR::new("tagged_body");
    a.geometry = g;
    a.materials.push(MaterialSlotIR { name: "skin".into(), ..Default::default() });
    a.provenance = Some(ProvenanceTableIR { entries });
    a.sockets = vec![
        sk("bone.hips", [0.0, 0.96, 0.0]), sk("bone.chest", [0.0, 1.32, 0.0]), sk("bone.neck", [0.0, 1.50, 0.0]),
        sk("bone.upperarm_l", [0.21, 1.42, 0.0]), sk("bone.upperarm_r", [-0.21, 1.42, 0.0]),
        sk("bone.forearm_l", [0.21, 1.12, 0.0]), sk("bone.hand_l", [0.21, 0.86, 0.0]),
        sk("bone.thigh_l", [0.10, 0.94, 0.0]), sk("bone.shin_l", [0.10, 0.50, 0.0]), sk("bone.foot_l", [0.10, 0.08, 0.0]),
    ];
    a
}
