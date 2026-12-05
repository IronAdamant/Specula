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
