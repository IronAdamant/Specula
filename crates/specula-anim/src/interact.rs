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
pub use crate::grip_solver::{seg_to_seg_dist, GripShape};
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

#[cfg(test)]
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
pub(crate) fn unit_or(v: V3, fallback: V3) -> V3 {
    let l = math3::length(v);
    if l.is_finite() && l > 1e-6 {
        math3::scale(v, 1.0 / l)
    } else {
        fallback
    }
}

/// Orthonormal right-handed `[right, up, forward]` basis from `forward` and `up_hint`.
pub(crate) fn ortho_frame(forward: V3, up_hint: V3) -> [V3; 3] {
    let fwd = unit_or(forward, [0.0, 0.0, 1.0]);
    let mut up_ref = unit_or(up_hint, [0.0, 1.0, 0.0]);
    if math3::dot(up_ref, fwd).abs() > 0.995 {
        up_ref = if fwd[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [0.0, 0.0, 1.0] };
    }
    let right = unit_or(math3::cross(up_ref, fwd), [1.0, 0.0, 0.0]);
    let up = unit_or(math3::cross(fwd, right), [0.0, 1.0, 0.0]);
    [right, up, fwd]
}

pub(crate) fn avg_scale(xf: &Affine) -> f32 {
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

impl GripShape {
    /// Shared by persisted contracts and live anim_interact requests.
    pub fn from_grip_fields(fields: &Json) -> Result<(f32, Option<Self>), String> {
        let radius = match fields.get("grip_radius_m") {
            None | Some(Json::Null) => None,
            Some(v) => Some(canon_f32(v.as_f64().ok_or("'grip_radius_m' must be a number")? as f32)),
        };
        if radius.is_some_and(|r| !(0.0..=0.25).contains(&r)) {
            return Err("'grip_radius_m' must be in 0..=0.25 m".into());
        }
        let shape = fields.get("grip_shape").filter(|v| !matches!(v, Json::Null))
            .map(|v| Self::from_json(v, radius.unwrap_or(DEFAULT_GRIP_RADIUS_M))).transpose()?;
        Ok((radius.or_else(|| shape.map(|s| s.effective_radius_m())).unwrap_or(DEFAULT_GRIP_RADIUS_M), shape))
    }

    fn hash_into(&self, hash: &mut StableHasher) {
        let (tag, values) = match *self {
            Self::Cylinder { r } => (0, [r, 0.0, 0.0]),
            Self::TaperedHaft { r0, r1, span } => (1, [r0, r1, span]),
            Self::EllipticalHilt { rx, rz } => (2, [rx, rz, 0.0]),
            Self::CurvedRiser { r, curvature } => (3, [r, curvature, 0.0]),
        };
        hash.write_u8(tag);
        for v in values { hash.write_f32(canon_f32(v)); }
    }

    pub fn to_json(&self) -> Json {
        match *self {
            Self::Cylinder { r } => Json::obj([("kind", Json::from("cylinder")), ("r", Json::from(f64::from(r)))]),
            Self::TaperedHaft { r0, r1, span } => Json::obj([
                ("kind", Json::from("tapered_haft")),
                ("r0", Json::from(f64::from(r0))),
                ("r1", Json::from(f64::from(r1))),
                ("span", Json::from(f64::from(span))),
            ]),
            Self::EllipticalHilt { rx, rz } => Json::obj([
                ("kind", Json::from("elliptical_hilt")),
                ("rx", Json::from(f64::from(rx))),
                ("rz", Json::from(f64::from(rz))),
            ]),
            Self::CurvedRiser { r, curvature } => Json::obj([
                ("kind", Json::from("curved_riser")),
                ("r", Json::from(f64::from(r))),
                ("curvature", Json::from(f64::from(curvature))),
            ]),
        }
    }

    pub fn from_json(v: &Json, fallback_r: f32) -> Result<Self, String> {
        if matches!(v, Json::Null) {
            let s = Self::Cylinder { r: fallback_r.max(0.002) };
            s.check()?;
            return Ok(s);
        }
        let obj = v.as_object().ok_or("'grip_shape' must be an object")?;
        let kind = match v.get("kind") {
            None => "cylinder",
            Some(k) => k.as_str().ok_or("'grip_shape.kind' must be a string")?,
        };
        let allowed: &[&str] = match kind {
            "cylinder" => &["r"],
            "tapered_haft" => &["r0", "r1", "span"],
            "elliptical_hilt" => &["rx", "rz"],
            "curved_riser" => &["r", "curvature"],
            _ => return Err(format!("unknown grip_shape kind '{kind}'")),
        };
        for (key, _) in obj {
            if key != "kind" && !allowed.contains(&key.as_str()) {
                return Err(format!("'grip_shape.{key}' is not a {kind} field"));
            }
        }
        let num = |k: &str, d: f32| -> Result<f32, String> {
            match v.get(k) {
                None | Some(Json::Null) => Ok(d),
                Some(x) => x
                    .as_f64()
                    .map(|n| canon_f32(n as f32))
                    .ok_or_else(|| format!("'grip_shape.{k}' must be a number")),
            }
        };
        let s = match kind {
            "cylinder" => Self::Cylinder { r: num("r", fallback_r)? },
            "tapered_haft" => Self::TaperedHaft {
                r0: num("r0", fallback_r)?,
                r1: num("r1", fallback_r)?,
                span: num("span", 0.14)?,
            },
            "elliptical_hilt" => Self::EllipticalHilt {
                rx: num("rx", fallback_r * 0.75)?,
                rz: num("rz", fallback_r * 1.25)?,
            },
            "curved_riser" => Self::CurvedRiser {
                r: num("r", fallback_r)?,
                curvature: num("curvature", 0.0)?,
            },
            other => return Err(format!("unknown grip_shape kind '{other}'")),
        };
        s.check()?;
        Ok(s)
    }

    pub fn from_prop_landmarks<F: Fn(&str) -> Option<WorldLandmark>>(
        base: &str,
        fallback_r: f32,
        get: F,
    ) -> Self {
        if let Some(t) = get(&format!("{base}.taper")) {
            return Self::TaperedHaft {
                r0: fallback_r,
                r1: t.radius_m.max(0.002),
                span: math3::length(t.pos).max(0.04),
            };
        }
        if let Some(e) = get(&format!("{base}.ellipse")) {
            return Self::EllipticalHilt {
                rx: e.pos[0].abs().max(0.002),
                rz: e.pos[2].abs().max(0.002),
            };
        }
        if let Some(c) = get(&format!("{base}.riser")) {
            return Self::CurvedRiser {
                r: if c.radius_m > 1e-4 { c.radius_m } else { fallback_r },
                curvature: c.pos[2],
            };
        }
        Self::Cylinder { r: fallback_r.max(0.002) }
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
        /// Explicit world-space section; absent contracts use prop landmarks as before.
        grip_shape: Option<GripShape>,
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
                grip_shape,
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
                if let Some(shape) = grip_shape { shape.check()?; }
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
                grip_shape,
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
                if let Some(shape) = grip_shape { f.push(("grip_shape", shape.to_json())); }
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
                        "kind" | "hand" | "target_entity" | "target_landmark" | "grip_kind" | "grip_radius_m" | "grip_shape" | "thumb_oppose" | "pole_hint"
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
                let (grip_radius_m, grip_shape) = GripShape::from_grip_fields(v)?;
                InteractionContract::Grip {
                    hand,
                    target_entity,
                    target_landmark,
                    grip_kind,
                    grip_radius_m,
                    grip_shape,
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
                grip_shape,
                thumb_oppose,
                pole_hint,
            } => {
                // Keep the exact legacy byte stream for contracts without an explicit shape.
                h.write_u8(if grip_shape.is_some() { 4 } else { 2 });
                if let Some(shape) = grip_shape { shape.hash_into(h); }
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

pub(crate) fn turn_model(pose: &mut Pose, model: &[Affine], b: usize, r: Q) {
    let g = rotation_of(&model[b]);
    let local_r = qmul(qconj(g), qmul(r, g));
    pose.local[b].r = qnorm(qmul(pose.local[b].r, local_r));
}

pub(crate) fn set_model_rotation(skel: &Skeleton, pose: &mut Pose, model: &[Affine], b: usize, want: Q) {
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

    // Step 3: A rein is a default grip. Solving it and then curling the same
    // fingers again for an explicit grip starts the second solve inside the shaft.
    let contracts = actor.interactions.iter().take(MAX_ENTITY_INTERACTIONS);
    for &(_, hand, target_entity, ref target_landmark) in &mount_rein_jobs {
        if contracts.clone().any(|c| matches!(c,
            InteractionContract::Grip { hand: h, target_entity: id, target_landmark: name, .. }
                if *h == hand && *id == target_entity && name == target_landmark
        )) {
            continue;
        }
        let g = solve_grip(
            skel,
            &mut pose,
            &mut model,
            &world_xf,
            actor.landmarks,
            hand,
            target_entity,
            target_landmark,
            GripKind::Rein,
            DEFAULT_REIN_RADIUS_M,
            None,
            true,
            None,
            &resolve_target,
        );
        grips.push(g);
    }
    for c in contracts {
        if let InteractionContract::Grip {
            hand,
            target_entity,
            target_landmark,
            grip_kind,
            grip_radius_m,
            grip_shape,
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
                *grip_shape,
                *thumb_oppose,
                *pole_hint,
                &resolve_target,
            );
            grips.push(g);
        }
    }
    // Report the grip actually used, including a missing explicit target.
    for (m_idx, hand, entity, landmark) in mount_rein_jobs {
        let solved = grips.iter().rev().find(|g| {
            g.hand == Some(hand) && g.target_entity == entity && g.target_landmark == landmark
        });
        let err_mm = solved.filter(|g| !g.missing_target).map_or(999.0, |g| g.grip_contact_mm.max(g.arm_ik_miss_mm));
        match hand {
            HandSide::Left => mounts[m_idx].mount_rein_l_mm = Some(err_mm),
            HandSide::Right => mounts[m_idx].mount_rein_r_mm = Some(err_mm),
        }
    }

    // Step 4: FacialController (FACS emotions, deception tells, blinks, speech lip_flap).
    let has_gaze = actor
        .interactions
        .iter()
        .take(MAX_ENTITY_INTERACTIONS)
        .any(|c| matches!(c, InteractionContract::Gaze { .. }));
    let pre_facial_eye_l = skel.find("eye_l").map(|b| pose.local[b].r);
    let pre_facial_eye_r = skel.find("eye_r").map(|b| pose.local[b].r);
    if let Some(fc) = actor.facial {
        if has_gaze {
            // Omit `st.gaze_deg` inside Step 4 so Step 5 (`solve_gaze`) is the sole owner of
            // gaze-driven eye vergence and vertical eyelid follow (zero 2x double eyelid pitch),
            // while preserving all AU blinks (`AU45`), squints (`AU6/7`), and lid widening (`AU5`).
            fc.evaluate_without_gaze(skel, actor.time_s, actor.lip_flap, &mut pose);
            if let (Some(b), Some(r)) = (skel.find("eye_l"), pre_facial_eye_l) {
                pose.local[b].r = r;
            }
            if let (Some(b), Some(r)) = (skel.find("eye_r"), pre_facial_eye_r) {
                pose.local[b].r = r;
            }
        } else {
            fc.evaluate(skel, actor.time_s, actor.lip_flap, &mut pose);
        }
        skel.model_space(&pose, &mut model);
    }

    // Step 5: Unified Gaze LAST (chest -> neck -> head with world-up stabilization + per-eye
    // independent vergence ±25° yaw / ±18° pitch + coupled upper/lower eyelid follow).
    // Snapshot post-AU eyelid rotations so vertical gaze pitch is applied strictly ONCE (1x).
    let lid_bones = [
        skel.find("eyelid_l"),
        skel.find("eyelid_r"),
        skel.find("eyelid_lo_l"),
        skel.find("eyelid_lo_r"),
    ];
    let pre_gaze_lid_rots = lid_bones.map(|opt| opt.map(|b| pose.local[b].r));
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
            for (b_opt, r_opt) in lid_bones.into_iter().zip(pre_gaze_lid_rots) {
                if let (Some(b), Some(r)) = (b_opt, r_opt) {
                    pose.local[b].r = r;
                }
            }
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
// Step 3: Surface-closed-loop multi-prop SDF grip solver (`crate::grip_solver`)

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
    grip_shape: Option<GripShape>,
    thumb_oppose: bool,
    pole_hint: Option<V3>,
    resolve_target: &F,
) -> GripTelemetry
where
    F: Fn(u64, &str) -> Option<WorldLandmark>,
{
    let miss_out = || GripTelemetry {
        hand: Some(hand),
        target_entity,
        target_landmark: target_landmark.to_owned(),
        grip_kind: Some(grip_kind),
        missing_target: true,
        ..Default::default()
    };
    let Some(target_w) = resolve_target(target_entity, target_landmark) else { return miss_out() };
    let suf = hand.suffix();
    let (Some(upper), Some(fore), Some(hand_idx)) = (
        skel.find(&format!("upperarm_{suf}")),
        skel.find(&format!("forearm_{suf}")),
        skel.find(&format!("hand_{suf}")),
    ) else {
        return miss_out();
    };
    let Some(arm_chain) = Chain::new(skel, upper, fore, hand_idx) else { return miss_out() };

    let from_world = inverse(world_xf).unwrap_or(Affine::IDENTITY);
    let actor_scale = avg_scale(world_xf);
    let inv_scale = 1.0 / actor_scale;
    let base_r_w = if grip_radius_m > 1e-4 {
        grip_radius_m
    } else if target_w.radius_m > 1e-4 {
        target_w.radius_m
    } else {
        DEFAULT_GRIP_RADIUS_M
    };
    // Companion cross-section landmarks (`{lm}.taper/.ellipse/.riser`) are read in the prop's LOCAL frame.
    let pf_w = ortho_frame(target_w.frame[2], target_w.frame[1]);
    let shape_w = grip_shape.unwrap_or_else(|| GripShape::from_prop_landmarks(target_landmark, base_r_w, |nm| {
        resolve_target(target_entity, nm).map(|mut l| {
            let d = math3::sub(l.pos, target_w.pos);
            l.pos = [math3::dot(d, pf_w[0]), math3::dot(d, pf_w[1]), math3::dot(d, pf_w[2])];
            l
        })
    }));
    let shape_m = shape_w.scaled(inv_scale);
    let prop = crate::grip_solver::PropField::new(
        from_world.apply_point(target_w.pos),
        unit_or(from_world.apply_vector(target_w.frame[2]), [0.0, 0.0, 1.0]),
        unit_or(from_world.apply_vector(target_w.frame[1]), [0.0, 1.0, 0.0]),
        shape_m,
    );

    let wrist_rest = skel.heads[hand_idx];
    let (palm_rest_local, palmar_rest, distal_lm) = match landmarks.iter().find(|l| l.name == format!("hand.palm_{suf}")) {
        Some(lm) => (
            math3::sub(lm.pos, wrist_rest),
            unit_or(lm.frame[2], [-hand.sign(), 0.0, 0.0]),
            unit_or(lm.frame[1], [0.0, -1.0, 0.0]),
        ),
        None => {
            let d = math3::sub(skel.tails[hand_idx], wrist_rest);
            (math3::scale(d, 0.5), [-hand.sign(), 0.0, 0.0], unit_or(d, [0.0, -1.0, 0.0]))
        }
    };
    let (distal_rest, palm_len) = match skel.find(&format!("middle_1_{suf}")) {
        Some(m1) => {
            let v = math3::sub(skel.heads[m1], wrist_rest);
            (unit_or(math3::sub(v, math3::scale(palmar_rest, math3::dot(v, palmar_rest))), distal_lm), math3::length(v).max(0.05 * inv_scale))
        }
        None => (distal_lm, math3::length(math3::sub(skel.tails[hand_idx], wrist_rest)).max(0.07 * inv_scale)),
    };
    let radial_rest = match landmarks.iter().find(|l| l.name == format!("hand.grip_{suf}")) {
        Some(lm) => unit_or(lm.frame[1], [0.0, 0.0, 1.0]),
        None => unit_or(math3::scale(math3::cross(distal_rest, palmar_rest), -hand.sign()), [0.0, 0.0, 1.0]),
    };

    let plan = crate::grip_solver::plan_palmar_seat(
        landmarks, hand, wrist_rest, palm_rest_local, palmar_rest, distal_rest, radial_rest,
        palm_len, shape_m.effective_radius_m(), grip_kind, actor_scale,
    );
    let pole = pole_hint
        .map(|p| unit_or(p, [hand.sign() * 0.55, -0.65, -0.52]))
        .unwrap_or_else(|| unit_or([hand.sign() * 0.55, -0.65, -0.52], [0.0, -1.0, 0.0]));

    let arm_res = if matches!(grip_kind, GripKind::Power | GripKind::Rein) {
        let make_rot = |p_dir: V3| -> Q {
            qnorm(qmul(qaxis_rad(p_dir, plan.ulnar_deg.to_radians()), qframe(radial_rest, palmar_rest, prop.axis, p_dir)))
        };
        let app_raw = math3::sub(prop.center, model[upper].t);
        let app_p = math3::sub(app_raw, math3::scale(prop.axis, math3::dot(app_raw, prop.axis)));
        let u_app = if math3::length(app_p) > 1e-4 {
            math3::normalize(app_p)
        } else {
            unit_or(math3::scale(math3::cross(prop.fwd, prop.axis), -hand.sign()), [0.0, 0.0, 1.0])
        };
        let p_neutral = unit_or(math3::scale(math3::cross(prop.axis, u_app), -hand.sign()), prop.fwd);
        let (se, ce) = dmath::sin_cos(plan.target_ext_deg.to_radians());
        let mut p_want = unit_or(math3::add(math3::scale(p_neutral, ce), math3::scale(u_app, se)), p_neutral);
        let mut h_rot = make_rot(p_want);
        let mut res = {
            let seat_tgt = math3::sub(prop.center, math3::scale(p_want, prop.stand_off_along(p_want, plan.palm_clear_m)));
            two_bone_pole(skel, pose, model, &arm_chain, math3::sub(seat_tgt, qrot(h_rot, plan.seat_skin_rest)), pole, 1.0, Some(h_rot))
        };
        for _ in 0..2 {
            let fa_v = math3::sub(model[hand_idx].t, model[fore].t);
            if math3::length(fa_v) <= 1e-5 { break; }
            let (v_fa, p_now) = (math3::normalize(fa_v), unit_or(qrot(h_rot, palmar_rest), p_want));
            let delta = (plan.target_ext_deg - dmath::asin(math3::dot(v_fa, p_now).clamp(-1.0, 1.0)).to_degrees()).clamp(-40.0, 40.0);
            if delta.abs() < 0.20 { break; }
            let dir_sgn = if math3::dot(v_fa, math3::cross(prop.axis, p_now)) >= 0.0 { 1.0 } else { -1.0 };
            p_want = unit_or(qrot(qaxis_rad(prop.axis, (delta * dir_sgn).to_radians()), p_want), p_want);
            h_rot = make_rot(p_want);
            let seat_tgt = math3::sub(prop.center, math3::scale(p_want, prop.stand_off_along(p_want, plan.palm_clear_m)));
            res = two_bone_pole(skel, pose, model, &arm_chain, math3::sub(seat_tgt, qrot(h_rot, plan.seat_skin_rest)), pole, 1.0, Some(h_rot));
        }
        res
    } else {
        let h_rot = qframe(radial_rest, palmar_rest, prop.axis, prop.fwd);
        let seat_tgt = math3::sub(prop.center, math3::scale(prop.fwd, prop.stand_off_along(prop.fwd, plan.palm_clear_m)));
        two_bone_pole(skel, pose, model, &arm_chain, math3::sub(seat_tgt, qrot(h_rot, plan.seat_skin_rest)), pole, 1.0, Some(h_rot))
    };

    {
        let mut rest_m = Vec::with_capacity(skel.len());
        skel.model_space(&skel.rest_pose(), &mut rest_m);
        let q_hand_now = rotation_of(&model[hand_idx]);
        let g_fore_d = qnorm(qmul(rotation_of(&model[fore]), qconj(rotation_of(&rest_m[fore]))));
        let g_hand_d = qnorm(qmul(q_hand_now, qconj(rotation_of(&rest_m[hand_idx]))));
        let mut qw = qnorm(qmul(g_hand_d, qconj(g_fore_d)));
        if qw[3] < 0.0 { qw = [-qw[0], -qw[1], -qw[2], -qw[3]]; }
        let fa_v = math3::sub(model[hand_idx].t, model[fore].t);
        if math3::length(fa_v) > 1e-5 {
            let fa_ax = math3::normalize(fa_v);
            let tw = 2.0 * dmath::atan2(math3::dot([qw[0], qw[1], qw[2]], fa_ax), qw[3]);
            let fore_tw = (0.85 * tw).clamp((-115.0f32).to_radians(), (115.0f32).to_radians());
            if fore_tw.abs() > 1e-4 {
                turn_model(pose, model, fore, qaxis_rad(fa_ax, fore_tw));
                ik::fk_from(skel, pose, model, fore);
                set_model_rotation(skel, pose, model, hand_idx, q_hand_now);
                ik::fk_from(skel, pose, model, hand_idx);
            }
        }
    }

    let seat_skin_posed = math3::add(model[hand_idx].t, qrot(rotation_of(&model[hand_idx]), plan.seat_skin_rest));
    let phi_seat = prop.phi(seat_skin_posed);
    let grip_contact_mm = phi_seat.abs() * actor_scale * 1000.0;
    let (has_hand_bones, grip_thumb_wrap_mm, thumb_finger_dot, digit_pen_m) =
        crate::grip_solver::solve_digits_sdf(
            skel, pose, model, hand, hand_idx, palmar_rest, distal_rest, &prop, &plan.env,
            grip_kind, thumb_oppose, plan.hand_scale, actor_scale,
        );
    let max_skin_pen_m = (-phi_seat).max(0.0).max(digit_pen_m);

    GripTelemetry {
        hand: Some(hand),
        target_entity,
        target_landmark: target_landmark.to_owned(),
        grip_kind: Some(grip_kind),
        grip_contact_mm,
        grip_thumb_wrap_mm,
        thumb_finger_dot,
        grip_penetration_mm: max_skin_pen_m * actor_scale * 1000.0,
        arm_ik_miss_mm: arm_res.reach.miss * actor_scale * 1000.0,
        arm_orient_err_deg: arm_res.orient_err_deg,
        has_hand_bones,
        missing_target: false,
    }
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
        const UPPER_LID_GAZE_FOLLOW: f32 = 0.53;
        const LOWER_LID_GAZE_FOLLOW: f32 = 0.22;
        let mut lid_up_pitch_deg = 0.0f32;
        if let Some(lu) = lid_up_opt {
            let cur_e = euler_of(pose.local[lu].r);
            let target_lid = (cur_e[0] + pitch * UPPER_LID_GAZE_FOLLOW).clamp(-20.0, 44.0);
            pose.local[lu].r = qeuler([target_lid, cur_e[1], cur_e[2]]);
            lid_up_pitch_deg = target_lid;
            ik::fk_from(skel, pose, model, lu);
        }
        if let Some(ll) = lid_lo_opt {
            let cur_e = euler_of(pose.local[ll].r);
            let target_lo = (cur_e[0] + pitch * LOWER_LID_GAZE_FOLLOW).clamp(-14.0, 14.0);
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
            let ideal_lid = pitch * UPPER_LID_GAZE_FOLLOW;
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
            grip_shape: None,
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

        // An explicit ellipse must reach IK even when its mean radius matches the
        // cylinder. Replaying the saved request must produce the very same pose.
        let mut elliptical = grip[0].clone();
        let InteractionContract::Grip { grip_shape, .. } = &mut elliptical else { unreachable!() };
        *grip_shape = Some(GripShape::EllipticalHilt { rx: 0.012, rz: 0.024 });
        let restored = [InteractionContract::from_json(&elliptical.to_json()).unwrap()];
        actors[0].interactions = std::slice::from_ref(&elliptical);
        let shaped = solve_scene(&mut actors);
        assert_ne!(res.actors[&1].pose, shaped.actors[&1].pose);
        actors[0].interactions = &restored;
        assert_eq!(solve_scene(&mut actors).actors[&1].pose, shaped.actors[&1].pose);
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
                grip_shape: None,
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

            let mut explicit = mount.clone();
            explicit.push(InteractionContract::Grip {
                hand: HandSide::Left, target_entity: 10, target_landmark: "bridle.rein_l".into(),
                grip_kind: GripKind::Pinch, grip_shape: None, grip_radius_m: 0.012, thumb_oppose: true, pole_hint: None,
            });
            actors[1].interactions = &explicit;
            let combined = solve_scene(&mut actors);
            let rider = &combined.actors[&20];
            assert_eq!(rider.grips.len(), 2);
            let pinch = rider.grips.iter().find(|g| g.hand == Some(HandSide::Left)).unwrap();
            assert_eq!(pinch.grip_kind, Some(GripKind::Pinch));
            assert!(!pinch.missing_target);
            assert_eq!(rider.mounts[0].mount_rein_l_mm, Some(pinch.grip_contact_mm.max(pinch.arm_ik_miss_mm)));
            assert_eq!(rider.mounts[0].mount_rein_r_mm, mt.mount_rein_r_mm);
            let mut single = explicit.clone();
            if let InteractionContract::Mount { rein_l, .. } = &mut single[0] {
                *rein_l = None;
            }
            actors[1].interactions = &single;
            assert_eq!(rider.model_bones, solve_scene(&mut actors).actors[&20].model_bones);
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
                grip_shape: None,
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
    fn explicit_grip_geometry_survives_round_trip_and_distinguishes_equal_mean_radii() {
        let contract = |shape: GripShape| {
            let json = Json::obj([
                ("kind", Json::from("grip")), ("hand", Json::from("right")),
                ("target_entity", Json::from(2u64)), ("target_landmark", Json::from("prop.grip")),
                ("grip_shape", shape.to_json()), ("grip_radius_m", Json::from(0.014)),
            ]);
            let grip = InteractionContract::from_json(&json).unwrap();
            let saved = grip.to_json();
            assert_eq!(saved.get("grip_shape"), json.get("grip_shape"));
            assert_eq!(InteractionContract::from_json(&saved).unwrap(), grip);
            let mut hash = StableHasher::new();
            grip.hash_into(&mut hash);
            hash.finish()
        };
        assert_ne!(contract(GripShape::EllipticalHilt { rx: 0.011, rz: 0.017 }),
            contract(GripShape::EllipticalHilt { rx: 0.017, rz: 0.011 }));
        assert_ne!(contract(GripShape::TaperedHaft { r0: 0.012, r1: 0.016, span: 0.14 }),
            contract(GripShape::CurvedRiser { r: 0.014, curvature: 2.0 }));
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
                    grip_shape: None,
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

    #[test]
    fn gaze_vertical_eyelid_pitch_applied_strictly_once_with_facial_controller() {
        let (skel, lms) = make_human_71_rig();
        let eye_l = skel.find("eye_l").unwrap();
        let eye_r = skel.find("eye_r").unwrap();
        let lid_l = skel.find("eyelid_l").unwrap();
        let lid_r = skel.find("eyelid_r").unwrap();
        let lo_l = skel.find("eyelid_lo_l").unwrap();
        let lo_r = skel.find("eyelid_lo_r").unwrap();
        let eye_mid_y = 0.5 * (skel.heads[eye_l][1] + skel.heads[eye_r][1]);
        let eye_mid_z = 0.5 * (skel.heads[eye_l][2] + skel.heads[eye_r][2]);
        let tan15 = dmath::sin(15.0f32.to_radians()) / dmath::cos(15.0f32.to_radians());

        for sign in [1.0f32, -1.0f32] {
            // Configure FacialController with simultaneous `gaze = [0, ±15°]` AND live Unified Gaze
            // targeting `±15°` vertical pitch (`head_share = 0` so eyes take the full 15° pitch).
            let fc = FacialController::new(
                FacialParams {
                    gaze: Some([0.0, 15.0 * sign]),
                    micro_life: false,
                    expressiveness: 0.0,
                    ..Default::default()
                },
                0.0,
            );
            let target_pos = [0.0, eye_mid_y - sign * tan15, eye_mid_z + 1.0];
            let target_lms = vec![ModelLandmark {
                name: "gaze.pt".into(),
                bone_idx: None,
                pos: [0.0; 3],
                frame: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
                radius_m: 0.01,
            }];
            let contracts = [InteractionContract::Gaze {
                target_entity: 2,
                target_landmark: "gaze.pt".into(),
                weight: 1.0,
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
                    facial: Some(&fc),
                    time_s: 0.0,
                    lip_flap: 0.0,
                    secondary: None,
                    wind: WindField::calm(),
                    secondary_dt_s: 0.0,
                },
                InteractActor {
                    entity_id: 2,
                    world_transform: Affine::translate(target_pos),
                    skeleton: None,
                    base_pose: None,
                    landmarks: &target_lms,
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
            let pose = res.actors[&1].pose.as_ref().unwrap();
            for ub in [lid_l, lid_r] {
                let up_deg = euler_of(pose.local[ub].r)[0] * sign;
                assert!(
                    (7.8..=8.2).contains(&up_deg),
                    "gaze_pitch={}° upper eyelid pitched {up_deg:.3}° (expected ~7.8..=8.2°, NEVER ~16° double-pitch)",
                    15.0 * sign
                );
            }
            for lb in [lo_l, lo_r] {
                let lo_deg = euler_of(pose.local[lb].r)[0] * sign;
                assert!(
                    (3.0..=3.6).contains(&lo_deg),
                    "gaze_pitch={}° lower eyelid pitched {lo_deg:.3}° (expected ~3.3° 1x follow)",
                    15.0 * sign
                );
            }
        }
    }
}
