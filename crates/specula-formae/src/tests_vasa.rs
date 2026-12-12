//! The drinking vessels (`forms::vasa`, R8-D3): the wall's machinery across every profile, the
//! handle as a part of its own, each form's named refusals and class boundaries, and the
//! research's ratios read back from the build.

use crate::maths::*;
use crate::table::Kind;
use crate::tests_solid::sound_solid_refusal;
use crate::tests_stage4::built_profile;
use crate::{Built, Error, Mesh, Spec};

const DETAIL: u32 = 16;

fn spec(name: &str, given: &[(&str, f64)]) -> Spec {
    Spec::new(name, Some(Kind::Solid), given).unwrap_or_else(|e| panic!("{name} {given:?}: {e}"))
}

fn mesh(b: Built) -> Mesh {
    match b {
        Built::Mesh(m) => m,
        _ => panic!("a vessel is a solid"),
    }
}

/// The distance from `p` to the polyline `q`.
fn off(p: Pt, q: &[Pt]) -> f64 {
    q.windows(2).map(|w| dist_to_segment(p, w[0], w[1])).fold(f64::INFINITY, f64::min)
}

/// A body's profile as built, split at the rim: the outside (from the axis along the base up to
/// the rim's outer corner, the highest point) and the inside (from the rim down to the floor's
/// corner, the floor's line to the axis left out).
fn sides(p: &[Pt]) -> (Vec<Pt>, Vec<Pt>) {
    let top = p.iter().map(|q| q[1]).fold(f64::NEG_INFINITY, f64::max);
    let k = p.iter().position(|q| q[1] == top).unwrap();
    (p[..=k].to_vec(), p[k + 1..p.len() - 1].to_vec())
}

/// The x of a polyline that rises or falls through `y`, at `y`.
fn x_of(q: &[Pt], y: f64) -> Option<f64> {
    q.windows(2).find(|w| (w[0][1] - y) * (w[1][1] - y) <= 0.0 && w[0][1] != w[1][1]).map(|w| w[0][0] + (y - w[0][1]) / (w[1][1] - w[0][1]) * (w[1][0] - w[0][0]))
}

/// A body built: well made, its count exact, and its wall, measured on the build, at least the
/// lesser of its wall and its floor and at most its wall (to twice the chord error).
fn check_body(what: &str, s: &Spec, wall: f64, floor: f64) {
    let c = s.count(DETAIL).unwrap();
    let m = mesh(s.build(DETAIL).unwrap());
    assert_eq!((c.points, c.parts), (m.points.len() as u64, m.faces.len() as u64), "{what}: the count before building");
    m.validate(0).unwrap_or_else(|f| panic!("{what}: {f:?}"));
    let folds = m.face_turned_in();
    assert!(folds.holds() && folds.diagnostic_clean(), "{what}: the fold check: {folds:?}");
    if m.faces.len() <= 4000 {
        assert_eq!(m.self_crossing(), None, "{what}: two faces cross");
    }
    let p: Vec<Pt> = m.points.iter().filter(|q| q[2] == 0.0 && q[0] >= 0.0).map(|q| [q[0], q[1]]).collect();
    let (outer, inner) = sides(&p);
    let least = inner.iter().map(|q| off(*q, &outer)).fold(f64::INFINITY, f64::min);
    let tol = 2.0 * m.chord_error + 1e-9 * (1.0 + p.iter().map(|q| len(*q)).fold(0.0, f64::max));
    assert!(least >= wall.min(floor) - tol && least <= wall + tol, "{what}: the wall's least thickness {least}, its wall {wall} and floor {floor} (tolerance {tol})");
}

fn lcg(s: &mut u64) -> f64 {
    *s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    (*s >> 11) as f64 / (1u64 << 53) as f64
}

/// The profiles each form takes, by number.
const TAKES: &[(&str, &[u32])] = &[
    ("tumbler", &[1, 3]),
    ("beaker", &[1, 2, 3, 4, 5, 6, 7]),
    ("mug", &[1, 2, 3, 4, 5, 9]),
    ("cup", &[3, 4, 6, 9]),
    ("bowl", &[1, 3, 4, 6, 11]),
    ("dish", &[1, 3, 4, 6, 11]),
    ("jug", &[1, 2, 4, 5, 6, 8, 10]),
    ("jar", &[4, 6, 8, 10]),
];

/// A draw of a new form's arguments (the bowl, the dish, the jug and the jar) for a profile:
/// each profile's own relations held where it has one, the class bands of its form kept to
/// most of the time, and the rest drawn.
fn draw_new(form: &str, pr: u32, r: &mut dyn FnMut() -> f64) -> Vec<(&'static str, f64)> {
    let d = 0.06 + 0.2 * r();
    let wall = d * (0.01 + 0.03 * r());
    let round = pr == 10 || pr == 11;
    let floor = if round { wall * (1.0 + r()) } else { wall * (0.5 + 2.0 * r()) };
    let mut g = vec![("profile", pr as f64), ("diameter", d), ("wall", wall), ("floor", floor), ("turn_ratio", 0.25 + 0.5 * r()), ("stand", if r() < 0.3 { 2.0 } else { 1.0 })];
    if form == "bowl" || form == "dish" {
        let rim = if pr == 6 { 0.75 + 0.24 * r() } else { 1.0 };
        // The base and the height over the rim's diameter: a bowl's height from a third to
        // 1.25, a dish's from a seventh to a third (their ranges).
        let base = if pr == 1 { 1.0 } else { 0.25 + 0.6 * r() };
        let q = if form == "bowl" { 1.0 / 3.0 + (1.25 - 1.0 / 3.0) * r() } else { 1.0 / 7.0 + (1.0 / 3.0 - 1.0 / 7.0) * r() };
        g.extend([("rim_ratio", rim), ("base_ratio", base), ("height_ratio", q)]);
        return g;
    }
    let neck = if form == "jug" { 0.3 + 0.5 * r() } else { 0.55 + 0.35 * r() };
    let base = match pr {
        1 | 2 => 1.0,
        5 => (neck + 0.2 * (r() - 0.5)).clamp(0.05, 1.0),
        _ => 0.35 + 0.6 * r(),
    };
    let (hr, nh, angle) = if form == "jug" { (0.7 + 1.8 * r(), 0.1 + 0.25 * r(), -20.0 + 60.0 * r()) } else { (0.7 + 0.8 * r(), 0.04 + 0.1 * r(), -15.0 + 50.0 * r()) };
    g.extend([("base_ratio", base), ("neck_ratio", neck), ("neck_height_ratio", nh), ("rim_angle", angle), ("height_ratio", hr)]);
    let handles = if form == "jug" { 1.0 } else { crate::maths::floor(3.0 * r()).min(2.0) };
    if form == "jar" {
        g.push(("handles", handles));
    }
    g.push(("part", crate::maths::floor(r() * (handles + 1.0)).min(handles)));
    g.push(("finger_room", 0.015 + 0.015 * r()));
    g.push(("handle_thickness", d * (0.03 + 0.04 * r())));
    g.push(("handle_shape", if r() < 0.5 { 1.0 } else { 2.0 }));
    g
}

/// Every form, every profile it takes, at a few hundred draws inside its ranges (each profile's
/// own relations held where it has one: a cylinder's rim and base 1, a cone's base 1, a flare's
/// rim 1, a waist's widest end 1; the rest drawn), and the goblet at as many: each built well
/// (closed, a positive volume, no face under the floor or crossing, its count exact, the wall as
/// thick as asked on the build), or refused by a rule of its own with its numbers (never
/// `not_well_made`); with handles, the part drawn too, each handle built as a closed solid of
/// its own.
#[test]
fn vessels_build_across_their_ranges() {
    let mut seed = 0x005e_ed0f_7a5a;
    let (mut built, mut refused) = (0usize, 0usize);
    for &(form, profiles) in TAKES {
        for &pr in profiles {
            let mut ok = 0;
            for _ in 0..24 {
                let mut r = || lcg(&mut seed);
                let given = if ["bowl", "dish", "jug", "jar"].contains(&form) {
                    draw_new(form, pr, &mut r)
                } else {
                    draw_old(form, pr, &mut r)
                };
                let what = format!("{form} {given:?}");
                let s = spec(form, &given);
                match s.build(DETAIL) {
                    Ok(b) => {
                        built += 1;
                        ok += 1;
                        let part = given.iter().find(|g| g.0 == "part").map_or(0.0, |g| g.1);
                        let wall = given.iter().find(|g| g.0 == "wall").unwrap().1;
                        if part == 0.0 {
                            let fl = given.iter().find(|g| g.0 == "floor").unwrap().1;
                            check_body(&what, &s, wall, fl);
                        } else {
                            let m = mesh(b);
                            let c = s.count(DETAIL).unwrap();
                            assert_eq!((c.points, c.parts), (m.points.len() as u64, m.faces.len() as u64), "{what}: the handle's count");
                            m.validate(0).unwrap_or_else(|f| panic!("{what}: the handle: {f:?}"));
                            let folds = m.face_turned_in();
                            assert!(folds.holds() && folds.diagnostic_clean(), "{what}: the handle: the fold check: {folds:?}");
                            assert_eq!(m.self_crossing(), None, "{what}: the handle crosses itself");
                        }
                    }
                    Err(e) => {
                        refused += 1;
                        sound_solid_refusal(&what, &s, DETAIL, &e);
                    }
                }
            }
            assert!(ok >= 8, "{form} profile {pr}: only {ok} of 24 draws built");
        }
    }
    let mut ok = 0;
    for _ in 0..60 {
        let mut r = || lcg(&mut seed);
        let d = 0.03 + 0.1 * r();
        let given = [("diameter", d), ("bowl_ratio", 0.8 + 1.5 * r()), ("rim_ratio", 0.4 + 0.55 * r()), ("turn_ratio", 0.25 + 0.4 * r()), ("stem_ratio", 0.15 + 0.4 * r()), ("stem_diameter_ratio", 0.05 + 0.25 * r()), ("foot_ratio", 0.6 + 0.8 * r()), ("wall", d * (0.01 + 0.04 * r()))];
        let what = format!("goblet {given:?}");
        let s = spec("goblet", &given);
        match s.build(DETAIL) {
            Ok(_) => {
                ok += 1;
                check_body(&what, &s, given[7].1, 2.0 * given[7].1);
            }
            Err(e) => sound_solid_refusal(&what, &s, DETAIL, &e),
        }
    }
    assert!(ok >= 30, "goblet: only {ok} of 60 draws built");
    assert!(built > 400, "{built} built, {refused} refused");
}

/// A draw of a drinking vessel's arguments (the tumbler, the beaker, the mug and the cup).
fn draw_old(form: &str, pr: u32, r: &mut dyn FnMut() -> f64) -> Vec<(&'static str, f64)> {
    let one = |x: f64| if x < 0.5 { 1.0 } else { 0.3 + 0.69 * x };
    let (rim, base) = match pr {
        1 => (1.0, 1.0),
        2 => (0.4 + 0.59 * r(), 1.0),
        3 => (1.0, 0.3 + 0.69 * r()),
        7 => {
            let x = r();
            (one(x), if x < 0.5 { 0.4 + 0.59 * r() } else { 1.0 })
        }
        // (A cup's rim over its base, and both near the girth: a low cup's arcs turn past level
        // otherwise, which is refused, not built.)
        _ if form == "cup" => (0.7 + 0.29 * r(), 0.5 + 0.2 * r()),
        _ => (0.4 + 0.59 * r(), 0.4 + 0.59 * r()),
    };
    let hr = if form == "cup" { 0.41 + r() * (0.9 * rim - 0.41) } else { 1.02 + 1.5 * r() };
    let d = 0.04 + 0.1 * r();
    let wall = d * (0.01 + 0.05 * r());
    let mut given = vec![("profile", pr as f64), ("diameter", d), ("height_ratio", hr), ("rim_ratio", rim), ("base_ratio", base), ("wall", wall), ("floor", wall * (0.5 + 2.0 * r()))];
    if form == "tumbler" {
        // (It takes no rim_ratio: both its profiles make the rim the greatest. Its draw is kept,
        // so the draws after it are as they were.)
        given.retain(|g| g.0 != "rim_ratio");
    }
    if form != "tumbler" {
        given.push(("turn_ratio", 0.2 + 0.6 * r()));
    }
    if form == "beaker" {
        given.push(("waist_ratio", 0.2 + 0.7 * rim.min(base) * r()));
        given.push(("pedestal_ratio", if r() < 0.3 { 0.3 * r() } else { 0.0 }));
    }
    if form == "mug" || form == "cup" {
        let h = if r() < 0.3 { 2.0 } else { 1.0 };
        given.push(("handles", h));
        given.push(("part", crate::maths::floor(r() * (h + 1.0)).min(h)));
        given.push(("finger_room", d * hr * (0.1 + 0.25 * r())));
        given.push(("handle_thickness", d * (0.04 + 0.08 * r())));
        given.push(("handle_shape", if r() < 0.5 { 1.0 } else { 2.0 }));
    }
    if pr == 9 {
        given.extend([("neck_ratio", 0.75 + 0.2 * r()), ("neck_height_ratio", 0.15 + 0.2 * r()), ("rim_angle", 30.0 * r())]);
        if form == "cup" {
            // (A necked cup: its mouth, under its girth, still wider than its height and its base.)
            given.retain(|g| !["base_ratio", "height_ratio", "turn_ratio", "neck_ratio"].contains(&g.0));
            given.extend([("base_ratio", 0.5 + 0.25 * r()), ("height_ratio", 0.5 + 0.25 * r()), ("turn_ratio", 0.5 + 0.3 * r()), ("neck_ratio", 0.8 + 0.15 * r())]);
        }
    }
    given
}

/// Each refusal of the vessels: the arguments that reach it, its rule, and the one change its
/// advice names that builds.
/// Arguments given to a form.
type Given = &'static [(&'static str, f64)];
const REFUSALS: &[(&str, Given, &str, (&str, f64))] = &[
    ("tumbler", &[("profile", 2.0)], "profile_not_of_this_form", ("profile", 3.0)),
    ("tumbler", &[("height_ratio", 1.0)], "lower_than_wide", ("height_ratio", 1.2)),
    ("beaker", &[("profile", 4.0)], "girth_not_widest", ("rim_ratio", 0.8)),
    ("beaker", &[("profile", 4.0), ("rim_ratio", 0.8), ("turn_ratio", 0.02)], "turns_past_level", ("turn_ratio", 0.5)),
    ("beaker", &[("profile", 5.0), ("rim_ratio", 0.9), ("base_ratio", 0.5)], "barrel_rim_and_base_unequal", ("base_ratio", 0.85)),
    ("beaker", &[("profile", 5.0), ("rim_ratio", 0.3), ("base_ratio", 0.3), ("pedestal_ratio", 0.5), ("height_ratio", 1.2)], "barrel_too_squat", ("height_ratio", 2.0)),
    ("beaker", &[("profile", 7.0), ("waist_ratio", 0.8)], "waisted_with_no_waist", ("waist_ratio", 0.6)),
    ("beaker", &[("profile", 4.0), ("rim_ratio", 0.8), ("diameter", 0.001), ("floor", 0.0001), ("wall", 0.01)], "wall_past_a_curve", ("wall", 0.0001)),
    ("beaker", &[("floor", 0.2)], "floor_over_the_rim", ("floor", 0.005)),
    ("tumbler", &[("wall", 0.05)], "wall_fills_the_vessel", ("wall", 0.003)),
    ("mug", &[("height_ratio", 1.0)], "lower_than_wide", ("height_ratio", 1.2)),
    ("cup", &[("profile", 4.0), ("rim_ratio", 0.6), ("turn_ratio", 0.6), ("height_ratio", 0.8)], "taller_than_its_rim", ("height_ratio", 0.55)),
    ("cup", &[("profile", 6.0), ("rim_ratio", 0.6), ("base_ratio", 0.7), ("height_ratio", 0.5)], "base_past_the_rim", ("base_ratio", 0.4)),
    ("mug", &[("part", 2.0)], "no_such_part", ("handles", 2.0)),
    ("mug", &[("finger_room", 0.09)], "handle_without_a_fingers_room", ("finger_room", 0.025)),
    ("mug", &[("profile", 4.0), ("turn_ratio", 0.35), ("finger_room", 0.0001), ("base_ratio", 0.7), ("rim_ratio", 0.8)], "handle_through_the_body", ("finger_room", 0.025)),
    ("mug", &[("profile", 9.0), ("base_ratio", 0.8), ("neck_ratio", 0.6), ("turn_ratio", 0.95)], "shoulder_turns_past_level", ("turn_ratio", 0.5)),
    // The bowl and the dish (MPRG 5.1, 5.3).
    ("bowl", &[("profile", 2.0)], "profile_not_of_this_form", ("profile", 3.0)),
    ("bowl", &[("profile", 3.0), ("base_ratio", 1.0)], "base_past_the_rim", ("base_ratio", 0.5)),
    ("bowl", &[("stand", 2.0), ("base_ratio", 0.05)], "foot_ring_past_the_axis", ("base_ratio", 0.4)),
    ("bowl", &[("profile", 4.0), ("height_ratio", 0.34), ("base_ratio", 0.1)], "turns_past_level", ("height_ratio", 0.6)),
    ("dish", &[("profile", 6.0)], "girth_not_widest", ("rim_ratio", 0.9)),
    // The jug and the jar (MPRG 3.1, 4.1).
    ("jug", &[("profile", 8.0), ("rim_angle", 60.0), ("neck_height_ratio", 0.6), ("height_ratio", 0.6)], "mouth_wider_than_tall", ("height_ratio", 2.0)),
    ("jug", &[("neck_ratio", 0.3), ("turn_ratio", 0.78)], "shoulder_turns_past_level", ("turn_ratio", 0.45)),
    ("jug", &[("profile", 5.0)], "barrel_rim_and_base_unequal", ("base_ratio", 0.5)),
    ("jug", &[("profile", 10.0), ("base_ratio", 1.0)], "girth_not_widest", ("base_ratio", 0.5)),
    ("jug", &[("profile", 8.0), ("rim_angle", -60.0), ("neck_height_ratio", 0.6)], "rim_closes_the_mouth", ("rim_angle", 20.0)),
    ("jug", &[("part", 1.0), ("handle_thickness", 0.03)], "handle_end_out_of_the_wall", ("handle_thickness", 0.008)),
    ("jar", &[("profile", 5.0)], "profile_not_of_this_form", ("profile", 4.0)),
    ("jar", &[("neck_ratio", 0.95), ("rim_angle", 60.0)], "is_a_bowl", ("rim_angle", 0.0)),
    ("jar", &[("profile", 8.0), ("base_ratio", 1.0)], "base_as_wide_as_the_girth", ("base_ratio", 0.6)),
    ("jar", &[("part", 1.0)], "no_such_part", ("handles", 2.0)),
    // The handle of its own.
    ("handle", &[("thickness", 0.3)], "handle_bends_too_tight", ("thickness", 0.01)),
    ("handle", &[("finger_room", 0.3)], "handle_cannot_sink", ("finger_room", 0.025)),
    ("handle", &[("sink_ratio", 0.1)], "handle_end_out_of_the_surface", ("sink_ratio", 1.0)),
    ("handle", &[("finger_room", 0.224)], "handle_ends_meet", ("finger_room", 0.025)),
    ("mug", &[("handle_thickness", 0.06), ("handle_shape", 2.0)], "handle_bends_too_tight", ("handle_thickness", 0.007)),
    ("mug", &[("handle_thickness", 0.016)], "handle_end_out_of_the_wall", ("handle_thickness", 0.007)),
    ("goblet", &[("stem_diameter_ratio", 0.5), ("foot_ratio", 0.4)], "stem_wider_than_cup_or_foot", ("foot_ratio", 1.0)),
    ("goblet", &[("stem_ratio", 0.05), ("foot_ratio", 3.0)], "foot_past_the_stem", ("stem_ratio", 0.35)),
    ("goblet", &[("rim_ratio", 1.0)], "girth_not_widest", ("rim_ratio", 0.71)),
    ("goblet", &[("turn_ratio", 0.05)], "turns_past_level", ("turn_ratio", 0.35)),
];

/// Each refusal is reached with its rule and the numbers given, its advice names the change, and
/// that change builds.
#[test]
fn every_vessel_refusal_is_reached_and_its_advice_builds() {
    let mut wrong = Vec::new();
    for &(form, given, rule, mended) in REFUSALS {
        match spec(form, given).build(32) {
            Err(Error::Constraint { rule: r, values, message, .. }) => {
                if r != rule {
                    wrong.push(format!("{form} {given:?}: {r} ({message}), not {rule}"));
                    continue;
                }
                for (k, v) in given {
                    assert!(values.iter().any(|(n, x)| n == k && x == v), "{form}: {rule} does not carry {k} = {v}: {values:?}");
                }
                assert!(message.contains(mended.0), "{form} {rule}: the advice does not name {}: {message}", mended.0);
                let mut v = given.to_vec();
                v.retain(|(k, _)| *k != mended.0);
                v.push(mended);
                if let Err(e) = spec(form, &v).build(32) {
                    wrong.push(format!("{form} {rule} mended by {mended:?}: still refused: {e}"));
                }
            }
            other => wrong.push(format!("{form} {given:?}: expected {rule}, got {:?}", other.map(|b| b.points()))),
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The guide's class rules at their boundaries: just inside builds, just outside is refused by
/// the rule that names what the numbers have become.
#[test]
fn the_classes_hold_at_their_boundaries() {
    let refused = |form: &str, given: &[(&str, f64)]| match spec(form, given).build(32) {
        Err(Error::Constraint { rule, .. }) => rule,
        other => panic!("{form} {given:?}: built {:?}", other.map(|b| b.points())),
    };
    let builds = |form: &str, given: &[(&str, f64)]| {
        spec(form, given).build(32).unwrap_or_else(|e| panic!("{form} {given:?}: {e}"));
    };
    for form in ["tumbler", "beaker", "mug"] {
        builds(form, &[("height_ratio", 1.001)]);
        assert_eq!(refused(form, &[("height_ratio", 1.0)]), "lower_than_wide", "{form}");
    }
    // Past a class's band is past the number's range: refused before it is built.
    let out = |form: &str, given: &[(&str, f64)]| assert!(matches!(Spec::new(form, Some(Kind::Solid), given), Err(Error::OutOfRange { .. })), "{form} {given:?}: not refused as out of its range");
    // A cup (flared, its rim the greatest): its height under its rim; a mug's height is over 1.
    builds("cup", &[("height_ratio", 0.999)]);
    assert_eq!(refused("cup", &[("height_ratio", 1.0)]), "taller_than_its_rim");
    out("cup", &[("height_ratio", 1.001)]);
    out("mug", &[("height_ratio", 0.999)]);
    builds("cup", &[("base_ratio", 0.999)]);
    assert_eq!(refused("cup", &[("base_ratio", 1.0)]), "base_past_the_rim");
    builds("mug", &[("profile", 3.0), ("base_ratio", 0.6), ("height_ratio", 1.001)]);
    // The bowl and the dish share the guide's boundary at a third of the rim's diameter; the
    // dish ends at a seventh, the deep bowl at 1.25 (the engine's reading of "about equal").
    // Each is its height_ratio's range, over the rim's diameter whatever the rim (a carinated
    // bowl's rim under its girth too): at a third, both build.
    let third = 1.0 / 3.0;
    for rim in [&[][..], &[("profile", 6.0), ("rim_ratio", 0.9), ("wall", 0.002)][..]] {
        for (form, k) in [("bowl", third), ("bowl", 1.25), ("dish", third), ("dish", 1.0 / 7.0)] {
            let mut g = rim.to_vec();
            g.push(("height_ratio", k));
            builds(form, &g);
            let p = built_profile(form, &g, 64);
            let top = p.iter().map(|q| q[1]).fold(0.0, f64::max);
            let r = p.iter().filter(|q| q[1] == top).map(|q| q[0]).fold(0.0, f64::max);
            assert!((top / (2.0 * r) - k).abs() < 1e-12, "{form} {g:?}: its height over its rim's diameter is {}", top / (2.0 * r));
        }
    }
    out("bowl", &[("height_ratio", third * 0.999)]);
    out("dish", &[("height_ratio", third * 1.001)]);
    out("dish", &[("height_ratio", 0.999 / 7.0)]);
    out("bowl", &[("height_ratio", 1.251)]);
    builds("bowl", &[("profile", 3.0), ("base_ratio", 0.999)]);
    assert_eq!(refused("bowl", &[("profile", 3.0), ("base_ratio", 1.0)]), "base_past_the_rim");
    // A straight-sided bowl's rim is its base: the one the rule leaves out.
    builds("bowl", &[("profile", 1.0), ("base_ratio", 1.0)]);
    // The proportion classes at their boundaries (never a refusal for a jug or a jar).
    let class = |form: &str, given: &[(&str, f64)]| {
        let s = spec(form, given);
        s.build(32).unwrap_or_else(|e| panic!("{form} {given:?}: {e}"));
        crate::proportion(&s).unwrap_or_else(|| panic!("{form} {given:?}: no class"))
    };
    // (A rounded jug's girth as built is its diameter, its arcs upright there: its class is its
    // numbers'. A shouldered one's round falls inside the diameter (0.188 of a jar's 0.2), so
    // its class is that of its narrower built breadth: review 1 of stage 5, finding 6. At a
    // boundary exactly, the built ratio is the layout's, to its rounding: 2 reads 1.9999…, and
    // the class's comparison carries `CLASS_ROUNDING` for it, so each boundary is held exactly,
    // in the class the guide names for it.)
    let jug = |k: f64| [("profile", 4.0), ("base_ratio", 0.9), ("height_ratio", k)];
    for (k, want) in [(2.0, "slender"), (1.999, "medium"), (1.0, "medium"), (0.999, "squat"), (0.6, "squat")] {
        assert_eq!(class("jug", &jug(k)), want, "jug at {k}");
    }
    assert_eq!(class("jug", &[("profile", 8.0), ("base_ratio", 0.9), ("height_ratio", 1.999)]), "slender", "a shouldered jug at 1.999, built narrower");
    for (k, want) in [(1.101, "narrow"), (1.1, "medium"), (1.099, "medium"), (1.0, "medium"), (0.901, "medium"), (0.9, "medium"), (0.899, "wide")] {
        assert_eq!(class("jar", &[("profile", 4.0), ("height_ratio", k)]), want, "jar at {k}");
    }
    for (k, want) in [(0.4, "shallow"), (2.0 / 3.0 * 0.999, "shallow"), (2.0 / 3.0, "medium"), (2.0 / 3.0 * 1.001, "medium"), (0.999, "medium"), (1.0, "deep"), (1.2, "deep")] {
        assert_eq!(class("bowl", &[("height_ratio", k)]), want, "bowl at {k}");
    }
    assert_eq!(crate::proportion(&spec("dish", &[])), None);
}

/// The defaults stand on the research's ratios, read from the build at the angle 0 (R8-D3): the
/// tumbler's height over its greatest diameter 1.21, the beaker's 1.27, the mug's 1.25 (the Met's
/// medians); the goblet's bowl 1.48 its greatest diameter tall, its rim 0.71 of it, the stem and
/// foot 35% of the height, the foot as wide as the bowl, the stem 0.14 of it (S2, S3).
#[test]
fn the_defaults_stand_on_the_research() {
    let close = |what: &str, got: f64, want: f64| assert!((got - want).abs() < 1e-12 * want.max(1.0), "{what}: {got} against {want}");
    let extent = |p: &[Pt]| p.iter().fold((0.0f64, 0.0f64), |(x, y), q| (x.max(q[0]), y.max(q[1])));
    for (form, want) in [("tumbler", 1.21), ("beaker", 1.27), ("mug", 1.25)] {
        let (x, y) = extent(&built_profile(form, &[], 256));
        close(form, y / (2.0 * x), want);
    }
    let p = built_profile("goblet", &[], 256);
    let (m, h) = extent(&p);
    let s = p.iter().filter(|q| q[1] > 0.0).map(|q| q[0]).fold(f64::INFINITY, f64::min);
    let y0 = p.iter().filter(|q| q[0] == s).map(|q| q[1]).fold(0.0, f64::max);
    let r = p.iter().filter(|q| q[1] == h).map(|q| q[0]).fold(0.0, f64::max);
    let foot = p.iter().filter(|q| q[1] == 0.0).map(|q| q[0]).fold(0.0, f64::max);
    close("the goblet's bowl", (h - y0) / (2.0 * m), 1.48);
    close("the goblet's rim", r / m, 0.71);
    close("the goblet's stem and foot", y0 / h, 0.35);
    close("the goblet's foot", foot / m, 1.0);
    close("the goblet's stem", s / m, 0.14);
    // The open forms: the height over the rim's diameter (the rim the highest and widest point),
    // a bowl's at least a third (its class: shallow), a dish's from a seventh to a third; each
    // rim wider than its base (the widest point on y = 0).
    for (form, want) in [("bowl", 0.5), ("dish", 0.24)] {
        let p = built_profile(form, &[], 256);
        let (r, h) = extent(&p);
        close(form, h / (2.0 * r), want);
        let base = p.iter().filter(|q| q[1] == 0.0).map(|q| q[0]).fold(0.0, f64::max);
        assert!(base < r, "{form}: its base {base} is not under its rim {r}");
    }
    assert_eq!(crate::proportion(&spec("bowl", &[])), Some("shallow"));
    // The closed forms: a jug 1.5 times as tall as its girth (the guide's medium), its mouth
    // narrower than its height; a jar as tall as wide (medium), its mouth and its base narrower
    // than its girth; each with a neck narrower than its girth and the mouth, read from the
    // outside of the build above the girth.
    for (form, hr, class) in [("jug", 1.5, "medium"), ("jar", 1.0, "medium")] {
        let p = built_profile(form, &[], 256);
        let (outer, _) = sides(&p);
        let (m, h) = extent(&outer);
        close(form, h / (2.0 * m), hr);
        let r = outer[outer.len() - 1][0];
        let ym = outer.iter().find(|q| q[0] == m).unwrap()[1];
        let neck = outer.iter().filter(|q| q[1] > ym).map(|q| q[0]).fold(f64::INFINITY, f64::min);
        assert!(neck < r && neck < m && 2.0 * r < h, "{form}: neck {neck}, mouth {r}, girth {m}, height {h}");
        assert_eq!(crate::proportion(&spec(form, &[])), Some(class), "{form}");
    }
    let p = built_profile("jar", &[], 256);
    let base = p.iter().filter(|q| q[1] == 0.0).map(|q| q[0]).fold(0.0, f64::max);
    assert!(base < extent(&p).0, "the jar's base is not under its girth");
}

/// The handle of its own: closed, its count exact, crossing nowhere; its two ends' flat faces
/// wholly under the surface (y < 0); its top the finger's room and its thickness over the
/// surface (the build within its error under it); its grip inside it.
#[test]
fn the_handle_of_its_own_stands_on_its_surface() {
    let cases: &[Given] = &[&[], &[("shape", 1.0)], &[("span", 0.2), ("finger_room", 0.03)], &[("finger_room", 0.04), ("span", 0.06), ("thickness", 0.006)], &[("sink_ratio", 3.0)]];
    for &given in cases {
        let what = format!("handle {given:?}");
        let s = spec("handle", given);
        let h = mesh(s.build(64).unwrap());
        let c = s.count(64).unwrap();
        assert_eq!((c.points, c.parts), (h.points.len() as u64, h.faces.len() as u64), "{what}: count");
        h.validate(0).unwrap_or_else(|f| panic!("{what}: {f:?}"));
        assert_eq!(h.self_crossing(), None, "{what}");
        for f in h.faces.iter().filter(|f| f.surface == 1) {
            for &v in &f.verts {
                assert!(h.points[v as usize][1] < 0.0, "{what}: an end stands out of the surface");
            }
        }
        let top = s.args.f("finger_room") + s.args.f("thickness");
        let high = h.points.iter().map(|q| q[1]).fold(f64::NEG_INFINITY, f64::max);
        assert!(high <= top + 1e-12 && high >= top - 2.0 * h.chord_error - 1e-12, "{what}: its top {high}, the room and thickness {top}");
        let grip = s.anchors().unwrap().into_iter().find(|a| a.name == "grip").unwrap();
        assert!(h.contains(grip.at), "{what}: the grip is not in the handle");
    }
}

/// A handle is a part of its own: a closed solid, its count exact, sharing no point (so no face)
/// with the body; each end's flat face lies in the wall, off the outside and off the inside, as
/// read from the body's build; and its anchors lie on the body and inside the handle.
#[test]
fn a_handle_is_a_part_of_its_own_with_its_ends_in_the_wall() {
    let cases: &[(&str, Given, f64)] = &[
        ("mug", &[], 1.0),
        ("mug", &[("handle_shape", 2.0)], 1.0),
        ("mug", &[("handles", 2.0)], 2.0),
        ("mug", &[("profile", 5.0), ("rim_ratio", 0.85), ("base_ratio", 0.85)], 1.0),
        ("cup", &[], 1.0),
        ("cup", &[("profile", 4.0), ("rim_ratio", 0.8), ("base_ratio", 0.6), ("height_ratio", 0.6)], 1.0),
        ("tyg", &[], 2.0),
        ("tankard", &[], 1.0),
        ("jug", &[], 1.0),
        ("jug", &[("profile", 8.0), ("handle_shape", 2.0)], 1.0),
        ("jug", &[("profile", 10.0)], 1.0),
        ("jar", &[("handles", 2.0)], 2.0),
        ("mug", &[("profile", 9.0), ("base_ratio", 0.8)], 1.0),
    ];
    for &(form, given, n) in cases {
        let body = mesh(spec(form, given).build(64).unwrap());
        let p: Vec<Pt> = body.points.iter().filter(|q| q[2] == 0.0 && q[0] >= 0.0).map(|q| [q[0], q[1]]).collect();
        let (outer, inner) = sides(&p);
        let anchors = spec(form, given).anchors().unwrap();
        for part in 1..=n as u32 {
            let what = format!("{form} {given:?} part {part}");
            let mut g = given.to_vec();
            g.push(("part", part as f64));
            let s = spec(form, &g);
            let h = mesh(s.build(64).unwrap());
            let c = s.count(64).unwrap();
            assert_eq!((c.points, c.parts), (h.points.len() as u64, h.faces.len() as u64), "{what}: count");
            h.validate(0).unwrap_or_else(|f| panic!("{what}: {f:?}"));
            assert_eq!(h.self_crossing(), None, "{what}");
            for q in &h.points {
                assert!(body.points.iter().all(|b| dist3(*b, *q) > 0.0), "{what}: shares a point with the body");
            }
            let ends: Vec<usize> = h.faces.iter().filter(|f| f.surface == 1).flat_map(|f| f.verts.iter().map(|&v| v as usize)).collect();
            assert_eq!(ends.len(), 2 * crate::segments(1.0, 64) as usize, "{what}: two flat ends");
            for &v in &ends {
                let q = h.points[v];
                let (rho, y) = ((q[0] * q[0] + q[2] * q[2]).sqrt(), q[1]);
                let xo = x_of(&outer, y).unwrap();
                assert!(rho < xo, "{what}: an end's point stands out of the wall ({rho} past {xo})");
                if let Some(xi) = x_of(&inner, y) {
                    assert!(rho > xi, "{what}: an end's point reaches into the vessel ({rho} under {xi})");
                }
            }
            let ha = s.anchors().unwrap();
            let grip = ha.iter().find(|a| a.name == "grip").unwrap();
            assert!(h.contains(grip.at), "{what}: the grip is not in the handle");
            for a in ha.iter().filter(|a| a.name.starts_with("handle_")) {
                assert!(h.contains(a.at), "{what}: {} is not in the handle", a.name);
                let on_body = anchors.iter().find(|b| b.name == a.name).unwrap_or_else(|| panic!("{what}: the body has no {}", a.name));
                assert_eq!(on_body.at, a.at, "{what}: {}", a.name);
                assert!(body.distance(a.at) <= 2.0 * body.chord_error + 1e-12, "{what}: {} is off the body", a.name);
            }
        }
    }
}

/// A refusal by a rule between a vessel's lengths names the rule and the numbers it read, and
/// [`Spec::nearest_passing`] gives, for each read number that is the form's own, the nearest
/// value of it that builds at the asked detail, moved alone: the set mended so builds. (Three vessels: a wall that
/// fills a tumbler, a floor over a bowl's rim, a mug's handle with no finger's room.)
#[test]
fn a_refusal_between_lengths_gives_the_nearest_value_that_passes() {
    for (form, given, rule, number) in [
        ("tumbler", vec![("wall", 0.05)], "wall_fills_the_vessel", "wall"),
        ("bowl", vec![("floor", 0.2)], "floor_over_the_rim", "floor"),
        ("mug", vec![("part", 1.0), ("finger_room", 0.2)], "handle_without_a_fingers_room", "finger_room"),
    ] {
        let s = spec(form, &given);
        let e = s.check().expect_err(form);
        let Error::Constraint { rule: r, values, .. } = &e else { panic!("{form}: {e}") };
        assert_eq!(*r, rule, "{form}: {e}");
        assert!(values.iter().any(|(n, _)| *n == number), "{form}: the rule read {values:?}");
        let near = s.nearest_passing(&e, 64);
        let (_, v) = *near.iter().find(|(n, _)| *n == number).unwrap_or_else(|| panic!("{form}: {near:?}"));
        let mut mended: Vec<(&str, f64)> = given.iter().filter(|g| g.0 != number).copied().collect();
        mended.push((number, v));
        assert!(spec(form, &mended).build(64).is_ok(), "{form}: {number} = {v} still refused");
        // (The nearest: a step of a millionth of the way back toward the given value is refused.)
        let given_v = given.iter().find(|g| g.0 == number).unwrap().1;
        let mut past: Vec<(&str, f64)> = given.iter().filter(|g| g.0 != number).copied().collect();
        past.push((number, v + 1e-6 * (given_v - v)));
        assert!(spec(form, &past).build(64).is_err(), "{form}: {number} = {v} is not the nearest that builds");
    }
}
