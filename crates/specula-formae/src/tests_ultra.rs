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
fn check_soft_edges_figure(name: &str) {
    let (mut past, mut near) = (0, Vec::new());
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
                // (Where the plain raise holds, only an inward corner joined round sends it past.)
                let (rings, _) = crate::raise::rings_of(&f, "slab").unwrap();
                let inward = crate::raise::inward_corner(&crate::raise::sample(&rings, d), d);
                assert!(inward || s.plain_only().build(d).is_err(), "{name} {what} at {d}: went past events the plain raise holds, with no inward corner");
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
    assert!(past >= 1, "{name}: no build went past its events");
    // (Until 2026-11-27 two of 90 kept points nearer, where the merge failed its checks and the
    // mesh as made stood: a merge that fails now refuses the build, and none here does.)
    assert!(near.is_empty(), "{name}: points nearer than the merge distance: {near:?}");
}

#[test]
fn the_figures_with_a_point_or_a_notch_take_soft_edges_0() { check_soft_edges_figure(FIVE[0]); }
#[test]
fn the_figures_with_a_point_or_a_notch_take_soft_edges_1() { check_soft_edges_figure(FIVE[1]); }
#[test]
fn the_figures_with_a_point_or_a_notch_take_soft_edges_2() { check_soft_edges_figure(FIVE[2]); }
#[test]
fn the_figures_with_a_point_or_a_notch_take_soft_edges_3() { check_soft_edges_figure(FIVE[3]); }
#[test]
fn the_figures_with_a_point_or_a_notch_take_soft_edges_4() { check_soft_edges_figure(FIVE[4]); }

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

/// The hash of every raise the plain raise makes of each plane figure in
/// [`every_raise_the_plain_raise_makes_is_made_as_before`], pinned figure by figure: the same in
/// the commit before the raise past events (939185c7; their hash over the whole table was
/// `0xe3e1_643f_86e2_7467` there and here), whose every build the review of 2026-11-24 also held
/// bit for bit against this code over every plane figure, about six variants of each and 24
/// profiles at details 8, 30, 64 and 256 (45,901 builds). A figure by figure pin, so that a
/// figure another lane adds to the table is not in it, and one another lane remakes moves its own
/// line alone (review of 2026-11-25, finding 8).
const PLAIN_HASHES: &[(&str, u64)] = &[
    ("annular_sector", 0xc55057af7bfb6816),
    ("annulus", 0x612436897c04f94f),
    ("archimedean_spiral_band", 0x83ed0e847922ebb6),
    ("arrow", 0xcc957bdbb7ae9e67),
    ("battlement_band", 0x51b0b30af282bf50),
    ("catenary_band", 0x8049bb4fa2b5f111),
    ("chevron", 0x4ce6b22f11c07536),
    ("circle", 0xc8fd406bf34eb616),
    ("circular_segment", 0xa53346ccf832037f),
    ("cross", 0x8ffbbb7bf2155e28),
    ("dart", 0x905477d40742e760),
    ("double_arrow", 0x4bd9f03f6d6dbde7),
    ("ellipse", 0xf0f40e03ba8914ac),
    ("elliptical_arc_band", 0xb17c1cf9876d4a7b),
    ("epicycloid", 0xf8423b7552eab2d1),
    ("flower", 0x546260763395bcab),
    ("foil", 0x7d1f1fb32e7b2351),
    ("frame", 0x30fd617790885bd2),
    ("gear", 0x46fa0b3066ff319f),
    ("h_section", 0x8bd4aeac9db78d29),
    ("heart", 0x259ec673f0c260cc),
    ("horseshoe_arch", 0xc77d6f756bba79e6),
    ("hypocycloid", 0x61b3b41493dc408b),
    ("involute_band", 0xdaeaf3b41cacb230),
    ("keyhole", 0x8387c497b1b810b4),
    ("kite", 0x692193e7803b93cf),
    ("l_section", 0xb30000f090cc9bfb),
    ("lens", 0x77d227fd65a803f4),
    ("limacon", 0x46a870fdba0e142d),
    ("logarithmic_spiral_band", 0xcbf29ce484222325),
    ("lune", 0xac0e1d6c29b76ad2),
    ("moss_egg", 0x5419a6554368954a),
    ("ogee_arch", 0xb910ce5174984198),
    ("oval", 0x1e3740665e9b309f),
    ("ovoid", 0x2b730e2d912b396d),
    ("parabola_band", 0xe802291d38d6d1e3),
    ("parallelogram", 0x500d09eaa8cfe37b),
    ("pointed_arch", 0x01091fa352725355),
    ("polygon_ring", 0x4c6036a28813d0c7),
    ("rectangle", 0x7aa0206ae37c82fe),
    ("regular_polygon", 0xddd1326654297205),
    ("reuleaux_polygon", 0x456bd16d049dd738),
    ("rhombus", 0x907481ca887cc86b),
    ("round_arch", 0x07ea3e4baece5b0f),
    ("rounded_rectangle", 0x5c988df19bd67377),
    ("saltire", 0xce5d5357512e4c64),
    ("sawtooth_band", 0x8cf5a5e1dfa491e3),
    ("sector", 0x0fba0b4ec47bfbfd),
    ("semicircle", 0xfdfc1ae6d5961bff),
    ("shield", 0x291ce625e83e3e47),
    ("sine_band", 0x57ec0892eca6410c),
    ("stadium", 0xd717a2b184f04427),
    ("star", 0x5db13fa8a0ce2cb7),
    ("star_polygon", 0xf80a12610a248065),
    ("superellipse", 0x68cea21d6feab5c5),
    ("superformula", 0xc5a674c94ee42d4f),
    ("t_section", 0x9d8f01a2825fc875),
    ("teardrop", 0xeeb284d8760dc645),
    ("trapezium", 0xa63bbca79ed1b2f5),
    ("triangle", 0xfa15a73e40ea5715),
    ("triangle_sas", 0x8ff98cd2fe865e0e),
    ("triangle_sss", 0x9aae1948a09fc733),
    ("u_section", 0xbf87c8d379657561),
    ("z_section", 0x50de017b8a92e639),
    ("zigzag_band", 0x08f49ac6f5713117),
];

/// Every raise of every plane figure of the table that the plain raise makes is made exactly as
/// it was made before the raise past events was built (the same mesh, bit for bit, and the same
/// count: their hash is pinned), at three details and seven profiles a figure: the raise past
/// events is only ever taken where the plain one stops.
fn check_plain_raise_part(part: usize, parts: usize) {
    let (mut same, mut past, mut refused, mut joined) = (0, 0, 0, 0);
    let mut each: Vec<(&str, u64)> = Vec::new();
    let planes: Vec<_> = forms().iter().filter(|f| f.kind == Kind::Plane).collect();
    for (idx, form) in planes.iter().enumerate() {
        if idx % parts != part {
            continue;
        }
        let mut own = 0xcbf29ce484222325u64;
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
                        let (rings, _) = crate::raise::rings_of(&f, "slab").unwrap();
                        let inward = crate::raise::inward_corner(&crate::raise::sample(&rings, d), d);
                        if s.past_its_events(d).unwrap() {
                            assert!(inward, "{} {what} at {d}: the plain raise holds, no corner turns inward, and it went past", form.name);
                            joined += 1;
                        } else {
                            assert_eq!(s.build(d).unwrap(), m, "{} {what} at {d}: not as before", form.name);
                            assert_eq!(s.count(d).unwrap(), plain.count(d).unwrap());
                            assert_eq!(s.count_most(d).unwrap(), plain.count(d).unwrap(), "{} {what} at {d}: the bound of a plain raise is its count", form.name);
                        }
                        hash(&mut own, &m);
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
        each.push((form.name, own));
    }
    assert!(same > 20, "shard {part}/{parts}: {same} as before, {joined} joined round, {past} past, {refused} refused");
    for (name, got) in &each {
        if let Some(&(_, pin)) = PLAIN_HASHES.iter().find(|(n, _)| n == name) {
            assert_eq!(*got, pin, "{name}: the plain raises' hash moved (got {got:#018x}, want {pin:#018x})");
        }
    }
    if part == 0 {
        assert!(PLAIN_HASHES.len() >= 60);
        for &(name, _) in PLAIN_HASHES {
            assert!(planes.iter().any(|f| f.name == name), "{name}: pinned plane figure is gone");
        }
    }
}

#[test]
fn every_raise_the_plain_raise_makes_is_made_as_before_0() { check_plain_raise_part(0, 8); }
#[test]
fn every_raise_the_plain_raise_makes_is_made_as_before_1() { check_plain_raise_part(1, 8); }
#[test]
fn every_raise_the_plain_raise_makes_is_made_as_before_2() { check_plain_raise_part(2, 8); }
#[test]
fn every_raise_the_plain_raise_makes_is_made_as_before_3() { check_plain_raise_part(3, 8); }
#[test]
fn every_raise_the_plain_raise_makes_is_made_as_before_4() { check_plain_raise_part(4, 8); }
#[test]
fn every_raise_the_plain_raise_makes_is_made_as_before_5() { check_plain_raise_part(5, 8); }
#[test]
fn every_raise_the_plain_raise_makes_is_made_as_before_6() { check_plain_raise_part(6, 8); }
#[test]
fn every_raise_the_plain_raise_makes_is_made_as_before_7() { check_plain_raise_part(7, 8); }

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
fn check_budget_part(part: usize, parts: usize) {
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
    for (idx, (what, s, d)) in cases.iter().enumerate() {
        if idx % parts != part {
            continue;
        }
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
    if part == 0 {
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
    } else if part == 1 {
        // With no budget given, the default bounds it.
        let s = pillow(&star, 0.05, 0.02, 0.02).unwrap();
        let _ = s.build(1024);
        assert!(s.work_spent() <= PAST_WORK, "{}", s.work_spent());
    }
}

#[test]
fn a_raise_past_its_events_spends_no_more_than_its_budget_0() { check_budget_part(0, 4); }
#[test]
fn a_raise_past_its_events_spends_no_more_than_its_budget_1() { check_budget_part(1, 4); }
#[test]
fn a_raise_past_its_events_spends_no_more_than_its_budget_2() { check_budget_part(2, 4); }
#[test]
fn a_raise_past_its_events_spends_no_more_than_its_budget_3() { check_budget_part(3, 4); }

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
fn check_no_closed_measures_case(name: &str, args: &[(&str, f64)], expect_past: bool) {
    let mut checked = 0;
    let f = given(name, args);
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
    if expect_past {
        assert!(checked > 0, "{name} {args:?}: no case went past its events");
    }
}

#[test]
fn a_raise_past_its_events_has_no_closed_measures_at_any_detail_0() { check_no_closed_measures_case("star", &[("points", 100.0)], true); }
#[test]
fn a_raise_past_its_events_has_no_closed_measures_at_any_detail_1() { check_no_closed_measures_case("star", &[], true); }
#[test]
fn a_raise_past_its_events_has_no_closed_measures_at_any_detail_2() { check_no_closed_measures_case("gear", &[("teeth", 200.0)], false); }
#[test]
fn a_raise_past_its_events_has_no_closed_measures_at_any_detail_3() { check_no_closed_measures_case("gear", &[], true); }
#[test]
fn a_raise_past_its_events_has_no_closed_measures_at_any_detail_4() { check_no_closed_measures_case("dart", &[], true); }

/// Under a modeller's floor (`Solid::with_floor`: it holds points in `f32` and keeps none within
/// 20 µm), the five figures at a prop's size (30 cm), over a sweep of insets at details 64, 128
/// and 256: every build keeps the floor; every refusal says its cause (the figure's own samples,
/// two points of the build, an inset past the middle, as without the floor); and the floor
/// builds all but a few in a hundred of what builds without it (measured 2026-11-24: one heart
/// pillow at detail 64 is refused `under_floor` between insets that build; review of
/// 2026-11-24, finding 2, had 166 of 201 with 28 flips at 64 and none at 256).
fn check_callers_floor_case(fig_idx: usize, d: u32, bevels: &[bool]) {
    let figures = [
        given("heart", &[("width", 0.3)]),
        given("lune", &[("radius", 0.15), ("cut", 0.12), ("offset", 0.1)]),
        given("lune", &[("radius", 0.15), ("cut", 0.135), ("offset", 0.075)]),
        given("star", &[("outer", 0.15), ("inner", 0.065)]),
        given("dart", &[("width", 0.24), ("length", 0.3), ("notch", 0.12)]),
    ];
    let f = &figures[fig_idx];
    let floor = 2.5e-5;
    let (mut past, mut free_built, mut kept, mut lost) = (0, 0, 0, Vec::new());
    for &bevel in bevels {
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
                    assert!(matches!(rule(&r), "figure_under_floor" | "under_floor" | "too_much_work"), "{} {bevel} {x} at {d}: built without the floor, refused with it: {r:?}", f.name());
                    lost.push((format!("{} {bevel} {x} at {d}", f.name()), x));
                }
                (Err(_), Err(_)) => assert!(rule(&r) == rule(&free) || matches!(rule(&r), "figure_under_floor" | "under_floor"), "{} {bevel} {x} at {d}: {r:?} with the floor, {free:?} without", f.name()),
            }
        }
    }
    let ordinary: Vec<&String> = lost.iter().filter(|l| l.1 <= 0.1 * 0.3).map(|l| &l.0).collect();
    assert!(ordinary.is_empty(), "built without the floor and refused with it, in the ordinary range: {ordinary:?} ({kept} of {free_built} kept)");
    assert!(past >= 1, "fig {fig_idx} at {d} ({bevels:?}): none went past their events");
}

#[test] fn a_callers_floor_keeps_the_points_apart_0_64() { check_callers_floor_case(0, 64, &[false, true]); }
#[test] fn a_callers_floor_keeps_the_points_apart_0_128() { check_callers_floor_case(0, 128, &[false, true]); }
#[test] fn a_callers_floor_keeps_the_points_apart_0_256_p() { check_callers_floor_case(0, 256, &[false]); }
#[test] fn a_callers_floor_keeps_the_points_apart_0_256_b() { check_callers_floor_case(0, 256, &[true]); }
#[test] fn a_callers_floor_keeps_the_points_apart_1_64() { check_callers_floor_case(1, 64, &[false, true]); }
#[test] fn a_callers_floor_keeps_the_points_apart_1_128() { check_callers_floor_case(1, 128, &[false, true]); }
#[test] fn a_callers_floor_keeps_the_points_apart_1_256_p() { check_callers_floor_case(1, 256, &[false]); }
#[test] fn a_callers_floor_keeps_the_points_apart_1_256_b() { check_callers_floor_case(1, 256, &[true]); }
#[test] fn a_callers_floor_keeps_the_points_apart_2_64() { check_callers_floor_case(2, 64, &[false, true]); }
#[test] fn a_callers_floor_keeps_the_points_apart_2_128() { check_callers_floor_case(2, 128, &[false, true]); }
#[test] fn a_callers_floor_keeps_the_points_apart_2_256_p() { check_callers_floor_case(2, 256, &[false]); }
#[test] fn a_callers_floor_keeps_the_points_apart_2_256_b() { check_callers_floor_case(2, 256, &[true]); }
#[test] fn a_callers_floor_keeps_the_points_apart_3_64() { check_callers_floor_case(3, 64, &[false, true]); }
#[test] fn a_callers_floor_keeps_the_points_apart_3_128() { check_callers_floor_case(3, 128, &[false, true]); }
#[test] fn a_callers_floor_keeps_the_points_apart_3_256() { check_callers_floor_case(3, 256, &[false, true]); }
#[test] fn a_callers_floor_keeps_the_points_apart_4_64() { check_callers_floor_case(4, 64, &[false, true]); }
#[test] fn a_callers_floor_keeps_the_points_apart_4_128() { check_callers_floor_case(4, 128, &[false, true]); }
#[test] fn a_callers_floor_keeps_the_points_apart_4_256() { check_callers_floor_case(4, 256, &[false, true]); }

/// The greater side of a figure: its closed bounds, or its outline's at detail 64 where it has none.
fn extent(s: &Spec) -> f64 {
    let b = s.closed().ok().and_then(|m| m.bounds).or_else(|| match s.build(64) {
        Ok(crate::Built::Outline(o)) => o.measures().bounds,
        _ => None,
    });
    b.map_or(1.0, |(lo, hi)| (hi[0] - lo[0]).max(hi[1] - lo[1]))
}

/// A figure of promise 1: its label, its form, and its arguments at the library's default size,
/// each with whether it is a length (scaled with the size).
type Ordinary = (&'static str, &'static str, &'static [(&'static str, f64, bool)]);

/// The figures of promise 1 at a size: a heart, a crescent, a lune, a five-pointed star, a dart,
/// a teardrop and a gear of 12 teeth, their lengths scaled from the library's defaults so that
/// the greater side of each is `size_of`.
fn ordinary_figures(size_of: f64) -> Vec<(&'static str, Spec)> {
    let figures: [Ordinary; 7] = [
        ("heart", "heart", &[("width", 1.0, true)]),
        ("crescent", "lune", &[("radius", 0.5, true), ("cut", 0.45, true), ("offset", 0.25, true)]),
        ("lune", "lune", &[("radius", 0.15, true), ("cut", 0.12, true), ("offset", 0.1, true)]),
        ("star", "star", &[("points", 5.0, false), ("outer", 0.5, true), ("inner", 0.2, true)]),
        ("dart", "dart", &[("width", 0.8, true), ("length", 1.0, true), ("notch", 0.4, true)]),
        ("teardrop", "teardrop", &[("radius", 0.3, true), ("length", 0.8, true)]),
        ("gear", "gear", &[("teeth", 12.0, false), ("root", 0.4, true), ("tip", 0.5, true)]),
    ];
    figures
        .iter()
        .map(|(label, form, base)| {
            let plain: Vec<(&str, f64)> = base.iter().map(|x| (x.0, x.1)).collect();
            let k = size_of / extent(&given(form, &plain));
            let args: Vec<(&str, f64)> = base.iter().map(|x| (x.0, if x.2 { x.1 * k } else { x.1 })).collect();
            (*label, given(form, &args))
        })
        .collect()
}

/// The ordinary cases that do not build, each with its reason (FORMAE.md, "What is promised"):
/// none, since 2026-11-27. A case is named here only with its cause found.
const ORDINARY_REFUSED: &[(&str, &str)] = &[];

/// One case of promise 1: `Ok` with its mesh checked whole, or why it failed.
fn ordinary_case(s: &Solid, top: f64, d: u32, floor: f64, own: f64) -> Result<(), String> {
    let s = if floor > 0.0 { s.with_floor(floor) } else { s.clone() }.with_search(0);
    let c = s.count(d).map_err(|e| format!("count: {e}"))?;
    let m = match s.build(d) {
        Ok(m) => m,
        r => return Err(format!("{}: {r:?}", rule(&r))),
    };
    if (c.points, c.parts) != (m.points.len() as u64, m.faces.len() as u64) {
        return Err(format!("counted {c:?}, built {} points", m.points.len()));
    }
    m.validate(s.genus()).map_err(|e| format!("not well made: {e:?}"))?;
    let (lo, hi) = m.bounds().unwrap();
    if lo[1] != 0.0 || (hi[1] - top).abs() > 1e-12 * top {
        return Err(format!("stands from {} to {}, asked 0 to {top}", lo[1], hi[1]));
    }
    // No two points nearer than the floor, or (with none) than the merge distance: a twentieth of
    // a ten-thousandth of the plan's size, or half the figure's own least gap `own` where its
    // samples are nearer than that.
    let merge = 0.05 * crate::ultra::WELD * crate::maths::dist([lo[0], lo[2]], [hi[0], hi[2]]);
    let keep = if floor > 0.0 { floor } else { merge.min(0.5 * own) };
    let least = least_distance(&m);
    if least < keep * (1.0 - 1e-9) {
        return Err(format!("two points {least:e} apart, under {keep:e}"));
    }
    Ok(())
}

/// Every ordinary case at the details given, with and without a modeller's floor (25 µm, what
/// the modeller asks at a small reach): the figures of [`ordinary_figures`] at 5 cm, 30 cm and
/// 5 m, as a pillow, a bevel and a round bevel at insets of 1, 3, 5 and 10% of the size; and the
/// modeller's own examples (a 30 cm heart pillowed with a rise and a side of 2 cm at insets
/// from 1.5 mm to 3 cm, at details 64 and 128; the crescent pillowed at 256). The failures.
fn ordinary_failures(details: &[u32]) -> Vec<String> {
    ordinary_failures_filtered(details, None)
}

fn ordinary_failures_filtered(details: &[u32], only_fig: Option<usize>) -> Vec<String> {
    let mut failed = Vec::new();
    let own = |f: &Spec, d: u32| match f.build(d) {
        Ok(crate::Built::Outline(o)) => least_distance(&Mesh { points: o.rings.iter().flatten().map(|p| [p[0], 0.0, p[1]]).collect(), faces: Vec::new(), surfaces: Vec::new(), chord_error: 0.0 }),
        _ => f64::INFINITY,
    };
    let mut try_case = |key: String, s: &Solid, top: f64, d: u32, own: f64| {
        for floor in [0.0, 2.5e-5] {
            if let Err(why) = ordinary_case(s, top, d, floor, own) {
                let key = format!("{key} floor {floor}");
                if !ORDINARY_REFUSED.iter().any(|(k, _)| *k == key) {
                    failed.push(format!("{key}: {why}"));
                }
            }
        }
    };
    for size_of in [0.05, 0.3, 5.0] {
        for (idx, (label, f)) in ordinary_figures(size_of).into_iter().enumerate() {
            if only_fig.is_some_and(|want| idx != want) {
                continue;
            }
            let w = extent(&f);
            for &d in details {
                let own_d = own(&f, d);
                for x in [0.01, 0.03, 0.05, 0.1] {
                    let t = (2.2 * x * w).max(0.1 * w);
                    for (what, s, top) in [
                        ("pillow", pillow(&f, 0.05 * w, 0.05 * w, x * w).unwrap(), 0.1 * w),
                        ("bevel", bevelled(&f, t, x * w, false, false).unwrap(), t),
                        ("round bevel", bevelled(&f, t, x * w, true, false).unwrap(), t),
                    ] {
                        try_case(format!("{label} {size_of} m {what} {x} at {d}"), &s, top, d, own_d);
                    }
                }
            }
        }
    }
    if only_fig.is_none() || only_fig == Some(0) {
        let heart = given("heart", &[("width", 0.3)]);
        for &d in details.iter().filter(|&&d| d == 64 || d == 128) {
            let own_d = own(&heart, d);
            for i in [0.0015, 0.0018675, 0.00224, 0.0026, 0.0033, 0.006, 0.012, 0.03] {
                try_case(format!("the modeller's heart pillowed {i} at {d}"), &pillow(&heart, 0.02, 0.02, i).unwrap(), 0.04, d, own_d);
            }
        }
    }
    if only_fig.is_none() && details.contains(&256) {
        let crescent = given("lune", &[("radius", 0.15), ("cut", 0.135), ("offset", 0.075)]);
        try_case("the modeller's crescent pillowed 0.03 at 256".into(), &pillow(&crescent, 0.015, 0.015, 0.03).unwrap(), 0.03, 256, own(&crescent, 256));
    }
    failed
}

fn check_ordinary_fig(idx: usize) {
    let failed = ordinary_failures_filtered(&[16, 64, 128], Some(idx));
    assert!(failed.is_empty(), "{} ordinary cases failed (fig {idx}): {failed:#?}", failed.len());
}

#[test] fn the_ordinary_cases_build_with_and_without_a_floor_0() { check_ordinary_fig(0); }
#[test] fn the_ordinary_cases_build_with_and_without_a_floor_1() { check_ordinary_fig(1); }
#[test] fn the_ordinary_cases_build_with_and_without_a_floor_2() { check_ordinary_fig(2); }
#[test] fn the_ordinary_cases_build_with_and_without_a_floor_3() { check_ordinary_fig(3); }
#[test] fn the_ordinary_cases_build_with_and_without_a_floor_4() { check_ordinary_fig(4); }
#[test] fn the_ordinary_cases_build_with_and_without_a_floor_5() { check_ordinary_fig(5); }
#[test] fn the_ordinary_cases_build_with_and_without_a_floor_6() { check_ordinary_fig(6); }

/// The same at detail 256 (minutes in a debug build: run with `--include-ignored`).
#[test]
#[ignore = "minutes in a debug build: promise 1 at detail 256"]
fn the_ordinary_cases_build_with_and_without_a_floor_at_256() {
    let failed = ordinary_failures(&[256]);
    assert!(failed.is_empty(), "{} ordinary cases failed: {failed:#?}", failed.len());
}

/// The 30 cm heart at detail 256 was refused at five insets between insets that built (fine
/// sweep of 2026-11-27): pillow and round bevel at 7.4%, pillow at 8.6%, and under the floor the
/// pillow at 2.0% and 2.6%. The cause of each (FORMAE.md, "The heart's refusals"): its notch's
/// symmetric event, made at a level it fell within the tolerance of, was made as two or three
/// nodes microns apart ([`crate::ultra`]'s `Wave::closes_here`), and a corner born at a level was
/// welded away from its node (`Wave::welds`). Each builds now, checked whole.
#[test]
#[ignore = "a minute in a debug build: five builds at detail 256"]
fn the_hearts_refusals_between_insets_that_build_are_mended() {
    let (_, heart) = ordinary_figures(0.3).into_iter().find(|f| f.0 == "heart").unwrap();
    let w = extent(&heart);
    let t = |x: f64| (2.2 * x * w).max(0.1 * w);
    let cases = [
        ("pillow 7.4%", pillow(&heart, 0.05 * w, 0.05 * w, 0.074 * w).unwrap(), 0.1 * w, 0.0),
        ("round bevel 7.4%", bevelled(&heart, t(0.074), 0.074 * w, true, false).unwrap(), t(0.074), 0.0),
        ("pillow 8.6%", pillow(&heart, 0.05 * w, 0.05 * w, 0.086 * w).unwrap(), 0.1 * w, 0.0),
        ("pillow 2.0% under the floor", pillow(&heart, 0.05 * w, 0.05 * w, 0.02 * w).unwrap(), 0.1 * w, 2.5e-5),
        ("pillow 2.6% under the floor", pillow(&heart, 0.05 * w, 0.05 * w, 0.026 * w).unwrap(), 0.1 * w, 2.5e-5),
    ];
    for (what, s, top, floor) in cases {
        assert!(s.past_its_events(256).unwrap(), "{what}: not past its events");
        if let Err(why) = ordinary_case(&s, top, 256, floor, f64::INFINITY) {
            panic!("the 30 cm heart, {what}, at 256: {why}");
        }
    }
}

/// The figures a work test sweeps: the five, and the reviews' adversarial ones (gears and stars
/// of many teeth and points, at a millimetre and at ten kilometres too, combs, spirals, a
/// superformula, a ring of 256 sides, a frame).
fn adversaries() -> Vec<Spec> {
    let mut out: Vec<Spec> = FIVE.iter().map(|n| fig(n)).collect();
    for (name, args) in [
        ("heart", vec![("width", 0.01)]),
        ("lune", vec![("radius", 0.15), ("cut", 0.135), ("offset", 0.075)]),
        ("gear", vec![("teeth", 12.0)]),
        ("gear", vec![("teeth", 60.0)]),
        ("gear", vec![("teeth", 200.0)]),
        ("gear", vec![("teeth", 200.0), ("root", 0.0004), ("tip", 0.0005)]),
        ("gear", vec![("teeth", 200.0), ("root", 4000.0), ("tip", 5000.0)]),
        ("star", vec![("points", 15.0)]),
        ("star", vec![("points", 100.0)]),
        ("star", vec![("points", 100.0), ("outer", 0.0005), ("inner", 0.0002)]),
        ("zigzag_band", vec![("teeth", 1000.0)]),
        ("archimedean_spiral_band", vec![("turns", 50.0)]),
        ("archimedean_spiral_band", vec![("start", 0.0002), ("pitch", 0.0002), ("turns", 20.0), ("width", 0.0001)]),
        ("involute_band", vec![("turns", 20.0)]),
        ("superformula", vec![("m", 40.0)]),
        ("hypocycloid", vec![("cusps", 24.0)]),
        ("flower", vec![("petals", 24.0)]),
        ("polygon_ring", vec![("sides", 256.0)]),
        ("frame", vec![]),
        ("rectangle", vec![]),
    ] {
        if let Ok(s) = Spec::new(name, Some(Kind::Plane), &args) {
            out.push(s);
        }
    }
    out
}

/// The profiles a work test raises each figure by, at an inset of `x` of its size.
fn profiles(f: &Spec, x: f64) -> Vec<Solid> {
    let w = size(f);
    [
        pillow(f, 0.05 * w, 0.05 * w, x * w),
        bevelled(f, (2.2 * x * w).max(0.1 * w), x * w, true, false),
        bevelled(f, (2.2 * x * w).max(0.1 * w), x * w, true, true),
        bevelled(f, (2.2 * x * w).max(0.1 * w), x * w, false, false),
        stepped(f, 8, 0.02 * w, x * w / 8.0),
    ]
    .into_iter()
    .filter_map(Result::ok)
    .collect()
}

/// One count and build of `s` at `d` with the operations counted: (operations, steps charged,
/// operations after a refusal, the build's rule or ""). Caller must hold `ops::Watch`.
fn counted(s: &Solid, d: u32) -> (u64, u64, u64, &'static str) {
    crate::ultra::ops::reset();
    let r = s.count(d).and_then(|_| s.build(d));
    let (ops, charged, late) = crate::ultra::ops::read();
    (ops, charged, late, rule(&r))
}

/// **Charged steps bound counted operations** (the lead's decision of 2026-11-25, which replaces
/// timing calibrations): over the five figures and the reviews' adversarial ones, five profiles,
/// three insets and details 16 and 64, with and without a modeller's floor, at the default budget
/// and at budgets that stop a plan in each of its parts, every count and build does no more
/// basic operations than the steps charged for them, and none at all after its meter refused
/// (a refusal for work or a cancel stops before the work it was for). The wide sweep (details to
/// 1024) is [`charged_steps_bound_the_operations_wide`].
#[test]
fn charged_steps_bound_the_operations() {
    let _watch = crate::ultra::ops::Watch::new();
    let (mut builds, mut worst, mut stopped) = (0u64, 0.0f64, 0u64);
    for f in adversaries().into_iter().step_by(2) {
        for x in [0.05, 0.2] {
            for s in profiles(&f, x) {
                for d in [16u32, 64] {
                    for floor in [0.0, 2.5e-5] {
                        for budget in [Some(3_000_000u64), Some(40_000)] {
                            let s = if floor > 0.0 { s.with_floor(floor) } else { s.clone() }.with_search(3);
                            let s = match budget {
                                Some(b) => s.with_work(b, None),
                                None => s.with_work(PAST_WORK, None),
                            };
                            let (ops, charged, late, rule) = counted(&s, d);
                            assert!(ops <= charged, "{} at {d}, floor {floor}, budget {budget:?}: {ops} operations for {charged} steps ({rule})", f.name());
                            assert_eq!(late, 0, "{} at {d}, floor {floor}, budget {budget:?}: {late} operations after its meter refused ({rule})", f.name());
                            if charged > 0 {
                                worst = worst.max(ops as f64 / charged as f64);
                                builds += 1;
                            }
                            stopped += u64::from(rule == "too_much_work");
                        }
                    }
                }
            }
        }
    }
    assert!(builds > 300, "{builds} planned, {stopped} stopped (worst {worst})");
}

/// The same over details 256 and 1024 too, and a cancel raised at its first ask (ignored by
/// default for its time: run with `--include-ignored`).
#[test]
#[ignore = "minutes: the wide sweep of the work test"]
fn charged_steps_bound_the_operations_wide() {
    let _watch = crate::ultra::ops::Watch::new();
    let (mut builds, mut worst) = (0u64, 0.0f64);
    for f in adversaries() {
        for x in [0.01, 0.05, 0.2] {
            for s in profiles(&f, x) {
                for d in [256u32, 1024] {
                    for floor in [0.0, 2.5e-5] {
                        let base = if floor > 0.0 { s.with_floor(floor) } else { s.clone() }.with_search(3);
                        let (ops, charged, late, rule) = counted(&base.with_work(PAST_WORK, None), d);
                        assert!(ops <= charged && late == 0, "{} at {d}, floor {floor}: {ops} operations for {charged} steps, {late} after a refusal ({rule})", f.name());
                        if charged > 0 {
                            worst = worst.max(ops as f64 / charged as f64);
                            builds += 1;
                        }
                        let cancelled = base.with_work(PAST_WORK, Some(std::rc::Rc::new(|| true)));
                        let (ops, charged, late, rule) = counted(&cancelled, d);
                        assert!(ops <= charged && late == 0, "{} at {d}, floor {floor}, cancelled: {ops} for {charged}, {late} late ({rule})", f.name());
                        // (A cancel given before a plan is heard at its first charge: the plan answers
                        // `cancelled`, never what it would have found. A raise that makes no plan, the
                        // plain one, charges nothing and builds.)
                        assert!(charged == 0 || rule == "cancelled", "{} at {d}, floor {floor}: cancelled before it began, answered {rule:?} ({charged} charged)", f.name());
                    }
                }
            }
        }
    }
    assert!(builds > 200, "{builds} planned (worst {worst})");
}

/// A raise whose plain count is under the ceiling but whose plan is over it is refused by the
/// ceiling from its plan's first pass, with its exact points and faces, before any face is cut
/// (review of 2026-11-24, finding 1: a gear of 60 teeth bevelled round both ways at detail 256,
/// plain 31,200 points, made 711,960 points and 1.4 million faces before it was refused).
#[test]
fn a_plan_past_the_ceiling_is_refused_before_its_faces_are_cut() {
    let gear = given("gear", &[("teeth", 60.0)]);
    let w = size(&gear);
    let s = bevelled(&gear, (2.2 * 0.02 * w).max(0.1 * w), 0.02 * w, true, true).unwrap().with_search(0).with_work(4_000_000_000, None);
    WHY.with(|w| w.borrow_mut().clear());
    let c = s.count(256).unwrap();
    let r = s.build(256);
    assert_eq!(rule(&r), "too_many_points", "{r:?}");
    let over = WHY.with(|w| w.borrow().iter().find_map(|w| if let Why::Over(p, f) = w { Some((*p, *f)) } else { None }));
    assert_eq!(over, Some((c.points, c.parts)), "the plan's first pass did not refuse it: {:?}", WHY.with(|w| w.borrow().clone()));
    assert!(c.points > crate::MAX_POINTS && s.count_least(256).unwrap() <= crate::MAX_POINTS);
}

/// **Promise 4** for the floor: a figure too small for the floor at its detail is refused cheaply
/// and truly (`figure_under_floor`, from its samples alone, before any plan), and usefully: the
/// coarser detail it names keeps the floor (its samples are refused no more there), and so does
/// the figure at the size it names at the detail asked (the lead's decision of 2026-11-27).
#[test]
fn a_figure_under_the_floor_names_a_detail_and_a_size_that_keep_it() {
    let floor = 2.5e-5;
    let mut named = 0;
    // (Rings 15 and 10 µm thick: a figure whose own samples stand nearer than the floor once its
    // finer features went. The library's curves at a centimetre and under lose their near
    // samples to that simplification and build: a heart 2.5 mm wide pillowed at detail 4096 does.)
    for (name, args) in [("annulus", vec![("radius", 0.01), ("inner", 0.009985)]), ("annulus", vec![("radius", 0.002), ("inner", 0.00199)])] {
        let f = given(name, &args);
        let w = extent(&f);
        for d in [64u32, 256, 1024] {
            let s = pillow(&f, 0.05 * w, 0.05 * w, 0.03 * w).unwrap().with_floor(floor).with_search(0);
            let r = s.build(d);
            if rule(&r) != "figure_under_floor" {
                continue;
            }
            named += 1;
            assert!(s.work_spent() < 1 << 20, "{name} at {d}: {} steps before it was refused", s.work_spent());
            let e = r.unwrap_err();
            let k = value(&e, "detail_that_holds").map(|k| k as u32);
            if let Some(k) = k {
                assert!(k < d, "{name} at {d}: named {k}");
                let at_k = pillow(&f, 0.05 * w, 0.05 * w, 0.03 * w).unwrap().with_floor(floor).with_search(0).build(k);
                assert_ne!(rule(&at_k), "figure_under_floor", "{name} at {d}: the detail named, {k}, does not keep the floor: {at_k:?}");
                // (The greatest such detail: its samples keep the floor, the next one's do not.)
                let gap = |k: u32| match f.build(k) {
                    Ok(crate::Built::Outline(o)) => least_distance(&Mesh { points: o.rings.iter().flatten().map(|p| [p[0], 0.0, p[1]]).collect(), faces: Vec::new(), surfaces: Vec::new(), chord_error: 0.0 }),
                    _ => 0.0,
                };
                assert!(gap(k) >= floor && gap(k + 1) < floor, "{name} at {d}: named {k}, whose samples stand {:e} apart and the next detail's {:e}", gap(k), gap(k + 1));
            }
            let grown = value(&e, "size_that_holds").expect("a size is named");
            let k2 = 1.0001 * grown / w;
            let big = given(name, &args.iter().map(|(a, v)| (*a, v * k2)).collect::<Vec<_>>());
            let wb = extent(&big);
            let at_size = pillow(&big, 0.05 * wb, 0.05 * wb, 0.03 * wb).unwrap().with_floor(floor).with_search(0).build(d);
            assert_ne!(rule(&at_size), "figure_under_floor", "{name} at {d}: the size named, {grown}, does not keep the floor: {at_size:?}");
        }
    }
    assert!(named >= 3, "only {named} refusals for the figure's own samples");
}

/// Parallel sides that meet along their length at once (the bars of sections and arrows, the
/// sides of a frame or a polygon's ring, a band along a curve) are this stage's named limit:
/// refused as `inset_meets_parallel_sides`, with the inset at which the part between them vanishes
/// (`meets`, under the one asked) and an inset under it at which the same form was built; the
/// advice is followed here and builds. A figure that is gone whole by that inset (an annulus, a
/// band with its ends) is `inset_past_middle`, its middle that inset. (Until lane 5 every one was
/// `inset_not_sound`, whose words blame rounding: 16,336 keys of the review's dump.)
#[test]
fn parallel_sides_that_meet_at_once_are_named_and_the_advice_builds() {
    for (name, x) in [("h_section", 0.1), ("frame", 0.1), ("t_section", 0.2), ("arrow", 0.2), ("sine_band", 0.05), ("polygon_ring", 0.1)] {
        let f = fig(name);
        let w = extent(&f);
        for d in [30u32, 64] {
            let r = pillow(&f, 0.05 * w, 0.05 * w, x * w).unwrap().build(d);
            assert_eq!(rule(&r), "inset_meets_parallel_sides", "{name} at {d}: {r:?}");
            let Err(e) = r else { unreachable!() };
            let (meets, asked) = (value(&e, "meets").unwrap(), value(&e, "inset").unwrap());
            assert!(0.0 < meets && meets < asked, "{name} at {d}: meets {meets}, asked {asked}");
            let p = value(&e, "inset_that_holds").unwrap_or_else(|| panic!("{name} at {d}: no inset that holds: {e:?}"));
            assert!(p < meets, "{name} at {d}: offered {p}, meets {meets}");
            let built = pillow(&f, 0.05 * w, 0.05 * w, p).unwrap().build(d);
            assert!(built.is_ok(), "{name} at {d}: the offered inset {p} did not build: {built:?}");
        }
    }
    let f = fig("annulus");
    let w = extent(&f);
    let r = pillow(&f, 0.05 * w, 0.05 * w, 0.1 * w).unwrap().build(30);
    assert_eq!(rule(&r), "inset_past_middle", "annulus: {r:?}");
}

/// The keys a refusal once lost: these builds were refused by an earlier round of the raise past
/// its events (superformulas, spirals, an elliptical arc band, a keyhole whose stem's sides close
/// as its end does) and are built now. Each is a figure with an optional argument, a profile, an
/// inset as a share of the figure's width and a detail; the profile names are those of the
/// review's dump.
#[test]
#[ignore = "67 builds, two minutes in release"]
fn the_keys_a_refusal_once_lost_still_build() {
    type Key = (&'static str, Option<(&'static str, f64)>, &'static str, f64, u32);
    let keys: [Key; 67] = [
    ("archimedean_spiral_band", Some(("start", 0.025)), "pillow", 0.03, 256),
    ("archimedean_spiral_band", Some(("turns", 1.625)), "chamfer", 0.05, 64),
    ("archimedean_spiral_band", Some(("turns", 1.625)), "chamferboth", 0.05, 64),
    ("archimedean_spiral_band", Some(("turns", 1.625)), "pillow", 0.05, 64),
    ("archimedean_spiral_band", Some(("turns", 1.625)), "rbevel", 0.05, 64),
    ("archimedean_spiral_band", Some(("turns", 1.625)), "rbevelboth", 0.05, 64),
    ("archimedean_spiral_band", Some(("turns", 4.5)), "chamfer", 0.02, 256),
    ("archimedean_spiral_band", Some(("turns", 4.5)), "chamfer", 0.02, 64),
    ("archimedean_spiral_band", Some(("turns", 4.5)), "chamferboth", 0.02, 256),
    ("archimedean_spiral_band", Some(("turns", 4.5)), "chamferboth", 0.02, 64),
    ("archimedean_spiral_band", Some(("turns", 4.5)), "rbevel", 0.02, 64),
    ("archimedean_spiral_band", Some(("turns", 4.5)), "rbevelboth", 0.02, 64),
    ("archimedean_spiral_band", Some(("turns", 4.5)), "stepped3", 0.01, 256),
    ("archimedean_spiral_band", Some(("turns", 4.5)), "stepped3", 0.01, 64),
    ("catenary_band", Some(("width", 1.5)), "pillow", 0.01, 30),
    ("elliptical_arc_band", Some(("angle", 359.0)), "chamfer", 0.02, 256),
    ("elliptical_arc_band", Some(("angle", 359.0)), "chamferboth", 0.02, 256),
    ("elliptical_arc_band", Some(("angle", 359.0)), "rbevel", 0.02, 256),
    ("elliptical_arc_band", Some(("angle", 359.0)), "rbevelboth", 0.02, 256),
    ("elliptical_arc_band", Some(("angle", 359.0)), "stepped3", 0.01, 256),
    ("gear", Some(("tip", 200.49)), "pillow", 0.002, 30),
    ("keyhole", None, "chamfer", 0.15, 256),
    ("keyhole", None, "chamferboth", 0.15, 256),
    ("keyhole", Some(("radius", 0.375)), "pillow", 0.2, 64),
    ("keyhole", Some(("radius", 0.375)), "pillow", 0.2, 8),
    ("keyhole", Some(("radius", 0.375)), "pillow", 0.3, 64),
    ("keyhole", Some(("radius", 0.375)), "pillow", 0.3, 8),
    ("keyhole", Some(("radius", 0.375)), "rbevel", 0.15, 64),
    ("keyhole", Some(("radius", 0.375)), "rbevel", 0.15, 8),
    ("keyhole", Some(("radius", 0.375)), "rbevelboth", 0.15, 64),
    ("keyhole", Some(("radius", 0.375)), "rbevelboth", 0.15, 8),
    ("keyhole", Some(("radius", 0.375)), "stepped64", 0.003, 64),
    ("keyhole", Some(("radius", 0.375)), "stepped64", 0.003, 8),
    ("keyhole", Some(("radius", 0.375)), "stepped8", 0.02, 64),
    ("keyhole", Some(("radius", 0.375)), "stepped8", 0.02, 8),
    ("logarithmic_spiral_band", Some(("growth", 2.25)), "chamfer", 0.005, 256),
    ("logarithmic_spiral_band", Some(("growth", 2.25)), "chamferboth", 0.005, 256),
    ("logarithmic_spiral_band", Some(("growth", 2.25)), "rbevel", 0.005, 256),
    ("logarithmic_spiral_band", Some(("growth", 3.4699999999999998)), "pillow", 0.01, 256),
    ("logarithmic_spiral_band", Some(("growth", 3.4699999999999998)), "pillow", 0.03, 256),
    ("logarithmic_spiral_band", Some(("growth", 3.4699999999999998)), "rbevel", 0.02, 256),
    ("logarithmic_spiral_band", Some(("growth", 3.4699999999999998)), "rbevelboth", 0.02, 256),
    ("ogee_arch", Some(("radius", 0.25)), "pillow", 0.2, 256),
    ("superformula", Some(("a", 0.25)), "pillow", 0.01, 64),
    ("superformula", Some(("a", 0.25)), "pillow", 0.03, 256),
    ("superformula", Some(("a", 0.25)), "rbevel", 0.005, 64),
    ("superformula", Some(("a", 0.25)), "rbevel", 0.02, 256),
    ("superformula", Some(("a", 0.25)), "rbevelboth", 0.005, 64),
    ("superformula", Some(("a", 0.25)), "rbevelboth", 0.02, 256),
    ("superformula", Some(("a", 0.32499999999999996)), "pillow", 0.05, 256),
    ("superformula", Some(("a", 0.32499999999999996)), "rbevel", 0.05, 256),
    ("superformula", Some(("a", 0.32499999999999996)), "rbevelboth", 0.05, 256),
    ("superformula", Some(("a", 0.625)), "pillow", 0.01, 256),
    ("superformula", Some(("b", 0.25)), "pillow", 0.01, 256),
    ("superformula", Some(("b", 0.25)), "rbevel", 0.005, 256),
    ("superformula", Some(("b", 0.25)), "rbevelboth", 0.005, 256),
    ("superformula", Some(("b", 0.32499999999999996)), "pillow", 0.01, 256),
    ("superformula", Some(("b", 0.32499999999999996)), "rbevel", 0.005, 256),
    ("superformula", Some(("b", 0.32499999999999996)), "rbevel", 0.02, 256),
    ("superformula", Some(("b", 0.32499999999999996)), "rbevelboth", 0.005, 256),
    ("superformula", Some(("b", 0.32499999999999996)), "rbevelboth", 0.02, 256),
    ("superformula", Some(("b", 0.625)), "pillow", 0.01, 256),
    ("superformula", Some(("b", 0.625)), "rbevel", 0.02, 256),
    ("superformula", Some(("b", 0.625)), "rbevelboth", 0.02, 256),
    ("superformula", Some(("b", 1.06)), "pillow", 0.05, 256),
    ("superformula", Some(("b", 1.06)), "rbevel", 0.05, 256),
    ("superformula", Some(("b", 1.06)), "rbevelboth", 0.05, 256),
    ];
    let mut lost: Vec<String> = Vec::new();
    for (name, arg, profile, share, detail) in keys {
        let args: Vec<(&str, f64)> = arg.into_iter().collect();
        let f = given(name, &args);
        let w = extent(&f);
        let t = (2.2 * share * w).max(0.1 * w);
        let solid = match profile {
            "pillow" => pillow(&f, 0.05 * w, 0.05 * w, share * w),
            "rbevel" => bevelled(&f, t, share * w, true, false),
            "rbevelboth" => bevelled(&f, t, share * w, true, true),
            "chamfer" => bevelled(&f, t, share * w, false, false),
            "chamferboth" => bevelled(&f, t, share * w, false, true),
            p => stepped(&f, p["stepped".len()..].parse().unwrap(), 0.02 * w, share * w),
        };
        let built = solid.map(|s| s.with_search(0)).and_then(|s| s.count(detail).and_then(|_| s.build(detail)));
        if let Err(e) = built {
            lost.push(format!("{name} {arg:?} {profile} {share} at {detail}: {e:?}"));
        }
    }
    assert!(lost.is_empty(), "{} of 67 keys are refused again: {lost:#?}", lost.len());
}

/// The ordinary cases (promise 1's table) at the sizes and details given, with and without the
/// modeller's floor, each with its key; with the modeller's own heart and crescent where their
/// details are asked.
fn ordinary_cases(sizes: &[f64], details: &[u32]) -> Vec<(String, Solid, u32)> {
    let mut out = Vec::new();
    for &size_of in sizes {
        for (label, f) in ordinary_figures(size_of) {
            let w = extent(&f);
            for &d in details {
                for x in [0.01, 0.03, 0.05, 0.1] {
                    let t = (2.2 * x * w).max(0.1 * w);
                    for (what, s) in [("pillow", pillow(&f, 0.05 * w, 0.05 * w, x * w).unwrap()), ("bevel", bevelled(&f, t, x * w, false, false).unwrap()), ("round bevel", bevelled(&f, t, x * w, true, false).unwrap())] {
                        for floor in [0.0, 2.5e-5] {
                            let s = if floor > 0.0 { s.with_floor(floor) } else { s.clone() };
                            out.push((format!("{label} {size_of} m {what} {x} at {d} floor {floor}"), s, d));
                        }
                    }
                }
            }
        }
    }
    let heart = given("heart", &[("width", 0.3)]);
    for &d in details.iter().filter(|&&d| d == 64 || d == 128) {
        for i in [0.0015, 0.0018675, 0.00224, 0.0026, 0.0033, 0.006, 0.012, 0.03] {
            for floor in [0.0, 2.5e-5] {
                let s = pillow(&heart, 0.02, 0.02, i).unwrap();
                out.push((format!("the modeller's heart pillowed {i} at {d} floor {floor}"), if floor > 0.0 { s.with_floor(floor) } else { s }, d));
            }
        }
    }
    if details.contains(&256) {
        let crescent = given("lune", &[("radius", 0.15), ("cut", 0.135), ("offset", 0.075)]);
        for floor in [0.0, 2.5e-5] {
            let s = pillow(&crescent, 0.015, 0.015, 0.03).unwrap();
            out.push((format!("the modeller's crescent pillowed 0.03 at 256 floor {floor}"), if floor > 0.0 { s.with_floor(floor) } else { s }, 256));
        }
    }
    out
}

/// The reviewer's eight figures (dart, star, gear, lune, teardrop, heart, flower, hypocycloid) at
/// their defaults, raised as the reviewer's checker raises them (pillows of the insets given,
/// round bevels and chamfers of one edge and both, terraces), at the details given.
fn eight_cases(details: &[u32], pillows: &[f64]) -> Vec<(String, Solid, u32)> {
    let mut out = Vec::new();
    for name in ["dart", "star", "gear", "lune", "teardrop", "heart", "flower", "hypocycloid"] {
        let f = fig(name);
        let w = extent(&f);
        let mut v: Vec<(String, Result<Solid, Error>)> = Vec::new();
        for &fr in pillows {
            v.push((format!("pillow {fr}"), pillow(&f, 0.05 * w, 0.05 * w, fr * w)));
        }
        for fr in [0.005, 0.02, 0.05, 0.15] {
            let t = (2.2 * fr * w).max(0.1 * w);
            for (round, both) in [(true, false), (true, true), (false, false), (false, true)] {
                v.push((format!("bevel {fr} round {round} both {both}"), bevelled(&f, t, fr * w, round, both)));
            }
        }
        for (n, fr) in [(3u32, 0.01), (8, 0.02), (64, 0.003)] {
            v.push((format!("stepped {n} {fr}"), stepped(&f, n, 0.02 * w, fr * w)));
        }
        for (what, s) in v {
            let Ok(s) = s else { continue };
            for &d in details {
                out.push((format!("{name} {what} at {d}"), s.clone(), d));
            }
        }
    }
    out
}

/// The failures of the fold test over `cases`: a case that does not build (where `must`), and any
/// built model with a face that points into its solid ([`Mesh::turned_in`]); and how many models
/// it looked at.
fn folds_in(cases: Vec<(String, Solid, u32)>, must: bool) -> (Vec<String>, usize, [u64; 2]) {
    let (mut failed, mut looked, mut cost) = (Vec::new(), 0, [0u64; 2]);
    for (key, s, d) in cases {
        let s = s.with_search(0);
        match s.build(d) {
            Ok(m) => {
                looked += 1;
                if s.work_spent() > 0 {
                    cost = [cost[0] + check_charge(&m), cost[1] + s.work_spent()];
                }
                if let Some(t) = m.turned_in() {
                    failed.push(format!("{key}: {t:?}"));
                }
            }
            Err(e) if must => failed.push(format!("{key}: not built: {e}")),
            Err(_) => {}
        }
    }
    (failed, looked, cost)
}

/// **No built model has a face turned inward** (the lead's decision of 2026-11-28: a face whose
/// normal points into the solid is a refusal, not a model). A fold keeps every edge paired and the
/// volume positive, so [`Mesh::validate`] passes it; the raise's own check looks for it
/// ([`crate::plica`]), and this test looks again, from outside the raise, at what it returns: the
/// ordinary cases at 30 cm, details 16 and 64, with and without the modeller's floor (each must
/// build), and the reviewer's eight figures at detail 16 (each that builds). The full set is
/// [`no_built_model_has_a_face_turned_inward_anywhere`].
#[test]
fn no_built_model_has_a_face_turned_inward() {
    let (failed, n, _) = folds_in(ordinary_cases(&[0.3], &[16, 64]), true);
    assert!(failed.is_empty(), "{} of {n} ordinary cases: {failed:#?}", failed.len());
    let (failed, n, _) = folds_in(eight_cases(&[16], &[0.01, 0.1, 0.3]), false);
    assert!(failed.is_empty(), "{} of {n} built models of the eight figures: {failed:#?}", failed.len());
    assert!(n >= 100, "only {n} of the eight figures' models built");
}

/// The same over the whole of promise 1's table (5 cm, 30 cm and 5 m; details 16, 64, 128 and
/// 256; the modeller's heart and crescent) and the eight figures at details 8, 32, 64 and 256.
#[test]
#[ignore = "minutes in release: every ordinary case and the eight figures at four details"]
fn no_built_model_has_a_face_turned_inward_anywhere() {
    let (failed, n, [check, spent]) = folds_in(ordinary_cases(&[0.05, 0.3, 5.0], &[16, 64, 128, 256]), true);
    assert!(failed.is_empty(), "{} of {n} ordinary cases: {failed:#?}", failed.len());
    let share = check as f64 / spent as f64;
    assert!(share <= CHECK_SHARE, "over the table the check charged {check} of {spent} steps: {:.2}%", 100.0 * share);
    let (failed, n, _) = folds_in(eight_cases(&[8, 32, 64, 256], &[0.002, 0.01, 0.03, 0.05, 0.1, 0.2, 0.3, 0.45]), false);
    assert!(failed.is_empty(), "{} of {n} built models of the eight figures: {failed:#?}", failed.len());
}

/// The two models an independent picture check saw red in (2026-11-28): the 30 cm gear of 12
/// teeth pillowed at 10% and the 30 cm heart pillowed at 3%, at detail 64, as the pictured recipes
/// ask, with and without the modeller's floor. Neither has a face turned in: the red was the
/// camera's near plane (0.05 m) cutting the solid open, its eye 0.07 and 0.06 m from the point it
/// looked at. And a face turned by hand in each (a side, a round's triangle, the top) is found.
#[test]
fn the_pictured_gear_and_heart_have_no_face_turned_in() {
    let gear = given("gear", &[("teeth", 12.0), ("root", 0.12025748049687596), ("tip", 0.15032185062109493)]);
    let heart = given("heart", &[("width", 0.3)]);
    for (what, s) in [("gear, pillow 10%", pillow(&gear, 0.015, 0.015, 0.03).unwrap()), ("heart, pillow 3%", pillow(&heart, 0.015, 0.015, 0.009).unwrap())] {
        for floor in [0.0, 2.5e-5] {
            let s = if floor > 0.0 { s.with_floor(floor) } else { s.clone() }.with_search(0);
            assert!(s.past_its_events(64).unwrap(), "{what}: not past its events");
            let m = s.build(64).unwrap_or_else(|e| panic!("{what} floor {floor}: {e}"));
            assert_eq!(m.turned_in(), None, "{what} floor {floor}");
            let mut faces: Vec<usize> = Vec::new();
            for want in ["side", "round", "top"] {
                faces.extend(m.faces.iter().position(|f| m.surfaces[f.surface as usize].name.starts_with(want)));
            }
            assert_eq!(faces.len(), 3, "{what}: a side, a round and a top");
            for k in faces {
                let mut bad = m.clone();
                bad.faces[k].verts.reverse();
                assert!(bad.turned_in().is_some(), "{what}: face {k} reversed was not found");
            }
        }
    }
}

/// A fold that stays closed: a corner of a slab's top pushed down through its bottom. Every edge
/// is still met once each way; the faces round that corner now pass through the solid, and one of
/// them is found turned in.
#[test]
fn a_fold_that_keeps_the_mesh_closed_is_found() {
    let mut m = crate::raise::slab(&fig("heart"), 0.1).unwrap().build(16).unwrap();
    assert_eq!(m.turned_in(), None);
    let top = (0..m.faces.len()).filter(|&k| m.area_vector(&m.faces[k])[1] > 0.0).max_by_key(|&k| m.faces[k].verts.len()).unwrap();
    let v = m.faces[top].verts[m.faces[top].verts.len() / 2] as usize;
    m.points[v][1] = -0.3;
    assert!(m.turned_in().is_some(), "a corner pushed through the bottom: no face found turned in");
}

/// The steps the fold check charges for `m`, every part allowed.
fn check_charge(m: &Mesh) -> u64 {
    let _scope = crate::ultra::ops::Scope::enter();
    let mut n = 0u64;
    assert!(m.turned_in_paced(&mut |k| {
        n += k;
        true
    }).is_some());
    n
}

/// Over `cases`: the steps the fold check charged, the steps their builds charged (the check's
/// among them), and how many were built past their events (the raises the check is part of).
fn check_share(cases: Vec<(String, Solid, u32)>) -> (u64, u64, usize) {
    let (mut check, mut spent, mut n) = (0u64, 0u64, 0usize);
    for (_, s, d) in cases {
        let s = s.with_search(0);
        if !s.past_its_events(d).unwrap_or(false) {
            continue;
        }
        if let Ok(m) = s.build(d) {
            check += check_charge(&m);
            spent += s.work_spent();
            n += 1;
        }
    }
    (check, spent, n)
}

/// The most of a build's steps the fold check may charge, over the table's cases: 7% (measured
/// 2026-11-28: 6.65% over the 262 builds past their events at 30 cm, details 16 and 64).
const CHECK_SHARE: f64 = 0.07;

/// **The fold check costs a few per cent of a build** (the lead's decision after slice 7: the
/// check may not cost a build). Over the table's cases at 30 cm, details 16 and 64, with and
/// without the modeller's floor, the steps the check charges are at most [`CHECK_SHARE`] of all the
/// steps their builds charged. The whole table is in
/// [`no_built_model_has_a_face_turned_inward_anywhere`].
#[test]
fn the_fold_check_costs_a_few_per_cent_of_a_build() {
    let (check, spent, n) = check_share(ordinary_cases(&[0.3], &[16, 64]));
    assert!(n >= 100, "only {n} built past their events");
    let share = check as f64 / spent as f64;
    assert!(share <= CHECK_SHARE, "the check charged {check} of {spent} steps over {n} builds: {:.2}%", 100.0 * share);
}

/// **The fold check is charged before its work** (as every other part of a raise is: [`Meter`]):
/// on the pictured gear (pillow 10%, detail 64) it does no more operations than it charges, and
/// under budgets that stop it in each of its parts (and in its faces, at a spread of them) it does
/// none after its meter refused.
#[test]
fn the_fold_check_is_charged_before_its_work() {
    use crate::ultra::{ops, Meter};
    let _watch = ops::Watch::new();
    let gear = given("gear", &[("teeth", 12.0), ("root", 0.12025748049687596), ("tip", 0.15032185062109493)]);
    let m = pillow(&gear, 0.015, 0.015, 0.03).unwrap().with_search(0).build(64).unwrap();
    let mut asks: Vec<u64> = Vec::new();
    ops::reset();
    let on = ops::On::new();
    let r = m.turned_in_paced(&mut |k| {
        asks.push(k);
        true
    });
    drop(on);
    let (done, _, _) = ops::read();
    let charged: u64 = asks.iter().sum();
    assert_eq!(r, Some(None));
    assert!(done > 0 && done <= charged, "{done} operations for {charged} steps");
    let mut sums: Vec<u64> = asks.iter().scan(0u64, |s, &k| {
        *s += k;
        Some(*s)
    }).collect();
    let spread: Vec<u64> = (0..64).map(|i| sums[i * (sums.len() - 1) / 63]).collect();
    sums.truncate(6);
    for budget in sums.into_iter().chain(spread).map(|s| s - 1) {
        let meter = Meter::new(budget, None);
        ops::reset();
        let on = ops::On::new();
        let r = m.turned_in_paced(&mut |k| meter.spend(k).is_ok());
        drop(on);
        let (done, _, late) = ops::read();
        assert!(r.is_none(), "a budget of {budget} let the check finish");
        assert!(done <= budget && late == 0, "budget {budget}: {done} operations, {late} after the refusal");
    }
}

/// **A round join's corners are welded as the join is made** (seeded fault F8 took the weld away
/// and the ordinary cases at details 16 to 128 still built: what it does is keep a join's corners
/// apart). The 30 cm heart pillowed and round-bevelled at 0.5 to 0.7% at detail 64, with no floor:
/// with the weld no two of its points stand nearer than 10.2 µm (33 µm in most), without it 2.2 to
/// 2.8 µm (the join's corners at the notch, a few apart). The test holds a fifth of the weld
/// distance (`WELD` of the plan's diagonal: 40 µm here, so 8.1 µm), between the two.
#[test]
fn a_round_joins_corners_are_welded_at_the_hearts_notch() {
    let (_, heart) = ordinary_figures(0.3).into_iter().find(|f| f.0 == "heart").unwrap();
    let w = extent(&heart);
    for x in [0.005, 0.006, 0.007] {
        let t = (2.2 * x * w).max(0.1 * w);
        for (what, s) in [("pillow", pillow(&heart, 0.05 * w, 0.05 * w, x * w).unwrap()), ("round bevel", bevelled(&heart, t, x * w, true, false).unwrap())] {
            let s = s.with_search(0);
            assert!(s.past_its_events(64).unwrap(), "{what} {x}: not past its events");
            let m = s.build(64).unwrap_or_else(|e| panic!("{what} {x}: {e}"));
            let (lo, hi) = m.bounds().unwrap();
            let weld = crate::ultra::WELD * crate::maths::dist([lo[0], lo[2]], [hi[0], hi[2]]);
            let least = least_distance(&m);
            assert!(least >= 0.2 * weld, "{what} {x}: two points {least:e} apart, under a fifth of the weld distance {weld:e}");
        }
    }
}

/// **A corner born at a level keeps its point in a join's weld** (seeded fault F12 took that
/// away and the heart's test at 256 still passed: a later try built it). The 30 cm heart at
/// detail 128, pillowed at 6.8% under the modeller's floor and at 8.4% with none and under it,
/// round-bevelled at 8.4%: with the corner kept three are built by the first try, at their own
/// tolerances, and one by the second; without it each is refused three or four tries (a face
/// beside the node does not close) and a later tolerance builds a different mesh (4% more points,
/// its least gap up to a third smaller).
/// How many tries each case of [`a_corner_born_at_a_level_is_kept_at_its_node`] is refused before
/// it is built (measured 2026-11-28; without the corner kept: 3, 3, 4 and 3).
const KEPT_AT: &[(&str, u32)] = &[("pillow 6.8% floored", 1), ("pillow 8.4%", 0), ("pillow 8.4% floored", 0), ("round bevel 8.4%", 0)];

#[test]
fn a_corner_born_at_a_level_is_kept_at_its_node() {
    let (_, heart) = ordinary_figures(0.3).into_iter().find(|f| f.0 == "heart").unwrap();
    let w = extent(&heart);
    let mut got: Vec<(&str, u32)> = Vec::new();
    let t = |x: f64| (2.2 * x * w).max(0.1 * w);
    for (what, s, floor) in [
        ("pillow 6.8% floored", pillow(&heart, 0.05 * w, 0.05 * w, 0.068 * w).unwrap(), 2.5e-5),
        ("pillow 8.4%", pillow(&heart, 0.05 * w, 0.05 * w, 0.084 * w).unwrap(), 0.0),
        ("pillow 8.4% floored", pillow(&heart, 0.05 * w, 0.05 * w, 0.084 * w).unwrap(), 2.5e-5),
        ("round bevel 8.4%", bevelled(&heart, t(0.084), 0.084 * w, true, false).unwrap(), 0.0),
    ] {
        let s = if floor > 0.0 { s.with_floor(floor) } else { s }.with_search(0);
        crate::ultra::TRIED.with(|c| c.set(u32::MAX));
        s.build(128).unwrap_or_else(|e| panic!("{what}: {e}"));
        got.push((what, crate::ultra::TRIED.with(std::cell::Cell::get)));
    }
    assert_eq!(got, KEPT_AT, "the tries each was refused before it was built");
}

/// The samples of `figure` at `detail` as points of a mesh with no faces (for their least gap).
fn samples_at(figure: &Spec, detail: u32) -> Mesh {
    let (rings, _) = crate::raise::rings_of(figure, "slab").unwrap();
    let sm = crate::raise::sample(&rings, detail);
    Mesh { points: sm.q.iter().map(|p| [p[0], 0.0, p[1]]).collect(), faces: Vec::new(), surfaces: Vec::new(), chord_error: 0.0 }
}

/// **The floor's simplification is charged before its work** (a seeded fault of 2026-11-28, F7,
/// took its charge a pass away and no test saw it: the whole plan's charges hid it). A heart
/// 2.5 mm wide at detail 4096 under a 25 µm floor loses most of its notch's and point's samples:
/// the simplification alone does no more operations than it charged, and a budget under its first
/// pass stops it before any.
#[test]
fn the_floors_simplification_is_charged_before_its_work() {
    use crate::ultra::{ops, simplified, Meter};
    let _watch = ops::Watch::new();
    let heart = given("heart", &[("width", 0.0025)]);
    let (rings, _) = crate::raise::rings_of(&heart, "slab").unwrap();
    let sm = crate::raise::sample(&rings, 4096);
    ops::reset();
    let on = ops::On::new();
    let s = simplified(&sm, 2.5e-5, &Meter::new(u64::MAX, None)).unwrap();
    drop(on);
    let (done, charged, _) = ops::read();
    assert!(s.q.len() < sm.q.len(), "nothing was simplified: {} samples", sm.q.len());
    assert!(done > 0 && done <= charged, "{done} operations, {charged} steps charged");
    ops::reset();
    let on = ops::On::new();
    let r = simplified(&sm, 2.5e-5, &Meter::new(10, None));
    drop(on);
    let (done, _, late) = ops::read();
    assert!(r.is_err(), "a budget of 10 steps simplified {} samples", sm.q.len());
    assert_eq!((done, late), (0, 0), "operations done before the refusal, and after it");
}

/// **The detail a refusal under the floor names keeps the floor** (seeded fault F9: the search
/// named the first detail that does not, and no test saw it, since no figure of the tests reached
/// that refusal with a detail to name). A heart 2.5 mm wide, whose samples bunch at its notch and
/// point as the detail grows: at 4096 they stand nearer than 25 µm; the detail named is the
/// greatest whose samples keep 25 µm apart (the next one's do not), and the heart pillowed under
/// that floor is not refused for its samples there.
#[test]
fn the_detail_a_floor_refusal_names_keeps_the_floor() {
    let floor = 2.5e-5;
    let heart = given("heart", &[("width", 0.0025)]);
    assert!(least_distance(&samples_at(&heart, 4096)) < floor, "the heart's samples keep the floor at 4096");
    let k = crate::raise::detail_that_holds(&heart, floor, 4096).expect("a detail is named");
    let (at, next) = (least_distance(&samples_at(&heart, k)), least_distance(&samples_at(&heart, k + 1)));
    assert!(k < 4096 && at >= floor && next < floor, "named {k}: its samples {at:e} apart, the next detail's {next:e}");
    let r = pillow(&heart, 1.25e-4, 1.25e-4, 2.5e-4).unwrap().with_floor(floor).with_search(0).build(k);
    assert_ne!(rule(&r), "figure_under_floor", "at the detail named, {k}: {r:?}");
}

/// The greatest distance of a point of `m`'s round from where the round's profile puts it, as a
/// share of the inset `i`: each point's distance in plan from the outline (the bottom's edges)
/// against the inset `s_of` its height asks for (`None` below the round).
fn profile_error(m: &Mesh, s_of: &dyn Fn(f64) -> Option<f64>, i: f64) -> f64 {
    let mut segs: Vec<([f64; 2], [f64; 2])> = Vec::new();
    for f in m.faces.iter().filter(|f| f.verts.iter().all(|&v| m.points[v as usize][1] == 0.0)) {
        for k in 0..f.verts.len() {
            let (a, b) = (m.points[f.verts[k] as usize], m.points[f.verts[(k + 1) % f.verts.len()] as usize]);
            segs.push(([a[0], a[2]], [b[0], b[2]]));
        }
    }
    let mut worst = 0.0f64;
    for p in &m.points {
        let Some(s) = s_of(p[1]) else { continue };
        let d = segs.iter().map(|&(a, b)| {
            let (e, w) = ([b[0] - a[0], b[1] - a[1]], [p[0] - a[0], p[2] - a[1]]);
            let l2 = e[0] * e[0] + e[1] * e[1];
            let t = if l2 > 0.0 { ((w[0] * e[0] + w[1] * e[1]) / l2).clamp(0.0, 1.0) } else { 0.0 };
            let (a, b) = (w[0] - t * e[0], w[1] - t * e[1]);
            (a * a + b * b).sqrt()
        }).fold(f64::INFINITY, f64::min);
        worst = worst.max((d - s).abs() / i);
    }
    worst
}

/// **An inward corner is joined round, and the round keeps its profile there** (the first picture
/// check, 2026-11-28: the star's "five inner corners creased"; the plain raise mitred them, and its
/// rings stood up to 22% of the inset farther from the outline than the profile asks at a star's
/// inner corner, 18% at a gear's roots). The pictured 30 cm star and gear at 3% and 10%, pillowed
/// and round-bevelled, at detail 64: every point of the round stands within 2.5% of the inset of
/// where the profile puts it (measured: 0.1% for the star and the gear at 3%; 1.8% for the gear at
/// 10%, whose teeth end in ridges).
#[test]
fn an_inward_corner_is_joined_round_and_the_round_keeps_its_profile() {
    let star = given("star", &[("points", 5.0), ("outer", 0.15771933363574006), ("inner", 0.06308773345429602)]);
    let gear = given("gear", &[("teeth", 12.0), ("root", 0.12025748049687596), ("tip", 0.15032185062109493)]);
    for (name, f) in [("star", star), ("gear", gear)] {
        for x in [0.03, 0.1] {
            let i: f64 = x * 0.3;
            let (t, r, tb) = (0.015, 0.015, (2.2 * i).max(0.03));
            let pil = move |y: f64| (y >= t).then(|| i * (1.0 - (1.0 - { let u = ((y - t) / r).min(1.0); u * u }).sqrt()));
            let rb = move |y: f64| (y >= tb - i).then(|| i * (1.0 - (1.0 - { let u = ((y - (tb - i)) / i).min(1.0); u * u }).sqrt()));
            for (what, s, s_of) in [("pillow", pillow(&f, t, r, i).unwrap(), &pil as &dyn Fn(f64) -> Option<f64>), ("round bevel", bevelled(&f, tb, i, true, false).unwrap(), &rb)] {
                let s = s.with_search(0);
                assert!(s.past_its_events(64).unwrap(), "{name} {what} {x}: not joined round");
                let m = s.build(64).unwrap_or_else(|e| panic!("{name} {what} {x}: {e}"));
                let e = profile_error(&m, s_of, i);
                assert!(e <= 0.025, "{name} {what} {x}: a point of the round {:.1}% of the inset off its profile", 100.0 * e);
            }
        }
    }
}

/// Real game shapes (heart, crescent/lune, 5-point star, dart, 12-tooth gear, shield, keyhole,
/// round arch) build cleanly as raised/pillowed solids with 0 turned-in faces (`Mesh::turned_in`),
/// both with and without the modeller's 25 µm floor; while degenerate extreme high-frequency /
/// 256-gon sawtooth bands are refused quickly by name (`too_much_work`) before O(V²) candidate
/// pairing.
#[test]
fn real_game_shapes_have_no_turned_in_faces_and_extreme_sawtooth_is_refused_by_name() {
    let real_shapes: [(&str, Spec); 8] = [
        ("heart", given("heart", &[("width", 0.3)])),
        ("crescent", given("lune", &[("radius", 0.15), ("cut", 0.135), ("offset", 0.075)])),
        ("star_5", given("star", &[("points", 5.0), ("outer", 0.15), ("inner", 0.06)])),
        ("dart", given("dart", &[("width", 0.24), ("length", 0.30), ("notch", 0.12)])),
        ("gear_12", given("gear", &[("teeth", 12.0), ("root", 0.12), ("tip", 0.15)])),
        ("shield", given("shield", &[("width", 0.25), ("height", 0.30)])),
        ("keyhole", given("keyhole", &[("radius", 0.08), ("slot", 0.06), ("length", 0.20)])),
        ("arch", given("round_arch", &[("width", 0.25), ("height", 0.30)])),
    ];
    for (name, f) in &real_shapes {
        let w = size(f);
        let inset = if *name == "keyhole" { 0.015 * w } else { 0.05 * w };
        for floor in [0.0, 2.5e-5] {
            let s = pillow(f, 0.06 * w, 0.06 * w, inset).unwrap();
            let s = if floor > 0.0 { s.with_floor(floor) } else { s }.with_search(0);
            let m = s.build(64).unwrap_or_else(|e| panic!("{name} (floor {floor}): {e}"));
            m.validate(0).unwrap_or_else(|e| panic!("{name} (floor {floor}) invalid: {e:?}"));
            assert!(m.turned_in().is_none(), "{name} (floor {floor}) had a turned-in face: {:?}", m.turned_in());
        }
    }
    // Degenerate high-frequency / 256-gon sawtooth and zigzag bands + 200-tooth gears past their
    // first event must be refused cleanly by name before blowing up O(V²) candidate pairing.
    let degenerate: [(&str, Spec, f64); 3] = [
        ("sawtooth_256", given("sawtooth_band", &[("length", 2.0), ("base", 0.1), ("height", 0.2), ("teeth", 256.0)]), 0.02),
        ("zigzag_256", given("zigzag_band", &[("length", 2.0), ("height", 0.2), ("teeth", 256.0), ("thickness", 0.05)]), 0.015),
        ("gear_200", given("gear", &[("teeth", 200.0), ("root", 0.4), ("tip", 0.5)]), 0.03),
    ];
    for (name, f, inset) in &degenerate {
        let s = pillow(f, 0.05, 0.05, *inset).unwrap().with_search(0);
        let r = s.build(64);
        assert!(
            matches!(rule(&r), "too_much_work" | "inset_past_middle" | "inset_meets_parallel_sides"),
            "{name} should be refused cleanly by name, got: {r:?}"
        );
        assert!(s.work_spent() < 500_000, "{name} spent too many steps before refusing: {}", s.work_spent());
    }
}

// ---------------------------------------------------------------------------------------------
// Deterministic CPU 3-panel visual capture helper for m6-margo raised/pillowed figures
// (env-gated on `SPECULA_MARGO_CAPTURES`; returns immediately when unset so normal CI touches
// no disk).

/// Renders one raised `Mesh` from 3 orthographic views (3/4 hero, top plan, side profile) over a
/// reference grid into a 1200×400 RGBA8 PNG. Uses `specula_core::dmath` only.
fn render_margo_triptych(mesh: &Mesh, base_rgb: [f64; 3], rim_rgb: [f64; 3]) -> Vec<u8> {
    use specula_core::dmath::{ceil_f64, floor_f64, sin_cos_f64};
    const PW: usize = 400;
    const PH: usize = 400;
    const W: usize = PW * 3;
    const H: usize = PH;
    let mut rgba = vec![0u8; W * H * 4];
    let mut depth = vec![f64::INFINITY; W * H];
    for y in 0..H {
        let t = y as f64 / (H - 1) as f64;
        let bg = [(224.0 - 22.0 * t) as u8, (228.0 - 20.0 * t) as u8, (235.0 - 16.0 * t) as u8, 255];
        for x in 0..W {
            let p = if x == PW || x == 2 * PW { [152, 160, 170, 255] } else { bg };
            let i = (y * W + x) * 4;
            rgba[i..i + 4].copy_from_slice(&p);
        }
    }
    let mut bmin = [f64::INFINITY; 3];
    let mut bmax = [f64::NEG_INFINITY; 3];
    for p in &mesh.points {
        for k in 0..3 {
            bmin[k] = bmin[k].min(p[k]);
            bmax[k] = bmax[k].max(p[k]);
        }
    }
    let center = [(bmin[0] + bmax[0]) * 0.5, (bmin[1] + bmax[1]) * 0.5, (bmin[2] + bmax[2]) * 0.5];
    let extent = [bmax[0] - bmin[0], bmax[1] - bmin[1], bmax[2] - bmin[2]];
    let diag = (extent[0] * extent[0] + extent[1] * extent[1] + extent[2] * extent[2]).sqrt().max(0.05);
    let norm3 = |v: [f64; 3]| -> [f64; 3] {
        let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        if l > 1e-12 { [v[0] / l, v[1] / l, v[2] / l] } else { [0.0, 1.0, 0.0] }
    };
    let dot3 = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let cross3 = |a: [f64; 3], b: [f64; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    let sub3 = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let tris = mesh.triangles();
    // Accumulate smooth vertex normals across all non-cap curved bevel bands (surface.smooth).
    let mut smooth_n = vec![[0.0f64; 3]; mesh.points.len()];
    for &(fi, tri) in &tris {
        let f = &mesh.faces[fi as usize];
        if mesh.surfaces.get(f.surface as usize).is_some_and(|s| s.smooth) {
            let v0 = mesh.points[tri[0] as usize];
            let v1 = mesh.points[tri[1] as usize];
            let v2 = mesh.points[tri[2] as usize];
            let n = cross3(sub3(v1, v0), sub3(v2, v0));
            for &vi in &tri {
                let sn = &mut smooth_n[vi as usize];
                sn[0] += n[0];
                sn[1] += n[1];
                sn[2] += n[2];
            }
        }
    }
    let l_key = norm3([0.42, 0.80, 0.42]);
    let l_fill = norm3([-0.55, 0.45, -0.50]);
    let pad = extent[0].max(extent[2]) * 0.70;
    let gy = bmin[1] - 0.0004;
    let g_quad = [
        [center[0] - pad, gy, center[2] - pad],
        [center[0] + pad, gy, center[2] - pad],
        [center[0] + pad, gy, center[2] + pad],
        [center[0] - pad, gy, center[2] + pad],
    ];
    let g_tris = [[g_quad[0], g_quad[1], g_quad[2]], [g_quad[0], g_quad[2], g_quad[3]]];
    // Views: 3/4 front-left elevated, top-down plan, side profile.
    let views: [(f64, f64, f64); 3] = [
        (32.0, 38.0, (PW as f64 * 0.82) / diag),
        (0.0, 89.5, (PW as f64 * 0.82) / extent[0].max(extent[2]).max(0.05)),
        (12.0, 8.0, (PW as f64 * 0.84) / extent[0].max(extent[2]).max(0.05)),
    ];
    for (panel, &(yaw_deg, pitch_deg, scale)) in views.iter().enumerate() {
        let (sy, cy) = sin_cos_f64(yaw_deg.to_radians());
        let (sp, cp) = sin_cos_f64(pitch_deg.to_radians());
        let fwd = [sy * cp, sp, cy * cp];
        let right = norm3(cross3([0.0, 1.0, 0.0], fwd));
        let up = cross3(fwd, right);
        let x_off = panel * PW;
        let project = |p: [f64; 3]| -> [f64; 3] {
            let d = sub3(p, center);
            [(x_off as f64) + (PW as f64) * 0.5 + dot3(d, right) * scale, (PH as f64) * 0.52 - dot3(d, up) * scale, -dot3(d, fwd)]
        };
        let mut raster = |v: [[f64; 3]; 3], vn: [[f64; 3]; 3], color: [f64; 3], ground: bool| {
            let p = [project(v[0]), project(v[1]), project(v[2])];
            let area = (p[1][0] - p[0][0]) * (p[2][1] - p[0][1]) - (p[1][1] - p[0][1]) * (p[2][0] - p[0][0]);
            if area.abs() < 1e-6 {
                return;
            }
            let min_x = (floor_f64(p[0][0].min(p[1][0]).min(p[2][0])) as isize).max(x_off as isize);
            let max_x = (ceil_f64(p[0][0].max(p[1][0]).max(p[2][0])) as isize).min((x_off + PW - 1) as isize);
            let min_y = (floor_f64(p[0][1].min(p[1][1]).min(p[2][1])) as isize).max(0);
            let max_y = (ceil_f64(p[0][1].max(p[1][1]).max(p[2][1])) as isize).min((PH - 1) as isize);
            if min_x > max_x || min_y > max_y {
                return;
            }
            let (min_x, max_x, min_y, max_y) = (min_x as usize, max_x as usize, min_y as usize, max_y as usize);
            let inv = 1.0 / area;
            for py in min_y..=max_y {
                let fy = py as f64 + 0.5;
                for px in min_x..=max_x {
                    let fx = px as f64 + 0.5;
                    let w0 = ((p[1][0] - fx) * (p[2][1] - fy) - (p[1][1] - fy) * (p[2][0] - fx)) * inv;
                    let w1 = ((p[2][0] - fx) * (p[0][1] - fy) - (p[2][1] - fy) * (p[0][0] - fx)) * inv;
                    let w2 = 1.0 - w0 - w1;
                    if w0 < -1e-6 || w1 < -1e-6 || w2 < -1e-6 {
                        continue;
                    }
                    let z = w0 * p[0][2] + w1 * p[1][2] + w2 * p[2][2];
                    let idx = py * W + px;
                    if z < depth[idx] {
                        depth[idx] = z;
                        let rgb = if ground {
                            let wx = w0 * v[0][0] + w1 * v[1][0] + w2 * v[2][0];
                            let wz = w0 * v[0][2] + w1 * v[1][2] + w2 * v[2][2];
                            let step = 0.05;
                            let gx = (wx / step - floor_f64(wx / step)).min(1.0 - (wx / step - floor_f64(wx / step)));
                            let gz = (wz / step - floor_f64(wz / step)).min(1.0 - (wz / step - floor_f64(wz / step)));
                            let line = if gx < 0.04 || gz < 0.04 { 0.86 } else { 1.0 };
                            [color[0] * line, color[1] * line, color[2] * line]
                        } else {
                            let mut n = norm3([
                                w0 * vn[0][0] + w1 * vn[1][0] + w2 * vn[2][0],
                                w0 * vn[0][1] + w1 * vn[1][1] + w2 * vn[2][1],
                                w0 * vn[0][2] + w1 * vn[1][2] + w2 * vn[2][2],
                            ]);
                            if dot3(n, fwd) < 0.0 {
                                n = [-n[0], -n[1], -n[2]];
                            }
                            let diff = dot3(n, l_key).max(0.0) * 0.62 + dot3(n, l_fill).max(0.0) * 0.22 + 0.24;
                            let hvec = norm3([l_key[0] + fwd[0], l_key[1] + fwd[1], l_key[2] + fwd[2]]);
                            let ndh = dot3(n, hvec).max(0.0);
                            let spec = ndh * ndh * ndh * ndh * ndh * ndh * ndh * ndh * 34.0;
                            [color[0] * diff + spec, color[1] * diff + spec, color[2] * diff + spec]
                        };
                        let o = idx * 4;
                        rgba[o] = rgb[0].clamp(0.0, 255.0) as u8;
                        rgba[o + 1] = rgb[1].clamp(0.0, 255.0) as u8;
                        rgba[o + 2] = rgb[2].clamp(0.0, 255.0) as u8;
                        rgba[o + 3] = 255;
                    }
                }
            }
        };
        if panel != 1 {
            for tri in g_tris {
                raster(tri, [[0.0, 1.0, 0.0]; 3], [182.0, 188.0, 196.0], true);
            }
        }
        for &(fi, tri) in &tris {
            let f = &mesh.faces[fi as usize];
            let v = [mesh.points[tri[0] as usize], mesh.points[tri[1] as usize], mesh.points[tri[2] as usize]];
            let fnrm = norm3(cross3(sub3(v[1], v[0]), sub3(v[2], v[0])));
            let smooth = mesh.surfaces.get(f.surface as usize).is_some_and(|s| s.smooth);
            let vn = if smooth {
                [
                    norm3(smooth_n[tri[0] as usize]),
                    norm3(smooth_n[tri[1] as usize]),
                    norm3(smooth_n[tri[2] as usize]),
                ]
            } else {
                [fnrm; 3]
            };
            let col = if smooth { rim_rgb } else { base_rgb };
            raster(v, vn, col, false);
        }
    }
    specula_core::png::encode_rgba8(W as u32, H as u32, &rgba, specula_core::deflate::Level::Fastest)
}

#[test]
fn capture_margo_shapes_when_requested() {
    let Ok(dir) = std::env::var("SPECULA_MARGO_CAPTURES") else { return };
    if dir.trim().is_empty() {
        return;
    }
    std::fs::create_dir_all(&dir).unwrap();
    type CaptureCase = (&'static str, Spec, f64, f64, f64, [f64; 3], [f64; 3]);
    let cases: [CaptureCase; 5] = [
        ("margo_heart", given("heart", &[("width", 0.30)]), 0.018, 0.022, 0.024, [186.0, 62.0, 68.0], [214.0, 92.0, 96.0]),
        ("margo_crescent", given("lune", &[("radius", 0.15), ("cut", 0.135), ("offset", 0.075)]), 0.016, 0.020, 0.022, [202.0, 162.0, 62.0], [228.0, 192.0, 92.0]),
        ("margo_star", given("star", &[("points", 5.0), ("outer", 0.155), ("inner", 0.062)]), 0.016, 0.020, 0.016, [74.0, 126.0, 186.0], [106.0, 158.0, 214.0]),
        ("margo_dart", given("dart", &[("width", 0.24), ("length", 0.30), ("notch", 0.12)]), 0.016, 0.020, 0.020, [78.0, 154.0, 122.0], [110.0, 184.0, 150.0]),
        ("margo_gear", given("gear", &[("teeth", 12.0), ("root", 0.120), ("tip", 0.150)]), 0.018, 0.018, 0.014, [118.0, 126.0, 138.0], [154.0, 162.0, 174.0]),
    ];
    for (name, f, thick, rise, inset, base_rgb, rim_rgb) in cases {
        let s = pillow(&f, thick, rise, inset).unwrap().with_floor(2.5e-5).with_search(0);
        assert!(s.past_its_events(64).unwrap(), "{name}: expected past-events / round-joined raise");
        let m = s.build(64).unwrap_or_else(|e| panic!("{name}: {e}"));
        m.validate(0).unwrap_or_else(|e| panic!("{name} invalid: {e:?}"));
        assert!(m.turned_in().is_none(), "{name} turned-in: {:?}", m.turned_in());
        let png = render_margo_triptych(&m, base_rgb, rim_rgb);
        assert!(png.len() > 1024 && &png[..8] == b"\x89PNG\r\n\x1a\n", "{name}: bad png");
        let path = std::path::Path::new(&dir).join(format!("{name}.png"));
        std::fs::write(&path, png).unwrap();
    }
}
