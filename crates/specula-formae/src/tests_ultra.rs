//! Tests of the raise past its first event (`ultra`): the figures that narrow to a point or have
//! a notch take a full bevel and a full pillow, closed, counted, the same every time; every raise
//! the plain raise could make is made exactly as the commit before the raise past events made it;
//! what is still refused is refused as data, with its cause; its work is bounded and counted;
//! under a caller's floor it builds wherever it builds without one, or says why.

use crate::ops::Solid;
use crate::raise::{bevelled, pillow, stepped, PAST_WORK};
use crate::table::{forms, Kind};
use crate::ultra::{Why, WHY};
use crate::{Error, Mesh, Spec};

fn fig(name: &str) -> Spec {
    Spec::new(name, Some(Kind::Plane), &[]).unwrap()
}

fn given(name: &str, args: &[(&str, f64)]) -> Spec {
    Spec::new(name, Some(Kind::Plane), args).unwrap()
}

/// The greater side of a figure's closed bounds.
fn size(s: &Spec) -> f64 {
    s.closed().unwrap().bounds.map_or(1.0, |(lo, hi)| (hi[0] - lo[0]).max(hi[1] - lo[1]))
}

/// The soft edges a game wants on a figure `w` wide: a pillow and round bevels of 5% and 15%, a
/// chamfer, both edges bevelled, terraces.
/// Each with the height of its top.
fn soft(f: &Spec) -> Vec<(&'static str, Solid, f64)> {
    let w = size(f);
    vec![
        ("pillow 5%", pillow(f, 0.05 * w, 0.05 * w, 0.05 * w).unwrap(), 0.1 * w),
        ("pillow 15%", pillow(f, 0.05 * w, 0.1 * w, 0.15 * w).unwrap(), 0.05 * w + 0.1 * w),
        ("round bevel 5%", bevelled(f, 0.1 * w, 0.05 * w, true, false).unwrap(), 0.1 * w),
        ("round bevel both 5%", bevelled(f, 0.1 * w, 0.05 * w, true, true).unwrap(), 0.1 * w),
        ("chamfer 10%", bevelled(f, 0.1 * w, 0.1 * w, false, false).unwrap(), 0.1 * w),
        ("stepped", stepped(f, 3, 0.02 * w, 0.03 * w).unwrap(), 3.0 * (0.02 * w)),
    ]
}

const FIVE: [&str; 5] = ["heart", "lune", "star", "dart", "crescent"];

/// The refusal's rule, or "" for a build.
fn rule(r: &Result<Mesh, Error>) -> &'static str {
    match r {
        Ok(_) => "",
        Err(Error::Constraint { rule, .. }) => rule,
        Err(Error::TooManyPoints { .. }) => "too_many_points",
        Err(_) => "other",
    }
}

/// A number of a refusal by name.
fn value(e: &Error, name: &str) -> Option<f64> {
    match e {
        Error::Constraint { values, .. } => values.iter().find(|v| v.0 == name).map(|v| v.1),
        _ => None,
    }
}

/// The least distance between two points of a mesh (every pair, sorted along x).
fn least_distance(m: &Mesh) -> f64 {
    let mut p: Vec<[f64; 3]> = m.points.clone();
    p.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let mut least = f64::INFINITY;
    for i in 0..p.len() {
        for q in &p[i + 1..] {
            if q[0] - p[i][0] >= least {
                break;
            }
            least = least.min(crate::maths::dist3(p[i], *q));
        }
    }
    least
}

/// A heart, a crescent (a lune), a five-pointed star and a dart take every soft edge at details
/// 16, 64 and 256: closed and well made, standing from the ground to the top asked for, counted
/// exactly before they are built, past their events where the plain raise stopped, and built to
/// the same bytes twice (and by a fresh solid, with no plan kept); no two points nearer than the
/// merge distance the plan keeps (a twentieth of a ten-thousandth of its size, or half the
/// figure's own least gap where its samples are nearer: review of 2026-11-24, finding 6).
#[test]
fn the_figures_with_a_point_or_a_notch_take_soft_edges() {
    let (mut past, mut near) = (0, Vec::new());
    for name in FIVE {
        let f = fig(name);
        for (what, s, top) in soft(&f) {
            for d in [16u32, 64, 256] {
                let c = s.count(d).unwrap();
                let m = s.build(d).unwrap_or_else(|e| panic!("{name} {what} at {d}: {e}"));
                assert_eq!((c.points, c.parts), (m.points.len() as u64, m.faces.len() as u64), "{name} {what} at {d}: counted otherwise");
                let most = s.count_most(d).unwrap();
                assert!(most.points >= c.points && most.parts >= c.parts, "{name} {what} at {d}: the bound {most:?} is under the count {c:?}");
                m.validate(s.genus()).unwrap();
                let (lo, hi) = m.bounds().unwrap();
                assert!(lo[1] == 0.0 && (hi[1] - top).abs() <= 1e-12 * top, "{name} {what} at {d}: stands from {} to {}, asked 0 to {top}", lo[1], hi[1]);
                assert_eq!(s.build(d).unwrap(), m, "{name} {what} at {d}: not the same twice");
                if s.past_its_events(d).unwrap() {
                    past += 1;
                    assert!(s.plain_only().build(d).is_err(), "{name} {what} at {d}: went past events the plain raise holds");
                    // A fresh solid (nothing kept) builds the same bytes.
                    let again = soft(&f).into_iter().find(|x| x.0 == what).unwrap().1;
                    assert_eq!(again.build(d).unwrap(), m, "{name} {what} at {d}: a fresh build differs");
                    assert!(s.closed().size.is_none() && s.closed().boundary.is_none(), "{name} {what}: past its events, a closed measure is said");
                    let (lo, hi) = m.bounds().unwrap();
                    let reach = (0..3).map(|k| hi[k] - lo[k]).fold(0.0f64, f64::max);
                    let own = match f.build(d) {
                        Ok(crate::Built::Outline(o)) => least_distance(&Mesh { points: o.rings.iter().flatten().map(|p| [p[0], 0.0, p[1]]).collect(), faces: Vec::new(), surfaces: Vec::new(), chord_error: 0.0 }),
                        _ => f64::INFINITY,
                    };
                    let keep = (2.5e-6 * reach).min(0.5 * own);
                    if least_distance(&m) < keep {
                        near.push(format!("{name} {what} at {d}: {:e}", least_distance(&m)));
                    }
                }
            }
        }
    }
    assert!(past >= 50, "only {past} builds went past their events");
    // (Measured 2026-11-24: of 90, two keep points nearer, where the merge failed its checks and
    // the mesh as made stands: a heart's point at detail 256.)
    assert!(near.len() <= 2, "points nearer than the merge distance: {near:?}");
}

/// A hash of every bit of a mesh (FNV-1a): its points, faces, surfaces and chord error.
fn hash(h: &mut u64, m: &Mesh) {
    let mut eat = |x: u64| {
        for b in x.to_le_bytes() {
            *h ^= u64::from(b);
            *h = h.wrapping_mul(0x100000001b3);
        }
    };
    eat(m.points.len() as u64);
    for p in &m.points {
        for c in p {
            eat(c.to_bits());
        }
    }
    eat(m.faces.len() as u64);
    for f in &m.faces {
        eat(f.verts.len() as u64);
        for &v in &f.verts {
            eat(u64::from(v));
        }
        eat(u64::from(f.surface));
    }
    for s in &m.surfaces {
        for b in s.name.bytes() {
            eat(u64::from(b));
        }
        eat(u64::from(s.smooth));
        eat(s.radius.map_or(1, f64::to_bits));
    }
    eat(m.chord_error.to_bits());
}

/// The hash of every raise the plain raise makes in [`every_raise_the_plain_raise_makes_is_made_as_before`],
/// pinned: the same in the commit before the raise past events (939185c7), whose every build the
/// review of 2026-11-24 also held bit for bit against this code over every plane figure, about
/// six variants of each and 24 profiles at details 8, 30, 64 and 256 (45,901 builds).
const PLAIN_HASH: u64 = 0xe3e1_643f_86e2_7467;

/// Every raise of every plane figure of the table that the plain raise makes is made exactly as
/// it was made before the raise past events was built (the same mesh, bit for bit, and the same
/// count: their hash is pinned), at three details and seven profiles a figure: the raise past
/// events is only ever taken where the plain one stops.
#[test]
fn every_raise_the_plain_raise_makes_is_made_as_before() {
    let (mut same, mut past, mut refused) = (0, 0, 0);
    let mut h = 0xcbf29ce484222325u64;
    for form in forms().iter().filter(|f| f.kind == Kind::Plane) {
        let f = Spec::new(form.name, Some(Kind::Plane), &[]).unwrap();
        let w = size(&f);
        let mut made = soft(&f);
        made.push(("pillow 1%", pillow(&f, 0.02 * w, 0.01 * w, 0.01 * w).unwrap(), 0.03 * w));
        for (what, s, _) in made {
            let s = s.with_search(0);
            for d in [8u32, 30, 64] {
                let plain = s.plain_only();
                match plain.build(d) {
                    Ok(m) => {
                        assert!(!s.past_its_events(d).unwrap(), "{} {what} at {d}: the plain raise holds, and it went past", form.name);
                        assert_eq!(s.build(d).unwrap(), m, "{} {what} at {d}: not as before", form.name);
                        assert_eq!(s.count(d).unwrap(), plain.count(d).unwrap());
                        assert_eq!(s.count_most(d).unwrap(), plain.count(d).unwrap(), "{} {what} at {d}: the bound of a plain raise is its count", form.name);
                        hash(&mut h, &m);
                        same += 1;
                    }
                    Err(_) => match s.build(d) {
                        Ok(_) => past += 1,
                        Err(Error::Constraint { .. }) => refused += 1,
                        Err(e) => panic!("{} {what} at {d}: {e}", form.name),
                    },
                }
            }
        }
    }
    assert!(same > 500 && past > 50, "{same} as before, {past} past, {refused} refused");
    assert_eq!(h, PLAIN_HASH, "the plain raises' hash: {h:#x} ({same} builds)");
}

/// What is still refused is refused as data, with its cause as a code: an inset past the
/// figure's middle names the middle and an inset that holds (which builds); hostile numbers are
/// refused before any work.
#[test]
fn what_is_still_refused_is_refused_as_data() {
    // A heart pillowed past its middle: nothing would stand at the top.
    let heart = fig("heart");
    WHY.with(|w| w.borrow_mut().clear());
    let r = pillow(&heart, 0.05, 0.1, 0.6).unwrap().build(32);
    assert_eq!(rule(&r), "inset_past_middle", "{r:?}");
    let e = r.unwrap_err();
    let middle = value(&e, "middle").expect("the middle is named");
    assert!(WHY.with(|w| w.borrow().iter().any(|w| matches!(w, Why::Ends(_)))));
    let holds = value(&e, "inset_that_holds").expect("an inset that holds is named");
    assert!(holds > 0.0 && holds < middle && middle < 0.6, "the heart's middle {middle}, an inset {holds} named");
    pillow(&heart, 0.05, 0.1, holds).unwrap().build(32).unwrap().validate(0).unwrap();
    // Every inset from 1% of the width up to its middle builds, and every one past it is refused
    // for that, at three details: one connected range, the refusal true.
    for d in [32u32, 64] {
        let mut refused_from = None;
        for i in 1..=40 {
            let x = 0.6 * f64::from(i) / 40.0;
            let r = pillow(&heart, 0.05, 0.1, x).unwrap().with_search(0).build(d);
            match (rule(&r), refused_from) {
                ("", None) => {}
                ("inset_past_middle", _) => refused_from = refused_from.or(Some(x)),
                (other, _) => panic!("heart pillow {x} at {d}: {other} {r:?} (refused from {refused_from:?})"),
            }
        }
        assert!(refused_from.is_some_and(|x| x > 0.2), "heart at {d}: refused from {refused_from:?}");
    }
    // Hostile numbers are refused before any work, as before.
    assert!(matches!(pillow(&heart, 0.05, 0.05, f64::NAN), Err(Error::OutOfRange { .. })));
    assert!(matches!(pillow(&heart, 0.05, 0.05, -1.0), Err(Error::OutOfRange { .. })));
    assert!(matches!(bevelled(&heart, 0.05, 1e9, true, false), Err(Error::OutOfRange { .. })));
}

/// The plan is made once a detail and kept: two counts and the build agree, with one plan's
/// work spent (a count and the build that follows make one plan: review of 2026-11-24).
#[test]
fn a_plan_is_made_once_a_detail() {
    let s = pillow(&fig("lune"), 0.05, 0.05, 0.05).unwrap();
    let a = s.count(64).unwrap();
    let one = s.work_spent();
    assert!(one > 0, "a plan spends");
    let b = s.count(64).unwrap();
    let m = s.with_search(3).build(64).unwrap();
    assert_eq!(s.work_spent(), one, "planned again");
    assert_eq!(a, b);
    assert_eq!((a.points, a.parts), (m.points.len() as u64, m.faces.len() as u64));
    assert!(s.past_its_events(64).unwrap());
}

/// The work of a raise past its events is bounded and counted (steps, never time): the review's
/// cases (a crescent pillowed at detail 256, gears of 20, 60 and 200 teeth bevelled round on both
/// edges and pillowed, a star of 100 points) each spend no more than their budget, building or
/// refusing as `too_much_work` with what they spent; a small budget refuses with it; a cancel is
/// heard; the bound said before any plan holds every count.
#[test]
fn a_raise_past_its_events_spends_no_more_than_its_budget() {
    let crescent = given("lune", &[("radius", 0.15), ("cut", 0.135), ("offset", 0.075)]);
    let star = given("star", &[("points", 100.0), ("inner", 0.3)]);
    let gears: Vec<(f64, Spec)> = [20.0, 60.0, 200.0].iter().map(|&t| (t, given("gear", &[("teeth", t)]))).collect();
    let mut cases: Vec<(String, Solid, u32)> = vec![
        ("crescent pillow".into(), pillow(&crescent, 0.015, 0.015, 0.03).unwrap(), 256),
        ("star 100 pillow".into(), pillow(&star, 0.05, 0.02, 0.02).unwrap(), 256),
        ("star 100 round bevel both".into(), bevelled(&star, 0.3, 0.15, true, true).unwrap(), 64),
    ];
    for (t, g) in &gears {
        let w = size(g);
        cases.push((format!("gear {t} round bevel both"), bevelled(g, 0.11 * w / 0.5, 0.05 * w, true, true).unwrap(), 256));
        cases.push((format!("gear {t} pillow"), pillow(g, 0.05 * w, 0.05 * w, 0.01 * w).unwrap(), 256));
    }
    let budget = 50_000_000u64;
    for (what, s, d) in &cases {
        let s = s.with_work(budget, None);
        let most = s.count_most(*d).unwrap();
        let r = s.count(*d).and_then(|c| s.build(*d).map(|m| (c, m)));
        let spent = s.work_spent();
        assert!(spent <= budget, "{what}: spent {spent} of {budget}");
        match &r {
            Ok((c, m)) => {
                assert_eq!((c.points, c.parts), (m.points.len() as u64, m.faces.len() as u64), "{what}");
                assert!(most.points >= c.points, "{what}: bound {most:?} under {c:?}");
            }
            Err(e @ Error::Constraint { rule, .. }) if *rule == "too_much_work" => {
                assert_eq!(value(e, "budget"), Some(budget as f64), "{what}");
                assert!(value(e, "spent") == Some(spent as f64), "{what}: {e}");
            }
            Err(e) => assert!(matches!(e, Error::Constraint { .. } | Error::TooManyPoints { .. }), "{what}: {e}"),
        }
    }
    // A budget too small for one plan refuses, having spent it.
    let s = pillow(&crescent, 0.015, 0.015, 0.03).unwrap().with_work(10_000, None);
    let r = s.build(64);
    assert_eq!(rule(&r), "too_much_work", "{r:?}");
    assert!(s.work_spent() <= 10_000);
    // A cancel is heard within a few thousand steps.
    let asked = std::rc::Rc::new(std::cell::Cell::new(0u32));
    let a = asked.clone();
    let s = pillow(&crescent, 0.015, 0.015, 0.03).unwrap().with_work(PAST_WORK, Some(std::rc::Rc::new(move || {
        a.set(a.get() + 1);
        true
    })));
    assert_eq!(rule(&s.build(256)), "cancelled");
    assert_eq!(asked.get(), 1);
    assert!(s.work_spent() < 1 << 18, "{}", s.work_spent());
    // With no budget given, the default bounds it.
    let s = pillow(&star, 0.05, 0.02, 0.02).unwrap();
    let _ = s.build(1024);
    assert!(s.work_spent() <= PAST_WORK, "{}", s.work_spent());
}

/// A star of a hundred points pillowed, round bevelled both ways deep, at details up to 1024:
/// built (by either route) or refused with its cause, never as the plain raise's refusal where
/// it went past (review of 2026-11-24, finding 6: the test before asserted nothing when it built).
#[test]
fn a_star_of_a_hundred_points_builds_or_says_why() {
    let star = given("star", &[("points", 100.0), ("inner", 0.3)]);
    let mut past = 0;
    for d in [64u32, 256, 1024] {
        for s in [pillow(&star, 0.05, 0.02, 0.02).unwrap(), bevelled(&star, 0.3, 0.1, true, true).unwrap()] {
            let s = s.with_search(0);
            let r = s.build(d);
            past += usize::from(r.is_ok() && s.past_its_events(d).unwrap());
            match &r {
                Ok(m) => m.validate(0).unwrap(),
                Err(_) => assert!(matches!(rule(&r), "too_much_work" | "inset_not_sound" | "too_many_points"), "at {d}: {r:?}"),
            }
        }
    }
    assert!(past >= 1, "none went past its events");
}

/// Past its events, a polygon's raise has no closed volume or area at any detail, and none is
/// negative (review of 2026-11-24, finding 4: told from a plan at detail 64 only, 33 values were
/// said for builds past their events, one area −5.57 m²).
#[test]
fn a_raise_past_its_events_has_no_closed_measures_at_any_detail() {
    let mut checked = 0;
    for (name, args) in [("star", vec![("points", 100.0)]), ("star", vec![]), ("gear", vec![("teeth", 200.0)]), ("gear", vec![]), ("dart", vec![])] {
        let f = given(name, &args);
        let w = size(&f);
        for x in [0.01, 0.05, 0.1, 0.15, 0.3] {
            for s in [pillow(&f, 0.05 * w, 0.05 * w, x * w), bevelled(&f, w, x * w, true, true), bevelled(&f, 0.5 * w, x * w, false, false)] {
                let s = s.unwrap().with_search(0);
                let c = s.closed();
                assert!(c.size.is_none_or(|v| v > 0.0) && c.boundary.is_none_or(|a| a > 0.0), "{name} {x}: {c:?}");
                for d in [8u32, 13, 32, 64] {
                    if s.past_its_events(d).unwrap() {
                        assert!(c.size.is_none() && c.boundary.is_none(), "{name} {args:?} {x} at {d}: past its events, closed {c:?}");
                        checked += 1;
                    }
                }
            }
        }
    }
    assert!(checked > 20, "{checked}");
}

/// Under a modeller's floor (`Solid::with_floor`: it holds points in `f32` and keeps none within
/// 20 µm), the five figures at a prop's size (30 cm), over a sweep of insets at details 64, 128
/// and 256: every build keeps the floor; every refusal says its cause (the figure's own samples,
/// two points of the build, an inset past the middle, as without the floor); and the floor
/// builds all but a few in a hundred of what builds without it (measured 2026-11-24: one heart
/// pillow at detail 64 is refused `under_floor` between insets that build; review of
/// 2026-11-24, finding 2, had 166 of 201 with 28 flips at 64 and none at 256).
#[test]
fn a_callers_floor_keeps_the_points_apart() {
    let figures = [
        given("heart", &[("width", 0.3)]),
        given("lune", &[("radius", 0.15), ("cut", 0.12), ("offset", 0.1)]),
        given("lune", &[("radius", 0.15), ("cut", 0.135), ("offset", 0.075)]),
        given("star", &[("outer", 0.15), ("inner", 0.065)]),
        given("dart", &[("width", 0.24), ("length", 0.3), ("notch", 0.12)]),
    ];
    let floor = 2.5e-5;
    let (mut past, mut free_built, mut kept, mut lost) = (0, 0, 0, Vec::new());
    for f in &figures {
        for d in [64u32, 128, 256] {
            for bevel in [false, true] {
                for i in 0..=24 {
                    let x = 0.003 + 0.002 * f64::from(i) * f64::from(i) / 8.0;
                    let make = || if bevel { bevelled(f, 0.04 + 2.0 * x, x, true, true) } else { pillow(f, 0.02, 0.02, x) }.unwrap().with_search(0);
                    let free = make().build(d);
                    let s = make().with_floor(floor);
                    let r = s.build(d);
                    free_built += usize::from(free.is_ok());
                    match (&free, &r) {
                        (_, Ok(m)) => {
                            assert!(least_distance(m) >= floor, "{} {bevel} {x} at {d}: two points {:e} apart", f.name(), least_distance(m));
                            past += usize::from(s.past_its_events(d).unwrap());
                            kept += usize::from(free.is_ok());
                        }
                        (Ok(_), Err(_)) => {
                            assert!(matches!(rule(&r), "figure_under_floor" | "under_floor"), "{} {bevel} {x} at {d}: built without the floor, refused with it: {r:?}", f.name());
                            lost.push(format!("{} {bevel} {x} at {d}", f.name()));
                        }
                        (Err(_), Err(_)) => assert!(rule(&r) == rule(&free) || matches!(rule(&r), "figure_under_floor" | "under_floor"), "{} {bevel} {x} at {d}: {r:?} with the floor, {free:?} without", f.name()),
                    }
                }
            }
        }
    }
    assert!(100 * kept >= 97 * free_built, "{kept} of {free_built} kept under the floor; lost: {lost:?}");
    assert!(past >= 40, "only {past} went past their events");
}
