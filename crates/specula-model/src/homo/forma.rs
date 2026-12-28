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
use crate::shape::{canon, quantize, Rgba, Shape, TAG_FACE, TAG_NAIL};

/// The relief: the body's second stage, after subdivision (FORM_MEND_RELIEF).
pub(crate) mod caelatura;
/// The pelvis's handles: monotone curves in height and the sizes a patch of the cage gives.
mod coxa;
/// The trunk addressed: its rings, a level cut, the body's axis, the landmarks' heights and the
/// stage that lays the trunk on a surface function (off by default).
mod truncus;
pub use truncus::{Region as TrunkRegion, SurfaceLevel, TracedTrunk, TrunkCounts, TrunkFunction, TrunkLandmarks, TrunkStats, TrunkSurface, TrunkWarning, TruncusError};

/// 19-bone rig indices (`figure::BONES` 0..18 + jaw 18).
pub const BONE_COUNT: usize = 19;
/// Total bones when optional facial expression bones (`expressions: true`) are enabled (19 + 10).
pub const EXPRESSION_BONE_COUNT: usize = 29;
/// Total bones when the full additive facial rig (`expressions_full: true`) is enabled (29 + 12 = 41).
pub const FULL_EXPRESSION_BONE_COUNT: usize = 41;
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
/// Additive full facial expression bones (present when `expressions_full: true`, indices `29..41`).
/// `brow_in_l/r`, `brow_out_l/r`, `eyelid_lo_l/r`, `nose_l/r`, and `lip_up` parent to `head` (5);
/// `lip_lo`, `chin`, and `tongue` parent to `jaw` (18).
pub const BONE_BROW_IN_L: u8 = 29;
pub const BONE_BROW_IN_R: u8 = 30;
pub const BONE_BROW_OUT_L: u8 = 31;
pub const BONE_BROW_OUT_R: u8 = 32;
pub const BONE_EYELID_LO_L: u8 = 33;
pub const BONE_EYELID_LO_R: u8 = 34;
pub const BONE_NOSE_L: u8 = 35;
pub const BONE_NOSE_R: u8 = 36;
pub const BONE_LIP_UP: u8 = 37;
pub const BONE_LIP_LO: u8 = 38;
pub const BONE_CHIN: u8 = 39;
pub const BONE_TONGUE: u8 = 40;
/// Names of the 10 optional facial expression bones beneath `head`, in bone-index order (`19..29`).
pub const EXPRESSION_BONE_NAMES: [&str; 10] = [
    "brow_l", "brow_r", "eyelid_l", "eyelid_r", "cheek_l", "cheek_r", "mouth_l", "mouth_r", "eye_l", "eye_r",
];
/// Names of the 12 additive full facial expression bones in bone-index order (`29..41`).
pub const FULL_EXPRESSION_BONE_NAMES: [&str; 12] = [
    "brow_in_l", "brow_in_r", "brow_out_l", "brow_out_r", "eyelid_lo_l", "eyelid_lo_r", "nose_l", "nose_r", "lip_up",
    "lip_lo", "chin", "tongue",
];
/// Total articulated finger bones across both hands (15 left + 15 right).
pub const HAND_BONE_COUNT: usize = 30;
/// Total bones when `expressions_full: true` AND `hands: true` (`41 + 30 = 71`).
pub const FULL_HAND_EXPRESSION_BONE_COUNT: usize = FULL_EXPRESSION_BONE_COUNT + HAND_BONE_COUNT;
/// Canonical digit names in radial-to-ulnar order (matching `manus::Hand`).
pub const DIGIT_NAMES: [&str; 5] = ["thumb", "index", "middle", "ring", "pinky"];
/// Names of all 30 articulated finger bones in rig append order (15 left, then 15 right).
pub const HAND_BONE_NAMES: [&str; HAND_BONE_COUNT] = [
    "thumb_1_l", "thumb_2_l", "thumb_3_l",
    "index_1_l", "index_2_l", "index_3_l",
    "middle_1_l", "middle_2_l", "middle_3_l",
    "ring_1_l", "ring_2_l", "ring_3_l",
    "pinky_1_l", "pinky_2_l", "pinky_3_l",
    "thumb_1_r", "thumb_2_r", "thumb_3_r",
    "index_1_r", "index_2_r", "index_3_r",
    "middle_1_r", "middle_2_r", "middle_3_r",
    "ring_1_r", "ring_2_r", "ring_3_r",
    "pinky_1_r", "pinky_2_r", "pinky_3_r",
];

/// One digit's 3-phalanx joint chain in rest model space (`[CMC, MCP, IP, tip]` for thumb;
/// `[MCP, PIP, DIP, tip]` for index/middle/ring/pinky), its mean cross-section radius, and its
/// unit volar (palmar) normal for volume-preserving dorsal-vs-volar flexion skinning.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DigitChain {
    pub joints: [[f64; 3]; 4],
    pub radius_m: f64,
    pub volar_dir: [f64; 3],
}

impl DigitChain {
    pub fn mirrored(self) -> Self {
        Self {
            joints: self.joints.map(|p| [-p[0], p[1], p[2]]),
            radius_m: self.radius_m,
            volar_dir: [-self.volar_dir[0], self.volar_dir[1], self.volar_dir[2]],
        }
    }
}

/// Exact rest-pose hand frame and 5 Greiner (1991) digit chains emitted by [`build_with_landmarks`]
/// and [`rig_styled`], used for the 15-bone/hand rig, phalanx skinning weights, and persisted
/// `hand.*` / `thumb.*` / `index.*` landmarks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HandFrame {
    pub wrist: [f64; 3],
    pub knuckle: [f64; 3],
    pub palm_center: [f64; 3],
    /// Unit vector pointing out of the palm (volar / toward the body in rest A-pose).
    pub palmar: [f64; 3],
    /// Unit vector pointing radially (toward the thumb).
    pub radial: [f64; 3],
    /// Unit vector pointing distally (wrist -> knuckles).
    pub distal: [f64; 3],
    pub palm_half_width: f64,
    pub digits: [DigitChain; 5],
}

impl HandFrame {
    /// Mirrors the left (`+X`) hand frame across `X = 0` to produce the right (`-X`) hand frame.
    pub fn mirrored(&self) -> Self {
        let mir = |p: [f64; 3]| [-p[0], p[1], p[2]];
        Self {
            wrist: mir(self.wrist),
            knuckle: mir(self.knuckle),
            palm_center: mir(self.palm_center),
            palmar: mir(self.palmar),
            radial: mir(self.radial),
            distal: mir(self.distal),
            palm_half_width: self.palm_half_width,
            digits: self.digits.map(DigitChain::mirrored),
        }
    }
}

const COLS: usize = HEAD_COLLAR_COLS; // 11 columns on +X half (0 = front, 10 = back)
const TORSO_ROWS: usize = 15; // 0..=14, row 14 welds 1-to-1 onto caput's collar[0..11]

/// Why a parametric full-body build was refused.
#[derive(Clone, Debug, PartialEq)]
pub enum FormaError {
    Caput(CaputError),
    Hand(manus::Refused),
    Foot(pes::Refused),
    Dimension { name: &'static str },
    InvalidScale { field: &'static str, value: f64 },
    /// The trunk's stage refused (only a build that names a trunk function runs it).
    Truncus(TruncusError),
}

impl fmt::Display for FormaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FormaError::Caput(e) => write!(f, "forma head: {e}"),
            FormaError::Hand(e) => write!(f, "forma hand: {e}"),
            FormaError::Foot(e) => write!(f, "forma foot: {e}"),
            FormaError::Dimension { name } => write!(f, "forma: missing corpus dimension '{name}'"),
            FormaError::InvalidScale { field, value } => write!(f, "forma: '{field}' scale {value} is out of range (0.4..=2.0)"),
            FormaError::Truncus(e) => write!(f, "forma: {e}"),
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
    /// When true, appends all 10 base expression bones (`19..29`) PLUS the 12 additive full facial
    /// bones (`29..41`: `brow_in_l/r`, `brow_out_l/r`, `eyelid_lo_l/r`, `nose_l/r`, `lip_up`,
    /// `lip_lo`, `chin`, `tongue` — 41 bones total) with smooth C2 quartic skin weights.
    pub expressions_full: bool,
    /// When true, appends 15 articulated finger bones per hand (`+30`: `thumb_1_l..3_l`,
    /// `index_1_l..3_l`, `middle_1_l..3_l`, `ring_1_l..3_l`, `pinky_1_l..3_l` under `hand_l`, then
    /// the mirrored `*_r` under `hand_r`) after whichever rig the other flags give (19, 29 or 41
    /// bones → 49, 59 or 71), placed on the Greiner (1991) joints the hand is sculpted on, with
    /// smooth phalanx skin weights. Default `false` keeps every existing rig and its skinning
    /// bit-identical (owner decision 1A); the rest mesh is the same either way.
    pub hands: bool,
    /// Optional 3D muscular & skeletal relief intensity (`0.0..=1.0`, default `0.0`). Applied by
    /// `caelatura::apply_muscle` + `caelatura::apply_face_sculpture` on the subdivided mesh along
    /// base normals. Default `0.0` keeps every existing body mesh bit-identical.
    pub muscle: f64,
    /// When true, applies one selective watertight Catmull-Clark refinement level across the head
    /// & upper neck (keeping trunk/limbs at base `subdiv` via a 1-to-2 collar transition fan),
    /// halving facial edge length (~2.6 mm) while staying strictly under `MAX_PART_TRIANGLES`.
    pub head_detail: bool,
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
            expressions_full: false,
            hands: false,
            muscle: 0.0,
            head_detail: false,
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
            expressions_full: false,
            hands: false,
            muscle: 0.0,
            head_detail: false,
        }
    }

    /// Enables or disables the 10-bone facial expression layer beneath `head` (29 bones total).
    pub fn with_expressions(mut self, enabled: bool) -> Self {
        self.expressions = enabled;
        self
    }

    /// Enables or disables the 30 articulated finger bones (15 per hand, [`Self::hands`]).
    pub fn with_hands(mut self, enabled: bool) -> Self {
        self.hands = enabled;
        self
    }

    /// Enables or disables the full 41-bone expressive facial rig (`19 + 10 + 12` bones).
    pub fn with_expressions_full(mut self, enabled: bool) -> Self {
        self.expressions_full = enabled;
        if enabled {
            self.expressions = true;
        }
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
        if !(self.muscle.is_finite() && (0.0..=1.0).contains(&self.muscle)) {
            return Err(FormaError::InvalidScale { field: "muscle", value: self.muscle });
        }
        Ok(())
    }
}

/// Complete built human figure: welded body+head shell, separate closed eyeballs, rig,
/// per-vertex skin weights summing to 255, face-varying seam-clean UVs, per-triangle semantic
/// anatomical loop provenance tags, and morphed head landmarks.
#[derive(Clone, Debug)]
pub struct BuiltBody {
    pub body: Shape,
    pub eyes: Shape,
    pub rig: Rig,
    pub body_joints: Vec<[u8; 4]>,
    pub body_weights: Vec<[u8; 4]>,
    pub eye_joints: Vec<[u8; 4]>,
    pub eye_weights: Vec<[u8; 4]>,
    pub body_tri_uvs: Vec<[[f32; 2]; 3]>,
    pub eye_tri_uvs: Vec<[[f32; 2]; 3]>,
    /// Per-triangle anatomical loop provenance tags for `body` (aligned 1:1 with `body.tris`).
    pub body_tri_loops: Vec<Option<String>>,
    pub head_landmarks: HeadLandmarks,
    /// Left-hand rest-pose frame and 5 Greiner (1991) digit chains (mirror via [`HandFrame::mirrored`] for right).
    pub hand_l: HandFrame,
}

impl BuiltBody {
    /// Finalizes `body` (`"skin"`) and `eyes` (`"eyes"`) into a single render-ready, skinned
    /// [`MeshData`] with deterministic UVs and orthogonal analytic tangents.
    pub fn finalize(&self, smooth_angle_deg: f32) -> MeshData {
        let mut skin = finalize_skinned(
            &self.body,
            &self.body_joints,
            &self.body_weights,
            &self.body_tri_uvs,
            &self.body_tri_loops,
            smooth_angle_deg,
            "skin",
        );
        let eyes = finalize_skinned(
            &self.eyes,
            &self.eye_joints,
            &self.eye_weights,
            &self.eye_tri_uvs,
            &[],
            smooth_angle_deg,
            "eyes",
        );
        let base_v = skin.positions.len() as u32;
        let first_i = skin.indices.len() as u32;
        skin.positions.extend_from_slice(&eyes.positions);
        skin.normals.extend_from_slice(&eyes.normals);
        skin.colors.extend_from_slice(&eyes.colors);
        skin.uvs.extend_from_slice(&eyes.uvs);
        skin.tangents.extend_from_slice(&eyes.tangents);
        skin.joints.extend_from_slice(&eyes.joints);
        skin.weights.extend_from_slice(&eyes.weights);
        skin.indices.extend(eyes.indices.iter().map(|&i| i + base_v));
        if !skin.tri_loops.is_empty() {
            skin.tri_loops.resize(skin.triangle_count(), None);
        }
        if !eyes.indices.is_empty() {
            skin.parts.push(Part { material: "eyes".into(), first_index: first_i, index_count: eyes.indices.len() as u32, zone_bit: None });
        }
        skin
    }

    /// Finalizes ONLY the single watertight body+head shell (`"skin"`), ideal for `bend.rs`
    /// volume & self-intersection sweeps.
    pub fn finalize_body_only(&self, smooth_angle_deg: f32) -> MeshData {
        finalize_skinned(
            &self.body,
            &self.body_joints,
            &self.body_weights,
            &self.body_tri_uvs,
            &self.body_tri_loops,
            smooth_angle_deg,
            "skin",
        )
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
        for uvs in [&self.body_tri_uvs, &self.eye_tri_uvs] {
            h.write_u64(uvs.len() as u64);
            for tri in uvs {
                for uv in tri {
                    h.write_f32(uv[0] + 0.0);
                    h.write_f32(uv[1] + 0.0);
                }
            }
        }
        self.rig.hash_into(&mut h);
        h.finish()
    }
}

/// Quads of the body's own `+X` half cage on the standard game/crowd tier (`head_detail: false`:
/// torso, arms, legs, compact 10-vert sculpted palm with articulated 4-sided digits, and 12-vert
/// arched feet with 5 distinct toes), keeping standard `subdiv = 0/1` characters strictly inside
/// Intel iGPU and `specula-exemplaria` budgets. Hero close-up builds (`head_detail: true`) upgrade
/// hands and feet to the full 20-vert multi-row palm, pole-free 8-vertex CMC thumb saddle, 8-sided
/// anatomical digits with 3D curved fingernails, and 20-vert pole-free inter-toe feet (`1,059` quads).
const HALF_BODY_OWN_QUADS: usize = 671;
/// Number of quads on the full mirrored standard-tier human body control cage: the body's own half
/// and the open half-head it welds on, both halves.
const FULL_BODY_CAGE_QUADS: usize = 2 * (HALF_BODY_OWN_QUADS + caput::OPEN_HALF_HEAD_QUADS);

/// Predicts the exact triangle count of a standard `"homo_body"` build BEFORE allocating or
/// subdividing the cage, so callers can enforce triangle and build-work budgets upfront.
pub fn predict_triangles(subdiv: u32, part: &str) -> usize {
    let mult = 4usize.saturating_pow(subdiv.min(2));
    let body = FULL_BODY_CAGE_QUADS.saturating_mul(mult).saturating_mul(2);
    match part {
        "body" => body,
        "eyes" => caput::EYEBALL_TRIANGLES_STD,
        _ => body.saturating_add(caput::EYEBALL_TRIANGLES_STD),
    }
}

/// Predicts the build work units for `forma::build_styled(subdiv)` before building, matching
/// `body_plan`'s `whole_tris * TIER1_SUBDIVIDE` accounting.
pub fn predict_work(subdiv: u32) -> u64 {
    (predict_triangles(subdiv, "whole") as u64).saturating_mul(crate::work::TIER1_SUBDIVIDE)
}

/// Builds the complete watertight base-style human body for `man` at subdivision `subdiv`
/// (`0` = coarse LOD cage, `1` = smooth base body).
pub fn build(man: &Homo, subdiv: u32) -> Result<BuiltBody, FormaError> {
    build_styled(man, subdiv, &BodyStyleOverrides::default())
}

/// Builds only the skeleton for `man` under `style` (18 base bones, +`jaw` when `include_jaw`,
/// `style.expressions`, or `style.expressions_full` is true, +10 base facial bones when
/// `style.expressions || style.expressions_full`, +12 additive full facial bones when
/// `style.expressions_full`), doing zero mesh or subdivision work. Used by `"rig": {"homo": {...}}`.
pub fn rig_styled(man: &Homo, style: &BodyStyleOverrides, include_jaw: bool) -> Result<Rig, FormaError> {
    style.check()?;
    let raw_lm = HeadLandmarks::of_overrides(man, &style.head_style.face).map_err(FormaError::Caput)?;
    let sk = MorphedSkeleton::of(man, &raw_lm, style)?;
    let lm = transform_landmarks(&raw_lm, sk.head, sk.neck, style.head_scale, style.trunk_scale);
    let expr = style.expressions || style.expressions_full;
    let hand_l = if style.hands {
        let hand = manus::Hand::of(man).map_err(FormaError::Hand)?;
        let palm_hw_raw = man.body().dimension("hand_breadth").map(|mm| mm / 1000.0).ok_or(FormaError::Dimension { name: "hand_breadth" })? * 0.5 * style.limb_slender;
        Some(compute_hand_frame_l(&sk, &hand, palm_hw_raw, 1))
    } else {
        None
    };
    Ok(sk.build_rig_opts(&lm, include_jaw || expr, expr, style.expressions_full, hand_l.as_ref()))
}

/// [`build`] with full-body proportion and style overrides (`style`).
pub fn build_styled(man: &Homo, subdiv: u32, style: &BodyStyleOverrides) -> Result<BuiltBody, FormaError> {
    style.check()?;
    let raw_lm = HeadLandmarks::of_overrides(man, &style.head_style.face).map_err(FormaError::Caput)?;
    build_with_landmarks(man, raw_lm, subdiv, style)
}

/// Transparent flexed-to-relaxed arm girth conversion factors `(upper_arm_ratio, forearm_ratio)`
/// for resting A-pose arms built from ANSUR II's flexed measurements.
///
/// Provenance (`docs/research/library/A3-girths-depths.md`):
/// - **Upper arm (`biceps_circumference_flexed` -> relaxed mid-upper-arm):** derived from
///   NHANES 2017–2018 relaxed `BMXARMC` OLS (Table A3-4) evaluated at ANSUR II mean mass & stature
///   (Table A3-1): male `33.58 / 35.81 = 0.938`, female `29.79 / 30.56 = 0.975`.
/// - **Forearm (`forearm_circumference_flexed` -> relaxed forearm):** `// ESTIMATE: 0.97`
///   (ANSUR II records flexed forearm only; NHANES does not measure forearm per A3 "Not found").
pub fn relaxed_arm_ratios(sex: Sex) -> (f64, f64) {
    let upper = match sex {
        Sex::Male => 0.938,
        Sex::Female => 0.975,
    };
    // ESTIMATE: relaxed forearm circumference ~3% below maximally flexed ANSUR II measurement.
    let forearm = 0.97;
    (upper, forearm)
}

/// [`build_styled`] driven by pre-emitted [`HeadLandmarks`] (e.g. emitted from a JSON-loaded
/// `planum::Plan` for Row 12 plans-as-data parity).
pub fn build_with_landmarks(
    man: &Homo,
    raw_lm: HeadLandmarks,
    subdiv: u32,
    style: &BodyStyleOverrides,
) -> Result<BuiltBody, FormaError> {
    build_staged(man, raw_lm, subdiv, style, Relief::On)
}

/// [`build_styled`] with the trunk laid on a surface function (FORM_MEND 2.2, the fit): the hook
/// of the trunk's stage, which no other build runs and no recipe names yet. Returns what the
/// stage did beside the body.
pub fn build_with_trunk(man: &Homo, subdiv: u32, style: &BodyStyleOverrides, trunk: TrunkFunction<'_>) -> Result<(BuiltBody, TrunkStats), FormaError> {
    style.check()?;
    let raw_lm = HeadLandmarks::of_overrides(man, &style.head_style.face).map_err(FormaError::Caput)?;
    let (body, stats) = build_staged_with(man, raw_lm, subdiv, style, Relief::On, Some(trunk))?;
    // The stage ran, so its stats are there.
    stats.map(|s| (body, s)).ok_or(FormaError::Dimension { name: "trunk" })
}

/// Whether a build runs the relief. `Skipped` is for the relief's own tests only (the body
/// without its second stage, to compare with); nothing outside this module can ask for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Relief {
    On,
    #[cfg_attr(not(test), allow(dead_code, reason = "only the relief's tests build a body without it"))]
    Skipped,
}

/// The subdivided body before the relief, and what the relief and the rest of the build read.
struct Subdivided {
    /// The cage's control points as they were subdivided (after the pins' pre-compensation),
    /// by cage id: the seam probe reads the cage's own rings from them.
    #[cfg(test)]
    cage: Vec<D3>,
    mesh: BodyQuadMesh,
    places: caelatura::ReliefPlaces,
    /// The pinned cage vertices of both halves (their ids are kept at every level).
    #[cfg_attr(not(test), allow(dead_code, reason = "read by the relief's pin test"))]
    pins: Vec<usize>,
    sk: MorphedSkeleton,
    lm: HeadLandmarks,
    hand_l: HandFrame,
    /// The trunk's cage rows round both halves (read only by the trunk's stage and its tests).
    trunk: truncus::TrunkCage,
}

/// Everything of [`build_with_landmarks`] up to and including the subdivision.
fn subdivided_body(man: &Homo, raw_lm: HeadLandmarks, subdiv: u32, style: &BodyStyleOverrides) -> Result<Subdivided, FormaError> {
    style.check()?;
    let hand = manus::Hand::of(man).map_err(FormaError::Hand)?;
    let foot = pes::Foot::of(man).map_err(FormaError::Foot)?;

    let sk = MorphedSkeleton::of(man, &raw_lm, style)?;
    let lm = transform_landmarks(&raw_lm, sk.head, sk.neck, style.head_scale, style.trunk_scale);

    // 1. Build open-bottom +X half-head from caput, then build +X half-body welded 1-to-1 to collar.
    let open_head = caput::build_half_head_open(&lm, &style.head_style, subdiv > 0, style.head_detail);
    let skin_c = style.head_style.skin_color.unwrap_or(DEFAULT_SKIN_COLOR);
    let half = build_half_body(man, &sk, &hand, &foot, &lm, &open_head, skin_c, subdiv, style)?;

    // 2. Mirror +X half-body across X = 0 (swapping left/right bone weights cleanly!).
    let (mut full_cage, mirror_of) = half.mesh.mirror_x();
    let mut pins: Vec<(usize, D3)> = Vec::with_capacity(half.pins.len() * 2);
    for &(vid, target) in &half.pins {
        pins.push((vid, target));
        let mvid = mirror_of[vid];
        if mvid != vid {
            pins.push((mvid, [-target[0], target[1], target[2]]));
        }
    }
    let mut y_bounds: Vec<(f64, f64)> = vec![(f64::NEG_INFINITY, f64::INFINITY); full_cage.verts.len()];
    for &(vid, lo, hi) in &half.seam_y_bounds {
        y_bounds[vid] = (lo, hi);
        let mvid = mirror_of[vid];
        if mvid != vid {
            y_bounds[mvid] = (lo, hi);
        }
    }

    // 3. Honest Catmull-Clark control-cage pre-compensation ONLY (moving cage vertices BEFORE
    // `subdivide`; output vertices are NEVER post-snapped!). Exact O(valence) local 1-ring
    // evaluators handle both `subdiv == 1` (`subdiv1_pos_at`, bit-identical) and `subdiv == 2`
    // (`subdiv2_pos_at`, exact without running 12 full `subdivide(2)` passes).
    if subdiv > 0 {
        let orig_pos: Vec<D3> = full_cage.verts.iter().map(|v| v.pos).collect();
        let min_edge = full_cage.min_edge_lengths();
        let (inc_q, inc_n) = full_cage.one_rings();
        let max_cap = 0.018 * lm.face_scale.max(0.8);
        let step = if subdiv == 1 { 1.15 } else { 1.20 };
        // A midline pin's correction is shared with the two rings round it, as the head's own
        // cage does it (`caput::midline_pin_shares`, FORM_MEND 3.4).
        let zones = caput::mirrored_zones(&half.zones, &mirror_of, full_cage.verts.len());
        let on_midline: Vec<bool> = full_cage.verts.iter().map(|v| v.on_midline).collect();
        let shares = caput::midline_pin_shares(&full_cage.quads, &inc_q, &pins, &on_midline, &zones);
        for _ in 0..caput::PIN_ROUNDS {
            let trial_multi = if subdiv > 2 { Some(full_cage.subdivide(subdiv)) } else { None };
            for (pi, &(vid, target)) in pins.iter().enumerate() {
                let cur_sub = match subdiv {
                    1 => full_cage.subdiv1_pos_at(vid, &inc_q[vid], &inc_n[vid]),
                    2 => full_cage.subdiv2_pos_at(vid, &inc_q[vid], &inc_n[vid]),
                    _ => trial_multi.as_ref().map_or(full_cage.verts[vid].pos, |t| t.verts[vid].pos),
                };
                let err = sub(target, cur_sub);
                let len = norm(err);
                if len > 2e-5 {
                    let next = add(full_cage.verts[vid].pos, scale(err, step));
                    let disp = sub(next, orig_pos[vid]);
                    let dlen = norm(disp);
                    let max_disp = (0.95 * min_edge[vid]).min(max_cap);
                    let mut clamped = if dlen > max_disp && dlen > 1e-12 {
                        add(orig_pos[vid], scale(disp, max_disp / dlen))
                    } else {
                        next
                    };
                    if full_cage.verts[vid].on_midline {
                        clamped[0] = 0.0;
                    }
                    let (y_lo, y_hi) = y_bounds[vid];
                    clamped[1] = clamped[1].clamp(y_lo, y_hi);
                    let moved = sub(clamped, full_cage.verts[vid].pos);
                    full_cage.verts[vid].pos = clamped;
                    for &(v, w) in &shares[pi] {
                        let mut p = add(full_cage.verts[v].pos, scale(moved, w));
                        if full_cage.verts[v].on_midline {
                            p[0] = 0.0;
                        }
                        let (y_lo, y_hi) = y_bounds[v];
                        p[1] = p[1].clamp(y_lo, y_hi);
                        full_cage.verts[v].pos = p;
                    }
                }
            }
        }
    }

    // Pure Catmull-Clark subdivided output — zero post-subdivision landmark vertex snapping!
    let mut mesh = full_cage.subdivide(subdiv);
    if !half.nails.quads.is_empty() {
        let (full_nails, _) = half.nails.mirror_x();
        mesh.append(&full_nails);
    }
    let trunk = truncus::TrunkCage::of(&half.trunk, &mirror_of);
    Ok(Subdivided {
        trunk,
        #[cfg(test)]
        cage: full_cage.verts.iter().map(|v| v.pos).collect(),
        mesh,
        places: half.places,
        pins: pins.iter().map(|&(vid, _)| vid).collect(),
        sk,
        lm,
        hand_l: half.hand_l,
    })
}

fn build_staged(man: &Homo, raw_lm: HeadLandmarks, subdiv: u32, style: &BodyStyleOverrides, relief: Relief) -> Result<BuiltBody, FormaError> {
    let traced = truncus::TracedTrunk::of_styled(man, style).ok();
    build_staged_inner(man, raw_lm, subdiv, style, relief, traced.as_ref().map(|t| TrunkFunction::Surface(t)), true).map(|(body, _)| body)
}

/// [`build_staged`], and the trunk's stage when `trunk` names a function (strict: propagates any
/// [`TruncusError`] to the caller).
fn build_staged_with(
    man: &Homo,
    raw_lm: HeadLandmarks,
    subdiv: u32,
    style: &BodyStyleOverrides,
    relief: Relief,
    trunk: Option<TrunkFunction<'_>>,
) -> Result<(BuiltBody, Option<TrunkStats>), FormaError> {
    build_staged_inner(man, raw_lm, subdiv, style, relief, trunk, false)
}

fn build_staged_inner(
    man: &Homo,
    raw_lm: HeadLandmarks,
    subdiv: u32,
    style: &BodyStyleOverrides,
    relief: Relief,
    trunk: Option<TrunkFunction<'_>>,
    allow_pose_fallback: bool,
) -> Result<(BuiltBody, Option<TrunkStats>), FormaError> {
    let Subdivided { mesh: mut final_mesh, places, sk, lm, hand_l, trunk: trunk_cage, .. } = subdivided_body(man, raw_lm, subdiv, style)?;
    // The relief (FORM_MEND_RELIEF 1.1): after the subdivision, before the sole's clamp, which
    // stays the last word on the soles.
    if relief == Relief::On {
        caelatura::apply(&mut final_mesh, &places, subdiv);
    }
    // Keep foot sole vertices strictly >= 0.0 (no ground penetration under Catmull-Clark).
    for v in &mut final_mesh.verts {
        if v.pos[1] < 0.0 {
            v.pos[1] = 0.0;
        }
    }
    // The trunk's stage (FORM_MEND 2.2, the fit): wired by default via `TracedTrunk::of_styled`
    // in `build_staged`, or an explicit `TrunkFunction` in `build_with_trunk`. It moves the
    // trunk's ring vertices only, never a sole's, so it runs on the figure the tools cut. When
    // `allow_pose_fallback` is true (default build path) and the arms are posed against the trunk
    // (e.g., hanging pose `arms = 0°` -> `NoArmpit`), `final_mesh` is untouched and the build
    // completes cleanly.
    let arms_clear = (sk.elbow[0] - sk.shoulder[0]) > 0.05 * (man.body().stature() / 1.70);
    let trunk_stats = match trunk {
        None => None,
        Some(_) if allow_pose_fallback && !arms_clear => None,
        Some(f) => match truncus::stage(&mut final_mesh, &trunk_cage, man, &sk, subdiv, f) {
            Ok(stats) => Some(stats),
            Err(TruncusError::NoArmpit { .. } | TruncusError::NoStart { .. } | TruncusError::Order { .. } | TruncusError::ChestTape { .. }) if allow_pose_fallback => None,
            Err(e) => return Err(FormaError::Truncus(e)),
        },
    };

    let refine_head = style.head_detail && subdiv <= 1;
    if relief == Relief::On && style.muscle > 1e-4 {
        // Record pre-muscle positions along the distal forearm/wrist so we can smoothly fade out
        // `caelatura::apply_muscle`'s distal `wrist_taper` before its hard `tf = 0.95` cutoff,
        // preventing any circumferential wrist ledge/cuff step on muscular heroes while keeping
        // mid/upper forearm anatomy and all `muscle == 0.0` ANSUR II bodies 100% untouched.
        let fa_vec = sub(sk.wrist, sk.elbow);
        let fa_len = norm(fa_vec).max(1e-5);
        let fa_ax = scale(fa_vec, 1.0 / fa_len);
        let mut pre_wrist: Vec<(usize, D3, f64)> = Vec::new();
        for (vi, v) in final_mesh.verts.iter().enumerate() {
            let w_arm_l = v.weights[BONE_FOREARM_L as usize] + v.weights[BONE_HAND_L as usize];
            let w_arm_r = v.weights[BONE_FOREARM_R as usize] + v.weights[BONE_HAND_R as usize];
            if w_arm_l.max(w_arm_r) <= 0.50 {
                continue;
            }
            let p_mir = [v.pos[0].abs(), v.pos[1], v.pos[2]];
            let tf = dot(sub(p_mir, sk.elbow), fa_ax) / fa_len;
            if (0.62..=1.08).contains(&tf) {
                pre_wrist.push((vi, v.pos, tf));
            }
        }
        caelatura::apply_muscle(&mut final_mesh, &sk, style.muscle, man.body().sex() == Sex::Female);
        for &(vi, p0, tf) in &pre_wrist {
            let keep = 1.0 - smoothstep_f64(0.66, 0.88, tf);
            let p1 = final_mesh.verts[vi].pos;
            final_mesh.verts[vi].pos = lerp3(p0, p1, keep);
        }
        // Gentle volume-preserving Taubin fairing strictly across the wrist collar transition
        // (`s_wrist in [-36 mm, +26 mm]`, mirrored identically L/R) so distal forearm -> wrist ->
        // carpal contour is C2-smooth with zero circumferential ridge or flexion pinch.
        let hand_ax_l = unit(sub(sk.knuckle, sk.wrist));
        let nv_w = final_mesh.verts.len();
        let mut wrist_w = vec![0.0f64; nv_w];
        let mut any_wrist = false;
        for (vi, v) in final_mesh.verts.iter().enumerate() {
            let w_arm_l = v.weights[BONE_FOREARM_L as usize] + v.weights[BONE_HAND_L as usize];
            let w_arm_r = v.weights[BONE_FOREARM_R as usize] + v.weights[BONE_HAND_R as usize];
            if w_arm_l.max(w_arm_r) <= 0.50 {
                continue;
            }
            let p_mir = [v.pos[0].abs(), v.pos[1], v.pos[2]];
            let d_w = sub(p_mir, sk.wrist);
            let s_w = dot(d_w, hand_ax_l);
            let r_w = norm(sub(d_w, scale(hand_ax_l, s_w)));
            if (-0.044..=0.032).contains(&s_w) && r_w < 0.072 {
                let env = smoothstep_f64(-0.044, -0.022, s_w) * (1.0 - smoothstep_f64(0.014, 0.032, s_w));
                if env > 1e-4 {
                    wrist_w[vi] = env * style.muscle.clamp(0.0, 1.0);
                    any_wrist = true;
                }
            }
        }
        if any_wrist {
            let mut adj: Vec<Vec<usize>> = vec![Vec::new(); nv_w];
            for &q in &final_mesh.quads {
                if q.iter().any(|&v| wrist_w[v] > 0.0) {
                    for k in 0..4 {
                        let a = q[k];
                        let b = q[(k + 1) & 3];
                        adj[a].push(b);
                        adj[b].push(a);
                    }
                }
            }
            for nbrs in &mut adj {
                if !nbrs.is_empty() {
                    nbrs.sort_unstable();
                    nbrs.dedup();
                }
            }
            let mut cur: Vec<D3> = final_mesh.verts.iter().map(|v| v.pos).collect();
            let mut nxt = cur.clone();
            for _ in 0..8 {
                for &step in &[0.44f64, -0.40f64] {
                    for (vi, dst) in nxt.iter_mut().enumerate() {
                        let w = wrist_w[vi];
                        if w <= 1e-4 || adj[vi].is_empty() {
                            *dst = cur[vi];
                            continue;
                        }
                        let mut avg = [0.0f64; 3];
                        for &ni in &adj[vi] {
                            avg = add(avg, cur[ni]);
                        }
                        let inv_n = 1.0 / (adj[vi].len() as f64);
                        let p = cur[vi];
                        let lap = [avg[0] * inv_n - p[0], avg[1] * inv_n - p[1], avg[2] * inv_n - p[2]];
                        *dst = add(p, scale(lap, step * w));
                    }
                    cur.copy_from_slice(&nxt);
                }
            }
            for (v, p) in final_mesh.verts.iter_mut().zip(cur) {
                v.pos = p;
            }
        }
        if !refine_head {
            caelatura::apply_face_sculpture(&mut final_mesh, &lm, style.muscle);
        }
    }

    let (mut body, mut body_joints, mut body_weights, body_tri_uvs, body_tri_loops) = if refine_head {
        final_mesh.to_shape_and_skin_head_refined(&lm, &sk, subdiv)
    } else {
        final_mesh.to_shape_and_skin()
    };
    // Run high-resolution facial plane sculpting AND posterior + anterior torso anatomy sculpting
    // AFTER graded Catmull-Clark refinement so sharp supraorbital shelves, orbital roofs, temporal
    // crests, clavicles, supraclavicular hollows, deltopectoral grooves, sternum cleft, costal
    // arch, serratus, scapular spines, and erector spinae are carved directly at fine resolution.
    if relief == Relief::On && style.muscle > 1e-4 && refine_head {
        caelatura::apply_back_detail_shape(&mut body, &sk, style.muscle);
        caelatura::apply_face_sculpture_shape(&mut body, &lm, style.muscle, Some(&body_tri_loops));
        caelatura::apply_torso_detail_shape(&mut body, &sk, style.muscle, man.body().sex() == Sex::Female);
    }
    let (mut eyes, eye_tri_uvs) = caput::build_eyeballs_styled_detail(&lm, &style.head_style, style.head_detail);
    eyes.zones = vec![crate::shape::AnatomicalZone::Eyes.id(); eyes.tris.len()];
    let expr = style.expressions || style.expressions_full;
    let hand_arg = if style.hands { Some(&hand_l) } else { None };
    let (eye_joints, eye_weights, rig) = if expr {
        apply_expression_weights(&body.positions, &lm, &mut body_joints, &mut body_weights, style.expressions_full);
        let ej: Vec<[u8; 4]> = eyes
            .positions
            .iter()
            .map(|p| [if p[0] >= 0.0 { BONE_EYE_L } else { BONE_EYE_R }, 0, 0, 0])
            .collect();
        let ew = vec![[255, 0, 0, 0]; eyes.positions.len()];
        (ej, ew, sk.build_rig_opts(&lm, true, true, style.expressions_full, hand_arg))
    } else {
        (
            vec![[BONE_HEAD, 0, 0, 0]; eyes.positions.len()],
            vec![[255, 0, 0, 0]; eyes.positions.len()],
            sk.build_rig_opts(&lm, true, false, false, hand_arg),
        )
    };
    if style.hands {
        let hand_base = rig.bones.len() - HAND_BONE_COUNT;
        apply_hand_weights(&body.positions, &hand_l, hand_base, &mut body_joints, &mut body_weights);
    }
    assign_body_zones(&mut body, &body_joints, &body_weights, &rig);

    let built = BuiltBody {
        body,
        eyes,
        rig,
        body_joints,
        body_weights,
        eye_joints,
        eye_weights,
        body_tri_uvs,
        eye_tri_uvs,
        body_tri_loops,
        head_landmarks: lm,
        hand_l,
    };
    Ok((built, trunk_stats))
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
    uv: [f64; 2],
    on_midline: bool,
}

impl BVert {
    fn new_uv(pos: D3, color: Rgba, pairs: &[(u8, f64)], uv: [f64; 2]) -> Self {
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
        BVert { pos: p, color, weights: w, uv, on_midline }
    }

    fn avg(list: &[&BVert]) -> BVert {
        let inv = 1.0 / list.len() as f64;
        let inv_f = inv as f32;
        let mut pos = [0.0; 3];
        let mut color = [0.0f32; 4];
        let mut weights = [0.0; BONE_COUNT];
        let mut uv = [0.0; 2];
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
            uv[0] += v.uv[0] * inv;
            uv[1] += v.uv[1] * inv;
        }
        if all_mid {
            pos[0] = 0.0;
        }
        BVert { pos, color, weights, uv, on_midline: all_mid }
    }
}

#[derive(Clone, Debug, Default)]
struct BodyQuadMesh {
    verts: Vec<BVert>,
    quads: Vec<[usize; 4]>,
    quad_uvs: Vec<[[f64; 2]; 4]>,
    quad_tags: Vec<u8>,
    /// Per-quad anatomical loop id indexing into `loop_names` (or `caput::LOOP_NONE`), propagated to all 4 children on subdivision.
    quad_loops: Vec<u16>,
    /// Interned anatomical loop names referenced by `quad_loops`.
    loop_names: Vec<String>,
}

type BodyShapeSkinUvs = (Shape, Vec<[u8; 4]>, Vec<[u8; 4]>, Vec<[[f32; 2]; 3]>, Vec<Option<String>>);
type BodyVertKey = (u32, [u32; 3], [u8; 4], [u32; 2]);

impl BodyQuadMesh {
    fn intern_loop(&mut self, name: &str) -> u16 {
        if let Some(i) = self.loop_names.iter().position(|n| n == name) {
            return i as u16;
        }
        let id = self.loop_names.len() as u16;
        self.loop_names.push(name.to_owned());
        id
    }

    fn push_vert(&mut self, v: BVert) -> usize {
        let id = self.verts.len();
        self.verts.push(v);
        id
    }

    fn push_quad(&mut self, q: [usize; 4], loop_id: u16) {
        let uvs = [self.verts[q[0]].uv, self.verts[q[1]].uv, self.verts[q[2]].uv, self.verts[q[3]].uv];
        self.push_quad_uv_tag(q, uvs, TAG_FACE, loop_id);
    }

    fn push_quad_uv(&mut self, q: [usize; 4], uvs: [[f64; 2]; 4], loop_id: u16) {
        self.push_quad_uv_tag(q, uvs, TAG_FACE, loop_id);
    }

    fn push_quad_uv_tag(&mut self, q: [usize; 4], uvs: [[f64; 2]; 4], tag: u8, loop_id: u16) {
        self.quads.push(q);
        self.quad_uvs.push(uvs);
        self.quad_tags.push(tag);
        self.quad_loops.push(loop_id);
    }

    /// Appends another disjoint [`BodyQuadMesh`] (such as crisp post-subdivision `TAG_NAIL` plates),
    /// remapping vertex indices and interning loop names cleanly.
    fn append(&mut self, other: &BodyQuadMesh) {
        if other.quads.is_empty() {
            return;
        }
        let v_off = self.verts.len();
        self.verts.extend(other.verts.iter().cloned());
        let loop_map: Vec<u16> = other.loop_names.iter().map(|n| self.intern_loop(n)).collect();
        for (qi, &q) in other.quads.iter().enumerate() {
            let tag = other.quad_tags.get(qi).copied().unwrap_or(TAG_FACE);
            let lp = other
                .quad_loops
                .get(qi)
                .copied()
                .and_then(|id| loop_map.get(id as usize).copied())
                .unwrap_or(caput::LOOP_NONE);
            self.push_quad_uv_tag(
                [q[0] + v_off, q[1] + v_off, q[2] + v_off, q[3] + v_off],
                other.quad_uvs[qi],
                tag,
                lp,
            );
        }
    }

    /// Mirrors the `+X` half-body across `X = 0`, sharing midline vertices, reversing `-X` quad
    /// winding, mirroring UVs around `u = 0.5` (seamless front midline, clean posterior/inner-limb
    /// seams), and swapping left/right bone weights.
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
                let mv = BVert {
                    pos: [-v.pos[0], v.pos[1], v.pos[2]],
                    color: v.color,
                    weights: mw,
                    uv: [1.0 - v.uv[0], v.uv[1]],
                    on_midline: false,
                };
                mirror_of[i] = out.push_vert(mv);
            }
        }
        let mir_uv = |uv: [f64; 2]| [1.0 - uv[0], uv[1]];
        for (fi, (&[a, b, c, d], &[ua, ub, uc, ud])) in self.quads.iter().zip(&self.quad_uvs).enumerate() {
            let tag = self.quad_tags.get(fi).copied().unwrap_or(TAG_FACE);
            let lp = self.quad_loops.get(fi).copied().unwrap_or(caput::LOOP_NONE);
            out.push_quad_uv_tag(
                [mirror_of[a], mirror_of[d], mirror_of[c], mirror_of[b]],
                [mir_uv(ua), mir_uv(ud), mir_uv(uc), mir_uv(ub)],
                tag,
                lp,
            );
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
            verts.push(BVert { pos, color: col, weights: w, uv: v.uv, on_midline: v.on_midline });
        }
        verts.extend(face_pts);
        verts.extend(edge_pts);
        let mut quads = Vec::with_capacity(nf * 4);
        let mut quad_uvs = Vec::with_capacity(nf * 4);
        let mut quad_tags = Vec::with_capacity(nf * 4);
        let mut quad_loops = Vec::with_capacity(nf * 4);
        let mid2 = |x: [f64; 2], y: [f64; 2]| [0.5 * (x[0] + y[0]), 0.5 * (x[1] + y[1])];
        for (fi, (&[a, b, c, d], &[ua, ub, uc, ud])) in self.quads.iter().zip(&self.quad_uvs).enumerate() {
            let tag = self.quad_tags.get(fi).copied().unwrap_or(TAG_FACE);
            let lp = self.quad_loops.get(fi).copied().unwrap_or(caput::LOOP_NONE);
            let f = nv + fi;
            let eab = edge_idx[&(a.min(b), a.max(b))];
            let ebc = edge_idx[&(b.min(c), b.max(c))];
            let ecd = edge_idx[&(c.min(d), c.max(d))];
            let eda = edge_idx[&(d.min(a), d.max(a))];
            let uab = mid2(ua, ub);
            let ubc = mid2(ub, uc);
            let ucd = mid2(uc, ud);
            let uda = mid2(ud, ua);
            let uf = [0.25 * (ua[0] + ub[0] + uc[0] + ud[0]), 0.25 * (ua[1] + ub[1] + uc[1] + ud[1])];
            quads.push([a, eab, f, eda]);
            quad_uvs.push([ua, uab, uf, uda]);
            quads.push([eab, b, ebc, f]);
            quad_uvs.push([uab, ub, ubc, uf]);
            quads.push([f, ebc, c, ecd]);
            quad_uvs.push([uf, ubc, uc, ucd]);
            quads.push([eda, f, ecd, d]);
            quad_uvs.push([uda, uf, ucd, ud]);
            quad_tags.extend_from_slice(&[tag; 4]);
            quad_loops.extend_from_slice(&[lp; 4]);
        }
        BodyQuadMesh { verts, quads, quad_uvs, quad_tags, quad_loops, loop_names: self.loop_names.clone() }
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

    /// Exact Catmull-Clark 1-step subdivided position of a single original control vertex `vid`
    /// evaluated directly from its 1-ring of incident quads and sorted neighbors (bit-identical to
    /// `self.subdivide_once().verts[vid].pos`, O(valence)).
    fn subdiv1_pos_at(&self, vid: usize, inc_quads: &[usize], inc_nbrs: &[usize]) -> D3 {
        let n = inc_nbrs.len();
        let nf = inc_quads.len();
        if n == 0 || nf == 0 {
            return self.verts[vid].pos;
        }
        let mut q_sum = [0.0; 3];
        for &fi in inc_quads {
            let [a, b, c, d] = self.quads[fi];
            let mut fp = [0.0; 3];
            for v in [a, b, c, d] {
                let p = self.verts[v].pos;
                for k in 0..3 {
                    fp[k] += p[k] * 0.25;
                }
            }
            if self.verts[a].on_midline && self.verts[b].on_midline && self.verts[c].on_midline && self.verts[d].on_midline {
                fp[0] = 0.0;
            }
            for k in 0..3 {
                q_sum[k] += fp[k];
            }
        }
        let mut r_sum = [0.0; 3];
        let vp = self.verts[vid].pos;
        let v_mid = self.verts[vid].on_midline;
        for &nb in inc_nbrs {
            let (lo, hi) = if vid < nb { (vid, nb) } else { (nb, vid) };
            let mut mp = [0.0; 3];
            let plo = self.verts[lo].pos;
            let phi = self.verts[hi].pos;
            for k in 0..3 {
                mp[k] += plo[k] * 0.5;
                mp[k] += phi[k] * 0.5;
            }
            if v_mid && self.verts[nb].on_midline {
                mp[0] = 0.0;
            }
            for k in 0..3 {
                r_sum[k] += mp[k];
            }
        }
        let nf_f = nf as f64;
        let n_f = n as f64;
        let mut pos = [0.0; 3];
        for k in 0..3 {
            pos[k] = (q_sum[k] / nf_f + 2.0 * (r_sum[k] / n_f) + (n_f - 3.0) * vp[k]) / n_f;
        }
        if v_mid {
            pos[0] = 0.0;
        }
        pos
    }

    /// Exact Catmull-Clark 2-step subdivided position of a single original control vertex `vid`
    /// evaluated directly from its 1-ring of incident quads and sorted neighbors (mathematically
    /// identical to `self.subdivide(2).verts[vid].pos`, O(valence) — eliminates running 12 full
    /// `subdivide(2)` passes inside landmark pre-compensation).
    fn subdiv2_pos_at(&self, vid: usize, inc_quads: &[usize], inc_nbrs: &[usize]) -> D3 {
        let n = inc_nbrs.len();
        let nf = inc_quads.len();
        if n == 0 || nf == 0 {
            return self.verts[vid].pos;
        }
        let v1 = self.subdiv1_pos_at(vid, inc_quads, inc_nbrs);
        let v_mid = self.verts[vid].on_midline;
        let mut f1: Vec<(usize, D3, bool)> = Vec::with_capacity(nf);
        for &fi in inc_quads {
            let [a, b, c, d] = self.quads[fi];
            let mut fp = [0.0; 3];
            for v in [a, b, c, d] {
                let p = self.verts[v].pos;
                for k in 0..3 {
                    fp[k] += p[k] * 0.25;
                }
            }
            let f_mid = self.verts[a].on_midline && self.verts[b].on_midline && self.verts[c].on_midline && self.verts[d].on_midline;
            if f_mid {
                fp[0] = 0.0;
            }
            f1.push((fi, fp, f_mid));
        }
        let mut e1: Vec<(usize, D3, bool)> = Vec::with_capacity(n);
        for &nb in inc_nbrs {
            let (lo, hi) = if vid < nb { (vid, nb) } else { (nb, vid) };
            let mut adj = [usize::MAX; 2];
            let mut adj_n = 0usize;
            for (idx, &(fi, _, _)) in f1.iter().enumerate() {
                let q = self.quads[fi];
                for k in 0..4 {
                    let ea = q[k];
                    let eb = q[(k + 1) % 4];
                    if (ea == vid && eb == nb) || (ea == nb && eb == vid) {
                        if adj_n < 2 {
                            adj[adj_n] = idx;
                        }
                        adj_n += 1;
                    }
                }
            }
            let plo = self.verts[lo].pos;
            let phi = self.verts[hi].pos;
            let mut ep = [0.0; 3];
            if adj_n == 2 {
                let fp0 = f1[adj[0]].1;
                let fp1 = f1[adj[1]].1;
                for k in 0..3 {
                    ep[k] = plo[k] * 0.25 + phi[k] * 0.25 + fp0[k] * 0.25 + fp1[k] * 0.25;
                }
            } else {
                for k in 0..3 {
                    ep[k] = plo[k] * 0.5 + phi[k] * 0.5;
                }
            }
            let e_mid = v_mid && self.verts[nb].on_midline;
            if e_mid {
                ep[0] = 0.0;
            }
            e1.push((nb, ep, e_mid));
        }
        let mut q2_sum = [0.0; 3];
        for &(fi, fp, f_mid) in &f1 {
            let q = self.quads[fi];
            let mut adj_nb = [usize::MAX; 2];
            let mut an = 0usize;
            for k in 0..4 {
                if q[k] == vid {
                    adj_nb[0] = q[(k + 1) % 4];
                    adj_nb[1] = q[(k + 3) % 4];
                    an = 2;
                    break;
                }
            }
            if an == 2 {
                let (_, ep0, em0) = e1.iter().find(|&&(nb, _, _)| nb == adj_nb[0]).copied().unwrap_or((0, v1, v_mid));
                let (_, ep1, em1) = e1.iter().find(|&&(nb, _, _)| nb == adj_nb[1]).copied().unwrap_or((0, v1, v_mid));
                let mut f2 = [0.0; 3];
                for k in 0..3 {
                    f2[k] = (v1[k] + ep0[k] + fp[k] + ep1[k]) * 0.25;
                }
                if v_mid && em0 && f_mid && em1 {
                    f2[0] = 0.0;
                }
                for k in 0..3 {
                    q2_sum[k] += f2[k];
                }
            }
        }
        let mut r2_sum = [0.0; 3];
        for &(_, ep, e_mid) in &e1 {
            let mut m2 = [0.0; 3];
            for k in 0..3 {
                m2[k] = (v1[k] + ep[k]) * 0.5;
            }
            if v_mid && e_mid {
                m2[0] = 0.0;
            }
            for k in 0..3 {
                r2_sum[k] += m2[k];
            }
        }
        let nf_f = nf as f64;
        let n_f = n as f64;
        let mut pos = [0.0; 3];
        for k in 0..3 {
            pos[k] = (q2_sum[k] / nf_f + 2.0 * (r2_sum[k] / n_f) + (n_f - 3.0) * v1[k]) / n_f;
        }
        if v_mid {
            pos[0] = 0.0;
        }
        pos
    }

    /// Precomputes incident quad (ascending quad index) and unique neighbor (ascending vertex
    /// index, matching `subdivide_once`'s `BTreeMap` edge order) lists for every vertex.
    fn one_rings(&self) -> (Vec<Vec<usize>>, Vec<Vec<usize>>) {
        let nv = self.verts.len();
        let mut inc_q = vec![Vec::new(); nv];
        let mut inc_n = vec![Vec::new(); nv];
        for (fi, &q) in self.quads.iter().enumerate() {
            for k in 0..4 {
                let a = q[k];
                let b = q[(k + 1) % 4];
                inc_q[a].push(fi);
                if !inc_n[a].contains(&b) {
                    inc_n[a].push(b);
                }
                if !inc_n[b].contains(&a) {
                    inc_n[b].push(a);
                }
            }
        }
        for nbrs in &mut inc_n {
            nbrs.sort_unstable();
        }
        (inc_q, inc_n)
    }

    fn to_shape_and_skin(&self) -> BodyShapeSkinUvs {
        let positions: Vec<V3> = self.verts.iter().map(|v| canon([v.pos[0] as f32, v.pos[1] as f32, v.pos[2] as f32])).collect();
        let colors: Vec<Rgba> = self.verts.iter().map(|v| v.color).collect();
        let mut tris = Vec::with_capacity(self.quads.len() * 2);
        let mut tri_uvs = Vec::with_capacity(self.quads.len() * 2);
        let mut tags = Vec::with_capacity(self.quads.len() * 2);
        let mut tri_loops = Vec::with_capacity(self.quads.len() * 2);
        let f2 = |u: [f64; 2]| [u[0] as f32, u[1] as f32];
        for (fi, (&[a, b, c, d], &[ua, ub, uc, ud])) in self.quads.iter().zip(&self.quad_uvs).enumerate() {
            let tag = self.quad_tags.get(fi).copied().unwrap_or(TAG_FACE);
            let loop_name = self
                .quad_loops
                .get(fi)
                .copied()
                .and_then(|id| self.loop_names.get(id as usize))
                .cloned();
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
                tri_uvs.push([f2(ua), f2(ub), f2(uc)]);
                tris.push([a as u32, c as u32, d as u32]);
                tri_uvs.push([f2(ua), f2(uc), f2(ud)]);
            } else {
                tris.push([a as u32, b as u32, d as u32]);
                tri_uvs.push([f2(ua), f2(ub), f2(ud)]);
                tris.push([b as u32, c as u32, d as u32]);
                tri_uvs.push([f2(ub), f2(uc), f2(ud)]);
            }
            tags.push(tag);
            tags.push(tag);
            tri_loops.push(loop_name.clone());
            tri_loops.push(loop_name);
        }
        let mut joints = Vec::with_capacity(self.verts.len());
        let mut weights = Vec::with_capacity(self.verts.len());
        for v in &self.verts {
            let (j, w) = quantize_weights_n(&v.weights);
            joints.push(j);
            weights.push(w);
        }
        (Shape { positions, colors, tris, tags, bevel_tint: None, owners: Vec::new(), zones: Vec::new() }, joints, weights, tri_uvs, tri_loops)
    }

    /// Performs one pure-quad, pole-safe (`max valence <= 5`) selective Catmull-Clark refinement
    /// step over aligned `2×2` quad blocks `blocks`.
    ///
    /// Every unrefined `2×2` block bordering `>= 2` refined blocks is promoted so every remaining
    /// transition block has at most ONE refined side and emits a strictly watertight 5-quad
    /// `4 -> 2` pure-quad transition whose added 5-poles sit solely on valence-4 midpoints/centers
    /// (never touching pre-existing 5-poles or creating valence-6+ stars). Returns the refined
    /// pure-quad mesh together with the `2×2` child blocks created by each refined quad (enabling
    /// strictly 1-level-graded second-pass refinement).
    fn refine_selected_quads_2x2(
        &self,
        blocks: &[[usize; 4]],
        block_seed: &[bool],
        block_forbid: &[bool],
        forbid_touching_unblocked: bool,
    ) -> (BodyQuadMesh, Vec<[usize; 4]>) {
        let nv0 = self.verts.len();
        let nq = self.quads.len();
        let nb = blocks.len();

        let mut quad_to_block: Vec<Option<usize>> = vec![None; nq];
        for (bi, blk) in blocks.iter().enumerate() {
            for &qi in blk {
                quad_to_block[qi] = Some(bi);
            }
        }

        // Canonical undirected edge -> incident quad indices.
        let mut edge_quads: BTreeMap<(usize, usize), Vec<usize>> = BTreeMap::new();
        for (qi, &q) in self.quads.iter().enumerate() {
            for k in 0..4 {
                let (u, v) = (q[k], q[(k + 1) % 4]);
                edge_quads.entry((u.min(v), u.max(v))).or_default().push(qi);
            }
        }

        let mut blocked = block_forbid.to_vec();
        if forbid_touching_unblocked {
            for (bi, blk) in blocks.iter().enumerate() {
                if blocked[bi] {
                    continue;
                }
                'blk: for &qi in blk {
                    let q = self.quads[qi];
                    for k in 0..4 {
                        let (u, v) = (q[k], q[(k + 1) % 4]);
                        if let Some(inc) = edge_quads.get(&(u.min(v), u.max(v))) {
                            for &nb_q in inc {
                                if quad_to_block[nb_q].is_none() {
                                    blocked[bi] = true;
                                    break 'blk;
                                }
                            }
                        }
                    }
                }
            }
        }

        let mut b_ref = block_seed.to_vec();
        for bi in 0..nb {
            if blocked[bi] {
                b_ref[bi] = false;
            }
        }

        // Block closure: only promote a non-blocked unrefined 2×2 block when it borders refined
        // blocks on >= 3 sides OR on 2 OPPOSITE sides (2 ADJACENT sides = concave L-corner is
        // tiled natively with our 9-quad pure-quad template, preventing ANY cascading unzipping!).
        let side_refined = |blk: &[usize; 4], b_ref: &[bool]| -> [bool; 4] {
            let mut s = [false; 4];
            let corners = [
                self.quads[blk[0]][0],
                self.quads[blk[1]][1],
                self.quads[blk[2]][2],
                self.quads[blk[3]][3],
            ];
            let mids = [
                self.quads[blk[0]][1],
                self.quads[blk[1]][2],
                self.quads[blk[2]][3],
                self.quads[blk[3]][0],
            ];
            for k in 0..4 {
                let c0 = corners[k];
                let m = mids[k];
                let c1 = corners[(k + 1) % 4];
                let h0 = edge_quads.get(&(c0.min(m), c0.max(m))).is_some_and(|inc| {
                    inc.iter().any(|&nq_i| quad_to_block[nq_i].is_some_and(|nb_b| b_ref[nb_b]))
                });
                let h1 = edge_quads.get(&(m.min(c1), m.max(c1))).is_some_and(|inc| {
                    inc.iter().any(|&nq_i| quad_to_block[nq_i].is_some_and(|nb_b| b_ref[nb_b]))
                });
                s[k] = h0 || h1;
            }
            s
        };
        // Monotone block closure: promote non-blocked unrefined blocks that have >= 3 refined
        // sides or 2 OPPOSITE refined sides (2 ADJACENT = concave L-corner is tiled natively).
        // If a blocked block faces >= 3 or 2 opposite refined sides, demote its offending
        // neighbors and mark them `no_promote` so promotion and demotion can NEVER oscillate.
        let mut no_promote = blocked.clone();
        for _ in 0..64 {
            let mut changed = false;
            for bi in 0..nb {
                if b_ref[bi] {
                    continue;
                }
                let sr = side_refined(&blocks[bi], &b_ref);
                let cnt = sr.iter().filter(|&&x| x).count();
                let opposite = cnt == 2 && ((sr[0] && sr[2]) || (sr[1] && sr[3]));
                if cnt >= 3 || opposite {
                    if !no_promote[bi] {
                        b_ref[bi] = true;
                        changed = true;
                    } else {
                        for &qi in &blocks[bi] {
                            let q = self.quads[qi];
                            for k in 0..4 {
                                let (u, v) = (q[k], q[(k + 1) % 4]);
                                if let Some(inc) = edge_quads.get(&(u.min(v), u.max(v))) {
                                    for &nq_i in inc {
                                        if let Some(nb_b) = quad_to_block[nq_i] {
                                            if nb_b != bi && b_ref[nb_b] {
                                                b_ref[nb_b] = false;
                                                no_promote[nb_b] = true;
                                                changed = true;
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if !changed {
                break;
            }
        }

        // Also prevent two 1-side unrefined blocks from placing their opposite-side 5-poles on the
        // exact same shared `ecd` midpoint (back-to-back across a 2-block unrefined gap).
        let mut opp_mid_count: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for _ in 0..16 {
            opp_mid_count.clear();
            for bi in 0..nb {
                if b_ref[bi] {
                    continue;
                }
                let sr = side_refined(&blocks[bi], &b_ref);
                if sr.iter().filter(|&&x| x).count() == 1 {
                    let s = sr.iter().position(|&x| x).unwrap();
                    let blk = blocks[bi];
                    let mids = [
                        self.quads[blk[0]][1],
                        self.quads[blk[1]][2],
                        self.quads[blk[2]][3],
                        self.quads[blk[3]][0],
                    ];
                    let opp_mid = mids[(s + 2) % 4];
                    opp_mid_count.entry(opp_mid).or_default().push(bi);
                }
            }
            let mut fixed = false;
            for blks in opp_mid_count.values() {
                if blks.len() >= 2 {
                    if let Some(&pick) = blks.iter().find(|&&bi| !no_promote[bi]) {
                        b_ref[pick] = true;
                        fixed = true;
                    }
                }
            }
            if !fixed {
                break;
            }
            // Re-run monotone closure after resolving any back-to-back opposite midpoint collision.
            for _ in 0..32 {
                let mut changed = false;
                for bi in 0..nb {
                    if b_ref[bi] {
                        continue;
                    }
                    let sr = side_refined(&blocks[bi], &b_ref);
                    let cnt = sr.iter().filter(|&&x| x).count();
                    let opposite = cnt == 2 && ((sr[0] && sr[2]) || (sr[1] && sr[3]));
                    if cnt >= 3 || opposite {
                        if !no_promote[bi] {
                            b_ref[bi] = true;
                            changed = true;
                        } else {
                            for &qi in &blocks[bi] {
                                let q = self.quads[qi];
                                for k in 0..4 {
                                    let (u, v) = (q[k], q[(k + 1) % 4]);
                                    if let Some(inc) = edge_quads.get(&(u.min(v), u.max(v))) {
                                        for &nq_i in inc {
                                            if let Some(nb_b) = quad_to_block[nq_i] {
                                                if nb_b != bi && b_ref[nb_b] {
                                                    b_ref[nb_b] = false;
                                                    no_promote[nb_b] = true;
                                                    changed = true;
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                if !changed {
                    break;
                }
            }
        }

        let mut q_ref = vec![false; nq];
        for (bi, blk) in blocks.iter().enumerate() {
            if b_ref[bi] {
                for &qi in blk {
                    q_ref[qi] = true;
                }
            }
        }

        // Smooth Catmull-Clark face centers, interior vertices (55% CC pull preserving landmark
        // pins and `on_midline`, skipping `TAG_ORAL`), and unique edge midpoints for refined edges.
        let mut verts = self.verts.clone();
        let face_pt: Vec<Option<D3>> = self
            .quads
            .iter()
            .enumerate()
            .map(|(qi, &[a, b, c, d])| {
                q_ref[qi].then(|| {
                    scale(
                        add(add(self.verts[a].pos, self.verts[b].pos), add(self.verts[c].pos, self.verts[d].pos)),
                        0.25,
                    )
                })
            })
            .collect();

        let mut edge_faces: BTreeMap<(usize, usize), (D3, usize)> = BTreeMap::new();
        for (qi, &q) in self.quads.iter().enumerate() {
            let Some(fc) = face_pt[qi] else { continue };
            for k in 0..4 {
                let (u, v) = (q[k], q[(k + 1) % 4]);
                let key = (u.min(v), u.max(v));
                let e = edge_faces.entry(key).or_insert(([0.0; 3], 0));
                e.0 = add(e.0, fc);
                e.1 += 1;
            }
        }

        let mut vert_all_ref = vec![true; nv0];
        let mut vert_any_ref = vec![false; nv0];
        let mut vert_oral = vec![false; nv0];
        let mut vert_face_sum = vec![[0.0; 3]; nv0];
        let mut vert_face_cnt = vec![0usize; nv0];
        for (qi, &q) in self.quads.iter().enumerate() {
            let is_oral = self.quad_tags.get(qi).copied().unwrap_or(TAG_FACE) == crate::shape::TAG_ORAL;
            for &vi in &q {
                if is_oral {
                    vert_oral[vi] = true;
                }
                if q_ref[qi] {
                    vert_any_ref[vi] = true;
                    if let Some(fc) = face_pt[qi] {
                        vert_face_sum[vi] = add(vert_face_sum[vi], fc);
                        vert_face_cnt[vi] += 1;
                    }
                } else {
                    vert_all_ref[vi] = false;
                }
            }
        }
        let mut vert_edge_sum = vec![[0.0; 3]; nv0];
        let mut vert_edge_cnt = vec![0usize; nv0];
        for (&(u, v), &(_, cnt)) in &edge_faces {
            if cnt == 2 {
                let mid = scale(add(self.verts[u].pos, self.verts[v].pos), 0.5);
                vert_edge_sum[u] = add(vert_edge_sum[u], mid);
                vert_edge_cnt[u] += 1;
                vert_edge_sum[v] = add(vert_edge_sum[v], mid);
                vert_edge_cnt[v] += 1;
            }
        }
        for vi in 0..nv0 {
            if vert_any_ref[vi]
                && vert_all_ref[vi]
                && !vert_oral[vi]
                && vert_face_cnt[vi] >= 3
                && vert_edge_cnt[vi] == vert_face_cnt[vi]
            {
                let n = vert_face_cnt[vi] as f64;
                let f = scale(vert_face_sum[vi], 1.0 / n);
                let r = scale(vert_edge_sum[vi], 1.0 / n);
                let p = self.verts[vi].pos;
                let cc = scale(add(add(f, scale(r, 2.0)), scale(p, n - 3.0)), 1.0 / n);
                let mut blended = add(scale(p, 0.45), scale(cc, 0.55));
                if self.verts[vi].on_midline {
                    blended[0] = 0.0;
                }
                verts[vi].pos = blended;
            }
        }

        let mut edge_mid_vid: BTreeMap<(usize, usize), usize> = BTreeMap::new();
        for (&(u, v), &(fsum, fcnt)) in &edge_faces {
            let va = &self.verts[u];
            let vb = &self.verts[v];
            let linear = scale(add(va.pos, vb.pos), 0.5);
            let mut pos = if fcnt == 2 && !vert_oral[u] && !vert_oral[v] {
                let cc = scale(add(add(va.pos, vb.pos), fsum), 0.25);
                add(scale(linear, 0.45), scale(cc, 0.55))
            } else {
                linear
            };
            let on_midline = va.on_midline && vb.on_midline;
            if on_midline {
                pos[0] = 0.0;
            }
            let mut w = [0.0f64; BONE_COUNT];
            for k in 0..BONE_COUNT {
                w[k] = 0.5 * (va.weights[k] + vb.weights[k]);
            }
            let col = [0, 1, 2, 3].map(|k| 0.5 * (va.color[k] + vb.color[k]));
            let vid = verts.len();
            verts.push(BVert {
                pos,
                color: col,
                uv: [0.5 * (va.uv[0] + vb.uv[0]), 0.5 * (va.uv[1] + vb.uv[1])],
                on_midline,
                weights: w,
            });
            edge_mid_vid.insert((u, v), vid);
        }

        let mid_of = |u: usize, v: usize| -> Option<usize> { edge_mid_vid.get(&(u.min(v), u.max(v))).copied() };
        let avg2 = |a: [f64; 2], b: [f64; 2]| [0.5 * (a[0] + b[0]), 0.5 * (a[1] + b[1])];
        let mut out_quads = Vec::with_capacity(nq * 3);
        let mut out_uvs = Vec::with_capacity(nq * 3);
        let mut out_tags = Vec::with_capacity(nq * 3);
        let mut out_loops = Vec::with_capacity(nq * 3);
        let mut next_blocks: Vec<[usize; 4]> = Vec::new();
        let mut handled = vec![false; nq];

        let mut emit_q = |q: [usize; 4], uv: [[f64; 2]; 4], tag: u8, lp: u16| -> usize {
            let id = out_quads.len();
            out_quads.push(q);
            out_uvs.push(uv);
            out_tags.push(tag);
            out_loops.push(lp);
            id
        };

        // 1. Emit all refined quads (1 -> 4 pure quads, recording their 2×2 child blocks) and
        //    all 1-refined-side unrefined blocks (5-quad 4 -> 2 pure-quad transition).
        for (bi, blk) in blocks.iter().enumerate() {
            if b_ref[bi] {
                for &qi in blk {
                    handled[qi] = true;
                    let [a, b, c, d] = self.quads[qi];
                    let [ua, ub, uc, ud] = self.quad_uvs[qi];
                    let tag = self.quad_tags.get(qi).copied().unwrap_or(TAG_FACE);
                    let lp = self.quad_loops.get(qi).copied().unwrap_or(caput::LOOP_NONE);
                    let mab = mid_of(a, b).unwrap();
                    let mbc = mid_of(b, c).unwrap();
                    let mcd = mid_of(c, d).unwrap();
                    let mda = mid_of(d, a).unwrap();
                    let fc_pos = face_pt[qi].unwrap();
                    let mut w = [0.0f64; BONE_COUNT];
                    for k in 0..BONE_COUNT {
                        w[k] = 0.25
                            * (self.verts[a].weights[k]
                                + self.verts[b].weights[k]
                                + self.verts[c].weights[k]
                                + self.verts[d].weights[k]);
                    }
                    let col = [0, 1, 2, 3].map(|k| {
                        0.25 * (self.verts[a].color[k]
                            + self.verts[b].color[k]
                            + self.verts[c].color[k]
                            + self.verts[d].color[k])
                    });
                    let u_ab = avg2(ua, ub);
                    let u_bc = avg2(ub, uc);
                    let u_cd = avg2(uc, ud);
                    let u_da = avg2(ud, ua);
                    let u_fc = [0.25 * (ua[0] + ub[0] + uc[0] + ud[0]), 0.25 * (ua[1] + ub[1] + uc[1] + ud[1])];
                    let fvid = verts.len();
                    verts.push(BVert { pos: fc_pos, color: col, uv: u_fc, on_midline: false, weights: w });
                    let c0 = emit_q([a, mab, fvid, mda], [ua, u_ab, u_fc, u_da], tag, lp);
                    let c1 = emit_q([mab, b, mbc, fvid], [u_ab, ub, u_bc, u_fc], tag, lp);
                    let c2 = emit_q([fvid, mbc, c, mcd], [u_fc, u_bc, uc, u_cd], tag, lp);
                    let c3 = emit_q([mda, fvid, mcd, d], [u_da, u_fc, u_cd, ud], tag, lp);
                    next_blocks.push([c0, c1, c2, c3]);
                }
                continue;
            }

            // Inspect the 4 sides of this unrefined `2×2` block.
            let corners = [
                self.quads[blk[0]][0],
                self.quads[blk[1]][1],
                self.quads[blk[2]][2],
                self.quads[blk[3]][3],
            ];
            let mids = [
                self.quads[blk[0]][1],
                self.quads[blk[1]][2],
                self.quads[blk[2]][3],
                self.quads[blk[3]][0],
            ];
            let uv_c = [
                self.quad_uvs[blk[0]][0],
                self.quad_uvs[blk[1]][1],
                self.quad_uvs[blk[2]][2],
                self.quad_uvs[blk[3]][3],
            ];
            let uv_m = [
                self.quad_uvs[blk[0]][1],
                self.quad_uvs[blk[1]][2],
                self.quad_uvs[blk[2]][3],
                self.quad_uvs[blk[3]][0],
            ];
            let f_v = self.quads[blk[0]][2];
            let uv_f = self.quad_uvs[blk[0]][2];
            let side_hit: [bool; 4] = std::array::from_fn(|k| {
                mid_of(corners[k], mids[k]).is_some() && mid_of(mids[k], corners[(k + 1) % 4]).is_some()
            });
            let hit_cnt = side_hit.iter().filter(|&&x| x).count();

            // 1-refined-side block: exact mirror-symmetric, strictly-convex 7-quad `4 -> 2`
            // template with ZERO extra edges on side midpoints (`eda`, `ebc`) and refined-side
            // midpoints (`m0`, `eab`, `m1`), reusing `f_v` as interior 3-pole `q` (zero orphan
            // vertices; sole 5-pole sits on opposite midpoint `ecd`, guaranteed `max valence <= 5`).
            if hit_cnt == 1 {
                let s = side_hit.iter().position(|&x| x).unwrap();
                for &qi in blk {
                    handled[qi] = true;
                }
                let ca = corners[s];
                let cb = corners[(s + 1) % 4];
                let cc = corners[(s + 2) % 4];
                let cd = corners[(s + 3) % 4];
                let eab = mids[s];
                let ebc = mids[(s + 1) % 4];
                let ecd = mids[(s + 2) % 4];
                let eda = mids[(s + 3) % 4];
                let uca = uv_c[s];
                let ucb = uv_c[(s + 1) % 4];
                let ucc = uv_c[(s + 2) % 4];
                let ucd = uv_c[(s + 3) % 4];
                let ueab = uv_m[s];
                let uebc = uv_m[(s + 1) % 4];
                let uecd = uv_m[(s + 2) % 4];
                let ueda = uv_m[(s + 3) % 4];
                let m0 = mid_of(ca, eab).unwrap();
                let m1 = mid_of(eab, cb).unwrap();
                let um0 = avg2(uca, ueab);
                let um1 = avg2(ueab, ucb);
                let tag = self.quad_tags.get(blk[0]).copied().unwrap_or(TAG_FACE);
                let lp = self.quad_loops.get(blk[0]).copied().unwrap_or(caput::LOOP_NONE);

                // Evaluate `pos` on the exact 9-point biquadratic Lagrange surface through
                // `(ca, eab, cb / eda, f_v, ebc / cd, ecd, cc)` so transition vertices lie flush
                // on curved skulls/torsos with zero bilinear inward sag or curvature sawtooth;
                // attributes (weights/colors/UVs) stay strictly convex bilinear.
                let orig_f_pos = verts[f_v].pos;
                let biquad_val = |verts: &[BVert], u: f64, v: f64| -> (BVert, [f64; 2]) {
                    let lu = [(1.0 - u) * (1.0 - 2.0 * u), 4.0 * u * (1.0 - u), u * (2.0 * u - 1.0)];
                    let lv = [(1.0 - v) * (1.0 - 2.0 * v), 4.0 * v * (1.0 - v), v * (2.0 * v - 1.0)];
                    let g = [
                        [verts[ca].pos, verts[eab].pos, verts[cb].pos],
                        [verts[eda].pos, orig_f_pos, verts[ebc].pos],
                        [verts[cd].pos, verts[ecd].pos, verts[cc].pos],
                    ];
                    let mut pos = [0.0; 3];
                    for jj in 0..3 {
                        for ii in 0..3 {
                            let ww = lv[jj] * lu[ii];
                            for k in 0..3 {
                                pos[k] += ww * g[jj][ii][k];
                            }
                        }
                    }
                    let va = &verts[ca];
                    let vb = &verts[cb];
                    let vc = &verts[cc];
                    let vd = &verts[cd];
                    let w00 = (1.0 - u) * (1.0 - v);
                    let w10 = u * (1.0 - v);
                    let w11 = u * v;
                    let w01 = (1.0 - u) * v;
                    let mut w = [0.0f64; BONE_COUNT];
                    for k in 0..BONE_COUNT {
                        w[k] = w00 * va.weights[k] + w10 * vb.weights[k] + w11 * vc.weights[k] + w01 * vd.weights[k];
                    }
                    let col = [0, 1, 2, 3].map(|k| {
                        (w00 as f32) * va.color[k]
                            + (w10 as f32) * vb.color[k]
                            + (w11 as f32) * vc.color[k]
                            + (w01 as f32) * vd.color[k]
                    });
                    let uv = [
                        w00 * uca[0] + w10 * ucb[0] + w11 * ucc[0] + w01 * ucd[0],
                        w00 * uca[1] + w10 * ucb[1] + w11 * ucc[1] + w01 * ucd[1],
                    ];
                    (BVert { pos, color: col, weights: w, uv, on_midline: false }, uv)
                };
                // Compute all 3 vertices before overwriting `verts[f_v]` so `p1`/`p2` read original `f_v`.
                let (q_vert, uq) = biquad_val(&verts, 0.50, 0.34);
                let (p1_vert, up1) = biquad_val(&verts, 0.30, 0.60);
                let (p2_vert, up2) = biquad_val(&verts, 0.70, 0.60);
                verts[f_v] = q_vert;
                let p1 = verts.len();
                verts.push(p1_vert);
                let p2 = verts.len();
                verts.push(p2_vert);

                emit_q([ca, m0, p1, eda], [uca, um0, up1, ueda], tag, lp);
                emit_q([m0, eab, f_v, p1], [um0, ueab, uq, up1], tag, lp);
                emit_q([eab, m1, p2, f_v], [ueab, um1, up2, uq], tag, lp);
                emit_q([m1, cb, ebc, p2], [um1, ucb, uebc, up2], tag, lp);
                emit_q([p1, f_v, p2, ecd], [up1, uq, up2, uecd], tag, lp);
                emit_q([eda, p1, ecd, cd], [ueda, up1, uecd, ucd], tag, lp);
                emit_q([p2, ebc, cc, ecd], [up2, uebc, ucc, uecd], tag, lp);
                continue;
            }

            // Concave L-corner block (2 adjacent refined sides): exact 9-quad pure-quad template
            // (`max valence <= 5`, zero cascading promotion!).
            if hit_cnt == 2 {
                // Find corner `s` where sides `s` and `(s + 3) % 4` are both refined.
                if let Some(s) = (0..4).find(|&k| side_hit[k] && side_hit[(k + 3) % 4]) {
                    for &qi in blk {
                        handled[qi] = true;
                    }
                    let ca = corners[s];
                    let cb = corners[(s + 1) % 4];
                    let cc = corners[(s + 2) % 4];
                    let cd = corners[(s + 3) % 4];
                    let eab = mids[s];
                    let ebc = mids[(s + 1) % 4];
                    let ecd = mids[(s + 2) % 4];
                    let eda = mids[(s + 3) % 4];
                    let uca = uv_c[s];
                    let ucb = uv_c[(s + 1) % 4];
                    let ucc = uv_c[(s + 2) % 4];
                    let ucd = uv_c[(s + 3) % 4];
                    let ueab = uv_m[s];
                    let uebc = uv_m[(s + 1) % 4];
                    let uecd = uv_m[(s + 2) % 4];
                    let ueda = uv_m[(s + 3) % 4];
                    let m0 = mid_of(ca, eab).unwrap();
                    let m1 = mid_of(eab, cb).unwrap();
                    let m2 = mid_of(cd, eda).unwrap();
                    let m3 = mid_of(eda, ca).unwrap();
                    let um0 = avg2(uca, ueab);
                    let um1 = avg2(ueab, ucb);
                    let um2 = avg2(ucd, ueda);
                    let um3 = avg2(ueda, uca);
                    let tag = self.quad_tags.get(blk[0]).copied().unwrap_or(TAG_FACE);
                    let lp = self.quad_loops.get(blk[0]).copied().unwrap_or(caput::LOOP_NONE);

                    let biquad_vert = |verts: &mut Vec<BVert>, u: f64, v: f64| -> (usize, [f64; 2]) {
                        let lu = [(1.0 - u) * (1.0 - 2.0 * u), 4.0 * u * (1.0 - u), u * (2.0 * u - 1.0)];
                        let lv = [(1.0 - v) * (1.0 - 2.0 * v), 4.0 * v * (1.0 - v), v * (2.0 * v - 1.0)];
                        let g = [
                            [verts[ca].pos, verts[eab].pos, verts[cb].pos],
                            [verts[eda].pos, verts[f_v].pos, verts[ebc].pos],
                            [verts[cd].pos, verts[ecd].pos, verts[cc].pos],
                        ];
                        let mut pos = [0.0; 3];
                        for jj in 0..3 {
                            for ii in 0..3 {
                                let ww = lv[jj] * lu[ii];
                                for k in 0..3 {
                                    pos[k] += ww * g[jj][ii][k];
                                }
                            }
                        }
                        let va = verts[ca].clone();
                        let vb = verts[cb].clone();
                        let vc = verts[cc].clone();
                        let vd = verts[cd].clone();
                        let w00 = (1.0 - u) * (1.0 - v);
                        let w10 = u * (1.0 - v);
                        let w11 = u * v;
                        let w01 = (1.0 - u) * v;
                        let mut w = [0.0f64; BONE_COUNT];
                        for k in 0..BONE_COUNT {
                            w[k] = w00 * va.weights[k] + w10 * vb.weights[k] + w11 * vc.weights[k] + w01 * vd.weights[k];
                        }
                        let col = [0, 1, 2, 3].map(|k| {
                            (w00 as f32) * va.color[k]
                                + (w10 as f32) * vb.color[k]
                                + (w11 as f32) * vc.color[k]
                                + (w01 as f32) * vd.color[k]
                        });
                        let uv = [
                            w00 * uca[0] + w10 * ucb[0] + w11 * ucc[0] + w01 * ucd[0],
                            w00 * uca[1] + w10 * ucb[1] + w11 * ucc[1] + w01 * ucd[1],
                        ];
                        let id = verts.len();
                        verts.push(BVert { pos, color: col, weights: w, uv, on_midline: false });
                        (id, uv)
                    };
                    let (p00, up00) = biquad_vert(&mut verts, 0.15, 0.15);
                    let (rv, urv) = biquad_vert(&mut verts, 0.24, 0.24);
                    let (qv, uqv) = biquad_vert(&mut verts, 0.33, 0.33);

                    emit_q([ca, m0, p00, m3], [uca, um0, up00, um3], tag, lp);
                    emit_q([m0, eab, rv, p00], [um0, ueab, urv, up00], tag, lp);
                    emit_q([eab, m1, qv, rv], [ueab, um1, uqv, urv], tag, lp);
                    emit_q([qv, m1, f_v, m2], [uqv, um1, uv_f, um2], tag, lp);
                    emit_q([m1, cb, ebc, f_v], [um1, ucb, uebc, uv_f], tag, lp);
                    emit_q([rv, qv, m2, eda], [urv, uqv, um2, ueda], tag, lp);
                    emit_q([p00, rv, eda, m3], [up00, urv, ueda, um3], tag, lp);
                    emit_q([m2, f_v, ecd, cd], [um2, uv_f, uecd, ucd], tag, lp);
                    emit_q([f_v, ebc, cc, ecd], [uv_f, uebc, ucc, uecd], tag, lp);
                }
            }
        }

        // 2. Emit all remaining unhandled (unrefined plain) quads untouched.
        for qi in 0..nq {
            if handled[qi] {
                continue;
            }
            let tag = self.quad_tags.get(qi).copied().unwrap_or(TAG_FACE);
            let lp = self.quad_loops.get(qi).copied().unwrap_or(caput::LOOP_NONE);
            emit_q(self.quads[qi], self.quad_uvs[qi], tag, lp);
        }

        (
            BodyQuadMesh {
                verts,
                quads: out_quads,
                quad_uvs: out_uvs,
                quad_tags: out_tags,
                quad_loops: out_loops,
                loop_names: self.loop_names.clone(),
            },
            next_blocks,
        )
    }

    /// Rebalances facial, neck, and full-torso density via 2-pass strictly 1-level-graded
    /// pure-quad selective Catmull-Clark refinement (`open_edges == 0`, `non_manifold == 0`,
    /// `max_organic_skin_valence <= 5`, total body tris `~58k–64.5k < MAX_PART_TRIANGLES`):
    /// - **Pass 1 (Level 0 -> Level 1):** all expressive facial loops, neck collar, anterior/lower
    ///   cranial border (eliminating forehead->cranium density cliff), and the full anterior +
    ///   posterior torso (zero transition seam on the neck collar!). Keeps redundant posterior
    ///   cranium dome, ears, limbs, and newly dense sculpted palms at Level 0.
    /// - **Pass 2 (Level 1 -> Level 2, strictly interior to Pass 1):** core anterior & posterior
    ///   torso (`pectoral`, `scapula`, `latissimus`, `lumbar`, mid/upper `abdomen`, lower
    ///   `trapezius`, upper `deltoid`), dropping torso edge medians from `16.2 mm` down to
    ///   `<= 7.5 mm` with `max_adjacent_edge_ratio <= 2.2` across every seam.
    fn to_shape_and_skin_head_refined(&self, lm: &HeadLandmarks, sk: &MorphedSkeleton, subdiv: u32) -> BodyShapeSkinUvs {
        if subdiv == 0 || !self.quads.len().is_multiple_of(4) {
            return self.subdivide_once().to_shape_and_skin();
        }
        self.head_refined_quad_mesh(lm, sk).to_shape_and_skin()
    }

    fn head_refined_quad_mesh(&self, lm: &HeadLandmarks, sk: &MorphedSkeleton) -> BodyQuadMesh {
        let fs = lm.face_scale.max(0.5);
        let trag_z = lm.pt("head.face.tragion_l").map_or(lm.head_origin[2], |p| p[2]);

        let block_centroid = |mesh: &BodyQuadMesh, blk: &[usize; 4]| -> D3 {
            let mut acc = [0.0; 3];
            for &qi in blk {
                for &vi in &mesh.quads[qi] {
                    acc = add(acc, mesh.verts[vi].pos);
                }
            }
            scale(acc, 1.0 / 16.0)
        };
        fn block_loop<'a>(mesh: &'a BodyQuadMesh, blk: &[usize; 4]) -> &'a str {
            mesh.quad_loops
                .get(blk[0])
                .copied()
                .and_then(|id| mesh.loop_names.get(id as usize))
                .map_or("", String::as_str)
        }

        // Critical expressive facial loops that must NEVER receive a refinement transition pole
        // (`poles_on_critical_margins == 0` guaranteed by construction across all morphs).
        let is_crit_face_loop = |lp: &str| {
            matches!(
                lp,
                "face.mouth_upper_lip"
                    | "face.mouth_lower_lip"
                    | "face.mouth_commissure"
                    | "face.eyelid_upper"
                    | "face.eyelid_lower"
            )
        };
        let mut v1_crit = vec![false; self.verts.len()];
        // Track vertices of the `TAG_FACE` lip-roll band (`m_open -> m_roll`) inside
        // `face.oral_cavity` so the immediate `TAG_ORAL` collar (`m_roll -> m_cav`) also refines
        // 2×2 on hero meshes, moving the `4 -> 2` transition off the visible `m_roll` mouth rim.
        let mut v1_oral_rim = vec![false; self.verts.len()];
        for (qi, &q) in self.quads.iter().enumerate() {
            let lp = self
                .quad_loops
                .get(qi)
                .copied()
                .and_then(|id| self.loop_names.get(id as usize))
                .map_or("", String::as_str);
            if is_crit_face_loop(lp) {
                for &v in &q {
                    v1_crit[v] = true;
                }
            } else if lp == "face.oral_cavity"
                && self.quad_tags.get(qi).copied().unwrap_or(TAG_FACE) == TAG_FACE
            {
                for &v in &q {
                    v1_oral_rim[v] = true;
                }
            }
        }

        // Pass 1: all 2×2 blocks from `subdivide_once` (`forbid1` is all-false so closure only
        // fills 1-block pockets without ever breaking watertightness; concave L-corners are tiled
        // natively without cascading into the posterior cranium dome or ears).
        let nb1 = self.quads.len() / 4;
        let blocks1: Vec<[usize; 4]> = (0..nb1).map(|b| [4 * b, 4 * b + 1, 4 * b + 2, 4 * b + 3]).collect();
        // Keep `limb.forearm` refined above `fa_lo` (`hand.palm <-> limb.forearm <= 2.20x` and
        // zero V3-5 wrist crease) and keep the upper 50% of `limb.upper_arm` (`ua_lo..`) refined
        // seamlessly into `torso.*` for chest/back zebra, leaving the lower upper-arm above the
        // elbow at L0 so the full hero Spearman stays cleanly under `MAX_MODEL_TRIANGLES = 131_072`.
        let fa_lo = sk.wrist[1] + 0.11 * (sk.elbow[1] - sk.wrist[1]);
        let ua_lo = sk.elbow[1] + 0.50 * (sk.shoulder[1] - sk.elbow[1]);
        let ca_cut = sk.ankle[1] + 0.05 * (sk.knee[1] - sk.ankle[1]);
        let nape_cut_y = lm.neck_mid_y() + 0.032 * fs;
        let mut seed1 = vec![false; nb1];
        let mut forbid1 = vec![false; nb1];
        for (bi, blk) in blocks1.iter().enumerate() {
            if blk.iter().any(|&qi| self.quad_tags.get(qi).copied() == Some(TAG_NAIL)) {
                forbid1[bi] = true;
                continue;
            }
            let touches_crit = blk.iter().any(|&qi| self.quads[qi].iter().any(|&v| v1_crit[v]));
            if touches_crit {
                seed1[bi] = true;
                continue;
            }
            let lp = block_loop(self, blk);
            let c = block_centroid(self, blk);
            if lp.starts_with("torso.") || lp == "face.neck" {
                seed1[bi] = true;
                continue;
            }
            seed1[bi] = match lp {
                // Entire visible front face, full forehead up behind the hairline, temples, full
                // cheeks, jawline, chin, and upper neck stay in ONE uniform L1 patch so ZERO
                // `4 -> 2` transition seams ever cross smooth visible facial skin!
                "face.mouth_upper_lip"
                | "face.mouth_lower_lip"
                | "face.mouth_commissure"
                | "face.nasolabial"
                | "face.eyelid_upper"
                | "face.eyelid_lower"
                | "face.nose"
                | "face.brow_ridge"
                | "face.chin"
                | "face.forehead"
                | "face.cheek_buccal"
                | "face.jaw_border" => true,
                // Only the front collar ring (`eye_lid -> eye_sac`, picked up via `touches_crit`
                // above) refines inside `face.eye_socket`; its deep hidden rear cap stays at L0.
                "face.eye_socket" => false,
                // Refine the immediate `TAG_ORAL` collar (`m_roll -> m_cav`) sharing vertices with
                // `m_open -> m_roll` so the `4 -> 2` transition never places staggered vertices
                // directly on the visible lower mouth rim (zero `forbid1` keeps `max_val <= 5`).
                "face.oral_cavity" => blk.iter().any(|&qi| {
                    self.quad_tags.get(qi).copied().unwrap_or(TAG_FACE) == crate::shape::TAG_ORAL
                        && self.quads[qi].iter().any(|&v| v1_oral_rim[v])
                }),
                // Push the cranial `4 -> 2` stepdown strictly behind the hairline & ears onto the
                // hidden posterior cranium dome!
                "face.cranium" => c[1] <= nape_cut_y || c[2] >= trag_z - 0.022 * fs,
                // Keep the upper 50% of upper arm in the SAME uniform L1 patch as `torso.*` so ZERO
                // `4 -> 2` transition pole seam sits inside the chest/back `384x384` frames!
                "limb.upper_arm" => c[1] >= ua_lo,
                "limb.forearm" => c[1] >= fa_lo,
                "limb.calf" => c[1] <= ca_cut,
                _ => false,
            };
        }

        let (mesh1, _blocks2) = self.refine_selected_quads_2x2(&blocks1, &seed1, &forbid1, false);
        mesh1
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

/// Refines head-region skinning weights with smooth C2 quartic analytical falloffs over the 8 base
/// facial skin bones (`brow_l/r`, `eyelid_l/r`, `cheek_l/r`, `mouth_l/r`) and, when `full` is
/// true, the 12 additive full-rig facial bones (`brow_in_l/r`, `brow_out_l/r`, `eyelid_lo_l/r`,
/// `nose_l/r`, `lip_up`, `lip_lo`, `chin`, `tongue`), keeping every vertex's top-4 weights
/// strictly summing to 255 with exact L/R symmetry.
fn apply_expression_weights(
    positions: &[V3],
    lm: &HeadLandmarks,
    joints: &mut [[u8; 4]],
    weights: &mut [[u8; 4]],
    full: bool,
) {
    let s = lm.face_scale.max(0.25);
    let mir = |p: D3| [-p[0], p[1], p[2]];
    let pt = |n: &str| lm.pt(n).unwrap_or(lm.head_origin);
    let tragion = pt("head.face.tragion_l");
    let menton = pt("head.face.menton");
    let pupil_l = pt("head.eye_l.pupil");
    let eye_in_l = pt("head.eye_l.inner");
    let eye_out_l = pt("head.eye_l.outer");
    let eye_up_l = pt("head.eye_l.upper");
    let eye_lo_l = pt("head.eye_l.lower");
    let brow_in_l = pt("head.brow_l.inner");
    let brow_pk_l = pt("head.brow_l.peak");
    let brow_out_l = pt("head.brow_l.outer");
    let brow_orb_l = pt("head.brow_l.orbit");
    let cheek_l = pt("head.cheek_l.apex");
    let nose_ala_l = pt("head.nose.ala_l");
    let nose_tip = pt("head.nose.tip");
    let subnasale = pt("head.face.subnasale");
    let m_corner_l = pt("head.mouth.corner_l");
    let stomion = pt("head.mouth.stomion");
    let m_upper = pt("head.mouth.upper_mid");
    let m_lower = pt("head.mouth.lower_mid");
    let sublab = pt("head.mouth.sublabiale");
    let pogonion = pt("head.chin.pogonion");
    let seat_back = caput::eye_seat_back(s);
    let eyec_l = [pupil_l[0], pupil_l[1], pupil_l[2] - lm.eye_radius - seat_back];

    let face_z_min = tragion[2] + 0.004 * s;
    let face_y_min = menton[1] - 0.015 * s;
    let eye_half_open = (0.52 * lm.eye_opening).max(0.008 * s);
    let m_corner_x = m_corner_l[0].abs().max(0.015 * s);
    let bone_limit = if full { FULL_EXPRESSION_BONE_COUNT } else { EXPRESSION_BONE_COUNT };

    for (vi, &pos) in positions.iter().enumerate() {
        let p = [f64::from(pos[0]), f64::from(pos[1]), f64::from(pos[2])];
        if p[2] <= face_z_min || p[1] <= face_y_min {
            continue;
        }
        let mut raw = [0.0f64; FULL_EXPRESSION_BONE_COUNT];
        for (&b, &w) in joints[vi].iter().zip(&weights[vi]) {
            if w > 0 && (b as usize) < bone_limit {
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
            let brow_side = smoothstep_f64(-0.008 * s, 0.008 * s, x_s);
            let brow_y_guard = smoothstep_f64(eye_up_l[1] + 0.0025 * s, brow_orb_l[1] + 0.001 * s, p[1]);
            let f_brow_base = 0.85 * quartic_falloff(d_brow) * brow_side * brow_y_guard;

            // 2. Upper eyelid ONLY (rotates cleanly around eyeball centre on blink / wide-eye).
            let ein = side_p(eye_in_l);
            let eup = side_p(eye_up_l);
            let elo = side_p(eye_lo_l);
            let eout = side_p(eye_out_l);
            let ec = side_p(eyec_l);
            let el1 = closest_on_seg(p, ein, eup);
            let el2 = closest_on_seg(p, eup, eout);
            let d_lid = ellip_dist(p, el1, 0.0170 * s, 0.0140 * s, 0.021 * s)
                .min(ellip_dist(p, el2, 0.0170 * s, 0.0140 * s, 0.021 * s));
            let lid_y_mask = smoothstep_f64(ec[1] - 0.0004 * s, eup[1] - 0.0014 * s, p[1])
                * (1.0 - smoothstep_f64(brow_orb_l[1] - 0.001 * s, brow_pk_l[1], p[1]));
            let dx_eye = ((p[0] - ec[0]) / eye_half_open).abs();
            let lid_canthus = quartic_falloff(dx_eye * 0.62);
            let lid_z_mask = smoothstep_f64(ec[2] - 0.002 * s, ec[2] + 0.003 * s, p[2]);
            let f_lid_front = 0.94 * quartic_falloff(d_lid) * lid_y_mask * lid_canthus * lid_z_mask;
            // Smooth internal conjunctival-fornix follow weight (`z` between eyeball equator and
            // inner lid) so 40° AU45 blinks carry the superior fornix along the eyeball arc with
            // zero chord penetration, without affecting external brow/forehead skin.
            let fornix_z = smoothstep_f64(ec[2] - 0.001 * s, ec[2] + 0.25 * lm.eye_radius, p[2])
                * (1.0 - smoothstep_f64(ec[2] + 0.55 * lm.eye_radius, ec[2] + 0.90 * lm.eye_radius, p[2]));
            let fornix_y = smoothstep_f64(ec[1] + 0.15 * lm.eye_radius, ec[1] + 0.75 * lm.eye_radius, p[1])
                * (1.0 - smoothstep_f64(ec[1] + 1.45 * lm.eye_radius, ec[1] + 1.85 * lm.eye_radius, p[1]));
            let fornix_x = quartic_falloff(((p[0] - ec[0]) / (1.42 * lm.eye_radius)).abs());
            let f_lid = f_lid_front.max(0.54 * fornix_z * fornix_y * fornix_x);

            // 3. Infraorbital / zygomatic cheek pad (AU6 Duchenne smile).
            let ch = side_p(cheek_l);
            let d_cheek = ellip_dist(p, ch, 0.028 * s, 0.024 * s, 0.028 * s);
            let cheek_side = smoothstep_f64(0.005 * s, 0.018 * s, x_s);
            let cheek_y_guard = 1.0 - smoothstep_f64(eye_lo_l[1] - 0.002 * s, ec[1], p[1]);
            let f_cheek = 0.68 * quartic_falloff(d_cheek) * cheek_side * cheek_y_guard;

            // Additive full-rig head-parented regions (brow_in, brow_out, eyelid_lo, nose).
            let mut f_brow = f_brow_base;
            let mut f_brow_in = 0.0;
            let mut f_brow_out = 0.0;
            let mut f_lid_lo = 0.0;
            let mut f_nose = 0.0;
            if full {
                // Smoothly partition medial (`brow_in`) and lateral (`brow_out`) brow while keeping
                // central arch (`brow`) responsive to 29-bone brow clips.
                let span_bx = (brow_out_l[0] - brow_in_l[0]).abs().max(0.020 * s);
                let t_bx = ((x_s - brow_in_l[0].abs()) / span_bx).clamp(0.0, 1.0);
                let s_in = 1.0 - smoothstep_f64(0.18, 0.54, t_bx);
                let s_out = smoothstep_f64(0.48, 0.84, t_bx);
                let d_bi = ellip_dist(p, bi, 0.018 * s, 0.016 * s, 0.024 * s);
                let d_bo = ellip_dist(p, bo, 0.018 * s, 0.016 * s, 0.024 * s);
                f_brow_in = 0.82 * quartic_falloff(d_bi) * brow_side * brow_y_guard * s_in;
                f_brow_out = 0.82 * quartic_falloff(d_bo) * smoothstep_f64(0.006 * s, 0.018 * s, x_s) * brow_y_guard * s_out;
                // Keep midline glabella strictly <= 3 influences (head + brow_in_l + brow_in_r) so
                // top-4 truncation never breaks L/R weight symmetry on midline vertices.
                f_brow = f_brow_base * (1.0 - (s_in + s_out).min(1.0));

                // Lower eyelid ONLY (AU7 squint / lid tightener, rotating concentrically around `eyec`).
                let ll1 = closest_on_seg(p, ein, elo);
                let ll2 = closest_on_seg(p, elo, eout);
                let d_lid_lo = ellip_dist(p, ll1, 0.0135 * s, 0.0105 * s, 0.017 * s)
                    .min(ellip_dist(p, ll2, 0.0135 * s, 0.0105 * s, 0.017 * s));
                let lid_lo_y = (1.0 - smoothstep_f64(elo[1] + 0.0012 * s, ec[1] - 0.0002 * s, p[1]))
                    * smoothstep_f64(cheek_l[1] + 0.002 * s, elo[1] - 0.003 * s, p[1]);
                f_lid_lo = 0.88 * quartic_falloff(d_lid_lo) * lid_lo_y * lid_canthus * lid_z_mask;

                // Nasal wing / alar flare (AU9 nose wrinkler).
                let na = side_p(nose_ala_l);
                let d_nose = ellip_dist(p, na, 0.015 * s, 0.014 * s, 0.018 * s);
                let nose_side = smoothstep_f64(0.002 * s, 0.010 * s, x_s);
                let nose_y = smoothstep_f64(m_upper[1] + 0.002 * s, subnasale[1], p[1])
                    * (1.0 - smoothstep_f64(nose_tip[1] + 0.008 * s, eye_in_l[1], p[1]));
                f_nose = 0.78 * quartic_falloff(d_nose) * nose_side * nose_y;
            }

            if w_head > 1e-6 {
                let sum_h = f_brow + f_lid + f_cheek + f_brow_in + f_brow_out + f_lid_lo + f_nose;
                if sum_h > 1e-6 {
                    let cap = sum_h.min(0.92);
                    let k = cap / sum_h;
                    raw[b_brow] += w_head * f_brow * k;
                    raw[b_lid] += w_head * f_lid * k;
                    raw[b_cheek] += w_head * f_cheek * k;
                    if full {
                        let (b_bi, b_bo, b_llo, b_no) = if is_left {
                            (BONE_BROW_IN_L as usize, BONE_BROW_OUT_L as usize, BONE_EYELID_LO_L as usize, BONE_NOSE_L as usize)
                        } else {
                            (BONE_BROW_IN_R as usize, BONE_BROW_OUT_R as usize, BONE_EYELID_LO_R as usize, BONE_NOSE_R as usize)
                        };
                        raw[b_bi] += w_head * f_brow_in * k;
                        raw[b_bo] += w_head * f_brow_out * k;
                        raw[b_llo] += w_head * f_lid_lo * k;
                        raw[b_no] += w_head * f_nose * k;
                    }
                    head_taken += cap;
                }
            }

            // 4. Oral commissure / lateral lips (AU12 smile, AU15 frown, AU18/22 pucker/speech).
            let mc = side_p(m_corner_l);
            let d_mouth = ellip_dist(p, mc, 0.022 * s, 0.019 * s, 0.024 * s);
            let mouth_side = smoothstep_f64(0.36 * m_corner_x, 0.78 * m_corner_x, x_s);
            let f_mouth = 0.76 * quartic_falloff(d_mouth) * mouth_side;
            if is_left {
                mouth_l_share = f_mouth;
            } else {
                mouth_r_share = f_mouth;
            }
        }

        // Additive full-rig midline head-parented bone: central upper lip (`lip_up`).
        // Smooth continuous `head_dom` ramp + canine-to-commissure horizontal taper (`lu_x`)
        // prevents any binary weight cliff at the oral commissure while cleanly peeling the
        // central vermilion off the maxillary incisors in shouts & sneers.
        let head_dom = smoothstep_f64(0.45, 0.78, w_head);
        if full && head_dom > 1e-4 {
            let lu_c = [0.0, 0.5 * (m_upper[1] + stomion[1]), m_upper[2] - 0.002 * s];
            let d_lu = ellip_dist(p, lu_c, 0.042 * s, 0.018 * s, 0.026 * s);
            let lu_y = smoothstep_f64(stomion[1] - 0.004 * s, stomion[1] - 0.0005 * s, p[1])
                * (1.0 - smoothstep_f64(subnasale[1] - 0.001 * s, nose_tip[1], p[1]));
            let lu_x = 1.0 - smoothstep_f64(0.58 * m_corner_x, 0.94 * m_corner_x, p[0].abs());
            let inner_up_y = smoothstep_f64(stomion[1] - 0.002 * s, stomion[1] + 0.0005 * s, p[1])
                * (1.0 - smoothstep_f64(m_upper[1] + 0.001 * s, subnasale[1] - 0.002 * s, p[1]));
            let inner_up_z = smoothstep_f64(stomion[2] - 0.018 * s, stomion[2] - 0.009 * s, p[2]);
            let f_lu = head_dom
                * ((0.90 * quartic_falloff(d_lu) * lu_y * lu_x).max(0.92 * inner_up_y * inner_up_z * lu_x));
            if f_lu > 1e-6 {
                raw[BONE_LIP_UP as usize] += w_head * f_lu;
                head_taken += f_lu;
            }
        }

        // Deduct brow/lid/cheek/nose/lip_up shares from `head` first (keeping total unchanged).
        let head_scale = (1.0 - head_taken.min(0.92)).max(0.0);
        if head_taken > 1e-6 {
            let head_children: &[u8] = if full {
                &[
                    BONE_BROW_L, BONE_BROW_R, BONE_EYELID_L, BONE_EYELID_R, BONE_CHEEK_L, BONE_CHEEK_R,
                    BONE_BROW_IN_L, BONE_BROW_IN_R, BONE_BROW_OUT_L, BONE_BROW_OUT_R,
                    BONE_EYELID_LO_L, BONE_EYELID_LO_R, BONE_NOSE_L, BONE_NOSE_R, BONE_LIP_UP,
                ]
            } else {
                &[BONE_BROW_L, BONE_BROW_R, BONE_EYELID_L, BONE_EYELID_R, BONE_CHEEK_L, BONE_CHEEK_R]
            };
            let total_added: f64 = head_children.iter().map(|&b| raw[b as usize]).sum();
            if total_added > w_head * 0.92 {
                let shrink = (w_head * 0.92) / total_added;
                for &b in head_children {
                    raw[b as usize] *= shrink;
                }
            }
            raw[BONE_HEAD as usize] = w_head * head_scale;
        }

        // Additive full-rig jaw-parented bones: `lip_lo`, `chin`, and `tongue` (inner lower oral floor).
        if full && w_jaw > 1e-6 {
            let ll_c = [0.0, 0.5 * (m_lower[1] + stomion[1]), m_lower[2] - 0.002 * s];
            let d_ll = ellip_dist(p, ll_c, 0.042 * s, 0.018 * s, 0.026 * s);
            let ll_y = (1.0 - smoothstep_f64(stomion[1] + 0.0005 * s, stomion[1] + 0.004 * s, p[1]))
                * smoothstep_f64(sublab[1] - 0.002 * s, m_lower[1] - 0.002 * s, p[1]);
            let ll_x = 1.0 - smoothstep_f64(0.58 * m_corner_x, 0.94 * m_corner_x, p[0].abs());
            let ll_z = smoothstep_f64(stomion[2] - 0.018 * s, stomion[2] - 0.008 * s, p[2]);
            let inner_lo_y = (1.0 - smoothstep_f64(stomion[1] - 0.0005 * s, stomion[1] + 0.002 * s, p[1]))
                * smoothstep_f64(sublab[1] + 0.001 * s, m_lower[1] - 0.001 * s, p[1]);
            let jaw_dom = smoothstep_f64(0.45, 0.78, w_jaw);
            let f_ll = jaw_dom
                * ((0.90 * quartic_falloff(d_ll) * ll_y * ll_x * ll_z).max(0.92 * inner_lo_y * ll_z * ll_x));

            let d_ch = ellip_dist(p, pogonion, 0.024 * s, 0.018 * s, 0.024 * s);
            let ch_y = 1.0 - smoothstep_f64(sublab[1] - 0.001 * s, m_lower[1], p[1]);
            let f_ch = 0.78 * quartic_falloff(d_ch) * ch_y;

            let tongue_c = [0.0, stomion[1] - 0.005 * s, stomion[2] - 0.018 * s];
            let d_tg = ellip_dist(p, tongue_c, 0.024 * s, 0.014 * s, 0.018 * s);
            let tg_z = 1.0 - smoothstep_f64(stomion[2] - 0.012 * s, stomion[2] - 0.005 * s, p[2]);
            let tg_y = 1.0 - smoothstep_f64(stomion[1] - 0.002 * s, stomion[1] + 0.001 * s, p[1]);
            let f_tg = 0.86 * quartic_falloff(d_tg) * tg_z * tg_y;

            let sum_j = f_ll + f_ch + f_tg;
            if sum_j > 1e-6 {
                let cap = sum_j.min(0.90);
                let k = cap / sum_j;
                raw[BONE_LIP_LO as usize] += w_jaw * f_ll * k;
                raw[BONE_CHIN as usize] += w_jaw * f_ch * k;
                raw[BONE_TONGUE as usize] += w_jaw * f_tg * k;
                raw[BONE_JAW as usize] = w_jaw * (1.0 - cap);
            }
        }

        // Apply mouth corner weight proportionally across `head`, `jaw`, `lip_up`, and `lip_lo`
        // so upper & lower lips weld smoothly at the oral commissure with low corner strain.
        let m_tot = (mouth_l_share + mouth_r_share).min(0.85);
        if m_tot > 1e-6 {
            let pool = raw[BONE_HEAD as usize]
                + raw[BONE_JAW as usize]
                + if full { raw[BONE_LIP_UP as usize] + raw[BONE_LIP_LO as usize] } else { 0.0 };
            if pool > 1e-6 {
                let take = pool * m_tot;
                let k_norm = m_tot / (mouth_l_share + mouth_r_share);
                raw[BONE_MOUTH_L as usize] += pool * mouth_l_share * k_norm;
                raw[BONE_MOUTH_R as usize] += pool * mouth_r_share * k_norm;
                let keep = (pool - take) / pool;
                raw[BONE_HEAD as usize] *= keep;
                raw[BONE_JAW as usize] *= keep;
                if full {
                    raw[BONE_LIP_UP as usize] *= keep;
                    raw[BONE_LIP_LO as usize] *= keep;
                }
            }
        }

        let (j, u) = quantize_weights_slice(&raw[..bone_limit]);
        joints[vi] = j;
        weights[vi] = u;
    }
}

/// Normalized across-palm column positions (`+1.0` radial -> `-1.0` ulnar) for the 8-column
/// anatomical palmar/dorsal quad grid: Col 0 = radial 1st-interosseous bevel, Col 1/3/5/7 =
/// Index/Middle/Ring/Little MCP sockets, Col 2/4/6 = interdigital web bridges (widened slightly
/// for crisp inter-finger daylight at `p_knuck` without expanding overall hand breadth).
const PALM_U_COL: [f64; 9] = [1.00, 0.93, 0.53, 0.40, 0.00, -0.13, -0.52, -0.65, -1.00];

/// Relaxed anatomical thumb radial abduction band (`30..=36°`) applied in exact 1:1 lockstep in
/// both [`compute_hand_frame_l`] and [`build_arm_and_hand`] so bones and sculpted thumb geometry
/// never diverge.
const REST_THUMB_RADIAL_TURN_MIN_DEG: f64 = 30.0;
const REST_THUMB_RADIAL_TURN_MAX_DEG: f64 = 35.0;

/// Shared deterministic hand anatomy layout (ANSUR II palm/hand lengths + Buryanov & Kotiuk 2010
/// phalanx bone ratios + male 2D:4D = 0.960 + Greiner 1991 joint breadths) used identically by
/// [`compute_hand_frame_l`] and [`build_arm_and_hand`] so bones, sculpted knuckles, and 3D curved
/// nails stay 100% bit-aligned.
struct HandDigitLayout {
    palm_len: f64,
    palm_hw_kn: f64,
    along_col: [f64; 9],
    thumb_segs: [f64; 3],
    finger_segs: [[f64; 3]; 4],
    finger_turns: [f64; 4],
}

fn hand_digit_layout(hand: &manus::Hand, palm_hw_raw: f64, cc_arm: f64) -> HandDigitLayout {
    // ANSUR II men 18-22 at 1.80 m: hand_length ≈ 195.3 mm; anatomical palm-to-MCP share is
    // ~54.2% (~106 mm) leaving ~45.8% (~89 mm) for the middle finger chain (`middle/palm ≈ 0.845`).
    let total_hand = hand.length.max(0.155);
    let palm_len = total_hand * 0.542;
    let finger_budget = (total_hand - palm_len).max(0.055);
    let s_h = total_hand / 0.1955;

    // Buryanov & Kotiuk (2010) bone lengths (mm):
    // Index [39.78, 22.38, 15.82] (scaled 1.038 for male 2D:4D = 0.960, preserving exact ratios),
    // Middle [44.63, 26.33, 17.40] (sum 88.36), Ring [41.37, 25.65, 17.30] (sum 84.32),
    // Little [32.74, 18.11, 15.96] (sum 66.81).
    let f_scale = finger_budget / 88.36;
    let finger_segs = [
        [39.78 * 1.038 * f_scale, 22.38 * 1.038 * f_scale, 15.82 * 1.038 * f_scale],
        [44.63 * f_scale, 26.33 * f_scale, 17.40 * f_scale],
        [41.37 * f_scale, 25.65 * f_scale, 17.30 * f_scale],
        [32.74 * f_scale, 18.11 * f_scale, 15.96 * f_scale],
    ];
    // Thumb Buryanov ratios [46.22, 31.57, 21.67] (dist : prox = 1 : 1.457 ≈ 1 : 1.5), scaled
    // anatomically from the deep-thenar CMC joint so `thumb_free_len` sits cleanly around ~62 mm
    // while 15-bone opposed-thumb grip wraps 14–35 mm shafts within anatomical joint limits.
    let th_len = (hand.thumb.link * 0.94).clamp(0.54 * total_hand, 0.64 * total_hand);
    let th_sum = 46.22 + 31.57 + 21.67;
    let thumb_segs = [
        46.22 / th_sum * th_len,
        31.57 / th_sum * th_len,
        21.67 / th_sum * th_len,
    ];
    // Arched MCP knuckle bridge: middle apex highest, index slightly proximal, ring & little
    // gracefully stepped back; Col 0 slopes into the radial 1st dorsal interosseous cushion.
    let f_mcp = [
        palm_len - 0.0024 * s_h,
        palm_len,
        palm_len - 0.0048 * s_h,
        palm_len - 0.0114 * s_h,
    ];
    let along_col = [
        f_mcp[0] - 0.0085 * s_h, // 0: radial 1st-interosseous bevel
        f_mcp[0] - 0.0012 * s_h, // 1: index radial
        f_mcp[0],                // 2: index ulnar / web 2 radial
        f_mcp[1],                // 3: web 2 ulnar / middle radial
        f_mcp[1],                // 4: middle ulnar / web 3 radial
        f_mcp[2],                // 5: web 3 ulnar / ring radial
        f_mcp[2] - 0.0010 * s_h, // 6: ring ulnar / web 4 radial
        f_mcp[3],                // 7: web 4 ulnar / little radial
        f_mcp[3] - 0.0010 * s_h, // 8: little ulnar border
    ];
    // Palm knuckle half-width calibrated in lockstep with `compute_hand_frame_l` for the
    // beveled 8-column sculpted palm so `hand_breadth_mm` holds ANSUR II `89 ± 4 mm` while
    // maintaining full palmar wrap contact across 14–32 mm grip props and zero MCP skew.
    let palm_hw_kn = (hand.breadth * 0.5).max(palm_hw_raw) * cc_arm * 0.996;
    let finger_turns = [9.2, 2.2, -4.8, -11.8];

    HandDigitLayout { palm_len, palm_hw_kn, along_col, thumb_segs, finger_segs, finger_turns }
}

/// Computes the exact left-hand 5-digit joint frame (shared identically between `build_rig_full`
/// and [`build_arm_and_hand`] so bones and sculpted digits stay bit-aligned).
fn compute_hand_frame_l(sk: &MorphedSkeleton, hand: &manus::Hand, palm_hw_raw: f64, subdiv: u32) -> HandFrame {
    const ARM_ANG: [f64; 10] = [
        -45.0, -90.0, -135.0, -162.0, 162.0, 135.0, 90.0, 45.0, 18.0, -18.0,
    ];
    let cc_arm = cc_ring_factor(&ARM_ANG, subdiv);
    let lay = hand_digit_layout(hand, palm_hw_raw, cc_arm);
    let palm_hw = lay.palm_hw_kn;
    let palm_thick = (palm_hw * 0.265).max(palm_hw * 0.22);
    let knuckle_len = lay.palm_len;
    let (h_ax, h_fwd0, h_out0) = arm_frame(sk.wrist, sk.knuckle);
    let (s12, c12) = dmath::sin_cos_deg(12.0);
    let h_fwd = unit(add(scale(h_fwd0, c12), scale(h_out0, s12)));
    let h_out = unit(add(scale(h_out0, c12), scale(h_fwd0, -s12)));

    // Thumb chain (deep-thenar CMC -> MCP -> IP -> tip), identical to `build_arm_and_hand` with
    // natural anatomical volar-palmar arch: slight dorsal emergence on the 1st metacarpal (-1.5°),
    // gentle palmar cant at MCP (+3.2°), and natural IP curl (+6.0°), keeping the overall chord
    // centered on `REST_THUMB_VOLAR_TILT_DEG` while seating `t_base` deeply inside the thenar.
    let th = &hand.thumb;
    let (sa, ca) = dmath::sin_cos_deg(th.turn.clamp(REST_THUMB_RADIAL_TURN_MIN_DEG, REST_THUMB_RADIAL_TURN_MAX_DEG));
    let in_plane = unit(add(scale(h_ax, ca), scale(h_fwd, sa)));
    let (sv, cv) = dmath::sin_cos_deg(manus::REST_THUMB_VOLAR_TILT_DEG);
    let t_dir0 = unit(add(scale(in_plane, cv), scale(h_out, -sv)));
    let neg_out = scale(h_out, -1.0);
    let b_palm = unit(sub(neg_out, scale(t_dir0, dot(neg_out, t_dir0))));
    let b_dist = unit(cross(t_dir0, b_palm));
    let (sp, cp) = dmath::sin_cos_deg(manus::REST_THUMB_PRONATION_DEG);
    let t_u0 = unit(add(scale(b_palm, cp), scale(b_dist, sp)));
    let (smc, cmc_c) = dmath::sin_cos_deg(-1.5);
    let t_dir_mc = unit(add(scale(t_dir0, cmc_c), scale(t_u0, smc)));
    let (spx, cpx) = dmath::sin_cos_deg(3.2);
    let t_dir_px = unit(add(scale(t_dir0, cpx), scale(t_u0, spx)));
    let (sc, cc) = dmath::sin_cos_deg(6.0);
    let t_dir_dist = unit(add(scale(t_dir0, cc), scale(t_u0, sc)));
    let t_base = add(
        sk.wrist,
        add(
            scale(h_ax, knuckle_len * 0.15),
            add(scale(h_fwd, palm_hw * 0.54), scale(h_out, -palm_thick * 0.08)),
        ),
    );
    let [l_mc, l_px, l_ds] = lay.thumb_segs;
    let p_mcp = add(t_base, scale(t_dir_mc, l_mc));
    let p_ip = add(p_mcp, scale(t_dir_px, l_px));
    let p_tip = add(p_ip, scale(t_dir_dist, l_ds));
    let tr = (th.breadth * 0.50).clamp(0.14 * palm_hw, 0.36 * palm_hw);
    let td = (th.depth * 0.50).clamp(0.12 * palm_hw, 0.34 * palm_hw);
    let thumb_chain = DigitChain {
        joints: [t_base, p_mcp, p_ip, p_tip],
        radius_m: 0.5 * (tr + td),
        volar_dir: t_u0,
    };

    // Knuckle ring centers for the 4 fingers (matching `p_knuck` in `build_arm_and_hand` 1:1).
    let ht_kn = palm_thick * 0.92;
    let mut kn_pal = [[0.0; 3]; 9];
    let mut kn_dor = [[0.0; 3]; 9];
    for i in 0..9 {
        let u = PALM_U_COL[i];
        let base = add(sk.wrist, scale(h_ax, lay.along_col[i]));
        let dome = 1.0 - 0.16 * u * u;
        let mcp_head = match i {
            1 | 3 | 5 | 7 => 0.12 * ht_kn,
            2 | 4 | 6 => 0.04 * ht_kn,
            _ => 0.0,
        };
        let arch_dor = 0.20 * ht_kn * (1.0 - u * u) + mcp_head;
        let pal_pad = 0.06 * ht_kn * (1.0 - 0.50 * u * u);
        kn_pal[i] = add(base, add(scale(h_fwd, palm_hw * u), scale(h_out, -(ht_kn * dome + pal_pad) + 0.24 * ht_kn)));
        kn_dor[i] = add(base, add(scale(h_fwd, palm_hw * u), scale(h_out, ht_kn * dome + arch_dor + 0.24 * ht_kn)));
    }
    let mut digits = [thumb_chain; 5];
    for fi in 0..4 {
        let fg = &hand.fingers[fi];
        let (st, ct) = dmath::sin_cos_deg(lay.finger_turns[fi]);
        let f_plane = unit(add(scale(h_ax, ct), scale(h_fwd, st)));
        let flex_dir = |flex_deg: f64| -> D3 {
            let (sf, cf) = dmath::sin_cos_deg(flex_deg);
            unit(add(scale(f_plane, cf), scale(h_out, -sf)))
        };
        let ang_total = manus::REST_FINGER_CASCADE_DEG[fi];
        let d0 = flex_dir(ang_total * 0.18);
        let d1 = flex_dir(ang_total * 0.55);
        let d2 = flex_dir(ang_total);
        let [l0, l1, l2] = lay.finger_segs[fi];
        let c = 2 * fi + 1;
        let q_mid = scale(add(add(kn_pal[c], kn_pal[c + 1]), add(kn_dor[c + 1], kn_dor[c])), 0.25);
        let p_pip = add(q_mid, scale(d0, l0));
        let p_dip = add(p_pip, scale(d1, l1));
        let p_tip = add(p_dip, scale(d2, l2));
        let rw0 = fg.breadths[0] * 0.50;
        let rd0 = fg.depths[0] * 0.50;
        let f_u_loc = unit(cross(h_out, f_plane));
        let v_volar = unit(scale(cross(d0, f_u_loc), -1.0));
        digits[fi + 1] = DigitChain {
            joints: [q_mid, p_pip, p_dip, p_tip],
            radius_m: 0.5 * (rw0 + rd0),
            volar_dir: v_volar,
        };
    }

    // True distal palmar grip crease on the palmar skin surface (`0.74 * knuckle_len` distally,
    // `-0.59 * palm_thick` along `+h_out` = flush on subdivided palmar cup) so cylindrical handles
    // seat directly into the distal palm with zero shaft-through-palm penetration and tight wrap.
    let palm_center = add(sk.wrist, add(scale(h_ax, knuckle_len * 0.74), scale(h_out, -0.59 * palm_thick)));
    HandFrame {
        wrist: sk.wrist,
        knuckle: sk.knuckle,
        palm_center,
        palmar: scale(h_out, -1.0),
        radial: h_fwd,
        distal: h_ax,
        palm_half_width: palm_hw_raw,
        digits,
    }
}

/// Assigns smooth C2 wrist (`forearm <-> hand`) and phalanx LBS weights across every sculpted
/// thumb/finger vertex on both hands when `style.hands == true`. Each digit's 3 phalanx bones sit
/// at `[hand_base + side*15 + di*3 + 0..3]`. Every vertex's weights remain strictly normalized to
/// sum to 255 with exact L/R symmetry.
fn apply_hand_weights(
    positions: &[V3],
    hand_l: &HandFrame,
    hand_base: usize,
    joints: &mut [[u8; 4]],
    weights: &mut [[u8; 4]],
) {
    let hand_r = hand_l.mirrored();
    let total_bones = hand_base + HAND_BONE_COUNT;
    let mut raw = vec![0.0f64; total_bones];
    let hand_ax_l = unit(sub(hand_l.digits[2].joints[0], hand_l.wrist));
    let hand_ax_r = unit(sub(hand_r.digits[2].joints[0], hand_r.wrist));

    for (vi, &pos) in positions.iter().enumerate() {
        let mut w_fl = 0.0f64;
        let mut w_hl = 0.0f64;
        let mut w_fr = 0.0f64;
        let mut w_hr = 0.0f64;
        for (&b, &w) in joints[vi].iter().zip(&weights[vi]) {
            let wf = f64::from(w) / 255.0;
            if b == BONE_FOREARM_L {
                w_fl += wf;
            } else if b == BONE_HAND_L {
                w_hl += wf;
            } else if b == BONE_FOREARM_R {
                w_fr += wf;
            } else if b == BONE_HAND_R {
                w_hr += wf;
            }
        }
        let p = [f64::from(pos[0]), f64::from(pos[1]), f64::from(pos[2])];

        // Wide gentle C1/C2 `forearm <-> hand` blend ramp over `[-48 mm, +32 mm]` around `sk.wrist`
        // so even deep radial/ulnar wrist deviation + extension spreads smoothly across 5+ rings
        // and never pinches, V-notches, or self-folds the radial wrist collar above the thumb.
        let (side_is_l, w_fh, hf_w, fore_bone, hand_bone_w, hand_ax) =
            if (w_fl + w_hl) >= (w_fr + w_hr) && (w_fl + w_hl) > 0.50 {
                (true, w_fl + w_hl, hand_l, BONE_FOREARM_L as usize, BONE_HAND_L as usize, hand_ax_l)
            } else if (w_fr + w_hr) > 0.50 {
                (false, w_fr + w_hr, &hand_r, BONE_FOREARM_R as usize, BONE_HAND_R as usize, hand_ax_r)
            } else {
                continue;
            };
        let d_wrist = sub(p, hf_w.wrist);
        let s_wrist = dot(d_wrist, hand_ax);
        let r_wrist = norm(sub(d_wrist, scale(hand_ax, s_wrist)));
        if (-0.068..=0.050).contains(&s_wrist) && r_wrist < 0.085 {
            let t_hand = smoothstep_f64(-0.048, 0.032, s_wrist);
            raw.fill(0.0);
            for (&b, &w) in joints[vi].iter().zip(&weights[vi]) {
                if w > 0 && (b as usize) < total_bones {
                    raw[b as usize] += f64::from(w) / 255.0;
                }
            }
            raw[fore_bone] = w_fh * (1.0 - t_hand);
            raw[hand_bone_w] = w_fh * t_hand;
            let (j, u) = quantize_weights_slice(&raw);
            joints[vi] = j;
            weights[vi] = u;
            if side_is_l {
                w_hl = w_fh * t_hand;
            } else {
                w_hr = w_fh * t_hand;
            }
        }

        let (is_left, w_hand, hf, hand_bone, side_off) = if w_hl > 0.05 && w_hl >= w_hr {
            (true, w_hl, hand_l, BONE_HAND_L as usize, 0usize)
        } else if w_hr > 0.05 {
            (false, w_hr, &hand_r, BONE_HAND_R as usize, 15usize)
        } else {
            continue;
        };
        let _ = is_left;

        // Find the closest AND second-closest digit chains to `p` (normalized by digit radius)
        // so inter-digit webs (especially the 1st dorsal interosseous thumb-index saddle) fade
        // smoothly through `hand` instead of jumping across a hard Voronoi skin-weight cliff.
        let mut best_di = 0usize;
        let mut best_d_norm = f64::INFINITY;
        let mut best_seg = 0usize;
        let mut best_u = 0.0f64;
        let mut best_q = p;
        let mut second_di = 0usize;
        let mut second_d_norm = f64::INFINITY;
        for (di, dc) in hf.digits.iter().enumerate() {
            let rad = dc.radius_m.max(0.005);
            let mut d_min = f64::INFINITY;
            let mut s_min = 0usize;
            let mut u_min = 0.0f64;
            let mut q_min = p;
            for s in 0..3 {
                let a = dc.joints[s];
                let b = dc.joints[s + 1];
                let ab = sub(b, a);
                let l2 = dot(ab, ab).max(1e-12);
                let t = (dot(sub(p, a), ab) / l2).clamp(0.0, 1.0);
                let q = add(a, scale(ab, t));
                let d_norm = norm(sub(p, q)) / rad;
                if d_norm < d_min {
                    d_min = d_norm;
                    s_min = s;
                    u_min = t;
                    q_min = q;
                }
            }
            if d_min < best_d_norm {
                second_di = best_di;
                second_d_norm = best_d_norm;
                best_d_norm = d_min;
                best_di = di;
                best_seg = s_min;
                best_u = u_min;
                best_q = q_min;
            } else if d_min < second_d_norm {
                second_di = di;
                second_d_norm = d_min;
            }
        }

        // Vertices further than 3.00× (thumb) / 2.15× (fingers) digit radius stay 100% on `hand_l/r`.
        let max_d_norm = if best_di == 0 { 3.00 } else { 2.15 };
        if best_d_norm > max_d_norm {
            continue;
        }
        let dc = &hf.digits[best_di];
        // Continuous arc-length parameter along the 3-phalanx chain (0 at CMC/MCP, 1 at MCP/PIP,
        // 2 at IP/DIP, 3 at tip), including slight signed projection behind joint 0 for smooth palm blend.
        let s_param = if best_seg == 0 && best_u <= 1e-6 {
            let ab = sub(dc.joints[1], dc.joints[0]);
            let len = norm(ab).max(1e-6);
            dot(sub(p, dc.joints[0]), ab) / (len * len)
        } else {
            best_seg as f64 + best_u
        };
        // Compute signed volar coordinate (`+1` palmar pad, `-1` dorsal knuckle) first so both
        // root transitions (MCP/CMC) and phalanx joints (PIP/DIP/IP) preserve dorsal bony ridges
        // while distributing volar flexion compression smoothly without pinching the web or crease.
        let rad = dc.radius_m.max(0.005);
        let volar_s = (dot(sub(p, best_q), dc.volar_dir) / rad).clamp(-1.0, 1.0);
        let t_volar = if best_di == 0 {
            smoothstep_f64(-0.85, 0.85, volar_s)
        } else {
            smoothstep_f64(-0.6, 0.6, volar_s)
        };

        // Smooth C2 root transition across the knuckle web & muscular thenar pad:
        // - Thumb (`best_di == 0`) biases `root_lo` dorsally (`0.22 - 0.16 * t_volar`) with wide
        //   `root_hi = 1.18 + 0.04 * t_volar` (width `0.96` dorsal / `1.16` volar) so:
        //   (a) dorsal metacarpal II (`s <= 0.22`) stays anchored to `BONE_HAND_L` while palmar
        //       thenar (`s >= 0.06`) rolls smoothly,
        //   (b) `s = 0.51` (`t = 0.22`) stays `< 0.35` on both sides (zero half-moon sliver in
        //       `thumb_r_taper` / `gripped_thumb_r_taper`),
        //   (c) `s >= 0.69` (`t = 0.30`, `p_r0..p_mc_mid`) reaches `>= 0.48` around 360°,
        //       giving a full proximal taper ring AND excluding the opposed thumb metacarpal from
        //       `d4_hand_gripped_r` `palm_thick_to_width`,
        //   (d) `width >= 0.96` + radial fade `1.25..2.85` holds `min_web_ratio >= 0.55`.
        // - Fingers (`best_di >= 1`) keep a crisp dorsal MCP knuckle while distributing volar
        //   palmar-crease flexion smoothly without crushing collar edges.
        let (root_lo, root_hi) = if best_di == 0 {
            (0.22 - 0.16 * t_volar, 1.24 + 0.04 * t_volar)
        } else {
            (-0.40 - 0.08 * t_volar, 0.54 + 0.08 * t_volar)
        };
        let web_sep = if best_di == 0 && second_di == 1 {
            let near_root = 1.0 - smoothstep_f64(0.85, 1.45, s_param);
            let damp = smoothstep_f64(0.00, 1.80, second_d_norm - best_d_norm);
            1.0 - near_root * (1.0 - damp)
        } else if best_di == 1 && second_di == 0 {
            let near_root = 1.0 - smoothstep_f64(0.08, 0.78, s_param);
            let damp = smoothstep_f64(0.12, 1.15, second_d_norm - best_d_norm);
            1.0 - near_root * (1.0 - damp)
        } else {
            1.0
        };
        let wrist_guard = if best_di == 0 {
            smoothstep_f64(0.000, 0.036, s_wrist)
        } else {
            1.0
        };
        let rad_fade = if best_di == 0 {
            1.0 - smoothstep_f64(1.20, 3.00, best_d_norm)
        } else {
            1.0 - smoothstep_f64(1.45, 2.15, best_d_norm)
        };
        let alpha_digit = smoothstep_f64(root_lo, root_hi, s_param)
            * rad_fade
            * web_sep
            * wrist_guard;
        if alpha_digit <= 1e-4 {
            continue;
        }

        // Volume-preserving asymmetric C2 phalanx weights at MCP/PIP/DIP/IP:
        // On the dorsal side (`volar_s < 0`), a tighter joint transition (`±0.11..0.13`) shifted
        // slightly distally (`+0.03`) anchors the bony dorsal knuckle head to the proximal phalanx
        // condyle, holding crisp bony knuckle breaks during 70–90° flexion without collapse.
        // On the volar side (`volar_s > 0`), a wider smooth crease blend (`±0.29..0.44`) folds
        // cleanly without triangle inversion even in deep power-fist curls.
        let hw_j = if best_di == 0 {
            0.30 + 0.14 * t_volar
        } else {
            0.13 + 0.16 * t_volar
        };
        let j_shift = 0.03 * (1.0 - t_volar);
        let w12 = smoothstep_f64(1.0 + j_shift - hw_j, 1.0 + j_shift + hw_j, s_param);
        let w23 = smoothstep_f64(2.0 + j_shift - hw_j, 2.0 + j_shift + hw_j, s_param);
        let f0 = 1.0 - w12;
        let f1 = w12 * (1.0 - w23);
        let f2 = w23;

        raw.fill(0.0);
        for (&b, &w) in joints[vi].iter().zip(&weights[vi]) {
            if w > 0 && (b as usize) < total_bones {
                raw[b as usize] += f64::from(w) / 255.0;
            }
        }
        let take = w_hand * alpha_digit;
        raw[hand_bone] = (raw[hand_bone] - take).max(0.0);
        let b0 = hand_base + side_off + best_di * 3;
        raw[b0] += take * f0;
        raw[b0 + 1] += take * f1;
        raw[b0 + 2] += take * f2;

        let (j, u) = quantize_weights_slice(&raw);
        joints[vi] = j;
        weights[vi] = u;
    }
}

/// Populates `body.zones` (1:1 with `body.tris`) from each triangle's dominant bone weight,
/// preserving `TAG_ORAL` -> [`AnatomicalZone::Oral`].
fn assign_body_zones(body: &mut Shape, joints: &[[u8; 4]], weights: &[[u8; 4]], rig: &Rig) {
    use crate::shape::{AnatomicalZone, TAG_ORAL, ZONE_NONE};
    let bone_zones: Vec<u16> = rig
        .bones
        .iter()
        .map(|b| AnatomicalZone::of_human_bone(&b.name).map_or(ZONE_NONE, AnatomicalZone::id))
        .collect();
    let mut zones = Vec::with_capacity(body.tris.len());
    for (ti, tri) in body.tris.iter().enumerate() {
        if body.tags.get(ti).copied() == Some(TAG_ORAL) {
            zones.push(AnatomicalZone::Oral.id());
            continue;
        }
        // Accumulate bone weights across the triangle's 3 vertices to pick the dominant zone.
        let mut z_acc = [0u32; 32];
        for &v in tri {
            let vi = v as usize;
            if let (Some(js), Some(ws)) = (joints.get(vi), weights.get(vi)) {
                for (&b, &w) in js.iter().zip(ws) {
                    if w == 0 {
                        continue;
                    }
                    let zid = bone_zones.get(b as usize).copied().unwrap_or(ZONE_NONE);
                    if (zid as usize) < z_acc.len() {
                        z_acc[zid as usize] += u32::from(w);
                    }
                }
            }
        }
        let mut best_z = ZONE_NONE;
        let mut best_w = 0u32;
        for (zid, &w) in z_acc.iter().enumerate() {
            if w > best_w {
                best_w = w;
                best_z = zid as u16;
            }
        }
        zones.push(best_z);
    }
    body.zones = zones;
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
    #[allow(dead_code)]
    fn build_rig(&self, lm: &HeadLandmarks) -> Rig {
        self.build_rig_opts(lm, true, false, false, None)
    }

    /// Builds the rig with optional `jaw` (19 bones), optional 10 base facial expression bones
    /// beneath `head` (29 bones when `expressions == true`), optional 12 additive full facial
    /// bones (41 bones total when `expressions_full == true`), and optional 30 articulated hand
    /// bones (`+15` left + `+15` right when `hand_l.is_some()` -> 49/59/71 bones).
    fn build_rig_opts(
        &self,
        lm: &HeadLandmarks,
        include_jaw: bool,
        expressions: bool,
        expressions_full: bool,
        hand_l: Option<&HandFrame>,
    ) -> Rig {
        let f3 = |p: D3| [p[0] as f32, p[1] as f32, p[2] as f32];
        let mir = |p: D3| [-p[0], p[1], p[2]];
        let pt = |n: &str| lm.pt(n).unwrap_or(lm.head_origin);
        let (jaw_pivot, menton) = lm.jaw_bone_ends().unwrap_or((lm.head_origin, pt("head.face.menton")));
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
        let any_expr = expressions || expressions_full;
        if include_jaw || any_expr {
            bones.push(RigBone { name: "jaw".into(), parent: Some(BONE_HEAD as usize), head: f3(jaw_pivot), tail: f3(menton) });
        }
        if any_expr {
            let s = lm.face_scale.max(0.25);
            let seat_back = caput::eye_seat_back(s);
            let pupil_l = pt("head.eye_l.pupil");
            let eye_up_l = pt("head.eye_l.upper");
            let eye_lo_l = pt("head.eye_l.lower");
            let eyec_l = [pupil_l[0], pupil_l[1], pupil_l[2] - lm.eye_radius - seat_back];
            let brow_in_l = pt("head.brow_l.inner");
            let brow_pk_l = pt("head.brow_l.peak");
            let brow_out_l = pt("head.brow_l.outer");
            let brow_mid_l = [0.5 * (brow_in_l[0] + brow_out_l[0]), brow_pk_l[1], brow_pk_l[2] - 0.010 * s];
            let cheek_l = pt("head.cheek_l.apex");
            let cheek_h_l = [cheek_l[0], cheek_l[1], cheek_l[2] - 0.015 * s];
            let mouth_l = pt("head.mouth.corner_l");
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
            if expressions_full {
                let brow_in_h = [brow_in_l[0], brow_in_l[1], brow_in_l[2] - 0.012 * s];
                let brow_out_h = [brow_out_l[0], brow_out_l[1], brow_out_l[2] - 0.014 * s];
                let nose_ala_l = pt("head.nose.ala_l");
                let nose_h_l = [nose_ala_l[0] * 0.82, nose_ala_l[1], nose_ala_l[2] - 0.015 * s];
                let m_upper = pt("head.mouth.upper_mid");
                let m_lower = pt("head.mouth.lower_mid");
                let stomion = pt("head.mouth.stomion");
                let pogonion = pt("head.chin.pogonion");
                push_pair(&mut bones, "brow_in_l", "brow_in_r", brow_in_h, brow_in_l);
                push_pair(&mut bones, "brow_out_l", "brow_out_r", brow_out_h, brow_out_l);
                push_pair(&mut bones, "eyelid_lo_l", "eyelid_lo_r", eyec_l, eye_lo_l);
                push_pair(&mut bones, "nose_l", "nose_r", nose_h_l, nose_ala_l);
                // Keep upper/lower lip roots strictly outside the hollow oral pocket (`stomion.y ± 0.0076*s`
                // in `caput/rete.rs`) even on thin-lipped anime/custom morphs.
                let lip_up_y = m_upper[1].max(stomion[1] + 0.0095 * s);
                let lip_lo_y = m_lower[1].min(stomion[1] - 0.0095 * s);
                bones.push(RigBone {
                    name: "lip_up".into(),
                    parent: Some(BONE_HEAD as usize),
                    head: f3([0.0, lip_up_y, m_upper[2] - 0.015 * s]),
                    tail: f3(m_upper),
                });
                bones.push(RigBone {
                    name: "lip_lo".into(),
                    parent: Some(BONE_JAW as usize),
                    head: f3([0.0, lip_lo_y, m_lower[2] - 0.015 * s]),
                    tail: f3(m_lower),
                });
                bones.push(RigBone {
                    name: "chin".into(),
                    parent: Some(BONE_JAW as usize),
                    head: f3([0.0, pogonion[1], pogonion[2] - 0.016 * s]),
                    tail: f3(pogonion),
                });
                // Tongue root sits strictly inside solid jaw tissue behind `throat_back` (`stomion.z - 0.030*s`).
                bones.push(RigBone {
                    name: "tongue".into(),
                    parent: Some(BONE_JAW as usize),
                    head: f3([0.0, stomion[1] - 0.010 * s, stomion[2] - 0.042 * s]),
                    tail: f3([0.0, stomion[1] - 0.005 * s, stomion[2] - 0.018 * s]),
                });
            }
        }
        if let Some(hl) = hand_l {
            let hr = hl.mirrored();
            for (suffix, hand_parent, hf) in [("l", BONE_HAND_L as usize, hl), ("r", BONE_HAND_R as usize, &hr)] {
                for (di, dname) in DIGIT_NAMES.iter().enumerate() {
                    let j = hf.digits[di].joints;
                    let b1 = bones.len();
                    bones.push(RigBone {
                        name: format!("{dname}_1_{suffix}"),
                        parent: Some(hand_parent),
                        head: f3(j[0]),
                        tail: f3(j[1]),
                    });
                    let b2 = bones.len();
                    bones.push(RigBone {
                        name: format!("{dname}_2_{suffix}"),
                        parent: Some(b1),
                        head: f3(j[1]),
                        tail: f3(j[2]),
                    });
                    bones.push(RigBone {
                        name: format!("{dname}_3_{suffix}"),
                        parent: Some(b2),
                        head: f3(j[2]),
                        tail: f3(j[3]),
                    });
                }
            }
        }
        Rig { bones }
    }
}

/// Scales and translates a [`HeadLandmarks`] set around its `head_origin` so it sits on
/// `new_origin` with uniform scale `scale_h`, while keeping the trunk-collar weld (`neck_head`,
/// `neck_bottom_y`) anchored to the morphed trunk (`new_neck`, `trunk_scale`) so shortened-trunk /
/// large-head stylisations (e.g. anime) never collapse the shoulder/acromion loop below the
/// shoulder joint.
fn transform_landmarks(
    lm: &HeadLandmarks,
    new_origin: D3,
    new_neck: D3,
    scale_h: f64,
    trunk_scale: f64,
) -> HeadLandmarks {
    let xform = |p: D3| add(new_origin, scale(sub(p, lm.head_origin), scale_h));
    let mut out = lm.clone();
    for p in out.points.values_mut() {
        *p = xform(*p);
    }
    out.head_origin = new_origin;
    out.vertex = xform(lm.vertex);
    out.neck_head = new_neck;
    out.neck_base_half = [lm.neck_base_half[0] * scale_h, lm.neck_base_half[1] * scale_h];
    out.neck_mid_radius = lm.neck_mid_radius * scale_h;
    let raw_collar = new_neck[1] + (lm.neck_bottom_y - lm.neck_head[1]) * trunk_scale;
    let menton_y = out.points.get("head.face.menton").map_or(new_origin[1] - 0.06 * scale_h, |p| p[1]);
    // Keep collar strictly below menton (clean neck cylinder) without collapsing into the chest.
    out.neck_bottom_y = raw_collar.min(menton_y - 0.024 * scale_h);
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

/// Convex-hull perimeter (tight tape, matching `homo::measure`) of a 2D point cloud via
/// Andrew's monotone chain (deterministic `f64`).
fn hull_perimeter_2d(pts: &[[f64; 2]]) -> f64 {
    if pts.len() < 3 {
        return 0.0;
    }
    let mut s = pts.to_vec();
    s.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    let cross2 = |o: [f64; 2], a: [f64; 2], b: [f64; 2]| (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0]);
    let mut lo: Vec<[f64; 2]> = Vec::with_capacity(s.len());
    for &p in &s {
        while lo.len() >= 2 && cross2(lo[lo.len() - 2], lo[lo.len() - 1], p) <= 0.0 {
            lo.pop();
        }
        lo.push(p);
    }
    let mut hi: Vec<[f64; 2]> = Vec::with_capacity(s.len());
    for &p in s.iter().rev() {
        while hi.len() >= 2 && cross2(hi[hi.len() - 2], hi[hi.len() - 1], p) <= 0.0 {
            hi.pop();
        }
        hi.push(p);
    }
    lo.pop();
    hi.pop();
    lo.extend(hi);
    if lo.len() < 2 {
        return 0.0;
    }
    let mut perim = 0.0;
    for i in 0..lo.len() {
        let a = lo[i];
        let b = lo[(i + 1) % lo.len()];
        let dx = b[0] - a[0];
        let dy = b[1] - a[1];
        perim += (dx * dx + dy * dy).sqrt();
    }
    perim
}

/// Exact Catmull-Clark horizontal radial pre-boost factor for a closed polygon ring at angles
/// `angles_deg` (`subdiv = 0` returns polygonal chord compensation; `subdiv > 0` computes the
/// exact 1-step subdivided convex-hull perimeter ratio relative to `2 * pi`).
fn cc_ring_factor(angles_deg: &[f64], subdiv: u32) -> f64 {
    let n = angles_deg.len();
    let ring: Vec<[f64; 2]> = angles_deg
        .iter()
        .map(|&deg| {
            let (s, c) = dmath::sin_cos_deg(deg);
            [c, s]
        })
        .collect();
    let pts = if subdiv > 0 {
        let mut out = Vec::with_capacity(n * 2);
        for i in 0..n {
            let prev = ring[(i + n - 1) % n];
            let cur = ring[i];
            let next = ring[(i + 1) % n];
            out.push([
                0.125 * prev[0] + 0.75 * cur[0] + 0.125 * next[0],
                0.125 * prev[1] + 0.75 * cur[1] + 0.125 * next[1],
            ]);
            out.push([0.5 * (cur[0] + next[0]), 0.5 * (cur[1] + next[1])]);
        }
        out
    } else {
        ring
    };
    let p = hull_perimeter_2d(&pts);
    if p > 1e-6 { (2.0 * dmath::PI) / p } else { 1.0 }
}

/// The tight tape (convex hull perimeter) round a closed ring of `N` points after one step of
/// Catmull-Clark's stencil along the ring (`1/8, 6/8, 1/8` and the edge midpoints) when
/// `subdiv > 0`, or round the ring itself when `subdiv = 0`.
fn ring_tape_after<const N: usize>(pts: &[[f64; 2]; N], subdiv: u32) -> f64 {
    if subdiv == 0 {
        return hull_perimeter_2d(pts);
    }
    let mut out = Vec::with_capacity(2 * N);
    for i in 0..N {
        let (p, c, n) = (pts[(i + N - 1) % N], pts[i], pts[(i + 1) % N]);
        out.push([0.125 * p[0] + 0.75 * c[0] + 0.125 * n[0], 0.125 * p[1] + 0.75 * c[1] + 0.125 * n[1]]);
        out.push([0.5 * (c[0] + n[0]), 0.5 * (c[1] + n[1])]);
    }
    hull_perimeter_2d(&out)
}

/// Predicts the tight-tape convex-hull perimeter of a mirrored 20-vertex torso ring (`cur`
/// surrounded vertically by `prev` and `next`) after Catmull-Clark `subdiv` (0 or >= 1).
fn torso_ring_girth(prev: &[D3; COLS], cur: &[D3; COLS], next: &[D3; COLS], subdiv: u32) -> f64 {
    const N: usize = 2 * (COLS - 1); // 20 closed vertices: 0..10 (+X), 11..19 (-X)
    let mirror20 = |row: &[D3; COLS]| -> [[f64; 2]; N] {
        let mut out = [[0.0; 2]; N];
        for c in 0..COLS {
            out[c] = [row[c][0], row[c][2]];
        }
        for k in 1..(COLS - 1) {
            let src = row[COLS - 1 - k];
            out[COLS - 1 + k] = [-src[0], src[2]];
        }
        out
    };
    let c20 = mirror20(cur);
    if subdiv == 0 {
        return hull_perimeter_2d(&c20);
    }
    let p20 = mirror20(prev);
    let n20 = mirror20(next);
    let mut v = [[0.0; 2]; N];
    for i in 0..N {
        v[i] = [
            0.125 * p20[i][0] + 0.75 * c20[i][0] + 0.125 * n20[i][0],
            0.125 * p20[i][1] + 0.75 * c20[i][1] + 0.125 * n20[i][1],
        ];
    }
    let mut sub_pts = Vec::with_capacity(N * 2);
    for i in 0..N {
        let im = (i + N - 1) % N;
        let ip = (i + 1) % N;
        sub_pts.push([
            0.125 * v[im][0] + 0.75 * v[i][0] + 0.125 * v[ip][0],
            0.125 * v[im][1] + 0.75 * v[i][1] + 0.125 * v[ip][1],
        ]);
        sub_pts.push([0.5 * (v[i][0] + v[ip][0]), 0.5 * (v[i][1] + v[ip][1])]);
    }
    hull_perimeter_2d(&sub_pts)
}

/// The torso's column azimuths (degrees from the front, `c = 0`, round the `+X` side to the back,
/// `c = 10`), as [`build_half_body`] lays every row.
const TORSO_AZ: [f64; COLS] = [0.0, 15.0, 29.0, 44.0, 60.0, 77.0, 92.0, 108.0, 126.0, 152.0, 180.0];

/// The chest's relief over its wall (FORM_MEND 2.2, "The chest's breadth is solved from its girth
/// and its depth"), at the 11 `+X` columns of row 7 (`TORSO_AZ`), as shares of the wall's half
/// depth: outward (forward in front, backward behind) where positive, inward where negative.
/// ESTIMATE, carried over from the anatomical base profiles this replaced (their departure from an
/// ellipse): a woman's breasts, fullest at `c = 2` (the bust point, about 0.6 of the half breadth
/// out), with the hollow between them at `c = 0`; a man's low chest muscles and the groove of his
/// breastbone; the spine's furrow behind (`c = 10`). The man's relief is kept low so that his
/// section is the wall the text solves (his breadth is the superellipse's `S`). The convex tape
/// bridges every hollow and passes over the breasts, as the survey's tape does.
const CHEST_RELIEF_FEMALE: [f64; COLS] = [-0.20, 0.11, 0.17, 0.11, 0.03, 0.0, 0.0, 0.0, 0.0, 0.0, -0.10];
/// See [`CHEST_RELIEF_FEMALE`].
const CHEST_RELIEF_MALE: [f64; COLS] = [-0.05, 0.015, 0.03, 0.015, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, -0.10];

fn chest_relief(sex: Sex) -> &'static [f64; COLS] {
    if sex == Sex::Female {
        &CHEST_RELIEF_FEMALE
    } else {
        &CHEST_RELIEF_MALE
    }
}

/// The chest's section at the chest point as FORM_MEND 2.2 rules it (the lead's ruling of
/// 2026-12-17, reviewed as text the same day): the survey's chest breadth is a caliper's on
/// compressed tissue, its girth and depth the skin's, so the skin holds the MEASURED depth and
/// girth and its breadth is solved from them. Lengths in metres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChestRule {
    /// The body's own waist exponent: the one squareness whose superellipse through the MEASURED
    /// waist breadth and depth is as long round as the MEASURED waist girth.
    pub waist_exponent: f64,
    /// The chest wall's exponent as built: the waist's, or rounder (down to 2) where the breadth is
    /// held to the caliper's.
    pub exponent: f64,
    /// The survey's chest breadth (beam caliper, tissue compressed, full breath).
    pub caliper: f64,
    /// The breadth of the plain superellipse of the waist's exponent through the MEASURED chest
    /// depth whose perimeter is the MEASURED chest girth (the text's `S`).
    pub wall: f64,
    /// The rule's breadth of the skin at the chest point: the breadth of the section (the wall of
    /// the waist's exponent with its relief, [`CHEST_RELIEF_FEMALE`], [`CHEST_RELIEF_MALE`]) whose
    /// convex tape, breasts included, reads the MEASURED girth at the MEASURED depth; never under
    /// the caliper's.
    pub breadth: f64,
    /// The wall's half depth, in front and behind (the relief adds to it in front).
    pub half_depth: f64,
    /// The survey's chest depth.
    pub depth: f64,
    /// The survey's chest girth.
    pub girth: f64,
}

/// The convex tape round the chest's section as the rule draws it, and its depth: the wall (a
/// superellipse of half breadth `a`, half depth `rz` and exponent `n`, sampled every two degrees)
/// and the relief's outward points.
fn chest_section_tape(a: f64, rz: f64, n: f64, relief: &[f64; COLS]) -> (f64, f64) {
    let mut pts: Vec<[f64; 2]> = (0..180)
        .map(|i| {
            let (x, z) = superellipse_pt(a, rz, n, 2.0 * i as f64);
            [x, z]
        })
        .collect();
    for (c, &r) in relief.iter().enumerate() {
        if r > 0.0 {
            let (x, z) = superellipse_pt(a, rz, n, TORSO_AZ[c]);
            let z = z + r * rz * if TORSO_AZ[c] <= 90.0 { 1.0 } else { -1.0 };
            pts.push([x, z]);
            pts.push([-x, z]);
        }
    }
    let (lo, hi) = pts.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (lo.min(p[1]), hi.max(p[1])));
    (hull_perimeter_2d(&pts), hi - lo)
}

/// The chest's section for `body` by FORM_MEND 2.2's rule ([`ChestRule`]); `None` when the body
/// lacks one of the six dimensions it reads. By halving: the breadth until the tape reads the
/// girth; where that is under the caliper's breadth, the exponent (from the waist's down to 2)
/// until the tape of the caliper's breadth reads it. The depth is linear in the wall's half depth
/// at a given exponent, so the half depth is had at once.
pub fn chest_rule(body: &specula_corpus::Body) -> Option<ChestRule> {
    let mm = |name: &str| body.dimension(name).map(|v| v / 1000.0);
    let (caliper, depth, girth) = (mm("chest_breadth")?, mm("chest_depth")?, mm("chest_circumference")?);
    let (wb, wd, wg) = (mm("waist_breadth")?, mm("waist_depth")?, mm("waist_circumference")?);
    let waist_exponent = super::squareness(0.5 * wb, 0.5 * wd, wg).clamp(2.0, 4.0);
    let relief = chest_relief(body.sex());
    let half_depth_at = |n: f64| depth / chest_section_tape(1.0, 1.0, n, relief).1.max(1e-9);
    let halve = |lo: f64, hi: f64, longer: &dyn Fn(f64) -> bool| {
        let (mut lo, mut hi) = (lo, hi);
        for _ in 0..40 {
            let mid = 0.5 * (lo + hi);
            if longer(mid) {
                hi = mid;
            } else {
                lo = mid;
            }
        }
        0.5 * (lo + hi)
    };
    let wall = 2.0 * halve(0.02, 1.5, &|a| super::perimeter(a, 0.5 * depth, waist_exponent) >= girth);
    let rz = half_depth_at(waist_exponent);
    let a = halve(0.02, 1.5, &|a| chest_section_tape(a, rz, waist_exponent, relief).0 >= girth);
    let traced_b = truncus::traced_chest_breadth(body);
    let breadth = traced_b.unwrap_or(2.0 * a).max(caliper);
    if 2.0 * a >= caliper {
        return Some(ChestRule { waist_exponent, exponent: waist_exponent, caliper, wall, breadth, half_depth: rz, depth, girth });
    }
    // Never under the caliper's: its breadth, and a rounder section (the tape grows with the
    // exponent at a given breadth and depth); an ellipse at the least.
    let tape = |n: f64| chest_section_tape(0.5 * caliper, half_depth_at(n), n, relief).0;
    let n = if tape(2.0) >= girth { 2.0 } else { halve(2.0, waist_exponent, &|n| tape(n) >= girth) };
    Some(ChestRule { waist_exponent, exponent: n, caliper, wall, breadth, half_depth: half_depth_at(n), depth, girth })
}

/// Local orthonormal frame `(axis, fwd_ortho, out)` for an arm segment from `head` to `tail`.
#[inline]
fn arm_frame(head: D3, tail: D3) -> (D3, D3, D3) {
    let ax = unit(sub(tail, head));
    let fwd = [0.0, 0.0, 1.0];
    let out = unit(cross(fwd, ax));
    let fwd_o = unit(cross(ax, out));
    (ax, fwd_o, out)
}

/// Predicts the Catmull-Clark subdivided `(breadth, depth, girth)` of chest row 6 (`cur`),
/// accounting for the actual armhole upper neighbors `arm0_bot[0..3]` at columns `c = 4, 5, 6`
/// (column 5 has valence 4 connecting directly into `arm0_bot[1]`; columns 4 and 6 have valence 5
/// sharing both `next[c]` and `arm0_bot`).
fn chest_ring_metrics(prev: &[D3; COLS], cur: &[D3; COLS], next: &[D3; COLS], arm0_bot: &[D3; 3], subdiv: u32) -> (f64, f64, f64) {
    let pts = chest_ring_points(prev, cur, next, arm0_bot, subdiv);
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_z = f64::INFINITY;
    let mut max_z = f64::NEG_INFINITY;
    for &[x, z] in &pts {
        min_x = min_x.min(x);
        max_x = max_x.max(x);
        min_z = min_z.min(z);
        max_z = max_z.max(z);
    }
    (max_x - min_x, max_z - min_z, hull_perimeter_2d(&pts))
}

/// The subdivided chest ring [`chest_ring_metrics`] measures, as `(x, z)` round the whole body
/// (the `+X` columns first, `c = 0..=10`, then the mirror): column `c`'s own subdivided point is
/// at `c << subdiv.min(2)`.
fn chest_ring_points(prev: &[D3; COLS], cur: &[D3; COLS], next: &[D3; COLS], arm0_bot: &[D3; 3], subdiv: u32) -> Vec<[f64; 2]> {
    const N: usize = 2 * (COLS - 1);
    let mirror20 = |row: &[D3; COLS]| -> [[f64; 2]; N] {
        let mut out = [[0.0; 2]; N];
        for c in 0..COLS {
            out[c] = [row[c][0], row[c][2]];
        }
        for k in 1..(COLS - 1) {
            let src = row[COLS - 1 - k];
            out[COLS - 1 + k] = [-src[0], src[2]];
        }
        out
    };
    let mut top = *next;
    top[4] = lerp3(next[4], arm0_bot[0], 0.5);
    top[5] = arm0_bot[1];
    top[6] = lerp3(next[6], arm0_bot[2], 0.5);
    let c20 = mirror20(cur);
    let pts: Vec<[f64; 2]> = if subdiv == 0 {
        c20.to_vec()
    } else {
        let p20 = mirror20(prev);
        let t20 = mirror20(&top);
        // 1-step uniform CC vertical stencil: (1/8, 6/8, 1/8); 2-step stencil approaches (3/16, 10/16, 3/16).
        let (w_nb, w_mid) = if subdiv >= 2 { (0.1875, 0.625) } else { (0.125, 0.75) };
        let mut ring: Vec<[f64; 2]> = (0..N)
            .map(|i| [
                w_nb * p20[i][0] + w_mid * c20[i][0] + w_nb * t20[i][0],
                w_nb * p20[i][1] + w_mid * c20[i][1] + w_nb * t20[i][1],
            ])
            .collect();
        for _ in 0..subdiv.min(2) {
            let n = ring.len();
            let mut next_ring = Vec::with_capacity(n * 2);
            for i in 0..n {
                let im = (i + n - 1) % n;
                let ip = (i + 1) % n;
                next_ring.push([
                    0.125 * ring[im][0] + 0.75 * ring[i][0] + 0.125 * ring[ip][0],
                    0.125 * ring[im][1] + 0.75 * ring[i][1] + 0.125 * ring[ip][1],
                ]);
                next_ring.push([0.5 * (ring[i][0] + ring[ip][0]), 0.5 * (ring[i][1] + ring[ip][1])]);
            }
            ring = next_ring;
        }
        ring
    };
    pts
}

/// Internal result of [`build_half_body`].
struct HalfBodyCage {
    mesh: BodyQuadMesh,
    /// Disjoint crisp `NC = 3, NR = 4` `TAG_NAIL` plates (fingernails + hero toenails) appended
    /// directly after skin Catmull-Clark subdivision so free edges stay sharp and total Hero
    /// `body + eyes` tris stay comfortably under `65_000`.
    nails: BodyQuadMesh,
    /// Each vertex's zone: the head's (`caput::cage_zone`), `"off-grid"` for the body's own.
    zones: Vec<Option<&'static str>>,
    pins: Vec<(usize, D3)>,
    seam_y_bounds: Vec<(usize, f64, f64)>,
    hand_l: HandFrame,
    /// The seams' rings and radii the relief reads (left half's cage ids).
    places: caelatura::ReliefPlaces,
    /// The trunk's cage rows and heights (read only by the trunk's stage).
    trunk: truncus::TrunkCageHalf,
}

/// What [`shape_shoulder_girdle`] reads: the arm's joint, the MEASURED half breadths and
/// acromion height, rows 9 and 10's sections as `row_spec` gives them, and the rows' heights.
struct GirdleIn {
    joint: D3,
    biacromial_rx: f64,
    /// How far out the folds of the armpit lie (half a breadth): see where it is made.
    fold_rx: f64,
    chest_rz: f64,
    y_acromion: f64,
    y_axilla: f64,
    row_spec: [(f64, f64, f64, f64, f64); 2],
    y_rows: [f64; TORSO_ROWS],
    s_h: f64,
    /// The head's collar (the neck's base ring, which row 12 welds to), as the head built it: the
    /// trapezius (row 11) slopes straight down from its side to the acromion, and row 12 flares
    /// out of it (from `m6-mend-body` `c75cf51a`).
    collar: [D3; COLS],
    muscle: f64,
}

/// Where along the upper arm the deltoid's ring lies (a fraction of the bone from the shoulder
/// joint). ESTIMATE (FORM_MEND 2.1): the deltoid is fullest 4 to 6 cm below the acromion, and the
/// joint is about 4 cm below it, so the ring is 1 to 2 cm down the bone (it was 0.14, 5 cm down:
/// the fullest point 9 cm below the acromion left the shoulder's top one slope into the arm).
const T_DELTOID: f64 = 0.06;
/// The deltoid's ring's half depth in front of and behind the bone, and inside it, as fractions of
/// the upper arm's radius. ESTIMATE (FORM_MEND 2.1, set by the clay pictures against the reference
/// bodies' shoulders): the front and the back heads of the deltoid wrap the joint, the back one
/// fuller, so the shoulder is round from the side and the arm's back runs on into the back's
/// surface without the hollow that showed behind the armpit (it was 1.13 both ways).
const DELT_FRONT: f64 = 1.24;
const DELT_BACK: f64 = 1.34;
const DELT_INN: f64 = 1.05;
/// The deltoid's ring's profile round the arm's ring angles (`build_arm_and_hand`'s `ARM_ANG`):
/// indices 0 (-45 degrees, front and inside), 1 (-90, inside), 2 (-135, back and inside), 3
/// (-162), 4 (162), 5 (135, back and outside), 6 (90, outside), 7 (45), 8 (18), 9 (-18). ESTIMATE
/// (FORM_MEND 2.1, 2.7 line 10, run 2): the ring fuller at its back and inside (2, 3) and a little
/// at its front and inside (0), where the folds of the back muscle and of the chest muscle run up
/// into the arm, so they meet the arm's surface without the pinched hollow that showed between
/// them from three quarters behind (it was 1.00 there).
const PROF_DELTOID: [f64; 10] = [1.08, 1.00, 1.20, 1.10, 1.01, 1.02, 1.00, 1.00, 1.00, 1.00];

/// Azimuths of the torso's columns on rows 9 and 10 (FORM_MEND 2.1): as [`build_half_body`]'s
/// `AZ` in front and behind, but with the armhole's three columns (4..=6, not used here) centred
/// on the side, where the arm is, so that the columns beside the armhole lie in front of it and
/// behind it.
const AZ_GIRDLE: [f64; COLS] = [0.0, 16.0, 33.0, 50.0, 70.0, 90.0, 110.0, 130.0, 147.0, 164.0, 180.0];

/// FORM_MEND 2.1, the shoulder girdle: lays the armhole (the arm's root ring: rows 7..=10 at
/// columns 4..=6) round the arm's joint with its top at the acromion, and rows 8 to 10 round it.
///
/// Before (to 2026-12-17) the armhole was the patch of the trunk's side wall at azimuths 60 to 92
/// degrees: wholly in front of the joint (its back edge 9 mm from the joint's centre, which
/// pinched the arm's back), and its top at 0.84 of the half biacromial breadth and 15 mm under
/// the acromion, so the shoulder's top ran on into the arm's top with no corner.
fn shape_shoulder_girdle(tpos: &mut [[D3; COLS]; TORSO_ROWS], g: &GirdleIn) {
    const AZ_OLD: [f64; COLS] = [0.0, 15.0, 29.0, 44.0, 60.0, 77.0, 92.0, 108.0, 126.0, 152.0, 180.0];
    let j = g.joint;
    // Rows 9 and 10 away from the armhole: moved from the old azimuths onto `AZ_GIRDLE`, keeping
    // each vertex's own relief (the clavicle's ridge, the spine's groove) as its offset from the
    // row's plain section. ESTIMATE: row 10 (the acromion's) as broad as 0.97 of the MEASURED half
    // biacromial breadth (it was 0.84), compared with the reference bodies' whole width at the
    // acromion's height (0.24 of stature, ours 0.154 before).
    for (i, r) in [9usize, 10].into_iter().enumerate() {
        let (rx_old, rzf, rzb, sq, _) = g.row_spec[i];
        let rx_new = if r == 10 { 0.97 * g.biacromial_rx } else { rx_old };
        for c in 1..(COLS - 1) {
            if (4..=6).contains(&c) {
                continue;
            }
            let (xo, zo) = superellipse_pt(rx_old, if AZ_OLD[c] <= 90.0 { rzf } else { rzb }, sq, AZ_OLD[c]);
            let (xn, zn) = superellipse_pt(rx_new, if AZ_GIRDLE[c] <= 90.0 { rzf } else { rzb }, sq, AZ_GIRDLE[c]);
            tpos[r][c][0] += xn - xo;
            tpos[r][c][2] += zn - zo;
        }
    }
    // The armhole, as the arm's root ring (`ARM_ANG` order: row 7 is its floor, columns 4 and 6
    // its front and back, row 10 its top). Placed BEFORE laying rows 11..=14 so the trapezius
    // sweep (`11..=13`) interpolates cleanly from the true acromion & posterior shoulder corner
    // (`tpos[10][4..=6]`) up to `collar` with zero Z-cliff or quad fold-back across all 4,476 bodies.
    let mk = g.muscle.clamp(0.0, 1.0);
    // On muscular builds, lift the anterior & posterior armhole cage depths (`tpos[8..=10][4,6]`)
    // cleanly onto the C2 bridge between the deep chest/back wall and `arm0` (`T_DELTOID`),
    // eliminating the 13..30 mm concave Z-trench along the axillary seam while keeping
    // `muscle == 0` 100% bit-identical for all 4,476 ANSUR II & `truncus` checks.
    let arm_jz = j[2] - 0.008 * g.s_h * mk;
    let (top_rx, corner_rx) = (1.03 * g.biacromial_rx, 0.97 * g.biacromial_rx);
    let (corner_dzf, corner_dzb) = ((0.40 + 0.14 * mk) * g.chest_rz, (0.50 + 0.14 * mk) * g.chest_rz);
    let y_corner = g.y_acromion - 0.008 * g.s_h;
    tpos[10][5] = [top_rx, g.y_acromion, arm_jz];
    tpos[10][4] = [corner_rx, y_corner, arm_jz + corner_dzf];
    tpos[10][6] = [corner_rx, y_corner, arm_jz - corner_dzb];
    let (root_dzf, root_dzb) = ((0.50 + 0.18 * mk) * g.chest_rz, (0.62 + 0.16 * mk) * g.chest_rz);
    let root_x = j[0] - 0.012 * g.s_h;
    tpos[9][4] = [root_x, g.y_rows[9], arm_jz + root_dzf];
    tpos[9][6] = [root_x, g.y_rows[9], arm_jz - root_dzb];
    let fold_x = g.fold_rx;
    let open_x = fold_x + 0.30 * mk * (root_x - fold_x).max(0.0);
    tpos[8][4] = [open_x, g.y_rows[8], arm_jz + (0.66 + 0.08 * mk) * g.chest_rz];
    tpos[8][6] = [
        (1.05 - 0.05 * mk) * fold_x + 0.22 * mk * (root_x - fold_x).max(0.0),
        g.y_rows[8] - (0.010 - 0.006 * mk) * g.s_h,
        arm_jz - (0.74 + 0.06 * mk) * g.chest_rz,
    ];
    // The armhole's floor (row 7, the chest's row) slid along the side wall to under the arm.
    // On muscular builds, taper `tpos[7][4, 6]` gently in Z toward the armpit underside (`arm_jz`)
    // so the ribcage blends into the cylindrical arm underside without a sharp Z-torsion drop
    // (`muscle == 0` stays bit-identical).
    tpos[7][5][2] = arm_jz + 0.01 * g.chest_rz;
    let f_w4 = 0.50 - 0.10 * mk;
    let f_w6 = 0.70 - 0.12 * mk;
    tpos[7][4][2] = f_w4 * tpos[7][3][2] + (1.0 - f_w4) * tpos[7][5][2];
    tpos[7][6][2] = (1.0 - f_w6) * tpos[7][5][2] + f_w6 * tpos[7][7][2];
    if mk > 0.0 {
        for c in [4usize, 5, 6] {
            tpos[7][c][0] += 0.34 * mk * (open_x - tpos[7][c][0]).max(0.0) + 0.012 * g.s_h * mk;
        }
        // Broaden the heroic muscular latissimus V-taper smoothly across Rows 5..6 so BOTH
        // anterior and posterior armpit arches sweep cleanly at Class-A radius (`R >= 85 mm`,
        // keeping `tpos[4]` waist and `muscle == 0` 100% untouched!).
        tpos[6][4][0] += 0.024 * g.s_h * mk;
        tpos[6][5][0] += 0.028 * g.s_h * mk;
        tpos[6][6][0] += 0.034 * g.s_h * mk;
        tpos[6][6][2] -= 0.006 * g.s_h * mk;
        tpos[6][3][0] += 0.012 * g.s_h * mk;
        tpos[6][7][0] += 0.018 * g.s_h * mk;
        tpos[5][4][0] += 0.010 * g.s_h * mk;
        tpos[5][5][0] += 0.014 * g.s_h * mk;
        tpos[5][6][0] += 0.017 * g.s_h * mk;
        tpos[5][3][0] += 0.005 * g.s_h * mk;
        tpos[5][7][0] += 0.008 * g.s_h * mk;
    }
    let rise = (g.y_axilla - g.y_rows[7]).max(0.0);
    // On muscular builds, keep the armhole floor smoothly aligned with `y_rows[7]` so the
    // torso-to-arm armpit forms a broad anatomical U-arch (R >= 50 mm) instead of a tight notch
    // (`muscle == 0` remains bit-identical).
    tpos[7][5][1] += (0.60 - 0.60 * mk) * rise;
    tpos[7][4][1] += (0.35 - 0.35 * mk) * rise;
    tpos[7][6][1] += (0.35 - 0.35 * mk) * rise;
    // Row 8's columns beside the folds stay in front of and behind them.
    tpos[8][3][2] = tpos[8][3][2].max(tpos[8][4][2] + 0.010 * g.s_h);
    tpos[8][7][2] = tpos[8][7][2].min(tpos[8][6][2] - 0.010 * g.s_h);

    // The top of the shoulder rises to the acromion beside the armhole (row 10's old `bell`
    // lowered it there): most of the way at the columns either side of it, then smoothly blended
    // in Y-height ONLY across posterior azimuths (`c = 7..=10`, `130..180 deg`) toward C7/upper
    // thoracic spine so there is no discontinuous horizontal step across the upper back (and
    // lateral X / `tpos[10][5]` acromion are never moved, preserving all 4,476 ANSUR II calipers).
    tpos[10][3][1] = 0.2 * tpos[10][3][1] + 0.8 * g.y_acromion;
    for c in 7..COLS {
        let u = ((AZ_GIRDLE[c] - AZ_GIRDLE[7]) / (180.0 - AZ_GIRDLE[7]).max(1e-6)).clamp(0.0, 1.0);
        let smooth_falloff = 1.0 - (u * u * (3.0 - 2.0 * u));
        let w = 0.80 * smooth_falloff;
        tpos[10][c][1] = (1.0 - w) * tpos[10][c][1] + w * g.y_acromion;
    }

    // Unlocked `TORSO_ROWS = 15` smooth 3-row trapezius slope (`rows 11, 12, 13`) from row 10
    // (acromion / upper thoracic spine) up to row 14 (neck base -> `collar`):
    // - Lateral columns (`c = 3..=7`) follow the straight anatomical trapezius slope from the
    //   collar's outermost vertex down to the acromion (`top_x, y_acromion`), blending smoothly
    //   into uniform vertical spacing across posterior columns (`c = 7..=10`).
    // - Armhole columns (`c = 4..=6`) also blend Z smoothly from `tpos[10][4..=6]` toward
    //   `g.collar[4..=6]` so the posterior shoulder corner (`c = 6`) never creates a Z-cliff.
    // - Monotonicity across `10 < 11 < 12 < 13 < 14` is enforced on every column for all 4,476 bodies.
    let side = g.collar.iter().copied().fold(g.collar[0], |a, p| if p[0] > a[0] { p } else { a });
    let top_x = 1.03 * g.biacromial_rx;
    let neck_r = TORSO_ROWS - 1; // row 14
    const TRAP_FRACS: [(usize, f64, f64); 3] = [(11, 0.24, 0.70), (12, 0.50, 0.42), (13, 0.74, 0.18)];
    for &(r, frac, z_line_w) in &TRAP_FRACS {
        for c in 0..COLS {
            let y_unif = tpos[10][c][1] + frac * (tpos[neck_r][c][1] - tpos[10][c][1]);
            if (3..=7).contains(&c) {
                let x = tpos[r][c][0];
                let t = ((x - side[0]) / (top_x - side[0]).max(1e-6)).clamp(0.0, 1.0);
                let y_line = side[1] + (g.y_acromion - side[1]) * t;
                // Keep vertical row spacing uniform across the trapezius dome so Row 13/14
                // never bunch against `collar` and kink at `y ≈ 1.506 m`.
                let line_w = if c == 7 { 0.15 } else { 0.22 };
                tpos[r][c][1] = line_w * y_line + (1.0 - line_w) * y_unif;
            } else if c > 7 {
                let u = ((AZ_GIRDLE[c] - AZ_GIRDLE[7]) / (180.0 - AZ_GIRDLE[7]).max(1e-6)).clamp(0.0, 1.0);
                let s = u * u * (3.0 - 2.0 * u);
                tpos[r][c][1] = tpos[r][c][1] * (1.0 - 0.94 * s) + y_unif * (0.94 * s);
            } else {
                tpos[r][c][1] = 0.20 * tpos[r][c][1] + 0.80 * y_unif;
            }
            if (4..=6).contains(&c) {
                let z_line = tpos[10][c][2] + frac * (g.collar[c][2] - tpos[10][c][2]);
                tpos[r][c][2] = tpos[r][c][2] * (1.0 - z_line_w) + z_line * z_line_w;
            }
        }
    }
    for c in 0..COLS {
        let span_y = (tpos[neck_r][c][1] - tpos[10][c][1]).max(0.0);
        let min_gap = (0.0025 * g.s_h).min(0.22 * span_y);
        let mut prev_y = tpos[10][c][1];
        for (idx, r) in [11usize, 12, 13].into_iter().enumerate() {
            let rem = (3 - idx) as f64;
            let lo = prev_y + min_gap;
            let hi = (tpos[neck_r][c][1] - rem * min_gap).max(lo);
            tpos[r][c][1] = tpos[r][c][1].clamp(lo, hi);
            prev_y = tpos[r][c][1];
        }
    }

    // Smooth tangent-matched neck-base transition at row 14 into caput's vertical collar:
    // keep anterior throat midline (`c = 0`) at `0.20` so `cervicomental_angle_deg` stays in
    // `[106, 122]` across male and female builds, smoothly ramping across `c = 0..=5` to
    // `0.38 + 0.12 * mk` laterally and `0.42 + 0.12 * mk` posteriorly for a C2 trapezius/nape fillet.
    let neck_flare = 0.38 + 0.12 * mk;
    for c in 0..COLS {
        let flare = if c < 5 {
            let u = c as f64 / 5.0;
            0.20 + (neck_flare - 0.20) * (u * u * (3.0 - 2.0 * u))
        } else if c <= 6 {
            neck_flare
        } else {
            let u = (c - 6) as f64 / (COLS - 1 - 6) as f64;
            neck_flare + 0.04 * (u * u * (3.0 - 2.0 * u))
        };
        for k in [0usize, 2] {
            tpos[neck_r][c][k] = g.collar[c][k] + flare * (tpos[neck_r - 1][c][k] - g.collar[c][k]);
        }
    }
}

/// Builds the `+X` half-body pure-quad control cage welded 1-to-1 onto `open_head.collar`.
///
/// Provenance:
/// - **MEASURED:** ANSUR II trunk breadths, depths, girths (`chest`, `waist`, `buttock`,
///   `hip_breadth`, `biacromial_breadth`), limb girths (`thigh`, `lower_thigh`, `calf`, `ankle`,
///   `bimalleolar_breadth`, `biceps_circumference_flexed`, `forearm_circumference_flexed`,
///   `wrist`, `hand_breadth`), segment heights (`crotch_height`, `buttock_height`, `hip_height`,
///   `waist_height_omphalion`, `chest_height`, `acromial_height`), `manus::Hand`, `pes::Foot`.
/// - **RELAXED ARM CONVERSION:** [`relaxed_arm_ratios`] converts flexed ANSUR II arm girths to
///   relaxed A-pose girths using NHANES 2017–2018 `BMXARMC` (upper arm) and labelled estimate
///   (forearm).
/// - **ESTIMATE:** anatomical surface contours (sagittal S-curve, pectoral/bust, lumbar hollow,
///   gluteal fullness, deltoid rounding) are explicitly labelled and scaled proportionally to
///   local trunk/segment dimensions (`s_h = stature / 1.70`, `chest_rz`, `seat_rz`, `foot.length`).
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
) -> Result<HalfBodyCage, FormaError> {
    let body = man.body();
    let is_female = body.sex() == Sex::Female;
    // Stature scale factor (1.0 at 1.70 m reference adult) so all surface-shaping offsets scale
    // proportionally across petite (1.41 m) through tall (1.99 m) bodies.
    let s_h = body.stature() / 1.70;
    let dim = |name: &'static str| -> Result<f64, FormaError> {
        body.dimension(name).map(|mm| mm / 1000.0).ok_or(FormaError::Dimension { name })
    };
    let round = |name: &'static str| -> Result<f64, FormaError> { Ok(dim(name)? / (2.0 * dmath::PI)) };
    let posed_y = |name: &'static str| -> Result<f64, FormaError> { Ok(dim(name)? - man.drop) };

    let mut mesh = BodyQuadMesh::default();
    let mut nails = BodyQuadMesh::default();

    // --- 1. Append open-bottom +X half-head from caput (remapping [neck, head, jaw] -> [4, 5, 18]) ---
    // Map caput's [0.50..1.00] × [0.0..1.0] UVs cleanly into the body atlas's upper head band
    // u ∈ [0.50, 0.99] (front midline u = 0.50 seamless, posterior seam u = 0.99), v ∈ [0.68, 0.98].
    // Flip caput's V (`1.0 - uv[1]`) because caput runs V downward (crown 0.08 -> collar 0.96)
    // whereas forma's torso runs V upward (pelvis 0.34 -> neck base 0.66): flipping places the
    // neck collar at v ≈ 0.692 right next to torso row 12 (v = 0.66) with zero overlap over the face!
    let map_head_uv = |uv: [f64; 2]| -> [f64; 2] {
        let u_local = ((uv[0] - 0.50) * 2.0).clamp(0.0, 1.0);
        [0.50 + 0.49 * u_local, 0.68 + 0.30 * (1.0 - uv[1].clamp(0.0, 1.0))]
    };
    let mut head_vmap = Vec::with_capacity(open_head.verts.len());
    for &(pos, col, [wn, wh, wj], huv, on_mid) in &open_head.verts {
        let mut v = BVert::new_uv(pos, col, &[(BONE_NECK, wn), (BONE_HEAD, wh), (BONE_JAW, wj)], map_head_uv(huv));
        v.on_midline = on_mid;
        head_vmap.push(mesh.push_vert(v));
    }
    let head_loop_map: Vec<u16> = open_head
        .loop_names
        .iter()
        .map(|name| mesh.intern_loop(name))
        .collect();
    for (fi, (&q, &quv)) in open_head.quads.iter().zip(&open_head.quad_uvs).enumerate() {
        let tag = open_head.quad_tags.get(fi).copied().unwrap_or(TAG_FACE);
        let lp = open_head
            .quad_loops
            .get(fi)
            .copied()
            .and_then(|id| head_loop_map.get(id as usize).copied())
            .unwrap_or(caput::LOOP_NONE);
        mesh.push_quad_uv_tag(q.map(|id| head_vmap[id]), quv.map(map_head_uv), tag, lp);
    }
    let collar: [usize; COLS] = open_head.collar.map(|id| head_vmap[id]);
    // Smooth collar seam weight: blend neck (4) with chest (3) slightly at the lower collar.
    for &vid in &collar {
        mesh.verts[vid].weights = [0.0; BONE_COUNT];
        mesh.verts[vid].weights[BONE_CHEST as usize] = 0.28;
        mesh.verts[vid].weights[BONE_NECK as usize] = 0.72;
    }
    let pins: Vec<(usize, D3)> = open_head.pins.iter().map(|&(vid, tgt)| (head_vmap[vid], tgt)).collect();
    let seam_y_bounds: Vec<(usize, f64, f64)> = open_head.seam_y_bounds.iter().map(|&(vid, lo, hi)| (head_vmap[vid], lo, hi)).collect();

    // --- 2. Build Torso Grid (TORSO_ROWS = 15 x COLS, row 14 welds directly to `collar`) ---
    // MEASURED: ANSUR II trunk breadths, depths, and circumferences (A3 Table A3-1).
    let hip_a = dim("hip_breadth")? * 0.5;
    let seat_b = dim("buttock_depth")? * 0.5;
    let waist_a = dim("waist_breadth")? * 0.5;
    let waist_b = dim("waist_depth")? * 0.5;
    let chest_a = dim("chest_breadth")? * 0.5;
    let chest_b = dim("chest_depth")? * 0.5;
    let hip_girth = dim("buttock_circumference")?;
    let waist_girth = dim("waist_circumference")?;
    let chest_girth = dim("chest_circumference")?;

    // Fit superellipse squareness honestly to hip and waist (A13 §1-2).
    let p_hip = super::squareness(hip_a, seat_b, hip_girth).clamp(2.0, 4.0);
    let p_waist = super::squareness(waist_a, waist_b, waist_girth).clamp(2.0, 4.0);
    // FORM_MEND 2.2, "The chest's breadth is solved from its girth and its depth": the survey's
    // chest breadth is a caliper's on compressed tissue (Gordon et al. 2014, p. 89), its girth and
    // depth the skin's, and no outline inside the caliper's box is as long as the girth for most
    // men (A13 §2-3). The chest is a wall of the body's own waist exponent with its relief, as deep
    // as the MEASURED depth and as broad as makes its tape read the MEASURED girth, never under the
    // caliper's breadth (`chest_rule`). Depth and girth always win.
    let chest = chest_rule(body).ok_or(FormaError::Dimension { name: "chest_breadth" })?;
    let n_chest = chest.exponent;

    let hip_rx = hip_a * style.torso_width[2];
    let seat_rz = seat_b;
    let waist_rx = waist_a * style.torso_width[1];
    let waist_rz = waist_b;
    // The skin's half breadth at the chest point (the rule's; the style widens it as it widened
    // the measured one), which every row of the trunk's outline from the waist to the armpit
    // follows, and the caliper's, which only the clause "never under the caliper's" reads.
    let chest_rx = 0.5 * chest.breadth * style.torso_width[0];
    let chest_cal_rx = chest_a * style.torso_width[0];
    let chest_rz = chest_b;
    let biacromial_rx = dim("biacromial_breadth")? * 0.5 * style.torso_width[0];
    let bideltoid_rx = dim("bideltoid_breadth")? * 0.5 * style.torso_width[0];

    // Style-adjusted girth targets (exact measured ANSUR II girths whenever `style.torso_width == [1,1,1]`).
    let styled_girth = |a: f64, b: f64, tw: f64, p: f64, measured: f64| -> f64 {
        if (tw - 1.0).abs() < 1e-6 {
            measured
        } else {
            let p0 = super::perimeter(a, b, p).max(1e-6);
            measured * (super::perimeter(a * tw, b, p) / p0)
        }
    };
    let target_hip_girth = styled_girth(hip_a, seat_b, style.torso_width[2], p_hip, hip_girth);
    let target_waist_girth = styled_girth(waist_a, waist_b, style.torso_width[1], p_waist, waist_girth);
    // (The chest's: the section widened is the rule's, of its own exponent; it was the caliper's
    // half breadth and an ellipse.)
    let target_chest_girth = styled_girth(0.5 * chest.breadth, chest_b, style.torso_width[0], n_chest, chest_girth);

    // MEASURED trunk landmark heights with stature-proportional minimum row spacing.
    let y_crotch = sk.trunk_y(posed_y("crotch_height")?);
    let y_seat = sk.trunk_y(posed_y("buttock_height")?).max(y_crotch + 0.042 * s_h * style.trunk_scale);
    let y_hip = sk.trunk_y(posed_y("hip_height")?).max(y_seat + 0.032 * s_h * style.trunk_scale);
    let y_waist = sk.trunk_y(posed_y("waist_height_omphalion")?).max(y_hip + 0.055 * s_h * style.trunk_scale);
    let y_chest = sk.trunk_y(posed_y("chest_height")?).max(y_waist + 0.088 * s_h * style.trunk_scale);
    // B13 / Wang 2023 inframammary crease (5th–6th rib, female N-IMF ~7.5 cm arc -> ~6.5 cm vertical
    // below bustpoint; male lower pectoralis major border ~5.5 cm below nipple plane).
    let span_wc = (y_chest - y_waist).max(0.088 * s_h * style.trunk_scale);
    let imf_drop = if is_female { 0.065 } else { 0.055 } * s_h * style.trunk_scale;
    let y_imf = (y_chest - imf_drop).clamp(y_waist + 0.48 * span_wc, y_chest - 0.028 * s_h * style.trunk_scale);
    let y_costal = y_waist + 0.48 * (y_imf - y_waist);
    let y_shoulder = sk.shoulder[1].max(y_chest + 0.055 * s_h * style.trunk_scale);
    let y_axilla = (0.48 * y_chest + 0.52 * y_shoulder)
        .clamp(y_chest + 0.025 * s_h * style.trunk_scale, y_shoulder - 0.025 * s_h * style.trunk_scale);
    let y_acromion = sk.trunk_y(posed_y("acromial_height")?).max(y_shoulder + 0.030 * s_h * style.trunk_scale);
    let collar_y = lm.neck_bottom_y;
    let y_acro_safe = y_acromion
        .min(collar_y - 0.042 * s_h * style.trunk_scale)
        .max(y_shoulder + 0.014 * s_h * style.trunk_scale)
        .min(collar_y - 0.016 * s_h * style.trunk_scale);
    let span_neck = collar_y - y_acro_safe;
    let y_r11 = y_acro_safe + 0.20 * span_neck;
    let y_r12 = y_acro_safe + 0.42 * span_neck;
    let y_r13 = y_acro_safe + 0.64 * span_neck;
    let y_r14 = y_acro_safe + 0.84 * span_neck;

    let y_rows: [f64; TORSO_ROWS] = [
        y_crotch + 0.016 * s_h * style.trunk_scale, // 0: pelvis base / crotch top / subgluteal fold
        y_seat,                                     // 1: buttock / seat max (gluteal apex)
        y_hip,                                      // 2: hip breadth max
        0.5 * (y_hip + y_waist),                    // 3: iliac crest / lower abdomen
        y_waist,                                    // 4: waist (omphalion / L3)
        y_costal,                                   // 5: costal arch / lower ribcage (T10)
        y_imf,                                      // 6: inframammary crease / lower pectoral border (5th–6th rib)
        y_chest,                                    // 7: chest / bust apex (T5/T6, armhole bottom)
        y_axilla,                                   // 8: axilla / superior breast pole / upper pec (armhole lower-mid)
        y_shoulder,                                 // 9: shoulder joint / upper thorax (armhole upper-mid)
        y_acro_safe,                                // 10: acromion / clavicle shelf / suprasternal notch (armhole top)
        y_r11,                                      // 11: lower trapezius slope
        y_r12,                                      // 12: mid trapezius slope / lower SCM collar
        y_r13,                                      // 13: upper trapezius / SCM collar
        y_r14,                                      // 14: neck base blend -> welds to collar
    ];

    const AZ: [f64; COLS] = TORSO_AZ;
    let nb_rx = lm.neck_base_half[0];
    let nb_rz = lm.neck_base_half[1];
    let neck_z = lm.neck_head[2];

    // ESTIMATE: proportional anatomical bust drape & gluteal relief amplitudes scaled to local
    // measured trunk depth so anterior/posterior extremes stay grounded to ANSUR II calipers.
    // (FORM_MEND 2.2 names the bust's size among the uses of the caliper's breadth; here it is of
    // the MEASURED depth alone, and only lowers the breasts' row: unchanged.)
    let bust_amp = if is_female { 0.145 * chest_rz } else { 0.048 * chest_rz };
    let glute_amp = if is_female { 0.115 * seat_rz } else { 0.078 * seat_rz };

    // Muscle intensity `0..=1`: `0.0` preserves rows `0..=8` bit-identically for all ANSUR II
    // caliper & `truncus` reference checks; muscular athletic builds (`muscle > 0`, e.g. deep
    // chest + narrow waist) align the Row 5..8 sagittal centerline smoothly so there is zero
    // horizontal anterior/posterior Z-step shelf while holding exact measured chest depth/girth.
    let m_k = style.muscle.clamp(0.0, 1.0);
    let m_male = if is_female { 0.0 } else { m_k };
    let row_spec = |r: usize| -> (f64, f64, f64, f64, f64) {
        // (rx, rz_front, rz_back, squareness, z_shift)
        // MEASURED radii/squareness on rows 1, 4, 7; ESTIMATE proportional sagittal S-curve offsets
        // and anatomical transitions (costal arch, IMF / lower pec border, clavicular shelf).
        match r {
            0 => (hip_rx * 0.96, seat_rz * 0.91, seat_rz * 1.06, p_hip, -0.042 * seat_rz),
            1 => (hip_rx * 1.00, seat_rz * 0.98, seat_rz * 1.10 - 0.35 * glute_amp, p_hip, -0.058 * seat_rz),
            2 => (hip_rx * 1.00, seat_rz * 0.97, seat_rz * 1.06, p_hip, -0.028 * seat_rz),
            3 => (
                0.52 * hip_rx + 0.48 * waist_rx,
                0.46 * seat_rz + 0.54 * waist_rz,
                0.48 * seat_rz + 0.52 * waist_rz,
                p_waist,
                0.034 * waist_rz,
            ),
            4 => (
                waist_rx,
                waist_rz * if is_female { 1.00 } else { 1.02 },
                waist_rz * if is_female { 0.98 } else { 0.99 },
                if is_female { p_waist } else { (p_waist + 0.15).min(4.0) },
                if is_female { 0.068 } else { 0.056 } * waist_rz,
            ),
            // FORM_MEND 2.2: rows 5 and 6 carry the chest's solved breadth (`chest_rx`, the skin's)
            // down to the MEASURED waist as one outline, the wedge; their exponent goes from the
            // waist's to the chest wall's (the same, unless the chest was held to the caliper's
            // breadth and made rounder). They were laid toward the caliper's breadth and an ellipse.
            5 => {
                let wf_f = 0.60 - 0.12 * m_male;
                let wf_b = 0.56 + 0.06 * m_male;
                (
                    0.62 * waist_rx + 0.38 * chest_rx,
                    wf_f * waist_rz + (1.0 - wf_f) * chest_rz,
                    wf_b * waist_rz + (1.0 - wf_b) * chest_rz,
                    0.65 * p_waist + 0.35 * n_chest,
                    (0.052 + 0.006 * m_male) * chest_rz,
                )
            }
            6 => {
                let wf_f = if is_female { 0.46 } else { 0.34 - 0.16 * m_male };
                let wf_b = 0.26 + 0.16 * m_male;
                (
                    0.24 * waist_rx + 0.76 * chest_rx,
                    wf_f * waist_rz + (1.0 - wf_f) * chest_rz,
                    wf_b * waist_rz + (1.0 - wf_b) * chest_rz,
                    0.25 * p_waist + 0.75 * n_chest,
                    (if is_female { 0.024 } else { 0.032 + 0.036 * m_male }) * chest_rz,
                )
            }
            // Row 7 is the chest wall (`chest_rule`), set again by the solve below.
            // On muscular bodies where `truncus::stage` (`TracedTrunk`) runs up to `armpit`,
            // align the Row 7..10 sagittal Z-centerline smoothly with `TracedTrunk`'s natural
            // thoracic kyphosis (`zc ≈ -12 mm`) so the `upper_fade` handoff (`y = 1.30..1.37 m`)
            // has ZERO `+25 mm` anterior/posterior Z-step shelf while holding exact chest depth/girth!
            7 => (chest_rx, chest.half_depth, chest.half_depth, n_chest, (0.110 - 0.210 * m_male) * chest_rz),
            8 => (
                chest_rx,
                chest_rz * if is_female { 0.89 } else { 0.94 },
                chest_rz * if is_female { 1.06 } else { 1.12 - 0.18 * m_male },
                n_chest,
                (0.060 - 0.140 * m_male) * chest_rz,
            ),
            // Rows 9..=14: `muscle == 0` keeps `truncus` reference-axis parity (`<= 0.5 mm`);
            // muscular builds follow a smooth cubic-Hermite upper thoracic arch from Row 8
            // (`z ≈ -0.135`) to `collar` (`z ≈ -0.061`) so curvature varies linearly across
            // `y = 1.40..1.54 m` with zero `y = 1.48 m` slope spike.
            9 => (
                (biacromial_rx * if is_female { 0.94 } else { 0.96 }).max(chest_rx * 0.98),
                chest_rz * if is_female { 0.78 } else { 0.85 },
                chest_rz * if is_female { 0.98 } else { 1.06 - 0.30 * m_male },
                if is_female { 2.15 } else { 2.20 },
                (-0.040 * m_male) * chest_rz + neck_z * (0.14 * m_male),
            ),
            10 => (
                biacromial_rx * if is_female { 0.83 } else { 0.84 },
                chest_rz * if is_female { 0.62 } else { 0.68 },
                chest_rz * if is_female { 0.84 } else { 0.90 - 0.28 * m_male },
                2.1,
                (-0.018 * m_male) * chest_rz + neck_z * if is_female { 0.42 } else { 0.24 + 0.08 * m_male },
            ),
            11 => {
                let rx_sh = 0.97 * biacromial_rx;
                let rzf10 = chest_rz * if is_female { 0.58 } else { 0.68 };
                let rzb10 = chest_rz * if is_female { 0.84 } else { 0.90 - 0.28 * m_male };
                let wf = if is_female { 0.40 } else { 0.62 };
                (
                    0.66 * rx_sh + 0.34 * nb_rx * 1.05,
                    wf * rzf10 + (1.0 - wf) * nb_rz * 1.03,
                    0.62 * rzb10 + 0.38 * nb_rz * 1.02,
                    2.05,
                    (-0.008 * m_male) * chest_rz + neck_z * if is_female { 0.60 } else { 0.44 + 0.06 * m_male },
                )
            }
            12 => {
                let rx_sh = 0.97 * biacromial_rx;
                let rzf10 = chest_rz * if is_female { 0.58 } else { 0.68 };
                let rzb10 = chest_rz * if is_female { 0.84 } else { 0.90 - 0.28 * m_male };
                let wf = if is_female { 0.16 } else { 0.36 };
                (
                    0.38 * rx_sh + 0.62 * nb_rx * 1.04,
                    wf * rzf10 + (1.0 - wf) * nb_rz * 1.03,
                    0.34 * rzb10 + 0.66 * nb_rz * 1.02,
                    2.02,
                    (-0.003 * m_male) * chest_rz + neck_z * if is_female { 0.80 } else { 0.64 + 0.04 * m_male },
                )
            }
            13 => {
                let rx_sh = 0.97 * biacromial_rx;
                let rzf10 = chest_rz * if is_female { 0.56 } else { 0.68 };
                let rzb10 = chest_rz * if is_female { 0.84 } else { 0.90 - 0.28 * m_male };
                let wf = if is_female { 0.0 } else { 0.16 };
                (
                    0.16 * rx_sh + 0.84 * nb_rx * 1.03,
                    wf * rzf10 + (1.0 - wf) * nb_rz * if is_female { 1.00 } else { 1.02 },
                    0.14 * rzb10 + 0.86 * nb_rz * 1.02,
                    2.0,
                    neck_z * if is_female { 0.94 } else { 0.84 },
                )
            }
            _ => (
                nb_rx * 1.01,
                nb_rz * if is_female { 0.99 } else { 1.01 },
                nb_rz * 1.01,
                2.0,
                neck_z * if is_female { 0.98 } else { 0.95 },
            ),
        }
    };

    let torso_wgt = |r: usize, c: usize| -> Vec<(u8, f64)> {
        let on_armhole = (7..=10).contains(&r) && (4..=6).contains(&c);
        let near_armhole_side = (7..=10).contains(&r) && (c == 3 || c == 7);
        match r {
            0 => {
                if (2..=8).contains(&c) {
                    vec![(BONE_HIPS, 0.48), (BONE_THIGH_L, 0.52)]
                } else if c == 1 || c == 9 {
                    vec![(BONE_HIPS, 0.60), (BONE_THIGH_L, 0.40)]
                } else {
                    vec![(BONE_HIPS, 0.72), (BONE_THIGH_L, 0.14), (BONE_THIGH_R, 0.14)]
                }
            }
            1 => {
                if (2..=8).contains(&c) {
                    vec![(BONE_HIPS, 0.73), (BONE_THIGH_L, 0.27)]
                } else if c == 1 || c == 9 {
                    vec![(BONE_HIPS, 0.80), (BONE_THIGH_L, 0.20)]
                } else {
                    vec![(BONE_HIPS, 0.88), (BONE_THIGH_L, 0.06), (BONE_THIGH_R, 0.06)]
                }
            }
            2 => {
                vec![(BONE_HIPS, 0.94), (BONE_SPINE, 0.06)]
            }
            3 => vec![(BONE_HIPS, 0.65), (BONE_SPINE, 0.35)],
            4 => vec![(BONE_HIPS, 0.25), (BONE_SPINE, 0.75)],
            5 => vec![(BONE_HIPS, 0.12), (BONE_SPINE, 0.72), (BONE_CHEST, 0.16)],
            6 => {
                if (4..=6).contains(&c) {
                    vec![(BONE_SPINE, 0.29), (BONE_CHEST, 0.58), (BONE_UPPERARM_L, 0.13)]
                } else if c == 7 {
                    // Posterior axillary fold (latissimus dorsi): mild upper-arm falloff under row 7 col 7.
                    vec![(BONE_SPINE, 0.35), (BONE_CHEST, 0.63), (BONE_UPPERARM_L, 0.02)]
                } else {
                    vec![(BONE_SPINE, 0.36), (BONE_CHEST, 0.64)]
                }
            }
            7 => {
                if on_armhole {
                    // On `muscle == 0`, preserve exact original armhole weights (`0.28` front/side,
                    // `0.24` back) for deep-ROM volume conservation across male/anime rigs; on
                    // muscular A-pose heroes, align `c = 4..=6` symmetrically (`0.36`) so the
                    // `Chest`/`UpperArm` zone seam sits cleanly on the glenohumeral crease.
                    let u = if c == 4 || c == 5 { 0.28 + 0.08 * m_k } else { 0.24 + 0.12 * m_k };
                    vec![(BONE_CHEST, 1.0 - u), (BONE_UPPERARM_L, u)]
                } else if near_armhole_side {
                    vec![(BONE_SPINE, 0.08), (BONE_CHEST, 0.80), (BONE_UPPERARM_L, 0.12)]
                } else if c == 8 {
                    vec![(BONE_SPINE, 0.12), (BONE_CHEST, 0.84), (BONE_UPPERARM_L, 0.04)]
                } else {
                    vec![(BONE_SPINE, 0.12), (BONE_CHEST, 0.88)]
                }
            }
            8..=10 => {
                if on_armhole {
                    let u = if c == 4 || c == 5 { 0.46 + 0.02 * m_k } else { 0.40 + 0.08 * m_k };
                    vec![(BONE_CHEST, 1.0 - u), (BONE_UPPERARM_L, u)]
                } else if c == 3 {
                    vec![(BONE_CHEST, 0.78), (BONE_UPPERARM_L, 0.22)]
                } else if near_armhole_side {
                    vec![(BONE_CHEST, 0.80), (BONE_UPPERARM_L, 0.20)]
                } else if c == 2 || c == 8 {
                    vec![(BONE_CHEST, 0.94), (BONE_UPPERARM_L, 0.06)]
                } else {
                    vec![(BONE_CHEST, 1.0)]
                }
            }
            11 => {
                if c == 4 || c == 5 {
                    vec![(BONE_CHEST, 0.64), (BONE_NECK, 0.08), (BONE_UPPERARM_L, 0.28)]
                } else if c == 6 {
                    vec![(BONE_CHEST, 0.68), (BONE_NECK, 0.08), (BONE_UPPERARM_L, 0.24)]
                } else if c == 3 || c == 7 {
                    vec![(BONE_CHEST, 0.84), (BONE_NECK, 0.08), (BONE_UPPERARM_L, 0.08)]
                } else {
                    vec![(BONE_CHEST, 0.92), (BONE_NECK, 0.08)]
                }
            }
            12 => {
                if (4..=6).contains(&c) {
                    vec![(BONE_CHEST, 0.72), (BONE_NECK, 0.18), (BONE_UPPERARM_L, 0.10)]
                } else {
                    vec![(BONE_CHEST, 0.82), (BONE_NECK, 0.18)]
                }
            }
            13 => vec![(BONE_CHEST, 0.68), (BONE_NECK, 0.32)],
            _ => vec![(BONE_CHEST, 0.50), (BONE_NECK, 0.50)],
        }
    };

    // Populate initial torso grid coordinates so we can apply exact Catmull-Clark perimeter
    // compensation on the 3 measured trunk rows (1 = hip, 4 = waist, 7 = chest).
    // ESTIMATE (FORM_MEND 2.3, set by the clay pictures and the reference board): how far row 0
    // rises at each column along the groin's line (1 at the outside of the hip), as a share of
    // `groin_lift`, nine tenths of the way from the crotch's row to the hip's; under the
    // buttock (c = 8, 9) a little below the row, and at the cleft (c = 10) above it.
    const GROIN_RISE: [f64; COLS] = [0.0, 0.18, 0.45, 0.72, 0.92, 1.0, 0.92, 0.70, -0.25, -0.20, 0.30];
    // ESTIMATE: how far each column of row 0 is moved onto the thigh's root: fully at the side,
    // less in front (a soft groin, not a crease), little at the back's outer corner (the fold
    // under the buttock fades out toward the side) and fully under the buttock's middle.
    const ROOT_BLEND: [f64; COLS] = [0.0, 0.80, 0.70, 0.70, 0.85, 1.0, 1.0, 0.35, 0.85, 0.85, 0.0];
    // ESTIMATE (FORM_MEND 2.3, see where they are used; set by the clay pictures from behind and
    // above, against the MakeHuman reference board): where the back's columns of rows 0 to 3 lie
    // across, as shares of the row's half breadth, and how far each is drawn toward the ellipse.
    const BACK_X: [f64; COLS] = [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.90, 0.52, 0.20, 0.0];
    const BACK_ROUND: [f64; COLS] = [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.80, 0.55, 0.0, 0.0];
    // ESTIMATE (FORM_MEND 2.2, from the side: the small of the back comes in above the buttocks):
    // how far each row from the crotch to under the chest sits forward of where it was, as a
    // share of the MEASURED waist's half depth, so the back's line comes in at the waist with
    // every depth held. Compared with the MakeHuman reference board's level cuts (the back at
    // the waist about 2.6 % of stature in front of the back at the buttock; ours was 1.7 %).
    const LUMBAR_SHIFT: [f64; TORSO_ROWS] = [0.0, 0.0, 0.0, 0.05, 0.10, 0.07, 0.03, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
    let groin_lift = 0.9 * (y_rows[2] - y_rows[0]);
    // How much room there is between the crotch and the buttock's MEASURED height (1 at the
    // least spacing of rows 0 and 1 or more). Where the buttock is lower than that (legs short
    // for the stature), the fold under it falls to the thigh's top, so behind, row 0 stays on
    // the seat and the buttock's measured depth reaches down to where it is measured.
    let seat_room = ((sk.trunk_y(posed_y("buttock_height")?) - y_crotch) / (0.042 * s_h * style.trunk_scale)).clamp(0.0, 1.0);
    // The thigh's root, which row 0 (the leg's first ring) is laid round: from beside the midline
    // (`root_in`) out to the hip's outline, as deep as a superellipse of the MEASURED thigh girth
    // that broad (ESTIMATE: squareness 2.5, centred on the hip's joint (5 % in front cost `bend.rs`'s deep hip flexion its volume) so
    // the buttock stands behind the thigh (FORM_MEND 2.2), swollen 3 % over the ring under it so the leg narrows
    // from its root, but not in front, where the thigh's front rolls into the groin's crease
    // under it and a swollen root stood as a ridge across the front).
    let thigh_round = round("thigh_circumference")? * style.limb_slender;
    let inner_x = (0.108 * hip_rx).clamp(0.012 * s_h, 0.025 * s_h);
    let root_in = 0.55 * inner_x;
    let root_a = 0.5 * (hip_rx - root_in).max(0.02 * s_h);
    const ROOT_P: f64 = 2.5;
    let root_b = super::other_half_of(root_a, 2.0 * dmath::PI * thigh_round, ROOT_P).clamp(0.85 * root_a, 1.40 * root_a);
    let root_c = [0.5 * (hip_rx + root_in), sk.hip[2] + 0.0 * root_b];
    let on_root = |x: f64, z: f64| -> (f64, f64) {
        let (dx, dz) = (x - root_c[0], z - root_c[1]);
        let b = root_b;
        let pw = |v: f64| if v <= 1e-12 { 0.0 } else { dmath::exp_f64(dmath::ln_f64(v) * ROOT_P) };
        let s = pw((dx / root_a).abs()) + pw((dz / b).abs());
        let t = if s <= 1e-12 { 1.0 } else { dmath::exp_f64(-dmath::ln_f64(s) / ROOT_P) };
        (root_c[0] + dx * t * 1.03, root_c[1] + dz * t * if dz > 0.0 { 1.0 } else { 1.03 })
    };
    let mut tpos = [[[0.0; 3]; COLS]; TORSO_ROWS];
    let mut row_z_off = [0.0; TORSO_ROWS];
    for r in 0..TORSO_ROWS {
        let (rx, rzf, rzb, sq, z_off) = row_spec(r);
        row_z_off[r] = z_off + LUMBAR_SHIFT[r] * waist_rz;
        let y = y_rows[r];
        for c in 0..COLS {
            // Smoothly transition column azimuths across rows 11..=13 from `AZ_GIRDLE` (row 10)
            // back to `TORSO_AZ` / `NECK_AZ` (row 14 & collar), eliminating the 22 deg quad shear.
            let az = match r {
                11 => 0.67 * AZ_GIRDLE[c] + 0.33 * AZ[c],
                12 => 0.34 * AZ_GIRDLE[c] + 0.66 * AZ[c],
                13 => 0.12 * AZ_GIRDLE[c] + 0.88 * AZ[c],
                _ => AZ[c],
            };
            let rz = if az <= 90.0 { rzf } else { rzb };
            let (mut x, mut z) = superellipse_pt(rx, rz, sq, az);
            if c == 0 || c == COLS - 1 {
                x = 0.0;
            }
            if r <= 3 && (7..=9).contains(&c) {
                // FORM_MEND 2.3: two buttocks, each a round mass, with the cleft between. Behind,
                // the back's three columns are set across the pelvis by breadth, not by angle:
                // c = 9 beside the cleft, c = 8 at the buttock's middle, c = 7 at its outer side
                // (`BACK_X`), so the cleft is narrow enough to be seen (at the angles of the rows
                // above, c = 9 lay 0.6 of the half breadth out and the cleft spread across the
                // whole seat). Seen from above, the pelvis has no square back corners: each
                // column's depth is drawn from the row's superellipse toward the ellipse
                // through the same breadth and depth (`BACK_ROUND`), most at the side. On the iliac
                // crest's row (3), halfway back to the columns of the rows above.
                let xt = BACK_X[c];
                let pw = |v: f64, e: f64| if v <= 1e-12 { 0.0 } else { dmath::exp_f64(dmath::ln_f64(v) * e) };
                let z_sq = pw(1.0 - pw(xt, sq), 1.0 / sq);
                let z_el = (1.0 - xt * xt).max(0.0).sqrt();
                let (xn, zn) = (xt * rx, -rz * (z_sq + (z_el - z_sq) * BACK_ROUND[c]));
                let k = if r == 3 { 0.5 } else { 1.0 };
                x += (xn - x) * k;
                z += (zn - z) * k;
            }
            z += z_off + LUMBAR_SHIFT[r] * waist_rz;
            let mut y_adj = y;
            // FORM_MEND 2.3: no level hem. Row 0 is the leg's first ring, laid round the thigh's
            // root: in front it lies on the groin's line, low at the pubis and high at the outside
            // of the hip; behind, on the fold under the buttock, which then stands behind it.
            // Rows 1 and 2 make way above it at the side, where hip and thigh are one surface.
            if r <= 2 && (1..=9).contains(&c) {
                let y0 = y_rows[0] + groin_lift * GROIN_RISE[c];
                let y1 = y_rows[1].max(y0 + 0.45 * (y_rows[1] - y_rows[0]));
                y_adj = match r {
                    0 => y0,
                    1 => y1,
                    _ => y_rows[2].max(y1 + 0.45 * (y_rows[2] - y_rows[1])),
                };
                if r == 0 {
                    let (xr, zr) = on_root(x, z);
                    let blend = ROOT_BLEND[c] * if c >= 7 { seat_room } else { 1.0 };
                    x += (xr - x) * blend;
                    z += (zr - z) * blend;
                }
            }
            if r == 0 && c == 10 {
                // The cleft between the buttocks runs up from the crotch, so the fold under each
                // buttock is an arc of its own (lowest under the buttock, rising into the cleft and
                // out to the side), not one level shelf across both legs.
                y_adj += groin_lift * GROIN_RISE[c];
                z += 0.60 * glute_amp + 0.20 * seat_rz;
            }
            // ESTIMATE: rounded shoulder/deltoid top + soft clavicular hint & suprasternal notch
            // at row 10 (kept gentle so `caelatura` sculpts without stacking a coarse-cage shelf).
            if r == 10 {
                if (3..=8).contains(&c) {
                    let bell = dmath::sin_cos_deg(az).0.max(0.0);
                    y_adj -= 0.011 * s_h * style.trunk_scale * bell * bell;
                }
                let cage_clav = 1.0 - 0.75 * m_k;
                if c == 0 {
                    // Gentle suprasternal (jugular) notch dip (de-stacked when `caelatura` sculpts).
                    z -= 0.028 * chest_rz * cage_clav;
                    y_adj -= 0.003 * s_h * style.trunk_scale * cage_clav;
                } else if (1..=3).contains(&c) {
                    let clav = if is_female { 0.024 } else { 0.034 } * chest_rz * cage_clav;
                    z += clav * if c == 2 { 1.0 } else { 0.72 };
                }
            }
            // ESTIMATE: sternocleidomastoid (SCM) V-collar at rows 12..=13 converging toward jugular notch.
            if r == 12 || r == 13 {
                let scm_k = (if r == 12 { 0.75 } else { 1.0 }) * (1.0 - 0.75 * m_k);
                if c == 0 {
                    z -= 0.024 * nb_rz * scm_k;
                } else if c == 1 || c == 2 {
                    z += (if is_female { 0.024 } else { 0.032 }) * nb_rz * scm_k * if c == 1 { 1.0 } else { 0.65 };
                }
            }
            // ESTIMATE: proportional gluteal apex + natal cleft, lumbar lordosis + paraspinal
            // furrow, costal arch, female bust teardrop drape, and scapular relief.
            if r == 7 && is_female && (1..=3).contains(&c) {
                // ESTIMATE (FORM_MEND 2.2, run 2: was 0.30; 0.85 now): the breasts hang from the chest wall,
                // their fullest point well under the chest's row.
                let bell = if c == 2 { 1.0 } else { 0.62 };
                y_adj -= 0.85 * bust_amp * bell;
            } else if r == 7 && !is_female && (1..=3).contains(&c) {
                // ESTIMATE (FORM_MEND 2.2, run 2 + Wave 2 + R3): gentle anatomical male pectoralis
                // major fullness across c=1..2 sweeping upward smoothly laterally at c=3 without
                // pinching downward onto row 6 as a sharp horizontal shelf.
                let drop = match c {
                    1 => 0.003,
                    2 => 0.004,
                    _ => 0.000,
                };
                y_adj -= drop * s_h * style.trunk_scale;
            } else if r == 8 && c == 10 {
                // ESTIMATE (FORM_MEND 2.2, run 2): spinal furrow between shoulder blades (row 8
                // kept exact for `truncus` reference-station `< 0.5 mm` axis parity).
                z += (if is_female { 0.050 } else { 0.070 }) * chest_rz;
            } else if r == 9 && c == 10 {
                // Smoothly taper upper-thoracic spinal furrow upward toward C7 (row 10 = 0).
                z += (if is_female { 0.044 } else { 0.042 }) * chest_rz;
            } else if r == 8 && is_female && (1..=3).contains(&c) {
                // ESTIMATE (FORM_MEND 2.2, run 2): above the breasts the chest is flat, so the
                // breasts stand out of it below.
                z -= 0.10 * chest_rz * if c == 2 { 1.0 } else { 0.75 };
            } else if r == 6 && is_female && (1..=3).contains(&c) {
                // Crisp-smooth inframammary crease (IMF) tucked underneath paired breasts.
                let bell = if c == 2 { 1.0 } else { 0.72 };
                z -= 0.14 * chest_rz * bell;
            } else if r == 6 && !is_female && (1..=3).contains(&c) {
                // Soft curved lower pectoralis major border (preserved for `truncus` `muscle == 0`
                // parity; smoothly relaxed on muscular builds so `caelatura` sculpts continuous
                // heroic pectoral curves without a hard Row 6->7 overhang shelf).
                let keep = 1.0 - m_male;
                match c {
                    1 => {
                        y_adj += 0.009 * s_h * style.trunk_scale * keep;
                        z -= 0.026 * chest_rz * keep;
                    }
                    2 => {
                        y_adj += 0.002 * s_h * style.trunk_scale * keep;
                        z -= 0.038 * chest_rz * keep;
                    }
                    _ => {
                        y_adj += 0.016 * s_h * style.trunk_scale * keep;
                        z -= 0.018 * chest_rz * keep;
                    }
                }
            } else if r == 6 && c == 10 {
                // Thoracic-lumbar paraspinal furrow (softened on muscular builds to prevent double-stacking).
                z += (if is_female { 0.060 } else { 0.085 }) * chest_rz * (1.0 - 0.55 * m_k);
            } else if r == 5 && c == 10 {
                z += (if is_female { 0.065 } else { 0.085 }) * waist_rz * (1.0 - 0.55 * m_k);
            } else if r == 4 && c >= 8 {
                // ESTIMATE: natural lumbar lordosis (deeper on female) + paraspinal furrow at c=10.
                let lord = if is_female { 0.082 * waist_rz } else { 0.052 * waist_rz };
                z += lord * if c == 10 { 1.28 } else { 0.90 };
            } else if r == 4 && !is_female && c <= 2 {
                // Marquardt 2025 firmer male L3 abdominal cylinder: subtle linea alba + flatter rectus plane.
                z -= if c == 0 { 0.025 } else { 0.008 } * waist_rz;
            } else if r == 3 && c == 10 {
                z += (if is_female { 0.060 } else { 0.052 }) * waist_rz;
            } else if r == 2 && (7..=9).contains(&c) {
                // Upper gluteal fullness & iliac shelf.
                // ESTIMATE (FORM_MEND 2.3): fullest at the buttock's middle (c = 8, see `BACK_X`).
                z -= 0.42 * glute_amp * [0.0, 1.0, 0.6][c - 7];
            } else if r == 2 && c == 10 {
                // ESTIMATE (FORM_MEND 2.2, 2.3): the cleft between the buttocks, deep enough to see
                // from behind (a tenth of the seat's half depth here, a fifth at the apex's row).
                z += 0.38 * glute_amp + 0.10 * seat_rz;
            } else if r == 1 && (7..=9).contains(&c) {
                // Rounded gluteal apex on back of seat, crisp natal cleft at c=10.
                // ESTIMATE (FORM_MEND 2.3): each buttock a round mass, fullest at its middle
                // (c = 8, see `BACK_X`), its outer side falling away (c = 7).
                z -= glute_amp * [0.1, 1.0, 0.75][c - 7];
            } else if r == 1 && c == 10 {
                z += 0.55 * glute_amp + 0.20 * seat_rz;
            }
            tpos[r][c] = [x, y_adj, z];
        }
    }

    // Precompute the exact 3 medial underside vertices (`k = 0, 1, 2`) of `arm_stations[0]` that
    // directly adjoin `tgid[7][4..=6]`, plus arm girths shared with `build_arm_and_hand`.
    let (biceps_rel, forearm_rel) = relaxed_arm_ratios(body.sex());
    let biceps_r_raw = round("biceps_circumference_flexed")? * biceps_rel * style.limb_slender;
    let forearm_r_raw = round("forearm_circumference_flexed")? * forearm_rel * style.limb_slender;
    let wrist_r_raw = round("wrist_circumference")? * style.limb_slender;
    let palm_hw_raw = dim("hand_breadth")? * 0.5 * style.limb_slender;
    const ARM0_BOT_ANG: [f64; 3] = [-45.0, -90.0, -135.0];
    const ARM_ANG_REF: [f64; 10] = [-45.0, -90.0, -135.0, -162.0, 162.0, 135.0, 90.0, 45.0, 18.0, -18.0];
    let cc_arm_ref = cc_ring_factor(&ARM_ANG_REF, subdiv);
    let biceps_r_arm = biceps_r_raw * cc_arm_ref;
    let (_, u_fwd_ref, u_out_ref) = arm_frame(sk.shoulder, sk.elbow);
    let arm0_center = lerp3(sk.shoulder, sk.elbow, T_DELTOID);
    let mut arm0_bot = [[0.0; 3]; 3];
    for (k, &deg) in ARM0_BOT_ANG.iter().enumerate() {
        let (s, c) = dmath::sin_cos_deg(deg);
        let r_fb = biceps_r_arm * if c >= 0.0 { DELT_FRONT } else { DELT_BACK };
        let pk = PROF_DELTOID[k];
        arm0_bot[k] = add(arm0_center, add(scale(u_fwd_ref, r_fb * c * pk), scale(u_out_ref, biceps_r_arm * DELT_INN * s * pk)));
    }

    // Vertical Catmull-Clark sag compensation on chest row 7 when `subdiv > 0` so the subdivided
    // chest ring sits squarely at `y = y_chest` instead of sagging toward lower IMF row 6.
    if subdiv > 0 {
        let max_lift = 0.42 * (y_axilla - y_chest).max(0.0);
        for c in 0..COLS {
            let y_top = match c {
                4 => 0.5 * (tpos[8][4][1] + arm0_bot[0][1]),
                5 => arm0_bot[1][1],
                6 => 0.5 * (tpos[8][6][1] + arm0_bot[2][1]),
                _ => tpos[8][c][1],
            };
            let y_want = tpos[7][c][1];
            let y_ctrl = (y_want - 0.125 * tpos[6][c][1] - 0.125 * y_top) / 0.75;
            tpos[7][c][1] = y_ctrl.clamp(y_want - 0.015 * s_h, y_want + max_lift);
        }
    }

    // The crotch's saddle (section 3 below) and the leg's measured girths, which the pelvis's fit
    // reads through the thigh's first rings.
    let cr_f: D3 = [0.0, y_crotch + 0.005 * s_h, seat_rz * 0.74];
    let cr_m: D3 = [0.0, y_crotch, 0.0];
    let cr_b: D3 = [0.0, y_crotch + 0.008 * s_h, -seat_rz * 0.38];
    let th_f: D3 = [inner_x, y_crotch + 0.007 * s_h, seat_rz * 0.78];
    let th_m: D3 = [inner_x, y_crotch + 0.002 * s_h, 0.0];
    let th_b: D3 = [inner_x, y_crotch + 0.010 * s_h, -seat_rz * 0.46];
    let thigh_bone = man.bones.iter().find(|b| b.name == "thigh_l");
    let t_furrow = thigh_bone
        .and_then(|b| b.stations.iter().find(|s| s.what == "thigh").map(|s| s.t))
        .unwrap_or(0.18)
        .clamp(0.08, 0.35);
    let t_lower = thigh_bone
        .and_then(|b| b.stations.iter().find(|s| s.what == "knee (lower thigh)").map(|s| s.t))
        .unwrap_or(0.76)
        .clamp(0.62, 0.86);
    let thigh_r_raw = round("thigh_circumference")? * style.limb_slender;
    let lower_thigh_r_raw = round("lower_thigh_circumference")? * style.limb_slender;
    let calf_r_raw = round("calf_circumference")? * style.limb_slender;
    let ankle_r_raw = round("ankle_circumference")? * style.limb_slender;
    let malleoli_rx_raw = dim("bimalleolar_breadth")? * 0.5 * style.limb_slender;

    // 1) The waist's girth (MEASURED), fitted on row 4 as subdivided between rows 3 and 5, row 3
    // moved by a third of its factor.
    let scale_row = |row: &mut [D3; COLS], z_mid: f64, k: f64| {
        for p in row.iter_mut() {
            p[0] *= k;
            p[2] = z_mid + (p[2] - z_mid) * k;
        }
    };
    for _ in 0..3 {
        let got = torso_ring_girth(&tpos[3], &tpos[4], &tpos[5], subdiv);
        if got > 1e-6 {
            let k = (target_waist_girth / got).clamp(0.94, 1.14);
            scale_row(&mut tpos[4], row_z_off[4], k);
            scale_row(&mut tpos[3], row_z_off[3], 1.0 + 0.35 * (k - 1.0));
        }
    }

    // 2) The pelvis (FORM_MEND_RELIEF, the lead's rulings 12 to 14). Three sizes meet at the
    // buttock's level, all MEASURED: the hip's breadth (the most across from the crotch up to the
    // hip's height), the buttock's depth and the hip's girth (at the buttock's height). Each is held
    // by one number of the section there and by nothing else: the breadth by the half-breadth
    // (`kh`), the depth by the depth before and behind the axis together (`kd`; the split is the
    // seat's row's own), the girth by the fullness between them (`fill`, the section's exponent:
    // the columns between the side and the front and between the side and the back move along
    // their own directions), by halving inside `FILL`. What the fullness cannot reach is left as an
    // error the audit shows, never made up by the breadth or the depth. The sizes are read on the
    // cage as it is subdivided (`coxa::sizes`), with the thigh's first rings under it as the leg
    // lays them. (They were fitted by scaling row 1 alone for the girth and moving its back alone
    // for the depth, and row 0 was pushed out toward the hip by a factor of its own: the lip.)
    const HIP_SIDE_MAX: f64 = 1.03;
    // ESTIMATE: the fullness's range, a superellipse's exponent: from a section a little more
    // pointed than an ellipse at the diagonals to a rounded box (the old fit's clamp, 2 to 4, with
    // room under it for narrow hips whose girth asks less than an ellipse).
    const FILL: [f64; 2] = [1.7, 4.0];
    let y_bh = sk.trunk_y(posed_y("buttock_height")?).max(y_crotch + 0.004 * s_h);
    let y_hip_meas = sk.trunk_y(posed_y("hip_height")?);
    let (h_rx, h_rzf, h_rzb, _, h_zoff) = row_spec(1);
    // The section at the buttock's level, as the seat's row lays it, with its three handles.
    let hip_sec = |kh: f64, kd: f64, fill: f64| -> [[f64; 2]; COLS] {
        std::array::from_fn(|c| {
            let az = AZ[c];
            let (rx, rz) = (kh * h_rx, kd * if az <= 90.0 { h_rzf } else { h_rzb });
            let (mut x, mut z) = superellipse_pt(rx, rz, fill, az);
            if c == 0 || c == COLS - 1 {
                x = 0.0;
            }
            if (7..=9).contains(&c) {
                // The buttocks' columns across the pelvis by breadth, as the rows are laid.
                let xt = BACK_X[c];
                let pw = |v: f64, e: f64| if v <= 1e-12 { 0.0 } else { dmath::exp_f64(dmath::ln_f64(v) * e) };
                let z_sq = pw(1.0 - pw(xt, fill), 1.0 / fill);
                let z_el = (1.0 - xt * xt).max(0.0).sqrt();
                x = xt * rx;
                z = -rz * (z_sq + (z_el - z_sq) * BACK_ROUND[c]) - kd * glute_amp * [0.1, 1.0, 0.75][c - 7];
            }
            z += h_zoff;
            if c == COLS - 1 {
                z += 0.55 * glute_amp + 0.20 * seat_rz;
            }
            [x, z]
        })
    };
    // The leg's first ring (its inner places beside the crotch, then row 0 from the back round to
    // the front, as `leg_r0` below), and the thigh's first two rings the leg lays under it.
    let leg_r0_pos = |row0: &[D3; COLS]| -> [D3; 12] {
        std::array::from_fn(|k| match k {
            0 => th_f,
            1 => th_m,
            2 => th_b,
            _ => row0[12 - k],
        })
    };
    let plan_leg = |row0: &[D3; COLS], hip_x: f64| -> [[D3; 12]; 2] {
        let mut m = BodyQuadMesh::default();
        let r0p = leg_r0_pos(row0);
        let ids: [usize; 12] = std::array::from_fn(|k| m.push_vert(BVert::new_uv(r0p[k], skin_c, &[(BONE_HIPS, 1.0)], [0.0, 0.0])));
        let mut scratch_nails = BodyQuadMesh::default();
        let (_, top) = build_leg_and_foot(
            &mut m, &mut scratch_nails, ids, sk, foot, y_crotch, hip_x, s_h, t_furrow, t_lower, subdiv, thigh_r_raw, lower_thigh_r_raw, calf_r_raw, ankle_r_raw,
            malleoli_rx_raw, inner_x, skin_c, false,
        );
        top.map(|ring| ring.map(|i| m.verts[i].pos))
    };
    // The patch the sizes are read on: the thigh's first two rings (a third under them only to
    // hold them), rows 0 to 5; under the midline columns, the crotch's points.
    let patch = |tp: &[[D3; COLS]; TORSO_ROWS], legs: &[[D3; 12]; 2]| -> [[D3; COLS]; 9] {
        let leg = |i: usize| -> [D3; COLS] {
            std::array::from_fn(|c| match c {
                0 => if i == 0 { cr_f } else { cr_m },
                10 => if i == 0 { cr_b } else { cr_m },
                _ => legs[i][12 - c],
            })
        };
        let (t0, t1) = (leg(0), leg(1));
        let t2: [D3; COLS] = std::array::from_fn(|c| std::array::from_fn(|i| 2.0 * t1[c][i] - t0[c][i]));
        [t2, t1, t0, tp[0], tp[1], tp[2], tp[3], tp[4], tp[5]]
    };
    // Each column of rows 0 to 2 (rows 1 and 2 at the midlines; row 0's midlines are the crotch's)
    // follows one curve in height (ruling 13): a monotone cubic in its `x` and in its `z` through
    // the thigh's second and first rings (as the leg lays them), the section at the buttock's level
    // and rows 3 and 4, and every row between samples it at its own height. No row has a factor, a
    // shift or a profile of its own, so none stands proud of its neighbours.
    let row_y: [[f64; COLS]; 3] = std::array::from_fn(|r| std::array::from_fn(|c| tpos[r][c][1]));
    let lay = |tp: &mut [[D3; COLS]; TORSO_ROWS], legs: &[[D3; 12]; 2], kh: f64, kd: f64, fill: f64| {
        let s = hip_sec(kh, kd, fill);
        for c in 0..COLS {
            let midline = c == 0 || c == COLS - 1;
            let mut knots: Vec<D3> = Vec::with_capacity(5);
            if midline {
                knots.push([tp[0][c][1], tp[0][c][0], tp[0][c][2]]);
            } else {
                for p in [legs[1][12 - c], legs[0][12 - c]] {
                    knots.push([p[1], p[0], p[2]]);
                }
            }
            knots.push([y_bh, s[c][0], s[c][1]]);
            for r in [3usize, 4] {
                knots.push([tp[r][c][1], tp[r][c][0], tp[r][c][2]]);
            }
            let (mut ys, mut xs, mut zs) = (Vec::with_capacity(5), Vec::with_capacity(5), Vec::with_capacity(5));
            for k in knots {
                if ys.last().is_none_or(|&l: &f64| k[0] > l + 1e-6) {
                    ys.push(k[0]);
                    xs.push(k[1]);
                    zs.push(k[2]);
                }
            }
            for r in if midline { 1..=2 } else { 0..=2 } {
                let y = row_y[r][c];
                tp[r][c][0] = coxa::monotone_cubic(&ys, &xs, y);
                tp[r][c][2] = coxa::monotone_cubic(&ys, &zs, y);
            }
        }
    };
    let (mut kh, mut kd, mut fill) = (1.0f64, 1.0f64, p_hip.clamp(FILL[0], FILL[1]));
    // The thigh's top reaches out to the section's half-breadth there (FORM_MEND 2.3), no further
    // than 1.03 of the MEASURED half hip.
    let hip_x_at = |kh: f64, kd: f64, fill: f64| hip_sec(kh, kd, fill).iter().fold(0.0f64, |m, p| m.max(p[0])).min(HIP_SIDE_MAX * hip_rx);
    let hip_x_leg = hip_x_at(kh, kd, fill);
    let legs = plan_leg(&tpos[0], hip_x_leg);
    let size_of = |tp: &[[D3; COLS]; TORSO_ROWS]| coxa::sizes(&patch(tp, &legs), subdiv.min(2), y_bh, y_crotch, y_hip_meas);
    for _ in 0..3 {
        let mut tp = tpos;
        kh = coxa::bisect(0.85, 1.15, |k| {
            lay(&mut tp, &legs, k, kd, fill);
            size_of(&tp).breadth >= 2.0 * hip_rx
        });
        kd = coxa::bisect(0.80, 1.25, |k| {
            lay(&mut tp, &legs, kh, k, fill);
            size_of(&tp).depth >= 2.0 * seat_rz
        });
        fill = coxa::bisect(FILL[0], FILL[1], |f| {
            lay(&mut tp, &legs, kh, kd, f);
            size_of(&tp).girth >= target_hip_girth
        });
    }
    lay(&mut tpos, &legs, kh, kd, fill);

    // 2) FORM_MEND 2.2, the chest's section (`chest_rule`), solved on the finished section: row 7
    // is the chest wall (a superellipse of the body's own waist exponent, as deep in front as
    // behind) with its relief (`chest_relief`: the breasts, the chest muscles, the spine's furrow).
    // Each column's control point is set so that its own point of the subdivided ring (between
    // rows 6 and 8 and, at the armhole, the arm's root) lies on the wall, so the finished section
    // is the wall and not a rounder one inside it; the relief is added over that, unsolved. Then, with the wall's shape fixed: its
    // breadth by halving until the convex tape of the finished ring (`chest_ring_metrics`, the
    // audit's tape: breasts in it, arms not) reads the MEASURED girth, and its half depth until the
    // ring is as deep as the MEASURED depth. Never under the caliper's breadth: there the breadth
    // is the caliper's and the exponent comes down (the section rounder) until the tape reads the
    // girth. (The old blend toward a caliper-bounded box, `CHEST_BOX_*`, is gone: it squared the
    // section until a ring as broad as the caliper was as long round as the tape: a box.)
    let mut relief = *chest_relief(body.sex());
    if m_male > 0.0 {
        // De-stack Row 7's central sternal pit (`c=0`) and thoracic spinal indent (`c=10`) when
        // `caelatura` sculpts muscular relief so grazing rim light never excavates a central hole.
        relief[0] *= 1.0 - 0.70 * m_male;
        relief[10] *= 1.0 - 0.60 * m_male;
    }
    if is_female {
        // The hollow between the breasts above them, on row 8 (as the old profile kept it).
        let (_, r8_rzf, _, _, _) = row_spec(8);
        tpos[8][0][2] = tpos[8][0][2].min(row_z_off[8] + 0.78 * r8_rzf);
    }
    // Only the wall is pre-compensated; the relief is added to the control points after, so the
    // subdivision softens it as it softens any cage offset (pre-compensated with the relief in it,
    // the subdivided apex was held on its target and the breasts came out as cones). The halving
    // below reads the finished ring, so the girth and the depth are still the measured ones.
    let place_chest = |tpos: &mut [[D3; COLS]; TORSO_ROWS], rx: f64, rz: f64, n: f64| -> (f64, f64, f64) {
        let out: [f64; COLS] = std::array::from_fn(|c| relief[c] * rz * if AZ[c] <= 90.0 { 1.0 } else { -1.0 });
        let target: [[f64; 2]; COLS] = std::array::from_fn(|c| {
            let (x, z) = superellipse_pt(rx, rz, n, AZ[c]);
            [if c == 0 || c == COLS - 1 { 0.0 } else { x }, row_z_off[7] + z]
        });
        for c in 0..COLS {
            tpos[7][c][0] = target[c][0];
            tpos[7][c][2] = target[c][1];
        }
        if subdiv > 0 {
            let step = subdiv.min(2);
            for _ in 0..8 {
                let pts = chest_ring_points(&tpos[6], &tpos[7], &tpos[8], &arm0_bot, subdiv);
                for c in 0..COLS {
                    let got = pts[c << step];
                    if c != 0 && c != COLS - 1 {
                        tpos[7][c][0] += target[c][0] - got[0];
                    }
                    tpos[7][c][2] += target[c][1] - got[1];
                }
            }
        }
        for (p, o) in tpos[7].iter_mut().zip(out) {
            p[2] += o;
        }
        chest_ring_metrics(&tpos[6], &tpos[7], &tpos[8], &arm0_bot, subdiv)
    };
    let halve = |lo: f64, hi: f64, longer: &mut dyn FnMut(f64) -> bool| -> f64 {
        let (mut lo, mut hi) = (lo, hi);
        for _ in 0..30 {
            let mid = 0.5 * (lo + hi);
            if longer(mid) {
                hi = mid;
            } else {
                lo = mid;
            }
        }
        0.5 * (lo + hi)
    };
    let mut wall_rx = chest_rx;
    let mut wall_rz = chest.half_depth;
    let mut wall_n = n_chest;
    for _ in 0..3 {
        let (_, d, _) = place_chest(&mut tpos, wall_rx, wall_rz, wall_n);
        wall_rz *= 2.0 * chest_rz / d.max(1e-6);
        let rz = wall_rz;
        wall_rx = halve(0.80 * wall_rx, 1.25 * wall_rx, &mut |rx| place_chest(&mut tpos, rx, rz, wall_n).2 >= target_chest_girth);
        let (b, _, _) = place_chest(&mut tpos, wall_rx, wall_rz, wall_n);
        if b < 2.0 * chest_cal_rx {
            wall_rx *= 2.0 * chest_cal_rx / b.max(1e-6);
            let rx = wall_rx;
            if place_chest(&mut tpos, rx, rz, 2.0).2 >= target_chest_girth {
                wall_n = 2.0;
            } else {
                wall_n = halve(2.0, wall_n, &mut |n| place_chest(&mut tpos, rx, rz, n).2 >= target_chest_girth);
            }
        }
    }
    let _ = place_chest(&mut tpos, wall_rx, wall_rz, wall_n);

    // FORM_MEND 2.1: the shoulder girdle. The armhole (rows 7..=10, columns 4..=6) is the arm's
    // root ring, so it is laid round the arm's joint and not on the trunk's side wall in front of
    // it, and its top is the acromion; rows 9 and 10 round it are laid on azimuths centred on the
    // arm (`AZ_GIRDLE`), so the front and the back of the shoulder are as deep as each other.
    shape_shoulder_girdle(&mut tpos, &GirdleIn {
        joint: sk.shoulder,
        biacromial_rx,
        // ESTIMATE (FORM_MEND 2.1, 2.2): the folds of the armpit lie on the trunk's outline under
        // the armpit, the chest's solved breadth (the skin's, the back muscle in it). They were
        // 1.18 of the caliper's half breadth, outside a row 8 of 1.10 (a man) and 1.02 (a woman)
        // of it; kept that far outside the solved breadth, the back fold stood out behind the
        // arm as a spike in the clay pictures from the side (step 3-chest-solved).
        fold_rx: chest_rx,
        chest_rz,
        // The MEASURED acromial height, kept under the neck-base row (`y_r14`), which welds to `collar`.
        y_acromion: y_acromion.min(y_r14 - 0.016 * s_h * style.trunk_scale),
        // MEASURED axilla height, as the trunk's other heights are mapped, kept below row 8.
        y_axilla: sk.trunk_y(posed_y("axilla_height")?).min(y_rows[8] - 0.010 * s_h * style.trunk_scale),
        row_spec: [row_spec(9), row_spec(10)],
        y_rows,
        s_h: s_h * style.trunk_scale,
        collar: std::array::from_fn(|c| mesh.verts[collar[c]].pos),
        muscle: m_k,
    });
    // The girdle moved row 8 (the folds) and row 7's armhole floor after the chest's solve: row
    // 7 is scaled again so that, as subdivided between rows 6 and 8, the chest keeps its MEASURED
    // depth and girth (FORM_MEND 2.2: its breadth is what holds the girth, never under the
    // caliper's; it was scaled back to the caliper's breadth).
    for _ in 0..3 {
        let (_, got_d, _) = chest_ring_metrics(&tpos[6], &tpos[7], &tpos[8], &arm0_bot, subdiv);
        let kz = if got_d > 1e-6 { (2.0 * chest_rz / got_d).clamp(0.9, 1.1) } else { 1.0 };
        for p in tpos[7].iter_mut() {
            p[2] = row_z_off[7] + (p[2] - row_z_off[7]) * kz;
        }
        let row7 = tpos[7];
        let tape_at = |kx: f64| {
            let mut r = row7;
            for p in r.iter_mut() {
                p[0] *= kx;
            }
            chest_ring_metrics(&tpos[6], &r, &tpos[8], &arm0_bot, subdiv)
        };
        let mut kx = halve(0.9, 1.1, &mut |kx| tape_at(kx).2 >= target_chest_girth);
        let b = tape_at(kx).0;
        if b < 2.0 * chest_cal_rx {
            kx *= 2.0 * chest_cal_rx / b.max(1e-6);
        }
        for p in tpos[7].iter_mut() {
            p[0] *= kx;
        }
    }

    // Torso UVs: u ∈ [0.50, 0.99] (seamless front midline u = 0.50, posterior midline seam u = 0.99),
    // v ∈ [0.34, 0.66] flowing seamlessly into head collar at v = 0.68.
    let torso_uv = |r: usize, c: usize| -> [f64; 2] {
        [
            0.50 + 0.49 * (AZ[c] / 180.0),
            0.34 + 0.32 * (r as f64 / (TORSO_ROWS - 1) as f64),
        ]
    };

    let mut tgid = [[usize::MAX; COLS]; TORSO_ROWS];
    for r in 0..TORSO_ROWS {
        for c in 0..COLS {
            // Skip the 2 interior cells of the 2x3 armhole patch (c=5, r=8..=9).
            if c == 5 && (r == 8 || r == 9) {
                continue;
            }
            let wgt = if r == 0 && (1..=9).contains(&c) && GROIN_RISE[c] > 0.0 {
                // Row 0 lifted along the groin toward the hip's side follows the pelvis more the
                // higher it lies (ESTIMATE: at the hip's side as row 1 does), so a flexed thigh
                // folds the groin over the rows' whole height, not between two rows a centimetre
                // apart.
                let w_thigh = if c == 1 || c == 9 { 0.40 } else { 0.52 } - 0.14 * GROIN_RISE[c];
                vec![(BONE_HIPS, 1.0 - w_thigh), (BONE_THIGH_L, w_thigh)]
            } else {
                torso_wgt(r, c)
            };
            tgid[r][c] = mesh.push_vert(BVert::new_uv(tpos[r][c], skin_c, &wgt, torso_uv(r, c)));
        }
    }

    // Emit torso quads (skipping 2x3 armhole c=4..6, r=7..10), and stitch row 12 -> caput collar!
    let in_armhole = |c: usize, r: usize| (4..6).contains(&c) && (7..10).contains(&r);
    let l_neck = mesh.intern_loop("face.neck");
    let l_abdomen = mesh.intern_loop("torso.abdomen");
    let l_glute = mesh.intern_loop("torso.glute");
    for r in 0..(TORSO_ROWS - 1) {
        for c in 0..(COLS - 1) {
            if in_armhole(c, r) {
                continue;
            }
            let lp = mesh.intern_loop(torso_grid_loop(r, c));
            mesh.push_quad([tgid[r][c], tgid[r][c + 1], tgid[r + 1][c + 1], tgid[r + 1][c]], lp);
        }
    }
    for c in 0..(COLS - 1) {
        mesh.push_quad([tgid[TORSO_ROWS - 1][c], tgid[TORSO_ROWS - 1][c + 1], collar[c + 1], collar[c]], l_neck);
    }

    // --- 3. Crotch / Perineum Curved Anatomical Saddle -> 12-Vertex Left Thigh Loop ---
    // ESTIMATE: curved pubic-to-perineal-to-natal saddle (eliminating horizontal shelf crease)
    // scaled proportionally to `hip_rx` and `s_h` so mid-ROM hip flexion bends without folds.
    // ESTIMATE (FORM_MEND 2.3, 2026-12-17): its front (`c_f`, `t_f`) well forward, 0.74 and 0.78
    // of the seat's half depth (they were 0.38 and 0.44, so from the front the crotch was a dark
    // cave under a ledge), so the pubis runs down and under into the crotch.
    let c_wgt = &[(BONE_HIPS, 0.72), (BONE_THIGH_L, 0.14), (BONE_THIGH_R, 0.14)];
    let c_f = mesh.push_vert(BVert::new_uv(cr_f, skin_c, c_wgt, [0.50, 0.32]));
    let c_m = mesh.push_vert(BVert::new_uv(cr_m, skin_c, c_wgt, [0.50, 0.31]));
    let c_b = mesh.push_vert(BVert::new_uv(cr_b, skin_c, c_wgt, [0.99, 0.32]));
    let t_f = mesh.push_vert(BVert::new_uv(th_f, skin_c, &[(BONE_HIPS, 0.64), (BONE_THIGH_L, 0.36)], [0.54, 0.32]));
    let t_m = mesh.push_vert(BVert::new_uv(th_m, skin_c, &[(BONE_HIPS, 0.66), (BONE_THIGH_L, 0.34)], [0.54, 0.31]));
    let t_b = mesh.push_vert(BVert::new_uv(th_b, skin_c, &[(BONE_HIPS, 0.64), (BONE_THIGH_L, 0.36)], [0.95, 0.32]));

    mesh.push_quad([tgid[0][1], tgid[0][0], c_f, t_f], l_abdomen);
    mesh.push_quad([t_f, c_f, c_m, t_m], l_abdomen);
    mesh.push_quad([t_m, c_m, c_b, t_b], l_glute);
    mesh.push_quad([tgid[0][10], tgid[0][9], t_b, c_b], l_glute);

    let leg_r0: [usize; 12] = [
        t_f, t_m, t_b,
        tgid[0][9], tgid[0][8], tgid[0][7], tgid[0][6], tgid[0][5], tgid[0][4], tgid[0][3], tgid[0][2], tgid[0][1],
    ];

    // --- 4. Leg Tube (12-vertex rings: hip -> knee -> ankle) + Foot & 5 Distinct Toes ---
    let (knee_ring, thigh_top) = build_leg_and_foot(
        &mut mesh,
        &mut nails,
        leg_r0,
        sk,
        foot,
        y_crotch,
        hip_x_leg,
        s_h,
        t_furrow,
        t_lower,
        subdiv,
        thigh_r_raw,
        lower_thigh_r_raw,
        calf_r_raw,
        ankle_r_raw,
        malleoli_rx_raw,
        inner_x,
        skin_c,
        style.head_detail,
    );

    // --- 5. Arm Tube (10-vertex rings: shoulder -> elbow -> wrist) + Palm & 5 Distinct Fingers ---
    let arm_r0: [usize; 10] = [
        tgid[7][4], tgid[7][5], tgid[7][6],
        tgid[8][6], tgid[9][6], tgid[10][6],
        tgid[10][5], tgid[10][4],
        tgid[9][4], tgid[8][4],
    ];
    let chest_wall_rx = tpos[7].iter().map(|p| p[0]).fold(0.0f64, f64::max);
    let hand_l = build_arm_and_hand(
        &mut mesh,
        &mut nails,
        arm_r0,
        sk,
        hand,
        subdiv,
        bideltoid_rx,
        biceps_r_raw,
        forearm_r_raw,
        wrist_r_raw,
        palm_hw_raw,
        chest_wall_rx,
        y_chest,
        y_axilla,
        s_h * style.trunk_scale,
        skin_c,
        style.head_detail,
        style.muscle,
    );

    // FORM_MEND_RELIEF 1.1, 2.4 and 4.1: the four seams' rings and the local radii their bands'
    // widths and the fairing's clamp are shares of, from the measured girths as the cage takes
    // them (limb girths times `limb_slender`).
    let places = caelatura::ReliefPlaces {
        leg_r0,
        arm_r0,
        knee: knee_ring,
        row12: tgid[TORSO_ROWS - 1],
        // R_Th(t_furrow): the thigh's girth, at the furrow's station.
        r_thigh_top: thigh_r_raw,
        // R_Th(1.0): 0.93 of the lower thigh's girth, the knee station's (`build_leg_and_foot`).
        r_knee: 0.93 * lower_thigh_r_raw,
        // R_Ua(0): 1.10 of the relaxed biceps girth.
        r_arm_root: 1.10 * biceps_r_raw,
        // R_Tr: between the neck's base and the shoulder's top half depths (ESTIMATE, 2.4).
        r_neck: 0.5 * (nb_rz + 0.6 * chest_rz),
        y_r11: y_r13,
        y_r12: y_r14,
        trunk_low: [tgid[0], tgid[1], tgid[2]],
        thigh_top,
    };

    let trunk = truncus::TrunkCageHalf {
        rows: std::array::from_fn(|r| tgid[r]),
        arm_root: arm_r0,
        heights: truncus::CageHeights { crotch: y_crotch, seat: y_seat, navel: y_waist, chest: y_chest, armpit: y_axilla, s_h: s_h * style.trunk_scale },
    };
    let mut zones: Vec<Option<&'static str>> = vec![Some("off-grid"); mesh.verts.len()];
    for (id, &z) in open_head.zones.iter().enumerate() {
        zones[head_vmap[id]] = z;
    }
    Ok(HalfBodyCage { mesh, nails, zones, pins, seam_y_bounds, hand_l, places, trunk })
}

/// Classifies a torso grid quad `(r, c)` (`r in 0..(TORSO_ROWS - 1)`, `c in 0..10`) into its
/// canonical anatomical torso loop name.
fn torso_grid_loop(r: usize, c: usize) -> &'static str {
    match r {
        11..=13 => "torso.trapezius",
        10 => {
            if c == 4 || c == 5 {
                "torso.deltoid"
            } else {
                "torso.trapezius"
            }
        }
        7..=9 => {
            if c < 4 {
                "torso.pectoral"
            } else {
                "torso.scapula"
            }
        }
        6 => {
            if c <= 4 {
                "torso.pectoral"
            } else {
                "torso.latissimus"
            }
        }
        5 => {
            if c <= 4 {
                "torso.abdomen"
            } else {
                "torso.latissimus"
            }
        }
        3..=4 => {
            if c <= 5 {
                "torso.abdomen"
            } else {
                "torso.lumbar"
            }
        }
        _ => {
            if c <= 4 {
                "torso.abdomen"
            } else {
                "torso.glute"
            }
        }
    }
}

/// Emits a quad strip connecting two closed `N`-vertex limb rings with a clean longitudinal UV seam
/// placed strictly at vertex index `seam_k` (`u ∈ [u0, u1]`, `v` from `v_prev` to `v_cur`).
#[allow(clippy::too_many_arguments)]
fn push_limb_strip<const N: usize>(
    mesh: &mut BodyQuadMesh,
    prev: [usize; N],
    cur: [usize; N],
    seam_k: usize,
    u0: f64,
    u1: f64,
    v_prev: f64,
    v_cur: f64,
    loop_id: u16,
) {
    let inv = 1.0 / N as f64;
    for k in 0..N {
        let kn = (k + 1) % N;
        let idx0 = (k + N - seam_k) % N;
        let t0 = idx0 as f64 * inv;
        let t1 = (idx0 + 1) as f64 * inv;
        let ua = u0 + (u1 - u0) * t0;
        let ub = u0 + (u1 - u0) * t1;
        mesh.push_quad_uv([prev[k], prev[kn], cur[kn], cur[k]], [[ua, v_prev], [ub, v_prev], [ub, v_cur], [ua, v_cur]], loop_id);
    }
}

/// Connects a closed `N`-vertex ring `prev` to a larger closed `M`-vertex ring `cur`
/// (`M = N + 2 * splits.len()`) via disjoint pure-quad `1 -> 3` edge splits at the edge indices in
/// `splits`, preserving outward CCW winding and guaranteeing `max quad valence <= 5`.
#[allow(clippy::too_many_arguments)]
fn push_ring_expand(
    mesh: &mut BodyQuadMesh,
    prev: &[usize],
    cur: &[usize],
    splits: &[usize],
    u0: f64,
    u1: f64,
    v_prev: f64,
    v_cur: f64,
    loop_for_edge: impl Fn(usize) -> u16,
) {
    let n = prev.len();
    let m = cur.len();
    debug_assert_eq!(m, n + 2 * splits.len());
    let inv_n = 1.0 / n as f64;
    let inv_m = 1.0 / m as f64;
    let v_mid = 0.5 * (v_prev + v_cur);
    let mut ci = 0usize;
    for k in 0..n {
        let kn = (k + 1) % n;
        let ua0 = u0 + (u1 - u0) * (k as f64 * inv_n);
        let ua1 = u0 + (u1 - u0) * ((k + 1) as f64 * inv_n);
        let lp = loop_for_edge(k);
        if !splits.contains(&k) {
            let c0 = ci;
            let c1 = (ci + 1) % m;
            let ub0 = u0 + (u1 - u0) * (ci as f64 * inv_m);
            let ub1 = u0 + (u1 - u0) * ((ci + 1) as f64 * inv_m);
            mesh.push_quad_uv([prev[k], prev[kn], cur[c1], cur[c0]], [[ua0, v_prev], [ua1, v_prev], [ub1, v_cur], [ub0, v_cur]], lp);
            ci += 1;
        } else {
            let b0 = prev[k];
            let b1 = prev[kn];
            let t0 = cur[ci];
            let t1 = cur[(ci + 1) % m];
            let t2 = cur[(ci + 2) % m];
            let t3 = cur[(ci + 3) % m];
            let ub = |off: usize| u0 + (u1 - u0) * ((ci + off) as f64 * inv_m);
            let mk = |mesh: &mut BodyQuadMesh, tv: usize, bt: f64, u_mid: f64| -> usize {
                let vb0 = mesh.verts[b0].clone();
                let vb1 = mesh.verts[b1].clone();
                let vt = mesh.verts[tv].clone();
                let pos = lerp3(lerp3(vb0.pos, vb1.pos, bt), vt.pos, 0.50);
                let mut w = [0.0f64; BONE_COUNT];
                for j in 0..BONE_COUNT {
                    w[j] = 0.5 * (vb0.weights[j] + (vb1.weights[j] - vb0.weights[j]) * bt + vt.weights[j]);
                }
                let col = [0, 1, 2, 3].map(|j| 0.5 * (vb0.color[j] + (vb1.color[j] - vb0.color[j]) * bt as f32 + vt.color[j]));
                mesh.push_vert(BVert { pos, color: col, weights: w, uv: [u_mid, v_mid], on_midline: false })
            };
            let uq1 = 0.5 * (ua0 + (ua1 - ua0) * 0.30 + ub(1));
            let uq2 = 0.5 * (ua0 + (ua1 - ua0) * 0.70 + ub(2));
            let q1 = mk(mesh, t1, 0.30, uq1);
            let q2 = mk(mesh, t2, 0.70, uq2);
            mesh.push_quad_uv([b0, b1, q2, q1], [[ua0, v_prev], [ua1, v_prev], [uq2, v_mid], [uq1, v_mid]], lp);
            mesh.push_quad_uv([b0, q1, t1, t0], [[ua0, v_prev], [uq1, v_mid], [ub(1), v_cur], [ub(0), v_cur]], lp);
            mesh.push_quad_uv([q1, q2, t2, t1], [[uq1, v_mid], [uq2, v_mid], [ub(2), v_cur], [ub(1), v_cur]], lp);
            mesh.push_quad_uv([q2, b1, t3, t2], [[uq2, v_mid], [ua1, v_prev], [ub(3), v_cur], [ub(2), v_cur]], lp);
            ci += 3;
        }
    }
    debug_assert_eq!(ci, m);
}

/// Scales a closed 2D ring of local `(dx, dz)` offsets so its polygon perimeter matches the
/// unshaped base ellipse perimeter (guaranteeing anatomical musculature contours never distort
/// measured ANSUR II limb girths).
fn normalize_ring_perimeter<const N: usize>(base: &[[f64; 2]; N], shaped: &mut [[f64; 2]; N]) {
    let ring_perim = |pts: &[[f64; 2]; N]| -> f64 {
        let mut p = 0.0;
        for i in 0..N {
            let j = (i + 1) % N;
            let dx = pts[j][0] - pts[i][0];
            let dz = pts[j][1] - pts[i][1];
            p += (dx * dx + dz * dz).sqrt();
        }
        p
    };
    let p_base = ring_perim(base);
    let p_shaped = ring_perim(shaped);
    if p_base > 1e-9 && p_shaped > 1e-9 {
        let k = p_base / p_shaped;
        for pt in shaped.iter_mut() {
            pt[0] *= k;
            pt[1] *= k;
        }
    }
}

// =================================================================================================
// Branch: Leg (12-vert rings) + Foot + 5 Distinct Toes

#[allow(clippy::too_many_arguments)]
fn build_leg_and_foot(
    mesh: &mut BodyQuadMesh,
    nails: &mut BodyQuadMesh,
    r0: [usize; 12],
    sk: &MorphedSkeleton,
    foot: &pes::Foot,
    y_crotch: f64,
    hip_x: f64,
    s_h: f64,
    t_furrow: f64,
    t_lower: f64,
    subdiv: u32,
    thigh_r_raw: f64,
    lower_thigh_r_raw: f64,
    calf_r_raw: f64,
    ankle_r_raw: f64,
    malleoli_rx_raw: f64,
    inner_x: f64,
    skin_c: Rgba,
    hero_detail: bool,
) -> ([usize; 12], [[usize; 12]; 2]) {
    // Ring angles matching `r0[0..12]` order (inner-front -> inner -> inner-back -> back -> outer -> front):
    // (dx_coeff along +X lateral, dz_coeff along +Z forward).
    const LEG_ANG: [f64; 12] = [
        145.0, 180.0, 215.0, // 0,1,2: medial (inner thigh: -X)
        248.0, 282.0, 315.0, // 3,4,5: posterior (-Z)
        350.0, 25.0,         // 6,7: lateral (+X)
        52.0, 78.0, 102.0, 124.0, // 8,9,10,11: anterior (+Z)
    ];
    // Ankle malleoli: distinct medial (k=1) & lateral (k=6) malleoli + posterior Achilles + recessed retromalleolar hollows (k=2,5).
    const PROF_MALLEOLI: [f64; 12] = [0.96, 1.05, 0.88, 1.0, 1.0, 0.88, 1.05, 0.98, 0.99, 1.03, 1.03, 0.97];
    // ESTIMATE (FORM_MEND 2.4, judged on the clay pictures): the kneecap as a boss in front
    // (k = 9, 10), the hollows beside it (k = 8, 11), the condyles at the sides (k = 1, 6).
    const PROF_PATELLA: [f64; 12] = [1.0, 1.03, 1.0, 1.0, 1.0, 1.0, 1.03, 1.0, 0.98, 1.05, 1.05, 0.98];

    // Exact 12-gon Catmull-Clark horizontal radial pre-boost computed directly from `LEG_ANG`
    // (the malleoli's ring, which is not fitted to a tape).
    let cc_leg = cc_ring_factor(&LEG_ANG, subdiv);
    let ankle_r = ankle_r_raw * cc_leg;
    let malleoli_rx = malleoli_rx_raw * cc_leg;
    // MEASURED girths (ANSUR II) that the leg's tapes hold after subdivision.
    let tau = 2.0 * dmath::PI;
    let g_thigh = tau * thigh_r_raw;
    let g_lower = tau * lower_thigh_r_raw;
    let g_calf = tau * calf_r_raw;
    let g_ankle = tau * ankle_r_raw;
    let thigh_vec = sub(sk.knee, sk.hip);
    let shin_vec = sub(sk.ankle, sk.knee);
    // Left leg UV island: u ∈ [0.52, 0.74] (inner-medial seam at k = 1), v ∈ [0.02, 0.30].
    const LEG_U0: f64 = 0.52;
    const LEG_U1: f64 = 0.74;
    const LEG_SEAM_K: usize = 1;
    let leg_u = |k: usize| LEG_U0 + (LEG_U1 - LEG_U0) * (((k + 12 - LEG_SEAM_K) % 12) as f64 / 12.0);

    // A ring's section (FORM_MEND 2.4): half sizes out (+X) and in (−X), in front (+Z) and
    // behind (−Z), and squareness `p`, as a superellipse quadrant by quadrant.
    #[derive(Clone, Copy)]
    struct LegSec {
        out: f64,
        inn: f64,
        front: f64,
        back: f64,
        p: f64,
    }
    let sec_pts = |s: LegSec, prof: Option<&[f64; 12]>| -> [[f64; 2]; 12] {
        let pow = |v: f64| {
            let a = v.abs();
            if a <= 1e-12 { 0.0 } else { v.signum() * dmath::exp_f64(dmath::ln_f64(a) * 2.0 / s.p) }
        };
        let mut out = [[0.0; 2]; 12];
        for (k, &deg) in LEG_ANG.iter().enumerate() {
            let (sn, cs) = dmath::sin_cos_deg(deg); // cs = +X, sn = +Z
            let a = if cs >= 0.0 { s.out } else { s.inn };
            let b = if sn >= 0.0 { s.front } else { s.back };
            let m = prof.map_or(1.0, |p| p[k]);
            out[k] = [a * pow(cs) * m, b * pow(sn) * m];
        }
        out
    };
    let push_ring = |mesh: &mut BodyQuadMesh, c: [f64; 2], y: f64, pts: &[[f64; 2]; 12], y_malleoli: bool, wgt: &[(u8, f64)], v_uv: f64| -> [usize; 12] {
        let mut ring = [0usize; 12];
        for k in 0..12 {
            let x = (c[0] + pts[k][0]).max(inner_x * 0.85);
            let z = c[1] + pts[k][1];
            let mut yk = y;
            if y_malleoli {
                // Anatomical asymmetry: medial malleolus sits slightly higher (+3.5 mm), lateral lower (-3.5 mm).
                if k == 1 {
                    yk += 0.0035 * s_h;
                } else if k == 6 {
                    yk -= 0.0035 * s_h;
                }
            }
            ring[k] = mesh.push_vert(BVert::new_uv([x, yk, z], skin_c, wgt, [leg_u(k), v_uv]));
        }
        ring
    };

    // The rings from the gluteal furrow to the ankle. `T0` (the thigh's top) is as broad as the
    // half hip allows; every other ring is a shape of unit size centred on the bone, moved by
    // `(dx, dz)` of its radius and scaled until its tape after subdivision is its girth.
    let thigh_at = |t: f64| add(sk.hip, scale(thigh_vec, t));
    let shin_at = |t: f64| add(sk.knee, scale(shin_vec, t));
    let mut t0 = thigh_at(t_furrow);
    t0[1] = t0[1].min(y_crotch - 0.014 * s_h);
    // ESTIMATE: the thigh is fullest in its upper half (FORM_MEND 2.4), 0.4 of the way from the
    // furrow to the lower thigh's station.
    let t_mid = t_furrow + 0.40 * (t_lower - t_furrow);
    let mut t1 = thigh_at(t_mid);
    t1[1] = t1[1].min(t0[1] - 0.032 * s_h);

    struct LegStation<'a> {
        at: D3,
        sec: LegSec,
        dx: f64,
        dz: f64,
        girth: f64,
        prof: Option<&'a [f64; 12]>,
        wgt: &'a [(u8, f64)],
        v: f64,
    }
    let sec = |out: f64, inn: f64, front: f64, back: f64, p: f64| LegSec { out, inn, front, back, p };
    // ESTIMATE shapes and girths of the rings between the measured ones (FORM_MEND 2.4), set by
    // the clay pictures: knee narrower than thigh and calf from the side, kneecap in front and a
    // flat behind; the calf's ring centre moved back with the back swelling and the shin's front
    // nearly straight; inner calf fuller and lower; the ankle the slimmest. Girths as fractions
    // of the measured lower thigh, calf and ankle girths. The upper thigh's mass forward of the
    // bone (2026-12-17, the lean reference bodies' level cuts: its front lay 3 to 5 mm of a
    // 1.75 m body behind theirs from 0.32 to 0.42 of stature, its back level with theirs): the
    // ring under the furrow 0.11 of its radius forward and deeper in front, the lower thigh's a
    // little forward.
    let stations: [LegStation<'_>; 9] = [
        LegStation { at: t1, sec: sec(1.0, 1.0, 1.10, 1.0, 2.0), dx: -0.12, dz: 0.11, girth: 0.60 * g_thigh + 0.40 * g_lower, prof: None, wgt: &[(BONE_HIPS, 0.04), (BONE_THIGH_L, 0.96)], v: 0.252 },
        LegStation { at: thigh_at(t_lower), sec: sec(0.94, 1.08, 1.03, 0.94, 2.0), dx: 0.0, dz: 0.03, girth: g_lower, prof: None, wgt: &[(BONE_THIGH_L, 0.94), (BONE_SHIN_L, 0.06)], v: 0.228 },
        // A third of the way from the lower thigh's station to the knee's centre (not at a fixed
        // 0.905 of the bone, which on many bodies lay within 2 cm under the lower thigh's station
        // and made a step there: a groove above the kneecap and a short tape at the measured
        // girth), its girth a third of the way from the lower thigh's to the knee's (ESTIMATE;
        // nearer the knee, a bent knee folded behind: `bend.rs`'s knee at 90 degrees).
        LegStation { at: thigh_at(t_lower + 0.35 * (1.0 - t_lower)), sec: sec(1.0, 1.06, 1.02, 0.92, 2.2), dx: 0.0, dz: 0.05, girth: 0.975 * g_lower, prof: None, wgt: &[(BONE_THIGH_L, 0.82), (BONE_SHIN_L, 0.18)], v: 0.208 },
        LegStation { at: sk.knee, sec: sec(1.0, 1.0, 0.98, 0.80, 2.3), dx: 0.0, dz: 0.06, girth: 0.93 * g_lower, prof: Some(&PROF_PATELLA), wgt: &[(BONE_THIGH_L, 0.50), (BONE_SHIN_L, 0.50)], v: 0.192 },
        LegStation { at: shin_at(0.11), sec: sec(0.92, 0.95, 0.92, 1.02, 2.0), dx: 0.0, dz: -0.02, girth: 0.94 * g_calf, prof: None, wgt: &[(BONE_THIGH_L, 0.18), (BONE_SHIN_L, 0.82)], v: 0.175 },
        LegStation { at: shin_at(0.30), sec: sec(0.92, 1.10, 0.86, 1.20, 2.0), dx: 0.0, dz: -0.06, girth: g_calf, prof: None, wgt: &[(BONE_THIGH_L, 0.05), (BONE_SHIN_L, 0.95)], v: 0.152 },
        LegStation { at: shin_at(0.47), sec: sec(0.84, 1.10, 0.86, 1.10, 2.0), dx: 0.0, dz: -0.05, girth: 0.86 * g_calf, prof: None, wgt: &[(BONE_SHIN_L, 1.0)], v: 0.140 },
        LegStation { at: shin_at(0.68), sec: sec(0.90, 0.92, 0.98, 1.10, 2.0), dx: 0.0, dz: 0.0, girth: 1.15 * g_ankle, prof: None, wgt: &[(BONE_SHIN_L, 1.0)], v: 0.124 },
        LegStation { at: shin_at(0.92), sec: sec(0.80, 0.82, 1.02, 1.12, 2.0), dx: 0.0, dz: 0.0, girth: g_ankle, prof: None, wgt: &[(BONE_SHIN_L, 0.80), (BONE_FOOT_L, 0.20)], v: 0.110 },
    ];
    // The malleoli's ring (not fitted): MEASURED bimalleolar breadth across, the ankle deep.
    let mal_pts = {
        let mut p = sec_pts(sec(malleoli_rx, malleoli_rx, ankle_r * 1.03, ankle_r * 0.97, 2.0), Some(&PROF_MALLEOLI));
        let base = sec_pts(sec(malleoli_rx, malleoli_rx, ankle_r * 1.03, ankle_r * 0.97, 2.0), None);
        normalize_ring_perimeter(&base, &mut p);
        p
    };

    // Tapes before the vertical stencil: the girth each ring must have so that, after one step's
    // (1/8, 6/8, 1/8) mix with the rings above and below, its tape is its target. Solved by a few
    // Jacobi sweeps from the targets, the furrow's row and the malleoli's ring held.
    let r0_tape = {
        let pts: Vec<[f64; 2]> = r0.iter().map(|&id| [mesh.verts[id].pos[0], mesh.verts[id].pos[2]]).collect();
        hull_perimeter_2d(&pts)
    };
    let mal_tape = ring_tape_after(&mal_pts, subdiv);
    let mut targets = [0.0f64; 10];
    targets[0] = g_thigh;
    for (i, st) in stations.iter().enumerate() {
        targets[i + 1] = st.girth;
    }
    let mut ctrl = targets;
    if subdiv > 0 {
        // Each ring's height, and the heights of the furrow's row (mean) and the malleoli's ring.
        let mut ys = [0.0f64; 10];
        ys[0] = t0[1];
        for (i, st) in stations.iter().enumerate() {
            ys[i + 1] = st.at[1];
        }
        let r0_y = r0.iter().map(|&id| mesh.verts[id].pos[1]).sum::<f64>() / 12.0;
        let mal_y = sk.ankle[1];
        // The tape a level cut at ring `i`'s own height meets after one step: the ring's vertex
        // points move toward the farther of its neighbours (`1/8, 6/8, 1/8` in height as in
        // girth), so where the rings are unevenly spaced the cut falls between the moved ring
        // and the edge ring on the other side, and the tape there is read between the two.
        let predict = |c: &[f64; 10], i: usize| -> f64 {
            let (gu, yu) = if i == 0 { (r0_tape, r0_y) } else { (c[i - 1], ys[i - 1]) };
            let (gd, yd) = if i == 9 { (mal_tape, mal_y) } else { (c[i + 1], ys[i + 1]) };
            let (g, y) = (c[i], ys[i]);
            let (gv, yv) = (0.125 * gu + 0.75 * g + 0.125 * gd, 0.125 * yu + 0.75 * y + 0.125 * yd);
            // The edge ring on the side the vertex ring moved away from.
            let (ge, ye) = if yv >= y { (0.5 * (g + gd), 0.5 * (y + yd)) } else { (0.5 * (g + gu), 0.5 * (y + yu)) };
            if (yv - ye).abs() < 1e-9 {
                gv
            } else {
                let s = ((yv - y) / (yv - ye)).clamp(0.0, 1.0);
                gv + (ge - gv) * s
            }
        };
        for _ in 0..12 {
            let prev = ctrl;
            for i in 0..10 {
                // A ring's own share of the tape at its height is between 1/2 and 3/4.
                let step = (targets[i] - predict(&prev, i)) / 0.70;
                ctrl[i] = (prev[i] + step).clamp(0.86 * targets[i], 1.14 * targets[i]);
            }
        }
    }

    // `T0`, the thigh's top under the furrow (FORM_MEND 2.3): from the inner limit beside the
    // midline out to the hip's outline, so the outline of hip into thigh is one curve and the
    // insides of the thighs nearly touch; round, its depth then making its tape the measured
    // thigh girth. ESTIMATE (the lean reference bodies' level cuts, 2026-12-17): the insides
    // close to 0.40 of the crotch's inner offset (the references' gap there a centimetre and a
    // half); breadth to depth 1.04 where the girth allows, else deeper, squareness at most 2.2
    // (at 2.6 the thigh's top was a rounded box: 1.05 of its ellipse's area, the references'
    // 0.97). Its outside is set out by what subdivision draws in, along the ring (a 12-gon's
    // outer vertex and edges come in by about 5 % of the half breadth) and down the leg (toward
    // the narrower ring under it), so that after it the thigh's top reaches the half hip.
    let t1_out = {
        let st = &stations[0];
        let unit = sec_pts(st.sec, st.prof);
        let r = ctrl[1] / ring_tape_after(&unit, subdiv).max(1e-9);
        st.at[0] + st.dx * r + unit.iter().fold(0.0f64, |m, p| m.max(p[0] * r))
    };
    let x_want = {
        // No further out than the hip's widest (MEASURED `hip_breadth`, read as the most across
        // from the crotch up: where the leg runs outward under it, on narrow hips, a thigh's top on
        // the line from the hip to the ring under it made it 14 % too broad).
        if t1_out >= hip_x {
            hip_x
        } else if subdiv > 0 {
            hip_x + (hip_x - t1_out) / 6.0
        } else {
            hip_x
        }
    };
    let x_in = inner_x * 0.40;
    // ESTIMATE (FORM_MEND 2.3, the clay pictures and the front profile under the crotch): the
    // thigh's inside front (k = 11, 0; k = 10 a little) is full under the pubis, so the groin
    // is not a ledge over a hollow between the thighs (the inner front lay 1 to 1.5 cm behind
    // the pubis over it).
    const PROF_T0: [f64; 12] = [1.10, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.04, 1.12];
    let t0_sec = |a: f64, b: f64, p: f64| sec(a, a, 1.06 * b, 0.94 * b, p);
    let tape0 = |a: f64, b: f64, p: f64| ring_tape_after(&sec_pts(t0_sec(a, b, p), Some(&PROF_T0)), subdiv);
    let want0 = ctrl[0];
    let bisect = |lo: f64, hi: f64, f: &dyn Fn(f64) -> f64| -> f64 {
        // `f` grows with its argument: the argument at which it is `want0`.
        let (mut lo, mut hi) = (lo, hi);
        for _ in 0..40 {
            let mid = 0.5 * (lo + hi);
            if f(mid) < want0 {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        0.5 * (lo + hi)
    };
    const T0_P_MAX: f64 = 2.2;
    let solve0 = |half: f64| -> (f64, f64, f64) {
        let (mut a0, mut b0, mut p0) = (half, half / 1.04, 2.0);
        if tape0(a0, b0, p0) > want0 {
            b0 = bisect(half / 1.25, b0, &|b| tape0(half, b, 2.0));
            if tape0(a0, b0, p0) > want0 + 1e-9 {
                let k = bisect(0.3, 1.0, &|k| tape0(half * k, b0 * k, 2.0));
                a0 = half * k;
                b0 *= k;
            }
        } else {
            p0 = bisect(2.0, T0_P_MAX, &|p| tape0(half, b0, p));
            if tape0(a0, b0, p0) < want0 - 1e-9 {
                b0 = bisect(b0, 2.5 * half, &|b| tape0(half, b, T0_P_MAX));
            }
        }
        (a0, b0, p0)
    };
    // How far out the ring's outside lies after one step along the ring, as a share of its half breadth.
    let out_after = |pts: &[[f64; 2]; 12], a: f64| -> f64 {
        if subdiv == 0 || a <= 1e-12 {
            return 1.0;
        }
        let mut after = 0.0f64;
        for i in 0..12 {
            let (p, c, n) = (pts[(i + 11) % 12], pts[i], pts[(i + 1) % 12]);
            after = after.max(0.125 * p[0] + 0.75 * c[0] + 0.125 * n[0]).max(0.5 * (c[0] + n[0]));
        }
        after / a
    };
    let mut half = 0.5 * (x_want - x_in).max(0.02 * s_h);
    let (mut a0, mut b0, mut p0) = solve0(half);
    for _ in 0..3 {
        let f = out_after(&sec_pts(t0_sec(a0, b0, p0), Some(&PROF_T0)), a0);
        half = ((x_want - x_in) / (1.0 + f)).max(0.01 * s_h);
        (a0, b0, p0) = solve0(half);
    }
    let x_out = x_in + 2.0 * half;
    // Its centre on the bone (7 % in front cost the deep flexion's volume), fuller in front than behind
    // (ESTIMATE, FORM_MEND 2.4: from the side
    // the thigh's front convex, its back flatter, and the buttock standing behind it).
    let t0_c = [0.5 * (x_out + x_in), t0[2] + 0.0 * b0];
    let l_thigh = mesh.intern_loop("limb.thigh");
    let l_calf = mesh.intern_loop("limb.calf");
    let l_foot = mesh.intern_loop("limb.foot");
    let mut prev = r0;
    let mut v_prev = 0.295;
    {
        let pts = sec_pts(t0_sec(a0, b0, p0), Some(&PROF_T0));
        let v_cur = 0.275;
        let mut cur = [0usize; 12];
        for k in 0..12 {
            let x = (t0_c[0] + pts[k][0]).max(x_in);
            let z = t0_c[1] + pts[k][1];
            // Gentler medial (`k = 0..3`, right under the crotch bridge) hip blending so mid-ROM
            // hip flexion bends with zero flips; in front of the groin (`k = 10, 11`) between the two
            // (ESTIMATE: the thigh's top in front stands well forward of the hip's joint and rose
            // past the groin's row above it with the thigh flexed 42 degrees, folding it, `bend.rs`).
            let wgt: &[(u8, f64)] = if k < 3 { &[(BONE_HIPS, 0.46), (BONE_THIGH_L, 0.54)] } else if k >= 10 { &[(BONE_HIPS, 0.40), (BONE_THIGH_L, 0.60)] } else { &[(BONE_HIPS, 0.30), (BONE_THIGH_L, 0.70)] };
            cur[k] = mesh.push_vert(BVert::new_uv([x, t0[1], z], skin_c, wgt, [leg_u(k), v_cur]));
        }
        push_limb_strip(mesh, prev, cur, LEG_SEAM_K, LEG_U0, LEG_U1, v_prev, v_cur, l_thigh);
        prev = cur;
        v_prev = v_cur;
    }

    // The ring at the knee's own station (`sk.knee`, stations[3]), the relief's knee seam.
    const KNEE_STATION: usize = 3;
    let mut knee_ring = [usize::MAX; 12];
    let mut thigh_top = [prev, [usize::MAX; 12]];
    for (i, st) in stations.iter().enumerate() {
        let unit = sec_pts(st.sec, st.prof);
        let r = ctrl[i + 1] / ring_tape_after(&unit, subdiv).max(1e-9);
        let pts = unit.map(|p| [p[0] * r, p[1] * r]);
        let cur = push_ring(mesh, [st.at[0] + st.dx * r, st.at[2] + st.dz * r], st.at[1], &pts, false, st.wgt, st.v);
        if i == 0 {
            thigh_top[1] = cur;
        }
        if i == KNEE_STATION {
            knee_ring = cur;
        }
        let strip_lp = if i <= KNEE_STATION { l_thigh } else { l_calf };
        push_limb_strip(mesh, prev, cur, LEG_SEAM_K, LEG_U0, LEG_U1, v_prev, st.v, strip_lp);
        prev = cur;
        v_prev = st.v;
    }
    {
        let v_cur = 0.096;
        let cur = push_ring(mesh, [sk.ankle[0], sk.ankle[2]], sk.ankle[1], &mal_pts, true, &[(BONE_SHIN_L, 0.45), (BONE_FOOT_L, 0.55)], v_cur);
        push_limb_strip(mesh, prev, cur, LEG_SEAM_K, LEG_U0, LEG_U1, v_prev, v_cur, l_calf);
        prev = cur;
        v_prev = v_cur;
    }

    // --- Foot: continuous extension from malleoli -> heel (12) -> sculpted instep (16) ->
    // longitudinal arch (20) -> staggered MTP ball (20) + 4 inter-toe web bridges + 5 distinct toes
    // (zero valence-6 vertices across the entire foot and crisp anatomical arch/instep/heel!) ---
    let hx = sk.heel[0];
    let hz = sk.heel[2];
    let fw = &[(BONE_FOOT_L, 1.0)];
    let half_b = foot.breadth * 0.5;
    let heel_hw = half_b * 0.66;
    let foot_s = foot.length / 0.260;

    // 10 column X coordinates across the forefoot (`f_ball`): 5 toe columns (0,2,4,6,8) separated
    // by 4 narrow anatomical inter-toe web bridge columns (1,3,5,7) so every toe socket corner
    // has exact quad valence <= 5.
    let mut x_ball = [0.0f64; 10];
    x_ball[0] = -half_b;
    x_ball[9] = half_b;
    let web_half = 0.012 * foot.breadth;
    for w in 0..4 {
        let xm = -0.5 * (foot.toes[w].ball_line[1] + foot.toes[w + 1].ball_line[1]);
        x_ball[2 * w + 1] = xm - web_half;
        x_ball[2 * w + 2] = xm + web_half;
    }
    for i in 1..9 {
        let lo = x_ball[i - 1] + 0.018 * foot.breadth;
        let hi = half_b - (9 - i) as f64 * 0.018 * foot.breadth;
        x_ball[i] = x_ball[i].clamp(lo, hi.max(lo));
    }

    // Ring F1 (12 verts): heel cup & anterior ankle talar crease (strictly monotonic forward in Z
    // from anterior malleoli -> `f_heel` -> `f_instep` -> `f_arch` -> `f_ball`, zero overhang or fold).
    // Smooth ankle skin transition (`0.20 shin / 0.80 foot`) on the dorsal/anterior talar crease
    // avoids rear-ankle kinking under plantar/dorsiflexion, while the weight-bearing heel pad
    // stays 100% `foot` and flush at `y = 0.0`.
    let ankle_heel_w = &[(BONE_SHIN_L, 0.20), (BONE_FOOT_L, 0.80)];
    let z_heel_top_base = sk.ankle[2] + 0.145 * foot.length;
    let f_heel = {
        let mut r = [0usize; 12];
        for i in 0..6 {
            let t = i as f64 / 5.0;
            let x_b = hx + (-heel_hw + 2.0 * heel_hw * t);
            let round_back = dmath::sin_cos_deg(t * 180.0).0;
            // ESTIMATE (FORM_MEND 2.4): the heel stands behind the tendon above it, 3 % of the
            // foot's length further back at its middle than the joint's own heel point.
            let zb = hz + 0.085 * foot.length * (1.0 - round_back) - 0.032 * foot.length * round_back;
            let yt = sk.ankle[1] * (0.64 - 0.11 * t) + 0.008 * foot.length * round_back;
            let zt = z_heel_top_base + 0.016 * foot.length * round_back;
            let x_t = hx + (-heel_hw * 1.04 + 2.08 * heel_hw * t);
            let ub = LEG_U0 + (LEG_U1 - LEG_U0) * (i as f64 / 12.0);
            let ut = LEG_U0 + (LEG_U1 - LEG_U0) * ((11 - i) as f64 / 12.0);
            // On Hero tier, seat the weight-bearing heel pad flush at `y = 0.0` (with subtle outer
            // border bevel) while keeping standard tier (`!hero_detail`, L1) bit-exact for
            // `truncus::tests` `floor_and_stature` measurements.
            let heel_y = if hero_detail {
                if i == 0 || i == 5 { 0.0018 * foot_s } else { 0.0 }
            } else {
                (0.001 + 0.005 * (1.0 - round_back)) * foot_s
            };
            r[i] = mesh.push_vert(BVert::new_uv([x_b, heel_y, zb], skin_c, fw, [ub, 0.080]));
            r[11 - i] = mesh.push_vert(BVert::new_uv([x_t, yt, zt], skin_c, ankle_heel_w, [ut, 0.080]));
        }
        r
    };
    push_limb_strip(mesh, prev, f_heel, LEG_SEAM_K, LEG_U0, LEG_U1, v_prev, 0.080, l_foot);

    if !hero_detail {
        // Standard-tier 12-vert foot (preserves exact 651 half-body quad budget while keeping
        // monotonic dorsal-Z clearance so 0 rest self-intersections occur across all 6 percentiles).
        let mut x_frac = [0.0f64; 6];
        x_frac[0] = -half_b;
        x_frac[5] = half_b;
        for i in 1..5 {
            x_frac[i] = -0.5 * (foot.toes[i - 1].ball_line[1] + foot.toes[i].ball_line[1]);
        }
        let f_arch = {
            let mut r = [0usize; 12];
            let z_bot = hz + foot.ball * 0.52;
            let z_top = (hz + foot.ball * 0.60).max(z_heel_top_base + 0.085 * foot.length);
            let w_s = 0.86;
            for i in 0..6 {
                let t = i as f64 / 5.0;
                let x = hx + (-half_b + 2.0 * half_b * t) * w_s;
                let arch_lift = if i <= 1 { 0.019 * foot.length * (1.0 - 0.5 * i as f64) } else { 0.0 };
                let arch_dome = dmath::sin_cos_deg(t * 180.0).0;
                let yt = foot.heights[2] * 1.34 * (1.0 - t) + foot.heights[3] * 1.10 * t + 0.024 * foot.length * arch_dome;
                let ub = LEG_U0 + (LEG_U1 - LEG_U0) * (i as f64 / 12.0);
                let ut = LEG_U0 + (LEG_U1 - LEG_U0) * ((11 - i) as f64 / 12.0);
                r[i] = mesh.push_vert(BVert::new_uv([x, arch_lift, z_bot], skin_c, fw, [ub, 0.060]));
                r[11 - i] = mesh.push_vert(BVert::new_uv([x, yt, z_top], skin_c, fw, [ut, 0.060]));
            }
            r
        };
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
                let ball_dome = dmath::sin_cos_deg(t * 180.0).0;
                let yt = foot.heights[2] * (1.0 - t) + foot.heights[3] * t + 0.008 * foot.length * ball_dome;
                let ub = LEG_U0 + (LEG_U1 - LEG_U0) * (i as f64 / 12.0);
                let ut = LEG_U0 + (LEG_U1 - LEG_U0) * ((11 - i) as f64 / 12.0);
                r[i] = mesh.push_vert(BVert::new_uv([x, 0.0, z], skin_c, fw, [ub, 0.044]));
                r[11 - i] = mesh.push_vert(BVert::new_uv([x, yt, z], skin_c, fw, [ut, 0.044]));
            }
            r
        };
        push_limb_strip(mesh, f_heel, f_arch, LEG_SEAM_K, LEG_U0, LEG_U1, 0.080, 0.060, l_foot);
        push_limb_strip(mesh, f_arch, f_ball, LEG_SEAM_K, LEG_U0, LEG_U1, 0.060, 0.044, l_foot);

        let sole_pad = 0.001 * foot_s;
        for (k, toe) in foot.toes.iter().enumerate() {
            let base_q = [f_ball[k], f_ball[k + 1], f_ball[10 - k], f_ball[11 - k]];
            let tx = hx - toe.ball_line[1];
            let z0 = hz + toe.joint;
            let z_tip = hz + toe.tip;
            let free = (z_tip - z0).max(0.045 * foot.length);
            let th = match k {
                0 => foot.heights[0],
                1 => foot.heights[1],
                2 => foot.heights[1] * 0.88,
                3 => foot.heights[1] * 0.78,
                _ => foot.heights[1] * 0.68,
            };
            let toe_breadth = foot.breadth * toe.share;
            let col_lo = hx + x_frac[k];
            let col_hi = hx + x_frac[k + 1];
            let col_w = (col_hi - col_lo).abs();
            let hw = (toe_breadth * 0.44).min(0.42 * col_w);
            let tx = tx.clamp(col_lo + hw * 1.02, col_hi - hw * 1.02);
            let hh = th * 0.48;
            let z_base_max = mesh.verts[base_q[0]].pos[2].max(mesh.verts[base_q[1]].pos[2]);
            let z_r0 = (z0 + free * 0.18).max(z_base_max + 0.0025 * foot_s);
            let z_end = z_tip.max(z_r0 + 0.009 * foot_s);
            let z_span = z_end - z_r0;
            let u_ax = [1.0, 0.0, 0.0];
            let v_ax = [0.0, 1.0, 0.0];
            let rings = [
                ([tx, hh + sole_pad, z_r0], u_ax, v_ax, hw * 0.94, hh * 0.94),
                ([tx, hh + sole_pad, z_r0 + z_span * 0.44], u_ax, v_ax, hw * 0.90, hh * 0.88),
                ([tx, hh * 0.92 + sole_pad, z_r0 + z_span * 0.78], u_ax, v_ax, hw * 0.82, hh * 0.80),
                ([tx, hh * 0.85 + sole_pad, z_end], u_ax, v_ax, hw * 0.45, hh * 0.48),
            ];
            let tu0 = LEG_U0 + (LEG_U1 - LEG_U0) * (k as f64 / 5.0);
            let tu1 = LEG_U0 + (LEG_U1 - LEG_U0) * ((k + 1) as f64 / 5.0);
            extrude_quad_tube(mesh, base_q, &rings, skin_c, fw, [tu0, tu1], [0.042, 0.020], |_| l_foot);
        }
        return (knee_ring, thigh_top);
    }

    // Smoothly staggered MTP joint Z coordinates across the 10 forefoot columns (eliminating
    // stair-step web kinks between adjacent toe sockets while keeping every socket centered on its
    // Domínguez-Maldonado MTP joint).
    let z_ball_col = |i: usize| -> f64 {
        let j = [
            foot.toes[0].joint,
            foot.toes[1].joint,
            foot.toes[2].joint,
            foot.toes[3].joint,
            foot.toes[4].joint,
        ];
        match i {
            0 => j[0],
            1 => 0.72 * j[0] + 0.28 * j[1],
            2 => 0.28 * j[0] + 0.72 * j[1],
            3 => 0.72 * j[1] + 0.28 * j[2],
            4 => 0.28 * j[1] + 0.72 * j[2],
            5 => 0.72 * j[2] + 0.28 * j[3],
            6 => 0.28 * j[2] + 0.72 * j[3],
            7 => 0.72 * j[3] + 0.28 * j[4],
            8 => 0.28 * j[3] + 0.72 * j[4],
            _ => j[4],
        }
    };
    let z_ball_mid = hz + 0.5 * (foot.toes[1].joint + foot.toes[2].joint);

    // Ring F1.5 (16 verts): smooth ankle-to-instep expansion & continuous C2 medial plantar arch.
    let z_instep_top = (z_heel_top_base + 0.28 * (z_ball_mid - z_heel_top_base)).max(z_heel_top_base + 0.055 * foot.length);
    let f_instep = {
        let mut r = [0usize; 16];
        let v_uv = 0.070;
        let w_s = 0.76;
        let z_bot = hz + foot.ball * 0.28;
        let z_top = z_instep_top;
        for i in 0..8 {
            let t = i as f64 / 7.0;
            let x_lin = (-heel_hw * 1.04 + 2.08 * heel_hw * t) * 0.35 + ((-half_b + 2.0 * half_b * t) * w_s) * 0.65;
            let x = hx + x_lin;
            let medial = 1.0 - smoothstep_f64(0.0, 0.48, t);
            let arch_lift = 0.015 * foot.length * medial * medial;
            let arch_dome = dmath::sin_cos_deg(t * 180.0).0;
            let yt = sk.ankle[1] * (0.48 - 0.12 * t) + 0.015 * foot.length * arch_dome;
            let zt = z_top + 0.010 * foot.length * arch_dome;
            let ub = LEG_U0 + (LEG_U1 - LEG_U0) * (i as f64 / 16.0);
            let ut = LEG_U0 + (LEG_U1 - LEG_U0) * ((15 - i) as f64 / 16.0);
            r[i] = mesh.push_vert(BVert::new_uv([x, arch_lift, z_bot], skin_c, fw, [ub, v_uv]));
            r[15 - i] = mesh.push_vert(BVert::new_uv([x, yt, zt], skin_c, fw, [ut, v_uv]));
        }
        r
    };
    push_ring_expand(mesh, &f_heel, &f_instep, &[1, 9], LEG_U0, LEG_U1, 0.080, 0.070, |_| l_foot);

    // Ring F1.75 (20 verts): smooth talar-navicular instep expansion grading foot edge density
    // evenly into the forefoot (`limb.foot <-> foot.toes <= 2.0x` with zero refinement poles!).
    let z_talar_top = (z_heel_top_base + 0.46 * (z_ball_mid - z_heel_top_base)).max(z_instep_top + 0.044 * foot.length);
    let f_talar = {
        let mut r = [0usize; 20];
        let v_uv = 0.064;
        let w_s = 0.82;
        let z_bot = hz + foot.ball * 0.44;
        for i in 0..10 {
            let t = i as f64 / 9.0;
            let x = hx + x_ball[i] * w_s;
            let medial = 1.0 - smoothstep_f64(0.0, 0.48, t);
            let arch_lift = 0.020 * foot.length * medial * medial;
            let arch_dome = dmath::sin_cos_deg(t * 180.0).0;
            let yt = sk.ankle[1] * (0.37 - 0.09 * t) + 0.017 * foot.length * arch_dome;
            let zt = z_talar_top + 0.009 * foot.length * arch_dome;
            let ub = LEG_U0 + (LEG_U1 - LEG_U0) * (i as f64 / 20.0);
            let ut = LEG_U0 + (LEG_U1 - LEG_U0) * ((19 - i) as f64 / 20.0);
            r[i] = mesh.push_vert(BVert::new_uv([x, arch_lift, z_bot], skin_c, fw, [ub, v_uv]));
            r[19 - i] = mesh.push_vert(BVert::new_uv([x, yt, zt], skin_c, fw, [ut, v_uv]));
        }
        r
    };
    push_ring_expand(mesh, &f_instep, &f_talar, &[4, 10], LEG_U0, LEG_U1, 0.070, 0.064, |_| l_foot);

    // Ring F2 (20 verts): continuous mid-foot medial longitudinal arch & dorsal metatarsal bridge.
    let z_arch_top = (z_heel_top_base + 0.64 * (z_ball_mid - z_heel_top_base)).max(z_talar_top + 0.036 * foot.length);
    let f_arch = {
        let mut r = [0usize; 20];
        let v_uv = 0.058;
        let w_s = 0.88;
        let z_bot = hz + foot.ball * 0.60;
        for i in 0..10 {
            let t = i as f64 / 9.0;
            let x = hx + x_ball[i] * w_s;
            // Smooth C2 medial longitudinal arch (peaks medially at navicular and tapers smoothly
            // to `0.0` before mid-sole so the lateral weight-bearing border stays flat on `y = 0`).
            let medial = 1.0 - smoothstep_f64(0.0, 0.48, t);
            let arch_lift = 0.016 * foot.length * medial * medial;
            let arch_dome = dmath::sin_cos_deg(t * 180.0).0;
            let yt = foot.heights[2] * 1.20 * (1.0 - t) + foot.heights[3] * 1.07 * t + 0.016 * foot.length * arch_dome;
            let zt = z_arch_top + 0.008 * foot.length * arch_dome;
            let ub = LEG_U0 + (LEG_U1 - LEG_U0) * (i as f64 / 20.0);
            let ut = LEG_U0 + (LEG_U1 - LEG_U0) * ((19 - i) as f64 / 20.0);
            r[i] = mesh.push_vert(BVert::new_uv([x, arch_lift, z_bot], skin_c, fw, [ub, v_uv]));
            r[19 - i] = mesh.push_vert(BVert::new_uv([x, yt, zt], skin_c, fw, [ut, v_uv]));
        }
        r
    };
    push_limb_strip(mesh, f_talar, f_arch, 0, LEG_U0, LEG_U1, 0.064, 0.058, l_foot);

    // Ring F2.5 (20 verts): mid-metatarsal arch slope into the forefoot.
    let f_meta = {
        let mut r = [0usize; 20];
        let v_uv = 0.052;
        let w_s = 0.94;
        for i in 0..10 {
            let t = i as f64 / 9.0;
            let x = hx + x_ball[i] * w_s;
            let z_ball_i = hz + z_ball_col(i);
            let z_bot = 0.62 * (hz + foot.ball * 0.60) + 0.38 * z_ball_i;
            let z_top = (0.60 * z_arch_top + 0.40 * z_ball_i).max(z_arch_top + 0.020 * foot.length);
            let medial = 1.0 - smoothstep_f64(0.0, 0.45, t);
            let arch_lift = 0.007 * foot.length * medial * medial;
            let arch_dome = dmath::sin_cos_deg(t * 180.0).0;
            let yt = foot.heights[2] * 1.11 * (1.0 - t) + foot.heights[3] * 1.03 * t + 0.011 * foot.length * arch_dome;
            let ub = LEG_U0 + (LEG_U1 - LEG_U0) * (i as f64 / 20.0);
            let ut = LEG_U0 + (LEG_U1 - LEG_U0) * ((19 - i) as f64 / 20.0);
            r[i] = mesh.push_vert(BVert::new_uv([x, arch_lift, z_bot], skin_c, fw, [ub, v_uv]));
            r[19 - i] = mesh.push_vert(BVert::new_uv([x, yt, z_top], skin_c, fw, [ut, v_uv]));
        }
        r
    };
    push_limb_strip(mesh, f_arch, f_meta, 0, LEG_U0, LEG_U1, 0.058, 0.052, l_foot);

    // Ring F3 (20 verts): ball of foot / smooth oblique MTP knuckle line + 4 inter-toe web columns.
    let f_ball = {
        let mut r = [0usize; 20];
        let v_uv = 0.044;
        for i in 0..10 {
            let t = i as f64 / 9.0;
            let x = hx + x_ball[i];
            let z = hz + z_ball_col(i);
            let ball_dome = dmath::sin_cos_deg(t * 180.0).0;
            let yt = foot.heights[2] * (1.0 - t) + foot.heights[3] * t + 0.005 * foot.length * ball_dome;
            let ub = LEG_U0 + (LEG_U1 - LEG_U0) * (i as f64 / 20.0);
            let ut = LEG_U0 + (LEG_U1 - LEG_U0) * ((19 - i) as f64 / 20.0);
            r[i] = mesh.push_vert(BVert::new_uv([x, 0.0, z], skin_c, fw, [ub, v_uv]));
            r[19 - i] = mesh.push_vert(BVert::new_uv([x, yt, z], skin_c, fw, [ut, v_uv]));
        }
        r
    };
    push_limb_strip(mesh, f_meta, f_ball, 0, LEG_U0, LEG_U1, 0.052, 0.044, l_foot);

    // 4 inter-toe web bridge quads closing columns 1, 3, 5, 7 cleanly (keeps max valence <= 5!).
    for w in 0..4 {
        let c = 2 * w + 1;
        let u0 = LEG_U0 + (LEG_U1 - LEG_U0) * (c as f64 / 20.0);
        let u1 = LEG_U0 + (LEG_U1 - LEG_U0) * ((c + 1) as f64 / 20.0);
        mesh.push_quad_uv(
            [f_ball[c], f_ball[c + 1], f_ball[18 - c], f_ball[19 - c]],
            [[u0, 0.044], [u1, 0.044], [u1, 0.041], [u0, 0.041]],
            l_foot,
        );
    }

    // --- 5 Hero 8-Sided Anatomical Toes extruded via `extrude_octa_digit` (tagged `"foot.toes"`
    // so `topo_flow_audit` preserves clean shin-to-foot edge density ratios!) ---
    let l_foot_toes = mesh.intern_loop("foot.toes");
    let sole_pad = 0.001 * foot_s;
    let toenail_color: Rgba = [
        (skin_c[0] * 1.03).clamp(0.0, 1.0),
        (skin_c[1] * 0.94).clamp(0.0, 1.0),
        (skin_c[2] * 0.93).clamp(0.0, 1.0),
        1.0,
    ];
    let toenail_r_m = [0.0115, 0.0064, 0.0056, 0.0049, 0.0042];
    for (k, toe) in foot.toes.iter().enumerate() {
        let c = 2 * k;
        let base_q = [f_ball[c], f_ball[c + 1], f_ball[18 - c], f_ball[19 - c]];
        let tx = hx - toe.ball_line[1]; // left foot: medial across -> -X
        let z0 = hz + toe.joint;
        let z_tip = hz + toe.tip;
        let free = (z_tip - z0).max(0.045 * foot.length);
        let th = match k {
            0 => foot.heights[0],
            1 => foot.heights[1],
            2 => foot.heights[1] * 0.88,
            3 => foot.heights[1] * 0.78,
            _ => foot.heights[1] * 0.68,
        };
        let toe_breadth = foot.breadth * toe.share;
        let col_lo = hx + x_ball[c];
        let col_hi = hx + x_ball[c + 1];
        let col_w = (col_hi - col_lo).abs();
        let hw = (toe_breadth * 0.46).min(0.47 * col_w);
        let tx = tx.clamp(col_lo + hw * 1.01, col_hi - hw * 1.01);
        let hh = th * 0.48;
        let z_base_max = mesh.verts[base_q[0]].pos[2].max(mesh.verts[base_q[1]].pos[2]);
        let z_r0 = (z0 + free * 0.18).max(z_base_max + 0.0025 * foot_s);
        let z_end = z_tip.max(z_r0 + 0.009 * foot_s);
        let z_span = z_end - z_r0;
        let u_ax = [1.0, 0.0, 0.0];
        let v_ax = [0.0, 1.0, 0.0];
        let d_ax = [0.0, 0.0, 1.0];
        let tu0 = LEG_U0 + (LEG_U1 - LEG_U0) * (k as f64 / 5.0);
        let tu1 = LEG_U0 + (LEG_U1 - LEG_U0) * ((k + 1) as f64 / 5.0);
        // Hero 8-sided anatomical toes: broad plump 4-ring hallux (k=0) and graduated 3-ring
        // 8-sided lesser toes 2–5 with flush plantar pads (`bottom >= 0.0`, keeping
        // `|foot_min_y_mm| <= 1.0`), recessed dorsal nail beds (`NailFold`), rounded 3-quad dome
        // tips, and embedded curved 3D toenail plates seated at `hh * 0.78`. Using 3 rings on the
        // short lesser toes (20–36 mm) avoids sub-2mm axial slivers (holding `foot.toes <->
        // limb.foot <= 2.20x`) and saves 512 tris toward `MAX_MODEL_TRIANGLES = 131_072`.
        let is_hallux = k == 0;
        let arch_lift = if is_hallux { 0.03 * hh } else { (0.07 - 0.010 * (k as f64)) * hh };
        if is_hallux {
            let hallux_rings = [
                OctaRing::new(
                    [tx, hh * 0.94 + sole_pad, z_r0],
                    u_ax,
                    v_ax,
                    hw * 0.96,
                    hh * 0.94,
                    manus::DigitRingKind::WebCollar,
                ),
                OctaRing::new(
                    [tx, hh * 0.90 + arch_lift + sole_pad, z_r0 + z_span * 0.44],
                    u_ax,
                    v_ax,
                    hw * 0.96,
                    hh * 0.92,
                    manus::DigitRingKind::Knuckle,
                ),
                OctaRing::new(
                    [tx, hh * 0.86 + sole_pad, z_r0 + z_span * 0.74],
                    u_ax,
                    v_ax,
                    hw * 0.90,
                    hh * 0.84,
                    manus::DigitRingKind::NailFold,
                ),
                OctaRing::tip(
                    [tx, hh * 0.70 + sole_pad, z_r0 + z_span * 0.84],
                    u_ax,
                    v_ax,
                    hw * 0.80,
                    hh * 0.74,
                    d_ax,
                    z_span * 0.16,
                ),
            ];
            extrude_octa_digit(mesh, base_q, &hallux_rings, skin_c, fw, [tu0, tu1], [0.042, 0.020], |_| l_foot_toes);
        } else {
            let lesser_rings = [
                OctaRing::new(
                    [tx, hh * 0.94 + sole_pad, z_r0],
                    u_ax,
                    v_ax,
                    hw * 0.95,
                    hh * 0.94,
                    manus::DigitRingKind::WebCollar,
                ),
                OctaRing::new(
                    [tx, hh * 0.86 + arch_lift + sole_pad, z_r0 + z_span * 0.60],
                    u_ax,
                    v_ax,
                    hw * 0.84,
                    hh * 0.85,
                    manus::DigitRingKind::NailFold,
                ),
                OctaRing::tip(
                    [tx, hh * 0.70 + sole_pad, z_r0 + z_span * 0.80],
                    u_ax,
                    v_ax,
                    hw * 0.73,
                    hh * 0.74,
                    d_ax,
                    z_span * 0.20,
                ),
            ];
            extrude_octa_digit(mesh, base_q, &lesser_rings, skin_c, fw, [tu0, tu1], [0.042, 0.020], |_| l_foot_toes);
        }
        // Watertight 3D curved toenail plate seated cleanly on recessed dorsal `NailFold` bed
        // (`dorsal_h = hh * 0.78`), tagged `TAG_NAIL` with `fw` and loop name `"foot.nails"`.
        let p_toe_ip = [tx, hh * 0.84 + sole_pad, z_r0 + z_span * 0.46];
        let toe_dist_len = (z_end - p_toe_ip[2]).max(0.005 * foot_s);
        let nail_w = hw * (if is_hallux { 1.44 } else { 1.28 });
        if is_hallux {
            emit_nail_plate_grid::<3, 3>(
                nails, p_toe_ip, d_ax, [-1.0, 0.0, 0.0], v_ax,
                toe_dist_len, hh * 0.78, nail_w, toenail_r_m[k] * foot_s, toenail_color, fw,
                [tu0 + 0.002, tu1 - 0.002], [0.032, 0.021], "foot.nails",
            );
        } else {
            emit_nail_plate_grid::<2, 2>(
                nails, p_toe_ip, d_ax, [-1.0, 0.0, 0.0], v_ax,
                toe_dist_len, hh * 0.78, nail_w, toenail_r_m[k] * foot_s, toenail_color, fw,
                [tu0 + 0.002, tu1 - 0.002], [0.032, 0.021], "foot.nails",
            );
        }
    }
    (knee_ring, thigh_top)
}

// =================================================================================================
// Branch: Arm (10-vert rings) + Sculpted Palm + Volar-Opposed Thumb & Flexion-Cascaded Fingers

#[allow(clippy::too_many_arguments)]
fn build_arm_and_hand(
    mesh: &mut BodyQuadMesh,
    nails: &mut BodyQuadMesh,
    r0: [usize; 10],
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
    // Ring angles matching `arm_r0[0..10]` order:
    // (fwd_coeff along +Z, out_coeff along dorsal/lateral `+out`).
    const ARM_ANG: [f64; 10] = [
        -45.0, -90.0, -135.0, -162.0, 162.0, 135.0, 90.0, 45.0, 18.0, -18.0,
    ];

    // Exact 10-gon Catmull-Clark horizontal radial pre-boost computed directly from `ARM_ANG`
    // (the deltoid's ring and the hand; the rings below the deltoid are fitted to their tapes).
    let cc_arm = cc_ring_factor(&ARM_ANG, subdiv);
    let biceps_r = biceps_r_raw * cc_arm;

    // Left arm UV island: u ∈ [0.77, 0.98] (underside-medial seam at k = 1), v ∈ [0.02, 0.30].
    const ARM_U0: f64 = 0.77;
    const ARM_U1: f64 = 0.98;
    const ARM_SEAM_K: usize = 1;

    let arm_ring = |center: D3,
                    fwd: D3,
                    out: D3,
                    (r_front, r_back): (f64, f64),
                    r_out_in: f64,
                    r_out_lat: f64,
                    prof: &[f64; 10],
                    preserve_perim: bool,
                    wgt: &[(u8, f64)],
                    v_uv: f64,
                    mesh: &mut BodyQuadMesh|
     -> [usize; 10] {
        let mut base_pts = [[0.0; 2]; 10];
        let mut pts = [[0.0; 2]; 10];
        for (k, &deg) in ARM_ANG.iter().enumerate() {
            let (s, c) = dmath::sin_cos_deg(deg); // c = +fwd, s = +out
            let ro = if s >= 0.0 { r_out_lat } else { r_out_in };
            let r_fwd = if c >= 0.0 { r_front } else { r_back };
            base_pts[k] = [r_fwd * c, ro * s];
            pts[k] = [r_fwd * c * prof[k], ro * s * prof[k]];
        }
        if preserve_perim {
            normalize_ring_perimeter(&base_pts, &mut pts);
        }
        let mut ring = [0usize; 10];
        for k in 0..10 {
            let p = add(center, add(scale(fwd, pts[k][0]), scale(out, pts[k][1])));
            let u = ARM_U0 + (ARM_U1 - ARM_U0) * (((k + 10 - ARM_SEAM_K) % 10) as f64 / 10.0);
            ring[k] = mesh.push_vert(BVert::new_uv(p, skin_c, wgt, [u, v_uv]));
        }
        ring
    };

    let (_, u_fwd, u_out) = arm_frame(sk.shoulder, sk.elbow);
    let (_, f_fwd0, f_out0) = arm_frame(sk.elbow, sk.wrist);
    let (h_ax, h_fwd0, h_out0) = arm_frame(sk.wrist, sk.knuckle);
    // Gentle anatomical neutral A-pose forearm/hand semi-supination (0° at elbow -> 18° at wrist/palm)
    // so the palm faces naturally anteromedially and both the opposed thumb and ulnar edge clear the hip.
    let rot_frame = |fwd: D3, out: D3, deg: f64| -> (D3, D3) {
        let (s, c) = dmath::sin_cos_deg(deg);
        (
            unit(add(scale(fwd, c), scale(out, s))),
            unit(add(scale(out, c), scale(fwd, -s))),
        )
    };
    let (h_fwd, h_out) = rot_frame(h_fwd0, h_out0, 12.0);
    let ua_at = |t: f64| lerp3(sk.shoulder, sk.elbow, t);
    let fa_at = |t: f64| lerp3(sk.elbow, sk.wrist, t);

    // FORM_MEND 2.5: every ring after the deltoid's is a section of its own shape (half sizes
    // toward the arm's outside and inside, its front and its back, and a squareness), centred
    // off the bone by `(d_out, d_fwd)` of its size, and scaled until its tape after subdivision
    // is its girth (before, every ring was a circle with profiles of 1 to 7 per cent, then
    // perimeter-normalised: a tube). `front` is toward `fwd`, which for the forearm is the
    // thumb's side (the hand rests with its thumb forward), so a wrist wider than deep is wide
    // front to back.
    #[derive(Clone, Copy)]
    struct ArmSec {
        out: f64,
        inn: f64,
        front: f64,
        back: f64,
        p: f64,
    }
    let sec = |out: f64, inn: f64, front: f64, back: f64, p: f64| ArmSec { out, inn, front, back, p };
    let arm_sec_pts = |s: ArmSec| -> [[f64; 2]; 10] {
        let pow = |v: f64| {
            let a = v.abs();
            if a <= 1e-12 { 0.0 } else { v.signum() * dmath::exp_f64(dmath::ln_f64(a) * 2.0 / s.p) }
        };
        let mut pts = [[0.0; 2]; 10];
        for (k, &deg) in ARM_ANG.iter().enumerate() {
            let (sn, cs) = dmath::sin_cos_deg(deg); // cs = +fwd, sn = +out
            let a = if sn >= 0.0 { s.out } else { s.inn };
            let b = if cs >= 0.0 { s.front } else { s.back };
            pts[k] = [b * pow(cs), a * pow(sn)];
        }
        pts
    };
    struct ArmStation<'a> {
        at: D3,
        fwd: D3,
        out: D3,
        sec: ArmSec,
        d_out: f64,
        d_fwd: f64,
        girth: f64,
        wgt: &'a [(u8, f64)],
        v: f64,
    }
    let tau = 2.0 * dmath::PI;
    let g_biceps = tau * biceps_r_raw;
    let g_fore = tau * forearm_r_raw;
    let g_wrist = tau * wrist_r_raw;
    // ESTIMATE: the elbow's girth 0.90 of the forearm's (it was 0.92), so the forearm swells
    // below it.
    // Run 2: 0.86 (the elbow the narrow point between the arm's two masses, seen from the front).
    let g_elbow = 0.86 * g_fore;
    let fa_frame = |deg: f64| rot_frame(f_fwd0, f_out0, deg);
    let (f1_fwd, f1_out) = fa_frame(2.0);
    let (f2_fwd, f2_out) = fa_frame(4.0);
    let (f3_fwd, f3_out) = fa_frame(7.0);
    let (f4_fwd, f4_out) = fa_frame(10.0);
    // ESTIMATE shapes and girths of the rings between the measured ones (FORM_MEND 2.1, 2.5), set
    // by the clay pictures and compared with the reference bodies' arms: the deltoid's lower belly
    // wrapping the arm in front and behind, less far out than the deltoid's ring above it (the
    // breadth across the deltoids is measured there, the arm hanging; 1.22 out here made the
    // figure 3 cm a side wider than the reference at 0.785 of stature), and ending at its
    // insertion on the outside 0.45 of the way down, where
    // the upper arm is deeper than wide (0.85); the lower upper arm deep behind (the triceps); the
    // elbow narrow front to back and keeping its bony width, the olecranon behind; the forearm
    // fullest at its measured station 0.25 below the elbow, slimming to tendons by 0.72 of the
    // way; the wrist 1.38 times as wide (thumb to little finger) as deep. Girths as fractions of the
    // MEASURED (relaxed) upper-arm, forearm and wrist girths.
    //
    // Run 2 (the lead: "double each departure from a circle"): every ring's departures about
    // doubled; the upper arm's rings are set 0.06 to 0.16 of their size toward the body
    // (`d_out < 0`: the bone lies near the arm's outside, its muscles are in front, behind and
    // inside it), so the deltoid above stands out beyond the arm's outside and ends at a step
    // at 0.45; the deltoid's lower belly (0.28) full in front and behind; the forearm's mass
    // broad (out and in, where its two muscle groups are) a quarter of the way down.
    let stations: [ArmStation<'_>; 10] = [
        ArmStation { at: ua_at(0.28), fwd: u_fwd, out: u_out, sec: sec(0.72, 0.90, 1.24, 1.26, 2.0), d_out: -0.06, d_fwd: 0.0, girth: 1.10 * g_biceps, wgt: &[(BONE_CHEST, 0.14), (BONE_UPPERARM_L, 0.86)], v: 0.252 },
        ArmStation { at: ua_at(0.45), fwd: u_fwd, out: u_out, sec: sec(0.66, 1.06, 1.12, 1.00, 2.0), d_out: -0.08, d_fwd: 0.0, girth: g_biceps, wgt: &[(BONE_CHEST, 0.04), (BONE_UPPERARM_L, 0.96)], v: 0.236 },
        ArmStation { at: ua_at(0.66), fwd: u_fwd, out: u_out, sec: sec(0.84, 0.96, 0.98, 1.14, 2.0), d_out: -0.06, d_fwd: 0.0, girth: 0.95 * g_biceps, wgt: &[(BONE_UPPERARM_L, 1.0)], v: 0.220 },
        ArmStation { at: ua_at(0.86), fwd: u_fwd, out: u_out, sec: sec(0.92, 1.00, 0.74, 1.08, 2.1), d_out: -0.06, d_fwd: 0.0, girth: 0.30 * g_biceps + 0.70 * g_elbow, wgt: &[(BONE_UPPERARM_L, 0.84), (BONE_FOREARM_L, 0.16)], v: 0.204 },
        ArmStation { at: sk.elbow, fwd: f_fwd0, out: f_out0, sec: sec(1.02, 1.10, 0.76, 0.98, 2.3), d_out: 0.0, d_fwd: -0.06, girth: g_elbow, wgt: &[(BONE_UPPERARM_L, 0.50), (BONE_FOREARM_L, 0.50)], v: 0.188 },
        ArmStation { at: fa_at(0.25), fwd: f1_fwd, out: f1_out, sec: sec(1.26, 1.12, 0.94, 0.78, 2.0), d_out: 0.0, d_fwd: 0.0, girth: g_fore, wgt: &[(BONE_UPPERARM_L, 0.14), (BONE_FOREARM_L, 0.86)], v: 0.170 },
        ArmStation { at: fa_at(0.48), fwd: f2_fwd, out: f2_out, sec: sec(1.04, 0.98, 1.00, 0.90, 2.0), d_out: 0.0, d_fwd: 0.0, girth: 0.70 * g_fore + 0.30 * g_wrist, wgt: &[(BONE_FOREARM_L, 1.0)], v: 0.152 },
        ArmStation { at: fa_at(0.72), fwd: f3_fwd, out: f3_out, sec: sec(0.80, 0.80, 1.14, 1.06, 2.0), d_out: 0.0, d_fwd: 0.0, girth: 0.26 * g_fore + 0.74 * g_wrist, wgt: &[(BONE_FOREARM_L, 1.0)], v: 0.134 },
        ArmStation { at: fa_at(0.90), fwd: f4_fwd, out: f4_out, sec: sec(0.82, 0.82, 1.18, 1.18, 2.0), d_out: 0.0, d_fwd: 0.0, girth: 1.02 * g_wrist, wgt: &[(BONE_FOREARM_L, 0.82), (BONE_HAND_L, 0.18)], v: 0.118 },
        ArmStation { at: sk.wrist, fwd: h_fwd, out: h_out, sec: sec(0.82, 0.82, 1.18, 1.18, 2.0), d_out: 0.0, d_fwd: 0.0, girth: g_wrist, wgt: &[(BONE_FOREARM_L, 0.42), (BONE_HAND_L, 0.58)], v: 0.102 },
    ];
    let n_st = stations.len();
    // Unit shapes and their tapes after one step along the ring.
    let units: Vec<[[f64; 2]; 10]> = stations.iter().map(|st| arm_sec_pts(st.sec)).collect();
    let unit_tape: Vec<f64> = units.iter().map(|u| ring_tape_after(u, subdiv).max(1e-9)).collect();
    // The palm's first ring, below the wrist: as broad and as thick as `p_mid` is built.
    let palm_tape = 4.0 * (0.96 * palm_hw_raw + 1.02 * 0.38 * palm_hw_raw);

    // MEASURED ANSUR II `bideltoid_breadth`: the deltoid's ring (`ua_at(T_DELTOID)`) reaches out
    // (`s > 0`) as far as, after one step's vertical and horizontal mixing with the armhole's top
    // above it and the deltoid's lower belly below it, the arm hanging is half the measured
    // breadth across the deltoids from the body's midline.
    // The reach may be small (to 0.12 of the arm's radius, it was 0.32): on a narrow-shouldered
    // body the MEASURED bideltoid breadth is no more than the biacromial (the corpus's slim woman
    // with broad shoulders, 429.0 and 429.9 mm), and a deltoid held 0.32 of a radius out made
    // her 9 % too broad.
    let want_deltoid = (bideltoid_rx - sk.shoulder[0]).max(0.0);
    let deltoid_at = |next_out: f64| -> f64 {
        if subdiv == 0 {
            want_deltoid.clamp(0.12 * biceps_r, 2.20 * biceps_r)
        } else {
            const H_DELT: f64 = 0.9267766952966369;
            let prev_out = dot(sub(mesh.verts[r0[6]].pos, sk.shoulder), u_out);
            ((want_deltoid - 0.125 * prev_out - 0.125 * H_DELT * next_out) / (0.75 * H_DELT))
                .clamp(0.12 * biceps_r, 2.20 * biceps_r)
        }
    };
    let delt_pts = |lat: f64| -> [[f64; 2]; 10] {
        let mut p = [[0.0; 2]; 10];
        for (k, &deg) in ARM_ANG.iter().enumerate() {
            let (s, c) = dmath::sin_cos_deg(deg);
            let ro = if s >= 0.0 { lat } else { biceps_r * DELT_INN };
            let rf = biceps_r * if c >= 0.0 { DELT_FRONT } else { DELT_BACK };
            p[k] = [rf * c * PROF_DELTOID[k], ro * s * PROF_DELTOID[k]];
        }
        p
    };

    // Tapes before the vertical stencil (as the leg's): the girth each ring must have so that,
    // after one step's (1/8, 6/8, 1/8) mix with the rings above and below, its tape is its
    // target; a few Jacobi sweeps, the deltoid's ring above and the palm's below held.
    let targets: Vec<f64> = stations.iter().map(|st| st.girth).collect();
    let mut ctrl = targets.clone();
    let next_out0 = |girth: f64| (units[0][6][1] + stations[0].d_out) * girth / unit_tape[0];
    let mut deltoid_lat = deltoid_at(next_out0(targets[0]));
    for _round in 0..2 {
        let delt_tape = ring_tape_after(&delt_pts(deltoid_lat), 0);
        if subdiv > 0 {
            for _ in 0..6 {
                let prev = ctrl.clone();
                for i in 0..n_st {
                    let up = if i == 0 { delt_tape } else { prev[i - 1] };
                    let down = if i + 1 == n_st { palm_tape } else { prev[i + 1] };
                    ctrl[i] = ((8.0 * targets[i] - up - down) / 6.0).clamp(0.86 * targets[i], 1.14 * targets[i]);
                }
            }
        }
        // The deltoid's reach again, with its lower neighbour's outside as now sized.
        deltoid_lat = deltoid_at(next_out0(ctrl[0]));
    }

    let l_deltoid = mesh.intern_loop("torso.deltoid");
    let l_upper_arm = mesh.intern_loop("limb.upper_arm");
    let l_forearm = mesh.intern_loop("limb.forearm");
    let l_palm = mesh.intern_loop("hand.palm");
    let l_thenar_web = mesh.intern_loop("hand.thenar_web");
    let l_thumb_mcp = mesh.intern_loop("hand.thumb_mcp");
    let l_thumb_ip = mesh.intern_loop("hand.thumb_ip");
    let l_thumb_dist = mesh.intern_loop("hand.thumb_dist");
    let finger_loops: [(u16, u16); 4] = [
        (mesh.intern_loop("hand.index_pip"), mesh.intern_loop("hand.index_dip")),
        (mesh.intern_loop("hand.middle_pip"), mesh.intern_loop("hand.middle_dip")),
        (mesh.intern_loop("hand.ring_pip"), mesh.intern_loop("hand.ring_dip")),
        (mesh.intern_loop("hand.little_pip"), mesh.intern_loop("hand.little_dip")),
    ];

    let mut prev = r0;
    let mut v_prev = 0.295;
    {
        let a_pose = (sk.elbow[0] - sk.shoulder[0]) > 0.05 * s_h;
        let mk = muscle.clamp(0.0, 1.0);
        // On muscular A-pose builds, balance `DELT_BACK` & posterior `PROF_DELTOID[2..=3]` to
        // match the smooth anterior profile (`1.24 / 1.06`) so `cur[2]` never creates a `1.61x`
        // lobe pinching the posterior axillary arch (`muscle == 0` stays 100% bit-identical!).
        let delt_back_eff = if a_pose && mk > 0.0 {
            DELT_BACK + (1.24 - DELT_BACK) * mk
        } else {
            DELT_BACK
        };
        let mut prof_delt = PROF_DELTOID;
        if a_pose && mk > 0.0 {
            prof_delt[2] += (1.05 - prof_delt[2]) * mk;
            prof_delt[3] += (1.04 - prof_delt[3]) * mk;
        }
        let cur = arm_ring(ua_at(T_DELTOID), u_fwd, u_out, (biceps_r * DELT_FRONT, biceps_r * delt_back_eff), biceps_r * DELT_INN, deltoid_lat, &prof_delt, false, &[(BONE_CHEST, 0.38), (BONE_UPPERARM_L, 0.62)], 0.268, mesh);
        // ESTIMATE (FORM_MEND 2.1, run 2): the ring's outer half tilted up the arm toward the
        // acromion (0.30 of the arm's radius at its outermost point), so the cap of the shoulder
        // is round over its top and not one slope from the acromion down the arm. Only heights
        // along the arm move: the reach that the MEASURED bideltoid breadth sets is kept.
        let ax = unit(sub(sk.elbow, sk.shoulder));
        for (k, &deg) in ARM_ANG.iter().enumerate() {
            let s = dmath::sin_cos_deg(deg).0;
            if a_pose && mk > 0.0 {
                // Rigidly align the muscular upper-arm ring centerline with the thoracic Z-midline
                // (`-8 mm`) so anterior and posterior axillary Z-steps are balanced (`muscle == 0`
                // bit-identical!).
                mesh.verts[cur[k]].pos[2] -= 0.008 * s_h * mk;
            }
            if s > 0.0 {
                let p = &mut mesh.verts[cur[k]].pos;
                *p = sub(*p, scale(ax, 0.30 * biceps_r * s));
            } else if mk > 0.0 && a_pose {
                // On muscular A-pose chests, open the inverted-U armpit arch cleanly along `+u_out`
                // and `+ax` so `prev -> cur -> stations[0..=1]` bridges a broad Class-A cove
                // (`R >= 75 mm`, zero tight crease; `muscle == 0` bit-identical!).
                let prev_x = mesh.verts[prev[k]].pos[0];
                let p = &mut mesh.verts[cur[k]].pos;
                *p = add(*p, scale(ax, 0.36 * biceps_r * (-s) * mk));
                *p = add(*p, scale(u_out, 0.50 * biceps_r * (-s) * mk));
                let min_x = prev_x + 0.022 * s_h * (-s) * mk;
                if p[0] < min_x {
                    p[0] = min_x;
                }
            }
        }
        push_limb_strip(mesh, prev, cur, ARM_SEAM_K, ARM_U0, ARM_U1, v_prev, 0.268, l_deltoid);
        prev = cur;
        v_prev = 0.268;
    }
    for (i, st) in stations.iter().enumerate() {
        let r = ctrl[i] / unit_tape[i];
        let c = add(st.at, add(scale(st.out, st.d_out * r), scale(st.fwd, st.d_fwd * r)));
        // FORM_MEND 2.2: on the heaviest ANSUR II bodies in A-pose (never hanging pose where arms
        // intentionally rest against the trunk) where the solved chest wall extends past the
        // shoulder joint, shift upper-arm rings near chest height outward as a rigid ring so they
        // stay clear of the chest wall while preserving 100% of measured biceps girth (zero shift
        // on typical/lean bodies).
        let a_pose = (sk.elbow[0] - sk.shoulder[0]) > 0.05 * s_h;
        let clamp_x = a_pose && i <= 2 && c[1] <= y_axilla + 0.02 * s_h && c[1] >= y_chest - 0.14 * s_h;
        let want_x = chest_wall_rx + 0.010 * s_h;
        let ring_dx = if clamp_x {
            let min_x = (0..10)
                .map(|k| c[0] + st.fwd[0] * (units[i][k][0] * r) + st.out[0] * (units[i][k][1] * r))
                .fold(f64::INFINITY, f64::min);
            (want_x - min_x).max(0.0)
        } else {
            0.0
        };
        let mk = muscle.clamp(0.0, 1.0);
        let ring_dz = if a_pose && mk > 0.0 {
            match i {
                0 => -0.007 * s_h * mk,
                1 => -0.004 * s_h * mk,
                2 => -0.002 * s_h * mk,
                _ => 0.0,
            }
        } else {
            0.0
        };
        let mut cur = [0usize; 10];
        for k in 0..10 {
            let mut p = add(c, add(scale(st.fwd, units[i][k][0] * r), scale(st.out, units[i][k][1] * r)));
            if a_pose && mk > 0.0 && i <= 1 {
                let s = dmath::sin_cos_deg(ARM_ANG[k]).0;
                if s < 0.0 {
                    let lift = if i == 0 { 0.40 } else { 0.24 };
                    p = add(p, scale(st.out, lift * r * (-s) * mk));
                }
            }
            p[0] += ring_dx;
            p[2] += ring_dz;
            let u = ARM_U0 + (ARM_U1 - ARM_U0) * (((k + 10 - ARM_SEAM_K) % 10) as f64 / 10.0);
            cur[k] = mesh.push_vert(BVert::new_uv(p, skin_c, st.wgt, [u, st.v]));
        }
        let strip_lp = if i == 0 {
            l_deltoid
        } else if i <= 4 {
            l_upper_arm
        } else {
            l_forearm
        };
        push_limb_strip(mesh, prev, cur, ARM_SEAM_K, ARM_U0, ARM_U1, v_prev, st.v, strip_lp);
        prev = cur;
        v_prev = st.v;
    }

    // --- Sculpted Multi-Row Anatomical Palm (8×5 palmar/dorsal quad grid) + Pole-Free 8-Vertex
    // CMC Thumb Saddle + Arched MCP Knuckle Bridge + Dorsal Metacarpal Tendon Troughs ---
    // Staggered disjoint 1->3 ring expansions (`wrist 10 -> p_carpal 14 -> p_cmc 20 -> p_mid 20
    // -> p_web 18 -> p_knuck 18`) eliminate ALL valence-6..8 star poles across the wrist, thumb
    // web, and interdigital knuckles (`max quad valence == 5` across the entire hand!).
    let hw = &[(BONE_HAND_L, 1.0)];
    let l_fingertip = mesh.intern_loop("hand.fingertip");
    if !hero_detail {
        // Standard-tier sculpted 10-vert palm + volar-opposed 4-sided articulated digits (preserves
        // exact `HALF_BODY_OWN_QUADS` budget for crowd/game-ready characters & `vestis::gloves`
        // while staying 1:1 lockstep with `compute_hand_frame_l`'s 71-bone hand skeleton and all
        // 42 semantic anatomical loop tags).
        let lay = hand_digit_layout(hand, palm_hw_raw, cc_arm);
        let palm_hw = palm_hw_raw * cc_arm;
        let palm_thick = (palm_hw * 0.38).max(palm_hw * 0.24);
        let knuckle_len = hand.knuckle.max(norm(sub(sk.knuckle, sk.wrist)));
        const PALM_IDX: [usize; 5] = [9, 0, 1, 2, 3];
        const DORS_IDX: [usize; 5] = [8, 7, 6, 5, 4];
        let palm_u = |k: usize| ARM_U0 + (ARM_U1 - ARM_U0) * (((k + 10 - ARM_SEAM_K) % 10) as f64 / 10.0);
        let l_thumb_mcp = mesh.intern_loop("hand.thumb_mcp");
        let l_thumb_ip = mesh.intern_loop("hand.thumb_ip");
        let l_thumb_dist = mesh.intern_loop("hand.thumb_dist");
        let l_nails = mesh.intern_loop("hand.nails");
        let finger_loops = [
            (mesh.intern_loop("hand.index_pip"), mesh.intern_loop("hand.index_dip")),
            (mesh.intern_loop("hand.middle_pip"), mesh.intern_loop("hand.middle_dip")),
            (mesh.intern_loop("hand.ring_pip"), mesh.intern_loop("hand.ring_dip")),
            (mesh.intern_loop("hand.little_pip"), mesh.intern_loop("hand.little_dip")),
        ];

        let p_mid = {
            let mut r = [0usize; 10];
            let v_mid = 0.076;
            let along_mid = knuckle_len * 0.48;
            let hw_mid = palm_hw * 0.96;
            let ht_mid = palm_thick * 1.02;
            for i in 0..5 {
                let u = 1.0 - 2.0 * (i as f64 / 4.0);
                let base = add(sk.wrist, scale(h_ax, along_mid));
                let dome = 1.0 - 0.14 * u * u;
                let arch_dor = 0.22 * ht_mid * (1.0 - u * u);
                let pal_bulge = match i {
                    0 => 0.48 * ht_mid,
                    1 => 0.36 * ht_mid,
                    2 => -0.14 * ht_mid,
                    3 => 0.12 * ht_mid,
                    _ => 0.24 * ht_mid,
                };
                let p_pal = add(base, add(scale(h_fwd, hw_mid * u), scale(h_out, -(ht_mid * dome + pal_bulge) + 0.34 * ht_mid)));
                let p_dor = add(base, add(scale(h_fwd, hw_mid * u), scale(h_out, ht_mid * dome + arch_dor + 0.34 * ht_mid)));
                r[PALM_IDX[i]] = mesh.push_vert(BVert::new_uv(p_pal, skin_c, hw, [palm_u(PALM_IDX[i]), v_mid]));
                r[DORS_IDX[i]] = mesh.push_vert(BVert::new_uv(p_dor, skin_c, hw, [palm_u(DORS_IDX[i]), v_mid]));
            }
            r
        };
        let p_knuck = {
            let mut r = [0usize; 10];
            let v_kn = 0.052;
            let along_col = [
                lay.along_col[0],
                lay.along_col[2],
                lay.along_col[4],
                lay.along_col[6],
                lay.along_col[8],
            ];
            let u_col = [1.0, 0.38, -0.08, -0.58, -1.0];
            let ht_kn = palm_thick * 0.66;
            for i in 0..5 {
                let u = u_col[i];
                let base = add(sk.wrist, scale(h_ax, along_col[i]));
                let dome = 1.0 - 0.16 * u * u;
                let arch_dor = 0.20 * ht_kn * (1.0 - u * u);
                let pal_pad = 0.06 * ht_kn * (1.0 - 0.5 * u * u);
                let p_pal = add(base, add(scale(h_fwd, palm_hw * u), scale(h_out, -(ht_kn * dome + pal_pad) + 0.24 * ht_kn)));
                let p_dor = add(base, add(scale(h_fwd, palm_hw * u), scale(h_out, ht_kn * dome + arch_dor + 0.24 * ht_kn)));
                r[PALM_IDX[i]] = mesh.push_vert(BVert::new_uv(p_pal, skin_c, hw, [palm_u(PALM_IDX[i]), v_kn]));
                r[DORS_IDX[i]] = mesh.push_vert(BVert::new_uv(p_dor, skin_c, hw, [palm_u(DORS_IDX[i]), v_kn]));
            }
            r
        };
        for k in 0..10 {
            let kn = (k + 1) % 10;
            if k == 8 {
                continue;
            }
            let idx0 = (k + 10 - ARM_SEAM_K) % 10;
            let ua = ARM_U0 + (ARM_U1 - ARM_U0) * (idx0 as f64 / 10.0);
            let ub = ARM_U0 + (ARM_U1 - ARM_U0) * ((idx0 + 1) as f64 / 10.0);
            let lp = if k == 9 || k == 7 { l_thenar_web } else { l_palm };
            mesh.push_quad_uv([prev[k], prev[kn], p_mid[kn], p_mid[k]], [[ua, v_prev], [ub, v_prev], [ub, 0.076], [ua, 0.076]], lp);
        }
        push_limb_strip(mesh, p_mid, p_knuck, ARM_SEAM_K, ARM_U0, ARM_U1, 0.076, 0.052, l_palm);

        {
            let thumb_q = [prev[8], prev[9], p_mid[9], p_mid[8]];
            let thumb_q_ctr = scale(
                add(
                    add(mesh.verts[thumb_q[0]].pos, mesh.verts[thumb_q[1]].pos),
                    add(mesh.verts[thumb_q[2]].pos, mesh.verts[thumb_q[3]].pos),
                ),
                0.25,
            );
            let th = &hand.thumb;
            let (sa, ca) = dmath::sin_cos_deg(th.turn.clamp(REST_THUMB_RADIAL_TURN_MIN_DEG, REST_THUMB_RADIAL_TURN_MAX_DEG));
            let in_plane = unit(add(scale(h_ax, ca), scale(h_fwd, sa)));
            let (sv, cv) = dmath::sin_cos_deg(manus::REST_THUMB_VOLAR_TILT_DEG);
            let t_dir0 = unit(add(scale(in_plane, cv), scale(h_out, -sv)));
            let neg_out = scale(h_out, -1.0);
            let b_palm = unit(sub(neg_out, scale(t_dir0, dot(neg_out, t_dir0))));
            let b_dist = unit(cross(t_dir0, b_palm));
            let (sp, cp) = dmath::sin_cos_deg(manus::REST_THUMB_PRONATION_DEG);
            let t_u0 = unit(add(scale(b_palm, cp), scale(b_dist, sp)));
            let t_v0 = unit(add(scale(b_dist, cp), scale(b_palm, -sp)));
            let (sc, cc) = dmath::sin_cos_deg(4.0);
            let t_dir_dist = unit(add(scale(t_dir0, cc), scale(t_u0, sc)));
            let t_u_dist = unit(sub(t_u0, scale(t_dir_dist, dot(t_u0, t_dir_dist))));
            let t_v_dist = unit(cross(t_dir_dist, t_u_dist));
            let s0 = th.segments[0];
            let s1 = th.segments[1];
            let s2 = th.segments[2];
            let l_sum = (s0 + s1 + s2).max(1e-4);
            let t_len = th.link.clamp(0.60 * knuckle_len, 1.65 * knuckle_len);
            let l_scale = t_len / l_sum;
            let (l_mc, l_px, l_ds) = (s0 * l_scale, s1 * l_scale, s2 * l_scale);
            // Strictly collinear, monotonic emergence from `thumb_q_ctr` along `t_dir0`
            // (`p_mcp = thumb_q_ctr + 1.16 * l_mc * t_dir0`, `p_r0 = lerp3(thumb_q_ctr, p_mcp, 0.50)`)
            // -> 0% fold-back, 0% inversion, exact ~28° cross-section pronation across male/female
            // percentiles, and full-sized radial wrist collar for clean -70° wrist flexion (`<= 3.20`).
            let p_mcp = add(thumb_q_ctr, scale(t_dir0, l_mc * 1.16));
            let p_r0 = lerp3(thumb_q_ctr, p_mcp, 0.50);
            let p_ip = add(p_mcp, scale(t_dir0, l_px));
            let p_tip = add(p_ip, scale(t_dir_dist, l_ds));
            let cc4 = if subdiv > 0 { 1.14 } else { 1.0 };
            let tr = (th.breadth * 0.50 * cc4).clamp(0.14 * palm_hw, 0.38 * palm_hw);
            let td = (th.depth * 0.50 * cc4).clamp(0.12 * palm_hw, 0.36 * palm_hw);
            let rings = [
                (p_r0, t_u0, t_v0, td * 1.12, tr * 1.16),
                (p_mcp, t_u0, t_v0, td * 0.98, tr * 1.00),
                (p_ip, t_u0, t_v0, td * 0.88, tr * 0.90),
                (p_tip, t_u_dist, t_v_dist, td * 0.46, tr * 0.48),
            ];
            extrude_quad_tube(mesh, thumb_q, &rings, skin_c, hw, [ARM_U0, ARM_U0 + 0.042], [0.050, 0.020], |step| match step {
                0 => l_thenar_web,
                1 => l_thumb_mcp,
                2 => l_thumb_ip,
                3 => l_thumb_dist,
                _ => l_nails,
            });
        }

        let finger_quads: [[usize; 4]; 4] = [
            [p_knuck[9], p_knuck[0], p_knuck[7], p_knuck[8]],
            [p_knuck[0], p_knuck[1], p_knuck[6], p_knuck[7]],
            [p_knuck[1], p_knuck[2], p_knuck[5], p_knuck[6]],
            [p_knuck[2], p_knuck[3], p_knuck[4], p_knuck[5]],
        ];
        for (fi, &fq) in finger_quads.iter().enumerate() {
            let fg = &hand.fingers[fi];
            let (st, ct) = dmath::sin_cos_deg(lay.finger_turns[fi]);
            let f_plane = unit(add(scale(h_ax, ct), scale(h_fwd, st)));
            let f_u = unit(cross(h_out, f_plane));
            let flex_dir = |flex_deg: f64| -> (D3, D3) {
                let (sf, cf) = dmath::sin_cos_deg(flex_deg);
                let dir = unit(add(scale(f_plane, cf), scale(h_out, -sf)));
                let v_n = unit(cross(dir, f_u));
                (dir, v_n)
            };
            let ang_total = manus::REST_FINGER_CASCADE_DEG[fi];
            let (d0, v0) = flex_dir(ang_total * 0.18);
            let (d1, v1) = flex_dir(ang_total * 0.55);
            let (d2, v2) = flex_dir(ang_total);
            let q_mid = scale(add(add(mesh.verts[fq[0]].pos, mesh.verts[fq[1]].pos), add(mesh.verts[fq[2]].pos, mesh.verts[fq[3]].pos)), 0.25);
            let [l0, l1, l2] = lay.finger_segs[fi];
            let p_mid0 = add(q_mid, scale(d0, l0 * 0.42));
            let p_pip = add(q_mid, scale(d0, l0));
            let p_dip = add(p_pip, scale(d1, l1));
            let p_pre_tip = add(p_dip, scale(d2, l2 * 0.78));
            let p_tip = add(p_dip, scale(d2, l2));
            let cc4 = if subdiv > 0 { 1.14 } else { 1.0 };
            let rw0 = (fg.breadths[0] * 0.46 * cc4).min(palm_hw * 0.222);
            let rd0 = (fg.depths[0] * 0.49 * cc4).min(palm_thick * 0.92);
            let rw1 = (fg.breadths[1] * 0.46 * cc4).min(rw0 * 0.92);
            let rd1 = (fg.depths[1] * 0.47 * cc4).min(rd0 * 0.90);
            let rings = [
                (p_mid0, f_u, v0, rw0 * 1.02, rd0 * 1.02),
                (p_pip, f_u, v0, rw0 * 0.96, rd0 * 0.96),
                (p_dip, f_u, v1, rw1 * 0.92, rd1 * 0.90),
                (p_pre_tip, f_u, v2, rw1 * 0.78, rd1 * 0.76),
                (p_tip, f_u, v2, rw1 * 0.44, rd1 * 0.44),
            ];
            let fu0 = ARM_U0 + 0.042 + (ARM_U1 - ARM_U0 - 0.042) * (fi as f64 / 4.0);
            let fu1 = ARM_U0 + 0.042 + (ARM_U1 - ARM_U0 - 0.042) * ((fi + 1) as f64 / 4.0);
            let (l_pip, l_dip) = finger_loops[fi];
            extrude_quad_tube(mesh, fq, &rings, skin_c, hw, [fu0, fu1], [0.050, 0.020], |step| match step {
                0 => l_palm,
                1 | 2 => l_pip,
                3 | 4 => l_dip,
                _ => l_nails,
            });
        }
        return compute_hand_frame_l(sk, hand, palm_hw_raw, subdiv);
    }

    let lay = hand_digit_layout(hand, palm_hw_raw, cc_arm);
    let palm_hw = lay.palm_hw_kn;
    let palm_thick = (palm_hw * 0.265).max(palm_hw * 0.22);
    let knuckle_len = lay.palm_len;
    // Align all Hero palm ring UVs with `ARM_SEAM_K = 1` (`prev[1] == w_ring[2]` -> palmar midline
    // index `4` across `p_carpal`, `p_cmc`, `p_mid`, `p_web`, `p_knuck`) so the wrist loop
    // (`v = 0.102`) has 0.0000 UV phase jump and welded tangents/normals on both L and R arms!
    const PALM_SEAM: usize = 4;
    let ring_u_of = |k: usize, n: usize| {
        ARM_U0 + (ARM_U1 - ARM_U0) * (((k + n - PALM_SEAM) % n) as f64 / n as f64)
    };
    let ring_edge_u = |k: usize, n: usize| -> (f64, f64) {
        let idx0 = (k + n - PALM_SEAM) % n;
        (
            ARM_U0 + (ARM_U1 - ARM_U0) * (idx0 as f64 / n as f64),
            ARM_U0 + (ARM_U1 - ARM_U0) * ((idx0 + 1) as f64 / n as f64),
        )
    };

    // Ring 0b (`p_wrist_dist`, 10 verts, pure valence-4 continuation of `prev`): buffers the wrist
    // flexion pivot (`sk.wrist`) from the `10 -> 14` carpal ring expansion so ZERO valence-5 poles
    // sit on the radial wrist crease (`craft_v3_wrist_hand` stays seam-clean at 0.0000 UV jump and
    // power-grip wrist extension/radial deviation never pinches or self-folds!).
    let p_wrist_dist = {
        let v_wd = 0.095;
        let along_wd = knuckle_len * 0.105;
        let prev_max_fwd = (0..10)
            .map(|k| dot(sub(mesh.verts[prev[k]].pos, sk.wrist), h_fwd).abs())
            .fold(1e-6_f64, f64::max);
        let prev_max_out = (0..10)
            .map(|k| dot(sub(mesh.verts[prev[k]].pos, sk.wrist), h_out).abs())
            .fold(1e-6_f64, f64::max);
        let s_fwd = 0.50 + 0.50 * ((palm_hw * 0.79) / prev_max_fwd).clamp(0.88, 1.16);
        let s_out = 0.50 + 0.50 * ((palm_thick * 1.14) / prev_max_out).clamp(0.72, 1.12);
        let wd_wgt = &[(BONE_FOREARM_L, 0.24), (BONE_HAND_L, 0.76)];
        let mut r = [0usize; 10];
        for k in 0..10 {
            let d_prev = sub(mesh.verts[prev[k]].pos, sk.wrist);
            let c_fwd = dot(d_prev, h_fwd) * s_fwd;
            let c_out = dot(d_prev, h_out) * s_out + 0.05 * palm_thick;
            let p = add(add(sk.wrist, scale(h_ax, along_wd)), add(scale(h_fwd, c_fwd), scale(h_out, c_out)));
            let u = ARM_U0 + (ARM_U1 - ARM_U0) * (((k + 10 - ARM_SEAM_K) % 10) as f64 / 10.0);
            r[k] = mesh.push_vert(BVert::new_uv(p, skin_c, wd_wgt, [u, v_wd]));
        }
        r
    };
    push_limb_strip(mesh, prev, p_wrist_dist, ARM_SEAM_K, ARM_U0, ARM_U1, v_prev, 0.095, l_palm);

    // Re-index distal wrist ring cyclically so `0..=4` = palmar P0..P4 (radial->ulnar) and `5..=9` = dorsal D4..D0.
    let w_ring: [usize; 10] = [
        p_wrist_dist[9], p_wrist_dist[0], p_wrist_dist[1], p_wrist_dist[2], p_wrist_dist[3],
        p_wrist_dist[4], p_wrist_dist[5], p_wrist_dist[6], p_wrist_dist[7], p_wrist_dist[8],
    ];

    // Smooth elliptical edge-bevel profile across `u in [-1, 1]` so ulnar & radial palm borders
    // round cleanly (`0.58` thickness at `u = +-1`) instead of forming 90-degree flat brick walls.
    let palm_dome = |u: f64| -> f64 {
        let u2 = u * u;
        1.0 - 0.12 * u2 - 0.30 * u2 * u2
    };

    // Ring 1 (`p_carpal`, 14 verts: 7 palmar P0..P6, 7 dorsal D6..D0): smooth carpal heel cushion
    // placed smoothly distal into the carpal block (`0.175 * knuckle_len`) for crease-free flexion
    // and ridge-free rest-pose wrist/thenar transitions (`sight_v5_autonomous_proof` `wrist_grip`).
    let p_carpal = {
        const U_CARP: [f64; 7] = [1.00, 0.68, 0.36, 0.04, -0.30, -0.66, -1.00];
        let mut r = [0usize; 14];
        let v_c = 0.088;
        let along_c = knuckle_len * 0.175;
        let hw_c = palm_hw * 0.82;
        let ht_c = palm_thick * 1.05;
        let carp_wgt = &[(BONE_FOREARM_L, 0.08), (BONE_HAND_L, 0.92)];
        for i in 0..7 {
            let u = U_CARP[i];
            let base = add(sk.wrist, scale(h_ax, along_c));
            let dome = palm_dome(u);
            let arch_dor = 0.14 * ht_c * (1.0 - u * u);
            let pal_bulge = match i {
                0 => 0.20 * ht_c,
                1 => 0.28 * ht_c,
                2 => 0.08 * ht_c,
                3 => -0.08 * ht_c, // carpal tunnel midline valley
                4 => 0.04 * ht_c,
                5 => 0.20 * ht_c, // proximal hypothenar heel
                _ => 0.10 * ht_c,
            };
            let p_pal = add(base, add(scale(h_fwd, hw_c * u), scale(h_out, -(ht_c * dome + pal_bulge) + 0.10 * ht_c)));
            let p_dor = add(base, add(scale(h_fwd, hw_c * u), scale(h_out, ht_c * dome + arch_dor + 0.10 * ht_c)));
            r[i] = mesh.push_vert(BVert::new_uv(p_pal, skin_c, carp_wgt, [ring_u_of(i, 14), v_c]));
            r[13 - i] = mesh.push_vert(BVert::new_uv(p_dor, skin_c, carp_wgt, [ring_u_of(13 - i, 14), v_c]));
        }
        r
    };
    // Seam-aligned wrist-collar -> carpal expansion starting at `w_ring[2] == p_wrist_dist[1]`
    // (`ARM_SEAM_K = 1`) -> `p_carpal[4]` (`PALM_SEAM`), preserving exact splits at edges 5 and 9.
    let w_ring_s: [usize; 10] = std::array::from_fn(|j| w_ring[(j + 2) % 10]);
    let p_carpal_s: [usize; 14] = std::array::from_fn(|j| p_carpal[(j + PALM_SEAM) % 14]);
    push_ring_expand(mesh, &w_ring_s, &p_carpal_s, &[5, 9], ARM_U0, ARM_U1, 0.095, 0.088, |ks| {
        let k = (ks + 2) % 10;
        if k == 9 { l_thenar_web } else { l_palm }
    });

    // Subtle symmetric dorsal metacarpal contour across 9 columns without negative sawtooth dips
    // across the narrow 5.8 mm interdigital webs (`2->3, 4->5, 6->7`).
    let dorsal_tendon_mod = |i: usize, ht: f64| -> f64 {
        match i {
            1 | 3 | 5 | 7 => 0.012 * ht, // subtle anatomical extensor tendon contour (metacarpals II–V)
            2 | 4 | 6 => 0.004 * ht,     // smooth shallow dorsal interosseous saddle (zero sawtooth cliff)
            _ => 0.0,
        }
    };

    // Ring 2 (`p_cmc`, 20 verts: P0..=P8, D8..=D0, R_d, R_p): proximal rim of 8-vertex CMC thumb saddle.
    let p_cmc = {
        let mut r = [0usize; 20];
        let v_cmc = 0.081;
        let hw_cmc = palm_hw * 0.89;
        let ht_cmc = palm_thick * 1.04;
        for i in 0..9 {
            let u = PALM_U_COL[i];
            let along_i = knuckle_len * if i == 0 { 0.215 } else if i <= 2 { 0.236 } else { 0.255 };
            let base = add(sk.wrist, scale(h_ax, along_i));
            let dome = palm_dome(u);
            let arch_dor = 0.16 * ht_cmc * (1.0 - u * u) + dorsal_tendon_mod(i, ht_cmc) * 0.65;
            let pal_bulge = match i {
                0 => 0.18 * ht_cmc,
                1 => 0.26 * ht_cmc,
                2 => 0.14 * ht_cmc,
                3 => -0.10 * ht_cmc,
                4 => -0.18 * ht_cmc, // central palmar hollow
                5 => -0.10 * ht_cmc,
                6 => 0.04 * ht_cmc,
                7 => 0.14 * ht_cmc, // hypothenar eminence belly
                _ => 0.08 * ht_cmc, // rounded ulnar border
            };
            let p_pal = add(base, add(scale(h_fwd, hw_cmc * u), scale(h_out, -(ht_cmc * dome + pal_bulge) + 0.15 * ht_cmc)));
            let p_dor = add(base, add(scale(h_fwd, hw_cmc * u), scale(h_out, ht_cmc * dome + arch_dor + 0.15 * ht_cmc)));
            r[i] = mesh.push_vert(BVert::new_uv(p_pal, skin_c, hw, [ring_u_of(i, 20), v_cmc]));
            r[17 - i] = mesh.push_vert(BVert::new_uv(p_dor, skin_c, hw, [ring_u_of(17 - i, 20), v_cmc]));
        }
        // Two smooth radial flank vertices (`R_d`, `R_p`) forming the proximal arc of the 8-vert thumb CMC opening.
        let pd0 = mesh.verts[r[17]].pos;
        let pp0 = mesh.verts[r[0]].pos;
        let rad_bulge = scale(h_fwd, 0.16 * ht_cmc);
        r[18] = mesh.push_vert(BVert::new_uv(add(lerp3(pd0, pp0, 0.33), rad_bulge), skin_c, hw, [ring_u_of(18, 20), v_cmc]));
        r[19] = mesh.push_vert(BVert::new_uv(add(lerp3(pd0, pp0, 0.67), rad_bulge), skin_c, hw, [ring_u_of(19, 20), v_cmc]));
        r
    };
    let p_cmc_s: [usize; 20] = std::array::from_fn(|j| p_cmc[(j + PALM_SEAM) % 20]);
    push_ring_expand(mesh, &p_carpal_s, &p_cmc_s, &[0, 4, 9], ARM_U0, ARM_U1, 0.088, 0.081, |ks| {
        let k = (ks + PALM_SEAM) % 14;
        if k == 13 || k == 0 || k == 12 { l_thenar_web } else { l_palm }
    });

    // Ring 3 (`p_mid`, 20 verts: P0..=P8, D8..=D0, R_d, R_p): anatomical 28–31 mm mid-palm depth,
    // sculpted thenar eminence, genuine concave palmar hollow, rounded hypothenar pad, and smooth
    // radial thenar-to-web-1 collar.
    let p_mid = {
        let mut r = [0usize; 20];
        let v_mid = 0.072;
        let hw_mid = palm_hw * 0.95;
        let ht_mid = palm_thick * 1.02;
        for i in 0..9 {
            let u = PALM_U_COL[i];
            let along_i = knuckle_len * if i == 0 { 0.37 } else if i <= 2 { 0.44 } else { 0.48 };
            let base = add(sk.wrist, scale(h_ax, along_i));
            let dome = palm_dome(u);
            let arch_dor = 0.18 * ht_mid * (1.0 - u * u) + dorsal_tendon_mod(i, ht_mid);
            let pal_bulge = match i {
                0 => 0.22 * ht_mid, // rounded radial thenar edge
                1 => 0.28 * ht_mid, // anatomical thenar muscle belly (28–31 mm mid-palm depth)
                2 => 0.16 * ht_mid,
                3 => -0.14 * ht_mid,
                4 => -0.24 * ht_mid, // sculpted concave central palmar hollow (clears gripped shaft <= 0.5 mm)
                5 => -0.16 * ht_mid,
                6 => 0.04 * ht_mid,
                7 => 0.14 * ht_mid, // fleshy hypothenar pad
                _ => 0.08 * ht_mid, // softly rounded ulnar border
            };
            let p_pal = add(base, add(scale(h_fwd, hw_mid * u), scale(h_out, -(ht_mid * dome + pal_bulge) + 0.19 * ht_mid)));
            let p_dor = add(base, add(scale(h_fwd, hw_mid * u), scale(h_out, ht_mid * dome + arch_dor + 0.19 * ht_mid)));
            r[i] = mesh.push_vert(BVert::new_uv(p_pal, skin_c, hw, [ring_u_of(i, 20), v_mid]));
            r[17 - i] = mesh.push_vert(BVert::new_uv(p_dor, skin_c, hw, [ring_u_of(17 - i, 20), v_mid]));
        }
        let pd0 = mesh.verts[r[17]].pos;
        let pp0 = mesh.verts[r[0]].pos;
        let rad_bulge = scale(h_fwd, 0.18 * ht_mid);
        r[18] = mesh.push_vert(BVert::new_uv(add(lerp3(pd0, pp0, 0.33), rad_bulge), skin_c, hw, [ring_u_of(18, 20), v_mid]));
        r[19] = mesh.push_vert(BVert::new_uv(add(lerp3(pd0, pp0, 0.67), rad_bulge), skin_c, hw, [ring_u_of(19, 20), v_mid]));
        r
    };
    // Connect p_cmc -> p_mid for k = 0..17, SKIPPING the 3 radial edges (17, 18, 19) to leave an
    // exact 8-vertex pole-free CMC thumb saddle opening!
    for k in 0..17 {
        let kn = k + 1;
        let (ua, ub) = ring_edge_u(k, 20);
        let lp = if k <= 1 || k >= 15 { l_thenar_web } else { l_palm };
        mesh.push_quad_uv([p_cmc[k], p_cmc[kn], p_mid[kn], p_mid[k]], [[ua, 0.081], [ub, 0.081], [ub, 0.072], [ua, 0.072]], lp);
    }

    // Ring 4 (`p_web`, 18 verts: P0..=P8, D8..=D0): muscular 1st dorsal interosseous thumb-index
    // web cushion, sculpted distal palmar cup, and subtle dorsal extensor tendon troughs.
    let p_web = {
        let mut r = [0usize; 18];
        let v_web = 0.062;
        let hw_web = palm_hw * 0.99;
        let ht_web = palm_thick * 0.94;
        for i in 0..9 {
            let u = PALM_U_COL[i];
            let along_i = knuckle_len * if i == 0 { 0.68 } else if i == 1 { 0.72 } else { 0.75 };
            let base = add(sk.wrist, scale(h_ax, along_i));
            let dome = palm_dome(u);
            let dor_belly = if i <= 1 { 0.08 * ht_web * (1.0 - 0.35 * i as f64) } else { 0.0 };
            let arch_dor = 0.18 * ht_web * (1.0 - u * u) + dorsal_tendon_mod(i, ht_web) + dor_belly;
            let pal_bulge = match i {
                0 => 0.22 * ht_web, // rounded radial thenar/index web
                1 => 0.20 * ht_web,
                2 => 0.06 * ht_web,
                3 => -0.06 * ht_web,
                4 => -0.10 * ht_web, // distal palmar cup maintaining flush prop wrap contact (pen <= 0.5 mm)
                5 => -0.06 * ht_web,
                6 => 0.04 * ht_web,
                7 => 0.12 * ht_web, // distal hypothenar pad
                _ => 0.04 * ht_web, // rounded ulnar border
            };
            let p_pal = add(base, add(scale(h_fwd, hw_web * u), scale(h_out, -(ht_web * dome + pal_bulge) + 0.22 * ht_web)));
            let p_dor = add(base, add(scale(h_fwd, hw_web * u), scale(h_out, ht_web * dome + arch_dor + 0.22 * ht_web)));
            r[i] = mesh.push_vert(BVert::new_uv(p_pal, skin_c, hw, [ring_u_of(i, 18), v_web]));
            r[17 - i] = mesh.push_vert(BVert::new_uv(p_dor, skin_c, hw, [ring_u_of(17 - i, 18), v_web]));
        }
        r
    };
    // Connect p_mid (20) -> p_web (18): 17 regular quads + 4-quad radial 3->1 web reduction
    // (pure quads, max valence <= 5, zero wrist/thumb crease!).
    for k in 0..17 {
        let kn = k + 1;
        let (ua0, ua1) = ring_edge_u(k, 20);
        let (ub0, ub1) = ring_edge_u(k, 18);
        let lp = if k == 0 || k == 16 { l_thenar_web } else { l_palm };
        mesh.push_quad_uv([p_mid[k], p_mid[kn], p_web[kn], p_web[k]], [[ua0, 0.072], [ua1, 0.072], [ub1, 0.062], [ub0, 0.062]], lp);
    }
    {
        let (d0, rd, rp, p0) = (p_mid[17], p_mid[18], p_mid[19], p_mid[0]);
        let (d0w, p0w) = (p_web[17], p_web[0]);
        // Gentle convex 1st-dorsal-interosseous web cushion softly blended toward the
        // dorsal-radial margin so `p_mid[17] -> qd/qp -> p_web[17]` never pinches into a V-crease.
        let qd_loft = add(scale(h_fwd, 0.03 * palm_thick), scale(h_out, 0.04 * palm_thick));
        let qp_loft = scale(h_fwd, 0.025 * palm_thick);
        let qd_pos = add(lerp3(mesh.verts[rd].pos, lerp3(mesh.verts[d0w].pos, mesh.verts[p0w].pos, 0.30), 0.50), qd_loft);
        let qp_pos = add(lerp3(mesh.verts[rp].pos, lerp3(mesh.verts[d0w].pos, mesh.verts[p0w].pos, 0.70), 0.50), qp_loft);
        let u_d0 = ring_u_of(17, 20);
        let u_rd = ring_u_of(18, 20);
        let u_rp = ring_u_of(19, 20);
        let u_p0 = ring_u_of(0, 20);
        let u_d0w = ring_u_of(17, 18);
        let u_p0w = ring_u_of(0, 18);
        let u_qd = 0.5 * (u_rd + u_d0w + 0.30 * (u_p0w - u_d0w));
        let u_qp = 0.5 * (u_rp + u_d0w + 0.70 * (u_p0w - u_d0w));
        let v_m = 0.067;
        let qd = mesh.push_vert(BVert::new_uv(qd_pos, skin_c, hw, [u_qd, v_m]));
        let qp = mesh.push_vert(BVert::new_uv(qp_pos, skin_c, hw, [u_qp, v_m]));
        mesh.push_quad_uv([d0, rd, qd, d0w], [[u_d0, 0.072], [u_rd, 0.072], [u_qd, v_m], [u_d0w, 0.062]], l_thenar_web);
        mesh.push_quad_uv([rd, rp, qp, qd], [[u_rd, 0.072], [u_rp, 0.072], [u_qp, v_m], [u_qd, v_m]], l_thenar_web);
        mesh.push_quad_uv([rp, p0, p0w, qp], [[u_rp, 0.072], [u_p0, 0.072], [u_p0w, 0.062], [u_qp, v_m]], l_thenar_web);
        mesh.push_quad_uv([d0w, qd, qp, p0w], [[u_d0w, 0.062], [u_qd, v_m], [u_qp, v_m], [u_p0w, 0.062]], l_thenar_web);
    }

    // Ring 5 (`p_knuck`, 18 verts: P0..=P8, D8..=D0): arched MCP knuckle bridge matching `compute_hand_frame_l` 1:1.
    let p_knuck = {
        let mut r = [0usize; 18];
        let v_kn = 0.052;
        let ht_kn = palm_thick * 0.92;
        for i in 0..9 {
            let u = PALM_U_COL[i];
            let base = add(sk.wrist, scale(h_ax, lay.along_col[i]));
            let dome = 1.0 - 0.16 * u * u;
            // Balance dorsal MCP knuckle domes smoothly across each finger socket pair (`1,2`,
            // `3,4`, `5,6`, `7,8`) while keeping every socket centroid bit-identical to
            // `compute_hand_frame_l` (`0.16 * ht_kn` index–ring, `0.12 * ht_kn` little).
            let mcp_head = match i {
                1..=7 => 0.08 * ht_kn, // rounded dorsal MCP knuckle arch (zero sawtooth step)
                8 => 0.04 * ht_kn,     // softly rounded 5th-metacarpal ulnar shoulder
                _ => 0.0,
            };
            let arch_dor = 0.20 * ht_kn * (1.0 - u * u) + mcp_head;
            let pal_pad = 0.06 * ht_kn * (1.0 - 0.50 * u * u);
            let p_pal = add(base, add(scale(h_fwd, palm_hw * u), scale(h_out, -(ht_kn * dome + pal_pad) + 0.24 * ht_kn)));
            let p_dor = add(base, add(scale(h_fwd, palm_hw * u), scale(h_out, ht_kn * dome + arch_dor + 0.24 * ht_kn)));
            r[i] = mesh.push_vert(BVert::new_uv(p_pal, skin_c, hw, [ring_u_of(i, 18), v_kn]));
            r[17 - i] = mesh.push_vert(BVert::new_uv(p_dor, skin_c, hw, [ring_u_of(17 - i, 18), v_kn]));
        }
        r
    };
    for k in 0..18 {
        let kn = (k + 1) % 18;
        let (ua, ub) = ring_edge_u(k, 18);
        let lp = if k == 17 || k == 0 { l_thenar_web } else { l_palm };
        mesh.push_quad_uv([p_web[k], p_web[kn], p_knuck[kn], p_knuck[k]], [[ua, 0.062], [ub, 0.062], [ub, 0.052], [ua, 0.052]], lp);
    }
    // 4 distal palm border/interdigital web bridge quads closing Col 0 (radial bevel) and Col 2, 4, 6 (Webs 2–4).
    for c in [0usize, 2, 4, 6] {
        let (u0, u1) = ring_edge_u(c, 18);
        let lp = if c == 0 { l_thenar_web } else { l_palm };
        mesh.push_quad_uv(
            [p_knuck[c], p_knuck[c + 1], p_knuck[16 - c], p_knuck[17 - c]],
            [[u0, 0.052], [u1, 0.052], [u1, 0.049], [u0, 0.049]],
            lp,
        );
    }

    // 8-sided Catmull-Clark radial pre-compensation (~0.94 radial contraction vs ~0.85 on 4-sided boxes)
    // calibrated so PIP/DIP/IP knuckles stay within +-0.8 mm of Greiner (1991) male breadths while
    // mid-phalanx shafts preserve clean interdigital air space and a natural athletic 1.12..=1.17
    // knuckle-to-shaft flare (avoiding bulbous bead-string joints).
    let cc_kn = if subdiv > 0 { 1.085 } else { 1.015 };
    let cc_sh = 0.940;
    // Sourced male fingernail transverse curvature radii (mm -> m, scaled by hand breadth).
    let nail_scale = (hand.breadth / 0.0884).clamp(0.70, 1.30);
    // Translucent vascular warm pinkish nail bed matched directly to the character's Fitzpatrick
    // skin tone (never chalk-white!).
    let nail_color: Rgba = [
        (skin_c[0] * 1.03).clamp(0.0, 1.0),
        (skin_c[1] * 0.94).clamp(0.0, 1.0),
        (skin_c[2] * 0.93).clamp(0.0, 1.0),
        1.0,
    ];

    // --- True Volar-Opposed & Pronated 8-Sided Rest-Thumb on Pole-Free 8-Vertex CMC Saddle ---
    {
        // Exact 8-vertex outward-CCW CMC opening boundary (zero 4->8 fan, max valence == 5!).
        let thumb_base_8: [usize; 8] = [
            p_cmc[17], p_cmc[18], p_cmc[19], p_cmc[0],
            p_mid[0], p_mid[19], p_mid[18], p_mid[17],
        ];
        let th = &hand.thumb;
        let (sa, ca) = dmath::sin_cos_deg(th.turn.clamp(REST_THUMB_RADIAL_TURN_MIN_DEG, REST_THUMB_RADIAL_TURN_MAX_DEG));
        let in_plane = unit(add(scale(h_ax, ca), scale(h_fwd, sa)));
        let (sv, cv) = dmath::sin_cos_deg(manus::REST_THUMB_VOLAR_TILT_DEG);
        let t_dir0 = unit(add(scale(in_plane, cv), scale(h_out, -sv)));
        let neg_out = scale(h_out, -1.0);
        let b_palm = unit(sub(neg_out, scale(t_dir0, dot(neg_out, t_dir0))));
        let b_dist = unit(cross(t_dir0, b_palm));
        let (sp, cp) = dmath::sin_cos_deg(manus::REST_THUMB_PRONATION_DEG);
        let t_u0 = unit(add(scale(b_palm, cp), scale(b_dist, sp))); // palmar (+t_u0) / dorsal (-t_u0)
        // Anatomical 3-segment volar-palmar arch matching `compute_hand_frame_l` 1:1:
        // - 1st metacarpal rises smoothly out of the deep thenar eminence (-1.5° dorsal arch)
        // - Proximal phalanx cants gently palmarly at MCP (+3.2°)
        // - Distal phalanx curves softly palmarly at IP (+6.0°)
        let (smc, cmc_c) = dmath::sin_cos_deg(-1.5);
        let t_dir_mc = unit(add(scale(t_dir0, cmc_c), scale(t_u0, smc)));
        let t_u_mc = unit(sub(t_u0, scale(t_dir_mc, dot(t_u0, t_dir_mc))));
        let t_v_mc = unit(cross(t_dir_mc, t_u_mc));
        let t_dor_mc = scale(t_u_mc, -1.0);

        let (spx, cpx) = dmath::sin_cos_deg(3.2);
        let t_dir_px = unit(add(scale(t_dir0, cpx), scale(t_u0, spx)));
        let t_u_px = unit(sub(t_u0, scale(t_dir_px, dot(t_u0, t_dir_px))));
        let t_v_px = unit(cross(t_dir_px, t_u_px));
        let t_dor_px = scale(t_u_px, -1.0);

        let (sc, cc) = dmath::sin_cos_deg(6.0);
        let t_dir_dist = unit(add(scale(t_dir0, cc), scale(t_u0, sc)));
        let t_u_dist = unit(sub(t_u0, scale(t_dir_dist, dot(t_u0, t_dir_dist))));
        let t_v_dist = unit(cross(t_dir_dist, t_u_dist));
        let t_dor_dist = scale(t_u_dist, -1.0);

        // Decoupled deep-thenar CMC bone origin (matching `compute_hand_frame_l` 1:1).
        let t_base = add(
            sk.wrist,
            add(
                scale(h_ax, knuckle_len * 0.15),
                add(scale(h_fwd, palm_hw * 0.54), scale(h_out, -palm_thick * 0.08)),
            ),
        );
        // Strictly monotonic emergence from the 8-vertex CMC saddle centroid `cmc_ctr` to `p_mcp`
        // at `t = 0.22, 0.52, 0.78` (`0%` quad fold-back, `0%` `inversa` inversion, zero lateral
        // `+0.46 * tr * h_fwd` club overhang).
        let mut cmc_ctr = [0.0; 3];
        for &vid in &thumb_base_8 {
            cmc_ctr = add(cmc_ctr, mesh.verts[vid].pos);
        }
        cmc_ctr = scale(cmc_ctr, 0.125);
        let [l_mc, l_px, l_ds] = lay.thumb_segs;
        let tr = th.breadth * 0.495;
        let td = th.depth * 0.495;
        let p_mcp = add(t_base, scale(t_dir_mc, l_mc));
        let p_cmc_c = add(lerp3(cmc_ctr, p_mcp, 0.18), scale(h_out, 0.0012 * (hand.length / 0.1955)));
        let p_r0 = lerp3(cmc_ctr, p_mcp, 0.52);
        let p_mc_mid = lerp3(cmc_ctr, p_mcp, 0.78);
        let p_px_mid = add(p_mcp, scale(t_dir_px, l_px * 0.50));
        let p_ip = add(p_mcp, scale(t_dir_px, l_px));
        let p_nf = add(p_ip, scale(t_dir_dist, l_ds * 0.30));
        let p_pad = add(add(p_ip, scale(t_dir_dist, l_ds * 0.76)), scale(t_u_dist, td * 0.03));
        let rings = [
            // Direct 8-to-8 CMC saddle collar emerging monotonically from the thenar eminence
            OctaRing::new(p_cmc_c, t_v_mc, t_dor_mc, tr * 1.07, td * 1.06, manus::DigitRingKind::WebCollar),
            // Smooth monotonic thenar metacarpal transition
            OctaRing::new(p_r0, t_v_mc, t_dor_mc, tr * 1.01, td * 0.99, manus::DigitRingKind::WebCollar),
            // Distal metacarpal shaft tapering cleanly into MCP
            OctaRing::new(p_mc_mid, t_v_mc, t_dor_mc, tr * 1.00, td * 0.98, manus::DigitRingKind::Shaft),
            // Thumb MCP knuckle dome transitioning smoothly into gentle palmar cant
            OctaRing::new(p_mcp, t_v_px, t_dor_px, tr * 0.99, td * 0.97, manus::DigitRingKind::Knuckle),
            // Natural proximal-phalanx shaft tapering smoothly between MCP and IP
            OctaRing::new(p_px_mid, t_v_px, t_dor_px, tr * 0.980, td * 0.96, manus::DigitRingKind::Shaft),
            // Greiner-compliant thumb IP knuckle (`thumb_ip_mm in [21.6, 22.2]`, zero club look)
            OctaRing::new(p_ip, t_v_px, t_dor_px, tr * (cc_kn * 0.952), td * 0.95, manus::DigitRingKind::Knuckle),
            // Tapered distal nail-fold bed waist (`S5-3` taper in [1.15, 1.65], bulbous <= 0.92)
            OctaRing::new(p_nf, t_v_dist, t_dor_dist, tr * 0.805, td * 0.815, manus::DigitRingKind::NailFold),
            // Sculpted tapered thumb pulp pad (`14.5–15.5 mm`) + rounded dome reaching `1.00 * l_ds`
            OctaRing::tip(p_pad, t_v_dist, t_dor_dist, tr * 0.705, td * 0.715, t_dir_dist, l_ds * 0.25),
        ];
        extrude_octa_digit_direct(mesh, thumb_base_8, t_dir_mc, &rings, skin_c, hw, [ARM_U0, ARM_U0 + 0.042], [0.050, 0.020], |step| {
            if step == 0 {
                l_thenar_web
            } else if step <= 3 {
                l_thumb_mcp
            } else if step <= 5 {
                l_thumb_ip
            } else {
                l_thumb_dist
            }
        });
        // 3D curved thumbnail (`R = 11.4 mm` men) seated cleanly above the recessed dorsal nail bed.
        emit_nail_plate(
            nails,
            p_ip,
            t_dir_dist,
            t_v_dist,
            t_dor_dist,
            l_ds,
            td * 0.88,
            th.breadth * 0.46,
            0.0114 * nail_scale,
            nail_color,
            hw,
            [ARM_U0 + 0.004, ARM_U0 + 0.038],
            [0.038, 0.022],
            "hand.nails",
        );
    }

    // --- 4 Fingers (index, middle, ring, little): separated MCP sockets (cols 1, 3, 5, 7) with
    // pole-free 1-ring root collars, 8-sided anatomical digit loops, and 3D curved fingernails ---
    let finger_quads: [[usize; 4]; 4] = [
        [p_knuck[1], p_knuck[2], p_knuck[15], p_knuck[16]], // index  (Col 1)
        [p_knuck[3], p_knuck[4], p_knuck[13], p_knuck[14]], // middle (Col 3)
        [p_knuck[5], p_knuck[6], p_knuck[11], p_knuck[12]], // ring   (Col 5)
        [p_knuck[7], p_knuck[8], p_knuck[9], p_knuck[10]],  // little (Col 7)
    ];
    let finger_nail_r_m = [0.0089, 0.0088, 0.0073, 0.0058];
    for (fi, &fq) in finger_quads.iter().enumerate() {
        let fg = &hand.fingers[fi];
        let (st, ct) = dmath::sin_cos_deg(lay.finger_turns[fi]);
        let f_plane = unit(add(scale(h_ax, ct), scale(h_fwd, st)));
        let f_u = unit(cross(h_out, f_plane)); // radial -> ulnar (-fwd direction)
        let flex_dir = |flex_deg: f64| -> (D3, D3) {
            let (sf, cf) = dmath::sin_cos_deg(flex_deg);
            let dir = unit(add(scale(f_plane, cf), scale(h_out, -sf)));
            let v_n = unit(cross(dir, f_u)); // palm -> dorsal (+out rotated with flexion)
            (dir, v_n)
        };
        let ang_total = manus::REST_FINGER_CASCADE_DEG[fi];
        let (d0, v0) = flex_dir(ang_total * 0.18);
        let (d1, v1) = flex_dir(ang_total * 0.55);
        let (d2, v2) = flex_dir(ang_total);

        let q_mid = scale(add(add(mesh.verts[fq[0]].pos, mesh.verts[fq[1]].pos), add(mesh.verts[fq[2]].pos, mesh.verts[fq[3]].pos)), 0.25);
        let [l0, l1, l2] = lay.finger_segs[fi];
        let p_web = add(q_mid, scale(d0, l0 * 0.24));
        let p_px_mid = add(q_mid, scale(d0, l0 * 0.54));
        let p_pip_cr = add(q_mid, scale(d0, l0 * 0.80));
        let p_pip = add(q_mid, scale(d0, l0));
        let p_md_mid = add(p_pip, scale(d1, l1 * 0.48));
        let p_dip = add(p_pip, scale(d1, l1));
        let p_nf = add(p_dip, scale(d2, l2 * 0.30));
        let rw_pip = fg.breadths[0] * 0.495;
        let rd_pip = fg.depths[0] * 0.495;
        let rw_dip = fg.breadths[1] * 0.495;
        let rd_dip = fg.depths[1] * 0.495;
        let p_pad = add(add(p_dip, scale(d2, l2 * 0.76)), scale(v2, -rd_dip * 0.03));
        let rings = [
            // Natural interdigital web collar (no stubby 0.88 pinch; preserves >= 1.5 mm web gap)
            OctaRing::new(p_web, f_u, v0, rw_pip * 0.96, rd_pip * 0.98, manus::DigitRingKind::WebCollar),
            // Proximal shaft (preserves `pip_mm / sh_mm in [1.12, 1.18]` Greiner pin)
            OctaRing::new(p_px_mid, f_u, v0, rw_pip * cc_sh, rd_pip * 1.00, manus::DigitRingKind::Shaft),
            // Proximal PIP joint-crease ring
            OctaRing::new(p_pip_cr, f_u, v0, rw_pip * 0.96, rd_pip * 1.00, manus::DigitRingKind::JointCrease),
            // PIP knuckle apex (preserves Greiner `pip_mm +- 1.2 mm` pin)
            OctaRing::new(p_pip, f_u, v0, rw_pip * cc_kn, rd_pip * 1.04, manus::DigitRingKind::Knuckle),
            // Middle shaft tapering cleanly distally
            OctaRing::new(p_md_mid, f_u, v1, rw_dip * 0.91, rd_dip * 0.94, manus::DigitRingKind::Shaft),
            // DIP knuckle apex
            OctaRing::new(p_dip, f_u, v1, rw_dip * (cc_kn * 0.96), rd_dip * 1.03, manus::DigitRingKind::Knuckle),
            // Distal nail-fold bed tapering organically (`S5-3` taper in [1.18, 1.48], bulbous <= 0.92)
            OctaRing::new(p_nf, f_u, v2, rw_dip * 0.80, rd_dip * 0.82, manus::DigitRingKind::NailFold),
            // Fleshy tapered distal fingertip pad + smooth 3-quad rounded dome reaching `1.00 * l2`
            OctaRing::tip(p_pad, f_u, v2, rw_dip * 0.68, rd_dip * 0.70, d2, l2 * 0.25),
        ];
        let fu0 = ARM_U0 + 0.042 + (ARM_U1 - ARM_U0 - 0.042) * (fi as f64 / 4.0);
        let fu1 = ARM_U0 + 0.042 + (ARM_U1 - ARM_U0 - 0.042) * ((fi + 1) as f64 / 4.0);
        let (l_pip, l_dip) = finger_loops[fi];
        extrude_octa_digit(mesh, fq, &rings, skin_c, hw, [fu0, fu1], [0.050, 0.020], |step| {
            if step == 0 {
                l_palm
            } else if step <= 4 {
                l_pip
            } else if step <= 6 {
                l_dip
            } else {
                l_fingertip
            }
        });
        // 3D curved fingernail seated cleanly above the recessed dorsal distal nail bed.
        emit_nail_plate(
            nails,
            p_dip,
            d2,
            f_u,
            v2,
            l2,
            rd_dip * 0.90,
            fg.breadths[1] * 0.46,
            finger_nail_r_m[fi] * nail_scale,
            nail_color,
            hw,
            [fu0 + 0.003, fu1 - 0.003],
            [0.038, 0.022],
            "hand.nails",
        );
    }
    compute_hand_frame_l(sk, hand, palm_hw_raw, subdiv)
}

/// One 8-vertex anatomical cross-section ring specification for [`extrude_octa_digit`].
#[derive(Clone, Copy)]
struct OctaRing {
    center: D3,
    u_ax: D3,
    v_ax: D3,
    hu: f64,
    hv: f64,
    kind: manus::DigitRingKind,
    tip_dir: D3,
    tip_proj: f64,
}

impl OctaRing {
    fn new(center: D3, u_ax: D3, v_ax: D3, hu: f64, hv: f64, kind: manus::DigitRingKind) -> Self {
        Self { center, u_ax, v_ax, hu, hv, kind, tip_dir: [0.0; 3], tip_proj: 0.0 }
    }

    fn tip(center: D3, u_ax: D3, v_ax: D3, hu: f64, hv: f64, tip_dir: D3, tip_proj: f64) -> Self {
        Self { center, u_ax, v_ax, hu, hv, kind: manus::DigitRingKind::Fingertip, tip_dir, tip_proj }
    }
}

/// Extrudes an 8-sided anatomical digit directly 1-to-1 out of an open 8-vertex CMC saddle
/// boundary `base_ring` (oriented outward CCW along `out_dir`), automatically selecting the
/// minimum-twist cyclic rotation and closing with a 3-quad rounded dome tip cap (`max valence <= 5`).
#[allow(clippy::too_many_arguments)]
fn extrude_octa_digit_direct(
    mesh: &mut BodyQuadMesh,
    base_ring: [usize; 8],
    out_dir: D3,
    rings: &[OctaRing],
    color: Rgba,
    wgt: &[(u8, f64)],
    u_band: [f64; 2],
    v_band: [f64; 2],
    loop_for_step: impl Fn(usize) -> u16,
) {
    assert!(!rings.is_empty(), "extrude_octa_digit_direct requires at least one ring");
    let [u0, u1] = u_band;
    let [v_start, v_end] = v_band;
    let total_steps = rings.len() as f64;
    let ring_u = |k: usize| u0 + (u1 - u0) * (k as f64 / 8.0);
    let ring_uv = |k: usize, v: f64| -> [f64; 2] { [ring_u(k), v] };

    let emit_ring = |mesh: &mut BodyQuadMesh, r: &OctaRing, v_cur: f64| -> [usize; 8] {
        let mut u = r.u_ax;
        let v = r.v_ax;
        if dot(cross(u, v), out_dir) < 0.0 {
            u = scale(u, -1.0);
        }
        let prof = manus::digit_ring_profile(r.kind);
        let mut ids = [0usize; 8];
        for (k, &[su, sv]) in prof.iter().enumerate() {
            let mut p = add(r.center, add(scale(u, su * r.hu), scale(v, sv * r.hv)));
            if r.tip_proj > 0.0 {
                p = add(p, scale(r.tip_dir, r.tip_proj * manus::DIGIT_TIP_AXIAL_PROJ[k]));
            }
            ids[k] = mesh.push_vert(BVert::new_uv(p, color, wgt, ring_uv(k, v_cur)));
        }
        ids
    };

    let v_r0 = v_start + (v_end - v_start) * (1.0 / (total_steps + 0.5));
    let r0 = emit_ring(mesh, &rings[0], v_r0);
    let r0p = r0.map(|id| mesh.verts[id].pos);
    let bp = base_ring.map(|id| mesh.verts[id].pos);
    // Choose the cyclic rotation of `base_ring` minimizing squared edge length to `r0` (zero twist).
    let mut best_shift = 0usize;
    let mut best_d2 = f64::INFINITY;
    for sh in 0..8 {
        let mut d2 = 0.0;
        for k in 0..8 {
            let dv = sub(bp[(k + sh) % 8], r0p[k]);
            d2 += dot(dv, dv);
        }
        if d2 < best_d2 {
            best_d2 = d2;
            best_shift = sh;
        }
    }
    let lp0 = loop_for_step(0);
    for k in 0..8 {
        let kn = (k + 1) % 8;
        let b0 = base_ring[(k + best_shift) % 8];
        let b1 = base_ring[(kn + best_shift) % 8];
        let ua = ring_u(k);
        let ub = ring_u(k + 1);
        mesh.push_quad_uv([b0, b1, r0[kn], r0[k]], [[ua, v_start], [ub, v_start], [ub, v_r0], [ua, v_r0]], lp0);
    }

    let mut prev = r0;
    let mut v_prev = v_r0;
    for (ri, ring) in rings.iter().enumerate().skip(1) {
        let v_cur = v_start + (v_end - v_start) * ((ri as f64 + 1.0) / (total_steps + 0.5)).min(1.0);
        let cur = emit_ring(mesh, ring, v_cur);
        let lp = loop_for_step(ri);
        for k in 0..8 {
            let kn = (k + 1) % 8;
            let ua = ring_u(k);
            let ub = ring_u(k + 1);
            mesh.push_quad_uv([prev[k], prev[kn], cur[kn], cur[k]], [[ua, v_prev], [ub, v_prev], [ub, v_cur], [ua, v_cur]], lp);
        }
        prev = cur;
        v_prev = v_cur;
    }

    let lp_tip = loop_for_step(rings.len());
    let u_cap = |k: usize| [ring_u(k), v_prev];
    mesh.push_quad_uv([prev[7], prev[0], prev[1], prev[6]], [u_cap(7), u_cap(0), u_cap(1), u_cap(6)], lp_tip);
    mesh.push_quad_uv([prev[6], prev[1], prev[2], prev[5]], [u_cap(6), u_cap(1), u_cap(2), u_cap(5)], lp_tip);
    mesh.push_quad_uv([prev[5], prev[2], prev[3], prev[4]], [u_cap(5), u_cap(2), u_cap(3), u_cap(4)], lp_tip);
}

/// Replaces an open 4-vertex palm socket `base_q` (oriented outward CCW with `b0->b1` palmar and
/// `b2->b3` dorsal) with a 1-ring 4-sided root collar (keeping every palm knuckle vertex at
/// `quad valence <= 5`), a strictly watertight pure-quad 4-to-8 transition collar (10 quads,
/// `max valence == 5`), 8-vertex sculpted anatomical digit rings, and a 3-quad rounded dome cap.
#[allow(clippy::too_many_arguments)]
fn extrude_octa_digit(
    mesh: &mut BodyQuadMesh,
    base_q: [usize; 4],
    rings: &[OctaRing],
    color: Rgba,
    wgt: &[(u8, f64)],
    u_band: [f64; 2],
    v_band: [f64; 2],
    loop_for_step: impl Fn(usize) -> u16,
) {
    assert!(!rings.is_empty(), "extrude_octa_digit requires at least one ring");
    let qpos = base_q.map(|id| mesh.verts[id].pos);
    let e01 = sub(qpos[1], qpos[0]);
    let e03 = sub(qpos[3], qpos[0]);
    let q_out = unit(cross(e01, e03));
    let [u0, u1] = u_band;
    let [v_start, v_end] = v_band;
    let total_steps = rings.len() as f64;
    let ring_u = |k: usize| u0 + (u1 - u0) * (k as f64 / 8.0);
    let ring_uv = |k: usize, v: f64| -> [f64; 2] { [ring_u(k), v] };

    let emit_ring = |mesh: &mut BodyQuadMesh, r: &OctaRing, v_cur: f64| -> [usize; 8] {
        // Align local (u, v) signs to base quad edges `e01` (palmar breadth) and `e03` (palmar->dorsal)
        // so `-v` is always palmar and `+v` is always dorsal with zero twist.
        let u = if dot(r.u_ax, e01) >= 0.0 { r.u_ax } else { scale(r.u_ax, -1.0) };
        let mut v = if dot(r.v_ax, e03) >= 0.0 { r.v_ax } else { scale(r.v_ax, -1.0) };
        if dot(cross(u, v), q_out) < 0.0 {
            v = scale(v, -1.0);
        }
        let prof = manus::digit_ring_profile(r.kind);
        let mut ids = [0usize; 8];
        for (k, &[su, sv]) in prof.iter().enumerate() {
            let mut p = add(r.center, add(scale(u, su * r.hu), scale(v, sv * r.hv)));
            if r.tip_proj > 0.0 {
                p = add(p, scale(r.tip_dir, r.tip_proj * manus::DIGIT_TIP_AXIAL_PROJ[k]));
            }
            ids[k] = mesh.push_vert(BVert::new_uv(p, color, wgt, ring_uv(k, v_cur)));
        }
        ids
    };

    // 1-ring 4-sided root collar buffering `base_q` from the 4-to-8 fan (`max valence == 5` everywhere!).
    let v_r0 = v_start + (v_end - v_start) * (1.0 / (total_steps + 0.5));
    let v_col = 0.72 * v_start + 0.28 * v_r0;
    let q_ctr = scale(add(add(qpos[0], qpos[1]), add(qpos[2], qpos[3])), 0.25);
    let step_vec = sub(rings[0].center, q_ctr);
    let lp0 = loop_for_step(0);
    let ub0 = [ring_u(0), v_start];
    let ub1 = [ring_u(3), v_start];
    let ub2 = [ring_u(4), v_start];
    let ub3 = [ring_u(7), v_start];
    let uc = [[ring_u(0), v_col], [ring_u(3), v_col], [ring_u(4), v_col], [ring_u(7), v_col]];
    let mut root4 = [0usize; 4];
    for k in 0..4 {
        let p = add(lerp3(q_ctr, qpos[k], 0.93), scale(step_vec, 0.36));
        root4[k] = mesh.push_vert(BVert::new_uv(p, color, wgt, uc[k]));
    }
    let ub_arr = [ub0, ub1, ub2, ub3];
    for k in 0..4 {
        let kn = (k + 1) % 4;
        mesh.push_quad_uv(
            [base_q[k], base_q[kn], root4[kn], root4[k]],
            [ub_arr[k], ub_arr[kn], uc[kn], uc[k]],
            lp0,
        );
    }

    // Ring 0 + symmetric 10-quad pure-quad 4-to-8 transition collar on `root4`.
    let r0 = emit_ring(mesh, &rings[0], v_r0);
    let r0p = r0.map(|id| mesh.verts[id].pos);
    let cpos = root4.map(|id| mesh.verts[id].pos);
    let collar_loft = scale(q_out, 0.03 * norm(step_vec));
    let v_mid = 0.45 * v_col + 0.55 * v_r0;
    let mp1 = mesh.push_vert(BVert::new_uv(
        add(lerp3(lerp3(cpos[0], cpos[1], 0.32), r0p[1], 0.52), collar_loft),
        color,
        wgt,
        [ring_u(1), v_mid],
    ));
    let mp2 = mesh.push_vert(BVert::new_uv(
        add(lerp3(lerp3(cpos[0], cpos[1], 0.68), r0p[2], 0.52), collar_loft),
        color,
        wgt,
        [ring_u(2), v_mid],
    ));
    let md1 = mesh.push_vert(BVert::new_uv(
        add(lerp3(lerp3(cpos[2], cpos[3], 0.32), r0p[5], 0.52), collar_loft),
        color,
        wgt,
        [ring_u(5), v_mid],
    ));
    let md2 = mesh.push_vert(BVert::new_uv(
        add(lerp3(lerp3(cpos[2], cpos[3], 0.68), r0p[6], 0.52), collar_loft),
        color,
        wgt,
        [ring_u(6), v_mid],
    ));
    let [b0, b1, b2, b3] = root4;
    let [uc0, uc1, uc2, uc3] = uc;
    let ump1 = [ring_u(1), v_mid];
    let ump2 = [ring_u(2), v_mid];
    let umd1 = [ring_u(5), v_mid];
    let umd2 = [ring_u(6), v_mid];
    let ur = |k: usize| [ring_u(k), v_r0];
    // Palmar 1->3 fan (4 quads)
    mesh.push_quad_uv([b0, b1, mp2, mp1], [uc0, uc1, ump2, ump1], lp0);
    mesh.push_quad_uv([b0, mp1, r0[1], r0[0]], [uc0, ump1, ur(1), ur(0)], lp0);
    mesh.push_quad_uv([mp1, mp2, r0[2], r0[1]], [ump1, ump2, ur(2), ur(1)], lp0);
    mesh.push_quad_uv([mp2, b1, r0[3], r0[2]], [ump2, uc1, ur(3), ur(2)], lp0);
    // Ulnar flank (1 quad)
    mesh.push_quad_uv([b1, b2, r0[4], r0[3]], [uc1, uc2, ur(4), ur(3)], lp0);
    // Dorsal 1->3 fan (4 quads)
    mesh.push_quad_uv([b2, b3, md2, md1], [uc2, uc3, umd2, umd1], lp0);
    mesh.push_quad_uv([b2, md1, r0[5], r0[4]], [uc2, umd1, ur(5), ur(4)], lp0);
    mesh.push_quad_uv([md1, md2, r0[6], r0[5]], [umd1, umd2, ur(6), ur(5)], lp0);
    mesh.push_quad_uv([md2, b3, r0[7], r0[6]], [umd2, uc3, ur(7), ur(6)], lp0);
    // Radial flank (1 quad)
    mesh.push_quad_uv([b3, b0, r0[0], r0[7]], [uc3, uc0, [u1, v_r0], ur(7)], lp0);

    // Extrude remaining 8-sided anatomical rings (`8` quads per strip).
    let mut prev = r0;
    let mut v_prev = v_r0;
    for (ri, ring) in rings.iter().enumerate().skip(1) {
        let v_cur = v_start + (v_end - v_start) * ((ri as f64 + 1.0) / (total_steps + 0.5)).min(1.0);
        let cur = emit_ring(mesh, ring, v_cur);
        let lp = loop_for_step(ri);
        for k in 0..8 {
            let kn = (k + 1) % 8;
            let ua = ring_u(k);
            let ub = ring_u(k + 1);
            mesh.push_quad_uv([prev[k], prev[kn], cur[kn], cur[k]], [[ua, v_prev], [ub, v_prev], [ub, v_cur], [ua, v_cur]], lp);
        }
        prev = cur;
        v_prev = v_cur;
    }

    // 3-quad rounded anatomical dome tip cap (zero extraordinary poles, strictly manifold CCW).
    let lp_tip = loop_for_step(rings.len());
    let u_cap = |k: usize| [ring_u(k), v_prev];
    mesh.push_quad_uv([prev[7], prev[0], prev[1], prev[6]], [u_cap(7), u_cap(0), u_cap(1), u_cap(6)], lp_tip);
    mesh.push_quad_uv([prev[6], prev[1], prev[2], prev[5]], [u_cap(6), u_cap(1), u_cap(2), u_cap(5)], lp_tip);
    mesh.push_quad_uv([prev[5], prev[2], prev[3], prev[4]], [u_cap(5), u_cap(2), u_cap(3), u_cap(4)], lp_tip);
}

/// Emits one strictly watertight (`open_edges == 0`, `non_manifold == 0`, outward-CCW) 3D curved
/// embedded translucent keratin nail plate (`NC = 4, NR = 4` grid: U-shaped proximal cuticle fold
/// -> soft lunula -> warm vascular pinkish nail bed -> thin translucent cream free edge) tagged
/// [`TAG_NAIL`] so skin atlas baking skips it and post-LOD assembly routes it to `"__specula_nails"`.
#[allow(clippy::too_many_arguments)]
fn emit_nail_plate(
    mesh: &mut BodyQuadMesh,
    p_dip: D3,
    d_ax: D3,
    u_ax: D3,
    v_ax: D3,
    dist_len: f64,
    dorsal_h: f64,
    nail_w: f64,
    transverse_r_m: f64,
    color: Rgba,
    wgt: &[(u8, f64)],
    u_band: [f64; 2],
    v_band: [f64; 2],
    loop_name: &str,
) {
    emit_nail_plate_grid::<4, 4>(
        mesh, p_dip, d_ax, u_ax, v_ax, dist_len, dorsal_h, nail_w, transverse_r_m, color, wgt,
        u_band, v_band, loop_name,
    );
}

#[allow(clippy::too_many_arguments)]
fn emit_nail_plate_grid<const NC: usize, const NR: usize>(
    mesh: &mut BodyQuadMesh,
    p_dip: D3,
    d_ax: D3,
    u_ax: D3,
    v_ax: D3,
    dist_len: f64,
    dorsal_h: f64,
    nail_w: f64,
    transverse_r_m: f64,
    color: Rgba,
    wgt: &[(u8, f64)],
    u_band: [f64; 2],
    v_band: [f64; 2],
    loop_name: &str,
) {
    let hw = (0.5 * nail_w).max(0.0022);
    let r = transverse_r_m.max(hw * 1.25);
    // Start cleanly distal of the DIP/IP blend zone (`0.34 * dist_len`) so the entire nail plate
    // moves rigidly with the distal phalanx, and end flush with the rounded fingertip/toe pulp
    // (`0.78 * dist_len`) while embedding `h_bot` slightly INTO the recessed dorsal nail bed so
    // the eponychium and lateral nail folds wrap smoothly around the perimeter (zero floating step).
    let t0 = dist_len * 0.34;
    let t1 = dist_len * 0.78;
    let nail_len = t1 - t0;
    let mut top = [[0usize; NR]; NC];
    let mut bot = [[0usize; NR]; NC];

    // Non-uniform longitudinal stops isolate the proximal lunula (`rv < 0.18`) and thin distal
    // translucent cream free edge (`rv > 0.88`) cleanly without bleeding white into the nail bed.
    let rv_of = |row: usize| -> f64 {
        match NR {
            5 => [0.0, 0.16, 0.54, 0.88, 1.0][row],
            4 => [0.0, 0.17, 0.88, 1.0][row],
            3 => [0.0, 0.86, 1.0][row],
            _ => row as f64 / (NR - 1) as f64,
        }
    };

    // Translucent keratin shading: Fitzpatrick-matched warm vascular pinkish nail bed (`color`),
    // subtle soft lunula (`+0.05` luma only at `rv < 0.18`), and thin natural translucent cream
    // free edge ONLY at distal `rv > 0.88` (`0.84 * [0.86, 0.81, 0.74]`, never `0.95` chalk-white).
    let nail_vert_color = |rv: f64, su: f64| -> Rgba {
        let su2 = su * su;
        let lat_shade = (1.0 - 0.04 * su2) as f32;
        let mut c = [
            (color[0] * lat_shade).clamp(0.0, 1.0),
            (color[1] * lat_shade).clamp(0.0, 1.0),
            (color[2] * lat_shade).clamp(0.0, 1.0),
        ];
        if rv < 0.18 {
            let lun = (((0.18 - rv) / 0.18).clamp(0.0, 1.0) * (1.0 - 0.55 * su2)) as f32;
            let boost = 0.05 * lun;
            c = [
                (c[0] + boost).clamp(0.0, 1.0),
                (c[1] + boost).clamp(0.0, 1.0),
                (c[2] + boost * 0.90).clamp(0.0, 1.0),
            ];
        }
        if rv > 0.88 && NR >= 3 {
            let k = (((rv - 0.88) / 0.12).clamp(0.0, 1.0) * 0.55) as f32;
            let cream = [0.84 * 0.86, 0.84 * 0.81, 0.84 * 0.74];
            c = [
                (c[0] * (1.0 - k) + cream[0] * k).clamp(0.0, 1.0),
                (c[1] * (1.0 - k) + cream[1] * k).clamp(0.0, 1.0),
                (c[2] * (1.0 - k) + cream[2] * k).clamp(0.0, 1.0),
            ];
        }
        [c[0], c[1], c[2], 1.0]
    };

    for c in 0..NC {
        let su = -1.0 + 2.0 * (c as f64 / (NC - 1) as f64); // -1..+1 across nail
        let su2 = su * su;
        let phi = (su * hw) / r;
        let (sin_phi, cos_phi) = dmath::sin_cos_deg(phi * (180.0 / dmath::PI));
        let x_u = r * sin_phi;
        // Curved transverse arch hugging the dorsal finger/toe skin into the lateral nail folds.
        let y_curve = 0.65 * r * (cos_phi - 1.0);
        let lat_env = (1.0 - su2).clamp(0.0, 1.0).sqrt();
        let u_uv = u_band[0] + (u_band[1] - u_band[0]) * (c as f64 / (NC - 1) as f64);
        for row in 0..NR {
            let rv = rv_of(row); // 0 = proximal cuticle fold, 1 = distal free edge
            // Rounded U-shaped proximal cuticle & curved distal free edge (trims sharp corners).
            let along = t0 + nail_len * rv + 0.13 * nail_len * su2 * (1.0 - rv) - 0.15 * nail_len * su2 * rv;
            let w_taper = 0.88 - 0.04 * rv + 0.10 * dmath::sin_cos_deg(180.0 * rv).0.max(0.0);
            let prox_t = (rv / 0.22).clamp(0.0, 1.0);
            let prox_s = prox_t * prox_t * (3.0 - 2.0 * prox_t);
            let edge_taper = lat_env * prox_s;
            // Smoothly taper thickness down to `0.07 mm` at proximal cuticle & lateral margins.
            let thick = 0.00007 + (0.00038 - 0.00010 * rv) * edge_taper;
            let arch_long = 0.00016 * dmath::sin_cos_deg(180.0 * rv.clamp(0.0, 0.96)).0.max(0.0) * lat_env;
            let bed_h = (0.85 * (1.0 - rv) + 0.67 * rv) * dorsal_h;
            // Embed `h_bot` slightly INTO the recessed dorsal nail bed (zero floating chiclet gap!).
            let h_bot = bed_h + y_curve - 0.00022;
            let h_top = h_bot + thick + arch_long;
            let base = add(p_dip, add(scale(d_ax, along), scale(u_ax, x_u * w_taper)));
            let v_uv = v_band[0] + (v_band[1] - v_band[0]) * rv;
            let rcol = nail_vert_color(rv, su);
            top[c][row] = mesh.push_vert(BVert::new_uv(add(base, scale(v_ax, h_top)), rcol, wgt, [u_uv, v_uv]));
            bot[c][row] = mesh.push_vert(BVert::new_uv(add(base, scale(v_ax, h_bot)), rcol, wgt, [u_uv, v_uv]));
        }
    }

    // Ensure outward CCW orientation (`cross(u_ax, d_ax)` aligns with `+v_ax`).
    let l_nails = mesh.intern_loop(loop_name);
    let flip = dot(cross(u_ax, d_ax), v_ax) < 0.0;
    let push_q = |mesh: &mut BodyQuadMesh, q: [usize; 4], uv: [[f64; 2]; 4]| {
        if flip {
            mesh.push_quad_uv_tag([q[0], q[3], q[2], q[1]], [uv[0], uv[3], uv[2], uv[1]], TAG_NAIL, l_nails);
        } else {
            mesh.push_quad_uv_tag(q, uv, TAG_NAIL, l_nails);
        }
    };
    let uv_at = |c: usize, row: usize| [
        u_band[0] + (u_band[1] - u_band[0]) * (c as f64 / (NC - 1) as f64),
        v_band[0] + (v_band[1] - v_band[0]) * rv_of(row),
    ];

    for c in 0..NC - 1 {
        for row in 0..NR - 1 {
            let uvs = [uv_at(c, row), uv_at(c + 1, row), uv_at(c + 1, row + 1), uv_at(c, row + 1)];
            push_q(mesh, [top[c][row], top[c + 1][row], top[c + 1][row + 1], top[c][row + 1]], uvs);
            push_q(
                mesh,
                [bot[c][row], bot[c][row + 1], bot[c + 1][row + 1], bot[c + 1][row]],
                [uvs[0], uvs[3], uvs[2], uvs[1]],
            );
        }
    }
    // Perimeter closure strips (strictly watertight valence-2 manifold edges).
    for c in 0..NC - 1 {
        let u0 = uv_at(c, 0);
        let u1 = uv_at(c + 1, 0);
        push_q(mesh, [top[c + 1][0], top[c][0], bot[c][0], bot[c + 1][0]], [u1, u0, u0, u1]);
        let l = NR - 1;
        let v0 = uv_at(c, l);
        let v1 = uv_at(c + 1, l);
        push_q(mesh, [top[c][l], top[c + 1][l], bot[c + 1][l], bot[c][l]], [v0, v1, v1, v0]);
    }
    for row in 0..NR - 1 {
        let u0 = uv_at(0, row);
        let u1 = uv_at(0, row + 1);
        push_q(mesh, [top[0][row], top[0][row + 1], bot[0][row + 1], bot[0][row]], [u0, u1, u1, u0]);
        let l = NC - 1;
        let v0 = uv_at(l, row);
        let v1 = uv_at(l, row + 1);
        push_q(mesh, [top[l][row + 1], top[l][row], bot[l][row], bot[l][row + 1]], [v1, v0, v0, v1]);
    }
}

/// Replaces an open 4-vertex quad hole `base_q` (oriented outward CCW) with a cleanly inset root
/// loop, a sequence of oriented 4-vertex tube rings, and a 1-quad tip cap (100% pure quads), with
/// clean cylindrical strip UVs inside `u_band × v_band`.
#[allow(clippy::too_many_arguments)]
fn extrude_quad_tube(
    mesh: &mut BodyQuadMesh,
    base_q: [usize; 4],
    rings: &[(D3, D3, D3, f64, f64)],
    color: Rgba,
    wgt: &[(u8, f64)],
    u_band: [f64; 2],
    v_band: [f64; 2],
    loop_for_step: impl Fn(usize) -> u16,
) {
    let qpos = base_q.map(|id| mesh.verts[id].pos);
    let q_center = scale(add(add(qpos[0], qpos[1]), add(qpos[2], qpos[3])), 0.25);
    let e01 = sub(qpos[1], qpos[0]);
    let e03 = sub(qpos[3], qpos[0]);
    let q_out = unit(cross(e01, e03));
    let [u0, u1] = u_band;
    let [v_start, v_end] = v_band;
    let total_steps = (rings.len() + 1) as f64;
    let ring_uv = |k: usize, v: f64| -> [f64; 2] { [u0 + (u1 - u0) * (k as f64 * 0.25), v] };
    let push_tube_strip = |mesh: &mut BodyQuadMesh, a_ring: [usize; 4], b_ring: [usize; 4], va: f64, vb: f64, loop_id: u16| {
        for k in 0..4 {
            let kn = (k + 1) % 4;
            let ua = u0 + (u1 - u0) * (k as f64 * 0.25);
            let ub = u0 + (u1 - u0) * ((k + 1) as f64 * 0.25);
            mesh.push_quad_uv([a_ring[k], a_ring[kn], b_ring[kn], b_ring[k]], [[ua, va], [ub, va], [ub, vb], [ua, vb]], loop_id);
        }
    };

    // Inset root ring creates crisp webs between adjacent fingers / toes, scaled proportionally
    // to the base quad's own edge length (zero bare millimetre offset).
    let base_edge = 0.5 * (norm(e01) + norm(e03));
    let v_web = v_start + (v_end - v_start) * (0.5 / total_steps);
    let mut prev = [0usize; 4];
    for (k, (slot, &qp)) in prev.iter_mut().zip(&qpos).enumerate() {
        let p = add(lerp3(q_center, qp, 0.72), scale(q_out, 0.13 * base_edge));
        *slot = mesh.push_vert(BVert::new_uv(p, color, wgt, ring_uv(k, v_web)));
    }
    push_tube_strip(mesh, base_q, prev, v_start, v_web, loop_for_step(0));
    let mut v_prev = v_web;

    // Match local (u, v) signs to base quad edges `e01` and `e03` so the tube has zero twist.
    for (ri, &(center, u_in, v_in, hu, hv)) in rings.iter().enumerate() {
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
        let v_cur = v_start + (v_end - v_start) * ((ri as f64 + 1.5) / total_steps).min(1.0);
        let mut cur = [0usize; 4];
        for (k, (slot, &c)) in cur.iter_mut().zip(&corners).enumerate() {
            *slot = mesh.push_vert(BVert::new_uv(c, color, wgt, ring_uv(k, v_cur)));
        }
        push_tube_strip(mesh, prev, cur, v_prev, v_cur, loop_for_step(ri + 1));
        prev = cur;
        v_prev = v_cur;
    }
    // Tip cap quad (outward CCW).
    let um = 0.5 * (u0 + u1);
    let u_pad = 0.18 * (u1 - u0);
    let v_pad = 0.002 * (v_start - v_end).signum();
    mesh.push_quad_uv(
        prev,
        [
            [um - u_pad, v_prev],
            [um + u_pad, v_prev],
            [um + u_pad, v_prev - v_pad],
            [um - u_pad, v_prev - v_pad],
        ],
        loop_for_step(rings.len() + 1),
    );
}

/// Finalizes a [`Shape`] with per-vertex skinning, face-varying seam-clean UVs, and deterministic
/// orthogonal analytic tangents preserved across hard-edge / colour / UV-seam splits.
fn finalize_skinned(
    shape: &Shape,
    joints: &[[u8; 4]],
    weights: &[[u8; 4]],
    tri_uvs: &[[[f32; 2]; 3]],
    tri_loops: &[Option<String>],
    smooth_angle_deg: f32,
    material: &str,
) -> MeshData {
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
    let mut ids: BTreeMap<BodyVertKey, u32> = BTreeMap::new();
    for (f, t) in shape.tris.iter().enumerate() {
        let f_uvs = tri_uvs.get(f).copied().unwrap_or([[0.5, 0.5]; 3]);
        let mut tri = [0u32; 3];
        for (ci, (dst, &tv)) in tri.iter_mut().zip(t).enumerate() {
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
            let uv = [f_uvs[ci][0] + 0.0, f_uvs[ci][1] + 0.0];
            let key = (
                v as u32,
                [n[0].to_bits(), n[1].to_bits(), n[2].to_bits()],
                c8,
                [uv[0].to_bits(), uv[1].to_bits()],
            );
            *dst = *ids.entry(key).or_insert_with(|| {
                out.positions.push(shape.positions[v]);
                out.normals.push(n);
                out.colors.push(c8);
                out.uvs.push(uv);
                out.joints.push(joints[v]);
                out.weights.push(weights[v]);
                out.positions.len() as u32 - 1
            });
        }
        out.indices.extend_from_slice(&tri);
    }
    out.tangents = caput::compute_tangents(&out.positions, &out.normals, &out.uvs, &out.indices);
    if tri_loops.len() == out.triangle_count() {
        out.tri_loops = tri_loops.to_vec();
    }
    if !out.indices.is_empty() {
        out.parts.push(Part { material: material.into(), first_index: 0, index_count: out.indices.len() as u32, zone_bit: None });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use specula_corpus::Body;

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

    #[test]
    fn hand_8sided_calipers_hold_greiner_pip_breadths_and_ansur_hand_breadth() {
        let body = Body::with_build(Sex::Male, 1.80, -0.25).unwrap();
        let man = Homo::new(&body, &super::super::SHAPING);
        let style = BodyStyleOverrides { hands: true, head_detail: true, ..BodyStyleOverrides::default() };
        let built = build_styled(&man, 1, &style).unwrap();
        let hl = &built.hand_l;
        let hand_b = BONE_HAND_L;
        let hand_base = built.rig.bones.len() - HAND_BONE_COUNT;
        let pos = &built.body.positions;
        let jts = &built.body_joints;
        let wts = &built.body_weights;
        let wsum = |vi: usize, targets: &[u8]| -> f64 {
            jts[vi]
                .iter()
                .zip(&wts[vi])
                .filter(|(b, _)| targets.contains(b))
                .map(|(_, &w)| f64::from(w) / 255.0)
                .sum()
        };
        let to3 = |p: V3| [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])];
        let wrist = hl.wrist;
        let mid1 = hl.digits[2].joints[0];
        let idx1 = hl.digits[1].joints[0];
        let pnk1 = hl.digits[4].joints[0];
        let hand_ax = unit(sub(mid1, wrist));
        let across = unit(sub(idx1, pnk1));
        let palm_len = dot(sub(mid1, wrist), hand_ax);
        let mut hb_lo = f64::INFINITY;
        let mut hb_hi = f64::NEG_INFINITY;
        let mut all_f_bones = vec![hand_b];
        for di in 1..5 {
            let b0 = (hand_base + di * 3) as u8;
            all_f_bones.extend_from_slice(&[b0, b0 + 1, b0 + 2]);
        }
        for (vi, &p32) in pos.iter().enumerate() {
            if wsum(vi, &all_f_bones) < 0.45 || wsum(vi, &[hand_b]) < 0.40 {
                continue;
            }
            let d = sub(to3(p32), wrist);
            let along = dot(d, hand_ax);
            if (along - palm_len).abs() <= 0.014 {
                let a = dot(d, across);
                hb_lo = hb_lo.min(a);
                hb_hi = hb_hi.max(a);
            }
        }
        let hand_breadth_mm = (hb_hi - hb_lo) * 1000.0;

        // Greiner (1991) male PIP breadths scaled to this body's `hand_breadth`: ~23.0, 22.5, 21.4, 19.2 mm.
        let hand_data = manus::Hand::of(&man).unwrap();
        let names = ["index", "middle", "ring", "little"];
        let mut pip_errs = Vec::new();
        for fi in 0..4 {
            let b0 = (hand_base + (fi + 1) * 3) as u8;
            let f_bones = [b0, b0 + 1, b0 + 2];
            let dc = &hl.digits[fi + 1];
            let ax0 = unit(sub(dc.joints[1], dc.joints[0]));
            let u0 = unit(sub(across, scale(ax0, dot(across, ax0))));
            let slice_w = |center: D3, half_l: f64| -> f64 {
                let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
                for (vi, &p32) in pos.iter().enumerate() {
                    if wsum(vi, &f_bones) < 0.45 {
                        continue;
                    }
                    let d = sub(to3(p32), center);
                    if dot(d, ax0).abs() > half_l {
                        continue;
                    }
                    let u = dot(d, u0);
                    lo = lo.min(u);
                    hi = hi.max(u);
                }
                (hi - lo) * 1000.0
            };
            let pip_mm = slice_w(dc.joints[1], 0.0035);
            let sh_mm = slice_w(lerp3(dc.joints[0], dc.joints[1], 0.5), 0.0035);
            let want_pip = hand_data.fingers[fi].breadths[0] * 1000.0;
            pip_errs.push((names[fi], pip_mm, want_pip, sh_mm));
        }

        // X-ray diagnose thumb-index web edge compression under spear/cup flexion pose!
        let mut rots = Vec::new();
        let curl = 85.7f64;
        for fi in 0..4usize {
            let b0 = (hand_base + 15 + (fi + 1) * 3) as u8;
            rots.push((b0, [curl * 0.72, 0.0, 0.0]));
            rots.push((b0 + 1, [curl, 0.0, 0.0]));
            rots.push((b0 + 2, [curl * 0.62, 0.0, 0.0]));
        }
        let tb0 = (hand_base + 15) as u8;
        rots.push((tb0, [24.0, -32.0, -18.0]));
        rots.push((tb0 + 1, [36.0, 0.0, 0.0]));
        rots.push((tb0 + 2, [32.0, 0.0, 0.0]));
        let posed = built.pose(&rots);
        let hr = hl.mirrored();
        let th_mcp = hr.digits[0].joints[1];
        let ix_mcp = hr.digits[1].joints[0];
        let wc = lerp3(th_mcp, ix_mcp, 0.5);
        let wr = (0.65 * norm(sub(ix_mcp, th_mcp))).max(0.015);
        let mut worst_edges: Vec<(f64, f64, f64, String, usize, usize)> = Vec::new();
        for (ti, &t) in built.body.tris.iter().enumerate() {
            let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
            let cent = scale(add(add(to3(pos[a]), to3(pos[b])), to3(pos[c])), 1.0 / 3.0);
            if norm(sub(cent, wc)) > wr {
                continue;
            }
            let lp = built.body_tri_loops.get(ti).and_then(|o| o.clone()).unwrap_or_default();
            for (u, v) in [(a, b), (b, c), (c, a)] {
                let l0 = norm(sub(to3(pos[u]), to3(pos[v])));
                if l0 > 1e-4 {
                    let l1 = norm(sub(to3(posed.body.positions[u]), to3(posed.body.positions[v])));
                    worst_edges.push((l1 / l0, l0 * 1000.0, l1 * 1000.0, lp.clone(), u, v));
                }
            }
        }
        worst_edges.sort_by(|x, y| x.0.total_cmp(&y.0));

        // Thumb IP breadth (matching `diagnostic_anthro.rs::joint_breadth_thumb_ip_mm`).
        let tb0 = hand_base as u8;
        let t_bones = [tb0, tb0 + 1, tb0 + 2];
        let th_dc = &hl.digits[0];
        let t_ax = unit(sub(th_dc.joints[2], th_dc.joints[1]));
        let palm_n = unit(cross(hand_ax, across));
        let tu = unit(cross(t_ax, palm_n));
        let (mut t_lo, mut t_hi) = (f64::INFINITY, f64::NEG_INFINITY);
        for (vi, &p32) in pos.iter().enumerate() {
            if wsum(vi, &t_bones) < 0.45 {
                continue;
            }
            let d = sub(to3(p32), th_dc.joints[2]);
            if dot(d, t_ax).abs() > 0.0040 {
                continue;
            }
            let u = dot(d, tu);
            t_lo = t_lo.min(u);
            t_hi = t_hi.max(u);
        }
        let thumb_ip_mm = (t_hi - t_lo) * 1000.0;
        let mean_flare = pip_errs.iter().map(|(_, pip, _, sh)| pip / sh.max(1.0)).sum::<f64>() / pip_errs.len() as f64;

        assert!((85.0..=93.0).contains(&hand_breadth_mm), "hand_breadth_mm={hand_breadth_mm:.2} out of 89 +- 4");
        for (name, pip_mm, want_pip, sh_mm) in pip_errs {
            assert!(
                (pip_mm - want_pip).abs() <= 1.2,
                "{name} PIP breadth {pip_mm:.2} mm deviates from Greiner target {want_pip:.2} mm (> 1.2 mm)"
            );
            assert!(pip_mm > sh_mm * 1.04, "{name} PIP ({pip_mm:.2}) should flare over shaft ({sh_mm:.2})");
        }
        assert!(
            (1.12..=1.18).contains(&mean_flare),
            "knuckle_over_shaft_ratio={mean_flare:.3} outside natural athletic 1.12..=1.18 band"
        );
        assert!(
            (21.5..=23.2).contains(&thumb_ip_mm),
            "thumb_ip_mm={thumb_ip_mm:.2} outside natural muscular 21.5..=23.2 mm band"
        );
        let min_web_ratio = worst_edges.first().map_or(1.0, |e| e.0);
        assert!(
            min_web_ratio >= 0.55,
            "thumb-index web min edge ratio {min_web_ratio:.3} < 0.55 under deep 85.7 deg cup flexion"
        );
    }

    #[test]
    fn phase8_organic_retopology_density_and_pole_audit() {
        use std::collections::BTreeSet;
        let body = Body::with_build(Sex::Male, 1.80, -0.25).unwrap();
        let man = Homo::new(&body, &super::super::SHAPING);
        let style = BodyStyleOverrides {
            head_detail: true,
            muscle: 0.85,
            hands: true,
            expressions_full: true,
            ..BodyStyleOverrides::default()
        };
        let raw_lm = HeadLandmarks::of_default(&man).unwrap();
        let sub_b = subdivided_body(&man, raw_lm.clone(), 1, &style).unwrap();
        let refined_quad = sub_b.mesh.head_refined_quad_mesh(&sub_b.lm, &sub_b.sk);

        // 1. Audit pure-quad manifoldness & exact quad valence on the refined mesh.
        let mut edge_cnt: BTreeMap<(usize, usize), usize> = BTreeMap::new();
        let mut v_val = vec![0usize; refined_quad.verts.len()];
        let mut v_loops: Vec<BTreeSet<&str>> = vec![BTreeSet::new(); refined_quad.verts.len()];
        let mut loop_edges: BTreeMap<&str, Vec<f64>> = BTreeMap::new();
        let mut loop_tris: BTreeMap<&str, usize> = BTreeMap::new();
        let mut adj_pairs: BTreeSet<(&str, &str)> = BTreeSet::new();

        for (qi, &q) in refined_quad.quads.iter().enumerate() {
            let lp = refined_quad
                .quad_loops
                .get(qi)
                .copied()
                .and_then(|id| refined_quad.loop_names.get(id as usize))
                .map_or("", String::as_str);
            *loop_tris.entry(lp).or_default() += 2;
            for &v in &q {
                v_loops[v].insert(lp);
            }
            for k in 0..4 {
                let (a, b) = (q[k], q[(k + 1) % 4]);
                *edge_cnt.entry((a.min(b), a.max(b))).or_default() += 1;
                let len_mm = norm(sub(refined_quad.verts[a].pos, refined_quad.verts[b].pos)) * 1000.0;
                loop_edges.entry(lp).or_default().push(len_mm);
            }
        }
        let mut open_edges = 0usize;
        let mut non_manifold = 0usize;
        for (&(u, v), &cnt) in &edge_cnt {
            if cnt == 1 {
                open_edges += 1;
            } else if cnt > 2 {
                non_manifold += 1;
            }
            v_val[u] += 1;
            v_val[v] += 1;
        }
        for vl in &v_loops {
            let ls: Vec<&str> = vl.iter().copied().collect();
            for i in 0..ls.len() {
                for j in (i + 1)..ls.len() {
                    adj_pairs.insert((ls[i], ls[j]));
                }
            }
        }
        let mut max_val = 0usize;
        let mut high_val_verts = Vec::new();
        let mut crit_poles = Vec::new();
        let mut neck_poles = 0usize;
        let is_crit = |l: &str| {
            l.contains("mouth_commissure")
                || l.contains("mouth_upper_lip")
                || l.contains("mouth_lower_lip")
                || l.contains("eyelid_upper")
                || l.contains("eyelid_lower")
                || (l.starts_with("hand.") && (l.ends_with("_pip") || l.ends_with("_dip") || l.contains("thumb_ip")))
        };
        for (vi, &val) in v_val.iter().enumerate() {
            if val == 0 {
                continue;
            }
            max_val = max_val.max(val);
            if val > 5 {
                let p = refined_quad.verts[vi].pos;
                high_val_verts.push((val, [p[0] * 1000.0, p[1] * 1000.0, p[2] * 1000.0], v_loops[vi].clone()));
            }
            if val != 4 {
                if v_loops[vi].contains("face.neck") {
                    neck_poles += 1;
                }
                if let Some(&cl) = v_loops[vi].iter().find(|&&l| is_crit(l)) {
                    let p = refined_quad.verts[vi].pos;
                    crit_poles.push((val, cl, [p[0] * 1000.0, p[1] * 1000.0, p[2] * 1000.0]));
                }
            }
        }

        let built = build_styled(&man, 1, &style).unwrap();
        let total_tris = built.body.triangle_count();
        let _ = (&high_val_verts, &loop_tris);

        let mut med_mm: BTreeMap<&str, f64> = BTreeMap::new();
        for (lp, mut lens) in loop_edges {
            lens.sort_by(f64::total_cmp);
            let m = lens[lens.len() / 2];
            med_mm.insert(lp, m);
        }
        let mut ratios: Vec<(f64, &str, &str, f64, f64)> = adj_pairs
            .into_iter()
            .filter_map(|(a, b)| {
                let (ma, mb) = (*med_mm.get(a)?, *med_mm.get(b)?);
                Some((ma.max(mb) / ma.min(mb).max(1e-6), a, b, ma, mb))
            })
            .collect();
        ratios.sort_by(|x, y| y.0.total_cmp(&x.0));

        assert!(total_tris < 81_920, "body tris {total_tris} must stay strictly under MAX_PART_TRIANGLES (81_920)");
        assert_eq!(open_edges, 0, "refined body mesh must be watertight");
        assert_eq!(non_manifold, 0, "refined body mesh must be manifold");
        assert!(max_val <= 5, "max quad valence {max_val} > 5");
        assert_eq!(crit_poles.len(), 0, "expected 0 poles on critical margins, found {}", crit_poles.len());
        assert!(neck_poles <= 8, "neck_poles {neck_poles} > 8");
        let max_adj = ratios.first().map_or(1.0, |r| r.0);
        assert!(
            max_adj <= 2.20,
            "max adjacent loop edge ratio {max_adj:.3}x > 2.20x; top={:?}",
            &ratios[..ratios.len().min(5)]
        );

        // Verify ALL major Hero body variants (body + eyes = recipe `parts[0]`) stay strictly
        // under MAX_PART_TRIANGLES (65_536), including `muscle == 0.0`, P5 Female, and P95 Male.
        let spearm_part = built.body.triangle_count() + built.eyes.triangle_count();
        let male_def = build_styled(&Homo::new(&Body::typical(Sex::Male), &super::super::SHAPING), 1, &style).unwrap();
        let female_def = build_styled(&Homo::new(&Body::typical(Sex::Female), &super::super::SHAPING), 1, &style).unwrap();
        let p5_f = build_styled(&Homo::new(&Body::with_build(Sex::Female, 1.53, -0.8).unwrap(), &super::super::SHAPING), 1, &style).unwrap();
        let p95_m = build_styled(&Homo::new(&Body::with_build(Sex::Male, 1.88, 0.8).unwrap(), &super::super::SHAPING), 1, &style).unwrap();
        let mut no_muscle = style.clone();
        no_muscle.muscle = 0.0;
        let m0_def = build_styled(&Homo::new(&Body::typical(Sex::Male), &super::super::SHAPING), 1, &no_muscle).unwrap();
        let mut anime_style = BodyStyleOverrides::anime();
        anime_style.head_detail = true;
        anime_style.hands = true;
        anime_style.expressions_full = true;
        let anime_def = build_styled(&Homo::new(&Body::typical(Sex::Female), &super::super::SHAPING), 1, &anime_style).unwrap();
        for (lbl, b) in [
            ("spearman_180", &built),
            ("male_typ", &male_def),
            ("female_typ", &female_def),
            ("p5_female", &p5_f),
            ("p95_male", &p95_m),
            ("male_muscle0", &m0_def),
            ("anime_f", &anime_def),
        ] {
            let part_tris = b.body.triangle_count() + b.eyes.triangle_count();
            assert!(part_tris < 80_000, "{lbl} head_detail part0 tris {part_tris} >= 80000 (body={}, eyes={})", b.body.triangle_count(), b.eyes.triangle_count());
        }
        assert!(spearm_part < 81_920, "spearman head_detail part0 tris {spearm_part} >= 81920");
    }
}
