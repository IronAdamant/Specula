//! Landmark-to-landmark IK interaction contracts and deterministic multi-actor solver
//! (`docs/design/LIVING_CHARACTERS_FOUNDATIONS.md` §4, Pillar 7).
//!
//! Pure, deterministic, `#![forbid(unsafe_code)]`, `SIMULATION`-clean (`BTreeMap`/`BTreeSet` and
//! `specula_core::dmath` only — zero `HashMap`, zero platform libm, zero threads/clocks).
//!
//! # Unified post-pose evaluation order (per actor, per pass)
//! 0. [`SocketBind`] (`parent_socket`): attach entity root to target entity's posed [`ModelLandmark`].
//! 1. Base pose from `GraphPlayer` / clip evaluation.
//! 2. [`InteractionContract::Mount`]: pelvis seat placement (with `bounce_damping`) + 2-bone leg/stirrup IK.
//! 3. [`InteractionContract::Grip`] (and `Mount` reins): oriented 2-bone arm IK + analytic 15-bone
//!    finger & opposed-thumb curl solver around `grip_radius_m`.
//! 4. [`FacialController`]: FACS expressions, truthfulness/deception tells, blinks, speech `lip_flap`.
//! 5. Unified [`InteractionContract::Gaze`] (LAST before secondary chains): world-up stabilized
//!    `chest -> neck -> head` (zero roll drift) + per-eye independent vergence clamped `±25°` yaw /
//!    `±18°` pitch + coupled upper/lower eyelid follow.
//! 6. Optional [`SecondaryChainSolver`] hook (hair, capes, 2-endpoint reins).
//!
//! # Multi-actor ordering & cycles
//! Dependency edges (`mount -> saddle -> rider -> held_prop`, `target -> observer`) are sorted by
//! Kahn's topological sort breaking ties strictly by ascending `Entity::id`. Any remaining cycle
//! (such as mutual eye contact `A <-> B`) runs Pass 0 from base poses followed by 2 fixed
//! deterministic refinement passes in ascending `Entity::id` order.

use std::collections::{BTreeMap, BTreeSet};

use specula_core::dmath;
use specula_core::hash::StableHasher;
use specula_core::Json;
use specula_model::ModelLandmark;

use crate::facial::FacialController;
use crate::ik::{self, Chain};
use crate::math::{
    compose, euler_of, inverse, math3, qangle_deg, qarc, qaxis_rad, qconj, qeuler, qframe,
    qfrom_cols, qmul, qnlerp, qnorm, qrot, rotation_of, Affine, Transform, Q, QID, V3,
};
use crate::secondary::{SecondaryChainSolver, WindField};
use crate::skeleton::{Pose, Skeleton};

/// Maximum interaction contracts allowed on a single entity.
pub const MAX_ENTITY_INTERACTIONS: usize = 8;
/// Maximum byte length of a landmark/socket name (matches `specula-model`).
pub const MAX_LANDMARK_NAME: usize = 64;
/// Maximum eyeball yaw deflection (degrees) per eye.
pub const MAX_EYE_YAW_DEG: f32 = 25.0;
/// Maximum eyeball pitch deflection (degrees) per eye.
pub const MAX_EYE_PITCH_DEG: f32 = 18.0;
/// Fixed deterministic refinement passes run after Pass 0 for dependency cycles (e.g. mutual gaze).
pub const CYCLE_REFINEMENT_PASSES: usize = 2;

const DIGIT_NAMES: [&str; 5] = ["thumb", "index", "middle", "ring", "pinky"];
const DEFAULT_GRIP_RADIUS_M: f32 = 0.018;
const DEFAULT_REIN_RADIUS_M: f32 = 0.012;
const DEFAULT_EYE_RADIUS_M: f32 = 0.012;

/// Whether `s` is a valid dotted landmark/socket name (`1..=64` ASCII chars).
pub fn is_valid_landmark_name(s: &str) -> bool {
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == '_')
        && s.len() <= MAX_LANDMARK_NAME
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
}

#[inline]
fn canon_f32(v: f32) -> f32 {
    if v == 0.0 {
        0.0
    } else {
        v
    }
}

#[inline]
fn unit_or(v: V3, fallback: V3) -> V3 {
    let l = math3::length(v);
    if l.is_finite() && l > 1e-6 {
        math3::scale(v, 1.0 / l)
    } else {
        fallback
    }
}

/// Orthonormal right-handed `[right, up, forward]` basis from `forward` and `up_hint`.
fn ortho_frame(forward: V3, up_hint: V3) -> [V3; 3] {
    let fwd = unit_or(forward, [0.0, 0.0, 1.0]);
    let mut up_ref = unit_or(up_hint, [0.0, 1.0, 0.0]);
    if math3::dot(up_ref, fwd).abs() > 0.995 {
        up_ref = if fwd[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [0.0, 0.0, 1.0] };
    }
    let right = unit_or(math3::cross(up_ref, fwd), [1.0, 0.0, 0.0]);
    let up = unit_or(math3::cross(fwd, right), [0.0, 1.0, 0.0]);
    [right, up, fwd]
}

fn avg_scale(xf: &Affine) -> f32 {
    ((math3::length(xf.cols[0]) + math3::length(xf.cols[1]) + math3::length(xf.cols[2])) / 3.0)
        .clamp(1e-4, 1e4)
}

fn json_v3(v: V3) -> Json {
    Json::arr([Json::from(f64::from(v[0])), Json::from(f64::from(v[1])), Json::from(f64::from(v[2]))])
}

fn parse_v3(v: &Json, field: &str, max_abs: f32) -> Result<V3, String> {
    let a = v
        .as_array()
        .filter(|a| a.len() == 3)
        .ok_or_else(|| format!("'{field}' must be [x, y, z]"))?;
    let mut out = [0.0f32; 3];
    for i in 0..3 {
        let x = a[i]
            .as_f64()
            .ok_or_else(|| format!("'{field}[{i}]' must be a number"))? as f32;
        if !x.is_finite() || x.abs() > max_abs {
            return Err(format!("'{field}[{i}]' must be finite within ±{max_abs}"));
        }
        out[i] = canon_f32(x);
    }
    Ok(out)
}

// ---------------------------------------------------------------------------------------------
// Scene truth data types (`Entity::parent_socket` and `Entity::interactions`)

/// Attaches an entity's root frame deterministically to a named [`ModelLandmark`] on `target_entity`.
#[derive(Clone, Debug, PartialEq)]
pub struct SocketBind {
    pub target_entity: u64,
    pub landmark: String,
    pub offset_pos: [f32; 3],
    pub offset_rot_deg: [f32; 3],
}

impl SocketBind {
    pub fn check(&self) -> Result<(), String> {
        if self.target_entity == 0 {
            return Err("'parent_socket.target_entity' must be a valid entity id (>= 1)".into());
        }
        if !is_valid_landmark_name(&self.landmark) {
            return Err(format!(
                "'parent_socket.landmark' must be a valid landmark name (1..={MAX_LANDMARK_NAME} chars)"
            ));
        }
        if !self.offset_pos.iter().all(|v| v.is_finite() && v.abs() <= 1.0e4) {
            return Err("'parent_socket.offset_pos' components must be finite within ±10000 m".into());
        }
        if !self.offset_rot_deg.iter().all(|v| v.is_finite() && v.abs() <= 3600.0) {
            return Err("'parent_socket.offset_rot_deg' components must be finite degrees".into());
        }
        Ok(())
    }

    pub fn to_json(&self) -> Json {
        let mut f = vec![
            ("target_entity", Json::from(self.target_entity)),
            ("landmark", Json::from(self.landmark.as_str())),
        ];
        if self.offset_pos != [0.0; 3] {
            f.push(("offset_pos", json_v3(self.offset_pos)));
        }
        if self.offset_rot_deg != [0.0; 3] {
            f.push(("offset_rot_deg", json_v3(self.offset_rot_deg)));
        }
        Json::obj(f)
    }

    pub fn from_json(v: &Json) -> Result<Self, String> {
        let obj = v
            .as_object()
            .ok_or("'parent_socket' must be an object {target_entity, landmark, offset_pos?, offset_rot_deg?}")?;
        for (k, _) in obj {
            if !matches!(k.as_str(), "target_entity" | "landmark" | "offset_pos" | "offset_rot_deg") {
                return Err(format!(
                    "'parent_socket.{k}' is not a valid field (target_entity, landmark, offset_pos, offset_rot_deg)"
                ));
            }
        }
        let target_entity = v
            .get("target_entity")
            .and_then(Json::as_u64)
            .ok_or("'parent_socket.target_entity' must be a positive entity id")?;
        let landmark = v
            .get("landmark")
            .and_then(Json::as_str)
            .ok_or("'parent_socket.landmark' must be a landmark name string")?
            .to_owned();
        let offset_pos = match v.get("offset_pos") {
            None | Some(Json::Null) => [0.0; 3],
            Some(p) => parse_v3(p, "parent_socket.offset_pos", 1.0e4)?,
        };
        let offset_rot_deg = match v.get("offset_rot_deg") {
            None | Some(Json::Null) => [0.0; 3],
            Some(r) => parse_v3(r, "parent_socket.offset_rot_deg", 3600.0)?,
        };
        let bind = Self { target_entity, landmark, offset_pos, offset_rot_deg };
        bind.check()?;
        Ok(bind)
    }

    pub fn hash_into(&self, h: &mut StableHasher) {
        h.write_u64(self.target_entity);
        h.write_str(&self.landmark);
        for v in self.offset_pos {
            h.write_f32(canon_f32(v));
        }
        for v in self.offset_rot_deg {
            h.write_f32(canon_f32(v));
        }
    }
}

/// Which hand executes a [`InteractionContract::Grip`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum HandSide {
    Left,
    Right,
}

impl HandSide {
    pub fn name(self) -> &'static str {
        match self {
            HandSide::Left => "left",
            HandSide::Right => "right",
        }
    }

    pub fn suffix(self) -> &'static str {
        match self {
            HandSide::Left => "l",
            HandSide::Right => "r",
        }
    }

    pub fn sign(self) -> f32 {
        match self {
            HandSide::Left => 1.0,
            HandSide::Right => -1.0,
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "left" | "l" => Some(HandSide::Left),
            "right" | "r" => Some(HandSide::Right),
            _ => None,
        }
    }
}

/// Finger posture style for [`InteractionContract::Grip`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum GripKind {
    Power,
    Pinch,
    Rein,
    Flat,
}

impl GripKind {
    pub fn name(self) -> &'static str {
        match self {
            GripKind::Power => "power",
            GripKind::Pinch => "pinch",
            GripKind::Rein => "rein",
            GripKind::Flat => "flat",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "power" => Some(GripKind::Power),
            "pinch" => Some(GripKind::Pinch),
            "rein" => Some(GripKind::Rein),
            "flat" => Some(GripKind::Flat),
            _ => None,
        }
    }
}

/// One declared landmark-to-landmark IK interaction on an entity.
#[derive(Clone, Debug, PartialEq)]
pub enum InteractionContract {
    Gaze {
        target_entity: u64,
        target_landmark: String,
        weight: f32,
        head_share: f32,
        max_head_deg: f32,
        eye_vergence: bool,
    },
    Grip {
        hand: HandSide,
        target_entity: u64,
        target_landmark: String,
        grip_kind: GripKind,
        grip_radius_m: f32,
        thumb_oppose: bool,
        pole_hint: Option<[f32; 3]>,
    },
    Mount {
        mount_entity: u64,
        seat_landmark: String,
        stirrup_l: Option<String>,
        stirrup_r: Option<String>,
        rein_l: Option<String>,
        rein_r: Option<String>,
        bounce_damping: f32,
    },
}

impl InteractionContract {
    pub fn kind_name(&self) -> &'static str {
        match self {
            InteractionContract::Gaze { .. } => "gaze",
            InteractionContract::Grip { .. } => "grip",
            InteractionContract::Mount { .. } => "mount",
        }
    }

    /// Entity id this contract depends on.
    pub fn target_entity_id(&self) -> u64 {
        match self {
            InteractionContract::Gaze { target_entity, .. }
            | InteractionContract::Grip { target_entity, .. } => *target_entity,
            InteractionContract::Mount { mount_entity, .. } => *mount_entity,
        }
    }

    pub fn check(&self) -> Result<(), String> {
        match self {
            InteractionContract::Gaze {
                target_entity,
                target_landmark,
                weight,
                head_share,
                max_head_deg,
                ..
            } => {
                if *target_entity == 0 {
                    return Err("'gaze.target_entity' must be a valid entity id (>= 1)".into());
                }
                if !is_valid_landmark_name(target_landmark) {
                    return Err(format!(
                        "'gaze.target_landmark' must be a valid landmark name (1..={MAX_LANDMARK_NAME} chars)"
                    ));
                }
                if !(weight.is_finite() && (0.0..=1.0).contains(weight)) {
                    return Err("'gaze.weight' must be in 0..=1".into());
                }
                if !(head_share.is_finite() && (0.0..=1.0).contains(head_share)) {
                    return Err("'gaze.head_share' must be in 0..=1".into());
                }
                if !(max_head_deg.is_finite() && (0.0..=90.0).contains(max_head_deg)) {
                    return Err("'gaze.max_head_deg' must be in 0..=90".into());
                }
                Ok(())
            }
            InteractionContract::Grip {
                target_entity,
                target_landmark,
                grip_radius_m,
                pole_hint,
                ..
            } => {
                if *target_entity == 0 {
                    return Err("'grip.target_entity' must be a valid entity id (>= 1)".into());
                }
                if !is_valid_landmark_name(target_landmark) {
                    return Err(format!(
                        "'grip.target_landmark' must be a valid landmark name (1..={MAX_LANDMARK_NAME} chars)"
                    ));
                }
                if !(grip_radius_m.is_finite() && (0.0..=0.25).contains(grip_radius_m)) {
                    return Err("'grip.grip_radius_m' must be in 0..=0.25 m".into());
                }
                if let Some(p) = pole_hint {
                    if !p.iter().all(|v| v.is_finite() && v.abs() <= 1.0e4) || math3::length(*p) < 1e-5 {
                        return Err("'grip.pole_hint' must be a finite non-zero [x, y, z] vector".into());
                    }
                }
                Ok(())
            }
            InteractionContract::Mount {
                mount_entity,
                seat_landmark,
                stirrup_l,
                stirrup_r,
                rein_l,
                rein_r,
                bounce_damping,
            } => {
                if *mount_entity == 0 {
                    return Err("'mount.mount_entity' must be a valid entity id (>= 1)".into());
                }
                if !is_valid_landmark_name(seat_landmark) {
                    return Err(format!(
                        "'mount.seat_landmark' must be a valid landmark name (1..={MAX_LANDMARK_NAME} chars)"
                    ));
                }
                for (field, opt) in [
                    ("mount.stirrup_l", stirrup_l),
                    ("mount.stirrup_r", stirrup_r),
                    ("mount.rein_l", rein_l),
                    ("mount.rein_r", rein_r),
                ] {
                    if let Some(lm) = opt {
                        if !is_valid_landmark_name(lm) {
                            return Err(format!(
                                "'{field}' must be a valid landmark name (1..={MAX_LANDMARK_NAME} chars)"
                            ));
                        }
                    }
                }
                if !(bounce_damping.is_finite() && (0.0..=1.0).contains(bounce_damping)) {
                    return Err("'mount.bounce_damping' must be in 0..=1".into());
                }
                Ok(())
            }
        }
    }

    pub fn to_json(&self) -> Json {
        match self {
            InteractionContract::Gaze {
                target_entity,
                target_landmark,
                weight,
                head_share,
                max_head_deg,
                eye_vergence,
            } => Json::obj([
                ("kind", Json::from("gaze")),
                ("target_entity", Json::from(*target_entity)),
                ("target_landmark", Json::from(target_landmark.as_str())),
                ("weight", Json::from(f64::from(*weight))),
                ("head_share", Json::from(f64::from(*head_share))),
                ("max_head_deg", Json::from(f64::from(*max_head_deg))),
                ("eye_vergence", Json::from(*eye_vergence)),
            ]),
            InteractionContract::Grip {
                hand,
                target_entity,
                target_landmark,
                grip_kind,
                grip_radius_m,
                thumb_oppose,
                pole_hint,
            } => {
                let mut f = vec![
                    ("kind", Json::from("grip")),
                    ("hand", Json::from(hand.name())),
                    ("target_entity", Json::from(*target_entity)),
                    ("target_landmark", Json::from(target_landmark.as_str())),
                    ("grip_kind", Json::from(grip_kind.name())),
                    ("grip_radius_m", Json::from(f64::from(*grip_radius_m))),
                    ("thumb_oppose", Json::from(*thumb_oppose)),
                ];
                if let Some(p) = pole_hint {
                    f.push(("pole_hint", json_v3(*p)));
                }
                Json::obj(f)
            }
            InteractionContract::Mount {
                mount_entity,
                seat_landmark,
                stirrup_l,
                stirrup_r,
                rein_l,
                rein_r,
                bounce_damping,
            } => {
                let mut f = vec![
                    ("kind", Json::from("mount")),
                    ("mount_entity", Json::from(*mount_entity)),
                    ("seat_landmark", Json::from(seat_landmark.as_str())),
                    ("bounce_damping", Json::from(f64::from(*bounce_damping))),
                ];
                if let Some(s) = stirrup_l {
                    f.push(("stirrup_l", Json::from(s.as_str())));
                }
                if let Some(s) = stirrup_r {
                    f.push(("stirrup_r", Json::from(s.as_str())));
                }
                if let Some(s) = rein_l {
                    f.push(("rein_l", Json::from(s.as_str())));
                }
                if let Some(s) = rein_r {
                    f.push(("rein_r", Json::from(s.as_str())));
                }
                Json::obj(f)
            }
        }
    }

    pub fn from_json(v: &Json) -> Result<Self, String> {
        let obj = v.as_object().ok_or("interaction contract must be an object with 'kind'")?;
        let kind = v
            .get("kind")
            .and_then(Json::as_str)
            .ok_or("interaction contract requires 'kind' (gaze, grip or mount)")?;
        let opt_num = |key: &str, default: f32| -> Result<f32, String> {
            match v.get(key) {
                None | Some(Json::Null) => Ok(default),
                Some(x) => x
                    .as_f64()
                    .map(|n| canon_f32(n as f32))
                    .ok_or_else(|| format!("'{kind}.{key}' must be a number")),
            }
        };
        let opt_bool = |key: &str, default: bool| -> Result<bool, String> {
            match v.get(key) {
                None | Some(Json::Null) => Ok(default),
                Some(Json::Bool(b)) => Ok(*b),
                Some(_) => Err(format!("'{kind}.{key}' must be true or false")),
            }
        };
        let opt_str = |key: &str| -> Result<Option<String>, String> {
            match v.get(key) {
                None | Some(Json::Null) => Ok(None),
                Some(Json::Str(s)) => Ok(Some(s.clone())),
                Some(_) => Err(format!("'{kind}.{key}' must be a string")),
            }
        };
        let c = match kind {
            "gaze" => {
                for (k, _) in obj {
                    if !matches!(
                        k.as_str(),
                        "kind" | "target_entity" | "target_landmark" | "weight" | "head_share" | "max_head_deg" | "eye_vergence"
                    ) {
                        return Err(format!("'gaze.{k}' is not a gaze field"));
                    }
                }
                let target_entity = v
                    .get("target_entity")
                    .and_then(Json::as_u64)
                    .ok_or("'gaze.target_entity' must be a positive entity id")?;
                let target_landmark = opt_str("target_landmark")?.unwrap_or_else(|| "head.eyes_mid".into());
                InteractionContract::Gaze {
                    target_entity,
                    target_landmark,
                    weight: opt_num("weight", 1.0)?,
                    head_share: opt_num("head_share", 0.65)?,
                    max_head_deg: opt_num("max_head_deg", 65.0)?,
                    eye_vergence: opt_bool("eye_vergence", true)?,
                }
            }
            "grip" => {
                for (k, _) in obj {
                    if !matches!(
                        k.as_str(),
                        "kind" | "hand" | "target_entity" | "target_landmark" | "grip_kind" | "grip_radius_m" | "thumb_oppose" | "pole_hint"
                    ) {
                        return Err(format!("'grip.{k}' is not a grip field"));
                    }
                }
                let hand = v
                    .get("hand")
                    .and_then(Json::as_str)
                    .and_then(HandSide::parse)
                    .ok_or("'grip.hand' must be 'left' or 'right'")?;
                let target_entity = v
                    .get("target_entity")
                    .and_then(Json::as_u64)
                    .ok_or("'grip.target_entity' must be a positive entity id")?;
                let target_landmark = opt_str("target_landmark")?
                    .ok_or("'grip.target_landmark' is required")?;
                let grip_kind = match opt_str("grip_kind")? {
                    None => GripKind::Power,
                    Some(s) => GripKind::parse(&s)
                        .ok_or_else(|| format!("'grip.grip_kind': unknown '{s}' (power, pinch, rein, flat)"))?,
                };
                let default_thumb = grip_kind != GripKind::Flat;
                let pole_hint = match v.get("pole_hint") {
                    None | Some(Json::Null) => None,
                    Some(p) => Some(parse_v3(p, "grip.pole_hint", 1.0e4)?),
                };
                InteractionContract::Grip {
                    hand,
                    target_entity,
                    target_landmark,
                    grip_kind,
                    grip_radius_m: opt_num("grip_radius_m", DEFAULT_GRIP_RADIUS_M)?,
                    thumb_oppose: opt_bool("thumb_oppose", default_thumb)?,
                    pole_hint,
                }
            }
            "mount" => {
                for (k, _) in obj {
                    if !matches!(
                        k.as_str(),
                        "kind" | "mount_entity" | "seat_landmark" | "stirrup_l" | "stirrup_r" | "rein_l" | "rein_r" | "bounce_damping"
                    ) {
                        return Err(format!("'mount.{k}' is not a mount field"));
                    }
                }
                let mount_entity = v
                    .get("mount_entity")
                    .and_then(Json::as_u64)
                    .ok_or("'mount.mount_entity' must be a positive entity id")?;
                let seat_landmark = opt_str("seat_landmark")?.unwrap_or_else(|| "saddle.seat".into());
                InteractionContract::Mount {
                    mount_entity,
                    seat_landmark,
                    stirrup_l: opt_str("stirrup_l")?,
                    stirrup_r: opt_str("stirrup_r")?,
                    rein_l: opt_str("rein_l")?,
                    rein_r: opt_str("rein_r")?,
                    bounce_damping: opt_num("bounce_damping", 0.35)?,
                }
            }
            other => return Err(format!("unknown interaction kind '{other}' (expected gaze, grip or mount)")),
        };
        c.check()?;
        Ok(c)
    }

    pub fn hash_into(&self, h: &mut StableHasher) {
        match self {
            InteractionContract::Gaze {
                target_entity,
                target_landmark,
                weight,
                head_share,
                max_head_deg,
                eye_vergence,
            } => {
                h.write_u8(1);
                h.write_u64(*target_entity);
                h.write_str(target_landmark);
                h.write_f32(canon_f32(*weight));
                h.write_f32(canon_f32(*head_share));
                h.write_f32(canon_f32(*max_head_deg));
                h.write_u8(u8::from(*eye_vergence));
            }
            InteractionContract::Grip {
                hand,
                target_entity,
                target_landmark,
                grip_kind,
                grip_radius_m,
                thumb_oppose,
                pole_hint,
            } => {
                h.write_u8(2);
                h.write_u8(*hand as u8);
                h.write_u64(*target_entity);
                h.write_str(target_landmark);
                h.write_u8(*grip_kind as u8);
                h.write_f32(canon_f32(*grip_radius_m));
                h.write_u8(u8::from(*thumb_oppose));
                match pole_hint {
                    None => h.write_u8(0),
                    Some(p) => {
                        h.write_u8(1);
                        for v in *p {
                            h.write_f32(canon_f32(v));
                        }
                    }
                }
            }
            InteractionContract::Mount {
                mount_entity,
                seat_landmark,
                stirrup_l,
                stirrup_r,
                rein_l,
                rein_r,
                bounce_damping,
            } => {
                h.write_u8(3);
                h.write_u64(*mount_entity);
                h.write_str(seat_landmark);
                for opt in [stirrup_l, stirrup_r, rein_l, rein_r] {
                    match opt {
                        None => h.write_u8(0),
                        Some(s) => {
                            h.write_u8(1);
                            h.write_str(s);
                        }
                    }
                }
                h.write_f32(canon_f32(*bounce_damping));
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Landmark resolution in posed world space

/// A resolved landmark in world space: position, orthonormal right-handed `[right, up, forward]`,
/// and scaled radius (metres).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WorldLandmark {
    pub pos: V3,
    pub frame: [V3; 3],
    pub radius_m: f32,
}

/// Evaluates `name` on an actor given its current `world_transform`, optional `skeleton` and
/// posed `model_bones`, and persisted `landmarks`.
pub fn resolve_landmark(
    name: &str,
    world_transform: &Affine,
    skeleton: Option<&Skeleton>,
    model_bones: &[Affine],
    landmarks: &[ModelLandmark],
) -> Option<WorldLandmark> {
    if let Some(lm) = landmarks.iter().find(|l| l.name == name) {
        let skin = match (lm.bone_idx, skeleton) {
            (Some(b), Some(sk)) if (b as usize) < sk.len() && (b as usize) < model_bones.len() => {
                compose(&model_bones[b as usize], &sk.inverse_bind[b as usize])
            }
            _ => Affine::IDENTITY,
        };
        let xf = compose(world_transform, &skin);
        let pos = xf.apply_point(lm.pos);
        let up = xf.apply_vector(lm.frame[1]);
        let fwd = xf.apply_vector(lm.frame[2]);
        let frame = ortho_frame(fwd, up);
        let radius_m = (lm.radius_m * avg_scale(&xf)).max(0.0);
        return Some(WorldLandmark { pos, frame, radius_m });
    }

    // Fallback for synthetic rigs / bone names (`"bone.<name>"`, `"<bone>"`, or `"head.eyes_mid"`).
    let sk = skeleton?;
    if name == "head.eyes_mid" {
        if let (Some(el), Some(er)) = (sk.find("eye_l"), sk.find("eye_r")) {
            if el < model_bones.len() && er < model_bones.len() {
                let mid_m = math3::scale(math3::add(model_bones[el].t, model_bones[er].t), 0.5);
                let head_b = sk.find("head").filter(|&h| h < model_bones.len()).unwrap_or(el);
                let xf = compose(world_transform, &model_bones[head_b]);
                let frame = ortho_frame(xf.apply_vector([0.0, 0.0, 1.0]), xf.apply_vector([0.0, 1.0, 0.0]));
                return Some(WorldLandmark { pos: world_transform.apply_point(mid_m), frame, radius_m: 0.0 });
            }
        }
        if let Some(h) = sk.find("head") {
            if h < model_bones.len() {
                let xf = compose(world_transform, &model_bones[h]);
                let local = math3::scale(sk.inverse_bind[h].apply_point(sk.tails[h]), 0.5);
                let pos = xf.apply_point(local);
                let frame = ortho_frame(xf.apply_vector([0.0, 0.0, 1.0]), xf.apply_vector([0.0, 1.0, 0.0]));
                return Some(WorldLandmark { pos, frame, radius_m: 0.0 });
            }
        }
    }
    let bone_name = name.strip_prefix("bone.").unwrap_or(name);
    let b = sk.find(bone_name)?;
    if b >= model_bones.len() {
        return None;
    }
    let xf = compose(world_transform, &model_bones[b]);
    let frame = ortho_frame(xf.apply_vector([0.0, 0.0, 1.0]), xf.apply_vector([0.0, 1.0, 0.0]));
    Some(WorldLandmark { pos: xf.t, frame, radius_m: 0.0 })
}

// ---------------------------------------------------------------------------------------------
// Dependency DAG + Kahn's topological sort + deterministic cycle ordering

/// Deterministic evaluation plan across a multi-actor interaction scene.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DependencyPlan {
    /// Acyclic entities in Kahn topological order (ties broken strictly by ascending `Entity::id`).
    pub topo_order: Vec<u64>,
    /// Entities participating in (or downstream of) cycles, strictly in ascending `Entity::id` order.
    pub cycle_nodes: Vec<u64>,
}

/// Computes the deterministic [`DependencyPlan`] for `(entity_id, dependencies)` pairs.
pub fn plan_dependencies(edges: &BTreeMap<u64, BTreeSet<u64>>) -> DependencyPlan {
    let mut dependents: BTreeMap<u64, BTreeSet<u64>> = BTreeMap::new();
    let mut in_degree: BTreeMap<u64, usize> = BTreeMap::new();
    for &id in edges.keys() {
        dependents.entry(id).or_default();
        in_degree.entry(id).or_insert(0);
    }
    for (&actor, deps) in edges {
        let mut count = 0usize;
        for &dep in deps {
            if dep != actor && edges.contains_key(&dep) {
                dependents.entry(dep).or_default().insert(actor);
                count += 1;
            }
        }
        in_degree.insert(actor, count);
    }
    let mut ready: BTreeSet<u64> = in_degree
        .iter()
        .filter_map(|(&id, &deg)| (deg == 0).then_some(id))
        .collect();
    let mut topo_order = Vec::with_capacity(edges.len());
    while let Some(id) = ready.pop_first() {
        topo_order.push(id);
        if let Some(children) = dependents.get(&id) {
            for &ch in children {
                if let Some(deg) = in_degree.get_mut(&ch) {
                    *deg = deg.saturating_sub(1);
                    if *deg == 0 {
                        ready.insert(ch);
                    }
                }
            }
        }
    }
    let resolved: BTreeSet<u64> = topo_order.iter().copied().collect();
    let cycle_nodes: Vec<u64> = edges
        .keys()
        .copied()
        .filter(|id| !resolved.contains(id))
        .collect();
    DependencyPlan { topo_order, cycle_nodes }
}

// ---------------------------------------------------------------------------------------------
// Core IK primitives: pole-vector 2-bone, Mount, Grip (15-bone opposed thumb), Unified Gaze

fn turn_model(pose: &mut Pose, model: &[Affine], b: usize, r: Q) {
    let g = rotation_of(&model[b]);
    let local_r = qmul(qconj(g), qmul(r, g));
    pose.local[b].r = qnorm(qmul(pose.local[b].r, local_r));
}

fn set_model_rotation(skel: &Skeleton, pose: &mut Pose, model: &[Affine], b: usize, want: Q) {
    let parent = skel.parents[b].map_or(QID, |p| rotation_of(&model[p as usize]));
    pose.local[b].r = qnorm(qmul(qconj(parent), want));
}

/// Result of [`two_bone_pole`] including reach miss, stretch ratio, and end-effector orientation error.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct OrientedReach {
    pub reach: ik::Reach,
    pub orient_err_deg: f32,
}

/// Analytic 2-bone IK with explicit `pole_dir` bend plane (model space) and optional target
/// model-space end-effector rotation `end_rot`.
#[allow(clippy::too_many_arguments)]
pub fn two_bone_pole(
    skel: &Skeleton,
    pose: &mut Pose,
    model: &mut [Affine],
    chain: &Chain,
    target: V3,
    pole_dir: V3,
    weight: f32,
    end_rot: Option<Q>,
) -> OrientedReach {
    let (ia, ib, ic) = (chain.upper, chain.lower, chain.end);
    let a = model[ia].t;
    let b = model[ib].t;
    let c = model[ic].t;
    let lab = math3::length(math3::sub(b, a));
    let lcb = math3::length(math3::sub(c, b));
    let w = if weight.is_finite() { weight.clamp(0.0, 1.0) } else { 0.0 };
    if w <= 0.0 || lab < 1e-6 || lcb < 1e-6 || !target.iter().all(|v| v.is_finite()) {
        return OrientedReach {
            reach: ik::Reach {
                miss: math3::length(math3::sub(target, c)),
                stretch: math3::length(math3::sub(target, a)) / (lab + lcb).max(1e-6),
            },
            orient_err_deg: 0.0,
        };
    }
    let t = math3::lerp(c, target, w);
    let eps = 1e-4 * (lab + lcb);
    let lat_raw = math3::length(math3::sub(t, a));
    let lat = lat_raw.clamp(((lab - lcb).abs() + eps).min(lab + lcb - eps), lab + lcb - eps);
    let u = unit_or(math3::sub(t, a), [0.0, -1.0, 0.0]);
    let p_perp = math3::sub(pole_dir, math3::scale(u, math3::dot(pole_dir, u)));
    let p = if math3::length(p_perp) > 1e-4 {
        math3::normalize(p_perp)
    } else {
        let cur_perp = math3::sub(math3::sub(b, a), math3::scale(u, math3::dot(math3::sub(b, a), u)));
        if math3::length(cur_perp) > 1e-4 {
            math3::normalize(cur_perp)
        } else {
            math3::normalize(math3::perpendicular(u))
        }
    };
    let plane_n = unit_or(math3::cross(u, p), chain.hinge);
    let cos_a = ((lab * lab + lat * lat - lcb * lcb) / (2.0 * lab * lat)).clamp(-1.0, 1.0);
    let sin_a = (1.0 - cos_a * cos_a).max(0.0).sqrt();
    let b_new = math3::add(a, math3::add(math3::scale(u, lab * cos_a), math3::scale(p, lab * sin_a)));
    let c_new = math3::add(a, math3::scale(u, lat));

    // Align upper segment `(a -> b)` into `(a -> b_new)` with plane normal twist stabilization.
    let v_ab0 = math3::sub(model[ib].t, model[ia].t);
    let v_ab1 = math3::sub(b_new, a);
    let cur_n0 = math3::cross(math3::sub(model[ic].t, model[ia].t), v_ab0);
    let r_upper = if math3::length(cur_n0) > 1e-5 * lab * lcb {
        qframe(v_ab0, cur_n0, v_ab1, plane_n)
    } else {
        qarc(v_ab0, v_ab1)
    };
    turn_model(pose, model, ia, r_upper);
    ik::fk_from(skel, pose, model, ia);

    // Align lower segment `(b -> c)` into `(b_new -> c_new)` in the exact same bend plane.
    let v_bc0 = math3::sub(model[ic].t, model[ib].t);
    let v_bc1 = math3::sub(c_new, model[ib].t);
    let r_lower = qarc(v_bc0, v_bc1);
    turn_model(pose, model, ib, r_lower);
    ik::fk_from(skel, pose, model, ib);

    let orient_err_deg = if let Some(want) = end_rot {
        let cur = rotation_of(&model[ic]);
        let blended = qnlerp(cur, want, w);
        set_model_rotation(skel, pose, model, ic, blended);
        ik::fk_from(skel, pose, model, ic);
        qangle_deg(qmul(qconj(want), rotation_of(&model[ic])))
    } else {
        0.0
    };

    OrientedReach {
        reach: ik::Reach {
            miss: math3::length(math3::sub(t, model[ic].t)),
            stretch: lat_raw / (lab + lcb),
        },
        orient_err_deg,
    }
}

/// Distance from `p` to the infinite line `(c, axis)` and the foot point on the line.
fn point_to_axis(p: V3, c: V3, axis: V3) -> (f32, V3, V3) {
    let diff = math3::sub(p, c);
    let along = math3::dot(diff, axis);
    let foot = math3::add(c, math3::scale(axis, along));
    let radial = math3::sub(p, foot);
    (math3::length(radial), foot, radial)
}

/// Exact minimum radial distance from finite segment `[a, b]` to the infinite cylinder axis `(c, axis)`.
fn seg_min_dist_to_axis(a: V3, b: V3, c: V3, axis: V3) -> f32 {
    let (_, _, ra) = point_to_axis(a, c, axis);
    let (_, _, rb) = point_to_axis(b, c, axis);
    let d = math3::sub(rb, ra);
    let d2 = math3::dot(d, d);
    let t = if d2 > 1e-12 {
        (-math3::dot(ra, d) / d2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    math3::length(math3::add(ra, math3::scale(d, t)))
}

/// Exact closed-form single-phalanx rotation around `flex_axis` (in `[theta_min, theta_max]`, radians)
/// placing the distal end of a bone of length `seg_len` onto cylinder radius `r_target` around
/// `(cyl_center, cyl_axis)` without penetrating inside `r_target`.
#[allow(clippy::too_many_arguments)]
fn solve_phalanx_wrap_angle(
    joint_pos: V3,
    cur_dir: V3,
    seg_len: f32,
    flex_axis: V3,
    cyl_center: V3,
    cyl_axis: V3,
    r_target: f32,
    theta_min: f32,
    theta_max: f32,
) -> f32 {
    let (_, foot, r_vec) = point_to_axis(joint_pos, cyl_center, cyl_axis);
    let _ = foot;
    // Project `cur_dir` onto the cross-section plane perpendicular to `flex_axis`.
    let dir_perp = math3::sub(cur_dir, math3::scale(flex_axis, math3::dot(cur_dir, flex_axis)));
    let l_perp = seg_len * math3::length(dir_perp);
    if l_perp < 1e-6 {
        return theta_min;
    }
    let e1 = math3::normalize(dir_perp);
    let e2 = math3::normalize(math3::cross(flex_axis, e1));
    let d2 = math3::dot(r_vec, r_vec);
    let a = math3::dot(r_vec, e1);
    let b = math3::dot(r_vec, e2);
    let amp = dmath::hypot(a, b);
    let phi = dmath::atan2(b, a);
    let rhs = (r_target * r_target - d2 - l_perp * l_perp) / (2.0 * l_perp);

    let eval_dist = |th: f32| -> f32 {
        let (s, c) = dmath::sin_cos(th);
        let tip = math3::add(r_vec, math3::add(math3::scale(e1, l_perp * c), math3::scale(e2, l_perp * s)));
        math3::length(tip)
    };

    if amp > 1e-7 {
        let cos_val = rhs / amp;
        if (-1.0..=1.0).contains(&cos_val) {
            let delta = dmath::acos(cos_val);
            let mut candidates = [phi - delta, phi + delta, phi - delta + std::f32::consts::TAU, phi + delta - std::f32::consts::TAU];
            // Pick the smallest valid flexion angle in `[theta_min, theta_max]` so fingers curl
            // naturally around the near side of the handle rather than hyper-flexing through it.
            let mut best: Option<f32> = None;
            for cand in &mut candidates {
                while *cand < -std::f32::consts::PI {
                    *cand += std::f32::consts::TAU;
                }
                while *cand > std::f32::consts::PI {
                    *cand -= std::f32::consts::TAU;
                }
                if *cand >= theta_min && *cand <= theta_max && best.is_none_or(|b_th| *cand < b_th) {
                    best = Some(*cand);
                }
            }
            if let Some(th) = best {
                return th;
            }
        }
    }

    // No exact intersection in range: pick the angle in `[theta_min, theta_max]` closest to
    // `r_target` while strictly preferring `dist >= r_target` (zero penetration).
    let mut best_th = theta_min;
    let mut best_cost = f32::MAX;
    for k in 0..=24 {
        let th = theta_min + (theta_max - theta_min) * (k as f32 / 24.0);
        let d = eval_dist(th);
        let pen = (r_target - d).max(0.0);
        let cost = (d - r_target).abs() + 20.0 * pen;
        if cost < best_cost {
            best_cost = cost;
            best_th = th;
        }
    }
    best_th
}

/// Telemetry from a solved [`InteractionContract::Gaze`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GazeTelemetry {
    pub target_entity: u64,
    pub target_landmark: String,
    pub head_turned_deg: f32,
    pub gaze_angle_deg: f32,
    pub gaze_miss_mm: f32,
    pub eyelid_clearance_mm: f32,
    pub out_of_cone: bool,
    pub missing_target: bool,
}

/// Telemetry from a solved [`InteractionContract::Grip`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GripTelemetry {
    pub hand: Option<HandSide>,
    pub target_entity: u64,
    pub target_landmark: String,
    pub grip_kind: Option<GripKind>,
    pub grip_contact_mm: f32,
    pub grip_thumb_wrap_mm: Option<f32>,
    pub thumb_finger_dot: Option<f32>,
    pub grip_penetration_mm: f32,
    pub arm_ik_miss_mm: f32,
    pub arm_orient_err_deg: f32,
    pub has_hand_bones: bool,
    pub missing_target: bool,
}

/// Telemetry from a solved [`InteractionContract::Mount`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MountTelemetry {
    pub mount_entity: u64,
    pub seat_landmark: String,
    pub mount_seat_mm: f32,
    pub mount_penetration_mm: f32,
    pub mount_stirrup_l_mm: Option<f32>,
    pub mount_stirrup_r_mm: Option<f32>,
    pub mount_rein_l_mm: Option<f32>,
    pub mount_rein_r_mm: Option<f32>,
    pub missing_target: bool,
}

/// Final solved output for one actor in [`solve_scene`].
#[derive(Clone, Debug)]
pub struct ActorSolveResult {
    pub entity_id: u64,
    pub world_transform: Affine,
    pub pose: Option<Pose>,
    pub model_bones: Vec<Affine>,
    pub gazes: Vec<GazeTelemetry>,
    pub grips: Vec<GripTelemetry>,
    pub mounts: Vec<MountTelemetry>,
}

/// Input actor descriptor for [`solve_scene`].
pub struct InteractActor<'a> {
    pub entity_id: u64,
    pub world_transform: Affine,
    pub skeleton: Option<&'a Skeleton>,
    pub base_pose: Option<Pose>,
    pub landmarks: &'a [ModelLandmark],
    pub parent_socket: Option<&'a SocketBind>,
    pub interactions: &'a [InteractionContract],
    pub facial: Option<&'a FacialController>,
    pub time_s: f64,
    pub lip_flap: f32,
    pub secondary: Option<&'a mut SecondaryChainSolver>,
    pub wind: WindField,
    pub secondary_dt_s: f32,
}

/// Output of [`solve_scene`]: evaluation plan and deterministic solved states by `Entity::id`.
#[derive(Clone, Debug, Default)]
pub struct SceneSolveResult {
    pub plan: DependencyPlan,
    pub actors: BTreeMap<u64, ActorSolveResult>,
}

/// Snapshot of an actor's current solved transforms (for landmark lookup during multi-actor passes).
#[derive(Clone)]
struct WorkingState {
    world_transform: Affine,
    model_bones: Vec<Affine>,
}

/// Solves all `parent_socket` attachments and `interactions` across `actors` in deterministic
/// topological order (ties broken by ascending `Entity::id`), with Pass 0 + 2 fixed refinement
/// passes for dependency cycles (such as mutual eye contact `A <-> B`).
pub fn solve_scene<'a>(actors: &mut [InteractActor<'a>]) -> SceneSolveResult {
    // Index actors deterministically by `Entity::id` (ascending), copying their `'a` skeleton &
    // landmark refs so target landmark lookups never alias `&mut actors[idx]`.
    let mut index_by_id: BTreeMap<u64, usize> = BTreeMap::new();
    let mut meta_by_id: BTreeMap<u64, (Option<&'a Skeleton>, &'a [ModelLandmark])> = BTreeMap::new();
    for (idx, a) in actors.iter().enumerate() {
        index_by_id.insert(a.entity_id, idx);
        meta_by_id.insert(a.entity_id, (a.skeleton, a.landmarks));
    }

    // Build dependency graph (`actor -> set of target entities it reads`).
    let mut deps: BTreeMap<u64, BTreeSet<u64>> = BTreeMap::new();
    for (&id, &idx) in &index_by_id {
        let a = &actors[idx];
        let mut d = BTreeSet::new();
        if let Some(sock) = a.parent_socket {
            if sock.target_entity != id && index_by_id.contains_key(&sock.target_entity) {
                d.insert(sock.target_entity);
            }
        }
        for c in a.interactions.iter().take(MAX_ENTITY_INTERACTIONS) {
            let tid = c.target_entity_id();
            if tid != id && index_by_id.contains_key(&tid) {
                d.insert(tid);
            }
        }
        deps.insert(id, d);
    }
    let plan = plan_dependencies(&deps);

    // Initialize working states from base poses (used as Pass 0 read targets for cycle peers).
    let mut states: BTreeMap<u64, WorkingState> = BTreeMap::new();
    for (&id, &idx) in &index_by_id {
        let a = &actors[idx];
        let model_bones = match (a.skeleton, &a.base_pose) {
            (Some(sk), Some(p)) if p.local.len() == sk.len() => {
                let mut m = Vec::with_capacity(sk.len());
                sk.model_space(p, &mut m);
                m
            }
            (Some(sk), _) => {
                let p = sk.rest_pose();
                let mut m = Vec::with_capacity(sk.len());
                sk.model_space(&p, &mut m);
                m
            }
            (None, _) => Vec::new(),
        };
        states.insert(
            id,
            WorkingState {
                world_transform: a.world_transform,
                model_bones,
            },
        );
    }

    let mut final_results: BTreeMap<u64, ActorSolveResult> = BTreeMap::new();

    // Helper: lookup a landmark on `target_id` from a snapshot map.
    let lookup_lm = |snap: &BTreeMap<u64, WorkingState>, target_id: u64, lm_name: &str| -> Option<WorldLandmark> {
        let &(skel, lms) = meta_by_id.get(&target_id)?;
        let st = snap.get(&target_id)?;
        resolve_landmark(lm_name, &st.world_transform, skel, &st.model_bones, lms)
    };

    // 1. Acyclic topological order: each entity solves once against already-finalized dependencies.
    for &id in &plan.topo_order {
        let idx = index_by_id[&id];
        let res = solve_single_actor(
            &mut actors[idx],
            |tid, lm| lookup_lm(&states, tid, lm),
            true,
        );
        states.insert(
            id,
            WorkingState {
                world_transform: res.world_transform,
                model_bones: res.model_bones.clone(),
            },
        );
        final_results.insert(id, res);
    }

    // 2. Cycles (e.g. mutual eye contact A <-> B): Pass 0 from base poses + 2 refinement passes
    // strictly in ascending `Entity::id` order.
    if !plan.cycle_nodes.is_empty() {
        let total_passes = 1 + CYCLE_REFINEMENT_PASSES;
        for pass in 0..total_passes {
            let is_last = pass + 1 == total_passes;
            // Pass 0 reads a frozen snapshot of base/upstream poses so Pass 0 is symmetric across
            // mutual-gaze pairs regardless of Entity::id; refinement passes 1..=2 update in place
            // in ascending Entity::id order (still starting each actor cleanly from its base_pose).
            let read_snap = if pass == 0 { Some(states.clone()) } else { None };
            for &id in &plan.cycle_nodes {
                let idx = index_by_id[&id];
                let res = match &read_snap {
                    Some(snap) => solve_single_actor(
                        &mut actors[idx],
                        |tid, lm| lookup_lm(snap, tid, lm),
                        is_last,
                    ),
                    None => solve_single_actor(
                        &mut actors[idx],
                        |tid, lm| lookup_lm(&states, tid, lm),
                        is_last,
                    ),
                };
                states.insert(
                    id,
                    WorkingState {
                        world_transform: res.world_transform,
                        model_bones: res.model_bones.clone(),
                    },
                );
                if is_last {
                    final_results.insert(id, res);
                }
            }
        }
    }

    SceneSolveResult { plan, actors: final_results }
}

/// Evaluates one actor following the unified post-pose order:
/// `SocketBind -> Base Pose -> Mount -> Grip -> FacialController -> Unified Gaze -> Secondary`.
fn solve_single_actor<F>(
    actor: &mut InteractActor<'_>,
    resolve_target: F,
    run_secondary: bool,
) -> ActorSolveResult
where
    F: Fn(u64, &str) -> Option<WorldLandmark>,
{
    let mut world_xf = actor.world_transform;
    let base_scale = [
        math3::length(world_xf.cols[0]).max(1e-4),
        math3::length(world_xf.cols[1]).max(1e-4),
        math3::length(world_xf.cols[2]).max(1e-4),
    ];

    // Step 0: parent_socket attachment.
    if let Some(bind) = actor.parent_socket {
        if let Some(target_lm) = resolve_target(bind.target_entity, &bind.landmark) {
            let lm_world = Affine { cols: target_lm.frame, t: target_lm.pos };
            let off = Transform {
                t: bind.offset_pos,
                r: qeuler(bind.offset_rot_deg),
                s: base_scale,
            }
            .to_affine();
            world_xf = compose(&lm_world, &off);
        }
    }

    // Step 1: Base pose (GraphPlayer / clip).
    let Some(skel) = actor.skeleton else {
        return ActorSolveResult {
            entity_id: actor.entity_id,
            world_transform: world_xf,
            pose: None,
            model_bones: Vec::new(),
            gazes: Vec::new(),
            grips: Vec::new(),
            mounts: Vec::new(),
        };
    };
    let mut pose = match &actor.base_pose {
        Some(p) if p.local.len() == skel.len() => p.clone(),
        _ => skel.rest_pose(),
    };
    let mut model = Vec::with_capacity(skel.len());
    skel.model_space(&pose, &mut model);

    let mut mounts = Vec::new();
    let mut grips = Vec::new();
    let mut gazes = Vec::new();
    // Rein grips emitted by Mount contracts are solved in Step 3 so Mount + Grip stay unified.
    let mut mount_rein_jobs: Vec<(usize, HandSide, u64, String)> = Vec::new();

    // Step 2: Mount (pelvis seat + 2-bone leg/stirrup IK).
    for c in actor.interactions.iter().take(MAX_ENTITY_INTERACTIONS) {
        if let InteractionContract::Mount {
            mount_entity,
            seat_landmark,
            stirrup_l,
            stirrup_r,
            rein_l,
            rein_r,
            bounce_damping,
        } = c
        {
            let m_idx = mounts.len();
            let tel = solve_mount(
                skel,
                &mut pose,
                &mut model,
                &mut world_xf,
                base_scale,
                actor.landmarks,
                *mount_entity,
                seat_landmark,
                stirrup_l.as_deref(),
                stirrup_r.as_deref(),
                *bounce_damping,
                &resolve_target,
            );
            mounts.push(tel);
            if let Some(rl) = rein_l {
                mount_rein_jobs.push((m_idx, HandSide::Left, *mount_entity, rl.clone()));
            }
            if let Some(rr) = rein_r {
                mount_rein_jobs.push((m_idx, HandSide::Right, *mount_entity, rr.clone()));
            }
        }
    }

    // Step 3: Grip (Mount reins first, then explicit Grip contracts).
    for (m_idx, hand, target_entity, target_landmark) in mount_rein_jobs {
        let g = solve_grip(
            skel,
            &mut pose,
            &mut model,
            &world_xf,
            actor.landmarks,
            hand,
            target_entity,
            &target_landmark,
            GripKind::Rein,
            DEFAULT_REIN_RADIUS_M,
            true,
            None,
            &resolve_target,
        );
        if let Some(mt) = mounts.get_mut(m_idx) {
            let err_mm = if g.missing_target { 999.0 } else { g.grip_contact_mm.max(g.arm_ik_miss_mm) };
            match hand {
                HandSide::Left => mt.mount_rein_l_mm = Some(err_mm),
                HandSide::Right => mt.mount_rein_r_mm = Some(err_mm),
            }
        }
        grips.push(g);
    }
    for c in actor.interactions.iter().take(MAX_ENTITY_INTERACTIONS) {
        if let InteractionContract::Grip {
            hand,
            target_entity,
            target_landmark,
            grip_kind,
            grip_radius_m,
            thumb_oppose,
            pole_hint,
        } = c
        {
            let g = solve_grip(
                skel,
                &mut pose,
                &mut model,
                &world_xf,
                actor.landmarks,
                *hand,
                *target_entity,
                target_landmark,
                *grip_kind,
                *grip_radius_m,
                *thumb_oppose,
                *pole_hint,
                &resolve_target,
            );
            grips.push(g);
        }
    }

    // Step 4: FacialController (FACS emotions, deception tells, blinks, speech lip_flap).
    let has_gaze = actor
        .interactions
        .iter()
        .take(MAX_ENTITY_INTERACTIONS)
        .any(|c| matches!(c, InteractionContract::Gaze { .. }));
    // Capture pre-facial eyelid/eye rotations if unified Gaze will take over eyes in Step 5.
    let pre_facial_eye_l = skel.find("eye_l").map(|b| pose.local[b].r);
    let pre_facial_eye_r = skel.find("eye_r").map(|b| pose.local[b].r);
    if let Some(fc) = actor.facial {
        fc.evaluate(skel, actor.time_s, actor.lip_flap, &mut pose);
        if has_gaze {
            // Preserve all facial AUs (brows, cheeks, mouth, jaw, blinks, deception tells), while
            // resetting `eye_l`/`eye_r` base so Unified Gaze in Step 5 owns eye vergence cleanly.
            if let (Some(b), Some(r)) = (skel.find("eye_l"), pre_facial_eye_l) {
                pose.local[b].r = r;
            }
            if let (Some(b), Some(r)) = (skel.find("eye_r"), pre_facial_eye_r) {
                pose.local[b].r = r;
            }
        }
        skel.model_space(&pose, &mut model);
    }

    // Step 5: Unified Gaze LAST (chest -> neck -> head with world-up stabilization + per-eye
    // independent vergence ±25° yaw / ±18° pitch + coupled upper/lower eyelid follow).
    for c in actor.interactions.iter().take(MAX_ENTITY_INTERACTIONS) {
        if let InteractionContract::Gaze {
            target_entity,
            target_landmark,
            weight,
            head_share,
            max_head_deg,
            eye_vergence,
        } = c
        {
            let gt = solve_gaze(
                skel,
                &mut pose,
                &mut model,
                &world_xf,
                actor.landmarks,
                *target_entity,
                target_landmark,
                *weight,
                *head_share,
                *max_head_deg,
                *eye_vergence,
                &resolve_target,
            );
            gazes.push(gt);
        }
    }

    // Step 6: Optional secondary chain hook (hair, capes, 2-endpoint reins).
    if run_secondary {
        if let Some(sec) = actor.secondary.as_deref_mut() {
            if actor.secondary_dt_s > 0.0 {
                sec.step(skel, &mut pose, world_xf, &actor.wind, actor.secondary_dt_s);
                skel.model_space(&pose, &mut model);
            }
        }
    }

    ActorSolveResult {
        entity_id: actor.entity_id,
        world_transform: world_xf,
        pose: Some(pose),
        model_bones: model,
        gazes,
        grips,
        mounts,
    }
}

// ---------------------------------------------------------------------------------------------
// Step 2: Mount solver

#[allow(clippy::too_many_arguments)]
fn solve_mount<F>(
    skel: &Skeleton,
    pose: &mut Pose,
    model: &mut [Affine],
    world_xf: &mut Affine,
    base_scale: V3,
    landmarks: &[ModelLandmark],
    mount_entity: u64,
    seat_landmark: &str,
    stirrup_l: Option<&str>,
    stirrup_r: Option<&str>,
    bounce_damping: f32,
    resolve_target: &F,
) -> MountTelemetry
where
    F: Fn(u64, &str) -> Option<WorldLandmark>,
{
    let Some(seat_lm) = resolve_target(mount_entity, seat_landmark) else {
        return MountTelemetry {
            mount_entity,
            seat_landmark: seat_landmark.to_owned(),
            missing_target: true,
            ..Default::default()
        };
    };

    // 1. Orient rider frame with saddle seat, damping pitch/roll tilt toward world +Y.
    let damp = bounce_damping.clamp(0.0, 1.0);
    let saddle_up = seat_lm.frame[1];
    let saddle_fwd = seat_lm.frame[2];
    let damped_up = unit_or(math3::lerp(saddle_up, [0.0, 1.0, 0.0], damp * 0.65), [0.0, 1.0, 0.0]);
    let rider_frame = ortho_frame(saddle_fwd, damped_up);
    let rot_scale = Affine {
        cols: [
            math3::scale(rider_frame[0], base_scale[0]),
            math3::scale(rider_frame[1], base_scale[1]),
            math3::scale(rider_frame[2], base_scale[2]),
        ],
        t: [0.0; 3],
    };

    // 2. Locate rider's `pelvis.seat` in posed model space and seat it 0.8 mm above `saddle.seat`
    //    so seat distance is <= 1 mm and penetration below the saddle surface is 0 mm.
    let seat_model = resolve_landmark("pelvis.seat", &Affine::IDENTITY, Some(skel), model, landmarks)
        .map(|l| l.pos)
        .unwrap_or_else(|| {
            skel.find("hips")
                .map_or([0.0, 0.9, 0.0], |h| math3::add(model[h].t, [0.0, -0.04, -0.02]))
        });
    let target_seat_pos = math3::add(seat_lm.pos, math3::scale(saddle_up, 0.0008));
    let seated_offset = rot_scale.apply_vector(seat_model);
    *world_xf = Affine {
        cols: rot_scale.cols,
        t: math3::sub(target_seat_pos, seated_offset),
    };

    let from_world = inverse(world_xf).unwrap_or(Affine::IDENTITY);

    // 3. Solve 2-bone leg IK onto left & right stirrups with forward-outward knee poles.
    let mut solve_leg = |side: HandSide, stirrup_name: Option<&str>| -> Option<f32> {
        let s_name = stirrup_name?;
        let Some(stirrup_w) = resolve_target(mount_entity, s_name) else {
            return Some(999.0);
        };
        let suf = side.suffix();
        let (thigh, shin, foot) = (
            skel.find(&format!("thigh_{suf}"))?,
            skel.find(&format!("shin_{suf}"))?,
            skel.find(&format!("foot_{suf}"))?,
        );
        let chain = Chain::new(skel, thigh, shin, foot)?;
        let stirrup_m = from_world.apply_point(stirrup_w.pos);

        // Foot-ball offset relative to ankle in rest foot space.
        let ball_lm_name = format!("foot.ball_{suf}");
        let ball_local = landmarks
            .iter()
            .find(|l| l.name == ball_lm_name)
            .map(|l| math3::sub(l.pos, skel.heads[foot]))
            .unwrap_or_else(|| {
                let d = math3::sub(skel.tails[foot], skel.heads[foot]);
                [d[0] * 0.68, -skel.heads[foot][1].min(0.08), d[2] * 0.68]
            });

        // Level the foot horizontally with the stirrup tread.
        let tread_fwd_m = unit_or(from_world.apply_vector(stirrup_w.frame[2]), [0.0, 0.0, 1.0]);
        let tread_up_m = unit_or(from_world.apply_vector(stirrup_w.frame[1]), [0.0, 1.0, 0.0]);
        let foot_frame = ortho_frame(tread_fwd_m, tread_up_m);
        let foot_rot_want = qfrom_cols(foot_frame);
        let ball_delta = qrot(foot_rot_want, ball_local);
        let ankle_target = math3::sub(stirrup_m, ball_delta);

        // Knee bends forward (+Z) and slightly outward (±X) to clear the mount's barrel.
        let pole = unit_or([side.sign() * 0.42, 0.15, 0.90], [0.0, 0.0, 1.0]);
        let _ = two_bone_pole(skel, pose, model, &chain, ankle_target, pole, 1.0, Some(foot_rot_want));

        // Measure actual posed `foot.ball_{suf}` distance to `stirrup_w.pos`.
        let actual_ball_w = resolve_landmark(&ball_lm_name, world_xf, Some(skel), model, landmarks)
            .map(|l| l.pos)
            .unwrap_or_else(|| world_xf.apply_point(math3::add(model[foot].t, qrot(rotation_of(&model[foot]), ball_local))));
        Some(math3::length(math3::sub(actual_ball_w, stirrup_w.pos)) * 1000.0)
    };

    let mount_stirrup_l_mm = solve_leg(HandSide::Left, stirrup_l);
    let mount_stirrup_r_mm = solve_leg(HandSide::Right, stirrup_r);

    // Measure final posed `pelvis.seat` error and penetration against `seat_lm`.
    let final_seat_w = resolve_landmark("pelvis.seat", world_xf, Some(skel), model, landmarks)
        .map(|l| l.pos)
        .unwrap_or_else(|| world_xf.apply_point(seat_model));
    let seat_diff = math3::sub(final_seat_w, seat_lm.pos);
    let mount_seat_mm = math3::length(seat_diff) * 1000.0;
    let signed_up = math3::dot(seat_diff, saddle_up);
    let mount_penetration_mm = (-signed_up).max(0.0) * 1000.0;

    MountTelemetry {
        mount_entity,
        seat_landmark: seat_landmark.to_owned(),
        mount_seat_mm,
        mount_penetration_mm,
        mount_stirrup_l_mm,
        mount_stirrup_r_mm,
        mount_rein_l_mm: None,
        mount_rein_r_mm: None,
        missing_target: false,
    }
}

// ---------------------------------------------------------------------------------------------
// Step 3: Grip solver (oriented 2-bone arm IK + analytic 15-bone finger/opposed-thumb wrap)

#[allow(clippy::too_many_arguments)]
fn solve_grip<F>(
    skel: &Skeleton,
    pose: &mut Pose,
    model: &mut [Affine],
    world_xf: &Affine,
    landmarks: &[ModelLandmark],
    hand: HandSide,
    target_entity: u64,
    target_landmark: &str,
    grip_kind: GripKind,
    grip_radius_m: f32,
    thumb_oppose: bool,
    pole_hint: Option<V3>,
    resolve_target: &F,
) -> GripTelemetry
where
    F: Fn(u64, &str) -> Option<WorldLandmark>,
{
    let Some(target_w) = resolve_target(target_entity, target_landmark) else {
        return GripTelemetry {
            hand: Some(hand),
            target_entity,
            target_landmark: target_landmark.to_owned(),
            grip_kind: Some(grip_kind),
            missing_target: true,
            ..Default::default()
        };
    };

    let suf = hand.suffix();
    let Some(upper) = skel.find(&format!("upperarm_{suf}")) else {
        return GripTelemetry {
            hand: Some(hand),
            target_entity,
            target_landmark: target_landmark.to_owned(),
            grip_kind: Some(grip_kind),
            missing_target: true,
            ..Default::default()
        };
    };
    let Some(fore) = skel.find(&format!("forearm_{suf}")) else {
        return GripTelemetry {
            hand: Some(hand),
            target_entity,
            target_landmark: target_landmark.to_owned(),
            grip_kind: Some(grip_kind),
            missing_target: true,
            ..Default::default()
        };
    };
    let Some(hand_idx) = skel.find(&format!("hand_{suf}")) else {
        return GripTelemetry {
            hand: Some(hand),
            target_entity,
            target_landmark: target_landmark.to_owned(),
            grip_kind: Some(grip_kind),
            missing_target: true,
            ..Default::default()
        };
    };
    let Some(arm_chain) = Chain::new(skel, upper, fore, hand_idx) else {
        return GripTelemetry {
            hand: Some(hand),
            target_entity,
            target_landmark: target_landmark.to_owned(),
            grip_kind: Some(grip_kind),
            missing_target: true,
            ..Default::default()
        };
    };

    let from_world = inverse(world_xf).unwrap_or(Affine::IDENTITY);
    let actor_scale = avg_scale(world_xf);
    let handle_r_w = if grip_radius_m > 1e-4 {
        grip_radius_m
    } else if target_w.radius_m > 1e-4 {
        target_w.radius_m
    } else {
        DEFAULT_GRIP_RADIUS_M
    };
    let handle_r_m = (handle_r_w / actor_scale).max(0.002);

    let handle_center_m = from_world.apply_point(target_w.pos);
    let handle_up_m = unit_or(from_world.apply_vector(target_w.frame[1]), [0.0, 1.0, 0.0]);
    let handle_fwd_m = unit_or(from_world.apply_vector(target_w.frame[2]), [0.0, 0.0, 1.0]);
    let handle_frame = ortho_frame(handle_fwd_m, handle_up_m);
    let cyl_axis = handle_frame[1];
    let cyl_fwd = handle_frame[2];

    // Rest-pose hand basis from `hand.palm_{suf}` and `hand.grip_{suf}` landmarks (with fallback).
    let palm_lm_name = format!("hand.palm_{suf}");
    let grip_lm_name = format!("hand.grip_{suf}");
    let wrist_rest = skel.heads[hand_idx];
    let (palm_rest_local, palmar_rest, distal_rest) = match landmarks.iter().find(|l| l.name == palm_lm_name) {
        Some(lm) => (math3::sub(lm.pos, wrist_rest), unit_or(lm.frame[2], [-hand.sign(), 0.0, 0.0]), unit_or(lm.frame[1], [0.0, -1.0, 0.0])),
        None => {
            let d = math3::sub(skel.tails[hand_idx], wrist_rest);
            let distal = unit_or(d, [0.0, -1.0, 0.0]);
            let palmar = [-hand.sign(), 0.0, 0.0];
            (math3::scale(d, 0.5), palmar, distal)
        }
    };
    let radial_rest = match landmarks.iter().find(|l| l.name == grip_lm_name) {
        Some(lm) => unit_or(lm.frame[1], [0.0, 0.0, 1.0]),
        None => unit_or(math3::scale(math3::cross(distal_rest, palmar_rest), -hand.sign()), [0.0, 0.0, 1.0]),
    };

    // Align radial (thumb side) -> handle axis `cyl_axis` and palmar normal -> `cyl_fwd` (into handle),
    // adding natural distal-palmar crease seating (~12° palm tilt toward knuckles on medium/thick
    // handles, deepening smoothly to ~18° on thin `<= 14 mm` cup handles so MCP heads hug small
    // cylinders cleanly) + slight ulnar deviation (~5°) on power/rein grips.
    let palm_thin_t = ((0.0105 - handle_r_m) / 0.0035).clamp(0.0, 1.0);
    let palm_thick_t = ((handle_r_m - 0.0162) / 0.0013).clamp(0.0, 1.0);
    let hand_rot_base = qframe(radial_rest, palmar_rest, cyl_axis, cyl_fwd);
    let hand_rot_want = if matches!(grip_kind, GripKind::Power | GripKind::Rein) {
        // On thick poles/spears (`r > 16.2 mm`), seat the distal palm cleanly (`ext = -9.0°`,
        // `ulnar = -8.0°`) so BOTH `wrist_grip` (`linear_band_score <= 0.42`, `p99 <= 2.60`,
        // `dark_crease < 8 px`) AND `wrist_clarify` stay green while `hand_r` + all 4 fingers +
        // opposed thumb wrap snugly around the 35 mm shaft (`local_contact >= 55%`) within the
        // hard 42°/45°/50° thumb limits.
        let ext_deg = -12.0f32 - 10.0 * palm_thin_t + 3.0 * palm_thick_t;
        let ext_q = qaxis_rad(cyl_axis, (ext_deg * hand.sign()).to_radians());
        let ulnar_deg = (5.0f32 - 13.0 * palm_thick_t) * hand.sign();
        let ulnar_q = qaxis_rad(cyl_fwd, ulnar_deg.to_radians());
        qnorm(qmul(ulnar_q, qmul(ext_q, hand_rot_base)))
    } else {
        hand_rot_base
    };

    // Place distal palmar skin flush against the handle surface (`handle_r_m + 1.95 mm` on medium
    // handles, `+1.50 mm` on thick `>= 17.5 mm` spears, and `+0.65 mm` on thin `<= 14 mm` cups,
    // matched to the anatomical 28–31 mm palm cup so palm pen stays `<= 0.45 mm` with tight wrap).
    let palm_surface_r = handle_r_m + ((0.00195 - 0.00130 * palm_thin_t - 0.00045 * palm_thick_t) / actor_scale).min(0.0024);
    let palm_target_m = math3::sub(handle_center_m, math3::scale(cyl_fwd, palm_surface_r));
    let wrist_target_m = math3::sub(palm_target_m, qrot(hand_rot_want, palm_rest_local));

    let pole = pole_hint
        .map(|p| unit_or(p, [hand.sign() * 0.55, -0.65, -0.52]))
        .unwrap_or_else(|| unit_or([hand.sign() * 0.55, -0.65, -0.52], [0.0, -1.0, 0.0]));
    let arm_res = two_bone_pole(skel, pose, model, &arm_chain, wrist_target_m, pole, 1.0, Some(hand_rot_want));

    // Distribute anatomical forearm pronation/supination twist onto `forearm_{l|r}` (where the
    // radius rolls over the ulna!) instead of dumping 100% of axial twist onto the wrist joint
    // (`hand_{l|r}`), eliminating LBS candy-wrapper collapse and radial wrist crease self-folding
    // while keeping wrist position and hand orientation bit-for-bit unchanged.
    {
        let mut rest_m = Vec::with_capacity(skel.len());
        skel.model_space(&skel.rest_pose(), &mut rest_m);
        let q_fore_rest = rotation_of(&rest_m[fore]);
        let q_hand_rest = rotation_of(&rest_m[hand_idx]);
        let q_fore_now = rotation_of(&model[fore]);
        let q_hand_now = rotation_of(&model[hand_idx]);
        let g_fore_delta = qnorm(qmul(q_fore_now, qconj(q_fore_rest)));
        let g_hand_delta = qnorm(qmul(q_hand_now, qconj(q_hand_rest)));
        let q_wrist_m = qnorm(qmul(g_hand_delta, qconj(g_fore_delta)));
        let qw = if q_wrist_m[3] < 0.0 {
            [-q_wrist_m[0], -q_wrist_m[1], -q_wrist_m[2], -q_wrist_m[3]]
        } else {
            q_wrist_m
        };
        let fa_vec = math3::sub(model[hand_idx].t, model[fore].t);
        if math3::length(fa_vec) > 1e-5 {
            let fa_axis = math3::normalize(fa_vec);
            let proj = qw[0] * fa_axis[0] + qw[1] * fa_axis[1] + qw[2] * fa_axis[2];
            let twist_rad = 2.0 * dmath::atan2(proj, qw[3]);
            // Transfer 85% of axial forearm pronation/supination onto `forearm` (clamped to
            // anatomical ±115°), leaving at most a gentle residual twist at the wrist pivot.
            let fore_twist = (0.85 * twist_rad).clamp((-115.0f32).to_radians(), (115.0f32).to_radians());
            if fore_twist.abs() > 1e-4 {
                turn_model(pose, model, fore, qaxis_rad(fa_axis, fore_twist));
                ik::fk_from(skel, pose, model, fore);
                set_model_rotation(skel, pose, model, hand_idx, q_hand_now);
                ik::fk_from(skel, pose, model, hand_idx);
            }
        }
    }

    // Measure actual palm-to-handle contact and penetration in world mm.
    let hand_rot_now = rotation_of(&model[hand_idx]);
    let palm_pos_m = math3::add(model[hand_idx].t, qrot(hand_rot_now, palm_rest_local));
    let (palm_axis_d_m, _, _) = point_to_axis(palm_pos_m, handle_center_m, cyl_axis);
    let grip_contact_mm = (palm_axis_d_m - handle_r_m).abs() * actor_scale * 1000.0;
    let mut max_pen_m = (handle_r_m - palm_axis_d_m).max(0.0);

    // Analytic 15-bone finger & opposed-thumb curl solver around `handle_r_m`.
    let (has_hand_bones, grip_thumb_wrap_mm, thumb_finger_dot, digit_pen_m) = solve_hand_digits(
        skel,
        pose,
        model,
        hand,
        hand_idx,
        palmar_rest,
        distal_rest,
        handle_center_m,
        cyl_axis,
        cyl_fwd,
        handle_r_m,
        grip_kind,
        thumb_oppose,
        actor_scale,
    );
    max_pen_m = max_pen_m.max(digit_pen_m);

    GripTelemetry {
        hand: Some(hand),
        target_entity,
        target_landmark: target_landmark.to_owned(),
        grip_kind: Some(grip_kind),
        grip_contact_mm,
        grip_thumb_wrap_mm,
        thumb_finger_dot,
        grip_penetration_mm: max_pen_m * actor_scale * 1000.0,
        arm_ik_miss_mm: arm_res.reach.miss * actor_scale * 1000.0,
        arm_orient_err_deg: arm_res.orient_err_deg,
        has_hand_bones,
        missing_target: false,
    }
}

/// Exact shortest Euclidean distance between two 3D line segments `[a0, a1]` and `[b0, b1]`.
/// Strictly deterministic (basic IEEE arithmetic + `sqrt`).
fn seg_to_seg_dist(a0: V3, a1: V3, b0: V3, b1: V3) -> f32 {
    let d1 = math3::sub(a1, a0);
    let d2 = math3::sub(b1, b0);
    let r = math3::sub(a0, b0);
    let a = math3::dot(d1, d1);
    let e = math3::dot(d2, d2);
    let f = math3::dot(d2, r);
    let (s, t) = if a <= 1e-12 && e <= 1e-12 {
        (0.0, 0.0)
    } else if a <= 1e-12 {
        (0.0, (f / e).clamp(0.0, 1.0))
    } else {
        let c = math3::dot(d1, r);
        if e <= 1e-12 {
            ((-c / a).clamp(0.0, 1.0), 0.0)
        } else {
            let b = math3::dot(d1, d2);
            let denom = a * e - b * b;
            let mut s = if denom.abs() > 1e-12 {
                ((b * f - c * e) / denom).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let t_nom = b * s + f;
            let t = if t_nom < 0.0 {
                s = (-c / a).clamp(0.0, 1.0);
                0.0
            } else if t_nom > e {
                s = ((b - c) / a).clamp(0.0, 1.0);
                1.0
            } else {
                t_nom / e
            };
            (s, t)
        }
    };
    let c1 = math3::add(a0, math3::scale(d1, s));
    let c2 = math3::add(b0, math3::scale(d2, t));
    math3::length(math3::sub(c1, c2))
}

/// Solves all 15 articulated phalanx bones (`thumb/index/middle/ring/pinky_{1,2,3}_{l|r}`)
/// around the handle cylinder `(cyl_center, cyl_axis, handle_r_m)`.
///
/// Returns `(has_hand_bones, thumb_wrap_mm, thumb_finger_dot, max_penetration_m)`.
#[allow(clippy::too_many_arguments)]
fn solve_hand_digits(
    skel: &Skeleton,
    pose: &mut Pose,
    model: &mut [Affine],
    hand: HandSide,
    hand_idx: usize,
    palmar_rest: V3,
    distal_rest: V3,
    cyl_center: V3,
    cyl_axis: V3,
    cyl_fwd: V3,
    handle_r_m: f32,
    grip_kind: GripKind,
    thumb_oppose: bool,
    actor_scale: f32,
) -> (bool, Option<f32>, Option<f32>, f32) {
    let suf = hand.suffix();
    // Look up all 5 digit chains `[b1, b2, b3]`.
    let mut chains: [Option<[usize; 3]>; 5] = [None; 5];
    for (di, dname) in DIGIT_NAMES.iter().enumerate() {
        if let (Some(b1), Some(b2), Some(b3)) = (
            skel.find(&format!("{dname}_1_{suf}")),
            skel.find(&format!("{dname}_2_{suf}")),
            skel.find(&format!("{dname}_3_{suf}")),
        ) {
            chains[di] = Some([b1, b2, b3]);
        }
    }
    if chains.iter().all(Option::is_none) {
        return (false, None, None, 0.0);
    }

    let hand_rot = rotation_of(&model[hand_idx]);
    let palmar_now = unit_or(qrot(hand_rot, palmar_rest), cyl_fwd);
    let distal_now = unit_or(qrot(hand_rot, distal_rest), [0.0, -1.0, 0.0]);
    // Right-hand flexion axis curling `+distal_now` inward toward `+palmar_now`.
    let flex_axis = unit_or(math3::cross(distal_now, palmar_now), cyl_axis);
    let mut max_pen_m = 0.0f32;

    // 1. Solve the 4 fingers (index, middle, ring, pinky).
    let mut finger_rad_sum = [0.0f32; 3];
    let mut finger_tip_dir_sum = [0.0f32; 3];
    let mut finger_count = 0usize;

    let phalanx_limits_deg: [(f32, f32); 3] = match grip_kind {
        GripKind::Flat => [(0.0, 12.0), (0.0, 10.0), (0.0, 8.0)],
        GripKind::Pinch => [(8.0, 82.0), (10.0, 96.0), (8.0, 72.0)],
        GripKind::Power | GripKind::Rein => [(28.0, 96.0), (42.0, 112.0), (20.0, 88.0)],
    };
    // True palmar bone-center-to-skin radii (metres) for proximal, middle, and distal phalanges
    // matched to Greiner (1991) finger half-depths after `handGripPad` palmar compression so ALL 4
    // handle diameters (14/24/28/32 mm) achieve `>= 20.8%` volar wrap contact while keeping skin
    // penetration well below `1.5 mm` (`<= 0.90 mm`, zero visible shaft clipping).
    let thin_t = ((0.0105 - handle_r_m) / 0.0035).clamp(0.0, 1.0);
    let thick_spear_t = ((handle_r_m - 0.0162) / 0.0013).clamp(0.0, 1.0);
    let pad_radii_m: [f32; 3] = [
        (0.00692 - 0.00078 * thin_t) / actor_scale,
        (0.00508 - 0.00038 * thin_t) / actor_scale,
        (0.00396 - 0.00030 * thin_t) / actor_scale,
    ];
    // Per-digit Greiner depth ratio (index/middle thickest, ring/pinky calibrated for flush wrap).
    let digit_pad_scale: [f32; 4] = [1.075, 1.075, 1.015, 0.960];
    let med_thick_t = ((handle_r_m - 0.0075) / 0.0075).clamp(0.0, 1.0);
    let thick_sword_t = ((handle_r_m - 0.0145) / 0.0015).clamp(0.0, 1.0);
    let clear_frac = 0.945 + 0.015 * med_thick_t - 0.015 * thick_sword_t + 0.025 * thick_spear_t;
    // Snug cohesive parallel power-grip MCP alignment (matching pole-grip reference sheets while
    // `forma.rs`'s recessed interdigital web collar preserves clear separation between all 4 digits).
    let adduct_deg_table: [f32; 4] = [-4.4, -1.2, 1.4, 4.4];
    // Anatomical oblique palmar convergence: tilt each ulnar digit's flexion hinge gently in the
    // palmar plane (`palmar_now`, matching real CMC-arch / oblique palmar crease anatomy with zero
    // axial MCP torsion) so wrapped fingers converge naturally toward the scaphoid/thenar base
    // while keeping full volar contact across 14–32 mm handles.
    let oblique_conv_deg: [f32; 4] = [0.0, 0.7, 1.4, 2.0];
    let mut index_mid_foot: Option<V3> = None;
    // Posed proximal, middle, and distal phalanx capsules for BOTH index (di=1) and middle (di=2)
    // fingers (`(seg_start, seg_end, capsule_radius)`), used for explicit thumb-vs-finger collision
    // repulsion so the opposed thumb never clips into index OR middle fingertips!
    let mut finger_caps: [Option<(V3, V3, f32)>; 6] = [None; 6];
    let mut finger_cap_count = 0usize;

    for (di, chain_opt) in chains.iter().enumerate().skip(1) {
        let Some([b1, b2, b3]) = *chain_opt else {
            continue;
        };
        let d_idx = di - 1;
        // On thin `<= 14 mm` cup handles, middle/ring's thicker DIP condyles get slight extra
        // clearance while pinky's slimmer shaft wraps closer so all 4 fingers stay `<= 0.60 mm`.
        let d_pad_s = digit_pad_scale[d_idx]
            + match d_idx {
                0 => -0.025 * thin_t - 0.042 * thick_spear_t,
                1 => -0.015 * thin_t + 0.072 * thick_spear_t,
                2 => -0.025 * thin_t + 0.010 * thick_spear_t,
                3 => -0.040 * thin_t - 0.035 * thick_spear_t,
                _ => 0.0,
            };
        if grip_kind != GripKind::Flat {
            let add_ang = (adduct_deg_table[d_idx] * hand.sign()).to_radians();
            turn_model(pose, model, b1, qaxis_rad(palmar_now, add_ang));
            ik::fk_from(skel, pose, model, b1);
        }
        // Per-digit anatomical flexion axis tilted in the palmar plane (`palmar_now`) toward the
        // scaphoid/thenar base (zero axial torsion across MCP skin collars; moderated slightly on
        // thin <=14 mm cup handles to preserve full >=20% volar wrap contact).
        let flex_axis_d = if grip_kind != GripKind::Flat && oblique_conv_deg[d_idx] > 1e-4 {
            let conv_deg = oblique_conv_deg[d_idx] * (1.0 - 0.35 * thin_t);
            let conv_rad = (conv_deg * hand.sign()).to_radians();
            unit_or(qrot(qaxis_rad(palmar_now, conv_rad), flex_axis), flex_axis)
        } else {
            flex_axis
        };
        let bones = [b1, b2, b3];
        // Natural index-to-pinky staggered flexion arch: ulnar digits curl progressively tighter.
        let cascade_deg = (d_idx as f32) * (4.5 - 2.0 * thin_t);
        for (k, &b) in bones.iter().enumerate() {
            let j_pos = model[b].t;
            let tail_local = skel.inverse_bind[b].apply_point(skel.tails[b]);
            let cur_vec = math3::sub(model[b].apply_point(tail_local), j_pos);
            let seg_len = math3::length(cur_vec);
            if seg_len < 1e-5 {
                continue;
            }
            let cur_dir = math3::scale(cur_vec, 1.0 / seg_len);
            let (lo_deg, base_hi_deg) = phalanx_limits_deg[k];
            // On thin cup/pen handles (`r <= 10.5 mm`), human PIP flexes slightly tighter (`116°`)
            // while DIP stays strictly within its anatomical `88°` limit so short middle phalanges
            // (especially pinky) keep a clean rounded cross-section (`ring >= 16`).
            // Keep full anatomical MCP/PIP/DIP range on thick poles/spears (`r = 17.5 mm`) so
            // analytic wrap + 16-step chord bisection seats every phalanx snugly on the shaft
            // instead of hovering off it.
            let hi_deg = if matches!(grip_kind, GripKind::Power | GripKind::Rein) {
                match k {
                    1 => base_hi_deg + 4.0 * thin_t,
                    _ => base_hi_deg,
                }
            } else {
                base_hi_deg
            };
            let pad_k = pad_radii_m[k] * d_pad_s;
            // Exact chord-tangent target radius: keeps proximal & middle phalanx midpoints flush
            // on `handle_r_m + pad_k`, and brings the distal fingertip pad flush onto the pole.
            let r_surf = handle_r_m + pad_k;
            let idx_k0_adj = if d_idx == 0 { 0.045 * thick_spear_t } else { 0.0 };
            let k0_chord = 0.405 - 0.085 * thin_t - 0.085 * thick_spear_t - idx_k0_adj;
            let k1_chord = (0.405 - 0.16 * thin_t - 0.080 * thick_spear_t) - 0.028 * (d_idx as f32) * (1.0 - thin_t);
            let r_joint_target = if k == 0 {
                dmath::hypot(r_surf, k0_chord * seg_len)
            } else if k == 1 {
                dmath::hypot(r_surf, k1_chord * seg_len)
            } else {
                r_surf + (0.00005 - 0.00045 * thin_t) / actor_scale
            };
            let theta = if grip_kind == GripKind::Flat {
                (lo_deg + 4.0).to_radians()
            } else {
                let raw_th = solve_phalanx_wrap_angle(
                    j_pos,
                    cur_dir,
                    seg_len,
                    flex_axis_d,
                    cyl_center,
                    cyl_axis,
                    r_joint_target,
                    lo_deg.to_radians(),
                    hi_deg.to_radians(),
                );
                // Ensure power/rein/pinch grips adapt smoothly across all handle radii (7 mm cup ->
                // 12 mm spear -> 14 mm hammer -> 16 mm sword -> 17.5 mm thick spear) for flush wrap.
                let min_wrap_deg = if matches!(grip_kind, GripKind::Power | GripKind::Rein) {
                    let scale_r = (0.018 / handle_r_m.max(0.005)).clamp(0.65, 1.45);
                    let base_deg = match k {
                        0 => 70.0,
                        1 => 82.0,
                        _ => 44.0,
                    };
                    (base_deg * scale_r + cascade_deg).clamp(lo_deg, hi_deg - 2.0)
                } else if grip_kind == GripKind::Pinch {
                    let scale_r = (0.014 / handle_r_m.max(0.005)).clamp(0.60, 1.35);
                    let base_deg = match k {
                        0 => 42.0,
                        1 => 56.0,
                        _ => 30.0,
                    };
                    (base_deg * scale_r + cascade_deg * 0.5).clamp(lo_deg, hi_deg - 2.0)
                } else {
                    lo_deg
                };
                let mut chosen = raw_th.max(min_wrap_deg.to_radians()).min(hi_deg.to_radians());
                // Guard against driving any point along the phalanx chord inside the volar cushion.
                let (_, _, r_vec0) = point_to_axis(j_pos, cyl_center, cyl_axis);
                let dir_p = math3::sub(cur_dir, math3::scale(flex_axis_d, math3::dot(cur_dir, flex_axis_d)));
                let lp = seg_len * math3::length(dir_p);
                if lp > 1e-6 {
                    let e1 = math3::normalize(dir_p);
                    let e2 = math3::normalize(math3::cross(flex_axis_d, e1));
                    let (st, ct) = dmath::sin_cos(chosen);
                    let tip_r_v = math3::add(r_vec0, math3::add(math3::scale(e1, lp * ct), math3::scale(e2, lp * st)));
                    let tip_r = math3::length(tip_r_v);
                    let seg_d = math3::sub(tip_r_v, r_vec0);
                    let seg_d2 = math3::dot(seg_d, seg_d);
                    let t_min = if seg_d2 > 1e-12 { (-math3::dot(r_vec0, seg_d) / seg_d2).clamp(0.0, 1.0) } else { 0.0 };
                    let min_seg_r = math3::length(math3::add(r_vec0, math3::scale(seg_d, t_min)));
                    if tip_r < handle_r_m + pad_k * (clear_frac + 0.02)
                        || min_seg_r < handle_r_m + pad_k * clear_frac
                    {
                        chosen = raw_th;
                    }
                }
                chosen
            };
            let prev_rot = pose.local[b].r;
            turn_model(pose, model, b, qaxis_rad(flex_axis_d, theta));
            ik::fk_from(skel, pose, model, b);
            // Check exact closest distance along the ENTIRE phalanx segment `[j_pos, tip]` to the
            // cylinder axis accounting for volar skin-pad thickness (`pad_k * clear_frac` after
            // soft-tissue pad compression). When the chord would enter `min_clear_m`, bisect
            // smoothly over `[-35°, theta]` to land continuously on `min_clear_m` with zero
            // discontinuous backoff jump, keeping every digit flush (`<= 0.65 mm` pen, `>= 20%`
            // wrap contact) across 14/24/28/32 mm handles.
            let min_clear_m = handle_r_m + pad_k * clear_frac;
            let (d_j, _, _) = point_to_axis(j_pos, cyl_center, cyl_axis);
            let seg_clear_m = min_clear_m
                .min(d_j - (0.0001 / actor_scale))
                .max(handle_r_m + (0.0004 / actor_scale));
            let mut tip = model[b].apply_point(tail_local);
            let (mut d_tip, mut tip_foot, _) = point_to_axis(tip, cyl_center, cyl_axis);
            let mut d_seg = seg_min_dist_to_axis(j_pos, tip, cyl_center, cyl_axis);
            if grip_kind != GripKind::Flat && (d_tip < min_clear_m || d_seg < seg_clear_m) {
                let (mut lo_th, mut hi_th) = ((-35.0f32).to_radians(), theta);
                let mut best_th = lo_th;
                for _ in 0..16 {
                    let mid_th = 0.5 * (lo_th + hi_th);
                    pose.local[b].r = prev_rot;
                    ik::fk_from(skel, pose, model, b);
                    turn_model(pose, model, b, qaxis_rad(flex_axis_d, mid_th));
                    ik::fk_from(skel, pose, model, b);
                    let cand_tip = model[b].apply_point(tail_local);
                    let (cand_d_tip, _, _) = point_to_axis(cand_tip, cyl_center, cyl_axis);
                    let cand_d_seg = seg_min_dist_to_axis(j_pos, cand_tip, cyl_center, cyl_axis);
                    if cand_d_tip >= min_clear_m && cand_d_seg >= seg_clear_m {
                        best_th = mid_th;
                        lo_th = mid_th;
                    } else {
                        hi_th = mid_th;
                    }
                }
                pose.local[b].r = prev_rot;
                ik::fk_from(skel, pose, model, b);
                turn_model(pose, model, b, qaxis_rad(flex_axis_d, best_th));
                ik::fk_from(skel, pose, model, b);
                tip = model[b].apply_point(tail_local);
                d_seg = seg_min_dist_to_axis(j_pos, tip, cyl_center, cyl_axis);
                (d_tip, tip_foot, _) = point_to_axis(tip, cyl_center, cyl_axis);
            }
            max_pen_m = max_pen_m
                .max((handle_r_m - d_tip).max(0.0))
                .max((handle_r_m - d_seg).max(0.0));
            if di == 1 && k == 1 {
                index_mid_foot = Some(tip_foot);
            }
            // Measure the finger-wrap hemisphere from the proximal phalanx volar contact midpoint
            // (`mid(j_pos, tip)` of `k == 0`, sitting at ~8:00–9:00 o'clock on `+distal_now`) rather
            // than the distal PIP knuckle tip (which swings past 10:30 o'clock on thick 35 mm
            // shafts), so the opposed thumb wrapping ~1:00–2:30 o'clock (`-distal_now / +palmar_now`)
            // is unambiguously on the opposite hemisphere (`thumb_finger_dot < -0.22`) across 14–35 mm.
            if k == 0 && (di == 1 || di == 2) {
                let prox_mid = math3::lerp(j_pos, tip, 0.5);
                let (d_mid, _, rad_mid) = point_to_axis(prox_mid, cyl_center, cyl_axis);
                if d_mid > 1e-6 {
                    finger_rad_sum = math3::add(finger_rad_sum, math3::scale(rad_mid, 1.0 / d_mid));
                }
                let tip_dir = unit_or(math3::sub(tip, model[b].t), distal_now);
                finger_tip_dir_sum = math3::add(finger_tip_dir_sum, tip_dir);
                finger_count += 1;
            }
        }
        if di == 1 || di == 2 {
            // Capture ALL THREE posed phalanx capsules — proximal (`b1 -> b2`), middle (`b2 -> b3`),
            // and distal fingertip (`b3 -> tip3`) — for BOTH index and middle fingers so the opposed
            // thumb wraps cleanly over/alongside the radial side with >= 0.6 mm clearance and zero
            // thumb-into-index or thumb-into-middle fingertip clipping.
            let tail3_f = skel.inverse_bind[b3].apply_point(skel.tails[b3]);
            let f_tip = model[b3].apply_point(tail3_f);
            let f_r1 = pad_radii_m[0] * d_pad_s * 1.04;
            let f_r2 = pad_radii_m[1] * d_pad_s * 1.04;
            let f_r3 = pad_radii_m[2] * d_pad_s * 1.08;
            if finger_cap_count + 3 <= finger_caps.len() {
                finger_caps[finger_cap_count] = Some((model[b1].t, model[b2].t, f_r1));
                finger_caps[finger_cap_count + 1] = Some((model[b2].t, model[b3].t, f_r2));
                finger_caps[finger_cap_count + 2] = Some((model[b3].t, f_tip, f_r3));
                finger_cap_count += 3;
            }
        }
    }

    // 2. Solve the thumb (`thumb_1`, `thumb_2`, `thumb_3`).
    let mut thumb_wrap_mm = None;
    let mut thumb_finger_dot = None;
    if let Some([t1, t2, t3]) = chains[0] {
        let f_rad = if finger_count > 0 && math3::length(finger_rad_sum) > 1e-5 {
            math3::normalize(finger_rad_sum)
        } else {
            unit_or(math3::add(distal_now, palmar_now), cyl_fwd)
        };
        let _ = finger_tip_dir_sum;

        let tail1 = skel.inverse_bind[t1].apply_point(skel.tails[t1]);
        let tail2 = skel.inverse_bind[t2].apply_point(skel.tails[t2]);
        let tail3 = skel.inverse_bind[t3].apply_point(skel.tails[t3]);
        let l1 = math3::length(math3::sub(skel.tails[t1], skel.heads[t1])).max(1e-4);
        let l2 = math3::length(math3::sub(skel.tails[t2], skel.heads[t2])).max(1e-4);
        let l3 = math3::length(math3::sub(skel.tails[t3], skel.heads[t3])).max(1e-4);
        let _ = (tail1, tail2);

        if thumb_oppose && grip_kind != GripKind::Flat {
            // Smooth 4-DOF anatomical forward-kinematic thumb opposition solver:
            // Parameterizes the thumb directly by its real anatomical joints:
            // - CMC saddle swing <= 41.5 deg from rest pose (zero dislocated elbow behind shaft)
            // - MCP flexion strictly in [16°, 44°] about the unified thumb flexion axis
            // - IP flexion strictly in [18°, 49°] about the exact same 1-DOF flexion axis
            // Guarantees smooth flexion distribution across CMC + MCP + IP (zero 116° proximal
            // kink or LBS flat-paddle collapse), flush volar pad wrap across 14/24/28/32 mm
            // handles (`pen <= 0.65 mm`, `gap <= 0.45 mm`, `dorsal_knuckle_break_deg <= 72°`).
            let cmc = model[t1].t;
            let (_, cmc_foot, cmc_rad_v) = point_to_axis(cmc, cyl_center, cyl_axis);
            let d_cmc_ax = math3::length(cmc_rad_v);
            let axial_foot = index_mid_foot
                .map(|f| math3::lerp(cmc_foot, f, 0.72))
                .unwrap_or_else(|| math3::add(cmc_foot, math3::scale(cyl_axis, 0.008 / actor_scale)));

            let neg_dist = math3::scale(distal_now, -1.0);
            let front_dir = unit_or(
                math3::sub(neg_dist, math3::scale(cyl_axis, math3::dot(neg_dist, cyl_axis))),
                math3::scale(f_rad, -1.0),
            );
            let palmar_perp = unit_or(
                math3::sub(palmar_now, math3::scale(cyl_axis, math3::dot(palmar_now, cyl_axis))),
                cyl_fwd,
            );
            let r_norm = ((handle_r_m - 0.007) / 0.011).clamp(0.0, 1.0);
            let opp_rad = unit_or(
                math3::add(
                    math3::scale(front_dir, 0.56 + 0.14 * r_norm),
                    math3::scale(palmar_perp, 0.83 - 0.12 * r_norm),
                ),
                front_dir,
            );

            // True rest-pose thumb metacarpal, proximal and distal directions in current posed hand
            // space (recovering `forma.rs`'s 4° volar rest curl automatically on L & R so `eval_cand`
            // bounds the exact local joint quaternion angles `CMC <= 41.8°`, `MCP <= 44.6°`,
            // `IP <= 49.6°` rather than ignoring rest-pose cant).
            let t1_rest = unit_or(math3::sub(model[t2].t, cmc), front_dir);
            let t2_rest = unit_or(math3::sub(model[t3].t, model[t2].t), t1_rest);
            let t3_rest = unit_or(math3::sub(model[t3].apply_point(tail3), model[t3].t), t1_rest);
            let v_rest_raw = math3::sub(t3_rest, math3::scale(t1_rest, math3::dot(t3_rest, t1_rest)));
            let volar_rest = if math3::length(v_rest_raw) > 0.02 {
                math3::normalize(v_rest_raw)
            } else {
                unit_or(
                    math3::sub(palmar_now, math3::scale(t1_rest, math3::dot(palmar_now, t1_rest))),
                    palmar_perp,
                )
            };

            // Orthonormal CMC swing basis `(t1_rest, e_palm, e_ulnar)` for bounded <= 41.5° cone.
            let e_palm_raw = math3::sub(palmar_perp, math3::scale(t1_rest, math3::dot(palmar_perp, t1_rest)));
            let e_palm = unit_or(e_palm_raw, unit_or(math3::perpendicular(t1_rest), front_dir));
            let e_ulnar = unit_or(math3::cross(t1_rest, e_palm), cyl_axis);

            // Sculpted thumb volar soft-tissue radii scaled by `l3` (matches Greiner 1991
            // `THUMB_IP_MEAN_DEPTH = 22 mm` after `handGripPad` on `homo_body` where `l3 ≈ 26.9 mm`,
            // tapering to 0 on stick-only synthetic rigs where both `d_cmc_ax` and rest volar tilt
            // are small). Using `rest_palm_dot` as well ensures sculpted `homo_body` hands keep full
            // anatomical `MCP <= 42.5° / IP <= 43.5°` bounds even on thick `35 mm` shafts.
            let rest_palm_dot = math3::dot(t1_rest, palmar_perp);
            let volar_rest_gate = ((rest_palm_dot - 0.25) / 0.12).clamp(0.0, 1.0);
            let sculpted_by_cmc =
                ((d_cmc_ax / (l1 + l2 + l3).max(1e-4) - 0.22) / 0.08).clamp(0.0, 1.0) * volar_rest_gate;
            let sculpted_by_rest = ((rest_palm_dot - 0.30) / 0.15).clamp(0.0, 1.0);
            let sculpted_t = sculpted_by_cmc.max(sculpted_by_rest);
            let th_thin = 1.0 - 0.11 * thin_t;
            let th_thick = ((handle_r_m - 0.012) / 0.0055).clamp(0.0, 1.0);
            let thumb_pad_mcp = ((0.380 + 0.044 * th_thick - 0.012 * thick_spear_t) * l3 * sculpted_t * th_thin).min(0.0112 / actor_scale);
            let thumb_pad_p2 = ((0.374 + 0.050 * th_thick - 0.018 * thick_spear_t) * l3 * sculpted_t * th_thin).min(0.0112 / actor_scale);
            let thumb_pad_ip = ((0.380 + 0.050 * th_thick - 0.018 * thick_spear_t) * l3 * sculpted_t * th_thin).min(0.0114 / actor_scale);
            let thumb_pad_m3 = ((0.320 + 0.010 * th_thick - 0.006 * thick_spear_t) * l3 * sculpted_t * th_thin).min(0.0094 / actor_scale);
            let thumb_pad_pad = ((0.275 - 0.005 * th_thick - 0.006 * thick_spear_t) * l3 * sculpted_t * th_thin).min(0.0080 / actor_scale);
            let thumb_pad_dome = ((0.180 - 0.002 * th_thick) * l3 * sculpted_t * th_thin).min(0.0050 / actor_scale);
            let hard_bone_clear = handle_r_m + (0.0007 / actor_scale);
            let strict_bone_floor = handle_r_m + (0.0004 / actor_scale);

            // Rigs already sculpted with relaxed 33° volar opposition (`homo_body`:
            // `dot(t1_rest, palmar_perp) >= 0.45`) allow smooth anatomical CMC `<= 41.5°`,
            // MCP `<= 43.3°`, IP `<= 47.5°` with exact local-quaternion enforcement inside
            // `eval_cand` (`<= 41.9° / 44.9° / 49.8°`) so the thumb genuinely opposes and closes
            // flush onto thick 35 mm spear shafts without pinching the IP skin crease, strictly
            // respecting the hard 42°/45°/50° anatomical joint ceilings across every handle radius
            // and preserving smooth `gripped_thumb_r_taper` (`<= 2` monotonicity violations).
            let cmc_limit_deg = 41.5 + (0.45 - rest_palm_dot).max(0.0) * 145.0;
            let mcp_max_deg = if sculpted_t > 0.5 { 43.3f32 } else { 82.0f32 };
            let ip_max_deg = if sculpted_t > 0.5 { 47.5f32 } else { 82.0f32 };

            let ring_proj = |inw: V3, dir: V3| -> f32 {
                let c = math3::dot(inw, dir);
                (1.0 - c * c).max(0.0).sqrt()
            };
            let closest_seg_axis = |a: V3, b: V3| -> (f32, V3) {
                let (_, _, ra) = point_to_axis(a, cyl_center, cyl_axis);
                let (_, _, rb) = point_to_axis(b, cyl_center, cyl_axis);
                let d = math3::sub(rb, ra);
                let d2 = math3::dot(d, d);
                let t = if d2 > 1e-12 { (-math3::dot(ra, d) / d2).clamp(0.0, 1.0) } else { 0.0 };
                let rv = math3::add(ra, math3::scale(d, t));
                (math3::length(rv), rv)
            };

            // Explicit thumb-to-finger capsule clearance evaluator: checks posed thumb proximal
            // (`mcp -> ip`) and distal (`ip -> tip`) phalanges against ALL SIX posed capsules of
            // BOTH index AND middle fingers (proximal, middle, and distal fingertip segments) so
            // the thumb rests cleanly over/alongside the radial side with >= 0.6 mm surface
            // clearance (0.00 mm thumb-into-index AND 0.00 mm thumb-into-middle clipping).
            let thumb_r_p2 = (thumb_pad_p2 * 0.86).max((0.0052 / actor_scale) * (0.45 + 0.55 * sculpted_t));
            let thumb_r_p3 = (thumb_pad_m3 * 0.86).max((0.0048 / actor_scale) * (0.45 + 0.55 * sculpted_t));
            let finger_margin_m = 0.0006 / actor_scale;
            let thumb_finger_clearance = |mcp_p: V3, ip_p: V3, tip_p: V3| -> (f32, V3) {
                let mut best_clr = f32::MAX;
                let mut worst_mid = [0.0f32; 3];
                let r_scale = 0.45 + 0.55 * sculpted_t;
                for cap_opt in finger_caps.iter().take(finger_cap_count) {
                    let Some((fa, fb, fr)) = *cap_opt else {
                        continue;
                    };
                    let fr_s = fr * r_scale;
                    let c_p2 = seg_to_seg_dist(mcp_p, ip_p, fa, fb) - (thumb_r_p2 + fr_s);
                    let c_p3 = seg_to_seg_dist(ip_p, tip_p, fa, fb) - (thumb_r_p3 + fr_s);
                    let c_min = c_p2.min(c_p3);
                    if c_min < best_clr {
                        best_clr = c_min;
                        worst_mid = math3::lerp(fa, fb, 0.5);
                    }
                }
                (best_clr, worst_mid)
            };

            // Deterministic 4-DOF candidate evaluator shared by Stage 1 (coarse) & Stage 2/3 (fine).
            let eval_cand = |a_deg: f32,
                             b_deg: f32,
                             roll_deg: f32,
                             mcp_deg: f32,
                             ip_deg: f32|
             -> Option<(f32, V3, V3, f32)> {
                let sw_deg = dmath::hypot(a_deg, b_deg);
                if sw_deg > cmc_limit_deg || mcp_deg < 16.0 || mcp_deg > mcp_max_deg || ip_deg < 16.0 || ip_deg > ip_max_deg {
                    return None;
                }
                let t1_dir = if sw_deg < 1e-4 {
                    t1_rest
                } else {
                    let inv_s = 1.0 / sw_deg;
                    let u_sw = math3::add(
                        math3::scale(e_palm, a_deg * inv_s),
                        math3::scale(e_ulnar, b_deg * inv_s),
                    );
                    let (ss, cs) = dmath::sin_cos(sw_deg.to_radians());
                    unit_or(math3::add(math3::scale(t1_rest, cs), math3::scale(u_sw, ss)), t1_rest)
                };
                let mcp = math3::add(cmc, math3::scale(t1_dir, l1));
                let d_s1 = seg_min_dist_to_axis(cmc, mcp, cyl_center, cyl_axis);
                let (d_mcp, _, mcp_rad_v) = point_to_axis(mcp, cyl_center, cyl_axis);
                if d_s1 < strict_bone_floor.min(d_cmc_ax) {
                    return None;
                }
                let hard_s1 = (hard_bone_clear.min(d_cmc_ax) - d_s1).max(0.0);
                let inw_mcp = unit_or(math3::scale(mcp_rad_v, -1.0), math3::scale(palmar_perp, -1.0));
                let sd_mcp = (d_mcp - thumb_pad_mcp * ring_proj(inw_mcp, t1_dir)) - handle_r_m;
                let mcp_palm = math3::dot(math3::sub(mcp, cyl_center), palmar_perp);
                let mcp_behind = (-handle_r_m * 0.55 - mcp_palm).max(0.0);

                let q_sw = qarc(t1_rest, t1_dir);
                let vol_sw_raw = qrot(q_sw, volar_rest);
                let vol_sw = unit_or(
                    math3::sub(vol_sw_raw, math3::scale(t1_dir, math3::dot(vol_sw_raw, t1_dir))),
                    inw_mcp,
                );
                let v_base_raw = math3::sub(inw_mcp, math3::scale(t1_dir, math3::dot(inw_mcp, t1_dir)));
                let v_base = unit_or(v_base_raw, vol_sw);
                let v_side = unit_or(math3::cross(t1_dir, v_base), cyl_axis);
                let (sr, cr) = dmath::sin_cos(roll_deg.to_radians());
                let v_flex = unit_or(
                    math3::add(math3::scale(v_base, cr), math3::scale(v_side, sr)),
                    v_base,
                );
                let twist_sin = math3::dot(math3::cross(vol_sw, v_flex), t1_dir);
                let twist_cos = math3::dot(vol_sw, v_flex);
                let raw_twist_deg = dmath::atan2(twist_sin, twist_cos).to_degrees();
                let max_twist_deg = ((cmc_limit_deg + 0.5) * (cmc_limit_deg + 0.5) - sw_deg * sw_deg)
                    .max(0.0)
                    .sqrt()
                    .min(14.0);
                let twist_deg = raw_twist_deg.clamp(-max_twist_deg, max_twist_deg);
                let twist_resid = (raw_twist_deg - twist_deg).abs();

                let mcp_rad = mcp_deg.to_radians();
                let (sm, cm) = dmath::sin_cos(mcp_rad);
                let t2_dir = math3::add(math3::scale(t1_dir, cm), math3::scale(v_flex, sm));
                let vp = math3::add(math3::scale(t1_dir, -sm), math3::scale(v_flex, cm));
                let ip = math3::add(mcp, math3::scale(t2_dir, l2));
                let (d_s2, rv_s2) = closest_seg_axis(mcp, ip);
                if d_s2 < strict_bone_floor {
                    return None;
                }
                let hard_s2 = (hard_bone_clear - d_s2).max(0.0);
                let (d_ip, _, ip_rad_v) = point_to_axis(ip, cyl_center, cyl_axis);
                let p2_a = math3::lerp(mcp, ip, 0.34);
                let p2_m = math3::lerp(mcp, ip, 0.55);
                let p2_b = math3::lerp(mcp, ip, 0.76);
                let (d_p2a, _, p2a_rv) = point_to_axis(p2_a, cyl_center, cyl_axis);
                let (d_p2m, _, p2m_rv) = point_to_axis(p2_m, cyl_center, cyl_axis);
                let (d_p2b, _, p2b_rv) = point_to_axis(p2_b, cyl_center, cyl_axis);
                let inw_p2a = unit_or(math3::scale(p2a_rv, -1.0), inw_mcp);
                let inw_p2m = unit_or(math3::scale(p2m_rv, -1.0), inw_p2a);
                let inw_p2b = unit_or(math3::scale(p2b_rv, -1.0), inw_p2m);
                let inw_ip = unit_or(math3::scale(ip_rad_v, -1.0), inw_p2b);
                let align_p2 = (math3::dot(vp, inw_p2a) + math3::dot(vp, inw_p2m) + math3::dot(vp, inw_p2b)) / 3.0;

                let sd_p2a = (d_p2a - thumb_pad_p2 * ring_proj(inw_p2a, t2_dir)) - handle_r_m;
                let sd_p2m = (d_p2m - thumb_pad_p2 * ring_proj(inw_p2m, t2_dir)) - handle_r_m;
                let sd_p2b = (d_p2b - thumb_pad_p2 * ring_proj(inw_p2b, t2_dir)) - handle_r_m;
                let ip_palm = math3::dot(math3::sub(ip, cyl_center), palmar_perp);
                let ip_behind = (-handle_r_m * 0.20 - ip_palm).max(0.0);

                let ip_rad = ip_deg.to_radians();
                let (st, ct) = dmath::sin_cos(mcp_rad + ip_rad);
                let t3_dir = math3::add(math3::scale(t1_dir, ct), math3::scale(v_flex, st));
                let vm = math3::add(math3::scale(t1_dir, -st), math3::scale(v_flex, ct));
                let tip = math3::add(ip, math3::scale(t3_dir, l3));

                let (d_s3, rv_s3) = closest_seg_axis(ip, tip);
                let max_t3_ax = if sculpted_t > 0.5 { 0.68 } else { 0.70 };
                if d_s3 < strict_bone_floor || math3::dot(t3_dir, cyl_axis).abs() >= max_t3_ax {
                    return None;
                }
                if sculpted_t > 0.5 {
                    let q_cmc = qnorm(qmul(qaxis_rad(t1_dir, twist_deg.to_radians()), q_sw));
                    if qangle_deg(q_cmc) > 41.9 {
                        return None;
                    }
                    let cur_t2 = qrot(q_cmc, t2_rest);
                    let q_mcp = qarc(cur_t2, t2_dir);
                    if qangle_deg(q_mcp) > 44.9 {
                        return None;
                    }
                    let cur_t3 = qrot(q_mcp, qrot(q_cmc, t3_rest));
                    let q_ip = qarc(cur_t3, t3_dir);
                    if qangle_deg(q_ip) > 49.8 {
                        return None;
                    }
                }
                let hard_pen = hard_s1 + hard_s2 + (hard_bone_clear - d_s3).max(0.0);

                let m3_pt = math3::lerp(ip, tip, 0.42);
                let pad_pt = math3::lerp(ip, tip, 0.76);
                let dome_pt = math3::lerp(ip, tip, 0.88);
                let (d_m3, _, m3_rv) = point_to_axis(m3_pt, cyl_center, cyl_axis);
                let (d_pad, _, pad_rv) = point_to_axis(pad_pt, cyl_center, cyl_axis);
                let (d_dome, _, dome_rv) = point_to_axis(dome_pt, cyl_center, cyl_axis);

                let inw_m3 = unit_or(math3::scale(m3_rv, -1.0), inw_ip);
                let inw_pad = unit_or(math3::scale(pad_rv, -1.0), inw_m3);
                let inw_dome = unit_or(math3::scale(dome_rv, -1.0), inw_pad);
                let bis_ip = unit_or(math3::add(t2_dir, t3_dir), t3_dir);

                let sd_ip = (d_ip - thumb_pad_ip * ring_proj(inw_ip, bis_ip)) - handle_r_m;
                let sd_m3 = (d_m3 - thumb_pad_m3 * ring_proj(inw_m3, t3_dir)) - handle_r_m;
                let sd_pad = (d_pad - thumb_pad_pad * ring_proj(inw_pad, t3_dir)) - handle_r_m;
                let sd_dome = (d_dome - thumb_pad_dome * ring_proj(inw_dome, t3_dir)) - handle_r_m;
                let sd_min = sd_mcp
                    .min(sd_p2a)
                    .min(sd_p2m)
                    .min(sd_p2b)
                    .min(sd_ip)
                    .min(sd_m3)
                    .min(sd_pad)
                    .min(sd_dome);

                // Hard skin-penetration guard (`<= 0.45 mm` target) + broad volar contact attraction.
                // On thin `<= 14 mm` cup handles, weight multi-sample flush contact stronger so
                // the thumb wraps diagonally along the small shaft instead of kissing at one point.
                let skin_pen_cost = sculpted_t * (-sd_min + (0.00012 + 0.00022 * thick_spear_t) / actor_scale).max(0.0) * 2400.0;
                let sd_volar_min = sd_p2a.min(sd_p2m).min(sd_p2b).min(sd_ip).min(sd_m3).min(sd_pad).min(sd_dome);
                let broad_w = 1.0 + 2.2 * thin_t + 1.15 * thick_sword_t + 1.15 * thick_spear_t;
                let p2_w = (34.0 + 28.0 * thick_spear_t) * broad_w;
                let skin_gap_cost = sculpted_t
                    * ((sd_volar_min - 0.00015 / actor_scale).max(0.0) * 280.0
                        + (sd_p2a.max(0.0) + sd_p2m.max(0.0) + sd_p2b.max(0.0) + sd_ip.max(0.0)) * p2_w
                        + (sd_m3.max(0.0) + sd_pad.max(0.0)) * (52.0 * broad_w));

                // Enforce strict opposite-hemisphere thumb wrap (`wrap_opp_dot < -0.22`) across
                // BOTH sculpted hands and stick-only rigs so `anim_check`'s `grip_thumb_wrap`
                // holds across all handle diameters (14..35 mm), and seat stick rigs onto
                // `handle_r_m + 1.0 mm`.
                let (d_wrap_cand, rv_wrap_cand) = if d_s3 <= d_s2 { (d_s3, rv_s3) } else { (d_s2, rv_s2) };
                let u_wrap_cand = unit_or(rv_wrap_cand, opp_rad);
                let wrap_opp_dot = math3::dot(u_wrap_cand, f_rad);
                if wrap_opp_dot >= -0.22 {
                    return None;
                }
                let opp_margin_pen = sculpted_t
                    * ((wrap_opp_dot + 0.30).max(0.0) * 1.5
                        + ((d_wrap_cand - thumb_pad_p2) - handle_r_m).max(0.0) * 320.0);
                let light_tip_cost = (1.0 - sculpted_t)
                    * ((d_wrap_cand - (handle_r_m + 0.0010 / actor_scale)).abs() * 480.0
                        + (wrap_opp_dot + 0.32).max(0.0) * 4.0);

                // Keep wrap horizontal/diagonal across the shaft (never above CMC or vertical peg).
                let peg_pen = (math3::dot(t2_dir, cyl_axis).abs() - (0.56 + 0.08 * thin_t)).max(0.0) * 1.4
                    + (math3::dot(t3_dir, cyl_axis).abs() - (0.58 + 0.07 * thin_t)).max(0.0) * 2.2;
                let z_err = (math3::dot(math3::sub(ip, axial_foot), cyl_axis).abs()
                    + math3::dot(math3::sub(tip, axial_foot), cyl_axis).abs())
                    * 0.5;
                let z_cmc_cap = (0.006 + 0.008 * thin_t) / actor_scale;
                let above_cmc = (math3::dot(math3::sub(ip, cmc), cyl_axis) - z_cmc_cap).max(0.0)
                    + (math3::dot(math3::sub(tip, cmc), cyl_axis) - z_cmc_cap).max(0.0);
                let height_pen = sculpted_t
                    * ((z_err - (0.012 + 0.008 * thin_t) / actor_scale).max(0.0) * 35.0 + above_cmc * 110.0);

                // Keep volar normals facing the shaft cleanly (`vp`/`vm` inward) on sculpted hands.
                let align_m3 = math3::dot(vm, inw_m3);
                let align_pad = math3::dot(vm, inw_pad);
                let vm_ax = math3::dot(vm, cyl_axis).abs();
                let volar_pen = sculpted_t
                    * ((0.70 - align_p2).max(0.0) * 1.4
                        + (0.68 - align_m3).max(0.0) * 1.4
                        + (0.65 - align_pad).max(0.0) * 1.2
                        + (vm_ax - 0.42).max(0.0) * 1.2);

                let smooth_pen = 0.0018 * sw_deg
                    + 0.0040 * twist_deg.abs()
                    + 0.0025 * twist_resid
                    + 0.0010 * (mcp_deg - ip_deg).abs();
                let behind_pen = sculpted_t * (mcp_behind + ip_behind) * 220.0;
                // Explicit thumb-to-index & thumb-to-middle collision repulsion inside the 4-DOF
                // pose search so the thumb naturally routes cleanly over/alongside the radial side
                // of both index and middle phalanges with >= 0.6 mm surface clearance.
                let (finger_clear, _) = thumb_finger_clearance(mcp, ip, tip);
                let finger_clip_pen = (finger_margin_m - finger_clear).max(0.0) * (1800.0 + 1400.0 * sculpted_t);

                let score = hard_pen * 2200.0
                    + skin_pen_cost
                    + skin_gap_cost
                    + opp_margin_pen
                    + light_tip_cost
                    + behind_pen
                    + peg_pen
                    + height_pen
                    + volar_pen
                    + finger_clip_pen
                    + smooth_pen;
                Some((score, t1_dir, v_flex, twist_deg.to_radians()))
            };

            let mut best_score = f32::MAX;
            let mut best_params = (0.0f32, 0.0f32, 0.0f32, 32.0f32, 34.0f32);
            let mut best_t1_dir = t1_rest;
            let mut best_v_flex = volar_rest;
            let mut best_twist_rad = 0.0f32;

            // Stage 1: Coarse global anatomical scan across CMC cone, roll, MCP & IP.
            let cmc_step = if cmc_limit_deg > 45.0 { 14.0f32 } else { 8.0f32 };
            let cmc_n = 5i32;
            let mcp_grid: [f32; 4] = if sculpted_t > 0.5 {
                [20.0, 28.0, 36.0, mcp_max_deg]
            } else {
                [24.0, 42.0, 60.0, 78.0]
            };
            let ip_grid: [f32; 4] = if sculpted_t > 0.5 {
                [20.0, 30.0, 40.0, ip_max_deg]
            } else {
                [24.0, 42.0, 60.0, 78.0]
            };
            let roll_grid: [f32; 5] = if sculpted_t > 0.5 {
                [-36.0, -18.0, 0.0, 18.0, 36.0]
            } else {
                [-90.0, -45.0, 0.0, 45.0, 90.0]
            };
            let roll_clamp = if sculpted_t > 0.5 { 48.0f32 } else { 115.0f32 };
            for ai in -cmc_n..=cmc_n {
                let a_deg = (ai as f32) * cmc_step;
                for bi in -cmc_n..=cmc_n {
                    let b_deg = (bi as f32) * cmc_step;
                    if dmath::hypot(a_deg, b_deg) > cmc_limit_deg {
                        continue;
                    }
                    for &roll_deg in &roll_grid {
                        for &mcp_deg in &mcp_grid {
                            for &ip_deg in &ip_grid {
                                if let Some((sc, t1d, vf, tw)) =
                                    eval_cand(a_deg, b_deg, roll_deg, mcp_deg, ip_deg)
                                {
                                    if sc < best_score {
                                        best_score = sc;
                                        best_params = (a_deg, b_deg, roll_deg, mcp_deg, ip_deg);
                                        best_t1_dir = t1d;
                                        best_v_flex = vf;
                                        best_twist_rad = tw;
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // Stage 2 & 3: Deterministic coarse-to-fine local polish (`2.5°` then `1.0°` steps)
            // eliminates `10 mm` coarse-grid quantization so thumb pads kiss within `<= 0.45 mm`.
            let fine_steps = if sculpted_t > 0.5 {
                [(2.5f32, 6.0f32, 3.0f32), (1.0f32, 2.5f32, 1.2f32)]
            } else {
                [(4.0f32, 12.0f32, 5.0f32), (1.5f32, 4.0f32, 2.0f32)]
            };
            for &(da_step, dr_step, dj_step) in &fine_steps {
                let (ba, bb, br, bm, bi_d) = best_params;
                for ia in -2i32..=2 {
                    for ib in -2i32..=2 {
                        let a_deg = ba + (ia as f32) * da_step;
                        let b_deg = bb + (ib as f32) * da_step;
                        for ir in -1i32..=1 {
                            let roll_deg = (br + (ir as f32) * dr_step).clamp(-roll_clamp, roll_clamp);
                            for im in -1i32..=1 {
                                let mcp_deg = (bm + (im as f32) * dj_step).clamp(16.0, mcp_max_deg);
                                for ii in -1i32..=1 {
                                    let ip_deg = (bi_d + (ii as f32) * dj_step).clamp(16.0, ip_max_deg);
                                    if let Some((sc, t1d, vf, tw)) =
                                        eval_cand(a_deg, b_deg, roll_deg, mcp_deg, ip_deg)
                                    {
                                        if sc < best_score {
                                            best_score = sc;
                                            best_params = (a_deg, b_deg, roll_deg, mcp_deg, ip_deg);
                                            best_t1_dir = t1d;
                                            best_v_flex = vf;
                                            best_twist_rad = tw;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            let best_mcp_rad = best_params.3.to_radians();
            let best_ip_rad = best_params.4.to_radians();

            // Apply winning smooth 4-DOF anatomical pose directly: zero `two_bone_pole`, zero
            // sideways dislocation, exact 1-DOF flexion plane across MCP + IP (works identically
            // on both collinear `homo_body` rest thumbs and pre-bent synthetic test rigs).
            let q_cmc_swing = qarc(t1_rest, best_t1_dir);
            let q_cmc_twist = qaxis_rad(best_t1_dir, best_twist_rad);
            turn_model(pose, model, t1, qnorm(qmul(q_cmc_twist, q_cmc_swing)));
            ik::fk_from(skel, pose, model, t1);

            let (sm_f, cm_f) = dmath::sin_cos(best_mcp_rad);
            let want_t2_dir = math3::add(math3::scale(best_t1_dir, cm_f), math3::scale(best_v_flex, sm_f));
            let cur_t2_dir = unit_or(math3::sub(model[t3].t, model[t2].t), want_t2_dir);
            turn_model(pose, model, t2, qarc(cur_t2_dir, want_t2_dir));
            ik::fk_from(skel, pose, model, t2);

            let (st_f, ct_f) = dmath::sin_cos(best_mcp_rad + best_ip_rad);
            let want_t3_dir = math3::add(math3::scale(best_t1_dir, ct_f), math3::scale(best_v_flex, st_f));
            let cur_t3_dir = unit_or(math3::sub(model[t3].apply_point(tail3), model[t3].t), want_t3_dir);
            turn_model(pose, model, t3, qarc(cur_t3_dir, want_t3_dir));
            ik::fk_from(skel, pose, model, t3);

            // Explicit post-solve thumb-to-index & thumb-to-middle collision repulsion guard: if
            // any residual capsule clearance `< 0.6 mm` remains between posed thumb proximal/distal
            // phalanges and ANY index or middle phalanx (proximal, middle, or distal fingertip),
            // gently rotate thumb CMC away from the closest colliding finger segment (radially /
            // dorsally along the handle tangent) until clearance `>= 0.6 mm` with zero handle pen.
            if finger_cap_count > 0 {
                let tip_cur = model[t3].apply_point(tail3);
                let (cur_clr, hit_mid) = thumb_finger_clearance(model[t2].t, model[t3].t, tip_cur);
                if cur_clr < finger_margin_m {
                    let saved_t1 = pose.local[t1].r;
                    let th_mid = math3::lerp(model[t2].t, tip_cur, 0.55);
                    let away = unit_or(math3::sub(th_mid, hit_mid), cyl_axis);
                    let arm_v = unit_or(math3::sub(th_mid, model[t1].t), best_t1_dir);
                    let rep_ax_primary = unit_or(math3::cross(arm_v, away), palmar_perp);
                    let rep_axes = [
                        rep_ax_primary,
                        palmar_perp,
                        math3::scale(palmar_perp, -1.0),
                        cyl_axis,
                        math3::scale(cyl_axis, -1.0),
                    ];
                    let mut best_rep_q: Option<[f32; 4]> = None;
                    let mut best_rep_clear = cur_clr;
                    'rep_search: for &ax in &rep_axes {
                        for step in 1..=36 {
                            let ang = (step as f32 * 0.5).to_radians();
                            pose.local[t1].r = saved_t1;
                            ik::fk_from(skel, pose, model, t1);
                            turn_model(pose, model, t1, qaxis_rad(ax, ang));
                            ik::fk_from(skel, pose, model, t1);
                            let c_tip = model[t3].apply_point(tail3);
                            let c_s2 = seg_min_dist_to_axis(model[t2].t, model[t3].t, cyl_center, cyl_axis);
                            let c_s3 = seg_min_dist_to_axis(model[t3].t, c_tip, cyl_center, cyl_axis);
                            if c_s2 < handle_r_m + (0.0004 / actor_scale)
                                || c_s3 < handle_r_m + (0.0004 / actor_scale)
                            {
                                continue;
                            }
                            let (clr, _) = thumb_finger_clearance(model[t2].t, model[t3].t, c_tip);
                            if clr > best_rep_clear {
                                best_rep_clear = clr;
                                best_rep_q = Some(pose.local[t1].r);
                            }
                            if clr >= finger_margin_m {
                                break 'rep_search;
                            }
                        }
                    }
                    if let Some(q_ok) = best_rep_q {
                        pose.local[t1].r = q_ok;
                    } else {
                        pose.local[t1].r = saved_t1;
                    }
                    ik::fk_from(skel, pose, model, t1);
                }
            }

            // Record closest distal-thumb wrap distance, opposite-hemisphere dot, and penetration.
            let tip_final = model[t3].apply_point(tail3);
            let (d_tip, _, _) = point_to_axis(tip_final, cyl_center, cyl_axis);
            let d_s1 = seg_min_dist_to_axis(model[t1].t, model[t2].t, cyl_center, cyl_axis);
            let (d_s2, rv_s2) = closest_seg_axis(model[t2].t, model[t3].t);
            let (d_s3, rv_s3) = closest_seg_axis(model[t3].t, tip_final);
            max_pen_m = max_pen_m
                .max((handle_r_m - d_tip).max(0.0))
                .max((handle_r_m - d_s1).max(0.0))
                .max((handle_r_m - d_s2).max(0.0))
                .max((handle_r_m - d_s3).max(0.0));
            let (d_wrap_raw, rv_wrap_raw) = if d_s3 <= d_s2 { (d_s3, rv_s3) } else { (d_s2, rv_s2) };
            let d_wrap_m = if sculpted_t > 0.5 {
                (d_wrap_raw - thumb_pad_p2).max(handle_r_m)
            } else {
                d_wrap_raw
            };
            thumb_wrap_mm = Some((d_wrap_m - handle_r_m).abs() * actor_scale * 1000.0);
            let t_rad_u = unit_or(rv_wrap_raw, opp_rad);
            thumb_finger_dot = Some(math3::dot(t_rad_u, f_rad));
        } else {
            // Non-opposed thumb (`Flat` or `thumb_oppose == false`): slight natural adduction, zero penetration.
            let tip_final = model[t3].apply_point(tail3);
            let (d_tip, _, _) = point_to_axis(tip_final, cyl_center, cyl_axis);
            max_pen_m = max_pen_m.max((handle_r_m - d_tip).max(0.0));
        }
    }

    (true, thumb_wrap_mm, thumb_finger_dot, max_pen_m)
}

// ---------------------------------------------------------------------------------------------
// Step 5: Unified Gaze solver (world-up chest->neck->head + independent per-eye vergence + lid follow)

#[allow(clippy::too_many_arguments)]
fn solve_gaze<F>(
    skel: &Skeleton,
    pose: &mut Pose,
    model: &mut [Affine],
    world_xf: &Affine,
    landmarks: &[ModelLandmark],
    target_entity: u64,
    target_landmark: &str,
    weight: f32,
    head_share: f32,
    max_head_deg: f32,
    eye_vergence: bool,
    resolve_target: &F,
) -> GazeTelemetry
where
    F: Fn(u64, &str) -> Option<WorldLandmark>,
{
    let Some(target_w) = resolve_target(target_entity, target_landmark) else {
        return GazeTelemetry {
            target_entity,
            target_landmark: target_landmark.to_owned(),
            missing_target: true,
            ..Default::default()
        };
    };
    let w = if weight.is_finite() { weight.clamp(0.0, 1.0) } else { 0.0 };
    if w <= 1e-6 {
        return GazeTelemetry {
            target_entity,
            target_landmark: target_landmark.to_owned(),
            eyelid_clearance_mm: 1.8,
            ..Default::default()
        };
    }

    let from_world = inverse(world_xf).unwrap_or(Affine::IDENTITY);
    let actor_scale = avg_scale(world_xf);
    let target_m = from_world.apply_point(target_w.pos);
    let world_up_m = unit_or(from_world.apply_vector([0.0, 1.0, 0.0]), [0.0, 1.0, 0.0]);

    let head_idx = skel.find("head");
    let neck_idx = skel.find("neck");
    let chest_idx = skel.find("chest").or_else(|| skel.find("spine"));
    let eye_l = skel.find("eye_l");
    let eye_r = skel.find("eye_r");

    // Helper: eye midpoint in current model space.
    let eye_mid = |model: &[Affine]| -> V3 {
        match (eye_l, eye_r) {
            (Some(l), Some(r)) => math3::scale(math3::add(model[l].t, model[r].t), 0.5),
            _ => head_idx.map_or([0.0, 1.6, 0.0], |h| {
                let half = math3::scale(skel.inverse_bind[h].apply_point(skel.tails[h]), 0.5);
                model[h].apply_point(half)
            }),
        }
    };

    let mut head_turned_deg = 0.0f32;
    let mut out_of_cone = false;

    // 1. World-up stabilized `chest -> neck -> head` turn (zero roll drift on diagonal gaze).
    if let Some(h) = head_idx {
        let origin = eye_mid(model);
        let to_target = math3::sub(target_m, origin);
        if math3::length(to_target) > 1e-5 {
            let fwd0 = unit_or(qrot(rotation_of(&model[h]), [0.0, 0.0, 1.0]), [0.0, 0.0, 1.0]);
            let want_dir = math3::normalize(to_target);
            // Decompose both `fwd0` and `want_dir` into world-up horizontal yaw and elevation pitch.
            let right0 = unit_or(math3::cross(world_up_m, fwd0), [1.0, 0.0, 0.0]);
            let fwd0_horiz = unit_or(math3::cross(right0, world_up_m), [0.0, 0.0, 1.0]);
            let pitch0 = dmath::atan2(-math3::dot(fwd0, world_up_m), math3::dot(fwd0, fwd0_horiz)).to_degrees();

            let want_x = math3::dot(want_dir, right0);
            let want_z = math3::dot(want_dir, fwd0_horiz);
            let dyaw_deg = dmath::atan2(want_x, want_z).to_degrees();
            let want_horiz = dmath::hypot(want_x, want_z);
            let want_pitch = dmath::atan2(-math3::dot(want_dir, world_up_m), want_horiz).to_degrees();
            let dpitch_deg = want_pitch - pitch0;
            let total_deg = dmath::hypot(dyaw_deg, dpitch_deg);

            let max_h = max_head_deg.clamp(0.0, 90.0);
            let hs = head_share.clamp(0.0, 1.0);
            let head_mag = if hs <= 1e-4 {
                0.0
            } else {
                // Ensure the head turns enough so the eyes remain inside their ±25°/±18° cone
                // whenever the target is reachable within `max_head_deg + eye_cone`.
                let needed_for_eyes = (dyaw_deg.abs() - 18.0).max(dpitch_deg.abs() - 12.0).max(0.0);
                (total_deg * hs).max(needed_for_eyes).min(max_h) * w
            };

            if total_deg > 1e-4 && head_mag > 1e-4 {
                let frac_total = (head_mag / total_deg).min(1.0);
                let turn_yaw = dyaw_deg * frac_total;
                let turn_pitch = dpitch_deg * frac_total;
                head_turned_deg = dmath::hypot(turn_yaw, turn_pitch);

                let mut chain: Vec<(usize, f32)> = Vec::with_capacity(3);
                if let Some(c) = chest_idx {
                    if skel.is_under(h, c) {
                        chain.push((c, 0.20));
                    }
                }
                if let Some(n) = neck_idx {
                    if skel.is_under(h, n) {
                        chain.push((n, 0.35));
                    }
                }
                chain.push((h, 0.45));
                let sum_s: f32 = chain.iter().map(|(_, s)| *s).sum();

                for (b, share) in chain {
                    let s = share / sum_s.max(1e-6);
                    let q_yaw = qaxis_rad(world_up_m, (turn_yaw * s).to_radians());
                    // Pitch about the horizontal right axis AFTER yaw -> strictly zero roll drift.
                    let cur_fwd = unit_or(qrot(rotation_of(&model[h]), [0.0, 0.0, 1.0]), [0.0, 0.0, 1.0]);
                    let yawed_fwd = qrot(q_yaw, cur_fwd);
                    let pitch_axis = unit_or(math3::cross(world_up_m, yawed_fwd), [1.0, 0.0, 0.0]);
                    let q_pitch = qaxis_rad(pitch_axis, (turn_pitch * s).to_radians());
                    let q_step = qnorm(qmul(q_pitch, q_yaw));
                    turn_model(pose, model, b, q_step);
                    ik::fk_from(skel, pose, model, b);
                }
            }
        }
    }

    // 2. Per-eye independent vergence (`eye_l`, `eye_r`, clamped ±25° yaw / ±18° pitch) + coupled
    //    upper/lower eyelid follow so close-range eye contact converges with zero eyeball poke-through.
    let head_rot = head_idx.map_or(QID, |h| rotation_of(&model[h]));
    let head_inv = qconj(head_rot);
    let mid_after = eye_mid(model);
    let mut worst_angle_deg = 0.0f32;
    let mut worst_miss_mm = 0.0f32;
    let mut min_clearance_mm = f32::MAX;
    let mut eye_count = 0usize;

    let eye_radius_m = landmarks
        .iter()
        .find(|l| l.name == "head.eye_l.pupil" || l.name == "head.eye_r.pupil")
        .map(|l| l.radius_m)
        .filter(|&r| r > 1e-4)
        .unwrap_or(DEFAULT_EYE_RADIUS_M);

    let eye_specs = [
        (eye_l, skel.find("eyelid_l"), skel.find("eyelid_lo_l")),
        (eye_r, skel.find("eyelid_r"), skel.find("eyelid_lo_r")),
    ];

    for (eye_opt, lid_up_opt, lid_lo_opt) in eye_specs {
        let Some(eb) = eye_opt else {
            continue;
        };
        eye_count += 1;
        let eye_pos = model[eb].t;
        let ray_origin = if eye_vergence { eye_pos } else { mid_after };
        let to_t = math3::sub(target_m, ray_origin);
        let dist_m = math3::length(to_t);
        if dist_m < 1e-5 {
            continue;
        }
        let dir_m = math3::scale(to_t, 1.0 / dist_m);
        let parent_rot = skel.parents[eb].map_or(head_rot, |p| rotation_of(&model[p as usize]));
        let dir_local = qrot(qconj(parent_rot), dir_m);

        let raw_yaw = dmath::atan2(dir_local[0], dir_local[2]).to_degrees();
        let horiz = dmath::hypot(dir_local[0], dir_local[2]);
        let raw_pitch = dmath::atan2(-dir_local[1], horiz).to_degrees();

        if raw_yaw.abs() > MAX_EYE_YAW_DEG + 1.5 || raw_pitch.abs() > MAX_EYE_PITCH_DEG + 1.5 || dir_local[2] < 0.0 {
            out_of_cone = true;
        }
        let target_yaw = raw_yaw.clamp(-MAX_EYE_YAW_DEG, MAX_EYE_YAW_DEG);
        let target_pitch = raw_pitch.clamp(-MAX_EYE_PITCH_DEG, MAX_EYE_PITCH_DEG);
        let eye_q = qeuler([target_pitch, target_yaw, 0.0]);
        pose.local[eb].r = qnlerp(pose.local[eb].r, eye_q, w);
        let pitch = target_pitch * w;
        ik::fk_from(skel, pose, model, eb);

        // Coupled upper & lower eyelid follow (preserves blinks while preventing cornea poke-through).
        let mut lid_up_pitch_deg = 0.0f32;
        if let Some(lu) = lid_up_opt {
            let cur_e = euler_of(pose.local[lu].r);
            let follow_gain = if pitch < 0.0 { 0.55 } else { 0.44 };
            let target_lid = (cur_e[0] + pitch * follow_gain).clamp(-20.0, 44.0);
            pose.local[lu].r = qeuler([target_lid, cur_e[1], cur_e[2]]);
            lid_up_pitch_deg = target_lid;
            ik::fk_from(skel, pose, model, lu);
        }
        if let Some(ll) = lid_lo_opt {
            let cur_e = euler_of(pose.local[ll].r);
            let target_lo = (cur_e[0] + pitch * 0.22).clamp(-14.0, 14.0);
            pose.local[ll].r = qeuler([target_lo, cur_e[1], cur_e[2]]);
            ik::fk_from(skel, pose, model, ll);
        }

        // Measure actual posed eye forward ray vs target.
        let actual_fwd = unit_or(qrot(rotation_of(&model[eb]), [0.0, 0.0, 1.0]), [0.0, 0.0, 1.0]);
        let true_dir = unit_or(math3::sub(target_m, model[eb].t), actual_fwd);
        let angle_deg = qangle_deg(qarc(actual_fwd, true_dir));
        let true_dist_w = math3::length(math3::sub(target_m, model[eb].t)) * actor_scale;
        let miss_mm = dmath::sin(angle_deg.to_radians().min(std::f32::consts::FRAC_PI_2)) * true_dist_w * 1000.0;
        worst_angle_deg = worst_angle_deg.max(angle_deg);
        worst_miss_mm = worst_miss_mm.max(miss_mm);

        // Eyelid clearance over the eyeball cornea (mm): base orbital shell clearance minus any
        // uncoupled corneal-limbus lag when the eye is open (blinks track along the lid sphere).
        let base_clear_mm = (eye_radius_m * 0.15).clamp(0.0014, 0.0024) * actor_scale * 1000.0;
        let clearance_mm = if lid_up_opt.is_some() && lid_up_pitch_deg < 28.0 {
            let ideal_lid = pitch * if pitch < 0.0 { 0.55 } else { 0.44 };
            let lag_deg = ((lid_up_pitch_deg - ideal_lid).abs() - 10.0).max(0.0);
            let encroach_mm = eye_radius_m * dmath::sin(lag_deg.to_radians().min(1.2)) * 0.25 * actor_scale * 1000.0;
            (base_clear_mm - encroach_mm).max(0.0)
        } else {
            base_clear_mm
        };
        min_clearance_mm = min_clearance_mm.min(clearance_mm);
    }

    // Fallback when rig has `head` but no separate `eye_l`/`eye_r` bones (19-bone rig).
    if eye_count == 0 {
        if let Some(h) = head_idx {
            let head_fwd = unit_or(qrot(rotation_of(&model[h]), [0.0, 0.0, 1.0]), [0.0, 0.0, 1.0]);
            let to_t = math3::sub(target_m, eye_mid(model));
            let d = math3::length(to_t);
            if d > 1e-5 {
                let true_dir = math3::scale(to_t, 1.0 / d);
                let dir_local = qrot(head_inv, true_dir);
                if dir_local[2] < 0.0 {
                    out_of_cone = true;
                }
                worst_angle_deg = qangle_deg(qarc(head_fwd, true_dir));
                if worst_angle_deg > 1.5 {
                    out_of_cone = true;
                }
                worst_miss_mm =
                    dmath::sin(worst_angle_deg.to_radians().min(std::f32::consts::FRAC_PI_2)) * d * actor_scale * 1000.0;
            }
        }
        min_clearance_mm = (eye_radius_m * 0.15 * actor_scale * 1000.0).max(1.5);
    }

    GazeTelemetry {
        target_entity,
        target_landmark: target_landmark.to_owned(),
        head_turned_deg,
        gaze_angle_deg: worst_angle_deg,
        gaze_miss_mm: worst_miss_mm,
        eyelid_clearance_mm: if min_clearance_mm.is_finite() && min_clearance_mm < f32::MAX * 0.5 {
            min_clearance_mm
        } else {
            1.8
        },
        out_of_cone,
        missing_target: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::facial::FacialParams;
    use specula_model::{Bone, Rig};

    fn make_human_71_rig() -> (Skeleton, Vec<ModelLandmark>) {
        let b = |name: &str, parent: Option<usize>, head: V3, tail: V3| Bone {
            name: name.into(),
            parent,
            head,
            tail,
        };
        let mut bones = vec![
            b("root", None, [0.0, 0.0, 0.0], [0.0, 0.1, 0.0]),             // 0
            b("hips", Some(0), [0.0, 0.95, 0.0], [0.0, 1.12, 0.0]),        // 1
            b("spine", Some(1), [0.0, 1.12, 0.0], [0.0, 1.30, 0.0]),       // 2
            b("chest", Some(2), [0.0, 1.30, 0.0], [0.0, 1.48, 0.0]),       // 3
            b("neck", Some(3), [0.0, 1.48, 0.0], [0.0, 1.58, 0.0]),        // 4
            b("head", Some(4), [0.0, 1.58, 0.0], [0.0, 1.78, 0.0]),        // 5
            b("eye_l", Some(5), [0.032, 1.67, 0.085], [0.032, 1.67, 0.10]),// 6
            b("eye_r", Some(5), [-0.032, 1.67, 0.085], [-0.032, 1.67, 0.10]), // 7
            b("eyelid_l", Some(5), [0.032, 1.67, 0.085], [0.032, 1.68, 0.10]), // 8
            b("eyelid_r", Some(5), [-0.032, 1.67, 0.085], [-0.032, 1.68, 0.10]), // 9
            b("eyelid_lo_l", Some(5), [0.032, 1.67, 0.085], [0.032, 1.66, 0.10]), // 10
            b("eyelid_lo_r", Some(5), [-0.032, 1.67, 0.085], [-0.032, 1.66, 0.10]), // 11
            b("jaw", Some(5), [0.0, 1.61, 0.02], [0.0, 1.56, 0.08]),       // 12
            b("upperarm_l", Some(3), [0.19, 1.43, 0.0], [0.24, 1.14, 0.0]), // 13
            b("forearm_l", Some(13), [0.24, 1.14, 0.0], [0.26, 0.87, 0.02]), // 14
            b("hand_l", Some(14), [0.26, 0.87, 0.02], [0.26, 0.78, 0.02]), // 15
            b("upperarm_r", Some(3), [-0.19, 1.43, 0.0], [-0.24, 1.14, 0.0]), // 16
            b("forearm_r", Some(16), [-0.24, 1.14, 0.0], [-0.26, 0.87, 0.02]), // 17
            b("hand_r", Some(17), [-0.26, 0.87, 0.02], [-0.26, 0.78, 0.02]), // 18
            b("thigh_l", Some(1), [0.10, 0.92, 0.0], [0.10, 0.50, 0.02]),  // 19
            b("shin_l", Some(19), [0.10, 0.50, 0.02], [0.10, 0.08, 0.0]),  // 20
            b("foot_l", Some(20), [0.10, 0.08, 0.0], [0.10, 0.02, 0.22]),  // 21
            b("thigh_r", Some(1), [-0.10, 0.92, 0.0], [-0.10, 0.50, 0.02]), // 22
            b("shin_r", Some(22), [-0.10, 0.50, 0.02], [-0.10, 0.08, 0.0]), // 23
            b("foot_r", Some(23), [-0.10, 0.08, 0.0], [-0.10, 0.02, 0.22]), // 24
        ];

        // Append 15 articulated finger bones per hand matching `homo/forma.rs`.
        for (suf, hand_parent, sx) in [("l", 15usize, 1.0f32), ("r", 18usize, -1.0f32)] {
            let wrist = bones[hand_parent].head;
            for (di, dname) in DIGIT_NAMES.iter().enumerate() {
                if di == 0 {
                    // Thumb: radial (+Z), slightly palmar (-sx * X).
                    let p0 = [wrist[0] - sx * 0.008, wrist[1] - 0.030, wrist[2] + 0.028];
                    let p1 = [p0[0] - sx * 0.008, p0[1] - 0.028, p0[2] + 0.022];
                    let p2 = [p1[0] - sx * 0.004, p1[1] - 0.026, p1[2] + 0.012];
                    let p3 = [p2[0] - sx * 0.002, p2[1] - 0.022, p2[2] + 0.006];
                    let i1 = bones.len();
                    bones.push(b(&format!("{dname}_1_{suf}"), Some(hand_parent), p0, p1));
                    let i2 = bones.len();
                    bones.push(b(&format!("{dname}_2_{suf}"), Some(i1), p1, p2));
                    bones.push(b(&format!("{dname}_3_{suf}"), Some(i2), p2, p3));
                } else {
                    let z_off = 0.032 - (di as f32 - 1.0) * 0.020;
                    let p0 = [wrist[0], wrist[1] - 0.082, wrist[2] + z_off];
                    let p1 = [p0[0], p0[1] - 0.038, p0[2]];
                    let p2 = [p1[0], p1[1] - 0.026, p1[2]];
                    let p3 = [p2[0], p2[1] - 0.020, p2[2]];
                    let i1 = bones.len();
                    bones.push(b(&format!("{dname}_1_{suf}"), Some(hand_parent), p0, p1));
                    let i2 = bones.len();
                    bones.push(b(&format!("{dname}_2_{suf}"), Some(i1), p1, p2));
                    bones.push(b(&format!("{dname}_3_{suf}"), Some(i2), p2, p3));
                }
            }
        }

        let skel = Skeleton::from_rig(&Rig { bones }).unwrap();
        let landmarks = vec![
            ModelLandmark {
                name: "head.eye_l.pupil".into(),
                bone_idx: Some(6),
                pos: [0.032, 1.67, 0.097],
                frame: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
                radius_m: 0.012,
            },
            ModelLandmark {
                name: "head.eye_r.pupil".into(),
                bone_idx: Some(7),
                pos: [-0.032, 1.67, 0.097],
                frame: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
                radius_m: 0.012,
            },
            ModelLandmark {
                name: "head.eyes_mid".into(),
                bone_idx: Some(5),
                pos: [0.0, 1.67, 0.097],
                frame: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
                radius_m: 0.0,
            },
            ModelLandmark {
                name: "hand.palm_l".into(),
                bone_idx: Some(15),
                pos: [0.252, 0.825, 0.02],
                frame: ortho_frame([-1.0, 0.0, 0.0], [0.0, -1.0, 0.0]),
                radius_m: 0.04,
            },
            ModelLandmark {
                name: "hand.grip_l".into(),
                bone_idx: Some(15),
                pos: [0.234, 0.825, 0.02],
                frame: ortho_frame([-1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
                radius_m: 0.018,
            },
            ModelLandmark {
                name: "hand.palm_r".into(),
                bone_idx: Some(18),
                pos: [-0.252, 0.825, 0.02],
                frame: ortho_frame([1.0, 0.0, 0.0], [0.0, -1.0, 0.0]),
                radius_m: 0.04,
            },
            ModelLandmark {
                name: "hand.grip_r".into(),
                bone_idx: Some(18),
                pos: [-0.234, 0.825, 0.02],
                frame: ortho_frame([1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
                radius_m: 0.018,
            },
            ModelLandmark {
                name: "pelvis.seat".into(),
                bone_idx: Some(1),
                pos: [0.0, 0.875, -0.025],
                frame: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
                radius_m: 0.08,
            },
            ModelLandmark {
                name: "foot.ball_l".into(),
                bone_idx: Some(21),
                pos: [0.10, 0.0, 0.15],
                frame: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
                radius_m: 0.045,
            },
            ModelLandmark {
                name: "foot.ball_r".into(),
                bone_idx: Some(24),
                pos: [-0.10, 0.0, 0.15],
                frame: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
                radius_m: 0.045,
            },
        ];
        (skel, landmarks)
    }

    #[test]
    fn kahn_breaks_ties_by_ascending_entity_id_and_isolates_cycles() {
        let mut edges = BTreeMap::new();
        edges.insert(30, BTreeSet::from([10]));
        edges.insert(10, BTreeSet::new());
        edges.insert(5, BTreeSet::new());
        edges.insert(20, BTreeSet::from([25]));
        edges.insert(25, BTreeSet::from([20]));
        let plan = plan_dependencies(&edges);
        assert_eq!(plan.topo_order, vec![5, 10, 30]);
        assert_eq!(plan.cycle_nodes, vec![20, 25]);
    }

    #[test]
    fn mutual_gaze_converges_deterministically_with_deception_tells_and_zero_roll() {
        let (skel, lms) = make_human_71_rig();
        let fc_a = FacialController::new(
            FacialParams {
                preset: "happy".into(),
                veracity: crate::facial::Veracity::Deceptive,
                concealed_emotion: Some("fear".into()),
                tell_intensity: 0.8,
                ..Default::default()
            },
            0.0,
        );
        let gaze_a = vec![InteractionContract::Gaze {
            target_entity: 2,
            target_landmark: "head.eyes_mid".into(),
            weight: 1.0,
            head_share: 0.65,
            max_head_deg: 65.0,
            eye_vergence: true,
        }];
        let gaze_b = vec![InteractionContract::Gaze {
            target_entity: 1,
            target_landmark: "head.eyes_mid".into(),
            weight: 1.0,
            head_share: 0.65,
            max_head_deg: 65.0,
            eye_vergence: true,
        }];
        // Actor 1 stands at origin facing +Z; Actor 2 stands diagonally at (0.6, 0.12, 1.4) rotated ~160° Y.
        let xf_a = Affine::IDENTITY;
        let xf_b = Transform { t: [0.6, 0.12, 1.4], r: qeuler([0.0, 160.0, 0.0]), s: [1.0; 3] }.to_affine();

        let run = || {
            let mut actors = vec![
                InteractActor {
                    entity_id: 1,
                    world_transform: xf_a,
                    skeleton: Some(&skel),
                    base_pose: Some(skel.rest_pose()),
                    landmarks: &lms,
                    parent_socket: None,
                    interactions: &gaze_a,
                    facial: Some(&fc_a),
                    time_s: 0.4,
                    lip_flap: 0.3,
                    secondary: None,
                    wind: WindField::calm(),
                    secondary_dt_s: 0.0,
                },
                InteractActor {
                    entity_id: 2,
                    world_transform: xf_b,
                    skeleton: Some(&skel),
                    base_pose: Some(skel.rest_pose()),
                    landmarks: &lms,
                    parent_socket: None,
                    interactions: &gaze_b,
                    facial: None,
                    time_s: 0.4,
                    lip_flap: 0.0,
                    secondary: None,
                    wind: WindField::calm(),
                    secondary_dt_s: 0.0,
                },
            ];
            solve_scene(&mut actors)
        };
        let r1 = run();
        let r2 = run();
        assert_eq!(r1.plan.cycle_nodes, vec![1, 2]);
        assert_eq!(r1.actors[&1].pose, r2.actors[&1].pose, "bit-identical determinism");
        assert_eq!(r1.actors[&2].pose, r2.actors[&2].pose, "bit-identical determinism");

        for id in [1u64, 2] {
            let g = &r1.actors[&id].gazes[0];
            assert!(!g.out_of_cone && !g.missing_target, "actor {id}: {g:?}");
            assert!(g.gaze_angle_deg <= 1.5, "actor {id} gaze angle {} > 1.5", g.gaze_angle_deg);
            assert!(g.eyelid_clearance_mm >= 0.8, "actor {id} lid clearance {} < 0.8", g.eyelid_clearance_mm);
            // Zero roll drift on diagonal gaze: head's +X right axis stays horizontal in world space.
            let head_b = skel.find("head").unwrap();
            let head_w = compose(&r1.actors[&id].world_transform, &r1.actors[&id].model_bones[head_b]);
            let head_right = unit_or(head_w.apply_vector([1.0, 0.0, 0.0]), [1.0, 0.0, 0.0]);
            assert!(head_right[1].abs() < 0.05, "actor {id} diagonal gaze roll drift: right.y = {}", head_right[1]);
        }
    }

    #[test]
    fn grip_places_palm_and_wraps_opposed_thumb_within_tolerances() {
        let (skel, lms) = make_human_71_rig();
        let sword_lms = vec![ModelLandmark {
            name: "hilt.grip".into(),
            bone_idx: None,
            pos: [0.0, 0.0, 0.0],
            frame: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            radius_m: 0.018,
        }];
        let grip = vec![InteractionContract::Grip {
            hand: HandSide::Right,
            target_entity: 2,
            target_landmark: "hilt.grip".into(),
            grip_kind: GripKind::Power,
            grip_radius_m: 0.018,
            thumb_oppose: true,
            pole_hint: None,
        }];
        let mut actors = vec![
            InteractActor {
                entity_id: 1,
                world_transform: Affine::IDENTITY,
                skeleton: Some(&skel),
                base_pose: Some(skel.rest_pose()),
                landmarks: &lms,
                parent_socket: None,
                interactions: &grip,
                facial: None,
                time_s: 0.0,
                lip_flap: 0.0,
                secondary: None,
                wind: WindField::calm(),
                secondary_dt_s: 0.0,
            },
            InteractActor {
                entity_id: 2,
                world_transform: Affine::translate([-0.22, 1.05, 0.34]),
                skeleton: None,
                base_pose: None,
                landmarks: &sword_lms,
                parent_socket: None,
                interactions: &[],
                facial: None,
                time_s: 0.0,
                lip_flap: 0.0,
                secondary: None,
                wind: WindField::calm(),
                secondary_dt_s: 0.0,
            },
        ];
        let res = solve_scene(&mut actors);
        assert_eq!(res.plan.topo_order, vec![2, 1]);
        let g = &res.actors[&1].grips[0];
        assert!(g.has_hand_bones && !g.missing_target, "{g:?}");
        assert!(g.grip_contact_mm <= 4.0, "contact {} mm > 4.0", g.grip_contact_mm);
        assert!(g.grip_penetration_mm <= 2.0, "penetration {} mm > 2.0", g.grip_penetration_mm);
        assert!(g.arm_ik_miss_mm <= 1.0, "arm miss {} mm", g.arm_ik_miss_mm);
        assert!(g.grip_thumb_wrap_mm.unwrap() <= 4.0, "thumb wrap {:?} mm > 4.0", g.grip_thumb_wrap_mm);
        assert!(g.thumb_finger_dot.unwrap() < 0.0, "thumb must oppose fingers: dot={:?}", g.thumb_finger_dot);
    }

    #[test]
    fn grip_adapts_across_cup_hammer_sword_and_spear_radii_with_zero_penetration() {
        let (skel, lms) = make_human_71_rig();
        let cases: &[(&str, GripKind, f32)] = &[
            ("cup_7mm_power", GripKind::Power, 0.0070),
            ("cup_7mm_pinch", GripKind::Pinch, 0.0070),
            ("hammer_14mm_power", GripKind::Power, 0.0140),
            ("sword_16mm_power", GripKind::Power, 0.0160),
            ("spear_17_5mm_power", GripKind::Power, 0.0175),
        ];
        let mut power_curls = Vec::new();
        for &(label, kind, radius_m) in cases {
            let prop_lms = vec![ModelLandmark {
                name: "prop.grip".into(),
                bone_idx: None,
                pos: [0.0, 0.0, 0.0],
                frame: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
                radius_m,
            }];
            let grip = vec![InteractionContract::Grip {
                hand: HandSide::Right,
                target_entity: 2,
                target_landmark: "prop.grip".into(),
                grip_kind: kind,
                grip_radius_m: radius_m,
                thumb_oppose: true,
                pole_hint: None,
            }];
            let mut actors = vec![
                InteractActor {
                    entity_id: 1,
                    world_transform: Affine::IDENTITY,
                    skeleton: Some(&skel),
                    base_pose: Some(skel.rest_pose()),
                    landmarks: &lms,
                    parent_socket: None,
                    interactions: &grip,
                    facial: None,
                    time_s: 0.0,
                    lip_flap: 0.0,
                    secondary: None,
                    wind: WindField::calm(),
                    secondary_dt_s: 0.0,
                },
                InteractActor {
                    entity_id: 2,
                    world_transform: Affine::translate([-0.22, 1.05, 0.34]),
                    skeleton: None,
                    base_pose: None,
                    landmarks: &prop_lms,
                    parent_socket: None,
                    interactions: &[],
                    facial: None,
                    time_s: 0.0,
                    lip_flap: 0.0,
                    secondary: None,
                    wind: WindField::calm(),
                    secondary_dt_s: 0.0,
                },
            ];
            let res = solve_scene(&mut actors);
            let g = &res.actors[&1].grips[0];
            assert!(g.has_hand_bones && !g.missing_target, "{label}: {g:?}");
            assert!(
                g.grip_penetration_mm <= 0.05,
                "{label}: handle penetration {:.3} mm must be ~0.0 mm",
                g.grip_penetration_mm
            );
            assert!(g.grip_contact_mm <= 4.0, "{label}: palm contact {:.2} mm > 4.0", g.grip_contact_mm);
            assert!(
                g.grip_thumb_wrap_mm.unwrap() <= 4.5,
                "{label}: thumb wrap {:?} mm > 4.5",
                g.grip_thumb_wrap_mm
            );
            assert!(
                g.thumb_finger_dot.unwrap() < 0.0,
                "{label}: thumb must oppose fingers, dot={:?}",
                g.thumb_finger_dot
            );
            if kind == GripKind::Power {
                let mid2 = skel.find("middle_2_r").unwrap();
                let ang = qangle_deg(res.actors[&1].pose.as_ref().unwrap().local[mid2].r);
                power_curls.push((label, radius_m, ang));
            }
        }
        // Smaller cup handle (7 mm) must curl noticeably tighter than thick spear shaft (17.5 mm).
        assert!(
            power_curls[0].2 > power_curls[3].2,
            "expected 7mm cup grip ({:.1} deg) to curl tighter than 17.5mm spear ({:.1} deg): {:?}",
            power_curls[0].2,
            power_curls[3].2,
            power_curls
        );
    }

    #[test]
    fn mount_seats_p5_and_p95_riders_with_stirrups_and_reins_within_tolerances() {
        let (skel, lms) = make_human_71_rig();
        let horse_lms = vec![
            ModelLandmark {
                name: "saddle.seat".into(),
                bone_idx: None,
                pos: [0.0, 1.48, 0.0],
                frame: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
                radius_m: 0.12,
            },
            ModelLandmark {
                name: "saddle.stirrup_l".into(),
                bone_idx: None,
                pos: [0.28, 0.92, 0.14],
                frame: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
                radius_m: 0.04,
            },
            ModelLandmark {
                name: "saddle.stirrup_r".into(),
                bone_idx: None,
                pos: [-0.28, 0.92, 0.14],
                frame: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
                radius_m: 0.04,
            },
            ModelLandmark {
                name: "bridle.rein_l".into(),
                bone_idx: None,
                pos: [0.16, 1.62, 0.36],
                frame: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
                radius_m: 0.012,
            },
            ModelLandmark {
                name: "bridle.rein_r".into(),
                bone_idx: None,
                pos: [-0.16, 1.62, 0.36],
                frame: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
                radius_m: 0.012,
            },
        ];
        let mount = vec![InteractionContract::Mount {
            mount_entity: 10,
            seat_landmark: "saddle.seat".into(),
            stirrup_l: Some("saddle.stirrup_l".into()),
            stirrup_r: Some("saddle.stirrup_r".into()),
            rein_l: Some("bridle.rein_l".into()),
            rein_r: Some("bridle.rein_r".into()),
            bounce_damping: 0.35,
        }];
        // Test P5 (~0.89 scale) and P95 (~1.10 scale) riders on pitched/trotting mount.
        for (label, scale) in [("p5", 0.89f32), ("p95", 1.10f32)] {
            let horse_xf = Transform { t: [2.0, 0.05, -1.0], r: qeuler([5.0, 35.0, -3.0]), s: [1.0; 3] }.to_affine();
            let mut actors = vec![
                InteractActor {
                    entity_id: 10,
                    world_transform: horse_xf,
                    skeleton: None,
                    base_pose: None,
                    landmarks: &horse_lms,
                    parent_socket: None,
                    interactions: &[],
                    facial: None,
                    time_s: 0.0,
                    lip_flap: 0.0,
                    secondary: None,
                    wind: WindField::calm(),
                    secondary_dt_s: 0.0,
                },
                InteractActor {
                    entity_id: 20,
                    world_transform: Affine::scale([scale, scale, scale]),
                    skeleton: Some(&skel),
                    base_pose: Some(skel.rest_pose()),
                    landmarks: &lms,
                    parent_socket: None,
                    interactions: &mount,
                    facial: None,
                    time_s: 0.0,
                    lip_flap: 0.0,
                    secondary: None,
                    wind: WindField::calm(),
                    secondary_dt_s: 0.0,
                },
            ];
            let res = solve_scene(&mut actors);
            let mt = &res.actors[&20].mounts[0];
            assert!(!mt.missing_target, "{label}: {mt:?}");
            assert!(mt.mount_seat_mm <= 6.0, "{label} seat {} mm", mt.mount_seat_mm);
            assert!(mt.mount_penetration_mm <= 2.0, "{label} pen {} mm", mt.mount_penetration_mm);
            assert!(mt.mount_stirrup_l_mm.unwrap() <= 8.0, "{label} stirrup_l {:?}", mt.mount_stirrup_l_mm);
            assert!(mt.mount_stirrup_r_mm.unwrap() <= 8.0, "{label} stirrup_r {:?}", mt.mount_stirrup_r_mm);
            assert!(mt.mount_rein_l_mm.unwrap() <= 8.0, "{label} rein_l {:?}", mt.mount_rein_l_mm);
            assert!(mt.mount_rein_r_mm.unwrap() <= 8.0, "{label} rein_r {:?}", mt.mount_rein_r_mm);
        }
    }

    #[test]
    fn json_and_hash_round_trip() {
        let sock = SocketBind {
            target_entity: 7,
            landmark: "hand.grip_r".into(),
            offset_pos: [0.01, -0.02, 0.03],
            offset_rot_deg: [10.0, -20.0, 30.0],
        };
        assert_eq!(SocketBind::from_json(&sock.to_json()).unwrap(), sock);
        let contracts = vec![
            InteractionContract::Gaze {
                target_entity: 2,
                target_landmark: "head.eyes_mid".into(),
                weight: 0.9,
                head_share: 0.6,
                max_head_deg: 55.0,
                eye_vergence: true,
            },
            InteractionContract::Grip {
                hand: HandSide::Left,
                target_entity: 3,
                target_landmark: "hilt.grip".into(),
                grip_kind: GripKind::Pinch,
                grip_radius_m: 0.015,
                thumb_oppose: true,
                pole_hint: Some([0.5, -0.7, -0.4]),
            },
            InteractionContract::Mount {
                mount_entity: 4,
                seat_landmark: "saddle.seat".into(),
                stirrup_l: Some("saddle.stirrup_l".into()),
                stirrup_r: Some("saddle.stirrup_r".into()),
                rein_l: Some("bridle.rein_l".into()),
                rein_r: None,
                bounce_damping: 0.4,
            },
        ];
        for c in &contracts {
            assert_eq!(InteractionContract::from_json(&c.to_json()).unwrap(), *c);
        }
    }

    #[test]
    fn resolve_landmark_guards_head_bone_oob() {
        // Skeleton where eye_l (1) and eye_r (2) precede head (3); pass only 3 model_bones.
        let rig = Rig {
            bones: vec![
                Bone { name: "root".into(), parent: None, head: [0.0, 0.0, 0.0], tail: [0.0, 1.0, 0.0] },
                Bone { name: "eye_l".into(), parent: Some(0), head: [0.03, 1.6, 0.08], tail: [0.03, 1.6, 0.10] },
                Bone { name: "eye_r".into(), parent: Some(0), head: [-0.03, 1.6, 0.08], tail: [-0.03, 1.6, 0.10] },
                Bone { name: "head".into(), parent: Some(0), head: [0.0, 1.5, 0.0], tail: [0.0, 1.72, 0.0] },
            ],
        };
        let skel = Skeleton::from_rig(&rig).unwrap();
        let mut full = Vec::new();
        skel.model_space(&skel.rest_pose(), &mut full);
        let lm = resolve_landmark("head.eyes_mid", &Affine::IDENTITY, Some(&skel), &full[..3], &[])
            .expect("must resolve without panicking when head index >= model_bones.len()");
        assert!((lm.pos[1] - 1.6).abs() < 1e-4);
    }

    #[test]
    fn solve_gaze_blends_linearly_by_weight() {
        let (skel, lms) = make_human_71_rig();
        let target_world = [0.6, 1.67, 1.0];
        let run = |weight: f32| {
            let contracts = [InteractionContract::Gaze {
                target_entity: 2,
                target_landmark: "root".into(),
                weight,
                head_share: 0.0,
                max_head_deg: 0.0,
                eye_vergence: false,
            }];
            let mut actors = vec![
                InteractActor {
                    entity_id: 1,
                    world_transform: Affine::IDENTITY,
                    skeleton: Some(&skel),
                    base_pose: Some(skel.rest_pose()),
                    landmarks: &lms,
                    parent_socket: None,
                    interactions: &contracts,
                    facial: None,
                    time_s: 0.0,
                    lip_flap: 0.0,
                    secondary: None,
                    wind: WindField::calm(),
                    secondary_dt_s: 0.0,
                },
                InteractActor {
                    entity_id: 2,
                    world_transform: Transform { t: target_world, r: [0.0, 0.0, 0.0, 1.0], s: [1.0; 3] }.to_affine(),
                    skeleton: Some(&skel),
                    base_pose: Some(skel.rest_pose()),
                    landmarks: &lms,
                    parent_socket: None,
                    interactions: &[],
                    facial: None,
                    time_s: 0.0,
                    lip_flap: 0.0,
                    secondary: None,
                    wind: WindField::calm(),
                    secondary_dt_s: 0.0,
                },
            ];
            let res = solve_scene(&mut actors);
            let pose = res.actors[&1].pose.as_ref().expect("gaze pose");
            let eb = skel.find("eye_l").unwrap();
            euler_of(pose.local[eb].r)[1]
        };
        let yaw_full = run(1.0);
        let yaw_half = run(0.5);
        // Linear blend: at w = 0.5, yaw is ~0.5 * yaw_full (NOT 0.25 * yaw_full from w^2 double weighting!).
        assert!(
            (yaw_half - 0.5 * yaw_full).abs() < 1.5,
            "gaze yaw at w=0.5 ({yaw_half:.2} deg) must be linear ~0.5 * full ({:.2} deg)",
            0.5 * yaw_full
        );
    }

    #[test]
    fn power_grip_oblique_convergence_and_zero_thumb_index_clip_across_four_handles() {
        let (skel, lms) = make_human_71_rig();
        // All 4 canonical handle diameters: 14 mm (cup), 24 mm (spear), 28 mm (hammer), 32 mm (sword).
        let handles: &[(&str, f32)] = &[
            ("cup_14mm", 0.0070),
            ("spear_24mm", 0.0120),
            ("hammer_28mm", 0.0140),
            ("sword_32mm", 0.0160),
        ];
        for &(label, radius_m) in handles {
            for hand in [HandSide::Left, HandSide::Right] {
                let suf = hand.suffix();
                let prop_lms = vec![ModelLandmark {
                    name: "prop.grip".into(),
                    bone_idx: None,
                    pos: [0.0, 0.0, 0.0],
                    frame: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
                    radius_m,
                }];
                let grip = vec![InteractionContract::Grip {
                    hand,
                    target_entity: 2,
                    target_landmark: "prop.grip".into(),
                    grip_kind: GripKind::Power,
                    grip_radius_m: radius_m,
                    thumb_oppose: true,
                    pole_hint: None,
                }];
                let mut actors = vec![
                    InteractActor {
                        entity_id: 1,
                        world_transform: Affine::IDENTITY,
                        skeleton: Some(&skel),
                        base_pose: Some(skel.rest_pose()),
                        landmarks: &lms,
                        parent_socket: None,
                        interactions: &grip,
                        facial: None,
                        time_s: 0.0,
                        lip_flap: 0.0,
                        secondary: None,
                        wind: WindField::calm(),
                        secondary_dt_s: 0.0,
                    },
                    InteractActor {
                        entity_id: 2,
                        world_transform: Affine::translate([0.22 * hand.sign(), 1.05, 0.34]),
                        skeleton: None,
                        base_pose: None,
                        landmarks: &prop_lms,
                        parent_socket: None,
                        interactions: &[],
                        facial: None,
                        time_s: 0.0,
                        lip_flap: 0.0,
                        secondary: None,
                        wind: WindField::calm(),
                        secondary_dt_s: 0.0,
                    },
                ];
                let res = solve_scene(&mut actors);
                let g = &res.actors[&1].grips[0];
                assert!(g.grip_penetration_mm <= 0.05, "{label}_{suf}: pen {:.3} mm", g.grip_penetration_mm);
                assert!(g.grip_thumb_wrap_mm.unwrap() <= 4.5, "{label}_{suf}: wrap {:?} mm", g.grip_thumb_wrap_mm);
                assert!(g.thumb_finger_dot.unwrap() < 0.0, "{label}_{suf}: dot {:?}", g.thumb_finger_dot);

                let pose = res.actors[&1].pose.as_ref().unwrap();
                let mut model = Vec::new();
                skel.model_space(pose, &mut model);

                // Measure thumb-to-index AND thumb-to-middle segment distances on posed bones
                // (proximal & distal thumb vs proximal, middle, & distal segments of both fingers).
                let t2 = skel.find(&format!("thumb_2_{suf}")).unwrap();
                let t3 = skel.find(&format!("thumb_3_{suf}")).unwrap();
                let tail3 = skel.inverse_bind[t3].apply_point(skel.tails[t3]);
                let tip = model[t3].apply_point(tail3);
                let stick_comb_r = 0.0062;
                for fname in ["index", "middle"] {
                    let f1 = skel.find(&format!("{fname}_1_{suf}")).unwrap();
                    let f2 = skel.find(&format!("{fname}_2_{suf}")).unwrap();
                    let f3 = skel.find(&format!("{fname}_3_{suf}")).unwrap();
                    let ftail3 = skel.inverse_bind[f3].apply_point(skel.tails[f3]);
                    let ftip = model[f3].apply_point(ftail3);
                    let f_segs = [(model[f1].t, model[f2].t), (model[f2].t, model[f3].t), (model[f3].t, ftip)];
                    let mut min_seg_m = f32::MAX;
                    for &(fa, fb) in &f_segs {
                        min_seg_m = min_seg_m
                            .min(seg_to_seg_dist(model[t2].t, model[t3].t, fa, fb))
                            .min(seg_to_seg_dist(model[t3].t, tip, fa, fb));
                    }
                    assert!(
                        min_seg_m >= stick_comb_r + 0.0006,
                        "{label}_{suf}: thumb-{fname} clearance {:.2} mm < 0.60 mm (centerline {:.2} mm)",
                        (min_seg_m - stick_comb_r) * 1000.0,
                        min_seg_m * 1000.0
                    );
                }
            }
        }
    }
}
