#![forbid(unsafe_code)]
//! Intra-Oral Dental Arches, Tucked Gingiva, Tongue & Depth-Graduated Pharynx (`caput::oral_cavity`, `DISC-B7`).
//!
//! - **Zero Floating Lingual Gum Triangles:** Welds and tucks the palatal/lingual gingival closure
//!   strictly behind and cervical to the dental necks (`z <= z_lingual_neck - 0.85 mm` on upper
//!   maxillary arch), never hanging down into interdental embrasures behind upper lateral incisors or canines.
//! - **Sculpted Non-Chiclet Crowns:** Carves `~0.40 mm` interproximal contact embrasure grooves
//!   paired with a natural warm-cervical-dentin to pearl-enamel to translucent-incisal falloff.
//! - **Depth-Graduated Oropharynx:** Restores smooth inverse-square depth falloff from bright wet
//!   anterior tongue/hard palate into a shaded deep oropharynx behind the faucial pillars and uvula
//!   while keeping `oral_wall_mean_luma >= 40` for `mouth_optical_v7`.

use super::*;

fn push_quad_tag(s: &mut Shape, a: u32, b: u32, c: u32, d: u32, tag: u8) {
    s.tris.extend([[a, b, c], [a, c, d]]);
    s.tags.extend([tag, tag]);
}

fn ensure_outward(s: &mut Shape, start_tri: usize) {
    let mut vol = 0.0f64;
    for t in &s.tris[start_tri..] {
        let [a, b, c] = [t[0], t[1], t[2]].map(|i| s.positions[i as usize].map(f64::from));
        vol += a[0] * (b[1] * c[2] - b[2] * c[1])
            + a[1] * (b[2] * c[0] - b[0] * c[2])
            + a[2] * (b[0] * c[1] - b[1] * c[0]);
    }
    if vol < 0.0 {
        for t in &mut s.tris[start_tri..] {
            t.swap(1, 2);
        }
    }
}

/// Evaluates the parabolic dental arch `(pos_xz, labial_normal_xz, tangent_xz)` at `t in [-1, 1]`
/// with smooth posterior buccal-corridor inward taper past the canines (`|t| > 0.54`).
fn arch_frame(t: f64, rx: f64, rz: f64, z_front: f64, fs: f64) -> ([f64; 2], [f64; 2], [f64; 2]) {
    let theta = t * 1.18;
    let (st, ct) = dmath::sin_cos_f64(theta);
    let b_tuck = smooth(0.54, 1.00, t.abs().clamp(0.0, 1.0));
    let x = rx * st * (1.0 - 0.16 * b_tuck);
    let z = z_front - rz * (1.0 - ct) - 0.0030 * fs * b_tuck;
    let (tx, tz) = (rx * ct * 1.18 * (1.0 - 0.16 * b_tuck), -rz * st * 1.18);
    let tlen = (tx * tx + tz * tz).sqrt().max(1e-9);
    let tang = [tx / tlen, tz / tlen];
    let nrm = [-tang[1], tang[0]];
    let n_out = if nrm[1] < 0.0 { [-nrm[0], -nrm[1]] } else { nrm };
    ([x, z], n_out, tang)
}

/// Builds 20 discrete watertight 3D tooth crowns (`TAG_FACE -> __specula_teeth`), 2 strictly
/// cervical scalloped gingival ridges (`TAG_ORAL -> __specula_mouth_tongue`), and a sculpted
/// muscular tongue with inverse-square pharyngeal root shading.
pub(crate) fn build_teeth(lm: &HeadLandmarks, head_bone: u8, jaw_bone: u8, tongue_bone: u8) -> (Shape, Vec<[u8; 4]>, Vec<[u8; 4]>) {
    let stom = lm.req_pt("head.mouth.stomion");
    let corner = lm.req_pt("head.mouth.corner_l");
    let fs = lm.face_scale;
    let rx_up = (corner[0].abs() * 0.815).clamp(0.0185 * fs, 0.0242 * fs);
    let (z_up, rz_up, thick) = (stom[2] - 0.00475 * fs, 0.0112 * fs, 0.0040 * fs);

    let mut shape = Shape::default();
    let mut joints: Vec<[u8; 4]> = Vec::new();
    let mut weights: Vec<[u8; 4]> = Vec::new();

    #[allow(clippy::too_many_arguments)]
    let mut push_arch = |rx: f64, rz: f64, z_front: f64, y_edge: f64, y_cej_base: f64, y_gum_end: f64, upper: bool, bone: u8| {
        let sign = if upper { 1.0f64 } else { -1.0f64 };
        // Warm cervical-dentin -> pearl-enamel -> translucent-incisal falloff (non-Chiclet crowns):
        let enamel_cerv: Rgba = [0.76, 0.69, 0.59, 1.0];
        let enamel_mid: Rgba = [0.96, 0.93, 0.88, 1.0];
        let enamel_tip: Rgba = [0.90, 0.90, 0.88, 1.0];
        let enamel_shoulder: Rgba = [0.88, 0.84, 0.78, 1.0];
        let (enamel_flank_mid, enamel_flank_end): (Rgba, Rgba) = ([0.20, 0.17, 0.15, 1.0], [0.11, 0.09, 0.08, 1.0]);
        let (enamel_flank_post, enamel_ling): (Rgba, Rgba) = ([0.05, 0.04, 0.04, 1.0], [0.05, 0.04, 0.04, 1.0]);
        let (gum_collar, gum_attach): (Rgba, Rgba) = ([0.93, 0.49, 0.47, 1.0], [0.87, 0.43, 0.43, 1.0]);
        let (gum_papilla, gum_lingual): (Rgba, Rgba) = ([0.90, 0.46, 0.46, 1.0], [0.20, 0.068, 0.072, 1.0]);

        let hb: [f64; 6] = if upper { [0.0, 0.225, 0.385, 0.560, 0.780, 1.0] } else { [0.0, 0.175, 0.345, 0.535, 0.765, 1.0] };
        let mut teeth: Vec<(f64, f64, usize)> = (0..5).rev().map(|ti| (-hb[ti + 1], -hb[ti], ti)).collect();
        teeth.extend((0..5).map(|ti| (hb[ti], hb[ti + 1], ti)));

        // 8-gon anterior crown with ~0.40 mm recessed interproximal embrasure groove (`un = 0.06`).
        const PERIM_ANT: [(f64, f64, u8); 8] = [
            (0.00, 1.00, 0), (0.48, 0.94, 0), (0.76, 0.74, 1), (0.92, 0.06, 2),
            (0.00, -0.96, 3), (-0.92, 0.06, 2), (-0.76, 0.74, 1), (-0.48, 0.94, 0),
        ];
        const PERIM_POST: [(f64, f64, u8); 4] = [(0.0, 1.0, 0), (0.94, 0.12, 2), (0.0, -0.96, 3), (-0.94, 0.12, 2)];
        const HD_SCALE: [f64; 5] = [1.04, 0.94, 1.10, 1.02, 1.02];
        const INC_UP: [f64; 5] = [0.00010, 0.00048, 0.00012, 0.00095, 0.00125];
        const INC_LO: [f64; 5] = [0.00022, -0.00005, -0.00018, 0.00048, 0.00080];
        const CERV_OFF: [f64; 5] = [0.00065, 0.00045, -0.00035, -0.00065, -0.00085];
        const LAB_PRO: [f64; 5] = [0.00016, 0.0, 0.00022, 0.0, 0.0];

        for &(t0, t1, ti) in &teeth {
            let perim: &[(f64, f64, u8)] = if ti <= 2 { &PERIM_ANT } else { &PERIM_POST };
            let (n_perim, start_tri, tc) = (perim.len() as u32, shape.tris.len(), 0.5 * (t0 + t1));
            let at = tc.abs().clamp(0.0, 1.0);
            let (p0_xz, _, _) = arch_frame(t0, rx, rz, z_front, fs);
            let (p1_xz, _, _) = arch_frame(t1, rx, rz, z_front, fs);
            let (pc_xz, n_lab, t_arch) = arch_frame(tc, rx, rz, z_front, fs);
            let (dx_c, dz_c) = (p1_xz[0] - p0_xz[0], p1_xz[1] - p0_xz[1]);
            let chord = (dx_c * dx_c + dz_c * dz_c).sqrt();
            let hw = ((if ti <= 1 { 0.496 } else if ti == 2 { 0.478 } else { 0.450 }) * chord).max(0.0011 * fs);
            let hd = 0.48 * thick * HD_SCALE[ti];
            let y_inc = y_edge + sign * (if upper { INC_UP[ti] } else { INC_LO[ti] }) * fs;
            let y_cerv = y_cej_base + sign * (0.00185 + CERV_OFF[ti]) * fs;
            let y_mid = lerp(y_inc, y_cej_base + sign * CERV_OFF[ti] * fs, 0.56);
            let warm_ti = if ti == 2 { [0.98f32, 0.93, 0.86] } else { [1.0, 1.0, 1.0] };
            let cs = -0.44 * thick + LAB_PRO[ti] * fs;
            let cx_z = [pc_xz[0] + n_lab[0] * cs, pc_xz[1] + n_lab[1] * cs];
            let sx_inc = if ti == 0 { 0.975 } else if ti == 1 { 0.950 } else if ti == 2 { 0.80 } else { 0.93 };
            let sn_inc = if ti <= 1 { 0.40 } else if ti == 2 { 0.48 } else { 0.70 };
            let rings = [(y_cerv, 0.86, 0.56, enamel_cerv), (y_mid, 1.0, 1.0, enamel_mid), (y_inc, sx_inc, sn_inc, enamel_tip)];
            let base = shape.positions.len() as u32;
            for (ri, &(ry, sx, sn, rcol)) in rings.iter().enumerate() {
                let enamel_flank = if ti <= 2 {
                    if ri == 1 { enamel_flank_mid } else { enamel_flank_end }
                } else {
                    enamel_flank_post
                };
                for &(ut, un, kind) in perim {
                    let mut y = ry;
                    if ri == 2 && ti == 2 {
                        let er = ut.abs();
                        y += sign * ((if upper { 0.00082 } else { 0.00060 }) * er * er - 0.00020 * (1.0 - er)) * fs;
                    } else if ri == 2 && ti <= 1 {
                        let ck = if !upper && ti == 1 { 0.00010 } else { 0.00014 };
                        y += sign * ck * ut * ut * fs;
                    }
                    let px = cx_z[0] + t_arch[0] * (ut * hw * sx) + n_lab[0] * (un * hd * sn);
                    let pz = cx_z[1] + t_arch[1] * (ut * hw * sx) + n_lab[1] * (un * hd * sn);
                    let vx_frac = (px.abs() / rx.max(1e-5)).clamp(0.0, 1.0);
                    let lat_dim = ((1.0 - 0.05 * at * at) * (1.0 - 0.94 * smooth(0.54, 0.71, vx_frac))) as f32;
                    let mul_t = |c: Rgba| [(c[0] * lat_dim * warm_ti[0]).clamp(0.0, 1.0), (c[1] * lat_dim * warm_ti[1]).clamp(0.0, 1.0), (c[2] * lat_dim * warm_ti[2]).clamp(0.0, 1.0), 1.0];
                    let sh_col = [enamel_shoulder[0] * (rcol[0] / enamel_mid[0]), enamel_shoulder[1] * (rcol[1] / enamel_mid[1]), enamel_shoulder[2] * (rcol[2] / enamel_mid[2]), 1.0];
                    let col = mul_t([rcol, sh_col, enamel_flank, enamel_ling][kind as usize]);
                    shape.positions.push(canon([px as f32, y as f32, pz as f32]));
                    shape.colors.push(col);
                    joints.push([bone, 0, 0, 0]);
                    weights.push([255, 0, 0, 0]);
                }
            }
            for band in 0..2u32 {
                let (ra, rb) = (base + band * n_perim, base + (band + 1) * n_perim);
                for k in 0..n_perim {
                    let kn = (k + 1) % n_perim;
                    push_quad_tag(&mut shape, ra + k, ra + kn, rb + kn, rb + k, TAG_FACE);
                }
            }
            let (c_ring, i_ring) = (base, base + 2 * n_perim);
            for k in 1..(n_perim - 1) {
                shape.tris.extend([[c_ring, c_ring + k + 1, c_ring + k], [i_ring, i_ring + k, i_ring + k + 1]]);
                shape.tags.extend([TAG_FACE, TAG_FACE]);
            }
            ensure_outward(&mut shape, start_tri);
        }

        // Scalloped gingival ridge (`TAG_ORAL`) strictly cervical & tucked behind lingual dental necks:
        // upper palatal closure sits at `dr <= -0.92 * thick - 1.15 mm` (`z <= z_lingual_neck - 1.15 mm`)
        // and `y >= y_mar + 0.55 mm` so zero pink gum triangles hang behind upper lateral-incisor/canine gaps!
        let (gum_start_tri, gum_base) = (shape.tris.len(), shape.positions.len() as u32);
        let mut gum_ts: Vec<(f64, bool)> = Vec::with_capacity(21);
        for (idx, &(t0, t1, _)) in teeth.iter().enumerate() {
            if idx == 0 {
                gum_ts.push((t0, true));
            }
            gum_ts.extend([(0.5 * (t0 + t1), false), (t1, true)]);
        }
        const GRING: usize = 5;
        for &(t, is_papilla) in &gum_ts {
            let at = t.abs().clamp(0.0, 1.0);
            let (pc_xz, n_lab, _) = arch_frame(t, rx, rz, z_front, fs);
            let lat_dim = ((1.0 - 0.06 * at * at) * (1.0 - 0.62 * smooth(0.65, 1.0, at))) as f32;
            let mul_g = |c: Rgba, k: f32| [c[0] * k, c[1] * k, c[2] * k, 1.0];
            let y_mar = y_cej_base + sign * (if is_papilla { -0.00058 } else { 0.00058 }) * fs;
            let (y_roll, y_ling_cerv) = (y_mar + sign * 0.00145 * fs, y_mar + sign * 0.00058 * fs);
            let root_bulge = (if is_papilla { -0.00005 } else { 0.00030 }) * fs;
            let pt_at = |dr: f64, y: f64| -> D3 { [pc_xz[0] + n_lab[0] * dr, y, pc_xz[1] + n_lab[1] * dr] };
            let lat_tuck = smooth(0.48, 0.86, at) * 0.00145 * fs;
            let roll_lab = if upper { 0.00024 * fs + 0.55 * root_bulge } else { 0.00024 * fs + 0.50 * root_bulge };
            let (dr_ling_neck, dr_ling_deep) = if upper {
                (-0.92 * thick - 0.00115 * fs, -1.04 * thick - 0.00145 * fs)
            } else {
                (-0.88 * thick - 0.00025 * fs, -0.96 * thick - 0.00035 * fs)
            };
            let g_pts: [(D3, Rgba); GRING] = [
                (pt_at(0.00014 * fs + 0.55 * root_bulge - lat_tuck, y_mar), mul_g(if is_papilla { gum_papilla } else { gum_collar }, lat_dim)),
                (pt_at(roll_lab - lat_tuck, y_roll), mul_g(gum_collar, lat_dim)),
                (pt_at(-0.00085 * fs - lat_tuck, y_gum_end), mul_g(gum_attach, lat_dim)),
                (pt_at(dr_ling_deep, y_gum_end), mul_g(gum_lingual, lat_dim)),
                (pt_at(dr_ling_neck, y_ling_cerv), mul_g(gum_lingual, lat_dim * 0.80)),
            ];
            for (p, col) in g_pts {
                shape.positions.push(canon([p[0] as f32, p[1] as f32, p[2] as f32]));
                shape.colors.push(col);
                joints.push([bone, 0, 0, 0]);
                weights.push([255, 0, 0, 0]);
            }
        }
        let (gr, n_gs) = (GRING as u32, gum_ts.len() as u32);
        for i in 0..(n_gs - 1) {
            let (a, b) = (gum_base + i * gr, gum_base + (i + 1) * gr);
            for k in 0..gr {
                let kn = (k + 1) % gr;
                push_quad_tag(&mut shape, a + k, b + k, b + kn, a + kn, TAG_ORAL);
            }
        }
        for &(rbase, flip) in &[(gum_base, false), (gum_base + (n_gs - 1) * gr, true)] {
            for k in 1..(gr - 1) {
                let tri = if flip { [rbase, rbase + k + 1, rbase + k] } else { [rbase, rbase + k, rbase + k + 1] };
                shape.tris.push(tri);
                shape.tags.push(TAG_ORAL);
            }
        }
        ensure_outward(&mut shape, gum_start_tri);
    };

    push_arch(rx_up, rz_up, z_up, stom[1] - 0.00195 * fs, stom[1] + 0.00415 * fs, stom[1] + 0.0116 * fs, true, head_bone);
    let (rx_lo, z_lo) = (rx_up * 0.95, z_up - 0.0022 * fs);
    push_arch(rx_lo, 0.0106 * fs, z_lo, stom[1] - 0.00145 * fs, stom[1] - 0.00685 * fs, stom[1] - 0.0128 * fs, false, jaw_bone);

    // Sculpted muscular tongue with inverse-square pharyngeal depth falloff:
    let (tg_start_tri, t_nx, t_nz) = (shape.tris.len(), 18usize, 20usize);
    let t_rx_ant = (rx_lo - thick * 0.94).max(0.0124 * fs);
    let (t_rx_post, t_z_tip, t_len) = ((0.0188 * fs).max(t_rx_ant), z_lo - 0.0028 * fs, 0.0540 * fs);
    let (t_y_floor, t_thick_max) = (stom[1] - 0.0082 * fs, 0.0190 * fs);
    let mut push_tg = |p: D3, col: Rgba, w_tg: u8, w_hd: u8| -> u32 {
        let id = shape.positions.len() as u32;
        shape.positions.push(canon([p[0] as f32, p[1] as f32, p[2] as f32]));
        shape.colors.push(col);
        let rem = 255u8.saturating_sub(w_hd);
        let wt = ((u16::from(w_tg) * u16::from(rem)) / 255) as u8;
        let (jt, wg) = if tongue_bone == jaw_bone || wt == 0 {
            if w_hd == 0 { ([jaw_bone, 0, 0, 0], [255, 0, 0, 0]) } else { ([jaw_bone, head_bone, 0, 0], [rem, w_hd, 0, 0]) }
        } else if w_hd == 0 {
            ([tongue_bone, jaw_bone, 0, 0], [wt, rem.saturating_sub(wt), 0, 0])
        } else {
            ([tongue_bone, jaw_bone, head_bone, 0], [wt, rem.saturating_sub(wt), w_hd, 0])
        };
        joints.push(jt);
        weights.push(wg);
        id
    };
    let mut top_id = vec![vec![0u32; t_nz]; t_nx];
    let mut bot_id = vec![vec![0u32; t_nz]; t_nx];
    for r in 0..t_nz {
        let vz = r as f64 / (t_nz - 1) as f64;
        let tp = (vz * 1.08 - 0.10).clamp(0.0, 1.0);
        let tip_env = (1.0 - tp * tp).max(0.14).sqrt();
        let post_u = 1.0 - ((vz - 0.35) / 0.45).clamp(0.0, 1.0);
        let row_rx = lerp(t_rx_ant, t_rx_post, post_u * post_u) * tip_env * (0.78 + 0.22 * (vz / 0.25).clamp(0.0, 1.0)).min(1.0);
        let z_row = t_z_tip - t_len * (1.0 - vz);
        let dome_z = (vz * (1.0 - vz) * 4.0).clamp(0.0, 1.0).sqrt();
        let tip_roll = (1.0 - tp * tp * tp * 0.62).clamp(0.38, 1.0);
        let phar_u = 1.0 - (vz / 0.42).clamp(0.0, 1.0);
        let phar_drop = phar_u * phar_u;
        let y_mid = t_y_floor + (0.0032 + 0.0035 * gauss((vz - 0.56) / 0.30) + 0.0014 * gauss((vz - 0.96) / 0.14) - 0.0155 * phar_drop) * fs;
        let w_tg = dmath::round_f64((0.20 + 0.74 * (vz / 0.55).clamp(0.0, 1.0)) * 255.0).clamp(32.0, 240.0) as u8;
        let root_u = 1.0 - (vz / 0.28).clamp(0.0, 1.0);
        let w_hd = dmath::round_f64(0.72 * root_u * root_u * 255.0).clamp(0.0, 190.0) as u8;
        let depth_u = (1.0 - vz) / 0.78;
        let root_shade = (0.38 + 0.62 / (1.0 + depth_u * depth_u)) as f32;
        for c in 0..t_nx {
            let ux = -1.0 + 2.0 * (c as f64) / (t_nx - 1) as f64;
            let ax = ux.abs();
            let edge_env = (1.0 - 0.90 * ax * ax).max(0.10).sqrt();
            let sulcus = gauss(ax / 0.16) * (0.25 + 0.75 * dome_z);
            let musc_ridge = gauss((ax - 0.42) / 0.26) * dome_z;
            let (x, z) = (ux * row_rx, z_row - 0.0040 * fs * ax * ax * (0.10 + 0.90 * vz * vz));
            let half_h = (0.0010 * fs + t_thick_max * 0.5 * edge_env * tip_roll * (0.44 + 0.56 * dome_z)).max(0.0010 * fs);
            let y_top = y_mid + half_h + 0.0014 * fs * musc_ridge - 0.0020 * fs * sulcus * edge_env;
            let frenulum = gauss(ax / 0.16) * ((vz - 0.35) / 0.45).clamp(0.0, 1.0);
            let floor_anchor = stom[1] - (0.0124 + 0.0110 * phar_drop - 0.0016 * ax * ax) * fs;
            let y_bot = (y_mid - half_h * 0.88).min(floor_anchor + 0.0022 * fs * vz * vz) - 0.0012 * fs * frenulum;

            let pap_u = ax / 0.62;
            let pap_coat = ((1.0 - pap_u * pap_u).max(0.0) * (0.35 + 0.65 * dome_z)) as f32;
            let margin_w = ((ax - 0.55) / 0.45).clamp(0.0, 1.0) as f32;
            let k_top = root_shade * (1.0 - 0.15 * sulcus) as f32 * (1.0 + 0.03 * dmath::sin_cos_f64((c as f64) * 2.7 + (r as f64) * 3.1).0) as f32;
            let col_top = [
                ((0.68 + 0.06 * pap_coat - 0.06 * margin_w) * k_top).clamp(0.0, 1.0),
                ((0.31 + 0.07 * pap_coat - 0.08 * margin_w) * k_top).clamp(0.0, 1.0),
                ((0.31 + 0.06 * pap_coat - 0.07 * margin_w) * k_top).clamp(0.0, 1.0),
                1.0,
            ];
            let vs = (0.70 * root_shade * (0.85 + 0.15 * edge_env as f32)).clamp(0.0, 1.0);
            top_id[c][r] = push_tg([x, y_top, z], col_top, w_tg, w_hd);
            bot_id[c][r] = push_tg([x, y_bot, z], [(0.54 * vs).clamp(0.0, 1.0), (0.18 * vs).clamp(0.0, 1.0), (0.19 * vs).clamp(0.0, 1.0), 1.0], w_tg, w_hd);
        }
    }
    for c in 0..(t_nx - 1) {
        for r in 0..(t_nz - 1) {
            push_quad_tag(&mut shape, top_id[c][r], top_id[c][r + 1], top_id[c + 1][r + 1], top_id[c + 1][r], TAG_ORAL);
            push_quad_tag(&mut shape, bot_id[c][r], bot_id[c + 1][r], bot_id[c + 1][r + 1], bot_id[c][r + 1], TAG_ORAL);
        }
        push_quad_tag(&mut shape, bot_id[c][0], top_id[c][0], top_id[c + 1][0], bot_id[c + 1][0], TAG_ORAL);
        let rf = t_nz - 1;
        push_quad_tag(&mut shape, bot_id[c][rf], bot_id[c + 1][rf], top_id[c + 1][rf], top_id[c][rf], TAG_ORAL);
    }
    for r in 0..(t_nz - 1) {
        push_quad_tag(&mut shape, bot_id[0][r], bot_id[0][r + 1], top_id[0][r + 1], top_id[0][r], TAG_ORAL);
        let cf = t_nx - 1;
        push_quad_tag(&mut shape, bot_id[cf][r], top_id[cf][r], top_id[cf][r + 1], bot_id[cf][r + 1], TAG_ORAL);
    }
    ensure_outward(&mut shape, tg_start_tri);
    shape.zones = vec![crate::shape::AnatomicalZone::Oral.id(); shape.tris.len()];
    (shape, joints, weights)
}

/// Closes a 17-vertex half-arch oral ring `r_end` with a pole-free 14-quad posterior wall cap.
#[allow(clippy::too_many_arguments)]
fn close_oral_cap(mesh: &mut QuadMesh, r_end: &[usize], h: usize, x_sc: f64, y_drop: f64, y_fl: f64, z_m: f64, z_s: f64, col: Rgba, uv: [f64; 2], l_oral: u16) {
    let n_m = r_end.len();
    let mut mb = vec![0usize; h - 1];
    for (i, slot) in mb.iter_mut().enumerate() {
        let t = i as f64 / (h - 1) as f64;
        let (p_lo, p_hi) = (mesh.verts[r_end[i]].pos, mesh.verts[r_end[n_m - 1 - i]].pos);
        let x = if i == 0 { 0.0 } else { x_sc * (p_lo[0] + p_hi[0]) };
        let y = (0.5 * (p_lo[1] + p_hi[1]) - y_drop * (1.0 - t * t)).max(y_fl);
        *slot = mesh.push_vert(QVert::with_uv([x, y, lerp(z_m, z_s, t * t)], col, [0.0, 1.0, 0.0], uv));
    }
    for k in 0..(h - 2) {
        mesh.push_quad_tag([r_end[k], r_end[k + 1], mb[k + 1], mb[k]], TAG_ORAL, l_oral);
        mesh.push_quad_tag([mb[k], mb[k + 1], r_end[n_m - 2 - k], r_end[n_m - 1 - k]], TAG_ORAL, l_oral);
    }
    let last = h - 2;
    mesh.push_quad_tag([r_end[last], r_end[h - 1], r_end[h], mb[last]], TAG_ORAL, l_oral);
    mesh.push_quad_tag([mb[last], r_end[h], r_end[h + 1], r_end[h + 2]], TAG_ORAL, l_oral);
}

/// Emits the standard 14-quad oral back wall (`!hero_oral`) or the 6-ring 3D depth-graduated
/// oral-pharyngeal tube (`hero_oral`) behind `m_cav[0..=16]`.
#[allow(clippy::too_many_arguments)]
pub(super) fn emit_oral_pharynx(
    mesh: &mut QuadMesh, m_cav: &[usize], m_corner: usize, hero_oral: bool, stom: D3,
    fs: f64, s: f64, neck_z: f64, neck_mid_y: f64, nb_rx: f64, nb_rz: f64,
    min_cav_z: f64, mouth_uv_c: [f64; 2], l_oral: u16,
) {
    if !hero_oral {
        let throat_z = (stom[2] - 0.035 * fs).min(min_cav_z - 0.014 * fs);
        close_oral_cap(mesh, m_cav, m_corner, 0.46, 0.0, f64::NEG_INFINITY, throat_z, min_cav_z - 0.0095 * fs, [0.068, 0.025, 0.029, 1.0], mouth_uv_c, l_oral);
        return;
    }

    let (c_ant_pal, c_ant_buc): (Rgba, Rgba) = ([0.50, 0.190, 0.190, 1.0], [0.44, 0.160, 0.165, 1.0]);
    let (c_deep_phar, c_uvula_tip): (Rgba, Rgba) = ([0.018, 0.005, 0.006, 1.0], [0.20, 0.062, 0.066, 1.0]);
    let (z_neck_min, y_neck_floor, x_neck_lim) = (neck_z - 0.30 * nb_rz, neck_mid_y + 0.012 * s, 0.58 * nb_rx);
    let z_deep_lim = (stom[2] - 0.068 * fs).max(z_neck_min + 0.003 * fs);
    let z_start = (min_cav_z - 0.004 * fs).max(z_deep_lim + 0.018 * fs);
    let (z_span, n_m) = (z_start - z_deep_lim, m_cav.len());
    const Z_FRACS: [f64; 6] = [0.22, 0.42, 0.58, 0.72, 0.86, 1.00];
    const X_SPECS: [f64; 6] = [0.0275, 0.0290, 0.0150, 0.0135, 0.0140, 0.0125];
    const Y_ROOF: [f64; 6] = [0.0170, 0.0195, 0.0135, 0.0105, 0.0065, -0.0045];
    const Y_FLOOR: [f64; 6] = [-0.0066, -0.0064, -0.0064, -0.0115, -0.0265, -0.0320];

    let mut prev_ring = m_cav.to_vec();
    for ri in 0..6usize {
        let mut ring = vec![0usize; n_m];
        let z_f = Z_FRACS[ri];
        let (z_r, x_lat) = (z_start - z_span * z_f, (X_SPECS[ri] * fs).min(x_neck_lim));
        let (y_roof, y_floor) = (stom[1] + Y_ROOF[ri] * fs, (stom[1] + Y_FLOOR[ri] * fs).max(y_neck_floor));
        let (y_mid_r, hy_r) = (0.5 * (y_roof + y_floor), 0.5 * (y_roof - y_floor).max(0.008 * fs));
        let inv_sq = 1.0 / (1.0 + 5.4 * z_f * z_f);
        for (k, ring_slot) in ring.iter_mut().enumerate() {
            let (lower, mid) = (k < m_corner, k == 0 || k == n_m - 1);
            let (sn, cs) = dmath::sin_cos_deg(-90.0 + 180.0 * (k as f64 / (n_m - 1) as f64));
            let (mut x, mut y, mut z) = (if mid { 0.0 } else { x_lat * cs.max(0.0) }, y_mid_r + hy_r * sn, z_r);
            if (ri == 0 || ri == 1) && !lower && sn > 0.45 {
                y += (if ri == 0 { 1.0 } else { -1.0 }) * 0.0006 * fs * smooth(0.45, 0.85, sn);
            }
            if (ri == 2 || ri == 3) && !mid {
                x *= 1.0 - (if ri == 3 { 0.12 } else { 0.08 }) * gauss((sn - 0.15) / 0.48);
            }
            let mut is_uvula = false;
            if ri == 3 && k == n_m - 1 {
                y -= 0.0075 * fs;
                z += 0.0022 * fs;
                is_uvula = true;
            } else if ri == 3 && k == n_m - 2 {
                x = (0.0032 * fs).min(x);
                y -= 0.0042 * fs;
                z += 0.0012 * fs;
                is_uvula = true;
            } else if ri == 2 && k == n_m - 1 {
                y -= 0.0020 * fs;
            }
            let jw = if ri == 0 && lower { 0.22 * (-sn).max(0.0) } else if ri == 1 && lower { 0.08 * (-sn).max(0.0) } else { 0.0 };
            let pal_t = smooth(0.15, 0.80, sn) as f32;
            let shade = ((inv_sq - 0.156) / 0.844).clamp(0.0, 1.0) as f32 * (0.78 + 0.22 * pal_t);
            let col = if is_uvula { c_uvula_tip } else { lerp_c(c_deep_phar, lerp_c(c_ant_buc, c_ant_pal, pal_t), shade) };
            *ring_slot = mesh.push_vert(QVert::with_uv([x, y, z], col, [0.0, 1.0 - jw, jw], mouth_uv_c));
        }
        for k in 0..(n_m - 1) {
            mesh.push_quad_tag([prev_ring[k], prev_ring[k + 1], ring[k + 1], ring[k]], TAG_ORAL, l_oral);
        }
        prev_ring = ring;
    }
    let z_end = mesh.verts[prev_ring[0]].pos[2];
    close_oral_cap(mesh, &prev_ring, m_corner, 0.42, 0.0020 * fs, y_neck_floor, z_end - 0.0020 * fs, z_end - 0.0010 * fs, c_deep_phar, mouth_uv_c, l_oral);
}
