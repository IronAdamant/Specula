use super::*;
use specula_asset_ir::{GeometryIR, HandleKind, MaterialSlotIR, ProvenanceEntry, ProvenanceTableIR, SubmeshIR};

struct SynthFootParams {
    arch_mm: f32,
    lat_hover_mm: f32,
    free_ratios: [f32; 5],
    gap_mm: f32,
    pulp_y_mm: f32,
    nail_ratio: f32,
    ball_dorsal_mm: f32,
    web_dorsal_mm: f32,
}

fn build_synthetic_foot(p: &SynthFootParams) -> AssetIR {
    let mut g = GeometryIR::default();
    let fl = 0.270f32;
    let fb = 0.100f32;
    let x0 = 0.050f32; // left foot (`+X` lateral)
    let mut prov_entries = Vec::new();

    // 1. Solid foot body (`limb.foot`): 10 rings from heel (`z=0`) to web (`z=0.220`) across 10 X columns.
    let z_stations = [0.000f32, 0.030, 0.065, 0.095, 0.118, 0.140, 0.165, 0.186, 0.204, 0.220];
    let n_col = 10usize;
    let body_base = g.positions.len() as u32;
    for (ri, &z) in z_stations.iter().enumerate() {
        let u_z = z / fl;
        let arch_bell = if (0.30..=0.64).contains(&u_z) {
            let s = dmath::sin(((u_z - 0.30) / 0.34) * PI);
            s * s
        } else {
            0.0
        };
        let d_h = if z <= 0.165 {
            p.ball_dorsal_mm * 0.001 + 0.012 * (1.0 - z / 0.165)
        } else {
            let t = ((z - 0.165) / (0.220 - 0.165)).clamp(0.0, 1.0);
            (p.ball_dorsal_mm * (1.0 - t) + p.web_dorsal_mm * t) * 0.001
        };
        let _ = ri;
        for c in 0..n_col {
            let u = c as f32 / (n_col - 1) as f32;
            let x = x0 + u * fb;
            let y_bot = if u <= 0.45 {
                (p.arch_mm * 0.001) * arch_bell * (1.0 - u / 0.45).max(0.0)
            } else if u >= 0.72 {
                (p.lat_hover_mm * 0.001) * arch_bell
            } else {
                0.0
            };
            g.positions.push([x, y_bot, z]);
        }
        for c in 0..n_col {
            let u = (n_col - 1 - c) as f32 / (n_col - 1) as f32;
            let x = x0 + u * fb;
            g.positions.push([x, d_h, z]);
        }
    }
    let ring_n = (n_col * 2) as u32;
    for r in 0..(z_stations.len() - 1) as u32 {
        for k in 0..ring_n {
            let kn = (k + 1) % ring_n;
            let (a, b, c, d) = (body_base + r * ring_n + k, body_base + r * ring_n + kn, body_base + (r + 1) * ring_n + k, body_base + (r + 1) * ring_n + kn);
            g.indices.extend_from_slice(&[a, b, d, a, d, c]);
        }
    }
    let foot_tri_end = (g.indices.len() / 3) as u32;
    prov_entries.push(ProvenanceEntry {
        handle: HandleKind::DrivenBy("loop::limb.foot".into()),
        triangle_ranges: vec![(0, foot_tri_end)], vertex_ranges: vec![], triangle_count: foot_tri_end as usize, vertex_count: 0,
    });

    // 2. Five distinct extruded toes (`foot.toes`), medial-to-lateral with monotonic width & length.
    let shares = [0.28f32, 0.21, 0.19, 0.17, 0.15];
    let z_tips = [fl, fl * 0.985, fl * 0.950, fl * 0.895, fl * 0.825];
    let toe_tri_start = foot_tri_end;
    let mut x_cursor = x0;
    let mut nail_quads: Vec<[[f32; 3]; 4]> = Vec::new();
    for k in 0..5usize {
        let slot_w = fb * shares[k];
        let half_w = ((slot_w - p.gap_mm * 0.001) * 0.5).max(0.003);
        let cx = x_cursor + slot_w * 0.5;
        x_cursor += slot_w;
        let len = p.free_ratios[k] * fl;
        let z_t = z_tips[k];
        let z_w = z_t - len;
        let h_m = (0.018 - 0.0015 * k as f32).max(0.010);
        let base = g.positions.len() as u32;
        let n_seg = 4usize;
        let sides = 8usize;
        for s in 0..=n_seg {
            let f = s as f32 / n_seg as f32;
            let z = z_w + len * f;
            let scl = if s == n_seg { 0.82 } else { 1.0 };
            let y_off = if f >= 0.60 { p.pulp_y_mm * 0.001 } else { 0.001 };
            let cy = y_off + h_m * 0.5 * scl;
            for j in 0..sides {
                let th = (j as f32 / sides as f32) * core::f32::consts::TAU;
                let (st, ct) = dmath::sin_cos(th);
                g.positions.push([cx + half_w * scl * ct, (cy + h_m * 0.5 * scl * st).max(y_off), z]);
            }
        }
        for s in 0..n_seg as u32 {
            for j in 0..sides as u32 {
                let jn = (j + 1) % sides as u32;
                let (a, b, c, d) = (base + s * sides as u32 + j, base + s * sides as u32 + jn, base + (s + 1) * sides as u32 + j, base + (s + 1) * sides as u32 + jn);
                g.indices.extend_from_slice(&[a, b, d, a, d, c]);
            }
        }
        let nw = (half_w * 2.0) * p.nail_ratio;
        let yn = p.pulp_y_mm * 0.001 + h_m * 0.92;
        nail_quads.push([[cx - nw * 0.5, yn, z_t - len * 0.35], [cx + nw * 0.5, yn, z_t - len * 0.35], [cx + nw * 0.5, yn, z_t - 0.001], [cx - nw * 0.5, yn, z_t - 0.001]]);
    }
    let toe_tri_end = (g.indices.len() / 3) as u32;
    prov_entries.push(ProvenanceEntry {
        handle: HandleKind::DrivenBy("loop::foot.toes".into()),
        triangle_ranges: vec![(toe_tri_start, toe_tri_end)], vertex_ranges: vec![], triangle_count: (toe_tri_end - toe_tri_start) as usize, vertex_count: 0,
    });
    g.submeshes.push(SubmeshIR { name: "body:foot".into(), material_index: 0, first_index: 0, index_count: g.indices.len() as u32, zone_bit: None });

    // 3. Separate `__specula_nails` submesh (`foot.nails`).
    let nail_i0 = g.indices.len() as u32;
    let nail_t0 = nail_i0 / 3;
    for q in nail_quads {
        let nb = g.positions.len() as u32;
        g.positions.extend_from_slice(&q);
        g.indices.extend_from_slice(&[nb, nb + 1, nb + 2, nb, nb + 2, nb + 3]);
    }
    let nail_t1 = (g.indices.len() / 3) as u32;
    prov_entries.push(ProvenanceEntry {
        handle: HandleKind::DrivenBy("loop::foot.nails".into()),
        triangle_ranges: vec![(nail_t0, nail_t1)], vertex_ranges: vec![], triangle_count: (nail_t1 - nail_t0) as usize, vertex_count: 0,
    });
    g.submeshes.push(SubmeshIR { name: "__specula_nails".into(), material_index: 1, first_index: nail_i0, index_count: g.indices.len() as u32 - nail_i0, zone_bit: None });

    let mut a = AssetIR::new("synth_foot");
    a.geometry = g;
    a.materials.push(MaterialSlotIR { name: "skin".into(), ..Default::default() });
    a.materials.push(MaterialSlotIR { name: "__specula_nails".into(), ..Default::default() });
    a.provenance = Some(ProvenanceTableIR { entries: prov_entries });
    a
}

#[test]
fn anatomical_foot_passes_and_flat_paddle_chicken_claw_foot_fails_every_g6_criterion() {
    let good = build_synthetic_foot(&SynthFootParams {
        arch_mm: 18.0,
        lat_hover_mm: 0.5,
        free_ratios: [0.184, 0.137, 0.113, 0.095, 0.082],
        gap_mm: 1.0,
        pulp_y_mm: 0.3,
        nail_ratio: 0.72,
        ball_dorsal_mm: 36.0,
        web_dorsal_mm: 22.0,
    });
    let r_good = audit_foot_proportions(&good, &good.geometry.positions, &FootProportionsConfig::default());
    assert!(r_good.passed, "anatomical foot must pass G6: {:?}\n{}", r_good.failures, r_good.to_json());
    assert!((12.0..=23.0).contains(&r_good.medial_arch_clearance_mm));
    assert!(r_good.lateral_border_clearance_mm <= 3.0);
    assert!(r_good.max_inter_toe_gap_mm <= 2.2);
    assert!(r_good.monotonic_length_cascade && r_good.monotonic_width_cascade);
    assert!(r_good.max_toe_pulp_y_mm <= 1.2);
    assert!(r_good.max_nail_width_ratio <= 0.85);
    assert!(r_good.dorsal_ball_to_web_slope_deg <= 38.0);

    // Negative control matching current `781e03b1` Spearman foot defects:
    // flat 3.2 mm arch, 2.5x chicken-claw Toe 5 (0.205), 7.5 mm gaps, +2.4 mm hovering claws,
    // overhanging nails (1.05x), and 48 mm -> 14 mm dorsal ball cliff!
    let bad = build_synthetic_foot(&SynthFootParams {
        arch_mm: 3.2,
        lat_hover_mm: 0.5,
        free_ratios: [0.274, 0.260, 0.248, 0.227, 0.206],
        gap_mm: 7.5,
        pulp_y_mm: 2.4,
        nail_ratio: 1.05,
        ball_dorsal_mm: 68.0,
        web_dorsal_mm: 14.0,
    });
    let r_bad = audit_foot_proportions(&bad, &bad.geometry.positions, &FootProportionsConfig::default());
    assert!(!r_bad.passed, "flat paddle + chicken-claw foot MUST fail G6!");
    assert!(r_bad.medial_arch_clearance_mm < 12.0);
    assert!(r_bad.toe_free_ratios[4] > 0.11, "chicken-claw Toe 5 ratio={}", r_bad.toe_free_ratios[4]);
    assert!(r_bad.max_inter_toe_gap_mm > 5.0);
    assert!(r_bad.max_toe_pulp_y_mm > 2.0);
    assert!(r_bad.max_nail_width_ratio > 0.85);
    assert!(r_bad.dorsal_ball_to_web_slope_deg > 38.0, "slope={}", r_bad.dorsal_ball_to_web_slope_deg);
    assert!(r_bad.hotspots.len() >= 6);

    let r_bad2 = audit_foot_proportions(&bad, &bad.geometry.positions, &FootProportionsConfig::default());
    assert_eq!(r_bad, r_bad2);
}
