use super::*;
use specula_asset_ir::{GeometryIR, MaterialSlotIR, SubmeshIR};

/// Builds a closed tube along +Y from `y = 0` to `y = len_m` centered at `(cx, _, cz)`
/// with cross-section radius `radius_fn(t)`.
fn make_tube(
    cx: f32,
    cz: f32,
    len_m: f32,
    rings: usize,
    sides: usize,
    radius_fn: impl Fn(f32) -> f32,
) -> (Vec<[f32; 3]>, Vec<u32>) {
    let mut pos = Vec::with_capacity((rings + 1) * sides);
    let mut idx = Vec::new();
    for r in 0..=rings {
        let t = r as f32 / rings as f32;
        let y = t * len_m;
        let rad = radius_fn(t);
        for s in 0..sides {
            let ang = (s as f32 / sides as f32) * 2.0 * PI;
            let (sn, cs) = dmath::sin_cos(ang);
            pos.push([cx + rad * cs, y, cz + rad * sn]);
        }
    }
    for r in 0..rings {
        for s in 0..sides {
            let s1 = (s + 1) % sides;
            let a = (r * sides + s) as u32;
            let b = (r * sides + s1) as u32;
            let c = ((r + 1) * sides + s1) as u32;
            let d = ((r + 1) * sides + s) as u32;
            idx.extend_from_slice(&[a, b, c, a, c, d]);
        }
    }
    (pos, idx)
}

#[test]
fn tapered_finger_cylinder_passes_with_ratio_around_1_32() {
    // Radius tapers linearly from 10.2 mm at t=0 to 6.8 mm at t=1.
    let len = 0.080f32;
    let (pos, idx) = make_tube(0.0, 0.0, len, 24, 24, |t| 0.0102 * (1.0 - 0.33 * t));
    let axis = [[0.0, 0.0, 0.0], [0.0, 0.040, 0.0], [0.0, len, 0.0]];
    let rep = analyze_polyline_taper("index_finger", &pos, &idx, &axis, 15, 0.025, &TaperBounds::default());
    assert!(rep.passed, "clean tapered finger must pass: {:?}", rep.failures);
    assert!(
        (rep.proximal_to_distal_taper_ratio - 1.32).abs() < 0.08,
        "expected ratio ~1.32, got {}",
        rep.proximal_to_distal_taper_ratio
    );
    assert!(rep.bulbous_tip_ratio <= 0.92, "bulbous={}", rep.bulbous_tip_ratio);
    assert_eq!(rep.monotonicity_violations, 0);
}

#[test]
fn sausage_cylinder_with_bulbous_tip_fails() {
    let len = 0.080f32;
    let (pos, idx) = make_tube(0.0, 0.0, len, 24, 24, |t| {
        // Uniform 8.5 mm shaft swelling out to 10.5 mm bulbous tip at t >= 0.72.
        if t < 0.70 {
            0.0085
        } else {
            0.0085 + 0.0022 * dmath::sin(((t - 0.70) / 0.30) * PI)
        }
    });
    let axis = [[0.0, 0.0, 0.0], [0.0, len, 0.0]];
    let rep = analyze_polyline_taper("sausage_digit", &pos, &idx, &axis, 15, 0.025, &TaperBounds::default());
    assert!(!rep.passed, "bulbous sausage digit must FAIL");
    assert!(rep.bulbous_tip_ratio > 1.05, "bulbous={}", rep.bulbous_tip_ratio);
    assert!(rep.proximal_to_distal_taper_ratio < 1.18, "ratio={}", rep.proximal_to_distal_taper_ratio);
}

#[test]
fn adjacent_curled_cylinders_isolated_by_skin_weights() {
    // Two closely-spaced cylinders only 18 mm center-to-center:
    // - Cylinder A (joint 1): cleanly tapered finger (r = 8.0mm -> 5.4mm)
    // - Cylinder B (joint 2): giant bulbous adjacent finger/spear right next to it (r = 12mm -> 15mm)
    let len = 0.080f32;
    let (mut pos, mut idx) = make_tube(0.0, 0.0, len, 20, 20, |t| 0.0080 * (1.0 - 0.32 * t));
    let n_a = pos.len();
    let (pos_b, idx_b) = make_tube(0.018, 0.0, len, 20, 20, |t| 0.012 + 0.003 * t);
    pos.extend_from_slice(&pos_b);
    for i in idx_b {
        idx.push(i + n_a as u32);
    }

    let mut skin_joints = vec![[1u16, 0, 0, 0]; n_a];
    let mut skin_weights = vec![[1.0f32, 0.0, 0.0, 0.0]; n_a];
    skin_joints.resize(pos.len(), [2u16, 0, 0, 0]);
    skin_weights.resize(pos.len(), [1.0f32, 0.0, 0.0, 0.0]);

    let axis_a = [[0.0, 0.0, 0.0], [0.0, len, 0.0]];
    // Pass generous r_bound = 0.030m that overlaps cylinder B — skin weights must cleanly isolate A!
    let rep = analyze_rigged_chain_taper(
        "index_isolated",
        &pos,
        &idx,
        &skin_joints,
        &skin_weights,
        &[1],
        &axis_a,
        15,
        0.030,
        &TaperBounds::default(),
    );
    assert!(rep.passed, "skin-isolated finger A must pass without cylinder B contamination: {:?}", rep.failures);
    assert!(rep.proximal_width_mm < 17.5, "contaminated width={}", rep.proximal_width_mm);
    assert!(rep.proximal_to_distal_taper_ratio > 1.22, "ratio={}", rep.proximal_to_distal_taper_ratio);
}

#[test]
fn cpu_run_pass_handles_unrigged_tapered_prop() {
    let (pos, idx) = make_tube(0.0, 0.0, 0.50, 16, 16, |t| 0.06 * (1.0 - 0.32 * t));
    let mut g = GeometryIR { positions: pos, indices: idx, ..GeometryIR::default() };
    g.submeshes.push(SubmeshIR {
        name: "branch".into(),
        material_index: 0,
        first_index: 0,
        index_count: g.indices.len() as u32,
        zone_bit: None,
    });
    let mut asset = AssetIR::new("tree_branch");
    asset.geometry = g;
    asset.materials.push(MaterialSlotIR { name: "bark".into(), ..MaterialSlotIR::default() });

    let out1 = run(&asset, 128);
    let out2 = run(&asset, 128);
    assert_eq!(out1.pass, "taper_profile");
    assert_eq!(out1.png_bytes, out2.png_bytes);
    assert_eq!(out1.metrics, out2.metrics);
    assert_eq!(out1.metrics.get("passed").and_then(Json::as_bool), Some(true));
    let dec = specula_core::png::decode(&out1.png_bytes).expect("valid png");
    assert_eq!((dec.width, dec.height), (out1.width, out1.height));
}

#[test]
fn anatomical_thumb_with_ip_knuckle_and_hemispherical_tip_cap_passes() {
    // Muscular CMC base -> mid shaft -> anatomical IP knuckle at t=0.74 -> tapered distal phalanx
    // -> hemispherical fingertip dome rounding sharply for t > 0.90.
    let len = 0.068f32;
    let (pos, idx) = make_tube(0.0, 0.0, len, 32, 24, |t| {
        let base = 0.0140 * (1.0 - 0.36 * t);
        let ip_bulge = 0.0014 * dmath::exp(-0.5 * ((t - 0.74) / 0.035) * ((t - 0.74) / 0.035));
        let tip_cap = if t > 0.90 {
            let u = ((t - 0.90) / 0.10).clamp(0.0, 1.0);
            (1.0 - 0.78 * u * u).max(0.20)
        } else {
            1.0
        };
        (base + ip_bulge) * tip_cap
    });
    let axis = [[0.0, 0.0, 0.0], [0.0, 0.028, 0.0], [0.0, 0.050, 0.0], [0.0, len, 0.0]];
    let thumb_bounds = TaperBounds {
        min_taper_ratio: 1.15,
        max_taper_ratio: 1.65,
        ..TaperBounds::default()
    };
    let rep = analyze_polyline_taper("thumb_r", &pos, &idx, &axis, 12, 0.032, &thumb_bounds);
    assert!(rep.passed, "anatomical thumb with IP knuckle & rounded tip cap must pass: {:?}", rep.failures);
    assert!(
        rep.proximal_to_distal_taper_ratio >= 1.15 && rep.proximal_to_distal_taper_ratio <= 1.65,
        "ratio={}",
        rep.proximal_to_distal_taper_ratio
    );
    assert!(rep.bulbous_tip_ratio <= 0.92, "bulbous={}", rep.bulbous_tip_ratio);
}

#[test]
fn proximal_open_sliver_does_not_falsely_fail_while_widening_sausage_fails() {
    // Reproduces CMC-base skin-weight fade-out: for t < 0.11 only a narrow ~60 deg arc belongs
    // to joint 1, leaving a shallow open sliver at t = 0.06 (small area and depth << width),
    // while t >= 0.11 is a full closed tube.
    let (len, rings, sides) = (0.068f32, 32usize, 24usize);
    let make_sliver_skin = || {
        let mut sj = Vec::with_capacity((rings + 1) * sides);
        let mut sw = Vec::with_capacity((rings + 1) * sides);
        for r in 0..=rings {
            let t = r as f32 / rings as f32;
            for s in 0..sides {
                let in_chain = t >= 0.11 || s < 4;
                sj.push(if in_chain { [1u16, 0, 0, 0] } else { [0u16, 0, 0, 0] });
                sw.push(if in_chain { [1.0f32, 0.0, 0.0, 0.0] } else { [0.0f32, 0.0, 0.0, 0.0] });
            }
        }
        (sj, sw)
    };
    let (sj, sw) = make_sliver_skin();
    let axis = [[0.0, 0.0, 0.0], [0.0, 0.034, 0.0], [0.0, len, 0.0]];

    // 1. Cleanly tapering thumb with degenerate t = 0.06 proximal open sliver must PASS with 0 violations.
    let (pos_ok, idx_ok) = make_tube(0.0, 0.0, len, rings, sides, |t| 0.0140 * (1.0 - 0.36 * t));
    let thumb_bounds = TaperBounds { min_taper_ratio: 1.15, max_taper_ratio: 1.65, ..TaperBounds::default() };
    let ok = analyze_rigged_chain_taper("thumb_sliver_ok", &pos_ok, &idx_ok, &sj, &sw, &[1], &axis, 12, 0.032, &thumb_bounds);
    assert!(ok.slices.len() >= 10 && ok.slices[0].t < 0.12, "expected proximal sliver slice at t < 0.12: {:?}", ok.slices.first());
    assert!(
        ok.slices[0].width_mm < ok.slices[1].width_mm * 0.75 && ok.slices[0].depth_mm < 0.35 * ok.slices[0].width_mm,
        "test must exercise a true degenerate proximal sliver: s0={:?} s1={:?}",
        ok.slices[0],
        ok.slices[1]
    );
    assert_eq!(ok.monotonicity_violations, 0, "proximal sliver must not trigger false violations: {:?}", ok.failures);
    assert!(ok.passed, "smooth tapering thumb with proximal sliver must pass: {:?}", ok.failures);

    // 2. Same proximal open sliver on a genuinely widening mid-to-distal sausage cylinder must STILL FAIL!
    let (pos_bad, idx_bad) = make_tube(0.0, 0.0, len, rings, sides, |t| {
        if t < 0.20 { 0.0085 } else { 0.0085 + 0.0055 * ((t - 0.20) / 0.80) }
    });
    let bounds = TaperBounds::default();
    let bad = analyze_rigged_chain_taper("sausage_widening", &pos_bad, &idx_bad, &sj, &sw, &[1], &axis, 12, 0.032, &bounds);
    assert!(bad.slices[0].t < 0.12, "expected proximal sliver in sausage case too");
    assert!(!bad.passed, "widening mid-to-distal sausage cylinder must FAIL");
    assert!(
        bad.monotonicity_violations > bounds.max_monotonicity_violations,
        "widening sausage must fail monotonicity: violations={}",
        bad.monotonicity_violations
    );
    assert!(bad.bulbous_tip_ratio > bounds.max_bulbous_tip_ratio, "bulbous={}", bad.bulbous_tip_ratio);
}
