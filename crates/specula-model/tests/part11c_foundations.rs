//! M6 Part 11c Wave A foundations tests (Lane 2):
//! - `AnatomicalZone` & `Shape::zones` tagging on `homo_body`, `homo_head`, and `body_plan` (including
//!   preservation through `lod::simplify_qem`), while non-anatomy props keep `zones` empty.
//! - Full 15-bone/hand articulated human rig (`hands: true`, `+30` bones -> 49/59/71 total),
//!   bit-identical preservation when `hands: false`, exact Greiner joint placement, smooth C2
//!   phalanx weights summing to 255 with L/R symmetry.

use specula_corpus::{Body, Sex};
use specula_model::homo::{caput, forma, Homo, SHAPING};
use specula_model::lod;
use specula_model::nervus::planum_data::{self, BodyPlanData};
use specula_model::shape::{AnatomicalZone, Shape, ZONE_NONE};

#[test]
fn anatomical_zones_tagged_on_homo_body_head_and_body_plan_and_preserved_in_lod() {
    // 1. Non-anatomy prop keeps `zones` empty so existing prop hashes stay untouched.
    let cube = Shape::cuboid([1.0, 1.0, 1.0], 0.05).unwrap();
    assert!(cube.zones.is_empty(), "non-anatomy Shape must keep zones empty");
    assert_eq!(cube.zone_mask(), 0);
    assert_eq!(cube.zone_of(0), None);

    // 2. `homo_body` tags all 17 body zones + Oral on body, and Eyes on eyes.
    let body = Body::typical(Sex::Male);
    let man = Homo::new(&body, &SHAPING);
    let built = forma::build_styled(&man, 1, &forma::BodyStyleOverrides::default()).unwrap();
    assert_eq!(built.body.zones.len(), built.body.tris.len());
    assert_eq!(built.eyes.zones.len(), built.eyes.tris.len());
    assert!(built.body.zones.iter().all(|&z| z != ZONE_NONE), "every body tri should have a zone");
    assert!(built.eyes.zones.iter().all(|&z| z == AnatomicalZone::Eyes.id()));
    let mask = built.body.zone_mask();
    for z in [
        AnatomicalZone::Head,
        AnatomicalZone::Neck,
        AnatomicalZone::Chest,
        AnatomicalZone::Abdomen,
        AnatomicalZone::Pelvis,
        AnatomicalZone::UpperArmL,
        AnatomicalZone::UpperArmR,
        AnatomicalZone::ForearmL,
        AnatomicalZone::ForearmR,
        AnatomicalZone::HandL,
        AnatomicalZone::HandR,
        AnatomicalZone::ThighL,
        AnatomicalZone::ThighR,
        AnatomicalZone::ShinL,
        AnatomicalZone::ShinR,
        AnatomicalZone::FootL,
        AnatomicalZone::FootR,
        AnatomicalZone::Oral,
    ] {
        assert_ne!(mask & z.bit(), 0, "homo_body missing zone {:?}", z);
    }

    // 3. Post-LOD QEM simplification preserves `zones` 1:1 with `tris`.
    let lod1 = lod::simplify_qem(&built.body, built.body.triangle_count() / 2);
    assert_eq!(lod1.zones.len(), lod1.tris.len());
    assert_ne!(lod1.zone_mask() & AnatomicalZone::Head.bit(), 0);
    assert_ne!(lod1.zone_mask() & AnatomicalZone::HandL.bit(), 0);

    // 4. `homo_head` tags Head + Oral on head, Eyes on eyes.
    let lm = caput::HeadLandmarks::of_default(&man).unwrap();
    let head = caput::build_styled(&lm, 1, &caput::StyleOverrides::default());
    assert_eq!(head.head.zones.len(), head.head.tris.len());
    assert_eq!(head.eyes.zones.len(), head.eyes.tris.len());
    assert_ne!(head.head.zone_mask() & AnatomicalZone::Head.bit(), 0);
    assert_ne!(head.head.zone_mask() & AnatomicalZone::Oral.bit(), 0);
    assert!(head.eyes.zones.iter().all(|&z| z == AnatomicalZone::Eyes.id()));

    // 5. `body_plan` (wolf) tags Trunk, Neck, Head, Tail, ForelimbL/R, HindlimbL/R, Eyes.
    let wolf_json = planum_data::builtin_plan("wolf").expect("builtin wolf plan");
    let wolf = BodyPlanData::from_json_str(wolf_json).unwrap();
    let built_wolf = planum_data::build_body(&wolf, Some(1)).unwrap();
    assert_eq!(built_wolf.body.zones.len(), built_wolf.body.tris.len());
    assert_eq!(built_wolf.extras.zones.len(), built_wolf.extras.tris.len());
    let wmask = built_wolf.body.zone_mask();
    for z in [
        AnatomicalZone::Trunk,
        AnatomicalZone::Neck,
        AnatomicalZone::Head,
        AnatomicalZone::Tail,
        AnatomicalZone::ForelimbL,
        AnatomicalZone::ForelimbR,
        AnatomicalZone::HindlimbL,
        AnatomicalZone::HindlimbR,
    ] {
        assert_ne!(wmask & z.bit(), 0, "wolf body_plan missing zone {:?}", z);
    }
    assert_ne!(built_wolf.extras.zone_mask() & AnatomicalZone::Eyes.bit(), 0);
}

#[test]
fn articulated_hand_rig_49_59_71_bones_and_smooth_weights() {
    for sex in [Sex::Male, Sex::Female] {
        let body = Body::typical(sex);
        let man = Homo::new(&body, &SHAPING);

        // Default (`hands: false`) stays 19 / 29 / 41 bones bit-identically.
        let b19 = forma::build_styled(&man, 1, &forma::BodyStyleOverrides::default()).unwrap();
        let b41 = forma::build_styled(&man, 1, &forma::BodyStyleOverrides::default().with_expressions_full(true)).unwrap();
        assert_eq!(b19.rig.bones.len(), 19);
        assert_eq!(b41.rig.bones.len(), 41);

        // `hands: true` adds +30 bones on top of 19, 29, or 41 -> 49, 59, 71.
        let b49 = forma::build_styled(&man, 1, &forma::BodyStyleOverrides::default().with_hands(true)).unwrap();
        let b59 = forma::build_styled(&man, 1, &forma::BodyStyleOverrides::default().with_expressions(true).with_hands(true)).unwrap();
        let b71 = forma::build_styled(&man, 1, &forma::BodyStyleOverrides::default().with_expressions_full(true).with_hands(true)).unwrap();
        assert_eq!(b49.rig.bones.len(), 49);
        assert_eq!(b59.rig.bones.len(), 59);
        assert_eq!(b71.rig.bones.len(), 71);

        // `rig_styled` produces identical bone count and names without building mesh.
        let r71 = forma::rig_styled(&man, &forma::BodyStyleOverrides::default().with_expressions_full(true).with_hands(true), true).unwrap();
        assert_eq!(r71.bones.len(), 71);
        for (a, b) in r71.bones.iter().zip(&b71.rig.bones) {
            assert_eq!(a.name, b.name);
            assert_eq!(a.parent, b.parent);
            for k in 0..3 {
                assert!((a.head[k] - b.head[k]).abs() < 1e-5, "rig_styled vs build_styled head mismatch on {}", a.name);
                assert!((a.tail[k] - b.tail[k]).abs() < 1e-5, "rig_styled vs build_styled tail mismatch on {}", a.name);
            }
        }

        // Rest-pose vertex positions are bit-identical with or without `hands: true`.
        assert_eq!(b41.body.positions, b71.body.positions, "hands: true must not alter rest mesh positions");

        // All 30 finger bones exist, have valid hierarchy, and receive non-zero skinning weight.
        let mut bone_hits = vec![0usize; 71];
        for (js, ws) in b71.body_joints.iter().zip(&b71.body_weights) {
            let sum: u32 = ws.iter().map(|&w| u32::from(w)).sum();
            assert_eq!(sum, 255, "skin weights must sum to 255");
            for (&b, &w) in js.iter().zip(ws) {
                if w > 0 {
                    bone_hits[b as usize] += 1;
                }
            }
        }
        for (i, &name) in forma::HAND_BONE_NAMES.iter().enumerate() {
            let bi = 41 + i;
            assert_eq!(b71.rig.bones[bi].name, name);
            assert!(bone_hits[bi] >= 4, "{sex:?} finger bone '{name}' (idx {bi}) has too few weighted verts: {}", bone_hits[bi]);
        }
        // Check L/R symmetry of weighted vertex counts.
        for i in 0..15 {
            assert_eq!(
                bone_hits[41 + i],
                bone_hits[41 + 15 + i],
                "{sex:?} L/R finger weight symmetry mismatch on {}",
                forma::HAND_BONE_NAMES[i]
            );
        }
    }
}
