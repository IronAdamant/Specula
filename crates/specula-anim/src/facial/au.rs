//! Left/right-independent FACS Action Unit layer (`AuState`) and automatic 41 -> 29 -> 19
//! bone rig solver (`FaceBones`), grounded in `docs/research/library/B3-facs-expressions.md`
//! (Clark 2020 Table 1, Schutte 2023 mm displacements, da Cruz 2004 brow excursion).

use crate::math::{math3, qeuler, V3};
use crate::skeleton::Skeleton;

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
        let eyelid_l = skel.find("eyelid_l");
        let eyelid_r = skel.find("eyelid_r");
        let eyelid_lo_l = skel.find("eyelid_lo_l");
        let eyelid_lo_r = skel.find("eyelid_lo_r");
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

    /// Maps left/right FACS `AuState` onto mm-scaled bone deltas (scaled by `head_scale`),
    /// gracefully falling back across 41-bone, 29-bone, and 19-bone rigs.
    pub fn solve(&self, st: &AuState, jaw_override_deg: Option<f32>, out: &mut Vec<BoneDelta>) {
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
                        sx * (-0.0010 * au1 - 0.0048 * au4) * m,
                        (0.0076 * au1 - 0.0098 * au4 - 0.0008 * close) * m,
                        (-0.0020 * au1 + 0.0026 * au4) * m,
                    ],
                    [5.0 * au4, 0.0, sx * (5.5 * au1 + 20.0 * au4)],
                );
                push(
                    out,
                    brow_out,
                    [
                        sx * (0.0010 * au2 - 0.0016 * au4) * m,
                        (0.0068 * au2 - 0.0038 * au4 - 0.0006 * close) * m,
                        (-0.0022 * au2 + 0.0010 * au4) * m,
                    ],
                    [2.0 * au4, 0.0, sx * (-4.5 * au2 + 7.5 * au4)],
                );
                // Keep classic mid-brow bridge tracking gently along the forehead contour.
                push(
                    out,
                    brow,
                    [
                        sx * (-0.0014 * au4) * m,
                        (0.0034 * (au1 + au2) - 0.0030 * au4 - 0.0005 * close) * m,
                        (-0.0011 * (au1 + au2) + 0.0008 * au4) * m,
                    ],
                    [2.0 * au4, 0.0, sx * (2.0 * au1 - 2.0 * au2 + 6.5 * au4)],
                );
            } else {
                // 29-bone fallback: AU1 + AU2 lift, independent inner/outer Z tilt.
                push(
                    out,
                    brow,
                    [
                        sx * (-0.0014 * au1 + 0.0010 * au2 - 0.0038 * au4) * m,
                        (0.0048 * au1 + 0.0046 * au2 - 0.0072 * au4 - 0.0008 * close) * m,
                        (-0.0014 * au1 - 0.0014 * au2 + 0.0018 * au4) * m,
                    ],
                    [4.5 * au4, 0.0, sx * (6.0 * au1 - 5.0 * au2 + 16.0 * au4)],
                );
            }

            // 2. Eyelids + orbital lid-gaze coupling:
            //    - AU45 blink closes upper lid 34.5° while lifting lower lid slightly (+4.5°), with
            //      explicit +Z LBS chord-shrinkage compensation so the lid glides cleanly over the
            //      cornea (0.0 mm penetration across the entire blink sweep!).
            //    - AU5 wide-eyed surprise opens cleanly to ~11.8–13.0 mm (expressive, not bug-eyed).
            //    - AU7 tightens & elevates the LOWER eyelid without drooping the upper lid into a
            //      slit, preserving fierce eye glare, catchlight, and upper brow shadow in rage.
            let lid_gaze = st.gaze_deg[1] * 0.42;
            let lid_pitch = (34.5 * close + 11.5 * au41 + 1.5 * au7 + 3.2 * au6 - 12.5 * au5 + lid_gaze).clamp(-18.0, 38.0);
            let lid_lift = [
                0.0,
                (0.0008 * au5) * m,
                (0.00145 * close + 0.00045 * au7 + 0.00035 * au41 - 0.0004 * au5) * m,
            ];
            push(out, lid_up, lid_lift, [lid_pitch, 0.0, 0.0]);
            if has_lo_lid {
                push(
                    out,
                    lid_lo,
                    [
                        0.0,
                        (0.0028 * au6 + 0.0018 * au7 + 0.0018 * close - 0.0007 * au5) * m,
                        (0.0010 * au6 + 0.0006 * au7 + 0.0005 * close - 0.0002 * au5) * m,
                    ],
                    [-(6.5 * au6 + 5.0 * au7 + 4.5 * close) + 1.5 * au5, 0.0, 0.0],
                );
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
                    (au6_y * au6 + 0.0026 * au7 + 0.0016 * au12 + nose_fb_y) * m,
                    (0.0028 * au6 + 0.0015 * au7 + 0.0006 * au12 + nose_fb_z) * m,
                ],
                [0.0; 3],
            );

            // 4. Nose wings (41-bone AU9 scrunch, AU10 sneer lift, AU4 anger nostril flare to 42 mm).
            if has_nose {
                push(
                    out,
                    nose,
                    [
                        sx * (0.0032 * au4 + 0.0026 * au9 + 0.0024 * au10 + 0.0024 * au12) * m,
                        (0.0056 * au9 + 0.0040 * au10 + 0.0018 * au12) * m,
                        (0.0022 * au9 + 0.0016 * au10 - 0.0010 * au12) * m,
                    ],
                    [6.5 * au9, 0.0, sx * -7.5 * au9],
                );
            }

            // 5. Mouth corners (Angry Shouting Man Sheet 23 & Fix 1: wide squared shout mouth
            //    64–68 mm wide x 40–42 mm tall with corners pulled WIDE and BACK ~12 mm around the
            //    dental arch, NOT dragged straight down into a narrow vertical pear/teardrop!).
            let lip_fb_y = if has_lips { 0.0024 * au10 } else { 0.0078 * au10 - 0.0024 * au16 };
            let chin_fb_y = if has_chin { 0.0 } else { 0.0018 * au17 };
            let mx = sx
                * (0.0068 * au12 - 0.0026 * au14 - 0.0014 * au15 - 0.0060 * au18 + 0.0064 * au20
                    - 0.0036 * au22
                    - 0.0022 * au23
                    - 0.0018 * au24
                    - 0.0004 * au26
                    + 0.0018 * au27
                    - if has_chin { 0.0 } else { 0.0008 * au17 })
                * m;
            let my = (0.0074 * au12 + 0.0016 * au14 - 0.0072 * au15 - 0.0006 * au18 + 0.0004 * au20
                - 0.0005 * au23
                + 0.0004 * au24
                - 0.0026 * au26
                - 0.0060 * au27
                + lip_fb_y
                + chin_fb_y)
                * m;
            let mz = (-0.0068 * au12 - 0.0026 * au14 - 0.0012 * au15 + 0.0056 * au18 - 0.0118 * au20
                + 0.0044 * au22
                - 0.0012 * au23
                - 0.0020 * au24
                - 0.0020 * au10
                - 0.0012 * au26
                - 0.0024 * au27
                + if has_chin { 0.0 } else { 0.0014 * au17 })
                * m;
            let mrot = [
                0.0,
                sx * (-6.0 * au14 + 5.0 * au18 - 5.0 * au12 - 6.0 * au20),
                sx * (8.5 * au12 + 5.0 * au14 - 11.0 * au15 + 4.5 * au10),
            ];
            push(out, mouth, [mx, my, mz], mrot);

            // 6. Eyeballs (gaze yaw/pitch).
            push(out, eye, [0.0; 3], [st.gaze_deg[1], st.gaze_deg[0], 0.0]);
        }

        // 7. Midline 41-bone lips, chin, and tongue.
        //    Right-hand rule (+X left, +Y up, +Z front): negative X-rotation swings +Z -> +Y (lifts
        //    upper lip cleanly OFF the maxillary teeth); positive X-rotation swings +Z -> -Y (pulls
        //    lower lip cleanly DOWN off the mandibular teeth). Combined with -Z retraction this
        //    holds both vermilions flat/taut against the dental arches (0.0 mm outward puff).
        let (m9, m10, m12, m16, m17) = (
            st.mean(Au::Au9),
            st.mean(Au::Au10),
            st.mean(Au::Au12),
            st.mean(Au::Au16),
            st.mean(Au::Au17),
        );
        let (m18, m20, m22, m23, m24) = (
            st.mean(Au::Au18),
            st.mean(Au::Au20),
            st.mean(Au::Au22),
            st.mean(Au::Au23),
            st.mean(Au::Au24),
        );
        let (m25, m26, m27) = (st.mean(Au::Au25), st.mean(Au::Au26), st.mean(Au::Au27));
        if self.lip_up.is_some() {
            // Sheet 21 Panel 4 & Sheet 23: taut thinned upper lip pulled straight UP and stretched
            // horizontally across the maxillary dental arch (zero thick puffy outward beak flare,
            // clean ~11 mm upper teeth exposure, gentle early glide over incisors).
            let taut = (0.50 * m10 + 0.28 * m20 + 0.22 * m27).clamp(0.0, 1.0);
            let early_glide = m25 * (1.0 - 0.55 * m27).max(0.0);
            push_scaled(
                out,
                self.lip_up,
                [
                    0.0,
                    (0.0044 * m10 + 0.0016 * m12 + 0.0012 * m9 + 0.0014 * m25 + 0.0004 * m27 - 0.0014 * m24 - 0.0010 * m23) * m,
                    (0.0042 * m18 + 0.0046 * m22 - 0.0016 * m10 - 0.0010 * m12 - 0.0014 * m20 + 0.0010 * m27 + 0.0026 * early_glide - 0.0018 * m24 - 0.0012 * m23) * m,
                ],
                [-6.5 * m22 - 2.0 * m10 - 0.6 * m27 + 4.0 * m24, 0.0, 0.0],
                [1.0 + 0.14 * m20 + 0.04 * m27 + 0.03 * m12, 1.0 - 0.12 * m10, 1.0 - 0.16 * taut],
            );
        }
        if self.lip_lo.is_some() {
            let taut = (0.50 * m16 + 0.28 * m20 + 0.22 * m27).clamp(0.0, 1.0);
            let early_glide = m25 * (1.0 - 0.55 * m27).max(0.0);
            push_scaled(
                out,
                self.lip_lo,
                [
                    0.0,
                    (-0.0032 * m16 + 0.0026 * m17 + 0.0006 * m12 - 0.0012 * m25 - 0.0002 * m27 + 0.0016 * m24 + 0.0010 * m23) * m,
                    (0.0042 * m18 + 0.0046 * m22 + 0.0016 * m17 - 0.0016 * m16 - 0.0014 * m20 + 0.0010 * m27 + 0.0026 * early_glide - 0.0016 * m24 - 0.0010 * m23) * m,
                ],
                [2.2 * m16 + 6.5 * m22 + 0.4 * m27 - 5.0 * m17, 0.0, 0.0],
                [1.0 + 0.22 * m20 + 0.10 * m27 + 0.02 * m12, 1.0 - 0.12 * m16, 1.0 - 0.16 * taut],
            );
        }
        if self.chin.is_some() {
            push(out, self.chin, [0.0, 0.0042 * m17 * m, 0.0018 * m17 * m], [0.0; 3]);
        }
        if self.tongue.is_some() && (m26 + m27) > 0.05 {
            // Gentle counter-pitch keeping the tongue resting low behind the lower incisors so the
            // gleaming mandibular tooth row stays completely unobstructed in shouts!
            let open = (0.55 * m26 + 0.85 * m27).clamp(0.0, 1.0);
            push(
                out,
                self.tongue,
                [0.0, -0.0012 * open * m, -0.0018 * open * m],
                [-10.0 * open, 0.0, 0.0],
            );
        }

        // 8. Jaw (19/29/41-bone universal): physiological 2-phase TMJ kinematics (Fix 1 & Sheet 23).
        //    Phase 1 (0..13° hinge, ~0..20 mm inter-incisal): pure hinge rotation about the TMJ
        //    (menton arcs downward and backward).
        //    Phase 2 (13..38° demand, ~20..42 mm inter-incisal): anterior-inferior condylar glide
        //    along the articular eminence (+Z forward, -Y downward) while hinge climbs to ~26.5°,
        //    reaching 40–42 mm inter-incisal opening with realistic ~-15 mm chin posterior shift
        //    instead of collapsing the chin straight back into the throat.
        let raw_deg = jaw_override_deg
            .filter(|v| v.is_finite())
            .map(|v| v.clamp(-5.0, 45.0))
            .unwrap_or_else(|| {
                (2.6 * m25 + 16.5 * m26 + 21.5 * m27 + 2.0 * m16 - 1.2 * m24).clamp(0.0, 38.0)
            });
        let phase2 = ((raw_deg - 13.0) / 25.0).clamp(0.0, 1.0);
        let phase2_s = phase2 * phase2 * (3.0 - 2.0 * phase2);
        let jaw_hinge_deg = if raw_deg > 13.0 {
            13.0 + (raw_deg - 13.0) * 0.37
        } else {
            raw_deg
        };
        let condyle_z = 0.0255 * m * phase2_s;
        let condyle_y = -0.0088 * m * phase2_s;
        push(out, self.jaw, [0.0, condyle_y, condyle_z], [jaw_hinge_deg, 0.0, 0.0]);

        // 9. Head / Neck / Chest punctuation (never touches hips/legs/feet).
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
