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
    build_half_cage(lm, DEFAULT_SKIN, DEFAULT_LIP, true, false).fair_steps
}

/// Builds the `+X` half-head cage without the bottom neck cap so `homo::forma` welds its torso
/// collar 1-to-1 onto `collar[0..11]`. `cc_neck` applies exact Catmull-Clark radial compensation
/// to the mid-neck ring when `subdiv > 0`.
pub(crate) fn build_half_head_open(lm: &HeadLandmarks, style: &StyleOverrides, cc_neck: bool) -> OpenHalfHead {
    let skin_c = style.skin_color.unwrap_or(DEFAULT_SKIN);
    let lip_c = style.lip_color.unwrap_or(DEFAULT_LIP);
    let built = build_half_cage(lm, skin_c, lip_c, false, cc_neck);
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
pub(crate) fn build_eyeballs_styled(lm: &HeadLandmarks, style: &StyleOverrides) -> (Shape, Vec<[[f32; 2]; 3]>) {
    let iris_c = style.iris_color.unwrap_or(DEFAULT_IRIS);
    let sclera_c = style.sclera_color.unwrap_or(DEFAULT_SCLERA);
    let iris_ratio = style.iris_ratio.unwrap_or(0.44);
    build_eyeballs(lm, sclera_c, iris_c, iris_ratio)
}

/// Builds closed, watertight upper (maxillary, skinned to `head_bone`) and lower (mandibular,
/// skinned to `jaw_bone`) dental arches plus a sculpted, jaw/tongue-skinned recessed tongue
/// (20yo male Teeth & Tongue reference sheet: `58 mm` maxillary / `55 mm` mandibular arch width,
/// `2.0 mm` overjet, `8.5 / 6.5 / 7.5 mm` anterior tooth crown modulation, `50 mm` tongue dorsum
/// with median sulcus), seated strictly behind the closed lip seam so closed lips never clip.
pub(crate) fn build_teeth(
    lm: &HeadLandmarks,
    head_bone: u8,
    jaw_bone: u8,
    tongue_bone: u8,
) -> (Shape, Vec<[u8; 4]>, Vec<[u8; 4]>) {
    let stom = lm.req_pt("head.mouth.stomion");
    let corner = lm.req_pt("head.mouth.corner_l");
    let fs = lm.face_scale;
    // Sheet: maxillary molar outer width 58 mm (half 29 mm), inter-canine 35 mm; scale cleanly
    // against mouth corner width so narrow/wide mouths never poke teeth outside the cheeks.
    let rx_up = (corner[0].abs() * 0.90).clamp(0.019 * fs, 0.0275 * fs);
    let z_up = stom[2] - 0.0025 * fs;
    let rz_up = 0.0175 * fs;
    let thick = 0.0044 * fs;

    let mut shape = Shape::default();
    let mut joints: Vec<[u8; 4]> = Vec::new();
    let mut weights: Vec<[u8; 4]> = Vec::new();

    let push_quad = |s: &mut Shape, a: u32, b: u32, c: u32, d: u32| {
        s.tris.push([a, b, c]);
        s.tris.push([a, c, d]);
    };

    // Builds one watertight horseshoe dental arch prism between `[y_lo, y_hi]` with Sheet 17
    // individual anterior tooth crowns (8.5 mm central incisors, shorter 6.5 mm lateral incisors,
    // pointed 7.5 mm canines, crisp interdental V-embrasures & gingival papillae shading).
    let mut push_arch = |rx: f64, rz: f64, z_front: f64, y_lo: f64, y_hi: f64, upper: bool, bone: u8| {
        let segs = 64usize;
        let base = shape.positions.len() as u32;
        // Natural warm bone-ivory human dentition (non-bleached ancient enamel) with grounded gingiva.
        let enamel: Rgba = [0.87, 0.82, 0.74, 1.0];
        let gum: Rgba = [0.54, 0.25, 0.26, 1.0];
        // True anatomical human tooth widths across ±68° anterior horseshoe (rx ≈ 23.4 mm):
        // Upper: 8.6 mm central incisor (0..0.31), 6.6 mm lateral incisor (0.31..0.55),
        //        7.4 mm canine (0.55..0.78), 1st premolar (0.78..1.00).
        // Lower: 5.4 mm central incisor (0..0.21), 5.9 mm lateral incisor (0.21..0.44),
        //        6.8 mm canine (0.44..0.70), 1st premolar (0.70..1.00).
        let bounds_up: [f64; 5] = [0.0, 0.31, 0.55, 0.78, 1.0];
        let bounds_lo: [f64; 5] = [0.0, 0.21, 0.44, 0.70, 1.0];
        let bounds = if upper { &bounds_up } else { &bounds_lo };
        for i in 0..=segs {
            let u = i as f64 / segs as f64; // 0 (right -X) -> 1 (left +X)
            let t = u * 2.0 - 1.0; // -1 .. +1
            let theta = t * 1.18; // ~135° horseshoe
            let (st, ct) = dmath::sin_cos_f64(theta);
            let at = t.abs().clamp(0.0, 1.0);
            // Locate tooth index `ti` and local crown fraction `f ∈ [0, 1]` within that tooth.
            let mut ti = 0usize;
            while ti + 1 < bounds.len() - 1 && at >= bounds[ti + 1] {
                ti += 1;
            }
            let b0 = bounds[ti];
            let b1 = bounds[ti + 1];
            let f = ((at - b0) / (b1 - b0).max(1e-6)).clamp(0.0, 1.0);
            // Smooth parabolic crown dome (1.0 at tooth center, 0.0 right at interdental contact).
            let crown_bulge = 4.0 * f * (1.0 - f);
            let e1 = 1.0 - crown_bulge;
            let e2 = e1 * e1;
            let embrasure_notch_raw = e2 * e1;
            let ant_mask = (1.0 - ((at - 0.68) / 0.32).clamp(0.0, 1.0)).clamp(0.0, 1.0);
            // Canines carry slightly stronger labial canine-eminence convexity.
            let canine_boost = if ti == 2 { 1.30 } else { 1.0 };
            let labial_relief = (0.00072 * (crown_bulge - 0.35) * canine_boost) * fs * ant_mask;
            let x_out = rx * st + st * labial_relief;
            let z_out = z_front - rz * (1.0 - ct) + ct * labial_relief;
            let nx = st;
            let nz = ct;
            let x_in = x_out - nx * thick;
            let z_in = z_out - nz * thick;
            // Crisp Sheet 17 incisal silhouette: flat central incisors, shorter lateral incisors,
            // pointed canine cusps, and V-shaped interdental embrasures between every crown!
            let embrasure_notch = embrasure_notch_raw * 0.00068 * fs * ant_mask;
            let edge_delta = if upper {
                let crown_step = match ti {
                    0 => 0.0, // broad central incisor
                    1 => 0.00072 * fs * crown_bulge, // lateral incisor sits ~0.7 mm shorter
                    2 => -0.00055 * fs * crown_bulge * crown_bulge, // pointed canine cusp
                    _ => 0.00035 * fs,
                };
                crown_step + embrasure_notch
            } else {
                let crown_step = match ti {
                    2 => -0.00040 * fs * crown_bulge * crown_bulge, // lower canine cusp
                    _ => 0.0,
                };
                crown_step + embrasure_notch * 0.78
            };
            let y_lo_i = if upper { y_lo + edge_delta } else { y_lo };
            let y_hi_i = if upper { y_hi } else { y_hi - edge_delta };
            // Crisp vertical interproximal shadows strictly inside the narrow embrasure seams
            // (so individual teeth separate cleanly in shout & smile without muddying tooth faces).
            let lat_dim = (1.0 - 0.38 * at * at) as f32;
            let seam_groove = e2 * e2;
            let embrasure = (1.0 - 0.32 * seam_groove * ant_mask) as f32;
            let shade = embrasure * lat_dim;
            let c_edge = [enamel[0] * shade, enamel[1] * shade, enamel[2] * shade, 1.0];
            let gum_scallop = (0.58 + 0.16 * seam_groove * ant_mask) as f32;
            let c_root = [
                (enamel[0] * (1.0 - gum_scallop) + gum[0] * gum_scallop) * shade,
                (enamel[1] * (1.0 - gum_scallop) + gum[1] * gum_scallop) * shade,
                (enamel[2] * (1.0 - gum_scallop) + gum[2] * gum_scallop) * shade,
                1.0,
            ];
            let (c_lo, c_hi) = if upper { (c_edge, c_root) } else { (c_root, c_edge) };
            let c_in = [c_edge[0] * 0.56, c_edge[1] * 0.52, c_edge[2] * 0.50, 1.0];
            // 4 ring vertices per station: 0=out_lo, 1=out_hi, 2=in_hi, 3=in_lo
            let pts = [
                ([x_out, y_lo_i, z_out], c_lo),
                ([x_out, y_hi_i, z_out], c_hi),
                ([x_in, y_hi_i, z_in], c_in),
                ([x_in, y_lo_i, z_in], c_in),
            ];
            for (p, col) in pts {
                shape.positions.push(canon([p[0] as f32, p[1] as f32, p[2] as f32]));
                shape.colors.push(col);
                joints.push([bone, 0, 0, 0]);
                weights.push([255, 0, 0, 0]);
            }
        }
        // Connect adjacent stations (outward CCW):
        for i in 0..segs as u32 {
            let a = base + i * 4;
            let b = base + (i + 1) * 4;
            push_quad(&mut shape, a, b, b + 1, a + 1); // outer labial face (+Z)
            push_quad(&mut shape, a + 1, b + 1, b + 2, a + 2); // top face (+Y)
            push_quad(&mut shape, a + 2, b + 2, b + 3, a + 3); // inner lingual face (-Z)
            push_quad(&mut shape, a + 3, b + 3, b, a); // bottom face (-Y)
        }
        // Right end cap (i = 0, facing -X / -Z): a0, a1, a2, a3
        let s0 = base;
        push_quad(&mut shape, s0, s0 + 1, s0 + 2, s0 + 3);
        // Left end cap (i = segs, facing +X / -Z): e0, e3, e2, e1
        let s1 = base + segs as u32 * 4;
        push_quad(&mut shape, s1, s1 + 3, s1 + 2, s1 + 1);
    };

    // Upper maxillary arch (head-skinned): biting edge sits cleanly behind closed lips while
    // exposing a full ~11 mm gleaming upper tooth row on wide shouts (Angry Shouting Man sheet).
    push_arch(rx_up, rz_up, z_up, stom[1] - 0.0038 * fs, stom[1] + 0.0074 * fs, true, head_bone);
    // Lower mandibular arch (jaw-skinned): tucked 1.2 mm behind upper incisors (Class I overjet),
    // standing ~12.4 mm tall so a crisp ~9 mm lower tooth row gleams cleanly in front of the tongue.
    let rx_lo = rx_up * 0.94;
    let z_lo = z_up - 0.0012 * fs;
    push_arch(
        rx_lo,
        rz_up * 0.93,
        z_lo,
        stom[1] - 0.0086 * fs,
        stom[1] + 0.0038 * fs,
        false,
        jaw_bone,
    );

    // Sculpted watertight recessed tongue (Sheet: ~50 mm visible width scaled inside mandibular
    // arch, resting cleanly BEHIND the lower incisors so lower teeth remain fully visible in shouts).
    let t_nx = 10usize;
    let t_nz = 7usize;
    let t_rx = (rx_lo - thick * 1.15).max(0.011 * fs);
    let t_z_tip = z_lo - 0.0068 * fs;
    let t_len = 0.026 * fs;
    let t_y_floor = stom[1] - 0.0092 * fs;
    let t_thick_max = 0.0072 * fs;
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
        let vz = r as f64 / (t_nz - 1) as f64; // 0 = posterior root, 1 = anterior apex
        let tp = (vz * 1.02 - 0.08).clamp(0.0, 1.0);
        let tip_env = (1.0 - tp * tp * tp).max(0.22).sqrt();
        let row_rx = t_rx * (0.94 - 0.08 * (1.0 - vz)) * tip_env;
        let z = t_z_tip - t_len * (1.0 - vz);
        let dome_z = (vz * (1.0 - vz) * 4.0).clamp(0.0, 1.0).sqrt();
        let y_mid = t_y_floor + (0.0040 - 0.0026 * vz * vz) * fs;
        let w_tg = dmath::round_f64((0.30 + 0.55 * vz) * 255.0).clamp(40.0, 220.0) as u8;
        for c in 0..t_nx {
            let ux = -1.0 + 2.0 * (c as f64) / (t_nx - 1) as f64; // -1..+1
            let ax = ux.abs();
            let edge_env = (1.0 - 0.88 * ax * ax).max(0.12).sqrt();
            let sulcus = dmath::exp_f64(-(ax / 0.16) * (ax / 0.16)) * (1.0 - vz * 0.40);
            let x = ux * row_rx;
            let half_h = (0.0006 * fs + t_thick_max * 0.5 * edge_env * (0.35 + 0.65 * dome_z)).max(0.0006 * fs);
            let y_top = y_mid + half_h - 0.0012 * fs * sulcus * edge_env;
            let y_bot = y_mid - half_h * 0.70;
            let depth_shade = (0.48 + 0.52 * vz) as f32;
            let sulc_shade = (1.0 - 0.22 * sulcus) as f32;
            let k = depth_shade * sulc_shade;
            let col_top: Rgba = [0.62 * k, 0.28 * k, 0.27 * k, 1.0];
            let col_bot: Rgba = [0.36 * depth_shade, 0.16 * depth_shade, 0.17 * depth_shade, 1.0];
            let tid = shape.positions.len() as u32;
            push_tg_vert(&mut shape, &mut joints, &mut weights, [x, y_top, z], col_top, w_tg);
            top_id[c][r] = tid;
            let bid = shape.positions.len() as u32;
            push_tg_vert(&mut shape, &mut joints, &mut weights, [x, y_bot, z], col_bot, w_tg);
            bot_id[c][r] = bid;
        }
    }
    // Top (+Y outward CCW) and bottom (-Y outward CCW) grids.
    for c in 0..(t_nx - 1) {
        for r in 0..(t_nz - 1) {
            push_quad(&mut shape, top_id[c][r], top_id[c][r + 1], top_id[c + 1][r + 1], top_id[c + 1][r]);
            push_quad(&mut shape, bot_id[c][r], bot_id[c + 1][r], bot_id[c + 1][r + 1], bot_id[c][r + 1]);
        }
    }
    // Four perimeter side walls closing the tongue into a strictly watertight 2-manifold solid.
    for c in 0..(t_nx - 1) {
        // Back wall (r = 0, facing -Z)
        push_quad(&mut shape, bot_id[c][0], top_id[c][0], top_id[c + 1][0], bot_id[c + 1][0]);
        // Front apex wall (r = t_nz - 1, facing +Z)
        let rf = t_nz - 1;
        push_quad(&mut shape, bot_id[c][rf], bot_id[c + 1][rf], top_id[c + 1][rf], top_id[c][rf]);
    }
    for r in 0..(t_nz - 1) {
        // Right lateral wall (c = 0, facing -X)
        push_quad(&mut shape, bot_id[0][r], bot_id[0][r + 1], top_id[0][r + 1], top_id[0][r]);
        // Left lateral wall (c = t_nx - 1, facing +X)
        let cf = t_nx - 1;
        push_quad(&mut shape, bot_id[cf][r], top_id[cf][r], top_id[cf][r + 1], bot_id[cf][r + 1]);
    }

    shape.tags = vec![TAG_ORAL; shape.tris.len()];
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

    let half = build_half_cage(lm, skin_c, lip_c, true, subdiv > 0);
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

/// Builds two closed `+Z`-oriented polar eyeball spheres with crisp pupil, iris, limbal ring and
/// sclera rings, placing the `+Z` pole exactly on `eye_l.pupil` and `eye_r.pupil`, along with
/// seam-clean face-varying spherical triangle UVs.
fn build_eyeballs(lm: &HeadLandmarks, sclera: Rgba, iris: Rgba, iris_ratio: f64) -> (Shape, Vec<[[f32; 2]; 3]>) {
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
    let mut uvs = Vec::with_capacity(EYEBALL_TRIANGLES);
    // Seat eyeball behind the corneal pole via `eye_seat_back` so rolled eyelids wrap naturally
    // around the cornea and clear the globe by >= 0.8 mm even during 40° LBS blink.
    let seat_back = eye_seat_back(lm.face_scale);
    for pupil in [pupil_l, pupil_r] {
        let center = [pupil[0], pupil[1], pupil[2] - r - seat_back];
        let (eye, eye_uvs) = polar_sphere_z(center, r, 16, &rings);
        out.merge(&eye);
        uvs.extend(eye_uvs);
    }
    (out, uvs)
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
    // Back pole fan (CCW outward viewed from -Z).
    let rl = *ring_starts.last().unwrap();
    let vl = *ring_vs.last().unwrap();
    for i in 0..segs_u {
        let i1 = (i + 1) % segs_u;
        let u0 = i as f32 * inv_s;
        let u1 = (i + 1) as f32 * inv_s;
        s.tris.push([rl + i, back_pole, rl + i1]);
        s.tags.push(TAG_FACE);
        tri_uvs.push([[u0, vl], [0.5 * (u0 + u1), 1.0], [u1, vl]]);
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

    /// FORM_MEND 3.4: a midline pin's correction is shared with the rings round it, and each
    /// midline pin's limit point (the drawn head's vertex at subdivision 1), and the chin's side's,
    /// still meets its landmark within 0.05 mm, the mouth's seam aside; the pogonion's, the
    /// menton's and the chin's side's first rings moved with them (no vertex moved alone).
    #[test]
    fn midline_pins_meet_their_landmarks_with_their_rings_moved_along() {
        for sex in [Sex::Male, Sex::Female] {
            let man = Homo::new(&Body::typical(sex), &super::super::SHAPING);
            let lm = HeadLandmarks::of_default(&man).unwrap();
            let half = build_half_cage(&lm, DEFAULT_SKIN, DEFAULT_LIP, true, true);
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
}
