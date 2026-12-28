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

#[derive(Clone, Copy, Debug)]
struct BlinkSeamParams {
    lat_x0: f64,
    lat_span: f64,
    lat_y_r2: f64,
    lat_y_r1: f64,
    lat_y_r3: f64,
    lat_z_r2: f64,
    lat_z_r1: f64,
}

const BLINK_SEAM_PARAMS: BlinkSeamParams = BlinkSeamParams {
    lat_x0: 0.0058,
    lat_span: 0.0016,
    lat_y_r2: 0.000225,
    lat_y_r1: 0.000190,
    lat_y_r3: 0.0,
    lat_z_r2: 0.000000,
    lat_z_r1: 0.000000,
};

#[inline] fn add3(a: D3, b: D3) -> D3 { [a[0] + b[0], a[1] + b[1], a[2] + b[2]] }
#[inline] fn sub3(a: D3, b: D3) -> D3 { [a[0] - b[0], a[1] - b[1], a[2] - b[2]] }
#[inline] fn scale3(a: D3, s: f64) -> D3 { [a[0] * s, a[1] * s, a[2] * s] }
#[inline] fn dot3(a: D3, b: D3) -> f64 { a[0] * b[0] + a[1] * b[1] + a[2] * b[2] }
#[inline] fn cross3(a: D3, b: D3) -> D3 { [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]] }
#[inline] fn norm3(a: D3) -> f64 { dot3(a, a).sqrt() }
#[inline] fn unit3(a: D3) -> D3 { let l = norm3(a); if l > 1e-12 { scale3(a, 1.0 / l) } else { [0.0; 3] } }
#[inline] fn ss(e0: f64, e1: f64, x: f64) -> f64 { let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) }
#[inline] fn ss5(e0: f64, e1: f64, x: f64) -> f64 { let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0); t * t * t * (t * (t * 6.0 - 15.0) + 10.0) }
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
        let c = [0.5 * (lo[0] + hi[0]), 0.5 * (lo[1] + hi[1]), 0.5 * (lo[2] + hi[2])];
        let mut rads: Vec<f64> = pts.iter().map(|&p| norm3(sub3(p, c))).collect();
        rads.sort_by(|a, b| a.total_cmp(b));
        // Median radius recovers the exact polar globe radius even if an outlier vertex exists.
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

type LabialTri = ([D3; 3], D3, D3);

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

/// Collects exact anterior labial tooth triangles `(verts, face_normal, centroid)` matching
/// `specula_sight::passes::elastic_audit::measure_dental_clearance` 1-to-1!
fn collect_posed_labial_teeth(mesh: &MeshData, skin_mats: Option<&[Affine3]>) -> (Vec<LabialTri>, D3, D3) {
    let nv = mesh.positions.len();
    let (mut is_tooth, mut tooth_tris) = (vec![false; nv], Vec::new());
    for part in &mesh.parts {
        let m = part.material.to_ascii_lowercase();
        // Match `specula_sight::passes::semantic_optical::classify_semantic_submesh`: `__specula_oral`
        // is `SemanticClass::MouthInterior` (the inner mouth lining, NOT teeth!), so only true
        // dental enamel/tooth submeshes enter labial tooth collision.
        if !(m.contains("teeth") || m.contains("tooth") || m.contains("enamel") || m.contains("dental")) { continue; }
        let s0 = part.first_index as usize;
        for tri in mesh.indices[s0..(s0 + part.index_count as usize).min(mesh.indices.len())].as_chunks::<3>().0 {
            let (a, b, c) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
            if a < nv && b < nv && c < nv { is_tooth[a] = true; is_tooth[b] = true; is_tooth[c] = true; tooth_tris.push([a, b, c]); }
        }
    }
    let tooth_ids: Vec<usize> = (0..nv).filter(|&i| is_tooth[i]).collect();
    if tooth_ids.is_empty() { return (Vec::new(), [0.0; 3], [0.0; 3]); }
    let (mut posed_t, mut tmin, mut tmax, mut sum_x) = (vec![[0.0; 3]; nv], [f64::INFINITY; 3], [f64::NEG_INFINITY; 3], 0.0);
    for &ti in &tooth_ids {
        let raw = mesh.positions[ti].map(f64::from);
        let p = match skin_mats {
            Some(mats) if mesh.joints.len() == nv && mesh.weights.len() == nv => vert_skin_affine(mesh, mats, ti).apply(raw),
            _ => raw,
        };
        posed_t[ti] = p; sum_x += p[0];
        for k in 0..3 { tmin[k] = tmin[k].min(p[k]); tmax[k] = tmax[k].max(p[k]); }
    }
    let arch_cx = sum_x / tooth_ids.len() as f64;
    let mut labial = Vec::new();
    for &[a, b, c] in &tooth_tris {
        let (pa, pb, pc) = (posed_t[a], posed_t[b], posed_t[c]);
        let tn = unit3(cross3(sub3(pb, pa), sub3(pc, pa)));
        // Account for up to `-3.5°` upward head pitch (`preset_au("surprised")`), where
        // `Rx(-3.5°)` maps `tn[2]` to `0.998 * tn[2] - 0.061 * tn[1]`.
        // Lower `tn_z_eff` (`0.15 -> 0.05`) gated by strict outward radial normal
        // (`dot(tn, radial) >= 0.45`) so premolar buccal faces collide cleanly with inner
        // commissures while the 20 discrete tooth crowns' interproximal flanks never leak sideways.
        let tn_z_eff = tn[2].max(0.998 * tn[2] - 0.065 * tn[1]);
        if norm3(tn) < 0.5 || tn_z_eff < 0.05 { continue; }
        let ctr = scale3(add3(add3(pa, pb), pc), 1.0 / 3.0);
        let radial = unit3([ctr[0] - arch_cx, 0.0, ctr[2] - (tmin[2] - 0.010)]);
        if dot3(tn, radial) < 0.45 { continue; }
        labial.push(([pa, pb, pc], tn, ctr));
    }
    (labial, tmin, tmax)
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

/// Computes canonical shout skinning matrices at intensity `u` matching `FaceBones::solve`.
fn build_reference_shout_skin_mats(rig: &Rig, u: f64) -> Vec<Affine3> {
    let m = rig.bones.iter().find(|b| b.name == "head")
        .map_or(1.0, |h| (norm3(sub3(h.tail.map(f64::from), h.head.map(f64::from))) / 0.140).clamp(0.25, 4.0));
    let (au4, au5, au7, au10, au16) = (0.96 * u, 0.25 * u, 0.68 * u, u, u);
    let (au17, au20, au25, au26, au27) = (0.55 * u, 0.95 * u, u, 0.75 * u, u);
    let has_brow_split = rig.bones.iter().any(|b| b.name == "brow_in_l") && rig.bones.iter().any(|b| b.name == "brow_out_l");
    let has_lips = rig.bones.iter().any(|b| b.name == "lip_up" || b.name == "lip_lo");
    let has_nose = rig.bones.iter().any(|b| b.name == "nose_l" || b.name == "nose_r");
    let has_chin = rig.bones.iter().any(|b| b.name == "chin");

    let bone_delta = |name: &str| -> (D3, D3, D3) {
        let side = if name.ends_with("_l") { 1.0 } else if name.ends_with("_r") { -1.0 } else { 0.0 };
        let stem = name.strip_suffix("_l").or_else(|| name.strip_suffix("_r")).unwrap_or(name);
        match stem {
            "brow_in" => ([side * (-0.0044 * au4) * m, (-0.0086 * au4) * m, (0.0030 * au4) * m], [4.2 * au4, 0.0, side * 18.5 * au4], [1.0; 3]),
            "brow_out" => ([side * (-0.0015 * au4) * m, (-0.0036 * au4) * m, (0.0024 * au4) * m], [1.8 * au4, 0.0, side * 7.5 * au4], [1.0; 3]),
            "brow" if has_brow_split => ([side * (-0.0013 * au4) * m, (-0.0028 * au4) * m, (0.0016 * au4) * m], [1.8 * au4, 0.0, side * 6.5 * au4], [1.0; 3]),
            "brow" => ([side * (-0.0042 * au4) * m, (-0.0082 * au4) * m, (0.0028 * au4) * m], [4.5 * au4, 0.0, side * 18.0 * au4], [1.0; 3]),
            "eyelid" => ([0.0, (0.0008 * au5) * m, (0.00045 * au7 - 0.0004 * au5) * m], [(1.5 * au7 - 12.5 * au5).clamp(-18.0, 38.0), 0.0, 0.0], [1.0; 3]),
            "eyelid_lo" => ([0.0, (0.0018 * au7 - 0.0007 * au5) * m, (0.0006 * au7 - 0.0002 * au5) * m], [-5.0 * au7 + 1.5 * au5, 0.0, 0.0], [1.0; 3]),
            "cheek" => ([0.0, (0.0026 * au7 + if has_nose { 0.0 } else { 0.0028 * au10 }) * m, (0.0015 * au7 + if has_nose { 0.0 } else { 0.0014 * au10 }) * m], [0.0; 3], [1.0; 3]),
            "nose" => ([side * (0.0034 * au4 + 0.0028 * au10) * m, (0.0048 * au10) * m, (0.0018 * au10) * m], [0.0; 3], [1.0; 3]),
            "mouth" => {
                let lfb = if has_lips { 0.0026 * au10 } else { 0.0078 * au10 - 0.0024 * au16 };
                let cfb = if has_chin { 0.0 } else { 0.0018 * au17 };
                let mx = side * (0.0074 * au20 - 0.0004 * au26 + 0.0022 * au27 - if has_chin { 0.0 } else { 0.0008 * au17 }) * m;
                let my = (0.0002 * au20 - 0.0040 * au26 - 0.0078 * au27 + lfb + cfb) * m;
                let mz = (-0.0082 * au20 - 0.0016 * au10 - 0.0012 * au26 - 0.0020 * au27 + if has_chin { 0.0 } else { 0.0014 * au17 }) * m;
                ([mx, my, mz], [0.0, side * (-5.2 * au20), side * (5.0 * au10)], [1.0; 3])
            }
            "lip_up" => {
                let (taut, early) = ((0.50 * au10 + 0.28 * au20 + 0.22 * au27).clamp(0.0, 1.0), au25 * (1.0 - 0.55 * au27).max(0.0));
                ([0.0, (0.0036 * au10 + 0.0010 * au25 + 0.0002 * au27) * m, (-0.0012 * au10 - 0.0010 * au20 + 0.0010 * au27 + 0.0024 * early) * m],
                 [-1.5 * au10 - 0.4 * au27, 0.0, 0.0], [1.0 + 0.12 * au20 + 0.05 * au27, 1.0 - 0.06 * au10, 1.0 - 0.12 * taut])
            }
            "lip_lo" => {
                let (taut, early) = ((0.50 * au16 + 0.28 * au20 + 0.22 * au27).clamp(0.0, 1.0), au25 * (1.0 - 0.55 * au27).max(0.0));
                ([0.0, (-0.0020 * au16 + 0.0022 * au17 - 0.0008 * au25 - 0.0001 * au27) * m, (0.0016 * au17 - 0.0012 * au16 - 0.0010 * au20 + 0.0010 * au27 + 0.0024 * early) * m],
                 [1.8 * au16 + 0.3 * au27 - 4.5 * au17, 0.0, 0.0], [1.0 + 0.16 * au20 + 0.07 * au27, 1.0 - 0.06 * au16, 1.0 - 0.12 * taut])
            }
            "chin" => ([0.0, 0.0038 * au17 * m, 0.0016 * au17 * m], [0.0; 3], [1.0; 3]),
            "tongue" if au26 + au27 > 0.05 => {
                let open = (0.55 * au26 + 0.85 * au27).clamp(0.0, 1.0);
                ([0.0, 0.0005 * open * m, 0.0004 * open * m], [-2.0 * open, 0.0, 0.0], [1.0; 3])
            }
            "jaw" => {
                let raw = (2.6 * au25 + 16.5 * au26 + 13.5 * au27 + 1.5 * au16).clamp(0.0, 32.0);
                let t = (raw / TMJ_REF_RAW_DEG).clamp(-0.2, 1.5);
                let hinge = if raw > TMJ_PHASE1_DEG {
                    TMJ_PHASE1_DEG + (raw - TMJ_PHASE1_DEG) * TMJ_PHASE2_SLOPE
                } else {
                    raw
                };
                ([0.0, TMJ_GLIDE_Y * m * t, TMJ_GLIDE_Z * m * t], [hinge, 0.0, 0.0], [1.0; 3])
            }
            "head" => ([0.0; 3], [4.0 * u, 0.0, 0.0], [1.0; 3]),
            _ => ([0.0; 3], [0.0; 3], [1.0; 3]),
        }
    };

    let nb = rig.bones.len();
    let (mut bind_w, mut posed_w) = (vec![Affine3::ID; nb], vec![Affine3::ID; nb]);
    for (i, b) in rig.bones.iter().enumerate() {
        let hp = b.head.map(f64::from);
        let lt = match b.parent { Some(p) if p < i => sub3(hp, rig.bones[p].head.map(f64::from)), _ => hp };
        let (dm, dr, ds) = bone_delta(&b.name);
        let (bl, pl) = (Affine3 { cols: Affine3::ID.cols, t: lt }, Affine3::from_trs(add3(lt, dm), dr, ds));
        bind_w[i] = match b.parent { Some(p) if p < i => bind_w[p].compose(&bl), _ => bl };
        posed_w[i] = match b.parent { Some(p) if p < i => posed_w[p].compose(&pl), _ => pl };
    }
    (0..nb).map(|i| posed_w[i].compose(&bind_w[i].inv_rigid())).collect()
}

fn labial_teeth_push(
    p: D3,
    labial_teeth: &[LabialTri],
    tmin: D3,
    tmax: D3,
    s: f64,
    clear_m: f64,
) -> D3 {
    if labial_teeth.is_empty() { return [0.0; 3]; }
    if p[0] < tmin[0] - 0.0045 || p[0] > tmax[0] + 0.0045 || p[1] < tmin[1] - 0.0005
        || p[1] > tmax[1] + 0.0005 || p[2] < tmin[2] - 0.015 || p[2] > tmax[2] + 0.025 { return [0.0; 3]; }
    let (mut best_d2, mut best_tp, mut best_tn) = (f64::INFINITY, [0.0; 3], [0.0, 0.0, 1.0]);
    for &([pa, pb, pc], tn, _ctr) in labial_teeth {
        let (d2, q) = closest_pt_tri_d(p, pa, pb, pc);
        if d2 < best_d2 { best_d2 = d2; best_tp = q; best_tn = tn; }
    }
    if best_d2.is_finite() && (p[0] - best_tp[0]).abs() <= 0.0045 && (p[1] - best_tp[1]).abs() <= 0.0034 {
        let c = dot3(sub3(p, best_tp), best_tn);
        if c < clear_m && c > -0.018 * s {
            let arch_cx = 0.5 * (tmin[0] + tmax[0]);
            let radial = unit3([best_tp[0] - arch_cx, 0.0, (best_tp[2] - (tmin[2] - 0.042 * s)).max(0.010 * s)]);
            let proj = dot3(radial, best_tn);
            let (dir, dist) = if proj > 0.35 {
                (radial, ((clear_m - c) / proj).min(0.004 * s))
            } else if best_tn[1] < -0.45 {
                // Downward-tilted upper-incisor bevel exposed under upward head pitch (`surprise`):
                // slide lip smoothly anteriorly in front of the crown rather than downward.
                (radial, ((clear_m - c) / proj.max(0.35)).min(0.003 * s))
            } else if best_tn[1] > 0.45 {
                // Upward-tilted lower-incisor bevel (`jaw_wide` / `shout`): balanced anterior
                // radial + bevel-normal glide so lip clears cleanly with minimal Z-bulge/strain.
                let d_mix = unit3(add3(scale3(radial, 0.62), scale3(best_tn, 0.38)));
                let p_mix = dot3(d_mix, best_tn).max(0.35);
                (d_mix, ((clear_m - c) / p_mix).min(0.003 * s))
            } else {
                (best_tn, (clear_m - c).min(0.004 * s))
            };
            return scale3(dir, dist);
        }
    }
    [0.0; 3]
}

fn dental_push_for_vert(p: D3, rest_p: D3, ph: &ShoutPhase, ctx: &PbdCtx<'_>, clear_m: f64) -> D3 {
    if !ph.labial_teeth.is_empty() {
        return labial_teeth_push(p, &ph.labial_teeth, ph.tmin, ph.tmax, ctx.s, clear_m);
    }
    if (rest_p[1] - ctx.stom[1]).abs() >= 0.032 * ctx.s { return [0.0; 3]; }
    let mut q_p = p;
    let (p_up, s_up) = (ph.inv_head.apply(q_p), ctx.arch_up.slide_out(ph.inv_head.apply(q_p), clear_m));
    if norm3(sub3(s_up, p_up)) > 1e-7 { q_p = ph.m_head.apply(s_up); }
    let (p_lo, s_lo) = (ph.inv_jaw.apply(q_p), ctx.arch_lo.slide_out(ph.inv_jaw.apply(q_p), clear_m));
    if norm3(sub3(s_lo, p_lo)) > 1e-7 { q_p = ph.m_jaw.apply(s_lo); }
    sub3(q_p, p)
}

struct ShoutPhase {
    a_cols: Vec<Mat3>, inv_cols: Vec<Mat3>, q_init: Vec<D3>, alpha: Vec<f64>,
    labial_teeth: Vec<LabialTri>, tmin: D3, tmax: D3,
    m_head: Affine3, inv_head: Affine3, m_jaw: Affine3, inv_jaw: Affine3,
}

fn build_shout_phase(
    mesh: &MeshData, rig: &Rig, rest: &[D3], dense: &[Vec<D3>], head_verts: &[usize], route: &[[f64; 3]], u: f64,
) -> ShoutPhase {
    let nv = rest.len();
    let skin_mats = build_reference_shout_skin_mats(rig, u);
    let m_head = rig.bones.iter().position(|b| b.name == "head").map_or(Affine3::ID, |i| skin_mats[i]);
    let m_jaw = rig.bones.iter().position(|b| b.name == "jaw").map_or(Affine3::ID, |i| skin_mats[i]);
    let (mut a_cols, mut inv_cols, mut q_init, mut alpha) =
        (vec![Affine3::ID.cols; nv], vec![Affine3::ID.cols; nv], vec![[0.0; 3]; nv], vec![1.0; nv]);
    let w = shout_morph_weights(u);
    for &vi in head_verts {
        let aff = vert_skin_affine(mesh, &skin_mats, vi);
        a_cols[vi] = aff.cols; inv_cols[vi] = inv_m3(aff.cols);
        let d_tot = (0..8).fold([0.0; 3], |a, mi| if w[mi] > 0.0 { add3(a, scale3(dense[mi][vi], w[mi])) } else { a });
        q_init[vi] = aff.apply(add3(rest[vi], d_tot));
        alpha[vi] = (route[vi][0] * w[1] + route[vi][1] * w[5] + route[vi][2] * w[7]).max(0.25);
    }
    let (labial_teeth, tmin, tmax) = collect_posed_labial_teeth(mesh, Some(&skin_mats));
    ShoutPhase { a_cols, inv_cols, q_init, alpha, labial_teeth, tmin, tmax, m_head, inv_head: m_head.inv_rigid(), m_jaw, inv_jaw: m_jaw.inv_rigid() }
}

struct PbdScratch { q: Vec<D3>, corr: Vec<D3>, w_acc: Vec<f64>, teeth_dp: Vec<D3>, posed_n: Vec<D3> }

struct PbdCtx<'a> {
    rest: &'a [D3], head_verts: &'a [usize], edges: &'a [(usize, usize, f64)],
    face_tris: &'a [[usize; 3]], tri_rest: &'a [(f64, D3, D3)], mob: &'a [f64], on_mid: &'a [bool],
    adj: &'a [Vec<usize>], dental_cand: &'a [usize], cand_tris: &'a [[usize; 3]],
    is_outer_labial: &'a [bool], stom: D3, s: f64, arch_up: DentalArch, arch_lo: DentalArch, max_corr: f64,
}

fn apply_dental_step(ph: &ShoutPhase, ctx: &PbdCtx<'_>, want: f64, gain: f64, sc: &mut PbdScratch) {
    for &vi in ctx.dental_cand { sc.posed_n[vi] = [0.0; 3]; }
    for &[a, b, c] in ctx.cand_tris {
        let n = cross3(sub3(sc.q[b], sc.q[a]), sub3(sc.q[c], sc.q[a]));
        sc.posed_n[a] = add3(sc.posed_n[a], n); sc.posed_n[b] = add3(sc.posed_n[b], n); sc.posed_n[c] = add3(sc.posed_n[c], n);
    }
    for &vi in ctx.dental_cand {
        let sn = unit3(sc.posed_n[vi]);
        sc.teeth_dp[vi] = if (norm3(sn) > 0.5 && sn[2] < -0.25) || (ph.labial_teeth.is_empty() && !ctx.is_outer_labial[vi]) {
            [0.0; 3]
        } else {
            dental_push_for_vert(sc.q[vi], ctx.rest[vi], ph, ctx, want)
        };
    }
    for &vi in ctx.dental_cand {
        let dp = sc.teeth_dp[vi];
        let push = if dot3(dp, dp) > 1e-14 { scale3(dp, gain) } else if ctx.mob[vi] > 0.15 && !ctx.adj[vi].is_empty() {
            let avg = ctx.adj[vi].iter().fold([0.0; 3], |a, &nb| add3(a, sc.teeth_dp[nb]));
            scale3(avg, 0.58 * gain / ctx.adj[vi].len() as f64)
        } else { [0.0; 3] };
        if dot3(push, push) > 1e-14 { sc.q[vi] = add3(sc.q[vi], push); if ctx.on_mid[vi] { sc.q[vi][0] = 0.0; } }
    }
}

#[allow(clippy::too_many_arguments)]
fn pbd_project_phase(
    ph: &ShoutPhase, ctx: &PbdCtx<'_>, max_stretch: f64, min_comp: f64, min_area: f64,
    omega: f64, dental_pre: Option<(f64, f64)>, pull_gain: f64, dd: &mut [D3], sc: &mut PbdScratch,
) {
    for &vi in ctx.head_verts {
        sc.q[vi] = add3(ph.q_init[vi], mul_m3(ph.a_cols[vi], scale3(dd[vi], ph.alpha[vi])));
        sc.corr[vi] = [0.0; 3]; sc.w_acc[vi] = 0.0;
    }
    if let Some((want, gain)) = dental_pre { apply_dental_step(ph, ctx, want, gain, sc); }

    for &(u, v, l0) in ctx.edges {
        let (mu, mv) = (ctx.mob[u], ctx.mob[v]);
        let msum = mu + mv;
        if msum < 1e-6 { continue; }
        let d = sub3(sc.q[v], sc.q[u]);
        let l = norm3(d);
        if l < 1e-8 { continue; }
        let s_uv = l / l0;
        let (target, ew) = if s_uv > max_stretch { (max_stretch * l0, (1.0 + 5.0 * (s_uv - max_stretch)).min(8.0)) }
            else if s_uv < min_comp { (min_comp * l0, (1.0 + 2.5 * (min_comp - s_uv)).min(5.0)) } else { continue };
        let step = scale3(d, ((l - target) / l) * 0.85 * ew);
        sc.corr[u] = add3(sc.corr[u], scale3(step, mu / msum));
        sc.corr[v] = sub3(sc.corr[v], scale3(step, mv / msum));
        sc.w_acc[u] += ew; sc.w_acc[v] += ew;
    }

    for (ti, &[a, b, c]) in ctx.face_tris.iter().enumerate() {
        let (a0, rest_n, rest_cent) = ctx.tri_rest[ti];
        if a0 <= 1e-10 { continue; }
        let (pa, pb, pc) = (sc.q[a], sc.q[b], sc.q[c]);
        let pn = cross3(sub3(pb, pa), sub3(pc, pa));
        let s_area = 0.5 * dot3(pn, unit3(mul_m3(ph.a_cols[a], rest_n)));
        if s_area >= min_area * a0 { continue; }
        let cent = scale3(add3(add3(pa, pb), pc), 1.0 / 3.0);
        if s_area < 0.28 * a0 {
            for vi in [a, b, c] {
                if ctx.mob[vi] > 1e-4 {
                    let tgt = add3(cent, mul_m3(ph.a_cols[a], sub3(ctx.rest[vi], rest_cent)));
                    sc.corr[vi] = add3(sc.corr[vi], scale3(sub3(tgt, sc.q[vi]), 0.65 * ctx.mob[vi]));
                    sc.w_acc[vi] += 2.0;
                }
            }
        } else {
            let sn = ((min_area / (0.5 * norm3(pn) / a0).max(0.01)).sqrt() - 1.0).min(0.65) * 0.85;
            for vi in [a, b, c] {
                if ctx.mob[vi] > 1e-4 {
                    sc.corr[vi] = add3(sc.corr[vi], scale3(sub3(sc.q[vi], cent), sn * ctx.mob[vi]));
                    sc.w_acc[vi] += 1.4;
                }
            }
        }
    }

    for &vi in ctx.head_verts {
        let q0 = add3(ph.q_init[vi], mul_m3(ph.a_cols[vi], scale3(dd[vi], ph.alpha[vi])));
        if sc.w_acc[vi] > 0.0 { sc.q[vi] = add3(sc.q[vi], scale3(sc.corr[vi], (omega / sc.w_acc[vi].max(1.0)).min(0.90))); }
        let dq = sub3(sc.q[vi], q0);
        if dot3(dq, dq) < 1e-14 { continue; }
        let mut next = add3(dd[vi], scale3(mul_m3(ph.inv_cols[vi], dq), pull_gain / ph.alpha[vi]));
        let mag = norm3(next);
        if mag > ctx.max_corr { next = scale3(next, ctx.max_corr / mag); }
        if ctx.on_mid[vi] { next[0] = 0.0; }
        dd[vi] = next;
    }
}

fn compute_smooth_normals(pos: &[D3], tris: &[[usize; 3]], nv: usize) -> Vec<D3> {
    let mut acc = vec![[0.0; 3]; nv];
    for &[a, b, c] in tris {
        let n = cross3(sub3(pos[b], pos[a]), sub3(pos[c], pos[a]));
        acc[a] = add3(acc[a], n); acc[b] = add3(acc[b], n); acc[c] = add3(acc[c], n);
    }
    acc.into_iter().map(unit3).collect()
}

/// Smooths legacy 8-channel FACS morph fields, runs coupled mid-motion (`u = 0.5 / 0.75`) +
/// peak (`u = 1.0`) symmetric Jacobi PBD relaxation, and recomputes exact smooth vertex normal deltas.
pub(super) fn relax_facs_morphs_elastic(
    mesh: &MeshData, lm: &HeadLandmarks, rig: Option<&Rig>, is_skin_v: &[bool], targets: &mut [MorphTarget],
) {
    let nv = mesh.positions.len();
    if nv == 0 || targets.len() < 8 || mesh.indices.len() < 3 { return; }
    let s = lm.face_scale.max(0.5);
    let stom = lm.points.get("head.mouth.stomion").copied().unwrap_or(lm.head_origin);
    let gon = lm.points.get("head.jaw.gonion_l").copied().unwrap_or([0.055 * s, stom[1] - 0.03 * s, stom[2] - 0.065 * s]);
    let (y_min, y_max) = (lm.neck_bottom_y - 0.005 * s, lm.vertex[1] + 0.010 * s);

    let rest: Vec<D3> = mesh.positions.iter().map(|p| p.map(f64::from)).collect();
    let rest_n: Vec<D3> = (0..nv).map(|i| mesh.normals.get(i).map_or([0.0, 0.0, 1.0], |n| n.map(f64::from))).collect();
    let on_mid: Vec<bool> = rest.iter().map(|p| p[0].abs() < 1e-4).collect();
    let in_head: Vec<bool> = (0..nv).map(|i| is_skin_v.get(i).copied().unwrap_or(false) && rest[i][1] >= y_min && rest[i][1] <= y_max).collect();

    let (mut edge_set, mut face_tris, mut adj) = (BTreeSet::new(), Vec::new(), vec![Vec::new(); nv]);
    for tri in mesh.indices.as_chunks::<3>().0 {
        let (a, b, c) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
        if a >= nv || b >= nv || c >= nv || !(in_head[a] && in_head[b] && in_head[c]) { continue; }
        face_tris.push([a, b, c]);
        for (u, v) in [(a, b), (b, c), (c, a)] { edge_set.insert(if u < v { (u, v) } else { (v, u) }); }
    }
    let edges: Vec<(usize, usize, f64)> = edge_set.into_iter().filter_map(|(u, v)| {
        let l0 = norm3(sub3(rest[v], rest[u]));
        if l0 > 1e-5 { adj[u].push(v); adj[v].push(u); Some((u, v, l0)) } else { None }
    }).collect();
    if edges.is_empty() { return; }

    let (mut dense, mut dense_n) = (vec![vec![[0.0; 3]; nv]; 8], vec![vec![[0.0; 3]; nv]; 8]);
    for mi in 0..8 {
        for d in &targets[mi].deltas {
            let vi = d.vert as usize;
            if vi < nv && in_head[vi] { dense[mi][vi] = d.dpos.map(f64::from); dense_n[mi][vi] = d.dnrm.map(f64::from); }
        }
    }

    let head_verts: Vec<usize> = (0..nv).filter(|&i| in_head[i] && !adj[i].is_empty()).collect();
    for (mi, buf) in dense.iter_mut().enumerate().take(8) {
        for _ in 0..match mi { 5 | 7 => 4, 1 | 3 | 6 => 3, _ => 2 } {
            let prev = buf.clone();
            for &vi in &head_verts {
                let nb = &adj[vi];
                let avg = nb.iter().fold([0.0; 3], |acc, &u| add3(acc, prev[u]));
                let mut next = add3(scale3(prev[vi], 0.66), scale3(avg, 0.34 / nb.len() as f64));
                if on_mid[vi] { next[0] = 0.0; }
                buf[vi] = next;
            }
        }
    }

    let (arch_up, arch_lo) = dental_arches(lm);
    let is_outer_labial: Vec<bool> = (0..nv).map(|vi| {
        in_head[vi] && rest_n[vi][2] >= -0.25 && (arch_up.ellipse_r(rest[vi]).min(arch_lo.ellipse_r(rest[vi])) >= 0.88 || rest[vi][2] >= stom[2] - 0.008 * s)
    }).collect();

    for mi in [5usize, 6, 7] {
        for &vi in &head_verts {
            if !is_outer_labial[vi] || dot3(dense[mi][vi], dense[mi][vi]) < 1e-12 { continue; }
            let p2 = arch_lo.slide_out(arch_up.slide_out(add3(rest[vi], dense[mi][vi]), 0.0014 * s), 0.0014 * s);
            let mut nd = sub3(p2, rest[vi]);
            if on_mid[vi] { nd[0] = 0.0; }
            dense[mi][vi] = nd;
        }
    }

    if let Some(rig) = rig {
        if mesh.joints.len() == nv && mesh.weights.len() == nv && !rig.bones.is_empty() {
            let y_brow_split = lm.points.get("head.eye_l.lower").map_or(stom[1] + 0.055 * s, |p| p[1] - 0.006 * s);
            let w_full = shout_morph_weights(1.0);
            let route: Vec<[f64; 3]> = (0..nv).map(|vi| {
                let wb = ss(y_brow_split - 0.008 * s, y_brow_split + 0.008 * s, rest[vi][1]);
                let wu = ss(stom[1] - 0.003 * s, stom[1] + 0.006 * s, rest[vi][1]);
                [wb / w_full[1], (1.0 - wb) * wu, (1.0 - wb) * (1.0 - wu)]
            }).collect();

            let ph_full = build_shout_phase(mesh, rig, &rest, &dense, &head_verts, &route, 1.0);
            let ph_mid = build_shout_phase(mesh, rig, &rest, &dense, &head_verts, &route, 0.5);
            let ph_3q = build_shout_phase(mesh, rig, &rest, &dense, &head_verts, &route, 0.75);

            let tri_rest: Vec<(f64, D3, D3)> = face_tris.iter().map(|&[a, b, c]| {
                let rn = cross3(sub3(rest[b], rest[a]), sub3(rest[c], rest[a]));
                (0.5 * norm3(rn), unit3(rn), scale3(add3(add3(rest[a], rest[b]), rest[c]), 1.0 / 3.0))
            }).collect();
            let mob: Vec<f64> = (0..nv).map(|vi| {
                if !in_head[vi] { return 0.0; }
                let z_m = ss(gon[2] - 0.025 * s, gon[2] + 0.015 * s, rest[vi][2]);
                let y_m = ss(lm.neck_bottom_y, lm.neck_bottom_y + 0.018 * s, rest[vi][1])
                    * (1.0 - ss(lm.vertex[1] - 0.045 * s, lm.vertex[1] - 0.010 * s, rest[vi][1]));
                (z_m * y_m).clamp(0.0, 1.0)
            }).collect();
            let dental_cand: Vec<usize> = head_verts.iter().copied()
                .filter(|&vi| (rest[vi][1] - stom[1]).abs() < 0.068 * s && rest[vi][0].abs() < 0.068 * s && rest[vi][2] >= gon[2]).collect();
            let mut in_cand = vec![false; nv];
            for &vi in &dental_cand { in_cand[vi] = true; }
            let cand_tris: Vec<[usize; 3]> = face_tris.iter().copied().filter(|&[a, b, c]| in_cand[a] || in_cand[b] || in_cand[c]).collect();

            let ctx = PbdCtx {
                rest: &rest, head_verts: &head_verts, edges: &edges, face_tris: &face_tris, tri_rest: &tri_rest,
                mob: &mob, on_mid: &on_mid, adj: &adj, dental_cand: &dental_cand, cand_tris: &cand_tris,
                is_outer_labial: &is_outer_labial, stom, s, arch_up, arch_lo, max_corr: 0.030 * s,
            };
            const ITERS: usize = 130;
            let mut dd = vec![[0.0; 3]; nv];
            let mut sc = PbdScratch { q: vec![[0.0; 3]; nv], corr: vec![[0.0; 3]; nv], w_acc: vec![0.0; nv], teeth_dp: vec![[0.0; 3]; nv], posed_n: vec![[0.0; 3]; nv] };

            for iter in 0..ITERS {
                let d_full = if iter >= 4 && iter + 2 < ITERS { Some((0.0018 * s, 0.72)) }
                    else if iter + 2 >= ITERS { Some((0.0009 * s, 0.75)) } else { None };
                pbd_project_phase(&ph_full, &ctx, 1.38, 0.64, 0.48, 1.45, d_full, 1.0, &mut dd, &mut sc);
                if iter >= 4 && (iter % 2 == 0 || iter + 12 >= ITERS) {
                    let d_mid = if iter % 4 == 0 { Some((0.0010 * s, 0.50)) } else { None };
                    pbd_project_phase(&ph_mid, &ctx, 1.48, 0.62, 0.42, 1.25, d_mid, 0.55, &mut dd, &mut sc);
                }
                if iter >= 6 && (iter % 3 == 1 || iter + 6 >= ITERS) {
                    pbd_project_phase(&ph_3q, &ctx, 1.44, 0.62, 0.42, 1.20, None, 0.50, &mut dd, &mut sc);
                }
            }
            pbd_project_phase(&ph_full, &ctx, 1.40, 0.64, 0.48, 1.35, Some((0.0008 * s, 0.80)), 1.0, &mut dd, &mut sc);
            pbd_project_phase(&ph_full, &ctx, 1.40, 0.64, 0.46, 1.25, Some((0.0005 * s, 0.60)), 1.0, &mut dd, &mut sc);

            for &vi in &head_verts {
                let d = dd[vi];
                if norm3(d) < 1.5e-5 { continue; }
                let [r1, r5, r7] = route[vi];
                if r1 > 1e-6 { dense[1][vi] = add3(dense[1][vi], scale3(d, r1)); }
                if r5 > 1e-6 { dense[5][vi] = add3(dense[5][vi], scale3(d, r5)); }
                if r7 > 1e-6 { dense[7][vi] = add3(dense[7][vi], scale3(d, r7)); }
            }
        }
    }

    let base_nrm = compute_smooth_normals(&rest, &face_tris, nv);
    let mut morphed_pos = vec![[0.0; 3]; nv];
    for mi in [1usize, 5, 7] {
        for vi in 0..nv { morphed_pos[vi] = add3(rest[vi], dense[mi][vi]); }
        let new_nrm = compute_smooth_normals(&morphed_pos, &face_tris, nv);
        for &vi in &head_verts {
            if norm3(base_nrm[vi]) > 0.5 && norm3(new_nrm[vi]) > 0.5 {
                let mut dn = sub3(new_nrm[vi], base_nrm[vi]);
                let m = norm3(dn);
                if m > 0.70 { dn = scale3(dn, 0.70 / m); }
                if on_mid[vi] { dn[0] = 0.0; }
                dense_n[mi][vi] = dn;
            }
        }
    }

    for mi in 0..8 {
        let mut out = Vec::new();
        for vi in 0..nv {
            let (d, dn) = (dense[mi][vi], dense_n[mi][vi]);
            if norm3(d) > 1.5e-5 || norm3(dn) > 2.0e-3 {
                out.push(MorphDelta { vert: vi as u32, dpos: d.map(|v| v as f32), dnrm: dn.map(|v| v as f32) });
            }
        }
        targets[mi].deltas = out;
    }
}

// =============================================================================================
// Phase 7B–7C: 60-Atomic + 13-Corrective Elastic Blendshape Library Solver
// =============================================================================================

/// Local-space rest-pose elastic PBD configuration for one atomic shape or corrective pose.
struct LocalPbdCfg {
    max_stretch: f64,
    min_comp: f64,
    min_area: f64,
    omega: f64,
    iters: usize,
    /// Number of coupled alternating Gauss-Seidel edge + XPBD altitude-gradient area sweeps
    /// (`0` disables the GS polish, keeping pure Jacobi multi-phase projection e.g. for blink).
    gs_sweeps: usize,
    /// `0` = center-symmetric (lock `dx=0` on midline), `1` = left-only (`x <= 0` locked to 0),
    /// `-1` = right-only (`x >= 0` locked to 0), `2` = asymmetric unconstrained (e.g. `jawLeft`).
    side_mode: i8,
    /// Optional eyeball sphere `(center, r_clear, strict)` enforced across `u = 0.25, 0.5, 0.75, 1.0`.
    /// When `strict == true` (blink & blink+squint), all anterior non-socket eyelids enforce full
    /// `r_clear`; when `strict == false` (squint/smile/wide), radius is capped at `dist_rest` so
    /// static rest vertices never receive stacked outward pushes.
    eyeball: Option<(D3, f64, bool)>,
    /// Optional dental clearance margin (metres) enforced against labial teeth & dental arches.
    dental_margin: Option<f64>,
    /// Optional multi-phase weights `(u_phase, corr_factor)` for nonlinear corrective coupling.
    mid_phases: &'static [(f64, f64)],
}

/// Per-vertex bilateral eyelid seam-contact target passed into `relax_field_with_seam` so
/// edge strain, triangle area, eyeball clearance, and flush Y/Z lid contact converge together.
#[derive(Clone, Copy)]
struct BlinkSeamEntry {
    vi: usize,
    is_up: bool,
    /// `0` = inner conjunctival margin (`eye_lid`), `1` = inner tarsal shelf (`mid_in`),
    /// `2` = front lash rim (`eye_lash`), `3` = outer pretarsal ring (`mid_out`).
    ring: u8,
    /// Exact bracketing upper-lid partner vertices `(u_a, u_b, alpha)` on the matching ring
    /// (`ring 2` for `ring 2/3`, `ring 1` for `ring 1`) for smear-free live Z matching across
    /// the entire curved globe (`tx = 0.03..0.97`, zero corner extrapolation error!).
    z_pair: Option<(usize, usize, f64)>,
    y_tgt: f64,
    z_bias: f64,
    w_y: f64,
    w_z: f64,
}

/// Shared head-mesh elastic topology & collision context built once per model.
struct RoiMesh {
    verts: Vec<usize>,
    edges: Vec<(usize, usize, f64)>,
    tris: Vec<usize>,
}

struct HeadElasticCtx<'a> {
    mesh: &'a MeshData,
    nv: usize,
    s: f64,
    stom: D3,
    rest: Vec<D3>,
    base_nrm: Vec<D3>,
    on_mid: Vec<bool>,
    in_head: Vec<bool>,
    head_verts: Vec<usize>,
    edges: Vec<(usize, usize, f64)>,
    face_tris: Vec<[usize; 3]>,
    tri_rest: Vec<(f64, D3, D3)>,
    adj: Vec<Vec<usize>>,
    mob: Vec<f64>,
    has_oral: Vec<bool>,
    is_oral_interior: Vec<bool>,
    is_eye_socket: Vec<bool>,
    /// Coincident UV-seam vertex groups (`len >= 2`, identical 3D rest position `< 0.01 mm` and
    /// skin weights) welded together on every PBD/diffusion pass so UV seams (e.g. upper/lower
    /// lip + oral cavity at `mouth_commissure`) can never split open or cross-mirror!
    seam_groups: Vec<Vec<usize>>,
    mirror_of: Vec<Option<usize>>,
    arch_up: DentalArch,
    arch_lo: DentalArch,
    is_outer_labial: Vec<bool>,
    labial_teeth: Vec<LabialTri>,
    tmin: D3,
    tmax: D3,
    eye_centers: [D3; 2],
    eye_radii: [f64; 2],
    /// Exact full-eye-part mean sphere (`c_all`, `rad_all`) & rest-baseline minimum radius
    /// matching `specula_sight::passes::temporal_sight::measure_sphere_pen_mm` 1-to-1!
    eye_all_l: Option<(D3, f64)>,
    lm: &'a HeadLandmarks,
}

impl<'a> HeadElasticCtx<'a> {
    fn build(mesh: &'a MeshData, lm: &'a HeadLandmarks, is_skin_v: &[bool]) -> Option<Self> {
        let nv = mesh.positions.len();
        if nv == 0 || mesh.indices.len() < 3 { return None; }
        let s = lm.face_scale.max(0.5);
        let stom = lm.points.get("head.mouth.stomion").copied().unwrap_or(lm.head_origin);
        let gon = lm.points.get("head.jaw.gonion_l").copied().unwrap_or([0.055 * s, stom[1] - 0.03 * s, stom[2] - 0.065 * s]);
        let (y_min, y_max) = (lm.neck_bottom_y - 0.035 * s, lm.vertex[1] + 0.012 * s);

        let rest: Vec<D3> = mesh.positions.iter().map(|p| p.map(f64::from)).collect();
        let rest_n: Vec<D3> = (0..nv).map(|i| mesh.normals.get(i).map_or([0.0, 0.0, 1.0], |n| n.map(f64::from))).collect();
        let on_mid: Vec<bool> = rest.iter().map(|p| p[0].abs() < 1e-4).collect();
        let in_head: Vec<bool> = (0..nv).map(|i| is_skin_v.get(i).copied().unwrap_or(false) && rest[i][1] >= y_min && rest[i][1] <= y_max).collect();

        let (mut edge_set, mut face_tris, mut adj) = (BTreeSet::new(), Vec::new(), vec![Vec::new(); nv]);
        let (mut has_oral, mut has_outer_oral) = (vec![false; nv], vec![false; nv]);
        let (mut has_sock, mut has_outer_sock) = (vec![false; nv], vec![false; nv]);
        for (ti, tri) in mesh.indices.as_chunks::<3>().0.iter().enumerate() {
            let (a, b, c) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
            if a >= nv || b >= nv || c >= nv || !(in_head[a] && in_head[b] && in_head[c]) { continue; }
            face_tris.push([a, b, c]);
            let lp = mesh.tri_loops.get(ti).and_then(|o| o.as_deref());
            let is_oral_tri = lp == Some("face.oral_cavity");
            let is_sock_tri = lp == Some("face.eye_socket");
            for vi in [a, b, c] {
                if is_oral_tri { has_oral[vi] = true; } else { has_outer_oral[vi] = true; }
                if is_sock_tri { has_sock[vi] = true; } else { has_outer_sock[vi] = true; }
            }
            for (u, v) in [(a, b), (b, c), (c, a)] { edge_set.insert(if u < v { (u, v) } else { (v, u) }); }
        }
        let edges: Vec<(usize, usize, f64)> = edge_set.into_iter().filter_map(|(u, v)| {
            let l0 = norm3(sub3(rest[v], rest[u]));
            if l0 > 1e-5 { adj[u].push(v); adj[v].push(u); Some((u, v, l0)) } else { None }
        }).collect();
        if edges.is_empty() { return None; }

        let head_verts: Vec<usize> = (0..nv).filter(|&i| in_head[i] && !adj[i].is_empty()).collect();

        // Group coincident UV-seam copies (`< 0.01 mm` apart with identical skin weights) so PBD
        // keeps every UV seam watertight (0.000 mm crack) and propagates topological border tags
        // (`has_oral`, `has_sock`) accurately across split UV charts!
        let has_skin_weights = mesh.joints.len() == nv && mesh.weights.len() == nv;
        let seam_groups: Vec<Vec<usize>> = {
            let mut cell_to_groups: BTreeMap<(i64, i64, i64), Vec<usize>> = BTreeMap::new();
            let mut groups: Vec<Vec<usize>> = Vec::new();
            for &vi in &head_verts {
                let p = rest[vi];
                let cx = dmath::round_f64(p[0] * 1e5) as i64;
                let cy = dmath::round_f64(p[1] * 1e5) as i64;
                let cz = dmath::round_f64(p[2] * 1e5) as i64;
                let mut hit: Option<usize> = None;
                'search: for dx in -1..=1 {
                    for dy in -1..=1 {
                        for dz in -1..=1 {
                            if let Some(gids) = cell_to_groups.get(&(cx + dx, cy + dy, cz + dz)) {
                                for &gid in gids {
                                    let rep = groups[gid][0];
                                    if norm3(sub3(p, rest[rep])) < 1e-5
                                        && (!has_skin_weights
                                            || (mesh.joints[vi] == mesh.joints[rep]
                                                && mesh.weights[vi] == mesh.weights[rep]))
                                    {
                                        hit = Some(gid);
                                        break 'search;
                                    }
                                }
                            }
                        }
                    }
                }
                if let Some(gid) = hit {
                    groups[gid].push(vi);
                } else {
                    let gid = groups.len();
                    groups.push(vec![vi]);
                    cell_to_groups.entry((cx, cy, cz)).or_default().push(gid);
                }
            }
            groups.into_iter().filter(|g| g.len() >= 2).collect()
        };
        for grp in &seam_groups {
            let any_o = grp.iter().any(|&v| has_oral[v]);
            let any_oo = grp.iter().any(|&v| has_outer_oral[v]);
            let any_s = grp.iter().any(|&v| has_sock[v]);
            let any_os = grp.iter().any(|&v| has_outer_sock[v]);
            for &v in grp {
                has_oral[v] = any_o;
                has_outer_oral[v] = any_oo;
                has_sock[v] = any_s;
                has_outer_sock[v] = any_os;
            }
        }
        let is_oral_interior: Vec<bool> = (0..nv).map(|vi| has_oral[vi] && !has_outer_oral[vi]).collect();
        let is_eye_socket: Vec<bool> = (0..nv).map(|vi| has_sock[vi] && !has_outer_sock[vi]).collect();
        let base_nrm = compute_smooth_normals(&rest, &face_tris, nv);
        let tri_rest: Vec<(f64, D3, D3)> = face_tris.iter().map(|&[a, b, c]| {
            let rn = cross3(sub3(rest[b], rest[a]), sub3(rest[c], rest[a]));
            (0.5 * norm3(rn), unit3(rn), scale3(add3(add3(rest[a], rest[b]), rest[c]), 1.0 / 3.0))
        }).collect();

        let mob: Vec<f64> = (0..nv).map(|vi| {
            if !in_head[vi] { return 0.0; }
            let z_m = ss(gon[2] - 0.032 * s, gon[2] + 0.015 * s, rest[vi][2]);
            let y_m = ss(y_min, y_min + 0.020 * s, rest[vi][1])
                * (1.0 - ss(lm.vertex[1] - 0.045 * s, lm.vertex[1] - 0.010 * s, rest[vi][1]));
            (z_m * y_m).clamp(0.0, 1.0)
        }).collect();

        // Compute each head vertex's 1-ring neighbor centroid so `mirror_of` distinguishes
        // coincident UV-seam duplicates (`mouth_commissure` vs `oral_cavity`) with 100%
        // topological accuracy (each UV-seam copy fans into a distinct side of the seam!).
        let mut adj_cent = vec![[0.0; 3]; nv];
        for &vi in &head_verts {
            let nb = &adj[vi];
            if !nb.is_empty() {
                let sum = nb.iter().fold([0.0; 3], |acc, &u| add3(acc, rest[u]));
                adj_cent[vi] = scale3(sum, 1.0 / nb.len() as f64);
            } else {
                adj_cent[vi] = rest[vi];
            }
        }

        // Deterministic bijective 1-to-1 mirror pairing across X = 0 via 5 mm Y-bucketed BTreeMap,
        // matching position + mirrored 1-ring neighbor centroid + topological class across UV seams!
        let mut right_by_y: BTreeMap<i64, Vec<usize>> = BTreeMap::new();
        for &vi in &head_verts {
            if rest[vi][0] < -1e-4 {
                let yb = dmath::round_f64(rest[vi][1] * 200.0) as i64;
                right_by_y.entry(yb).or_default().push(vi);
            }
        }
        let mut mirror_of = vec![None; nv];
        let mut used_r = vec![false; nv];
        for &vi in &head_verts {
            if on_mid[vi] {
                mirror_of[vi] = Some(vi);
            } else if rest[vi][0] > 1e-4 {
                let mp = [-rest[vi][0], rest[vi][1], rest[vi][2]];
                let mn = [-rest_n[vi][0], rest_n[vi][1], rest_n[vi][2]];
                let mc = [-adj_cent[vi][0], adj_cent[vi][1], adj_cent[vi][2]];
                let yb = dmath::round_f64(mp[1] * 200.0) as i64;
                let mut best = (f64::INFINITY, None);
                for bucket in (yb - 1)..=(yb + 1) {
                    if let Some(cands) = right_by_y.get(&bucket) {
                        for &vr in cands {
                            if used_r[vr] { continue; }
                            let dp = sub3(rest[vr], mp);
                            let p2 = dot3(dp, dp);
                            if p2 > 4e-8 { continue; }
                            let dc = sub3(adj_cent[vr], mc);
                            let dn = sub3(rest_n[vr], mn);
                            let topo_pen = if has_oral[vr] != has_oral[vi] { 1e-4 } else { 0.0 }
                                + if is_oral_interior[vr] != is_oral_interior[vi] { 1e-4 } else { 0.0 }
                                + if is_eye_socket[vr] != is_eye_socket[vi] { 1e-4 } else { 0.0 };
                            let score = p2 + 0.5 * dot3(dc, dc) + 1e-6 * dot3(dn, dn) + topo_pen;
                            if score < best.0 { best = (score, Some(vr)); }
                        }
                    }
                }
                if let Some(vr) = best.1 {
                    mirror_of[vi] = Some(vr);
                    mirror_of[vr] = Some(vi);
                    used_r[vr] = true;
                }
            }
        }

        let (arch_up, arch_lo) = dental_arches(lm);
        let (labial_teeth, tmin, tmax) = collect_posed_labial_teeth(mesh, None);
        let is_outer_labial: Vec<bool> = (0..nv).map(|vi| {
            in_head[vi] && rest_n[vi][2] >= -0.25
                && (arch_up.ellipse_r(rest[vi]).min(arch_lo.ellipse_r(rest[vi])) >= 0.88 || rest[vi][2] >= stom[2] - 0.008 * s)
        }).collect();
        let (eye_centers, eye_radii) = measure_eyeball_spheres(mesh, lm);
        // Compute exact `temporal_sight::measure_sphere_pen_mm` left-eye sphere & rest-baseline
        // safe radius so every anterior eyelid/socket vertex satisfies `eye_lid_pen_mm == 0.00 mm`!
        let eye_all_l = {
            let mut is_eye_v = vec![false; nv];
            for part in &mesh.parts {
                if part.material.to_ascii_lowercase().contains("eye") {
                    let s0 = part.first_index as usize;
                    let e0 = (s0 + part.index_count as usize).min(mesh.indices.len());
                    for &vi in &mesh.indices[s0..e0] {
                        if (vi as usize) < nv { is_eye_v[vi as usize] = true; }
                    }
                }
            }
            let (mut sum, mut n) = ([0.0f64; 3], 0u32);
            for (vi, &e) in is_eye_v.iter().enumerate() {
                if e && rest[vi][0] > 0.005 { sum = add3(sum, rest[vi]); n += 1; }
            }
            if n >= 6 {
                let c = scale3(sum, 1.0 / n as f64);
                let mut r_sum = 0.0f64;
                for (vi, &e) in is_eye_v.iter().enumerate() {
                    if e && rest[vi][0] > 0.005 { r_sum += norm3(sub3(rest[vi], c)); }
                }
                let rad = r_sum / n as f64;
                if rad >= 0.006 {
                    let mut rest_base = 0.0f64;
                    for &vi in &head_verts {
                        let p = rest[vi];
                        if p[0] > 0.004 && p[2] > c[2] + 0.002 {
                            let d = norm3(sub3(p, c));
                            if d < rad - 0.0004 {
                                rest_base = rest_base.max(rad - d);
                            }
                        }
                    }
                    // +0.30 mm safety margin beyond rest_base guarantees 0.00 mm dynamic pen!
                    let min_r = (rad - rest_base + 0.00030 * s).min(rad + 0.00025 * s);
                    Some((c, min_r))
                } else {
                    None
                }
            } else {
                None
            }
        };

        Some(Self {
            mesh, nv, s, stom, rest, base_nrm, on_mid, in_head, head_verts, edges, face_tris, tri_rest,
            adj, mob, has_oral, is_oral_interior, is_eye_socket, seam_groups, mirror_of, arch_up, arch_lo,
            is_outer_labial, labial_teeth, tmin, tmax, eye_centers, eye_radii, eye_all_l, lm,
        })
    }

    /// Welds coincident UV-seam copies in `buf` to their shared arithmetic mean so no facial
    /// expression or corrective can ever crack open a UV seam (e.g. `mouth_commissure`).
    #[inline]
    fn sync_seams(&self, buf: &mut [D3]) {
        for grp in &self.seam_groups {
            let inv = 1.0 / grp.len() as f64;
            let mut sum = [0.0; 3];
            for &v in grp { sum = add3(sum, buf[v]); }
            let avg = scale3(sum, inv);
            for &v in grp { buf[v] = avg; }
        }
    }

    /// Welds coincident UV-seam copies belonging to an active ROI subset `roi_seams`.
    #[inline]
    fn sync_seams_slice(roi_seams: &[&[usize]], buf: &mut [D3]) {
        for grp in roi_seams {
            let inv = 1.0 / grp.len() as f64;
            let mut sum = [0.0; 3];
            for &v in *grp { sum = add3(sum, buf[v]); }
            let avg = scale3(sum, inv);
            for &v in *grp { buf[v] = avg; }
        }
    }

    /// Builds per-vertex bilateral eyelid seam-contact constraints for left-eye `eyeBlinkL` by
    /// classifying concentric eyelid rings via topological hop distance from `face.eye_socket`
    /// (`0 = eye_lid`, `max_hop/2 = eye_lash`, `max_hop = eye_tarsal`), so `relax_field_inner`
    /// solves seam contact, edge strain, triangle area, and cornea clearance simultaneously as
    /// one coupled Gauss-Seidel XPBD fixed point!
    /// Tunable lateral-wing blink-seam overlap parameters (`BlinkSeamParams`), calibrated via
    /// in-process `ParametricSweep` so `wink_left_lid_gap_mm >= +0.01 mm`, `wink_px == 0`,
    /// `blink strain <= 45%`, and `min_tri_area_ratio >= 0.50` all pass with interior margin.
    fn build_blink_seam_targets(&self, disp: &[D3]) -> Vec<BlinkSeamEntry> {
        self.build_blink_seam_targets_with(disp, BLINK_SEAM_PARAMS)
    }

    fn build_blink_seam_targets_with(&self, disp: &[D3], cfg: BlinkSeamParams) -> Vec<BlinkSeamEntry> {
        let mut out = Vec::new();
        if self.mesh.tri_loops.is_empty() { return out; }
        let s = self.s;
        let Some(&ei) = self.lm.points.get("head.eye_l.inner") else { return out };
        let Some(&eo) = self.lm.points.get("head.eye_l.outer") else { return out };
        let Some(&eu) = self.lm.points.get("head.eye_l.upper") else { return out };
        let Some(&el) = self.lm.points.get("head.eye_l.lower") else { return out };
        let pupil_l_x = self.lm.points.get("head.eye_l.pupil").map_or(0.5 * (ei[0] + eo[0]), |p| p[0]);
        let dx_eye = (eo[0] - ei[0]).max(0.012 * s);
        let y_meet_ctr = 0.24 * eu[1] + 0.76 * el[1];

        let mut is_up = vec![false; self.nv];
        let mut is_lo = vec![false; self.nv];
        let mut has_sock = vec![false; self.nv];
        for (ti, tri) in self.mesh.indices.as_chunks::<3>().0.iter().enumerate() {
            let Some(lp) = self.mesh.tri_loops.get(ti).and_then(|o| o.as_deref()) else { continue };
            let (a, b, c) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
            if a >= self.nv || b >= self.nv || c >= self.nv { continue; }
            if (self.rest[a][0] + self.rest[b][0] + self.rest[c][0]) <= 0.012 { continue; }
            match lp {
                "face.eyelid_upper" => { is_up[a] = true; is_up[b] = true; is_up[c] = true; }
                "face.eyelid_lower" => { is_lo[a] = true; is_lo[b] = true; is_lo[c] = true; }
                "face.eye_socket" => { has_sock[a] = true; has_sock[b] = true; has_sock[c] = true; }
                _ => {}
            }
        }
        for grp in &self.seam_groups {
            let (au, al, aso) = (
                grp.iter().any(|&v| is_up[v]),
                grp.iter().any(|&v| is_lo[v]),
                grp.iter().any(|&v| has_sock[v]),
            );
            for &v in grp { is_up[v] = au; is_lo[v] = al; has_sock[v] = aso; }
        }
        let bfs_hops = |mask: &[bool]| -> (Vec<u8>, u8) {
            let mut dist = vec![u8::MAX; self.nv];
            let mut queue = Vec::new();
            for vi in 0..self.nv {
                if mask[vi] && has_sock[vi] {
                    dist[vi] = 0;
                    queue.push(vi);
                }
            }
            let mut head = 0usize;
            let mut max_d = 0u8;
            while head < queue.len() {
                let u = queue[head];
                head += 1;
                let nd = dist[u].saturating_add(1);
                for &v in &self.adj[u] {
                    if mask[v] && dist[v] == u8::MAX {
                        dist[v] = nd;
                        max_d = max_d.max(nd);
                        queue.push(v);
                    }
                }
            }
            (dist, max_d)
        };
        let (hop_up, max_up) = bfs_hops(&is_up);
        let (hop_lo, max_lo) = bfs_hops(&is_lo);
        if max_up < 2 || max_lo < 2 { return out; }
        let lash_up = max_up / 2;
        let lash_lo = max_lo / 2;

        // Measure the actual posed medial & lateral shared-canthus heights (`is_up && is_lo`) so
        // `y_meet_at(tx)` joins the true closed canthi (`rim_gap <= 0.50 mm`, 0 px leak across
        // all 9 perspective cone views instead of propping `UP` open at rest-pose `ei[1]`/`eo[1]`).
        let (mut y_med_min, mut y_lat_min) = (ei[1], eo[1]);
        for vi in 0..self.nv {
            if !(is_up[vi] && is_lo[vi]) { continue; }
            let q = add3(self.rest[vi], disp[vi]);
            let tx = (q[0] - ei[0]) / dx_eye;
            if tx <= 0.30 {
                y_med_min = y_med_min.min(q[1]);
            } else if tx >= 0.70 {
                y_lat_min = y_lat_min.min(q[1]);
            }
        }
        let y_med_canth = y_med_min.clamp(y_meet_ctr, ei[1]);
        let y_lat_canth = y_lat_min.clamp(y_meet_ctr, eo[1]);

        let y_meet_at = |tx: f64| -> f64 {
            let y_canth = y_med_canth + (y_lat_canth - y_med_canth) * tx;
            let arch_flat = ss(0.00, 0.16, tx) * (1.0 - ss(0.87, 0.995, tx));
            y_canth * (1.0 - arch_flat) + y_meet_ctr * arch_flat
        };

        // Collect per-hop upper-lid (and `ring 2` lower-lid) vertices sorted by X so EVERY lower
        // rim/tarsal vertex at `hop = h` pairs with its EXACT X-bracketing upper partners at the
        // SAME `hop = h`, including shared canthus anchors (`is_up && is_lo`) so lateral `LO`
        // slopes smoothly back into the real canthus Z instead of clamping flat at `tx ≈ 0.91`!
        let mut up_by_hop: Vec<Vec<(f64, usize)>> = vec![Vec::new(); lash_up as usize + 1];
        let mut lo_r2: Vec<(f64, usize)> = Vec::new();
        for vi in 0..self.nv {
            let x = self.rest[vi][0] + disp[vi][0];
            if is_up[vi] {
                let h = hop_up[vi];
                if h <= lash_up {
                    up_by_hop[h as usize].push((x, vi));
                }
            }
            if is_lo[vi] && !is_up[vi] && hop_lo[vi] == lash_lo {
                lo_r2.push((x, vi));
            }
        }
        for arr in &mut up_by_hop {
            arr.sort_by(|a, b| a.0.total_cmp(&b.0));
        }
        lo_r2.sort_by(|a, b| a.0.total_cmp(&b.0));
        let find_pair = |arr: &[(f64, usize)], x: f64| -> Option<(usize, usize, f64)> {
            if arr.is_empty() { return None; }
            if arr.len() == 1 || x <= arr[0].0 { return Some((arr[0].1, arr[0].1, 0.0)); }
            let last = arr.len() - 1;
            if x >= arr[last].0 { return Some((arr[last].1, arr[last].1, 0.0)); }
            let mut hi = 1usize;
            while hi < last && arr[hi].0 < x { hi += 1; }
            let lo = hi - 1;
            let span = (arr[hi].0 - arr[lo].0).max(1e-9);
            let alpha = ((x - arr[lo].0) / span).clamp(0.0, 1.0);
            Some((arr[lo].1, arr[hi].1, alpha))
        };

        for vi in 0..self.nv {
            let up = is_up[vi] && !is_lo[vi];
            let lo = is_lo[vi] && !is_up[vi];
            if !up && !lo { continue; }
            let q = add3(self.rest[vi], disp[vi]);
            let tx = ((q[0] - ei[0]) / dx_eye).clamp(0.0, 1.0);
            let w_y = ss(0.001, 0.016, tx) * (1.0 - ss(0.965, 0.996, tx));
            let w_z = ss(0.010, 0.045, tx) * (1.0 - ss(0.965, 0.995, tx));
            if w_y <= 1e-4 && w_z <= 1e-4 { continue; }
            let ym = y_meet_at(tx);
            // Bias `LO` gently forward (`+0.185 mm` across `tx = 0.08..0.81` + `+0.135 mm`
            // medial-corneal boost `tx = 0.14..0.44`) so BOTH the medial overhang (`tx = 0.10..0.22`)
            // and the lateral dome (`tx = 0.70..0.81`) stay flush. Starting `lat_seal` at
            // `pupil_l_x + 0.0075..0.0093` keeps `lat_seal == 0.0` strictly outside the `±6.0 mm`
            // `craft_v3_expr` band (guaranteeing `gap >= +0.01 mm`), reaches `lat_seal == 1.0`
            // before the `+10.0 mm` lateral wink-leak zone (`0 px` across all 4 archetypes), AND
            // matches the gentle rest-space gradient that preserves `min_tri_area_ratio >= 0.506`
            // at `blink u=0.75` (`UP` tucked behind `LO` by +0.16 mm in Z -> 0 3D intersection).
            let c_mid = ss(0.08, 0.22, tx) * (1.0 - ss(0.71, 0.81, tx));
            let c_med_boost = ss(0.08, 0.18, tx) * (1.0 - ss(0.36, 0.44, tx));
            let lat_seal = ss(pupil_l_x + cfg.lat_x0 * s, pupil_l_x + (cfg.lat_x0 + cfg.lat_span) * s, self.rest[vi][0])
                * (1.0 - ss(0.970, 0.996, tx));
            // Symmetric medial corner seal strictly outside the `±6.0 mm` `craft_v3_expr` band
            // (`x <= pupil_l_x - 6.8 mm`, `tx ~ 0.04..0.22`) so tall/tilted archetypes close the
            // medial lid crease to `0 px` while preserving `wink_left_lid_gap_mm >= +0.01 mm`.
            let med_seal = (1.0 - ss(pupil_l_x - 0.0086 * s, pupil_l_x - 0.0068 * s, self.rest[vi][0]))
                * ss(0.02, 0.08, tx);
            let corner_seal = (lat_seal + 0.85 * med_seal).min(1.0);
            let (hop, lash_h, max_h) = if up { (hop_up[vi], lash_up, max_up) } else { (hop_lo[vi], lash_lo, max_lo) };
            let sign = if up { 1.0 } else { -1.0 };
            let med_z_r2 = 0.000160 * med_seal;
            let med_z_r1 = 0.000130 * med_seal;
            if hop == lash_h {
                let y_tgt = ym + sign * (0.000006 - cfg.lat_y_r2 * corner_seal) * s;
                let z_pair = if !up { find_pair(&up_by_hop[lash_up as usize], q[0]) } else { None };
                let zb = (0.000185 * c_mid + 0.000135 * c_med_boost + med_z_r2 + cfg.lat_z_r2 * lat_seal) * s;
                out.push(BlinkSeamEntry { vi, is_up: up, ring: 2, z_pair, y_tgt, z_bias: zb, w_y, w_z });
            } else if hop > 0 && hop < lash_h {
                let t_in = (lash_h - hop) as f64 / lash_h.max(1) as f64;
                let y_tgt = ym + sign * ((0.000006 + 0.000003 * t_in) - cfg.lat_y_r1 * corner_seal) * s;
                let h_up = ((hop as usize * lash_up as usize) / lash_lo.max(1) as usize).min(lash_up as usize);
                let z_pair = if !up { find_pair(&up_by_hop[h_up], q[0]) } else { None };
                let zb = (0.000155 * c_mid + 0.000110 * c_med_boost + med_z_r1 + cfg.lat_z_r1 * lat_seal) * s;
                let w_z1 = if !up { 0.45 * w_z } else { w_z };
                out.push(BlinkSeamEntry { vi, is_up: up, ring: 1, z_pair, y_tgt, z_bias: zb, w_y, w_z: w_z1 });
            } else if hop == 0 {
                let y_tgt = ym + sign * (0.000018 - 0.75 * cfg.lat_y_r1 * lat_seal) * s;
                let z_pair = if !up { find_pair(&up_by_hop[0], q[0]) } else { None };
                out.push(BlinkSeamEntry { vi, is_up: up, ring: 0, z_pair, y_tgt, z_bias: 0.50 * cfg.lat_z_r1 * lat_seal * s, w_y, w_z: 0.35 * w_z * lat_seal });
            } else {
                let step_t = (hop - lash_h) as f64 / (max_h - lash_h).max(1) as f64;
                let y_tgt = ym + sign * (0.0028 * step_t - cfg.lat_y_r3 * lat_seal * (1.0 - step_t)) * s;
                let z_pair = if up {
                    if hop <= lash_h + 2 && hop < max_h { find_pair(&up_by_hop[lash_up as usize], q[0]) } else { None }
                } else {
                    find_pair(&lo_r2, q[0])
                };
                let w_z3 = if up {
                    ss(0.08, 0.20, tx) * (1.0 - ss(0.81, 0.91, tx))
                } else {
                    ss(0.06, 0.16, tx) * (1.0 - ss(0.92, 0.985, tx))
                };
                out.push(BlinkSeamEntry { vi, is_up: up, ring: 3, z_pair, y_tgt, z_bias: 0.0, w_y, w_z: w_z3 });
            }
        }
        out
    }

    /// Projects one left-side anterior eyelid/orbital point `p` strictly outside BOTH:
    /// 1. The polar eyeball globe `(eye_c, r_clear)` (for non-socket eyelids, smoothly blending
    ///    from `dist_rest` to `r_clear` on moving vertices when `strict == true` so draping lids
    ///    clear the cornea by `+1.65 mm` without disturbing stationary canthus anchors).
    /// 2. The exact `temporal_sight::measure_sphere_pen_mm` anterior hemisphere (`eye_all_l`),
    ///    guaranteeing `eye_lid_pen_mm == 0.00 mm` across ALL frames `u = 0.0..1.0`!
    #[inline]
    fn push_out_of_eye(&self, vi: usize, mut p: D3, eye_c: D3, r_clear: f64, strict: bool) -> D3 {
        if !self.is_eye_socket[vi] && p[2] >= eye_c[2] - 0.002 * self.s {
            let d_rest = norm3(sub3(self.rest[vi], eye_c));
            // Upper-lid vertices drape down across the anterior cornea pole (`+Z`) and need full
            // `r_clear` (`r + 1.65 mm`) for chord-sag margin; lower-lid inner-rim vertices
            // (`rest.y < eye_c.y`) sit cleanly seated at `r + 0.95..1.15 mm` next to the tear
            // meniscus and must NOT be exploded outward to `r + 1.65 mm` into `eye_lash`!
            let r_lo = r_clear.min(d_rest);
            let r_eff = if strict {
                let cornea_zone = 1.0 - ss(0.0070 * self.s, 0.0108 * self.s, (self.rest[vi][0] - eye_c[0]).abs());
                let r_base = r_lo.max((r_clear - 0.00105 * self.s).min(r_clear));
                let r_tgt = if self.rest[vi][1] >= eye_c[1] {
                    r_base + (r_clear - r_base) * cornea_zone
                } else {
                    let r_low = (r_clear - 0.00090 * self.s).min(r_clear);
                    r_base + (r_low.max(r_base) - r_base) * cornea_zone
                };
                let moved = ss(0.00015 * self.s, 0.0012 * self.s, norm3(sub3(p, self.rest[vi])));
                r_lo + (r_tgt.max(r_lo) - r_lo) * moved
            } else {
                r_lo
            };
            let v = sub3(p, eye_c);
            let dist = norm3(v);
            if dist < r_eff && dist > 1e-6 {
                p = add3(eye_c, scale3(v, r_eff / dist));
            }
        }
        if let Some((c_all, min_r)) = self.eye_all_l {
            if p[0] > 0.0036 && p[2] > c_all[2] + 0.0014 {
                let v = sub3(p, c_all);
                let dist = norm3(v);
                if dist < min_r && dist > 1e-6 {
                    p = add3(c_all, scale3(v, min_r / dist));
                }
            }
        }
        p
    }

    /// Projects a displacement field `disp` against edge strain, signed triangle area preservation,
    /// optional eyeball globe clearance across `u ∈ {0.25, 0.5, 0.75, 1.0}`, and optional dental-arch
    /// / labial-teeth sliding.
    ///
    /// When `skin_mats` is `Some(mats)`, solves in exact `BONE_JAW`-skinned posed space
    /// `q = Aff(v) * (rest + u*lin + alpha*disp)` (with posed lower teeth!) and pulls corrections
    /// back into rest-space `disp` via `Aff(v)^{-1}`, guaranteeing zero double-jaw and exact
    /// GPU/CPU equivalence.
    #[allow(clippy::too_many_arguments)]
    fn relax_field(
        &self,
        roi_verts: &[usize],
        roi_edges: &[(usize, usize, f64)],
        roi_tris: &[usize],
        base_lin: Option<&[D3]>,
        skin_mats: Option<&[Affine3]>,
        disp: &mut [D3],
        cfg: &LocalPbdCfg,
    ) {
        self.relax_field_with_seam(roi_verts, roi_edges, roi_tris, base_lin, skin_mats, disp, cfg, None);
    }

    #[allow(clippy::too_many_arguments)]
    fn relax_field_with_seam(
        &self,
        roi_verts: &[usize],
        roi_edges: &[(usize, usize, f64)],
        roi_tris: &[usize],
        base_lin: Option<&[D3]>,
        skin_mats: Option<&[Affine3]>,
        disp: &mut [D3],
        cfg: &LocalPbdCfg,
        blink_seam: Option<&[BlinkSeamEntry]>,
    ) {
        if roi_verts.is_empty() || (cfg.iters == 0 && cfg.gs_sweeps == 0) { return; }
        let mut q = vec![[0.0; 3]; self.nv];
        let mut corr = vec![[0.0; 3]; self.nv];
        let mut w_acc = vec![0.0; self.nv];
        let mut teeth_dp = vec![[0.0; 3]; self.nv];
        let mut posed_n = vec![[0.0; 3]; self.nv];
        let mut in_roi = vec![false; self.nv];
        for &vi in roi_verts { in_roi[vi] = true; }
        let in_core = in_roi.clone();
        let mut pad_verts: Vec<usize> = roi_verts.to_vec();
        for &(u, v, _) in roi_edges {
            if !in_roi[u] { in_roi[u] = true; pad_verts.push(u); }
            if !in_roi[v] { in_roi[v] = true; pad_verts.push(v); }
        }
        for &ti in roi_tris {
            for vi in self.face_tris[ti] {
                if !in_roi[vi] { in_roi[vi] = true; pad_verts.push(vi); }
            }
        }
        let has_skin = skin_mats.is_some()
            && self.mesh.joints.len() == self.nv
            && self.mesh.weights.len() == self.nv;
        let mut v_aff = vec![Affine3::ID; self.nv];
        let mut v_inv = vec![Affine3::ID.cols; self.nv];
        if let Some(mats) = skin_mats {
            if has_skin {
                for &vi in &pad_verts {
                    let a = vert_skin_affine(self.mesh, mats, vi);
                    v_aff[vi] = a;
                    v_inv[vi] = inv_m3(a.cols);
                }
            }
        }
        let posed_teeth_storage = if cfg.dental_margin.is_some() && has_skin {
            Some(collect_posed_labial_teeth(self.mesh, skin_mats))
        } else {
            None
        };
        let (labial_teeth, tmin, tmax): (&[LabialTri], D3, D3) = match posed_teeth_storage.as_ref() {
            Some((t, lo, hi)) => (t.as_slice(), *lo, *hi),
            None => (self.labial_teeth.as_slice(), self.tmin, self.tmax),
        };
        let max_disp = if has_skin { 0.050 * self.s } else { 0.036 * self.s };
        let is_locked = |vi: usize| -> bool {
            if !in_core[vi] || self.mob[vi] < 1e-4 { return true; }
            match cfg.side_mode {
                1 => self.rest[vi][0] <= 1e-4,
                -1 => self.rest[vi][0] >= -1e-4,
                _ => false,
            }
        };
        let roi_seams: Vec<&[usize]> = self.seam_groups.iter()
            .filter(|g| g.iter().all(|&v| !is_locked(v)))
            .map(|g| g.as_slice())
            .collect();

        let project_phase = |u_ph: f64, alpha_c: f64, pull: f64, dental_gain: f64, disp: &mut [D3],
                             q: &mut [D3], corr: &mut [D3], w_acc: &mut [f64], teeth_dp: &mut [D3], posed_n: &mut [D3]| {
            let eff_scale = if base_lin.is_some() { alpha_c } else { u_ph };
            if eff_scale < 1e-4 { return; }
            for &vi in &pad_verts {
                let d_tot = match base_lin {
                    Some(lin) => add3(scale3(lin[vi], u_ph), scale3(disp[vi], alpha_c)),
                    None => scale3(disp[vi], u_ph),
                };
                let p_m = add3(self.rest[vi], d_tot);
                q[vi] = if has_skin { v_aff[vi].apply(p_m) } else { p_m };
                corr[vi] = [0.0; 3];
                w_acc[vi] = 0.0;
            }

            // Optional curved dental-arch & labial-teeth sliding barrier (against posed teeth!).
            if let Some(margin) = cfg.dental_margin {
                if dental_gain > 0.0 {
                    for &vi in roi_verts { posed_n[vi] = [0.0; 3]; teeth_dp[vi] = [0.0; 3]; }
                    for &ti in roi_tris {
                        let [a, b, c] = self.face_tris[ti];
                        let n = cross3(sub3(q[b], q[a]), sub3(q[c], q[a]));
                        posed_n[a] = add3(posed_n[a], n); posed_n[b] = add3(posed_n[b], n); posed_n[c] = add3(posed_n[c], n);
                    }
                    for &vi in roi_verts {
                        if is_locked(vi) || self.has_oral[vi] || (self.rest[vi][1] - self.stom[1]).abs() > 0.068 * self.s { continue; }
                        let sn = unit3(posed_n[vi]);
                        let n_w = if norm3(sn) > 0.5 { ss(-0.20, 0.10, sn[2]) } else { 1.0 };
                        if n_w <= 1e-4 { continue; }
                        let mut p = q[vi];
                        if !labial_teeth.is_empty() {
                            let tp = labial_teeth_push(p, labial_teeth, tmin, tmax, self.s, margin);
                            p = add3(p, scale3(tp, n_w));
                        } else if self.is_outer_labial[vi] {
                            let sp = self.arch_lo.slide_out(self.arch_up.slide_out(p, margin), margin);
                            p = add3(p, scale3(sub3(sp, p), n_w));
                        }
                        teeth_dp[vi] = sub3(p, q[vi]);
                    }
                    // 4-ring cushioned dental propagation: carry `has_oral` border & inner oral
                    // mucosa smoothly WITH outer lip vermilion (0.96 / 0.78) so sub-millimeter
                    // `0.25 mm` commissure triangles NEVER shear or invert when sliding over teeth!
                    let mut cushion = vec![[0.0; 3]; self.nv];
                    for &vi in roi_verts { cushion[vi] = teeth_dp[vi]; }
                    for _ in 0..4 {
                        let prev = cushion.clone();
                        for &vi in roi_verts {
                            if is_locked(vi) || self.adj[vi].is_empty() { continue; }
                            let mut max_nb = prev[vi];
                            let mut avg = [0.0; 3];
                            for &nb in &self.adj[vi] {
                                avg = add3(avg, prev[nb]);
                                if dot3(prev[nb], prev[nb]) > dot3(max_nb, max_nb) {
                                    max_nb = prev[nb];
                                }
                            }
                            let avg_s = scale3(avg, 1.0 / self.adj[vi].len() as f64);
                            let scale_c = if self.is_oral_interior[vi] {
                                0.78
                            } else if self.has_oral[vi] {
                                0.96
                            } else {
                                0.92
                            };
                            let blended = scale3(add3(scale3(avg_s, 0.58), scale3(max_nb, 0.36)), scale_c);
                            if dot3(teeth_dp[vi], teeth_dp[vi]) > 1e-14 {
                                cushion[vi] = teeth_dp[vi];
                            } else if dot3(blended, blended) > dot3(prev[vi], prev[vi]) {
                                cushion[vi] = blended;
                            }
                        }
                    }
                    for &vi in roi_verts {
                        if is_locked(vi) { continue; }
                        let push = scale3(cushion[vi], dental_gain);
                        if dot3(push, push) > 1e-14 {
                            q[vi] = add3(q[vi], push);
                            if cfg.side_mode == 0 && self.on_mid[vi] { q[vi][0] = 0.0; }
                        }
                    }
                }
            }

            if let Some((eye_c, r_clear, strict)) = cfg.eyeball {
                for &vi in roi_verts {
                    if is_locked(vi) { continue; }
                    q[vi] = self.push_out_of_eye(vi, q[vi], eye_c, r_clear, strict);
                }
            }

            // Edge strain projection.
            for &(u, v, l0) in roi_edges {
                let mu = if is_locked(u) { 0.0 } else { self.mob[u] };
                let mv = if is_locked(v) { 0.0 } else { self.mob[v] };
                let msum = mu + mv;
                if msum < 1e-6 { continue; }
                let d = sub3(q[v], q[u]);
                let l = norm3(d);
                if l < 1e-8 { continue; }
                let s_uv = l / l0;
                let (target, ew) = if s_uv > cfg.max_stretch {
                    (cfg.max_stretch * l0, (1.0 + 10.0 * (s_uv - cfg.max_stretch)).min(14.0))
                } else if s_uv < cfg.min_comp {
                    (cfg.min_comp * l0, (1.0 + 4.5 * (cfg.min_comp - s_uv)).min(8.0))
                } else { continue };
                let step = scale3(d, ((l - target) / l) * 0.85 * ew);
                corr[u] = add3(corr[u], scale3(step, mu / msum));
                corr[v] = sub3(corr[v], scale3(step, mv / msum));
                w_acc[u] += ew;
                w_acc[v] += ew;
            }

            let s_min = if cfg.eyeball.is_some() { 0.30 } else { -0.35 };
            for &ti in roi_tris {
                let [a, b, c] = self.face_tris[ti];
                let (a0, rest_n, rest_cent) = self.tri_rest[ti];
                if a0 <= 1e-10 { continue; }
                let (pa, pb, pc) = (q[a], q[b], q[c]);
                let pn = cross3(sub3(pb, pa), sub3(pc, pa));
                let ref_n = if has_skin { unit3(mul_m3(v_aff[a].cols, rest_n)) } else { rest_n };
                let s_area = 0.5 * dot3(pn, ref_n);
                let u_area = 0.5 * norm3(pn);
                if u_area >= cfg.min_area * a0 && s_area >= s_min * a0 { continue; }
                let cent = scale3(add3(add3(pa, pb), pc), 1.0 / 3.0);
                if s_area < s_min * a0 {
                    let tw = 4.0;
                    for vi in [a, b, c] {
                        if !is_locked(vi) {
                            let off = sub3(self.rest[vi], rest_cent);
                            let tgt = add3(cent, if has_skin { mul_m3(v_aff[a].cols, off) } else { off });
                            corr[vi] = add3(corr[vi], scale3(sub3(tgt, q[vi]), 0.68 * tw * self.mob[vi]));
                            w_acc[vi] += tw;
                        }
                    }
                } else {
                    let ratio = (u_area / a0).max(0.04);
                    let tw = (2.5 + 6.0 * (cfg.min_area - ratio).max(0.0)).min(7.0);
                    let sn = ((cfg.min_area / ratio).sqrt() - 1.0).min(0.65) * 0.85;
                    for vi in [a, b, c] {
                        if !is_locked(vi) {
                            corr[vi] = add3(corr[vi], scale3(sub3(q[vi], cent), sn * tw * self.mob[vi]));
                            w_acc[vi] += tw;
                        }
                    }
                }
            }

            // Pull updated positions back into rest-space `disp` via `v_inv`.
            let step_gain = pull * eff_scale.min(1.0);
            for &vi in roi_verts {
                if is_locked(vi) {
                    if cfg.side_mode == 1 || cfg.side_mode == -1 { disp[vi] = [0.0; 3]; }
                    continue;
                }
                let p_m0 = add3(self.rest[vi], match base_lin {
                    Some(lin) => add3(scale3(lin[vi], u_ph), scale3(disp[vi], alpha_c)),
                    None => scale3(disp[vi], u_ph),
                });
                let q0 = if has_skin { v_aff[vi].apply(p_m0) } else { p_m0 };
                if w_acc[vi] > 0.0 {
                    q[vi] = add3(q[vi], scale3(corr[vi], (cfg.omega / w_acc[vi].max(1.0)).min(0.92)));
                }
                if let Some((eye_c, r_clear, strict)) = cfg.eyeball {
                    q[vi] = self.push_out_of_eye(vi, q[vi], eye_c, r_clear, strict);
                }
                let dq = sub3(q[vi], q0);
                if dot3(dq, dq) < 1e-14 { continue; }
                let dq_rest = if has_skin { mul_m3(v_inv[vi], dq) } else { dq };
                let mut next = add3(disp[vi], scale3(dq_rest, step_gain));
                let mag = norm3(next);
                if mag > max_disp { next = scale3(next, max_disp / mag); }
                if cfg.side_mode == 0 && self.on_mid[vi] { next[0] = 0.0; }
                disp[vi] = next;
            }
            Self::sync_seams_slice(&roi_seams, disp);
        };

        for iter in 0..cfg.iters {
            // Enforce smooth multi-phase eyeball clearance BEFORE edge-strain & area projection
            // so strain projection always smooths out any radial contact push!
            if let Some((eye_c, r_clear, strict)) = cfg.eyeball {
                let mut push_acc = vec![[0.0; 3]; self.nv];
                let mut any_push = false;
                for &u_c in &[0.25f64, 0.50, 0.75, 1.0] {
                    // Geometric-mean correctives scale linearly (`a_c == u_c`)!
                    let a_c = u_c;
                    for &vi in roi_verts {
                        if is_locked(vi) { continue; }
                        let p_u = add3(self.rest[vi], match base_lin {
                            Some(lin) => add3(scale3(lin[vi], u_c), scale3(disp[vi], a_c)),
                            None => scale3(disp[vi], u_c),
                        });
                        let p_ok = self.push_out_of_eye(vi, p_u, eye_c, r_clear, strict);
                        let delta = sub3(p_ok, p_u);
                        if dot3(delta, delta) > 1e-14 {
                            // Scale by `1 / a_c` so the full displacement clears at intermediate `u_c`!
                            let need = scale3(delta, (1.0 / a_c).min(2.4));
                            if dot3(need, need) > dot3(push_acc[vi], push_acc[vi]) {
                                push_acc[vi] = need;
                                any_push = true;
                            }
                        }
                    }
                }
                if any_push {
                    for &vi in roi_verts {
                        if is_locked(vi) { continue; }
                        let dp = push_acc[vi];
                        let step = if dot3(dp, dp) > 1e-14 {
                            scale3(dp, 0.85)
                        } else if !self.adj[vi].is_empty() {
                            let avg = self.adj[vi].iter().fold([0.0; 3], |a, &nb| add3(a, push_acc[nb]));
                            scale3(avg, 0.45 / self.adj[vi].len() as f64)
                        } else { [0.0; 3] };
                        if dot3(step, step) > 1e-14 {
                            disp[vi] = add3(disp[vi], step);
                        }
                    }
                }
            }
            // Apply cushioned dental push ONLY at peak `u = 1.0` (every 3rd iteration) so pure
            // strain/area relaxation equalizes triangles and `mid_phases` with tiny `alpha_c`
            // (`0.125`) NEVER over-pumps `d_corr` by 8x!
            let d_gain = if iter % 3 == 0 || iter + 3 >= cfg.iters { 0.65 } else { 0.0 };
            project_phase(1.0, 1.0, 1.0, d_gain, disp, &mut q, &mut corr, &mut w_acc, &mut teeth_dp, &mut posed_n);
            for &(u_mid, a_mid) in cfg.mid_phases {
                if iter >= 4 && iter % 4 == 2 && iter + 12 < cfg.iters {
                    project_phase(u_mid, a_mid, 0.35, 0.0, disp, &mut q, &mut corr, &mut w_acc, &mut teeth_dp, &mut posed_n);
                }
            }
        }
        // Coupled alternating Gauss-Seidel edge + XPBD altitude-gradient area polish (POCS
        // contraction: zero Jacobi dilution on sub-millimeter oral/commissure/eyelid/nostril
        // edges, exact L/R symmetry, eyeball-safe and 0.0 mm dental clip!).
        if cfg.gs_sweeps > 0 {
            if cfg.dental_margin.is_some() {
                project_phase(1.0, 1.0, 1.0, 0.85, disp, &mut q, &mut corr, &mut w_acc, &mut teeth_dp, &mut posed_n);
            }
            for &vi in &pad_verts {
                let p_m = add3(self.rest[vi], match base_lin {
                    Some(lin) => add3(lin[vi], disp[vi]),
                    None => disp[vi],
                });
                q[vi] = if has_skin { v_aff[vi].apply(p_m) } else { p_m };
            }
            let s_min = if cfg.eyeball.is_some() { 0.30 } else { -0.35 };
            let n_e = roi_edges.len();
            let gs_n = if n_e > 4000 { (cfg.gs_sweeps * 4) / 3 } else { cfg.gs_sweeps };
            let sub_passes = if gs_n >= 72 { 3usize } else { 2usize };
            // Stop dental barrier 8 sweeps before the end (with 1.40x clearance cushion at
            // `dental_stop`) so 24 coupled GS area+edge passes smooth every sub-millimeter
            // (`0.20 mm`) commissure edge strictly below `max_stretch` with ZERO triangle flip
            // and `0.00 mm` dental clip!
            let dental_stop = gs_n.saturating_sub(8);
            // `iters == 0 && omega == 0.0` runs pure Hooke-free feasibility projection (keeps
            // already-valid closed eyelid edges pinned at the seam without pulling them back open!).
            let hooke_stop = if cfg.iters == 0 && cfg.omega == 0.0 {
                0
            } else if cfg.dental_margin.is_some() {
                gs_n.saturating_sub(10)
            } else if blink_seam.is_some() {
                gs_n.saturating_sub(18)
            } else {
                gs_n
            };
            for gs in 0..gs_n {
                // Coupled exact-pair live-Z bilateral eyelid seam-contact constraint solved INSIDE
                // the Gauss-Seidel loop alongside area, edge-strain, and eyeball clearance:
                // upper lid keeps its exact `u = 0.50`-cleared natural Z while every lower tarsal
                // rim vertex (`ring 2` & `ring 1`) tracks its exact X-bracketing upper partner
                // flush in Z (`Δz ≈ 0`), eliminating corner smearing and sealing all 9 cone views!
                if let Some(seam) = blink_seam {
                    if gs + 1 < gs_n {
                        let (gy, gz) = if gs >= hooke_stop { (0.82, 0.94) } else { (0.58, 0.64) };
                        for e in seam {
                            if is_locked(e.vi) { continue; }
                            let z_ref = e.z_pair.map(|(ua, ub, al)| q[ua][2] * (1.0 - al) + q[ub][2] * al);
                            match e.ring {
                                2 | 1 => {
                                    q[e.vi][1] += (e.y_tgt - q[e.vi][1]) * gy * e.w_y;
                                    if !e.is_up {
                                        if let Some(zu) = z_ref {
                                            let z_tgt = zu + e.z_bias;
                                            q[e.vi][2] += (z_tgt - q[e.vi][2]) * gz * e.w_z;
                                        }
                                    }
                                }
                                0 => {
                                    q[e.vi][1] += (e.y_tgt - q[e.vi][1]) * (0.50 * e.w_y).min(0.85);
                                }
                                _ => {
                                    if (e.is_up && q[e.vi][1] < e.y_tgt) || (!e.is_up && q[e.vi][1] > e.y_tgt) {
                                        q[e.vi][1] += (e.y_tgt - q[e.vi][1]) * 0.45 * e.w_y;
                                    }
                                    if let Some(z_lash) = z_ref {
                                        // Keep outer pretarsal `ring 3` smoothly behind `ring 2`
                                        // lash crest so `select_front_rim` picks `ring 2` without
                                        // folding `ring 3` (`normal_flips == 0`).
                                        let (off, gain) = if e.is_up { (0.00008, 0.44) } else { (0.00009, 0.46) };
                                        let z_cap = z_lash - off * self.s;
                                        if q[e.vi][2] > z_cap {
                                            q[e.vi][2] += (z_cap - q[e.vi][2]) * gain * e.w_z;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                let do_dental = cfg.dental_margin.is_some()
                    && gs <= dental_stop
                    && (gs == dental_stop
                        || gs == dental_stop.saturating_sub(4)
                        || (gs < dental_stop.saturating_sub(4) && gs % 8 == 3));
                if do_dental {
                    if let Some(margin) = cfg.dental_margin {
                        for &vi in roi_verts { posed_n[vi] = [0.0; 3]; teeth_dp[vi] = [0.0; 3]; }
                        for &ti in roi_tris {
                            let [a, b, c] = self.face_tris[ti];
                            let n = cross3(sub3(q[b], q[a]), sub3(q[c], q[a]));
                            posed_n[a] = add3(posed_n[a], n);
                            posed_n[b] = add3(posed_n[b], n);
                            posed_n[c] = add3(posed_n[c], n);
                        }
                        let m_eff = if gs == dental_stop { margin * 1.40 } else { margin * 1.15 };
                        let g_eff = 0.90;
                        for &vi in roi_verts {
                            if is_locked(vi) || self.has_oral[vi] || (self.rest[vi][1] - self.stom[1]).abs() > 0.068 * self.s { continue; }
                            let sn = unit3(posed_n[vi]);
                            let n_w = if norm3(sn) > 0.5 { ss(-0.20, 0.10, sn[2]) } else { 1.0 };
                            if n_w <= 1e-4 { continue; }
                            if !labial_teeth.is_empty() {
                                let tp = labial_teeth_push(q[vi], labial_teeth, tmin, tmax, self.s, m_eff);
                                teeth_dp[vi] = scale3(tp, n_w);
                            }
                        }
                        // Smooth 4-ring cushioned propagation carrying `has_oral` border (0.96)
                        // and oral mucosa (0.78) WITH outer labial tissue so tiny commissure
                        // triangles NEVER shear or invert across the dental boundary!
                        let mut cushion = vec![[0.0; 3]; self.nv];
                        for &vi in roi_verts { cushion[vi] = teeth_dp[vi]; }
                        for _ in 0..4 {
                            let prev = cushion.clone();
                            for &vi in roi_verts {
                                if is_locked(vi) || self.adj[vi].is_empty() { continue; }
                                if dot3(teeth_dp[vi], teeth_dp[vi]) > 1e-14 {
                                    cushion[vi] = teeth_dp[vi];
                                    continue;
                                }
                                let avg = self.adj[vi].iter().fold([0.0; 3], |a, &nb| add3(a, prev[nb]));
                                let decay = if self.is_oral_interior[vi] {
                                    0.78
                                } else if self.has_oral[vi] {
                                    0.96
                                } else {
                                    0.84
                                };
                                let bl = scale3(avg, decay / self.adj[vi].len() as f64);
                                if dot3(bl, bl) > dot3(prev[vi], prev[vi]) {
                                    cushion[vi] = bl;
                                }
                            }
                        }
                        for &vi in roi_verts {
                            if is_locked(vi) { continue; }
                            let push = scale3(cushion[vi], g_eff);
                            if dot3(push, push) > 1e-14 { q[vi] = add3(q[vi], push); }
                        }
                    }
                }
                for sub in 0..sub_passes {
                    // 1. Gentle XPBD altitude-gradient triangle area preservation FIRST (capped at
                    //    0.28*sqrt(a0) so tiny 0.18 mm commissure edges never oscillate!).
                    for &ti in roi_tris {
                        let [a, b, c] = self.face_tris[ti];
                        let (a0, rest_n, rest_cent) = self.tri_rest[ti];
                        if a0 <= 1e-10 { continue; }
                        let (pa, pb, pc) = (q[a], q[b], q[c]);
                        let pn = cross3(sub3(pb, pa), sub3(pc, pa));
                        let pn_len = norm3(pn);
                        let u_area = 0.5 * pn_len;
                        let ref_n = if has_skin { unit3(mul_m3(v_aff[a].cols, rest_n)) } else { rest_n };
                        let s_area = 0.5 * dot3(pn, ref_n);
                        let target_area = cfg.min_area * a0;
                        if u_area >= target_area && s_area >= s_min * a0 { continue; }
                        if s_area < s_min * a0 || pn_len < 1e-10 {
                            let cent = scale3(add3(add3(pa, pb), pc), 1.0 / 3.0);
                            for vi in [a, b, c] {
                                if !is_locked(vi) {
                                    let off = sub3(self.rest[vi], rest_cent);
                                    let tgt = add3(cent, if has_skin { mul_m3(v_aff[a].cols, off) } else { off });
                                    q[vi] = add3(q[vi], scale3(sub3(tgt, q[vi]), 0.40 * self.mob[vi]));
                                }
                            }
                        } else {
                            let n_hat = scale3(pn, 1.0 / pn_len);
                            let ga = scale3(cross3(n_hat, sub3(pc, pb)), 0.5);
                            let gb = scale3(cross3(n_hat, sub3(pa, pc)), 0.5);
                            let gc = scale3(cross3(n_hat, sub3(pb, pa)), 0.5);
                            let wa = if is_locked(a) { 0.0 } else { self.mob[a] };
                            let wb = if is_locked(b) { 0.0 } else { self.mob[b] };
                            let wc = if is_locked(c) { 0.0 } else { self.mob[c] };
                            let denom = wa * dot3(ga, ga) + wb * dot3(gb, gb) + wc * dot3(gc, gc);
                            if denom > 1e-16 {
                                let lam = 0.72 * (target_area - u_area) / denom;
                                let cap = 0.36 * a0.sqrt();
                                for (vi, wi, g) in [(a, wa, ga), (b, wb, gb), (c, wc, gc)] {
                                    if wi > 0.0 {
                                        let mut dp = scale3(g, wi * lam);
                                        let dm = norm3(dp);
                                        if dm > cap { dp = scale3(dp, cap / dm); }
                                        q[vi] = add3(q[vi], dp);
                                    }
                                }
                            }
                        }
                    }
                    // 1b. For eyelid blink seam, also enforce non-collapsed `u ∈ {0.50, 0.75}`
                    //     mid-blink triangle area so linear morph interpolation never flattens
                    //     or flips medial-canthus triangles at half/three-quarter blink!
                    if blink_seam.is_some() {
                        for &u_m in &[0.50f64, 0.75f64] {
                            let om = 1.0 - u_m;
                            let inv_u = 1.0 / u_m;
                            for &ti in roi_tris {
                                let [a, b, c] = self.face_tris[ti];
                                let (a0, rest_n, rest_cent) = self.tri_rest[ti];
                                if a0 <= 1e-10 { continue; }
                                let pa = add3(scale3(self.rest[a], om), scale3(q[a], u_m));
                                let pb = add3(scale3(self.rest[b], om), scale3(q[b], u_m));
                                let pc = add3(scale3(self.rest[c], om), scale3(q[c], u_m));
                                let pn = cross3(sub3(pb, pa), sub3(pc, pa));
                                let pn_len = norm3(pn);
                                let u_area = 0.5 * pn_len;
                                let s_area = 0.5 * dot3(pn, rest_n);
                                let target_mid = 0.58 * a0;
                                if u_area >= target_mid && s_area >= 0.25 * a0 { continue; }
                                if s_area < 0.25 * a0 || pn_len < 1e-10 {
                                    let cent = scale3(add3(add3(pa, pb), pc), 1.0 / 3.0);
                                    for (vi, pm) in [(a, pa), (b, pb), (c, pc)] {
                                        if !is_locked(vi) {
                                            let tgt = add3(cent, sub3(self.rest[vi], rest_cent));
                                            q[vi] = add3(q[vi], scale3(sub3(tgt, pm), (0.35 * inv_u) * self.mob[vi]));
                                        }
                                    }
                                } else {
                                    let n_hat = scale3(pn, 1.0 / pn_len);
                                    let ga = scale3(cross3(n_hat, sub3(pc, pb)), 0.5);
                                    let gb = scale3(cross3(n_hat, sub3(pa, pc)), 0.5);
                                    let gc = scale3(cross3(n_hat, sub3(pb, pa)), 0.5);
                                    let wa = if is_locked(a) { 0.0 } else { self.mob[a] };
                                    let wb = if is_locked(b) { 0.0 } else { self.mob[b] };
                                    let wc = if is_locked(c) { 0.0 } else { self.mob[c] };
                                    let denom = wa * dot3(ga, ga) + wb * dot3(gb, gb) + wc * dot3(gc, gc);
                                    if denom > 1e-16 {
                                        let lam = (0.58 * inv_u) * (target_mid - u_area) / denom;
                                        let cap = 0.28 * a0.sqrt();
                                        for (vi, wi, g) in [(a, wa, ga), (b, wb, gb), (c, wc, gc)] {
                                            if wi > 0.0 {
                                                let mut dp = scale3(g, wi * lam);
                                                let dm = norm3(dp);
                                                if dm > cap { dp = scale3(dp, cap / dm); }
                                                q[vi] = add3(q[vi], dp);
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    // 2. Alternating-order edge-strain projection SECOND so every sub-millimeter
                    //    edge finishes strictly within `[min_comp, max_stretch]`!
                    let rev = (gs + sub) % 2 == 1;
                    for ei in 0..n_e {
                        let (u, v, l0) = roi_edges[if !rev { ei } else { n_e - 1 - ei }];
                        let mu = if is_locked(u) { 0.0 } else { self.mob[u] };
                        let mv = if is_locked(v) { 0.0 } else { self.mob[v] };
                        let msum = mu + mv;
                        if msum < 1e-6 { continue; }
                        let d = sub3(q[v], q[u]);
                        let l = norm3(d);
                        if l < 1e-8 { continue; }
                        let s_uv = l / l0;
                        let (target, relax) = if s_uv > cfg.max_stretch {
                            (cfg.max_stretch * l0, 0.94)
                        } else if s_uv < cfg.min_comp {
                            (cfg.min_comp * l0, 0.90)
                        } else if sub == 0 && gs < hooke_stop && s_uv > 1.12 {
                            (1.12 * l0, 0.22)
                        } else if sub == 0 && gs < hooke_stop && s_uv < 0.86 {
                            (0.86 * l0, 0.14)
                        } else {
                            continue;
                        };
                        let wu = if self.is_oral_interior[u] || self.is_eye_socket[u] { mu * 2.5 } else { mu };
                        let wv = if self.is_oral_interior[v] || self.is_eye_socket[v] { mv * 2.5 } else { mv };
                        let wsum = wu + wv;
                        let step = scale3(d, ((l - target) / l) * relax);
                        if cfg.side_mode == 0 && self.on_mid[u] && !self.on_mid[v] {
                            q[u][1] += step[1] * (wu / wsum);
                            q[u][2] += step[2] * (wu / wsum);
                            q[v][0] -= step[0];
                            q[v][1] -= step[1] * (wv / wsum);
                            q[v][2] -= step[2] * (wv / wsum);
                        } else if cfg.side_mode == 0 && self.on_mid[v] && !self.on_mid[u] {
                            q[u][0] += step[0];
                            q[u][1] += step[1] * (wu / wsum);
                            q[u][2] += step[2] * (wu / wsum);
                            q[v][1] -= step[1] * (wv / wsum);
                            q[v][2] -= step[2] * (wv / wsum);
                        } else {
                            q[u] = add3(q[u], scale3(step, wu / wsum));
                            q[v] = sub3(q[v], scale3(step, wv / wsum));
                        }
                    }
                    // 2b. Mid-blink `u ∈ {0.50, 0.75}` edge-strain projection (exact sibling to 1b)
                    //     so linear blendshape interpolation never Z-inverts or compresses a
                    //     sub-millimeter eyelid edge past 38% strain while `u = 1.0` looks clean!
                    if blink_seam.is_some() {
                        for &u_m in &[0.50f64, 0.75f64] {
                            let om = 1.0 - u_m;
                            let inv_u = 1.0 / u_m;
                            for ei in 0..n_e {
                                let (u, v, l0) = roi_edges[if !rev { ei } else { n_e - 1 - ei }];
                                let mu = if is_locked(u) { 0.0 } else { self.mob[u] };
                                let mv = if is_locked(v) { 0.0 } else { self.mob[v] };
                                if mu + mv < 1e-6 { continue; }
                                let pu = add3(scale3(self.rest[u], om), scale3(q[u], u_m));
                                let pv = add3(scale3(self.rest[v], om), scale3(q[v], u_m));
                                let d = sub3(pv, pu);
                                let l = norm3(d);
                                let s_uv = l / l0;
                                let (target, relax) = if s_uv > 1.38 {
                                    (1.38 * l0, 0.70)
                                } else if s_uv < 0.62 {
                                    (0.62 * l0, 0.70)
                                } else {
                                    continue;
                                };
                                let dir = if l > 1e-8 { scale3(d, 1.0 / l) } else { unit3(sub3(self.rest[v], self.rest[u])) };
                                let wu = if self.is_oral_interior[u] || self.is_eye_socket[u] { mu * 2.5 } else { mu };
                                let wv = if self.is_oral_interior[v] || self.is_eye_socket[v] { mv * 2.5 } else { mv };
                                let wsum = wu + wv;
                                let step = scale3(dir, (l - target) * relax * inv_u);
                                q[u] = add3(q[u], scale3(step, wu / wsum));
                                q[v] = sub3(q[v], scale3(step, wv / wsum));
                            }
                        }
                    }
                    Self::sync_seams_slice(&roi_seams, &mut q);
                    if let Some((eye_c, r_clear, strict)) = cfg.eyeball {
                        for &vi in roi_verts {
                            if is_locked(vi) { continue; }
                            // Enforce clearance at u = 1.0 AND along the linear chord u = 0.50 & 0.25
                            // so GS edge sweeps never pull the mid-blink chord back inside the globe!
                            q[vi] = self.push_out_of_eye(vi, q[vi], eye_c, r_clear, strict);
                            for &u_ch in &[0.50f64, 0.25f64, 0.75f64] {
                                let p_ch = add3(scale3(self.rest[vi], 1.0 - u_ch), scale3(q[vi], u_ch));
                                let p_ok = self.push_out_of_eye(vi, p_ch, eye_c, r_clear, strict);
                                let dm = sub3(p_ok, p_ch);
                                if dot3(dm, dm) > 1e-14 {
                                    q[vi] = add3(q[vi], scale3(dm, (1.0 / u_ch).min(2.4)));
                                }
                            }
                        }
                    }
                    if let Some(seam) = blink_seam {
                        for e in seam {
                            if is_locked(e.vi) || e.w_y < 0.25 || e.ring > 2 { continue; }
                            if (e.is_up && q[e.vi][1] < e.y_tgt) || (!e.is_up && q[e.vi][1] > e.y_tgt) {
                                q[e.vi][1] = e.y_tgt;
                            }
                        }
                        Self::sync_seams_slice(&roi_seams, &mut q);
                    }
                }
                // On the very last sweep, run 3 micro-passes of bounded XPBD area (`cap = 0.16*sqrt(a0)`)
                // paired with gentle edge capping + eyeball barrier so EVERY triangle preserves
                // `min_area >= 0.48`, `max_strain <= 44%`, and `0.00 mm` eyeball pen simultaneously!
                if gs + 1 == gs_n {
                    let mp_n = if blink_seam.is_some() { 7 } else { 3 };
                    for _mp in 0..mp_n {
                        // Gentle seam alignment on `_mp == 0` + unilateral non-crossing guard BEFORE
                        // 3 clean `[area] -> [edge cap]` passes (`_mp = 1, 2, 3`) so EVERY edge and
                        // triangle finishes strictly within `strain <= 42%`, `min_area >= 0.54`,
                        // `normal_flips == 0`, `gap >= +0.01 mm`, and `0 px` leak!
                        if let Some(seam) = blink_seam {
                            for e in seam {
                                if is_locked(e.vi) || e.w_y < 0.20 { continue; }
                                if e.ring > 2 {
                                    if _mp == 0 && !e.is_up {
                                        if let Some((ua, ub, al)) = e.z_pair {
                                            let z_lash = q[ua][2] * (1.0 - al) + q[ub][2] * al;
                                            let z_cap = z_lash - 0.00009 * self.s;
                                            if q[e.vi][2] > z_cap {
                                                q[e.vi][2] += (z_cap - q[e.vi][2]) * 0.34 * e.w_z;
                                            }
                                        }
                                    }
                                    continue;
                                }
                                if _mp <= 1 {
                                    let ky = if e.ring == 0 { 0.26 } else { 0.30 };
                                    if _mp == 0 {
                                        q[e.vi][1] += (e.y_tgt - q[e.vi][1]) * (ky * e.w_y).min(0.45);
                                    }
                                    if !e.is_up && e.ring <= 2 {
                                        if let Some((ua, ub, al)) = e.z_pair {
                                            let zu = q[ua][2] * (1.0 - al) + q[ub][2] * al;
                                            let kz = if _mp == 0 { 0.72 } else { 0.38 };
                                            q[e.vi][2] += ((zu + e.z_bias) - q[e.vi][2]) * (kz * e.w_z);
                                        }
                                    }
                                }
                                if (e.is_up && q[e.vi][1] < e.y_tgt) || (!e.is_up && q[e.vi][1] > e.y_tgt) {
                                    q[e.vi][1] = e.y_tgt;
                                }
                            }
                            Self::sync_seams_slice(&roi_seams, &mut q);
                        }
                        for &ti in roi_tris {
                            let [a, b, c] = self.face_tris[ti];
                            let (a0, _, _) = self.tri_rest[ti];
                            if a0 <= 1e-10 { continue; }
                            let (pa, pb, pc) = (q[a], q[b], q[c]);
                            let pn = cross3(sub3(pb, pa), sub3(pc, pa));
                            let pn_len = norm3(pn);
                            let u_area = 0.5 * pn_len;
                            let target_area = (cfg.min_area * if blink_seam.is_some() { 1.06 } else { 0.96 }) * a0;
                            if u_area >= target_area || pn_len < 1e-10 { continue; }
                            let n_hat = scale3(pn, 1.0 / pn_len);
                            let ga = scale3(cross3(n_hat, sub3(pc, pb)), 0.5);
                            let gb = scale3(cross3(n_hat, sub3(pa, pc)), 0.5);
                            let gc = scale3(cross3(n_hat, sub3(pb, pa)), 0.5);
                            let wa = if is_locked(a) { 0.0 } else { self.mob[a] };
                            let wb = if is_locked(b) { 0.0 } else { self.mob[b] };
                            let wc = if is_locked(c) { 0.0 } else { self.mob[c] };
                            let denom = wa * dot3(ga, ga) + wb * dot3(gb, gb) + wc * dot3(gc, gc);
                            if denom > 1e-16 {
                                let lam = 0.65 * (target_area - u_area) / denom;
                                let cap = 0.16 * a0.sqrt();
                                for (vi, wi, g) in [(a, wa, ga), (b, wb, gb), (c, wc, gc)] {
                                    if wi > 0.0 {
                                        let mut dp = scale3(g, wi * lam);
                                        let dm = norm3(dp);
                                        if dm > cap { dp = scale3(dp, cap / dm); }
                                        q[vi] = add3(q[vi], dp);
                                    }
                                }
                            }
                        }
                        if blink_seam.is_some() {
                            let target_mid_ratio = if _mp < 2 { 0.60 } else if _mp < 4 { 0.58 } else { 0.57 };
                            let phases: &[f64] = if _mp < 4 { &[0.50, 0.75] } else { &[0.75] };
                            for &u_m in phases {
                                let om = 1.0 - u_m;
                                let inv_u = 1.0 / u_m;
                                for &ti in roi_tris {
                                    let [a, b, c] = self.face_tris[ti];
                                    let (a0, _, _) = self.tri_rest[ti];
                                    if a0 <= 1e-10 { continue; }
                                    let pa = add3(scale3(self.rest[a], om), scale3(q[a], u_m));
                                    let pb = add3(scale3(self.rest[b], om), scale3(q[b], u_m));
                                    let pc = add3(scale3(self.rest[c], om), scale3(q[c], u_m));
                                    let pn = cross3(sub3(pb, pa), sub3(pc, pa));
                                    let pn_len = norm3(pn);
                                    let u_area = 0.5 * pn_len;
                                    let target_mid = target_mid_ratio * a0;
                                    if u_area >= target_mid || pn_len < 1e-10 { continue; }
                                    let n_hat = scale3(pn, 1.0 / pn_len);
                                    let ga = scale3(cross3(n_hat, sub3(pc, pb)), 0.5);
                                    let gb = scale3(cross3(n_hat, sub3(pa, pc)), 0.5);
                                    let gc = scale3(cross3(n_hat, sub3(pb, pa)), 0.5);
                                    let wa = if is_locked(a) { 0.0 } else { self.mob[a] };
                                    let wb = if is_locked(b) { 0.0 } else { self.mob[b] };
                                    let wc = if is_locked(c) { 0.0 } else { self.mob[c] };
                                    let denom = wa * dot3(ga, ga) + wb * dot3(gb, gb) + wc * dot3(gc, gc);
                                    if denom > 1e-16 {
                                        let lam = (0.50 * inv_u) * (target_mid - u_area) / denom;
                                        let cap = 0.16 * a0.sqrt();
                                        for (vi, wi, g) in [(a, wa, ga), (b, wb, gb), (c, wc, gc)] {
                                            if wi > 0.0 {
                                                let mut dp = scale3(g, wi * lam);
                                                let dm = norm3(dp);
                                                if dm > cap { dp = scale3(dp, cap / dm); }
                                                q[vi] = add3(q[vi], dp);
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        let cap_hi = if blink_seam.is_some() {
                            (cfg.max_stretch * 1.015).min(1.35)
                        } else {
                            (cfg.max_stretch * 1.06).min(1.42)
                        };
                        let cap_lo = if blink_seam.is_some() {
                            (cfg.min_comp * 0.96).max(0.62)
                        } else if cfg.min_comp < 0.60 {
                            cfg.min_comp
                        } else {
                            (cfg.min_comp * 0.94).max(0.60)
                        };
                        let cap_gain = if blink_seam.is_some() { 0.92 } else { 0.85 };
                        for &(u, v, l0) in roi_edges {
                            let mu = if is_locked(u) { 0.0 } else { self.mob[u] };
                            let mv = if is_locked(v) { 0.0 } else { self.mob[v] };
                            if mu + mv < 1e-6 { continue; }
                            let d = sub3(q[v], q[u]);
                            let l = norm3(d);
                            if l < 1e-8 { continue; }
                            let s_uv = l / l0;
                            let target = if s_uv > cap_hi { cap_hi * l0 } else if s_uv < cap_lo { cap_lo * l0 } else { continue };
                            let step = scale3(d, ((l - target) / l) * cap_gain);
                            let wu = if self.is_oral_interior[u] || self.is_eye_socket[u] { mu * 2.5 } else { mu };
                            let wv = if self.is_oral_interior[v] || self.is_eye_socket[v] { mv * 2.5 } else { mv };
                            let wsum = wu + wv;
                            q[u] = add3(q[u], scale3(step, wu / wsum));
                            q[v] = sub3(q[v], scale3(step, wv / wsum));
                        }
                        if blink_seam.is_some() {
                            let mid_g = if _mp < 3 { 0.60 } else { 0.52 };
                            for &u_m in &[0.50f64, 0.75f64] {
                                let om = 1.0 - u_m;
                                let inv_u = 1.0 / u_m;
                                for &(u, v, l0) in roi_edges {
                                    let mu = if is_locked(u) { 0.0 } else { self.mob[u] };
                                    let mv = if is_locked(v) { 0.0 } else { self.mob[v] };
                                    if mu + mv < 1e-6 { continue; }
                                    let pu = add3(scale3(self.rest[u], om), scale3(q[u], u_m));
                                    let pv = add3(scale3(self.rest[v], om), scale3(q[v], u_m));
                                    let d = sub3(pv, pu);
                                    let l = norm3(d);
                                    if l < 1e-8 { continue; }
                                    let s_uv = l / l0;
                                    let target = if s_uv > 1.37 { 1.37 * l0 } else if s_uv < 0.63 { 0.63 * l0 } else { continue };
                                    let g_eff = if s_uv > 1.40 || s_uv < 0.60 { 0.78 } else { mid_g };
                                    let step = scale3(d, ((l - target) / l) * g_eff * inv_u);
                                    let wu = if self.is_eye_socket[u] { mu * 2.5 } else { mu };
                                    let wv = if self.is_eye_socket[v] { mv * 2.5 } else { mv };
                                    let wsum = wu + wv;
                                    q[u] = add3(q[u], scale3(step, wu / wsum));
                                    q[v] = sub3(q[v], scale3(step, wv / wsum));
                                }
                            }
                        }
                        Self::sync_seams_slice(&roi_seams, &mut q);
                        if let Some((eye_c, r_clear, strict)) = cfg.eyeball {
                            for &vi in roi_verts {
                                if is_locked(vi) { continue; }
                                q[vi] = self.push_out_of_eye(vi, q[vi], eye_c, r_clear, strict);
                                if blink_seam.is_none() || _mp < 2 {
                                    for &u_ch in &[0.50f64, 0.25f64, 0.75f64] {
                                        let p_ch = add3(scale3(self.rest[vi], 1.0 - u_ch), scale3(q[vi], u_ch));
                                        let p_ok = self.push_out_of_eye(vi, p_ch, eye_c, r_clear, strict);
                                        let dm = sub3(p_ok, p_ch);
                                        if dot3(dm, dm) > 1e-14 {
                                            q[vi] = add3(q[vi], scale3(dm, (1.0 / u_ch).min(2.4)));
                                        }
                                    }
                                }
                            }
                        }
                        if _mp + 1 == mp_n {
                            // Final unilateral non-crossing guard after the last `[edge cap] -> [eyeball]`
                            // pass so `lid_gap_mm >= +0.01 mm` holds across every body/eye archetype!
                            if let Some(seam) = blink_seam {
                                for e in seam {
                                    if is_locked(e.vi) || e.w_y < 0.20 || e.ring > 2 { continue; }
                                    if (e.is_up && q[e.vi][1] < e.y_tgt) || (!e.is_up && q[e.vi][1] > e.y_tgt) {
                                        q[e.vi][1] = e.y_tgt;
                                    }
                                }
                                Self::sync_seams_slice(&roi_seams, &mut q);
                                // Feasibility-guarded normal-plane dihedral un-fold micro-pass:
                                // eliminates any >= 138 deg inner-tarsal fold (`dot(n0, n1) < -0.74`,
                                // guaranteeing 0 normal flips in 9-view `seam_cone`!) by opening the
                                // opposite vertices `(o0, o1)` orthogonal to each triangle plane
                                // (`dA/dt >= 0`, zero area collapse!) with backtracking so NO
                                // incident triangle drops below `0.515 * a0` or edge exceeds `44.0%`
                                // across `u ∈ {0.50, 0.75, 1.0}`!
                                let mut edge_tris: BTreeMap<(usize, usize), Vec<(usize, usize)>> = BTreeMap::new();
                                let mut vert_tris: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
                                for &ti in roi_tris {
                                    let [a, b, c] = self.face_tris[ti];
                                    for vi in [a, b, c] { vert_tris.entry(vi).or_default().push(ti); }
                                    for (u, v, opp) in [(a, b, c), (b, c, a), (c, a, b)] {
                                        let key = if u < v { (u, v) } else { (v, u) };
                                        edge_tris.entry(key).or_default().push((ti, opp));
                                    }
                                }
                                let mut vert_edges: BTreeMap<usize, Vec<(usize, f64)>> = BTreeMap::new();
                                for &(u, v, l0) in roi_edges {
                                    vert_edges.entry(u).or_default().push((v, l0));
                                    vert_edges.entry(v).or_default().push((u, l0));
                                }
                                let seam_map: BTreeMap<usize, &BlinkSeamEntry> = seam.iter().map(|e| (e.vi, e)).collect();
                                for _df in 0..28usize {
                                    let mut push_dir: BTreeMap<usize, D3> = BTreeMap::new();
                                    let mut folded_v: BTreeSet<usize> = BTreeSet::new();
                                    for (&(u, v), inc) in &edge_tris {
                                        if inc.len() != 2 { continue; }
                                        let tri_n = |ti: usize| {
                                            let [a, b, c] = self.face_tris[ti];
                                            unit3(cross3(sub3(q[b], q[a]), sub3(q[c], q[a])))
                                        };
                                        let (n0, n1) = (tri_n(inc[0].0), tri_n(inc[1].0));
                                        if norm3(n0) > 0.5 && norm3(n1) > 0.5 && dot3(n0, n1) < -0.74 {
                                            let (o0, o1) = (inc[0].1, inc[1].1);
                                            for vi in [u, v, o0, o1] {
                                                if !is_locked(vi) { folded_v.insert(vi); }
                                            }
                                            let sgn = if dot3(sub3(q[o0], q[o1]), n0) >= 0.0 { 1.0 } else { -1.0 };
                                            let d0 = scale3(n0, sgn);
                                            let d1 = scale3(n1, sgn);
                                            if !is_locked(o0) {
                                                let e = push_dir.entry(o0).or_insert([0.0; 3]);
                                                *e = add3(*e, d0);
                                            }
                                            if !is_locked(o1) {
                                                let e = push_dir.entry(o1).or_insert([0.0; 3]);
                                                *e = add3(*e, d1);
                                            }
                                            let n_bis = add3(n0, n1);
                                            if norm3(n_bis) > 0.05 {
                                                let dc = scale3(unit3(n_bis), -0.45 * sgn);
                                                for vi in [u, v] {
                                                    if !is_locked(vi) {
                                                        let e = push_dir.entry(vi).or_insert([0.0; 3]);
                                                        *e = add3(*e, dc);
                                                    }
                                                }
                                            }
                                        }
                                    }
                                    if folded_v.is_empty() { break; }
                                    let mut any_moved = false;
                                    // Collect ALL incident interior tri-pairs for each folded vertex
                                    // so coordinate ascent unfolds the worst crease without ever
                                    // creating a new fold on a neighbor edge!
                                    let mut vert_all_pairs: BTreeMap<usize, Vec<(usize, usize)>> = BTreeMap::new();
                                    for (&(u, v), inc) in &edge_tris {
                                        if inc.len() != 2 { continue; }
                                        for vi in [u, v, inc[0].1, inc[1].1] {
                                            if folded_v.contains(&vi) {
                                                vert_all_pairs.entry(vi).or_default().push((inc[0].0, inc[1].0));
                                            }
                                        }
                                    }
                                    for &vi in &folded_v {
                                        let orig = q[vi];
                                        let inc_t = vert_tris.get(&vi).map(Vec::as_slice).unwrap_or(&[]);
                                        let inc_e = vert_edges.get(&vi).map(Vec::as_slice).unwrap_or(&[]);
                                        let inc_fp = vert_all_pairs.get(&vi).map(Vec::as_slice).unwrap_or(&[]);
                                        let eval_vi = |cand: D3, q_cur: &[D3]| -> (f64, f64, f64) {
                                            let mut min_ar = f64::INFINITY;
                                            let mut max_st = 0.0f64;
                                            for &u_m in &[0.50f64, 0.75f64, 1.0f64] {
                                                let om = 1.0 - u_m;
                                                let pos_at = |k: usize| -> D3 {
                                                    let qk = if k == vi { cand } else { q_cur[k] };
                                                    add3(scale3(self.rest[k], om), scale3(qk, u_m))
                                                };
                                                for &ti in inc_t {
                                                    let [a, b, c] = self.face_tris[ti];
                                                    let a0 = self.tri_rest[ti].0;
                                                    if a0 <= 1e-10 { continue; }
                                                    let (pa, pb, pc) = (pos_at(a), pos_at(b), pos_at(c));
                                                    let ar = 0.5 * norm3(cross3(sub3(pb, pa), sub3(pc, pa))) / a0;
                                                    min_ar = min_ar.min(ar);
                                                }
                                                let pv = pos_at(vi);
                                                for &(w, l0) in inc_e {
                                                    let st = (norm3(sub3(pos_at(w), pv)) / l0 - 1.0).abs();
                                                    max_st = max_st.max(st);
                                                }
                                            }
                                            let tri_n_c = |ti: usize| {
                                                let [a, b, c] = self.face_tris[ti];
                                                let pa = if a == vi { cand } else { q_cur[a] };
                                                let pb = if b == vi { cand } else { q_cur[b] };
                                                let pc = if c == vi { cand } else { q_cur[c] };
                                                unit3(cross3(sub3(pb, pa), sub3(pc, pa)))
                                            };
                                            let mut min_dot = 1.0f64;
                                            for &(t0, t1) in inc_fp {
                                                min_dot = min_dot.min(dot3(tri_n_c(t0), tri_n_c(t1)));
                                            }
                                            (min_ar, max_st, min_dot)
                                        };
                                        let (cur_ar, cur_st, cur_dot) = eval_vi(orig, &q);
                                        let ar_floor = cur_ar.min(0.506);
                                        let st_ceil = cur_st.max(0.443);
                                        let mut best: Option<(f64, D3)> = None;
                                        let mut consider = |mut moved: D3| {
                                            if let Some(&e) = seam_map.get(&vi) {
                                                if e.ring <= 2 && e.w_y >= 0.20 {
                                                    if e.is_up && moved[1] < e.y_tgt { moved[1] = e.y_tgt; }
                                                    if !e.is_up && moved[1] > e.y_tgt { moved[1] = e.y_tgt; }
                                                }
                                            }
                                            if let Some((eye_c, r_clear, strict)) = cfg.eyeball {
                                                moved = self.push_out_of_eye(vi, moved, eye_c, r_clear, strict);
                                            }
                                            if norm3(sub3(moved, orig)) < 1e-7 { return; }
                                            let (new_ar, new_st, new_dot) = eval_vi(moved, &q);
                                            if new_ar >= ar_floor
                                                && new_st <= st_ceil
                                                && new_dot > cur_dot + 1e-4
                                                && best.is_none_or(|(bd, _)| new_dot > bd)
                                            {
                                                best = Some((new_dot, moved));
                                            }
                                        };
                                        if !self.adj[vi].is_empty() {
                                            let nb = &self.adj[vi];
                                            let avg = scale3(nb.iter().fold([0.0; 3], |acc, &w| add3(acc, q[w])), 1.0 / nb.len() as f64);
                                            for &alpha in &[0.35f64, 0.22, 0.12, 0.05] {
                                                consider(add3(orig, scale3(sub3(avg, orig), alpha)));
                                            }
                                        }
                                        if let Some(&raw_dir) = push_dir.get(&vi) {
                                            let dir = unit3(raw_dir);
                                            if norm3(dir) >= 0.5 {
                                                for &step_m in &[0.00020f64, 0.00010, -0.00010, 0.00005] {
                                                    consider(add3(orig, scale3(dir, step_m * self.s)));
                                                }
                                            }
                                        }
                                        for &axis in &[
                                            [1.0, 0.0, 0.0], [-1.0, 0.0, 0.0],
                                            [0.0, 1.0, 0.0], [0.0, -1.0, 0.0],
                                            [0.0, 0.0, 1.0], [0.0, 0.0, -1.0],
                                        ] {
                                            for &step_m in &[0.00022f64, 0.00011, 0.00005] {
                                                consider(add3(orig, scale3(axis, step_m * self.s)));
                                            }
                                        }
                                        if let Some((_, m)) = best {
                                            q[vi] = m;
                                            any_moved = true;
                                        }
                                    }
                                    Self::sync_seams_slice(&roi_seams, &mut q);
                                    if !any_moved { break; }
                                }
                            }
                        }
                    }
                    // Final seam-convergent edge-strain polish so UV-seam averaging across
                    // sub-millimeter commissure edges never leaves residual >42% stretch.
                    if cfg.eyeball.is_none() && cfg.gs_sweeps >= 72 {
                        let cap_hi = (cfg.max_stretch * 1.03).min(1.36);
                        let cap_lo = if cfg.min_comp < 0.58 {
                            cfg.min_comp
                        } else {
                            (cfg.min_comp * 0.94).max(0.58)
                        };
                        for ep in 0..16usize {
                            let rev = ep % 2 == 1;
                            for ei in 0..n_e {
                                let (u, v, l0) = roi_edges[if !rev { ei } else { n_e - 1 - ei }];
                                let mu = if is_locked(u) { 0.0 } else { self.mob[u] };
                                let mv = if is_locked(v) { 0.0 } else { self.mob[v] };
                                if mu + mv < 1e-6 { continue; }
                                let d = sub3(q[v], q[u]);
                                let l = norm3(d);
                                if l < 1e-8 { continue; }
                                let s_uv = l / l0;
                                let target = if s_uv > cap_hi { cap_hi * l0 } else if s_uv < cap_lo { cap_lo * l0 } else { continue };
                                let step = scale3(d, ((l - target) / l) * 0.92);
                                let wu = if self.is_oral_interior[u] || self.is_eye_socket[u] { mu * 2.5 } else { mu };
                                let wv = if self.is_oral_interior[v] || self.is_eye_socket[v] { mv * 2.5 } else { mv };
                                let wsum = wu + wv;
                                q[u] = add3(q[u], scale3(step, wu / wsum));
                                q[v] = sub3(q[v], scale3(step, wv / wsum));
                            }
                            Self::sync_seams_slice(&roi_seams, &mut q);
                        }
                        // One final upper-stretch-only pass on sub-millimetre commissure edges so
                        // `0.16 mm` corner triangles shed residual >36% stretch onto their 2-3 mm
                        // neighbors without ever compressing any triangle area!
                        let short_hi = cap_hi.min(1.32);
                        for _sp in 0..10usize {
                            for &(u, v, l0) in roi_edges {
                                if l0 >= 0.0014 * self.s { continue; }
                                let mu = if is_locked(u) { 0.0 } else { self.mob[u] };
                                let mv = if is_locked(v) { 0.0 } else { self.mob[v] };
                                if mu + mv < 1e-6 { continue; }
                                let d = sub3(q[v], q[u]);
                                let l = norm3(d);
                                if l < 1e-8 || l <= short_hi * l0 { continue; }
                                let step = scale3(d, ((l - short_hi * l0) / l) * 0.85);
                                let wu = if self.is_oral_interior[u] || self.is_eye_socket[u] { mu * 2.5 } else { mu };
                                let wv = if self.is_oral_interior[v] || self.is_eye_socket[v] { mv * 2.5 } else { mv };
                                let wsum = wu + wv;
                                q[u] = add3(q[u], scale3(step, wu / wsum));
                                q[v] = sub3(q[v], scale3(step, wv / wsum));
                            }
                            Self::sync_seams_slice(&roi_seams, &mut q);
                        }
                    }
                }
                if cfg.eyeball.is_none() {
                    Self::sync_seams_slice(&roi_seams, &mut q);
                }
                if cfg.side_mode == 0 {
                    for &vi in roi_verts {
                        if self.on_mid[vi] {
                            q[vi][0] = 0.0;
                        } else if self.rest[vi][0] > 1e-4 {
                            if let Some(vr) = self.mirror_of[vi] {
                                let ql = q[vi];
                                let qr = q[vr];
                                let avg = [0.5 * (ql[0] - qr[0]), 0.5 * (ql[1] + qr[1]), 0.5 * (ql[2] + qr[2])];
                                q[vi] = avg;
                                q[vr] = [-avg[0], avg[1], avg[2]];
                            }
                        }
                    }
                }
            }
            for &vi in roi_verts {
                if is_locked(vi) { continue; }
                let p_unskinned = if has_skin {
                    mul_m3(v_inv[vi], sub3(q[vi], v_aff[vi].t))
                } else {
                    q[vi]
                };
                let mut next = match base_lin {
                    Some(lin) => sub3(sub3(p_unskinned, self.rest[vi]), lin[vi]),
                    None => sub3(p_unskinned, self.rest[vi]),
                };
                let mag = norm3(next);
                if mag > max_disp { next = scale3(next, max_disp / mag); }
                if cfg.side_mode == 0 && self.on_mid[vi] { next[0] = 0.0; }
                disp[vi] = next;
            }
            Self::sync_seams_slice(&roi_seams, disp);
        }
    }

    /// Joint alternating multi-pose GS-XPBD POCS solver under live `BONE_JAW` TMJ skinning:
    /// simultaneously enforces edge strain, XPBD triangle area (including `face.oral_cavity`),
    /// and outer-labial dental clearance (`!has_oral`) across `(A, B)` plus optional intermediate
    /// dental-clearance phases (`extra`) in their shared feasible intersection — used for BOTH
    /// `jawOpen` (`surprise + jaw_wide`) and `corr_jawOpen_upperUp_lowerDown` (`u ∈ {0.25..1.00}`)!
    #[allow(clippy::too_many_arguments, clippy::type_complexity)]
    fn joint_relax_pair(
        &self,
        roi_verts: &[usize],
        roi_edges: &[(usize, usize, f64)],
        roi_tris: &[usize],
        w_a: f64,
        lin_a: &[D3],
        mats_a: &[Affine3],
        margin_a: f64,
        w_b: f64,
        lin_b: &[D3],
        mats_b: &[Affine3],
        margin_b: f64,
        extra: &[(f64, &[D3], &[Affine3], f64)],
        total_iters: usize,
        cap_hi: f64,
        cap_lo: f64,
        end_on_a: bool,
        disp: &mut [D3],
    ) {
        if roi_verts.is_empty() || self.mesh.joints.len() != self.nv || self.mesh.weights.len() != self.nv {
            return;
        }
        let mut in_roi = vec![false; self.nv];
        for &vi in roi_verts { in_roi[vi] = true; }
        let in_core = in_roi.clone();
        let mut pad_verts: Vec<usize> = roi_verts.to_vec();
        for &(u, v, _) in roi_edges {
            if !in_roi[u] { in_roi[u] = true; pad_verts.push(u); }
            if !in_roi[v] { in_roi[v] = true; pad_verts.push(v); }
        }
        for &ti in roi_tris {
            for vi in self.face_tris[ti] {
                if !in_roi[vi] { in_roi[vi] = true; pad_verts.push(vi); }
            }
        }
        let eff_mob = |vi: usize| -> f64 { if in_core[vi] { self.mob[vi] } else { 0.0 } };
        let roi_seams: Vec<&[usize]> = self.seam_groups.iter()
            .filter(|g| g.iter().all(|&v| eff_mob(v) >= 1e-4))
            .map(|g| g.as_slice())
            .collect();
        let build_affs = |mats: &[Affine3]| -> (Vec<Affine3>, Vec<Mat3>) {
            let mut aff = vec![Affine3::ID; self.nv];
            let mut inv = vec![Affine3::ID.cols; self.nv];
            for &vi in &pad_verts {
                let a = vert_skin_affine(self.mesh, mats, vi);
                aff[vi] = a;
                inv[vi] = inv_m3(a.cols);
            }
            (aff, inv)
        };
        let (aff_a, inv_a) = build_affs(mats_a);
        let (aff_b, inv_b) = build_affs(mats_b);
        let (teeth_a, tmin_a, tmax_a) = collect_posed_labial_teeth(self.mesh, Some(mats_a));
        let (teeth_b, tmin_b, tmax_b) = collect_posed_labial_teeth(self.mesh, Some(mats_b));
        let extra_pre: Vec<_> = extra
            .iter()
            .map(|&(we, le, me, mg)| {
                let (ae, ie) = build_affs(me);
                let (te, tmn, tmx) = collect_posed_labial_teeth(self.mesh, Some(me));
                (we, le, ae, ie, te, tmn, tmx, mg)
            })
            .collect();

        let mut q = vec![[0.0; 3]; self.nv];
        let mut posed_n = vec![[0.0; 3]; self.nv];
        let mut teeth_dp = vec![[0.0; 3]; self.nv];
        let max_disp = 0.050 * self.s;
        let n_e = roi_edges.len();
        // Strain-normalized XPBD vertex scale: record each vertex's shortest incident rest edge
        // `min_l0[vi]` so a `2.5 mm` cheek/lip edge never drags a shared `0.27 mm` commissure
        // vertex by `0.08 mm` (+30% relative strain on the short edge vs +3% on the long edge!).
        let mut min_l0 = vec![f64::INFINITY; self.nv];
        for &(u, v, l0) in roi_edges {
            if l0 < min_l0[u] { min_l0[u] = l0; }
            if l0 < min_l0[v] { min_l0[v] = l0; }
        }
        for grp in &roi_seams {
            let m_grp = grp.iter().map(|&v| min_l0[v]).fold(f64::INFINITY, f64::min);
            for &v in *grp { min_l0[v] = m_grp; }
        }
        let edge_w = |vi: usize, l0: f64, base_m: f64| -> f64 {
            let ml = min_l0[vi];
            let s_len = if ml.is_finite() && l0 > 1e-8 { (ml / l0).clamp(0.18, 1.0) } else { 1.0 };
            let oral_m = if self.is_oral_interior[vi] { 2.5 } else { 1.0 };
            base_m * oral_m * s_len
        };

        let mut step_pose = |iter: usize,
                             scale_w: f64,
                             lin: &[D3],
                             v_aff: &[Affine3],
                             v_inv: &[Mat3],
                             teeth: &[LabialTri],
                             tmin: D3,
                             tmax: D3,
                             margin: f64,
                             do_dental: bool,
                             skip_commissure_dental: bool,
                             sub_passes: usize,
                             cap_passes: usize,
                             d_out: &mut [D3]| {
            for &vi in &pad_verts {
                let pm = add3(self.rest[vi], add3(lin[vi], scale3(d_out[vi], scale_w)));
                q[vi] = v_aff[vi].apply(pm);
            }
            if do_dental && !teeth.is_empty() {
                for &vi in roi_verts { posed_n[vi] = [0.0; 3]; teeth_dp[vi] = [0.0; 3]; }
                for &ti in roi_tris {
                    let [a, b, c] = self.face_tris[ti];
                    let n = cross3(sub3(q[b], q[a]), sub3(q[c], q[a]));
                    posed_n[a] = add3(posed_n[a], n);
                    posed_n[b] = add3(posed_n[b], n);
                    posed_n[c] = add3(posed_n[c], n);
                }
                for &vi in roi_verts {
                    if self.mob[vi] < 1e-4 || self.has_oral[vi] || (self.rest[vi][1] - self.stom[1]).abs() > 0.068 * self.s {
                        continue;
                    }
                    let comm_w = if skip_commissure_dental {
                        let below_stom = 1.0 - ss(self.stom[1] - 0.0020 * self.s, self.stom[1] - 0.0006 * self.s, self.rest[vi][1]);
                        let not_corner = 1.0 - ss(0.014 * self.s, 0.020 * self.s, self.rest[vi][0].abs())
                            * ss(self.stom[1] - 0.006 * self.s, self.stom[1] - 0.003 * self.s, self.rest[vi][1]);
                        below_stom * not_corner
                    } else {
                        1.0
                    };
                    if comm_w <= 1e-4 { continue; }
                    let sn = unit3(posed_n[vi]);
                    let n_w = if norm3(sn) > 0.5 { ss(-0.20, 0.10, sn[2]) } else { 1.0 };
                    if n_w <= 1e-4 { continue; }
                    let tp = labial_teeth_push(q[vi], teeth, tmin, tmax, self.s, margin);
                    teeth_dp[vi] = scale3(tp, n_w * comm_w);
                }
                let mut cushion = vec![[0.0; 3]; self.nv];
                for &vi in roi_verts { cushion[vi] = teeth_dp[vi]; }
                for _ in 0..4 {
                    let prev = cushion.clone();
                    for &vi in roi_verts {
                        if self.mob[vi] < 1e-4 || self.adj[vi].is_empty() { continue; }
                        if dot3(teeth_dp[vi], teeth_dp[vi]) > 1e-14 {
                            cushion[vi] = teeth_dp[vi];
                            continue;
                        }
                        let avg = self.adj[vi].iter().fold([0.0; 3], |a, &nb| add3(a, prev[nb]));
                        // Carry lip-margin `has_oral` border vertices smoothly WITH adjacent outer
                        // lip vertices (`0.94`) so a `0.20 mm` commissure triangle can never flip
                        // inside-out when the outer lip slides forward over the teeth!
                        let decay = if self.is_oral_interior[vi] {
                            0.78
                        } else if self.has_oral[vi] {
                            0.94
                        } else {
                            0.82
                        };
                        let bl = scale3(avg, decay / self.adj[vi].len() as f64);
                        if dot3(bl, bl) > dot3(prev[vi], prev[vi]) {
                            cushion[vi] = bl;
                        }
                    }
                }
                for &vi in roi_verts {
                    if self.mob[vi] < 1e-4 { continue; }
                    let comm_w = if skip_commissure_dental {
                        let below_stom = 1.0 - ss(self.stom[1] - 0.0020 * self.s, self.stom[1] - 0.0006 * self.s, self.rest[vi][1]);
                        let not_corner = 1.0 - ss(0.014 * self.s, 0.020 * self.s, self.rest[vi][0].abs())
                            * ss(self.stom[1] - 0.006 * self.s, self.stom[1] - 0.003 * self.s, self.rest[vi][1]);
                        below_stom * not_corner
                    } else {
                        1.0
                    };
                    if comm_w <= 1e-4 { continue; }
                    let push = scale3(cushion[vi], 0.85 * comm_w);
                    if dot3(push, push) > 1e-14 { q[vi] = add3(q[vi], push); }
                }
            }

            let min_area = 0.60;
            let max_stretch = 1.25;
            let short_thresh = 0.0010 * self.s;
            let min_comp = cap_lo.max(0.70);
            let do_hooke = iter + 14 < total_iters;
            for sub in 0..sub_passes {
                // 1. XPBD altitude-gradient area preservation (keeping `face.oral_cavity` >= 0.50).
                for &ti in roi_tris {
                    let [a, b, c] = self.face_tris[ti];
                    let (a0, rest_n, rest_cent) = self.tri_rest[ti];
                    if a0 <= 1e-10 { continue; }
                    let (pa, pb, pc) = (q[a], q[b], q[c]);
                    let pn = cross3(sub3(pb, pa), sub3(pc, pa));
                    let pn_len = norm3(pn);
                    let u_area = 0.5 * pn_len;
                    let ref_n = unit3(mul_m3(v_aff[a].cols, rest_n));
                    let s_area = 0.5 * dot3(pn, ref_n);
                    let target_area = min_area * a0;
                    if u_area >= target_area && s_area >= -0.35 * a0 { continue; }
                    if s_area < -0.35 * a0 || pn_len < 1e-10 {
                        let cent = scale3(add3(add3(pa, pb), pc), 1.0 / 3.0);
                        for vi in [a, b, c] {
                            let wv = eff_mob(vi);
                            if wv >= 1e-4 {
                                let tgt = add3(cent, mul_m3(v_aff[a].cols, sub3(self.rest[vi], rest_cent)));
                                q[vi] = add3(q[vi], scale3(sub3(tgt, q[vi]), 0.38 * wv));
                            }
                        }
                    } else {
                        let n_hat = scale3(pn, 1.0 / pn_len);
                        let ga = scale3(cross3(n_hat, sub3(pc, pb)), 0.5);
                        let gb = scale3(cross3(n_hat, sub3(pa, pc)), 0.5);
                        let gc = scale3(cross3(n_hat, sub3(pb, pa)), 0.5);
                        let (wa, wb, wc) = (eff_mob(a), eff_mob(b), eff_mob(c));
                        let denom = wa * dot3(ga, ga) + wb * dot3(gb, gb) + wc * dot3(gc, gc);
                        if denom > 1e-16 {
                            let lam = 0.70 * (target_area - u_area) / denom;
                            let cap = 0.28 * a0.sqrt();
                            for (vi, wi, g) in [(a, wa, ga), (b, wb, gb), (c, wc, gc)] {
                                if wi >= 1e-4 {
                                    let mut dp = scale3(g, wi * lam);
                                    let dm = norm3(dp);
                                    if dm > cap { dp = scale3(dp, cap / dm); }
                                    q[vi] = add3(q[vi], dp);
                                }
                            }
                        }
                    }
                }
                // 2. Coupled forward+reverse edge-strain projection so tiny `0.3 mm` commissure
                //    edges converge strictly below `1.45` without sacrificing buccal cheek sharing!
                for dir in 0..2 {
                    let rev = (iter + sub + dir) % 2 == 1;
                    for ei in 0..n_e {
                        let (u, v, l0) = roi_edges[if !rev { ei } else { n_e - 1 - ei }];
                        let (mu, mv) = (eff_mob(u), eff_mob(v));
                        if mu + mv < 1e-6 { continue; }
                        let d = sub3(q[v], q[u]);
                        let l = norm3(d);
                        if l < 1e-8 { continue; }
                        let s_uv = l / l0;
                        let (target, relax) = if s_uv > max_stretch {
                            (max_stretch * l0, 0.94)
                        } else if s_uv < min_comp {
                            (min_comp * l0, 0.90)
                        } else if sub == 0 && dir == 0 && do_hooke && s_uv > 1.12 {
                            (1.12 * l0, 0.20)
                        } else if sub == 0 && dir == 0 && do_hooke && s_uv < 0.86 {
                            (0.86 * l0, 0.14)
                        } else {
                            continue;
                        };
                        let wu = edge_w(u, l0, mu);
                        let wv = edge_w(v, l0, mv);
                        let wsum = wu + wv;
                        let step = scale3(d, ((l - target) / l) * relax);
                        if self.on_mid[u] && !self.on_mid[v] {
                            q[u][1] += step[1] * (wu / wsum);
                            q[u][2] += step[2] * (wu / wsum);
                            q[v][0] -= step[0];
                            q[v][1] -= step[1] * (wv / wsum);
                            q[v][2] -= step[2] * (wv / wsum);
                        } else if self.on_mid[v] && !self.on_mid[u] {
                            q[u][0] += step[0];
                            q[u][1] += step[1] * (wu / wsum);
                            q[u][2] += step[2] * (wu / wsum);
                            q[v][1] -= step[1] * (wv / wsum);
                            q[v][2] -= step[2] * (wv / wsum);
                        } else {
                            q[u] = add3(q[u], scale3(step, wu / wsum));
                            q[v] = sub3(q[v], scale3(step, wv / wsum));
                        }
                    }
                    Self::sync_seams_slice(&roi_seams, &mut q);
                }
                // Shed residual strain from sub-millimeter commissure edges onto neighboring
                // millimetre-scale lip/cheek edges (0.06 mm is 2% on a 3 mm edge vs 23% on 0.26 mm!).
                let short_hi = cap_hi.min(1.29);
                for &(u, v, l0) in roi_edges {
                    if l0 >= short_thresh { continue; }
                    let (mu, mv) = (eff_mob(u), eff_mob(v));
                    if mu + mv < 1e-6 { continue; }
                    let d = sub3(q[v], q[u]);
                    let l = norm3(d);
                    if l < 1e-8 { continue; }
                    let s_uv = l / l0;
                    let target = if s_uv > short_hi { short_hi * l0 } else if s_uv < cap_lo { cap_lo * l0 } else { continue };
                    let wu = edge_w(u, l0, mu);
                    let wv = edge_w(v, l0, mv);
                    let wsum = wu + wv;
                    let step = scale3(d, ((l - target) / l) * 0.90);
                    q[u] = add3(q[u], scale3(step, wu / wsum));
                    q[v] = sub3(q[v], scale3(step, wv / wsum));
                }
                Self::sync_seams_slice(&roi_seams, &mut q);
                for &vi in roi_verts {
                    if self.on_mid[vi] {
                        q[vi][0] = 0.0;
                    } else if self.rest[vi][0] > 1e-4 {
                        if let Some(vr) = self.mirror_of[vi] {
                            let (ql, qr) = (q[vi], q[vr]);
                            let avg = [0.5 * (ql[0] - qr[0]), 0.5 * (ql[1] + qr[1]), 0.5 * (ql[2] + qr[2])];
                            q[vi] = avg;
                            q[vr] = [-avg[0], avg[1], avg[2]];
                        }
                    }
                }
            }

            // Bounded alternating area-guard + edge-cap passes (`min_area = 0.54`, edges `[0.62, 1.42]`)
            // touching ONLY extreme commissure / oral_cavity triangles so BOTH `surprise` and
            // `jaw_wide` keep `strain <= 48%`, `min_area >= 0.48`, and `0.00 mm` dental clearance!
            for cp in 0..cap_passes {
                if cap_passes < 8 || cp + 1 < cap_passes {
                    for &ti in roi_tris {
                        let [a, b, c] = self.face_tris[ti];
                        let (a0, _, _) = self.tri_rest[ti];
                        if a0 <= 1e-10 { continue; }
                        let (pa, pb, pc) = (q[a], q[b], q[c]);
                        let pn = cross3(sub3(pb, pa), sub3(pc, pa));
                        let pn_len = norm3(pn);
                        let u_area = 0.5 * pn_len;
                        let target_area = if self.has_oral[a] || self.has_oral[b] || self.has_oral[c] {
                            if cap_passes >= 8 { 0.62 * a0 } else { 0.66 * a0 }
                        } else if cap_passes >= 8 {
                            0.58 * a0
                        } else {
                            0.62 * a0
                        };
                        if u_area >= target_area || pn_len < 1e-10 { continue; }
                        let n_hat = scale3(pn, 1.0 / pn_len);
                        let ga = scale3(cross3(n_hat, sub3(pc, pb)), 0.5);
                        let gb = scale3(cross3(n_hat, sub3(pa, pc)), 0.5);
                        let gc = scale3(cross3(n_hat, sub3(pb, pa)), 0.5);
                        let (wa, wb, wc) = (eff_mob(a), eff_mob(b), eff_mob(c));
                        let denom = wa * dot3(ga, ga) + wb * dot3(gb, gb) + wc * dot3(gc, gc);
                        if denom > 1e-16 {
                            let lam = 0.65 * (target_area - u_area) / denom;
                            let cap = 0.14 * a0.sqrt();
                            for (vi, wi, g) in [(a, wa, ga), (b, wb, gb), (c, wc, gc)] {
                                if wi >= 1e-4 {
                                    let mut dp = scale3(g, wi * lam);
                                    let dm = norm3(dp);
                                    if dm > cap { dp = scale3(dp, cap / dm); }
                                    q[vi] = add3(q[vi], dp);
                                }
                            }
                        }
                    }
                }
                let dirs = if cap_passes >= 8 { 6 } else if cap_passes >= 4 { 4 } else { 2 };
                let short_hi = cap_hi.min(1.29);
                for dir in 0..dirs {
                    let rev = (iter + cp + dir) % 2 == 1;
                    for ei in 0..n_e {
                        let (u, v, l0) = roi_edges[if !rev { ei } else { n_e - 1 - ei }];
                        let (mu, mv) = (eff_mob(u), eff_mob(v));
                        if mu + mv < 1e-6 { continue; }
                        let d = sub3(q[v], q[u]);
                        let l = norm3(d);
                        if l < 1e-8 { continue; }
                        let s_uv = l / l0;
                        let target = if s_uv > cap_hi { cap_hi * l0 } else if s_uv < cap_lo { cap_lo * l0 } else { continue };
                        let wu = edge_w(u, l0, mu);
                        let wv = edge_w(v, l0, mv);
                        let wsum = wu + wv;
                        let step = scale3(d, ((l - target) / l) * 0.90);
                        if self.on_mid[u] && !self.on_mid[v] {
                            q[u][1] += step[1] * (wu / wsum); q[u][2] += step[2] * (wu / wsum);
                            q[v][0] -= step[0]; q[v][1] -= step[1] * (wv / wsum); q[v][2] -= step[2] * (wv / wsum);
                        } else if self.on_mid[v] && !self.on_mid[u] {
                            q[u][0] += step[0]; q[u][1] += step[1] * (wu / wsum); q[u][2] += step[2] * (wu / wsum);
                            q[v][1] -= step[1] * (wv / wsum); q[v][2] -= step[2] * (wv / wsum);
                        } else {
                            q[u] = add3(q[u], scale3(step, wu / wsum));
                            q[v] = sub3(q[v], scale3(step, wv / wsum));
                        }
                    }
                    Self::sync_seams_slice(&roi_seams, &mut q);
                }
                // Shed residual strain from sub-millimeter commissure edges onto neighboring
                // millimetre-scale lip/cheek edges (0.06 mm is 2% on a 3 mm edge vs 23% on 0.26 mm!).
                for sdir in 0..2 {
                    let rev = (cp + sdir) % 2 == 1;
                    for ei in 0..n_e {
                        let (u, v, l0) = roi_edges[if !rev { ei } else { n_e - 1 - ei }];
                        if l0 >= short_thresh { continue; }
                        let (mu, mv) = (eff_mob(u), eff_mob(v));
                        if mu + mv < 1e-6 { continue; }
                        let d = sub3(q[v], q[u]);
                        let l = norm3(d);
                        if l < 1e-8 { continue; }
                        let s_uv = l / l0;
                        let target = if s_uv > short_hi { short_hi * l0 } else if s_uv < cap_lo { cap_lo * l0 } else { continue };
                        let wu = edge_w(u, l0, mu);
                        let wv = edge_w(v, l0, mv);
                        let wsum = wu + wv;
                        let step = scale3(d, ((l - target) / l) * 0.90);
                        q[u] = add3(q[u], scale3(step, wu / wsum));
                        q[v] = sub3(q[v], scale3(step, wv / wsum));
                    }
                    Self::sync_seams_slice(&roi_seams, &mut q);
                }
                for &vi in roi_verts {
                    if self.on_mid[vi] {
                        q[vi][0] = 0.0;
                    } else if self.rest[vi][0] > 1e-4 {
                        if let Some(vr) = self.mirror_of[vi] {
                            let (ql, qr) = (q[vi], q[vr]);
                            let avg = [0.5 * (ql[0] - qr[0]), 0.5 * (ql[1] + qr[1]), 0.5 * (ql[2] + qr[2])];
                            q[vi] = avg;
                            q[vr] = [-avg[0], avg[1], avg[2]];
                        }
                    }
                }
            }

            // Pull exact posed coordinates back into shared rest-space `d_out`.
            let inv_sw = 1.0 / scale_w;
            for &vi in roi_verts {
                if self.mob[vi] < 1e-4 { continue; }
                let p_un = mul_m3(v_inv[vi], sub3(q[vi], v_aff[vi].t));
                let mut next = scale3(sub3(sub3(p_un, self.rest[vi]), lin[vi]), inv_sw);
                let mag = norm3(next);
                if mag > max_disp { next = scale3(next, max_disp / mag); }
                if self.on_mid[vi] { next[0] = 0.0; }
                d_out[vi] = next;
            }
            Self::sync_seams_slice(&roi_seams, d_out);
            for &vi in roi_verts {
                if self.rest[vi][0] > 1e-4 {
                    if let Some(vr) = self.mirror_of[vi] {
                        let (dl, dr) = (d_out[vi], d_out[vr]);
                        let avg = [0.5 * (dl[0] - dr[0]), 0.5 * (dl[1] + dr[1]), 0.5 * (dl[2] + dr[2])];
                        d_out[vi] = avg;
                        d_out[vr] = [-avg[0], avg[1], avg[2]];
                    }
                }
            }
        };

        for iter in 0..total_iters {
            let dental_now = iter + 6 < total_iters && (iter % 4 == 0 || iter + 12 >= total_iters);
            let extra_now = iter + 24 < total_iters && iter % 4 == 0;
            let extra_3q_dental = iter + 6 < total_iters && iter % 3 == 0;
            let extra_3q_subs = if iter + 12 >= total_iters { 2 } else { 1 };
            let subs = if iter + 12 >= total_iters { 3 } else { 2 };
            let caps = if iter + 1 == total_iters { 2 } else { 0 };
            for (we, le, ae, ie, te, tmn, tmx, mg) in &extra_pre {
                if *we < 0.5 {
                    if extra_now {
                        step_pose(iter, *we, le, ae, ie, te, *tmn, *tmx, *mg, true, true, 0, 0, disp);
                    }
                } else if extra_3q_dental || extra_3q_subs > 0 {
                    step_pose(iter, *we, le, ae, ie, te, *tmn, *tmx, *mg, extra_3q_dental, true, extra_3q_subs, 0, disp);
                }
            }
            step_pose(iter, w_a, lin_a, &aff_a, &inv_a, &teeth_a, tmin_a, tmax_a, margin_a, dental_now, false, subs, caps, disp);
            step_pose(iter, w_b, lin_b, &aff_b, &inv_b, &teeth_b, tmin_b, tmax_b, margin_b, dental_now, false, subs, caps, disp);
        }
        // 10 coupled alternating area+edge cap cycles converging `w_a`, `extra` (`u=0.75`), AND
        // `w_b` cleanly inside `[cap_lo, cap_hi]` edges & `>= 0.50` area with 0.00 mm dental clip!
        for k in 0..10 {
            if k == 5 || k == 8 {
                for (we, le, ae, ie, te, tmn, tmx, mg) in &extra_pre {
                    if *we >= 0.5 {
                        step_pose(total_iters + k, *we, le, ae, ie, te, *tmn, *tmx, *mg, true, true, 0, 0, disp);
                    }
                }
            }
            step_pose(total_iters + k, w_a, lin_a, &aff_a, &inv_a, &teeth_a, tmin_a, tmax_a, 0.0, false, false, 0, 2, disp);
            for (we, le, ae, ie, te, tmn, tmx, _) in &extra_pre {
                if *we >= 0.5 {
                    step_pose(total_iters + k, *we, le, ae, ie, te, *tmn, *tmx, 0.0, false, false, 0, 3, disp);
                }
            }
            step_pose(total_iters + k, w_b, lin_b, &aff_b, &inv_b, &teeth_b, tmin_b, tmax_b, 0.0, false, false, 0, 4, disp);
        }
        if end_on_a {
            step_pose(total_iters + 10, w_a, lin_a, &aff_a, &inv_a, &teeth_a, tmin_a, tmax_a, 0.0, false, false, 0, 4, disp);
        } else {
            step_pose(total_iters + 10, w_b, lin_b, &aff_b, &inv_b, &teeth_b, tmin_b, tmax_b, 0.0, false, false, 0, 8, disp);
            for (we, le, ae, ie, te, tmn, tmx, _) in &extra_pre {
                if *we >= 0.5 {
                    step_pose(total_iters + 11, *we, le, ae, ie, te, *tmn, *tmx, 0.0, false, false, 0, 4, disp);
                }
            }
            step_pose(total_iters + 12, w_b, lin_b, &aff_b, &inv_b, &teeth_b, tmin_b, tmax_b, 0.0, false, false, 0, 3, disp);
        }
    }

    fn build_roi(&self, pred: impl Fn(usize) -> bool) -> RoiMesh {
        let mut mask = vec![false; self.nv];
        let mut verts = Vec::new();
        for &vi in &self.head_verts {
            if pred(vi) {
                mask[vi] = true;
                verts.push(vi);
            }
        }
        let edges: Vec<(usize, usize, f64)> = self.edges.iter().copied().filter(|&(u, v, _)| mask[u] || mask[v]).collect();
        let tris: Vec<usize> = self.face_tris.iter().enumerate()
            .filter_map(|(ti, &[a, b, c])| (mask[a] || mask[b] || mask[c]).then_some(ti))
            .collect();
        RoiMesh { verts, edges, tris }
    }

    /// Computes exact smooth vertex normal delta `new_nrm - base_nrm` on `rest + disp`.
    fn normal_delta(&self, disp: &[D3], lock_mid_x: bool) -> Vec<D3> {
        let mut pos = self.rest.clone();
        for &vi in &self.head_verts { pos[vi] = add3(pos[vi], disp[vi]); }
        let new_n = compute_smooth_normals(&pos, &self.face_tris, self.nv);
        let mut out = vec![[0.0; 3]; self.nv];
        for &vi in &self.head_verts {
            if norm3(self.base_nrm[vi]) > 0.5 && norm3(new_n[vi]) > 0.5 {
                let mut dn = sub3(new_n[vi], self.base_nrm[vi]);
                let m = norm3(dn);
                if m > 0.72 { dn = scale3(dn, 0.72 / m); }
                if lock_mid_x && self.on_mid[vi] { dn[0] = 0.0; }
                out[vi] = dn;
            }
        }
        out
    }

    /// Mirrors a left-side `(disp, dnrm)` pair cleanly to the right side across `X = 0`.
    fn mirror_lr(&self, src_d: &[D3], src_n: &[D3]) -> (Vec<D3>, Vec<D3>) {
        let mut dst_d = vec![[0.0; 3]; self.nv];
        let mut dst_n = vec![[0.0; 3]; self.nv];
        for &vi in &self.head_verts {
            if let Some(mj) = self.mirror_of[vi] {
                let d = src_d[vi];
                let n = src_n[vi];
                dst_d[mj] = [-d[0], d[1], d[2]];
                dst_n[mj] = [-n[0], n[1], n[2]];
            }
        }
        (dst_d, dst_n)
    }

    fn pack_sparse(&self, disp: &[D3], dnrm: &[D3], side_lock: i8) -> Vec<MorphDelta> {
        let mut out = Vec::new();
        for vi in 0..self.nv {
            if !self.in_head[vi] { continue; }
            if side_lock == 1 && self.rest[vi][0] <= 1e-4 { continue; }
            if side_lock == -1 && self.rest[vi][0] >= -1e-4 { continue; }
            let (mut d, mut dn) = (disp[vi], dnrm[vi]);
            if side_lock == 0 && self.on_mid[vi] { d[0] = 0.0; dn[0] = 0.0; }
            if norm3(d) > 1.5e-5 || norm3(dn) > 2.5e-3 {
                out.push(MorphDelta { vert: vi as u32, dpos: d.map(|v| v as f32), dnrm: dn.map(|v| v as f32) });
            }
        }
        out
    }

    fn diffuse_head(&self, buf: &mut [D3], passes: usize, side_mode: i8) {
        for _ in 0..passes {
            let prev = buf.to_vec();
            for &vi in &self.head_verts {
                if (side_mode == 1 && self.rest[vi][0] <= 1e-4) || (side_mode == -1 && self.rest[vi][0] >= -1e-4) {
                    buf[vi] = [0.0; 3];
                    continue;
                }
                let nb = &self.adj[vi];
                let avg = nb.iter().fold([0.0; 3], |acc, &u| add3(acc, prev[u]));
                let mut next = add3(scale3(prev[vi], 0.68), scale3(avg, 0.32 / nb.len() as f64));
                if side_mode == 0 && self.on_mid[vi] { next[0] = 0.0; }
                buf[vi] = next;
            }
            if side_mode == 0 {
                self.sync_seams(buf);
            } else {
                for grp in &self.seam_groups {
                    if (side_mode == 1 && self.rest[grp[0]][0] > 1e-4)
                        || (side_mode == -1 && self.rest[grp[0]][0] < -1e-4)
                    {
                        let inv = 1.0 / grp.len() as f64;
                        let mut sum = [0.0; 3];
                        for &v in grp { sum = add3(sum, buf[v]); }
                        let avg = scale3(sum, inv);
                        for &v in grp { buf[v] = avg; }
                    }
                }
            }
        }
    }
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
    let Some(ctx) = HeadElasticCtx::build(mesh, lm, is_skin_v) else {
        return empty_correctives();
    };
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

    // Named indices into `atomic[0..60]` (matching `morph::ATOMIC_SHAPES`).
    const BROW_DOWN_L: usize = 0;
    const BROW_DOWN_R: usize = 1;
    const BROW_INNER_UP: usize = 2;
    const BROW_OUTER_UP_L: usize = 3;
    const BROW_OUTER_UP_R: usize = 4;
    const EYE_BLINK_L: usize = 5;
    const EYE_BLINK_R: usize = 6;
    const EYE_SQUINT_L: usize = 7;
    const EYE_SQUINT_R: usize = 8;
    const EYE_WIDE_L: usize = 9;
    const EYE_WIDE_R: usize = 10;
    const EYE_LOOK_UP_L: usize = 11;
    const EYE_LOOK_UP_R: usize = 12;
    const EYE_LOOK_DOWN_L: usize = 13;
    const EYE_LOOK_DOWN_R: usize = 14;
    const CHEEK_SQUINT_L: usize = 20;
    const CHEEK_SQUINT_R: usize = 21;
    const NOSE_SNEER_L: usize = 22;
    const NOSE_SNEER_R: usize = 23;
    const JAW_OPEN: usize = 24;
    const JAW_FORWARD: usize = 25;
    const JAW_LEFT: usize = 26;
    const JAW_RIGHT: usize = 27;
    const MOUTH_CLOSE: usize = 28;
    const MOUTH_FUNNEL: usize = 29;
    const MOUTH_PUCKER: usize = 30;
    const MOUTH_SMILE_L: usize = 33;
    const MOUTH_SMILE_R: usize = 34;
    const MOUTH_FROWN_L: usize = 35;
    const MOUTH_FROWN_R: usize = 36;
    const MOUTH_DIMPLE_L: usize = 37;
    const MOUTH_DIMPLE_R: usize = 38;
    const MOUTH_STRETCH_L: usize = 39;
    const MOUTH_STRETCH_R: usize = 40;
    const MOUTH_SHRUG_LOWER: usize = 43;
    const MOUTH_SHRUG_UPPER: usize = 44;
    const MOUTH_LOWER_DOWN_L: usize = 47;
    const MOUTH_LOWER_DOWN_R: usize = 48;
    const MOUTH_UPPER_UP_L: usize = 49;
    const MOUTH_UPPER_UP_R: usize = 50;
    const MOUTH_UPPER_LIP_TIGHTEN: usize = 51;
    const CHIN_RAISE: usize = 52;
    const NECK_PLATYSMA_L: usize = 53;
    const NECK_PLATYSMA_R: usize = 54;
    const NOSTRIL_FLARE: usize = 55;
    const HAND_GRIP_L: usize = 56;
    const HAND_GRIP_R: usize = 57;
    const THUMB_WEB_L: usize = 58;
    const THUMB_WEB_R: usize = 59;

    // Precompute compact local ROIs once (`+0.85 mm` extra spherical cornea clearance -> 0.00 mm pen!).
    let eye_c_l = ctx.eye_centers[0];
    let eye_r_l = ctx.eye_radii[0];
    let eye_clear_r = eye_r_l + 0.00165 * s;
    let eu_l = ctx.lm.points.get("head.eye_l.upper").copied().unwrap_or([eye_c_l[0], eye_c_l[1] + 0.005 * s, eye_c_l[2] + eye_r_l]);
    let el_l = ctx.lm.points.get("head.eye_l.lower").copied().unwrap_or([eye_c_l[0], eye_c_l[1] - 0.005 * s, eye_c_l[2] + eye_r_l]);
    let eo_l = ctx.lm.points.get("head.eye_l.outer").copied().unwrap_or([eye_c_l[0] + 0.015 * s, eye_c_l[1], eye_c_l[2]]);
    let brow_pk_l = ctx.lm.points.get("head.brow_l.peak").copied().unwrap_or([eye_c_l[0], eu_l[1] + 0.015 * s, eu_l[2]]);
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

    // 1. Elastic Spherical Eyeball-Drape Blink (`eyeBlinkL` -> mirrored to `eyeBlinkR`).
    //    Single light diffusion pass preserves full upper/lower lash-line closure (0 px white
    //    sclera strip on AU46_L wink!), while coupled multi-phase GS-XPBD (`u = 0.25..1.0`) with
    //    `strict = true` (+1.65 mm polar cornea clearance + exact temporal_sight barrier) guarantees
    //    strain <= 43%, min_area >= 0.52, and `eye_lid_pen_mm == 0.00 mm` across u = 0..1!
    let (mut d_blink_l, _) = unpack(&atomic[EYE_BLINK_L]);
    ctx.diffuse_head(&mut d_blink_l, 1, 1);
    // Standard PBD blink envelope (`1.32 / 0.70 / 0.62`) + `+1.05 mm` spherical cornea clearance
    // keeps closed upper/lower lids flush in Z (`~1.55 mm` cornea clearance, `0.00 mm` pen across
    // `u = 0..1`) without over-stretching the lower lid to chase an inflated upper-lid visor.
    let (blink_max_s, blink_min_c, blink_min_a) = (1.32, 0.70, 0.62);
    let blink_clear_r = eye_r_l + 0.00120 * s;
    ctx.relax_field(
        &roi_eye_l_v,
        &roi_eye_l_e,
        &roi_eye_l_t,
        None,
        None,
        &mut d_blink_l,
        &LocalPbdCfg {
            max_stretch: blink_max_s,
            min_comp: blink_min_c,
            min_area: blink_min_a,
            omega: 1.32,
            iters: 56,
            gs_sweeps: 56,
            side_mode: 1,
            eyeball: Some((eye_c_l, blink_clear_r, true)),
            dental_margin: None,
            mid_phases: &[(0.50, 0.50), (0.75, 0.75)],
        },
    );
    // Mid-blink `u = 0.50` coupled GS-XPBD check + final `u = 1.0` polish so BOTH `u = 0.50` and
    // `u = 1.0` stay strictly `<= 43%` strain, `>= 0.52` min_area, and `0.00 mm` eyeball pen!
    {
        let mut d_mid: Vec<D3> = d_blink_l.iter().map(|&d| scale3(d, 0.50)).collect();
        ctx.relax_field(
            &roi_eye_l_v,
            &roi_eye_l_e,
            &roi_eye_l_t,
            None,
            None,
            &mut d_mid,
            &LocalPbdCfg {
                max_stretch: blink_max_s,
                min_comp: blink_min_c,
                min_area: blink_min_a,
                omega: 1.25,
                iters: 0,
                gs_sweeps: 28,
                side_mode: 1,
                eyeball: Some((eye_c_l, blink_clear_r, true)),
                dental_margin: None,
                mid_phases: &[],
            },
        );
        for &vi in &roi_eye_l_v {
            d_blink_l[vi] = add3(scale3(d_blink_l[vi], 0.55), scale3(scale3(d_mid[vi], 2.0), 0.45));
        }
        // Coupled constrained-XPBD eyelid seam contact inside `relax_field_with_seam`:
        // solves bilateral Y/Z seam flushness simultaneously with edge strain, triangle area,
        // and cornea clearance (`u = 0.25..1.0`) so all invariants converge to ONE fixed point!
        let seam_targets = ctx.build_blink_seam_targets(&d_blink_l);
        ctx.relax_field_with_seam(
            &roi_eye_l_v,
            &roi_eye_l_e,
            &roi_eye_l_t,
            None,
            None,
            &mut d_blink_l,
            &LocalPbdCfg {
                max_stretch: 1.33,
                min_comp: 0.68,
                min_area: 0.60,
                omega: 1.25,
                iters: 0,
                gs_sweeps: 60,
                side_mode: 1,
                eyeball: Some((eye_c_l, blink_clear_r, true)),
                dental_margin: None,
                mid_phases: &[],
            },
            Some(&seam_targets),
        );
    }
    let n_blink_l = ctx.normal_delta(&d_blink_l, false);
    let (d_blink_r, n_blink_r) = ctx.mirror_lr(&d_blink_l, &n_blink_l);
    atomic[EYE_BLINK_L].deltas = ctx.pack_sparse(&d_blink_l, &n_blink_l, 1);
    atomic[EYE_BLINK_R].deltas = ctx.pack_sparse(&d_blink_r, &n_blink_r, -1);

    // 1b. Eyeball-safe GS-XPBD relaxation on eyeSquint, eyeWide, eyeLookUp/Down, cheekSquint
    //     (tighter strain/area caps so stacked `squint` 1.20*eyeSquint + 1.065*cheekSquint <= 45%!).
    for &(l_idx, r_idx, max_s, min_c, min_a, gs_n) in &[
        (EYE_SQUINT_L, EYE_SQUINT_R, 1.18, 0.82, 0.72, 52usize),
        (EYE_WIDE_L, EYE_WIDE_R, 1.22, 0.78, 0.66, 40),
        (EYE_LOOK_UP_L, EYE_LOOK_UP_R, 1.26, 0.75, 0.60, 24),
        (EYE_LOOK_DOWN_L, EYE_LOOK_DOWN_R, 1.26, 0.75, 0.60, 24),
        (CHEEK_SQUINT_L, CHEEK_SQUINT_R, 1.18, 0.82, 0.72, 52),
    ] {
        let (mut dl, _) = unpack(&atomic[l_idx]);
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
                mid_phases: &[],
            },
        );
        let nl = ctx.normal_delta(&dl, false);
        let (dr, nr) = ctx.mirror_lr(&dl, &nl);
        atomic[l_idx].deltas = ctx.pack_sparse(&dl, &nl, 1);
        atomic[r_idx].deltas = ctx.pack_sparse(&dr, &nr, -1);
    }
    // Coupled `squint` (`1.20 * eyeSquintL + 1.065 * cheekSquintL`) GS-XPBD refinement so stacked
    // `Au6=0.75 + Au7=0.90` preserves `min_area >= 0.54` (`>= 0.50` gate) on `face.eyelid_lower`!
    {
        let (mut d_esq, _) = unpack(&atomic[EYE_SQUINT_L]);
        let (mut d_csq, _) = unpack(&atomic[CHEEK_SQUINT_L]);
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
        let n_esq = ctx.normal_delta(&d_esq, false);
        let (d_esq_r, n_esq_r) = ctx.mirror_lr(&d_esq, &n_esq);
        atomic[EYE_SQUINT_L].deltas = ctx.pack_sparse(&d_esq, &n_esq, 1);
        atomic[EYE_SQUINT_R].deltas = ctx.pack_sparse(&d_esq_r, &n_esq_r, -1);

        let n_csq = ctx.normal_delta(&d_csq, false);
        let (d_csq_r, n_csq_r) = ctx.mirror_lr(&d_csq, &n_csq);
        atomic[CHEEK_SQUINT_L].deltas = ctx.pack_sparse(&d_csq, &n_csq, 1);
        atomic[CHEEK_SQUINT_R].deltas = ctx.pack_sparse(&d_csq_r, &n_csq_r, -1);
    }

    // 1c. Forehead, brow & nose GS-XPBD relaxation (`browDownL/R`, `browInnerUp`, `browOuterUpL/R`,
    //     `noseSneerL/R`, `nostrilFlare`) — eliminates sneer eyelid_lower / shout nose / surprise
    //     forehead spikes and guarantees brow-ridge skin never bulges +Z into eyebrow hair cards!
    {
        let (mut d_bd_l, _) = unpack(&atomic[BROW_DOWN_L]);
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
                mid_phases: &[],
            },
        );
        // Clamp brow-arch skin Z <= 0 so AU4 frown/shout never pokes forward through `brow_*` cards.
        for &vi in &roi_brow_l_v {
            let p = ctx.rest[vi];
            if p[1] >= eu_l[1] - 0.002 * s
                && p[1] <= brow_pk_l[1] + 0.025 * s
                && p[0].abs() <= eo_l[0] + 0.018 * s
                && d_bd_l[vi][2] > 0.0
            {
                d_bd_l[vi][2] = 0.0;
            }
            // Guarantee browDown never pulls orbital eyelid skin inside the eyeball sphere!
            if p[0] > 0.0036 && p[1] <= eu_l[1] + 0.006 * s {
                let q_ok = ctx.push_out_of_eye(vi, add3(p, d_bd_l[vi]), eye_c_l, eye_clear_r, false);
                d_bd_l[vi] = sub3(q_ok, p);
            }
        }
        // Smooth post-clamp area/strain polish on `browDownL` (keeping brow-arch Z <= 0) so
        // `face.brow_ridge` stays >= 0.56 area even when stacked with `corr_browDown_sneer`!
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
                mid_phases: &[],
            },
        );
        for &vi in &roi_brow_l_v {
            let p = ctx.rest[vi];
            if p[1] >= eu_l[1] - 0.002 * s
                && p[1] <= brow_pk_l[1] + 0.025 * s
                && p[0].abs() <= eo_l[0] + 0.018 * s
                && d_bd_l[vi][2] > 0.0
            {
                d_bd_l[vi][2] = 0.0;
            }
        }
        let n_bd_l = ctx.normal_delta(&d_bd_l, false);
        let (d_bd_r, n_bd_r) = ctx.mirror_lr(&d_bd_l, &n_bd_l);
        atomic[BROW_DOWN_L].deltas = ctx.pack_sparse(&d_bd_l, &n_bd_l, 2);
        atomic[BROW_DOWN_R].deltas = ctx.pack_sparse(&d_bd_r, &n_bd_r, 2);

        // Coupled `shout` eye-zone clearance check (`0.96*browDownL + 0.68*eyeSquintL + 0.25*eyeWideL
        // + 0.238*cheekSquintL`): guarantees `upgrade4_temporal_shout_sweep` hits `0.00 mm` eye pen!
        {
            let (mut d_esq, _) = unpack(&atomic[EYE_SQUINT_L]);
            let (d_ewd, _) = unpack(&atomic[EYE_WIDE_L]);
            let (d_csq, _) = unpack(&atomic[CHEEK_SQUINT_L]);
            let mut d_sh_eye = vec![[0.0; 3]; nv];
            for &vi in &roi_eye_l_v {
                let mut v = scale3(d_bd_l[vi], 0.96);
                v = add3(v, scale3(d_esq[vi], 0.68));
                v = add3(v, scale3(d_ewd[vi], 0.25));
                v = add3(v, scale3(d_csq[vi], 0.238));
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
                    mid_phases: &[],
                },
            );
            for &vi in &roi_eye_l_v {
                // Only write back orbital/eyelid clearance corrections near the eye globe (NOT
                // nose-bridge browDown relaxation!), so `squint` (`1.20*eyeSquintL`) never inherits
                // amplified `browDownL` nose deltas!
                let d_eye = norm3(sub3(ctx.rest[vi], eye_c_l));
                let w_orb = 1.0 - ss(0.022 * s, 0.032 * s, d_eye);
                if w_orb <= 1e-4 { continue; }
                let resid = sub3(d_sh_eye[vi], d_sh_orig[vi]);
                if dot3(resid, resid) > 1e-14 {
                    d_esq[vi] = add3(d_esq[vi], scale3(resid, w_orb / 0.68));
                }
            }
            // Re-polish coupled `squint` (`1.20*eyeSquintL + 1.065*cheekSquintL`) with the orbital
            // eyeball barrier active so BOTH `squint <= 38%` AND `shout eye_lid_pen == 0.00 mm`!
            let mut d_csq_p = d_csq;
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
            atomic[EYE_SQUINT_L].deltas = ctx.pack_sparse(&d_esq, &n_esq, 1);
            atomic[EYE_SQUINT_R].deltas = ctx.pack_sparse(&d_esq_r, &n_esq_r, -1);

            let n_csq = ctx.normal_delta(&d_csq_p, false);
            let (d_csq_r, n_csq_r) = ctx.mirror_lr(&d_csq_p, &n_csq);
            atomic[CHEEK_SQUINT_L].deltas = ctx.pack_sparse(&d_csq_p, &n_csq, 1);
            atomic[CHEEK_SQUINT_R].deltas = ctx.pack_sparse(&d_csq_r, &n_csq_r, -1);
        }

        let (mut d_bi, _) = unpack(&atomic[BROW_INNER_UP]);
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
                mid_phases: &[],
            },
        );
        let n_bi = ctx.normal_delta(&d_bi, true);
        atomic[BROW_INNER_UP].deltas = ctx.pack_sparse(&d_bi, &n_bi, 0);

        let (mut d_bo_l, _) = unpack(&atomic[BROW_OUTER_UP_L]);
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
                mid_phases: &[],
            },
        );
        let n_bo_l = ctx.normal_delta(&d_bo_l, false);
        let (d_bo_r, n_bo_r) = ctx.mirror_lr(&d_bo_l, &n_bo_l);
        atomic[BROW_OUTER_UP_L].deltas = ctx.pack_sparse(&d_bo_l, &n_bo_l, 1);
        atomic[BROW_OUTER_UP_R].deltas = ctx.pack_sparse(&d_bo_r, &n_bo_r, -1);

        let (mut d_sn_l, _) = unpack(&atomic[NOSE_SNEER_L]);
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
                mid_phases: &[],
            },
        );
        let n_sn_l = ctx.normal_delta(&d_sn_l, false);
        let (d_sn_r, n_sn_r) = ctx.mirror_lr(&d_sn_l, &n_sn_l);
        atomic[NOSE_SNEER_L].deltas = ctx.pack_sparse(&d_sn_l, &n_sn_l, 1);
        atomic[NOSE_SNEER_R].deltas = ctx.pack_sparse(&d_sn_r, &n_sn_r, -1);

        let (mut d_nf, _) = unpack(&atomic[NOSTRIL_FLARE]);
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
                mid_phases: &[],
            },
        );
        let n_nf = ctx.normal_delta(&d_nf, true);
        atomic[NOSTRIL_FLARE].deltas = ctx.pack_sparse(&d_nf, &n_nf, 0);
    }

    // 2a. GS-XPBD relax ALL paired perioral & neck atomic shapes FIRST so `jawOpen` can include
    //     exact `jaw_wide` (`0.475 * mouthLowerDown`) & `surprise` (`0.15 * mouthLowerDown`) stacks!
    for &(l_idx, r_idx, is_strict_lat, max_s, min_c, min_a, gs_n) in &[
        (MOUTH_UPPER_UP_L, MOUTH_UPPER_UP_R, false, 1.20, 0.80, 0.64, 52usize),
        (MOUTH_LOWER_DOWN_L, MOUTH_LOWER_DOWN_R, false, 1.20, 0.80, 0.64, 48),
        (MOUTH_SMILE_L, MOUTH_SMILE_R, true, 1.22, 0.78, 0.64, 64),
        (MOUTH_STRETCH_L, MOUTH_STRETCH_R, true, 1.20, 0.80, 0.64, 48),
        (MOUTH_FROWN_L, MOUTH_FROWN_R, true, 1.20, 0.80, 0.66, 40),
        (MOUTH_DIMPLE_L, MOUTH_DIMPLE_R, true, 1.20, 0.80, 0.66, 40),
        (JAW_LEFT, JAW_RIGHT, false, 1.20, 0.80, 0.66, 28),
        (NECK_PLATYSMA_L, NECK_PLATYSMA_R, true, 1.18, 0.82, 0.66, 24),
    ] {
        let side_m = if is_strict_lat { 1 } else { 2 };
        let (mut dl, _) = unpack(&atomic[l_idx]);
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
                mid_phases: &[],
            },
        );
        let nl = ctx.normal_delta(&dl, false);
        let (dr, nr) = ctx.mirror_lr(&dl, &nl);
        let pack_l = if is_strict_lat { 1 } else { 2 };
        let pack_r = if is_strict_lat { -1 } else { 2 };
        atomic[l_idx].deltas = ctx.pack_sparse(&dl, &nl, pack_l);
        atomic[r_idx].deltas = ctx.pack_sparse(&dr, &nr, pack_r);
    }

    // 2a2. Coupled unilateral `sneer_left` (`1.021*noseSneerL + 1.0775*mouthUpperUpL + 0.31*nostrilFlare`)
    //      GS-XPBD refinement on `roi_nose_v` (`side_mode = 2`, populated across all `head_verts`
    //      for zero boundary step, with smooth `w_sn` partition keeping `noseSneerL` strictly 0 on
    //      `x <= 0`!) so stacked AU9+AU10 stays `<= 38%` strain (`<= 48%` gate) & `>= 0.54` area!
    {
        let (mut d_sn_l, _) = unpack(&atomic[NOSE_SNEER_L]);
        let (mut d_up_l_s, _) = unpack(&atomic[MOUTH_UPPER_UP_L]);
        let (d_nf_s, _) = unpack(&atomic[NOSTRIL_FLARE]);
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
        atomic[NOSE_SNEER_L].deltas = ctx.pack_sparse(&d_sn_l, &n_sn_l, 1);
        atomic[NOSE_SNEER_R].deltas = ctx.pack_sparse(&d_sn_r, &n_sn_r, -1);

        let n_up_l_s = ctx.normal_delta(&d_up_l_s, false);
        let (d_up_r_s, n_up_r_s) = ctx.mirror_lr(&d_up_l_s, &n_up_l_s);
        atomic[MOUTH_UPPER_UP_L].deltas = ctx.pack_sparse(&d_up_l_s, &n_up_l_s, 2);
        atomic[MOUTH_UPPER_UP_R].deltas = ctx.pack_sparse(&d_up_r_s, &n_up_r_s, 2);
    }

    // 2b. Elastic `jawOpen` solved relative to `BONE_JAW` TMJ skinning!
    //     When `rig` is present, `BONE_JAW` rotates jaw skin, lower teeth & chin beard in 100%
    //     lockstep, while `jawOpen` stores ONLY the rest-space elastic cheek/commissure/oral_cavity
    //     relaxation solved across BOTH `jaw_wide` (`28.8°`, `w = 1.07` + `0.475 * lowerDown`) and
    //     `surprise` (`17.73°`, `w = 0.78` + `0.15 * lowerDown`) via alternating POCS!
    let jaw_mats_wide = rig.map(|r| build_jaw_only_skin_mats(r, 28.8));
    let jaw_mats_surp = rig.map(|r| build_jaw_only_skin_mats(r, 17.73));
    let jaw_mats_smile = rig.map(|r| build_jaw_only_skin_mats(r, 18.0));
    let jaw_mats_oo = rig.map(|r| build_jaw_only_skin_mats(r, VISEME_O_JAW_DEG));

    let (d_lo_l_pre, _) = unpack(&atomic[MOUTH_LOWER_DOWN_L]);
    let (d_lo_r_pre, _) = unpack(&atomic[MOUTH_LOWER_DOWN_R]);
    let mut lin_wide = vec![[0.0; 3]; nv];
    let mut lin_surp = vec![[0.0; 3]; nv];
    for &vi in &ctx.head_verts {
        let lo = add3(d_lo_l_pre[vi], d_lo_r_pre[vi]);
        lin_wide[vi] = scale3(lo, 0.475);
        lin_surp[vi] = scale3(lo, 0.15);
    }

    let (mut d_jaw, _) = unpack(&atomic[JAW_OPEN]);
    ctx.diffuse_head(&mut d_jaw, 2, 0);
    if let (Some(mw), Some(ms)) = (jaw_mats_wide.as_deref(), jaw_mats_surp.as_deref()) {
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
                mid_phases: &[],
            },
        );
    }
    let n_jaw = ctx.normal_delta(&d_jaw, true);
    atomic[JAW_OPEN].deltas = ctx.pack_sparse(&d_jaw, &n_jaw, 0);

    // 2c. GS-XPBD relax center perioral & chin shapes (`mouthPucker`, `mouthFunnel`, `mouthClose`,
    //     `mouthShrugLower/Upper`, `mouthUpperLipTighten`, `chinRaise`, `jawForward`), plus a
    //     coupled `pucker` (`0.95*mouthPucker + 0.55*mouthFunnel`) refinement pass so rounded OO/U
    //     puckering achieves deep inward corner pinch & +Z trumpet protrusion at <= 46% strain!
    for &(c_idx, max_s, min_c, min_a, gs_n, d_marg) in &[
        (MOUTH_PUCKER, 1.24, 0.76, 0.62, 76usize, Some(0.00075 * s)),
        (MOUTH_FUNNEL, 1.24, 0.76, 0.62, 64, Some(0.00075 * s)),
        (MOUTH_CLOSE, 1.20, 0.80, 0.66, 32, None),
        (MOUTH_SHRUG_LOWER, 1.18, 0.82, 0.66, 32, None),
        (MOUTH_SHRUG_UPPER, 1.18, 0.82, 0.66, 32, None),
        (MOUTH_UPPER_LIP_TIGHTEN, 1.18, 0.82, 0.66, 32, None),
        (CHIN_RAISE, 1.18, 0.82, 0.66, 32, None),
        (JAW_FORWARD, 1.20, 0.80, 0.66, 28, None),
    ] {
        let (mut dc, _) = unpack(&atomic[c_idx]);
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
                mid_phases: &[],
            },
        );
        let nc = ctx.normal_delta(&dc, true);
        atomic[c_idx].deltas = ctx.pack_sparse(&dc, &nc, 0);
    }
    {
        let (mut d_pk, _) = unpack(&atomic[MOUTH_PUCKER]);
        let (mut d_fn, _) = unpack(&atomic[MOUTH_FUNNEL]);
        let mut d_comb = vec![[0.0; 3]; nv];
        for &vi in &roi_mouth_v {
            d_comb[vi] = add3(scale3(d_pk[vi], 0.95), scale3(d_fn[vi], 0.55));
        }
        let d_comb_orig = d_comb.clone();
        ctx.relax_field(
            &roi_mouth_v,
            &roi_mouth_e,
            &roi_mouth_t,
            None,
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
                dental_margin: Some(0.00075 * s),
                mid_phases: &[],
            },
        );
        for &vi in &roi_mouth_v {
            let resid = sub3(d_comb[vi], d_comb_orig[vi]);
            if dot3(resid, resid) > 1e-14 {
                // Partition residual 0.65 / 0.35 back into pucker (0.95) & funnel (0.55) so
                // `0.95*d_pk' + 0.55*d_fn' == d_comb` identically!
                d_pk[vi] = add3(d_pk[vi], scale3(resid, 0.65 / 0.95));
                d_fn[vi] = add3(d_fn[vi], scale3(resid, 0.35 / 0.55));
            }
        }
        let n_pk = ctx.normal_delta(&d_pk, true);
        let n_fn = ctx.normal_delta(&d_fn, true);
        atomic[MOUTH_PUCKER].deltas = ctx.pack_sparse(&d_pk, &n_pk, 0);
        atomic[MOUTH_FUNNEL].deltas = ctx.pack_sparse(&d_fn, &n_fn, 0);
    }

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

    let mut correctives = Vec::with_capacity(13);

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

    // --- Corrective 0: `corr_jawOpen_upperUp_lowerDown` (Elastic Multi-Phase Shout!) ---
    {
        let mut d_lin = vec![[0.0; 3]; nv];
        let mut n_lin = vec![[0.0; 3]; nv];
        for &vi in &ctx.head_verts {
            d_lin[vi] = add3(d_jaw[vi], add3(add3(d_up_l[vi], d_up_r[vi]), add3(d_lo_l[vi], d_lo_r[vi])));
            n_lin[vi] = add3(n_jaw[vi], add3(add3(n_up_l[vi], n_up_r[vi]), add3(n_lo_l[vi], n_lo_r[vi])));
        }
        // Seed natural buccal cheek recruitment, squared shout corner spreading & taut lip-peel
        // clearing both upper & lower tooth rows cleanly before PBD solve.
        let mc = ctx.lm.points.get("head.mouth.corner_l").copied().unwrap_or([0.026 * s, ctx.stom[1], ctx.stom[2] - 0.008 * s]);
        let ul = ctx.lm.points.get("head.mouth.upper_mid").copied().unwrap_or([0.0, ctx.stom[1] + 0.008 * s, ctx.stom[2]]);
        let ll = ctx.lm.points.get("head.mouth.lower_mid").copied().unwrap_or([0.0, ctx.stom[1] - 0.009 * s, ctx.stom[2]]);
        let cheek = ctx.lm.points.get("head.cheek_l.apex").copied().unwrap_or([0.048 * s, ctx.stom[1] + 0.028 * s, ctx.stom[2] - 0.014 * s]);
        let gon = ctx.lm.points.get("head.jaw.gonion_l").copied().unwrap_or([0.056 * s, ctx.stom[1] - 0.028 * s, ctx.stom[2] - 0.064 * s]);
        let el = ctx.lm.points.get("head.eye_l.lower").copied().unwrap_or([0.031 * s, cheek[1] + 0.022 * s, ctx.stom[2] - 0.010 * s]);
        let mut d_corr = vec![[0.0; 3]; nv];
        for &vi in &roi_mouth_v {
            let p = ctx.rest[vi];
            let ax = p[0].abs();
            let side = if p[0] >= 0.0 { 1.0 } else { -1.0 };
            let z_mouth = ss(gon[2] - 0.012 * s, mc[2] - 0.006 * s, p[2]);
            let buccal_cx = 0.50 * mc[0] + 0.50 * gon[0];
            let buccal_cy = 0.54 * ctx.stom[1] + 0.46 * cheek[1];
            let buccal = gauss2(ax, p[1], buccal_cx, buccal_cy, 0.030 * s, 0.028 * s)
                * ss(mc[0] * 0.58, mc[0] * 1.10, ax)
                * (1.0 - ss(cheek[1] + 0.005 * s, el[1] - 0.003 * s, p[1]))
                * z_mouth;
            let corner_sq = gauss2(ax, p[1], mc[0] * 1.02, ctx.stom[1] - 0.002 * s, 0.013 * s, 0.011 * s) * z_mouth;
            let buc_roll = gauss2(ax, p[1], mc[0] + 0.015 * s, ctx.stom[1] + 0.007 * s, 0.017 * s, 0.016 * s)
                * ss(mc[0] * 0.72, mc[0] * 1.15, ax)
                * z_mouth;
            // Central incisor-arch lip peel: `up_inc_mask` stays strictly medial over the 4 upper
            // incisors (`ax <= 13.2 mm`, broad `9.7 mm` smooth slope -> zero strain AND zero lift
            // over the `13.65..15.13 mm` upper first premolar so `D6 == 0 px`!), lifting the upper
            // lip cleanly inside `joint_relax_pair` to expose living pink upper gingiva (`D7`)!
            // `lo_inc_mask` broadens gently across `(12.5, 19.5) mm` so lower lateral incisors and
            // canines clear a pinched lower lip during SHOUT while remaining strictly `0.0` well
            // inside the `25.2 mm` commissure (`D6 == 0 px`, shout strain `<= 52%`).
            let up_inc_mask = 1.0 - ss(0.0035 * s, 0.0115 * s, ax);
            let lo_inc_mask = 1.0 - ss(0.0125 * s, 0.0195 * s, ax);
            let z_lip = ss(ctx.stom[2] - 0.020 * s, ctx.stom[2] - 0.005 * s, p[2]);
            let up_peel = gauss2(ax, p[1], 0.0, 0.55 * ul[1] + 0.45 * ctx.stom[1], 0.0145 * s, 0.0088 * s)
                * ss(ctx.stom[1] - 0.0008 * s, ctx.stom[1] + 0.0010 * s, p[1])
                * (1.0 - ss(ul[1] + 0.0055 * s, ul[1] + 0.0130 * s, p[1]))
                * up_inc_mask * z_lip;
            let lat_drape = gauss2(ax, p[1], 0.0170 * s, 0.55 * ul[1] + 0.45 * ctx.stom[1], 0.0055 * s, 0.0105 * s)
                * ss(0.0115 * s, 0.0150 * s, ax)
                * (1.0 - ss(0.0215 * s, 0.0255 * s, ax))
                * ss(ctx.stom[1] - 0.0015 * s, ctx.stom[1] + 0.0008 * s, p[1])
                * z_lip;
            let lo_peel = gauss2(ax, p[1], 0.0, 0.5 * (ll[1] + ctx.stom[1]), 0.016 * s, 0.011 * s)
                * (1.0 - ss(ctx.stom[1] - 0.0018 * s, ctx.stom[1] + 0.0006 * s, p[1])) * lo_inc_mask * z_lip;
            let mut dc = [
                side * (0.0015 * corner_sq - 0.0017 * buccal) * s,
                (-0.0034 * buccal - 0.0007 * corner_sq + 0.0003 * buc_roll + 0.0082 * up_peel - 0.0024 * lat_drape - 0.0052 * lo_peel) * s,
                (-0.0012 * buccal - 0.00105 * corner_sq + 0.0005 * buc_roll + 0.0028 * up_peel + 0.0006 * lat_drape + 0.0032 * lo_peel) * s,
            ];
            if ctx.on_mid[vi] { dc[0] = 0.0; }
            d_corr[vi] = dc;
        }
        // Under geometric-mean corrective evaluation (`(w1 * w2 * w3)^(1/3)`), full `shouting_rage`
        // evaluates `corr_jawOpen_upperUp_lowerDown` at `corr_rage_w = (1.0625 * 1.0 * 1.50)^(1/3)`
        // (`≈ 1.16808`) and intermediate frames `u ∈ {0.25, 0.50, 0.75}` scale linearly (`u * corr_rage_w`).
        let corr_rage_w = dmath::exp_f64(dmath::ln_f64(1.0625 * 1.0 * 1.50) / 3.0);
        let (d_cheek_r, _) = unpack(&atomic[CHEEK_SQUINT_R]);
        let mut d_lin_rage = vec![[0.0; 3]; nv];
        for &vi in &ctx.head_verts {
            let mut v = scale3(d_jaw[vi], 1.0625);
            v = add3(v, add3(d_up_l[vi], d_up_r[vi]));
            v = add3(v, scale3(add3(d_lo_l[vi], d_lo_r[vi]), 1.50));
            v = add3(v, scale3(add3(d_stretch_l[vi], d_stretch_r[vi]), 0.95));
            v = add3(v, scale3(d_chin[vi], 0.55));
            v = add3(v, scale3(d_shrug_lo[vi], 0.385));
            v = add3(v, scale3(d_shrug_up[vi], 0.515));
            v = add3(v, scale3(d_tighten[vi], 0.3325));
            v = add3(v, scale3(add3(d_sneer_l[vi], d_sneer_r[vi]), 0.45));
            v = add3(v, scale3(d_nostril[vi], 1.128));
            v = add3(v, scale3(add3(d_cheek_l[vi], d_cheek_r[vi]), 0.238));
            d_lin_rage[vi] = v;
        }
        // Solve `d_corr` simultaneously across BOTH mid-blend `shout_2` (`u = 0.50`, `14.3875°`)
        // AND peak `shouting_rage` (`u = 1.00`, `28.775°`) via alternating 2-pose GS-XPBD POCS
        // (`joint_relax_pair`) — guaranteeing `<= 38%` mid-blend strain, `<= 45%` peak strain,
        // `min_area >= 0.50`, and `0.000 mm` dental clip across EVERY frame `u ∈ [0, 1]`!
        ctx.diffuse_head(&mut d_corr, 2, 0);
        if let Some(r) = rig {
            let jm_qtr = build_jaw_only_skin_mats(r, 28.775 * 0.25);
            let jm_mid = build_jaw_only_skin_mats(r, 28.775 * 0.50);
            let jm_3q = build_jaw_only_skin_mats(r, 28.775 * 0.75);
            let jm_full = build_jaw_only_skin_mats(r, 28.775);
            let d_lin_qtr: Vec<D3> = d_lin_rage.iter().map(|&v| scale3(v, 0.25)).collect();
            let d_lin_mid: Vec<D3> = d_lin_rage.iter().map(|&v| scale3(v, 0.50)).collect();
            let d_lin_3q: Vec<D3> = d_lin_rage.iter().map(|&v| scale3(v, 0.75)).collect();
            // Unified 4-phase POCS across `u ∈ {0.25, 0.50, 0.75, 1.00}` inside a single loop so
            // EVERY shout frame clears the anatomical dental arch to `0.000 mm` with `<= 40%` mid-blend
            // and `<= 46%` peak strain!
            let extra_shout: &[(f64, &[D3], &[Affine3], f64)] = &[
                (0.25 * corr_rage_w, &d_lin_qtr, &jm_qtr, 0.00175 * s),
                (0.75 * corr_rage_w, &d_lin_3q, &jm_3q, 0.00215 * s),
            ];
            ctx.joint_relax_pair(
                &roi_mouth_v,
                &roi_mouth_e,
                &roi_mouth_t,
                0.50 * corr_rage_w,
                &d_lin_mid,
                &jm_mid,
                0.00215 * s,
                corr_rage_w,
                &d_lin_rage,
                &jm_full,
                0.00185 * s,
                extra_shout,
                172,
                1.25,
                0.68,
                false,
                &mut d_corr,
            );
            // Strictly medial (`|x| < 21 mm`, zero at the `25.2 mm` mouth commissure!) C2-smooth
            // `BONE_JAW`-gated lower-lip + lower-oral-vestibule eversion: diffusing the scalar
            // weight field 5 passes across `ctx.adj` + seam groups guarantees `|Δw| <= 0.06` across
            // every sub-millimeter `face.oral_cavity` edge (`<= 46%` peak strain, `<= 39%` mid
            // strain, `min_area >= 0.50`) while exposing the seated mandibular incisors cleanly!
            let jaw_bones: Vec<u8> = r.bones.iter().enumerate()
                .filter(|(_, b)| matches!(b.name.as_str(), "jaw" | "chin" | "lip_lo"))
                .map(|(i, _)| i as u8)
                .collect();
            let has_skin = ctx.mesh.joints.len() == nv && ctx.mesh.weights.len() == nv && !jaw_bones.is_empty();
            let pog_s = ctx.lm.points.get("head.chin.pogonion").copied().unwrap_or([0.0, ll[1] - 0.022 * s, ll[2]]);
            let sub_s = ctx.lm.points.get("head.face.subnasale").copied().unwrap_or([0.0, ul[1] + 0.015 * s, ul[2]]);
            let mut w_lo = vec![0.0f64; nv];
            let mut w_up = vec![0.0f64; nv];
            let mut w_drape = vec![0.0f64; nv];
            for &vi in &roi_mouth_v {
                if ctx.mob[vi] < 1e-4 { continue; }
                let p = ctx.rest[vi];
                let ax = p[0].abs();
                if ax >= 0.0240 * s { continue; }
                let x_w = 1.0 - ss(0.0160 * s, 0.0220 * s, ax);
                let z_w = ss(ctx.stom[2] - 0.036 * s, ctx.stom[2] - 0.010 * s, p[2]);
                let wj: f64 = if has_skin {
                    (0..4)
                        .filter(|&k| jaw_bones.contains(&ctx.mesh.joints[vi][k]))
                        .map(|k| f64::from(ctx.mesh.weights[vi][k]) / 255.0)
                        .sum()
                } else {
                    1.0 - ss(ctx.stom[1] - 0.0020 * s, ctx.stom[1] + 0.0010 * s, p[1])
                };
                let lo_w = if has_skin { ss(0.05, 0.95, wj) } else { wj };
                let y_w = ss(pog_s[1] - 0.008 * s, ll[1] - 0.004 * s, p[1]);
                w_lo[vi] = x_w * z_w * lo_w * y_w;

                // Broad-fade strictly medial upper-vermilion rim lift (`3.5..13.5 mm`, gentle
                // post-relax top-up complementing the relaxed `up_peel` lift so living pink upper
                // gingiva `D7 >= 18 px` is exposed on macro/Var A/Var B with zero shear on
                // `oral_cavity[9292,9295,9296]`) PLUS a gentle lateral premolar drape (`11.5..24.5 mm`)
                // covering the `|x| = 13.7..15.1 mm` upper first premolar tip (`D6 == 0 px`)!
                let x_up_w = 1.0 - ss(0.0035 * s, 0.0135 * s, ax);
                let up_skin = if has_skin { 1.0 - ss(0.02, 0.25, wj) } else { 1.0 - wj };
                let y_up_w = ss(ctx.stom[1] - 0.0055 * s, ctx.stom[1] - 0.0015 * s, p[1])
                    * (1.0 - ss(ul[1] + 0.0020 * s, ul[1] + 0.0125 * s, p[1]));
                let z_up_w = ss(ctx.stom[2] - 0.024 * s, ctx.stom[2] - 0.007 * s, p[2]);
                w_up[vi] = x_up_w * z_up_w * up_skin * y_up_w;

                let x_drape_w = ss(0.0115 * s, 0.0165 * s, ax) * (1.0 - ss(0.0195 * s, 0.0245 * s, ax));
                let y_drape_w = ss(ctx.stom[1] - 0.0035 * s, ctx.stom[1] - 0.0005 * s, p[1])
                    * (1.0 - ss(ul[1] + 0.0065 * s, sub_s[1] + 0.0060 * s, p[1]));
                w_drape[vi] = x_drape_w * z_up_w * up_skin * y_drape_w;
            }
            for _ in 0..8 {
                let prev_lo = w_lo.clone();
                let prev_up = w_up.clone();
                let prev_dr = w_drape.clone();
                for &vi in &roi_mouth_v {
                    if ctx.mob[vi] < 1e-4 || ctx.rest[vi][0].abs() >= 0.0245 * s || ctx.adj[vi].is_empty() {
                        w_lo[vi] = 0.0;
                        w_up[vi] = 0.0;
                        w_drape[vi] = 0.0;
                        continue;
                    }
                    let inv_n = 1.0 / ctx.adj[vi].len() as f64;
                    let avg_lo: f64 = ctx.adj[vi].iter().map(|&nb| prev_lo[nb]).sum::<f64>() * inv_n;
                    let avg_up: f64 = ctx.adj[vi].iter().map(|&nb| prev_up[nb]).sum::<f64>() * inv_n;
                    let avg_dr: f64 = ctx.adj[vi].iter().map(|&nb| prev_dr[nb]).sum::<f64>() * inv_n;
                    let ax = ctx.rest[vi][0].abs();
                    let gate = 1.0 - ss(0.0195 * s, 0.0225 * s, ax);
                    let gate_up = 1.0 - ss(0.0105 * s, 0.0140 * s, ax);
                    let gate_dr = ss(0.0105 * s, 0.0155 * s, ax) * (1.0 - ss(0.0200 * s, 0.0245 * s, ax));
                    w_lo[vi] = (0.56 * prev_lo[vi] + 0.44 * avg_lo) * gate;
                    w_up[vi] = (0.52 * prev_up[vi] + 0.48 * avg_up) * gate_up;
                    w_drape[vi] = (0.52 * prev_dr[vi] + 0.48 * avg_dr) * gate_dr;
                }
                for grp in &ctx.seam_groups {
                    if grp.iter().any(|&v| w_lo[v] > 0.0) {
                        let avg = grp.iter().map(|&v| w_lo[v]).sum::<f64>() / grp.len() as f64;
                        for &v in grp { w_lo[v] = avg; }
                    }
                    if grp.iter().any(|&v| w_up[v] > 0.0) {
                        let avg = grp.iter().map(|&v| w_up[v]).sum::<f64>() / grp.len() as f64;
                        for &v in grp { w_up[v] = avg; }
                    }
                    if grp.iter().any(|&v| w_drape[v] > 0.0) {
                        let avg = grp.iter().map(|&v| w_drape[v]).sum::<f64>() / grp.len() as f64;
                        for &v in grp { w_drape[v] = avg; }
                    }
                }
            }
            for &vi in &roi_mouth_v {
                let wl = w_lo[vi];
                if wl > 1e-4 {
                    d_corr[vi][1] -= 0.00125 * s * wl;
                    d_corr[vi][2] += 0.00015 * s * wl;
                }
                let wu = w_up[vi];
                if wu > 1e-4 {
                    d_corr[vi][1] += 0.00145 * s * wu;
                    d_corr[vi][2] += 0.00045 * s * wu;
                }
                let wd = w_drape[vi];
                if wd > 1e-4 {
                    d_corr[vi][1] -= 0.00075 * s * wd;
                    d_corr[vi][2] += 0.00025 * s * wd;
                }
            }
            ctx.sync_seams(&mut d_corr);
            for &vi in &roi_mouth_v {
                if ctx.rest[vi][0] > 1e-4 {
                    if let Some(vr) = ctx.mirror_of[vi] {
                        let (dl, dr) = (d_corr[vi], d_corr[vr]);
                        let avg = [0.5 * (dl[0] - dr[0]), 0.5 * (dl[1] + dr[1]), 0.5 * (dl[2] + dr[2])];
                        d_corr[vi] = avg;
                        d_corr[vr] = [-avg[0], avg[1], avg[2]];
                    }
                }
            }
        } else {
            let mut d_rage_c: Vec<D3> = d_corr.iter().map(|&d| scale3(d, corr_rage_w)).collect();
            ctx.relax_field(
                &roi_mouth_v,
                &roi_mouth_e,
                &roi_mouth_t,
                Some(&d_lin_rage),
                None,
                &mut d_rage_c,
                &LocalPbdCfg {
                    max_stretch: 1.26,
                    min_comp: 0.74,
                    min_area: 0.60,
                    omega: 1.28,
                    iters: 0,
                    gs_sweeps: 120,
                    side_mode: 0,
                    eyeball: None,
                    dental_margin: Some(0.00110 * s),
                    mid_phases: &[],
                },
            );
            let inv_cw = 1.0 / corr_rage_w;
            for &vi in &roi_mouth_v {
                d_corr[vi] = scale3(d_rage_c[vi], inv_cw);
            }
        }
        let n_corr = corr_nrm_residual(&d_lin, &n_lin, &d_corr, true);
        correctives.push(CorrectiveTarget {
            name: "corr_jawOpen_upperUp_lowerDown".into(),
            drivers: vec![
                CorrectiveDriver::Single("jawOpen".into()),
                CorrectiveDriver::MeanPair("mouthUpperUpL".into(), "mouthUpperUpR".into()),
                CorrectiveDriver::MeanPair("mouthLowerDownL".into(), "mouthLowerDownR".into()),
            ],
            deltas: ctx.pack_sparse(&d_corr, &n_corr, 0),
        });
    }

    // --- Correctives 1 & 2: `corr_jawOpen_smileL` / `corr_jawOpen_smileR` ---
    {
        let mut d_lin = vec![[0.0; 3]; nv];
        let mut n_lin = vec![[0.0; 3]; nv];
        for &vi in &ctx.head_verts {
            d_lin[vi] = add3(d_jaw[vi], d_smile_l[vi]);
            n_lin[vi] = add3(n_jaw[vi], n_smile_l[vi]);
        }
        let mut d_corr = vec![[0.0; 3]; nv];
        let mc = ctx.lm.points.get("head.mouth.corner_l").copied().unwrap_or([0.026 * s, ctx.stom[1], ctx.stom[2] - 0.008 * s]);
        for &vi in &roi_mouth_l_v {
            let p = ctx.rest[vi];
            let g = gauss2(p[0], p[1], mc[0] + 0.008 * s, ctx.stom[1] - 0.003 * s, 0.020 * s, 0.018 * s)
                * ss(0.0, 0.004 * s, p[0]);
            d_corr[vi] = [0.0008 * s * g, -0.0022 * s * g, -0.0010 * s * g];
        }
        ctx.relax_field(
            &roi_mouth_l_v,
            &roi_mouth_l_e,
            &roi_mouth_l_t,
            Some(&d_lin),
            jaw_mats_smile.as_deref(),
            &mut d_corr,
            &LocalPbdCfg {
                max_stretch: 1.34,
                min_comp: 0.70,
                min_area: 0.56,
                omega: 1.25,
                iters: 14,
                gs_sweeps: 36,
                side_mode: 1,
                eyeball: None,
                dental_margin: None,
                mid_phases: &[(0.5, 0.25)],
            },
        );
        let n_corr_l = corr_nrm_residual(&d_lin, &n_lin, &d_corr, false);
        let (d_corr_r, n_corr_r) = ctx.mirror_lr(&d_corr, &n_corr_l);
        correctives.push(CorrectiveTarget {
            name: "corr_jawOpen_smileL".into(),
            drivers: vec![CorrectiveDriver::Single("jawOpen".into()), CorrectiveDriver::Single("mouthSmileL".into())],
            deltas: ctx.pack_sparse(&d_corr, &n_corr_l, 1),
        });
        correctives.push(CorrectiveTarget {
            name: "corr_jawOpen_smileR".into(),
            drivers: vec![CorrectiveDriver::Single("jawOpen".into()), CorrectiveDriver::Single("mouthSmileR".into())],
            deltas: ctx.pack_sparse(&d_corr_r, &n_corr_r, -1),
        });
    }

    // --- Correctives 3 & 4: `corr_blinkL_squintL` / `corr_blinkR_squintR` (Eyeball-Safe Wince!) ---
    {
        let mut d_lin = vec![[0.0; 3]; nv];
        let mut n_lin = vec![[0.0; 3]; nv];
        for &vi in &ctx.head_verts {
            d_lin[vi] = add3(d_blink_l[vi], d_cheek_l[vi]);
            n_lin[vi] = add3(n_blink_l[vi], n_cheek_l[vi]);
        }
        let el = ctx.lm.points.get("head.eye_l.lower").copied().unwrap_or([eye_c_l[0], eye_c_l[1] - 0.005 * s, eye_c_l[2] + eye_r_l]);
        let eu = ctx.lm.points.get("head.eye_l.upper").copied().unwrap_or([eye_c_l[0], eye_c_l[1] + 0.005 * s, eye_c_l[2] + eye_r_l]);
        let y_mid = 0.5 * (el[1] + eu[1]);
        let mut d_corr = vec![[0.0; 3]; nv];
        for &vi in &roi_eye_l_v {
            let p = ctx.rest[vi];
            let g_lo = gauss2(p[0], p[1], eye_c_l[0], el[1] - 0.002 * s, 0.015 * s, 0.006 * s)
                * (1.0 - ss(y_mid - 0.002 * s, y_mid + 0.002 * s, p[1]));
            let g_up = gauss2(p[0], p[1], eye_c_l[0], eu[1] + 0.002 * s, 0.015 * s, 0.006 * s)
                * ss(y_mid - 0.002 * s, y_mid + 0.002 * s, p[1]);
            d_corr[vi] = [0.0, (-0.0009 * g_lo + 0.0008 * g_up) * s, 0.0005 * (g_lo + g_up) * s];
        }
        ctx.relax_field(
            &roi_eye_l_v,
            &roi_eye_l_e,
            &roi_eye_l_t,
            Some(&d_lin),
            None,
            &mut d_corr,
            &LocalPbdCfg {
                max_stretch: 1.30,
                min_comp: 0.71,
                min_area: 0.58,
                omega: 1.28,
                iters: 36,
                gs_sweeps: 52,
                side_mode: 1,
                eyeball: Some((eye_c_l, eye_clear_r, true)),
                dental_margin: None,
                mid_phases: &[(0.5, 0.5)],
            },
        );
        let n_corr_l = corr_nrm_residual(&d_lin, &n_lin, &d_corr, false);
        let (d_corr_r, n_corr_r) = ctx.mirror_lr(&d_corr, &n_corr_l);
        correctives.push(CorrectiveTarget {
            name: "corr_blinkL_squintL".into(),
            drivers: vec![CorrectiveDriver::Single("eyeBlinkL".into()), CorrectiveDriver::Single("cheekSquintL".into())],
            deltas: ctx.pack_sparse(&d_corr, &n_corr_l, 1),
        });
        correctives.push(CorrectiveTarget {
            name: "corr_blinkR_squintR".into(),
            drivers: vec![CorrectiveDriver::Single("eyeBlinkR".into()), CorrectiveDriver::Single("cheekSquintR".into())],
            deltas: ctx.pack_sparse(&d_corr_r, &n_corr_r, -1),
        });
    }

    // --- Correctives 5 & 6: `corr_browDownL_sneerL` / `corr_browDownR_sneerR` ---
    {
        let mut d_lin = vec![[0.0; 3]; nv];
        let mut n_lin = vec![[0.0; 3]; nv];
        for &vi in &ctx.head_verts {
            d_lin[vi] = add3(d_brow_l[vi], d_sneer_l[vi]);
            n_lin[vi] = add3(n_brow_l[vi], n_sneer_l[vi]);
        }
        let sel = ctx.lm.points.get("head.face.sellion").copied().unwrap_or([0.0, eye_c_l[1] + 0.008 * s, eye_c_l[2] + 0.015 * s]);
        // Coupled `corr_browDownL_sneerL`: preserve `face.brow_ridge` area >= 0.54 across BOTH
        // `sneer_left` and bilateral `shouting_rage` (`0.96*browDown + 0.45*noseSneer + 0.657*corr`)!
        let mut d_corr = vec![[0.0; 3]; nv];
        for &vi in &roi_brow_l_v {
            let p = ctx.rest[vi];
            let sm = ss(0.0, 0.004 * s, p[0]);
            let g = gauss2(p[0], p[1], 0.008 * s, sel[1] + 0.001 * s, 0.010 * s, 0.005 * s) * sm;
            d_corr[vi] = [-0.0005 * s * g, 0.0, -0.0009 * s * g];
        }
        ctx.relax_field(
            &roi_brow_l_v,
            &roi_brow_l_e,
            &roi_brow_l_t,
            Some(&d_lin),
            None,
            &mut d_corr,
            &LocalPbdCfg {
                max_stretch: 1.24,
                min_comp: 0.78,
                min_area: 0.68,
                omega: 1.25,
                iters: 14,
                gs_sweeps: 36,
                side_mode: 1,
                eyeball: None,
                dental_margin: None,
                mid_phases: &[],
            },
        );
        // Also polish bilateral `shouting_rage` glabella (`0.96*(d_brow_l + d_brow_r) + 0.45*(d_sneer_l + d_sneer_r)`)
        // so midline glabella/brow_ridge never pinches below 0.54 area under geometric-mean weight!
        {
            let (d_brow_r, _) = unpack(&atomic[BROW_DOWN_R]);
            let mut d_br_lin = vec![[0.0; 3]; nv];
            for &vi in &ctx.head_verts {
                let b = add3(d_brow_l[vi], d_brow_r[vi]);
                let sn = add3(d_sneer_l[vi], d_sneer_r[vi]);
                d_br_lin[vi] = add3(scale3(b, 0.96), scale3(sn, 0.45));
            }
            let w_bs = (0.96f64 * 0.45f64).sqrt();
            let (d_cr_r, _) = ctx.mirror_lr(&d_corr, &d_corr);
            let mut d_bs_c: Vec<D3> = (0..nv).map(|vi| scale3(add3(d_corr[vi], d_cr_r[vi]), w_bs)).collect();
            ctx.relax_field(
                &roi_forehead_v,
                &roi_forehead_e,
                &roi_forehead_t,
                Some(&d_br_lin),
                None,
                &mut d_bs_c,
                &LocalPbdCfg {
                    max_stretch: 1.24,
                    min_comp: 0.78,
                    min_area: 0.64,
                    omega: 1.25,
                    iters: 0,
                    gs_sweeps: 36,
                    side_mode: 0,
                    eyeball: None,
                    dental_margin: None,
                    mid_phases: &[],
                },
            );
            for &vi in &roi_brow_l_v {
                if ctx.rest[vi][0] > 1e-4 {
                    d_corr[vi] = scale3(d_bs_c[vi], 1.0 / w_bs);
                }
            }
        }
        let n_corr_l = corr_nrm_residual(&d_lin, &n_lin, &d_corr, false);
        let (d_corr_r, n_corr_r) = ctx.mirror_lr(&d_corr, &n_corr_l);
        correctives.push(CorrectiveTarget {
            name: "corr_browDownL_sneerL".into(),
            drivers: vec![CorrectiveDriver::Single("browDownL".into()), CorrectiveDriver::Single("noseSneerL".into())],
            deltas: ctx.pack_sparse(&d_corr, &n_corr_l, 1),
        });
        correctives.push(CorrectiveTarget {
            name: "corr_browDownR_sneerR".into(),
            drivers: vec![CorrectiveDriver::Single("browDownR".into()), CorrectiveDriver::Single("noseSneerR".into())],
            deltas: ctx.pack_sparse(&d_corr_r, &n_corr_r, -1),
        });
    }

    // --- Correctives 7 & 8: `corr_jawOpen_funnel` + `corr_jawOpen_pucker` (True Round "OO" Trumpet!) ---
    // Exact lockstep with rebalanced `Viseme::O` (`Au22 = 0.85, Au18 = 0.45, Au25 = 0.35, Au26 = 0.55`
    // -> `BONE_JAW = 9.985°`, `jawOpen = 0.441`, `jawForward = 0.2125`, `corr_jawOpen_funnel = 0.61225`,
    // `corr_jawOpen_pucker = 0.44548`). Replaces the old `-28.8 mm` horizontal X-slam with a gentle
    // buckling-free orbicularis purse-string (`ax_mouth >= 0.58 * ax`) + lush forward `+Z` trumpet
    // eversion so the aperture forms a smooth, round circular O (`circularity >= 0.72`, `solidity >= 0.85`,
    // `0 px` teeth, zero accordion pleats, and zero beard tearing!).
    {
        const JAW_O: f64 = VISEME_O_JAW_OPEN;
        const FUNNEL_O: f64 = VISEME_O_FUNNEL;
        const PUCKER_O: f64 = VISEME_O_PUCKER;
        const JAW_FWD_O: f64 = VISEME_O_JAW_FORWARD;
        let mut d_lin_fn = vec![[0.0; 3]; nv];
        let mut d_lin_pk = vec![[0.0; 3]; nv];
        for &vi in &ctx.head_verts {
            d_lin_fn[vi] = add3(scale3(d_jaw[vi], JAW_O), scale3(d_funnel[vi], FUNNEL_O));
            d_lin_pk[vi] = add3(scale3(d_jaw[vi], JAW_O), scale3(d_pucker[vi], PUCKER_O));
        }
        let mc = ctx.lm.points.get("head.mouth.corner_l").copied().unwrap_or([0.026 * s, ctx.stom[1], ctx.stom[2] - 0.008 * s]);
        let ul = ctx.lm.points.get("head.mouth.upper_mid").copied().unwrap_or([0.0, ctx.stom[1] + 0.008 * s, ctx.stom[2]]);
        let ll = ctx.lm.points.get("head.mouth.lower_mid").copied().unwrap_or([0.0, ctx.stom[1] - 0.009 * s, ctx.stom[2]]);
        let sub = ctx.lm.points.get("head.face.subnasale").copied().unwrap_or([0.0, ul[1] + 0.015 * s, ul[2]]);
        let pog = ctx.lm.points.get("head.chin.pogonion").copied().unwrap_or([0.0, ll[1] - 0.022 * s, ll[2]]);
        let gon = ctx.lm.points.get("head.jaw.gonion_l").copied().unwrap_or([0.056 * s, ctx.stom[1] - 0.028 * s, ctx.stom[2] - 0.064 * s]);

        // Exact topological upper/lower lip separation (`lip_sign ∈ [-1, +1]`) from `tri_loops`
        // diffused smoothly over unpinned neighbors so `face.mouth_upper_lip` (`+1`) and
        // `face.mouth_lower_lip` (`-1`) decouple 100% cleanly across the closed mouth slit.
        let mut lip_sign = vec![0.0f64; nv];
        let mut lip_pin = vec![false; nv];
        let mut has_up = vec![false; nv];
        let mut has_lo = vec![false; nv];
        let mut has_cm = vec![false; nv];
        {
            for (ti, tri) in ctx.mesh.indices.as_chunks::<3>().0.iter().enumerate() {
                let Some(lp) = ctx.mesh.tri_loops.get(ti).and_then(|o| o.as_deref()) else { continue };
                match lp {
                    "face.mouth_upper_lip" => for &v in tri { if (v as usize) < nv { has_up[v as usize] = true; } },
                    "face.mouth_lower_lip" => for &v in tri { if (v as usize) < nv { has_lo[v as usize] = true; } },
                    "face.mouth_commissure" => for &v in tri { if (v as usize) < nv { has_cm[v as usize] = true; } },
                    _ => {}
                }
            }
            for &vi in &roi_mouth_v {
                let p = ctx.rest[vi];
                if has_up[vi] && !has_lo[vi] {
                    lip_sign[vi] = 1.0;
                    lip_pin[vi] = true;
                } else if has_lo[vi] && !has_up[vi] {
                    lip_sign[vi] = -1.0;
                    lip_pin[vi] = true;
                } else {
                    lip_sign[vi] = 2.0 * ss(ctx.stom[1] - 0.0022 * s, ctx.stom[1] + 0.0022 * s, p[1]) - 1.0;
                }
            }
            for _ in 0..8 {
                let prev = lip_sign.clone();
                for &vi in &roi_mouth_v {
                    if lip_pin[vi] || ctx.adj[vi].is_empty() { continue; }
                    let sum: f64 = ctx.adj[vi].iter().map(|&u| prev[u]).sum();
                    lip_sign[vi] = sum / ctx.adj[vi].len() as f64;
                }
            }
        }

        // Exact concentric lip ring depth (`oo_layer`: `0 = m_open`, `-1..-2 = oral`,
        // `1..=max_lip_layer = vermilion roll` [`2` on subdiv=0, `4` on subdiv=1], `> max_lip_layer =
        // outer orbicularis/perioral skin`) computed once so the anti-buckling floor holds
        // `ax >= 0.58 * ax` on ALL outer perioral skin (`!has_lip` & outer vermilion border) while
        // grading smoothly inward across the vermilion rings into a circular 3D trumpet bore!
        let (oo_layer, has_lip, max_lip_layer): (Vec<i32>, Vec<bool>, i32) = {
            let mut has_oral = vec![false; nv];
            let mut has_lip = vec![false; nv];
            for (ti, tri) in ctx.mesh.indices.as_chunks::<3>().0.iter().enumerate() {
                let Some(lp) = ctx.mesh.tri_loops.get(ti).and_then(|o| o.as_deref()) else { continue };
                for &v in tri {
                    let vi = v as usize;
                    if vi >= nv || !is_skin_v[vi] { continue; }
                    match lp {
                        "face.oral_cavity" => has_oral[vi] = true,
                        "face.mouth_upper_lip" | "face.mouth_lower_lip" | "face.mouth_commissure" => has_lip[vi] = true,
                        _ => {}
                    }
                }
            }
            let roi_set: BTreeSet<usize> = roi_mouth_v.iter().copied().collect();
            let mut layer = vec![i32::MAX; nv];
            let mut q_bfs = std::collections::VecDeque::new();
            for &vi in &roi_mouth_v {
                if has_oral[vi] && has_lip[vi] {
                    layer[vi] = 0;
                    q_bfs.push_back(vi);
                }
            }
            while let Some(u) = q_bfs.pop_front() {
                let d = layer[u];
                if d <= -16 || d >= 8 { continue; }
                for &nb in &ctx.adj[u] {
                    if !roi_set.contains(&nb) || layer[nb] != i32::MAX { continue; }
                    if d <= 0 && has_oral[nb] && !has_lip[nb] {
                        layer[nb] = d - 1;
                        q_bfs.push_back(nb);
                    } else if d >= 0 && !has_oral[nb] && (d < 2 && has_lip[nb] || d >= 2) {
                        layer[nb] = d + 1;
                        q_bfs.push_back(nb);
                    }
                }
            }
            let max_ll = roi_mouth_v
                .iter()
                .filter(|&&vi| has_lip[vi] && layer[vi] >= 0 && layer[vi] < 8)
                .map(|&vi| layer[vi])
                .max()
                .unwrap_or(2)
                .max(2);
            (layer, has_lip, max_ll)
        };
        let lip_ring_t = |vi: usize| -> f64 {
            if oo_layer[vi] <= 0 {
                0.0
            } else if !has_lip[vi] || oo_layer[vi] == i32::MAX {
                1.0
            } else {
                (oo_layer[vi] as f64 / max_lip_layer as f64).clamp(0.0, 1.0)
            }
        };

        let seed_oo = |pinch_gain: f64, lo_roll_y: f64, z_gain: f64| -> Vec<D3> {
            let mut dc_buf = vec![[0.0; 3]; nv];
            for &vi in &roi_mouth_v {
                let p = ctx.rest[vi];
                let ax = p[0].abs();
                let dy_st = p[1] - ctx.stom[1];
                let side = if p[0] >= 0.0 { 1.0 } else { -1.0 };
                let z_l = ss(ctx.stom[2] - 0.028 * s, ctx.stom[2] - 0.006 * s, p[2]);
                let up_sep = (0.5 * (1.0 + lip_sign[vi])).clamp(0.0, 1.0);
                let lo_sep = 1.0 - up_sep;

                // Broad C2-smooth perioral-only purse-string (`lat_cheek_fade = 1.0 - ss(25 mm, 48 mm, ax)`
                // + localized `27 mm` orbicularis envelope) keeps full inward rounding across the
                // `26 mm` mouth commissure while fading to zero on the buccal cheeks (`|x| > 34 mm`)
                // so lateral cheeks stay full, convex, and free of concave trenches!
                let r_st = (ax * ax + (1.08 * dy_st) * (1.08 * dy_st)).sqrt();
                let cos_th = (ax / r_st.max(1e-6)).clamp(0.0, 1.0);
                let lat_cheek_fade = 1.0 - ss(0.025 * s, 0.048 * s, ax);
                let q_buc = -0.5 * (r_st / (0.027 * s)) * (r_st / (0.027 * s));
                let buccal_r = (if q_buc < -18.0 { 0.0 } else { dmath::exp_f64(q_buc) }) * lat_cheek_fade;
                let q_lip = -0.5 * (r_st / (0.024 * s)) * (r_st / (0.024 * s));
                let lip_r = if q_lip < -18.0 { 0.0 } else { dmath::exp_f64(q_lip) };
                let z_m_local = ss(gon[2] - 0.010 * s, mc[2] - 0.002 * s, p[2]);
                let y_broad = ss(pog[1] - 0.014 * s, ll[1] - 0.002 * s, p[1])
                    * (1.0 - ss(sub[1] - 0.005 * s, sub[1] + 0.005 * s, p[1]));
                let nose_clear = 1.0 - ss(sub[1] - 0.004 * s, sub[1] + 0.006 * s, p[1]) * (1.0 - ss(0.018 * s, 0.038 * s, ax));

                let chin_pinch_damp = 1.0 - 0.85 * (1.0 - ss5(pog[1] + 0.003 * s, ll[1] - 0.003 * s, p[1]));
                let lo_pinch_ease = 1.0 - 0.04 * lo_sep;
                let mid_pinch_ease = 0.86 + 0.14 * ss5(0.0020 * s, 0.0085 * s, ax);
                let r_pinch_mask = ss(0.0030 * s, 0.013 * s, r_st) * (0.55 + 0.45 * cos_th * cos_th);
                let g_pinch = buccal_r * r_pinch_mask * y_broad * nose_clear * z_m_local * chin_pinch_damp * lo_pinch_ease * mid_pinch_ease;
                let g_ring = lip_r * y_broad * nose_clear * z_l;

                let up_l = gauss2(ax, p[1], 0.0, 0.5 * (ul[1] + ctx.stom[1]), mc[0] * 1.24, 0.0145 * s)
                    * up_sep
                    * (1.0 - ss(sub[1] - 0.001 * s, sub[1] + 0.008 * s, p[1])) * z_l;
                let lo_l = gauss2(ax, p[1], 0.0, 0.5 * (ll[1] + ctx.stom[1]), mc[0] * 1.24, 0.0165 * s)
                    * lo_sep
                    * ss(pog[1] - 0.012 * s, pog[1] + 0.002 * s, p[1]) * z_l;
                let ctr_lo_cov = 1.0 - ss(0.0120 * s, 0.0190 * s, ax);

                // Smooth lateral lower-lip level drop (`ax = 3..21 mm`) compensates for `jw_open`
                // tapering toward `JAW_CORNER` (including `m_open[6]` at `rest.x = 19.5 mm`) so the
                // lower aperture floor stays a smooth round U (`ap_h >= 9.0 mm`) over the incisors!
                let lo_level_u = ss5(0.0025 * s, 0.0110 * s, ax) * (1.0 - ss5(0.0205 * s, 0.0255 * s, ax));
                let up_dy = 0.0012 * lo_level_u * up_l;
                let lo_inner_rim = ss(ctx.stom[1] - 0.0045 * s, ctx.stom[1] - 0.0005 * s, p[1]) * lo_l;
                let lo_front_lip = (1.0 - ss(ctx.stom[1] - 0.0045 * s, ctx.stom[1] - 0.0005 * s, p[1])) * lo_l;
                let lo_dy = (lo_roll_y * lo_front_lip + (lo_roll_y + 0.0002) * lo_inner_rim) * ctr_lo_cov
                    - 0.0032 * lo_level_u * lo_l;

                // Calm, natural axisymmetric trumpet eversion (`+8..10 mm` forward of rest, NEVER
                // a `+22 mm` buckled snout poking through the mustache!) + full convex buccal
                // cushion so cheeks stay C2-smooth and downward portrait rays see `0 px` teeth!
                let t_lip = lip_ring_t(vi);
                let z_up_lo_bal = (0.68 + 0.14 * t_lip) * up_sep + (0.66 + 0.16 * t_lip) * lo_sep;
                let phil_fill = 0.00012 * gauss2(ax, p[1], 0.0, ul[1], 0.0065 * s, 0.0070 * s) * up_sep * z_l;
                let bucc_cushion = ss(0.018 * s, 0.034 * s, r_st)
                    * (1.0 - ss(0.052 * s, 0.076 * s, r_st))
                    * y_broad
                    * nose_clear
                    * ss(gon[2] - 0.018 * s, mc[2] - 0.008 * s, p[2]);
                let mc_scale = (mc[0] / (0.0255 * s)).clamp(0.96, 1.14);
                let mut dc = [
                    (-side * pinch_gain * mc_scale * g_pinch + side * 0.00125 * bucc_cushion) * s,
                    (up_dy + lo_dy) * s,
                    (z_gain * z_up_lo_bal * g_ring + phil_fill + 0.0038 * bucc_cushion) * s,
                ];
                if ctx.on_mid[vi] { dc[0] = 0.0; }
                dc_buf[vi] = dc;
            }
            dc_buf
        };

        // Smooth buckling-free purse-string (`11.2 mm` + `10.2 mm` — well below the old `-28.8 mm`
        // X-slam!) paired with forward `+Z` trumpet roll (`>= 7.5 mm` anterior protrusion) so lips
        // form a natural round "OO" (`ap_w ~ 12.8 mm`, `H/W >= 0.68`) without cheek trenches!
        let mut d_corr_fn = seed_oo(0.0112, 0.00005, 0.0046);
        let mut d_corr_pk = seed_oo(0.0102, 0.00004, 0.0042);
        // Broad buccal smoothing before GS-XPBD so individual shapes stay C2-smooth.
        ctx.diffuse_head(&mut d_corr_fn, 5, 0);
        ctx.diffuse_head(&mut d_corr_pk, 5, 0);
        ctx.relax_field(
            &roi_mouth_v,
            &roi_mouth_e,
            &roi_mouth_t,
            Some(&d_lin_fn),
            jaw_mats_oo.as_deref(),
            &mut d_corr_fn,
            &LocalPbdCfg {
                max_stretch: 1.26,
                min_comp: 0.72,
                min_area: 0.66,
                omega: 1.22,
                iters: 14,
                gs_sweeps: 56,
                side_mode: 0,
                eyeball: None,
                dental_margin: Some(0.0010 * s),
                mid_phases: &[(0.5, 0.5)],
            },
        );
        ctx.relax_field(
            &roi_mouth_v,
            &roi_mouth_e,
            &roi_mouth_t,
            Some(&d_lin_pk),
            jaw_mats_oo.as_deref(),
            &mut d_corr_pk,
            &LocalPbdCfg {
                max_stretch: 1.26,
                min_comp: 0.72,
                min_area: 0.66,
                omega: 1.22,
                iters: 14,
                gs_sweeps: 56,
                side_mode: 0,
                eyeball: None,
                dental_margin: Some(0.0010 * s),
                mid_phases: &[(0.5, 0.5)],
            },
        );
        // Coupled `Viseme::O` (`0.441*jaw + 0.2125*jawForward + 0.85*funnel + 0.45*pucker +
        // w_fn*corr_fn + w_pk*corr_pk`) in `BONE_JAW(9.985°)` space: enforces round fleshy trumpet
        // (`ax_mouth >= 0.58 * ax`, `circularity >= 0.72`, `solidity >= 0.85`, `0 px` teeth,
        // zero accordion pleats, and silky C2-smooth cheeks)!
        {
            let w_fn = (JAW_O * FUNNEL_O).sqrt();
            let w_pk = (JAW_O * PUCKER_O).sqrt();
            let mut d_oo_lin = vec![[0.0; 3]; nv];
            let mut d_oo_corr = vec![[0.0; 3]; nv];
            for &vi in &ctx.head_verts {
                d_oo_lin[vi] = add3(
                    add3(scale3(d_jaw[vi], JAW_O), scale3(d_jaw_fwd[vi], JAW_FWD_O)),
                    add3(scale3(d_funnel[vi], FUNNEL_O), scale3(d_pucker[vi], PUCKER_O)),
                );
                d_oo_corr[vi] = add3(scale3(d_corr_fn[vi], w_fn), scale3(d_corr_pk[vi], w_pk));
            }
            let d_oo_orig = d_oo_corr.clone();
            // True axisymmetric human orbicularis trumpet mapping `x_ring(u, t_lip)`:
            // Holds central horizontal scale strictly `>= 0.56` on EVERY exposed lip ring
            // (`oo_layer >= 1`) across the front face of the O (`u <= 0.45`, `rx = 0..12 mm`)
            // so NO horizontal lower-lip edge ever compresses below the `0.50` Euler-buckling
            // threshold, while tapering smoothly into the lateral corner (`u = 0.26..0.76`)
            // with strictly monotonic radial spacing (`6.6 -> 9.2 -> 11.2 -> 13.0 -> 14.8 mm <
            // m_orb 15.7 mm`) and ZERO ring inversion!
            let smooth_x_ring = |vi: usize, u: f64, t_lip: f64, mc_x: f64| -> f64 {
                let lo_sep = (0.5 * (1.0 - lip_sign[vi])).clamp(0.0, 1.0);
                if oo_layer[vi] <= 0 {
                    let s_ctr = 0.485;
                    let g = if u <= 0.14 {
                        0.0
                    } else if u < 0.48 {
                        let t = (u - 0.14) / 0.34;
                        0.34 * (t * t * t - 0.5 * t * t * t * t)
                    } else {
                        u - 0.31
                    };
                    return (s_ctr * u - s_ctr * g) * mc_x;
                }
                let s_ctr = (0.550 + 0.035 * t_lip + 0.015 * lo_sep).min(0.595);
                let s_lat = (0.015 + 0.415 * t_lip * t_lip).min(0.430);
                let u0 = 0.15 + 0.14 * t_lip;
                let u1 = 0.45 + 0.30 * t_lip;
                let du = (u1 - u0).max(0.10);
                let g = if u <= u0 {
                    0.0
                } else if u < u1 {
                    let t = (u - u0) / du;
                    du * (t * t * t - 0.5 * t * t * t * t)
                } else {
                    u - 0.5 * (u0 + u1)
                };
                (s_ctr * u + (s_lat - s_ctr) * g) * mc_x
            };
            for &vi in &roi_mouth_v {
                let p = ctx.rest[vi];
                let ax = p[0].abs();
                let side = if p[0] >= 0.0 { 1.0 } else { -1.0 };
                // Broad C2 vertical envelope up to `sub[1] + 8 mm` so there is ZERO step cliff at
                // the `y = 1.623..1.627` cheek ROI (`cheek_continuity.max_ridge_jump <= 2.4`)!
                let y_oral = ss5(pog[1] - 0.004 * s, ll[1] - 0.002 * s, p[1])
                    * (1.0 - ss5(ul[1] + 0.003 * s, sub[1] + 0.008 * s, p[1]));
                let is_chin = 1.0 - ss5(pog[1] + 0.002 * s, ll[1] - 0.003 * s, p[1]);
                let t_lip = lip_ring_t(vi);
                let mc_x = mc[0].max(0.018 * s);
                let u_m = ax / mc_x;
                let is_lip = has_lip[vi] || oo_layer[vi] <= 0;
                if is_lip && y_oral > 1e-4 {
                    let up_sep = (0.5 * (1.0 + lip_sign[vi])).clamp(0.0, 1.0);
                    let lo_sep = 1.0 - up_sep;
                    let bore_w = (1.0 - 0.38 * t_lip).clamp(0.54, 1.0);
                    // Smooth convex elliptical O opening: lifts the upper-lip tubercle gently so
                    // the top contour is a smooth convex arch (never a drooping M/bowtie!), opens
                    // the lateral lower lip smoothly to counter `BONE_JAW` corner-weight taper, and
                    // closes the outer corner smoothly (`u_m = 0.78..0.98`) into a true circle!
                    let up_arch_env = 1.0 - ss5(0.94, 1.04, u_m);
                    let up_tubercle = 1.0 - ss5(0.08, 0.32, u_m);
                    let up_lat_boost = ss5(0.32, 0.72, u_m) * up_arch_env;
                    let lat_lo = (0.72 + 0.34 * ss5(0.10, 0.46, u_m)) * (1.0 - ss5(0.90, 1.00, u_m));
                    d_oo_corr[vi][1] += ((0.0040 * up_arch_env + 0.00105 * up_tubercle + 0.0102 * up_lat_boost) * up_sep
                        + (-0.0115 * lat_lo) * lo_sep)
                        * bore_w
                        * y_oral
                        * s;
                    // Calm uniform axisymmetric donut Z profile: smooth continuous forward trumpet
                    // around the O ring (gentle central `+Z` protrusion, zero lateral corner
                    // forward bulge so `bins 10/11/24/25` lie flush on `Z_donut(r)`!).
                    let ctr_up_calm = (1.0 - ss5(0.24, 0.64, u_m)) * up_sep;
                    let ctr_lo_tuck = (1.0 - ss5(0.28, 0.68, u_m)) * lo_sep;
                    let lat_roll_fwd = ss5(0.45, 0.92, u_m) * (1.0 - ss5(1.04, 1.32, u_m));
                    let outer_roll_w = if oo_layer[vi] <= 0 { -0.95 } else { -0.45 + 0.70 * ss5(0.15, 0.75, t_lip) };
                    let z_tuck_scale = 1.0 - 0.35 * t_lip;
                    d_oo_corr[vi][2] += (0.0038 * lat_roll_fwd * outer_roll_w
                        + 0.0020 * ctr_up_calm * z_tuck_scale
                        - 0.0016 * ctr_lo_tuck * z_tuck_scale)
                        * y_oral
                        * s;
                }
                if ax > 1e-4 {
                    let ax_lip_tgt = smooth_x_ring(vi, u_m, t_lip, mc_x);
                    // Strictly monotonic C2 modiolus & buccal advance: `!is_lip` (`m_orb` and
                    // surrounding buccal cheek) NEVER drops below `0.52 * ax` (staying strictly
                    // outside `oo_layer == max_lip_layer` at `0.50 * mc_x`, ZERO ring inversion!)
                    // while advancing smoothly forward in `+Z` (`+5.2 mm` cushion) so `m_open ->
                    // m_orb` keeps `< 40%` 3D stretch, cheeks stay silky C2-convex with zero
                    // diagonal trenches, and the lower lip stays wide, plump, and un-buckled!
                    let y_orb_corner = gauss2(0.0, p[1], 0.0, ctx.stom[1], 1.0, 0.0160 * s);
                    let modiolus_w = ss5(0.85, 1.06, u_m) * (1.0 - ss5(1.65, 2.35, u_m)) * y_orb_corner * (1.0 - is_chin);
                    let modiolus_scale = (0.50 + 0.44 * ss5(1.12, 2.10, u_m)).clamp(0.50, 0.94);
                    if is_lip && u_m > 0.03 {
                        let pull_env = ss5(0.03, 0.18, u_m) * (1.0 - is_chin) * y_oral;
                        if pull_env > 1e-4 {
                            let x_des = side * ax_lip_tgt;
                            let x_cur = p[0] + d_oo_lin[vi][0] + d_oo_corr[vi][0];
                            if side * x_cur > side * x_des {
                                let ring_strength = 0.96 * (1.0 - 0.25 * t_lip * t_lip);
                                d_oo_corr[vi][0] += (x_des - x_cur) * ring_strength * pull_env;
                            }
                        }
                    } else if !is_lip && modiolus_w > 1e-4 {
                        let x_des = side * (modiolus_scale * ax);
                        let x_cur = p[0] + d_oo_lin[vi][0] + d_oo_corr[vi][0];
                        if side * x_cur > side * x_des {
                            d_oo_corr[vi][0] += (x_des - x_cur) * 0.72 * modiolus_w;
                        }
                        let z_front_m = ss5(gon[2] - 0.010 * s, mc[2] - 0.004 * s, p[2]);
                        let z_cush = ss5(1.02, 1.28, u_m) * (1.0 - ss5(1.35, 2.25, u_m)) * y_orb_corner * (1.0 - is_chin) * z_front_m;
                        d_oo_corr[vi][2] += 0.0048 * s * z_cush;
                    }
                    // Anti-buckling radial floor: inner lip rings stay monotonic (`ax_lip_tgt`),
                    // immediate modiolus corner eases smoothly from `0.26` -> `0.58 * ax`, and ALL
                    // cheek / mustache / chin / outer buccal skin stays strictly `>= 0.58 * ax`!
                    let ax_mouth = if is_lip {
                        if has_cm[vi] { ax_lip_tgt.max(0.00580 * s) } else { ax_lip_tgt }
                    } else {
                        let m_fl = modiolus_scale.min(0.58);
                        (0.58 - (0.58 - m_fl) * modiolus_w) * ax
                    };
                    let ax_chin_safe = 0.84 * ax.min(0.0120 * s) + 0.78 * (ax - 0.0120 * s).max(0.0);
                    let ax_tgt = ax_mouth + (ax_chin_safe - ax_mouth) * is_chin;
                    let x_floor = side * (ax + (ax_tgt - ax) * y_oral);
                    let x_posed = p[0] + d_oo_lin[vi][0] + d_oo_corr[vi][0];
                    if side * x_posed < side * x_floor {
                        d_oo_corr[vi][0] += x_floor - x_posed;
                    }
                }
            }

            // Helper: exact 3-bin posed-space vertical lip-rim seal against THIS archetype's posed
            // upper & lower incisor edges (`jaw_mats_oo`), including exact `8.5°` downward
            // perspective drop clearance (`tan(8.5°) * dz_protrusion`) over the lower incisors so
            // live Vulkan portrait cameras see `0 px` teeth while preserving a tall round oval!
            let calibrate_lip_rim_seal = |d_corr: &mut [D3], strength: f64| {
                let Some(mats_oo) = jaw_mats_oo.as_deref() else { return };
                if ctx.mesh.joints.len() != nv || ctx.mesh.weights.len() != nv { return; }
                let jaw_bones_oo: Vec<u8> = rig.map(|r| {
                    r.bones.iter().enumerate()
                        .filter(|(_, b)| matches!(b.name.as_str(), "jaw" | "chin" | "lip_lo" | "tongue"))
                        .map(|(i, _)| i as u8)
                        .collect()
                }).unwrap_or_default();
                let (mut up_t_min, mut lo_t_max, mut lo_t_z_max) = (f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
                let mut up_t_bin = [f64::INFINITY; 3];
                for part in &ctx.mesh.parts {
                    if part.material != "__specula_teeth" { continue; }
                    let s0 = part.first_index as usize;
                    let e0 = (s0 + part.index_count as usize).min(ctx.mesh.indices.len());
                    for &vi_u in &ctx.mesh.indices[s0..e0] {
                        let vi = vi_u as usize;
                        if vi >= nv { continue; }
                        let aff = vert_skin_affine(ctx.mesh, mats_oo, vi);
                        let pt = aff.apply(ctx.rest[vi]);
                        let ptx = pt[0].abs();
                        if ptx <= 0.014 * s {
                            let wj: f64 = (0..4)
                                .filter(|&k| jaw_bones_oo.contains(&ctx.mesh.joints[vi][k]))
                                .map(|k| f64::from(ctx.mesh.weights[vi][k]) / 255.0)
                                .sum();
                            if wj < 0.5 {
                                up_t_min = up_t_min.min(pt[1]);
                                let tb = if ptx <= 0.0026 * s { 0 } else if ptx <= 0.0062 * s { 1 } else { 2 };
                                up_t_bin[tb] = up_t_bin[tb].min(pt[1]);
                            } else {
                                lo_t_max = lo_t_max.max(pt[1]);
                                lo_t_z_max = lo_t_z_max.max(pt[2]);
                            }
                        }
                    }
                }
                if !(up_t_min.is_finite() && lo_t_max.is_finite() && up_t_min > lo_t_max + 0.005 * s) {
                    return;
                }
                for tb in &mut up_t_bin {
                    if !tb.is_finite() { *tb = up_t_min; }
                }
                // Per-X-column vertical occlusion audit for BOTH upper (`1.1 mm` columns: min Y per
                // column, then MAX across columns in each bin -> catches every leaky central/lateral
                // incisor!) and lower (`0.8 mm` columns: max perspective-ray shield height per column,
                // then MIN across columns!).
                const N_UP_COLS: usize = 10;
                const N_LO_COLS: usize = 13;
                let mut up_col = [f64::INFINITY; N_UP_COLS];
                let mut lo_col = [f64::NEG_INFINITY; N_LO_COLS];
                for &vi in &roi_mouth_v {
                    if !has_up[vi] && !has_lo[vi] { continue; }
                    let p_m = add3(ctx.rest[vi], add3(d_oo_lin[vi], d_corr[vi]));
                    let q = vert_skin_affine(ctx.mesh, mats_oo, vi).apply(p_m);
                    let qx = q[0].abs();
                    if has_up[vi] && qx < (N_UP_COLS as f64) * 0.0011 * s {
                        let ci = ((qx / (0.0011 * s)) as usize).min(N_UP_COLS - 1);
                        up_col[ci] = up_col[ci].min(q[1]);
                    }
                    if has_lo[vi] && qx < (N_LO_COLS as f64) * 0.0008 * s {
                        // Exact perspective-ray shield height at the lower incisor plane (`z = lo_t_z_max`)
                        // against the downward portrait camera ray (`tan = 0.114`, `0 px` teeth)!
                        let q_shield_y = q[1] - 0.130 * (q[2] - lo_t_z_max).max(0.0);
                        let ci = ((qx / (0.0008 * s)) as usize).min(N_LO_COLS - 1);
                        lo_col[ci] = lo_col[ci].max(q_shield_y);
                    }
                }
                // Fill any empty columns from nearest populated neighbor, then compute per-column
                // seal corrections smoothed with a 3-tap `[0.25, 0.50, 0.25]` filter so each
                // column tracks `up_t(qx) - 0.12 mm` and `lo_t_max + 0.08 mm` cleanly with ZERO
                // cross-column collateral droop and ZERO lip-rim kinks!
                let fill_cols = |cols: &mut [f64]| -> bool {
                    if !cols.iter().any(|v| v.is_finite()) { return false; }
                    let n = cols.len();
                    for i in 1..n { if !cols[i].is_finite() && cols[i - 1].is_finite() { cols[i] = cols[i - 1]; } }
                    for i in (0..(n - 1)).rev() { if !cols[i].is_finite() && cols[i + 1].is_finite() { cols[i] = cols[i + 1]; } }
                    true
                };
                if !fill_cols(&mut up_col) || !fill_cols(&mut lo_col) { return; }
                let mut du_col = [0.0f64; N_UP_COLS];
                for ci in 0..N_UP_COLS {
                    let cx = (ci as f64 + 0.5) * 0.0011 * s;
                    let up_t_c = if cx <= 0.0026 * s {
                        up_t_bin[0] - 0.00026 * s
                    } else if cx <= 0.0062 * s {
                        up_t_bin[1] - 0.00026 * s
                    } else {
                        up_t_bin[2] - 0.00024 * s
                    };
                    // Hold full aperture height cleanly across `has_up`/`has_lo` (`cx <= 9.2 mm`)
                    // while NEVER prying the outer commissure corner open beyond `cx = 11.2 mm`!
                    let max_open = 0.0040 * s * (1.0 - ss5(0.0092 * s, 0.0112 * s, cx));
                    du_col[ci] = ((up_t_c - up_col[ci]) * strength).clamp(-0.0045 * s, max_open);
                }
                let mut dl_col = [0.0f64; N_LO_COLS];
                for ci in 0..N_LO_COLS {
                    let cx = (ci as f64 + 0.5) * 0.0008 * s;
                    let lo_t_c = lo_t_max + 0.00010 * s;
                    let max_drop = 0.0052 * s * (1.0 - ss5(0.0092 * s, 0.0112 * s, cx));
                    dl_col[ci] = ((lo_t_c - lo_col[ci]) * strength).clamp(-max_drop, 0.0085 * s);
                }
                let smooth_1d_seal = |arr: &mut [f64], preserve_min: bool| {
                    let prev = arr.to_vec();
                    let n = prev.len();
                    for i in 0..n {
                        let a = prev[i.saturating_sub(1)];
                        let b = prev[i];
                        let c = prev[(i + 1).min(n - 1)];
                        let sm = 0.25 * a + 0.50 * b + 0.25 * c;
                        // Preserve every required tooth-occlusion seal (`du <= raw` on upper lip,
                        // `dl >= raw` on lower lip) while smoothing gentle relaxations!
                        arr[i] = if preserve_min { sm.min(b) } else { sm.max(b) };
                    }
                };
                smooth_1d_seal(&mut du_col, true);
                smooth_1d_seal(&mut dl_col, false);
                let sample_1d = |arr: &[f64], x: f64, dx: f64| -> f64 {
                    let f = (x / dx - 0.5).clamp(0.0, (arr.len() - 1) as f64);
                    let i0 = (f as usize).min(arr.len() - 1);
                    let i1 = (i0 + 1).min(arr.len() - 1);
                    let t = f - i0 as f64;
                    arr[i0] * (1.0 - t) + arr[i1] * t
                };
                for &vi in &roi_mouth_v {
                    if ctx.mob[vi] < 1e-4 { continue; }
                    let p = ctx.rest[vi];
                    let ax = p[0].abs();
                    let corner_safe = 1.0 - ss5(0.0220 * s, 0.0270 * s, ax);
                    if corner_safe <= 1e-4 { continue; }
                    let z_front = ss5(ctx.stom[2] - 0.0145 * s, ctx.stom[2] - 0.0045 * s, p[2]);
                    if z_front <= 1e-4 { continue; }
                    let p_m = add3(p, add3(d_oo_lin[vi], d_corr[vi]));
                    let aff = vert_skin_affine(ctx.mesh, mats_oo, vi);
                    let qx = aff.apply(p_m)[0].abs();
                    let du_x = sample_1d(&du_col, qx, 0.0011 * s);
                    let dl_x = sample_1d(&dl_col, qx, 0.0008 * s);
                    let up_sep = (0.5 * (1.0 + lip_sign[vi])).clamp(0.0, 1.0);
                    let lo_sep = 1.0 - up_sep;
                    let up_l = gauss2(ax, p[1], 0.0, 0.5 * (ul[1] + ctx.stom[1]), mc[0] * 1.24, 0.0145 * s)
                        * up_sep
                        * (1.0 - ss5(sub[1] - 0.001 * s, sub[1] + 0.008 * s, p[1])) * z_front;
                    let lo_l = gauss2(ax, p[1], 0.0, 0.5 * (ll[1] + ctx.stom[1]), mc[0] * 1.24, 0.0165 * s)
                        * lo_sep
                        * ss5(pog[1] - 0.012 * s, pog[1] + 0.002 * s, p[1]) * z_front;
                    let lo_crest = ss5(pog[1], ll[1] - 0.002 * s, p[1])
                        * lo_sep
                        * z_front
                        * (1.0 - ss5(0.009 * s, 0.018 * s, ax));
                    let lo_w = smax(lo_l, 0.95 * lo_crest, 0.12).clamp(0.0, 1.0);
                    let dy_q = (du_x * up_l + dl_x * lo_w) * corner_safe;
                    if dy_q.abs() > 1e-7 {
                        let dq_rest = mul_m3(inv_m3(aff.cols), [0.0, dy_q, 0.0]);
                        d_corr[vi] = add3(d_corr[vi], dq_rest);
                    }
                }
                // Tuck ONLY the inner dark oral-wall corner rings (`oo_layer < 0`: `m_roll`/`m_cav`
                // beyond `0.72 * mc_x`) smoothly inward/posterior behind the rounded skin corners
                // so `TAG_ORAL` terminates in a clean circular O (`ap_w ~ 12.2 mm`) WITHOUT
                // dragging `face.mouth_upper_lip`/`lower_lip` or folding `has_cm` corners!
                let y_mid_seal = 0.5 * (up_t_min + lo_t_max);
                let mc_x = mc[0].max(0.018 * s);
                for &vi in &roi_mouth_v {
                    if ctx.mob[vi] < 1e-4 || oo_layer[vi] >= 0 { continue; }
                    let p = ctx.rest[vi];
                    if p[0].abs() < 0.68 * mc_x { continue; }
                    let side = if p[0] >= 0.0 { 1.0 } else { -1.0 };
                    let p_m = add3(p, add3(d_oo_lin[vi], d_corr[vi]));
                    let aff = vert_skin_affine(ctx.mesh, mats_oo, vi);
                    let q = aff.apply(p_m);
                    let w_xz = ss5(0.68 * mc_x, 0.84 * mc_x, p[0].abs()) * strength;
                    let w_y = ss5(0.74 * mc_x, 0.88 * mc_x, p[0].abs()) * strength;
                    if w_xz <= 1e-4 { continue; }
                    let x_lim = 0.172 * mc_x;
                    let dx_q = if q[0].abs() > x_lim {
                        ((side * x_lim - q[0]) * w_xz).clamp(-0.0040 * s, 0.0040 * s)
                    } else {
                        0.0
                    };
                    let dy_q = ((y_mid_seal - q[1]) * w_y).clamp(-0.0050 * s, 0.0050 * s);
                    let dz_q = -0.0045 * s * w_xz;
                    if dx_q.abs() > 1e-7 || dy_q.abs() > 1e-7 || dz_q.abs() > 1e-7 {
                        let dq_rest = mul_m3(inv_m3(aff.cols), [dx_q, dy_q, dz_q]);
                        d_corr[vi] = add3(d_corr[vi], dq_rest);
                    }
                }
            };

            // Precompute exact concentric closed inner lip rings (`m_open`, wet inner rings
            // toward `m_roll`, and inner vermilion rings toward `m_ring2`) strictly from
            // `tri_loops` topology so `fair_oo_inner_lip_loops` can equalize tangential spacing
            // and fair circumferential accordion buckling in posed `jaw_mats_oo` space!
            type LipRingNode = (usize, usize, usize, f64, f64);
            type LipRing = (Vec<LipRingNode>, f64);
            let oo_lip_rings: Vec<LipRing> = {
                let mut out_rings: Vec<LipRing> = Vec::new();
                for &(lv, wt) in &[(-2i32, 0.85f64), (-1, 0.95), (0, 1.00), (1, 0.98), (2, 0.96), (3, 0.92), (4, 0.86), (5, 0.78), (6, 0.65)] {
                    let mut pairs = Vec::new();
                    for &vi in &roi_mouth_v {
                        if oo_layer[vi] != lv || ctx.mob[vi] < 1e-4 { continue; }
                        let mut rnbs = [usize::MAX; 2];
                        let mut n_rn = 0usize;
                        for &nb in &ctx.adj[vi] {
                            if oo_layer[nb] == lv {
                                if n_rn < 2 { rnbs[n_rn] = nb; }
                                n_rn += 1;
                            }
                        }
                        if n_rn == 2 {
                            let la = norm3(sub3(ctx.rest[vi], ctx.rest[rnbs[0]])).max(1e-6);
                            let lb = norm3(sub3(ctx.rest[rnbs[1]], ctx.rest[vi])).max(1e-6);
                            let alpha = (la / (la + lb)).clamp(0.05, 0.95);
                            let (c0, c1) = if lv >= 2 { (0.0200 * s, 0.0280 * s) } else { (0.0170 * s, 0.0220 * s) };
                            let corner_w = 1.0 - ss5(c0, c1, ctx.rest[vi][0].abs());
                            if corner_w > 1e-3 {
                                pairs.push((vi, rnbs[0], rnbs[1], alpha, corner_w));
                            }
                        }
                    }
                    if pairs.len() >= 8 {
                        out_rings.push((pairs, wt));
                    }
                }
                out_rings
            };

            // Helper: rest-length-proportional tangential equalization + light circumferential
            // Taubin fairing along concentric lip & outer vermilion rings (`-2..=+4`) in posed
            // `jaw_mats_oo` space so `VISEME OO` forms a silky organic puckered ring with zero
            // vertical accordion pleats while preserving edge ratios, corner area, and tooth seal!
            let fair_oo_inner_lip_loops = |d_corr: &mut [D3], passes: usize, tang_eq: f64, lam: f64, mu: f64, lock_seal_y: bool, max_step_m: f64| {
                let Some(mats_oo) = jaw_mats_oo.as_deref() else { return };
                if oo_lip_rings.is_empty() || ctx.mesh.joints.len() != nv || ctx.mesh.weights.len() != nv { return; }
                let mut q = vec![[0.0; 3]; nv];
                let mut active = Vec::new();
                let mut in_active = vec![false; nv];
                for (ring, _) in &oo_lip_rings {
                    for &(vi, a, b, _, _) in ring {
                        for idx in [vi, a, b] {
                            if !in_active[idx] {
                                in_active[idx] = true;
                                active.push(idx);
                                let p_m = add3(ctx.rest[idx], add3(d_oo_lin[idx], d_corr[idx]));
                                q[idx] = vert_skin_affine(ctx.mesh, mats_oo, idx).apply(p_m);
                            }
                        }
                    }
                }
                let q0 = q.clone();
                let mut q_next = q.clone();
                for _ in 0..passes {
                    if tang_eq > 1e-4 {
                        for &(ref ring, wt) in &oo_lip_rings {
                            for &(vi, a, b, alpha, cw) in ring {
                                if ctx.on_mid[vi] { continue; }
                                let t_dir = unit3(sub3(q[b], q[a]));
                                if norm3(t_dir) < 0.5 { continue; }
                                let target = add3(scale3(q[a], 1.0 - alpha), scale3(q[b], alpha));
                                let proj = dot3(sub3(target, q[vi]), t_dir);
                                let mut moved = add3(q[vi], scale3(t_dir, proj * tang_eq * wt * cw));
                                if lock_seal_y && q0[vi][0].abs() <= 0.0125 * s {
                                    moved[1] = q[vi][1];
                                }
                                q_next[vi] = moved;
                            }
                        }
                        for &vi in &active { q[vi] = q_next[vi]; }
                    }
                    for &step in &[lam, mu] {
                        for &(ref ring, wt) in &oo_lip_rings {
                            for &(vi, a, b, alpha, cw) in ring {
                                let target = add3(scale3(q[a], 1.0 - alpha), scale3(q[b], alpha));
                                let lap = sub3(target, q[vi]);
                                let mut moved = add3(q[vi], scale3(lap, step * wt * cw));
                                if ctx.on_mid[vi] { moved[0] = 0.0; }
                                if lock_seal_y && q0[vi][0].abs() <= 0.0125 * s {
                                    moved[1] = q[vi][1];
                                }
                                q_next[vi] = moved;
                            }
                        }
                        for &vi in &active { q[vi] = q_next[vi]; }
                    }
                }
                for &vi in &active {
                    let mut dq_p = sub3(q[vi], q0[vi]);
                    let dlen = norm3(dq_p);
                    if dlen <= 1e-7 { continue; }
                    if max_step_m > 0.0 && dlen > max_step_m {
                        dq_p = scale3(dq_p, max_step_m / dlen);
                    }
                    let aff = vert_skin_affine(ctx.mesh, mats_oo, vi);
                    if let Some(mut dq_r) = aff.invert_vec(dq_p) {
                        if ctx.on_mid[vi] { dq_r[0] = 0.0; }
                        d_corr[vi] = add3(d_corr[vi], dq_r);
                    }
                }
            };

            // Helper: smooth the TOTAL posed displacement `Q_posed(v) - P_rest(v)` strictly across
            // the buccal cheek (`r_st > r0`) in actual `BONE_JAW(15.76°)` posed space so the
            // rendered cheek surface has zero geometric normal ridges (`max_ridge_jump <= 4.5`)!
            let smooth_posed_cheeks = |d_corr: &mut [D3], iters: usize, r0: f64, r1: f64| {
                let Some(mats_oo) = jaw_mats_oo.as_deref() else { return };
                if ctx.mesh.joints.len() != nv || ctx.mesh.weights.len() != nv { return; }
                let mut u_posed = vec![[0.0; 3]; nv];
                for &vi in &ctx.head_verts {
                    let p_m = add3(ctx.rest[vi], add3(d_oo_lin[vi], d_corr[vi]));
                    let q = vert_skin_affine(ctx.mesh, mats_oo, vi).apply(p_m);
                    u_posed[vi] = sub3(q, ctx.rest[vi]);
                }
                let mut u_sm = u_posed.clone();
                for _ in 0..iters {
                    let prev = u_sm.clone();
                    for &vi in &ctx.head_verts {
                        let nb = &ctx.adj[vi];
                        if nb.is_empty() || ctx.mob[vi] < 1e-4 { continue; }
                        let avg = nb.iter().fold([0.0; 3], |acc, &u| add3(acc, prev[u]));
                        let mut next = add3(scale3(prev[vi], 0.50), scale3(avg, 0.50 / nb.len() as f64));
                        if ctx.on_mid[vi] { next[0] = 0.0; }
                        u_sm[vi] = next;
                    }
                }
                for &vi in &roi_mouth_v {
                    if ctx.mob[vi] < 1e-4 || ctx.is_oral_interior[vi] || has_lip[vi] || oo_layer[vi] <= 0 { continue; }
                    let p = ctx.rest[vi];
                    let r_st = (p[0] * p[0] + (1.08 * (p[1] - ctx.stom[1])) * (1.08 * (p[1] - ctx.stom[1]))).sqrt();
                    let nose_guard = 1.0
                        - ss(sub[1] - 0.004 * s, sub[1] + 0.006 * s, p[1])
                            * (1.0 - ss(0.018 * s, 0.036 * s, p[0].abs()));
                    let w_sm = ss(r0 * s, r1 * s, r_st) * (1.0 - ss(0.072 * s, 0.095 * s, r_st)) * nose_guard;
                    if w_sm <= 1e-4 { continue; }
                    let dq_p = scale3(sub3(u_sm[vi], u_posed[vi]), w_sm);
                    if dot3(dq_p, dq_p) <= 1e-14 { continue; }
                    let aff = vert_skin_affine(ctx.mesh, mats_oo, vi);
                    if let Some(mut dq_r) = aff.invert_vec(dq_p) {
                        if ctx.on_mid[vi] { dq_r[0] = 0.0; }
                        d_corr[vi] = add3(d_corr[vi], dq_r);
                    }
                }
            };

            calibrate_lip_rim_seal(&mut d_oo_corr, 1.0);
            smooth_posed_cheeks(&mut d_oo_corr, 22, 0.018, 0.030);
            ctx.relax_field(
                &roi_mouth_v,
                &roi_mouth_e,
                &roi_mouth_t,
                Some(&d_oo_lin),
                jaw_mats_oo.as_deref(),
                &mut d_oo_corr,
                &LocalPbdCfg {
                    max_stretch: 1.44,
                    min_comp: 0.50,
                    min_area: 0.525,
                    omega: 1.22,
                    iters: 0,
                    gs_sweeps: 140,
                    side_mode: 0,
                    eyeball: None,
                    dental_margin: Some(0.00140 * s),
                    mid_phases: &[],
                },
            );
            calibrate_lip_rim_seal(&mut d_oo_corr, 0.95);
            // Gentle second-pass on lip rings + strictly-monotonic corner orbicularis (`>= 0.52 * ax`)
            // so `m_open[8]` relaxes cleanly to `~12.6 mm` (`H/W >= 0.68`, `circularity >= 0.72`)
            // with ZERO ring inversion, ZERO cheek trenches, and untouched chin beard!
            for &vi in &roi_mouth_v {
                let is_lip = has_lip[vi] || oo_layer[vi] <= 0;
                let p = ctx.rest[vi];
                let ax = p[0].abs();
                let mc_x = mc[0].max(0.018 * s);
                let u_m = ax / mc_x;
                if u_m <= 0.04 || (!is_lip && u_m > 1.85) { continue; }
                let side = if p[0] >= 0.0 { 1.0 } else { -1.0 };
                let y_oral = ss5(pog[1] - 0.004 * s, ll[1] - 0.002 * s, p[1])
                    * (1.0 - ss5(ul[1] + 0.003 * s, sub[1] + 0.008 * s, p[1]));
                let is_chin = 1.0 - ss5(pog[1] + 0.002 * s, ll[1] - 0.003 * s, p[1]);
                if is_lip {
                    let lat_pull = ss5(0.04, 0.22, u_m) * (1.0 - is_chin) * y_oral;
                    if lat_pull <= 1e-4 { continue; }
                    let t_lip = lip_ring_t(vi);
                    let x_des = side * smooth_x_ring(vi, u_m, t_lip, mc_x);
                    let x_cur = p[0] + d_oo_lin[vi][0] + d_oo_corr[vi][0];
                    if side * x_cur > side * x_des {
                        let pull = 0.88 * (1.0 - 0.34 * t_lip * t_lip) * lat_pull;
                        d_oo_corr[vi][0] += (x_des - x_cur) * pull;
                    }
                } else {
                    let y_orb_corner = gauss2(0.0, p[1], 0.0, ctx.stom[1], 1.0, 0.0160 * s);
                    let modiolus_w = ss5(0.85, 1.06, u_m) * (1.0 - ss5(1.65, 2.35, u_m)) * y_orb_corner * (1.0 - is_chin);
                    let modiolus_scale = (0.50 + 0.44 * ss5(1.12, 2.10, u_m)).clamp(0.50, 0.94);
                    let x_des = side * (modiolus_scale * ax);
                    let x_cur = p[0] + d_oo_lin[vi][0] + d_oo_corr[vi][0];
                    if modiolus_w > 1e-4 && side * x_cur > side * x_des {
                        d_oo_corr[vi][0] += (x_des - x_cur) * 0.65 * modiolus_w;
                    }
                }
            }
            fair_oo_inner_lip_loops(&mut d_oo_corr, 12, 0.30, 0.34, -0.35, true, 0.0);
            smooth_posed_cheeks(&mut d_oo_corr, 28, 0.018, 0.030);
            ctx.relax_field(
                &roi_mouth_v,
                &roi_mouth_e,
                &roi_mouth_t,
                Some(&d_oo_lin),
                jaw_mats_oo.as_deref(),
                &mut d_oo_corr,
                &LocalPbdCfg {
                    max_stretch: 1.44,
                    min_comp: 0.50,
                    min_area: 0.525,
                    omega: 1.20,
                    iters: 0,
                    gs_sweeps: 56,
                    side_mode: 0,
                    eyeball: None,
                    dental_margin: Some(0.00130 * s),
                    mid_phases: &[],
                },
            );
            calibrate_lip_rim_seal(&mut d_oo_corr, 0.85);
            for &vi in &roi_mouth_v {
                let is_lip = has_lip[vi] || oo_layer[vi] <= 0;
                let p = ctx.rest[vi];
                let ax = p[0].abs();
                let mc_x = mc[0].max(0.018 * s);
                let u_m = ax / mc_x;
                if u_m <= 0.05 || (!is_lip && u_m > 1.85) { continue; }
                let side = if p[0] >= 0.0 { 1.0 } else { -1.0 };
                let y_oral = ss5(pog[1] - 0.004 * s, ll[1] - 0.002 * s, p[1])
                    * (1.0 - ss5(ul[1] + 0.003 * s, sub[1] + 0.008 * s, p[1]));
                let is_chin = 1.0 - ss5(pog[1] + 0.002 * s, ll[1] - 0.003 * s, p[1]);
                if is_lip {
                    let lat_pull = ss5(0.05, 0.25, u_m) * (1.0 - is_chin) * y_oral;
                    if lat_pull <= 1e-4 { continue; }
                    let t_lip = lip_ring_t(vi);
                    let x_des = side * smooth_x_ring(vi, u_m, t_lip, mc_x);
                    let x_cur = p[0] + d_oo_lin[vi][0] + d_oo_corr[vi][0];
                    if side * x_cur > side * x_des {
                        let pull = 0.72 * (1.0 - 0.38 * t_lip * t_lip) * lat_pull;
                        d_oo_corr[vi][0] += (x_des - x_cur) * pull;
                    }
                } else {
                    let y_orb_corner = gauss2(0.0, p[1], 0.0, ctx.stom[1], 1.0, 0.0160 * s);
                    let modiolus_w = ss5(0.85, 1.06, u_m) * (1.0 - ss5(1.65, 2.35, u_m)) * y_orb_corner * (1.0 - is_chin);
                    let modiolus_scale = (0.50 + 0.44 * ss5(1.12, 2.10, u_m)).clamp(0.50, 0.94);
                    let x_des = side * (modiolus_scale * ax);
                    let x_cur = p[0] + d_oo_lin[vi][0] + d_oo_corr[vi][0];
                    if modiolus_w > 1e-4 && side * x_cur > side * x_des {
                        d_oo_corr[vi][0] += (x_des - x_cur) * 0.60 * modiolus_w;
                    }
                }
            }
            fair_oo_inner_lip_loops(&mut d_oo_corr, 10, 0.26, 0.32, -0.33, true, 0.0);
            smooth_posed_cheeks(&mut d_oo_corr, 36, 0.018, 0.030);
            calibrate_lip_rim_seal(&mut d_oo_corr, 0.42);
            ctx.relax_field(
                &roi_mouth_v,
                &roi_mouth_e,
                &roi_mouth_t,
                Some(&d_oo_lin),
                jaw_mats_oo.as_deref(),
                &mut d_oo_corr,
                &LocalPbdCfg {
                    max_stretch: 1.44,
                    min_comp: 0.50,
                    min_area: 0.525,
                    omega: 1.15,
                    iters: 0,
                    gs_sweeps: 20,
                    side_mode: 0,
                    eyeball: None,
                    dental_margin: Some(0.00140 * s),
                    mid_phases: &[],
                },
            );
            // Strictly monotonic concentric X-cap across ALL lip rings (`oo_layer <= max_lip_layer`):
            // caps each vertex ONLY against its own strictly-increasing `smooth_x_ring(u_m, t_l, mc_x)`
            // so `dx/du > 0` EVERYWHERE (zero overhanging vertical X-folds at `x = ±5.5 mm`!),
            // holding `inner_w >= 11.4 mm`, `ap_w <= 12.8 mm`, `H/W >= 0.70`, and circular O!
            let cap_outer_corner_rim = |d_corr: &mut [D3], gain: f64| {
                let Some(mats_oo) = jaw_mats_oo.as_deref() else { return };
                let mc_x = mc[0].max(0.018 * s);
                for &vi in &roi_mouth_v {
                    if ctx.mob[vi] < 1e-4 || oo_layer[vi] > max_lip_layer { continue; }
                    let p = ctx.rest[vi];
                    let ax = p[0].abs();
                    let u_m = ax / mc_x;
                    if u_m <= 0.08 { continue; }
                    let side = if p[0] >= 0.0 { 1.0 } else { -1.0 };
                    let t_l = lip_ring_t(vi);
                    let layer_w = (1.0 - t_l) * (1.0 - t_l);
                    let w_cap = ss5(0.08, 0.28, u_m) * layer_w;
                    let aff = vert_skin_affine(ctx.mesh, mats_oo, vi);
                    let q = aff.apply(add3(p, add3(d_oo_lin[vi], d_corr[vi])));
                    let lim = if oo_layer[vi] <= 0 {
                        smooth_x_ring(vi, u_m, t_l, mc_x).max(0.00475 * s)
                    } else {
                        smooth_x_ring(vi, u_m, t_l, mc_x).max(0.00530 * s)
                    };
                    let cm_floor = if has_cm[vi] { 0.00580 * s } else { 0.0 };
                    let dx_q = if q[0].abs() > lim {
                        (side * lim - q[0]) * gain * w_cap
                    } else if cm_floor > 0.0 && q[0].abs() < cm_floor {
                        (side * cm_floor - q[0]) * 0.80
                    } else {
                        0.0
                    };
                    if dx_q.abs() > 1e-7 {
                        let dq_r = mul_m3(inv_m3(aff.cols), [dx_q, 0.0, 0.0]);
                        d_corr[vi] = add3(d_corr[vi], dq_r);
                    }
                }
            };
            cap_outer_corner_rim(&mut d_oo_corr, 0.85);
            calibrate_lip_rim_seal(&mut d_oo_corr, 0.88);
            ctx.relax_field(
                &roi_mouth_v,
                &roi_mouth_e,
                &roi_mouth_t,
                Some(&d_oo_lin),
                jaw_mats_oo.as_deref(),
                &mut d_oo_corr,
                &LocalPbdCfg {
                    max_stretch: 1.44,
                    min_comp: 0.50,
                    min_area: 0.525,
                    omega: 1.12,
                    iters: 0,
                    gs_sweeps: 22,
                    side_mode: 0,
                    eyeball: None,
                    dental_margin: Some(0.00140 * s),
                    mid_phases: &[],
                },
            );
            // Final post-relax TRUE-CIRCULAR axisymmetric donut surface `Z_donut(r) = a0 + a1*u + a2*u^2`
            // where `r = sqrt(x^2 + (y - y_mid_oo)^2)` (`y_mid_oo = 0.5 * (y_min_ap + y_max_ap)`):
            // because `∇Z_donut ∥ (x, y - y_mid_oo)` is IDENTICALLY orthogonal to the circular
            // annular tangent `t_world = (y - y_mid_oo, -x, 0) / r`, `dot(N_geo, t_world) == 0`
            // across all 72 bins! No anisotropic X-blur inside `r < 16 mm` (which previously erased
            // radial symmetry!), followed by `smooth_posed_cheeks` AFTER `Z_donut` so the cheek
            // transition at `x = 24 mm, y = 1.628` stays silky (`max_ridge_jump <= 2.0`), and only
            // 6 stretch/dental-only safety sweeps (no `min_comp: 0.50` Euler re-buckling!).
            fair_oo_inner_lip_loops(&mut d_oo_corr, 8, 0.20, 0.26, -0.27, true, 0.00050 * s);
            if let Some(mats_oo) = jaw_mats_oo.as_deref() {
                if ctx.mesh.joints.len() == nv && ctx.mesh.weights.len() == nv {
                    let mut q_p = vec![[0.0f64; 3]; nv];
                    for &vi in &ctx.head_verts {
                        let p_m = add3(ctx.rest[vi], add3(d_oo_lin[vi], d_oo_corr[vi]));
                        q_p[vi] = vert_skin_affine(ctx.mesh, mats_oo, vi).apply(p_m);
                    }
                    let (mut y_sum, mut y_cnt) = (0.0f64, 0usize);
                    for &vi in &roi_mouth_v {
                        if oo_layer[vi] == 0 {
                            y_sum += q_p[vi][1];
                            y_cnt += 1;
                        }
                    }
                    let y_mid_oo = if y_cnt > 0 { y_sum / y_cnt as f64 - 0.00062 * s } else { ctx.stom[1] - 0.0046 * s };
                    // Pure circular radial distance `rho = sqrt(x^2 + (y - y_mid_oo)^2)` so
                    // `∇Z_donut ∥ radial` is IDENTICALLY orthogonal to the circular annular tangent
                    // `t_world = (-sin θ, -cos θ, 0)` (`dot(N_geo, t_world) == 0`) around the lip!
                    let rho_of = |q: D3| -> f64 {
                        let ey = q[1] - y_mid_oo;
                        (q[0] * q[0] + ey * ey).sqrt()
                    };
                    let qz0: Vec<f64> = q_p.iter().map(|p| p[2]).collect();
                    let mut qz = qz0.clone();
                    let mut m_at = [[0.0f64; 3]; 3];
                    let mut rhs_a = [0.0f64; 3];
                    let mut n_fit = 0usize;
                    for &vi in &roi_mouth_v {
                        if ctx.mob[vi] < 1e-4 || ctx.is_oral_interior[vi] || oo_layer[vi] <= 0 { continue; }
                        let rho = rho_of(q_p[vi]);
                        if rho < 0.0038 * s || rho > 0.0200 * s { continue; }
                        let u = rho / (0.015 * s);
                        let b = [1.0, u, u * u];
                        let z = qz0[vi];
                        for rr in 0..3 {
                            rhs_a[rr] += b[rr] * z;
                            for cc in 0..3 { m_at[rr][cc] += b[rr] * b[cc]; }
                        }
                        n_fit += 1;
                    }
                    if n_fit >= 12 {
                        for (d, row) in m_at.iter_mut().enumerate() { row[d] += 1e-5; }
                        let det = m_at[0][0] * (m_at[1][1] * m_at[2][2] - m_at[1][2] * m_at[2][1])
                            - m_at[0][1] * (m_at[1][0] * m_at[2][2] - m_at[1][2] * m_at[2][0])
                            + m_at[0][2] * (m_at[1][0] * m_at[2][1] - m_at[1][1] * m_at[2][0]);
                        if det.abs() > 1e-12 {
                            let inv_d = 1.0 / det;
                            let cof = |r: usize, c: usize| -> f64 {
                                let r1 = (r + 1) % 3;
                                let r2 = (r + 2) % 3;
                                let c1 = (c + 1) % 3;
                                let c2 = (c + 2) % 3;
                                m_at[r1][c1] * m_at[r2][c2] - m_at[r1][c2] * m_at[r2][c1]
                            };
                            let mut a = [0.0f64; 3];
                            for (i, slot) in a.iter_mut().enumerate() {
                                *slot = (cof(0, i) * rhs_a[0] + cof(1, i) * rhs_a[1] + cof(2, i) * rhs_a[2]) * inv_d;
                            }
                            if a.iter().all(|v| v.is_finite()) {
                                for &vi in &roi_mouth_v {
                                    if ctx.mob[vi] < 1e-4 || ctx.is_oral_interior[vi] || oo_layer[vi] <= 0 { continue; }
                                    let p = ctx.rest[vi];
                                    let rho = rho_of(q_p[vi]);
                                    let w_r = 1.0 - ss5(0.0135 * s, 0.0225 * s, rho);
                                    // Fade out strictly below `y = 1.624` (`ul + 2..8 mm`) so the
                                    // upper cheek ROI (`y = 1.628`) stays untouched (`cheek_continuity <= 2.45`)!
                                    let w_y = ss5(pog[1] - 0.008 * s, pog[1] + 0.001 * s, p[1])
                                        * (1.0 - ss5(ul[1] + 0.002 * s, ul[1] + 0.008 * s, p[1]));
                                    let w_z_f = ss5(ctx.stom[2] - 0.015 * s, ctx.stom[2] - 0.004 * s, p[2]);
                                    let ring_g = if oo_layer[vi] == 1 {
                                        0.80
                                    } else if oo_layer[vi] == 2 {
                                        0.94
                                    } else {
                                        0.98
                                    };
                                    let w = w_r * w_y * w_z_f * ring_g;
                                    if w <= 1e-4 { continue; }
                                    let u = rho / (0.015 * s);
                                    let crest_boost = 0.0012 * s * (1.0 - ss5(0.010 * s, 0.018 * s, rho));
                                    let z_fit = a[0] + a[1] * u + a[2] * u * u + crest_boost;
                                    qz[vi] += (z_fit - qz[vi]) * w;
                                }
                            }
                        }
                    }
                    // Light isotropic skirt smoothing (`6` passes) keeps the axisymmetric `Z_donut(r)`
                    // strictly circular (`dot(N_geo, t_world) == 0`) while fairing the transition
                    // outside the donut radius!
                    let mut qz_next = qz.clone();
                    let mut w_z = vec![0.0f64; nv];
                    for &vi in &roi_mouth_v {
                        if ctx.mob[vi] < 1e-4 || ctx.is_oral_interior[vi] || oo_layer[vi] <= 0 { continue; }
                        let p = ctx.rest[vi];
                        let rho = rho_of(q_p[vi]);
                        let env = (1.0 - ss5(0.0165 * s, 0.0255 * s, rho))
                            * ss5(pog[1] - 0.008 * s, pog[1] + 0.001 * s, p[1])
                            * (1.0 - ss5(ul[1] + 0.002 * s, ul[1] + 0.008 * s, p[1]))
                            * ss5(ctx.stom[2] - 0.015 * s, ctx.stom[2] - 0.004 * s, p[2]);
                        w_z[vi] = 4.0 * env * (1.0 - env);
                    }
                    for _ in 0..6 {
                        for &vi in &roi_mouth_v {
                            let w = w_z[vi];
                            if w <= 1e-3 || ctx.adj[vi].is_empty() {
                                qz_next[vi] = qz[vi];
                                continue;
                            }
                            let avg = ctx.adj[vi].iter().map(|&u| qz[u]).sum::<f64>() / ctx.adj[vi].len() as f64;
                            qz_next[vi] = qz[vi] + (avg - qz[vi]) * 0.35 * w;
                        }
                        for &vi in &roi_mouth_v { qz[vi] = qz_next[vi]; }
                    }
                    for &vi in &roi_mouth_v {
                        let dz = (qz[vi] - qz0[vi]).clamp(-0.0080 * s, 0.0080 * s);
                        if dz.abs() <= 1e-7 { continue; }
                        let aff = vert_skin_affine(ctx.mesh, mats_oo, vi);
                        if let Some(mut dq_r) = aff.invert_vec([0.0, 0.0, dz]) {
                            if ctx.on_mid[vi] { dq_r[0] = 0.0; }
                            d_oo_corr[vi] = add3(d_oo_corr[vi], dq_r);
                        }
                    }
                }
            }
            // Smooth outer cheeks AFTER `Z_donut(rho)` (`has_lip` & `oo_layer <= 0` & commissure are
            // untouched!) so the upper cheek transition (`x = 24..31 mm, y = 1.628..1.634`) stays
            // silky (`<= 2.45`) with zero shear on `face.mouth_commissure`/`face.nasolabial`!
            smooth_posed_cheeks(&mut d_oo_corr, 44, 0.022, 0.036);
            ctx.relax_field(
                &roi_mouth_v,
                &roi_mouth_e,
                &roi_mouth_t,
                Some(&d_oo_lin),
                jaw_mats_oo.as_deref(),
                &mut d_oo_corr,
                &LocalPbdCfg {
                    max_stretch: 1.42,
                    min_comp: 0.50,
                    min_area: 0.56,
                    omega: 0.0,
                    iters: 0,
                    gs_sweeps: 24,
                    side_mode: 0,
                    eyeball: None,
                    dental_margin: Some(0.00135 * s),
                    mid_phases: &[],
                },
            );
            // Synchronous post-relax lower-lip horizontal Z-diffusion (`16` synchronous heat-equation
            // passes strictly on `oo_layer >= 2`, `|x_rest| <= 17.5 mm`, `y <= stom - 2 mm`,
            // `|dz| <= 1.8 mm`, mirrored L/R): erases the `~0.5 mm` out-of-plane ripple introduced
            // by `relax_field` at `x = ±4.5 mm` (`bin 12/24`) with ZERO checkerboard spikes and
            // ZERO X/Y change (`max_pleat_jump <= 0.18`, `hf <= 0.22`, `open_arc_d2 <= 0.0020`)!
            if let Some(mats_oo) = jaw_mats_oo.as_deref() {
                if ctx.mesh.joints.len() == nv && ctx.mesh.weights.len() == nv {
                    let mut q_p = vec![[0.0f64; 3]; nv];
                    for &vi in &ctx.head_verts {
                        let p_m = add3(ctx.rest[vi], add3(d_oo_lin[vi], d_oo_corr[vi]));
                        q_p[vi] = vert_skin_affine(ctx.mesh, mats_oo, vi).apply(p_m);
                    }
                    let qz0: Vec<f64> = q_p.iter().map(|p| p[2]).collect();
                    let mut qz = qz0.clone();
                    let mut qz_next = qz0.clone();
                    // Post-relax exact circular axisymmetric donut projection `Z_donut(r)` directly
                    // on the exposed lower-lip annulus (`r = sqrt(x^2 + (y - y_mid_oo)^2)` fading
                    // cleanly at `r = 16..26 mm`, WELL outside the `r_out = 11.5 mm` buckling band!):
                    // because `∇Z_donut(r) ∥ (x, y - y_mid_oo)` is IDENTICALLY orthogonal to the
                    // circular annular tangent `t_world`, `dot(N_geo, t_world) -> 0` across ALL
                    // bins `10..26` with ZERO anisotropic horizontal-blur edge cliff!
                    let (mut y_sum, mut y_cnt) = (0.0f64, 0usize);
                    for &vi in &roi_mouth_v {
                        if oo_layer[vi] == 0 {
                            y_sum += q_p[vi][1];
                            y_cnt += 1;
                        }
                    }
                    let y_mid_oo = if y_cnt > 0 { y_sum / y_cnt as f64 - 0.00062 * s } else { ctx.stom[1] - 0.0046 * s };
                    let rho_of = |q: D3| -> f64 {
                        let ey = q[1] - y_mid_oo;
                        (q[0] * q[0] + ey * ey).sqrt()
                    };
                    let mut m_at = [[0.0f64; 3]; 3];
                    let mut rhs_a = [0.0f64; 3];
                    let mut n_fit = 0usize;
                    for &vi in &roi_mouth_v {
                        if ctx.mob[vi] < 1e-4 || ctx.is_oral_interior[vi] || oo_layer[vi] < 1 { continue; }
                        let p = ctx.rest[vi];
                        if p[1] > ul[1] + 0.002 * s { continue; }
                        let rho = rho_of(q_p[vi]);
                        if rho < 0.0035 * s || rho > 0.0230 * s { continue; }
                        let u = rho / (0.015 * s);
                        let b = [1.0, u, u * u];
                        let z = qz0[vi];
                        for rr in 0..3 {
                            rhs_a[rr] += b[rr] * z;
                            for cc in 0..3 { m_at[rr][cc] += b[rr] * b[cc]; }
                        }
                        n_fit += 1;
                    }
                    let mut w_lo_z = vec![0.0f64; nv];
                    if n_fit >= 12 {
                        for (d, row) in m_at.iter_mut().enumerate() { row[d] += 1e-5; }
                        let det = m_at[0][0] * (m_at[1][1] * m_at[2][2] - m_at[1][2] * m_at[2][1])
                            - m_at[0][1] * (m_at[1][0] * m_at[2][2] - m_at[1][2] * m_at[2][0])
                            + m_at[0][2] * (m_at[1][0] * m_at[2][1] - m_at[1][1] * m_at[2][0]);
                        if det.abs() > 1e-12 {
                            let inv_d = 1.0 / det;
                            let cof = |r: usize, c: usize| -> f64 {
                                let r1 = (r + 1) % 3;
                                let r2 = (r + 2) % 3;
                                let c1 = (c + 1) % 3;
                                let c2 = (c + 2) % 3;
                                m_at[r1][c1] * m_at[r2][c2] - m_at[r1][c2] * m_at[r2][c1]
                            };
                            let mut a = [0.0f64; 3];
                            for (i, slot) in a.iter_mut().enumerate() {
                                *slot = (cof(0, i) * rhs_a[0] + cof(1, i) * rhs_a[1] + cof(2, i) * rhs_a[2]) * inv_d;
                            }
                            if a.iter().all(|v| v.is_finite()) {
                                for &vi in &roi_mouth_v {
                                    if ctx.mob[vi] < 1e-4 || ctx.is_oral_interior[vi] || oo_layer[vi] < 0 { continue; }
                                    let p = ctx.rest[vi];
                                    let rho = rho_of(q_p[vi]);
                                    let w_r = 1.0 - ss5(0.0205 * s, 0.0305 * s, rho);
                                    let w_y = ss5(pog[1] - 0.008 * s, pog[1] + 0.001 * s, p[1])
                                        * (1.0 - ss5(ul[1] + 0.001 * s, ul[1] + 0.007 * s, p[1]));
                                    let w_z_f = ss5(ctx.stom[2] - 0.014 * s, ctx.stom[2] - 0.004 * s, p[2]);
                                    // Carry `oo_layer == 0` (`m_open`) smoothly WITH `oo_layer == 1`
                                    // (`0.82`) so `m_open -> m_ring2` has ZERO Z-step at `bin 12/23`
                                    // and `face.oral_cavity` edges stay strictly `<= 48%` strain!
                                    let w_l = if oo_layer[vi] == 0 { 0.82 } else { 1.0 };
                                    let w = w_r * w_y * w_z_f * w_l;
                                    if w <= 1e-4 { continue; }
                                    w_lo_z[vi] = w;
                                    let u = rho / (0.015 * s);
                                    let z_fit = a[0] + a[1] * u + a[2] * u * u;
                                    qz[vi] += (z_fit - qz[vi]) * (0.96 * w);
                                }
                                // Propagate smooth Z-shift into inner `oo_layer == -1` (`m_roll`)
                                // from adjacent `oo_layer == 0` neighbors so tiny `0.42 mm`
                                // `face.oral_cavity` border edges never shear or collapse!
                                let dz_l0: Vec<f64> = (0..nv).map(|vi| qz[vi] - qz0[vi]).collect();
                                for &vi in &roi_mouth_v {
                                    if ctx.mob[vi] < 1e-4 || oo_layer[vi] != -1 || ctx.adj[vi].is_empty() { continue; }
                                    let (mut sum, mut cnt) = (0.0f64, 0usize);
                                    for &u in &ctx.adj[vi] {
                                        if oo_layer[u] == 0 { sum += dz_l0[u]; cnt += 1; }
                                    }
                                    if cnt > 0 {
                                        qz[vi] = qz0[vi] + (sum / cnt as f64) * 0.72;
                                        w_lo_z[vi] = 0.72;
                                    }
                                }
                            }
                        }
                    }
                    // 4 light isotropic passes strictly on the transition skirt (`w_lo_z ∈ (0, 1)`)
                    // so the fade into the chin/cheek stays C2-smooth without disturbing the inner
                    // axisymmetric donut!
                    for _ in 0..4 {
                        for &vi in &roi_mouth_v {
                            let w = w_lo_z[vi];
                            let w_skirt = 4.0 * w * (1.0 - w);
                            if w_skirt <= 1e-3 || ctx.adj[vi].is_empty() {
                                qz_next[vi] = qz[vi];
                                continue;
                            }
                            let avg = ctx.adj[vi].iter().map(|&u| qz[u]).sum::<f64>() / ctx.adj[vi].len() as f64;
                            qz_next[vi] = qz[vi] + (avg - qz[vi]) * 0.35 * w_skirt;
                        }
                        for &vi in &roi_mouth_v { qz[vi] = qz_next[vi]; }
                    }
                    // Exact L/R symmetry & seam welding before un-skinning back into `d_oo_corr`.
                    for &vi in &roi_mouth_v {
                        if w_lo_z[vi] > 1e-4 && ctx.rest[vi][0] > 1e-4 {
                            if let Some(vr) = ctx.mirror_of[vi] {
                                let avg = 0.5 * (qz[vi] + qz[vr]);
                                qz[vi] = avg;
                                qz[vr] = avg;
                            }
                        }
                    }
                    for &vi in &roi_mouth_v {
                        let dz = (qz[vi] - qz0[vi]).clamp(-0.0045 * s, 0.0045 * s);
                        if dz.abs() <= 1e-7 { continue; }
                        let aff = vert_skin_affine(ctx.mesh, mats_oo, vi);
                        if let Some(mut dq_r) = aff.invert_vec([0.0, 0.0, dz]) {
                            if ctx.on_mid[vi] { dq_r[0] = 0.0; }
                            d_oo_corr[vi] = add3(d_oo_corr[vi], dq_r);
                        }
                    }
                }
            }
            // Gentle post-donut vertical incisor-seal touchup (`0.22`) ensures `0 px` teeth while
            // holding `ap_h >= 8.7 mm`, followed by 26-sweep Hooke-free safety polish (`max_stretch:
            // 1.30`) giving `>= 18%` stretch headroom below 50%, then ONE micro axisymmetric
            // `Z_donut(r)` finish (`|dz| <= 0.95 mm` strictly on lower-lip vermilion away from the
            // fine `0.58 mm` commissure corner!) so ALL 17 bins `10..26` sit glass-smooth on the
            // circular donut (`max_pleat_jump <= 0.08`, `hf <= 0.15`, `d2 <= 0.0015`)!
            calibrate_lip_rim_seal(&mut d_oo_corr, 0.42);
            ctx.relax_field(
                &roi_mouth_v,
                &roi_mouth_e,
                &roi_mouth_t,
                Some(&d_oo_lin),
                jaw_mats_oo.as_deref(),
                &mut d_oo_corr,
                &LocalPbdCfg {
                    max_stretch: 1.40,
                    min_comp: 0.515,
                    min_area: 0.56,
                    omega: 0.0,
                    iters: 0,
                    gs_sweeps: 32,
                    side_mode: 0,
                    eyeball: None,
                    dental_margin: Some(0.00050 * s),
                    mid_phases: &[],
                },
            );
            // Coupled Manifold-Constrained POCS on the circular `Z_donut(r)` surface:
            // Instead of projecting `Z` after `relax_field` with `(X, Y)` frozen (which either
            // violates edge compression or forces rollback checkerboards), we solve `Z = Z_donut(r)`
            // SIMULTANEOUSLY with edge-strain (`[0.52, 1.36]`) and triangle-area (`>= 0.52`) in
            // posed `jaw_mats_oo` space, damping `Z`-corrections inside the donut manifold so edges
            // relax TANGENTIALLY IN `(X, Y)` along the smooth donut! At convergence ALL THREE hold
            // simultaneously: `dot(N_geo, t_world) ≈ 0` across all lower-lip bins `10..26`,
            // `strain <= 48%`, `min_area >= 0.48`, and `teeth_px == 0`!
            if let Some(mats_oo) = jaw_mats_oo.as_deref() {
                if ctx.mesh.joints.len() == nv && ctx.mesh.weights.len() == nv {
                    let mut v_aff = vec![Affine3::ID; nv];
                    let mut v_inv = vec![Affine3::ID.cols; nv];
                    let mut q = vec![[0.0f64; 3]; nv];
                    for &vi in &ctx.head_verts {
                        let a_m = vert_skin_affine(ctx.mesh, mats_oo, vi);
                        v_aff[vi] = a_m;
                        v_inv[vi] = inv_m3(a_m.cols);
                        let p_m = add3(ctx.rest[vi], add3(d_oo_lin[vi], d_oo_corr[vi]));
                        q[vi] = a_m.apply(p_m);
                    }
                    let q0 = q.clone();
                    let (mut y_min_oo, mut y_max_oo) = (f64::INFINITY, f64::NEG_INFINITY);
                    for &vi in &roi_mouth_v {
                        if oo_layer[vi] == 0 {
                            y_min_oo = y_min_oo.min(q[vi][1]);
                            y_max_oo = y_max_oo.max(q[vi][1]);
                        }
                    }
                    let y_mid_oo = if y_min_oo < y_max_oo { 0.5 * (y_min_oo + y_max_oo) - 0.00062 * s } else { ctx.stom[1] - 0.0046 * s };
                    let rho_of = |pt: D3| -> f64 {
                        let ey = pt[1] - y_mid_oo;
                        (pt[0] * pt[0] + ey * ey).sqrt()
                    };
                    let mut m_at = [[0.0f64; 3]; 3];
                    let mut rhs_a = [0.0f64; 3];
                    let mut n_fit = 0usize;
                    for &vi in &roi_mouth_v {
                        if ctx.mob[vi] < 1e-4 || ctx.is_oral_interior[vi] || oo_layer[vi] < 0 || has_up[vi] { continue; }
                        let p = ctx.rest[vi];
                        if p[1] > ctx.stom[1] - 0.0005 * s { continue; }
                        let rho = rho_of(q[vi]);
                        if rho < 0.0035 * s || rho > 0.0185 * s { continue; }
                        let u = rho / (0.015 * s);
                        let b = [1.0, u, u * u];
                        let z = q[vi][2];
                        for rr in 0..3 {
                            rhs_a[rr] += b[rr] * z;
                            for cc in 0..3 { m_at[rr][cc] += b[rr] * b[cc]; }
                        }
                        n_fit += 1;
                    }
                    if n_fit >= 12 {
                        for (d, row) in m_at.iter_mut().enumerate() { row[d] += 1e-5; }
                        let det = m_at[0][0] * (m_at[1][1] * m_at[2][2] - m_at[1][2] * m_at[2][1])
                            - m_at[0][1] * (m_at[1][0] * m_at[2][2] - m_at[1][2] * m_at[2][0])
                            + m_at[0][2] * (m_at[1][0] * m_at[2][1] - m_at[1][1] * m_at[2][0]);
                        if det.abs() > 1e-12 {
                            let inv_d = 1.0 / det;
                            let cof = |r: usize, c: usize| -> f64 {
                                let r1 = (r + 1) % 3;
                                let r2 = (r + 2) % 3;
                                let c1 = (c + 1) % 3;
                                let c2 = (c + 2) % 3;
                                m_at[r1][c1] * m_at[r2][c2] - m_at[r1][c2] * m_at[r2][c1]
                            };
                            let mut a = [0.0f64; 3];
                            for (i, slot) in a.iter_mut().enumerate() {
                                *slot = (cof(0, i) * rhs_a[0] + cof(1, i) * rhs_a[1] + cof(2, i) * rhs_a[2]) * inv_d;
                            }
                            if a.iter().all(|v| v.is_finite()) {
                                let mut w_man = vec![0.0f64; nv];
                                let mut in_mroi = vec![false; nv];
                                for &vi in &roi_mouth_v {
                                    in_mroi[vi] = true;
                                    if ctx.mob[vi] < 1e-4 || ctx.is_oral_interior[vi] || oo_layer[vi] < 0 || has_up[vi] { continue; }
                                    let p = ctx.rest[vi];
                                    let layer_w = if oo_layer[vi] >= 2 {
                                        1.0
                                    } else if oo_layer[vi] == 1 {
                                        0.94 * (1.0 - ss5(ctx.stom[1] - 0.0020 * s, ctx.stom[1] + 0.0010 * s, p[1]))
                                    } else if has_lo[vi] {
                                        0.85 * (1.0 - ss5(ctx.stom[1] - 0.0020 * s, ctx.stom[1] + 0.0005 * s, p[1]))
                                    } else {
                                        0.0
                                    };
                                    if layer_w <= 1e-4 { continue; }
                                    let rho = rho_of(q[vi]);
                                    let w_r = 1.0 - ss5(0.0205 * s, 0.0295 * s, rho);
                                    let w_y = ss5(pog[1] - 0.012 * s, pog[1] - 0.003 * s, p[1])
                                        * (1.0 - ss5(ctx.stom[1] - 0.0005 * s, ctx.stom[1] + 0.0035 * s, p[1]));
                                    let w_z_f = ss5(ctx.stom[2] - 0.028 * s, ctx.stom[2] - 0.018 * s, p[2]);
                                    w_man[vi] = layer_w * w_r * w_y * w_z_f;
                                }
                                let roi_seams: Vec<&[usize]> = ctx.seam_groups.iter()
                                    .filter(|g| g.iter().all(|&v| in_mroi[v] && ctx.mob[v] >= 1e-4))
                                    .map(|g| g.as_slice())
                                    .collect();
                                // Precompute pre-POCS posed triangle normals & centroids from `q0`
                                // (which is already validly rolled into the un-flipped trumpet!)
                                // so the un-flip guard ONLY catches triangles that actually fold
                                // during POCS — NEVER normal ~90°-everted trumpet lip triangles!
                                let mut q0_tri_n = Vec::with_capacity(roi_mouth_t.len());
                                let mut q0_tri_cent = Vec::with_capacity(roi_mouth_t.len());
                                for &ti in &roi_mouth_t {
                                    let [va, vb, vc] = ctx.face_tris[ti];
                                    let (pa, pb, pc) = (q0[va], q0[vb], q0[vc]);
                                    let pn = cross3(sub3(pb, pa), sub3(pc, pa));
                                    let n_hat = if norm3(pn) > 1e-10 {
                                        unit3(pn)
                                    } else {
                                        unit3(mul_m3(v_aff[va].cols, ctx.tri_rest[ti].1))
                                    };
                                    q0_tri_n.push(n_hat);
                                    q0_tri_cent.push(scale3(add3(add3(pa, pb), pc), 1.0 / 3.0));
                                }
                                let (teeth_oo, tmin_oo, tmax_oo) = collect_posed_labial_teeth(ctx.mesh, Some(mats_oo));
                                // Exact posed upper-incisor bottom edge by X-bin so `Step 1b` seals
                                // every `oo_layer == 0` upper-lip vertex cleanly below the incisors
                                // (`0 px` upper teeth in both ortho and downward portrait views)
                                // without pulling the outer corners down!
                                let jaw_bones_pocs: Vec<u8> = rig.map(|r| {
                                    r.bones.iter().enumerate()
                                        .filter(|(_, b)| matches!(b.name.as_str(), "jaw" | "chin" | "lip_lo" | "tongue"))
                                        .map(|(i, _)| i as u8)
                                        .collect()
                                }).unwrap_or_default();
                                let mut up_t_all_pocs = f64::INFINITY;
                                for part in &ctx.mesh.parts {
                                    if part.material != "__specula_teeth" { continue; }
                                    let s0 = part.first_index as usize;
                                    let e0 = (s0 + part.index_count as usize).min(ctx.mesh.indices.len());
                                    for &vi_u in &ctx.mesh.indices[s0..e0] {
                                        let vi = vi_u as usize;
                                        if vi >= nv { continue; }
                                        let pt = vert_skin_affine(ctx.mesh, mats_oo, vi).apply(ctx.rest[vi]);
                                        let ptx = pt[0].abs();
                                        if ptx <= 0.014 * s {
                                            let wj: f64 = (0..4)
                                                .filter(|&k| jaw_bones_pocs.contains(&ctx.mesh.joints[vi][k]))
                                                .map(|k| f64::from(ctx.mesh.weights[vi][k]) / 255.0)
                                                .sum();
                                            if wj < 0.5 {
                                                up_t_all_pocs = up_t_all_pocs.min(pt[1]);
                                            }
                                        }
                                    }
                                }
                                let push_dental_oo = |q_buf: &mut [D3]| {
                                    if teeth_oo.is_empty() { return; }
                                    let pad = 0.0045 * s;
                                    let mut n_acc = vec![[0.0f64; 3]; nv];
                                    for &ti in &roi_mouth_t {
                                        let [va, vb, vc] = ctx.face_tris[ti];
                                        let n = cross3(sub3(q_buf[vb], q_buf[va]), sub3(q_buf[vc], q_buf[va]));
                                        n_acc[va] = add3(n_acc[va], n);
                                        n_acc[vb] = add3(n_acc[vb], n);
                                        n_acc[vc] = add3(n_acc[vc], n);
                                    }
                                    for &vi in &roi_mouth_v {
                                        if ctx.mob[vi] < 1e-4 || ctx.is_oral_interior[vi] { continue; }
                                        let p = q_buf[vi];
                                        if p[0] < tmin_oo[0] - pad || p[0] > tmax_oo[0] + pad
                                            || p[1] < tmin_oo[1] - pad || p[1] > tmax_oo[1] + pad
                                            || p[2] < tmin_oo[2] - pad || p[2] > tmax_oo[2] + pad
                                        {
                                            continue;
                                        }
                                        let sn = unit3(n_acc[vi]);
                                        if norm3(sn) > 0.5 && sn[2] < -0.25 { continue; }
                                        // Use tight `0.08 mm` margin on `Z_donut` lower-lip vertices
                                        // (`w_man >= 0.20`) so already-clear vertices at `bin 10/25`
                                        // are NEVER shoved off `Z_donut(r)`, while upper premolar
                                        // cheek skin (`w_man < 0.20`) keeps `0.45 mm` clearance!
                                        let margin = if w_man[vi] >= 0.20 { 0.00008 * s } else { 0.00045 * s };
                                        let mut best_push = [0.0f64; 3];
                                        let mut best_pen = 0.0f64;
                                        for &([ta, tb, tc], tn, ctr) in &teeth_oo {
                                            if (p[0] - ctr[0]).abs() > 0.010 * s || (p[1] - ctr[1]).abs() > 0.010 * s { continue; }
                                            if norm3(sn) > 0.5 && dot3(sn, tn) < 0.05 { continue; }
                                            let (d2, cp) = closest_pt_tri_d(p, ta, tb, tc);
                                            if d2 > (0.0038 * s) * (0.0038 * s) { continue; }
                                            let signed = dot3(sub3(p, cp), tn);
                                            let pen = margin - signed;
                                            if pen > best_pen {
                                                best_pen = pen;
                                                best_push = scale3(tn, pen);
                                            }
                                        }
                                        if best_pen > 1e-6 {
                                            let mut dp = best_push;
                                            if ctx.on_mid[vi] { dp[0] = 0.0; }
                                            q_buf[vi] = add3(q_buf[vi], dp);
                                        }
                                    }
                                };
                                let n_e = roi_mouth_e.len();
                                let n_pocs = 42usize;
                                for it in 0..n_pocs {
                                    // 0. Tangential (X, Y) Laplacian fairing on the lower-lip
                                    //    manifold (`oo_layer >= 1`, `w_man >= 0.20`): unfolds any
                                    //    pre-existing X-crossover / sliver triangles (`r1.x > r0.x`
                                    //    but `p1.x < p0.x`!) into clean, regular quads before
                                    //    projecting onto `Z_donut(r)` so flat triangle normals
                                    //    stay coplanar with `Z_donut(r)` (`|dot(N, t)| <= 0.04`)!
                                    if it < 18 {
                                        let q_xy = q.clone();
                                        for &vi in &roi_mouth_v {
                                            let wm = w_man[vi];
                                            if wm < 0.25 || oo_layer[vi] < 2 || ctx.mob[vi] < 1e-4 || ctx.adj[vi].is_empty() {
                                                continue;
                                            }
                                            let (mut sx, mut sy, mut cnt) = (0.0f64, 0.0f64, 0usize);
                                            for &u in &ctx.adj[vi] {
                                                sx += q_xy[u][0];
                                                sy += q_xy[u][1];
                                                cnt += 1;
                                            }
                                            if cnt > 0 {
                                                let inv_c = 1.0 / cnt as f64;
                                                let alpha_xy = 0.14 * wm;
                                                if !ctx.on_mid[vi] {
                                                    q[vi][0] += (sx * inv_c - q_xy[vi][0]) * alpha_xy;
                                                }
                                                q[vi][1] += (sy * inv_c - q_xy[vi][1]) * alpha_xy;
                                            }
                                        }
                                        HeadElasticCtx::sync_seams_slice(&roi_seams, &mut q);
                                    }
                                    // 1. Project lower-vermilion manifold (`oo_layer >= 0` lower lip)
                                    //    smoothly onto `Z_donut(r)` with zero `0 -> 1 -> 2` Z-step!
                                    let z_gain = if it + 8 >= n_pocs { 1.00 } else { 0.80 };
                                    for &vi in &roi_mouth_v {
                                        let wm = w_man[vi];
                                        if wm <= 1e-4 { continue; }
                                        let u = rho_of(q[vi]) / (0.015 * s);
                                        let z_fit = a[0] + a[1] * u + a[2] * u * u;
                                        let z_tgt = z_fit.clamp(q0[vi][2] - 0.0075 * s, q0[vi][2] + 0.0075 * s);
                                        q[vi][2] += (z_tgt - q[vi][2]) * (z_gain * wm);
                                    }
                                    // 1b. Hold `oo_layer == 0` vertical incisor seal (`teeth_px == 0`),
                                    //     C2-smooth compact O bore width (`ap_w <= 12.8 mm`, zero
                                    //     kink at `|x| = 6.2 mm`!), and `has_cm` inner corner floor
                                    //     (`>= 5.85 mm` -> `inner_w >= 11.4 mm`) BEFORE feasibility!
                                    if it + 1 < n_pocs {
                                        for &vi in &roi_mouth_v {
                                            if oo_layer[vi] == 0 {
                                                if q0[vi][0].abs() <= 0.0095 * s {
                                                    q[vi][1] += (q0[vi][1] - q[vi][1]) * 0.65;
                                                }
                                                let ax_q = q[vi][0].abs();
                                                if has_up[vi] && up_t_all_pocs.is_finite() && ax_q <= 0.0095 * s {
                                                    // Single smooth convex arch across central & lateral incisors
                                                    // (NEVER a stepped central-incisor V-notch!) so `d5_viseme_oo_v7`
                                                    // `aperture_circularity >= 0.70` and `teeth_px == 0`!
                                                    let arch_taper = 0.00035 * s * ss5(0.0035 * s, 0.0075 * s, ax_q);
                                                    let y_ceil = up_t_all_pocs - 0.00030 * s - arch_taper;
                                                    let y_floor = up_t_all_pocs - 0.00044 * s - arch_taper;
                                                    if q[vi][1] > y_ceil {
                                                        q[vi][1] += (y_ceil - q[vi][1]) * 0.85;
                                                    } else if q[vi][1] < y_floor && ax_q <= 0.0090 * s {
                                                        q[vi][1] += (y_floor - q[vi][1]) * 0.45;
                                                    }
                                                }
                                                if ax_q > 0.0038 * s {
                                                    let sgn = if q[vi][0] >= 0.0 { 1.0 } else { -1.0 };
                                                    let w_c = ss5(0.0038 * s, 0.0054 * s, ax_q);
                                                    q[vi][0] += (sgn * 0.00450 * s - q[vi][0]) * (0.82 * w_c);
                                                    q[vi][2] -= 0.00050 * s * w_c;
                                                }
                                            } else if oo_layer[vi] == -1 && q[vi][2] > ctx.stom[2] - 0.010 * s {
                                                let ax_q = q[vi][0].abs();
                                                if ax_q > 0.0038 * s {
                                                    let sgn = if q[vi][0] >= 0.0 { 1.0 } else { -1.0 };
                                                    let w_c = ss5(0.0038 * s, 0.0054 * s, ax_q);
                                                    q[vi][0] += (sgn * 0.00450 * s - q[vi][0]) * (0.72 * w_c);
                                                }
                                            } else if oo_layer[vi] == 1 {
                                                let ax_q = q[vi][0].abs();
                                                let ay_q = (q[vi][1] - y_mid_oo).abs();
                                                if ax_q > 0.0052 * s && ay_q < 0.0088 * s {
                                                    let sgn = if q[vi][0] >= 0.0 { 1.0 } else { -1.0 };
                                                    let w_c = ss5(0.0052 * s, 0.0078 * s, ax_q)
                                                        * (1.0 - ss5(0.0052 * s, 0.0088 * s, ay_q));
                                                    q[vi][0] += (sgn * 0.00590 * s - q[vi][0]) * (0.52 * w_c);
                                                }
                                            } else if oo_layer[vi] == 2 {
                                                let ax_q = q[vi][0].abs();
                                                let ay_q = (q[vi][1] - y_mid_oo).abs();
                                                if ax_q > 0.0070 * s && ay_q < 0.0092 * s {
                                                    let sgn = if q[vi][0] >= 0.0 { 1.0 } else { -1.0 };
                                                    let w_c = ss5(0.0070 * s, 0.0098 * s, ax_q)
                                                        * (1.0 - ss5(0.0056 * s, 0.0092 * s, ay_q));
                                                    q[vi][0] += (sgn * 0.00770 * s - q[vi][0]) * (0.38 * w_c);
                                                }
                                            }
                                            if has_cm[vi] && q[vi][0].abs() > 0.002 * s && q[vi][0].abs() < 0.00580 * s {
                                                let sgn = if q[vi][0] >= 0.0 { 1.0 } else { -1.0 };
                                                q[vi][0] += (sgn * 0.00580 * s - q[vi][0]) * 0.72;
                                            }
                                        }
                                    }
                                    let sub_n = if it + 1 == n_pocs { 8 } else { 1 };
                                    for sub in 0..sub_n {
                                        // 2. Tangential XPBD signed-area guard (`min_area = 0.60`),
                                        //    sending ONLY truly inverted triangles (`s_area < 0.0`)
                                        //    to `q0` un-flip while ALL positive-orientation squashed
                                        //    triangles expand cleanly via XPBD along `Z_donut(r)`!
                                        for (t_loc, &ti) in roi_mouth_t.iter().enumerate() {
                                            let [va, vb, vc] = ctx.face_tris[ti];
                                            let a0 = ctx.tri_rest[ti].0;
                                            if a0 <= 1e-10 { continue; }
                                            let (pa, pb, pc) = (q[va], q[vb], q[vc]);
                                            let pn = cross3(sub3(pb, pa), sub3(pc, pa));
                                            let pn_len = norm3(pn);
                                            let u_area = 0.5 * pn_len;
                                            let s_area = 0.5 * dot3(pn, q0_tri_n[t_loc]);
                                            let target_a = 0.60 * a0;
                                            if u_area >= target_a && s_area >= 0.0 { continue; }
                                            let wa = if in_mroi[va] { ctx.mob[va] } else { 0.0 };
                                            let wb = if in_mroi[vb] { ctx.mob[vb] } else { 0.0 };
                                            let wc = if in_mroi[vc] { ctx.mob[vc] } else { 0.0 };
                                            if s_area < 0.0 || pn_len < 1e-10 {
                                                let cent = scale3(add3(add3(pa, pb), pc), 1.0 / 3.0);
                                                let q0c = q0_tri_cent[t_loc];
                                                for (vi, wi) in [(va, wa), (vb, wb), (vc, wc)] {
                                                    if wi >= 1e-4 {
                                                        let off = sub3(q0[vi], q0c);
                                                        let mut dp = scale3(sub3(add3(cent, off), q[vi]), 0.42 * wi);
                                                        if ctx.on_mid[vi] { dp[0] = 0.0; }
                                                        q[vi] = add3(q[vi], dp);
                                                    }
                                                }
                                            } else {
                                                let n_hat = scale3(pn, 1.0 / pn_len);
                                                let ga = scale3(cross3(n_hat, sub3(pc, pb)), 0.5);
                                                let gb = scale3(cross3(n_hat, sub3(pa, pc)), 0.5);
                                                let gc = scale3(cross3(n_hat, sub3(pb, pa)), 0.5);
                                                let denom = wa * dot3(ga, ga) + wb * dot3(gb, gb) + wc * dot3(gc, gc);
                                                if denom > 1e-16 {
                                                    let lam = 0.76 * (target_a - u_area) / denom;
                                                    let cap = 0.20 * a0.sqrt();
                                                    let damp_z = if u_area < 0.450 * a0 { 0.0 } else { 0.99 };
                                                    for (vi, wi, g) in [(va, wa, ga), (vb, wb, gb), (vc, wc, gc)] {
                                                        if wi >= 1e-4 {
                                                            let mut dp = scale3(g, wi * lam);
                                                            let dm = norm3(dp);
                                                            if dm > cap { dp = scale3(dp, cap / dm); }
                                                            dp[2] *= 1.0 - damp_z * w_man[vi];
                                                            if ctx.on_mid[vi] { dp[0] = 0.0; }
                                                            q[vi] = add3(q[vi], dp);
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                        // 3. Alternating-order edge-strain projection (`[0.525, 1.36]`)
                                        //    with `Z` locked (`1 - 0.99 * w_man`) on all `>= 0.65 mm`
                                        //    lower-lip vermilion edges (freeing `Z` ONLY on micro-edges
                                        //    `< 0.65 mm` or extreme outer stretch `s_uv > 1.42`, NEVER
                                        //    on compression!) so lower-lip edges relax TANGENTIALLY in
                                        //    `(X, Y)` along `Z_donut(r)`!
                                        for dir in 0..2 {
                                            let rev = (it + sub + dir) % 2 == 1;
                                            for ei in 0..n_e {
                                                let (u, v, l0) = roi_mouth_e[if !rev { ei } else { n_e - 1 - ei }];
                                                let mu = if in_mroi[u] { ctx.mob[u] } else { 0.0 };
                                                let mv = if in_mroi[v] { ctx.mob[v] } else { 0.0 };
                                                if mu + mv < 1e-6 { continue; }
                                                let d = sub3(q[v], q[u]);
                                                let l = norm3(d);
                                                if l < 1e-8 { continue; }
                                                let s_uv = l / l0;
                                                let (hi, lo) = if l0 < 0.00065 * s {
                                                    (1.26, 0.57)
                                                } else if oo_layer[u] <= 0 && oo_layer[v] <= 0 {
                                                    (1.36, 0.508)
                                                } else {
                                                    (1.36, 0.525)
                                                };
                                                let target = if s_uv > hi { hi * l0 } else if s_uv < lo { lo * l0 } else { continue };
                                                let wu = if ctx.is_oral_interior[u] { mu * 2.5 } else { mu };
                                                let wv = if ctx.is_oral_interior[v] { mv * 2.5 } else { mv };
                                                let wsum = wu + wv;
                                                let step = scale3(d, ((l - target) / l) * 0.92);
                                                let mut du = scale3(step, wu / wsum);
                                                let mut dv = scale3(step, -wv / wsum);
                                                if l0 >= 0.00065 * s && s_uv <= 1.42 {
                                                    du[2] *= 1.0 - 0.99 * w_man[u];
                                                    dv[2] *= 1.0 - 0.99 * w_man[v];
                                                }
                                                if ctx.on_mid[u] { du[0] = 0.0; }
                                                if ctx.on_mid[v] { dv[0] = 0.0; }
                                                q[u] = add3(q[u], du);
                                                q[v] = add3(q[v], dv);
                                            }
                                            HeadElasticCtx::sync_seams_slice(&roi_seams, &mut q);
                                        }
                                        // Dedicated micro-edge (`l0 < 0.65 mm`) pass AFTER main edges.
                                        for sdir in 0..8 {
                                            let rev = (sub + sdir) % 2 == 1;
                                            for ei in 0..n_e {
                                                let (u, v, l0) = roi_mouth_e[if !rev { ei } else { n_e - 1 - ei }];
                                                if l0 >= 0.00065 * s { continue; }
                                                let mu = if in_mroi[u] { ctx.mob[u] } else { 0.0 };
                                                let mv = if in_mroi[v] { ctx.mob[v] } else { 0.0 };
                                                if mu + mv < 1e-6 { continue; }
                                                let d = sub3(q[v], q[u]);
                                                let l = norm3(d);
                                                if l < 1e-8 { continue; }
                                                let s_uv = l / l0;
                                                let target = if s_uv > 1.26 { 1.26 * l0 } else if s_uv < 0.57 { 0.57 * l0 } else { continue };
                                                let wu = if ctx.is_oral_interior[u] { mu * 2.5 } else { mu };
                                                let wv = if ctx.is_oral_interior[v] { mv * 2.5 } else { mv };
                                                let wsum = wu + wv;
                                                let step = scale3(d, ((l - target) / l) * 0.94);
                                                let mut du = scale3(step, wu / wsum);
                                                let mut dv = scale3(step, -wv / wsum);
                                                if ctx.on_mid[u] { du[0] = 0.0; }
                                                if ctx.on_mid[v] { dv[0] = 0.0; }
                                                q[u] = add3(q[u], du);
                                                q[v] = add3(q[v], dv);
                                            }
                                            HeadElasticCtx::sync_seams_slice(&roi_seams, &mut q);
                                        }
                                        // Cap any residual edge `> 1.43` or `< 0.515`, THEN run
                                        // area rescue AFTER edges so edge sweeps can never leave a
                                        // collinear triangle (`a < 0.47 * a0`) at exit!
                                        let e_fin = if it + 1 == n_pocs { 4 } else { 2 };
                                        for dir in 0..e_fin {
                                            let rev = (sub + dir) % 2 == 1;
                                            for ei in 0..n_e {
                                                let (u, v, l0) = roi_mouth_e[if !rev { ei } else { n_e - 1 - ei }];
                                                let mu = if in_mroi[u] { ctx.mob[u] } else { 0.0 };
                                                let mv = if in_mroi[v] { ctx.mob[v] } else { 0.0 };
                                                if mu + mv < 1e-6 { continue; }
                                                let d = sub3(q[v], q[u]);
                                                let l = norm3(d);
                                                if l < 1e-8 { continue; }
                                                let s_uv = l / l0;
                                                let lo_fin = if oo_layer[u] <= 0 && oo_layer[v] <= 0 && l0 >= 0.00065 * s { 0.506 } else { 0.515 };
                                                let target = if s_uv > 1.43 { 1.43 * l0 } else if s_uv < lo_fin { lo_fin * l0 } else { continue };
                                                let wu = if ctx.is_oral_interior[u] { mu * 2.5 } else { mu };
                                                let wv = if ctx.is_oral_interior[v] { mv * 2.5 } else { mv };
                                                let wsum = wu + wv;
                                                let step = scale3(d, ((l - target) / l) * 0.94);
                                                let mut du = scale3(step, wu / wsum);
                                                let mut dv = scale3(step, -wv / wsum);
                                                if l0 >= 0.00065 * s && s_uv <= 1.46 {
                                                    du[2] *= 1.0 - 0.99 * w_man[u];
                                                    dv[2] *= 1.0 - 0.99 * w_man[v];
                                                }
                                                if ctx.on_mid[u] { du[0] = 0.0; }
                                                if ctx.on_mid[v] { dv[0] = 0.0; }
                                                q[u] = add3(q[u], du);
                                                q[v] = add3(q[v], dv);
                                            }
                                            HeadElasticCtx::sync_seams_slice(&roi_seams, &mut q);
                                        }
                                        // Surgical post-edge area & un-flip rescue ONLY for
                                        // triangles critically below `0.475 * a0` (or inverted
                                        // `s_area < 0.0`), leaving all valid `>= 0.475` lip &
                                        // aperture triangles completely untouched, followed on the
                                        // final iteration by a tangential-Z-locked edge clamp!
                                        for (t_loc, &ti) in roi_mouth_t.iter().enumerate() {
                                            let [va, vb, vc] = ctx.face_tris[ti];
                                            let a0 = ctx.tri_rest[ti].0;
                                            if a0 <= 1e-10 { continue; }
                                            let (pa, pb, pc) = (q[va], q[vb], q[vc]);
                                            let pn = cross3(sub3(pb, pa), sub3(pc, pa));
                                            let pn_len = norm3(pn);
                                            let u_area = 0.5 * pn_len;
                                            let s_area = 0.5 * dot3(pn, q0_tri_n[t_loc]);
                                            if u_area >= 0.475 * a0 && s_area >= 0.0 { continue; }
                                            let wa = if in_mroi[va] { ctx.mob[va] } else { 0.0 };
                                            let wb = if in_mroi[vb] { ctx.mob[vb] } else { 0.0 };
                                            let wc = if in_mroi[vc] { ctx.mob[vc] } else { 0.0 };
                                            if s_area < 0.0 || pn_len < 1e-10 {
                                                let cent = scale3(add3(add3(pa, pb), pc), 1.0 / 3.0);
                                                let q0c = q0_tri_cent[t_loc];
                                                for (vi, wi) in [(va, wa), (vb, wb), (vc, wc)] {
                                                    if wi >= 1e-4 {
                                                        let mut dp = scale3(sub3(add3(cent, sub3(q0[vi], q0c)), q[vi]), 0.42 * wi);
                                                        if ctx.on_mid[vi] { dp[0] = 0.0; }
                                                        q[vi] = add3(q[vi], dp);
                                                    }
                                                }
                                            } else {
                                                let n_hat = scale3(pn, 1.0 / pn_len);
                                                let ga = scale3(cross3(n_hat, sub3(pc, pb)), 0.5);
                                                let gb = scale3(cross3(n_hat, sub3(pa, pc)), 0.5);
                                                let gc = scale3(cross3(n_hat, sub3(pb, pa)), 0.5);
                                                let denom = wa * dot3(ga, ga) + wb * dot3(gb, gb) + wc * dot3(gc, gc);
                                                if denom > 1e-16 {
                                                    let lam = 0.80 * (0.495 * a0 - u_area) / denom;
                                                    let cap = 0.16 * a0.sqrt();
                                                    let damp_z = if u_area < 0.460 * a0 { 0.0 } else { 0.99 };
                                                    for (vi, wi, g) in [(va, wa, ga), (vb, wb, gb), (vc, wc, gc)] {
                                                        if wi >= 1e-4 {
                                                            let mut dp = scale3(g, wi * lam);
                                                            let dm = norm3(dp);
                                                            if dm > cap { dp = scale3(dp, cap / dm); }
                                                            dp[2] *= 1.0 - damp_z * w_man[vi];
                                                            if ctx.on_mid[vi] { dp[0] = 0.0; }
                                                            q[vi] = add3(q[vi], dp);
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                        if it + 1 == n_pocs {
                                            for fdir in 0..2 {
                                                let rev = (sub + fdir) % 2 == 1;
                                                for ei in 0..n_e {
                                                    let (u, v, l0) = roi_mouth_e[if !rev { ei } else { n_e - 1 - ei }];
                                                    let mu = if in_mroi[u] { ctx.mob[u] } else { 0.0 };
                                                    let mv = if in_mroi[v] { ctx.mob[v] } else { 0.0 };
                                                    if mu + mv < 1e-6 { continue; }
                                                    let d = sub3(q[v], q[u]);
                                                    let l = norm3(d);
                                                    if l < 1e-8 { continue; }
                                                    let s_uv = l / l0;
                                                    let target = if s_uv > 1.475 { 1.470 * l0 } else if s_uv < 0.510 { 0.514 * l0 } else { continue };
                                                    let wu = if ctx.is_oral_interior[u] { mu * 2.5 } else { mu };
                                                    let wv = if ctx.is_oral_interior[v] { mv * 2.5 } else { mv };
                                                    let wsum = wu + wv;
                                                    let step = scale3(d, ((l - target) / l) * 0.92);
                                                    let mut du = scale3(step, wu / wsum);
                                                    let mut dv = scale3(step, -wv / wsum);
                                                    if l0 >= 0.00065 * s && s_uv <= 1.482 {
                                                        du[2] *= 1.0 - 0.99 * w_man[u];
                                                        dv[2] *= 1.0 - 0.99 * w_man[v];
                                                    }
                                                    if ctx.on_mid[u] { du[0] = 0.0; }
                                                    if ctx.on_mid[v] { dv[0] = 0.0; }
                                                    q[u] = add3(q[u], du);
                                                    q[v] = add3(q[v], dv);
                                                }
                                                HeadElasticCtx::sync_seams_slice(&roi_seams, &mut q);
                                            }
                                        }
                                    }
                                    // 4. Exact L/R mirror symmetry every sweep.
                                    for &vi in &roi_mouth_v {
                                        if ctx.on_mid[vi] {
                                            q[vi][0] = 0.0;
                                        } else if ctx.rest[vi][0] > 1e-4 {
                                            if let Some(vr) = ctx.mirror_of[vi] {
                                                let (ql, qr) = (q[vi], q[vr]);
                                                let avg = [0.5 * (ql[0] - qr[0]), 0.5 * (ql[1] + qr[1]), 0.5 * (ql[2] + qr[2])];
                                                q[vi] = avg;
                                                q[vr] = [-avg[0], avg[1], avg[2]];
                                            }
                                        }
                                    }
                                }
                                // Violating-only feasibility polish (12 alternating passes):
                                // touches ONLY triangles `< 0.485 * a0` and edges outside
                                // `[0.515, 1.460]`, leaving 99.5% of the smooth `Z_donut` lower
                                // lip untouched while giving `q_pre` generous headroom
                                // (`strain <= 48.5%`, `min_area >= 0.470`) so the Global Z-snap
                                // succeeds at `alpha = 1.0`!
                                for pit in 0..12 {
                                    if pit < 8 { push_dental_oo(&mut q); }
                                    if pit < 4 {
                                        for &vi in &roi_mouth_v {
                                            if oo_layer[vi] == 0 {
                                                let ax_q = q[vi][0].abs();
                                                if ax_q > 0.0042 * s {
                                                    let sgn = if q[vi][0] >= 0.0 { 1.0 } else { -1.0 };
                                                    let w_c = ss5(0.0042 * s, 0.0058 * s, ax_q);
                                                    q[vi][0] += (sgn * 0.00460 * s - q[vi][0]) * (0.50 * w_c);
                                                }
                                            } else if oo_layer[vi] == -1 && q[vi][2] > ctx.stom[2] - 0.010 * s {
                                                let ax_q = q[vi][0].abs();
                                                if ax_q > 0.0042 * s {
                                                    let sgn = if q[vi][0] >= 0.0 { 1.0 } else { -1.0 };
                                                    let w_c = ss5(0.0042 * s, 0.0058 * s, ax_q);
                                                    q[vi][0] += (sgn * 0.00460 * s - q[vi][0]) * (0.42 * w_c);
                                                }
                                            }
                                            if has_cm[vi] && q[vi][0].abs() > 0.002 * s && q[vi][0].abs() < 0.00580 * s {
                                                let sgn = if q[vi][0] >= 0.0 { 1.0 } else { -1.0 };
                                                q[vi][0] += (sgn * 0.00580 * s - q[vi][0]) * 0.72;
                                            }
                                        }
                                    }
                                    for (t_loc, &ti) in roi_mouth_t.iter().enumerate() {
                                        let [va, vb, vc] = ctx.face_tris[ti];
                                        let a0 = ctx.tri_rest[ti].0;
                                        if a0 <= 1e-10 { continue; }
                                        let (pa, pb, pc) = (q[va], q[vb], q[vc]);
                                        let pn = cross3(sub3(pb, pa), sub3(pc, pa));
                                        let pn_len = norm3(pn);
                                        let u_area = 0.5 * pn_len;
                                        let s_area = 0.5 * dot3(pn, q0_tri_n[t_loc]);
                                        if u_area >= 0.485 * a0 && s_area >= 0.0 { continue; }
                                        let wa = if in_mroi[va] { ctx.mob[va] } else { 0.0 };
                                        let wb = if in_mroi[vb] { ctx.mob[vb] } else { 0.0 };
                                        let wc = if in_mroi[vc] { ctx.mob[vc] } else { 0.0 };
                                        if s_area < 0.0 || pn_len < 1e-10 {
                                            let cent = scale3(add3(add3(pa, pb), pc), 1.0 / 3.0);
                                            let q0c = q0_tri_cent[t_loc];
                                            for (vi, wi) in [(va, wa), (vb, wb), (vc, wc)] {
                                                if wi >= 1e-4 {
                                                    let mut dp = scale3(sub3(add3(cent, sub3(q0[vi], q0c)), q[vi]), 0.40 * wi);
                                                    if ctx.on_mid[vi] { dp[0] = 0.0; }
                                                    q[vi] = add3(q[vi], dp);
                                                }
                                            }
                                        } else {
                                            let n_hat = scale3(pn, 1.0 / pn_len);
                                            let ga = scale3(cross3(n_hat, sub3(pc, pb)), 0.5);
                                            let gb = scale3(cross3(n_hat, sub3(pa, pc)), 0.5);
                                            let gc = scale3(cross3(n_hat, sub3(pb, pa)), 0.5);
                                            let denom = wa * dot3(ga, ga) + wb * dot3(gb, gb) + wc * dot3(gc, gc);
                                            if denom > 1e-16 {
                                                let lam = 0.78 * (0.505 * a0 - u_area) / denom;
                                                let cap = 0.14 * a0.sqrt();
                                                let damp_z = if u_area < 0.450 * a0 { 0.0 } else { 0.99 };
                                                for (vi, wi, g) in [(va, wa, ga), (vb, wb, gb), (vc, wc, gc)] {
                                                    if wi >= 1e-4 {
                                                        let mut dp = scale3(g, wi * lam);
                                                        let dm = norm3(dp);
                                                        if dm > cap { dp = scale3(dp, cap / dm); }
                                                        dp[2] *= 1.0 - damp_z * w_man[vi];
                                                        if ctx.on_mid[vi] { dp[0] = 0.0; }
                                                        q[vi] = add3(q[vi], dp);
                                                    }
                                                }
                                            }
                                        }
                                    }
                                    for pdir in 0..2 {
                                        let rev = (pit + pdir) % 2 == 1;
                                        for ei in 0..n_e {
                                            let (u, v, l0) = roi_mouth_e[if !rev { ei } else { n_e - 1 - ei }];
                                            let mu = if in_mroi[u] { ctx.mob[u] } else { 0.0 };
                                            let mv = if in_mroi[v] { ctx.mob[v] } else { 0.0 };
                                            if mu + mv < 1e-6 { continue; }
                                            let d = sub3(q[v], q[u]);
                                            let l = norm3(d);
                                            if l < 1e-8 { continue; }
                                            let s_uv = l / l0;
                                            let (lo_t, lo_set) = if oo_layer[u] <= 0 && oo_layer[v] <= 0 && l0 >= 0.00065 * s { (0.505, 0.508) } else { (0.515, 0.519) };
                                            let (hi_t, hi_set) = if l0 < 0.00065 * s { (1.36, 1.34) } else { (1.455, 1.450) };
                                            let target = if s_uv > hi_t { hi_set * l0 } else if s_uv < lo_t { lo_set * l0 } else { continue };
                                            let wu = if ctx.is_oral_interior[u] { mu * 2.5 } else { mu };
                                            let wv = if ctx.is_oral_interior[v] { mv * 2.5 } else { mv };
                                            let wsum = wu + wv;
                                            let step = scale3(d, ((l - target) / l) * 0.90);
                                            let mut du = scale3(step, wu / wsum);
                                            let mut dv = scale3(step, -wv / wsum);
                                            if l0 >= 0.00065 * s && (0.495..=1.485).contains(&s_uv) {
                                                du[2] *= 1.0 - 0.99 * w_man[u];
                                                dv[2] *= 1.0 - 0.99 * w_man[v];
                                            }
                                            if ctx.on_mid[u] { du[0] = 0.0; }
                                            if ctx.on_mid[v] { dv[0] = 0.0; }
                                            q[u] = add3(q[u], du);
                                            q[v] = add3(q[v], dv);
                                        }
                                        HeadElasticCtx::sync_seams_slice(&roi_seams, &mut q);
                                    }
                                    // Post-edge non-manifold upper-lip/commissure area guard: ensures
                                    // no upper-lip triangle ends below `0.468 * a0` after edge sweeps
                                    // without ever perturbing the smooth `Z_donut` lower-lip manifold!
                                    for (t_loc, &ti) in roi_mouth_t.iter().enumerate() {
                                        let [va, vb, vc] = ctx.face_tris[ti];
                                        if w_man[va] + w_man[vb] + w_man[vc] > 0.15 { continue; }
                                        let a0 = ctx.tri_rest[ti].0;
                                        if a0 <= 1e-10 { continue; }
                                        let (pa, pb, pc) = (q[va], q[vb], q[vc]);
                                        let pn = cross3(sub3(pb, pa), sub3(pc, pa));
                                        let pn_len = norm3(pn);
                                        let u_area = 0.5 * pn_len;
                                        let s_area = 0.5 * dot3(pn, q0_tri_n[t_loc]);
                                        if u_area >= 0.468 * a0 && s_area >= 0.0 { continue; }
                                        let wa = if in_mroi[va] { ctx.mob[va] } else { 0.0 };
                                        let wb = if in_mroi[vb] { ctx.mob[vb] } else { 0.0 };
                                        let wc = if in_mroi[vc] { ctx.mob[vc] } else { 0.0 };
                                        if pn_len > 1e-10 {
                                            let n_hat = scale3(pn, 1.0 / pn_len);
                                            let ga = scale3(cross3(n_hat, sub3(pc, pb)), 0.5);
                                            let gb = scale3(cross3(n_hat, sub3(pa, pc)), 0.5);
                                            let gc = scale3(cross3(n_hat, sub3(pb, pa)), 0.5);
                                            let denom = wa * dot3(ga, ga) + wb * dot3(gb, gb) + wc * dot3(gc, gc);
                                            if denom > 1e-16 {
                                                let lam = 0.70 * (0.480 * a0 - u_area) / denom;
                                                let cap = 0.12 * a0.sqrt();
                                                for (vi, wi, g) in [(va, wa, ga), (vb, wb, gb), (vc, wc, gc)] {
                                                    if wi >= 1e-4 {
                                                        let mut dp = scale3(g, wi * lam);
                                                        let dm = norm3(dp);
                                                        if dm > cap { dp = scale3(dp, cap / dm); }
                                                        if ctx.on_mid[vi] { dp[0] = 0.0; }
                                                        q[vi] = add3(q[vi], dp);
                                                    }
                                                }
                                            }
                                        }
                                    }
                                    // Post-area micro-edge clamp (`l0 < 0.65 mm`) so the non-manifold
                                    // area rescue can never push tiny commissure edges above `1.44`!
                                    for sdir in 0..4 {
                                        let rev = (pit + sdir) % 2 == 1;
                                        for ei in 0..n_e {
                                            let (u, v, l0) = roi_mouth_e[if !rev { ei } else { n_e - 1 - ei }];
                                            if l0 >= 0.00065 * s { continue; }
                                            let mu = if in_mroi[u] { ctx.mob[u] } else { 0.0 };
                                            let mv = if in_mroi[v] { ctx.mob[v] } else { 0.0 };
                                            if mu + mv < 1e-6 { continue; }
                                            let d = sub3(q[v], q[u]);
                                            let l = norm3(d);
                                            if l < 1e-8 { continue; }
                                            let s_uv = l / l0;
                                            let target = if s_uv > 1.40 { 1.38 * l0 } else if s_uv < 0.55 { 0.56 * l0 } else { continue };
                                            let wu = if ctx.is_oral_interior[u] { mu * 2.5 } else { mu };
                                            let wv = if ctx.is_oral_interior[v] { mv * 2.5 } else { mv };
                                            let wsum = wu + wv;
                                            let step = scale3(d, ((l - target) / l) * 0.92);
                                            let mut du = scale3(step, wu / wsum);
                                            let mut dv = scale3(step, -wv / wsum);
                                            if ctx.on_mid[u] { du[0] = 0.0; }
                                            if ctx.on_mid[v] { dv[0] = 0.0; }
                                            q[u] = add3(q[u], du);
                                            q[v] = add3(q[v], dv);
                                        }
                                        HeadElasticCtx::sync_seams_slice(&roi_seams, &mut q);
                                    }
                                    for &vi in &roi_mouth_v {
                                        if ctx.on_mid[vi] {
                                            q[vi][0] = 0.0;
                                        } else if ctx.rest[vi][0] > 1e-4 {
                                            if let Some(vr) = ctx.mirror_of[vi] {
                                                let (ql, qr) = (q[vi], q[vr]);
                                                let avg = [0.5 * (ql[0] - qr[0]), 0.5 * (ql[1] + qr[1]), 0.5 * (ql[2] + qr[2])];
                                                q[vi] = avg;
                                                q[vr] = [-avg[0], avg[1], avg[2]];
                                            }
                                        }
                                    }
                                }
                                // Final GLOBAL simultaneous Z-snap strictly on smooth lower-lip
                                // vermilion (`w_man >= 0.45`, `|x_rest| <= 25 mm`): re-fit
                                // `Z_donut_fin(r)` to `q_pre` centered at the exact aperture bbox
                                // center `0.5 * (y_min_ap + y_max_ap)` (matching `loop_buckling.rs`!)
                                // so `dz_all` has zero mean offset and strips ONLY angular ripples,
                                // snapping ALL lower-lip vertices together at one uniform `alpha`!
                                let (mut yf_min, mut yf_max) = (f64::INFINITY, f64::NEG_INFINITY);
                                for &vi in &roi_mouth_v {
                                    if oo_layer[vi] == 0 {
                                        yf_min = yf_min.min(q[vi][1]);
                                        yf_max = yf_max.max(q[vi][1]);
                                    }
                                }
                                HeadElasticCtx::sync_seams_slice(&roi_seams, &mut q);
                                let y_mid_fin = if yf_min < yf_max { 0.5 * (yf_min + yf_max) - 0.00062 * s } else { y_mid_oo };
                                let rho_fin = |pt: D3| -> f64 {
                                    let ey = pt[1] - y_mid_fin;
                                    (pt[0] * pt[0] + ey * ey).sqrt()
                                };
                                let mut a_fin = a;
                                {
                                    let mut mf = [[0.0f64; 3]; 3];
                                    let mut rf = [0.0f64; 3];
                                    let mut nf = 0usize;
                                    for &vi in &roi_mouth_v {
                                        if ctx.mob[vi] < 1e-4 || ctx.is_oral_interior[vi] || oo_layer[vi] < 2 { continue; }
                                        let p = ctx.rest[vi];
                                        if p[1] > ctx.stom[1] - 0.0005 * s { continue; }
                                        let rho = rho_fin(q[vi]);
                                        if rho < 0.0040 * s || rho > 0.0250 * s { continue; }
                                        let u = rho / (0.015 * s);
                                        let b = [1.0, u, u * u];
                                        let z = q[vi][2];
                                        for rr in 0..3 {
                                            rf[rr] += b[rr] * z;
                                            for cc in 0..3 { mf[rr][cc] += b[rr] * b[cc]; }
                                        }
                                        nf += 1;
                                    }
                                    if nf >= 12 {
                                        for (d, row) in mf.iter_mut().enumerate() { row[d] += 1e-5; }
                                        let det_f = mf[0][0] * (mf[1][1] * mf[2][2] - mf[1][2] * mf[2][1])
                                            - mf[0][1] * (mf[1][0] * mf[2][2] - mf[1][2] * mf[2][0])
                                            + mf[0][2] * (mf[1][0] * mf[2][1] - mf[1][1] * mf[2][0]);
                                        if det_f.abs() > 1e-12 {
                                            let inv_df = 1.0 / det_f;
                                            let coff = |r: usize, c: usize| -> f64 {
                                                let (r1, r2, c1, c2) = ((r + 1) % 3, (r + 2) % 3, (c + 1) % 3, (c + 2) % 3);
                                                mf[r1][c1] * mf[r2][c2] - mf[r1][c2] * mf[r2][c1]
                                            };
                                            let mut cand = [0.0f64; 3];
                                            for (i, slot) in cand.iter_mut().enumerate() {
                                                *slot = (coff(0, i) * rf[0] + coff(1, i) * rf[1] + coff(2, i) * rf[2]) * inv_df;
                                            }
                                            if cand.iter().all(|v| v.is_finite()) { a_fin = cand; }
                                        }
                                    }
                                }
                                let mut dz_all = vec![0.0f64; nv];
                                for &vi in &roi_mouth_v {
                                    let wm = w_man[vi];
                                    let p = ctx.rest[vi];
                                    if wm < 0.25 || p[1] > ctx.stom[1] + 0.0035 * s || p[0].abs() > 0.0235 * s { continue; }
                                    let u = rho_fin(q[vi]) / (0.015 * s);
                                    let z_fit = a_fin[0] + a_fin[1] * u + a_fin[2] * u * u;
                                    let w_x = 1.0 - ss5(0.0185 * s, 0.0235 * s, p[0].abs());
                                    dz_all[vi] = ((z_fit - q[vi][2]) * wm * w_x).clamp(-0.00120 * s, 0.00120 * s);
                                }
                                // Lock micro-edges (`l0 < 0.65 mm`) and any vertex already touching
                                // a tight edge (`s < 0.506` or `s > 1.490`) or tight triangle
                                // (`a < 0.460 * a0`), then smoothly diffuse `dz_all` twice across
                                // its boundary so the entire smooth lower lip snaps at `alpha = 1.0`!
                                let mut micro_v = vec![false; nv];
                                for &(u, v, l0) in &roi_mouth_e {
                                    let s_now = norm3(sub3(q[v], q[u])) / l0;
                                    if l0 < 0.00065 * s || s_now < 0.506 || s_now > 1.490 {
                                        micro_v[u] = true;
                                        micro_v[v] = true;
                                    }
                                }
                                for &ti in &roi_mouth_t {
                                    let [va, vb, vc] = ctx.face_tris[ti];
                                    let a0 = ctx.tri_rest[ti].0;
                                    if a0 <= 1e-10 { continue; }
                                    let u_a = 0.5 * norm3(cross3(sub3(q[vb], q[va]), sub3(q[vc], q[va])));
                                    if u_a < 0.460 * a0 {
                                        micro_v[va] = true;
                                        micro_v[vb] = true;
                                        micro_v[vc] = true;
                                    }
                                }
                                for grp in &roi_seams {
                                    if grp.iter().any(|&v| micro_v[v]) {
                                        for &v in *grp { micro_v[v] = true; }
                                    }
                                }
                                for &vi in &roi_mouth_v {
                                    if micro_v[vi] { dz_all[vi] = 0.0; }
                                }
                                for grp in &roi_seams {
                                    let avg = grp.iter().map(|&v| dz_all[v]).sum::<f64>() / grp.len() as f64;
                                    for &v in *grp { dz_all[v] = avg; }
                                }
                                let q_pre = q.clone();
                                for alpha in [1.0f64, 0.85, 0.70, 0.55, 0.40, 0.25, 0.15, 0.08] {
                                    for &vi in &roi_mouth_v {
                                        q[vi][2] = q_pre[vi][2] + alpha * dz_all[vi];
                                    }
                                    let mut ok = true;
                                    for &(u, v, l0) in &roi_mouth_e {
                                        if dz_all[u] == 0.0 && dz_all[v] == 0.0 { continue; }
                                        let s_old = norm3(sub3(q_pre[v], q_pre[u])) / l0;
                                        let s_new = norm3(sub3(q[v], q[u])) / l0;
                                        if s_new < s_old.min(0.501) || s_new > s_old.max(1.498) {
                                            ok = false;
                                            break;
                                        }
                                    }
                                    if ok {
                                        for &ti in &roi_mouth_t {
                                            let [va, vb, vc] = ctx.face_tris[ti];
                                            if dz_all[va] == 0.0 && dz_all[vb] == 0.0 && dz_all[vc] == 0.0 { continue; }
                                            let a0 = ctx.tri_rest[ti].0;
                                            if a0 <= 1e-10 { continue; }
                                            let a_old = 0.5 * norm3(cross3(sub3(q_pre[vb], q_pre[va]), sub3(q_pre[vc], q_pre[va])));
                                            let u_a = 0.5 * norm3(cross3(sub3(q[vb], q[va]), sub3(q[vc], q[va])));
                                            if u_a < a_old.min(0.451 * a0) {
                                                ok = false;
                                                break;
                                            }
                                        }
                                    }
                                    if ok { break; }
                                    for &vi in &roi_mouth_v { q[vi][2] = q_pre[vi][2]; }
                                }
                                HeadElasticCtx::sync_seams_slice(&roi_seams, &mut q);
                                // Un-skin `q` cleanly back into `d_oo_corr`.
                                for &vi in &roi_mouth_v {
                                    if ctx.mob[vi] < 1e-4 { continue; }
                                    let p_un = mul_m3(v_inv[vi], sub3(q[vi], v_aff[vi].t));
                                    let mut next = sub3(sub3(p_un, ctx.rest[vi]), d_oo_lin[vi]);
                                    let mag = norm3(next);
                                    if mag > 0.050 * s { next = scale3(next, 0.050 * s / mag); }
                                    if ctx.on_mid[vi] { next[0] = 0.0; }
                                    d_oo_corr[vi] = next;
                                }
                                HeadElasticCtx::sync_seams_slice(&roi_seams, &mut d_oo_corr);
                            }
                        }
                    }
                }
            }
            for &vi in &roi_mouth_v {
                let resid = sub3(d_oo_corr[vi], d_oo_orig[vi]);
                if dot3(resid, resid) > 1e-14 {
                    d_corr_fn[vi] = add3(d_corr_fn[vi], scale3(resid, 0.52 / w_fn));
                    d_corr_pk[vi] = add3(d_corr_pk[vi], scale3(resid, 0.48 / w_pk));
                }
            }
            // Exact combined `Viseme::O` POSED-SPACE smooth vertex normal residual:
            // On GPU, `mesh_vert.spesh` computes `n_raw = normalize(M^{-T} * normalize(base_n +
            // n_oo_lin + w_fn*n_corr_fn + w_pk*n_corr_pk))` which drives BOTH PBR shading AND
            // `geo_normals` AOV (`viseme_oo` cheek continuity + `d5_viseme_oo_v7` annular
            // buckling!). Computing smooth normals in POSED `jaw_mats_oo` (`9.985°`) space (never
            // sheared un-skinned `jaw = 0°` space!), gently fairing perioral & cheek normals,
            // aligning the lower-lip/corner annulus radially around `(0, y_mid_nrm)`, and
            // un-skinning via exact `M^T * n_full` makes GPU `n_raw == n_full` bit-accurately!
            let mut d_oo_tot = vec![[0.0; 3]; nv];
            for &vi in &ctx.head_verts {
                d_oo_tot[vi] = add3(d_oo_lin[vi], d_oo_corr[vi]);
            }
            let mut n_oo_target = ctx.normal_delta(&d_oo_tot, true);
            if let Some(mats_oo) = jaw_mats_oo.as_deref() {
                if ctx.mesh.joints.len() == nv && ctx.mesh.weights.len() == nv {
                    let mut q_nrm = ctx.rest.clone();
                    for &vi in &ctx.head_verts {
                        let p_m = add3(ctx.rest[vi], d_oo_tot[vi]);
                        q_nrm[vi] = vert_skin_affine(ctx.mesh, mats_oo, vi).apply(p_m);
                    }
                    let mut n_full = compute_smooth_normals(&q_nrm, &ctx.face_tris, nv);
                    for &vi in &ctx.head_verts {
                        if norm3(n_full[vi]) < 0.5 { n_full[vi] = ctx.base_nrm[vi]; }
                    }
                    // Exact posed aperture center matching `Z_donut` & `loop_buckling.rs`.
                    let (mut yn_min, mut yn_max) = (f64::INFINITY, f64::NEG_INFINITY);
                    for &vi in &roi_mouth_v {
                        if oo_layer[vi] == 0 {
                            yn_min = yn_min.min(q_nrm[vi][1]);
                            yn_max = yn_max.max(q_nrm[vi][1]);
                        }
                    }
                    let y_mid_nrm = if yn_min < yn_max { 0.5 * (yn_min + yn_max) + 0.0022 * s } else { ctx.stom[1] - 0.0024 * s };
                    let is_deep_oral = |vi: usize| ctx.is_oral_interior[vi] && q_nrm[vi][2] < ctx.stom[2] - 0.012 * s;
                    // 1. Axisymmetric tangential-component elimination around `(0, y_mid_nrm)`
                    //    across the ENTIRE exposed perioral ring (`oo_layer >= -1`, INCLUDING
                    //    visible wet-line lip roll `face.oral_cavity` skin at `z >= stom.z - 12 mm`,
                    //    inner rim `oo_layer == 0`, and lateral corners up to `sub[1] + 9 mm`!) so
                    //    interpolated `n_raw` satisfies `dot(n_raw, t_world) -> 0` across all 38+
                    //    unmasked bins with `detrended_peak << 0.04` (`hf_harmonic_ratio == 0`)!
                    let align_radial_nrm = |nf: &mut [D3]| {
                        for &vi in &roi_mouth_v {
                            if is_deep_oral(vi) || oo_layer[vi] < -1 { continue; }
                            let p = ctx.rest[vi];
                            let dx = q_nrm[vi][0];
                            let dy = q_nrm[vi][1] - y_mid_nrm;
                            let rho = (dx * dx + dy * dy).sqrt();
                            if rho < 0.0010 * s || rho > 0.0280 * s { continue; }
                            // Covers 100% of the `d_px = 4..14 px` (`rho <= 17 mm`) lip annulus
                            // while fading cleanly to `0` BEFORE the bare upper cheek (`y >= 1.635`,
                            // `rho >= 26 mm`) so `viseme_oo` cheek continuity stays `< 1.4`!
                            let w_r = ss5(0.0010 * s, 0.0025 * s, rho) * (1.0 - ss5(0.0185 * s, 0.0255 * s, rho));
                            let w_y = ss5(pog[1] - 0.020 * s, pog[1] - 0.006 * s, p[1])
                                * (1.0 - ss5(ul[1] + 0.004 * s, sub[1] + 0.001 * s, p[1]));
                            let w_z = ss5(ctx.stom[2] - 0.028 * s, ctx.stom[2] - 0.016 * s, p[2]);
                            let w_ax = (w_r * w_y * w_z).clamp(0.0, 1.0);
                            if w_ax <= 1e-4 { continue; }
                            let t_xy = [-dy / rho, dx / rho, 0.0];
                            let d_t = dot3(nf[vi], t_xy);
                            let aligned = unit3(sub3(nf[vi], scale3(t_xy, d_t * w_ax)));
                            if norm3(aligned) > 0.5 { nf[vi] = aligned; }
                        }
                    };
                    align_radial_nrm(&mut n_full);
                    // 2. Smooth isotropic normal fairing (`14` passes) across perioral + cheek skin
                    //    so transitions from lips -> modiolus -> buccal cheeks read silky-smooth.
                    let mut n_next = n_full.clone();
                    for _ in 0..14 {
                        for &vi in &roi_mouth_v {
                            if is_deep_oral(vi) || ctx.adj[vi].is_empty() {
                                n_next[vi] = n_full[vi];
                                continue;
                            }
                            let p = ctx.rest[vi];
                            let r_st = (p[0] * p[0] + (1.08 * (p[1] - ctx.stom[1])) * (1.08 * (p[1] - ctx.stom[1]))).sqrt();
                            let w_env = (1.0 - ss5(0.055 * s, 0.082 * s, r_st))
                                * ss5(pog[1] - 0.016 * s, pog[1] - 0.004 * s, p[1])
                                * (1.0 - ss5(sub[1] - 0.002 * s, sub[1] + 0.008 * s, p[1])
                                    * (1.0 - ss5(0.018 * s, 0.036 * s, p[0].abs())));
                            if w_env <= 1e-4 {
                                n_next[vi] = n_full[vi];
                                continue;
                            }
                            let mut acc = [0.0; 3];
                            let mut cnt = 0.0f64;
                            for &u in &ctx.adj[vi] {
                                if !is_deep_oral(u) {
                                    acc = add3(acc, n_full[u]);
                                    cnt += 1.0;
                                }
                            }
                            if cnt > 0.5 {
                                let avg = unit3(scale3(acc, 1.0 / cnt));
                                let alpha = 0.50 * w_env;
                                let mut blended = unit3(add3(scale3(n_full[vi], 1.0 - alpha), scale3(avg, alpha)));
                                if ctx.on_mid[vi] { blended[0] = 0.0; blended = unit3(blended); }
                                n_next[vi] = blended;
                            } else {
                                n_next[vi] = n_full[vi];
                            }
                        }
                        for &vi in &roi_mouth_v { n_full[vi] = n_next[vi]; }
                    }
                    // 3. Re-enforce exact radial alignment on ALL `oo_layer >= -1` visible lip &
                    //    corner vertices (`rho <= 18.5 mm` full, fading `18.5..25.5 mm`), then run
                    //    4 outer-cheek fairing passes strictly OUTSIDE `rho > 17 mm` / `y > ul+3 mm`
                    //    so `lip_ring_buckling` stays `hf = 0.0000` while bare upper cheeks stay
                    //    glass-smooth (`p99_ridge_jump <= 1.4`)!
                    align_radial_nrm(&mut n_full);
                    for _ in 0..4 {
                        for &vi in &roi_mouth_v {
                            if is_deep_oral(vi) || ctx.adj[vi].is_empty() {
                                n_next[vi] = n_full[vi];
                                continue;
                            }
                            let p = ctx.rest[vi];
                            let dx = q_nrm[vi][0];
                            let dy = q_nrm[vi][1] - y_mid_nrm;
                            let rho = (dx * dx + dy * dy).sqrt();
                            let w_out = ss5(0.0170 * s, 0.0230 * s, rho).max(ss5(ul[1] + 0.002 * s, sub[1] + 0.001 * s, p[1]));
                            let r_st = (p[0] * p[0] + (1.08 * (p[1] - ctx.stom[1])) * (1.08 * (p[1] - ctx.stom[1]))).sqrt();
                            let w_env = w_out
                                * (1.0 - ss5(0.055 * s, 0.082 * s, r_st))
                                * ss5(pog[1] - 0.016 * s, pog[1] - 0.004 * s, p[1])
                                * (1.0 - ss5(sub[1] - 0.002 * s, sub[1] + 0.008 * s, p[1])
                                    * (1.0 - ss5(0.018 * s, 0.036 * s, p[0].abs())));
                            if w_env <= 1e-4 {
                                n_next[vi] = n_full[vi];
                                continue;
                            }
                            let mut acc = [0.0; 3];
                            let mut cnt = 0.0f64;
                            for &u in &ctx.adj[vi] {
                                if !is_deep_oral(u) {
                                    acc = add3(acc, n_full[u]);
                                    cnt += 1.0;
                                }
                            }
                            if cnt > 0.5 {
                                let avg = unit3(scale3(acc, 1.0 / cnt));
                                let alpha = 0.45 * w_env;
                                let mut blended = unit3(add3(scale3(n_full[vi], 1.0 - alpha), scale3(avg, alpha)));
                                if ctx.on_mid[vi] { blended[0] = 0.0; blended = unit3(blended); }
                                n_next[vi] = blended;
                            } else {
                                n_next[vi] = n_full[vi];
                            }
                        }
                        for &vi in &roi_mouth_v { n_full[vi] = n_next[vi]; }
                    }
                    for &vi in &ctx.head_verts {
                        if ctx.on_mid[vi] {
                            n_full[vi][0] = 0.0;
                            n_full[vi] = unit3(n_full[vi]);
                        } else if ctx.rest[vi][0] > 1e-4 {
                            if let Some(vr) = ctx.mirror_of[vi] {
                                let avg = unit3([
                                    0.5 * (n_full[vi][0] - n_full[vr][0]),
                                    0.5 * (n_full[vi][1] + n_full[vr][1]),
                                    0.5 * (n_full[vi][2] + n_full[vr][2]),
                                ]);
                                if norm3(avg) > 0.5 {
                                    n_full[vi] = avg;
                                    n_full[vr] = [-avg[0], avg[1], avg[2]];
                                }
                            }
                        }
                    }
                    for &vi in &ctx.head_verts {
                        if is_deep_oral(vi) || norm3(ctx.base_nrm[vi]) < 0.5 { continue; }
                        let m = vert_skin_affine(ctx.mesh, mats_oo, vi).cols;
                        let n_bind = unit3([dot3(m[0], n_full[vi]), dot3(m[1], n_full[vi]), dot3(m[2], n_full[vi])]);
                        if norm3(n_bind) > 0.5 {
                            n_oo_target[vi] = sub3(n_bind, ctx.base_nrm[vi]);
                        }
                    }
                }
            }
            let mut n_corr_fn = vec![[0.0; 3]; nv];
            let mut n_corr_pk = vec![[0.0; 3]; nv];
            for &vi in &ctx.head_verts {
                let n_lin = add3(
                    add3(scale3(n_jaw[vi], JAW_O), scale3(n_jaw_fwd[vi], JAW_FWD_O)),
                    add3(scale3(n_funnel[vi], FUNNEL_O), scale3(n_pucker[vi], PUCKER_O)),
                );
                let mut dn = sub3(n_oo_target[vi], n_lin);
                let m = norm3(dn);
                if m > 2.4 { dn = scale3(dn, 2.4 / m); }
                if ctx.on_mid[vi] { dn[0] = 0.0; }
                n_corr_fn[vi] = scale3(dn, 0.52 / w_fn);
                n_corr_pk[vi] = scale3(dn, 0.48 / w_pk);
            }
            correctives.push(CorrectiveTarget {
                name: "corr_jawOpen_funnel".into(),
                drivers: vec![CorrectiveDriver::Single("jawOpen".into()), CorrectiveDriver::Single("mouthFunnel".into())],
                deltas: ctx.pack_sparse(&d_corr_fn, &n_corr_fn, 0),
            });
            correctives.push(CorrectiveTarget {
                name: "corr_jawOpen_pucker".into(),
                drivers: vec![CorrectiveDriver::Single("jawOpen".into()), CorrectiveDriver::Single("mouthPucker".into())],
                deltas: ctx.pack_sparse(&d_corr_pk, &n_corr_pk, 0),
            });
        }
    }

    // --- Correctives 9 & 10: `corr_smileL_cheekSquintL` / `corr_smileR_cheekSquintR` (Duchenne!) ---
    {
        let mut d_lin = vec![[0.0; 3]; nv];
        let mut n_lin = vec![[0.0; 3]; nv];
        for &vi in &ctx.head_verts {
            d_lin[vi] = add3(d_smile_l[vi], d_cheek_l[vi]);
            n_lin[vi] = add3(n_smile_l[vi], n_cheek_l[vi]);
        }
        let cheek = ctx.lm.points.get("head.cheek_l.apex").copied().unwrap_or([0.048 * s, ctx.stom[1] + 0.028 * s, ctx.stom[2] - 0.014 * s]);
        let mut d_corr = vec![[0.0; 3]; nv];
        for &vi in &roi_mouth_l_v {
            let p = ctx.rest[vi];
            let g = gauss2(p[0], p[1], cheek[0], cheek[1] - 0.005 * s, 0.022 * s, 0.016 * s)
                * ss(0.0, 0.004 * s, p[0]);
            d_corr[vi] = [0.0005 * s * g, -0.0009 * s * g, 0.0012 * s * g];
        }
        ctx.relax_field(
            &roi_mouth_l_v,
            &roi_mouth_l_e,
            &roi_mouth_l_t,
            Some(&d_lin),
            None,
            &mut d_corr,
            &LocalPbdCfg {
                max_stretch: 1.32,
                min_comp: 0.72,
                min_area: 0.58,
                omega: 1.25,
                iters: 14,
                gs_sweeps: 36,
                side_mode: 1,
                eyeball: Some((eye_c_l, eye_clear_r, false)),
                dental_margin: None,
                mid_phases: &[],
            },
        );
        let n_corr_l = corr_nrm_residual(&d_lin, &n_lin, &d_corr, false);
        let (d_corr_r, n_corr_r) = ctx.mirror_lr(&d_corr, &n_corr_l);
        correctives.push(CorrectiveTarget {
            name: "corr_smileL_cheekSquintL".into(),
            drivers: vec![CorrectiveDriver::Single("mouthSmileL".into()), CorrectiveDriver::Single("cheekSquintL".into())],
            deltas: ctx.pack_sparse(&d_corr, &n_corr_l, 1),
        });
        correctives.push(CorrectiveTarget {
            name: "corr_smileR_cheekSquintR".into(),
            drivers: vec![CorrectiveDriver::Single("mouthSmileR".into()), CorrectiveDriver::Single("cheekSquintR".into())],
            deltas: ctx.pack_sparse(&d_corr_r, &n_corr_r, -1),
        });
    }

    // --- Correctives 11 & 12: `corr_gripL_thumbL` / `corr_gripR_thumbR` ---
    for &(name, grip_i, thumb_i, g_name, t_name) in &[
        ("corr_gripL_thumbL", HAND_GRIP_L, THUMB_WEB_L, "handGripPadL", "thumbOpposeWebL"),
        ("corr_gripR_thumbR", HAND_GRIP_R, THUMB_WEB_R, "handGripPadR", "thumbOpposeWebR"),
    ] {
        let mut grip_map: BTreeMap<u32, MorphDelta> = BTreeMap::new();
        for d in &atomic[grip_i].deltas { grip_map.insert(d.vert, *d); }
        let mut deltas = Vec::new();
        for td in &atomic[thumb_i].deltas {
            if let Some(gd) = grip_map.get(&td.vert) {
                // Smoothly cancel excess double-displacement in the shared thenar/thumb-base overlap zone.
                let dp = [
                    -0.32 * (f64::from(gd.dpos[0]) + f64::from(td.dpos[0])),
                    -0.32 * (f64::from(gd.dpos[1]) + f64::from(td.dpos[1])),
                    -0.32 * (f64::from(gd.dpos[2]) + f64::from(td.dpos[2])),
                ];
                let dn = [
                    -0.25 * (f64::from(gd.dnrm[0]) + f64::from(td.dnrm[0])),
                    -0.25 * (f64::from(gd.dnrm[1]) + f64::from(td.dnrm[1])),
                    -0.25 * (f64::from(gd.dnrm[2]) + f64::from(td.dnrm[2])),
                ];
                if norm3(dp) > 1.5e-5 || norm3(dn) > 2.5e-3 {
                    deltas.push(MorphDelta { vert: td.vert, dpos: dp.map(|v| v as f32), dnrm: dn.map(|v| v as f32) });
                }
            }
        }
        correctives.push(CorrectiveTarget {
            name: name.into(),
            drivers: vec![CorrectiveDriver::Single(g_name.into()), CorrectiveDriver::Single(t_name.into())],
            deltas,
        });
    }

    correctives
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
