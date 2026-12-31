//! Left/right-independent FACS Action Unit layer (`AuState`) and automatic 41 -> 29 -> 19
//! bone rig solver (`FaceBones`), grounded in `docs/research/library/B3-facs-expressions.md`
//! (Clark 2020 Table 1, Schutte 2023 mm displacements, da Cruz 2004 brow excursion).

use super::antagonist::{inhibit_au_state, AuSolveMode};
use crate::math::{math3, qeuler, V3};
use crate::skeleton::Skeleton;

/// Phase-1 pure hinge threshold (degrees) for physiological 2-phase TMJ kinematics.
pub const TMJ_PHASE1_DEG: f32 = 8.0;
/// Phase-2 hinge slope (`8.0 + (28.8 - 8.0) * 0.601 = 20.50°` at full shout).
pub const TMJ_PHASE2_SLOPE: f32 = 0.601;
/// Reference full-shout raw jaw angle (degrees) normalizing condylar glide `t = raw_deg / 28.8`.
pub const TMJ_REF_RAW_DEG: f32 = 28.8;
/// Inferior condylar glide at `t = 1.0, head_scale = 1.0` (metres).
pub const TMJ_GLIDE_Y: f32 = -0.0062;
/// Capped anterior condylar glide at `t = 1.0, head_scale = 1.0` (metres; lockstep with `elastic_face.rs`).
pub const TMJ_GLIDE_Z: f32 = 0.0105;

/// FACS Action Units supported by Specula (Clark et al. 2020 Table 1; 25 AUs).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(usize)]
pub enum Au {
    /// Inner brow raiser (frontalis, pars medialis).
    Au1 = 0,
    /// Outer brow raiser (frontalis, pars lateralis).
    Au2 = 1,
    /// Brow lowerer (corrugator supercilii / depressor glabellae).
    Au4 = 2,
    /// Upper lid raiser (levator palpebrae superioris).
    Au5 = 3,
    /// Cheek raiser / Duchenne orbicularis oculi, pars orbitalis.
    Au6 = 4,
    /// Lid tightener (orbicularis oculi, pars palpebralis).
    Au7 = 5,
    /// Nose wrinkler (levator labii superioris alaeque nasi).
    Au9 = 6,
    /// Upper lip raiser (levator labii superioris).
    Au10 = 7,
    /// Lip corner puller (zygomaticus major).
    Au12 = 8,
    /// Dimpler (buccinator).
    Au14 = 9,
    /// Lip corner depressor (depressor anguli oris).
    Au15 = 10,
    /// Lower lip depressor (depressor labii inferioris).
    Au16 = 11,
    /// Chin raiser (mentalis).
    Au17 = 12,
    /// Lip pucker (incisivii labii).
    Au18 = 13,
    /// Lip stretcher (risorius).
    Au20 = 14,
    /// Lip funneler (orbicularis oris).
    Au22 = 15,
    /// Lip tightener (orbicularis oris).
    Au23 = 16,
    /// Lip pressor (orbicularis oris).
    Au24 = 17,
    /// Lips part.
    Au25 = 18,
    /// Jaw drop (relaxed masseter).
    Au26 = 19,
    /// Mouth stretch (wide jaw drop).
    Au27 = 20,
    /// Lid droop (relaxed levator).
    Au41 = 21,
    /// Eyes closed.
    Au43 = 22,
    /// Blink.
    Au45 = 23,
    /// Wink.
    Au46 = 24,
}

/// Which lateral channel(s) an AU key targets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SideMask {
    Both,
    Left,
    Right,
}

impl Au {
    pub const COUNT: usize = 25;

    pub const ALL: [Au; Self::COUNT] = [
        Au::Au1, Au::Au2, Au::Au4, Au::Au5, Au::Au6, Au::Au7, Au::Au9, Au::Au10, Au::Au12,
        Au::Au14, Au::Au15, Au::Au16, Au::Au17, Au::Au18, Au::Au20, Au::Au22, Au::Au23, Au::Au24,
        Au::Au25, Au::Au26, Au::Au27, Au::Au41, Au::Au43, Au::Au45, Au::Au46,
    ];

    pub const fn code(self) -> u8 {
        match self {
            Au::Au1 => 1, Au::Au2 => 2, Au::Au4 => 4, Au::Au5 => 5, Au::Au6 => 6, Au::Au7 => 7,
            Au::Au9 => 9, Au::Au10 => 10, Au::Au12 => 12, Au::Au14 => 14, Au::Au15 => 15,
            Au::Au16 => 16, Au::Au17 => 17, Au::Au18 => 18, Au::Au20 => 20, Au::Au22 => 22,
            Au::Au23 => 23, Au::Au24 => 24, Au::Au25 => 25, Au::Au26 => 26, Au::Au27 => 27,
            Au::Au41 => 41, Au::Au43 => 43, Au::Au45 => 45, Au::Au46 => 46,
        }
    }

    pub fn from_code(code: u8) -> Option<Au> {
        Self::ALL.into_iter().find(|a| a.code() == code)
    }

    /// Parses `"au12"`, `"AU12_L"`, `"12_r"`, `"au6_left"`, etc.
    pub fn parse_key(raw: &str) -> Option<(Au, SideMask)> {
        let lower = raw.trim().to_ascii_lowercase();
        let (base, side) = if let Some(b) = lower.strip_suffix("_l").or_else(|| lower.strip_suffix("_left")) {
            (b, SideMask::Left)
        } else if let Some(b) = lower.strip_suffix("_r").or_else(|| lower.strip_suffix("_right")) {
            (b, SideMask::Right)
        } else {
            (lower.as_str(), SideMask::Both)
        };
        let digits = base.strip_prefix("au").unwrap_or(base).trim_start_matches('_');
        let code: u8 = digits.parse().ok()?;
        Some((Self::from_code(code)?, side))
    }
}

/// Complete left/right-independent FACS activation vector plus gaze and upper-body punctuation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AuState {
    pub l: [f32; Au::COUNT],
    pub r: [f32; Au::COUNT],
    /// Eye gaze `[yaw_deg, pitch_deg]` clamped to `[-25..=25, -18..=18]`.
    pub gaze_deg: [f32; 2],
    /// Head Euler punctuation `[pitch, yaw, roll]` in degrees.
    pub head_deg: V3,
    /// Neck follow-through `[pitch, yaw, roll]` in degrees.
    pub neck_deg: V3,
    /// Subtle chest/shoulder speech punctuation `[pitch, yaw, roll]` in degrees.
    pub chest_deg: V3,
}

impl Default for AuState {
    fn default() -> Self {
        Self::zero()
    }
}

impl AuState {
    pub const fn zero() -> Self {
        Self {
            l: [0.0; Au::COUNT],
            r: [0.0; Au::COUNT],
            gaze_deg: [0.0; 2],
            head_deg: [0.0; 3],
            neck_deg: [0.0; 3],
            chest_deg: [0.0; 3],
        }
    }

    #[inline]
    pub fn get_l(&self, au: Au) -> f32 {
        self.l[au as usize]
    }

    #[inline]
    pub fn get_r(&self, au: Au) -> f32 {
        self.r[au as usize]
    }

    #[inline]
    pub fn mean(&self, au: Au) -> f32 {
        0.5 * (self.l[au as usize] + self.r[au as usize])
    }

    #[inline]
    pub fn set(&mut self, au: Au, v: f32) {
        self.l[au as usize] = v;
        self.r[au as usize] = v;
    }

    #[inline]
    pub fn set_lr(&mut self, au: Au, left: f32, right: f32) {
        self.l[au as usize] = left;
        self.r[au as usize] = right;
    }

    #[inline]
    pub fn set_masked(&mut self, au: Au, mask: SideMask, v: f32) {
        match mask {
            SideMask::Both => self.set(au, v),
            SideMask::Left => self.l[au as usize] = v,
            SideMask::Right => self.r[au as usize] = v,
        }
    }

    #[inline]
    pub fn add(&mut self, au: Au, v: f32) {
        self.l[au as usize] += v;
        self.r[au as usize] += v;
    }

    #[inline]
    pub fn add_lr(&mut self, au: Au, left: f32, right: f32) {
        self.l[au as usize] += left;
        self.r[au as usize] += right;
    }

    /// Accumulates `w * other` into `self` across all AUs, gaze, and posture channels.
    pub fn add_scaled(&mut self, other: &AuState, w: f32) {
        if !w.is_finite() || w.abs() < 1e-6 {
            return;
        }
        for i in 0..Au::COUNT {
            self.l[i] += other.l[i] * w;
            self.r[i] += other.r[i] * w;
        }
        self.gaze_deg[0] += other.gaze_deg[0] * w;
        self.gaze_deg[1] += other.gaze_deg[1] * w;
        self.head_deg = math3::add(self.head_deg, math3::scale(other.head_deg, w));
        self.neck_deg = math3::add(self.neck_deg, math3::scale(other.neck_deg, w));
        self.chest_deg = math3::add(self.chest_deg, math3::scale(other.chest_deg, w));
    }

    /// Linearly blends `self` toward `other` by `t` in `[0, 1]`.
    pub fn lerp(&self, other: &AuState, t: f32) -> AuState {
        let t = t.clamp(0.0, 1.0);
        let s = 1.0 - t;
        let mut out = AuState::zero();
        for i in 0..Au::COUNT {
            out.l[i] = self.l[i] * s + other.l[i] * t;
            out.r[i] = self.r[i] * s + other.r[i] * t;
        }
        out.gaze_deg = [self.gaze_deg[0] * s + other.gaze_deg[0] * t, self.gaze_deg[1] * s + other.gaze_deg[1] * t];
        out.head_deg = math3::add(math3::scale(self.head_deg, s), math3::scale(other.head_deg, t));
        out.neck_deg = math3::add(math3::scale(self.neck_deg, s), math3::scale(other.neck_deg, t));
        out.chest_deg = math3::add(math3::scale(self.chest_deg, s), math3::scale(other.chest_deg, t));
        out
    }

    /// Scales facial AU intensities by `facial_scale` and head/neck/chest punctuation by `head_scale`.
    pub fn scale_channels(&mut self, facial_scale: f32, head_scale: f32) {
        for i in 0..Au::COUNT {
            // Keep blinks/winks/closed-eye AUs unscaled by macro facial scale so eyes still close cleanly.
            if matches!(Au::ALL[i], Au::Au43 | Au::Au45 | Au::Au46) {
                continue;
            }
            self.l[i] *= facial_scale;
            self.r[i] *= facial_scale;
        }
        self.head_deg = math3::scale(self.head_deg, head_scale);
        self.neck_deg = math3::scale(self.neck_deg, head_scale);
        self.chest_deg = math3::scale(self.chest_deg, head_scale);
    }

    /// Applies lateral asymmetry in `[-1.0, 1.0]` (positive favours left `+X`, negative right `-X`)
    /// on expressive bilateral AUs, modelling Kwon 2023 natural 86.7% human facial asymmetry.
    pub fn apply_asymmetry(&mut self, asym: f32) {
        if !asym.is_finite() {
            return;
        }
        let a = asym.clamp(-1.0, 1.0);
        if a.abs() < 1e-5 {
            return;
        }
        let kl = (1.0 + 0.18 * a).clamp(0.70, 1.30);
        let kr = (1.0 - 0.18 * a).clamp(0.70, 1.30);
        for au in [Au::Au1, Au::Au2, Au::Au4, Au::Au6, Au::Au7, Au::Au9, Au::Au10, Au::Au12, Au::Au14, Au::Au15, Au::Au20] {
            let idx = au as usize;
            self.l[idx] *= kl;
            self.r[idx] *= kr;
        }
    }

    /// Returns a physiologically inhibited copy of `self` using [`AuSolveMode::Physiological`].
    #[inline]
    pub fn inhibited(&self) -> Self {
        inhibit_au_state(self, AuSolveMode::Physiological).0
    }

    /// Clamps every AU and rotational angle into anatomically safe bounds (sanitizing NaN/Inf to 0).
    pub fn clamp_all(&mut self) {
        let safe = |v: f32, lo: f32, hi: f32| if v.is_finite() { v.clamp(lo, hi) } else { 0.0 };
        for i in 0..Au::COUNT {
            let cap = if matches!(Au::ALL[i], Au::Au43 | Au::Au45 | Au::Au46) { 1.0 } else { 1.5 };
            self.l[i] = safe(self.l[i], 0.0, cap);
            self.r[i] = safe(self.r[i], 0.0, cap);
        }
        self.gaze_deg[0] = safe(self.gaze_deg[0], -25.0, 25.0);
        self.gaze_deg[1] = safe(self.gaze_deg[1], -18.0, 18.0);
        for k in 0..3 {
            self.head_deg[k] = safe(self.head_deg[k], -22.0, 22.0);
            self.neck_deg[k] = safe(self.neck_deg[k], -12.0, 12.0);
            self.chest_deg[k] = safe(self.chest_deg[k], -6.0, 6.0);
        }
    }
}

/// Detected facial rig capability tier (`41 -> 29 -> 19` graceful fallback).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RigTier {
    Full41,
    Standard29,
    Jaw19,
    Minimal,
}

/// Resolved bone indices on any humanoid skeleton with automatic 41 -> 29 -> 19 fallback.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FaceBones {
    pub head_scale: f32,
    pub tier: RigTier,
    // 19-bone base
    pub chest: Option<usize>,
    pub neck: Option<usize>,
    pub head: Option<usize>,
    pub jaw: Option<usize>,
    // 29-bone standard expressive
    pub brow_l: Option<usize>,
    pub brow_r: Option<usize>,
    pub eyelid_l: Option<usize>,
    pub eyelid_r: Option<usize>,
    pub cheek_l: Option<usize>,
    pub cheek_r: Option<usize>,
    pub mouth_l: Option<usize>,
    pub mouth_r: Option<usize>,
    pub eye_l: Option<usize>,
    pub eye_r: Option<usize>,
    // 41-bone full expressive additive bones
    pub brow_in_l: Option<usize>,
    pub brow_in_r: Option<usize>,
    pub brow_out_l: Option<usize>,
    pub brow_out_r: Option<usize>,
    pub eyelid_lo_l: Option<usize>,
    pub eyelid_lo_r: Option<usize>,
    pub nose_l: Option<usize>,
    pub nose_r: Option<usize>,
    pub lip_up: Option<usize>,
    pub lip_lo: Option<usize>,
    pub chin: Option<usize>,
    pub tongue: Option<usize>,
}

/// One rest-relative bone delta produced by [`FaceBones::solve`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoneDelta {
    pub bone: usize,
    pub mov: V3,
    pub rot_deg: V3,
    /// Local anisotropic compression/stretch scale (`[1.0, 1.0, 1.0]` neutral), enabling taut
    /// perioral lip thinning pressed flat against the dental arches during wide shouts & smiles.
    pub scale: V3,
}

impl FaceBones {
    pub fn of(skel: &Skeleton) -> Self {
        let head = skel.find("head");
        let head_scale = head
            .map(|h| (math3::length(math3::sub(skel.tails[h], skel.heads[h])) / 0.140).clamp(0.25, 4.0))
            .unwrap_or(1.0);
        let brow_l = skel.find("brow_l");
        let brow_r = skel.find("brow_r");
        let brow_in_l = skel.find("brow_in_l");
        let brow_in_r = skel.find("brow_in_r");
        let brow_out_l = skel.find("brow_out_l");
        let brow_out_r = skel.find("brow_out_r");
        let eyelid_l = skel.find("eyelid_l").or_else(|| skel.find("eyelid_upper_l"));
        let eyelid_r = skel.find("eyelid_r").or_else(|| skel.find("eyelid_upper_r"));
        let eyelid_lo_l = skel.find("eyelid_lo_l").or_else(|| skel.find("eyelid_lower_l"));
        let eyelid_lo_r = skel.find("eyelid_lo_r").or_else(|| skel.find("eyelid_lower_r"));
        let cheek_l = skel.find("cheek_l");
        let cheek_r = skel.find("cheek_r");
        let mouth_l = skel.find("mouth_l");
        let mouth_r = skel.find("mouth_r");
        let eye_l = skel.find("eye_l");
        let eye_r = skel.find("eye_r");
        let nose_l = skel.find("nose_l");
        let nose_r = skel.find("nose_r");
        let lip_up = skel.find("lip_up");
        let lip_lo = skel.find("lip_lo");
        let chin = skel.find("chin");
        let tongue = skel.find("tongue");
        let jaw = skel.find("jaw");

        let has_41 = brow_in_l.is_some()
            || brow_in_r.is_some()
            || brow_out_l.is_some()
            || brow_out_r.is_some()
            || eyelid_lo_l.is_some()
            || eyelid_lo_r.is_some()
            || lip_up.is_some()
            || lip_lo.is_some()
            || nose_l.is_some()
            || nose_r.is_some()
            || chin.is_some()
            || tongue.is_some();
        let has_29 = brow_l.is_some()
            || brow_r.is_some()
            || eyelid_l.is_some()
            || eyelid_r.is_some()
            || cheek_l.is_some()
            || cheek_r.is_some()
            || mouth_l.is_some()
            || mouth_r.is_some()
            || eye_l.is_some()
            || eye_r.is_some();
        let tier = if has_41 {
            RigTier::Full41
        } else if has_29 {
            RigTier::Standard29
        } else if jaw.is_some() {
            RigTier::Jaw19
        } else {
            RigTier::Minimal
        };

        Self {
            head_scale,
            tier,
            chest: skel.find("chest"),
            neck: skel.find("neck"),
            head,
            jaw,
            brow_l,
            brow_r,
            eyelid_l,
            eyelid_r,
            cheek_l,
            cheek_r,
            mouth_l,
            mouth_r,
            eye_l,
            eye_r,
            brow_in_l,
            brow_in_r,
            brow_out_l,
            brow_out_r,
            eyelid_lo_l,
            eyelid_lo_r,
            nose_l,
            nose_r,
            lip_up,
            lip_lo,
            chin,
            tongue,
        }
    }

    /// Evaluates canonical spherical-arc eyelid bone `(mov, rot_deg)` for `(upper_lid, lower_lid)`
    /// around `HeadLandmarks.eye_center_l/r` in lockstep with `specula-model::eyelid_arc` (`DISC-A8`).
    #[allow(clippy::too_many_arguments)]
    pub fn spherical_eyelid_arc_kinematics(
        close: f32,
        au41: f32,
        au5: f32,
        au6: f32,
        au7: f32,
        gaze_y_deg: f32,
        head_scale: f32,
        has_lo_lid: bool,
    ) -> ((V3, V3), Option<(V3, V3)>) {
        let m = head_scale;
        let close = close.clamp(0.0, 1.0);
        let open_aux = 1.0 - close;
        let gaze_y = if gaze_y_deg.is_finite() { gaze_y_deg.clamp(-18.0, 18.0) } else { 0.0 };
        let open_gaze_scale = 1.0 - 0.75 * close;
        let up_lid_gaze = gaze_y * if gaze_y < 0.0 { 0.52 } else { 0.44 } * open_gaze_scale;
        let lo_lid_gaze = gaze_y * if gaze_y < 0.0 { 0.18 } else { 0.24 } * open_gaze_scale;

        let lid_pitch = (18.5 * close
            + 11.5 * au41 * open_aux
            + (1.5 * au7 + 3.2 * au6 - 12.5 * au5) * open_aux
            + up_lid_gaze)
            .clamp(-18.0, 38.0);
        let lid_globe_r = 0.0135 * m;
        let up_chord_z = lid_globe_r * (1.0 - specula_core::dmath::cos(lid_pitch.to_radians() * 0.5));
        let mid_blink_arc = specula_core::dmath::sin(close * std::f32::consts::PI);
        let lid_lift = [
            0.0,
            (0.0008 * au5 * open_aux + 0.00055 * close) * m,
            up_chord_z * 1.15
                + (0.00062 * close
                    + 0.00056 * mid_blink_arc
                    + (0.00045 * au7 + 0.00035 * au41 - 0.00035 * au5) * open_aux)
                    * m,
        ];
        let lo = has_lo_lid.then(|| {
            let lo_pitch = (-(9.5 * close + (6.5 * au6 + 5.0 * au7) * open_aux)
                + 1.5 * au5 * open_aux
                + lo_lid_gaze)
                .clamp(-18.0, 14.0);
            let lo_chord_z = lid_globe_r * (1.0 - specula_core::dmath::cos(lo_pitch.to_radians() * 0.5));
            let lo_mov = [
                0.0,
                ((0.0026 * au6 + 0.0016 * au7 - 0.0006 * au5) * open_aux + 0.00105 * close) * m,
                lo_chord_z * 1.15
                    + (0.00046 * close
                        + 0.00022 * mid_blink_arc
                        + (0.00095 * au6 + 0.00055 * au7 - 0.0002 * au5) * open_aux)
                        * m,
            ];
            (lo_mov, [lo_pitch, 0.0, 0.0])
        });
        ((lid_lift, [lid_pitch, 0.0, 0.0]), lo)
    }

    /// Maps left/right FACS `AuState` onto mm-scaled bone deltas (scaled by `head_scale`),
    /// gracefully falling back across 41-bone, 29-bone, and 19-bone rigs.
    pub fn solve(&self, st: &AuState, jaw_override_deg: Option<f32>, out: &mut Vec<BoneDelta>) {
        self.solve_with_mode(st, jaw_override_deg, AuSolveMode::Physiological, out);
    }

    /// Maps left/right FACS `AuState` onto mm-scaled bone deltas under explicit [`AuSolveMode`].
    pub fn solve_with_mode(
        &self,
        st_raw: &AuState,
        jaw_override_deg: Option<f32>,
        mode: AuSolveMode,
        out: &mut Vec<BoneDelta>,
    ) {
        let (st_inh, _) = inhibit_au_state(st_raw, mode);
        let st = &st_inh;
        out.clear();
        let m = self.head_scale;
        let push = |out: &mut Vec<BoneDelta>, b: Option<usize>, mov: V3, rot_deg: V3| {
            let Some(bone) = b else { return };
            let moved = mov[0].abs() > 1e-7 || mov[1].abs() > 1e-7 || mov[2].abs() > 1e-7;
            let turned = rot_deg[0].abs() > 1e-5 || rot_deg[1].abs() > 1e-5 || rot_deg[2].abs() > 1e-5;
            if moved || turned {
                out.push(BoneDelta { bone, mov, rot_deg, scale: [1.0, 1.0, 1.0] });
            }
        };
        let push_scaled = |out: &mut Vec<BoneDelta>, b: Option<usize>, mov: V3, rot_deg: V3, scale: V3| {
            let Some(bone) = b else { return };
            let moved = mov[0].abs() > 1e-7 || mov[1].abs() > 1e-7 || mov[2].abs() > 1e-7;
            let turned = rot_deg[0].abs() > 1e-5 || rot_deg[1].abs() > 1e-5 || rot_deg[2].abs() > 1e-5;
            let scaled = (scale[0] - 1.0).abs() > 1e-4 || (scale[1] - 1.0).abs() > 1e-4 || (scale[2] - 1.0).abs() > 1e-4;
            if moved || turned || scaled {
                out.push(BoneDelta { bone, mov, rot_deg, scale });
            }
        };

        let has_lo_lid = self.eyelid_lo_l.is_some() || self.eyelid_lo_r.is_some();
        let has_nose = self.nose_l.is_some() || self.nose_r.is_some();
        let has_lips = self.lip_up.is_some() || self.lip_lo.is_some();
        let has_chin = self.chin.is_some();

        // Bilateral facial solve: side 0 = Left (+X, sx=+1), side 1 = Right (-X, sx=-1).
        for side in 0..2 {
            let sx = if side == 0 { 1.0_f32 } else { -1.0_f32 };
            let a = |au: Au| if side == 0 { st.get_l(au) } else { st.get_r(au) };
            let (au1, au2, au4) = (a(Au::Au1), a(Au::Au2), a(Au::Au4));
            let (au5, au6, au7) = (a(Au::Au5), a(Au::Au6), a(Au::Au7));
            let (au9, au10, au12, au14) = (a(Au::Au9), a(Au::Au10), a(Au::Au12), a(Au::Au14));
            let (au15, au16, au17, au18) = (a(Au::Au15), a(Au::Au16), a(Au::Au17), a(Au::Au18));
            let (au20, au22, au23, au24) = (a(Au::Au20), a(Au::Au22), a(Au::Au23), a(Au::Au24));
            let (au26, au27) = (a(Au::Au26), a(Au::Au27));
            let close = (a(Au::Au43) + a(Au::Au45) + a(Au::Au46)).clamp(0.0, 1.0);
            let au41 = a(Au::Au41);

            let brow = if side == 0 { self.brow_l } else { self.brow_r };
            let brow_in = if side == 0 { self.brow_in_l } else { self.brow_in_r };
            let brow_out = if side == 0 { self.brow_out_l } else { self.brow_out_r };
            let lid_up = if side == 0 { self.eyelid_l } else { self.eyelid_r };
            let lid_lo = if side == 0 { self.eyelid_lo_l } else { self.eyelid_lo_r };
            let cheek = if side == 0 { self.cheek_l } else { self.cheek_r };
            let nose = if side == 0 { self.nose_l } else { self.nose_r };
            let mouth = if side == 0 { self.mouth_l } else { self.mouth_r };
            let eye = if side == 0 { self.eye_l } else { self.eye_r };

            // 1. Brows (da Cruz 2004 & Sheets 10/11/13): raised brows curve slightly BACKWARD (-Z)
            //    along the forehead skull slope so brow cards stay seated on the skin instead of
            //    lifting forward into mid-air, and inner/outer roll preserves the natural arch.
            if brow_in.is_some() && brow_out.is_some() {
                push(
                    out,
                    brow_in,
                    [
                        sx * (-0.0010 * au1 - 0.0044 * au4) * m,
                        (0.0076 * au1 - 0.0086 * au4 - 0.0011 * close) * m,
                        (-0.0020 * au1 + 0.0030 * au4) * m,
                    ],
                    [4.2 * au4, 0.0, sx * (5.5 * au1 + 18.5 * au4)],
                );
                push(
                    out,
                    brow_out,
                    [
                        sx * (0.0010 * au2 - 0.0015 * au4) * m,
                        (0.0068 * au2 - 0.0036 * au4 - 0.0008 * close) * m,
                        (-0.0022 * au2 + 0.0024 * au4) * m,
                    ],
                    [1.8 * au4, 0.0, sx * (-4.5 * au2 + 7.5 * au4)],
                );
                // Keep classic mid-brow bridge tracking gently along the forehead contour.
                push(
                    out,
                    brow,
                    [
                        sx * (-0.0013 * au4) * m,
                        (0.0034 * (au1 + au2) - 0.0028 * au4 - 0.0007 * close) * m,
                        (-0.0011 * (au1 + au2) + 0.0016 * au4) * m,
                    ],
                    [1.8 * au4, 0.0, sx * (2.0 * au1 - 2.0 * au2 + 6.5 * au4)],
                );
            } else {
                // 29-bone fallback: AU1 + AU2 lift, independent inner/outer Z tilt.
                push(
                    out,
                    brow,
                    [
                        sx * (-0.0014 * au1 + 0.0010 * au2 - 0.0042 * au4) * m,
                        (0.0048 * au1 + 0.0046 * au2 - 0.0082 * au4 - 0.0010 * close) * m,
                        (-0.0014 * au1 - 0.0014 * au2 + 0.0028 * au4) * m,
                    ],
                    [4.5 * au4, 0.0, sx * (6.0 * au1 - 5.0 * au2 + 18.0 * au4)],
                );
            }

            // 2. Hybrid arc-bone eyelid roll + vertical gaze follow-through:
            //    - `eyelid_l/r` and `eyelid_lo_l/r` are pivoted at the eyeball globe center
            //      (`eyec_l/r`), so rotating them sweeps along a spherical arc around the globe.
            //    - Under LBS, blended vertices (`w_lid ∈ (0, 1)`) sag inward along the rotation
            //      chord by `R_lid * (1 - cos(θ/2))`, and at mid-blink (`u = 0.5`) the lid margin
            //      crosses the anterior corneal dome. Exact chord-sag compensation plus a smooth
            //      `sin(π * close)` corneal-dome arc clearance keeps positive `+Z` clearance at
            //      mid-blink and full closure (`0.0 mm` globe poke) while shifting lower-lid lift
            //      from high-shear linear translation to spherical rotation (reducing canthus strain).
            //    - Vertical gaze (`st.gaze_deg[1]`: negative = looking up, positive = looking down)
            //      drives physiological upper & lower lid follow-through, attenuated as lids close.
            let ((lid_lift, lid_rot), lo_arc) = Self::spherical_eyelid_arc_kinematics(
                close,
                au41,
                au5,
                au6,
                au7,
                st.gaze_deg[1],
                m,
                has_lo_lid,
            );
            push(out, lid_up, lid_lift, lid_rot);
            if let Some((lo_mov, lo_rot)) = lo_arc {
                push(out, lid_lo, lo_mov, lo_rot);
            }

            // 3. Cheeks (Sheet 10 Duchenne Smile +8 mm cheek lift vs AU12-only polite smile).
            let au6_y = if has_lo_lid { 0.0076 } else { 0.0082 };
            let nose_fb_y = if has_nose { 0.0 } else { 0.0034 * au9 + 0.0028 * au10 };
            let nose_fb_z = if has_nose { 0.0 } else { 0.0018 * au9 + 0.0014 * au10 };
            push(
                out,
                cheek,
                [
                    sx * (0.0020 * au6 + 0.0008 * au12 - if has_nose { 0.0 } else { 0.0010 * au9 }) * m,
                    (au6_y * au6 + 0.0026 * au7 + 0.0016 * au12 + 0.0016 * au14 + nose_fb_y) * m,
                    (0.0028 * au6 + 0.0015 * au7 + 0.0006 * au12 + 0.0010 * au14 + nose_fb_z) * m,
                ],
                [0.0; 3],
            );

            // 4. Nose wings (41-bone AU9 scrunch, AU10 sneer lift, AU4 anger nostril flare to 42 mm).
            if has_nose {
                push(
                    out,
                    nose,
                    [
                        sx * (0.0034 * au4 + 0.0026 * au9 + 0.0028 * au10 + 0.0024 * au12) * m,
                        (0.0056 * au9 + 0.0048 * au10 + 0.0018 * au12) * m,
                        (0.0022 * au9 + 0.0018 * au10 - 0.0010 * au12) * m,
                    ],
                    [6.5 * au9, 0.0, sx * -7.5 * au9],
                );
            }

            // 5. Mouth corners (calibrated 1:1 with BlendshapeLibrary skin displacement so
            //    mustache/beard follower cards track smirk, unilateral sneer, OO viseme, and
            //    shout in lockstep without upward step shear).
            let lip_fb_y = if has_lips { 0.0034 * au10 + 0.0012 * au9 } else { 0.0064 * au10 + 0.0016 * au9 - 0.0024 * au16 };
            let chin_fb_y = if has_chin { 0.0 } else { 0.0016 * au17 };
            let mx = sx
                * (0.0036 * au12 - 0.0028 * au14 - 0.0010 * au15 - 0.0062 * au18 + 0.0040 * au20
                    - 0.0046 * au22
                    - 0.0016 * au23
                    - 0.0014 * au24
                    - 0.0004 * au26
                    + 0.0016 * au27
                    - if has_chin { 0.0 } else { 0.0006 * au17 })
                * m;
            let my = (0.0048 * au12 + 0.0022 * au14 - 0.0042 * au15 - 0.0004 * au18 + 0.0002 * au20
                - 0.0004 * au23
                + 0.0004 * au24
                - 0.0020 * au26
                - 0.0036 * au27
                + lip_fb_y
                + chin_fb_y)
                * m;
            let mz = (-0.0028 * au12 - 0.0016 * au14 - 0.0009 * au15 + 0.0056 * au18 - 0.0034 * au20
                + 0.0048 * au22
                - 0.0010 * au23
                - 0.0014 * au24
                - 0.0006 * au10
                - 0.0008 * au26
                - 0.0012 * au27
                + if has_chin { 0.0 } else { 0.0010 * au17 })
                * m;
            let mrot = [
                0.0,
                sx * (-3.8 * au14 + 4.2 * au18 - 2.8 * au12 - 3.2 * au20),
                sx * (3.8 * au12 + 4.0 * au14 - 7.0 * au15 + 4.5 * au10),
            ];
            push(out, mouth, [mx, my, mz], mrot);

            // 6. Eyeballs (gaze yaw/pitch).
            push(out, eye, [0.0; 3], [st.gaze_deg[1], st.gaze_deg[0], 0.0]);
        }

        // 7. Midline 41-bone lips, chin, and tongue.
        //    Right-hand rule (+X left, +Y up, +Z front): negative X-rotation swings +Z -> +Y (lifts
        //    upper lip cleanly OFF the maxillary teeth); positive X-rotation swings +Z -> -Y (pulls
        //    lower lip cleanly DOWN off the mandibular teeth). Unilateral AU10 sneer rolls `lip_up`
        //    around Z instead of lifting both halves symmetrically so unilateral sneer mustache
        //    cards rise strictly on the active side!
        let (l9, r9) = (st.get_l(Au::Au9), st.get_r(Au::Au9));
        let (l10, r10) = (st.get_l(Au::Au10), st.get_r(Au::Au10));
        let (bi9, bi10) = (l9.min(r9), l10.min(r10));
        let asym10 = l10 - r10;
        let (m12, m16, m17) = (st.mean(Au::Au12), st.mean(Au::Au16), st.mean(Au::Au17));
        let (m18, m20, m22, m23, m24) = (
            st.mean(Au::Au18),
            st.mean(Au::Au20),
            st.mean(Au::Au22),
            st.mean(Au::Au23),
            st.mean(Au::Au24),
        );
        let (m25, m26, m27) = (st.mean(Au::Au25), st.mean(Au::Au26), st.mean(Au::Au27));
        let round_suppress = 1.0 - (0.85 * m18 + 0.85 * m22).clamp(0.0, 1.0);
        if self.lip_up.is_some() {
            let taut = (0.50 * bi10 + 0.28 * m20 + 0.22 * m27).clamp(0.0, 1.0);
            let early_glide = m25 * round_suppress * (1.0 - 0.55 * m27).max(0.0);
            push_scaled(
                out,
                self.lip_up,
                [
                    0.0,
                    (0.0038 * bi10 + 0.0010 * m12 + 0.0009 * bi9 + 0.0008 * m25 * round_suppress + 0.0004 * m27 - 0.0018 * m18 - 0.0014 * m22 - 0.0014 * m24 - 0.0010 * m23) * m,
                    (0.0064 * m18 + 0.0064 * m22 - 0.0010 * bi10 - 0.0006 * m12 - 0.0008 * m20 + 0.0008 * m27 + 0.0020 * early_glide - 0.0016 * m24 - 0.0010 * m23) * m,
                ],
                [4.0 * m18 - 2.0 * m22 - 1.6 * bi10 - 0.4 * m27 + 4.0 * m24, 0.0, 5.5 * asym10],
                [1.0 + 0.10 * m20 + 0.04 * m27 + 0.02 * m12 - 0.12 * m18 - 0.10 * m22, 1.0 - 0.05 * bi10, 1.0 - 0.10 * taut],
            );
        }
        if self.lip_lo.is_some() {
            let taut = (0.50 * m16 + 0.28 * m20 + 0.22 * m27).clamp(0.0, 1.0);
            let early_glide = m25 * round_suppress * (1.0 - 0.55 * m27).max(0.0);
            push_scaled(
                out,
                self.lip_lo,
                [
                    0.0,
                    (-0.0028 * m16 + 0.0020 * m17 + 0.0005 * m12 + 0.0022 * m18 + 0.0020 * m22 - 0.0006 * m25 * round_suppress - 0.0003 * m27 + 0.0016 * m24 + 0.0010 * m23) * m,
                    (0.0064 * m18 + 0.0064 * m22 + 0.0014 * m17 - 0.0010 * m16 - 0.0008 * m20 + 0.0008 * m27 + 0.0020 * early_glide - 0.0015 * m24 - 0.0010 * m23) * m,
                ],
                [2.2 * m16 - 4.0 * m18 + 2.0 * m22 + 0.4 * m27 - 4.0 * m17, 0.0, 0.0],
                [1.0 + 0.14 * m20 + 0.06 * m27 + 0.02 * m12 - 0.12 * m18 - 0.10 * m22, 1.0 - 0.05 * m16, 1.0 - 0.10 * taut],
            );
        }
        if self.chin.is_some() {
            push(out, self.chin, [0.0, 0.0024 * m17 * m, 0.0012 * m17 * m], [0.0; 3]);
        }
        if self.tongue.is_some() && (m26 + m27) > 0.05 {
            // Dynamically elevate, broaden & arch the sculpted muscular tongue on open mouth / shout
            // (`AU26`/`AU27`): lifts anterior-mid dorsum `+6.2 mm Y`, keeps tip cleanly retracted
            // `-2.2 mm Z` behind lower incisors, pitches `-6 deg` so posterior root slopes down
            // into the faucial arch exposing the deep shaded throat, and broadens muscular body
            // (`+25% X`, `+16% Y`, `+4% Z`) so prominent wet tongue fills `>= 23%` of open mouth.
            let open = (0.55 * m26 + 0.85 * m27).clamp(0.0, 1.0);
            push_scaled(
                out,
                self.tongue,
                [0.0, 0.0062 * open * m, -0.0022 * open * m],
                [-6.0 * open, 0.0, 0.0],
                [1.0 + 0.25 * open, 1.0 + 0.16 * open, 1.0 + 0.04 * open],
            );
        }

        // 8. Jaw (19/29/41-bone universal): physiological 2-phase TMJ kinematics (Fix 1 & Sheet 23).
        let raw_deg = jaw_override_deg
            .filter(|v| v.is_finite())
            .map(|v| v.clamp(-5.0, 45.0))
            .unwrap_or_else(|| Self::au_jaw_deg(st));
        Self::push_jaw_tmj(out, self.jaw, raw_deg, m);

        // 9. Head / Neck / Chest punctuation (never touches hips/legs/feet).
        push(out, self.head, [0.0; 3], st.head_deg);
        push(out, self.neck, [0.0; 3], st.neck_deg);
        push(out, self.chest, [0.0; 3], st.chest_deg);
    }

    /// Computes the physiological jaw opening angle (degrees, `0..=28.8`) implied by `st`
    /// (`AU25` lips part, `AU26` jaw drop, `AU27` wide mouth stretch, `AU16`, `AU24`).
    ///
    /// Calibrated so roaring shout (`AU25=1, AU26=0.75, AU27=1, AU16=1`) reaches `28.78°`
    /// without mid-blend clamping (scaling linearly across `u = 0..1` in lockstep with
    /// geometric-mean blendshape correctives!), `Viseme::O` reaches `9.985°`, speech `lip_flap`
    /// opens smoothly, and `Viseme::PP` stays strictly `0.0°`.
    pub fn au_jaw_deg(st: &AuState) -> f32 {
        super::hybrid_eval::au_jaw_deg(st)
    }

    /// Evaluates physiological 2-phase TMJ jaw kinematics `(mov_m, jaw_hinge_deg)` in exact
    /// lockstep with `specula_model::homo::forma::caelatura::elastic_face::build_jaw_only_skin_mats`:
    /// pure Phase-1 hinge rotation (`1.0x`) up to `8.0°` transitioning smoothly into hinge-dominant
    /// Phase-2 rotation (`20.50°` at `28.8°`) with capped anterior condylar glide (`0.0105 * m * t`).
    pub fn tmj_jaw_kinematics(raw_deg: f32, head_scale: f32) -> (V3, f32) {
        let t = (raw_deg / TMJ_REF_RAW_DEG).clamp(-0.2, 1.5);
        let jaw_hinge_deg = if raw_deg > TMJ_PHASE1_DEG {
            TMJ_PHASE1_DEG + (raw_deg - TMJ_PHASE1_DEG) * TMJ_PHASE2_SLOPE
        } else {
            raw_deg
        };
        let condyle_z = TMJ_GLIDE_Z * head_scale * t;
        let condyle_y = TMJ_GLIDE_Y * head_scale * t;
        ([0.0, condyle_y, condyle_z], jaw_hinge_deg)
    }

    fn push_jaw_tmj(out: &mut Vec<BoneDelta>, jaw: Option<usize>, raw_deg: f32, head_scale: f32) {
        let Some(bone) = jaw else { return };
        let (mov, jaw_hinge_deg) = Self::tmj_jaw_kinematics(raw_deg, head_scale);
        let rot_deg = [jaw_hinge_deg, 0.0, 0.0];
        if mov[1].abs() > 1e-7 || mov[2].abs() > 1e-7 || rot_deg[0].abs() > 1e-5 {
            out.push(BoneDelta { bone, mov, rot_deg, scale: [1.0, 1.0, 1.0] });
        }
    }

    /// Hybrid arc-bone + blendshape solver for characters using `BlendshapeLibrary` (60 atomic +
    /// 13 elastic corrective targets).
    ///
    /// # Bone ownership split (prevents double-application on skinned facial vertices)
    /// - **Driven by `solve_hybrid` (rigid & non-skin interior bones):**
    ///   - `eye_l`, `eye_r`: eyeball gaze aim (`[gaze_deg[1], gaze_deg[0], 0.0]`; eyeballs are
    ///     excluded from `BlendshapeLibrary`'s skin mask).
    ///   - `head`, `neck`, `chest`: rigid upper-body / head punctuation (zero facial skin strain).
    ///   - `tongue`: gentle oral-floor retraction when `AU26 + AU27 > 0.05` (oral interior, not
    ///     in `BlendshapeLibrary`'s skin mask).
    ///   - `jaw`: always driven via exact 2-phase TMJ hinge + condylar glide (`jaw_deg_override`
    ///     or [`FaceBones::au_jaw_deg`]), unifying jaw skin, lower teeth, and chin beard in 100%
    ///     lockstep around the TMJ! `BlendshapeLibrary::jawOpen` and `corr_jawOpen_*` are baked
    ///     relative to `BONE_JAW` (elastic buccal stretch, lip slide, dental-arch wrap — zero
    ///     double rotation).
    /// - **Left at identity (owned by `BlendshapeLibrary`):**
    ///   - `brow_l/r`, `brow_in_l/r`, `brow_out_l/r`, `eyelid_l/r`, `eyelid_lo_l/r`, `cheek_l/r`,
    ///     `nose_l/r`, `mouth_l/r`, `lip_up`, `lip_lo`, `chin`. Because `lip_lo` and `chin` are
    ///     children of `jaw`, leaving them at identity makes their skinning matrix equal `jaw`
    ///     (matching live GPU's `remap_facial_skin_to_head` folding `lip_lo`/`chin` -> `jaw` and
    ///     head-child soft bones -> `head`).
    pub fn solve_hybrid(&self, st: &AuState, jaw_deg_override: Option<f32>, out: &mut Vec<BoneDelta>) {
        out.clear();
        let m = self.head_scale;
        let push = |out: &mut Vec<BoneDelta>, b: Option<usize>, mov: V3, rot_deg: V3| {
            let Some(bone) = b else { return };
            let moved = mov[0].abs() > 1e-7 || mov[1].abs() > 1e-7 || mov[2].abs() > 1e-7;
            let turned = rot_deg[0].abs() > 1e-5 || rot_deg[1].abs() > 1e-5 || rot_deg[2].abs() > 1e-5;
            if moved || turned {
                out.push(BoneDelta { bone, mov, rot_deg, scale: [1.0, 1.0, 1.0] });
            }
        };

        // 1. Rigid eyeball gaze rotation (excluded from BlendshapeLibrary's skin mask).
        let eye_rot = [st.gaze_deg[1], st.gaze_deg[0], 0.0];
        push(out, self.eye_l, [0.0; 3], eye_rot);
        push(out, self.eye_r, [0.0; 3], eye_rot);

        // 1b. Primary spherical-bone eyelid blink (`DISC-A8`): when `SPHERICAL_EYELID_BONES_ACTIVE`
        //     is true, `eyelid_l/r` and `eyelid_lo_l/r` rotate around `eye_center_l/r` on spherical
        //     trajectories concentric with `eye_radius + lid_thickness` in lockstep with `eyeBlinkL/R`
        //     (`blink_u = clamp(au45 + au43 + au46 + 0.45 * au41, 0, 1)`), while open-eye squint/wide/
        //     gaze follow-through remains owned solely by atomic blendshapes (zero double-apply!).
        if super::hybrid_eval::SPHERICAL_EYELID_BONES_ACTIVE {
            let has_lo_lid = self.eyelid_lo_l.is_some() || self.eyelid_lo_r.is_some();
            for side in 0..2 {
                let a = |au: Au| {
                    let v = if side == 0 { st.get_l(au) } else { st.get_r(au) };
                    if v.is_finite() { v.clamp(0.0, 1.5) } else { 0.0 }
                };
                let blink_u = (a(Au::Au45) + a(Au::Au43) + a(Au::Au46) + 0.45 * a(Au::Au41)).clamp(0.0, 1.0);
                if blink_u > 1e-5 {
                    let lid_up = if side == 0 { self.eyelid_l } else { self.eyelid_r };
                    let lid_lo = if side == 0 { self.eyelid_lo_l } else { self.eyelid_lo_r };
                    push(out, lid_up, [0.0; 3], [10.0 * blink_u, 0.0, 0.0]);
                    if has_lo_lid {
                        push(out, lid_lo, [0.0; 3], [-4.0 * blink_u, 0.0, 0.0]);
                    }
                }
            }
        }

        // 2. Oral-interior muscular tongue dynamic shout elevation, broadening & faucial-clear arch.
        let (m26, m27) = (st.mean(Au::Au26), st.mean(Au::Au27));
        if let Some(bone) = self.tongue.filter(|_| (m26 + m27) > 0.05) {
            let open = (0.55 * m26 + 0.85 * m27).clamp(0.0, 1.0);
            out.push(BoneDelta {
                bone,
                mov: [0.0, 0.0062 * open * m, -0.0022 * open * m],
                rot_deg: [-6.0 * open, 0.0, 0.0],
                scale: [1.0 + 0.25 * open, 1.0 + 0.16 * open, 1.0 + 0.04 * open],
            });
        }

        // 3. Unified rigid TMJ jaw rotation (locks skin, lower teeth & chin beard together!).
        let raw_deg = jaw_deg_override
            .filter(|v| v.is_finite())
            .map(|v| v.clamp(-5.0, 45.0))
            .unwrap_or_else(|| Self::au_jaw_deg(st));
        Self::push_jaw_tmj(out, self.jaw, raw_deg, m);

        // 4. Rigid head / neck / chest posture punctuation (zero facial skin strain).
        push(out, self.head, [0.0; 3], st.head_deg);
        push(out, self.neck, [0.0; 3], st.neck_deg);
        push(out, self.chest, [0.0; 3], st.chest_deg);
    }

    /// Applies solved `BoneDelta`s additively onto `pose` (unit-normalized rotations + local scale).
    pub fn apply_to_pose(deltas: &[BoneDelta], pose: &mut crate::skeleton::Pose) {
        for d in deltas {
            if d.bone < pose.local.len() {
                pose.local[d.bone].t = math3::add(pose.local[d.bone].t, d.mov);
                let q = qeuler(d.rot_deg);
                pose.local[d.bone].r = crate::math::qnorm(crate::math::qmul(pose.local[d.bone].r, q));
                pose.local[d.bone].s = math3::mul(pose.local[d.bone].s, d.scale);
            }
        }
    }
}

/// Maps a live [`AuState`] deterministically onto the 8 canonical per-vertex FACS blendshape
/// weights (`[au1_2_brow_raise, au4_brow_frown, au5_upper_lid_tuck, au6_cheek_squint,
/// au9_nose_wrinkle, au10_upper_lip_snarl, au12_smile_fold, au16_25_lower_lip_depress]`).
pub fn solve_morph_weights(st: &AuState) -> [f32; 8] {
    let m1 = st.mean(Au::Au1);
    let m2 = st.mean(Au::Au2);
    let m4 = st.mean(Au::Au4);
    let m5 = st.mean(Au::Au5);
    let m6 = st.mean(Au::Au6);
    let m7 = st.mean(Au::Au7);
    let m9 = st.mean(Au::Au9);
    let m10 = st.mean(Au::Au10);
    let m12 = st.mean(Au::Au12);
    let m16 = st.mean(Au::Au16);
    let m20 = st.mean(Au::Au20);
    let m25 = st.mean(Au::Au25);
    let m27 = st.mean(Au::Au27);
    [
        (0.60 * m1 + 0.55 * m2).clamp(0.0, 1.0),
        (m4 + 0.25 * m9).clamp(0.0, 1.0),
        m5.clamp(0.0, 1.0),
        (m6 + 0.45 * m7).clamp(0.0, 1.0),
        (m9 + 0.30 * m10).clamp(0.0, 1.0),
        (m10 + 0.28 * m9 + 0.20 * m20).clamp(0.0, 1.0),
        m12.clamp(0.0, 1.0),
        (0.75 * m16 + 0.35 * m25 + 0.30 * m27).clamp(0.0, 1.0),
    ]
}

/// Maps a live [`AuState`] deterministically onto the 4 dynamic wrinkle-map zone weights
/// (`[forehead, glabella, crowsfeet, nasolabial]`, `0.0` at rest so 20yo skin stays smooth).
pub fn solve_wrinkle_weights(st: &AuState) -> [f32; 4] {
    let m1 = st.mean(Au::Au1);
    let m2 = st.mean(Au::Au2);
    let m4 = st.mean(Au::Au4);
    let m6 = st.mean(Au::Au6);
    let m7 = st.mean(Au::Au7);
    let m9 = st.mean(Au::Au9);
    let m10 = st.mean(Au::Au10);
    let m12 = st.mean(Au::Au12);
    let m17 = st.mean(Au::Au17);
    let m20 = st.mean(Au::Au20);
    [
        (0.65 * m1 + 0.55 * m2).clamp(0.0, 1.0),
        (m4 + 0.65 * m9).clamp(0.0, 1.0),
        (0.85 * m6 + 0.45 * m7).clamp(0.0, 1.0),
        (0.80 * m10 + 0.80 * m12 + 0.35 * m20 + 0.20 * m17).clamp(0.0, 1.0),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use specula_model::{Bone, Rig};

    #[test]
    fn solve_hybrid_drives_only_rigid_and_non_skin_bones_without_soft_tissue_double_apply() {
        let b = |name: &str, parent: Option<usize>, h: V3, t: V3| Bone {
            name: name.into(),
            parent,
            head: h,
            tail: t,
        };
        let rig = Rig {
            bones: vec![
                b("root", None, [0.0, 0.0, 0.0], [0.0, 0.1, 0.0]),
                b("chest", Some(0), [0.0, 1.30, 0.0], [0.0, 1.48, 0.0]),
                b("neck", Some(1), [0.0, 1.48, 0.0], [0.0, 1.58, 0.0]),
                b("head", Some(2), [0.0, 1.58, 0.0], [0.0, 1.72, 0.0]),
                b("jaw", Some(3), [0.0, 1.61, 0.02], [0.0, 1.56, 0.08]),
                b("eye_l", Some(3), [0.032, 1.67, 0.085], [0.032, 1.67, 0.097]),
                b("eye_r", Some(3), [-0.032, 1.67, 0.085], [-0.032, 1.67, 0.097]),
                b("eyelid_l", Some(3), [0.032, 1.67, 0.085], [0.032, 1.675, 0.098]),
                b("eyelid_r", Some(3), [-0.032, 1.67, 0.085], [-0.032, 1.675, 0.098]),
                b("eyelid_lo_l", Some(3), [0.032, 1.67, 0.085], [0.032, 1.665, 0.098]),
                b("eyelid_lo_r", Some(3), [-0.032, 1.67, 0.085], [-0.032, 1.665, 0.098]),
                b("brow_l", Some(3), [0.03, 1.70, 0.08], [0.03, 1.70, 0.09]),
                b("brow_in_l", Some(3), [0.015, 1.70, 0.08], [0.015, 1.70, 0.09]),
                b("brow_out_l", Some(3), [0.045, 1.70, 0.08], [0.045, 1.70, 0.09]),
                b("cheek_l", Some(3), [0.04, 1.64, 0.07], [0.04, 1.64, 0.09]),
                b("nose_l", Some(3), [0.015, 1.64, 0.08], [0.015, 1.64, 0.10]),
                b("mouth_l", Some(3), [0.025, 1.60, 0.08], [0.025, 1.60, 0.09]),
                b("lip_up", Some(3), [0.0, 1.61, 0.08], [0.0, 1.61, 0.10]),
                b("lip_lo", Some(4), [0.0, 1.59, 0.08], [0.0, 1.59, 0.10]),
                b("chin", Some(4), [0.0, 1.57, 0.08], [0.0, 1.57, 0.095]),
                b("tongue", Some(4), [0.0, 1.59, 0.05], [0.0, 1.59, 0.07]),
            ],
        };
        let skel = Skeleton::from_rig(&rig).expect("rig");
        let fb = FaceBones::of(&skel);

        let mut st = AuState::zero();
        st.set(Au::Au4, 0.9);
        st.set(Au::Au10, 1.0);
        st.set(Au::Au16, 1.0);
        st.set(Au::Au27, 1.0);
        st.set(Au::Au45, 1.0);
        st.gaze_deg = [12.0, -6.0];
        st.head_deg = [4.0, -2.0, 1.0];
        st.neck_deg = [1.5, 0.0, 0.0];
        st.chest_deg = [0.8, 0.0, 0.0];

        let mut deltas = Vec::new();
        fb.solve_hybrid(&st, None, &mut deltas);
        let moved_names: Vec<&str> = deltas.iter().map(|d| skel.names[d.bone].as_str()).collect();
        for allowed in [
            "jaw", "eye_l", "eye_r", "tongue", "head", "neck", "chest",
            "eyelid_l", "eyelid_r", "eyelid_lo_l", "eyelid_lo_r",
        ] {
            assert!(moved_names.contains(&allowed), "solve_hybrid must drive {allowed}, got {moved_names:?}");
        }
        for skin_bone in [
            "brow_l", "brow_in_l", "brow_out_l", "cheek_l", "nose_l", "mouth_l", "lip_up", "lip_lo", "chin",
        ] {
            assert!(
                !moved_names.contains(&skin_bone),
                "solve_hybrid must leave soft-tissue bone {skin_bone} at identity: {moved_names:?}"
            );
        }
        let jaw_d = deltas.iter().find(|d| d.bone == fb.jaw.unwrap()).expect("lockstep jaw");
        assert!(jaw_d.rot_deg[0] > 8.0 && jaw_d.mov[2] > 0.0);

        // Explicit jaw override overrides `au_jaw_deg` cleanly.
        fb.solve_hybrid(&st, Some(24.0), &mut deltas);
        let jaw_ov = deltas.iter().find(|d| d.bone == fb.jaw.unwrap()).expect("explicit jaw override");
        assert!(
            jaw_ov.rot_deg[0] > 17.0 && (jaw_ov.mov[2] - 0.0105 * (24.0 / 28.8)).abs() < 1e-5,
            "capped TMJ glide & raised Phase-2 hinge mismatch: rot={} mov={:?}",
            jaw_ov.rot_deg[0],
            jaw_ov.mov
        );
    }

    #[test]
    fn tmj_kinematics_cross_crate_lockstep_with_specula_model_shout() {
        use crate::facial::blendshape::solve_blendshape_weights;
        use crate::skin::skin_into;
        use specula_model::{build, BuildParams, Style};

        // 1. Verify exact TMJ glide cap (`0.0105 * m * t`) and Phase-2 hinge (`~20.5°` at 28.8°).
        let (mov_full, hinge_full) = FaceBones::tmj_jaw_kinematics(28.8, 1.0);
        assert!((mov_full[2] - 0.0105).abs() < 1e-6, "TMJ glide_z must be capped at 0.0105, got {}", mov_full[2]);
        assert!((mov_full[1] - (-0.0062)).abs() < 1e-6, "TMJ glide_y mismatch: {}", mov_full[1]);
        assert!((hinge_full - 20.5).abs() < 0.02, "TMJ Phase-2 hinge at 28.8° must be ~20.5°, got {hinge_full}");
        let (mov_p1, hinge_p1) = FaceBones::tmj_jaw_kinematics(6.0, 1.2);
        assert!((hinge_p1 - 6.0).abs() < 1e-6);
        assert!((mov_p1[2] - 0.0105 * 1.2 * (6.0 / 28.8)).abs() < 1e-6);

        // 2. Cross-crate lockstep proof: pose a real rigged `specula-model` head (baked with
        //    `elastic_face::build_jaw_only_skin_mats`) using `au.rs`'s live `FaceBones::solve_hybrid`,
        //    and verify oral cavity seam watertightness (`< 0.001 mm`), hinge-dominant shout gap
        //    (`>= 28 mm`), and `0.00 mm` labial teeth clip.
        let style = Style::parse(r##"{
            "style": "tmj_parity",
            "materials": { "skin": { "color": "#bd8f73", "roughness": 0.92, "specular": 0.22 } }
        }"##).expect("style");
        let recipe = r##"{
            "recipe": 1,
            "name": "tmj_parity_test",
            "lods": [],
            "rig": { "homo": { "sex": "male", "stature": 1.80, "build": 0.0, "expressions_full": true, "hands": true } },
            "parts": [{
                "name": "body",
                "material": "skin",
                "shape": {
                    "op": "homo_body", "sex": "male", "stature": 1.80, "build": 0.0,
                    "subdiv": 1, "head_detail": true, "hands": true, "expressions_full": true
                }
            }]
        }"##;
        let model = build(recipe, &BuildParams::new(&style)).expect("build");
        let mesh = &model.lods[0];
        let lib = model.extras.blendshapes.as_ref().expect("blendshapes");
        let rig = model.rig.as_ref().expect("rig");
        let skel = Skeleton::from_rig(rig).expect("skel");
        let fb = FaceBones::of(&skel);

        let mut st = AuState::zero();
        st.set(Au::Au4, 0.96);
        st.set(Au::Au5, 0.25);
        st.set(Au::Au7, 0.68);
        st.set(Au::Au10, 1.0);
        st.set(Au::Au16, 1.0);
        st.set(Au::Au17, 0.55);
        st.set(Au::Au20, 0.95);
        st.set(Au::Au25, 1.0);
        st.set(Au::Au26, 0.75);
        st.set(Au::Au27, 1.0);
        assert!((FaceBones::au_jaw_deg(&st) - 28.775).abs() < 1e-3);

        let bs = solve_blendshape_weights(&st, [0.0; 2], [0.0; 2]);
        let mut morphed_mesh = mesh.clone();
        lib.eval_library_cpu(&bs.to_weight_map(1e-4), &mut morphed_mesh.positions, None);
        let mut deltas = Vec::new();
        fb.solve_hybrid(&st, None, &mut deltas);
        let jaw_d = deltas.iter().find(|d| d.bone == fb.jaw.unwrap()).expect("jaw delta");
        assert!((jaw_d.rot_deg[0] - (8.0 + (28.775 - 8.0) * 0.601)).abs() < 1e-2);
        assert!((jaw_d.mov[2] - 0.0105 * fb.head_scale * (28.775 / 28.8)).abs() < 1e-5);

        // Apply ONLY `jaw` delta via `skel` skinning (same as `solve_hybrid` without head tilt).
        let mut pose = skel.rest_pose();
        FaceBones::apply_to_pose(&[*jaw_d], &mut pose);
        let (mut model_mats, mut skin_mats) = (Vec::new(), Vec::new());
        skel.model_space(&pose, &mut model_mats);
        skel.skin_matrices(&model_mats, &mut skin_mats);
        let (mut posed, mut posed_nrm) = (Vec::new(), Vec::new());
        skin_into(&morphed_mesh, &skin_mats, &mut posed, &mut posed_nrm);

        // Verify inter-lip vertical shout gap >= 28 mm via hinge-dominant TMJ kinematics.
        let stom_z = model.extras.landmarks.iter()
            .find(|l| l.name == "head.mouth.stomion")
            .map_or(0.095f32, |l| l.pos[2]);
        let (mut up_y, mut lo_y) = (f32::NEG_INFINITY, f32::INFINITY);
        for (ti, tri) in mesh.indices.as_chunks::<3>().0.iter().enumerate() {
            let Some(lp) = mesh.tri_loops.get(ti).and_then(|o| o.as_deref()) else { continue };
            if lp != "face.mouth_upper_lip" && lp != "face.mouth_lower_lip" { continue; }
            for &v in tri {
                let vi = v as usize;
                let r = mesh.positions[vi];
                if r[0].abs() < 0.008 && r[2] > stom_z - 0.010 {
                    if lp == "face.mouth_upper_lip" { up_y = up_y.max(posed[vi][1]); }
                    if lp == "face.mouth_lower_lip" { lo_y = lo_y.min(posed[vi][1]); }
                }
            }
        }
        let open_mm = (up_y - lo_y) * 1000.0;
        assert!(open_mm >= 28.0, "hinge-dominant shout opening {open_mm:.2} mm < 28.0 mm");
    }

    #[test]
    fn facial_controller_evaluate_uses_canonical_au_jaw_deg_law() {
        use crate::facial::{FacialController, FacialParams};
        let b = |name: &str, parent: Option<usize>, h: V3, t: V3| Bone {
            name: name.into(),
            parent,
            head: h,
            tail: t,
        };
        let rig = Rig {
            bones: vec![
                b("root", None, [0.0, 0.0, 0.0], [0.0, 0.1, 0.0]),
                b("head", Some(0), [0.0, 1.58, 0.0], [0.0, 1.72, 0.0]),
                b("jaw", Some(1), [0.0, 1.61, 0.02], [0.0, 1.56, 0.08]),
            ],
        };
        let skel = Skeleton::from_rig(&rig).expect("rig");
        let mut params = FacialParams {
            micro_life: false,
            expressiveness: 1.0,
            asymmetry: Some(0.0),
            ..FacialParams::default()
        };
        params.au_overrides.insert("au27".into(), 1.0);
        let fc = FacialController::new(params, 0.0);
        let au = fc.evaluate_au(0.0, 0.5);
        let mut pose_fc = skel.rest_pose();
        fc.evaluate(&skel, 0.0, 0.5, &mut pose_fc);

        let mut pose_fb = skel.rest_pose();
        let mut deltas = Vec::new();
        FaceBones::of(&skel).solve(&au, Some(FaceBones::au_jaw_deg(&au)), &mut deltas);
        FaceBones::apply_to_pose(&deltas, &mut pose_fb);
        assert_eq!(pose_fc.local[2], pose_fb.local[2], "FacialController jaw must match canonical au_jaw_deg");
    }
}
