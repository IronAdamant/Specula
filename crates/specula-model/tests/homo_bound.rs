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

/// Wave 3A (Row 4): all 48 short-room bodies across the 4,476-body corpus grid lift the spine's
/// lower cap cleanly above the crotch so the thighs never fuse below `crotch_height`.
#[test]
fn wave3_short_room_all_48_bodies_part_cleanly() {
    let narrow = |x: f64| f64::from(x as f32);
    let mut sets: Vec<Vec<(&str, f64)>> = vec![vec![]];
    sets.extend(ansur::traits().iter().flat_map(|(n, _)| [vec![(*n, 3.0)], vec![(*n, -3.0)]]));
    let mut total = 0usize;
    let mut short_count = 0usize;
    for sex in Sex::BOTH {
        let [short, tall] = ansur::statures(sex).map(|mm| mm / 1000.0);
        for si in 0..9 {
            let stature = short + 0.0005 + (tall - short - 0.001) * si as f64 / 8.0;
            let [lo, hi] = Body::weights(sex, stature);
            for wi in 0..9 {
                let w = lo * 1.002 + (hi * 0.998 - lo * 1.002) * wi as f64 / 8.0;
                for set in &sets {
                    let Ok(body) = Body::new(sex, narrow(stature), narrow(w)).and_then(|b| b.with_traits(set)) else {
                        continue;
                    };
                    total += 1;
                    if !homo::in_short_room(&body) {
                        continue;
                    }
                    short_count += 1;
                    let man = Homo::new(&body, &homo::SHAPING);
                    let field = man.field().unwrap_or_else(|e| panic!("{} {stature:.3} {w:.1} {set:?}: {e}", sex.name()));
                    let flesh = field.flesh();
                    let hips = field.part("hips").unwrap();
                    let spine = field.part("spine").unwrap();
                    let spine_b = man.bones.iter().find(|b| b.name == "spine").unwrap();
                    let hips_b = man.bones.iter().find(|b| b.name == "hips").unwrap();
                    let y_c = body.dimension("crotch_height").unwrap() / 1000.0 - man.drop;
                    let m_w = spine_b.stations[0].half[0].min(spine_b.stations[0].half[1]);
                    let y_spine0 = spine_b.head[1] + spine_b.stations[0].t * (spine_b.tail[1] - spine_b.head[1]);
                    assert!(y_spine0 - m_w > y_c, "{} {stature:.3} {w:.1} {set:?}: spine cap below crotch", sex.name());
                    let crotch = [0.0, y_c as f32, hips_b.head[2] as f32];
                    assert!(flesh.part_field(hips, crotch).abs() < 1e-4, "hips at crotch");
                    assert!(flesh.part_field(spine, crotch) > 0.0, "spine must be outside at crotch");
                    let k = f64::from(flesh.smooth());
                    let tl = field.part("thigh_l").unwrap();
                    let tr = field.part("thigh_r").unwrap();
                    let f = f64::from(flesh.part_field(tl, crotch)).min(f64::from(flesh.part_field(tr, crotch)));
                    let delta = homo::parting(f, k).expect("parting depth");
                    let below = [0.0, (y_c - delta - 0.002) as f32, hips_b.head[2] as f32];
                    assert!(flesh.value(below) > 0.0, "{} {stature:.3} {w:.1} {set:?}: middle plane still inside under parting (val={})", sex.name(), flesh.value(below));
                }
            }
        }
    }
    assert_eq!(total, 4476);
    assert_eq!(short_count, 48);
}

/// Wave 3A (Rows 4 & 10): two people in one recipe with default LODs `[0.5, 0.25]` build
/// cleanly, deterministically, closed, with QEM LOD1/LOD2 producing zero turned/folded faces.
#[test]
fn wave3_two_people_default_lods_and_qem_zero_folds() {
    let s = style();
    let recipe_json = r##"{
      "recipe": 1,
      "name": "two_people",
      "parts": [
        { "name": "person_a", "material": "skin", "shape": { "op": "homo", "sex": "male" } },
        { "name": "person_b", "material": "skin", "shape": { "op": "homo", "sex": "female" }, "ops": [ { "op": "move", "by": [0.9, 0, 0] } ] }
      ]
    }"##;
    let m1 = build(recipe_json, &BuildParams::new(&s)).unwrap_or_else(|e| panic!("{e}"));
    let m2 = build(recipe_json, &BuildParams::new(&s)).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(m1.hash, m2.hash, "two-person recipe must be deterministic");
    assert_eq!(m1.open_edges, 0, "two-person LOD0 must be closed");
    assert!(m1.extras.work <= specula_model::MAX_BUILD_WORK, "work {}", m1.extras.work);
    assert!(m1.lods.len() >= 2, "expected multiple LODs, got {}", m1.lods.len());
    for (li, lod) in m1.lods.iter().enumerate() {
        lod.validate().unwrap_or_else(|e| panic!("LOD {li} invalid: {e}"));
        assert_eq!(lod.open_edge_count(), 0, "LOD {li} has open edges");
        let inv = specula_model::inversa::by_winding(&lod.positions, &lod.indices, specula_model::inversa::Nested::Hollow);
        assert!(inv.holds(), "LOD {li} has {} turned, {} unjudged faces", inv.count, inv.unjudged);
    }
}

/// Wave 3A (Row 4): `"op": "homo_head"` (realistic & anime) and `"rig": { "homo": { ..., "jaw": true } }`.
#[test]
fn wave3_homo_head_and_jaw_rig_recipe() {
    let s = Style::parse(
        r##"{ "style": "t", "palette": { "dark": "#202020" }, "materials": {
            "skin": { "color": "#c8a08a", "roughness": 0.7 },
            "eyes": { "color": "#ffffff", "roughness": 0.1 }
        } }"##,
    )
    .unwrap();
    let recipe_json = r##"{
      "recipe": 1,
      "name": "person_head_jaw",
      "lods": [0.5, 0.25],
      "rig": { "homo": { "sex": "female", "jaw": true } },
      "parts": [
        { "name": "head", "material": "skin", "shape": { "op": "homo_head", "sex": "female", "part": "head" } },
        { "name": "eyes", "material": "eyes", "shape": { "op": "homo_head", "sex": "female", "part": "eyes" } }
      ]
    }"##;

    // 1. Fast `build_rig_only` includes the 19th `jaw` bone matching `caput::build` bit-for-bit.
    let parsed = Recipe::parse(recipe_json, &s).unwrap();
    let rig_only = build_rig_only(&parsed, &BuildParams::new(&s)).unwrap().expect("rig");
    assert_eq!(rig_only.bones.len(), 19, "18 body bones + jaw");
    let head_idx = rig_only.find("head").expect("head");
    let jaw_idx = rig_only.find("jaw").expect("jaw");
    assert_eq!(rig_only.bones[jaw_idx].parent, Some(head_idx));
    let f_body = Body::with_build(
        Sex::Female,
        f64::from(Body::typical(Sex::Female).stature() as f32),
        specula_corpus::DEFAULT_HUMAN_BUILD,
    )
    .unwrap();
    let man = Homo::new(&f_body, &homo::SHAPING);
    let lm = homo::caput::HeadLandmarks::of_default(&man).unwrap();
    let caput_head = homo::caput::build(&lm, 1);
    assert_eq!(rig_only.bones[jaw_idx].head, caput_head.rig.bones[homo::caput::BONE_JAW as usize].head);
    assert_eq!(rig_only.bones[jaw_idx].tail, caput_head.rig.bones[homo::caput::BONE_JAW as usize].tail);

    // 2. Full build: closed, 0 turned faces across all LODs, vertex colors preserved, analytical
    //    `[neck, head, jaw]` skinning bound on every LOD.
    let model = build(recipe_json, &BuildParams::new(&s)).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(model.open_edges, 0);
    assert_eq!(model.lods.len(), 3, "expected LOD0 + LOD1 (50%) + LOD2 (25%)");
    for (li, lod) in model.lods.iter().enumerate() {
        lod.validate().unwrap_or_else(|e| panic!("LOD {li}: {e}"));
        assert_eq!(lod.open_edge_count(), 0, "LOD {li} open edges");
        assert!(lod.is_skinned(), "LOD {li} not skinned");
        let jaw_verts = lod
            .joints
            .iter()
            .zip(&lod.weights)
            .filter(|(j, w)| j.iter().zip(w.iter()).any(|(&b, &wt)| b as usize == jaw_idx && wt > 0))
            .count();
        assert!(jaw_verts > 10, "LOD {li}: expected jaw-bound vertices, got {jaw_verts}");
        for (vi, w) in lod.weights.iter().enumerate() {
            assert_eq!(w.iter().map(|&u| u32::from(u)).sum::<u32>(), 255, "LOD {li} v{vi}");
        }
        let inv = specula_model::inversa::by_winding(&lod.positions, &lod.indices, specula_model::inversa::Nested::Unknown);
        assert_eq!(inv.count, 0, "LOD {li}: {} turned faces", inv.count);
    }
    // Vertex colours from `caput` (lips, skin, iris, sclera) survived instead of flat material fill.
    let distinct_colors: std::collections::BTreeSet<[u8; 4]> = model.lods[0].colors.iter().copied().collect();
    assert!(distinct_colors.len() >= 4, "expected distinct caput colours, got {}", distinct_colors.len());

    // 3. Anime style builds cleanly as `"part": "whole"` too, and schema stays <= 8192 bytes.
    let anime_json = r##"{
      "recipe": 1,
      "name": "anime_head",
      "lods": [],
      "parts": [
        { "name": "head", "material": "skin", "shape": { "op": "homo_head", "sex": "female", "style": "anime" } }
      ]
    }"##;
    let anime = build(anime_json, &BuildParams::new(&s)).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(anime.open_edges, 0);

    let first = recipe_schema(None).unwrap().to_string();
    assert!(first.contains("homo_head:"), "schema missing homo_head");
    assert!(first.contains("homo_body:"), "schema missing homo_body");
    assert!(first.len() <= SCHEMA_FIRST_BYTES, "{} bytes > {SCHEMA_FIRST_BYTES}", first.len());
}

/// Wave 4B: `"op": "homo_body"` builds the complete watertight 13.3k-tri parametric human
/// directly through recipes (`specula_model::build`), preserving vertex colours, binding analytic
/// 19-bone (with `jaw: true`) and deduplicated 18-bone (`jaw: false`) skin weights across QEM
/// LODs, tracking rigid part ops, and morphing both body & rig under `"style": "anime"`.
#[test]
fn recipe_homo_body_builds_rigged_lods_anime_and_18bone_dedup() {
    let s = style();
    let male_json = r##"{
      "recipe": 1,
      "name": "person_male",
      "lods": [0.5, 0.25],
      "rig": { "homo": { "sex": "male", "stature": 1.76, "weight": 78, "jaw": true } },
      "parts": [
        {
          "name": "body",
          "material": "skin",
          "shape": { "op": "homo_body", "sex": "male", "stature": 1.76, "weight": 78, "style": "realistic" }
        }
      ]
    }"##;
    let model = build(male_json, &BuildParams::new(&s)).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(model.open_edges, 0, "homo_body must be watertight");
    assert_eq!(model.lods.len(), 3, "LOD0 + 0.5 + 0.25");
    let rig = model.rig.as_ref().expect("19-bone rig");
    assert_eq!(rig.bones.len(), 19, "18 body bones + jaw");
    let jaw_idx = rig.find("jaw").expect("jaw bone") as u8;
    for (li, lod) in model.lods.iter().enumerate() {
        lod.validate().unwrap_or_else(|e| panic!("LOD {li}: {e}"));
        assert_eq!(lod.open_edge_count(), 0, "LOD {li} open edges");
        assert!(lod.is_skinned(), "LOD {li} not skinned");
        let inv = specula_model::inversa::by_winding(&lod.positions, &lod.indices, specula_model::inversa::Nested::Unknown);
        assert_eq!(inv.count, 0, "LOD {li}: {} turned faces", inv.count);
        for (vi, (j, w)) in lod.joints.iter().zip(&lod.weights).enumerate() {
            assert_eq!(w.iter().map(|&u| u32::from(u)).sum::<u32>(), 255, "LOD {li} v{vi}");
            for k in 0..4 {
                assert!(w[k] == 0 || (j[k] as usize) < rig.bones.len(), "LOD {li} v{vi}: bone {} out of range", j[k]);
                assert!(w[k] == 0 || j[k] != 0, "LOD {li} v{vi}: root bone 0 has weight {}", w[k]);
            }
        }
        let jaw_verts = lod.joints.iter().zip(&lod.weights).filter(|(j, w)| j.iter().zip(w.iter()).any(|(&b, &wt)| b == jaw_idx && wt > 0)).count();
        assert!(jaw_verts > 10, "LOD {li}: expected jaw-bound vertices, got {jaw_verts}");
    }
    let distinct_colors: std::collections::BTreeSet<[u8; 4]> = model.lods[0].colors.iter().copied().collect();
    assert!(distinct_colors.len() >= 4, "expected preserved skin/lip/eye colours, got {}", distinct_colors.len());

    // 18-bone rig (`jaw: false`): jaw weights merge onto `head` with zero duplicate bone slots
    // and rigid part ops are tracked in `follow_field`.
    let no_jaw_json = r##"{
      "recipe": 1,
      "name": "person_18",
      "lods": [0.5],
      "rig": { "homo": { "sex": "male", "stature": 1.76, "weight": 78, "jaw": false } },
      "parts": [
        {
          "name": "body",
          "material": "skin",
          "shape": { "op": "homo_body", "sex": "male", "stature": 1.76, "weight": 78, "subdiv": 0 },
          "ops": [{ "op": "move", "by": [0.25, 0.0, -0.1] }]
        }
      ]
    }"##;
    let m18 = build(no_jaw_json, &BuildParams::new(&s)).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(m18.rig.as_ref().unwrap().bones.len(), 18);
    for (li, lod) in m18.lods.iter().enumerate() {
        for (vi, (j, w)) in lod.joints.iter().zip(&lod.weights).enumerate() {
            assert_eq!(w.iter().map(|&u| u32::from(u)).sum::<u32>(), 255, "18-bone LOD {li} v{vi}");
            let mut seen = [false; 18];
            for (&b, &wt) in j.iter().zip(w.iter()) {
                if wt > 0 {
                    assert!(!seen[b as usize], "18-bone LOD {li} v{vi}: duplicate bone slot {b}");
                    seen[b as usize] = true;
                }
            }
        }
    }

    // Anime style morphs BOTH the body and the 19-bone rig cleanly on the exact same topology.
    let anime_json = r##"{
      "recipe": 1,
      "name": "person_anime",
      "lods": [],
      "rig": { "homo": { "sex": "male", "stature": 1.76, "weight": 78, "style": "anime", "jaw": true } },
      "parts": [
        {
          "name": "body",
          "material": "skin",
          "shape": { "op": "homo_body", "sex": "male", "stature": 1.76, "weight": 78, "style": "anime" }
        }
      ]
    }"##;
    let anime = build(anime_json, &BuildParams::new(&s)).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(anime.open_edges, 0);
    assert_eq!(anime.lods[0].triangle_count(), model.lods[0].triangle_count(), "same topology");
    let anime_rig = anime.rig.as_ref().expect("anime rig");
    assert_eq!(anime_rig.bones.len(), 19);
    // Anime has 1.08x longer legs, so hip height is strictly higher than realistic!
    let hip_real = rig.bones[rig.find("thigh_l").unwrap()].head[1];
    let hip_anime = anime_rig.bones[anime_rig.find("thigh_l").unwrap()].head[1];
    assert!(hip_anime > hip_real + 0.03, "anime rig legs should be longer: {hip_anime} vs {hip_real}");
}

/// Body/rig parameter consistency guard: recipes declaring both `"rig": { "homo": ... }` and
/// `"op": "homo"` / `"op": "homo_body"` / `"op": "homo_head"` with diverging body, pose, style,
/// expressions, or override fields must be refused cleanly with `ErrorCode::InvalidRig` naming
/// the exact mismatching field in BOTH `build` and `build_rig_only`.
#[test]
fn recipe_homo_rig_body_mismatch_is_refused_by_name() {
    let s = style();
    let cases: &[(&str, &str, &str)] = &[
        (
            "sex",
            r##"{"sex": "male", "stature": 1.76, "weight": 78, "jaw": true}"##,
            r##"{"op": "homo_body", "sex": "female", "stature": 1.76, "weight": 78, "subdiv": 0}"##,
        ),
        (
            "stature",
            r##"{"sex": "male", "stature": 1.90, "weight": 85, "jaw": true}"##,
            r##"{"op": "homo_body", "sex": "male", "stature": 1.70, "weight": 85, "subdiv": 0}"##,
        ),
        (
            "weight",
            r##"{"sex": "male", "stature": 1.76, "weight": 78, "jaw": true}"##,
            r##"{"op": "homo_body", "sex": "male", "stature": 1.76, "weight": 95, "subdiv": 0}"##,
        ),
        (
            "weight",
            r##"{"sex": "male", "stature": 1.76, "build": -1.0, "jaw": true}"##,
            r##"{"op": "homo_body", "sex": "male", "stature": 1.76, "build": 1.0, "subdiv": 0}"##,
        ),
        (
            "age",
            r##"{"sex": "male", "stature": 1.76, "age": 25, "jaw": true}"##,
            r##"{"op": "homo_body", "sex": "male", "stature": 1.76, "age": 52, "subdiv": 0}"##,
        ),
        (
            "traits.shoulders",
            r##"{"sex": "male", "traits": {"shoulders": 1.5}, "jaw": true}"##,
            r##"{"op": "homo_body", "sex": "male", "subdiv": 0}"##,
        ),
        (
            "arms",
            r##"{"sex": "male", "arms": 20.0}"##,
            r##"{"op": "homo", "sex": "male", "arms": 40.0, "resolution": 48}"##,
        ),
        (
            "legs",
            r##"{"sex": "male", "legs": 5.0}"##,
            r##"{"op": "homo", "sex": "male", "legs": 15.0, "resolution": 48}"##,
        ),
        (
            "style",
            r##"{"sex": "female", "style": "realistic", "jaw": true}"##,
            r##"{"op": "homo_body", "sex": "female", "style": "anime", "subdiv": 0}"##,
        ),
        (
            "expressions",
            r##"{"sex": "female", "expressions": true, "jaw": true}"##,
            r##"{"op": "homo_body", "sex": "female", "expressions": false, "subdiv": 0}"##,
        ),
        (
            "overrides.head_scale",
            r##"{"sex": "female", "overrides": {"head_scale": 1.25}, "jaw": true}"##,
            r##"{"op": "homo_body", "sex": "female", "overrides": {"head_scale": 1.0}, "subdiv": 0}"##,
        ),
        (
            "overrides.eye.height",
            r##"{"sex": "female", "overrides": {"eye_scale": 1.4}, "jaw": true}"##,
            r##"{"op": "homo_body", "sex": "female", "subdiv": 0}"##,
        ),
        (
            "style",
            r##"{"sex": "female", "style": "anime", "jaw": true}"##,
            r##"{"op": "homo_head", "sex": "female", "style": "realistic", "subdiv": 0}"##,
        ),
    ];

    for (want_field, rig_json, shape_json) in cases {
        let recipe_json = format!(
            r##"{{
              "recipe": 1,
              "name": "mismatch_test",
              "lods": [],
              "rig": {{ "homo": {rig_json} }},
              "parts": [{{ "name": "body", "material": "skin", "shape": {shape_json} }}]
            }}"##
        );
        let parsed = Recipe::parse(&recipe_json, &s).expect("syntax parses");
        let err_rig = build_rig_only(&parsed, &BuildParams::new(&s))
            .expect_err(&format!("expected build_rig_only refusal on '{want_field}' mismatch"));
        assert_eq!(err_rig.code, specula_model::ErrorCode::InvalidRig, "{want_field}: {err_rig}");
        assert!(
            err_rig.message.contains(want_field),
            "expected '{want_field}' in build_rig_only error: {}",
            err_rig.message
        );

        let err_build = build(&recipe_json, &BuildParams::new(&s))
            .expect_err(&format!("expected build refusal on '{want_field}' mismatch"));
        assert_eq!(err_build.code, specula_model::ErrorCode::InvalidRig, "{want_field}: {err_build}");
        assert!(
            err_build.message.contains(want_field),
            "expected '{want_field}' in build error: {}",
            err_build.message
        );
    }
}

/// F14: `"op": "homo_body"` and `"op": "homo_head"` must charge predicted triangles and work
/// upfront before building (matching `"op": "body_plan"`), scaling cleanly with `subdiv` and
/// refusing over-limit recipes before subdividing.
#[test]
fn homo_body_and_head_charge_work_upfront_by_subdiv() {
    let s = style();
    let mut body_work = [0u64; 2];
    let mut head_work = [0u64; 3];
    for subdiv in 0..=1u32 {
        let body_json = format!(
            r##"{{ "recipe": 1, "name": "hb_{subdiv}", "lods": [], "parts": [{{ "name": "body", "material": "skin", "shape": {{ "op": "homo_body", "sex": "male", "subdiv": {subdiv} }} }}] }}"##
        );
        let mb = build(&body_json, &BuildParams::new(&s)).expect("homo_body builds");
        body_work[subdiv as usize] = mb.extras.work;
        assert!(
            mb.extras.work >= specula_model::homo::forma::predict_work(subdiv),
            "homo_body subdiv={subdiv}: work={} < predicted {}",
            mb.extras.work,
            specula_model::homo::forma::predict_work(subdiv)
        );
    }
    // Post-Form-Mend `homo_body` subdiv=2 predicts 87,360 triangles (> MAX_PART_TRIANGLES = 65,536)
    // and must be refused upfront by `would_grow` with `ErrorCode::Limit` before subdividing.
    let body_subdiv2_json = r##"{ "recipe": 1, "name": "hb_2", "lods": [], "parts": [{ "name": "body", "material": "skin", "shape": { "op": "homo_body", "sex": "male", "subdiv": 2 } }] }"##;
    let err_part = build(body_subdiv2_json, &BuildParams::new(&s)).expect_err("subdiv=2 homo_body exceeds MAX_PART_TRIANGLES upfront");
    assert_eq!(err_part.code, specula_model::ErrorCode::Limit, "expected Limit, got {err_part}");

    for subdiv in 0..=2u32 {
        let head_json = format!(
            r##"{{ "recipe": 1, "name": "hh_{subdiv}", "lods": [], "parts": [{{ "name": "head", "material": "skin", "shape": {{ "op": "homo_head", "sex": "female", "subdiv": {subdiv} }} }}] }}"##
        );
        let mh = build(&head_json, &BuildParams::new(&s)).expect("homo_head builds");
        head_work[subdiv as usize] = mh.extras.work;
        assert!(
            mh.extras.work >= specula_model::homo::caput::predict_work(subdiv),
            "homo_head subdiv={subdiv}: work={} < predicted {}",
            mh.extras.work,
            specula_model::homo::caput::predict_work(subdiv)
        );
    }
    assert!(body_work[0] < body_work[1], "homo_body work must grow with subdiv: {body_work:?}");
    assert!(head_work[0] < head_work[1] && head_work[1] < head_work[2], "homo_head work must grow with subdiv: {head_work:?}");

    // Stacking ten subdiv=1 homo_body parts (> MAX_MODEL_TRIANGLES = 229,376)
    // is refused upfront by `would_grow` with `ErrorCode::Limit`.
    let over_json = r##"{
      "recipe": 1,
      "name": "hb_over",
      "lods": [],
      "parts": [
        { "name": "b1", "material": "skin", "shape": { "op": "homo_body", "sex": "male", "subdiv": 1 } },
        { "name": "b2", "material": "skin", "shape": { "op": "homo_body", "sex": "male", "subdiv": 1 } },
        { "name": "b3", "material": "skin", "shape": { "op": "homo_body", "sex": "male", "subdiv": 1 } },
        { "name": "b4", "material": "skin", "shape": { "op": "homo_body", "sex": "male", "subdiv": 1 } },
        { "name": "b5", "material": "skin", "shape": { "op": "homo_body", "sex": "male", "subdiv": 1 } },
        { "name": "b6", "material": "skin", "shape": { "op": "homo_body", "sex": "male", "subdiv": 1 } },
        { "name": "b7", "material": "skin", "shape": { "op": "homo_body", "sex": "male", "subdiv": 1 } },
        { "name": "b8", "material": "skin", "shape": { "op": "homo_body", "sex": "male", "subdiv": 1 } },
        { "name": "b9", "material": "skin", "shape": { "op": "homo_body", "sex": "male", "subdiv": 1 } },
        { "name": "b10", "material": "skin", "shape": { "op": "homo_body", "sex": "male", "subdiv": 1 } }
      ]
    }"##;
    let err = build(over_json, &BuildParams::new(&s)).expect_err("10x subdiv=1 homo_body must refuse upfront");
    assert_eq!(err.code, specula_model::ErrorCode::Limit, "expected Limit, got {err}");
}
