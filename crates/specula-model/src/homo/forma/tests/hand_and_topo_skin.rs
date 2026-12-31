//! Hand 8-sided Greiner/ANSUR caliper, deep cup-flexion web compression, topological digit
//! provenance, sex-specific `2D:4D` ratio, and orbital fornix invariance unit tests.

use specula_corpus::Body;

use super::super::*;

#[test]
fn hand_8sided_calipers_hold_greiner_pip_breadths_and_ansur_hand_breadth() {
    let body = Body::with_build(Sex::Male, 1.80, -0.25).unwrap();
    let man = Homo::new(&body, &crate::homo::SHAPING);
    let style = BodyStyleOverrides { hands: true, head_detail: true, ..BodyStyleOverrides::default() };
    let built = build_styled(&man, 1, &style).unwrap();
    let hl = &built.hand_l;
    let hand_b = BONE_HAND_L;
    let hand_base = built.rig.bones.len() - HAND_BONE_COUNT;
    let pos = &built.body.positions;
    let jts = &built.body_joints;
    let wts = &built.body_weights;
    let wsum = |vi: usize, targets: &[u8]| -> f64 {
        jts[vi]
            .iter()
            .zip(&wts[vi])
            .filter(|(b, _)| targets.contains(b))
            .map(|(_, &w)| f64::from(w) / 255.0)
            .sum()
    };
    let to3 = |p: V3| [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])];
    let wrist = hl.wrist;
    let mid1 = hl.digits[2].joints[0];
    let idx1 = hl.digits[1].joints[0];
    let pnk1 = hl.digits[4].joints[0];
    let hand_ax = unit(sub(mid1, wrist));
    let across = unit(sub(idx1, pnk1));
    let palm_len = dot(sub(mid1, wrist), hand_ax);
    let mut hb_lo = f64::INFINITY;
    let mut hb_hi = f64::NEG_INFINITY;
    let mut all_f_bones = vec![hand_b];
    for di in 1..5 {
        let b0 = (hand_base + di * 3) as u8;
        all_f_bones.extend_from_slice(&[b0, b0 + 1, b0 + 2]);
    }
    for (vi, &p32) in pos.iter().enumerate() {
        if wsum(vi, &all_f_bones) < 0.45 || wsum(vi, &[hand_b]) < 0.40 {
            continue;
        }
        let d = sub(to3(p32), wrist);
        let along = dot(d, hand_ax);
        if (along - palm_len).abs() <= 0.014 {
            let a = dot(d, across);
            hb_lo = hb_lo.min(a);
            hb_hi = hb_hi.max(a);
        }
    }
    let hand_breadth_mm = (hb_hi - hb_lo) * 1000.0;

    // Greiner (1991) male PIP breadths scaled to this body's `hand_breadth`: ~23.0, 22.5, 21.4, 19.2 mm.
    let hand_data = manus::Hand::of(&man).unwrap();
    let names = ["index", "middle", "ring", "little"];
    let mut pip_errs = Vec::new();
    for fi in 0..4 {
        let b0 = (hand_base + (fi + 1) * 3) as u8;
        let f_bones = [b0, b0 + 1, b0 + 2];
        let dc = &hl.digits[fi + 1];
        let ax0 = unit(sub(dc.joints[1], dc.joints[0]));
        let u0 = unit(sub(across, scale(ax0, dot(across, ax0))));
        let slice_w = |center: D3, half_l: f64| -> f64 {
            let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
            for (vi, &p32) in pos.iter().enumerate() {
                if wsum(vi, &f_bones) < 0.45 {
                    continue;
                }
                let d = sub(to3(p32), center);
                if dot(d, ax0).abs() > half_l {
                    continue;
                }
                let u = dot(d, u0);
                lo = lo.min(u);
                hi = hi.max(u);
            }
            (hi - lo) * 1000.0
        };
        let pip_mm = slice_w(dc.joints[1], 0.0035);
        let sh_mm = slice_w(lerp3(dc.joints[0], dc.joints[1], 0.5), 0.0035);
        let want_pip = hand_data.fingers[fi].breadths[0] * 1000.0;
        pip_errs.push((names[fi], pip_mm, want_pip, sh_mm));
    }

    // X-ray diagnose thumb-index web edge compression under spear/cup flexion pose!
    let mut rots = Vec::new();
    let curl = 85.7f64;
    for fi in 0..4usize {
        let b0 = (hand_base + 15 + (fi + 1) * 3) as u8;
        rots.push((b0, [curl * 0.72, 0.0, 0.0]));
        rots.push((b0 + 1, [curl, 0.0, 0.0]));
        rots.push((b0 + 2, [curl * 0.62, 0.0, 0.0]));
    }
    let tb0 = (hand_base + 15) as u8;
    rots.push((tb0, [24.0, -32.0, -18.0]));
    rots.push((tb0 + 1, [36.0, 0.0, 0.0]));
    rots.push((tb0 + 2, [32.0, 0.0, 0.0]));
    let posed = built.pose(&rots);
    let hr = hl.mirrored();
    let th_mcp = hr.digits[0].joints[1];
    let ix_mcp = hr.digits[1].joints[0];
    let wc = lerp3(th_mcp, ix_mcp, 0.5);
    let wr = (0.65 * norm(sub(ix_mcp, th_mcp))).max(0.015);
    let mut worst_edges: Vec<(f64, f64, f64, String, usize, usize)> = Vec::new();
    for (ti, &t) in built.body.tris.iter().enumerate() {
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        let cent = scale(add(add(to3(pos[a]), to3(pos[b])), to3(pos[c])), 1.0 / 3.0);
        if norm(sub(cent, wc)) > wr {
            continue;
        }
        let lp = built.body_tri_loops.get(ti).and_then(|o| o.clone()).unwrap_or_default();
        for (u, v) in [(a, b), (b, c), (c, a)] {
            let l0 = norm(sub(to3(pos[u]), to3(pos[v])));
            if l0 > 1e-4 {
                let l1 = norm(sub(to3(posed.body.positions[u]), to3(posed.body.positions[v])));
                worst_edges.push((l1 / l0, l0 * 1000.0, l1 * 1000.0, lp.clone(), u, v));
            }
        }
    }
    worst_edges.sort_by(|x, y| x.0.total_cmp(&y.0));

    // Thumb IP breadth (matching `diagnostic_anthro.rs::joint_breadth_thumb_ip_mm`).
    let tb0 = hand_base as u8;
    let t_bones = [tb0, tb0 + 1, tb0 + 2];
    let th_dc = &hl.digits[0];
    let t_ax = unit(sub(th_dc.joints[2], th_dc.joints[1]));
    let palm_n = unit(cross(hand_ax, across));
    let tu = unit(cross(t_ax, palm_n));
    let (mut t_lo, mut t_hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for (vi, &p32) in pos.iter().enumerate() {
        if wsum(vi, &t_bones) < 0.45 {
            continue;
        }
        let d = sub(to3(p32), th_dc.joints[2]);
        if dot(d, t_ax).abs() > 0.0040 {
            continue;
        }
        let u = dot(d, tu);
        t_lo = t_lo.min(u);
        t_hi = t_hi.max(u);
    }
    let thumb_ip_mm = (t_hi - t_lo) * 1000.0;
    let mean_flare = pip_errs.iter().map(|(_, pip, _, sh)| pip / sh.max(1.0)).sum::<f64>() / pip_errs.len() as f64;

    assert!((85.0..=93.0).contains(&hand_breadth_mm), "hand_breadth_mm={hand_breadth_mm:.2} out of 89 +- 4");
    for (name, pip_mm, want_pip, sh_mm) in pip_errs {
        assert!(
            (pip_mm - want_pip).abs() <= 1.2,
            "{name} PIP breadth {pip_mm:.2} mm deviates from Greiner target {want_pip:.2} mm (> 1.2 mm)"
        );
        assert!(pip_mm > sh_mm * 1.04, "{name} PIP ({pip_mm:.2}) should flare over shaft ({sh_mm:.2})");
    }
    assert!(
        (1.12..=1.18).contains(&mean_flare),
        "knuckle_over_shaft_ratio={mean_flare:.3} outside natural athletic 1.12..=1.18 band"
    );
    assert!(
        (21.5..=23.2).contains(&thumb_ip_mm),
        "thumb_ip_mm={thumb_ip_mm:.2} outside natural muscular 21.5..=23.2 mm band"
    );
    let min_web_ratio = worst_edges.first().map_or(1.0, |e| e.0);
    assert!(
        min_web_ratio >= 0.55,
        "thumb-index web min edge ratio {min_web_ratio:.3} < 0.55 under deep 85.7 deg cup flexion"
    );
}

#[test]
fn topo_skin_digit_provenance_and_orbital_fornix_invariance() {
    let digit_of_loop = |lp: &str| -> Option<usize> {
        match lp {
            "hand.thumb_ip" | "hand.thumb_dist" => Some(0),
            "hand.index_pip" | "hand.index_dip" => Some(1),
            "hand.middle_pip" | "hand.middle_dip" => Some(2),
            "hand.ring_pip" | "hand.ring_dip" => Some(3),
            "hand.little_pip" | "hand.little_dip" => Some(4),
            _ => None,
        }
    };

    // 1. Strict zero cross-digit bone bleed across both Hero and Standard tiers and wide/slender hands.
    for (hero_detail, slender) in [(false, 0.70), (false, 1.45), (true, 0.70), (true, 1.45)] {
        let man = Homo::new(&Body::typical(Sex::Male), &crate::homo::SHAPING);
        let style = BodyStyleOverrides {
            head_detail: hero_detail,
            limb_slender: slender,
            hands: true,
            expressions_full: true,
            ..BodyStyleOverrides::default()
        };
        let built = build_styled(&man, 1, &style).unwrap();
        let hand_base = built.rig.bones.len() - HAND_BONE_COUNT;
        let mut checked = 0usize;
        for (ti, &t) in built.body.tris.iter().enumerate() {
            let Some(lp) = built.body_tri_loops.get(ti).and_then(|o| o.as_deref()) else { continue };
            let Some(d_own) = digit_of_loop(lp) else { continue };
            for &vid in &t {
                let vi = vid as usize;
                let is_left = built.body.positions[vi][0] >= 0.0;
                let side_off = if is_left { 0usize } else { 15usize };
                for (&jb, &wb) in built.body_joints[vi].iter().zip(&built.body_weights[vi]) {
                    if wb == 0 || (jb as usize) < hand_base {
                        continue;
                    }
                    let rel = jb as usize - hand_base;
                    assert_eq!(
                        rel / 15,
                        side_off / 15,
                        "cross-hand bone bleed on {lp} (hero={hero_detail}, slender={slender})"
                    );
                    let d_got = (rel % 15) / 3;
                    assert_eq!(
                        d_got, d_own,
                        "cross-digit hijack on {lp}: expected digit {d_own}, got digit {d_got} weight {wb} (hero={hero_detail}, slender={slender})"
                    );
                    checked += 1;
                }
            }
        }
        assert!(checked > 200, "expected >200 checked free-digit vertices (got {checked})");
    }

    // 2. Sex-specific `2D:4D` index-to-ring chain length ratio on built `HandFrame` (`0.975` M, `1.000` F).
    let chain_len = |dc: &DigitChain| {
        norm(sub(dc.joints[1], dc.joints[0]))
            + norm(sub(dc.joints[2], dc.joints[1]))
            + norm(sub(dc.joints[3], dc.joints[2]))
    };
    let m_built = build(&Homo::new(&Body::typical(Sex::Male), &crate::homo::SHAPING), 1).unwrap();
    let f_built = build(&Homo::new(&Body::typical(Sex::Female), &crate::homo::SHAPING), 1).unwrap();
    let m_2d4d = chain_len(&m_built.hand_l.digits[1]) / chain_len(&m_built.hand_l.digits[3]);
    let f_2d4d = chain_len(&f_built.hand_l.digits[1]) / chain_len(&f_built.hand_l.digits[3]);
    assert!((m_2d4d - 0.975).abs() < 1e-9, "male 2D:4D ratio={m_2d4d}");
    assert!((f_2d4d - 1.000).abs() < 1e-9, "female 2D:4D ratio={f_2d4d}");

    // 3. Orbital fornix (`face.eye_socket`) topological binding stays active across >2x eyeball radius span.
    for eye_r in [0.0085f64, 0.0165f64] {
        let mut style = BodyStyleOverrides {
            head_detail: true,
            expressions_full: true,
            ..BodyStyleOverrides::default()
        };
        style.head_style.face = caput::FaceOverrides::new()
            .set("eye.radius", eye_r)
            .set("eye.opening", eye_r * 2.2);
        let built = build_styled(&Homo::new(&Body::typical(Sex::Female), &crate::homo::SHAPING), 1, &style).unwrap();
        let (mut up_fornix_cnt, mut lo_fornix_cnt) = (0usize, 0usize);
        for (ti, &t) in built.body.tris.iter().enumerate() {
            if built.body_tri_loops.get(ti).and_then(|o| o.as_deref()) != Some("face.eye_socket") {
                continue;
            }
            for &vid in &t {
                let vi = vid as usize;
                for (&jb, &wb) in built.body_joints[vi].iter().zip(&built.body_weights[vi]) {
                    if wb >= 15 && (jb == BONE_EYELID_L || jb == BONE_EYELID_R) {
                        up_fornix_cnt += 1;
                    }
                    if wb >= 15 && (jb == BONE_EYELID_LO_L || jb == BONE_EYELID_LO_R) {
                        lo_fornix_cnt += 1;
                    }
                }
            }
        }
        assert!(up_fornix_cnt >= 24, "upper orbital fornix froze at eye.radius={eye_r} (cnt={up_fornix_cnt})");
        assert!(lo_fornix_cnt >= 24, "lower orbital fornix froze at eye.radius={eye_r} (cnt={lo_fornix_cnt})");
    }
}
