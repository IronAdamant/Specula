use super::temporal_vulkan::*;
use specula_core::math::{Mat4, Vec3, Vec4};
use specula_core::{dmath, Json};

/// Renders a synthetic flat quad at `z = z_plane`, `x in [-hx, hx]`, `y in [-hy, hy]`
/// with exact Vulkan reversed-Z perspective projection & world-anchored shading.
fn render_plane_orbit_frame(
    w: u32, h: u32, az_deg: f32, time_s: f64, half_ext: [f32; 2], draw_id: u32,
) -> TemporalFrameInput {
    let (hx, hy) = (half_ext[0], half_ext[1]);
    let z_plane = 0.0f32;
    let lod_histogram = [1, 0, 0, 0];
    let (sa, ca) = dmath::sin_cos(az_deg.to_radians());
    let dist = 1.6f32;
    let eye = Vec3::new(dist * sa, 0.0, dist * ca);
    let view = Mat4::look_at_rh(eye, Vec3::ZERO, Vec3::Y);
    let proj = Mat4::perspective_vk_reverse_z(40.0f32.to_radians(), w as f32 / h as f32, DEFAULT_NEAR_M);
    let vp = proj * view;
    let inv = vp.inverse().expect("invertible");

    let n = (w as usize) * (h as usize);
    let mut rgba = vec![16u8; n * 4];
    let mut draw_ids = vec![0u32; n];
    let mut depth = vec![0.0f32; n];
    for py in 0..h {
        for px in 0..w {
            let nx = ((px as f32 + 0.5) / w as f32) * 2.0 - 1.0;
            let ny = ((py as f32 + 0.5) / h as f32) * 2.0 - 1.0;
            let p_near = inv.mul_vec4(Vec4::new(nx, ny, 1.0, 1.0));
            let p_mid = inv.mul_vec4(Vec4::new(nx, ny, 0.5, 1.0));
            let o = p_near.truncate() * (1.0 / p_near.w);
            let dir = (p_mid.truncate() * (1.0 / p_mid.w) - o).normalize();
            if dir.z.abs() < 1e-6 { continue; }
            let t = (z_plane - o.z) / dir.z;
            if t <= 0.0 { continue; }
            let hit = o + dir * t;
            if hit.x.abs() <= hx && hit.y.abs() <= hy {
                let clip = vp.mul_vec4(hit.extend(1.0));
                let d = clip.z / clip.w;
                if d > 1e-6 && d <= 1.0 {
                    let i = (py * w + px) as usize;
                    depth[i] = d;
                    draw_ids[i] = draw_id;
                    // Smooth world-anchored gradient (invariant under camera orbit)
                    let r = dmath::round((0.40 + 0.25 * (hit.x / hx)) * 255.0).clamp(0.0, 255.0) as u8;
                    let g = dmath::round((0.45 + 0.25 * (hit.y / hy)) * 255.0).clamp(0.0, 255.0) as u8;
                    rgba[i * 4..i * 4 + 4].copy_from_slice(&[r, g, 128, 255]);
                }
            }
        }
    }
    TemporalFrameInput {
        time_s, width: w, height: h, pbr_rgba: rgba, draw_ids, depth,
        view_proj: vp.cols, inv_view_proj: inv.cols,
        near_m: DEFAULT_NEAR_M, ortho_far_m: None, lod_histogram,
    }
}

fn make_2d_frame(w: u32, h: u32, time_s: f64, rect: (u32, u32, u32, u32), luma: u8, lod_histogram: [u32; 4]) -> TemporalFrameInput {
    let view = Mat4::look_at_rh(Vec3::new(0.0, 0.0, 2.0), Vec3::ZERO, Vec3::Y);
    let proj = Mat4::perspective_vk_reverse_z(45.0f32.to_radians(), w as f32 / h as f32, DEFAULT_NEAR_M);
    let vp = proj * view;
    let inv = vp.inverse().expect("inv");
    let n = (w * h) as usize;
    let mut rgba = vec![0u8; n * 4];
    let mut draw_ids = vec![1u32; n];
    let mut depth = vec![DEFAULT_NEAR_M / 4.0; n];
    for i in 0..n { rgba[i * 4..i * 4 + 4].copy_from_slice(&[80, 80, 80, 255]); }
    for py in rect.1..rect.3.min(h) {
        for px in rect.0..rect.2.min(w) {
            let i = (py * w + px) as usize;
            draw_ids[i] = 2;
            depth[i] = DEFAULT_NEAR_M / 2.0;
            rgba[i * 4..i * 4 + 4].copy_from_slice(&[luma, luma, luma, 255]);
        }
    }
    TemporalFrameInput {
        time_s, width: w, height: h, pbr_rgba: rgba, draw_ids, depth,
        view_proj: vp.cols, inv_view_proj: inv.cols,
        near_m: DEFAULT_NEAR_M, ortho_far_m: None, lod_histogram,
    }
}

#[test]
fn linear_depth_matches_vulkan_reversed_z_perspective_and_ortho() {
    let p_persp = Mat4::perspective_vk_reverse_z(50.0f32.to_radians(), 1.0, DEFAULT_NEAR_M);
    for &z in &[0.25f32, 2.5, 18.0, 250.0] {
        let clip = p_persp.mul_vec4(Vec4::new(0.0, 0.0, -z, 1.0));
        let d = clip.z / clip.w;
        let recovered = linear_depth_m(d, DEFAULT_NEAR_M, None).expect("persp depth");
        assert!((recovered - z).abs() < 1e-3 * z.max(1.0), "z={z}, got={recovered}");
    }
    let p_ortho = Mat4::orthographic_vk_reverse_z(-1.0, 1.0, -1.0, 1.0, DEFAULT_NEAR_M, ORTHO_FAR_M);
    for &z in &[0.5f32, 12.0, 500.0, 4200.0] {
        let clip = p_ortho.mul_vec4(Vec4::new(0.0, 0.0, -z, 1.0));
        let d = clip.z / clip.w;
        let recovered = linear_depth_m(d, DEFAULT_NEAR_M, Some(ORTHO_FAR_M)).expect("ortho depth");
        assert!((recovered - z).abs() < 1e-2, "ortho z={z}, got={recovered}");
    }
    assert!(linear_depth_m(0.0, DEFAULT_NEAR_M, None).is_none());
}

#[test]
fn orbit_reprojection_passes_clean_and_catches_single_frame_firefly_impulse() {
    let (w, h) = (64u32, 64u32);
    let f0 = render_plane_orbit_frame(w, h, -6.0, 0.0, [0.42, 0.42], 7);
    let f1 = render_plane_orbit_frame(w, h, 0.0, 0.5, [0.42, 0.42], 7);
    let f2 = render_plane_orbit_frame(w, h, 6.0, 1.0, [0.42, 0.42], 7);

    let cfg = TemporalOrbitConfig { max_firefly_px: 0, ..TemporalOrbitConfig::default() };
    let clean = audit_temporal_orbit(&[f0.clone(), f1.clone(), f2.clone()], &cfg);
    assert!(clean.passed, "clean static orbit must pass: {:?}", clean.failures);
    assert!(clean.matched_samples > 400, "matched={}", clean.matched_samples);
    assert!(clean.mean_reproj_luma_err < 0.015, "mean_err={}", clean.mean_reproj_luma_err);
    assert!(clean.shadow_crawl_score < 0.015, "crawl={}", clean.shadow_crawl_score);
    assert_eq!(clean.firefly_px, 0);
    assert_eq!(clean.to_json().get("firefly_px").and_then(Json::as_u64), Some(0));

    // Inject a 1-frame firefly impulse at center pixel (32, 32) in frame 1 ONLY
    let mut f1_ff = f1.clone();
    let idx = (32 * w + 32) as usize;
    f1_ff.pbr_rgba[idx * 4..idx * 4 + 4].copy_from_slice(&[255, 255, 255, 255]);
    let bad = audit_temporal_orbit(&[f0, f1_ff, f2], &cfg);
    assert!(!bad.passed, "injected 1-frame firefly must fail");
    assert!(bad.firefly_px >= 1, "expected firefly_px >= 1, got {}", bad.firefly_px);
}

#[test]
fn motion_audit_passes_smooth_motion_and_catches_silhouette_and_3d_teleports() {
    let (w, h) = (64u32, 64u32);
    // Smooth constant velocity (+4 px/frame)
    let smooth_frames = vec![
        make_2d_frame(w, h, 0.0, (10, 20, 22, 32), 180, [1, 0, 0, 0]),
        make_2d_frame(w, h, 0.1, (14, 20, 26, 32), 180, [1, 0, 0, 0]),
        make_2d_frame(w, h, 0.2, (18, 20, 30, 32), 180, [1, 0, 0, 0]),
    ];
    let smooth_pos = vec![
        vec![[0.0, 0.0, 0.0], [0.1, 0.0, 0.0], [0.0, 0.1, 0.0]],
        vec![[0.02, 0.0, 0.0], [0.12, 0.0, 0.0], [0.02, 0.1, 0.0]],
        vec![[0.04, 0.0, 0.0], [0.14, 0.0, 0.0], [0.04, 0.1, 0.0]],
    ];
    let cfg = TemporalMotionConfig::default();
    let ok = audit_temporal_motion(&smooth_frames, Some(&smooth_pos), &cfg);
    assert!(ok.passed, "smooth linear motion must pass: {:?}", ok.failures);
    assert!(ok.static_luma_drift < 1e-4);
    assert!(ok.max_centroid_accel_px < 0.1);
    assert!(ok.max_vertex_jerk_m < 1e-4);
    assert_eq!(ok.teleport_count, 0);

    // Teleport jump in frame 2 (+22 px silhouette snap AND +0.25 m 3D vertex snap)
    let jump_frames = vec![
        make_2d_frame(w, h, 0.0, (10, 20, 22, 32), 180, [1, 0, 0, 0]),
        make_2d_frame(w, h, 0.1, (14, 20, 26, 32), 180, [1, 0, 0, 0]),
        make_2d_frame(w, h, 0.2, (40, 20, 52, 32), 180, [1, 0, 0, 0]),
    ];
    let jump_pos = vec![
        vec![[0.0, 0.0, 0.0], [0.1, 0.0, 0.0], [0.0, 0.1, 0.0]],
        vec![[0.02, 0.0, 0.0], [0.12, 0.0, 0.0], [0.02, 0.1, 0.0]],
        vec![[0.30, 0.0, 0.0], [0.40, 0.0, 0.0], [0.30, 0.1, 0.0]],
    ];
    let bad = audit_temporal_motion(&jump_frames, Some(&jump_pos), &cfg);
    assert!(!bad.passed, "teleporting silhouette + 3D vertices must fail");
    assert!(bad.max_centroid_accel_px > 20.0, "accel={}", bad.max_centroid_accel_px);
    assert!(bad.max_vertex_jerk_m > 0.20, "jerk={}", bad.max_vertex_jerk_m);
    assert_eq!(bad.teleport_count, 1);
    assert_eq!(bad.to_json().get("teleport_count").and_then(Json::as_u64), Some(1));
}

#[test]
fn lod_sweep_rejects_single_lod_and_validates_multi_lod_transitions() {
    let (w, h) = (48u32, 48u32);
    let cfg = TemporalLodConfig::default();

    // Helper generating foreground-only silhouette frames (draw_id = 0 outside rect)
    let mk_lod = |rect: (u32, u32, u32, u32), luma: u8, hist: [u32; 4]| {
        let mut f = make_2d_frame(w, h, 0.0, rect, luma, hist);
        for i in 0..(w * h) as usize {
            if f.draw_ids[i] != 2 { f.draw_ids[i] = 0; f.depth[i] = 0.0; }
        }
        f
    };

    // Case 1: 1-LOD recipe (all frames hit LOD 0 only) -> MUST warn AND fail!
    let single = vec![
        mk_lod((8, 8, 40, 40), 170, [4, 0, 0, 0]),
        mk_lod((8, 8, 40, 40), 170, [4, 0, 0, 0]),
    ];
    let r_single = audit_temporal_lod_sweep(&single, &cfg);
    assert_eq!(r_single.unique_lods_rendered, 1);
    assert!(!r_single.warnings.is_empty());
    assert!(!r_single.passed, "1-LOD sweep must not pass multi-LOD gate");

    // Case 2: Smooth 3-LOD sweep (LOD 0 -> LOD 1 -> LOD 2 with minimal silhouette & luma change) -> PASS!
    let smooth = vec![
        mk_lod((8, 8, 40, 40), 170, [4, 0, 0, 0]),
        mk_lod((8, 8, 39, 40), 172, [0, 4, 0, 0]),
        mk_lod((9, 8, 39, 40), 174, [0, 0, 4, 0]),
    ];
    let r_ok = audit_temporal_lod_sweep(&smooth, &cfg);
    assert!(r_ok.passed, "smooth multi-LOD sweep must pass: {:?}", r_ok.failures);
    assert_eq!(r_ok.unique_lods_rendered, 3);
    assert!(r_ok.warnings.is_empty());
    assert!(r_ok.max_silhouette_iou_drop < 0.08);
    assert!(r_ok.max_luma_pop < 0.03);

    // Case 3: Coarse LOD 1 shrinks silhouette heavily and pops brightness -> FAIL!
    let pop = vec![
        mk_lod((8, 8, 40, 40), 170, [4, 0, 0, 0]),
        mk_lod((14, 14, 34, 34), 245, [0, 4, 0, 0]),
    ];
    let r_pop = audit_temporal_lod_sweep(&pop, &cfg);
    assert_eq!(r_pop.unique_lods_rendered, 2);
    assert!(!r_pop.passed, "severe LOD silhouette/luma pop must fail");
    assert!(r_pop.max_silhouette_iou_drop > 0.50);
    assert!(r_pop.max_luma_pop > 0.25);
    assert_eq!(r_pop.to_json().get("unique_lods_rendered").and_then(Json::as_u64), Some(2));
}

#[test]
fn blank_frames_mismatched_vertex_counts_stride_teleports_and_nan_thresholds_fail_closed() {
    let (w, h) = (32u32, 32u32);
    let make_blank = |time_s: f64, hist: [u32; 4]| {
        let mut f = make_2d_frame(w, h, time_s, (0, 0, 0, 0), 0, hist);
        f.draw_ids.fill(0);
        f.depth.fill(0.0);
        f
    };

    // 1. Orbit with zero foreground / zero matched samples -> FAIL!
    let orb = audit_temporal_orbit(&[make_blank(0.0, [1, 0, 0, 0]), make_blank(0.5, [1, 0, 0, 0])], &TemporalOrbitConfig::default());
    assert!(!orb.passed && orb.matched_samples == 0);
    assert!(orb.failures.iter().any(|f| f.contains("no_matched_reprojected_samples")), "{:?}", orb.failures);

    // 2. Motion with zero foreground pixels -> FAIL!
    let mot_blank = audit_temporal_motion(&[make_blank(0.0, [1, 0, 0, 0]), make_blank(0.1, [1, 0, 0, 0])], None, &TemporalMotionConfig::default());
    assert!(!mot_blank.passed);
    assert!(mot_blank.failures.iter().any(|f| f.contains("no_foreground_pixels")), "{:?}", mot_blank.failures);

    // 3. LOD sweep with blank frames (even with 2 unique LODs in histogram!) -> FAIL!
    let lod_blank = audit_temporal_lod_sweep(&[make_blank(0.0, [1, 0, 0, 0]), make_blank(0.1, [0, 1, 0, 0])], &TemporalLodConfig::default());
    assert!(!lod_blank.passed);
    assert!(lod_blank.failures.iter().any(|f| f.contains("no_foreground_pixels")), "{:?}", lod_blank.failures);

    // 4. Motion with mismatched posed vertex counts -> FAIL!
    let ok_frames = vec![
        make_2d_frame(w, h, 0.0, (8, 8, 20, 20), 180, [1, 0, 0, 0]),
        make_2d_frame(w, h, 0.1, (8, 8, 20, 20), 180, [1, 0, 0, 0]),
        make_2d_frame(w, h, 0.2, (8, 8, 20, 20), 180, [1, 0, 0, 0]),
    ];
    let bad_counts = vec![vec![[0.0; 3]; 3], vec![[0.0; 3]; 4], vec![[0.0; 3]; 3]];
    let mot_mm = audit_temporal_motion(&ok_frames, Some(&bad_counts), &TemporalMotionConfig::default());
    assert!(!mot_mm.passed);
    assert!(mot_mm.failures.iter().any(|f| f.contains("mismatched_posed_vertex_counts")), "{:?}", mot_mm.failures);

    // 5. Single-vertex teleport at vertex index 2501 on a 3000-vertex mesh (never skipped by stride!)
    let (mut p0, mut p1, mut p2) = (vec![[0.0f32; 3]; 3000], vec![[0.0f32; 3]; 3000], vec![[0.0f32; 3]; 3000]);
    p0[2501] = [0.0, 0.0, 0.0]; p1[2501] = [0.0, 0.0, 0.0]; p2[2501] = [0.5, 0.0, 0.0];
    let mot_tp = audit_temporal_motion(&ok_frames, Some(&[p0, p1, p2]), &TemporalMotionConfig::default());
    assert!(!mot_tp.passed && mot_tp.teleport_count == 1, "expected teleport at index 2501 caught: {:?}", mot_tp);

    // 6. Non-finite threshold fails closed
    let nan_cfg = TemporalMotionConfig { max_static_luma_drift: f32::NAN, ..Default::default() };
    assert!(!audit_temporal_motion(&ok_frames, None, &nan_cfg).passed);
}
