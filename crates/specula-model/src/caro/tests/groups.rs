//! DISTANCE_FIELDS.md 7.16, build item (A): a group of parts with its own join width. Checks 1
//! and 4 to 14 of 7.16 (h), and its seeded faults of the plumbing, each seen failing. Every
//! test is seeded and deterministic.

use super::*;
use crate::nervus::cujus::{Rule, Whose};

/// A bone along +Y of length 1 with no flesh of its own, carrying balls of radius `r` with
/// their centres at `(x, t, 0)` for each `(t, x)` of `at`.
fn balls(at: &[(f64, f64)], r: f32, smooth: f32, groups: &[Group]) -> Result<Flesh, CaroError> {
    let sized: Vec<(f64, f64, f32)> = at.iter().map(|&(t, x)| (t, x, r)).collect();
    sized_balls(&sized, smooth, groups)
}

/// [`balls`] with each ball's own radius.
fn sized_balls(at: &[(f64, f64, f32)], smooth: f32, groups: &[Group]) -> Result<Flesh, CaroError> {
    let bone = Bone { forms: Vec::new(), head: [0.0, 0.0, 0.0], tail: [0.0, 1.0, 0.0], side: None, square: 2.0, sections: Vec::new() };
    let swells: Vec<Swell> = at.iter().map(|&(t, x, r)| Swell { bone: 0, at: [t as f32, x as f32, 0.0], radii: [r, r, r] }).collect();
    Flesh::with_groups(&[bone], &swells, smooth, 0.1, &[], groups)
}

fn group(members: &[usize], width: f32) -> Group {
    Group { members: members.iter().map(|&s| PartOf::Swell(s)).collect(), width }
}

/// The first point from `from` along `dir` where the field is above 0 (by halving, to 1e-9 m),
/// the field being at most 0 at `from`.
fn first_out(f: &Flesh, from: D3, dir: D3, most: f64) -> f64 {
    let at = |s: f64| f.value(f3(add(from, dscale(dir, s))));
    assert!(at(0.0) <= 0.0, "the search starts inside: {}", at(0.0));
    let n = 4000;
    let mut lo = 0.0;
    for i in 1..=n {
        let s = most * f64::from(i) / f64::from(n);
        if at(s) > 0.0 {
            let mut hi = s;
            for _ in 0..60 {
                let mid = 0.5 * (lo + hi);
                if at(mid) > 0.0 {
                    hi = mid;
                } else {
                    lo = mid;
                }
            }
            return 0.5 * (lo + hi);
        }
        lo = s;
    }
    panic!("no point outside within {most} m");
}

/// Check 1 (and the closed form check 4 reads): two balls of radius `r`, a gap `g` apart, joined
/// at the metric width `w`: on the plane between them the surface is at
/// `√((r + w/4)² − (r + g/2)²)` from their axis.
fn web(r: f64, g: f64, w: f64) -> f64 {
    let (a, b) = (r + 0.25 * w, r + 0.5 * g);
    (a * a - b * b).sqrt()
}

/// The web of balls 0 and 1 (centres on the Y axis at `t0` and `t0 + 2r + g`) found on the
/// field, against [`web`] at `w`: the difference over the tolerance (at most 1 holds).
fn web_error(f: &Flesh, r: f64, g: f64, w: f64, t0: f64) -> f64 {
    let mid = [0.0, t0 + r + 0.5 * g, 0.0];
    let found = first_out(f, mid, [1.0, 0.0, 0.0], r);
    let want = web(r, g, w);
    // The field's slack over the surface's slope across the plane (`ρ / (r + w/4)`).
    let slope = want / (r + 0.25 * w);
    let tol = 2.0 * f64::from(f.slack(f3(mid))) / slope + 1e-7;
    (found - want).abs() / tol
}

const R: f64 = 0.05;
const K: f32 = 0.02;
const W: f32 = 0.012;
const GAP: f64 = 0.004;

/// Check 1: two balls in a named group of width `w`, and the same two in no group at `K`.
fn two_balls_case() -> Result<(), String> {
    let (t0, t1) = (0.3, 0.3 + 2.0 * R + GAP);
    let grouped = balls(&[(t0, 0.0), (t1, 0.0)], R as f32, K, &[group(&[0, 1], W)]).map_err(|e| e.to_string())?;
    let plain = balls(&[(t0, 0.0), (t1, 0.0)], R as f32, K, &[]).map_err(|e| e.to_string())?;
    // The balls are where they were put (each reads its radius inside at its centre).
    for (i, t) in [t0, t1].into_iter().enumerate() {
        let v = grouped.part_field(i, [0.0, t as f32, 0.0]);
        if (f64::from(v) + R).abs() > 1e-6 {
            return Err(format!("ball {i} reads {v} at its centre"));
        }
    }
    let n = grouped.named()[0];
    if n.ratio > 1.0 + 1e-5 || f64::from(n.value_width) < f64::from(W) * (1.0 - 1e-5) || !grouped.two_levels() || grouped.divisor() != 1.0 {
        return Err(format!("a round pair's group: {n:?}, two levels {}, divisor {}", grouped.two_levels(), grouped.divisor()));
    }
    let e = web_error(&grouped, R, GAP, f64::from(W), t0);
    let c = web_error(&plain, R, GAP, f64::from(K), t0);
    if e > 1.0 || c > 1.0 {
        return Err(format!("the web: {e} of its tolerance at the group's width, {c} at the body's"));
    }
    // Bridged iff `g ≤ w/2`: on the axis between them the value is `g/2 − k/4`.
    for (g, bridged) in [(0.5 * f64::from(W) - 2e-4, true), (0.5 * f64::from(W) + 2e-4, false)] {
        let f = balls(&[(t0, 0.0), (t0 + 2.0 * R + g, 0.0)], R as f32, K, &[group(&[0, 1], W)]).map_err(|e| e.to_string())?;
        let v = f.value([0.0, (t0 + R + 0.5 * g) as f32, 0.0]);
        let want = 0.5 * g - 0.25 * f64::from(W);
        if (v <= 0.0) != bridged || (f64::from(v) - want).abs() > 1e-6 {
            return Err(format!("a gap of {g}: value {v} between the balls, {want} by the closed form"));
        }
    }
    Ok(())
}

#[test]
fn two_balls_in_a_group_web_and_bridge_at_its_width() {
    two_balls_case().unwrap();
}

/// Check 4: a pair inside a group at `w` webs at `w`; the same pair with one inside the group
/// (with a far ball, so that the group has two parts) and one outside it webs at the body's `K`.
fn outer_case() -> Result<(), String> {
    let (t0, t1) = (0.3, 0.3 + 2.0 * R + GAP);
    let far = (0.9, 0.0);
    let inside = balls(&[(t0, 0.0), (t1, 0.0), far], R as f32, K, &[group(&[0, 1], W)]).map_err(|e| e.to_string())?;
    let across = balls(&[(t0, 0.0), (t1, 0.0), far], R as f32, K, &[group(&[0, 2], W)]).map_err(|e| e.to_string())?;
    let (a, b) = (web_error(&inside, R, GAP, f64::from(W), t0), web_error(&across, R, GAP, f64::from(K), t0));
    if a > 1.0 || b > 1.0 {
        return Err(format!("the web inside the group {a}, across its border {b}, of their tolerances"));
    }
    Ok(())
}

#[test]
fn a_pair_across_a_groups_border_joins_at_the_bodys_width() {
    outer_case().unwrap();
}

/// Check 5: what has no named group is as it was: the two levels only where a seam is, every
/// group's base the body's width, and a group of one part changing no value, reach or divisor.
#[test]
fn a_body_with_no_named_group_is_as_it_was() {
    let mut r = Rng(0x0716_0005);
    for _ in 0..40 {
        let f = random_flesh(&mut r);
        assert_eq!(f.two_levels(), f.seams() > 0);
        assert!(f.named().is_empty() && (0..MAX_PARTS).all(|g| f.group_width(g) == f.smooth()));
    }
    for name in BODIES {
        let f = jointed(name);
        assert_eq!(f.two_levels(), f.seams() > 0, "{name}");
    }
    // A named group of one part: the same field, bit for bit.
    let at = [(0.3, 0.0), (0.3 + 2.0 * R + GAP, 0.0), (0.6, 0.03)];
    let plain = balls(&at, R as f32, K, &[]).unwrap();
    let one = balls(&at, R as f32, K, &[group(&[1], W)]).unwrap();
    assert!(!one.two_levels() && one.reach() == plain.reach() && one.divisor() == plain.divisor());
    for _ in 0..20_000 {
        let x = [r.range(-0.1, 0.1) as f32, r.range(0.2, 0.7) as f32, r.range(-0.1, 0.1) as f32];
        assert_eq!(one.value(x).to_bits(), plain.value(x).to_bits(), "at {x:?}");
    }
}

/// Check 6: the body's parts and the group's members in any order give the same values, bit
/// for bit.
#[test]
fn a_groups_members_in_any_order_give_the_same_bits() {
    let at = [(0.3, 0.0), (0.3 + 2.0 * R + GAP, 0.0), (0.42, 0.07), (0.7, 0.0)];
    let base = balls(&at, R as f32, K, &[group(&[0, 1, 2], W)]).unwrap();
    // The members listed in another order; the body's swells listed backwards (part `i` is then
    // swell `3 − i`), its group named so.
    let listed = balls(&at, R as f32, K, &[group(&[2, 0, 1], W)]).unwrap();
    let back: Vec<(f64, f64)> = at.iter().rev().copied().collect();
    let reversed = balls(&back, R as f32, K, &[group(&[1, 3, 2], W)]).unwrap();
    assert_eq!((base.named()[0].ratio, base.named()[0].value_width), (reversed.named()[0].ratio, reversed.named()[0].value_width));
    let mut r = Rng(0x0716_0006);
    for _ in 0..50_000 {
        let x = [r.range(-0.1, 0.12) as f32, r.range(0.2, 0.8) as f32, r.range(-0.1, 0.1) as f32];
        let v = base.value(x).to_bits();
        assert_eq!(v, listed.value(x).to_bits(), "members' order at {x:?}");
        assert_eq!(v, reversed.value(x).to_bits(), "parts' order at {x:?}");
    }
}

/// A random chain of two to five round rods (bent or run straight on, so that some joints make
/// seams) with up to two swells, and named groups made of whole groups of the jointed body (so
/// that no seam crosses a border), at random widths. `None` where the body is refused.
/// A body's makings: bones, swells, width, keep, joints and named groups.
type Makings = (Vec<Bone>, Vec<Swell>, f32, f32, Vec<Joint>, Vec<Group>);

fn grouped_chain(r: &mut Rng) -> Option<Makings> {
    let n = 2 + r.pick(4);
    let mut head = [r.range(-0.2, 0.2), r.range(-0.2, 0.2), r.range(-0.2, 0.2)];
    let mut dir = r.dir();
    let mut bones = Vec::new();
    let mut parents = Vec::new();
    for i in 0..n {
        let tail = add(head, dscale(dir, r.log(0.03, 0.3)));
        bones.push(rod(head, tail, r.log(0.01, 0.06) as f32));
        parents.push(i.checked_sub(1));
        head = tail;
        if r.unit() < 0.5 {
            let side = r.dir();
            let across = dsub(side, dscale(dir, ddot(side, dir)));
            if dlen(across) > 1e-3 {
                let (s, c) = dmath::sin_cos_f64(r.range(0.0, 90.0) * dmath::PI / 180.0);
                dir = add(dscale(dir, c), dscale(across, s / dlen(across)));
                dir = dscale(dir, 1.0 / dlen(dir));
            }
        }
    }
    let swells: Vec<Swell> = (0..r.pick(3)).map(|_| random_swell(r, n)).collect();
    let smooth = r.range(0.004, 0.04) as f32;
    let keep = r.range(0.01, 0.1) as f32;
    let joints = joints_of(&bones, &parents);
    let f = Flesh::jointed(&bones, &swells, smooth, keep, &joints).ok()?;
    // Whole groups of the jointed body, one or two named groups.
    let mut groups = Vec::new();
    let mut taken = vec![false; f.parts()];
    for _ in 0..1 + r.pick(2) {
        let mut members = Vec::new();
        for g in 0..f.parts() {
            if !taken[g] && (0..f.parts()).any(|i| usize::from(f.part_group(i)) == g) && r.unit() < 0.6 {
                for i in (0..f.parts()).filter(|&i| usize::from(f.part_group(i)) == g) {
                    taken[i] = true;
                    members.push(f.part_of(i));
                }
            }
        }
        if members.len() >= 2 {
            groups.push(Group { members, width: (f64::from(smooth) * r.unit()) as f32 });
        }
    }
    (!groups.is_empty()).then_some((bones, swells, smooth, keep, joints, groups))
}

fn grouped_bodies(seed: u64, count: usize) -> Vec<Flesh> {
    let mut r = Rng(seed);
    let mut out = Vec::new();
    while out.len() < count {
        if let Some((bones, swells, smooth, keep, joints, groups)) = grouped_chain(&mut r) {
            if let Ok(f) = Flesh::with_groups(&bones, &swells, smooth, keep, &joints, &groups) {
                out.push(f);
            }
        }
    }
    out
}

/// The two-level join in `f64` from the parts' values, apart from the code: each group at its
/// base width, then the groups at the body's, held and divided (a body with no seam).
fn ref_two_levels(f: &Flesh, x: V3) -> f64 {
    let n = f.parts();
    let mut outer = Vec::new();
    for g in 0..n {
        let vals: Vec<f64> = (0..n).filter(|&i| usize::from(f.part_group(i)) == g).map(|i| f64::from(f.part_field(i, x))).collect();
        if !vals.is_empty() {
            outer.push(ref_blend(&vals, f64::from(f.group_width(g))));
        }
    }
    ref_blend(&outer, f64::from(f.smooth())).min(f64::from(f.keep())) / f64::from(f.divisor())
}

/// Check 7 (and 11 through `with_keep`): random bodies with named groups, with and without
/// seams: the two levels and the grouped reach are taken, the culled value is the whole bit for
/// bit, the field changes no faster than the distance over a million pairs, and on a body with
/// no seam the value is the two-level reference's within its rounding.
fn bound_and_cull_case(through_keep: bool) -> Result<(usize, usize), String> {
    let mut r = Rng(if through_keep { 0x0716_0011 } else { 0x0716_0007 });
    let (mut pairs, mut seamed) = (0usize, 0usize);
    for body in grouped_bodies(if through_keep { 0x0716_1011 } else { 0x0716_1007 }, 50) {
        let f = if through_keep {
            let keep = r.range(0.01, 0.1) as f32;
            let kept = body.with_keep(keep).map_err(|e| e.to_string())?;
            // The same body built at that keep has the same reach.
            let grown = cull_reach(f64::from(keep), f64::from(body.smooth()), true);
            if kept.reach() != grown {
                return Err(format!("with_keep's reach {} against the grouped reach {grown}", kept.reach()));
            }
            kept
        } else {
            body
        };
        let k = f64::from(f.smooth());
        if !f.two_levels() || f.reach() != cull_reach(f64::from(f.keep()), k, true) {
            return Err(format!("a body with a named group of {} parts: two levels {}, reach {}", f.named()[0].members, f.two_levels(), f.reach()));
        }
        seamed += usize::from(f.seams() > 0);
        for _ in 0..20_000 {
            let x = near(&mut r, &f);
            let (v, w) = (f.value(x), f.whole(x));
            if v.to_bits() != w.to_bits() {
                return Err(format!("culled {v}, whole {w} at {x:?}"));
            }
            let y = f3(add(d3(x), dscale(r.dir(), r.log(1e-5, 4.0 * k))));
            let d = dist(x, y);
            let room = d * (1.0 + 1e-6) + f64::from(f.slack(x)) + f64::from(f.slack(y));
            if (f64::from(f.value(y)) - f64::from(v)).abs() > room {
                return Err(format!("the field changes by {} over {d} between {x:?} and {y:?}", f64::from(f.value(y)) - f64::from(v)));
            }
            pairs += 1;
            if f.seams() == 0 {
                let e = (f64::from(v) - ref_two_levels(&f, x)).abs();
                if e > 1e-6 + 1e-5 * f64::from(v).abs() {
                    return Err(format!("the value {v} is {e} from the two-level reference at {x:?}"));
                }
            }
        }
    }
    Ok((pairs, seamed))
}

#[test]
fn a_body_with_named_groups_keeps_the_bound_and_the_cull() {
    let (pairs, seamed) = bound_and_cull_case(false).unwrap();
    assert!(pairs >= 1_000_000 && seamed >= 5, "{pairs} pairs, {seamed} bodies with seams");
}

#[test]
fn with_keep_takes_the_grouped_reach() {
    bound_and_cull_case(true).unwrap();
}

/// Three rods along Z at `(x, y)` = `(±(r + a), 0)` (A, B: a named group of two at `w`) and
/// `(0, r + c)` (C, its own group), radius `r`: the label of bone A at the origin, where A and
/// B read `a` and C `c`.
fn label_case() -> Result<(Whose, f64), String> {
    let (r, k) = (0.04f64, 0.02f32);
    let a = 0.03;
    let c = a - 1.1 * f64::from(k);
    let rods = [rod([r + a, 0.0, -0.5], [r + a, 0.0, 0.5], r as f32), rod([-(r + a), 0.0, -0.5], [-(r + a), 0.0, 0.5], r as f32), rod([0.0, r + c, -0.5], [0.0, r + c, 0.5], r as f32)];
    let g = Group { members: vec![PartOf::Bone(0), PartOf::Bone(1)], width: k };
    let f = Flesh::with_groups(&rods, &[], k, 0.1, &[], &[g]).map_err(|e| e.to_string())?;
    let share = f.shares([0.0, 0.0, 0.0]).share[0];
    let mut rule = Rule::of(&f, 0).ok_or("bone A has flesh")?;
    Ok((rule.label([0.0, 0.0, 0.0], 0.0).whose, share))
}

/// Check 8: a part of another group reading between `K` and `2K` below a member of a named group
/// (no seam) that keeps a share does not make the point another's.
#[test]
fn whose_surface_takes_the_grouped_rule_for_a_named_group() {
    let (whose, share) = label_case().unwrap();
    // A keeps a share there: its group's value is `a − k_g/4`, under `K` above C's.
    assert!(share > 0.0, "bone A has no share");
    assert_ne!(whose, Whose::Another);
}

/// Check 9 and 14: the refusals, each by name.
#[test]
fn a_named_group_is_refused_by_name() {
    let at = [(0.3, 0.0), (0.42, 0.0)];
    let code = |groups: &[Group]| balls(&at, R as f32, K, groups).err().map(|e| e.code);
    assert_eq!(code(&[group(&[0, 1], W), group(&[1], W)]), Some("group_part"), "a part in two groups");
    assert_eq!(code(&[group(&[0, 5], W)]), Some("group_part"), "an unknown part");
    assert_eq!(code(&[Group { members: vec![PartOf::Bone(0), PartOf::Swell(0)], width: W }]), Some("group_part"), "a bone with no flesh");
    assert_eq!(code(&[group(&[], W)]), Some("group_part"), "a group of none");
    for w in [-1e-4, K + 1e-4, f32::NAN, f32::INFINITY] {
        assert_eq!(code(&[group(&[0, 1], w)]), Some("group_width"), "width {w}");
    }
    let e = balls(&at, R as f32, K, &[group(&[0, 1], K + 1e-4)]).unwrap_err();
    assert_eq!((e.group, e.measured, e.limits), (Some(0), Some(f64::from(K + 1e-4)), Some((0.0, f64::from(K)))));
    // B7: `3 k_g / 2` over a thin bone's `m_min / L`.
    let thin = [rod([0.0, 0.0, 0.0], [0.0, 0.3, 0.0], 0.002), rod([0.1, 0.0, 0.0], [0.1, 0.3, 0.0], 0.03)];
    let g = Group { members: vec![PartOf::Bone(0), PartOf::Bone(1)], width: K };
    let e = Flesh::with_groups(&thin, &[], K, 0.1, &[], &[g]).unwrap_err();
    assert_eq!((e.code, e.bone, e.group), ("group_regime", Some(0), Some(0)));
    // A seam across a border: two rods run straight on, one of them in a group.
    let run = [rod([0.0, 0.0, 0.0], [0.0, 0.2, 0.0], 0.03), rod([0.0, 0.2, 0.0], [0.0, 0.4, 0.0], 0.03), rod([0.2, 0.0, 0.0], [0.2, 0.2, 0.0], 0.03)];
    let joints = joints_of(&run, &[None, Some(0), None]);
    assert!(Flesh::jointed(&run, &[], K, 0.1, &joints).unwrap().seams() == 1);
    let g = Group { members: vec![PartOf::Bone(1), PartOf::Bone(2)], width: W };
    let e = Flesh::with_groups(&run, &[], K, 0.1, &joints, std::slice::from_ref(&g)).unwrap_err();
    assert_eq!((e.code, e.bone, e.measured, e.group), ("group_seam_across", Some(0), Some(1.0), Some(0)));
    // That joint given the body's width makes no seam, and the group builds.
    let at_k: Vec<Joint> = joints.iter().map(|j| Joint { smooth: Some(K), ..*j }).collect();
    let f = Flesh::with_groups(&run, &[], K, 0.1, &at_k, std::slice::from_ref(&g)).unwrap();
    assert_eq!(f.seams(), 0);
    // Check 14: refused by `joint_smooth` where `K` is over both bones' reaches.
    let slim = [rod([0.0, 0.0, 0.0], [0.0, 0.2, 0.0], 0.005), rod([0.0, 0.2, 0.0], [0.0, 0.4, 0.0], 0.005), rod([0.2, 0.0, 0.0], [0.2, 0.2, 0.0], 0.005)];
    let at_k: Vec<Joint> = joints_of(&slim, &[None, Some(0), None]).iter().map(|j| Joint { smooth: Some(K), ..*j }).collect();
    let narrow = Group { width: 0.003, ..g };
    let e = Flesh::with_groups(&slim, &[], K, 0.1, &at_k, &[narrow]).unwrap_err();
    assert_eq!(e.code, "joint_smooth");
}

/// Check 10: a crease of a group (two balls of radius 0.2 m whose surfaces cross at 60°, at
/// `w` = 3 mm) with a ball outside the group: within `K` of the crease's bottom the body's
/// surface lies past the group's alone; farther than its band (`μ K`, 1 for a ball) the two are
/// the same bits about the bottom.
#[test]
fn the_body_fills_past_a_groups_crease_only_within_the_band() {
    let (r, w, k) = (0.2f64, 0.003f32, 0.02f32);
    let h = r * 3.0f64.sqrt() / 2.0;
    let pair = [(0.5 - h, 0.0), (0.5 + h, 0.0)];
    let named = [group(&[0, 1], w)];
    let alone = balls(&pair, r as f32, k, &named).unwrap();
    let up = [0.0, 0.5, 0.0];
    let bottom = first_out(&alone, up, [1.0, 0.0, 0.0], r);
    let want = web(r, -2.0 * (r - h), f64::from(w));
    assert!((bottom - want).abs() < 1e-4, "the crease's bottom {bottom}, by the closed form {want}");
    let at = f3(add(up, [bottom, 0.0, 0.0]));
    let with = |value: f64| {
        let rd = 0.02;
        let mut b: Vec<(f64, f64, f32)> = pair.iter().map(|&(t, x)| (t, x, r as f32)).collect();
        b.push((0.5, bottom + value + rd, rd as f32));
        sized_balls(&b, k, &named).unwrap()
    };
    // Its value at the bottom 10 mm: the body fills past the group's crease.
    let near_ = with(0.010);
    assert!(f64::from(near_.value(at)) < -f64::from(near_.slack(at)) - 1e-4, "the body at the group's bottom: {}", near_.value(at));
    // Past the band (`μ K` = 20 mm, and the room the points below move): the same bits.
    let far = with(0.025);
    for i in 0..=40 {
        let x = f3(add(up, [bottom - 0.002 + 1e-4 * f64::from(i), 0.0, 0.0]));
        assert_eq!(far.value(x).to_bits(), alone.value(x).to_bits(), "at {x:?}");
    }
}

/// Check 12: [`Flesh::shares`] on a named group with no seam takes the two levels and the
/// group's width: its value is the field's (within the `f32` join's rounding) and its width the
/// group's.
fn shares_case() -> Result<(), String> {
    let (t0, t1) = (0.3, 0.3 + 2.0 * R + GAP);
    let f = balls(&[(t0, 0.0), (t1, 0.0), (0.9, 0.0)], R as f32, K, &[group(&[0, 1], W)]).map_err(|e| e.to_string())?;
    let mut r = Rng(0x0716_0012);
    for _ in 0..2000 {
        let x = [r.range(-0.06, 0.06) as f32, r.range(0.35, 0.4) as f32, r.range(-0.06, 0.06) as f32];
        let s = f.shares(x);
        let v = f64::from(f.value(x));
        if !s.grouped || s.width[0] != f.named()[0].value_width || (s.value.min(f64::from(f.keep())) - v).abs() > 1e-6 {
            return Err(format!("shares at {x:?}: grouped {}, width {}, value {} against {v}", s.grouped, s.width[0], s.value));
        }
    }
    Ok(())
}

#[test]
fn the_shares_of_a_seamless_named_group_take_its_width() {
    shares_case().unwrap();
}

/// Check 13: a group of width 0 is the union of its members, and its shares step where two
/// tie.
#[test]
fn a_group_of_width_nothing_is_the_union() {
    let (t0, t1) = (0.3, 0.3 + 2.0 * R + GAP);
    let f = balls(&[(t0, 0.0), (t1, 0.0), (0.9, 0.0)], R as f32, K, &[group(&[0, 1], 0.0)]).unwrap();
    let mut r = Rng(0x0716_0013);
    for _ in 0..20_000 {
        let x = [r.range(-0.06, 0.06) as f32, r.range(0.25, 0.5) as f32, r.range(-0.06, 0.06) as f32];
        let u = f.part_field(0, x).min(f.part_field(1, x));
        // Ball 2 is far: past `K` above both, so the outer join is the group's value.
        assert_eq!(f.value(x).to_bits(), u.min(f.keep()).to_bits(), "at {x:?}");
    }
    let tie = f.shares([0.0, (t0 + R + 0.5 * GAP) as f32, 0.0]);
    assert!(tie.step, "a tie of two at width 0 is a step");
    let off = f.shares([0.0, (t0 + R) as f32, 0.0]);
    assert_eq!((off.share[0], off.share[1]), (1.0, 0.0));
}

/// The softening's check: three rods run straight on in one named group at `k_g`, their two
/// joints given widths of nearly `k_g`: where both seams act the group's width stays at least
/// `k_g (1 − 1/16)` (softened at an eighth of `k_g`, not of `K`).
fn softening_case() -> Result<(), String> {
    let r = 0.02f32;
    let chain = [rod([0.0, 0.0, 0.0], [0.0, 0.2, 0.0], r), rod([0.0, 0.2, 0.0], [0.0, 0.212, 0.0], r), rod([0.0, 0.212, 0.0], [0.0, 0.4, 0.0], r)];
    let g = Group { members: vec![PartOf::Bone(0), PartOf::Bone(1), PartOf::Bone(2)], width: 0.5 * K };
    let probe = Flesh::with_groups(&chain, &[], K, 0.1, &[], std::slice::from_ref(&g)).map_err(|e| e.to_string())?;
    let kg = probe.named()[0].value_width;
    let joints: Vec<Joint> = joints_of(&chain, &[None, Some(0), Some(1)]).iter().map(|j| Joint { smooth: Some(0.99 * kg), ..*j }).collect();
    let f = Flesh::with_groups(&chain, &[], K, 0.1, &joints, &[g]).map_err(|e| e.to_string())?;
    if f.seams() != 2 || f.group_width(0) != kg {
        return Err(format!("{} seams, base {}", f.seams(), f.group_width(0)));
    }
    for i in 0..=12 {
        let x = [0.0, 0.2 + 0.001 * i as f32, 0.0];
        let w = f.width_at(x);
        if f64::from(w) < f64::from(kg) * (1.0 - 1.0 / 16.0) || w > kg {
            return Err(format!("the group's width {w} at {x:?}, its base {kg}"));
        }
    }
    Ok(())
}

#[test]
fn a_named_groups_seams_soften_at_an_eighth_of_its_width() {
    softening_case().unwrap();
}

/// Each seeded fault of 7.16's plumbing fails its check.
#[test]
fn every_seeded_fault_of_the_plumbing_fails_its_check() {
    let d = GroupFaults::default();
    type Case = (&'static str, GroupFaults, fn() -> bool);
    let cases: [Case; 6] = [
        ("the switch on the seams (check 7)", GroupFaults { on_seams: true, ..d }, || bound_and_cull_case(false).is_err()),
        ("the switch on the seams (check 8)", GroupFaults { on_seams: true, ..d }, || label_case().ok().map(|l| l.0) == Some(Whose::Another)),
        ("the softening at K/8", GroupFaults { soft_at_k: true, ..d }, || softening_case().is_err()),
        ("the outer join at the group's width (check 4)", GroupFaults { outer_at_group: true, ..d }, || outer_case().is_err()),
        ("with_keep on the seams (check 11)", GroupFaults { keep_on_seams: true, ..d }, || bound_and_cull_case(true).is_err()),
        ("shares' base at K (check 12)", GroupFaults { shares_base_k: true, ..d }, || shares_case().is_err()),
    ];
    for (name, faults, fails) in cases {
        assert!(with_group_faults(faults, fails), "the seeded fault {name} passed its check");
    }
}

/// A body naming a group is refused by the enclosure of the exact field until R17 and R18 take
/// it (7.16 P6).
#[test]
fn the_enclosure_refuses_a_named_group() {
    let f = balls(&[(0.3, 0.0), (0.42, 0.0)], R as f32, K, &[group(&[0, 1], W)]).unwrap();
    let e = crate::inclusio::Body::of(&f).unwrap_err();
    assert_eq!((e.code, e.groups), ("named_group", 1));
}
