use super::*;
use specula_asset_ir::{GeometryIR, MaterialSlotIR, SubmeshIR};
use specula_core::math::{Mat4, Vec3, Vec4};

fn make_ortho_revz(width: u32, height: u32, half_m: f32) -> (Mat4, [[f32; 4]; 4]) {
    let view = Mat4::look_at_rh(Vec3::new(0.0, 0.0, 1.0), Vec3::ZERO, Vec3::Y);
    let proj = Mat4::perspective_vk_reverse_z(35.0f32.to_radians(), width as f32 / height as f32, 0.05);
    let _ = half_m;
    let vp = proj * view;
    let inv = vp.inverse().expect("invertible vp");
    (vp, inv.cols)
}

fn encode_normal(n: [f32; 3]) -> [u8; 4] {
    let u = math3::normalize(n);
    [
        dmath::round((u[0] * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0) as u8,
        dmath::round((u[1] * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0) as u8,
        dmath::round((u[2] * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0) as u8,
        255,
    ]
}

fn project_depth(vp: &Mat4, p: [f32; 3]) -> f32 {
    let h = vp.mul_vec4(Vec4::new(p[0], p[1], p[2], 1.0));
    h.z / h.w
}

/// Renders a synthetic analytic surface `z(x, y)` with exact normals into reversed-Z buffers.
fn render_analytic_heightfield(
    w: u32,
    h: u32,
    span_m: f32,
    z_and_normal: impl Fn(f32, f32) -> Option<(f32, [f32; 3], u32)>,
) -> (Vec<u8>, Vec<f32>, Vec<u32>, [[f32; 4]; 4]) {
    let (vp, inv) = make_ortho_revz(w, h, span_m);
    let n_px = (w as usize) * (h as usize);
    let mut normals = vec![0u8; n_px * 4];
    let mut depth = vec![0.0f32; n_px];
    let mut dids = vec![0u32; n_px];

    for py in 0..h {
        for px in 0..w {
            let p_near = unproject_reversed_z(px, py, w, h, 1.0, &inv).unwrap();
            let p_mid = unproject_reversed_z(px, py, w, h, 0.5, &inv).unwrap();
            let dir = math3::sub(p_mid, p_near);
            let t = -p_near[2] / dir[2];
            let x = p_near[0] + dir[0] * t;
            let y = p_near[1] + dir[1] * t;
            if let Some((z, n, did)) = z_and_normal(x, y) {
                let idx = py as usize * w as usize + px as usize;
                let d = project_depth(&vp, [x, y, z]);
                depth[idx] = d;
                dids[idx] = did;
                normals[idx * 4..idx * 4 + 4].copy_from_slice(&encode_normal(n));
            }
        }
    }
    (normals, depth, dids, inv)
}

#[test]
fn smooth_sphere_passes_surface_continuity() {
    let (w, h) = (128, 128);
    let r = 0.22f32;
    let (normals, depth, dids, inv) = render_analytic_heightfield(w, h, 0.3, |x, y| {
        let r2 = x * x + y * y;
        if r2 >= (r * 0.96) * (r * 0.96) {
            return None;
        }
        let z = (r * r - r2).sqrt();
        Some((z, [x / r, y / r, z / r], 1))
    });
    let cfg = SurfaceContinuityConfig::default();
    let rep = audit_surface_continuity(w, h, &normals, &depth, Some(&dids), &inv, &cfg);
    assert!(rep.evaluated_px > 2000, "evaluated_px={}", rep.evaluated_px);
    assert!(rep.passed, "smooth sphere must pass: {:?}", rep.failures);
    assert!(rep.max_ridge_jump < 2.5, "max_ridge_jump={}", rep.max_ridge_jump);
    assert_eq!(rep.ascii_heatmap.lines().count(), ASCII_H);
}

#[test]
fn horizontal_1_5mm_shelf_ridge_fails_at_zero_degrees() {
    let (w, h) = (128, 128);
    let r = 0.24f32;
    let (normals, depth, dids, inv) = render_analytic_heightfield(w, h, 0.3, |x, y| {
        if x.abs() > 0.20 || y.abs() > 0.20 {
            return None;
        }
        // Smooth vertical cylinder along Y + sharp 1.5 mm horizontal shelf centered at y = 0.
        let z_cyl = (r * r - x * x).max(1e-4).sqrt();
        let sigma = 0.0045f32;
        let amp = 0.0015f32;
        let u = y / sigma;
        let g = dmath::exp(-0.5 * u * u);
        let z = z_cyl + amp * g;
        let dz_dx = -x / z_cyl;
        let dz_dy = amp * (-u / sigma) * g;
        Some((z, math3::normalize([-dz_dx, -dz_dy, 1.0]), 1))
    });
    let cfg = SurfaceContinuityConfig {
        forbidden_angle_band_deg: Some((0.0, 18.0)),
        ..SurfaceContinuityConfig::default()
    };
    let rep = audit_surface_continuity(w, h, &normals, &depth, Some(&dids), &inv, &cfg);
    assert!(!rep.passed, "1.5mm horizontal shelf must FAIL: max={}", rep.max_ridge_jump);
    assert!(rep.max_ridge_jump > cfg.max_ridge_jump_limit, "max={}", rep.max_ridge_jump);
    let angle_err = circ_dist_180(rep.dominant_ridge_angle_deg, 0.0);
    assert!(angle_err < 12.0, "expected ~0 deg horizontal ridge, got {}", rep.dominant_ridge_angle_deg);
    assert!(rep.forbidden_band_energy_ratio > 0.55, "forb={}", rep.forbidden_band_energy_ratio);
    assert!(!rep.hotspots.is_empty());
}

#[test]
fn smooth_70_deg_grazing_slope_has_zero_false_positive_silhouettes() {
    let (w, h) = (96, 96);
    let slope = dmath::tan(70.0f32.to_radians());
    let n = math3::normalize([-slope, 0.0, 1.0]);
    let (normals, depth, dids, inv) = render_analytic_heightfield(w, h, 0.25, |x, y| {
        if x.abs() > 0.14 || y.abs() > 0.14 {
            return None;
        }
        Some((x * slope * 0.4, n, 1))
    });
    let cfg = SurfaceContinuityConfig::default();
    let rep = audit_surface_continuity(w, h, &normals, &depth, Some(&dids), &inv, &cfg);
    assert!(rep.evaluated_px > 1200, "70-deg grazing slope must remain evaluated, got {}", rep.evaluated_px);
    assert!(rep.passed, "70-deg grazing slope must pass: {:?}", rep.failures);
    assert!(rep.max_ridge_jump < 1.5, "max={}", rep.max_ridge_jump);
}

#[test]
fn nose_over_cheek_depth_step_is_masked_cleanly() {
    let (w, h) = (96, 96);
    let (normals, depth, dids, inv) = render_analytic_heightfield(w, h, 0.25, |x, y| {
        if x.abs() > 0.16 || y.abs() > 0.16 {
            return None;
        }
        // Same draw_id = 1, sharp 25 mm depth step simulating nose-over-cheek silhouette.
        if x < 0.0 {
            Some((0.025, [0.15, 0.0, 0.988], 1))
        } else {
            Some((0.0, [0.0, 0.0, 1.0], 1))
        }
    });
    let cfg = SurfaceContinuityConfig::default();
    let rep = audit_surface_continuity(w, h, &normals, &depth, Some(&dids), &inv, &cfg);
    assert!(rep.evaluated_px > 1000);
    assert!(rep.passed, "3D silhouette step must be masked cleanly: {:?}", rep.failures);
    assert!(rep.max_ridge_jump < 1.5, "max={}", rep.max_ridge_jump);
}

#[test]
fn intentional_45_deg_hard_surface_crease_is_masked_cleanly() {
    let (w, h) = (96, 96);
    let s45 = dmath::sin(45.0f32.to_radians());
    let c45 = dmath::cos(45.0f32.to_radians());
    let (normals, depth, dids, inv) = render_analytic_heightfield(w, h, 0.25, |x, y| {
        if x.abs() > 0.16 || y.abs() > 0.16 {
            return None;
        }
        // Continuous heightfold (zero depth jump) with 45-degree normal bend at y = 0.
        if y >= 0.0 {
            Some((-y * (s45 / c45), [0.0, s45, c45], 1))
        } else {
            Some((0.0, [0.0, 0.0, 1.0], 1))
        }
    });
    let cfg = SurfaceContinuityConfig {
        dihedral_crease_deg: 35.0,
        ..SurfaceContinuityConfig::default()
    };
    let rep = audit_surface_continuity(w, h, &normals, &depth, Some(&dids), &inv, &cfg);
    assert!(rep.evaluated_px > 1000);
    assert!(rep.passed, "45-deg hard-surface crease must be masked cleanly: {:?}", rep.failures);
    assert!(rep.max_ridge_jump < 1.5, "max={}", rep.max_ridge_jump);
}

#[test]
fn cpu_run_pass_handles_unrigged_box_deterministically() {
    let mut g = GeometryIR::default();
    let pts = [
        [-0.3, -0.3, 0.3], [0.3, -0.3, 0.3], [0.3, 0.3, 0.3], [-0.3, 0.3, 0.3],
        [-0.3, -0.3, -0.3], [0.3, -0.3, -0.3], [0.3, 0.3, -0.3], [-0.3, 0.3, -0.3],
    ];
    g.positions.extend_from_slice(&pts);
    g.indices.extend_from_slice(&[
        0, 1, 2, 0, 2, 3, 5, 4, 7, 5, 7, 6,
        4, 0, 3, 4, 3, 7, 1, 5, 6, 1, 6, 2,
        3, 2, 6, 3, 6, 7, 4, 5, 1, 4, 1, 0,
    ]);
    g.submeshes.push(SubmeshIR {
        name: "box".into(),
        material_index: 0,
        first_index: 0,
        index_count: g.indices.len() as u32,
        zone_bit: None,
    });
    let mut asset = AssetIR::new("unrigged_box");
    asset.geometry = g;
    asset.materials.push(MaterialSlotIR { name: "matte".into(), ..MaterialSlotIR::default() });

    let out1 = run(&asset, 128);
    let out2 = run(&asset, 128);
    assert_eq!(out1.pass, "surface_continuity");
    assert_eq!(out1.png_bytes, out2.png_bytes);
    assert_eq!(out1.metrics, out2.metrics);
    let dec = specula_core::png::decode(&out1.png_bytes).expect("valid png");
    assert_eq!((dec.width, dec.height), (out1.width, out1.height));
}
