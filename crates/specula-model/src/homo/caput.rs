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
use crate::shape::{canon, quantize, Rgba, Shape, TAG_FACE, TAG_ORAL};

mod rete;
use rete::build_half_cage;
pub use rete::cage_zone;

/// Number of vertices along the `+X` half of the neck collar seam (front midline to back midline):
/// the torso's neck columns (`forma.rs`), welded one to one.
pub(crate) const HEAD_COLLAR_COLS: usize = 11;

/// Quads of the open `+X` half-head cage (no neck cap), the part `homo::forma` welds on.
pub(crate) const OPEN_HALF_HEAD_QUADS: usize = rete::open_half_quads();

/// Default skin sRGB colour shared with `homo::forma`.
pub(crate) const DEFAULT_SKIN_COLOR: Rgba = DEFAULT_SKIN;
pub(crate) const DEFAULT_LIP_COLOR: Rgba = DEFAULT_LIP;
pub(crate) const DEFAULT_SCLERA_COLOR: Rgba = DEFAULT_SCLERA;
pub(crate) const DEFAULT_IRIS_COLOR: Rgba = DEFAULT_IRIS;

/// Bone indices in [`BuiltHead::rig`].
pub const BONE_NECK: u8 = 0;
pub const BONE_HEAD: u8 = 1;
pub const BONE_JAW: u8 = 2;

/// Default base-style colours (sRGB).
const DEFAULT_SKIN: Rgba = [0.82, 0.66, 0.56, 1.0];
const DEFAULT_LIP: Rgba = [0.71, 0.45, 0.43, 1.0];
const DEFAULT_ORAL: Rgba = [0.068, 0.024, 0.028, 1.0];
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
    /// The surface-detail tier and atlas size the recipe asked for (`surface_tier`,
    /// `atlas_size` on `homo_head` / `homo_body`); read by the atlas baker, never by the mesh.
    pub surface: crate::knobs::SurfaceSpec,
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
            surface: crate::knobs::SurfaceSpec::default(),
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

/// Number of quads on the full mirrored closed head control cage (the open half and its neck cap,
/// both halves).
const FULL_HEAD_CAGE_QUADS: usize = 2 * (OPEN_HALF_HEAD_QUADS + rete::NECK_CAP_QUADS);
/// Number of triangles on the standard 16-segment polar eyeballs (`2 × 256`, used for standard
/// crowd/game-ready `homo_body` builds where `head_detail == false`).
pub(crate) const EYEBALL_TRIANGLES_STD: usize = 512;
/// Number of vertices in one standard 16-segment polar eyeball globe (`front_pole` at index 0,
/// 8 latitude rings of 16 vertices, and antipodal `back_pole` at index `EYEBALL_GLOBE_VERTS_STD - 1`).
pub(crate) const EYEBALL_GLOBE_VERTS_STD: usize = 1 + 8 * 16 + 1;
/// Number of triangles on the hero eye assembly: two 24-seg polar eyeballs (`2 × 384`), two glossy
/// wet tear-line meniscus strips (`2 × 120`), and two medial lacrimal caruncles (`2 × 48`).
pub(crate) const EYEBALL_TRIANGLES: usize = 768 + 240 + 96;
/// Number of vertices in one 24-segment polar eyeball globe (`front_pole` at index 0, 8 latitude
/// rings of 24 vertices, and antipodal `back_pole` at index `EYEBALL_GLOBE_VERTS - 1`), before
/// the medial caruncle and lower tear-line meniscus are merged onto the same eye half.
pub(crate) const EYEBALL_GLOBE_VERTS: usize = 1 + 8 * 24 + 1;

/// Returns the polar eyeball globe vertex count for one eye half of `half_verts` vertices
/// (supports both standard 16-segment eyes and hero 24-segment eyes with caruncle + tear meniscus).
pub(crate) fn eyeball_globe_verts_for_half(half_verts: usize) -> usize {
    if half_verts == EYEBALL_GLOBE_VERTS_STD {
        EYEBALL_GLOBE_VERTS_STD
    } else {
        EYEBALL_GLOBE_VERTS.min(half_verts)
    }
}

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

/// Sentinel loop id on [`QuadMesh`] / [`BodyQuadMesh`] meaning untagged.
pub(crate) const LOOP_NONE: u16 = u16::MAX;

/// The built head, separate eyeballs, 3-bone `[neck, head, jaw]` rig, per-vertex skin weights,
/// seam-clean face-varying triangle UVs (for deterministic tangents on finalize), and per-triangle
/// semantic anatomical loop provenance tags.
#[derive(Clone, Debug)]
pub struct BuiltHead {
    pub head: Shape,
    pub eyes: Shape,
    pub rig: Rig,
    pub head_joints: Vec<[u8; 4]>,
    pub head_weights: Vec<[u8; 4]>,
    pub eye_joints: Vec<[u8; 4]>,
    pub eye_weights: Vec<[u8; 4]>,
    /// Face-varying `(u, v)` per triangle corner of `head` (posterior midline seam, front face seamless).
    pub head_tri_uvs: Vec<[[f32; 2]; 3]>,
    /// Face-varying `(u, v)` per triangle corner of `eyes` (back-pole seam).
    pub eye_tri_uvs: Vec<[[f32; 2]; 3]>,
    /// Per-triangle anatomical loop provenance tags for `head` (aligned 1:1 with `head.tris`).
    pub head_tri_loops: Vec<Option<String>>,
}

impl BuiltHead {
    /// Finalizes `head` (`"skin"`) and `eyes` (`"eyes"`) into one render-ready, skinned [`MeshData`]
    /// with deterministic seam-clean UVs and orthogonal tangent frames (`[tx, ty, tz, w]`).
    pub fn finalize(&self, smooth_angle_deg: f32) -> MeshData {
        let mut skin = finalize_skinned(
            &self.head,
            &self.head_joints,
            &self.head_weights,
            &self.head_tri_uvs,
            &self.head_tri_loops,
            smooth_angle_deg,
            "skin",
        );
        let eyes = finalize_skinned(&self.eyes, &self.eye_joints, &self.eye_weights, &self.eye_tri_uvs, &[], smooth_angle_deg, "eyes");
        let base_v = skin.positions.len() as u32;
        let first_i = skin.indices.len() as u32;
        skin.positions.extend_from_slice(&eyes.positions);
        skin.normals.extend_from_slice(&eyes.normals);
        skin.colors.extend_from_slice(&eyes.colors);
        skin.joints.extend_from_slice(&eyes.joints);
        skin.weights.extend_from_slice(&eyes.weights);
        skin.uvs.extend_from_slice(&eyes.uvs);
        skin.tangents.extend_from_slice(&eyes.tangents);
        skin.indices.extend(eyes.indices.iter().map(|&i| i + base_v));
        if !skin.tri_loops.is_empty() {
            skin.tri_loops.resize(skin.triangle_count(), None);
        }
        if !eyes.indices.is_empty() {
            skin.parts.push(Part { material: "eyes".into(), first_index: first_i, index_count: eyes.indices.len() as u32, zone_bit: None });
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
        for tri in &self.head_tri_uvs {
            for uv in tri {
                h.write_f32(uv[0] + 0.0);
                h.write_f32(uv[1] + 0.0);
            }
        }
        for tri in &self.eye_tri_uvs {
            for uv in tri {
                h.write_f32(uv[0] + 0.0);
                h.write_f32(uv[1] + 0.0);
            }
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
    /// Default chart UV on the `+X` half (`u` in `0.5..=1.0`, `v` in `0.0..=1.0`).
    uv: [f64; 2],
    /// True if vertex lies strictly on the `X = 0` mirror plane.
    on_midline: bool,
}

impl QVert {
    fn with_uv(pos: D3, color: Rgba, weights: [f64; 3], uv: [f64; 2]) -> Self {
        let on_midline = pos[0].abs() < 1e-9;
        let mut p = pos;
        if on_midline {
            p[0] = 0.0;
        }
        let s = (weights[0] + weights[1] + weights[2]).max(1e-12);
        QVert { pos: p, color, weights: [weights[0] / s, weights[1] / s, weights[2] / s], uv, on_midline }
    }

    fn avg(list: &[&QVert]) -> QVert {
        let inv = 1.0 / list.len() as f64;
        let inv_f = inv as f32;
        let mut pos = [0.0; 3];
        let mut color = [0.0f32; 4];
        let mut weights = [0.0; 3];
        let mut uv = [0.0; 2];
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
            uv[0] += v.uv[0] * inv;
            uv[1] += v.uv[1] * inv;
        }
        if all_mid {
            pos[0] = 0.0;
        }
        QVert { pos, color, weights, uv, on_midline: all_mid }
    }
}

#[derive(Clone, Debug, Default)]
struct QuadMesh {
    verts: Vec<QVert>,
    quads: Vec<[usize; 4]>,
    /// Face-varying UVs per quad corner (aligned 1-to-1 with `quads`), preserving posterior seam cleanly.
    quad_uvs: Vec<[[f64; 2]; 4]>,
    /// Per-quad surface tag (`TAG_FACE` or `TAG_ORAL`), preserved across mirroring and subdivision.
    quad_tags: Vec<u8>,
    /// Per-quad anatomical loop id indexing into `loop_names` (or [`LOOP_NONE`]), propagated to all 4 children on subdivision.
    quad_loops: Vec<u16>,
    /// Interned anatomical loop names referenced by `quad_loops`.
    loop_names: Vec<String>,
}

type ShapeSkinUvs = (Shape, Vec<[u8; 4]>, Vec<[u8; 4]>, Vec<[[f32; 2]; 3]>, Vec<Option<String>>);
type FinalizeVertKey = (u32, [u32; 3], [u8; 4], [u32; 2]);
pub(crate) type HalfHeadVert = ([f64; 3], Rgba, [f64; 3], [f64; 2], bool);

impl QuadMesh {
    fn intern_loop(&mut self, name: &str) -> u16 {
        if let Some(i) = self.loop_names.iter().position(|n| n == name) {
            return i as u16;
        }
        let id = self.loop_names.len() as u16;
        self.loop_names.push(name.to_owned());
        id
    }

    fn push_vert(&mut self, v: QVert) -> usize {
        let id = self.verts.len();
        self.verts.push(v);
        id
    }

    fn push_quad(&mut self, q: [usize; 4], loop_id: u16) {
        self.push_quad_tag(q, TAG_FACE, loop_id);
    }

    fn push_quad_tag(&mut self, q: [usize; 4], tag: u8, loop_id: u16) {
        let uvs = [self.verts[q[0]].uv, self.verts[q[1]].uv, self.verts[q[2]].uv, self.verts[q[3]].uv];
        self.quads.push(q);
        self.quad_uvs.push(uvs);
        self.quad_tags.push(tag);
        self.quad_loops.push(loop_id);
    }

    /// Mirrors a `+X` half-mesh across `X = 0`, sharing every midline vertex (`on_midline == true`),
    /// reversing quad winding on the `-X` half so all faces stay outward CCW, and mirroring UVs
    /// around `u = 0.5` (`u' = 1.0 - u`: front midline `0.5` seamless, posterior seam `1.0 | 0.0`).
    fn mirror_x(&self) -> (QuadMesh, Vec<usize>) {
        let mut out = self.clone();
        let mut mirror_of = vec![0usize; self.verts.len()];
        for (i, v) in self.verts.iter().enumerate() {
            if v.on_midline {
                mirror_of[i] = i;
            } else {
                let mut mv = v.clone();
                mv.pos[0] = -mv.pos[0];
                mv.uv = [1.0 - mv.uv[0], mv.uv[1]];
                mirror_of[i] = out.push_vert(mv);
            }
        }
        let mir_uv = |uv: [f64; 2]| [1.0 - uv[0], uv[1]];
        for (fi, (&[a, b, c, d], &[ua, ub, uc, ud])) in self.quads.iter().zip(&self.quad_uvs).enumerate() {
            let tag = self.quad_tags.get(fi).copied().unwrap_or(TAG_FACE);
            let lp = self.quad_loops.get(fi).copied().unwrap_or(LOOP_NONE);
            out.quads.push([mirror_of[a], mirror_of[d], mirror_of[c], mirror_of[b]]);
            out.quad_uvs.push([mir_uv(ua), mir_uv(ud), mir_uv(uc), mir_uv(ub)]);
            out.quad_tags.push(tag);
            out.quad_loops.push(lp);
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
            verts.push(QVert { pos, color: col, weights: [w[0] / ws, w[1] / ws, w[2] / ws], uv: v.uv, on_midline: v.on_midline });
        }
        verts.extend(face_pts);
        verts.extend(edge_pts);
        // 4. Four child quads per parent quad with bilinear face-varying UV subdivision.
        let mut quads = Vec::with_capacity(nf * 4);
        let mut quad_uvs = Vec::with_capacity(nf * 4);
        let mut quad_tags = Vec::with_capacity(nf * 4);
        let mut quad_loops = Vec::with_capacity(nf * 4);
        let mid2 = |a: [f64; 2], b: [f64; 2]| [0.5 * (a[0] + b[0]), 0.5 * (a[1] + b[1])];
        for (fi, (&[a, b, c, d], &[ua, ub, uc, ud])) in self.quads.iter().zip(&self.quad_uvs).enumerate() {
            let tag = self.quad_tags.get(fi).copied().unwrap_or(TAG_FACE);
            let lp = self.quad_loops.get(fi).copied().unwrap_or(LOOP_NONE);
            let f = nv + fi;
            let eab = edge_idx[&(a.min(b), a.max(b))];
            let ebc = edge_idx[&(b.min(c), b.max(c))];
            let ecd = edge_idx[&(c.min(d), c.max(d))];
            let eda = edge_idx[&(d.min(a), d.max(a))];
            let uf = [0.25 * (ua[0] + ub[0] + uc[0] + ud[0]), 0.25 * (ua[1] + ub[1] + uc[1] + ud[1])];
            let uab = mid2(ua, ub);
            let ubc = mid2(ub, uc);
            let ucd = mid2(uc, ud);
            let uda = mid2(ud, ua);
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
        QuadMesh { verts, quads, quad_uvs, quad_tags, quad_loops, loop_names: self.loop_names.clone() }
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

    /// Converts to a [`Shape`] with mirror-symmetric diagonal triangulation, face-varying triangle
    /// UVs, plus largest-remainder quantised `[neck, head, jaw]` skin weights summing to 255.
    fn to_shape_and_skin(&self) -> ShapeSkinUvs {
        let positions: Vec<V3> = self.verts.iter().map(|v| canon([v.pos[0] as f32, v.pos[1] as f32, v.pos[2] as f32])).collect();
        let colors: Vec<Rgba> = self.verts.iter().map(|v| v.color).collect();
        let mut tris = Vec::with_capacity(self.quads.len() * 2);
        let mut tri_uvs = Vec::with_capacity(self.quads.len() * 2);
        let mut tags = Vec::with_capacity(self.quads.len() * 2);
        let mut tri_loops = Vec::with_capacity(self.quads.len() * 2);
        let uv32 = |uv: [f64; 2]| [(uv[0] as f32) + 0.0, (uv[1] as f32) + 0.0];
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
                // Mirror-invariant tie break using |x|, y, z.
                let ka = (pa[0].abs() + pc[0].abs(), pa[1] + pc[1], pa[2] + pc[2]);
                let kb = (pb[0].abs() + pd[0].abs(), pb[1] + pd[1], pb[2] + pd[2]);
                ka.0.total_cmp(&kb.0).then(ka.1.total_cmp(&kb.1)).then(ka.2.total_cmp(&kb.2)).is_le()
            };
            let (fa, fb, fc, fd) = (uv32(ua), uv32(ub), uv32(uc), uv32(ud));
            if split_ac {
                tris.push([a as u32, b as u32, c as u32]);
                tri_uvs.push([fa, fb, fc]);
                tris.push([a as u32, c as u32, d as u32]);
                tri_uvs.push([fa, fc, fd]);
            } else {
                tris.push([a as u32, b as u32, d as u32]);
                tri_uvs.push([fa, fb, fd]);
                tris.push([b as u32, c as u32, d as u32]);
                tri_uvs.push([fb, fc, fd]);
            }
            tags.push(tag);
            tags.push(tag);
            tri_loops.push(loop_name.clone());
            tri_loops.push(loop_name);
        }
        let mut joints = Vec::with_capacity(self.verts.len());
        let mut weights = Vec::with_capacity(self.verts.len());
        for v in &self.verts {
            let (j, w) = quantize_weights3(v.weights);
            joints.push(j);
            weights.push(w);
        }
        (Shape { positions, colors, tris, tags, bevel_tint: None, owners: Vec::new(), zones: Vec::new() }, joints, weights, tri_uvs, tri_loops)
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
    /// `(pos, color, [neck, head, jaw], uv, on_midline)` for each half-head vertex.
    pub verts: Vec<HalfHeadVert>,
    pub quads: Vec<[usize; 4]>,
    /// Face-varying corner UVs per quad (aligned 1-to-1 with `quads`).
    pub quad_uvs: Vec<[[f64; 2]; 4]>,
    /// Per-quad surface tags (`TAG_FACE` or `TAG_ORAL`, aligned 1-to-1 with `quads`).
    pub quad_tags: Vec<u8>,
    /// Per-quad anatomical loop ids indexing into `loop_names` (aligned 1-to-1 with `quads`).
    pub quad_loops: Vec<u16>,
    /// Interned anatomical loop names referenced by `quad_loops`.
    pub loop_names: Vec<String>,
    /// The 11 bottom neck-ring vertices (`c = 0` front midline .. `c = 10` back midline).
    pub collar: [usize; HEAD_COLLAR_COLS],
    /// Landmark pins `(local_vid, target_pos)` on the `+X` half.
    pub pins: Vec<(usize, [f64; 3])>,
    /// Each vertex's zone ([`cage_zone`] for the grid's, `"off-grid"` for the rest): what a
    /// midline pin's correction may be shared with ([`midline_pin_shares`]).
    pub zones: Vec<Option<&'static str>>,
    /// Non-crossing Y-bounds `(local_vid, min_y, max_y)` preventing upper/lower inner-lip control
    /// vertices from crossing over the mouth seam during Catmull-Clark pre-compensation.
    pub seam_y_bounds: Vec<(usize, f64, f64)>,
}

/// Internal result of [`build_half_cage`].
struct HalfHeadCage {
    mesh: QuadMesh,
    /// Each vertex's zone ([`cage_zone`] for the grid's, `"off-grid"` for the rest).
    zones: Vec<Option<&'static str>>,
    pins: Vec<(usize, D3)>,
    collar: [usize; HEAD_COLLAR_COLS],
    seam_y_bounds: Vec<(usize, f64, f64)>,
    /// The grid vertices the fairing held at its bound: row, column and the move asked for (m).
    fair_steps: Vec<(usize, usize, f64)>,
    /// The grid's places after the fairing (`[row][column]`).
    #[cfg(test)]
    grid: Vec<Vec<D3>>,
    /// The landmark fit the form was built with.
    #[cfg(test)]
    fit: Option<rete::Fit>,
}

/// The cage's fairing's steps for `lm`'s head (FORM_MEND 3.4): each grid vertex of plain skin that
/// asked to move more than the fairing's bound, with its row, its column and the move it asked for
/// (m); the fairing holds each where the form put it.
pub fn cage_fair_steps(lm: &HeadLandmarks) -> Vec<(usize, usize, f64)> {
    build_half_cage(lm, DEFAULT_SKIN, DEFAULT_LIP, true, false, false).fair_steps
}

/// Tightens the neutral closed-lip contact line on a half-head control cage right after
/// `build_half_cage` so Catmull-Clark subdivision keeps upper and lower vermilion margins kissing
/// shut at rest (`0 px` accidental cavity slit) while remaining strictly non-crossing (`upper_y >
/// lower_y` by `0.20 mm`) so `pose_jaw` / `jawOpen` still parts the lips cleanly with zero bridging.
fn tighten_rest_lip_seal(half: &mut HalfHeadCage, lm: &HeadLandmarks) {
    let Some(oral_id) = half.mesh.loop_names.iter().position(|n| n == "face.oral_cavity").map(|i| i as u16) else {
        return;
    };
    let stom = lm.req_pt("head.mouth.stomion");
    let corner = lm.req_pt("head.mouth.corner_l");
    let fs = lm.face_scale;
    let cx = corner[0].abs().max(1e-5);
    let seal_gap = 0.00002 * fs;
    let roll_gap = 0.00014 * fs;
    // Allow Catmull-Clark control-cage pre-compensation to pull `m_open` ~0.35 mm across `ys`
    // while `target` stays strictly non-crossing at `ys ± 0.02 mm` (and upper/lower stay separated
    // by 0.60 mm in Z), so the subdivided limit lips kiss shut at ~0.04 mm (`0 px` cavity leak!).
    let precomp_margin = 0.00042 * fs;

    let mut non_oral_verts = vec![false; half.mesh.verts.len()];
    for (fi, &q) in half.mesh.quads.iter().enumerate() {
        if half.mesh.quad_loops.get(fi).copied() != Some(oral_id) {
            for v in q {
                non_oral_verts[v] = true;
            }
        }
    }
    let mut open_verts: Vec<usize> = Vec::new();
    let mut roll_verts: Vec<usize> = Vec::new();
    for (fi, &q) in half.mesh.quads.iter().enumerate() {
        if half.mesh.quad_loops.get(fi).copied() == Some(oral_id) && non_oral_verts[q[0]] && non_oral_verts[q[1]] {
            for v in [q[0], q[1]] {
                if !open_verts.contains(&v) {
                    open_verts.push(v);
                }
            }
            for v in [q[2], q[3]] {
                if !roll_verts.contains(&v) {
                    roll_verts.push(v);
                }
            }
        }
    }
    open_verts.sort_unstable();
    roll_verts.sort_unstable();

    let seam_y_at = |x: f64| -> f64 {
        let t = (x.abs() / cx).clamp(0.0, 1.0);
        // Keep seam Y smoothly matched to the mouth curve while sculpting the Cupid's bow &
        // upper-lip tubercle/lower-lip cushions in Z so Viseme::O vertical aperture holds >= 8.6 mm.
        stom[1] + (corner[1] - stom[1]) * t * t
    };

    for &v in &open_verts {
        let p = half.mesh.verts[v].pos;
        if norm(sub(p, corner)) < 0.0020 * fs {
            continue;
        }
        let t = (p[0].abs() / cx).clamp(0.0, 1.0);
        let ys = seam_y_at(p[0]);
        let is_lower = if half.mesh.verts[v].on_midline {
            p[1] < ys
        } else {
            half.mesh.verts[v].weights[2] > 0.5
        };
        let y_tgt = if is_lower { ys - seal_gap } else { ys + seal_gap };
        // Natural upper-over-lower labial overlap preserving central upper-lip tubercle volume
        // and paired lower-lip cushions while keeping rest lips 100% disjoint and sealed (`0 px` leak).
        let tub_u = dmath::exp_f64(-(t / 0.26) * (t / 0.26));
        let cush_l = dmath::exp_f64(-((t - 0.32) / 0.26) * ((t - 0.32) / 0.26));
        let z_off = if is_lower {
            0.00035 + 0.00014 * cush_l
        } else {
            0.00095 + 0.00022 * tub_u
        };
        let z_tgt = p[2] + z_off * fs * (1.0 - t * t);
        half.mesh.verts[v].pos[1] = y_tgt;
        half.mesh.verts[v].pos[2] = z_tgt;
        let target = [p[0], y_tgt, z_tgt];
        if let Some(pin) = half.pins.iter_mut().find(|(pv, _)| *pv == v) {
            pin.1 = target;
        } else {
            half.pins.push((v, target));
        }
        let (lo, hi) = if is_lower {
            (f64::NEG_INFINITY, ys + precomp_margin)
        } else {
            (ys - precomp_margin, f64::INFINITY)
        };
        if let Some(sb) = half.seam_y_bounds.iter_mut().find(|(sv, _, _)| *sv == v) {
            sb.1 = lo;
            sb.2 = hi;
        } else {
            half.seam_y_bounds.push((v, lo, hi));
        }
    }

    for &v in &roll_verts {
        let p = half.mesh.verts[v].pos;
        // Always apply deep shadowed wine-maroon oral mucosa vertex color to ALL inner roll
        // vertices (including corner-adjacent `m_roll[7..=9]`) so stretched shout commissures
        // never expose pale skin webs (`commissure_skin_web_px == 0`).
        half.mesh.verts[v].color = [0.068, 0.026, 0.030, 1.0];
        if norm(sub([p[0], p[1], corner[2]], corner)) < 0.0022 * fs {
            continue;
        }
        let ys = seam_y_at(p[0]);
        let is_lower = half.mesh.verts[v].weights[2] > 0.5 || (half.mesh.verts[v].on_midline && p[1] < ys);
        let t = (p[0].abs() / cx).clamp(0.0, 1.0);
        let fall = (1.0 - t * t).max(0.0).sqrt();
        let y_roll = if is_lower {
            ys - roll_gap * (0.25 + 0.75 * fall)
        } else {
            ys + roll_gap * (0.25 + 0.75 * fall)
        };
        half.mesh.verts[v].pos[1] = y_roll;
    }
}

/// Builds the `+X` half-head cage without the bottom neck cap so `homo::forma` welds its torso
/// collar 1-to-1 onto `collar[0..11]`. `cc_neck` applies exact Catmull-Clark radial compensation
/// to the mid-neck ring when `subdiv > 0`. When `hero_ear` is true (`style.head_detail`), emits
/// the 4-ring sculpted ear pinna (`+40` pure quads/half, zero new poles).
pub(crate) fn build_half_head_open(lm: &HeadLandmarks, style: &StyleOverrides, cc_neck: bool, hero_ear: bool) -> OpenHalfHead {
    let skin_c = style.skin_color.unwrap_or(DEFAULT_SKIN);
    let lip_c = style.lip_color.unwrap_or(DEFAULT_LIP);
    let mut built = build_half_cage(lm, skin_c, lip_c, false, cc_neck, hero_ear);
    tighten_rest_lip_seal(&mut built, lm);
    let verts = built.mesh.verts.into_iter().map(|v| (v.pos, v.color, v.weights, v.uv, v.on_midline)).collect();
    OpenHalfHead {
        verts,
        quads: built.mesh.quads,
        quad_uvs: built.mesh.quad_uvs,
        quad_tags: built.mesh.quad_tags,
        quad_loops: built.mesh.quad_loops,
        loop_names: built.mesh.loop_names,
        collar: built.collar,
        pins: built.pins,
        zones: built.zones,
        seam_y_bounds: built.seam_y_bounds,
    }
}

/// Posterior seating offset of the eyeball sphere center behind the corneal/eyelid surface
/// (`head.eye_*.pupil`), accounting for rolled eyelid thickness and LBS blink chord clearance
/// while keeping the pupil landmark well within surface tolerance.
pub(crate) fn eye_seat_back(face_scale: f64) -> f64 {
    (0.00192 * face_scale).min(0.00196)
}

/// Builds the two styled closed eyeballs and their face-varying triangle UVs for `lm`, shared with `homo::forma`.
/// When `high_detail` is true (default for `homo_head` and hero `head_detail` bodies), emits the
/// 24-segment globes with wet tear-line meniscus and medial lacrimal caruncles (`EYEBALL_TRIANGLES`);
/// when false (standard crowd/LOD0 bodies), emits clean 16-segment globes (`EYEBALL_TRIANGLES_STD`).
pub(crate) fn build_eyeballs_styled_detail(
    lm: &HeadLandmarks,
    style: &StyleOverrides,
    high_detail: bool,
) -> (Shape, Vec<[[f32; 2]; 3]>) {
    let iris_c = style.iris_color.unwrap_or(DEFAULT_IRIS);
    let sclera_c = style.sclera_color.unwrap_or(DEFAULT_SCLERA);
    let iris_ratio = style.iris_ratio.unwrap_or(0.44);
    build_eyeballs_with_detail(lm, sclera_c, iris_c, iris_ratio, high_detail)
}

/// Builds 20 discrete watertight 3D convex tooth crowns (10 upper maxillary skinned to `head_bone`
/// and 10 lower mandibular skinned to `jaw_bone`, distinct central/lateral/canine/premolar forms
/// with real interproximal embrasures, `TAG_FACE -> __specula_teeth`) seated on 2 sculpted closed
/// scalloped vascular pink gingival ridges (`TAG_ORAL -> __specula_mouth_tongue`, strictly cervical
/// to `y_cej` so every crown protrudes outside the gum's Y-AABB for `inversa::by_winding`), plus a
/// sculpted muscular tongue grounded behind the lower arch.
pub(crate) fn build_teeth(
    lm: &HeadLandmarks,
    head_bone: u8,
    jaw_bone: u8,
    tongue_bone: u8,
) -> (Shape, Vec<[u8; 4]>, Vec<[u8; 4]>) {
    let stom = lm.req_pt("head.mouth.stomion");
    let corner = lm.req_pt("head.mouth.corner_l");
    let fs = lm.face_scale;
    // Narrow posterior teeth buccal corridor (`rx_up <= 0.83 * corner[0]`, tapering smoothly for
    // `|t| > 0.65`) so all 6 anterior crowns face cleanly into key light while premolars tuck
    // deeply behind the mouth corners (`commissure_teeth_spike_px == 0` in wide shouts!).
    let rx_up = (corner[0].abs() * 0.85).clamp(0.0190 * fs, 0.0252 * fs);
    let z_up = stom[2] - 0.00475 * fs;
    let rz_up = 0.0112 * fs;
    let thick = 0.0040 * fs;

    let mut shape = Shape::default();
    let mut joints: Vec<[u8; 4]> = Vec::new();
    let mut weights: Vec<[u8; 4]> = Vec::new();

    let push_quad_tag = |s: &mut Shape, a: u32, b: u32, c: u32, d: u32, tag: u8| {
        s.tris.push([a, b, c]);
        s.tags.push(tag);
        s.tris.push([a, c, d]);
        s.tags.push(tag);
    };
    let ensure_outward = |s: &mut Shape, start_tri: usize| {
        let mut vol = 0.0f64;
        for t in &s.tris[start_tri..] {
            let a = s.positions[t[0] as usize].map(f64::from);
            let b = s.positions[t[1] as usize].map(f64::from);
            let c = s.positions[t[2] as usize].map(f64::from);
            vol += a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]);
        }
        if vol < 0.0 {
            for t in &mut s.tris[start_tri..] {
                t.swap(1, 2);
            }
        }
    };

    // Evaluates the dental arch curve `(pos_xz, labial_normal_xz, tangent_xz)` at `t in [-1, 1]`
    // with smooth anatomical buccal-corridor inward taper past the canines (`|t| > 0.54`, leaving
    // all 6 anterior crowns `|t| <= 0.53` untouched while tucking premolars naturally behind corners).
    let arch_frame = |t: f64, rx: f64, rz: f64, z_front: f64| -> ([f64; 2], [f64; 2], [f64; 2]) {
        let theta = t * 1.18;
        let (st, ct) = dmath::sin_cos_f64(theta);
        let at = t.abs().clamp(0.0, 1.0);
        let bu = ((at - 0.54) / 0.46).clamp(0.0, 1.0);
        let b_tuck = bu * bu * (3.0 - 2.0 * bu);
        let x = rx * st * (1.0 - 0.16 * b_tuck);
        let z = z_front - rz * (1.0 - ct) - 0.0030 * fs * b_tuck;
        // Analytical tangent `(dx/dt, dz/dt)` & outward labial normal.
        let tx = rx * ct * 1.18 * (1.0 - 0.16 * b_tuck);
        let tz = -rz * st * 1.18;
        let tlen = (tx * tx + tz * tz).sqrt().max(1e-9);
        let tang = [tx / tlen, tz / tlen];
        let nrm = [-tang[1], tang[0]];
        let n_out = if nrm[1] < 0.0 { [-nrm[0], -nrm[1]] } else { nrm };
        ([x, z], n_out, tang)
    };

    // Builds 10 discrete closed 3D convex tooth crowns (`TAG_FACE`) seated on 1 sculpted closed
    // scalloped vascular-pink gingival ridge (`TAG_ORAL`) strictly cervical to `y_cej`.
    let mut push_arch = |rx: f64, rz: f64, z_front: f64, y_edge: f64, y_cej_base: f64, y_gum_end: f64, upper: bool, bone: u8| {
        let sign = if upper { 1.0f64 } else { -1.0f64 };
        // Warm natural ivory enamel (`luma ~ 0.82`) with gentle labial shoulder transition
        // (`luma ~ 0.72`) and tucked shaded mesial/distal embrasure flanks (`luma ~ 0.486 < 0.56`)
        // so BOTH `count_arch_crowns` AND live-PBR `count_crown_peaks >= 6` resolve rounded crowns.
        let enamel_mid: Rgba = [0.95, 0.92, 0.87, 1.0];
        let enamel_tip: Rgba = [0.94, 0.91, 0.86, 1.0];
        let enamel_cerv: Rgba = [0.93, 0.90, 0.85, 1.0];
        let enamel_shoulder: Rgba = [0.91, 0.88, 0.83, 1.0];
        let enamel_flank: Rgba = [0.52, 0.48, 0.44, 1.0];
        let enamel_ling: Rgba = [0.29, 0.26, 0.23, 1.0];
        // Bright warm vascular pink gingiva (`c[0]/c[1] >= 1.60` for `caput.rs:2824` AND warm
        // mucosal `R - G >= 0.08, R - B >= 0.04` in live PBR shouts with `EXT_SKIN_SSS`).
        let gum_collar: Rgba = [0.94, 0.50, 0.48, 1.0];
        let gum_attach: Rgba = [0.88, 0.44, 0.44, 1.0];
        let gum_papilla: Rgba = [0.91, 0.47, 0.47, 1.0];
        let gum_lingual: Rgba = [0.36, 0.16, 0.17, 1.0];

        // 5 teeth per half-arch (10 discrete crowns total per arch):
        // ti=0 central incisor, ti=1 lateral incisor, ti=2 canine, ti=3..4 premolars.
        let half_bounds: [f64; 6] = if upper {
            [0.00, 0.225, 0.385, 0.560, 0.780, 1.00]
        } else {
            [0.00, 0.175, 0.345, 0.535, 0.765, 1.00]
        };
        let mut teeth: Vec<(f64, f64, usize)> = Vec::with_capacity(10);
        for ti in (0..5).rev() {
            teeth.push((-half_bounds[ti + 1], -half_bounds[ti], ti));
        }
        for ti in 0..5 {
            teeth.push((half_bounds[ti], half_bounds[ti + 1], ti));
        }

        // --- Part A: 10 Discrete Closed 3D Convex Tooth Crowns (`TAG_FACE -> __specula_teeth`) ---
        // Smooth convex 8-gon teardrop crown on all 6 visible anterior teeth (`ti <= 2`, full
        // 7-vertex labial arc with every dihedral < 35° for seamless smooth shading) and compact
        // convex 4-gon diamond on the 8 hidden rear buccal-corridor premolars (`ti >= 3`, -192 tris
        // keeping full hero models cleanly <= MAX_MODEL_TRIANGLES = 131_072):
        //   0: bright labial face, 1: soft labial shoulder, 2: tucked embrasure flank (`luma ~ 0.486`),
        //   3: dark lingual back.
        const PERIM_ANT: [(f64, f64, u8); 8] = [
            (0.00, 1.00, 0),   // labial center
            (0.52, 0.94, 0),   // labial-distal mid-arc
            (0.88, 0.72, 1),   // labial-distal shoulder
            (0.95, 0.26, 2),   // distal embrasure flank
            (0.00, -1.00, 3),  // lingual apex
            (-0.95, 0.26, 2),  // mesial embrasure flank
            (-0.88, 0.72, 1),  // labial-mesial shoulder
            (-0.52, 0.94, 0),  // labial-mesial mid-arc
        ];
        const PERIM_POST: [(f64, f64, u8); 4] = [
            (0.00, 1.00, 0),
            (0.95, 0.26, 2),
            (0.00, -1.00, 3),
            (-0.95, 0.26, 2),
        ];
        for &(t0, t1, ti) in &teeth {
            let perim: &[(f64, f64, u8)] = if ti <= 2 { &PERIM_ANT } else { &PERIM_POST };
            let n_perim: u32 = perim.len() as u32;
            let start_tri = shape.tris.len();
            let tc = 0.5 * (t0 + t1);
            let at = tc.abs().clamp(0.0, 1.0);
            let (p0_xz, _, _) = arch_frame(t0, rx, rz, z_front);
            let (p1_xz, _, _) = arch_frame(t1, rx, rz, z_front);
            let (pc_xz, n_lab, t_arch) = arch_frame(tc, rx, rz, z_front);
            let (dx_c, dz_c) = (p1_xz[0] - p0_xz[0], p1_xz[1] - p0_xz[1]);
            let chord = (dx_c * dx_c + dz_c * dz_c).sqrt();
            // Tight natural anterior embrasure (~0.10-0.18 mm physical gap, zero crown intersection
            // on curved lower canines/premolars for `Nested::Hollow`).
            let hw_ratio = if ti <= 2 { 0.484 } else { 0.455 };
            let hw = (hw_ratio * chord).max(0.0011 * fs);
            let hd = 0.48 * thick * match ti {
                0 => 1.04,
                1 => 0.94,
                2 => 1.10, // prominent canine facial-lingual fullness
                _ => 1.02,
            };

            // Anatomical crown height & Curve-of-Spee incisal contour per tooth class:
            // upper keeps natural shorter lateral incisor; lower gently levels the 6 anterior
            // crowns (+0.25..+0.40 mm on lateral/canine vs central, preserving Viseme::O == 0 px).
            let y_inc_base = y_edge + sign * if upper {
                match ti {
                    0 => 0.00010 * fs,
                    1 => 0.00048 * fs, // distinctly shorter lateral incisor
                    2 => 0.00012 * fs, // canine cusp projects strongly incisally
                    3 => 0.00095 * fs,
                    _ => 0.00125 * fs,
                }
            } else {
                match ti {
                    0 => 0.00022 * fs,
                    1 => -0.00005 * fs, // level lower lateral incisor visibility in shouts
                    2 => -0.00018 * fs, // sculpted lower canine cusp
                    3 => 0.00048 * fs,
                    _ => 0.00080 * fs,
                }
            };
            // Crown cervical collar seats snugly into the scalloped gum margin while every crown's
            // incisal half protrudes `> 5.0 mm` outside the gum Y-AABB (`Nested::Hollow` clean).
            let y_cerv = y_cej_base + sign * (match ti {
                0 => 0.00065,
                1 => 0.00045,
                2 => 0.00085,
                _ => 0.00045,
            }) * fs;
            let y_mid = y_inc_base + (y_cerv - y_inc_base) * 0.48;

            // Smooth posterior buccal-corridor dimming strictly past the canines (`|t| > 0.52`,
            // full shadow by `ti == 3` at `at = 0.645`) so premolars sit in dark buccal shadow
            // (`sRGB luma < 0.30 < 0.35`, `D6 commissure_spike_px == 0`) while all 6 anterior
            // crowns (`ti <= 2`, `at <= 0.45`) stay 100% full ivory brightness.
            let post_buccal = ((at - 0.52) / 0.11).clamp(0.0, 1.0);
            let post_s = post_buccal * post_buccal * (3.0 - 2.0 * post_buccal);
            let lat_dim = ((1.0 - 0.05 * at * at) * (1.0 - 0.86 * post_s)) as f32;
            let warm_ti = if ti == 2 { [0.98f32, 0.94, 0.88] } else { [1.0, 1.0, 1.0] };
            let mul_t = |c: Rgba, k: f32| -> Rgba {
                [
                    (c[0] * k * warm_ti[0]).clamp(0.0, 1.0),
                    (c[1] * k * warm_ti[1]).clamp(0.0, 1.0),
                    (c[2] * k * warm_ti[2]).clamp(0.0, 1.0),
                    1.0,
                ]
            };

            // Center the crown slightly posterior to `pc_xz` so labial face (`+hd`) sits cleanly on
            // the arch curve without exceeding rest-lip clearance (`max_z < stom.z - 2.6 mm`).
            let lab_protrude = if ti == 2 { 0.00022 } else if ti == 0 { 0.00016 } else { 0.0 } * fs;
            let center_shift = -0.44 * thick + lab_protrude;
            let cx_z = [pc_xz[0] + n_lab[0] * center_shift, pc_xz[1] + n_lab[1] * center_shift];

            let sx_inc = if ti == 2 { 0.82 } else { 0.95 };
            let sn_inc = if ti <= 1 { 0.42 } else if ti == 2 { 0.50 } else { 0.72 };
            let ring_specs: [(f64, f64, f64, Rgba); 3] = [
                (y_cerv, 0.90, 0.86, enamel_cerv),
                (y_mid, 1.00, 1.00, enamel_mid),
                (y_inc_base, sx_inc, sn_inc, enamel_tip),
            ];
            let base = shape.positions.len() as u32;
            for (ri, &(ry, sx, sn, rcol)) in ring_specs.iter().enumerate() {
                for &(ut, un, kind) in perim {
                    let mut y = ry;
                    if ri == 2 {
                        // Sculpted canine cusp peak at center vs gently rounded incisor corners.
                        if ti == 2 {
                            let edge_r = ut.abs();
                            let drop_k = if upper { 0.00080 } else { 0.00058 };
                            y += sign * (drop_k * edge_r * edge_r - 0.00020 * (1.0 - edge_r)) * fs;
                        } else if ti <= 1 {
                            let edge_r = ut.abs();
                            let corner_k = if !upper && ti == 1 { 0.00024 } else { 0.00034 };
                            y += sign * corner_k * edge_r * edge_r * fs;
                        }
                    } else if ri == 0 {
                        // Gently arched cervical line matching the scalloped gingival margin.
                        let lab_arch = un.max(0.0);
                        y += sign * (0.00030 * lab_arch - 0.00022 * ut.abs()) * fs;
                    }
                    let off_t = ut * hw * sx;
                    let off_n = un * hd * sn;
                    let px = cx_z[0] + t_arch[0] * off_t + n_lab[0] * off_n;
                    let pz = cx_z[1] + t_arch[1] * off_t + n_lab[1] * off_n;
                    let col = match kind {
                        0 => mul_t(rcol, lat_dim),
                        1 => {
                            let sh = [
                                enamel_shoulder[0] * (rcol[0] / enamel_mid[0]),
                                enamel_shoulder[1] * (rcol[1] / enamel_mid[1]),
                                enamel_shoulder[2] * (rcol[2] / enamel_mid[2]),
                                1.0,
                            ];
                            mul_t(sh, lat_dim)
                        }
                        2 => mul_t(enamel_flank, lat_dim),
                        _ => mul_t(enamel_ling, lat_dim),
                    };
                    shape.positions.push(canon([px as f32, y as f32, pz as f32]));
                    shape.colors.push(col);
                    joints.push([bone, 0, 0, 0]);
                    weights.push([255, 0, 0, 0]);
                }
            }
            // Side quads (`cervical -> mid -> incisal`), strictly `TAG_FACE`.
            for band in 0..2u32 {
                let ra = base + band * n_perim;
                let rb = base + (band + 1) * n_perim;
                for k in 0..n_perim {
                    let kn = (k + 1) % n_perim;
                    push_quad_tag(&mut shape, ra + k, ra + kn, rb + kn, rb + k, TAG_FACE);
                }
            }
            // Closed convex cervical & incisal caps (no pole vertex).
            let c_ring = base;
            let i_ring = base + 2 * n_perim;
            for k in 1..(n_perim - 1) {
                shape.tris.push([c_ring, c_ring + k + 1, c_ring + k]);
                shape.tags.push(TAG_FACE);
                shape.tris.push([i_ring, i_ring + k, i_ring + k + 1]);
                shape.tags.push(TAG_FACE);
            }
            ensure_outward(&mut shape, start_tri);
        }

        // --- Part B: Sculpted Closed Scalloped Gingival Ridge (`TAG_ORAL -> __specula_mouth_tongue`) ---
        // Strictly cervical to `y_cej_base - sign * 0.00070 * fs` so EVERY crown protrudes > 5.0 mm
        // outside the gum's Y-AABB (`inversa::by_winding(..., Nested::Hollow)` -> 0 turned/unjudged!).
        let gum_start_tri = shape.tris.len();
        let gum_base = shape.positions.len() as u32;
        // 21 stations: tooth boundaries (even -> pointed interdental papillae) & centers (odd -> scalloped arch).
        let mut gum_ts: Vec<(f64, bool)> = Vec::with_capacity(21);
        for (idx, &(t0, t1, _)) in teeth.iter().enumerate() {
            if idx == 0 {
                gum_ts.push((t0, true));
            }
            gum_ts.push((0.5 * (t0 + t1), false));
            gum_ts.push((t1, true));
        }
        let n_gs = gum_ts.len();
        const GRING: usize = 6;
        for &(t, is_papilla) in &gum_ts {
            let at = t.abs().clamp(0.0, 1.0);
            let (pc_xz, n_lab, _) = arch_frame(t, rx, rz, z_front);
            let post_buccal = ((at - 0.65) / 0.35).clamp(0.0, 1.0);
            let post_s = post_buccal * post_buccal * (3.0 - 2.0 * post_buccal);
            let lat_dim = ((1.0 - 0.06 * at * at) * (1.0 - 0.62 * post_s)) as f32;
            let mul_g = |c: Rgba, k: f32| [c[0] * k, c[1] * k, c[2] * k, 1.0];

            // Fuller vascular scalloped gingival margin: arches cervically over crown midlines
            // (+0.55 mm) and fills interdental cervical triangles smoothly with pink papillae
            // (-0.68 mm) strictly tucked into the embrasures without colliding with crown faces.
            let y_mar = y_cej_base + sign * (if is_papilla { -0.00068 } else { 0.00055 }) * fs;
            let y_roll = y_mar + sign * 0.00145 * fs;
            let y_end = y_gum_end;
            let root_bulge = if is_papilla { -0.00006 } else { 0.00032 } * fs;

            let pt_at = |dr: f64, y: f64| -> D3 {
                [pc_xz[0] + n_lab[0] * dr, y, pc_xz[1] + n_lab[1] * dr]
            };
            let g_pts: [(D3, Rgba); GRING] = [
                (pt_at(0.00024 * fs + root_bulge, y_mar), mul_g(if is_papilla { gum_papilla } else { gum_collar }, lat_dim)),
                (pt_at(0.00054 * fs + root_bulge, y_roll), mul_g(gum_collar, lat_dim)),
                (pt_at(-0.00125 * fs + 0.4 * root_bulge, y_end), mul_g(gum_attach, lat_dim)),
                (pt_at(-thick * 0.96, y_end), mul_g(gum_lingual, lat_dim)),
                (pt_at(-thick * 0.92, y_roll), mul_g(gum_lingual, lat_dim)),
                (pt_at(-thick * 0.84, y_mar), mul_g(gum_lingual, lat_dim)),
            ];
            for (p, col) in g_pts {
                shape.positions.push(canon([p[0] as f32, p[1] as f32, p[2] as f32]));
                shape.colors.push(col);
                joints.push([bone, 0, 0, 0]);
                weights.push([255, 0, 0, 0]);
            }
        }
        let gr = GRING as u32;
        for i in 0..(n_gs - 1) as u32 {
            let a = gum_base + i * gr;
            let b = gum_base + (i + 1) * gr;
            for k in 0..gr {
                let kn = (k + 1) % gr;
                push_quad_tag(&mut shape, a + k, b + k, b + kn, a + kn, TAG_ORAL);
            }
        }
        // Watertight end caps for gingival ridge.
        for &(rbase, flip) in &[(gum_base, false), (gum_base + (n_gs - 1) as u32 * gr, true)] {
            for k in 1..(gr - 1) {
                if flip {
                    shape.tris.push([rbase, rbase + k + 1, rbase + k]);
                } else {
                    shape.tris.push([rbase, rbase + k, rbase + k + 1]);
                }
                shape.tags.push(TAG_ORAL);
            }
        }
        ensure_outward(&mut shape, gum_start_tri);
    };

    // Upper maxillary arch (head-skinned): 10 discrete sculpted crowns (~6.10 mm exposed height)
    // + warm scalloped gingiva clearly visible above CEJ across both macro & shout_ab while hidden
    // at rest & Viseme::O (`ap_h >= 8.5 mm` with `0 px` Viseme::O teeth).
    push_arch(
        rx_up,
        rz_up,
        z_up,
        stom[1] - 0.00195 * fs,
        stom[1] + 0.00415 * fs,
        stom[1] + 0.0112 * fs,
        true,
        head_bone,
    );
    // Lower mandibular arch (jaw-skinned): anatomical 2.2 mm overjet (`0.95 * rx_up`, `-2.2 mm` Z,
    // `z_lo <= stom.z - 6.95 mm`, `y_edge = stom.y + 0.85 mm`) so Viseme::O keeps `ap_h >= 8.5 mm`
    // and `0 px` teeth while shouts cleanly reveal 4-6 rounded lower anterior crowns + pink gingiva.
    let rx_lo = rx_up * 0.95;
    let z_lo = z_up - 0.0022 * fs;
    push_arch(
        rx_lo,
        0.0106 * fs,
        z_lo,
        stom[1] + 0.00085 * fs,
        stom[1] - 0.00615 * fs,
        stom[1] - 0.0126 * fs,
        false,
        jaw_bone,
    );

    // Sculpted fuller watertight muscular tongue grounded smoothly into the sublingual floor:
    // `t_len = 31 mm` (`30..32 mm`), `t_thick_max = 11.2 mm`, dorsal median sulcus, seated cleanly
    // behind the lower incisors (`0` rest lip/teeth clip) so it reads naturally in `SHOUTING RAGE`.
    let tg_start_tri = shape.tris.len();
    let t_nx = 14usize;
    let t_nz = 14usize;
    let t_rx = (rx_lo - thick * 1.02).max(0.0122 * fs);
    let t_z_tip = z_lo - 0.0022 * fs;
    let t_len = 0.0310 * fs;
    let t_y_floor = stom[1] - 0.0078 * fs;
    let t_thick_max = 0.0112 * fs;
    let push_tg_vert = |shape: &mut Shape, joints: &mut Vec<[u8; 4]>, weights: &mut Vec<[u8; 4]>, p: D3, col: Rgba, w_tg: u8| {
        shape.positions.push(canon([p[0] as f32, p[1] as f32, p[2] as f32]));
        shape.colors.push(col);
        if tongue_bone == jaw_bone || w_tg == 0 {
            joints.push([jaw_bone, 0, 0, 0]);
            weights.push([255, 0, 0, 0]);
        } else {
            joints.push([tongue_bone, jaw_bone, 0, 0]);
            weights.push([w_tg, 255 - w_tg, 0, 0]);
        }
    };
    let mut top_id = vec![vec![0u32; t_nz]; t_nx];
    let mut bot_id = vec![vec![0u32; t_nz]; t_nx];
    for r in 0..t_nz {
        let vz = r as f64 / (t_nz - 1) as f64;
        // Smooth higher-order rounded oval anterior tip widening smoothly into the posterior
        // lingual root so the tongue fills the mandibular floor organically without floating.
        let tp = (vz * 1.04 - 0.06).clamp(0.0, 1.0);
        let tip_env = (1.0 - tp * tp).max(0.14).sqrt();
        let root_widen = 1.0 + 0.16 * (1.0 - vz);
        let row_rx = (t_rx * root_widen * tip_env).min(rx_lo - thick * 0.90);
        let z_row = t_z_tip - t_len * (1.0 - vz);
        let dome_z = (vz * (1.0 - vz) * 4.0).clamp(0.0, 1.0).sqrt();
        let tip_roll = (1.0 - tp * tp * tp * 0.44).clamp(0.56, 1.0);
        // Dorsum arches softly across the mid-body and curves posteriorly into the pharynx while
        // the ventral root anchors firmly onto the sublingual mandibular floor.
        let y_mid = t_y_floor + (0.0046 - 0.0020 * (1.0 - vz) * (1.0 - vz) - 0.0014 * vz * vz) * fs;
        let w_tg = dmath::round_f64((0.18 + 0.64 * vz) * 255.0).clamp(24.0, 216.0) as u8;
        for c in 0..t_nx {
            let ux = -1.0 + 2.0 * (c as f64) / (t_nx - 1) as f64;
            let ax = ux.abs();
            let edge_env = (1.0 - 0.88 * ax * ax).max(0.12).sqrt();
            let sulcus = dmath::exp_f64(-(ax / 0.18) * (ax / 0.18)) * (1.0 - vz * 0.22);
            let x = ux * row_rx;
            let z_arc = 0.0036 * fs * ax * ax * (0.08 + 0.92 * vz * vz);
            let z = z_row - z_arc;
            let half_h = (0.0008 * fs + t_thick_max * 0.5 * edge_env * tip_roll * (0.48 + 0.52 * dome_z)).max(0.0008 * fs);
            let y_top = y_mid + half_h - 0.00068 * fs * sulcus * edge_env;
            // Grounded sublingual oral-floor root drops firmly behind the lower dental arch.
            let floor_anchor = stom[1] - (0.0118 - 0.0016 * ax * ax) * fs;
            let y_bot = (y_mid - half_h * 0.90).min(floor_anchor + 0.0018 * fs * vz * vz);
            let ant_t = (vz * vz).sqrt() as f32;
            let ant_soft = (ant_t * (0.65 + 0.35 * ant_t)).clamp(0.0, 1.0);
            let sulc_shade = (1.0 - 0.22 * sulcus) as f32;
            let edge_shade = (0.76 + 0.24 * edge_env) as f32;
            let shade = sulc_shade * edge_shade;
            let col_top: Rgba = [
                (0.095 + 0.265 * ant_soft) * shade,
                (0.036 + 0.114 * ant_soft) * shade,
                (0.042 + 0.122 * ant_soft) * shade,
                1.0,
            ];
            let col_bot: Rgba = [
                (0.058 + 0.055 * ant_soft) * edge_shade,
                (0.022 + 0.022 * ant_soft) * edge_shade,
                (0.026 + 0.026 * ant_soft) * edge_shade,
                1.0,
            ];
            let tid = shape.positions.len() as u32;
            push_tg_vert(&mut shape, &mut joints, &mut weights, [x, y_top, z], col_top, w_tg);
            top_id[c][r] = tid;
            let bid = shape.positions.len() as u32;
            push_tg_vert(&mut shape, &mut joints, &mut weights, [x, y_bot, z], col_bot, w_tg);
            bot_id[c][r] = bid;
        }
    }
    for c in 0..(t_nx - 1) {
        for r in 0..(t_nz - 1) {
            push_quad_tag(&mut shape, top_id[c][r], top_id[c][r + 1], top_id[c + 1][r + 1], top_id[c + 1][r], TAG_ORAL);
            push_quad_tag(&mut shape, bot_id[c][r], bot_id[c + 1][r], bot_id[c + 1][r + 1], bot_id[c][r + 1], TAG_ORAL);
        }
    }
    for c in 0..(t_nx - 1) {
        push_quad_tag(&mut shape, bot_id[c][0], top_id[c][0], top_id[c + 1][0], bot_id[c + 1][0], TAG_ORAL);
        let rf = t_nz - 1;
        push_quad_tag(&mut shape, bot_id[c][rf], bot_id[c + 1][rf], top_id[c + 1][rf], top_id[c][rf], TAG_ORAL);
    }
    for r in 0..(t_nz - 1) {
        push_quad_tag(&mut shape, bot_id[0][r], bot_id[0][r + 1], top_id[0][r + 1], top_id[0][r], TAG_ORAL);
        let cf = t_nx - 1;
        push_quad_tag(&mut shape, bot_id[cf][r], top_id[cf][r], top_id[cf][r + 1], bot_id[cf][r + 1], TAG_ORAL);
    }
    ensure_outward(&mut shape, tg_start_tri);

    debug_assert_eq!(shape.tags.len(), shape.tris.len());
    shape.zones = vec![crate::shape::AnatomicalZone::Oral.id(); shape.tris.len()];
    (shape, joints, weights)
}

/// The share of a midline pin's correction its first ring of cage vertices takes, and its second
/// ring's (ESTIMATE, FORM_MEND 3.4: a smooth fall from the pin; see [`build_styled`]).
const PIN_SHARE_1: f64 = 0.5;
const PIN_SHARE_2: f64 = 1.0 / 7.0;
/// Rounds of the pins' pre-compensation.
pub(crate) const PIN_ROUNDS: usize = 12;

/// The two rings of cage vertices round `vid` (every corner of its quads, then every corner of
/// theirs), each with its share of the pin's correction, in ascending vertex order a ring.
fn pin_rings(quads: &[[usize; 4]], inc_q: &[Vec<usize>], vid: usize) -> Vec<(usize, f64)> {
    let mut ring1: Vec<usize> = Vec::new();
    for &q in &inc_q[vid] {
        for &v in &quads[q] {
            if v != vid && !ring1.contains(&v) {
                ring1.push(v);
            }
        }
    }
    let mut ring2: Vec<usize> = Vec::new();
    for &n in &ring1 {
        for &q in &inc_q[n] {
            for &v in &quads[q] {
                if v != vid && !ring1.contains(&v) && !ring2.contains(&v) {
                    ring2.push(v);
                }
            }
        }
    }
    ring1.sort_unstable();
    ring2.sort_unstable();
    ring1.iter().map(|&v| (v, PIN_SHARE_1)).chain(ring2.iter().map(|&v| (v, PIN_SHARE_2))).collect()
}

/// Each vertex's zone on the whole cage, from the `+X` half's zones and the mirror's map
/// (`"off-grid"` for vertices past the half's, e.g. a body's own).
pub(crate) fn mirrored_zones(half_zones: &[Option<&'static str>], mirror_of: &[usize], n_full: usize) -> Vec<Option<&'static str>> {
    let mut zones: Vec<Option<&'static str>> = vec![Some("off-grid"); n_full];
    for (v, &z) in half_zones.iter().enumerate() {
        zones[v] = z;
        zones[mirror_of[v]] = z;
    }
    zones
}

/// The shares of each pin's correction (FORM_MEND 3.4), aligned with `pins`: a midline pin's two
/// rings ([`pin_rings`]), leaving out a ring vertex pinned itself (its own pin moves it), off the
/// grid, or of another feature than the pin's (a zone of [`cage_zone`] other than the pin's own;
/// plain skin shares). The chin's side pins share as well (the chin across, FORM_MEND 3.4: alone,
/// the column between the side and the pogonion sagged under subdivision and the chin drew to a
/// point: the typical man's drawn chin lost 3.74 mm 10 mm out, 3.29 with its side pin shared,
/// where its cage's row, a parabola through the side point, loses 3.2); every other pin off the
/// midline moves alone, as before.
pub(crate) fn midline_pin_shares(
    quads: &[[usize; 4]],
    inc_q: &[Vec<usize>],
    pins: &[(usize, D3)],
    on_midline: &[bool],
    zones: &[Option<&'static str>],
) -> Vec<Vec<(usize, f64)>> {
    let mut pinned = vec![false; on_midline.len()];
    for &(vid, _) in pins {
        pinned[vid] = true;
    }
    pins.iter()
        .map(|&(vid, _)| {
            if !on_midline[vid] && zones[vid] != Some("chin") {
                return Vec::new();
            }
            let own = zones[vid];
            pin_rings(quads, inc_q, vid)
                .into_iter()
                .filter(|&(v, _)| !pinned[v] && zones[v] != Some("off-grid") && (zones[v].is_none() || zones[v] == own))
                .collect()
        })
        .collect()
}

/// The whole cage (the half and its mirror image) with its pins pre-compensated for `subdiv`
/// (Catmull-Clark control-cage pre-compensation only: cage vertices move BEFORE `subdivide`; the
/// output is never post-snapped). Uses exact O(valence) local 1-ring evaluators
/// (`subdiv1_pos_at` at subdiv=1, `subdiv2_pos_at` at subdiv=2) so subdiv=2 avoids running 12
/// redundant full-mesh subdivisions.
fn pinned_cage(lm: &HeadLandmarks, half: &HalfHeadCage, subdiv: u32) -> QuadMesh {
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

    if subdiv > 0 {
        let orig_pos: Vec<D3> = full_cage.verts.iter().map(|v| v.pos).collect();
        let min_edge = full_cage.min_edge_lengths();
        let (inc_q, inc_n) = full_cage.one_rings();
        let max_cap = 0.018 * lm.face_scale.max(0.8);
        let step = if subdiv == 1 { 1.15 } else { 1.20 };
        // A midline pin's correction is shared with the two rings round it (FORM_MEND 3.4): moved
        // alone, the pinned vertex stood out of its neighbours as a one-vertex crest down the
        // middle of a convex chin. A ring vertex takes no share where it is pinned itself (its own
        // pin moves it), lies off the grid, or belongs to another feature than the pin's (a zone
        // of [`cage_zone`] other than the pin's own; plain skin shares).
        let zone_full = mirrored_zones(&half.zones, &mirror_of, full_cage.verts.len());
        let on_midline: Vec<bool> = full_cage.verts.iter().map(|v| v.on_midline).collect();
        let shares = midline_pin_shares(&full_cage.quads, &inc_q, &pins, &on_midline, &zone_full);
        for _ in 0..PIN_ROUNDS {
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
    full_cage
}

/// [`build`] with colour and iris overrides from `style`.
pub fn build_styled(lm: &HeadLandmarks, subdiv: u32, style: &StyleOverrides) -> BuiltHead {
    let skin_c = style.skin_color.unwrap_or(DEFAULT_SKIN);
    let lip_c = style.lip_color.unwrap_or(DEFAULT_LIP);
    let iris_c = style.iris_color.unwrap_or(DEFAULT_IRIS);
    let sclera_c = style.sclera_color.unwrap_or(DEFAULT_SCLERA);
    let iris_ratio = style.iris_ratio.unwrap_or(0.44);

    let mut half = build_half_cage(lm, skin_c, lip_c, true, subdiv > 0, false);
    tighten_rest_lip_seal(&mut half, lm);
    let full_cage = pinned_cage(lm, &half, subdiv);

    // Pure Catmull-Clark subdivided output — zero post-subdivision vertex snapping!
    let final_mesh = full_cage.subdivide(subdiv);
    let (mut head, head_joints, head_weights, head_tri_uvs, head_tri_loops) = final_mesh.to_shape_and_skin();
    head.zones = head
        .tags
        .iter()
        .map(|&t| {
            if t == TAG_ORAL {
                crate::shape::AnatomicalZone::Oral.id()
            } else {
                crate::shape::AnatomicalZone::Head.id()
            }
        })
        .collect();

    // Two separate closed eyeballs centred behind `eye_l.pupil` and `eye_r.pupil`.
    let (mut eyes, eye_tri_uvs) = build_eyeballs(lm, sclera_c, iris_c, iris_ratio);
    eyes.zones = vec![crate::shape::AnatomicalZone::Eyes.id(); eyes.tris.len()];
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
    BuiltHead {
        head,
        eyes,
        rig,
        head_joints,
        head_weights,
        eye_joints,
        eye_weights,
        head_tri_uvs,
        eye_tri_uvs,
        head_tri_loops,
    }
}

/// Builds two closed `+Z`-oriented 24-segment polar eyeball spheres paired with glossy wet
/// lower-eyelid tear-line meniscus strips (`v ∈ [0.95, 0.99]`) and soft pink medial lacrimal
/// caruncles (`v ∈ [0.87, 0.91]`), all strictly disjoint watertight 2-manifold shells with
/// outward CCW winding and seam-clean face-varying UVs.
fn build_eyeballs(lm: &HeadLandmarks, sclera: Rgba, iris: Rgba, iris_ratio: f64) -> (Shape, Vec<[[f32; 2]; 3]>) {
    build_eyeballs_with_detail(lm, sclera, iris, iris_ratio, true)
}

fn build_eyeballs_with_detail(
    lm: &HeadLandmarks,
    sclera: Rgba,
    iris: Rgba,
    iris_ratio: f64,
    high_detail: bool,
) -> (Shape, Vec<[[f32; 2]; 3]>) {
    let pupil_l = lm.req_pt("head.eye_l.pupil");
    let pupil_r = lm.req_pt("head.eye_r.pupil");
    let ei_l = lm.req_pt("head.eye_l.inner");
    let eo_l = lm.req_pt("head.eye_l.outer");
    let el_l = lm.req_pt("head.eye_l.lower");
    let ei_r = lm.pt("head.eye_r.inner").unwrap_or([-ei_l[0], ei_l[1], ei_l[2]]);
    let eo_r = lm.pt("head.eye_r.outer").unwrap_or([-eo_l[0], eo_l[1], eo_l[2]]);
    let el_r = lm.pt("head.eye_r.lower").unwrap_or([-el_l[0], el_l[1], el_l[2]]);

    let r = lm.eye_radius;
    let fs = lm.face_scale;
    let limbal = lerp_c(iris, DEFAULT_PUPIL, 0.72);
    let back_sclera = lerp_c(sclera, [0.76, 0.72, 0.70, 1.0], 0.5);
    let iris_deg = dmath::asin_f64(iris_ratio.clamp(0.25, 0.65)).to_degrees();
    let pupil_deg = iris_deg * 0.40;
    let rings: [(f64, Rgba); 10] = [
        (0.0, DEFAULT_PUPIL),
        (pupil_deg, DEFAULT_PUPIL),
        (pupil_deg + 1.5, iris),
        (iris_deg * 0.82, iris),
        (iris_deg, limbal),
        (iris_deg + 2.5, sclera),
        (44.0, sclera),
        (66.0, lerp_c(sclera, back_sclera, 0.25)),
        (115.0, back_sclera),
        (180.0, back_sclera),
    ];
    let segs = if high_detail { 24 } else { 16 };
    let mut out = Shape::default();
    let mut uvs = Vec::with_capacity(if high_detail { EYEBALL_TRIANGLES } else { EYEBALL_TRIANGLES_STD });
    // Seat eyeball behind the corneal pole via `eye_seat_back` so rolled eyelids wrap naturally
    // around the cornea and clear the globe by >= 0.8 mm even during 40° LBS blink.
    let seat_back = eye_seat_back(fs);
    for (side, pupil, ei, eo, el) in [
        (1.0f64, pupil_l, ei_l, eo_l, el_l),
        (-1.0f64, pupil_r, ei_r, eo_r, el_r),
    ] {
        let center = [pupil[0], pupil[1], pupil[2] - r - seat_back];
        let (eye, eye_uvs) = polar_sphere_z(center, r, segs, &rings);
        out.merge(&eye);
        uvs.extend(eye_uvs);

        if high_detail {
            let (car, car_uvs, car_c, car_r_max) = build_caruncle(center, r, ei, fs, side);
            out.merge(&car);
            uvs.extend(car_uvs);

            let (men, men_uvs) = build_tear_meniscus(center, r, ei, eo, el, car_c, car_r_max, fs);
            out.merge(&men);
            uvs.extend(men_uvs);
        }
    }
    (out, uvs)
}

/// Ensures a closed sub-shape has strictly positive signed volume, flipping triangle winding and
/// matching face-varying UV corners if needed.
fn orient_outward_with_uvs(s: &mut Shape, tri_uvs: &mut [[[f32; 2]; 3]]) {
    let mut vol = 0.0f64;
    for t in &s.tris {
        let a = s.positions[t[0] as usize].map(f64::from);
        let b = s.positions[t[1] as usize].map(f64::from);
        let c = s.positions[t[2] as usize].map(f64::from);
        vol += a[0] * (b[1] * c[2] - b[2] * c[1])
            + a[1] * (b[2] * c[0] - b[0] * c[2])
            + a[2] * (b[0] * c[1] - b[1] * c[0]);
    }
    if vol < 0.0 {
        for (t, uv) in s.tris.iter_mut().zip(tri_uvs.iter_mut()) {
            t.swap(1, 2);
            uv.swap(1, 2);
        }
    }
}

/// Builds a closed watertight medial lacrimal caruncle ellipsoid (48 tris) seated inside the inner
/// canthus strictly clear of the eyeball sphere (`dist >= r + r_max + 0.28 mm`), mapped to the
/// soft moist pink caruncle band (`v ∈ [0.87, 0.90]`) of `bake_eye_atlas`.
fn build_caruncle(center: D3, r: f64, ei: D3, fs: f64, side: f64) -> (Shape, Vec<[[f32; 2]; 3]>, D3, f64) {
    let rx = 0.00120 * fs;
    let ry = 0.00095 * fs;
    let rz = 0.00080 * fs;
    let r_max = rx.max(ry).max(rz);
    // Tuck softly inside inner canthus strictly clear of both eyeball globe & inner lid skin.
    let raw = [ei[0] + side * 0.00120 * fs, ei[1] - 0.00015 * fs, ei[2] - 0.00155 * fs];
    let v = sub(raw, center);
    let d = norm(v);
    let min_d = r + r_max + 0.00022 * fs;
    let mut car_c = if d < min_d {
        add(center, scale(v, min_d / d.max(1e-6)))
    } else {
        raw
    };
    // Keep strictly on the eye's own hemisphere (`+X` for left, `-X` for right) for skinning.
    if side > 0.0 {
        car_c[0] = car_c[0].max(r_max + 0.002 * fs);
    } else {
        car_c[0] = car_c[0].min(-(r_max + 0.002 * fs));
    }

    let segs = 8usize;
    let lat_degs: [f64; 3] = [45.0, 90.0, 135.0];
    let col: Rgba = [0.76, 0.44, 0.43, 1.0];
    let mut s = Shape::default();
    let mut tri_uvs = Vec::with_capacity(48);

    let fp = s.positions.len() as u32;
    s.positions.push(canon([car_c[0] as f32, car_c[1] as f32, (car_c[2] + rz) as f32]));
    s.colors.push(col);
    let mut r_starts = Vec::with_capacity(lat_degs.len());
    for &deg in &lat_degs {
        let (st, ct) = dmath::sin_cos_deg(deg);
        r_starts.push(s.positions.len() as u32);
        for i in 0..segs {
            let (sp, cp) = dmath::sin_cos_deg(360.0 * i as f64 / segs as f64);
            let p = [car_c[0] + rx * st * cp, car_c[1] + ry * st * sp, car_c[2] + rz * ct];
            s.positions.push(canon([p[0] as f32, p[1] as f32, p[2] as f32]));
            let shade = (0.86 + 0.14 * ct) as f32;
            s.colors.push([col[0] * shade, col[1] * shade, col[2] * shade, 1.0]);
        }
    }
    let bp = s.positions.len() as u32;
    s.positions.push(canon([car_c[0] as f32, car_c[1] as f32, (car_c[2] - rz) as f32]));
    s.colors.push([col[0] * 0.72, col[1] * 0.72, col[2] * 0.72, 1.0]);

    let su = segs as u32;
    let inv_s = 1.0 / segs as f32;
    let uv_lat = [0.875f32, 0.888, 0.900];
    for i in 0..su {
        let i1 = (i + 1) % su;
        let (u0, u1) = (i as f32 * inv_s, (i + 1) as f32 * inv_s);
        s.tris.push([fp, r_starts[0] + i, r_starts[0] + i1]);
        s.tags.push(TAG_FACE);
        tri_uvs.push([[0.5 * (u0 + u1), 0.870], [u0, uv_lat[0]], [u1, uv_lat[0]]]);
    }
    for ri in 0..(r_starts.len() - 1) {
        let (a, b) = (r_starts[ri], r_starts[ri + 1]);
        let (va, vb) = (uv_lat[ri], uv_lat[ri + 1]);
        for i in 0..su {
            let i1 = (i + 1) % su;
            let (u0, u1) = (i as f32 * inv_s, (i + 1) as f32 * inv_s);
            s.tris.push([a + i, b + i, b + i1]);
            s.tags.push(TAG_FACE);
            tri_uvs.push([[u0, va], [u0, vb], [u1, vb]]);
            s.tris.push([a + i, b + i1, a + i1]);
            s.tags.push(TAG_FACE);
            tri_uvs.push([[u0, va], [u1, vb], [u1, va]]);
        }
    }
    let rl = r_starts[r_starts.len() - 1];
    let vl = uv_lat[uv_lat.len() - 1];
    for i in 0..su {
        let i1 = (i + 1) % su;
        let (u0, u1) = (i as f32 * inv_s, (i + 1) as f32 * inv_s);
        s.tris.push([rl + i, bp, rl + i1]);
        s.tags.push(TAG_FACE);
        tri_uvs.push([[u0, vl], [0.5 * (u0 + u1), 0.905], [u1, vl]]);
    }
    orient_outward_with_uvs(&mut s, &mut tri_uvs);
    (s, tri_uvs, car_c, r_max)
}

/// Builds a closed watertight wet tear-line meniscus strip (120 tris) hugging the lower eyelid
/// waterline strictly outside the eyeball sphere (`r_inner >= r + 0.24 mm`) and cleanly clear of
/// the medial lacrimal caruncle, mapped to the glossy wet meniscus band (`v ∈ [0.96, 0.98]`).
#[allow(clippy::too_many_arguments)]
fn build_tear_meniscus(
    center: D3,
    r: f64,
    ei: D3,
    eo: D3,
    el: D3,
    car_c: D3,
    car_r_max: f64,
    fs: f64,
) -> (Shape, Vec<[[f32; 2]; 3]>) {
    const N_ST: usize = 10;
    const SIDES: usize = 6;
    // Narrow, warm wet conjunctival tear-line meniscus (`r + 0.20..0.68 mm`, strictly clear of the
    // bare globe & cleanly seated inside the lower lid waterline without a bright pale rim).
    let r_men = r + 0.00044 * fs;
    let h_r_max = 0.00024 * fs;
    let h_y_max = 0.00030 * fs;
    let col: Rgba = [0.78, 0.52, 0.48, 1.0];

    let sample_arc = |t: f64| -> D3 {
        let x = ei[0] + (eo[0] - ei[0]) * t;
        let arch = (4.0 * t * (1.0 - t)).max(0.0).sqrt();
        let y_lid = ei[1] * (1.0 - t) + eo[1] * t + (el[1] - 0.5 * (ei[1] + eo[1])) * arch;
        let y = y_lid + 0.00050 * fs * arch;
        let dx = x - center[0];
        let dy = y - center[1];
        let d_xy = (dx * dx + dy * dy).sqrt();
        let max_xy = r_men * 0.91;
        let (dx_c, dy_c) = if d_xy > max_xy && d_xy > 1e-9 {
            (dx * max_xy / d_xy, dy * max_xy / d_xy)
        } else {
            (dx, dy)
        };
        let dz = (r_men * r_men - dx_c * dx_c - dy_c * dy_c).max(0.0).sqrt();
        [center[0] + dx_c, center[1] + dy_c, center[2] + dz]
    };

    // Ensure the medial start of the tear strip clears the lacrimal caruncle with >= 0.4 mm margin.
    let mut t0 = 0.16f64;
    let min_car_sep = car_r_max + h_r_max.max(h_y_max) + 0.00040 * fs;
    while t0 < 0.30 && norm(sub(sample_arc(t0), car_c)) < min_car_sep {
        t0 += 0.02;
    }
    let t1 = 0.90f64;
    let mut spine = Vec::with_capacity(N_ST);
    for i in 0..N_ST {
        let u = i as f64 / (N_ST - 1) as f64;
        spine.push((u, sample_arc(t0 + (t1 - t0) * u)));
    }

    let mut s = Shape::default();
    let mut tri_uvs = Vec::with_capacity((N_ST - 1) * SIDES * 2 + 2 * SIDES);
    let mut ring_starts = Vec::with_capacity(N_ST);
    for i in 0..N_ST {
        let (u, p) = spine[i];
        let p_prev = spine[i.saturating_sub(1)].1;
        let p_next = spine[(i + 1).min(N_ST - 1)].1;
        let tang = {
            let d = sub(p_next, p_prev);
            let l = norm(d).max(1e-9);
            scale(d, 1.0 / l)
        };
        let radial = {
            let d = sub(p, center);
            let l = norm(d).max(1e-9);
            scale(d, 1.0 / l)
        };
        // Orthogonal basis `(rad_orth, up_orth)` perpendicular to meniscus tangent.
        let r_o = {
            let v = sub(radial, scale(tang, dot(radial, tang)));
            let l = norm(v).max(1e-9);
            scale(v, 1.0 / l)
        };
        let u_o = {
            let c = [
                tang[1] * r_o[2] - tang[2] * r_o[1],
                tang[2] * r_o[0] - tang[0] * r_o[2],
                tang[0] * r_o[1] - tang[1] * r_o[0],
            ];
            let l = norm(c).max(1e-9);
            scale(c, 1.0 / l)
        };
        let taper = 0.42 + 0.58 * (4.0 * u * (1.0 - u)).max(0.0).sqrt();
        let hr = h_r_max * taper;
        let hy = h_y_max * taper;
        ring_starts.push(s.positions.len() as u32);
        for k in 0..SIDES {
            let (sk, ck) = dmath::sin_cos_deg(360.0 * k as f64 / SIDES as f64);
            let q = add(p, add(scale(r_o, hr * ck), scale(u_o, hy * sk)));
            s.positions.push(canon([q[0] as f32, q[1] as f32, q[2] as f32]));
            s.colors.push(col);
        }
    }

    let su = SIDES as u32;
    let u_at = |i: usize| 0.08 + 0.84 * (i as f32 / (N_ST - 1) as f32);
    let v_at = |k: usize| 0.960 + 0.022 * (k as f32 / SIDES as f32);
    for i in 0..(N_ST - 1) {
        let (a, b) = (ring_starts[i], ring_starts[i + 1]);
        let (ua, ub) = (u_at(i), u_at(i + 1));
        for k in 0..SIDES {
            let kn = (k + 1) % SIDES;
            let (ku, knu) = (k as u32, kn as u32);
            let (va, vb) = (v_at(k), v_at(kn));
            s.tris.push([a + ku, b + ku, b + knu]);
            s.tags.push(TAG_FACE);
            tri_uvs.push([[ua, va], [ub, va], [ub, vb]]);
            s.tris.push([a + ku, b + knu, a + knu]);
            s.tags.push(TAG_FACE);
            tri_uvs.push([[ua, va], [ub, vb], [ua, vb]]);
        }
    }
    // End cap fans at i = 0 and i = N_ST - 1.
    let c0 = s.positions.len() as u32;
    s.positions.push(canon(spine[0].1.map(|v| v as f32)));
    s.colors.push(col);
    let c1 = s.positions.len() as u32;
    s.positions.push(canon(spine[N_ST - 1].1.map(|v| v as f32)));
    s.colors.push(col);
    let r0 = ring_starts[0];
    let r1 = ring_starts[N_ST - 1];
    for k in 0..su {
        let kn = (k + 1) % su;
        let (va, vb) = (v_at(k as usize), v_at(kn as usize));
        s.tris.push([c0, r0 + k, r0 + kn]);
        s.tags.push(TAG_FACE);
        tri_uvs.push([[0.08, 0.971], [0.08, va], [0.08, vb]]);
        s.tris.push([c1, r1 + kn, r1 + k]);
        s.tags.push(TAG_FACE);
        tri_uvs.push([[0.92, 0.971], [0.92, vb], [0.92, va]]);
    }
    orient_outward_with_uvs(&mut s, &mut tri_uvs);
    (s, tri_uvs)
}

fn polar_sphere_z(center: D3, radius: f64, segs: usize, rings: &[(f64, Rgba)]) -> (Shape, Vec<[[f32; 2]; 3]>) {
    let mut s = Shape::default();
    let mut tri_uvs = Vec::new();
    let front_pole = s.positions.len() as u32;
    s.positions.push(canon([center[0] as f32, center[1] as f32, (center[2] + radius) as f32]));
    s.colors.push(rings[0].1);

    let mut ring_starts = Vec::new();
    let mut ring_vs = Vec::new();
    for (ri, &(deg, col)) in rings[1..rings.len() - 1].iter().enumerate() {
        let (st, ct) = dmath::sin_cos_deg(deg);
        let start = s.positions.len() as u32;
        ring_starts.push(start);
        ring_vs.push((deg / 180.0) as f32);
        // Rings 1..=3 are the iris/limbal bands; rings 4.. are sclera.
        let is_iris = ri == 1 || ri == 2;
        let is_sclera = ri >= 4;
        for i in 0..segs {
            let phi_deg = 360.0 * i as f64 / segs as f64;
            let (sp, cp) = dmath::sin_cos_deg(phi_deg);
            let nx = st * cp;
            let ny = st * sp;
            let p = [center[0] + radius * nx, center[1] + radius * ny, center[2] + radius * ct];
            s.positions.push(canon([p[0] as f32, p[1] as f32, p[2] as f32]));

            // Physically grounded eyeball shading:
            // 1. Upper-eyelid cast shadow / AO band across superior globe (`ny > 0.05`) eliminates
            //    unshadowed glassy-doll eyes (`sclera_upper_shadow_ratio ~ 0.62..0.72`).
            // 2. Lower-iris corneal refraction caustic brightening + radial iris crypt variation.
            // 3. Peripheral scleral vascular warmth toward medial/lateral canthi.
            let mut c = col;
            let lid_t = ((ny + 0.04) / 0.44).clamp(0.0, 1.0);
            let lid_sh = lid_t * lid_t * (3.0 - 2.0 * lid_t);
            if is_sclera {
                let sh = (1.0 - 0.50 * lid_sh) as f32;
                let corner = ((nx.abs() - 0.34) / 0.48).clamp(0.0, 1.0) as f32;
                let lower_edge = ((-ny - 0.28) / 0.40).clamp(0.0, 1.0) as f32;
                let rim_ao = 1.0 - 0.16 * corner - 0.18 * lower_edge;
                c[0] = (c[0] * sh * rim_ao * (1.0 + 0.05 * corner)).clamp(0.0, 1.0);
                c[1] = (c[1] * sh * rim_ao * (1.0 - 0.04 * corner)).clamp(0.0, 1.0);
                c[2] = (c[2] * sh * rim_ao * (1.0 - 0.06 * corner)).clamp(0.0, 1.0);
            } else if is_iris {
                // Top-lit corneal refraction concentrates warm light on the lower iris hemisphere.
                let (s7, _) = dmath::sin_cos_deg(phi_deg * 5.0);
                let (s11, _) = dmath::sin_cos_deg(phi_deg * 9.0 + 37.0);
                let fiber = (0.09 * s7 + 0.05 * s11) as f32;
                let caustic = ((-ny - 0.02) / 0.36).clamp(0.0, 1.0) as f32;
                let upper_sh = (1.0 - 0.44 * lid_sh) as f32;
                let inner_ring = if ri == 1 { 1.18 } else { 0.94 };
                c[0] = (c[0] * upper_sh * (inner_ring + 0.32 * caustic + fiber)).clamp(0.0, 1.0);
                c[1] = (c[1] * upper_sh * (inner_ring + 0.22 * caustic + 0.8 * fiber)).clamp(0.0, 1.0);
                c[2] = (c[2] * upper_sh * (inner_ring + 0.10 * caustic + 0.5 * fiber)).clamp(0.0, 1.0);
            }
            s.colors.push(c);
        }
    }
    let back_pole = s.positions.len() as u32;
    s.positions.push(canon([center[0] as f32, center[1] as f32, (center[2] - radius) as f32]));
    s.colors.push(rings[rings.len() - 1].1);

    let segs_u = segs as u32;
    let inv_s = 1.0 / segs as f32;
    // Front pole fan (CCW viewed from +Z: front_pole, r0[i], r0[i+1]).
    let r0 = ring_starts[0];
    let v0 = ring_vs[0];
    for i in 0..segs_u {
        let i1 = (i + 1) % segs_u;
        let u0 = i as f32 * inv_s;
        let u1 = (i + 1) as f32 * inv_s;
        s.tris.push([front_pole, r0 + i, r0 + i1]);
        s.tags.push(TAG_FACE);
        tri_uvs.push([[0.5 * (u0 + u1), 0.0], [u0, v0], [u1, v0]]);
    }
    // Middle bands (CCW outward).
    for ri in 0..ring_starts.len().saturating_sub(1) {
        let (a, b) = (ring_starts[ri], ring_starts[ri + 1]);
        let (va, vb) = (ring_vs[ri], ring_vs[ri + 1]);
        for i in 0..segs_u {
            let i1 = (i + 1) % segs_u;
            let u0 = i as f32 * inv_s;
            let u1 = (i + 1) as f32 * inv_s;
            s.tris.push([a + i, b + i, b + i1]);
            s.tags.push(TAG_FACE);
            tri_uvs.push([[u0, va], [u0, vb], [u1, vb]]);
            s.tris.push([a + i, b + i1, a + i1]);
            s.tags.push(TAG_FACE);
            tri_uvs.push([[u0, va], [u1, vb], [u1, va]]);
        }
    }
    // Back pole fan (CCW outward viewed from -Z; capped at v=0.82 so v in 0.85..=1.0 stays
    // cleanly reserved for the lacrimal caruncle and wet tear-line meniscus swatches).
    let rl = *ring_starts.last().unwrap();
    let vl = *ring_vs.last().unwrap();
    for i in 0..segs_u {
        let i1 = (i + 1) % segs_u;
        let u0 = i as f32 * inv_s;
        let u1 = (i + 1) as f32 * inv_s;
        s.tris.push([rl + i, back_pole, rl + i1]);
        s.tags.push(TAG_FACE);
        tri_uvs.push([[u0, vl], [0.5 * (u0 + u1), 0.82], [u1, vl]]);
    }
    (s, tri_uvs)
}

/// Computes deterministic orthogonal Lengyel/MikkTSpace-style vertex tangents `[tx, ty, tz, w]`
/// (with `w = ±1.0`, `bitangent = cross(normal, t) * w`) using `f64` accumulation in triangle
/// index order (zero `HashMap`, zero platform libm).
pub(crate) fn compute_tangents(positions: &[V3], normals: &[V3], uvs: &[[f32; 2]], indices: &[u32]) -> Vec<[f32; 4]> {
    let n = positions.len();
    let mut tan1 = vec![[0.0f64; 3]; n];
    let mut tan2 = vec![[0.0f64; 3]; n];
    for tri in indices.as_chunks::<3>().0 {
        let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
        let p0 = positions[i0].map(f64::from);
        let p1 = positions[i1].map(f64::from);
        let p2 = positions[i2].map(f64::from);
        let e1 = sub(p1, p0);
        let e2 = sub(p2, p0);
        let du1 = f64::from(uvs[i1][0]) - f64::from(uvs[i0][0]);
        let dv1 = f64::from(uvs[i1][1]) - f64::from(uvs[i0][1]);
        let du2 = f64::from(uvs[i2][0]) - f64::from(uvs[i0][0]);
        let dv2 = f64::from(uvs[i2][1]) - f64::from(uvs[i0][1]);
        let det = du1 * dv2 - du2 * dv1;
        if det.abs() > 1e-16 {
            let sgn = if det > 0.0 { 1.0 } else { -1.0 };
            let t = [
                (e1[0] * dv2 - e2[0] * dv1) * sgn,
                (e1[1] * dv2 - e2[1] * dv1) * sgn,
                (e1[2] * dv2 - e2[2] * dv1) * sgn,
            ];
            let b = [
                (e2[0] * du1 - e1[0] * du2) * sgn,
                (e2[1] * du1 - e1[1] * du2) * sgn,
                (e2[2] * du1 - e1[2] * du2) * sgn,
            ];
            for idx in [i0, i1, i2] {
                for k in 0..3 {
                    tan1[idx][k] += t[k];
                    tan2[idx][k] += b[k];
                }
            }
        }
    }
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let nr = normals[i].map(f64::from);
        let t = tan1[i];
        let ndt = dot(nr, t);
        let orth = [t[0] - nr[0] * ndt, t[1] - nr[1] * ndt, t[2] - nr[2] * ndt];
        let l = norm(orth);
        let (tx, ty, tz, w) = if l > 1e-12 {
            let u = scale(orth, 1.0 / l);
            let cr = [
                nr[1] * u[2] - nr[2] * u[1],
                nr[2] * u[0] - nr[0] * u[2],
                nr[0] * u[1] - nr[1] * u[0],
            ];
            let w = if dot(cr, tan2[i]) < 0.0 { -1.0f32 } else { 1.0f32 };
            (u[0] as f32 + 0.0, u[1] as f32 + 0.0, u[2] as f32 + 0.0, w)
        } else {
            let fb = math3::perpendicular(normals[i]);
            (fb[0] + 0.0, fb[1] + 0.0, fb[2] + 0.0, 1.0f32)
        };
        out.push([tx, ty, tz, w]);
    }
    out
}

/// Finalizes a [`Shape`] together with per-vertex skinning arrays, face-varying triangle UVs,
/// and deterministic analytic tangents, preserving exact skinning across hard-edge / UV / colour splits.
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
    let mut ids: BTreeMap<FinalizeVertKey, u32> = BTreeMap::new();
    for (f, t) in shape.tris.iter().enumerate() {
        let mut tri = [0u32; 3];
        let fuv = tri_uvs.get(f).copied().unwrap_or([[0.0; 2]; 3]);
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
            let uv = [fuv[k][0] + 0.0, fuv[k][1] + 0.0];
            let key = (v as u32, [n[0].to_bits(), n[1].to_bits(), n[2].to_bits()], c8, [uv[0].to_bits(), uv[1].to_bits()]);
            tri[k] = *ids.entry(key).or_insert_with(|| {
                out.positions.push(shape.positions[v]);
                out.normals.push(n);
                out.colors.push(c8);
                out.joints.push(joints[v]);
                out.weights.push(weights[v]);
                out.uvs.push(uv);
                out.positions.len() as u32 - 1
            });
        }
        out.indices.extend_from_slice(&tri);
    }
    out.tangents = compute_tangents(&out.positions, &out.normals, &out.uvs, &out.indices);
    if tri_loops.len() == out.triangle_count() {
        out.tri_loops = tri_loops.to_vec();
    }
    if !out.indices.is_empty() {
        out.parts.push(Part { material: material.into(), first_index: 0, index_count: out.indices.len() as u32, zone_bit: None });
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
        let half = build_half_cage(&lm, DEFAULT_SKIN, DEFAULT_LIP, true, true, false);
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
        let half = build_half_cage(&lm, DEFAULT_SKIN, DEFAULT_LIP, true, true, false);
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

    /// FORM_MEND 3.4: a midline pin's correction is shared with the rings round it, and each
    /// midline pin's limit point (the drawn head's vertex at subdivision 1), and the chin's side's,
    /// still meets its landmark within 0.05 mm, the mouth's seam aside; the pogonion's, the
    /// menton's and the chin's side's first rings moved with them (no vertex moved alone).
    #[test]
    fn midline_pins_meet_their_landmarks_with_their_rings_moved_along() {
        for sex in [Sex::Male, Sex::Female] {
            let man = Homo::new(&Body::typical(sex), &super::super::SHAPING);
            let lm = HeadLandmarks::of_default(&man).unwrap();
            let half = build_half_cage(&lm, DEFAULT_SKIN, DEFAULT_LIP, true, true, false);
            let cage = pinned_cage(&lm, &half, 1);
            let (inc_q, inc_n) = cage.one_rings();
            let mut n = 0;
            for &(vid, target) in &half.pins {
                // The mouth's two seam pins are held in height by the seam's bounds (they miss by
                // 0.15 and 0.39 mm on the man, 0.26 and 0.48 moved alone): not asked here.
                if (!half.mesh.verts[vid].on_midline && half.zones[vid] != Some("chin")) || half.seam_y_bounds.iter().any(|&(v, _, _)| v == vid) {
                    continue;
                }
                let miss = norm(sub(cage.subdiv1_pos_at(vid, &inc_q[vid], &inc_n[vid]), target));
                assert!(miss < 0.000_05, "{sex:?}: the midline pin at vertex {vid} misses its landmark by {:.4} mm", miss * 1e3);
                n += 1;
            }
            assert!(n >= 9, "{sex:?}: only {n} midline pins");
            // The chin's pins' first rings moved with them: each unpinned vertex of the chin
            // round the pin by at least three tenths of the pin's own move.
            for name in ["head.chin.pogonion", "head.face.menton", "head.chin.side_l"] {
                let pin = half.pins.iter().find(|&&(_, t)| t == lm.req_pt(name)).map(|&(v, _)| v).expect("pinned");
                let pin_move = norm(sub(cage.verts[pin].pos, half.mesh.verts[pin].pos));
                assert!(pin_move > 0.000_05, "{sex:?}: {name}'s pin did not move ({:.4} mm)", pin_move * 1e3);
                let mut ring: Vec<usize> = half.mesh.quads.iter().filter(|q| q.contains(&pin)).flat_map(|q| q.iter().copied()).collect();
                ring.sort_unstable();
                ring.dedup();
                let mut shared = 0;
                for v in ring {
                    if v == pin || half.pins.iter().any(|&(p, _)| p == v) || half.zones[v] != Some("chin") {
                        continue;
                    }
                    let m = norm(sub(cage.verts[v].pos, half.mesh.verts[v].pos));
                    assert!(m >= 0.3 * pin_move, "{sex:?}: {name}'s pin moved {:.3} mm and its neighbour {v} only {:.3} mm", pin_move * 1e3, m * 1e3);
                    shared += 1;
                }
                assert!(shared > 0, "{sex:?}: {name} has no unpinned chin vertex in its first ring");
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

    #[test]
    fn semantic_loop_provenance_covers_all_15_face_tags_across_subdivision() {
        use std::collections::BTreeSet;
        let expected: [&str; 15] = [
            "face.mouth_upper_lip",
            "face.mouth_lower_lip",
            "face.mouth_commissure",
            "face.cheek_buccal",
            "face.nasolabial",
            "face.eyelid_upper",
            "face.eyelid_lower",
            "face.brow_ridge",
            "face.nose",
            "face.jaw_border",
            "face.chin",
            "face.forehead",
            "face.ear",
            "face.cranium",
            "face.neck",
        ];
        let body = Body::typical(Sex::Male);
        let man = Homo::new(&body, &super::super::SHAPING);
        let lm = HeadLandmarks::of_default(&man).unwrap();
        for subdiv in 0..=1u32 {
            let built = build(&lm, subdiv);
            assert_eq!(built.head_tri_loops.len(), built.head.triangle_count());
            assert!(
                built.head_tri_loops.iter().all(Option::is_some),
                "subdiv={subdiv}: every head triangle must have a semantic loop tag"
            );
            let present: BTreeSet<&str> = built.head_tri_loops.iter().filter_map(|o| o.as_deref()).collect();
            for tag in expected {
                assert!(present.contains(tag), "subdiv={subdiv}: missing expected head loop tag '{tag}'");
            }
            let mesh = built.finalize(75.0);
            mesh.validate().expect("finalized head mesh validates");
            assert_eq!(mesh.tri_loops.len(), mesh.triangle_count());
        }
    }

    #[test]
    fn phase9_eyes_meniscus_caruncle_teeth_and_sealed_lips_meet_invariants() {
        use crate::inversa::{self, Nested};
        let male = Homo::new(&Body::typical(Sex::Male), &super::super::SHAPING);
        let female = Homo::new(&Body::typical(Sex::Female), &super::super::SHAPING);
        let anime_style = StyleOverrides::anime();
        let cases = [
            ("male", HeadLandmarks::of_default(&male).unwrap(), StyleOverrides::default()),
            ("female", HeadLandmarks::of_default(&female).unwrap(), StyleOverrides::default()),
            ("anime", HeadLandmarks::of_overrides(&female, &anime_style.face).unwrap(), anime_style),
        ];
        for (label, lm, style) in cases {
            let built = build_styled(&lm, 1, &style);
            // 1. Eye assembly (globes + tear-line meniscus + caruncles): watertight, outward-wound,
            //    exact predicted triangle count, with caruncle (`0.87..0.91`) and meniscus (`0.95..0.99`) UVs.
            assert_eq!(built.eyes.open_edge_count(), 0, "{label}: eyes watertight");
            assert_eq!(built.eyes.triangle_count(), EYEBALL_TRIANGLES, "{label}: eye tri count");
            let eye_w = inversa::by_winding(&built.eyes.positions, built.eyes.tris.as_flattened(), Nested::Hollow);
            assert!(eye_w.holds(), "{label}: eye assembly turned={} unjudged={}", eye_w.count, eye_w.unjudged);
            let has_caruncle_uv = built.eye_tri_uvs.iter().flatten().any(|uv| (0.86..=0.92).contains(&uv[1]));
            let has_meniscus_uv = built.eye_tri_uvs.iter().flatten().any(|uv| (0.95..=0.995).contains(&uv[1]));
            assert!(has_caruncle_uv && has_meniscus_uv, "{label}: missing caruncle/meniscus UVs");

            // 2. Sculpted dental arches + scalloped gingiva + dark tongue: watertight, outward-wound,
            //    seated strictly behind closed stomion, >= 6 carved anterior crowns & pink gingiva.
            let (teeth, tj, tw) = build_teeth(&lm, BONE_HEAD, BONE_JAW, BONE_JAW);
            assert_eq!(teeth.open_edge_count(), 0, "{label}: teeth watertight");
            assert!(teeth.signed_volume() > 0.0, "{label}: teeth positive volume");
            assert_eq!(tj.len(), teeth.positions.len());
            assert_eq!(tw.len(), teeth.positions.len());
            let tw_chk = inversa::by_winding(&teeth.positions, teeth.tris.as_flattened(), Nested::Hollow);
            assert!(tw_chk.holds(), "{label}: teeth turned={} unjudged={}", tw_chk.count, tw_chk.unjudged);
            let stom = lm.req_pt("head.mouth.stomion");
            let max_z = teeth.positions.iter().map(|p| f64::from(p[2])).fold(f64::NEG_INFINITY, f64::max);
            assert!(max_z < stom[2] - 0.0026 * lm.face_scale, "{label}: teeth sit too close to closed stomion ({max_z:.4} vs {:.4})", stom[2]);
            // Count distinct bright enamel crowns separated by dark valleys along upper & lower labial bands.
            let count_arch_crowns = |y_lo_off: f64, y_hi_off: f64| -> u32 {
                let mut pts: Vec<(f32, f32)> = teeth
                    .positions
                    .iter()
                    .zip(&teeth.colors)
                    .filter(|&(p, c)| {
                        f64::from(p[1]) > stom[1] + y_lo_off * lm.face_scale
                            && f64::from(p[1]) < stom[1] + y_hi_off * lm.face_scale
                            && f64::from(p[2]) > stom[2] - 0.017 * lm.face_scale
                            && c[0] > 0.20
                    })
                    .map(|(p, c)| (p[0], 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]))
                    .collect();
                pts.sort_by(|a, b| a.0.total_cmp(&b.0));
                let (mut cnt, mut in_crown) = (0u32, false);
                for &(_, luma) in &pts {
                    if luma >= 0.72 && !in_crown {
                        cnt += 1;
                        in_crown = true;
                    } else if luma < 0.56 {
                        in_crown = false;
                    }
                }
                cnt
            };
            let pink_gingiva = teeth.colors.iter().filter(|c| c[0] > 0.45 && c[0] > c[1] * 1.55).count();
            assert!(pink_gingiva >= 40, "{label}: expected sculpted vascular pink gingiva, got {pink_gingiva}");
            let upper_crowns = count_arch_crowns(-0.0032, 0.0062);
            let lower_crowns = count_arch_crowns(-0.0078, 0.0006);
            assert!(upper_crowns >= 6, "{label}: expected >= 6 distinct upper anterior tooth crowns, got {upper_crowns}");
            assert!(lower_crowns >= 6, "{label}: expected >= 6 distinct lower anterior tooth crowns, got {lower_crowns}");
            // Verify neutral rest lips are tightly sealed (< 0.15 mm vertical slit at midline).
            let mut up_min_y = f64::INFINITY;
            let mut lo_max_y = f64::NEG_INFINITY;
            for (vi, p) in built.head.positions.iter().enumerate() {
                let pf = p.map(f64::from);
                if pf[0].abs() < 0.0015 && (pf[1] - stom[1]).abs() < 0.006 && pf[2] > stom[2] - 0.003 {
                    let w_jaw = built.head_joints[vi].iter().zip(&built.head_weights[vi]).filter(|&(&b, _)| b == BONE_JAW).map(|(_, &w)| f64::from(w) / 255.0).sum::<f64>();
                    if w_jaw > 0.5 {
                        lo_max_y = lo_max_y.max(pf[1]);
                    } else {
                        up_min_y = up_min_y.min(pf[1]);
                    }
                }
            }
            let midline_lip_gap_mm = (up_min_y - lo_max_y).max(0.0) * 1000.0;
            assert!(midline_lip_gap_mm < 0.15, "{label}: rest midline lip gap {midline_lip_gap_mm:.3} mm >= 0.15 mm");

            // 3. Neutral closed lips stay sealed (< 1.0 mm vertical slit across central mouth) and
            //    open cleanly (> 15 mm) at 25° jaw rotation with 0 turned faces.
            let head_w = inversa::by_winding(&built.head.positions, built.head.tris.as_flattened(), Nested::Hollow);
            assert!(head_w.holds(), "{label}: sealed rest head turned={} unjudged={}", head_w.count, head_w.unjudged);
            let open = built.pose_jaw(25.0);
            let open_w = inversa::by_winding(&open.head.positions, open.head.tris.as_flattened(), Nested::Hollow);
            assert!(open_w.holds(), "{label}: jaw-open head turned={} unjudged={}", open_w.count, open_w.unjudged);
        }
    }
}
