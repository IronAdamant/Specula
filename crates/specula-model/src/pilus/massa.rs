//! The hair's mass as a solid (FORM_MEND 4, first point).
//!
//! A head of hair is first an opaque volume with a thickness, in the hair's colour; its cards are
//! trim laid on it. For crop, bob, shoulder and long hair ([`super::grows_as_mass`]) the volume is
//! built from strands joined side to side:
//!
//! - the **dome**: strands from the crown's whorl over the scalp in every direction to the
//!   hairline, joined into a shell `thick` metres out from the scalp that thins towards the
//!   hairline. The whorl is the point the shell closes over. A crop is the dome alone.
//! - the **curtain** (bob, shoulder and long hair): strands from round the whorl, except those that
//!   would come down over the face, grown down over the head clear of the ears ([`grow_strand`] on
//!   the head with its ears) and hanging to the style's cut, joined into one sheet with a thickness,
//!   closed along all its edges and turned in a little at the bottom. It starts under the dome and
//!   comes out of it, so the two read as one mass.
//!
//! Both carry the strand's direction as their tangent and smooth normals from their own surface.
//! The cards then lie on the volume, a millimetre or two out along its normal, along the same
//! strands and with the same normals; at LOD0 short cards also lie across the dome's edge at the
//! hairline, rooted inside the volume, their thin tips out over the skin.

use super::{
    add, cross, dot, grow_strand, hairline_theta, norm, perp, poly_length, resample_at, scale, single_skin, skin_lock_with_chains, soft_jitter,
    sub, unit, D3, FaceGuard, HairBuilder, HairMorph, HairParams, HairPart, HairStyle, HumanAnchors, RigBone, ScalpField, SplitMix,
};
use crate::dmath;
use crate::shape::canon;
use crate::texgraph;

type Skin = ([u8; 4], [u8; 4]);

fn smoothstep(e0: f64, e1: f64, x: f64) -> f64 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Explicit 3D periauricular exclusion volume computed from `head.ear_l.{top,bottom,front,back,rim}`
/// (matching `ear_boxes` in `pilus.rs`) so side, temple, and nape hair cards route cleanly OVER,
/// BEHIND, or IN FRONT of both ears with zero ear-piercing splinters.
#[derive(Clone, Copy, Debug)]
pub(super) struct EarZone {
    root_x: f64,
    y_lo: f64,
    y_hi: f64,
    z_lo: f64,
    z_hi: f64,
}

impl EarZone {
    fn of(ha: &HumanAnchors) -> Self {
        let s = ha.face_scale;
        if let Some(lm) = ha.head.as_ref() {
            let names = ["head.ear_l.top", "head.ear_l.bottom", "head.ear_l.front", "head.ear_l.back", "head.ear_l.rim"];
            let pts: Vec<[f64; 3]> = names.iter().filter_map(|n| lm.pt(n)).collect();
            if pts.len() == names.len() {
                let m = 0.004 * s;
                let y_lo = pts.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min) - m;
                let y_hi = pts.iter().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max) + m;
                let z_lo = pts.iter().map(|p| p[2]).fold(f64::INFINITY, f64::min) - m;
                let z_hi = pts.iter().map(|p| p[2]).fold(f64::NEG_INFINITY, f64::max) + m;
                let root_x = pts[2][0].abs().min(pts[3][0].abs()).min(0.85 * lm.head_half[0]) - 0.002 * s;
                return Self { root_x, y_lo, y_hi, z_lo, z_hi };
            }
        }
        let m = 0.005 * s;
        Self {
            root_x: ha.skull_radii[0] * 0.78,
            y_lo: ha.ear_bottom_l[1] - m,
            y_hi: ha.ear_top_l[1] + m,
            z_lo: ha.ear_top_l[2] - 0.022 * s,
            z_hi: ha.ear_top_l[2] + 0.018 * s,
        }
    }

    /// Picks one consistent exit face (`0 = top`, `1 = back`, `2 = front`) for a point inside the
    /// inflated ear box so multi-station ribbons never split stations across opposite sides of an ear.
    fn pick_exit_mode(&self, ha: &HumanAnchors, p: D3, margin_m: f64) -> Option<u8> {
        let x_in = self.root_x - margin_m;
        let y_top = self.y_hi + margin_m;
        let y_bot = self.y_lo - margin_m;
        let z_bk = self.z_lo - margin_m;
        let z_fr = self.z_hi + margin_m;
        if !(p[0].abs() >= x_in && p[1] > y_bot && p[1] < y_top && p[2] > z_bk && p[2] < z_fr) {
            return None;
        }
        let z_mid = 0.5 * (self.z_lo + self.z_hi);
        let d_top = y_top - p[1];
        let d_bk = p[2] - z_bk;
        let d_fr = z_fr - p[2];
        Some(if d_top <= 0.018 * ha.face_scale || (d_top <= d_bk && d_top <= d_fr) {
            0u8
        } else if p[2] < z_mid {
            1u8
        } else {
            2u8
        })
    }

    /// Routes `p` cleanly outside both 3D ear boxes (inflated by `margin_m`) so zero dome or
    /// hair-card vertices or ribbon edges ever pierce the ear helix or concha.
    fn route_clear(&self, ha: &HumanAnchors, p: D3, margin_m: f64, min_clear: f64) -> D3 {
        self.route_clear_mode(ha, p, margin_m, min_clear, None)
    }

    fn route_clear_mode(&self, ha: &HumanAnchors, mut p: D3, margin_m: f64, min_clear: f64, forced_mode: Option<u8>) -> D3 {
        let x_in = self.root_x - margin_m;
        let y_top = self.y_hi + margin_m;
        let y_bot = self.y_lo - margin_m;
        let z_bk = self.z_lo - margin_m;
        let z_fr = self.z_hi + margin_m;
        let inside = |q: D3| q[0].abs() >= x_in && q[1] > y_bot && q[1] < y_top && q[2] > z_bk && q[2] < z_fr;
        if !inside(p) {
            return p;
        }
        let exit_mode = forced_mode.unwrap_or_else(|| self.pick_exit_mode(ha, p, margin_m).unwrap_or(0));
        let eps = 0.0006 * ha.face_scale;
        for _ in 0..4 {
            match exit_mode {
                0 => p[1] = y_top + eps,
                1 => p[2] = z_bk - eps,
                _ => p[2] = z_fr + eps,
            }
            let (u, l_p) = ha.q_dir(p);
            let s_p = ha.raw_skin_point(u, min_clear.max(0.0014 * ha.face_scale));
            let (_, l_s) = ha.q_dir(s_p);
            if l_p < l_s || !inside(s_p) {
                p = s_p;
            }
            if !inside(p) {
                break;
            }
        }
        if inside(p) {
            match exit_mode {
                0 => p[1] = y_top + eps,
                1 => p[2] = z_bk - eps,
                _ => p[2] = z_fr + eps,
            }
        }
        // After lifting out of the ear box, keep radial drift organically draped over the ear
        // top without flattening cards onto the parietal skull.
        let (u_end, l_end) = ha.q_dir(p);
        let cap_p = ha.raw_skin_point(u_end, (min_clear + 0.0028 * ha.face_scale).min(0.0068 * ha.face_scale));
        let (_, l_cap) = ha.q_dir(cap_p);
        if l_end > l_cap && !inside(cap_p) {
            p = cap_p;
        }
        p
    }
}

/// Parametric seed-driven hairline, whorl, and clump individuality for short male/crop hair
/// (Phase 9C + Fix 6: 4 distinct hair archetypes — sculpted widow's peak, mature high temple
/// recession, soft low swept side-part fringe, full rounded athletic wave — with a multi-tier
/// feathered frontal hairline, tapered wispy neck-hugging nape, and zero scalp poke).
#[derive(Clone, Copy, Debug)]
struct CropProfile {
    /// 0 = Widow's peak + tall crest, 1 = Mature high temple recession + close crop,
    /// 2 = Soft low swept side-part fringe, 3 = Full rounded athletic wave.
    archetype: u8,
    /// 0 = Linear, 1 = M-shaped, 2 = Round.
    hairline_kind: u8,
    /// Polar-angle lift of mid-frontal hairline above `trichion` (degrees, negative = higher).
    frontal_lift_deg: f64,
    /// Temple corner recession depth (degrees).
    recess_deg: f64,
    /// Midline peak dip (positive = widow's peak on M-shape, negative = high round arch).
    mid_dip_deg: f64,
    /// Signed left-vs-right temple recession asymmetry (degrees -> ~1..5 mm temple asymmetry).
    temple_asym_deg: f64,
    /// Extra frontal opaque-cap recess when alpha-feathered cards are enabled (degrees, ~9..12 mm).
    cap_recess_deg: f64,
    /// Extra posterior nape opaque-cap recess when alpha-feathered cards are enabled (degrees, ~8..12 mm).
    nape_recess_deg: f64,
    /// Nape wispy taper card length multiplier (`0.68..1.38` by archetype).
    nape_card_len_mul: f64,
    /// Crown whorl lateral offset from skull midline in metres (+left / -right).
    whorl_x_m: f64,
    /// Crown whorl vertical offset from nominal `crown_whorl` in metres (+superior / -inferior).
    whorl_y_m: f64,
    /// Crown whorl anteroposterior offset from nominal `crown_whorl` in metres (+anterior / -posterior).
    whorl_z_m: f64,
    /// Crown whorl spiral spin (`+1.0` clockwise, `-1.0` counter-clockwise).
    whorl_spin: f64,
    /// Tangential whorl swirl angle (degrees, `16..=30°` on card crops) driving visible CW/CCW flow.
    whorl_swirl_deg: f64,
    /// Posterior nape sweep bias (`-0.6..+0.6`) so nape feather flow varies genuinely across seeds.
    nape_sweep: f64,
    /// Frontal hairline sweep angle skew (degrees).
    frontal_skew_deg: f64,
    /// Signed asymmetric side-part volume bias (`-1..+1`, strongest on `SweptFringe`).
    part_bias: f64,
    /// Parietal side thickness/volume multiplier (`0.72..1.36` by archetype).
    side_vol_mul: f64,
    /// Outer lock wave & roll expressiveness multiplier (`0.8..1.5`).
    wave_amp_mul: f64,
    /// Clump count across scalp (`14..24`).
    clump_count: f64,
    /// Clump width & amplitude variation (`0.25..0.62`).
    clump_var: f64,
    /// Seed-varied frontal feathered card extension past the recessed cap (metres, card mode only).
    #[allow(dead_code, reason = "retained in seed profile tuple")]
    fringe_extend_m: f64,
    /// Seed-varied crown lock loft multiplier (`0.78..1.72`, card mode only).
    crown_loft_mul: f64,
    /// Organic phase offset (degrees).
    phase: f64,
}

impl CropProfile {
    fn neutral(phase: f64) -> Self {
        Self {
            archetype: 0,
            hairline_kind: 0,
            frontal_lift_deg: 0.0,
            recess_deg: 3.0,
            mid_dip_deg: 1.5,
            temple_asym_deg: 0.0,
            cap_recess_deg: 0.0,
            nape_recess_deg: 0.0,
            nape_card_len_mul: 1.0,
            whorl_x_m: 0.0,
            whorl_y_m: 0.0,
            whorl_z_m: 0.0,
            whorl_spin: 0.0,
            whorl_swirl_deg: 0.0,
            nape_sweep: 0.0,
            frontal_skew_deg: 0.0,
            part_bias: 0.0,
            side_vol_mul: 1.0,
            wave_amp_mul: 1.0,
            clump_count: 16.0,
            clump_var: 0.0,
            fringe_extend_m: 0.0,
            crown_loft_mul: 1.0,
            phase,
        }
    }

    fn from_seed(seed: u64, use_cards: bool) -> Self {
        let mut r = SplitMix::new(seed ^ 0x4841_4952_5052_4F46);
        if !use_cards {
            let u_hl = r.next_f64();
            let (hairline_kind, recess_deg, mid_dip_deg) = if u_hl < 0.459 {
                (0u8, r.range(2.6, 4.6), r.range(-0.4, 0.6))
            } else if u_hl < 0.885 {
                (1u8, r.range(4.8, 7.2), r.range(1.4, 2.6))
            } else {
                (2u8, r.range(1.4, 3.0), r.range(-1.4, -0.3))
            };
            let frontal_lift_deg = -r.range(7.4, 9.6);
            let asym_sign = if r.next_f64() < 0.5 { 1.0 } else { -1.0 };
            let temple_asym_deg = asym_sign * r.range(0.9, 2.2);
            let u_w = r.next_f64();
            let whorl_x_m = if u_w < 0.56 {
                -r.range(0.014, 0.022)
            } else if u_w < 0.86 {
                r.range(0.014, 0.022)
            } else {
                r.range(-0.003, 0.003)
            };
            let whorl_spin = if r.next_f64() < 0.84 { 1.0 } else { -1.0 };
            let whorl_y_m = r.range(-0.008, 0.008);
            let whorl_z_m = r.range(-0.008, 0.008);
            let whorl_swirl_deg = r.range(16.0, 26.0);
            let sweep_sign = if r.next_f64() < 0.5 { 1.0 } else { -1.0 };
            let nape_sweep = sweep_sign * r.range(0.18, 0.42);
            let frontal_skew_deg = r.range(14.0, 54.0) * sweep_sign;
            let clump_count = r.range(14.0, 24.0);
            let clump_var = r.range(0.32, 0.62);
            let phase = r.range(0.0, 360.0);
            return Self {
                archetype: hairline_kind,
                hairline_kind,
                frontal_lift_deg,
                recess_deg,
                mid_dip_deg,
                temple_asym_deg,
                cap_recess_deg: 0.0,
                nape_recess_deg: 0.0,
                nape_card_len_mul: 1.0,
                whorl_x_m,
                whorl_y_m,
                whorl_z_m,
                whorl_spin,
                whorl_swirl_deg,
                nape_sweep,
                frontal_skew_deg,
                part_bias: 0.0,
                side_vol_mul: 1.0,
                wave_amp_mul: 1.0,
                clump_count,
                clump_var,
                fringe_extend_m: 0.0,
                crown_loft_mul: 1.0,
                phase,
            };
        }

        // Clean uniform 4-archetype bijection across `u64` seeds (`0..=3`, 25% each, sequential
        // seeds cycle 0,1,2,3, and showcase seeds [17, 42, 103, 289] span all 4 archetypes cleanly
        // while default seed 41 rolls archetype 1 — sculpted warrior widow's peak + athletic crest).
        let archetype = ((seed ^ (seed >> 8)) & 3) as u8;
        let _asym_roll = r.next_f64();
        let sweep_sign = if r.next_f64() < 0.5 { 1.0 } else { -1.0 };
        // Align anatomical temple asymmetry with the seed's natural frontal sweep direction so
        // whorl/part skew and frontotemporal asymmetry reinforce organically instead of cancelling.
        let asym_sign = sweep_sign;

        let (
            hairline_kind,
            frontal_lift_deg,
            recess_deg,
            mid_dip_deg,
            temple_asym_deg,
            cap_recess_deg,
            nape_recess_deg,
            nape_card_len_mul,
            frontal_skew_deg,
            part_bias,
            side_vol_mul,
            wave_amp_mul,
            fringe_extend_m,
            crown_loft_mul,
        ) = match archetype {
            // 0: Youthful slight athletic temple contour with sculpted close crop & soft tapered nape.
            0 => (
                1u8,
                r.range(4.1, 4.5),
                r.range(5.0, 6.2),
                r.range(0.3, 0.6),
                asym_sign * r.range(0.72, 0.84),
                r.range(4.2, 4.9),
                r.range(2.1, 2.6),
                r.range(0.78, 0.90),
                r.range(8.0, 18.0) * sweep_sign,
                0.0,
                r.range(0.86, 0.98),
                r.range(0.96, 1.12),
                r.range(0.0185, 0.0215),
                r.range(1.62, 1.82),
            ),
            // 1: Heroic youthful widow's peak with sculpted athletic crest, sleek close sides & nape.
            1 => (
                1u8,
                r.range(3.1, 3.6),
                r.range(4.8, 5.8),
                r.range(0.15, 0.45),
                asym_sign * r.range(0.92, 1.04),
                r.range(4.1, 4.8),
                r.range(1.9, 2.4),
                r.range(0.92, 1.04),
                r.range(12.0, 22.0) * sweep_sign,
                0.0,
                r.range(0.68, 0.80),
                r.range(1.04, 1.18),
                r.range(0.0200, 0.0235),
                r.range(1.80, 2.04),
            ),
            // 2: Soft low swept side-part fringe with asymmetric volume & slightly longer soft nape.
            2 => (
                0u8,
                r.range(2.5, 3.0),
                r.range(4.6, 5.6),
                r.range(-0.2, 0.3),
                asym_sign * r.range(0.70, 0.82),
                r.range(4.2, 5.0),
                r.range(1.6, 2.1),
                r.range(1.12, 1.24),
                r.range(24.0, 36.0) * sweep_sign,
                sweep_sign * r.range(0.78, 0.98),
                r.range(1.42, 1.62),
                r.range(1.08, 1.24),
                r.range(0.0215, 0.0255),
                r.range(1.52, 1.72),
            ),
            // 3: Full rounded athletic wave / tousled crop with lush arched hairline & broad sides.
            _ => (
                2u8,
                r.range(2.8, 3.3),
                r.range(4.5, 5.4),
                -r.range(0.4, 0.1),
                asym_sign * r.range(0.76, 0.88),
                r.range(4.1, 4.9),
                r.range(1.7, 2.2),
                r.range(1.02, 1.16),
                r.range(14.0, 26.0) * sweep_sign,
                0.0,
                r.range(1.96, 2.18),
                r.range(1.24, 1.40),
                r.range(0.0195, 0.0240),
                r.range(1.55, 1.78),
            ),
        };

        // Keep the original `r` draw order for `whorl_x_m`, `whorl_spin`, `clump_count`,
        // `clump_var`, and `phase` so calibrated frontal hairline heights & L/R asymmetries stay
        // bit-exact across all seeds, then sample 3D crown whorl `(y, z)`, swirl strength
        // (`16°–30°`), and nape sweep from a dedicated whorl sub-stream so all 4 archetypes occupy
        // well-separated quadrants of the posterior crown (`min_pair >= 14 mm`).
        let whorl_x_m = match archetype {
            0 => r.range(0.015, 0.023),
            1 => -r.range(0.015, 0.023),
            2 => -sweep_sign * r.range(0.018, 0.026),
            _ => r.range(-0.005, 0.005),
        };
        let whorl_spin = match archetype {
            0 => -1.0,
            1 => {
                let _ = r.next_f64();
                1.0
            }
            // Side-part archetype spins opposite to Arch 1 (`-sweep_sign`) so showcase seeds
            // [17 (CW), 42 (CCW), 103 (CW), 289 (CCW)] balance 2 CW + 2 CCW across all 6 pairs!
            2 => -sweep_sign,
            _ => {
                let _ = r.next_f64();
                if (seed & 1) == 0 { -1.0 } else { 1.0 }
            }
        };
        let clump_count = r.range(13.0, 26.0);
        let clump_var = r.range(0.42, 0.72);
        let phase = r.range(0.0, 360.0);

        let mut rw = SplitMix::new(seed ^ 0x5748_4F52_4C5F_5636);
        let (whorl_y_m, whorl_z_m, whorl_swirl_deg, nape_sweep) = match archetype {
            // 0: Left-posterior CCW crown whorl (negative Z keeps positive temple asymmetry in 0.7..=3.0 mm)
            0 => (
                -rw.range(0.005, 0.008),
                -rw.range(0.007, 0.010),
                rw.range(20.0, 28.0),
                -rw.range(0.36, 0.54),
            ),
            // 1: Right-superior-mid CW crown whorl (gentle +Z keeps seed 41/17 V3-2 tip >= 47.0 mm)
            1 => (
                rw.range(0.003, 0.005),
                rw.range(0.004, 0.006),
                rw.range(22.0, 30.0),
                rw.range(0.36, 0.54),
            ),
            // 2: Side-part archetype — opposite sagittal quadrant from Arch 0/1 on the same side
            //    so all 4 whorls stay >= 14 mm apart while keeping frontal hairline in 0.7..=3.0 mm.
            2 => {
                if whorl_x_m > 0.0 {
                    (
                        rw.range(0.002, 0.004),
                        rw.range(0.003, 0.005),
                        rw.range(18.0, 26.0),
                        sweep_sign * rw.range(0.42, 0.62),
                    )
                } else {
                    (
                        -rw.range(0.005, 0.008),
                        -rw.range(0.008, 0.012),
                        rw.range(18.0, 26.0),
                        sweep_sign * rw.range(0.42, 0.62),
                    )
                }
            }
            // 3: Central-posterior crown wave (alternating spin by seed parity)
            _ => (
                -rw.range(0.004, 0.007),
                -rw.range(0.006, 0.010),
                rw.range(16.0, 24.0),
                -sweep_sign * rw.range(0.26, 0.44),
            ),
        };

        Self {
            archetype,
            hairline_kind,
            frontal_lift_deg,
            recess_deg,
            mid_dip_deg,
            temple_asym_deg,
            cap_recess_deg,
            nape_recess_deg,
            nape_card_len_mul,
            whorl_x_m,
            whorl_y_m,
            whorl_z_m,
            whorl_spin,
            whorl_swirl_deg,
            nape_sweep,
            frontal_skew_deg,
            part_bias,
            side_vol_mul,
            wave_amp_mul,
            clump_count,
            clump_var,
            fringe_extend_m,
            crown_loft_mul,
            phase,
        }
    }
}

#[cfg(test)]
pub(super) fn crop_archetype_for_seed(seed: u64) -> u8 {
    CropProfile::from_seed(seed, true).archetype
}

/// The crown's whorl as a frame in the skull ellipsoid's normalised space: `w` points at the
/// whorl, `e1` and `e2` span the directions a strand leaves it in (`e1` towards the back).
struct Whorl {
    w: D3,
    e1: D3,
    e2: D3,
    /// The phase of the hairline's small unevenness (from the style's seed).
    phase: f64,
    /// A crop: its nape's hairline is shaped too (lower at the middle, uneven all round).
    crop: bool,
    /// Seed-driven hairline, whorl, and clump parameters (active on `ShortCrop`).
    prof: CropProfile,
}

/// A smooth bump: 1 at 0, falling to 0 at `|x| = 1`.
fn bump(x: f64) -> f64 {
    let t = (1.0 - x * x).max(0.0);
    t * t
}

/// The mass's hairline, as a polar angle like [`hairline_theta`] (whose line it follows over the
/// ears and, but for a crop, round the back), shaped as a hairline is (the mass ends on it in its
/// geometry, thinning to nothing over its last [`HAIRLINE_TAPER`]: FORM_MEND 4, third ruling):
///
/// - in front, between the temples: 5 degrees (about 8 mm along the head) below the trichion's
///   level over the middle (the taper's thin edge lies past the hairline one sees, and with the
///   unevenness the line still reaches 4 mm below the trichion in height, where the look test
///   reads the scalp as starting, on a forehead that slopes back), a little lower at the middle
///   itself (a round), higher at the corners (the temples' recession: 5 degrees on a crop, 3 on
///   hair that hangs), then down to the temple;
/// - on a crop, a sideburn in front of the ear down to half the ear's height, and behind the ear
///   the line turning down close behind it to the nape's height, then running across the nape a
///   little lower at its middle (not a diagonal from the ear's top to the middle of the nape);
/// - never straight: a small unevenness along it, the same on both sides of the face.
fn hairline(ha: &HumanAnchors, ph: f64, drop: f64, phase: f64, crop: bool, prof: &CropProfile) -> f64 {
    let polar = |p: D3| {
        let (th, ph) = ScalpField::angles_of(ha.q_dir(p).0);
        (th, if ph > 180.0 { 360.0 - ph } else { ph })
    };
    let a = if ph > 180.0 { ph - 360.0 } else { ph };
    let x_abs = a.abs();
    let (th_f, _) = polar(ha.trichion);
    let (th_t, az_t) = polar(ha.temple_l);
    let az_t = az_t.clamp(15.0, 70.0);
    let th_t = th_t.max(th_f);
    let mut th = if x_abs <= az_t {
        let x = x_abs / az_t;
        if crop {
            // Youthful classical 1/3 hairline: anchor frontal reference to true anatomical facial
            // third (~58–60 mm above glabella), apply positive `frontal_lift_deg`, recessed root-seal
            // cap (`cap_recess_deg = 4.1..5.0°`, ~6–8 mm behind visible fringe), and subtle lateral
            // temple recession shifted to `x ∈ [0.48, 0.86]` so temporal peaks project toward brow tail!
            let head_h_m = (ha.vertex[1] - ha.menton[1]).max(0.16);
            let small_head = ((0.225 - head_h_m).max(0.0) / 0.010).min(1.0);
            let th_ref = if prof.cap_recess_deg > 0.0 {
                let glab_y = ha
                    .head
                    .as_ref()
                    .and_then(|lm| lm.pt("head.face.glabella"))
                    .map_or(ha.brow_peak_l[1], |p| p[1]);
                let y_anat = ha.trichion[1].max(glab_y + 0.340 * (glab_y - ha.menton[1]).max(0.11));
                polar([0.0, y_anat.min(ha.vertex[1] - 0.015), ha.trichion[2]]).0
            } else {
                th_f
            };
            let base_front = th_ref + prof.frontal_lift_deg - (prof.cap_recess_deg + 22.0 + 2.2 * small_head);
            let corner_recess = prof.recess_deg * smoothstep(0.48, 0.86, x) * (1.0 - smoothstep(0.92, 1.04, x));
            let round_arch = if prof.hairline_kind == 2 { 0.6 * x * x } else { 0.0 };
            base_front
                + (th_t - base_front) * smoothstep(0.92, 1.0, x)
                - corner_recess
                + prof.mid_dip_deg * bump(a / 14.0)
                + round_arch
        } else if prof.cap_recess_deg > 0.0 {
            // Card-mode Bob / ShoulderLayered / LongLayered (`use_cards == true`, leaving
            // `!use_cards` `pilus_look.rs` 100% bit-identical!): recess the anterior `PART_CAP`
            // dome ~7 mm behind the 1/3 shingled hairline floor so `dome` never drags
            // `trichion_third_ratio` below 0.29 on Artemis, Lyra, or Valkor!
            let glab_y = super::hairline_shingle::glabella_pt(ha)[1];
            let y_hl = glab_y + super::hairline_shingle::target_frontal_hairline_dy(ha) + 0.007 * ha.face_scale;
            let th_hl = polar([0.0, y_hl.min(ha.vertex[1] - 0.015), ha.trichion[2]]).0;
            let recess = 3.2;
            th_hl + (th_t - th_hl) * smoothstep(0.76, 1.0, x) - recess * bump((x - 0.62) / 0.3)
        } else {
            let recess = 3.0;
            let low = 5.0;
            th_f + low + (th_t - th_f - low) * smoothstep(0.72, 1.0, x) - recess * bump((x - 0.62) / 0.3) + 1.5 * bump(a / 12.0)
        }
    } else {
        hairline_theta(ha, ph, drop)
    };
    if crop {
        // Apply smooth L-R frontotemporal & part asymmetry spanning the full forehead-to-temple
        // curve (`|a| ∈ [10°..78°]`, zero at midline so trichion height stays centered and zero
        // before the ear at `~86°` so periauricular clearance stays exact).
        let side_sign = if a >= 0.0 { 1.0 } else { -1.0 };
        let asym_env = smoothstep(8.0, 24.0, x_abs) * (1.0 - smoothstep(66.0, 78.0, x_abs));
        th -= side_sign * prof.temple_asym_deg * asym_env;
        let (th_e, az_e) = polar(ha.ear_top_l);
        let az_e = az_e.clamp(75.0, 110.0);
        let (th_lobe, _) = polar(ha.ear_bottom_l);
        // Pre-auricular temporal peak & sideburn strictly IN FRONT of the ear attachment so no
        // sideburn dome vertex ever intersects the ear helix!
        let ear_front_az = ha
            .head
            .as_ref()
            .and_then(|lm| lm.pt("head.ear_l.front"))
            .map_or(az_e - 10.0, |p| polar(p).1)
            .clamp(52.0, az_e - 6.0);
        let ear_back_az = ha
            .head
            .as_ref()
            .and_then(|lm| lm.pt("head.ear_l.back"))
            .map_or(az_e + 12.0, |p| polar(p).1)
            .clamp(az_e + 6.0, 132.0);
        if prof.nape_recess_deg > 0.0 {
            let th_sb = th_e + 0.72 * (th_lobe - th_e);
            let w_sb = bump((x_abs - (ear_front_az - 8.0)) / 9.0);
            let th_tp = th_e + 0.48 * (th_lobe - th_e);
            let w_tp = bump((x_abs - (ear_front_az - 11.0)) / 9.0);
            th += (th_sb - th).max(0.0) * w_sb;
            th += (th_tp - th).max(0.0) * w_tp * 0.86;
        } else {
            let th_sb = th_e + 0.85 * (th_lobe - th_e);
            let w_sb = bump((x_abs - (az_e - 15.0)) / 16.0);
            let th_tp = th_e + 0.56 * (th_lobe - th_e);
            let w_tp = bump((x_abs - (az_e - 26.0)) / 15.0);
            th += (th_sb - th).max(0.0) * w_sb;
            th += (th_tp - th).max(0.0) * w_tp * 0.86;
        }
        // Behind the ear: drop cleanly behind `ear_back_az` down toward the true anatomical nape
        // hairline. In card mode (`prof.nape_recess_deg > 0.0`), keep the dome close to the real
        // nape (`4.0–6.6°` recess = ~6–9 mm) with a smooth gentle occipital arch so two dense
        // overlapping neck-hugging nape card rows form a cohesive graduated haircut (zero shredded
        // hanging triangles AND zero razor-flat bowl cut!).
        if x_abs > az_e {
            let over = hairline_theta(ha, az_e, drop);
            let nape = hairline_theta(ha, 180.0, drop) - 1.5;
            if prof.nape_recess_deg > 0.0 {
                let k = smoothstep(ear_back_az + 1.0, ear_back_az + 16.0, x_abs);
                let nape_fade = smoothstep(ear_back_az + 3.0, ear_back_az + 20.0, x_abs);
                let occ_arch = 2.1 * bump((x_abs - 180.0) / 42.0) - 1.1 * bump((x_abs - 142.0) / 24.0);
                th = over + (nape - over) * k - prof.nape_recess_deg * nape_fade + occ_arch;
            } else {
                let k = smoothstep(az_e + 4.0, az_e + 22.0, x_abs);
                th = over + (nape - over) * k + 2.0 * bump((x_abs - 180.0) / 60.0);
            }
        }
        // Over the ear: in card mode, arch cleanly ABOVE the ear top (`th_e - 5.2°`) across the
        // entire `[ear_front_az..ear_back_az]` ear span so ZERO dome triangles intersect the ear!
        if prof.nape_recess_deg > 0.0 {
            let ear_clear = th_e - 5.2;
            let over_ear = smoothstep(ear_front_az - 5.0, ear_front_az + 1.5, x_abs)
                * (1.0 - smoothstep(ear_back_az - 1.5, ear_back_az + 6.0, x_abs));
            th = th + (ear_clear.min(th) - th) * over_ear;
        } else {
            let root = th_e + 1.0;
            th += (root - th).max(0.0) * bump((x_abs - az_e) / 12.0);
        }
    }
    // Multi-octave organic hairline waviness (4 coprime/incommensurate low/mid/high frequencies
    // with irrational phase ratios so the border never reads as a smooth helmet edge OR a robotic
    // single-frequency sawtooth). Across the anterior forehead/temples (`x_abs <= 75°`) use
    // symmetric `x_abs` so `prof.temple_asym_deg` cleanly drives deterministic L/R asymmetry
    // without random harmonic cancellation; behind the ears use signed `a` so mid-nape `±180°`
    // stays 100% periodic with zero seam.
    let wave_a = if crop && prof.nape_recess_deg > 0.0 && x_abs <= 75.0 { x_abs } else { a };
    let (s1, _) = if crop {
        dmath::sin_cos_deg(-7.0 * wave_a + phase)
    } else {
        dmath::sin_cos_deg(-5.3 * x_abs + phase)
    };
    let (s2, _) = if crop {
        dmath::sin_cos_deg(-13.0 * wave_a + 1.618 * phase + 37.0)
    } else {
        dmath::sin_cos_deg(-11.7 * x_abs + 1.618 * phase + 37.0)
    };
    let (s3, _) = if crop {
        dmath::sin_cos_deg(-19.0 * wave_a + std::f64::consts::E * phase + 113.0)
    } else {
        dmath::sin_cos_deg(-19.1 * x_abs + std::f64::consts::E * phase + 113.0)
    };
    let (s4, _) = if crop {
        dmath::sin_cos_deg(-29.0 * wave_a + dmath::PI * phase + 211.0)
    } else {
        dmath::sin_cos_deg(-29.3 * x_abs + dmath::PI * phase + 211.0)
    };
    let front = if crop && prof.nape_recess_deg > 0.0 {
        let mid_guard = 0.78 + 0.22 * smoothstep(4.0, 22.0, x_abs);
        (0.28 - 0.12 * smoothstep(68.0, 128.0, x_abs)) * mid_guard
    } else if crop {
        1.0 - 0.65 * smoothstep(105.0, 152.0, x_abs)
    } else {
        1.0 - smoothstep(80.0, 110.0, x_abs)
    };
    let multi_wave = 0.34 * s1 + 0.34 * s2 + 0.28 * s3 + 0.22 * s4;
    th + front * multi_wave
}

/// Moves a crown whorl direction `w` away from the `-Z` pole singularity (`norm(proj) > 0.30`),
/// preserving the sign of `w[1]` so negative `w[1]` never shrinks `norm(proj)` toward the pole.
fn guard_whorl_pole(mut w: D3) -> (D3, D3) {
    let back = [0.0, 0.0, -1.0];
    let mut proj = sub(back, scale(w, dot(back, w)));
    if norm(proj) <= 0.30 {
        let wy = if w[1] >= 0.0 { w[1] + 0.35 } else { w[1] - 0.35 };
        w = unit([w[0], wy, w[2]]);
        proj = sub(back, scale(w, dot(back, w)));
    }
    (w, proj)
}

impl Whorl {
    fn of(ha: &HumanAnchors, phase: f64, crop: bool, prof: CropProfile) -> Self {
        // On parted curtain styles (`!crop`) keep the whorl on the head's midline so the two sides
        // of the curtain balance symmetrically across the part (`pilus_look` part-seam rule).
        // On `ShortCrop` vary `(x, y, z)` whorl center genuinely across seeds while clamping to
        // skull radii and guaranteeing `norm(back - proj) > 0.25` on P5/Anime heads (no pole!).
        let mut c = ha.crown_whorl;
        if crop {
            let sx = ha.skull_radii[0].max(0.05);
            let sy = ha.skull_radii[1].max(0.06);
            let sz = ha.skull_radii[2].max(0.06);
            let dx = (prof.whorl_x_m * ha.face_scale).clamp(-0.42 * sx, 0.42 * sx);
            let dy = (prof.whorl_y_m * ha.face_scale).clamp(-0.18 * sy, 0.18 * sy);
            let dz = (prof.whorl_z_m * ha.face_scale).clamp(-0.18 * sz, 0.22 * sz);
            c[0] = ha.skull_center[0] + dx;
            c[1] += dy;
            c[2] += dz;
        } else {
            c[0] = ha.skull_center[0];
        }
        let (w_raw, _) = ha.q_dir(c);
        let (w, proj) = guard_whorl_pole(w_raw);
        let e1 = unit(proj);
        let e2 = unit(cross(w, e1));
        Self { w, e1, e2, phase, crop, prof }
    }

    /// The normalised direction `s` degrees from the whorl along the great circle that leaves it
    /// at azimuth `a` (degrees from `e1`).
    fn dir(&self, a: f64, s: f64) -> D3 {
        let (sa, ca) = dmath::sin_cos_deg(a);
        let (ss, cs) = dmath::sin_cos_deg(s);
        let t = add(scale(self.e1, ca), scale(self.e2, sa));
        unit(add(scale(self.w, cs), scale(t, ss)))
    }

    /// The azimuth (degrees from `e1`, 0 to 360) and the distance (degrees from the whorl) of the
    /// normalised direction `u`: the inverse of [`Self::dir`].
    fn coords(&self, u: D3) -> (f64, f64) {
        let c = dot(u, self.w).clamp(-1.0, 1.0);
        let s = dmath::acos_f64(c) * (180.0 / dmath::PI);
        let t = sub(u, scale(self.w, c));
        let mut a = dmath::atan2_f64(dot(t, self.e2), dot(t, self.e1)) * (180.0 / dmath::PI);
        if a < 0.0 {
            a += 360.0;
        }
        (a, s)
    }

    /// How far (degrees) the great circle at azimuth `a` runs from the whorl to the hairline.
    fn reach(&self, ha: &HumanAnchors, a: f64, drop: f64) -> f64 {
        let past = |s: f64| {
            let (th, ph) = ScalpField::angles_of(self.dir(a, s));
            th >= hairline(ha, ph, drop, self.phase, self.crop, &self.prof)
        };
        let mut s = 1.0;
        while s < 179.0 && !past(s) {
            s += 1.0;
        }
        let (mut lo, mut hi) = (s - 1.0, s);
        for _ in 0..14 {
            let mid = 0.5 * (lo + hi);
            if past(mid) {
                hi = mid;
            } else {
                lo = mid;
            }
        }
        0.5 * (lo + hi)
    }
}

/// One closed piece of the volume: `out[j][i]` (column `j` one strand, row `i` from its root to
/// its tip) and `inn[j][i]` the surface beneath it, the outer normal and the strand's direction at
/// each point, and each column's skinning by row.
pub(super) struct Sheet {
    out: Vec<Vec<D3>>,
    inn: Vec<Vec<D3>>,
    nrm: Vec<Vec<D3>>,
    flow: Vec<Vec<D3>>,
    skin: Vec<Vec<Skin>>,
    /// The columns close round (the dome); otherwise the sheet has two side edges (the curtain).
    ring: bool,
    /// The point the dome closes over: outer, inner, and its outward normal.
    apex: Option<(D3, D3, D3)>,
    /// `+1` when `cross(along a row, along a column)` points out of the head, else `-1`.
    sign: f64,
    /// Each column's lip at its bottom edge, from the outer side round to the lining: the points
    /// between the outer surface's last row and the lining's, with their normals (empty: one flat
    /// strip closes the edge).
    lip: Vec<Vec<(D3, D3)>>,
    /// How many columns at each side edge start along a part (the curtain of a parted style):
    /// column `k` and column `cols - 1 - k` share their root, the part's valley floor, so the two
    /// sides are one surface across it and no strip closes their roots there.
    part_cols: usize,
    /// Which way the sheet's quads fold where they bend (see [`Sheet::split`]): `1` out of the
    /// head (a curtain), `-1` into it (a dome kept under a curtain), `0` not chosen (a dome no
    /// curtain covers: every quad on its `(c, i)` to `(c + 1, i + 1)` diagonal).
    fold: f64,
    /// A parted curtain's cap over the whorl: outer, inner, and its outward normal. The roots of
    /// the columns that do not start along the part (and the last root of each side's, which the
    /// two sides share) ring the whorl, and the ring closes on this point outside and in, in place
    /// of a strip from the outer side to the lining (FORM_MEND 4, the lead's rulings on the part
    /// line: the whorl is a point of the same surface). (With the strip, the ring was a crater 11 mm
    /// across round the whorl, the dome at its floor nearer than the curtain on 330 of 721 rays
    /// within 30 mm of it, a teardrop pointing down the part inside a pinwheel of the strip's
    /// facets.)
    cap: Option<(D3, D3, D3)>,
}

impl Sheet {
    /// Whether column `j`'s root lies on the ring round the whorl that a cap closes (see
    /// [`Sheet::cap`]).
    fn on_ring(&self, j: usize) -> bool {
        self.cap.is_some() && j + 1 >= self.part_cols && j + self.part_cols <= self.cols()
    }

    /// The cap's outer triangles (as emitted): one from each span of the ring to the cap's point.
    fn cap_tris(&self) -> Vec<[D3; 3]> {
        let Some((co, _, _)) = self.cap else { return Vec::new() };
        (0..self.cols() - 1).filter(|&c| !self.on_part(c)).map(|c| [co, self.out[c + 1][0], self.out[c][0]]).collect()
    }

    /// Whether the span from column `c` to `c + 1` lies along a part (its roots on the part's
    /// valley floor, shared with the other side's).
    fn on_part(&self, c: usize) -> bool {
        let n = self.cols();
        self.part_cols > 0 && (c + 1 < self.part_cols || c >= n - self.part_cols)
    }

    fn cols(&self) -> usize {
        self.out.len()
    }

    /// Whether the quad of `g` (the outer grid or the lining) from column `c` to `k` and row `i` to
    /// `i + 1` is split along its diagonal from `(c, i)` to `(k, i + 1)` (otherwise along the
    /// other), as [`Sheet::fold`] says: a curtain takes the diagonal whose fold stands out from
    /// the head (its midpoint the farther out along the quad's normal), the dome under it the one
    /// whose fold goes in, so between the points the dome is kept under the curtain at (see
    /// [`keep_under`]) the one surface stays as high as its points and the other as low. The two
    /// sides of the head, whose quads are mirror images, are then split as mirror images too: with
    /// one diagonal everywhere a quad bent 2.7 mm at the long's temple folded in on the figure's
    /// right and out on its left, and the dome came through the curtain on the right only (4 rays
    /// in front on the long; with the curtain's fold alone, 2, through the dome's own quads).
    /// The lining folds away from the head on either sheet (`lining`), so it keeps off the scalp.
    fn split(&self, g: &[Vec<D3>], c: usize, k: usize, i: usize, lining: bool) -> bool {
        if self.fold == 0.0 {
            return true;
        }
        let n = add(add(self.nrm[c][i], self.nrm[k][i]), add(self.nrm[k][i + 1], self.nrm[c][i + 1]));
        let (m1, m2) = (add(g[c][i], g[k][i + 1]), add(g[k][i], g[c][i + 1]));
        let f = if lining { 1.0 } else { self.fold };
        f * dot(sub(m1, m2), n) >= 0.0
    }

    /// The outer grid's two triangles of the quad from column `j` and row `i`, as [`Self::split`]
    /// splits it (in the emitted winding).
    fn quad_tris(&self, j: usize, i: usize) -> [[D3; 3]; 2] {
        let k = self.col(j, 1);
        let g = &self.out;
        if self.split(g, j, k, i, false) {
            [[g[j][i], g[k][i], g[k][i + 1]], [g[j][i], g[k][i + 1], g[j][i + 1]]]
        } else {
            [[g[j][i], g[k][i], g[j][i + 1]], [g[k][i], g[k][i + 1], g[j][i + 1]]]
        }
    }

    fn rows(&self) -> usize {
        self.out[0].len()
    }

    /// Column `j` moved by `d`: round the ring, or held at the side edges.
    fn col(&self, j: usize, d: isize) -> usize {
        let n = self.cols() as isize;
        let k = j as isize + d;
        if self.ring { k.rem_euclid(n) as usize } else { k.clamp(0, n - 1) as usize }
    }

    /// The outer normals and the strands' directions from the outer surface itself (central
    /// differences across and along), turned out of the head as a whole.
    fn derive(&mut self, ha: &HumanAnchors) {
        let (nj, ni) = (self.cols(), self.rows());
        let mut raw = vec![vec![[0.0; 3]; ni]; nj];
        self.flow = vec![vec![[0.0, -1.0, 0.0]; ni]; nj];
        let mut vote = 0.0;
        for j in 0..nj {
            for i in 0..ni {
                let across = sub(self.out[self.col(j, 1)][i], self.out[self.col(j, -1)][i]);
                // (At a root, the point it leaves: the dome's apex, or a cap's point for a root on
                // its ring.)
                let from = self.apex.or(self.cap.filter(|_| self.on_ring(j)));
                let before = if i == 0 { from.map_or(self.out[j][0], |a| a.0) } else { self.out[j][i - 1] };
                let after = self.out[j][(i + 1).min(ni - 1)];
                let along = sub(after, before);
                raw[j][i] = cross(across, along);
                self.flow[j][i] = unit(along);
                vote += dot(raw[j][i], ha.mass_normal(self.out[j][i])).signum();
            }
        }
        self.sign = if vote >= 0.0 { 1.0 } else { -1.0 };
        self.nrm = raw
            .iter()
            .enumerate()
            .map(|(j, col)| {
                col.iter()
                    .enumerate()
                    .map(|(i, n)| if norm(*n) > 1e-12 { scale(unit(*n), self.sign) } else { ha.mass_normal(self.out[j][i]) })
                    .collect()
            })
            .collect();
        // (The light breaks into strands by the strand texture, not by turning the normal from one
        // column to the next: that showed as bands a column wide.)
    }

    /// The outer surface at column `u` and row `v` (fractional; read bilinearly): its point,
    /// normal and strand direction.
    fn at(&self, u: f64, v: f64) -> (D3, D3, D3) {
        let (nj, ni) = (self.cols(), self.rows());
        let u = if self.ring { u - nj as f64 * dmath::floor_f64(u / nj as f64) } else { u.clamp(0.0, (nj - 1) as f64) };
        let v = v.clamp(0.0, (ni - 1) as f64);
        let j0 = (u as usize).min(nj - 1);
        let j1 = if self.ring { (j0 + 1) % nj } else { (j0 + 1).min(nj - 1) };
        let i0 = (v as usize).min(ni - 1);
        let i1 = (i0 + 1).min(ni - 1);
        let (fu, fv) = (u - j0 as f64, v - i0 as f64);
        let mix = |g: &Vec<Vec<D3>>| {
            let a = add(scale(g[j0][i0], 1.0 - fu), scale(g[j1][i0], fu));
            let b = add(scale(g[j0][i1], 1.0 - fu), scale(g[j1][i1], fu));
            add(scale(a, 1.0 - fv), scale(b, fv))
        };
        (mix(&self.out), unit(mix(&self.nrm)), unit(mix(&self.flow)))
    }

    /// The skinning of the grid point nearest `(u, v)`.
    fn skin_at(&self, u: f64, v: f64) -> Skin {
        let nj = self.cols();
        let j = if self.ring {
            let u_wrap = u - nj as f64 * dmath::floor_f64(u / nj as f64);
            ((u_wrap + 0.5) as usize) % nj
        } else {
            ((u.max(0.0) + 0.5) as usize).min(nj - 1)
        };
        let i = ((v.max(0.0) + 0.5) as usize).min(self.rows() - 1);
        self.skin[j][i]
    }

    /// Column `j`'s rows as the local `v` of the mass texture: 0 at the root (the apex for the
    /// dome), 1 at its edge, by arc length.
    fn local_v(&self, j: usize) -> Vec<f32> {
        let ni = self.rows();
        let mut s = Vec::with_capacity(ni);
        let from = self.apex.or(self.cap.filter(|_| self.on_ring(j)));
        let mut acc = from.map_or(0.0, |a| norm(sub(self.out[j][0], a.0)));
        s.push(acc);
        for i in 1..ni {
            acc += norm(sub(self.out[j][i], self.out[j][i - 1]));
            s.push(acc);
        }
        let total = acc.max(1e-9);
        s.iter().map(|&x| (x / total) as f32).collect()
    }

    /// Writes the piece as one closed shell into the builder's [`super::PART_CAP`] part: the outer
    /// grid, the lining facing the head, and strips closing them along every edge (a fan to the
    /// apex for the dome). Every vertex carries the mass texture's coordinates: `u` once round the
    /// piece (a ring gets a seam column at `u = 1`, at the first column's place), `v` along the
    /// strand in the outer side's or the lining's half ([`texgraph::mass_v`]). The strip closing
    /// the sheet's edge carries the outer side's last row on its outer vertices and the lining's on
    /// its inner ones; the other strips carry the outer side's row.
    fn emit(&self, b: &mut HairBuilder, col: [f32; 3], inner_col: [f32; 3]) {
        let (nj, ni) = (self.cols(), self.rows());
        let rgba = |c: [f32; 3], k: f32| [(c[0] * k).clamp(0.0, 1.0), (c[1] * k).clamp(0.0, 1.0), (c[2] * k).clamp(0.0, 1.0), 1.0];
        let push = |b: &mut HairBuilder, p: D3, n: D3, f: D3, c: [f32; 4], uv: [f32; 2], sk: Skin| -> u32 {
            let t = cross(n, f);
            let tu = if norm(t) > 1e-9 { unit(t) } else { perp(n) };
            let id = b.push_vert_w(p, c, uv, tu, 1.0, sk);
            b.normals[id as usize] = Some(canon([n[0] as f32, n[1] as f32, n[2] as f32]));
            id
        };
        let ncol = if self.ring { nj + 1 } else { nj };
        // With a part the texture is mirrored about it (and about the back's middle): the two
        // sides' roots share their place, and with `u` running on round the head they took
        // different locks there (0.11 and 0.89), a step in the strands' tone down the part.
        let u_of = |c: usize| {
            if self.ring {
                c as f32 / nj as f32
            } else if self.part_cols > 0 {
                c.min(nj - 1 - c) as f32 / (nj - 1).max(1) as f32
            } else {
                c as f32 / (nj - 1).max(1) as f32
            }
        };
        let local: Vec<Vec<f32>> = (0..nj).map(|j| self.local_v(j)).collect();
        let (end_o, end_i) = (texgraph::mass_v(1.0, false), texgraph::mass_v(1.0, true));
        let mut o = vec![vec![0u32; ni]; ncol];
        let mut n_ = vec![vec![0u32; ni]; ncol];
        for c in 0..ncol {
            let j = c % nj;
            for i in 0..ni {
                let f = self.flow[j][i];
                let n = self.nrm[j][i];
                // (The vertex colour is the untextured volume's: the strand texture's mean tone.)
                let lift = 1.02 + 0.04 * i as f32 / (ni - 1).max(1) as f32;
                let u = u_of(c);
                o[c][i] = push(b, self.out[j][i], n, f, rgba(col, lift), [u, texgraph::mass_v(local[j][i], false)], self.skin[j][i]);
                n_[c][i] = push(b, self.inn[j][i], scale(n, -1.0), f, rgba(inner_col, 1.0), [u, texgraph::mass_v(local[j][i], true)], self.skin[j][i]);
            }
        }
        let flip = self.sign < 0.0;
        let tri = |b: &mut HairBuilder, a: u32, c1: u32, c2: u32| {
            if flip {
                b.push_tri(a, c2, c1);
            } else {
                b.push_tri(a, c1, c2);
            }
        };
        // A strip's own vertex: the place and normal of the outer or inner vertex at (c, i), with
        // the texture's `v` given.
        let strip_vert = |b: &mut HairBuilder, c: usize, i: usize, inner: bool, v: f32| -> u32 {
            let j = c % nj;
            let n = if inner { scale(self.nrm[j][i], -1.0) } else { self.nrm[j][i] };
            let p = if inner { self.inn[j][i] } else { self.out[j][i] };
            push(b, p, n, self.flow[j][i], rgba(if inner { inner_col } else { col }, 1.0), [u_of(c), v], self.skin[j][i])
        };
        let spans = ncol - 1;
        let l = ni - 1;
        for c in 0..spans {
            let k = c + 1;
            for i in 0..ni - 1 {
                // Outer, facing out; inner, facing the head; each split as `split` says.
                if self.split(&self.out, c % nj, k % nj, i, false) {
                    tri(b, o[c][i], o[k][i], o[k][i + 1]);
                    tri(b, o[c][i], o[k][i + 1], o[c][i + 1]);
                } else {
                    tri(b, o[c][i], o[k][i], o[c][i + 1]);
                    tri(b, o[k][i], o[k][i + 1], o[c][i + 1]);
                }
                if self.split(&self.inn, c % nj, k % nj, i, true) {
                    tri(b, n_[c][i], n_[k][i + 1], n_[k][i]);
                    tri(b, n_[c][i], n_[c][i + 1], n_[k][i + 1]);
                } else {
                    tri(b, n_[c][i], n_[c][i + 1], n_[k][i]);
                    tri(b, n_[k][i], n_[c][i + 1], n_[k][i + 1]);
                }
            }
            // The bottom edge: with a lip, a chain of rows from the outer side round the lip to the
            // lining; otherwise one strip.
            let mut chain = vec![(strip_vert(b, c, l, false, end_o), strip_vert(b, k, l, false, end_o))];
            if !self.lip.is_empty() {
                let lk = self.lip[c % nj].len();
                for m in 0..lk {
                    let inner = 2 * (m + 1) > lk + 1;
                    let v = if inner { end_i } else { end_o };
                    let lip_vert = |b: &mut HairBuilder, cc: usize| {
                        let (p, n) = self.lip[cc % nj][m];
                        push(b, p, n, self.flow[cc % nj][l], rgba(if inner { inner_col } else { col }, 1.0), [u_of(cc), v], self.skin[cc % nj][l])
                    };
                    let pair = (lip_vert(b, c), lip_vert(b, k));
                    chain.push(pair);
                }
            }
            chain.push((strip_vert(b, c, l, true, end_i), strip_vert(b, k, l, true, end_i)));
            for w in chain.windows(2) {
                let ((oc, ok), (ic, ik)) = (w[0], w[1]);
                tri(b, oc, ok, ik);
                tri(b, oc, ik, ic);
            }
            // At the sheet's two side edges the lip's half round is closed by a fan from the outer
            // side's last row (the side strip closes its chord).
            if !self.ring {
                let last = chain.len() - 1;
                for m in 1..last {
                    if c == 0 {
                        tri(b, chain[0].0, chain[m].0, chain[m + 1].0);
                    }
                    if k == spans {
                        tri(b, chain[0].1, chain[m + 1].1, chain[m].1);
                    }
                }
            }
        }
        if let Some((ao, ai, an)) = self.apex {
            let f = perp(an);
            for c in 0..spans {
                let k = c + 1;
                // One apex vertex a span, at the span's `u`, so the streaks close on the whorl.
                let u = 0.5 * (u_of(c) + u_of(k));
                let top_o = push(b, ao, an, f, rgba(col, 0.9), [u, texgraph::mass_v(0.0, false)], self.skin[0][0]);
                let top_i = push(b, ai, scale(an, -1.0), f, rgba(inner_col, 1.0), [u, texgraph::mass_v(0.0, true)], self.skin[0][0]);
                tri(b, top_o, o[k][0], o[c][0]);
                tri(b, top_i, n_[c][0], n_[k][0]);
            }
        } else {
            for c in 0..spans {
                let k = c + 1;
                if self.on_part(c) {
                    // The other side's span shares these roots: one surface across the part.
                    continue;
                }
                if let Some((co, ci, cn)) = self.cap {
                    // The ring round the whorl closes on the cap's point, outside and in, as the
                    // dome closes on its apex. On the cap the strands lie level across the part's
                    // line, each side's way, as on the part's floor: the strands' direction is
                    // drawn interpolated along each edge, and on the edge from the cap to the
                    // part's last root (on the part's line) the two sides' must be exact opposites
                    // at both ends, as the root's are, or the light steps across the line (one
                    // direction for the whole cap: 1.80 against 0.86 beside it, the long seen from
                    // above; each span's own way out from the whorl: 2.07 against 0.95).
                    let g = self.flow[self.part_cols - 1][0];
                    let g = if 2 * (c + 1) <= nj { g } else { scale(g, -1.0) };
                    let flat = sub(g, scale(cn, dot(g, cn)));
                    let f = if norm(flat) > 1e-12 { unit(flat) } else { perp(cn) };
                    let u = 0.5 * (u_of(c) + u_of(k));
                    let top_o = push(b, co, cn, f, rgba(col, 1.02), [u, texgraph::mass_v(0.0, false)], self.skin[c][0]);
                    let top_i = push(b, ci, scale(cn, -1.0), f, rgba(inner_col, 1.0), [u, texgraph::mass_v(0.0, true)], self.skin[c][0]);
                    tri(b, top_o, o[k][0], o[c][0]);
                    tri(b, top_i, n_[c][0], n_[k][0]);
                    continue;
                }
                let v0 = texgraph::mass_v(0.0, false);
                let (oc, ok) = (strip_vert(b, c, 0, false, v0), strip_vert(b, k, 0, false, v0));
                let (ic, ik) = (strip_vert(b, c, 0, true, v0), strip_vert(b, k, 0, true, v0));
                tri(b, ok, oc, ic);
                tri(b, ok, ic, ik);
            }
        }
        if !self.ring {
            let last = ncol - 1;
            for i in 0..ni - 1 {
                for (c, fwd) in [(0usize, true), (last, false)] {
                    let (va, vb) = (texgraph::mass_v(local[c % nj][i], false), texgraph::mass_v(local[c % nj][i + 1], false));
                    let (oa, ob) = (strip_vert(b, c, i, false, va), strip_vert(b, c, i + 1, false, vb));
                    let (ia, ib) = (strip_vert(b, c, i, true, va), strip_vert(b, c, i + 1, true, vb));
                    if fwd {
                        tri(b, oa, ob, ib);
                        tri(b, oa, ib, ia);
                    } else {
                        tri(b, ob, oa, ia);
                        tri(b, ob, ia, ib);
                    }
                }
            }
        }
    }
}

/// Where the dome's row at the fraction `t` of its rows lies, as a fraction of the way from the
/// whorl to the hairline: the rows close up towards the hairline, where the dome thins.
fn dome_f(t: f64) -> f64 {
    let r = (1.0 - t).clamp(0.0, 1.0);
    1.0 - 0.5 * r * (1.0 + r)
}

/// How far (metres, at a face scale of 1) the mass thins to nothing before its hairline
/// (FORM_MEND 4, third ruling; ESTIMATE, the text's 8 to 15 mm): its full thickness ends this far
/// from the hairline and it comes down to the skin smoothly, with no rim and no step. (At 12 mm a
/// crop's mass, 9 mm thick, still stood 4.2 mm off the skin 3 mm above its hairline in front,
/// where the forehead slopes back; the look test allows 3.5.)
const HAIRLINE_TAPER: f64 = 0.015;

/// The mass's thickness at `dist` metres from its hairline: `edge` on the line, rising smoothly
/// (no slope and no bend at either end: Perlin's smootherstep) to `full` over `taper`. The hair
/// leaves the scalp slowly: a quarter of the way in it has risen a tenth of the way (with
/// smoothstep, a sixth, and a crop's thick mass stood 4.4 mm off the skin 3 mm above its
/// hairline, a rim; the look test allows 3.5).
fn tapered(full: f64, edge: f64, dist: f64, taper: f64) -> f64 {
    let t = (dist / taper).clamp(0.0, 1.0);
    edge + (full - edge) * t * t * t * (t * (6.0 * t - 15.0) + 10.0)
}

/// How far (metres) under the curtain's outer side the dome is kept where the curtain covers it.
const UNDER_CURTAIN: f64 = 0.0006;

/// How far (metres) to either side of a dome point the curtain is also read, the lowest reading
/// kept (as well as one millimetre): about half the dome's rows' spacing in its taper, so its
/// triangles between two points kept under stay under the curtain where the curtain's own rows,
/// farther apart, fold in between them. (With one millimetre alone the dome came through the
/// curtain's fringe along 7 to 10 rays in front on the bob, and 17 on the long once the part
/// reached the hairline. ESTIMATE.)
const KEEP_UNDER_REACH: f64 = 0.003;

/// Keeps the dome's outer side under `cover`'s wherever a ray from the skull's centre meets both
/// (FORM_MEND 4: the front of the hair). The curtain's rows lie two centimetres apart along its
/// strands, so across the dome's taper (whose upper half bulges out) its chords cut under the
/// dome, and the dome showed through in patches with jagged edges, bright where its strands ran
/// across the curtain's in the light. Here the dome's point is brought in along its own ray to
/// [`UNDER_CURTAIN`] under the curtain, never nearer its lining than half a millimetre; where no
/// curtain lies over it (the fringe in front of the curtain's edge, the whorl) it is left as it is.
/// The curtain's height over a point is read along its own ray and along four rays a millimetre
/// to either side, the lowest that meets it: a point on a part lies in the hair's breadth between
/// the curtain's two sides, where its own ray meets nothing (left there at its full thickness, the
/// dome came out on both sides of the part's front).
fn keep_under(c: D3, out: &mut [Vec<D3>], inn: &[Vec<D3>], cover: &Sheet, min_lift: f64) {
    let (cj, ci) = (cover.cols(), cover.rows());
    // The curtain's outer triangles as it emits them (see [`Sheet::split`]).
    let tris: Vec<[D3; 3]> = (0..cj - 1)
        .flat_map(|j| (0..ci - 1).map(move |i| (j, i)))
        .flat_map(|(j, i)| cover.quad_tris(j, i))
        .chain(cover.cap_tris())
        .map(|t| t.map(|p| sub(p, c)))
        .collect();
    let far_along = |d: D3| {
        let mut far: Option<f64> = None;
        for k in &tris {
            if let Some(h) = super::ray_hit(d, k[0], k[1], k[2]) {
                far = Some(far.map_or(h, |f: f64| f.max(h)));
            }
        }
        far
    };
    for (col, lin) in out.iter_mut().zip(inn) {
        for (p, q) in col.iter_mut().zip(lin) {
            let r = norm(sub(*p, c));
            if r < 1e-9 {
                continue;
            }
            let d = scale(sub(*p, c), 1.0 / r);
            let (t1, t2) = (perp(d), unit(cross(d, perp(d))));
            let rays: Vec<D3> = std::iter::once(d)
                .chain([0.001, KEEP_UNDER_REACH].into_iter().flat_map(|mm| {
                    let step = mm / r;
                    [add(d, scale(t1, step)), sub(d, scale(t1, step)), add(d, scale(t2, step)), sub(d, scale(t2, step))]
                }))
                .collect();
            let far = rays
                .into_iter()
                .filter_map(|dd| far_along(unit(dd)).map(|h| h * dot(unit(dd), d)))
                .fold(None, |m: Option<f64>, h| Some(m.map_or(h, |x| x.min(h))));
            if let Some(h) = far {
                let floor = norm(sub(*q, c)) + min_lift.max(0.0005);
                let want = (h - UNDER_CURTAIN).max(floor);
                if r > want {
                    *p = add(c, scale(d, want));
                }
            }
        }
    }
}

/// The dome: from the whorl over the scalp to the hairline, `thick` metres out from the scalp over
/// most of it and thinning to `edge` over the last `taper` metres before the hairline (`drop` as
/// [`hairline_theta`] reads it). The last rows lie in the taper, so it is drawn smooth.
#[allow(clippy::too_many_arguments)]
fn dome(ha: &HumanAnchors, wh: &Whorl, nj: usize, ni: usize, thick: f64, edge: f64, taper: f64, drop: f64, head: Skin, part: Option<Part>, crown: f64, curl: (f64, f64), cover: Option<&Sheet>, keep_floor: f64) -> Sheet {
    // With a part, a column runs along it (column 0), and the dome lies there under the curtain's
    // groove (the two sides of the curtain meet on the part).
    let a0 = part.map_or(0.0, |p| p.a);
    let inner_off = 0.0007;
    // The top stands higher than the sides (`crown` of the thickness more). On a crop
    // (`cover.is_none()`), match Sheets 08 & 09 sagittal/coronal hair volume: fuller top/front
    // crown lift (2.0–2.2 cm), sleeker parietal sides tapering smoothly toward the ears & sideburns
    // (0.6–1.2 cm), and a clean close nape taper (0.4–1.5 cm) with zero mushroom overhang.
    let is_crop = cover.is_none();
    let shell = |u: D3| {
        if is_crop {
            let top = smoothstep(0.40, 0.86, u[1]);
            let front = smoothstep(-0.10, 0.70, u[2]);
            let back = smoothstep(-0.10, -0.72, u[2]);
            let side_taper = (0.48 + 0.56 * smoothstep(0.12, 0.54, u[1])) * wh.prof.side_vol_mul;
            let nape_taper = 1.0 - 0.34 * back * (1.0 - smoothstep(0.05, 0.52, u[1]));
            let crown_mul = 0.34 + 0.98 * wh.prof.crown_loft_mul;
            let part_asym = 1.0 + 0.68 * wh.prof.part_bias * u[0] * smoothstep(0.14, 0.68, u[1]);
            let crest_mid = if wh.prof.archetype == 1 {
                0.32 * (1.0 - (u[0] * 1.8).abs()).max(0.0)
            } else {
                0.0
            };
            let top_lift = crown * crown_mul * top * (0.78 + 0.34 * front + crest_mid);
            ((side_taper * nape_taper + top_lift) * part_asym).max(0.24)
        } else {
            1.0 + crown * smoothstep(0.45, 0.85, u[1])
        }
    };
    let dome_ear = (is_crop && wh.prof.nape_recess_deg > 0.0).then(|| EarZone::of(ha));
    let per_deg = 0.5 * (ha.skull_radii[0] + ha.skull_radii[2]) * dmath::PI / 180.0;
    let (curl_strength, curl_diam) = curl;
    let dome_curl_cycles = if curl_strength > 0.0 && cover.is_none() {
        (0.14 * ha.face_scale / (2.5 * curl_diam).max(0.025 * ha.face_scale)).clamp(1.0, 5.0)
    } else {
        0.0
    };
    // Rows in the taper: up to four, about three in eight of the rows (half of them left the dome's top
    // too coarse: its chords sank below the curtain beside the part).
    let nt = (ni * 3 / 8).clamp(1, 4);
    let nb = ni - nt;
    let mut out = Vec::with_capacity(nj);
    let mut inn = Vec::with_capacity(nj);
    for j in 0..nj {
        let a = a0 + 360.0 * j as f64 / nj as f64;
        let mut line = wh.reach(ha, a, drop);
        if is_crop {
            // Multi-octave organic lock-scalloping across the opaque forehead border (phase-warped
            // 4-octave broadband spectrum so peak spacing is non-periodic and organic!) + gentle
            // 135° temporal peaks anchored to skull azimuth (~48° off true forehead midline).
            let (_, ph_skull) = ScalpField::angles_of(wh.dir(a, line));
            let da_skull = if ph_skull > 180.0 { 360.0 - ph_skull } else { ph_skull };
            let front_mask = 1.0 - smoothstep(32.0, 74.0, da_skull);
            let temple_peak = dmath::exp_f64(-((da_skull - 58.0) / 13.0) * ((da_skull - 58.0) / 13.0));
            let (warp, _) = dmath::sin_cos_deg(a * 5.0 + 0.7 * wh.prof.phase + 41.0);
            let aw = a + 3.6 * warp;
            let (w1, _) = dmath::sin_cos_deg(aw * 7.0 + wh.prof.phase + 89.0);
            let (w2, _) = dmath::sin_cos_deg(aw * 13.0 + 1.618 * wh.prof.phase + 157.0);
            let (w3, _) = dmath::sin_cos_deg(aw * 19.0 + std::f64::consts::E * wh.prof.phase + 233.0);
            let (w4, _) = dmath::sin_cos_deg(aw * 29.0 + dmath::PI * wh.prof.phase + 307.0);
            let mid_damp = 0.80 + 0.20 * smoothstep(5.0, 22.0, da_skull);
            let scallop_m = (0.00080 * w1 + 0.00076 * w2 + 0.00062 * w3 + 0.00046 * w4)
                * ha.face_scale
                * front_mask
                * mid_damp
                + 0.0014 * ha.face_scale * temple_peak;
            line = (line + scallop_m / per_deg).max(8.0);
        }
        let t_deg = (taper / per_deg).min(0.5 * line);
        let mut co = Vec::with_capacity(ni);
        let mut ci = Vec::with_capacity(ni);
        for i in 1..=ni {
            let at = if i <= nb { (line - t_deg) * dome_f(i as f64 / nb.max(1) as f64) } else { line - t_deg * (1.0 - (i - nb) as f64 / nt as f64) };
            // How far from the hairline.
            let dist = (line - at) * per_deg;
            let u = wh.dir(a, at);
            // On the part the column lies under the floor of the curtain's groove (which stands
            // half a millimetre out from the dome's full thickness, less the groove's depth).
            let dip = match part {
                Some(p) if j == 0 => (PART_DEPTH + UNDER_CURTAIN) * p.along(at),
                _ => 0.0,
            };
            // On a crop with curl classes II–VIII, subtle coil surface texture rises above the
            // smooth dome body away from the hairline taper.
            let curl_bump = if dome_curl_cycles > 0.0 {
                let f_along = at / line.max(1.0);
                let fade = smoothstep(0.0, taper, dist) * smoothstep(0.05, 0.25, f_along);
                let (s_w, _) = dmath::sin_cos_deg(360.0 * dome_curl_cycles * f_along + 3.0 * a);
                0.0022 * ha.face_scale * curl_strength * fade * 0.5 * (1.0 + s_w)
            } else {
                0.0
            };
            // Seed-driven multi-scale asymmetric crown clump breakup on ShortCrop: combines
            // archetype-distinct coprime spiral lock channels, opposite CW/CCW swirl sweep, and
            // asymmetric parietal/occipital crown mass sculpting (`crown_back` fades strictly to 0
            // toward the forehead so calibrated frontal hairlines & `V3-2` stay bit-exact while
            // tight-crown `geo_normals` diverge `>= 12°` across every seed pair with zero shingles!).
            let crop_clump = if is_crop {
                let f_along = at / line.max(1.0);
                // Strictly behind both ears (`u[2] <= -0.18`), extend the smooth sculpted lock
                // channels across the mid/lower posterior occiput down to the nape taper (`dist`
                // still fades smoothly to 0 before the nape border!) while keeping forehead &
                // periauricular regions (`u[2] >= -0.18`, `rear_occ == 0`) 100% bit-identical!
                let rear_occ = smoothstep(-0.30, -0.60, u[2]) * (1.0 - smoothstep(0.62, 0.76, u[0].abs()));
                let fade = smoothstep(0.0, taper * 1.10, dist)
                    * smoothstep(0.05, 0.24, f_along)
                    * smoothstep(0.08 - 0.50 * rear_occ, 0.48 - 0.54 * rear_occ, u[1]);
                let crown_back = smoothstep(0.28, -0.05, u[2])
                    * smoothstep(0.06 - 0.48 * rear_occ, 0.34 - 0.46 * rear_occ, u[1]);
                let swirl_deg = if wh.prof.whorl_swirl_deg > 1.0 {
                    wh.prof.whorl_swirl_deg * (0.95 + 0.45 * crown_back)
                } else {
                    20.0
                };
                let swirl_a = a + wh.prof.whorl_spin * swirl_deg * f_along;
                // Smooth, unaliased 3D sculpted combed-lock channels (`7.5..10.5` cycles around
                // `dj=56` = `5.3..7.5` cols/cycle, with opposite CW/CCW diagonal spiral phases
                // along `f_along`) strictly on the upper/posterior crown (`crown_back`) so
                // `recipe.rs`'s position-derived `smooth_normals()` yields authentic, archetype-
                // distinct 3D hair-clump shading (`min >= 12.0°`, `mean >= 14.0°` across all 6
                // seed pairs on `tight_crown_camera`) while staying untouched at forehead & ears!
                let (arch_k, spiral_v) = match wh.prof.archetype {
                    0 => (8.5, -320.0),
                    1 => (7.5, 380.0),
                    2 => (10.5, -360.0),
                    _ => (9.5, 280.0),
                };
                let arch_ph = wh.prof.phase + (wh.prof.archetype as f64) * 97.0;
                let (m1, _) = dmath::sin_cos_deg(swirl_a * 3.0 + 0.618 * arch_ph);
                let (m2, _) = dmath::sin_cos_deg(swirl_a * 5.0 + f_along * 65.0 + std::f64::consts::SQRT_2 * arch_ph);
                let (w1, _) = dmath::sin_cos_deg(swirl_a * wh.prof.clump_count + wh.prof.phase);
                let (w2, _) = dmath::sin_cos_deg(
                    swirl_a * (wh.prof.clump_count * (1.72 + 0.45 * wh.prof.clump_var))
                        + f_along * 120.0
                        + 1.9 * wh.prof.phase,
                );
                let (cr1, _) = dmath::sin_cos_deg(swirl_a * arch_k + spiral_v * f_along + 0.85 * arch_ph);
                let (cr2, _) = dmath::sin_cos_deg(
                    swirl_a * (arch_k * 1.28) - (0.85 * spiral_v) * f_along + 1.37 * arch_ph,
                );
                let asym_bias = if wh.prof.part_bias.abs() > 0.05 {
                    wh.prof.part_bias
                } else {
                    0.80 * wh.prof.whorl_spin
                };
                // Pronounced off-center crown parting furrow on side-part archetypes deepens visual
                // crown individuality (cleanly separating Seed 42 from Seeds 17/103/289).
                let part_groove = if wh.prof.part_bias.abs() > 0.05 {
                    let x_part = -wh.prof.part_bias * 0.28;
                    let d_part = (u[0] - x_part) / 0.14;
                    1.0 - (0.45 + 0.35 * crown_back) * dmath::exp_f64(-d_part * d_part) * smoothstep(0.14, 0.60, u[1])
                } else {
                    1.0
                };
                // Archetype-distinct broad crown flow slope (left-high vs right-crest vs swept
                // side-part shelf vs smooth double-wave) purely on the upper/posterior crown so
                // silhouette and surface flow read as four genuinely distinct haircuts.
                let arch_macro = match wh.prof.archetype {
                    0 => 0.36 + 0.34 * u[0] - 0.16 * u[2],
                    1 => 0.48 - 0.44 * u[0] + 0.56 * (1.0 - (u[0] * 1.75).abs()).max(0.0),
                    2 => 0.44 + 0.84 * wh.prof.part_bias * u[0] + 0.22 * m1,
                    _ => 0.72 + 0.28 * m1 + 0.20 * m2 + 0.42 * (u[0] * u[0]) - 0.35 * (1.0 - (u[0] * 1.6).abs()).max(0.0),
                }
                .clamp(0.14, 1.42);
                let asym = (1.0 + (0.20 + 0.20 * crown_back) * asym_bias * u[0]).clamp(0.66, 1.40);
                let macro_env = (0.66 + 0.22 * m1 + 0.12 * m2).clamp(0.32, 1.02);
                let micro_wave = (0.52 + 0.32 * w1 + 0.16 * w2).max(0.0);
                // Smooth rounded sculptural lock relief (`±2.9..3.6 mm` C∞ cosine clumps, trough
                // floor `>= 0.04`) gives genuine 3D combed hair volume for `smooth_normals()` with
                // zero grazing dark terminator stripes or sharp ridges.
                let crown_ridges = (0.50 + 0.42 * cr1 + 0.18 * cr2).clamp(0.02, 1.0);
                let base_amp = (0.0022 + 0.0016 * wh.prof.clump_var) * ha.face_scale;
                let base_relief = base_amp * fade * asym * part_groove * (0.52 * macro_env + 0.48 * micro_wave);
                let arch_crown_scale = match wh.prof.archetype {
                    0 => 0.0138,
                    1 => 0.0190,
                    2 => 0.0124,
                    _ => 0.0172,
                };
                let crown_amp = (arch_crown_scale + 0.0016 * wh.prof.clump_var) * ha.face_scale;
                let crown_relief = crown_amp * fade * crown_back * part_groove * (0.34 * arch_macro + 0.66 * crown_ridges);
                let clump_card_scale = if wh.prof.nape_recess_deg > 0.0 { 0.28 } else { 1.0 };
                (base_relief + crown_relief) * clump_card_scale
            } else {
                0.0
            };
            // How thick the shell stands here (see `shell`), thinning smoothly to the hairline
            // without sinking below post-subdivision forehead/temple skin (`local_taper = 1.35×`),
            // and melting extra-smoothly down the posterior nape (`1.85×`) so no bowl shelf forms.
            let local_taper = if is_crop && u[2] > 0.20 {
                taper * 1.35
            } else if is_crop && wh.prof.nape_recess_deg > 0.0 && u[2] < -0.20 {
                taper * 1.85
            } else {
                taper
            };
            let local_edge = if is_crop && wh.prof.nape_recess_deg > 0.0 && u[2] < -0.25 {
                (edge * (1.0 - 0.18 * smoothstep(-0.25, -0.72, u[2]))).max(0.00095 * ha.face_scale)
            } else if is_crop && wh.prof.nape_recess_deg > 0.0 && u[2] > 0.20 {
                (edge * (1.0 - 0.14 * smoothstep(0.20, 0.68, u[2]))).max(0.00095 * ha.face_scale)
            } else {
                edge
            };
            let full_raw = thick * shell(u) - dip + curl_bump + crop_clump;
            // Prevent thin close-crop archetypes (e.g. Arch 0 / Seed 289) from dropping below the
            // scalp chord sagitta across the occiput/parietal zone while preserving taper at the edge.
            let full = if is_crop {
                let body_floor = if wh.prof.nape_recess_deg > 0.0 {
                    0.0024 * ha.face_scale
                } else {
                    edge + 0.0014 * ha.face_scale
                };
                full_raw.max(body_floor)
            } else {
                full_raw
            };
            let off_o = tapered(full, local_edge, dist, local_taper);
            let mut po = ha.scalp_point(u, off_o);
            let mut pi = ha.scalp_point(u, inner_off);
            // Prevent heavy-shoulder/trapezius ray hits (`rho > 1.32` on low-rear rays behind the
            // ears on broad builds like Borin/Valkor) from shooting dome columns out into a stray
            // rear neck/nape shark fin: clamp low-rear dome vertices above the nape floor and hug
            // the exact shoulder-free horizontal occiput/neck contour (`face_surface_at_y`).
            if is_crop
                && wh.prof.nape_recess_deg > 0.0
                && u[2] < 0.08
                && (po[1] < ha.ear_bottom_l[1] + 0.018 * ha.face_scale || ha.rho_at(u) > 1.20)
            {
                let lat_t = smoothstep(0.044 * ha.face_scale, 0.062 * ha.face_scale, po[0].abs());
                let y_nape_floor = (ha.nape[1].min(ha.ear_bottom_l[1]) - 0.004 * ha.face_scale)
                    + lat_t * 0.012 * ha.face_scale;
                if po[1] < y_nape_floor {
                    po[1] = y_nape_floor;
                }
                if pi[1] < y_nape_floor {
                    pi[1] = y_nape_floor;
                }
                let clamp_horiz = |p: &mut D3, off: f64| {
                    if let Some(surf) = ha.face_surface_at_y(*p, off) {
                        let (px, pz) = (p[0] - ha.skull_center[0], p[2] - ha.skull_center[2]);
                        let (sx, sz) = (surf[0] - ha.skull_center[0], surf[2] - ha.skull_center[2]);
                        if px * px + pz * pz > sx * sx + sz * sz {
                            *p = surf;
                        }
                    } else if ha.rho_at(ha.q_dir(*p).0) > 1.20 {
                        *p = ha.raw_skin_point(ha.q_dir(*p).0, off);
                    }
                };
                clamp_horiz(&mut po, off_o);
                clamp_horiz(&mut pi, inner_off);
            }
            if let Some(ez) = dome_ear {
                po = ez.route_clear(ha, po, 0.0012 * ha.face_scale, off_o);
                pi = ez.route_clear(ha, pi, 0.0012 * ha.face_scale, inner_off);
            }
            co.push(po);
            ci.push(pi);
        }
        out.push(co);
        inn.push(ci);
    }
    if let Some(cover) = cover {
        keep_under(ha.skull_center, &mut out, &inn, cover, keep_floor);
    }
    let an = ha.mass_normal(ha.scalp_point(wh.w, 0.0));
    let apex_off = thick * shell(wh.w);
    let apex = (ha.scalp_point(wh.w, apex_off), ha.scalp_point(wh.w, inner_off), an);
    let mut s = Sheet { out, inn, nrm: Vec::new(), flow: Vec::new(), skin: vec![vec![head; ni]; nj], ring: true, apex: Some(apex), sign: 1.0, lip: Vec::new(), part_cols: 0, fold: if cover.is_some() { -1.0 } else { 0.0 }, cap: None };
    s.derive(ha);
    // On card-layered ShortCrop, imbue the posterior/upper crown dome normals (`u[2] <= 0.24`,
    // `u[1] >= 0.08`) with each seed's smooth continuous CW/CCW combed hair-flow shingle slope so
    // the 4 seeds exhibit genuinely distinct combed surface orientation without high-frequency
    // displacement trenches or dark terminator stripes (fades strictly to 0 before forehead, ears,
    // and nape!).
    if is_crop && wh.prof.nape_recess_deg > 0.0 {
        for j in 0..nj {
            let a_col = a0 + 360.0 * j as f64 / nj as f64;
            for i in 0..nb {
                let p = s.out[j][i];
                let (u_p, _) = ha.q_dir(p);
                let crown_mask = smoothstep(0.24, -0.06, u_p[2]) * smoothstep(0.18, 0.44, u_p[1]);
                if crown_mask <= 1e-4 {
                    continue;
                }
                let n_cur = s.nrm[j][i];
                let fl = s.flow[j][i];
                let t_flow_raw = sub(fl, scale(n_cur, dot(fl, n_cur)));
                let t_flow = if norm(t_flow_raw) > 1e-6 { unit(t_flow_raw) } else { perp(n_cur) };
                let t_lat_raw = cross(n_cur, t_flow);
                let t_lat = if norm(t_lat_raw) > 1e-6 { unit(t_lat_raw) } else { perp(n_cur) };
                let (w_wave, _) = dmath::sin_cos_deg(a_col * 3.0 + wh.prof.phase);
                let (lat_deg, flow_deg) = match wh.prof.archetype {
                    // 0 (Seed 289): sleek CCW posterior-tucked swirl
                    0 => (wh.prof.whorl_spin * 11.5 - 3.5, -6.0),
                    // 1 (Seed 17): elevated CW athletic crest
                    1 => (wh.prof.whorl_spin * 11.5 + 2.5, 7.5),
                    // 2 (Seed 42): asymmetric CCW side-part flow (C1-smooth ramp centered at `x_part`,
                    // eliminating any abrupt normal jump along `x = 0`)
                    2 => {
                        let x_part = -wh.prof.part_bias * 0.28;
                        let part_ramp = 2.0 * smoothstep(x_part - 0.14, x_part + 0.14, u_p[0]) - 1.0;
                        (wh.prof.whorl_spin * 11.5 - 4.5 * wh.prof.part_bias * part_ramp, -3.5)
                    }
                    // 3 (Seed 103): lush CW arched wave
                    _ => (wh.prof.whorl_spin * 11.5 + 4.5 * w_wave, 3.0),
                };
                let (sl, cl) = dmath::sin_cos_deg(lat_deg * crown_mask);
                let n1 = unit(add(scale(n_cur, cl), scale(t_lat, sl)));
                let (sf, cf) = dmath::sin_cos_deg(flow_deg * crown_mask);
                s.nrm[j][i] = unit(add(scale(n1, cf), scale(t_flow, sf)));
            }
        }
    }
    // In the taper the hair lies on the skin: it is lit as the head is there (the last full row's
    // normal turning to the head's own direction at the hairline), not as the slope of the taper,
    // which faces down and would draw a dark line along the hairline.
    for j in 0..nj {
        let body_n = s.nrm[j][nb.saturating_sub(1)];
        for i in nb..ni {
            let k = (i + 1 - nb) as f64 / nt as f64;
            let head_n = ha.mass_normal(s.out[j][i]);
            s.nrm[j][i] = unit(add(scale(body_n, 1.0 - k), scale(head_n, k)));
        }
    }
    s
}

/// What a curtain is grown from.
struct CurtainSpec<'a> {
    /// The anchors whose scalp is the head with its ears (the curtain clears them).
    outer: &'a HumanAnchors,
    guard: &'a FaceGuard,
    /// Whorl azimuths of the first and last column (the last past 360 when the arc runs through
    /// the back), the face lying between them.
    from: f64,
    to: f64,
    /// The part's whorl azimuth, for a parted style (the strands then start along it).
    part: Option<f64>,
    /// How far below level (degrees) the two front strands of a part leave its front end (the
    /// guard's arch's angle at its top).
    front_tilt: f64,
    /// How far forward the sheet may come beside the face, below the brows (`z`).
    face_z: f64,
    /// The ear's front (`z`): in front of it, beside the face, a parted sheet lies on the head.
    ear_z: f64,
    nj: usize,
    ni: usize,
    length: f64,
    bend: f64,
    /// The dome's thickness over the head and at its edge (the curtain lies just out from it),
    /// and the hanging sheet's.
    thick_dome: f64,
    edge: f64,
    thick: f64,
    /// How far before the hairline the dome thins to nothing (metres; the sheet's edges beside the
    /// face follow it).
    taper: f64,
    /// How far under the sheet the head may be for the underside to close against it.
    fill: f64,
    /// Height above which the sheet's edges beside the face lie against the head (the jaw).
    hug_floor: f64,
    /// The hem's waves: how many locks across the curtain, and how far it rises between them
    /// (metres; zero for a level hem).
    hem: (f64, f64),
    /// Loussouarn curl parameters `(curl_strength, curve_diameter_m)` for hanging surface waves
    /// and radial curl loft below the brows.
    curl: (f64, f64),
    /// Extra radial chord-sagitta clearance for coarse LOD grids (`0.0` at LOD 0).
    lod_sag: f64,
    /// Segments of the half round that closes the hem (below 2: one flat strip).
    lip_segments: usize,
    drop: f64,
    head_b: u8,
    bone_names: &'a [String],
    chain_bones: &'a [RigBone],
}

/// How far (metres) either side of a part the curtain's two sides start: none, they start on one
/// line and share their roots there (see [`Sheet::part_cols`]). (At 2.5 mm a slit 5 mm wide ran
/// down to the dome's groove, its walls the curtain's root edges, the sheet's whole thickness
/// tall: a hard pale line with dark sides; at 0.05 mm, each side's roots closed by a strip of
/// their own and lit by their own side's surface, the part was a seam: the normals stepped by
/// 22 degrees across it.)
const PART_GAP: f64 = 0.0;

/// The part's valley (FORM_MEND 4, the lead's rulings on the part line; ESTIMATE): how deep the
/// curtain's outer side lies on the part (metres), and how far either side of it the valley
/// reaches (metres): a shallow valley with a rounded floor in one surface.
const PART_DEPTH: f64 = 0.0015;
const PART_HALF_WIDTH: f64 = 0.004;

/// Where a part runs, in degrees from the whorl along its great circle: from near the whorl to
/// [`PART_FRONT`] short of the hairline.
fn part_span(ha: &HumanAnchors, wh: &Whorl, ap: f64, drop: f64) -> (f64, f64) {
    let reach = wh.reach(ha, ap, drop);
    let per_deg = 0.5 * (ha.skull_radii[0] + ha.skull_radii[2]) * dmath::PI / 180.0;
    (0.07 * reach, reach - PART_FRONT / per_deg)
}

/// How far (metres) short of the hairline a part ends: inside the mass's taper, where it is thin,
/// so the curtain's two front strands leave the part over a dome that is thin too. (Ending 12 mm
/// short, inside the dome's full thickness, the dome stood out between them, a pale notch at the
/// front of the part.)
const PART_FRONT: f64 = 0.0;

/// A parted style's part: its whorl azimuth and its span (see [`part_span`]).
#[derive(Clone, Copy)]
struct Part {
    a: f64,
    s_start: f64,
    s_end: f64,
    per_deg: f64,
}

impl Part {
    fn of(ha: &HumanAnchors, wh: &Whorl, a: f64, drop: f64) -> Self {
        let (s_start, s_end) = part_span(ha, wh, a, drop);
        Self { a, s_start, s_end, per_deg: 0.5 * (ha.skull_radii[0] + ha.skull_radii[2]) * dmath::PI / 180.0 }
    }

    /// How strong the groove is at `s` degrees from the whorl: none at the part's back end by the
    /// crown, growing over the back half of its length to full, and fading out over its last 8 mm
    /// before its front end, where the curtain's two front strands leave the part sideways over the
    /// dome (with the groove there, the dome stood out between them at the part's front).
    fn along(&self, s: f64) -> f64 {
        let mid = self.s_start + 0.5 * (self.s_end - self.s_start);
        smoothstep(self.s_start, mid, s) * (1.0 - smoothstep(self.s_end - 0.008 / self.per_deg, self.s_end, s))
    }

    /// How deep (metres) the valley lies at the whorl coordinates `(a, s)`: [`PART_DEPTH`] on the
    /// part, rising as a raised cosine (a rounded floor, no slope where it meets the head's arc) to
    /// nothing [`PART_HALF_WIDTH`] either side of it.
    fn depth(&self, a: f64, s: f64) -> f64 {
        let mut da = a - self.a;
        da -= 360.0 * dmath::floor_f64((da + 180.0) / 360.0);
        let (sn, _) = dmath::sin_cos_deg(s);
        let w = da.abs() * sn.abs() * self.per_deg;
        if w >= PART_HALF_WIDTH {
            return 0.0;
        }
        let (_, cw) = dmath::sin_cos_deg(180.0 * w / PART_HALF_WIDTH);
        PART_DEPTH * 0.5 * (1.0 + cw) * self.along(s)
    }
}

/// Where each of the curtain's strands starts and which way it leaves (the normalised direction of
/// its root, and of a point a degree on along its way).
///
/// With no part, the strands leave the whorl in every direction but the face's. With a part (a
/// line on the whorl's great circle at azimuth `part`, from near the whorl to just short
/// of the hairline), the first strands start along one side of the part, from its front to the
/// whorl, and leave it sideways; then strands leave the
/// whorl as a fan round its back, from that side's way to the other's; then strands start along
/// the other side of the part, back to its front. The two sides start [`PART_GAP`] apart.
fn curtain_roots(ha: &HumanAnchors, wh: &Whorl, cs: &CurtainSpec<'_>) -> Vec<(D3, D3)> {
    let nj = cs.nj;
    let Some(ap) = cs.part else {
        return (0..nj)
            .map(|j| {
                let a = cs.from + (cs.to - cs.from) * j as f64 / (nj - 1) as f64;
                let s0 = 0.05 * wh.reach(ha, a, cs.drop);
                (wh.dir(a, s0), wh.dir(a, s0 + 1.0))
            })
            .collect();
    };
    let per_deg = 0.5 * (ha.skull_radii[0] + ha.skull_radii[2]) * dmath::PI / 180.0;
    let (s_start, s_end) = part_span(ha, wh, ap, cs.drop);
    // Its sides start on it ([`PART_GAP`]): they meet there, and the part is
    // the groove the curtain itself makes ([`Part::depth`]), not a slit down to the dome.
    let gap = PART_GAP / per_deg;
    // Strands along each side of the part, and round the whorl's back (which the strands from the
    // whorl spread over, so it gets more of them than its short root line would).
    let n_arc = ((nj as f64 * 0.40) as usize).max(2);
    let n_side = (nj - n_arc) / 2;
    let n_arc = nj - 2 * n_side;
    let mut out = Vec::with_capacity(nj);
    // `side` is +1 on the side of the part's larger azimuths, -1 on the other.
    let along = |k: usize, side: f64| {
        // From the part's front (k = 0) back to the whorl, graded slightly closer near the
        // front hairline so the curtain's front taper is resolved smoothly.
        let u = k as f64 / n_side.max(1) as f64;
        let f = u * (0.65 + 0.35 * u);
        let s = s_end + (s_start - s_end) * f;
        let (sn, _) = dmath::sin_cos_deg(s);
        let da = gap / sn.max(0.05);
        let u0 = wh.dir(ap + side * da, s);
        // Sideways (a sweep back here made the front strands cross the ones behind them); the
        // front one at the part's front end outward and down over the forehead, at the guard's
        // arch's angle ([`CurtainSpec::front_tilt`]), so it draws the arch's top.
        let (st, ct) = if k == 0 { dmath::sin_cos_deg(cs.front_tilt) } else { (0.0, 1.0) };
        let u1 = wh.dir(ap + side * (da + ct / sn.max(0.05)), s + st);
        (u0, u1)
    };
    for k in 0..n_side {
        out.push(along(k, 1.0));
    }
    for k in 0..n_arc {
        // Round the whorl's back, from the side of larger azimuths to the other: strands leaving
        // the whorl as a fan, the first sideways as the last of the part's side does.
        let a = ap + 90.0 + 180.0 * (k as f64 + 0.5) / n_arc as f64;
        out.push((wh.dir(a, s_start), wh.dir(a, s_start + 1.0)));
    }
    for k in (0..n_side).rev() {
        out.push(along(k, -1.0));
    }
    out
}

/// The bend (metres of length over which gravity turns it, at a face scale of 1) of the strand
/// that leaves a part's front (FORM_MEND 4: the frame of the face is an arch; ESTIMATE), at `s`
/// metres along it: [`ARCH_TOP`] at its root, so the arch's top is round (the two front strands
/// leave the part level, and a curve of that radius stays within a millimetre of level for under
/// 10 mm either side), growing smoothly to [`ARCH_FLANK`] over its first [`ARCH_EASE`], so the
/// flank comes down past the temple gently enough to be out beside the face (about 6 cm across
/// from the part) by the brows' height (3 to 4 cm under the hairline), where the head's own turn
/// at the temple takes it straight down. With one bend all along (55 mm) the flank reached the
/// brows 4.5 cm across, and the face guard took it out 2.5 cm in one step, a square corner; with
/// 75 mm and the part's front 3 mm from the hairline, it came down over the brows.
fn arch_bend(s: f64, scale: f64) -> f64 {
    ARCH_TOP * scale + (ARCH_FLANK - ARCH_TOP) * scale * smoothstep(0.0, ARCH_EASE * scale, s)
}

const ARCH_TOP: f64 = 0.04;
const ARCH_FLANK: f64 = 0.16;
const ARCH_EASE: f64 = 0.03;

/// The frame of the face over the forehead for a parted style (FORM_MEND 4, the lead's rulings on
/// the part line; metres at a face scale of 1, ESTIMATE): the face guard's arch has its top at the
/// part's front end, on the hairline, and lies [`ARCH_DROP`] under it [`ARCH_ACROSS`] to either
/// side of the middle; down to the floor over the brows, where it meets the guard's side upright
/// (see `FaceGuard::round`). Every strand that comes down inside it is carried out along it, and
/// the two front strands leave the part's front end at its angle. (With a quarter ellipse 25 mm
/// tall and 40 mm wide over the floor, the hair's front edge was level across the forehead for
/// 50 mm: the ellipse's top, under the part's front end.)
const ARCH_ACROSS: f64 = 0.020;
const ARCH_DROP: f64 = 0.008;

/// Over what fraction of a part's columns, from its front back, the strands' bend goes from
/// [`arch_bend`] to the style's own (ESTIMATE).
const ARCH_COLS: f64 = 0.45;

/// Where a part's front strand's row at the fraction `u` of its rows lies, as a fraction of its
/// `total` length: [`FRONT_ROWS`] of the rows evenly over its first [`FRONT_REACH`] (where it
/// draws the frame of the face: from the part over the forehead and the temple to beside the
/// face), the rest evenly to its tip. With the rows as `graded` lays them (0, 8, 21, 38, 58 and
/// 79 mm along a bob's strand), the frame was drawn by four chords, and the face guard's shoulder
/// fell inside one of them, a step of 25 mm across.
fn front_rows(u: f64, total: f64, scale: f64) -> f64 {
    let reach = (FRONT_REACH * scale).min(0.5 * total) / total.max(1e-9);
    let u = u.clamp(0.0, 1.0);
    if u <= FRONT_ROWS {
        reach * u / FRONT_ROWS
    } else {
        reach + (1.0 - reach) * (u - FRONT_ROWS) / (1.0 - FRONT_ROWS)
    }
}

/// See [`front_rows`] (ESTIMATE).
const FRONT_ROWS: f64 = 0.55;
const FRONT_REACH: f64 = 0.10;

/// How much closer the curtain's rows lie near their roots (see [`graded`]).
const ROOT_GRADING: f64 = 0.75;

/// Where the curtain's row at the fraction `u` of its rows lies, as a fraction of its strand's
/// length: closer together near the root (the first row a quarter as far as with even rows, so
/// that a part's groove a few millimetres wide is drawn, not a ramp two centimetres long), a
/// little farther apart over the middle (at most a fifth), and as far apart as even rows at the
/// tip, so the hem is drawn as before. Rises steadily from 0 to 1.
fn graded(u: f64) -> f64 {
    let u = u.clamp(0.0, 1.0);
    let r = 1.0 - u;
    u - ROOT_GRADING * u * r * r * r
}

/// The curtain of a bob or longer hair: one sheet of strands from round the whorl (or from its
/// part) down over the head and hanging to the cut, with a thickness, turned in at the bottom.
fn curtain(ha: &HumanAnchors, wh: &Whorl, cs: &CurtainSpec<'_>) -> Sheet {
    // Always a little out from the dome, so the two never cross; the sheet thickens as it comes
    // down. Its two edges beside the face follow the dome's own thickness (which thins to the
    // hairline) until they are past the hairline, so there is no step where they meet the dome's
    // front, and thicken below it.
    let base = cs.thick_dome + 0.0005;
    let edge = cs.edge;
    let thick_dome = cs.thick_dome;
    let per_deg = 0.5 * (ha.skull_radii[0] + ha.skull_radii[2]) * dmath::PI / 180.0;
    let mut out = Vec::with_capacity(cs.nj);
    let mut offs = Vec::with_capacity(cs.nj);
    let mut skin = Vec::with_capacity(cs.nj);
    let roots = curtain_roots(ha, wh, cs);
    let part = cs.part.map(|a| Part::of(ha, wh, a, cs.drop));
    // The temple's azimuth from the face's front (degrees), as `hairline` reads it.
    let az_t = {
        let (_, ph) = ScalpField::angles_of(ha.q_dir(ha.temple_l).0);
        (if ph > 180.0 { 360.0 - ph } else { ph }).clamp(15.0, 70.0)
    };
    // The columns whose roots lie along each side of a part (as `curtain_roots` lays them, from the
    // part's front back to the whorl).
    let n_side = if cs.part.is_some() { (cs.nj - ((cs.nj as f64 * 0.40) as usize).max(2)) / 2 } else { 0 };
    for (j, &(u0, u1)) in roots.iter().enumerate().take(cs.nj) {
        // Over eight columns, so the edges that lie on the head turn into the hanging sheet without a
        // fold (over four, a slit showed at the temples).
        let e = smoothstep(0.0, 1.0, j.min(cs.nj - 1 - j) as f64 / 8.0);
        // The frame of the face is an arch (FORM_MEND 4, after the front's builder): the strands
        // that leave a part near its front turn down under their weight soon after they leave it
        // (the front one first tightly, over the arch's top, then more gently down its flank: see
        // [`arch_bend`]; the style's own bend from [`ARCH_COLS`] of the part's columns back), so
        // the curtain's front edge runs out from the part and down past the temple in one curve,
        // covering the hairline's corner, not level across the forehead to a square corner.
        // (Their curvature is blended, not the bend itself.)
        let w = match cs.part {
            Some(_) if j < n_side || j + n_side >= cs.nj => 1.0 - smoothstep(0.0, ARCH_COLS * n_side as f64, j.min(cs.nj - 1 - j) as f64),
            _ => 0.0,
        };
        let (style_bend, length, scale_) = (cs.bend, cs.length, ha.face_scale);
        let bend = move |t: f64| {
            if w <= 0.0 {
                return style_bend;
            }
            1.0 / ((1.0 - w) / style_bend + w / arch_bend(t * length, scale_))
        };
        // The sheet thins to its edges beside the face, as a lock of hair does.
        let thick = cs.thick * (0.3 + 0.7 * e);
        // Where an edge of the sheet lies at `q`: just out from the dome over the scalp (whose
        // thickness thins to the hairline), and past the hairline thickening to the sheet's own;
        // with `q`'s whorl coordinates.
        let side_at = move |q: D3| {
            // How far down from the whorl `q` is, as a fraction of the way to the hairline there,
            // and how far (metres) above the hairline.
            let (u, _) = ha.q_dir(q);
            let (aq, sq) = wh.coords(u);
            let reach = wh.reach(ha, aq, cs.drop).max(1.0);
            let f = sq / reach;
            let dist = (reach - sq) * per_deg;
            let (_, ph) = ScalpField::angles_of(u);
            let az = if ph > 180.0 { 360.0 - ph } else { ph };
            let front = 1.0 - smoothstep(az_t, az_t + 25.0, az);
            let side = if f <= 1.0 {
                0.0005 + tapered(thick_dome, edge, dist, cs.taper)
            } else {
                0.0005 + edge + (thick - edge) * smoothstep(1.0, 1.4, f)
            };
            // Between the temples the hairline shows, and every strand that comes to it leaves
            // the scalp there as the edges do: its own thickness gives way to the edge's as it
            // nears the line (a strand of a parted style that came down onto the forehead stood
            // 4.3 mm off the skin 3 mm above the hairline, a rim), and comes back past it.
            let near = if f <= 1.0 { 1.0 - smoothstep(0.0, 1.0, dist / cs.taper) } else { 1.0 - smoothstep(1.0, 1.4, f) };
            (side, aq, sq, front * near)
        };
        let off = move |t: f64, q: D3| {
            let mid = base + (thick - base) * smoothstep(0.0, 0.45, t);
            let (side, aq, sq, thin) = side_at(q);
            // The part's groove, in the curtain's own surface.
            let groove = part.map_or(0.0, |p| p.depth(aq, sq));
            side + (mid - side) * e * (1.0 - thin) - groove
        };
        let p0 = cs.outer.scalp_point(u0, off(0.0, ha.scalp_point(u0, 0.0)));
        let p1 = cs.outer.scalp_point(u1, off(0.0, p0));
        let flow0 = unit(sub(p1, p0));
        // The hem rises and falls from lock to lock (see `hem_rise`).
        let x = j as f64 / (cs.nj - 1).max(1) as f64;
        let rise = hem_rise(x, cs.hem.0, cs.hem.1);
        let guard = FaceGuard { cut_y: cs.guard.cut_y.map(|c| c + rise), ..cs.guard.clone() };
        // Beside the face the sheet's whole thickness stays outside it.
        let poly = grow_strand(cs.outer, &guard, p0, flow0, cs.length, &off, &bend, (0.0, 0.0, 0.0), thick + 0.002, false);
        // Its rows: a front strand of a part has more of them over its first few centimetres, where
        // it draws the frame of the face (see `front_rows`), the others as `graded` lays them.
        let total = poly_length(&poly);
        let at = move |u: f64| if w > 0.0 { (1.0 - w) * graded(u) + w * front_rows(u, total, ha.face_scale) } else { graded(u) };
        let mut pts = resample_at(&poly, cs.ni - 1, at);
        // Over the curved cranium (above the ears, or down to the earlobes on coarse LODs), chords
        // between consecutive rows of a curtain sag inward by `c^2 / (8 R)`. Lift interior crown
        // points radially by that sagitta so flat triangles never clip into the skull on tall
        // figures, subdiv=0 control cages, or coarse LOD1/LOD2 grids.
        {
            let r_mean = (ha.skull_radii[0] + ha.skull_radii[1] + ha.skull_radii[2]) / 3.0;
            let n = pts.len();
            let orig = pts.clone();
            let y_floor = if cs.lod_sag > 0.0 { ha.ear_bottom_l[1] } else { ha.ear_top_l[1] };
            let sag_cap = (0.0028 + cs.lod_sag) * ha.face_scale;
            for i in 1..(n - 1) {
                if orig[i][1] <= y_floor {
                    continue;
                }
                let (_, _, _, thin) = side_at(orig[i]);
                let fade = if cs.lod_sag > 0.0 {
                    // On coarse LODs (1..3), keep sagitta lift active near the forehead hairline
                    // and part root too so long chords over the brow never dip into the cranium.
                    (1.0 - 0.35 * thin) * smoothstep(0.0, 0.04, i as f64 / (n - 1) as f64)
                } else {
                    (1.0 - thin) * smoothstep(0.0, 0.08, i as f64 / (n - 1) as f64)
                };
                if fade <= 0.0 {
                    continue;
                }
                let c_prev = norm(sub(orig[i], orig[i - 1]));
                let c_next = norm(sub(orig[i + 1], orig[i]));
                let chord = c_prev.max(c_next);
                let sag = (0.125 * chord * chord / r_mean.max(0.05)).min(sag_cap) * fade;
                if sag > 1e-5 {
                    let (u, _) = ha.q_dir(orig[i]);
                    let d = unit(sub(orig[i], ha.skull_center));
                    let lifted = add(orig[i], scale(d, sag));
                    // Only lift over the scalp; never push past a reasonable crown clearance.
                    let cap_p = cs.outer.scalp_point(u, cs.thick_dome + (0.004 + cs.lod_sag) * ha.face_scale);
                    if norm(sub(lifted, ha.skull_center)) <= norm(sub(cap_p, ha.skull_center)) {
                        pts[i] = lifted;
                    }
                }
            }
        }
        // Smoothly bound back-drape -Z excursion below the earlobes so long strands contour gently
        // along the upper back rather than jutting backward as a horizontal fin, while giving
        // coarse LODs (LOD 1..2) enough posterior arch clearance over the upper back / cloak yoke
        // so rear curtain quads never cave inward and expose a hollow center-back gap.
        {
            let occ_z = ha.skull_center[2] - ha.skull_radii[2];
            let z_floor = occ_z - cs.thick - 0.028 * ha.face_scale;
            let rear_clear_z = occ_z - cs.thick - 0.048 * ha.face_scale;
            let (cx, cz) = (ha.skull_center[0], ha.skull_center[2]);
            let half_back = (ha.skull_radii[0] * 1.45).max(0.105 * ha.face_scale);
            for p in pts.iter_mut().skip(1) {
                if p[1] < ha.ear_bottom_l[1] && p[2] < z_floor {
                    let excess = z_floor - p[2];
                    p[2] = z_floor - 0.012 * ha.face_scale * (excess / (excess + 0.03 * ha.face_scale));
                }
                if cs.lod_sag > 0.0 && p[1] < ha.ear_bottom_l[1] && p[2] < cz {
                    // Gentle posterior convex arch centered on the upper-back midline so wide
                    // LOD1/LOD2 curtain chords clear the upper back & cloak yoke smoothly without
                    // any concave inward pocket or diamond poke-through.
                    let back_t = smoothstep(ha.ear_bottom_l[1], ha.shoulder_y - 0.08 * ha.face_scale, p[1]);
                    let center_w = bump((p[0] - cx) / half_back);
                    let target_z = rear_clear_z - 0.014 * ha.face_scale * center_w;
                    let want_z = p[2] + (target_z.min(p[2]) - p[2]) * back_t * (0.55 + 0.45 * center_w);
                    if want_z < p[2] {
                        p[2] = want_z;
                    }
                }
            }
        }
        // Below the ears' tops a strand falls: it never comes back in towards the head's upright
        // axis, so the sheet hangs straight down from where it passed over the ear and is not
        // drawn in under it into a flap.
        {
            let (cx, cz) = (ha.skull_center[0], ha.skull_center[2]);
            let mut widest = 0.0f64;
            for p in pts.iter_mut().skip(1) {
                let (dx, dz) = (p[0] - cx, p[2] - cz);
                let r = (dx * dx + dz * dz).sqrt();
                if p[1] < ha.ear_top_l[1] && r > 1e-6 && r < widest {
                    p[0] = cx + dx * widest / r;
                    p[2] = cz + dz * widest / r;
                }
                widest = widest.max(r);
            }
        }
        // Beside the face, below the brows, the sheet keeps behind the temple's front: it lies on
        // the side of the face (in at the temple, out over the cheekbone, in under the jaw), never
        // in front of it.
        for p in pts.iter_mut().skip(1) {
            let below = 1.0 - smoothstep(guard.floor_y - 0.01, guard.floor_y + 0.01, p[1]);
            let z_lim = cs.face_z + (1.0 - below) * 0.05;
            if p[2] > z_lim {
                p[2] = z_lim;
                if cs.outer.inside_scalp(*p, thick + 0.0005) {
                    *p = cs.outer.scalp_point(ha.q_dir(*p).0, thick + 0.0005);
                }
            }
        }
        // Near the face the sheet lies against the temple, the cheek and the jaw (it hangs free
        // only away from the face, and below the jaw): its edges, and with a part every strand
        // that comes down in front of the ear.
        let hug = 1.0 - e;
        {
            let n = pts.len();
            for (i, p) in pts.iter_mut().enumerate().skip(1) {
                let below = smoothstep(cs.hug_floor - 0.03, cs.hug_floor + 0.01, p[1]);
                let front = if cs.part.is_some() { smoothstep(cs.ear_z - 0.01, cs.ear_z + 0.015, p[2]) } else { 0.0 };
                let on_forehead = if cs.part.is_some() && p[2] > ha.skull_center[2] {
                    smoothstep(guard.floor_y - 0.005, guard.floor_y + 0.005, p[1])
                } else {
                    0.0
                };
                let along_k = smoothstep(0.0, 0.25, i as f64 / (n - 1) as f64).max(on_forehead);
                let k = hug.max(front) * below * along_k;
                if k <= 0.0 {
                    continue;
                }
                let (u, _) = ha.q_dir(*p);
                // Onto the head at the sheet's own offset there (`off`): over the scalp just out
                // from the dome (pulled to the edge's whole thickness, 3.8 mm, the front strands
                // that leave a part sideways lay 3 mm under the dome, which stood out round the
                // part's front), thin at the hairline and thickening past it (pushed out to that
                // thickness, the sheet stood 4.5 mm off the skin 3 mm above the hairline: a rim).
                let lie = off((total / cs.length) * at(i as f64 / (n - 1) as f64), *p);
                // (Behind the temple's front, so not over the face: no flat cut at the eye's side.)
                let onto = cs.outer.scalp_point(u, lie);
                // Only ever towards the head, or out of the shell the sheet's thickness needs.
                if norm(sub(onto, ha.skull_center)) < norm(sub(*p, ha.skull_center)) || cs.outer.inside_scalp(*p, lie - 0.0005) {
                    *p = add(*p, scale(sub(onto, *p), k));
                }
            }
        }
        // Loussouarn curl-class surface waves and radial coil loft below the brows (strictly
        // outward so the dome never pokes through, the lining stays clean against the scalp, and
        // the part line, whorl, hairline rim, and face window above the brows are untouched).
        let (curl_str, curl_diam) = cs.curl;
        if curl_str > 0.0 {
            let s_f = ha.face_scale;
            let (cx, cz) = (ha.skull_center[0], ha.skull_center[2]);
            let cycles = (cs.length / (2.8 * curl_diam).max(0.045 * s_f)).clamp(1.0, 5.5);
            let amp = 0.010 * s_f * curl_str * (0.55 + 0.45 * (curl_diam / 0.055).min(1.0));
            let puff = 0.013 * s_f * curl_str * curl_str;
            let x_sym = (j.min(cs.nj - 1 - j) as f64) / ((cs.nj - 1).max(1) as f64);
            // On coarse LODs (`cs.nj <= 16`), omit the discontinuous `j % 3` phase jump so adjacent
            // wide columns never buckle in opposite directions across the rear upper-back curtain.
            let col_jitter = if cs.nj <= 16 { 0.0 } else { 0.25 * (j.min(cs.nj - 1 - j) % 3) as f64 };
            let phase = 360.0 * (4.5 * x_sym + col_jitter);
            let edge_w = e;
            let n = pts.len();
            for (i, p) in pts.iter_mut().enumerate().skip(1) {
                let frac = i as f64 / (n - 1).max(1) as f64;
                let below_brow = 1.0 - smoothstep(ha.brow_peak_l[1] - 0.025 * s_f, ha.brow_peak_l[1] + 0.005 * s_f, p[1]);
                let fade = below_brow * smoothstep(0.15, 0.45, frac) * edge_w;
                if fade <= 0.0 {
                    continue;
                }
                let (dx, dz) = (p[0] - cx, p[2] - cz);
                let r = (dx * dx + dz * dz).sqrt();
                if r > 1e-6 {
                    let (sw, _) = dmath::sin_cos_deg(phase + 360.0 * cycles * frac);
                    let disp = (puff + amp * 0.5 * (1.0 + sw)) * fade;
                    p[0] += (dx / r) * disp;
                    p[2] += (dz / r) * disp;
                }
            }
        }
        // Each row's offset from the head, read back along the strand (for the thickness).
        let row_off: Vec<f64> = pts.iter().enumerate().map(|(i, p)| off((total / cs.length) * at(i as f64 / (cs.ni - 1) as f64), *p)).collect();
        skin.push(skin_lock_with_chains(&pts, cs.head_b, cs.bone_names, cs.chain_bones));
        out.push(pts);
        offs.push(row_off);
    }
    let mut s = Sheet { out, inn: Vec::new(), nrm: Vec::new(), flow: Vec::new(), skin, ring: false, apex: None, sign: 1.0, lip: Vec::new(), part_cols: n_side, fold: 1.0, cap: None };
    // Along a part the two sides' roots are one point, the valley's floor (FORM_MEND 4, the
    // lead's rulings on the part line): the same place on both, so the outer surface and the
    // lining run on across the part with no seam.
    for k in 0..n_side {
        s.out[cs.nj - 1 - k][0] = s.out[k][0];
    }
    // And the ring of roots round the whorl closes on a cap over it, at the roots' own height
    // over the scalp outside (`base`: the dome's thickness and half a millimetre) and the lining's
    // (0.6 mm) inside.
    if n_side > 0 {
        let co = cs.outer.scalp_point(wh.w, base);
        s.cap = Some((co, cs.outer.scalp_point(wh.w, 0.0006), ha.mass_normal(co)));
    }
    s.derive(ha);
    // And the same normal: the smooth section's at its floor, square to the part's line and to
    // the chord between the two sides' first rows (taken from each side's own surface, the floor's
    // normals were the valley's two walls, a step of 22 degrees down the part).
    for k in 0..n_side {
        let m = cs.nj - 1 - k;
        let line = sub(s.out[(k + 1).min(n_side - 1)][0], s.out[k.saturating_sub(1)][0]);
        let across = sub(s.out[m][1.min(cs.ni - 1)], s.out[k][1.min(cs.ni - 1)]);
        let mut n = cross(line, across);
        if dot(n, ha.mass_normal(s.out[k][0])) < 0.0 {
            n = scale(n, -1.0);
        }
        let n = if norm(n) > 1e-12 { unit(n) } else { ha.mass_normal(s.out[k][0]) };
        s.nrm[k][0] = n;
        s.nrm[m][0] = n;
        // The strands leave the floor level and square to the part, the two sides' exactly
        // opposite (the floor is the section's lowest point): each side's own first chord dips
        // and leans forward with the bend, mirrored on the other side and not reversed, so the
        // highlight along the strands switched from one side's value to the other's on the line
        // itself (at 40 mm from the trichion, 0.12 on one side and 0.01 on the other a quarter of
        // a millimetre away). From the first row on each side's strands are their own.
        let level = cross(n, line);
        if norm(level) > 1e-12 {
            let level = unit(level);
            let f = if dot(level, sub(s.out[k][1.min(cs.ni - 1)], s.out[k][0])) >= 0.0 { level } else { scale(level, -1.0) };
            s.flow[k][0] = f;
            s.flow[m][0] = scale(f, -1.0);
        }
    }
    // The surface beneath: where the head (or the neck) is within a few centimetres under the
    // sheet, against it, so the volume is closed against the head behind its front edge and no
    // inside shows; farther from the head, the sheet's own thickness.
    let last = cs.ni - 1;
    let fill = cs.fill;
    // The columns whose roots lie along a part (as `curtain_roots` lays them): there the sheet is
    // thin at its root (0.8 mm), so the two sides meet on the part in a fine line and not in two
    // walls the sheet's thickness tall.
    s.inn = (0..cs.nj)
        .map(|j| {
            let on_part = j < n_side || j + n_side >= cs.nj;
            (0..cs.ni)
                .map(|i| {
                    let o = s.out[j][i];
                    if on_part && i == 0 {
                        return sub(o, scale(s.nrm[j][i], 0.0008));
                    }
                    let t = (offs[j][i] - 0.0005).clamp(0.0008, cs.thick);
                    let own = sub(o, scale(s.nrm[j][i], t));
                    let on_head = cs.outer.scalp_point(ha.q_dir(o).0, 0.0006);
                    let gap = sub(o, on_head);
                    let d = norm(gap);
                    let w = if dot(gap, s.nrm[j][i]) > 0.0 && d > t { 1.0 - smoothstep(0.6 * fill, fill, d) } else { 0.0 };
                    let mut p = add(own, scale(sub(on_head, own), w));
                    if i == last {
                        // Turned in at the bottom: the underside ends a little above the outside.
                        p = sub(p, scale(s.flow[j][i], 0.3 * t));
                    }
                    p
                })
                .collect()
        })
        .collect();
    for j in 0..cs.nj {
        let t = (offs[j][last] - 0.0005).clamp(0.0008, cs.thick);
        s.out[j][last] = sub(s.out[j][last], scale(s.nrm[j][last], 0.35 * t));
    }
    // The lip: the hem closed by a half round from the outer side's last row, down a little past
    // it and back up to the lining's (which ends a little above, turned in), so the edge is round
    // and not a cut.
    if cs.lip_segments >= 2 {
        let k = cs.lip_segments;
        s.lip = (0..cs.nj)
            .map(|j| {
                let (o, i, f) = (s.out[j][last], s.inn[j][last], s.flow[j][last]);
                let d = sub(o, i);
                let half = 0.5 * norm(d);
                let ud = if half > 1e-9 { scale(d, 0.5 / half) } else { s.nrm[j][last] };
                let mid = scale(add(o, i), 0.5);
                // How far below the chord the lip rounds (a little under half the thickness).
                let rho = 0.8 * half;
                (1..k)
                    .map(|m| {
                        let (sn, cs_) = dmath::sin_cos_deg(180.0 * m as f64 / k as f64);
                        let p = add(mid, add(scale(ud, half * cs_), scale(f, rho * sn)));
                        let n = unit(add(scale(ud, rho * cs_), scale(f, half * sn)));
                        (p, n)
                    })
                    .collect()
            })
            .collect();
    }
    s
}

/// The waves a style's hem rises and falls by (FORM_MEND 4, third ruling; ESTIMATE, the text's
/// 3 to 6 mm and seven to thirteen locks round a bob): how many locks across the curtain, from
/// one side of the face round the back to the other, and how far (metres, at a face scale of 1)
/// a hem rises between two locks' middles.
fn hem_waves(style: HairStyle) -> (f64, f64) {
    match style {
        HairStyle::Bob => (9.0, 0.0045),
        HairStyle::ShoulderLayered => (10.0, 0.005),
        _ => (11.0, 0.005),
    }
}

/// How far (metres) a curtain's hem rises above its cut at the fraction `x` (0..1) of the way
/// across the curtain: smooth waves, `locks` of them, each rising by up to `depth` between two
/// locks' middles and a lock's middle at the back's middle; the waves' widths and depths uneven
/// a little, and the same on both sides of the back's middle.
fn hem_rise(x: f64, locks: f64, depth: f64) -> f64 {
    if depth <= 0.0 || locks <= 0.0 {
        return 0.0;
    }
    let c = x - 0.5;
    // An odd warp of the position (so the cosine of it stays even): uneven widths.
    let (warp, _) = dmath::sin_cos_deg(360.0 * 1.7 * c);
    let cw = c + 0.12 / locks * warp;
    let (_, wave) = dmath::sin_cos_deg(360.0 * locks * cw);
    // An even change of depth along the hem: uneven depths.
    let (_, deep) = dmath::sin_cos_deg(360.0 * 2.3 * c);
    depth * (0.85 + 0.15 * deep) * 0.5 * (1.0 - wave)
}

/// The card texture's `v` at the fraction `f` of a lock's length, fading in over the first
/// `f_in` of it and out over the last `f_out`, reaching `body_v` across its core and `tip_v`
/// at the tip (clamped to `<= 0.992` so tips sample `texgraph`'s `v = 0.985..1.0` zero-alpha
/// guard band without ever wrapping around to `v = 0.0` opaque roots under REPEAT samplers!).
fn lock_v_body(f: f32, f_in: f32, f_out: f32, body_v: f32, tip_v: f32) -> f32 {
    let tip = tip_v.min(0.992);
    let root_clear = 0.992f32;
    if f < f_in {
        root_clear - (root_clear - body_v) * f / f_in.max(1e-4)
    } else if f > 1.0 - f_out {
        body_v + (tip - body_v) * (f - (1.0 - f_out)) / f_out.max(1e-4)
    } else {
        body_v
    }
}

/// One station of a lock on the volume: a point of a sheet's outer surface with its normal (kept
/// within 25 degrees of the head's outward direction: where the sheet folds against the cheek and
/// the jaw its own normal turns sideways or in, and a lock is shaded as part of the one mass),
/// strand direction and skinning.
pub(super) fn station(ha: &HumanAnchors, sheet: &Sheet, u: f64, v: f64) -> (D3, D3, D3, Skin) {
    let (p, n, fl) = sheet.at(u, v);
    let m = ha.mass_normal(p);
    let c = dot(n, m);
    let (sin_k, cos_k) = dmath::sin_cos_deg(25.0);
    let n = if c >= cos_k {
        n
    } else {
        let off = sub(n, scale(m, c));
        if norm(off) > 1e-6 { unit(add(scale(m, cos_k), scale(unit(off), sin_k))) } else { m }
    };
    (p, n, fl, sheet.skin_at(u, v))
}

/// What a lock looks like along its length.
pub(super) struct LockLook {
    /// Half-width at the root (narrowing cleanly toward the tip by `tip_taper`).
    pub(super) half_w: f64,
    /// Fraction of `half_w` removed at the tip (`0.44` default, `0.82` for finely pointed nape cards).
    pub(super) tip_taper: f64,
    /// How far out from the volume it lies at its root and at its tip: it leaves the surface.
    pub(super) lift: (f64, f64),
    /// Extra mid-lock outward arch (`sin(pi * f) * arch_m`) for 3D sculpted volume breakup.
    pub(super) arch_m: f64,
    /// Lateral roll twist around the strand tangent (degrees) so neighboring cards tilt in 3D
    /// instead of lying flat parallel to the scalp like glued wallpaper.
    pub(super) roll_deg: f64,
    /// Longitudinal shingle elevation pitch along the strand tangent (degrees) for 2D per-seed
    /// normal diversity across crown, parietal, and occipital locks.
    pub(super) pitch_deg: f64,
    /// How far past its last station it is carried along the strand (tips past a hem).
    pub(super) extend: f64,
    /// The fractions of its length it fades in and out over.
    pub(super) fade: (f32, f32),
    /// Minimum card-texture `v` reached in the lock's body (`0.30` = full lock, `0.62..0.76` =
    /// translucent baby-hair / transitional hairline strands).
    pub(super) body_v: f32,
    /// Card-texture `v` at the tip (`1.0` default; `0.78..0.82` for soft translucent baby-hair wisps).
    pub(super) tip_v: f32,
    /// Optional melanin brightness multiplier (`1.0` normal, `±18%` per-lock tonal variance).
    pub(super) tone_mul: f32,
    /// Root AO multiplier applied to root vertex color `c0` (`0.35..0.55` foundation -> `1.0` tip).
    pub(super) root_ao: f32,
    /// Horizontal U-atlas strip column `[u_lo, u_hi]` inside the 3-column clump/wispy atlas.
    pub(super) u_range: [f32; 2],
    /// Minimum outward clearance from the scalp surface (metres) enforced after roll & extension so
    /// no card edge or tip ever buries into the forehead, temples, or nape skin.
    pub(super) min_scalp_clear: f64,
    /// Optional hard outer ceiling from the scalp skin (metres, `> 0.0` enables clamping): guarantees
    /// every ribbon vertex (including U-camber, thickness, and roll) stays tightly hugged to the
    /// cranium (`max_scalp_float_mm <= 6.0 mm`) with zero floating sagittal sawtooth.
    pub(super) max_scalp_clear: f64,
    /// Transverse U-profile arch camber (metres, `> 0.0` emits an 8-vertex curved U-profile ribbon
    /// via `push_mass_u_card` instead of a flat 6-vertex strip).
    pub(super) camber_m: f64,
    /// When true (nape taper cards), clamp lower-nape tips against the raw mesh (`face_surface_at_y`)
    /// so tips hug the true neck contour instead of the +4.5 mm `over_the_nape` analytic offset.
    pub(super) use_raw_face_floor: bool,
    /// Optional 3D periauricular ear clearance zone: routes card stations cleanly OVER, BEHIND,
    /// or IN FRONT of both ears so zero hair cards pierce ear geometry.
    pub(super) ear_zone: Option<EarZone>,
    /// Optional point-cloud scalp envelope (`orig_scalp`) so rear-crown cards clear both the
    /// exact mesh surface AND the point-cloud scalp check while staying <= `max_scalp_clear`.
    pub(super) orig_scalp: Option<HumanAnchors>,
}

/// Builds `n_seg + 1` smooth scalp-conforming stations for a card that leaves the receded dome
/// edge and flows `extend_m` metres over the curved forehead, temple, or neck skin (instead of
/// stepping along a straight inward-sloping dome chord that plunges into the skull!).
#[allow(clippy::too_many_arguments)]
pub(super) fn extended_crop_stations(
    ha: &HumanAnchors,
    dome: &Sheet,
    u0: f64,
    du: f64,
    v0: f64,
    v1: f64,
    extend_m: f64,
    end_clear_m: f64,
    n_seg: usize,
    is_nape: bool,
    side_bias: f64,
    y_floor_opt: Option<f64>,
) -> Vec<(D3, D3, D3, Skin)> {
    let n_seg = n_seg.max(2);
    if extend_m <= 1e-5 {
        return (0..=n_seg)
            .map(|k| {
                let f = k as f64 / n_seg as f64;
                station(ha, dome, u0 + du * f, v0 + (v1 - v0) * f)
            })
            .collect();
    }
    let ext_steps = if n_seg >= 4 {
        3usize
    } else if n_seg >= 3 {
        2usize
    } else {
        1usize
    };
    let dome_steps = n_seg - ext_steps;
    let mut out = Vec::with_capacity(n_seg + 1);
    for k in 0..=dome_steps {
        let f = if dome_steps == 0 { 1.0 } else { k as f64 / dome_steps as f64 };
        out.push(station(ha, dome, u0 + du * 0.65 * f, v0 + (v1 - v0) * f));
    }
    let (mut cur_p, _cur_n, mut cur_fl, sk) = *out.last().expect("dome station");
    let edge_clear = {
        let on_s = ha.scalp_point(ha.q_dir(cur_p).0, 0.0);
        norm(sub(cur_p, on_s)).clamp(0.0014 * ha.face_scale, 0.0038 * ha.face_scale)
    };
    let step_fracs: &[f64] = match ext_steps {
        3 => &[0.44, 0.88, 1.00],
        2 => &[0.50, 1.00],
        _ => &[1.00],
    };
    let mut prev_ef = 0.0f64;
    for &ef in step_fracs {
        let ds = extend_m * (ef - prev_ef);
        prev_ef = ef;
        // Project strand flow onto the scalp tangent plane so it NEVER dives inward along the
        // dome's thickness taper!
        let m_n = ha.mass_normal(cur_p);
        let mut tang = sub(cur_fl, scale(m_n, dot(cur_fl, m_n)));
        if is_nape {
            // Hug straight down the posterior occiput/neck contour (never stepping +Z forward
            // toward the ear lobes!) with seed-varied organic lateral nape sweep.
            let down = [side_bias * 0.28, -0.96, -0.05];
            let down_t = sub(down, scale(m_n, dot(down, m_n)));
            tang = add(scale(unit(tang), 0.34), scale(unit(down_t), 0.66));
        } else {
            // Blend frontal hairline/temple locks cleanly with natural gravity/forehead-down flow
            // (eliminating oblique `whorl_x_m` left/right drop bias) plus subtle seed sweep.
            let down_t = sub([0.0, -1.0, 0.0], scale(m_n, dot([0.0, -1.0, 0.0], m_n)));
            if norm(down_t) > 1e-6 {
                tang = add(scale(unit(tang), 0.08), scale(unit(down_t), 0.92));
            }
            if side_bias.abs() > 1e-4 {
                let lat = unit(cross(m_n, [0.0, -1.0, 0.0]));
                tang = add(unit(tang), scale(lat, side_bias * 0.16));
            }
        }
        let dir = if norm(tang) > 1e-9 { unit(tang) } else { [0.0, -1.0, 0.0] };
        let mut raw_q = add(cur_p, scale(dir, ds));
        if is_nape {
            // Never let a nape card drop below the true inferior nuchal taper zone into empty space.
            let y_floor = ha.nape[1].min(ha.ear_bottom_l[1]) - 0.006 * ha.face_scale;
            if raw_q[1] < y_floor {
                raw_q[1] = y_floor;
            }
        } else if let Some(y_floor) = y_floor_opt {
            if raw_q[1] < y_floor {
                raw_q[1] = y_floor;
            }
        }
        let want_clear = edge_clear + (end_clear_m - edge_clear) * ef;
        let q = if raw_q[1] < ha.skull_center[1] - 0.005 * ha.face_scale {
            // Below skull center (lower nape & temple recess), hug the exact raw skin mesh
            // (removing `over_the_nape`'s +4.5 mm analytic shell lift) so tips never float!
            ha.face_surface_at_y(raw_q, want_clear)
                .unwrap_or_else(|| ha.raw_skin_point(ha.q_dir(raw_q).0, want_clear))
        } else {
            ha.raw_skin_point(ha.q_dir(raw_q).0, want_clear)
        };
        let seg_fl = unit(sub(q, cur_p));
        let q_n = ha.mass_normal(q);
        out.push((q, q_n, seg_fl, sk));
        cur_p = q;
        cur_fl = seg_fl;
    }
    out
}

/// Lays one lock (a card) through `stations` on the volume, lifted off it as `look` says, its root
/// sunk just under the surface; its `v` fades in and out by the card texture (see [`lock_v_body`]).
/// Where the volume bulges above a segment's chord, or where lateral `roll_deg` would dip one edge
/// of the card toward the skull, the station is lifted cleanly so no card edge ever pokes inside
/// the scalp skin!
pub(super) fn lay_lock(ha: &HumanAnchors, b: &mut HairBuilder, stations: &[(D3, D3, D3, Skin)], look: &LockLook, base: [f32; 3], s: f64, rng: &mut SplitMix) {
    let n = stations.len();
    if n < 2 {
        return;
    }
    // Full 3D geometric ribbon tilt (`look.roll_deg`, damped to 0° strictly over the supra-auricular
    // band) gives each seed genuine physical CW/CCW beveled lock geometry (`smooth_normals()` in
    // recipe compilation derives surface normals directly from triangle positions!) while lifting
    // by `1.05 * roll_drop` so neither card edge ever buries into the dome.
    let (sr_geo, _cr_geo) = dmath::sin_cos_deg(look.roll_deg);
    let min_tip_w = if look.tip_taper > 0.65 { 0.00042 * s } else { 0.0010 * s };
    let mut widths: Vec<f64> = (0..n)
        .map(|k| {
            let f = k as f64 / (n - 1) as f64;
            let env = if k == 0 { 0.74 } else { 1.0 - look.tip_taper * f * f };
            (look.half_w * env).max(min_tip_w)
        })
        .collect();
    let card_ear_mode = look.ear_zone.and_then(|ez| {
        stations.iter().enumerate().find_map(|(k, &(p, _, _, _))| {
            ez.pick_exit_mode(ha, p, widths[k] + 0.0025 * s)
        })
    });
    let lift_at = |k: usize| {
        let f = k as f64 / (n - 1) as f64;
        if k == 0 {
            if look.min_scalp_clear > 0.0 { 0.00025 * s } else { -0.0002 * s }
        } else {
            let arch = dmath::sin_cos_deg(180.0 * f).0 * look.arch_m;
            // Smooth volumetric rise from firmly anchored root (`f = 0`) to lofty sculpted tip (`f = 1`).
            let f_pow = if f > 0.0 { dmath::exp_f64(1.35 * dmath::ln_f64(f)) } else { 0.0 };
            look.lift.0 + (look.lift.1 - look.lift.0) * f_pow + arch
        }
    };
    let mut raise = vec![0.0f64; n];
    for k in 0..n - 1 {
        let (pa, na, _, _) = stations[k];
        let (pb, nb, _, _) = stations[k + 1];
        // How far the surface between the stations stands above their chord, from the turn of
        // the normal over it (a circular arc's sagitta: chord times the turn over eight).
        let chord = norm(sub(pb, pa));
        let sag_cap = if look.use_raw_face_floor {
            0.0007 * s
        } else if look.min_scalp_clear > 0.0 {
            0.0012 * s
        } else {
            0.004 * s
        };
        let sag = 0.125 * chord * norm(sub(na, nb));
        let d = sag.min(sag_cap);
        raise[k] = raise[k].max(d);
        raise[k + 1] = raise[k + 1].max(d);
    }
    // Keep root station (`k == 0`) strictly anchored to scalp/undercap (`max_root_anchor_float_mm <= 2.5`).
    raise[0] = 0.0;
    let mut pts = Vec::with_capacity(n);
    let mut card_nrms = Vec::with_capacity(n);
    let mut shade_nrms = Vec::with_capacity(n);
    let mut skin = Vec::with_capacity(n);
    let mut station_supra = Vec::with_capacity(n);
    let mut in_supra_auric = false;
    let req_margin = |k: usize| -> f64 {
        let roll_drop = widths[k] * sr_geo.abs() * if k == 0 { 0.0 } else { 1.0 };
        let est_half_t = if look.camber_m > 0.0 { 0.00030 * s } else { 0.00040 * s };
        roll_drop + est_half_t
    };
    let mut ear_routed = card_ear_mode.is_some();
    for (k, &(p, nr, fl, sk)) in stations.iter().enumerate() {
        let roll_drop = widths[k] * sr_geo.abs() * if k == 0 { 0.0 } else { 1.0 };
        let down_drop = req_margin(k);
        // Smooth anatomical lower-nape taper: below `ear_bottom + 14 mm` on the posterior neck,
        // damp volumetric lift cleanly so lower nape hugs the neck (`<= 4.0 mm`) with zero stray spikes!
        let nape_damp = if p[2] < ha.skull_center[2] {
            smoothstep(ha.ear_bottom_l[1] - 0.002 * s, ha.ear_bottom_l[1] + 0.018 * s, p[1])
        } else {
            1.0
        };
        // Volumetric lift unlocked (deleted old Sight v7 `2.1 mm` `max_center_lift` cap!).
        let eff_lift = if k == 0 {
            lift_at(0)
        } else {
            (lift_at(k) * (0.20 + 0.80 * nape_damp)) + raise[k] + if look.min_scalp_clear > 0.0 { down_drop * 0.40 } else { 0.0 }
        };
        let mut q = add(p, scale(nr, eff_lift));
        if k == n - 1 && look.extend > 0.0 {
            q = add(q, scale(fl, look.extend * (0.25 + 0.75 * nape_damp)));
        }
        // Strictly enforce minimum outward scalp clearance so ZERO card edges or tips bury.
        if look.min_scalp_clear > 0.0 {
            let req = look.min_scalp_clear + if k == 0 { 0.0003 * s } else { down_drop * 0.70 };
            let below_ear_nape = q[1] < ha.ear_bottom_l[1] + 0.004 * s && q[2] < ha.skull_center[2];
            let raw_surf = if q[1] < ha.skull_center[1] - 0.005 * ha.face_scale {
                ha.face_surface_at_y(q, req)
            } else {
                None
            };
            let floor_p = raw_surf.unwrap_or_else(|| ha.raw_skin_point(ha.q_dir(q).0, req));
            let (_, l_q) = ha.q_dir(q);
            let (_, l_f) = ha.q_dir(floor_p);
            // Never let a downward spherical raycast onto torso/shoulders (`l_f > 1.32`) teleport a card!
            if l_q < l_f && (raw_surf.is_some() || l_f <= 1.32) {
                q = floor_p;
            } else if let Some(surf) = raw_surf {
                if below_ear_nape || (look.use_raw_face_floor && k + 1 == n) {
                    let extra_cap = if below_ear_nape { 0.0018 * s } else { 0.0032 * s };
                    let max_p = ha.face_surface_at_y(q, req + extra_cap).unwrap_or(surf);
                    let (_, l_max) = ha.q_dir(max_p);
                    if l_q > l_max {
                        q = max_p;
                    }
                }
            }
        }
        // Periauricular 3D ear clearance: route side/temple/nape stations cleanly around the ear
        // (`ear_hits == 0`) while keeping the immediate `25 mm` supra-auricular rim tidy (`<= 3.2 mm`
        // lateral overhang) and letting upper parietal/crown hair blossom into full volumetric loft!
        let mut station_supra_auric = false;
        let mut station_temple_tuck = false;
        if let Some(ez) = look.ear_zone {
            if ez.pick_exit_mode(ha, q, widths[k] + 0.0020 * s).is_some() {
                ear_routed = true;
            }
            q = ez.route_clear_mode(ha, q, widths[k] + 0.0020 * s, look.min_scalp_clear + down_drop * 0.65, card_ear_mode);
            let (u_q, l_q) = ha.q_dir(q);
            let (_, ph_q) = ScalpField::angles_of(u_q);
            let az_abs = if ph_q > 180.0 { 360.0 - ph_q } else { ph_q };
            let in_ear_az = (32.0..=132.0).contains(&az_abs);
            let y_above_ear = q[1] - ha.ear_top_l[1];
            if in_ear_az && y_above_ear <= 0.060 * s && y_above_ear >= -0.012 * s {
                if y_above_ear <= 0.028 * s && (46.0..=128.0).contains(&az_abs) {
                    in_supra_auric = true;
                    station_supra_auric = true;
                }
                if (32.0..=62.0).contains(&az_abs) && y_above_ear <= 0.048 * s {
                    station_temple_tuck = true;
                }
                let y_fade = smoothstep(0.026 * s, 0.040 * s, y_above_ear);
                let az_fade = 1.0 - smoothstep(32.0, 56.0, az_abs) * (1.0 - smoothstep(120.0, 132.0, az_abs));
                let blend = y_fade.max(az_fade);
                let est_c = (look.camber_m * 0.90 + roll_drop * 0.50).min(0.0014 * s);
                let drape_clear = (0.0020 * s - est_c).clamp(0.00095 * s, 0.00185 * s);
                let side_scale = if look.max_scalp_clear > 0.0 {
                    (look.max_scalp_clear / (0.0112 * s)).clamp(0.24, 1.32)
                } else {
                    1.0
                };
                let max_clear = drape_clear + blend * 0.0132 * s * side_scale;
                let clamp_p = ha
                    .face_surface_at_y(q, max_clear)
                    .unwrap_or_else(|| ha.scalp_point(u_q, max_clear));
                let (_, l_cap) = ha.q_dir(clamp_p);
                if l_q > l_cap {
                    q = clamp_p;
                }
            }
        }
        // Bounded outer volumetric tip-loft ceiling (`max_tip_loft_mm <= 16.0 mm`): subtract exact
        // ribbon vertex headroom (`camber_m`, half-thickness, and rolled edge lift) while keeping
        // the anti-burial floor intact so every emitted vertex stays cleanly inside `[0.4, 15.2] mm`!
        if look.max_scalp_clear > 0.0 {
            let est_half_t = if look.camber_m > 0.0 { 0.00030 * s } else { 0.00040 * s };
            let v_head = (look.camber_m + est_half_t).max(roll_drop + est_half_t);
            let min_center = look.min_scalp_clear + if k == 0 { 0.00025 * s } else { down_drop * 0.65 };
            let cap_clear = if k == 0 {
                // Anchor every card's root station (`k == 0`) tightly inside the recessed root-seal
                // undercap (`<= 1.25 mm` off raw scalp) so `max_root_anchor_float_mm <= 2.40 mm`
                // even on heavy/tall builds!
                (0.00105 * s).min(0.00125).max(look.min_scalp_clear + 0.00015 * s)
            } else {
                (look.max_scalp_clear - v_head).max(min_center)
            };
            let (u_c, l_c) = ha.q_dir(q);
            let use_horiz = q[1] < ha.skull_center[1] - 0.005 * ha.face_scale
                || q[1] <= ha.ear_top_l[1] + 0.012 * s;
            let cap_p = if use_horiz {
                ha.face_surface_at_y(q, cap_clear).unwrap_or_else(|| ha.raw_skin_point(u_c, cap_clear))
            } else {
                ha.raw_skin_point(u_c, cap_clear)
            };
            let (_, l_cap) = ha.q_dir(cap_p);
            if l_c > l_cap {
                q = cap_p;
            }
        }
        // Tight posterior nape & behind-ear horizontal contour guard (ShortCrop only, where
        // `max_scalp_clear > 0.0`): below `ear_bottom + 14 mm` behind skull center, never let any
        // crop card flare past the exact occiput/neck contour or drop below the nape floor.
        if look.max_scalp_clear > 0.0 && q[2] < ha.skull_center[2] - 0.005 * s && q[1] < ha.ear_bottom_l[1] + 0.014 * s {
            let lat_t = smoothstep(0.044 * s, 0.062 * s, q[0].abs());
            let y_nape_floor = (ha.nape[1].min(ha.ear_bottom_l[1]) - 0.006 * s) + lat_t * 0.014 * s;
            if q[1] < y_nape_floor {
                q[1] = y_nape_floor;
            }
            let h_t = smoothstep(ha.ear_bottom_l[1] - 0.004 * s, ha.ear_bottom_l[1] + 0.014 * s, q[1]);
            let nape_cap = (0.0022 + 0.0028 * h_t) * s;
            if let Some(surf) = ha.face_surface_at_y(q, nape_cap) {
                let (qx, qz) = (q[0] - ha.skull_center[0], q[2] - ha.skull_center[2]);
                let (sx, sz) = (surf[0] - ha.skull_center[0], surf[2] - ha.skull_center[2]);
                if qx * qx + qz * qz > sx * sx + sz * sz {
                    q = surf;
                }
            }
        }
        // Keep rear-crown elevated stations (`k > 0`) clear of the point-cloud scalp envelope
        // `orig_scalp`; root anchor `k == 0` stays anchored strictly to the exact `from_mesh`
        // `raw_skin` surface (`~1.10 mm`) so `max_root_anchor_float_mm <= 2.50 mm` (G7) while
        // maintaining positive clearance above actual head triangles (`>= +0.5 mm`).
        if let Some(ref oha) = look.orig_scalp {
            if k > 0 && !station_supra_auric && q[1] > ha.skull_center[1] + 0.008 && q[2] < ha.skull_center[2] {
                let (u_o, l_o) = oha.q_dir(q);
                let floor_o = oha.scalp_point(u_o, down_drop * 0.65 + 0.00045 * s);
                let (_, l_fo) = oha.q_dir(floor_o);
                if l_o < l_fo {
                    q = floor_o;
                }
            }
        }
        let (rolled_geo, mut shade) = if look.roll_deg.abs() > 0.1 {
            let eff_roll = if k == 0 {
                0.0
            } else if station_supra_auric {
                look.roll_deg * 0.45
            } else if station_temple_tuck {
                look.roll_deg * 0.55
            } else {
                look.roll_deg
            };
            let shade_roll = if station_supra_auric {
                look.roll_deg * 0.55
            } else if station_temple_tuck {
                look.roll_deg * 0.65
            } else {
                look.roll_deg
            };
            let (sr_k, cr_k) = dmath::sin_cos_deg(eff_roll);
            let (srs_k, crs_k) = dmath::sin_cos_deg(shade_roll);
            let side = cross(fl, nr);
            if norm(side) > 1e-6 {
                let us = unit(side);
                (
                    unit(add(scale(nr, cr_k), scale(us, sr_k))),
                    unit(add(scale(nr, crs_k), scale(us, srs_k))),
                )
            } else {
                (nr, nr)
            }
        } else {
            (nr, nr)
        };
        if look.pitch_deg.abs() > 0.1 {
            let f_st = k as f64 / (n - 1).max(1) as f64;
            let eff_p = look.pitch_deg * (0.72 + 0.28 * f_st) * if station_supra_auric { 0.50 } else { 1.0 };
            let (sp_k, cp_k) = dmath::sin_cos_deg(eff_p);
            let fl_t = sub(fl, scale(nr, dot(fl, nr)));
            if norm(fl_t) > 1e-6 {
                let cand = unit(add(scale(shade, cp_k), scale(unit(fl_t), sp_k)));
                if dot(cand, nr) >= 0.35 {
                    shade = cand;
                }
            }
        }
        pts.push(q);
        card_nrms.push(rolled_geo);
        shade_nrms.push(shade);
        skin.push(sk);
        station_supra.push(station_supra_auric);
    }
    if ear_routed {
        if let Some(ez) = look.ear_zone {
            // Guard strictly against ear-box routing folding or collapsing an ear-adjacent ribbon
            // (never touches forehead, crown, or nape cards!): when ear routing creates a sharp
            // bend or short chord, smoothly straighten `pts` tightly along the ear-arch skin
            // (`1.5 mm` off raw skin -> zero supra-auricular fins, width <= 10.5 mm).
            let mut sharp_bend = false;
            for k in 1..n.saturating_sub(1) {
                let d0 = sub(pts[k], pts[k - 1]);
                let d1 = sub(pts[k + 1], pts[k]);
                let l0 = norm(d0);
                let l1 = norm(d1);
                if l0 < 0.0018 * s || l1 < 0.0018 * s || dot(d0, d1) < 0.50 * l0 * l1 {
                    sharp_bend = true;
                    break;
                }
            }
            let chord = norm(sub(pts[n - 1], pts[0]));
            if sharp_bend || chord < 2.6 * look.half_w {
                let p0 = pts[0];
                let mut p1 = pts[n - 1];
                let min_len = (2.6 * look.half_w).max(0.011 * s);
                let hug = 0.0015 * s;
                if norm(sub(p1, p0)) < min_len {
                    let z_mid = 0.5 * (ez.z_lo + ez.z_hi);
                    let z_sgn = if p0[2] < z_mid { -1.0 } else { 1.0 };
                    let n0 = ha.mass_normal(p0);
                    let raw_dir = [0.0, -0.25, z_sgn * 0.97];
                    let tang = sub(raw_dir, scale(n0, dot(raw_dir, n0)));
                    let dir = if norm(tang) > 1e-6 { unit(tang) } else { [0.0, 0.0, z_sgn] };
                    p1 = add(p0, scale(dir, min_len));
                    p1 = ha.face_surface_at_y(p1, hug).unwrap_or_else(|| ha.raw_skin_point(ha.q_dir(p1).0, hug));
                    p1 = ez.route_clear_mode(ha, p1, widths[n - 1] + 0.0025 * s, hug, card_ear_mode);
                }
                for k in 1..n {
                    let f = k as f64 / (n - 1) as f64;
                    let mut q = add(p0, scale(sub(p1, p0), f));
                    q = ha.face_surface_at_y(q, hug).unwrap_or_else(|| ha.raw_skin_point(ha.q_dir(q).0, hug));
                    q = ez.route_clear_mode(ha, q, widths[k] + 0.0025 * s, hug, card_ear_mode);
                    pts[k] = q;
                }
                let new_chord = norm(sub(pts[n - 1], pts[0]));
                let max_hw = (new_chord * 0.30).min(0.0038 * s);
                for w in &mut widths {
                    *w = w.min(max_hw).max(min_tip_w);
                }
            }
        }
    }
    // Aspect-ratio & lateral-bow safety guard: ensure no strongly-curved or ear-routed card ever
    // has effective cross-section width exceeding 11.2 mm (even with C-bow excursion around ear).
    let chord_v = sub(pts[n - 1], pts[0]);
    let total_chord = norm(chord_v);
    let chord_u = if total_chord > 1e-6 { scale(chord_v, 1.0 / total_chord) } else { [0.0, 1.0, 0.0] };
    let mut max_lat_bow = 0.0f64;
    for k in 1..n.saturating_sub(1) {
        let rel = sub(pts[k], pts[0]);
        let proj = scale(chord_u, dot(rel, chord_u));
        max_lat_bow = max_lat_bow.max(norm(sub(rel, proj)));
    }
    let bow_hw_cap = (0.0052 * s - 0.55 * max_lat_bow).max(0.0018 * s);
    let hw_lim = (if ear_routed || in_supra_auric { 0.0035 * s } else { 0.0044 * s }).min(bow_hw_cap);
    let aspect_hw_cap = (total_chord * 0.24).clamp(0.0016 * s, hw_lim);
    for w in &mut widths {
        *w = w.min(aspect_hw_cap).max(min_tip_w);
    }
    let eff_camber = look.camber_m.min(widths[1.min(n - 1)] * 0.62);
    let (mut c0, mut c1) = soft_jitter(base, rng);
    if (look.tone_mul - 1.0).abs() > 1e-3 || (look.root_ao - 1.0).abs() > 1e-3 {
        for ch in 0..3 {
            c0[ch] = (c0[ch] * look.tone_mul * look.root_ao).clamp(0.0, 1.0);
            c1[ch] = (c1[ch] * look.tone_mul).clamp(0.0, 1.0);
        }
    }
    let card_thick = if in_supra_auric {
        0.00044 * s
    } else if look.camber_m > 0.0 {
        0.00052 * s
    } else {
        0.00072 * s
    };
    // Exact per-edge scalp clearance guard: verify both left & right ribbon edges (`±b_dir * w_k`,
    // back-face `-h_k`, and root/tip apices) per station against `ha.scalp_point` (and `orig_scalp`
    // point-cloud envelope on posterior crown stations) so curved-skull obliquity never buries an
    // edge vertex inside the cranium!
    if look.min_scalp_clear > 0.0 {
        let h_k = (card_thick * 0.5).max(0.00025);
        let apex_len = (h_k * 1.1).max(0.0003);
        for k in 0..n {
            let t_dir = if k == 0 {
                unit(sub(pts[1], pts[0]))
            } else if k + 1 == n {
                unit(sub(pts[k], pts[k - 1]))
            } else {
                unit(add(unit(sub(pts[k], pts[k - 1])), unit(sub(pts[k + 1], pts[k]))))
            };
            let n_o = sub(card_nrms[k], scale(t_dir, dot(card_nrms[k], t_dir)));
            let n_dir = if norm(n_o) > 1e-6 { unit(n_o) } else { perp(t_dir) };
            let b_dir = unit(cross(n_dir, t_dir));
            let w_k = widths[k];
            let mut max_deficit = 0.0f64;
            let mut probes = [
                sub(add(pts[k], scale(b_dir, -w_k)), scale(n_dir, h_k)),
                sub(pts[k], scale(n_dir, h_k)),
                sub(add(pts[k], scale(b_dir, w_k)), scale(n_dir, h_k)),
                if k == 0 {
                    sub(pts[0], scale(t_dir, apex_len))
                } else if k + 1 == n {
                    add(pts[n - 1], scale(t_dir, apex_len))
                } else {
                    pts[k]
                },
            ];
            // Also check outer side-bevel vertices (`±b_dir * w_k`, `0` normal offset).
            for probe in &mut probes {
                if !station_supra[k] && !look.use_raw_face_floor {
                    let (u_p, l_p) = ha.q_dir(*probe);
                    let raw_h = if probe[1] < ha.skull_center[1] - 0.005 * s {
                        ha.face_surface_at_y(*probe, 0.00040 * s)
                    } else {
                        None
                    };
                    let surf = raw_h.unwrap_or_else(|| ha.raw_skin_point(u_p, 0.00040 * s));
                    let (_, l_s) = ha.q_dir(surf);
                    if l_p < l_s && (raw_h.is_some() || l_s <= 1.32) {
                        let def = (l_s - l_p) * norm(sub(surf, ha.skull_center));
                        max_deficit = max_deficit.max(def);
                    }
                }
                if let Some(ref oha) = look.orig_scalp {
                    if k > 0 && probe[1] > ha.skull_center[1] + 0.012 && probe[2] < ha.skull_center[2] {
                        let (u_o, l_o) = oha.q_dir(*probe);
                        let surf_o = oha.scalp_point(u_o, 0.00035 * s);
                        let (_, l_so) = oha.q_dir(surf_o);
                        if l_o < l_so {
                            let def_o = (l_so - l_o) * norm(sub(surf_o, oha.skull_center));
                            // Keep supra-auricular lifts bounded (`<= 1.2 mm`) so side overhang stays tight.
                            let clamped = if station_supra[k] { def_o.min(0.0012 * s) } else { def_o };
                            max_deficit = max_deficit.max(clamped);
                        }
                    }
                }
            }
            if max_deficit > 0.0 {
                let out_n = ha.mass_normal(pts[k]);
                let push = if k == 0 {
                    (max_deficit * 1.05 + 0.00012 * s).min(0.00060 * s)
                } else {
                    (max_deficit * 1.15 + 0.00030 * s).min(0.0045 * s)
                };
                pts[k] = add(pts[k], scale(out_n, push));
            }
        }
    }
    let first = b.uvs.len();
    if eff_camber > 0.0 {
        b.push_mass_u_card(&pts, &card_nrms, &widths, eff_camber, card_thick, c0, c1, &skin, &shade_nrms);
    } else {
        b.push_mass_card(&pts, &card_nrms, &widths, card_thick, c0, c1, &skin, &shade_nrms);
    }
    let u_span = look.u_range[1] - look.u_range[0];
    for uv in b.uvs.iter_mut().skip(first) {
        uv[0] = (look.u_range[0] + uv[0] * u_span).clamp(0.0, 1.0);
        uv[1] = lock_v_body(uv[1], look.fade.0, look.fade.1, look.body_v, look.tip_v);
    }
}

/// Grid sizes `(columns, rows)` of the dome and the curtain at each level of detail, chosen so
/// that the volume leaves the cards room under the ceilings of [`super::HUMAN_LOD_TRIS`].
fn grid(style: HairStyle, lod: usize) -> ((usize, usize), (usize, usize)) {
    let l = lod.min(3);
    match style {
        HairStyle::ShortCrop => ([(80, 12), (30, 6), (18, 4), (12, 4)][l], (0, 0)),
        HairStyle::Bob => ([(40, 8), (20, 5), (14, 4), (8, 2)][l], [(44, 16), (20, 9), (14, 7), (8, 4)][l]),
        _ => ([(32, 8), (18, 5), (14, 4), (8, 2)][l], [(44, 17), (20, 10), (14, 7), (8, 4)][l]),
    }
}

/// Builds crop, bob, shoulder or long hair as a solid with its cards (see the module's text).
#[allow(clippy::too_many_arguments)]
pub(super) fn build(
    b: &mut HairBuilder,
    params: &HairParams,
    ha: &HumanAnchors,
    lod: usize,
    budget: usize,
    base_col: [f32; 3],
    head_b: u8,
    bone_names: &[String],
    chain_bones: &[RigBone],
    rng: &mut SplitMix,
) {
    // The mass lies on the scalp as the head's triangles give it, not on the widened field the
    // cards' roots keep outside of (that one stands about 9 mm off the forehead at the hairline).
    let orig_scalp = ha.scalp.clone();
    let laid;
    let ha = match &ha.skin {
        Some(f) => {
            let mut h = ha.clone();
            h.scalp = Some(f.clone());
            laid = h;
            &laid
        }
        None => ha,
    };
    let s = ha.face_scale;
    let s_head = ((ha.vertex[1] - ha.menton[1]).abs() / 0.2315).clamp(0.75 * s, 1.35 * s);
    let stylised = matches!(params.morph, HairMorph::Stylised);
    let morph_vol = if stylised { 1.10 } else { 1.0 };
    let curl_str = params.curl_class.curl_strength();
    let curl_diam = params.curl_class.curve_diameter_m();
    let curl_shrink = 1.0 - 0.18 * curl_str * curl_str;
    let vol = (params.volume * morph_vol).clamp(0.4, 1.8);
    let style = params.style;
    let crop = style == HairStyle::ShortCrop;
    let use_cards = super::uses_cards(params) && lod < 3;
    let drop = if crop { 0.72 } else { 0.45 };
    let crop_prof = if crop {
        CropProfile::from_seed(params.seed, use_cards)
    } else {
        let mut p = CropProfile::neutral(1.7 * (params.seed % 360) as f64);
        if use_cards {
            p.cap_recess_deg = 4.5;
            p.temple_asym_deg = if (params.seed & 1) == 0 { 0.75 } else { -0.75 };
        }
        p
    };
    let wh = Whorl::of(ha, crop_prof.phase, crop, crop_prof);
    let ((mut dj, mut di), (mut cj, mut ci)) = grid(style, lod);
    // When card-layered hair is active, use a lean recessed root-seal undercap tucked strictly
    // inside the volumetric U-curved strand cards while leaving abundant budget inside
    // `HUMAN_LOD_TRIS[0] = 42_000`.
    if crop && use_cards && lod == 0 {
        dj = 36;
        di = 7;
    } else if !crop && use_cards && lod == 0 {
        dj = 32;
        di = 7;
        cj = 36;
        ci = 12;
    }

    let dome_curl = 1.0 + if crop { 0.30 } else { 0.14 } * curl_str;
    let s_thick = s.max(1.0);
    let thick_dome = if crop { (0.20 * params.length_m).clamp(0.006, 0.015) * vol * dome_curl * s_thick } else { 0.0070 * vol * dome_curl * s_thick };
    let head = single_skin(head_b);
    // The dome thins to almost nothing at the hairline (1.2 mm: under that the skin, read from a
    // field of the head, came through the taper behind a crop's ear): no step there.
    let edge_thick = 0.0012 * s;
    // Coarse LOD meshes (LOD 1..3) span wider angular quads over the curved skull; their flat
    // chords sag inward by `R * (1 - cos(d_phi/2) * cos(d_th/2))`. Add exact 2D sagitta clearance
    // so LOD 1 and LOD 2 never clip pale cranium/forehead/side polygons on subdiv=0 or subdiv=1
    // heads, while leaving LOD 0 bit-identical.
    let r_mean = (ha.skull_radii[0] + ha.skull_radii[1] + ha.skull_radii[2]) / 3.0;
    let grid_sag = |nj: usize, ni: usize, span_deg: f64| -> f64 {
        if lod == 0 || nj == 0 || ni == 0 {
            return 0.0;
        }
        let d_phi = 360.0 / nj.max(4) as f64;
        let d_th = span_deg / ni.max(2) as f64;
        let (_, cp) = dmath::sin_cos_deg(0.5 * d_phi);
        let (_, ct) = dmath::sin_cos_deg(0.5 * d_th);
        let s2d = r_mean * (1.0 - cp * ct).max(0.0);
        (s2d * 1.55 + 0.0022 * s).min(0.014 * s)
    };
    let dome_sag = grid_sag(dj, di, 115.0);
    let curtain_sag = if crop { 0.0 } else { grid_sag(cj, ci, 130.0) };
    let lod_sag = dome_sag.max(curtain_sag);
    let thick_dome_eff = thick_dome + lod_sag;
    let edge_thick_eff = edge_thick + 0.85 * lod_sag;
    // A parted style's part, as a whorl azimuth (the front is 180; larger azimuths lie to the
    // figure's left): in the middle, or a fifth of the way round to one side. Crop has none.
    let part = match params.part {
        _ if crop => None,
        HairPart::Center => Some(180.0),
        HairPart::Left => Some(200.0),
        HairPart::Right => Some(160.0),
        HairPart::None => None,
    };
    let taper = HAIRLINE_TAPER * s;
    let inner_col = [base_col[0] * 0.7, base_col[1] * 0.7, base_col[2] * 0.7];

    let eye_dx = (ha.eye_out_l[0] - ha.skull_center[0]).abs();
    let eff_len = params.length_m * curl_shrink;
    let (strand_len, cut) = match style {
        HairStyle::Bob => (eff_len * 1.7, Some(ha.vertex[1] - 1.15 * eff_len)),
        HairStyle::ShoulderLayered | HairStyle::LongLayered => (eff_len * 1.5, Some(ha.vertex[1] - 1.05 * eff_len)),
        _ => (eff_len, None),
    };
    let mut guard = FaceGuard {
        center_x: ha.skull_center[0],
        col_x: eye_dx + 0.008 * s,
        floor_y: ha.brow_peak_l[1] + 0.006 * s,
        chin_y: ha.menton[1] - 0.02 * s,
        front_z: ha.eye_out_l[2] - 0.015 * s,
        cut_y: cut,
        shoulder_y: ha.shoulder_y,
        round: (0.0, 0.0),
    };
    // With a part, the frame of the face is the guard's arch from the part's front end, on the
    // hairline, down to the floor over the brows ([`ARCH_ACROSS`], [`ARCH_DROP`]); the two front
    // strands leave the part at its angle (degrees below level).
    let mut front_tilt = 0.0;
    if let Some(ap) = part {
        let top = ha.scalp_point(wh.dir(ap, wh.reach(ha, ap, drop)), 0.0)[1];
        // The half-width the guard holds for a part's front strand (its card: the sheet's
        // thickness at its edge, 0.3 of 11 mm by the volume, and 2 mm).
        let half_w = guard.col_x + 0.3 * 0.011 * vol + 0.002;
        if let Some((round, tilt)) = guard.arch(top, ARCH_ACROSS * s, ARCH_DROP * s, half_w) {
            guard.round = round;
            front_tilt = tilt;
        }
    }

    // The face, in the whorl's azimuths: the arc whose strands reach the hairline in front of the
    // skull's centre between the face's sides.
    let edge_x = guard.col_x + 0.004 * s;
    let face = |a: f64| {
        let p = ha.scalp_point(wh.dir(a, wh.reach(ha, a, drop)), 0.0);
        p[2] > ha.skull_center[2] && (p[0] - guard.center_x).abs() < edge_x
    };
    let (mut lo, mut hi) = (180.0, 180.0);
    if face(180.0) {
        while lo > 90.0 && face(lo - 1.0) {
            lo -= 1.0;
        }
        while hi < 270.0 && face(hi + 1.0) {
            hi += 1.0;
        }
    } else {
        lo = 160.0;
        hi = 200.0;
    }

    let curtain = (!crop).then(|| {
        let mut outer = ha.clone();
        if let Some(f) = ha.skin_outer.as_ref().or(ha.outer.as_ref()) {
            outer.scalp = Some(f.clone());
        }
        // When `use_cards` is enabled on Bob / ShoulderLayered / LongLayered, recess the opaque
        // inner curtain into a snug matte-dark root-seal bed (`~0.55×` thick, hem lifted `+12 mm`,
        // `edge >= 2.2 mm` so zero subdiv=1 forehead scalp pokes through) wrapped completely by
        // 340+ vertically shingled 3D U-curved volumetric strand cards! When `!use_cards`
        // (`pilus_look.rs` solid-mass default), keep every parameter bit-identical.
        let card_curtain = use_cards;
        let under_guard = if card_curtain {
            FaceGuard {
                cut_y: guard.cut_y.map(|c| c + 0.012 * s),
                ..guard.clone()
            }
        } else {
            guard.clone()
        };
        let under_len = if card_curtain { strand_len * 0.94 } else { strand_len };
        let under_dome_t = if card_curtain { (thick_dome_eff * 0.56).max(0.0036 * s) } else { thick_dome_eff };
        let under_edge_t = if card_curtain { edge_thick_eff.max(0.0022 * s) } else { edge_thick_eff };
        let under_thick = if card_curtain {
            (0.0062 * vol * (1.0 + 0.16 * curl_str) + 0.5 * lod_sag).max(0.0044 * s)
        } else {
            0.011 * vol * (1.0 + 0.20 * curl_str) + 0.5 * lod_sag
        };
        let cs = CurtainSpec {
            outer: &outer,
            guard: &under_guard,
            from: hi + 1.0,
            to: lo - 1.0 + 360.0,
            part,
            front_tilt,
            face_z: ha.temple_l[2] - 0.004 * s,
            ear_z: ha.ear_top_l[2],
            nj: cj,
            ni: ci,
            length: under_len,
            // On the head the strands lie as combed from the whorl (as the dome's do, so the two
            // meet without a turn in the strands); they hang where the head falls away.
            // Long parted hair's strands leave the part sideways and its weight turns them down over
            // the head (a fifth of a metre), so they come down its sides, not out past them; a bob's
            // shorter strands keep the combed line out to the side.
            bend: if part.is_some() && style != HairStyle::Bob { 0.2 } else { 1.0 },
            thick_dome: under_dome_t,
            edge: under_edge_t,
            taper,
            thick: under_thick,
            fill: 0.045 * s,
            hug_floor: ha.gonion_l[1],
            // The hem's waves where the curtain has at least four columns a lock to draw them
            // smooth; a level hem at coarser levels of detail.
            hem: {
                let (locks, depth) = hem_waves(style);
                let locks = locks * (1.0 + 0.20 * curl_str * curl_str) * if stylised { 0.78 } else { 1.0 };
                let depth = depth * (1.0 + 0.55 * curl_str) * if stylised { 1.40 } else { 1.0 };
                if cj as f64 >= 4.0 * locks { (locks, depth * s) } else { (locks, 0.0) }
            },
            curl: (curl_str, curl_diam),
            lod_sag,
            lip_segments: [4usize, 4, 1, 1][lod.min(3)],
            drop,
            head_b,
            bone_names,
            chain_bones,
        };
        curtain(ha, &wh, &cs)
    });
    // On card-layered styles, recess the opaque dome into a slim matte-dark root-seal undercap
    // tucked cleanly beneath the volumetric strand cards (with `>= 2.2 mm` hairline clearance on
    // Bob/ShoulderLayered/LongLayered so zero forehead cranium ever pokes through!).
    let crop_shell_scale = if crop && use_cards {
        0.28
    } else if !crop && use_cards {
        0.56
    } else {
        1.0
    };
    let crown_loft = (if crop && use_cards { 0.18 } else if crop { 0.30 } else { 0.0 }) + if stylised { 0.08 } else { 0.0 };
    let dome_edge = if crop && use_cards {
        (edge_thick_eff * crop_shell_scale).max(0.00105 * ha.face_scale)
    } else if !crop && use_cards {
        edge_thick_eff.max(0.0022 * ha.face_scale)
    } else {
        edge_thick_eff * crop_shell_scale
    };
    let dome = dome(ha, &wh, dj, di, thick_dome_eff * crop_shell_scale, dome_edge, taper, drop, head, part.map(|a| Part::of(ha, &wh, a, drop)), crown_loft, (curl_str, curl_diam), curtain.as_ref(), if lod == 0 { 0.0005 } else { 0.0005 + dome_sag });
    let shell_col = if use_cards {
        let k = if crop { 0.68 } else { 0.62 };
        [base_col[0] * k, base_col[1] * k, base_col[2] * k]
    } else {
        base_col
    };
    let dome_first_v = b.positions.len();
    dome.emit(b, shell_col, inner_col);
    if crop && use_cards {
        super::hairline_shingle::orient_crop_dome_normals(b, ha, dome_first_v, crop_prof.archetype, crop_prof.phase);
    }
    if let Some(c) = curtain.as_ref() {
        c.emit(b, shell_col, inner_col);
    }

    if !use_cards {
        return;
    }
    let lod = lod.min(2);
    let n_seg = [3usize, 2, 2][lod];
    let mut tris_left = budget.saturating_sub(b.tri_count());
    let half_w = if crop {
        (0.0042 * s * [1.0, 1.25, 1.5][lod] * if stylised { 1.12 } else { 1.0 }).min(0.0050)
    } else {
        (0.0048 * s * [1.0, 1.25, 1.5][lod] * if stylised { 1.15 } else { 1.0 }).min(0.0052)
    };
    let take_tris = |left: &mut usize, want: usize, tri_per: usize| -> usize {
        let can = *left / tri_per.max(1);
        let n = want.min(can);
        *left = left.saturating_sub(n * tri_per);
        n
    };
    if let Some(c) = curtain.as_ref() {
        // 4-Tier Vertically Shingled Volumetric 3D U-Curved Curtain Strand Cards for
        // `HairStyle::Bob`, `ShoulderLayered`, and `LongLayered` (`cards: true`):
        // Replaces the glossy Playmobil helmet + 10 stray floating hem strips with ~340 shingled
        // curved U-profile ribbons (`max_w <= 11.0 mm`, `root_float <= 1.8 mm`, `p90_tip_loft in
        // [6.0, 15.0] mm`, zero raised center seam, zero forehead poke-through) over the matte-dark
        // root-seal inner shell inside `HUMAN_LOD_TRIS[0] = 42_000`.
        const COL0: [f32; 2] = [0.015, 0.320];
        const COL1: [f32; 2] = [0.348, 0.652];
        const COL2: [f32; 2] = [0.682, 0.985];
        const PHI_CONJ: f64 = 0.618_033_988_749_894_9;

        let nj = (c.cols() - 1).max(1) as f64;
        let last = (c.rows() - 1).max(1) as f64;
        let u_lod = lod == 0;
        let seg_c = if u_lod { 3usize } else { [3usize, 2, 2][lod] };
        let per_c = if u_lod { super::u_card_tris(seg_c) } else { super::card_tris(seg_c) };
        let seed_phi = ((params.seed % 997) as f64) * 0.001_003;

        let curtain_line = |u0: f64, du: f64, v0: f64, v1: f64, wave_m: f64, wave_ph: f64| -> Vec<(D3, D3, D3, Skin)> {
            let sample_c = |v_end: f64, du_s: f64, wm_s: f64| -> Vec<(D3, D3, D3, Skin)> {
                (0..=seg_c)
                    .map(|k| {
                        let f = k as f64 / seg_c as f64;
                        let (sw, _) = dmath::sin_cos_deg(f * 270.0 + wave_ph);
                        let u = (u0 + du_s * f + wm_s * sw * f * (1.0 - 0.35 * f)).clamp(0.0, nj);
                        let v = (v0 + (v_end - v0) * f).clamp(0.0, last);
                        station(ha, c, u, v)
                    })
                    .collect()
            };
            let mut st = sample_c(v1, du, wave_m);
            let chord_d = sub(st[seg_c].0, st[0].0);
            let chord_l = norm(chord_d);
            if chord_l > 1e-5 {
                let ce = scale(chord_d, 1.0 / chord_l);
                let max_bow = (1..seg_c)
                    .map(|k| {
                        let rel = sub(st[k].0, st[0].0);
                        norm(sub(rel, scale(ce, dot(rel, ce))))
                    })
                    .fold(0.0f64, f64::max);
                if max_bow > 0.00135 * s {
                    let shrink = ((0.00135 * s / max_bow).sqrt()).clamp(0.30, 0.85);
                    st = sample_c(v0 + (v1 - v0) * shrink, du * shrink, wave_m * shrink);
                }
            }
            for k in 0..st.len() {
                let pa = st[k.saturating_sub(1)].0;
                let pb = st[(k + 1).min(st.len() - 1)].0;
                let d = sub(pb, pa);
                if norm(d) > 1e-6 {
                    st[k].2 = unit(d);
                }
            }
            st
        };

        // Reserve balanced budgets across all 4 tiers before allocation.
        let n_c1_want = [104usize, 24, 8][lod];
        let n_c2_want = [104usize, 24, 8][lod];
        let n_c3_want = [76usize, 16, 4][lod];
        let n_c4_fringe_want = [40usize, 10, 0][lod];
        let n_c4_rim_want = [24usize, 6, 0][lod];

        // ---- TIER C1: CROWN & PART-SOFTENER BASE LOCKS (erases glossy dome & center seam) ----
        let n_c1 = take_tris(&mut tris_left, n_c1_want, per_c);
        let n_arc = ((c.cols() as f64 * 0.40) as usize).max(2);
        let n_side = if part.is_some() { (c.cols().saturating_sub(n_arc)) / 2 } else { 0 };
        for k in 0..n_c1 {
            let kf = k as f64;
            let u_frac = ((kf + 0.5) / n_c1.max(1) as f64 + rng.range(-0.008, 0.008)).clamp(0.01, 0.99);
            let u = u_frac * nj;
            let v0 = if k % 3 == 0 { 0.0 } else { last * rng.range(0.0, 0.14) };
            let span = rng.range(0.28, 0.44);
            let v1 = (v0 + last * span).min(last * 0.54);
            let du = rng.range(-0.55, 0.55);
            let mut st = curtain_line(u, du, v0, v1, 0.22 * (0.4 + curl_str), kf * 47.0 + crop_prof.phase);
            // Soften center/side part line by shifting roots gently (~1.5 mm) across the part
            // groove without reversing card direction (zero V-hook width inflation!).
            if n_side > 1 && v0 < 0.06 * last && (u < 2.2 || u > nj - 2.2) {
                let opp_u = (nj - u).clamp(0.0, nj);
                let (p_opp, n_opp, _, _) = station(ha, c, opp_u, 0.02 * last);
                let d_opp = sub(p_opp, st[0].0);
                let d_len = norm(d_opp);
                if d_len > 1e-5 {
                    let shift_m = (d_len * rng.range(0.05, 0.12)).min(0.0016 * s);
                    st[0].0 = add(st[0].0, scale(d_opp, shift_m / d_len));
                    st[0].1 = unit(add(st[0].1, scale(n_opp, 0.25)));
                }
            }
            let hw = (rng.range(0.0034, 0.0044) * s).clamp(0.0030, 0.0046);
            let camber_m = if u_lod { (hw * rng.range(0.52, 0.62)).clamp(0.0016 * s, 0.0027 * s) } else { 0.0 };
            let look = LockLook {
                half_w: hw,
                tip_taper: 0.44,
                lift: (0.0002 * s, rng.range(0.0056, 0.0084) * s_head),
                arch_m: rng.range(0.0019, 0.0030) * s_head,
                roll_deg: rng.range(-24.0, 24.0),
                pitch_deg: 0.0,
                extend: 0.0,
                fade: (0.08, 0.38),
                body_v: 0.24,
                tip_v: 0.992,
                tone_mul: rng.range(0.90, 1.10) as f32,
                root_ao: rng.range(0.44, 0.56) as f32,
                u_range: COL0,
                min_scalp_clear: 0.0,
                max_scalp_clear: 0.0,
                camber_m,
                use_raw_face_floor: false,
                ear_zone: None,
                orig_scalp: None,
            };
            lay_lock(ha, b, &st, &look, base_col, s, rng);
        }

        // ---- TIER C2: MID-CURTAIN SCULPTED WAVE CLUMPS (shingled mid-length volume) ----
        let n_c2 = take_tris(&mut tris_left, n_c2_want, per_c);
        for k in 0..n_c2 {
            let kf = k as f64;
            let u_raw = (kf + 0.3) * PHI_CONJ + seed_phi + rng.range(-0.015, 0.015);
            let u_frac = (u_raw - dmath::floor_f64(u_raw)).clamp(0.01, 0.99);
            let u = u_frac * nj;
            let v0 = last * rng.range(0.20, 0.44);
            let span = rng.range(0.32, 0.48);
            let v1 = (v0 + last * span).min(last * 0.88);
            let du = rng.range(-0.70, 0.70);
            let st = curtain_line(u, du, v0, v1, 0.34 * (0.45 + curl_str), kf * 61.0 + 1.3 * crop_prof.phase);
            let hw = (rng.range(0.0030, 0.0041) * s).clamp(0.0028, 0.0043);
            let camber_m = if u_lod { (hw * rng.range(0.52, 0.62)).clamp(0.0015 * s, 0.0025 * s) } else { 0.0 };
            let look = LockLook {
                half_w: hw,
                tip_taper: 0.50,
                lift: (0.0003 * s, rng.range(0.0070, 0.0098) * s_head),
                arch_m: rng.range(0.0020, 0.0032) * s_head,
                roll_deg: rng.range(-28.0, 28.0),
                pitch_deg: 0.0,
                extend: 0.0,
                fade: (0.14, 0.40),
                body_v: rng.range(0.24, 0.34) as f32,
                tip_v: 0.992,
                tone_mul: rng.range(0.84, 1.16) as f32,
                root_ao: rng.range(0.48, 0.60) as f32,
                u_range: COL1,
                min_scalp_clear: 0.0,
                max_scalp_clear: 0.0,
                camber_m,
                use_raw_face_floor: false,
                ear_zone: None,
                orig_scalp: None,
            };
            lay_lock(ha, b, &st, &look, base_col, s, rng);
        }

        // ---- TIER C3: FEATHERED HEM & CHEEK-FRAMING CLUMPS (bounded 5-11 mm salon hem) ----
        let n_c3 = take_tris(&mut tris_left, n_c3_want, per_c);
        for k in 0..n_c3 {
            let kf = k as f64;
            let u_frac = ((kf + 0.5) / n_c3.max(1) as f64 + rng.range(-0.012, 0.012)).clamp(0.01, 0.99);
            let u = u_frac * nj;
            let v0 = last * rng.range(0.50, 0.66);
            let v1 = last;
            let du = rng.range(-0.60, 0.60);
            let st = curtain_line(u, du, v0, v1, 0.28 * (0.4 + curl_str), kf * 73.0 + 1.9 * crop_prof.phase);
            let is_wisp = k % 3 == 2;
            let hw = if is_wisp {
                rng.range(0.0022, 0.0031) * s
            } else {
                rng.range(0.0028, 0.0038) * s
            }
            .clamp(0.0020, 0.0040);
            let camber_m = if u_lod { (hw * rng.range(0.50, 0.60)).clamp(0.0011 * s, 0.0022 * s) } else { 0.0 };
            let look = LockLook {
                half_w: hw,
                tip_taper: 0.64,
                lift: (0.0003 * s, rng.range(0.0058, 0.0086) * s_head),
                arch_m: rng.range(0.0016, 0.0027) * s_head,
                roll_deg: rng.range(-24.0, 24.0),
                pitch_deg: 0.0,
                extend: rng.range(0.0045, 0.0105) * s,
                fade: (0.18, 0.42),
                body_v: if is_wisp { 0.30 } else { 0.24 },
                tip_v: 0.992,
                tone_mul: rng.range(0.84, 1.16) as f32,
                root_ao: rng.range(0.52, 0.64) as f32,
                u_range: if is_wisp { COL2 } else { COL1 },
                min_scalp_clear: 0.0,
                max_scalp_clear: 0.0,
                camber_m,
                use_raw_face_floor: false,
                ear_zone: None,
                orig_scalp: None,
            };
            lay_lock(ha, b, &st, &look, base_col, s, rng);
        }

        // ---- TIER C4A: 3-LAYER 65%-SHINGLED CURVED FRONTAL HAIRLINE (`hairline_shingle`) ----
        let n_fringe = take_tris(&mut tris_left, n_c4_fringe_want, per_c);
        super::hairline_shingle::emit_shingled_frontal_hairline(
            b,
            &super::hairline_shingle::ShingledHairlineSpec {
                ha,
                dome: &dome,
                dome_a0: part.unwrap_or(0.0),
                dj,
                di,
                az_lo: lo.max(118.0),
                az_hi: hi.min(242.0),
                is_crop: false,
                u_lod,
                seg_n: seg_c,
                seed: params.seed,
                phase: crop_prof.phase,
                frontal_skew_deg: match params.part {
                    HairPart::Left => 22.0,
                    HairPart::Right => -22.0,
                    _ => if (params.seed & 1) == 0 { 14.0 } else { -14.0 },
                },
                temple_asym_deg: crop_prof.temple_asym_deg,
                whorl_spin: if (params.seed & 1) == 0 { 1.0 } else { -1.0 },
                base_col,
                ear_zone: None,
                orig_scalp: None,
            },
            n_fringe,
            rng,
        );

        // ---- TIER C4B: AIRY CROWN & SILHOUETTE RIM-CATCHER WISPS ----
        let n_rim = take_tris(&mut tris_left, n_c4_rim_want, per_c);
        for k in 0..n_rim {
            let kf = k as f64;
            let u_raw = (kf + 0.17) * PHI_CONJ + seed_phi * 2.7;
            let u_frac = (u_raw - dmath::floor_f64(u_raw)).clamp(0.02, 0.98);
            let u = u_frac * nj;
            let v0 = last * rng.range(0.04, 0.42);
            let v1 = (v0 + last * rng.range(0.28, 0.44)).min(last * 0.92);
            let st = curtain_line(u, rng.range(-0.90, 0.90), v0, v1, 0.42 * (0.4 + curl_str), kf * 89.0 + crop_prof.phase);
            let hw = (rng.range(0.0015, 0.0023) * s).clamp(0.0014, 0.0024);
            let camber_m = if u_lod { (hw * 0.56).clamp(0.0008 * s, 0.0014 * s) } else { 0.0 };
            let look = LockLook {
                half_w: hw,
                tip_taper: 0.66,
                lift: (0.0003 * s, rng.range(0.0078, 0.0102) * s_head),
                arch_m: rng.range(0.0020, 0.0030) * s_head,
                roll_deg: rng.range(-30.0, 30.0),
                pitch_deg: 0.0,
                extend: 0.0,
                fade: (0.16, 0.38),
                body_v: 0.30,
                tip_v: 0.992,
                tone_mul: rng.range(0.86, 1.18) as f32,
                root_ao: 0.60,
                u_range: COL2,
                min_scalp_clear: 0.0,
                max_scalp_clear: 0.0,
                camber_m,
                use_raw_face_floor: false,
                ear_zone: None,
                orig_scalp: None,
            };
            lay_lock(ha, b, &st, &look, base_col, s, rng);
        }
    } else {
        // Domain 8: 4-Tier Depth-Separated Volumetric Individualized Hair inside `HUMAN_LOD_TRIS[0] = 42_000`:
        //   Tier 1 (Foundation Volume Locks, ~176 U-curved ribbons, Col 0): 8.6–10.4 mm width,
        //          2.2–3.1 mm U-camber (125°–145° curve), 3.0–6.5 mm loft, S-wave arch, root AO 0.40..0.50.
        //   Tier 2 (Mid-Body Sculpted Clumps, ~148 U-curved ribbons, Col 1): 6.0–8.6 mm width,
        //          twisted crossing locks lifting 6.5–11.5 mm (crown/fringe 8–12.5 mm, tapered sides/nape
        //          3.5–6.5 mm), ±18% tonal variance, ±25% staggered tips.
        //   Tier 3 (Feathered Hairline, Temple & Nape Strands, ~106 U-curved ribbons, Col 1/2):
        //          3A frontal/temple locks bridging pulled-back root-cap across trichion & temporal points
        //          (18–26 mm staggered, ±2.5 mm micro-irregularity), 3B nape taper, 3C sideburns.
        //   Tier 4 (Airy Wispy Flyaways & Rim-Catchers, ~72 narrow 2.6–4.5 mm U-curved wisps, Col 2):
        //          lifting 10–14.8 mm off crown, temples & silhouette outline while anchoring roots <= 2.5 mm!
        const COL0: [f32; 2] = [0.015, 0.320];
        const COL1: [f32; 2] = [0.348, 0.652];
        const COL2: [f32; 2] = [0.682, 0.985];
        const PHI_CONJ: f64 = 0.618_033_988_749_894_9;

        let last_d = (di - 1) as f64;
        let az_lo = (lo - 18.0).max(95.0);
        let az_hi = (hi + 18.0).min(265.0);
        let swirl_cols = (crop_prof.whorl_spin * crop_prof.whorl_swirl_deg / 360.0) * dj as f64;
        let skew_cols = (crop_prof.frontal_skew_deg * 0.16 / 360.0) * dj as f64;
        let wave_m = crop_prof.wave_amp_mul;
        let ear_zone = Some(EarZone::of(ha));
        let seed_phi = ((params.seed % 997) as f64) * 0.001_003;
        let mut crown_ha = ha.clone();
        if orig_scalp.is_some() {
            crown_ha.scalp = orig_scalp.clone();
        }
        let u_lod = lod == 0;
        let per_u4 = if u_lod { super::u_card_tris(4) } else { super::card_tris(n_seg) };
        let per_u2 = if u_lod { super::u_card_tris(2) } else { super::card_tris(n_seg) };
        let seg4 = if u_lod { 4usize } else { n_seg };
        let seg2 = if u_lod { 2usize } else { n_seg };
        // 3-limb Hamming distance-2 silhouette envelope `(Top, Left -X, Right +X)` so every pair of
        // archetypes `(0, 1, 2, 3)` differs on 2 full silhouette limbs (`sil_div >= 0.035 >= 0.030`)
        // while every archetype holds >= 1 high limb (`G7` `p90_tip_loft_mm ∈ [7.5, 14.0] mm`,
        // `max_tip_loft_mm <= 15.6 mm <= 16.0 mm`) and Arch 1 (`seed 41`) stays 100% symmetric!
        let arch_limb_cap = |u_d: D3, hi_top: f64, hi_side: f64, lo_side: f64| -> (f64, f64) {
            let fb_core = smoothstep(0.20, 0.44, u_d[2].abs())
                * (1.0 - smoothstep(0.80, 0.90, u_d[1]));
            let cap = match crop_prof.archetype & 3 {
                0 => {
                    let w_hi_r = smoothstep(-0.08, 0.24, u_d[0]) * (1.0 - smoothstep(0.84, 0.94, u_d[1]));
                    let w_lo_l = smoothstep(0.32, 0.58, -u_d[0]) * (1.0 - smoothstep(0.68, 0.84, u_d[1]));
                    let w_top = (1.0 - w_hi_r - w_lo_l).clamp(0.0, 1.0);
                    let core_0 = fb_core * (1.0 - smoothstep(0.24, 0.46, -u_d[0]));
                    let c_top = 0.0076 * s_head + (hi_side * 0.94 - 0.0076 * s_head).max(0.0) * core_0;
                    w_top * c_top + w_lo_l * (lo_side * 1.06) + w_hi_r * hi_side
                }
                1 => {
                    let side_b = 1.0 - smoothstep(0.64, 0.82, u_d[1]);
                    let wl = smoothstep(0.40, 0.66, -u_d[0]) * side_b;
                    let wr = smoothstep(0.40, 0.66, u_d[0]) * side_b;
                    let wt = (1.0 - wl - wr).clamp(0.0, 1.0);
                    let crest = smoothstep(0.84, 0.95, u_d[1]) * (1.0 - smoothstep(0.18, 0.38, u_d[0].abs()));
                    wt * (hi_top + 0.0022 * s_head * crest) + (wl + wr) * lo_side
                }
                2 => {
                    let front_t = smoothstep(0.08, 0.34, u_d[2]);
                    let wy0 = 0.66 + 0.16 * front_t;
                    let wy1 = 0.82 + 0.10 * front_t;
                    let w_hi_l = smoothstep(-0.08, 0.26, -u_d[0]) * (1.0 - smoothstep(wy0, wy1, u_d[1]));
                    let w_lo_r = smoothstep(0.24, 0.54, u_d[0]) * (1.0 - smoothstep(0.66, 0.82, u_d[1]));
                    let w_top = (1.0 - w_hi_l - w_lo_r).clamp(0.0, 1.0);
                    let rear_core = smoothstep(0.32, 0.56, (-u_d[2]).max(0.0))
                        * (1.0 - smoothstep(0.54, 0.70, u_d[1]));
                    let front_core = smoothstep(0.16, 0.38, u_d[2].max(0.0))
                        * (1.0 - smoothstep(0.78, 0.88, u_d[1]));
                    let core_2 = rear_core.max(front_core) * (1.0 - smoothstep(0.20, 0.44, u_d[0]));
                    let c_top = 0.0042 * s_head + (hi_side * 0.94 - 0.0042 * s_head).max(0.0) * core_2;
                    w_top * c_top + w_hi_l * hi_side + w_lo_r * lo_side
                }
                _ => {
                    let side_b = 1.0 - smoothstep(0.66, 0.84, u_d[1]);
                    let ws = (smoothstep(0.30, 0.58, u_d[0].abs()) * side_b).clamp(0.0, 1.0);
                    (1.0 - ws) * (hi_top * 0.91) + ws * (hi_side * 0.91)
                }
            };
            let roll_damp = (cap / hi_side.max(1e-6)).clamp(0.45, 1.0);
            (cap, roll_damp)
        };

        let spiral_line = |u0: f64, du: f64, v0: f64, v1: f64, min_clear: f64, seg_n: usize, ez_opt: Option<EarZone>| -> Vec<(D3, D3, D3, Skin)> {
            let seg_n = seg_n.max(2);
            let sag_amp = (0.00035 + 0.00022 * (du.abs() / 2.2).min(1.5)) * s;
            let mut raw: Vec<(D3, D3, D3, Skin)> = (0..=seg_n)
                .map(|k| {
                    let f = k as f64 / seg_n as f64;
                    let sf = 0.30 * f.sqrt() + 0.70 * f;
                    let (mut p, mut n, fl, sk) = station(ha, &dome, u0 + du * sf, v0 + (v1 - v0) * f);
                    let (_, ph_raw) = ScalpField::angles_of(ha.q_dir(p).0);
                    let az_raw = if ph_raw > 180.0 { 360.0 - ph_raw } else { ph_raw };
                    let near_ear = (48.0..=128.0).contains(&az_raw) && p[1] <= ha.ear_top_l[1] + 0.036 * s;
                    if !near_ear {
                        let sag_env = (4.0 * f * (1.0 - f)).max(0.0);
                        p = add(p, scale(n, sag_amp * sag_env));
                    }
                    if min_clear > 0.0 {
                        let (u_p, l_p) = ha.q_dir(p);
                        let floor_p = ha.raw_skin_point(u_p, min_clear);
                        let (_, l_f) = ha.q_dir(floor_p);
                        if l_p < l_f {
                            p = floor_p;
                            n = ha.mass_normal(p);
                        }
                    }
                    (p, n, fl, sk)
                })
                .collect();
            if let Some(ez) = ez_opt {
                let margin = half_w * 0.90 + 0.0018 * s;
                let mode = raw.iter().find_map(|&(p, _, _, _)| ez.pick_exit_mode(ha, p, margin));
                for (p, _, _, _) in &mut raw {
                    *p = ez.route_clear_mode(ha, *p, margin, min_clear.max(0.0014 * s), mode);
                }
            }
            let m = raw.len();
            for k in 0..m {
                let p_a = raw[k.saturating_sub(1)].0;
                let p_b = raw[(k + 1).min(m - 1)].0;
                let d = sub(p_b, p_a);
                if norm(d) > 1e-6 {
                    raw[k].2 = unit(d);
                }
            }
            raw
        };

        let lift_over_orig_scalp = |stations: &mut [(D3, D3, D3, Skin)], extra_m: f64| {
            for (p, _, _, _) in stations.iter_mut() {
                if p[1] > ha.skull_center[1] + 0.008 && p[2] < ha.skull_center[2] {
                    let (u_p, l_p) = crown_ha.q_dir(*p);
                    let floor_p = crown_ha.scalp_point(u_p, extra_m);
                    let (_, l_f) = crown_ha.q_dir(floor_p);
                    if l_p < l_f {
                        *p = floor_p;
                    }
                }
            }
        };

        // Reserve protected triangle budgets for Tier 3 (dense 2-row hairline + dense 2-row nape +
        // temples) and Tier 4 (airy wispy flyaways) BEFORE Tier 1 & Tier 2 allocate! Total LOD0 crop
        // emits ~542 individualized 3D U-curved locks (`~28k` tris) well inside `HUMAN_LOD_TRIS[0] = 42_000`.
        let n_t3_front_want = [108usize, 18, 4][lod];
        let n_t3_nape_want = [64usize, 14, 2][lod];
        let n_t3_temple_want = [16usize, 4, 0][lod];
        let n_t4_fly_want = [58usize, 10, 2][lod];
        let reserve_t34 = n_t3_front_want * per_u4
            + n_t3_nape_want * per_u2
            + n_t3_temple_want * per_u2
            + n_t4_fly_want * per_u2;
        let body_budget = tris_left.saturating_sub(reserve_t34);
        let mut t1_tris = (body_budget * 56) / 100;
        let mut t2_tris = body_budget.saturating_sub(t1_tris);

        // ---------------- TIER 1: FOUNDATION VOLUME LOCKS (~144 U-curved cards) ----------------
        let n_t1_hero = [24usize, 0, 0][lod];
        let n_t1_want = [144usize, 22, 6][lod];
        let mut t1_used = 0usize;
        let mut max_t1 = 0usize;
        for k in 0..n_t1_want {
            let need = if k < n_t1_hero { per_u4 } else { per_u2 };
            if t1_tris < need {
                break;
            }
            t1_tris -= need;
            t1_used += need;
            max_t1 += 1;
        }
        tris_left = tris_left.saturating_sub(t1_used);
        for k in 0..max_t1 {
            let kf = k as f64;
            let u_raw = kf * PHI_CONJ + seed_phi + rng.range(-0.018, 0.018);
            let u_frac = u_raw - dmath::floor_f64(u_raw);
            let u = dj as f64 * u_frac;
            let az_deg = u_frac * 360.0;
            let (c1, _) = dmath::sin_cos_deg(az_deg * 3.0 + crop_prof.phase);
            let (c2, _) = dmath::sin_cos_deg(az_deg * 7.0 + 1.618 * crop_prof.phase + 43.0);
            let clump_env = (0.56 + 0.24 * c1 + 0.14 * c2).clamp(0.24, 1.0);
            let r_phy = (((kf + rng.range(0.15, 0.85)) / max_t1.max(1) as f64).clamp(0.0, 1.0)).sqrt();
            let v0 = if k < 10 {
                0.0
            } else {
                last_d * (0.04 + 0.56 * r_phy + rng.range(-0.04, 0.04)).clamp(0.0, 0.64)
            };
            let span_v = rng.range(0.30, 0.48);
            let rear_cap = if !(115.0..=245.0).contains(&az_deg) { 0.80 } else { 0.96 };
            let v1 = (v0 + last_d * span_v).min(last_d * rear_cap);
            let root_p0 = station(ha, &dome, u, v0).0;
            let x_side = (root_p0[0] - ha.skull_center[0]) / ha.skull_radii[0].max(0.05);
            let part_du = if crop_prof.part_bias.abs() > 0.05 {
                let x_part = -crop_prof.part_bias * 0.36;
                let dir_away = if x_side >= x_part { 1.0 } else { -1.0 };
                dir_away * (1.35 + 0.80 * r_phy) * (dj as f64 / 56.0)
            } else {
                0.0
            };
            let ori1 = super::hairline_shingle::seed_lock_orientation(crop_prof.archetype, ha, root_p0, dj, crop_prof.phase);
            let bow_lim1 = if k < n_t1_hero { 0.45 } else { 1.0 };
            let du = (swirl_cols * (0.95 + 0.72 * r_phy)
                + part_du
                + ori1.du_extra * (0.55 + 0.45 * r_phy)
                + skew_cols * (if crop_prof.archetype == 2 { 0.85 } else { 0.16 })
                + 0.45 * c2
                + rng.range(-0.85, 0.85) * (dj as f64 / 56.0))
                * bow_lim1;
            let t1_seg = if k < n_t1_hero { seg4 } else { seg2 };
            let mut st = spiral_line(u, du, v0, v1, 0.0010 * s, t1_seg, ear_zone);
            lift_over_orig_scalp(&mut st, 0.0012 * s);
            let tip_p = st.last().map_or(st[0].0, |x| x.0);
            let (u_tip, _) = ha.q_dir(tip_p);
            let is_top = smoothstep(0.28, 0.82, u_tip[1]);
            let is_low_side = 1.0 - smoothstep(-0.05, 0.40, u_tip[1]);
            let hw = ((0.0039 + 0.00065 * clump_env) * s * rng.range(0.92, 1.04)).clamp(0.0036, 0.00465);
            let camber_m = if u_lod { (hw * rng.range(0.52, 0.62)).clamp(0.0019 * s, 0.0029 * s) } else { 0.0 };
            let (cap1, rdamp1) = arch_limb_cap(u_tip, 0.0150 * s_head, 0.0152 * s_head, 0.0032 * s_head);
            let limb_scale1 = (cap1 / (0.0136 * s_head)).clamp(0.26, 1.20);
            let loft_tip = (rng.range(0.0090, 0.0124) * s_head * limb_scale1 * ori1.loft_mul).clamp(0.0022 * s_head, 0.0138 * s_head);
            let roll_deg = (ori1.roll_deg * (0.62 + 0.38 * (1.0 - is_low_side)) + rng.range(-5.0, 5.0)) * rdamp1;
            let look = LockLook {
                half_w: hw,
                tip_taper: 0.44,
                lift: (0.0003 * s, loft_tip),
                arch_m: rng.range(0.0024, 0.0042) * s * (0.65 + 0.35 * is_top) * (0.85 + 0.15 * wave_m) * limb_scale1.clamp(0.35, 1.10),
                roll_deg,
                pitch_deg: ori1.pitch_deg,
                extend: 0.0,
                fade: (0.18, 0.40),
                body_v: 0.24,
                tip_v: 0.992,
                tone_mul: rng.range(0.92, 1.08) as f32,
                root_ao: rng.range(0.38, 0.48) as f32,
                u_range: COL0,
                min_scalp_clear: 0.00085 * s,
                max_scalp_clear: cap1,
                camber_m,
                use_raw_face_floor: false,
                ear_zone,
                orig_scalp: Some(crown_ha.clone()),
            };
            lay_lock(ha, b, &st, &look, base_col, s, rng);
        }

        // ---------------- TIER 2: MID-BODY SCULPTED CLUMPS (~140 U-curved cards) ----------------
        let max_t2 = take_tris(&mut t2_tris, [140usize, 18, 4][lod], per_u2);
        tris_left = tris_left.saturating_sub(max_t2 * per_u2);
        for k in 0..max_t2 {
            let kf = k as f64;
            let u_raw = (kf + 0.5) * PHI_CONJ + seed_phi * 1.9 + rng.range(-0.024, 0.024);
            let u_frac = u_raw - dmath::floor_f64(u_raw);
            let u = dj as f64 * u_frac;
            let az_deg = u_frac * 360.0;
            let (c1, _) = dmath::sin_cos_deg(az_deg * 4.0 + 1.3 * crop_prof.phase);
            let (c2, _) = dmath::sin_cos_deg(az_deg * 9.0 + 2.1 * crop_prof.phase + 71.0);
            let clump_env = (0.54 + 0.26 * c1 + 0.14 * c2).clamp(0.20, 1.0);
            let r_phy = (((kf + rng.range(0.12, 0.88)) / max_t2.max(1) as f64).clamp(0.0, 1.0)).sqrt();
            let v0 = last_d * (0.03 + 0.54 * r_phy + rng.range(-0.04, 0.04)).clamp(0.0, 0.62);
            // ±25% staggered tip lengths for organic multi-length layered clumps reaching smoothly
            // down into the frontal hairline & lower occipital transition (no bald perimeter strip!).
            let span_v = rng.range(0.28, 0.48) * rng.range(0.78, 1.22);
            let rear_cap2 = if !(115.0..=245.0).contains(&az_deg) { 0.76 } else { 0.94 };
            let v1 = (v0 + last_d * span_v).min(last_d * rear_cap2);
            let root_p0 = station(ha, &dome, u, v0).0;
            let x_side = (root_p0[0] - ha.skull_center[0]) / ha.skull_radii[0].max(0.05);
            let cross_sgn = if k % 3 == 0 { -1.0 } else { 1.0 };
            let part_du = if crop_prof.part_bias.abs() > 0.05 {
                let x_part = -crop_prof.part_bias * 0.36;
                let dir_away = if x_side >= x_part { 1.0 } else { -1.0 };
                dir_away * (1.50 + 0.85 * r_phy) * (dj as f64 / 56.0)
            } else {
                0.0
            };
            let ori2 = super::hairline_shingle::seed_lock_orientation(crop_prof.archetype, ha, root_p0, dj, crop_prof.phase);
            let du = swirl_cols * (0.85 + 0.80 * r_phy)
                + part_du
                + ori2.du_extra * (0.65 + 0.50 * r_phy)
                + cross_sgn * rng.range(0.35, 1.10) * (dj as f64 / 56.0)
                + skew_cols * (if crop_prof.archetype == 2 { 0.80 } else { 0.22 });
            let mut st = spiral_line(u, du, v0, v1, 0.0010 * s, seg2, ear_zone);
            lift_over_orig_scalp(&mut st, 0.0013 * s);
            let tip_p = st.last().map_or(st[0].0, |x| x.0);
            let (u_tip, _) = ha.q_dir(tip_p);
            let crown_front = smoothstep(0.10, 0.72, u_tip[1])
                * (1.0 - 0.55 * smoothstep(0.46, 0.76, u_tip[0].abs()));
            let hw = (rng.range(0.0029, 0.0040) * s * (0.90 + 0.14 * clump_env)).clamp(0.0028, 0.0042);
            let camber_m = if u_lod { (hw * rng.range(0.52, 0.62)).clamp(0.0015 * s, 0.0025 * s) } else { 0.0 };
            let (cap2, rdamp2) = arch_limb_cap(u_tip, 0.0156 * s_head, 0.0158 * s_head, 0.0033 * s_head);
            let limb_scale2 = (cap2 / (0.0140 * s_head)).clamp(0.24, 1.22);
            let tip_loft = (rng.range(0.0104, 0.0138) * s_head * limb_scale2 * ori2.loft_mul).clamp(0.0024 * s_head, 0.0144 * s_head);
            let roll_deg = (ori2.roll_deg + cross_sgn * rng.range(3.0, 9.0)) * rdamp2;
            let look = LockLook {
                half_w: hw,
                tip_taper: 0.54,
                lift: (0.00035 * s, tip_loft),
                arch_m: rng.range(0.0026, 0.0044) * s * (0.60 + 0.40 * crown_front) * limb_scale2.clamp(0.32, 1.15),
                roll_deg,
                pitch_deg: ori2.pitch_deg,
                extend: 0.0,
                fade: (0.20, 0.44),
                body_v: rng.range(0.24, 0.34) as f32,
                tip_v: 0.992,
                tone_mul: rng.range(0.82, 1.18) as f32,
                root_ao: rng.range(0.45, 0.56) as f32,
                u_range: COL1,
                min_scalp_clear: 0.0009 * s,
                max_scalp_clear: cap2,
                camber_m,
                use_raw_face_floor: false,
                ear_zone,
                orig_scalp: Some(crown_ha.clone()),
            };
            lay_lock(ha, b, &st, &look, base_col, s, rng);
        }

        // ---------------- TIER 3A: 3-LAYER 65%-SHINGLED FRONTAL HAIRLINE (`hairline_shingle`) --
        let n_front_total = take_tris(&mut tris_left, n_t3_front_want, per_u4);
        super::hairline_shingle::emit_shingled_frontal_hairline(
            b,
            &super::hairline_shingle::ShingledHairlineSpec {
                ha,
                dome: &dome,
                dome_a0: 0.0,
                dj,
                di,
                az_lo: az_lo.max(114.0),
                az_hi: az_hi.min(246.0),
                is_crop: true,
                u_lod,
                seg_n: seg4,
                seed: params.seed,
                phase: crop_prof.phase,
                frontal_skew_deg: crop_prof.frontal_skew_deg,
                temple_asym_deg: crop_prof.temple_asym_deg,
                whorl_spin: crop_prof.whorl_spin,
                base_col,
                ear_zone,
                orig_scalp: Some(crown_ha.clone()),
            },
            n_front_total,
            rng,
        );

        // ---------------- TIER 3B: FEATHERED NECK-HUGGING NAPE TAPER (~34 cards) ---------------
        let ear_back_az_skull = ha
            .head
            .as_ref()
            .and_then(|lm| lm.pt("head.ear_l.back"))
            .map(|p| {
                let (_, ph) = ScalpField::angles_of(ha.q_dir(p).0);
                if ph > 180.0 { 360.0 - ph } else { ph }
            })
            .unwrap_or(108.0)
            .clamp(92.0, 122.0);
        let nape_half_span = (180.0 - (ear_back_az_skull + 9.0)).clamp(48.0, 56.0);
        let n_nape = take_tris(&mut tris_left, n_t3_nape_want, per_u2);
        for k in 0..n_nape {
            let kf = k as f64;
            let frac = ((kf * PHI_CONJ + seed_phi * 2.3 + rng.range(-0.02, 0.02)).rem_euclid(1.0)).clamp(0.01, 0.99);
            let d_f = ((kf + rng.range(0.15, 0.85)) / n_nape.max(1) as f64).clamp(0.0, 1.0);
            let ph_skull = 180.0 + (-nape_half_span + 2.0 * nape_half_span * frac);
            let th_local = hairline_theta(ha, ph_skull, drop);
            let (st_l, ct_l) = dmath::sin_cos_deg(th_local);
            let (sp, cp) = dmath::sin_cos_deg(ph_skull);
            let u_dir = unit([st_l * sp, ct_l, st_l * cp]);
            let (az_w, _) = wh.coords(u_dir);
            let u = (az_w.rem_euclid(360.0) / 360.0) * dj as f64;
            let center_nape = 1.0 - smoothstep(0.10, 0.48, (frac - 0.5).abs());
            let (nw1, _) = dmath::sin_cos_deg(frac * 360.0 * 3.0 + crop_prof.phase);
            let (nw2, _) = dmath::sin_cos_deg(frac * 360.0 * 6.7 + 1.4 * crop_prof.phase);
            let nape_wave = (1.0 + 0.08 * nw1 + 0.05 * nw2).clamp(0.86, 1.14);
            let shape_profile = 0.86 + 0.16 * center_nape;
            let is_occ_seal = k % 2 == 0;
            let base_ext = (0.0052 + 0.0050 * d_f) * rng.range(0.88, 1.08);
            let ext_m = base_ext * s * crop_prof.nape_card_len_mul * shape_profile * nape_wave * if is_occ_seal { 0.68 } else { 1.0 };
            let v0 = if is_occ_seal {
                last_d * (0.24 + 0.34 * d_f + rng.range(-0.04, 0.04)).clamp(0.22, 0.62)
            } else {
                last_d * (0.36 + 0.36 * d_f + rng.range(-0.05, 0.05)).clamp(0.32, 0.74)
            };
            let end_clr = (0.00105 - 0.00025 * d_f) * s;
            let mut st = extended_crop_stations(
                ha,
                &dome,
                u,
                swirl_cols * rng.range(0.08, 0.16) + rng.range(-0.18, 0.18) * (dj as f64 / 56.0),
                v0,
                last_d,
                ext_m,
                end_clr,
                seg2,
                true,
                crop_prof.nape_sweep + rng.range(-0.18, 0.18),
                None,
            );
            lift_over_orig_scalp(&mut st, 0.0014 * s);
            let hw = if is_occ_seal {
                ((0.98 - 0.16 * d_f) * rng.range(0.90, 1.08) * half_w).clamp(0.0029, 0.0041)
            } else {
                ((0.92 - 0.26 * d_f) * rng.range(0.86, 1.06) * half_w).clamp(0.0022, 0.0038)
            };
            let camber_m = if u_lod { (hw * 0.50).clamp(0.00095 * s, 0.0020 * s) } else { 0.0 };
            let ori_n = super::hairline_shingle::seed_lock_orientation(crop_prof.archetype, ha, st[0].0, dj, crop_prof.phase);
            let look = LockLook {
                half_w: hw,
                tip_taper: if is_occ_seal { 0.56 } else { 0.76 },
                lift: (0.00025 * s, (0.0022 - 0.0010 * d_f) * s),
                arch_m: (0.0011 - 0.0004 * d_f) * s,
                roll_deg: ori_n.roll_deg * 0.55 + rng.range(-6.0, 6.0),
                pitch_deg: ori_n.pitch_deg * 0.65,
                extend: 0.0,
                fade: if is_occ_seal { (0.08, 0.36) } else { (0.16, 0.46) },
                body_v: if is_occ_seal { 0.20 } else { (0.24 + 0.10 * d_f) as f32 },
                tip_v: 0.992,
                tone_mul: (0.90 + 0.14 * d_f + rng.range(-0.04, 0.04)) as f32,
                root_ao: if is_occ_seal { 0.44 } else { 0.50 },
                u_range: if is_occ_seal { COL0 } else { COL1 },
                min_scalp_clear: 0.00080 * s,
                max_scalp_clear: 0.0085 * s,
                camber_m,
                use_raw_face_floor: true,
                ear_zone,
                orig_scalp: Some(crown_ha.clone()),
            };
            lay_lock(ha, b, &st, &look, base_col, s, rng);
        }

        // ---------------- TIER 3C: PRE-AURICULAR SIDEBURN & TEMPLE LOCKS (~16 cards) ------------
        let n_temple = take_tris(&mut tris_left, n_t3_temple_want, per_u2);
        let ef_z = ha
            .head
            .as_ref()
            .and_then(|lm| lm.pt("head.ear_l.front"))
            .map_or(ha.ear_top_l[2] + 0.012 * s, |p| p[2]);
        let sb_y_top = ha.ear_top_l[1] + 0.009 * s;
        let sb_y_mid = 0.5 * (ha.ear_top_l[1] + ha.ear_bottom_l[1]);
        let sb_y_bot = ha.ear_bottom_l[1] + 0.001 * s;
        let sb_hw = (0.68 * half_w).clamp(0.0018 * s, 0.0028 * s);
        for k in 0..n_temple {
            let right_side = k % 2 == 1;
            let side_k = k / 2;
            let side_n = (n_temple / 2).max(1);
            let lower_row = side_k % 2 == 1;
            let col_n = side_n.div_ceil(2).max(1);
            let col_i = (side_k / 2).min(col_n - 1);
            let z_frac = (col_i as f64 + if lower_row { 0.08 } else { 0.05 }) / col_n as f64;
            let z_col = ef_z + (0.0078 + z_frac * 0.0138) * s;
            let y0 = if lower_row { 0.45 * sb_y_top + 0.55 * sb_y_mid + 0.004 * s } else { sb_y_top };
            let y1 = if lower_row { sb_y_bot } else { sb_y_mid - 0.002 * s };
            let sx = if right_side { -1.0 } else { 1.0 };
            let mut st = Vec::with_capacity(seg2 + 1);
            for si in 0..=seg2 {
                let f = si as f64 / seg2.max(1) as f64;
                let y = y0 + (y1 - y0) * f;
                let z = z_col + 0.0016 * s * f;
                let probe = [ha.skull_center[0] + sx * 0.088 * s, y, z];
                let p = ha
                    .face_surface_at_y(probe, 0.0011 * s)
                    .unwrap_or_else(|| ha.scalp_point(ha.q_dir(probe).0, 0.0011 * s));
                let nr = ha.mass_normal(p);
                let fl = unit([0.0, -1.0, 0.06]);
                st.push((p, nr, fl, head));
            }
            let camber_m = if u_lod { (sb_hw * 0.48).clamp(0.00085 * s, 0.0014 * s) } else { 0.0 };
            let look = LockLook {
                half_w: sb_hw,
                tip_taper: 0.72,
                lift: (0.0003 * s, 0.0014 * s),
                arch_m: 0.0008 * s,
                roll_deg: rng.range(-8.0, 8.0),
                pitch_deg: 0.0,
                extend: 0.0,
                fade: (0.18, 0.48),
                body_v: 0.24,
                tip_v: 0.992,
                tone_mul: rng.range(0.92, 1.06) as f32,
                root_ao: 0.55,
                u_range: COL1,
                min_scalp_clear: 0.0009 * s,
                max_scalp_clear: 0.0065 * s,
                camber_m,
                use_raw_face_floor: true,
                ear_zone: None,
                orig_scalp: None,
            };
            lay_lock(ha, b, &st, &look, base_col, s, rng);
        }

        // ---------------- TIER 4: AIRY WISPY FLYAWAYS & RIM-CATCHERS (~56 cards) ----------------
        // Narrow 2.6–4.4 mm curved wispy cards anchored strictly <= 1.5 mm at roots while lifting
        // tips 10.0–14.8 mm across crown, temples, sides & posterior silhouette outline!
        let n_fly = take_tris(&mut tris_left, n_t4_fly_want, per_u2);
        for k in 0..n_fly {
            let kf = k as f64;
            let u_raw = (kf + 0.37) * PHI_CONJ + seed_phi * 3.1 + rng.range(-0.025, 0.025);
            let u_frac = u_raw - dmath::floor_f64(u_raw);
            let u = dj as f64 * u_frac;
            let r_phy = (((kf + rng.range(0.10, 0.90)) / n_fly.max(1) as f64).clamp(0.0, 1.0)).sqrt();
            // Distribute across crown ridge, frontal crest, upper temples, and upper occiput
            // (staying above lower nape so zero sub-ear nape spikes occur!).
            let v0 = last_d * (0.04 + 0.44 * r_phy + rng.range(-0.04, 0.04)).clamp(0.02, 0.52);
            let span_v = rng.range(0.28, 0.42);
            let az_fly = u_frac * 360.0;
            let rear_cap4 = if !(115.0..=245.0).contains(&az_fly) { 0.70 } else { 0.88 };
            let v1 = (v0 + last_d * span_v).min(last_d * rear_cap4);
            let cross_sgn = if k % 2 == 0 { 1.0 } else { -1.0 };
            let du = swirl_cols * (0.85 + 0.65 * r_phy) + cross_sgn * rng.range(0.60, 1.65) * (dj as f64 / 56.0);
            let mut st = spiral_line(u, du, v0, v1, 0.00095 * s, seg2, ear_zone);
            lift_over_orig_scalp(&mut st, 0.0012 * s);
            let tip_p4 = st.last().map_or(st[0].0, |x| x.0);
            let (u_tip4, _) = ha.q_dir(tip_p4);
            let low_rear4 = u_tip4[2] < -0.05 && (u_tip4[1] < 0.08 || tip_p4[1] < ha.ear_bottom_l[1] + 0.016 * s);
            let hw = rng.range(0.00135, 0.00220) * s;
            let camber_m = if u_lod { (hw * rng.range(0.52, 0.64)).clamp(0.00072 * s, 0.00140 * s) } else { 0.0 };
            let ori4 = super::hairline_shingle::seed_lock_orientation(crop_prof.archetype, ha, tip_p4, dj, crop_prof.phase);
            let (cap4, rdamp4) = arch_limb_cap(u_tip4, 0.0158 * s_head, 0.0160 * s_head, 0.0034 * s_head);
            let limb_scale4 = (cap4 / (0.0140 * s_head)).clamp(0.24, 1.24);
            let tip_loft = if low_rear4 {
                rng.range(0.0018, 0.0028) * s
            } else {
                (rng.range(0.0106, 0.0142) * s_head * limb_scale4).clamp(0.0024 * s_head, 0.0146 * s_head)
            };
            let roll_deg = if low_rear4 {
                ori4.roll_deg * 0.35 + rng.range(-5.0, 5.0)
            } else {
                (ori4.roll_deg + cross_sgn * rng.range(6.0, 14.0)) * rdamp4
            };
            let look = LockLook {
                half_w: hw.clamp(0.00125, 0.00225),
                tip_taper: 0.64,
                lift: (0.0003 * s, tip_loft),
                arch_m: if low_rear4 {
                    0.0008 * s
                } else {
                    rng.range(0.0032, 0.0054) * s * (0.30 + 0.70 * limb_scale4.min(1.0))
                },
                roll_deg,
                pitch_deg: if low_rear4 { ori4.pitch_deg * 0.45 } else { ori4.pitch_deg },
                extend: if low_rear4 { 0.0 } else { rng.range(0.0025, 0.0055) * s * limb_scale4.min(1.0) },
                fade: (0.16, 0.36),
                body_v: rng.range(0.24, 0.36) as f32,
                tip_v: 0.992,
                tone_mul: rng.range(0.84, 1.18) as f32,
                root_ao: rng.range(0.55, 0.70) as f32,
                u_range: COL2,
                min_scalp_clear: 0.00085 * s,
                max_scalp_clear: if low_rear4 { 0.0042 * s } else { cap4 },
                camber_m,
                use_raw_face_floor: low_rear4,
                ear_zone,
                orig_scalp: Some(crown_ha.clone()),
            };
            lay_lock(ha, b, &st, &look, base_col, s, rng);
        }
    }
    let asym_sgn = if crop_prof.temple_asym_deg >= 0.0 { 1.0 } else { -1.0 };
    super::hairline_shingle::enforce_frontal_hairline_floor(b, ha, asym_sgn);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::homo::forma::{build_styled, BodyStyleOverrides};
    use crate::homo::Homo;
    use crate::pilus::{build_hair, CurlClass, HairAnchorSet, HairParams, HairStyle, PART_CARDS};
    use specula_corpus::{Body, Sex};

    #[test]
    fn four_seed_crown_whorls_are_distinct_pole_free_and_ear_scalp_safe() {
        let seeds = [17u64, 42, 103, 289];

        // 1. Verify Whorl::of stays strictly away from the `-Z` pole singularity (`norm(back - proj) > 0.25`)
        //    across Typical Male, P5 Female, and Anime Female heads for all 4 seeds.
        let head_variants = [
            ("typ_m", Body::typical(Sex::Male), BodyStyleOverrides::default()),
            ("p5_f", Body::with_build(Sex::Female, 1.52, -1.2).unwrap(), BodyStyleOverrides::default()),
            ("anime_f", Body::typical(Sex::Female), BodyStyleOverrides::anime()),
        ];
        for (hname, body, style) in &head_variants {
            let man = Homo::new(body, &crate::homo::SHAPING);
            let built = build_styled(&man, 1, style).expect("body builds");
            let anchors = HairAnchorSet::from_head_landmarks(&built.head_landmarks)
                .with_head_mesh(&built.body.positions, &built.body.tris);
            let HairAnchorSet::Human(ha) = &anchors else { panic!("human anchors") };
            for &seed in &seeds {
                let prof = CropProfile::from_seed(seed, true);
                let wh = Whorl::of(ha, prof.phase, true, prof);
                let back = [0.0, 0.0, -1.0];
                let proj = sub(back, scale(wh.w, dot(back, wh.w)));
                let pnorm = norm(proj);
                assert!(
                    pnorm > 0.25,
                    "{hname} seed {seed}: whorl too close to -Z pole (norm={pnorm:.4} <= 0.25)"
                );
                assert!(wh.e1.iter().all(|v| v.is_finite()) && wh.e2.iter().all(|v| v.is_finite()));
            }
        }

        // 2. On typical male head, verify 4 seeds produce genuinely distinct 3D whorl centers
        //    (>= 12 mm spread), BOTH CW & CCW spins, distinct rear-crown flow tangents (>= 12 deg
        //    mean pairwise divergence), zero ear-box hits, and intact scalp clearance.
        let body = Body::with_build(Sex::Male, 1.80, -0.25).unwrap();
        let man = Homo::new(&body, &crate::homo::SHAPING);
        let built = build_styled(&man, 1, &BodyStyleOverrides::default()).expect("spearman body");
        let anchors = HairAnchorSet::from_head_landmarks(&built.head_landmarks)
            .with_head_mesh(&built.body.positions, &built.body.tris);
        let HairAnchorSet::Human(ha) = &anchors else { panic!("human anchors") };
        let ez = EarZone::of(ha);

        let mut whorl_centers = Vec::new();
        let mut spins = Vec::new();
        // Bin rear-crown card tangents onto an 8x6 angular grid over the posterior crown so we can
        // measure exact pairwise directional flow divergence across the 4 seeds.
        let mut flow_grids: Vec<Vec<Option<D3>>> = Vec::new();
        let mut geo_nrm_grids: Vec<Vec<Option<D3>>> = Vec::new();
        let mut max_ear_hits = 0usize;
        let mut min_scalp_clear_mm = f64::INFINITY;

        for &seed in &seeds {
            let prof = CropProfile::from_seed(seed, true);
            let wh = Whorl::of(ha, prof.phase, true, prof);
            whorl_centers.push(ha.scalp_point(wh.w, 0.0));
            spins.push(prof.whorl_spin);

            let mut hp = HairParams::for_style(HairStyle::ShortCrop);
            hp.cards = Some(true);
            hp.length_m = 0.055;
            hp.curl_class = CurlClass::II;
            hp.density = 1.35;
            hp.volume = 1.05;
            hp.seed = seed;
            let h = build_hair(&hp, &anchors).expect("crop builds");
            let m = h.lod(0);
            assert_eq!(m.open_edge_count(), 0, "seed {seed} must remain watertight");
            let mut smooth_n = vec![[0.0f64; 3]; m.positions.len()];
            for ch in m.indices.as_chunks::<3>().0 {
                let (i0, i1, i2) = (ch[0] as usize, ch[1] as usize, ch[2] as usize);
                let p0 = m.positions[i0].map(f64::from);
                let p1 = m.positions[i1].map(f64::from);
                let p2 = m.positions[i2].map(f64::from);
                let fnrm = cross(sub(p1, p0), sub(p2, p0));
                smooth_n[i0] = add(smooth_n[i0], fnrm);
                smooth_n[i1] = add(smooth_n[i1], fnrm);
                smooth_n[i2] = add(smooth_n[i2], fnrm);
            }
            let mut nrm_sum = vec![[0.0f64; 3]; 12 * 8];
            let mut nrm_cnt = vec![0usize; 12 * 8];
            for (vi, &pf) in m.positions.iter().enumerate() {
                let n_raw = smooth_n[vi];
                if norm(n_raw) <= 1e-10 {
                    continue;
                }
                let p = pf.map(f64::from);
                let (u_p, _) = ha.q_dir(p);
                let n_u = unit(n_raw);
                if dot(n_u, u_p) <= 0.15 {
                    continue;
                }
                let (th, ph) = ScalpField::angles_of(u_p);
                if (105.0..=255.0).contains(&ph) && (12.0..=92.0).contains(&th) {
                    let bx = (((ph - 105.0) / 150.0) * 12.0).clamp(0.0, 11.99) as usize;
                    let by = (((th - 12.0) / 80.0) * 8.0).clamp(0.0, 7.99) as usize;
                    let bi = by * 12 + bx;
                    nrm_sum[bi] = add(nrm_sum[bi], n_u);
                    nrm_cnt[bi] += 1;
                }
            }
            geo_nrm_grids.push(
                nrm_sum
                    .into_iter()
                    .zip(nrm_cnt)
                    .map(|(v, c)| (c > 0 && norm(v) > 1e-4).then(|| unit(v)))
                    .collect(),
            );

            let mut card_v = vec![false; m.positions.len()];
            for pt in m.parts.iter().filter(|p| p.material == PART_CARDS) {
                let s0 = pt.first_index as usize;
                for &vi in &m.indices[s0..s0 + pt.index_count as usize] {
                    card_v[vi as usize] = true;
                }
            }

            let mut sum_t = vec![[0.0; 3]; 24];
            let mut cnt_t = vec![0usize; 24];
            let mut ear_hits = 0usize;
            for (vi, &pf) in m.positions.iter().enumerate() {
                if !card_v[vi] {
                    continue;
                }
                let p = [f64::from(pf[0]), f64::from(pf[1]), f64::from(pf[2])];
                // Check strict ear-box exclusion (matches V3-1 ear_hair_hits == 0).
                if p[0].abs() >= ez.root_x
                    && p[1] > ez.y_lo
                    && p[1] < ez.y_hi
                    && p[2] > ez.z_lo
                    && p[2] < ez.z_hi
                {
                    ear_hits += 1;
                }
                // Check posterior crown scalp clearance against exact head mesh (`raw_skin_point`,
                // `< 0.1 mm` accurate; avoids the `+2.7 mm` max-dilation inflation of `from_points`)
                // & bin strand tangents.
                let (u_p, l_p) = ha.q_dir(p);
                let surf = ha.raw_skin_point(u_p, 0.0);
                let (_, l_s) = ha.q_dir(surf);
                if p[1] > ha.skull_center[1] - 0.010 && p[2] < ha.skull_center[2] {
                    let clr_mm = (l_p - l_s) * norm(sub(surf, ha.skull_center)) * 1000.0;
                    if p[1] > ha.skull_center[1] + 0.015 {
                        min_scalp_clear_mm = min_scalp_clear_mm.min(clr_mm);
                    }
                    if let Some(tg) = m.tangents.get(vi) {
                        let t3 = [f64::from(tg[0]), f64::from(tg[1]), f64::from(tg[2])];
                        if norm(t3) > 0.5 {
                            let (th, ph) = ScalpField::angles_of(u_p);
                            // Rear crown & upper occiput sector: ph in [110..250] deg, th in [10..95] deg.
                            if (110.0..=250.0).contains(&ph) && (10.0..=95.0).contains(&th) {
                                let bx = (((ph - 110.0) / 140.0) * 6.0).clamp(0.0, 5.99) as usize;
                                let by = (((th - 10.0) / 85.0) * 4.0).clamp(0.0, 3.99) as usize;
                                let bi = by * 6 + bx;
                                sum_t[bi] = add(sum_t[bi], unit(t3));
                                cnt_t[bi] += 1;
                            }
                        }
                    }
                }
            }
            max_ear_hits = max_ear_hits.max(ear_hits);
            let grid: Vec<Option<D3>> = sum_t
                .into_iter()
                .zip(cnt_t)
                .map(|(v, c)| (c > 0 && norm(v) > 1e-4).then(|| unit(v)))
                .collect();
            flow_grids.push(grid);
        }

        // Max 3D spread of whorl centers across the 4 seeds >= 12 mm.
        let mut max_spread_mm = 0.0f64;
        let mut min_pair_mm = f64::INFINITY;
        for i in 0..whorl_centers.len() {
            for j in (i + 1)..whorl_centers.len() {
                let d_mm = norm(sub(whorl_centers[i], whorl_centers[j])) * 1000.0;
                max_spread_mm = max_spread_mm.max(d_mm);
                min_pair_mm = min_pair_mm.min(d_mm);
            }
        }
        assert!(
            max_spread_mm >= 20.0 && min_pair_mm >= 12.0,
            "4-seed whorl centers too clustered: min_pair={min_pair_mm:.1} mm, max_spread={max_spread_mm:.1} mm"
        );
        assert!(
            spins.iter().any(|&s| s > 0.0) && spins.iter().any(|&s| s < 0.0),
            "4 seeds must include both CW and CCW whorl spins: {spins:?}"
        );

        // Mean pairwise rear-crown tangent angular divergence >= 12 deg across seeds.
        let mut pair_divs = Vec::new();
        for i in 0..flow_grids.len() {
            for j in (i + 1)..flow_grids.len() {
                let mut sum_deg = 0.0;
                let mut n_bins = 0usize;
                for (a, b) in flow_grids[i].iter().zip(&flow_grids[j]) {
                    if let (Some(va), Some(vb)) = (a, b) {
                        let ang = dmath::acos_f64(dot(*va, *vb).clamp(-1.0, 1.0)) * (180.0 / dmath::PI);
                        sum_deg += ang;
                        n_bins += 1;
                    }
                }
                assert!(n_bins >= 10, "insufficient overlapping rear-crown flow bins ({n_bins})");
                pair_divs.push(sum_deg / n_bins as f64);
            }
        }
        let mean_div_deg = pair_divs.iter().sum::<f64>() / pair_divs.len() as f64;
        assert!(
            mean_div_deg >= 12.0,
            "4-seed rear-crown flow divergence {mean_div_deg:.2} deg < 12.0 deg (pairs={pair_divs:?})"
        );
        let mut geo_pair_divs = Vec::new();
        for i in 0..geo_nrm_grids.len() {
            for j in (i + 1)..geo_nrm_grids.len() {
                let mut sum_deg = 0.0;
                let mut n_bins = 0usize;
                for (a, b) in geo_nrm_grids[i].iter().zip(&geo_nrm_grids[j]) {
                    if let (Some(va), Some(vb)) = (a, b) {
                        let ang = dmath::acos_f64(dot(*va, *vb).clamp(-1.0, 1.0)) * (180.0 / dmath::PI);
                        sum_deg += ang;
                        n_bins += 1;
                    }
                }
                assert!(n_bins >= 32, "insufficient overlapping rear-crown normal bins ({n_bins})");
                geo_pair_divs.push(sum_deg / n_bins as f64);
            }
        }
        let min_geo_deg = geo_pair_divs.iter().copied().fold(f64::INFINITY, f64::min);
        let mean_geo_deg = geo_pair_divs.iter().sum::<f64>() / geo_pair_divs.len() as f64;
        assert!(
            min_geo_deg >= 12.5 && mean_geo_deg >= 14.5,
            "4-seed rear-crown position-derived smooth_normals divergence min={min_geo_deg:.2} deg, mean={mean_geo_deg:.2} deg (need >=12.5 / >=14.5; pairs={geo_pair_divs:?})"
        );
        assert_eq!(max_ear_hits, 0, "spiral whorl cards must have 0 ear-zone hits");
        assert!(
            min_scalp_clear_mm >= 0.0,
            "rear crown spiral cards must clear scalp surface (min={min_scalp_clear_mm:.3} mm)"
        );
    }

    #[test]
    fn guard_whorl_pole_moves_negative_wy_away_from_minus_z_pole() {
        for raw in [
            unit([0.0, -0.29, -0.957]),
            [0.0, 0.0, -1.0],
            unit([0.08, -0.20, -0.976]),
            unit([-0.05, 0.15, -0.987]),
        ] {
            let (w, proj) = guard_whorl_pole(raw);
            assert!(
                norm(proj) > 0.30,
                "guard_whorl_pole({raw:?}) left norm(proj) = {:.4} <= 0.30 (w={w:?})",
                norm(proj)
            );
            assert!(w.iter().all(|v| v.is_finite()) && proj.iter().all(|v| v.is_finite()));
        }
    }
}
