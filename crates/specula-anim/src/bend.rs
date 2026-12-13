//! Practical, deterministic geometry bend metrics for skinned meshes (PART4_EXIT Row 5).
//!
//! Measures what happens to a closed skinned mesh when joints bend through their ranges, in
//! under a few milliseconds per pose (release):
//!
//! - Global signed volume ratio (`posed / rest`) and local blend-zone volume ratio (closing the
//!   joint's blend zone with centroid fans over its boundary loops).
//! - Non-adjacent triangle-triangle self-intersection count (sorted-`Vec` uniform spatial grid,
//!   exact Möller/SAT test in `f64`).
//! - Sharpest dihedral fold angle (`max_fold_deg`), largest fold increase over rest
//!   (`max_fold_delta_deg`), and inverted/collapsed triangle count (`flipped_tris`).
//! - Edge-length and triangle-area stretch ratios (`max/min_edge_stretch`, `max/min_area_stretch`).
//!
//! **Determinism (F2):** IEEE basic operations, `sqrt`, `specula_core::dmath`, and sorted `Vec`
//! only (no `HashMap`/`HashSet`, no platform libm, no wall-clock time).

use specula_core::{dmath, Json};
use specula_model::MeshData;

use crate::math::{math3, qaxis, qmul, Affine};
use crate::skeleton::{Pose, Skeleton};

type D3 = [f64; 3];

const RAD_TO_DEG: f64 = 180.0 / std::f64::consts::PI;

/// One joint bend to sweep: a bone name, unit rotation axis in model/rest frame, target angle in
/// degrees, and how many non-zero steps to sample along `(0, angle_deg]`.
#[derive(Clone, Debug, PartialEq)]
pub struct JointSweep {
    pub name: String,
    pub bone: String,
    pub axis: [f32; 3],
    pub angle_deg: f32,
    pub steps: u32,
}

/// Geometry deformation metrics for a single posed mesh relative to its rest pose.
#[derive(Clone, Debug, PartialEq)]
pub struct PoseBendMetrics {
    /// `posed_volume / rest_volume` over the whole mesh (`1.0` = exact volume preservation).
    pub global_volume_ratio: f64,
    /// `posed_local_volume / rest_local_volume` over the active joint's blend zone (closed by
    /// capping its boundary loops); `None` if no active bone or no blend-zone triangles.
    pub local_volume_ratio: Option<f64>,
    /// Count of intersecting non-adjacent triangle pairs (no shared welded vertex).
    pub self_intersections: u32,
    /// Sharpest dihedral fold angle between adjacent triangles in the posed mesh, degrees
    /// (`0°` = coplanar, `180°` = folded flat back onto itself).
    pub max_fold_deg: f64,
    /// Largest increase in dihedral fold angle relative to the rest pose, degrees.
    pub max_fold_delta_deg: f64,
    /// Triangles inverted past 90° relative to their skinned-frame rest normal or collapsed.
    pub flipped_tris: u32,
    /// Greatest ratio `posed_len / rest_len` over all welded edges.
    pub max_edge_stretch: f64,
    /// Least ratio `posed_len / rest_len` over all welded edges.
    pub min_edge_stretch: f64,
    /// Greatest ratio `posed_area / rest_area` over all triangles.
    pub max_area_stretch: f64,
    /// Least ratio `posed_area / rest_area` over all triangles.
    pub min_area_stretch: f64,
}

impl PoseBendMetrics {
    /// Identity / rest-pose metrics.
    pub fn identity() -> Self {
        Self {
            global_volume_ratio: 1.0,
            local_volume_ratio: None,
            self_intersections: 0,
            max_fold_deg: 0.0,
            max_fold_delta_deg: 0.0,
            flipped_tris: 0,
            max_edge_stretch: 1.0,
            min_edge_stretch: 1.0,
            max_area_stretch: 1.0,
            min_area_stretch: 1.0,
        }
    }

    /// Serialises the metrics to bounded JSON (rounded to 4 decimals).
    pub fn to_json(&self) -> Json {
        let r = |x: f64| Json::Num(dmath::round_f64(x * 1e4) / 1e4);
        Json::obj([
            ("global_volume_ratio", r(self.global_volume_ratio)),
            ("local_volume_ratio", self.local_volume_ratio.map_or(Json::Null, r)),
            ("self_intersections", Json::from(self.self_intersections)),
            ("max_fold_deg", r(self.max_fold_deg)),
            ("max_fold_delta_deg", r(self.max_fold_delta_deg)),
            ("flipped_tris", Json::from(self.flipped_tris)),
            ("max_edge_stretch", r(self.max_edge_stretch)),
            ("min_edge_stretch", r(self.min_edge_stretch)),
            ("max_area_stretch", r(self.max_area_stretch)),
            ("min_area_stretch", r(self.min_area_stretch)),
        ])
    }
}

/// Thresholds against which [`measure_sweeps`] judges each posed sample.
#[derive(Clone, Debug, PartialEq)]
pub struct BendLimits {
    /// Maximum allowed `|global_volume_ratio - 1.0|`.
    pub max_global_volume_err: f64,
    /// Maximum allowed `|local_volume_ratio - 1.0|`.
    pub max_local_volume_err: f64,
    /// Maximum allowed non-adjacent self-intersecting triangle pairs.
    pub max_self_intersections: u32,
    /// Maximum allowed dihedral fold angle, degrees.
    pub max_fold_deg: f64,
    /// Maximum allowed fold increase over rest, degrees.
    pub max_fold_delta_deg: f64,
    /// Maximum allowed flipped or collapsed triangles.
    pub max_flipped_tris: u32,
    /// Upper bound on edge stretch ratio (`posed / rest`).
    pub max_edge_stretch: f64,
    /// Lower bound on edge stretch ratio (`posed / rest`).
    pub min_edge_stretch: f64,
    /// Upper bound on triangle area stretch ratio (`posed / rest`).
    pub max_area_stretch: f64,
    /// Lower bound on triangle area stretch ratio (`posed / rest`).
    pub min_area_stretch: f64,
}

impl Default for BendLimits {
    fn default() -> Self {
        Self {
            max_global_volume_err: 0.05,
            max_local_volume_err: 0.30,
            max_self_intersections: 0,
            max_fold_deg: 165.0,
            max_fold_delta_deg: 120.0,
            max_flipped_tris: 0,
            max_edge_stretch: 2.5,
            min_edge_stretch: 0.2,
            max_area_stretch: 4.0,
            min_area_stretch: 0.1,
        }
    }
}

impl BendLimits {
    /// Checks one pose's metrics against these thresholds, returning any violation descriptions.
    pub fn check(&self, m: &PoseBendMetrics) -> Vec<String> {
        let mut v = Vec::new();
        let g_err = (m.global_volume_ratio - 1.0).abs();
        if !g_err.is_finite() || g_err > self.max_global_volume_err {
            v.push(format!("global_volume_ratio {:.4} (err {:.4} > {:.4})", m.global_volume_ratio, g_err, self.max_global_volume_err));
        }
        if let Some(lr) = m.local_volume_ratio {
            let l_err = (lr - 1.0).abs();
            if !l_err.is_finite() || l_err > self.max_local_volume_err {
                v.push(format!("local_volume_ratio {:.4} (err {:.4} > {:.4})", lr, l_err, self.max_local_volume_err));
            }
        }
        if m.self_intersections > self.max_self_intersections {
            v.push(format!("self_intersections {} > {}", m.self_intersections, self.max_self_intersections));
        }
        if m.max_fold_deg > self.max_fold_deg {
            v.push(format!("max_fold_deg {:.2} > {:.2}", m.max_fold_deg, self.max_fold_deg));
        }
        if m.max_fold_delta_deg > self.max_fold_delta_deg {
            v.push(format!("max_fold_delta_deg {:.2} > {:.2}", m.max_fold_delta_deg, self.max_fold_delta_deg));
        }
        if m.flipped_tris > self.max_flipped_tris {
            v.push(format!("flipped_tris {} > {}", m.flipped_tris, self.max_flipped_tris));
        }
        if m.max_edge_stretch > self.max_edge_stretch {
            v.push(format!("max_edge_stretch {:.3} > {:.3}", m.max_edge_stretch, self.max_edge_stretch));
        }
        if m.min_edge_stretch < self.min_edge_stretch {
            v.push(format!("min_edge_stretch {:.3} < {:.3}", m.min_edge_stretch, self.min_edge_stretch));
        }
        if m.max_area_stretch > self.max_area_stretch {
            v.push(format!("max_area_stretch {:.3} > {:.3}", m.max_area_stretch, self.max_area_stretch));
        }
        if m.min_area_stretch < self.min_area_stretch {
            v.push(format!("min_area_stretch {:.3} < {:.3}", m.min_area_stretch, self.min_area_stretch));
        }
        v
    }
}

/// One sampled angle within a [`JointSweep`].
#[derive(Clone, Debug, PartialEq)]
pub struct SweepSample {
    pub sweep: String,
    pub bone: String,
    pub angle_deg: f32,
    pub metrics: PoseBendMetrics,
    pub passed: bool,
    pub violations: Vec<String>,
}

/// Aggregated report over all joint sweeps.
#[derive(Clone, Debug, PartialEq)]
pub struct BendReport {
    pub samples: Vec<SweepSample>,
    pub worst: PoseBendMetrics,
    pub passed: bool,
    pub violations: Vec<String>,
}

impl BendReport {
    /// Bounded JSON summary of the bend report.
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("passed", Json::Bool(self.passed)),
            ("worst", self.worst.to_json()),
            ("violations", Json::arr(self.violations.iter().take(64).map(|s| Json::Str(s.clone())))),
            (
                "samples",
                Json::arr(self.samples.iter().map(|s| {
                    Json::obj([
                        ("sweep", Json::Str(s.sweep.clone())),
                        ("bone", Json::Str(s.bone.clone())),
                        ("angle_deg", Json::Num(f64::from(s.angle_deg))),
                        ("passed", Json::Bool(s.passed)),
                        ("metrics", s.metrics.to_json()),
                    ])
                })),
            ),
        ])
    }
}

/// Standard practical joint sweeps for the 18-bone human rig (`figure::BONES`), optionally adding
/// a jaw-opening sweep when `has_jaw` is true.
pub fn human_sweeps(has_jaw: bool) -> Vec<JointSweep> {
    let s = |name: &str, bone: &str, axis: [f32; 3], angle_deg: f32, steps: u32| JointSweep {
        name: name.to_string(),
        bone: bone.to_string(),
        axis,
        angle_deg,
        steps,
    };
    let mut out = vec![
        s("knee_l_flex", "shin_l", [1.0, 0.0, 0.0], 90.0, 3),
        s("knee_r_flex", "shin_r", [1.0, 0.0, 0.0], 90.0, 3),
        s("hip_l_flex", "thigh_l", [1.0, 0.0, 0.0], -90.0, 3),
        s("hip_r_flex", "thigh_r", [1.0, 0.0, 0.0], -90.0, 3),
        s("ankle_l_dorsi", "foot_l", [1.0, 0.0, 0.0], -25.0, 2),
        s("ankle_l_plantar", "foot_l", [1.0, 0.0, 0.0], 35.0, 2),
        s("elbow_l_flex", "forearm_l", [1.0, 0.0, 0.0], -90.0, 3),
        s("elbow_r_flex", "forearm_r", [1.0, 0.0, 0.0], -90.0, 3),
        s("shoulder_l_adduct", "upperarm_l", [0.0, 0.0, 1.0], -35.0, 2),
        s("shoulder_r_adduct", "upperarm_r", [0.0, 0.0, 1.0], 35.0, 2),
        s("shoulder_l_flex", "upperarm_l", [1.0, 0.0, 0.0], -90.0, 3),
        s("wrist_l_flex", "hand_l", [1.0, 0.0, 0.0], -45.0, 2),
        s("spine_flex", "spine", [1.0, 0.0, 0.0], 30.0, 2),
        s("chest_twist", "chest", [0.0, 1.0, 0.0], 30.0, 2),
        s("neck_nod", "neck", [1.0, 0.0, 0.0], 25.0, 2),
        s("head_yaw", "head", [0.0, 1.0, 0.0], 45.0, 2),
    ];
    if has_jaw {
        out.push(s("jaw_open", "jaw", [1.0, 0.0, 0.0], 30.0, 2));
    }
    out
}

/// Clean functional / mid-ROM bilateral joint sweeps for the human rig (`figure::BONES`),
/// covering everyday locomotion and reach angles where single-bone LBS without corrective
/// blendshapes must hold strict [`BendLimits::default`] (zero flips, zero self-intersections,
/// stretch `<= 2.5`, local volume within `±30%`):
/// - Bilateral knees `90°`, hips `-42°`, ankles `-25°/+30°`, elbows `-95°`,
///   shoulders adduct `20°` (arm alongside hip without trunk collision) / abduct `90°` / flex `-90°`,
///   wrists `-40°`, plus spine `30°`, chest twist `30°`, neck nod `25°`, head yaw `45°`.
pub fn human_sweeps_functional_rom() -> Vec<JointSweep> {
    let s = |name: &str, bone: &str, axis: [f32; 3], angle_deg: f32, steps: u32| JointSweep {
        name: name.to_string(),
        bone: bone.to_string(),
        axis,
        angle_deg,
        steps,
    };
    vec![
        s("knee_l_flex_90", "shin_l", [1.0, 0.0, 0.0], 90.0, 2),
        s("knee_r_flex_90", "shin_r", [1.0, 0.0, 0.0], 90.0, 2),
        s("hip_l_flex_42", "thigh_l", [1.0, 0.0, 0.0], -42.0, 2),
        s("hip_r_flex_42", "thigh_r", [1.0, 0.0, 0.0], -42.0, 2),
        s("ankle_l_dorsi_25", "foot_l", [1.0, 0.0, 0.0], -25.0, 2),
        s("ankle_r_dorsi_25", "foot_r", [1.0, 0.0, 0.0], -25.0, 2),
        s("ankle_l_plantar_30", "foot_l", [1.0, 0.0, 0.0], 30.0, 2),
        s("ankle_r_plantar_30", "foot_r", [1.0, 0.0, 0.0], 30.0, 2),
        s("elbow_l_flex_95", "forearm_l", [1.0, 0.0, 0.0], -95.0, 2),
        s("elbow_r_flex_95", "forearm_r", [1.0, 0.0, 0.0], -95.0, 2),
        s("shoulder_l_adduct_20", "upperarm_l", [0.0, 0.0, 1.0], -20.0, 2),
        s("shoulder_r_adduct_20", "upperarm_r", [0.0, 0.0, 1.0], 20.0, 2),
        s("shoulder_l_abduct_90", "upperarm_l", [0.0, 0.0, 1.0], 90.0, 2),
        s("shoulder_r_abduct_90", "upperarm_r", [0.0, 0.0, 1.0], -90.0, 2),
        s("shoulder_l_flex_90", "upperarm_l", [1.0, 0.0, 0.0], -90.0, 2),
        s("shoulder_r_flex_90", "upperarm_r", [1.0, 0.0, 0.0], -90.0, 2),
        s("wrist_l_flex_40", "hand_l", [1.0, 0.0, 0.0], -40.0, 2),
        s("wrist_r_flex_40", "hand_r", [1.0, 0.0, 0.0], -40.0, 2),
        s("spine_flex_30", "spine", [1.0, 0.0, 0.0], 30.0, 2),
        s("chest_twist_30", "chest", [0.0, 1.0, 0.0], 30.0, 2),
        s("neck_nod_25", "neck", [1.0, 0.0, 0.0], 25.0, 2),
        s("head_yaw_45", "head", [0.0, 1.0, 0.0], 45.0, 2),
    ]
}

/// Full adult anatomical ROM joint sweeps (`docs/research/library/A5-joint-rom.md` &
/// `A11-joint-ranges.md`) for the human rig (`figure::BONES`, +`jaw` when `has_jaw` is true):
/// - Knee flexion `135°` (CDC 20-44 M `137.7°` / F `141.9°`, 38 CFR `140°`)
/// - Elbow flexion `142°` (Dempster `142°`, CDC 20-44 M `144.6°` / F `150.0°`)
/// - Hip flexion `125°` (38 CFR `125°`, CDC 20-44 M `130.4°` / F `133.8°`)
/// - Shoulder flexion `170°` (CDC 20-44 M `168.8°` / F `172.0°`)
/// - Shoulder abduction delta `135°` from the `35°` A-pose rest angle (`170°` anatomical abduction;
///   named `shoulder_*_abduct_135` to state the exact swept rotation honestly)
/// - Bilateral ankle dorsiflexion `25°` / plantarflexion `45°`, bilateral wrist flexion `70°`,
///   spine `45°`, chest `40°`, neck `40°`, head yaw `65°`, optional jaw `35°`.
pub fn human_sweeps_full_rom(has_jaw: bool) -> Vec<JointSweep> {
    let s = |name: &str, bone: &str, axis: [f32; 3], angle_deg: f32, steps: u32| JointSweep {
        name: name.to_string(),
        bone: bone.to_string(),
        axis,
        angle_deg,
        steps,
    };
    let mut out = vec![
        s("knee_l_flex_135", "shin_l", [1.0, 0.0, 0.0], 135.0, 3),
        s("knee_r_flex_135", "shin_r", [1.0, 0.0, 0.0], 135.0, 3),
        s("hip_l_flex_125", "thigh_l", [1.0, 0.0, 0.0], -125.0, 3),
        s("hip_r_flex_125", "thigh_r", [1.0, 0.0, 0.0], -125.0, 3),
        s("ankle_l_dorsi_25", "foot_l", [1.0, 0.0, 0.0], -25.0, 2),
        s("ankle_r_dorsi_25", "foot_r", [1.0, 0.0, 0.0], -25.0, 2),
        s("ankle_l_plantar_45", "foot_l", [1.0, 0.0, 0.0], 45.0, 2),
        s("ankle_r_plantar_45", "foot_r", [1.0, 0.0, 0.0], 45.0, 2),
        s("elbow_l_flex_142", "forearm_l", [1.0, 0.0, 0.0], -142.0, 3),
        s("elbow_r_flex_142", "forearm_r", [1.0, 0.0, 0.0], -142.0, 3),
        s("shoulder_l_adduct_35", "upperarm_l", [0.0, 0.0, 1.0], -35.0, 2),
        s("shoulder_r_adduct_35", "upperarm_r", [0.0, 0.0, 1.0], 35.0, 2),
        s("shoulder_l_abduct_135", "upperarm_l", [0.0, 0.0, 1.0], 135.0, 3),
        s("shoulder_r_abduct_135", "upperarm_r", [0.0, 0.0, 1.0], -135.0, 3),
        s("shoulder_l_flex_170", "upperarm_l", [1.0, 0.0, 0.0], -170.0, 3),
        s("shoulder_r_flex_170", "upperarm_r", [1.0, 0.0, 0.0], -170.0, 3),
        s("wrist_l_flex_70", "hand_l", [1.0, 0.0, 0.0], -70.0, 2),
        s("wrist_r_flex_70", "hand_r", [1.0, 0.0, 0.0], -70.0, 2),
        s("spine_flex_45", "spine", [1.0, 0.0, 0.0], 45.0, 2),
        s("chest_twist_40", "chest", [0.0, 1.0, 0.0], 40.0, 2),
        s("neck_nod_40", "neck", [1.0, 0.0, 0.0], 40.0, 2),
        s("head_yaw_65", "head", [0.0, 1.0, 0.0], 65.0, 2),
    ];
    if has_jaw {
        out.push(s("jaw_open_35", "jaw", [1.0, 0.0, 0.0], 35.0, 2));
    }
    out
}

/// Measures geometry bend metrics for one posed state of `mesh` on `skel`.
///
/// Pass `active_bone` to also compute the capped local blend-zone volume ratio around that joint.
pub fn measure_pose(mesh: &MeshData, skel: &Skeleton, pose: &Pose, active_bone: Option<usize>) -> PoseBendMetrics {
    let rest = RestTopology::build(mesh);
    let mut scratch = EvalScratch::default();
    rest.measure(mesh, skel, pose, active_bone, &mut scratch)
}

/// Runs every [`JointSweep`] on `mesh` and `skel`, building rest topology once and reusing scratch
/// buffers across all poses, then evaluates each sample against `limits`.
pub fn measure_sweeps(mesh: &MeshData, skel: &Skeleton, sweeps: &[JointSweep], limits: &BendLimits) -> BendReport {
    let rest = RestTopology::build(mesh);
    let mut scratch = EvalScratch::default();
    let base = skel.rest_pose();
    let mut samples = Vec::new();
    let mut worst = PoseBendMetrics::identity();
    let mut all_violations = Vec::new();
    let mut first = true;

    for sweep in sweeps {
        let Some(bone_idx) = skel.find(&sweep.bone) else { continue };
        let steps = sweep.steps.clamp(1, 64);
        let axis = math3::normalize(sweep.axis);
        for step in 1..=steps {
            let angle = sweep.angle_deg * (step as f32 / steps as f32);
            let mut pose = base.clone();
            pose.local[bone_idx].r = qmul(pose.local[bone_idx].r, qaxis(axis, angle));
            let metrics = rest.measure(mesh, skel, &pose, Some(bone_idx), &mut scratch);
            let violations = limits.check(&metrics);
            let passed = violations.is_empty();
            for msg in &violations {
                all_violations.push(format!("{}@{:.1}deg: {msg}", sweep.name, angle));
            }
            if first {
                worst = metrics.clone();
                first = false;
            } else {
                merge_worst(&mut worst, &metrics);
            }
            samples.push(SweepSample { sweep: sweep.name.clone(), bone: sweep.bone.clone(), angle_deg: angle, metrics, passed, violations });
        }
    }

    let passed = all_violations.is_empty();
    BendReport { samples, worst, passed, violations: all_violations }
}

fn merge_worst(w: &mut PoseBendMetrics, m: &PoseBendMetrics) {
    if (m.global_volume_ratio - 1.0).abs() > (w.global_volume_ratio - 1.0).abs() {
        w.global_volume_ratio = m.global_volume_ratio;
    }
    if let Some(lr) = m.local_volume_ratio {
        w.local_volume_ratio = Some(match w.local_volume_ratio {
            Some(wl) if (wl - 1.0).abs() >= (lr - 1.0).abs() => wl,
            _ => lr,
        });
    }
    w.self_intersections = w.self_intersections.max(m.self_intersections);
    w.max_fold_deg = w.max_fold_deg.max(m.max_fold_deg);
    w.max_fold_delta_deg = w.max_fold_delta_deg.max(m.max_fold_delta_deg);
    w.flipped_tris = w.flipped_tris.max(m.flipped_tris);
    w.max_edge_stretch = w.max_edge_stretch.max(m.max_edge_stretch);
    w.min_edge_stretch = w.min_edge_stretch.min(m.min_edge_stretch);
    w.max_area_stretch = w.max_area_stretch.max(m.max_area_stretch);
    w.min_area_stretch = w.min_area_stretch.min(m.min_area_stretch);
}

// ---------------------------------------------------------------------------------------------
// Precomputed rest-mesh topology & evaluation scratch

struct RestTopology {
    /// Welded vertex id for each original vertex (`0..num_welded`).
    weld: Vec<u32>,
    /// One representative original vertex index per welded vertex (for fast posed position lookup).
    rep: Vec<u32>,
    /// Rest positions in `f64`, indexed by welded vertex id.
    rest_pos: Vec<D3>,
    /// Triangles using welded vertex ids.
    wtris: Vec<[u32; 3]>,
    /// Original triangle vertex indices (for skinning normal lookup).
    otris: Vec<[u32; 3]>,
    /// Rest unit face normal and area per triangle.
    rest_normals: Vec<D3>,
    rest_areas: Vec<f64>,
    /// Unique undirected welded edges `(u, v)` with rest length `> 1e-9`.
    edges: Vec<(u32, u32, f64)>,
    /// Adjacent triangle pairs `(t0, t1)` sharing an edge, with rest normal dot product and rest
    /// dihedral fold angle (deg).
    adj_pairs: Vec<(u32, u32, f64, f64)>,
    /// Global signed volume of the rest mesh.
    rest_volume: f64,
}

#[derive(Default)]
struct EvalScratch {
    model: Vec<Affine>,
    skin: Vec<Affine>,
    posed_w: Vec<D3>,
    tri_normals: Vec<D3>,
    tri_areas: Vec<f64>,
    aabbs: Vec<([f32; 3], [f32; 3])>,
    cell_bounds: Vec<([u16; 3], [u16; 3])>,
    grid: Vec<u64>,
}

impl RestTopology {
    fn build(mesh: &MeshData) -> Self {
        let nv = mesh.positions.len();
        let nt = mesh.indices.len() / 3;
        // Weld vertices by exact canonical f32 bits (sorted Vec, no HashMap).
        let mut keyed: Vec<([u32; 3], u32)> = (0..nv)
            .map(|i| {
                let p = mesh.positions[i];
                let k = p.map(|x| if x == 0.0 { 0u32 } else { x.to_bits() });
                (k, i as u32)
            })
            .collect();
        keyed.sort_unstable();
        let mut weld = vec![0u32; nv];
        let mut rep = Vec::with_capacity(nv);
        let mut rest_pos = Vec::with_capacity(nv);
        let mut prev_key: Option<[u32; 3]> = None;
        for (k, orig) in keyed {
            if prev_key != Some(k) {
                prev_key = Some(k);
                rep.push(orig);
                rest_pos.push(mesh.positions[orig as usize].map(f64::from));
            }
            weld[orig as usize] = (rep.len() - 1) as u32;
        }

        let mut wtris = Vec::with_capacity(nt);
        let mut otris = Vec::with_capacity(nt);
        let mut rest_normals = Vec::with_capacity(nt);
        let mut rest_areas = Vec::with_capacity(nt);
        let mut edge_tris: Vec<((u32, u32), u32)> = Vec::with_capacity(nt * 3);

        for t in 0..nt {
            let o = [mesh.indices[3 * t], mesh.indices[3 * t + 1], mesh.indices[3 * t + 2]];
            let w = [weld[o[0] as usize], weld[o[1] as usize], weld[o[2] as usize]];
            otris.push(o);
            wtris.push(w);
            let (n, area) = tri_normal_area(rest_pos[w[0] as usize], rest_pos[w[1] as usize], rest_pos[w[2] as usize]);
            rest_normals.push(n);
            rest_areas.push(area);
            for k in 0..3 {
                let (a, b) = (w[k], w[(k + 1) % 3]);
                if a != b {
                    edge_tris.push(((a.min(b), a.max(b)), t as u32));
                }
            }
        }
        edge_tris.sort_unstable();

        let mut edges = Vec::with_capacity(edge_tris.len() / 2);
        let mut adj_pairs = Vec::with_capacity(edge_tris.len() / 2);
        let mut i = 0;
        while i < edge_tris.len() {
            let e = edge_tris[i].0;
            let mut j = i + 1;
            while j < edge_tris.len() && edge_tris[j].0 == e {
                j += 1;
            }
            let len = dlen(dsub(rest_pos[e.1 as usize], rest_pos[e.0 as usize]));
            if len > 1e-9 {
                edges.push((e.0, e.1, len));
            }
            if j - i >= 2 {
                // Pair adjacent triangles on this edge (in manifold meshes j - i == 2).
                for a in i..j {
                    for b in (a + 1)..j {
                        let (t0, t1) = (edge_tris[a].1, edge_tris[b].1);
                        if t0 != t1 && rest_areas[t0 as usize] > 1e-12 && rest_areas[t1 as usize] > 1e-12 {
                            let rdot = ddot(rest_normals[t0 as usize], rest_normals[t1 as usize]).clamp(-1.0, 1.0);
                            let fold = dmath::acos_f64(rdot) * RAD_TO_DEG;
                            adj_pairs.push((t0, t1, rdot, fold));
                        }
                    }
                }
            }
            i = j;
        }

        let rest_volume = signed_volume(&rest_pos, &wtris);
        Self { weld, rep, rest_pos, wtris, otris, rest_normals, rest_areas, edges, adj_pairs, rest_volume }
    }

    fn measure(&self, mesh: &MeshData, skel: &Skeleton, pose: &Pose, active_bone: Option<usize>, sc: &mut EvalScratch) -> PoseBendMetrics {
        if self.wtris.is_empty() {
            return PoseBendMetrics::identity();
        }
        skel.model_space(pose, &mut sc.model);
        skel.skin_matrices(&sc.model, &mut sc.skin);
        skin_welded_positions(mesh, &self.rep, &sc.skin, &mut sc.posed_w);

        let local_volume_ratio = active_bone.and_then(|b| self.local_zone_volume_ratio(mesh, skel, b, &sc.posed_w));

        // Triangle normals, areas, global signed volume, area stretch, and flipped triangle check
        // in one pass over the triangles.
        sc.tri_normals.clear();
        sc.tri_areas.clear();
        let mut max_area_stretch = 0.0f64;
        let mut min_area_stretch = f64::INFINITY;
        let mut flipped_tris = 0u32;
        let skinned = mesh.is_skinned();
        let vol_origin = sc.posed_w[self.wtris[0][0] as usize];
        let mut vol6 = 0.0f64;

        for (t, &w) in self.wtris.iter().enumerate() {
            let (p0, p1, p2) = (sc.posed_w[w[0] as usize], sc.posed_w[w[1] as usize], sc.posed_w[w[2] as usize]);
            vol6 += tet6(vol_origin, p0, p1, p2);
            let (pn, pa) = tri_normal_area(p0, p1, p2);
            sc.tri_normals.push(pn);
            sc.tri_areas.push(pa);
            let ra = self.rest_areas[t];
            if ra > 1e-12 {
                let ratio = pa / ra;
                max_area_stretch = max_area_stretch.max(ratio);
                min_area_stretch = min_area_stretch.min(ratio);
                if pa <= 1e-12 {
                    flipped_tris += 1;
                } else {
                    let expected = expected_tri_normal(mesh, &sc.skin, self.otris[t], self.rest_normals[t], skinned);
                    if ddot(expected, pn) <= 0.0 {
                        flipped_tris += 1;
                    }
                }
            }
        }
        let posed_volume = vol6 / 6.0;
        let global_volume_ratio = if self.rest_volume.abs() > 1e-12 { posed_volume / self.rest_volume } else { 1.0 };
        if min_area_stretch == f64::INFINITY {
            max_area_stretch = 1.0;
            min_area_stretch = 1.0;
        }

        // Edge stretch ratios.
        let mut max_edge_stretch = 0.0f64;
        let mut min_edge_stretch = f64::INFINITY;
        for &(u, v, rlen) in &self.edges {
            let plen = dlen(dsub(sc.posed_w[v as usize], sc.posed_w[u as usize]));
            let ratio = plen / rlen;
            max_edge_stretch = max_edge_stretch.max(ratio);
            min_edge_stretch = min_edge_stretch.min(ratio);
        }
        if min_edge_stretch == f64::INFINITY {
            max_edge_stretch = 1.0;
            min_edge_stretch = 1.0;
        }

        // Dihedral fold angles: track minimum dot product (max fold) with one acos at the end,
        // and only evaluate acos for delta when the crease actually tightened (`pdot < rdot`).
        let mut min_pdot = 1.0f64;
        let mut max_fold_delta_deg = 0.0f64;
        for &(t0, t1, rdot, rfold) in &self.adj_pairs {
            if sc.tri_areas[t0 as usize] <= 1e-12 || sc.tri_areas[t1 as usize] <= 1e-12 {
                continue;
            }
            let pdot = ddot(sc.tri_normals[t0 as usize], sc.tri_normals[t1 as usize]).clamp(-1.0, 1.0);
            if pdot < min_pdot {
                min_pdot = pdot;
            }
            if pdot < rdot - 1e-6 {
                let pfold = dmath::acos_f64(pdot) * RAD_TO_DEG;
                let delta = pfold - rfold;
                if delta > max_fold_delta_deg {
                    max_fold_delta_deg = delta;
                }
            }
        }
        let max_fold_deg = dmath::acos_f64(min_pdot) * RAD_TO_DEG;

        let self_intersections = count_self_intersections(&self.wtris, sc);

        PoseBendMetrics {
            global_volume_ratio,
            local_volume_ratio,
            self_intersections,
            max_fold_deg,
            max_fold_delta_deg,
            flipped_tris,
            max_edge_stretch,
            min_edge_stretch,
            max_area_stretch,
            min_area_stretch,
        }
    }

    /// Local blend-zone volume ratio around `active_bone`, closing open boundary loops with
    /// centroid triangle fans in both rest and posed space.
    fn local_zone_volume_ratio(&self, mesh: &MeshData, skel: &Skeleton, active_bone: usize, posed_w: &[D3]) -> Option<f64> {
        if !mesh.is_skinned() {
            return None;
        }
        let mut in_sub = vec![false; skel.len()];
        for (b, flag) in in_sub.iter_mut().enumerate() {
            *flag = skel.is_under(b, active_bone);
        }
        // Mark welded vertices that blend across the active_bone subtree boundary.
        let mut blended = vec![false; self.rest_pos.len()];
        let mut any_blended = false;
        for (i, (&j, &w)) in mesh.joints.iter().zip(&mesh.weights).enumerate() {
            let (mut has_in, mut has_out) = (false, false);
            for k in 0..4 {
                if w[k] > 0 {
                    let b = j[k] as usize;
                    if b < in_sub.len() && in_sub[b] {
                        has_in = true;
                    } else {
                        has_out = true;
                    }
                }
            }
            if has_in && has_out {
                blended[self.weld[i] as usize] = true;
                any_blended = true;
            }
        }
        if !any_blended {
            return None;
        }
        // Local zone triangles: every triangle touching at least one blended vertex.
        let mut local_tris: Vec<[u32; 3]> = Vec::new();
        let mut dir_edges: Vec<(u32, u32)> = Vec::new();
        for &w in &self.wtris {
            if blended[w[0] as usize] || blended[w[1] as usize] || blended[w[2] as usize] {
                local_tris.push(w);
                dir_edges.push((w[0], w[1]));
                dir_edges.push((w[1], w[2]));
                dir_edges.push((w[2], w[0]));
            }
        }
        if local_tris.is_empty() {
            return None;
        }
        dir_edges.sort_unstable();
        // Boundary half-edges: (u, v) whose reverse (v, u) is not in the local zone.
        let mut boundary: Vec<(u32, u32)> = Vec::new();
        for &(u, v) in &dir_edges {
            if dir_edges.binary_search(&(v, u)).is_err() {
                boundary.push((u, v));
            }
        }
        let loops = trace_boundary_loops(&boundary);
        let rest_v = capped_zone_volume(&self.rest_pos, &local_tris, &loops);
        if rest_v.abs() <= 1e-10 {
            return None;
        }
        let posed_v = capped_zone_volume(posed_w, &local_tris, &loops);
        Some(posed_v / rest_v)
    }
}

/// Traces directed boundary half-edges `(u, v)` into ordered vertex loops (deterministic).
fn trace_boundary_loops(boundary: &[(u32, u32)]) -> Vec<Vec<u32>> {
    if boundary.is_empty() {
        return Vec::new();
    }
    let mut edges = boundary.to_vec();
    edges.sort_unstable();
    let mut used = vec![false; edges.len()];
    let mut loops = Vec::new();
    for start in 0..edges.len() {
        if used[start] {
            continue;
        }
        let mut lp = Vec::new();
        let mut cur = start;
        let first_u = edges[start].0;
        loop {
            used[cur] = true;
            let (u, v) = edges[cur];
            lp.push(u);
            if v == first_u {
                break;
            }
            // Binary search for the first unused outgoing edge from `v`.
            let pos = edges.partition_point(|&(eu, _)| eu < v);
            let mut next = None;
            let mut k = pos;
            while k < edges.len() && edges[k].0 == v {
                if !used[k] {
                    next = Some(k);
                    break;
                }
                k += 1;
            }
            match next {
                Some(n) => cur = n,
                None => {
                    lp.push(v);
                    break;
                }
            }
        }
        if lp.len() >= 3 {
            loops.push(lp);
        }
    }
    loops
}

/// Signed volume of an open submesh closed by centroid triangle fans on each boundary loop.
fn capped_zone_volume(pos: &[D3], tris: &[[u32; 3]], loops: &[Vec<u32>]) -> f64 {
    let o = pos[tris[0][0] as usize];
    let mut v6 = 0.0f64;
    for &t in tris {
        v6 += tet6(o, pos[t[0] as usize], pos[t[1] as usize], pos[t[2] as usize]);
    }
    for lp in loops {
        let mut c = [0.0f64; 3];
        for &vi in lp {
            let p = pos[vi as usize];
            c[0] += p[0];
            c[1] += p[1];
            c[2] += p[2];
        }
        let inv = 1.0 / lp.len() as f64;
        c = [c[0] * inv, c[1] * inv, c[2] * inv];
        for k in 0..lp.len() {
            let u = lp[k];
            let v = lp[(k + 1) % lp.len()];
            // Open boundary edge ran u -> v; cap triangle (c, v, u) reverses it for outward winding.
            v6 += tet6(o, c, pos[v as usize], pos[u as usize]);
        }
    }
    v6 / 6.0
}

fn signed_volume(pos: &[D3], tris: &[[u32; 3]]) -> f64 {
    if tris.is_empty() {
        return 0.0;
    }
    let o = pos[tris[0][0] as usize];
    let mut v6 = 0.0f64;
    for &t in tris {
        v6 += tet6(o, pos[t[0] as usize], pos[t[1] as usize], pos[t[2] as usize]);
    }
    v6 / 6.0
}

#[inline]
fn tet6(o: D3, p0: D3, p1: D3, p2: D3) -> f64 {
    let (a, b, c) = (dsub(p0, o), dsub(p1, o), dsub(p2, o));
    ddot(a, dcross(b, c))
}

fn expected_tri_normal(mesh: &MeshData, skin: &[Affine], tri: [u32; 3], rest_n: D3, skinned: bool) -> D3 {
    if !skinned {
        return rest_n;
    }
    let rn = [rest_n[0] as f32, rest_n[1] as f32, rest_n[2] as f32];
    // Fast path: all three corners rigidly bound to the same bone (>90% of triangles).
    let (w0, w1, w2) = (mesh.weights[tri[0] as usize], mesh.weights[tri[1] as usize], mesh.weights[tri[2] as usize]);
    let (j0, j1, j2) = (mesh.joints[tri[0] as usize], mesh.joints[tri[1] as usize], mesh.joints[tri[2] as usize]);
    if w0[0] == 255 && w1[0] == 255 && w2[0] == 255 && j0[0] == j1[0] && j1[0] == j2[0] {
        return skin[j0[0] as usize].apply_normal(rn).map(f64::from);
    }
    let mut sum = [0.0f64; 3];
    for &(j, w) in &[(j0, w0), (j1, w1), (j2, w2)] {
        if w[0] == 255 {
            let tn = skin[j[0] as usize].apply_normal(rn);
            sum[0] += f64::from(tn[0]);
            sum[1] += f64::from(tn[1]);
            sum[2] += f64::from(tn[2]);
            continue;
        }
        for k in 0..4 {
            if w[k] == 0 {
                continue;
            }
            let f = f64::from(w[k]) * (1.0 / 255.0);
            let tn = skin[j[k] as usize].apply_normal(rn);
            sum[0] += f64::from(tn[0]) * f;
            sum[1] += f64::from(tn[1]) * f;
            sum[2] += f64::from(tn[2]) * f;
        }
    }
    let l = dlen(sum);
    if l > 1e-12 { [sum[0] / l, sum[1] / l, sum[2] / l] } else { rest_n }
}

/// Skins only the unique welded representative vertices' positions directly into `out` (`f64`),
/// avoiding redundant normal transforms and duplicate split-vertex skinning.
fn skin_welded_positions(mesh: &MeshData, rep: &[u32], skin_mats: &[Affine], out: &mut Vec<D3>) {
    out.clear();
    if !mesh.is_skinned() {
        out.extend(rep.iter().map(|&orig| mesh.positions[orig as usize].map(f64::from)));
        return;
    }
    for &orig in rep {
        let i = orig as usize;
        let p = mesh.positions[i];
        let (j, w) = (mesh.joints[i], mesh.weights[i]);
        let q = if w[0] == 255 {
            skin_mats[j[0] as usize].apply_point(p)
        } else {
            let mut acc = [0.0f32; 3];
            for k in 0..4 {
                if w[k] == 0 {
                    continue;
                }
                let f = f32::from(w[k]) * (1.0 / 255.0);
                let pt = skin_mats[j[k] as usize].apply_point(p);
                acc[0] += pt[0] * f;
                acc[1] += pt[1] * f;
                acc[2] += pt[2] * f;
            }
            acc
        };
        out.push(q.map(f64::from));
    }
}

// ---------------------------------------------------------------------------------------------
// Spatial grid & exact Möller/SAT triangle-triangle intersection in f64

const CELL_MAX: u16 = 1023;

#[inline]
fn pack_cell(x: u16, y: u16, z: u16) -> u32 {
    (u32::from(x) << 20) | (u32::from(y) << 10) | u32::from(z)
}

#[inline]
fn pack_entry(cell: u32, tri: u32) -> u64 {
    (u64::from(cell) << 32) | u64::from(tri)
}

#[inline]
fn shares_vertex(a: [u32; 3], b: [u32; 3]) -> bool {
    a[0] == b[0] || a[0] == b[1] || a[0] == b[2] || a[1] == b[0] || a[1] == b[1] || a[1] == b[2] || a[2] == b[0] || a[2] == b[1] || a[2] == b[2]
}

#[inline]
fn aabb_overlap(a: &([f32; 3], [f32; 3]), b: &([f32; 3], [f32; 3])) -> bool {
    a.0[0] <= b.1[0] && a.1[0] >= b.0[0] && a.0[1] <= b.1[1] && a.1[1] >= b.0[1] && a.0[2] <= b.1[2] && a.1[2] >= b.0[2]
}

fn count_self_intersections(wtris: &[[u32; 3]], sc: &mut EvalScratch) -> u32 {
    let pos = &sc.posed_w;
    let nt = wtris.len();
    if nt < 2 {
        return 0;
    }
    sc.aabbs.clear();
    let mut g_min = [f32::INFINITY; 3];
    let mut g_max = [f32::NEG_INFINITY; 3];
    let mut sum_ext = 0.0f64;
    let mut max_ext = 0.0f64;
    for &t in wtris {
        let p0 = [pos[t[0] as usize][0] as f32, pos[t[0] as usize][1] as f32, pos[t[0] as usize][2] as f32];
        let p1 = [pos[t[1] as usize][0] as f32, pos[t[1] as usize][1] as f32, pos[t[1] as usize][2] as f32];
        let p2 = [pos[t[2] as usize][0] as f32, pos[t[2] as usize][1] as f32, pos[t[2] as usize][2] as f32];
        let lo = [p0[0].min(p1[0]).min(p2[0]), p0[1].min(p1[1]).min(p2[1]), p0[2].min(p1[2]).min(p2[2])];
        let hi = [p0[0].max(p1[0]).max(p2[0]), p0[1].max(p1[1]).max(p2[1]), p0[2].max(p1[2]).max(p2[2])];
        for k in 0..3 {
            g_min[k] = g_min[k].min(lo[k]);
            g_max[k] = g_max[k].max(hi[k]);
        }
        let ext = f64::from((hi[0] - lo[0]).max(hi[1] - lo[1]).max(hi[2] - lo[2]));
        sum_ext += ext;
        max_ext = max_ext.max(ext);
        sc.aabbs.push((lo, hi));
    }
    let mesh_span = f64::from((g_max[0] - g_min[0]).max(g_max[1] - g_min[1]).max(g_max[2] - g_min[2]));
    let mean_ext = sum_ext / nt as f64;
    let cell = (mean_ext * 2.4).max(max_ext / 16.0).max(mesh_span / 512.0).max(1e-4);
    let inv_cell = (1.0 / cell) as f32;

    sc.cell_bounds.clear();
    sc.grid.clear();
    for (ti, &(lo, hi)) in sc.aabbs.iter().enumerate() {
        // Non-negative finite float cast truncates identically to floor across all IEEE-754 targets.
        let c0 = [
            (((lo[0] - g_min[0]) * inv_cell).max(0.0) as u32).min(u32::from(CELL_MAX)) as u16,
            (((lo[1] - g_min[1]) * inv_cell).max(0.0) as u32).min(u32::from(CELL_MAX)) as u16,
            (((lo[2] - g_min[2]) * inv_cell).max(0.0) as u32).min(u32::from(CELL_MAX)) as u16,
        ];
        let c1 = [
            (((hi[0] - g_min[0]) * inv_cell).max(0.0) as u32).min(u32::from(CELL_MAX)) as u16,
            (((hi[1] - g_min[1]) * inv_cell).max(0.0) as u32).min(u32::from(CELL_MAX)) as u16,
            (((hi[2] - g_min[2]) * inv_cell).max(0.0) as u32).min(u32::from(CELL_MAX)) as u16,
        ];
        sc.cell_bounds.push((c0, c1));
        for x in c0[0]..=c1[0] {
            for y in c0[1]..=c1[1] {
                for z in c0[2]..=c1[2] {
                    sc.grid.push(pack_entry(pack_cell(x, y, z), ti as u32));
                }
            }
        }
    }
    sc.grid.sort_unstable();

    let mut count = 0u32;
    let mut i = 0;
    while i < sc.grid.len() {
        let key = (sc.grid[i] >> 32) as u32;
        let mut j = i + 1;
        while j < sc.grid.len() && (sc.grid[j] >> 32) as u32 == key {
            j += 1;
        }
        if j - i >= 2 {
            for a in i..j {
                let t0 = sc.grid[a] as u32 as usize;
                let w0 = wtris[t0];
                let ab0 = &sc.aabbs[t0];
                let cb0 = sc.cell_bounds[t0].0;
                for b in (a + 1)..j {
                    let t1 = sc.grid[b] as u32 as usize;
                    if shares_vertex(w0, wtris[t1]) {
                        continue;
                    }
                    if !aabb_overlap(ab0, &sc.aabbs[t1]) {
                        continue;
                    }
                    // Test each overlapping pair exactly once: at their unique minimum shared cell.
                    let cb1 = sc.cell_bounds[t1].0;
                    let first = pack_cell(cb0[0].max(cb1[0]), cb0[1].max(cb1[1]), cb0[2].max(cb1[2]));
                    if key != first {
                        continue;
                    }
                    let w1 = wtris[t1];
                    let tri0 = [pos[w0[0] as usize], pos[w0[1] as usize], pos[w0[2] as usize]];
                    let tri1 = [pos[w1[0] as usize], pos[w1[1] as usize], pos[w1[2] as usize]];
                    if tri_tri_intersect(tri0, tri1) {
                        count = count.saturating_add(1);
                    }
                }
            }
        }
        i = j;
    }
    count
}

/// Exact Möller / SAT triangle-triangle intersection test in `f64` for non-adjacent triangles.
fn tri_tri_intersect(p: [D3; 3], q: [D3; 3]) -> bool {
    let n0 = dcross(dsub(p[1], p[0]), dsub(p[2], p[0]));
    let n0_sq = ddot(n0, n0);
    if n0_sq <= 1e-30 {
        return false;
    }
    let eps0 = 1e-12 * n0_sq.sqrt();
    let dq = [ddot(n0, dsub(q[0], p[0])), ddot(n0, dsub(q[1], p[0])), ddot(n0, dsub(q[2], p[0]))];
    if (dq[0] > eps0 && dq[1] > eps0 && dq[2] > eps0) || (dq[0] < -eps0 && dq[1] < -eps0 && dq[2] < -eps0) {
        return false;
    }

    let n1 = dcross(dsub(q[1], q[0]), dsub(q[2], q[0]));
    let n1_sq = ddot(n1, n1);
    if n1_sq <= 1e-30 {
        return false;
    }
    let eps1 = 1e-12 * n1_sq.sqrt();
    let dp = [ddot(n1, dsub(p[0], q[0])), ddot(n1, dsub(p[1], q[0])), ddot(n1, dsub(p[2], q[0]))];
    if (dp[0] > eps1 && dp[1] > eps1 && dp[2] > eps1) || (dp[0] < -eps1 && dp[1] < -eps1 && dp[2] < -eps1) {
        return false;
    }

    let dir = dcross(n0, n1);
    let dir_sq = ddot(dir, dir);
    if dir_sq <= 1e-24 * n0_sq * n1_sq {
        // Coplanar (or parallel planes touching within eps): test 2D projection.
        if dq[0].abs() <= eps0 && dq[1].abs() <= eps0 && dq[2].abs() <= eps0 {
            return coplanar_tri_tri(n0, p, q);
        }
        return false;
    }

    let Some((a0, a1)) = plane_clip_interval(p, dp, dir, eps1) else { return false };
    let Some((b0, b1)) = plane_clip_interval(q, dq, dir, eps0) else { return false };
    a0.max(b0) <= a1.min(b1)
}

/// Projects the intersection of triangle `v` with a plane (vertex signed distances `d`) onto `dir`.
fn plane_clip_interval(v: [D3; 3], d: [f64; 3], dir: D3, eps: f64) -> Option<(f64, f64)> {
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    let mut hit = false;
    for i in 0..3 {
        let j = (i + 1) % 3;
        let (di, dj) = (d[i], d[j]);
        if di.abs() <= eps {
            let s = ddot(dir, v[i]);
            lo = lo.min(s);
            hi = hi.max(s);
            hit = true;
        }
        if (di > eps && dj < -eps) || (di < -eps && dj > eps) {
            let t = di / (di - dj);
            let pt = [v[i][0] + t * (v[j][0] - v[i][0]), v[i][1] + t * (v[j][1] - v[i][1]), v[i][2] + t * (v[j][2] - v[i][2])];
            let s = ddot(dir, pt);
            lo = lo.min(s);
            hi = hi.max(s);
            hit = true;
        }
    }
    hit.then_some((lo, hi))
}

/// 2D overlap test for coplanar triangles projected onto the dominant plane of normal `n`.
fn coplanar_tri_tri(n: D3, p: [D3; 3], q: [D3; 3]) -> bool {
    let (ax, ay) = if n[0].abs() >= n[1].abs() && n[0].abs() >= n[2].abs() {
        (1, 2)
    } else if n[1].abs() >= n[2].abs() {
        (0, 2)
    } else {
        (0, 1)
    };
    let proj = |v: D3| [v[ax], v[ay]];
    let a = [proj(p[0]), proj(p[1]), proj(p[2])];
    let b = [proj(q[0]), proj(q[1]), proj(q[2])];
    for i in 0..3 {
        for j in 0..3 {
            if seg_intersect_2d(a[i], a[(i + 1) % 3], b[j], b[(j + 1) % 3]) {
                return true;
            }
        }
    }
    point_in_tri_2d(a[0], b) || point_in_tri_2d(b[0], a)
}

fn orient_2d(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

fn seg_intersect_2d(a0: [f64; 2], a1: [f64; 2], b0: [f64; 2], b1: [f64; 2]) -> bool {
    let d1 = orient_2d(b0, b1, a0);
    let d2 = orient_2d(b0, b1, a1);
    let d3 = orient_2d(a0, a1, b0);
    let d4 = orient_2d(a0, a1, b1);
    ((d1 > 0.0 && d2 < 0.0) || (d1 < 0.0 && d2 > 0.0)) && ((d3 > 0.0 && d4 < 0.0) || (d3 < 0.0 && d4 > 0.0))
}

fn point_in_tri_2d(p: [f64; 2], t: [[f64; 2]; 3]) -> bool {
    let o0 = orient_2d(t[0], t[1], p);
    let o1 = orient_2d(t[1], t[2], p);
    let o2 = orient_2d(t[2], t[0], p);
    let has_neg = o0 < 0.0 || o1 < 0.0 || o2 < 0.0;
    let has_pos = o0 > 0.0 || o1 > 0.0 || o2 > 0.0;
    !(has_neg && has_pos)
}

// ---------------------------------------------------------------------------------------------
// f64 vector helpers (deterministic)

#[inline]
fn dsub(a: D3, b: D3) -> D3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
fn ddot(a: D3, b: D3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
fn dcross(a: D3, b: D3) -> D3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

#[inline]
fn dlen(a: D3) -> f64 {
    ddot(a, a).sqrt()
}

#[inline]
fn tri_normal_area(a: D3, b: D3, c: D3) -> (D3, f64) {
    let cr = dcross(dsub(b, a), dsub(c, a));
    let l = dlen(cr);
    if l > 1e-24 { ([cr[0] / l, cr[1] / l, cr[2] / l], 0.5 * l) } else { ([0.0, 0.0, 0.0], 0.0) }
}
