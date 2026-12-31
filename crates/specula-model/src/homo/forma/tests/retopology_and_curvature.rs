//! Phase-8 pure-quad manifoldness, valence/pole, `MAX_PART_TRIANGLES` ceiling, hit-zone quad
//! integrity, and cotangent mean-curvature pole fairness unit tests.

use std::collections::{BTreeMap, BTreeSet};

use specula_corpus::Body;

use super::super::*;

#[test]
fn phase8_organic_retopology_density_and_pole_audit() {
    let body = Body::with_build(Sex::Male, 1.80, -0.25).unwrap();
    let man = Homo::new(&body, &crate::homo::SHAPING);
    let style = BodyStyleOverrides {
        head_detail: true,
        muscle: 0.85,
        hands: true,
        expressions_full: true,
        ..BodyStyleOverrides::default()
    };
    let raw_lm = HeadLandmarks::of_default(&man).unwrap();
    let sub_b = subdivided_body(&man, raw_lm.clone(), 1, &style).unwrap();
    let refined_quad = sub_b.mesh.head_refined_quad_mesh(&sub_b.lm, &sub_b.sk);

    // 1. Audit pure-quad manifoldness & exact quad valence on the refined mesh.
    let mut edge_cnt: BTreeMap<(usize, usize), usize> = BTreeMap::new();
    let mut v_val = vec![0usize; refined_quad.verts.len()];
    let mut v_loops: Vec<BTreeSet<&str>> = vec![BTreeSet::new(); refined_quad.verts.len()];
    let mut loop_edges: BTreeMap<&str, Vec<f64>> = BTreeMap::new();
    let mut loop_tris: BTreeMap<&str, usize> = BTreeMap::new();
    let mut adj_pairs: BTreeSet<(&str, &str)> = BTreeSet::new();

    for (qi, &q) in refined_quad.quads.iter().enumerate() {
        let lp = refined_quad
            .quad_loops
            .get(qi)
            .copied()
            .and_then(|id| refined_quad.loop_names.get(id as usize))
            .map_or("", String::as_str);
        *loop_tris.entry(lp).or_default() += 2;
        for &v in &q {
            v_loops[v].insert(lp);
        }
        for k in 0..4 {
            let (a, b) = (q[k], q[(k + 1) % 4]);
            *edge_cnt.entry((a.min(b), a.max(b))).or_default() += 1;
            let len_mm = norm(sub(refined_quad.verts[a].pos, refined_quad.verts[b].pos)) * 1000.0;
            loop_edges.entry(lp).or_default().push(len_mm);
        }
    }
    let mut open_edges = 0usize;
    let mut non_manifold = 0usize;
    for (&(u, v), &cnt) in &edge_cnt {
        if cnt == 1 {
            open_edges += 1;
        } else if cnt > 2 {
            non_manifold += 1;
        }
        v_val[u] += 1;
        v_val[v] += 1;
    }
    for vl in &v_loops {
        let ls: Vec<&str> = vl.iter().copied().collect();
        for i in 0..ls.len() {
            for j in (i + 1)..ls.len() {
                adj_pairs.insert((ls[i], ls[j]));
            }
        }
    }
    let mut max_val = 0usize;
    let mut high_val_verts = Vec::new();
    let mut crit_poles = Vec::new();
    let mut neck_poles = 0usize;
    let is_crit = |l: &str| {
        l.contains("mouth_commissure")
            || l.contains("mouth_upper_lip")
            || l.contains("mouth_lower_lip")
            || l.contains("eyelid_upper")
            || l.contains("eyelid_lower")
            || (l.starts_with("hand.") && (l.ends_with("_pip") || l.ends_with("_dip") || l.contains("thumb_ip")))
    };
    for (vi, &val) in v_val.iter().enumerate() {
        if val == 0 {
            continue;
        }
        max_val = max_val.max(val);
        if val > 5 {
            let p = refined_quad.verts[vi].pos;
            high_val_verts.push((val, [p[0] * 1000.0, p[1] * 1000.0, p[2] * 1000.0], v_loops[vi].clone()));
        }
        if val != 4 {
            if v_loops[vi].contains("face.neck") {
                neck_poles += 1;
            }
            if let Some(&cl) = v_loops[vi].iter().find(|&&l| is_crit(l)) {
                let p = refined_quad.verts[vi].pos;
                crit_poles.push((val, cl, [p[0] * 1000.0, p[1] * 1000.0, p[2] * 1000.0]));
            }
        }
    }

    let built = build_styled(&man, 1, &style).unwrap();
    let total_tris = built.body.triangle_count();
    let _ = (&high_val_verts, &loop_tris);

    let mut med_mm: BTreeMap<&str, f64> = BTreeMap::new();
    for (lp, mut lens) in loop_edges {
        lens.sort_by(f64::total_cmp);
        let m = lens[lens.len() / 2];
        med_mm.insert(lp, m);
    }
    let mut ratios: Vec<(f64, &str, &str, f64, f64)> = adj_pairs
        .into_iter()
        .filter_map(|(a, b)| {
            let (ma, mb) = (*med_mm.get(a)?, *med_mm.get(b)?);
            Some((ma.max(mb) / ma.min(mb).max(1e-6), a, b, ma, mb))
        })
        .collect();
    ratios.sort_by(|x, y| y.0.total_cmp(&x.0));

    assert!(total_tris < 81_920, "body tris {total_tris} must stay strictly under MAX_PART_TRIANGLES (81_920)");
    assert_eq!(open_edges, 0, "refined body mesh must be watertight");
    assert_eq!(non_manifold, 0, "refined body mesh must be manifold");
    assert!(max_val <= 5, "max quad valence {max_val} > 5");
    assert_eq!(crit_poles.len(), 0, "expected 0 poles on critical margins, found {}", crit_poles.len());
    assert!(neck_poles <= 4, "neck_poles {neck_poles} > 4");
    let max_adj = ratios.first().map_or(1.0, |r| r.0);
    assert!(
        max_adj <= 2.20,
        "max adjacent loop edge ratio {max_adj:.3}x > 2.20x; top={:?}",
        &ratios[..ratios.len().min(5)]
    );

    // Verify ALL major Hero body variants (body + eyes = recipe `parts[0]`) stay strictly
    // under MAX_PART_TRIANGLES (81_920), including `muscle == 0.0`, P5 Female, and P95 Male.
    let spearm_part = built.body.triangle_count() + built.eyes.triangle_count();
    let male_def = build_styled(&Homo::new(&Body::typical(Sex::Male), &crate::homo::SHAPING), 1, &style).unwrap();
    let female_def = build_styled(&Homo::new(&Body::typical(Sex::Female), &crate::homo::SHAPING), 1, &style).unwrap();
    let p5_f = build_styled(&Homo::new(&Body::with_build(Sex::Female, 1.53, -0.8).unwrap(), &crate::homo::SHAPING), 1, &style).unwrap();
    let p95_m = build_styled(&Homo::new(&Body::with_build(Sex::Male, 1.88, 0.8).unwrap(), &crate::homo::SHAPING), 1, &style).unwrap();
    let mut no_muscle = style.clone();
    no_muscle.muscle = 0.0;
    let m0_def = build_styled(&Homo::new(&Body::typical(Sex::Male), &crate::homo::SHAPING), 1, &no_muscle).unwrap();
    let mut anime_style = BodyStyleOverrides::anime();
    anime_style.head_detail = true;
    anime_style.hands = true;
    anime_style.expressions_full = true;
    let anime_def = build_styled(&Homo::new(&Body::typical(Sex::Female), &crate::homo::SHAPING), 1, &anime_style).unwrap();
    for (lbl, b) in [
        ("spearman_180", &built),
        ("male_typ", &male_def),
        ("female_typ", &female_def),
        ("p5_female", &p5_f),
        ("p95_male", &p95_m),
        ("male_muscle0", &m0_def),
        ("anime_f", &anime_def),
    ] {
        let part_tris = b.body.triangle_count() + b.eyes.triangle_count();
        assert!(part_tris < 81_920, "{lbl} head_detail part0 tris {part_tris} >= 81920 (body={}, eyes={})", b.body.triangle_count(), b.eyes.triangle_count());
    }
    assert!(spearm_part < 81_920, "spearman head_detail part0 tris {spearm_part} >= 81920");
}

#[test]
fn topo_flow_quad_zones_and_curvature_fairness_gates() {
    let body = Body::with_build(Sex::Male, 1.80, -0.25).unwrap();
    let man = Homo::new(&body, &crate::homo::SHAPING);
    let style = BodyStyleOverrides {
        head_detail: true,
        muscle: 0.85,
        hands: true,
        expressions_full: true,
        ..BodyStyleOverrides::default()
    };
    let built = build_styled(&man, 1, &style).unwrap();
    let pos = &built.body.positions;
    let tris = &built.body.tris;
    let tags = &built.body.tags;
    let loops = &built.body_tri_loops;
    let zones = &built.body.zones;

    // 1. Zero quad pairs diagonally split across hit-zone `SubmeshIR` boundaries (`split_zone_quads == 0`).
    for qi in 0..(tris.len() / 2) {
        assert_eq!(
            zones[2 * qi],
            zones[2 * qi + 1],
            "quad {qi} split across zones {} vs {}",
            zones[2 * qi],
            zones[2 * qi + 1]
        );
    }

    // 2. Exact organic-skin (`TAG_FACE`) quad valence & cotangent mean-curvature pole audit (`curvature_sight.rs`).
    let is_micro = |name: &str| {
        let l = name.to_ascii_lowercase();
        l.contains("oral_cavity")
            || l.contains("eye_socket")
            || l == "face.ear"
            || l == "face.ear_root"
            || l.ends_with(".ear")
            || l.contains("hand.nails")
            || l.contains("fingertip")
            || l.contains("thumb_dist")
            || l.contains("limb.foot")
            || l.starts_with("foot.")
    };
    let nv = pos.len();
    let mut lap = vec![[0.0f64; 3]; nv];
    let mut area = vec![0.0f64; nv];
    let mut nacc = vec![[0.0f64; 3]; nv];
    let mut edge_cnt: BTreeMap<(usize, usize), usize> = BTreeMap::new();
    let mut diag_edges: BTreeSet<(usize, usize)> = BTreeSet::new();
    let mut v_loops: Vec<BTreeSet<String>> = vec![BTreeSet::new(); nv];
    let mut org_v = vec![false; nv];
    let mut micro_v = vec![false; nv];
    let mut nose_v = vec![false; nv];

    for qi in 0..(tris.len() / 2) {
        if tags[2 * qi] == TAG_FACE && tags[2 * qi + 1] == TAG_FACE {
            let (t0, t1) = (tris[2 * qi], tris[2 * qi + 1]);
            for &u in &t0 {
                for &v in &t1 {
                    if u != v && t0.contains(&v) && t1.contains(&u) {
                        diag_edges.insert(((u as usize).min(v as usize), (u as usize).max(v as usize)));
                    }
                }
            }
        }
    }

    for (ti, &t) in tris.iter().enumerate() {
        if tags[ti] != TAG_FACE {
            continue;
        }
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        org_v[a] = true;
        org_v[b] = true;
        org_v[c] = true;
        if let Some(ln) = loops[ti].as_deref() {
            for w in [a, b, c] {
                v_loops[w].insert(ln.to_owned());
            }
            if is_micro(ln) {
                micro_v[a] = true;
                micro_v[b] = true;
                micro_v[c] = true;
            } else if ln == "face.nose" {
                nose_v[a] = true;
                nose_v[b] = true;
                nose_v[c] = true;
            }
        }
        let pa = [f64::from(pos[a][0]), f64::from(pos[a][1]), f64::from(pos[a][2])];
        let pb = [f64::from(pos[b][0]), f64::from(pos[b][1]), f64::from(pos[b][2])];
        let pc = [f64::from(pos[c][0]), f64::from(pos[c][1]), f64::from(pos[c][2])];
        let rn = cross(sub(pb, pa), sub(pc, pa));
        let dbl_a = norm(rn);
        if dbl_a <= 1e-14 {
            continue;
        }
        let tri_a = 0.5 * dbl_a;
        for w in [a, b, c] {
            area[w] += tri_a / 3.0;
            for k in 0..3 {
                nacc[w][k] += rn[k];
            }
        }
        for (_i, j, k, pi, pj, pk) in [(a, b, c, pa, pb, pc), (b, c, a, pb, pc, pa), (c, a, b, pc, pa, pb)] {
            let cot_i = (dot(sub(pj, pi), sub(pk, pi)) / dbl_a).clamp(-50.0, 50.0);
            let djk = sub(pk, pj);
            for ax in 0..3 {
                lap[j][ax] += cot_i * djk[ax];
                lap[k][ax] -= cot_i * djk[ax];
            }
            *edge_cnt.entry((j.min(k), j.max(k))).or_default() += 1;
        }
    }

    let mut qdeg = vec![0usize; nv];
    let mut border = vec![false; nv];
    for (&(u, v), &cnt) in &edge_cnt {
        if cnt == 1 {
            border[u] = true;
            border[v] = true;
        }
        if !diag_edges.contains(&(u, v)) {
            qdeg[u] += 1;
            qdeg[v] += 1;
        }
    }

    let mut max_skin_val = 0usize;
    let mut neck_poles = 0usize;
    let mut pole_spikes = Vec::new();
    for vi in 0..nv {
        if !org_v[vi] || border[vi] || area[vi] <= 1e-12 {
            continue;
        }
        max_skin_val = max_skin_val.max(qdeg[vi]);
        let nl = norm(nacc[vi]);
        let nh = if nl > 1e-16 { scale(nacc[vi], 1.0 / nl) } else { [0.0, 1.0, 0.0] };
        let h_val = (-dot(scale(lap[vi], 1.0 / (4.0 * area[vi])), nh)).abs();
        let is_pole = qdeg[vi] > 0 && qdeg[vi] != 4;
        if is_pole && v_loops[vi].contains("face.neck") {
            neck_poles += 1;
        }
        let is_nostril = nose_v[vi] && nh[1] < -0.35;
        if is_pole && !micro_v[vi] && !is_nostril {
            pole_spikes.push(h_val);
        }
    }
    pole_spikes.sort_by(|a, b| b.total_cmp(a));
    let pole_p99 = pole_spikes[pole_spikes.len() / 100];
    assert!(max_skin_val <= 5, "max_organic_skin_valence {max_skin_val} > 5");
    assert!(neck_poles <= 4, "neck_collar_pole_count {neck_poles} > 4");
    assert!(pole_p99 <= 250.0, "pole_curvature_spike_p99 {pole_p99:.2} > 250.0");
}
