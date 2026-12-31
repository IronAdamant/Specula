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
use super::tier_lod::{
    HandDigitLayout, PALM_U_COL_13, REST_THUMB_RADIAL_TURN_MAX_DEG, REST_THUMB_RADIAL_TURN_MIN_DEG,
};
use super::topo_skin::{self, VertexTopoTag};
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
    build_styled_cached(man, subdiv, style, None)
}

/// Stage-1 (`BaseCageSubdiv`) opaque cached payload for `recipe::stage_cache`.
#[derive(Clone)]
pub(crate) struct Stage1CacheData(Subdivided);

impl Stage1CacheData {
    pub(crate) fn heap_bytes(&self) -> usize {
        let m = &self.0.mesh;
        m.verts.capacity() * std::mem::size_of::<BVert>()
            + m.vert_topo.capacity() * std::mem::size_of::<VertexTopoTag>()
            + m.quads.capacity() * std::mem::size_of::<[usize; 4]>()
            + m.quad_uvs.capacity() * std::mem::size_of::<[[f64; 2]; 4]>()
            + m.quad_tags.capacity()
            + m.quad_loops.capacity() * std::mem::size_of::<u16>()
            + m.loop_names.iter().map(|s| s.capacity() + std::mem::size_of::<String>()).sum::<usize>()
            + self.0.pins.capacity() * std::mem::size_of::<usize>()
            + 4096
    }
}

/// Stage-2 (`SculptMuscleFairness`) opaque cached payload for `recipe::stage_cache`.
#[derive(Clone)]
pub(crate) struct Stage2CacheData {
    body: Shape,
    body_joints: Vec<[u8; 4]>,
    body_weights: Vec<[u8; 4]>,
    body_topo: Vec<VertexTopoTag>,
    body_tri_uvs: Vec<[[f32; 2]; 3]>,
    body_tri_loops: Vec<Option<String>>,
    eyes: Shape,
    eye_tri_uvs: Vec<[[f32; 2]; 3]>,
    sk: MorphedSkeleton,
    lm: HeadLandmarks,
    hand_l: HandFrame,
}

impl Stage2CacheData {
    pub(crate) fn heap_bytes(&self) -> usize {
        crate::recipe::stage_cache::shape_heap_bytes(&self.body)
            + crate::recipe::stage_cache::shape_heap_bytes(&self.eyes)
            + (self.body_joints.capacity() + self.body_weights.capacity()) * 4
            + self.body_topo.capacity() * std::mem::size_of::<VertexTopoTag>()
            + (self.body_tri_uvs.capacity() + self.eye_tri_uvs.capacity()) * std::mem::size_of::<[[f32; 2]; 3]>()
            + self.body_tri_loops.capacity() * std::mem::size_of::<Option<String>>()
            + self.body_tri_loops.iter().filter_map(|o| o.as_ref()).map(String::capacity).sum::<usize>()
            + 2048
    }
}

fn hash_stage1_key(man: &Homo, subdiv: u32, style: &BodyStyleOverrides) -> u64 {
    let mut h = StableHasher::with_seed(0x666f_726d_615f_7331);
    let b = man.body();
    h.write_str(b.sex().name());
    h.write_f64(b.stature() + 0.0);
    h.write_f64(b.weight() + 0.0);
    h.write_f64(b.age() + 0.0);
    for &(tname, _) in specula_corpus::ansur::traits() {
        h.write_f64(b.trait_value(tname).unwrap_or(0.0) + 0.0);
    }
    h.write_f64(man.shaping.arms + 0.0);
    h.write_f64(man.shaping.legs + 0.0);
    h.write_f32(man.shaping.smooth + 0.0);
    h.write_u32(subdiv);
    h.write_bool(style.head_detail);
    h.write_f64(style.muscle + 0.0);
    for v in [
        style.head_scale, style.trunk_scale, style.leg_scale, style.arm_scale, style.limb_slender,
        style.torso_width[0], style.torso_width[1], style.torso_width[2],
    ] {
        h.write_f64(v + 0.0);
    }
    let hs = &style.head_style;
    h.write_u64(hs.face.numbers.len() as u64);
    for (k, &v) in &hs.face.numbers {
        h.write_str(k);
        h.write_f64(v + 0.0);
    }
    for opt in [hs.skin_color, hs.lip_color, hs.iris_color, hs.sclera_color] {
        match opt {
            Some(c) => { h.write_u8(1); for v in c { h.write_f32(v + 0.0); } }
            None => h.write_u8(0),
        }
    }
    match hs.iris_ratio {
        Some(v) => { h.write_u8(1); h.write_f64(v + 0.0); }
        None => h.write_u8(0),
    }
    h.finish()
}

/// Deterministic Stage-3 content key covering body dims, shaping, subdiv, proportion overrides,
/// head style, muscle, head detail, expressions, and articulated hands.
pub(crate) fn stage3_body_key(man: &Homo, subdiv: u32, style: &BodyStyleOverrides) -> u64 {
    let mut h = StableHasher::with_seed(0x666f_726d_615f_7333);
    h.write_u64(hash_stage1_key(man, subdiv, style));
    h.write_f64(style.muscle + 0.0);
    h.write_bool(style.expressions);
    h.write_bool(style.expressions_full);
    h.write_bool(style.hands);
    h.finish()
}

/// [`build_styled`] backed by the 6-stage [`crate::recipe::stage_cache::StageCache`] across
/// Stage 1 (Base Cage & Subdiv), Stage 2 (Sculpt, Muscle & Fairness), and Stage 3 (Rig & Skin).
pub(crate) fn build_styled_cached(
    man: &Homo,
    subdiv: u32,
    style: &BodyStyleOverrides,
    cache: Option<&crate::recipe::stage_cache::StageCache>,
) -> Result<BuiltBody, FormaError> {
    use crate::recipe::stage_cache::{StageId, StagePayload, TallyReplay};
    style.check()?;
    let Some(cache) = cache else {
        let raw_lm = HeadLandmarks::of_overrides(man, &style.head_style.face).map_err(FormaError::Caput)?;
        return build_with_landmarks(man, raw_lm, subdiv, style);
    };

    let s1_key = hash_stage1_key(man, subdiv, style);
    let mut h2 = StableHasher::with_seed(0x666f_726d_615f_7332);
    h2.write_u64(s1_key);
    h2.write_f64(style.muscle + 0.0);
    let s2_key = h2.finish();

    let s2_arc: std::sync::Arc<Stage2CacheData> =
        if let Some((StagePayload::Stage2Body(hit), _)) = cache.get(StageId::SculptMuscleFairness, s2_key) {
            hit
        } else {
            let s1_arc: std::sync::Arc<Stage1CacheData> =
                if let Some((StagePayload::Stage1Body(hit), _)) = cache.get(StageId::BaseCageSubdiv, s1_key) {
                    hit
                } else {
                    let raw_lm = HeadLandmarks::of_overrides(man, &style.head_style.face).map_err(FormaError::Caput)?;
                    let sub = subdivided_body(man, raw_lm, subdiv, style)?;
                    let arc = std::sync::Arc::new(Stage1CacheData(sub));
                    cache.insert(StageId::BaseCageSubdiv, s1_key, StagePayload::Stage1Body(std::sync::Arc::clone(&arc)), TallyReplay::default());
                    arc
                };
            let traced = truncus::TracedTrunk::of_styled(man, style).ok();
            let (s2, _) = sculpt_stage2_from_subdivided(
                s1_arc.0.clone(),
                man,
                subdiv,
                style,
                Relief::On,
                traced.as_ref().map(|t| TrunkFunction::Surface(t)),
                true,
            )?;
            let arc = std::sync::Arc::new(s2);
            cache.insert(StageId::SculptMuscleFairness, s2_key, StagePayload::Stage2Body(std::sync::Arc::clone(&arc)), TallyReplay::default());
            arc
        };

    Ok(finalize_stage3_rig_and_skin((*s2_arc).clone(), style))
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
    match sex {
        Sex::Male => (0.938, 0.97),
        Sex::Female => (0.975, 0.97),
    }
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
#[derive(Clone)]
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
    let sub = subdivided_body(man, raw_lm, subdiv, style)?;
    let (s2, trunk_stats) = sculpt_stage2_from_subdivided(sub, man, subdiv, style, relief, trunk, allow_pose_fallback)?;
    Ok((finalize_stage3_rig_and_skin(s2, style), trunk_stats))
}

fn sculpt_stage2_from_subdivided(
    subdiv_body: Subdivided,
    man: &Homo,
    subdiv: u32,
    style: &BodyStyleOverrides,
    relief: Relief,
    trunk: Option<TrunkFunction<'_>>,
    allow_pose_fallback: bool,
) -> Result<(Stage2CacheData, Option<TrunkStats>), FormaError> {
    let Subdivided { mesh: mut final_mesh, places, sk, lm, hand_l, trunk: trunk_cage, .. } = subdiv_body;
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
    // Domain 1 pipeline reorder: refine the unsculpted mesh FIRST, then run shrink-proof base seam
    // fairing (16 volume-preserving Taubin pairs strictly off the arm) BEFORE `apply_muscle`, so
    // fine muscular bellies & anatomical sulci are carved directly at fine resolution with ZERO
    // post-muscle smoothing erosion.
    if refine_head {
        final_mesh = if subdiv == 0 || !final_mesh.quads.len().is_multiple_of(4) {
            final_mesh.subdivide_once()
        } else {
            final_mesh.head_refined_quad_mesh(&lm, &sk)
        };
    }
    if relief == Relief::On && style.muscle > 1e-4 {
        caelatura::apply_base_seam_fairing(&mut final_mesh, &sk, style.muscle);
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
        caelatura::apply_muscle(&mut final_mesh, &sk, style.muscle, man.body());
        for &(vi, p0, tf) in &pre_wrist {
            let keep = 1.0 - smoothstep_f64(0.66, 0.88, tf);
            let p1 = final_mesh.verts[vi].pos;
            final_mesh.verts[vi].pos = lerp3(p0, p1, keep);
        }
        // Volume-preserving Taubin fairing strictly across the wrist collar transition
        // (`s_wrist in [-32 mm, +10 mm]`, stopping before the proximal carpal crease, mirrored
        // identically L/R) using true volume-preserving `[0.42, -0.445]` (`|mu| > lambda`).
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
            if (-0.032..=0.010).contains(&s_w) && r_w < 0.072 {
                let env = smoothstep_f64(-0.032, -0.016, s_w) * (1.0 - smoothstep_f64(-0.002, 0.010, s_w));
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
                for &step in &[0.42f64, -0.445f64] {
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
        // Ultra-localized posterior/lateral neck-collar volume-preserving Taubin blend strictly
        // spanning `lm.neck_bottom_y ± 24 mm` (`p[2] <= +12 mm`, `w_head_jaw < 0.05`,
        // `ax <= 0.62 * half_sh`): erases the single-row `head_refined_quad_mesh` / `mask(&w)`
        // horizontal seam at `y = 1.510 m` while leaving clavicles, spinal furrow, erectors,
        // scapulae, trapezius, deltoids, arms, and head 100% crisp and untouched.
        {
            let s_nc = (sk.vertex[1] / 1.75).clamp(0.5, 1.8);
            let collar_y = lm.neck_bottom_y;
            let half_sh_nc = sk.shoulder[0].max(0.14 * s_nc);
            let mut neck_w = vec![0.0f64; nv_w];
            let mut any_neck = false;
            for (vi, v) in final_mesh.verts.iter().enumerate() {
                let p = v.pos;
                let dy = p[1] - collar_y;
                let ax = p[0].abs();
                if dy < -0.038 * s_nc || dy > 0.026 * s_nc || ax > half_sh_nc * 0.82 || p[2] > 0.015 * s_nc {
                    continue;
                }
                let w_hj = v.weights[BONE_HEAD as usize] + v.weights[BONE_JAW as usize];
                if w_hj >= 0.12 {
                    continue;
                }
                let env_y = smoothstep_f64(-0.038 * s_nc, -0.014 * s_nc, dy)
                    * (1.0 - smoothstep_f64(0.008 * s_nc, 0.026 * s_nc, dy));
                let env_x = 1.0 - smoothstep_f64(half_sh_nc * 0.55, half_sh_nc * 0.82, ax);
                let env_z = 1.0 - smoothstep_f64(-0.005 * s_nc, 0.015 * s_nc, p[2]);
                let env_h = 1.0 - smoothstep_f64(0.02, 0.12, w_hj);
                let w = (env_y * env_x * env_z * env_h * style.muscle.clamp(0.0, 1.0)).clamp(0.0, 1.0);
                if w > 1e-4 {
                    neck_w[vi] = w;
                    any_neck = true;
                }
            }
            if any_neck {
                let mut adj: Vec<Vec<usize>> = vec![Vec::new(); nv_w];
                for &q in &final_mesh.quads {
                    if q.iter().any(|&v| neck_w[v] > 0.0) {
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
                // 56 volume-preserving Taubin pairs (`lambda = 0.45, mu = -0.47`, `|mu| > lambda`)
                // smooth the single-row neck-to-trapezius collar transition at `y = lm.neck_bottom_y`
                // with zero shrinkage drift while keeping scapulae, spine, erectors, and head untouched.
                for _ in 0..56 {
                    for &step in &[0.45f64, -0.47f64] {
                        for (vi, dst) in nxt.iter_mut().enumerate() {
                            let w = neck_w[vi];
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
                            let mut moved = add(p, scale(lap, step * w));
                            if final_mesh.verts[vi].on_midline {
                                moved[0] = 0.0;
                            }
                            *dst = moved;
                        }
                        cur.copy_from_slice(&nxt);
                    }
                }
                for (v, p) in final_mesh.verts.iter_mut().zip(cur) {
                    v.pos = p;
                }
            }
        }
        if !refine_head {
            caelatura::apply_face_sculpture(&mut final_mesh, &lm, style.muscle, man.body());
        }
    }

    let mut body_topo = final_mesh.vert_topo.clone();
    body_topo.resize(final_mesh.verts.len(), VertexTopoTag::NONE);
    let (mut body, body_joints, body_weights, body_tri_uvs, body_tri_loops) =
        final_mesh.to_shape_and_skin();
    // Run high-resolution facial plane sculpting AND zero-smoothing posterior/anterior torso
    // micro-landmarks (C7, sacral dimples, subgluteal fold, jugular notch, 3D nipple/areola)
    // AFTER graded Catmull-Clark refinement and `apply_muscle`.
    let pre_ear_pos = (relief == Relief::On && style.muscle > 1e-4 && refine_head)
        .then(|| body.positions.clone());
    if relief == Relief::On && style.muscle > 1e-4 && refine_head {
        caelatura::apply_back_detail_shape(&mut body, &sk, style.muscle);
        caelatura::apply_face_sculpture_shape(&mut body, &lm, style.muscle, man.body(), Some(&body_tri_loops));
        caelatura::apply_torso_detail_shape(&mut body, &sk, style.muscle, man.body());
    }
    // Domain 3: post-subdivision geometric hand relief (MCP condyles, converging extensor tendons,
    // 1st dorsal interosseous, ulnar/radial styloids & snuffbox) + pinned wrist/carpal/web-1 fairness.
    if relief == Relief::On && refine_head && style.hands {
        caelatura::apply_hand_relief_shape(&mut body, &hand_l, &sk, style.muscle, Some(&body_tri_loops));
    }
    if relief == Relief::On && refine_head {
        relax_post_sculpt_skin_poles(&mut body, &body_tri_loops);
        caput::fair_subdivided_hero_pinna(&mut body, pre_ear_pos.as_deref(), &body_tri_loops, &lm);
    }
    let (mut eyes, eye_tri_uvs) = caput::build_eyeballs_styled_detail(&lm, &style.head_style, style.head_detail);
    eyes.zones = vec![crate::shape::AnatomicalZone::Eyes.id(); eyes.tris.len()];
    Ok((
        Stage2CacheData { body, body_joints, body_weights, body_topo, body_tri_uvs, body_tri_loops, eyes, eye_tri_uvs, sk, lm, hand_l },
        trunk_stats,
    ))
}

fn finalize_stage3_rig_and_skin(s2: Stage2CacheData, style: &BodyStyleOverrides) -> BuiltBody {
    let Stage2CacheData { mut body, mut body_joints, mut body_weights, body_topo, body_tri_uvs, body_tri_loops, eyes, eye_tri_uvs, sk, lm, hand_l } = s2;
    let expr = style.expressions || style.expressions_full;
    let hand_arg = if style.hands { Some(&hand_l) } else { None };
    let (eye_joints, eye_weights, rig) = if expr {
        topo_skin::apply_expression_weights_topo(
            &body.positions,
            &body.tris,
            &body.tags,
            &body_tri_loops,
            &lm,
            &mut body_joints,
            &mut body_weights,
            style.expressions_full,
        );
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
        topo_skin::apply_hand_weights_topo(
            &body.positions,
            &body_topo,
            &hand_l,
            hand_base,
            style.head_detail,
            &mut body_joints,
            &mut body_weights,
        );
    }
    assign_body_zones(&mut body, &body_joints, &body_weights, &rig);

    BuiltBody {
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
    }
}

// =================================================================================================
// Small f64 math & deterministic 19-bone QuadMesh

pub(super) type D3 = [f64; 3];

#[inline]
pub(super) fn add(a: D3, b: D3) -> D3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

#[inline]
pub(super) fn sub(a: D3, b: D3) -> D3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
pub(super) fn scale(a: D3, s: f64) -> D3 {
    [a[0] * s, a[1] * s, a[2] * s]
}

#[inline]
pub(super) fn dot(a: D3, b: D3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
fn cross(a: D3, b: D3) -> D3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

#[inline]
pub(super) fn norm(a: D3) -> f64 {
    dot(a, a).sqrt()
}

#[inline]
pub(super) fn unit(a: D3) -> D3 {
    let l = norm(a);
    if l > 1e-12 { scale(a, 1.0 / l) } else { [0.0, 1.0, 0.0] }
}

#[inline]
fn lerp3(a: D3, b: D3, t: f64) -> D3 {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

#[inline]
pub(super) fn closest_on_seg(p: D3, a: D3, b: D3) -> D3 {
    let ab = sub(b, a);
    let l2 = dot(ab, ab);
    if l2 <= 1e-12 {
        a
    } else {
        add(a, scale(ab, (dot(sub(p, a), ab) / l2).clamp(0.0, 1.0)))
    }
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
    vert_topo: Vec<VertexTopoTag>,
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
        self.push_vert_topo(v, VertexTopoTag::NONE)
    }

    fn push_vert_topo(&mut self, v: BVert, topo: VertexTopoTag) -> usize {
        if self.vert_topo.len() < self.verts.len() {
            self.vert_topo.resize(self.verts.len(), VertexTopoTag::NONE);
        }
        let id = self.verts.len();
        self.verts.push(v);
        self.vert_topo.push(topo);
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
        self.vert_topo.resize(v_off, VertexTopoTag::NONE);
        self.verts.extend(other.verts.iter().cloned());
        for i in 0..other.verts.len() {
            self.vert_topo.push(other.vert_topo.get(i).copied().unwrap_or_default());
        }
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
                let mt = self.vert_topo.get(i).copied().unwrap_or_default().mirrored();
                mirror_of[i] = out.push_vert_topo(mv, mt);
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
        let t_of = |i: usize| self.vert_topo.get(i).copied().unwrap_or_default();
        let face_pts: Vec<BVert> = self
            .quads
            .iter()
            .map(|&[a, b, c, d]| BVert::avg(&[&self.verts[a], &self.verts[b], &self.verts[c], &self.verts[d]]))
            .collect();
        let face_topo: Vec<VertexTopoTag> = self
            .quads
            .iter()
            .map(|&[a, b, c, d]| VertexTopoTag::blend_weighted(&[(t_of(a), 0.25), (t_of(b), 0.25), (t_of(c), 0.25), (t_of(d), 0.25)]))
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
        let mut edge_topo: Vec<VertexTopoTag> = Vec::with_capacity(edge_faces.len());
        let mut r_pos = vec![[0.0; 3]; nv];
        let mut r_col = vec![[0.0f32; 4]; nv];
        let mut r_w = vec![[0.0; BONE_COUNT]; nv];
        let mut r_topo: Vec<Vec<VertexTopoTag>> = vec![Vec::new(); nv];
        let mut valence = vec![0usize; nv];
        for (&(a, b), fs) in &edge_faces {
            let va = &self.verts[a];
            let vb = &self.verts[b];
            let mid = BVert::avg(&[va, vb]);
            let mid_t = VertexTopoTag::blend_weighted(&[(t_of(a), 0.5), (t_of(b), 0.5)]);
            for u in [a, b] {
                valence[u] += 1;
                if mid_t.hand_side != 0 {
                    r_topo[u].push(mid_t);
                }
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
            let (mut ep, ep_t) = if fs.len() == 2 {
                (
                    BVert::avg(&[va, vb, &face_pts[fs[0]], &face_pts[fs[1]]]),
                    VertexTopoTag::blend_weighted(&[(t_of(a), 0.25), (t_of(b), 0.25), (face_topo[fs[0]], 0.25), (face_topo[fs[1]], 0.25)]),
                )
            } else {
                (mid, mid_t)
            };
            if va.on_midline && vb.on_midline {
                ep.pos[0] = 0.0;
                ep.on_midline = true;
            }
            edge_idx.insert((a, b), nv + nf + edge_pts.len());
            edge_pts.push(ep);
            edge_topo.push(ep_t);
        }
        let mut q_pos = vec![[0.0; 3]; nv];
        let mut q_col = vec![[0.0f32; 4]; nv];
        let mut q_w = vec![[0.0; BONE_COUNT]; nv];
        let mut q_topo: Vec<Vec<VertexTopoTag>> = vec![Vec::new(); nv];
        let mut f_count = vec![0usize; nv];
        for (fi, &q) in self.quads.iter().enumerate() {
            let fp = &face_pts[fi];
            let ft = face_topo[fi];
            for v in q {
                f_count[v] += 1;
                if ft.hand_side != 0 {
                    q_topo[v].push(ft);
                }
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
        let mut vert_topo = Vec::with_capacity(nv + nf + edge_pts.len());
        for (i, v) in self.verts.iter().enumerate() {
            let n = valence[i];
            if n == 0 || f_count[i] == 0 {
                verts.push(v.clone());
                vert_topo.push(t_of(i));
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
            let vt = t_of(i);
            let topo = if vt.hand_side == 0 && q_topo[i].is_empty() && r_topo[i].is_empty() {
                VertexTopoTag::NONE
            } else {
                let mut items = Vec::with_capacity(q_topo[i].len() + r_topo[i].len() + 1);
                let wq = 1.0 / (nf_f * n_f);
                let wr = 2.0 / (n_f * n_f);
                for &qt in &q_topo[i] {
                    items.push((qt, wq));
                }
                for &rt in &r_topo[i] {
                    items.push((rt, wr));
                }
                items.push((vt, (n_f - 3.0).max(0.05) / n_f));
                VertexTopoTag::blend_weighted(&items)
            };
            verts.push(BVert { pos, color: col, weights: w, uv: v.uv, on_midline: v.on_midline });
            vert_topo.push(topo);
        }
        verts.extend(face_pts);
        vert_topo.extend(face_topo);
        verts.extend(edge_pts);
        vert_topo.extend(edge_topo);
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
        BodyQuadMesh { verts, vert_topo, quads, quad_uvs, quad_tags, quad_loops, loop_names: self.loop_names.clone() }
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
        let mut vert_topo = self.vert_topo.clone();
        vert_topo.resize(nv0, VertexTopoTag::NONE);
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
            let topo = VertexTopoTag::blend_weighted(&[(vert_topo[u], 0.5), (vert_topo[v], 0.5)]);
            let vid = verts.len();
            verts.push(BVert {
                pos,
                color: col,
                uv: [0.5 * (va.uv[0] + vb.uv[0]), 0.5 * (va.uv[1] + vb.uv[1])],
                on_midline,
                weights: w,
            });
            vert_topo.push(topo);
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
                    let topo = VertexTopoTag::blend_weighted(&[
                        (vert_topo[a], 0.25),
                        (vert_topo[b], 0.25),
                        (vert_topo[c], 0.25),
                        (vert_topo[d], 0.25),
                    ]);
                    let fvid = verts.len();
                    verts.push(BVert { pos: fc_pos, color: col, uv: u_fc, on_midline: false, weights: w });
                    vert_topo.push(topo);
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
                let biquad_val = |verts: &[BVert], vert_topo: &[VertexTopoTag], u: f64, v: f64| -> (BVert, VertexTopoTag, [f64; 2]) {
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
                    let topo = VertexTopoTag::blend_weighted(&[
                        (vert_topo[ca], w00),
                        (vert_topo[cb], w10),
                        (vert_topo[cc], w11),
                        (vert_topo[cd], w01),
                    ]);
                    (BVert { pos, color: col, weights: w, uv, on_midline: false }, topo, uv)
                };
                // Compute all 3 vertices before overwriting `verts[f_v]` so `p1`/`p2` read original `f_v`.
                let (q_vert, q_topo_v, uq) = biquad_val(&verts, &vert_topo, 0.50, 0.34);
                let (p1_vert, p1_topo, up1) = biquad_val(&verts, &vert_topo, 0.30, 0.60);
                let (p2_vert, p2_topo, up2) = biquad_val(&verts, &vert_topo, 0.70, 0.60);
                verts[f_v] = q_vert;
                vert_topo[f_v] = q_topo_v;
                let p1 = verts.len();
                verts.push(p1_vert);
                vert_topo.push(p1_topo);
                let p2 = verts.len();
                verts.push(p2_vert);
                vert_topo.push(p2_topo);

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

                    let orig_f_pos = verts[f_v].pos;
                    let biquad_eval = |verts: &[BVert], vert_topo: &[VertexTopoTag], u: f64, v: f64| -> (BVert, VertexTopoTag, [f64; 2]) {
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
                        let (va, vb, vc, vd) = (&verts[ca], &verts[cb], &verts[cc], &verts[cd]);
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
                        let topo = VertexTopoTag::blend_weighted(&[
                            (vert_topo[ca], w00),
                            (vert_topo[cb], w10),
                            (vert_topo[cc], w11),
                            (vert_topo[cd], w01),
                        ]);
                        (BVert { pos, color: col, weights: w, uv, on_midline: false }, topo, uv)
                    };
                    let (fv_new, fv_topo, uv_f_new) = biquad_eval(&verts, &vert_topo, 0.60, 0.60);
                    let (p00_v, p00_t, up00) = biquad_eval(&verts, &vert_topo, 0.14, 0.14);
                    let (rv_v, rv_t, urv) = biquad_eval(&verts, &vert_topo, 0.24, 0.24);
                    let (qv_v, qv_t, uqv) = biquad_eval(&verts, &vert_topo, 0.30, 0.30);
                    let _ = uv_f;
                    verts[f_v] = fv_new;
                    vert_topo[f_v] = fv_topo;
                    let p00 = verts.len();
                    verts.push(p00_v);
                    vert_topo.push(p00_t);
                    let rv = verts.len();
                    verts.push(rv_v);
                    vert_topo.push(rv_t);
                    let qv = verts.len();
                    verts.push(qv_v);
                    vert_topo.push(qv_t);

                    emit_q([ca, m0, p00, m3], [uca, um0, up00, um3], tag, lp);
                    emit_q([m0, eab, rv, p00], [um0, ueab, urv, up00], tag, lp);
                    emit_q([eab, m1, qv, rv], [ueab, um1, uqv, urv], tag, lp);
                    emit_q([qv, m1, f_v, m2], [uqv, um1, uv_f_new, um2], tag, lp);
                    emit_q([m1, cb, ebc, f_v], [um1, ucb, uebc, uv_f_new], tag, lp);
                    emit_q([rv, qv, m2, eda], [urv, uqv, um2, ueda], tag, lp);
                    emit_q([p00, rv, eda, m3], [up00, urv, ueda, um3], tag, lp);
                    emit_q([m2, f_v, ecd, cd], [um2, uv_f_new, uecd, ucd], tag, lp);
                    emit_q([f_v, ebc, cc, ecd], [uv_f_new, uebc, ucc, uecd], tag, lp);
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
                vert_topo,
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
        let mut v1_ear_root = vec![false; self.verts.len()];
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
            } else if lp == "face.ear_root" {
                for &v in &q {
                    v1_ear_root[v] = true;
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
        let nape_cut_y = lm.neck_mid_y() + 0.044 * fs;
        let hip_cut_y = sk.pelvis[1] + 0.056 * (sk.vertex[1] / 1.75);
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
            let touches_ear_root = blk.iter().any(|&qi| self.quads[qi].iter().any(|&v| v1_ear_root[v]));
            if lp == "face.neck"
                || lp.starts_with("body.")
                || (lp.starts_with("torso.") && c[1] >= hip_cut_y)
            {
                seed1[bi] = true;
                continue;
            }
            seed1[bi] = match lp {
                "face.mouth_upper_lip"
                | "face.mouth_lower_lip"
                | "face.mouth_commissure"
                | "face.nasolabial"
                | "face.eyelid_upper"
                | "face.eyelid_lower"
                | "face.nose"
                | "face.brow_ridge"
                | "face.chin"
                | "face.forehead" => true,
                // Step down `L1 -> L0` one block anterior to `face.ear_root` so zero `4 -> 2`
                // transition poles land inside the pre-auricular / earlobe crease (`H_pole << 250`).
                "face.cheek_buccal" | "face.jaw_border" => !touches_ear_root,
                "face.ear" | "face.ear_root" | "face.eye_socket" => false,
                "face.oral_cavity" => blk.iter().any(|&qi| {
                    self.quad_tags.get(qi).copied().unwrap_or(TAG_FACE) == crate::shape::TAG_ORAL
                        && self.quads[qi].iter().any(|&v| v1_oral_rim[v])
                }),
                "face.cranium" => !touches_ear_root && (c[1] <= nape_cut_y || c[2] >= trag_z - 0.046 * fs),
                "limb.upper_arm" | "limb.forearm" | "limb.thigh" | "limb.calf" => false,
                _ => false,
            };
        }

        let (mut mesh1, _blocks2) = self.refine_selected_quads_2x2(&blocks1, &seed1, &forbid1, false);
        mesh1.relax_irregular_transition_poles();
        mesh1
    }

    /// Gently relaxes non-feature irregular poles (`deg != 4` on lateral head/neck/ear-root skin)
    /// via 4 localized volume-preserving Taubin steps so L0->L1 reduction/transition poles never
    /// retain piecewise-linear curvature spikes (`pole_curvature_spike_p99 << 250 m^-1`).
    fn relax_irregular_transition_poles(&mut self) {
        let nv = self.verts.len();
        if nv == 0 || self.quads.is_empty() {
            return;
        }
        let mut adj: Vec<Vec<usize>> = vec![Vec::new(); nv];
        let mut pin = vec![false; nv];
        let mut allow = vec![false; nv];
        for (qi, &q) in self.quads.iter().enumerate() {
            let tag = self.quad_tags.get(qi).copied().unwrap_or(TAG_FACE);
            let lp = self
                .quad_loops
                .get(qi)
                .copied()
                .and_then(|id| self.loop_names.get(id as usize))
                .map_or("", String::as_str);
            let is_protected = tag != TAG_FACE
                || lp.contains("eyelid")
                || lp.contains("eye_socket")
                || lp.contains("mouth_")
                || lp.contains("oral")
                || lp == "face.nose"
                || (lp.starts_with("hand.") && lp != "hand.thenar_web" && lp != "hand.palm")
                || lp.starts_with("foot.")
                || lp.starts_with("limb.");
            let is_head_skin = matches!(
                lp,
                "face.ear_root"
                    | "face.jaw_border"
                    | "face.cheek_buccal"
                    | "face.cranium"
                    | "face.forehead"
                    | "face.neck"
                    | "hand.thenar_web"
            );
            for k in 0..4 {
                let (a, b) = (q[k], q[(k + 1) & 3]);
                adj[a].push(b);
                adj[b].push(a);
                if is_protected {
                    pin[a] = true;
                }
                if is_head_skin {
                    allow[a] = true;
                }
            }
        }
        for nbrs in &mut adj {
            nbrs.sort_unstable();
            nbrs.dedup();
        }
        let mut w = vec![0.0f64; nv];
        let mut any = false;
        for vi in 0..nv {
            if self.verts[vi].on_midline || pin[vi] || !allow[vi] {
                continue;
            }
            let deg = adj[vi].len();
            if deg > 0 && deg != 4 {
                w[vi] = 1.0;
                any = true;
            }
        }
        if !any {
            return;
        }
        let base_w = w.clone();
        for vi in 0..nv {
            if base_w[vi] > 0.0 {
                for &nb in &adj[vi] {
                    if !self.verts[nb].on_midline && !pin[nb] && allow[nb] && w[nb] < 0.50 {
                        w[nb] = 0.50;
                    }
                }
            }
        }
        let mut cur: Vec<D3> = self.verts.iter().map(|v| v.pos).collect();
        let mut nxt = cur.clone();
        for _ in 0..8 {
            for &step in &[0.38f64, -0.395f64] {
                for (vi, dst) in nxt.iter_mut().enumerate() {
                    let wi = w[vi];
                    if wi <= 0.0 || adj[vi].is_empty() {
                        *dst = cur[vi];
                        continue;
                    }
                    let mut avg = [0.0; 3];
                    for &nb in &adj[vi] {
                        avg = add(avg, cur[nb]);
                    }
                    let inv = 1.0 / adj[vi].len() as f64;
                    let lap = sub(scale(avg, inv), cur[vi]);
                    *dst = add(cur[vi], scale(lap, step * wi));
                }
                cur.copy_from_slice(&nxt);
            }
        }
        for (v, p) in self.verts.iter_mut().zip(cur) {
            v.pos = p;
        }
    }
}

/// Reduces up to `BONE_COUNT` weights to top 4 influences (root bone 0 always 0) and quantises by
/// largest remainder so the 4 `unorm8` units sum to exactly 255.
fn quantize_weights_n(raw: &[f64; BONE_COUNT]) -> ([u8; 4], [u8; 4]) {
    topo_skin::quantize_weights_slice(raw)
}

#[inline]
pub(super) fn smoothstep_f64(edge0: f64, edge1: f64, x: f64) -> f64 {
    let span = edge1 - edge0;
    if span.abs() < 1e-12 {
        return if x >= edge1 { 1.0 } else { 0.0 };
    }
    let t = ((x - edge0) / span).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Computes the exact left-hand 5-digit joint frame (shared identically between `build_rig_full`
/// and [`build_arm_and_hand`] so bones, eccentric palmar pivots, and sculpted digits stay bit-aligned).
fn compute_hand_frame_l(sk: &MorphedSkeleton, hand: &manus::Hand, palm_hw_raw: f64, subdiv: u32) -> HandFrame {
    const ARM_ANG: [f64; 10] = [
        -45.0, -90.0, -135.0, -162.0, 162.0, 135.0, 90.0, 45.0, 18.0, -18.0,
    ];
    let cc_arm = cc_ring_factor(&ARM_ANG, subdiv);
    let lay = HandDigitLayout::of(hand, palm_hw_raw, cc_arm);
    let palm_hw = lay.palm_hw_kn;
    let palm_thick = (palm_hw * 0.265).max(palm_hw * 0.22);
    let knuckle_len = lay.palm_len;
    let s_h = hand.length.max(0.155) / 0.1955;
    let (h_ax, h_fwd0, h_out0) = arm_frame(sk.wrist, sk.knuckle);
    let (s12, c12) = dmath::sin_cos_deg(12.0);
    let h_fwd = unit(add(scale(h_fwd0, c12), scale(h_out0, s12)));
    let h_out = unit(add(scale(h_out0, c12), scale(h_fwd0, -s12)));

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
            scale(h_ax, knuckle_len * 0.16),
            add(scale(h_fwd, palm_hw * 0.58), scale(h_out, -palm_thick * 0.16)),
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

    let (kn_pal, kn_dor) = lay.palm_knuckle_ring_13(sk.wrist, h_ax, h_fwd, h_out, palm_thick, s_h);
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
        let c_mid = 3 * fi + 2;
        let q_mid_raw = scale(add(kn_pal[c_mid], kn_dor[c_mid]), 0.5);
        let along_corr = lay.f_mcp[fi] - dot(sub(q_mid_raw, sk.wrist), h_ax);
        let q_mid_geo = add(q_mid_raw, scale(h_ax, along_corr));
        let rw0 = fg.breadths[0] * 0.50;
        let rd0 = fg.depths[0] * 0.50;
        let rad = 0.5 * (rw0 + rd0);
        let f_u_loc = unit(cross(h_out, f_plane));
        let v_volar = unit(scale(cross(d0, f_u_loc), -1.0));
        let piv_shift = scale(v_volar, 0.24 * rad);
        let j_mcp = add(q_mid_geo, piv_shift);
        let j_pip = add(j_mcp, scale(d0, l0));
        let j_dip = add(j_pip, scale(d1, l1));
        let j_tip = add(j_dip, scale(d2, l2));
        digits[fi + 1] = DigitChain {
            joints: [j_mcp, j_pip, j_dip, j_tip],
            radius_m: rad,
            volar_dir: v_volar,
        };
    }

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

/// Gently damps isolated cotangent mean-curvature spikes (`|H| > 180 m^-1`) strictly on non-pinned
/// irregular quad poles (`quad_deg != 4`) along their area-weighted vertex normal after Stage-2
/// relief passes (`pole_curvature_spike_p99 << 250 m^-1`), leaving 99.98% of vertices bit-untouched.
fn relax_post_sculpt_skin_poles(body: &mut Shape, tri_loops: &[Option<String>]) {
    let nv = body.positions.len();
    let nq = body.tris.len() / 2;
    if nv == 0 || nq == 0 {
        return;
    }
    let mut qadj: Vec<Vec<usize>> = vec![Vec::new(); nv];
    let mut pin = vec![false; nv];
    for qi in 0..nq {
        let (i0, i1) = (2 * qi, 2 * qi + 1);
        let tag0 = body.tags.get(i0).copied().unwrap_or(TAG_FACE);
        let tag1 = body.tags.get(i1).copied().unwrap_or(TAG_FACE);
        let lp = tri_loops.get(i0).and_then(|o| o.as_deref()).unwrap_or("");
        let (t0, t1) = (body.tris[i0], body.tris[i1]);
        let is_prot = tag0 != TAG_FACE
            || tag1 != TAG_FACE
            || lp.contains("eyelid")
            || lp.contains("eye_socket")
            || lp.contains("mouth_")
            || lp.contains("oral")
            || lp == "face.nose";
        if is_prot {
            for &t in &[t0, t1] {
                for &v in &t {
                    pin[v as usize] = true;
                }
            }
        }
        if tag0 != TAG_FACE || tag1 != TAG_FACE {
            continue;
        }
        for &(a, b) in &[
            (t0[0], t0[1]),
            (t0[1], t0[2]),
            (t0[2], t0[0]),
            (t1[0], t1[1]),
            (t1[1], t1[2]),
            (t1[2], t1[0]),
        ] {
            let in_both = t0.contains(&a) && t0.contains(&b) && t1.contains(&a) && t1.contains(&b);
            if !in_both {
                qadj[a as usize].push(b as usize);
                qadj[b as usize].push(a as usize);
            }
        }
    }
    for nbrs in &mut qadj {
        if !nbrs.is_empty() {
            nbrs.sort_unstable();
            nbrs.dedup();
        }
    }
    let mut cur: Vec<D3> = body
        .positions
        .iter()
        .map(|&p| [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])])
        .collect();
    let mut lap = vec![[0.0f64; 3]; nv];
    let mut wsum = vec![0.0f64; nv];
    let mut area = vec![0.0f64; nv];
    let mut nacc = vec![[0.0f64; 3]; nv];

    for _ in 0..5 {
        lap.fill([0.0; 3]);
        wsum.fill(0.0);
        area.fill(0.0);
        nacc.fill([0.0; 3]);
        for (ti, &t) in body.tris.iter().enumerate() {
            if body.tags.get(ti).copied().unwrap_or(TAG_FACE) != TAG_FACE {
                continue;
            }
            let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
            let (pa, pb, pc) = (cur[a], cur[b], cur[c]);
            let rn = cross(sub(pb, pa), sub(pc, pa));
            let dbl_a = norm(rn);
            if dbl_a <= 1e-14 {
                continue;
            }
            let third_a = (0.5 * dbl_a) / 3.0;
            for v in [a, b, c] {
                area[v] += third_a;
                nacc[v] = add(nacc[v], rn);
            }
            for (j, k, pi, pj, pk) in [(b, c, pa, pb, pc), (c, a, pb, pc, pa), (a, b, pc, pa, pb)] {
                let cot_i = (dot(sub(pj, pi), sub(pk, pi)) / dbl_a).clamp(-50.0, 50.0);
                let w_pos = cot_i.max(0.05);
                let djk = sub(pk, pj);
                for ax in 0..3 {
                    lap[j][ax] += cot_i * djk[ax];
                    lap[k][ax] -= cot_i * djk[ax];
                }
                wsum[j] += w_pos;
                wsum[k] += w_pos;
            }
        }
        let mut moved_any = false;
        for vi in 0..nv {
            let deg = qadj[vi].len();
            if pin[vi] || cur[vi][0].abs() < 1e-6 || deg == 0 || deg == 4 || area[vi] <= 1e-12 || wsum[vi] <= 1e-9 {
                continue;
            }
            let nh = unit(nacc[vi]);
            let h_signed = dot(lap[vi], nh) / (4.0 * area[vi]);
            if h_signed.abs() > 175.0 {
                let step_n = 0.42 * (dot(lap[vi], nh) / wsum[vi]);
                cur[vi] = add(cur[vi], scale(nh, step_n));
                moved_any = true;
            }
        }
        if !moved_any {
            break;
        }
    }
    for (dst, p) in body.positions.iter_mut().zip(cur) {
        *dst = canon([p[0] as f32, p[1] as f32, p[2] as f32]);
    }
}

/// Populates `body.zones` (1:1 with `body.tris`) per quad pair `(2*qi, 2*qi+1)` so hit-zone
/// submesh boundaries follow clean quad edges and never saw quads diagonally into unpaired
/// triangles across submeshes (`split_zone_quads == 0`, `max_organic_skin_valence <= 5`).
fn assign_body_zones(body: &mut Shape, joints: &[[u8; 4]], weights: &[[u8; 4]], rig: &Rig) {
    use crate::shape::{AnatomicalZone, TAG_ORAL, ZONE_NONE};
    let bone_zones: Vec<u16> = rig
        .bones
        .iter()
        .map(|b| AnatomicalZone::of_human_bone(&b.name).map_or(ZONE_NONE, AnatomicalZone::id))
        .collect();
    let score_verts = |verts: &[u32]| -> u16 {
        let mut z_acc = [0u32; 32];
        for &v in verts {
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
        best_z
    };

    let n_tris = body.tris.len();
    let mut zones = Vec::with_capacity(n_tris);
    let mut ti = 0usize;
    while ti < n_tris {
        let tag0 = body.tags.get(ti).copied();
        if ti + 1 < n_tris && tag0 == body.tags.get(ti + 1).copied() {
            if tag0 == Some(TAG_ORAL) {
                let oral = AnatomicalZone::Oral.id();
                zones.extend_from_slice(&[oral, oral]);
            } else {
                let t0 = body.tris[ti];
                let t1 = body.tris[ti + 1];
                let mut uniq = [t0[0], t0[1], t0[2], t0[0]];
                let mut len = 3usize;
                for &v in &t1 {
                    if !t0.contains(&v) {
                        uniq[3] = v;
                        len = 4;
                        break;
                    }
                }
                let zid = score_verts(&uniq[..len]);
                zones.extend_from_slice(&[zid, zid]);
            }
            ti += 2;
        } else {
            let zid = if tag0 == Some(TAG_ORAL) {
                AnatomicalZone::Oral.id()
            } else {
                score_verts(&body.tris[ti])
            };
            zones.push(zid);
            ti += 1;
        }
    }
    body.zones = zones;
}

// =================================================================================================
// Morphed skeleton & landmark transfer

#[derive(Clone)]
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


mod arm_hand;
mod half_body;
mod leg_foot;
use arm_hand::*;
use half_body::*;
use leg_foot::*;

#[cfg(test)]
mod tests;
