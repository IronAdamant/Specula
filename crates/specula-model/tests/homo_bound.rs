//! PART4_EXIT Rows 1 & 2 and recipe `rig.homo` integration tests:
//! - Row 1: `Homo::build_bound` produces skeleton, field, widths, nodes, mesh and bound skin in
//!   one call, byte-identical across two runs.
//! - Row 2: across a grid of bodies, rig joints match `Homo::frame` bit-for-bit, every vertex's
//!   weights sum to 255 with bone 0 weight 0, and every vertex matches `cutis::weights`.
//! - Recipe integration: `"rig": { "homo": { ... } }` (fast `build_rig_only`, zero SDF work),
//!   `FieldNormals` + `HomoSkin` on `node.op == "homo"`, multi-LOD skinning, and rigid transform
//!   tracking in `follow_field`.

use specula_corpus::{ansur, Body, Sex};
use specula_model::cutis;
use specula_model::homo::{self, Homo};
use specula_model::recipe::{build, build_rig_only, BuildParams, Recipe};
use specula_model::{recipe_schema, Style, SCHEMA_FIRST_BYTES};

fn style() -> Style {
    Style::parse(r##"{ "style": "t", "palette": { "dark": "#202020" }, "materials": { "skin": { "color": "#c8a08a", "roughness": 0.7 } } }"##).unwrap()
}

/// Row 1: two calls to `Homo::build_bound` produce byte-identical rig, positions, normals,
/// indices, joints, weights, widths, nodes and hash.
#[test]
fn row1_build_bound_is_byte_identical_across_two_runs() {
    for sex in Sex::BOTH {
        let body = Body::typical(sex);
        let person = Homo::new(&body, &homo::SHAPING);
        let a = person.build_bound(None).unwrap_or_else(|e| panic!("{}: {e}", sex.name()));
        let b = person.build_bound(None).unwrap_or_else(|e| panic!("{}: {e}", sex.name()));

        assert_eq!(a.hash, b.hash, "{}: hash mismatch", sex.name());
        assert_eq!(a.rig, b.rig, "{}: rig mismatch", sex.name());
        assert_eq!(a.widths, b.widths, "{}: widths mismatch", sex.name());
        assert_eq!(a.nodes.nodes.len(), b.nodes.nodes.len(), "{}: node count mismatch", sex.name());
        assert!(!a.nodes.nodes.is_empty(), "{}: expected placed nodes", sex.name());

        assert_eq!(a.mesh.positions.len(), b.mesh.positions.len());
        assert!(a.mesh.positions.iter().zip(&b.mesh.positions).all(|(x, y)| (0..3).all(|k| x[k].to_bits() == y[k].to_bits())), "{}: position bits differ", sex.name());
        assert!(a.mesh.normals.iter().zip(&b.mesh.normals).all(|(x, y)| (0..3).all(|k| x[k].to_bits() == y[k].to_bits())), "{}: normal bits differ", sex.name());
        assert_eq!(a.mesh.indices, b.mesh.indices, "{}: indices differ", sex.name());
        assert_eq!(a.mesh.joints, b.mesh.joints, "{}: joints differ", sex.name());
        assert_eq!(a.mesh.weights, b.mesh.weights, "{}: weights differ", sex.name());
        assert_eq!(a.mesh.open_edge_count(), 0, "{}: mesh is not closed", sex.name());
        assert!(a.mesh.is_skinned(), "{}: mesh is not skinned", sex.name());
    }
}

/// Row 2: across a grid of bodies (male/female, short/median/tall, light/heavy, traits), the
/// rig's joints match `Homo::frame` bit-for-bit, every vertex's weights sum to 255 with root
/// bone 0 weight 0, and every vertex's `(joints, weights)` matches `cutis::weights` exactly.
#[test]
fn row2_grid_joints_match_skeleton_and_weights_match_cutis() {
    let mut bodies: Vec<(&str, Body)> = Vec::new();
    for sex in Sex::BOTH {
        let [short, tall] = ansur::statures(sex).map(|mm| mm / 1000.0);
        let mid = Body::typical(sex).stature();
        bodies.push(("typical", Body::typical(sex)));
        bodies.push(("short_light", Body::with_build(sex, short + 0.02, -1.2).unwrap()));
        bodies.push(("tall_heavy", Body::with_build(sex, tall - 0.02, 1.4).unwrap()));
        bodies.push(("broad_shoulders", Body::with_build(sex, mid, 0.0).unwrap().with_traits(&[("shoulders", 2.0), ("hips", -1.5)]).unwrap()));
    }

    for (label, body) in bodies {
        let homo = Homo::new(&body, &homo::SHAPING);
        // Use resolution 64 across the 8-body grid so debug runs stay fast while exercising the
        // full pipeline; full resolution is covered by Row 1.
        let built = homo.build_bound(Some(64)).unwrap_or_else(|e| panic!("{} {label}: {e}", body.sex().name()));

        // 1. Rig joints match `homo.frame` bit-for-bit (via `figure::bones`).
        let expected_bones = specula_model::figure::bones(&body, &homo::SHAPING);
        assert_eq!(built.rig.bones.len(), expected_bones.len());
        for (rb, eb) in built.rig.bones.iter().zip(&expected_bones) {
            assert_eq!(rb.name, eb.name);
            assert_eq!(rb.parent, eb.parent);
            for k in 0..3 {
                assert_eq!(rb.head[k].to_bits(), eb.head[k].to_bits(), "{} {label}: {} head[{k}]", body.sex().name(), rb.name);
                assert_eq!(rb.tail[k].to_bits(), eb.tail[k].to_bits(), "{} {label}: {} tail[{k}]", body.sex().name(), rb.name);
            }
        }
        // Also check against `homo.bones` (mirrored for _r).
        for rb in &built.rig.bones {
            let (stem, mirrored) = match rb.name.strip_suffix("_r") {
                Some(s) => (format!("{s}_l"), true),
                None => (rb.name.clone(), false),
            };
            let hb = homo.bones.iter().find(|b| b.name == stem).unwrap_or_else(|| panic!("missing bone {stem}"));
            let expect = |p: [f64; 3]| {
                let q = if mirrored { [-p[0], p[1], p[2]] } else { p };
                [q[0] as f32, q[1] as f32, q[2] as f32]
            };
            assert_eq!(rb.head.map(f32::to_bits), expect(hb.head).map(f32::to_bits), "{} {label}: {} head vs homo.frame", body.sex().name(), rb.name);
            assert_eq!(rb.tail.map(f32::to_bits), expect(hb.tail).map(f32::to_bits), "{} {label}: {} tail vs homo.frame", body.sex().name(), rb.name);
        }

        // 2. Closed mesh, valid skinning, weights sum to 255, bone 0 weight 0, exact cutis match.
        assert_eq!(built.mesh.open_edge_count(), 0, "{} {label}: not closed", body.sex().name());
        let tree = built.widths.tree().unwrap();
        assert_eq!(built.mesh.joints.len(), built.mesh.positions.len());
        assert_eq!(built.mesh.weights.len(), built.mesh.positions.len());
        for (vi, &p) in built.mesh.positions.iter().enumerate() {
            let (j, w) = (built.mesh.joints[vi], built.mesh.weights[vi]);
            let sum: u32 = w.iter().map(|&u| u32::from(u)).sum();
            assert_eq!(sum, 255, "{} {label} v{vi}: weights {w:?} sum to {sum}", body.sex().name());
            for k in 0..4 {
                assert!(w[k] == 0 || j[k] != 0, "{} {label} v{vi}: root bone 0 has weight {}", body.sex().name(), w[k]);
                assert!((j[k] as usize) < built.rig.bones.len());
            }
            let ref_w = cutis::weights(&built.field.flesh().part_values_undivided(p), &built.widths.map, &tree).unwrap();
            assert_eq!(j, ref_w.bones, "{} {label} v{vi}: joints mismatch cutis::weights", body.sex().name());
            assert_eq!(w, ref_w.units, "{} {label} v{vi}: weights mismatch cutis::weights", body.sex().name());
        }
    }
}

/// Deliverable 3: `"rig": { "homo": { ... } }` fast path in `build_rig_only`, `FieldNormals` +
/// `HomoSkin` across all LODs, rigid transform tracking in `follow_field`, and schema size bound.
#[test]
fn recipe_homo_rig_lods_and_transform_tracking() {
    let s = style();
    let recipe_json = r##"{
      "recipe": 1,
      "name": "bound_person",
      "lods": [0.5, 0.25],
      "rig": { "homo": { "sex": "male", "stature": 1.78, "build": 0.2 } },
      "parts": [
        {
          "name": "body",
          "material": "skin",
          "shape": { "op": "homo", "sex": "male", "stature": 1.78, "build": 0.2, "resolution": 72 }
        }
      ]
    }"##;

    // Fast path: `build_rig_only` matches `Homo::rig()` bit-for-bit with zero SDF work.
    let parsed = Recipe::parse(recipe_json, &s).unwrap();
    let rig_only = build_rig_only(&parsed, &BuildParams::new(&s)).unwrap().expect("rig");
    let body = Body::with_build(Sex::Male, f64::from(1.78_f32), f64::from(0.2_f32)).unwrap();
    let expected_rig = Homo::new(&body, &homo::SHAPING).rig();
    assert_eq!(rig_only, expected_rig);

    // Full build with LODs: every LOD is skinned, weights sum to 255, bone 0 weight 0.
    let model = build(recipe_json, &BuildParams::new(&s)).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(model.rig.as_ref().unwrap(), &expected_rig);
    assert!(model.lods.len() >= 2, "expected multiple LODs, got {}", model.lods.len());
    for (li, lod) in model.lods.iter().enumerate() {
        lod.validate().unwrap_or_else(|e| panic!("LOD {li} invalid: {e}"));
        assert!(lod.is_skinned(), "LOD {li} is not skinned");
        for (vi, (j, w)) in lod.joints.iter().zip(&lod.weights).enumerate() {
            assert_eq!(w.iter().map(|&u| u32::from(u)).sum::<u32>(), 255, "LOD {li} v{vi}");
            for k in 0..4 {
                assert!(w[k] == 0 || j[k] != 0, "LOD {li} v{vi}: root got weight {}", w[k]);
            }
        }
    }

    // Rigid transform tracking in `follow_field`: moving and rotating the person in `finish`
    // keeps identical skinning weights (in the person's local frame).
    let moved_json = r##"{
      "recipe": 1,
      "name": "moved_person",
      "lods": [],
      "rig": { "homo": { "sex": "male", "stature": 1.78, "build": 0.2 } },
      "parts": [
        {
          "name": "body",
          "material": "skin",
          "shape": { "op": "homo", "sex": "male", "stature": 1.78, "build": 0.2, "resolution": 72 }
        }
      ],
      "finish": [
        { "op": "rotate", "deg": [0, 90, 0] },
        { "op": "move", "by": [1.5, 0.2, -0.7] }
      ]
    }"##;
    let moved = build(moved_json, &BuildParams::new(&s)).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(moved.lods[0].positions.len(), model.lods[0].positions.len());
    // Because `follow_field` inverts the rigid transform back to field space, every vertex gets
    // the exact same dominant bone (modulo f32 rounding on the transform).
    let same_lead = moved.lods[0].joints.iter().zip(&model.lods[0].joints).filter(|(a, b)| a[0] == b[0]).count();
    let frac = same_lead as f64 / moved.lods[0].joints.len() as f64;
    assert!(frac > 0.999, "rigid transform broke HomoSkin binding: only {:.3}% kept lead bone", frac * 100.0);

    // Schema stays under `SCHEMA_FIRST_BYTES`.
    let first = recipe_schema(None).unwrap().to_string();
    assert!(first.len() <= SCHEMA_FIRST_BYTES, "{} bytes > {SCHEMA_FIRST_BYTES}", first.len());
}
