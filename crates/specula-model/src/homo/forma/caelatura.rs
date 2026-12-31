//! The relief (Latin *caelatura*, work in relief): the body's second stage, run on the subdivided
//! mesh between the subdivision and the sole's clamp (FORM_MEND_RELIEF, section 1).
//!
//! **Build 1** is the stage's frame and the four seam-fairing bands, and nothing else: the mask
//! and the pins' rule (1.2, 1.3), the base normals (1.4), the mirror (2.5), and a Taubin pair on
//! the normal component in a band round each of four seams a side (section 4): the leg's root,
//! the arm's root, the knee and the neck's base. No form and no sizing loop yet (builds 2 and 3).
//! **The bands are switched off** (the lead's ruling 9 after build 1): with no band and no form
//! the stage returns the mesh as it got it; the operator is kept, and run by its own tests.
//!
//! It writes positions only, along each vertex's base normal; weights, UVs, tags and colours stay.
//! Deterministic: f64 only, every loop in index order, neighbours in ascending id, Jacobi updates
//! (each step reads only the previous step's positions), fixed counts.

use super::{
    add, closest_on_seg, cross, dot, mirror_bone, norm, scale, smoothstep_f64, sub, unit, BodyQuadMesh, HandFrame, MorphedSkeleton, D3, BONE_CHEST,
    BONE_COUNT, BONE_FOOT_L, BONE_FOOT_R, BONE_FOREARM_L, BONE_FOREARM_R, BONE_HAND_L, BONE_HAND_R, BONE_HEAD, BONE_HIPS, BONE_JAW, BONE_NECK, BONE_SHIN_L,
    BONE_SPINE, BONE_THIGH_L, BONE_UPPERARM_L, BONE_UPPERARM_R, COLS,
};

mod back;
mod craniofacial_relief;
mod elastic_face;
mod face;
pub(crate) mod facs_morphs;
mod fairness_cage;
mod hand;
mod mammary;
mod muscle;
mod pilus_oral_cone;
mod pilus_wrap;
pub(super) use back::{apply_back_detail_shape, apply_base_seam_fairing, apply_torso_detail_shape};
pub(super) use face::{apply_face_sculpture, apply_face_sculpture_shape};
pub(super) use hand::apply_hand_relief_shape;
pub(super) use muscle::apply_muscle;

/// What the relief reads of the cage (FORM_MEND_RELIEF 1.1): the four seams' rings as cage
/// vertex ids of the left (+X) half, which keep their ids at every level of subdivision, and the
/// local radii (2.4) the bands' widths and the fairing's clamp are shares of.
#[derive(Clone, Debug)]
pub(super) struct ReliefPlaces {
    /// The leg's first ring (`t_f, t_m, t_b`, then row 0's columns 9 to 1): closed.
    pub(super) leg_r0: [usize; 12],
    /// The arm's first ring, round the armhole on the trunk: closed (`10` standard, `12` hero).
    pub(super) arm_r0: Vec<usize>,
    /// The leg's ring at the knee's station (`sk.knee`): closed.
    pub(super) knee: [usize; 12],
    /// The trunk's row 12, columns 0 (front midline) to 10 (back midline): the left half of the
    /// closed ring round the neck's base.
    pub(super) row12: [usize; COLS],
    /// `R_Th(t_furrow)`, metres.
    pub(super) r_thigh_top: f64,
    /// `R_Th(1.0)`, metres.
    pub(super) r_knee: f64,
    /// `R_Ua(0)`, metres.
    pub(super) r_arm_root: f64,
    /// `R_Tr`, metres.
    pub(super) r_neck: f64,
    /// The heights of the trunk's rows 11 and 12 (the neck band's width is half their spacing).
    pub(super) y_r11: f64,
    pub(super) y_r12: f64,
    /// The trunk's rows 0, 1 and 2, columns 0 to 10, and the thigh's first two rings under the
    /// leg's first ring (`T0` and the first station's): the rings either side of the leg's root,
    /// read by the seam's probe.
    #[cfg_attr(not(test), allow(dead_code, reason = "read by the seam's probe"))]
    pub(super) trunk_low: [[usize; COLS]; 3],
    #[cfg_attr(not(test), allow(dead_code, reason = "read by the seam's probe"))]
    pub(super) thigh_top: [[usize; 12]; 2],
}

/// What one pass of the stage did, for its tests.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct ReliefStats {
    /// Vertices with a band weight above zero.
    pub(super) in_bands: usize,
    /// Vertices whose total fairing displacement met the clamp (`0.10 R`, 4.2): a test bound.
    pub(super) fair_clamp_hits: usize,
    /// The largest total fairing displacement as a share of its clamp, before clamping.
    pub(super) fair_clamp_share_max: f64,
    /// The largest total fairing displacement, metres.
    pub(super) fair_max_m: f64,
}

/// Taubin's pair (G. Taubin, "A signal processing approach to fair surface design", SIGGRAPH
/// 1995; not in `docs/research/library`). ESTIMATE, the commonly quoted constants; band for `mu`
/// -0.52 to -0.55 (FORM_MEND_RELIEF 4.2, the lead's ruling 4).
const LAMBDA: f64 = 0.50;
const MU: f64 = -0.53;
/// A band reaches this share of its local radius each side of its seam (4.1). ESTIMATE, band 0.35
/// to 0.7.
const BAND_SHARE: f64 = 0.5;
/// A vertex's total fairing displacement is clamped to this share of its band's radius (4.2).
/// ESTIMATE; a test bound: no typical body meets it.
const FAIR_CLAMP_SHARE: f64 = 0.10;
/// The pins' rule (1.3): a vertex this much of the head's (`neck + head + jaw`) is not touched.
const HEAD_SKIP: f64 = 0.90 - 1e-12;
/// The neck band's own gate (4.1): it stops below the head lane's vertices.
const NECK_BAND_HEAD_MAX: f64 = 0.80;

/// Taubin pairs at each level (4.2): a diffusion reaches `h sqrt(steps)`, and halving the
/// spacing `h` needs four times the steps for the same reach.
fn fairing_pairs(level: u32) -> usize {
    match level {
        0 => 1,
        1 => 4,
        _ => 16,
    }
}

/// The share of the head's bones in a vertex's weights, `wH = neck + head + jaw` (1.2).
fn head_share(w: &[f64; BONE_COUNT]) -> f64 {
    w[BONE_NECK as usize] + w[BONE_HEAD as usize] + w[BONE_JAW as usize]
}

/// The mask (1.2): 1 on the body, fading to 0 on the head, the hands and the feet.
fn mask(w: &[f64; BONE_COUNT]) -> f64 {
    let wh = w[BONE_HAND_L as usize] + w[BONE_HAND_R as usize];
    let wf = w[BONE_FOOT_L as usize] + w[BONE_FOOT_R as usize];
    (1.0 - smoothstep_f64(0.50, 0.90, head_share(w)))
        * (1.0 - smoothstep_f64(0.30, 0.70, wh))
        * (1.0 - smoothstep_f64(0.30, 0.70, wf))
}

/// `B(t) = (1 - t^2)^3` for `|t| < 1`, else 0 (FORM_MEND_RELIEF notation).
fn falloff(t: f64) -> f64 {
    if t.abs() >= 1.0 {
        0.0
    } else {
        let u = 1.0 - t * t;
        u * u * u
    }
}

/// A vertex's weights as the left half's: the left and right bones swapped for `x < 0` (2.3, 2.5).
fn left_weights(pos: D3, w: &[f64; BONE_COUNT]) -> [f64; BONE_COUNT] {
    if pos[0] < 0.0 {
        let mut m = [0.0; BONE_COUNT];
        for (b, &val) in w.iter().enumerate() {
            m[mirror_bone(b)] = val;
        }
        m
    } else {
        *w
    }
}

/// The four seams (4.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Seam {
    LegRoot,
    ArmRoot,
    Knee,
    NeckBase,
}

impl Seam {
    /// The gate: how far a vertex's own weights let the band move it (4.1, regions of 2.3).
    fn gate(self, w: &[f64; BONE_COUNT]) -> f64 {
        let sum = |bones: &[u8]| -> f64 { bones.iter().map(|&b| w[b as usize]).sum::<f64>().min(1.0) };
        match self {
            Seam::LegRoot => sum(&[BONE_HIPS, BONE_SPINE, BONE_THIGH_L]),
            Seam::ArmRoot => sum(&[BONE_CHEST, BONE_UPPERARM_L]),
            Seam::Knee => sum(&[BONE_THIGH_L, BONE_SHIN_L]),
            Seam::NeckBase => {
                if head_share(w) < NECK_BAND_HEAD_MAX {
                    sum(&[BONE_CHEST, BONE_SPINE])
                } else {
                    0.0
                }
            }
        }
    }
}

/// One band: its seam's polyline (left half), its width and its radius.
struct Band {
    seam: Seam,
    pts: Vec<D3>,
    closed: bool,
    width: f64,
    radius: f64,
}

impl Band {
    /// The distance from `p` to the seam's polyline.
    fn distance(&self, p: D3) -> f64 {
        let n = self.pts.len();
        let segs = if self.closed { n } else { n.saturating_sub(1) };
        let mut best = f64::INFINITY;
        for i in 0..segs {
            let (a, b) = (self.pts[i], self.pts[(i + 1) % n]);
            best = best.min(norm(sub(p, closest_on_seg(p, a, b))));
        }
        best
    }
}

/// The bands on `mesh`, their polylines through the output positions of the rings' cage ids.
fn bands(mesh: &BodyQuadMesh, places: &ReliefPlaces) -> [Band; 4] {
    let pts = |ids: &[usize]| -> Vec<D3> { ids.iter().map(|&id| mesh.verts[id].pos).collect() };
    [
        Band { seam: Seam::LegRoot, pts: pts(&places.leg_r0), closed: true, width: BAND_SHARE * places.r_thigh_top, radius: places.r_thigh_top },
        Band { seam: Seam::ArmRoot, pts: pts(&places.arm_r0), closed: true, width: BAND_SHARE * places.r_arm_root, radius: places.r_arm_root },
        Band { seam: Seam::Knee, pts: pts(&places.knee), closed: true, width: BAND_SHARE * places.r_knee, radius: places.r_knee },
        Band {
            seam: Seam::NeckBase,
            pts: pts(&places.row12),
            // Columns 0 and 10 lie on the midline; with every vertex read at `|x|` the right
            // half's mirror is never nearer than the left half itself.
            closed: false,
            width: 0.5 * (places.y_r12 - places.y_r11).abs(),
            radius: places.r_neck,
        },
    ]
}

/// Each vertex's band weight `b(v) = B(d / W) x gate` (4.1) and the radius its clamp is a share
/// of; read at `(|x|, y, z)` with the weights mirrored (2.5). Where two bands meet a vertex it
/// takes the larger weight (the text is silent: see the build's report). A vertex of the head
/// (`wH >= 0.9`) gets none at all, whatever its other weights (the pins' rule, 1.3).
fn band_weights(mesh: &BodyQuadMesh, bands: &[Band]) -> Vec<(f64, f64)> {
    let mut out = vec![(0.0, 0.0); mesh.verts.len()];
    for (i, v) in mesh.verts.iter().enumerate() {
        let w = left_weights(v.pos, &v.weights);
        if head_share(&w) >= HEAD_SKIP {
            continue;
        }
        let p = [v.pos[0].abs(), v.pos[1], v.pos[2]];
        for band in bands {
            if band.width <= 1e-9 {
                continue;
            }
            let gate = band.seam.gate(&w);
            if gate <= 0.0 {
                continue;
            }
            let b = falloff(band.distance(p) / band.width) * gate;
            if b > out[i].0 {
                out[i] = (b, band.radius);
            }
        }
    }
    out
}

/// The base normal (1.4): the sum over the quads round a vertex of each quad's vector area
/// (`cross(c - a, d - b)`, twice the area of a skew quad), in quad order, made unit; a
/// midline vertex's has no `x`.
fn base_normals(mesh: &BodyQuadMesh) -> Vec<D3> {
    let mut n = vec![[0.0; 3]; mesh.verts.len()];
    for &[a, b, c, d] in &mesh.quads {
        let p = |i: usize| mesh.verts[i].pos;
        let nq = cross(sub(p(c), p(a)), sub(p(d), p(b)));
        for v in [a, b, c, d] {
            n[v] = add(n[v], nq);
        }
    }
    for (i, v) in mesh.verts.iter().enumerate() {
        n[i] = unit(n[i]);
        if v.on_midline {
            n[i][0] = 0.0;
            n[i] = unit(n[i]);
        }
    }
    n
}

/// Taubin fairing on the normal component (4.2), Jacobi. `b[i] > 0` marks the vertices that
/// move; each moves only along its base normal `n0[i]`, by `s[i]`, and its total is clamped to
/// `FAIR_CLAMP_SHARE x r[i]`. Returns each vertex's total `s` (after the clamp) and the stats.
fn fair(p0: &[D3], nbrs: &[Vec<usize>], n0: &[D3], b: &[(f64, f64)], pairs: usize) -> (Vec<f64>, ReliefStats) {
    let nv = p0.len();
    let moving: Vec<usize> = (0..nv).filter(|&i| b[i].0 > 0.0).collect();
    let mut s = vec![0.0f64; nv];
    let mut cur: Vec<D3> = p0.to_vec();
    let mut ds = vec![0.0f64; moving.len()];
    for _ in 0..pairs {
        for f in [LAMBDA, MU] {
            // Every update of this step reads `cur`, the previous step's positions.
            for (k, &i) in moving.iter().enumerate() {
                let nb = &nbrs[i];
                if nb.is_empty() {
                    ds[k] = 0.0;
                    continue;
                }
                let mut l = [0.0; 3];
                for &u in nb {
                    l = add(l, sub(cur[u], cur[i]));
                }
                let l = scale(l, 1.0 / nb.len() as f64);
                ds[k] = f * b[i].0 * dot(n0[i], l);
            }
            for (k, &i) in moving.iter().enumerate() {
                s[i] += ds[k];
            }
            for &i in &moving {
                cur[i] = add(p0[i], scale(n0[i], s[i]));
            }
        }
    }
    let mut stats = ReliefStats { in_bands: moving.len(), ..ReliefStats::default() };
    for &i in &moving {
        let cap = FAIR_CLAMP_SHARE * b[i].1;
        let a = s[i].abs();
        stats.fair_max_m = stats.fair_max_m.max(a);
        if cap > 0.0 {
            stats.fair_clamp_share_max = stats.fair_clamp_share_max.max(a / cap);
        }
        if a > cap {
            s[i] = cap.copysign(s[i]);
            stats.fair_clamp_hits += 1;
        }
    }
    (s, stats)
}

/// Whether the four seam-fairing bands run (section 4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Bands {
    Off,
    #[cfg_attr(not(test), allow(dead_code, reason = "the operator's own tests run the bands; the stage does not"))]
    On,
}

/// The lead's ruling 9 (FORM_MEND_RELIEF, "After build 1"): the bands are switched off. Fairing
/// kept the seams' height (a Taubin pair keeps the cage's own wavelength) and made hip flexion's
/// least area stretch fail; the seams are mended in the cage (ruling 8). The operator and its
/// tube tests stay; the stage with no band and no form returns the mesh bit for bit.
const SEAM_BANDS: Bands = Bands::Off;

/// The stage, on the subdivided mesh of level `level` (FORM_MEND_RELIEF 4.3, build 1: steps 1
/// and 2). Writes positions only.
pub(super) fn apply(mesh: &mut BodyQuadMesh, places: &ReliefPlaces, level: u32) -> ReliefStats {
    apply_with(mesh, places, level, SEAM_BANDS)
}

/// The stage with the bands as `with` says (its tests run them on).
fn apply_with(mesh: &mut BodyQuadMesh, places: &ReliefPlaces, level: u32, with: Bands) -> ReliefStats {
    if with == Bands::Off {
        return ReliefStats::default();
    }
    let bands = bands(mesh, places);
    let b = band_weights(mesh, &bands);
    if b.iter().all(|&(w, _)| w <= 0.0) {
        return ReliefStats::default();
    }
    let n0 = base_normals(mesh);
    let (_, nbrs) = mesh.one_rings();
    let p0: Vec<D3> = mesh.verts.iter().map(|v| v.pos).collect();
    let (s, stats) = fair(&p0, &nbrs, &n0, &b, fairing_pairs(level));
    for (i, v) in mesh.verts.iter_mut().enumerate() {
        if b[i].0 <= 0.0 {
            continue;
        }
        v.pos = add(p0[i], scale(n0[i], s[i]));
        if v.on_midline {
            v.pos[0] = 0.0;
        }
    }
    stats
}

#[cfg(test)]
mod tests;
