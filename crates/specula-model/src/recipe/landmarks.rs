//! Persisted model landmarks, anatomical proportion facts, prop socket parsing,
//! and post-part secondary bone chain metadata (`docs/design/REALISM_SIGHT_HANDLES.md` §3.1, §3.4).
//!
//! # Prop `"sockets"` / `"landmarks"` recipe syntax
//!
//! Both a recipe's top-level object and any individual part object accept an optional `"sockets"`
//! (or alias `"landmarks"`, never both on the same object) map of named attachment points:
//! ```text
//! "sockets": {
//!   "hilt.grip": {
//!     "at": [0, 0.12, 0],            // required: [x, y, z] in metres (numbers or expressions)
//!     "bone": "root",                // optional: bone name in Model::rig (requires "rig")
//!     "forward": [0, 0, 1],          // optional: non-zero direction (default [0, 0, 1])
//!     "up": [0, 1, 0],               // optional: non-zero, non-collinear with forward (default [0, 1, 0])
//!     "radius": 0.018                // optional: non-negative contact/grip radius in metres (default 0)
//!   }
//! }
//! ```
//! Part sockets follow the part's rigid `ops` (`move`, `rotate`, `scale`, `mirror` with `keep: false`)
//! and then the recipe's rigid `finish` ops; top-level sockets follow the recipe's rigid `finish` ops.

use std::collections::{BTreeMap, BTreeSet};

use specula_core::hash::StableHasher;
use specula_core::Json;

use crate::error::{ErrorCode, RecipeError};
use crate::expr::Expr;
use crate::homo::caput::{HeadLandmarks, StyleOverrides};
use crate::homo::forma::{BodyStyleOverrides, BuiltBody, HandFrame, DIGIT_NAMES};
use crate::homo::hand_envelope::HandSurfaceEnvelope;
use crate::math3::{self, Affine, V3};
use crate::nervus::planum_data::{plan_inspect_data, BodyPlanData, BuiltPlanBody};
use crate::pilus::{HairAnchorSet, HairStyle};
use crate::rig::{Bone, Rig, MAX_BONES};

use super::{e, type_err, Ctx, Node, Parser, Val, MAX_EXTENT_M};

/// Maximum number of persisted landmarks on one [`crate::Model`].
pub const MAX_MODEL_LANDMARKS: usize = 384;

/// Maximum total appended secondary chain bones on one [`crate::Model`]
/// (matches `specula_anim::secondary::MAX_SECONDARY_BONES = 64`).
pub const MAX_MODEL_SECONDARY_BONES: usize = 64;

/// A named rest-pose landmark or attachment socket persisted on [`crate::ModelExtras`].
#[derive(Clone, Debug, PartialEq)]
pub struct ModelLandmark {
    /// Stable dotted name (e.g. `"head.eye_l.pupil"`, `"hand.grip_l"`, `"trunk.withers"`, `"hilt.grip"`).
    pub name: String,
    /// Resolved bone index in [`crate::Model::rig`], if the model is rigged and a host bone matched.
    pub bone_idx: Option<u16>,
    /// Rest-pose model-space position in metres.
    pub pos: [f32; 3],
    /// Orthonormal right-handed basis `[right, up, forward]` in rest model space.
    pub frame: [[f32; 3]; 3],
    /// Optional contact, grip, or feature radius in metres (`0.0` for point-only landmarks).
    pub radius_m: f32,
}

/// Persisted anatomical and proportion summary emitted by `homo_body`, `homo_head`, and `body_plan`.
#[derive(Clone, Debug, PartialEq)]
pub struct AnatomyFacts {
    /// Source generator kind: `"homo_body"`, `"homo_head"`, or `"body_plan"`.
    pub kind: String,
    /// Biological sex (`"female"` or `"male"` for human kinds; `None` for `body_plan`).
    pub sex: Option<String>,
    /// Age in years (for human kinds; `None` for `body_plan`).
    pub age_years: Option<f32>,
    /// Style preset (`"realistic"`, `"anime"`, or plan name for `body_plan`).
    pub style_mode: Option<String>,
    /// Stature in metres (morphed mesh height for `homo_body`, corpus stature for `homo_head`,
    /// withers height for `body_plan`).
    pub stature_m: Option<f32>,
    /// Weight ratio relative to stature-expected ANSUR II mean (`1.0` = average; `None` for `body_plan`).
    pub build_factor: Option<f32>,
    /// Head height (`vertex.y - menton.y`) in metres for human kinds.
    pub head_height_m: Option<f32>,
    /// `stature_m / head_height_m` for human kinds.
    pub heads_in_stature: Option<f32>,
    /// Eyeball radius in metres for human kinds.
    pub eye_radius_m: Option<f32>,
    /// Palpebral fissure horizontal opening in metres for human kinds.
    pub eye_opening_m: Option<f32>,
    /// Palpebral fissure vertical height in metres for human kinds.
    pub eye_height_m: Option<f32>,
    /// `eye_opening_m / head_width_m` for human kinds.
    pub eye_to_head_ratio: Option<f32>,
    /// `eye_height_m / eye_opening_m` for human kinds.
    pub eye_height_ratio: Option<f32>,
    /// Effective iris ratio (`0.41` realistic default, `0.50` anime default) for human kinds.
    pub iris_ratio: Option<f32>,
    /// Corpus traits (`traits.*`, empty for `body_plan`).
    pub traits: BTreeMap<String, f32>,
    /// Applied numeric overrides (`overrides.*` for human kinds, `scales.*` for `body_plan`).
    pub overrides: BTreeMap<String, f32>,
    /// Non-root rig bone lengths normalized by stature (human) or trunk length (`body_plan`).
    pub bone_ratios: BTreeMap<String, f32>,
    /// Optional character DNA identifier (populated by Wave B `"dna"`).
    pub dna_id: Option<String>,
}

/// Plain-data descriptor for one appended secondary animation bone chain in [`crate::Model::rig`].
///
/// Mirrors the per-chain fields `specula_anim::secondary::SecondaryChainConfig` needs without
/// coupling `specula-model` to `specula-anim`.
#[derive(Clone, Debug, PartialEq)]
pub struct SecondaryChainMeta {
    /// Chain name (e.g. `"hair_back_l"`, `"hair_ponytail"`, `"mane_l"`, `"tail_plume"`).
    pub name: String,
    /// Recipe part name that generated this chain.
    pub part_name: String,
    /// Ordered bone indices into [`crate::Model::rig`], each a direct child of the previous.
    pub bones: Vec<u16>,
    /// Verified host parent bone index in [`crate::Model::rig`] (parent of `bones[0]`).
    pub host_parent: u16,
    /// Verified host parent bone name (e.g. `"head"`, `"neck"`, `"tail_tip"`).
    pub host_parent_name: String,
    /// `true` for creature mane/fur/tail chains, `false` for human scalp hair chains.
    pub is_creature_fur: bool,
    /// Fibre Young's modulus in GPa (B6b dry baseline `3.85`).
    pub youngs_modulus_gpa: f32,
    /// Default moisture fraction (`0.0` dry .. `1.0` wet).
    pub wetness: f32,
    /// Hair-on-hair static friction (`0.18` dry hair, `0.24` fur).
    pub friction: f32,
    /// Restoring spring stiffness (`0.24` dry hair, `0.38` fur).
    pub stiffness: f32,
    /// Velocity damping (`0.12` dry hair, `0.20` fur).
    pub damping: f32,
    /// Aerodynamic wind coupling (`0.35` dry hair, `0.22` fur).
    pub drag: f32,
    /// Parent linear/angular inertia coupling (`1.0`).
    pub parent_inertia: f32,
    /// Maximum bend deflection per segment in degrees (`75.0` hair, `55.0` fur).
    pub max_bend_deg: f32,
    /// Anatomical capsule clearance margin in metres (`0.004`).
    pub margin_m: f32,
    /// PBD projection iterations per fixed step (`3`).
    pub iterations: u8,
}

impl SecondaryChainMeta {
    /// B6b baseline parameters for a hair or creature fur secondary chain.
    pub(super) fn from_pilus(
        name: String,
        part_name: String,
        bones: Vec<u16>,
        host_parent: u16,
        host_parent_name: String,
        is_creature_fur: bool,
    ) -> Self {
        if is_creature_fur {
            Self {
                name,
                part_name,
                bones,
                host_parent,
                host_parent_name,
                is_creature_fur: true,
                youngs_modulus_gpa: 3.85,
                wetness: 0.0,
                friction: 0.24,
                stiffness: 0.38,
                damping: 0.20,
                drag: 0.22,
                parent_inertia: 1.0,
                max_bend_deg: 55.0,
                margin_m: 0.004,
                iterations: 3,
            }
        } else {
            Self {
                name,
                part_name,
                bones,
                host_parent,
                host_parent_name,
                is_creature_fur: false,
                youngs_modulus_gpa: 3.85,
                wetness: 0.0,
                friction: 0.18,
                stiffness: 0.24,
                damping: 0.12,
                drag: 0.35,
                parent_inertia: 1.0,
                max_bend_deg: 75.0,
                margin_m: 0.004,
                iterations: 3,
            }
        }
    }

    /// Cloth / leather / rein secondary chain parameters derived from [`crate::vestis::FabricPreset`].
    pub(super) fn from_garment(
        name: String,
        part_name: String,
        bones: Vec<u16>,
        host_parent: u16,
        host_parent_name: String,
        fabric: crate::vestis::FabricPreset,
    ) -> Self {
        let (youngs_modulus_gpa, friction, stiffness, damping, drag, max_bend_deg, margin_m, iterations) = fabric.physics();
        Self {
            name,
            part_name,
            bones,
            host_parent,
            host_parent_name,
            is_creature_fur: matches!(fabric, crate::vestis::FabricPreset::Rein),
            youngs_modulus_gpa,
            wetness: 0.0,
            friction,
            stiffness,
            damping,
            drag,
            parent_inertia: 1.0,
            max_bend_deg,
            margin_m,
            iterations,
        }
    }
}

/// Parsed prop socket / landmark declaration from a recipe or part.
#[derive(Clone, Debug)]
pub(super) struct SocketDef {
    pub(super) path: String,
    pub(super) name: String,
    pub(super) at: [Expr; 3],
    pub(super) bone: Option<String>,
    pub(super) forward: Option<[Expr; 3]>,
    pub(super) up: Option<[Expr; 3]>,
    pub(super) radius: Option<Expr>,
}

/// Pending landmark collected during `build_parts`, before final rig bone resolution.
#[derive(Clone, Debug)]
pub(super) struct RawLandmark {
    pub(super) name: String,
    pub(super) bone_candidates: Vec<String>,
    pub(super) strict_bone: bool,
    pub(super) bone_path: Option<String>,
    pub(super) pos: [f32; 3],
    pub(super) frame: [[f32; 3]; 3],
    pub(super) radius_m: f32,
    /// `true` for explicit recipe/part `"sockets"`/`"landmarks"` (hashed into `Model::hash`);
    /// `false` for derived anatomy landmarks (excluded from `Model::hash` for backward compatibility).
    pub(super) declared: bool,
}

/// Cached sibling host anchors for `pilus` `"host": "<part_name>"`.
#[derive(Clone, Debug)]
pub(super) struct PilusHost {
    pub(super) anchors: HairAnchorSet,
    pub(super) is_creature: bool,
    pub(super) is_anime: bool,
}

/// Pending secondary chain bones collected from a `pilus` or `garment` part for the post-part rig extension pass.
#[derive(Clone, Debug)]
pub(super) struct PilusChains {
    pub(super) piece_indices: Vec<usize>,
    pub(super) part_name: String,
    pub(super) style: HairStyle,
    pub(super) fabric: Option<crate::vestis::FabricPreset>,
    pub(super) chain_bones: Vec<Bone>,
    pub(super) chain_host_parents: Vec<String>,
    pub(super) to_part: Option<Affine>,
}

// ---------------------------------------------------------------------------------------------
// Orthonormal basis & transform helpers

const IDENTITY_FRAME: [[f32; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

#[inline]
fn canon_f32(v: f32) -> f32 {
    if v == 0.0 { 0.0 } else { v }
}

#[inline]
fn canon_v3(v: [f32; 3]) -> [f32; 3] {
    [canon_f32(v[0]), canon_f32(v[1]), canon_f32(v[2])]
}

#[inline]
fn unit_v3(v: V3) -> Option<V3> {
    let l = math3::length(v);
    if l.is_finite() && l > 1e-6 {
        Some(canon_v3(math3::scale(v, 1.0 / l)))
    } else {
        None
    }
}

/// Builds a right-handed orthonormal `[right, up, forward]` basis from `forward` and optional `up`.
pub(super) fn orthonormal_frame(forward: V3, up_hint: Option<V3>) -> [[f32; 3]; 3] {
    let fwd = unit_v3(forward).unwrap_or([0.0, 0.0, 1.0]);
    let up_ref = up_hint.and_then(unit_v3).unwrap_or([0.0, 1.0, 0.0]);
    let up_ref = if math3::dot(up_ref, fwd).abs() > 0.995 {
        if fwd[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [0.0, 0.0, 1.0] }
    } else {
        up_ref
    };
    let right = unit_v3(math3::cross(up_ref, fwd)).unwrap_or([1.0, 0.0, 0.0]);
    let up = unit_v3(math3::cross(fwd, right)).unwrap_or([0.0, 1.0, 0.0]);
    [right, up, fwd]
}

/// Builds a right-handed orthonormal `[right, up, forward]` basis whose `up` matches `up_dir`.
pub(super) fn frame_from_up(up_dir: V3, forward_hint: V3) -> [[f32; 3]; 3] {
    let up = unit_v3(up_dir).unwrap_or([0.0, 1.0, 0.0]);
    let fwd_ref = unit_v3(forward_hint).unwrap_or([0.0, 0.0, 1.0]);
    let fwd_ref = if math3::dot(up, fwd_ref).abs() > 0.995 {
        if up[2].abs() < 0.9 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] }
    } else {
        fwd_ref
    };
    let right = unit_v3(math3::cross(up, fwd_ref)).unwrap_or([1.0, 0.0, 0.0]);
    let fwd = unit_v3(math3::cross(right, up)).unwrap_or([0.0, 0.0, 1.0]);
    [right, up, fwd]
}

/// Transforms a [`RawLandmark`] by rigid/affine `xf`, keeping `frame` strictly right-handed orthonormal.
pub(super) fn transform_raw(lm: &mut RawLandmark, xf: &Affine) {
    if *xf == Affine::IDENTITY {
        return;
    }
    lm.pos = canon_v3(xf.apply_point(lm.pos));
    let up_t = xf.apply_vector(lm.frame[1]);
    let fwd_t = xf.apply_vector(lm.frame[2]);
    lm.frame = orthonormal_frame(fwd_t, Some(up_t));
    if lm.radius_m > 0.0 {
        let s = (math3::length(xf.cols[0]) + math3::length(xf.cols[1]) + math3::length(xf.cols[2])) / 3.0;
        if s.is_finite() && s > 0.0 {
            lm.radius_m = canon_f32(lm.radius_m * s);
        }
    }
}

/// Composes the rigid ops (`move`, `rotate`, `scale`, `mirror` with `keep: false`) in `ops`.
/// Non-rigid mesh/colour ops and `mirror` with `keep: true` are skipped without error.
pub(super) fn rigid_ops_affine(ctx: &Ctx, ops: &[Node]) -> Result<Affine, RecipeError> {
    let mut t = Affine::IDENTITY;
    for op in ops {
        if let Some(w) = &op.when {
            if ctx.eval(w, &format!("{}.when", op.path))? == 0.0 {
                continue;
            }
        }
        if op.op == "mirror" && ctx.bool(op, "keep", true) {
            continue;
        }
        if let Some(a) = ctx.rig_affine(op)? {
            t = a.then_after(&t);
        }
    }
    Ok(t)
}

// ---------------------------------------------------------------------------------------------
// Strict socket / landmark block parsing & evaluation

fn valid_socket_name(s: &str) -> bool {
    let mut chars = s.chars();
    let Some(first) = chars.next() else { return false };
    (first.is_ascii_alphabetic() || first == '_')
        && s.len() <= 64
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
}

fn parse_expr_vec3(p: &Parser, path: &str, v: &Json) -> Result<[Expr; 3], RecipeError> {
    let items = v.as_array().ok_or_else(|| type_err(path, "[x, y, z]"))?;
    if items.len() != 3 {
        return Err(type_err(path, "[x, y, z] (3 numbers)"));
    }
    Ok([
        p.expr(&format!("{path}[0]"), &items[0])?,
        p.expr(&format!("{path}[1]"), &items[1])?,
        p.expr(&format!("{path}[2]"), &items[2])?,
    ])
}

/// Parses an optional `"sockets"` (alias `"landmarks"`) object on a recipe or part.
pub(super) fn parse_sockets(
    p: &Parser,
    parent_path: &str,
    sockets_val: Option<&Json>,
    landmarks_val: Option<&Json>,
    has_rig: bool,
) -> Result<Vec<SocketDef>, RecipeError> {
    let (key, val) = match (sockets_val, landmarks_val) {
        (None, None) => return Ok(Vec::new()),
        (Some(_), Some(_)) => {
            let at = if parent_path.is_empty() { "landmarks".to_owned() } else { format!("{parent_path}.landmarks") };
            return Err(e(&at, ErrorCode::WrongType, "give either \"sockets\" or \"landmarks\", not both"));
        }
        (Some(v), None) => ("sockets", v),
        (None, Some(v)) => ("landmarks", v),
    };
    let base = if parent_path.is_empty() { key.to_owned() } else { format!("{parent_path}.{key}") };
    let obj = val.as_object().ok_or_else(|| type_err(&base, "an object mapping socket names to {\"at\": [x, y, z], ...}"))?;
    if obj.len() > MAX_MODEL_LANDMARKS {
        return Err(
            e(&base, ErrorCode::Limit, format!("{} sockets; at most {MAX_MODEL_LANDMARKS}", obj.len()))
                .with_numbers(obj.len() as f64, MAX_MODEL_LANDMARKS as f64),
        );
    }
    let mut out = Vec::with_capacity(obj.len());
    for (name, def) in obj {
        let sp = format!("{base}.{name}");
        if !valid_socket_name(name) {
            return Err(e(&sp, ErrorCode::WrongType, "socket names start with a letter or _ and use letters, digits, _, . or - (<= 64 chars)"));
        }
        let map = def.as_object().ok_or_else(|| type_err(&sp, "{\"at\": [x, y, z], \"bone\"?, \"forward\"?, \"up\"?, \"radius\"?}"))?;
        let mut at: Option<[Expr; 3]> = None;
        let mut bone: Option<String> = None;
        let mut forward: Option<[Expr; 3]> = None;
        let mut up: Option<[Expr; 3]> = None;
        let mut radius: Option<Expr> = None;
        for (fk, fv) in map {
            let fp = format!("{sp}.{fk}");
            match fk.as_str() {
                "at" => at = Some(parse_expr_vec3(p, &fp, fv)?),
                "bone" => {
                    if !has_rig {
                        return Err(e(&fp, ErrorCode::MissingField, "a socket's \"bone\" needs a \"rig\" section in the recipe"));
                    }
                    let b = fv.as_str().ok_or_else(|| type_err(&fp, "a bone name string"))?;
                    if b.is_empty() {
                        return Err(e(&fp, ErrorCode::WrongType, "bone name must not be empty"));
                    }
                    bone = Some(b.to_owned());
                }
                "forward" => forward = Some(parse_expr_vec3(p, &fp, fv)?),
                "up" => up = Some(parse_expr_vec3(p, &fp, fv)?),
                "radius" => radius = Some(p.expr(&fp, fv)?),
                _ => {
                    return Err(e(
                        &fp,
                        ErrorCode::UnknownField,
                        format!("'{fk}' is not a field of a socket; it accepts: at, bone, forward, up, radius"),
                    ));
                }
            }
        }
        let Some(at) = at else {
            return Err(e(&format!("{sp}.at"), ErrorCode::MissingField, "a socket needs an \"at\": [x, y, z] position"));
        };
        out.push(SocketDef { path: sp, name: name.clone(), at, bone, forward, up, radius });
    }
    Ok(out)
}

fn eval_vec3_expr(ctx: &Ctx, ex: &[Expr; 3], path: &str) -> Result<V3, RecipeError> {
    let x = ctx.eval(&ex[0], &format!("{path}[0]"))? as f32;
    let y = ctx.eval(&ex[1], &format!("{path}[1]"))? as f32;
    let z = ctx.eval(&ex[2], &format!("{path}[2]"))? as f32;
    if !(x.is_finite() && y.is_finite() && z.is_finite()) {
        return Err(e(path, ErrorCode::OutOfRange, "vector component is not finite"));
    }
    Ok([x, y, z])
}

/// Evaluates parsed [`SocketDef`]s in `ctx`, strictly checking extents, non-zero axes, and ranges.
pub(super) fn eval_sockets(ctx: &Ctx, defs: &[SocketDef]) -> Result<Vec<RawLandmark>, RecipeError> {
    let mut out = Vec::with_capacity(defs.len());
    for s in defs {
        let pos = eval_vec3_expr(ctx, &s.at, &format!("{}.at", s.path))?;
        if !pos.iter().all(|v| v.abs() <= MAX_EXTENT_M) {
            return Err(e(&format!("{}.at", s.path), ErrorCode::OutOfRange, format!("socket position must be within ±{MAX_EXTENT_M} m")));
        }
        let fwd_opt = match &s.forward {
            Some(ex) => {
                let v = eval_vec3_expr(ctx, ex, &format!("{}.forward", s.path))?;
                let Some(u) = unit_v3(v) else {
                    return Err(e(&format!("{}.forward", s.path), ErrorCode::OutOfRange, "socket \"forward\" must be non-zero"));
                };
                Some(u)
            }
            None => None,
        };
        let up_opt = match &s.up {
            Some(ex) => {
                let v = eval_vec3_expr(ctx, ex, &format!("{}.up", s.path))?;
                let Some(u) = unit_v3(v) else {
                    return Err(e(&format!("{}.up", s.path), ErrorCode::OutOfRange, "socket \"up\" must be non-zero"));
                };
                Some(u)
            }
            None => None,
        };
        if let (Some(f), Some(u)) = (fwd_opt, up_opt) {
            if math3::length(math3::cross(u, f)) <= 1e-4 {
                return Err(e(&format!("{}.up", s.path), ErrorCode::OutOfRange, "socket \"forward\" and \"up\" must not be collinear"));
            }
        }
        let frame = match (fwd_opt, up_opt) {
            (Some(f), Some(u)) => orthonormal_frame(f, Some(u)),
            (Some(f), None) => orthonormal_frame(f, None),
            (None, Some(u)) => frame_from_up(u, [0.0, 0.0, 1.0]),
            (None, None) => IDENTITY_FRAME,
        };
        let radius_m = match &s.radius {
            Some(ex) => {
                let v = ctx.eval(ex, &format!("{}.radius", s.path))?;
                if !v.is_finite() || !(0.0..=f64::from(MAX_EXTENT_M)).contains(&v) {
                    return Err(
                        e(&format!("{}.radius", s.path), ErrorCode::OutOfRange, format!("socket radius {v} is outside 0..={MAX_EXTENT_M} m"))
                            .with_numbers(v, f64::from(MAX_EXTENT_M)),
                    );
                }
                canon_f32(v as f32)
            }
            None => 0.0,
        };
        let (bone_candidates, strict_bone, bone_path) = match &s.bone {
            Some(b) => (vec![b.clone()], true, Some(format!("{}.bone", s.path))),
            None => (Vec::new(), false, None),
        };
        out.push(RawLandmark {
            name: s.name.clone(),
            bone_candidates,
            strict_bone,
            bone_path,
            pos: canon_v3(pos),
            frame,
            radius_m,
            declared: true,
        });
    }
    Ok(out)
}

// ---------------------------------------------------------------------------------------------
// Anatomy emitters: homo_head, homo_body, body_plan

fn raw_derived(name: impl Into<String>, bones: &[&str], pos: [f32; 3], frame: [[f32; 3]; 3], radius_m: f32) -> RawLandmark {
    RawLandmark {
        name: name.into(),
        bone_candidates: bones.iter().map(|s| (*s).to_owned()).collect(),
        strict_bone: false,
        bone_path: None,
        pos: canon_v3(pos),
        frame,
        radius_m: canon_f32(radius_m.max(0.0)),
        declared: false,
    }
}

fn head_point_bones(name: &str) -> &'static [&'static str] {
    if name == "head.eye_l.pupil" {
        &["eye_l", "head"]
    } else if name == "head.eye_r.pupil" {
        &["eye_r", "head"]
    } else if name == "head.face.menton"
        || name.starts_with("head.chin.")
        || name.starts_with("head.jaw.")
        || name == "head.mouth.lower_mid"
        || name == "head.mouth.sublabiale"
    {
        &["jaw", "head"]
    } else {
        &["head"]
    }
}

fn head_point_frame(name: &str) -> [[f32; 3]; 3] {
    if name.starts_with("head.ear_l.") {
        orthonormal_frame([1.0, 0.0, 0.0], Some([0.0, 1.0, 0.0]))
    } else if name.starts_with("head.ear_r.") {
        orthonormal_frame([-1.0, 0.0, 0.0], Some([0.0, 1.0, 0.0]))
    } else {
        IDENTITY_FRAME
    }
}

fn head_point_radius(name: &str, lm: &HeadLandmarks) -> f32 {
    if name == "head.eye_l.pupil" || name == "head.eye_r.pupil" {
        lm.eye_radius as f32
    } else if name == "head.ear_l.rim" || name == "head.ear_r.rim" {
        (0.5 * lm.ear_breadth) as f32
    } else {
        0.0
    }
}

fn push_head_landmarks(lm: &HeadLandmarks, out: &mut Vec<RawLandmark>) {
    for (name, &p) in &lm.points {
        out.push(raw_derived(
            name.clone(),
            head_point_bones(name),
            [p[0] as f32, p[1] as f32, p[2] as f32],
            head_point_frame(name),
            head_point_radius(name, lm),
        ));
    }
    if let (Some(l), Some(r)) = (lm.pt("head.eye_l.pupil"), lm.pt("head.eye_r.pupil")) {
        let mid = [(0.5 * (l[0] + r[0])) as f32, (0.5 * (l[1] + r[1])) as f32, (0.5 * (l[2] + r[2])) as f32];
        out.push(raw_derived("head.eyes_mid", &["head"], mid, IDENTITY_FRAME, (0.032 * lm.face_scale) as f32));
    }
    out.push(raw_derived(
        "head.vertex",
        &["head"],
        [lm.vertex[0] as f32, lm.vertex[1] as f32, lm.vertex[2] as f32],
        IDENTITY_FRAME,
        lm.head_half[0].min(lm.head_half[1]) as f32,
    ));
    // Canonical anatomical hairline midpoint aligned 1:1 with `pilus.rs`, G1 Da Vinci upper-third, & Sight v3 V3-2.
    if !lm.points.contains_key("head.hair.trichion") {
        let head_rz = lm.head_half[1].max(0.068);
        let glabella = lm
            .pt("head.face.glabella")
            .unwrap_or([0.0, lm.head_origin[1] + 0.03, lm.head_origin[2] + head_rz]);
        let cran_h = (lm.vertex[1] - glabella[1]).max(0.04);
        let dy = if let Some(menton) = lm.pt("head.face.menton") {
            (0.458 * (glabella[1] - menton[1])).clamp(0.55 * cran_h, 0.74 * cran_h)
        } else {
            0.56 * cran_h
        };
        let trichion = [
            glabella[0] as f32,
            (glabella[1] + dy) as f32,
            (glabella[2] - 0.18 * head_rz) as f32,
        ];
        out.push(raw_derived("head.hair.trichion", &["head"], trichion, IDENTITY_FRAME, 0.0));
    }
    if !lm.points.contains_key("head.neck_base") {
        out.push(raw_derived(
            "head.neck_base",
            &["neck", "head"],
            [lm.neck_head[0] as f32, lm.neck_bottom_y as f32, lm.neck_head[2] as f32],
            IDENTITY_FRAME,
            lm.neck_mid_radius as f32,
        ));
    }
}

fn extract_node_overrides(ctx: &Ctx, n: &Node) -> BTreeMap<String, f32> {
    let mut map = BTreeMap::new();
    if let Some(Val::Obj(ov)) = n.get("overrides") {
        for (k, v) in &ov.fields {
            if let Ok(val) = ctx.val_num(v, &ov.at(k)) {
                if val.is_finite() {
                    map.insert(k.clone(), canon_f32(val as f32));
                }
            }
        }
    }
    map
}

fn collect_corpus_traits(body: &specula_corpus::Body) -> BTreeMap<String, f32> {
    let mut out = BTreeMap::new();
    for &(name, _) in specula_corpus::ansur::traits() {
        if let Some(v) = body.trait_value(name) {
            if v.is_finite() {
                out.insert(name.to_owned(), canon_f32(v as f32));
            }
        }
    }
    out
}

fn compute_bone_ratios(rig: &Rig, ref_len_m: f64) -> BTreeMap<String, f32> {
    let mut out = BTreeMap::new();
    if !ref_len_m.is_finite() || ref_len_m <= 1e-4 {
        return out;
    }
    for (i, b) in rig.bones.iter().enumerate() {
        if i == 0 {
            continue;
        }
        let len = f64::from(math3::length(math3::sub(b.tail, b.head)));
        if len.is_finite() && len > 1e-5 {
            out.insert(b.name.clone(), canon_f32((len / ref_len_m) as f32));
        }
    }
    out
}

fn human_anatomy_facts(
    kind: &str,
    body: &specula_corpus::Body,
    lm: &HeadLandmarks,
    rig: &Rig,
    (style_name, head_style): (&str, &StyleOverrides),
    stature_m: f64,
    overrides: BTreeMap<String, f32>,
) -> AnatomyFacts {
    let menton_y = lm.pt("head.face.menton").map_or(lm.head_origin[1] - 0.10, |p| p[1]);
    let head_h = (lm.vertex[1] - menton_y).max(0.10);
    let head_w = (2.0 * lm.head_half[0]).max(0.05);
    let default_iris = if style_name == "anime" { 0.50 } else { 0.41 };
    let iris = head_style.iris_ratio.unwrap_or(default_iris);
    let expected_w = specula_corpus::Body::with_build(body.sex(), body.stature(), 0.0)
        .map_or(body.weight(), |b| b.weight());
    let build_factor = (expected_w > 1e-4 && body.weight().is_finite())
        .then(|| canon_f32((body.weight() / expected_w) as f32));
    AnatomyFacts {
        kind: kind.to_owned(),
        sex: Some(body.sex().name().to_owned()),
        age_years: Some(canon_f32(body.age() as f32)),
        style_mode: Some(style_name.to_owned()),
        stature_m: Some(canon_f32(stature_m as f32)),
        build_factor,
        head_height_m: Some(canon_f32(head_h as f32)),
        heads_in_stature: Some(canon_f32((stature_m / head_h) as f32)),
        eye_radius_m: Some(canon_f32(lm.eye_radius as f32)),
        eye_opening_m: Some(canon_f32(lm.eye_opening as f32)),
        eye_height_m: Some(canon_f32(lm.eye_height as f32)),
        eye_to_head_ratio: Some(canon_f32((lm.eye_opening / head_w) as f32)),
        eye_height_ratio: Some(canon_f32((lm.eye_height / lm.eye_opening.max(1e-4)) as f32)),
        iris_ratio: Some(canon_f32(iris as f32)),
        traits: collect_corpus_traits(body),
        overrides,
        bone_ratios: compute_bone_ratios(rig, stature_m),
        dna_id: None,
    }
}

/// Emits landmarks and [`AnatomyFacts`] for a `"homo_head"` part.
pub(super) fn emit_homo_head(
    ctx: &Ctx,
    node: &Node,
    body: &specula_corpus::Body,
    lm: &HeadLandmarks,
    rig: &Rig,
    style_name: &str,
    head_style: &StyleOverrides,
) -> (Vec<RawLandmark>, AnatomyFacts) {
    let mut out = Vec::with_capacity(lm.points.len() + 2);
    push_head_landmarks(lm, &mut out);
    let facts = human_anatomy_facts(
        "homo_head",
        body,
        lm,
        rig,
        (style_name, head_style),
        body.stature(),
        extract_node_overrides(ctx, node),
    );
    (out, facts)
}

fn push_hand_landmarks(side: &str, h: &HandFrame, h_bone: &str, out: &mut Vec<RawLandmark>) {
    let palmar_f = h.palmar.map(|v| v as f32);
    let radial_f = h.radial.map(|v| v as f32);
    let distal_f = h.distal.map(|v| v as f32);
    let grip_r = (h.palm_half_width * 0.42).clamp(0.012, 0.025);
    let grip_p = [
        h.palm_center[0] + h.palmar[0] * grip_r,
        h.palm_center[1] + h.palmar[1] * grip_r,
        h.palm_center[2] + h.palmar[2] * grip_r,
    ];
    out.push(raw_derived(
        format!("hand.grip_{side}"),
        &[h_bone],
        grip_p.map(|v| v as f32),
        orthonormal_frame(palmar_f, Some(radial_f)),
        grip_r as f32,
    ));
    out.push(raw_derived(
        format!("hand.palm_{side}"),
        &[h_bone],
        h.palm_center.map(|v| v as f32),
        orthonormal_frame(palmar_f, Some(distal_f)),
        h.palm_half_width as f32,
    ));
    for (di, dname) in DIGIT_NAMES.iter().enumerate() {
        let d = &h.digits[di];
        let tip = d.joints[3];
        let prev = d.joints[2];
        let dir = [
            (tip[0] - prev[0]) as f32,
            (tip[1] - prev[1]) as f32,
            (tip[2] - prev[2]) as f32,
        ];
        let tip_bone = format!("{dname}_3_{side}");
        out.push(RawLandmark {
            name: format!("{dname}.tip_{side}"),
            bone_candidates: vec![tip_bone, h_bone.to_owned()],
            strict_bone: false,
            bone_path: None,
            pos: canon_v3(tip.map(|v| v as f32)),
            frame: orthonormal_frame(dir, Some(palmar_f)),
            radius_m: canon_f32(d.radius_m as f32),
            declared: false,
        });
    }
}

fn push_hand_envelope_landmarks(
    side: &str,
    env: &HandSurfaceEnvelope,
    h_bone: &str,
    out: &mut Vec<RawLandmark>,
) {
    for (di, dname) in DIGIT_NAMES.iter().enumerate() {
        let pad = &env.mcp_pads[di];
        let pad_pos = math3::add(pad.pos, math3::scale(pad.frame[2], pad.thickness_m));
        out.push(raw_derived(
            format!("hand_{side}.mcp_pad.{dname}"),
            &[h_bone],
            pad_pos,
            pad.frame,
            pad.thickness_m,
        ));
        for (j, ph) in env.phalanges[di].iter().enumerate() {
            let seg = j + 1;
            let seg_bone = format!("{dname}_{seg}_{side}");
            let bones = [seg_bone.as_str(), h_bone];
            let volar_pos = math3::add(ph.center, math3::scale(ph.frame[2], ph.r_volar));
            let dorsal_pos = math3::sub(ph.center, math3::scale(ph.frame[2], ph.r_dorsal));
            let dorsal_frame = [
                math3::scale(ph.frame[0], -1.0),
                ph.frame[1],
                math3::scale(ph.frame[2], -1.0),
            ];
            out.push(raw_derived(
                format!("hand_{side}.volar.{dname}_{seg}"),
                &bones,
                volar_pos,
                ph.frame,
                ph.r_volar,
            ));
            out.push(raw_derived(
                format!("hand_{side}.dorsal.{dname}_{seg}"),
                &bones,
                dorsal_pos,
                dorsal_frame,
                ph.r_dorsal,
            ));
            out.push(raw_derived(
                format!("hand_{side}.lateral.{dname}_{seg}"),
                &bones,
                ph.center,
                ph.frame,
                ph.r_lateral,
            ));
        }
    }
}

/// Emits landmarks and [`AnatomyFacts`] for a `"homo_body"` part.
pub(super) fn emit_homo_body(
    ctx: &Ctx,
    node: &Node,
    body: &specula_corpus::Body,
    style_name: &str,
    style: &BodyStyleOverrides,
    built: &BuiltBody,
) -> (Vec<RawLandmark>, AnatomyFacts) {
    let mut out = Vec::with_capacity(built.head_landmarks.points.len() + built.rig.bones.len() + 20);

    // 1. All 54 HeadLandmarks + head.eyes_mid + head.vertex.
    push_head_landmarks(&built.head_landmarks, &mut out);

    // 2. Body stations from every rig bone head (`bone.<name>`).
    for b in &built.rig.bones {
        let axis = math3::sub(b.tail, b.head);
        let frame = if math3::length(axis) > 1e-5 {
            frame_from_up(axis, [0.0, 0.0, 1.0])
        } else {
            IDENTITY_FRAME
        };
        out.push(raw_derived(format!("bone.{}", b.name), &[b.name.as_str()], b.head, frame, 0.0));
    }

    // 3. Hand grip, palm, digit tips, and rest-pose mesh surface envelope (`r_volar`, `r_dorsal`,
    //    `r_lateral`, and 5 palmar MCP pad stations) directly from `BuiltBody`.
    let hand_r = built.hand_l.mirrored();
    push_hand_landmarks("l", &built.hand_l, "hand_l", &mut out);
    push_hand_landmarks("r", &hand_r, "hand_r", &mut out);
    let env_l = HandSurfaceEnvelope::measure_left(built);
    let env_r = env_l.mirrored();
    push_hand_envelope_landmarks("l", &env_l, "hand_l", &mut out);
    push_hand_envelope_landmarks("r", &env_r, "hand_r", &mut out);

    // 4. Stature from built body bounds (reflects morphed leg/trunk/head scales).
    let (mut min_y, mut max_y) = (f64::INFINITY, f64::NEG_INFINITY);
    for p in &built.body.positions {
        let y = f64::from(p[1]);
        min_y = min_y.min(y);
        max_y = max_y.max(y);
    }
    let stature_m = if max_y > min_y && min_y.is_finite() && max_y.is_finite() {
        max_y - min_y
    } else {
        body.stature()
    };
    let s_h = (stature_m / 1.70).clamp(0.4, 2.5);

    // 5. Pelvis seat contact station (`pelvis.seat`).
    if let Some(hips) = built.rig.bones.iter().find(|b| b.name == "hips") {
        let thigh_y = built
            .rig
            .bones
            .iter()
            .find(|b| b.name == "thigh_l")
            .map_or(f64::from(hips.head[1]), |t| f64::from(t.head[1]));
        let seat_y = (thigh_y.min(f64::from(hips.head[1])) - 0.045 * s_h).max(0.0);
        let seat_z = f64::from(hips.head[2]) - 0.025 * s_h;
        out.push(raw_derived(
            "pelvis.seat",
            &["hips", "root"],
            [0.0, seat_y as f32, seat_z as f32],
            IDENTITY_FRAME,
            (0.08 * s_h) as f32,
        ));
    }

    // 6. Foot ball contact stations (`foot.ball_l`, `foot.ball_r`).
    let ground_y = if min_y.is_finite() { min_y.max(0.0) as f32 } else { 0.0 };
    for (side, fb_name) in [("l", "foot_l"), ("r", "foot_r")] {
        if let Some(fb) = built.rig.bones.iter().find(|b| b.name == fb_name) {
            let bx = fb.head[0] + 0.68 * (fb.tail[0] - fb.head[0]);
            let bz = fb.head[2] + 0.68 * (fb.tail[2] - fb.head[2]);
            out.push(raw_derived(
                format!("foot.ball_{side}"),
                &[fb_name],
                [bx, ground_y, bz],
                IDENTITY_FRAME,
                (0.045 * s_h) as f32,
            ));
        }
    }

    let facts = human_anatomy_facts(
        "homo_body",
        body,
        &built.head_landmarks,
        &built.rig,
        (style_name, &style.head_style),
        stature_m,
        extract_node_overrides(ctx, node),
    );
    (out, facts)
}

/// Emits landmarks and [`AnatomyFacts`] for a `"body_plan"` part via `plan_inspect_data`
/// on a zero-triangle lightweight view (avoiding ray-parity mesh walks while staying 100%
/// single-source with `plan_inspect_data`).
pub(super) fn emit_body_plan(data: &BodyPlanData, built: &mut BuiltPlanBody) -> (Vec<RawLandmark>, AnatomyFacts) {
    // Temporarily swap out `body` / `extras` (O(1), zero-alloc) so `plan_inspect_data` computes
    // all trunk/mouth/anchor/branch nodes identically while skipping O(bones * tris) ray parity.
    let saved_body = std::mem::take(&mut built.body);
    let saved_extras = std::mem::take(&mut built.extras);
    let inspect = plan_inspect_data(data, built, None);
    built.body = saved_body;
    built.extras = saved_extras;
    let mut out = Vec::with_capacity(inspect.nodes.len());
    for n in &inspect.nodes {
        // Keep bone heads (`bone.<name>`) and skip redundant `.tail` duplicates.
        let name = if let Some(rest) = n.name.strip_prefix("bone:") {
            if let Some(bname) = rest.strip_suffix(".head") {
                format!("bone.{bname}")
            } else {
                continue;
            }
        } else if let Some(rest) = n.name.strip_prefix("branch:") {
            format!("branch.{rest}")
        } else {
            n.name.clone()
        };
        let nrm = [n.normal[0] as f32, n.normal[1] as f32, n.normal[2] as f32];
        let frame = match n.kind.as_str() {
            "trunk" if name != "trunk.front_tip" => frame_from_up(nrm, [0.0, 0.0, 1.0]),
            "bone" => frame_from_up(nrm, [0.0, 0.0, 1.0]),
            "anchor" if name == "anchor.neck_crest" || name == "anchor.dorsal_ridge" => frame_from_up(nrm, [0.0, 0.0, 1.0]),
            _ => orthonormal_frame(nrm, None),
        };
        let bones: Vec<String> = n.bone.iter().cloned().collect();
        out.push(RawLandmark {
            name,
            bone_candidates: bones,
            strict_bone: false,
            bone_path: None,
            pos: canon_v3([n.pos[0] as f32, n.pos[1] as f32, n.pos[2] as f32]),
            frame,
            radius_m: 0.0,
            declared: false,
        });
    }

    let mut overrides = BTreeMap::new();
    for (k, &v) in &data.scales {
        if v.is_finite() {
            overrides.insert(k.clone(), canon_f32(v as f32));
        }
    }
    let ref_len = if inspect.calipers.trunk_length_m > 1e-4 {
        inspect.calipers.trunk_length_m
    } else {
        inspect.calipers.withers_height_m.max(1.0)
    };
    let stature_m = (inspect.calipers.withers_height_m > 1e-4).then(|| canon_f32(inspect.calipers.withers_height_m as f32));
    let facts = AnatomyFacts {
        kind: "body_plan".to_owned(),
        sex: None,
        age_years: None,
        style_mode: Some(data.name.clone()),
        stature_m,
        build_factor: None,
        head_height_m: None,
        heads_in_stature: None,
        eye_radius_m: None,
        eye_opening_m: None,
        eye_height_m: None,
        eye_to_head_ratio: None,
        eye_height_ratio: None,
        iris_ratio: None,
        traits: BTreeMap::new(),
        overrides,
        bone_ratios: compute_bone_ratios(&built.rig, ref_len),
        dna_id: None,
    };
    (out, facts)
}

// ---------------------------------------------------------------------------------------------
// Finalization, hashing, and post-part rig extension pass

/// Resolves all collected [`RawLandmark`]s against the final `rig`, deduplicates deterministically,
/// enforces [`MAX_MODEL_LANDMARKS`], and returns `(all_landmarks, declared_indices)` so `Model::hash`
/// can hash recipe-declared sockets without moving existing anatomy hashes.
pub(super) fn finalize_landmarks(
    raw: Vec<RawLandmark>,
    rig: Option<&Rig>,
) -> Result<(Vec<ModelLandmark>, Vec<usize>), RecipeError> {
    if raw.is_empty() {
        return Ok((Vec::new(), Vec::new()));
    }
    let mut seen_declared = BTreeSet::new();
    let mut by_name: BTreeMap<String, (ModelLandmark, bool)> = BTreeMap::new();
    for item in raw {
        if item.declared && !seen_declared.insert(item.name.clone()) {
            let path = item.bone_path.as_deref().unwrap_or("sockets");
            return Err(e(path, ErrorCode::Duplicate, format!("duplicate socket name '{}'", item.name)));
        }
        let bone_idx = if item.bone_candidates.is_empty() {
            None
        } else if let Some(r) = rig {
            let found = item.bone_candidates.iter().find_map(|bn| r.find(bn)).map(|i| i as u16);
            if found.is_none() && item.strict_bone {
                let known: Vec<&str> = r.bones.iter().map(|b| b.name.as_str()).collect();
                let at = item.bone_path.as_deref().unwrap_or("sockets");
                let want = &item.bone_candidates[0];
                return Err(e(
                    at,
                    ErrorCode::UnknownName,
                    format!("no bone '{want}' in the rig (bones: {})", known.join(", ")),
                ));
            }
            found
        } else {
            None
        };
        let lm = ModelLandmark {
            name: item.name.clone(),
            bone_idx,
            pos: canon_v3(item.pos),
            frame: [canon_v3(item.frame[0]), canon_v3(item.frame[1]), canon_v3(item.frame[2])],
            radius_m: canon_f32(item.radius_m.max(0.0)),
        };
        // Recipe-declared sockets override derived landmarks of the same name.
        if item.declared || !by_name.contains_key(&item.name) {
            by_name.insert(item.name, (lm, item.declared));
        }
    }

    // Keep all declared sockets first if total count exceeds MAX_MODEL_LANDMARKS.
    let mut out: Vec<ModelLandmark> = Vec::with_capacity(by_name.len().min(MAX_MODEL_LANDMARKS));
    let mut declared_idx: Vec<usize> = Vec::new();
    if by_name.len() <= MAX_MODEL_LANDMARKS {
        for (_, (lm, decl)) in by_name {
            if decl {
                declared_idx.push(out.len());
            }
            out.push(lm);
        }
    } else {
        let mut declared: Vec<ModelLandmark> = Vec::new();
        let mut derived: Vec<ModelLandmark> = Vec::new();
        for (_, (lm, decl)) in by_name {
            if decl { declared.push(lm); } else { derived.push(lm); }
        }
        let mut merged: Vec<(ModelLandmark, bool)> = declared.into_iter().take(MAX_MODEL_LANDMARKS).map(|l| (l, true)).collect();
        let room = MAX_MODEL_LANDMARKS.saturating_sub(merged.len());
        merged.extend(derived.into_iter().take(room).map(|l| (l, false)));
        merged.sort_by(|a, b| a.0.name.cmp(&b.0.name));
        for (lm, decl) in merged {
            if decl {
                declared_idx.push(out.len());
            }
            out.push(lm);
        }
    }
    Ok((out, declared_idx))
}

/// Deterministic post-part rig extension pass: appends `pilus` secondary `chain_bones`
/// (`<= MAX_MODEL_SECONDARY_BONES = 64` total, `<= MAX_BONES = 255` rig total) onto `rig` under
/// their verified `chain_host_parents`, disambiguating colliding bone names in lockstep with each
/// part's `AnalyticSkin::source_bones`.
pub(super) fn extend_rig_with_chains(
    rig: &mut Rig,
    parts: &mut [super::BuiltPart],
    pending: &[PilusChains],
) -> Result<Vec<SecondaryChainMeta>, RecipeError> {
    let mut metas: Vec<SecondaryChainMeta> = Vec::new();
    let mut total_secondary: usize = 0;

    for chains in pending {
        if chains.chain_bones.is_empty() {
            continue;
        }
        // Group `chain_bones` into individual chains delimited by `parent.is_none()`.
        let mut groups: Vec<(String, Vec<usize>)> = Vec::new();
        let mut host_cursor = 0usize;
        for (ci, cb) in chains.chain_bones.iter().enumerate() {
            if cb.parent.is_none() {
                let host_name = chains.chain_host_parents.get(host_cursor).cloned().unwrap_or_default();
                host_cursor += 1;
                groups.push((host_name, vec![ci]));
            } else if let Some(last) = groups.last_mut() {
                last.1.push(ci);
            }
        }

        let mut renamed: Vec<(String, String)> = Vec::new();
        let mut budget_full = false;
        for (host_name, idxs) in groups {
            if idxs.is_empty() {
                continue;
            }
            let fold_to_host = |renamed: &mut Vec<(String, String)>| {
                // Rewrite every skipped chain bone directly onto its own host bone (or a unique
                // sentinel falling back to its host via `source_parents`) so it can never silently
                // collide with an earlier `pilus` part's chain bone of the same name.
                let fallback = if rig.find(&host_name).is_some() {
                    host_name.clone()
                } else {
                    rig.bones.first().map_or_else(|| host_name.clone(), |b| b.name.clone())
                };
                for &ci in &idxs {
                    renamed.push((chains.chain_bones[ci].name.clone(), fallback.clone()));
                }
            };
            let Some(to_part) = chains.to_part else {
                fold_to_host(&mut renamed);
                continue;
            };
            let Some(host_idx) = rig.find(&host_name) else {
                fold_to_host(&mut renamed);
                continue;
            };
            if budget_full || total_secondary + idxs.len() > MAX_MODEL_SECONDARY_BONES || rig.bones.len() + idxs.len() > MAX_BONES {
                budget_full = true;
                fold_to_host(&mut renamed);
                continue;
            }
            let mut appended: Vec<u16> = Vec::with_capacity(idxs.len());
            let mut prev_rig_idx = host_idx;
            let mut chain_label = String::new();
            for (k, &ci) in idxs.iter().enumerate() {
                let cb = &chains.chain_bones[ci];
                let mut final_name = cb.name.clone();
                if rig.find(&final_name).is_some() {
                    final_name = format!("{}__{}", chains.part_name, cb.name);
                    let mut suffix = 2u32;
                    while rig.find(&final_name).is_some() {
                        final_name = format!("{}_{suffix}__{}", chains.part_name, cb.name);
                        suffix += 1;
                    }
                    renamed.push((cb.name.clone(), final_name.clone()));
                }
                if k == 0 {
                    chain_label = final_name.strip_suffix("_0").unwrap_or(&final_name).to_owned();
                }
                let head = canon_v3(if to_part == Affine::IDENTITY { cb.head } else { to_part.apply_point(cb.head) });
                let tail = canon_v3(if to_part == Affine::IDENTITY { cb.tail } else { to_part.apply_point(cb.tail) });
                let new_idx = rig.bones.len();
                rig.bones.push(Bone { name: final_name, parent: Some(prev_rig_idx), head, tail });
                appended.push(new_idx as u16);
                prev_rig_idx = new_idx;
            }
            total_secondary += appended.len();
            if let Some(fabric) = chains.fabric {
                metas.push(SecondaryChainMeta::from_garment(
                    chain_label,
                    chains.part_name.clone(),
                    appended,
                    host_idx as u16,
                    host_name,
                    fabric,
                ));
            } else {
                metas.push(SecondaryChainMeta::from_pilus(
                    chain_label,
                    chains.part_name.clone(),
                    appended,
                    host_idx as u16,
                    host_name,
                    chains.style.is_creature(),
                ));
            }
        }

        if !renamed.is_empty() {
            for &piece_idx in &chains.piece_indices {
                if let Some(skin) = parts.get_mut(piece_idx).and_then(|p| p.analytic_skin.as_mut()) {
                    let mut names = (*skin.source_bones).clone();
                    for (old, new) in &renamed {
                        if let Some(slot) = names.iter_mut().find(|n| *n == old) {
                            *slot = new.clone();
                        }
                    }
                    skin.source_bones = std::sync::Arc::new(names);
                }
            }
        }
    }

    if !metas.is_empty() {
        rig.validate().map_err(|er| e("rig", ErrorCode::InvalidRig, er.to_string()))?;
    }
    Ok(metas)
}

/// Hashes recipe-declared sockets (tag `4`) into `Model::hash`.
///
/// Derived anatomy landmarks and `AnatomyFacts` are deterministically computed from the already-hashed
/// geometry and rig, so excluding them keeps every existing recipe's `Model::hash` bit-identical while
/// recipe-declared prop `"sockets"` / `"landmarks"` participate in model identity.
pub(super) fn hash_declared_sockets(h: &mut StableHasher, landmarks: &[ModelLandmark], declared_indices: &[usize]) {
    if declared_indices.is_empty() {
        return;
    }
    h.write_u8(4);
    h.write_u64(declared_indices.len() as u64);
    for &idx in declared_indices {
        let lm = &landmarks[idx];
        h.write_str(&lm.name);
        match lm.bone_idx {
            Some(b) => {
                h.write_u8(1);
                h.write_u32(u32::from(b));
            }
            None => h.write_u8(0),
        }
        for v in lm.pos {
            h.write_u32(canon_f32(v).to_bits());
        }
        for axis in lm.frame {
            for v in axis {
                h.write_u32(canon_f32(v).to_bits());
            }
        }
        h.write_u32(canon_f32(lm.radius_m).to_bits());
    }
}

/// Hashes appended [`SecondaryChainMeta`] entries (tag `5`) into `Model::hash` when non-empty.
pub(super) fn hash_secondary_chains(h: &mut StableHasher, chains: &[SecondaryChainMeta]) {
    if chains.is_empty() {
        return;
    }
    h.write_u8(5);
    h.write_u64(chains.len() as u64);
    for c in chains {
        h.write_str(&c.name);
        h.write_str(&c.part_name);
        h.write_u32(u32::from(c.host_parent));
        h.write_str(&c.host_parent_name);
        h.write_u8(u8::from(c.is_creature_fur));
        h.write_u64(c.bones.len() as u64);
        for &b in &c.bones {
            h.write_u32(u32::from(b));
        }
        for v in [
            c.youngs_modulus_gpa,
            c.wetness,
            c.friction,
            c.stiffness,
            c.damping,
            c.drag,
            c.parent_inertia,
            c.max_bend_deg,
            c.margin_m,
        ] {
            h.write_u32(canon_f32(v).to_bits());
        }
        h.write_u8(c.iterations);
    }
}
