#![forbid(unsafe_code)]
//! Decoupled Stage-4b posed perioral & lateral-cheek shingle-cohesion pass (`DISC-C6`).

use super::*;

const SH_PHIL_LIFT: f64 = 0.0060;
const SH_CHEEK_IN: f64 = -0.0028;
const SH_CHEEK_UP: f64 = 0.0056;
const SH_MOD_FLARE: f64 = 0.0059;
const SH_SLOPE_Y0: f64 = 0.0135;
const SH_SLOPE_K: f64 = 0.68;
const OO_RX_EQ: f64 = 0.0164;
const OO_RY_UP: f64 = 0.0208;
const OO_LOW_TUCK: f64 = 0.0143;
const OO_SUB_FAIR_DX: f64 = 0.0115;

/// Decoupled Stage-4b posed perioral & lateral-cheek shingle-cohesion pass (`DISC-C6`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn enforce_posed_perioral_shingle_cohesion(
    mesh: &MeshData,
    lm: &HeadLandmarks,
    rig: &Rig,
    is_skin_v: &[bool],
    atomic: &[MorphTarget],
    correctives: &[CorrectiveTarget],
    spec: &PosedWrapSpec<'_>,
    is_shout: bool,
) -> BTreeMap<usize, [f32; 3]> {
    let nv = mesh.positions.len();
    let s = lm.face_scale.max(0.5);
    let stom = lm.points.get("head.mouth.stomion").copied().unwrap_or(lm.head_origin);
    let menton = lm.points.get("head.face.menton").copied().unwrap_or([0.0, stom[1] - 0.042 * s, stom[2] - 0.008 * s]);
    let mc = lm.points.get("head.mouth.corner_l").copied().unwrap_or([0.026 * s, stom[1], stom[2] - 0.008 * s]);

    let mut posed_f32 = mesh.positions.clone();
    for &(nm, w) in spec.weights {
        if w.abs() < 1e-6 { continue; }
        let ds = atomic.iter().find(|m| m.name == nm).map(|m| m.deltas.as_slice())
            .or_else(|| correctives.iter().find(|c| c.name == nm).map(|c| c.deltas.as_slice()));
        if let Some(deltas) = ds {
            for d in deltas {
                let vi = d.vert as usize;
                if vi < nv { for k in 0..3 { posed_f32[vi][k] += d.dpos[k] * w; } }
            }
        }
    }
    let mats = build_jaw_only_skin_mats(rig, spec.jaw_deg);
    let has_lbs = mesh.joints.len() == nv && mesh.weights.len() == nv && !mats.is_empty();
    let rest_d3: Vec<D3> = mesh.positions.iter().map(|&p| f32_d3(p)).collect();
    let posed_d3: Vec<D3> = (0..nv).map(|vi| {
        let p = f32_d3(posed_f32[vi]);
        if has_lbs { vert_skin_affine(mesh, &mats, vi).apply(p) } else { p }
    }).collect();

    let mut skin_tris = Vec::new();
    for (ti, tri) in mesh.indices.as_chunks::<3>().0.iter().enumerate() {
        let [a, b, c] = [tri[0] as usize, tri[1] as usize, tri[2] as usize];
        if a >= nv || b >= nv || c >= nv || !(is_skin_v[a] && is_skin_v[b] && is_skin_v[c]) { continue; }
        if matches!(mesh.tri_loops.get(ti).and_then(|o| o.as_deref()), Some("face.oral_cavity" | "face.eye_socket")) { continue; }
        let (cy, cz) = ((rest_d3[a][1] + rest_d3[b][1] + rest_d3[c][1]) / 3.0, (rest_d3[a][2] + rest_d3[b][2] + rest_d3[c][2]) / 3.0);
        if cy >= menton[1] - 0.028 * s && cy <= stom[1] + 0.036 * s && cz >= menton[2] - 0.092 * s {
            skin_tris.push([a, b, c]);
        }
    }
    if skin_tris.is_empty() { return BTreeMap::new(); }
    let (rest_nrms, posed_nrms) = (compute_smooth_skin_normals(&rest_d3, &skin_tris, nv), compute_smooth_skin_normals(&posed_d3, &skin_tris, nv));
    let (cell, max_r2) = (0.008 * s, (0.018 * s) * (0.018 * s));
    let (rest_sf, posed_sf) = (SkinField::new(&rest_d3, &rest_nrms, &skin_tris, cell, max_r2), SkinField::new(&posed_d3, &posed_nrms, &skin_tris, cell, max_r2));

    let mut adj: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    let mut all_beard_v = Vec::new();
    let mut seen_bv = vec![false; nv];
    for part in mesh.parts.iter().filter(|p| classify_attach_part(&p.material) == Some(AttachKind::Beard)) {
        let s0 = part.first_index as usize;
        for tri in mesh.indices[s0..(s0 + part.index_count as usize).min(mesh.indices.len())].as_chunks::<3>().0 {
            let [a, b, c] = [tri[0] as usize, tri[1] as usize, tri[2] as usize];
            if a >= nv || b >= nv || c >= nv { continue; }
            for v in [a, b, c] { if !seen_bv[v] { seen_bv[v] = true; all_beard_v.push(v); } }
            adj.entry(a).or_default().extend_from_slice(&[b, c]);
            adj.entry(b).or_default().extend_from_slice(&[a, c]);
            adj.entry(c).or_default().extend_from_slice(&[a, b]);
        }
    }
    let mut vis = BTreeMap::new();
    let mut card_comps: Vec<Vec<usize>> = Vec::new();
    for &st in adj.keys() {
        if vis.contains_key(&st) { continue; }
        let (mut q, mut comp) = (vec![st], Vec::new());
        vis.insert(st, true);
        while let Some(u) = q.pop() {
            comp.push(u);
            if let Some(nbs) = adj.get(&u) {
                for &w in nbs { if vis.insert(w, true).is_none() { q.push(w); } }
            }
        }
        if comp.len() <= 96 {
            comp.sort_unstable();
            card_comps.push(comp);
        }
    }

    let mut cur_p = posed_d3.clone();
    let clamp_tangential = |v: usize, target_p: D3| -> D3 {
        let Some((cr, _)) = rest_sf.query(rest_d3[v]) else { return target_p; };
        let min_c = (cr - 0.0035 * s).max(0.00148 * s);
        let max_c = cr.max(0.0018 * s) + 0.0036 * s;
        if let Some((cp, n_p)) = posed_sf.query(target_p) {
            if cp < min_c { return add3(target_p, scale3(n_p, min_c - cp)); }
            if cp > max_c { return sub3(target_p, scale3(n_p, cp - max_c)); }
        }
        target_p
    };

    if is_shout {
        for &v in &all_beard_v {
            let pr = rest_d3[v];
            if pr[0].abs() < 0.036 * s || pr[1] < menton[1] + 0.014 * s || pr[1] > stom[1] + 0.016 * s { continue; }
            let post_w = smoothstep(mc[2] - 0.012 * s, mc[2] - 0.038 * s, pr[2])
                * smoothstep(0.036 * s, 0.046 * s, pr[0].abs())
                * smoothstep(menton[1] + 0.016 * s, stom[1] - 0.002 * s, pr[1]);
            if post_w <= 1e-4 { continue; }
            let sgn = if pr[0] >= 0.0 { 1.0 } else { -1.0 };
            let raw_shift = [-sgn * 0.0022 * s * post_w, -0.0105 * s * post_w, 0.0026 * s * post_w];
            let tan_shift = if let Some((_, n_p)) = posed_sf.query(cur_p[v]) {
                sub3(raw_shift, scale3(n_p, dot3(raw_shift, n_p)))
            } else {
                raw_shift
            };
            cur_p[v] = clamp_tangential(v, add3(cur_p[v], tan_shift));
        }
        for comp in &card_comps {
            let (top_y, bot_y, min_ax, max_ax) = comp.iter().fold(
                (f64::NEG_INFINITY, f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY),
                |(hi, lo, mn, mx), &v| {
                    let p = rest_d3[v];
                    (hi.max(p[1]), lo.min(p[1]), mn.min(p[0].abs()), mx.max(p[0].abs()))
                },
            );
            let span_y = (top_y - bot_y).max(1e-4);
            if top_y >= stom[1] + 0.002 * s && bot_y <= stom[1] - 0.008 * s && (max_ax - min_ax) <= 0.022 * s {
                let outer_w = smoothstep(mc[0] + 0.003 * s, mc[0] + 0.012 * s, 0.5 * (min_ax + max_ax));
                for &v in comp {
                    let pr = rest_d3[v];
                    let sgn = if pr[0] >= 0.0 { 1.0 } else { -1.0 };
                    let fy = ((pr[1] - bot_y) / span_y).clamp(0.0, 1.0);
                    let lift_y = if fy > 0.40 { 0.0038 * s * ((fy - 0.40) / 0.60) } else { 0.0 };
                    let flare_x = sgn * SH_MOD_FLARE * s * outer_w * smoothstep(0.02, 0.35, fy);
                    cur_p[v] = clamp_tangential(v, add3(cur_p[v], [flare_x, lift_y, 0.0]));
                }
                continue;
            }
            if bot_y >= stom[1] - 0.004 * s && min_ax <= 0.016 * s {
                for &v in comp {
                    let pr = rest_d3[v];
                    if pr[0].abs() <= 0.016 * s && pr[2] >= mc[2] - 0.008 * s {
                        let fy = ((pr[1] - bot_y) / span_y).clamp(0.0, 1.0);
                        let tip_w = (1.0 - fy) * (1.0 - smoothstep(0.0, 0.0155 * s, pr[0].abs()));
                        cur_p[v] = clamp_tangential(v, add3(cur_p[v], [0.0, SH_PHIL_LIFT * s * tip_w, 0.0]));
                    }
                }
            }
            if max_ax < 0.028 * s || top_y < menton[1] + 0.012 * s || top_y > stom[1] + 0.016 * s { continue; }
            for &v in comp {
                let pr = rest_d3[v];
                let sgn = if pr[0] >= 0.0 { 1.0 } else { -1.0 };
                let fy = ((pr[1] - bot_y) / span_y).clamp(0.0, 1.0);
                if fy <= 0.25 { continue; }
                let ant_w = (1.0 - smoothstep(mc[2] - 0.004 * s, mc[2] - 0.016 * s, pr[2]))
                    * smoothstep(0.026 * s, 0.034 * s, pr[0].abs())
                    * (1.0 - smoothstep(0.042 * s, 0.052 * s, pr[0].abs()))
                    * ((fy - 0.25) / 0.75);
                if ant_w > 1e-4 {
                    let raw = [-sgn * SH_CHEEK_IN * s * ant_w, SH_CHEEK_UP * s * ant_w, 0.0];
                    let tan_s = if let Some((_, n_p)) = posed_sf.query(cur_p[v]) {
                        sub3(raw, scale3(n_p, dot3(raw, n_p)))
                    } else {
                        raw
                    };
                    cur_p[v] = clamp_tangential(v, add3(cur_p[v], tan_s));
                }
            }
        }
        let fair_v: Vec<usize> = card_comps.iter().flat_map(|c| c.iter().copied())
            .filter(|&v| {
                let p = rest_d3[v];
                p[1] >= menton[1] - 0.024 * s
                    && p[1] <= stom[1] + 0.026 * s
                    && p[0].abs() <= 0.068 * s
                    && p[2] >= mc[2] - 0.052 * s
                    && rest_sf.query(p).is_some_and(|(cr, _)| cr <= 0.0062 * s)
            })
            .collect();
        let rad = 0.0140 * s;
        for _ in 0..4 {
            let disp: Vec<D3> = fair_v.iter().map(|&v| sub3(cur_p[v], rest_d3[v])).collect();
            for (i, &vi) in fair_v.iter().enumerate() {
                let pi = rest_d3[vi];
                let r_eff = if pi[0].abs() >= 0.020 * s || pi[1] < menton[1] + 0.004 * s { rad } else { 0.0105 * s };
                let (mut acc, mut wsum) = (disp[i], 1.0f64);
                for (j, &vj) in fair_v.iter().enumerate() {
                    if i == j { continue; }
                    let pj = rest_d3[vj];
                    let d = norm3(sub3(pi, pj));
                    if d < r_eff {
                        let w = (1.0 - d / r_eff) * 0.65;
                        acc = add3(acc, scale3(disp[j], w));
                        wsum += w;
                    }
                }
                let blended = add3(pi, scale3(acc, 1.0 / wsum));
                let alpha = if pi[0].abs() >= 0.020 * s || pi[1] < menton[1] + 0.004 * s { 0.74 } else { 0.62 };
                cur_p[vi] = clamp_tangential(vi, lerp3_d(cur_p[vi], blended, alpha));
            }
        }
        for _ in 0..2 {
            for &v in &fair_v {
                let pr = rest_d3[v];
                if pr[2] < mc[2] - 0.036 * s || pr[1] < menton[1] + 0.014 * s { continue; }
                let mut q = cur_p[v];
                let ax = q[0].abs();
                if ax < 0.024 * s || ax > 0.052 * s { continue; }
                let y_env = (stom[1] + SH_SLOPE_Y0 * s) - SH_SLOPE_K * (ax - 0.024 * s);
                if q[1] > y_env {
                    q[1] = y_env;
                    cur_p[v] = clamp_tangential(v, q);
                }
            }
        }
        let mut no_plat_f32 = posed_f32.clone();
        for &(nm, w) in spec.weights {
            if (nm == "neckPlatysmaL" || nm == "neckPlatysmaR") && w.abs() > 1e-6 {
                if let Some(mt) = atomic.iter().find(|m| m.name == nm) {
                    for d in &mt.deltas {
                        let vi = d.vert as usize;
                        if vi < nv {
                            for k in 0..3 { no_plat_f32[vi][k] -= d.dpos[k] * w; }
                        }
                    }
                }
            }
        }
        let posed_np_d3: Vec<D3> = (0..nv).map(|vi| {
            let p = f32_d3(no_plat_f32[vi]);
            if has_lbs { vert_skin_affine(mesh, &mats, vi).apply(p) } else { p }
        }).collect();
        let all_tris: Vec<[usize; 3]> = mesh.indices.as_chunks::<3>().0.iter()
            .map(|t| [t[0] as usize, t[1] as usize, t[2] as usize])
            .filter(|&[a, b, c]| a < nv && b < nv && c < nv)
            .collect();
        let vn_r = compute_smooth_skin_normals(&rest_d3, &all_tris, nv);
        let vn_p = compute_smooth_skin_normals(&posed_d3, &all_tris, nv);
        let vn_np = compute_smooth_skin_normals(&posed_np_d3, &all_tris, nv);
        // Exact `craft_v3_beard` V3-3 rest-skin vertex set (`menton - 18 mm .. stom + 140 mm`).
        let v3_sk: Vec<usize> = (0..nv)
            .filter(|&i| is_skin_v[i] && rest_d3[i][1] >= menton[1] - 0.018 && rest_d3[i][1] <= stom[1] + 0.14)
            .collect();
        let np_sk: Vec<usize> = (0..nv)
            .filter(|&i| is_skin_v[i] && rest_d3[i][1] >= menton[1] - 0.14 && rest_d3[i][1] <= stom[1] + 0.14)
            .collect();
        let g_v3 = DenseGrid::from_points(v3_sk.iter().map(|&i| (i, rest_d3[i])), 0.012 * s);
        let g_np_r = DenseGrid::from_points(np_sk.iter().map(|&i| (i, rest_d3[i])), 0.012 * s);
        let g_np = DenseGrid::from_points(np_sk.iter().map(|&i| (i, posed_np_d3[i])), 0.012 * s);
        let r_safe2 = (0.018 * s) * (0.018 * s);
        let near_sk = |q: D3, g: &DenseGrid, list: &[usize], ps: &[D3]| -> Option<usize> {
            let mut best: Option<(usize, f64)> = None;
            g.visit_nb(q, 3, |si| {
                let d = sub3(q, ps[si]);
                let d2 = dot3(d, d);
                if best.is_none_or(|(_, b2)| d2 < b2) { best = Some((si, d2)); }
            });
            if best.is_none_or(|(_, b2)| b2 > r_safe2) {
                for &si in list {
                    let d = sub3(q, ps[si]);
                    let d2 = dot3(d, d);
                    if best.is_none_or(|(_, b2)| d2 < b2) { best = Some((si, d2)); }
                }
            }
            best.map(|(si, _)| si)
        };
        let lumen_ring = super::super::pilus_oral_cone::extract_oral_lumen_ring(mesh, is_skin_v, lm);
        let oral_guard = (lumen_ring.len() >= 4).then(|| {
            let c = scale3(lumen_ring.iter().fold([0.0; 3], |a, &rv| add3(a, posed_d3[rv])), 1.0 / lumen_ring.len() as f64);
            let (rx, ry) = lumen_ring.iter().fold((0.0f64, 0.0f64), |(x, y), &rv| {
                (x.max((posed_d3[rv][0] - c[0]).abs()), y.max((posed_d3[rv][1] - c[1]).abs()))
            });
            (c, rx + 0.0032 * s, ry + 0.0032 * s)
        });
        let s_cap = s.min(1.0);
        for &v in &all_beard_v {
            if let Some((c_or, gx, gy)) = oral_guard {
                let p0 = posed_d3[v];
                let (dx, dy) = (p0[0] - c_or[0], p0[1] - c_or[1]);
                if dx.abs() <= gx && dy.abs() <= gy && p0[2] >= c_or[2] - 0.010 * s {
                    let r = (dx * dx + dy * dy).sqrt();
                    if r > 1e-5 {
                        let (ux, uy) = (dx / r, dy / r);
                        let dp = sub3(cur_p[v], p0);
                        let in_proj = dp[0] * ux + dp[1] * uy;
                        if in_proj < 0.0 {
                            cur_p[v][0] -= in_proj * ux;
                            cur_p[v][1] -= in_proj * uy;
                        }
                    }
                }
            }
            let Some(sr) = near_sk(rest_d3[v], &g_v3, &v3_sk, &rest_d3) else { continue; };
            let cr_v3 = dot3(sub3(rest_d3[v], rest_d3[sr]), vn_r[sr]);
            let cap_sr = if rest_d3[v][1] < menton[1] + 0.002 * s { 0.00265 * s_cap } else { 0.00335 * s_cap };
            let min_loc = rest_sf.query(rest_d3[v]).map(|(cr_l, _)| {
                if cr_l >= 0.0 { cr_l.min(0.00125 * s).max(0.00110 * s) } else { cr_l - 0.00045 * s }
            });
            let cr_np_opt = (rest_d3[v][1] >= menton[1])
                .then(|| near_sk(rest_d3[v], &g_np_r, &np_sk, &rest_d3).map(|sr2| dot3(sub3(rest_d3[v], rest_d3[sr2]), vn_r[sr2])))
                .flatten();
            for it in 0..6 {
                let cp_sr = dot3(sub3(cur_p[v], posed_d3[sr]), vn_p[sr]);
                if cp_sr < cr_v3 - cap_sr { cur_p[v] = add3(cur_p[v], scale3(vn_p[sr], (cr_v3 - cap_sr) - cp_sr)); }
                else if cp_sr > cr_v3 + cap_sr { cur_p[v] = sub3(cur_p[v], scale3(vn_p[sr], cp_sr - (cr_v3 + cap_sr))); }
                if let (Some(min_c), Some((cp_l, n_l))) = (min_loc, posed_sf.query(cur_p[v])) {
                    if cp_l < min_c {
                        let lifted = add3(cur_p[v], scale3(n_l, min_c - cp_l));
                        if it < 3 && (dot3(sub3(lifted, posed_d3[sr]), vn_p[sr]) - cr_v3).abs() > cap_sr + 0.00035 * s_cap {
                            let dmp = lerp3_d(cur_p[v], posed_d3[v], 0.55);
                            cur_p[v] = match posed_sf.query(dmp) {
                                Some((cd, nd)) if cd < min_c => add3(dmp, scale3(nd, min_c - cd)),
                                _ => dmp,
                            };
                        } else {
                            cur_p[v] = lifted;
                        }
                    }
                }
                if let Some(cr_np) = cr_np_opt {
                    let q_np = add3(posed_np_d3[v], sub3(cur_p[v], posed_d3[v]));
                    if let Some(sp2) = near_sk(q_np, &g_np, &np_sk, &posed_np_d3) {
                        let cp2 = dot3(sub3(q_np, posed_np_d3[sp2]), vn_np[sp2]);
                        let cap_np = 0.00365 * s_cap;
                        let shift = if cp2 < cr_np - cap_np { Some((cr_np - cap_np) - cp2) }
                            else if cp2 > cr_np + cap_np { Some((cr_np + cap_np) - cp2) }
                            else { None };
                        if let Some(ds) = shift {
                            if it < 2 && dot3(vn_p[sr], vn_np[sp2]) < 0.55 {
                                cur_p[v] = lerp3_d(cur_p[v], posed_d3[v], 0.55);
                            } else {
                                cur_p[v] = add3(cur_p[v], scale3(vn_np[sp2], ds));
                            }
                        }
                    }
                }
            }
            let hard_cap = 0.00385 * s_cap;
            let cp_end = dot3(sub3(cur_p[v], posed_d3[sr]), vn_p[sr]);
            if (cp_end - cr_v3).abs() > hard_cap {
                let tgt = cr_v3 + (cp_end - cr_v3).signum() * hard_cap;
                cur_p[v] = add3(cur_p[v], scale3(vn_p[sr], tgt - cp_end));
            }
            if let Some(cr_np) = cr_np_opt {
                let q_np = add3(posed_np_d3[v], sub3(cur_p[v], posed_d3[v]));
                if let Some(sp2) = near_sk(q_np, &g_np, &np_sk, &posed_np_d3) {
                    let cp2 = dot3(sub3(q_np, posed_np_d3[sp2]), vn_np[sp2]);
                    let cap_np2 = 0.00410 * s_cap;
                    if cp2 < cr_np - cap_np2 { cur_p[v] = add3(cur_p[v], scale3(vn_np[sp2], (cr_np - cap_np2) - cp2)); }
                    else if cp2 > cr_np + cap_np2 { cur_p[v] = sub3(cur_p[v], scale3(vn_np[sp2], cp2 - (cr_np + cap_np2))); }
                    let cp_f = dot3(sub3(cur_p[v], posed_d3[sr]), vn_p[sr]);
                    if (cp_f - cr_v3).abs() > 0.00398 * s_cap {
                        let tgt = cr_v3 + (cp_f - cr_v3).signum() * (0.00398 * s_cap);
                        cur_p[v] = add3(cur_p[v], scale3(vn_p[sr], tgt - cp_f));
                    }
                }
            }
        }
    } else {
        for comp in &card_comps {
            let (top_y, bot_y, min_ax, max_ax) = comp.iter().fold(
                (f64::NEG_INFINITY, f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY),
                |(hi, lo, mn, mx), &v| {
                    let p = rest_d3[v];
                    (hi.max(p[1]), lo.min(p[1]), mn.min(p[0].abs()), mx.max(p[0].abs()))
                },
            );
            let span_y = (top_y - bot_y).max(1e-4);
            if top_y >= stom[1] + 0.002 * s && bot_y <= stom[1] - 0.008 * s && (max_ax - min_ax) <= 0.022 * s {
                let col_in = 1.0 - smoothstep(mc[0] + 0.002 * s, mc[0] + 0.016 * s, 0.5 * (min_ax + max_ax));
                for &v in comp {
                    let pr = rest_d3[v];
                    let sgn = if pr[0] >= 0.0 { 1.0 } else { -1.0 };
                    let fy = ((pr[1] - bot_y) / span_y).clamp(0.0, 1.0);
                    let t_low = smoothstep(0.0, 1.0, (0.66 - fy) / 0.52);
                    let dx = -sgn * OO_LOW_TUCK * (0.58 + 0.42 * col_in) * t_low * s;
                    let dy = -0.0018 * t_low * s;
                    cur_p[v] = clamp_tangential(v, add3(cur_p[v], [dx, dy, 0.0]));
                }
            } else if top_y <= stom[1] - 0.003 * s && top_y >= stom[1] - 0.016 * s && min_ax <= mc[0] + 0.013 * s {
                for &v in comp {
                    let pr = rest_d3[v];
                    let sgn = if pr[0] >= 0.0 { 1.0 } else { -1.0 };
                    let fy = ((pr[1] - bot_y) / span_y).clamp(0.0, 1.0);
                    let lat_tuck = -sgn * 0.0046 * smoothstep(0.010 * s, 0.026 * s, pr[0].abs()) * s;
                    cur_p[v] = clamp_tangential(v, add3(cur_p[v], [lat_tuck, 0.0034 * fy * s, 0.0]));
                }
            }
        }
        let cy_oo = stom[1] - 0.0038 * s;
        let c_flat = 0.0052 * s;
        let rx_eq = OO_RX_EQ * s;
        let ry_up = OO_RY_UP * s;
        let ry_dn = 0.0252 * s;
        for _ in 0..3 {
            for &v in &all_beard_v {
                let pr = rest_d3[v];
                if pr[0].abs() > 0.035 * s || pr[2] < mc[2] - 0.010 * s || pr[1] < menton[1] + 0.006 * s || pr[1] > stom[1] + 0.030 * s {
                    continue;
                }
                let mut q = cur_p[v];
                let yc = q[1] - 0.062 * (q[2] - stom[2]);
                let dy = yc - cy_oo;
                let ry = if dy >= 0.0 { ry_up } else { ry_dn };
                if dy.abs() >= ry { continue; }
                let u = (dy.abs() / ry).clamp(0.0, 1.0);
                let u2 = u * u;
                let u6 = u2 * u2 * u2;
                let x_req = c_flat + (rx_eq - c_flat) * (1.0 - u6).max(0.0).sqrt();
                let ax = q[0].abs();
                if ax < x_req {
                    let y_req_abs = if ax <= c_flat {
                        ry
                    } else {
                        let ux = ((ax - c_flat) / (rx_eq - c_flat)).clamp(0.0, 1.0);
                        ry * dmath::exp_f64(dmath::ln_f64((1.0 - ux * ux).max(1e-9)) / 6.0)
                    };
                    let need_dy = (y_req_abs - dy.abs()).max(0.0);
                    let need_dx = (x_req - ax).max(0.0);
                    if dy >= 0.0 && need_dy <= need_dx * 1.15 {
                        q[1] += need_dy;
                    } else if dy < 0.0 && need_dy <= need_dx * 1.15 {
                        q[1] -= need_dy;
                    } else {
                        let sgn = if q[0].abs() > 1e-5 {
                            if q[0] >= 0.0 { 1.0 } else { -1.0 }
                        } else if pr[0] >= 0.0 { 1.0 } else { -1.0 };
                        q[0] = sgn * x_req;
                    }
                    cur_p[v] = clamp_tangential(v, q);
                }
            }
        }
        let sub_rim_v: Vec<usize> = all_beard_v.iter().copied()
            .filter(|&v| {
                let p = rest_d3[v];
                p[0].abs() <= 0.026 * s && p[1] >= stom[1] - 0.018 * s && p[1] <= stom[1] - 0.002 * s && p[2] >= mc[2] - 0.012 * s
            })
            .collect();
        let f_dx = OO_SUB_FAIR_DX * s;
        for _ in 0..5 {
            let prev_y: Vec<f64> = sub_rim_v.iter().map(|&v| cur_p[v][1]).collect();
            for (i, &vi) in sub_rim_v.iter().enumerate() {
                let pi = rest_d3[vi];
                let (mut sy, mut ws) = (prev_y[i], 1.0f64);
                for (j, &vj) in sub_rim_v.iter().enumerate() {
                    if i == j { continue; }
                    let pj = rest_d3[vj];
                    let dx = (pi[0] - pj[0]).abs();
                    if dx < f_dx && (pi[1] - pj[1]).abs() < 0.0024 * s && (pi[2] - pj[2]).abs() < 0.0055 * s {
                        let w = (1.0 - dx / f_dx) * 0.85;
                        sy += prev_y[j] * w;
                        ws += w;
                    }
                }
                let mut q = cur_p[vi];
                q[1] = sy / ws;
                cur_p[vi] = clamp_tangential(vi, q);
            }
        }
    }

    let inv_w = 1.0 / spec.target_weight.max(0.1);
    let mut out = BTreeMap::new();
    for &v in &all_beard_v {
        let dp_p = sub3(cur_p[v], posed_d3[v]);
        if norm3(dp_p) <= 1e-5 { continue; }
        let dr = if has_lbs { vert_skin_affine(mesh, &mats, v).invert_vec(dp_p).unwrap_or(dp_p) } else { dp_p };
        out.insert(v, [(dr[0] * inv_w) as f32, (dr[1] * inv_w) as f32, (dr[2] * inv_w) as f32]);
    }
    out
}

#[inline]
fn lerp3_d(a: D3, b: D3, t: f64) -> D3 {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}
