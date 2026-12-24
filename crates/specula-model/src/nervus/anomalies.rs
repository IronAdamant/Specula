//! Pure-CPU numeric anomaly detectors (`docs/design/REALISM_SIGHT_HANDLES.md` §4.3).
//!
//! Every detector reads built geometry (shapes, rigs, landmarks, the unified
//! [`crate::nervus::inspect`] report) and emits [`Anomaly`] records: a machine-readable code, a
//! severity, the canonical zoom region it belongs to, the measured value against its threshold,
//! where it is (`at`, `bounds`) and a camera that frames it. `sight_nodes` turns these into
//! anomaly crosshairs, `micro` close-ups and `driven_by` knob handles.
//!
//! **Determinism (F2):** `f64` arithmetic in a fixed order, `BTreeMap`, `crate::dmath`; no
//! `HashMap`, no clock, no threads, no GPU. At most [`MAX_ANOMALIES`] are kept, worst first
//! ([`finish`]).

use std::collections::BTreeMap;

use specula_core::Json;

use crate::dmath;
use crate::homo::caput::BuiltHead;
use crate::homo::forma::{
    BuiltBody, BONE_CHEST, BONE_FOREARM_L, BONE_FOREARM_R, BONE_HAND_L, BONE_HAND_R,
    BONE_HIPS, BONE_JAW, BONE_SPINE, BONE_THIGH_L, BONE_THIGH_R, BONE_UPPERARM_L, BONE_UPPERARM_R,
};
use crate::mesh::MeshData;
use crate::nervus::inspect::{self, InspectReport};
use crate::nervus::planum_data::{self, BodyPlanData, BuiltPlanBody, PlanInspectData};
use crate::nervus::proximus::{Judged, Proximus};
use crate::rig::Rig;
use crate::shape::{Shape, TAG_NAIL, TAG_ORAL};

/// Most anomalies one inspection keeps (worst first).
pub const MAX_ANOMALIES: usize = 16;

/// Default field of view of an anomaly close-up camera, degrees.
pub const CLOSEUP_FOV_DEG: f64 = 30.0;

// Default thresholds (REALISM_SIGHT_HANDLES.md §4.3).
pub const EYEBALL_OCCLUDED_WARN_PCT: f64 = 25.0;
pub const EYEBALL_OCCLUDED_ERROR_PCT: f64 = 55.0;
pub const ORBITAL_CLEARANCE_ERROR_MM: f64 = 0.8;
pub const SHARP_CREASE_ANGLE_DEG: f64 = 65.0;
pub const SHARP_CREASE_WARN_PCT: f64 = 2.0;
pub const ARM_HIP_WARN_MM: f64 = 5.0;
pub const ARM_HIP_ERROR_MM: f64 = 0.0;
pub const LIP_GAP_WARN_MM: f64 = 3.0;
pub const JAW_STRETCH_ERROR: f64 = 1.60;
pub const HAIR_BURIED_ERROR_MM: f64 = -3.0;
pub const HAIR_FLOAT_WARN_MM: f64 = 12.0;
pub const LANDMARK_DRIFT_ERROR_MM: f64 = 3.5;
pub const GROUND_CONTACT_WARN_MM: f64 = 2.0;

type D3 = [f64; 3];

/// How bad an anomaly is. Ordered: `Error > Warn`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Warn,
    Error,
}

impl Severity {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Warn => "warn",
            Self::Error => "error",
        }
    }
}

/// A camera that frames an anomaly (model frame: the caller applies the entity's world matrix).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AnomalyCamera {
    pub eye: D3,
    pub target: D3,
    pub fov_y_deg: f64,
}

/// One numeric anomaly.
#[derive(Clone, Debug, PartialEq)]
pub struct Anomaly {
    /// Machine-readable code (`eyeball_occluded`, `orbital_clearance`, ...).
    pub code: &'static str,
    pub severity: Severity,
    /// Canonical zoom region (`eyes`, `face`, `mouth`, `hand_l`, `head_snout`, ...).
    pub region: String,
    /// What was measured (`eyeball_occluded_pct_l`, `min_clearance_mm`, ...).
    pub metric: String,
    pub value: f64,
    pub threshold: f64,
    /// `"mm"`, `"pct"`, `"ratio"`, `"count"`, `"deg"`.
    pub unit: &'static str,
    /// Where it is (model frame, metres).
    pub at: D3,
    /// Its axis-aligned bounds `[lo, hi]` (model frame, metres).
    pub bounds: [D3; 2],
    pub camera: AnomalyCamera,
    /// Knob ids that move it (filled by `sight_nodes`' handle resolver; at most 6).
    pub driven_by: Vec<String>,
}

fn round_to(x: f64, step: f64) -> f64 {
    dmath::round_f64(x / step) * step
}

#[inline]
fn sub(a: D3, b: D3) -> D3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
fn add(a: D3, b: D3) -> D3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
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
    if l > 1.0e-12 { scale(a, 1.0 / l) } else { [0.0, 0.0, 1.0] }
}

fn pad_bounds(at: D3, half: f64) -> [D3; 2] {
    [[at[0] - half, at[1] - half, at[2] - half], [at[0] + half, at[1] + half, at[2] + half]]
}

impl Anomaly {
    /// How far past its threshold, relative to the threshold's size (sorting key after severity).
    pub fn magnitude(&self) -> f64 {
        let s = self.threshold.abs().max(1.0e-6);
        (self.value - self.threshold).abs() / s
    }

    /// The anomaly as deterministic JSON (numbers rounded to 0.01 mm / 0.01 unit).
    pub fn to_json(&self) -> Json {
        let v3 = |p: D3| Json::arr(p.map(|x| Json::from(round_to(x, 1.0e-5))));
        Json::obj([
            ("code", Json::from(self.code)),
            ("severity", Json::from(self.severity.as_str())),
            ("region", Json::from(self.region.as_str())),
            ("metric", Json::from(self.metric.as_str())),
            ("value", Json::from(round_to(self.value, 0.01))),
            ("threshold", Json::from(round_to(self.threshold, 0.01))),
            ("unit", Json::from(self.unit)),
            ("at", v3(self.at)),
            ("bounds", Json::arr([v3(self.bounds[0]), v3(self.bounds[1])])),
            (
                "camera",
                Json::obj([
                    ("eye", v3(self.camera.eye)),
                    ("target", v3(self.camera.target)),
                    ("fov_y_deg", Json::from(self.camera.fov_y_deg)),
                ]),
            ),
            ("driven_by", Json::arr(self.driven_by.iter().map(|s| Json::from(s.as_str())))),
        ])
    }
}

/// A camera looking along `-view_dir` at the centre of `bounds`, far enough that the bounds'
/// bounding sphere fills about 80% of the view's height (the same rule as `orbit::fit_distance`).
pub fn camera_for(bounds: [D3; 2], view_dir: D3, fov_y_deg: f64) -> AnomalyCamera {
    let c = [0, 1, 2].map(|k| 0.5 * (bounds[0][k] + bounds[1][k]));
    let half = [0, 1, 2].map(|k| 0.5 * (bounds[1][k] - bounds[0][k]).abs());
    let radius = (half[0] * half[0] + half[1] * half[1] + half[2] * half[2]).sqrt().max(0.01);
    let s = dmath::sin_cos_deg(fov_y_deg * 0.5).0.max(1.0e-3);
    let dist = (radius / s * 1.25).max(radius + 0.05);
    let d = unit(view_dir);
    AnomalyCamera { eye: add(c, scale(d, dist)), target: c, fov_y_deg }
}

/// Sorts worst first (severity, then [`Anomaly::magnitude`], then code and metric for a total
/// order) and keeps at most [`MAX_ANOMALIES`].
pub fn finish(mut list: Vec<Anomaly>) -> Vec<Anomaly> {
    list.sort_by(|a, b| {
        b.severity
            .cmp(&a.severity)
            .then_with(|| b.magnitude().total_cmp(&a.magnitude()))
            .then_with(|| a.code.cmp(b.code))
            .then_with(|| a.metric.cmp(&b.metric))
            .then_with(|| a.region.cmp(&b.region))
    });
    list.truncate(MAX_ANOMALIES);
    list
}

// =================================================================================================
// 1. Eyeball occlusion (`Proximus` ray-visibility from anterior iris/cornea against skin mesh)

/// Computes what percentage (`0..=100`) of anterior cornea/iris sample points on an eyeball
/// `(center, radius, forward)` have their outward view ray occluded by `skin_prox`.
///
/// Sample points are placed deterministically on the anterior iris/cornea cap (polar angles
/// `0°..=32°` about `forward`, matching the human/creature iris cone). A point is occluded if a
/// ray launched just outside the cornea along the local outward normal hits the skin mesh within
/// `reach`.
pub fn measure_sphere_eye_occlusion_pct(
    skin_prox: &Proximus<'_>,
    center: D3,
    radius: f64,
    forward: D3,
) -> f64 {
    let fwd = unit(forward);
    let up_ref = if fwd[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
    let right = unit(cross(up_ref, fwd));
    let up = cross(fwd, right);

    let reach = (radius * 12.0).max(0.15);
    let eps = (radius * 0.02).max(1.0e-4);

    // 1 center pole + 3 rings (7°, 14°, 21°) across the anterior iris/cornea cap:
    // 1 + 8 + 12 + 16 = 37 deterministic samples, cast along `fwd` (anterior visibility).
    let mut total = 0usize;
    let mut occluded = 0usize;
    let mut test_point = |dir: D3| {
        total += 1;
        let origin = add(center, scale(dir, radius + eps));
        if let Ok(hits) = skin_prox.hits(origin, fwd, reach) {
            if hits.count > 0 {
                occluded += 1;
            }
        }
    };

    test_point(fwd);
    for &(deg, steps) in &[(7.0_f64, 8usize), (14.0, 12), (21.0, 16)] {
        let (st, ct) = dmath::sin_cos_deg(deg);
        for k in 0..steps {
            let az = 360.0 * (k as f64) / (steps as f64);
            let (sa, ca) = dmath::sin_cos_deg(az);
            let d = add(scale(fwd, ct), add(scale(right, st * ca), scale(up, st * sa)));
            test_point(unit(d));
        }
    }
    if total == 0 { 0.0 } else { (occluded as f64 / total as f64) * 100.0 }
}

/// Checks left & right human eyeballs (`eyes` split in two halves as `caput::build_eyeballs`
/// produces them) against `skin` and emits `eyeball_occluded` anomalies when `> 25%` (Warn) or
/// `> 55%` (Error).
pub fn check_human_eyeball_occlusion(skin: &Shape, eyes: &Shape, out: &mut Vec<Anomaly>) {
    let Ok(prox) = Proximus::new(&skin.positions, skin.tris.as_flattened()) else { return };
    let n = eyes.positions.len();
    if n < 4 || !n.is_multiple_of(2) {
        return;
    }
    let half = n / 2;
    for (side, slice) in [("l", &eyes.positions[..half]), ("r", &eyes.positions[half..])] {
        let p_front = slice[0].map(f64::from);
        let p_back = slice[slice.len() - 1].map(f64::from);
        let center = scale(add(p_front, p_back), 0.5);
        let fwd_vec = sub(p_front, center);
        let radius = norm(fwd_vec);
        if radius < 1.0e-5 {
            continue;
        }
        let fwd = scale(fwd_vec, 1.0 / radius);
        let pct = measure_sphere_eye_occlusion_pct(&prox, center, radius, fwd);
        push_eye_occlusion_anomaly(out, side, "eyes", center, radius, fwd, pct);
    }
}

/// Checks creature eye `SpherePartDef`s against the creature's skin `body` mesh.
pub fn check_creature_eyeball_occlusion(
    data: &BodyPlanData,
    built: &BuiltPlanBody,
    out: &mut Vec<Anomaly>,
) {
    let Ok(prox) = Proximus::new(&built.body.positions, built.body.tris.as_flattened()) else { return };
    let ov = data.scales.get("overall").copied().unwrap_or(1.0);
    let head_s = data.scales.get("head_scale").copied().unwrap_or(1.0);

    // Derive ground_shift by comparing mapped head bone head.y against built.rig's head bone head.y.
    let ground_shift = data
        .bones
        .iter()
        .find(|b| b.name == "head")
        .and_then(|bd| {
            let built_b = built.rig.bones.iter().find(|rb| rb.name == "head")?;
            let mapped = map_plan_point(data, bd.head, &bd.scale_group);
            Some(mapped[1] - f64::from(built_b.head[1]))
        })
        .unwrap_or(0.0);

    for sp in &data.spheres {
        let lower = sp.name.to_ascii_lowercase();
        if !lower.contains("eye") {
            continue;
        }
        let c_raw = map_plan_point(data, sp.center, &sp.scale_group);
        let c_l = [c_raw[0], c_raw[1] - ground_shift, c_raw[2]];
        let rad = sp.radius * ov * if sp.scale_group == "head" { head_s } else { 1.0 };
        if rad < 1.0e-5 {
            continue;
        }
        let fwd_l = unit(sp.forward);
        let pct_l = measure_sphere_eye_occlusion_pct(&prox, c_l, rad, fwd_l);
        push_eye_occlusion_anomaly(out, "l", "head_snout", c_l, rad, fwd_l, pct_l);

        if sp.mirror && c_raw[0].abs() > 1.0e-5 {
            let c_r = [-c_l[0], c_l[1], c_l[2]];
            let fwd_r = unit([-fwd_l[0], fwd_l[1], fwd_l[2]]);
            let pct_r = measure_sphere_eye_occlusion_pct(&prox, c_r, rad, fwd_r);
            push_eye_occlusion_anomaly(out, "r", "head_snout", c_r, rad, fwd_r, pct_r);
        }
    }
}

/// Public helper for synthetic buried-eye testing: checks a single eye sphere `(center, radius,
/// forward)` against any skin `Shape`.
pub fn detect_eyeball_occluded_sphere(
    skin: &Shape,
    side: &str,
    region: &str,
    center: D3,
    radius: f64,
    forward: D3,
) -> Option<Anomaly> {
    let prox = Proximus::new(&skin.positions, skin.tris.as_flattened()).ok()?;
    let pct = measure_sphere_eye_occlusion_pct(&prox, center, radius, forward);
    let mut list = Vec::new();
    push_eye_occlusion_anomaly(&mut list, side, region, center, radius, unit(forward), pct);
    list.into_iter().next()
}

fn push_eye_occlusion_anomaly(
    out: &mut Vec<Anomaly>,
    side: &str,
    region: &str,
    center: D3,
    radius: f64,
    forward: D3,
    pct: f64,
) {
    let (sev, thresh) = if pct > EYEBALL_OCCLUDED_ERROR_PCT {
        (Severity::Error, EYEBALL_OCCLUDED_ERROR_PCT)
    } else if pct > EYEBALL_OCCLUDED_WARN_PCT {
        (Severity::Warn, EYEBALL_OCCLUDED_WARN_PCT)
    } else {
        return;
    };
    let bounds = pad_bounds(center, (radius * 2.8).max(0.025));
    let cam = camera_for(bounds, forward, CLOSEUP_FOV_DEG);
    out.push(Anomaly {
        code: "eyeball_occluded",
        severity: sev,
        region: region.to_owned(),
        metric: format!("eyeball_occluded_pct_{side}"),
        value: pct,
        threshold: thresh,
        unit: "pct",
        at: center,
        bounds,
        camera: cam,
        driven_by: Vec::new(),
    });
}

fn map_plan_point(data: &BodyPlanData, p: D3, group: &str) -> D3 {
    let sv = |k: &str| data.scales.get(k).copied().unwrap_or(1.0);
    let ov = sv("overall");
    let (sx, sy, sz) = (ov * sv("width"), ov * sv("height"), ov * sv("length"));
    let mut out = [p[0] * sx, p[1] * sy, p[2] * sz];
    match group {
        "head" | "snout" | "ear" => {
            let hs = sv("head_scale");
            let anchor = data.bones.iter().find(|b| b.name == "head").map_or([0.0, 0.75, 0.40], |b| b.head);
            let a = [anchor[0] * sx, anchor[1] * sy, anchor[2] * sz];
            let d = sub(out, a);
            let sz_extra = if group == "snout" { sv("snout_length") } else { 1.0 };
            let ear_s = if group == "ear" { sv("ear_scale") } else { 1.0 };
            out = [a[0] + d[0] * hs * ear_s, a[1] + d[1] * hs * ear_s, a[2] + d[2] * hs * sz_extra];
        }
        "tail" => {
            let ts = sv("tail_length");
            let anchor = data.trunk.first().map_or([0.0; 3], |s| s.center);
            let a = [anchor[0] * sx, anchor[1] * sy, anchor[2] * sz];
            let d = sub(out, a);
            out = [a[0] + d[0], a[1] + d[1] * ts, a[2] + d[2] * ts];
        }
        _ => {}
    }
    out
}

// =================================================================================================
// 2. Orbital clearance (`nervus::inspect::orbital_clearance_suite_body` / `measure_eye_clearance_mm`)

fn check_orbital_clearance(
    min_mm: f64,
    worst_pose: Option<&str>,
    eye_center: D3,
    out: &mut Vec<Anomaly>,
) {
    if !min_mm.is_finite() || min_mm >= ORBITAL_CLEARANCE_ERROR_MM {
        return;
    }
    let bounds = pad_bounds(eye_center, 0.045);
    let cam = camera_for(bounds, [0.0, 0.0, 1.0], CLOSEUP_FOV_DEG);
    let metric = match worst_pose {
        Some(p) => format!("orbital_clearance_mm_{p}"),
        None => "min_orbital_clearance_mm".to_owned(),
    };
    out.push(Anomaly {
        code: "orbital_clearance",
        severity: Severity::Error,
        region: "eyes".to_owned(),
        metric,
        value: min_mm,
        threshold: ORBITAL_CLEARANCE_ERROR_MM,
        unit: "mm",
        at: eye_center,
        bounds,
        camera: cam,
        driven_by: Vec::new(),
    });
}

// =================================================================================================
// 3. Organic sharp crease (shared-edge dihedral > 65°, grouped by dominant bone/region)

fn bone_to_region(bone_name: &str, is_creature: bool) -> &'static str {
    let b = bone_name.to_ascii_lowercase();
    if is_creature {
        if b.contains("jaw") || b.contains("mouth") {
            "mouth_jaw"
        } else if b.contains("head") || b.contains("snout") || b.contains("ear") {
            "head_snout"
        } else if b.contains("tail") {
            "tail"
        } else if b.contains("front") || b.contains("fore") || b.contains("wing") {
            "forelegs"
        } else if b.contains("hind") || b.contains("rear") || b.contains("back_leg") {
            "hindlegs"
        } else {
            "trunk"
        }
    } else if b.contains("eye") {
        "eyes"
    } else if b.contains("lip") || b.contains("mouth") || b.contains("jaw") || b.contains("chin") || b.contains("tongue") {
        "mouth"
    } else if b.contains("nose") {
        "nose"
    } else if b.contains("brow") || b.contains("cheek") {
        "face"
    } else if b.contains("head") || b.contains("neck") {
        "head"
    } else if b.contains("hand") || b.contains("thumb") || b.contains("index") || b.contains("middle") || b.contains("ring") || b.contains("pinky") {
        if b.ends_with("_r") { "hand_r" } else { "hand_l" }
    } else if b.contains("arm") {
        "arms"
    } else if b.contains("foot") || b.contains("toe") {
        if b.ends_with("_r") { "foot_r" } else { "foot_l" }
    } else if b.contains("thigh") || b.contains("shin") {
        "legs"
    } else if b.contains("hip") || b.contains("pelvis") {
        "pelvis_hips"
    } else {
        "torso"
    }
}

/// Shared-edge dihedral detector on organic body/head/creature parts (excluding `TAG_ORAL` inner
/// seam and nostril rim), grouped by dominant bone/region.
pub fn check_organic_sharp_crease(
    shape: &Shape,
    joints: &[[u8; 4]],
    weights: &[[u8; 4]],
    rig: &Rig,
    nostril_centers: &[D3],
    is_creature: bool,
    out: &mut Vec<Anomaly>,
) {
    let n_tris = shape.tris.len();
    if n_tris < 2 {
        return;
    }
    let cos_thresh = dmath::sin_cos_deg(SHARP_CREASE_ANGLE_DEG).1;

    // Precompute triangle unit normals and organic eligibility (skip TAG_ORAL, TAG_NAIL & nostril rims).
    let mut normals = vec![[0.0_f64; 3]; n_tris];
    let mut eligible = vec![false; n_tris];
    for (ti, &[i0, i1, i2]) in shape.tris.iter().enumerate() {
        if matches!(shape.tags.get(ti).copied().unwrap_or(0), TAG_ORAL | TAG_NAIL) {
            continue;
        }
        let p0 = shape.positions[i0 as usize].map(f64::from);
        let p1 = shape.positions[i1 as usize].map(f64::from);
        let p2 = shape.positions[i2 as usize].map(f64::from);
        let n = cross(sub(p1, p0), sub(p2, p0));
        let l = norm(n);
        if l < 1.0e-12 {
            continue;
        }
        let c = scale(add(add(p0, p1), p2), 1.0 / 3.0);
        // Exclude small nostril rim neighbourhood (within 10 mm of nostril ala/tip).
        if nostril_centers.iter().any(|&nc| norm(sub(c, nc)) < 0.010) {
            continue;
        }
        normals[ti] = scale(n, 1.0 / l);
        eligible[ti] = true;
    }

    // Build shared-edge map `(min_v, max_v) -> first_tri`.
    let mut edge_first: BTreeMap<(u32, u32), usize> = BTreeMap::new();
    // Per region: (total_edges, sharp_edges, centroid_sum, lo, hi).
    let mut by_region: BTreeMap<&'static str, (usize, usize, D3, D3, D3)> = BTreeMap::new();

    let dominant_region = |vi: u32| -> &'static str {
        let Some(j) = joints.get(vi as usize) else { return if is_creature { "trunk" } else { "torso" } };
        let Some(w) = weights.get(vi as usize) else { return if is_creature { "trunk" } else { "torso" } };
        let mut best_k = 0usize;
        for k in 1..4 {
            if w[k] > w[best_k] {
                best_k = k;
            }
        }
        let bi = j[best_k] as usize;
        rig.bones.get(bi).map_or(if is_creature { "trunk" } else { "torso" }, |b| bone_to_region(&b.name, is_creature))
    };

    for (ti, &t) in shape.tris.iter().enumerate() {
        if !eligible[ti] {
            continue;
        }
        for k in 0..3 {
            let a = t[k];
            let b = t[(k + 1) % 3];
            let key = if a < b { (a, b) } else { (b, a) };
            if let Some(&other) = edge_first.get(&key) {
                let d = dot(normals[ti], normals[other]);
                let reg = dominant_region(a);
                let entry = by_region.entry(reg).or_insert((0, 0, [0.0; 3], [f64::INFINITY; 3], [f64::NEG_INFINITY; 3]));
                entry.0 += 1;
                if d < cos_thresh {
                    entry.1 += 1;
                    let pa = shape.positions[a as usize].map(f64::from);
                    let pb = shape.positions[b as usize].map(f64::from);
                    let mid = scale(add(pa, pb), 0.5);
                    entry.2 = add(entry.2, mid);
                    for ax in 0..3 {
                        entry.3[ax] = entry.3[ax].min(pa[ax]).min(pb[ax]);
                        entry.4[ax] = entry.4[ax].max(pa[ax]).max(pb[ax]);
                    }
                }
            } else {
                edge_first.insert(key, ti);
            }
        }
    }

    let mut creases = Vec::new();
    for (reg, (total, sharp, sum_c, lo, hi)) in by_region {
        if total < 20 || sharp == 0 {
            continue;
        }
        let pct = (sharp as f64 / total as f64) * 100.0;
        if pct <= SHARP_CREASE_WARN_PCT {
            continue;
        }
        let at = scale(sum_c, 1.0 / sharp as f64);
        let bounds = [
            [lo[0].min(at[0] - 0.02), lo[1].min(at[1] - 0.02), lo[2].min(at[2] - 0.02)],
            [hi[0].max(at[0] + 0.02), hi[1].max(at[1] + 0.02), hi[2].max(at[2] + 0.02)],
        ];
        let sev = if pct > 10.0 { Severity::Error } else { Severity::Warn };
        let cam = camera_for(bounds, [0.35, 0.15, 0.92], CLOSEUP_FOV_DEG);
        creases.push(Anomaly {
            code: "organic_sharp_crease",
            severity: sev,
            region: reg.to_owned(),
            metric: format!("sharp_edges_pct_{reg}"),
            value: pct,
            threshold: SHARP_CREASE_WARN_PCT,
            unit: "pct",
            at,
            bounds,
            camera: cam,
            driven_by: Vec::new(),
        });
    }
    creases.sort_by(|a, b| b.value.total_cmp(&a.value).then_with(|| a.region.cmp(&b.region)));
    creases.truncate(3);
    out.extend(creases);
}

// =================================================================================================
// 4. Arm-to-hip clearance (arm+hand verts vs torso/hip/thigh, excluding shoulder weld band)

fn check_arm_hip_clearance(built: &BuiltBody, out: &mut Vec<Anomaly>) {
    let n = built.body.positions.len();
    if built.body_joints.len() != n || built.body_weights.len() != n {
        return;
    }
    let sh_y_l = built.rig.bones.get(BONE_UPPERARM_L as usize).map_or(1.4, |b| f64::from(b.head[1]));
    let sh_y_r = built.rig.bones.get(BONE_UPPERARM_R as usize).map_or(1.4, |b| f64::from(b.head[1]));
    // Exclude upper shoulder weld band (within 14 cm below shoulder joint Y).
    let cut_y_l = sh_y_l - 0.14;
    let cut_y_r = sh_y_r - 0.14;

    let is_torso_bone = |b: u8| matches!(b, BONE_HIPS | BONE_SPINE | BONE_CHEST | BONE_THIGH_L | BONE_THIGH_R);
    let is_finger = |b: u8, suffix: &str| -> bool {
        built.rig.bones.get(b as usize).is_some_and(|bn| {
            bn.name.ends_with(suffix) && crate::homo::forma::DIGIT_NAMES.iter().any(|d| bn.name.starts_with(d))
        })
    };
    let is_arm_l = |b: u8| matches!(b, BONE_UPPERARM_L | BONE_FOREARM_L | BONE_HAND_L) || is_finger(b, "_l");
    let is_arm_r = |b: u8| matches!(b, BONE_UPPERARM_R | BONE_FOREARM_R | BONE_HAND_R) || is_finger(b, "_r");

    let dominant = |vi: usize| -> u8 {
        let j = built.body_joints[vi];
        let w = built.body_weights[vi];
        let mut best = 0usize;
        for k in 1..4 {
            if w[k] > w[best] {
                best = k;
            }
        }
        j[best]
    };

    // Collect torso/hip/thigh triangle indices for Proximus queries.
    let mut torso_tris: Vec<u32> = Vec::new();
    for &[a, b, c] in &built.body.tris {
        if is_torso_bone(dominant(a as usize))
            && is_torso_bone(dominant(b as usize))
            && is_torso_bone(dominant(c as usize))
        {
            torso_tris.push(a);
            torso_tris.push(b);
            torso_tris.push(c);
        }
    }
    if torso_tris.is_empty() {
        return;
    }
    let Ok(prox) = Proximus::new(&built.body.positions, &torso_tris) else { return };

    for (side, is_l, cut_y) in [("l", true, cut_y_l), ("r", false, cut_y_r)] {
        let mut min_signed_mm = f64::INFINITY;
        let mut worst_pt = [0.0; 3];
        for vi in 0..n {
            let dom = dominant(vi);
            if if is_l { !is_arm_l(dom) } else { !is_arm_r(dom) } {
                continue;
            }
            let p = built.body.positions[vi].map(f64::from);
            if p[1] >= cut_y {
                continue;
            }
            // Skip if vertex has significant torso weight (weld zone).
            let torso_w: u32 = built.body_joints[vi]
                .iter()
                .zip(built.body_weights[vi].iter())
                .filter(|&(&jb, _)| is_torso_bone(jb))
                .map(|(_, &w)| u32::from(w))
                .sum();
            if torso_w > 20 {
                continue;
            }
            let Ok(nr) = prox.nearest(p) else { continue };
            let mut signed_mm = nr.distance * 1000.0;
            // Only pay for winding/inside test when within 15 mm of torso surface.
            if signed_mm < 15.0 {
                if let Ok(s) = prox.side(p) {
                    if matches!(s.judged, Judged::Inside | Judged::Wrapped { .. }) {
                        signed_mm = -signed_mm;
                    }
                }
            }
            if signed_mm < min_signed_mm {
                min_signed_mm = signed_mm;
                worst_pt = p;
            }
        }
        if !min_signed_mm.is_finite() || min_signed_mm >= ARM_HIP_WARN_MM {
            continue;
        }
        let (sev, thresh) = if min_signed_mm < ARM_HIP_ERROR_MM {
            (Severity::Error, ARM_HIP_ERROR_MM)
        } else {
            (Severity::Warn, ARM_HIP_WARN_MM)
        };
        let bounds = pad_bounds(worst_pt, 0.08);
        let cam = camera_for(bounds, [0.25, 0.0, 0.96], CLOSEUP_FOV_DEG);
        out.push(Anomaly {
            code: "arm_hip_clearance",
            severity: sev,
            region: "arms".to_owned(),
            metric: format!("arm_hip_clearance_mm_{side}"),
            value: min_signed_mm,
            threshold: thresh,
            unit: "mm",
            at: worst_pt,
            bounds,
            camera: cam,
            driven_by: Vec::new(),
        });
    }
}

// =================================================================================================
// 5. Lip & eyelid gap (rest-pose stomion lip gap & palpebral fissure vs eye_height)

fn check_lip_eyelid_gap(
    pts: &BTreeMap<String, D3>,
    expected_eye_height_m: f64,
    out: &mut Vec<Anomaly>,
) {
    if let (Some(&up), Some(&lo)) = (pts.get("head.mouth.upper_mid"), pts.get("head.mouth.lower_mid")) {
        // Vertical gap between vermilion midpoints; stomion sits between them.
        if let Some(&st) = pts.get("head.mouth.stomion") {
            let up_above = (up[1] - st[1]) * 1000.0;
            let lo_below = (st[1] - lo[1]) * 1000.0;
            if up_above < 0.0 || lo_below < 0.0 {
                let val = up_above.min(lo_below);
                let bounds = pad_bounds(st, 0.035);
                out.push(Anomaly {
                    code: "lip_eyelid_gap",
                    severity: Severity::Error,
                    region: "mouth".to_owned(),
                    metric: "lip_inversion_mm".to_owned(),
                    value: val,
                    threshold: 0.0,
                    unit: "mm",
                    at: st,
                    bounds,
                    camera: camera_for(bounds, [0.0, 0.0, 1.0], CLOSEUP_FOV_DEG),
                    driven_by: Vec::new(),
                });
            }
            // Check horizontal/depth separation of stomion from midpoint of upper/lower lip.
            let mid_z = 0.5 * (up[2] + lo[2]);
            let gap_mm = (mid_z - st[2]).abs() * 1000.0;
            if gap_mm > LIP_GAP_WARN_MM * 4.0 {
                let bounds = pad_bounds(st, 0.035);
                out.push(Anomaly {
                    code: "lip_eyelid_gap",
                    severity: Severity::Warn,
                    region: "mouth".to_owned(),
                    metric: "stomion_recess_mm".to_owned(),
                    value: gap_mm,
                    threshold: LIP_GAP_WARN_MM * 4.0,
                    unit: "mm",
                    at: st,
                    bounds,
                    camera: camera_for(bounds, [0.0, 0.0, 1.0], CLOSEUP_FOV_DEG),
                    driven_by: Vec::new(),
                });
            }
        }
    }

    for side in ["l", "r"] {
        let (Some(&u), Some(&l)) = (
            pts.get(&format!("head.eye_{side}.upper")),
            pts.get(&format!("head.eye_{side}.lower")),
        ) else {
            continue;
        };
        let fissure_mm = (u[1] - l[1]) * 1000.0;
        let expected_mm = expected_eye_height_m * 1000.0;
        let mid = scale(add(u, l), 0.5);
        if fissure_mm <= 0.0 {
            let bounds = pad_bounds(mid, 0.03);
            out.push(Anomaly {
                code: "lip_eyelid_gap",
                severity: Severity::Error,
                region: "eyes".to_owned(),
                metric: format!("palpebral_fissure_mm_{side}"),
                value: fissure_mm,
                threshold: 1.0,
                unit: "mm",
                at: mid,
                bounds,
                camera: camera_for(bounds, [0.0, 0.0, 1.0], CLOSEUP_FOV_DEG),
                driven_by: Vec::new(),
            });
        } else if expected_mm > 1.0 && (fissure_mm - expected_mm).abs() > LIP_GAP_WARN_MM.max(expected_mm * 0.35) {
            let bounds = pad_bounds(mid, 0.03);
            out.push(Anomaly {
                code: "lip_eyelid_gap",
                severity: Severity::Warn,
                region: "eyes".to_owned(),
                metric: format!("palpebral_fissure_drift_mm_{side}"),
                value: (fissure_mm - expected_mm).abs(),
                threshold: LIP_GAP_WARN_MM.max(expected_mm * 0.35),
                unit: "mm",
                at: mid,
                bounds,
                camera: camera_for(bounds, [0.0, 0.0, 1.0], CLOSEUP_FOV_DEG),
                driven_by: Vec::new(),
            });
        }
    }
}

// =================================================================================================
// 6. Jaw-open stretch (human +25° and creature +35°)

/// Computes max triangle edge stretch ratio (`posed_len / rest_len`) across non-oral triangles
/// when comparing `rest` to `posed` (same topology).
fn max_edge_stretch(rest: &Shape, posed: &Shape) -> (f64, D3) {
    let mut max_ratio = 1.0_f64;
    let mut worst_at = [0.0; 3];
    for (ti, &t) in rest.tris.iter().enumerate() {
        if matches!(rest.tags.get(ti).copied().unwrap_or(0), TAG_ORAL | TAG_NAIL) {
            continue;
        }
        for k in 0..3 {
            let a = t[k] as usize;
            let b = t[(k + 1) % 3] as usize;
            if a >= rest.positions.len() || b >= rest.positions.len() || a >= posed.positions.len() || b >= posed.positions.len() {
                continue;
            }
            let rlen = norm(sub(rest.positions[b].map(f64::from), rest.positions[a].map(f64::from)));
            if rlen < 1.0e-4 {
                continue;
            }
            let plen = norm(sub(posed.positions[b].map(f64::from), posed.positions[a].map(f64::from)));
            let ratio = plen / rlen;
            if ratio > max_ratio {
                max_ratio = ratio;
                worst_at = scale(
                    add(rest.positions[a].map(f64::from), rest.positions[b].map(f64::from)),
                    0.5,
                );
            }
        }
    }
    (max_ratio, worst_at)
}

fn push_jaw_stretch_anomaly(ratio: f64, at: D3, region: &str, out: &mut Vec<Anomaly>) {
    if !ratio.is_finite() || ratio <= JAW_STRETCH_ERROR {
        return;
    }
    let bounds = pad_bounds(at, 0.06);
    out.push(Anomaly {
        code: "jaw_open_stretch",
        severity: Severity::Error,
        region: region.to_owned(),
        metric: "jaw_max_edge_stretch".to_owned(),
        value: ratio,
        threshold: JAW_STRETCH_ERROR,
        unit: "ratio",
        at,
        bounds,
        camera: camera_for(bounds, [0.45, -0.1, 0.89], CLOSEUP_FOV_DEG),
        driven_by: Vec::new(),
    });
}

// =================================================================================================
// 7. Hair-to-scalp gap (`Proximus` signed distance from pilus root vertices to host skin mesh)

/// `hair_scalp_gap`: signed distance from a `pilus` part's root vertices (strand `v <= 0.15`, or
/// closest quartile when UVs are absent) to its host's skin mesh (`< -3.0 mm` buried, `> 12.0 mm`
/// floating), in zoom region `region`.
pub fn hair_scalp_gap(hair: &MeshData, host: &MeshData, region: &str) -> Vec<Anomaly> {
    if hair.positions.is_empty() || host.positions.is_empty() || host.indices.len() < 3 {
        return Vec::new();
    }
    let Ok(prox) = Proximus::new(&host.positions, &host.indices) else { return Vec::new() };

    let has_uvs = hair.uvs.len() == hair.positions.len();
    let mut root_indices: Vec<usize> = if has_uvs {
        (0..hair.positions.len()).filter(|&i| hair.uvs[i][1] <= 0.15).collect()
    } else {
        Vec::new()
    };
    if root_indices.is_empty() {
        // Fallback: sample up to 64 vertices evenly across the hair mesh.
        let step = (hair.positions.len() / 64).max(1);
        root_indices = (0..hair.positions.len()).step_by(step).collect();
    } else if root_indices.len() > 128 {
        let step = (root_indices.len() / 128).max(1);
        root_indices = root_indices.into_iter().step_by(step).collect();
    }

    let mut min_signed = f64::INFINITY;
    let mut min_pt = [0.0; 3];
    let mut max_signed = f64::NEG_INFINITY;
    let mut max_pt = [0.0; 3];

    // Compute host AABB so we only run `prox.side(p)` for points inside the host's bounding box.
    let mut h_lo = [f64::INFINITY; 3];
    let mut h_hi = [f64::NEG_INFINITY; 3];
    for p in &host.positions {
        for k in 0..3 {
            let v = f64::from(p[k]);
            h_lo[k] = h_lo[k].min(v);
            h_hi[k] = h_hi[k].max(v);
        }
    }

    for vi in root_indices {
        let p = hair.positions[vi].map(f64::from);
        let Ok(nr) = prox.nearest(p) else { continue };
        let mut s_mm = nr.distance * 1000.0;
        let in_box = (0..3).all(|k| p[k] >= h_lo[k] && p[k] <= h_hi[k]);
        if in_box {
            if let Ok(side) = prox.side(p) {
                if matches!(side.judged, Judged::Inside | Judged::Wrapped { .. }) {
                    s_mm = -s_mm;
                }
            }
        }
        if s_mm < min_signed {
            min_signed = s_mm;
            min_pt = p;
        }
        if s_mm > max_signed {
            max_signed = s_mm;
            max_pt = p;
        }
    }

    let mut out = Vec::new();
    if min_signed.is_finite() && min_signed < HAIR_BURIED_ERROR_MM {
        let bounds = pad_bounds(min_pt, 0.08);
        out.push(Anomaly {
            code: "hair_scalp_gap",
            severity: Severity::Error,
            region: region.to_owned(),
            metric: "hair_scalp_buried_mm".to_owned(),
            value: min_signed,
            threshold: HAIR_BURIED_ERROR_MM,
            unit: "mm",
            at: min_pt,
            bounds,
            camera: camera_for(bounds, [0.4, 0.25, 0.88], CLOSEUP_FOV_DEG),
            driven_by: Vec::new(),
        });
    }
    if max_signed.is_finite() && max_signed > HAIR_FLOAT_WARN_MM {
        let bounds = pad_bounds(max_pt, 0.08);
        out.push(Anomaly {
            code: "hair_scalp_gap",
            severity: Severity::Warn,
            region: region.to_owned(),
            metric: "hair_scalp_float_mm".to_owned(),
            value: max_signed,
            threshold: HAIR_FLOAT_WARN_MM,
            unit: "mm",
            at: max_pt,
            bounds,
            camera: camera_for(bounds, [0.4, 0.25, 0.88], CLOSEUP_FOV_DEG),
            driven_by: Vec::new(),
        });
    }
    out
}

// =================================================================================================
// 8. Promoted anomalies (`bone_outside_mesh`, `landmark_drift`, `ground_contact`)

fn promote_report_anomalies(report: &InspectReport, rig: &Rig, is_creature: bool, out: &mut Vec<Anomaly>) {
    if !report.skeleton.outside_joints.is_empty() {
        let first_name = &report.skeleton.outside_joints[0];
        let at = rig
            .bones
            .iter()
            .find(|b| &b.name == first_name)
            .map_or([0.0, 1.0, 0.0], |b| b.head.map(f64::from));
        let bounds = pad_bounds(at, 0.10);
        out.push(Anomaly {
            code: "bone_outside_mesh",
            severity: Severity::Error,
            region: bone_to_region(first_name, is_creature).to_owned(),
            metric: "outside_joints".to_owned(),
            value: report.skeleton.outside_joints.len() as f64,
            threshold: 0.0,
            unit: "count",
            at,
            bounds,
            camera: camera_for(bounds, [0.3, 0.1, 0.95], CLOSEUP_FOV_DEG),
            driven_by: Vec::new(),
        });
    }
    if let Some(face) = &report.face {
        if face.max_surface_err_mm > LANDMARK_DRIFT_ERROR_MM {
            let at = report
                .nodes
                .iter()
                .find(|n| n.name == face.worst_landmark)
                .map_or([0.0, 1.6, 0.08], |n| n.pos);
            let bounds = pad_bounds(at, 0.05);
            out.push(Anomaly {
                code: "landmark_drift",
                severity: Severity::Error,
                region: "face".to_owned(),
                metric: format!("max_surface_dist_mm_{}", face.worst_landmark),
                value: face.max_surface_err_mm,
                threshold: LANDMARK_DRIFT_ERROR_MM,
                unit: "mm",
                at,
                bounds,
                camera: camera_for(bounds, [0.0, 0.0, 1.0], CLOSEUP_FOV_DEG),
                driven_by: Vec::new(),
            });
        }
    }
    if let Some(body) = &report.body {
        if body.foot_min_y_mm.abs() > GROUND_CONTACT_WARN_MM {
            let at = [0.0, body.foot_min_y_mm / 1000.0, 0.0];
            let bounds = pad_bounds(at, 0.14);
            out.push(Anomaly {
                code: "ground_contact",
                severity: Severity::Warn,
                region: "foot_l".to_owned(),
                metric: "foot_min_y_mm".to_owned(),
                value: body.foot_min_y_mm,
                threshold: GROUND_CONTACT_WARN_MM,
                unit: "mm",
                at,
                bounds,
                camera: camera_for(bounds, [0.35, 0.15, 0.92], CLOSEUP_FOV_DEG),
                driven_by: Vec::new(),
            });
        }
    }
}

// =================================================================================================
// Public entry points (`sight_nodes` calls these; each returns [`finish`]ed, worst-first lists)

/// Every human-body detector: `eyeball_occluded`, `orbital_clearance`, `organic_sharp_crease`,
/// `arm_hip_clearance`, `lip_eyelid_gap`, `jaw_open_stretch` (+25°), and the promoted
/// `bone_outside_mesh` / `landmark_drift` / `ground_contact` read off `report`.
pub fn detect_homo_body(built: &BuiltBody, report: &InspectReport) -> Vec<Anomaly> {
    let mut out = Vec::new();
    // 1. Eyeball occlusion.
    check_human_eyeball_occlusion(&built.body, &built.eyes, &mut out);
    // 2. Orbital clearance.
    let eye_center = built
        .head_landmarks
        .pt("head.eye_l.pupil")
        .or_else(|| built.head_landmarks.pt("head.face.sellion"))
        .unwrap_or(built.head_landmarks.head_origin);
    let (orb_map, min_orb) = if let Some(f) = &report.face {
        (f.orbital_clearance_mm.clone(), f.min_orbital_clearance_mm)
    } else {
        inspect::orbital_clearance_suite_body(built)
    };
    let worst_pose = orb_map
        .iter()
        .min_by(|a, b| a.1.total_cmp(b.1))
        .map(|(k, _)| k.as_str());
    check_orbital_clearance(min_orb, worst_pose, eye_center, &mut out);
    // 3. Organic sharp crease.
    let mut nostrils = Vec::new();
    for k in ["head.nose.ala_l", "head.nose.ala_r", "head.nose.tip", "head.face.subnasale"] {
        if let Some(p) = built.head_landmarks.pt(k) {
            nostrils.push(p);
        }
    }
    check_organic_sharp_crease(&built.body, &built.body_joints, &built.body_weights, &built.rig, &nostrils, false, &mut out);
    // 4. Arm-hip clearance.
    check_arm_hip_clearance(built, &mut out);
    // 5. Lip & eyelid gap.
    check_lip_eyelid_gap(&built.head_landmarks.points, built.head_landmarks.eye_height, &mut out);
    // 6. Jaw-open stretch (+25°).
    if built.rig.bones.len() > BONE_JAW as usize {
        let posed = built.pose_local(&[(BONE_JAW, [0.0; 3], [25.0, 0.0, 0.0])]);
        let (ratio, at) = max_edge_stretch(&built.body, &posed.body);
        push_jaw_stretch_anomaly(ratio, at, "mouth", &mut out);
    }
    // 8. Promoted alignment / landmark / ground checks.
    promote_report_anomalies(report, &built.rig, false, &mut out);
    finish(out)
}

/// Every standalone-head detector (eyes, orbit, crease, lips/lids, jaw +25°, promoted checks).
pub fn detect_homo_head(built: &BuiltHead, report: &InspectReport) -> Vec<Anomaly> {
    let mut out = Vec::new();
    check_human_eyeball_occlusion(&built.head, &built.eyes, &mut out);

    let eye_center = report
        .nodes
        .iter()
        .find(|n| n.name == "head.eye_l.pupil" || n.name == "head.face.sellion")
        .map_or_else(
            || built.rig.bones.get(crate::homo::caput::BONE_HEAD as usize).map_or([0.0, 1.6, 0.08], |b| b.head.map(f64::from)),
            |n| n.pos,
        );
    let min_orb = report
        .face
        .as_ref()
        .map_or_else(|| inspect::measure_eye_clearance_mm(&built.head, &built.eyes), |f| f.min_orbital_clearance_mm);
    check_orbital_clearance(min_orb, Some("rest"), eye_center, &mut out);

    let mut nostrils = Vec::new();
    let mut lm_pts = BTreeMap::new();
    for n in &report.nodes {
        lm_pts.insert(n.name.clone(), n.pos);
        if matches!(n.name.as_str(), "head.nose.ala_l" | "head.nose.ala_r" | "head.nose.tip" | "head.face.subnasale") {
            nostrils.push(n.pos);
        }
    }
    let expected_eye_height = lm_pts
        .get("head.eye_l.upper")
        .zip(lm_pts.get("head.eye_l.lower"))
        .map(|(u, l)| (u[1] - l[1]).abs())
        .filter(|h| *h > 0.002)
        .unwrap_or(0.010);
    check_organic_sharp_crease(&built.head, &built.head_joints, &built.head_weights, &built.rig, &nostrils, false, &mut out);
    check_lip_eyelid_gap(&lm_pts, expected_eye_height, &mut out);

    let posed = built.pose_jaw(25.0);
    let (ratio, at) = max_edge_stretch(&built.head, &posed.head);
    push_jaw_stretch_anomaly(ratio, at, "mouth", &mut out);

    promote_report_anomalies(report, &built.rig, false, &mut out);
    finish(out)
}

/// Every creature detector: eye `SpherePartDef` occlusion, crease, `jaw_open_stretch` (+35°),
/// and the promoted containment / ground checks.
pub fn detect_body_plan(
    data: &BodyPlanData,
    built: &BuiltPlanBody,
    insp: &PlanInspectData,
) -> Vec<Anomaly> {
    let mut out = Vec::new();
    // 1. Creature eye sphere occlusion.
    check_creature_eyeball_occlusion(data, built, &mut out);
    // 3. Organic sharp crease.
    check_organic_sharp_crease(&built.body, &built.body_joints, &built.body_weights, &built.rig, &[], true, &mut out);
    // 6. Jaw-open stretch (+35° from `plan_inspect_data`).
    let jaw_insp = if insp.calipers.jaw_max_edge_stretch.is_some() {
        None
    } else if data.mouth.is_some() {
        Some(planum_data::plan_inspect_data(data, built, Some(35.0)))
    } else {
        None
    };
    let stretch = insp
        .calipers
        .jaw_max_edge_stretch
        .or_else(|| jaw_insp.as_ref().and_then(|j| j.calipers.jaw_max_edge_stretch));
    if let Some(ratio) = stretch {
        let jaw_at = insp
            .node("mouth.lower_lip")
            .or_else(|| insp.node("mouth.upper_lip"))
            .map_or_else(
                || built.rig.bones.iter().find(|b| b.name == "jaw").map_or([0.0, 0.6, 0.4], |b| b.head.map(f64::from)),
                |n| n.pos,
            );
        push_jaw_stretch_anomaly(ratio, jaw_at, "mouth_jaw", &mut out);
    }
    // 8. Promoted bone containment & ground contact.
    if !insp.containment.outside_bones.is_empty() {
        let first = &insp.containment.outside_bones[0];
        let at = built
            .rig
            .bones
            .iter()
            .find(|b| &b.name == first)
            .map_or([0.0, 0.5, 0.0], |b| b.head.map(f64::from));
        let bounds = pad_bounds(at, 0.12);
        out.push(Anomaly {
            code: "bone_outside_mesh",
            severity: Severity::Error,
            region: bone_to_region(first, true).to_owned(),
            metric: "outside_joints".to_owned(),
            value: insp.containment.outside_bones.len() as f64,
            threshold: 0.0,
            unit: "count",
            at,
            bounds,
            camera: camera_for(bounds, [0.45, 0.15, 0.88], CLOSEUP_FOV_DEG),
            driven_by: Vec::new(),
        });
    }
    let ground_mm = insp.calipers.ground_min_y_m * 1000.0;
    if ground_mm.abs() > GROUND_CONTACT_WARN_MM {
        let at = [0.0, insp.calipers.ground_min_y_m, 0.0];
        let bounds = pad_bounds(at, 0.20);
        out.push(Anomaly {
            code: "ground_contact",
            severity: Severity::Warn,
            region: "forelegs".to_owned(),
            metric: "ground_min_y_mm".to_owned(),
            value: ground_mm,
            threshold: GROUND_CONTACT_WARN_MM,
            unit: "mm",
            at,
            bounds,
            camera: camera_for(bounds, [0.5, 0.15, 0.85], CLOSEUP_FOV_DEG),
            driven_by: Vec::new(),
        });
    }
    finish(out)
}
