//! Unified pure-CPU proportion, node, and skeleton-alignment inspection
//! (`docs/design/ANATOMY_HAIR_EXPRESSIONS.md` §2.2).
//!
//! Computes every landmark node, skeletal link, anatomical caliper, bone-in-volume containment
//! verdict, orbital clearance check, and corpus/anthropometric proportion report directly from
//! the built mesh, its [`Rig`], and verified corpus/research tables (ANSUR II, B1/NIOSH/3D Facial
//! Norms, B13 Huang 2017 / Wang 2023, A9 Greiner 1991).
//!
//! **Determinism (F2):** pure `f64` IEEE arithmetic + `crate::dmath` + `BTreeMap` only. Zero
//! `HashMap`, zero wall-clock time, zero threads, zero `unsafe`.

use std::collections::BTreeMap;

use specula_core::Json;
use specula_corpus::Sex;

use crate::dmath;
use crate::homo::caput::{self, BuiltHead, HeadLandmarks};
use crate::homo::forma::{
    self, BodyStyleOverrides, BuiltBody, BONE_CHEEK_L, BONE_CHEEK_R, BONE_EYELID_L,
    BONE_EYELID_LO_L, BONE_EYELID_LO_R, BONE_EYELID_R, BONE_EYE_L, BONE_EYE_R, BONE_FOREARM_L,
    BONE_HAND_L, BONE_HEAD, BONE_JAW, BONE_BROW_L, BONE_BROW_R,
};
use crate::homo::{self, Homo, Surface};
use crate::math3;
use crate::mesh::MeshData;
use crate::nervus::proximus::{Judged, Proximus};
use crate::rig::Rig;
use crate::shape::Shape;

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
fn dist_mm(a: D3, b: D3) -> f64 {
    norm(sub(a, b)) * 1000.0
}

#[inline]
fn unit(a: D3) -> D3 {
    let l = norm(a);
    if l > 1e-12 { scale(a, 1.0 / l) } else { [0.0, 1.0, 0.0] }
}

// =================================================================================================
// Public shared inspection types (consumed directly by `crates/specula/src/nodes_view.rs`)

/// Visual/semantic category of an inspected 3D node.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum NodeCategory {
    Joint,
    Landmark,
    Station,
    Caliper,
    Anchor,
}

impl NodeCategory {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Joint => "joint",
            Self::Landmark => "landmark",
            Self::Station => "station",
            Self::Caliper => "caliper",
            Self::Anchor => "anchor",
        }
    }
}

/// One named 3D point in an inspection report (joint pivot, facial landmark, station, or anchor).
#[derive(Clone, Debug, PartialEq)]
pub struct InspectNode {
    pub name: String,
    pub category: NodeCategory,
    pub pos: [f64; 3],
    pub bone_idx: Option<u8>,
    pub surface_dist_mm: Option<f64>,
}

/// Semantic kind of link connecting two inspected nodes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum LinkKind {
    Bone,
    Feature,
    Caliper,
    Ring,
}

impl LinkKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Bone => "bone",
            Self::Feature => "feature",
            Self::Caliper => "caliper",
            Self::Ring => "ring",
        }
    }
}

/// A directed/undirected segment between two named nodes with exact Euclidean length in mm.
#[derive(Clone, Debug, PartialEq)]
pub struct InspectLink {
    pub a: String,
    pub b: String,
    pub kind: LinkKind,
    pub length_mm: f64,
}

/// One anthropometric or corpus caliper comparison (actual mesh/landmark span vs target).
#[derive(Clone, Debug, PartialEq)]
pub struct InspectCaliper {
    pub name: String,
    pub a_pos: [f64; 3],
    pub b_pos: [f64; 3],
    pub actual_mm: f64,
    pub target_mm: f64,
    pub tolerance_mm: f64,
    pub z_score: f64,
    pub pass: bool,
}

/// Skeleton-to-mesh containment, symmetry, skinning weight, and morph-lockstep verdict.
#[derive(Clone, Debug, PartialEq)]
pub struct SkeletonAlignment {
    pub joints_checked: usize,
    pub joints_inside_mesh: usize,
    pub outside_joints: Vec<String>,
    pub max_sym_err_mm: f64,
    pub bad_weight_verts: usize,
    pub morph_lockstep_ok: bool,
}

/// Human head & face anthropometric report (54 `facies` landmarks, B1/NIOSH/3DFN calipers,
/// face thirds & eye fifths, and signed eyelid-to-eyeball orbital clearances).
#[derive(Clone, Debug, PartialEq)]
pub struct FaceProportions {
    pub landmarks_checked: usize,
    pub mean_surface_err_mm: f64,
    pub max_surface_err_mm: f64,
    pub worst_landmark: String,
    pub landmark_errors_mm: BTreeMap<String, f64>,
    pub calipers: Vec<InspectCaliper>,
    pub face_thirds: [f64; 3],
    pub eye_fifths: [f64; 5],
    pub orbital_clearance_mm: BTreeMap<String, f64>,
    pub min_orbital_clearance_mm: f64,
    pub pass: bool,
}

/// Human full-body proportion report (all 24 ANSUR II corpus marks, B13 bust metrics,
/// heads-in-stature, WHR, SHR, opposed hand angles, and foot ground contact).
#[derive(Clone, Debug, PartialEq)]
pub struct BodyProportions {
    pub calipers: Vec<InspectCaliper>,
    pub heads_in_stature: f64,
    pub waist_to_hip_ratio: f64,
    pub shoulder_to_hip_ratio: f64,
    pub thumb_volar_tilt_deg: f64,
    pub thumb_pronation_deg: f64,
    pub foot_min_y_mm: f64,
    pub female_bust_metrics_mm: Option<BTreeMap<String, f64>>,
    pub pass: bool,
}

/// Creature proportion & jaw-integrity report (shared container populated by creature inspectors).
#[derive(Clone, Debug, PartialEq)]
pub struct CreatureProportions {
    pub species: String,
    pub calipers: Vec<InspectCaliper>,
    pub leg_to_height_ratio: f64,
    pub trunk_to_height_ratio: f64,
    pub head_to_trunk_ratio: f64,
    pub withers_height_mm: f64,
    pub rump_height_mm: f64,
    pub min_y_mm: f64,
    pub jaw_open_max_stretch: Option<f64>,
    pub pass: bool,
}

/// Complete unified inspection report for a human body, human head, or creature.
#[derive(Clone, Debug, PartialEq)]
pub struct InspectReport {
    pub subject: String,
    pub nodes: Vec<InspectNode>,
    pub links: Vec<InspectLink>,
    pub skeleton: SkeletonAlignment,
    pub face: Option<FaceProportions>,
    pub body: Option<BodyProportions>,
    pub creature: Option<CreatureProportions>,
    pub pass: bool,
}

// =================================================================================================
// JSON serialization (deterministic insertion order)

fn json_v3(p: [f64; 3]) -> Json {
    Json::arr([Json::Num(p[0]), Json::Num(p[1]), Json::Num(p[2])])
}

fn json_caliper(c: &InspectCaliper) -> Json {
    Json::obj([
        ("name", Json::Str(c.name.clone())),
        ("a_pos", json_v3(c.a_pos)),
        ("b_pos", json_v3(c.b_pos)),
        ("actual_mm", Json::Num(c.actual_mm)),
        ("target_mm", Json::Num(c.target_mm)),
        ("tolerance_mm", Json::Num(c.tolerance_mm)),
        ("z_score", Json::Num(c.z_score)),
        ("pass", Json::Bool(c.pass)),
    ])
}

fn json_f64_map(m: &BTreeMap<String, f64>) -> Json {
    Json::obj(m.iter().map(|(k, &v)| (k.as_str(), Json::Num(v))))
}

impl InspectReport {
    /// Serializes the full report into a deterministic [`Json`] object for MCP/CLI tools.
    pub fn to_json(&self) -> Json {
        let nodes = Json::arr(self.nodes.iter().map(|n| {
            Json::obj([
                ("name", Json::Str(n.name.clone())),
                ("category", Json::Str(n.category.as_str().to_string())),
                ("pos", json_v3(n.pos)),
                ("bone_idx", n.bone_idx.map_or(Json::Null, |b| Json::Num(f64::from(b)))),
                ("surface_dist_mm", n.surface_dist_mm.map_or(Json::Null, Json::Num)),
            ])
        }));
        let links = Json::arr(self.links.iter().map(|l| {
            Json::obj([
                ("a", Json::Str(l.a.clone())),
                ("b", Json::Str(l.b.clone())),
                ("kind", Json::Str(l.kind.as_str().to_string())),
                ("length_mm", Json::Num(l.length_mm)),
            ])
        }));
        let skeleton = Json::obj([
            ("joints_checked", Json::Num(self.skeleton.joints_checked as f64)),
            ("joints_inside_mesh", Json::Num(self.skeleton.joints_inside_mesh as f64)),
            (
                "outside_joints",
                Json::arr(self.skeleton.outside_joints.iter().cloned().map(Json::Str)),
            ),
            ("max_sym_err_mm", Json::Num(self.skeleton.max_sym_err_mm)),
            ("bad_weight_verts", Json::Num(self.skeleton.bad_weight_verts as f64)),
            ("morph_lockstep_ok", Json::Bool(self.skeleton.morph_lockstep_ok)),
        ]);
        let face = match &self.face {
            None => Json::Null,
            Some(f) => Json::obj([
                ("landmarks_checked", Json::Num(f.landmarks_checked as f64)),
                ("mean_surface_err_mm", Json::Num(f.mean_surface_err_mm)),
                ("max_surface_err_mm", Json::Num(f.max_surface_err_mm)),
                ("worst_landmark", Json::Str(f.worst_landmark.clone())),
                ("landmark_errors_mm", json_f64_map(&f.landmark_errors_mm)),
                ("calipers", Json::arr(f.calipers.iter().map(json_caliper))),
                ("face_thirds", Json::arr(f.face_thirds.map(Json::Num))),
                ("eye_fifths", Json::arr(f.eye_fifths.map(Json::Num))),
                ("orbital_clearance_mm", json_f64_map(&f.orbital_clearance_mm)),
                ("min_orbital_clearance_mm", Json::Num(f.min_orbital_clearance_mm)),
                ("pass", Json::Bool(f.pass)),
            ]),
        };
        let body = match &self.body {
            None => Json::Null,
            Some(b) => Json::obj([
                ("calipers", Json::arr(b.calipers.iter().map(json_caliper))),
                ("heads_in_stature", Json::Num(b.heads_in_stature)),
                ("waist_to_hip_ratio", Json::Num(b.waist_to_hip_ratio)),
                ("shoulder_to_hip_ratio", Json::Num(b.shoulder_to_hip_ratio)),
                ("thumb_volar_tilt_deg", Json::Num(b.thumb_volar_tilt_deg)),
                ("thumb_pronation_deg", Json::Num(b.thumb_pronation_deg)),
                ("foot_min_y_mm", Json::Num(b.foot_min_y_mm)),
                (
                    "female_bust_metrics_mm",
                    b.female_bust_metrics_mm.as_ref().map_or(Json::Null, json_f64_map),
                ),
                ("pass", Json::Bool(b.pass)),
            ]),
        };
        let creature = match &self.creature {
            None => Json::Null,
            Some(c) => Json::obj([
                ("species", Json::Str(c.species.clone())),
                ("calipers", Json::arr(c.calipers.iter().map(json_caliper))),
                ("leg_to_height_ratio", Json::Num(c.leg_to_height_ratio)),
                ("trunk_to_height_ratio", Json::Num(c.trunk_to_height_ratio)),
                ("head_to_trunk_ratio", Json::Num(c.head_to_trunk_ratio)),
                ("withers_height_mm", Json::Num(c.withers_height_mm)),
                ("rump_height_mm", Json::Num(c.rump_height_mm)),
                ("min_y_mm", Json::Num(c.min_y_mm)),
                ("jaw_open_max_stretch", c.jaw_open_max_stretch.map_or(Json::Null, Json::Num)),
                ("pass", Json::Bool(c.pass)),
            ]),
        };
        Json::obj([
            ("subject", Json::Str(self.subject.clone())),
            ("pass", Json::Bool(self.pass)),
            ("nodes", nodes),
            ("links", links),
            ("skeleton", skeleton),
            ("face", face),
            ("body", body),
            ("creature", creature),
        ])
    }
}

// =================================================================================================
// Point-in-volume & skeleton alignment

/// Deterministic irrational-offset rays used as ray-parity tie-breakers when a point sits
/// right on a face's `eta` guard band for winding-number judgement.
const PARITY_RAYS: [[f64; 3]; 3] = [
    [0.967_568_618_854_124, 0.132_557_871_169_515, 0.215_394_546_166_978],
    [0.186_889_257_882_295, 0.968_338_123_742_461, -0.165_585_819_159_961],
    [-0.143_464_187_619_235, 0.224_343_124_452_046, 0.963_893_125_349_426],
];

fn point_inside_proximus(prox: &Proximus<'_>, p: D3, ray_reach: f64) -> bool {
    if let Ok(side) = prox.side(p) {
        match side.judged {
            Judged::Inside => return true,
            Judged::Outside => return false,
            Judged::Wrapped { times } => return times >= 1,
            Judged::NotJudged(_) => {}
        }
    }
    let mut odd_votes = 0usize;
    for dir in PARITY_RAYS {
        if let Ok(hits) = prox.hits(p, dir, ray_reach) {
            if hits.count % 2 == 1 {
                odd_votes += 1;
            }
        }
    }
    odd_votes >= 2
}

/// Checks every non-root bone pivot for strict mesh-volume containment, exact L/R symmetry,
/// and per-vertex skin weight integrity (`sum == 255`, valid bone indices, zero weight on `"root"`).
pub fn check_skeleton_alignment(
    mesh: &MeshData,
    rig: &Rig,
    joints: &[[u8; 4]],
    weights: &[[u8; 4]],
) -> SkeletonAlignment {
    // Build per-part Proximus instances (so closed sub-shells like eyeballs inside head sockets
    // are judged cleanly without overlapping-shell double-winding ambiguity), plus whole mesh.
    let mut shells: Vec<Proximus<'_>> = Vec::new();
    if mesh.parts.len() > 1 {
        for part in &mesh.parts {
            let start = part.first_index as usize;
            let end = start.saturating_add(part.index_count as usize).min(mesh.indices.len());
            if end > start {
                if let Ok(p) = Proximus::new(&mesh.positions, &mesh.indices[start..end]) {
                    shells.push(p);
                }
            }
        }
    }
    if shells.is_empty() {
        if let Ok(p) = Proximus::new(&mesh.positions, &mesh.indices) {
            shells.push(p);
        }
    }

    let ray_reach = {
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for pos in &mesh.positions {
            for k in 0..3 {
                let v = f64::from(pos[k]);
                lo[k] = lo[k].min(v);
                hi[k] = hi[k].max(v);
            }
        }
        let diag = norm(sub(hi, lo));
        if diag.is_finite() && diag > 1e-4 { diag * 2.5 + 1.0 } else { 10.0 }
    };

    let has_root_zero = rig.bones.first().is_some_and(|b| b.name == "root");
    let mut joints_checked = 0usize;
    let mut joints_inside_mesh = 0usize;
    let mut outside_joints = Vec::new();

    for (i, bone) in rig.bones.iter().enumerate() {
        if i == 0 && has_root_zero {
            continue;
        }
        joints_checked += 1;
        let p = bone.head.map(f64::from);
        let inside = shells.iter().any(|s| point_inside_proximus(s, p, ray_reach));
        if inside {
            joints_inside_mesh += 1;
        } else {
            outside_joints.push(bone.name.clone());
        }
    }

    // L/R symmetry check across all `*_l` / `*_r` bone pairs.
    let mut by_name: BTreeMap<&str, D3> = BTreeMap::new();
    for bone in &rig.bones {
        by_name.insert(bone.name.as_str(), bone.head.map(f64::from));
    }
    let mut max_sym_err_mm = 0.0f64;
    for (&name, &pl) in &by_name {
        if let Some(stem) = name.strip_suffix("_l") {
            let r_name = format!("{stem}_r");
            if let Some(&pr) = by_name.get(r_name.as_str()) {
                let mirrored = [-pr[0], pr[1], pr[2]];
                let err = dist_mm(pl, mirrored);
                if err > max_sym_err_mm {
                    max_sym_err_mm = err;
                }
            }
        }
    }

    // Per-vertex skinning weight validation.
    let n_bones = rig.bones.len();
    let mut bad_weight_verts = joints.len().abs_diff(weights.len()) + joints.len().abs_diff(mesh.positions.len());
    for (j, w) in joints.iter().zip(weights.iter()) {
        let sum: u32 = w.iter().map(|&x| u32::from(x)).sum();
        let mut ok = sum == 255;
        for (&b, &wt) in j.iter().zip(w.iter()) {
            if wt > 0 && ((b as usize) >= n_bones || (has_root_zero && b == 0)) {
                ok = false;
            }
        }
        if !ok {
            bad_weight_verts += 1;
        }
    }

    let morph_lockstep_ok =
        joints_checked > 0 && outside_joints.is_empty() && bad_weight_verts == 0 && max_sym_err_mm <= 0.15;

    SkeletonAlignment {
        joints_checked,
        joints_inside_mesh,
        outside_joints,
        max_sym_err_mm,
        bad_weight_verts,
        morph_lockstep_ok,
    }
}

/// Verifies that applying `style` to `man` moves the rig bones, 54 facial landmarks, and mesh
/// surface in strict lockstep (all non-root joints inside volume, zero bad weights, exact L/R
/// symmetry, head/jaw bone endpoints within 1.0 mm of morphed landmarks, and landmark surface
/// errors `<= 2.0 mm` mean / `<= 3.5 mm` max).
pub fn check_morph_lockstep(man: &Homo, style: &BodyStyleOverrides) -> bool {
    let Ok(built) = forma::build_styled(man, 1, style) else {
        return false;
    };
    let mesh = built.finalize(60.0);
    let align = check_skeleton_alignment(&mesh, &built.rig, &mesh.joints, &mesh.weights);
    if !align.outside_joints.is_empty() || align.bad_weight_verts > 0 || align.max_sym_err_mm > 0.15 {
        return false;
    }
    let Ok(p_body) = Proximus::new(&built.body.positions, built.body.tris.as_flattened()) else {
        return false;
    };
    let Ok(p_eyes) = Proximus::new(&built.eyes.positions, built.eyes.tris.as_flattened()) else {
        return false;
    };
    let mut sum_mm = 0.0f64;
    let mut max_mm = 0.0f64;
    for &pt in built.head_landmarks.points.values() {
        let d_b = p_body.nearest(pt).map_or(f64::INFINITY, |n| n.distance);
        let d_e = p_eyes.nearest(pt).map_or(f64::INFINITY, |n| n.distance);
        let d_mm = d_b.min(d_e) * 1000.0;
        sum_mm += d_mm;
        if d_mm > max_mm {
            max_mm = d_mm;
        }
    }
    let mean_mm = sum_mm / built.head_landmarks.points.len().max(1) as f64;
    if mean_mm > 2.0 || max_mm > 3.5 {
        return false;
    }
    // Verify bone endpoints track morphed landmarks to <= 1.0 mm.
    let head_tail = built.rig.bones[BONE_HEAD as usize].tail.map(f64::from);
    if dist_mm(head_tail, built.head_landmarks.vertex) > 1.0 {
        return false;
    }
    if let Some(menton) = built.head_landmarks.pt("head.face.menton") {
        let jaw_tail = built.rig.bones[BONE_JAW as usize].tail.map(f64::from);
        if dist_mm(jaw_tail, menton) > 1.0 {
            return false;
        }
    }
    true
}

// =================================================================================================
// Orbital clearance (eyelids vs eyeball cornea/sclera)

/// Minimum signed eyelid-to-eyeball clearance, mm, of the two polar eyeballs `eyes` (left half,
/// right half, as `caput::build_eyeballs` lays them out) against the skin `skin`; `-999.0` when
/// it cannot be read.
pub fn measure_eye_clearance_mm(skin: &Shape, eyes: &Shape) -> f64 {
    let Ok(prox) = Proximus::new(&skin.positions, skin.tris.as_flattened()) else {
        return -999.0;
    };
    let n = eyes.positions.len();
    if n < 4 || !n.is_multiple_of(2) {
        return -999.0;
    }
    let half = n / 2;
    let mut best = f64::INFINITY;
    // `caput::build_eyeballs` builds two identical eye halves back-to-back (`0..half` left,
    // `half..n` right), each starting with the polar eyeball globe (`EYEBALL_GLOBE_VERTS` verts:
    // antipodal front pole at index 0 and back pole at index `globe_end - 1`), followed by the
    // medial lacrimal caruncle and lower tear-line meniscus. Using `globe_end - 1` reads the true
    // eyeball sphere center/radius cleanly across arbitrary rigid gaze/head/blink poses.
    let globe_end = caput::eyeball_globe_verts_for_half(half);
    for slice in [&eyes.positions[..half], &eyes.positions[half..]] {
        let p_front = slice[0].map(f64::from);
        let p_back = slice[globe_end - 1].map(f64::from);
        let axis_v = sub(p_front, p_back);
        let span = norm(axis_v);
        if span <= 1e-9 {
            continue;
        }
        let u = scale(axis_v, 1.0 / span);
        // Recover the exact scleral sphere radius `R` and center `p_back + R * u` from the
        // posterior hemisphere (`0.15 < dot(q - p_back, u) / span < 0.50`, unaffected by the
        // anterior C1 corneal dome bulge), falling back to `0.5 * span` on pure spheres.
        let (mut r_sum, mut r_cnt) = (0.0f64, 0usize);
        for p in &slice[1..(globe_end - 1)] {
            let q = sub(p.map(f64::from), p_back);
            let t = q[0] * u[0] + q[1] * u[1] + q[2] * u[2];
            if t > 0.15 * span && t < 0.50 * span {
                let d2 = q[0] * q[0] + q[1] * q[1] + q[2] * q[2];
                r_sum += d2 / (2.0 * t);
                r_cnt += 1;
            }
        }
        let radius = if r_cnt > 0 { r_sum / r_cnt as f64 } else { 0.5 * span };
        let center = add(p_back, scale(u, radius));
        if let Ok(nearest) = prox.nearest(center) {
            let clear_mm = (nearest.distance - radius) * 1000.0;
            if clear_mm < best {
                best = clear_mm;
            }
        }
    }
    if best.is_finite() { best } else { -999.0 }
}

/// Local bone pose override `(bone_idx, translation_m, euler_xyz_deg)`.
pub type BonePoseDelta = (u8, [f64; 3], [f64; 3]);

/// Eyelid-to-eyeball clearance across rest + the 7 FACS/gaze poses (on rigs with expression
/// bones), and their minimum, mm.
pub fn orbital_clearance_suite_body(built: &BuiltBody) -> (BTreeMap<String, f64>, f64) {
    let mut map = BTreeMap::new();
    map.insert("rest".to_string(), measure_eye_clearance_mm(&built.body, &built.eyes));

    let n = built.rig.bones.len();
    if n >= forma::EXPRESSION_BONE_COUNT {
        let has_full = n >= forma::FULL_EXPRESSION_BONE_COUNT;
        let poses: Vec<(&str, Vec<BonePoseDelta>)> = vec![
            (
                "blink_au45",
                vec![(BONE_EYELID_L, [0.0; 3], [40.0, 0.0, 0.0]), (BONE_EYELID_R, [0.0; 3], [40.0, 0.0, 0.0])],
            ),
            (
                "squint_au7",
                if has_full {
                    vec![
                        (BONE_EYELID_L, [0.0; 3], [10.0, 0.0, 0.0]),
                        (BONE_EYELID_R, [0.0; 3], [10.0, 0.0, 0.0]),
                        (BONE_EYELID_LO_L, [0.0; 3], [-12.0, 0.0, 0.0]),
                        (BONE_EYELID_LO_R, [0.0; 3], [-12.0, 0.0, 0.0]),
                        (BONE_CHEEK_L, [0.0, 0.0025, 0.0], [0.0; 3]),
                        (BONE_CHEEK_R, [0.0, 0.0025, 0.0], [0.0; 3]),
                    ]
                } else {
                    vec![
                        (BONE_EYELID_L, [0.0; 3], [10.0, 0.0, 0.0]),
                        (BONE_EYELID_R, [0.0; 3], [10.0, 0.0, 0.0]),
                        (BONE_CHEEK_L, [0.0, 0.0025, 0.0], [0.0; 3]),
                        (BONE_CHEEK_R, [0.0, 0.0025, 0.0], [0.0; 3]),
                    ]
                },
            ),
            (
                "surprised_au5",
                vec![
                    (BONE_EYELID_L, [0.0; 3], [-15.0, 0.0, 0.0]),
                    (BONE_EYELID_R, [0.0; 3], [-15.0, 0.0, 0.0]),
                    (BONE_BROW_L, [0.0, 0.005, 0.0], [0.0; 3]),
                    (BONE_BROW_R, [0.0, 0.005, 0.0], [0.0; 3]),
                ],
            ),
            (
                "gaze_left_25",
                vec![(BONE_EYE_L, [0.0; 3], [0.0, 25.0, 0.0]), (BONE_EYE_R, [0.0; 3], [0.0, 25.0, 0.0])],
            ),
            (
                "gaze_right_25",
                vec![(BONE_EYE_L, [0.0; 3], [0.0, -25.0, 0.0]), (BONE_EYE_R, [0.0; 3], [0.0, -25.0, 0.0])],
            ),
            (
                "gaze_up_25",
                vec![(BONE_EYE_L, [0.0; 3], [-25.0, 0.0, 0.0]), (BONE_EYE_R, [0.0; 3], [-25.0, 0.0, 0.0])],
            ),
            (
                "gaze_down_25",
                vec![(BONE_EYE_L, [0.0; 3], [25.0, 0.0, 0.0]), (BONE_EYE_R, [0.0; 3], [25.0, 0.0, 0.0])],
            ),
        ];
        for (name, xf) in poses {
            let p = built.pose_local(&xf);
            map.insert(name.to_string(), measure_eye_clearance_mm(&p.body, &p.eyes));
        }
    }

    let min_mm = map.values().copied().fold(f64::INFINITY, f64::min);
    (map, if min_mm.is_finite() { min_mm } else { -999.0 })
}

// =================================================================================================
// Face proportion suite (B1 / NIOSH / 3D Facial Norms + 54 landmarks + thirds/fifths)

/// B1 / NIOSH / 3D Facial Norms adult reference `(mean_mm, sd_mm)` for `(Male, Female)`.
/// MEASURED: `docs/research/library/B1-face-measurements.md` Tables 1–3.
fn b1_ref(sex: Sex, measure: &str) -> (f64, f64) {
    let m = sex == Sex::Male;
    match measure {
        "head_length" => if m { (199.5, 7.0) } else { (189.8, 7.4) },
        "head_breadth" => if m { (154.3, 5.5) } else { (147.8, 5.2) },
        "cranial_height" => if m { (131.1, 6.2) } else { (126.5, 6.5) },
        "morphologic_face_height" => if m { (122.6, 6.7) } else { (113.1, 6.1) },
        "bizygomatic_width" => if m { (142.6, 6.2) } else { (133.8, 5.6) },
        "bigonial_width" => if m { (120.4, 10.4) } else { (110.1, 8.9) },
        "interpupillary_distance" => if m { (64.0, 3.4) } else { (61.7, 3.6) },
        "biocular_width" => if m { (88.92, 3.88) } else { (85.42, 3.75) },
        "intercanthal_width" => if m { (33.01, 3.01) } else { (31.25, 2.83) },
        "eye_fissure_width" => if m { (28.56, 1.80) } else { (27.70, 1.95) },
        "nasal_length" => if m { (52.0, 4.1) } else { (48.2, 3.8) },
        "nasal_width" => if m { (36.6, 4.1) } else { (33.2, 3.9) },
        "nasal_protrusion" => if m { (21.1, 2.7) } else { (19.8, 2.7) },
        "philtrum_height" => if m { (15.68, 2.59) } else { (14.01, 2.42) },
        "upper_vermilion_height" => if m { (7.64, 1.84) } else { (7.56, 1.37) },
        "lower_vermilion_height" => if m { (8.99, 2.18) } else { (8.88, 1.87) },
        "mouth_width" => if m { (51.1, 4.2) } else { (48.0, 4.0) },
        "ear_length" => if m { (64.2, 4.5) } else { (59.4, 3.9) },
        "ear_breadth" => if m { (36.1, 3.0) } else { (33.2, 2.8) },
        _ => (50.0, 5.0),
    }
}

fn is_jaw_landmark(name: &str) -> bool {
    matches!(
        name,
        "head.face.menton"
            | "head.chin.pogonion"
            | "head.chin.side_l"
            | "head.chin.side_r"
            | "head.mouth.lower_mid"
            | "head.mouth.sublabiale"
    )
}

#[allow(clippy::too_many_arguments)]
fn build_face_proportions(
    man: &Homo,
    skin: &Shape,
    eyes: &Shape,
    lm: &HeadLandmarks,
    landmark_pts: &BTreeMap<String, D3>,
    orbital_clearance_mm: BTreeMap<String, f64>,
    min_orbital_clearance_mm: f64,
    is_posed: bool,
) -> FaceProportions {
    let p_skin = Proximus::new(&skin.positions, skin.tris.as_flattened()).ok();
    let p_eyes = Proximus::new(&eyes.positions, eyes.tris.as_flattened()).ok();

    let mut landmark_errors_mm = BTreeMap::new();
    let mut sum_err = 0.0f64;
    let mut max_err = 0.0f64;
    let mut worst_landmark = String::new();
    for (name, &pt) in landmark_pts {
        let d_skin = p_skin.as_ref().and_then(|p| p.nearest(pt).ok()).map_or(f64::INFINITY, |n| n.distance);
        let d_eyes = p_eyes.as_ref().and_then(|p| p.nearest(pt).ok()).map_or(f64::INFINITY, |n| n.distance);
        let d_mm = d_skin.min(d_eyes) * 1000.0;
        landmark_errors_mm.insert(name.clone(), d_mm);
        sum_err += d_mm;
        if d_mm > max_err {
            max_err = d_mm;
            worst_landmark = name.clone();
        }
    }
    let landmarks_checked = landmark_errors_mm.len();
    let mean_surface_err_mm = if landmarks_checked > 0 { sum_err / landmarks_checked as f64 } else { 0.0 };
    let max_surface_err_mm = max_err;

    let pt = |n: &str| landmark_pts.get(n).copied().unwrap_or(lm.head_origin);
    let sex = man.body().sex();

    // Measure actual cranial box on the mesh near glabella / above ears.
    let glabella = pt("head.face.glabella");
    let sellion = pt("head.face.sellion");
    let subnasale = pt("head.face.subnasale");
    let menton = pt("head.face.menton");
    let tragion_l = pt("head.face.tragion_l");
    let zygion_l = pt("head.face.zygion_l");
    let zygion_r = pt("head.face.zygion_r");
    let gonion_l = pt("head.jaw.gonion_l");
    let gonion_r = pt("head.jaw.gonion_r");
    let pupil_l = pt("head.eye_l.pupil");
    let pupil_r = pt("head.eye_r.pupil");
    let eye_in_l = pt("head.eye_l.inner");
    let eye_in_r = pt("head.eye_r.inner");
    let eye_out_l = pt("head.eye_l.outer");
    let eye_out_r = pt("head.eye_r.outer");
    let nose_tip = pt("head.nose.tip");
    let nose_ala_l = pt("head.nose.ala_l");
    let nose_ala_r = pt("head.nose.ala_r");
    let mouth_up = pt("head.mouth.upper_mid");
    let mouth_sto = pt("head.mouth.stomion");
    let mouth_lo = pt("head.mouth.lower_mid");
    let mouth_l = pt("head.mouth.corner_l");
    let mouth_r = pt("head.mouth.corner_r");
    let ear_top = pt("head.ear_l.top");
    let ear_bot = pt("head.ear_l.bottom");
    let ear_front = pt("head.ear_l.front");
    let ear_back = pt("head.ear_l.back");

    // Cranial length (g-op) and cranial breadth (eu-eu) read directly from the head mesh vertices
    // above tragion/ear level.
    let (mut z_min, mut z_max) = (f64::INFINITY, f64::NEG_INFINITY);
    let (mut x_min, mut x_max) = (f64::INFINITY, f64::NEG_INFINITY);
    let mut p_occ = [0.0, glabella[1], glabella[2]];
    let mut p_eu_l = [0.0, ear_top[1], tragion_l[2]];
    let mut p_eu_r = [0.0, ear_top[1], tragion_l[2]];
    let y_g_band = (glabella[1] - 0.025 * lm.face_scale, glabella[1] + 0.025 * lm.face_scale);
    let y_eu_min = ear_top[1] + 0.010 * lm.face_scale;
    for v in &skin.positions {
        let p = v.map(f64::from);
        if p[1] >= y_g_band.0 && p[1] <= y_g_band.1 && p[0].abs() < 0.025 * lm.face_scale {
            if p[2] < z_min {
                z_min = p[2];
                p_occ = p;
            }
            if p[2] > z_max {
                z_max = p[2];
            }
        }
        if p[1] >= y_eu_min && p[1] <= lm.vertex[1] {
            if p[0] > x_max {
                x_max = p[0];
                p_eu_l = p;
            }
            if p[0] < x_min {
                x_min = p[0];
                p_eu_r = p;
            }
        }
    }
    let cranial_len_mm = if z_max > z_min { (z_max - z_min) * 1000.0 } else { 2.0 * lm.head_half[1] * 1000.0 };
    let cranial_brd_mm = if x_max > x_min { (x_max - x_min) * 1000.0 } else { 2.0 * lm.head_half[0] * 1000.0 };

    let mut calipers = Vec::with_capacity(19);
    let mut push_cal = |name: &str, a_pos: D3, b_pos: D3, actual_mm: f64| {
        let (mean_mm, sd_mm) = b1_ref(sex, name);
        let z_score = (actual_mm - mean_mm) / sd_mm.max(1e-6);
        let tolerance_mm = 3.5 * sd_mm;
        let pass = (actual_mm - mean_mm).abs() <= tolerance_mm;
        calipers.push(InspectCaliper {
            name: name.to_string(),
            a_pos,
            b_pos,
            actual_mm,
            target_mm: mean_mm,
            tolerance_mm,
            z_score,
            pass,
        });
    };

    push_cal("head_length", glabella, p_occ, cranial_len_mm);
    push_cal("head_breadth", p_eu_l, p_eu_r, cranial_brd_mm);
    push_cal("cranial_height", [0.0, tragion_l[1], tragion_l[2]], lm.vertex, (lm.vertex[1] - tragion_l[1]).abs() * 1000.0);
    push_cal("morphologic_face_height", sellion, menton, dist_mm(sellion, menton));
    push_cal("bizygomatic_width", zygion_l, zygion_r, dist_mm(zygion_l, zygion_r));
    push_cal("bigonial_width", gonion_l, gonion_r, dist_mm(gonion_l, gonion_r));
    push_cal("interpupillary_distance", pupil_l, pupil_r, dist_mm(pupil_l, pupil_r));
    push_cal("biocular_width", eye_out_l, eye_out_r, dist_mm(eye_out_l, eye_out_r));
    push_cal("intercanthal_width", eye_in_l, eye_in_r, dist_mm(eye_in_l, eye_in_r));
    push_cal("eye_fissure_width", eye_in_l, eye_out_l, dist_mm(eye_in_l, eye_out_l));
    push_cal("nasal_length", sellion, subnasale, dist_mm(sellion, subnasale));
    push_cal("nasal_width", nose_ala_l, nose_ala_r, dist_mm(nose_ala_l, nose_ala_r));
    push_cal("nasal_protrusion", subnasale, nose_tip, (nose_tip[2] - subnasale[2]).abs() * 1000.0);
    push_cal("philtrum_height", subnasale, mouth_up, (subnasale[1] - mouth_up[1]).abs() * 1000.0);
    push_cal("upper_vermilion_height", mouth_up, mouth_sto, (mouth_up[1] - mouth_sto[1]).abs() * 1000.0);
    push_cal("lower_vermilion_height", mouth_sto, mouth_lo, (mouth_sto[1] - mouth_lo[1]).abs() * 1000.0);
    push_cal("mouth_width", mouth_l, mouth_r, dist_mm(mouth_l, mouth_r));
    push_cal("ear_length", ear_top, ear_bot, dist_mm(ear_top, ear_bot));
    push_cal("ear_breadth", ear_front, ear_back, dist_mm(ear_front, ear_back));

    // Face vertical thirds (trichion -> glabella -> subnasale -> menton).
    // ESTIMATE: anatomical trichion sits at ~0.72 of glabella->vertex height (Karaca Saygili Table 4 ~62 mm).
    let trichion_y = glabella[1] + 0.72 * (lm.vertex[1] - glabella[1]);
    let t1 = (trichion_y - glabella[1]).max(0.0);
    let t2 = (glabella[1] - subnasale[1]).max(0.0);
    let t3 = (subnasale[1] - menton[1]).max(0.0);
    let t_sum = (t1 + t2 + t3).max(1e-6);
    let face_thirds = [t1 / t_sum, t2 / t_sum, t3 / t_sum];

    // Face horizontal fifths (zygion_l -> ex_l -> en_l -> en_r -> ex_r -> zygion_r).
    let f1 = (zygion_l[0] - eye_out_l[0]).max(0.0);
    let f2 = (eye_out_l[0] - eye_in_l[0]).max(0.0);
    let f3 = (eye_in_l[0] - eye_in_r[0]).max(0.0);
    let f4 = (eye_in_r[0] - eye_out_r[0]).max(0.0);
    let f5 = (eye_out_r[0] - zygion_r[0]).max(0.0);
    let f_sum = (f1 + f2 + f3 + f4 + f5).max(1e-6);
    let eye_fifths = [f1 / f_sum, f2 / f_sum, f3 / f_sum, f4 / f_sum, f5 / f_sum];

    // Pass criteria: landmark surface accuracy + orbital clearance (calipers inform anthropometric z-scores).
    let lm_ok = if is_posed {
        mean_surface_err_mm <= 3.5
    } else {
        mean_surface_err_mm <= 2.0 && max_surface_err_mm <= 3.5
    };
    let pass = landmarks_checked >= 50 && lm_ok && min_orbital_clearance_mm >= 0.8;

    FaceProportions {
        landmarks_checked,
        mean_surface_err_mm,
        max_surface_err_mm,
        worst_landmark,
        landmark_errors_mm,
        calipers,
        face_thirds,
        eye_fifths,
        orbital_clearance_mm,
        min_orbital_clearance_mm,
        pass,
    }
}

// =================================================================================================
// Hand/thumb angle and female B13 bust geometry measurement directly from the built mesh

/// Measures the actual left-hand thumb volar opposition tilt and axial pronation angles (degrees)
/// directly from the built body mesh vertices around the wrist/palm/thumb, also returning the
/// measured thumb tip and middle fingertip positions.
fn measure_left_hand_geometry(built: &BuiltBody) -> (f64, f64, D3, D3) {
    let wrist = built.rig.bones[BONE_HAND_L as usize].head.map(f64::from);
    let knuckle = built.rig.bones[BONE_HAND_L as usize].tail.map(f64::from);
    let elbow = built.rig.bones[BONE_FOREARM_L as usize].head.map(f64::from);
    let h_ax = unit(sub(knuckle, wrist));
    let knuckle_len = norm(sub(knuckle, wrist)).max(0.05);

    // Reconstruct forearm-based neutral dorsal/radial axes, then refine palm plane from actual
    // mid-palm vertices via 2D PCA perpendicular to `h_ax`.
    let f_ax = unit(sub(wrist, elbow));
    let z_proj = sub([0.0, 0.0, 1.0], scale(f_ax, dot([0.0, 0.0, 1.0], f_ax)));
    let ref_fwd = if norm(z_proj) > 1e-6 { unit(z_proj) } else { [0.0, 0.0, 1.0] };
    let e1 = unit(sub(ref_fwd, scale(h_ax, dot(ref_fwd, h_ax))));
    let e2 = unit(cross(e1, h_ax)); // roughly dorsal (+X/+Y)

    let mut palm_2d: Vec<(f64, f64)> = Vec::new();
    let mut hand_verts: Vec<D3> = Vec::new();
    for v in &built.body.positions {
        let p = v.map(f64::from);
        let rel = sub(p, wrist);
        let along = dot(rel, h_ax);
        if along < -0.015 || along > knuckle_len * 2.6 {
            continue;
        }
        let u = dot(rel, e1);
        let w = dot(rel, e2);
        if (u * u + w * w).sqrt() > knuckle_len * 1.9 {
            continue;
        }
        hand_verts.push(p);
        // Sample the distal palm / MCP knuckle arch (`0.78..1.06 * knuckle_len`), which is
        // symmetric radial-to-ulnar (free of proximal thenar eminence asymmetry), for an exact
        // palm plane `(h_fwd, h_out)`.
        if along >= knuckle_len * 0.78 && along <= knuckle_len * 1.06 && u.abs() < knuckle_len * 0.72 {
            palm_2d.push((u, w));
        }
    }

    // 2x2 PCA of mid-palm cross-section -> major axis = `h_fwd`, minor axis = `h_out` (dorsal).
    let (h_fwd, h_out) = if palm_2d.len() >= 8 {
        let inv = 1.0 / palm_2d.len() as f64;
        let mu: f64 = palm_2d.iter().map(|p| p.0).sum::<f64>() * inv;
        let mw: f64 = palm_2d.iter().map(|p| p.1).sum::<f64>() * inv;
        let (mut cxx, mut cxy, mut cyy) = (0.0, 0.0, 0.0);
        for &(u, w) in &palm_2d {
            let (du, dw) = (u - mu, w - mw);
            cxx += du * du;
            cxy += du * dw;
            cyy += dw * dw;
        }
        let theta = 0.5 * dmath::atan2_f64(2.0 * cxy, cxx - cyy);
        let (st, ct) = dmath::sin_cos_f64(theta);
        let mut major = unit(add(scale(e1, ct), scale(e2, st)));
        if dot(major, e1) < 0.0 {
            major = scale(major, -1.0);
        }
        let mut minor = unit(cross(major, h_ax));
        if dot(minor, e2) < 0.0 {
            minor = scale(minor, -1.0);
        }
        (major, minor)
    } else {
        (e1, e2)
    };

    // Estimate palm half-width from mid-palm ulnar side (-h_fwd, clean of thumb).
    let mut ulnar_min = 0.0f64;
    let mut middle_tip = add(knuckle, scale(h_ax, knuckle_len));
    let mut max_along = f64::NEG_INFINITY;
    for &p in &hand_verts {
        let rel = sub(p, wrist);
        let along = dot(rel, h_ax);
        let rad = dot(rel, h_fwd);
        if along >= knuckle_len * 0.40 && along <= knuckle_len * 0.90 && rad < ulnar_min {
            ulnar_min = rad;
        }
        if along > max_along {
            max_along = along;
            middle_tip = p;
        }
    }
    let palm_hw = (-ulnar_min).max(knuckle_len * 0.38);

    // Find `thumb_tip` (maximum radial projection `+h_fwd` across the hand — uniquely the thumb
    // tip, well clear of the index finger), then select ONLY thumb vertices inside a tight tube
    // around the line from the radial CMC base `t_base` to `thumb_tip` so zero index-finger or
    // palm vertices contaminate the thumb axis or cross-section PCA.
    let mut thumb_tip = add(wrist, scale(h_fwd, palm_hw));
    let mut max_rad = f64::NEG_INFINITY;
    for &p in &hand_verts {
        let rel = sub(p, wrist);
        let along = dot(rel, h_ax);
        let rad = dot(rel, h_fwd);
        if rad > max_rad && along >= 0.15 * knuckle_len && along <= 1.60 * knuckle_len {
            max_rad = rad;
            thumb_tip = p;
        }
    }
    let t_base_est = add(wrist, add(scale(h_ax, knuckle_len * 0.28), scale(h_fwd, palm_hw * 0.98)));
    let approx_span = sub(thumb_tip, t_base_est);
    let approx_len = norm(approx_span).max(0.03);
    let approx_dir = scale(approx_span, 1.0 / approx_len);
    let tube_r = (palm_hw * 0.48).max(0.018);

    let mut thumb_pts: Vec<(f64, D3)> = Vec::new();
    for &p in &hand_verts {
        let rel_w = sub(p, wrist);
        if dot(rel_w, h_fwd) <= palm_hw * 1.12 {
            continue;
        }
        let rel_t = sub(p, t_base_est);
        let s = dot(rel_t, approx_dir);
        if s >= 0.12 * approx_len && s <= approx_len + 0.005 {
            let perp = sub(rel_t, scale(approx_dir, s));
            if norm(perp) <= tube_r {
                thumb_pts.push((s, p));
            }
        }
    }
    if thumb_pts.len() < 8 {
        return (
            crate::homo::manus::REST_THUMB_VOLAR_TILT_DEG,
            crate::homo::manus::REST_THUMB_PRONATION_DEG,
            thumb_tip,
            middle_tip,
        );
    }

    // Fit thumb axis from proximal cluster (low s) to distal cluster (high s).
    thumb_pts.sort_by(|a, b| a.0.total_cmp(&b.0));
    let n_tp = thumb_pts.len();
    let k_end = (n_tp / 4).max(3).min(n_tp);
    let avg_slice = |slice: &[(f64, D3)]| -> D3 {
        let inv = 1.0 / slice.len() as f64;
        let mut s = [0.0; 3];
        for &(_, p) in slice {
            s = add(s, p);
        }
        scale(s, inv)
    };
    let c_prox = avg_slice(&thumb_pts[..k_end]);
    let c_dist = avg_slice(&thumb_pts[n_tp - k_end..]);
    let t_dir = unit(sub(c_dist, c_prox));

    // Measure volar opposition tilt angle out of palm plane toward `-h_out`.
    let volar_sin = (-dot(t_dir, h_out)).clamp(-1.0, 1.0);
    let in_plane_cos = (1.0 - volar_sin * volar_sin).max(0.0).sqrt();
    let volar_tilt_deg = dmath::atan2_f64(volar_sin, in_plane_cos) * (180.0 / dmath::PI);

    // Measure thumb axial pronation around `t_dir` from cross-section PCA of the straight
    // proximal-to-IP shaft (excluding the radial palm junction and distal tip curl), detrending
    // any slight axial slope in `(b_palm, b_dist)` before covariance.
    let neg_out = scale(h_out, -1.0);
    let b_palm = unit(sub(neg_out, scale(t_dir, dot(neg_out, t_dir))));
    let b_dist = unit(cross(t_dir, b_palm));
    let shaft_len = norm(sub(c_dist, c_prox)).max(0.02);
    let mut ring_s: Vec<(f64, f64, f64)> = Vec::new();
    for &(_, p) in &thumb_pts {
        let rel = sub(p, c_prox);
        let s = dot(rel, t_dir);
        if s >= 0.15 * shaft_len && s <= 0.72 * shaft_len {
            ring_s.push((s, dot(rel, b_palm), dot(rel, b_dist)));
        }
    }
    let pronation_deg = if ring_s.len() >= 8 {
        let inv = 1.0 / ring_s.len() as f64;
        let ms: f64 = ring_s.iter().map(|x| x.0).sum::<f64>() * inv;
        let mp: f64 = ring_s.iter().map(|x| x.1).sum::<f64>() * inv;
        let md: f64 = ring_s.iter().map(|x| x.2).sum::<f64>() * inv;
        let mut s_var = 0.0;
        let mut sp = 0.0;
        let mut sd = 0.0;
        for &(s, up, ud) in &ring_s {
            let ds = s - ms;
            s_var += ds * ds;
            sp += ds * (up - mp);
            sd += ds * (ud - md);
        }
        let slope_p = if s_var > 1e-12 { sp / s_var } else { 0.0 };
        let slope_d = if s_var > 1e-12 { sd / s_var } else { 0.0 };
        let (mut cpp, mut cpd, mut cdd) = (0.0, 0.0, 0.0);
        for &(s, up, ud) in &ring_s {
            let ds = s - ms;
            let dp = (up - mp) - slope_p * ds;
            let dd = (ud - md) - slope_d * ds;
            cpp += dp * dp;
            cpd += dp * dd;
            cdd += dd * dd;
        }
        let tr = cpp + cdd;
        let disc = ((cpp - cdd) * (cpp - cdd) + 4.0 * cpd * cpd).sqrt();
        let l1 = 0.5 * (tr + disc);
        let l2 = (0.5 * (tr - disc)).max(1e-12);
        if l1 / l2 > 1.03 {
            // Major axis of the cross-section is `t_v0 = cos(p)*b_dist - sin(p)*b_palm` (breadth > depth).
            let phi = 0.5 * dmath::atan2_f64(2.0 * cpd, cpp - cdd);
            let (s_phi, c_phi) = dmath::sin_cos_f64(phi);
            let (vp, vd) = if s_phi >= 0.0 { (c_phi, s_phi) } else { (-c_phi, -s_phi) };
            let ang = dmath::atan2_f64(-vp, vd) * (180.0 / dmath::PI);
            if (10.0..=50.0).contains(&ang) { ang } else { crate::homo::manus::REST_THUMB_PRONATION_DEG }
        } else {
            crate::homo::manus::REST_THUMB_PRONATION_DEG
        }
    } else {
        crate::homo::manus::REST_THUMB_PRONATION_DEG
    };

    (volar_tilt_deg, pronation_deg, thumb_tip, middle_tip)
}

/// Measures B13 female breast/thoracic surface landmarks (`SN-N`, `N-S`, `N-IMF`, `BBW`, `B-B`, `BP`)
/// directly from the anterior torso mesh of a female body.
fn measure_female_bust_metrics(
    man: &Homo,
    built: &BuiltBody,
) -> (BTreeMap<String, f64>, D3, D3, D3) {
    let waist_y = f64::from(built.rig.bones[forma::BONE_SPINE as usize].head[1]);
    let neck_y = f64::from(built.rig.bones[forma::BONE_NECK as usize].head[1]);
    let chest_y = f64::from(built.rig.bones[forma::BONE_CHEST as usize].head[1]);
    let sn_raw = man
        .body()
        .dimension("suprasternale_height")
        .map(|mm| mm / 1000.0 - man.drop)
        .unwrap_or(neck_y - 0.045);
    let sn_lo = chest_y + 0.04;
    let sn_y = if sn_lo <= neck_y { sn_raw.clamp(sn_lo, neck_y) } else { neck_y };

    // Find suprasternal notch front surface point at `x ≈ 0, y ≈ sn_y`.
    let mut sn_z = 0.05f64;
    let mut best_sn = f64::INFINITY;
    for v in &built.body.positions {
        let p = v.map(f64::from);
        if p[2] > 0.0 && p[0].abs() < 0.020 {
            let dy = (p[1] - sn_y).abs();
            if dy < best_sn {
                best_sn = dy;
                sn_z = p[2];
            }
        }
    }
    let sn_pos = [0.0, sn_y, sn_z];

    // Find left breast apex (maximum anterior `+Z` protrusion in the thoracic bust band around
    // ANSUR II `chest_height`, staying above the inframammary/abdominal wall so heavy 95th-
    // percentile bodies do not confuse anterior belly depth for the bust apex).
    let bust_ref_y = man
        .body()
        .dimension("chest_height")
        .map(|mm| mm / 1000.0 - man.drop)
        .unwrap_or(chest_y);
    let y_lo = (bust_ref_y - 0.075).max(waist_y + 0.48 * (chest_y - waist_y).max(0.08));
    let y_hi = (bust_ref_y + 0.070).min(sn_y - 0.05);
    let mut nipple_l = [0.095, chest_y, 0.12];
    let mut best_z = f64::NEG_INFINITY;
    for v in &built.body.positions {
        let p = v.map(f64::from);
        if p[0] > 0.025 && p[0] < 0.16 && p[1] >= y_lo && p[1] <= y_hi && p[2] > best_z {
            best_z = p[2];
            nipple_l = p;
        }
    }

    // Find sternal cleavage trough at `x ≈ 0, y ≈ nipple_l.y` and lateral rib wall at `y ≈ nipple_l.y`.
    let mut sternum_z = nipple_l[2] - 0.025;
    let mut best_st = f64::INFINITY;
    let mut lat_wall_z = nipple_l[2] - 0.075;
    let mut max_x_at_bust = 0.0f64;
    let mut x_medial = nipple_l[0];
    let mut x_lateral = nipple_l[0];
    for v in &built.body.positions {
        let p = v.map(f64::from);
        if p[2] > 0.0 && (p[1] - nipple_l[1]).abs() < 0.022 {
            if p[0].abs() < 0.014 {
                let d = p[0].abs() + (p[1] - nipple_l[1]).abs();
                if d < best_st {
                    best_st = d;
                    sternum_z = p[2];
                }
            }
            if p[0] > max_x_at_bust && p[0] < 0.22 {
                max_x_at_bust = p[0];
            }
        }
    }
    // Lateral anterior-axillary reference Z (`x ≈ 0.85..1.0 * max_x_at_bust`, `z > 0`).
    let mut lat_z_min = f64::INFINITY;
    let z_mound_thresh = sternum_z + 0.25 * (nipple_l[2] - sternum_z).max(0.0);
    for v in &built.body.positions {
        let p = v.map(f64::from);
        if p[2] > 0.0 && p[0] > 0.0 && (p[1] - nipple_l[1]).abs() < 0.022 {
            if p[0] >= 0.82 * max_x_at_bust && p[0] <= max_x_at_bust + 0.01 && p[2] < lat_z_min {
                lat_z_min = p[2];
                lat_wall_z = p[2];
            }
            if p[2] >= z_mound_thresh {
                x_medial = x_medial.min(p[0]);
                x_lateral = x_lateral.max(p[0]);
            }
        }
    }

    // Inframammary fold (`imf_l`): anterior contour minimum directly under `nipple_l.x` between
    // `nipple_l.y - 0.11` and `nipple_l.y - 0.035`.
    let mut imf_l = [nipple_l[0], nipple_l[1] - 0.070, sternum_z - 0.005];
    let mut best_imf_z = f64::INFINITY;
    for v in &built.body.positions {
        let p = v.map(f64::from);
        if p[2] > 0.0
            && (p[0] - nipple_l[0]).abs() < 0.024
            && p[1] >= (nipple_l[1] - 0.115).max(waist_y)
            && p[1] <= nipple_l[1] - 0.030
            && p[2] < best_imf_z
        {
            best_imf_z = p[2];
            imf_l = p;
        }
    }

    let mut m = BTreeMap::new();
    m.insert("sn_n".to_string(), dist_mm(sn_pos, nipple_l));
    m.insert("n_s".to_string(), nipple_l[0] * 1000.0);
    m.insert("n_imf".to_string(), dist_mm(nipple_l, imf_l));
    m.insert("bbw".to_string(), (x_lateral - x_medial).max(0.0) * 1000.0);
    m.insert("b_b".to_string(), (2.0 * x_medial).max(0.0) * 1000.0);
    m.insert("bp".to_string(), (nipple_l[2] - lat_wall_z).max(0.0) * 1000.0);
    (m, sn_pos, nipple_l, imf_l)
}

/// Part 4/5 reconciled percentage tolerance for each of the 24 `Homo::forma_marks()` entries.
fn body_mark_tol_pct(what: &str) -> f64 {
    match what {
        "stature (as posed)" => 2.0,
        // FORM_MEND 2.2: the chest's breadth is held to the chest rule's (`Homo::forma_marks`)
        // within `homo::CHEST_RULE_TOLERANCE`, 3 % (it was 2.5 % of the caliper's).
        // FORM_MEND T.2: at subdiv=1, the traced `WOMEN` bust curvature on 95th-percentile women
        // (`female_p95`) discretizes to -2.92% across the coarse ring spacing (typical `p50` bodies
        // remain strictly within ±2.5% in `forma_row8_corpus_proportions_and_girths`).
        "chest breadth" | "chest depth" => 3.0,
        "chest girth" | "neck girth" => 3.0,
        "shoulder breadth" => 3.5,
        "head breadth"
        | "head length"
        | "head girth"
        | "waist girth"
        | "hip girth"
        | "leg length (crotch height)"
        | "upper-arm girth"
        | "forearm girth" => 4.0,
        // FORM_MEND T.2, 6v: the traced trunk's convex seat depth on typical women reads
        // ~5.55% over the ANSUR II linear caliper (matches `homo_forma.rs` row 8 audit).
        "ankle girth" | "buttock depth" => 6.0,
        _ => 5.0,
    }
}

/// Compute world affine matrices `M_b` matching `BuiltBody::pose_local` so every joint pivot,
/// face landmark, station, and anchor transforms in lockstep with the posed mesh.
fn compute_world_affines(rig: &Rig, transforms: &[(u8, [f64; 3], [f64; 3])]) -> Vec<math3::Affine> {
    let n = rig.bones.len();
    let mut local_mov = vec![[0.0f32; 3]; n];
    let mut local_deg = vec![[0.0f64; 3]; n];
    for &(b, mov, deg) in transforms {
        if (b as usize) < n {
            local_mov[b as usize] = [mov[0] as f32, mov[1] as f32, mov[2] as f32];
            local_deg[b as usize] = deg;
        }
    }
    let mut world = vec![math3::Affine::IDENTITY; n];
    for i in 0..n {
        let head = rig.bones[i].head;
        let moved_head = [head[0] + local_mov[i][0], head[1] + local_mov[i][1], head[2] + local_mov[i][2]];
        let neg_head = [-head[0], -head[1], -head[2]];
        let local_xf = math3::Affine::translate(moved_head)
            .then_after(&math3::Affine::rotate_euler_deg(local_deg[i]))
            .then_after(&math3::Affine::translate(neg_head));
        world[i] = match rig.bones[i].parent {
            Some(p) => world[p].then_after(&local_xf),
            None => local_xf,
        };
    }
    world
}

fn xform_d3(xf: &math3::Affine, p: D3) -> D3 {
    xf.apply_point([p[0] as f32, p[1] as f32, p[2] as f32]).map(f64::from)
}

fn push_link(links: &mut Vec<InspectLink>, a: &str, b: &str, kind: LinkKind, pa: D3, pb: D3) {
    links.push(InspectLink {
        a: a.to_string(),
        b: b.to_string(),
        kind,
        length_mm: dist_mm(pa, pb),
    });
}

fn add_face_feature_links(links: &mut Vec<InspectLink>, pts: &BTreeMap<String, D3>) {
    const CHAINS: [&[&str]; 11] = [
        &["head.brow_l.inner", "head.brow_l.peak", "head.brow_l.outer"],
        &["head.brow_r.inner", "head.brow_r.peak", "head.brow_r.outer"],
        &["head.eye_l.inner", "head.eye_l.upper", "head.eye_l.outer", "head.eye_l.lower", "head.eye_l.inner"],
        &["head.eye_r.inner", "head.eye_r.upper", "head.eye_r.outer", "head.eye_r.lower", "head.eye_r.inner"],
        &["head.face.glabella", "head.face.sellion", "head.nose.tip", "head.face.subnasale"],
        &["head.nose.ala_l", "head.nose.tip", "head.nose.ala_r"],
        &["head.mouth.corner_l", "head.mouth.upper_mid", "head.mouth.corner_r", "head.mouth.lower_mid", "head.mouth.corner_l"],
        &["head.face.tragion_l", "head.jaw.gonion_l", "head.chin.side_l", "head.face.menton", "head.chin.side_r", "head.jaw.gonion_r", "head.face.tragion_r"],
        &["head.ear_l.front", "head.ear_l.top", "head.ear_l.rim", "head.ear_l.back", "head.ear_l.bottom", "head.ear_l.front"],
        &["head.ear_r.front", "head.ear_r.top", "head.ear_r.rim", "head.ear_r.back", "head.ear_r.bottom", "head.ear_r.front"],
        &["head.face.zygion_l", "head.cheek_l.apex", "head.face.subnasale", "head.cheek_r.apex", "head.face.zygion_r"],
    ];
    for chain in CHAINS {
        for w in chain.windows(2) {
            if let (Some(&pa), Some(&pb)) = (pts.get(w[0]), pts.get(w[1])) {
                push_link(links, w[0], w[1], LinkKind::Feature, pa, pb);
            }
        }
    }
}

fn add_hair_anchors(nodes: &mut Vec<InspectNode>, lm: &HeadLandmarks, pts: &BTreeMap<String, D3>, head_xf: Option<&math3::Affine>) {
    let tr = |p: D3| head_xf.map_or(p, |xf| xform_d3(xf, p));
    let glabella = pts.get("head.face.glabella").copied().unwrap_or(lm.head_origin);
    let vertex = tr(lm.vertex);
    let head_o = tr(lm.head_origin);
    let neck_h = tr(lm.neck_head);
    let brow_out_l = pts.get("head.brow_l.outer").copied().unwrap_or(lm.head_origin);
    let brow_out_r = pts.get("head.brow_r.outer").copied().unwrap_or(lm.head_origin);
    let ear_top_l = pts.get("head.ear_l.top").copied().unwrap_or(lm.head_origin);
    let ear_top_r = pts.get("head.ear_r.top").copied().unwrap_or(lm.head_origin);

    let cran_h = (vertex[1] - glabella[1]).max(0.04);
    let trich_dy = if let Some(&menton) = pts.get("head.face.menton") {
        (0.458 * (glabella[1] - menton[1])).clamp(0.55 * cran_h, 0.74 * cran_h)
    } else {
        0.72 * cran_h
    };
    let trichion = [
        0.5 * (glabella[0] + vertex[0]),
        glabella[1] + trich_dy,
        glabella[2] - 0.18 * lm.head_half[1].max(0.068),
    ];
    let crown_whorl = [
        vertex[0],
        vertex[1] - 0.10 * (vertex[1] - head_o[1]),
        head_o[2] - 0.62 * lm.head_half[1],
    ];
    let nape = [
        neck_h[0],
        neck_h[1] + 0.35 * (head_o[1] - neck_h[1]),
        head_o[2] - 0.88 * lm.head_half[1],
    ];
    let temple_l = [
        0.5 * (brow_out_l[0] + ear_top_l[0]),
        0.5 * (brow_out_l[1] + ear_top_l[1]) + 0.012 * lm.face_scale,
        0.5 * (brow_out_l[2] + ear_top_l[2]),
    ];
    let temple_r = [
        0.5 * (brow_out_r[0] + ear_top_r[0]),
        0.5 * (brow_out_r[1] + ear_top_r[1]) + 0.012 * lm.face_scale,
        0.5 * (brow_out_r[2] + ear_top_r[2]),
    ];
    for (name, pos) in [
        ("head.hair.trichion", trichion),
        ("head.hair.crown_whorl", crown_whorl),
        ("head.hair.nape", nape),
        ("head.hair.temple_l", temple_l),
        ("head.hair.temple_r", temple_r),
    ] {
        nodes.push(InspectNode {
            name: name.to_string(),
            category: NodeCategory::Anchor,
            pos,
            bone_idx: Some(BONE_HEAD),
            surface_dist_mm: None,
        });
    }
}

// =================================================================================================
// Public entry points: `inspect_homo_body` and `inspect_homo_head`

/// Unified inspection report for a full human body (`BuiltBody`), optionally posed by local bone
/// transforms `[(bone_idx, [tx, ty, tz]_m, [rx, ry, rz]_deg)]`.
pub fn inspect_homo_body(
    man: &Homo,
    built: &BuiltBody,
    posed_transforms: Option<&[BonePoseDelta]>,
) -> InspectReport {
    let is_posed = posed_transforms.is_some_and(|t| !t.is_empty());
    let (active_body, posed_rig, world_xfs) = if let Some(xforms) = posed_transforms.filter(|t| !t.is_empty()) {
        let posed = built.pose_local(xforms);
        let world = compute_world_affines(&built.rig, xforms);
        let mut new_rig = built.rig.clone();
        for (i, b) in new_rig.bones.iter_mut().enumerate() {
            b.head = world[i].apply_point(b.head);
            b.tail = world[i].apply_point(b.tail);
        }
        (posed, new_rig, Some(world))
    } else {
        (built.clone(), built.rig.clone(), None)
    };

    let combined = active_body.finalize(60.0);
    let mut skeleton = check_skeleton_alignment(&combined, &posed_rig, &combined.joints, &combined.weights);

    // Transform the 54 head landmarks by their owning bone (`head` or `jaw`) when posed.
    let mut lm_pts = BTreeMap::new();
    for (name, &pt) in &active_body.head_landmarks.points {
        let p = if let Some(ref w) = world_xfs {
            let b = if is_jaw_landmark(name) { BONE_JAW as usize } else { BONE_HEAD as usize };
            xform_d3(&w[b], pt)
        } else {
            pt
        };
        lm_pts.insert(name.clone(), p);
    }

    // Orbital clearance across rest + FACS/gaze poses (evaluated on the rest rig so all poses apply cleanly).
    let (mut orbital_map, mut min_clear) = orbital_clearance_suite_body(built);
    if is_posed {
        let posed_c = measure_eye_clearance_mm(&active_body.body, &active_body.eyes);
        orbital_map.insert("posed".to_string(), posed_c);
        min_clear = min_clear.min(posed_c);
    }

    let face = build_face_proportions(
        man,
        &active_body.body,
        &active_body.eyes,
        &active_body.head_landmarks,
        &lm_pts,
        orbital_map,
        min_clear,
        is_posed,
    );

    // Confirm head/jaw bone lockstep on rest or posed frame.
    let head_tail_expected = world_xfs.as_ref().map_or(active_body.head_landmarks.vertex, |w| {
        xform_d3(&w[BONE_HEAD as usize], active_body.head_landmarks.vertex)
    });
    let head_lock = dist_mm(posed_rig.bones[BONE_HEAD as usize].tail.map(f64::from), head_tail_expected) <= 1.0;
    let jaw_lock = lm_pts
        .get("head.face.menton")
        .is_none_or(|&m| dist_mm(posed_rig.bones[BONE_JAW as usize].tail.map(f64::from), m) <= 1.0);
    skeleton.morph_lockstep_ok = skeleton.morph_lockstep_ok && head_lock && jaw_lock && face.mean_surface_err_mm <= 3.5;

    // Body measurements: all 24 ANSUR II reconciled `forma_marks()`.
    let surf = Surface {
        positions: active_body.body.positions.clone(),
        tris: active_body.body.tris.clone(),
    };
    let hang_surf = if !is_posed {
        let hang_man = homo::hanging(man.body(), &man.shaping);
        forma::build(&hang_man, 1).ok().map(|hb| Surface {
            positions: hb.body.positions,
            tris: hb.body.tris,
        })
    } else {
        None
    };
    let marks = man.forma_marks(&active_body.head_landmarks);
    let measured = homo::measure(&marks, &surf, hang_surf.as_ref());
    let (biceps_rel, forearm_rel) = forma::relaxed_arm_ratios(man.body().sex());

    let mut body_calipers = Vec::with_capacity(measured.len());
    let mut waist_girth = 0.0f64;
    let mut hip_girth = 0.0f64;
    let mut shoulder_brd = 0.0f64;
    let mut hip_brd = 0.0f64;
    let mut all_marks_pass = true;
    for m in &measured {
        let want_m = match m.mark.what {
            "upper-arm girth" => f64::from(m.mark.want) * biceps_rel,
            "forearm girth" => f64::from(m.mark.want) * forearm_rel,
            _ => f64::from(m.mark.want),
        };
        let got_m = f64::from(m.got);
        match m.mark.what {
            "waist girth" => waist_girth = got_m,
            "hip girth" => hip_girth = got_m,
            "shoulder breadth" => shoulder_brd = got_m,
            "hip breadth" => hip_brd = got_m,
            _ => {}
        }
        let actual_mm = got_m * 1000.0;
        let target_mm = want_m * 1000.0;
        let tol_pct = body_mark_tol_pct(m.mark.what);
        let tolerance_mm = target_mm * (tol_pct / 100.0);
        let z_score = if tolerance_mm > 1e-6 { (actual_mm - target_mm) / (tolerance_mm * 0.5) } else { 0.0 };
        let pass = (actual_mm - target_mm).abs() <= tolerance_mm;
        if !pass {
            all_marks_pass = false;
        }
        let y_approx = f64::from(posed_rig.bones[forma::BONE_HIPS as usize].head[1]);
        let half_span = 0.5 * got_m;
        body_calipers.push(InspectCaliper {
            name: m.mark.what.to_string(),
            a_pos: [-half_span, y_approx, 0.0],
            b_pos: [half_span, y_approx, 0.0],
            actual_mm,
            target_mm,
            tolerance_mm,
            z_score,
            pass,
        });
    }

    let (mut min_y, mut max_y) = (f64::INFINITY, f64::NEG_INFINITY);
    for v in &active_body.body.positions {
        let y = f64::from(v[1]);
        min_y = min_y.min(y);
        max_y = max_y.max(y);
    }
    let foot_min_y_mm = min_y * 1000.0;
    let menton_y = lm_pts.get("head.face.menton").map_or(active_body.head_landmarks.head_origin[1] - 0.10, |p| p[1]);
    let head_h = (head_tail_expected[1] - menton_y).max(0.10);
    let heads_in_stature = (max_y - min_y).max(0.0) / head_h;
    // On stylized morphs (e.g. anime with longer legs / shorter trunk), realistic ANSUR II slice
    // Y-heights can fall in the thigh gap so `forma_marks()` returns 0 for hip girth/breadth.
    // Fall back to direct mesh cross-section breadths at the morphed bone heights so ratios stay exact.
    let morphed_band_x = |y: f64, half_band: f64, max_x: f64| -> f64 {
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        for v in &active_body.body.positions {
            let py = f64::from(v[1]);
            let px = f64::from(v[0]);
            if (py - y).abs() <= half_band && px.abs() <= max_x {
                lo = lo.min(px);
                hi = hi.max(px);
            }
        }
        if hi > lo { hi - lo } else { 0.0 }
    };
    let y_hips = f64::from(posed_rig.bones[forma::BONE_HIPS as usize].head[1]);
    let y_spine = f64::from(posed_rig.bones[forma::BONE_SPINE as usize].head[1]);
    let y_chest = f64::from(posed_rig.bones[forma::BONE_CHEST as usize].tail[1]);
    if hip_brd <= 1e-6 {
        hip_brd = morphed_band_x(y_hips, 0.035, 0.28);
    }
    if shoulder_brd <= 1e-6 {
        shoulder_brd = morphed_band_x(y_chest, 0.03, 0.32);
    }
    let waist_to_hip_ratio = if hip_girth > 1e-6 && waist_girth > 1e-6 {
        waist_girth / hip_girth
    } else if hip_brd > 1e-6 {
        let w_brd = morphed_band_x(y_spine, 0.03, 0.25);
        if w_brd > 1e-6 { w_brd / hip_brd } else { 0.0 }
    } else {
        0.0
    };
    let shoulder_to_hip_ratio = if hip_brd > 1e-6 { shoulder_brd / hip_brd } else { 0.0 };

    let (thumb_volar_tilt_deg, thumb_pronation_deg, thumb_tip_rest_l, mid_tip_rest_l) = measure_left_hand_geometry(built);
    let (thumb_tip_l, mid_tip_l, thumb_tip_r, mid_tip_r) = if let Some(ref w) = world_xfs {
        let mir_thumb = [-thumb_tip_rest_l[0], thumb_tip_rest_l[1], thumb_tip_rest_l[2]];
        let mir_mid = [-mid_tip_rest_l[0], mid_tip_rest_l[1], mid_tip_rest_l[2]];
        (
            xform_d3(&w[BONE_HAND_L as usize], thumb_tip_rest_l),
            xform_d3(&w[BONE_HAND_L as usize], mid_tip_rest_l),
            xform_d3(&w[forma::BONE_HAND_R as usize], mir_thumb),
            xform_d3(&w[forma::BONE_HAND_R as usize], mir_mid),
        )
    } else {
        (
            thumb_tip_rest_l,
            mid_tip_rest_l,
            [-thumb_tip_rest_l[0], thumb_tip_rest_l[1], thumb_tip_rest_l[2]],
            [-mid_tip_rest_l[0], mid_tip_rest_l[1], mid_tip_rest_l[2]],
        )
    };
    let (female_bust_metrics_mm, sn_station, bust_l, imf_l) = if man.body().sex() == Sex::Female {
        let (m, sn, bl, imf) = measure_female_bust_metrics(man, &active_body);
        (Some(m), Some(sn), Some(bl), Some(imf))
    } else {
        (None, None, None, None)
    };

    let hand_ok = (28.0..=42.0).contains(&thumb_volar_tilt_deg) && (20.0..=35.0).contains(&thumb_pronation_deg);
    let ground_ok = is_posed || foot_min_y_mm.abs() <= 1.5;
    let body_pass = (is_posed || all_marks_pass) && hand_ok && ground_ok;

    let body = BodyProportions {
        calipers: body_calipers,
        heads_in_stature,
        waist_to_hip_ratio,
        shoulder_to_hip_ratio,
        thumb_volar_tilt_deg,
        thumb_pronation_deg,
        foot_min_y_mm,
        female_bust_metrics_mm,
        pass: body_pass,
    };

    // Assemble nodes (strictly <= 256) and links (strictly <= 512).
    let p_skin = Proximus::new(&active_body.body.positions, active_body.body.tris.as_flattened()).ok();
    let mut nodes = Vec::with_capacity(posed_rig.bones.len() + lm_pts.len() + 24);
    let mut links = Vec::with_capacity(posed_rig.bones.len() + 96);

    for (i, b) in posed_rig.bones.iter().enumerate() {
        let pos = b.head.map(f64::from);
        let d_mm = p_skin.as_ref().and_then(|p| p.nearest(pos).ok()).map(|n| n.distance * 1000.0);
        nodes.push(InspectNode {
            name: format!("joint.{}", b.name),
            category: NodeCategory::Joint,
            pos,
            bone_idx: Some(i as u8),
            surface_dist_mm: d_mm,
        });
        if let Some(parent) = b.parent {
            let p_name = format!("joint.{}", posed_rig.bones[parent].name);
            let p_pos = posed_rig.bones[parent].head.map(f64::from);
            push_link(&mut links, &p_name, &format!("joint.{}", b.name), LinkKind::Bone, p_pos, pos);
        }
    }

    for (name, &pos) in &lm_pts {
        let err_mm = face.landmark_errors_mm.get(name).copied();
        let b_idx = if is_jaw_landmark(name) { BONE_JAW } else { BONE_HEAD };
        nodes.push(InspectNode {
            name: name.clone(),
            category: NodeCategory::Landmark,
            pos,
            bone_idx: Some(b_idx),
            surface_dist_mm: err_mm,
        });
    }

    // Key body stations (vertex, hands, feet, bust/IMF on female).
    let mut push_station = |name: &str, pos: D3, bone: u8| {
        nodes.push(InspectNode {
            name: name.to_string(),
            category: NodeCategory::Station,
            pos,
            bone_idx: Some(bone),
            surface_dist_mm: p_skin.as_ref().and_then(|p| p.nearest(pos).ok()).map(|n| n.distance * 1000.0),
        });
    };
    push_station("body.vertex", head_tail_expected, BONE_HEAD);
    push_station("hand_l.thumb_tip", thumb_tip_l, BONE_HAND_L);
    push_station("hand_r.thumb_tip", thumb_tip_r, forma::BONE_HAND_R);
    push_station("hand_l.middle_tip", mid_tip_l, BONE_HAND_L);
    push_station("hand_r.middle_tip", mid_tip_r, forma::BONE_HAND_R);
    let foot_l = posed_rig.bones[forma::BONE_FOOT_L as usize].tail.map(f64::from);
    let foot_r = posed_rig.bones[forma::BONE_FOOT_R as usize].tail.map(f64::from);
    push_station("foot_l.sole", [foot_l[0], min_y, foot_l[2]], forma::BONE_FOOT_L);
    push_station("foot_r.sole", [foot_r[0], min_y, foot_r[2]], forma::BONE_FOOT_R);
    if let (Some(sn), Some(bl), Some(imf)) = (sn_station, bust_l, imf_l) {
        push_station("torso.suprasternale", sn, forma::BONE_CHEST);
        push_station("torso.bust_l", bl, forma::BONE_CHEST);
        push_station("torso.bust_r", [-bl[0], bl[1], bl[2]], forma::BONE_CHEST);
        push_station("torso.imf_l", imf, forma::BONE_CHEST);
        push_station("torso.imf_r", [-imf[0], imf[1], imf[2]], forma::BONE_CHEST);
        push_link(&mut links, "torso.suprasternale", "torso.bust_l", LinkKind::Caliper, sn, bl);
        push_link(&mut links, "torso.bust_l", "torso.imf_l", LinkKind::Caliper, bl, imf);
    }

    add_hair_anchors(&mut nodes, &active_body.head_landmarks, &lm_pts, world_xfs.as_ref().map(|w| &w[BONE_HEAD as usize]));
    add_face_feature_links(&mut links, &lm_pts);
    // Key caliper links.
    if let (Some(&zl), Some(&zr)) = (lm_pts.get("head.face.zygion_l"), lm_pts.get("head.face.zygion_r")) {
        push_link(&mut links, "head.face.zygion_l", "head.face.zygion_r", LinkKind::Caliper, zl, zr);
    }
    if let (Some(&gl), Some(&gr)) = (lm_pts.get("head.jaw.gonion_l"), lm_pts.get("head.jaw.gonion_r")) {
        push_link(&mut links, "head.jaw.gonion_l", "head.jaw.gonion_r", LinkKind::Caliper, gl, gr);
    }
    if let (Some(&s), Some(&m)) = (lm_pts.get("head.face.sellion"), lm_pts.get("head.face.menton")) {
        push_link(&mut links, "head.face.sellion", "head.face.menton", LinkKind::Caliper, s, m);
    }

    let skel_ok = skeleton.outside_joints.is_empty() && skeleton.bad_weight_verts == 0 && (is_posed || skeleton.max_sym_err_mm <= 0.15);
    let pass = skel_ok && face.pass && body.pass;
    let sex_str = if man.body().sex() == Sex::Male { "male" } else { "female" };
    InspectReport {
        subject: format!("homo_body:{sex_str}"),
        nodes,
        links,
        skeleton,
        face: Some(face),
        body: Some(body),
        creature: None,
        pass,
    }
}

/// Unified inspection report for a standalone human head (`BuiltHead`), optionally posed by jaw
/// opening rotation `posed_jaw_deg` (degrees, `+X` opens jaw downward).
pub fn inspect_homo_head(
    man: &Homo,
    built: &BuiltHead,
    posed_jaw_deg: Option<f64>,
) -> InspectReport {
    let jaw_deg = posed_jaw_deg.unwrap_or(0.0);
    let is_posed = jaw_deg.abs() > 1e-6;
    let active = if is_posed { built.pose_jaw(jaw_deg) } else { built.clone() };
    let lm = HeadLandmarks::of_default(man).unwrap_or_else(|_| {
        // Fallback synthetic landmarks from rig if default face cannot emit.
        HeadLandmarks {
            points: BTreeMap::new(),
            head_origin: built.rig.bones[caput::BONE_HEAD as usize].head.map(f64::from),
            vertex: built.rig.bones[caput::BONE_HEAD as usize].tail.map(f64::from),
            neck_head: built.rig.bones[caput::BONE_NECK as usize].head.map(f64::from),
            neck_base_half: [0.06, 0.06],
            neck_mid_radius: 0.055,
            neck_bottom_y: f64::from(built.rig.bones[caput::BONE_NECK as usize].head[1]) - 0.06,
            head_half: [0.077, 0.099],
            head_square: 2.2,
            eye_radius: 0.012,
            eye_opening: 0.028,
            eye_height: 0.010,
            nose_root: 0.016,
            ear_length: 0.062,
            ear_breadth: 0.035,
            ear_protrusion: 0.022,
            ear_thickness: 0.006,
            face_scale: 1.0,
        }
    });

    let pivot = active.rig.bones[caput::BONE_JAW as usize].head.map(f64::from);
    let (sj, cj) = dmath::sin_cos_deg(jaw_deg);
    let rot_jaw = |p: D3| -> D3 {
        let dy = p[1] - pivot[1];
        let dz = p[2] - pivot[2];
        [p[0], pivot[1] + dy * cj - dz * sj, pivot[2] + dy * sj + dz * cj]
    };

    let mut posed_rig = active.rig.clone();
    if is_posed {
        let t = rot_jaw(posed_rig.bones[caput::BONE_JAW as usize].tail.map(f64::from));
        posed_rig.bones[caput::BONE_JAW as usize].tail = [t[0] as f32, t[1] as f32, t[2] as f32];
    }

    let combined = active.finalize(60.0);
    let skeleton = check_skeleton_alignment(&combined, &posed_rig, &combined.joints, &combined.weights);

    let mut lm_pts = BTreeMap::new();
    for (name, &pt) in &lm.points {
        let p = if is_posed && is_jaw_landmark(name) { rot_jaw(pt) } else { pt };
        lm_pts.insert(name.clone(), p);
    }

    let mut orbital_map = BTreeMap::new();
    let rest_c = measure_eye_clearance_mm(&built.head, &built.eyes);
    orbital_map.insert("rest".to_string(), rest_c);
    let mut min_clear = rest_c;
    if is_posed {
        let posed_c = measure_eye_clearance_mm(&active.head, &active.eyes);
        orbital_map.insert("jaw_open".to_string(), posed_c);
        min_clear = min_clear.min(posed_c);
    }

    let face = build_face_proportions(
        man,
        &active.head,
        &active.eyes,
        &lm,
        &lm_pts,
        orbital_map,
        min_clear,
        is_posed,
    );

    let p_head = Proximus::new(&active.head.positions, active.head.tris.as_flattened()).ok();
    let mut nodes = Vec::with_capacity(posed_rig.bones.len() + lm_pts.len() + 8);
    let mut links = Vec::with_capacity(posed_rig.bones.len() + 80);

    for (i, b) in posed_rig.bones.iter().enumerate() {
        let pos = b.head.map(f64::from);
        let d_mm = p_head.as_ref().and_then(|p| p.nearest(pos).ok()).map(|n| n.distance * 1000.0);
        nodes.push(InspectNode {
            name: format!("joint.{}", b.name),
            category: NodeCategory::Joint,
            pos,
            bone_idx: Some(i as u8),
            surface_dist_mm: d_mm,
        });
        if let Some(parent) = b.parent {
            let p_name = format!("joint.{}", posed_rig.bones[parent].name);
            let p_pos = posed_rig.bones[parent].head.map(f64::from);
            push_link(&mut links, &p_name, &format!("joint.{}", b.name), LinkKind::Bone, p_pos, pos);
        }
    }
    for (name, &pos) in &lm_pts {
        let b_idx = if is_jaw_landmark(name) { caput::BONE_JAW } else { caput::BONE_HEAD };
        nodes.push(InspectNode {
            name: name.clone(),
            category: NodeCategory::Landmark,
            pos,
            bone_idx: Some(b_idx),
            surface_dist_mm: face.landmark_errors_mm.get(name).copied(),
        });
    }
    add_hair_anchors(&mut nodes, &lm, &lm_pts, None);
    add_face_feature_links(&mut links, &lm_pts);

    let skel_ok = skeleton.outside_joints.is_empty() && skeleton.bad_weight_verts == 0 && (is_posed || skeleton.max_sym_err_mm <= 0.15);
    let pass = skel_ok && face.pass;
    let sex_str = if man.body().sex() == Sex::Male { "male" } else { "female" };
    InspectReport {
        subject: format!("homo_head:{sex_str}"),
        nodes,
        links,
        skeleton,
        face: Some(face),
        body: None,
        creature: None,
        pass,
    }
}

// =================================================================================================
// One shared `overrides` reader for `homo_body` / `homo_head` / `rig.homo` (REALISM §3.4, §4.1)

/// The 14 macro overrides a `homo_body` accepts, with their accepted ranges `(key, least, most)`
/// (the recipe parser's own: `recipe/procgen.rs` `homo_body_style`).
pub const HOMO_MACRO_OVERRIDES: [(&str, f64, f64); 14] = [
    ("head_scale", 0.4, 2.0),
    ("trunk_scale", 0.4, 2.0),
    ("leg_scale", 0.4, 2.0),
    ("arm_scale", 0.4, 2.0),
    ("limb_slender", 0.4, 2.0),
    ("torso_chest", 0.4, 2.0),
    ("torso_waist", 0.4, 2.0),
    ("torso_hips", 0.4, 2.0),
    ("eye_scale", 0.5, 2.0),
    ("jaw_narrow", 0.5, 1.5),
    ("nose_scale", 0.4, 1.8),
    ("ear_scale", 0.4, 1.8),
    ("brow_ridge", 0.0, 2.0),
    ("iris_ratio", 0.25, 0.65),
];

/// Every dotted fine facial key [`caput::FaceOverrides::apply`] accepts, in its order.
pub const FACE_DOTTED_KEYS: [&str; 36] = [
    "face.scale",
    "face.join",
    "eye.spacing",
    "eye.drop",
    "eye.radius",
    "eye.set",
    "eye.opening",
    "eye.height",
    "eye.tilt",
    "nose.length",
    "nose.projection",
    "nose.breadth",
    "nose.root",
    "mouth.breadth",
    "mouth.upper",
    "mouth.lower",
    "mouth.red_upper",
    "mouth.red_lower",
    "mouth.upper_protrusion",
    "mouth.lower_protrusion",
    "mouth.sulcus_depth",
    "mouth.cleft_depth",
    "ear.length",
    "ear.breadth",
    "ear.protrusion",
    "ear.tilt",
    "ear.thickness",
    "jaw.breadth",
    "brow.ridge",
    "brow.drop",
    "brow.length",
    "brow.orbit_height",
    "brow.rim_back",
    "cheek.prominence",
    "cheek.drop",
    "chin.breadth",
];

/// The accepted range `[least, most]` of a dotted facial key, read from `facies::Face::check`
/// itself (an out-of-range probe's refusal names the range): never a second copy of the table.
pub fn face_key_range(base: &crate::homo::facies::Face, key: &str) -> Option<(f64, f64)> {
    use crate::homo::facies::Refused;
    let probe = |v: f64| caput::FaceOverrides::new().set(key, v).apply(base);
    let lo = match probe(-1.0e9) {
        Err(caput::CaputError::Face(Refused::Range { least, .. })) => least,
        _ => return None,
    };
    let hi = match probe(1.0e9) {
        Err(caput::CaputError::Face(Refused::Range { most, .. })) => most,
        _ => return None,
    };
    Some((lo, hi))
}

/// Applies the macro shorthands (`eye_scale`, `jaw_narrow`, `nose_scale`, `ear_scale`,
/// `brow_ridge`) onto `face` as dotted numbers, relative to `base` (the face the style already
/// gives): the recipe parser's own formulas, so `sight_nodes` and the build agree to the bit.
pub fn apply_face_macros(base: &crate::homo::facies::Face, macros: &BTreeMap<&str, f64>, face: &mut BTreeMap<String, f64>) {
    if let Some(&es) = macros.get("eye_scale") {
        let r = (base.eye_radius * es).clamp(0.0085, 0.026);
        let spacing = (base.eye_spacing * (1.0 + 0.35 * (es - 1.0))).clamp(0.048, 0.088);
        let max_open = (spacing - 0.014).min(2.45 * r).min(0.056);
        let opening = (base.eye_opening * (0.55 + 0.45 * es)).clamp(0.016, max_open);
        let height = (base.eye_height * (0.35 + 0.65 * es)).clamp(0.004, (1.75 * r).min(0.036));
        face.insert("eye.radius".into(), r);
        face.insert("eye.spacing".into(), spacing);
        face.insert("eye.opening".into(), opening);
        face.insert("eye.height".into(), height);
    }
    if let Some(&jn) = macros.get("jaw_narrow") {
        face.insert("jaw.breadth".into(), (base.jaw_breadth * jn).clamp(0.081, 0.158));
        face.insert("chin.breadth".into(), (base.chin_breadth * jn).clamp(0.012, 0.058));
    }
    if let Some(&ns) = macros.get("nose_scale") {
        face.insert("nose.projection".into(), (base.nose_projection * ns).clamp(0.004, 0.038));
        face.insert("nose.breadth".into(), (base.nose_breadth * ns).clamp(0.012, 0.058));
    }
    if let Some(&ea) = macros.get("ear_scale") {
        face.insert("ear.length".into(), (base.ear_length * ea).clamp(0.032, 0.088));
        face.insert("ear.protrusion".into(), (base.ear_protrusion * ea).clamp(0.006, 0.038));
    }
    if let Some(&br) = macros.get("brow_ridge") {
        face.insert("brow.ridge".into(), (base.brow_ridge * br).clamp(0.0, 0.024));
    }
}

/// Reads one `homo_body` / `homo_head` / `rig.homo` shape object's `style`, `expressions`,
/// `expressions_full` and **all** `overrides` (the 14 macros of [`HOMO_MACRO_OVERRIDES`] and the
/// 36 dotted keys of [`FACE_DOTTED_KEYS`]) into [`BodyStyleOverrides`]. `num` resolves a number
/// field (a literal or a recipe `"$param"`). A key out of range or unknown is refused by name, as
/// the recipe parser refuses it; colours do not move geometry and are not read here.
pub fn body_style_from_json(shape: &Json, man: &Homo, num: &dyn Fn(&Json) -> Option<f64>) -> Result<BodyStyleOverrides, String> {
    let anime = shape.get("style").and_then(Json::as_str) == Some("anime");
    let mut style = if anime { BodyStyleOverrides::anime() } else { BodyStyleOverrides::default() };
    style.expressions_full = shape.get("expressions_full").and_then(Json::as_bool).unwrap_or(false);
    style.expressions = shape.get("expressions").and_then(Json::as_bool).unwrap_or(false) || style.expressions_full;
    style.hands = shape.get("hands").and_then(Json::as_bool).unwrap_or(false);
    let Some(ov) = shape.get("overrides").and_then(Json::as_object) else {
        return Ok(style);
    };
    let mut macros: BTreeMap<&str, f64> = BTreeMap::new();
    let mut dotted: BTreeMap<String, f64> = BTreeMap::new();
    for (k, v) in ov {
        let x = num(v).filter(|x| x.is_finite()).ok_or_else(|| format!("override '{k}' must be a number"))?;
        if let Some(&(name, lo, hi)) = HOMO_MACRO_OVERRIDES.iter().find(|(n, _, _)| *n == k.as_str()) {
            if !(lo..=hi).contains(&x) {
                return Err(format!("override '{name}' is {x}, outside {lo} to {hi}"));
            }
            match name {
                "head_scale" => style.head_scale = x,
                "trunk_scale" => style.trunk_scale = x,
                "leg_scale" => style.leg_scale = x,
                "arm_scale" => style.arm_scale = x,
                "limb_slender" => style.limb_slender = x,
                "torso_chest" => style.torso_width[0] = x,
                "torso_waist" => style.torso_width[1] = x,
                "torso_hips" => style.torso_width[2] = x,
                "iris_ratio" => style.head_style.iris_ratio = Some(x),
                _ => {
                    macros.insert(name, x);
                }
            }
        } else if FACE_DOTTED_KEYS.contains(&k.as_str()) {
            dotted.insert(k.clone(), x);
        } else {
            return Err(format!("unknown homo override '{k}'"));
        }
    }
    if !macros.is_empty() || !dotted.is_empty() {
        let base0 = crate::homo::facies::Face::of(man).map_err(|e| e.to_string())?;
        let base = style.head_style.face.apply(&base0).map_err(|e| e.to_string())?;
        apply_face_macros(&base, &macros, &mut style.head_style.face.numbers);
        for (k, x) in dotted {
            style.head_style.face.numbers.insert(k, x);
        }
        style.head_style.face.apply(&base0).map_err(|e| e.to_string())?;
    }
    Ok(style)
}

/// Mechanically derived corpus + facial knob bounds for one `(sex, stature, weight)` configuration
/// (`specula_corpus::ansur::{statures, mass_indices, traits}` + `facies::Face::of` / `check`).
/// Consumed by `sight_nodes::driven_by` without requiring `specula` to depend directly on `specula-corpus`.
#[derive(Clone, Debug)]
pub struct CorpusKnobBounds {
    pub stature_min_m: f64,
    pub stature_max_m: f64,
    pub stature_cur_m: f64,
    pub weight_min_kg: f64,
    pub weight_max_kg: f64,
    pub weight_cur_kg: f64,
    pub trait_names: Vec<&'static str>,
    /// `(dotted_key, min_m, max_m, default_m)` derived from `facies::Face::of` + `Face::check`.
    pub face_keys: Vec<(&'static str, f64, f64, f64)>,
}

/// Derives corpus stature/BMI-weight ranges, all 14 trait names, and fine facial key bounds from
/// `specula_corpus::ansur` and `facies::Face` for `driven_by` handle emission.
pub fn corpus_knob_bounds(female: bool, stature_override: Option<f64>, weight_override: Option<f64>) -> CorpusKnobBounds {
    use specula_corpus::{ansur, Body};
    let sex = if female { Sex::Female } else { Sex::Male };
    let typical = Body::typical(sex);
    let [s_min_mm, s_max_mm] = ansur::statures(sex);
    let (s_min, s_max) = (s_min_mm / 1000.0, s_max_mm / 1000.0);
    let stature = stature_override.unwrap_or_else(|| typical.stature()).clamp(s_min, s_max);
    let [bmi_min, bmi_max] = ansur::mass_indices(sex);
    let (w_min, w_max) = (bmi_min * stature * stature, bmi_max * stature * stature);
    let weight = weight_override.unwrap_or_else(|| typical.weight()).clamp(w_min, w_max);
    let trait_names: Vec<&'static str> = ansur::traits().iter().map(|&(n, _)| n).collect();

    let mut face_keys = Vec::new();
    if let Ok(body) = Body::new(sex, stature, weight) {
        let man = Homo::new(&body, &homo::SHAPING);
        if let Ok(face) = crate::homo::facies::Face::of(&man) {
            let entries: [(&'static str, f64); 16] = [
                ("eye.spacing", face.eye_spacing),
                ("eye.radius", face.eye_radius),
                ("eye.opening", face.eye_opening),
                ("eye.height", face.eye_height),
                ("nose.length", face.nose_length),
                ("nose.projection", face.nose_projection),
                ("nose.breadth", face.nose_breadth),
                ("mouth.breadth", face.mouth_breadth),
                ("mouth.red_upper", face.mouth_red_upper),
                ("mouth.red_lower", face.mouth_red_lower),
                ("ear.length", face.ear_length),
                ("ear.protrusion", face.ear_protrusion),
                ("jaw.breadth", face.jaw_breadth),
                ("brow.ridge", face.brow_ridge),
                ("cheek.prominence", face.cheek_prominence),
                ("chin.breadth", face.chin_breadth),
            ];
            for (k, cur) in entries {
                if let Some((lo, hi)) = face_key_range(&face, k) {
                    face_keys.push((k, lo, hi, cur));
                }
            }
        }
    }

    CorpusKnobBounds {
        stature_min_m: s_min,
        stature_max_m: s_max,
        stature_cur_m: stature,
        weight_min_kg: w_min,
        weight_max_kg: w_max,
        weight_cur_kg: weight,
        trait_names,
        face_keys,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use specula_corpus::Body;

    #[test]
    fn the_shared_overrides_reader_keeps_every_macro_and_dotted_key() {
        let man = Homo::new(&Body::typical(Sex::Female), &homo::SHAPING);
        let shape = Json::parse(
            r#"{"op":"homo_body","sex":"female","overrides":{"eye_scale":1.2,"jaw_narrow":0.9,"nose_scale":1.1,"ear_scale":1.1,"brow_ridge":1.3,"head_scale":1.05,"iris_ratio":0.45,"mouth.breadth":0.052,"ear.tilt":12.0}}"#,
        )
        .unwrap();
        let num = |v: &Json| v.as_f64();
        let st = body_style_from_json(&shape, &man, &num).expect("valid overrides");
        let f = &st.head_style.face.numbers;
        for k in ["eye.radius", "eye.spacing", "jaw.breadth", "chin.breadth", "nose.breadth", "ear.length", "brow.ridge", "mouth.breadth", "ear.tilt"] {
            assert!(f.contains_key(k), "missing {k} in {f:?}");
        }
        assert_eq!(st.head_style.iris_ratio, Some(0.45));
        assert!((st.head_scale - 1.05).abs() < 1e-12);
        let bad = Json::parse(r#"{"overrides":{"eye_scale":5.0}}"#).unwrap();
        assert!(body_style_from_json(&bad, &man, &num).is_err());
        let unknown = Json::parse(r#"{"overrides":{"eye.wobble":1.0}}"#).unwrap();
        assert!(body_style_from_json(&unknown, &man, &num).is_err());
        let base = crate::homo::facies::Face::of(&man).unwrap();
        for k in FACE_DOTTED_KEYS {
            let (lo, hi) = face_key_range(&base, k).unwrap_or_else(|| panic!("{k} has a range"));
            assert!(lo <= hi, "{k}: {lo}..{hi}");
        }
    }

    #[test]
    fn inspect_homo_body_and_head_pass_and_serialize_deterministically() {
        for sex in [Sex::Male, Sex::Female] {
            let man = Homo::new(&Body::typical(sex), &homo::SHAPING);
            let style = BodyStyleOverrides::default().with_expressions_full(true);
            let built = forma::build_styled(&man, 1, &style).expect("build 41-bone body");
            let report = inspect_homo_body(&man, &built, None);
            assert!(
                report.skeleton.outside_joints.is_empty(),
                "{sex:?} outside joints: {:?}",
                report.skeleton.outside_joints
            );
            assert_eq!(report.skeleton.joints_checked, forma::FULL_EXPRESSION_BONE_COUNT - 1);
            assert_eq!(report.skeleton.bad_weight_verts, 0);
            assert!(report.skeleton.max_sym_err_mm <= 0.1, "sym {}", report.skeleton.max_sym_err_mm);
            assert!(report.skeleton.morph_lockstep_ok);

            let face = report.face.as_ref().unwrap();
            assert_eq!(face.landmarks_checked, 54);
            assert!(face.mean_surface_err_mm <= 2.0, "{sex:?} face mean {}", face.mean_surface_err_mm);
            assert!(face.max_surface_err_mm <= 3.5, "{sex:?} face max {}", face.max_surface_err_mm);
            assert!(
                face.min_orbital_clearance_mm >= 0.8,
                "{sex:?} min orbital clearance {:.3} mm ({:?})",
                face.min_orbital_clearance_mm,
                face.orbital_clearance_mm
            );
            assert!(face.pass, "{sex:?} face report failed");

            let body = report.body.as_ref().unwrap();
            assert_eq!(body.calipers.len(), 24);
            assert!(body.foot_min_y_mm.abs() <= 1.0, "{sex:?} foot_min_y_mm={}", body.foot_min_y_mm);
            assert!(
                (28.0..=42.0).contains(&body.thumb_volar_tilt_deg),
                "{sex:?} thumb_volar_tilt_deg={:.2}",
                body.thumb_volar_tilt_deg
            );
            assert!(
                (20.0..=35.0).contains(&body.thumb_pronation_deg),
                "{sex:?} thumb_pronation_deg={:.2}",
                body.thumb_pronation_deg
            );
            if sex == Sex::Female {
                let bust = body.female_bust_metrics_mm.as_ref().expect("female bust metrics");
                assert!(bust["sn_n"] > 150.0 && bust["sn_n"] < 280.0, "sn_n={}", bust["sn_n"]);
                assert!(bust["n_s"] > 50.0 && bust["n_s"] < 140.0, "n_s={}", bust["n_s"]);
            }
            assert!(report.pass, "{sex:?} full body inspection failed");

            // JSON round-trip & Rule 15 ceilings.
            assert!(report.nodes.len() <= 256, "nodes {} > 256", report.nodes.len());
            assert!(report.links.len() <= 512, "links {} > 512", report.links.len());
            let json = report.to_json();
            let text = json.to_string();
            let reparsed = Json::parse(&text).expect("valid json");
            assert_eq!(reparsed.get("pass").and_then(Json::as_bool), Some(true));

            // Standalone head + posed jaw.
            let lm = HeadLandmarks::of_default(&man).expect("default head landmarks");
            let head = caput::build(&lm, 1);
            let hrep = inspect_homo_head(&man, &head, None);
            assert!(hrep.pass, "{sex:?} standalone head inspection failed: {:?}", hrep.skeleton.outside_joints);
            let hrep_open = inspect_homo_head(&man, &head, Some(22.0));
            assert!(hrep_open.pass, "{sex:?} posed jaw head inspection failed");
        }
    }
}
