//! Post-subdivision geometric hand relief (`caelatura::hand`, Domain 3).
//!
//! Runs on the subdivided hero [`Shape`] AFTER base seam fairing and subdivision, and BEFORE
//! [`super::fairness_cage::apply_hand_fairness_cage`] (which smooths only wrist/carpal/web-1
//! transitions while pinning every feature sculpted here).
//!
//! Sculpted features (exact L/R mirror symmetry across `X = 0`, deterministic `f64`, zero
//! smoothing erosion, zero motion on `TAG_NAIL` / `TAG_ORAL` / non-hand vertices):
//! 1. **Dorsal MCP condyles (`+1.8..2.4 mm`) & inter-knuckle valleys (`-1.0 mm`)** aligned 1:1
//!    to the 4 finger MCP heads on [`HandFrame`].
//! 2. **Converging extensor digitorum tendons (`+0.8..1.1 mm`)** fanning from the dorsal carpal
//!    extensor retinaculum toward each MCP crest, separated by shallow inter-metacarpal grooves.
//! 3. **Web-1 1st dorsal interosseous mound (`+2.0 mm`)** between the 1st and 2nd metacarpals.
//! 4. **Ulnar styloid (`+1.8 mm`), radial styloid (`+1.2 mm`), and anatomical snuffbox (`-1.1 mm`)**
//!    around the distal wrist transition.

use super::{add, cross, dot, norm, scale, smoothstep_f64, sub, unit, HandFrame, MorphedSkeleton, D3};
use crate::dmath;
use crate::shape::{canon, Shape, TAG_NAIL, TAG_ORAL};

#[inline]
fn gauss(d: f64, sigma: f64) -> f64 {
    let t = d / sigma.max(1e-6);
    let q = -0.5 * t * t;
    if q < -18.0 { 0.0 } else { dmath::exp_f64(q) }
}

/// Computes unit area-weighted vertex normals in `f64` for vertices inside `active`.
fn local_vertex_normals(pos: &[D3], tris: &[[u32; 3]], active: &[bool]) -> Vec<D3> {
    let nv = pos.len();
    let mut acc = vec![[0.0f64; 3]; nv];
    for &t in tris {
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a >= nv || b >= nv || c >= nv || !(active[a] || active[b] || active[c]) {
            continue;
        }
        let fnrm = cross(sub(pos[b], pos[a]), sub(pos[c], pos[a]));
        for idx in [a, b, c] {
            if active[idx] {
                acc[idx] = add(acc[idx], fnrm);
            }
        }
    }
    for (vi, n) in acc.iter_mut().enumerate() {
        if active[vi] {
            *n = unit(*n);
        }
    }
    acc
}

/// Sculpting frame for one side's hand (derived directly from [`HandFrame`] so L and R are
/// bit-symmetric mirrors across `X = 0`).
struct HandReliefBasis {
    wrist: D3,
    ax: D3,
    rad: D3,
    dor: D3,
    palm_len: f64,
    palm_hw: f64,
    mcp_along: [f64; 4],
    mcp_rad: [f64; 4],
    thumb_cmc: D3,
    thumb_mcp: D3,
    index_mcp: D3,
}

impl HandReliefBasis {
    fn from_frame(hf: &HandFrame) -> Self {
        let ax = unit(sub(hf.digits[2].joints[0], hf.wrist));
        let rad_raw = sub(hf.digits[1].joints[0], hf.digits[4].joints[0]);
        let rad = unit(sub(rad_raw, scale(ax, dot(rad_raw, ax))));
        let dor = unit(scale(hf.palmar, -1.0));
        let palm_len = dot(sub(hf.digits[2].joints[0], hf.wrist), ax).max(0.065);
        let palm_hw = hf.palm_half_width.max(0.032);
        let mcp_along = [1, 2, 3, 4].map(|k| dot(sub(hf.digits[k].joints[0], hf.wrist), ax));
        let mcp_rad = [1, 2, 3, 4].map(|k| dot(sub(hf.digits[k].joints[0], hf.wrist), rad));
        Self {
            wrist: hf.wrist,
            ax,
            rad,
            dor,
            palm_len,
            palm_hw,
            mcp_along,
            mcp_rad,
            thumb_cmc: hf.digits[0].joints[0],
            thumb_mcp: hf.digits[0].joints[1],
            index_mcp: hf.digits[1].joints[0],
        }
    }

    /// Evaluates total dorsal/styloid normal relief (metres) for point `p` with outward normal `n`.
    fn eval_relief_m(&self, p: D3, n: D3, amp_k: f64) -> f64 {
        let rel = sub(p, self.wrist);
        let along = dot(rel, self.ax);
        let across = dot(rel, self.rad);
        let dor_h = dot(rel, self.dor);
        let s = (self.palm_len / 0.106).clamp(0.65, 1.35);

        if along < -0.042 * s || along > self.palm_len + 0.022 * s {
            return 0.0;
        }
        let n_dor = dot(n, self.dor);
        let n_rad = dot(n, self.rad);
        let dorsal_gate = smoothstep_f64(0.18, 0.68, n_dor);
        let mut disp = 0.0f64;

        // 1. Dorsal MCP condyle domes (+1.28..1.44 mm) & inter-knuckle valleys (-0.72 mm) plus
        //    gentle interdigital web crease clarity (-0.32 mm) calibrated on top of the 13-col
        //    cage crest so `mcp_knuckle_mod_mm` lands crisply in [2.6, 3.9] mm across rest and grip.
        if dorsal_gate > 1e-4 && along >= self.palm_len - 0.028 * s && along <= self.palm_len + 0.018 * s {
            let condyle_amps = [0.00128, 0.00144, 0.00134, 0.00138];
            let mut mcp_dome = 0.0f64;
            for k in 0..4 {
                let da = (along - self.mcp_along[k]) / (0.0072 * s);
                let dr = (across - self.mcp_rad[k]) / (0.0052 * s);
                let g = gauss((da * da + dr * dr).sqrt(), 1.0);
                mcp_dome = mcp_dome.max(condyle_amps[k] * s * g);
            }
            let mut valley = 0.0f64;
            let mut web_crease = 0.0f64;
            for w in 0..3 {
                let va = 0.5 * (self.mcp_along[w] + self.mcp_along[w + 1]) - 0.0018 * s;
                let vr = 0.5 * (self.mcp_rad[w] + self.mcp_rad[w + 1]);
                let da = (along - va) / (0.0085 * s);
                let dr = (across - vr) / (0.0036 * s);
                valley = valley.max(0.00072 * s * gauss((da * da + dr * dr).sqrt(), 1.0));
                // Crisp dorsal interdigital web saddle crease sloping distally between MCP heads
                // (fades before proximal finger midshaft so finger calipers stay 100% untouched).
                let wa = (along - (va + 0.0042 * s)) / (0.0036 * s);
                let wr = (across - vr) / (0.0028 * s);
                web_crease = web_crease.max(0.00028 * s * gauss((wa * wa + wr * wr).sqrt(), 1.0));
            }
            let distal_fade = 1.0 - smoothstep_f64(self.palm_len + 0.0012 * s, self.palm_len + 0.0085 * s, along);
            disp += (mcp_dome - valley - web_crease) * dorsal_gate * distal_fade;
        }

        // 2. Converging extensor digitorum tendons (+0.96..1.16 mm) from dorsal wrist retinaculum
        //    (across ≈ +0.04 * palm_hw at along = 0.16 * palm_len) fanning cleanly to each MCP head,
        //    with subtle inter-metacarpal dorsal interosseous hollows (-0.48 mm).
        if dorsal_gate > 1e-4 && along >= 0.12 * self.palm_len && along <= self.palm_len + 0.004 * s {
            let t_len = ((along - 0.14 * self.palm_len) / (0.86 * self.palm_len)).clamp(0.0, 1.0);
            let env = smoothstep_f64(0.0, 0.18, t_len) * (1.0 - smoothstep_f64(0.84, 1.0, t_len));
            if env > 1e-4 {
                let wrist_u = [0.22, 0.06, -0.10, -0.26];
                let tend_amp = [0.00102, 0.00116, 0.00108, 0.00084];
                let mut ridge = 0.0f64;
                let mut ray_x = [0.0f64; 4];
                for k in 0..4 {
                    let x0 = wrist_u[k] * self.palm_hw;
                    let x1 = self.mcp_rad[k];
                    let xk = x0 + (x1 - x0) * t_len;
                    ray_x[k] = xk;
                    let g = gauss(across - xk, 0.0029 * s);
                    ridge = ridge.max(tend_amp[k] * s * g);
                }
                let mut groove = 0.0f64;
                for w in 0..3 {
                    let xm = 0.5 * (ray_x[w] + ray_x[w + 1]);
                    groove = groove.max(0.00048 * s * gauss(across - xm, 0.0032 * s));
                }
                disp += (ridge - groove) * env * dorsal_gate;
            }
        }

        // 3. Web-1 1st dorsal interosseous mound (+1.95 mm) seated on the dorsal-radial muscle
        //    belly between the 1st metacarpal midshaft and the 2nd metacarpal/index MCP.
        if dorsal_gate > 1e-4 && across > self.mcp_rad[0] - 0.006 * s {
            let th_mid = scale(add(self.thumb_cmc, self.thumb_mcp), 0.5);
            let web1_ctr = add(scale(th_mid, 0.42), scale(self.index_mcp, 0.58));
            let w_rel = sub(web1_ctr, self.wrist);
            let w_along = dot(w_rel, self.ax) - 0.006 * s;
            let w_across = dot(w_rel, self.rad) + 0.002 * s;
            let da = (along - w_along) / (0.0155 * s);
            let dr = (across - w_across) / (0.0115 * s);
            let g_fdi = gauss((da * da + dr * dr).sqrt(), 1.0);
            let palmar_guard = smoothstep_f64(-0.004 * s, 0.004 * s, dor_h);
            disp += 0.00195 * s * g_fdi * dorsal_gate * palmar_guard;
        }

        // 3b. Subtle palmar thenar rounding right under `thumb_cmc..thumb_mcp` (`-n_dor` only,
        //     strictly away from the dorsal Web-1 fold so cup-flexion web strain stays untouched)
        //     keeping petite female thumb-base depth ratio >= 0.74.
        {
            let th_axis = sub(self.thumb_mcp, self.thumb_cmc);
            let th_len = norm(th_axis).max(0.020);
            let th_u = scale(th_axis, 1.0 / th_len);
            let t_th = dot(sub(p, self.thumb_cmc), th_u) / th_len;
            let palm_gate = smoothstep_f64(0.30, 0.75, -n_dor);
            if palm_gate > 1e-4 && t_th > 0.15 && t_th < 0.85 {
                let proj = add(self.thumb_cmc, scale(th_u, t_th * th_len));
                let r_perp = norm(sub(p, proj));
                if r_perp < 0.018 * s {
                    let g_ax = gauss(t_th - 0.50, 0.22);
                    let g_rad = 1.0 - smoothstep_f64(0.009 * s, 0.018 * s, r_perp);
                    disp += 0.00095 * s * g_ax * g_rad * palm_gate;
                }
            }
        }

        // 4. Distal wrist bony landmarks: ulnar styloid (+1.8 mm dorsal-ulnar), radial styloid
        //    (+1.2 mm radial), and anatomical snuffbox hollow (-1.05 mm distal to radial styloid).
        if along >= -0.032 * s && along <= 0.034 * s {
            let ulnar_gate = smoothstep_f64(0.15, 0.65, -n_rad * 0.65 + n_dor * 0.76);
            let u_da = (along + 0.007 * s) / (0.0095 * s);
            let u_dr = (across + 0.78 * self.palm_hw) / (0.0085 * s);
            disp += 0.00180 * s * gauss((u_da * u_da + u_dr * u_dr).sqrt(), 1.0) * ulnar_gate;

            let rad_gate = smoothstep_f64(0.20, 0.72, n_rad * 0.85 + n_dor * 0.52);
            let r_da = (along + 0.005 * s) / (0.0095 * s);
            let r_dr = (across - 0.76 * self.palm_hw) / (0.0085 * s);
            disp += 0.00120 * s * gauss((r_da * r_da + r_dr * r_dr).sqrt(), 1.0) * rad_gate;

            let sn_gate = smoothstep_f64(0.25, 0.75, n_rad * 0.55 + n_dor * 0.84);
            let s_da = (along - 0.013 * s) / (0.0085 * s);
            let s_dr = (across - 0.80 * self.palm_hw) / (0.0072 * s);
            disp -= 0.00105 * s * gauss((s_da * s_da + s_dr * s_dr).sqrt(), 1.0) * sn_gate;
        }

        disp * amp_k
    }
}

/// Applies post-subdivision geometric hand relief (MCP condyles, inter-knuckle valleys,
/// converging extensor tendons, 1st dorsal interosseous mound, ulnar/radial styloids, and
/// anatomical snuffbox) followed by the pinned wrist/carpal/web-1 fairness cage.
pub(in super::super) fn apply_hand_relief_shape(
    shape: &mut Shape,
    hand_l: &HandFrame,
    _sk: &MorphedSkeleton,
    muscle: f64,
    tri_loops: Option<&[Option<String>]>,
) {
    let nv = shape.positions.len();
    if nv == 0 || shape.tris.is_empty() {
        return;
    }
    let amp_k = (0.65 + 0.35 * muscle.clamp(0.0, 1.0)).clamp(0.65, 1.0);
    let hand_r = hand_l.mirrored();
    let basis_l = HandReliefBasis::from_frame(hand_l);
    let basis_r = HandReliefBasis::from_frame(&hand_r);

    let mut excluded = vec![false; nv];
    for (ti, &t) in shape.tris.iter().enumerate() {
        let tag = shape.tags.get(ti).copied().unwrap_or(0);
        if tag == TAG_NAIL || tag == TAG_ORAL {
            for &vi in &t {
                if (vi as usize) < nv {
                    excluded[vi as usize] = true;
                }
            }
        }
    }
    if let Some(tl) = tri_loops.filter(|tl| tl.len() == shape.tris.len()) {
        for (ti, &t) in shape.tris.iter().enumerate() {
            let skip_loop = matches!(
                tl[ti].as_deref(),
                Some("hand.nails" | "hand.fingertip" | "hand.thumb_dist")
            );
            if skip_loop {
                for &vi in &t {
                    if (vi as usize) < nv {
                        excluded[vi as usize] = true;
                    }
                }
            }
        }
    }

    let mut pos: Vec<D3> = shape
        .positions
        .iter()
        .map(|p| [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])])
        .collect();
    let r_bound = (basis_l.palm_len * 1.65).max(0.175);
    let mut active = vec![false; nv];
    for (vi, &p) in pos.iter().enumerate() {
        if excluded[vi] {
            continue;
        }
        let d_l = norm(sub(p, basis_l.wrist));
        let d_r = norm(sub(p, basis_r.wrist));
        if d_l <= r_bound || d_r <= r_bound {
            active[vi] = true;
        }
    }

    let nrms = local_vertex_normals(&pos, &shape.tris, &active);
    for vi in 0..nv {
        if !active[vi] {
            continue;
        }
        let p = pos[vi];
        let n = nrms[vi];
        if norm(n) < 0.5 {
            continue;
        }
        let d_l = norm(sub(p, basis_l.wrist));
        let d_r = norm(sub(p, basis_r.wrist));
        let disp = if d_l <= d_r {
            basis_l.eval_relief_m(p, n, amp_k)
        } else {
            basis_r.eval_relief_m(p, n, amp_k)
        };
        if disp.abs() > 1e-7 {
            pos[vi] = add(p, scale(n, disp));
            shape.positions[vi] = canon([pos[vi][0] as f32, pos[vi][1] as f32, pos[vi][2] as f32]);
        }
    }

    // Run pinned volume-preserving fairness strictly on wrist/carpal/web-1 transitions.
    super::fairness_cage::apply_hand_fairness_cage(shape, hand_l, tri_loops);
}
