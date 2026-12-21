//! Deterministic elastic soft-tissue membrane relaxation & curved dental-arch sliding
//! (`caelatura::elastic_face`) for procedural 3D FACS blendshapes.
//!
//! Solves three core problems of pure LBS facial animation at model-build time (zero runtime cost,
//! strictly deterministic `f64` + [`crate::dmath`], zero `HashMap`/`HashSet`, zero `unsafe`):
//! 1. **Curved Dental-Arch Horseshoe Sliding**: models maxillary and mandibular dental arches
//!    from [`HeadLandmarks`] and posed labial teeth so lips and cheeks glide without clipping.
//! 2. **Coupled Mid-Motion (`u = 0.5 / 0.75`) + Peak (`u = 1.0`) Symmetric Jacobi PBD**: solves a
//!    single rest-space residual jointly across shout phases with signed-area anti-flip protection.
//! 3. **Exact Smooth Morph Normal Recomputation**: recomputes smooth triangle-averaged normals on
//!    `rest + dense[k]` (`k = 1, 5, 7`) so stretched cheeks, brows, and lips shade accurately.

use std::collections::BTreeSet;

use crate::dmath;
use crate::homo::caput::HeadLandmarks;
use crate::mesh::MeshData;
use crate::morph::{MorphDelta, MorphTarget};
use crate::rig::Rig;

type D3 = [f64; 3];
type Mat3 = [[f64; 3]; 3];

#[derive(Clone, Copy)]
struct Affine3 { cols: Mat3, t: D3 }

impl Affine3 {
    const ID: Self = Self { cols: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], t: [0.0; 3] };
    fn apply(&self, p: D3) -> D3 { add3(mul_m3(self.cols, p), self.t) }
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

fn vert_skin_affine(mesh: &MeshData, skin_mats: &[Affine3], vi: usize) -> Affine3 {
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

fn collect_posed_labial_teeth(mesh: &MeshData, skin_mats: &[Affine3]) -> (Vec<(D3, D3)>, D3, D3) {
    let nv = mesh.positions.len();
    let (mut is_tooth, mut tooth_tris) = (vec![false; nv], Vec::new());
    for part in &mesh.parts {
        let m = part.material.to_ascii_lowercase();
        if !(m.contains("oral") || m.contains("teeth") || m.contains("tooth") || m.contains("enamel") || m.contains("dental")) { continue; }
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
        let p = vert_skin_affine(mesh, skin_mats, ti).apply(mesh.positions[ti].map(f64::from));
        posed_t[ti] = p; sum_x += p[0];
        for k in 0..3 { tmin[k] = tmin[k].min(p[k]); tmax[k] = tmax[k].max(p[k]); }
    }
    let nrms = compute_smooth_normals(&posed_t, &tooth_tris, nv);
    let (arch_cx, z_cut) = (sum_x / tooth_ids.len() as f64, tmin[2] + 0.30 * (tmax[2] - tmin[2]));
    let mut labial = Vec::new();
    for &ti in &tooth_ids {
        let (p, vn) = (posed_t[ti], nrms[ti]);
        let radial = unit3([p[0] - arch_cx, 0.0, p[2] - (tmin[2] - 0.010)]);
        let has_vn = norm3(vn) > 0.5;
        if p[2] < z_cut && (!has_vn || dot3(vn, radial) < 0.15) { continue; }
        labial.push((p, if has_vn && dot3(vn, radial) > 0.25 { vn } else { radial }));
    }
    (labial, tmin, tmax)
}

fn shout_morph_weights(u: f64) -> [f64; 8] {
    [0.0, (0.96 * u).clamp(0.0, 1.0), (0.25 * u).clamp(0.0, 1.0), (0.306 * u).clamp(0.0, 1.0),
     (0.30 * u).clamp(0.0, 1.0), (1.19 * u).clamp(0.0, 1.0), 0.0, (1.40 * u).clamp(0.0, 1.0)]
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
                ([0.0, -0.0012 * open * m, -0.0018 * open * m], [-10.0 * open, 0.0, 0.0], [1.0; 3])
            }
            "jaw" => {
                let raw = (2.6 * au25 + 16.5 * au26 + 13.5 * au27 + 1.5 * au16).clamp(0.0, 32.0);
                let p2 = ((raw - 10.0) / 22.0).clamp(0.0, 1.0);
                let p2s = p2 * p2 * (3.0 - 2.0 * p2);
                let hinge = if raw > 10.0 { 10.0 + (raw - 10.0) * 0.36 } else { raw };
                ([0.0, -0.0054 * m * p2s, 0.0185 * m * p2s], [hinge, 0.0, 0.0], [1.0; 3])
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

fn dental_push_for_vert(p: D3, rest_p: D3, ph: &ShoutPhase, ctx: &PbdCtx<'_>, clear_m: f64) -> D3 {
    if !ph.labial_teeth.is_empty() {
        if p[0] < ph.tmin[0] - 0.009 || p[0] > ph.tmax[0] + 0.009 || p[1] < ph.tmin[1] - 0.007
            || p[1] > ph.tmax[1] + 0.007 || p[2] < ph.tmin[2] - 0.015 || p[2] > ph.tmax[2] + 0.025 { return [0.0; 3]; }
        let (mut best_d2, mut best_tp, mut best_tn) = (f64::INFINITY, [0.0; 3], [0.0, 0.0, 1.0]);
        for &(tp, tn) in &ph.labial_teeth {
            let (dx, dy, dz) = (p[0] - tp[0], p[1] - tp[1], p[2] - tp[2]);
            let d2 = dx * dx + dy * dy + 0.25 * dz * dz;
            if d2 < best_d2 { best_d2 = d2; best_tp = tp; best_tn = tn; }
        }
        if (p[0] - best_tp[0]).abs() <= 0.012 && (p[1] - best_tp[1]).abs() <= 0.010 {
            let c = dot3(sub3(p, best_tp), best_tn);
            if c < clear_m && c > -0.0055 * ctx.s { return scale3(best_tn, (clear_m - c).min(0.0050 * ctx.s)); }
        }
        return [0.0; 3];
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
    labial_teeth: Vec<(D3, D3)>, tmin: D3, tmax: D3,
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
    let (labial_teeth, tmin, tmax) = collect_posed_labial_teeth(mesh, &skin_mats);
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

/// Smooths FACS morph fields, runs coupled mid-motion (`u = 0.5 / 0.75`) + peak (`u = 1.0`)
/// symmetric Jacobi PBD relaxation, and recomputes exact smooth vertex normal deltas (`dense_n`).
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

    // 1. Jacobi diffusion on each morph field (eliminates edge cliffs across lip/eyelid rolls).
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

    // 2. Curved rest-space dental-arch barrier on perioral morphs (`au10`, `au12`, `au16_25`).
    for mi in [5usize, 6, 7] {
        for &vi in &head_verts {
            if !is_outer_labial[vi] || dot3(dense[mi][vi], dense[mi][vi]) < 1e-12 { continue; }
            let p2 = arch_lo.slide_out(arch_up.slide_out(add3(rest[vi], dense[mi][vi]), 0.0014 * s), 0.0014 * s);
            let mut nd = sub3(p2, rest[vi]);
            if on_mid[vi] { nd[0] = 0.0; }
            dense[mi][vi] = nd;
        }
    }

    // 3. Coupled multi-phase (`u = 1.0`, `u = 0.5`, `u = 0.75`) symmetric Jacobi PBD.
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

    // 4. Recompute exact smooth vertex normal deltas (`dense_n`) on `rest + dense[k]` (`k = 1, 5, 7`).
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

    // Rebuild sparse `MorphDelta` vectors deterministically in ascending vertex order.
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
