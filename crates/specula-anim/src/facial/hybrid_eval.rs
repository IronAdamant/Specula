#![forbid(unsafe_code)]
//! Canonical single-source CPU/GPU hybrid facial rig evaluator, bone ownership classification,
//! physiological jaw-opening law, and signed-cofactor normal transform (`DISC-A6`, `DISC-A7`).
//!
//! Shared identically by live Vulkan GPU morph/skinning (`specula::facial_deform`, `models.rs`),
//! CPU caliper measurement (`specula::sight_measure`), and CPU pose-snapshot sight passes
//! (`specula_sight::geom`) so morphed facial meshes never double-apply soft helper bones,
//! `"tongue"` remains articulated on merged meshes, and jaw opening follows one law everywhere.

use specula_model::morph::FACS_MORPH_NAMES;

use super::au::{Au, AuState};
use super::blendshape::{
    idx as bs_idx, solve_blendshape_weights, BlendshapeWeights, ATOMIC_SHAPES, CORRECTIVE_SHAPES,
    FACIAL_ATOMIC_COUNT,
};

/// Wave 4 spherical eyelid bone activation (`DISC-A6`, `DISC-A8`).
///
/// Primary blink rotates `eyelid_l/r` (`eyelid_upper_l/r`) and `eyelid_lo_l/r` (`eyelid_lower_l/r`)
/// on spherical arcs concentric with `HeadLandmarks.eye_center_l/r`, while `eyeBlinkL/R` morph
/// deltas apply only the residual spherical-to-kiss margin seal and normalized `[0, 1]` canthus fold.
pub const SPHERICAL_EYELID_BONES_ACTIVE: bool = true;

/// Single canonical maximum physiological jaw opening angle in degrees (`0.0..=28.8°`).
pub const MAX_JAW_OPEN_DEG: f32 = 28.8;

/// Core head-parented soft facial skin helper bones (always owned by `BlendshapeLibrary` on
/// morphed facial submeshes while remaining active on unmorphed rigid/card follower submeshes).
pub const HEAD_SOFT_FACIAL_BONES_CORE: [&str; 13] = [
    "brow_l",
    "brow_r",
    "brow_in_l",
    "brow_in_r",
    "brow_out_l",
    "brow_out_r",
    "cheek_l",
    "cheek_r",
    "nose_l",
    "nose_r",
    "mouth_l",
    "mouth_r",
    "lip_up",
];

/// Eyelid arc bones (both 29/41-bone rig names and anatomical aliases), gated by
/// [`SPHERICAL_EYELID_BONES_ACTIVE`].
pub const EYELID_FACIAL_BONES: [&str; 8] = [
    "eyelid_l",
    "eyelid_r",
    "eyelid_lo_l",
    "eyelid_lo_r",
    "eyelid_upper_l",
    "eyelid_upper_r",
    "eyelid_lower_l",
    "eyelid_lower_r",
];

/// Effective Wave 2/3 head-folded soft facial bones on morphed 79-target facial skin submeshes.
pub const HEAD_SOFT_FACIAL_BONES: [&str; 17] = [
    "eyelid_l",
    "eyelid_r",
    "eyelid_lo_l",
    "eyelid_lo_r",
    "brow_l",
    "brow_r",
    "brow_in_l",
    "brow_in_r",
    "brow_out_l",
    "brow_out_r",
    "cheek_l",
    "cheek_r",
    "nose_l",
    "nose_r",
    "mouth_l",
    "mouth_r",
    "lip_up",
];

/// Jaw-parented soft facial skin helper bones folded onto `"jaw"` on morphed facial submeshes.
///
/// `"tongue"` is intentionally EXCLUDED: `"tongue"` is an articulated oral-interior primary bone
/// with zero facial skin morph deltas; folding it onto `"jaw"` killed dynamic shout elevation.
pub const JAW_SOFT_FACIAL_BONES: [&str; 2] = ["lip_lo", "chin"];

/// Parent rigid bone onto which a soft facial helper bone folds on morphed facial submeshes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoftFacialFoldTarget {
    Head,
    Jaw,
}

/// Returns `true` for articulated primary facial bones that are NEVER folded onto `"head"`/`"jaw"`.
#[inline]
pub fn is_articulated_primary_facial_bone(name: &str) -> bool {
    matches!(name, "head" | "jaw" | "tongue" | "eye_l" | "eye_r")
        || (SPHERICAL_EYELID_BONES_ACTIVE && EYELID_FACIAL_BONES.contains(&name))
}

/// Classifies whether `name` is a soft facial skin helper bone that folds onto `"head"` or `"jaw"`
/// on submeshes driven by facial blendshapes.
#[inline]
pub fn classify_soft_facial_bone(name: &str) -> Option<SoftFacialFoldTarget> {
    if is_articulated_primary_facial_bone(name) {
        return None;
    }
    if HEAD_SOFT_FACIAL_BONES_CORE.contains(&name)
        || (!SPHERICAL_EYELID_BONES_ACTIVE && EYELID_FACIAL_BONES.contains(&name))
    {
        return Some(SoftFacialFoldTarget::Head);
    }
    if JAW_SOFT_FACIAL_BONES.contains(&name) {
        return Some(SoftFacialFoldTarget::Jaw);
    }
    None
}

/// Builds a `0..256` joint-index remap folding soft facial helper bones onto `"head"` or `"jaw"`
/// (falling back to `"head"` if `"jaw"` is absent; all `None` if `"head"` is absent).
pub fn build_soft_facial_remap<S: AsRef<str>>(bone_names: &[S]) -> [Option<u8>; 256] {
    let mut remap = [None; 256];
    let Some(head_id) = bone_names
        .iter()
        .position(|n| n.as_ref() == "head")
        .and_then(|i| u8::try_from(i).ok())
    else {
        return remap;
    };
    let jaw_id = bone_names
        .iter()
        .position(|n| n.as_ref() == "jaw")
        .and_then(|i| u8::try_from(i).ok())
        .unwrap_or(head_id);
    for (i, name) in bone_names.iter().enumerate().take(256) {
        remap[i] = match classify_soft_facial_bone(name.as_ref()) {
            Some(SoftFacialFoldTarget::Head) => Some(head_id),
            Some(SoftFacialFoldTarget::Jaw) => Some(jaw_id),
            None => None,
        };
    }
    remap
}

/// Folds soft facial helper bone skinning/world matrices onto `"head"` / `"jaw"` when
/// `has_facial_morphs` is `true`, leaving `"tongue"`, `"jaw"`, `"eye_l/r"`, and all body/follower
/// matrices untouched. When `has_facial_morphs` is `false`, returns `matrices` unchanged.
pub fn fold_soft_facial_joint_matrices<S: AsRef<str>>(
    bone_names: &[S],
    matrices: &[[f32; 16]],
    has_facial_morphs: bool,
) -> Vec<[f32; 16]> {
    let mut out = matrices.to_vec();
    if !has_facial_morphs || out.is_empty() {
        return out;
    }
    let remap = build_soft_facial_remap(bone_names);
    for (i, slot) in out.iter_mut().enumerate().take(256) {
        if let Some(dst) = remap[i] {
            if let Some(&target_mat) = matrices.get(dst as usize) {
                *slot = target_mat;
            }
        }
    }
    out
}

/// Returns `true` when `name` identifies a facial blendshape target (canonical 56 facial ARKit/FACS
/// atomic names, glTF `*Left`/`*Right` facial aliases, 11 facial corrective names, or 8 legacy
/// `FACS_MORPH_NAMES`), excluding hand/body PSD targets.
pub fn is_facial_blendshape_name(name: &str) -> bool {
    if ATOMIC_SHAPES[..FACIAL_ATOMIC_COUNT].contains(&name) || FACS_MORPH_NAMES.contains(&name) {
        return true;
    }
    if CORRECTIVE_SHAPES[..11].iter().any(|r| r.name == name) {
        return true;
    }
    if let Some((prefix, side)) = name
        .strip_suffix("Left")
        .map(|p| (p, 'L'))
        .or_else(|| name.strip_suffix("Right").map(|p| (p, 'R')))
    {
        let mapped = format!("{prefix}{side}");
        return ATOMIC_SHAPES[..FACIAL_ATOMIC_COUNT].contains(&mapped.as_str());
    }
    false
}

/// Returns `true` when a mesh's morph target list carries facial blendshapes (`>= 20` targets or
/// any recognized ARKit / FACS facial target name).
pub fn has_facial_blendshape_targets<S: AsRef<str>>(target_names: &[S]) -> bool {
    target_names.len() >= 20 || target_names.iter().any(|n| is_facial_blendshape_name(n.as_ref()))
}

/// Canonical single physiological jaw-opening angle law in degrees (`0.0..=28.8°`).
#[inline]
pub fn au_jaw_deg(au: &AuState) -> f32 {
    (2.6 * au.mean(Au::Au25)
        + 16.5 * au.mean(Au::Au26)
        + 12.6 * au.mean(Au::Au27)
        + 1.2 * au.mean(Au::Au16)
        - 1.2 * au.mean(Au::Au24))
        .clamp(0.0, MAX_JAW_OPEN_DEG)
}

/// Maps an explicit jaw opening angle in degrees onto normalized `jawOpen` blendshape weight
/// `(deg / MAX_JAW_OPEN_DEG).clamp(0.0, 1.0)` (eliminating `deg / 24.0` `+20%` overdrive).
#[inline]
pub fn jaw_open_weight_from_deg(deg: f32) -> f32 {
    if deg.is_finite() {
        (deg / MAX_JAW_OPEN_DEG).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// Smooth C1 ramp mapping finger grip (`0..=1`) to thumb opposition web flexion (`0..=1`).
#[inline]
pub fn thumb_oppose_from_grip(grip: f32) -> f32 {
    let t = if grip.is_finite() { grip.clamp(0.0, 1.0) } else { 0.0 };
    t * t * (3.0 - 2.0 * t)
}

/// Writes evaluated 6-channel body PSD RBF weights into slots `60..66` of `bw`.
#[inline]
pub fn apply_body_psd_weights(bw: &mut BlendshapeWeights, body_psd: [f32; 6]) {
    const SLOTS: [usize; 6] = [
        bs_idx::WRIST_TWIST_PAD_L,
        bs_idx::WRIST_TWIST_PAD_R,
        bs_idx::SHOULDER_RAISE_PAD_L,
        bs_idx::SHOULDER_RAISE_PAD_R,
        bs_idx::HIP_FLEX_PAD_L,
        bs_idx::HIP_FLEX_PAD_R,
    ];
    for (slot, w) in SLOTS.into_iter().zip(body_psd) {
        if w.is_finite() && w > 0.0 {
            bw.atomic[slot] = w.clamp(0.0, 1.5);
        }
    }
}

/// Single-source hybrid blendshape weight evaluation shared by `FacialGpuSource::eval_weights`
/// and `GpuModels::snapshot_frame_poses`.
pub fn solve_hybrid_blendshape_weights(
    au: &AuState,
    grip_lr: [f32; 2],
    jaw_override_deg: Option<f32>,
    body_psd: [f32; 6],
) -> BlendshapeWeights {
    let thumb_lr = [thumb_oppose_from_grip(grip_lr[0]), thumb_oppose_from_grip(grip_lr[1])];
    let mut bw = solve_blendshape_weights(au, grip_lr, thumb_lr);
    apply_body_psd_weights(&mut bw, body_psd);
    if let Some(deg) = jaw_override_deg.filter(|v| v.is_finite() && *v > 0.0) {
        let jw = jaw_open_weight_from_deg(deg);
        if jw > bw.atomic[bs_idx::JAW_OPEN] {
            bw.atomic[bs_idx::JAW_OPEN] = jw;
            for (i, r) in CORRECTIVE_SHAPES.iter().enumerate() {
                bw.corrective[i] = r.evaluate(&bw.atomic);
            }
        }
    }
    bw
}

/// Transforms a surface normal `n` by the signed cofactor matrix of `3x3` column-major `cols`:
/// `normalize(sign(det(M)) * cof(M) * n)` (reflection-safe under negative-determinant transforms).
#[inline]
pub fn transform_normal_cofactor(cols: [[f32; 3]; 3], n: [f32; 3]) -> [f32; 3] {
    let (c0, c1, c2) = (cols[0], cols[1], cols[2]);
    let cross = |a: [f32; 3], b: [f32; 3]| -> [f32; 3] {
        [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
    };
    let cof0 = cross(c1, c2);
    let cof1 = cross(c2, c0);
    let cof2 = cross(c0, c1);
    let det = c0[0] * cof0[0] + c0[1] * cof0[1] + c0[2] * cof0[2];
    let sign = if det < 0.0 { -1.0 } else { 1.0 };
    let nx = sign * (cof0[0] * n[0] + cof1[0] * n[1] + cof2[0] * n[2]);
    let ny = sign * (cof0[1] * n[0] + cof1[1] * n[1] + cof2[1] * n[2]);
    let nz = sign * (cof0[2] * n[0] + cof1[2] * n[1] + cof2[2] * n[2]);
    let len2 = nx * nx + ny * ny + nz * nz;
    if len2 > 1e-24 && len2.is_finite() {
        let inv = 1.0 / len2.sqrt();
        [nx * inv, ny * inv, nz * inv]
    } else {
        n
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tongue_is_articulated_and_soft_bones_fold_only_when_morphed() {
        assert!(!JAW_SOFT_FACIAL_BONES.contains(&"tongue"));
        assert!(is_articulated_primary_facial_bone("tongue"));
        assert_eq!(classify_soft_facial_bone("tongue"), None);
        assert_eq!(classify_soft_facial_bone("lip_lo"), Some(SoftFacialFoldTarget::Jaw));
        assert_eq!(classify_soft_facial_bone("chin"), Some(SoftFacialFoldTarget::Jaw));
        const { assert!(SPHERICAL_EYELID_BONES_ACTIVE); }
        assert!(is_articulated_primary_facial_bone("eyelid_l"));
        assert!(is_articulated_primary_facial_bone("eyelid_upper_r"));
        assert_eq!(classify_soft_facial_bone("eyelid_l"), None);
        assert_eq!(classify_soft_facial_bone("eyelid_upper_r"), None);

        let names = ["head", "jaw", "tongue", "lip_lo", "chin", "mouth_l", "eyelid_l"];
        let mat = |tag: f32| -> [f32; 16] {
            [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, tag, 0.0, 0.0, 1.0]
        };
        let raw: Vec<[f32; 16]> = (0..names.len()).map(|i| mat(i as f32)).collect();
        assert_eq!(fold_soft_facial_joint_matrices(&names, &raw, false), raw);

        let folded = fold_soft_facial_joint_matrices(&names, &raw, true);
        assert_eq!(folded[0], mat(0.0)); // head
        assert_eq!(folded[1], mat(1.0)); // jaw
        assert_eq!(folded[2], mat(2.0)); // tongue stays articulated!
        assert_eq!(folded[3], mat(1.0)); // lip_lo -> jaw
        assert_eq!(folded[4], mat(1.0)); // chin -> jaw
        assert_eq!(folded[5], mat(0.0)); // mouth_l -> head
        assert_eq!(folded[6], mat(6.0)); // eyelid_l stays articulated when SPHERICAL_EYELID_BONES_ACTIVE == true
    }

    #[test]
    fn canonical_jaw_law_and_signed_cofactor_reflection() {
        let mut st = AuState::zero();
        st.set(Au::Au27, 1.0);
        assert!((au_jaw_deg(&st) - 12.6).abs() < 1e-5);
        assert!((jaw_open_weight_from_deg(28.8) - 1.0).abs() < 1e-6);
        assert!((jaw_open_weight_from_deg(36.0) - 1.0).abs() < 1e-6);
        assert!((jaw_open_weight_from_deg(14.4) - 0.5).abs() < 1e-6);

        let mirror_x = [[-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        assert_eq!(transform_normal_cofactor(mirror_x, [1.0, 0.0, 0.0]), [-1.0, 0.0, 0.0]);
        assert_eq!(transform_normal_cofactor(mirror_x, [0.0, 1.0, 0.0]), [0.0, 1.0, 0.0]);
    }
}
