//! Deterministic elastic soft-tissue membrane relaxation, spherical eyeball-drape blink solver,
//! curved dental-arch sliding, and nonlinear corrective blendshape residual solver
//! (`caelatura::elastic_face`, `aaa_sight_retopo_blendshape_plan.md` §7B–7C).
//!
//! Pure `f64` + [`crate::dmath`], zero `HashMap`/`HashSet`, zero `unsafe`:
//! 1. **Legacy 8-channel FACS PBD (`relax_facs_morphs_elastic`)**: coupled multi-phase
//!    (`u = 0.5 / 0.75 / 1.0`) symmetric Jacobi PBD with curved dental-arch & labial-teeth
//!    sliding for the legacy 41-bone skeletal + 8-morph runtime path.
//! 2. **Spherical Eyeball-Drape Blink (`eyeBlinkL/R`, `corr_blinkL_squintL/R`)**: measures the
//!    actual eyeball sphere centers & radii directly from the model's eye mesh (landmark fallback),
//!    drapes concentric eyelid loops over the globe with `>= +0.75 mm` cornea clearance across
//!    `u = 0.25, 0.5, 0.75, 1.0`, and enforces `max_edge_strain <= 45%`, `min_area >= 0.50`.
//! 3. **13 Nonlinear Elastic Corrective Residuals (`solve_blendshape_library_elastic`)**: solves
//!    the full multi-phase elastic shout (`corr_jawOpen_upperUp_lowerDown` with natural buccal
//!    cheek recruitment, `max_edge_strain <= 55%`, `min_area >= 0.42`, `0.0 mm` dental clip) plus
//!    all 12 companion facial & hand correctives, storing exact `P_elastic - P_linear` residuals.

use std::collections::{BTreeMap, BTreeSet};

use crate::dmath;
use crate::homo::caput::{eye_seat_back, HeadLandmarks};
use crate::mesh::MeshData;
use crate::morph::{CorrectiveDriver, CorrectiveTarget, MorphDelta, MorphTarget};
use crate::rig::Rig;

type D3 = [f64; 3];
type Mat3 = [[f64; 3]; 3];

/// Physiological 2-phase TMJ jaw kinematics constants in exact lockstep with
/// `specula_anim::facial::au::FaceBones::tmj_jaw_kinematics`.
pub(super) const TMJ_PHASE1_DEG: f64 = 8.0;
pub(super) const TMJ_PHASE2_SLOPE: f64 = 0.601;
pub(super) const TMJ_REF_RAW_DEG: f64 = 28.8;
pub(super) const TMJ_GLIDE_Y: f64 = -0.0062;
pub(super) const TMJ_GLIDE_Z: f64 = 0.0105;

/// Canonical `Viseme::O` runtime weights in exact lockstep with `viseme.rs`, `blendshape.rs`,
/// `au.rs`, and `facs_morphs.rs`.
pub(super) const VISEME_O_JAW_DEG: f64 = 9.985;
pub(super) const VISEME_O_JAW_OPEN: f64 = 0.441;
pub(super) const VISEME_O_JAW_FORWARD: f64 = 0.2125;
pub(super) const VISEME_O_FUNNEL: f64 = 0.85;
pub(super) const VISEME_O_PUCKER: f64 = 0.45;

#[derive(Clone, Copy)]
pub(super) struct Affine3 { pub(super) cols: Mat3, pub(super) t: D3 }

impl Affine3 {
    pub(super) const ID: Self = Self { cols: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], t: [0.0; 3] };
    pub(super) fn apply(&self, p: D3) -> D3 { add3(mul_m3(self.cols, p), self.t) }
    /// Inverts the 3×3 linear part `M` of this blended LBS skinning affine (`M^{-1} * v`),
    /// returning `None` if `|det(M)| <= 1e-6`. Used to un-skin posed-space deltas back into
    /// pre-skinning rest space (`morph_eval.spesh` runs before `BONE_JAW` LBS).
    #[allow(dead_code)]
    pub(super) fn invert_vec(&self, v: D3) -> Option<D3> {
        let m = self.cols;
        let (r0, r1, r2) = (cross3(m[1], m[2]), cross3(m[2], m[0]), cross3(m[0], m[1]));
        let det = dot3(m[0], r0);
        if !det.is_finite() || det.abs() <= 1e-6 {
            return None;
        }
        let inv = 1.0 / det;
        let im = [
            [r0[0] * inv, r1[0] * inv, r2[0] * inv],
            [r0[1] * inv, r1[1] * inv, r2[1] * inv],
            [r0[2] * inv, r1[2] * inv, r2[2] * inv],
        ];
        Some(mul_m3(im, v))
    }
    fn compose(&self, b: &Self) -> Self {
        Self { cols: [mul_m3(self.cols, b.cols[0]), mul_m3(self.cols, b.cols[1]), mul_m3(self.cols, b.cols[2])], t: self.apply(b.t) }
    }
    /// Matches `specula_anim::math::qeuler` XYZ intrinsic (`Rz * Ry * Rx`) convention.
    fn from_trs(t: D3, rot_deg: D3, sc: D3) -> Self {
        let ((sx, cx), (sy, cy), (sz, cz)) =
            (dmath::sin_cos_deg(rot_deg[0]), dmath::sin_cos_deg(rot_deg[1]), dmath::sin_cos_deg(rot_deg[2]));
        let (r00, r01, r02) = (cz * cy, cz * sy * sx - sz * cx, cz * sy * cx + sz * sx);
        let (r10, r11, r12) = (sz * cy, sz * sy * sx + cz * cx, sz * sy * cx - cz * sx);
        let (r20, r21, r22) = (-sy, cy * sx, cy * cx);
        Self { cols: [[r00 * sc[0], r10 * sc[0], r20 * sc[0]], [r01 * sc[1], r11 * sc[1], r21 * sc[1]], [r02 * sc[2], r12 * sc[2], r22 * sc[2]]], t }
    }
    fn inv_rigid(&self) -> Self {
        let c = self.cols;
        let ic = [[c[0][0], c[1][0], c[2][0]], [c[0][1], c[1][1], c[2][1]], [c[0][2], c[1][2], c[2][2]]];
        Self { cols: ic, t: scale3(mul_m3(ic, self.t), -1.0) }
    }
}

#[inline] fn add3(a: D3, b: D3) -> D3 { [a[0] + b[0], a[1] + b[1], a[2] + b[2]] }
#[inline] fn sub3(a: D3, b: D3) -> D3 { [a[0] - b[0], a[1] - b[1], a[2] - b[2]] }
#[inline] fn scale3(a: D3, s: f64) -> D3 { [a[0] * s, a[1] * s, a[2] * s] }
#[inline] fn dot3(a: D3, b: D3) -> f64 { a[0] * b[0] + a[1] * b[1] + a[2] * b[2] }
#[inline] fn cross3(a: D3, b: D3) -> D3 { [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]] }
#[inline] fn norm3(a: D3) -> f64 { dot3(a, a).sqrt() }
#[inline] fn unit3(a: D3) -> D3 { let l = norm3(a); if l > 1e-12 { scale3(a, 1.0 / l) } else { [0.0; 3] } }
#[inline] fn ss(e0: f64, e1: f64, x: f64) -> f64 { let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) }
#[inline] fn ss5(e0: f64, e1: f64, x: f64) -> f64 { let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0); t * t * t * (t * (t * 6.0 - 15.0) + 10.0) }
#[allow(dead_code)]
#[inline] fn smax(a: f64, b: f64, k: f64) -> f64 {
    let h = (0.5 + 0.5 * (b - a) / k.max(1e-6)).clamp(0.0, 1.0);
    a + (b - a) * h + k * h * (1.0 - h) * 0.5
}
#[inline] fn gauss2(x: f64, y: f64, cx: f64, cy: f64, sx: f64, sy: f64) -> f64 {
    let tx = (x - cx) / sx.max(1e-6);
    let ty = (y - cy) / sy.max(1e-6);
    let q = -0.5 * (tx * tx + ty * ty);
    if q < -18.0 { 0.0 } else { dmath::exp_f64(q) }
}
#[inline] fn mul_m3(m: Mat3, v: D3) -> D3 {
    [m[0][0] * v[0] + m[1][0] * v[1] + m[2][0] * v[2], m[0][1] * v[0] + m[1][1] * v[1] + m[2][1] * v[2], m[0][2] * v[0] + m[1][2] * v[1] + m[2][2] * v[2]]
}
fn inv_m3(m: Mat3) -> Mat3 {
    let (r0, r1, r2) = (cross3(m[1], m[2]), cross3(m[2], m[0]), cross3(m[0], m[1]));
    let det = dot3(m[0], r0);
    if det.abs() < 1e-6 { return Affine3::ID.cols; }
    let inv = 1.0 / det;
    [[r0[0] * inv, r1[0] * inv, r2[0] * inv], [r0[1] * inv, r1[1] * inv, r2[1] * inv], [r0[2] * inv, r1[2] * inv, r2[2] * inv]]
}

#[derive(Clone, Copy)]
struct DentalArch { rx: f64, rz: f64, z_center: f64, y_lo: f64, y_hi: f64 }

impl DentalArch {
    fn ellipse_r(&self, p: D3) -> f64 {
        let (ux, uz) = (p[0] / self.rx.max(0.010), (p[2] - self.z_center).max(0.0) / self.rz.max(0.010));
        (ux * ux + uz * uz).sqrt()
    }
    fn slide_out(&self, p: D3, margin: f64) -> D3 {
        let yp = 0.0040;
        if p[1] < self.y_lo - yp || p[1] > self.y_hi + yp || p[2] < self.z_center - 0.002 { return p; }
        let w = ss(self.y_lo - yp, self.y_lo + 0.001, p[1]) * (1.0 - ss(self.y_hi - 0.001, self.y_hi + yp, p[1]))
            * ss(self.z_center - 0.002, self.z_center + 0.005, p[2]);
        if w <= 1e-4 { return p; }
        let (rx, rz) = ((self.rx + margin).max(0.010), (self.rz + margin).max(0.010));
        let (ux, uz) = (p[0] / rx, (p[2] - self.z_center).max(0.0) / rz);
        let r = (ux * ux + uz * uz).sqrt();
        if r >= 1.0 || r < 1e-6 { return p; }
        let (gx, gz) = (ux / rx, uz / rz);
        let gl = (gx * gx + gz * gz).sqrt().max(1e-9);
        let push = ((1.0 - r) * (rx * rz / (rx * uz * uz + rz * ux * ux).max(1e-6)).min(rx.max(rz))).min(0.006) * w;
        [p[0] + (gx / gl) * push, p[1], p[2] + (gz / gl) * push]
    }
}

fn dental_arches(lm: &HeadLandmarks) -> (DentalArch, DentalArch) {
    let stom = lm.points.get("head.mouth.stomion").copied().unwrap_or(lm.head_origin);
    let corner = lm.points.get("head.mouth.corner_l").copied().unwrap_or([0.026, stom[1], stom[2] - 0.008]);
    let fs = lm.face_scale.max(0.5);
    let (rx_up, z_up, rz_up) = ((corner[0].abs() * 0.90).clamp(0.019 * fs, 0.0275 * fs), stom[2] - 0.0025 * fs, 0.0175 * fs);
    let (rx_lo, z_lo, rz_lo) = (rx_up * 0.94, z_up - 0.0012 * fs, rz_up * 0.93);
    (
        DentalArch { rx: rx_up + 0.0008 * fs, rz: rz_up + 0.0008 * fs, z_center: z_up - rz_up, y_lo: stom[1] - 0.0042 * fs, y_hi: stom[1] + 0.0078 * fs },
        DentalArch { rx: rx_lo + 0.0008 * fs, rz: rz_lo + 0.0008 * fs, z_center: z_lo - rz_lo, y_lo: stom[1] - 0.0090 * fs, y_hi: stom[1] + 0.0042 * fs },
    )
}

/// Measures exact Left (`+X`) and Right (`-X`) eyeball sphere `(center, radius)` directly from
/// the mesh's eye parts (filtering to the polar eyeball globe UVs `v < 0.85 || v > 0.99` so
/// Phase 9A lacrimal caruncles `v ∈ [0.87, 0.90]` and tear menisci `v ∈ [0.96, 0.98]` never
/// bias the fitted globe radius), falling back cleanly to `head.eye_l.pupil` + `eye_seat_back`.
pub(super) fn measure_eyeball_spheres(mesh: &MeshData, lm: &HeadLandmarks) -> ([D3; 2], [f64; 2]) {
    let nv = mesh.positions.len();
    let has_uvs = mesh.uvs.len() == nv;
    let mut pts_l: Vec<D3> = Vec::new();
    let mut pts_r: Vec<D3> = Vec::new();
    let mut seen = vec![false; nv];
    for part in &mesh.parts {
        let m = part.material.to_ascii_lowercase();
        if !m.contains("eye") { continue; }
        let s0 = part.first_index as usize;
        let e0 = (s0 + part.index_count as usize).min(mesh.indices.len());
        for &vi in &mesh.indices[s0..e0] {
            let i = vi as usize;
            if i < nv && !seen[i] {
                seen[i] = true;
                if has_uvs {
                    let v = mesh.uvs[i][1];
                    if (0.85..=0.99).contains(&v) { continue; }
                }
                let p = mesh.positions[i].map(f64::from);
                if p[0] >= 0.0 { pts_l.push(p); } else { pts_r.push(p); }
            }
        }
    }
    let fit = |pts: &[D3]| -> Option<(D3, f64)> {
        if pts.len() < 16 { return None; }
        let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for &p in pts {
            for k in 0..3 { lo[k] = lo[k].min(p[k]); hi[k] = hi[k].max(p[k]); }
        }
        // Recover the exact unperturbed scleral sphere center from equatorial X/Y spans and the
        // antipodal posterior pole `lo[2]`: anterior `+Z` corneal dome bulge (`+0.88..1.02 mm`
        // within 26° of +Z) shifts `hi[2]` forward and would bias `0.5 * (lo[2] + hi[2])` by
        // `+0.45..0.51 mm`, opening eyelid blink clearance gaps and wink cone leaks.
        let r_xy = 0.25 * ((hi[0] - lo[0]) + (hi[1] - lo[1]));
        let c = [0.5 * (lo[0] + hi[0]), 0.5 * (lo[1] + hi[1]), lo[2] + r_xy];
        let mut rads: Vec<f64> = pts
            .iter()
            .filter(|p| p[2] <= c[2] + 0.35 * r_xy)
            .map(|&p| norm3(sub3(p, c)))
            .collect();
        if rads.len() < 8 {
            rads = pts.iter().map(|&p| norm3(sub3(p, c))).collect();
        }
        rads.sort_by(|a, b| a.total_cmp(b));
        // Median scleral radius recovers the exact polar globe radius unaffected by the cornea dome.
        let r = rads[rads.len() / 2];
        if r > 0.004 && r < 0.035 { Some((c, r)) } else { None }
    };
    if let Some((cl, rl)) = fit(&pts_l) {
        let (cr, rr) = fit(&pts_r).unwrap_or(([-cl[0], cl[1], cl[2]], rl));
        return ([cl, cr], [rl, rr]);
    }
    let fs = lm.face_scale.max(0.5);
    let r = lm.eye_radius.max(0.008 * fs);
    let seat = eye_seat_back(fs);
    let ei = lm.points.get("head.eye_l.inner").copied().unwrap_or([0.016 * fs, lm.head_origin[1], 0.08 * fs]);
    let eo = lm.points.get("head.eye_l.outer").copied().unwrap_or([0.044 * fs, lm.head_origin[1], 0.072 * fs]);
    let eu = lm.points.get("head.eye_l.upper").copied().unwrap_or([0.030 * fs, ei[1] + 0.005 * fs, ei[2] + 0.004 * fs]);
    let el = lm.points.get("head.eye_l.lower").copied().unwrap_or([0.030 * fs, ei[1] - 0.005 * fs, ei[2] + 0.003 * fs]);
    let pupil_l = lm.points.get("head.eye_l.pupil").copied()
        .unwrap_or([0.5 * (ei[0] + eo[0]), 0.5 * (eu[1] + el[1]), 0.5 * (eu[2] + el[2])]);
    let cl = [pupil_l[0], pupil_l[1], pupil_l[2] - r - seat];
    ([cl, [-cl[0], cl[1], cl[2]]], [r, r])
}

pub(super) fn vert_skin_affine(mesh: &MeshData, skin_mats: &[Affine3], vi: usize) -> Affine3 {
    let (mut cols, mut t, mut wsum) = ([[0.0; 3]; 3], [0.0; 3], 0.0);
    for k in 0..4 {
        let (w, bi) = (f64::from(mesh.weights[vi][k]) / 255.0, mesh.joints[vi][k] as usize);
        if w > 0.0 && bi < skin_mats.len() {
            let m = &skin_mats[bi];
            for c in 0..3 { for r in 0..3 { cols[c][r] += m.cols[c][r] * w; } }
            for r in 0..3 { t[r] += m.t[r] * w; }
            wsum += w;
        }
    }
    if wsum <= 1e-6 { return Affine3::ID; }
    let inv = 1.0 / wsum;
    for col in &mut cols { for v in col { *v *= inv; } }
    for v in &mut t { *v *= inv; }
    Affine3 { cols, t }
}

type LabialTri = dental_barrier::LabialTri;

fn closest_pt_tri_d(p: D3, a: D3, b: D3, c: D3) -> (f64, D3) {
    let d2 = |q: D3| { let d = sub3(p, q); dot3(d, d) };
    let (ab, ac, ap) = (sub3(b, a), sub3(c, a), sub3(p, a));
    let (d1, d2a) = (dot3(ab, ap), dot3(ac, ap));
    if d1 <= 0.0 && d2a <= 0.0 { return (dot3(ap, ap), a); }
    let bp = sub3(p, b);
    let (d3, d4) = (dot3(ab, bp), dot3(ac, bp));
    if d3 >= 0.0 && d4 <= d3 { return (dot3(bp, bp), b); }
    let vc = d1 * d4 - d3 * d2a;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let q = add3(a, scale3(ab, d1 / (d1 - d3).max(1e-20)));
        return (d2(q), q);
    }
    let cp = sub3(p, c);
    let (d5, d6) = (dot3(ab, cp), dot3(ac, cp));
    if d6 >= 0.0 && d5 <= d6 { return (dot3(cp, cp), c); }
    let vb = d5 * d2a - d1 * d6;
    if vb <= 0.0 && d2a >= 0.0 && d6 <= 0.0 {
        let q = add3(a, scale3(ac, d2a / (d2a - d6).max(1e-20)));
        return (d2(q), q);
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let q = add3(b, scale3(sub3(c, b), (d4 - d3) / ((d4 - d3) + (d5 - d6)).max(1e-20)));
        return (d2(q), q);
    }
    let inv = 1.0 / (va + vb + vc).max(1e-20);
    let q = add3(a, add3(scale3(ab, vb * inv), scale3(ac, vc * inv)));
    (d2(q), q)
}

/// Collects posed anterior & buccal tooth triangles `(verts, face_normal, centroid)` via `dental_barrier`.
fn collect_posed_labial_teeth(mesh: &MeshData, skin_mats: Option<&[Affine3]>) -> (Vec<LabialTri>, D3, D3) {
    dental_barrier::collect_posed_labial_teeth_ext(mesh, skin_mats, None, 1.0, 0.0)
}

fn shout_morph_weights(u: f64) -> [f64; 8] {
    [0.0, (0.96 * u).clamp(0.0, 1.0), (0.25 * u).clamp(0.0, 1.0), (0.306 * u).clamp(0.0, 1.0),
     (0.30 * u).clamp(0.0, 1.0), (1.19 * u).clamp(0.0, 1.0), 0.0, (1.40 * u).clamp(0.0, 1.0)]
}

/// Computes `BONE_JAW`-only TMJ skinning matrices matching `specula_anim::facial::FaceBones::push_jaw_tmj`
/// 1-to-1 (all other bones at identity; `lip_lo`, `chin`, and `tongue` inherit `jaw`'s transform
/// automatically because they are children of `jaw` in `rig.bones`).
pub(super) fn build_jaw_only_skin_mats(rig: &Rig, raw_deg: f64) -> Vec<Affine3> {
    let m = rig.bones.iter().find(|b| b.name == "head")
        .map_or(1.0, |h| (norm3(sub3(h.tail.map(f64::from), h.head.map(f64::from))) / 0.140).clamp(0.25, 4.0));
    let t = (raw_deg / TMJ_REF_RAW_DEG).clamp(-0.2, 1.5);
    let hinge = if raw_deg > TMJ_PHASE1_DEG {
        TMJ_PHASE1_DEG + (raw_deg - TMJ_PHASE1_DEG) * TMJ_PHASE2_SLOPE
    } else {
        raw_deg
    };
    let jaw_mov = [0.0, TMJ_GLIDE_Y * m * t, TMJ_GLIDE_Z * m * t];
    let jaw_rot = [hinge, 0.0, 0.0];

    let nb = rig.bones.len();
    let (mut bind_w, mut posed_w) = (vec![Affine3::ID; nb], vec![Affine3::ID; nb]);
    for (i, b) in rig.bones.iter().enumerate() {
        let hp = b.head.map(f64::from);
        let lt = match b.parent { Some(p) if p < i => sub3(hp, rig.bones[p].head.map(f64::from)), _ => hp };
        let (dm, dr) = if b.name == "jaw" { (jaw_mov, jaw_rot) } else { ([0.0; 3], [0.0; 3]) };
        let bl = Affine3 { cols: Affine3::ID.cols, t: lt };
        let pl = Affine3::from_trs(add3(lt, dm), dr, [1.0; 3]);
        bind_w[i] = match b.parent { Some(p) if p < i => bind_w[p].compose(&bl), _ => bl };
        posed_w[i] = match b.parent { Some(p) if p < i => posed_w[p].compose(&pl), _ => pl };
    }
    (0..nb).map(|i| posed_w[i].compose(&bind_w[i].inv_rigid())).collect()
}

/// Applies `BONE_JAW`-only TMJ skinning in place to `positions` (matching `FaceBones::solve_hybrid`
/// and `facial_deform::remap_facial_skin_to_head` for unit-test verification).
#[cfg(test)]
pub(super) fn apply_jaw_skin_to_positions(mesh: &MeshData, rig: &Rig, raw_deg: f64, positions: &mut [[f32; 3]]) {
    let nv = positions.len();
    if mesh.joints.len() != nv || mesh.weights.len() != nv || rig.bones.is_empty() { return; }
    let mats = build_jaw_only_skin_mats(rig, raw_deg);
    for (vi, p) in positions.iter_mut().enumerate() {
        let q = vert_skin_affine(mesh, &mats, vi).apply(p.map(f64::from));
        *p = q.map(|v| v as f32);
    }
}

/// Applies the exact GPU vertex-shader cofactor normal skinning (`cof(M) * n / det(M)`,
/// matching `mesh_vert.spesh:68-70`) for `jaw`-only rotation `raw_deg`.
#[cfg(test)]
pub(super) fn apply_jaw_skin_to_normals(mesh: &MeshData, rig: &Rig, raw_deg: f64, normals: &mut [[f32; 3]]) {
    let nv = normals.len();
    if mesh.joints.len() != nv || mesh.weights.len() != nv || rig.bones.is_empty() { return; }
    let mats = build_jaw_only_skin_mats(rig, raw_deg);
    for (vi, n) in normals.iter_mut().enumerate() {
        let m = vert_skin_affine(mesh, &mats, vi).cols;
        let cof = [cross3(m[1], m[2]), cross3(m[2], m[0]), cross3(m[0], m[1])];
        let det = dot3(m[0], cof[0]);
        let nv_d = mul_m3(cof, n.map(f64::from));
        let u = unit3(if det.abs() > 1e-12 { scale3(nv_d, 1.0 / det) } else { nv_d });
        if norm3(u) > 0.5 { *n = u.map(|v| v as f32); }
    }
}


mod corr_pairs;
mod corr_shout;
mod dental_barrier;
mod eyelid_arc;
mod legacy;
mod pbd;
mod viseme_trumpet;
mod wave3;

#[cfg(test)]
#[allow(unused_imports)]
pub(super) use eyelid_arc::apply_eyelid_skin_to_positions;
pub(super) use legacy::relax_facs_morphs_elastic;
#[allow(unused_imports)]
use legacy::{compute_smooth_normals, labial_teeth_push};
use pbd::{HeadElasticCtx, LocalPbdCfg, RoiMesh};
use wave3::*;

#[derive(Clone, Copy)]
struct RoiRef<'a, T>(&'a [T]);
impl<'a, T> std::ops::Deref for RoiRef<'a, T> {
    type Target = [T];
    #[inline] fn deref(&self) -> &[T] { self.0 }
}
impl<'a, T> IntoIterator for &RoiRef<'a, T> {
    type Item = &'a T;
    type IntoIter = std::slice::Iter<'a, T>;
    #[inline] fn into_iter(self) -> Self::IntoIter { self.0.iter() }
}

/// Runs elastic spherical eyeball-drape blink relaxation, `BONE_JAW`-skinned jaw/perioral
/// dental-arch sliding, and computes all 13 nonlinear corrective combination residual targets
/// (`CORRECTIVE_SHAPE_NAMES`) on the 60-target atomic array.
pub(super) fn solve_blendshape_library_elastic(
    mesh: &MeshData,
    lm: &HeadLandmarks,
    rig: Option<&Rig>,
    is_skin_v: &[bool],
    atomic: &mut [MorphTarget],
) -> Vec<CorrectiveTarget> {
    use crate::morph::ATOMIC_SHAPE_COUNT;
    if atomic.len() < ATOMIC_SHAPE_COUNT {
        return Vec::new();
    }
    let Some(ctx_owned) = HeadElasticCtx::build(mesh, lm, rig, is_skin_v) else {
        return empty_correctives();
    };
    let ctx = &ctx_owned;
    let nv = ctx.nv;
    let s = ctx.s;

    // Helper: unpack one atomic shape into dense `D3` buffers.
    let unpack = |mt: &MorphTarget| -> (Vec<D3>, Vec<D3>) {
        let (mut d, mut n) = (vec![[0.0; 3]; nv], vec![[0.0; 3]; nv]);
        for md in &mt.deltas {
            let vi = md.vert as usize;
            if vi < nv && ctx.in_head[vi] {
                d[vi] = md.dpos.map(f64::from);
                n[vi] = md.dnrm.map(f64::from);
            }
        }
        (d, n)
    };

    // Named indices (`BROW_DOWN_L..THUMB_WEB_R`) are imported from `wave3::*`.
    // Precompute compact local ROIs once (`+0.85 mm` extra spherical cornea clearance -> 0.00 mm pen!).
    let eye_c_l = ctx.eye_centers[0];
    let eye_r_l = ctx.eye_radii[0];
    let eye_clear_r = eye_r_l + 0.00165 * s;
    let eu_l = ctx.lm.points.get("head.eye_l.upper").copied().unwrap_or([eye_c_l[0], eye_c_l[1] + 0.005 * s, eye_c_l[2] + eye_r_l]);
    let el_l = ctx.lm.points.get("head.eye_l.lower").copied().unwrap_or([eye_c_l[0], eye_c_l[1] - 0.005 * s, eye_c_l[2] + eye_r_l]);
    let RoiMesh { verts: roi_eye_l_v, edges: roi_eye_l_e, tris: roi_eye_l_t } = ctx.build_roi(|vi| {
        let p = ctx.rest[vi];
        p[0] > 1e-4 && norm3(sub3(p, eye_c_l)) < 0.072 * s && p[2] > eye_c_l[2] - 0.042 * s
    });
    let RoiMesh { verts: roi_brow_l_v, edges: roi_brow_l_e, tris: roi_brow_l_t } = ctx.build_roi(|vi| {
        let p = ctx.rest[vi];
        p[0] > -0.018 * s && p[0] < 0.068 * s && p[1] >= ctx.stom[1] + 0.012 * s && p[2] > eye_c_l[2] - 0.038 * s
    });
    let RoiMesh { verts: roi_forehead_v, edges: roi_forehead_e, tris: roi_forehead_t } = ctx.build_roi(|vi| {
        let p = ctx.rest[vi];
        p[1] >= eye_c_l[1] - 0.025 * s && p[2] > eye_c_l[2] - 0.045 * s
    });
    let RoiMesh { verts: roi_nose_v, edges: roi_nose_e, tris: roi_nose_t } = ctx.build_roi(|vi| {
        let p = ctx.rest[vi];
        p[0].abs() < 0.052 * s && p[1] >= ctx.stom[1] - 0.010 * s && p[1] <= eye_c_l[1] + 0.028 * s && p[2] > eye_c_l[2] - 0.025 * s
    });
    let RoiMesh { verts: roi_nose_l_v, edges: roi_nose_l_e, tris: roi_nose_l_t } = ctx.build_roi(|vi| {
        let p = ctx.rest[vi];
        p[0] > 1e-4 && p[0] < 0.052 * s && p[1] >= ctx.stom[1] - 0.010 * s && p[1] <= eye_c_l[1] + 0.028 * s && p[2] > eye_c_l[2] - 0.025 * s
    });
    let RoiMesh { verts: roi_mouth_v, edges: roi_mouth_e, tris: roi_mouth_t } = ctx.build_roi(|vi| {
        let p = ctx.rest[vi];
        p[1] <= el_l[1] - 0.004 * s && p[2] >= ctx.stom[2] - 0.115 * s
    });
    let RoiMesh { verts: roi_mouth_l_v, edges: roi_mouth_l_e, tris: roi_mouth_l_t } = ctx.build_roi(|vi| {
        let p = ctx.rest[vi];
        p[0] > 1e-4 && p[1] <= el_l[1] - 0.004 * s && p[2] >= ctx.stom[2] - 0.115 * s
    });
    let (roi_eye_l_v, roi_eye_l_e, roi_eye_l_t) = (RoiRef(&roi_eye_l_v), RoiRef(&roi_eye_l_e), RoiRef(&roi_eye_l_t));
    let (roi_brow_l_v, roi_brow_l_e, roi_brow_l_t) = (RoiRef(&roi_brow_l_v), RoiRef(&roi_brow_l_e), RoiRef(&roi_brow_l_t));
    let (roi_forehead_v, roi_forehead_e, roi_forehead_t) = (RoiRef(&roi_forehead_v), RoiRef(&roi_forehead_e), RoiRef(&roi_forehead_t));
    let (roi_nose_v, roi_nose_e, roi_nose_t) = (RoiRef(&roi_nose_v), RoiRef(&roi_nose_e), RoiRef(&roi_nose_t));
    let (roi_nose_l_v, roi_nose_l_e, roi_nose_l_t) = (RoiRef(&roi_nose_l_v), RoiRef(&roi_nose_l_e), RoiRef(&roi_nose_l_t));
    let (roi_mouth_v, roi_mouth_e, roi_mouth_t) = (RoiRef(&roi_mouth_v), RoiRef(&roi_mouth_e), RoiRef(&roi_mouth_t));
    let (roi_mouth_l_v, roi_mouth_l_e, roi_mouth_l_t) = (RoiRef(&roi_mouth_l_v), RoiRef(&roi_mouth_l_e), RoiRef(&roi_mouth_l_t));

    // Wave 1 (`build_pool::parallel_map_indexed` over immutable `&ctx` and `&*atomic`, merged back
    // in deterministic index order — 100% bit-identical across all thread budgets and WASM!).
    let (d_blink_l, n_blink_l) = {
        type EyeSpec = (usize, usize, f64, f64, f64, usize);
        type PairedSpec = (usize, usize, bool, f64, f64, f64, usize);
        type CenterSpec = (usize, f64, f64, f64, usize, Option<f64>, f64);
        let atomic_ro: &[MorphTarget] = &*atomic;
        let unpack_ref = &unpack;
        let eye_specs: &[EyeSpec] = &[
            (EYE_SQUINT_L, EYE_SQUINT_R, 1.18, 0.82, 0.72, 52usize),
            (EYE_WIDE_L, EYE_WIDE_R, 1.22, 0.78, 0.66, 40),
            (EYE_LOOK_UP_L, EYE_LOOK_UP_R, 1.26, 0.75, 0.60, 24),
            (EYE_LOOK_DOWN_L, EYE_LOOK_DOWN_R, 1.26, 0.75, 0.60, 24),
            (CHEEK_SQUINT_L, CHEEK_SQUINT_R, 1.18, 0.82, 0.72, 52),
        ];
        let paired_specs: &[PairedSpec] = &[
            (MOUTH_UPPER_UP_L, MOUTH_UPPER_UP_R, false, 1.20, 0.80, 0.64, 52usize),
            (MOUTH_LOWER_DOWN_L, MOUTH_LOWER_DOWN_R, false, 1.20, 0.80, 0.64, 48),
            (MOUTH_SMILE_L, MOUTH_SMILE_R, true, 1.22, 0.78, 0.64, 64),
            (MOUTH_STRETCH_L, MOUTH_STRETCH_R, true, 1.20, 0.80, 0.64, 48),
            (MOUTH_FROWN_L, MOUTH_FROWN_R, true, 1.20, 0.80, 0.66, 40),
            (MOUTH_DIMPLE_L, MOUTH_DIMPLE_R, true, 1.20, 0.80, 0.66, 40),
            (JAW_LEFT, JAW_RIGHT, false, 1.20, 0.80, 0.66, 28),
            (NECK_PLATYSMA_L, NECK_PLATYSMA_R, true, 1.18, 0.82, 0.66, 24),
        ];
        let center_specs: &[CenterSpec] = &[
            (MOUTH_PUCKER, 1.24, 0.76, 0.62, 76usize, Some(0.00085 * s), dental_barrier::PUCKER_JAW_FWD_WEIGHT),
            (MOUTH_FUNNEL, 1.24, 0.76, 0.62, 64, Some(0.00085 * s), dental_barrier::FUNNEL_JAW_FWD_WEIGHT),
            (MOUTH_CLOSE, 1.20, 0.80, 0.66, 32, None, 0.0),
            (MOUTH_SHRUG_LOWER, 1.18, 0.82, 0.66, 32, None, 0.0),
            (MOUTH_SHRUG_UPPER, 1.18, 0.82, 0.66, 32, None, 0.0),
            (MOUTH_UPPER_LIP_TIGHTEN, 1.18, 0.82, 0.66, 32, None, 0.0),
            (CHIN_RAISE, 1.18, 0.82, 0.66, 32, None, 0.0),
            (JAW_FORWARD, 1.20, 0.80, 0.66, 28, None, 0.0),
        ];

        let wave1_out = crate::build_pool::parallel_map_indexed(&[(); 27], |task_idx, ()| match task_idx {
            // 1. Spherical-Bone Eyelid Blink (`eyeBlinkL` -> mirrored to `eyeBlinkR`, `DISC-A8`).
            0 => {
                let (d_seed, _) = unpack_ref(&atomic_ro[EYE_BLINK_L]);
                let (pair, dl, dr) = eyelid_arc::solve_spherical_eye_blink(
                    ctx,
                    rig,
                    &roi_eye_l_v,
                    &roi_eye_l_e,
                    &roi_eye_l_t,
                    &d_seed,
                );
                (Some(pair), vec![(EYE_BLINK_L, dl), (EYE_BLINK_R, dr)])
            }
            // 1b. Eyeball-safe GS-XPBD relaxation on eyeSquint, eyeWide, eyeLookUp/Down, cheekSquint
            1..=5 => {
                let (l_idx, r_idx, max_s, min_c, min_a, gs_n) = eye_specs[task_idx - 1];
                let (mut dl, _) = unpack_ref(&atomic_ro[l_idx]);
                ctx.diffuse_head(&mut dl, 1, 1);
                ctx.relax_field(
                    &roi_eye_l_v,
                    &roi_eye_l_e,
                    &roi_eye_l_t,
                    None,
                    None,
                    &mut dl,
                    &LocalPbdCfg {
                        max_stretch: max_s,
                        min_comp: min_c,
                        min_area: min_a,
                        omega: 1.25,
                        iters: 14,
                        gs_sweeps: gs_n,
                        side_mode: 1,
                        eyeball: Some((eye_c_l, eye_clear_r, false)),
                        dental_margin: None,
                        dental_jaw_fwd: 0.0,
                        mid_phases: &[],
                    },
                );
                let nl = ctx.normal_delta(&dl, false);
                let (dr, nr) = ctx.mirror_lr(&dl, &nl);
                (None, vec![(l_idx, ctx.pack_sparse(&dl, &nl, 1)), (r_idx, ctx.pack_sparse(&dr, &nr, -1))])
            }
            // 1c-a. `browDownL/R` + bilateral glabella polish
            6 => {
                let (mut d_bd_l, _) = unpack_ref(&atomic_ro[BROW_DOWN_L]);
                ctx.diffuse_head(&mut d_bd_l, 2, 2);
                ctx.relax_field(
                    &roi_brow_l_v,
                    &roi_brow_l_e,
                    &roi_brow_l_t,
                    None,
                    None,
                    &mut d_bd_l,
                    &LocalPbdCfg {
                        max_stretch: 1.18,
                        min_comp: 0.82,
                        min_area: 0.66,
                        omega: 1.25,
                        iters: 12,
                        gs_sweeps: 36,
                        side_mode: 2,
                        eyeball: Some((eye_c_l, eye_clear_r, false)),
                        dental_margin: None,
                        dental_jaw_fwd: 0.0,
                        mid_phases: &[],
                    },
                );
                for &vi in &roi_brow_l_v {
                    let p = ctx.rest[vi];
                    if p[0] > 0.0036 && p[1] <= eu_l[1] + 0.006 * s {
                        let q_ok = ctx.push_out_of_eye(vi, add3(p, d_bd_l[vi]), eye_c_l, eye_clear_r, false);
                        d_bd_l[vi] = sub3(q_ok, p);
                    }
                }
                ctx.relax_field(
                    &roi_brow_l_v,
                    &roi_brow_l_e,
                    &roi_brow_l_t,
                    None,
                    None,
                    &mut d_bd_l,
                    &LocalPbdCfg {
                        max_stretch: 1.18,
                        min_comp: 0.82,
                        min_area: 0.76,
                        omega: 1.25,
                        iters: 0,
                        gs_sweeps: 32,
                        side_mode: 2,
                        eyeball: Some((eye_c_l, eye_clear_r, false)),
                        dental_margin: None,
                        dental_jaw_fwd: 0.0,
                        mid_phases: &[],
                    },
                );
                let n_bd_l = ctx.normal_delta(&d_bd_l, false);
                let (d_bd_r_pre, _) = ctx.mirror_lr(&d_bd_l, &n_bd_l);
                {
                    let mut d_bd_both = vec![[0.0; 3]; nv];
                    for &vi in &roi_forehead_v {
                        d_bd_both[vi] = scale3(add3(d_bd_l[vi], d_bd_r_pre[vi]), 0.96);
                    }
                    let d_bd_both_orig = d_bd_both.clone();
                    ctx.relax_field(
                        &roi_forehead_v,
                        &roi_forehead_e,
                        &roi_forehead_t,
                        None,
                        None,
                        &mut d_bd_both,
                        &LocalPbdCfg {
                            max_stretch: 1.28,
                            min_comp: 0.72,
                            min_area: 0.58,
                            omega: 1.25,
                            iters: 0,
                            gs_sweeps: 28,
                            side_mode: 0,
                            eyeball: None,
                            dental_margin: None,
                            dental_jaw_fwd: 0.0,
                            mid_phases: &[],
                        },
                    );
                    for &vi in &roi_forehead_v {
                        let resid = sub3(d_bd_both[vi], d_bd_both_orig[vi]);
                        if dot3(resid, resid) > 1e-14 {
                            d_bd_l[vi] = add3(d_bd_l[vi], scale3(resid, 0.5 / 0.96));
                        }
                    }
                }
                let n_bd_l = ctx.normal_delta(&d_bd_l, false);
                let (d_bd_r, n_bd_r) = ctx.mirror_lr(&d_bd_l, &n_bd_l);
                (None, vec![(BROW_DOWN_L, ctx.pack_sparse(&d_bd_l, &n_bd_l, 2)), (BROW_DOWN_R, ctx.pack_sparse(&d_bd_r, &n_bd_r, 2))])
            }
            // 1c-b. `browInnerUp`, `browOuterUpL/R`, `noseSneerL/R`, `nostrilFlare`
            7 => {
                let (mut d_bi, _) = unpack_ref(&atomic_ro[BROW_INNER_UP]);
                ctx.diffuse_head(&mut d_bi, 2, 0);
                ctx.relax_field(
                    &roi_forehead_v,
                    &roi_forehead_e,
                    &roi_forehead_t,
                    None,
                    None,
                    &mut d_bi,
                    &LocalPbdCfg {
                        max_stretch: 1.16,
                        min_comp: 0.84,
                        min_area: 0.68,
                        omega: 1.25,
                        iters: 12,
                        gs_sweeps: 36,
                        side_mode: 0,
                        eyeball: None,
                        dental_margin: None,
                        dental_jaw_fwd: 0.0,
                        mid_phases: &[],
                    },
                );
                let n_bi = ctx.normal_delta(&d_bi, true);
                (None, vec![(BROW_INNER_UP, ctx.pack_sparse(&d_bi, &n_bi, 0))])
            }
            8 => {
                let (mut d_bo_l, _) = unpack_ref(&atomic_ro[BROW_OUTER_UP_L]);
                ctx.diffuse_head(&mut d_bo_l, 2, 1);
                ctx.relax_field(
                    &roi_brow_l_v,
                    &roi_brow_l_e,
                    &roi_brow_l_t,
                    None,
                    None,
                    &mut d_bo_l,
                    &LocalPbdCfg {
                        max_stretch: 1.16,
                        min_comp: 0.84,
                        min_area: 0.68,
                        omega: 1.25,
                        iters: 12,
                        gs_sweeps: 36,
                        side_mode: 1,
                        eyeball: None,
                        dental_margin: None,
                        dental_jaw_fwd: 0.0,
                        mid_phases: &[],
                    },
                );
                let n_bo_l = ctx.normal_delta(&d_bo_l, false);
                let (d_bo_r, n_bo_r) = ctx.mirror_lr(&d_bo_l, &n_bo_l);
                (None, vec![(BROW_OUTER_UP_L, ctx.pack_sparse(&d_bo_l, &n_bo_l, 1)), (BROW_OUTER_UP_R, ctx.pack_sparse(&d_bo_r, &n_bo_r, -1))])
            }
            9 => {
                let (mut d_sn_l, _) = unpack_ref(&atomic_ro[NOSE_SNEER_L]);
                ctx.diffuse_head(&mut d_sn_l, 2, 1);
                ctx.relax_field(
                    &roi_nose_l_v,
                    &roi_nose_l_e,
                    &roi_nose_l_t,
                    None,
                    None,
                    &mut d_sn_l,
                    &LocalPbdCfg {
                        max_stretch: 1.13,
                        min_comp: 0.87,
                        min_area: 0.70,
                        omega: 1.25,
                        iters: 14,
                        gs_sweeps: 64,
                        side_mode: 1,
                        eyeball: None,
                        dental_margin: None,
                        dental_jaw_fwd: 0.0,
                        mid_phases: &[],
                    },
                );
                let n_sn_l = ctx.normal_delta(&d_sn_l, false);
                let (d_sn_r, n_sn_r) = ctx.mirror_lr(&d_sn_l, &n_sn_l);
                (None, vec![(NOSE_SNEER_L, ctx.pack_sparse(&d_sn_l, &n_sn_l, 1)), (NOSE_SNEER_R, ctx.pack_sparse(&d_sn_r, &n_sn_r, -1))])
            }
            10 => {
                let (mut d_nf, _) = unpack_ref(&atomic_ro[NOSTRIL_FLARE]);
                ctx.diffuse_head(&mut d_nf, 2, 0);
                ctx.relax_field(
                    &roi_nose_v,
                    &roi_nose_e,
                    &roi_nose_t,
                    None,
                    None,
                    &mut d_nf,
                    &LocalPbdCfg {
                        max_stretch: 1.14,
                        min_comp: 0.86,
                        min_area: 0.72,
                        omega: 1.25,
                        iters: 14,
                        gs_sweeps: 48,
                        side_mode: 0,
                        eyeball: None,
                        dental_margin: None,
                        dental_jaw_fwd: 0.0,
                        mid_phases: &[],
                    },
                );
                let n_nf = ctx.normal_delta(&d_nf, true);
                (None, vec![(NOSTRIL_FLARE, ctx.pack_sparse(&d_nf, &n_nf, 0))])
            }
            // 2a. Paired perioral & neck atomic shapes
            11..=18 => {
                let (l_idx, r_idx, is_strict_lat, max_s, min_c, min_a, gs_n) = paired_specs[task_idx - 11];
                let side_m = if is_strict_lat { 1 } else { 2 };
                let (mut dl, _) = unpack_ref(&atomic_ro[l_idx]);
                ctx.diffuse_head(&mut dl, 2, side_m);
                let (rv, re, rt) = if is_strict_lat {
                    (&roi_mouth_l_v, &roi_mouth_l_e, &roi_mouth_l_t)
                } else {
                    (&roi_mouth_v, &roi_mouth_e, &roi_mouth_t)
                };
                ctx.relax_field(
                    rv,
                    re,
                    rt,
                    None,
                    None,
                    &mut dl,
                    &LocalPbdCfg {
                        max_stretch: max_s,
                        min_comp: min_c,
                        min_area: min_a,
                        omega: 1.25,
                        iters: 14,
                        gs_sweeps: gs_n,
                        side_mode: side_m,
                        eyeball: None,
                        dental_margin: None,
                        dental_jaw_fwd: 0.0,
                        mid_phases: &[],
                    },
                );
                let nl = ctx.normal_delta(&dl, false);
                let (dr, nr) = ctx.mirror_lr(&dl, &nl);
                let pack_l = if is_strict_lat { 1 } else { 2 };
                let pack_r = if is_strict_lat { -1 } else { 2 };
                (None, vec![(l_idx, ctx.pack_sparse(&dl, &nl, pack_l)), (r_idx, ctx.pack_sparse(&dr, &nr, pack_r))])
            }
            // 2c-pre. Center perioral & chin atomic shapes
            _ => {
                let (c_idx, max_s, min_c, min_a, gs_n, d_marg, d_jf) = center_specs[task_idx - 19];
                let (mut dc, _) = unpack_ref(&atomic_ro[c_idx]);
                ctx.diffuse_head(&mut dc, 2, 0);
                ctx.relax_field(
                    &roi_mouth_v,
                    &roi_mouth_e,
                    &roi_mouth_t,
                    None,
                    None,
                    &mut dc,
                    &LocalPbdCfg {
                        max_stretch: max_s,
                        min_comp: min_c,
                        min_area: min_a,
                        omega: 1.25,
                        iters: 14,
                        gs_sweeps: gs_n,
                        side_mode: 0,
                        eyeball: None,
                        dental_margin: d_marg,
                        dental_jaw_fwd: d_jf,
                        mid_phases: &[],
                    },
                );
                let nc = ctx.normal_delta(&dc, true);
                (None, vec![(c_idx, ctx.pack_sparse(&dc, &nc, 0))])
            }
        });

        let mut blink_pair = None;
        for (maybe_blink, updates) in wave1_out {
            if let Some(bp) = maybe_blink {
                blink_pair = Some(bp);
            }
            for (slot, deltas) in updates {
                atomic[slot].deltas = deltas;
            }
        }
        blink_pair.expect("wave1 blink output")
    };

    let jaw_mats_wide = rig.map(|r| build_jaw_only_skin_mats(r, 28.8));
    let jaw_mats_surp = rig.map(|r| build_jaw_only_skin_mats(r, 17.73));
    let jaw_mats_smile = rig.map(|r| build_jaw_only_skin_mats(r, 18.0));
    let jaw_mats_oo = rig.map(|r| build_jaw_only_skin_mats(r, VISEME_O_JAW_DEG));
    let jaw_mats_wide_ref = jaw_mats_wide.as_deref();
    let jaw_mats_surp_ref = jaw_mats_surp.as_deref();

    // Wave 2 (4 disjoint coupled atomic refinements run concurrently via `build_pool`,
    // merged back into disjoint `atomic` slots in deterministic `0..4` index order!).
    let (d_jaw, n_jaw) = {
        let atomic_ro: &[MorphTarget] = &*atomic;
        let unpack_ref = &unpack;
        let wave2_out = crate::build_pool::parallel_map_indexed(&[(); 4], |task_idx, ()| match task_idx {
            // W2-1: Coupled `squint` + `shout` eye-zone clearance + re-polish coupled `squint`
            0 => {
                let (mut d_esq, _) = unpack_ref(&atomic_ro[EYE_SQUINT_L]);
                let (mut d_csq, _) = unpack_ref(&atomic_ro[CHEEK_SQUINT_L]);
                let mut d_comb = vec![[0.0; 3]; nv];
                for &vi in &roi_eye_l_v {
                    d_comb[vi] = add3(scale3(d_esq[vi], 1.20), scale3(d_csq[vi], 1.065));
                }
                let d_comb_orig = d_comb.clone();
                ctx.relax_field(
                    &roi_eye_l_v,
                    &roi_eye_l_e,
                    &roi_eye_l_t,
                    None,
                    None,
                    &mut d_comb,
                    &LocalPbdCfg {
                        max_stretch: 1.30,
                        min_comp: 0.72,
                        min_area: 0.60,
                        omega: 1.25,
                        iters: 0,
                        gs_sweeps: 52,
                        side_mode: 1,
                        eyeball: Some((eye_c_l, eye_clear_r, false)),
                        dental_margin: None,
                        dental_jaw_fwd: 0.0,
                        mid_phases: &[],
                    },
                );
                for &vi in &roi_eye_l_v {
                    let resid = sub3(d_comb[vi], d_comb_orig[vi]);
                    if dot3(resid, resid) > 1e-14 {
                        d_esq[vi] = add3(d_esq[vi], scale3(resid, 0.50 / 1.20));
                        d_csq[vi] = add3(d_csq[vi], scale3(resid, 0.50 / 1.065));
                    }
                }
                // Match exact f32 sparse round-trip from original sequential pack+unpack boundary
                let n_esq_mid = ctx.normal_delta(&d_esq, false);
                let esq_mt = MorphTarget { name: String::new(), deltas: ctx.pack_sparse(&d_esq, &n_esq_mid, 1) };
                let n_csq_mid = ctx.normal_delta(&d_csq, false);
                let csq_mt = MorphTarget { name: String::new(), deltas: ctx.pack_sparse(&d_csq, &n_csq_mid, 1) };

                let (d_bd_l, _) = unpack_ref(&atomic_ro[BROW_DOWN_L]);
                let (mut d_esq, _) = unpack_ref(&esq_mt);
                let (d_ewd, _) = unpack_ref(&atomic_ro[EYE_WIDE_L]);
                let (mut d_csq_p, _) = unpack_ref(&csq_mt);
                let mut d_sh_eye = vec![[0.0; 3]; nv];
                for &vi in &roi_eye_l_v {
                    let mut v = scale3(d_bd_l[vi], 0.96);
                    v = add3(v, scale3(d_esq[vi], 0.68));
                    v = add3(v, scale3(d_ewd[vi], 0.25));
                    v = add3(v, scale3(d_csq_p[vi], 0.238));
                    d_sh_eye[vi] = v;
                }
                let d_sh_orig = d_sh_eye.clone();
                ctx.relax_field(
                    &roi_eye_l_v,
                    &roi_eye_l_e,
                    &roi_eye_l_t,
                    None,
                    None,
                    &mut d_sh_eye,
                    &LocalPbdCfg {
                        max_stretch: 1.32,
                        min_comp: 0.72,
                        min_area: 0.58,
                        omega: 1.25,
                        iters: 0,
                        gs_sweeps: 28,
                        side_mode: 1,
                        eyeball: Some((eye_c_l, eye_clear_r, false)),
                        dental_margin: None,
                        dental_jaw_fwd: 0.0,
                        mid_phases: &[],
                    },
                );
                for &vi in &roi_eye_l_v {
                    let d_eye = norm3(sub3(ctx.rest[vi], eye_c_l));
                    let w_orb = 1.0 - ss(0.022 * s, 0.032 * s, d_eye);
                    if w_orb <= 1e-4 { continue; }
                    let resid = sub3(d_sh_eye[vi], d_sh_orig[vi]);
                    if dot3(resid, resid) > 1e-14 {
                        d_esq[vi] = add3(d_esq[vi], scale3(resid, w_orb / 0.68));
                    }
                }
                let mut d_sq = vec![[0.0; 3]; nv];
                for &vi in &roi_eye_l_v {
                    d_sq[vi] = add3(scale3(d_esq[vi], 1.20), scale3(d_csq_p[vi], 1.065));
                }
                let d_sq_orig = d_sq.clone();
                ctx.relax_field(
                    &roi_eye_l_v,
                    &roi_eye_l_e,
                    &roi_eye_l_t,
                    None,
                    None,
                    &mut d_sq,
                    &LocalPbdCfg {
                        max_stretch: 1.26,
                        min_comp: 0.74,
                        min_area: 0.60,
                        omega: 1.25,
                        iters: 0,
                        gs_sweeps: 40,
                        side_mode: 1,
                        eyeball: Some((eye_c_l, eye_clear_r, false)),
                        dental_margin: None,
                        dental_jaw_fwd: 0.0,
                        mid_phases: &[],
                    },
                );
                for &vi in &roi_eye_l_v {
                    let resid = sub3(d_sq[vi], d_sq_orig[vi]);
                    if dot3(resid, resid) > 1e-14 {
                        d_esq[vi] = add3(d_esq[vi], scale3(resid, 0.50 / 1.20));
                        d_csq_p[vi] = add3(d_csq_p[vi], scale3(resid, 0.50 / 1.065));
                    }
                }
                let n_esq = ctx.normal_delta(&d_esq, false);
                let (d_esq_r, n_esq_r) = ctx.mirror_lr(&d_esq, &n_esq);
                let n_csq = ctx.normal_delta(&d_csq_p, false);
                let (d_csq_r, n_csq_r) = ctx.mirror_lr(&d_csq_p, &n_csq);
                (
                    None,
                    vec![
                        (EYE_SQUINT_L, ctx.pack_sparse(&d_esq, &n_esq, 1)),
                        (EYE_SQUINT_R, ctx.pack_sparse(&d_esq_r, &n_esq_r, -1)),
                        (CHEEK_SQUINT_L, ctx.pack_sparse(&d_csq_p, &n_csq, 1)),
                        (CHEEK_SQUINT_R, ctx.pack_sparse(&d_csq_r, &n_csq_r, -1)),
                    ],
                )
            }
            // W2-2: Coupled unilateral `sneer_left` (`2a2`)
            1 => {
                let (mut d_sn_l, _) = unpack_ref(&atomic_ro[NOSE_SNEER_L]);
                let (mut d_up_l_s, _) = unpack_ref(&atomic_ro[MOUTH_UPPER_UP_L]);
                let (d_nf_s, _) = unpack_ref(&atomic_ro[NOSTRIL_FLARE]);
                let mut d_comb = vec![[0.0; 3]; nv];
                for &vi in &ctx.head_verts {
                    d_comb[vi] = add3(
                        scale3(d_sn_l[vi], 1.20),
                        add3(scale3(d_up_l_s[vi], 1.14), scale3(d_nf_s[vi], 0.31)),
                    );
                }
                let d_comb_orig = d_comb.clone();
                ctx.relax_field(
                    &roi_nose_v,
                    &roi_nose_e,
                    &roi_nose_t,
                    None,
                    None,
                    &mut d_comb,
                    &LocalPbdCfg {
                        max_stretch: 1.26,
                        min_comp: 0.78,
                        min_area: 0.66,
                        omega: 1.25,
                        iters: 0,
                        gs_sweeps: 64,
                        side_mode: 2,
                        eyeball: None,
                        dental_margin: None,
                        dental_jaw_fwd: 0.0,
                        mid_phases: &[],
                    },
                );
                for &vi in &roi_nose_v {
                    let resid = sub3(d_comb[vi], d_comb_orig[vi]);
                    if dot3(resid, resid) > 1e-14 {
                        let w_sn = ss(0.0, 0.004 * s, ctx.rest[vi][0]);
                        let f_sn = 0.60 * w_sn;
                        let f_up = 1.0 - f_sn;
                        if f_sn > 1e-6 {
                            d_sn_l[vi] = add3(d_sn_l[vi], scale3(resid, f_sn / 1.20));
                        }
                        d_up_l_s[vi] = add3(d_up_l_s[vi], scale3(resid, f_up / 1.14));
                    }
                }
                let n_sn_l = ctx.normal_delta(&d_sn_l, false);
                let (d_sn_r, n_sn_r) = ctx.mirror_lr(&d_sn_l, &n_sn_l);
                let n_up_l_s = ctx.normal_delta(&d_up_l_s, false);
                let (d_up_r_s, n_up_r_s) = ctx.mirror_lr(&d_up_l_s, &n_up_l_s);
                (
                    None,
                    vec![
                        (NOSE_SNEER_L, ctx.pack_sparse(&d_sn_l, &n_sn_l, 1)),
                        (NOSE_SNEER_R, ctx.pack_sparse(&d_sn_r, &n_sn_r, -1)),
                        (MOUTH_UPPER_UP_L, ctx.pack_sparse(&d_up_l_s, &n_up_l_s, 2)),
                        (MOUTH_UPPER_UP_R, ctx.pack_sparse(&d_up_r_s, &n_up_r_s, 2)),
                    ],
                )
            }
            // W2-3: Elastic `jawOpen` (`2b`)
            2 => {
                let (d_lo_l_pre, _) = unpack_ref(&atomic_ro[MOUTH_LOWER_DOWN_L]);
                let (d_lo_r_pre, _) = unpack_ref(&atomic_ro[MOUTH_LOWER_DOWN_R]);
                let mut lin_wide = vec![[0.0; 3]; nv];
                let mut lin_surp = vec![[0.0; 3]; nv];
                for &vi in &ctx.head_verts {
                    let lo = add3(d_lo_l_pre[vi], d_lo_r_pre[vi]);
                    lin_wide[vi] = scale3(lo, 0.475);
                    lin_surp[vi] = scale3(lo, 0.15);
                }
                let (mut d_jaw, _) = unpack_ref(&atomic_ro[JAW_OPEN]);
                ctx.diffuse_head(&mut d_jaw, 2, 0);
                if let (Some(mw), Some(ms)) = (jaw_mats_wide_ref, jaw_mats_surp_ref) {
                    ctx.joint_relax_pair(
                        &roi_mouth_v,
                        &roi_mouth_e,
                        &roi_mouth_t,
                        0.782,
                        &lin_surp,
                        ms,
                        0.00215 * s,
                        1.070,
                        &lin_wide,
                        mw,
                        0.00315 * s,
                        &[],
                        96,
                        1.42,
                        0.66,
                        true,
                        &mut d_jaw,
                    );
                    let RoiMesh { verts: roi_jaw_rim_v, edges: roi_jaw_rim_e, tris: roi_jaw_rim_t } = ctx.build_roi(|vi| {
                        let p = ctx.rest[vi];
                        p[1] > el_l[1] - 0.004 * s && p[1] <= el_l[1] + 0.0015 * s && p[2] >= ctx.stom[2] - 0.060 * s
                    });
                    ctx.joint_relax_pair(
                        &roi_jaw_rim_v,
                        &roi_jaw_rim_e,
                        &roi_jaw_rim_t,
                        0.782,
                        &lin_surp,
                        ms,
                        0.0,
                        1.070,
                        &lin_wide,
                        mw,
                        0.0,
                        &[],
                        24,
                        1.32,
                        0.70,
                        true,
                        &mut d_jaw,
                    );
                } else {
                    ctx.relax_field(
                        &roi_mouth_v,
                        &roi_mouth_e,
                        &roi_mouth_t,
                        None,
                        None,
                        &mut d_jaw,
                        &LocalPbdCfg {
                            max_stretch: 1.24,
                            min_comp: 0.76,
                            min_area: 0.60,
                            omega: 1.35,
                            iters: 36,
                            gs_sweeps: 96,
                            side_mode: 0,
                            eyeball: None,
                            dental_margin: None,
                            dental_jaw_fwd: 0.0,
                            mid_phases: &[],
                        },
                    );
                }
                let n_jaw = ctx.normal_delta(&d_jaw, true);
                let deltas = ctx.pack_sparse(&d_jaw, &n_jaw, 0);
                (Some((d_jaw, n_jaw)), vec![(JAW_OPEN, deltas)])
            }
            // W2-4: Coupled `pucker + funnel + 0.1375 * jawForward` (`DISC-A5`: 0.00 mm `"pucker"` dental clip!)
            _ => {
                let (mut d_pk, _) = unpack_ref(&atomic_ro[MOUTH_PUCKER]);
                let (mut d_fn, _) = unpack_ref(&atomic_ro[MOUTH_FUNNEL]);
                let (d_jf, _) = unpack_ref(&atomic_ro[JAW_FORWARD]);
                let mut d_jf_pucker = vec![[0.0; 3]; nv];
                let mut d_comb = vec![[0.0; 3]; nv];
                for &vi in &roi_mouth_v {
                    d_jf_pucker[vi] = scale3(d_jf[vi], dental_barrier::PUCKER_JAW_FWD_WEIGHT);
                    d_comb[vi] = add3(scale3(d_pk[vi], 0.95), scale3(d_fn[vi], 0.55));
                }
                let d_comb_orig = d_comb.clone();
                ctx.relax_field(
                    &roi_mouth_v,
                    &roi_mouth_e,
                    &roi_mouth_t,
                    Some(&d_jf_pucker),
                    None,
                    &mut d_comb,
                    &LocalPbdCfg {
                        max_stretch: 1.32,
                        min_comp: 0.71,
                        min_area: 0.55,
                        omega: 1.28,
                        iters: 0,
                        gs_sweeps: 72,
                        side_mode: 0,
                        eyeball: None,
                        dental_margin: Some(0.00085 * s),
                        dental_jaw_fwd: dental_barrier::PUCKER_JAW_FWD_WEIGHT,
                        mid_phases: &[],
                    },
                );
                for &vi in &roi_mouth_v {
                    let resid = sub3(d_comb[vi], d_comb_orig[vi]);
                    if dot3(resid, resid) > 1e-14 {
                        d_pk[vi] = add3(d_pk[vi], scale3(resid, 0.65 / 0.95));
                        d_fn[vi] = add3(d_fn[vi], scale3(resid, 0.35 / 0.55));
                    }
                }
                let n_pk = ctx.normal_delta(&d_pk, true);
                let n_fn = ctx.normal_delta(&d_fn, true);
                (None, vec![(MOUTH_PUCKER, ctx.pack_sparse(&d_pk, &n_pk, 0)), (MOUTH_FUNNEL, ctx.pack_sparse(&d_fn, &n_fn, 0))])
            }
        });

        let mut jaw_pair = None;
        for (maybe_jaw, updates) in wave2_out {
            if let Some(jp) = maybe_jaw {
                jaw_pair = Some(jp);
            }
            for (slot, deltas) in updates {
                atomic[slot].deltas = deltas;
            }
        }
        jaw_pair.expect("wave2 jaw output")
    };

    // Unpack finalized atomic buffers needed for the 13 corrective residuals.
    let (d_up_l, n_up_l) = unpack(&atomic[MOUTH_UPPER_UP_L]);
    let (d_up_r, n_up_r) = unpack(&atomic[MOUTH_UPPER_UP_R]);
    let (d_lo_l, n_lo_l) = unpack(&atomic[MOUTH_LOWER_DOWN_L]);
    let (d_lo_r, n_lo_r) = unpack(&atomic[MOUTH_LOWER_DOWN_R]);
    let (d_smile_l, n_smile_l) = unpack(&atomic[MOUTH_SMILE_L]);
    let (d_stretch_l, _) = unpack(&atomic[MOUTH_STRETCH_L]);
    let (d_stretch_r, _) = unpack(&atomic[MOUTH_STRETCH_R]);
    let (d_shrug_lo, _) = unpack(&atomic[MOUTH_SHRUG_LOWER]);
    let (d_shrug_up, _) = unpack(&atomic[MOUTH_SHRUG_UPPER]);
    let (d_tighten, _) = unpack(&atomic[MOUTH_UPPER_LIP_TIGHTEN]);
    let (d_chin, _) = unpack(&atomic[CHIN_RAISE]);
    let (d_cheek_l, n_cheek_l) = unpack(&atomic[CHEEK_SQUINT_L]);
    let (d_brow_l, n_brow_l) = unpack(&atomic[BROW_DOWN_L]);
    let (d_sneer_l, n_sneer_l) = unpack(&atomic[NOSE_SNEER_L]);
    let (d_sneer_r, _) = unpack(&atomic[NOSE_SNEER_R]);
    let (d_nostril, _) = unpack(&atomic[NOSTRIL_FLARE]);
    let (d_funnel, n_funnel) = unpack(&atomic[MOUTH_FUNNEL]);
    let (d_pucker, n_pucker) = unpack(&atomic[MOUTH_PUCKER]);
    let (d_jaw_fwd, n_jaw_fwd) = unpack(&atomic[JAW_FORWARD]);

    // Helper to compute smooth corrective normal residual `n_solved - (base_n + sum_atomic_dn)`.
    let corr_nrm_residual = |d_lin: &[D3], n_lin_sum: &[D3], d_corr: &[D3], lock_mid: bool| -> Vec<D3> {
        let mut tot = vec![[0.0; 3]; nv];
        for &vi in &ctx.head_verts { tot[vi] = add3(d_lin[vi], d_corr[vi]); }
        let n_target = ctx.normal_delta(&tot, lock_mid);
        let mut out = vec![[0.0; 3]; nv];
        for &vi in &ctx.head_verts {
            let mut dn = sub3(n_target[vi], n_lin_sum[vi]);
            let m = norm3(dn);
            if m > 0.65 { dn = scale3(dn, 0.65 / m); }
            if lock_mid && ctx.on_mid[vi] { dn[0] = 0.0; }
            out[vi] = dn;
        }
        out
    };

    // Wave 3 (parallel `std::thread::scope` over all 7 completely independent nonlinear corrective
    // groups — Shout + Viseme::O + 5 paired correctives solve simultaneously and assemble in exact
    // canonical index order `0..13`!).
    let atomic_ro: &[MorphTarget] = &*atomic;
    let unpack_ref = &unpack;
    let corr_nrm_ref = &corr_nrm_residual;
    let jaw_mats_smile_ref = jaw_mats_smile.as_deref();
    let jaw_mats_oo_ref = &jaw_mats_oo;
    let d_blink_l_ref = &d_blink_l;
    let n_blink_l_ref = &n_blink_l;
    let d_jaw_ref = &d_jaw;
    let n_jaw_ref = &n_jaw;
    let d_up_l_ref = &d_up_l;
    let n_up_l_ref = &n_up_l;
    let d_up_r_ref = &d_up_r;
    let n_up_r_ref = &n_up_r;
    let d_lo_l_ref = &d_lo_l;
    let n_lo_l_ref = &n_lo_l;
    let d_lo_r_ref = &d_lo_r;
    let n_lo_r_ref = &n_lo_r;
    let d_smile_l_ref = &d_smile_l;
    let n_smile_l_ref = &n_smile_l;
    let d_stretch_l_ref = &d_stretch_l;
    let d_stretch_r_ref = &d_stretch_r;
    let d_shrug_lo_ref = &d_shrug_lo;
    let d_shrug_up_ref = &d_shrug_up;
    let d_tighten_ref = &d_tighten;
    let d_chin_ref = &d_chin;
    let d_cheek_l_ref = &d_cheek_l;
    let n_cheek_l_ref = &n_cheek_l;
    let d_brow_l_ref = &d_brow_l;
    let n_brow_l_ref = &n_brow_l;
    let d_sneer_l_ref = &d_sneer_l;
    let n_sneer_l_ref = &n_sneer_l;
    let d_sneer_r_ref = &d_sneer_r;
    let d_nostril_ref = &d_nostril;
    let d_funnel_ref = &d_funnel;
    let n_funnel_ref = &n_funnel;
    let d_pucker_ref = &d_pucker;
    let n_pucker_ref = &n_pucker;
    let d_jaw_fwd_ref = &d_jaw_fwd;
    let n_jaw_fwd_ref = &n_jaw_fwd;

    let _ = (unpack_ref, corr_nrm_ref);
    let w3 = Wave3Inputs { ctx, rig, is_skin_v, nv, s, atomic_ro, roi_eye_l_v, roi_eye_l_e, roi_eye_l_t, roi_brow_l_v, roi_brow_l_e, roi_brow_l_t, roi_forehead_v, roi_forehead_e, roi_forehead_t, roi_mouth_v, roi_mouth_e, roi_mouth_t, roi_mouth_l_v, roi_mouth_l_e, roi_mouth_l_t, eye_c_l, eye_r_l, eye_clear_r, jaw_mats_wide_ref, jaw_mats_smile_ref, jaw_mats_oo_ref, d_blink_l_ref, n_blink_l_ref, d_jaw_ref, n_jaw_ref, d_up_l_ref, n_up_l_ref, d_up_r_ref, n_up_r_ref, d_lo_l_ref, n_lo_l_ref, d_lo_r_ref, n_lo_r_ref, d_smile_l_ref, n_smile_l_ref, d_stretch_l_ref, d_stretch_r_ref, d_shrug_lo_ref, d_shrug_up_ref, d_tighten_ref, d_chin_ref, d_cheek_l_ref, n_cheek_l_ref, d_brow_l_ref, n_brow_l_ref, d_sneer_l_ref, n_sneer_l_ref, d_sneer_r_ref, d_nostril_ref, d_funnel_ref, n_funnel_ref, d_pucker_ref, n_pucker_ref, d_jaw_fwd_ref, n_jaw_fwd_ref };
    wave3::run_wave3_parallel(&w3)
}


fn empty_correctives() -> Vec<CorrectiveTarget> {
    let spec: &[(&str, Vec<CorrectiveDriver>)] = &[
        ("corr_jawOpen_upperUp_lowerDown", vec![
            CorrectiveDriver::Single("jawOpen".into()),
            CorrectiveDriver::MeanPair("mouthUpperUpL".into(), "mouthUpperUpR".into()),
            CorrectiveDriver::MeanPair("mouthLowerDownL".into(), "mouthLowerDownR".into()),
        ]),
        ("corr_jawOpen_smileL", vec![CorrectiveDriver::Single("jawOpen".into()), CorrectiveDriver::Single("mouthSmileL".into())]),
        ("corr_jawOpen_smileR", vec![CorrectiveDriver::Single("jawOpen".into()), CorrectiveDriver::Single("mouthSmileR".into())]),
        ("corr_blinkL_squintL", vec![CorrectiveDriver::Single("eyeBlinkL".into()), CorrectiveDriver::Single("cheekSquintL".into())]),
        ("corr_blinkR_squintR", vec![CorrectiveDriver::Single("eyeBlinkR".into()), CorrectiveDriver::Single("cheekSquintR".into())]),
        ("corr_browDownL_sneerL", vec![CorrectiveDriver::Single("browDownL".into()), CorrectiveDriver::Single("noseSneerL".into())]),
        ("corr_browDownR_sneerR", vec![CorrectiveDriver::Single("browDownR".into()), CorrectiveDriver::Single("noseSneerR".into())]),
        ("corr_jawOpen_funnel", vec![CorrectiveDriver::Single("jawOpen".into()), CorrectiveDriver::Single("mouthFunnel".into())]),
        ("corr_jawOpen_pucker", vec![CorrectiveDriver::Single("jawOpen".into()), CorrectiveDriver::Single("mouthPucker".into())]),
        ("corr_smileL_cheekSquintL", vec![CorrectiveDriver::Single("mouthSmileL".into()), CorrectiveDriver::Single("cheekSquintL".into())]),
        ("corr_smileR_cheekSquintR", vec![CorrectiveDriver::Single("mouthSmileR".into()), CorrectiveDriver::Single("cheekSquintR".into())]),
        ("corr_gripL_thumbL", vec![CorrectiveDriver::Single("handGripPadL".into()), CorrectiveDriver::Single("thumbOpposeWebL".into())]),
        ("corr_gripR_thumbR", vec![CorrectiveDriver::Single("handGripPadR".into()), CorrectiveDriver::Single("thumbOpposeWebR".into())]),
    ];
    spec.iter().map(|(n, d)| CorrectiveTarget { name: (*n).into(), drivers: d.clone(), deltas: Vec::new() }).collect()
}
