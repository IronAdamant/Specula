//! Unit tests for `homo::forma`: Catmull-Clark subdivision stencil parity, triangle count
//! prediction, 41-bone facial rig hierarchy, and 42-tag semantic loop provenance.

use super::*;
use specula_corpus::Body;

mod hand_and_topo_skin;
mod retopology_and_curvature;

#[test]
fn subdiv1_pos_at_is_bit_identical_to_subdivide_once() {
    let body = Body::typical(Sex::Male);
    let man = Homo::new(&body, &super::super::SHAPING);
    let style = BodyStyleOverrides::default();
    let raw_lm = HeadLandmarks::of_default(&man).unwrap();
    let hand = manus::Hand::of(&man).unwrap();
    let foot = pes::Foot::of(&man).unwrap();
    let sk = MorphedSkeleton::of(&man, &raw_lm, &style).unwrap();
    let lm = transform_landmarks(&raw_lm, sk.head, sk.neck, style.head_scale, style.trunk_scale);
    let open_head = caput::build_half_head_open(&lm, &style.head_style, true, false);
    let half = build_half_body(&man, &sk, &hand, &foot, &lm, &open_head, DEFAULT_SKIN_COLOR, 1, &style).unwrap();
    let (full, _) = half.mesh.mirror_x();
    let (inc_q, inc_n) = full.one_rings();
    let once = full.subdivide_once();
    for vid in 0..full.verts.len() {
        let got = full.subdiv1_pos_at(vid, &inc_q[vid], &inc_n[vid]);
        let want = once.verts[vid].pos;
        for k in 0..3 {
            assert_eq!(got[k].to_bits(), want[k].to_bits(), "forma vert {vid} axis {k}: got={:?} want={:?}", got, want);
        }
    }
}

#[test]
fn subdiv2_pos_at_matches_subdivide_two_across_full_cage() {
    let body = Body::typical(Sex::Female);
    let man = Homo::new(&body, &super::super::SHAPING);
    let style = BodyStyleOverrides::default();
    let raw_lm = HeadLandmarks::of_default(&man).unwrap();
    let hand = manus::Hand::of(&man).unwrap();
    let foot = pes::Foot::of(&man).unwrap();
    let sk = MorphedSkeleton::of(&man, &raw_lm, &style).unwrap();
    let lm = transform_landmarks(&raw_lm, sk.head, sk.neck, style.head_scale, style.trunk_scale);
    let open_head = caput::build_half_head_open(&lm, &style.head_style, true, false);
    let half = build_half_body(&man, &sk, &hand, &foot, &lm, &open_head, DEFAULT_SKIN_COLOR, 2, &style).unwrap();
    let (full, _) = half.mesh.mirror_x();
    let (inc_q, inc_n) = full.one_rings();
    let two = full.subdivide(2);
    for vid in 0..full.verts.len() {
        let got = full.subdiv2_pos_at(vid, &inc_q[vid], &inc_n[vid]);
        let want = two.verts[vid].pos;
        for k in 0..3 {
            assert!((got[k] - want[k]).abs() < 1e-14, "forma subdiv2 vert {vid} axis {k}: got={:?} want={:?}", got, want);
        }
    }
}

#[test]
fn predict_triangles_matches_actual_body_and_eyes() {
    let body = Body::typical(Sex::Male);
    let man = Homo::new(&body, &super::super::SHAPING);
    for subdiv in 0..=2u32 {
        let built = build(&man, subdiv).unwrap();
        assert_eq!(predict_triangles(subdiv, "body"), built.body.triangle_count(), "subdiv={subdiv} body");
        assert_eq!(predict_triangles(subdiv, "eyes"), built.eyes.triangle_count(), "subdiv={subdiv} eyes");
        assert_eq!(predict_triangles(subdiv, "whole"), built.body.triangle_count() + built.eyes.triangle_count(), "subdiv={subdiv} whole");
    }
}

#[test]
fn full_41_bone_facial_rig_preserves_19_and_29_and_weights_all_12_additive_bones() {
    let body = Body::typical(Sex::Female);
    let man = Homo::new(&body, &super::super::SHAPING);

    let b19 = build_styled(&man, 1, &BodyStyleOverrides::default()).unwrap();
    let b29 = build_styled(&man, 1, &BodyStyleOverrides::default().with_expressions(true)).unwrap();
    let b41 = build_styled(&man, 1, &BodyStyleOverrides::default().with_expressions_full(true)).unwrap();

    assert_eq!(b19.rig.bones.len(), BONE_COUNT);
    assert_eq!(b29.rig.bones.len(), EXPRESSION_BONE_COUNT);
    assert_eq!(b41.rig.bones.len(), FULL_EXPRESSION_BONE_COUNT);
    assert_eq!(rig_styled(&man, &BodyStyleOverrides::default().with_expressions_full(true), true).unwrap().bones.len(), 41);

    // Verify exact bone names and parenting on 19..41.
    for (i, &name) in EXPRESSION_BONE_NAMES.iter().enumerate() {
        assert_eq!(b29.rig.bones[19 + i].name, name);
        assert_eq!(b41.rig.bones[19 + i].name, name);
        assert_eq!(b41.rig.bones[19 + i].parent, Some(BONE_HEAD as usize));
    }
    for (i, &name) in FULL_EXPRESSION_BONE_NAMES.iter().enumerate() {
        let idx = 29 + i;
        assert_eq!(b41.rig.bones[idx].name, name);
        let want_parent = if idx >= BONE_LIP_LO as usize { BONE_JAW as usize } else { BONE_HEAD as usize };
        assert_eq!(b41.rig.bones[idx].parent, Some(want_parent), "parent of {name}");
    }

    // Verify all vertex weights sum to 255, zero root weight, and all 12 additive bones bind cleanly.
    let mut counts = [0usize; FULL_EXPRESSION_BONE_COUNT];
    for (j, w) in b41.body_joints.iter().zip(&b41.body_weights) {
        let sum: u32 = w.iter().map(|&x| u32::from(x)).sum();
        assert_eq!(sum, 255, "weights must sum to 255: {w:?}");
        for (&bi, &wi) in j.iter().zip(w) {
            if wi > 0 {
                assert_ne!(bi, 0, "root bone 0 must never receive skin weight");
                assert!((bi as usize) < FULL_EXPRESSION_BONE_COUNT);
                counts[bi as usize] += 1;
            }
        }
    }
    for idx in 29..FULL_EXPRESSION_BONE_COUNT {
        assert!(counts[idx] > 0, "additive facial bone {} ({}) received 0 bound verts", idx, b41.rig.bones[idx].name);
    }
    // Symmetric L/R binding counts on every paired facial bone.
    for &(l, r) in &[
        (BONE_BROW_L, BONE_BROW_R),
        (BONE_EYELID_L, BONE_EYELID_R),
        (BONE_CHEEK_L, BONE_CHEEK_R),
        (BONE_MOUTH_L, BONE_MOUTH_R),
        (BONE_BROW_IN_L, BONE_BROW_IN_R),
        (BONE_BROW_OUT_L, BONE_BROW_OUT_R),
        (BONE_EYELID_LO_L, BONE_EYELID_LO_R),
        (BONE_NOSE_L, BONE_NOSE_R),
    ] {
        assert_eq!(counts[l as usize], counts[r as usize], "asymmetric facial skin binding for bone {l}/{r}");
    }
}

#[test]
fn semantic_loop_provenance_covers_all_42_anatomical_tags_across_subdivision() {
    use std::collections::BTreeSet;
    let expected: [&str; 42] = [
        "face.mouth_upper_lip", "face.mouth_lower_lip", "face.mouth_commissure",
        "face.cheek_buccal", "face.nasolabial", "face.eyelid_upper", "face.eyelid_lower",
        "face.brow_ridge", "face.nose", "face.jaw_border", "face.chin", "face.forehead",
        "face.ear", "face.cranium", "face.neck",
        "hand.palm", "hand.thenar_web", "hand.thumb_mcp", "hand.thumb_ip", "hand.thumb_dist",
        "hand.index_pip", "hand.index_dip", "hand.middle_pip", "hand.middle_dip",
        "hand.ring_pip", "hand.ring_dip", "hand.little_pip", "hand.little_dip", "hand.nails",
        "torso.pectoral", "torso.abdomen", "torso.deltoid", "torso.trapezius",
        "torso.scapula", "torso.latissimus", "torso.lumbar", "torso.glute",
        "limb.upper_arm", "limb.forearm", "limb.thigh", "limb.calf", "limb.foot",
    ];
    let body = Body::typical(Sex::Male);
    let man = Homo::new(&body, &super::super::SHAPING);

    for subdiv in 0..=1u32 {
        let built = build(&man, subdiv).unwrap();
        assert_eq!(built.body_tri_loops.len(), built.body.triangle_count());
        assert!(
            built.body_tri_loops.iter().all(Option::is_some),
            "subdiv={subdiv}: every body triangle must carry a semantic loop tag"
        );
        let present: BTreeSet<&str> = built.body_tri_loops.iter().filter_map(|o| o.as_deref()).collect();
        for tag in expected {
            assert!(present.contains(tag), "subdiv={subdiv}: missing expected loop tag '{tag}'");
        }
        let mesh = built.finalize(75.0);
        mesh.validate().expect("finalized mesh with tri_loops validates");
        assert_eq!(mesh.tri_loops.len(), mesh.triangle_count());
    }

    // Verify selective head_detail refinement propagates loop tags cleanly with 100% coverage.
    let refined = build_styled(
        &man,
        1,
        &BodyStyleOverrides { head_detail: true, ..BodyStyleOverrides::default() },
    )
    .unwrap();
    assert_eq!(refined.body_tri_loops.len(), refined.body.triangle_count());
    assert!(refined.body_tri_loops.iter().all(Option::is_some));
}
