//! Unit tests for [`super::FairnessCage`] and facial loop-pinned Taubin relaxation.

use std::collections::BTreeMap;

use crate::dmath;
use crate::homo::caput::HeadLandmarks;
use crate::homo::forma::caelatura::{scale, sub, D3};
use crate::shape::Shape;

use super::*;

fn make_grid(nx: usize, ny: usize, step: f64) -> (Vec<D3>, Vec<[u32; 3]>) {
    let pos = (0..ny).flat_map(|iy| (0..nx).map(move |ix| [ix as f64 * step, iy as f64 * step, 0.0])).collect();
    let mut tris = Vec::with_capacity((nx - 1) * (ny - 1) * 2);
    for iy in 0..(ny - 1) {
        for ix in 0..(nx - 1) {
            let v00 = (iy * nx + ix) as u32;
            let v01 = ((iy + 1) * nx + ix) as u32;
            tris.push([v00, v00 + 1, v01 + 1]);
            tris.push([v00, v01 + 1, v01]);
        }
    }
    (pos, tris)
}

fn pin_border(cage: &mut FairnessCage, nx: usize, ny: usize, margin: usize) {
    for iy in 0..ny {
        for ix in 0..nx {
            let v = iy * nx + ix;
            let border = ix < margin || ix + margin >= nx || iy < margin || iy + margin >= ny;
            cage.pinned[v] = border;
            cage.weights[v] = if border { 0.0 } else { 1.0 };
        }
    }
}

fn peak_dihedral_deg(pos: &[D3], tris: &[[u32; 3]]) -> f64 {
    let mut edge_normals: BTreeMap<(u32, u32), Vec<D3>> = BTreeMap::new();
    for &t in tris {
        let (ab, ac) = (sub(pos[t[1] as usize], pos[t[0] as usize]), sub(pos[t[2] as usize], pos[t[0] as usize]));
        let n = [ab[1] * ac[2] - ab[2] * ac[1], ab[2] * ac[0] - ab[0] * ac[2], ab[0] * ac[1] - ab[1] * ac[0]];
        let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        if l <= 1e-12 { continue; }
        let un = scale(n, 1.0 / l);
        for (u, v) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            edge_normals.entry((u.min(v), u.max(v))).or_default().push(un);
        }
    }
    edge_normals.values().filter(|ns| ns.len() == 2).fold(0.0f64, |peak, ns| {
        let d = (ns[0][0] * ns[1][0] + ns[0][1] * ns[1][1] + ns[0][2] * ns[1][2]).clamp(-1.0, 1.0);
        peak.max(dmath::acos_f64(d) * (180.0 / dmath::PI))
    })
}

#[test]
fn concave_dimple_fills_smoothly_with_zero_pin_and_y_drift() {
    let (nx, ny, step) = (11usize, 11usize, 0.005);
    let (mut pos, tris) = make_grid(nx, ny, step);
    let (cx, cy, radius) = (5.0 * step, 5.0 * step, 3.2 * step);
    for p in &mut pos {
        let r = ((p[0] - cx) * (p[0] - cx) + (p[1] - cy) * (p[1] - cy)).sqrt();
        if r < radius { p[2] = -0.005 * (1.0 - smootherstep(0.0, radius, r)); }
    }
    let orig = pos.clone();
    let adj = build_adjacency(pos.len(), &tris, None);
    let mut cage = FairnessCage::new(pos.len(), FairnessCageConfig {
        lambda: 0.42, mu: -0.10, passes: 68, lock_x_midline: false, lock_x: true,
        lock_y: true, lock_z: false, preserve_y_range: true, max_disp_m: 0.0055, max_retreat_z_m: None,
    });
    pin_border(&mut cage, nx, ny, 2);
    let before_depth = -orig[5 * nx + 5][2];
    cage.apply(&mut pos, &adj);
    let after_depth = -pos[5 * nx + 5][2];
    assert!(after_depth < 0.25 * before_depth, "expected >75% reduction: before={:.3} mm after={:.3} mm", before_depth * 1e3, after_depth * 1e3);
    for (v, ((p, o), &pin)) in pos.iter().zip(&orig).zip(&cage.pinned).enumerate() {
        assert_eq!(p[1].to_bits(), o[1].to_bits(), "Y drift at v={v}");
        assert_eq!(p[0].to_bits(), o[0].to_bits(), "X drift at v={v}");
        if pin { assert_eq!(p.map(f64::to_bits), o.map(f64::to_bits), "pin drift at v={v}"); }
    }
}

#[test]
fn step_crease_relaxes_dihedral_while_ring_0_and_1_stay_pinned() {
    let (nx, ny, step) = (13usize, 9usize, 0.002);
    let (mut pos, tris) = make_grid(nx, ny, step);
    for iy in 0..ny { for ix in 6..nx { pos[iy * nx + ix][2] = 0.002; } }
    let orig = pos.clone();
    let adj = build_adjacency(pos.len(), &tris, None);
    let mut seed = vec![false; pos.len()];
    for iy in 0..ny {
        seed[iy * nx] = true;
        seed[iy * nx + (nx - 2)] = true;
        seed[iy * nx + (nx - 1)] = true;
    }
    let hops = compute_ring_hops(&adj, &seed, 6);
    let mut cage = FairnessCage::new(pos.len(), FairnessCageConfig {
        lambda: 0.36, mu: -0.28, passes: 20, lock_x_midline: false, lock_x: false,
        lock_y: true, lock_z: false, preserve_y_range: true, max_disp_m: 0.0028, max_retreat_z_m: None,
    });
    for (v, &h) in hops.iter().enumerate() {
        cage.pinned[v] = h <= 1;
        cage.weights[v] = if h <= 1 { 0.0 } else { smootherstep(1.5, 4.0, f64::from(h)) };
    }
    let before_deg = peak_dihedral_deg(&pos, &tris);
    cage.apply(&mut pos, &adj);
    let after_deg = peak_dihedral_deg(&pos, &tris);
    assert!(after_deg < 0.60 * before_deg, "expected sharp dihedral drop: before={before_deg:.2} deg after={after_deg:.2} deg");
    for (v, (&h, (p, o))) in hops.iter().zip(pos.iter().zip(&orig)).enumerate() {
        if h <= 1 { assert_eq!(p.map(f64::to_bits), o.map(f64::to_bits), "ring {h} moved at v={v}"); }
    }
}

#[test]
fn fairness_cage_is_bit_identical_deterministic() {
    let (nx, ny, step) = (11usize, 11usize, 0.004);
    let (mut a, tris) = make_grid(nx, ny, step);
    for iy in 0..ny { for ix in 5..nx { a[iy * nx + ix][2] = -0.003; } }
    let mut b = a.clone();
    let adj = build_adjacency(a.len(), &tris, None);
    let mut cage = FairnessCage::new(a.len(), FairnessCageConfig {
        lambda: 0.38, mu: -0.24, passes: 24, lock_x_midline: true, lock_x: false,
        lock_y: false, lock_z: false, preserve_y_range: true, max_disp_m: 0.0035, max_retreat_z_m: None,
    });
    pin_border(&mut cage, nx, ny, 1);
    cage.apply(&mut a, &adj);
    cage.apply(&mut b, &adj);
    for (vi, (pa, pb)) in a.iter().zip(&b).enumerate() {
        assert_eq!(pa.map(f64::to_bits), pb.map(f64::to_bits), "nondeterminism at v={vi}");
    }
}

#[test]
fn facial_fairness_cages_with_loops_pins_eye_and_nose_loops() {
    let (nx, ny, step) = (9usize, 9usize, 0.004);
    let (pos_d, tris) = make_grid(nx, ny, step);
    let mut positions: Vec<[f32; 3]> = pos_d
        .iter()
        .map(|p| [(p[0] - 0.016) as f32, (p[1] + 1.682) as f32, 0.095])
        .collect();
    positions[4 * nx + 4][2] = 0.091;
    let orig = positions.clone();
    let mut shape = Shape { positions, tris: tris.clone(), ..Shape::default() };
    let mut tri_loops: Vec<Option<String>> = vec![Some("face.forehead".into()); tris.len()];
    tri_loops[0] = Some("face.eye_socket".into());
    tri_loops[tris.len() - 1] = Some("face.brow_ridge".into());
    let points = BTreeMap::from([
        ("head.face.glabella".into(), [0.0, 1.696, 0.095]),
        ("head.face.sellion".into(), [0.0, 1.684, 0.092]),
        ("head.eye_l.inner".into(), [0.017, 1.678, 0.088]),
        ("head.eye_l.outer".into(), [0.045, 1.679, 0.082]),
        ("head.eye_l.lower".into(), [0.031, 1.673, 0.086]),
        ("head.eye_l.upper".into(), [0.031, 1.683, 0.086]),
        ("head.brow_l.peak".into(), [0.036, 1.699, 0.092]),
    ]);
    let lm = HeadLandmarks {
        points, head_origin: [0.0, 1.70, 0.0], vertex: [0.0, 1.82, 0.0], neck_head: [0.0, 1.60, 0.0],
        neck_base_half: [0.06, 0.06], neck_mid_radius: 0.055, neck_bottom_y: 1.56, head_half: [0.075, 0.095],
        head_square: 2.0, eye_radius: 0.012, eye_opening: 0.028, eye_height: 0.010, nose_root: 0.014,
        ear_length: 0.062, ear_breadth: 0.032, ear_protrusion: 0.018, ear_thickness: 0.008, face_scale: 1.0,
    };
    apply_facial_fairness_cages_with_loops(&mut shape, &lm, Some(&tri_loops));
    assert!(shape.positions[4 * nx + 4][2] > orig[4 * nx + 4][2], "glabella dimple should lift");
    for vi in tris[0] {
        assert_eq!(shape.positions[vi as usize], orig[vi as usize], "eye_socket vertex moved");
    }
    for vi in tris[tris.len() - 1] {
        assert_eq!(shape.positions[vi as usize][1], orig[vi as usize][1], "brow_ridge Y moved");
    }
}

#[test]
fn volume_preserving_taubin_keeps_convex_forehead_dome_unshrunk() {
    let (nx, ny, step) = (13usize, 13usize, 0.004);
    let (mut pos, tris) = make_grid(nx, ny, step);
    let (cx, cy) = (6.0 * step, 6.0 * step);
    for p in &mut pos {
        let (dx, dy) = (p[0] - cx, p[1] - cy);
        p[2] = (0.090f64 * 0.090 - dx * dx - dy * dy).max(0.0).sqrt();
    }
    let orig = pos.clone();
    let adj = build_adjacency(pos.len(), &tris, None);
    let mut cage = FairnessCage::new(pos.len(), FairnessCageConfig {
        lambda: 0.36, mu: -0.376, passes: 24, lock_x_midline: false, lock_x: true,
        lock_y: true, lock_z: false, preserve_y_range: true, max_disp_m: 0.0035, max_retreat_z_m: None,
    });
    pin_border(&mut cage, nx, ny, 2);
    cage.apply(&mut pos, &adj);
    let apex_drift_mm = (pos[6 * nx + 6][2] - orig[6 * nx + 6][2]).abs() * 1e3;
    assert!(apex_drift_mm < 0.08, "convex dome shrunk under Taubin: drift={apex_drift_mm:.4} mm");
}
