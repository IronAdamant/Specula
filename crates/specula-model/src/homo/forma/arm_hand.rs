//! Arm, wrist, sculpted palm, opposed thumb, 4 fingers, and nail-plate builder orchestrator.

use super::*;

mod arm_segments;
mod digit_extrusion;
mod hero_digits;
mod standard_hand;
mod wrist_palm;

use arm_segments::build_arm_segments;
pub(super) use digit_extrusion::{
    emit_nail_plate_grid, extrude_octa_digit_direct, extrude_quad_tube, OctaRing,
};
use hero_digits::build_hero_thumb_and_fingers;
use standard_hand::build_standard_hand;
use wrist_palm::build_hero_wrist_and_palm;

#[allow(clippy::too_many_arguments)]
pub(super) fn build_arm_and_hand(
    mesh: &mut BodyQuadMesh,
    nails: &mut BodyQuadMesh,
    r0: &[usize],
    sk: &MorphedSkeleton,
    hand: &manus::Hand,
    subdiv: u32,
    bideltoid_rx: f64,
    biceps_r_raw: f64,
    forearm_r_raw: f64,
    wrist_r_raw: f64,
    palm_hw_raw: f64,
    chest_wall_rx: f64,
    y_chest: f64,
    y_axilla: f64,
    s_h: f64,
    skin_c: Rgba,
    hero_detail: bool,
    muscle: f64,
) -> HandFrame {
    let arm = build_arm_segments(
        mesh,
        r0,
        sk,
        subdiv,
        bideltoid_rx,
        biceps_r_raw,
        forearm_r_raw,
        wrist_r_raw,
        palm_hw_raw,
        chest_wall_rx,
        y_chest,
        y_axilla,
        s_h,
        skin_c,
        hero_detail,
        muscle,
    );
    if !hero_detail {
        build_standard_hand(mesh, &arm, sk, hand, palm_hw_raw, subdiv, skin_c);
        return compute_hand_frame_l(sk, hand, palm_hw_raw, subdiv);
    }
    let palm = build_hero_wrist_and_palm(mesh, &arm, sk, hand, palm_hw_raw, skin_c);
    build_hero_thumb_and_fingers(mesh, nails, &arm, &palm, sk, hand, subdiv, skin_c);
    compute_hand_frame_l(sk, hand, palm_hw_raw, subdiv)
}
