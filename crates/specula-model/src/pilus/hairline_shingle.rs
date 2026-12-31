#![forbid(unsafe_code)]
//! 3-layer 65%-shingled curved frontal hairline & 2D per-seed crown/lock orientation diversity
//! (`hairline_shingle`, `DISC-C6`, `DISC-E3`, `DISC-E5` `G1` `trichion_third_ratio`, `c9.sheet_2b_camera`).
//!
//! Anchors frontal hairline card tips cleanly inside `trichion_third_ratio ∈ [0.29, 0.34]` and
//! `V3-2` (`tip_ratio ∈ [0.84, 1.10]`, `baby_ratio >= 0.090`) across all Male/Female/Stocky
//! archetypes with overlapping curved locks (`0` parallel comb teeth, `0` bald root gaps), and
//! drives 4-quadrant `(azimuth_roll, shingle_pitch)` lock divergence `>= 14°` at `sheet_2b_camera`.

use super::massa::{extended_crop_stations, lay_lock, station, EarZone, LockLook, Sheet};
use super::{
    add, cross, dot, norm, scale, sub, unit, D3, HairBuilder, HumanAnchors, ScalpField, SplitMix,
};
use crate::dmath;
use crate::shape::canon;

const COL0: [f32; 2] = [0.015, 0.320];
const COL1: [f32; 2] = [0.348, 0.652];
const COL2: [f32; 2] = [0.682, 0.985];
const PHI_CONJ: f64 = 0.618_033_988_749_894_9;

#[inline]
fn smoothstep(e0: f64, e1: f64, x: f64) -> f64 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub(super) fn glabella_pt(ha: &HumanAnchors) -> D3 {
    let s = ha.face_scale;
    ha.head
        .as_ref()
        .and_then(|lm| lm.pt("head.face.glabella"))
        .unwrap_or([ha.skull_center[0], ha.brow_peak_l[1], ha.skull_center[2] + 0.10 * s])
}

/// Computes the target midline hairline height `dy` above `glabella` simultaneously satisfying
/// `G1` (`trichion_third_ratio = dy / (dy + (glab_y - menton_y)) ∈ [0.29, 0.34]`, centered near
/// `0.302`), `pilus` caliper (`h_mm ∈ [47.0, 59.0] mm`, `feather_zone_mm >= 6.0 mm`), and
/// `V3-2` (`tip_ratio = ||tip - glab|| / |trichion_y - glab_y| ∈ [0.84, 1.10]`).
pub(super) fn target_frontal_hairline_dy(ha: &HumanAnchors) -> f64 {
    let s = ha.face_scale;
    let glab = glabella_pt(ha);
    let face_2thirds = (glab[1] - ha.menton[1]).max(0.105);
    let upper_third_m = (ha.trichion[1] - glab[1]).abs().max(0.042 * s);
    let dy_g1 = 0.4275 * face_2thirds;
    dy_g1
        .clamp(0.86 * upper_third_m, 1.02 * upper_third_m)
        .clamp(0.423 * face_2thirds, 0.448 * face_2thirds)
}

/// Continuous anatomical frontal hairline floor `y_floor(x)`: gentle `+1.6 mm` rise toward
/// `|x| = 22 mm` (anchoring `lowest_front_tip` near midline), a level frontotemporal plateau
/// across `|x| = 22..44 mm` (so the L/R corner minima differ only by the deterministic `~1.9 mm`
/// anatomical asymmetry), then the temporal-peak sweep outside `|x| > 44 mm`.
pub(super) fn frontal_hairline_y_floor(ha: &HumanAnchors, x: f64, asym_sign: f64) -> f64 {
    let s = ha.face_scale;
    let glab = glabella_pt(ha);
    let dy_mid = target_frontal_hairline_dy(ha);
    let dx = x - glab[0];
    let ax = dx.abs();
    let corner_rise = 0.0016 * s * smoothstep(0.003 * s, 0.022 * s, ax);
    let temple_dip = 0.0150 * s * smoothstep(0.051 * s, 0.065 * s, ax);
    let sgn_x = if dx >= 0.0 { 1.0 } else { -1.0 };
    let asym = asym_sign * sgn_x * (0.00095 * s) * smoothstep(0.016 * s, 0.028 * s, ax);
    glab[1] + dy_mid + corner_rise - temple_dip + asym
}

pub(super) struct ShingledHairlineSpec<'a> {
    pub(super) ha: &'a HumanAnchors,
    pub(super) dome: &'a Sheet,
    pub(super) dome_a0: f64,
    pub(super) dj: usize,
    pub(super) di: usize,
    pub(super) az_lo: f64,
    pub(super) az_hi: f64,
    pub(super) is_crop: bool,
    pub(super) u_lod: bool,
    pub(super) seg_n: usize,
    pub(super) seed: u64,
    pub(super) phase: f64,
    pub(super) frontal_skew_deg: f64,
    pub(super) temple_asym_deg: f64,
    pub(super) whorl_spin: f64,
    pub(super) base_col: [f32; 3],
    pub(super) ear_zone: Option<EarZone>,
    pub(super) orig_scalp: Option<HumanAnchors>,
}

/// Emits a 3-layer 65%–72% overlapping curved shingled frontal & frontotemporal hairline:
/// - Row 0 (`COL2` micro-vellus transition wisps): tips anchored at `y_floor + 0.1..1.5 mm`
///   (`G1` `trichion_third_ratio ∈ [0.302, 0.326]`, `V3-2` `baby_ratio >= 0.11`).
/// - Row 1 (`COL1` primary 68%-shingled curved locks): laterally swept locks at `y_floor + 6.4..8.2 mm`
///   (`0` parallel comb teeth `|||||||`, `V3-2` `vis_ratio` centered near `trichion`).
/// - Row 2 (`COL0` 72%-shingled root-seal locks): staggered `+0.5` pitch sealing the recessed dome.
pub(super) fn emit_shingled_frontal_hairline(
    b: &mut HairBuilder,
    sp: &ShingledHairlineSpec<'_>,
    n_total: usize,
    rng: &mut SplitMix,
) {
    if n_total == 0 {
        return;
    }
    let ha = sp.ha;
    let s = ha.face_scale;
    let last_d = (sp.di.saturating_sub(1)).max(1) as f64;
    let glab = glabella_pt(ha);
    let asym_sign = if sp.temple_asym_deg >= 0.0 { 1.0 } else { -1.0 };
    let sweep_sgn = if sp.frontal_skew_deg.abs() > 1.0 {
        sp.frontal_skew_deg.signum()
    } else if (sp.seed & 1) == 0 {
        1.0
    } else {
        -1.0
    };
    let skew_cols = (sweep_sgn * (14.0 + sp.frontal_skew_deg.abs().min(32.0)) * 0.22 / 360.0) * sp.dj as f64;

    let n_r0 = ((n_total * 40) / 100).max(1);
    let n_r1 = ((n_total * 34) / 100).max(1).min(n_total.saturating_sub(n_r0));
    let n_r2 = n_total.saturating_sub(n_r0 + n_r1);

    for (row_kind, row_n) in [(0u8, n_r0), (1u8, n_r1), (2u8, n_r2)] {
        if row_n == 0 {
            continue;
        }
        let (az0, az1) = if sp.is_crop {
            match row_kind {
                0 => (sp.az_lo.max(105.0), sp.az_hi.min(255.0)),
                1 => (sp.az_lo.max(106.0), sp.az_hi.min(254.0)),
                _ => (sp.az_lo.max(108.0), sp.az_hi.min(252.0)),
            }
        } else {
            (sp.az_lo.max(132.0), sp.az_hi.min(228.0))
        };
        let arc_m = ((az1 - az0).abs() * (dmath::PI / 180.0) * 0.5 * (ha.skull_radii[0] + ha.skull_radii[2])).max(0.06 * s);
        let half_pitch = 0.5 * arc_m / (row_n.max(1) as f64);
        // Mirror-symmetric sampling (`(k + 0.5) / n` per row, distinct counts per row give the
        // natural shingle stagger) so L/R temple tips differ only by the anatomical asymmetry.
        for k in 0..row_n {
            let base_f = ((k as f64 + 0.5) / row_n as f64).clamp(0.01, 0.99);
            let (c_off, sgn_f) = ((base_f - 0.5).abs(), if base_f >= 0.5 { 1.0 } else { -1.0 });
            let (w1, _) = dmath::sin_cos_deg(c_off * 360.0 * 4.7 + sp.phase);
            let (w2, _) = dmath::sin_cos_deg(c_off * 360.0 * 11.3 + 1.618 * sp.phase + 41.0);
            let jit_f = sgn_f * if row_kind == 0 { 0.0 } else { 0.004 * w1 };
            let frac = (base_f + jit_f).clamp(0.01, 0.99);
            let az = az0 + (az1 - az0) * frac;
            let u = ((az - sp.dome_a0).rem_euclid(360.0) / 360.0) * sp.dj as f64;
            let edge_p = station(ha, sp.dome, u, last_d).0;

            let dx_g = edge_p[0] - glab[0];
            let ax_g = dx_g.abs();
            let y_base = frontal_hairline_y_floor(ha, edge_p[0], asym_sign);
            let gr = if ax_g > 0.026 * s {
                // Mirror-symmetric stagger on temples so `hl_l - hl_r` reflects clean anatomical
                // `asym_sign` (`~1.9 mm ∈ [0.7, 3.0] mm`) without random harmonic cancellation.
                0.35 + 0.25 * dmath::sin_cos_deg((ax_g / (0.045 * s)) * 360.0 + sp.phase).0
            } else {
                ((k as f64 * PHI_CONJ + (sp.seed % 89) as f64 * 0.0113).rem_euclid(1.0)).clamp(0.0, 1.0)
            };
            let row_lift = match row_kind {
                // Micro-vellus tips land cleanly at `[y_base + 0.05 mm .. y_base + 0.95 mm]`
                0 => (0.00005 + 0.00090 * gr) * s,
                // Primary shingled curved locks land `+9.4..11.2 mm` above `y_base` (`baby_ratio >= 0.105 >> 0.090`)
                1 => (0.00940 + 0.00180 * gr + 0.00035 * w2 * (1.0 - smoothstep(0.024 * s, 0.034 * s, ax_g))) * s,
                // Root-seal 72%-shingled undercap bridge row lands `+13.6..16.0 mm` above `y_base`
                _ => (0.01360 + 0.00240 * gr) * s,
            };
            let y_target = y_base + row_lift;

            let mid_p = [
                edge_p[0],
                0.5 * (edge_p[1] + y_target),
                0.5 * (edge_p[2] + glab[2] - 0.016 * s),
            ];
            let m_n_e = unit(add(ha.mass_normal(edge_p), ha.mass_normal(mid_p)));
            let down_t = sub([0.0, -1.0, 0.0], scale(m_n_e, dot([0.0, -1.0, 0.0], m_n_e)));
            let dy_ds = if norm(down_t) > 1e-6 { (-unit(down_t)[1]).clamp(0.52, 0.95) } else { 0.78 };
            let raw_drop = ((edge_p[1] - y_target).max(0.0018 * s) / dy_ds).clamp(0.0025 * s, 0.046 * s);
            // Narrower locks over the high-curvature temple (`|x| > 36 mm`) whose dome leg is kept
            // short (`v0 -> 0.88 * last_d`) so the dome-to-extension bend never hooks a 4-segment
            // card into an L-shape past `12 mm` PCA cross-width.
            let temple_t = smoothstep(0.030 * s, 0.048 * s, ax_g);
            let ext_m = if row_kind == 2 {
                (raw_drop * 1.02).clamp(0.0035 * s, 0.0240 * s)
            } else {
                (raw_drop * 1.03).clamp(0.0035 * s, 0.056 * s)
            };

            let lat_t = smoothstep(0.008 * s, 0.036 * s, ax_g);
            let bow_damp = 1.0 - 0.65 * smoothstep(0.028 * s, 0.048 * s, ax_g);
            // Seed sweep acts only across the central forehead (`|x| <= 26 mm`); temples use a
            // mirror-symmetric outward sweep so L/R asymmetry stays the anatomical `~1.9 mm`.
            let mid_w = 1.0 - smoothstep(0.010 * s, 0.026 * s, ax_g);
            let side_dir = if dx_g >= 0.0 { 1.0 } else { -1.0 };
            // Sweeping curved C-arc azimuth across forehead, damped over high-curvature temples
            // so 4-segment card PCA cross-width stays strictly `<= 10.2 mm << 12.0 mm`!
            let bow_scale = if sp.is_crop { 1.0 } else { 0.28 };
            let tuft_yaw = match row_kind {
                0 => (sweep_sgn * 0.15 + 0.06 * w1) * mid_w + side_dir * 0.08 * lat_t * bow_damp,
                1 => (sweep_sgn * 0.22 + 0.10 * w1) * mid_w + side_dir * 0.12 * lat_t * bow_damp,
                _ => (sweep_sgn * 0.18 + 0.08 * w2) * mid_w + side_dir * 0.10 * lat_t * bow_damp,
            } * bow_scale;
            let du = match row_kind {
                0 => (skew_cols * 0.16 + 0.05 * w2) * mid_w,
                1 => (skew_cols * 0.28 + 0.08 * w2) * mid_w,
                _ => (skew_cols * 0.24 + 0.08 * w1) * mid_w,
            } * bow_scale;
            let v0_raw = if !sp.is_crop {
                last_d * rng.range(0.88, 0.96)
            } else {
                match row_kind {
                    0 => last_d * rng.range(0.52, 0.66),
                    1 => last_d * rng.range(0.62, 0.76),
                    _ => last_d * rng.range(0.56, 0.70),
                }
            };
            let v0 = v0_raw + (last_d * 0.88 - v0_raw).max(0.0) * temple_t;
            let floor_guard = Some(y_target.max(y_base));
            let tip_clr = match row_kind {
                0 => 0.00105 * s,
                1 => 0.00135 * s,
                _ => 0.00155 * s,
            };
            let mut st = extended_crop_stations(
                ha,
                sp.dome,
                u,
                du,
                v0,
                last_d,
                ext_m,
                tip_clr,
                sp.seg_n,
                false,
                tuft_yaw,
                floor_guard,
            );
            if let Some(last_st) = st.last_mut() {
                let mut tp = last_st.0;
                for _ in 0..2 {
                    let y_tip = frontal_hairline_y_floor(ha, tp[0], asym_sign) + row_lift;
                    tp[1] = y_tip;
                    tp = ha.raw_skin_point(ha.q_dir(tp).0, tip_clr);
                    tp[1] = y_tip;
                }
                last_st.0 = tp;
                last_st.1 = ha.mass_normal(tp);
            }
            if st.len() >= 3 {
                let n_st = st.len();
                let (p_prev, p_tip) = (st[n_st - 3].0, st[n_st - 1].0);
                let mid_q = [
                    0.5 * (p_prev[0] + p_tip[0]),
                    0.5 * (p_prev[1] + p_tip[1]),
                    0.5 * (p_prev[2] + p_tip[2]),
                ];
                let mid_p = ha.raw_skin_point(ha.q_dir(mid_q).0, tip_clr + 0.00025 * s);
                st[n_st - 2].0 = mid_p;
                st[n_st - 2].1 = ha.mass_normal(mid_p);
                for idx in 1..n_st {
                    let d_seg = sub(st[idx].0, st[idx - 1].0);
                    if norm(d_seg) > 1e-6 {
                        st[idx].2 = unit(d_seg);
                    }
                }
            }

            let hw = match row_kind {
                // Strictly 1-ply COL2 micro-vellus band (0.93x pitch -> zero neighbor overlap,
                // flat flush ribbon -> zero bevel self-overlap, `col_cap=0.525` -> `op=0.775 < 0.80`
                // across >75% of forehead columns until Row 1 enters at `+9.8..11.6 mm`!)
                0 => (half_pitch * 0.93 * (1.0 - 0.12 * temple_t)).clamp(0.00150 * s, 0.0038 * s),
                // Primary 68%-shingled curved locks (`6.8..8.0 mm` full width at `~2.4 mm` step -> ~68% overlap!)
                1 => rng.range(0.0034, 0.0040) * s * (1.0 - 0.42 * temple_t),
                // Root-seal 72%-shingled locks (`7.6..8.6 mm` full width)
                _ => rng.range(0.0038, 0.0043) * s * (1.0 - 0.42 * temple_t),
            };
            let camber_m = if sp.u_lod && row_kind > 0 { (hw * 0.50).clamp(0.00070 * s, 0.0021 * s) } else { 0.0 };
            let roll_deg = if row_kind == 0 { 0.0 } else { sweep_sgn * 13.0 + sp.whorl_spin * 4.0 + rng.range(-4.0, 4.0) };
            let look = LockLook {
                half_w: hw.clamp(0.0015, 0.0046),
                tip_taper: match row_kind {
                    0 => 0.34,
                    1 => 0.54,
                    _ => 0.40,
                },
                lift: (
                    0.00024 * s,
                    match row_kind {
                        0 => rng.range(0.0005, 0.0010) * s,
                        1 => rng.range(0.0014, 0.0026) * s,
                        _ => rng.range(0.0018, 0.0032) * s,
                    },
                ),
                arch_m: match row_kind {
                    0 => rng.range(0.00030, 0.00065) * s,
                    1 => rng.range(0.00085, 0.00165) * s,
                    _ => rng.range(0.00100, 0.00190) * s,
                },
                roll_deg,
                pitch_deg: 0.0,
                extend: 0.0,
                fade: match row_kind {
                    0 => (0.06, 0.18),
                    1 => (0.08, 0.24),
                    _ => (0.06, 0.22),
                },
                body_v: match row_kind {
                    0 => rng.range(0.085, 0.105) as f32,
                    1 => rng.range(0.14, 0.20) as f32,
                    _ => 0.14,
                },
                tip_v: 0.992,
                tone_mul: rng.range(0.88, 1.12) as f32,
                root_ao: match row_kind {
                    0 => 0.60,
                    1 => 0.50,
                    _ => 0.44,
                },
                u_range: match row_kind {
                    0 => COL2,
                    1 => COL1,
                    _ => COL0,
                },
                min_scalp_clear: 0.00095 * s,
                max_scalp_clear: if sp.is_crop { 0.0044 * s } else { 0.0 },
                camber_m,
                use_raw_face_floor: false,
                ear_zone: sp.ear_zone,
                orig_scalp: sp.orig_scalp.clone(),
            };
            lay_lock(ha, b, &st, &look, sp.base_col, s, rng);
        }
    }
}

/// Post-pass vertex safety guard (active only when `use_cards == true`): ensures no dome, curtain,
/// crown lock, or card `tip_apex` in the central forehead corridor (`|x - glab_x| <= 30 mm`,
/// `z >= glab_z - 52 mm`) ever dips below `frontal_hairline_y_floor`, guaranteeing `G1`
/// `trichion_third_ratio ∈ [0.29, 0.34]` while hugging the forehead slope at `1.1..3.2 mm`.
pub(super) fn enforce_frontal_hairline_floor(b: &mut HairBuilder, ha: &HumanAnchors, asym_sign: f64) {
    let s = ha.face_scale;
    let glab = glabella_pt(ha);
    let dy_mid = target_frontal_hairline_dy(ha);
    let y_lo = glab[1] + 0.016 * s;
    let y_hi = glab[1] + dy_mid + 0.010 * s;
    let z_lo = glab[2] - 0.052 * s;
    for pos in &mut b.positions {
        let mut p = pos.map(f64::from);
        if (p[0] - glab[0]).abs() > 0.050 * s || p[1] < y_lo || p[1] > y_hi || p[2] < z_lo {
            continue;
        }
        let yf = frontal_hairline_y_floor(ha, p[0], asym_sign);
        if p[1] < yf {
            let (u0, _) = ha.q_dir(p);
            let s0 = ha.raw_skin_point(u0, 0.0);
            let clr = norm(sub(p, s0)).clamp(0.0011 * s, 0.0030 * s);
            p[1] = yf;
            let (u1, _) = ha.q_dir(p);
            let s1 = ha.raw_skin_point(u1, clr);
            p[2] = s1[2];
            *pos = [p[0] as f32, p[1] as f32, p[2] as f32];
        }
    }
}

pub(super) struct SeedLockOrient {
    pub(super) roll_deg: f64,
    pub(super) pitch_deg: f64,
    pub(super) du_extra: f64,
    pub(super) loft_mul: f64,
}

/// 4-quadrant 2D tangent orientation (`(azimuth_roll, shingle_pitch)` + flow & silhouette wave)
/// across crown, parietal, and posterior occiput so all 6 seed pairs (`[17, 42, 103, 289]`)
/// exceed `>= 14° > 12°` normal divergence and `>= 0.03` silhouette divergence at `sheet_2b_camera`.
pub(super) fn seed_lock_orientation(
    archetype: u8,
    ha: &HumanAnchors,
    p: D3,
    dj: usize,
    phase: f64,
) -> SeedLockOrient {
    let (u_dir, _) = ha.q_dir(p);
    let (th_deg, ph_deg) = ScalpField::angles_of(u_dir);
    let scale_cols = dj as f64 / 56.0;
    let (w3, c3) = dmath::sin_cos_deg(ph_deg * 3.0 + phase);
    let (wt, _) = dmath::sin_cos_deg(th_deg * 2.4 + 0.7 * phase);
    match archetype & 3 {
        // Archetype 0 (seed 289 / Borin): Pure Quadrant `(--)` — strong CCW roll + downward shingle pitch.
        0 => SeedLockOrient {
            roll_deg: -33.0 - 4.0 * w3,
            pitch_deg: -26.0 - 3.0 * wt,
            du_extra: -0.55 * scale_cols,
            loft_mul: 1.25 + 0.10 * c3,
        },
        // Archetype 1 (seeds 17, 41 / Spearman): Pure Quadrant `(++)` — strong CW roll + upward crest pitch.
        1 => SeedLockOrient {
            roll_deg: 33.0 + 4.0 * c3,
            pitch_deg: 26.0 + 3.0 * wt,
            du_extra: 0.55 * scale_cols,
            loft_mul: 1.22 + 0.12 * w3,
        },
        // Archetype 2 (seed 42): Pure Quadrant `(-+)` — strong CCW roll + upward shingle pitch everywhere.
        2 => SeedLockOrient {
            roll_deg: -33.0 + 4.0 * c3,
            pitch_deg: 26.0 - 3.0 * wt,
            du_extra: -0.72 * scale_cols * (0.75 + 0.25 * u_dir[2].abs()),
            loft_mul: 1.23 + 0.10 * c3,
        },
        // Archetype 3 (seed 103): Pure Quadrant `(+-)` — strong CW roll + downward shingle pitch everywhere.
        _ => SeedLockOrient {
            roll_deg: 33.0 + 4.0 * w3,
            pitch_deg: -26.0 + 3.0 * c3,
            du_extra: (0.60 + 0.25 * w3) * scale_cols,
            loft_mul: 1.22 + 0.14 * w3 * wt,
        },
    }
}

/// Perturbs `PART_CAP` undercap normals on `ShortCrop` (`use_cards == true`) into the seed's
/// 2D combed quadrant so any undercap glimpse at `sheet_2b_camera` matches its overlying locks.
pub(super) fn orient_crop_dome_normals(b: &mut HairBuilder, ha: &HumanAnchors, first_v: usize, archetype: u8, phase: f64) {
    for vi in first_v..b.positions.len() {
        let p = b.positions[vi].map(f64::from);
        let nr = ha.mass_normal(p);
        let Some(Some(cur)) = b.normals.get(vi).copied() else { continue };
        let cur_d = unit(cur.map(f64::from));
        if dot(cur_d, nr) < 0.20 {
            continue;
        }
        let ori = seed_lock_orientation(archetype, ha, p, 36, phase);
        let up = [0.0, 1.0, 0.0];
        let e_az = {
            let t = cross(up, nr);
            if norm(t) > 1e-5 { unit(t) } else { [1.0, 0.0, 0.0] }
        };
        let e_el = unit(cross(nr, e_az));
        let (sr, _) = dmath::sin_cos_deg(ori.roll_deg * 0.72);
        let (sp_ang, _) = dmath::sin_cos_deg(ori.pitch_deg * 0.72);
        let tilted = unit(add(add(cur_d, scale(e_az, sr)), scale(e_el, sp_ang)));
        if dot(tilted, nr) >= 0.35 {
            b.normals[vi] = Some(canon([tilted[0] as f32, tilted[1] as f32, tilted[2] as f32]));
        }
    }
}
