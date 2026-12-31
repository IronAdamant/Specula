//! Limb ring quad-strip connectors, pure-quad `1 -> 3` / `3 -> 1` transitions, perimeter
//! normalization, and canonical 15-row torso loop classification.

use super::super::*;

/// Classifies a torso grid quad `(r, c)` (`r in 0..(TORSO_ROWS - 1)`, `c in 0..10`) into its
/// canonical anatomical torso loop name.
pub(super) fn torso_grid_loop(r: usize, c: usize) -> &'static str {
    match r {
        11..=13 => "torso.trapezius",
        10 => {
            if c == 4 || c == 5 {
                "torso.deltoid"
            } else {
                "torso.trapezius"
            }
        }
        7..=9 => {
            if c < 4 {
                "torso.pectoral"
            } else {
                "torso.scapula"
            }
        }
        6 => {
            if c <= 4 {
                "torso.pectoral"
            } else {
                "torso.latissimus"
            }
        }
        5 => {
            if c <= 4 {
                "torso.abdomen"
            } else {
                "torso.latissimus"
            }
        }
        3..=4 => {
            if c <= 5 {
                "torso.abdomen"
            } else {
                "torso.lumbar"
            }
        }
        _ => {
            if c <= 4 {
                "torso.abdomen"
            } else {
                "torso.glute"
            }
        }
    }
}

/// Emits a quad strip connecting two closed `N`-vertex limb rings with a clean longitudinal UV seam
/// placed strictly at vertex index `seam_k` (`u ∈ [u0, u1]`, `v` from `v_prev` to `v_cur`).
#[allow(clippy::too_many_arguments)]
pub(in super::super) fn push_limb_strip<const N: usize>(
    mesh: &mut BodyQuadMesh,
    prev: [usize; N],
    cur: [usize; N],
    seam_k: usize,
    u0: f64,
    u1: f64,
    v_prev: f64,
    v_cur: f64,
    loop_id: u16,
) {
    let inv = 1.0 / N as f64;
    for k in 0..N {
        let kn = (k + 1) % N;
        let idx0 = (k + N - seam_k) % N;
        let t0 = idx0 as f64 * inv;
        let t1 = (idx0 + 1) as f64 * inv;
        let ua = u0 + (u1 - u0) * t0;
        let ub = u0 + (u1 - u0) * t1;
        mesh.push_quad_uv([prev[k], prev[kn], cur[kn], cur[k]], [[ua, v_prev], [ub, v_prev], [ub, v_cur], [ua, v_cur]], loop_id);
    }
}

/// Connects a closed `N`-vertex ring `prev` to a larger closed `M`-vertex ring `cur`
/// (`M = N + 2 * splits.len()`) via disjoint pure-quad `1 -> 3` edge splits at the edge indices in
/// `splits`, preserving outward CCW winding and guaranteeing `max quad valence <= 5`.
#[allow(clippy::too_many_arguments)]
pub(in super::super) fn push_ring_expand(
    mesh: &mut BodyQuadMesh,
    prev: &[usize],
    cur: &[usize],
    splits: &[usize],
    u0: f64,
    u1: f64,
    v_prev: f64,
    v_cur: f64,
    loop_for_edge: impl Fn(usize) -> u16,
) {
    let n = prev.len();
    let m = cur.len();
    debug_assert_eq!(m, n + 2 * splits.len());
    let inv_n = 1.0 / n as f64;
    let inv_m = 1.0 / m as f64;
    let v_mid = 0.5 * (v_prev + v_cur);
    let mut ci = 0usize;
    for k in 0..n {
        let kn = (k + 1) % n;
        let ua0 = u0 + (u1 - u0) * (k as f64 * inv_n);
        let ua1 = u0 + (u1 - u0) * ((k + 1) as f64 * inv_n);
        let lp = loop_for_edge(k);
        if !splits.contains(&k) {
            let c0 = ci;
            let c1 = (ci + 1) % m;
            let ub0 = u0 + (u1 - u0) * (ci as f64 * inv_m);
            let ub1 = u0 + (u1 - u0) * ((ci + 1) as f64 * inv_m);
            mesh.push_quad_uv([prev[k], prev[kn], cur[c1], cur[c0]], [[ua0, v_prev], [ua1, v_prev], [ub1, v_cur], [ub0, v_cur]], lp);
            ci += 1;
        } else {
            let b0 = prev[k];
            let b1 = prev[kn];
            let t0 = cur[ci];
            let t1 = cur[(ci + 1) % m];
            let t2 = cur[(ci + 2) % m];
            let t3 = cur[(ci + 3) % m];
            let ub = |off: usize| u0 + (u1 - u0) * ((ci + off) as f64 * inv_m);
            let mk = |mesh: &mut BodyQuadMesh, tv: usize, bt: f64, u_mid: f64| -> usize {
                let vb0 = mesh.verts[b0].clone();
                let vb1 = mesh.verts[b1].clone();
                let vt = mesh.verts[tv].clone();
                let pos = lerp3(lerp3(vb0.pos, vb1.pos, bt), vt.pos, 0.50);
                let mut w = [0.0f64; BONE_COUNT];
                for j in 0..BONE_COUNT {
                    w[j] = 0.5 * (vb0.weights[j] + (vb1.weights[j] - vb0.weights[j]) * bt + vt.weights[j]);
                }
                let col = [0, 1, 2, 3].map(|j| 0.5 * (vb0.color[j] + (vb1.color[j] - vb0.color[j]) * bt as f32 + vt.color[j]));
                mesh.push_vert(BVert { pos, color: col, weights: w, uv: [u_mid, v_mid], on_midline: false })
            };
            let uq1 = 0.5 * (ua0 + (ua1 - ua0) * 0.30 + ub(1));
            let uq2 = 0.5 * (ua0 + (ua1 - ua0) * 0.70 + ub(2));
            let q1 = mk(mesh, t1, 0.30, uq1);
            let q2 = mk(mesh, t2, 0.70, uq2);
            mesh.push_quad_uv([b0, b1, q2, q1], [[ua0, v_prev], [ua1, v_prev], [uq2, v_mid], [uq1, v_mid]], lp);
            mesh.push_quad_uv([b0, q1, t1, t0], [[ua0, v_prev], [uq1, v_mid], [ub(1), v_cur], [ub(0), v_cur]], lp);
            mesh.push_quad_uv([q1, q2, t2, t1], [[uq1, v_mid], [uq2, v_mid], [ub(2), v_cur], [ub(1), v_cur]], lp);
            mesh.push_quad_uv([q2, b1, t3, t2], [[uq2, v_mid], [ua1, v_prev], [ub(3), v_cur], [ub(2), v_cur]], lp);
            ci += 3;
        }
    }
    debug_assert_eq!(ci, m);
}

/// Connects a closed `M`-vertex ring `prev` to a smaller closed `N`-vertex ring `cur`
/// (`M = N + 2 * collapses.len()`) via disjoint pure-quad `3 -> 1` edge collapses starting at the
/// edge indices in `collapses` (on `prev`), preserving outward CCW winding and `max quad valence <= 5`.
#[allow(clippy::too_many_arguments)]
pub(in super::super) fn push_ring_reduce(
    mesh: &mut BodyQuadMesh,
    prev: &[usize],
    cur: &[usize],
    collapses: &[usize],
    u0: f64,
    u1: f64,
    v_prev: f64,
    v_cur: f64,
    loop_for_edge: impl Fn(usize) -> u16,
) {
    let m = prev.len();
    let n = cur.len();
    debug_assert_eq!(m, n + 2 * collapses.len());
    let inv_m = 1.0 / m as f64;
    let inv_n = 1.0 / n as f64;
    let v_mid = 0.5 * (v_prev + v_cur);
    let mut pi = 0usize;
    let mut ci = 0usize;
    while pi < m {
        let lp = loop_for_edge(ci);
        if !collapses.contains(&pi) {
            let p0 = prev[pi];
            let p1 = prev[(pi + 1) % m];
            let c0 = cur[ci];
            let c1 = cur[(ci + 1) % n];
            let ua0 = u0 + (u1 - u0) * (pi as f64 * inv_m);
            let ua1 = u0 + (u1 - u0) * ((pi + 1) as f64 * inv_m);
            let ub0 = u0 + (u1 - u0) * (ci as f64 * inv_n);
            let ub1 = u0 + (u1 - u0) * ((ci + 1) as f64 * inv_n);
            mesh.push_quad_uv([p0, p1, c1, c0], [[ua0, v_prev], [ua1, v_prev], [ub1, v_cur], [ub0, v_cur]], lp);
            pi += 1;
            ci += 1;
        } else {
            let p0 = prev[pi];
            let p1 = prev[(pi + 1) % m];
            let p2 = prev[(pi + 2) % m];
            let p3 = prev[(pi + 3) % m];
            let c0 = cur[ci];
            let c1 = cur[(ci + 1) % n];
            let ua = |off: usize| u0 + (u1 - u0) * ((pi + off) as f64 * inv_m);
            let ub0 = u0 + (u1 - u0) * (ci as f64 * inv_n);
            let ub1 = u0 + (u1 - u0) * ((ci + 1) as f64 * inv_n);
            let mk = |mesh: &mut BodyQuadMesh, pv: usize, ct: f64, u_mid: f64| -> usize {
                let vp = mesh.verts[pv].clone();
                let vc0 = mesh.verts[c0].clone();
                let vc1 = mesh.verts[c1].clone();
                let pos = lerp3(vp.pos, lerp3(vc0.pos, vc1.pos, ct), 0.50);
                let mut w = [0.0f64; BONE_COUNT];
                for j in 0..BONE_COUNT {
                    w[j] = 0.5 * (vp.weights[j] + vc0.weights[j] + (vc1.weights[j] - vc0.weights[j]) * ct);
                }
                let col = [0, 1, 2, 3].map(|j| 0.5 * (vp.color[j] + vc0.color[j] + (vc1.color[j] - vc0.color[j]) * ct as f32));
                mesh.push_vert(BVert { pos, color: col, weights: w, uv: [u_mid, v_mid], on_midline: false })
            };
            let uq1 = 0.5 * (ua(1) + ub0 + (ub1 - ub0) * 0.30);
            let uq2 = 0.5 * (ua(2) + ub0 + (ub1 - ub0) * 0.70);
            let q1 = mk(mesh, p1, 0.30, uq1);
            let q2 = mk(mesh, p2, 0.70, uq2);
            mesh.push_quad_uv([p0, p1, q1, c0], [[ua(0), v_prev], [ua(1), v_prev], [uq1, v_mid], [ub0, v_cur]], lp);
            mesh.push_quad_uv([p1, p2, q2, q1], [[ua(1), v_prev], [ua(2), v_prev], [uq2, v_mid], [uq1, v_mid]], lp);
            mesh.push_quad_uv([p2, p3, c1, q2], [[ua(2), v_prev], [ua(3), v_prev], [ub1, v_cur], [uq2, v_mid]], lp);
            mesh.push_quad_uv([c0, q1, q2, c1], [[ub0, v_cur], [uq1, v_mid], [uq2, v_mid], [ub1, v_cur]], lp);
            pi += 3;
            ci += 1;
        }
    }
    debug_assert_eq!(ci, n);
}

/// Scales a closed 2D ring of local `(dx, dz)` offsets so its polygon perimeter matches the
/// unshaped base ellipse perimeter (guaranteeing anatomical musculature contours never distort
/// measured ANSUR II limb girths).
pub(in super::super) fn normalize_ring_perimeter<const N: usize>(base: &[[f64; 2]; N], shaped: &mut [[f64; 2]; N]) {
    let ring_perim = |pts: &[[f64; 2]; N]| -> f64 {
        let mut p = 0.0;
        for i in 0..N {
            let j = (i + 1) % N;
            let dx = pts[j][0] - pts[i][0];
            let dz = pts[j][1] - pts[i][1];
            p += (dx * dx + dz * dz).sqrt();
        }
        p
    };
    let p_base = ring_perim(base);
    let p_shaped = ring_perim(shaped);
    if p_base > 1e-9 && p_shaped > 1e-9 {
        let k = p_base / p_shaped;
        for pt in shaped.iter_mut() {
            pt[0] *= k;
            pt[1] *= k;
        }
    }
}
