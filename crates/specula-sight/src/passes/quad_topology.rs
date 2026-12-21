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

const WELD_SCALE: f64 = 100_000.0;

/// Quantize-welds finite 3D positions at 0.01 mm precision (deterministic across vertex/UV splits).
pub(crate) fn weld_positions(pos: &[[f32; 3]]) -> (Vec<Option<usize>>, Vec<[f32; 3]>) {
    let mut keyed: Vec<([i64; 3], [f32; 3], usize)> = pos
        .iter()
        .enumerate()
        .filter(|(_, p)| p.iter().all(|v| v.is_finite()))
        .map(|(vi, &p)| ([0, 1, 2].map(|k| dmath::round_f64(f64::from(p[k]) * WELD_SCALE) as i64), p, vi))
        .collect();
    keyed.sort_unstable_by(|a, b| a.0.cmp(&b.0).then_with(|| a.2.cmp(&b.2)));
    let (mut v2w, mut wpos, mut i) = (vec![None; pos.len()], Vec::new(), 0usize);
    while i < keyed.len() {
        let mut j = i + 1;
        while j < keyed.len() && keyed[j].0 == keyed[i].0 { j += 1; }
        let (wid, inv) = (wpos.len(), 1.0 / (j - i) as f64);
        let s = keyed[i..j].iter().fold([0.0f64; 3], |a, it| [a[0] + f64::from(it.1[0]), a[1] + f64::from(it.1[1]), a[2] + f64::from(it.1[2])]);
        wpos.push([(s[0] * inv) as f32, (s[1] * inv) as f32, (s[2] * inv) as f32]);
        for it in &keyed[i..j] { v2w[it.2] = Some(wid); }
        i = j;
    }
    (v2w, wpos)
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
