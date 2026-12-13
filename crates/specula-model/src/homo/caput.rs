//! The bald human head, neck and ears (`caput`): a closed, pure-quad parametric control mesh
//! driven directly by the 54 emitted `facies` / `planum` landmarks, smoothed with deterministic
//! Catmull-Clark subdivision and bound analytically to `[neck, head, jaw]`.
//!
//! - **Landmarks come straight from `facies::plan_with` + `planum::emit`** ([`HeadLandmarks::of`]),
//!   never re-implementing `facies.rs` trigonometry, so plans-as-data feed [`build`] byte-for-byte.
//! - **Coordinate convention:** `+X` left (`_l`), `+Y` up, `+Z` forward (face looks `+Z`). The
//!   `+X` half is built first and mirrored across `X = 0` with exact centerline welding.
//! - **Openable mouth:** upper and lower lip rings meet at `stomion` and fold inward into a closed
//!   inner oral pocket; rotating `jaw` (+X, 0..28°) parts the lips cleanly with zero bridging.
//! - **Eyes:** recessed orbital sockets with rolled eyelid rims in `head`, paired with two closed
//!   polar-lathed eyeball spheres in `eyes` with sclera, iris, limbal ring and pupil vertex colours.
//! - **Styles as numbers:** [`FaceOverrides`] / [`StyleOverrides`] morph the exact same topology
//!   (e.g. anime proportions: larger eyes, slender V-jaw, petite nose) with zero code changes.

use std::collections::BTreeMap;
use std::fmt;

use specula_core::hash::StableHasher;
use specula_core::numerus::NotMeasured;

use super::{facies, Homo};
use crate::dmath;
use crate::math3::{self, V3};
use crate::mesh::{MeshData, Part};
use crate::nervus::planum;
use crate::nervus::sectio::Skeleton;
use crate::nervus::vinculum;
use crate::rig::{Bone as RigBone, Rig};
use crate::shape::{canon, quantize, Rgba, Shape, TAG_FACE};

/// Half-grid dimensions on the `+X` side: 11 columns (`0..=10`), 17 rows (`0..=16`).
const COLS: usize = 11;
const ROWS: usize = 17;

/// Number of vertices along the `+X` half of the neck collar seam (front midline to back midline).
pub(crate) const HEAD_COLLAR_COLS: usize = COLS;

/// Default skin sRGB colour shared with `homo::forma`.
pub(crate) const DEFAULT_SKIN_COLOR: Rgba = DEFAULT_SKIN;

/// Bone indices in [`BuiltHead::rig`].
pub const BONE_NECK: u8 = 0;
pub const BONE_HEAD: u8 = 1;
pub const BONE_JAW: u8 = 2;

/// Default base-style colours (sRGB).
const DEFAULT_SKIN: Rgba = [0.82, 0.66, 0.56, 1.0];
const DEFAULT_LIP: Rgba = [0.71, 0.45, 0.43, 1.0];
const DEFAULT_ORAL: Rgba = [0.22, 0.09, 0.10, 1.0];
const DEFAULT_SOCKET: Rgba = [0.36, 0.25, 0.22, 1.0];
const DEFAULT_SCLERA: Rgba = [0.93, 0.91, 0.88, 1.0];
const DEFAULT_IRIS: Rgba = [0.30, 0.20, 0.13, 1.0];
const DEFAULT_PUPIL: Rgba = [0.04, 0.04, 0.05, 1.0];

/// Why a head landmark set or override could not be constructed.
#[derive(Clone, Debug, PartialEq)]
pub enum CaputError {
    Face(facies::Refused),
    Plan(planum::Refused),
    Skeleton(NotMeasured),
    UnknownOverride { key: String },
    MissingLandmark { name: String },
    MissingBone { name: &'static str },
}

impl fmt::Display for CaputError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CaputError::Face(e) => write!(f, "caput face: {e}"),
            CaputError::Plan(e) => write!(f, "caput plan: {e}"),
            CaputError::Skeleton(e) => write!(f, "caput skeleton: {e:?}"),
            CaputError::UnknownOverride { key } => write!(f, "caput: unknown face override '{key}'"),
            CaputError::MissingLandmark { name } => write!(f, "caput: missing emitted landmark '{name}'"),
            CaputError::MissingBone { name } => write!(f, "caput: person has no '{name}' bone"),
        }
    }
}

impl std::error::Error for CaputError {}

/// Feature/number overrides applied onto a person's [`facies::Face`] (keyed `"feature.number"`,
/// e.g. `"eye.height"`, `"jaw.breadth"`, `"nose.projection"`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FaceOverrides {
    pub numbers: BTreeMap<String, f64>,
}

impl FaceOverrides {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set(mut self, key: impl Into<String>, value: f64) -> Self {
        self.numbers.insert(key.into(), value);
        self
    }

    /// Stylized anime/drawn proportions applied as plain numbers on the same 54-node face plan:
    /// larger expressive eyes, higher orbital margin, petite nose, narrower mouth, slender V-jaw
    /// and pointed chin, slightly larger head scale.
    pub fn anime() -> Self {
        Self::new()
            .set("face.scale", 1.06)
            .set("eye.spacing", 0.066)
            .set("eye.radius", 0.0135)
            .set("eye.opening", 0.032)
            .set("eye.height", 0.0165)
            .set("eye.drop", 0.012)
            .set("eye.set", 0.0145)
            .set("eye.tilt", 3.5)
            .set("brow.orbit_height", 0.035)
            .set("brow.ridge", 0.009)
            .set("nose.length", 0.044)
            .set("nose.projection", 0.014)
            .set("nose.breadth", 0.025)
            .set("nose.root", 0.012)
            .set("mouth.breadth", 0.039)
            .set("mouth.upper", 0.021)
            .set("mouth.lower", 0.017)
            .set("mouth.red_upper", 0.0048)
            .set("mouth.red_lower", 0.0058)
            .set("jaw.breadth", 0.090)
            .set("chin.breadth", 0.020)
            .set("cheek.prominence", 0.006)
            .set("cheek.drop", 0.026)
            .set("ear.protrusion", 0.017)
    }

    /// Applies every override onto a copy of `base` and validates with [`facies::Face::check`].
    pub fn apply(&self, base: &facies::Face) -> Result<facies::Face, CaputError> {
        let mut f = base.clone();
        for (k, &v) in &self.numbers {
            match k.as_str() {
                "face.scale" => f.scale = v,
                "face.join" => f.join = v,
                "eye.spacing" => f.eye_spacing = v,
                "eye.drop" => f.eye_drop = v,
                "eye.radius" => f.eye_radius = v,
                "eye.set" => f.eye_set = v,
                "eye.opening" => f.eye_opening = v,
                "eye.height" => f.eye_height = v,
                "eye.tilt" => f.eye_tilt = v,
                "nose.length" => f.nose_length = v,
                "nose.projection" => f.nose_projection = v,
                "nose.breadth" => f.nose_breadth = v,
                "nose.root" => f.nose_root = v,
                "mouth.breadth" => f.mouth_breadth = v,
                "mouth.upper" => f.mouth_upper = v,
                "mouth.lower" => f.mouth_lower = v,
                "mouth.red_upper" => f.mouth_red_upper = v,
                "mouth.red_lower" => f.mouth_red_lower = v,
                "mouth.upper_protrusion" => f.mouth_upper_protrusion = v,
                "mouth.lower_protrusion" => f.mouth_lower_protrusion = v,
                "mouth.sulcus_depth" => f.mouth_sulcus_depth = v,
                "mouth.cleft_depth" => f.mouth_cleft_depth = v,
                "ear.length" => f.ear_length = v,
                "ear.breadth" => f.ear_breadth = v,
                "ear.protrusion" => f.ear_protrusion = v,
                "ear.tilt" => f.ear_tilt = v,
                "ear.thickness" => f.ear_thickness = v,
                "jaw.breadth" => f.jaw_breadth = v,
                "brow.ridge" => f.brow_ridge = v,
                "brow.drop" => f.brow_drop = v,
                "brow.length" => f.brow_length = v,
                "brow.orbit_height" => f.brow_orbit_height = v,
                "brow.rim_back" => f.brow_rim_back = v,
                "cheek.prominence" => f.cheek_prominence = v,
                "cheek.drop" => f.cheek_drop = v,
                "chin.breadth" => f.chin_breadth = v,
                _ => return Err(CaputError::UnknownOverride { key: k.clone() }),
            }
        }
        f.check().map_err(CaputError::Face)?;
        Ok(f)
    }
}

/// Combined face-number overrides and optional colour overrides for stylizing a head.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StyleOverrides {
    pub face: FaceOverrides,
    pub skin_color: Option<Rgba>,
    pub lip_color: Option<Rgba>,
    pub iris_color: Option<Rgba>,
    pub sclera_color: Option<Rgba>,
    /// Optional iris angular radius fraction (default `0.41`; anime uses `0.50`).
    pub iris_ratio: Option<f64>,
}

impl StyleOverrides {
    pub fn anime() -> Self {
        Self {
            face: FaceOverrides::anime(),
            skin_color: Some([0.92, 0.80, 0.72, 1.0]),
            lip_color: Some([0.84, 0.56, 0.56, 1.0]),
            iris_color: Some([0.23, 0.37, 0.72, 1.0]),
            sclera_color: Some([0.96, 0.95, 0.95, 1.0]),
            iris_ratio: Some(0.50),
        }
    }
}

/// All 54 emitted `facies` / `planum` landmark positions plus the head and neck station metrics
/// from [`Homo`], ready to drive [`build`].
#[derive(Clone, Debug, PartialEq)]
pub struct HeadLandmarks {
    /// All 54 emitted face landmark coordinates in model space, keyed by node name.
    pub points: BTreeMap<String, [f64; 3]>,
    pub head_origin: [f64; 3],
    pub vertex: [f64; 3],
    pub neck_head: [f64; 3],
    pub neck_base_half: [f64; 2],
    pub neck_mid_radius: f64,
    pub neck_bottom_y: f64,
    pub head_half: [f64; 2],
    pub head_square: f64,
    pub eye_radius: f64,
    pub eye_opening: f64,
    pub eye_height: f64,
    pub nose_root: f64,
    pub ear_length: f64,
    pub ear_breadth: f64,
    pub ear_protrusion: f64,
    pub ear_thickness: f64,
    pub face_scale: f64,
}

impl HeadLandmarks {
    /// Emits the 54 face nodes through `facies::plan_with` + `planum::emit` and extracts every
    /// asked 3D coordinate directly from `vinculum::asked_at`.
    pub fn of(man: &Homo, face: &facies::Face) -> Result<HeadLandmarks, CaputError> {
        let plan = facies::plan_with(man, face).map_err(CaputError::Face)?;
        Self::from_plan(man, face, &plan)
    }

    /// Emits face nodes from an arbitrary `planum::Plan` (e.g. deserialized from JSON data)
    /// through `planum::emit` + `vinculum::asked_at`.
    pub fn from_plan(man: &Homo, face: &facies::Face, plan: &planum::Plan) -> Result<HeadLandmarks, CaputError> {
        let s = Skeleton::of_body(&man.recipe(super::RESOLUTION)).map_err(CaputError::Skeleton)?;
        let (body, _) = vinculum::homo_nodes(man, &s);
        let emitted = planum::emit(plan, &s, &body).map_err(CaputError::Plan)?;
        let all: Vec<_> = body.iter().chain(&emitted).cloned().collect();
        let mut at: BTreeMap<String, [f64; 3]> = BTreeMap::new();
        for n in &all {
            let base = n.parent.as_ref().and_then(|p| at.get(p).copied());
            if let Ok(p) = vinculum::asked_at(&s, n, base) {
                at.insert(n.name.clone(), p);
            }
        }
        let mut points = BTreeMap::new();
        for n in &emitted {
            let Some(&p) = at.get(&n.name) else {
                return Err(CaputError::MissingLandmark { name: n.name.clone() });
            };
            points.insert(n.name.clone(), p);
        }
        let head_bone = man.bones.iter().find(|b| b.name == "head").ok_or(CaputError::MissingBone { name: "head" })?;
        let neck_bone = man.bones.iter().find(|b| b.name == "neck").ok_or(CaputError::MissingBone { name: "neck" })?;
        let head_origin = head_bone.head.map(|v| f64::from(v as f32));
        let vertex = head_bone.tail.map(|v| f64::from(v as f32));
        let neck_head = neck_bone.head.map(|v| f64::from(v as f32));
        let neck_base_half = neck_bone.stations.first().map_or([0.064, 0.060], |st| st.half);
        let neck_mid_radius = neck_bone.stations.get(1).map_or(0.058, |st| st.half[0]);
        let head_half = head_bone.stations.get(1).map_or([0.076, 0.098], |st| st.half);
        let menton = points.get("head.face.menton").copied().ok_or_else(|| CaputError::MissingLandmark { name: "head.face.menton".into() })?;
        // MEASURED: ANSUR II `suprasternale_height`, `cervicale_height` (`neck_head`), `menton`.
        // ESTIMATE: collar split sits halfway between `cervicale` and `suprasternale`, kept at
        // least `0.16 * head_h` below `menton` so the neck cylinder clears the jaw cleanly.
        let head_h = (vertex[1] - menton[1]).max(0.14);
        let suprasternale = man.body().dimension("suprasternale_height").map(|mm| mm / 1000.0 - man.drop).unwrap_or(neck_head[1] - 0.30 * head_h);
        let neck_bottom_y = (0.5 * (neck_head[1] + suprasternale)).min(menton[1] - 0.16 * head_h);
        let scale = face.scale;
        Ok(HeadLandmarks {
            points,
            head_origin,
            vertex: [head_origin[0], head_origin[1] + (vertex[1] - head_origin[1]) * scale, head_origin[2]],
            neck_head,
            neck_base_half,
            neck_mid_radius,
            neck_bottom_y,
            head_half: [head_half[0] * scale, head_half[1] * scale],
            head_square: head_bone.square,
            eye_radius: face.eye_radius * scale,
            eye_opening: face.eye_opening * scale,
            eye_height: face.eye_height * scale,
            nose_root: face.nose_root * scale,
            ear_length: face.ear_length * scale,
            ear_breadth: face.ear_breadth * scale,
            ear_protrusion: face.ear_protrusion * scale,
            ear_thickness: face.ear_thickness * scale,
            face_scale: scale,
        })
    }

    /// Emits default landmarks for `man`.
    pub fn of_default(man: &Homo) -> Result<HeadLandmarks, CaputError> {
        let face = facies::Face::of(man).map_err(CaputError::Face)?;
        Self::of(man, &face)
    }

    /// Emits landmarks for `man` with `overrides` applied onto the person's default face.
    pub fn of_overrides(man: &Homo, overrides: &FaceOverrides) -> Result<HeadLandmarks, CaputError> {
        let base = facies::Face::of(man).map_err(CaputError::Face)?;
        let face = overrides.apply(&base)?;
        Self::of(man, &face)
    }

    /// Looks up an emitted landmark coordinate by full node name, returning `None` if absent.
    pub fn pt(&self, name: &str) -> Option<[f64; 3]> {
        self.points.get(name).copied()
    }

    /// Internal lookup for landmarks guaranteed emitted by `facies::plan_with`, falling back
    /// safely to `head_origin` if a synthetic `HeadLandmarks` omits a point.
    #[inline]
    fn req_pt(&self, name: &str) -> [f64; 3] {
        self.pt(name).unwrap_or(self.head_origin)
    }

    /// Single source of truth for the jaw bone endpoints `(jaw_head, jaw_tail)`:
    /// head at the TMJ (10 mm × `face_scale` anterior to `head.face.tragion_l`, on the midline
    /// `X = 0`), tail at `head.face.menton`. Returns `None` if either required landmark is absent.
    pub fn jaw_bone_ends(&self) -> Option<([f64; 3], [f64; 3])> {
        let tragion = self.pt("head.face.tragion_l")?;
        let menton = self.pt("head.face.menton")?;
        let pivot = [0.0, tragion[1], tragion[2] + 0.010 * self.face_scale];
        Some((pivot, menton))
    }

    /// Anatomical mid-neck height strictly below `menton` (chin bottom) and above `neck_bottom_y`,
    /// corresponding to ANSUR II `neck_circumference` just below the laryngeal prominence.
    pub fn neck_mid_y(&self) -> f64 {
        let menton = self.req_pt("head.face.menton");
        let head_h = (self.vertex[1] - menton[1]).max(0.14 * self.face_scale);
        let span = (menton[1] - self.neck_bottom_y).max(0.16 * head_h);
        self.neck_bottom_y + 0.48 * span
    }
}

/// Number of quads on the full mirrored closed head control cage (238 per half × 2).
const FULL_HEAD_CAGE_QUADS: usize = 476;
/// Number of triangles on the two polar eyeball spheres (2 × 256).
pub(crate) const EYEBALL_TRIANGLES: usize = 512;

/// Predicts the exact triangle count of a `"homo_head"` build BEFORE allocating or subdividing
/// the cage, so callers can enforce triangle and build-work budgets upfront.
pub fn predict_triangles(subdiv: u32, part: &str) -> usize {
    let mult = 4usize.saturating_pow(subdiv.min(3));
    let head = FULL_HEAD_CAGE_QUADS.saturating_mul(mult).saturating_mul(2);
    match part {
        "head" => head,
        "eyes" => EYEBALL_TRIANGLES,
        _ => head.saturating_add(EYEBALL_TRIANGLES),
    }
}

/// Predicts the build work units for `caput::build_styled(subdiv)` before building, matching
/// `body_plan`'s `whole_tris * TIER1_SUBDIVIDE` accounting.
pub fn predict_work(subdiv: u32) -> u64 {
    (predict_triangles(subdiv, "whole") as u64).saturating_mul(crate::work::TIER1_SUBDIVIDE)
}

/// The built head, separate eyeballs, 3-bone `[neck, head, jaw]` rig, and per-vertex skin weights.
#[derive(Clone, Debug)]
pub struct BuiltHead {
    pub head: Shape,
    pub eyes: Shape,
    pub rig: Rig,
    pub head_joints: Vec<[u8; 4]>,
    pub head_weights: Vec<[u8; 4]>,
    pub eye_joints: Vec<[u8; 4]>,
    pub eye_weights: Vec<[u8; 4]>,
}

impl BuiltHead {
    /// Finalizes `head` (`"skin"`) and `eyes` (`"eyes"`) into one render-ready, skinned [`MeshData`].
    pub fn finalize(&self, smooth_angle_deg: f32) -> MeshData {
        let mut skin = finalize_skinned(&self.head, &self.head_joints, &self.head_weights, smooth_angle_deg, "skin");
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

    /// Applies linear blend skinning for a `+X` rotation of the `jaw` bone (`jaw_deg` in degrees,
    /// positive opens the jaw downward and slightly back).
    pub fn pose_jaw(&self, jaw_deg: f64) -> BuiltHead {
        let pivot = self.rig.bones[BONE_JAW as usize].head.map(f64::from);
        let (s, c) = dmath::sin_cos_deg(jaw_deg);
        let rot = |p: [f64; 3]| -> [f64; 3] {
            let dy = p[1] - pivot[1];
            let dz = p[2] - pivot[2];
            [p[0], pivot[1] + dy * c - dz * s, pivot[2] + dy * s + dz * c]
        };
        let mut posed = self.clone();
        for (i, pos) in posed.head.positions.iter_mut().enumerate() {
            let mut w_jaw = 0.0f64;
            for (&b, &w) in self.head_joints[i].iter().zip(&self.head_weights[i]) {
                if b == BONE_JAW {
                    w_jaw += f64::from(w) / 255.0;
                }
            }
            if w_jaw > 0.0 {
                let p0 = pos.map(f64::from);
                let p1 = rot(p0);
                *pos = [
                    (p0[0] + (p1[0] - p0[0]) * w_jaw) as f32,
                    (p0[1] + (p1[1] - p0[1]) * w_jaw) as f32,
                    (p0[2] + (p1[2] - p0[2]) * w_jaw) as f32,
                ];
            }
        }
        posed
    }

    /// Exact Euclidean distance (metres) from each of the 54 emitted landmarks to the nearest
    /// triangle on `head` or `eyes`.
    pub fn landmark_distances(&self, lm: &HeadLandmarks) -> BTreeMap<String, f64> {
        let mut out = BTreeMap::new();
        for (name, &p) in &lm.points {
            let d_head = min_dist_to_shape(p, &self.head);
            let d_eyes = min_dist_to_shape(p, &self.eyes);
            out.insert(name.clone(), d_head.min(d_eyes));
        }
        out
    }

    /// Deterministic hash over geometry, colours, skin weights and rig.
    pub fn content_hash(&self) -> u64 {
        let mut h = StableHasher::new();
        for s in [&self.head, &self.eyes] {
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
        for (j, w) in self.head_joints.iter().zip(&self.head_weights) {
            h.write_bytes(j);
            h.write_bytes(w);
        }
        self.rig.hash_into(&mut h);
        h.finish()
    }
}

// =================================================================================================
// Small f64 vector helpers (deterministic, IEEE + sqrt + dmath only)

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
fn norm(a: D3) -> f64 {
    dot(a, a).sqrt()
}

#[inline]
fn lerp3(a: D3, b: D3, t: f64) -> D3 {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

#[inline]
fn lerp_c(a: Rgba, b: Rgba, t: f32) -> Rgba {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t, a[3] + (b[3] - a[3]) * t]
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

// =================================================================================================
// Deterministic Catmull-Clark QuadMesh

#[derive(Clone, Debug)]
struct QVert {
    pos: D3,
    color: Rgba,
    /// Continuous weights `[neck, head, jaw]`, non-negative, summing to 1.
    weights: [f64; 3],
    /// True if vertex lies strictly on the `X = 0` mirror plane.
    on_midline: bool,
}

impl QVert {
    fn new(pos: D3, color: Rgba, weights: [f64; 3]) -> Self {
        let on_midline = pos[0].abs() < 1e-9;
        let mut p = pos;
        if on_midline {
            p[0] = 0.0;
        }
        let s = (weights[0] + weights[1] + weights[2]).max(1e-12);
        QVert { pos: p, color, weights: [weights[0] / s, weights[1] / s, weights[2] / s], on_midline }
    }

    fn avg(list: &[&QVert]) -> QVert {
        let inv = 1.0 / list.len() as f64;
        let inv_f = inv as f32;
        let mut pos = [0.0; 3];
        let mut color = [0.0f32; 4];
        let mut weights = [0.0; 3];
        let mut all_mid = true;
        for v in list {
            all_mid &= v.on_midline;
            for k in 0..3 {
                pos[k] += v.pos[k] * inv;
                weights[k] += v.weights[k] * inv;
            }
            for k in 0..4 {
                color[k] += v.color[k] * inv_f;
            }
        }
        if all_mid {
            pos[0] = 0.0;
        }
        QVert { pos, color, weights, on_midline: all_mid }
    }
}

#[derive(Clone, Debug, Default)]
struct QuadMesh {
    verts: Vec<QVert>,
    quads: Vec<[usize; 4]>,
}

impl QuadMesh {
    fn push_vert(&mut self, v: QVert) -> usize {
        let id = self.verts.len();
        self.verts.push(v);
        id
    }

    fn push_quad(&mut self, q: [usize; 4]) {
        self.quads.push(q);
    }

    /// Mirrors a `+X` half-mesh across `X = 0`, sharing every midline vertex (`on_midline == true`)
    /// and reversing quad winding on the `-X` half so all faces stay outward CCW.
    fn mirror_x(&self) -> (QuadMesh, Vec<usize>) {
        let mut out = self.clone();
        let mut mirror_of = vec![0usize; self.verts.len()];
        for (i, v) in self.verts.iter().enumerate() {
            if v.on_midline {
                mirror_of[i] = i;
            } else {
                let mut mv = v.clone();
                mv.pos[0] = -mv.pos[0];
                mirror_of[i] = out.push_vert(mv);
            }
        }
        for &[a, b, c, d] in &self.quads {
            out.push_quad([mirror_of[a], mirror_of[d], mirror_of[c], mirror_of[b]]);
        }
        (out, mirror_of)
    }

    /// One step of exact Catmull-Clark subdivision on a closed manifold quad mesh.
    /// Original vertex `i` stays at index `i` in the returned mesh.
    fn subdivide_once(&self) -> QuadMesh {
        let nv = self.verts.len();
        let nf = self.quads.len();
        // 1. Face points.
        let face_pts: Vec<QVert> = self
            .quads
            .iter()
            .map(|&[a, b, c, d]| QVert::avg(&[&self.verts[a], &self.verts[b], &self.verts[c], &self.verts[d]]))
            .collect();
        // 2. Undirected edge -> adjacent face indices (deterministic BTreeMap).
        let mut edge_faces: BTreeMap<(usize, usize), Vec<usize>> = BTreeMap::new();
        for (fi, &q) in self.quads.iter().enumerate() {
            for k in 0..4 {
                let (a, b) = (q[k], q[(k + 1) % 4]);
                edge_faces.entry((a.min(b), a.max(b))).or_default().push(fi);
            }
        }
        let mut edge_idx: BTreeMap<(usize, usize), usize> = BTreeMap::new();
        let mut edge_pts: Vec<QVert> = Vec::with_capacity(edge_faces.len());
        let mut r_sum_pos = vec![[0.0; 3]; nv];
        let mut r_sum_col = vec![[0.0f32; 4]; nv];
        let mut r_sum_w = vec![[0.0; 3]; nv];
        let mut valence = vec![0usize; nv];
        for (&(a, b), fs) in &edge_faces {
            let va = &self.verts[a];
            let vb = &self.verts[b];
            let mid = QVert::avg(&[va, vb]);
            for u in [a, b] {
                valence[u] += 1;
                for k in 0..3 {
                    r_sum_pos[u][k] += mid.pos[k];
                    r_sum_w[u][k] += mid.weights[k];
                }
                for k in 0..4 {
                    r_sum_col[u][k] += mid.color[k];
                }
            }
            let mut ep = if fs.len() == 2 {
                QVert::avg(&[va, vb, &face_pts[fs[0]], &face_pts[fs[1]]])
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
        // 3. Updated original vertices.
        let mut q_sum_pos = vec![[0.0; 3]; nv];
        let mut q_sum_col = vec![[0.0f32; 4]; nv];
        let mut q_sum_w = vec![[0.0; 3]; nv];
        let mut f_count = vec![0usize; nv];
        for (fi, &q) in self.quads.iter().enumerate() {
            let fp = &face_pts[fi];
            for v in q {
                f_count[v] += 1;
                for k in 0..3 {
                    q_sum_pos[v][k] += fp.pos[k];
                    q_sum_w[v][k] += fp.weights[k];
                }
                for k in 0..4 {
                    q_sum_col[v][k] += fp.color[k];
                }
            }
        }
        let mut verts = Vec::with_capacity(nv + nf + edge_pts.len());
        for i in 0..nv {
            let v = &self.verts[i];
            let n = valence[i];
            if n == 0 || f_count[i] == 0 {
                verts.push(v.clone());
                continue;
            }
            let nf_f = f_count[i] as f64;
            let n_f = n as f64;
            let mut pos = [0.0; 3];
            let mut col = [0.0f32; 4];
            let mut w = [0.0; 3];
            for k in 0..3 {
                let qk = q_sum_pos[i][k] / nf_f;
                let rk = r_sum_pos[i][k] / n_f;
                pos[k] = (qk + 2.0 * rk + (n_f - 3.0) * v.pos[k]) / n_f;
                let qwk = q_sum_w[i][k] / nf_f;
                let rwk = r_sum_w[i][k] / n_f;
                w[k] = ((qwk + 2.0 * rwk + (n_f - 3.0) * v.weights[k]) / n_f).max(0.0);
            }
            for k in 0..4 {
                let qck = q_sum_col[i][k] / f_count[i] as f32;
                let rck = r_sum_col[i][k] / n as f32;
                col[k] = ((qck + 2.0 * rck + (n as f32 - 3.0) * v.color[k]) / n as f32).clamp(0.0, 1.0);
            }
            if v.on_midline {
                pos[0] = 0.0;
            }
            let ws = (w[0] + w[1] + w[2]).max(1e-12);
            verts.push(QVert { pos, color: col, weights: [w[0] / ws, w[1] / ws, w[2] / ws], on_midline: v.on_midline });
        }
        verts.extend(face_pts);
        verts.extend(edge_pts);
        // 4. Four child quads per parent quad.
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
        QuadMesh { verts, quads }
    }

    fn subdivide(&self, levels: u32) -> QuadMesh {
        let mut cur = self.clone();
        for _ in 0..levels.min(3) {
            cur = cur.subdivide_once();
        }
        cur
    }

    /// Shortest incident edge length for each vertex (used to bound landmark pre-compensation).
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
    /// evaluated directly from its 1-ring of incident quads and sorted incident neighbors
    /// (bit-identical to `self.subdivide_once().verts[vid].pos`, O(valence)).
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
            let qk = q_sum[k] / nf_f;
            let rk = r_sum[k] / n_f;
            pos[k] = (qk + 2.0 * rk + (n_f - 3.0) * vp[k]) / n_f;
        }
        if v_mid {
            pos[0] = 0.0;
        }
        pos
    }

    /// Exact Catmull-Clark 2-step subdivided position of a single original control vertex `vid`
    /// evaluated directly from its 1-ring of incident quads and sorted incident neighbors
    /// (mathematically identical to `self.subdivide(2).verts[vid].pos`, O(valence) — eliminates
    /// running full `subdivide(2)` passes inside landmark pre-compensation).
    fn subdiv2_pos_at(&self, vid: usize, inc_quads: &[usize], inc_nbrs: &[usize]) -> D3 {
        let n = inc_nbrs.len();
        let nf = inc_quads.len();
        if n == 0 || nf == 0 {
            return self.verts[vid].pos;
        }
        let v1 = self.subdiv1_pos_at(vid, inc_quads, inc_nbrs);
        let v_mid = self.verts[vid].on_midline;
        // Level-1 face points for all quads incident to `vid`.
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
        // Level-1 edge points for every edge `(vid, nb)` (all adjacent quads are in `inc_quads`).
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
        // Level-2 face average `Q2` over the `nf` child quads incident to `vid` in level 1.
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
        // Level-2 edge midpoint average `R2` over the `n` edges `(v1, ep)` incident to `vid` in level 1.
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
            let qk = q2_sum[k] / nf_f;
            let rk = r2_sum[k] / n_f;
            pos[k] = (qk + 2.0 * rk + (n_f - 3.0) * v1[k]) / n_f;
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

    /// Converts to a [`Shape`] with mirror-symmetric diagonal triangulation plus largest-remainder
    /// quantised `[neck, head, jaw]` skin weights summing to 255.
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
                // Mirror-invariant tie break using |x|, y, z.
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
            let (j, w) = quantize_weights3(v.weights);
            joints.push(j);
            weights.push(w);
        }
        (Shape { positions, colors, tris, tags, bevel_tint: None, owners: Vec::new() }, joints, weights)
    }
}

/// Largest-remainder quantisation of 3 bone weights `[neck, head, jaw]` into `unorm8` summing to
/// exactly 255, ordered by falling weight (ties by bone index).
fn quantize_weights3(w: [f64; 3]) -> ([u8; 4], [u8; 4]) {
    let sum = (w[0].max(0.0) + w[1].max(0.0) + w[2].max(0.0)).max(1e-12);
    let norm = [w[0].max(0.0) / sum, w[1].max(0.0) / sum, w[2].max(0.0) / sum];
    let mut slots: [(u8, u32, f64); 3] = [0, 1, 2].map(|b| {
        let x = 255.0 * norm[b];
        let fl = dmath::floor_f64(x);
        (b as u8, fl as u32, x - fl)
    });
    let given: u32 = slots.iter().map(|s| s.1).sum();
    let mut left = 255u32.saturating_sub(given);
    let mut order = [0usize, 1, 2];
    order.sort_by(|&a, &b| slots[b].2.total_cmp(&slots[a].2).then(slots[a].0.cmp(&slots[b].0)));
    let mut idx = 0;
    while left > 0 {
        slots[order[idx % 3]].1 += 1;
        left -= 1;
        idx += 1;
    }
    slots.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let mut j = [0u8; 4];
    let mut u = [0u8; 4];
    let mut out = 0;
    for (bone, units, _) in slots {
        if units > 0 {
            j[out] = bone;
            u[out] = units.min(255) as u8;
            out += 1;
        }
    }
    (j, u)
}

// =================================================================================================
// Head builder

/// Builds a watertight bald human head, neck, ears and separate eyeballs from `lm` at subdivision
/// level `subdiv` (`0` = coarse LOD cage, `1` = smooth base head).
pub fn build(lm: &HeadLandmarks, subdiv: u32) -> BuiltHead {
    build_styled(lm, subdiv, &StyleOverrides::default())
}

/// An open-bottom `+X` half-head quad cage ready to weld onto a torso neck collar (`forma.rs`).
pub(crate) struct OpenHalfHead {
    /// `(pos, color, [neck, head, jaw], on_midline)` for each half-head vertex.
    pub verts: Vec<([f64; 3], Rgba, [f64; 3], bool)>,
    pub quads: Vec<[usize; 4]>,
    /// The 11 bottom neck-ring vertices (`c = 0` front midline .. `c = 10` back midline).
    pub collar: [usize; HEAD_COLLAR_COLS],
    /// Landmark pins `(local_vid, target_pos)` on the `+X` half.
    pub pins: Vec<(usize, [f64; 3])>,
    /// Non-crossing Y-bounds `(local_vid, min_y, max_y)` preventing upper/lower inner-lip control
    /// vertices from crossing over the mouth seam during Catmull-Clark pre-compensation.
    pub seam_y_bounds: Vec<(usize, f64, f64)>,
}

/// Internal result of [`build_half_cage`].
struct HalfHeadCage {
    mesh: QuadMesh,
    pins: Vec<(usize, D3)>,
    collar: [usize; COLS],
    seam_y_bounds: Vec<(usize, f64, f64)>,
}

/// Builds the `+X` half-head cage without the bottom neck cap so `homo::forma` welds its torso
/// collar 1-to-1 onto `collar[0..11]`. `cc_neck` applies exact Catmull-Clark radial compensation
/// to the mid-neck ring when `subdiv > 0`.
pub(crate) fn build_half_head_open(lm: &HeadLandmarks, style: &StyleOverrides, cc_neck: bool) -> OpenHalfHead {
    let skin_c = style.skin_color.unwrap_or(DEFAULT_SKIN);
    let lip_c = style.lip_color.unwrap_or(DEFAULT_LIP);
    let built = build_half_cage(lm, skin_c, lip_c, false, cc_neck);
    let verts = built.mesh.verts.into_iter().map(|v| (v.pos, v.color, v.weights, v.on_midline)).collect();
    OpenHalfHead { verts, quads: built.mesh.quads, collar: built.collar, pins: built.pins, seam_y_bounds: built.seam_y_bounds }
}

/// Builds the two styled closed eyeballs for `lm`, shared with `homo::forma`.
pub(crate) fn build_eyeballs_styled(lm: &HeadLandmarks, style: &StyleOverrides) -> Shape {
    let iris_c = style.iris_color.unwrap_or(DEFAULT_IRIS);
    let sclera_c = style.sclera_color.unwrap_or(DEFAULT_SCLERA);
    let iris_ratio = style.iris_ratio.unwrap_or(0.44);
    build_eyeballs(lm, sclera_c, iris_c, iris_ratio)
}

/// [`build`] with colour and iris overrides from `style`.
pub fn build_styled(lm: &HeadLandmarks, subdiv: u32, style: &StyleOverrides) -> BuiltHead {
    let skin_c = style.skin_color.unwrap_or(DEFAULT_SKIN);
    let lip_c = style.lip_color.unwrap_or(DEFAULT_LIP);
    let iris_c = style.iris_color.unwrap_or(DEFAULT_IRIS);
    let sclera_c = style.sclera_color.unwrap_or(DEFAULT_SCLERA);
    let iris_ratio = style.iris_ratio.unwrap_or(0.44);

    let half = build_half_cage(lm, skin_c, lip_c, true, subdiv > 0);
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

    // Honest Catmull-Clark control-cage pre-compensation ONLY (moving cage vertices BEFORE
    // `subdivide`; output vertices are NEVER post-snapped!). Uses exact O(valence) local 1-ring
    // evaluators (`subdiv1_pos_at` at subdiv=1, `subdiv2_pos_at` at subdiv=2) so subdiv=2 avoids
    // running 12 redundant full-mesh subdivisions.
    if subdiv > 0 {
        let orig_pos: Vec<D3> = full_cage.verts.iter().map(|v| v.pos).collect();
        let min_edge = full_cage.min_edge_lengths();
        let (inc_q, inc_n) = full_cage.one_rings();
        let max_cap = 0.018 * lm.face_scale.max(0.8);
        let step = if subdiv == 1 { 1.15 } else { 1.20 };
        for _ in 0..12 {
            let trial_multi = if subdiv > 2 { Some(full_cage.subdivide(subdiv)) } else { None };
            for &(vid, target) in &pins {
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
                    full_cage.verts[vid].pos = clamped;
                }
            }
        }
    }

    // Pure Catmull-Clark subdivided output — zero post-subdivision vertex snapping!
    let final_mesh = full_cage.subdivide(subdiv);
    let (head, head_joints, head_weights) = final_mesh.to_shape_and_skin();

    // Two separate closed eyeballs centred behind `eye_l.pupil` and `eye_r.pupil`.
    let eyes = build_eyeballs(lm, sclera_c, iris_c, iris_ratio);
    let eye_joints = vec![[BONE_HEAD, 0, 0, 0]; eyes.positions.len()];
    let eye_weights = vec![[255, 0, 0, 0]; eyes.positions.len()];

    // 3-bone rig: neck -> head -> jaw (shared TMJ jaw pivot formula via `HeadLandmarks::jaw_bone_ends`).
    let (jaw_pivot, menton) = lm.jaw_bone_ends().unwrap_or((lm.head_origin, lm.req_pt("head.face.menton")));
    let f3 = |p: D3| [p[0] as f32, p[1] as f32, p[2] as f32];
    let rig = Rig {
        bones: vec![
            RigBone { name: "neck".into(), parent: None, head: f3(lm.neck_head), tail: f3(lm.head_origin) },
            RigBone { name: "head".into(), parent: Some(0), head: f3(lm.head_origin), tail: f3(lm.vertex) },
            RigBone { name: "jaw".into(), parent: Some(1), head: f3(jaw_pivot), tail: f3(menton) },
        ],
    };
    BuiltHead { head, eyes, rig, head_joints, head_weights, eye_joints, eye_weights }
}

/// Builds the `+X` half-head pure-quad control cage (grid, crown cap, optional neck base cap,
/// recessed eye socket, openable inner oral pocket, and sculpted ear) and returns
/// `(mesh, landmark_pins, collar_ring)`.
///
/// Provenance:
/// - **MEASURED:** all 54 facial landmarks from `facies`/`planum` (ANSUR II + Farkas / Kennedy /
///   Celebi / Vasanthakumar / Scarlat / Young / Robbins / Acharya), cranial breadth/length/girth
///   (`head_half`, `head_square`), and neck girths (`neck_base_half`, `neck_mid_radius`).
/// - **ESTIMATE:** intermediate surface-shaping offsets between landmarks are scaled by
///   `s_h = (vertex_y - menton_y) / 0.230` (proportional to the person's own head height, zero
///   bare millimetre constants).
fn build_half_cage(lm: &HeadLandmarks, skin_c: Rgba, lip_c: Rgba, cap_neck_bottom: bool, cc_neck: bool) -> HalfHeadCage {
    let pt = |n: &str| lm.req_pt(n);
    let glabella = pt("head.face.glabella");
    let sellion = pt("head.face.sellion");
    let subnasale = pt("head.face.subnasale");
    let menton = pt("head.face.menton");
    let zygion = pt("head.face.zygion_l");
    let tragion = pt("head.face.tragion_l");
    let pupil = pt("head.eye_l.pupil");
    let eye_in = pt("head.eye_l.inner");
    let eye_out = pt("head.eye_l.outer");
    let eye_up = pt("head.eye_l.upper");
    let eye_lo = pt("head.eye_l.lower");
    let nose_tip = pt("head.nose.tip");
    let nose_ala = pt("head.nose.ala_l");
    let stomion = pt("head.mouth.stomion");
    let m_corner = pt("head.mouth.corner_l");
    let m_upper = pt("head.mouth.upper_mid");
    let m_lower = pt("head.mouth.lower_mid");
    let sublab = pt("head.mouth.sublabiale");
    let ear_top = pt("head.ear_l.top");
    let ear_bot = pt("head.ear_l.bottom");
    let ear_front = pt("head.ear_l.front");
    let ear_back = pt("head.ear_l.back");
    let ear_rim = pt("head.ear_l.rim");
    let gonion = pt("head.jaw.gonion_l");
    let brow_in = pt("head.brow_l.inner");
    let brow_pk = pt("head.brow_l.peak");
    let brow_out = pt("head.brow_l.outer");
    let brow_orb = pt("head.brow_l.orbit");
    let cheek = pt("head.cheek_l.apex");
    let pogonion = pt("head.chin.pogonion");
    let chin_side = pt("head.chin.side_l");

    let head_y = lm.head_origin[1];
    let vert_y = lm.vertex[1];
    // MEASURED: cranial half-breadth, half-length, and neck base/mid radii from `specula-corpus`.
    let head_rx = lm.head_half[0];
    let head_rz = lm.head_half[1];
    let head_h = (vert_y - menton[1]).max(0.14 * lm.face_scale);
    // Head-height scale ratio (1.0 at 230 mm adult male head height) so all surface-shaping
    // offsets scale proportionally across short/tall bodies and stylized head scales.
    let s_h = head_h / 0.230;
    let z_occ = glabella[2] - 2.0 * head_rz;
    let z_mid_skull = 0.5 * (glabella[2] + z_occ);
    let neck_bot_y = lm.neck_bottom_y;
    let neck_mid_y = lm.neck_mid_y();
    let [nb_rx, nb_rz] = lm.neck_base_half;
    let nr = lm.neck_mid_radius;
    let seat_back = (0.0016 * lm.face_scale).min(0.0018);
    let eyec = [pupil[0], pupil[1], pupil[2] - lm.eye_radius - seat_back];

    // Column azimuth angles around the +X half (front 0° -> side 90° -> back 180°).
    const AZ: [f64; COLS] = [0.0, 15.0, 29.0, 44.0, 60.0, 77.0, 92.0, 108.0, 126.0, 152.0, 180.0];

    // Smooth helper for a cranial point at (column, vertical height y).
    let skull_pt = |c: usize, y: f64, scale_r: f64| -> D3 {
        let u = ((y - glabella[1]) / (vert_y - glabella[1]).max(0.02 * s_h)).clamp(0.0, 0.995);
        let dome_r = (1.0 - u * u).max(0.0).sqrt();
        let (sx, sz) = superellipse_pt(head_rx * scale_r * dome_r, head_rz * scale_r * dome_r, lm.head_square.clamp(2.0, 3.2), AZ[c]);
        [if c == 0 || c == COLS - 1 { 0.0 } else { sx }, y, z_mid_skull + sz]
    };

    // Build the ROWS x COLS grid of positions, colours and weights.
    let mut gpos = [[[0.0f64; 3]; COLS]; ROWS];
    let mut gcol = [[skin_c; COLS]; ROWS];
    let mut gwgt = [[[0.0, 1.0, 0.0]; COLS]; ROWS];

    let neck_z = lm.neck_head[2];
    // --- Rows 0 & 1: Neck base (MEASURED: `neck_circumference_base`) & mid neck (MEASURED: `neck_circumference`) ---
    // ESTIMATE: subtle 1.01/0.99 horizontal aspect (exact perimeter = 2*pi*nr) and 0.94/0.92
    // submental taper at row 2. Under Catmull-Clark subdiv=1, a 20-gon shrinks radially by 1/1.0135
    // and vertically averages (1/8)*row0 + (6/8)*row1 + (1/8)*row2; pre-solve row 1 analytically so
    // the subdivided cross-section at `neck_mid_y` matches `neck_circumference` directly!
    let target_r1x = nr * 1.01;
    let target_r1z = nr * 0.99;
    let r2_x = nr * 0.94;
    let r2_z = nr * 0.92;
    let (r1_x, r1_z) = if cc_neck {
        const CC_20GON: f64 = 1.0135;
        (
            ((target_r1x * CC_20GON - 0.125 * nb_rx - 0.125 * r2_x) / 0.75).clamp(0.84 * nr, 1.18 * nr),
            ((target_r1z * CC_20GON - 0.125 * nb_rz - 0.125 * r2_z) / 0.75).clamp(0.82 * nr, 1.16 * nr),
        )
    } else {
        (target_r1x, target_r1z)
    };
    for c in 0..COLS {
        let (bx, bz) = superellipse_pt(nb_rx, nb_rz, 2.0, AZ[c]);
        let (mx, mz) = superellipse_pt(r1_x, r1_z, 2.0, AZ[c]);
        let cx = if c == 0 || c == COLS - 1 { 0.0 } else { 1.0 };
        gpos[0][c] = [bx * cx, neck_bot_y, neck_z + bz];
        gpos[1][c] = [mx * cx, neck_mid_y, neck_z + mz];
        gwgt[0][c] = [1.0, 0.0, 0.0];
        gwgt[1][c] = [0.80, 0.20, 0.0];
    }

    // --- Row 2: Throat / submental crease (ESTIMATE: proportional under-jaw turn & upper nape) ---
    for c in 0..COLS {
        let (tx, tz) = superellipse_pt(r2_x, r2_z, 2.0, AZ[c]);
        let cx = if c == 0 || c == COLS - 1 { 0.0 } else { 1.0 };
        let y = if c <= 4 {
            let t = c as f64 / 4.0;
            (menton[1] - 0.004 * s_h) + t * ((gonion[1] - 0.012 * s_h) - (menton[1] - 0.004 * s_h))
        } else if c == 5 {
            gonion[1] - 0.014 * s_h
        } else {
            let t = (c - 5) as f64 / 5.0;
            (gonion[1] - 0.014 * s_h) + t * ((ear_bot[1] - 0.022 * s_h) - (gonion[1] - 0.014 * s_h))
        };
        gpos[2][c] = [tx * cx, y, neck_z + tz];
        let jw = if c <= 3 { 0.42 } else if c == 4 { 0.28 } else if c == 5 { 0.16 } else { 0.0 };
        gwgt[2][c] = [0.38, 1.0 - 0.38 - jw, jw];
    }

    // --- Row 3: Menton -> mandibular base -> gonion -> nuchal base ---
    // MEASURED landmarks at cols 0 (menton) and 5 (gonion); ESTIMATE intermediate jaw curve scaled by `s_h`.
    gpos[3][0] = menton;
    gpos[3][1] = [chin_side[0] * 0.90, menton[1] + 0.003 * s_h, lerp3(menton, chin_side, 0.55)[2]];
    gpos[3][2] = lerp3(chin_side, gonion, 0.30);
    gpos[3][2][1] = lerp3(menton, gonion, 0.25)[1];
    gpos[3][3] = lerp3(chin_side, gonion, 0.56);
    gpos[3][3][1] = lerp3(menton, gonion, 0.52)[1];
    gpos[3][4] = lerp3(chin_side, gonion, 0.80);
    gpos[3][4][1] = lerp3(menton, gonion, 0.78)[1];
    gpos[3][5] = gonion;
    for c in 6..COLS {
        let t = (c - 5) as f64 / (COLS - 6) as f64;
        let (sx, sz) = superellipse_pt(head_rx * 0.76, head_rz * 0.66, 2.0, AZ[c]);
        let y = gonion[1] + t * ((ear_bot[1] - 0.018 * s_h) - gonion[1]);
        gpos[3][c] = [if c == COLS - 1 { 0.0 } else { sx }, y, z_mid_skull + sz];
    }
    let j3 = [1.0, 1.0, 0.96, 0.88, 0.74, 0.58, 0.15, 0.0, 0.0, 0.0, 0.0];
    for c in 0..COLS {
        let nw = if c >= 7 { 0.12 } else { 0.0 };
        gwgt[3][c] = [nw, 1.0 - nw - j3[c], j3[c]];
    }

    // --- Row 4: Chin pogonion -> chin_side -> jaw body -> lower occiput ---
    gpos[4][0] = pogonion;
    gpos[4][1] = chin_side;
    gpos[4][2] = [lerp3(chin_side, gonion, 0.28)[0], chin_side[1] + 0.005 * s_h, lerp3(chin_side, m_corner, 0.40)[2] - 0.004 * s_h];
    gpos[4][3] = [lerp3(chin_side, gonion, 0.54)[0], lerp3(chin_side, gonion, 0.38)[1] + 0.009 * s_h, lerp3(chin_side, gonion, 0.36)[2] + 0.004 * s_h];
    gpos[4][4] = [lerp3(chin_side, gonion, 0.76)[0], lerp3(chin_side, gonion, 0.66)[1] + 0.012 * s_h, lerp3(chin_side, gonion, 0.60)[2] + 0.006 * s_h];
    gpos[4][5] = [lerp3(gonion, zygion, 0.18)[0], lerp3(gonion, zygion, 0.17)[1], lerp3(gonion, zygion, 0.17)[2]];
    for c in 6..COLS {
        let (sx, sz) = superellipse_pt(head_rx * 0.84, head_rz * 0.78, 2.0, AZ[c]);
        let y = lerp3(gonion, ear_bot, 0.60)[1];
        gpos[4][c] = [if c == COLS - 1 { 0.0 } else { sx }, y, z_mid_skull + sz];
    }
    let j4 = [1.0, 1.0, 0.94, 0.80, 0.56, 0.34, 0.05, 0.0, 0.0, 0.0, 0.0];
    for (w, &j) in gwgt[4].iter_mut().zip(&j4) {
        *w = [0.0, 1.0 - j, j];
    }

    // --- Row 5: Sublabiale -> lower cheek -> mastoid / under-ear -> occiput ---
    gpos[5][0] = sublab;
    gpos[5][1] = [chin_side[0] * 0.88, sublab[1] + 0.002 * s_h, lerp3(sublab, m_corner, 0.28)[2]];
    gpos[5][2] = [m_corner[0] * 1.04, sublab[1] + 0.005 * s_h, m_corner[2] - 0.004 * s_h];
    gpos[5][3] = [lerp3(m_corner, gonion, 0.36)[0], lerp3(sublab, cheek, 0.22)[1], lerp3(m_corner, gonion, 0.24)[2] + 0.003 * s_h];
    gpos[5][4] = [lerp3(cheek, gonion, 0.44)[0], lerp3(gonion, cheek, 0.32)[1], lerp3(cheek, gonion, 0.40)[2] + 0.004 * s_h];
    gpos[5][5] = [lerp3(gonion, zygion, 0.35)[0], lerp3(gonion, zygion, 0.34)[1], lerp3(gonion, zygion, 0.34)[2]];
    for c in 6..COLS {
        let (sx, sz) = superellipse_pt(head_rx * 0.91, head_rz * 0.88, 2.0, AZ[c]);
        let y = ear_bot[1] - 0.008 * s_h;
        gpos[5][c] = [if c == COLS - 1 { 0.0 } else { sx }, y, z_mid_skull + sz];
    }
    let j5 = [1.0, 0.96, 0.86, 0.56, 0.30, 0.14, 0.0, 0.0, 0.0, 0.0, 0.0];
    for (w, &j) in gwgt[5].iter_mut().zip(&j5) {
        *w = [0.0, 1.0 - j, j];
    }

    // --- Row 6: Lower lip vermilion -> lower cheek -> ear_bottom -> occiput ---
    gpos[6][0] = m_lower;
    gpos[6][1] = [m_corner[0] * 0.52, lerp3(m_lower, m_corner, 0.22)[1], lerp3(m_lower, m_corner, 0.26)[2]];
    gpos[6][2] = [m_corner[0] * 1.02, lerp3(m_lower, m_corner, 0.62)[1], m_corner[2] - 0.002 * s_h];
    gpos[6][3] = [lerp3(m_corner, cheek, 0.50)[0], lerp3(m_lower, cheek, 0.36)[1], lerp3(m_corner, cheek, 0.34)[2]];
    gpos[6][4] = [lerp3(cheek, gonion, 0.32)[0], lerp3(gonion, cheek, 0.50)[1], lerp3(cheek, gonion, 0.28)[2] + 0.004 * s_h];
    gpos[6][5] = [lerp3(gonion, zygion, 0.52)[0], lerp3(gonion, zygion, 0.50)[1], lerp3(gonion, zygion, 0.50)[2]];
    gcol[6][0] = lerp_c(skin_c, lip_c, 0.58);
    gcol[6][1] = lerp_c(skin_c, lip_c, 0.28);
    let j6 = [1.0, 0.96, 0.72, 0.30, 0.10, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
    for (w, &j) in gwgt[6].iter_mut().zip(&j6) {
        *w = [0.0, 1.0 - j, j];
    }

    // --- Row 7: Stomion / mouth seam -> mouth.corner_l -> cheek -> lower ear -> occiput ---
    gpos[7][0] = stomion;
    gpos[7][1] = [m_corner[0] * 0.52, stomion[1], lerp3(stomion, m_corner, 0.28)[2]];
    gpos[7][2] = m_corner;
    gpos[7][3] = [lerp3(m_corner, cheek, 0.54)[0], lerp3(stomion, cheek, 0.48)[1], lerp3(m_corner, cheek, 0.45)[2]];
    gpos[7][4] = [lerp3(cheek, gonion, 0.20)[0], lerp3(gonion, cheek, 0.68)[1], lerp3(cheek, gonion, 0.17)[2] + 0.003 * s_h];
    gpos[7][5] = [lerp3(gonion, zygion, 0.68)[0], lerp3(gonion, zygion, 0.67)[1], lerp3(gonion, zygion, 0.67)[2]];
    gcol[7][0] = lip_c;
    gcol[7][1] = lip_c;
    gcol[7][2] = lerp_c(skin_c, lip_c, 0.18);
    let j7 = [0.5, 0.5, 0.38, 0.22, 0.08, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
    for (w, &j) in gwgt[7].iter_mut().zip(&j7) {
        *w = [0.0, 1.0 - j, j];
    }

    // --- Row 8: Upper lip vermilion -> nasolabial -> cheek -> ear_front/back -> occiput ---
    gpos[8][0] = m_upper;
    gpos[8][1] = [m_corner[0] * 0.46, m_upper[1] + 0.001 * s_h, lerp3(m_upper, m_corner, 0.22)[2]];
    gpos[8][2] = [m_corner[0] * 1.06, lerp3(m_upper, subnasale, 0.42)[1], lerp3(m_corner, subnasale, 0.12)[2] - 0.002 * s_h];
    gpos[8][3] = [lerp3(m_corner, cheek, 0.55)[0], lerp3(m_upper, cheek, 0.68)[1], lerp3(m_corner, cheek, 0.58)[2] + 0.002 * s_h];
    gpos[8][4] = [lerp3(cheek, gonion, 0.10)[0], lerp3(gonion, cheek, 0.84)[1], lerp3(cheek, gonion, 0.16)[2]];
    gpos[8][5] = [lerp3(gonion, zygion, 0.84)[0], lerp3(gonion, zygion, 0.84)[1], lerp3(gonion, zygion, 0.84)[2]];
    // Smooth cheek/modiolus jaw falloff above the mouth corner so wide jaw openings do not shear
    // the single edge between `m_corner` (row 7 col 2) and row 8 col 2.
    let j8 = [0.0, 0.0, 0.14, 0.06, 0.02, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
    for (w, &j) in gwgt[8].iter_mut().zip(&j8) {
        *w = [0.0, 1.0 - j, j];
    }
    // Keep vermilion tint tight on the upper lip border so Catmull-Clark does not bleed pink toward the nose.
    gcol[8][0] = lerp_c(skin_c, lip_c, 0.40);
    gcol[8][1] = lerp_c(skin_c, lip_c, 0.20);

    // --- Row 9: Subnasale -> nose.ala_l -> cheek_apex -> zygion -> tragion -> occiput ---
    gpos[9][0] = subnasale;
    gpos[9][1] = nose_ala;
    gpos[9][2] = [(nose_ala[0] + 0.007 * s_h).max(eye_in[0] * 1.12), lerp3(subnasale, cheek, 0.28)[1], lerp3(nose_ala, cheek, 0.52)[2] - 0.002 * s_h];
    gpos[9][3] = [lerp3(nose_ala, cheek, 0.64)[0], lerp3(subnasale, cheek, 0.72)[1], lerp3(nose_ala, cheek, 0.72)[2]];
    gpos[9][4] = cheek;
    gpos[9][5] = zygion;
    // Slight warm underside tint under nose/ala.
    gcol[9][0] = lerp_c(skin_c, DEFAULT_SOCKET, 0.10);
    gcol[9][1] = lerp_c(skin_c, DEFAULT_SOCKET, 0.08);

    // --- Row 10: Nose tip -> alar side -> lower eye rim (eye_l.lower) -> temple -> ear_top ---
    let lid_diag = |a: D3, b: D3, upper: bool| -> D3 {
        let mut p = lerp3(a, b, 0.50);
        // ESTIMATE: wrap diagonal eyelid corners forward around the spherical cornea (~cos 45°
        // curvature) so eyeballs sit nestled inside the lids without square-corner flattening at
        // the inner/outer canthi on realistic AND large-eyed anime morphs.
        let hood = if upper { 0.0020 } else { 0.0012 } * lm.face_scale;
        let t_z = if upper { 0.78 } else { 0.74 };
        p[2] = a[2] + t_z * (b[2] - a[2]) + hood;
        if upper {
            p[1] += 0.0010 * lm.face_scale;
        }
        let v = sub(p, eyec);
        let l = norm(v).max(1e-6);
        let want = lm.eye_radius * if upper { 1.24 } else { 1.18 };
        if l < want { add(eyec, scale(v, want / l)) } else { p }
    };
    let y_r14 = (brow_pk[1] + 0.014 * s_h).max(ear_top[1] + 0.028 * s_h);
    let temple_top = skull_pt(5, y_r14, 0.99);
    gpos[10][0] = nose_tip;
    // Place flanking alar ridge closer to nose tip depth so Catmull-Clark preserves nose projection honestly without post-snapping.
    gpos[10][1] = [(nose_ala[0] * 0.58).min(eye_in[0] * 0.68), nose_tip[1] + 0.002 * s_h, lerp3(nose_ala, nose_tip, 0.52)[2]];
    gpos[10][2] = lid_diag(eye_in, eye_lo, false);
    gpos[10][3] = eye_lo;
    gpos[10][4] = lid_diag(eye_out, eye_lo, false);
    gpos[10][5] = lerp3(zygion, temple_top, 0.20);

    // --- Row 11: Nasal bridge -> eye_l.inner -> [eye center] -> eye_l.outer -> temple ---
    let bridge = [0.0, lerp3(nose_tip, sellion, 0.50)[1], lerp3(nose_tip, sellion, 0.50)[2] - 0.0012 * s_h];
    gpos[11][0] = bridge;
    gpos[11][1] = [(lm.nose_root * 0.50).min(eye_in[0] * 0.60), bridge[1], lerp3(eye_in, bridge, 0.24)[2]];
    gpos[11][2] = eye_in;
    gpos[11][3] = pupil; // Placeholder inside 2x2 eye patch (replaced by socket extrusion)
    gpos[11][4] = eye_out;
    gpos[11][5] = lerp3(zygion, temple_top, 0.40);

    // --- Row 12: Sellion -> nasal root -> upper eye rim (eye_l.upper) -> lateral orbit ---
    gpos[12][0] = sellion;
    gpos[12][1] = [(lm.nose_root * 0.50).min(eye_in[0] * 0.60), sellion[1], lerp3(eye_in, sellion, 0.34)[2]];
    gpos[12][2] = lid_diag(eye_in, eye_up, true);
    gpos[12][3] = eye_up;
    gpos[12][4] = lid_diag(eye_out, eye_up, true);
    gpos[12][5] = lerp3(zygion, temple_top, 0.60);

    // --- Row 13: Lower glabella -> brow_l.orbit -> upper temple ---
    gpos[13][0] = lerp3(sellion, glabella, 0.50);
    gpos[13][1] = [brow_in[0], lerp3(sellion, brow_in, 0.52)[1], lerp3(sellion, brow_in, 0.65)[2]];
    gpos[13][2] = [lerp3(brow_in, brow_orb, 0.50)[0], brow_orb[1], brow_orb[2] - 0.002 * s_h];
    gpos[13][3] = brow_orb;
    gpos[13][4] = [lerp3(brow_orb, brow_out, 0.82)[0], lerp3(eye_out, brow_out, 0.68)[1], lerp3(eye_out, brow_out, 0.55)[2]];
    gpos[13][5] = lerp3(zygion, temple_top, 0.80);

    // --- Row 14: Glabella -> brow_inner -> brow_peak -> brow_outer -> parietal ---
    gpos[14][0] = glabella;
    gpos[14][1] = brow_in;
    gpos[14][2] = lerp3(brow_in, brow_pk, 0.50);
    gpos[14][3] = brow_pk;
    gpos[14][4] = brow_out;
    gpos[14][5] = temple_top;
    // Very subtle brow ridge shading so the orbital overhang reads cleanly.
    for col in &mut gcol[14][1..=4] {
        *col = lerp_c(skin_c, DEFAULT_SOCKET, 0.07);
    }

    // --- Ear attachment perimeter on columns 6..=8, rows 6..=10 ---
    let ear_c = [tragion[0], ear_front[1], 0.5 * (ear_front[2] + ear_back[2])];
    let ear_up_v = sub(ear_top, ear_c);
    let ear_fwd_v = sub(ear_front, ear_c); // +Z direction of ear
    // Perimeter points of the tilted ear oval on the skull plane x = tragion.x.
    let ear_oval = |ang_deg: f64| -> D3 {
        let (s, c) = dmath::sin_cos_deg(ang_deg); // 0° = front, 90° = top, 180° = back, 270° = bottom
        let p = add(ear_c, add(scale(ear_fwd_v, c), scale(ear_up_v, s)));
        [tragion[0], p[1], p[2]]
    };
    gpos[6][6] = ear_oval(-55.0);
    gpos[6][7] = ear_bot;
    gpos[6][8] = ear_oval(-125.0);
    gpos[7][6] = ear_oval(-26.0);
    gpos[7][7] = ear_c; // interior placeholder (replaced by ear extrusion)
    gpos[7][8] = ear_oval(-152.0);
    gpos[8][6] = ear_front;
    gpos[8][7] = ear_c;
    gpos[8][8] = ear_back;
    gpos[9][6] = tragion;
    gpos[9][7] = ear_c;
    gpos[9][8] = ear_oval(146.0);
    gpos[10][6] = ear_oval(52.0);
    gpos[10][7] = ear_top;
    gpos[10][8] = ear_oval(122.0);

    // --- Back of cranium (columns 9..=10 on rows 6..=10) & upper cranium (columns 6..=10 on rows 11..=14) ---
    let occ_heights = [ear_bot[1], lerp3(ear_bot, ear_front, 0.5)[1], ear_front[1], head_y + 0.008 * s_h, ear_top[1]];
    for (ri, &y) in occ_heights.iter().enumerate() {
        let r = 6 + ri;
        let bulge = 0.94 + 0.06 * (ri as f64 / 4.0);
        for c in 9..COLS {
            let (sx, sz) = superellipse_pt(head_rx * bulge, head_rz * bulge, lm.head_square.clamp(2.0, 3.0), AZ[c]);
            gpos[r][c] = [if c == COLS - 1 { 0.0 } else { sx }, y, z_mid_skull + sz];
        }
    }
    let upper_side_y = [
        ear_top[1] + 0.25 * (y_r14 - ear_top[1]),
        ear_top[1] + 0.50 * (y_r14 - ear_top[1]),
        ear_top[1] + 0.75 * (y_r14 - ear_top[1]),
        y_r14,
    ];
    for (ri, &y) in upper_side_y.iter().enumerate() {
        let r = 11 + ri;
        for (c, slot) in gpos[r].iter_mut().enumerate().skip(6) {
            *slot = skull_pt(c, y, 1.0);
        }
    }

    // --- Rows 15 & 16: Forehead / parietal dome & crown ring ---
    let y15 = glabella[1] + 0.48 * (vert_y - glabella[1]);
    let y16 = glabella[1] + 0.84 * (vert_y - glabella[1]);
    for c in 0..COLS {
        gpos[15][c] = skull_pt(c, y15, 1.0);
        gpos[16][c] = skull_pt(c, y16, 0.99);
    }
    // Keep front forehead smoothly curving from glabella relative to skull center.
    gpos[15][0][2] = z_mid_skull + (glabella[2] - z_mid_skull) * 0.85;
    gpos[16][0][2] = z_mid_skull + (glabella[2] - z_mid_skull) * 0.48;

    // --- Emit vertices into QuadMesh (skipping 4 interior placeholder cells of eye & ear patches) ---
    let mut mesh = QuadMesh::default();
    let mut gid = [[usize::MAX; COLS]; ROWS];
    for r in 0..ROWS {
        for c in 0..COLS {
            if (r == 11 && c == 3) || (c == 7 && (7..=9).contains(&r)) {
                continue;
            }
            gid[r][c] = mesh.push_vert(QVert::new(gpos[r][c], gcol[r][c], gwgt[r][c]));
        }
    }

    // Mouth split vertices on row 7, cols 0 and 1:
    // `gid[7][0..=1]` becomes the LOWER lip inner edge (`l0, l1`), and `u0..=u1` is the UPPER lip
    // inner edge. Every lower-lip / lower-pocket control vertex stays strictly below the mouth
    // seam and every upper-lip / upper-pocket vertex strictly above it, guaranteeing zero rest-pose
    // mouth self-intersections under Catmull-Clark's convex-hull property.
    let gap = 0.0006 * lm.face_scale;
    let seam_pad = 0.0004 * lm.face_scale;
    let y_c1 = 0.5 * (stomion[1] + m_corner[1]);
    gpos[7][1][1] = y_c1;
    mesh.verts[gid[7][0]].pos[1] = stomion[1] - gap;
    mesh.verts[gid[7][0]].weights = [0.0, 0.0, 1.0];
    mesh.verts[gid[7][1]].pos[1] = y_c1 - gap * 0.85;
    mesh.verts[gid[7][1]].weights = [0.0, 0.18, 0.82];

    let u0 = mesh.push_vert(QVert::new([stomion[0], stomion[1] + gap, stomion[2]], lip_c, [0.0, 1.0, 0.0]));
    let u1 = mesh.push_vert(QVert::new([gpos[7][1][0], y_c1 + gap * 0.85, gpos[7][1][2]], lip_c, [0.0, 0.95, 0.05]));

    // Emit main grid quads, skipping the 2x2 eye patch (c=2..4, r=10..12) and 2x4 ear patch (c=6..8, r=6..10).
    let in_eye = |c: usize, r: usize| (2..4).contains(&c) && (10..12).contains(&r);
    let in_ear = |c: usize, r: usize| (6..8).contains(&c) && (6..10).contains(&r);
    for r in 0..(ROWS - 1) {
        for c in 0..(COLS - 1) {
            if in_eye(c, r) || in_ear(c, r) {
                continue;
            }
            let v00 = if r == 7 && c == 0 { u0 } else if r == 7 && c == 1 { u1 } else { gid[r][c] };
            let v10 = if r == 7 && c + 1 == 1 { u1 } else { gid[r][c + 1] };
            let v11 = gid[r + 1][c + 1];
            let v01 = gid[r + 1][c];
            mesh.push_quad([v00, v10, v11, v01]);
        }
    }

    // --- Crown cap (8 pure quads on +X half) & Neck base cap (8 pure quads on +X half) ---
    let mut crown_mid = [0usize; COLS];
    for (i, slot) in crown_mid.iter_mut().enumerate().take(COLS - 2).skip(2) {
        let t = (i - 1) as f64 / (COLS - 3) as f64;
        let z = gpos[16][0][2] * (1.0 - t) + gpos[16][COLS - 1][2] * t;
        let arch = dmath::sin_cos_deg(t * 180.0).0;
        let y = y16 + (vert_y - y16) * (0.35 + 0.65 * arch);
        *slot = mesh.push_vert(QVert::new([0.0, y, z], skin_c, [0.0, 1.0, 0.0]));
    }
    mesh.push_quad([gid[16][0], gid[16][1], gid[16][2], crown_mid[2]]);
    for i in 2..(COLS - 3) {
        mesh.push_quad([gid[16][i], gid[16][i + 1], crown_mid[i + 1], crown_mid[i]]);
    }
    mesh.push_quad([gid[16][COLS - 3], gid[16][COLS - 2], gid[16][COLS - 1], crown_mid[COLS - 3]]);

    if cap_neck_bottom {
        let mut neck_mid = [0usize; COLS];
        for (i, slot) in neck_mid.iter_mut().enumerate().take(COLS - 2).skip(2) {
            let t = (i - 1) as f64 / (COLS - 3) as f64;
            let z = gpos[0][0][2] * (1.0 - t) + gpos[0][COLS - 1][2] * t;
            *slot = mesh.push_vert(QVert::new([0.0, neck_bot_y, z], skin_c, [1.0, 0.0, 0.0]));
        }
        mesh.push_quad([gid[0][2], gid[0][1], gid[0][0], neck_mid[2]]);
        for i in 2..(COLS - 3) {
            mesh.push_quad([gid[0][i + 1], gid[0][i], neck_mid[i], neck_mid[i + 1]]);
        }
        mesh.push_quad([gid[0][COLS - 1], gid[0][COLS - 2], gid[0][COLS - 3], neck_mid[COLS - 3]]);
    }

    // --- Feature 1: Recessed Eye Socket (replaces 2x2 patch c=2..4, r=10..12) ---
    let eye_ring0 = [
        gid[10][2], gid[10][3], gid[10][4], gid[11][4],
        gid[12][4], gid[12][3], gid[12][2], gid[11][2],
    ];
    let mut eye_ring1 = [0usize; 8];
    let mut eye_ring2 = [0usize; 8];
    for k in 0..8 {
        let p0 = mesh.verts[eye_ring0[k]].pos;
        // Ring 1: rolled eyelid margin wrapping forward around the cornea (`>= 1.07 * R`),
        // placed cleanly along the socket so pure control-cage pre-compensation hits eye
        // canthi/lids accurately under Catmull-Clark with zero post-subdivision snapping.
        let mut p1 = lerp3(p0, eyec, 0.28);
        let z_recess = if k == 7 { 0.0038 } else { 0.0022 } * lm.face_scale;
        p1[2] = p0[2] - z_recess;
        let v1 = sub(p1, eyec);
        let l1 = norm(v1).max(1e-6);
        let r_clear = lm.eye_radius * 1.10;
        if l1 < r_clear {
            p1 = add(eyec, scale(v1, r_clear / l1));
        }
        eye_ring1[k] = mesh.push_vert(QVert::new(p1, lerp_c(skin_c, DEFAULT_SOCKET, 0.55), [0.0, 1.0, 0.0]));
        // Ring 2: deep socket wall behind eyeball equator.
        let (s, c) = dmath::sin_cos_deg((k as f64) * 45.0 - 135.0);
        let sr = lm.eye_radius * 1.05;
        let p2 = [eyec[0] + sr * c, eyec[1] + sr * s, eyec[2] - lm.eye_radius * 0.55];
        eye_ring2[k] = mesh.push_vert(QVert::new(p2, DEFAULT_SOCKET, [0.0, 1.0, 0.0]));
    }
    let eye_back = mesh.push_vert(QVert::new([eyec[0], eyec[1], eyec[2] - lm.eye_radius * 1.25], DEFAULT_SOCKET, [0.0, 1.0, 0.0]));
    for k in 0..8 {
        let kn = (k + 1) % 8;
        mesh.push_quad([eye_ring0[k], eye_ring0[kn], eye_ring1[kn], eye_ring1[k]]);
        mesh.push_quad([eye_ring1[k], eye_ring1[kn], eye_ring2[kn], eye_ring2[k]]);
    }
    mesh.push_quad([eye_ring2[0], eye_ring2[1], eye_ring2[2], eye_back]);
    mesh.push_quad([eye_ring2[2], eye_ring2[3], eye_ring2[4], eye_back]);
    mesh.push_quad([eye_ring2[4], eye_ring2[5], eye_ring2[6], eye_back]);
    mesh.push_quad([eye_ring2[6], eye_ring2[7], eye_ring2[0], eye_back]);

    // --- Feature 2: Openable Inner Oral Pocket (on +X half: l0 -> l1 -> corner -> u1 -> u0) ---
    let m_open = [gid[7][0], gid[7][1], gid[7][2], u1, u0];
    let m_wgts_r1: [[f64; 3]; 5] = [[0.0, 0.0, 1.0], [0.0, 0.18, 0.82], [0.0, 0.62, 0.38], [0.0, 0.95, 0.05], [0.0, 1.0, 0.0]];
    let m_wgts_r2: [[f64; 3]; 5] = [[0.0, 0.10, 0.90], [0.0, 0.24, 0.76], [0.0, 0.62, 0.38], [0.0, 0.92, 0.08], [0.0, 0.95, 0.05]];
    let m_base_y = [stomion[1], y_c1, m_corner[1], y_c1, stomion[1]];
    let m_dy1 = [-0.0014, -0.0011, 0.0, 0.0011, 0.0014];
    let m_dy2 = [-0.0065, -0.0052, 0.0, 0.0052, 0.0065];
    let mut m_r1 = [0usize; 5];
    let mut m_r2 = [0usize; 5];
    let mut min_p2_z = f64::INFINITY;
    for k in 0..5 {
        let p = mesh.verts[m_open[k]].pos;
        let x1 = if k == 0 || k == 4 { 0.0 } else if k == 2 { p[0] * 0.92 } else { p[0] * 0.96 };
        let x2 = if k == 0 || k == 4 { 0.0 } else if k == 2 { p[0] * 0.80 } else { p[0] * 0.85 };
        let p1 = [x1, m_base_y[k] + m_dy1[k] * lm.face_scale, p[2] - 0.006 * lm.face_scale];
        let p2_z = (stomion[2] - 0.022 * lm.face_scale).min(p1[2] - 0.006 * lm.face_scale);
        min_p2_z = min_p2_z.min(p2_z);
        let p2 = [x2, m_base_y[k] + m_dy2[k] * lm.face_scale, p2_z];
        m_r1[k] = mesh.push_vert(QVert::new(p1, lerp_c(lip_c, DEFAULT_ORAL, 0.55), m_wgts_r1[k]));
        m_r2[k] = mesh.push_vert(QVert::new(p2, DEFAULT_ORAL, m_wgts_r2[k]));
    }
    let throat_z = (stomion[2] - 0.028 * lm.face_scale).min(min_p2_z - 0.005 * lm.face_scale);
    let throat_back = mesh.push_vert(QVert::new([0.0, stomion[1], throat_z], DEFAULT_ORAL, [0.0, 0.55, 0.45]));
    for k in 0..4 {
        mesh.push_quad([m_open[k], m_open[k + 1], m_r1[k + 1], m_r1[k]]);
        mesh.push_quad([m_r1[k], m_r1[k + 1], m_r2[k + 1], m_r2[k]]);
    }
    mesh.push_quad([m_r2[0], m_r2[1], m_r2[2], throat_back]);
    mesh.push_quad([m_r2[2], m_r2[3], m_r2[4], throat_back]);

    // --- Feature 3: Sculpted Manifold Ear (replaces 2x4 patch c=6..8, r=6..10) ---
    let ear_r0 = [
        gid[6][6], gid[6][7], gid[6][8], gid[7][8], gid[8][8], gid[9][8],
        gid[10][8], gid[10][7], gid[10][6], gid[9][6], gid[8][6], gid[7][6],
    ];
    // Smooth broad auricle flare around the 12-gon: tight at front tragus, smoothly sweeping out
    // across the posterior helix rim without any isolated central spike.
    let flare: [f64; 12] = [0.24, 0.50, 0.76, 0.90, 0.98, 0.98, 0.92, 0.78, 0.42, 0.14, 0.12, 0.16];
    let mut ear_r1 = [0usize; 12];
    let mut ear_r2 = [0usize; 12];
    let mut ear_r3 = [0usize; 12];
    let prot = lm.ear_protrusion;
    for k in 0..12 {
        let p0 = mesh.verts[ear_r0[k]].pos;
        let rad = [0.0, p0[1] - ear_c[1], p0[2] - ear_c[2]];
        // Ring 1: back wall of auricle flaring outward.
        let p1 = [tragion[0] + prot * flare[k] * 0.74, ear_c[1] + rad[1] * 1.03, ear_c[2] + rad[2] * 1.03];
        // Ring 2: rolled outer helix rim crest (broad smooth arc matching ear_rim width).
        let p2 = [tragion[0] + prot * flare[k] * 1.05, ear_c[1] + rad[1] * 0.96, ear_c[2] + rad[2] * 0.96];
        // Ring 3: inner helix / concha edge (anterior recessed into concha; posterior blends smoothly into pinna).
        let inner_x = if (9..=11).contains(&k) { prot * 0.36 } else { prot * flare[k] * 0.94 };
        let p3 = [tragion[0] + inner_x, ear_c[1] + rad[1] * 0.72, ear_c[2] + rad[2] * 0.72];
        ear_r1[k] = mesh.push_vert(QVert::new(p1, skin_c, [0.0, 1.0, 0.0]));
        ear_r2[k] = mesh.push_vert(QVert::new(p2, skin_c, [0.0, 1.0, 0.0]));
        let c3 = if (9..=11).contains(&k) { lerp_c(skin_c, DEFAULT_SOCKET, 0.24) } else { lerp_c(skin_c, DEFAULT_SOCKET, 0.09) };
        ear_r3[k] = mesh.push_vert(QVert::new(p3, c3, [0.0, 1.0, 0.0]));
    }
    // 3 interior vertices closing the 12-gon ear rim with 8 pure quads (`ear_rim` smooth across antihelix).
    let i_lo = mesh.push_vert(QVert::new(
        [tragion[0] + prot * 0.84, ear_c[1] - 0.22 * ear_up_v[1], ear_c[2] - 0.22 * ear_up_v[2]],
        lerp_c(skin_c, DEFAULT_SOCKET, 0.12),
        [0.0, 1.0, 0.0],
    ));
    let i_mid = mesh.push_vert(QVert::new(ear_rim, lerp_c(skin_c, DEFAULT_SOCKET, 0.06), [0.0, 1.0, 0.0]));
    let i_hi = mesh.push_vert(QVert::new(
        [tragion[0] + prot * 0.94, ear_c[1] + 0.22 * ear_up_v[1], ear_c[2] + 0.22 * ear_up_v[2]],
        lerp_c(skin_c, DEFAULT_SOCKET, 0.12),
        [0.0, 1.0, 0.0],
    ));
    for k in 0..12 {
        let kn = (k + 1) % 12;
        mesh.push_quad([ear_r0[k], ear_r0[kn], ear_r1[kn], ear_r1[k]]);
        mesh.push_quad([ear_r1[k], ear_r1[kn], ear_r2[kn], ear_r2[k]]);
        mesh.push_quad([ear_r2[k], ear_r2[kn], ear_r3[kn], ear_r3[k]]);
    }
    // Inner 2x4 ear cap grid (matching CCW boundary `ear_r3[0..12]`).
    let eg = [
        [ear_r3[0], ear_r3[1], ear_r3[2]],
        [ear_r3[11], i_lo, ear_r3[3]],
        [ear_r3[10], i_mid, ear_r3[4]],
        [ear_r3[9], i_hi, ear_r3[5]],
        [ear_r3[8], ear_r3[7], ear_r3[6]],
    ];
    for r in 0..4 {
        for c in 0..2 {
            mesh.push_quad([eg[r][c], eg[r][c + 1], eg[r + 1][c + 1], eg[r + 1][c]]);
        }
    }

    // Collect every skin landmark pin on the +X half (pupil lives on `eyes`).
    let pins = vec![
        (gid[14][0], glabella),
        (gid[12][0], sellion),
        (gid[10][0], nose_tip),
        (gid[9][0], subnasale),
        (gid[8][0], m_upper),
        (gid[6][0], m_lower),
        (gid[5][0], sublab),
        (gid[4][0], pogonion),
        (gid[3][0], menton),
        (gid[14][1], brow_in),
        (gid[14][3], brow_pk),
        (gid[14][4], brow_out),
        (gid[13][3], brow_orb),
        (gid[11][2], eye_in),
        (gid[12][3], eye_up),
        (gid[11][4], eye_out),
        (gid[10][3], eye_lo),
        (gid[9][1], nose_ala),
        (gid[9][4], cheek),
        (gid[7][2], m_corner),
        (gid[4][1], chin_side),
        (gid[3][5], gonion),
        (gid[9][5], zygion),
        (gid[9][6], tragion),
        (gid[8][6], ear_front),
        (gid[10][7], ear_top),
        (gid[8][8], ear_back),
        (gid[6][7], ear_bot),
        (i_mid, ear_rim),
        // Pin stomion slightly separated on upper/lower inner lip seam so jaw opens cleanly.
        (gid[7][0], [stomion[0], stomion[1] - gap, stomion[2]]),
        (u0, [stomion[0], stomion[1] + gap, stomion[2]]),
    ];
    // Prevent lower-lip and upper-lip control vertices from crossing the horizontal mouth seam
    // during Catmull-Clark pre-compensation (eliminating rest-pose inner-mouth self-intersections).
    let seam_y_bounds = vec![
        (gid[7][0], f64::NEG_INFINITY, stomion[1] - seam_pad),
        (u0, stomion[1] + seam_pad, f64::INFINITY),
    ];
    HalfHeadCage { mesh, pins, collar: gid[0], seam_y_bounds }
}

/// Builds two closed `+Z`-oriented polar eyeball spheres with crisp pupil, iris, limbal ring and
/// sclera rings, placing the `+Z` pole exactly on `eye_l.pupil` and `eye_r.pupil`.
fn build_eyeballs(lm: &HeadLandmarks, sclera: Rgba, iris: Rgba, iris_ratio: f64) -> Shape {
    let pupil_l = lm.req_pt("head.eye_l.pupil");
    let pupil_r = lm.req_pt("head.eye_r.pupil");
    let r = lm.eye_radius;
    let limbal = lerp_c(iris, DEFAULT_PUPIL, 0.58);
    let back_sclera = lerp_c(sclera, [0.76, 0.72, 0.70, 1.0], 0.5);
    let iris_deg = dmath::asin_f64(iris_ratio.clamp(0.25, 0.65)).to_degrees();
    let pupil_deg = iris_deg * 0.42;
    let rings: [(f64, Rgba); 10] = [
        (0.0, DEFAULT_PUPIL),
        (pupil_deg, DEFAULT_PUPIL),
        (pupil_deg + 1.5, iris),
        (iris_deg * 0.84, iris),
        (iris_deg, limbal),
        (iris_deg + 2.5, sclera),
        (55.0, sclera),
        (95.0, lerp_c(sclera, back_sclera, 0.4)),
        (140.0, back_sclera),
        (180.0, back_sclera),
    ];
    let mut out = Shape::default();
    // Seat eyeball 1.6 mm behind the corneal pole (still <= 2.0 mm landmark tolerance) so the
    // rolled eyelids wrap naturally around the cornea without bugging out.
    let seat_back = (0.0016 * lm.face_scale).min(0.0018);
    for pupil in [pupil_l, pupil_r] {
        let center = [pupil[0], pupil[1], pupil[2] - r - seat_back];
        let eye = polar_sphere_z(center, r, 16, &rings);
        out.merge(&eye);
    }
    out
}

fn polar_sphere_z(center: D3, radius: f64, segs: usize, rings: &[(f64, Rgba)]) -> Shape {
    let mut s = Shape::default();
    let front_pole = s.positions.len() as u32;
    s.positions.push(canon([center[0] as f32, center[1] as f32, (center[2] + radius) as f32]));
    s.colors.push(rings[0].1);

    let mut ring_starts = Vec::new();
    for &(deg, col) in &rings[1..rings.len() - 1] {
        let (st, ct) = dmath::sin_cos_deg(deg);
        let start = s.positions.len() as u32;
        ring_starts.push(start);
        for i in 0..segs {
            let (sp, cp) = dmath::sin_cos_deg(360.0 * i as f64 / segs as f64);
            let p = [center[0] + radius * st * cp, center[1] + radius * st * sp, center[2] + radius * ct];
            s.positions.push(canon([p[0] as f32, p[1] as f32, p[2] as f32]));
            s.colors.push(col);
        }
    }
    let back_pole = s.positions.len() as u32;
    s.positions.push(canon([center[0] as f32, center[1] as f32, (center[2] - radius) as f32]));
    s.colors.push(rings[rings.len() - 1].1);

    let segs_u = segs as u32;
    // Front pole fan (CCW viewed from +Z: front_pole, r0[i], r0[i+1]).
    let r0 = ring_starts[0];
    for i in 0..segs_u {
        let i1 = (i + 1) % segs_u;
        s.tris.push([front_pole, r0 + i, r0 + i1]);
        s.tags.push(TAG_FACE);
    }
    // Middle bands (CCW outward).
    for w in ring_starts.windows(2) {
        let (a, b) = (w[0], w[1]);
        for i in 0..segs_u {
            let i1 = (i + 1) % segs_u;
            s.tris.push([a + i, b + i, b + i1]);
            s.tags.push(TAG_FACE);
            s.tris.push([a + i, b + i1, a + i1]);
            s.tags.push(TAG_FACE);
        }
    }
    // Back pole fan (CCW outward viewed from -Z).
    let rl = *ring_starts.last().unwrap();
    for i in 0..segs_u {
        let i1 = (i + 1) % segs_u;
        s.tris.push([rl + i, back_pole, rl + i1]);
        s.tags.push(TAG_FACE);
    }
    s
}

/// Finalizes a [`Shape`] together with per-vertex skinning arrays, preserving exact skinning across
/// hard-edge / colour vertex splits.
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
        for k in 0..3 {
            let v = t[k] as usize;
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
            tri[k] = *ids.entry(key).or_insert_with(|| {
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

/// Minimum Euclidean distance from `p` to any triangle of `shape`.
fn min_dist_to_shape(p: D3, shape: &Shape) -> f64 {
    let mut best_sq = f64::INFINITY;
    for t in &shape.tris {
        let a = shape.positions[t[0] as usize].map(f64::from);
        let b = shape.positions[t[1] as usize].map(f64::from);
        let c = shape.positions[t[2] as usize].map(f64::from);
        best_sq = best_sq.min(point_tri_dist_sq(p, a, b, c));
    }
    best_sq.sqrt()
}

/// Exact squared distance from point `p` to triangle `(a, b, c)` (Ericson, Real-Time Collision Detection).
fn point_tri_dist_sq(p: D3, a: D3, b: D3, c: D3) -> f64 {
    let ab = sub(b, a);
    let ac = sub(c, a);
    let ap = sub(p, a);
    let d1 = dot(ab, ap);
    let d2 = dot(ac, ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return dot(ap, ap);
    }
    let bp = sub(p, b);
    let d3 = dot(ab, bp);
    let d4 = dot(ac, bp);
    if d3 >= 0.0 && d4 <= d3 {
        return dot(bp, bp);
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        let q = add(a, scale(ab, v));
        let d = sub(p, q);
        return dot(d, d);
    }
    let cp = sub(p, c);
    let d5 = dot(ab, cp);
    let d6 = dot(ac, cp);
    if d6 >= 0.0 && d5 <= d6 {
        return dot(cp, cp);
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        let q = add(a, scale(ac, w));
        let d = sub(p, q);
        return dot(d, d);
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        let q = add(b, scale(sub(c, b), w));
        let d = sub(p, q);
        return dot(d, d);
    }
    let denom = 1.0 / (va + vb + vc);
    let v = vb * denom;
    let w = vc * denom;
    let q = add(a, add(scale(ab, v), scale(ac, w)));
    let d = sub(p, q);
    dot(d, d)
}

#[cfg(test)]
mod tests {
    use super::*;
    use specula_corpus::{Body, Sex};

    #[test]
    fn head_landmarks_pt_returns_none_for_unknown_name() {
        let body = Body::typical(Sex::Male);
        let man = Homo::new(&body, &super::super::SHAPING);
        let lm = HeadLandmarks::of_default(&man).unwrap();
        assert!(lm.pt("head.face.menton").is_some());
        assert_eq!(lm.pt("head.does_not_exist"), None);
        assert_eq!(lm.pt(""), None);
    }

    #[test]
    fn jaw_bone_ends_matches_tmj_and_menton() {
        let body = Body::typical(Sex::Female);
        let man = Homo::new(&body, &super::super::SHAPING);
        let lm = HeadLandmarks::of_default(&man).unwrap();
        let (pivot, menton) = lm.jaw_bone_ends().expect("jaw bone ends");
        let tragion = lm.pt("head.face.tragion_l").unwrap();
        assert_eq!(pivot[0], 0.0);
        assert!((pivot[1] - tragion[1]).abs() < 1e-12);
        assert!((pivot[2] - (tragion[2] + 0.010 * lm.face_scale)).abs() < 1e-12);
        assert_eq!(menton, lm.pt("head.face.menton").unwrap());
    }

    #[test]
    fn subdiv1_pos_at_is_bit_identical_to_subdivide_once() {
        let body = Body::typical(Sex::Male);
        let man = Homo::new(&body, &super::super::SHAPING);
        let lm = HeadLandmarks::of_default(&man).unwrap();
        let half = build_half_cage(&lm, DEFAULT_SKIN, DEFAULT_LIP, true, true);
        let (full, _) = half.mesh.mirror_x();
        let (inc_q, inc_n) = full.one_rings();
        let once = full.subdivide_once();
        for vid in 0..full.verts.len() {
            let got = full.subdiv1_pos_at(vid, &inc_q[vid], &inc_n[vid]);
            let want = once.verts[vid].pos;
            for k in 0..3 {
                assert_eq!(got[k].to_bits(), want[k].to_bits(), "caput vert {vid} axis {k}: got={:?} want={:?}", got, want);
            }
        }
    }

    #[test]
    fn subdiv2_pos_at_matches_subdivide_two_across_full_cage() {
        let body = Body::typical(Sex::Male);
        let man = Homo::new(&body, &super::super::SHAPING);
        let lm = HeadLandmarks::of_default(&man).unwrap();
        let half = build_half_cage(&lm, DEFAULT_SKIN, DEFAULT_LIP, true, true);
        let (full, _) = half.mesh.mirror_x();
        let (inc_q, inc_n) = full.one_rings();
        let two = full.subdivide(2);
        for vid in 0..full.verts.len() {
            let got = full.subdiv2_pos_at(vid, &inc_q[vid], &inc_n[vid]);
            let want = two.verts[vid].pos;
            for k in 0..3 {
                assert!((got[k] - want[k]).abs() < 1e-14, "caput subdiv2 vert {vid} axis {k}: got={:?} want={:?}", got, want);
            }
        }
    }

    #[test]
    fn predict_triangles_matches_actual_head_and_eyes() {
        let body = Body::typical(Sex::Male);
        let man = Homo::new(&body, &super::super::SHAPING);
        let lm = HeadLandmarks::of_default(&man).unwrap();
        for subdiv in 0..=2u32 {
            let built = build(&lm, subdiv);
            assert_eq!(predict_triangles(subdiv, "head"), built.head.triangle_count(), "subdiv={subdiv} head");
            assert_eq!(predict_triangles(subdiv, "eyes"), built.eyes.triangle_count(), "subdiv={subdiv} eyes");
            assert_eq!(predict_triangles(subdiv, "whole"), built.head.triangle_count() + built.eyes.triangle_count(), "subdiv={subdiv} whole");
        }
    }
}
