//! Complete watertight, skeleton-aligned parametric quad-cage human body (`forma`):
//! torso (with sex-appropriate chest/waist/hips/glutes), arms, hands with 5 distinct fingers
//! (from [`super::manus`]), legs, feet with 5 distinct toes (from [`super::pes`]), seamlessly
//! welded at the neck collar to [`super::caput`]'s bald head and paired with separate eyeballs.
//!
//! - **Pure-quad topology + deterministic Catmull-Clark subdivision** (`subdiv = 0` coarse LOD
//!   cage ~3.2k tris, `subdiv = 1` smooth base figure ~13.4k tris, built in milliseconds).
//! - **19-bone rig** (`figure::BONES` 18 bones + bone 18 `"jaw"`), with analytic smooth skin
//!   weights interpolated through subdivision and largest-remainder quantised to sum to 255.
//! - **Row 8 quantitative fidelity:** torso, limb and head sections match [`specula_corpus::Body`]
//!   girths and proportions with Catmull-Clark shrinkage compensation.
//! - **Row 18 styles as numbers:** [`BodyStyleOverrides::anime`] morphs head scale, eye size,
//!   trunk length, leg length, limb slenderness, and jaw/chin proportions on the exact same
//!   topology with zero code changes.

use std::collections::BTreeMap;
use std::fmt;

use specula_core::hash::StableHasher;
use specula_corpus::{Joint, Sex, Side};

use super::caput::{
    self, CaputError, HeadLandmarks, StyleOverrides, DEFAULT_SKIN_COLOR, HEAD_COLLAR_COLS,
};
use super::{manus, pes, Homo};
use crate::dmath;
use crate::figure;
use crate::math3::{self, V3};
use crate::mesh::{MeshData, Part};
use crate::rig::{Bone as RigBone, Rig};
use crate::shape::{canon, quantize, Rgba, Shape, TAG_FACE};

/// 19-bone rig indices (`figure::BONES` 0..18 + jaw 18).
pub const BONE_COUNT: usize = 19;
/// Total bones when optional facial expression bones (`expressions: true`) are enabled (19 + 10).
pub const EXPRESSION_BONE_COUNT: usize = 29;
pub const BONE_HIPS: u8 = 1;
pub const BONE_SPINE: u8 = 2;
pub const BONE_CHEST: u8 = 3;
pub const BONE_NECK: u8 = 4;
pub const BONE_HEAD: u8 = 5;
pub const BONE_UPPERARM_L: u8 = 6;
pub const BONE_UPPERARM_R: u8 = 7;
pub const BONE_FOREARM_L: u8 = 8;
pub const BONE_FOREARM_R: u8 = 9;
pub const BONE_HAND_L: u8 = 10;
pub const BONE_HAND_R: u8 = 11;
pub const BONE_THIGH_L: u8 = 12;
pub const BONE_THIGH_R: u8 = 13;
pub const BONE_SHIN_L: u8 = 14;
pub const BONE_SHIN_R: u8 = 15;
pub const BONE_FOOT_L: u8 = 16;
pub const BONE_FOOT_R: u8 = 17;
pub const BONE_JAW: u8 = 18;
/// Optional facial expression bones (all children of `head`, present when `expressions: true`).
pub const BONE_BROW_L: u8 = 19;
pub const BONE_BROW_R: u8 = 20;
pub const BONE_EYELID_L: u8 = 21;
pub const BONE_EYELID_R: u8 = 22;
pub const BONE_CHEEK_L: u8 = 23;
pub const BONE_CHEEK_R: u8 = 24;
pub const BONE_MOUTH_L: u8 = 25;
pub const BONE_MOUTH_R: u8 = 26;
pub const BONE_EYE_L: u8 = 27;
pub const BONE_EYE_R: u8 = 28;
/// Names of the 10 optional facial expression bones beneath `head`, in bone-index order (`19..29`).
pub const EXPRESSION_BONE_NAMES: [&str; 10] = [
    "brow_l", "brow_r", "eyelid_l", "eyelid_r", "cheek_l", "cheek_r", "mouth_l", "mouth_r", "eye_l", "eye_r",
];

const COLS: usize = HEAD_COLLAR_COLS; // 11 columns on +X half (0 = front, 10 = back)
const TORSO_ROWS: usize = 12; // 0..=11, row 12 welds 1-to-1 onto caput's collar[0..11]

/// Why a parametric full-body build was refused.
#[derive(Clone, Debug, PartialEq)]
pub enum FormaError {
    Caput(CaputError),
    Hand(manus::Refused),
    Foot(pes::Refused),
    Dimension { name: &'static str },
    InvalidScale { field: &'static str, value: f64 },
}

impl fmt::Display for FormaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FormaError::Caput(e) => write!(f, "forma head: {e}"),
            FormaError::Hand(e) => write!(f, "forma hand: {e}"),
            FormaError::Foot(e) => write!(f, "forma foot: {e}"),
            FormaError::Dimension { name } => write!(f, "forma: missing corpus dimension '{name}'"),
            FormaError::InvalidScale { field, value } => write!(f, "forma: '{field}' scale {value} is out of range (0.4..=2.0)"),
        }
    }
}

impl std::error::Error for FormaError {}

/// Full-body proportion and style overrides applied purely as numbers on the same topology
/// (PART4_EXIT Row 18).
#[derive(Clone, Debug, PartialEq)]
pub struct BodyStyleOverrides {
    /// Additional head & face scale multiplier about the head joint (default `1.0`).
    pub head_scale: f64,
    /// Trunk segment length multiplier (`pelvis -> head`, default `1.0`).
    pub trunk_scale: f64,
    /// Leg segment length multiplier (`ankle -> hip`, default `1.0`).
    pub leg_scale: f64,
    /// Arm segment length multiplier (`shoulder -> hand`, default `1.0`).
    pub arm_scale: f64,
    /// Limb radius slenderness multiplier (default `1.0`).
    pub limb_slender: f64,
    /// Torso breadth multipliers `[shoulders/chest, waist, hips]` (default `[1.0, 1.0, 1.0]`).
    pub torso_width: [f64; 3],
    /// Face landmark and colour overrides forwarded to [`super::caput`].
    pub head_style: StyleOverrides,
    /// When true, appends the 10 facial expression bones (`brow_l/r`, `eyelid_l/r`, `cheek_l/r`,
    /// `mouth_l/r`, `eye_l/r`) beneath `head` with smooth analytical falloff skin weights (29 bones
    /// total). Default `false` keeps the exact 19-bone rig and bit-identical skinning.
    pub expressions: bool,
}

impl Default for BodyStyleOverrides {
    fn default() -> Self {
        Self {
            head_scale: 1.0,
            trunk_scale: 1.0,
            leg_scale: 1.0,
            arm_scale: 1.0,
            limb_slender: 1.0,
            torso_width: [1.0, 1.0, 1.0],
            head_style: StyleOverrides::default(),
            expressions: false,
        }
    }
}

impl BodyStyleOverrides {
    /// Stylized anime proportions (larger head ~1.25× total, bigger eyes, shorter trunk 0.85×,
    /// longer legs 1.08×, slender limbs, narrower jaw/chin) applied purely as numbers.
    pub fn anime() -> Self {
        Self {
            head_scale: 1.18,
            trunk_scale: 0.85,
            leg_scale: 1.08,
            arm_scale: 0.96,
            limb_slender: 0.88,
            torso_width: [0.90, 0.86, 0.94],
            head_style: StyleOverrides::anime(),
            expressions: false,
        }
    }

    /// Enables or disables the 10-bone facial expression layer beneath `head`.
    pub fn with_expressions(mut self, enabled: bool) -> Self {
        self.expressions = enabled;
        self
    }

    fn check(&self) -> Result<(), FormaError> {
        for (field, value) in [
            ("head_scale", self.head_scale),
            ("trunk_scale", self.trunk_scale),
            ("leg_scale", self.leg_scale),
            ("arm_scale", self.arm_scale),
            ("limb_slender", self.limb_slender),
            ("torso_width[0]", self.torso_width[0]),
            ("torso_width[1]", self.torso_width[1]),
            ("torso_width[2]", self.torso_width[2]),
        ] {
            if !(value.is_finite() && (0.4..=2.0).contains(&value)) {
                return Err(FormaError::InvalidScale { field, value });
            }
        }
        Ok(())
    }
}

/// Complete built human figure: welded body+head shell, separate closed eyeballs, 19-bone rig,
/// per-vertex skin weights summing to 255, and morphed head landmarks.
#[derive(Clone, Debug)]
pub struct BuiltBody {
    pub body: Shape,
    pub eyes: Shape,
    pub rig: Rig,
    pub body_joints: Vec<[u8; 4]>,
    pub body_weights: Vec<[u8; 4]>,
    pub eye_joints: Vec<[u8; 4]>,
    pub eye_weights: Vec<[u8; 4]>,
    pub head_landmarks: HeadLandmarks,
}

impl BuiltBody {
    /// Finalizes `body` (`"skin"`) and `eyes` (`"eyes"`) into a single render-ready, skinned
    /// [`MeshData`].
    pub fn finalize(&self, smooth_angle_deg: f32) -> MeshData {
        let mut skin = finalize_skinned(&self.body, &self.body_joints, &self.body_weights, smooth_angle_deg, "skin");
        let eyes = finalize_skinned(&self.eyes, &self.eye_joints, &self.eye_weights, smooth_angle_deg, "eyes");
        let base_v = skin.positions.len() as u32;
        let first_i = skin.indices.len() as u32;
        skin.positions.extend_from_slice(&eyes.positions);
        skin.normals.extend_from_slice(&eyes.normals);
        skin.colors.extend_from_slice(&eyes.colors);
        skin.joints.extend_from_slice(&eyes.joints);
        skin.weights.extend_from_slice(&eyes.weights);
        skin.indices.extend(eyes.indices.iter().map(|&i| i + base_v));
        if !eyes.indices.is_empty() {
            skin.parts.push(Part { material: "eyes".into(), first_index: first_i, index_count: eyes.indices.len() as u32 });
        }
        skin
    }

    /// Finalizes ONLY the single watertight body+head shell (`"skin"`), ideal for `bend.rs`
    /// volume & self-intersection sweeps.
    pub fn finalize_body_only(&self, smooth_angle_deg: f32) -> MeshData {
        finalize_skinned(&self.body, &self.body_joints, &self.body_weights, smooth_angle_deg, "skin")
    }

    /// Applies hierarchical rigid-blended LBS skinning for a set of local bone Euler-XYZ rotations
    /// `rotations: &[(bone_index, [rx_deg, ry_deg, rz_deg])]` in rest/model space.
    pub fn pose(&self, rotations: &[(u8, [f64; 3])]) -> BuiltBody {
        let xforms: Vec<(u8, [f64; 3], [f64; 3])> = rotations.iter().map(|&(b, deg)| (b, [0.0; 3], deg)).collect();
        self.pose_local(&xforms)
    }

    /// Applies hierarchical rigid-blended LBS skinning for a set of local bone deltas
    /// `transforms: &[(bone_index, [tx, ty, tz]_m, [rx, ry, rz]_deg)]` in rest/model space
    /// (supports both skeletal rotations and facial bone mm-scale translations).
    pub fn pose_local(&self, transforms: &[(u8, [f64; 3], [f64; 3])]) -> BuiltBody {
        let n = self.rig.bones.len();
        let mut local_mov = vec![[0.0f32; 3]; n];
        let mut local_deg = vec![[0.0f64; 3]; n];
        for &(b, mov, deg) in transforms {
            if (b as usize) < n {
                local_mov[b as usize] = [mov[0] as f32, mov[1] as f32, mov[2] as f32];
                local_deg[b as usize] = deg;
            }
        }
        // Compute world affine matrices `M_b` (mapping rest-pose point -> posed point) parents-first.
        let mut world = vec![math3::Affine::IDENTITY; n];
        for i in 0..n {
            let head = self.rig.bones[i].head;
            let moved_head = [head[0] + local_mov[i][0], head[1] + local_mov[i][1], head[2] + local_mov[i][2]];
            let neg_head = [-head[0], -head[1], -head[2]];
            let local_xf = math3::Affine::translate(moved_head)
                .then_after(&math3::Affine::rotate_euler_deg(local_deg[i]))
                .then_after(&math3::Affine::translate(neg_head));
            world[i] = match self.rig.bones[i].parent {
                Some(p) => world[p].then_after(&local_xf),
                None => local_xf,
            };
        }
        let skin_pts = |src: &[V3], joints: &[[u8; 4]], weights: &[[u8; 4]]| -> Vec<V3> {
            src.iter()
                .enumerate()
                .map(|(i, &p)| {
                    let mut acc = [0.0f32; 3];
                    for (&b, &w) in joints[i].iter().zip(&weights[i]) {
                        if w == 0 {
                            continue;
                        }
                        let wf = f32::from(w) / 255.0;
                        let q = world[b as usize].apply_point(p);
                        acc[0] += q[0] * wf;
                        acc[1] += q[1] * wf;
                        acc[2] += q[2] * wf;
                    }
                    canon(acc)
                })
                .collect()
        };
        let mut out = self.clone();
        out.body.positions = skin_pts(&self.body.positions, &self.body_joints, &self.body_weights);
        out.eyes.positions = skin_pts(&self.eyes.positions, &self.eye_joints, &self.eye_weights);
        out
    }

    /// Deterministic hash over body, eyes, skinning and rig.
    pub fn content_hash(&self) -> u64 {
        let mut h = StableHasher::new();
        for s in [&self.body, &self.eyes] {
            h.write_u64(s.positions.len() as u64);
            for p in &s.positions {
                for v in p {
                    h.write_f32(*v + 0.0);
                }
            }
            for c in &s.colors {
                for v in c {
                    h.write_f32(*v + 0.0);
                }
            }
            h.write_u64(s.tris.len() as u64);
            for t in &s.tris {
                for &v in t {
                    h.write_u32(v);
                }
            }
        }
        for (j, w) in self.body_joints.iter().zip(&self.body_weights) {
            h.write_bytes(j);
            h.write_bytes(w);
        }
        self.rig.hash_into(&mut h);
        h.finish()
    }
}

/// Builds the complete watertight base-style human body for `man` at subdivision `subdiv`
/// (`0` = coarse LOD cage, `1` = smooth base body).
pub fn build(man: &Homo, subdiv: u32) -> Result<BuiltBody, FormaError> {
    build_styled(man, subdiv, &BodyStyleOverrides::default())
}

/// Builds only the skeleton for `man` under `style` (18 base bones, +`jaw` when `include_jaw` or
/// `style.expressions` is true, +10 facial expression bones when `style.expressions` is true),
/// doing zero mesh or subdivision work. Used by `"rig": {"homo": {...}}`.
pub fn rig_styled(man: &Homo, style: &BodyStyleOverrides, include_jaw: bool) -> Result<Rig, FormaError> {
    style.check()?;
    let raw_lm = HeadLandmarks::of_overrides(man, &style.head_style.face).map_err(FormaError::Caput)?;
    let sk = MorphedSkeleton::of(man, &raw_lm, style)?;
    let lm = transform_landmarks(&raw_lm, sk.head, style.head_scale);
    Ok(sk.build_rig_opts(&lm, include_jaw || style.expressions, style.expressions))
}

/// [`build`] with full-body proportion and style overrides (`style`).
pub fn build_styled(man: &Homo, subdiv: u32, style: &BodyStyleOverrides) -> Result<BuiltBody, FormaError> {
    style.check()?;
    let raw_lm = HeadLandmarks::of_overrides(man, &style.head_style.face).map_err(FormaError::Caput)?;
    build_with_landmarks(man, raw_lm, subdiv, style)
}

/// [`build_styled`] driven by pre-emitted [`HeadLandmarks`] (e.g. emitted from a JSON-loaded
/// `planum::Plan` for Row 12 plans-as-data parity).
pub fn build_with_landmarks(
    man: &Homo,
    raw_lm: HeadLandmarks,
    subdiv: u32,
    style: &BodyStyleOverrides,
) -> Result<BuiltBody, FormaError> {
    style.check()?;
    let hand = manus::Hand::of(man).map_err(FormaError::Hand)?;
    let foot = pes::Foot::of(man).map_err(FormaError::Foot)?;

    let sk = MorphedSkeleton::of(man, &raw_lm, style)?;
    let lm = transform_landmarks(&raw_lm, sk.head, style.head_scale);

    // 1. Build open-bottom +X half-head from caput, then build +X half-body welded 1-to-1 to collar.
    let open_head = caput::build_half_head_open(&lm, &style.head_style);
    let skin_c = style.head_style.skin_color.unwrap_or(DEFAULT_SKIN_COLOR);
    let (half_cage, half_pins) = build_half_body(man, &sk, &hand, &foot, &lm, &open_head, skin_c, subdiv, style)?;

    // 2. Mirror +X half-body across X = 0 (swapping left/right bone weights cleanly!).
    let (mut full_cage, mirror_of) = half_cage.mirror_x();
    let mut pins: Vec<(usize, D3)> = Vec::with_capacity(half_pins.len() * 2);
    for &(vid, target) in &half_pins {
        pins.push((vid, target));
        let mvid = mirror_of[vid];
        if mvid != vid {
            pins.push((mvid, [-target[0], target[1], target[2]]));
        }
    }

    // 3. Pre-compensate head landmark pins so all 54 face landmarks stay within <= 2 mm after subdiv.
    if subdiv > 0 {
        let orig_pos: Vec<D3> = full_cage.verts.iter().map(|v| v.pos).collect();
        let min_edge = full_cage.min_edge_lengths();
        for _ in 0..6 {
            let trial = full_cage.subdivide(subdiv);
            for &(vid, target) in &pins {
                let err = sub(target, trial.verts[vid].pos);
                let len = norm(err);
                if len > 5e-5 {
                    let next = add(full_cage.verts[vid].pos, scale(err, 0.78));
                    let disp = sub(next, orig_pos[vid]);
                    let dlen = norm(disp);
                    let max_disp = (0.78 * min_edge[vid]).min(0.0095);
                    let mut clamped = if dlen > max_disp && dlen > 1e-12 {
                        add(orig_pos[vid], scale(disp, max_disp / dlen))
                    } else {
                        next
                    };
                    if full_cage.verts[vid].on_midline {
                        clamped[0] = 0.0;
                    }
                    full_cage.verts[vid].pos = clamped;
                }
            }
        }
    }

    let mut final_mesh = full_cage.subdivide(subdiv);
    if subdiv > 0 {
        let max_pull = 0.0068 * lm.face_scale.max(1.0);
        for &(vid, target) in &pins {
            let err = sub(target, final_mesh.verts[vid].pos);
            let len = norm(err);
            if len > 0.0010 {
                let pull = (len - 0.0008).min(max_pull);
                let mut p = add(final_mesh.verts[vid].pos, scale(err, pull / len));
                if final_mesh.verts[vid].on_midline {
                    p[0] = 0.0;
                }
                final_mesh.verts[vid].pos = p;
            }
        }
    }
    // Keep foot sole vertices strictly >= 0.0 (no ground penetration under Catmull-Clark).
    for v in &mut final_mesh.verts {
        if v.pos[1] < 0.0 {
            v.pos[1] = 0.0;
        }
    }

    let (body, mut body_joints, mut body_weights) = final_mesh.to_shape_and_skin();
    let eyes = caput::build_eyeballs_styled(&lm, &style.head_style);
    let (eye_joints, eye_weights, rig) = if style.expressions {
        apply_expression_weights(&body.positions, &lm, &mut body_joints, &mut body_weights);
        let ej: Vec<[u8; 4]> = eyes
            .positions
            .iter()
            .map(|p| [if p[0] >= 0.0 { BONE_EYE_L } else { BONE_EYE_R }, 0, 0, 0])
            .collect();
        let ew = vec![[255, 0, 0, 0]; eyes.positions.len()];
        (ej, ew, sk.build_rig_opts(&lm, true, true))
    } else {
        (vec![[BONE_HEAD, 0, 0, 0]; eyes.positions.len()], vec![[255, 0, 0, 0]; eyes.positions.len()], sk.build_rig(&lm))
    };

    Ok(BuiltBody { body, eyes, rig, body_joints, body_weights, eye_joints, eye_weights, head_landmarks: lm })
}

// =================================================================================================
// Small f64 math & deterministic 19-bone QuadMesh

type D3 = [f64; 3];

#[inline]
fn add(a: D3, b: D3) -> D3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

#[inline]
fn sub(a: D3, b: D3) -> D3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
fn scale(a: D3, s: f64) -> D3 {
    [a[0] * s, a[1] * s, a[2] * s]
}

#[inline]
fn dot(a: D3, b: D3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
fn cross(a: D3, b: D3) -> D3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

#[inline]
fn norm(a: D3) -> f64 {
    dot(a, a).sqrt()
}

#[inline]
fn unit(a: D3) -> D3 {
    let l = norm(a);
    if l > 1e-12 { scale(a, 1.0 / l) } else { [0.0, 1.0, 0.0] }
}

#[inline]
fn lerp3(a: D3, b: D3, t: f64) -> D3 {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

#[inline]
fn superellipse_pt(rx: f64, rz: f64, p: f64, az_deg: f64) -> (f64, f64) {
    let (s, c) = dmath::sin_cos_deg(az_deg);
    let pow = |v: f64| {
        let a = v.abs();
        if a <= 1e-12 { 0.0 } else { v.signum() * dmath::exp_f64(dmath::ln_f64(a) * 2.0 / p) }
    };
    (rx * pow(s), rz * pow(c))
}

fn mirror_bone(b: usize) -> usize {
    match b {
        6 => 7,
        7 => 6,
        8 => 9,
        9 => 8,
        10 => 11,
        11 => 10,
        12 => 13,
        13 => 12,
        14 => 15,
        15 => 14,
        16 => 17,
        17 => 16,
        _ => b,
    }
}

#[derive(Clone, Debug)]
struct BVert {
    pos: D3,
    color: Rgba,
    weights: [f64; BONE_COUNT],
    on_midline: bool,
}

impl BVert {
    fn new(pos: D3, color: Rgba, pairs: &[(u8, f64)]) -> Self {
        let on_midline = pos[0].abs() < 1e-9;
        let mut p = pos;
        if on_midline {
            p[0] = 0.0;
        }
        let mut w = [0.0f64; BONE_COUNT];
        let mut s = 0.0;
        for &(b, val) in pairs {
            if (b as usize) < BONE_COUNT && val > 0.0 {
                w[b as usize] += val;
                s += val;
            }
        }
        if s > 1e-12 {
            for x in &mut w {
                *x /= s;
            }
        } else {
            w[BONE_HIPS as usize] = 1.0;
        }
        BVert { pos: p, color, weights: w, on_midline }
    }

    fn avg(list: &[&BVert]) -> BVert {
        let inv = 1.0 / list.len() as f64;
        let inv_f = inv as f32;
        let mut pos = [0.0; 3];
        let mut color = [0.0f32; 4];
        let mut weights = [0.0; BONE_COUNT];
        let mut all_mid = true;
        for v in list {
            all_mid &= v.on_midline;
            for (dst, &src) in pos.iter_mut().zip(&v.pos) {
                *dst += src * inv;
            }
            for (dst, &src) in color.iter_mut().zip(&v.color) {
                *dst += src * inv_f;
            }
            for (dst, &src) in weights.iter_mut().zip(&v.weights) {
                *dst += src * inv;
            }
        }
        if all_mid {
            pos[0] = 0.0;
        }
        BVert { pos, color, weights, on_midline: all_mid }
    }
}

#[derive(Clone, Debug, Default)]
struct BodyQuadMesh {
    verts: Vec<BVert>,
    quads: Vec<[usize; 4]>,
}

impl BodyQuadMesh {
    fn push_vert(&mut self, v: BVert) -> usize {
        let id = self.verts.len();
        self.verts.push(v);
        id
    }

    fn push_quad(&mut self, q: [usize; 4]) {
        self.quads.push(q);
    }

    /// Mirrors the `+X` half-body across `X = 0`, sharing midline vertices, reversing `-X` quad
    /// winding, and swapping left/right bone weights.
    fn mirror_x(&self) -> (BodyQuadMesh, Vec<usize>) {
        let mut out = self.clone();
        let mut mirror_of = vec![0usize; self.verts.len()];
        for (i, v) in self.verts.iter().enumerate() {
            if v.on_midline {
                // Symmetrize any left-bone weight on a midline vertex across left/right twins.
                let mut sym = [0.0f64; BONE_COUNT];
                for b in 0..BONE_COUNT {
                    let mb = mirror_bone(b);
                    if mb == b {
                        sym[b] = v.weights[b];
                    } else {
                        let half = 0.5 * (v.weights[b] + v.weights[mb]);
                        sym[b] = half;
                        sym[mb] = half;
                    }
                }
                out.verts[i].weights = sym;
                mirror_of[i] = i;
            } else {
                let mut mw = [0.0f64; BONE_COUNT];
                for (b, &val) in v.weights.iter().enumerate() {
                    mw[mirror_bone(b)] = val;
                }
                let mv = BVert { pos: [-v.pos[0], v.pos[1], v.pos[2]], color: v.color, weights: mw, on_midline: false };
                mirror_of[i] = out.push_vert(mv);
            }
        }
        for &[a, b, c, d] in &self.quads {
            out.push_quad([mirror_of[a], mirror_of[d], mirror_of[c], mirror_of[b]]);
        }
        (out, mirror_of)
    }

    fn subdivide_once(&self) -> BodyQuadMesh {
        let nv = self.verts.len();
        let nf = self.quads.len();
        let face_pts: Vec<BVert> = self
            .quads
            .iter()
            .map(|&[a, b, c, d]| BVert::avg(&[&self.verts[a], &self.verts[b], &self.verts[c], &self.verts[d]]))
            .collect();
        let mut edge_faces: BTreeMap<(usize, usize), Vec<usize>> = BTreeMap::new();
        for (fi, &q) in self.quads.iter().enumerate() {
            for k in 0..4 {
                let (a, b) = (q[k], q[(k + 1) % 4]);
                edge_faces.entry((a.min(b), a.max(b))).or_default().push(fi);
            }
        }
        let mut edge_idx: BTreeMap<(usize, usize), usize> = BTreeMap::new();
        let mut edge_pts: Vec<BVert> = Vec::with_capacity(edge_faces.len());
        let mut r_pos = vec![[0.0; 3]; nv];
        let mut r_col = vec![[0.0f32; 4]; nv];
        let mut r_w = vec![[0.0; BONE_COUNT]; nv];
        let mut valence = vec![0usize; nv];
        for (&(a, b), fs) in &edge_faces {
            let va = &self.verts[a];
            let vb = &self.verts[b];
            let mid = BVert::avg(&[va, vb]);
            for u in [a, b] {
                valence[u] += 1;
                for (dst, &src) in r_pos[u].iter_mut().zip(&mid.pos) {
                    *dst += src;
                }
                for (dst, &src) in r_col[u].iter_mut().zip(&mid.color) {
                    *dst += src;
                }
                for (dst, &src) in r_w[u].iter_mut().zip(&mid.weights) {
                    *dst += src;
                }
            }
            let mut ep = if fs.len() == 2 {
                BVert::avg(&[va, vb, &face_pts[fs[0]], &face_pts[fs[1]]])
            } else {
                mid
            };
            if va.on_midline && vb.on_midline {
                ep.pos[0] = 0.0;
                ep.on_midline = true;
            }
            edge_idx.insert((a, b), nv + nf + edge_pts.len());
            edge_pts.push(ep);
        }
        let mut q_pos = vec![[0.0; 3]; nv];
        let mut q_col = vec![[0.0f32; 4]; nv];
        let mut q_w = vec![[0.0; BONE_COUNT]; nv];
        let mut f_count = vec![0usize; nv];
        for (fi, &q) in self.quads.iter().enumerate() {
            let fp = &face_pts[fi];
            for v in q {
                f_count[v] += 1;
                for (dst, &src) in q_pos[v].iter_mut().zip(&fp.pos) {
                    *dst += src;
                }
                for (dst, &src) in q_col[v].iter_mut().zip(&fp.color) {
                    *dst += src;
                }
                for (dst, &src) in q_w[v].iter_mut().zip(&fp.weights) {
                    *dst += src;
                }
            }
        }
        let mut verts = Vec::with_capacity(nv + nf + edge_pts.len());
        for (i, v) in self.verts.iter().enumerate() {
            let n = valence[i];
            if n == 0 || f_count[i] == 0 {
                verts.push(v.clone());
                continue;
            }
            let nf_f = f_count[i] as f64;
            let n_f = n as f64;
            let mut pos = [0.0; 3];
            let mut col = [0.0f32; 4];
            let mut w = [0.0; BONE_COUNT];
            for ((dst, (&qp, &rp)), &vp) in pos.iter_mut().zip(q_pos[i].iter().zip(&r_pos[i])).zip(&v.pos) {
                *dst = (qp / nf_f + 2.0 * (rp / n_f) + (n_f - 3.0) * vp) / n_f;
            }
            for ((dst, (&qc, &rc)), &vc) in col.iter_mut().zip(q_col[i].iter().zip(&r_col[i])).zip(&v.color) {
                *dst = ((qc / f_count[i] as f32 + 2.0 * (rc / n as f32) + (n as f32 - 3.0) * vc) / n as f32).clamp(0.0, 1.0);
            }
            let mut ws = 0.0;
            for ((dst, (&qw, &rw)), &vw) in w.iter_mut().zip(q_w[i].iter().zip(&r_w[i])).zip(&v.weights) {
                let val = ((qw / nf_f + 2.0 * (rw / n_f) + (n_f - 3.0) * vw) / n_f).max(0.0);
                *dst = val;
                ws += val;
            }
            if ws > 1e-12 {
                for x in &mut w {
                    *x /= ws;
                }
            } else {
                w[BONE_HIPS as usize] = 1.0;
            }
            if v.on_midline {
                pos[0] = 0.0;
            }
            verts.push(BVert { pos, color: col, weights: w, on_midline: v.on_midline });
        }
        verts.extend(face_pts);
        verts.extend(edge_pts);
        let mut quads = Vec::with_capacity(nf * 4);
        for (fi, &[a, b, c, d]) in self.quads.iter().enumerate() {
            let f = nv + fi;
            let eab = edge_idx[&(a.min(b), a.max(b))];
            let ebc = edge_idx[&(b.min(c), b.max(c))];
            let ecd = edge_idx[&(c.min(d), c.max(d))];
            let eda = edge_idx[&(d.min(a), d.max(a))];
            quads.push([a, eab, f, eda]);
            quads.push([eab, b, ebc, f]);
            quads.push([f, ebc, c, ecd]);
            quads.push([eda, f, ecd, d]);
        }
        BodyQuadMesh { verts, quads }
    }

    fn subdivide(&self, levels: u32) -> BodyQuadMesh {
        let mut cur = self.clone();
        for _ in 0..levels.min(2) {
            cur = cur.subdivide_once();
        }
        cur
    }

    fn min_edge_lengths(&self) -> Vec<f64> {
        let mut min_len = vec![f64::INFINITY; self.verts.len()];
        for &q in &self.quads {
            for k in 0..4 {
                let (a, b) = (q[k], q[(k + 1) % 4]);
                let d = norm(sub(self.verts[a].pos, self.verts[b].pos));
                min_len[a] = min_len[a].min(d);
                min_len[b] = min_len[b].min(d);
            }
        }
        min_len
    }

    fn to_shape_and_skin(&self) -> (Shape, Vec<[u8; 4]>, Vec<[u8; 4]>) {
        let positions: Vec<V3> = self.verts.iter().map(|v| canon([v.pos[0] as f32, v.pos[1] as f32, v.pos[2] as f32])).collect();
        let colors: Vec<Rgba> = self.verts.iter().map(|v| v.color).collect();
        let mut tris = Vec::with_capacity(self.quads.len() * 2);
        for &[a, b, c, d] in &self.quads {
            let (pa, pb, pc, pd) = (self.verts[a].pos, self.verts[b].pos, self.verts[c].pos, self.verts[d].pos);
            let dac = dot(sub(pa, pc), sub(pa, pc));
            let dbd = dot(sub(pb, pd), sub(pb, pd));
            let split_ac = if (dac - dbd).abs() > 1e-14 {
                dac < dbd
            } else {
                let ka = (pa[0].abs() + pc[0].abs(), pa[1] + pc[1], pa[2] + pc[2]);
                let kb = (pb[0].abs() + pd[0].abs(), pb[1] + pd[1], pb[2] + pd[2]);
                ka.0.total_cmp(&kb.0).then(ka.1.total_cmp(&kb.1)).then(ka.2.total_cmp(&kb.2)).is_le()
            };
            if split_ac {
                tris.push([a as u32, b as u32, c as u32]);
                tris.push([a as u32, c as u32, d as u32]);
            } else {
                tris.push([a as u32, b as u32, d as u32]);
                tris.push([b as u32, c as u32, d as u32]);
            }
        }
        let tags = vec![TAG_FACE; tris.len()];
        let mut joints = Vec::with_capacity(self.verts.len());
        let mut weights = Vec::with_capacity(self.verts.len());
        for v in &self.verts {
            let (j, w) = quantize_weights_n(&v.weights);
            joints.push(j);
            weights.push(w);
        }
        (Shape { positions, colors, tris, tags, bevel_tint: None, owners: Vec::new() }, joints, weights)
    }
}

/// Reduces up to `BONE_COUNT` weights to top 4 influences (root bone 0 always 0) and quantises by
/// largest remainder so the 4 `unorm8` units sum to exactly 255.
fn quantize_weights_n(raw: &[f64; BONE_COUNT]) -> ([u8; 4], [u8; 4]) {
    quantize_weights_slice(raw)
}

/// Reduces arbitrary bone weights (index 0 root ignored) to top 4 influences summing to 255.
fn quantize_weights_slice(raw: &[f64]) -> ([u8; 4], [u8; 4]) {
    let mut active: Vec<(u8, f64)> = raw
        .iter()
        .enumerate()
        .skip(1) // root bone 0 gets zero weight
        .filter(|&(_, &w)| w > 1e-12)
        .map(|(b, &w)| (b as u8, w))
        .collect();
    if active.is_empty() {
        return ([BONE_HIPS, 0, 0, 0], [255, 0, 0, 0]);
    }
    active.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    active.truncate(4);
    let sum: f64 = active.iter().map(|x| x.1).sum();
    let mut slots: Vec<(u8, u32, f64)> = active
        .into_iter()
        .map(|(b, w)| {
            let x = 255.0 * (w / sum);
            let fl = dmath::floor_f64(x);
            (b, fl as u32, x - fl)
        })
        .collect();
    let given: u32 = slots.iter().map(|s| s.1).sum();
    let mut left = 255u32.saturating_sub(given);
    let mut by_rem: Vec<usize> = (0..slots.len()).collect();
    by_rem.sort_by(|&a, &b| slots[b].2.total_cmp(&slots[a].2).then(slots[a].0.cmp(&slots[b].0)));
    let mut at = 0;
    while left > 0 {
        slots[by_rem[at % by_rem.len()]].1 += 1;
        left -= 1;
        at += 1;
    }
    slots.retain(|s| s.1 > 0);
    slots.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let mut j = [0u8; 4];
    let mut u = [0u8; 4];
    for (i, (b, units, _)) in slots.into_iter().take(4).enumerate() {
        j[i] = b;
        u[i] = units.min(255) as u8;
    }
    (j, u)
}

#[inline]
fn smoothstep_f64(edge0: f64, edge1: f64, x: f64) -> f64 {
    let span = edge1 - edge0;
    if span.abs() < 1e-12 {
        return if x >= edge1 { 1.0 } else { 0.0 };
    }
    let t = ((x - edge0) / span).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn quartic_falloff(d_norm: f64) -> f64 {
    if d_norm >= 1.0 {
        0.0
    } else {
        let t = 1.0 - d_norm * d_norm;
        t * t
    }
}

/// Closest point on segment `a -> b` to point `p`.
#[inline]
fn closest_on_seg(p: D3, a: D3, b: D3) -> D3 {
    let ab = sub(b, a);
    let l2 = dot(ab, ab);
    if l2 <= 1e-12 {
        return a;
    }
    let t = (dot(sub(p, a), ab) / l2).clamp(0.0, 1.0);
    add(a, scale(ab, t))
}

#[inline]
fn ellip_dist(p: D3, c: D3, rx: f64, ry: f64, rz: f64) -> f64 {
    let dx = (p[0] - c[0]) / rx;
    let dy = (p[1] - c[1]) / ry;
    let dz = (p[2] - c[2]) / rz;
    (dx * dx + dy * dy + dz * dz).sqrt()
}

/// Refines head-region skinning weights with smooth C2 analytical falloffs over the 8 facial skin
/// expression bones (`brow_l/r`, `eyelid_l/r`, `cheek_l/r`, `mouth_l/r`), keeping every vertex's
/// top-4 weights strictly summing to 255 and zero morph targets required.
fn apply_expression_weights(positions: &[V3], lm: &HeadLandmarks, joints: &mut [[u8; 4]], weights: &mut [[u8; 4]]) {
    let s = lm.face_scale.max(0.25);
    let mir = |p: D3| [-p[0], p[1], p[2]];
    let tragion = lm.pt("head.face.tragion_l");
    let menton = lm.pt("head.face.menton");
    let pupil_l = lm.pt("head.eye_l.pupil");
    let eye_in_l = lm.pt("head.eye_l.inner");
    let eye_out_l = lm.pt("head.eye_l.outer");
    let eye_up_l = lm.pt("head.eye_l.upper");
    let eye_lo_l = lm.pt("head.eye_l.lower");
    let brow_in_l = lm.pt("head.brow_l.inner");
    let brow_pk_l = lm.pt("head.brow_l.peak");
    let brow_out_l = lm.pt("head.brow_l.outer");
    let brow_orb_l = lm.pt("head.brow_l.orbit");
    let cheek_l = lm.pt("head.cheek_l.apex");
    let m_corner_l = lm.pt("head.mouth.corner_l");
    let seat_back = (0.0016 * s).min(0.0018);
    let eyec_l = [pupil_l[0], pupil_l[1], pupil_l[2] - lm.eye_radius - seat_back];

    let face_z_min = tragion[2] + 0.004 * s;
    let face_y_min = menton[1] - 0.015 * s;
    let eye_half_open = (0.52 * lm.eye_opening).max(0.008 * s);
    let m_corner_x = m_corner_l[0].abs().max(0.015 * s);

    for (vi, &pos) in positions.iter().enumerate() {
        let p = [f64::from(pos[0]), f64::from(pos[1]), f64::from(pos[2])];
        if p[2] <= face_z_min || p[1] <= face_y_min {
            continue;
        }
        let mut raw = [0.0f64; EXPRESSION_BONE_COUNT];
        for (&b, &w) in joints[vi].iter().zip(&weights[vi]) {
            if w > 0 && (b as usize) < EXPRESSION_BONE_COUNT {
                raw[b as usize] += f64::from(w) / 255.0;
            }
        }
        let w_head = raw[BONE_HEAD as usize];
        let w_jaw = raw[BONE_JAW as usize];
        if w_head + w_jaw < 0.05 {
            continue;
        }

        let mut head_taken = 0.0f64;
        let mut mouth_l_share = 0.0f64;
        let mut mouth_r_share = 0.0f64;

        for (is_left, sign) in [(true, 1.0f64), (false, -1.0f64)] {
            let x_s = p[0] * sign;
            let side_p = |q: D3| if is_left { q } else { mir(q) };
            let (b_brow, b_lid, b_cheek) = if is_left {
                (BONE_BROW_L as usize, BONE_EYELID_L as usize, BONE_CHEEK_L as usize)
            } else {
                (BONE_BROW_R as usize, BONE_EYELID_R as usize, BONE_CHEEK_R as usize)
            };

            // 1. Eyebrow arch (brow_in -> brow_pk -> brow_out), stopping cleanly above the upper lid.
            let bi = side_p(brow_in_l);
            let bp = side_p(brow_pk_l);
            let bo = side_p(brow_out_l);
            let c1 = closest_on_seg(p, bi, bp);
            let c2 = closest_on_seg(p, bp, bo);
            let d_brow = ellip_dist(p, c1, 0.017 * s, 0.016 * s, 0.024 * s)
                .min(ellip_dist(p, c2, 0.017 * s, 0.016 * s, 0.024 * s));
            // Allow symmetric 50/50 split on midline glabella for AU4 furrowing.
            let brow_side = smoothstep_f64(-0.008 * s, 0.008 * s, x_s);
            let brow_y_guard = smoothstep_f64(eye_up_l[1] + 0.0025 * s, brow_orb_l[1] + 0.001 * s, p[1]);
            let f_brow = 0.85 * quartic_falloff(d_brow) * brow_side * brow_y_guard;

            // 2. Upper eyelid ONLY (rotates cleanly around eyeball centre on blink / wide-eye).
            let ein = side_p(eye_in_l);
            let eup = side_p(eye_up_l);
            let eout = side_p(eye_out_l);
            let ec = side_p(eyec_l);
            let el1 = closest_on_seg(p, ein, eup);
            let el2 = closest_on_seg(p, eup, eout);
            let d_lid = ellip_dist(p, el1, 0.013 * s, 0.011 * s, 0.016 * s)
                .min(ellip_dist(p, el2, 0.013 * s, 0.011 * s, 0.016 * s));
            let lid_y_mask = smoothstep_f64(ec[1] + 0.0005 * s, eup[1] - 0.0015 * s, p[1])
                * (1.0 - smoothstep_f64(brow_orb_l[1] - 0.001 * s, brow_pk_l[1], p[1]));
            let dx_eye = ((p[0] - ec[0]) / eye_half_open).abs();
            let lid_canthus = quartic_falloff(dx_eye * 0.88);
            let lid_z_mask = smoothstep_f64(ec[2] - 0.002 * s, ec[2] + 0.004 * s, p[2]);
            let f_lid = 0.90 * quartic_falloff(d_lid) * lid_y_mask * lid_canthus * lid_z_mask;

            // 3. Infraorbital / zygomatic cheek pad (AU6 Duchenne smile).
            let ch = side_p(cheek_l);
            let d_cheek = ellip_dist(p, ch, 0.028 * s, 0.024 * s, 0.028 * s);
            let cheek_side = smoothstep_f64(0.005 * s, 0.018 * s, x_s);
            let cheek_y_guard = 1.0 - smoothstep_f64(eye_lo_l[1] - 0.002 * s, ec[1], p[1]);
            let f_cheek = 0.68 * quartic_falloff(d_cheek) * cheek_side * cheek_y_guard;

            if w_head > 1e-6 {
                let sum_h = f_brow + f_lid + f_cheek;
                if sum_h > 1e-6 {
                    let cap = sum_h.min(0.92);
                    let k = cap / sum_h;
                    raw[b_brow] += w_head * f_brow * k;
                    raw[b_lid] += w_head * f_lid * k;
                    raw[b_cheek] += w_head * f_cheek * k;
                    head_taken += cap;
                }
            }

            // 4. Oral commissure / lateral lips (AU12 smile, AU15 frown, AU18/22 pucker/speech).
            let mc = side_p(m_corner_l);
            let d_mouth = ellip_dist(p, mc, 0.021 * s, 0.018 * s, 0.024 * s);
            let mouth_side = smoothstep_f64(0.24 * m_corner_x, 0.62 * m_corner_x, x_s);
            let f_mouth = 0.78 * quartic_falloff(d_mouth) * mouth_side;
            if is_left {
                mouth_l_share = f_mouth;
            } else {
                mouth_r_share = f_mouth;
            }
        }

        // Deduct brow/lid/cheek shares from `head` first (keeping total unchanged).
        let head_scale = (1.0 - head_taken.min(0.92)).max(0.0);
        if head_taken > 1e-6 {
            let total_added = raw[BONE_BROW_L as usize]
                + raw[BONE_BROW_R as usize]
                + raw[BONE_EYELID_L as usize]
                + raw[BONE_EYELID_R as usize]
                + raw[BONE_CHEEK_L as usize]
                + raw[BONE_CHEEK_R as usize];
            if total_added > w_head * 0.92 {
                let shrink = (w_head * 0.92) / total_added;
                for b in [BONE_BROW_L, BONE_BROW_R, BONE_EYELID_L, BONE_EYELID_R, BONE_CHEEK_L, BONE_CHEEK_R] {
                    raw[b as usize] *= shrink;
                }
            }
            raw[BONE_HEAD as usize] = w_head * head_scale;
        }

        // Apply mouth corner weight proportionally across `head` and `jaw` so upper & lower lips
        // stay welded at the oral commissure without tearing during smiles or speech.
        let m_tot = (mouth_l_share + mouth_r_share).min(0.85);
        if m_tot > 1e-6 {
            let pool = raw[BONE_HEAD as usize] + raw[BONE_JAW as usize];
            if pool > 1e-6 {
                let take = pool * m_tot;
                let k_norm = m_tot / (mouth_l_share + mouth_r_share);
                raw[BONE_MOUTH_L as usize] += pool * mouth_l_share * k_norm;
                raw[BONE_MOUTH_R as usize] += pool * mouth_r_share * k_norm;
                let keep = (pool - take) / pool;
                raw[BONE_HEAD as usize] *= keep;
                raw[BONE_JAW as usize] *= keep;
            }
        }

        let (j, u) = quantize_weights_slice(&raw);
        joints[vi] = j;
        weights[vi] = u;
    }
}

// =================================================================================================
// Morphed skeleton & landmark transfer

struct MorphedSkeleton {
    pelvis: D3,
    waist: D3,
    chest: D3,
    neck: D3,
    head: D3,
    vertex: D3,
    shoulder: D3,
    elbow: D3,
    wrist: D3,
    knuckle: D3,
    hip: D3,
    knee: D3,
    ankle: D3,
    heel: D3,
    ball: D3,
    pelvis0_y: f64,
    neck0_y: f64,
}

impl MorphedSkeleton {
    fn of(man: &Homo, lm: &HeadLandmarks, style: &BodyStyleOverrides) -> Result<Self, FormaError> {
        let f = &man.frame;
        let l = Side::Left;
        let (ankle0, knee0, hip0) = (f.at(Joint::Ankle(l)), f.at(Joint::Knee(l)), f.at(Joint::Hip(l)));
        let (pelvis0, waist0, chest0, neck0) = (f.at(Joint::Pelvis), f.at(Joint::Waist), f.at(Joint::Chest), f.at(Joint::Neck));
        let (head0, vertex0) = (f.at(Joint::Head), f.at(Joint::Vertex));
        let (sh0, el0, wr0, kn0) = (f.at(Joint::Shoulder(l)), f.at(Joint::Elbow(l)), f.at(Joint::Wrist(l)), f.at(Joint::Knuckle(l)));
        let (heel, ball) = (f.at(Joint::Heel(l)), f.at(Joint::Ball(l)));

        let ankle = ankle0;
        let knee = add(ankle, scale(sub(knee0, ankle0), style.leg_scale));
        let hip = add(knee, scale(sub(hip0, knee0), style.leg_scale));
        let pelvis_dy = hip[1] - hip0[1];
        let pelvis = [0.0, pelvis0[1] + pelvis_dy, pelvis0[2]];
        let waist = add(pelvis, scale(sub(waist0, pelvis0), style.trunk_scale));
        let chest = add(waist, scale(sub(chest0, waist0), style.trunk_scale));
        let neck = add(chest, scale(sub(neck0, chest0), style.trunk_scale));
        let head = add(neck, scale(sub(head0, neck0), style.trunk_scale));
        let vertex = add(head, scale(sub(vertex0, head0), style.head_scale * lm.face_scale));

        let shoulder = [
            sh0[0] * style.torso_width[0],
            chest[1] + (sh0[1] - chest0[1]) * style.trunk_scale,
            sh0[2],
        ];
        let elbow = add(shoulder, scale(sub(el0, sh0), style.arm_scale));
        let wrist = add(elbow, scale(sub(wr0, el0), style.arm_scale));
        let knuckle = add(wrist, scale(sub(kn0, wr0), style.arm_scale));

        Ok(MorphedSkeleton {
            pelvis,
            waist,
            chest,
            neck,
            head,
            vertex,
            shoulder,
            elbow,
            wrist,
            knuckle,
            hip,
            knee,
            ankle,
            heel,
            ball,
            pelvis0_y: pelvis0[1],
            neck0_y: neck0[1],
        })
    }

    /// Maps an original posed trunk height onto the morphed trunk height.
    fn trunk_y(&self, orig_y: f64) -> f64 {
        let span = (self.neck0_y - self.pelvis0_y).max(1e-6);
        let t = (orig_y - self.pelvis0_y) / span;
        self.pelvis[1] + t * (self.neck[1] - self.pelvis[1])
    }

    /// Builds the default 19-bone rig (`figure::BONES` + bone 18 `"jaw"`).
    fn build_rig(&self, lm: &HeadLandmarks) -> Rig {
        self.build_rig_opts(lm, true, false)
    }

    /// Builds the rig with optional `jaw` (19 bones) and optional 10 facial expression bones
    /// beneath `head` (29 bones total when `expressions == true`).
    fn build_rig_opts(&self, lm: &HeadLandmarks, include_jaw: bool, expressions: bool) -> Rig {
        let f3 = |p: D3| [p[0] as f32, p[1] as f32, p[2] as f32];
        let mir = |p: D3| [-p[0], p[1], p[2]];
        let tragion = lm.pt("head.face.tragion_l");
        let menton = lm.pt("head.face.menton");
        let jaw_pivot = [0.0, tragion[1], tragion[2] + 0.010 * lm.face_scale];
        let ends = |name: &str| -> (D3, D3) {
            match name {
                "root" => ([0.0; 3], [0.0; 3]),
                "hips" => (self.pelvis, self.waist),
                "spine" => (self.waist, self.chest),
                "chest" => (self.chest, self.neck),
                "neck" => (self.neck, self.head),
                "head" => (self.head, self.vertex),
                "upperarm_l" => (self.shoulder, self.elbow),
                "upperarm_r" => (mir(self.shoulder), mir(self.elbow)),
                "forearm_l" => (self.elbow, self.wrist),
                "forearm_r" => (mir(self.elbow), mir(self.wrist)),
                "hand_l" => (self.wrist, self.knuckle),
                "hand_r" => (mir(self.wrist), mir(self.knuckle)),
                "thigh_l" => (self.hip, self.knee),
                "thigh_r" => (mir(self.hip), mir(self.knee)),
                "shin_l" => (self.knee, self.ankle),
                "shin_r" => (mir(self.knee), mir(self.ankle)),
                "foot_l" => (self.ankle, self.ball),
                "foot_r" => (mir(self.ankle), mir(self.ball)),
                _ => ([0.0; 3], [0.0; 3]),
            }
        };
        let mut bones: Vec<RigBone> = figure::BONES
            .iter()
            .map(|(name, parent)| {
                let (h, t) = ends(name);
                RigBone {
                    name: (*name).to_string(),
                    parent: parent.and_then(|p| figure::BONES.iter().position(|(n, _)| *n == p)),
                    head: f3(h),
                    tail: f3(t),
                }
            })
            .collect();
        if include_jaw || expressions {
            bones.push(RigBone { name: "jaw".into(), parent: Some(BONE_HEAD as usize), head: f3(jaw_pivot), tail: f3(menton) });
        }
        if expressions {
            let s = lm.face_scale.max(0.25);
            let seat_back = (0.0016 * s).min(0.0018);
            let pupil_l = lm.pt("head.eye_l.pupil");
            let eye_up_l = lm.pt("head.eye_l.upper");
            let eyec_l = [pupil_l[0], pupil_l[1], pupil_l[2] - lm.eye_radius - seat_back];
            let brow_in_l = lm.pt("head.brow_l.inner");
            let brow_pk_l = lm.pt("head.brow_l.peak");
            let brow_out_l = lm.pt("head.brow_l.outer");
            let brow_mid_l = [0.5 * (brow_in_l[0] + brow_out_l[0]), brow_pk_l[1], brow_pk_l[2] - 0.010 * s];
            let cheek_l = lm.pt("head.cheek_l.apex");
            let cheek_h_l = [cheek_l[0], cheek_l[1], cheek_l[2] - 0.015 * s];
            let mouth_l = lm.pt("head.mouth.corner_l");
            let mouth_h_l = [mouth_l[0], mouth_l[1], mouth_l[2] - 0.014 * s];
            let push_pair = |bones: &mut Vec<RigBone>, nl: &str, nr: &str, hl: D3, tl: D3| {
                bones.push(RigBone { name: nl.into(), parent: Some(BONE_HEAD as usize), head: f3(hl), tail: f3(tl) });
                bones.push(RigBone { name: nr.into(), parent: Some(BONE_HEAD as usize), head: f3(mir(hl)), tail: f3(mir(tl)) });
            };
            push_pair(&mut bones, "brow_l", "brow_r", brow_mid_l, brow_pk_l);
            push_pair(&mut bones, "eyelid_l", "eyelid_r", eyec_l, eye_up_l);
            push_pair(&mut bones, "cheek_l", "cheek_r", cheek_h_l, cheek_l);
            push_pair(&mut bones, "mouth_l", "mouth_r", mouth_h_l, mouth_l);
            push_pair(&mut bones, "eye_l", "eye_r", eyec_l, pupil_l);
        }
        Rig { bones }
    }
}

/// Scales and translates a [`HeadLandmarks`] set around its `head_origin` so it sits on
/// `new_origin` with uniform scale `scale_h`.
fn transform_landmarks(lm: &HeadLandmarks, new_origin: D3, scale_h: f64) -> HeadLandmarks {
    let xform = |p: D3| add(new_origin, scale(sub(p, lm.head_origin), scale_h));
    let mut out = lm.clone();
    for p in out.points.values_mut() {
        *p = xform(*p);
    }
    out.head_origin = new_origin;
    out.vertex = xform(lm.vertex);
    out.neck_head = xform(lm.neck_head);
    out.neck_base_half = [lm.neck_base_half[0] * scale_h, lm.neck_base_half[1] * scale_h];
    out.neck_mid_radius = lm.neck_mid_radius * scale_h;
    out.neck_bottom_y = new_origin[1] + (lm.neck_bottom_y - lm.head_origin[1]) * scale_h;
    out.head_half = [lm.head_half[0] * scale_h, lm.head_half[1] * scale_h];
    out.eye_radius *= scale_h;
    out.eye_opening *= scale_h;
    out.eye_height *= scale_h;
    out.nose_root *= scale_h;
    out.ear_length *= scale_h;
    out.ear_breadth *= scale_h;
    out.ear_protrusion *= scale_h;
    out.ear_thickness *= scale_h;
    out.face_scale *= scale_h;
    out
}

// =================================================================================================
// Full +X half-body builder (head weld + torso + crotch + arm/hand/5 fingers + leg/foot/5 toes)

#[allow(clippy::too_many_arguments)]
fn build_half_body(
    man: &Homo,
    sk: &MorphedSkeleton,
    hand: &manus::Hand,
    foot: &pes::Foot,
    lm: &HeadLandmarks,
    open_head: &caput::OpenHalfHead,
    skin_c: Rgba,
    subdiv: u32,
    style: &BodyStyleOverrides,
) -> Result<(BodyQuadMesh, Vec<(usize, D3)>), FormaError> {
    let body = man.body();
    let is_female = body.sex() == Sex::Female;
    let dim = |name: &'static str| -> Result<f64, FormaError> {
        body.dimension(name).map(|mm| mm / 1000.0).ok_or(FormaError::Dimension { name })
    };
    let round = |name: &'static str| -> Result<f64, FormaError> { Ok(dim(name)? / (2.0 * dmath::PI)) };
    let posed_y = |name: &'static str| -> Result<f64, FormaError> { Ok(dim(name)? - man.drop) };

    // Catmull-Clark radial pre-boost so subdiv=1 surface matches measured girths within ~1-3%.
    let cc_torso = if subdiv > 0 { 1.018 } else { 1.0 };
    let cc_leg = if subdiv > 0 { 1.095 } else { 1.0 };
    let cc_arm = if subdiv > 0 { 1.062 } else { 1.0 };

    let mut mesh = BodyQuadMesh::default();

    // --- 1. Append open-bottom +X half-head from caput (remapping [neck, head, jaw] -> [4, 5, 18]) ---
    let mut head_vmap = Vec::with_capacity(open_head.verts.len());
    for &(pos, col, [wn, wh, wj], on_mid) in &open_head.verts {
        let mut v = BVert::new(pos, col, &[(BONE_NECK, wn), (BONE_HEAD, wh), (BONE_JAW, wj)]);
        v.on_midline = on_mid;
        head_vmap.push(mesh.push_vert(v));
    }
    for &q in &open_head.quads {
        mesh.push_quad(q.map(|id| head_vmap[id]));
    }
    let collar: [usize; COLS] = open_head.collar.map(|id| head_vmap[id]);
    // Smooth collar seam weight: blend neck (4) with chest (3) slightly at the lower collar.
    for &vid in &collar {
        mesh.verts[vid].weights = [0.0; BONE_COUNT];
        mesh.verts[vid].weights[BONE_CHEST as usize] = 0.28;
        mesh.verts[vid].weights[BONE_NECK as usize] = 0.72;
    }
    let pins: Vec<(usize, D3)> = open_head.pins.iter().map(|&(vid, tgt)| (head_vmap[vid], tgt)).collect();

    // --- 2. Build Torso Grid (TORSO_ROWS x COLS, row 11 welds directly to `collar`) ---
    let hip_rx = dim("hip_breadth")? * 0.5 * style.torso_width[2] * cc_torso;
    let seat_rz = dim("buttock_depth")? * 0.5 * cc_torso;
    let waist_rx = dim("waist_breadth")? * 0.5 * style.torso_width[1] * cc_torso;
    let waist_rz = dim("waist_depth")? * 0.5 * cc_torso;
    let chest_rx = dim("chest_breadth")? * 0.5 * style.torso_width[0] * cc_torso;
    let chest_rz = dim("chest_depth")? * 0.5 * cc_torso;
    let biacromial_rx = dim("biacromial_breadth")? * 0.5 * style.torso_width[0] * cc_torso;
    let p_waist = super::squareness(waist_rx / cc_torso, waist_rz / cc_torso, dim("waist_circumference")?).clamp(2.0, 3.0);

    let y_crotch = sk.trunk_y(posed_y("crotch_height")?);
    let y_seat = sk.trunk_y(posed_y("buttock_height")?).max(y_crotch + 0.042 * style.trunk_scale);
    let y_hip = sk.trunk_y(posed_y("hip_height")?).max(y_seat + 0.032 * style.trunk_scale);
    let y_waist = sk.trunk_y(posed_y("waist_height_omphalion")?).max(y_hip + 0.055 * style.trunk_scale);
    let y_chest = sk.trunk_y(posed_y("chest_height")?).max(y_waist + 0.080 * style.trunk_scale);
    let y_shoulder = sk.shoulder[1].max(y_chest + 0.055 * style.trunk_scale);
    let y_axilla = (0.48 * y_chest + 0.52 * y_shoulder).clamp(y_chest + 0.025 * style.trunk_scale, y_shoulder - 0.025 * style.trunk_scale);
    let y_acromion = sk.trunk_y(posed_y("acromial_height")?).max(y_shoulder + 0.030 * style.trunk_scale);
    let collar_y = lm.neck_bottom_y;
    let y_acro_safe = y_acromion.min(collar_y - 0.042);
    let y_r10 = y_acro_safe + 0.48 * (collar_y - y_acro_safe);
    let y_r11 = y_acro_safe + 0.80 * (collar_y - y_acro_safe);

    let y_rows: [f64; TORSO_ROWS] = [
        y_crotch + 0.014 * style.trunk_scale, // 0: pelvis base / crotch top
        y_seat,                               // 1: buttock / seat max
        y_hip,                                // 2: hip breadth max
        0.5 * (y_hip + y_waist),              // 3: iliac / lower abdomen
        y_waist,                              // 4: waist
        0.5 * (y_waist + y_chest),            // 5: lower ribcage
        y_chest,                              // 6: chest / bust (armhole bottom)
        y_axilla,                             // 7: axilla (armhole lower-mid)
        y_shoulder,                           // 8: shoulder joint (armhole upper-mid)
        y_acro_safe,                          // 9: acromion / clavicle (armhole top)
        y_r10,                                // 10: trapezius slope
        y_r11,                                // 11: neck base blend -> welds to collar
    ];

    const AZ: [f64; COLS] = [0.0, 15.0, 29.0, 44.0, 60.0, 77.0, 92.0, 108.0, 126.0, 152.0, 180.0];
    let nb_rx = lm.neck_base_half[0];
    let nb_rz = lm.neck_base_half[1];
    let neck_z = lm.neck_head[2];

    let row_spec = |r: usize| -> (f64, f64, f64, f64, f64) {
        // (rx, rz_front, rz_back, squareness, z_shift)
        let f_waist = if is_female { 0.94 } else { 1.0 };
        match r {
            0 => (hip_rx * 0.98, seat_rz * 0.92, seat_rz * 1.08, 2.5, -0.006),
            1 => (hip_rx * 1.00, seat_rz * 0.96, seat_rz * 1.14, 2.6, -0.008),
            2 => (hip_rx * 1.00, seat_rz * 0.96, seat_rz * 1.08, 2.5, -0.004),
            3 => (0.50 * hip_rx + 0.50 * waist_rx * f_waist, 0.48 * seat_rz + 0.52 * waist_rz, 0.46 * seat_rz + 0.54 * waist_rz, p_waist, 0.004),
            4 => (waist_rx * f_waist, waist_rz * 1.01, waist_rz * 0.97, p_waist, 0.008),
            5 => (0.42 * waist_rx * f_waist + 0.58 * chest_rx * 0.96, 0.44 * waist_rz + 0.56 * chest_rz, 0.44 * waist_rz + 0.56 * chest_rz, 2.5, 0.006),
            6 => (chest_rx * 0.95, chest_rz * 1.02, chest_rz * 0.98, 2.5, 0.005),
            7 => (chest_rx * 0.99, chest_rz * 0.97, chest_rz * 0.95, 2.4, 0.003),
            8 => ((biacromial_rx * 0.96).max(chest_rx * 1.00), chest_rz * 0.85, chest_rz * 0.87, 2.2, 0.0),
            9 => (biacromial_rx * 0.84, chest_rz * 0.62, chest_rz * 0.66, 2.1, neck_z * 0.42),
            10 => (0.34 * biacromial_rx + 0.66 * nb_rx * 1.14, 0.34 * chest_rz * 0.62 + 0.66 * nb_rz * 1.06, 0.34 * chest_rz * 0.66 + 0.66 * nb_rz * 1.06, 2.0, neck_z * 0.78),
            _ => (nb_rx * 1.05, nb_rz * 1.03, nb_rz * 1.03, 2.0, neck_z * 0.93),
        }
    };

    let torso_wgt = |r: usize, c: usize| -> Vec<(u8, f64)> {
        let on_armhole = (6..=9).contains(&r) && (4..=6).contains(&c);
        match r {
            0 => {
                if (1..=9).contains(&c) {
                    vec![(BONE_HIPS, 0.58), (BONE_THIGH_L, 0.42)]
                } else {
                    vec![(BONE_HIPS, 1.0)]
                }
            }
            1 => {
                if (2..=8).contains(&c) {
                    vec![(BONE_HIPS, 0.82), (BONE_THIGH_L, 0.18)]
                } else {
                    vec![(BONE_HIPS, 1.0)]
                }
            }
            2 => vec![(BONE_HIPS, 0.94), (BONE_SPINE, 0.06)],
            3 => vec![(BONE_HIPS, 0.65), (BONE_SPINE, 0.35)],
            4 => vec![(BONE_HIPS, 0.25), (BONE_SPINE, 0.75)],
            5 => vec![(BONE_SPINE, 0.50), (BONE_CHEST, 0.50)],
            6 => {
                if on_armhole {
                    vec![(BONE_CHEST, 0.78), (BONE_UPPERARM_L, 0.22)]
                } else {
                    vec![(BONE_SPINE, 0.12), (BONE_CHEST, 0.88)]
                }
            }
            7..=9 => {
                if on_armhole {
                    vec![(BONE_CHEST, 0.74), (BONE_UPPERARM_L, 0.26)]
                } else {
                    vec![(BONE_CHEST, 1.0)]
                }
            }
            10 => vec![(BONE_CHEST, 0.85), (BONE_NECK, 0.15)],
            _ => vec![(BONE_CHEST, 0.55), (BONE_NECK, 0.45)],
        }
    };

    let mut tgid = [[usize::MAX; COLS]; TORSO_ROWS];
    for r in 0..TORSO_ROWS {
        let (rx, rzf, rzb, sq, z_off) = row_spec(r);
        let y = y_rows[r];
        for c in 0..COLS {
            // Skip the 2 interior cells of the 2x3 armhole patch (c=5, r=7..=8).
            if c == 5 && (r == 7 || r == 8) {
                continue;
            }
            let az = AZ[c];
            let rz = if az <= 90.0 { rzf } else { rzb };
            let (mut x, mut z) = superellipse_pt(rx, rz, sq, az);
            if c == 0 || c == COLS - 1 {
                x = 0.0;
            }
            z += z_off;
            let mut y_adj = y;
            // Subtle oblique inguinal/gluteal lift on row 0 without crowding row 1.
            if r == 0 && (1..=9).contains(&c) {
                let lat = dmath::sin_cos_deg(az).0.max(0.0);
                let max_lift = (0.45 * (y_seat - y_rows[0])).clamp(0.0, 0.012);
                y_adj += max_lift * lat * lat;
            }
            // Gently rounded shoulder/deltoid top at row 9 (eliminates flat shoulder table!).
            if r == 9 && (3..=7).contains(&c) {
                let bell = dmath::sin_cos_deg(az).0.max(0.0);
                y_adj -= 0.014 * style.trunk_scale * bell * bell;
            }
            // Subtle anatomical chest / bust, lumbar hollow, and glute contour.
            if r == 6 && (1..=3).contains(&c) {
                let bell = if c == 2 { 1.0 } else { 0.65 };
                if is_female {
                    z += 0.022 * bell;
                    y_adj -= 0.006 * bell;
                } else {
                    z += 0.006 * bell;
                }
            } else if r == 7 && is_female && (1..=3).contains(&c) {
                let bell = if c == 2 { 1.0 } else { 0.60 };
                z += 0.008 * bell;
            } else if r == 5 && is_female && (1..=3).contains(&c) {
                let bell = if c == 2 { 1.0 } else { 0.55 };
                z -= 0.004 * bell;
            } else if r == 6 && c == 0 {
                z -= if is_female { 0.009 } else { 0.004 };
            } else if r == 4 && c >= 8 {
                // Subtle lumbar hollow at small of back.
                z += if is_female { 0.008 } else { 0.005 };
            } else if r == 1 && (7..=9).contains(&c) {
                // Rounded gluteal fullness on back of seat, subtle midline cleft at c=10.
                z -= if is_female { 0.011 } else { 0.008 } * if c == 8 { 1.0 } else { 0.65 };
            } else if r == 1 && c == 10 {
                z += 0.008;
            }
            tgid[r][c] = mesh.push_vert(BVert::new([x, y_adj, z], skin_c, &torso_wgt(r, c)));
        }
    }

    // Emit torso quads (skipping 2x3 armhole c=4..6, r=6..9), and stitch row 11 -> caput collar!
    let in_armhole = |c: usize, r: usize| (4..6).contains(&c) && (6..9).contains(&r);
    for r in 0..(TORSO_ROWS - 1) {
        for c in 0..(COLS - 1) {
            if in_armhole(c, r) {
                continue;
            }
            mesh.push_quad([tgid[r][c], tgid[r][c + 1], tgid[r + 1][c + 1], tgid[r + 1][c]]);
        }
    }
    for c in 0..(COLS - 1) {
        mesh.push_quad([tgid[TORSO_ROWS - 1][c], tgid[TORSO_ROWS - 1][c + 1], collar[c + 1], collar[c]]);
    }

    // --- 3. Crotch / Perineum 4-Quad Bridge -> 12-Vertex Left Thigh Loop ---
    let inner_x = (0.016 * style.torso_width[2]).max(0.012);
    let c_f = mesh.push_vert(BVert::new([0.0, y_crotch + 0.002, seat_rz * 0.34], skin_c, &[(BONE_HIPS, 1.0)]));
    let c_m = mesh.push_vert(BVert::new([0.0, y_crotch, 0.0], skin_c, &[(BONE_HIPS, 1.0)]));
    let c_b = mesh.push_vert(BVert::new([0.0, y_crotch + 0.002, -seat_rz * 0.36], skin_c, &[(BONE_HIPS, 1.0)]));
    let t_f = mesh.push_vert(BVert::new([inner_x, y_crotch + 0.004, seat_rz * 0.42], skin_c, &[(BONE_HIPS, 0.62), (BONE_THIGH_L, 0.38)]));
    let t_m = mesh.push_vert(BVert::new([inner_x, y_crotch + 0.001, 0.0], skin_c, &[(BONE_HIPS, 0.65), (BONE_THIGH_L, 0.35)]));
    let t_b = mesh.push_vert(BVert::new([inner_x, y_crotch + 0.004, -seat_rz * 0.46], skin_c, &[(BONE_HIPS, 0.62), (BONE_THIGH_L, 0.38)]));

    mesh.push_quad([tgid[0][1], tgid[0][0], c_f, t_f]);
    mesh.push_quad([t_f, c_f, c_m, t_m]);
    mesh.push_quad([t_m, c_m, c_b, t_b]);
    mesh.push_quad([tgid[0][10], tgid[0][9], t_b, c_b]);

    let leg_r0: [usize; 12] = [
        t_f, t_m, t_b,
        tgid[0][9], tgid[0][8], tgid[0][7], tgid[0][6], tgid[0][5], tgid[0][4], tgid[0][3], tgid[0][2], tgid[0][1],
    ];

    // --- 4. Leg Tube (12-vertex rings: hip -> knee -> ankle) + Foot & 5 Distinct Toes ---
    let cc_ankle = if subdiv > 0 { 1.045 } else { 1.0 };
    build_leg_and_foot(
        &mut mesh,
        leg_r0,
        sk,
        foot,
        y_crotch,
        hip_rx,
        round("thigh_circumference")? * style.limb_slender * cc_leg,
        round("lower_thigh_circumference")? * style.limb_slender * cc_leg,
        round("calf_circumference")? * style.limb_slender * cc_leg,
        round("ankle_circumference")? * style.limb_slender * cc_ankle,
        dim("bimalleolar_breadth")? * 0.5 * style.limb_slender * cc_ankle,
        inner_x,
        skin_c,
    );

    // --- 5. Arm Tube (10-vertex rings: shoulder -> elbow -> wrist) + Palm & 5 Distinct Fingers ---
    let arm_r0: [usize; 10] = [
        tgid[6][4], tgid[6][5], tgid[6][6],
        tgid[7][6], tgid[8][6], tgid[9][6],
        tgid[9][5], tgid[9][4],
        tgid[8][4], tgid[7][4],
    ];
    build_arm_and_hand(
        &mut mesh,
        arm_r0,
        sk,
        hand,
        round("biceps_circumference_flexed")? * style.limb_slender * cc_arm,
        round("forearm_circumference_flexed")? * style.limb_slender * cc_arm,
        round("wrist_circumference")? * style.limb_slender * cc_arm,
        dim("hand_breadth")? * 0.5 * style.limb_slender * cc_arm,
        skin_c,
    );

    Ok((mesh, pins))
}

// =================================================================================================
// Branch: Leg (12-vert rings) + Foot + 5 Distinct Toes

#[allow(clippy::too_many_arguments)]
fn build_leg_and_foot(
    mesh: &mut BodyQuadMesh,
    r0: [usize; 12],
    sk: &MorphedSkeleton,
    foot: &pes::Foot,
    y_crotch: f64,
    hip_rx: f64,
    thigh_r: f64,
    lower_thigh_r: f64,
    calf_r: f64,
    ankle_r: f64,
    malleoli_rx: f64,
    inner_x: f64,
    skin_c: Rgba,
) {
    // Ring angles matching `r0[0..12]` order (inner-front -> inner -> inner-back -> back -> outer -> front):
    // (dx_coeff along +X lateral, dz_coeff along +Z forward).
    const LEG_ANG: [f64; 12] = [
        145.0, 180.0, 215.0, // 0,1,2: medial (inner thigh: -X)
        248.0, 282.0, 315.0, // 3,4,5: posterior (-Z)
        350.0, 25.0,         // 6,7: lateral (+X)
        52.0, 78.0, 102.0, 124.0, // 8,9,10,11: anterior (+Z)
    ];

    let knee_r = lower_thigh_r * 0.92;
    let thigh_vec = sub(sk.knee, sk.hip);
    let shin_vec = sub(sk.ankle, sk.knee);
    let leg_ring = |center: D3, rx: f64, rz_f: f64, rz_b: f64, z_shift: f64, wgt: &[(u8, f64)], mesh: &mut BodyQuadMesh| -> [usize; 12] {
        let mut ring = [0usize; 12];
        for (k, &deg) in LEG_ANG.iter().enumerate() {
            let (s, c) = dmath::sin_cos_deg(deg); // c = +X, s = +Z
            let rz = if s >= 0.0 { rz_f } else { rz_b };
            let x = (center[0] + rx * c).max(inner_x * 0.85);
            let z = center[2] + z_shift + rz * s;
            ring[k] = mesh.push_vert(BVert::new([x, center[1], z], skin_c, wgt));
        }
        ring
    };

    // 10 rings down the leg from hip/furrow to malleoli (with dedicated knee & ankle joint loops).
    let thigh_at = |t: f64| add(sk.hip, scale(thigh_vec, t));
    let shin_at = |t: f64| add(sk.knee, scale(shin_vec, t));
    let mut t0 = thigh_at(0.18);
    t0[1] = t0[1].min(y_crotch - 0.016);
    let mut t1 = thigh_at(0.45);
    t1[1] = t1[1].min(t0[1] - 0.035);
    // Cap upper-thigh lateral radius to flow smoothly from `hip_rx` with zero step or bulge.
    let t0_rx = (hip_rx * 0.96 - t0[0]).clamp(thigh_r * 0.72, thigh_r * 0.96);
    let t1_rx = (hip_rx * 0.90 - t1[0]).clamp(thigh_r * 0.76, thigh_r * 0.90);
    type LegStation<'a> = (D3, f64, f64, f64, f64, &'a [(u8, f64)]);
    let stations: [LegStation<'_>; 10] = [
        (t0, t0_rx, thigh_r * 1.12, thigh_r * 1.15, -0.002, &[(BONE_HIPS, 0.16), (BONE_THIGH_L, 0.84)]),
        (t1, t1_rx, thigh_r * 0.98, thigh_r * 0.96, 0.003, &[(BONE_THIGH_L, 1.0)]),
        (thigh_at(0.76), lower_thigh_r * 0.98, lower_thigh_r * 1.00, lower_thigh_r * 0.98, 0.002, &[(BONE_THIGH_L, 1.0)]),
        (thigh_at(0.92), knee_r * 1.02, knee_r * 1.04, knee_r * 0.96, 0.004, &[(BONE_THIGH_L, 0.80), (BONE_SHIN_L, 0.20)]),
        (sk.knee, knee_r * 0.97, knee_r * 1.05, knee_r * 0.90, 0.005, &[(BONE_THIGH_L, 0.50), (BONE_SHIN_L, 0.50)]),
        (shin_at(0.08), knee_r * 0.94, knee_r * 0.96, knee_r * 0.94, 0.001, &[(BONE_THIGH_L, 0.20), (BONE_SHIN_L, 0.80)]),
        (shin_at(0.32), calf_r * 0.96, calf_r * 0.92, calf_r * 1.12, -0.006, &[(BONE_SHIN_L, 1.0)]),
        (shin_at(0.64), calf_r * 0.74, calf_r * 0.74, calf_r * 0.80, -0.002, &[(BONE_SHIN_L, 1.0)]),
        (shin_at(0.88), ankle_r * 0.98, ankle_r * 1.02, ankle_r * 1.00, 0.0, &[(BONE_SHIN_L, 0.80), (BONE_FOOT_L, 0.20)]),
        (sk.ankle, malleoli_rx, ankle_r * 1.04, ankle_r * 0.98, 0.0, &[(BONE_SHIN_L, 0.45), (BONE_FOOT_L, 0.55)]),
    ];

    let mut prev = r0;
    for (pos, rx, rzf, rzb, zs, wgt) in stations {
        let cur = leg_ring(pos, rx, rzf, rzb, zs, wgt, mesh);
        for k in 0..12 {
            let kn = (k + 1) % 12;
            mesh.push_quad([prev[k], prev[kn], cur[kn], cur[k]]);
        }
        prev = cur;
    }

    // --- Foot: continuous 12-vertex extension from malleoli -> heel/instep -> arch -> ball -> 5 toes ---
    // Foot coordinates from `pes::Foot`: origin at `sk.heel` (`u` along +Z forward, `v` along -X medial).
    let hx = sk.heel[0];
    let hz = sk.heel[2];
    let fw = &[(BONE_FOOT_L, 1.0)];
    let half_b = foot.breadth * 0.5;
    let heel_hw = half_b * 0.66;

    // Medial-to-lateral X fractions across the 6 sole/dorsal vertices (indices 0..=5 bottom, 11..=6 top):
    // 0 = medial border (hallux inner), 1..4 = inter-toe webs, 5 = lateral border (toe_5 outer).
    // Note on left foot (+X): medial is smaller X (`hx - half_b`), lateral is larger X (`hx + half_b`).
    let mut x_frac = [0.0f64; 6];
    let x_med = -half_b;
    let x_lat = half_b;
    x_frac[0] = x_med;
    for k in 0..4 {
        // Midpoint between toe k and toe k+1 across positions (pes `ball_line[1]` is medial-positive!).
        let m_across = 0.5 * (foot.toes[k].ball_line[1] + foot.toes[k + 1].ball_line[1]);
        x_frac[k + 1] = -m_across;
    }
    x_frac[5] = x_lat;

    let foot_ring = |z_bot: f64, z_top: f64, y_bot: f64, y_top_med: f64, y_top_lat: f64, width_s: f64, arch_lift: f64, mesh: &mut BodyQuadMesh| -> [usize; 12] {
        let mut r = [0usize; 12];
        for i in 0..6 {
            let t = i as f64 / 5.0;
            let x = hx + x_frac[i] * width_s;
            let lift = if i <= 1 { arch_lift * (1.0 - 0.5 * i as f64) } else { 0.0 };
            let arch_dome = dmath::sin_cos_deg(t * 180.0).0;
            let yt = y_top_med * (1.0 - t) + y_top_lat * t + 0.005 * arch_dome;
            r[i] = mesh.push_vert(BVert::new([x, y_bot + lift, z_bot], skin_c, fw));
            r[11 - i] = mesh.push_vert(BVert::new([x, yt, z_top], skin_c, fw));
        }
        r
    };

    // Ring F1: heel back & dorsal instep transition.
    let f_heel = {
        let mut r = [0usize; 12];
        for i in 0..6 {
            let t = i as f64 / 5.0;
            let x_b = hx + (-heel_hw + 2.0 * heel_hw * t);
            let round_back = dmath::sin_cos_deg(t * 180.0).0;
            let zb = hz + 0.022 * (1.0 - round_back);
            let yt = sk.ankle[1] * 0.62 - 0.008 * t;
            let zt = sk.ankle[2] + 0.036 + 0.006 * round_back;
            let x_t = hx + (-heel_hw * 1.05 + 2.10 * heel_hw * t);
            r[i] = mesh.push_vert(BVert::new([x_b, 0.002 + 0.004 * (1.0 - round_back), zb], skin_c, fw));
            r[11 - i] = mesh.push_vert(BVert::new([x_t, yt, zt], skin_c, fw));
        }
        r
    };
    // Ring F2: mid-foot arch.
    let f_arch = foot_ring(
        hz + foot.ball * 0.52,
        hz + foot.ball * 0.58,
        0.0,
        foot.heights[2] * 1.18,
        foot.heights[3] * 1.06,
        0.84,
        0.005,
        mesh,
    );
    // Ring F3: ball of foot / MTP stagger line (staggered per toe column!).
    let f_ball = {
        let mut r = [0usize; 12];
        let u_col = |i: usize| -> f64 {
            match i {
                0 => foot.toes[0].joint,
                5 => foot.toes[4].joint,
                k => 0.5 * (foot.toes[k - 1].joint + foot.toes[k].joint),
            }
        };
        for i in 0..6 {
            let t = i as f64 / 5.0;
            let x = hx + x_frac[i];
            let z = hz + u_col(i);
            let yt = foot.heights[2] * (1.0 - t) + foot.heights[3] * t;
            r[i] = mesh.push_vert(BVert::new([x, 0.0, z], skin_c, fw));
            r[11 - i] = mesh.push_vert(BVert::new([x, yt, z], skin_c, fw));
        }
        r
    };

    for cur in [f_heel, f_arch, f_ball] {
        for k in 0..12 {
            let kn = (k + 1) % 12;
            mesh.push_quad([prev[k], prev[kn], cur[kn], cur[k]]);
        }
        prev = cur;
    }

    // --- 5 Distinct Toes extruded from the 5 front quads of `f_ball` ---
    for (k, toe) in foot.toes.iter().enumerate() {
        let base_q = [f_ball[k], f_ball[k + 1], f_ball[10 - k], f_ball[11 - k]];
        let tx = hx - toe.ball_line[1]; // left foot: medial across -> -X
        let z0 = hz + toe.joint;
        let z_tip = hz + toe.tip;
        let free = (z_tip - z0).max(0.012);
        let th = match k {
            0 => foot.heights[0],
            1 => foot.heights[1],
            2 => foot.heights[1] * 0.88,
            3 => foot.heights[1] * 0.78,
            _ => foot.heights[1] * 0.68,
        };
        let toe_breadth = foot.breadth * toe.share;
        let hw = (toe_breadth * 0.44).min(0.45 * (x_frac[k + 1] - x_frac[k]).abs());
        let hh = th * 0.48;
        let u_ax = [1.0, 0.0, 0.0];
        let v_ax = [0.0, 1.0, 0.0];
        let rings = [
            ([tx, hh + 0.001, z0 + free * 0.14], u_ax, v_ax, hw * 0.94, hh * 0.94),
            ([tx, hh + 0.001, z0 + free * 0.56], u_ax, v_ax, hw * 0.90, hh * 0.88),
            ([tx, hh * 0.92 + 0.001, z0 + free * 0.86], u_ax, v_ax, hw * 0.82, hh * 0.80),
            ([tx, hh * 0.85 + 0.001, z_tip], u_ax, v_ax, hw * 0.45, hh * 0.48),
        ];
        extrude_quad_tube(mesh, base_q, &rings, skin_c, fw);
    }
}

// =================================================================================================
// Branch: Arm (10-vert rings) + Palm + 5 Distinct Fingers (4 fingers + thumb)

#[allow(clippy::too_many_arguments)]
fn build_arm_and_hand(
    mesh: &mut BodyQuadMesh,
    r0: [usize; 10],
    sk: &MorphedSkeleton,
    hand: &manus::Hand,
    biceps_r: f64,
    forearm_r: f64,
    wrist_r: f64,
    palm_hw: f64,
    skin_c: Rgba,
) {
    // Ring angles matching `arm_r0[0..10]` order:
    // (fwd_coeff along +Z, out_coeff along dorsal `+out`).
    const ARM_ANG: [f64; 10] = [
        -45.0, -90.0, -135.0, -162.0, 162.0, 135.0, 90.0, 45.0, 18.0, -18.0,
    ];

    let arm_frame = |head: D3, tail: D3| -> (D3, D3, D3) {
        let ax = unit(sub(tail, head));
        let fwd = [0.0, 0.0, 1.0];
        let out = unit(cross(fwd, ax));
        let fwd_o = unit(cross(ax, out));
        (ax, fwd_o, out)
    };

    let arm_ring = |center: D3, fwd: D3, out: D3, r_fwd: f64, r_out: f64, wgt: &[(u8, f64)], mesh: &mut BodyQuadMesh| -> [usize; 10] {
        let mut ring = [0usize; 10];
        for (k, &deg) in ARM_ANG.iter().enumerate() {
            let (s, c) = dmath::sin_cos_deg(deg); // c = +fwd, s = +out
            let p = add(center, add(scale(fwd, r_fwd * c), scale(out, r_out * s)));
            ring[k] = mesh.push_vert(BVert::new(p, skin_c, wgt));
        }
        ring
    };

    let (_, u_fwd, u_out) = arm_frame(sk.shoulder, sk.elbow);
    let (_, f_fwd, f_out) = arm_frame(sk.elbow, sk.wrist);
    let (h_ax, h_fwd, h_out) = arm_frame(sk.wrist, sk.knuckle);
    let elbow_r = forearm_r * 0.90;
    let ua_at = |t: f64| lerp3(sk.shoulder, sk.elbow, t);
    let fa_at = |t: f64| lerp3(sk.elbow, sk.wrist, t);

    type ArmStation<'a> = (D3, D3, D3, f64, f64, &'a [(u8, f64)]);
    let arm_stations: [ArmStation<'_>; 8] = [
        (ua_at(0.14), u_fwd, u_out, biceps_r * 1.14, biceps_r * 1.12, &[(BONE_CHEST, 0.28), (BONE_UPPERARM_L, 0.72)]),
        (ua_at(0.45), u_fwd, u_out, biceps_r * 1.01, biceps_r * 0.98, &[(BONE_UPPERARM_L, 1.0)]),
        (ua_at(0.84), u_fwd, u_out, elbow_r * 1.03, elbow_r * 0.99, &[(BONE_UPPERARM_L, 0.80), (BONE_FOREARM_L, 0.20)]),
        (sk.elbow, f_fwd, f_out, elbow_r * 0.98, elbow_r * 0.96, &[(BONE_UPPERARM_L, 0.50), (BONE_FOREARM_L, 0.50)]),
        (fa_at(0.24), f_fwd, f_out, forearm_r * 1.07, forearm_r * 1.03, &[(BONE_UPPERARM_L, 0.12), (BONE_FOREARM_L, 0.88)]),
        (fa_at(0.65), f_fwd, f_out, 0.54 * (forearm_r + wrist_r), 0.50 * (forearm_r + wrist_r), &[(BONE_FOREARM_L, 1.0)]),
        (fa_at(0.90), f_fwd, f_out, wrist_r * 1.12, wrist_r * 0.86, &[(BONE_FOREARM_L, 0.82), (BONE_HAND_L, 0.18)]),
        (sk.wrist, h_fwd, h_out, wrist_r * 1.14, wrist_r * 0.84, &[(BONE_FOREARM_L, 0.42), (BONE_HAND_L, 0.58)]),
    ];

    let mut prev = r0;
    for (pos, fwd, out, rf, ro, wgt) in arm_stations {
        let cur = arm_ring(pos, fwd, out, rf, ro, wgt, mesh);
        for k in 0..10 {
            let kn = (k + 1) % 10;
            mesh.push_quad([prev[k], prev[kn], cur[kn], cur[k]]);
        }
        prev = cur;
    }

    // --- Palm (`4x1` cross-section matching 10-vertex wrist: palmar 9,0,1,2,3; dorsal 8,7,6,5,4) ---
    let hw = &[(BONE_HAND_L, 1.0)];
    let palm_thick = (palm_hw * 0.38).max(0.011);
    let knuckle_len = hand.knuckle.max(norm(sub(sk.knuckle, sk.wrist)));
    let palm_ring = |along: f64, half_w: f64, half_t: f64, mesh: &mut BodyQuadMesh| -> [usize; 10] {
        // 5 across stations from radial (+fwd, index 0) to ulnar (-fwd, index 4):
        // Palmar indices: [9, 0, 1, 2, 3]; Dorsal indices: [8, 7, 6, 5, 4].
        const PALM_IDX: [usize; 5] = [9, 0, 1, 2, 3];
        const DORS_IDX: [usize; 5] = [8, 7, 6, 5, 4];
        let mut r = [0usize; 10];
        let base = add(sk.wrist, scale(h_ax, along));
        for i in 0..5 {
            let u = 1.0 - 2.0 * (i as f64 / 4.0); // +1 (radial/thumb) -> -1 (ulnar/pinky)
            let dome = 1.0 - 0.15 * u * u;
            let p_pal = add(base, add(scale(h_fwd, half_w * u), scale(h_out, -half_t * dome)));
            let p_dor = add(base, add(scale(h_fwd, half_w * u), scale(h_out, half_t * dome)));
            r[PALM_IDX[i]] = mesh.push_vert(BVert::new(p_pal, skin_c, hw));
            r[DORS_IDX[i]] = mesh.push_vert(BVert::new(p_dor, skin_c, hw));
        }
        r
    };

    let p_mid = palm_ring(knuckle_len * 0.48, palm_hw * 0.96, palm_thick * 1.05, mesh);
    let p_knuck = palm_ring(knuckle_len, palm_hw, palm_thick * 0.92, mesh);

    // Connect wrist -> p_mid, SKIPPING radial quad k=8 (edges 8->9) to extrude the THUMB!
    for k in 0..10 {
        let kn = (k + 1) % 10;
        if k == 8 {
            continue;
        }
        mesh.push_quad([prev[k], prev[kn], p_mid[kn], p_mid[k]]);
    }
    // Connect p_mid -> p_knuck (all 10 quads).
    for k in 0..10 {
        let kn = (k + 1) % 10;
        mesh.push_quad([p_mid[k], p_mid[kn], p_knuck[kn], p_knuck[k]]);
    }

    // --- Thumb extruded from the skipped radial quad `[prev[8], prev[9], p_mid[9], p_mid[8]]` ---
    {
        let thumb_q = [prev[8], prev[9], p_mid[9], p_mid[8]];
        let th = &hand.thumb;
        let (st, ct) = dmath::sin_cos_deg(th.turn.clamp(28.0, 52.0));
        let t_dir = unit(add(scale(h_ax, ct), add(scale(h_fwd, st), scale(h_out, -0.18))));
        let t_v = unit(cross(t_dir, h_out));
        let t_u = unit(cross(t_v, t_dir));
        let t_base = add(sk.wrist, add(scale(h_ax, knuckle_len * 0.26), scale(h_fwd, palm_hw * 0.96)));
        let t_len = th.link.clamp(0.055, 0.13);
        let tr = (th.breadth * 0.50).clamp(0.007, 0.015);
        let td = (th.depth * 0.50).clamp(0.006, 0.014);
        let rings = [
            (add(t_base, scale(t_dir, t_len * 0.18)), t_u, t_v, tr * 1.10, td * 1.05),
            (add(t_base, scale(t_dir, t_len * 0.55)), t_u, t_v, tr * 0.96, td * 0.94),
            (add(t_base, scale(t_dir, t_len * 0.85)), t_u, t_v, tr * 0.84, td * 0.82),
            (add(t_base, scale(t_dir, t_len)), t_u, t_v, tr * 0.45, td * 0.45),
        ];
        extrude_quad_tube(mesh, thumb_q, &rings, skin_c, hw);
    }

    // --- 4 Fingers (index, middle, ring, little) extruded from the 4 knuckle quads of `p_knuck` ---
    let finger_quads: [[usize; 4]; 4] = [
        [p_knuck[9], p_knuck[0], p_knuck[7], p_knuck[8]], // index
        [p_knuck[0], p_knuck[1], p_knuck[6], p_knuck[7]], // middle
        [p_knuck[1], p_knuck[2], p_knuck[5], p_knuck[6]], // ring
        [p_knuck[2], p_knuck[3], p_knuck[4], p_knuck[5]], // little
    ];
    for (fi, &fq) in finger_quads.iter().enumerate() {
        let fg = &hand.fingers[fi];
        let (st, ct) = dmath::sin_cos_deg(fg.turn.clamp(-14.0, 14.0));
        let f_dir = unit(add(scale(h_ax, ct), scale(h_fwd, st)));
        let f_u = unit(cross(h_out, f_dir)); // radial -> ulnar (-fwd direction)
        let f_v = unit(cross(f_dir, f_u)); // palm -> dorsal (+out direction)
        let q_mid = scale(add(add(mesh.verts[fq[0]].pos, mesh.verts[fq[1]].pos), add(mesh.verts[fq[2]].pos, mesh.verts[fq[3]].pos)), 0.25);
        let l0 = fg.segments[0];
        let l1 = fg.segments[1];
        let l2 = fg.segments[2];
        let rw0 = (fg.breadths[0] * 0.46).min(palm_hw * 0.23);
        let rd0 = (fg.depths[0] * 0.48).min(palm_thick * 0.82);
        let rw1 = (fg.breadths[1] * 0.45).min(rw0 * 0.92);
        let rd1 = (fg.depths[1] * 0.46).min(rd0 * 0.90);
        let rings = [
            (add(q_mid, scale(f_dir, l0 * 0.45)), f_u, f_v, rw0 * 1.02, rd0 * 1.02),
            (add(q_mid, scale(f_dir, l0)), f_u, f_v, rw0 * 0.96, rd0 * 0.96),
            (add(q_mid, scale(f_dir, l0 + l1)), f_u, f_v, rw1 * 0.92, rd1 * 0.90),
            (add(q_mid, scale(f_dir, l0 + l1 + l2 * 0.78)), f_u, f_v, rw1 * 0.76, rd1 * 0.74),
            (add(q_mid, scale(f_dir, l0 + l1 + l2)), f_u, f_v, rw1 * 0.42, rd1 * 0.42),
        ];
        extrude_quad_tube(mesh, fq, &rings, skin_c, hw);
    }
}

/// Replaces an open 4-vertex quad hole `base_q` (oriented outward CCW) with a cleanly inset root
/// loop, a sequence of oriented 4-vertex tube rings, and a 1-quad tip cap (100% pure quads).
fn extrude_quad_tube(
    mesh: &mut BodyQuadMesh,
    base_q: [usize; 4],
    rings: &[(D3, D3, D3, f64, f64)],
    color: Rgba,
    wgt: &[(u8, f64)],
) {
    let qpos = base_q.map(|id| mesh.verts[id].pos);
    let q_center = scale(add(add(qpos[0], qpos[1]), add(qpos[2], qpos[3])), 0.25);
    let e01 = sub(qpos[1], qpos[0]);
    let e03 = sub(qpos[3], qpos[0]);
    let q_out = unit(cross(e01, e03));

    // Inset root ring creates crisp webs between adjacent fingers / toes.
    let mut prev = [0usize; 4];
    for (slot, &qp) in prev.iter_mut().zip(&qpos) {
        let p = add(lerp3(q_center, qp, 0.74), scale(q_out, 0.0018));
        *slot = mesh.push_vert(BVert::new(p, color, wgt));
    }
    for k in 0..4 {
        let kn = (k + 1) % 4;
        mesh.push_quad([base_q[k], base_q[kn], prev[kn], prev[k]]);
    }

    // Match local (u, v) signs to base quad edges `e01` and `e03` so the tube has zero twist.
    for &(center, u_in, v_in, hu, hv) in rings {
        let u = if dot(u_in, e01) >= 0.0 { u_in } else { scale(u_in, -1.0) };
        let mut v = if dot(v_in, e03) >= 0.0 { v_in } else { scale(v_in, -1.0) };
        if dot(cross(u, v), q_out) < 0.0 {
            v = scale(v, -1.0);
        }
        let corners = [
            add(center, add(scale(u, -hu), scale(v, -hv))),
            add(center, add(scale(u, hu), scale(v, -hv))),
            add(center, add(scale(u, hu), scale(v, hv))),
            add(center, add(scale(u, -hu), scale(v, hv))),
        ];
        let mut cur = [0usize; 4];
        for (slot, &c) in cur.iter_mut().zip(&corners) {
            *slot = mesh.push_vert(BVert::new(c, color, wgt));
        }
        for k in 0..4 {
            let kn = (k + 1) % 4;
            mesh.push_quad([prev[k], prev[kn], cur[kn], cur[k]]);
        }
        prev = cur;
    }
    // Tip cap quad (outward CCW).
    mesh.push_quad(prev);
}

/// Finalizes a [`Shape`] with per-vertex skinning preserved across hard-edge / colour splits.
fn finalize_skinned(shape: &Shape, joints: &[[u8; 4]], weights: &[[u8; 4]], smooth_angle_deg: f32, material: &str) -> MeshData {
    let nv = shape.positions.len();
    let face_n: Vec<V3> = shape
        .tris
        .iter()
        .map(|t| math3::tri_normal(shape.positions[t[0] as usize], shape.positions[t[1] as usize], shape.positions[t[2] as usize]))
        .collect();
    let face_u: Vec<V3> = face_n.iter().map(|n| math3::normalize(*n)).collect();
    let mut inc: Vec<Vec<usize>> = vec![Vec::new(); nv];
    for (f, t) in shape.tris.iter().enumerate() {
        for &v in t {
            inc[v as usize].push(f);
        }
    }
    let cos_t = dmath::cos((smooth_angle_deg.max(1.0) as f64 * dmath::PI / 180.0) as f32);
    let mut out = MeshData::default();
    let mut ids: BTreeMap<(u32, [u32; 3], [u8; 4]), u32> = BTreeMap::new();
    for (f, t) in shape.tris.iter().enumerate() {
        let mut tri = [0u32; 3];
        for (dst, &tv) in tri.iter_mut().zip(t) {
            let v = tv as usize;
            let mut n = [0.0f32; 3];
            for &g in &inc[v] {
                if math3::dot(face_u[g], face_u[f]) >= cos_t {
                    n = math3::add(n, face_n[g]);
                }
            }
            let mut n = math3::normalize(n);
            if math3::length(n) < 0.5 {
                n = face_u[f];
            }
            let c8 = quantize(shape.colors[v]);
            let key = (v as u32, [n[0].to_bits(), n[1].to_bits(), n[2].to_bits()], c8);
            *dst = *ids.entry(key).or_insert_with(|| {
                out.positions.push(shape.positions[v]);
                out.normals.push(n);
                out.colors.push(c8);
                out.joints.push(joints[v]);
                out.weights.push(weights[v]);
                out.positions.len() as u32 - 1
            });
        }
        out.indices.extend_from_slice(&tri);
    }
    if !out.indices.is_empty() {
        out.parts.push(Part { material: material.into(), first_index: 0, index_count: out.indices.len() as u32 });
    }
    out
}
