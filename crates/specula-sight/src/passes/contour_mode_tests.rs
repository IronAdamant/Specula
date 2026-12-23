//! Adversarial negative-control unit tests for [`super::contour_mode`].

use specula_asset_ir::{AssetIR, GeometryIR, MaterialSlotIR, SubmeshIR};
use specula_core::dmath;
use specula_model::math3;

use crate::raster::Canvas;

use super::{
    audit_contour_mode, audit_organic_alpha_canvas, render_organic_contour_canvas,
    run_contour_mode, ContourMode,
};

fn build_alpha_dome_canvas(
    size: u32,
    feather_px: f32,
    perturb: impl Fn(f32) -> f32,
) -> Canvas {
    let mut c = Canvas::new(size, size, [0, 0, 0, 0]);
    let half = (size as f32) * 0.5;
    let base_r = (size as f32) * 0.34;
    for y in 0..size {
        for x in 0..size {
            let dx = x as f32 + 0.5 - half;
            let dy = y as f32 + 0.5 - half;
            let dist = (dx * dx + dy * dy).sqrt();
            let ang = dmath::atan2(dy, dx);
            let r_edge = base_r + perturb(ang);
            let alpha = if feather_px <= 0.1 {
                if dist <= r_edge { 1.0 } else { 0.0 }
            } else {
                ((r_edge + feather_px * 0.5 - dist) / feather_px).clamp(0.0, 1.0)
            };
            let a_u8 = dmath::round(alpha * 255.0).clamp(0.0, 255.0) as u8;
            if a_u8 > 0 {
                c.put_pixel(x as i32, y as i32, [96, 74, 58, a_u8]);
            }
        }
    }
    c
}

#[test]
fn ruler_straight_dome_fails_organic_mode() {
    // Even with soft alpha feathering, a ruler-smooth geometric dome has ~0 high-freq contour energy.
    let c_soft = build_alpha_dome_canvas(192, 8.0, |_| 0.0);
    let r_soft = audit_organic_alpha_canvas(&c_soft);
    assert!(!r_soft.passed, "ruler-straight soft dome must fail Organic: {}", r_soft.to_json().to_pretty());

    // Hard unfeathered dome also fails gradient & feather checks.
    let c_hard = build_alpha_dome_canvas(192, 0.0, |_| 0.0);
    let r_hard = audit_organic_alpha_canvas(&c_hard);
    assert!(!r_hard.passed && r_hard.max_alpha_grad > 0.5);
}

#[test]
fn robotic_periodic_sine_sawtooth_fails_organic_mode() {
    // Pure single-frequency periodic sawtooth/sine border: high amplitude, but single-peak low entropy!
    let c = build_alpha_dome_canvas(192, 7.0, |ang| {
        let u = (ang / (2.0 * core::f32::consts::PI)) * 16.0;
        let phase = u - dmath::floor(u);
        let saw = (phase * 2.0 - 1.0) * 3.5;
        saw + dmath::sin(ang * 16.0) * 2.5
    });
    let rep = audit_organic_alpha_canvas(&c);
    assert!(
        rep.spectral_entropy < 0.45 || rep.max_spectral_peak_ratio > 0.32,
        "periodic sawtooth should have low entropy or high peak ratio: {}",
        rep.to_json().to_pretty()
    );
    assert!(!rep.passed, "robotic periodic sawtooth must fail Organic: {}", rep.to_json().to_pretty());

    // Also test a horizontal-band 1-px-period robotic sine-sawtooth border across the top edge.
    let (w, h) = (192u32, 192u32);
    let mut strip = Canvas::new(w, h, [0, 0, 0, 0]);
    for y in 0..h {
        for x in 0..w {
            let phase = (x % 8) as f32 / 8.0;
            let edge_y = 90.0 + (phase * 2.0 - 1.0) * 2.0 + dmath::sin(x as f32 * core::f32::consts::PI * 0.25) * 1.5;
            let a = ((edge_y + 3.5 - y as f32) / 7.0).clamp(0.0, 1.0);
            let a_u8 = dmath::round(a * 255.0).clamp(0.0, 255.0) as u8;
            if a_u8 > 0 {
                strip.put_pixel(x as i32, y as i32, [84, 62, 48, a_u8]);
            }
        }
    }
    let rep_strip = audit_organic_alpha_canvas(&strip);
    assert!(
        !rep_strip.passed && (rep_strip.spectral_entropy < 0.45 || rep_strip.max_spectral_peak_ratio > 0.32),
        "horizontal robotic sawtooth must fail Organic: {}",
        rep_strip.to_json().to_pretty()
    );
}

#[test]
fn multi_octave_organic_feathered_border_passes_organic_mode() {
    // Deterministic multi-octave broadband organic contour with soft feathering across all 3 octaves.
    let freqs: [(f32, f32, f32); 12] = [
        (3.0, 2.2, 0.4), (5.0, 1.9, 1.7), (7.0, 1.6, 2.9), (10.0, 1.4, 0.8),
        (13.0, 1.3, 4.1), (17.0, 1.2, 2.2), (21.0, 1.1, 5.0), (26.0, 1.0, 1.1),
        (31.0, 0.9, 3.6), (37.0, 0.85, 0.3), (43.0, 0.8, 2.7), (51.0, 0.75, 4.4),
    ];
    let c = build_alpha_dome_canvas(192, 8.0, |ang| {
        let mut s = 0.0f32;
        for &(f, amp, ph) in &freqs {
            s += dmath::sin(ang * f + ph) * amp;
        }
        s
    });
    let rep = audit_organic_alpha_canvas(&c);
    assert!(rep.passed, "multi-octave feathered organic contour must pass: {}", rep.to_json().to_pretty());
    assert!(rep.spectral_entropy >= 0.50 && rep.active_octaves >= 2 && rep.max_alpha_grad <= 0.48);

    let vis = render_organic_contour_canvas(&c, &rep);
    assert_eq!(vis.width, 192);
    assert_eq!(vis.height, 192 + 22);
}

fn build_curved_panel_asset(kinked: bool) -> AssetIR {
    // Curved hood panel spanning 80 deg arc with either smooth 4 deg steps or a faceted 22 deg kink.
    let segs_u = 16usize;
    let segs_v = 8usize;
    let mut g = GeometryIR::default();
    for iv in 0..=segs_v {
        let v = iv as f32 / segs_v as f32;
        let z = (v - 0.5) * 0.4;
        for iu in 0..=segs_u {
            let u = iu as f32 / segs_u as f32;
            let ang = (u - 0.5) * (72.0f32).to_radians();
            let (s, c) = dmath::sin_cos(ang);
            let mut r = 0.45f32;
            if kinked {
                // Inject a sharp V-shaped crease/dent ridge right across the middle of the smooth panel!
                let dist = (u - 0.5).abs();
                if dist < 0.16 {
                    r -= (0.16 - dist) * 0.28;
                }
            }
            g.positions.push([r * s, r * c, z]);
            g.normals.push([s, c, 0.0]);
        }
    }
    let row = (segs_u + 1) as u32;
    for iv in 0..segs_v as u32 {
        for iu in 0..segs_u as u32 {
            let i0 = iv * row + iu;
            let i1 = i0 + 1;
            let i2 = i0 + row;
            let i3 = i2 + 1;
            g.indices.extend_from_slice(&[i0, i2, i1, i1, i2, i3]);
        }
    }
    g.submeshes.push(SubmeshIR {
        name: "hood_panel".to_owned(),
        material_index: 0,
        first_index: 0,
        index_count: g.indices.len() as u32,
        zone_bit: None,
    });
    let mut a = AssetIR::new(if kinked { "kinked_panel" } else { "smooth_panel" });
    a.geometry = g;
    a.materials.push(MaterialSlotIR { name: "car_paint".to_owned(), ..MaterialSlotIR::default() });
    a
}

fn build_chamfered_box_asset() -> AssetIR {
    // Clean watertight chamfered hard-surface block: 6 planar faces + 12 planar 45 deg bevels + 8 corner bevels.
    let h = 0.25f32;
    let c = 0.20f32;
    let mut g = GeometryIR::default();
    let mut push_poly = |pts: &[[f32; 3]], hint_out: [f32; 3]| {
        if pts.len() < 3 { return; }
        let mut ordered = pts.to_vec();
        let n = math3::normalize(math3::tri_normal(ordered[0], ordered[1], ordered[2]));
        if math3::dot(n, hint_out) < 0.0 {
            ordered.reverse();
        }
        let fnrm = math3::normalize(math3::tri_normal(ordered[0], ordered[1], ordered[2]));
        let base = g.positions.len() as u32;
        for &p in &ordered {
            g.positions.push(p);
            g.normals.push(fnrm);
        }
        for k in 1..(ordered.len() - 1) {
            g.indices.extend_from_slice(&[base, base + k as u32, base + (k + 1) as u32]);
        }
    };

    // 6 main planar faces (inset by chamfer width h - c).
    for &(ax, s) in &[(0usize, 1.0f32), (0, -1.0), (1, 1.0), (1, -1.0), (2, 1.0), (2, -1.0)] {
        let (u, v) = ((ax + 1) % 3, (ax + 2) % 3);
        let mut q = [[0.0f32; 3]; 4];
        let cs = [(-c, -c), (c, -c), (c, c), (-c, c)];
        for (i, &(cu, cv)) in cs.iter().enumerate() {
            q[i][ax] = s * h;
            q[i][u] = cu;
            q[i][v] = cv;
        }
        let mut hint = [0.0f32; 3];
        hint[ax] = s;
        push_poly(&q, hint);
    }
    // 12 planar 45 deg chamfer strips connecting adjacent main faces.
    for &(a1, a2) in &[(0usize, 1usize), (1, 2), (2, 0)] {
        let a3 = 3 - a1 - a2;
        for &s1 in &[-1.0f32, 1.0] {
            for &s2 in &[-1.0f32, 1.0] {
                let mut q = [[0.0f32; 3]; 4];
                let specs = [(s1 * h, s2 * c, -c), (s1 * h, s2 * c, c), (s1 * c, s2 * h, c), (s1 * c, s2 * h, -c)];
                for (i, &(v1, v2, v3)) in specs.iter().enumerate() {
                    q[i][a1] = v1;
                    q[i][a2] = v2;
                    q[i][a3] = v3;
                }
                let mut hint = [0.0f32; 3];
                hint[a1] = s1;
                hint[a2] = s2;
                push_poly(&q, hint);
            }
        }
    }
    // 8 planar corner bevel triangles.
    for &sx in &[-1.0f32, 1.0] {
        for &sy in &[-1.0f32, 1.0] {
            for &sz in &[-1.0f32, 1.0] {
                let tri = [[sx * h, sy * c, sz * c], [sx * c, sy * h, sz * c], [sx * c, sy * c, sz * h]];
                push_poly(&tri, [sx, sy, sz]);
            }
        }
    }
    g.submeshes.push(SubmeshIR {
        name: "chassis_block".to_owned(),
        material_index: 0,
        first_index: 0,
        index_count: g.indices.len() as u32,
        zone_bit: None,
    });
    let mut a = AssetIR::new("chamfered_box");
    a.geometry = g;
    a.materials.push(MaterialSlotIR { name: "machined_steel".to_owned(), ..MaterialSlotIR::default() });
    a
}

#[test]
fn faceted_kinked_curved_panel_fails_hard_surface_while_smooth_panel_passes() {
    let kinked = build_curved_panel_asset(true);
    let mode = ContourMode::HardSurface { crease_angle_deg: 42.0 };
    let (_, rep_bad) = audit_contour_mode(&kinked, &kinked.geometry.positions, mode, 192);
    assert!(
        !rep_bad.passed && rep_bad.max_intra_patch_kink_deg > 12.0,
        "kinked panel must fail HardSurface: {}",
        rep_bad.to_json().to_pretty()
    );

    let smooth = build_curved_panel_asset(false);
    let (_, rep_ok) = audit_contour_mode(&smooth, &smooth.geometry.positions, mode, 192);
    assert!(rep_ok.passed, "smooth curved panel must pass HardSurface: {}", rep_ok.to_json().to_pretty());
}

#[test]
fn clean_chamfered_hard_surface_box_passes_and_is_deterministic() {
    let box_asset = build_chamfered_box_asset();
    let mode = ContourMode::HardSurface { crease_angle_deg: 30.0 };
    let out1 = run_contour_mode(&box_asset, mode, 192);
    let out2 = run_contour_mode(&box_asset, mode, 192);
    assert_eq!(out1.png_bytes, out2.png_bytes);
    assert_eq!(out1.metrics, out2.metrics);
    assert_eq!(out1.metrics.get("passed").and_then(|v| v.as_bool()), Some(true), "{}", out1.metrics.to_pretty());
    assert_eq!(out1.metrics.get("smooth_patch_count").and_then(|v| v.as_u64()), Some(26));
    assert_eq!(out1.metrics.get("oblique_view_count").and_then(|v| v.as_u64()), Some(2));
}

#[test]
fn quad_cylinder_24_sides_passes_hard_surface_ignoring_triangulation_diagonals() {
    let mut g = GeometryIR::default();
    let segs = 24usize;
    let (r, h) = (0.28f32, 0.90f32);
    for i in 0..=segs {
        let (s, c) = dmath::sin_cos(2.0 * core::f32::consts::PI * (i as f32 / segs as f32));
        for y in [0.0f32, h] {
            g.positions.push([r * c, y, r * s]);
            g.normals.push([c, 0.0, s]);
        }
    }
    for i in 0..segs as u32 {
        let k = i * 2;
        g.indices.extend_from_slice(&[k, k + 1, k + 3, k, k + 3, k + 2]);
    }
    for (sign, y) in [(-1.0f32, 0.0f32), (1.0f32, h)] {
        let cen = g.positions.len() as u32;
        g.positions.push([0.0, y, 0.0]);
        g.normals.push([0.0, sign, 0.0]);
        let rim = g.positions.len() as u32;
        for i in 0..=segs {
            let (s, c) = dmath::sin_cos(2.0 * core::f32::consts::PI * (i as f32 / segs as f32));
            g.positions.push([r * c, y, r * s]);
            g.normals.push([0.0, sign, 0.0]);
        }
        for i in 0..segs as u32 {
            g.indices.extend_from_slice(&if sign > 0.0 { [cen, rim + i + 1, rim + i] } else { [cen, rim + i, rim + i + 1] });
        }
    }
    g.submeshes.push(SubmeshIR { name: "totem_cyl".into(), material_index: 0, first_index: 0, index_count: g.indices.len() as u32, zone_bit: None });
    let mut a = AssetIR::new("cyl_24");
    a.geometry = g;
    a.materials.push(MaterialSlotIR { name: "bronze".into(), ..MaterialSlotIR::default() });
    let (_, rep) = audit_contour_mode(&a, &a.geometry.positions, ContourMode::HardSurface { crease_angle_deg: 30.0 }, 192);
    assert!(rep.passed, "24-side quad cylinder must pass HardSurface: {}", rep.to_json().to_pretty());
    assert!(rep.max_intra_patch_g2_jump_deg < 0.5, "G2 jump should ignore 0 deg diagonals, got {}", rep.max_intra_patch_g2_jump_deg);
}

#[test]
fn textured_alpha_card_audits_real_texture_alpha_in_organic_mode() {
    use specula_asset_ir::{AlphaModeIR, TextureColorSpace, TextureIR, TextureSemantic};
    let freqs: [(f32, f32, f32); 12] = [
        (3.0, 2.2, 0.4), (5.0, 1.9, 1.7), (7.0, 1.6, 2.9), (10.0, 1.4, 0.8),
        (13.0, 1.3, 4.1), (17.0, 1.2, 2.2), (21.0, 1.1, 5.0), (26.0, 1.0, 1.1),
        (31.0, 0.9, 3.6), (37.0, 0.85, 0.3), (43.0, 0.8, 2.7), (51.0, 0.75, 4.4),
    ];
    let tex_canvas = build_alpha_dome_canvas(192, 14.0, |ang| {
        freqs.iter().map(|&(f, amp, ph)| dmath::sin(ang * f + ph) * amp).sum()
    });
    let mut a = AssetIR::new("textured_hair_card");
    a.textures.push(TextureIR {
        name: "hair_alpha".into(), width: 192, height: 192,
        color_space: TextureColorSpace::Srgb, semantic: TextureSemantic::BaseColor,
        rgba8: tex_canvas.rgba, uri: None,
    });
    a.materials.push(MaterialSlotIR {
        name: "hair_card".into(), alpha_mode: AlphaModeIR::Blend, base_color_texture: Some(0),
        ..MaterialSlotIR::default()
    });
    a.geometry.positions = vec![[-0.5, -0.5, 0.0], [0.5, -0.5, 0.0], [0.5, 0.5, 0.0], [-0.5, 0.5, 0.0]];
    a.geometry.normals = vec![[0.0, 0.0, 1.0]; 4];
    a.geometry.uv_channels = vec![vec![[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]]];
    a.geometry.indices = vec![0, 1, 2, 0, 2, 3];
    a.geometry.submeshes.push(SubmeshIR { name: "card".into(), material_index: 0, first_index: 0, index_count: 6, zone_bit: None });
    let (_, rep) = audit_contour_mode(&a, &a.geometry.positions, ContourMode::Organic, 192);
    assert!(rep.passed, "feathered textured card must pass Organic: {}", rep.to_json().to_pretty());

    // Negative control: ruler-straight textured card must fail Organic even with soft feather.
    let straight_tex = build_alpha_dome_canvas(192, 14.0, |_| 0.0);
    a.textures[0].rgba8 = straight_tex.rgba;
    let (_, rep_straight) = audit_contour_mode(&a, &a.geometry.positions, ContourMode::Organic, 192);
    assert!(!rep_straight.passed, "ruler-straight textured card must fail Organic: {}", rep_straight.to_json().to_pretty());
}
