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
        let t = by_winding(&m.positions, &m.indices);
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
            let w = by_winding(&s.positions, s.tris.as_flattened());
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
        let w = by_winding(&s.positions, &idx);
        assert_eq!((w.count, w.listed(), w.unjudged), (1, vec![t as u32], 0), "winding, triangle {t}");
        assert!((w.area - f.area).abs() <= 1e-12 * f.area.max(1e-12));
        let mut j = torus.indices.clone();
        let t = t % torus.triangle_count();
        turn(&mut j, t);
        let w = by_winding(&torus.positions, &j);
        assert_eq!((w.count, w.listed(), w.unjudged), (1, vec![t as u32], 0), "the torus, triangle {t}");
    }
    let mut idx = s.tris.as_flattened().to_vec();
    let some = spread(n);
    for &t in &some {
        turn(&mut idx, t as usize);
    }
    let f = sdf::turned_faces(&tree, 1, &s.positions, &idx);
    assert_eq!((f.count, f.listed()), (some.len(), some.clone()));
    let w = by_winding(&s.positions, &idx);
    assert_eq!((w.count, w.listed()), (some.len(), some));
    let mut j = torus.indices.clone();
    let some = spread(torus.triangle_count());
    for &t in &some {
        turn(&mut j, t as usize);
    }
    let w = by_winding(&torus.positions, &j);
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
    for got in [sdf::turned_faces(&tree, 1, &s.positions, &idx), by_winding(&s.positions, &idx)] {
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
    let w = by_winding(&p2, &[0, 1, 7]);
    assert_eq!((w.judged, w.unjudged, w.holds()), (0, 1, false));
    assert!(!by_winding(&p2, &[]).holds());
}

fn math_len(p: V3) -> f32 {
    crate::math3::length(p)
}
