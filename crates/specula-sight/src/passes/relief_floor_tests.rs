use super::*;
use specula_asset_ir::{GeometryIR, JointIR, MaterialSlotIR, SkeletonIR, SkinWeightsIR, SubmeshIR};

const ID: [f32; 16] = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];
#[inline] fn sq(x: f32) -> f32 { x * x }

fn jt(name: &str, parent: Option<u16>, t: [f32; 3]) -> JointIR {
    JointIR { name: name.into(), parent, bind_translation: t, bind_rotation: [0.0, 0.0, 0.0, 1.0], bind_scale: [1.0; 3], inverse_bind_matrix: ID, tail_hint: None }
}

fn build_synthetic_body(muscular: bool, barrel_sternum: bool, popeye_arm: bool) -> AssetIR {
    let mut g = GeometryIR::default();
    let (mut joints, mut weights) = (Vec::<[u16; 4]>::new(), Vec::<[f32; 4]>::new());
    let skel = SkeletonIR {
        joints: vec![
            jt("hips", None, [0.0, 0.96, 0.0]),          // 0
            jt("chest", Some(0), [0.0, 0.36, 0.0]),      // 1 -> y = 1.32
            jt("neck", Some(1), [0.0, 0.18, 0.0]),       // 2 -> y = 1.50
            jt("upperarm_l", Some(1), [0.21, 0.10, 0.0]),// 3 -> (0.21, 1.42, 0.0)
            jt("forearm_l", Some(3), [0.0, -0.30, 0.0]), // 4 -> (0.21, 1.12, 0.0)
            jt("hand_l", Some(4), [0.0, -0.26, 0.0]),    // 5 -> (0.21, 0.86, 0.0)
            jt("upperarm_r", Some(1), [-0.21, 0.10, 0.0]), // 6
            jt("thigh_l", Some(0), [0.10, -0.02, 0.0]),  // 7 -> (0.10, 0.94, 0.0)
            jt("shin_l", Some(7), [0.0, -0.44, 0.0]),    // 8 -> (0.10, 0.50, 0.0)
            jt("foot_l", Some(8), [0.0, -0.42, 0.0]),    // 9 -> (0.10, 0.08, 0.0)
        ],
    };

    // 1. Torso cylinder (`y = 0.96..1.50`, 28 rows x 48 angular cols).
    let (rows, cols) = (28usize, 48usize);
    let base_t = g.positions.len() as u32;
    for r in 0..=rows {
        let y = 0.96 + 0.54 * (r as f32 / rows as f32);
        for c in 0..cols {
            let th = (c as f32 / cols as f32) * core::f32::consts::TAU;
            let (st, ct) = dmath::sin_cos(th);
            // Anatomical superellipse torso cross-section (`p=2.8` anterior flat-fronted ribcage).
            let exp_s = 2.0 / 2.8;
            let mut x = 0.165 * st.signum() * dmath::pow(st.abs(), exp_s);
            let mut z = 0.115 * ct.signum() * dmath::pow(ct.abs(), exp_s);
            if ct > 0.0 {
                // Anterior chest surface (`+Z`).
                let pec_y = sq((y - 1.34) / 0.036);
                let pec_x = sq((x.abs() - 0.078) / 0.042);
                let stern_x = sq(x / 0.022);
                let sulc_y = sq((y - 1.285) / 0.012);
                if muscular {
                    z += 0.0095 * dmath::exp(-0.5 * (pec_x + pec_y));
                    z -= 0.0038 * dmath::exp(-0.5 * (stern_x + pec_y));
                    z -= 0.0040 * dmath::exp(-0.5 * (pec_x + sulc_y));
                } else if barrel_sternum {
                    // +22.3 mm central sternum barrel dome + zero pec sulcus!
                    z += 0.0223 * dmath::exp(-0.5 * (sq(x / 0.056) + sq((y - 1.32) / 0.080)));
                }
            } else {
                // Posterior back surface (`-Z`).
                let back_y = sq((y - 1.20) / 0.18);
                let sp_x = sq(x / 0.018);
                let er_x = sq((x.abs() - 0.050) / 0.024);
                if muscular {
                    z += 0.0055 * dmath::exp(-0.5 * (sp_x + back_y)); // inward toward +Z
                    z -= 0.0055 * dmath::exp(-0.5 * (er_x + back_y)); // proud erectors toward -Z
                } else {
                    // +6.4 mm positive spine fill pushing midline backward (-Z)
                    z -= 0.0064 * dmath::exp(-0.5 * (sq(x / 0.044) + back_y));
                }
            }
            let _ = &mut x;
            g.positions.push([x, y, z]);
            joints.push([1, 0, 0, 0]);
            weights.push([1.0, 0.0, 0.0, 0.0]);
        }
    }
    for r in 0..rows as u32 {
        for c in 0..cols as u32 {
            let cn = (c + 1) % cols as u32;
            let (a, b, d, e) = (base_t + r * cols as u32 + c, base_t + r * cols as u32 + cn, base_t + (r + 1) * cols as u32 + c, base_t + (r + 1) * cols as u32 + cn);
            g.indices.extend_from_slice(&[a, b, e, a, e, d]);
        }
    }

    // 2. Left arm (`upperarm_l` y=1.42..1.12, `forearm_l` y=1.12..0.86).
    let mut add_tube = |cx: f32, y0: f32, y1: f32, n_r: usize, n_c: usize, bone: u16, rad_fn: &dyn Fn(f32, f32) -> (f32, f32)| {
        let base = g.positions.len() as u32;
        for r in 0..=n_r {
            let t = r as f32 / n_r as f32;
            let y = y0 + (y1 - y0) * t;
            for c in 0..n_c {
                let th = (c as f32 / n_c as f32) * core::f32::consts::TAU;
                let (st, ct) = dmath::sin_cos(th);
                let (rx, rz) = rad_fn(t, th);
                g.positions.push([cx + rx * st, y, rz * ct]);
                joints.push([bone, 0, 0, 0]);
                weights.push([1.0, 0.0, 0.0, 0.0]);
            }
        }
        for r in 0..n_r as u32 {
            for c in 0..n_c as u32 {
                let cn = (c + 1) % n_c as u32;
                let (a, b, d, e) = (base + r * n_c as u32 + c, base + r * n_c as u32 + cn, base + (r + 1) * n_c as u32 + c, base + (r + 1) * n_c as u32 + cn);
                g.indices.extend_from_slice(&[a, e, b, a, d, e]);
            }
        }
    };
    let (ua_r, el_r, fa_r) = if popeye_arm { (0.036, 0.024, 0.052) } else { (0.052, 0.045, 0.048) };
    add_tube(0.21, 1.42, 1.12, 14, 24, 3, &|t, _| {
        let r = if t > 0.80 { ua_r + (el_r - ua_r) * ((t - 0.80) / 0.20) } else { ua_r };
        (r, r)
    });
    add_tube(0.21, 1.12, 0.86, 12, 24, 4, &|t, _| {
        let r = if t < 0.15 { el_r + (fa_r - el_r) * (t / 0.15) } else { fa_r * (1.0 - 0.35 * ((t - 0.15) / 0.85)) };
        (r, r)
    });

    // 3. Left thigh (`thigh_l` y=0.94..0.50) with rectus/vastus modulation vs smooth cylinder.
    add_tube(0.10, 0.94, 0.50, 16, 32, 7, &|t, th| {
        let base_r = 0.082 * (1.0 - 0.25 * t);
        if muscular {
            let (st, ct) = dmath::sin_cos(th);
            let rectus = 0.0055 * dmath::exp(-0.5 * sq(st / 0.30)) * sq(ct.max(0.0));
            let groove = -0.0025 * dmath::exp(-0.5 * sq((st.abs() - 0.55) / 0.16)) * ct.max(0.0);
            let dr = (rectus + groove) * dmath::exp(-0.5 * sq((t - 0.50) / 0.26));
            (base_r + dr, base_r + dr)
        } else {
            (base_r, base_r)
        }
    });

    // 4. Left calf (`shin_l` y=0.50..0.08) with bilobed gastrocnemius cleft vs smooth cylinder.
    add_tube(0.10, 0.50, 0.08, 16, 32, 8, &|t, th| {
        let base_r = 0.056 * (1.0 - 0.35 * t);
        if muscular {
            let (st, ct) = dmath::sin_cos(th);
            let post = (-ct).max(0.0);
            let env = dmath::exp(-0.5 * sq((t - 0.32) / 0.16));
            let lobes = 0.0050 * dmath::exp(-0.5 * sq((st.abs() - 0.45) / 0.22)) * post * env;
            let cleft = -0.0030 * dmath::exp(-0.5 * sq(st / 0.16)) * post * env;
            (base_r, base_r + lobes + cleft)
        } else {
            (base_r, base_r)
        }
    });

    g.submeshes.push(SubmeshIR { name: "body:skin".into(), material_index: 0, first_index: 0, index_count: g.indices.len() as u32, zone_bit: None });
    g.skin = Some(SkinWeightsIR::Four { joints, weights });
    let mut a = AssetIR::new("synth_body");
    a.geometry = g;
    a.skeleton = Some(skel);
    a.materials.push(MaterialSlotIR { name: "skin".into(), ..Default::default() });
    a
}

#[test]
fn exempt_crease_registry_matches_canonical_loops_case_insensitively() {
    assert_eq!(EXEMPT_CREASE_LOOPS.len(), 6);
    for name in EXEMPT_CREASE_LOOPS {
        assert!(is_exempt_crease_loop(name));
        assert!(is_exempt_crease_loop(&format!("loop::{name}")));
        assert!(is_exempt_crease_loop(&format!("loop:{}", name.to_ascii_uppercase())));
    }
    assert!(!is_exempt_crease_loop("face.ear"));
    assert!(!is_exempt_crease_loop("torso.abdomen"));
}

#[test]
fn muscular_body_passes_and_smooth_barrel_popeye_body_fails_all_floors() {
    let cfg = ReliefFloorConfig { muscle: 0.90, ..Default::default() };

    let good = build_synthetic_body(true, false, false);
    let r_good = audit_relief_floor(&good, &good.geometry.positions, &cfg);
    assert!(r_good.passed, "muscular anatomical body must pass relief_floor: {:?}\n{}", r_good.failures, r_good.to_json());
    assert!(r_good.pec_belly_proj_mm >= 4.5);
    assert!(r_good.sternal_cleft_depth_mm >= 1.8);
    assert!(r_good.pec_sulcus_depth_mm >= 1.5);
    assert!(r_good.spinal_furrow_depth_mm >= 3.0);
    assert!(r_good.biceps_to_forearm_width_ratio >= 0.92);
    assert!(r_good.elbow_to_biceps_girth_ratio >= 0.78);
    assert!(r_good.quad_rectus_relief_mm >= 3.0);
    assert!(r_good.gastroc_bilobe_cleft_mm >= 1.5);

    // Negative control: +22.3 mm central sternum barrel dome + +6.4 mm spine fill + Popeye forearm + smooth legs.
    let bad = build_synthetic_body(false, true, true);
    let r_bad = audit_relief_floor(&bad, &bad.geometry.positions, &cfg);
    assert!(!r_bad.passed, "barrel sternum + spine fill + Popeye arm + smooth legs MUST fail!");
    assert!(r_bad.sternal_cleft_depth_mm < 0.0, "barrel dome must yield negative sternal cleft: {}", r_bad.sternal_cleft_depth_mm);
    assert!(r_bad.pec_sulcus_depth_mm < 1.5);
    assert!(r_bad.spinal_furrow_depth_mm < 0.0, "positive spine fill must yield negative spinal furrow: {}", r_bad.spinal_furrow_depth_mm);
    assert!(r_bad.biceps_to_forearm_width_ratio < 0.92);
    assert!(r_bad.elbow_to_biceps_girth_ratio < 0.78);
    assert!(r_bad.quad_rectus_relief_mm < 1.0);
    assert!(r_bad.gastroc_bilobe_cleft_mm < 0.0);
    assert!(r_bad.hotspots.len() >= 5);

    // Low-muscle (`< 0.35`) mesh skips relief floor cleanly.
    let skip = audit_relief_floor(&bad, &bad.geometry.positions, &ReliefFloorConfig { muscle: 0.20, ..Default::default() });
    assert!(skip.passed && skip.skipped_low_muscle);

    // Determinism check.
    let r_bad2 = audit_relief_floor(&bad, &bad.geometry.positions, &cfg);
    assert_eq!(r_bad, r_bad2);
    assert_eq!(r_bad.to_json().to_string(), r_bad2.to_json().to_string());
}
