//! The 9 strand measures S1-S9 (FORM_MEND_PILUS_VESTIGIUM P.11.3):
//! - S1 where it grows (distinct root density per cm^2 of skin area, 95% patch outline)
//! - S2 lift (root chord at min(2 mm, L/5) against surface normal)
//! - S3 lie (mirror-symmetric angle from surface down `g`, midline group, `"level"` mark)
//! - S4 length (arc length, mm)
//! - S5 stand-off (surface distance at 1/4, 1/2, tip, max + cell facet sag)
//! - S6 straightness, total turn, and curl (Jacobi 3x3 tangent-covariance axis, signed winding,
//!   least-squares circle diameter over the middle half)
//! - S7 taper (root, mid, tip radii + artist's constant detection)
//! - S8 strays paired on the same distinct root (lift, lie, length diffs)
//! - S9 6 nearest distinct combed roots (tip/root ratio vs normal-extruded curvature ratio,
//!   half-plane edge-strand detection)

use std::collections::BTreeMap;
use std::f64::consts::PI;

use specula_core::dmath;

use super::super::caput::textura::{add, cross, dist, dot, scale, sub, V3};
use super::{
    vlen, vnorm, Frame, ScalpMesh, Strand, DISTINCT_ROOT_EPS_M, LEVEL_SIN_MIN, MAX_ROOT_DIST_M,
    MIDLINE_EPS_M, ROOT_CHORD_MAX_M, STRAY_ROOT_DIST_M,
};

/// Descriptive summary statistics (count, mean, SD, 5th and 95th percentiles).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stats {
    pub count: usize,
    pub mean: f64,
    pub sd: f64,
    pub p05: f64,
    pub p95: f64,
}

impl Stats {
    pub fn of(values: &[f64]) -> Self {
        if values.is_empty() {
            return Self::default();
        }
        let mut s = values.to_vec();
        s.sort_by(f64::total_cmp);
        let n = s.len() as f64;
        let mean = s.iter().sum::<f64>() / n;
        let var = s.iter().map(|v| (v - mean) * (v - mean)).sum::<f64>() / n;
        let pct = |q: f64| -> f64 {
            let pos = q * (s.len() - 1) as f64;
            let lo = dmath::floor_f64(pos) as usize;
            let hi = (lo + 1).min(s.len() - 1);
            let t = pos - lo as f64;
            s[lo] * (1.0 - t) + s[hi] * t
        };
        Self { count: s.len(), mean, sd: var.sqrt(), p05: pct(0.05), p95: pct(0.95) }
    }
}

/// S6 curl reading when a strand winds > 1 full turn around a well-defined tangent axis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CurlMeasure {
    pub axis: V3,
    pub winding_turns: f64,
    pub diameter_mm: f64,
}

/// S9 neighbour reading for a combed strand against its 6 nearest distinct roots.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NeighbourMeasure {
    pub mean_root_mm: f64,
    pub mean_tip_mm: f64,
    pub tip_over_root: f64,
    pub normal_ratio: f64,
    pub is_edge: bool,
}

/// Per-strand measurements (S2-S9).
#[derive(Clone, Debug, PartialEq)]
pub struct StrandMeasure {
    pub strand_id: usize,
    pub group: String,
    pub face: usize,
    pub root: V3,
    pub normal: V3,
    pub root_dist_mm: f64,
    pub distinct_root_id: usize,
    pub length_mm: f64,
    pub first_seg_mm: f64,
    pub lift_deg: f64,
    pub lie_deg: Option<f64>,
    pub on_midline: bool,
    pub is_level: bool,
    pub h_quarter_mm: f64,
    pub h_half_mm: f64,
    pub h_tip_mm: f64,
    pub h_max_mm: f64,
    pub sag_mm: f64,
    pub chord_over_length: f64,
    pub total_turn_deg: f64,
    pub curl: Option<CurlMeasure>,
    pub r_root_mm: f64,
    pub r_mid_mm: f64,
    pub r_tip_mm: f64,
    pub neighbours: Option<NeighbourMeasure>,
}

/// Per-face cell summary (S1 & S5).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CellMeasure {
    pub face: usize,
    pub area_cm2: f64,
    pub distinct_roots: usize,
    pub density_per_cm2: f64,
    pub rel_density: f64,
    pub in_outline_95: bool,
    pub stand_off_mm: f64,
    pub sag_mm: f64,
}

/// S8 paired stray-vs-combed difference on a shared root.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StrayDiff {
    pub stray_id: usize,
    pub combed_id: usize,
    pub face: usize,
    pub dlift_deg: f64,
    pub dlie_deg: Option<f64>,
    pub dlength_mm: f64,
}

/// Per-group summary across S1-S9 and filtered counts.
#[derive(Clone, Debug, PartialEq)]
pub struct GroupSummary {
    pub total_strands: usize,
    pub valid_strands: usize,
    pub one_point_count: usize,
    pub off_mesh_count: usize,
    pub stray_root_count: usize,
    pub stray_root_places: Vec<(usize, V3)>,
    pub distinct_roots: usize,
    pub duplicate_root_count: usize,
    pub midline_count: usize,
    pub level_count: usize,
    pub outline_95_cells: usize,
    pub taper_artist_constant: bool,
    pub lift: Stats,
    pub lie: Stats,
    pub midline_lie: Stats,
    pub length: Stats,
    pub h_max: Stats,
    pub total_turn: Stats,
    pub curl_count: usize,
    pub edge_strand_count: usize,
    pub cells: Vec<CellMeasure>,
    pub stray_pairs: Vec<StrayDiff>,
    pub unpaired_strays: usize,
}

/// Full report produced by [`analyze`].
#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    pub strands: Vec<StrandMeasure>,
    pub groups: BTreeMap<String, GroupSummary>,
}

/// Detects whether a group name denotes a stray group and returns its base combed group name.
fn stray_base_group(group: &str) -> Option<String> {
    for suffix in ["_strays", "_stray", "-strays", "-stray", " strays", " stray"] {
        if let Some(prefix) = group.strip_suffix(suffix) {
            if !prefix.is_empty() {
                return Some(prefix.to_owned());
            }
        }
    }
    None
}

/// Clusters 3D root positions within `DISTINCT_ROOT_EPS_M` deterministically via a `BTreeMap` grid.
/// Returns `(distinct_positions, cluster_id_per_item)`.
fn cluster_roots(roots: &[V3]) -> (Vec<V3>, Vec<usize>) {
    let cell = DISTINCT_ROOT_EPS_M;
    let key_of = |p: V3| -> [i64; 3] { [0, 1, 2].map(|k| dmath::floor_f64(p[k] / cell) as i64) };
    let mut grid: BTreeMap<[i64; 3], Vec<usize>> = BTreeMap::new();
    let mut distinct: Vec<V3> = Vec::new();
    let mut ids = Vec::with_capacity(roots.len());

    for &p in roots {
        let kc = key_of(p);
        let mut found = None;
        'search: for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    if let Some(bucket) = grid.get(&[kc[0] + dx, kc[1] + dy, kc[2] + dz]) {
                        for &cid in bucket {
                            if dist(p, distinct[cid]) <= DISTINCT_ROOT_EPS_M {
                                found = Some(cid);
                                break 'search;
                            }
                        }
                    }
                }
            }
        }
        let cid = match found {
            Some(c) => c,
            None => {
                let c = distinct.len();
                distinct.push(p);
                grid.entry(kc).or_default().push(c);
                c
            }
        };
        ids.push(cid);
    }
    (distinct, ids)
}

/// Finds the 6th nearest distinct root distance for each distinct root (`None` if `< 7` distinct roots).
fn sixth_nearest_dists(distinct: &[V3]) -> Vec<Option<f64>> {
    let n = distinct.len();
    if n < 7 {
        return vec![None; n];
    }
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let mut top6 = [f64::MAX; 6];
        for (j, &pj) in distinct.iter().enumerate() {
            if i == j {
                continue;
            }
            let d = dist(distinct[i], pj);
            if d < top6[5] {
                top6[5] = d;
                let mut k = 5;
                while k > 0 && top6[k] < top6[k - 1] {
                    top6.swap(k, k - 1);
                    k -= 1;
                }
            }
        }
        out.push(Some(top6[5]));
    }
    out
}

/// Interpolates a point along polyline `pts` at arc length `s_target` (clamped to `[0, L]`).
fn point_at_arc(pts: &[V3], seg_lens: &[f64], s_target: f64) -> V3 {
    let mut acc = 0.0;
    for (i, &sl) in seg_lens.iter().enumerate() {
        if acc + sl >= s_target && sl > 0.0 {
            let t = ((s_target - acc) / sl).clamp(0.0, 1.0);
            return add(pts[i], scale(sub(pts[i + 1], pts[i]), t));
        }
        acc += sl;
    }
    *pts.last().expect("non-empty polyline")
}

/// Interpolates a scalar array along polyline cumulative arc lengths `cum_s` at `s_target`.
fn scalar_at_arc(vals: &[f64], cum_s: &[f64], s_target: f64) -> f64 {
    if vals.len() == 1 {
        return vals[0];
    }
    for i in 0..vals.len() - 1 {
        if cum_s[i + 1] >= s_target {
            let ds = cum_s[i + 1] - cum_s[i];
            if ds <= 1e-15 {
                return vals[i];
            }
            let t = ((s_target - cum_s[i]) / ds).clamp(0.0, 1.0);
            return vals[i] * (1.0 - t) + vals[i + 1] * t;
        }
    }
    *vals.last().expect("non-empty values")
}

/// Deterministic Jacobi eigensolver for a 3x3 real symmetric matrix.
/// Returns `[(eigenvalue, unit_eigenvector); 3]` sorted in ascending order of eigenvalue.
fn symmetric_eigen_3x3(mut a: [[f64; 3]; 3]) -> [(f64, V3); 3] {
    let mut v = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for _ in 0..32 {
        let mut best = (0usize, 1usize, a[0][1].abs());
        for (p, q) in [(0, 2), (1, 2)] {
            if a[p][q].abs() > best.2 {
                best = (p, q, a[p][q].abs());
            }
        }
        if best.2 < 1e-15 {
            break;
        }
        let (p, q) = (best.0, best.1);
        let apq = a[p][q];
        let tau = (a[q][q] - a[p][p]) / (2.0 * apq);
        let t = if tau >= 0.0 { 1.0 / (tau + (1.0 + tau * tau).sqrt()) } else { -1.0 / (-tau + (1.0 + tau * tau).sqrt()) };
        let c = 1.0 / (1.0 + t * t).sqrt();
        let s = t * c;

        let (app, aqq) = (a[p][p], a[q][q]);
        a[p][p] = app - t * apq;
        a[q][q] = aqq + t * apq;
        a[p][q] = 0.0;
        a[q][p] = 0.0;
        for r in 0..3 {
            if r != p && r != q {
                let (arp, arq) = (a[r][p], a[r][q]);
                a[r][p] = c * arp - s * arq;
                a[p][r] = a[r][p];
                a[r][q] = s * arp + c * arq;
                a[q][r] = a[r][q];
            }
        }
        for row in &mut v {
            let (vp, vq) = (row[p], row[q]);
            row[p] = c * vp - s * vq;
            row[q] = s * vp + c * vq;
        }
    }
    let mut pairs = [
        (a[0][0], [v[0][0], v[1][0], v[2][0]]),
        (a[1][1], [v[0][1], v[1][1], v[2][1]]),
        (a[2][2], [v[0][2], v[1][2], v[2][2]]),
    ];
    pairs.sort_by(|x, y| x.0.total_cmp(&y.0));
    pairs
}

/// Solves a 3x3 linear system `M * x = b` via Gaussian elimination with partial pivoting.
fn solve_3x3(mut m: [[f64; 3]; 3], mut b: [f64; 3]) -> Option<[f64; 3]> {
    for col in 0..3 {
        let mut piv = col;
        for row in (col + 1)..3 {
            if m[row][col].abs() > m[piv][col].abs() {
                piv = row;
            }
        }
        if m[piv][col].abs() < 1e-18 {
            return None;
        }
        if piv != col {
            m.swap(col, piv);
            b.swap(col, piv);
        }
        let diag = m[col][col];
        for row in (col + 1)..3 {
            let f = m[row][col] / diag;
            for k in col..3 {
                m[row][k] -= f * m[col][k];
            }
            b[row] -= f * b[col];
        }
    }
    let mut x = [0.0; 3];
    for row in (0..3).rev() {
        let mut rhs = b[row];
        for k in (row + 1)..3 {
            rhs -= m[row][k] * x[k];
        }
        x[row] = rhs / m[row][row];
    }
    Some(x)
}

/// Fits a least-squares circle (Kasa algebraic fit) to 2D points and returns its diameter.
fn circle_diameter_2d(pts: &[[f64; 2]]) -> Option<f64> {
    if pts.len() < 3 {
        return None;
    }
    let n = pts.len() as f64;
    let mx = pts.iter().map(|p| p[0]).sum::<f64>() / n;
    let my = pts.iter().map(|p| p[1]).sum::<f64>() / n;
    let (mut sxx, mut sxy, mut syy, mut sx, mut sy) = (0.0, 0.0, 0.0, 0.0, 0.0);
    let (mut sxr, mut syr, mut sr) = (0.0, 0.0, 0.0);
    for p in pts {
        let (x, y) = (p[0] - mx, p[1] - my);
        let r2 = x * x + y * y;
        sxx += x * x;
        sxy += x * y;
        syy += y * y;
        sx += x;
        sy += y;
        sxr += x * r2;
        syr += y * r2;
        sr += r2;
    }
    // 2*cx*x + 2*cy*y + c = x^2 + y^2
    let m = [[2.0 * sxx, 2.0 * sxy, sx], [2.0 * sxy, 2.0 * syy, sy], [2.0 * sx, 2.0 * sy, n]];
    let [cx, cy, c] = solve_3x3(m, [sxr, syr, sr])?;
    let r2 = cx * cx + cy * cy + c;
    if r2 <= 0.0 || !r2.is_finite() {
        return None;
    }
    Some(2.0 * r2.sqrt())
}

/// S6 curl detection (P.11.3):
/// 1. Least-eigenvalue eigenvector of the middle half's unit tangents covariance = curl axis.
///    If `(lambda1 - lambda0) < 0.001 * lambda2`, no well-defined axis -> `None`.
/// 2. Signed winding of all tangents projected perpendicular to `axis`: must exceed 1 full turn.
/// 3. Least-squares circle diameter of the middle half's points projected perpendicular to `axis`.
fn detect_curl(pts: &[V3], cum_s: &[f64], total_len: f64, tangents: &[(f64, V3)]) -> Option<CurlMeasure> {
    if tangents.len() < 4 || total_len <= 1e-9 {
        return None;
    }
    let (lo_s, hi_s) = (0.25 * total_len, 0.75 * total_len);
    let mid_t: Vec<V3> = tangents.iter().filter(|&&(sm, _)| sm >= lo_s && sm <= hi_s).map(|&(_, u)| u).collect();
    if mid_t.len() < 3 {
        return None;
    }
    let k = mid_t.len() as f64;
    let mut mean = [0.0; 3];
    for u in &mid_t {
        mean = add(mean, *u);
    }
    mean = scale(mean, 1.0 / k);

    let mut cov = [[0.0; 3]; 3];
    for u in &mid_t {
        let d = sub(*u, mean);
        for r in 0..3 {
            for c in 0..3 {
                cov[r][c] += d[r] * d[c] / k;
            }
        }
    }
    let eig = symmetric_eigen_3x3(cov);
    let (l0, l1, l2) = (eig[0].0, eig[1].0, eig[2].0);
    if l2 <= 1e-12 || (l1 - l0) < 0.001 * l2 {
        return None;
    }
    let axis = vnorm(eig[0].1)?;

    // Sum signed angles between consecutive tangents projected perpendicular to `axis`.
    let proj = |u: V3| -> Option<V3> { vnorm(sub(u, scale(axis, dot(u, axis)))) };
    let mut wind_rad = 0.0f64;
    let mut prev: Option<V3> = None;
    for &(_, u) in tangents {
        let Some(p) = proj(u) else { continue };
        if let Some(q) = prev {
            let s = dot(cross(q, p), axis);
            let c = dot(q, p).clamp(-1.0, 1.0);
            wind_rad += dmath::atan2_f64(s, c);
        }
        prev = Some(p);
    }
    let winding_turns = wind_rad.abs() / (2.0 * PI);
    if winding_turns <= 1.0 {
        return None;
    }

    // Orthonormal basis perpendicular to `axis` for middle-half circle fit.
    let ref_v = if axis[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
    let e1 = vnorm(cross(axis, ref_v))?;
    let e2 = cross(axis, e1);
    let mid_pts: Vec<[f64; 2]> = pts
        .iter()
        .zip(cum_s)
        .filter(|&(_, &s)| s >= lo_s && s <= hi_s)
        .map(|(&p, _)| [dot(p, e1), dot(p, e2)])
        .collect();
    let diam_m = circle_diameter_2d(&mid_pts)?;
    Some(CurlMeasure { axis, winding_turns, diameter_mm: diam_m * 1e3 })
}

/// Computes `g` ("down" projected onto the surface, or `forward` when within 20 deg of level).
fn surface_down(n: V3, frame: Frame) -> (V3, bool) {
    let down = scale(frame.up, -1.0);
    let g_raw = sub(down, scale(n, dot(down, n)));
    let g_len = vlen(g_raw);
    if g_len < LEVEL_SIN_MIN {
        let f_raw = sub(frame.forward, scale(n, dot(frame.forward, n)));
        let g = vnorm(f_raw)
            .or_else(|| vnorm(sub(frame.left, scale(n, dot(frame.left, n)))))
            .unwrap_or([1.0, 0.0, 0.0]);
        (g, true)
    } else {
        (scale(g_raw, 1.0 / g_len), false)
    }
}

/// Shortest signed angular difference `a - b` in `(-180, 180]` degrees.
fn angle_diff_deg(a: f64, b: f64) -> f64 {
    let mut d = (a - b) % 360.0;
    if d > 180.0 {
        d -= 360.0;
    } else if d <= -180.0 {
        d += 360.0;
    }
    d
}

/// Runs all 9 P.11.3 strand measures (S1-S9) on `strands` over `mesh` in `frame`.
pub fn analyze(mesh: &ScalpMesh, strands: &[Strand], frame: Frame) -> Report {
    let mut by_group: BTreeMap<&str, Vec<&Strand>> = BTreeMap::new();
    for s in strands {
        by_group.entry(s.group.as_str()).or_default().push(s);
    }

    // Per-group pre-filter and strand measurement.
    let mut all_measures: Vec<StrandMeasure> = Vec::new();
    let mut group_indices: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    let mut group_meta: BTreeMap<String, GroupMeta> = BTreeMap::new();

    for (gname, gstrands) in &by_group {
        let mut one_point_count = 0usize;
        let mut off_mesh_count = 0usize;
        let mut on_mesh: Vec<(&Strand, usize, V3, f64)> = Vec::new();

        for &st in gstrands {
            if st.points.len() <= 1 {
                one_point_count += 1;
                continue;
            }
            let root = st.points[0];
            let Some(hit) = mesh.near.nearest(root, MAX_ROOT_DIST_M + 1e-6) else {
                off_mesh_count += 1;
                continue;
            };
            if hit.d > MAX_ROOT_DIST_M {
                off_mesh_count += 1;
                continue;
            }
            let face = mesh.tri_to_face[hit.tri];
            let n = mesh.tri_normals[hit.tri];
            on_mesh.push((st, face, n, hit.d));
        }

        let roots: Vec<V3> = on_mesh.iter().map(|(st, _, _, _)| st.points[0]).collect();
        let (distinct_pos, cluster_ids) = cluster_roots(&roots);
        let sixth = sixth_nearest_dists(&distinct_pos);
        let mut stray_cluster = vec![false; distinct_pos.len()];
        let mut stray_root_places = Vec::new();
        for (cid, d6) in sixth.iter().enumerate() {
            if d6.is_some_and(|d| d > STRAY_ROOT_DIST_M) {
                stray_cluster[cid] = true;
            }
        }

        let mut stray_root_count = 0usize;
        let mut valid_indices = Vec::new();
        let mut seen_distinct: BTreeMap<usize, usize> = BTreeMap::new();

        for (local_i, &(st, face, n, hit_d)) in on_mesh.iter().enumerate() {
            let cid = cluster_ids[local_i];
            if stray_cluster[cid] {
                stray_root_count += 1;
                stray_root_places.push((st.id, st.points[0]));
                continue;
            }
            *seen_distinct.entry(cid).or_default() += 1;
            let meas = measure_strand(mesh, st, face, n, hit_d, cid, frame);
            let global_idx = all_measures.len();
            all_measures.push(meas);
            valid_indices.push(global_idx);
        }

        let distinct_roots = seen_distinct.len();
        let duplicate_root_count = valid_indices.len().saturating_sub(distinct_roots);

        group_indices.insert((*gname).to_owned(), valid_indices);
        group_meta.insert(
            (*gname).to_owned(),
            GroupMeta {
                total_strands: gstrands.len(),
                one_point_count,
                off_mesh_count,
                stray_root_count,
                stray_root_places,
                distinct_roots,
                duplicate_root_count,
            },
        );
    }

    // S9: 6 nearest distinct combed roots within each non-stray group.
    for (gname, indices) in &group_indices {
        if stray_base_group(gname).is_some() {
            continue;
        }
        // One representative strand per distinct root (first valid strand at that root).
        let mut rep_by_root: BTreeMap<usize, usize> = BTreeMap::new();
        for &idx in indices {
            rep_by_root.entry(all_measures[idx].distinct_root_id).or_insert(idx);
        }
        let reps: Vec<usize> = rep_by_root.into_values().collect();
        if reps.len() < 7 {
            continue;
        }
        let tips: Vec<V3> = reps
            .iter()
            .map(|&idx| {
                let st_id = all_measures[idx].strand_id;
                let grp = &all_measures[idx].group;
                strands
                    .iter()
                    .find(|s| s.id == st_id && s.group == *grp)
                    .and_then(|s| s.points.last().copied())
                    .unwrap_or(all_measures[idx].root)
            })
            .collect();
        let norm_tips: Vec<V3> = reps
            .iter()
            .map(|&idx| {
                let m = &all_measures[idx];
                add(m.root, scale(m.normal, m.h_tip_mm * 1e-3))
            })
            .collect();

        let mut nbr_by_root: BTreeMap<usize, NeighbourMeasure> = BTreeMap::new();
        for (ai, &a_idx) in reps.iter().enumerate() {
            let ra = all_measures[a_idx].root;
            let na = all_measures[a_idx].normal;
            let ta = tips[ai];
            let nta = norm_tips[ai];

            let mut top6 = [(f64::MAX, usize::MAX); 6];
            for (bi, &b_idx) in reps.iter().enumerate() {
                if ai == bi {
                    continue;
                }
                let d = dist(ra, all_measures[b_idx].root);
                if d < top6[5].0 || (d == top6[5].0 && bi < top6[5].1) {
                    top6[5] = (d, bi);
                    let mut k = 5;
                    while k > 0 && (top6[k].0 < top6[k - 1].0 || (top6[k].0 == top6[k - 1].0 && top6[k].1 < top6[k - 1].1)) {
                        top6.swap(k, k - 1);
                        k -= 1;
                    }
                }
            }
            let mean_root = top6.iter().map(|&(d, _)| d).sum::<f64>() / 6.0;
            let mean_tip = top6.iter().map(|&(_, bi)| dist(ta, tips[bi])).sum::<f64>() / 6.0;
            let mean_ntip = top6.iter().map(|&(_, bi)| dist(nta, norm_tips[bi])).sum::<f64>() / 6.0;
            let tip_over_root = if mean_root > 1e-12 { mean_tip / mean_root } else { 0.0 };
            let normal_ratio = if mean_root > 1e-12 { mean_ntip / mean_root } else { 0.0 };

            // Half-plane edge check in tangent plane at `ra`.
            let (g, _) = surface_down(na, frame);
            let e90 = vnorm(cross(na, g)).unwrap_or([1.0, 0.0, 0.0]);
            let mut angles = [0.0f64; 6];
            for (slot, &(_, bi)) in angles.iter_mut().zip(&top6) {
                let v = sub(all_measures[reps[bi]].root, ra);
                let u = sub(v, scale(na, dot(v, na)));
                let ang = dmath::atan2_f64(dot(u, e90), dot(u, g));
                *slot = if ang < 0.0 { ang + 2.0 * PI } else { ang };
            }
            angles.sort_by(f64::total_cmp);
            let mut max_gap = 0.0f64;
            for k in 0..6 {
                let next = if k == 5 { angles[0] + 2.0 * PI } else { angles[k + 1] };
                max_gap = max_gap.max(next - angles[k]);
            }
            let is_edge = max_gap >= PI - 1e-6;
            nbr_by_root.insert(
                all_measures[a_idx].distinct_root_id,
                NeighbourMeasure { mean_root_mm: mean_root * 1e3, mean_tip_mm: mean_tip * 1e3, tip_over_root, normal_ratio, is_edge },
            );
        }
        for &idx in indices {
            let cid = all_measures[idx].distinct_root_id;
            all_measures[idx].neighbours = nbr_by_root.get(&cid).copied();
        }
    }

    // S8: pair stray groups with combed base groups on shared roots (within 0.01 mm).
    let mut stray_results: BTreeMap<String, (Vec<StrayDiff>, usize)> = BTreeMap::new();
    for (gname, indices) in &group_indices {
        let Some(base_name) = stray_base_group(gname) else { continue };
        let base_indices = group_indices.get(&base_name);
        let mut pairs = Vec::new();
        let mut unpaired = 0usize;
        for &si in indices {
            let sm = &all_measures[si];
            let partner = base_indices.and_then(|bis| {
                bis.iter()
                    .copied()
                    .filter(|&bi| dist(sm.root, all_measures[bi].root) <= DISTINCT_ROOT_EPS_M)
                    .min_by(|&a, &b| dist(sm.root, all_measures[a].root).total_cmp(&dist(sm.root, all_measures[b].root)))
            });
            match partner {
                Some(bi) => {
                    let bm = &all_measures[bi];
                    let dlie = match (sm.lie_deg, bm.lie_deg) {
                        (Some(a), Some(b)) => Some(angle_diff_deg(a, b)),
                        _ => None,
                    };
                    pairs.push(StrayDiff {
                        stray_id: sm.strand_id,
                        combed_id: bm.strand_id,
                        face: sm.face,
                        dlift_deg: sm.lift_deg - bm.lift_deg,
                        dlie_deg: dlie,
                        dlength_mm: sm.length_mm - bm.length_mm,
                    });
                }
                None => unpaired += 1,
            }
        }
        stray_results.insert(gname.clone(), (pairs, unpaired));
    }

    // Assemble per-group summaries (S1 cells + outline, S2-S9 stats).
    let mut groups = BTreeMap::new();
    for (gname, indices) in &group_indices {
        let meta = group_meta.remove(gname).expect("group meta");
        let (stray_pairs, unpaired_strays) = stray_results.remove(gname).unwrap_or_default();

        // S1: distinct roots per cage face, skin-area density, and 95% outline.
        let mut face_roots: BTreeMap<usize, BTreeMap<usize, ()>> = BTreeMap::new();
        let mut face_hmax: BTreeMap<usize, Vec<f64>> = BTreeMap::new();
        for &idx in indices {
            let m = &all_measures[idx];
            face_roots.entry(m.face).or_default().insert(m.distinct_root_id, ());
            face_hmax.entry(m.face).or_default().push(m.h_max_mm);
        }
        let mut cells: Vec<CellMeasure> = face_roots
            .iter()
            .map(|(&face, rset)| {
                let area = mesh.face_area_cm2[face];
                let cnt = rset.len();
                let dens = if area > 0.0 { cnt as f64 / area } else { 0.0 };
                let hs = &face_hmax[&face];
                let stand_off = hs.iter().sum::<f64>() / hs.len().max(1) as f64;
                CellMeasure {
                    face,
                    area_cm2: area,
                    distinct_roots: cnt,
                    density_per_cm2: dens,
                    rel_density: 0.0,
                    in_outline_95: false,
                    stand_off_mm: stand_off,
                    sag_mm: mesh.face_sag_mm[face],
                }
            })
            .collect();
        let max_dens = cells.iter().map(|c| c.density_per_cm2).fold(0.0f64, f64::max);
        if max_dens > 0.0 {
            for c in &mut cells {
                c.rel_density = c.density_per_cm2 / max_dens;
            }
        }
        // Fewest cells, densest first, holding >= 95% of distinct roots.
        let mut order: Vec<usize> = (0..cells.len()).collect();
        order.sort_by(|&a, &b| cells[b].density_per_cm2.total_cmp(&cells[a].density_per_cm2).then(cells[a].face.cmp(&cells[b].face)));
        let total_dr: usize = cells.iter().map(|c| c.distinct_roots).sum();
        let target_95 = 0.95 * total_dr as f64;
        let (mut cum_dr, mut outline_95_cells) = (0usize, 0usize);
        for ci in order {
            if total_dr == 0 || cum_dr as f64 >= target_95 {
                break;
            }
            cells[ci].in_outline_95 = true;
            cum_dr += cells[ci].distinct_roots;
            outline_95_cells += 1;
        }

        let lifts: Vec<f64> = indices.iter().map(|&i| all_measures[i].lift_deg).collect();
        let lies: Vec<f64> = indices.iter().filter_map(|&i| (!all_measures[i].on_midline).then_some(all_measures[i].lie_deg).flatten()).collect();
        let midline_lies: Vec<f64> = indices.iter().filter_map(|&i| all_measures[i].on_midline.then_some(all_measures[i].lie_deg).flatten()).collect();
        let lengths: Vec<f64> = indices.iter().map(|&i| all_measures[i].length_mm).collect();
        let h_maxs: Vec<f64> = indices.iter().map(|&i| all_measures[i].h_max_mm).collect();
        let turns: Vec<f64> = indices.iter().map(|&i| all_measures[i].total_turn_deg).collect();
        let midline_count = indices.iter().filter(|&&i| all_measures[i].on_midline).count();
        let level_count = indices.iter().filter(|&&i| all_measures[i].is_level).count();
        let curl_count = indices.iter().filter(|&&i| all_measures[i].curl.is_some()).count();
        let edge_strand_count = indices.iter().filter(|&&i| all_measures[i].neighbours.is_some_and(|n| n.is_edge)).count();

        let taper_artist_constant = indices.first().is_some_and(|&first| {
            let f = &all_measures[first];
            indices.iter().all(|&i| {
                let m = &all_measures[i];
                (m.r_root_mm - f.r_root_mm).abs() < 1e-6 && (m.r_mid_mm - f.r_mid_mm).abs() < 1e-6 && (m.r_tip_mm - f.r_tip_mm).abs() < 1e-6
            })
        });

        groups.insert(
            gname.clone(),
            GroupSummary {
                total_strands: meta.total_strands,
                valid_strands: indices.len(),
                one_point_count: meta.one_point_count,
                off_mesh_count: meta.off_mesh_count,
                stray_root_count: meta.stray_root_count,
                stray_root_places: meta.stray_root_places,
                distinct_roots: meta.distinct_roots,
                duplicate_root_count: meta.duplicate_root_count,
                midline_count,
                level_count,
                outline_95_cells,
                taper_artist_constant,
                lift: Stats::of(&lifts),
                lie: Stats::of(&lies),
                midline_lie: Stats::of(&midline_lies),
                length: Stats::of(&lengths),
                h_max: Stats::of(&h_maxs),
                total_turn: Stats::of(&turns),
                curl_count,
                edge_strand_count,
                cells,
                stray_pairs,
                unpaired_strays,
            },
        );
    }

    Report { strands: all_measures, groups }
}

struct GroupMeta {
    total_strands: usize,
    one_point_count: usize,
    off_mesh_count: usize,
    stray_root_count: usize,
    stray_root_places: Vec<(usize, V3)>,
    distinct_roots: usize,
    duplicate_root_count: usize,
}

fn measure_strand(mesh: &ScalpMesh, st: &Strand, face: usize, n: V3, root_dist_m: f64, distinct_root_id: usize, frame: Frame) -> StrandMeasure {
    let pts = &st.points;
    let mut seg_lens = Vec::with_capacity(pts.len() - 1);
    let mut cum_s = Vec::with_capacity(pts.len());
    cum_s.push(0.0);
    let mut total_len = 0.0;
    let mut tangents: Vec<(f64, V3)> = Vec::with_capacity(pts.len() - 1);

    for i in 0..pts.len() - 1 {
        let d = sub(pts[i + 1], pts[i]);
        let l = vlen(d);
        seg_lens.push(l);
        if l > 1e-12 {
            tangents.push((total_len + 0.5 * l, scale(d, 1.0 / l)));
        }
        total_len += l;
        cum_s.push(total_len);
    }

    // S2: lift on root chord at min(2 mm, L / 5).
    let s_chord = ROOT_CHORD_MAX_M.min(0.2 * total_len);
    let p_chord = point_at_arc(pts, &seg_lens, s_chord);
    let chord_dir = vnorm(sub(p_chord, pts[0])).unwrap_or(n);
    let lift_deg = dmath::acos_f64(dot(chord_dir, n).clamp(-1.0, 1.0)) * (180.0 / PI);

    // S3: lie from surface down `g`, right-hand on left side (+X) / midline, left-hand on right (-X).
    let (g, is_level) = surface_down(n, frame);
    let x_side = dot(pts[0], frame.left);
    let on_midline = x_side.abs() <= MIDLINE_EPS_M;
    let t_raw = sub(chord_dir, scale(n, dot(chord_dir, n)));
    let lie_deg = vnorm(t_raw).map(|t| {
        let e90 = if on_midline || x_side > 0.0 { cross(n, g) } else { cross(g, n) };
        let a = dmath::atan2_f64(dot(t, e90), dot(t, g)) * (180.0 / PI);
        if a < 0.0 { a + 360.0 } else { a }
    });

    // S5: distance to cage at every point -> interpolated at 1/4, 1/2, tip, and max.
    let dists_mm: Vec<f64> = pts
        .iter()
        .map(|&p| mesh.near.nearest(p, mesh.reach).map_or(0.0, |h| h.d * 1e3))
        .collect();
    let h_quarter_mm = scalar_at_arc(&dists_mm, &cum_s, 0.25 * total_len);
    let h_half_mm = scalar_at_arc(&dists_mm, &cum_s, 0.50 * total_len);
    let h_tip_mm = *dists_mm.last().unwrap_or(&0.0);
    let h_max_mm = dists_mm.iter().copied().fold(0.0f64, f64::max);

    // S6: straightness, total turn, and curl.
    let chord_over_length = if total_len > 1e-12 { dist(pts[0], *pts.last().expect("pts")) / total_len } else { 1.0 };
    let mut total_turn_deg = 0.0;
    for w in tangents.windows(2) {
        let c = dot(w[0].1, w[1].1).clamp(-1.0, 1.0);
        total_turn_deg += dmath::acos_f64(c) * (180.0 / PI);
    }
    let curl = detect_curl(pts, &cum_s, total_len, &tangents);

    // S7: taper (mm).
    let r_root_mm = st.radii[0] * 1e3;
    let r_mid_mm = scalar_at_arc(&st.radii, &cum_s, 0.5 * total_len) * 1e3;
    let r_tip_mm = *st.radii.last().unwrap_or(&0.0) * 1e3;

    StrandMeasure {
        strand_id: st.id,
        group: st.group.clone(),
        face,
        root: pts[0],
        normal: n,
        root_dist_mm: root_dist_m * 1e3,
        distinct_root_id,
        length_mm: total_len * 1e3,
        first_seg_mm: seg_lens[0] * 1e3,
        lift_deg,
        lie_deg,
        on_midline,
        is_level,
        h_quarter_mm,
        h_half_mm,
        h_tip_mm,
        h_max_mm,
        sag_mm: mesh.face_sag_mm[face],
        chord_over_length,
        total_turn_deg,
        curl,
        r_root_mm,
        r_mid_mm,
        r_tip_mm,
        neighbours: None,
    }
}
