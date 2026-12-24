use super::snapshot_diff::*;
use specula_core::{dmath, Json};
use specula_model::math3;

fn encode_n(n: [f32; 3]) -> [u8; 4] {
    let u = math3::normalize(n);
    [
        dmath::round((u[0] * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0) as u8,
        dmath::round((u[1] * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0) as u8,
        dmath::round((u[2] * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0) as u8,
        255,
    ]
}

#[test]
fn metric_table_diff_evaluates_polarities_ranges_and_missing_paths() {
    let before = Json::obj([
        ("fringe", Json::obj([("edge_speckle_px", Json::from(14)), ("contact_pct", Json::from(24.4))])),
        ("mouth", Json::obj([("gap_mm", Json::from(2.8))])),
        ("stable_val", Json::from(10.0)),
    ]);
    let after = Json::obj([
        ("fringe", Json::obj([("edge_speckle_px", Json::from(2)), ("contact_pct", Json::from(61.0))])),
        ("mouth", Json::obj([("gap_mm", Json::from(1.0))])),
        ("stable_val", Json::from(10.02)),
    ]);

    let rules = vec![
        MetricDiffRule { path: "fringe.edge_speckle_px".into(), polarity: MetricPolarity::LowerIsBetter, tolerance: 0.5 },
        MetricDiffRule { path: "fringe.contact_pct".into(), polarity: MetricPolarity::HigherIsBetter, tolerance: 0.5 },
        MetricDiffRule { path: "mouth.gap_mm".into(), polarity: MetricPolarity::TargetRange { min: 0.85, max: 1.25 }, tolerance: 0.05 },
        MetricDiffRule { path: "stable_val".into(), polarity: MetricPolarity::LowerIsBetter, tolerance: 0.05 },
        MetricDiffRule { path: "missing.metric".into(), polarity: MetricPolarity::LowerIsBetter, tolerance: 0.1 },
    ];

    let rep = diff_metric_tables(&before, &after, &rules);
    assert!(rep.passed, "pure improvements must pass: {:?}", rep.regressions);
    assert_eq!(rep.improvements.len(), 3);
    assert!(rep.regressions.is_empty());
    assert_eq!(rep.entries[0].status, MetricDiffStatus::Improved);
    assert_eq!(rep.entries[1].status, MetricDiffStatus::Improved);
    assert_eq!(rep.entries[2].status, MetricDiffStatus::Improved);
    assert_eq!(rep.entries[3].status, MetricDiffStatus::Unchanged);
    assert_eq!(rep.entries[4].status, MetricDiffStatus::Missing);

    // Reverse direction (after -> before) must report 3 regressions and fail!
    let rep_reg = diff_metric_tables(&after, &before, &rules);
    assert!(!rep_reg.passed);
    assert_eq!(rep_reg.regressions.len(), 3);
    assert_eq!(rep_reg.to_json().get("passed").and_then(Json::as_bool), Some(false));

    // Empty rules flattens all numeric leaves deterministically and marks changed values as Changed
    let flat = diff_metric_tables(&before, &after, &[]);
    assert_eq!(flat.entries.len(), 4);
    assert!(flat.passed);
    assert!(flat.entries.iter().all(|e| e.status == MetricDiffStatus::Changed));
    let flat_same = diff_metric_tables(&before, &before, &[]);
    assert!(flat_same.entries.iter().all(|e| e.status == MetricDiffStatus::Unchanged));

    // Vanished explicit-rule metric (Some -> None) MUST regress and fail!
    let after_missing = Json::obj([("fringe", Json::obj([("contact_pct", Json::from(61.0))]))]);
    let rep_vanished = diff_metric_tables(&before, &after_missing, &[
        MetricDiffRule { path: "fringe.edge_speckle_px".into(), polarity: MetricPolarity::LowerIsBetter, tolerance: 0.5 },
    ]);
    assert!(!rep_vanished.passed, "vanished metric must fail as regression");
    assert_eq!(rep_vanished.entries[0].status, MetricDiffStatus::Missing);
    assert_eq!(rep_vanished.regressions.len(), 1);
}

#[test]
fn visual_delta_strip_produces_3x1_png_and_nonzero_diff_on_edited_image() {
    let (w, h) = (32u32, 32u32);
    let n = (w * h) as usize;
    let mut img_a = vec![0u8; n * 4];
    for py in 0..h {
        for px in 0..w {
            let o = (py * w + px) as usize * 4;
            img_a[o..o + 4].copy_from_slice(&[(px * 6) as u8, (py * 6) as u8, 120, 255]);
        }
    }

    // Identical images -> zero diff, blank ASCII grid, valid 3x1 PNG
    let same = compose_visual_delta_strip(&img_a, &img_a, w, h, ["BEFORE", "AFTER", "DELTA"], 4.0);
    assert_eq!((same.canvas.width, same.canvas.height), (w * 3, h));
    assert_eq!(same.mean_abs_diff, 0.0);
    assert_eq!(same.p99_abs_diff, 0.0);
    assert_eq!(same.changed_px_ratio, 0.0);
    assert_eq!(same.ascii_grid.lines().count(), 16);
    assert!(same.ascii_grid.chars().all(|c| c == ' ' || c == '\n'), "identical ASCII grid must be blank");
    let png_bytes = same.canvas.to_png();
    let dec = specula_core::png::decode(&png_bytes).expect("valid 3x1 PNG");
    assert_eq!((dec.width, dec.height), (w * 3, h));

    // Edited quadrant -> non-zero metrics & non-blank ASCII grid
    let mut img_b = img_a.clone();
    for py in 8..24 {
        for px in 8..24 {
            let o = (py * w + px) as usize * 4;
            img_b[o] = 250; img_b[o + 1] = 20; img_b[o + 2] = 20;
        }
    }
    let edited = compose_visual_delta_strip(&img_a, &img_b, w, h, ["BEFORE", "AFTER", "DELTA x4"], 4.0);
    assert!(edited.mean_abs_diff > 0.05);
    assert!(edited.p99_abs_diff > 0.25);
    assert!((edited.changed_px_ratio - 0.25).abs() < 0.02);
    assert!(edited.ascii_grid.chars().any(|c| c != ' ' && c != '\n'));
    assert_eq!(edited.to_json().get("width").and_then(Json::as_u64), Some(u64::from(w * 3)));
}

#[test]
fn seed_divergence_fails_on_identical_seeds_and_passes_on_varied_normal_fields() {
    let (w, h) = (32u32, 32u32);
    let n = (w * h) as usize;
    let make_seed = |yaw_deg: f32, shift_x: i32| -> (Vec<u8>, Vec<f32>) {
        let (sy, cy) = dmath::sin_cos(yaw_deg.to_radians());
        let mut rgba = vec![0u8; n * 4];
        let mut depth = vec![0.0f32; n];
        for py in 4..28 {
            for px in 4..28 {
                let dx = (px as i32 - 16 - shift_x) as f32 / 12.0;
                let dy = (py as i32 - 16) as f32 / 12.0;
                if dx * dx + dy * dy <= 1.0 {
                    let i = (py * w + px) as usize;
                    depth[i] = 0.5;
                    let nz = (1.0 - dx * dx - dy * dy).max(0.01).sqrt();
                    let n_rot = [dx * cy + nz * sy, dy, -dx * sy + nz * cy];
                    rgba[i * 4..i * 4 + 4].copy_from_slice(&encode_n(n_rot));
                }
            }
        }
        (rgba, depth)
    };

    let cfg = SeedDivergenceConfig { min_normal_angle_deg: 10.0, min_silhouette_divergence: 0.03 };

    // Near-identical seeds (yaw 0 deg vs 1 deg, no shift) -> MUST FAIL!
    let (n0, z0) = make_seed(0.0, 0);
    let (n1, z1) = make_seed(1.0, 0);
    let rep_same = audit_seed_divergence(&[
        SeedSnapshotInput { seed_label: "seed_1".into(), width: w, height: h, geo_normals_rgba: &n0, mask: None, depth: Some(&z0), draw_ids: None },
        SeedSnapshotInput { seed_label: "seed_2".into(), width: w, height: h, geo_normals_rgba: &n1, mask: None, depth: Some(&z1), draw_ids: None },
    ], &cfg);
    assert!(!rep_same.passed, "near-identical seeds must FAIL");
    assert_eq!(rep_same.identical_pairs, vec!["seed_1 vs seed_2".to_owned()]);
    assert!(rep_same.min_pair_normal_angle_deg < 2.0);
    assert!((rep_same.max_pair_iou - 1.0).abs() < 1e-4);

    // Low-angle pair (5 deg < 10 deg) WITH silhouette shift (> 0.03) MUST STILL FAIL (no && loophole)!
    let (nl0, zl0) = make_seed(0.0, 0);
    let (nl1, zl1) = make_seed(5.0, 2);
    let rep_loophole = audit_seed_divergence(&[
        SeedSnapshotInput { seed_label: "low_a".into(), width: w, height: h, geo_normals_rgba: &nl0, mask: None, depth: Some(&zl0), draw_ids: None },
        SeedSnapshotInput { seed_label: "low_b".into(), width: w, height: h, geo_normals_rgba: &nl1, mask: None, depth: Some(&zl1), draw_ids: None },
    ], &cfg);
    assert!(!rep_loophole.passed, "5-deg pair with silhouette shift must NOT bypass normal divergence");
    assert!(rep_loophole.pairs[0].silhouette_divergence > 0.03);
    assert!(rep_loophole.pairs[0].mean_normal_angle_deg < 10.0);

    // Distinct 3 seeds (yaw 0, +25, -25 deg and distinct silhouettes) -> MUST PASS!
    let (na, za) = make_seed(0.0, 0);
    let (nb, zb) = make_seed(25.0, -1);
    let (nc, zc) = make_seed(-25.0, 1);
    let rep_div = audit_seed_divergence(&[
        SeedSnapshotInput { seed_label: "s1".into(), width: w, height: h, geo_normals_rgba: &na, mask: None, depth: Some(&za), draw_ids: None },
        SeedSnapshotInput { seed_label: "s2".into(), width: w, height: h, geo_normals_rgba: &nb, mask: None, depth: Some(&zb), draw_ids: None },
        SeedSnapshotInput { seed_label: "s3".into(), width: w, height: h, geo_normals_rgba: &nc, mask: None, depth: Some(&zc), draw_ids: None },
    ], &cfg);
    assert!(rep_div.passed, "distinct normal & silhouette fields must PASS: {:?}", rep_div.failures);
    assert_eq!(rep_div.pair_count, 3);
    assert!(rep_div.min_pair_normal_angle_deg >= 20.0, "min_ang={}", rep_div.min_pair_normal_angle_deg);
    assert!(rep_div.identical_pairs.is_empty());
    assert_eq!(rep_div.to_json().get("pair_count").and_then(Json::as_u64), Some(3));

    // Blank seeds (zero foreground) must fail closed!
    let (blank_n, blank_z) = (vec![0u8; n * 4], vec![0.0f32; n]);
    let rep_blank = audit_seed_divergence(&[
        SeedSnapshotInput { seed_label: "b1".into(), width: w, height: h, geo_normals_rgba: &blank_n, mask: None, depth: Some(&blank_z), draw_ids: None },
        SeedSnapshotInput { seed_label: "b2".into(), width: w, height: h, geo_normals_rgba: &blank_n, mask: None, depth: Some(&blank_z), draw_ids: None },
    ], &SeedDivergenceConfig { min_normal_angle_deg: 0.0, min_silhouette_divergence: 0.0 });
    assert!(!rep_blank.passed);
}
