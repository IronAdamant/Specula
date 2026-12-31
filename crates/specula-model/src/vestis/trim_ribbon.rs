#![forbid(unsafe_code)]

//! Dedicated `10–14 mm` split-seam geometry trim ribbons and boundary-loop fairing/planarization
//! for procedural garments (`DISC-C4`).
//!
//! Eliminates diagonal Gouraud vertex-color saw-tooth bleeding (`Artemis`/`Borin`) by painting the
//! base shell 100% in `base_col` and inserting dedicated `12 mm` split-seam raised welt bands
//! (`trim_col`) with zero shared color-mixing quads, while smoothing & planarizing sleeveless
//! `Tunic` axilla armhole cutouts, V-neck collars, cuffs, and hems.

use std::collections::{BTreeMap, BTreeSet};

use crate::math3::{self, V3};
use crate::shape::Rgba;

use super::{unit_or, GarmentMesh, HumanMetrics, RingVert, WeldedHost};

/// Extracts deterministic simple closed directed boundary loops (`out_deg <= 1` after
/// `sanitize_manifold_selection`) from `selected` triangles on `host`.
pub(super) fn extract_boundary_loops(host: &WeldedHost, selected: &[bool]) -> Vec<Vec<usize>> {
    let mut dir_edges: BTreeSet<(u32, u32)> = BTreeSet::new();
    for (ti, &sel) in selected.iter().enumerate() {
        if sel {
            let t = host.tris[ti];
            dir_edges.insert((t[0], t[1]));
            dir_edges.insert((t[1], t[2]));
            dir_edges.insert((t[2], t[0]));
        }
    }
    let mut next_map: BTreeMap<usize, usize> = BTreeMap::new();
    for &(a, b) in &dir_edges {
        if !dir_edges.contains(&(b, a)) {
            next_map.insert(a as usize, b as usize);
        }
    }
    let mut visited: BTreeSet<usize> = BTreeSet::new();
    let mut loops = Vec::new();
    let keys: Vec<usize> = next_map.keys().copied().collect();
    for start in keys {
        if visited.contains(&start) {
            continue;
        }
        let mut lp = Vec::new();
        let mut cur = start;
        while !visited.contains(&cur) {
            visited.insert(cur);
            lp.push(cur);
            let Some(&nxt) = next_map.get(&cur) else { break };
            cur = nxt;
        }
        if lp.len() >= 4 && cur == start {
            loops.push(lp);
        }
    }
    loops
}

/// Smooths jagged triangulated boundary loops on `host` (especially sleeveless `Tunic` axilla
/// armhole cutouts, V-neck collars, and hems) by tangential curve fairing + best-fit plane
/// alignment while preserving host surface normal support (`zero` skin sink-in).
pub(super) fn smooth_and_planarize_boundaries(
    host: &WeldedHost,
    loops: &[Vec<usize>],
    hm: &HumanMetrics,
    is_sleeveless_upper: bool,
    base_positions: Option<&[V3]>,
) -> Vec<V3> {
    let mut pos: Vec<V3> = base_positions.map_or_else(|| host.positions.clone(), <[V3]>::to_vec);
    let max_shift = 0.016 * hm.scale;
    for lp in loops {
        let m = lp.len();
        if m < 5 {
            continue;
        }
        let mut ctr = [0.0f32; 3];
        let mut x_min = f32::INFINITY;
        let mut x_max = f32::NEG_INFINITY;
        let mut y_mean = 0.0f32;
        for &v in lp {
            let p = pos[v];
            ctr = math3::add(ctr, p);
            x_min = x_min.min(p[0]);
            x_max = x_max.max(p[0]);
            y_mean += p[1];
        }
        let inv_m = 1.0 / m as f32;
        ctr = math3::scale(ctr, inv_m);
        y_mean *= inv_m;

        // Detect lateral sleeveless armhole loops (`all x > +3 cm` or `all x < -3 cm` near shoulder).
        let is_left_armhole = is_sleeveless_upper && x_min > 0.025 * hm.scale && y_mean > hm.spine_y;
        let is_right_armhole = is_sleeveless_upper && x_max < -0.025 * hm.scale && y_mean > hm.spine_y;
        if is_left_armhole || is_right_armhole {
            let (sh, el) = if is_left_armhole {
                (hm.shoulder_l, hm.elbow_l)
            } else {
                (hm.shoulder_r, hm.elbow_r)
            };
            // Smooth oblique axilla-acromion armhole plane perpendicular to the upper-arm emergence axis.
            let sgn = if is_left_armhole { 1.0f32 } else { -1.0f32 };
            let arm_dir = unit_or(math3::sub(el, sh), [sgn * 0.55, -0.83, 0.0]);
            let plane_n = unit_or([sgn * 0.86, arm_dir[1] * 0.32, 0.0], [sgn, 0.0, 0.0]);
            let d_mean: f32 = lp.iter().map(|&v| math3::dot(math3::sub(pos[v], ctr), plane_n)).sum::<f32>() * inv_m;
            for &v in lp {
                let d = math3::dot(math3::sub(pos[v], ctr), plane_n);
                let delta = ((d_mean - d) * 0.82).clamp(-max_shift, max_shift);
                let n = host.normals[v];
                // Project strictly tangent to host skin normal so shifting along armhole never sinks inside skin!
                let step = math3::scale(plane_n, delta);
                let tang_step = math3::sub(step, math3::scale(n, math3::dot(step, n).min(0.0)));
                pos[v] = math3::add(pos[v], tang_step);
            }
        }

        // 4-iteration surface-tangent boundary curve fairing (eliminates diagonal quad zig-zags
        // on collars, V-necks, sleeveless armholes, hems, and cuffs).
        for _ in 0..4 {
            let prev_pts: Vec<V3> = lp.iter().map(|&v| pos[v]).collect();
            for (k, &v) in lp.iter().enumerate() {
                let p_prev = prev_pts[(k + m - 1) % m];
                let p_cur = prev_pts[k];
                let p_next = prev_pts[(k + 1) % m];
                let mid = math3::scale(math3::add(p_prev, p_next), 0.5);
                let raw_step = math3::scale(math3::sub(mid, p_cur), 0.46);
                let n = host.normals[v];
                // Keep full tangential fairing + outward-only normal component (`zero` inward shrinkage!).
                let n_dot = math3::dot(raw_step, n);
                let safe_step = if n_dot < 0.0 {
                    math3::sub(raw_step, math3::scale(n, n_dot))
                } else {
                    raw_step
                };
                let tot = math3::sub(math3::add(p_cur, safe_step), host.positions[v]);
                let tl = math3::length(tot);
                pos[v] = if tl > max_shift {
                    math3::add(host.positions[v], math3::scale(tot, max_shift / tl))
                } else {
                    math3::add(p_cur, safe_step)
                };
            }
        }
    }
    pos
}

/// Emits dedicated watertight `10–14 mm` (`trim_width_m`) split-seam trim ribbons along every
/// closed boundary loop of a fitted garment shell (`Tunic`, `Shirt`, `Jacket`, `Trousers`, `Gloves`).
///
/// Every vertex of the trim ribbon carries `trim_col` while the host shell carries `base_col`,
/// producing a 100% hard anti-aliased color boundary with zero diagonal Gouraud saw-tooth bleed.
#[allow(clippy::too_many_arguments)]
pub(super) fn emit_fitted_boundary_trim_ribbons(
    out: &mut GarmentMesh,
    host: &WeldedHost,
    selected: &[bool],
    loops: &[Vec<usize>],
    pos_override: &[V3],
    ease_thick_fn: &dyn Fn(usize) -> (f32, f32),
    trim_col: Rgba,
    trim_width_m: f32,
) {
    // Build selected-triangle centroids touching each boundary edge to verify inward tangent direction.
    let mut edge_tri: BTreeMap<(usize, usize), usize> = BTreeMap::new();
    for (ti, &sel) in selected.iter().enumerate() {
        if sel {
            let [a, b, c] = host.tris[ti].map(|x| x as usize);
            edge_tri.insert((a, b), ti);
            edge_tri.insert((b, c), ti);
            edge_tri.insert((c, a), ti);
        }
    }
    let welt_gap = 0.00032_f32;
    let welt_thick = (trim_width_m * 0.055).clamp(0.00055, 0.00095);
    let in_col = [trim_col[0] * 0.78, trim_col[1] * 0.78, trim_col[2] * 0.78, 1.0];

    for lp in loops {
        let m = lp.len();
        if m < 4 {
            continue;
        }
        let inv_m = 1.0 / m as f32;
        let ctr = lp.iter().fold([0.0f32; 3], |acc, &v| math3::add(acc, pos_override[v]));
        let ctr = math3::scale(ctr, inv_m);
        let mean_rad = lp
            .iter()
            .map(|&v| math3::length(math3::sub(pos_override[v], ctr)))
            .sum::<f32>()
            * inv_m;
        let loop_trim_w = trim_width_m.min((mean_rad * 0.34).max(0.0035));

        // Compute oriented inward surface tangent `in_dir[k]` at each loop vertex `k`, then smooth.
        let mut raw_in = Vec::with_capacity(m);
        for k in 0..m {
            let vp = lp[(k + m - 1) % m];
            let vc = lp[k];
            let vn = lp[(k + 1) % m];
            let n = host.normals[vc];
            let tau = unit_or(math3::sub(pos_override[vn], pos_override[vp]), [1.0, 0.0, 0.0]);
            // For CCW outward triangles with boundary edge `vc -> vn`, `n × tau` points INWARD into the shell!
            let mut inward = unit_or(math3::cross(n, tau), [0.0, 1.0, 0.0]);
            if let Some(&ti) = edge_tri.get(&(vc, vn)).or_else(|| edge_tri.get(&(vp, vc))) {
                let t = host.tris[ti];
                let tc = math3::scale(
                    math3::add(
                        math3::add(pos_override[t[0] as usize], pos_override[t[1] as usize]),
                        pos_override[t[2] as usize],
                    ),
                    1.0 / 3.0,
                );
                let to_tri = math3::sub(tc, pos_override[vc]);
                if math3::dot(inward, to_tri) < 0.0 {
                    inward = math3::scale(inward, -1.0);
                }
            }
            raw_in.push(inward);
        }

        let mut oring_edge = Vec::with_capacity(m);
        let mut iring_edge = Vec::with_capacity(m);
        let mut oring_in = Vec::with_capacity(m);
        let mut iring_in = Vec::with_capacity(m);
        for k in 0..m {
            let vc = lp[k];
            let n = host.normals[vc];
            let avg_in = math3::add(
                math3::scale(raw_in[k], 0.5),
                math3::scale(math3::add(raw_in[(k + m - 1) % m], raw_in[(k + 1) % m]), 0.25),
            );
            let ortho_in = unit_or(math3::sub(avg_in, math3::scale(n, math3::dot(avg_in, n))), raw_in[k]);
            let (ease, thick) = ease_thick_fn(vc);
            let p_base = pos_override[vc];
            // Seat ribbon cleanly above `p_shell_out` (`ease + 1.12 * thick`) by `welt_gap = 0.32 mm`
            // (`32x` `Shape::weld(1e-5)`) so closed manifold shells never weld-collide across `10 µm`!
            let shell_top = ease + thick * 1.12 + welt_gap;
            let p_edge_in = math3::add(p_base, math3::scale(n, shell_top));
            let p_edge_out = math3::add(p_base, math3::scale(n, shell_top + welt_thick));
            let p_step = math3::add(p_base, math3::scale(ortho_in, loop_trim_w));
            let curv_lift = (loop_trim_w * loop_trim_w * 3.5).min(0.0009);
            let p_in_in = math3::add(p_step, math3::scale(n, shell_top + curv_lift));
            let p_in_out = math3::add(p_step, math3::scale(n, shell_top + welt_thick + curv_lift));
            let (j, w) = (host.joints[vc], host.weights[vc]);
            oring_edge.push((p_edge_out, trim_col, j, w));
            iring_edge.push((p_edge_in, in_col, j, w));
            oring_in.push((p_in_out, trim_col, j, w));
            iring_in.push((p_in_in, in_col, j, w));
        }
        out.add_solidified_ring_shell(&[oring_edge, oring_in], &[iring_edge, iring_in]);
    }
}

/// Inserts `10–14 mm` (`trim_w`) split-seam raised welt trim bands at the bottom (`r = 0`) and/or
/// top (`r = last`) of a ring shell (`outer_rings` / `inner_rings`) so `trim_col` and `base_col`
/// transition across a `< 0.4 mm` fabric piping bevel instead of bleeding diagonally across wide quads.
pub(super) fn apply_ring_split_trim(
    outer: &mut Vec<Vec<RingVert>>,
    inner: &mut Vec<Vec<RingVert>>,
    trim_col: Rgba,
    trim_w: f32,
    trim_bottom: bool,
    trim_top: bool,
) {
    apply_row_split_trim(outer, inner, trim_col, trim_w, trim_bottom, trim_top);
}

/// Inserts `10–14 mm` (`trim_w`) split-seam raised welt trim bands at the first (`r = 0`) and/or
/// last (`r = rows - 1`) row of a solidified grid patch (`cloak`, `pauldron`, `loincloth` aprons).
pub(super) fn apply_grid_split_trim(
    outer: &mut Vec<Vec<RingVert>>,
    inner: &mut Vec<Vec<RingVert>>,
    trim_col: Rgba,
    trim_w: f32,
    trim_first: bool,
    trim_last: bool,
) {
    apply_row_split_trim(outer, inner, trim_col, trim_w, trim_first, trim_last);
}

fn apply_row_split_trim(
    outer: &mut Vec<Vec<RingVert>>,
    inner: &mut Vec<Vec<RingVert>>,
    trim_col: Rgba,
    trim_w: f32,
    trim_start: bool,
    trim_end: bool,
) {
    if outer.len() < 2 || outer.len() != inner.len() || outer[0].is_empty() {
        return;
    }
    let welt = (trim_w * 0.035).clamp(0.0003, 0.0006);
    let in_trim = [trim_col[0] * 0.75, trim_col[1] * 0.75, trim_col[2] * 0.75, 1.0];

    type RowPair = (Vec<RingVert>, Vec<RingVert>);
    let interp_pair = |r_edge_o: &[RingVert], r_next_o: &[RingVert], r_edge_i: &[RingVert], r_next_i: &[RingVert]| -> [RowPair; 3] {
        let cols = r_edge_o.len();
        let (mut r0_o, mut r0_i) = (Vec::with_capacity(cols), Vec::with_capacity(cols));
        let (mut r1_o, mut r1_i) = (Vec::with_capacity(cols), Vec::with_capacity(cols));
        let (mut r2_o, mut r2_i) = (Vec::with_capacity(cols), Vec::with_capacity(cols));
        for c in 0..cols {
            let (po0, _, j0, w0) = r_edge_o[c];
            let (po1, co1, _, _) = r_next_o[c];
            let (pi0, _, _, _) = r_edge_i[c];
            let (pi1, ci1, _, _) = r_next_i[c];
            let seg = math3::length(math3::sub(po1, po0)).min(math3::length(math3::sub(pi1, pi0))).max(1e-4);
            let f1 = (trim_w / seg).clamp(0.10, 0.58);
            let f2 = (f1 + (0.0009 / seg).max(0.08)).min(0.84);
            let n0 = unit_or(math3::sub(po0, pi0), [0.0, 0.0, 1.0]);
            let po_m1 = math3::lerp(po0, po1, f1);
            let pi_m1 = math3::lerp(pi0, pi1, f1);
            let n1 = unit_or(math3::sub(po_m1, pi_m1), n0);
            r0_o.push((math3::add(po0, math3::scale(n0, welt)), trim_col, j0, w0));
            r0_i.push((pi0, in_trim, j0, w0));
            r1_o.push((math3::add(po_m1, math3::scale(n1, welt)), trim_col, j0, w0));
            r1_i.push((pi_m1, in_trim, j0, w0));
            r2_o.push((math3::lerp(po0, po1, f2), co1, j0, w0));
            r2_i.push((math3::lerp(pi0, pi1, f2), ci1, j0, w0));
        }
        [(r0_o, r0_i), (r1_o, r1_i), (r2_o, r2_i)]
    };

    if trim_start {
        let [(r0_o, r0_i), (r1_o, r1_i), (r2_o, r2_i)] = interp_pair(&outer[0], &outer[1], &inner[0], &inner[1]);
        outer[0] = r0_o;
        inner[0] = r0_i;
        outer.insert(1, r1_o);
        inner.insert(1, r1_i);
        outer.insert(2, r2_o);
        inner.insert(2, r2_i);
    }
    if trim_end {
        let last = outer.len() - 1;
        let [(r_ed_o, r_ed_i), (r_tr_o, r_tr_i), (r_in_o, r_in_i)] =
            interp_pair(&outer[last], &outer[last - 1], &inner[last], &inner[last - 1]);
        outer[last] = r_in_o;
        inner[last] = r_in_i;
        outer.push(r_tr_o);
        inner.push(r_tr_i);
        outer.push(r_ed_o);
        inner.push(r_ed_i);
    }
}
