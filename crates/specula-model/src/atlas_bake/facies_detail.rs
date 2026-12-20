//! High-resolution facial micro-sculpture & feathered beard-stubble shading for `atlas_bake`
//! (traced directly to Reference Sheets 02, 05, 06, 07, 08, and 12).
//!
//! Deterministic `f32` (`dmath`, Worley/fbm hashes only; zero libm, zero allocations per texel).

use super::layers::worley3;
use super::AtlasLandmark;
use crate::dmath;
use crate::math3::{self, V3};
use crate::noise::fbm3;
use crate::shape::Rgba;

fn ss(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn ab(p: V3) -> V3 {
    [p[0].abs(), p[1], p[2]]
}

/// Prepared landmark frame for fine facial normal/AO relief and feathered beard-stubble shading.
pub(super) struct FaceMicro {
    h: f32,
    eye_in: Option<V3>,
    eye_out: Option<V3>,
    eye_up: Option<V3>,
    eye_lo: Option<V3>,
    sellion: Option<V3>,
    nose_tip: Option<V3>,
    nose_ala: Option<V3>,
    subnasale: Option<V3>,
    upper_lip: Option<V3>,
    lower_lip: Option<V3>,
    stomion: Option<V3>,
    mouth_corner: Option<V3>,
    sublabiale: Option<V3>,
    menton: Option<V3>,
    gonion: Option<V3>,
    cheek: Option<V3>,
    ear_mid: Option<V3>,
    stubble: f32,
    seed: u64,
}

impl FaceMicro {
    pub(super) fn new(landmarks: &[AtlasLandmark], h: f32, stubble: f32, seed: u64) -> Self {
        let pt = |name: &str| -> Option<V3> {
            let alt = if name.contains("_l.") {
                name.replace("_l.", "_r.")
            } else if let Some(stem) = name.strip_suffix("_l") {
                format!("{stem}_r")
            } else {
                name.to_owned()
            };
            landmarks
                .iter()
                .find(|m| m.name == name)
                .or_else(|| landmarks.iter().find(|m| m.name == alt))
                .map(|m| ab(m.pos))
        };
        let ear_mid = pt("head.ear_l.top")
            .zip(pt("head.ear_l.bottom"))
            .map(|(t, b)| math3::lerp(t, b, 0.5));
        Self {
            h,
            eye_in: pt("head.eye_l.inner"),
            eye_out: pt("head.eye_l.outer"),
            eye_up: pt("head.eye_l.upper"),
            eye_lo: pt("head.eye_l.lower"),
            sellion: pt("head.face.sellion"),
            nose_tip: pt("head.nose.tip"),
            nose_ala: pt("head.nose.ala_l"),
            subnasale: pt("head.face.subnasale"),
            upper_lip: pt("head.mouth.upper_mid"),
            lower_lip: pt("head.mouth.lower_mid"),
            stomion: pt("head.mouth.stomion"),
            mouth_corner: pt("head.mouth.corner_l"),
            sublabiale: pt("head.mouth.sublabiale"),
            menton: pt("head.face.menton"),
            gonion: pt("head.jaw.gonion_l"),
            cheek: pt("head.cheek_l.apex").or_else(|| pt("head.cheek_l")),
            ear_mid,
            stubble: stubble.clamp(0.0, 1.0),
            seed,
        }
    }

    /// Evaluates high-resolution facial micro-relief `(dh_m, dao, albedo_mul)` on mirrored point `(q, n)`.
    pub(super) fn shade(&self, q: V3, p_world: V3, n: V3, fp: f32, a: &mut Rgba) -> (f32, f32) {
        let s = (self.h / 0.12).clamp(0.4, 2.5);
        let mut dh = 0.0f32;
        let mut dao = 0.0f32;

        // 1. Sheet 05: Crisp 4.5 mm supratarsal upper eyelid fold + dark lashline margin + lower tarsal line.
        if let (Some(ei), Some(eo), Some(eu), Some(el)) = (self.eye_in, self.eye_out, self.eye_up, self.eye_lo) {
            let span_x = (eo[0] - ei[0]).max(0.015 * s);
            let tx = (q[0] - ei[0]) / span_x;
            if (-0.15..=1.18).contains(&tx) && q[2] > ei[2] - 0.016 * s {
                let tc = tx.clamp(0.0, 1.0);
                let arch = 4.0 * tc * (1.0 - tc);
                let arch_p = arch.max(0.0).sqrt();
                let y_lid_up = ei[1] * (1.0 - tc) + eo[1] * tc + (eu[1] - 0.5 * (ei[1] + eo[1])) * arch_p;
                // Supratarsal upper eyelid crease 4.5 mm above upper lid margin (Sheet 05).
                let y_crease = y_lid_up + (0.0042 * s) * (0.45 + 0.55 * arch_p);
                let edge_fade = ss(-0.08, 0.12, tx) * (1.0 - ss(0.88, 1.12, tx));
                let dy_c = (q[1] - y_crease) / (0.0014 * s);
                let crease = dmath::exp(-(dy_c * dy_c)) * edge_fade;
                dh -= 0.0014 * s * crease;
                dao -= 0.34 * crease;
                a[0] *= 1.0 - 0.14 * crease;
                a[1] *= 1.0 - 0.16 * crease;
                a[2] *= 1.0 - 0.16 * crease;
                // Subtle dark upper lashline root rim (gives crisp eye definition at all distances).
                let dy_lash = (q[1] - y_lid_up) / (0.0011 * s);
                let lash = dmath::exp(-(dy_lash * dy_lash)) * edge_fade;
                a[0] *= 1.0 - 0.32 * lash;
                a[1] *= 1.0 - 0.36 * lash;
                a[2] *= 1.0 - 0.38 * lash;
                dao -= 0.28 * lash;
                // Gentle lower lid tarsal border (~3.5 mm below lower lid margin) + subtle warm
                // eyelid SSS translucency (1.8 mm thin skin zone).
                let y_lid_lo = ei[1] * (1.0 - tc) + eo[1] * tc + (el[1] - 0.5 * (ei[1] + eo[1])) * arch_p;
                let dy_lo = (q[1] - (y_lid_lo - 0.0032 * s)) / (0.0018 * s);
                let lo_fold = dmath::exp(-(dy_lo * dy_lo)) * edge_fade;
                dh -= 0.00055 * s * lo_fold;
                dao -= 0.12 * lo_fold;
                let lid_sss = dmath::exp(-(((q[1] - 0.5 * (y_lid_up + y_crease)) / (0.0055 * s)) * ((q[1] - 0.5 * (y_lid_up + y_crease)) / (0.0055 * s)))) * edge_fade;
                a[0] = (a[0] * (1.0 + 0.055 * lid_sss)).clamp(0.0, 1.0);
                a[2] = (a[2] * (1.0 - 0.035 * lid_sss)).clamp(0.0, 1.0);
                // Deepened upper orbital socket roof & medial canthus hollow AO (gives genuine
                // 3D socket recession right beneath the supraorbital brow overhang).
                let y_roof = y_crease + 0.0065 * s;
                let d_roof = (q[1] - y_roof) / (0.0068 * s);
                let roof_ao = dmath::exp(-(d_roof * d_roof)) * edge_fade;
                let med_x = (q[0] - (ei[0] - 0.002 * s)) / (0.0075 * s);
                let med_y = (q[1] - (ei[1] + 0.004 * s)) / (0.0075 * s);
                let med_hollow = dmath::exp(-(med_x * med_x + med_y * med_y));
                let sock_ao = (0.30 * roof_ao + 0.34 * med_hollow).min(0.48);
                dao -= sock_ao;
                a[0] *= 1.0 - 0.14 * sock_ao;
                a[1] *= 1.0 - 0.18 * sock_ao;
                a[2] *= 1.0 - 0.16 * sock_ao;
            }
            // Very subtle youthful AU6 outer-canthus crease priming (20yo skin stays smooth at rest).
            if q[0] >= eo[0] + 0.002 * s && q[0] <= eo[0] + 0.013 * s && (q[1] - eo[1]).abs() < 0.008 * s && q[2] > eo[2] - 0.012 * s {
                let rx = q[0] - eo[0];
                let ry = q[1] - eo[1];
                let rad_env = ss(0.002 * s, 0.005 * s, rx) * (1.0 - ss(0.009 * s, 0.013 * s, rx));
                let mut crow = 0.0f32;
                for slope in [-0.466f32, 0.0, 0.466] {
                    let d = (ry - rx * slope) / (0.0011 * s);
                    crow = crow.max(dmath::exp(-(d * d)));
                }
                let cw = crow * rad_env;
                dh -= 0.00007 * s * cw;
                dao -= 0.016 * cw;
            }
        }

        // 2. Sheet 06: Crisp 16 mm nasal bridge planes + 3.5 mm alar-columellar crease + shadowed
        //    oval nostril openings (8.5 x 12 mm) + subtle warm ear-helix subsurface translucency.
        if let (Some(sel), Some(tip), Some(ala), Some(sub)) = (self.sellion, self.nose_tip, self.nose_ala, self.subnasale) {
            if q[1] >= sub[1] - 0.006 * s && q[1] <= sel[1] + 0.005 * s && q[0] <= ala[0] * 1.45 && q[2] > ala[2] - 0.015 * s {
                let y_t = ((q[1] - tip[1]) / (sel[1] - tip[1]).max(0.02 * s)).clamp(0.0, 1.0);
                // Nasal bridge dorsum ridge (16 mm wide => 8 mm half-width).
                let dorsum_hw = (0.0080 * s) * (1.0 - 0.14 * y_t);
                let side_wall = dmath::exp(-(((q[0] - dorsum_hw) / (0.0028 * s)) * ((q[0] - dorsum_hw) / (0.0028 * s))))
                    * ss(tip[1], tip[1] + 0.008 * s, q[1])
                    * (1.0 - ss(sel[1] - 0.006 * s, sel[1], q[1]));
                dh -= 0.0006 * s * side_wall;
                dao -= 0.09 * side_wall;
                // Alar-columellar crease flanking nasal wing (`ala`).
                let da_x = (q[0] - ala[0] * 1.06) / (0.0026 * s);
                let da_y = (q[1] - (sub[1] + 0.0045 * s)) / (0.0055 * s);
                let alar = dmath::exp(-(da_x * da_x + da_y * da_y));
                dh -= 0.0014 * s * alar;
                dao -= 0.28 * alar;
                // Recessed shadowed oval nostril opening on the underside of the nose.
                let under_nose = ss(-0.15, -0.68, n[1]);
                if under_nose > 0.01 {
                    let nx_c = 0.0076 * s;
                    let nz_c = sub[2] + 0.0042 * s;
                    let dnx = (q[0] - nx_c) / (0.0038 * s);
                    let dnz = (q[2] - nz_c) / (0.0050 * s);
                    let dny = (q[1] - (sub[1] + 0.0010 * s)) / (0.0055 * s);
                    let naris = dmath::exp(-(dnx * dnx + dnz * dnz + dny * dny)) * under_nose;
                    if naris > 0.01 {
                        a[0] *= 1.0 - 0.72 * naris;
                        a[1] *= 1.0 - 0.78 * naris;
                        a[2] *= 1.0 - 0.80 * naris;
                        dh -= 0.0018 * s * naris;
                        dao -= 0.65 * naris;
                    }
                }
                // Warm nasal tip & alar rim SSS translucency (Skin Zones Sheet: 2.8 mm thin skin).
                let tip_d = math3::length(math3::sub(q, tip)) / (0.014 * s);
                let ala_d = math3::length(math3::sub(q, ala)) / (0.011 * s);
                let nose_sss = dmath::exp(-(tip_d * tip_d)).max(dmath::exp(-(ala_d * ala_d)));
                a[0] = (a[0] * (1.0 + 0.075 * nose_sss)).clamp(0.0, 1.0);
                a[1] = (a[1] * (1.0 + 0.010 * nose_sss)).clamp(0.0, 1.0);
                a[2] = (a[2] * (1.0 - 0.040 * nose_sss)).clamp(0.0, 1.0);
            }
        }
        // Auricular Reference Sheets + Skin SSS Map: warm 4.5 mm ear-helix subsurface translucency
        // + crisp conchal bowl (15 mm), scapha groove (6.5 mm), and triangular fossa micro-relief.
        if let Some(em) = self.ear_mid {
            let de = math3::length(math3::sub(q, em)) / (0.032 * s);
            if de < 1.35 {
                let ear_w = dmath::exp(-(de * de)) * ss(0.052 * s, 0.070 * s, q[0]);
                // Warm hemoglobin glow strongest on thin outer helix & lobule.
                let rim_sss = ear_w * ss(0.068 * s, 0.088 * s, q[0]);
                a[0] = (a[0] * (1.0 + 0.22 * ear_w + 0.10 * rim_sss)).clamp(0.0, 1.0);
                a[1] = (a[1] * (1.0 + 0.04 * ear_w)).clamp(0.0, 1.0);
                a[2] = (a[2] * (1.0 - 0.06 * ear_w)).clamp(0.0, 1.0);
                // Deepened conchal bowl & external auditory meatus shadow centered slightly anterior/below ear_mid.
                let dc_y = (q[1] - (em[1] - 0.003 * s)) / (0.011 * s);
                let dc_z = (q[2] - (em[2] + 0.004 * s)) / (0.008 * s);
                let concha = dmath::exp(-(dc_y * dc_y + dc_z * dc_z)) * ss(0.056 * s, 0.068 * s, q[0]) * (1.0 - ss(0.078 * s, 0.088 * s, q[0]));
                dh -= 0.0011 * s * concha;
                dao -= 0.30 * concha;
            }
        }

        // 3. Sheet 07: 11.5 mm philtrum twin ridges & hollow + 6.0 mm mentolabial sulcus.
        if let (Some(sub), Some(ul), Some(ll), Some(sublab)) = (self.subnasale, self.upper_lip, self.lower_lip, self.sublabiale) {
            if q[1] >= ul[1] - 0.001 * s && q[1] <= sub[1] + 0.002 * s && q[0] <= 0.015 * s && q[2] > sub[2] - 0.012 * s {
                let py = ss(ul[1], ul[1] + 0.003 * s, q[1]) * (1.0 - ss(sub[1] - 0.003 * s, sub[1], q[1]));
                let dimple = dmath::exp(-((q[0] / (0.0032 * s)) * (q[0] / (0.0032 * s)))) * py;
                let ridge = dmath::exp(-(((q[0] - 0.0056 * s) / (0.0020 * s)) * ((q[0] - 0.0056 * s) / (0.0020 * s)))) * py;
                dh += (0.00055 * ridge - 0.00065 * dimple) * s;
                dao -= 0.09 * dimple;
            }
            if q[1] <= ll[1] && q[1] >= sublab[1] - 0.010 * s && q[0] <= 0.028 * s && q[2] > sublab[2] - 0.015 * s {
                let mx = dmath::exp(-((q[0] / (0.016 * s)) * (q[0] / (0.016 * s))));
                let my = dmath::exp(-(((q[1] - sublab[1]) / (0.0036 * s)) * ((q[1] - sublab[1]) / (0.0036 * s))));
                let mento = mx * my;
                dh -= 0.0010 * s * mento;
                dao -= 0.16 * mento;
            }
        }

        // 4. Sheet 02: Subtle submalar buccal hollow & mandibular jawline shadow (sculpts facial planes).
        if let (Some(ch), Some(gon), Some(st)) = (self.cheek, self.gonion, self.stomion) {
            if q[1] >= gon[1] - 0.025 * s && q[1] <= ch[1] + 0.015 * s && q[2] > gon[2] - 0.025 * s {
                let y_h = st[1] + 0.44 * (ch[1] - st[1]);
                let x_h = 0.55 * ch[0] + 0.45 * gon[0];
                let bx = (q[0] - x_h) / (0.020 * s);
                let by = (q[1] - y_h) / (0.017 * s);
                let buccal = dmath::exp(-(bx * bx + by * by)) * ss(0.025 * s, 0.042 * s, q[0]);
                dh -= 0.0009 * s * buccal;
                dao -= 0.09 * buccal;
            }
        }

        // 4b. Forehead supraorbital ridge, AU4 glabellar vertical crease priming (8 mm spacing),
        //     temporal plane, feathered eyebrow-arch skin-base (20 mm glabella gap, 52 mm span),
        //     and 4.5 mm hairline / 18–22 mm temple-to-sideburn vellus root fade.
        if let (Some(sel), Some(eo), Some(eu)) = (self.sellion, self.eye_out, self.eye_up) {
            if q[1] >= sel[1] - 0.024 * s && q[1] <= sel[1] + 0.105 * s && q[2] > sel[2] - 0.085 * s {
                let fy = (q[1] - (sel[1] + 0.018 * s)) / (0.011 * s);
                let fx = (q[0] - 0.52 * eo[0]) / (0.022 * s);
                let brow_arch = dmath::exp(-(fx * fx + fy * fy));
                let glab = dmath::exp(-((q[0] / (0.007 * s)) * (q[0] / (0.007 * s)) + ((q[1] - (sel[1] + 0.014 * s)) / (0.011 * s)) * ((q[1] - (sel[1] + 0.014 * s)) / (0.011 * s))));
                // Gentle twin AU4 corrugator crease guides spaced 8 mm apart (±4 mm from midline).
                let corr_x = (q[0] - 0.0040 * s) / (0.0016 * s);
                let corr_y = (q[1] - (sel[1] + 0.015 * s)) / (0.0080 * s);
                let corr = dmath::exp(-(corr_x * corr_x + corr_y * corr_y));
                let temple = dmath::exp(-(((q[0] - (eo[0] + 0.018 * s)) / (0.016 * s)) * ((q[0] - (eo[0] + 0.018 * s)) / (0.016 * s)) + ((q[1] - (sel[1] + 0.032 * s)) / (0.022 * s)) * ((q[1] - (sel[1] + 0.032 * s)) / (0.022 * s))));
                dh += (0.00055 * brow_arch - 0.00045 * glab - 0.00014 * corr - 0.00055 * temple) * s;
                dao -= 0.07 * glab + 0.025 * corr + 0.08 * temple;

                // Soft feathered eyebrow hair-base shadow (20 mm glabella spacing, 52 mm length).
                let bx0 = 0.0100 * s;
                let bx1 = eo[0] + 0.0120 * s;
                if q[0] >= bx0 - 0.005 * s && q[0] <= bx1 + 0.005 * s && q[2] > eo[2] - 0.018 * s {
                    let bt = ((q[0] - bx0) / (bx1 - bx0).max(0.020 * s)).clamp(0.0, 1.0);
                    let arch_y = eu[1] + (0.0102 + 0.0040 * (bt * (1.0 - bt) * 4.0) - 0.0020 * bt) * s;
                    let half_h = (0.0048 * (1.0 - 0.50 * bt * bt)) * s;
                    let dy = (q[1] - arch_y) / half_h.max(0.0014 * s);
                    let ends = ss(bx0 - 0.003 * s, bx0 + 0.006 * s, q[0]) * (1.0 - ss(bx1 - 0.006 * s, bx1 + 0.004 * s, q[0]));
                    let b_shadow = dmath::exp(-(dy * dy)) * ends;
                    if b_shadow > 0.01 {
                        let b_dark = 0.30 * b_shadow;
                        a[0] *= 1.0 - b_dark * 0.90;
                        a[1] *= 1.0 - b_dark * 0.96;
                        a[2] *= 1.0 - b_dark;
                        dao -= 0.10 * b_shadow;
                    }
                }

                // Hairline & Temple Reference Sheet: soft 5–7 mm vellus baby-hair transition zone
                // right along the forehead hairline (~56 mm above sellion) & 18–22 mm temple-to-sideburn fade.
                if self.stubble > 0.001 {
                    let y_hl = sel[1] + 0.056 * s - 0.012 * s * ss(0.026 * s, 0.060 * s, q[0]);
                    let front_hl = ss(y_hl - 0.0075 * s, y_hl + 0.0045 * s, q[1]) * ss(sel[2] - 0.060 * s, sel[2] - 0.006 * s, q[2]);
                    let side_fade = ss(eo[0] + 0.010 * s, eo[0] + 0.024 * s, q[0])
                        * ss(sel[1] - 0.032 * s, sel[1] + 0.006 * s, q[1])
                        * (1.0 - ss(sel[2] - 0.028 * s, sel[2] - 0.004 * s, q[2]));
                    let hl_mask = front_hl.max(side_fade * 0.78).clamp(0.0, 1.0);
                    if hl_mask > 0.01 {
                        let cell = (0.0010 * s).max(1.6 * fp);
                        let (f1, _, _) = worley3(self.seed ^ 0x3a91, math3::scale(p_world, 1.0 / cell));
                        let strand = 0.48 + 0.52 * (1.0 - ss(0.16, 0.56, f1));
                        let k = 0.42 * self.stubble * hl_mask * strand;
                        a[0] *= 1.0 - k * 0.88;
                        a[1] *= 1.0 - k * 0.94;
                        a[2] *= 1.0 - k;
                        dao -= 0.10 * hl_mask;
                    }
                }
            }
        }

        // 5. Organic 3-zone facial skin chromatics (portrait dermatology color zones:
        //    upper bony forehead golden-ochre, vascular midface cheeks/nose warm rosy-red,
        //    lower third jaw/chin/upper-lip cool slate-olive) + fine vascular/melanin mottling.
        if let (Some(sel), Some(sub), Some(men)) = (self.sellion, self.subnasale, self.menton) {
            if q[1] >= men[1] - 0.030 * s && q[1] <= sel[1] + 0.110 * s && q[2] > sel[2] - 0.095 * s {
                let upper_w = ss(sel[1] + 0.008 * s, sel[1] + 0.032 * s, q[1]);
                let mid_w = ss(sub[1] - 0.010 * s, sub[1] + 0.012 * s, q[1])
                    * (1.0 - ss(sel[1] + 0.004 * s, sel[1] + 0.026 * s, q[1]));
                let lower_w = 1.0 - ss(sub[1] - 0.016 * s, sub[1] + 0.008 * s, q[1]);
                // Upper bony forehead: slightly yellower/paler dermis over frontal bone.
                a[0] *= 1.0 - 0.020 * upper_w;
                a[1] *= 1.0 + 0.015 * upper_w;
                a[2] *= 1.0 - 0.022 * upper_w;
                // Vascular midface (cheeks, zygoma, nose): warm capillary hemoglobin flush.
                a[0] *= 1.0 + 0.055 * mid_w;
                a[1] *= 1.0 - 0.018 * mid_w;
                a[2] *= 1.0 - 0.035 * mid_w;
                // Lower third (jaw, chin, perioral): cooler slate/olive male undertone.
                a[0] *= 1.0 - 0.075 * lower_w;
                a[1] *= 1.0 - 0.015 * lower_w;
                a[2] *= 1.0 + 0.055 * lower_w;
            }
        }
        let macro_var = fbm3(self.seed ^ 0x19a3, math3::scale(p_world, 1.0 / 0.045), 2);
        let micro_var = fbm3(self.seed ^ 0x71c5, math3::scale(p_world, 1.0 / 0.014), 2);
        let warm = 0.024 * macro_var + 0.016 * micro_var;
        a[0] = (a[0] * (1.0 + warm)).clamp(0.0, 1.0);
        a[1] = (a[1] * (1.0 + 0.35 * warm)).clamp(0.0, 1.0);
        a[2] = (a[2] * (1.0 - 0.30 * warm)).clamp(0.0, 1.0);

        // 6. Sheets 08 & 12: Feathered facial beard-stubble / follicle shadow along the exact 28° cheek line,
        //    sideburns, upper lip, soul patch, jawline, chin, and submental neckline.
        if self.stubble > 0.001 {
            if let (Some(sub), Some(st), Some(mc), Some(ll), Some(men), Some(gon)) =
                (self.subnasale, self.stomion, self.mouth_corner, self.lower_lip, self.menton, self.gonion)
            {
                let ear_y = self.ear_mid.map_or(sub[1] + 0.012 * s, |e| e[1] + 0.014 * s);
                if q[1] >= men[1] - 0.030 * s && q[1] <= ear_y + 0.018 * s && q[2] > gon[2] - 0.030 * s {
                    // 28° cheek-line upper boundary descending from sideburn (`gon[0]`) to mouth corner (`mc[0]`).
                    let t_side = ((q[0] - mc[0]) / (gon[0] - mc[0]).max(0.02 * s)).clamp(0.0, 1.0);
                    let y_cheek_line = (mc[1] + 0.004 * s) * (1.0 - t_side) + ear_y * t_side;
                    let below_cheek = 1.0 - ss(y_cheek_line - 0.016 * s, y_cheek_line + 0.014 * s, q[1]);
                    let above_neck = ss(men[1] - 0.026 * s, men[1] - 0.004 * s, q[1]);
                    let front_of_ear = ss(gon[2] - 0.024 * s, gon[2] + 0.012 * s, q[2]);
                    let lower_zone = below_cheek * above_neck * front_of_ear;

                    // Keep bare skin strictly around the vermilion lips (except soul patch center & mustache).
                    let dx_lip = q[0] / (mc[0] * 1.08).max(0.015 * s);
                    let dy_lip = (q[1] - st[1]) / (0.012 * s);
                    let mouth_clear = 1.0 - dmath::exp(-((dx_lip * dx_lip * 1.4) + (dy_lip * dy_lip * 2.2)));

                    // Upper-lip mustache zone (1.5 mm vermilion clearance, 6.0 mm philtrum dip,
                    // sweeping 38° / 14 mm past mouth corners seamlessly into the cheek beard).
                    let ul_y = self.upper_lip.map_or(st[1] + 0.0045 * s, |u| u[1]);
                    let lat_t = (q[0] / (mc[0] + 0.013 * s).max(0.020 * s)).min(1.0);
                    let corner_drop = ss(0.55, 1.0, lat_t) * 0.013 * s;
                    let phil_dip = dmath::exp(-((q[0] / (0.0034 * s)) * (q[0] / (0.0034 * s)))) * 0.0022 * s;
                    let y_up_hi = sub[1] - 0.0012 * s - phil_dip - 0.0042 * s * lat_t - 0.42 * corner_drop;
                    let y_up_lo = ul_y + 0.0010 * s - 0.0035 * s * lat_t - 1.15 * corner_drop;
                    let must_zone = ss(y_up_lo - 0.0024 * s, y_up_lo + 0.0018 * s, q[1])
                        * (1.0 - ss(y_up_hi - 0.0028 * s, y_up_hi + 0.0028 * s, q[1]))
                        * (1.0 - ss(mc[0] + 0.009 * s, mc[0] + 0.019 * s, q[0]))
                        * ss(mc[2] - 0.016 * s, mc[2] + 0.004 * s, q[2]);

                    // Soul patch right below lower lip midline (`1.2 cm` wide).
                    let soul_zone = (1.0 - ss(0.004 * s, 0.009 * s, q[0]))
                        * ss(ll[1] - 0.016 * s, ll[1] - 0.004 * s, q[1])
                        * (1.0 - ss(ll[1] - 0.003 * s, ll[1], q[1]))
                        * ss(ll[2] - 0.012 * s, ll[2], q[2]);

                    let mask = (lower_zone * mouth_clear).max(must_zone).max(soul_zone).clamp(0.0, 1.0);
                    if mask > 0.005 {
                        // Fine follicle stipple (0.9 mm Worley cells, anti-aliased against texel footprint).
                        let cell = (0.00095 * s).max(1.6 * fp);
                        let (f1, _, _) = worley3(self.seed ^ 0x5b1d, math3::scale(p_world, 1.0 / cell));
                        let dot = 1.0 - ss(0.18, 0.56, f1);
                        let cover = self.stubble * mask * (0.48 + 0.52 * dot);
                        // Realistic dark-brown/cool-slate follicle shadow tint (never harsh black).
                        let dark_r = 1.0 - 0.52 * cover;
                        let dark_g = 1.0 - 0.58 * cover;
                        let dark_b = 1.0 - 0.62 * cover;
                        a[0] *= dark_r;
                        a[1] *= dark_g;
                        a[2] *= dark_b;
                        dh += 0.00018 * s * cover * dot * (0.5 + 0.5 * n[2].abs());
                        dao -= 0.14 * cover;
                    }
                }
            }
        }

        (dh, dao)
    }
}
