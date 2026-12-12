//! Particular checks of stage 4's forms, beside the table-driven tests that hold every form
//! (counts, builds, measures, anchors, fields, refusals at the extremes): each form's own rules
//! refused as data with their numbers, measures against an integration of the form's own
//! description (not of its pieces), the chain link's field at points known by hand, and the
//! counts a reader would check by eye.

use crate::field;
use crate::maths::*;
use crate::table::Kind;
use crate::{Built, Error, Spec};

fn refused(name: &str, kind: Kind, given: &[(&str, f64)], rule: &str) {
    match Spec::new(name, Some(kind), given).and_then(|s| s.build(32)) {
        Err(Error::Constraint { rule: r, values, .. }) => {
            assert_eq!(r, rule, "{name} {given:?}");
            for (k, v) in given {
                assert!(values.iter().any(|(n, x)| n == k && x == v), "{name}: {rule} does not carry {k} = {v}: {values:?}");
            }
        }
        other => panic!("{name} {given:?}: expected {rule}, got {:?}", other.map(|b| b.points())),
    }
}

/// Each form's own rule, at arguments that break it, is a refusal with its rule and the numbers
/// that broke it.
#[test]
fn every_new_rule_is_refused_with_its_numbers() {
    use Kind::{Plane, Solid};
    refused("cavetto", Plane, &[("width", 0.2), ("height", 0.1)], "wider_than_tall");
    refused("ovolo", Plane, &[("width", 0.2), ("height", 0.1)], "wider_than_tall");
    refused("cavetto", Plane, &[("width", 0.001), ("height", 0.1)], "too_tall_for_its_cove");
    refused("ovolo", Plane, &[("width", 0.001), ("height", 0.1)], "too_tall_for_its_round");
    refused("torus_moulding", Plane, &[("width", 0.01), ("height", 0.1)], "narrower_than_its_round");
    refused("scotia", Plane, &[("height", 0.05), ("fillet", 0.03)], "fillets_past_the_height");
    refused("scotia", Plane, &[("width", 0.02), ("height", 0.1), ("fillet", 0.005)], "deeper_than_its_width");
    refused("astragal", Plane, &[("width", 0.005), ("height", 0.03)], "narrower_than_its_bead");
    refused("cyma_recta", Plane, &[("width", 0.05), ("height", 0.1), ("fillet", 0.01)], "leans_past_upright");
    refused("cyma_recta", Plane, &[("width", 6.0), ("height", 0.1), ("fillet", 0.01)], "dips_under_level");
    refused("cyma_recta", Plane, &[("width", 0.1), ("height", 0.1), ("fillet", 0.1)], "fillet_past_the_profile");
    refused("cyma_reversa", Plane, &[("width", 0.3), ("height", 0.1), ("fillet", 0.01)], "dips_under_level");
    refused("cyma_reversa", Plane, &[("width", 0.01), ("height", 6.0), ("fillet", 0.001)], "leans_past_upright");
    refused("arch_portal", Plane, &[("width", 1.0), ("opening", 1.0)], "opening_wider_than_the_wall");
    refused("arch_portal", Plane, &[("height", 2.0), ("spring", 1.6), ("opening", 1.0)], "opening_taller_than_the_wall");
    refused("grate", Plane, &[("width", 1.0), ("columns", 8.0), ("bar", 0.12)], "bars_fill_the_grate");
    refused("truss", Plane, &[("height", 0.6), ("bar", 0.3)], "bars_fill_the_truss");
    refused("truss", Plane, &[("length", 4.0), ("bays", 100.0), ("bar", 0.05)], "bars_fill_a_bay");
    refused("banner", Plane, &[("length", 1.0), ("notch", 1.0)], "notch_past_the_hoist");
    refused("rounded_cylinder", Solid, &[("height", 0.2), ("fillet", 0.1)], "fillet_past_the_flats");
    refused("tumbler", Solid, &[("height_ratio", 1.2), ("floor", 0.5)], "floor_over_the_rim");
    refused("tumbler", Solid, &[("wall", 0.05)], "wall_fills_the_vessel");
    for (given, rule, _) in BELL_REFUSALS {
        refused("bell", Solid, given, rule);
    }
    refused("goblet", Solid, &[("stem_diameter_ratio", 0.5), ("foot_ratio", 0.4)], "stem_wider_than_cup_or_foot");
    refused("goblet", Solid, &[("turn_ratio", 0.05)], "turns_past_level");
    refused("bottle", Solid, &[("height_ratio", 3.0), ("neck_length_ratio", 0.6), ("shoulder_ratio", 10.0)], "neck_and_shoulder_over_the_height");
    refused("bottle", Solid, &[("wall", 0.02)], "wall_fills_the_neck");
    refused("vase", Solid, &[("wall", 0.05)], "wall_fills_the_vase");
    refused("vase", Solid, &[("height_ratio", 1.5), ("foot_ratio", 0.98), ("waist_ratio", 0.1)], "foot_too_steep");
    refused("mushroom", Solid, &[("stem", 0.06), ("cap", 0.06)], "stem_wider_than_the_cap");
    refused("mushroom", Solid, &[("cap", 0.06), ("cap_height", 0.07)], "cap_past_a_half_ball");
    refused("chamfered_box", Solid, &[("height", 0.2), ("chamfer", 0.1)], "chamfer_past_the_faces");
    refused("gem", Solid, &[("sides", 3.0), ("table_ratio", 0.5)], "table_past_the_girdle");
    refused("chain_link", Solid, &[("radius", 0.03), ("wire", 0.03)], "wire_thicker_than_the_bend");
}

fn simpson(f: impl Fn(f64) -> f64, a: f64, b: f64, n: usize) -> f64 {
    let h = (b - a) / n as f64;
    let mut s = f(a) + f(b);
    for i in 1..n {
        s += f(a + h * i as f64) * if i % 2 == 1 { 4.0 } else { 2.0 };
    }
    s * h / 3.0
}

/// The turned forms' volumes against `π ∫ r(y)² dy` of their outsides less their insides, each
/// radius written from the form's own description here (not from its pieces), by Simpson's rule
/// on each smooth stretch; and the flat ones' against their textbook sums.
#[test]
fn volumes_against_their_own_integrals() {
    let vol = |name: &str| Spec::new(name, Some(Kind::Solid), &[]).unwrap().closed().unwrap().size.unwrap();
    let close = |name: &str, got: f64, want: f64| assert!((got - want).abs() <= 1e-7 * want, "{name}: closed {got}, integrated {want}");
    let disc = |r: &dyn Fn(f64) -> f64, a: f64, b: f64| PI * simpson(|y| r(y) * r(y), a, b, 4000);
    // The rounded cylinder at its defaults: radius 0.5, height 0.2, fillet 0.05.
    let (rr, h, f) = (0.5, 0.2, 0.05);
    let round = |y: f64| rr - f + (f * f - (y - f) * (y - f)).max(0.0).sqrt();
    close("rounded_cylinder", vol("rounded_cylinder"), disc(&round, 0.0, f) + PI * rr * rr * (h - 2.0 * f) + disc(&round, 0.0, f));
    // The tumbler: diameter 0.075, height 1.21 of it, the base 0.8 of it, wall 0.003, floor 0.006.
    let (r, t, hh, w, fl) = (0.03, 0.0375, 1.21 * 0.075, 0.003, 0.006);
    let outer = |y: f64| r + (t - r) * y / hh;
    // The inside: the outside's line moved `w` across it, so `w L / h` in, level.
    let inner = |y: f64| outer(y) - w * ((t - r) * (t - r) + hh * hh).sqrt() / hh;
    close("tumbler", vol("tumbler"), disc(&outer, 0.0, hh) - disc(&inner, fl, hh));
    // The mushroom: stem 0.02 to 0.06, a cap of radius 0.06 and height 0.04.
    let (s, hs, c, hc) = (0.02, 0.06, 0.06, 0.04);
    let rho = (c * c + hc * hc) / (2.0 * hc);
    let cap = |y: f64| (rho * rho - (y - (hs + hc - rho)) * (y - (hs + hc - rho))).max(0.0).sqrt();
    close("mushroom", vol("mushroom"), PI * s * s * hs + disc(&cap, hs, hs + hc));
    // The bottle at its defaults (radius 0.038, height 8 radii, neck 0.36 of it, the neck 0.28
    // of the height with a lip ring an eighth of it tall and a seventh wider, the shoulder 1.6
    // times its step in, a wall of 0.003 and a floor as thick): its shoulder an S of two arcs
    // of one radius, written here from that description.
    let (r, t) = (0.038, 0.003);
    let (h, n) = (8.0 * r, 0.36 * r);
    let (ln, sh) = (0.28 * h, 1.6 * (r - n));
    let ys = h - ln - sh;
    let rho = ((r - n) * (r - n) + sh * sh) / (4.0 * (r - n));
    // The outside: the body, then the S (its first arc about (r − ρ, ys), its second about
    // (n + ρ, ys + sh)), the neck, the lip ring.
    // (The arcs meet halfway between their centres; moved `off` across, at `off / ρ` of half
    // the shoulder lower.)
    let s_out = |y: f64, off: f64| if y <= ys + 0.5 * sh * (1.0 - off / rho) { r - rho + ((rho - off) * (rho - off) - (y - ys) * (y - ys)).max(0.0).sqrt() } else { n + rho - ((rho + off) * (rho + off) - (y - ys - sh) * (y - ys - sh)).max(0.0).sqrt() };
    let (rl, hl) = (n * 8.0 / 7.0, ln / 8.0);
    let outside = PI * r * r * ys + disc(&|y| s_out(y, 0.0), ys, ys + sh) + PI * n * n * (h - hl - ys - sh) + PI * rl * rl * hl;
    // The inside: the outside moved t across, from the floor (t) up to the mouth.
    let inside = PI * (r - t) * (r - t) * (ys - t) + disc(&|y| s_out(y, t), ys, ys + sh) + PI * (n - t) * (n - t) * (h - ys - sh);
    close("bottle", vol("bottle"), outside - inside);
    // The chamfered box at its defaults (1 × 1 × 1, chamfer 0.1) by the region's own test, on a
    // grid: the cube less where |x| + |y| > 1 − c (a pair) or |x| + |y| + |z| > 1.5 − 2c, with
    // the half side 0.5. The cells' middles fall on the cutting planes (the chamfer is a whole
    // number of cells), so the count errs by half a cell's layer on them, to first order: two
    // grids, 100³ and 200³, and the error taken out (2 g₂₀₀ − g₁₀₀; it was 7e-6 when written).
    let (hb, cb) = (0.5, 0.1);
    let grid = |n: usize| {
        let mut inside = 0usize;
        for i in 0..n {
            for j in 0..n {
                for k in 0..n {
                    let p = [(i as f64 + 0.5) / n as f64 - 0.5, (j as f64 + 0.5) / n as f64 - 0.5, (k as f64 + 0.5) / n as f64 - 0.5].map(f64::abs);
                    let pairs = p[0] + p[1] <= 2.0 * hb - cb && p[1] + p[2] <= 2.0 * hb - cb && p[0] + p[2] <= 2.0 * hb - cb;
                    if pairs && p[0] + p[1] + p[2] <= 3.0 * hb - 2.0 * cb {
                        inside += 1;
                    }
                }
            }
        }
        inside as f64 / (n * n * n) as f64
    };
    let g = 2.0 * grid(200) - grid(100);
    assert!((vol("chamfered_box") - g).abs() <= 1e-4, "chamfered_box: closed {}, grid {g}", vol("chamfered_box"));
}

/// The Koch snowflake's and the Sierpinski carpet's measures at every depth are their builds',
/// exactly (lines only), and the textbook's limits: the snowflake's area tends to 8/5 of its
/// triangle's.
#[test]
fn fractals_at_every_depth() {
    for k in 0..=5 {
        let s = Spec::new("koch_snowflake", None, &[("depth", k as f64)]).unwrap();
        let b = s.build(8).unwrap();
        assert_eq!(b.points(), 3 * 4u64.pow(k));
        let (c, m) = (s.closed().unwrap(), b.measures());
        assert!((c.size.unwrap() - m.size.unwrap()).abs() <= 1e-12, "koch {k}");
        assert!((c.boundary.unwrap() - m.boundary.unwrap()).abs() <= 1e-12 * c.boundary.unwrap(), "koch {k}");
        assert!(c.size.unwrap() < 1.6 * 3f64.sqrt() / 4.0);
    }
    for k in 1..=3 {
        let s = Spec::new("sierpinski_carpet", None, &[("depth", k as f64)]).unwrap();
        let b = s.build(8).unwrap();
        let holes = (8u64.pow(k) - 1) / 7;
        assert_eq!((b.parts(), b.points()), (1 + holes, 4 + 4 * holes), "carpet {k}");
        let (c, m) = (s.closed().unwrap(), b.measures());
        assert!((c.size.unwrap() - m.size.unwrap()).abs() <= 1e-12 && (c.boundary.unwrap() - m.boundary.unwrap()).abs() <= 1e-12, "carpet {k}");
    }
}

/// Counts a reader checks by eye: the chamfered box's 24 points and 26 faces (6 faces, 12
/// chamfers, 8 corners), the gem's `3n + 1` points and `4n + 1` faces with a girdle band (`2n +
/// 1` and `3n + 1` with none), the crystal's, the
/// stairs' `4n + 4` points and `2n + 4` faces, the chain link's `2 (k + 1) m`.
#[test]
fn counts_by_eye() {
    let mesh = |name: &str, given: &[(&str, f64)], d: u32| match Spec::new(name, Some(Kind::Solid), given).unwrap().build(d).unwrap() {
        Built::Mesh(m) => m,
        _ => panic!(),
    };
    let m = mesh("chamfered_box", &[], 8);
    assert_eq!((m.points.len(), m.faces.len()), (24, 26));
    assert_eq!([0, 1, 2].map(|s| m.faces.iter().filter(|f| f.surface == s).count()), [6, 12, 8]);
    let m = mesh("gem", &[("sides", 8.0)], 8);
    assert_eq!((m.points.len(), m.faces.len()), (25, 33));
    let m = mesh("gem", &[("sides", 8.0), ("girdle", 0.0)], 8);
    assert_eq!((m.points.len(), m.faces.len()), (17, 25));
    let m = mesh("crystal", &[("sides", 6.0)], 8);
    assert_eq!((m.points.len(), m.faces.len()), (14, 18));
    let m = mesh("crystal", &[("sides", 6.0), ("foot", 0.0)], 8);
    assert_eq!((m.points.len(), m.faces.len()), (13, 13));
    let m = mesh("stairs", &[("steps", 5.0)], 8);
    assert_eq!((m.points.len(), m.faces.len()), (24, 14));
    let m = mesh("chain_link", &[], 64);
    assert_eq!(m.points.len(), 2 * (32 + 1) * 64);
}

/// The chain link's field where it is known by hand: `−t` on the wire's middle line, `0` on
/// its surface, the distance less `t` out from it, and at the link's middle the distance to the
/// straights less `t`.
#[test]
fn the_chain_links_field_by_hand() {
    let (r, l, t) = (0.03, 0.04, 0.008);
    let s = Spec::new("chain_link", None, &[]).unwrap();
    let f = field::of(&s, 32).unwrap();
    assert_eq!(f.how, "wire");
    let near = |p: [f64; 3], want: f64| {
        let got = f.at(p);
        assert!((got - want).abs() <= 1e-12, "at {p:?}: {got}, not {want}");
    };
    // On a straight's middle line (z = ±r), on the bends' far points (x = ±(l/2 + r)).
    near([0.0, t, r], -t);
    near([0.0, t, -r], -t);
    near([0.5 * l + r, t, 0.0], -t);
    near([0.0, 2.0 * t, r], 0.0);
    near([0.0, t, 0.0], r - t);
    near([0.5 * l + r + 0.1, t, 0.0], 0.1 - t);
    near([0.0, t + 0.2, r], 0.2 - t);
    // Inside the bend: from its centre the middle line is r away.
    near([0.5 * l, t, 0.0], r - t);
}

/// The leaf builds soundly across its ranges, narrow blades widest high up among them (review 3 of
/// stage 4, finding 1: a willow's or a lanceolate leaf was refused for its round, whatever its
/// stalk): a grid of `width_ratio` × `widest_ratio` × stalk at the default length builds at
/// details 8, 33 and 64 and passes `Outline::validate`.
#[test]
fn a_leaf_builds_across_its_ranges() {
    let leaf = |w: f64, d: f64, st: f64| Spec::new("leaf", Some(Kind::Plane), &[("width_ratio", w), ("widest_ratio", d), ("stalk", st)]).unwrap();
    let mut tried = 0;
    for i in 0..=8 {
        for j in 0..=9 {
            for st in [crate::table::LEN_MIN, 0.002, 0.02, 1.0, crate::table::LEN_MAX] {
                let (w, d) = (0.1 + 0.1 * f64::from(i), 0.15 + 0.05 * f64::from(j));
                for det in [8, 33, 64] {
                    tried += 1;
                    match leaf(w, d, st).build(det) {
                        Ok(Built::Outline(o)) => assert!(o.validate().is_ok(), "leaf {w} {d} {st} at {det}: not valid"),
                        other => panic!("leaf width_ratio {w} widest_ratio {d} stalk {st} at {det}: {:?}", other.err()),
                    }
                }
            }
        }
    }
    assert_eq!(tried, 9 * 10 * 5 * 3);
    // The review's own: a willow, at every stalk it tried.
    for st in [0.0001, 0.02, 0.1, 1.0, 10.0, 1000.0] {
        assert!(leaf(0.1, 0.38, st).build(33).is_ok(), "stalk {st}");
    }
}

/// The review's draws of the leaf (round 2's probe: its 16 corners and 150 drawn sets, each at
/// details 8, 33 and 64, 498 builds): 444 built at d6172439, before the round where the blade
/// meets the stalk, and the rest were refused `edge_under_floor` (a blade of 0.1 mm on a stalk of
/// metres). At least as many build now, every one valid, and nothing else is refused.
#[test]
fn the_leaf_builds_every_draw_it_built_before_its_round() {
    fn lcg(s: &mut u64) -> f64 {
        *s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (*s >> 11) as f64 / (1u64 << 53) as f64
    }
    let found = crate::find("leaf", Some(Kind::Plane)).unwrap();
    let params = crate::params_of(&found);
    let mut seed = "leaf".bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100000001b3));
    let nc = 1usize << params.len();
    let (mut built, mut tried) = (0, 0);
    for set in 0..nc + 150 {
        let given: Vec<(&str, f64)> = params
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let u = lcg(&mut seed);
                let mode = if set < nc { (set >> i) & 1 } else { (lcg(&mut seed) * 3.0) as usize };
                let v = match mode {
                    0 => p.min,
                    1 => p.max,
                    _ if p.min > 0.0 && p.max / p.min > 100.0 => exp(ln(p.min) + (ln(p.max) - ln(p.min)) * u).clamp(p.min, p.max),
                    _ => p.min + (p.max - p.min) * u,
                };
                (p.name, v)
            })
            .collect();
        let s = Spec::of(found, &given).unwrap();
        for d in [8, 33, 64] {
            tried += 1;
            match s.build(d) {
                Ok(Built::Outline(o)) => {
                    assert!(o.validate().is_ok(), "{given:?} at {d}: not valid");
                    built += 1;
                }
                Err(Error::Constraint { rule: "edge_under_floor", .. }) => {}
                other => panic!("{given:?} at {d}: {:?}", other.err()),
            }
        }
    }
    assert_eq!(tried, 498);
    assert!(built >= 444, "{built} of 498 built");
}

/// Each of the bell's refusals, the arguments that reach it, and the change its advice names
/// (the first it names) that builds.
type Advised = (&'static [(&'static str, f64)], &'static str, (&'static str, f64));
const BELL_REFUSALS: &[Advised] = &[
    (&[("sweep_ratio", 0.3), ("shoulder_diameter_ratio", 0.15)], "sweep_too_short", ("sweep_ratio", 0.55)),
    (&[("sweep_ratio", 0.9165), ("shoulder_diameter_ratio", 0.7057), ("crown_ratio", 1.2526), ("sound_bow_ratio", 0.126), ("waist_thickness_ratio", 0.0191)], "sound_bow_past_its_line", ("sound_bow_ratio", 1.0 / 13.0)),
    (&[("sweep_ratio", 1.2254), ("shoulder_diameter_ratio", 0.3539), ("crown_ratio", 1.4), ("sound_bow_ratio", 0.0272), ("waist_thickness_ratio", 0.0649)], "sound_bow_off_the_outer_sweep", ("sweep_ratio", 0.9)),
    (&[("crown_ratio", 0.5)], "crown_under_the_sweep", ("crown_ratio", 17.0 / 24.0)),
    (&[("sweep_ratio", 1.1741), ("shoulder_diameter_ratio", 0.173), ("crown_ratio", 2.3353), ("sound_bow_ratio", 0.0539), ("waist_thickness_ratio", 0.0147)], "wall_crosses_itself", ("sweep_ratio", 0.9)),
];

/// Each of the bell's refusals is reached, and the first change its advice names builds.
#[test]
fn a_bells_refusals_advise_what_mends_them() {
    for &(given, rule, mended) in BELL_REFUSALS {
        let e = Spec::new("bell", Some(Kind::Solid), given).and_then(|s| s.build(32)).err().unwrap();
        assert!(matches!(&e, Error::Constraint { rule: r, .. } if *r == rule), "{e}");
        assert!(e.to_string().contains(mended.0), "{rule}: the advice does not name {}: {e}", mended.0);
        let mut v = given.to_vec();
        v.retain(|(k, _)| *k != mended.0);
        v.push(mended);
        if let Err(e) = Spec::new("bell", Some(Kind::Solid), &v).and_then(|s| s.build(32)) {
            panic!("{rule} mended by {mended:?} still refused: {e}");
        }
    }
}

/// The profile of a turned solid as built: the points of its build at the angle 0 (the plane
/// z = 0, x ≥ 0), in the order of the profile, from the build itself.
pub(crate) fn built_profile(name: &str, given: &[(&str, f64)], detail: u32) -> Vec<Pt> {
    match Spec::new(name, Some(Kind::Solid), given).unwrap().build(detail).unwrap() {
        Built::Mesh(m) => m.points.iter().filter(|p| p[2] == 0.0 && p[0] >= 0.0).map(|p| [p[0], p[1]]).collect(),
        _ => panic!("{name} is a solid"),
    }
}

/// Where the line from `a` to `b` first crosses the polyline `p` (its parameter along a→b).
fn crossing(a: Pt, b: Pt, p: &[Pt]) -> Option<Pt> {
    let d = sub(b, a);
    for w in p.windows(2) {
        let e = sub(w[1], w[0]);
        let den = d[0] * e[1] - d[1] * e[0];
        if den == 0.0 {
            continue;
        }
        let f = sub(w[0], a);
        let (t, u) = ((f[0] * e[1] - f[1] * e[0]) / den, (f[0] * d[1] - f[1] * d[0]) / den);
        if (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u) {
            return Some(add(a, scale(d, t)));
        }
    }
    None
}

/// The bell at its defaults stands on Grimthorpe's numbers (R8-D2), read from its build: the
/// mouth D across, the crown 17/24 D high, the inside's diameter ½ D at the sweep's top 14/24 D
/// up, the waist D/39 thick there, and the sound bow D/13 thick along his line from the outer
/// sweep's lower focus to the mouth four parts in.
#[test]
fn the_bell_stands_on_grimthorpes_numbers() {
    let d = 2.0;
    let p = built_profile("bell", &[("diameter", d)], 512);
    let (xmax, ymax) = p.iter().fold((0.0f64, 0.0f64), |(x, y), q| (x.max(q[0]), y.max(q[1])));
    assert!((2.0 * xmax - d).abs() < 1e-12 && (ymax - 17.0 / 24.0 * d).abs() < 1e-12, "{xmax} {ymax}");
    // The lip: the one point at the mouth, the profile's widest; the inside runs to it, the outside
    // from it.
    let lip = p.iter().position(|q| q[1] == 0.0).unwrap();
    let (inside, outside) = (&p[..=lip], &p[lip..]);
    let s = 14.0 / 24.0 * d;
    let at_s = |side: &[Pt]| side.iter().filter(|q| (q[1] - s).abs() < 1e-12).map(|q| q[0]).fold(f64::INFINITY, f64::min);
    assert!((2.0 * at_s(inside) - 0.5 * d).abs() < 1e-12, "the inside's diameter at the shoulder: {}", 2.0 * at_s(inside));
    // The outside at the sweep's top is on the waist's upright: the waist's thickness there.
    let outside_at_s = {
        let up = outside.windows(2).find(|w| (w[0][1] - s) * (w[1][1] - s) <= 0.0 && w[0][1] != w[1][1]).unwrap();
        up[0][0] + (s - up[0][1]) / (up[1][1] - up[0][1]) * (up[1][0] - up[0][0])
    };
    assert!((outside_at_s - at_s(inside) - d / 39.0).abs() < 1e-9, "the waist: {}", outside_at_s - at_s(inside));
    // The sound bow, along Grimthorpe's line: from the outer sweep's lower focus (its centre ½
    // part under the inside sweep's top, its half axes 11/14 of 14 parts and 6 parts less the
    // waist) to the mouth four parts in from the lip.
    let u = d / 24.0;
    let (ay, bx) = (11.0 * u, 6.0 * u - d / 39.0);
    let focus = [0.5 * d, s - 0.5 * u - (ay * ay - bx * bx).sqrt()];
    let foot = [0.5 * d - 4.0 * u, 0.0];
    let (pin, qout) = (crossing(foot, focus, inside).unwrap(), crossing(focus, foot, outside).unwrap());
    let t = dist(pin, qout);
    assert!((t - d / 13.0).abs() < 1e-5 * d, "the sound bow: {t} against {}", d / 13.0);
}

/// Grates at the corners of their ranges (one and eight columns and rows; the widest and the
/// thinnest bar that leaves a hole; a width and a height of 1e-4 and 1e4 against each other)
/// are raised as a slab at details 8 and 9, or refused by a rule that is true of them: never
/// `not_well_made`. (A grate's border has a point level with each hole's corner, so its cap is
/// cut into rectangles a bar wide: see `bordered`.)
#[test]
fn a_grate_at_every_corner_of_its_ranges_is_raised_soundly() {
    let mut tried = 0;
    for (w, h) in [(1.0f64, 1.0f64), (0.1, 1e4), (1e4, 1e-1), (1.0, 1e4), (1e4, 1e4), (1e-3, 1e-3)] {
        for c in [1.0, 8.0] {
            for r in [1.0, 8.0] {
                // The widest bar that leaves a hole each way, a hair under; and the thinnest the
                // table takes.
                let widest = (w / (c + 1.0)).min(h / (r + 1.0)) * (1.0 - 1e-6);
                for bar in [widest, crate::table::LEN_MIN] {
                    let Ok(s) = Spec::new("grate", Some(Kind::Plane), &[("width", w), ("height", h), ("columns", c), ("rows", r), ("bar", bar)]) else { continue };
                    for d in [8, 9] {
                        tried += 1;
                        match crate::raise::slab(&s, 0.1 * w.min(h)).and_then(|x| x.build(d).map(|_| ())) {
                            Ok(()) => {}
                            Err(Error::Constraint { rule, .. }) => assert!(matches!(rule, "edge_under_floor" | "bars_fill_the_grate"), "{w} x {h}, {c} x {r}, bar {bar}, detail {d}: {rule}"),
                            Err(e) => panic!("{w} x {h}, {c} x {r}, bar {bar}: {e}"),
                        }
                    }
                }
            }
        }
    }
    assert!(tried >= 80, "{tried}");
}

/// A parameter name that stage 4's remake replaced is refused with the name that took its place,
/// or with what to give instead where none did (review 2 of stage 4, finding 3): every row of
/// `RENAMED` names a form, a name it no longer takes and, where there is one, a name it does.
#[test]
fn an_old_parameter_name_is_refused_with_the_new_one() {
    for r in crate::table::RENAMED {
        let f = crate::table::form(r.form).unwrap_or_else(|| panic!("{}: no such form", r.form));
        assert!(f.param(r.old).is_none(), "{} still takes {}", r.form, r.old);
        if let Some(n) = r.new {
            assert!(f.param(n).is_some(), "{} takes no {n}", r.form);
        }
        let e = Spec::new(r.form, Some(f.kind), &[(r.old, 1.0)]).err().unwrap_or_else(|| panic!("{} {} was taken", r.form, r.old));
        assert_eq!(e.code(), "unknown_param");
        assert_eq!(e.renamed(), Some(r));
        let words = e.to_string();
        assert!(words.contains(r.new.unwrap_or("is gone")) && words.contains(r.instead), "{words}");
    }
    // Through an alias (`bucket` is the cup, which kept its names) nothing is said; a name no
    // form took before says nothing more than the list.
    let e = Spec::new("bell", Some(Kind::Solid), &[("colour", 1.0)]).err().unwrap();
    assert!(e.renamed().is_none() && !e.to_string().contains("is now"), "{e}");
    let e = Spec::new("petal", Some(Kind::Plane), &[("width", 1.0)]).err().unwrap();
    assert!(e.to_string().contains("\"width\" is now \"width_ratio\""), "{e}");
}

/// The baluster at its defaults stands on Gibbs's bands (R8-D1, Plate LXII, his stoutest stone
/// baluster), and with `pattern` 2 and a breadth of a third on Ware's, read from its build: the
/// breadth a quarter (a third) of the height, the belly widest at 3.2 eighths (three eighths)
/// of the height, the neck half the belly's breadth (Gibbs: from 5 to 6 eighths), the plinth an
/// eighth (Ware: the base and the cap a quarter each, the neck's foot at three quarters).
#[test]
fn the_baluster_stands_on_gibbss_and_wares_numbers() {
    for (given, breadth, widest, neck, neck_at) in [
        (vec![], 0.25, 3.2 / 8.0, 0.5, (5.0 / 8.0, 6.0 / 8.0)),
        (vec![("pattern", 2.0), ("breadth_ratio", 1.0 / 3.0), ("neck_ratio", 0.45)], 1.0 / 3.0, 0.375, 0.45, (0.75, 0.75)),
    ] {
        let mut g: Vec<(&str, f64)> = given.clone();
        g.push(("height", 2.0));
        let p = built_profile("baluster", &g, 256);
        let h = p.iter().fold(0.0f64, |y, q| y.max(q[1]));
        let rb = p.iter().fold(0.0f64, |x, q| x.max(q[0]));
        assert!((h - 2.0).abs() < 1e-12 && (2.0 * rb / h - breadth).abs() < 1e-12, "{given:?}: {h} {rb}");
        // The belly's widest is a vertex of the build, upright there.
        assert!(p.iter().any(|q| q[0] == rb && (q[1] - widest * h).abs() < 1e-12), "{given:?}: no widest at {}", widest * h);
        // The narrowest above the belly and under the collar is the neck.
        let narrowest = p.iter().filter(|q| q[1] > widest * h && q[1] <= neck_at.1 * h + 1e-12 && q[0] > 0.0).fold(f64::INFINITY, |x, q| x.min(q[0]));
        assert!((narrowest - neck * rb).abs() < 1e-12, "{given:?}: the neck {narrowest}");
        assert!(p.iter().any(|q| (q[0] - neck * rb).abs() < 1e-12 && (q[1] - neck_at.0 * h).abs() < 1e-12), "{given:?}: the neck's foot");
    }
    // Gibbs's plinth: an eighth of the height, the full breadth.
    let p = built_profile("baluster", &[], 256);
    assert!(p.iter().any(|q| q[0] == 0.5 * 0.25 * 0.7 && (q[1] - 0.7 / 8.0).abs() < 1e-12));
}

/// A plane figure's outer ring as built.
fn built_ring(name: &str, given: &[(&str, f64)], detail: u32) -> Vec<Pt> {
    match Spec::new(name, Some(Kind::Plane), given).unwrap().build(detail).unwrap() {
        Built::Outline(o) => o.rings[0].clone(),
        _ => panic!("{name} is a plane figure"),
    }
}

/// The mouldings at their defaults stand on the research's constructions (R8-D1), read from
/// their builds: the cavetto's cove an arc of six fifths of its width about a centre level with
/// its foot (Gibbs); the cymas' S level (the recta) and upright (the reversa) at both ends, as
/// Ware defines them, from Gibbs's arcs of 60 degrees; the scotia's hollow 6/7 of its height in
/// from its lower ledge; the astragal projecting as much as it is high; the torus a half round
/// its height across.
#[test]
fn the_mouldings_stand_on_gibbss_constructions() {
    let (w, f) = (0.1, 0.01);
    let r = built_ring("cavetto", &[], 512);
    let cove: Vec<Pt> = r.iter().copied().filter(|p| p[0] > f + 1e-9 && p[1] > 1e-9 && p[1] < 0.1183 - 1e-9).collect();
    assert!(cove.len() > 50 && cove.iter().all(|p| (dist(*p, [f + 1.2 * w, 0.0]) - 1.2 * w).abs() < 1e-12), "the cove is not Gibbs's arc");
    let heading = |a: Pt, b: Pt| atan2(b[1] - a[1], b[0] - a[0]) * 180.0 / PI;
    let r = built_ring("cyma_recta", &[], 4096);
    let i = r.iter().position(|p| *p == [f, 0.0]).unwrap();
    let j = r.iter().position(|p| *p == [w, 0.061_961_524_227_066_32 - f]).unwrap();
    assert!(heading(r[i], r[i + 1]).abs() < 0.1 && heading(r[j - 1], r[j]).abs() < 0.1, "the recta's S is not level at its ends: {} {}", heading(r[i], r[i + 1]), heading(r[j - 1], r[j]));
    let (w, f) = (0.3, 0.04);
    let r = built_ring("cyma_reversa", &[], 4096);
    let i = r.iter().position(|p| *p == [f, f]).unwrap();
    let j = r.iter().position(|p| *p == [w, 0.530_333_209_967_908_3 - f]).unwrap();
    assert!((heading(r[i], r[i + 1]) - 90.0).abs() < 0.1 && (heading(r[j - 1], r[j]) - 90.0).abs() < 0.1, "the reversa's S is not upright at its ends");
    // The scotia: width 0.06, height 0.05, fillets 0.005: its hollow 0.04 tall.
    let r = built_ring("scotia", &[], 4096);
    let deepest = r.iter().filter(|p| p[0] > 0.0).fold(f64::INFINITY, |x, p| x.min(p[0]));
    assert!((deepest - (0.06 - 0.005 - 6.0 / 7.0 * 0.04)).abs() < 1e-8, "the scotia's hollow: {deepest}");
    let r = built_ring("astragal", &[], 512);
    let (xmax, ymax) = r.iter().fold((0.0f64, 0.0f64), |(x, y), p| (x.max(p[0]), y.max(p[1])));
    assert!((xmax - ymax).abs() < 1e-12, "the astragal projects {xmax}, {ymax} high");
    let r = built_ring("torus_moulding", &[("width", 0.08), ("height", 0.05)], 512);
    let xmax = r.iter().fold(0.0f64, |x, p| x.max(p[0]));
    assert!((xmax - 0.08).abs() < 1e-12, "the torus: {xmax}");
}
