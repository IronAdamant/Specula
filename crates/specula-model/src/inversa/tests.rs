//! The measure's calibration (NERVUS.md, rule 3): on closed-form solids and plain sculpts it
//! finds nothing; with one triangle of a known mesh turned by the test it finds exactly that
//! one, and with k turned exactly those k.

use super::*;
use crate::sdf::{self, Combine, Kind, MeshOptions, Modifiers, Prim, SdfNode};

fn prim(p: Prim, at: V3) -> SdfNode {
    let mut n = SdfNode { kind: Kind::Prim(p), m: Modifiers::default() };
    n.m.at = at;
    n
}

fn group(op: Combine, kids: Vec<SdfNode>, smooth: f32) -> SdfNode {
    SdfNode { kind: Kind::Group { op, kids, smooth }, m: Modifiers::default() }
}

/// Plain sculpts, each with its name.
fn sculpts() -> Vec<(&'static str, SdfNode)> {
    vec![
        ("sphere", prim(Prim::Sphere { radius: 0.5 }, [0.0; 3])),
        ("box", prim(Prim::Box { half: [0.4, 0.3, 0.2], round: 0.0 }, [0.0; 3])),
        ("rounded box", prim(Prim::Box { half: [0.4, 0.3, 0.2], round: 0.05 }, [0.0; 3])),
        ("torus", prim(Prim::Torus { radius: 0.4, tube: 0.12 }, [0.0; 3])),
        ("capsule", prim(Prim::Capsule { radius: 0.15, half_height: 0.4 }, [0.0; 3])),
        ("two balls joined", group(Combine::Union, vec![prim(Prim::Sphere { radius: 0.3 }, [-0.2, 0.0, 0.0]), prim(Prim::Sphere { radius: 0.3 }, [0.2, 0.0, 0.0])], 0.1)),
    ]
}

fn meshed(tree: &SdfNode, res: u32) -> crate::shape::Shape {
    let opt = MeshOptions { resolution: res, bounds: None, seed: 1, max_triangles: 400_000, max_work: sdf::MAX_WORK, color: [1.0; 4] };
    sdf::mesh(tree, &opt).unwrap().0
}

/// The shape library's solids, each built through a recipe at detail 16: its finest level.
fn solids() -> Vec<(&'static str, crate::mesh::MeshData)> {
    let style = crate::Style::parse(r##"{ "style": "t", "palette": { "dark": "#202020" }, "materials": { "stone": { "color": "#8c96a3", "roughness": 0.8 } } }"##).unwrap();
    let lib = std::collections::BTreeMap::new();
    let mut out = Vec::new();
    for f in specula_formae::forms().iter().filter(|f| f.kind == specula_formae::Kind::Solid) {
        let text = format!(r#"{{ "name": "t", "parts": [ {{ "name": "p", "material": "stone", "shape": {{"op": "form", "form": "{}", "detail": 16}} }} ] }}"#, f.name);
        // (A form refused at its defaults is a refusal, not a mesh to judge.)
        if let Ok(m) = crate::build(&text, &crate::BuildParams { library: Some(&lib), ..crate::BuildParams::new(&style) }) {
            out.push((f.name, m.lods[0].clone()));
        }
    }
    out
}

/// Turns triangle `t` (its second and third corners swapped).
fn turn(indices: &mut [u32], t: usize) {
    indices.swap(3 * t + 1, 3 * t + 2);
}

/// Seven triangles spread through `count`.
fn spread(count: usize) -> Vec<u32> {
    (0..7).map(|i| ((i * 2 + 1) * count / 14) as u32).collect()
}

#[test]
fn closed_form_solids_and_plain_sculpts_have_no_turned_face() {
    let solids = solids();
    assert!(solids.len() >= 40, "only {} solids built", solids.len());
    for (name, m) in &solids {
        let t = by_winding(&m.positions, &m.indices, Nested::Hollow);
        assert!(t.holds(), "{name}: {t:?}");
        assert_eq!(t.judged, m.triangle_count(), "{name}");
    }
    for (name, tree) in sculpts() {
        for res in [16, 48, 96] {
            let s = meshed(&tree, res);
            let f = sdf::turned_faces(&tree, 1, &s.positions, s.tris.as_flattened());
            assert!(f.holds(), "{name} at {res}: {f:?}");
            assert_eq!(f.judged, s.tris.len(), "{name} at {res}");
            assert!(matches!(f.truth, Truth::Field { step } if step > 0.0));
            let w = by_winding(&s.positions, s.tris.as_flattened(), Nested::Hollow);
            assert!(w.holds(), "{name} at {res}: {w:?}");
        }
    }
}

#[test]
fn one_turned_triangle_is_found_at_its_index_and_k_at_theirs() {
    let tree = sculpts().remove(0).1;
    let s = meshed(&tree, 32);
    let n = s.tris.len();
    let solids = solids();
    let (_, torus) = solids.iter().find(|(name, _)| *name == "torus").expect("the torus");
    for t in [0, n / 3, n - 1] {
        let mut idx = s.tris.as_flattened().to_vec();
        turn(&mut idx, t);
        let f = sdf::turned_faces(&tree, 1, &s.positions, &idx);
        assert_eq!((f.count, f.listed(), f.unjudged), (1, vec![t as u32], 0), "field, triangle {t}");
        // Its place and size are its own.
        let p = s.tris[t].map(|v| s.positions[v as usize].map(f64::from));
        let c = [0, 1, 2].map(|k| (p[0][k] + p[1][k] + p[2][k]) / 3.0);
        assert_eq!(f.faces[0].centroid, c);
        assert!(f.faces[0].degrees > 170.0, "a triangle turned over is turned by nearly 180 degrees: {}", f.faces[0].degrees);
        let w = by_winding(&s.positions, &idx, Nested::Hollow);
        assert_eq!((w.count, w.listed(), w.unjudged), (1, vec![t as u32], 0), "winding, triangle {t}");
        assert!((w.area - f.area).abs() <= 1e-12 * f.area.max(1e-12));
        let mut j = torus.indices.clone();
        let t = t % torus.triangle_count();
        turn(&mut j, t);
        let w = by_winding(&torus.positions, &j, Nested::Hollow);
        assert_eq!((w.count, w.listed(), w.unjudged), (1, vec![t as u32], 0), "the torus, triangle {t}");
    }
    let mut idx = s.tris.as_flattened().to_vec();
    let some = spread(n);
    for &t in &some {
        turn(&mut idx, t as usize);
    }
    let f = sdf::turned_faces(&tree, 1, &s.positions, &idx);
    assert_eq!((f.count, f.listed()), (some.len(), some.clone()));
    let w = by_winding(&s.positions, &idx, Nested::Hollow);
    assert_eq!((w.count, w.listed()), (some.len(), some));
    let mut j = torus.indices.clone();
    let some = spread(torus.triangle_count());
    for &t in &some {
        turn(&mut j, t as usize);
    }
    let w = by_winding(&torus.positions, &j, Nested::Hollow);
    assert_eq!((w.count, w.listed()), (some.len(), some));
}

#[test]
fn a_mesh_turned_inside_out_is_turned_everywhere_and_the_list_is_bounded() {
    let tree = sculpts().remove(0).1;
    let s = meshed(&tree, 32);
    let mut idx = s.tris.as_flattened().to_vec();
    for t in 0..s.tris.len() {
        turn(&mut idx, t);
    }
    for got in [sdf::turned_faces(&tree, 1, &s.positions, &idx), by_winding(&s.positions, &idx, Nested::Hollow)] {
        assert_eq!(got.count, s.tris.len());
        assert_eq!(got.faces.len(), LISTED_MOST);
        assert!(got.faces.windows(2).all(|w| w[0].degrees >= w[1].degrees));
    }
}

#[test]
fn what_cannot_be_judged_is_counted_never_passed() {
    let positions: Vec<V3> = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0]];
    let f = against_field(&positions, &[0, 1, 2], |p| math_len(p) - 0.5);
    assert_eq!((f.judged, f.unjudged, f.first_unjudged, f.holds()), (0, 1, Some(0), false));
    // A field with no slope.
    let p2: Vec<V3> = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
    let f = against_field(&p2, &[0, 1, 2], |_| 1.0);
    assert_eq!((f.judged, f.unjudged, f.holds()), (0, 1, false));
    // A corner out of range, and nothing at all.
    let w = by_winding(&p2, &[0, 1, 7], Nested::Hollow);
    assert_eq!((w.judged, w.unjudged, w.holds()), (0, 1, false));
    assert!(!by_winding(&p2, &[], Nested::Hollow).holds());
}

/// Hollow meshes: an ellipsoid's shell (two closed pieces, the inner wound into the hollow),
/// a box less a ball inside it, and the shell with a ball in its hollow (three pieces: depth 0,
/// 1 and 2). Each is right by both measures, and one face turned in each piece is found at its
/// index by both.
#[test]
fn a_hollow_is_wound_into_the_hollow_and_a_turned_face_in_it_is_found() {
    let mut shell = prim(Prim::Ellipsoid { radii: [0.5, 0.45, 0.4] }, [0.0; 3]);
    shell.m.shell = 0.05;
    let void = group(Combine::Difference, vec![prim(Prim::Box { half: [0.4, 0.4, 0.4], round: 0.0 }, [0.0; 3]), prim(Prim::Sphere { radius: 0.2 }, [0.0; 3])], 0.0);
    let nested = group(Combine::Union, vec![shell.clone(), prim(Prim::Sphere { radius: 0.15 }, [0.0; 3])], 0.0);
    for (name, tree, pieces) in [("shell", &shell, 2), ("void", &void, 2), ("nested", &nested, 3)] {
        let s = meshed(tree, 32);
        let idx = s.tris.as_flattened();
        let w = by_winding(&s.positions, idx, Nested::Hollow);
        assert!(w.holds(), "{name}: {w:?}");
        assert_eq!(w.judged, s.tris.len(), "{name}");
        let f = sdf::turned_faces(tree, 1, &s.positions, idx);
        assert!(f.holds(), "{name}: {f:?}");
        // One face of each piece (the pieces by the distance of a face from the middle: the
        // outer sheet's faces are the farthest, the ball's the nearest).
        let r = |t: usize| math_len(s.tris[t].map(|v| s.positions[v as usize])[0]);
        let mut by_r: Vec<usize> = (0..s.tris.len()).collect();
        by_r.sort_by(|&a, &b| r(a).total_cmp(&r(b)).then(a.cmp(&b)));
        let some: Vec<usize> = match pieces {
            2 => vec![by_r[0], by_r[by_r.len() - 1]],
            _ => vec![by_r[0], by_r[by_r.len() / 2], by_r[by_r.len() - 1]],
        };
        let radii: Vec<f32> = some.iter().map(|&t| r(t)).collect();
        for &t in &some {
            let mut j = idx.to_vec();
            turn(&mut j, t);
            let w = by_winding(&s.positions, &j, Nested::Hollow);
            assert_eq!((w.count, w.listed(), w.unjudged), (1, vec![t as u32], 0), "{name}: winding, triangle {t} at {radii:?}");
            let f = sdf::turned_faces(tree, 1, &s.positions, &j);
            assert_eq!((f.count, f.listed(), f.unjudged), (1, vec![t as u32], 0), "{name}: field, triangle {t} at {radii:?}");
        }
    }
}

/// **At a crease the centroid's slope may be another surface's** (the module's documentation):
/// a box less a ball at 16 has three faces of the ball's cut, on its sharp rim, whose centroids
/// lie a few millimetres inside the box's face, where the field takes the box's slope (95
/// degrees from each face) though each faces as the cut does (14 degrees from the cut's). They
/// are judged at the cut and found right; turned over, each is found at its index.
#[test]
fn a_face_at_a_crease_is_judged_against_the_surface_it_lies_against() {
    let tree = group(Combine::Difference, vec![prim(Prim::Box { half: [0.4, 0.4, 0.4], round: 0.0 }, [0.0; 3]), prim(Prim::Sphere { radius: 0.3 }, [0.3, 0.3, 0.3])], 0.0);
    let s = meshed(&tree, 16);
    let idx = s.tris.as_flattened();
    let f = sdf::turned_faces(&tree, 1, &s.positions, idx);
    assert!(f.holds(), "{f:?}");
    // The faces the centroid's slope alone calls turned.
    // The same field, written out: the box's distance, and the ball's turned inside out.
    let at = |p: [f64; 3]| {
        let q = p.map(|x| x.abs() - 0.4);
        let o = q.map(|x| x.max(0.0));
        let boxd = len(o) + q[0].max(q[1]).max(q[2]).min(0.0);
        boxd.max(0.3 - len(sub(p, [0.3; 3])))
    };
    let Truth::Field { step } = f.truth else { unreachable!() };
    let by_centroid: Vec<usize> = (0..s.tris.len())
        .filter(|&t| {
            let (_, n, c) = face(&s.positions, s.tris[t]).unwrap();
            let g = [0, 1, 2].map(|k| {
                let (mut a, mut b) = (c, c);
                a[k] += step;
                b[k] -= step;
                at(a) - at(b)
            });
            dot(n, g) < 0.0
        })
        .collect();
    assert_eq!(by_centroid.len(), 3, "{by_centroid:?}");
    for t in by_centroid.into_iter().chain([0, s.tris.len() / 2]) {
        let mut j = idx.to_vec();
        turn(&mut j, t);
        let f = sdf::turned_faces(&tree, 1, &s.positions, &j);
        assert_eq!((f.count, f.listed(), f.unjudged), (1, vec![t as u32], 0), "triangle {t}");
        assert!(f.faces[0].degrees > 150.0, "{f:?}");
    }
}

/// A 2 cm ball 1 km from the origin (along x, as the review put it, and along all three
/// axes): the step of the slope would be 3.5 µm, under the 61 µm between `f32`s there, so that
/// a difference across it would be 0 or one spacing, whichever way the centroid rounds; it is
/// held at [`STEP_ULPS`] spacings: every face judged and right, and one turned over found at
/// its index.
#[test]
fn a_small_piece_far_from_the_origin_is_judged_rightly() {
    let tree = prim(Prim::Sphere { radius: 0.01 }, [0.0; 3]);
    let s = meshed(&tree, 16);
    let idx = s.tris.as_flattened();
    for at in [[1000.0f32; 3], [1000.0, 0.0, 0.0]] {
        let far: Vec<V3> = s.positions.iter().map(|p| [p[0] + at[0], p[1] + at[1], p[2] + at[2]]).collect();
        let field = |q: V3| -> f32 { (0..3).map(|k| (f64::from(q[k]) - f64::from(at[k])) * (f64::from(q[k]) - f64::from(at[k]))).sum::<f64>().sqrt() as f32 - 0.01 };
        let f = against_field(&far, idx, field);
        assert!(f.holds(), "at {at:?}: {f:?}");
        let Truth::Field { step } = f.truth else { unreachable!() };
        assert!(step >= 8.0 * 6.1e-5, "{step}");
        for t in [0, s.tris.len() / 3, s.tris.len() - 1] {
            let mut j = idx.to_vec();
            turn(&mut j, t);
            let f = against_field(&far, &j, field);
            assert_eq!((f.count, f.listed(), f.unjudged), (1, vec![t as u32], 0), "at {at:?}, triangle {t}");
        }
    }
}

/// **A step under the `f32` spacing at the face is refused** (review 1, finding 4): a face
/// 1 km out, its centroid at (1000, 0, 0) and its normal along (1, 0, -0.5), against the field
/// `(x - 1000) + 0.1 z` (right, 32 degrees). With [`step_for`]'s step (9.5e-4: its floor of
/// [`STEP_ULPS`] spacings) it is judged right; steps of 1e-5 and 1e-6, under that floor at the
/// centroid, were judged turned (the difference along `x` rounds to 0) and are refused.
#[test]
fn a_step_under_the_f32_spacing_at_the_face_is_refused() {
    let far: Vec<V3> = vec![[1000.5, 0.0, 1.0], [999.75, -1.0, -0.5], [999.75, 1.0, -0.5]];
    let tilted = |q: V3| (q[0] - 1000.0) + 0.1 * q[2];
    let s = step_for(&far, &[0, 1, 2]);
    assert!(s > 9e-4 && s < 1e-3, "{s}");
    let v = judge(&far, [0, 1, 2], s, tilted);
    let Verdict::Right(r) = v else { panic!("{v:?}") };
    assert_eq!(r.centroid, [1000.0, 0.0, 0.0]);
    assert!((r.degrees - 32.1).abs() < 0.5, "{r:?}");
    for step in [1e-5, 1e-6] {
        assert_eq!(judge(&far, [0, 1, 2], step, tilted), Verdict::NotJudged(Unjudged::NoStep), "step {step}");
    }
}

/// **A face whose centroid lies on the surface is judged at its centroid** (review 1,
/// finding 6): the surface is there, so there is no crossing to look for. The field
/// `z + 10 z²`, 0 at the wide face's centroid, bends away from its slope along the normal (the
/// crease check would see a crease), and has no crossing a walk's step from the centroid
/// (it is under 0 only for `-0.1 < z < 0`): looked for, the face would not be judged.
#[test]
fn a_face_whose_centroid_is_on_the_surface_is_judged_there() {
    let p = wide();
    let curved = |q: V3| q[2] + 10.0 * q[2] * q[2];
    assert_eq!(curved([0.0; 3]), 0.0);
    let v = judge(&p, [0, 1, 2], 1e-3, curved);
    let Verdict::Right(r) = v else { panic!("{v:?}") };
    assert_eq!(r.crossing, None);
    assert_reading_holds(&p, [0, 1, 2], 1e-3, &curved, &r, "on the surface");
}

fn math_len(p: V3) -> f32 {
    crate::math3::length(p)
}

/// **Separate parts, one inside another** (review 2, defect 1): a ball of radius 0.1 inside a
/// ball of radius 0.5, each meshed by itself and wound outward, joined into one mesh (an eye
/// in a head). With no field the winding cannot tell this from a cavity, so the caller says:
/// - [`Nested::Unknown`]: the inner ball's faces are all not judged, the outer's all judged
///   and right;
/// - [`Nested::Hollow`]: the inner ball is read as a cavity, whose faces should face into it,
///   so every one of its faces is called turned. That is what the reading means, not a fault:
///   a sculpt's mesh, the reading's use, cannot hold such a part.
#[test]
fn a_part_inside_another_is_not_judged_unless_the_caller_says_it_is_a_hollow() {
    let outer = meshed(&prim(Prim::Sphere { radius: 0.5 }, [0.0; 3]), 32);
    let inner = meshed(&prim(Prim::Sphere { radius: 0.1 }, [0.0; 3]), 32);
    let mut positions = outer.positions.clone();
    positions.extend_from_slice(&inner.positions);
    let base = outer.positions.len() as u32;
    let mut idx = outer.tris.as_flattened().to_vec();
    idx.extend(inner.tris.as_flattened().iter().map(|v| v + base));
    let (no, ni) = (outer.tris.len(), inner.tris.len());
    let u = by_winding(&positions, &idx, Nested::Unknown);
    assert_eq!((u.judged, u.count, u.unjudged, u.first_unjudged), (no, 0, ni, Some(no as u32)), "unknown: {u:?}");
    let h = by_winding(&positions, &idx, Nested::Hollow);
    assert_eq!((h.judged, h.count, h.unjudged), (no + ni, ni, 0), "hollow: {h:?}");
    assert!(h.faces.iter().all(|f| f.triangle as usize >= no), "only the inner ball's faces are called turned");
    // Each ball alone is right under both readings.
    for s in [&outer, &inner] {
        for nested in [Nested::Unknown, Nested::Hollow] {
            assert!(by_winding(&s.positions, s.tris.as_flattened(), nested).holds());
        }
    }
}

/// **One face's verdict** (NERVUS.md section 8, build item 5): on a ball, every face is judged
/// right by [`judge`] with the mesh's step, and the same face turned by hand (two corners
/// swapped) is judged turned, at the same centroid and area, its angle the right one's
/// supplement.
#[test]
fn judge_calls_a_face_turned_by_hand_turned_and_the_face_as_meshed_right() {
    let tree = sculpts().remove(0).1;
    let s = meshed(&tree, 32);
    let step = step_for(&s.positions, s.tris.as_flattened());
    let field = |q: V3| math_len(q) - 0.5;
    for t in [0, s.tris.len() / 3, s.tris.len() - 1] {
        let [a, b, c] = s.tris[t];
        let right = judge(&s.positions, [a, b, c], step, field);
        let Verdict::Right(r) = right else { panic!("triangle {t}: {right:?}") };
        assert!(!right.is_turned() && r.cos > 0.9 && r.degrees < 30.0 && r.crossing.is_none(), "{r:?}");
        let turned = judge(&s.positions, [a, c, b], step, field);
        let Verdict::Turned(u) = turned else { panic!("triangle {t} turned: {turned:?}") };
        assert!(turned.is_turned() && u.cos < -0.9 && u.degrees > 150.0, "{u:?}");
        for k in 0..3 {
            assert!((u.centroid[k] - r.centroid[k]).abs() <= 1e-12, "{u:?} {r:?}");
        }
        assert!((u.area - r.area).abs() <= 1e-12 * r.area);
        assert!((u.degrees + r.degrees - 180.0).abs() < 1e-6, "{} + {}", u.degrees, r.degrees);
        assert_eq!(turned.reading(), Some(&u));
    }
}

/// A triangle 4 m across in the plane `z = 0`, facing `+z`, its centroid at the origin.
fn wide() -> Vec<V3> {
    vec![[-2.0, -1.0, 0.0], [2.0, -1.0, 0.0], [0.0, 2.0, 0.0]]
}

/// The field's central differences a step either side of `q` along each axis (the far side
/// less the near), each place asked as an `f32`: computed here, not taken from [`judge`].
fn differences(field: &impl Fn(V3) -> f32, q: [f64; 3], step: f64) -> [f64; 3] {
    [0, 1, 2].map(|k| {
        let (mut a, mut b) = (q, q);
        a[k] += step;
        b[k] -= step;
        f64::from(field(a.map(|x| x as f32))) - f64::from(field(b.map(|x| x as f32)))
    })
}

/// **A reading is what it says** (review 1 of build item 5, finding 1), each value computed
/// here from the triangle's corners and the field: its centroid; its normal twice its area
/// long and along the corners' cross product; its slope the central differences at the
/// centroid, or at a crease where the reading says the surface crosses the normal, and the
/// field changes sign there.
fn assert_reading_holds(positions: &[V3], t: [u32; 3], step: f64, field: &impl Fn(V3) -> f32, r: &Reading, what: &str) {
    let p = t.map(|v| positions[v as usize].map(f64::from));
    let c = [0, 1, 2].map(|j| (p[0][j] + p[1][j] + p[2][j]) / 3.0);
    assert_eq!(r.centroid, c, "{what}: the centroid: {r:?}");
    let k = cross(sub(p[1], p[0]), sub(p[2], p[0]));
    let an = len(r.normal);
    assert_eq!(an, 2.0 * r.area, "{what}: the normal is twice the area long: {r:?}");
    assert!(len(cross(r.normal, k)) <= 1e-6 * an * len(k) && dot(r.normal, k) > 0.0, "{what}: the normal goes as the corners' cross product {k:?}: {r:?}");
    let at = match r.crossing {
        None => c,
        Some(t) => {
            let u = r.normal.map(|x| x / an);
            let f = |s: f64| field(along(c, u, s).map(|x| x as f32));
            let e = 1e-6;
            assert!((f(t - e) < 0.0) != (f(t + e) < 0.0), "{what}: the field changes sign at the crossing {t}: {} and {}: {r:?}", f(t - e), f(t + e));
            along(c, u, t)
        }
    };
    assert_eq!(r.slope, differences(field, at, step), "{what}: the slope as read at {at:?}: {r:?}");
}

/// **A face the rule does not judge returns that verdict with its reason**, one for each place
/// the rule stops: a corner past the positions, a triangle with no area, no step, a field with
/// no slope at the centroid, a field not finite where the crease check reads it, a crease with
/// no crossing of the surface within reach, and a crease whose crossing has no finite slope.
#[test]
fn judge_names_why_a_face_is_not_judged() {
    let line: Vec<V3> = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0]];
    let ball = |q: V3| math_len(q) - 0.5;
    let p = wide();
    let not = |v: Verdict| match v {
        Verdict::NotJudged(why) => why,
        other => panic!("judged: {other:?}"),
    };
    assert_eq!(not(judge(&p, [0, 1, 7], 1e-3, ball)), Unjudged::Corner);
    assert_eq!(not(judge(&line, [0, 1, 2], 1e-3, ball)), Unjudged::NoArea);
    assert_eq!(not(judge(&p, [0, 1, 2], 0.0, ball)), Unjudged::NoStep);
    assert_eq!(not(judge(&p, [0, 1, 2], f64::NAN, ball)), Unjudged::NoStep);
    // An infinite step is no step either (review 1, finding 3): with a bounded field it gave a
    // verdict from the field's values at infinity.
    let bounded = |q: V3| q[2].clamp(-1.0, 1.0) - 0.25;
    assert_eq!(not(judge(&p, [0, 1, 2], f64::INFINITY, bounded)), Unjudged::NoStep);
    assert_eq!(not(judge(&p, [0, 1, 2], 1e-3, |_| 1.0)), Unjudged::NoSlopeAtCentroid);
    // Off its slope along the normal (a bowl, rising either way), and never crossing 0.
    assert_eq!(not(judge(&p, [0, 1, 2], 1e-3, |q| 1.0 + 0.01 * q[0] + 100.0 * q[2] * q[2])), Unjudged::NoCrossing);
    // A bowl with a drop to minus infinity 2 m behind the face (past the crease check's 1 m,
    // within its 4 m reach): the crossing is there, and the slope across it is not finite.
    let cliff = |q: V3| if q[2] <= -2.0 { f32::NEG_INFINITY } else { 1.0 + 0.01 * q[0] + 100.0 * q[2] * q[2] };
    assert_eq!(not(judge(&p, [0, 1, 2], 1e-3, cliff)), Unjudged::NoSlopeAtCrossing);
    // The field not finite where the crease check reads it (review 1, finding 2): 1 m in front
    // of the face, where, finite, it shows a crease the face is right against (with NaN there
    // it was judged turned at its centroid, 180 degrees, with no crossing); at the centroid
    // itself (it was judged right from the slope's readings); or 1 m behind the face.
    let crease_nan = |q: V3| if q[2] > 0.5 { f32::NAN } else if q[2] > -0.6 { 0.25 - q[2] + 1.0 } else { -1.0 };
    assert_eq!(not(judge(&p, [0, 1, 2], 1e-3, crease_nan)), Unjudged::FieldNotFinite);
    let finite = |q: V3| if q[2] > 0.5 { 0.25 - q[2] + 1.0 } else { crease_nan(q) };
    let v = judge(&p, [0, 1, 2], 1e-3, finite);
    assert!(matches!(v, Verdict::Right(r) if r.crossing.is_some_and(|t| t < 0.0)), "{v:?}");
    let nan_at_centroid = |q: V3| if q == [0.0, 0.0, 0.0] { f32::NAN } else { q[2] - 0.25 };
    assert_eq!(not(judge(&p, [0, 1, 2], 1e-3, nan_at_centroid)), Unjudged::FieldNotFinite);
    let drop = |q: V3| if q[2] <= -0.5 { f32::NEG_INFINITY } else { 1.0 + 0.01 * q[0] };
    assert_eq!(not(judge(&p, [0, 1, 2], 1e-3, drop)), Unjudged::FieldNotFinite);
    // A slope that holds across it: judged, at the centroid.
    let Verdict::Right(r) = judge(&p, [0, 1, 2], 1e-3, |q| q[2] - 0.25) else { panic!() };
    assert_eq!(r.crossing, None);
    let Verdict::Turned(r) = judge(&p, [0, 1, 2], 1e-3, |q| 0.25 - q[2]) else { panic!() };
    assert_eq!(r.crossing, None);
    // A plane field whose slope at the centroid is not its slope at a corner (the `x` term
    // has none at `x = 0` and some at `x = ±2`): each reading is the centroid's.
    let bent = |q: V3| q[2] - 0.25 + 0.05 * q[0] * q[0];
    let Verdict::Right(r) = judge(&p, [0, 1, 2], 1e-3, bent) else { panic!() };
    assert_eq!(r.crossing, None);
    assert_reading_holds(&p, [0, 1, 2], 1e-3, &bent, &r, "the bent plane");
    let unbent = |q: V3| -bent(q);
    let Verdict::Turned(r) = judge(&p, [0, 1, 2], 1e-3, unbent) else { panic!() };
    assert_eq!(r.crossing, None);
    assert_reading_holds(&p, [0, 1, 2], 1e-3, &unbent, &r, "the bent plane, turned");
}

/// **[`against_field`] is [`judge`] over every face**: on a ball with seven faces turned by
/// hand (the last face among them) and a face of no area added, and on a box less a ball (three
/// faces at a crease, judged at their crossing), its count, its area, the faces judged and not
/// judged and the first not judged are those of [`judge`]'s verdicts, and each listed face is
/// its reading.
#[test]
fn against_field_counts_what_judge_calls_turned() {
    let ball = sculpts().remove(0).1;
    let crease = group(Combine::Difference, vec![prim(Prim::Box { half: [0.4, 0.4, 0.4], round: 0.0 }, [0.0; 3]), prim(Prim::Sphere { radius: 0.3 }, [0.3, 0.3, 0.3])], 0.0);
    for (name, tree, res) in [("ball", &ball, 32), ("crease", &crease, 16)] {
        let s = meshed(tree, res);
        let n = s.tris.len();
        let mut idx = s.tris.as_flattened().to_vec();
        let mut some = spread(n);
        some.push(n as u32 - 1);
        for &t in &some {
            turn(&mut idx, t as usize);
        }
        // A face with no area, at the end.
        idx.extend_from_slice(&[idx[0], idx[0], idx[1]]);
        let field = |q: V3| -> f32 {
            if name == "ball" {
                return math_len(q) - 0.5;
            }
            // The box less the ball, written out (as `a_face_at_a_crease_is_judged_against_the_surface_it_lies_against`).
            let o = q.map(|x| (x.abs() - 0.4).max(0.0));
            let boxd = math_len(o) + q.map(|x| x.abs() - 0.4).into_iter().fold(f32::NEG_INFINITY, f32::max).min(0.0);
            boxd.max(0.3 - math_len([q[0] - 0.3, q[1] - 0.3, q[2] - 0.3]))
        };
        let whole = against_field(&s.positions, &idx, field);
        let step = step_for(&s.positions, &idx);
        assert_eq!(whole.truth, Truth::Field { step });
        let verdicts: Vec<Verdict> = idx.as_chunks::<3>().0.iter().map(|t| judge(&s.positions, *t, step, field)).collect();
        let turned: Vec<(u32, Reading)> = verdicts.iter().enumerate().filter_map(|(i, v)| if let Verdict::Turned(r) = v { Some((i as u32, *r)) } else { None }).collect();
        let unjudged: Vec<u32> = verdicts.iter().enumerate().filter(|(_, v)| v.reading().is_none()).map(|(i, _)| i as u32).collect();
        assert_eq!(whole.count, turned.len(), "{name}");
        assert_eq!(whole.count, some.len(), "{name}: {whole:?}");
        assert_eq!((whole.unjudged, whole.first_unjudged), (unjudged.len(), unjudged.first().copied()), "{name}");
        assert_eq!(unjudged, vec![n as u32], "{name}");
        assert_eq!(whole.judged + whole.unjudged, n + 1, "{name}");
        assert_eq!(whole.area, turned.iter().map(|(_, r)| r.area).sum::<f64>(), "{name}");
        if name == "crease" {
            assert!(verdicts.iter().any(|v| v.reading().is_some_and(|r| r.crossing.is_some())), "no face judged at a crossing");
        }
        // Every reading, at a crossing or at the centroid, is what it says.
        let tris = idx.as_chunks::<3>().0;
        for (i, v) in verdicts.iter().enumerate() {
            if let Some(r) = v.reading() {
                assert_reading_holds(&s.positions, tris[i], step, &field, r, &format!("{name}, triangle {i}"));
            }
        }
        for f in &whole.faces {
            let (_, r) = turned.iter().find(|(i, _)| *i == f.triangle).expect("listed and turned");
            assert_eq!((f.centroid, f.area, f.degrees), (r.centroid, r.area, r.degrees), "{name}: {f:?}");
        }
    }
}

// ---- Turned faces by class (NERVUS.md 8a part 3) ----

/// The plane `z = 0`, its front `+z`.
fn floor(q: V3) -> f32 {
    q[2]
}

/// The cell the quads below are classed at (metres), and their scale: a quad's corners are
/// these times [`QS`].
const QH: f64 = 0.02;
const QS: f32 = 0.01;

fn quad(corners: &[[f32; 2]]) -> Vec<V3> {
    corners.iter().map(|p| [p[0] * QS, p[1] * QS, 0.0]).collect()
}

/// The folded quad `a → b → d → c` on the plane, split along `(b, c)`: `a` (0, 0.5) lies on
/// the far side of that diagonal from where it would face out, so `(a, b, c)` is wound against
/// the plane's front; its longest edge is `(b, c)` (2 against 1.118), its least altitude 0.5,
/// `h/4` at [`QH`]. Faces `(a, b, c)` and `(c, b, d)`.
fn folded(d: [f32; 2]) -> (Vec<V3>, Vec<u32>) {
    (quad(&[[0.0, 0.5], [1.0, 0.0], [-1.0, 0.0], d]), vec![0, 1, 2, 2, 1, 3])
}

/// **A quad folded by hand whose other split faces out is other split** (8a part 3, class 3):
/// its turned face is the only one, not thin (the plane crosses the slope's line once), not a
/// sliver (least altitude `h/4`), and `(a, b, d)` and `(a, d, c)` are both judged right.
#[test]
fn a_folded_quad_whose_other_split_faces_out_is_other_split() {
    let (p, ix) = folded([0.0, 2.0]);
    let step = step_for(&p, &ix);
    assert!(matches!(judge(&p, [0, 1, 3], step, floor), Verdict::Right(_)) && matches!(judge(&p, [0, 3, 2], step, floor), Verdict::Right(_)));
    let k = classify(&p, &ix, QH, CellOf::Own, floor, None);
    assert_eq!((k.judged, k.turned, k.by_class, k.meets, k.unjudged_count()), (2, 1, [0, 0, 1, 0], [0, 0, 1], 0), "{k:?}");
    let f = k.of(0).unwrap();
    assert_eq!((f.class, f.thin, f.sliver, f.other_split), (Class::OtherSplit, false, false, true));
    assert!((f.least_altitude - QH / 4.0).abs() < 1e-9, "{f:?}");
    assert_eq!(k.thin_basis, ThinBasis::Estimate);
}

/// **A quad whose other split gives `(a, b, d)` right and `(a, d, c)` turned is not other
/// split** (both triangles are read): `d` at (1, 0.5).
#[test]
fn a_quad_whose_other_split_turns_one_triangle_is_not_other_split() {
    let (p, ix) = folded([1.0, 0.5]);
    let step = step_for(&p, &ix);
    assert!(matches!(judge(&p, [0, 1, 3], step, floor), Verdict::Right(_)));
    assert!(matches!(judge(&p, [0, 3, 2], step, floor), Verdict::Turned(_)));
    assert!(matches!(judge(&p, [2, 1, 3], step, floor), Verdict::Right(_)));
    let k = classify(&p, &ix, QH, CellOf::Own, floor, None);
    assert_eq!((k.turned, k.by_class, k.meets), (1, [0, 0, 0, 1], [0, 0, 0]), "{k:?}");
    assert_eq!(k.of(0).unwrap().class, Class::Unclassed);
}

/// **A face whose longest edge is open, and one whose longest edge three faces hold, are not
/// other split** (8a part 3, class 3: the edge must be manifold). The folded quad of
/// [`a_folded_quad_whose_other_split_faces_out_is_other_split`] without its second face; and
/// with a third face along `(c, b)`, `(c, b, e)` (right, off the plane).
#[test]
fn a_longest_edge_open_or_held_by_three_faces_is_not_other_split() {
    let (p, ix) = folded([0.0, 2.0]);
    let open = classify(&p, &ix[..3], QH, CellOf::Own, floor, None);
    assert_eq!((open.turned, open.by_class, open.meets), (1, [0, 0, 0, 1], [0, 0, 0]), "{open:?}");
    let mut p3 = p.clone();
    p3.push([0.0, QS, QS]);
    let mut ix3 = ix.clone();
    ix3.extend([2, 1, 4]);
    assert!(matches!(judge(&p3, [2, 1, 4], step_for(&p3, &ix3), floor), Verdict::Right(_)));
    let three = classify(&p3, &ix3, QH, CellOf::Own, floor, None);
    assert_eq!((three.turned, three.by_class, three.meets), (1, [0, 0, 0, 1], [0, 0, 0]), "{three:?}");
    // The same along `(b, c)`: three faces again, two of them wound one way.
    ix3.splice(6.., [1, 2, 4]);
    let same = classify(&p3, &ix3, QH, CellOf::Own, floor, None);
    assert_eq!(same.of(0).map(|f| f.other_split), Some(false), "{same:?}");
}

/// **A face turned by hand on a ball is unclassed** (two corners swapped, so its longest edge
/// is wound the same way by it and by the face beside it): the ball crosses the slope's line
/// once within a cell, the face is no sliver, and the other split does not apply.
#[test]
fn a_face_turned_by_hand_on_a_ball_is_unclassed() {
    let tree = sculpts().remove(0).1;
    let opt = MeshOptions { resolution: 32, bounds: None, seed: 1, max_triangles: 400_000, max_work: sdf::MAX_WORK, color: [1.0; 4] };
    let (s, st) = sdf::mesh(&tree, &opt).unwrap();
    let h = f64::from(st.cell);
    let field = |q: V3| math_len(q) - 0.5;
    let mut ix = s.tris.as_flattened().to_vec();
    let before = classify(&s.positions, &ix, h, CellOf::Own, field, None);
    assert_eq!((before.turned, before.unjudged_count()), (0, 0), "{before:?}");
    // The first face whose least altitude is over twice the sliver's bound.
    let t = (0..s.tris.len())
        .find(|&t| {
            let q = s.tris[t].map(|v| d3(s.positions[v as usize]));
            let l = (0..3).map(|k| len(sub(q[(k + 1) % 3], q[k]))).fold(0.0f64, f64::max);
            len(cross(sub(q[1], q[0]), sub(q[2], q[0]))) / l > 2.0 * SLIVER_SHARE * h
        })
        .unwrap();
    turn(&mut ix, t);
    let k = classify(&s.positions, &ix, h, CellOf::Own, field, None);
    assert_eq!((k.turned, k.by_class, k.meets, k.unjudged_count()), (1, [0, 0, 0, 1], [0, 0, 0], 0), "{k:?}");
    let f = k.of(t as u32).unwrap();
    assert_eq!((f.class, f.thin, f.sliver, f.other_split), (Class::Unclassed, false, false, false));
    assert_eq!(k.turned, against_field(&s.positions, &ix, field).count);
}

/// V8's rule reads five signs in order (at `−h`, `−h/2`, the point, `+h/2`, `+h`): two changes
/// of sign hold, one does not, and a reading with no sign (within the slack, or 0) is passed
/// over; with a slack the signs within it are not certified. A sheet thinner than half a cell
/// round the point is seen by the reading at the point (the lead's decision of 2026-12-11).
#[test]
fn v8s_rule_needs_two_changes_of_certified_sign() {
    let up = [0.0, 0.0, 1.0];
    assert_eq!(THIN_READINGS, [-1.0, -0.5, 0.0, 0.5, 1.0]);
    // A slab |z| < 0.006 (negative inside), at h = 0.01: readings +, -, -, -, + (inside at
    // ±0.005 and 0, outside at ±0.01).
    let slab = |q: V3| q[2].abs() - 0.006;
    assert!(two_crossings(&slab, None, [0.0; 3], up, 0.01));
    // One sheet through the point: -, -, 0, +, +: the 0 passed over, one change.
    assert!(!two_crossings(&floor, None, [0.0; 3], up, 0.01));
    // A slab |z| < 0.004, under half a cell round the point: +, +, -, +, +, seen only by the
    // reading at the point.
    let thin = |q: V3| q[2].abs() - 0.004;
    assert!(two_crossings(&thin, None, [0.0; 3], up, 0.01));
    // The same slab beside the point, |z - 0.0075| < 0.002: every reading outside, no crossing
    // seen.
    let beside = |q: V3| (q[2] - 0.0075).abs() - 0.002;
    assert!(!two_crossings(&beside, None, [0.0; 3], up, 0.01));
    // +, 0, -, -, +: the 0 passed over, two changes.
    let zero = |q: V3| if (q[2] + 0.005).abs() < 1e-6 { 0.0 } else { slab(q) };
    assert!(two_crossings(&zero, None, [0.0; 3], up, 0.01));
    // With a slack wider than the inner readings' depths (0.001 at ±h/2, 0.006 at the point),
    // only + _ _ _ + is certified.
    let slack = |q: V3| if q[2].abs() < 0.0075 { 0.007f32 } else { 0.002 };
    assert!(!two_crossings(&slab, Some(&slack), [0.0; 3], up, 0.01));
    let tight = |_: V3| 0.0005f32;
    assert!(two_crossings(&slab, Some(&tight), [0.0; 3], up, 0.01));
    assert_eq!(classify(&quad(&[[0.0, 0.0]]), &[], QH, CellOf::Own, floor, Some(&slack)).thin_basis, ThinBasis::Proved);
}

/// **A simplified level says so** (8a part 3): the answer keeps the cell it was classed with
/// and whether that cell is the level's own or the cell of the level it was simplified from.
#[test]
fn a_level_classed_with_the_cell_it_was_simplified_from_says_so() {
    let (p, ix) = folded([0.0, 2.0]);
    let own = classify(&p, &ix, QH, CellOf::Own, floor, None);
    assert_eq!((own.cell, own.cell_of), (QH, CellOf::Own));
    let from = classify(&p, &ix, 2.0 * QH, CellOf::SimplifiedFrom, floor, None);
    assert_eq!((from.cell, from.cell_of), (2.0 * QH, CellOf::SimplifiedFrom));
    assert_eq!((from.turned, from.by_class), (own.turned, own.by_class));
}


/// **A slab thinner than a cell, meshed** (8a part 6's first test for 8a.4): a box 0.4 m by
/// 0.4 m, 0.0188 m thick, turned (20, 30, 0) degrees, at detail 32 (cell 0.0262 m: 0.716 cells
/// thick). Its turned faces are pinned (368, above 0) with their classes; every turned face's
/// centroid lies inside the slab (the cell's one vertex stands between its two sheets), which
/// V8's reading at the centroid sees (the lead's decision of 2026-12-11; under the four readings
/// at `±h/2` and `±h` alone, 2 of the 368 were thin). Under the five readings 365 are thin. The
/// other three (triangles 4, 5531 and 5536) are **rim faces** of the slab: none of their readings
/// is passed over and their signs are `− − − + +` (one change) because the slope line lies in the
/// slab's plane and leaves through the rim; their sliver altitude is the rim squeezed, not a
/// separate cause (`rev-inversa/1`). Pinned as found; the rule stands.
#[test]
fn a_slab_thinner_than_a_cell_meshed_has_365_of_its_368_turned_faces_thin_by_v8s_five_readings() {
    let mut slab = prim(Prim::Box { half: [0.4, 0.4, 0.5 * 0.5 * 1.2 / 32.0], round: 0.0 }, [0.0; 3]);
    slab.m.rotate = [20.0, 30.0, 0.0];
    let opt = MeshOptions { resolution: 32, bounds: None, seed: 1, max_triangles: 400_000, max_work: sdf::MAX_WORK, color: [1.0; 4] };
    let (s, st) = sdf::mesh(&slab, &opt).unwrap();
    let thick = 2.0 * 0.5 * 0.5 * 1.2 / 32.0 / st.cell;
    assert!(0.7 < thick && thick < 0.75, "{thick} cells thick");
    let ix = s.tris.as_flattened();
    let k = sdf::turned_by_class(&slab, 1, &s.positions, ix, f64::from(st.cell), crate::inversa::CellOf::Own);
    assert_eq!((k.turned, k.by_class, k.meets, k.unjudged_count()), (368, [365, 3, 0, 0], [365, 3, 148], 0), "{k:?}");
    assert_eq!(k.turned, sdf::turned_faces(&slab, 1, &s.positions, ix).count);
    let step = step_for(&s.positions, ix);
    let h = f64::from(st.cell);
    let field = |q: V3| sdf::field_at(&slab, q);
    // Each turned face: thin, or not thin with a reading passed over (0 or not a number: a sculpt
    // counts no slack), or not thin with all five signed.
    let (mut thin, mut passed_over, mut signed) = (0, Vec::new(), Vec::new());
    for (i, t) in s.tris.iter().enumerate() {
        if let Verdict::Turned(r) = judge(&s.positions, *t, step, field) {
            assert!(field(r.centroid.map(|x| x as f32)) < 0.0, "{r:?}");
            let u = r.slope.map(|x| x / len(r.slope));
            if two_crossings(&field, None, r.centroid, u, h) {
                thin += 1;
                continue;
            }
            let readings = THIN_READINGS.map(|x| field(along(r.centroid, u, x * h).map(|x| x as f32)));
            if readings.iter().any(|v| *v == 0.0 || !v.is_finite()) {
                passed_over.push((i, readings));
            } else {
                signed.push((i, readings));
            }
        }
    }
    assert_eq!((thin, passed_over.len()), (365, 0), "{passed_over:?}");
    let signs: Vec<(usize, [i8; 5])> = signed.iter().map(|(i, r)| (*i, r.map(|v| if v > 0.0 { 1 } else { -1 }))).collect();
    assert_eq!(signs, [4, 5531, 5536].map(|i| (i, [-1, -1, -1, 1, 1])), "{signed:?}");
    for &(i, _) in &signed {
        let (_, n, _) = face(&s.positions, s.tris[i]).unwrap();
        let (_, longest, _) = longest_edge(&s.positions, s.tris[i]);
        assert!(len(n) / longest < SLIVER_SHARE * h, "rim face {i} altitude not under sliver share");
    }
    assert_eq!(thin, k.meets[0]);
}

/// **V8's slack scale is held tightly** (`rev-inversa/1`, m4, seed `slack2`): on a slab whose
/// depth at the centre is `0.004` m (readings `[+0.006, +0.001, -0.004, +0.001, +0.006]` at
/// `h = 0.01`), a slack of `0.0025` m sits between the centre's depth (`0.004`) and half of it
/// (`0.002`): certified `+ _ - _ +` (thin), whereas doubling the slack (`0.005`) hides the centre
/// reading (`+ _ _ _ +`, not thin). Conversely, a slack of `0.0045` m hides the centre reading
/// (not thin), whereas halving it would certify it.
#[test]
fn v8s_slack_threshold_distinguishes_reading_depth_from_double_slack() {
    let up = [0.0, 0.0, 1.0];
    let thin = |q: V3| q[2].abs() - 0.004;
    let slack_below = |_: V3| 0.0025f32;
    let slack_above = |_: V3| 0.0045f32;
    assert!(two_crossings(&thin, Some(&slack_below), [0.0; 3], up, 0.01));
    assert!(!two_crossings(&thin, Some(&slack_above), [0.0; 3], up, 0.01));
}

/// **A face with two tied longest edges takes the last in face order** (`rev-inversa/1`, m4,
/// seed `firsttie`; NERVUS 8a part 3, settled as built): an exact-dyadic acute isosceles turned
/// face `[v0, v1, v2]` with edges `(v0, v1)` and `(v1, v2)` both `5u` long (`u = 2^-8` m) and
/// `(v2, v0)` shorter (`sqrt(10) u`). A second right face is attached only along the last tied
/// edge `(v1, v2)` so its other split faces out (`Class::OtherSplit`); taking the first tied edge
/// `(v0, v1)` sees an open edge (`Class::Unclassed`).
#[test]
fn a_tied_longest_edge_takes_the_last_edge_in_face_order() {
    let u = 1.0f32 / 256.0;
    let p: Vec<V3> = vec![
        [0.0, 5.0 * u, 0.0],
        [0.0, 0.0, 0.0],
        [-3.0 * u, 4.0 * u, 0.0],
        [3.0 * u, 8.0 * u, 0.0],
    ];
    let ix: Vec<u32> = vec![0, 1, 2, 2, 1, 3];
    let (k_edge, longest, tied) = longest_edge(&p, [0, 1, 2]);
    assert_eq!(k_edge, 1);
    assert!(tied);
    assert_eq!(longest, 5.0 * f64::from(u));
    let step = step_for(&p, &ix);
    assert!(matches!(judge(&p, [0, 1, 2], step, floor), Verdict::Turned(_)));
    assert!(matches!(judge(&p, [2, 1, 3], step, floor), Verdict::Right(_)));
    assert!(matches!(judge(&p, [0, 1, 3], step, floor), Verdict::Right(_)));
    assert!(matches!(judge(&p, [0, 3, 2], step, floor), Verdict::Right(_)));
    let k = classify(&p, &ix, QH, CellOf::Own, floor, None);
    assert_eq!((k.judged, k.turned, k.by_class, k.meets, k.unjudged_count()), (2, 1, [0, 0, 1, 0], [0, 0, 1], 0), "{k:?}");
    assert_eq!(k.of(0).unwrap().class, Class::OtherSplit);
}

/// **Corners are joined by position, not by vertex index** (`rev-inversa/1`, m4, seed `joinidx`;
/// NERVUS 8a part 3, settled as built): the folded quad with its second face built on duplicated
/// vertices (identical positions, distinct indices) is still classed `OtherSplit`.
#[test]
fn other_split_joins_shared_edge_corners_by_position_not_index() {
    let (mut p, _) = folded([0.0, 2.0]);
    let dup_b = p.len() as u32;
    p.push(p[1]);
    let dup_c = p.len() as u32;
    p.push(p[2]);
    let ix = vec![0, 1, 2, dup_c, dup_b, 3];
    let k = classify(&p, &ix, QH, CellOf::Own, floor, None);
    assert_eq!((k.judged, k.turned, k.by_class, k.meets, k.unjudged_count()), (2, 1, [0, 0, 1, 0], [0, 0, 1], 0), "{k:?}");
    let f = k.of(0).unwrap();
    assert_eq!((f.class, f.thin, f.sliver, f.other_split), (Class::OtherSplit, false, false, true));
}
