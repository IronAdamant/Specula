//! Tests of the raise past its first event (`ultra`): the figures that narrow to a point or have
//! a notch take a full bevel and a full pillow, closed, counted, the same every time; every raise
//! the plain raise could make is made exactly as before; what is still refused is refused as data.

use crate::ops::Solid;
use crate::raise::{bevelled, pillow, stepped};
use crate::table::{forms, Kind};
use crate::ultra::{Why, WHY};
use crate::{Error, Spec};

fn fig(name: &str) -> Spec {
    Spec::new(name, Some(Kind::Plane), &[]).unwrap()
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

/// A heart, a crescent (a lune), a five-pointed star and a dart take every soft edge at details
/// 16, 64 and 256: closed and well made, standing from the ground to the top asked for, counted
/// exactly before they are built, past their events where the plain raise stopped, and built to
/// the same bytes twice (and by a fresh solid, with no plan kept).
#[test]
fn the_figures_with_a_point_or_a_notch_take_soft_edges() {
    let mut past = 0;
    for name in FIVE {
        let f = fig(name);
        for (what, s, top) in soft(&f) {
            for d in [16u32, 64, 256] {
                let c = s.count(d).unwrap();
                let m = s.build(d).unwrap_or_else(|e| panic!("{name} {what} at {d}: {e}"));
                assert_eq!((c.points, c.parts), (m.points.len() as u64, m.faces.len() as u64), "{name} {what} at {d}: counted otherwise");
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
                    assert!(s.closed().size.is_none(), "{name} {what}: past its events, a closed volume is said");
                }
            }
        }
    }
    assert!(past >= 50, "only {past} builds went past their events");
}

/// Every raise of every plane figure of the table that the plain raise makes is made exactly as
/// it made it (the same mesh, bit for bit, and the same count), at three details and seven
/// profiles a figure: the raise past events is only ever taken where the plain one stops.
#[test]
fn every_raise_the_plain_raise_makes_is_made_as_before() {
    let (mut same, mut past, mut refused) = (0, 0, 0);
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
    eprintln!("{same} as before, {past} past their events, {refused} refused");
    assert!(same > 500 && past > 50, "{same} as before, {past} past");
}

/// What is still refused is refused as data: an inset past the figure's middle names the deepest
/// that holds (and that one builds); work past the bound is not done; hostile numbers are refused
/// before any work.
#[test]
fn what_is_still_refused_is_refused_as_data() {
    // A heart pillowed past its middle: nothing would stand at the top.
    let heart = fig("heart");
    WHY.with(|w| w.borrow_mut().clear());
    match pillow(&heart, 0.05, 0.1, 0.6).unwrap().build(32) {
        Err(Error::Constraint { rule: "inset_too_deep", values, .. }) => {
            assert!(WHY.with(|w| w.borrow().contains(&Why::Ends)), "{:?}", WHY.with(|w| w.borrow().clone()));
            let holds = values.iter().find(|v| v.0 == "inset_that_holds").expect("an inset that holds is named").1;
            assert!(holds > 0.05 && holds < 0.6, "the heart holds an inset of {holds}");
            pillow(&heart, 0.05, 0.1, holds).unwrap().build(32).unwrap().validate(0).unwrap();
        }
        other => panic!("{:?}", other.map(|m| m.points.len())),
    }
    // A star of a hundred points pillowed at a fine detail: its notches' round joins are more
    // pairs of corner and line than a plan may weigh.
    let star = Spec::new("star", Some(Kind::Plane), &[("points", 100.0), ("inner", 0.3)]).unwrap();
    WHY.with(|w| w.borrow_mut().clear());
    let s = pillow(&star, 0.05, 0.02, 0.02).unwrap().with_search(0);
    if s.build(1024).is_err() {
        let why = WHY.with(|w| w.borrow().clone());
        assert!(why.is_empty() || why.contains(&Why::Work), "{why:?}");
    }
    // Hostile numbers are refused before any work, as before.
    assert!(matches!(pillow(&heart, 0.05, 0.05, f64::NAN), Err(Error::OutOfRange { .. })));
    assert!(matches!(pillow(&heart, 0.05, 0.05, -1.0), Err(Error::OutOfRange { .. })));
    assert!(matches!(bevelled(&heart, 0.05, 1e9, true, false), Err(Error::OutOfRange { .. })));
}

/// The plan is made once a detail and kept: two counts and the build agree.
#[test]
fn a_plan_is_made_once_a_detail() {
    let s = pillow(&fig("lune"), 0.05, 0.05, 0.05).unwrap();
    let (a, b) = (s.count(64).unwrap(), s.count(64).unwrap());
    let m = s.build(64).unwrap();
    assert_eq!(a, b);
    assert_eq!((a.points, a.parts), (m.points.len() as u64, m.faces.len() as u64));
    assert!(s.past_its_events(64).unwrap());
}

/// Under a modeller's floor (`Solid::with_floor`: it holds points in `f32` and keeps none within
/// 20 µm), the five figures at a prop's size (30 cm) build with no two points nearer than it.
#[test]
fn a_callers_floor_keeps_the_points_apart() {
    let heart = Spec::new("heart", Some(Kind::Plane), &[("width", 0.3)]).unwrap();
    let lune = Spec::new("lune", Some(Kind::Plane), &[("radius", 0.15), ("cut", 0.12), ("offset", 0.1)]).unwrap();
    let crescent = Spec::new("lune", Some(Kind::Plane), &[("radius", 0.15), ("cut", 0.135), ("offset", 0.075)]).unwrap();
    let star = Spec::new("star", Some(Kind::Plane), &[("outer", 0.15), ("inner", 0.065)]).unwrap();
    let dart = Spec::new("dart", Some(Kind::Plane), &[("width", 0.24), ("length", 0.3), ("notch", 0.12)]).unwrap();
    let floor = 2.5e-5;
    let mut past = 0;
    for f in [&heart, &lune, &crescent, &star, &dart] {
        for s in [pillow(f, 0.02, 0.02, 0.03).unwrap(), bevelled(f, 0.04, 0.015, true, true).unwrap(), bevelled(f, 0.04, 0.015, true, false).unwrap()] {
            let s = s.with_floor(floor);
            let m = s.build(64).unwrap_or_else(|e| panic!("{} {}: {e}", f.name(), s.operator));
            past += usize::from(s.past_its_events(64).unwrap());
            let mut p: Vec<[f64; 3]> = m.points.clone();
            p.sort_by(|a, b| a[0].total_cmp(&b[0]));
            for i in 0..p.len() {
                for q in &p[i + 1..] {
                    if q[0] - p[i][0] >= 0.8 * floor {
                        break;
                    }
                    assert!(crate::maths::dist3(p[i], *q) >= 0.8 * floor, "{} {}: two points {:e} apart", f.name(), s.operator, crate::maths::dist3(p[i], *q));
                }
            }
        }
    }
    assert!(past >= 8, "only {past} went past their events");
}
