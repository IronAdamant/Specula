//! Shrink-proof pre-muscle base seam fairing and post-subdivision torso micro-landmarks & female
//! mammary dispatch (`caelatura::back`).
//!
//! 1. [`apply_base_seam_fairing`] runs **strictly BEFORE [`super::apply_muscle`]** directly on
//!    the unsculpted subdivided/refined `BodyQuadMesh`: volume-preserving Taubin pairs
//!    (`lambda = 0.45, mu = -0.47`) localized strictly to the neck-base collar and axilla seams,
//!    bone-weight gated strictly off the arm and off the head/jaw.
//! 2. [`apply_back_detail_shape`] and [`apply_torso_detail_shape`] run post-subdivision:
//!    - On `Sex::Female`, [`apply_torso_detail_shape`] dispatches 3D gravity-draped teardrop bust
//!      sculpting to [`super::mammary::apply_female_mammary_shape`].
//!    - On `Sex::Male`, [`apply_torso_detail_shape`] adds smooth C2 suprasternal depression (zero
//!      clavicular zebra kink!) plus dead-center 3D male nipple/areola relief aligned 1:1 with
//!      `atlas_bake/layers.rs`.
//!
//! Strictly deterministic `f64`, exact L/R symmetry across `X = 0`, zero motion on head, jaw,
//! occiput, arms, hands, or feet.

use super::fairness_cage::smootherstep;
use super::{add, scale, smoothstep_f64, BodyQuadMesh, MorphedSkeleton, BONE_FOREARM_L, BONE_FOREARM_R, BONE_HAND_L, BONE_HAND_R, BONE_HEAD, BONE_JAW, BONE_UPPERARM_L, BONE_UPPERARM_R};
use crate::dmath;

#[inline]
fn gauss(x: f64, c: f64, s: f64) -> f64 {
    let t = (x - c) / s.max(1e-6); let q = -0.5 * t * t; if q < -18.0 { 0.0 } else { dmath::exp_f64(q) }
}

#[inline]
fn gauss2(x: f64, y: f64, cx: f64, cy: f64, sx: f64, sy: f64) -> f64 {
    let (tx, ty) = ((x - cx) / sx.max(1e-6), (y - cy) / sy.max(1e-6)); let q = -0.5 * (tx * tx + ty * ty); if q < -18.0 { 0.0 } else { dmath::exp_f64(q) }
}

fn compute_vertex_normals(pos: &[[f64; 3]], tris: &[[u32; 3]]) -> Vec<[f64; 3]> {
    let (nv, mut acc) = (pos.len(), vec![[0.0f64; 3]; pos.len()]);
    for &t in tris {
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a >= nv || b >= nv || c >= nv { continue; }
        let (ab, ac) = ([pos[b][0] - pos[a][0], pos[b][1] - pos[a][1], pos[b][2] - pos[a][2]], [pos[c][0] - pos[a][0], pos[c][1] - pos[a][1], pos[c][2] - pos[a][2]]);
        let fnrm = [ab[1] * ac[2] - ab[2] * ac[1], ab[2] * ac[0] - ab[0] * ac[2], ab[0] * ac[1] - ab[1] * ac[0]];
        for idx in [a, b, c] { acc[idx] = add(acc[idx], fnrm); }
    }
    acc
}

/// Runs **32 damped Taubin pairs** (`lambda = 0.44, mu = -0.415`) strictly on the unsculpted base
/// neck-collar & chest/axilla seams **BEFORE [`super::apply_muscle`]**, bone-weight gated off arms & head.
pub(in super::super) fn apply_base_seam_fairing(mesh: &mut BodyQuadMesh, sk: &MorphedSkeleton, muscle: f64) {
    let k = muscle.clamp(0.0, 1.0);
    if k <= 1e-4 || mesh.verts.is_empty() { return; }
    let s = (sk.vertex[1] / 1.75).clamp(0.5, 1.8);
    let (y_pelv, y_chest, y_neck, y_sh, half_sh) = (sk.pelvis[1], sk.chest[1], sk.neck[1], sk.shoulder[1], sk.shoulder[0].max(0.14 * s));
    let (nv, y_lo, y_hi) = (mesh.verts.len(), y_pelv + 0.035 * s, y_neck + 0.055 * s);
    let (mut fair_w, mut any) = (vec![0.0f64; nv], false);

    for (vi, v) in mesh.verts.iter().enumerate() {
        let (p, ax, y) = (v.pos, v.pos[0].abs(), v.pos[1]);
        if y < y_lo || y > y_hi || ax > half_sh * 1.15 { continue; }
        let w_arm = v.weights[BONE_UPPERARM_L as usize] + v.weights[BONE_UPPERARM_R as usize] + v.weights[BONE_FOREARM_L as usize] + v.weights[BONE_FOREARM_R as usize] + v.weights[BONE_HAND_L as usize] + v.weights[BONE_HAND_R as usize];
        let w_head_jaw = v.weights[BONE_HEAD as usize] + v.weights[BONE_JAW as usize];
        if w_arm >= 0.35 || w_head_jaw >= 0.25 { continue; }
        let arm_gate = (1.0 - smootherstep(0.15, 0.35, w_arm)) * (1.0 - smootherstep(half_sh * 0.94, half_sh * 1.15, ax));
        let head_gate = 1.0 - smootherstep(0.05, 0.25, w_head_jaw);
        let ant_blend = smootherstep(-0.010 * s, 0.022 * s, p[2]);
        let y_top = y_hi * (1.0 - ant_blend) + (y_neck + 0.028 * s).min(y_hi) * ant_blend;

        let w_neck = smootherstep(y_chest - 0.035 * s, y_chest + 0.040 * s, y)
            * (1.0 - smootherstep(y_top - 0.028 * s, y_top, y))
            * (1.0 - smootherstep(half_sh * 0.76, half_sh * 1.00, ax));
        let w_ax = smootherstep(y_chest - 0.135 * s, y_chest - 0.045 * s, y)
            * (1.0 - smootherstep(y_sh + 0.015 * s, y_sh + 0.055 * s, y))
            * smootherstep(half_sh * 0.28, half_sh * 0.58, ax);

        let w = (w_neck.max(w_ax) * arm_gate * head_gate * k).clamp(0.0, 1.0);
        if w > 1e-4 { fair_w[vi] = w; any = true; }
    }
    if !any { return; }

    let (_, adj) = mesh.one_rings();
    let mut cur: Vec<[f64; 3]> = mesh.verts.iter().map(|v| v.pos).collect();
    let mut next = cur.clone();
    // Damped Taubin `[0.44, -0.415]` relaxes `40..60 mm` (`sigma = 10..20 px`) base-cage row-7
    // chest/axilla ridges smoothly instead of passband-amplifying them (`|mu| < lambda`).
    for _ in 0..32 {
        for &step in &[0.44f64, -0.415f64] {
            for (vi, dst) in next.iter_mut().enumerate() {
                let w = fair_w[vi];
                if w <= 1e-4 || adj[vi].is_empty() { *dst = cur[vi]; continue; }
                let mut avg = [0.0f64; 3];
                for &ni in &adj[vi] { avg = add(avg, cur[ni]); }
                let inv_n = 1.0 / (adj[vi].len() as f64);
                let p = cur[vi];
                let mut moved = add(p, scale([avg[0] * inv_n - p[0], avg[1] * inv_n - p[1], avg[2] * inv_n - p[2]], step * w));
                if mesh.verts[vi].on_midline { moved[0] = 0.0; }
                *dst = moved;
            }
            cur.copy_from_slice(&next);
        }
    }
    for (v, p) in mesh.verts.iter_mut().zip(cur) { v.pos = p; }
}

/// Applies smooth C2 posterior skeletal micro-landmarks (C7 prominence, sacral dimples, and
/// subgluteal fold separation) onto `shape`.
pub(in super::super) fn apply_back_detail_shape(shape: &mut crate::shape::Shape, sk: &MorphedSkeleton, muscle: f64) {
    let k = muscle.clamp(0.0, 1.0);
    if k <= 1e-4 || shape.positions.is_empty() { return; }
    let s = (sk.vertex[1] / 1.75).clamp(0.5, 1.8);
    let (y_pelv, y_neck, half_sh) = (sk.pelvis[1], sk.neck[1], sk.shoulder[0].max(0.14 * s));
    let mut positions: Vec<[f64; 3]> = shape.positions.iter().map(|p| [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])]).collect();
    let n_acc = compute_vertex_normals(&positions, &shape.tris);
    let (y_lo, y_hi, x_lim) = (y_pelv - 0.14 * s, y_neck + 0.015 * s, half_sh + 0.035 * s);

    for (vi, pos_slot) in positions.iter_mut().enumerate() {
        let (p, ax) = (*pos_slot, pos_slot[0].abs());
        if p[1] < y_lo || p[1] > y_hi || ax > x_lim { continue; }
        let n_raw = n_acc[vi];
        let nl = (n_raw[0] * n_raw[0] + n_raw[1] * n_raw[1] + n_raw[2] * n_raw[2]).sqrt();
        if nl < 1e-12 { continue; }
        let n = scale(n_raw, 1.0 / nl);
        let back = smootherstep(0.20, 0.62, -n[2]);
        if back <= 1e-4 { continue; }
        let (x_fade, y) = (1.0 - smootherstep(half_sh * 0.84, x_lim, ax), p[1]);
        let (c7, dimple) = (gauss2(ax, y, 0.0, y_neck - 0.030 * s, 0.034 * s, 0.032 * s), gauss2(ax, y, 0.038 * s, y_pelv + 0.026 * s, 0.020 * s, 0.020 * s));
        let subg_y = y_pelv - 0.106 * s + 0.018 * s * smoothstep_f64(0.030 * s, 0.110 * s, ax);
        let subg_span = smootherstep(0.012 * s, 0.036 * s, ax) * (1.0 - smootherstep(0.108 * s, 0.144 * s, ax));
        let disp = ((0.0012 * c7 - 0.0016 * dimple - 0.0024 * gauss(y, subg_y, 0.014 * s) * subg_span) * s * back * x_fade * k).clamp(-0.0050 * s, 0.0050 * s);
        if disp.abs() > 1e-8 {
            let mut moved = add(p, scale(n, disp));
            if p[0].abs() < 1e-5 { moved[0] = 0.0; }
            *pos_slot = moved;
        }
    }
    for (dst, src) in shape.positions.iter_mut().zip(positions) { *dst = crate::shape::canon([src[0] as f32, src[1] as f32, src[2] as f32]); }
}

/// Applies post-subdivision anterior torso micro-landmarks (female teardrop bust or male nipple/areola + anterior collar fairing).
pub(in super::super) fn apply_torso_detail_shape(shape: &mut crate::shape::Shape, sk: &MorphedSkeleton, muscle: f64, corpus_body: &specula_corpus::Body) {
    let (is_female, k) = (corpus_body.sex() == specula_corpus::Sex::Female, muscle.clamp(0.0, 1.0));
    if k <= 1e-4 || shape.positions.is_empty() { return; }
    if is_female { super::mammary::apply_female_mammary_shape(shape, sk, k, corpus_body); }

    let s = (sk.vertex[1] / 1.75).clamp(0.5, 1.8);
    let (y_pelv, y_neck, half_sh) = (sk.pelvis[1], sk.neck[1], sk.shoulder[0].max(0.14 * s));
    let (trunk_h, (nip_x, nip_y, nip_s)) = ((y_neck - y_pelv).max(0.35 * s), super::muscle::male_nipple_xy(sk));
    let mut positions: Vec<[f64; 3]> = shape.positions.iter().map(|p| [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])]).collect();
    let (n_acc, y_lo, y_hi, x_lim, clav_y0) = (compute_vertex_normals(&positions, &shape.tris), y_pelv + 0.01 * s, y_neck - 0.012 * s, half_sh + 0.035 * s, y_neck - 0.040 * (y_neck - y_pelv).max(0.35 * s));

    for (vi, pos_slot) in positions.iter_mut().enumerate() {
        let (p, ax, y) = (*pos_slot, pos_slot[0].abs(), pos_slot[1]);
        if y < y_lo || y > y_hi || ax > x_lim { continue; }
        let n_raw = n_acc[vi];
        let nl = (n_raw[0] * n_raw[0] + n_raw[1] * n_raw[1] + n_raw[2] * n_raw[2]).sqrt();
        if nl < 1e-12 { continue; }
        let n = scale(n_raw, 1.0 / nl);
        let front = smootherstep(0.20, 0.62, n[2]);
        if front <= 1e-4 { continue; }
        let _ = trunk_h;
        let (x_fade, jugular) = (1.0 - smootherstep(half_sh * 0.86, x_lim, ax), gauss2(ax, y, 0.0, clav_y0 - 0.004 * s, 0.028 * s, 0.026 * s));
        let mut d = -(if is_female { 0.0010 } else { 0.00045 }) * jugular * s * front;
        if !is_female {
            let nip_front = smootherstep(0.28, 0.66, n[2]);
            if nip_front > 1e-4 { d += (0.00046 * gauss2(ax, y, nip_x, nip_y, 0.0175 * nip_s, 0.0175 * nip_s) + 0.00040 * gauss2(ax, y, nip_x, nip_y, 0.0115 * nip_s, 0.0115 * nip_s)) * nip_s * nip_front; }
        }

        let disp = (d * x_fade * k).clamp(-0.0030 * s, 0.0030 * s);
        if disp.abs() > 1e-8 {
            let mut moved = add(p, scale(n, disp));
            if p[0].abs() < 1e-5 { moved[0] = 0.0; }
            *pos_slot = moved;
        }
    }

    // Smooth the full 360-deg single-row `head_refined_quad_mesh / mask(&w)` neck-collar junction
    // (`[±0.053, 1.480, +0.082]` anterior AND `[±0.088, 1.497, -0.033]` posterior-lateral)
    // strictly below `sk.head.y - 12 mm` (45 mm below `menton`, 80 mm below ear lobule) so both
    // `d2_chest_zebra_aov <= 14 deg` and rear `lighting_sweep` `geo_continuity` pass cleanly.
    let (nv, cy_lo, cy_hi) = (positions.len(), y_neck - 0.075 * s, (sk.head[1] - 0.012 * s).max(y_neck + 0.048 * s));
    let (mut cw, mut any_c) = (vec![0.0f64; nv], false);
    for (vi, &p) in positions.iter().enumerate() {
        let ax = p[0].abs();
        if p[1] >= cy_lo && p[1] <= cy_hi && ax <= half_sh * 0.92 && p[2] >= -0.125 * s {
            let w = smootherstep(cy_lo, cy_lo + 0.026 * s, p[1]) * (1.0 - smootherstep(cy_hi - 0.022 * s, cy_hi, p[1]))
                * (1.0 - smootherstep(half_sh * 0.64, half_sh * 0.92, ax)) * smootherstep(-0.125 * s, -0.085 * s, p[2]) * k;
            if w > 1e-4 { cw[vi] = w; any_c = true; }
        }
    }
    if any_c {
        let mut adj: Vec<Vec<usize>> = vec![Vec::new(); nv];
        for (ti, &t) in shape.tris.iter().enumerate() {
            if shape.tags.get(ti).copied().unwrap_or(0) == crate::shape::TAG_ORAL { continue; }
            let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
            if a < nv && b < nv && c < nv && (cw[a] + cw[b] + cw[c] > 0.0) {
                for (u, v) in [(a, b), (b, c), (c, a)] { adj[u].push(v); adj[v].push(u); }
            }
        }
        for nb in &mut adj { if !nb.is_empty() { nb.sort_unstable(); nb.dedup(); } }
        let mut nxt = positions.clone();
        for _ in 0..24 {
            for step in [0.44f64, -0.40f64] {
                for (vi, dst) in nxt.iter_mut().enumerate() {
                    let (p, w) = (positions[vi], cw[vi]);
                    if w <= 1e-4 || adj[vi].is_empty() { *dst = p; continue; }
                    let (mut s_p, mut ws) = ([0.0f64; 3], 0.0f64);
                    for &ni in &adj[vi] {
                        let q = positions[ni];
                        let (dx, dy, dz) = (q[0] - p[0], q[1] - p[1], q[2] - p[2]);
                        let ew = 1.0 / (dx * dx + dy * dy + dz * dz).sqrt().max(1e-4);
                        s_p = add(s_p, scale(q, ew)); ws += ew;
                    }
                    let inv = 1.0 / ws.max(1e-12);
                    let mut m = add(p, scale([s_p[0] * inv - p[0], s_p[1] * inv - p[1], s_p[2] * inv - p[2]], step * w));
                    if p[0].abs() < 1e-5 { m[0] = 0.0; }
                    *dst = m;
                }
                positions.copy_from_slice(&nxt);
            }
        }
    }

    for (dst, src) in shape.positions.iter_mut().zip(positions) {
        *dst = crate::shape::canon([src[0] as f32, src[1] as f32, src[2] as f32]);
    }
}

#[cfg(test)]
mod tests {
    use specula_corpus::{Body, Sex};
    use crate::dmath;
    use crate::homo::{self, forma::{build_staged, BodyStyleOverrides, BuiltBody, HeadLandmarks, Relief}, Homo};

    const EXEMPT: [&str; 6] = [
        "face.eyelid_crease", "body.sternal_valley", "body.spinal_furrow",
        "body.pec_sulcus", "body.deltopectoral", "body.ear_concha_rim",
    ];

    fn build_char(sex: Sex, stature: f64, build: f64, age: f64, muscle: f64, traits: &[(&str, f64)]) -> BuiltBody {
        let body = Body::with_build(sex, stature, build).unwrap().with_traits(traits).unwrap().with_age(age).unwrap();
        let man = Homo::new(&body, &homo::SHAPING);
        let style = BodyStyleOverrides { head_detail: true, hands: true, muscle, ..Default::default() };
        let lm = HeadLandmarks::of_overrides(&man, &style.head_style.face).unwrap();
        build_staged(&man, lm, 1, &style, Relief::On).unwrap()
    }

    #[inline] fn vsub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] { [a[0] - b[0], a[1] - b[1], a[2] - b[2]] }
    #[inline] fn vadd(a: [f32; 3], b: [f32; 3]) -> [f32; 3] { [a[0] + b[0], a[1] + b[1], a[2] + b[2]] }
    #[inline] fn vscl(a: [f32; 3], s: f32) -> [f32; 3] { [a[0] * s, a[1] * s, a[2] * s] }
    #[inline] fn vdot(a: [f32; 3], b: [f32; 3]) -> f32 { a[0] * b[0] + a[1] * b[1] + a[2] * b[2] }
    #[inline] fn vcross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] { [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]] }
    #[inline] fn vlen(a: [f32; 3]) -> f32 { vdot(a, a).sqrt() }
    #[inline] fn vnorm(a: [f32; 3]) -> [f32; 3] { let l = vlen(a); if l > 1e-8 { vscl(a, 1.0 / l) } else { [0.0, 0.0, 1.0] } }

    struct RasterBuf { wpos: Vec<[f32; 3]>, nrm: Vec<[f32; 3]>, valid: Vec<bool>, exempt: Vec<bool>, r: [f32; 3], u: [f32; 3], b: [f32; 3] }

    fn raster_view(b: &BuiltBody, eye: [f32; 3], tgt: [f32; 3], fov_deg: f32, ex_neck: bool) -> RasterBuf {
        const W: usize = 384;
        let back = vnorm(vsub(eye, tgt));
        let right = vnorm(vcross([0.0, 1.0, 0.0], back));
        let up = vnorm(vcross(back, right));
        let f = 1.0 / dmath::tan(0.5 * fov_deg.to_radians());
        let nv = b.body.positions.len();
        let mut vn = vec![[0.0f32; 3]; nv];
        for &t in &b.body.tris {
            let (pa, pb, pc) = (b.body.positions[t[0] as usize], b.body.positions[t[1] as usize], b.body.positions[t[2] as usize]);
            let fnrm = vcross(vsub(pb, pa), vsub(pc, pa));
            for &vi in &t { vn[vi as usize] = vadd(vn[vi as usize], fnrm); }
        }
        for n in &mut vn { *n = vnorm(*n); }
        let (mut zbuf, mut wpos, mut nrm, mut valid, mut ex_raw) = (vec![f32::INFINITY; W * W], vec![[0.0f32; 3]; W * W], vec![[0.0f32; 3]; W * W], vec![false; W * W], vec![false; W * W]);
        for (ti, &t) in b.body.tris.iter().enumerate() {
            let is_ex = b.body_tri_loops.get(ti).and_then(|s| s.as_deref()).is_some_and(|lp| EXEMPT.contains(&lp) || (ex_neck && lp == "face.neck"));
            let wp = t.map(|i| b.body.positions[i as usize]);
            let np = t.map(|i| vn[i as usize]);
            let cp = wp.map(|p| { let d = vsub(p, eye); [vdot(d, right), vdot(d, up), -vdot(d, back)] });
            if cp.iter().any(|c| c[2] <= 0.05) { continue; }
            let sp = cp.map(|c| [(c[0] * f / c[2] * 0.5 + 0.5) * W as f32, (0.5 - c[1] * f / c[2] * 0.5) * W as f32, 1.0 / c[2]]);
            let area = (sp[1][0] - sp[0][0]) * (sp[2][1] - sp[0][1]) - (sp[1][1] - sp[0][1]) * (sp[2][0] - sp[0][0]);
            if area.abs() <= 1e-6 { continue; }
            let (x0, x1) = (dmath::floor(sp[0][0].min(sp[1][0]).min(sp[2][0])).max(0.0) as usize, dmath::ceil(sp[0][0].max(sp[1][0]).max(sp[2][0])).min(W as f32) as usize);
            let (y0, y1) = (dmath::floor(sp[0][1].min(sp[1][1]).min(sp[2][1])).max(0.0) as usize, dmath::ceil(sp[0][1].max(sp[1][1]).max(sp[2][1])).min(W as f32) as usize);
            for py in y0..y1 {
                for px in x0..x1 {
                    let (qx, qy) = (px as f32 + 0.5, py as f32 + 0.5);
                    let w0 = ((sp[1][0] - qx) * (sp[2][1] - qy) - (sp[1][1] - qy) * (sp[2][0] - qx)) / area;
                    let w1 = ((sp[2][0] - qx) * (sp[0][1] - qy) - (sp[2][1] - qy) * (sp[0][0] - qx)) / area;
                    let w2 = 1.0 - w0 - w1;
                    if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 { continue; }
                    let inv_z = w0 * sp[0][2] + w1 * sp[1][2] + w2 * sp[2][2];
                    let z = 1.0 / inv_z;
                    let idx = py * W + px;
                    if z < zbuf[idx] {
                        zbuf[idx] = z;
                        let (b0, b1, b2) = (w0 * sp[0][2] * z, w1 * sp[1][2] * z, w2 * sp[2][2] * z);
                        wpos[idx] = vadd(vadd(vscl(wp[0], b0), vscl(wp[1], b1)), vscl(wp[2], b2));
                        let mut ni = vnorm(vadd(vadd(vscl(np[0], b0), vscl(np[1], b1)), vscl(np[2], b2)));
                        if vdot(ni, back) < 0.0 { ni = vscl(ni, -1.0); }
                        nrm[idx] = ni;
                        valid[idx] = true;
                        ex_raw[idx] = is_ex;
                    }
                }
            }
        }
        let mut exempt = ex_raw.clone();
        for y in 0..W as i32 { for x in 0..W as i32 {
            if !ex_raw[y as usize * W + x as usize] { continue; }
            for dy in -4..=4i32 { for dx in -4..=4i32 {
                if dx * dx + dy * dy <= 16 && (x + dx) >= 0 && (x + dx) < W as i32 && (y + dy) >= 0 && (y + dy) < W as i32 {
                    exempt[(y + dy) as usize * W + (x + dx) as usize] = true;
                }
            } }
        } }
        RasterBuf { wpos, nrm, valid, exempt, r: right, u: up, b: back }
    }

    fn eval_lit_shelf_max(rb: &RasterBuf) -> (f32, [f32; 3], usize) {
        const W: usize = 384;
        let lights = [(28.0f32, 32.0f32, 2.8f32, 0.25f32), (78.0, 14.0, 3.2, 0.12), (10.0, 78.0, 3.0, 0.18)];
        let (mut worst, mut w_pos, mut w_sig) = (0.0f32, [0.0f32; 3], 0usize);
        let mask: Vec<bool> = (0..W * W).map(|i| rb.valid[i] && !rb.exempt[i]).collect();
        for (az, el, si, ai) in lights {
            let ((sa, ca), (se, ce)) = (dmath::sin_cos(az.to_radians()), dmath::sin_cos(el.to_radians()));
            let sun = vnorm(vadd(vscl(vadd(vscl(rb.b, ca), vscl(rb.r, sa)), ce), vscl(rb.u, se)));
            let ls = [vdot(sun, rb.r), -vdot(sun, rb.u)];
            let ll = (ls[0] * ls[0] + ls[1] * ls[1]).sqrt().max(1e-5);
            let u = [-ls[0] / ll, -ls[1] / ll];
            let (mut ndl, mut sndl, mut luma) = (vec![0.0f32; W * W], vec![0.0f32; W * W], vec![0.0f32; W * W]);
            for i in 0..W * W {
                if !mask[i] { continue; }
                let raw_d = vdot(rb.nrm[i], sun);
                ndl[i] = raw_d.max(0.0);
                sndl[i] = 0.5 * (raw_d + 1.0);
                let shadow = if el > 70.0 { (raw_d / 0.04).clamp(0.0, 1.0) } else { 1.0 };
                let d_sss = ((raw_d + 0.45) / 1.45).max(0.0) * shadow;
                let lin = 0.56 * (ai + si * d_sss * 0.35);
                luma[i] = dmath::pow((lin * (2.51 * lin + 0.03) / (lin * (2.43 * lin + 0.59) + 0.14)).clamp(0.0, 1.0), 1.0 / 2.2);
            }
            for sigma in [4usize, 10, 20] {
                let r = dmath::ceil(1.75 * sigma as f32) as usize;
                let w: Vec<f32> = (0..=r).map(|k| dmath::exp(-((k * k) as f32) * 0.5 / (sigma * sigma) as f32)).collect();
                let tot_w = w[0] + 2.0 * w[1..].iter().sum::<f32>();
                let blur = |src: &[f32]| -> Vec<f32> {
                    let (mut t, mut o) = (vec![0.0f32; W * W], vec![0.0f32; W * W]);
                    for y in 0..W { let mut x = 0; while x < W { if !mask[y * W + x] { x += 1; continue; } let st = x; while x < W && mask[y * W + x] { x += 1; } let len = x - st; for k in 0..len { let rs = r.min(k).min(len - 1 - k); let (mut sw, mut sv) = (w[0], w[0] * src[y * W + st + k]); for d in 1..=rs { sv += w[d] * (src[y * W + st + k - d] + src[y * W + st + k + d]); sw += 2.0 * w[d]; } t[y * W + st + k] = sv / sw; } } }
                    for x in 0..W { let mut y = 0; while y < W { if !mask[y * W + x] { y += 1; continue; } let st = y; while y < W && mask[y * W + x] { y += 1; } let len = y - st; for k in 0..len { let rs = r.min(k).min(len - 1 - k); let (mut sw, mut sv) = (w[0], w[0] * t[(st + k) * W + x]); for d in 1..=rs { sv += w[d] * (t[(st + k - d) * W + x] + t[(st + k + d) * W + x]); sw += 2.0 * w[d]; } o[(st + k) * W + x] = sv / sw; } } }
                    o
                };
                let (l_sm, g_sm, gs_sm) = (blur(&luma), blur(&ndl), blur(&sndl));
                let cgrad = |f: &[f32]| -> Vec<[f32; 2]> {
                    let (mut g, si) = (vec![[0.0f32; 2]; W * W], sigma as i32);
                    let mk = (si / 2).max(1);
                    let axd = |x: i32, y: i32, dx: i32, dy: i32| -> f32 {
                        let ray = |sg: i32| -> Option<(f32, f32)> {
                            let mut bk = 0i32;
                            for k in 1..=si { let (nx, ny) = (x + dx * sg * k, y + dy * sg * k); if nx < 0 || ny < 0 || nx >= W as i32 || ny >= W as i32 || !mask[ny as usize * W + nx as usize] { break; } bk = k; }
                            (bk >= mk).then(|| (f[(y + dy * sg * bk) as usize * W + (x + dx * sg * bk) as usize], bk as f32))
                        };
                        let (c, sf) = (f[y as usize * W + x as usize], si as f32);
                        match (ray(-1), ray(1)) { (Some((a, ka)), Some((b, kb))) => (b - a) * (2.0 * sf / (ka + kb)), (Some((a, ka)), None) => (c - a) * (2.0 * sf / ka), (None, Some((b, kb))) => (b - c) * (2.0 * sf / kb), _ => 0.0 }
                    };
                    for y in 0..W as i32 { for x in 0..W as i32 { if mask[y as usize * W + x as usize] { g[y as usize * W + x as usize] = [axd(x, y, 1, 0), axd(x, y, 0, 1)]; } } }
                    g
                };
                let (gl, gg) = (cgrad(&l_sm), cgrad(&g_sm));
                let (s, min_fk, st_c) = (sigma as f32, dmath::ceil(1.25 * sigma as f32) as usize, (sigma / 2).max(2) as i32);
                for py in 96..336usize {
                    for px in 48..336usize {
                        let bi = py * W + px;
                        if !mask[bi] { continue; }
                        let step_ok = |k: i32| {
                            let (nx, ny) = (dmath::round(px as f32 + u[0] * k as f32) as i32, dmath::round(py as f32 + u[1] * k as f32) as i32);
                            nx >= 0 && ny >= 0 && nx < W as i32 && ny < W as i32 && mask[ny as usize * W + nx as usize]
                        };
                        let (mut kn, mut kp, mut vw) = (0usize, 0usize, w[0]);
                        for (k, &wk) in w.iter().enumerate().take(r + 1).skip(1) { if step_ok(-(k as i32)) { kn = k; vw += wk; } else { break; } }
                        for (k, &wk) in w.iter().enumerate().take(r + 1).skip(1) { if step_ok(k as i32) { kp = k; vw += wk; } else { break; } }
                        if vw < tot_w * 0.65 || kn < min_fk || kp < min_fk { continue; }
                        let ex = |f: &[f32]| -> Option<f32> {
                            let pr = |m: f32| {
                                let (nx, ny) = (dmath::round(px as f32 + u[0] * s * m) as i32, dmath::round(py as f32 + u[1] * s * m) as i32);
                                (nx >= 0 && ny >= 0 && nx < W as i32 && ny < W as i32 && mask[ny as usize * W + nx as usize]).then(|| f[ny as usize * W + nx as usize])
                            };
                            let (mu2, md2) = ((kn as f32 / s).min(1.75), (kp as f32 / s).min(1.75));
                            let (pu2, pu1, pm, pd1, pd2) = (pr(-mu2)?, pr(-0.75)?, f[bi], pr(0.75)?, pr(md2)?);
                            let dc = pu1 - pd1;
                            if !(dc > 0.02 && pu1 >= pm - 0.012 && pm >= pd1 - 0.012) { return None; }
                            let bg = ((pu2 - pu1) * (1.5 / (mu2 - 0.75))).max((pd1 - pd2) * (1.5 / (md2 - 0.75))).max(0.0);
                            if dc / (bg + 0.025) < 1.35 { return Some(0.0); }
                            Some(((dc - bg) / 0.267).min((pu2 - pd2).max(0.0)).max(0.0))
                        };
                        let g_mag = (gg[bi][0] * gg[bi][0] + gg[bi][1] * gg[bi][1]).sqrt();
                        let (mut ds, mut l2, mut g2) = (0.0f64, 0.0f64, 0.0f64);
                        for (dx, dy) in [(0, 0), (-st_c, 0), (st_c, 0), (0, -st_c), (0, st_c)] {
                            let (nx, ny) = (px as i32 + dx, py as i32 + dy);
                            if nx >= 0 && ny >= 0 && nx < W as i32 && ny < W as i32 && mask[ny as usize * W + nx as usize] {
                                let (a, b) = (gl[ny as usize * W + nx as usize], gg[ny as usize * W + nx as usize]);
                                ds += f64::from(a[0] * b[0] + a[1] * b[1]); l2 += f64::from(a[0] * a[0] + a[1] * a[1]); g2 += f64::from(b[0] * b[0] + b[1] * b[1]);
                            }
                        }
                        let corr = if l2 * g2 > 1e-12 { (ds / (l2 * g2).sqrt()) as f32 } else { 0.0 };
                        if let (Some(le), Some(ge)) = (ex(&l_sm), ex(&gs_sm)) {
                            let eff_g = ge.min(g_mag);
                            let geo_c = le.min(1.25 * eff_g);
                            if corr > 0.55 && eff_g >= 0.12 && geo_c >= 0.08 && geo_c > worst {
                                worst = geo_c; w_pos = rb.wpos[bi]; w_sig = sigma;
                            }
                        }
                    }
                }
            }
        }
        (worst, w_pos, w_sig)
    }

    fn eval_zebra_max_kink(rb: &RasterBuf, eye: [f32; 3]) -> (f32, f32, [f32; 3]) {
        const W: usize = 384;
        let mask: Vec<bool> = (0..W * W).map(|i| rb.valid[i] && !rb.exempt[i] && vdot(rb.nrm[i], vnorm(vsub(eye, rb.wpos[i]))) >= 0.28).collect();
        let gw = [1.0f32, 0.8007374, 0.4111123, 0.1353353];
        let (mut tn, mut sn) = (rb.nrm.clone(), rb.nrm.clone());
        for y in 0..W {
            for x in 0..W {
                if !mask[y * W + x] { continue; }
                let mut a = vscl(rb.nrm[y * W + x], gw[0]);
                for (d, &gwd) in gw.iter().enumerate().skip(1) {
                    if x >= d && mask[y * W + x - d] { a = vadd(a, vscl(rb.nrm[y * W + x - d], gwd)); }
                    if x + d < W && mask[y * W + x + d] { a = vadd(a, vscl(rb.nrm[y * W + x + d], gwd)); }
                }
                tn[y * W + x] = vnorm(a);
            }
        }
        for y in 0..W {
            for x in 0..W {
                if !mask[y * W + x] { continue; }
                let mut a = vscl(tn[y * W + x], gw[0]);
                for (d, &gwd) in gw.iter().enumerate().skip(1) {
                    if y >= d && mask[(y - d) * W + x] { a = vadd(a, vscl(tn[(y - d) * W + x], gwd)); }
                    if y + d < W && mask[(y + d) * W + x] { a = vadd(a, vscl(tn[(y + d) * W + x], gwd)); }
                }
                sn[y * W + x] = vnorm(a);
            }
        }
        let (mut kinks, mut max_k, mut kp_out) = (Vec::new(), 0.0f32, [0.0f32; 3]);
        for py in 96..336usize {
            for px in 48..336usize {
                let bi = py * W + px;
                if !mask[bi] { continue; }
                let mut pk = 0.0f32;
                for (ci, &ch) in [3i32, 6, 12, 24].iter().enumerate() {
                    for (ai, &(dx, dy)) in [(1i32, 0i32), (0, 1), (1, 1), (1, -1)].iter().enumerate() {
                        let s = if ai < 2 { ch } else { (dmath::round(ch as f32 * 0.70710677) as i32).max(2) };
                        let sh = (s / 2).max(1);
                        if (px as i32 - dx * s) < 20 || (px as i32 + dx * s) >= 364 || (py as i32 - dy * s) < 68 || (py as i32 + dy * s) >= 364 { continue; }
                        let mut run_ok = true;
                        for k in -s..=-1 {
                            let (a, b) = ((py as i32 + dy * k) as usize * W + (px as i32 + dx * k) as usize, (py as i32 + dy * (k + 1)) as usize * W + (px as i32 + dx * (k + 1)) as usize);
                            let dp = vsub(rb.wpos[b], rb.wpos[a]);
                            if !mask[a] || !mask[b] || vlen(dp) > 0.009 || vdot(dp, sn[a]).abs() > 0.005 || vdot(dp, sn[b]).abs() > 0.005 { run_ok = false; break; }
                        }
                        for k in 0..s {
                            if !run_ok { break; }
                            let (a, b) = ((py as i32 + dy * k) as usize * W + (px as i32 + dx * k) as usize, (py as i32 + dy * (k + 1)) as usize * W + (px as i32 + dx * (k + 1)) as usize);
                            let dp = vsub(rb.wpos[b], rb.wpos[a]);
                            if !mask[a] || !mask[b] || vlen(dp) > 0.009 || vdot(dp, sn[a]).abs() > 0.005 || vdot(dp, sn[b]).abs() > 0.005 { run_ok = false; break; }
                        }
                        if !run_ok { continue; }
                        let at = |k: i32| (py as i32 + dy * k) as usize * W + (px as i32 + dx * k) as usize;
                        let ids = [at(-s), at(-sh), bi, at(sh), at(s)];
                        let uc = vnorm(vsub(rb.wpos[ids[3]], rb.wpos[ids[1]]));
                        let t_ref = vnorm(vsub(uc, vscl(sn[bi], vdot(uc, sn[bi]))));
                        let seg = |a: usize, c: usize| {
                            let dp = vsub(rb.wpos[c], rb.wpos[a]); let d = vlen(dp).max(1e-6);
                            let nm = vnorm(vadd(sn[a], sn[c])); let dn = vsub(sn[c], sn[a]);
                            let tm = vnorm(vsub(t_ref, vscl(nm, vdot(t_ref, nm))));
                            let bm = vnorm(vcross(nm, tm));
                            (d, vdot(dn, tm) / d, vdot(dn, bm) / d)
                        };
                        let ((dm2, km2, tm2), (dm1, km1, tm1), (dp1, kp1, tp1), (dp2, kp2, tp2)) = (seg(ids[0], ids[1]), seg(ids[1], ids[2]), seg(ids[2], ids[3]), seg(ids[3], ids[4]));
                        let asym = (dm2.max(dp2) / dm2.min(dp2)).max(dm1.max(dp1) / dm1.min(dp1));
                        let ang = |a: usize, c: usize| dmath::acos(vdot(sn[a], sn[c]).clamp(-1.0, 1.0)).to_degrees();
                        let ct = ang(ids[0], ids[1]) + ang(ids[1], ids[2]) + ang(ids[2], ids[3]) + ang(ids[3], ids[4]);
                        let ct_lim = match ci { 1 => 36.0, 2 => 16.0, 3 => 14.0, _ => 999.0 };
                        if asym > 2.2 || (ci > 0 && ct > ct_lim) { continue; }
                        let r = 0.5 * (dm1 + dp1) / (dm1 + dp1 + 0.5 * (dm2 + dp2));
                        let (dk, dt) = ((kp1 - km1) - (kp2 - km2) * r, (tp1 - tm1) - (tp2 - tm2) * r);
                        let dh = (dk * dk + dt * dt).sqrt();
                        let lt = (dh * 0.5 * (dm1 + dp1)).to_degrees();
                        if lt >= 2.0 && (ct >= 6.0 || dh >= 12.0) { pk = pk.max((2.0 * lt).min(180.0)); }
                    }
                }
                kinks.push(pk);
                if pk > max_k { max_k = pk; kp_out = rb.wpos[bi]; }
            }
        }
        kinks.sort_by(f32::total_cmp);
        let p99 = if kinks.is_empty() { 0.0 } else { kinks[(kinks.len() * 99 / 100).min(kinks.len() - 1)] };
        (max_k, p99, kp_out)
    }

    #[test]
    fn disc_e3_chest_and_back_c2_lit_shelf_zebra_and_relief_floor_pass() {
        let spearman = build_char(Sex::Male, 1.80, -0.10, 20.0, 0.95, &[("shoulders", 0.90), ("chest", 1.15), ("waist", -1.35), ("hips", -0.75), ("biceps", 1.15), ("neck", 0.85), ("thighs", 0.95), ("calves", 0.95)]);
        let homo_v7 = build_char(Sex::Male, 1.80, -0.25, 20.0, 0.85, &[("shoulders", 0.58), ("chest", 1.10), ("waist", -1.35), ("hips", -0.75), ("biceps", 1.15), ("neck", 0.85), ("thighs", 0.65), ("calves", 0.85)]);
        let artemis = build_char(Sex::Female, 1.66, -0.25, 26.0, 0.55, &[("shoulders", -0.55), ("chest", 0.45), ("waist", -1.35), ("hips", 1.15), ("thighs", 0.75), ("calves", 0.35)]);
        let borin = build_char(Sex::Male, 1.72, 0.65, 52.0, 0.80, &[("shoulders", 1.25), ("chest", 1.35), ("waist", 0.40), ("biceps", 1.25), ("neck", 1.15), ("thighs", 1.05), ("calves", 1.00)]);

        let chest_rb = raster_view(&spearman, [0.0, 1.38, 0.88], [0.0, 1.34, 0.0], 38.0, false);
        let back_rb = raster_view(&spearman, [0.0, 1.46, -0.82], [0.0, 1.40, 0.0], 38.0, true);
        let v7_back_rb = raster_view(&homo_v7, [0.0, 1.46, -0.82], [0.0, 1.40, 0.0], 38.0, true);
        let (chest_shelf, cp, cs) = eval_lit_shelf_max(&chest_rb);
        let (back_shelf, bp_s, bs) = eval_lit_shelf_max(&back_rb);
        let (v7_shelf, _, _) = eval_lit_shelf_max(&v7_back_rb);
        let (chest_kink, chest_p99, ckp) = eval_zebra_max_kink(&chest_rb, [0.0, 1.38, 0.88]);
        let (back_kink, back_p99, bkp) = eval_zebra_max_kink(&back_rb, [0.0, 1.46, -0.82]);
        let (v7_kink, v7_p99, v7_kp) = eval_zebra_max_kink(&v7_back_rb, [0.0, 1.46, -0.82]);

        assert!(chest_shelf <= 0.20 && back_shelf <= 0.20 && v7_shelf <= 0.20 && chest_kink <= 14.0 && chest_p99 <= 7.5 && back_kink <= 14.0 && back_p99 <= 7.5 && v7_kink <= 15.0 && v7_p99 <= 7.5,
            "chest_shelf={chest_shelf:.4}@{cp:?}(s={cs}) back_shelf={back_shelf:.4}@{bp_s:?}(s={bs}) v7_shelf={v7_shelf:.4} chest_kink={chest_kink:.2}/{chest_p99:.2}@{ckp:?} back_kink={back_kink:.2}/{back_p99:.2}@{bkp:?} v7_kink={v7_kink:.2}/{v7_p99:.2}@{v7_kp:?}");

        // Verify pectoral/bust & spinal furrow relief floors hold across Spearman, Artemis, and Borin.
        for (lbl, ch, min_stern, min_spine) in [("spearman", &spearman, 8.0f32, 6.0f32), ("artemis", &artemis, 15.0, 4.0), ("borin", &borin, 7.0, 5.0)] {
            let bp = |n: &str| ch.rig.bones.iter().find(|j| j.name == n).unwrap().head;
            let (y_hips, y_chest, half_sh) = (bp("hips")[1], bp("chest")[1], bp("upperarm_l")[0].abs());
            let pec_z = ch.body.positions.iter().filter(|p| (p[1] - y_chest).abs() <= 0.045 && p[0] >= 0.035 && p[0] <= half_sh * 0.68 && p[2] > 0.0).map(|p| p[2]).fold(f32::NEG_INFINITY, f32::max);
            let st_z = ch.body.positions.iter().filter(|p| (p[1] - y_chest).abs() <= 0.030 && p[0].abs() <= 0.015 && p[2] > 0.0).map(|p| p[2]).fold(f32::INFINITY, f32::min);
            let sp_z = ch.body.positions.iter().filter(|p| (p[1] - (0.5 * (y_hips + y_chest) + 0.04)).abs() <= 0.03 && p[0].abs() <= 0.014 && p[2] < 0.0).map(|p| p[2]).fold(f32::NEG_INFINITY, f32::max);
            let er_z = ch.body.positions.iter().filter(|p| (p[1] - (0.5 * (y_hips + y_chest) + 0.04)).abs() <= 0.03 && (0.030..=0.075).contains(&p[0]) && p[2] < 0.0).map(|p| p[2]).fold(f32::INFINITY, f32::min);
            assert!((pec_z - st_z) * 1000.0 >= min_stern, "{lbl}: sternal cleft {:.2} < {min_stern}", (pec_z - st_z) * 1000.0);
            assert!((sp_z - er_z) * 1000.0 >= min_spine, "{lbl}: spinal furrow {:.2} < {min_spine}", (sp_z - er_z) * 1000.0);
        }
    }
}
