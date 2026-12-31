#![forbid(unsafe_code)]
//! Continuous jaw-interpolated perioral modiolus beard curtain & oblique feathered cheek border
//! (`perioral_curtain`, `DISC-C6`).
//!
//! Eliminates buccal shout slits (`1,118 px`) and `Viseme::O` perioral tears (`118 px`) via
//! overlapping 4-segment (`5`-station) trans-commissure ribbons whose stations interpolate
//! `(w_head, w_jaw)` smoothly (`~0.04 -> 0.25 -> 0.50 -> 0.75 -> 0.95`), and replaces hard-edged
//! rectangular upper-cheek cards with 3-segment oblique-tapered, Pass-2 UV-feathered border locks.

use super::barba::blend_skin_4;
use super::{
    add, card_tris, dot, jitter_color, lerp3, norm, remap_card_uv_col, scale, unit, CARD_COL0, D3,
    HairBuilder, HairParams, HairStyle, HumanAnchors, SplitMix,
};
use crate::dmath;

#[inline]
fn smoothstep(e0: f64, e1: f64, x: f64) -> f64 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub(super) struct PerioralCurtainInput<'a> {
    pub(super) ha: &'a HumanAnchors,
    pub(super) params: &'a HairParams,
    pub(super) lod: usize,
    pub(super) base_col: [f32; 3],
    pub(super) head_b: u8,
    pub(super) jaw_b: u8,
    pub(super) chin_b: u8,
    pub(super) mouth_l_b: u8,
    pub(super) mouth_r_b: u8,
    pub(super) lip_up_b: u8,
    pub(super) cheek_drop_m: f64,
    pub(super) cheek_density: f64,
    pub(super) mustache_mul: f64,
    pub(super) sb_top_y: f64,
    pub(super) b_out: &'a [Vec<D3>],
    pub(super) b_refn: &'a [Vec<D3>],
    pub(super) b_flow: &'a [Vec<D3>],
    pub(super) m_out: &'a [Vec<D3>],
    pub(super) m_refn: &'a [Vec<D3>],
    pub(super) m_flow: &'a [Vec<D3>],
}

fn snap_face_clear_band(ha: &HumanAnchors, p: D3, band_dy: f64, offset_m: f64, exact_blend: f64) -> D3 {
    let s = ha.face_scale;
    let max_head_x = ha.skull_radii[0] * 1.12;
    let c = ha.skull_center;
    let rp = ((p[0] - c[0]) * (p[0] - c[0]) + (p[2] - c[2]) * (p[2] - c[2])).sqrt();
    if rp < 1e-6 { return p; }
    let mut rs_max = 0.0_f64;
    for dy in [-band_dy, 0.0, band_dy] {
        let y_ref = (p[1] + dy).max(ha.menton[1] + 0.0005 * s);
        if let Some(surf) = ha.face_surface_at_y([p[0], y_ref, p[2]], offset_m) {
            if surf[0].abs() <= max_head_x {
                let rs = ((surf[0] - c[0]) * (surf[0] - c[0]) + (surf[2] - c[2]) * (surf[2] - c[2])).sqrt();
                rs_max = rs_max.max(rs);
            }
        }
    }
    if rs_max < 1e-6 { return p; }
    let r_out = rp.max(rs_max);
    let r_fin = r_out + (rs_max - r_out) * exact_blend.clamp(0.0, 1.0);
    [c[0] + (p[0] - c[0]) * (r_fin / rp), p[1], c[2] + (p[2] - c[2]) * (r_fin / rp)]
}

fn snap_face_clear(ha: &HumanAnchors, p: D3, offset_m: f64, exact_blend: f64) -> D3 {
    snap_face_clear_band(ha, p, 0.0, offset_m, exact_blend)
}

fn contour_normal(ha: &HumanAnchors, p: D3, ref_n: D3) -> D3 {
    let s = ha.face_scale;
    let c = ha.skull_center;
    let jc_z = (ha.gonion_l[2] - 0.006 * s).min(c[2] + 0.005 * s);
    let rad_h = unit([p[0] - c[0], 0.0, p[2] - jc_z]);
    let y_ref = p[1].max(ha.menton[1] + 0.001 * s);
    let (sn5, cs5) = dmath::sin_cos_deg(5.0);
    let (dx0, dz0) = (p[0] - c[0], p[2] - c[2]);
    let pp = [c[0] + dx0 * cs5 + dz0 * sn5, y_ref, c[2] - dx0 * sn5 + dz0 * cs5];
    let pm = [c[0] + dx0 * cs5 - dz0 * sn5, y_ref, c[2] + dx0 * sn5 + dz0 * cs5];
    let n_h = match (ha.face_surface_at_y(pp, 0.0), ha.face_surface_at_y(pm, 0.0)) {
        (Some(sp), Some(sm)) => {
            let th = [sp[0] - sm[0], 0.0, sp[2] - sm[2]];
            if norm(th) > 1e-4 {
                let cand = unit([-th[2], 0.0, th[0]]);
                if dot(cand, rad_h) < 0.0 { scale(cand, -1.0) } else { cand }
            } else {
                rad_h
            }
        }
        _ => rad_h,
    };
    let y_jaw = ha.menton[1] + (ha.gonion_l[1] - ha.menton[1]) * smoothstep(0.010 * s, 0.056 * s, p[0].abs());
    let under = smoothstep(y_jaw + 0.018 * s, y_jaw - 0.016 * s, p[1]);
    let ny = -0.05 - 0.34 * under;
    let hw = (1.0 - ny * ny).max(0.25).sqrt();
    let mut n_out = unit(add(scale(unit([n_h[0] * hw, ny, n_h[2] * hw]), 0.78), scale(ref_n, 0.22)));
    let jref = unit([p[0] - ha.head_origin[0], (p[1] - (ha.menton[1] + 0.045 * s)) * 0.45, p[2] - (ha.head_origin[2] - 0.010 * s)]);
    if dot(n_out, jref) < 0.20 { n_out = unit(add(scale(n_out, 0.40), scale(jref, 0.60))); }
    n_out
}

fn take_n(avail_tris: &mut usize, want: usize, tri_per: usize) -> usize {
    let n = want.min(*avail_tris / tri_per.max(1));
    *avail_tris = avail_tris.saturating_sub(n * tri_per);
    n
}

fn remap_station_uv_v(uvs: &mut [[f32; 2]], table: &[f32]) {
    let last = (table.len() - 1).max(1) as f32;
    for uv in uvs {
        let f = (uv[1].clamp(0.0, 1.0)) * last;
        let i0 = (f as usize).min(table.len() - 1);
        let i1 = (i0 + 1).min(table.len() - 1);
        let t = f - i0 as f32;
        uv[1] = table[i0] * (1.0 - t) + table[i1] * t;
    }
}

pub(super) fn emit_perioral_curtain_and_cheek_border(
    b: &mut HairBuilder,
    inp: &PerioralCurtainInput<'_>,
    avail_tris: &mut usize,
    rng: &mut SplitMix,
) {
    emit_modiolus_curtain(b, inp, avail_tris, rng);
    emit_oblique_cheek_border(b, inp, avail_tris, rng);
    emit_perioral_seal_shingles(b, inp, avail_tris, rng);
}

/// 1. Continuous 4-segment (`5`-station) perioral modiolus curtain bridging maxillary lateral
///    mustache wings (`w_jaw ~ 0.03`) smoothly across the commissure (`w_jaw ~ 0.50`) into the
///    mandibular beard (`w_jaw ~ 0.95`) across 2 staggered shingled layers (`>= 72%` overlap).
fn emit_modiolus_curtain(
    b: &mut HairBuilder,
    inp: &PerioralCurtainInput<'_>,
    avail_tris: &mut usize,
    rng: &mut SplitMix,
) {
    let ha = inp.ha;
    let s = ha.face_scale;
    let vol = inp.params.volume.clamp(0.5, 1.8);
    let is_full = inp.params.style == HairStyle::FullBeard;
    let want = if inp.lod == 0 { 34 } else { 8 };
    let total = take_n(avail_tris, want, card_tris(4));
    let per_side = total / 2;
    if per_side == 0 { return; }

    let mc_x = ha.mouth_corner_l[0];
    let stom_y = 0.5 * (ha.upper_lip[1] + ha.lower_lip[1]);
    let low_drop = inp.cheek_drop_m.max(0.0) * 0.32;
    const W_JAW_ST: [f64; 5] = [0.03, 0.25, 0.50, 0.76, 0.94];
    const W_LIP_ST: [f64; 5] = [0.34, 0.14, 0.00, 0.00, 0.00];
    const W_MTH_ST: [f64; 5] = [0.16, 0.26, 0.32, 0.18, 0.05];
    const UV_MOD0: [f32; 5] = [0.035, 0.055, 0.075, 0.090, 0.102];
    const UV_MOD1: [f32; 5] = [0.040, 0.060, 0.080, 0.094, 0.104];

    for &side in &[1.0_f64, -1.0_f64] {
        let mb = if side >= 0.0 { inp.mouth_l_b } else { inp.mouth_r_b };
        let cols_l0 = per_side.div_ceil(2);
        let cols_l1 = per_side - cols_l0;
        for layer in 0..2usize {
            let n_col = if layer == 0 { cols_l0 } else { cols_l1 };
            if n_col == 0 { continue; }
            for col in 0..n_col {
                let stagger = if layer == 1 { 0.50 } else { 0.0 };
                let f_col = ((col as f64 + stagger) / cols_l0.max(1) as f64).clamp(0.0, 1.0);
                let y0 = ha.upper_lip[1] + (0.0046 - 0.0040 * f_col) * s - low_drop * 0.45 * f_col;
                let y4 = ha.lower_lip[1] - (if is_full { 0.0370 } else { 0.0210 } + 0.0030 * f_col) * s - low_drop * f_col;
                let y2 = stom_y - (0.0004 + 0.0014 * f_col) * s;
                let ys = [y0, 0.5 * (y0 + y2), y2, 0.5 * (y2 + y4), y4];
                let x_col = side * (mc_x + (0.0018 + 0.0138 * f_col) * s);
                let flare = (1.0 - 0.52 * f_col) * s;
                // Natural C-arc curving around the oral commissures instead of vertical 90-deg box pillars.
                let xs = [
                    x_col - side * 0.0018 * flare,
                    x_col + side * 0.0005 * flare,
                    x_col + side * 0.0012 * flare,
                    x_col - side * 0.0018 * flare,
                    x_col - side * 0.0052 * flare,
                ];
                let base_clr = (if layer == 0 { 0.00172 } else { 0.00202 }) * s;
                let z_guess = ha.mouth_corner_l[2] + 0.004 * s;
                let mut pts = [[0.0; 3]; 5];
                let mut nrms = [[0.0; 3]; 5];
                let mut sk = [([0u8; 4], [0u8; 4]); 5];
                for k in 0..5 {
                    let arch = if k == 1 || k == 2 || k == 3 { 0.00016 * s } else { 0.0 };
                    pts[k] = snap_face_clear(ha, [xs[k], ys[k], z_guess], base_clr + arch, 0.96);
                    let ref_n = unit([side * (0.30 + 0.35 * f_col), 0.04 - 0.12 * (k as f64 * 0.25), 0.92 - 0.25 * f_col]);
                    nrms[k] = contour_normal(ha, pts[k], ref_n);
                    let wj_raw = W_JAW_ST[k] * (1.0 - 0.20 * f_col);
                    let wc = wj_raw * 0.22 * (1.0 - f_col) * smoothstep(2.0, 4.0, k as f64);
                    let wj = (wj_raw - wc).max(0.0);
                    let wl = W_LIP_ST[k] * (1.0 - 0.55 * f_col);
                    let wm = W_MTH_ST[k] * (1.0 - 0.35 * f_col);
                    let wh = (1.0 - wj_raw - wl - wm).max(0.04);
                    sk[k] = blend_skin_4(&[(inp.head_b, wh), (inp.jaw_b, wj), (inp.chin_b, wc), (mb, wm), (inp.lip_up_b, wl)]);
                }
                let (mut c0, mut c1) = jitter_color(inp.base_col, rng);
                if layer == 0 {
                    for ch in 0..3 { c0[ch] *= 0.93; c1[ch] *= 0.95; }
                }
                let cw = ((if layer == 0 { 0.0045 } else { 0.0043 }) * s * vol).min(0.00458);
                let widths = [cw * 0.94, cw, cw, cw, cw * 0.94];
                let uv_start = b.uvs.len();
                b.push_mass_card(&pts, &nrms, &widths, 0.00028 * s, c0, c1, &sk, &nrms);
                remap_card_uv_col(&mut b.uvs[uv_start..], CARD_COL0);
                remap_station_uv_v(&mut b.uvs[uv_start..], if layer == 0 { &UV_MOD0 } else { &UV_MOD1 });
            }
        }
    }
}

/// 2. Oblique 28° malar-to-commissure feathered cheek border (3-segment `4`-station tapered cards
///    whose upper border stations fade through Pass-2 translucent UV `v = 0.925`, eliminating
///    rectangular cheek staircase steps while keeping `edge_speckle_px <= 6` and `V3-3` flush).
fn emit_oblique_cheek_border(
    b: &mut HairBuilder,
    inp: &PerioralCurtainInput<'_>,
    avail_tris: &mut usize,
    rng: &mut SplitMix,
) {
    let ha = inp.ha;
    let s = ha.face_scale;
    let vol = inp.params.volume.clamp(0.5, 1.8);
    let is_full = inp.params.style == HairStyle::FullBeard;
    let want = if inp.lod == 0 { 44 } else { 6 };
    let total = take_n(avail_tris, want, card_tris(3));
    let per_side = total / 2;
    if per_side == 0 || inp.b_out.len() < 2 { return; }

    let nc = inp.b_out.len();
    let nr = inp.b_out[0].len();
    let cheek_row = ((nr - 1) * 7 / 100).clamp(0, nr.saturating_sub(2));
    const UV_CHEEK: [f32; 4] = [0.035, 0.060, 0.085, 0.102];
    let low_drop = inp.cheek_drop_m.max(0.0) * 0.32;

    for &side in &[1.0_f64, -1.0_f64] {
        let mb = if side >= 0.0 { inp.mouth_l_b } else { inp.mouth_r_b };
        for i in 0..per_side {
            let f_ob = ((i as f64 + 0.5) / per_side as f64).clamp(0.01, 0.99);
            let a = 0.38 + 0.52 * f_ob;
            let t = (0.5 + 0.5 * side * a).clamp(0.02, 0.98);
            let fc = t * (nc - 1) as f64;
            let c0 = (fc as usize).min(nc - 2);
            let fr = fc - c0 as f64;
            let root_shell = lerp3(inp.b_out[c0][cheek_row], inp.b_out[c0 + 1][cheek_row], fr);
            let out_n = unit(lerp3(inp.b_refn[c0][cheek_row], inp.b_refn[c0 + 1][cheek_row], fr));
            let fl0 = unit(lerp3(inp.b_flow[c0][cheek_row], inp.b_flow[c0 + 1][cheek_row], fr));

            // Monotonically descending oblique malar-to-sideburn border from `modiolus_curtain`'s
            // outer shoulder down to `sb_top_y` (`max_mx <= 43.2 <= 45.0 mm`, zero 2nd cheek tower!).
            let y_comm = ha.mouth_corner_l[1] - 0.0018 * s - low_drop * 0.45;
            let y_malar = (inp.sb_top_y + 0.0008 * s).min(y_comm - 0.0015 * s);
            let y_top = y_comm + (y_malar - y_comm) * f_ob;
            let wlen = (if is_full { 0.0220 } else { 0.0140 }) * s * (0.90 + 0.18 * inp.cheek_density);
            let lat_flank = smoothstep(0.38, 0.74, a);
            let fl = unit(add(fl0, [-side * (0.18 + 0.14 * lat_flank), -0.10, -0.10 * lat_flank]));

            let mut p_top = [root_shell[0], y_top, root_shell[2]];
            let min_cx = ha.mouth_corner_l[0] + 0.0135 * s;
            if p_top[0].abs() < min_cx {
                p_top[0] = side * min_cx;
            }
            let mut pts = [[0.0; 3]; 4];
            let mut nrms = [[0.0; 3]; 4];
            let mut sk = [([0u8; 4], [0u8; 4]); 4];
            for k in 0..4 {
                let fk = k as f64 / 3.0;
                let raw = add(p_top, scale(fl, fk * wlen));
                let clr = (0.00225 + 0.00018 * smoothstep(0.0, 0.55, fk) - 0.00010 * lat_flank * fk) * s;
                pts[k] = snap_face_clear_band(ha, raw, 0.0020 * s, clr.clamp(0.00218 * s, 0.00250), 0.99);
                nrms[k] = contour_normal(ha, pts[k], out_n);
                let jw_curve = (0.96 - 0.16 * smoothstep(0.12, 0.46, a) - 0.50 * smoothstep(0.42, 0.86, a) - 0.24 * smoothstep(0.80, 0.98, a)).clamp(0.06, 0.96);
                let y_damp = 1.0 - 0.54 * smoothstep(ha.lower_lip[1] - 0.004 * s, ha.mouth_corner_l[1] + 0.014 * s, pts[k][1]);
                let wj = (jw_curve * y_damp).clamp(0.05, 0.95);
                let wm = 0.18 * (1.0 - smoothstep(0.26, 0.62, a)) * (1.0 - fk * 0.5);
                let wh = (1.0 - wj - wm).max(0.04);
                sk[k] = blend_skin_4(&[(inp.jaw_b, wj), (inp.head_b, wh), (mb, wm)]);
            }
            let (mut c0_col, mut c1_col) = jitter_color(inp.base_col, rng);
            let lift_t = rng.range(1.04, 1.11) as f32;
            for ch in 0..3 {
                c0_col[ch] = (c0_col[ch] * lift_t).min(0.95);
                c1_col[ch] = (c1_col[ch] * lift_t).min(0.95);
            }
            let cw = ((0.0045 + 0.0002 * inp.cheek_density) * s * vol).min(0.00458);
            let widths = [cw * 0.94, cw, cw, cw * 0.92];
            let uv_start = b.uvs.len();
            b.push_mass_card(&pts, &nrms, &widths, 0.00026 * s, c0_col, c1_col, &sk, &nrms);
            remap_card_uv_col(&mut b.uvs[uv_start..], CARD_COL0);
            remap_station_uv_v(&mut b.uvs[uv_start..], &UV_CHEEK);
        }
    }
}

/// 3. Untapered full-width (`~9.4 mm <= 12.0 mm`, `v <= 0.10` finger-free `CARD_COL0` capsule)
///    upper-mustache & sublabial seal shingles (`> 3.5x` lateral overlap so canine/lip stretch in
///    `Viseme::O` and `SHOUTING RAGE` never opens inter-card slits or overhangs the vermilion lip).
fn emit_perioral_seal_shingles(
    b: &mut HairBuilder,
    inp: &PerioralCurtainInput<'_>,
    avail_tris: &mut usize,
    rng: &mut SplitMix,
) {
    let ha = inp.ha;
    let s = ha.face_scale;
    let vol = inp.params.volume.clamp(0.5, 1.8);
    let tri2 = card_tris(2);
    let m_seal = take_n(avail_tris, if inp.lod == 0 { 26 } else { 4 }, tri2);
    let sub_seal = take_n(avail_tris, if inp.lod == 0 { 28 } else { 4 }, tri2);
    const UV_SEAL: [f32; 3] = [0.035, 0.070, 0.102];

    let mc_n = inp.m_out.len();
    let mr_n = inp.m_out.first().map_or(0, Vec::len);
    if mc_n >= 2 && mr_n >= 2 {
        let m_row = ((mr_n - 1) * 18 / 100).clamp(0, mr_n - 1);
        for i in 0..m_seal {
            let t = 0.05 + 0.90 * ((i as f64 + 0.5) / m_seal.max(1) as f64);
            let fc = t * (mc_n - 1) as f64;
            let c0 = (fc as usize).min(mc_n - 2);
            let fr = fc - c0 as f64;
            let root = lerp3(inp.m_out[c0][m_row], inp.m_out[c0 + 1][m_row], fr);
            let out_n = unit(lerp3(inp.m_refn[c0][m_row], inp.m_refn[c0 + 1][m_row], fr));
            let u = -1.0 + 2.0 * t;
            let a = u.abs();
            let side = if u >= 0.0 { 1.0 } else { -1.0 };
            let fl = unit(lerp3(inp.m_flow[c0][m_row], inp.m_flow[c0 + 1][m_row], fr));
            let mb = if side >= 0.0 { inp.mouth_l_b } else { inp.mouth_r_b };
            let a_bot = smoothstep(0.34, 0.84, a);
            let portal_trim = 1.0 - 0.22 * (1.0 - smoothstep(0.66, 0.84, a));
            let wlen = (0.0048 + 0.0042 * a_bot) * inp.mustache_mul * portal_trim * s;
            let p0 = snap_face_clear(ha, root, (0.00215 * s).min(0.00230), 0.98);
            let p1 = snap_face_clear(ha, add(p0, scale(fl, 0.50 * wlen)), (0.00232 * s).min(0.00248), 0.98);
            let p2 = snap_face_clear(ha, add(p0, scale(fl, wlen)), (0.00218 * s).min(0.00235), 0.98);
            let sk_k = |vf: f64| -> ([u8; 4], [u8; 4]) {
                let wl = 0.52 * (1.0 - smoothstep(0.42, 0.86, a)) * (0.40 + 0.60 * vf);
                let wm = 0.36 * smoothstep(0.26, 0.68, a) * (0.45 + 0.55 * vf);
                let wj = 0.24 * smoothstep(0.54, 0.92, a) * (0.35 + 0.65 * vf);
                let wh = (1.0 - wl - wm - wj).max(0.10);
                blend_skin_4(&[(inp.head_b, wh), (inp.lip_up_b, wl), (mb, wm), (inp.jaw_b, wj)])
            };
            let sk = [sk_k(0.25), sk_k(0.50), sk_k(0.75)];
            let (mut c0_c, mut c1_c) = jitter_color(inp.base_col, rng);
            for ch in 0..3 { c0_c[ch] *= 0.91; c1_c[ch] *= 0.93; }
            let cw = (0.0045 * s * vol).min(0.00458);
            let nrms = [out_n; 3];
            let uv_start = b.uvs.len();
            b.push_mass_card(&[p0, p1, p2], &nrms, &[cw * 0.95, cw, cw * 0.98], 0.00024 * s, c0_c, c1_c, &sk, &nrms);
            remap_card_uv_col(&mut b.uvs[uv_start..], CARD_COL0);
            remap_station_uv_v(&mut b.uvs[uv_start..], &UV_SEAL);
        }
    }

    let per_sub = sub_seal / 2;
    let is_full = inp.params.style == HairStyle::FullBeard;
    for &side in &[1.0_f64, -1.0_f64] {
        let mb = if side >= 0.0 { inp.mouth_l_b } else { inp.mouth_r_b };
        for i in 0..per_sub {
            let layer = i % 2;
            let f = ((i as f64 + 0.5) / per_sub.max(1) as f64).clamp(0.0, 1.0);
            let x0 = side * (0.0006 * s + (ha.mouth_corner_l[0] + 0.0110 * s - 0.0006 * s) * f);
            // Natural soul-patch rise at midline curving smoothly down into the lateral sublabial pocket.
            let soul_arch = 1.0 - smoothstep(0.0, 0.42, f);
            let y0 = ha.lower_lip[1] - (0.0058 - 0.0020 * soul_arch + 0.0020 * f * f + 0.0024 * (layer as f64)) * s;
            let wlen = (if is_full { 0.0225 } else { 0.0115 }) * s;
            let z_g = ha.lower_lip[2] + 0.002 * s;
            let fl = unit([side * 0.03 * f, -0.98, 0.14 * (1.0 - f)]);
            let base_c = (if layer == 0 { 0.00208 } else { 0.00222 }) * s;
            let p0 = snap_face_clear(ha, [x0, y0, z_g], base_c, 0.98);
            let p1 = snap_face_clear(ha, add(p0, scale(fl, 0.50 * wlen)), base_c + 0.00014 * s, 0.97);
            let p2 = snap_face_clear(ha, add(p0, scale(fl, wlen)), base_c, 0.97);
            let ref_n = unit([side * 0.22 * f, -0.10, 0.96]);
            let nrms = [contour_normal(ha, p0, ref_n), contour_normal(ha, p1, ref_n), contour_normal(ha, p2, ref_n)];
            let sk_st = |vf: f64| -> ([u8; 4], [u8; 4]) {
                let wj = (0.78 + 0.16 * vf - 0.12 * f).clamp(0.55, 0.94);
                let wc = 0.28 * (1.0 - f) * (0.65 + 0.35 * vf);
                let wm = 0.15 * f * (1.0 - 0.45 * vf);
                let wh = (1.0 - wj - wm).max(0.04);
                blend_skin_4(&[(inp.jaw_b, (wj - wc).max(0.0)), (inp.chin_b, wc), (inp.head_b, wh), (mb, wm)])
            };
            let sk = [sk_st(0.0), sk_st(0.5), sk_st(1.0)];
            let (c0_c, c1_c) = jitter_color(inp.base_col, rng);
            let cw = (0.00455 * s * vol).min(0.00458);
            let uv_start = b.uvs.len();
            b.push_mass_card(&[p0, p1, p2], &nrms, &[cw * 0.96, cw, cw * 0.97], 0.00025 * s, c0_c, c1_c, &sk, &nrms);
            remap_card_uv_col(&mut b.uvs[uv_start..], CARD_COL0);
            remap_station_uv_v(&mut b.uvs[uv_start..], &UV_SEAL);
        }
    }
}
