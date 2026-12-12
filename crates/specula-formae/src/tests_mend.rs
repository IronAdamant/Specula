//! The first review of stage 5 (`m6-formae5`, review 1), each finding's scenario held: a
//! suggestion that builds when used, a handle's ends in its wall as built, the fold check on a
//! sound mesh with a point on an edge and on an inside-out body among many faces, the proportion
//! class of what was built, the sign of a sliver's side decided rightly or not at all, and an
//! open form's base taken over its rim.

use crate::maths::*;
use crate::mesh::{Face, Sharp, Surface};
use crate::table::Kind;
use crate::{aliases, find, forms, params_of, proportion, Built, Error, Found, Mesh, Spec};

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

/// The numbers that choose rather than shape: which profile, which part, how many handles (it
/// says which parts there are). Never listed as not used, and not moved by the tests below.
const CHOICES: [&str; 3] = ["profile", "part", "handles"];

/// Every word of the table: the forms by name, then the aliases.
fn every_word() -> Vec<Found> {
    forms().iter().map(|f| Found { form: f, alias: None }).chain(aliases().iter().map(|a| find(a.name, Some(a.kind)).unwrap())).collect()
}

/// The values a number is moved to from its default: three across its range, or for a whole
/// number the other whole numbers of its range (at most four).
fn moves(p: &crate::table::Param) -> Vec<f64> {
    if p.integer {
        return (p.min as i64..=p.max as i64).map(|x| x as f64).filter(|x| *x != p.default).take(4).collect();
    }
    [p.min + 0.3 * (p.max - p.min), p.default * 0.9, p.default * 1.1].into_iter().filter(|v| *v >= p.min && *v <= p.max && *v != p.default).collect()
}

/// The choices a word's numbers turn on: each profile, each part and each count of handles of
/// its range (a choice the form does not take is refused, and skipped by the callers), or its
/// defaults alone.
fn choices(ps: &[crate::table::Param]) -> Vec<Vec<(&'static str, f64)>> {
    let mut out: Vec<Vec<(&'static str, f64)>> = vec![Vec::new()];
    for c in CHOICES {
        let Some(p) = ps.iter().find(|p| p.name == c) else { continue };
        out = out.into_iter().flat_map(|g| (p.min as i64..=p.max as i64).map(move |x| g.iter().copied().chain([(p.name, x as f64)]).collect::<Vec<_>>())).collect();
    }
    out
}

/// `g` with `name` at `v` (replaced where `g` gives it).
fn with(g: &[(&'static str, f64)], name: &'static str, v: f64) -> Vec<(&'static str, f64)> {
    g.iter().copied().filter(|x| x.0 != name).chain([(name, v)]).collect()
}

/// A set at the choice `g` that builds at detail 32, and its build: the choice at the word's
/// defaults; where they are refused there (a rounded mug's rim and base are both its greatest),
/// its rim and base ratios at 0.8, well inside a profile's rules; else the library's own
/// suggestion that builds (one number moved, else two together), which sits a hair inside the
/// rule (a mug's rim and base 2.7e-14 under its girth), where a number moves the shape by its
/// rounding only.
fn base_of(f: Found, g: &[(&'static str, f64)]) -> Option<(Vec<(&'static str, f64)>, Built)> {
    let s = Spec::of(f, g).ok()?;
    let e = match s.build(32) {
        Ok(b) => return Some((g.to_vec(), b)),
        Err(e) => e,
    };
    let takes = params_of(&f);
    let inside = ["rim_ratio", "base_ratio"].into_iter().filter(|n| takes.iter().any(|p| p.name == *n)).fold(g.to_vec(), |g, n| with(&g, n, 0.8));
    if let Ok(Ok(b)) = Spec::of(f, &inside).map(|s| s.build(32)) {
        return Some((inside, b));
    }
    let g2 = match (s.nearest_passing(&e, 32).first(), s.nearest_together(&e, 32, &|_| true)) {
        (Some(&(n, v)), _) => with(g, n, v),
        (None, Some([(n0, v0), (n1, v1)])) => with(&with(g, n0, v0), n1, v1),
        _ => return None,
    };
    let b = Spec::of(f, &g2).ok()?.build(32).ok()?;
    Some((g2, b))
}

/// Two builds are the same shape: bit-for-bit equal (every point, face, normal and chord error).
/// Earlier a rounded jar's girth handle drifted by 2.8e-17 m with `base_ratio` because `normal_at`
/// read the lower arc at the girth; `ends_of` now passes the exact upright normal `[1.0, 0.0]`,
/// so every unused number leaves the build bit-identical.
fn same(a: &Built, b: &Built) -> bool {
    a == b
}

/// Of `words`, each number that changes its shape at no profile, part and count of handles
/// (each moved alone from a set that builds there, at detail 32; a number that reads as dead
/// from that set alone is tried again with each other number moved, as a star polygon's step
/// changes nothing at 5 points).
fn dead_numbers(words: &[Found]) -> Vec<String> {
    let mut dead = Vec::new();
    for &f in words {
        let ps = params_of(&f);
        let bases: Vec<(Vec<(&'static str, f64)>, Built)> = choices(&ps).iter().filter_map(|g| base_of(f, g)).collect();
        let live = |p: &crate::table::Param, g: &[(&'static str, f64)], b0: &Built| moves(p).into_iter().any(|v| Spec::of(f, &with(g, p.name, v)).is_ok_and(|s| s.build(32).is_ok_and(|b| !same(&b, b0))));
        for p in ps.iter().filter(|p| !CHOICES.contains(&p.name)) {
            if bases.iter().any(|(g, b0)| live(p, g, b0)) {
                continue;
            }
            let paired = ps.iter().filter(|q| q.name != p.name).any(|q| {
                moves(q).into_iter().any(|vq| bases.iter().any(|(g, _)| {
                    let g2 = with(g, q.name, vq);
                    Spec::of(f, &g2).is_ok_and(|s| s.build(32).is_ok_and(|b0| live(p, &g2, &b0)))
                }))
            });
            if !paired {
                dead.push(format!("{}.{}", f.name(), p.name));
            }
        }
    }
    dead
}

/// Of `words`, at each profile, part and count of handles (from a set that builds there: the
/// defaults, or the library's suggestion where they are refused), each number moved alone that
/// is listed by [`Spec::not_used`] and changes the shape, or changes nothing and is not listed;
/// and how many moves were listed and how many read.
fn not_used_wrong(words: &[Found]) -> (Vec<String>, usize, usize) {
    let (mut wrong, mut listed_n, mut read_n) = (Vec::new(), 0, 0);
    for &f in words {
        let ps = params_of(&f);
        for (g, b0) in choices(&ps).iter().filter_map(|g| base_of(f, g)) {
            for p in ps.iter().filter(|p| !CHOICES.contains(&p.name)) {
                for v in moves(p) {
                    if g.iter().any(|x| x.0 == p.name && x.1 == v) {
                        continue;
                    }
                    let Ok(s) = Spec::of(f, &with(&g, p.name, v)) else { continue };
                    let Ok(b) = s.build(32) else { continue };
                    let listed = s.not_used(&[p.name]).iter().any(|n| n.name == p.name);
                    if listed {
                        listed_n += 1;
                    } else {
                        read_n += 1;
                    }
                    if listed != same(&b, &b0) {
                        wrong.push(format!("{} {g:?} {}={v}: {}", f.name(), p.name, if listed { "listed, and it changes the shape" } else { "changes nothing, and not listed" }));
                    }
                }
            }
        }
    }
    (wrong, listed_n, read_n)
}

/// The words finding 5 named, and three that read a number at one part and not another (including
/// the jar's rounded girth handle, which must be bit-identical across `base_ratio`).
const FIVE: [&str; 7] = ["tumbler", "plate", "tyg", "tankard", "mug", "lighthouse_jug", "jar"];

/// Review 1, finding 5: every number a word takes changes its shape at some profile, part and
/// count of handles, over every word and alias of the table (15 s in the debug profile).
/// Before the mend the tumbler's rim_ratio, the plate's rim_ratio and turn_ratio and the tyg's
/// and the tankard's turn, neck and rim angle changed nothing at any (the run before the mend,
/// kept with the lane's report).
#[test]
fn every_number_a_word_takes_changes_its_shape_somewhere() {
    let dead = dead_numbers(&every_word());
    assert!(dead.is_empty(), "numbers that change nothing: {dead:?}");
}

/// Review 1, finding 5: a number is said not used ([`Spec::not_used`]) exactly where, moved
/// alone, it changes nothing in the shape built ([`same`]): listed, the shape is the shape
/// without it; built differently, it is not listed. The words the finding named (and the mug,
/// the lighthouse jug and the jar), at each of their profiles, parts and counts of handles, at detail
/// 32. Over the whole table: [`the_table_says_not_used_exactly_where_a_number_changes_nothing`].
#[test]
fn a_number_is_said_not_used_exactly_where_it_changes_nothing() {
    let (wrong, listed, read) = not_used_wrong(&FIVE.map(found));
    assert!(listed > 0 && read > 0, "{listed} listed, {read} read");
    assert!(wrong.is_empty(), "{} wrong of {}: {:?}", wrong.len(), listed + read, &wrong[..wrong.len().min(40)]);
}

/// As [`a_number_is_said_not_used_exactly_where_it_changes_nothing`], over every word and alias
/// of the table (ignored: minutes at detail 32; run by hand with `--ignored`).
#[test]
#[ignore = "the whole table at detail 32 takes minutes: run with --ignored"]
fn the_table_says_not_used_exactly_where_a_number_changes_nothing() {
    let (wrong, listed, read) = not_used_wrong(&every_word());
    assert!(listed > 0 && read > 0, "{listed} listed, {read} read");
    assert!(wrong.is_empty(), "{} wrong of {}: {:?}", wrong.len(), listed + read, &wrong[..wrong.len().min(40)]);
}

fn names(n: &[crate::NotUsed]) -> Vec<&'static str> {
    n.iter().map(|n| n.name).collect()
}

/// Review 1, finding 5, by example: a cylindrical mug given a rim and a base ratio says neither
/// is used, by its profile, and builds the mug without them; a conical lighthouse jug's body
/// says its turn_ratio is not used (its wall has no turn), while its handle, whose foot stands
/// at the girth, reads it and moves; a rounded mug reads its rim ratio, and says nothing.
#[test]
fn a_number_given_and_not_used_is_said_with_its_reason() {
    let build = |w: &str, g: &[(&'static str, f64)]| {
        let s = Spec::of(found(w), g).unwrap_or_else(|e| panic!("{w} {g:?}: {e}"));
        let b = s.build(32).unwrap_or_else(|e| panic!("{w} {g:?}: {e}"));
        (b, s.not_used(&g.iter().map(|x| x.0).collect::<Vec<_>>()))
    };
    let (b0, n0) = build("mug", &[("profile", 1.0)]);
    let (b1, n1) = build("mug", &[("profile", 1.0), ("rim_ratio", 0.8), ("base_ratio", 0.7)]);
    assert!(n0.is_empty(), "{n0:?}");
    assert_eq!(names(&n1), ["rim_ratio", "base_ratio"], "{n1:?}");
    assert!(n1.iter().all(|n| n.why.starts_with("profile 1 (cylindrical)")), "{n1:?}");
    assert!(b1 == b0, "a cylindrical mug's rim and base ratios change nothing");
    let (j0, _) = build("lighthouse_jug", &[]);
    let (j1, n) = build("lighthouse_jug", &[("turn_ratio", 0.6)]);
    assert_eq!(names(&n), ["turn_ratio"], "{n:?}");
    assert!(n[0].why.contains("conical") && j1 == j0, "{n:?}");
    let (h0, _) = build("lighthouse_jug", &[("part", 1.0)]);
    let (h1, n) = build("lighthouse_jug", &[("part", 1.0), ("turn_ratio", 0.6)]);
    assert!(n.is_empty(), "the handle reads the turn: {n:?}");
    assert!(h1 != h0, "the handle's foot moves with the girth");
    let (r0, _) = build("mug", &[("profile", 4.0), ("rim_ratio", 0.9), ("base_ratio", 0.9)]);
    let (r1, n) = build("mug", &[("profile", 4.0), ("rim_ratio", 0.8), ("base_ratio", 0.9), ("turn_ratio", 0.6)]);
    assert!(n.is_empty(), "a rounded mug reads its rim, base and turn: {n:?}");
    assert!(r1 != r0);
}

/// Review 1, finding 5: a word does not take a number that can never change its shape. The
/// tumbler (both its profiles make the rim the greatest), the plate (flared: no rim ratio, no
/// turn) and the tyg and the tankard (flared, conical: no turn, no neck, no rim angle) refuse
/// one by name, as any number a word does not take is refused; their forms still take it.
#[test]
fn a_word_refuses_a_number_it_does_not_take_by_name() {
    let not = [("tumbler", "rim_ratio", "beaker"), ("plate", "rim_ratio", "dish"), ("plate", "turn_ratio", "dish")];
    let mugs = ["turn_ratio", "neck_ratio", "neck_height_ratio", "rim_angle"].into_iter().flat_map(|n| [("tyg", n, "mug"), ("tankard", n, "mug")]);
    for (word, n, kin) in not.into_iter().chain(mugs) {
        assert!(!params_of(&found(word)).iter().any(|p| p.name == n), "{word} takes {n}");
        match Spec::of(found(word), &[(n, 0.5)]) {
            Err(Error::UnknownParam { form, param, takes }) => {
                assert_eq!((form, param.as_str()), (word, n));
                assert!(!takes.is_empty() && !takes.contains(&n), "{takes:?}");
            }
            other => panic!("{word} given {n}: {other:?}"),
        }
        assert!(Spec::of(found(kin), &[(n, 0.5)]).is_ok(), "{kin} takes {n}");
    }
}

/// Varying `base_ratio` on a rounded (or globular) jar or jug whose handle attaches at the girth
/// produces bit-identical mesh bytes, matching `Spec::not_used` reporting `base_ratio` as unused.
#[test]
fn a_rounded_jars_girth_handle_is_bit_identical_across_base_ratios() {
    let bytes_of = |m: &Mesh| {
        let mut out = Vec::new();
        for p in &m.points {
            for x in p {
                out.extend_from_slice(&x.to_bits().to_le_bytes());
            }
        }
        for f in &m.faces {
            out.extend_from_slice(&f.surface.to_le_bytes());
            for v in &f.verts {
                out.extend_from_slice(&v.to_le_bytes());
            }
            if let Some(ns) = &f.normals {
                for n in ns {
                    for x in n {
                        out.extend_from_slice(&x.to_bits().to_le_bytes());
                    }
                }
            }
        }
        out.extend_from_slice(&m.chord_error.to_bits().to_le_bytes());
        out
    };
    let cases: &[(&str, &[(&'static str, f64)])] = &[
        ("jar", &[("profile", 4.0), ("handles", 1.0), ("part", 1.0)]),
        ("jar", &[("profile", 4.0), ("handles", 2.0), ("part", 2.0)]),
        ("jar", &[("profile", 10.0), ("handles", 1.0), ("part", 1.0)]),
        ("handled_jar", &[("part", 1.0)]),
        ("handled_jar", &[("part", 2.0)]),
        ("jug", &[("profile", 4.0), ("part", 1.0)]),
        ("jug", &[("profile", 10.0), ("part", 1.0)]),
    ];
    for &(word, base_args) in cases {
        let f = found(word);
        let s0 = Spec::of(f, base_args).unwrap_or_else(|e| panic!("{word}: {e}"));
        let Built::Mesh(m0) = s0.build(32).unwrap_or_else(|e| panic!("{word}: {e}")) else { panic!("{word}: not a mesh") };
        let b0 = bytes_of(&m0);
        let a0 = s0.anchors().unwrap();
        for ratio in [0.35, 0.5, 0.6, 0.72, 0.85] {
            let g = with(base_args, "base_ratio", ratio);
            let s = Spec::of(f, &g).unwrap_or_else(|e| panic!("{word} base_ratio={ratio}: {e}"));
            let unused = s.not_used(&["base_ratio"]);
            assert!(unused.iter().any(|u| u.name == "base_ratio"), "{word} base_ratio={ratio}: not listed in not_used: {unused:?}");
            let Built::Mesh(m) = s.build(32).unwrap_or_else(|e| panic!("{word} base_ratio={ratio}: {e}")) else { panic!("{word}: not a mesh") };
            assert_eq!(m, m0, "{word} base_ratio={ratio}: mesh differs");
            assert_eq!(bytes_of(&m), b0, "{word} base_ratio={ratio}: mesh bytes differ");
            assert_eq!(s.anchors().unwrap(), a0, "{word} base_ratio={ratio}: anchors differ");
        }
    }
}

