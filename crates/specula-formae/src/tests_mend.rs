//! The first review of stage 5 (`m6-formae5`, review 1), each finding's scenario held: a
//! suggestion that builds when used, a handle's ends in its wall as built, the fold check on a
//! sound mesh with a point on an edge and on an inside-out body among many faces, the proportion
//! class of what was built, the sign of a sliver's side decided rightly or not at all, and an
//! open form's base taken over its rim.

use crate::maths::*;
use crate::mesh::{Face, Sharp, Surface};
use crate::table::Kind;
use crate::{find, params_of, proportion, Built, Error, Found, Mesh, Spec};

/// The words stage 5 added.
const NEW: &[&str] = &[
    "cavetto", "ovolo", "torus_moulding", "scotia", "astragal", "fillet", "cyma_recta", "cyma_reversa", "baluster", "bell", "tumbler", "beaker", "mug", "cup", "goblet", "bowl", "dish", "jug", "jar", "handle", "bowl_shell", "plate", "double_cup", "tyg",
    "tankard", "lighthouse_jug", "ginger_jar", "handled_jar", "flowerpot",
];

fn found(name: &str) -> Found {
    find(name, None).or_else(|_| find(name, Some(Kind::Solid))).or_else(|_| find(name, Some(Kind::Plane))).unwrap_or_else(|e| panic!("{name}: {e}"))
}

/// A refusal at `detail` by a rule between the numbers: every value it suggests is a word the
/// caller may give and builds, given in place of the one asked. Each failure is pushed to `bad`.
/// `must` asks that at least one suggestion is made.
fn suggestions_build(name: &str, given: &[(&'static str, f64)], detail: u32, must: bool, bad: &mut Vec<String>) -> usize {
    let f = found(name);
    let Ok(s) = Spec::of(f, given) else { return 0 };
    let Err(e) = s.build(detail) else { return 0 };
    if !matches!(e, Error::Constraint { .. }) {
        return 0;
    }
    let takes = params_of(&f);
    let near = s.nearest_passing(&e, detail);
    // (Where no one number moved alone mends it, the two the rule bounds together, used together.)
    let together = if near.is_empty() { s.nearest_together(&e, detail, &|_| true) } else { None };
    if let Some(pair) = together {
        for (k, _) in &pair {
            if !takes.iter().any(|p| p.name == *k) {
                bad.push(format!("{name} {given:?}: suggests {k} with another, which it does not take"));
            }
        }
        let mut g: Vec<(&str, f64)> = given.iter().filter(|x| pair.iter().all(|p| p.0 != x.0)).copied().collect();
        g.extend(pair);
        match Spec::of(f, &g).map(|s| s.build(detail)) {
            Ok(Ok(_)) => {}
            Ok(Err(e2)) => bad.push(format!("{name} {given:?} at {detail}: suggested {pair:?} together, refused again: {e2}")),
            Err(e2) => bad.push(format!("{name} {given:?}: suggested {pair:?} together, not taken: {e2}")),
        }
        return 1;
    }
    if must && near.is_empty() {
        bad.push(format!("{name} {given:?} at {detail}: refused and nothing suggested: {e}"));
    }
    for (k, v) in &near {
        if !takes.iter().any(|p| p.name == *k) {
            bad.push(format!("{name} {given:?}: suggests {k}, which it does not take"));
            continue;
        }
        let mut g: Vec<(&str, f64)> = given.iter().filter(|x| x.0 != *k).copied().collect();
        g.push((k, *v));
        match Spec::of(f, &g).map(|s| s.build(detail)) {
            Ok(Ok(_)) => {}
            Ok(Err(e2)) => bad.push(format!("{name} {given:?} at {detail}: suggested {k} = {v}, refused again: {e2}")),
            Err(e2) => bad.push(format!("{name} {given:?}: suggested {k} = {v}, not taken: {e2}")),
        }
    }
    near.len()
}

/// Review 1, finding 1 (K1): a suggestion found from the rules alone lies a hair from the rule's
/// edge, where a piece of the shape shrinks to nothing, and the build refuses it. Every
/// suggestion at the single-number corners of the stage's words (detail 32), at the review's
/// three sets in the middle of the ranges (detail 64), and for every profile a form takes but
/// refuses at its defaults, builds when it is used; none names a number an alias fixes.
#[test]
fn every_suggestion_builds_when_used() {
    let mut bad = Vec::new();
    let mut made = 0;
    for name in NEW {
        let ps = params_of(&found(name));
        let mut sets: Vec<Vec<(&'static str, f64)>> = Vec::new();
        for p in &ps {
            if p.name != "part" {
                sets.push(vec![(p.name, p.min)]);
                sets.push(vec![(p.name, p.max)]);
            }
        }
        for g in sets {
            made += suggestions_build(name, &g, 32, false, &mut bad);
        }
    }
    for (name, g) in [("plate", ("floor", 0.05)), ("ginger_jar", ("wall", 0.05)), ("plate", ("diameter", 0.01))] {
        made += suggestions_build(name, &[g], 64, true, &mut bad);
    }
    // (The profiles each form takes and refuses at its defaults, as the review found them.)
    for (name, profiles) in [("beaker", &[4.0, 5.0, 6.0][..]), ("mug", &[4.0, 5.0, 9.0]), ("cup", &[4.0, 6.0, 9.0]), ("bowl", &[6.0]), ("dish", &[6.0]), ("jug", &[5.0]), ("double_cup", &[4.0, 6.0, 9.0])] {
        for pr in profiles {
            made += suggestions_build(name, &[("profile", *pr)], 64, true, &mut bad);
        }
    }
    assert!(made > 0, "no suggestion was made at all");
    assert!(bad.is_empty(), "{} of {made} suggestions fail:\n{}", bad.len(), bad.join("\n"));
}

/// The winding number of `m` at `q` (its solid angle over 4π), for a test's own reading.
fn wind(m: &Mesh, q: P3) -> f64 {
    let mut w = 0.0;
    for (_, t) in m.triangles() {
        let [a, b, c] = t.map(|v| sub3(m.points[v as usize], q));
        let (la, lb, lc) = (len3(a), len3(b), len3(c));
        let num = dot3(a, cross3(b, c));
        let den = la * lb * lc + dot3(a, b) * lc + dot3(b, c) * la + dot3(c, a) * lb;
        w += 2.0 * atan2(num, den);
    }
    w / (4.0 * PI)
}

/// Review 1, finding 2: a handle's ends were checked against the true profile, and the built wall
/// lies inside it between its corners (by `r (1 − cos π/n)`, 3 mm at detail 8 against a sink of
/// 2 mm). At details 8, 16, 32 and 64, every handled vessel's handle either builds with every
/// point of its two end faces inside the body as built (its winding number), or is refused at
/// that detail by `handle_end_out_of_the_wall`.
#[test]
fn a_handles_ends_are_in_the_wall_as_built_at_every_detail() {
    let mut bad = Vec::new();
    for (name, g, parts) in [
        ("mug", vec![], 1),
        ("cup", vec![], 1),
        ("jug", vec![], 1),
        ("jar", vec![("handles", 1.0)], 1),
        ("jar", vec![("handles", 2.0)], 2),
        ("double_cup", vec![], 2),
        ("tyg", vec![], 2),
        ("handled_jar", vec![], 2),
        ("tankard", vec![], 1),
        ("pitcher", vec![], 1),
        ("lighthouse_jug", vec![], 1),
        ("mug", vec![("wall", 0.002)], 1),
        ("mug", vec![("handle_shape", 2.0)], 1),
    ] {
        // The points of a handle's end faces at `d` that are out of its body as built there.
        let out_at = |gg: &[(&'static str, f64)], d: u32| -> Result<usize, Error> {
            // (The body of the same numbers.)
            let bg: Vec<(&'static str, f64)> = gg.iter().map(|x| if x.0 == "part" { ("part", 0.0) } else { *x }).collect();
            let body = match Spec::of(found(name), &bg).unwrap().build(d) {
                Ok(Built::Mesh(m)) => m,
                other => panic!("{name} {bg:?} at {d}: the body {:?}", other.err()),
            };
            match Spec::of(found(name), gg).unwrap().build(d)? {
                Built::Mesh(h) => {
                    let ends = h.surfaces.iter().position(|s| s.name == "handle_ends").unwrap();
                    Ok(h.faces.iter().filter(|f| f.surface as usize == ends).flat_map(|f| f.verts.iter()).filter(|v| wind(&body, h.points[**v as usize]) < 0.5).count())
                }
                _ => panic!("a handle is a solid"),
            }
        };
        for d in [8, 16, 32, 64] {
            for part in 1..=parts {
                let gg = [g.clone(), vec![("part", part as f64)]].concat();
                match out_at(&gg, d) {
                    Ok(0) => {}
                    Ok(out) => bad.push(format!("{name} {gg:?} at detail {d}: {out} points of its end faces stand out of the wall as built")),
                    // (Refused: the least finer detail that holds is named, it builds with the
                    // ends in, and the detail under it is refused.)
                    Err(e @ Error::Constraint { rule: "handle_end_out_of_the_wall", .. }) => {
                        // (And each number suggested holds at this detail.)
                        let near = Spec::of(found(name), &gg).unwrap().nearest_passing(&e, d);
                        if near.is_empty() {
                            bad.push(format!("{name} {gg:?} at detail {d}: refused and no number suggested: {e}"));
                        }
                        for (k, v) in near {
                            let mut g2: Vec<(&'static str, f64)> = gg.iter().filter(|x| x.0 != k).copied().collect();
                            g2.push((k, v));
                            if !matches!(out_at(&g2, d), Ok(0)) {
                                bad.push(format!("{name} {gg:?} at detail {d}: suggested {k} = {v}, which does not hold"));
                            }
                        }
                        let Error::Constraint { values, .. } = e else { unreachable!() };
                        let Some(h) = values.iter().find(|v| v.0 == "finer_detail_that_holds").map(|v| v.1 as u32) else {
                            bad.push(format!("{name} {gg:?} at detail {d}: refused and no finer detail named: {values:?}"));
                            continue;
                        };
                        if !matches!(out_at(&gg, h), Ok(0)) {
                            bad.push(format!("{name} {gg:?} at detail {d}: the detail named, {h}, does not hold"));
                        }
                        if h - 1 > d && !matches!(out_at(&gg, h - 1), Err(Error::Constraint { rule: "handle_end_out_of_the_wall", .. })) {
                            bad.push(format!("{name} {gg:?} at detail {d}: {h} is named, and {} under it holds too", h - 1));
                        }
                    }
                    Err(e) => bad.push(format!("{name} {gg:?} at detail {d}: refused {e}")),
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

fn mesh(points: Vec<P3>, faces: Vec<Vec<u32>>) -> Mesh {
    Mesh { points, faces: faces.into_iter().map(|v| Face { verts: v, surface: 0, normals: None }).collect(), surfaces: vec![Surface { name: "s".into(), smooth: false, radius: None }], chord_error: 0.0 }
}

type Part = (Vec<P3>, Vec<Vec<u32>>);

fn boxm(lo: P3, hi: P3) -> Part {
    let p = |i: u32| [if i & 1 != 0 { hi[0] } else { lo[0] }, if i & 2 != 0 { hi[1] } else { lo[1] }, if i & 4 != 0 { hi[2] } else { lo[2] }];
    ((0..8).map(p).collect(), vec![vec![0, 4, 6, 2], vec![1, 3, 7, 5], vec![0, 1, 5, 4], vec![2, 6, 7, 3], vec![0, 2, 3, 1], vec![4, 5, 7, 6]])
}

fn turned(mut p: Part) -> Part {
    p.1.iter_mut().for_each(|f| f.reverse());
    p
}

fn join(parts: Vec<Part>) -> Mesh {
    let (mut pts, mut fs) = (Vec::new(), Vec::new());
    for (p, f) in parts {
        let o = pts.len() as u32;
        pts.extend(p);
        fs.extend(f.into_iter().map(|v| v.into_iter().map(|i| i + o).collect::<Vec<u32>>()));
    }
    mesh(pts, fs)
}

/// A ball of `seg` × `rings` faces about `c`, wound outward (`out`) or inside out.
fn ball(c: P3, r: f64, seg: u32, rings: u32, out: bool) -> Part {
    let mut pts = vec![[c[0], c[1] + r, c[2]]];
    for i in 1..rings {
        let (st, ct) = sin_cos(PI * i as f64 / rings as f64);
        for j in 0..seg {
            let (sp, cp) = sin_cos(TAU * j as f64 / seg as f64);
            pts.push([c[0] + r * st * cp, c[1] + r * ct, c[2] + r * st * sp]);
        }
    }
    pts.push([c[0], c[1] - r, c[2]]);
    let bot = pts.len() as u32 - 1;
    let id = |i: u32, j: u32| 1 + (i - 1) * seg + (j % seg);
    let mut f = Vec::new();
    for j in 0..seg {
        f.push(vec![0, id(1, j + 1), id(1, j)]);
    }
    for i in 1..rings - 1 {
        for j in 0..seg {
            f.push(vec![id(i, j), id(i, j + 1), id(i + 1, j + 1), id(i + 1, j)]);
        }
    }
    for j in 0..seg {
        f.push(vec![bot, id(rings - 1, j), id(rings - 1, j + 1)]);
    }
    let v = mesh(pts.clone(), f.clone()).measures().size.unwrap();
    if (v > 0.0) != out {
        f.iter_mut().for_each(|x| x.reverse());
    }
    (pts, f)
}

fn lcg(s: &mut u64) -> f64 {
    *s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    (*s >> 11) as f64 / (1u64 << 53) as f64
}

/// The mesh turned by three random angles.
fn rotate(m: &mut Mesh, s: &mut u64) {
    let (a, b, c) = (lcg(s) * TAU, lcg(s) * TAU, lcg(s) * TAU);
    let rz = |p: P3, t: f64| {
        let (sn, cs) = sin_cos(t);
        [p[0] * cs - p[1] * sn, p[0] * sn + p[1] * cs, p[2]]
    };
    let rx = |p: P3, t: f64| {
        let (sn, cs) = sin_cos(t);
        [p[0], p[1] * cs - p[2] * sn, p[1] * sn + p[2] * cs]
    };
    for p in &mut m.points {
        *p = rz(rx(rz(*p, a), b), c);
    }
}

/// Review 1, finding 3: a sound box whose top and one side share a point on their common edge
/// (two faces of five corners, one triangle of each fan without area) was called folded in 20 of
/// 400 random turns: the empty triangle's normal is all rounding, and rule 2 read its sign.
#[test]
fn a_sound_box_with_a_point_on_an_edge_is_not_folded() {
    let mut seed = 7u64;
    let n = 400;
    let mut bad = Vec::new();
    for k in 0..n {
        let (mut pts, mut f) = boxm([0.0; 3], [1.0, 0.7, 1.3]);
        let t = 0.1 + 0.8 * (k as f64 / n as f64);
        pts.push([t, 0.0, 1.3]);
        f[2] = vec![0, 1, 5, 8, 4];
        f[5] = vec![4, 8, 5, 7, 6];
        let mut m = mesh(pts, f);
        rotate(&mut m, &mut seed);
        assert!(m.validate(0).is_ok(), "turn {k}: the box is well made");
        let r = m.face_turned_in();
        if r.turned_in.is_some() {
            bad.push(format!("turn {k}: {r:?}"));
        }
    }
    assert!(bad.is_empty(), "{} of {n} turns called folded:\n{}", bad.len(), bad.join("\n"));
}

/// Review 1, finding 4 (and finding 8's last): a whole body turned inside out is found wherever
/// it sits among the faces (a ball of 10,100 faces with an inside-out tetrahedron listed between
/// the faces the sampled rule asks), and a body that is right is not called folded where it
/// sits in another (a cavity, a ball in a cavity, a ball inside a ball, two boxes touching).
#[test]
fn a_body_turned_inside_out_is_found_wherever_it_sits() {
    let (sp, sf) = ball([0.0; 3], 1.0, 100, 101, true);
    let nf = sf.len();
    let step = (nf + 4).div_ceil(2000);
    let at = (nf / 2 / step) * step + 1;
    let (tp, tf) = turned((vec![[3.0, 0.0, 0.0], [4.0, 0.0, 0.0], [3.0, 1.0, 0.0], [3.0, 0.0, 1.0]], vec![vec![0, 2, 1], vec![0, 1, 3], vec![0, 3, 2], vec![1, 2, 3]]));
    let o = sp.len() as u32;
    let mut faces = sf;
    for (k, v) in tf.into_iter().enumerate() {
        faces.insert(at + k, v.into_iter().map(|i| i + o).collect());
    }
    let mut pts = sp;
    pts.extend(tp);
    let m = mesh(pts, faces);
    let r = m.face_turned_in();
    assert!(r.turned_in == Some(at) && !r.holds(), "a ball and an inside-out tetrahedron (its first face {at}): {r:?}");
    // (And inside out where it sits: in a cavity, a ball wound inward.)
    let cavity_turned = join(vec![ball([0.0; 3], 1.0, 16, 12, true), ball([0.0; 3], 0.9, 16, 12, false), ball([0.0; 3], 0.5, 16, 12, false)]);
    assert!(cavity_turned.face_turned_in().turned_in.is_some(), "an inside-out ball in a cavity");
    for (what, m) in [
        ("a hollow ball", join(vec![ball([0.0; 3], 1.0, 16, 12, true), ball([0.0; 3], 0.9, 16, 12, false)])),
        ("a ball in a hollow ball's cavity", join(vec![ball([0.0; 3], 1.0, 16, 12, true), ball([0.0; 3], 0.9, 16, 12, false), ball([0.0; 3], 0.5, 16, 12, true)])),
        ("a hollow box, its wall 1e-6", join(vec![boxm([0.0; 3], [1.0; 3]), turned(boxm([1e-6; 3], [1.0 - 1e-6; 3]))])),
        ("two boxes face to face", join(vec![boxm([0.0; 3], [1.0; 3]), boxm([1.0, 0.0, 0.0], [2.0, 1.0, 1.0])])),
        ("a box standing on another", join(vec![boxm([0.0; 3], [1.0; 3]), boxm([0.5, 1.0, 0.5], [0.8, 1.5, 0.8])])),
        ("a ball inside a ball, both outward (overlapping, not folded)", join(vec![ball([0.0; 3], 1.0, 16, 12, true), ball([0.0; 3], 0.5, 16, 12, true)])),
    ] {
        let r = m.face_turned_in();
        assert!(r.turned_in.is_none() && r.holds(), "{what}: {r:?}");
        // (Bodies that overlap are said as such, and only they.)
        assert_eq!(r.overlapping.is_some(), what.contains("overlapping"), "{what}: {r:?}");
    }
    let r = join(vec![boxm([0.0; 3], [1.0; 3]), turned(boxm([2.0, 0.0, 0.0], [3.0, 1.0, 1.0]))]).face_turned_in();
    assert!(r.turned_in.is_some(), "a right box beside an inside-out one: {r:?}");
}

/// Review 1, finding 7: the side of a point against a sliver's plane is decided only past a true
/// bound on its rounding. Flat slivers with integer corners near 2^40 and points near their
/// plane, against the exact sign in 128-bit integers: a decided sign is never the wrong one.
#[test]
fn a_slivers_side_is_decided_rightly_or_not_at_all() {
    let mut seed = 99u64;
    let mut r = || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 20) as i64
    };
    let (mut wrong, mut decided) = (0, 0);
    let mut first = None;
    for _ in 0..200_000 {
        let big = 1i64 << 40;
        let a = [0i64, 0, 0];
        let c = [big + (r() % 1000), big / 2 + (r() % 1000), big / 3 + (r() % 1000)];
        let b = [c[0] / 2 + r() % 7, c[1] / 2 + r() % 7, c[2] / 2 + r() % 7];
        let (al, be) = (r() % 5 - 2, r() % 5 - 2);
        let x = [al * c[0] + be * b[0] + r() % 4096, al * c[1] + be * b[1], al * c[2] + be * b[2]];
        let f = |v: [i64; 3]| [v[0] as f64, v[1] as f64, v[2] as f64];
        let t = Sharp::of([f(a), f(b), f(c)]);
        let s = t.side(f(x));
        if s == 0 {
            continue;
        }
        decided += 1;
        // The exact sign of (x − nearest corner) · ((p[k+1] − p[k]) × (p[k+2] − p[k])), the
        // same normal the triangle takes, in integers.
        let ip = [a, b, c];
        let k = t.widest();
        let e1: [i128; 3] = [0, 1, 2].map(|j| (ip[(k + 1) % 3][j] - ip[k][j]) as i128);
        let e2: [i128; 3] = [0, 1, 2].map(|j| (ip[(k + 2) % 3][j] - ip[k][j]) as i128);
        let nn = [e1[1] * e2[2] - e1[2] * e2[1], e1[2] * e2[0] - e1[0] * e2[2], e1[0] * e2[1] - e1[1] * e2[0]];
        let ni = t.nearest_index(f(x));
        let oo: [i128; 3] = [0, 1, 2].map(|j| (x[j] - ip[ni][j]) as i128);
        let exact = (nn[0] * oo[0] + nn[1] * oo[1] + nn[2] * oo[2]).signum() as i32;
        if exact != s {
            wrong += 1;
            first.get_or_insert((a, b, c, x, s, exact));
        }
    }
    assert!(decided > 0, "no side decided");
    assert_eq!(wrong, 0, "{wrong} of {decided} decided sides are wrong; the first: {first:?}");
}

/// Review 1, finding 6: the proportion class is the class of what was built (its height over its
/// greatest breadth), not of the numbers given: a globular jug at a height_ratio of 2 is built
/// wider than its diameter, and was called slender.
#[test]
fn the_proportion_class_is_the_built_shapes() {
    let class = |form: &str, q: f64| match form {
        "jug" if q >= 2.0 => "slender",
        "jug" if q >= 1.0 => "medium",
        "jug" => "squat",
        _ if q > 1.1 => "narrow",
        _ if q < 0.9 => "wide",
        _ => "medium",
    };
    let mut bad = Vec::new();
    for (form, profiles, ratios) in [("jug", &[1.0, 2.0, 4.0, 5.0, 6.0, 8.0, 10.0][..], &[0.8, 1.5, 2.0, 2.5][..]), ("jar", &[4.0, 6.0, 8.0, 10.0], &[0.8, 1.0, 1.2])] {
        for pr in profiles {
            for k in ratios {
                let s = Spec::new(form, Some(Kind::Solid), &[("profile", *pr), ("height_ratio", *k)]).unwrap();
                let Ok(Built::Mesh(m)) = s.build(256) else { continue };
                let (lo, hi) = m.bounds().unwrap();
                let breadth = m.points.iter().map(|p| (p[0] * p[0] + p[2] * p[2]).sqrt()).fold(0.0, f64::max) * 2.0;
                let q = (hi[1] - lo[1]) / breadth;
                // (Not within the build's own error of a boundary.)
                if [0.9, 1.0, 1.1, 2.0].iter().any(|b| (q - b).abs() < 1e-3) {
                    continue;
                }
                let want = class(form, q);
                let got = proportion(&s);
                if got != Some(want) {
                    bad.push(format!("{form} profile {pr} height_ratio {k}: built {q:.4} high over wide, a {want} one; shown {got:?}"));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// Review 1, finding 8 (its seed 1): an open form's base is a share of its rim's diameter, not
/// of the greatest (a rounded or carinated bowl or dish whose rim is under its girth shows the two
/// apart). Each set builds: a dish's rounded wall with these numbers is refused
/// `turns_past_level` even at its greatest height, a third, so the dish is carinated.
#[test]
fn an_open_forms_base_is_a_share_of_its_rim() {
    for (form, profile, k) in [("bowl", 4.0, 1.0), ("bowl", 6.0, 0.5), ("dish", 6.0, 0.24)] {
        let s = Spec::new(form, Some(Kind::Solid), &[("profile", profile), ("height_ratio", k), ("rim_ratio", 0.8), ("base_ratio", 0.4)]).unwrap_or_else(|e| panic!("{form}: {e}"));
        let Built::Mesh(m) = s.build(64).unwrap_or_else(|e| panic!("{form}: {e}")) else { panic!("a solid") };
        let radius = |p: &P3| (p[0] * p[0] + p[2] * p[2]).sqrt();
        let base = m.points.iter().filter(|p| p[1] == 0.0).map(radius).fold(0.0, f64::max);
        let top = m.points.iter().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max);
        let rim = m.points.iter().filter(|p| p[1] == top).map(radius).fold(0.0, f64::max);
        let girth = m.points.iter().map(radius).fold(0.0, f64::max);
        assert!(rim < girth * (1.0 - 1e-6), "{form}: the rim {rim} under the girth {girth}");
        assert!((base - 0.4 * rim).abs() <= 1e-9 * rim, "{form}: the base {base}, 0.4 of the rim {rim} is {}", 0.4 * rim);
    }
}
