//! Shared Deterministic Quad-Boundary Reconstruction & Vertex Welding (`quad_topology`).
//!
//! Recovers true interior quad triangulation diagonals from triangulated `AssetIR` meshes across
//! both curved short-diagonal quad streams (even when split across hit-zone submeshes) and
//! arbitrary/permuted quad meshes, while never falsely fusing triangle fans or high-valence stars.
//! Strictly deterministic (`specula_core::dmath`, `BTreeMap`/`BTreeSet` only, zero `unsafe`).

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use specula_asset_ir::AssetIR;
use specula_core::dmath;
use specula_model::math3;

pub(crate) const DEFAULT_WELD_EPS_M: f64 = 1e-5;

const FWD_NBRS: [[i64; 3]; 13] = [
    [1, 0, 0], [0, 1, 0], [0, 0, 1],
    [1, 1, 0], [1, -1, 0], [1, 0, 1], [1, 0, -1], [0, 1, 1], [0, 1, -1],
    [1, 1, 1], [1, 1, -1], [1, -1, 1], [1, -1, -1],
];

/// Centroid-shifted `f64` single-linkage distance clustering at `0.01 mm` (`1e-5 m`).
///
/// Checking all 27 neighboring cells (`cell_size = eps`) guarantees coincident or near-coincident
/// UV-seam vertices NEVER split across quantized grid boundaries under arbitrary SE(3) rotation
/// or translation. Strictly deterministic (`dmath::floor_f64`, `BTreeMap` only).
pub(crate) fn weld_positions(pos: &[[f32; 3]]) -> (Vec<Option<usize>>, Vec<[f32; 3]>) {
    weld_positions_eps(pos, DEFAULT_WELD_EPS_M)
}

/// Centroid-shifted `f64` single-linkage clustering for all finite positions in `pos` within `eps_m`.
pub(crate) fn weld_positions_eps(pos: &[[f32; 3]], eps_m: f64) -> (Vec<Option<usize>>, Vec<[f32; 3]>) {
    let items: Vec<(usize, [f64; 3])> = pos
        .iter()
        .enumerate()
        .filter(|(_, p)| p.iter().all(|v| v.is_finite()))
        .map(|(vi, &p)| (vi, [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])]))
        .collect();
    let (local_to_w, wpos) = cluster_points_f64(&items, eps_m);
    let mut v2w = vec![None; pos.len()];
    for (li, &(vi, _)) in items.iter().enumerate() {
        v2w[vi] = Some(local_to_w[li]);
    }
    (v2w, wpos)
}

/// Centroid-shifted `f64` single-linkage clustering restricted to a subset of vertex indices.
pub(crate) fn weld_subset_eps(
    pos: &[[f32; 3]],
    verts: &BTreeSet<u32>,
    eps_m: f64,
) -> (BTreeMap<u32, Option<usize>>, Vec<[f32; 3]>) {
    let items: Vec<(usize, [f64; 3])> = verts
        .iter()
        .filter_map(|&vi| {
            let p = *pos.get(vi as usize)?;
            p.iter().all(|c| c.is_finite()).then_some((vi as usize, [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])]))
        })
        .collect();
    let (local_to_w, wpos) = cluster_points_f64(&items, eps_m);
    let mut v2w = BTreeMap::new();
    for (li, &(vi, _)) in items.iter().enumerate() {
        v2w.insert(vi as u32, Some(local_to_w[li]));
    }
    (v2w, wpos)
}

fn uf_find(parent: &mut [usize], mut x: usize) -> usize {
    while parent[x] != x {
        parent[x] = parent[parent[x]];
        x = parent[x];
    }
    x
}

fn uf_union(parent: &mut [usize], a: usize, b: usize) {
    let (ra, rb) = (uf_find(parent, a), uf_find(parent, b));
    if ra != rb {
        if ra < rb { parent[rb] = ra; } else { parent[ra] = rb; }
    }
}

fn cluster_points_f64(items: &[(usize, [f64; 3])], eps_m: f64) -> (Vec<usize>, Vec<[f32; 3]>) {
    let m = items.len();
    if m == 0 {
        return (Vec::new(), Vec::new());
    }
    let eps = if eps_m.is_finite() && eps_m > 0.0 { eps_m } else { DEFAULT_WELD_EPS_M };
    let eps2 = eps * eps;
    let inv_h = 1.0 / eps;

    let mut sum = [0.0f64; 3];
    for &(_, p) in items {
        for k in 0..3 { sum[k] += p[k]; }
    }
    let inv_m = 1.0 / m as f64;
    let mu = [sum[0] * inv_m, sum[1] * inv_m, sum[2] * inv_m];
    let mu = if mu.iter().all(|v| v.is_finite()) { mu } else { [0.0; 3] };

    let mut parent: Vec<usize> = (0..m).collect();
    let mut cell_bits: BTreeMap<[i64; 3], BTreeMap<[u64; 3], usize>> = BTreeMap::new();
    let mut overflow_pts: Vec<usize> = Vec::new();
    for (li, &(_, p)) in items.iter().enumerate() {
        let mut cell = [0i64; 3];
        let mut ok = true;
        for k in 0..3 {
            let scaled = (p[k] - mu[k]) * inv_h;
            if !scaled.is_finite() || scaled.abs() > 4.0e15 {
                ok = false;
                break;
            }
            cell[k] = dmath::floor_f64(scaled) as i64;
        }
        if !ok {
            overflow_pts.push(li);
            continue;
        }
        let bits = [p[0].to_bits(), p[1].to_bits(), p[2].to_bits()];
        let entry = cell_bits.entry(cell).or_default();
        if let Some(&first_li) = entry.get(&bits) {
            uf_union(&mut parent, first_li, li);
        } else {
            entry.insert(bits, li);
        }
    }

    let cell_uniq: BTreeMap<[i64; 3], Vec<usize>> = cell_bits
        .into_iter()
        .map(|(c, bm)| (c, bm.into_values().collect()))
        .collect();

    let close = |a: usize, b: usize| -> bool {
        let (pa, pb) = (items[a].1, items[b].1);
        let (dx, dy, dz) = (pa[0] - pb[0], pa[1] - pb[1], pa[2] - pb[2]);
        let d2 = dx * dx + dy * dy + dz * dz;
        d2.is_finite() && d2 <= eps2
    };

    for reps in cell_uniq.values() {
        for i in 0..reps.len() {
            for j in (i + 1)..reps.len() {
                let (a, b) = (reps[i], reps[j]);
                if uf_find(&mut parent, a) != uf_find(&mut parent, b) && close(a, b) {
                    uf_union(&mut parent, a, b);
                }
            }
        }
    }
    for (&cell, reps_a) in &cell_uniq {
        for off in FWD_NBRS {
            let (Some(nx), Some(ny), Some(nz)) = (
                cell[0].checked_add(off[0]),
                cell[1].checked_add(off[1]),
                cell[2].checked_add(off[2]),
            ) else { continue };
            if let Some(reps_b) = cell_uniq.get(&[nx, ny, nz]) {
                for &a in reps_a {
                    for &b in reps_b {
                        if uf_find(&mut parent, a) != uf_find(&mut parent, b) && close(a, b) {
                            uf_union(&mut parent, a, b);
                        }
                    }
                }
            }
        }
    }
    for i in 0..overflow_pts.len() {
        for j in (i + 1)..overflow_pts.len() {
            let (a, b) = (overflow_pts[i], overflow_pts[j]);
            if uf_find(&mut parent, a) != uf_find(&mut parent, b) && close(a, b) {
                uf_union(&mut parent, a, b);
            }
        }
    }

    let mut groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for li in 0..m {
        let r = uf_find(&mut parent, li);
        groups.entry(r).or_default().push(li);
    }
    // Canonical spatial ordering: sort members within each welded component by exact f64 coords
    // before averaging, then sort components by their averaged f32 centroid so welded vertex IDs
    // and positions are bit-identical under ANY input vertex permutation.
    let cmp_f64_3 = |a: [f64; 3], b: [f64; 3]| {
        a[0].total_cmp(&b[0]).then_with(|| a[1].total_cmp(&b[1])).then_with(|| a[2].total_cmp(&b[2]))
    };
    let cmp_f32_3 = |a: [f32; 3], b: [f32; 3]| {
        a[0].total_cmp(&b[0]).then_with(|| a[1].total_cmp(&b[1])).then_with(|| a[2].total_cmp(&b[2]))
    };
    let mut canonical_groups: Vec<([f32; 3], Vec<usize>)> = Vec::with_capacity(groups.len());
    for mut members in groups.into_values() {
        members.sort_unstable_by(|&a, &b| cmp_f64_3(items[a].1, items[b].1));
        let inv = 1.0 / members.len() as f64;
        let mut s = [0.0f64; 3];
        for &li in &members {
            for k in 0..3 { s[k] += items[li].1[k]; }
        }
        let p = [(s[0] * inv) as f32, (s[1] * inv) as f32, (s[2] * inv) as f32];
        canonical_groups.push((p, members));
    }
    canonical_groups.sort_by(|a, b| cmp_f32_3(a.0, b.0));
    let mut local_to_w = vec![0usize; m];
    let mut wpos = Vec::with_capacity(canonical_groups.len());
    for (p, members) in canonical_groups {
        let wid = wpos.len();
        for li in members {
            local_to_w[li] = wid;
        }
        wpos.push(p);
    }
    (local_to_w, wpos)
}

/// Maps every triangle index to its 1-based submesh id (`0` if outside all submeshes).
pub(crate) fn build_tri_submesh_ids(asset: &AssetIR, tri_count: usize) -> Vec<u32> {
    let mut ids = vec![0u32; tri_count];
    for (si, sm) in asset.geometry.submeshes.iter().enumerate() {
        let s = ((sm.first_index as usize) / 3).min(tri_count);
        let e = (((sm.first_index as usize) + (sm.index_count as usize)) / 3).min(tri_count);
        for slot in &mut ids[s..e] { *slot = (si + 1) as u32; }
    }
    ids
}

/// Identifies internal quad triangulation diagonals deterministically across:
/// - **Stage 1A**: O(N) 1D DP over consecutive stream pairs `(ti, ti+1)` sharing loop & opposite edge.
/// - **Stage 1B**: Forced-twin peeling for cross-zone split quads inside quad-stream components.
/// - **Stage 1C**: Bounded Berge alternating-path augmentation for orphaned zone-split quad halves.
/// - **Stage 2**: Geometric fallback for permuted/imported quad meshes (refusing pure triangle fans).
pub(crate) fn detect_quad_diagonals(
    wpos: &[[f32; 3]],
    wtris: &[(usize, [usize; 3], [f32; 3])],
    tri_groups: &[(u32, Option<&str>)],
    edge_to_wtris: &BTreeMap<(usize, usize), Vec<usize>>,
) -> BTreeSet<(usize, usize)> {
    let n = wtris.len();
    let (mut used, mut diags) = (vec![false; n], BTreeSet::new());
    let mut partner: Vec<Option<(usize, (usize, usize))>> = vec![None; n];
    let comps = manifold_components(wtris, edge_to_wtris);
    let loop_of = |wti: usize| tri_groups.get(wtris[wti].0).and_then(|g| g.1);
    let sub_of = |wti: usize| tri_groups.get(wtris[wti].0).map_or(0, |g| g.0);

    for members in comps {
        let len = members.len();
        if len < 2 || (len >= 3 && is_pure_triangle_fan(wpos, wtris, &members)) { continue; }
        let mut cands: Vec<Option<((usize, usize), f64)>> = vec![None; len - 1];
        for k in 0..(len - 1) {
            let (i0, i1) = (members[k], members[k + 1]);
            if wtris[i1].0 != wtris[i0].0 + 1 || loop_of(i0) != loop_of(i1) { continue; }
            let Some((u, v)) = shared_opposite_edge(wtris[i0].1, wtris[i1].1) else { continue };
            let key = if u < v { (u, v) } else { (v, u) };
            if !edge_to_wtris.get(&key).is_some_and(|inc| inc.len() == 2) { continue; }
            let d_n = math3::dot(wtris[i0].2, wtris[i1].2);
            if d_n <= -0.90 { continue; }
            let same_sub = if sub_of(i0) == sub_of(i1) { 10.0 } else { 0.0 };
            cands[k] = Some((key, 100.0 + same_sub + quad_pair_score(wpos, wtris[i0].1, wtris[i1].1, u, v, d_n)));
        }
        let (mut dp, mut take) = (vec![0.0f64; len + 1], vec![false; len - 1]);
        for k in (0..(len - 1)).rev() {
            let skip = dp[k + 1];
            if let Some((_, sc)) = cands[k] {
                if sc + dp[k + 2] > skip { dp[k] = sc + dp[k + 2]; take[k] = true; continue; }
            }
            dp[k] = skip;
        }
        let (mut pairs, mut k) = (Vec::with_capacity(len / 2), 0usize);
        while k + 1 < len {
            if take[k] { pairs.push((members[k], members[k + 1], cands[k].unwrap().0)); k += 2; } else { k += 1; }
        }
        if pairs.len() * 20 < len * 8 { continue; }
        for (a, b, key) in pairs {
            used[a] = true; used[b] = true;
            partner[a] = Some((b, key)); partner[b] = Some((a, key));
            diags.insert(key);
        }

        let rem: Vec<usize> = members.iter().copied().filter(|&m| !used[m]).collect();
        if rem.len() >= 2 {
            peel_and_augment_residuals(wpos, wtris, tri_groups, edge_to_wtris, &rem, &mut used, &mut partner, &mut diags);
        }
    }

    // Stage 2: Geometric fallback for non-stream / permuted / imported quad meshes.
    let mut cands = Vec::new();
    for (&(u, v), inc) in edge_to_wtris {
        if inc.len() != 2 { continue; }
        let (t0, t1) = (inc[0], inc[1]);
        if used[t0] || used[t1] || math3::dot(wtris[t0].2, wtris[t1].2) < 0.50 { continue; }
        if shared_opposite_edge(wtris[t0].1, wtris[t1].1).is_none() { continue; }
        let opp = |t: [usize; 3]| t.into_iter().find(|&x| x != u && x != v);
        let (Some(a), Some(b)) = (opp(wtris[t0].1), opp(wtris[t1].1)) else { continue };
        if a == b { continue; }
        let (diag, cross) = (math3::length(math3::sub(wpos[v], wpos[u])), math3::length(math3::sub(wpos[b], wpos[a])));
        if diag <= 1e-7 || cross <= 1e-7 || diag / cross < 0.85 { continue; }
        let sides = [math3::length(math3::sub(wpos[a], wpos[u])), math3::length(math3::sub(wpos[a], wpos[v])), math3::length(math3::sub(wpos[b], wpos[u])), math3::length(math3::sub(wpos[b], wpos[v]))];
        if sides.iter().filter(|&&s| s < diag * 0.99).count() < 3 { continue; }
        cands.push(((diag / cross - 1.0).abs(), (u, v), t0, t1));
    }
    cands.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    for (_, e, t0, t1) in cands {
        if !used[t0] && !used[t1] { used[t0] = true; used[t1] = true; diags.insert(e); }
    }
    diags
}

fn manifold_components(wtris: &[(usize, [usize; 3], [f32; 3])], edge_to_wtris: &BTreeMap<(usize, usize), Vec<usize>>) -> Vec<Vec<usize>> {
    let n = wtris.len();
    let (mut comp_id, mut comps, mut stack) = (vec![usize::MAX; n], Vec::new(), Vec::new());
    for start in 0..n {
        if comp_id[start] != usize::MAX { continue; }
        let cid = comps.len();
        comp_id[start] = cid; stack.push(start);
        let mut members = Vec::new();
        while let Some(cur) = stack.pop() {
            members.push(cur);
            let t = wtris[cur].1;
            for (u, v) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                let key = if u < v { (u, v) } else { (v, u) };
                if let Some(inc) = edge_to_wtris.get(&key) {
                    if inc.len() == 2 {
                        for &nb in inc { if comp_id[nb] == usize::MAX { comp_id[nb] = cid; stack.push(nb); } }
                    }
                }
            }
        }
        members.sort_unstable_by_key(|&m| wtris[m].0);
        comps.push(members);
    }
    comps
}

#[allow(clippy::too_many_arguments)]
fn peel_and_augment_residuals(
    wpos: &[[f32; 3]],
    wtris: &[(usize, [usize; 3], [f32; 3])],
    tri_groups: &[(u32, Option<&str>)],
    edge_to_wtris: &BTreeMap<(usize, usize), Vec<usize>>,
    rem: &[usize],
    used: &mut [bool],
    partner: &mut [Option<(usize, (usize, usize))>],
    diags: &mut BTreeSet<(usize, usize)>,
) {
    type OppNb = (usize, (usize, usize), (usize, usize));
    let loop_of = |wti: usize| tri_groups.get(wtris[wti].0).and_then(|g| g.1);
    let opp_nbs = |t0: usize, same_lp: bool| -> Vec<OppNb> {
        let t = wtris[t0].1;
        let mut out = Vec::new();
        for (u, v) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            let key = if u < v { (u, v) } else { (v, u) };
            if let Some(inc) = edge_to_wtris.get(&key) {
                if inc.len() == 2 {
                    let t1 = if inc[0] == t0 { inc[1] } else { inc[0] };
                    if (!same_lp || loop_of(t0) == loop_of(t1)) && math3::dot(wtris[t0].2, wtris[t1].2) > -0.90 {
                        if let Some(e) = shared_opposite_edge(wtris[t0].1, wtris[t1].1) { out.push((t1, key, e)); }
                    }
                }
            }
        }
        out
    };
    loop {
        let mut prog = false;
        for same_lp in [true, false] {
            for &t0 in rem {
                if used[t0] { continue; }
                let nbs: Vec<_> = opp_nbs(t0, same_lp).into_iter().filter(|x| !used[x.0]).collect();
                if nbs.len() == 1 && !used[nbs[0].0] {
                    let (t1, key, _) = nbs[0];
                    used[t0] = true; used[t1] = true;
                    partner[t0] = Some((t1, key)); partner[t1] = Some((t0, key));
                    diags.insert(key); prog = true;
                }
            }
            if prog { break; }
        }
        if !prog {
            let mut best: Option<(f64, (usize, usize), usize, usize)> = None;
            for &t0 in rem {
                if used[t0] { continue; }
                for (t1, key, (u, v)) in opp_nbs(t0, false) {
                    if used[t1] || t0 >= t1 { continue; }
                    let bonus = if loop_of(t0) == loop_of(t1) { 6.0 } else { 0.0 };
                    let sc = bonus + quad_pair_score(wpos, wtris[t0].1, wtris[t1].1, u, v, math3::dot(wtris[t0].2, wtris[t1].2));
                    if best.is_none_or(|b| sc > b.0) { best = Some((sc, key, t0, t1)); }
                }
            }
            if let Some((_, key, t0, t1)) = best {
                used[t0] = true; used[t1] = true;
                partner[t0] = Some((t1, key)); partner[t1] = Some((t0, key));
                diags.insert(key);
            } else { break; }
        }
    }
    for same_lp in [true, false] {
        for &start in rem {
            if used[start] { continue; }
            let (mut parent_edge, mut queue, mut visited_even) = (BTreeMap::new(), VecDeque::new(), BTreeSet::new());
            visited_even.insert(start); queue.push_back((start, 0usize));
            let mut found_end = None;
            while let Some((cur, depth)) = queue.pop_front() {
                if depth >= 6 { continue; }
                for (nb, key, _) in opp_nbs(cur, same_lp) {
                    if partner[cur].is_some_and(|(p, _)| p == nb) { continue; }
                    if !used[nb] && nb != start { parent_edge.insert(nb, (cur, key)); found_end = Some(nb); break; }
                    if let Some((mate, _)) = partner[nb] {
                        if visited_even.insert(mate) { parent_edge.insert(nb, (cur, key)); queue.push_back((mate, depth + 1)); }
                    }
                }
                if found_end.is_some() { break; }
            }
            if let Some(mut end) = found_end {
                let (mut add_pairs, mut remove_keys) = (Vec::new(), Vec::new());
                loop {
                    let (prev, add_key) = parent_edge[&end];
                    add_pairs.push((prev, end, add_key));
                    if prev == start { break; }
                    let (old_nb, old_key) = partner[prev].unwrap();
                    remove_keys.push(old_key); end = old_nb;
                }
                for rk in remove_keys { diags.remove(&rk); }
                for (a, b, ak) in add_pairs {
                    used[a] = true; used[b] = true;
                    partner[a] = Some((b, ak)); partner[b] = Some((a, ak));
                    diags.insert(ak);
                }
            }
        }
    }
}

fn quad_pair_score(wpos: &[[f32; 3]], t0: [usize; 3], t1: [usize; 3], u: usize, v: usize, d_n: f32) -> f64 {
    let (Some(a), Some(b)) = (t0.into_iter().find(|&x| x != u && x != v), t1.into_iter().find(|&x| x != u && x != v)) else { return 0.0 };
    let (diag, cross) = (math3::length(math3::sub(wpos[v], wpos[u])), math3::length(math3::sub(wpos[b], wpos[a])));
    let mean_s = 0.25 * (math3::length(math3::sub(wpos[a], wpos[u])) + math3::length(math3::sub(wpos[a], wpos[v]))
        + math3::length(math3::sub(wpos[b], wpos[u])) + math3::length(math3::sub(wpos[b], wpos[v])));
    2.5 * f64::from((diag / mean_s.max(1e-7)).clamp(0.0, 2.0))
        + 2.5 * f64::from((diag / cross.max(1e-7)).min(cross / diag.max(1e-7)).clamp(0.0, 1.0))
        + 0.5 * f64::from(d_n)
}

fn shared_opposite_edge(t0: [usize; 3], t1: [usize; 3]) -> Option<(usize, usize)> {
    let e0 = [(t0[0], t0[1]), (t0[1], t0[2]), (t0[2], t0[0])];
    let e1 = [(t1[0], t1[1]), (t1[1], t1[2]), (t1[2], t1[0])];
    let mut found = None;
    for &(a, b) in &e0 {
        if e1.contains(&(b, a)) { if found.is_some() { return None; } found = Some((a, b)); }
    }
    let (u, v) = found?;
    let (op0, op1) = (t0.into_iter().find(|&x| x != u && x != v)?, t1.into_iter().find(|&x| x != u && x != v)?);
    (op0 != op1).then_some((u, v))
}

fn is_pure_triangle_fan(wpos: &[[f32; 3]], wtris: &[(usize, [usize; 3], [f32; 3])], members: &[usize]) -> bool {
    let Some(h) = wtris[members[0]].1.into_iter().find(|&v| members[1..].iter().all(|&m| wtris[m].1.contains(&v))) else { return false };
    for k in 0..(members.len() - 1) {
        let Some((u, v)) = shared_opposite_edge(wtris[members[k]].1, wtris[members[k + 1]].1) else { return false };
        if u != h && v != h { return false; }
    }
    let spokes: Vec<f32> = members.iter().flat_map(|&m| wtris[m].1.into_iter().filter(move |&x| x != h))
        .map(|x| math3::length(math3::sub(wpos[x], wpos[h]))).collect();
    let (lo, hi) = spokes.iter().copied().fold((f32::INFINITY, 0.0f32), |(a, b), x| (a.min(x), b.max(x)));
    lo > 1e-7 && (hi / lo) < 1.25
}
