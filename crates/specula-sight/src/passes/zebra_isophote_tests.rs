use super::*;
use specula_core::math::{Mat4, Vec3, Vec4};

fn make_persp_vp(w: u32, h: u32, eye: [f32; 3], target: [f32; 3], fov_deg: f32) -> (Mat4, [[f32; 4]; 4], Projection) {
    let view = Mat4::look_at_rh(Vec3::new(eye[0], eye[1], eye[2]), Vec3::new(target[0], target[1], target[2]), Vec3::Y);
    let proj = Mat4::perspective_vk_reverse_z(fov_deg.to_radians(), w as f32 / h as f32, 0.05);
    let vp = proj * view;
    (vp, vp.inverse().expect("inv").cols, Projection::Perspective { fov_y_deg: fov_deg, near: 0.05, far: 100.0 })
}

fn make_ortho_vp(w: u32, h: u32, eye: [f32; 3], target: [f32; 3], half_h: f32) -> (Mat4, [[f32; 4]; 4], Projection) {
    let hw = half_h * (w as f32 / h as f32);
    let view = Mat4::look_at_rh(Vec3::new(eye[0], eye[1], eye[2]), Vec3::new(target[0], target[1], target[2]), Vec3::Y);
    let proj = Mat4::orthographic_vk_reverse_z(-hw, hw, -half_h, half_h, 0.05, 100.0);
    let vp = proj * view;
    (vp, vp.inverse().expect("inv").cols, Projection::Ortho { half_height: half_h, near: 0.05, far: 100.0 })
}

fn encode_normal(n: [f32; 3]) -> [u8; 4] {
    let u = math3::normalize(n);
    [dmath::round((u[0] * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0) as u8, dmath::round((u[1] * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0) as u8, dmath::round((u[2] * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0) as u8, 255]
}
fn project_depth(vp: &Mat4, p: [f32; 3]) -> f32 { let h = vp.mul_vec4(Vec4::new(p[0], p[1], p[2], 1.0)); h.z / h.w }
fn render_sphere_raycast(w: u32, h: u32, vp: &Mat4, inv: &[[f32; 4]; 4], r: f32, flip_half: bool) -> (Vec<u8>, Vec<f32>, Vec<u32>) {
    let n_px = (w as usize) * (h as usize);
    let (mut nrms, mut depth, mut dids) = (vec![0u8; n_px * 4], vec![0.0f32; n_px], vec![0u32; n_px]);
    for py in 0..h { for px in 0..w {
        let p0 = unproject_reversed_z(px, py, w, h, 1.0, inv).unwrap();
        let dir = math3::normalize(math3::sub(unproject_reversed_z(px, py, w, h, 0.5, inv).unwrap(), p0));
        let (b, c) = (math3::dot(p0, dir), math3::dot(p0, p0) - r * r);
        let disc = b * b - c; if disc <= 1e-6 { continue; }
        let t = -b - disc.sqrt(); if t <= 0.0 { continue; }
        let hit = math3::add(p0, math3::scale(dir, t));
        let mut n = math3::scale(hit, 1.0 / r);
        if flip_half && hit[0] >= 0.0 { n = math3::scale(n, -1.0); }
        let i = py as usize * w as usize + px as usize;
        depth[i] = project_depth(vp, hit); dids[i] = 1; nrms[i * 4..i * 4 + 4].copy_from_slice(&encode_normal(n));
    } }
    (nrms, depth, dids)
}
fn render_heightfield_ortho(w: u32, h: u32, vp: &Mat4, inv: &[[f32; 4]; 4], eval: impl Fn(f32, f32) -> Option<(f32, [f32; 3], u32)>) -> (Vec<u8>, Vec<f32>, Vec<u32>) {
    let n_px = (w as usize) * (h as usize);
    let (mut nrms, mut depth, mut dids) = (vec![0u8; n_px * 4], vec![0.0f32; n_px], vec![0u32; n_px]);
    for py in 0..h { for px in 0..w {
        let p0 = unproject_reversed_z(px, py, w, h, 1.0, inv).unwrap();
        if let Some((z, n, did)) = eval(p0[0], p0[1]) {
            let i = py as usize * w as usize + px as usize;
            depth[i] = project_depth(vp, [p0[0], p0[1], z]); dids[i] = did; nrms[i * 4..i * 4 + 4].copy_from_slice(&encode_normal(n));
        }
    } }
    (nrms, depth, dids)
}

#[test]
fn smooth_sphere_passes_perspective_and_ortho_with_zero_false_failures() {
    let (w, h, r, eye) = (128u32, 128u32, 0.20f32, [0.0, 0.0, 1.0]);
    let (vp_p, inv_p, proj_p) = make_persp_vp(w, h, eye, [0.0; 3], 35.0);
    let (n_p, d_p, id_p) = render_sphere_raycast(w, h, &vp_p, &inv_p, r, false);
    let cfg_p = ZebraIsophoteConfig { eye, target: [0.0; 3], projection: proj_p, ..Default::default() };
    let rep_p = audit_zebra_isophote(w, h, &n_p, &d_p, Some(&id_p), &inv_p, &cfg_p);
    assert!(rep_p.evaluated_px > 2000 && rep_p.passed, "persp sphere must pass: {:?}", rep_p.failures);
    assert!((rep_p.prefilter_sigma - 1.55).abs() < 1e-5, "sigma={}", rep_p.prefilter_sigma);
    assert_eq!(rep_p.prefilter_radius, 3);
    assert!(rep_p.max_kink_deg < 0.01 && rep_p.kink_area_pct == 0.0, "max_kink={}", rep_p.max_kink_deg);

    let (vp_o, inv_o, proj_o) = make_ortho_vp(w, h, eye, [0.0; 3], 0.26);
    let (n_o, d_o, id_o) = render_sphere_raycast(w, h, &vp_o, &inv_o, r, false);
    let cfg_o = ZebraIsophoteConfig { eye, target: [0.0; 3], projection: proj_o, ..Default::default() };
    let rep_o = audit_zebra_isophote(w, h, &n_o, &d_o, Some(&id_o), &inv_o, &cfg_o);
    assert!(rep_o.evaluated_px > 2000 && rep_o.passed, "ortho sphere must pass: {:?}", rep_o.failures);
    assert!(rep_o.max_kink_deg < 0.01);
}

#[test]
fn injected_horizontal_shelf_kink_fails_and_reports_hotspots() {
    let (w, h, r, eye) = (128u32, 128u32, 0.24f32, [0.0, 0.0, 1.0]);
    let (vp, inv, proj) = make_ortho_vp(w, h, eye, [0.0; 3], 0.24);
    let (nrms, depth, dids) = render_heightfield_ortho(w, h, &vp, &inv, |x, y| {
        if x.abs() > 0.20 || y.abs() > 0.20 { return None; }
        let z_cyl = (r * r - x * x).max(1e-4).sqrt();
        let (sigma, amp) = (0.008f32, 0.0035f32);
        let u = y / sigma;
        let g = dmath::exp(-0.5 * u * u);
        let z = z_cyl + amp * g;
        let dz_dx = -x / z_cyl;
        let dz_dy = amp * (-u / sigma) * g;
        Some((z, math3::normalize([-dz_dx, -dz_dy, 1.0]), 1))
    });
    let cfg = ZebraIsophoteConfig { eye, target: [0.0; 3], projection: proj, ..Default::default() };
    let rep = audit_zebra_isophote(w, h, &nrms, &depth, Some(&dids), &inv, &cfg);
    assert!(!rep.passed, "injected shelf must fail zebra audit");
    assert!(rep.max_kink_deg > cfg.max_kink_deg_limit, "max_kink={}", rep.max_kink_deg);
    assert!(rep.max_delta_h_m_inv > 20.0, "max_dh={}", rep.max_delta_h_m_inv);
    assert!(!rep.hotspots.is_empty());
    assert!(rep.family_peak_scores[0] > 0.0 || rep.family_peak_scores[3] > 0.0);
}

#[test]
fn backface_flipped_normals_orient_toward_view_cleanly() {
    let (w, h, r, eye) = (128u32, 128u32, 0.20f32, [0.0, 0.0, 1.0]);
    let (vp, inv, proj) = make_persp_vp(w, h, eye, [0.0; 3], 35.0);
    let (nrms, depth, dids) = render_sphere_raycast(w, h, &vp, &inv, r, true);
    let cfg = ZebraIsophoteConfig { eye, target: [0.0; 3], projection: proj, ..Default::default() };
    let rep = audit_zebra_isophote(w, h, &nrms, &depth, Some(&dids), &inv, &cfg);
    assert!(rep.flipped_normal_px > 1000, "flipped={}", rep.flipped_normal_px);
    assert!(rep.passed, "oriented double-sided smooth sphere must pass: {:?}", rep.failures);
}

#[test]
fn narrow_eye_macro_roi_uses_small_sigma_adaptive_erosion_and_catches_lid_ledge() {
    let (w, h, eye) = (128u32, 128u32, [0.0, 0.0, 1.0]);
    let (vp, inv, proj) = make_ortho_vp(w, h, eye, [0.0; 3], 0.24);
    // Compact 20x34 px eyelid strip (did=1) bordered by hair (did=3) above and lashes (did=2) below.
    let (mut nrms, mut depth, mut dids) = render_heightfield_ortho(w, h, &vp, &inv, |x, y| {
        if x.abs() > 0.16 || y.abs() > 0.16 { return None; }
        Some((0.0, [0.0, 0.0, 1.0], 1))
    });
    for py in 0..h {
        for px in 0..w {
            let i = (py * w + px) as usize;
            if py < 50 { dids[i] = 3; } else if py >= 70 { dids[i] = 2; }
            else if !(48..82).contains(&px) { dids[i] = 0; } else { dids[i] = 1; }
            if py == 49 || py == 70 { nrms[i * 4..i * 4 + 4].copy_from_slice(&encode_normal([0.95, 0.3, 0.1])); }
        }
    }
    let mut cfg = ZebraIsophoteConfig::eye_macro(eye, [0.0; 3], proj);
    cfg.roi = Some([44, 48, 42, 26]);
    cfg.allowed_draw_ids = Some(vec![1]);
    cfg.hair_beard_draw_ids = vec![3];
    cfg.lash_draw_ids = vec![2];
    cfg.hair_beard_erode_px = 4;
    cfg.lash_erode_px = 1;

    let rep = audit_zebra_isophote(w, h, &nrms, &depth, Some(&dids), &inv, &cfg);
    assert!(rep.valid_roi_minor_axis_px < 64, "minor={}", rep.valid_roi_minor_axis_px);
    assert_eq!(rep.prefilter_sigma, 1.0);
    assert_eq!(rep.prefilter_radius, 3);
    assert!(rep.evaluated_px > 120, "narrow eyelid must keep pixels after 1 px lash erosion: {}", rep.evaluated_px);
    assert!(rep.chords_evaluated[0] > 0 && rep.chords_evaluated[1] > 0);
    assert_eq!(rep.chords_evaluated[3], 0, "24 px chord cannot fit inside 20x34 eyelid patch");
    assert!(rep.passed, "smooth narrow eyelid strip must pass: {:?}", rep.failures);

    // Inject a sharp horizontal lid ledge inside the narrow eyelid strip: must FAIL even at sigma=1.0!
    for py in 54..69 {
        for px in 48..82 {
            let i = (py * w + px) as usize;
            let n = if py < 61 { [0.0, 0.0, 1.0] } else { [0.0, -0.52, 0.854] };
            nrms[i * 4..i * 4 + 4].copy_from_slice(&encode_normal(n));
        }
    }
    depth[0] = f32::NAN;
    let bad = audit_zebra_isophote(w, h, &nrms, &depth, Some(&dids), &inv, &cfg);
    assert!(!bad.passed && bad.max_kink_deg > cfg.max_kink_deg_limit, "lid ledge must fail: kink={}", bad.max_kink_deg);
}

#[test]
fn three_panel_renderer_is_bit_deterministic_and_handles_invalid_buffers() {
    let (w, h, r, eye) = (96u32, 96u32, 0.20f32, [0.0, 0.0, 1.0]);
    let (vp, inv, proj) = make_persp_vp(w, h, eye, [0.0; 3], 35.0);
    let (nrms, depth, dids) = render_sphere_raycast(w, h, &vp, &inv, r, false);
    let cfg = ZebraIsophoteConfig { eye, target: [0.0; 3], projection: proj, ..Default::default() };
    let (c1, r1) = render_zebra_isophote_sheet(w, h, &nrms, &depth, Some(&dids), &inv, &cfg, "BACK ZEBRA");
    let (c2, r2) = render_zebra_isophote_sheet(w, h, &nrms, &depth, Some(&dids), &inv, &cfg, "BACK ZEBRA");
    assert_eq!(c1.rgba, c2.rgba);
    assert_eq!(r1, r2);
    assert_eq!((c1.width, c1.height), (w * 3, h + 22));
    let dec = specula_core::png::decode(&c1.to_png()).expect("valid PNG");
    assert_eq!((dec.width, dec.height), (c1.width, c1.height));
    assert_eq!(r1.to_json().get("passed").and_then(Json::as_bool), Some(true));

    let bad = audit_zebra_isophote(w, h, &[], &depth, Some(&dids), &inv, &cfg);
    assert!(!bad.passed && bad.failures.iter().any(|f| f.contains("invalid_buffer_dimensions")));
}

#[test]
fn hair_bleed_eroded_4px_and_1lsb_quantization_jitter_produce_zero_false_failures() {
    let (w, h, eye) = (128u32, 128u32, [0.0, 0.0, 1.0]);
    let (vp, inv, proj) = make_ortho_vp(w, h, eye, [0.0; 3], 0.24);
    let (mut nrms, depth, mut dids) = render_heightfield_ortho(w, h, &vp, &inv, |x, y| {
        if x.abs() > 0.20 || y.abs() > 0.20 { return None; }
        Some((0.0, [0.0, 0.0, 1.0], 1))
    });
    // Inject +/-1 LSB checkerboard quantization jitter across the entire skin plane + strong hair-bleed
    // corruption 1..3 px below a hair draw_id=5 boundary (py < 30): 4 px hair erosion must suppress it!
    for py in 0..h {
        for px in 0..w {
            let i = (py * w + px) as usize;
            if dids[i] == 0 { continue; }
            if py < 30 {
                dids[i] = 5;
            } else if py < 33 {
                nrms[i * 4..i * 4 + 4].copy_from_slice(&encode_normal([0.0, 0.80, 0.60]));
            } else {
                let j: i16 = if (px + py) % 2 == 0 { 1 } else { -1 };
                nrms[i * 4] = (i16::from(nrms[i * 4]) + j).clamp(0, 255) as u8;
                nrms[i * 4 + 1] = (i16::from(nrms[i * 4 + 1]) - j).clamp(0, 255) as u8;
            }
        }
    }
    let cfg = ZebraIsophoteConfig {
        eye, target: [0.0; 3], projection: proj, allowed_draw_ids: Some(vec![1]),
        hair_beard_draw_ids: vec![5], hair_beard_erode_px: 4, ..Default::default()
    };
    let rep = audit_zebra_isophote(w, h, &nrms, &depth, Some(&dids), &inv, &cfg);
    assert!(rep.evaluated_px > 2000 && rep.passed, "4 px hair erosion & quantization floor must pass: {:?}", rep.failures);
    assert_eq!(rep.max_kink_deg, 0.0);
}

#[test]
fn smooth_non_spherical_ellipsoid_crossing_reflection_and_isophote_extrema_passes() {
    let (w, h, eye) = (128u32, 128u32, [0.0, 0.0, 1.0]);
    let (vp, inv, proj) = make_persp_vp(w, h, eye, [0.0; 3], 35.0);
    // Triaxial smooth ellipsoid (cheek/fender curvature variation) crossing R.x, R.y, and dot(N, L_k) extrema.
    let (rx, ry, rz) = (0.22f32, 0.14f32, 0.17f32);
    let n_px = (w as usize) * (h as usize);
    let (mut nrms, mut depth, mut dids) = (vec![0u8; n_px * 4], vec![0.0f32; n_px], vec![0u32; n_px]);
    for py in 0..h {
        for px in 0..w {
            let p0 = unproject_reversed_z(px, py, w, h, 1.0, &inv).unwrap();
            let p1 = unproject_reversed_z(px, py, w, h, 0.5, &inv).unwrap();
            let d = math3::normalize(math3::sub(p1, p0));
            let qa = (d[0] / rx) * (d[0] / rx) + (d[1] / ry) * (d[1] / ry) + (d[2] / rz) * (d[2] / rz);
            let qb = (p0[0] * d[0]) / (rx * rx) + (p0[1] * d[1]) / (ry * ry) + (p0[2] * d[2]) / (rz * rz);
            let qc = (p0[0] / rx) * (p0[0] / rx) + (p0[1] / ry) * (p0[1] / ry) + (p0[2] / rz) * (p0[2] / rz) - 1.0;
            let disc = qb * qb - qa * qc;
            if disc <= 1e-6 { continue; }
            let t = (-qb - disc.sqrt()) / qa;
            if t <= 0.0 { continue; }
            let hit = math3::add(p0, math3::scale(d, t));
            let n = math3::normalize([hit[0] / (rx * rx), hit[1] / (ry * ry), hit[2] / (rz * rz)]);
            let i = py as usize * w as usize + px as usize;
            depth[i] = project_depth(&vp, hit);
            dids[i] = 1;
            nrms[i * 4..i * 4 + 4].copy_from_slice(&encode_normal(n));
        }
    }
    let cfg = ZebraIsophoteConfig { eye, target: [0.0; 3], projection: proj, ..Default::default() };
    let rep = audit_zebra_isophote(w, h, &nrms, &depth, Some(&dids), &inv, &cfg);
    assert!(rep.evaluated_px > 2000, "eval={}", rep.evaluated_px);
    assert!(rep.passed, "smooth triaxial ellipsoid must pass with zero extremum false collapse: {:?}", rep.failures);
    assert!(rep.max_spacing_collapse <= cfg.max_spacing_collapse_limit, "collapse={}", rep.max_spacing_collapse);
}

#[test]
fn rasterized_triangulated_sphere_grazing_silhouette_passes() {
    let (w, h, eye, nu, nv, r) = (256u32, 256u32, [0.0f32, 0.0, 0.88], 50usize, 26usize, 0.14f32);
    let (vp, inv, proj) = make_persp_vp(w, h, eye, [0.0; 3], 38.0);
    let (mut sp_p, mut sp_n, mut tris) = (Vec::new(), Vec::new(), Vec::new());
    for iv in 0..=nv {
        let (st, ct) = dmath::sin_cos((iv as f32 / nv as f32) * PI);
        for iu in 0..nu {
            let (sp, cp) = dmath::sin_cos((iu as f32 / nu as f32) * 2.0 * PI);
            let n = [st * cp, ct, st * sp];
            sp_n.push(n); sp_p.push(math3::scale(n, r));
        }
    }
    for iv in 0..nv {
        for iu in 0..nu {
            let inx = (iu + 1) % nu;
            let (a, b, c, d) = (iv * nu + iu, iv * nu + inx, (iv + 1) * nu + iu, (iv + 1) * nu + inx);
            if iv > 0 { tris.push([a, b, c]); }
            if iv + 1 < nv { tris.push([b, d, c]); }
        }
    }
    let n_px = (w as usize) * (h as usize);
    let (mut nrms, mut depth, mut dids, mut grazing_neg) = (vec![0u8; n_px * 4], vec![0.0f32; n_px], vec![0u32; n_px], 0u32);
    let pr = |p: [f32; 3]| {
        let h4 = vp.mul_vec4(Vec4::new(p[0], p[1], p[2], 1.0));
        [(h4.x / h4.w * 0.5 + 0.5) * w as f32, (h4.y / h4.w * 0.5 + 0.5) * h as f32, 1.0 / h4.w]
    };
    for tri in tris {
        let (p, n) = (tri.map(|k| sp_p[k]), tri.map(|k| sp_n[k]));
        let ctr = math3::scale(math3::add(math3::add(p[0], p[1]), p[2]), 1.0 / 3.0);
        if math3::dot(math3::cross(math3::sub(p[1], p[0]), math3::sub(p[2], p[0])), math3::sub(eye, ctr)) <= 0.0 { continue; }
        let s = p.map(pr);
        let area = (s[1][0] - s[0][0]) * (s[2][1] - s[0][1]) - (s[2][0] - s[0][0]) * (s[1][1] - s[0][1]);
        if area.abs() < 1e-5 { continue; }
        let (x0, x1) = (s[0][0].min(s[1][0]).min(s[2][0]).clamp(0.0, (w - 1) as f32) as u32, (s[0][0].max(s[1][0]).max(s[2][0]) + 1.0).clamp(0.0, (w - 1) as f32) as u32);
        let (y0, y1) = (s[0][1].min(s[1][1]).min(s[2][1]).clamp(0.0, (h - 1) as f32) as u32, (s[0][1].max(s[1][1]).max(s[2][1]) + 1.0).clamp(0.0, (h - 1) as f32) as u32);
        for py in y0..=y1 {
            for px in x0..=x1 {
                let (qx, qy) = (px as f32 + 0.5, py as f32 + 0.5);
                let w0 = ((s[1][0] - qx) * (s[2][1] - qy) - (s[2][0] - qx) * (s[1][1] - qy)) / area;
                let w1 = ((s[2][0] - qx) * (s[0][1] - qy) - (s[0][0] - qx) * (s[2][1] - qy)) / area;
                let w2 = 1.0 - w0 - w1;
                if w0 < -1e-4 || w1 < -1e-4 || w2 < -1e-4 { continue; }
                let iw = w0 * s[0][2] + w1 * s[1][2] + w2 * s[2][2];
                let (b0, b1, b2) = (w0 * s[0][2] / iw, w1 * s[1][2] / iw, w2 * s[2][2] / iw);
                let wp = math3::add(math3::add(math3::scale(p[0], b0), math3::scale(p[1], b1)), math3::scale(p[2], b2));
                let d = project_depth(&vp, wp);
                let i = py as usize * w as usize + px as usize;
                if d <= depth[i] { continue; }
                let nn = math3::normalize(math3::add(math3::add(math3::scale(n[0], b0), math3::scale(n[1], b1)), math3::scale(n[2], b2)));
                if math3::dot(nn, math3::normalize(math3::sub(eye, wp))) < 0.0 { grazing_neg += 1; }
                depth[i] = d; dids[i] = 1; nrms[i * 4..i * 4 + 4].copy_from_slice(&encode_normal(nn));
            }
        }
    }
    assert!(grazing_neg > 0, "triangulated sphere must exercise grazing dot(n,v)<0 limb pixels");
    let cfg = ZebraIsophoteConfig { eye, target: [0.0; 3], projection: proj, ..Default::default() };
    let rep = audit_zebra_isophote(w, h, &nrms, &depth, Some(&dids), &inv, &cfg);
    assert!(rep.evaluated_px > 2000 && rep.flipped_normal_px == 0, "eval={} flipped={}", rep.evaluated_px, rep.flipped_normal_px);
    assert!(rep.passed && rep.max_kink_deg <= 1.0, "max_kink={} failures={:?}", rep.max_kink_deg, rep.failures);
}

#[test]
fn macro_smooth_ear_ellipsoid_and_eyelid_pass_while_c1_crease_fails() {
    let sq = |v: f32| v * v;
    // 1. Analytic C^inf 9 mm human-thickness ear ellipsoid (rx=4.5, ry=32, rz=18 mm, rear-3/4, 0.30 mm/px): PASSES.
    let (we, he, eye, (rx, ry, rz)) = (384u32, 384u32, [0.20, 0.015, -0.18], (0.0045f32, 0.032f32, 0.018f32));
    let (vp_e, inv_e, proj_e) = make_persp_vp(we, he, eye, [0.0; 3], 24.0);
    let (mut n_e, mut d_e, mut id_e) = (vec![0u8; (we * he) as usize * 4], vec![0.0f32; (we * he) as usize], vec![0u32; (we * he) as usize]);
    for py in 0..he { for px in 0..we {
        let p0 = unproject_reversed_z(px, py, we, he, 1.0, &inv_e).unwrap();
        let d = math3::normalize(math3::sub(unproject_reversed_z(px, py, we, he, 0.5, &inv_e).unwrap(), p0));
        let (qa, qb, qc) = (sq(d[0] / rx) + sq(d[1] / ry) + sq(d[2] / rz), (p0[0] * d[0]) / (rx * rx) + (p0[1] * d[1]) / (ry * ry) + (p0[2] * d[2]) / (rz * rz), sq(p0[0] / rx) + sq(p0[1] / ry) + sq(p0[2] / rz) - 1.0);
        let disc = qb * qb - qa * qc; if disc <= 1e-9 { continue; }
        let t = (-qb - disc.sqrt()) / qa; if t <= 0.0 { continue; }
        let (hit, i) = (math3::add(p0, math3::scale(d, t)), py as usize * we as usize + px as usize);
        d_e[i] = project_depth(&vp_e, hit); id_e[i] = 1;
        n_e[i * 4..i * 4 + 4].copy_from_slice(&encode_normal([hit[0] / (rx * rx), hit[1] / (ry * ry), hit[2] / (rz * rz)]));
    } }
    let rep_e = audit_zebra_isophote(we, he, &n_e, &d_e, Some(&id_e), &inv_e, &ZebraIsophoteConfig { eye, target: [0.0; 3], projection: proj_e, ..Default::default() });
    assert!(rep_e.evaluated_px > 5000 && rep_e.passed, "C^inf 9mm human ear ellipsoid must pass: {:?}", rep_e.failures);

    // 2. Macro self-occlusion air-gap (1.5 mm depth jump at 0.36 mm/px, same draw_id): never bridges air!
    let ((w, h, eye_m), (vp_m, inv_m, proj_m)) = ((192u32, 192u32, [0.0, 0.0, 0.22]), make_ortho_vp(192, 192, [0.0, 0.0, 0.22], [0.0; 3], 0.035));
    let cfg_m = ZebraIsophoteConfig::eye_macro(eye_m, [0.0; 3], proj_m);
    let (n_a, d_a, id_a) = render_heightfield_ortho(w, h, &vp_m, &inv_m, |x, y| (x.abs() <= 0.028 && y.abs() <= 0.028).then(|| if x < 0.0 { (0.0015, [0.0, 0.0, 1.0], 1) } else { (0.0, math3::normalize([0.5, 0.0, 0.866]), 1) }));
    let rep_a = audit_zebra_isophote(w, h, &n_a, &d_a, Some(&id_a), &inv_m, &cfg_m);
    assert!(rep_a.evaluated_px > 1500 && rep_a.passed && rep_a.max_kink_deg <= 1.0, "macro 1.5mm air-gap must not bridge: {:?}", rep_a.failures);

    // 3. Analytic C^inf macro orbital socket (11 mm) + eyelid dome (+4 mm) at 0.36 mm/px: PASSES.
    let z_orb = |x: f32, y: f32| -0.011 * dmath::exp(-0.5 * (sq(x / 0.020) + sq(y / 0.011))) + 0.004 * dmath::exp(-0.5 * (sq(x / 0.014) + sq(y / 0.0065)));
    let (n_g, d_g, id_g) = render_heightfield_ortho(w, h, &vp_m, &inv_m, |x, y| {
        (x.abs() <= 0.028 && y.abs() <= 0.028 && sq(x / 0.013) + sq(y / 0.0045) >= 1.0).then(|| { let e = 1e-4f32; (z_orb(x, y), math3::normalize([-(z_orb(x + e, y) - z_orb(x - e, y)) / (2.0 * e), -(z_orb(x, y + e) - z_orb(x, y - e)) / (2.0 * e), 1.0]), 1) })
    });
    let rep_g = audit_zebra_isophote(w, h, &n_g, &d_g, Some(&id_g), &inv_m, &cfg_m);
    assert!(rep_g.evaluated_px > 1500 && rep_g.passed, "C^inf macro orbital eyelid must pass: {:?}", rep_g.failures);

    // 4. Injected macro C^1 16-deg eyelid crease at same 0.36 mm/px scale: FAILS!
    let slope = dmath::sin(8.0f32.to_radians()) / dmath::cos(8.0f32.to_radians());
    let (n_c, d_c, id_c) = render_heightfield_ortho(w, h, &vp_m, &inv_m, |x, y| (x.abs() <= 0.028 && y.abs() <= 0.028).then(|| (-y.abs() * slope, math3::normalize([0.0, if y >= 0.0 { slope } else { -slope }, 1.0]), 1)));
    let rep_c = audit_zebra_isophote(w, h, &n_c, &d_c, Some(&id_c), &inv_m, &cfg_m);
    assert!(!rep_c.passed && rep_c.max_kink_deg > cfg_m.max_kink_deg_limit, "macro C^1 crease must fail: kink={}", rep_c.max_kink_deg);

    // 5. Analytic C^inf macro Gaussian antihelix (A=1.5mm, sig=5mm), smooth ear-skull sulcus (k=8mm),
    //    and D3-legal R=1.0mm C^inf log-sum-exp lower-eyelid bevel all PASS without threshold weakening!
    let (n_ah, d_ah, id_ah) = render_heightfield_ortho(w, h, &vp_m, &inv_m, |x, y| (x.abs() <= 0.028 && y.abs() <= 0.028).then(|| { let g = dmath::exp(-0.5 * sq(x / 0.005)) * dmath::exp(-0.5 * sq(y / 0.022)); (0.0015 * g, math3::normalize([0.0015 * (x / 2.5e-5) * g, 0.0015 * (y / 4.84e-4) * g, 1.0]), 1) }));
    assert!(audit_zebra_isophote(w, h, &n_ah, &d_ah, Some(&id_ah), &inv_m, &cfg_m).passed, "C^inf Gaussian antihelix must pass");
    let (vp_b, inv_b, proj_b) = make_persp_vp(256, 256, [0.0, 0.0, 0.22], [0.0; 3], 18.0);
    let sdf_b = |p: [f32; 3]| { let (m, kr) = (p[2].max(p[1]), 0.001f32); m + kr * dmath::ln(dmath::exp((p[2] - m) / kr) + dmath::exp((p[1] - m) / kr)) };
    let (mut nb, mut db, mut idb) = (vec![0u8; 256 * 256 * 4], vec![0.0f32; 256 * 256], vec![0u32; 256 * 256]);
    for py in 0..256u32 { for px in 0..256u32 {
        let ro = unproject_reversed_z(px, py, 256, 256, 1.0, &inv_b).unwrap();
        let rd = math3::normalize(math3::sub(unproject_reversed_z(px, py, 256, 256, 0.5, &inv_b).unwrap(), ro));
        let mut t = 0.15f32;
        for _ in 0..96 { let p = math3::add(ro, math3::scale(rd, t)); let d = sdf_b(p); if d < 1e-5 { if p[0].abs() <= 0.025 && p[1] >= -0.025 && p[2] >= -0.0022 { let e = 1e-5f32; let i = (py * 256 + px) as usize; db[i] = project_depth(&vp_b, p); idb[i] = 1; nb[i * 4..i * 4 + 4].copy_from_slice(&encode_normal([sdf_b([p[0] + e, p[1], p[2]]) - sdf_b([p[0] - e, p[1], p[2]]), sdf_b([p[0], p[1] + e, p[2]]) - sdf_b([p[0], p[1] - e, p[2]]), sdf_b([p[0], p[1], p[2] + e]) - sdf_b([p[0], p[1], p[2] - e])])); } break; } t += d.max(0.0002); if t > 0.30 { break; } }
    } }
    assert!(audit_zebra_isophote(256, 256, &nb, &db, Some(&idb), &inv_b, &ZebraIsophoteConfig { eye: [0.0, 0.0, 0.22], target: [0.0; 3], projection: proj_b, roi: Some([40, 40, 176, 176]), ..Default::default() }).passed, "C^inf R=1mm lid bevel must pass");
    let (vp_s, inv_s, proj_s) = make_persp_vp(256, 256, [0.20, 0.015, -0.18], [0.0; 3], 24.0);
    let sdf_s = |p: [f32; 3]| { let (da, db, k) = (math3::length([p[0] + 0.070, p[1], p[2] + 0.015]) - 0.080, math3::length([p[0] - 0.012, p[1] * 0.55, (p[2] + 0.005) * 0.90]) - 0.016, 0.008f32); let h = (0.5 + 0.5 * (db - da) / k).clamp(0.0, 1.0); db * (1.0 - h) + da * h - k * h * (1.0 - h) };
    let (mut ns, mut ds, mut ids) = (vec![0u8; 256 * 256 * 4], vec![0.0f32; 256 * 256], vec![0u32; 256 * 256]);
    for py in 0..256u32 { for px in 0..256u32 {
        let ro = unproject_reversed_z(px, py, 256, 256, 1.0, &inv_s).unwrap();
        let rd = math3::normalize(math3::sub(unproject_reversed_z(px, py, 256, 256, 0.5, &inv_s).unwrap(), ro));
        let mut t = 0.05f32;
        for _ in 0..48 { let d = sdf_s(math3::add(ro, math3::scale(rd, t))); if d < 1e-5 { let p = math3::add(ro, math3::scale(rd, t)); let e = 5e-5f32; let i = (py * 256 + px) as usize; ds[i] = project_depth(&vp_s, p); ids[i] = 1; ns[i * 4..i * 4 + 4].copy_from_slice(&encode_normal([sdf_s([p[0] + e, p[1], p[2]]) - sdf_s([p[0] - e, p[1], p[2]]), sdf_s([p[0], p[1] + e, p[2]]) - sdf_s([p[0], p[1] - e, p[2]]), sdf_s([p[0], p[1], p[2] + e]) - sdf_s([p[0], p[1], p[2] - e])])); break; } t += d; if t > 0.6 { break; } }
    } }
    assert!(audit_zebra_isophote(256, 256, &ns, &ds, Some(&ids), &inv_s, &ZebraIsophoteConfig { eye: [0.20, 0.015, -0.18], target: [0.0; 3], projection: proj_s, allowed_draw_ids: Some(vec![1]), ..Default::default() }).passed, "C^inf k=8mm ear-skull sulcus must pass");
}

#[test]
fn intentional_crease_exempt_mask_allows_exempt_band_while_catching_unexempt_crease() {
    let (w, h, eye) = (128u32, 128u32, [0.0, 0.0, 1.0]);
    let (vp, inv, proj) = make_ortho_vp(w, h, eye, [0.0; 3], 0.24);
    let slope = dmath::sin(11.0f32.to_radians()) / dmath::cos(11.0f32.to_radians());
    // Horizontal intentional anatomical crease along y = 0 (py ~ 64).
    let (mut nrms, depth, dids) = render_heightfield_ortho(w, h, &vp, &inv, |x, y| {
        (x.abs() <= 0.20 && y.abs() <= 0.20).then(|| (-y.abs() * slope, math3::normalize([0.0, if y >= 0.0 { slope } else { -slope }, 1.0]), 1))
    });
    let cfg = ZebraIsophoteConfig { eye, target: [0.0; 3], projection: proj, ..Default::default() };
    assert!(!audit_zebra_isophote(w, h, &nrms, &depth, Some(&dids), &inv, &cfg).passed, "unexempt crease must fail");

    // Exempt a narrow 5-px band around y = 0 (e.g. face.eyelid_crease / body.sternal_valley): PASSES!
    let mut exempt = vec![false; (w * h) as usize];
    for py in 62..=66 { for px in 0..w { exempt[(py * w + px) as usize] = true; } }
    let ok = audit_zebra_isophote_with_exempt(w, h, &nrms, &depth, Some(&dids), &inv, Some(&exempt), &cfg);
    assert!(ok.passed && ok.exempt_crease_px > 200 && ok.evaluated_px > 1000, "exempt crease must pass cleanly: {ok:?}");

    // Inject a SECOND unexempt crease at py = 36 while py = 62..=66 stays exempt -> MUST FAIL!
    for py in 34..40 { for px in 16..112 {
        let i = (py * w + px) as usize;
        nrms[i * 4..i * 4 + 4].copy_from_slice(&encode_normal(if py < 37 { [0.0, -0.45, 0.893] } else { [0.0, 0.45, 0.893] }));
    } }
    let bad = audit_zebra_isophote_with_exempt(w, h, &nrms, &depth, Some(&dids), &inv, Some(&exempt), &cfg);
    assert!(!bad.passed && bad.max_kink_deg > cfg.max_kink_deg_limit, "unexempt crease outside exempt_mask must fail: {bad:?}");
}

#[test]
fn continuous_prefilter_eliminates_64px_minor_axis_step_cliff() {
    let (w, h, eye) = (160u32, 160u32, [0.0, 0.0, 1.0]);
    let (vp, inv, proj) = make_ortho_vp(w, h, eye, [0.0; 3], 0.20);
    // Localized horizontal ridge along y = 0 right near the 16 deg gate threshold whose measured kink
    // jumped ~2.4 deg at minor_axis 63 -> 64 under the legacy (1.0, r=2) -> (1.5, r=3) step cliff.
    let (nrms, depth, dids) = render_heightfield_ortho(w, h, &vp, &inv, |x, y| {
        if x.abs() > 0.17 || y.abs() > 0.17 { return None; }
        let (sigma, amp) = (0.0085f32, 0.0028f32);
        let u = y / sigma;
        let g = dmath::exp(-0.5 * u * u);
        let dz_dy = amp * (-u / sigma) * g;
        Some((amp * g, math3::normalize([0.0, -dz_dy, 1.0]), 1))
    });

    let mut reports = Vec::new();
    for minor in [62u32, 63, 64, 65] {
        let y0 = 80 - minor / 2;
        let cfg = ZebraIsophoteConfig {
            eye, target: [0.0; 3], projection: proj,
            roi: Some([36, y0, 88, minor]),
            ..Default::default()
        };
        let rep = audit_zebra_isophote(w, h, &nrms, &depth, Some(&dids), &inv, &cfg);
        assert_eq!(rep.valid_roi_minor_axis_px, minor);
        assert_eq!(rep.prefilter_radius, 3);
        let expected_sigma = (0.022 * minor as f32).clamp(1.0, 1.55);
        assert!((rep.prefilter_sigma - expected_sigma).abs() < 1e-6);
        assert!(rep.max_kink_deg > 12.0, "active ridge kink required, got {}", rep.max_kink_deg);
        reports.push(rep);
    }

    for pair in reports.windows(2) {
        let (a, b) = (&pair[0], &pair[1]);
        assert!(b.prefilter_sigma > a.prefilter_sigma);
        let delta_kink = (b.max_kink_deg - a.max_kink_deg).abs();
        assert!(
            delta_kink < 0.15,
            "step cliff across minor_axis {} -> {}: {:.4} deg -> {:.4} deg (delta={delta_kink:.4} >= 0.15)",
            a.valid_roi_minor_axis_px, b.valid_roi_minor_axis_px, a.max_kink_deg, b.max_kink_deg,
        );
    }
}
