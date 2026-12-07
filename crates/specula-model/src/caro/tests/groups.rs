//! DISTANCE_FIELDS.md 7.16, build items (A) and (B): a group of parts with its own join width,
//! and its ratio from P6's per-piece bound. Checks 1, 2
//! and 4 to 14 of 7.16 (h), and the seeded faults of the plumbing and of the ratio, each seen
//! failing. Every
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
    let n = grouped.named()[0].clone();
    if n.ratio > 1.0 + 1e-5 || n.value_width.is_none_or(|kg| f64::from(kg) < f64::from(W) * (1.0 - 1e-5)) || !grouped.two_levels() || grouped.divisor() != 1.0 {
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
    // Each case of a bad member by its own code, the other group by `other`, nothing in `measured`.
    let e = balls(&at, R as f32, K, &[group(&[0, 1], W), group(&[1], W)]).unwrap_err();
    assert_eq!((e.code, e.swell, e.group, e.other, e.measured), ("group_part_in_two", Some(1), Some(1), Some(0), None), "a part in two groups");
    let e = balls(&at, R as f32, K, &[group(&[0, 1, 0], W)]).unwrap_err();
    assert_eq!((e.code, e.swell, e.group, e.other, e.measured), ("group_part_twice", Some(0), Some(0), None, None), "twice in one group");
    assert_eq!(code(&[group(&[0, 5], W)]), Some("group_part_unknown"), "an unknown swell");
    assert_eq!(code(&[Group { members: vec![PartOf::Bone(3), PartOf::Swell(0)], width: W }]), Some("group_part_unknown"), "an unknown bone");
    assert_eq!(code(&[Group { members: vec![PartOf::Bone(0), PartOf::Swell(0)], width: W }]), Some("group_part_no_flesh"), "a bone with no flesh");
    let e = balls(&at, R as f32, K, &[group(&[], W)]).unwrap_err();
    assert_eq!((e.code, e.group, e.measured), ("group_empty", Some(0), None), "a group of none");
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
    assert_eq!((e.code, e.bone, e.other, e.measured, e.group), ("group_seam_across", Some(0), Some(1), None, Some(0)));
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
        if !s.grouped || Some(s.width[0]) != f.named()[0].value_width || (s.value.min(f64::from(f.keep())) - v).abs() > 1e-6 {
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
    let kg = probe.named()[0].value_width.ok_or("a group of three is not inert")?;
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

/// A quotient worked in `f64` and rounded to `f32` by hand, apart from the code's `up` and
/// `down`: the nearest `f32`, stepped once where it lies on the wrong side.
fn rounded(q: f64, upward: bool) -> f32 {
    let f = q as f32;
    match (upward, f64::from(f).partial_cmp(&q)) {
        (true, Some(std::cmp::Ordering::Less)) => f.next_up(),
        (false, Some(std::cmp::Ordering::Greater)) => f.next_down(),
        _ => f,
    }
}

/// Review 7, fix 1: the safe ratio and `k_g` bit for bit against sums worked here in `f64` from
/// the parts' stored numbers. A swell of radii 1:3 (`μ = r_max / r_min`, 3 to within its stored
/// radii's outward rounding), and a flat bone (sections 30 by 10 mm: since (B) `μ = L / q`, P6's
/// per-piece bound, under its safe `L R₀ / m_min`, which is reported beside it; at least 3), each
/// beside a round ball; `k_g = ↓(w / μ)`, which rounding up would not give, and `μ` rounded up,
/// which rounding down would not give.
fn ratio_case() -> Result<(), String> {
    let flat = Bone { forms: Vec::new(), head: [0.0, 0.0, 0.0], tail: [0.0, 0.4, 0.0], side: None, square: 2.0, sections: vec![[0.0, 0.03, 0.01], [1.0, 0.03, 0.01]] };
    let carrier = Bone { forms: Vec::new(), head: [0.5, 0.0, 0.0], tail: [0.5, 1.0, 0.0], side: None, square: 2.0, sections: Vec::new() };
    let swells = [
        Swell { bone: 1, at: [0.3, 0.0, 0.0], radii: [0.01, 0.03, 0.02] },
        Swell { bone: 1, at: [0.6, 0.0, 0.0], radii: [0.02; 3] },
        Swell { bone: 1, at: [0.9, 0.0, 0.0], radii: [0.015; 3] },
    ];
    let w = 0.01f32;
    let bones = [flat, carrier];
    // Parts: the flat bone 0, then swells 0 to 2 as 1 to 3.
    let groups = [Group { members: vec![PartOf::Bone(0), PartOf::Swell(2)], width: w }, group(&[0, 1], w)];
    let f = Flesh::with_groups(&bones, &swells, K, 0.1, &[], &groups).map_err(|e| e.to_string())?;
    let s = shaft(&bones[0], 0, end_slopes(&bones, &[])[0]).map_err(|e| e.to_string())?;
    let safe_bone = rounded(f64::from(s.lip) * f64::from(s.radius) / f64::from(s.least), true).max(1.0);
    // (B): a round section of one size all along, no tilted end: `L / q` of its stored `q`
    // (`max(1, q) / min(1, q)`) with its spare of 10⁻⁶, rounded up; below the safe ratio, so it
    // is the one used.
    let q = f64::from(s.pieces[0].q[0]);
    let exact = f64::from(s.lip) / q * (1.0 + RATIO_SPARE);
    let mu_bone = rounded(exact, true);
    if mu_bone >= safe_bone || rounded(exact, false) == mu_bone || s.cap != [0.0, 0.0] {
        return Err(format!("the case does not hold (B): per-piece {mu_bone}, safe {safe_bone}, exact {exact}, caps {:?}", s.cap));
    }
    // The swell's stored radii are rounded outward by `egg`, so its `μ` is a little over 3.
    let e = egg(&bones, &swells[0], 0).map_err(|e| e.to_string())?;
    let mu_egg = rounded(f64::from(e.most) / f64::from(e.least), true);
    let want = [(mu_bone, 0usize), (mu_egg, 1usize)];
    if !(3.0..=3.000_01).contains(&mu_egg) || mu_bone < 3.0 {
        return Err(format!("the hand sums: swell {mu_egg}, flat bone {mu_bone}"));
    }
    let g0 = &f.named()[0];
    let bone_facts = g0.parts.iter().find(|r| r.part == 0).ok_or("no facts for the flat bone")?;
    if g0.safe_ratio.to_bits() != safe_bone.to_bits() || bone_facts.safe.to_bits() != safe_bone.to_bits() || g0.parts.len() != 2 {
        return Err(format!("the safe ratio reported: {g0:?}, by hand {safe_bone}"));
    }
    for (i, &(mu, part)) in want.iter().enumerate() {
        let n = f.named()[i].clone();
        let q = f64::from(w) / f64::from(mu);
        let kg = rounded(q, false);
        if kg == rounded(q, true) {
            return Err(format!("group {i}: w / μ = {q} is an f32, so the rounding is not held"));
        }
        if n.ratio.to_bits() != mu.to_bits() || n.ratio_part != part || n.value_width.map(f32::to_bits) != Some(kg.to_bits()) {
            return Err(format!("group {i}: {n:?}, by hand μ {mu} (part {part}), k_g {kg}"));
        }
    }
    Ok(())
}

#[test]
fn the_safe_ratio_and_the_value_width_are_pinned_by_hand() {
    ratio_case().unwrap();
}

/// Review 7, fix 2: a body naming a group of two balls, and elsewhere two rods run straight on (a
/// seam) in no named group: that seam's group keeps the body's width as its base, and near it
/// width and value are the same bits as the same body naming no group.
fn unnamed_seam_case() -> Result<(), String> {
    let carrier = Bone { forms: Vec::new(), head: [1.0, 0.0, 0.0], tail: [1.0, 1.0, 0.0], side: None, square: 2.0, sections: Vec::new() };
    let run = [rod([0.0, 0.0, 0.0], [0.0, 0.2, 0.0], 0.03), rod([0.0, 0.2, 0.0], [0.0, 0.4, 0.0], 0.03), carrier];
    let joints = joints_of(&run, &[None, Some(0), None]);
    let swells = [Swell { bone: 2, at: [0.3, 0.0, 0.0], radii: [R as f32; 3] }, Swell { bone: 2, at: [(0.3 + 2.0 * R + GAP) as f32, 0.0, 0.0], radii: [R as f32; 3] }];
    let plain = Flesh::jointed(&run, &swells, K, 0.1, &joints).map_err(|e| e.to_string())?;
    let named = Flesh::with_groups(&run, &swells, K, 0.1, &joints, &[group(&[0, 1], W)]).map_err(|e| e.to_string())?;
    let g = usize::from(named.part_group(0));
    if plain.seams() != 1 || named.seams() != 1 || named.group_width(g) != K || named.named()[0].value_width.is_none_or(|kg| kg >= K) {
        return Err(format!("seams {} and {}, the unnamed base {}, the named {:?}", plain.seams(), named.seams(), named.group_width(g), named.named()[0]));
    }
    let mut r = Rng(0x0716_0702);
    for _ in 0..20_000 {
        let x = [r.range(-0.08, 0.08) as f32, r.range(0.1, 0.3) as f32, r.range(-0.08, 0.08) as f32];
        let (mut a, mut b) = (named.base, plain.base);
        named.widths(x, None, &mut a);
        plain.widths(x, None, &mut b);
        if a[g].to_bits() != b[g].to_bits() || named.value(x).to_bits() != plain.value(x).to_bits() {
            return Err(format!("at {x:?}: width {} against {}, value {} against {}", a[g], b[g], named.value(x), plain.value(x)));
        }
    }
    Ok(())
}

#[test]
fn an_unnamed_seamed_group_keeps_the_bodys_width_beside_a_named_one() {
    unnamed_seam_case().unwrap();
}

/// Review 7, fix 3: the node's key tells a named body from its plain twin and from the same group
/// at another width; two bodies naming the same groups in another order (7.16 (c), "Order") are
/// equal; a body naming only an inert group keeps the plain key (its field is the plain one).
fn key_case() -> Result<(), String> {
    let at = [(0.3, 0.0), (0.3 + 2.0 * R + GAP, 0.0), (0.6, 0.03), (0.8, 0.0)];
    let key = |groups: &[Group]| balls(&at, R as f32, K, groups).map(Carnis::new).map_err(|e| e.to_string());
    let plain = key(&[])?;
    let named = key(&[group(&[0, 1], W)])?;
    let narrower = key(&[group(&[0, 1], 0.5 * W)])?;
    let two = key(&[group(&[0, 1], W), group(&[2, 3], 0.5 * W)])?;
    let swapped = key(&[group(&[3, 2], 0.5 * W), group(&[1, 0], W)])?;
    let inert = key(&[group(&[2], W)])?;
    if named == plain || named == narrower || two != swapped || inert != plain {
        return Err(format!("keys: plain {plain:?}, named {named:?}, narrower {narrower:?}, two {two:?}, swapped {swapped:?}, inert {inert:?}"));
    }
    Ok(())
}

#[test]
fn the_key_tells_a_named_body_from_its_plain_twin() {
    key_case().unwrap();
}

/// Review 7, fix 6 (7.16 (c)): a named group of one part is inert: no value width in its facts,
/// the body's width as its base, the plain body's field (check 5), and the enclosure takes it.
#[test]
fn a_group_of_one_part_is_inert() {
    let at = [(0.3, 0.0), (0.3 + 2.0 * R + GAP, 0.0), (0.6, 0.03)];
    let one = balls(&at, R as f32, K, &[group(&[1], W)]).unwrap();
    let n = one.named()[0].clone();
    assert_eq!((n.members, n.width, n.value_width), (1, W, None));
    assert_eq!(one.group_width(1), K);
    assert!(!one.two_levels());
    assert!(crate::inclusio::Body::of(&one).is_ok(), "an inert group leaves the plain body");
}

/// Review 7's S4 kept: six balls about a point in one named group at the body's width and eight
/// more about it, each alone, all 4 mm from it. The two levels fall there by about 0.57 K below
/// the least part (more than one level's `K/2`), so a range whose fall is chosen by the seams alone
/// leaves the point's own value out.
fn fall_case() -> Result<(), String> {
    let (r, d, c) = (0.02f64, 0.004f64, 0.5f64);
    let a = r + d;
    let s3 = a / 3.0f64.sqrt();
    let mut dirs: Vec<D3> = vec![[a, 0.0, 0.0], [-a, 0.0, 0.0], [0.0, a, 0.0], [0.0, -a, 0.0], [0.0, 0.0, a], [0.0, 0.0, -a]];
    for i in 0..8 {
        let sign = |b: usize| if (i >> b) & 1 == 1 { -s3 } else { s3 };
        dirs.push([sign(0), sign(1), sign(2)]);
    }
    let bone = Bone { forms: Vec::new(), head: [0.0, 0.0, 0.0], tail: [0.0, 1.0, 0.0], side: None, square: 2.0, sections: Vec::new() };
    // A swell's `at` is (along, across, the third) in the bone's frame: (y, x, z) here.
    let swells: Vec<Swell> = dirs.iter().map(|p| Swell { bone: 0, at: [(c + p[1]) as f32, p[0] as f32, p[2] as f32], radii: [r as f32; 3] }).collect();
    let f = Flesh::with_groups(&[bone], &swells, K, 0.1, &[], &[group(&[0, 1, 2, 3, 4, 5], K)]).map_err(|e| e.to_string())?;
    let o = [0.0, c as f32, 0.0];
    let least = f.parts.iter().map(|p| p.capsule(p.local(o))).fold(f32::INFINITY, f32::min);
    let v = f.value(o);
    if f64::from(v) > f64::from(least) - 0.55 * f64::from(K) {
        return Err(format!("the case does not fall past K/2: value {v}, least part {least}"));
    }
    let mut rng = Rng(0x0716_0704);
    for _ in 0..200 {
        let rb = rng.log(1e-5, 0.004) as f32;
        let (lo, hi) = f.range(o, rb);
        if v < lo || v > hi {
            return Err(format!("the range ({lo}, {hi}) of the ball {rb} about {o:?} leaves out its value {v}"));
        }
    }
    Ok(())
}

#[test]
fn the_range_of_a_seamless_named_body_takes_the_two_levels_fall() {
    fall_case().unwrap();
}

/// Each seeded fault of 7.16's plumbing fails its check.
#[test]
fn every_seeded_fault_of_the_plumbing_fails_its_check() {
    let d = GroupFaults::default();
    type Case = (&'static str, GroupFaults, fn() -> bool);
    let cases: [Case; 11] = [
        ("review 7's S1: the ratio taken as 1", GroupFaults { ratio_one: true, ..d }, || ratio_case().is_err()),
        ("review 7's S2: every seamed base the least named", GroupFaults { base_least: true, ..d }, || unnamed_seam_case().is_err()),
        ("review 7's S3: the key without the groups", GroupFaults { key_plain: true, ..d }, || key_case().is_err()),
        ("review 7's S4: the fall on the seams", GroupFaults { fall_on_seams: true, ..d }, || fall_case().is_err()),
        ("review 7's S5: k_g rounded up", GroupFaults { kg_up: true, ..d }, || ratio_case().is_err()),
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

// ---- 7.16 (i) (B): the ratio from P6's per-piece bound, and checks 2 of (h) ----

/// A bone along +Y from the origin, `length` long, of the given sections and forms.
fn ratio_bone(length: f32, square: f32, sections: &[[f32; 3]], forms: &[Form]) -> Bone {
    Bone { head: [0.0, 0.0, 0.0], tail: [0.0, length, 0.0], side: None, square, sections: sections.to_vec(), forms: forms.to_vec() }
}

fn form(back: f32, offset: [f32; 2], square: f32) -> Form {
    Form { back, offset, square }
}

/// The test bones of check 2: round; flat (sections of three numbers); a back of its own (four);
/// a back and a middle off the bone (six); and its own squareness too (seven); a square column;
/// a column whose step asks a divisor local to its pieces (7.13); and review 13's bone, whose
/// ratio peaks between its stations.
fn ratio_bones() -> Vec<(&'static str, Bone)> {
    let three = [[0.0, 0.03, 0.03], [0.5, 0.04, 0.04], [1.0, 0.02, 0.02]];
    let flat = [[0.0, 0.036, 0.012], [0.5, 0.03, 0.014], [1.0, 0.02, 0.015]];
    vec![
        ("round", ratio_bone(0.5, 2.0, &three, &[])),
        ("flat, 3 numbers", ratio_bone(0.5, 2.0, &flat, &[])),
        ("back, 4 numbers", ratio_bone(0.5, 2.0, &flat, &[form(0.006, [0.0; 2], 2.0), form(0.02, [0.0; 2], 2.0), form(0.01, [0.0; 2], 2.0)])),
        ("offset, 6 numbers", ratio_bone(0.5, 2.0, &flat, &[form(0.006, [0.002, -0.003], 2.0), form(0.02, [0.0, 0.004], 2.0), form(0.01, [-0.001, 0.0], 2.0)])),
        ("squareness, 7 numbers", ratio_bone(0.5, 2.0, &flat, &[form(0.006, [0.002, -0.003], 4.0), form(0.02, [0.0, 0.004], 8.0), form(0.01, [-0.001, 0.0], 3.0)])),
        ("square column", ratio_bone(0.5, 4.0, &[[0.0, 0.03, 0.02], [1.0, 0.03, 0.02]], &[])),
        ("column with a divisor", ratio_bone(0.5, 2.0, &[[0.0, 0.06, 0.04], [0.01, 0.07, 0.047], [1.0, 0.05, 0.035]], &[])),
        ("between stations (review 13)", ratio_bone(1.0, 2.0, &[[0.0, 0.05, 0.049], [0.02, 0.05, 0.05], [1.0, 0.05, 0.2]], &[form(0.015, [0.0; 2], 2.0), form(0.0125, [0.0; 2], 2.0), form(0.05, [0.0; 2], 2.0)])),
    ]
}

/// The farthest point of half a section from its middle, in its breadth `A = 1`: half an
/// ellipse's `max(1, q)` at squareness 2, else by 1,024 directions of its quarter.
fn half_reach(q: f64, p: f64) -> f64 {
    if p == 2.0 {
        return q.max(1.0);
    }
    (0..=1024)
        .map(|k| {
            let (s, c) = dmath::sin_cos_f64(0.5 * dmath::PI * k as f64 / 1024.0);
            1.0 / ref_gauge(p, c, s / q)
        })
        .fold(0.0, f64::max)
}

/// 7.16's `μ_i` by brute force, apart from the code: `L` times the greatest `M / m` over 2,000
/// places of every piece (the stored profiles in `f64`), `M` the farthest point of the section
/// from its middle and `m = min(A, B⁺, B⁻)`, and past each end `κ` times its section's; and the
/// same read at the stations and ends only.
fn brute_ratio(s: &Shaft) -> (f64, f64) {
    let pieces = s.count.saturating_sub(1).max(1);
    let cubic = |c: [f32; 4], f: f64| {
        let [y0, y1, m0, m1] = c.map(f64::from);
        let g = 1.0 - f;
        (1.0 + 2.0 * f) * g * g * y0 + f * f * (3.0 - 2.0 * f) * y1 + f * g * g * m0 - f * f * g * m1
    };
    let at = |p: &Piece, f: f64| {
        let q1 = cubic(p.q, f);
        let q2 = if s.plain { q1 } else { cubic(p.qb, f) };
        let pw = if s.plain { gauge_power(s) } else { cubic(p.p, f).clamp(2.0, 12.0) };
        half_reach(q1, pw).max(half_reach(q2, pw)) / q1.min(q2).min(1.0)
    };
    let (mut all, mut stations) = (0.0f64, 0.0f64);
    for p in &s.pieces[..pieces] {
        for i in 0..=2000 {
            let r = at(p, f64::from(i) / 2000.0);
            all = all.max(r);
            if i == 0 || i == 2000 {
                stations = stations.max(r);
            }
        }
    }
    for (side, (j, f)) in [(0usize, 0.0), (pieces - 1, 1.0)].into_iter().enumerate() {
        let plus = f64::from(s.cap[side]).max(0.0);
        let r = (plus + (1.0 + plus * plus).sqrt()) * at(&s.pieces[j], f);
        all = all.max(r);
        stations = stations.max(r);
    }
    let lip = f64::from(s.lip);
    (lip * all, lip * stations)
}

/// The ratios a body reports for its bone `i`, named as a group of one (inert: no `k_g`, no B7,
/// its facts still read), the bones jointed by `parents`.
fn reported_in(bones: &[Bone], parents: &[Option<usize>], i: usize) -> Result<(Shaft, MemberRatio), String> {
    let joints = joints_of(bones, parents);
    let f = Flesh::with_groups(bones, &[], K, 0.1, &joints, &[Group { members: vec![PartOf::Bone(i)], width: W }]).map_err(|e| e.to_string())?;
    let r = *f.named()[0].parts.first().ok_or("no member's facts")?;
    let s = shaft(&bones[i], i, end_slopes(bones, &joints)[i]).map_err(|e| e.to_string())?;
    Ok((s, r))
}

/// The ratios a body reports for a lone bone (no joint, so both its ends level).
fn reported(bone: &Bone) -> Result<(Shaft, MemberRatio), String> {
    reported_in(std::slice::from_ref(bone), &[None], 0)
}

/// Check 2's tilted ends (review 8): two short tapering bones run on through a joint, round and
/// flat, so that one end of each has a cap tilted outward (`σ > 0`, where `κ > 1`).
fn tilted_runs() -> Vec<(&'static str, [Bone; 2])> {
    let run = |a: [[f32; 3]; 2], b: [[f32; 3]; 2]| {
        let bone = |head: f32, s: [[f32; 3]; 2]| Bone { head: [0.0, head, 0.0], tail: [0.0, head + 0.05, 0.0], side: None, square: 2.0, sections: s.to_vec(), forms: Vec::new() };
        [bone(0.0, a), bone(0.05, b)]
    };
    vec![
        ("round, tilted end", run([[0.0, 0.04, 0.04], [1.0, 0.03, 0.03]], [[0.0, 0.03, 0.03], [1.0, 0.0225, 0.0225]])),
        ("flat, tilted end", run([[0.0, 0.04, 0.0133], [1.0, 0.03, 0.01]], [[0.0, 0.03, 0.01], [1.0, 0.0225, 0.0075]])),
    ]
}

/// The distance from `x` to a bone's own surface (its shaft and both caps, the caps as the field
/// stores them, `σ` and `1 + σ²` stored), each candidate a point of that surface, so never nearer
/// than it: the point `seed` names (a patch and its two parameters), `x`'s own ray, a grid over
/// the shaft near `x` and over each cap it may be nearest, then a pattern search from the best.
fn own_distance(s: &Shaft, x: D3, seed: (usize, f64, f64)) -> f64 {
    let (t0, t1) = (f64::from(s.t0), f64::from(s.t1));
    let power = |f: &[f64; 6]| if s.plain || s.one_square { gauge_power(s) } else { f[5] };
    let unit = |t: f64, th: f64| {
        let f = ref_forms(s, t.clamp(t0, t1)).0;
        let (sn, c) = dmath::sin_cos_f64(th);
        let bb = if s.plain || sn >= 0.0 { f[1] } else { f[2] };
        let r = 1.0 / ref_gauge(power(&f), c.abs() / f[0], sn.abs() / bb);
        (r * c, r * sn, f)
    };
    let mid = |f: &[f64; 6]| if s.plain { (0.0, 0.0) } else { (f[3], f[4]) };
    let shaft_pt = |t: f64, th: f64| {
        let t = t.clamp(t0, t1);
        let (u, v, f) = unit(t, th);
        let (ou, ov) = mid(&f);
        bone_at(s, t, ou + u, ov + v)
    };
    let cap_pt = |side: usize, phi: f64, th: f64| {
        let phi = phi.clamp(0.0, 0.5 * dmath::PI);
        let (end, sign) = if side == 0 { (t0, -1.0) } else { (t1, 1.0) };
        let (u, v, f) = unit(end, th);
        let (ou, ov) = mid(&f);
        let m = if s.plain { f[0].min(f[1]) } else { f[0].min(f[1]).min(f[2]) };
        let (sp, cp) = dmath::sin_cos_f64(phi);
        let (sig, one) = (f64::from(s.cap[side]), f64::from(s.cap_one[side]));
        let n0 = (one * cp * cp + sp * sp).sqrt() - sig * cp;
        bone_at(s, end + sign * m * cp / n0, ou + sp / n0 * u, ov + sp / n0 * v)
    };
    let d = dsub(x, d3(s.origin));
    let tx = ddot(d, d3(s.frame[0]));
    let thx = dmath::atan2_f64(ddot(d, d3(s.frame[2])), ddot(d, d3(s.frame[1])));
    let eval = |k: usize, a: f64, th: f64| dlen(dsub(if k == 0 { shaft_pt(a, th) } else { cap_pt(k - 1, a, th) }, x));
    let mut best = (eval(0, tx, thx), 0usize, tx.clamp(t0, t1), thx);
    let sv = eval(seed.0, seed.1, seed.2);
    if sv < best.0 {
        best = (sv, seed.0, seed.1, seed.2);
    }
    const TH: usize = 96;
    let win = best.0.min(t1 - t0);
    for i in 0..=32 {
        let t = (tx - win + 2.0 * win * i as f64 / 32.0).clamp(t0, t1);
        for j in 0..TH {
            let th = 2.0 * dmath::PI * j as f64 / TH as f64;
            let v = eval(0, t, th);
            if v < best.0 {
                best = (v, 0, t, th);
            }
        }
    }
    for k in 1..=2usize {
        let end = if k == 1 { t0 } else { t1 };
        if (tx - end).abs() > best.0 + 1e-9 && !((k == 1 && tx < t0) || (k == 2 && tx > t1)) {
            continue;
        }
        for i in 0..=32 {
            let phi = 0.5 * dmath::PI * i as f64 / 32.0;
            for j in 0..TH {
                let th = 2.0 * dmath::PI * j as f64 / TH as f64;
                let v = eval(k, phi, th);
                if v < best.0 {
                    best = (v, k, phi, th);
                }
            }
        }
    }
    let (mut v, k, mut a, mut th) = best;
    let (mut sa, mut sth) = (if k == 0 { (2.0 * win / 32.0).max(1e-6) } else { 0.5 * dmath::PI / 32.0 }, 2.0 * dmath::PI / TH as f64);
    for _ in 0..80 {
        let mut moved = false;
        for (da, dt) in [(sa, 0.0), (-sa, 0.0), (0.0, sth), (0.0, -sth), (sa, sth), (-sa, -sth), (sa, -sth), (-sa, sth)] {
            let w = eval(k, a + da, th + dt);
            if w < v {
                v = w;
                a += da;
                th += dt;
                moved = true;
            }
        }
        if !moved {
            sa *= 0.5;
            sth *= 0.5;
        }
    }
    v
}

/// `s / F` by brute force past a bone's ends: `count` points out from each cap at gauge `n` in
/// (1, 2] (where 7.3 (4) reads), a third of them on the axis (`φ = 0`, where a round bone's
/// supremum `L κ` is reached), the rest off it; `s` by [`own_distance`], `F` the part's field in
/// `f64`. The greatest.
fn past_ends_ratio(s: &Shaft, rng: &mut Rng, count: usize) -> f64 {
    let part = Part::Bone(s.clone());
    let (t0, t1) = (f64::from(s.t0), f64::from(s.t1));
    let power = |fm: &[f64; 6]| if s.plain || s.one_square { gauge_power(s) } else { fm[5] };
    let mut most = 0.0f64;
    for i in 0..count {
        let n = 1.0 + dmath::exp_f64(rng.range(dmath::ln_f64(1e-3), 0.0));
        let th = rng.range(0.0, 2.0 * dmath::PI);
        let side = i % 2;
        let phi = if i % 3 == 0 { 0.0 } else { rng.range(0.0, 0.5 * dmath::PI) };
        let (sn, c) = dmath::sin_cos_f64(th);
        let (end, sign) = if side == 0 { (t0, -1.0) } else { (t1, 1.0) };
        let fm = ref_forms(s, end).0;
        let bb = if s.plain || sn >= 0.0 { fm[1] } else { fm[2] };
        let r = 1.0 / ref_gauge(power(&fm), c.abs() / fm[0], sn.abs() / bb);
        let (ou, ov) = if s.plain { (0.0, 0.0) } else { (fm[3], fm[4]) };
        let m = if s.plain { fm[0].min(fm[1]) } else { fm[0].min(fm[1]).min(fm[2]) };
        let (sp, cp) = dmath::sin_cos_f64(phi);
        let (sig, one) = (f64::from(s.cap[side]), f64::from(s.cap_one[side]));
        let n0 = (one * cp * cp + sp * sp).sqrt() - sig * cp;
        let (l, w) = (n * cp / n0, n * sp / n0);
        let x = bone_at(s, end + sign * m * l, ou + w * r * c, ov + w * r * sn);
        let fv = ref_part(&part, x).field;
        if fv > 1e-12 {
            most = most.max(own_distance(s, x, (side + 1, phi, th)) / fv);
        }
    }
    most
}

/// The most the code's `μ_i` can read, derived apart from it (review 8), so that the check is
/// two-sided. On a cut of width 1/64 each profile is within `δ = max |q′| / 64` of its value at
/// any point `f` of the cut (the mean value theorem; `max |q′|` over the piece is the quadratic
/// `q′`'s greatest magnitude at an end or its vertex), so the cut's `Q` is at most `Q(f) + δ` and
/// its `q_min` at least `q_min(f) − δ`; the code's `max(1, Q) / min(1, q_min)` (round all along)
/// or `√(1 + Q²) / min(1, q_min)` rises in `Q` and falls in `q_min`, so it is at most the same
/// read at `f ± δ`. Every cut holds one of the 2,001 places a piece is read at. Past each end the
/// code's own `κ` times its end section's, and `(1 + 10⁻⁶)²` for the spare, the rounding up to
/// an `f32` (`2⁻²³`) and [`value_span_on`]'s `10⁻¹²`.
fn ratio_ceiling(s: &Shaft) -> f64 {
    let pieces = s.count.saturating_sub(1).max(1);
    let cubic = |c: [f32; 4], f: f64| {
        let [y0, y1, m0, m1] = c.map(f64::from);
        let g = 1.0 - f;
        (1.0 + 2.0 * f) * g * g * y0 + f * f * (3.0 - 2.0 * f) * y1 + f * g * g * m0 - f * f * g * m1
    };
    let steepest = |c: [f32; 4]| {
        let [y0, y1, m0, m1] = c.map(f64::from);
        let (a, b, c0) = (6.0 * y0 + 3.0 * m0 - 6.0 * y1 + 3.0 * m1, -6.0 * y0 - 4.0 * m0 + 6.0 * y1 - 2.0 * m1, m0);
        let at = |f: f64| (a * f * f + b * f + c0).abs();
        let vertex = if a != 0.0 { -b / (2.0 * a) } else { 0.0 };
        at(0.0).max(at(1.0)).max(if vertex > 0.0 && vertex < 1.0 { at(vertex) } else { 0.0 })
    };
    let round = |p: &Piece, e: Option<usize>| match (s.plain, e) {
        (true, _) => gauge_power(s) == 2.0,
        (false, Some(e)) => p.p[e] == 2.0,
        (false, None) => p.p == [2.0, 2.0, 0.0, 0.0],
    };
    let quotient = |round: bool, lo: f64, hi: f64| {
        let most = if round { hi.max(1.0) } else { (1.0 + hi * hi).sqrt() };
        if lo <= 0.0 { f64::INFINITY } else { most / lo.min(1.0) }
    };
    let mut most = 0.0f64;
    for p in &s.pieces[..pieces] {
        let qb = if s.plain { p.q } else { p.qb };
        let delta = steepest(p.q).max(steepest(qb)) / 64.0;
        for i in 0..=2000 {
            let f = f64::from(i) / 2000.0;
            let (a, b) = (cubic(p.q, f), cubic(qb, f));
            most = most.max(quotient(round(p, None), a.min(b) - delta, a.max(b) + delta));
        }
    }
    for (side, (j, e)) in [(0usize, 0usize), (pieces - 1, 1usize)].into_iter().enumerate() {
        let p = &s.pieces[j];
        let (a, b) = (f64::from(p.q[e]), f64::from(if s.plain { p.q[e] } else { p.qb[e] }));
        most = most.max(cap_kappa(s.cap[side], s.cap_one[side]) * quotient(round(p, Some(e)), a.min(b), a.max(b)));
    }
    (f64::from(s.lip) * most * (1.0 + 1e-6) * (1.0 + 1e-6)).max(1.0)
}

/// Check 2 of (B): for every test bone the reported ratio is at least the brute force's supremum
/// (also between stations, and past a tilted end by `s / F` on and off the axis), at most the
/// safe ratio, and at most [`ratio_ceiling`]; review 13's bone peaks between its stations above
/// both. The tightness of each (reported over the supremum) is returned.
fn ratio_brute_case() -> Result<Vec<(&'static str, f64)>, String> {
    let mut out = Vec::new();
    type Reported = Result<(Shaft, MemberRatio), String>;
    let mut cases: Vec<(&'static str, Reported)> = ratio_bones().into_iter().map(|(name, bone)| (name, reported(&bone))).collect();
    let mut tilted = 0usize;
    for (name, run) in tilted_runs() {
        for i in 0..2 {
            cases.push((name, reported_in(&run, &[None, Some(0)], i)));
        }
    }
    let mut rng = Rng(0x0716_0b08);
    for (name, got) in cases {
        let (s, r) = got?;
        let (mut sup, stations) = brute_ratio(&s);
        if s.cap.iter().any(|&c| c > 0.0) {
            tilted += 1;
            sup = sup.max(past_ends_ratio(&s, &mut rng, 90));
        }
        let used = f64::from(r.ratio);
        let ceiling = ratio_ceiling(&s);
        if used < sup || r.ratio > r.safe || used > ceiling {
            return Err(format!("{name}: reported {used} (safe {}, ceiling {ceiling}), brute force {sup} (at the stations {stations}), caps {:?}", r.safe, s.cap));
        }
        if name.starts_with("between") && sup < 1.1 * stations {
            return Err(format!("{name}: the ratio does not peak between the stations: {sup} against {stations}"));
        }
        if name.starts_with("column with") && !s.local {
            return Err(format!("{name}: no divisor local to its pieces"));
        }
        out.push((name, used / sup));
    }
    if tilted < 2 {
        return Err(format!("only {tilted} test bones have an end tilted outward"));
    }
    Ok(out)
}

#[test]
fn a_bones_ratio_bounds_its_brute_force_supremum_also_between_stations() {
    ratio_brute_case().unwrap();
}

/// A swell's ratio against `s / F` by brute force: 20,000 points outside it with gauge at most 2
/// (where Lemma 2 reads), `s` its true distance (the root of the ellipsoid's nearest-point
/// equation, by halving), `F` its field in `f64`.
fn swell_brute_case() -> Result<f64, String> {
    let carrier = Bone { forms: Vec::new(), head: [0.0, 0.0, 0.0], tail: [0.0, 1.0, 0.0], side: None, square: 2.0, sections: Vec::new() };
    let swell = Swell { bone: 0, at: [0.4, 0.0, 0.0], radii: [0.01, 0.03, 0.02] };
    let f = Flesh::with_groups(&[carrier], &[swell], K, 0.1, &[], &[group(&[0], W)]).map_err(|e| e.to_string())?;
    let r = f.named()[0].parts[0];
    let Part::Egg(e) = &f.parts[0] else { return Err("not a swell".into()) };
    let axes = e.inv.map(|i| 1.0 / f64::from(i));
    let (o, fr) = (d3(e.origin), e.frame.map(d3));
    let mut rng = Rng(0x0716_0b02);
    let mut most = 0.0f64;
    for _ in 0..20_000 {
        let u = [rng.range(-1.0, 1.0), rng.range(-1.0, 1.0), rng.range(-1.0, 1.0)];
        let len = dlen(u);
        if !(0.05..=1.0).contains(&len) {
            continue;
        }
        let n = rng.range(1.001, 2.0);
        let y: D3 = std::array::from_fn(|i| n * u[i] / len * axes[i]);
        // The nearest point: `x_i = a_i² y_i / (t + a_i²)`, `t ≥ 0` where they lie on it.
        let gap = |t: f64| (0..3).map(|i| { let c = axes[i] * y[i] / (t + axes[i] * axes[i]); c * c }).sum::<f64>() - 1.0;
        let (mut lo, mut hi) = (0.0f64, dlen(y) * axes.iter().copied().fold(0.0, f64::max));
        for _ in 0..200 {
            let mid = 0.5 * (lo + hi);
            if gap(mid) > 0.0 { lo = mid } else { hi = mid }
        }
        let t = 0.5 * (lo + hi);
        let near: D3 = std::array::from_fn(|i| axes[i] * axes[i] * y[i] / (t + axes[i] * axes[i]));
        let s = dlen(dsub(y, near));
        let x = add(o, add(add(dscale(fr[0], y[0]), dscale(fr[1], y[1])), dscale(fr[2], y[2])));
        let v = ref_part(&f.parts[0], x).field;
        if v > 1e-6 {
            most = most.max(s / v);
        }
    }
    if f64::from(r.ratio) < most || r.ratio != r.safe {
        return Err(format!("the swell's ratio {} (safe {}) under s / F by brute force {most}", r.ratio, r.safe));
    }
    Ok(f64::from(r.ratio) / most)
}

#[test]
fn a_swells_ratio_bounds_its_distance_over_its_value() {
    swell_brute_case().unwrap();
}

/// 7.16 (h) check 2, the metric meaning with (B)'s ratio: a ball beside the narrow edge of a flat,
/// tapering bone (where the bone's field reads short by its ratio), in a group of width `w`. At
/// every sampled point outside both that the body fills, the least distance is at most `w/4`
/// (M1, one-sided) and the two distances differ by less than `w` (M2); each distance found apart
/// from the code (the ball's exactly, the bone's by search); and every sampled point of `X(k_g)`
/// outside both is filled. The group's ratio is (B)'s, under the safe ratio. Returns the greatest
/// least distance over `w/4`.
fn metric_case() -> Result<f64, String> {
    let flat = ratio_bone(0.4, 2.0, &[[0.0, 0.036, 0.012], [1.0, 0.03, 0.01]], &[]);
    let carrier = Bone { forms: Vec::new(), head: [0.0, 0.0, 0.0], tail: [0.0, 1.0, 0.0], side: None, square: 2.0, sections: Vec::new() };
    let (r, gap, w) = (0.02f64, 0.0005f64, 0.006f32);
    let swell = Swell { bone: 1, at: [0.2, (0.033 + gap + r) as f32, 0.0], radii: [r as f32; 3] };
    let f = Flesh::with_groups(&[flat, carrier], &[swell], K, 0.1, &[], &[Group { members: vec![PartOf::Bone(0), PartOf::Swell(0)], width: w }]).map_err(|e| e.to_string())?;
    let n = f.named()[0].clone();
    if !(n.ratio < n.safe_ratio && n.ratio > 2.9) {
        return Err(format!("the case does not exercise (B): {n:?}"));
    }
    let (Part::Bone(b), Part::Egg(e)) = (&f.parts[0], &f.parts[1]) else { return Err("parts".into()) };
    let centre = d3(e.origin);
    let pts = surface(b);
    let mut rng = Rng(0x0716_0b03);
    let (mut filled, mut worst) = (0usize, 0.0f64);
    for _ in 0..6_000 {
        let x = [rng.range(0.028, 0.04) as f32, rng.range(0.185, 0.215) as f32, rng.range(-0.006, 0.006) as f32];
        let xd = d3(x);
        let s_ball = dlen(dsub(xd, centre)) - r;
        if s_ball <= 0.0 || ref_part(&f.parts[0], xd).field <= 0.0 || f.value(x) > 0.0 {
            continue;
        }
        let s_bone = to_bone_surface(b, &pts, xd);
        filled += 1;
        let least = s_ball.min(s_bone);
        worst = worst.max(least / (0.25 * f64::from(w)));
        if least > 0.25 * f64::from(w) + 1e-6 || (s_ball - s_bone).abs() >= f64::from(w) + 1e-6 {
            return Err(format!("at {x:?}: distances {s_ball} (ball) and {s_bone} (bone) at w = {w}, k_g {:?}, μ_g {}", n.value_width, n.ratio));
        }
    }
    if filled < 50 {
        return Err(format!("only {filled} filled points outside both"));
    }
    // The last clause: every point of `X(k_g)` is filled, `X(k) = {J_k(s) ≤ 0}` the exact join of
    // the metric distances (Lemma 2). Sampled near the gap, outside both; for two values `J_k` is
    // `min(a, b)` where they differ by `k` or more, else `(a + b)/2 − k/4 − (a − b)²/(4k)` (7.9).
    // The bone's distance by search is never under the true one and `J_k` rises in each, so a
    // point read in `X(k_g)` is in it; only `s_ball < k_g` can be (with `b > 0`, `J_k ≤ 0` needs
    // `a < k`).
    let kg = f64::from(n.value_width.ok_or("no k_g")?);
    let join = |a: f64, b: f64| if (a - b).abs() >= kg { a.min(b) } else { 0.5 * (a + b) - 0.25 * kg - (a - b) * (a - b) / (4.0 * kg) };
    let mut in_x = 0usize;
    for _ in 0..4_000 {
        let x = [rng.range(0.031, 0.036) as f32, rng.range(0.19, 0.21) as f32, rng.range(-0.002, 0.002) as f32];
        let xd = d3(x);
        let s_ball = dlen(dsub(xd, centre)) - r;
        if s_ball <= 0.0 || s_ball >= kg || ref_part(&f.parts[0], xd).field <= 0.0 {
            continue;
        }
        let s_bone = to_bone_surface(b, &pts, xd);
        if join(s_ball, s_bone) > 0.0 {
            continue;
        }
        in_x += 1;
        if f.value(x) > 0.0 {
            return Err(format!("at {x:?}: in X(k_g) (distances {s_ball} and {s_bone}, k_g {kg}) and not filled ({})", f.value(x)));
        }
    }
    if in_x < 20 {
        return Err(format!("only {in_x} sampled points of X(k_g) outside both"));
    }
    Ok(worst)
}

#[test]
fn a_ball_beside_a_flat_bone_fills_within_a_quarter_of_the_groups_width() {
    metric_case().unwrap();
}

/// A named group of one part is inert: naming a lone bone that has a seam to a neighbour outside
/// it builds (no `group_seam_across`), bit for bit as the body without the name; a seam from it
/// into a group of two is still refused.
#[test]
fn a_lone_named_part_with_a_seam_builds_as_without_the_name() {
    let run = [rod([0.0, 0.0, 0.0], [0.0, 0.2, 0.0], 0.03), rod([0.0, 0.2, 0.0], [0.0, 0.4, 0.0], 0.03), rod([0.1, 0.2, 0.0], [0.1, 0.4, 0.0], 0.03)];
    let joints = joints_of(&run, &[None, Some(0), None]);
    let plain = Flesh::jointed(&run, &[], K, 0.1, &joints).unwrap();
    let lone = |b: usize| Group { members: vec![PartOf::Bone(b)], width: W };
    let named = Flesh::with_groups(&run, &[], K, 0.1, &joints, &[lone(0)]).unwrap();
    let both = Flesh::with_groups(&run, &[], K, 0.1, &joints, &[lone(0), lone(1)]).unwrap();
    assert_eq!((plain.seams(), named.seams(), both.seams()), (1, 1, 1));
    let mut rng = Rng(0x0716_0b04);
    for _ in 0..20_000 {
        let x = [rng.range(-0.1, 0.2) as f32, rng.range(-0.05, 0.45) as f32, rng.range(-0.08, 0.08) as f32];
        for f in [&named, &both] {
            assert_eq!(f.value(x).to_bits(), plain.value(x).to_bits(), "at {x:?}");
        }
    }
    assert_eq!(Carnis::new(named), Carnis::new(plain));
    let into_two = Flesh::with_groups(&run, &[], K, 0.1, &joints, &[Group { members: vec![PartOf::Bone(1), PartOf::Bone(2)], width: W }, lone(0)]).unwrap_err();
    assert_eq!(into_two.code, "group_seam_across");
}

/// (B)'s seeded faults, each seen failing its check: the ratio read at the stations only (check 2,
/// review 13's bone); the ratio rounded inward (the pinned hand sum); a formed bone's back left
/// out (check 2, the bone of four numbers); the ratio taken as 1 (`ρ` dropped, so `k_g = w`
/// beside a flat bone: the metric check); and `κ` taken as 1 past a tilted end (check 2's tilted
/// bones).
#[test]
fn every_seeded_fault_of_the_ratio_fails_its_check() {
    let d = GroupFaults::default();
    type Case = (&'static str, GroupFaults, fn() -> bool);
    let cases: [Case; 5] = [
        ("the ratio at the stations only", GroupFaults { ratio_at_stations: true, ..d }, || ratio_brute_case().is_err()),
        ("the ratio rounded inward", GroupFaults { ratio_inward: true, ..d }, || ratio_case().is_err()),
        ("the back left out", GroupFaults { back_dropped: true, ..d }, || ratio_brute_case().is_err()),
        ("the ratio taken as 1 (check 2's metric)", GroupFaults { ratio_one: true, ..d }, || metric_case().is_err()),
        ("κ dropped past a tilted end (check 2, review 8)", GroupFaults { kappa_dropped: true, ..d }, || ratio_brute_case().is_err()),
    ];
    for (name, faults, fails) in cases {
        assert!(with_group_faults(faults, fails), "the seeded fault {name} passed its check");
    }
}

/// Item 5 of (B): a group of round swells keeps (A)'s ratio and `k_g` bit for bit (a swell's ratio
/// is unchanged: both are `r_max / r_min`); a round bone of one size takes `L` rounded up past
/// its spare, at most its safe ratio (which carried `R₀`'s widening and `m_min`'s rounding), so its
/// group's `k_g` is at least (A)'s and moves only by those roundings.
#[test]
fn a_group_of_round_parts_keeps_its_value_width() {
    let f = balls(&[(0.3, 0.0), (0.3 + 2.0 * R + GAP, 0.0)], R as f32, K, &[group(&[0, 1], W)]).unwrap();
    let n = &f.named()[0];
    assert_eq!(n.ratio.to_bits(), n.safe_ratio.to_bits());
    assert_eq!(n.value_width.map(f32::to_bits), Some(rounded(f64::from(W) / f64::from(n.safe_ratio), false).to_bits()));
    let (s, r) = reported(&rod([0.0, 0.0, 0.0], [0.0, 0.3, 0.0], 0.03)).unwrap();
    assert!(r.ratio <= r.safe && r.ratio == rounded(f64::from(s.lip) * (1.0 + RATIO_SPARE), true), "{r:?}, L {}", s.lip);
    assert!(rounded(f64::from(W) / f64::from(r.ratio), false) >= rounded(f64::from(W) / f64::from(r.safe), false));
}
