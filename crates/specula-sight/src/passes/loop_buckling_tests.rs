use core::f32::consts::PI;

use super::loop_buckling::*;
use specula_core::dmath;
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

struct RingMesh {
    pos: Vec<[f32; 3]>,
    idx: Vec<u32>,
    norms: Vec<[f32; 3]>,
    outer_loop: Vec<u32>,
}

fn build_ring_mesh(n: usize, r: f32, wave_amp: f32, wave_k: f32) -> RingMesh {
    let mut pos = Vec::with_capacity(n * 2);
    let mut norms = Vec::with_capacity(n * 2);
    let mut idx = Vec::with_capacity(n * 6);
    let mut outer_loop = Vec::with_capacity(n);
    for i in 0..n {
        let th = (i as f32 / n as f32) * 2.0 * PI;
        let (s, c) = dmath::sin_cos(th);
        let z = wave_amp * dmath::sin(wave_k * th);
        pos.push([r * c, r * s, z]);
        norms.push([0.0, 0.0, 1.0]);
        pos.push([(r * 1.25) * c, (r * 1.25) * s, 0.0]);
        norms.push([0.0, 0.0, 1.0]);
        outer_loop.push((i * 2) as u32);
    }
    for i in 0..n {
        let a = (i * 2) as u32;
        let b = (((i + 1) % n) * 2) as u32;
        idx.extend_from_slice(&[a, b, b + 1, a, b + 1, a + 1]);
    }
    RingMesh { pos, idx, norms, outer_loop }
}

#[test]
fn mesh_loop_buckling_passes_smooth_ring_and_catches_corrugated_pleats() {
    let cfg = MeshLoopBucklingConfig::default();

    // Smooth circular ring on a curved sphere cap (constant non-zero normal curvature, zero pleats)
    let sm = build_ring_mesh(48, 0.025, 0.0, 0.0);
    let rep_smooth = audit_mesh_loop_buckling(&sm.pos, &sm.idx, Some(&sm.norms), Some(&[sm.outer_loop]), None, &cfg);
    assert!(rep_smooth.passed, "smooth ring must pass: {:?}", rep_smooth.failures);
    assert_eq!(rep_smooth.sign_flip_count, 0);
    assert!(rep_smooth.pleat_amp_mm < 0.05);
    assert!(rep_smooth.hf_energy_ratio < 0.05);

    // Corrugated 6-fold pleated ring (1.5 mm out-of-plane amplitude) via extracted boundary chains!
    let pl = build_ring_mesh(48, 0.025, 0.0015, 6.0);
    let rep_pleat = audit_mesh_loop_buckling(&pl.pos, &pl.idx, Some(&pl.norms), None, None, &cfg);
    assert!(!rep_pleat.passed, "corrugated 6-fold ring must FAIL");
    assert!(rep_pleat.sign_flip_count >= 10, "flips={}", rep_pleat.sign_flip_count);
    assert!(rep_pleat.pleat_amp_mm > 1.0, "pleat_amp_mm={}", rep_pleat.pleat_amp_mm);
    assert!(rep_pleat.hf_energy_ratio > 0.70, "hf={}", rep_pleat.hf_energy_ratio);
    assert!(!rep_pleat.hotspots.is_empty());
    assert_eq!(rep_pleat.hotspots[0].defect_class, "mesh_loop_buckling");
    assert_eq!(rep_pleat.to_json().get("passed").and_then(|v| v.as_bool()), Some(false));
}

fn render_annular_field(
    w: u32,
    h: u32,
    pleat_amp: f32,
    pleat_k: f32,
    mask_bottom_sector: bool,
) -> (Vec<u8>, Vec<f32>, Vec<u32>) {
    let n = (w * h) as usize;
    let mut normals = vec![0u8; n * 4];
    let mut depth = vec![0.5f32; n];
    let mut draw_ids = vec![1u32; n];
    let (cx, cy) = (w as f32 * 0.5, h as f32 * 0.5);

    for py in 0..h {
        for px in 0..w {
            let i = (py * w + px) as usize;
            let (dx, dy) = (px as f32 + 0.5 - cx, py as f32 + 0.5 - cy);
            let e = ((dx / 16.0) * (dx / 16.0) + (dy / 10.0) * (dy / 10.0)).sqrt();
            if e <= 1.0 {
                draw_ids[i] = 3; // cavity
                depth[i] = 0.4;
                normals[i * 4..i * 4 + 4].copy_from_slice(&encode_n([0.0, 0.0, 1.0]));
                continue;
            }
            let ang = dmath::atan2(dy, dx);
            if mask_bottom_sector && ang > 0.25 * PI && ang < 0.85 * PI {
                draw_ids[i] = 9; // occluding overlay (e.g., hair/beard wisps)
                // Put wildly discontinuous normals under mask to verify mask+erosion hides them!
                let wild = if (px + py) % 2 == 0 { [0.9, 0.0, 0.4] } else { [-0.9, 0.0, 0.4] };
                normals[i * 4..i * 4 + 4].copy_from_slice(&encode_n(wild));
                continue;
            }
            // Radial lip dome + optional tangential pleat wave
            let (sa, ca) = dmath::sin_cos(ang);
            let tan_val = pleat_amp * dmath::cos(pleat_k * ang);
            // Map radial + tangential into world normal (screen +Y is world -Y)
            let nx = 0.25 * ca + tan_val * (-sa);
            let ny = -(0.25 * sa + tan_val * ca);
            normals[i * 4..i * 4 + 4].copy_from_slice(&encode_n([nx, ny, 0.85]));
        }
    }
    (normals, depth, draw_ids)
}

#[test]
fn annular_normal_buckling_handles_smooth_pleated_and_masked_gap_safely() {
    let (w, h) = (96u32, 96u32);
    let base_cfg = AnnularBucklingConfig {
        cavity_draw_ids: vec![3],
        mask_draw_ids: vec![9],
        mask_erode_px: 4,
        ring_inner_px: 3.0,
        ring_outer_px: 12.0,
        angular_bins: 72,
        ..AnnularBucklingConfig::default()
    };

    // 1. Smooth radial dome around elliptical cavity -> PASS with valid DFT
    let (n_s, z_s, d_s) = render_annular_field(w, h, 0.0, 0.0, false);
    let rep_s = audit_annular_normal_buckling(w, h, &n_s, &z_s, &d_s, &base_cfg);
    assert!(rep_s.passed, "smooth annular dome must pass: {:?}", rep_s.failures);
    assert!(rep_s.dft_valid && rep_s.valid_fraction >= 0.98);
    assert!(rep_s.hf_harmonic_ratio < 0.05);

    // 2. Corrugated 7-fold pleated ring -> FAIL on sign flips, pleat jump, and DFT
    let (n_p, z_p, d_p) = render_annular_field(w, h, 0.65, 7.0, false);
    let rep_p = audit_annular_normal_buckling(w, h, &n_p, &z_p, &d_p, &base_cfg);
    assert!(!rep_p.passed, "pleated annular ring must FAIL");
    assert!(rep_p.angular_sign_flips >= 12, "flips={}", rep_p.angular_sign_flips);
    assert!(rep_p.max_pleat_jump > 0.25, "jump={}", rep_p.max_pleat_jump);
    assert!(rep_p.dft_valid && rep_p.hf_harmonic_ratio > 0.70, "hf={}", rep_p.hf_harmonic_ratio);

    // 3. Large masked sector (valid_fraction < 0.85) on SMOOTH dome -> DFT cleanly disabled, ZERO false failure!
    let (n_m, z_m, d_m) = render_annular_field(w, h, 0.0, 0.0, true);
    let rep_m = audit_annular_normal_buckling(w, h, &n_m, &z_m, &d_m, &base_cfg);
    assert!(rep_m.valid_fraction < 0.85, "vf={}", rep_m.valid_fraction);
    assert!(!rep_m.dft_valid, "DFT must be disabled when valid_fraction < 0.85");
    assert_eq!(rep_m.hf_harmonic_ratio, 0.0);
    assert!(rep_m.contiguous_arc_count >= 1);
    assert!(rep_m.passed, "masked smooth dome must PASS without gap-step false harmonics: {:?}", rep_m.failures);

    // 4. Same masked sector on PLEATED ring -> still caught on the unmasked contiguous arc!
    let (n_mp, z_mp, d_mp) = render_annular_field(w, h, 0.65, 7.0, true);
    let rep_mp = audit_annular_normal_buckling(w, h, &n_mp, &z_mp, &d_mp, &base_cfg);
    assert!(!rep_mp.dft_valid);
    assert!(!rep_mp.passed, "pleated ring with masked gap must still FAIL on unmasked arc");
    assert!(rep_mp.angular_sign_flips >= 8);
}

#[test]
fn silhouette_angularity_passes_smooth_circle_and_catches_octagon_and_rect() {
    let (w, h) = (128u32, 128u32);
    let n = (w * h) as usize;
    let cfg = SilhouetteAngularityConfig {
        target_draw_ids: vec![2],
        roi: [4, 4, 120, 120],
        border_margin_px: 4,
        chord_px: 6.0,
        max_corner_limit_deg: 32.0,
        sharp_vertex_limit: 0,
    };

    // 1. Smooth rasterized circle (radius = 36 px) -> ZERO pixel-staircase false positives!
    let (mut did_c, mut dep_c) = (vec![0u32; n], vec![0.0f32; n]);
    for py in 0..h {
        for px in 0..w {
            let (dx, dy) = (px as f32 - 64.0, py as f32 - 64.0);
            if dx * dx + dy * dy <= 36.0 * 36.0 {
                let i = (py * w + px) as usize;
                did_c[i] = 2; dep_c[i] = 0.5;
            }
        }
    }
    let rep_c = audit_silhouette_angularity(w, h, &did_c, &dep_c, &cfg);
    assert!(rep_c.passed, "smooth circle must pass without staircase noise: max={:.2}, {:?}", rep_c.max_corner_deg, rep_c.failures);
    assert_eq!(rep_c.sharp_vertex_count, 0);
    assert!(rep_c.max_corner_deg < 24.0, "max_corner_deg={}", rep_c.max_corner_deg);

    // 2. Regular octagon (interior corners = 45 deg > 32 deg) -> FAIL
    let (mut did_o, mut dep_o) = (vec![0u32; n], vec![0.0f32; n]);
    let apothem = 34.0f32;
    for py in 0..h {
        for px in 0..w {
            let (dx, dy) = ((px as f32 - 64.0).abs(), (py as f32 - 64.0).abs());
            if dx <= apothem && dy <= apothem && (dx + dy) * 0.707_106_77 <= apothem {
                let i = (py * w + px) as usize;
                did_o[i] = 2; dep_o[i] = 0.5;
            }
        }
    }
    let rep_o = audit_silhouette_angularity(w, h, &did_o, &dep_o, &cfg);
    assert!(!rep_o.passed, "blocky octagon must FAIL");
    assert!((38.0..=54.0).contains(&rep_o.max_corner_deg), "expected ~45 deg octagon corner, got {}", rep_o.max_corner_deg);
    assert_eq!(rep_o.sharp_vertex_count, 8, "octagon should have 8 corners, got {}", rep_o.sharp_vertex_count);

    // 3. Rectangle (90 deg corners) -> FAIL with max_corner ~ 90 deg and 4 corners
    let (mut did_r, mut dep_r) = (vec![0u32; n], vec![0.0f32; n]);
    for py in 34..94 {
        for px in 28..100 {
            let i = (py * w + px) as usize;
            did_r[i] = 2; dep_r[i] = 0.5;
        }
    }
    let rep_r = audit_silhouette_angularity(w, h, &did_r, &dep_r, &cfg);
    assert!(!rep_r.passed, "rectangle must FAIL");
    assert!(rep_r.max_corner_deg > 80.0, "expected ~90 deg corner, got {}", rep_r.max_corner_deg);
    assert_eq!(rep_r.sharp_vertex_count, 4);
}

#[test]
fn silhouette_angularity_excludes_roi_borders_and_tjunctions_and_checks_projected_loops() {
    let (w, h) = (128u32, 128u32);
    let n = (w * h) as usize;
    let (mut did, mut dep) = (vec![0u32; n], vec![0.0f32; n]);
    // Smooth circle centered near left ROI border (creates clipped corners on ROI border)
    // AND intersected on right by a third draw_id = 5 (creates T-junction corners!)
    for py in 0..h {
        for px in 0..w {
            let i = (py * w + px) as usize;
            let (dx, dy) = (px as f32 - 42.0, py as f32 - 64.0);
            if dx * dx + dy * dy <= 38.0 * 38.0 { did[i] = 2; dep[i] = 0.5; }
            if px >= 64 && (52..=76).contains(&py) { did[i] = 5; dep[i] = 0.6; }
        }
    }
    let cfg = SilhouetteAngularityConfig {
        target_draw_ids: vec![2],
        roi: [20, 12, 96, 104], // clips circle on left at x = 20!
        border_margin_px: 5,
        chord_px: 6.0,
        max_corner_limit_deg: 32.0,
        sharp_vertex_limit: 0,
    };
    let rep = audit_silhouette_angularity(w, h, &did, &dep, &cfg);
    assert!(rep.arc_count >= 1 && rep.evaluated_vertices > 20);
    assert!(rep.passed, "ROI-clipped & T-junction circle must pass cleanly: max={:.2}, {:?}", rep.max_corner_deg, rep.failures);

    // Direct 2D projected loop check
    let smooth_2d: Vec<[f32; 2]> = (0..48).map(|i| {
        let (s, c) = dmath::sin_cos((i as f32 / 48.0) * 2.0 * PI);
        [50.0 + 30.0 * c, 50.0 + 30.0 * s]
    }).collect();
    let p_ok = audit_projected_loop_angularity(&smooth_2d, true, 32.0);
    assert!(p_ok.passed && p_ok.max_corner_deg < 10.0);

    let box_2d = [[0.0, 0.0], [20.0, 0.0], [20.0, 20.0], [0.0, 20.0]];
    let p_bad = audit_projected_loop_angularity(&box_2d, true, 32.0);
    assert!(!p_bad.passed && (p_bad.max_corner_deg - 90.0).abs() < 0.5 && p_bad.sharp_vertex_count == 4);
}

#[test]
fn mesh_loop_buckling_handles_oob_indices_nan_vertices_and_nan_thresholds_without_panic() {
    let mut ring = build_ring_mesh(16, 0.03, 0.0, 0.0);
    // Inject NaN vertex position and OOB triangle indices
    ring.pos[2] = [f32::NAN, 0.0, 0.0];
    ring.pos[5] = [0.0, f32::INFINITY, 0.0];
    ring.idx.extend_from_slice(&[0, 9999, 10000, 2, 3, 4]);

    let rep = audit_mesh_loop_buckling(&ring.pos, &ring.idx, None, None, None, &MeshLoopBucklingConfig::default());
    let json_s = rep.to_json().to_string();
    assert!(!json_s.contains("NaN") && !json_s.contains("inf"), "must emit finite JSON: {json_s}");

    let exp_rep = audit_mesh_loop_buckling(
        &ring.pos, &ring.idx, None, Some(&[vec![0, 2, 4, 6, 8, 9999]]), None,
        &MeshLoopBucklingConfig { max_pleat_amp_mm: f32::NAN, ..Default::default() },
    );
    assert!(!exp_rep.passed, "NaN threshold must fail closed");
}

#[test]
fn annular_normal_buckling_projects_world_normals_with_rear_and_side_camera_basis() {
    let (w, h) = (96u32, 96u32);
    let render_sphere = |right: [f32; 3], up: [f32; 3], pleat_amp: f32| {
        let forward = math3::normalize(math3::cross(up, right)); // camera looks along forward, outward normal faces -forward
        let n_px = (w * h) as usize;
        let (mut normals, mut depth, mut draw_ids) = (vec![0u8; n_px * 4], vec![0.5f32; n_px], vec![1u32; n_px]);
        let (cx, cy) = (w as f32 * 0.5, h as f32 * 0.5);
        for py in 0..h {
            for px in 0..w {
                let i = (py * w + px) as usize;
                let (dx, dy) = (px as f32 + 0.5 - cx, py as f32 + 0.5 - cy);
                let r = (dx * dx + dy * dy).sqrt();
                if r <= 12.0 { draw_ids[i] = 3; depth[i] = 0.4; }
                let ang = dmath::atan2(dy, dx);
                let (sa, ca) = dmath::sin_cos(ang);
                let r_world = math3::sub(math3::scale(right, ca), math3::scale(up, sa));
                let t_world = math3::add(math3::scale(right, -sa), math3::scale(up, -ca));
                let sin_phi = (r / 42.0).clamp(0.0, 0.92);
                let cos_phi = (1.0 - sin_phi * sin_phi).max(0.01).sqrt();
                let mut n = math3::add(math3::scale(r_world, sin_phi), math3::scale(forward, -cos_phi));
                if pleat_amp > 0.0 { n = math3::add(n, math3::scale(t_world, pleat_amp * dmath::cos(7.0 * ang))); }
                normals[i * 4..i * 4 + 4].copy_from_slice(&encode_n(n));
            }
        }
        (normals, depth, draw_ids)
    };

    // Rear (+Z) view: right = [-1, 0, 0], up = [0, 1, 0]
    let (nr, zr, dr) = render_sphere([-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], 0.0);
    let rep_rear = audit_annular_normal_buckling(w, h, &nr, &zr, &dr, &AnnularBucklingConfig {
        cavity_draw_ids: vec![3], ring_inner_px: 3.0, ring_outer_px: 12.0,
        camera_right: [-1.0, 0.0, 0.0], camera_up: [0.0, 1.0, 0.0], ..Default::default()
    });
    assert!(rep_rear.passed && rep_rear.angular_sign_flips == 0, "rear smooth sphere must pass with 0 flips: flips={} {:?}", rep_rear.angular_sign_flips, rep_rear.failures);

    // Side (+X) view: right = [0, 0, -1], up = [0, 1, 0]
    let (ns, zs, ds) = render_sphere([0.0, 0.0, -1.0], [0.0, 1.0, 0.0], 0.0);
    let rep_side = audit_annular_normal_buckling(w, h, &ns, &zs, &ds, &AnnularBucklingConfig {
        cavity_draw_ids: vec![3], ring_inner_px: 3.0, ring_outer_px: 12.0,
        camera_right: [0.0, 0.0, -1.0], camera_up: [0.0, 1.0, 0.0], ..Default::default()
    });
    assert!(rep_side.passed && rep_side.angular_sign_flips == 0, "side smooth sphere must pass with 0 flips: flips={} {:?}", rep_side.angular_sign_flips, rep_side.failures);

    // Pleated sphere viewed from side (+X) must still FAIL!
    let (np, zp, dp) = render_sphere([0.0, 0.0, -1.0], [0.0, 1.0, 0.0], 0.6);
    let rep_side_bad = audit_annular_normal_buckling(w, h, &np, &zp, &dp, &AnnularBucklingConfig {
        cavity_draw_ids: vec![3], ring_inner_px: 3.0, ring_outer_px: 12.0,
        camera_right: [0.0, 0.0, -1.0], camera_up: [0.0, 1.0, 0.0], ..Default::default()
    });
    assert!(!rep_side_bad.passed && rep_side_bad.angular_sign_flips >= 10, "pleated side sphere must FAIL");
}
