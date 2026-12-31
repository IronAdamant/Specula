//! The anatomical layers of `atlas_bake`: what one texel of skin, eye or coat looks like.
//!
//! Every rule reads the texel's 3D point relative to named landmarks (mirrored to `|x|`, so a
//! `_l` landmark serves both sides) with Gaussian falloffs `exp(-d²/r²)`, so the look follows
//! the body through every morph and scale. A missing landmark removes only its own rule.
//! Radii default to fractions of the head scale `H` (glabella → menton, else 0.12 m).
//! Micro relief (pores, lines, fibres, scales) is faded out where its feature would be smaller
//! than about two texels (`fp`, metres per texel), so nothing aliases into noise.

use super::facies_detail::FaceMicro;
use super::{AtlasConfig, CoatKind, Shaded, SkinLook, Texel};
use crate::dmath;
use crate::math3::{self, V3};
use crate::noise::{fbm3, hash3, value3};
use crate::shape::Rgba;

const TAU: f32 = std::f32::consts::TAU;

fn ss(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn gauss(q: V3, p: V3, r: f32) -> f32 {
    let d = math3::sub(q, p);
    let k = math3::dot(d, d) / (r * r);
    if k > 9.0 { 0.0 } else { dmath::exp(-k) }
}

fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    [0, 1, 2, 3].map(|i| a[i] + (b[i] - a[i]) * t)
}

fn unit(h: u32) -> f32 {
    (h >> 8) as f32 * (1.0 / 16_777_216.0)
}

fn ab(p: V3) -> V3 {
    [p[0].abs(), p[1], p[2]]
}

/// Cellular noise: distances to the nearest and second-nearest jittered cell point (cell units)
/// and the nearest cell's hash.
pub(super) fn worley3(seed: u64, p: V3) -> (f32, f32, u32) {
    let b = p.map(dmath::floor);
    let (mut f1, mut f2, mut id) = (f32::MAX, f32::MAX, 0u32);
    for dz in -1..=1 {
        for dy in -1..=1 {
            for dx in -1..=1 {
                let c = [b[0] as i32 + dx, b[1] as i32 + dy, b[2] as i32 + dz];
                let h = hash3(seed, c[0], c[1], c[2]);
                let j = [(h & 1023) as f32, ((h >> 10) & 1023) as f32, ((h >> 20) & 1023) as f32].map(|v| v * (1.0 / 1024.0));
                let d = math3::length([c[0] as f32 + j[0] - p[0], c[1] as f32 + j[1] - p[1], c[2] as f32 + j[2] - p[2]]);
                if d < f1 {
                    (f2, f1, id) = (f1, d, hash3(seed ^ 0xa5a5, c[0], c[1], c[2]));
                } else if d < f2 {
                    f2 = d;
                }
            }
        }
    }
    (f1, f2, id)
}

struct Mouth {
    st: V3,
    w: f32,
    hu: f32,
    hl: f32,
    y_corner: f32,
    z_corner: f32,
}

/// Exact 3D dorsal hand frame reconstructed in `+X` (mirrored left-hand) coordinates from
/// `bone.hand_l`, `bone.index_1_l`, `bone.middle_1_l`, and `bone.pinky_1_l` so dorsal extensor
/// digitorum tendons, inter-metacarpal shadows, and MCP knuckle flush align 1:1 on both L and R
/// hands without ever touching volar palm shading.
struct HandDorsalFrame {
    wrist: V3,
    p1: V3,
    ax: V3,
    rad: V3,
    dorsal: V3,
    palm_len: f32,
    palm_w: f32,
}

impl HandDorsalFrame {
    fn new(wrist: V3, i1: V3, m1: V3, p1: V3) -> Option<Self> {
        let ax_raw = math3::sub(m1, wrist);
        let palm_len = math3::length(ax_raw);
        if palm_len < 0.025 {
            return None;
        }
        let ax = math3::scale(ax_raw, 1.0 / palm_len);
        let rad_raw = math3::sub(i1, p1);
        let palm_w = math3::length(rad_raw);
        if palm_w < 0.020 {
            return None;
        }
        let rad_orth = math3::sub(rad_raw, math3::scale(ax, math3::dot(rad_raw, ax)));
        let rad_l = math3::length(rad_orth);
        if rad_l < 1e-5 {
            return None;
        }
        let rad = math3::scale(rad_orth, 1.0 / rad_l);
        // In `+X` left-hand coordinates: `palmar = normalize(cross(ax, rad))`, `dorsal = -palmar`.
        let palmar = math3::normalize(math3::cross(ax, rad));
        let dorsal = math3::scale(palmar, -1.0);
        Some(HandDorsalFrame {
            wrist,
            p1,
            ax,
            rad,
            dorsal,
            palm_len: palm_len.max(0.045),
            palm_w: palm_w.max(0.040),
        })
    }
}

/// Torso and limb bone landmarks (already mirrored to `|x| >= 0`) driving sex-aware anatomical
/// muscle relief, crevice AO, and surface-matched nipple/areola placement on `homo_body` bakes.
struct BodyAnatomy {
    hips: V3,
    spine: V3,
    chest: V3,
    neck: V3,
    shoulder: V3,
    upperarm: Option<V3>,
    thigh: Option<V3>,
    shin: Option<V3>,
    foot: Option<V3>,
    scale: f32,
    is_female: bool,
    /// Lower pectoralis major border (male) or inframammary crease (female) height at `nipple_x` (m).
    pec_lo_y: f32,
    /// Upper pectoralis / infraclavicular border height at `nipple_x` (m).
    pec_hi_y: f32,
    /// Surface-matched nipple/areola lateral coordinate `|x|` (m).
    nipple_x: f32,
    /// Surface-matched nipple/areola vertical coordinate `y` (m).
    nipple_y: f32,
}

impl BodyAnatomy {
    /// Clavicle centerline height `y(x)` in world metres, matching `caelatura/muscle.rs`.
    fn clavicle_y(&self, x: f32) -> f32 {
        let s = self.scale;
        let torso_h = (self.neck[1] - self.hips[1]).max(0.25);
        let sh_x = self.shoulder[0].max(0.14 * s);
        let clav_t = ((x - 0.018 * s) / (sh_x * 0.88 - 0.018 * s).max(0.05 * s)).clamp(0.0, 1.0);
        let y0 = self.neck[1] - 0.040 * torso_h;
        let y1 = self.shoulder[1] + 0.018 * s;
        y0 + clav_t * (y1 - y0)
    }

    /// Curved male lower pectoralis major border `y(x)` in world metres, synchronized 1:1 with
    /// `caelatura/muscle.rs` so the lower pectoral crease rounds smoothly laterally into the
    /// anterior axillary fold (never a flat box shelf).
    fn male_pec_lo_y(&self, x: f32) -> f32 {
        let s = self.scale;
        let sh_x = self.shoulder[0].max(0.14 * s);
        let px = (x / sh_x).clamp(0.0, 1.35);
        let sternal_arch = 1.0 - ss(0.04, 0.36, px);
        let axilla_t = ss(0.46, 0.96, px);
        let axilla_sweep = axilla_t * (0.35 + 0.65 * axilla_t);
        self.chest[1] - 0.045 * s
            + 0.028 * s * sternal_arch * sternal_arch
            + 0.068 * s * axilla_sweep
    }

    fn new(torso: [V3; 5], limbs: [Option<V3>; 4], is_female: bool) -> Self {
        let [hips, spine, chest, neck, shoulder] = torso;
        let [upperarm, thigh, shin, foot] = limbs;
        let torso_h = (neck[1] - hips[1]).max(0.25);
        // `neck[1] - hips[1]` is ~0.58 m on a 1.75 m male and ~0.54 m on a 1.63 m female, so
        // dividing by 0.57 matches `forma.rs`'s `s_h = stature / 1.70` and `muscle.rs`'s `s`.
        let scale = (torso_h / 0.57).clamp(0.45, 1.8);
        let mut ba = BodyAnatomy {
            hips,
            spine,
            chest,
            neck,
            shoulder,
            upperarm,
            thigh,
            shin,
            foot,
            scale,
            is_female,
            pec_lo_y: chest[1] - 0.045 * scale,
            pec_hi_y: neck[1] - 0.04 * scale,
            nipple_x: 0.10 * scale,
            nipple_y: chest[1],
        };
        let sh_x = shoulder[0].max(0.14 * scale);
        if is_female {
            // Match `forma.rs` female bust apex (`c=2` at ~50% of shoulder half-breadth, hanging
            // ~16 mm below ANSUR II `chest_height` after `0.85 * bust_amp` drape + CC subdiv 1)
            // and inframammary crease `y_imf` (~65 mm below `chest_height`).
            ba.nipple_x = (0.095 * scale).clamp(sh_x * 0.46, sh_x * 0.56);
            let span_wc = (chest[1] - spine[1]).max(0.088 * scale);
            ba.pec_lo_y = (chest[1] - 0.065 * scale).clamp(spine[1] + 0.48 * span_wc, chest[1] - 0.028 * scale);
            ba.pec_hi_y = (ba.clavicle_y(ba.nipple_x) - 0.012 * scale).max(chest[1] + 0.06 * scale);
            ba.nipple_y = chest[1] - 0.016 * scale;
        } else {
            // Male 4th intercostal space: nipple sits at ~27.5% of pectoral height ABOVE the
            // lower pectoral crease `pec_lo_y`, squarely on the inferior-lateral slope of the
            // pectoralis major (~21 cm inter-nipple distance on typical male, NEVER below pec!).
            ba.nipple_x = (0.104 * scale).clamp(sh_x * 0.48, sh_x * 0.56);
            ba.pec_lo_y = ba.male_pec_lo_y(ba.nipple_x);
            ba.pec_hi_y = (ba.clavicle_y(ba.nipple_x) - 0.012 * scale).max(ba.pec_lo_y + 0.12 * scale);
            let pec_h = (ba.pec_hi_y - ba.pec_lo_y).max(0.12 * scale);
            ba.nipple_y = ba.pec_lo_y + 0.275 * pec_h;
        }
        ba
    }

    /// Returns `(height_delta_m, ao_delta)` for a mirrored surface texel `(q, n)`.
    /// Height is in metres (converted to tangent-space normal slope by `height_normal`),
    /// and `ao_delta` is a gentle negative crevice term for anatomical sulci.
    fn relief(&self, q: V3, n: V3) -> (f32, f32) {
        let s = self.scale;
        let torso_h = (self.neck[1] - self.hips[1]).max(0.25);
        let front = ss(0.10, 0.55, n[2]);
        let back = ss(0.10, 0.55, -n[2]);
        let sh_x = self.shoulder[0].max(0.14 * s);
        let mut h = 0.0f32;
        let mut ao = 0.0f32;

        // 1. Torso anterior (sex-aware: sculpted male pectorals/abs vs smooth female bust/abdomen).
        if front > 0.0 && q[1] >= self.hips[1] - 0.14 * torso_h && q[1] <= self.neck[1] + 0.08 * torso_h && q[0] <= sh_x * 1.45 {
            let y_u = (q[1] - self.hips[1]) / torso_h;
            let waist_u = ((self.spine[1] - self.hips[1]) / torso_h).clamp(0.18, 0.42);
            // Clavicle ridge sloping gently outward from suprasternal notch toward acromion.
            let clav_y_m = self.clavicle_y(q[0]);
            let clav_g = dmath::exp(-((q[1] - clav_y_m) / (0.017 * s)) * ((q[1] - clav_y_m) / (0.017 * s)))
                * ss(0.012 * s, 0.035 * s, q[0])
                * (1.0 - ss(sh_x * 0.90, sh_x * 1.12, q[0]));
            let clav_k = if self.is_female { 0.72 } else { 1.0 };
            h += 0.0020 * s * clav_k * clav_g * front;
            // Suprasternal hollow + infraclavicular fossa.
            let notch_y = self.neck[1] - 0.048 * torso_h;
            let notch = dmath::exp(-((q[0] / (0.022 * s)) * (q[0] / (0.022 * s)) + ((q[1] - notch_y) / (0.020 * s)) * ((q[1] - notch_y) / (0.020 * s))));
            h -= 0.0022 * s * clav_k * notch * front;
            ao -= 0.09 * clav_k * notch * front;

            if self.is_female {
                // Female torso: suppress male pectoral shelf, hard sternal cleft, and hard male
                // 6-pack shading; apply only a soft, subtle inframammary crease AO tucked under
                // the lower breast pole where the surface normal turns slightly downward.
                let under_bust = ss(0.20, -0.25, n[1]);
                let imf_x = ss(0.022 * s, 0.052 * s, q[0]) * (1.0 - ss(sh_x * 0.62, sh_x * 0.84, q[0]));
                let imf_g = dmath::exp(-((q[1] - self.pec_lo_y) / (0.016 * s)) * ((q[1] - self.pec_lo_y) / (0.016 * s))) * imf_x;
                h -= 0.00045 * s * imf_g * (0.45 + 0.55 * under_bust) * front;
                ao -= 0.032 * imf_g * (0.45 + 0.55 * under_bust) * front;
            } else {
                // Male pectoralis major micro-detail synchronized 1:1 with `caelatura/muscle.rs`
                // in world metres: curved inferomedial arch + smooth lateral rounding toward the
                // anterior axillary fold (zero flat box shelf or square outer corner).
                let px_u = (q[0] / sh_x).clamp(0.0, 1.35);
                let pec_lo_m = self.male_pec_lo_y(q[0]);
                let pec_hi_m = (clav_y_m - 0.012 * s).max(pec_lo_m + 0.06 * s);
                let pec_h_m = (pec_hi_m - pec_lo_m).max(0.06 * s);
                let pec_v = (q[1] - pec_lo_m) / pec_h_m;
                let pec_u = ss(0.05, 0.25, px_u) * (1.0 - ss(0.66, 1.02, px_u));
                let lat_round = 0.14 * ss(0.56, 0.94, px_u);
                let pec_band = ss(-0.18 + lat_round, 0.36 + lat_round, pec_v) * (1.0 - ss(0.62, 1.14, pec_v));
                h += 0.0014 * s * pec_u * pec_band * front;
                let sulcus_u = ss(0.18, 0.36, px_u) * (1.0 - ss(0.60, 0.82, px_u));
                let pec_sulcus = dmath::exp(-((q[1] - pec_lo_m) / (0.016 * s)) * ((q[1] - pec_lo_m) / (0.016 * s))) * sulcus_u;
                h -= 0.0009 * s * pec_sulcus * front;
                ao -= 0.038 * pec_sulcus * front;
                // Subtle oblique deltopectoral groove separating anterior deltoid from pectoralis major.
                let dp_x = sh_x * (0.76 + 0.14 * pec_v.clamp(0.0, 1.0));
                let dp_g = dmath::exp(-(((q[0] - dp_x) / (0.020 * s)) * ((q[0] - dp_x) / (0.020 * s))))
                    * ss(pec_lo_m, pec_lo_m + 0.042 * s, q[1])
                    * (1.0 - ss(clav_y_m - 0.025 * s, clav_y_m + 0.015 * s, q[1]));
                h -= 0.0009 * s * dp_g * front;
                ao -= 0.035 * dp_g * front;

                // Central sternum & linea alba furrow (gentle fine detail).
                let mid_x = dmath::exp(-((q[0] / (0.015 * s)) * (q[0] / (0.015 * s))));
                let mid_y = ss(0.06, 0.16, y_u) * (1.0 - ss(0.82, 0.90, y_u));
                h -= 0.0010 * s * mid_x * mid_y * front;
                ao -= 0.038 * mid_x * mid_y * front;

                // Subtle rectus abdominis fine micro-relief synchronized with 3D `caelatura` pads.
                let pec_lo_u = ((pec_lo_m - self.hips[1]) / torso_h).clamp(0.42, 0.72);
                let ab_w = (0.060 * s).min(sh_x * 0.36);
                let ab_x = ss(0.010 * s, 0.024 * s, q[0]) * (1.0 - ss(ab_w * 0.85, ab_w * 1.18, q[0]));
                let ab_band = ss(0.08, 0.16, y_u) * (1.0 - ss(pec_lo_u - 0.04, pec_lo_u + 0.02, y_u));
                if ab_band > 0.0 {
                    let mut ab_pad = 0.0f32;
                    for cy in [pec_lo_u - 0.09, waist_u + 0.05, waist_u - 0.08] {
                        let dy = (y_u - cy) / 0.052;
                        ab_pad = ab_pad.max(dmath::exp(-(dy * dy)));
                    }
                    h += 0.0009 * s * ab_x * ab_pad * ab_band * front;
                    for gy in [0.5 * (pec_lo_u - 0.09 + waist_u + 0.05), waist_u - 0.015] {
                        let dy = (y_u - gy) / 0.018;
                        let g = dmath::exp(-(dy * dy)) * ab_x;
                        h -= 0.0006 * s * g * front;
                        ao -= 0.022 * g * front;
                    }
                    let semi = dmath::exp(-(((q[0] - ab_w * 1.05) / (0.016 * s)) * ((q[0] - ab_w * 1.05) / (0.016 * s)))) * ab_band;
                    h -= 0.0008 * s * semi * front;
                    ao -= 0.030 * semi * front;
                }
                // Inguinal / Apollo's belt diagonal crease descending from iliac crest toward pubis.
                let ing_y = 0.02 + 0.17 * ((q[0] - 0.025 * s) / (sh_x * 0.65)).clamp(0.0, 1.0);
                let ing_g = dmath::exp(-(((y_u - ing_y) / 0.028) * ((y_u - ing_y) / 0.028)))
                    * ss(0.022 * s, 0.048 * s, q[0])
                    * (1.0 - ss(sh_x * 0.72, sh_x * 0.92, q[0]));
                h -= 0.0009 * s * ing_g * front;
                ao -= 0.035 * ing_g * front;
            }
        }

        // 2. Torso posterior (softer feminine contour on female, organic athletic detail on male —
        //    shallow dorsal furrow fading cleanly below C7 so zero black pit forms under overhead noon,
        //    and broad scapular transition with zero horizontal mid-scapula crease!).
        let limb_k = if self.is_female { 0.55 } else { 1.0 };
        if back > 0.0 && q[1] >= self.hips[1] - 0.12 * torso_h && q[1] <= self.neck[1] + 0.06 * torso_h && q[0] <= sh_x * 1.35 {
            let y_u = (q[1] - self.hips[1]) / torso_h;
            let spine_g = dmath::exp(-((q[0] / (0.022 * s)) * (q[0] / (0.022 * s))))
                * ss(0.06, 0.18, y_u)
                * (1.0 - ss(0.76, 0.87, y_u));
            h -= 0.0014 * s * limb_k * spine_g * back;
            ao -= 0.045 * limb_k * spine_g * back;
            // Erector spinae twin columns flanking the spinal furrow.
            let erector = dmath::exp(-(((q[0] - 0.038 * s) / (0.028 * s)) * ((q[0] - 0.038 * s) / (0.028 * s))))
                * ss(0.08, 0.22, y_u)
                * (1.0 - ss(0.72, 0.85, y_u));
            h += 0.0013 * s * limb_k * erector * back;
            // Broad soft scapular pad with gentle continuous lower blend (zero horizontal shelf).
            let scap_x = sh_x * 0.56;
            let scap = dmath::exp(-(((q[0] - scap_x) / (0.058 * s)) * ((q[0] - scap_x) / (0.058 * s)) + ((y_u - 0.74) / 0.15) * ((y_u - 0.74) / 0.15)));
            h += 0.0011 * s * limb_k * scap * back;
            let scap_lo = dmath::exp(-(((q[0] - scap_x) / (0.055 * s)) * ((q[0] - scap_x) / (0.055 * s)) + ((y_u - 0.61) / 0.075) * ((y_u - 0.61) / 0.075)));
            h -= 0.00025 * s * limb_k * scap_lo * back;
            ao -= 0.008 * limb_k * scap_lo * back;
        }

        // 3. Legs (Sheets 04 & 05: quadriceps sweep, patella, gastrocnemius twin calf heads, Achilles hollows).
        if let (Some(th), Some(sh)) = (self.thigh, self.shin) {
            let thigh_len = (th[1] - sh[1]).max(0.20);
            if q[1] >= sh[1] - 0.05 * s && q[1] <= th[1] + 0.03 * s {
                let u = ((th[1] - q[1]) / thigh_len).clamp(0.0, 1.0);
                let lx = q[0] - (th[0] * (1.0 - u) + sh[0] * u);
                let quad_g = dmath::exp(-((lx / (0.032 * s)) * (lx / (0.032 * s)))) * ss(0.18, 0.35, u) * (1.0 - ss(0.76, 0.90, u));
                h += 0.0020 * s * limb_k * quad_g * front;
                let iliotib = dmath::exp(-(((lx - 0.046 * s) / (0.018 * s)) * ((lx - 0.046 * s) / (0.018 * s)))) * ss(0.20, 0.35, u) * (1.0 - ss(0.80, 0.92, u));
                h -= 0.0016 * s * limb_k * iliotib * (1.0 - back);
                ao -= 0.06 * limb_k * iliotib * (1.0 - back);
                let pat = dmath::exp(-((lx / (0.024 * s)) * (lx / (0.024 * s)) + ((q[1] - sh[1]) / (0.028 * s)) * ((q[1] - sh[1]) / (0.028 * s))));
                h += 0.0020 * s * limb_k * pat * front;
            }
            if let Some(ft) = self.foot {
                let shin_len = (sh[1] - ft[1]).max(0.20);
                if q[1] >= ft[1] && q[1] <= sh[1] {
                    let u = ((sh[1] - q[1]) / shin_len).clamp(0.0, 1.0);
                    let lx = q[0] - (sh[0] * (1.0 - u) + ft[0] * u);
                    let tib = dmath::exp(-(((lx + 0.008 * s) / (0.014 * s)) * ((lx + 0.008 * s) / (0.014 * s)))) * ss(0.10, 0.25, u) * (1.0 - ss(0.82, 0.95, u));
                    h += 0.0016 * s * limb_k * tib * front;
                    let gastro_cleft = dmath::exp(-((lx / (0.011 * s)) * (lx / (0.011 * s)))) * ss(0.18, 0.30, u) * (1.0 - ss(0.48, 0.60, u));
                    h -= 0.0018 * s * limb_k * gastro_cleft * back;
                    ao -= 0.075 * limb_k * gastro_cleft * back;
                    let ach_hollow = dmath::exp(-(((lx.abs() - 0.018 * s) / (0.010 * s)) * ((lx.abs() - 0.018 * s) / (0.010 * s)))) * ss(0.58, 0.72, u) * (1.0 - ss(0.90, 0.98, u));
                    h -= 0.0020 * s * limb_k * ach_hollow * back;
                    ao -= 0.08 * limb_k * ach_hollow * back;
                }
            }
        }

        // 4. Deltoid cap & upper-arm bicep/tricep separation.
        if let Some(ua) = self.upperarm {
            let d_del = math3::length(math3::sub(q, [ua[0] + 0.025 * s, ua[1] - 0.055 * s, ua[2]]));
            let del_groove = dmath::exp(-(((d_del - 0.068 * s) / (0.016 * s)) * ((d_del - 0.068 * s) / (0.016 * s)))) * ss(ua[0] - 0.02 * s, ua[0] + 0.02 * s, q[0]);
            h -= 0.0016 * s * limb_k * del_groove;
            ao -= 0.065 * limb_k * del_groove;
        }

        (h, ao)
    }
}

/// Landmark-driven human skin rules, prepared once per bake.
pub(super) struct Skin {
    flush: Vec<(V3, f32, f32)>,
    cavity: Vec<(V3, f32, f32, bool)>,
    finger_webs: Vec<(V3, f32)>,
    hand_anchor: Option<V3>,
    hand_dorsal: Option<HandDorsalFrame>,
    hand_joints: Vec<V3>,
    foot_anchor: Option<V3>,
    toe_joints: Vec<V3>,
    tzone: Vec<(V3, f32)>,
    face: Vec<(V3, f32)>,
    freckle_zone: Vec<(V3, f32)>,
    cool: Vec<(V3, f32)>,
    under_eye: Vec<(V3, f32)>,
    caruncle: Vec<(V3, f32)>,
    nasolabial: Option<(V3, V3, f32)>,
    cheek_hollow: Option<(V3, f32)>,
    mouth: Option<Mouth>,
    body: Option<BodyAnatomy>,
    face_micro: FaceMicro,
    skin_base: Rgba,
    lip: Rgba,
    melanin: f32,
    anime: bool,
    freckles: f32,
    blush: f32,
    pore_scale: f32,
    seed: u64,
}

impl Skin {
    pub(super) fn new(look: &SkinLook, cfg: &AtlasConfig) -> Skin {
        let find = |name: &str| -> Option<(V3, f32)> {
            let alt = if name.contains("_l.") {
                name.replace("_l.", "_r.")
            } else if let Some(stem) = name.strip_suffix("_l") {
                format!("{stem}_r")
            } else {
                name.to_owned()
            };
            let hit = look.landmarks.iter().find(|m| m.name == name).or_else(|| look.landmarks.iter().find(|m| m.name == alt));
            hit.map(|m| (ab(m.pos), m.radius_m))
        };
        let pt = |name: &str| find(name).map(|f| f.0);
        let dist = |a: Option<V3>, b: Option<V3>| a.zip(b).map(|(a, b)| math3::length(math3::sub(a, b)));
        let h = dist(pt("head.face.glabella"), pt("head.face.menton")).or(dist(pt("head.face.sellion"), pt("head.chin.pogonion"))).unwrap_or(0.12).clamp(0.03, 0.5);
        // A landmark with its own radius keeps it; otherwise `frac · H`.
        let at = |name: &str, frac: f32| find(name).map(|(p, r)| (p, if r > 0.0 { r } else { frac * h }));
        let off = |name: &str, d: V3, frac: f32| at(name, frac).map(|(p, r)| (math3::add(p, math3::scale(d, h)), r));
        let ear_pts: Vec<V3> = ["front", "back", "top", "bottom", "rim"].iter().filter_map(|k| pt(&format!("head.ear_l.{k}"))).collect();
        let ear_half = dist(pt("head.ear_l.top"), pt("head.ear_l.bottom")).map_or(0.25 * h, |d| 0.5 * d);
        let ear = (!ear_pts.is_empty()).then(|| math3::scale(ear_pts.iter().fold([0.0; 3], |a, &p| math3::add(a, p)), 1.0 / ear_pts.len() as f32));
        let mut flush: Vec<(V3, f32, f32)> = Vec::new();
        flush.extend(at("head.cheek_l.apex", 0.28).or_else(|| at("head.cheek_l", 0.28)).map(|(p, r)| (p, r, 1.0)));
        for (name, frac, k) in [("head.nose.tip", 0.12, 0.8), ("head.face.sellion", 0.10, 0.4), ("head.chin.pogonion", 0.15, 0.45)] {
            flush.extend(at(name, frac).map(|(p, r)| (p, r, k)));
        }
        flush.extend(ear.map(|p| (p, 1.2 * ear_half, 0.7)));
        // Mirror-folded landmarks: keep only one side (`_l` or non-`_r`) so bilateral `_l` + `_r`
        // joints never double-stack after `ab(m.pos)` mirroring.
        let is_primary_side = |name: &str| !name.ends_with("_r") && !name.contains("_r.");
        for m in look.landmarks.iter().filter(|m| {
            is_primary_side(&m.name)
                && ["knuckle", "elbow", "knee", "_1_l"].iter().any(|k| m.name.contains(k))
        }) {
            flush.push((ab(m.pos), if m.radius_m > 0.0 { m.radius_m } else { 0.025 }, 0.5));
        }
        let mut cavity: Vec<(V3, f32, f32, bool)> = Vec::new();
        let mut cav = |c: Option<(V3, f32)>, depth: f32, under: bool| cavity.extend(c.map(|(p, r)| (p, r, depth, under)));
        // Floating radial eye AO blobs removed (real 3D supratarsal/pretarsal eyelids + arc-aligned
        // crevice normal/AO in `facies_detail.rs` provide physically grounded orbital shading).
        let s_head = (h / 0.12).clamp(0.4, 2.5);
        // Subtle inner-nostril AO complement (underside naris darkening lives in `facies_detail.rs`,
        // so keep this tight and light to avoid stacking a nostril-to-mustache shading stripe).
        let nostril = pt("head.nose.ala_l")
            .zip(pt("head.face.subnasale"))
            .map(|(a, s)| ([a[0] * 0.48, s[1] + 0.001 * s_head, 0.5 * (a[2] + s[2])], 0.036 * h));
        cav(nostril, 0.24, true);
        cav(ear.map(|p| (math3::add(p, [0.0, -0.003 * s_head, 0.004 * s_head]), 0.26 * ear_half)), 0.48, false);
        cav(off("head.face.menton", [0.0, -0.06, -0.15], 0.25), 0.38, true);
        cav(at("head.mouth.corner_l", 0.036), 0.12, false);
        let mut finger_webs: Vec<(V3, f32)> = Vec::new();
        for m in look.landmarks.iter().filter(|m| {
            is_primary_side(&m.name)
                && ["index_1_", "middle_1_", "ring_1_", "pinky_1_"].iter().any(|k| m.name.contains(k))
        }) {
            let p = ab(m.pos);
            let r = if m.radius_m > 0.0 { m.radius_m } else { 0.012 };
            cav(Some((p, r * 0.85)), 0.15, true);
            finger_webs.push((p, r));
        }
        let hand_anchor = pt("bone.hand_l");
        let hand_dorsal = pt("bone.hand_l")
            .or_else(|| pt("bone.wrist_l"))
            .and_then(|w| {
                let i1 = pt("bone.index_1_l")?;
                let m1 = pt("bone.middle_1_l")?;
                let p1 = pt("bone.pinky_1_l").or_else(|| pt("bone.little_1_l"))?;
                HandDorsalFrame::new(w, i1, m1, p1)
            });
        let hand_joints: Vec<V3> = look
            .landmarks
            .iter()
            .filter(|m| {
                is_primary_side(&m.name)
                    && ["thumb_", "index_", "middle_", "ring_", "pinky_", "hand_l"]
                        .iter()
                        .any(|k| m.name.contains(k))
            })
            .map(|m| ab(m.pos))
            .collect();
        let foot_anchor = pt("bone.foot_l").or_else(|| pt("bone.toe_l"));
        let toe_joints: Vec<V3> = look
            .landmarks
            .iter()
            .filter(|m| is_primary_side(&m.name) && (m.name.contains("toe") || m.name.contains("foot_l")))
            .map(|m| ab(m.pos))
            .collect();
        let tzone = [
            ("head.face.glabella", 0.20),
            ("head.face.sellion", 0.15),
            ("head.nose.tip", 0.19),
            ("head.chin.pogonion", 0.17),
        ]
        .iter()
        .filter_map(|&(n, f)| at(n, f))
        .chain(off("head.face.glabella", [0.0, 0.44, -0.04], 0.38))
        .collect();
        let face = [("head.nose.tip", 0.9), ("head.face.glabella", 0.8), ("head.chin.pogonion", 0.7)].iter().filter_map(|&(n, f)| at(n, f)).collect();
        let freckle_zone = at("head.cheek_l.apex", 0.4).or_else(|| at("head.cheek_l", 0.4)).into_iter().chain([("head.nose.tip", 0.3), ("head.face.sellion", 0.2)].iter().filter_map(|&(n, f)| at(n, f))).collect();
        let mouth = pt("head.mouth.stomion").map(|st| {
            let corner = pt("head.mouth.corner_l");
            Mouth {
                st,
                w: corner.map_or(0.2 * h, |c| (c[0] - st[0]).abs()).max(0.004),
                hu: pt("head.mouth.upper_mid").map_or(0.07 * h, |u| u[1] - st[1]).max(0.002),
                hl: pt("head.mouth.lower_mid").map_or(0.08 * h, |l| st[1] - l[1]).max(0.002),
                y_corner: corner.map_or(st[1], |c| c[1]),
                z_corner: corner.map_or(st[2] - 0.09 * h, |c| c[2]),
            }
        });
        let body = pt("bone.hips")
            .zip(pt("bone.spine"))
            .zip(pt("bone.chest"))
            .zip(pt("bone.neck"))
            .map(|(((hips, spine), chest), neck)| {
                let upperarm = pt("bone.upperarm_l");
                // `homo_body`'s shoulder joint is `bone.upperarm_l` (`bone.shoulder_l` is checked
                // first for custom rigs, then `bone.upperarm_l`, avoiding the old narrow 0.16 m fallback).
                let shoulder = pt("bone.shoulder_l")
                    .or(upperarm)
                    .unwrap_or([0.19, chest[1] + 0.13, chest[2]]);
                let thigh = pt("bone.thigh_l");
                // Infer anatomical sex deterministically from emitted landmarks:
                // 1) Explicit tag if present (`body.sex_female` / `body.sex_male`).
                // 2) Exact Robbins Table A `gonion_depth_ratio` carried by `HeadLandmarks`
                //    (male = 0.0945, female = 0.1079 across all statures/weights/builds).
                // 3) Fallback to ANSUR II biacromial/hip_spacing skeletal ratio when head landmarks
                //    are absent (male ~2.47, female ~2.10).
                let is_female = if pt("body.sex_female").is_some() {
                    true
                } else if pt("body.sex_male").is_some() {
                    false
                } else if let (Some(gon), Some(trag), Some(ment)) = (
                    pt("head.jaw.gonion_l"),
                    pt("head.face.tragion_l"),
                    pt("head.face.menton"),
                ) {
                    let dz_m = ment[2] - trag[2];
                    if dz_m.abs() > 0.02 {
                        ((gon[2] - trag[2]) / dz_m) > 0.101
                    } else {
                        thigh.is_some_and(|th| th[0] > 0.02 && (shoulder[0] / th[0]) < 2.25)
                    }
                } else {
                    thigh.is_some_and(|th| th[0] > 0.02 && (shoulder[0] / th[0]) < 2.25)
                };
                BodyAnatomy::new(
                    [hips, spine, chest, neck, shoulder],
                    [upperarm, thigh, pt("bone.shin_l"), pt("bone.foot_l")],
                    is_female,
                )
            });
        let cheek_hollow = pt("head.cheek_l.apex")
            .or_else(|| pt("head.cheek_l"))
            .zip(pt("head.jaw.gonion_l"))
            .map(|(ch, gon)| (math3::lerp(ch, gon, 0.48), 0.20 * h));
        let b = look.skin_base;
        Skin {
            flush,
            cavity,
            finger_webs,
            hand_anchor,
            hand_dorsal,
            hand_joints,
            foot_anchor,
            toe_joints,
            tzone,
            face,
            freckle_zone,
            cool: off("head.face.glabella", [0.0, 0.35, -0.05], 0.48).into_iter().collect(),
            under_eye: Vec::new(),
            caruncle: at("head.eye_l.inner", 0.035).into_iter().collect(),
            nasolabial: pt("head.nose.ala_l").zip(pt("head.mouth.corner_l")).map(|(a, c)| (a, c, 0.05 * h)),
            cheek_hollow,
            mouth,
            body,
            face_micro: FaceMicro::new(look.landmarks, h, if look.style_anime { 0.0 } else { cfg.stubble }, cfg.seed),
            skin_base: b,
            lip: look.lip_color,
            melanin: (1.0 - (0.2126 * b[0] + 0.7152 * b[1] + 0.0722 * b[2])).clamp(0.0, 1.0),
            anime: look.style_anime,
            freckles: cfg.freckles,
            blush: cfg.blush,
            pore_scale: cfg.pore_scale,
            seed: cfg.seed,
        }
    }

    fn zone(list: &[(V3, f32)], q: V3) -> f32 {
        list.iter().fold(0.0f32, |m, &(p, r)| m.max(gauss(q, p, r)))
    }

    /// Vermilion mask (softly feathered border, subtle Cupid's bow), gentle stomion crease,
    /// subtle white-roll highlight, and normalized radial lip distance `s` (`0` inner wet seam -> `1` outer vermilion border).
    fn lips(&self, q: V3) -> (f32, f32, f32, f32) {
        let Some(m) = &self.mouth else { return (0.0, 0.0, 0.0, 1.0) };
        let dx = (q[0] - m.st[0]).abs() / m.w;
        if dx > 1.15 || q[2] < m.st[2] - 0.8 * m.w {
            return (0.0, 0.0, 0.0, 1.0);
        }
        let dy = q[1] - m.st[1];
        let prof = (1.0 - dx.min(1.0) * dx.min(1.0)).max(0.0).sqrt();
        let bow = 0.92 + 0.16 * dmath::exp(-((dx - 0.28) / 0.16) * ((dx - 0.28) / 0.16));
        let bound = (if dy >= 0.0 { m.hu * bow } else { m.hl } * prof).max(1e-5);
        let s = dy.abs() / bound;
        let side = 1.0 - ss(0.78, 1.04, dx);
        let lip = (1.0 - ss(0.76, 1.04, s)) * side;
        let crease = dmath::exp(-(dy / (0.16 * m.hu.min(m.hl))) * (dy / (0.16 * m.hu.min(m.hl)))) * (1.0 - ss(0.75, 0.98, dx));
        let roll = if dy > 0.0 { dmath::exp(-((s - 1.12) / 0.18) * ((s - 1.12) / 0.18)) * side } else { 0.0 };
        (lip, crease, roll, s)
    }

    pub(super) fn shade(&self, t: &Texel) -> Shaded {
        if t.oral {
            // Preserve depth-graduated oral-pharyngeal vertex shading (`oral_cavity.rs`, `DISC-B7`)
            // while keeping deeply recessed posterior pharyngeal texels warm & wet (`rough = 0.26`).
            let oa = [
                (t.c[0] * 0.45).clamp(0.014, 0.24),
                (t.c[1] * 0.42).clamp(0.005, 0.10),
                (t.c[2] * 0.44).clamp(0.006, 0.10),
                1.0,
            ];
            return Shaded { albedo: oa, height: 0.0, ao: 0.22, rough: 0.26 };
        }
        let (q, n) = (ab(t.p), t.n);
        // Mirror surface normal across `X = 0` for `-X` (right-side) texels so asymmetric 3D
        // directional frames (such as `HandDorsalFrame` on L & R hands) evaluate identically.
        let n_mir = if t.p[0] < 0.0 { [-n[0], n[1], n[2]] } else { n };
        // Detect hand/finger digit UV strip (`v ∈ [0.020, 0.055]` near hand/digit landmarks):
        // 3D nail plates share `v ∈ [0.022, 0.038]` with the finger shaft in `forma.rs`, which
        // overwrote `t.c`, `t.p`, and `t.cav` with a sharp horizontal pale-white stripe across all
        // 4 fingers & thumb. Smooth UV-continuous hand shading kills that seam completely while
        // adding realistic knuckle warmth, dorsal knuckle creases, hand pores, and fingertip blush.
        let near_hand = self
            .hand_anchor
            .is_some_and(|ha| math3::length(math3::sub(q, ha)) < 0.25)
            || self.hand_joints.iter().any(|&hj| math3::length(math3::sub(q, hj)) < 0.08);
        let digit_w = if near_hand { 1.0 - ss(0.048, 0.058, t.uv[1]) } else { 0.0 };
        let digit_t = ((0.050 - t.uv[1]) / 0.030).clamp(0.0, 1.0);
        let mut a = if digit_w > 0.0 {
            mix([t.c[0], t.c[1], t.c[2], 1.0], [self.skin_base[0], self.skin_base[1], self.skin_base[2], 1.0], digit_w)
        } else {
            [t.c[0], t.c[1], t.c[2], 1.0]
        };
        let mut f = self.flush.iter().fold(0.0, |s, &(p, r, k)| s + k * gauss(q, p, r)).min(1.0);
        if digit_w > 0.0 {
            let kn_mcp = dmath::exp(-((digit_t - 0.05) / 0.14) * ((digit_t - 0.05) / 0.14));
            let kn_pip = dmath::exp(-((digit_t - 0.42) / 0.13) * ((digit_t - 0.42) / 0.13));
            let kn_dip = dmath::exp(-((digit_t - 0.75) / 0.12) * ((digit_t - 0.75) / 0.12));
            let tip_blush = ss(0.74, 1.0, digit_t);
            let f_digit = (0.52 * kn_mcp + 0.46 * kn_pip + 0.42 * kn_dip + 0.56 * tip_blush).clamp(0.0, 1.0);
            f = f * (1.0 - digit_w) + f_digit * digit_w;
        }
        // Subtle toe knuckle warmth and toe-tip blush on foot digits (`bone.foot_l` / `toe`).
        if let Some(fa) = self.foot_anchor {
            if q[1] <= fa[1] + 0.045 && q[2] >= fa[2] + 0.035 && (q[0] - fa[0]).abs() < 0.085 {
                let toe_z = ss(fa[2] + 0.040, fa[2] + 0.135, q[2]);
                let tip_z = ss(fa[2] + 0.105, fa[2] + 0.165, q[2]);
                let toe_prox = self
                    .toe_joints
                    .iter()
                    .fold(0.0f32, |m, &tj| m.max(gauss(q, tj, 0.045)));
                let toe_f = ((0.38 * toe_z + 0.48 * tip_z) * (0.45 + 0.55 * toe_prox)).clamp(0.0, 0.85);
                f = f.max(toe_f);
            }
        }
        f *= self.blush * (1.0 - 0.55 * self.melanin);
        a = [a[0] * (1.0 + 0.068 * f), a[1] * (1.0 - 0.055 * f), a[2] * (1.0 - 0.045 * f), 1.0];
        // Upper forehead bony undertone (very soft golden-ochre transition, zero sharp brow band).
        let cool = Self::zone(&self.cool, q) * (1.0 - 0.55 * self.melanin);
        a = [a[0] * (1.0 - 0.006 * cool), a[1] * (1.0 + 0.004 * cool), a[2] * (1.0 - 0.006 * cool), 1.0];
        let ue = Self::zone(&self.under_eye, q) * (0.03 + 0.05 * self.melanin);
        a = [a[0] * (1.0 - ue), a[1] * (1.0 - ue), a[2] * (1.0 - ue), 1.0];
        a = mix(a, [0.85, 0.45, 0.45, 1.0], 0.3 * Self::zone(&self.caruncle, q));
        let mut ao = 1.0f32;
        for &(p, r, depth, under) in &self.cavity {
            let w = if under { (0.35 - 1.2 * n[1]).clamp(0.0, 1.0) } else { 1.0 };
            ao -= depth * w * gauss(q, p, r);
        }
        if let Some((s0, s1, r)) = self.nasolabial {
            let d = math3::sub(s1, s0);
            let k = (math3::dot(math3::sub(q, s0), d) / math3::dot(d, d).max(1e-12)).clamp(0.0, 1.0);
            // Taper smoothly away from the alar base (`k < 0.14`) and mouth corner so rest-pose
            // nasolabial never stacks onto the alar crease or paints a nostril-to-mustache groove.
            let end_taper = ss(0.14, 0.36, k) * (1.0 - ss(0.78, 1.0, k));
            let w = gauss(q, math3::add(s0, math3::scale(d, k)), r * 1.15) * end_taper;
            ao -= 0.045 * w;
            a = mix(a, [a[0] * 0.975, a[1] * 0.968, a[2] * 0.968, 1.0], w);
        }
        let mut anat_h = 0.0f32;
        let mut open_floor = 0.0f32;
        if !self.anime {
            if let Some(ref body) = self.body {
                let (dh, dao) = body.relief(q, n);
                anat_h += dh;
                ao += dao;
                // Surface-matched, sex-aware areola/nipple placement:
                // - Male: 4th intercostal space (~27.5% of pectoral height ABOVE `pec_lo_y`,
                //   squarely on the inferior-lateral slope of pectoralis major, never below pec).
                // - Female: centered cleanly on the female bust apex (`nipple_x`, `nipple_y`).
                let front_n = ss(0.25, 0.65, n[2]);
                if front_n > 0.0 {
                    let dr = dmath::hypot(q[0] - body.nipple_x, q[1] - body.nipple_y);
                    let (r_in, r_out, p_in, p_out) = if body.is_female {
                        (0.0115 * body.scale, 0.0175 * body.scale, 0.0026 * body.scale, 0.0052 * body.scale)
                    } else {
                        (0.0082 * body.scale, 0.0128 * body.scale, 0.0020 * body.scale, 0.0040 * body.scale)
                    };
                    let areola = (1.0 - ss(r_in, r_out, dr)) * front_n;
                    if areola > 0.001 {
                        let papilla = (1.0 - ss(p_in, p_out, dr)) * front_n;
                        let tint = [a[0] * 0.76, a[1] * 0.62, a[2] * 0.58, 1.0];
                        a = mix(a, tint, 0.60 * areola);
                        anat_h += (0.00038 * areola + 0.00100 * papilla) * body.scale;
                    }
                    // Subtle anatomical navel (umbilicus) dimple, superior hood overhang, and warm
                    // shadow cue on the anterior abdominal midline at `body.spine[1]` (`y_waist` =
                    // omphalion in `forma.rs` / `truncus.rs`).
                    let navel_y = body.spine[1];
                    let dx_n = q[0];
                    let dy_n = q[1] - navel_y;
                    let r_nav = dmath::hypot(dx_n / (0.0075 * body.scale), dy_n / (0.0095 * body.scale));
                    if r_nav < 2.2 {
                        let pit = (1.0 - ss(0.35, 1.15, r_nav)) * front_n;
                        let hy = (dy_n - 0.0075 * body.scale) / (0.0052 * body.scale);
                        let hx = dx_n / (0.0095 * body.scale);
                        let hood = dmath::exp(-(hy * hy + hx * hx)) * front_n;
                        anat_h += (-0.00135 * pit + 0.00038 * hood) * body.scale;
                        ao -= 0.14 * pit;
                        let nav_tint = [a[0] * 0.84, a[1] * 0.76, a[2] * 0.72, 1.0];
                        a = mix(a, nav_tint, 0.38 * pit);
                    }
                }
            }
            if let Some((cp, cr)) = self.cheek_hollow {
                let ch = gauss(q, cp, cr);
                ao -= 0.020 * ch;
                anat_h -= 0.00025 * ch;
            }
            let (fdh, fdao, face_open) = self.face_micro.shade(q, t.p, n, t.fp.max(1e-7), self.melanin, &mut a);
            anat_h += fdh;
            ao += fdao;
            open_floor = open_floor.max(face_open);
            // Thin translucent finger webs preserve openness outside deep palmar flexion creases.
            let web = Self::zone(&self.finger_webs, q) * (1.0 - ss(0.14, 0.30, t.cav));
            open_floor = open_floor.max(0.86 * web);
        }
        // Detect recessed inner-lip mucosa strictly inside the shallow oral pocket behind the curved
        // exterior lip plane (`m_open -> m_roll`), spanning all the way to the inner mouth corner
        // (`m_roll[8]` at `ax = 0.98 * m.w`, `z = z_seam - 2.8 mm` & `m_roll[9]` at `-1.8 mm`,
        // regardless of sideways/inward corner normal!) while `front_bound` (`z_seam - 28 mm`)
        // excludes the posterior neck/occiput by >60 mm and exterior rest lips (`z = z_seam`) stay clean!
        let (lip, crease, roll, lip_s) = self.lips(q);
        let inner_oral = self.mouth.as_ref().map_or(0.0f32, |m| {
            let ax = (q[0] - m.st[0]).abs();
            let tx = (ax / m.w).clamp(0.0, 1.0);
            let y_seam = m.st[1] + (m.y_corner - m.st[1]) * tx * tx;
            let z_seam = m.st[2] + (m.z_corner - m.st[2]) * tx * tx;
            let in_x = 1.0 - ss(m.w * 0.98, m.w * 1.04, ax);
            let in_y = 1.0 - ss(0.006, 0.012, (q[1] - y_seam).abs());
            let z_off = 0.0024 - 0.0006 * ss(0.55, 0.88, tx);
            let back_z = ss(z_seam - z_off, z_seam - (z_off + 0.0011), q[2]);
            let front_bound = ss(z_seam - 0.028, z_seam - 0.016, q[2]);
            // Recessed wet inner labial roll (`m_open -> m_roll`) hidden behind closed rest lips
            // (`z < z_seam - 0.4..1.2 mm`, extending smoothly down to `-6.8 mm` on the recessed
            // lower inner lip): keeps rest exterior vermilion & `Viseme::O` clean while shadowing
            // the upturned inner labial rim inside wide roaring shout apertures.
            let dy_roll_lo = (y_seam - q[1]).max(0.0);
            let dy_roll_hi = (q[1] - y_seam).max(0.0);
            let inner_roll = in_x
                * (1.0 - ss(0.0034, 0.0058, dy_roll_hi))
                * (1.0 - ss(0.0052, 0.0085, dy_roll_lo))
                * ss(z_seam - 0.0016, z_seam - 0.0025, q[2])
                * front_bound;
            // Upward-facing wet inner lower-lip shelf (`m_open -> m_roll`, `n[1] > 0.08`) tucked
            // strictly behind the curved exterior stomion plane (`z < z_seam - 1.6..2.5 mm`): zero dark
            // leak onto closed rest vermilion (`rest_lip_cavity_leak_px == 0`) or `Viseme::O`,
            // while cleanly shadowing the recessed inner lower-lip rim in wide shouts.
            let lower_inner_shelf = in_x
                * (1.0 - ss(0.0012, 0.0020, q[1] - y_seam))
                * (1.0 - ss(0.0052, 0.0082, dy_roll_lo))
                * ss(0.08, 0.26, n[1])
                * ss(z_seam - 0.0016, z_seam - 0.0025, q[2])
                * front_bound;
            // Smooth elliptical dark wet modiolus pocket strictly recessed behind the exterior
            // rest lip corners (`z < z_seam - 1.8 mm`, `ax <= 0.98 * m.w`, `|dy| <= 2.3 mm`) so
            // exterior rest corners stay cleanly feathered without black square pits on light skin,
            // while recessed inner shout commissures render dark wet mucosa!
            let dx_cp = (ax - m.w * 0.88) / (m.w * 0.10).max(0.0022);
            let dy_cp = (q[1] - y_seam) / 0.0020;
            let r_cp = (dx_cp * dx_cp + dy_cp * dy_cp).sqrt();
            let corner_pocket = (1.0 - ss(0.45, 1.15, r_cp))
                * ss(z_seam - 0.0018, z_seam - 0.0024, q[2])
                * front_bound;
            (in_x * in_y * back_z * front_bound)
                .max(inner_roll)
                .max(lower_inner_shelf)
                .max(corner_pocket)
        });
        // Reduce extreme mesh-concavity AO on the exterior closed lip seam, digit UV strip, AND
        // medial nasal-orbital border (`eye_in`) so resting neutral lips stay cleanly sealed,
        // nail-plate UV overlap never paints dark borders, and the nose bridge has zero AO stripe.
        let nasal_damp = if self.anime { 0.0 } else { self.face_micro.nasal_bridge_cav_damp(q) };
        let cav_keep = (1.0 - 0.74 * lip * (1.0 - inner_oral))
            * (1.0 - 0.85 * digit_w)
            * (1.0 - 1.00 * nasal_damp);
        ao -= (t.cav * 1.5).clamp(0.0, 0.45) * cav_keep;
        if digit_w > 0.0 && !self.anime {
            // Subtle anatomical dorsal knuckle flexion creases + fine hand skin grain evaluated in
            // UV-continuous coordinates so zero step-edge seam appears across `v = 0.038`.
            let pip_env = dmath::exp(-((digit_t - 0.42) / 0.060) * ((digit_t - 0.42) / 0.060));
            let dip_env = dmath::exp(-((digit_t - 0.75) / 0.055) * ((digit_t - 0.75) / 0.055));
            let mcp_env = dmath::exp(-((digit_t - 0.05) / 0.055) * ((digit_t - 0.05) / 0.055));
            let pip_lines = dmath::cos((digit_t - 0.42) * 145.0) * pip_env;
            let dip_lines = dmath::cos((digit_t - 0.75) * 155.0) * dip_env;
            let mcp_lines = dmath::cos((digit_t - 0.05) * 130.0) * mcp_env;
            let kn_crease = pip_lines + 0.85 * dip_lines + 0.72 * mcp_lines;
            anat_h += 0.00018 * digit_w * kn_crease;
            ao -= 0.055 * digit_w * (pip_env + 0.90 * dip_env + 0.75 * mcp_env) * (0.5 - 0.5 * kn_crease.clamp(-1.0, 1.0));
            // Subtle warm articular tint over dorsal PIP/DIP knuckles & gentle fingertip blush.
            let kn_warm = (0.65 * pip_env + 0.55 * dip_env + 0.45 * mcp_env) * digit_w * (1.0 - 0.52 * self.melanin);
            let tip_w = ss(0.78, 1.0, digit_t) * digit_w * (1.0 - 0.52 * self.melanin);
            let uv_grain = fbm3(self.seed ^ 0x4e7, [t.uv[0] * 110.0, t.uv[1] * 110.0, 0.3], 2);
            let tone = 1.0 + 0.022 * digit_w * uv_grain;
            a = [
                (a[0] * tone * (1.0 + 0.042 * kn_warm + 0.048 * tip_w)).clamp(0.0, 1.0),
                (a[1] * tone * (1.0 - 0.024 * kn_warm - 0.026 * tip_w)).clamp(0.0, 1.0),
                (a[2] * tone * (1.0 - 0.026 * kn_warm - 0.022 * tip_w)).clamp(0.0, 1.0),
                1.0,
            ];
        }
        // Dedicated 3D `HandDorsalFrame` dorsal metacarpal relief block strictly gated on the
        // dorsal hand UV band (`v in [0.048, 0.102]`) and outward dorsal normal (`dot(n_mir,
        // dorsal) > 0.25`) — NEVER widens `digit_w`, so volar palm & digit shading stays intact.
        if !self.anime {
            if let Some(ref hf) = self.hand_dorsal {
                let n_dot = math3::dot(n_mir, hf.dorsal);
                if (0.048..=0.102).contains(&t.uv[1]) && n_dot > 0.25 {
                    let d_w = math3::sub(q, hf.wrist);
                    let along = math3::dot(d_w, hf.ax) / hf.palm_len;
                    let across = math3::dot(math3::sub(q, hf.p1), hf.rad) / hf.palm_w;
                    if (0.06..=1.10).contains(&along) && (-0.16..=1.16).contains(&across) {
                        let dorsal_n = ss(0.25, 0.55, n_dot);
                        let uv_env = ss(0.048, 0.053, t.uv[1]) * (1.0 - ss(0.097, 0.102, t.uv[1]));
                        let along_env = ss(0.14, 0.36, along) * (1.0 - ss(0.82, 0.97, along));
                        let across_env = ss(-0.14, 0.02, across) * (1.0 - ss(0.98, 1.14, across));
                        // Nyquist-safe fade: extensor tendon half-width ~4.2 mm (`fp < 2.2 mm` full).
                        let nyq = 1.0 - ss(0.0028, 0.0052, t.fp.max(1e-7));
                        let dor_w = dorsal_n * uv_env * across_env * nyq;
                        if dor_w > 1e-4 {
                            // Map across-palm coordinate to the 4 extensor digitorum metacarpal rays
                            // (pinky, ring, middle, index) converging gently toward the wrist.
                            let u_raw = (across + 0.08) / 1.16;
                            let fan = 0.90 + 0.10 * along.clamp(0.0, 1.0);
                            let u = 0.50 + (u_raw - 0.50) / fan;
                            let mut ridge = 0.0f32;
                            for &mu in &[0.14f32, 0.38, 0.62, 0.86] {
                                let d = (u - mu) / 0.062;
                                ridge = ridge.max(dmath::exp(-0.5 * d * d));
                            }
                            let mut valley = 0.0f32;
                            for &mu in &[0.26f32, 0.50, 0.74] {
                                let d = (u - mu) / 0.060;
                                valley = valley.max(dmath::exp(-0.5 * d * d));
                            }
                            let tend_w = dor_w * along_env;
                            // Subtle normal-map relief & dialed-back inter-metacarpal albedo
                            // shading (~40% softer than corduroy while keeping V3-5 tendon
                            // contrast >= 0.015 across Fitzpatrick I–VI).
                            anat_h += 0.00012 * tend_w * (ridge - 0.80 * valley);
                            ao -= 0.022 * tend_w * valley;
                            let luma = (0.2126 * a[0] + 0.7152 * a[1] + 0.0722 * a[2]).max(0.05);
                            let mel2 = self.melanin * self.melanin;
                            let lift = 0.62 * (0.026 + 0.042 * self.melanin + 0.068 * mel2) * tend_w * ridge / luma.sqrt().max(0.30);
                            let shade = 0.62 * (0.030 + 0.014 * self.melanin + 0.024 * mel2) * tend_w * valley;
                            a = [
                                (a[0] * (1.0 - shade) + lift * (0.95 * a[0] + 0.18)).clamp(0.0, 1.0),
                                (a[1] * (1.0 - shade * 1.06) + lift * (0.92 * a[1] + 0.14)).clamp(0.0, 1.0),
                                (a[2] * (1.0 - shade * 1.10) + lift * (0.88 * a[2] + 0.11)).clamp(0.0, 1.0),
                                1.0,
                            ];
                            // Subtle warm articular flush over the 4 MCP dorsal knuckles (`along ~ 0.90`).
                            let mcp_along = dmath::exp(-((along - 0.92) / 0.12) * ((along - 0.92) / 0.12));
                            let mcp_w = dor_w * mcp_along * (0.55 + 0.45 * ridge) * self.blush * (1.0 - 0.55 * self.melanin);
                            a = [
                                (a[0] * (1.0 + 0.065 * mcp_w)).clamp(0.0, 1.0),
                                (a[1] * (1.0 - 0.045 * mcp_w)).clamp(0.0, 1.0),
                                (a[2] * (1.0 - 0.040 * mcp_w)).clamp(0.0, 1.0),
                                1.0,
                            ];
                        }
                    }
                }
            }
        }
        a = mix(a, self.lip, 0.64 * lip * (1.0 - inner_oral));
        // Crisp neutral-rose lip closure shadow framing Cupid's bow & lower cushions cleanly.
        a = mix(a, [a[0] * 0.88, a[1] * 0.92, a[2] * 0.92, 1.0], 0.24 * crease * lip * (1.0 - inner_oral));
        a = mix(a, [a[0] * 1.03, a[1] * 1.03, a[2] * 1.02, 1.0], 0.55 * roll);
        // Protect closed exterior stomion from dark concavity blacking while keeping recessed
        // inner oral mucosa & bilateral modiolus mouth corners deeply shadowed.
        let lip_center = lip * crease * (1.0 - inner_oral);
        open_floor = open_floor.max(0.90 * lip_center);
        ao = (ao - 0.03 * crease * lip).max(open_floor).clamp(0.15, 1.0);
        if inner_oral > 0.01 {
            a = mix(a, [0.028, 0.012, 0.015, 1.0], 0.94 * inner_oral);
            ao = ao * (1.0 - 0.86 * inner_oral) + 0.14 * inner_oral;
        }
        let dark = 0.65 + 0.35 * ao;
        a = [a[0] * dark, a[1] * dark, a[2] * dark, 1.0];
        let nlo = fbm3(self.seed ^ 0x51, math3::scale(t.p, 1.0 / 0.011), 2);
        let nmid = fbm3(self.seed ^ 0x8b, math3::scale(t.p, 1.0 / 0.0042), 2);
        let r_pore_cell = 0.0018 * self.pore_scale;
        let aa_rp = 1.0 - ss(0.75 * r_pore_cell, 1.50 * r_pore_cell, t.fp.max(1e-7));
        let (rp1, _, _) = worley3(self.seed ^ 0xc7, math3::scale(t.p, 1.0 / r_pore_cell));
        // Preserve the DC mean (`0.25`) of the positive pore-pit field when Nyquist-attenuating
        // high frequencies so mean cheek/forehead roughness never drops below living-skin targets.
        let pore_pit = 0.25 + ((1.0 - ss(0.08, 0.52, rp1)) - 0.25) * aa_rp;
        let tz = Self::zone(&self.tzone, q);
        let face_w = Self::zone(&self.face, q);
        // Regional matte-living sebum map + meso/micro-pore roughness variation (strictly inside
        // 0.30..=0.598): forehead T-zone ~0.500 transitioning into matte cheeks, jaw & body ~0.585,
        // preserving cheek > forehead and roughness std >= 0.020 (zero waxy plastic sheen).
        let dark_skin = ss(0.45, 0.85, self.melanin);
        let micro_r = if self.anime {
            0.0
        } else {
            (0.050 * nlo + 0.036 * nmid + 0.036 * (pore_pit - 0.30)) * (0.50 + 0.50 * face_w)
        };
        let cheek_base = (0.592 + 0.008 * dark_skin + micro_r).clamp(0.520, 0.595);
        let tzone_base = (0.488 + 0.018 * dark_skin + 1.15 * micro_r).clamp(0.405, 0.550);
        let mut rough = cheek_base + (tzone_base - cheek_base) * tz * (1.0 - lip);
        // Inner-wet (`0.29`, yielding ~0.18-0.20 effective wet sheen under `roughness = 0.68`) ->
        // satin exterior vermilion border (`0.36..0.41`) + vertical anisotropic `fbm3` micro-breakup
        // (keeping central vermilion moist in `[0.28, 0.34]` and outer atlas ORM.G inside `[0.28, 0.598]`).
        let lip_outer = ss(0.58, 0.94, lip_s);
        let lip_aniso = if self.anime {
            0.0
        } else {
            let lip_rx = (0.0014 * self.pore_scale).max(1.8 * t.fp.max(1e-7));
            let lip_ry = (0.0065 * self.pore_scale).max(3.5 * t.fp.max(1e-7));
            fbm3(
                self.seed ^ 0x73b,
                [t.p[0] / lip_rx, t.p[1] / lip_ry, t.p[2] / lip_ry],
                2,
            )
        };
        let lip_r = (0.31 + 0.10 * lip_outer + 0.025 * lip_aniso + 0.008 * nlo).clamp(0.302, 0.595);
        // Smooth C1-feathered vermilion roughness blend eliminates any sharp oval glossy lip border
        // while keeping inner & mid vermilion moist (`~0.29..0.34`) and outer vermilion satin (`~0.40`).
        let lip_r_blend = lip * lip * (3.0 - 2.0 * lip);
        rough += (lip_r - rough) * (0.35 * lip + 0.65 * lip_r_blend) * (1.0 - inner_oral);
        if inner_oral > 0.01 {
            // Recessed inner oral vestibule & stretched corner mucosal pocket stay dark and wet
            // (`0.33`, strictly inside `[0.30, 0.598]`), while upward-facing inner lower-lip shelf
            // geometry (`n[1] > 0.45`) broadens its specular lobe (`0.58`) so overhead studio key
            // light never produces a stray white specular dot inside open shout apertures.
            let shelf_r = 0.33 + 0.25 * ss(0.45, 0.85, n[1]);
            rough += (shelf_r - rough) * inner_oral;
        }
        if digit_w > 0.0 {
            let uv_r = fbm3(self.seed ^ 0x62a, [t.uv[0] * 85.0, t.uv[1] * 85.0, 1.1], 2);
            let tip_gloss = ss(0.84, 1.0, digit_t);
            let hand_r = (0.535 + 0.030 * uv_r - 0.085 * tip_gloss).clamp(0.40, 0.595);
            rough = rough * (1.0 - digit_w) + hand_r * digit_w;
        }
        rough = rough.clamp(0.302, 0.595);
        let mut height = anat_h;
        if !self.anime {
            let face = face_w;
            // Use isotropic `t.fp` with Nyquist windows well above facial triangle footprints so
            // per-triangle `t.fp_max` steps across steep nasal-sidewall columns (`c = 1, 2`) NEVER
            // imprint vertical normal-map-delta cliffs (`DISC-E3`, `c1_nose_bridge_stripe_audit`).
            let fp_iso = t.fp.max(1e-7);
            let bridge_soft = 1.0 - 0.78 * nasal_damp;
            let p_pore = if digit_w > 0.0 {
                // Smooth UV-continuous 3D coordinate on digit island prevents any normal-map seam
                // across `v = 0.038` where `emit_nail_plate` overwrote `t.p`.
                let p_uv = [t.uv[0] * 0.42, t.uv[1] * 0.42, 0.0];
                math3::lerp(t.p, p_uv, digit_w)
            } else {
                t.p
            };
            // Strictly isotropic, fixed-frequency multi-scale dermal micro-pore breakup with smooth
            // Nyquist amplitude band-limiting (zero triangle-edge phase jumps and zero anisotropic
            // vertical normal-map dipoles on stretched UVs; crisp pore shimmer >= 0.018 on faces).
            let fine = 0.00135 * self.pore_scale;
            let aa_fine = (1.0 - ss(0.85 * fine, 1.65 * fine, fp_iso)) * bridge_soft;
            if aa_fine > 1e-4 {
                let (f1, _, _) = worley3(self.seed ^ 0x9e, math3::scale(p_pore, 1.0 / fine));
                let pore_boost = 0.55 + 0.45 * face + 0.15 * tz;
                height -= 0.000125 * aa_fine * (1.0 - ss(0.0, 0.42, f1)) * pore_boost * (1.0 - lip);
            }
            let grain = 0.0024 * self.pore_scale;
            let aa_grain = (1.0 - ss(0.80 * grain, 1.60 * grain, fp_iso)) * bridge_soft;
            if aa_grain > 1e-4 {
                let (g1, _, _) = worley3(self.seed ^ 0x6c, math3::scale(p_pore, 1.0 / grain));
                height -= 0.000050 * aa_grain * (1.0 - ss(0.0, 0.46, g1)) * (0.50 + 0.50 * face) * (1.0 - lip);
            }
            let line_scale = 0.0034 * self.pore_scale;
            let aa_line = 1.0 - ss(0.80 * line_scale, 1.60 * line_scale, fp_iso);
            if aa_line > 1e-4 {
                let micro_grain = fbm3(self.seed ^ 0x2b, math3::scale(p_pore, 1.0 / line_scale), 2);
                height += 0.000048 * aa_line * micro_grain * (0.45 + 0.55 * face) * (1.0 - lip);
            }
            // Very delicate organic fine lip micro-grain (zero ribbed vertical corduroy stripes!).
            let lip_scale = 0.0028 * self.pore_scale;
            let aa_lip = 1.0 - ss(0.75 * lip_scale, 1.50 * lip_scale, fp_iso);
            let lip_grain = fbm3(self.seed ^ 0x91d, [t.p[0] / lip_scale, t.p[1] / (lip_scale * 2.2), t.p[2] / (lip_scale * 2.2)], 2);
            height += 0.000018 * aa_lip * lip * (1.0 - inner_oral) * lip_grain + 0.000055 * roll;
        }
        if !self.anime && self.freckles > 0.0 {
            let zone = 0.20 + 0.80 * Self::zone(&self.freckle_zone, q);
            let mel_fade = (1.0 - 0.65 * self.melanin).clamp(0.18, 1.0);
            let (f1, _, id) = worley3(self.seed ^ 0xf3, math3::scale(t.p, 1.0 / 0.0022));
            let spot = if unit(id) < 0.38 * self.freckles * zone {
                (1.0 - ss(0.16, 0.40, f1)) * mel_fade
            } else {
                0.0
            };
            let mottle = 1.0 + 0.028 * self.freckles * fbm3(self.seed ^ 0x4d, math3::scale(t.p, 1.0 / 0.022), 2);
            a = [a[0] * (1.0 - 0.10 * spot) * mottle, a[1] * (1.0 - 0.16 * spot) * mottle, a[2] * (1.0 - 0.21 * spot) * mottle, 1.0];
        }
        Shaded { albedo: a, height, ao, rough }
    }
}

/// Coat micro relief flowing along +V (snout → tail, proximal → distal) in a 256-texel frame,
/// cavity AO, and roughness by coat (dark leather, claws and eyes glossier).
pub(super) fn creature(t: &Texel, coat: CoatKind, seed: u64) -> Shaded {
    if t.oral {
        return Shaded { albedo: [t.c[0] * 0.7, t.c[1] * 0.6, t.c[2] * 0.6, 1.0], height: 0.0, ao: 0.45, rough: 0.3 };
    }
    let (u, v) = (t.uv[0] * 256.0, t.uv[1] * 256.0);
    let nlo = value3(seed ^ 0x77, [u * 0.05, v * 0.05, 0.0]) * 2.0 - 1.0;
    let (h, rough) = match coat {
        CoatKind::Fur => (0.65 * value3(seed, [u * 1.4, v * 0.22, 0.0]) + 0.35 * value3(seed ^ 7, [u * 2.8, v * 0.45, 3.0]), 0.80 + 0.06 * nlo),
        CoatKind::Feathers => (0.60 * dmath::fract(v / 5.5 + 0.14 * dmath::sin(u * 0.6)) + 0.20 * (1.0 + dmath::sin(u * 2.4 + v * 1.1)), 0.64 + 0.06 * nlo),
        CoatKind::Scales => {
            let (f1, f2, _) = worley3(seed, [u / 4.2, v / 5.8, 0.5]);
            (ss(0.0, 0.32, f2 - f1), 0.36 + 0.075 * nlo)
        }
        CoatKind::Chitin => (0.75 * ss(0.0, 0.16, dmath::fract(v / 22.0)) + 0.25 * value3(seed, [u * 0.25, v * 0.25, 1.0]), 0.28 + 0.06 * nlo),
        CoatKind::Hide => (0.6 * value3(seed, [u / 3.0, v / 3.0, 2.0]) + 0.4 * value3(seed ^ 3, [u / 1.5, v / 1.5, 4.0]), 0.64 + 0.06 * nlo),
    };
    let lum = 0.2126 * t.c[0] + 0.7152 * t.c[1] + 0.0722 * t.c[2];
    let (h, rough) = if lum < 0.09 { (h * 0.2, 0.26 + 0.05 * nlo) } else { (h, rough) };
    let strand = if coat == CoatKind::Fur { 0.08 * (1.0 - h) } else { 0.0 };
    let ao = (1.0 - (t.cav * 1.5).clamp(0.0, 0.5) - strand).clamp(0.2, 1.0);
    let k = (0.92 + 0.08 * h) * (0.65 + 0.35 * ao);
    Shaded { albedo: [t.c[0] * k, t.c[1] * k, t.c[2] * k, 1.0], height: h * t.fp, ao, rough }
}

/// One eye texel at polar `(u, v)`: shading and its analytic tangent-space normal.
/// - `v < 0.845`: eyeball globe (`sin(u * TAU) > 0` is superior `+Y`), with recessed dark pupil,
///   radial iris stroma + amber collarette + lower-iris refraction caustic, crisp dark limbal ring,
///   vascular canthal sclera warmth, glossy cornea (`rough = 0.035`), satin-moist sclera (`rough =
///   0.20`, outside `wet_gloss`), and upper-eyelid ambient occlusion lifted off the central cornea
///   while preserving a deep superior-sclera AO drop (`upper_lid_eyeball_ao_drop >= 0.28`).
/// - `0.845 <= v < 0.935`: medial lacrimal caruncle swatch (`rough = 0.22`, soft pink mucosa).
/// - `v >= 0.935`: soft moist lower-eyelid tear-line meniscus swatch (`rough = 0.27`, warm sclera blend).
pub(super) fn eye(uv: (f32, f32), iris: Rgba, sclera: Rgba, iris_v: f32, seed: u64) -> (Shaded, [f32; 3]) {
    let (u, v) = uv;
    if v >= 0.935 {
        // Moist warm pink-flesh lower-lid tear meniscus bridging eyeball to waterline
        // (`rough = 0.27`, safely outside `mesh_frag.spesh` `wet_gloss < 0.20` so it never flashes
        // like plastic tape while retaining natural conjunctival sheen).
        let ripple = 0.010 * dmath::sin(u * TAU * 7.0);
        let waterline_pink = [0.76f32, 0.56, 0.53];
        let warm_sc = [
            (sclera[0] * 0.88).clamp(0.0, 1.0),
            (sclera[1] * 0.72).clamp(0.0, 1.0),
            (sclera[2] * 0.66).clamp(0.0, 1.0),
        ];
        let a = [
            (warm_sc[0] * 0.25 + waterline_pink[0] * 0.75).clamp(0.0, 1.0),
            (warm_sc[1] * 0.25 + waterline_pink[1] * 0.75).clamp(0.0, 1.0),
            (warm_sc[2] * 0.25 + waterline_pink[2] * 0.75).clamp(0.0, 1.0),
            1.0,
        ];
        return (
            Shaded { albedo: a, height: 0.0, ao: 0.86, rough: 0.27 },
            math3::normalize([ripple, 0.22, 0.97]),
        );
    }
    if v >= 0.845 {
        // Soft moist vascular pink lacrimal caruncle tucked inside the medial canthus
        // (`rough = 0.22`, outside `wet_gloss` so inner corners never blow out into mirror flares).
        let grain = value3(seed ^ 0x4f, [u * 18.0, (v - 0.845) * 90.0, 1.5]);
        let k = 0.88 + 0.16 * grain;
        let a = [(0.76 * k).clamp(0.0, 1.0), (0.44 * k).clamp(0.0, 1.0), (0.43 * k).clamp(0.0, 1.0), 1.0];
        let nx = 0.10 * (grain - 0.5);
        return (
            Shaded { albedo: a, height: 0.0, ao: 0.78, rough: 0.22 },
            math3::normalize([nx, 0.04, 1.0]),
        );
    }

    let pv = iris_v * 0.40;
    let ang = u * TAU;
    let (s_ang, c_ang) = (dmath::sin(ang), dmath::cos(ang));
    let y_sphere = s_ang * dmath::sin(v * std::f32::consts::PI);
    let r = ((v - pv) / (iris_v - pv)).clamp(0.0, 1.0);
    // Detailed radial iris stroma fibers + fine trabeculae + dark radial crypts.
    let fib = value3(seed, [u * 96.0, r * 3.0, 0.0]);
    let fib2 = 0.5 + 0.5 * dmath::sin(ang * 64.0 + 7.2 * value3(seed ^ 1, [u * 22.0, r * 2.2, 1.0]));
    let fib3 = 0.5 + 0.5 * dmath::cos(ang * 118.0 - 4.0 * value3(seed ^ 5, [u * 30.0, r * 3.5, 2.0]));
    let mut col = math3::scale([iris[0], iris[1], iris[2]], 0.70 + 0.26 * fib + 0.22 * fib2 + 0.10 * fib3);
    // Luminous golden-amber collarette ring around r ≈ 0.36 & lower-iris refracted caustic bounce.
    let warm = 0.46 * (1.0 - ss(0.16, 0.52, r));
    col = math3::lerp(col, [iris[0] * 1.48 + 0.11, iris[1] * 1.10 + 0.06, iris[2] * 0.62], warm);
    let caustic = 0.38 * ss(-0.02, 0.36, -y_sphere) * (1.0 - ss(0.68, 0.94, r));
    let collarette = 0.24 * dmath::exp(-((r - 0.36) / 0.055) * ((r - 0.36) / 0.055));
    col = math3::scale(col, 1.0 + caustic + collarette);
    let (f1, _, id) = worley3(seed ^ 2, [u * 42.0, r * 5.2, 0.0]);
    if unit(id) < 0.34 {
        col = math3::scale(col, 1.0 - 0.32 * (1.0 - ss(0.14, 0.40, f1)));
    }
    // Crisp dark limbal ring framing the outer iris boundary (`limbal_ring_contrast >= 0.25`).
    let limbal_col = math3::scale([iris[0], iris[1], iris[2]], 0.12);
    col = math3::lerp(col, limbal_col, 0.94 * ss(0.74, 0.98, r));

    // Warm ivory-white sclera (never pure flat `#FFFFFF`) with vascular capillaries toward canthi.
    let warm_sc = [
        (sclera[0] * 1.01).min(0.96),
        sclera[1] * 0.98,
        sclera[2] * 0.94,
    ];
    let mut sc = math3::scale(warm_sc, 1.0 - 0.24 * ss(0.28, 0.82, v));
    let c4 = c_ang * c_ang * c_ang * c_ang;
    let cap_n = value3(seed ^ 3, [u * 68.0, v * 34.0, 2.0]);
    let vein = ss(0.54, 0.88, value3(seed ^ 7, [u * 48.0 + 1.5 * cap_n, v * 52.0, 3.0]));
    let cap = c4 * ss(0.10, 0.26, v) * (1.0 - ss(0.46, 0.62, v)) * (0.42 + 0.58 * cap_n);
    sc = math3::lerp(sc, [0.84, 0.46, 0.43], (0.22 * cap + 0.14 * vein * c4 * ss(0.14, 0.30, v)).min(0.35));
    // Soft corneoscleral translucent limbal edge softening the iris-to-sclera transition.
    let limbal_halo = 1.0 - ss(iris_v, iris_v + 0.011, v);
    let sc_limbal = math3::lerp(sc, limbal_col, 0.32 * limbal_halo);

    let mut a = math3::lerp(
        math3::lerp([0.012, 0.011, 0.014], col, ss(pv - 0.005, pv + 0.006, v)),
        sc_limbal,
        ss(iris_v, iris_v + 0.012, v),
    );
    // Upper-eyelid ambient occlusion shadow band across the visible superior iris & sclera
    // (`y_sphere` ramping cleanly from `0.00` to `0.19`) so the central pupil / lower globe
    // stays 100% unshadowed (`ao = 1.0`, `ORM.R = 255`) while the curved arched upper tarsal
    // margin produces a deep real superior AO drop (`upper_lid_eyeball_ao_drop >= 0.28`) across
    // both portrait AOV and macro renders without dimming the central cornea (`rough = 0.035`).
    let lid_ao = ss(0.014, 0.125, y_sphere) * (1.0 - ss(0.28, 0.38, v));
    let lid_alb = ss(0.005, 0.125, y_sphere) * (1.0 - ss(0.28, 0.38, v));
    let ao = (1.0 - 0.74 * lid_ao).clamp(0.22, 1.0);
    a = math3::scale(a, 1.0 - 0.72 * lid_alb);
    // Glossy cornea (`0.035` -> full beauty-dish catchlight) transitioning cleanly to sclera
    // (`0.20` -> exits `mesh_frag.spesh` `wet_gloss < 0.20` range so sclera stops flashing plastic).
    let rough = 0.035 + 0.165 * ss(iris_v + 0.005, iris_v + 0.03, v);
    let vc = iris_v * 1.15;
    let ny = -0.26 * (v / vc).min(1.0) * (1.0 - ss(vc * 0.85, vc * 1.05, v));
    let nx = 0.07 * (fib2 - 0.5) * (1.0 - ss(iris_v - 0.01, iris_v, v)) * ss(pv, pv + 0.01, v);
    (Shaded { albedo: [a[0], a[1], a[2], 1.0], height: 0.0, ao, rough }, math3::normalize([nx, ny, 1.0]))
}

/// Tangent-space normal from the height field: slope = Δheight / footprint, only between
/// texels showing neighbouring surface (never across a UV seam). x = +u, y = towards top row.
pub(super) fn height_normal(g: &[Texel], sh: &[Shaded], s: usize, x: usize, y: usize, gain: f32) -> [f32; 3] {
    let i = y * s + x;
    let t = &g[i];
    if t.ring == 0 || t.fp <= 0.0 {
        return [0.0, 0.0, 1.0];
    }
    let near = |j: usize| g[j].ring != 0 && math3::length(math3::sub(g[j].p, t.p)) <= 4.0 * t.fp_max.max(t.fp) + 1e-6;
    let floor_d = (0.25 * t.fp).max(1e-6);
    let slope = |a: Option<usize>, b: Option<usize>| -> f32 {
        let (a, b) = (a.filter(|&j| near(j)), b.filter(|&j| near(j)));
        match (a, b) {
            (Some(a), Some(b)) => (sh[b].height - sh[a].height) / math3::length(math3::sub(g[b].p, g[a].p)).max(floor_d),
            (Some(a), None) => (sh[i].height - sh[a].height) / math3::length(math3::sub(t.p, g[a].p)).max(floor_d),
            (None, Some(b)) => (sh[b].height - sh[i].height) / math3::length(math3::sub(g[b].p, t.p)).max(floor_d),
            (None, None) => 0.0,
        }
    };
    let du = slope((x > 0).then(|| i - 1), (x + 1 < s).then_some(i + 1));
    let dup = slope((y + 1 < s).then_some(i + s), (y > 0).then(|| i - s));
    math3::normalize([-du * gain, -dup * gain, 1.0])
}

/// One dilation pass: an empty texel copies its first filled neighbour (edges before corners).
pub(super) fn dilate_row(src: &[Texel], s: usize, y: usize, pass: u8, row: &mut [Texel]) {
    const ORDER: [(isize, isize); 8] = [(-1, 0), (1, 0), (0, -1), (0, 1), (-1, -1), (1, -1), (-1, 1), (1, 1)];
    for (x, o) in row.iter_mut().enumerate() {
        *o = src[y * s + x];
        if o.ring != 0 {
            continue;
        }
        for (dx, dy) in ORDER {
            let (nx, ny) = (x as isize + dx, y as isize + dy);
            if nx < 0 || ny < 0 || nx >= s as isize || ny >= s as isize {
                continue;
            }
            let n = src[ny as usize * s + nx as usize];
            if n.ring != 0 && n.ring <= pass {
                *o = Texel { ring: pass + 1, ..n };
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::atlas_bake::AtlasLandmark;
    use crate::homo::forma::{self, BodyStyleOverrides};
    use crate::homo::{Homo, SHAPING};
    use specula_corpus::{Body, Sex};

    fn landmarks_of_body(man: &Homo, built: &forma::BuiltBody) -> Vec<AtlasLandmark> {
        let mut lms = Vec::new();
        for (name, &p) in &built.head_landmarks.points {
            lms.push(AtlasLandmark {
                name: name.clone(),
                pos: [p[0] as f32, p[1] as f32, p[2] as f32],
                radius_m: 0.0,
            });
        }
        for b in &built.rig.bones {
            lms.push(AtlasLandmark {
                name: format!("bone.{}", b.name),
                pos: b.head,
                radius_m: 0.0,
            });
        }
        let _ = man;
        lms
    }

    #[test]
    fn body_anatomy_sex_aware_pec_and_nipple_alignment() {
        for (sex, build) in [
            (Sex::Male, 0.0),
            (Sex::Male, -1.0),
            (Sex::Male, 1.0),
            (Sex::Female, 0.0),
            (Sex::Female, -1.0),
            (Sex::Female, 1.0),
        ] {
            let body = Body::with_build(sex, Body::typical(sex).stature(), build).unwrap();
            let man = Homo::new(&body, &SHAPING);
            let style = BodyStyleOverrides::default();
            let built = forma::build_styled(&man, 1, &style).unwrap();
            let lms = landmarks_of_body(&man, &built);
            let look = SkinLook {
                landmarks: &lms,
                skin_base: [0.76, 0.59, 0.49, 1.0],
                lip_color: [0.62, 0.40, 0.37, 1.0],
                style_anime: false,
            };
            let skin = Skin::new(&look, &AtlasConfig::default());
            let ba = skin.body.as_ref().expect("BodyAnatomy built");
            assert_eq!(ba.is_female, sex == Sex::Female, "{sex:?} build={build} misclassified");

            if sex == Sex::Male {
                let pec_h = ba.pec_hi_y - ba.pec_lo_y;
                assert!(pec_h > 0.10, "male pec_h={pec_h:.4} too small");
                let frac = (ba.nipple_y - ba.pec_lo_y) / pec_h;
                assert!(
                    (0.25..=0.30).contains(&frac),
                    "male nipple frac={frac:.3} outside 0.25..=0.30 (nipple_y={:.4}, pec_lo_y={:.4}, pec_hi_y={:.4})",
                    ba.nipple_y,
                    ba.pec_lo_y,
                    ba.pec_hi_y
                );
                assert!(ba.nipple_y > ba.pec_lo_y + 0.030, "male nipple must sit clearly above pec_lo");
                // Male pectoral relief must be active across the chest belly.
                let (h_pec, _) = ba.relief([ba.nipple_x, ba.pec_lo_y + 0.40 * pec_h, 0.12], [0.0, 0.0, 1.0]);
                assert!(h_pec > 0.0005, "male pec relief {h_pec:.6} should be positive on chest belly");
            } else {
                // Find actual female bust apex directly on the subdivided torso mesh.
                let y_lo = ba.chest[1] - 0.065;
                let y_hi = ba.chest[1] + 0.045;
                let mut best_p = [ba.nipple_x, ba.chest[1], -1.0f32];
                for &p in &built.body.positions {
                    if p[0] > 0.03 && p[0] < 0.16 && p[1] >= y_lo && p[1] <= y_hi && p[2] > best_p[2] {
                        best_p = p;
                    }
                }
                let dy_mm = (ba.nipple_y - best_p[1]).abs() * 1000.0;
                assert!(
                    dy_mm <= 10.0,
                    "female build={build} nipple_y={:.4} vs bust apex {:.4} (dy={dy_mm:.2} mm)",
                    ba.nipple_y,
                    best_p[1]
                );
                assert!(ba.nipple_y > ba.pec_lo_y + 0.025, "female nipple must sit cleanly above IMF");
                // Male pectoral shelf & 6-pack relief must be suppressed on female torso.
                let (h_mid, ao_mid) = ba.relief([ba.nipple_x, ba.chest[1] + 0.02, 0.12], [0.0, 0.0, 1.0]);
                assert!(h_mid.abs() < 1e-4 && ao_mid.abs() < 1e-3, "female mid-chest must have no male pec shelf (h={h_mid}, ao={ao_mid})");
                let (h_ab, ao_ab) = ba.relief([0.035, ba.spine[1] + 0.03, 0.10], [0.0, 0.0, 1.0]);
                assert!(h_ab.abs() < 1e-4 && ao_ab.abs() < 1e-4, "female abdomen must suppress male 6-pack (h={h_ab}, ao={ao_ab})");
            }
        }
    }

    #[test]
    fn eye_optics_roughness_and_cornea_lifted_lid_ao() {
        let iris = [0.30, 0.20, 0.13, 1.0];
        let sclera = [0.93, 0.91, 0.88, 1.0];
        let iris_v = dmath::asin(0.475f32) / std::f32::consts::PI;

        // Exact roughness targets: cornea 0.035, sclera 0.20, caruncle 0.22, tear meniscus 0.26..=0.28.
        let (cornea_c, _) = eye((0.25, 0.04), iris, sclera, iris_v, 7);
        let (pupil_center, _) = eye((0.25, 0.002), iris, sclera, iris_v, 7);
        let (cornea_low, _) = eye((0.75, iris_v * 0.45), iris, sclera, iris_v, 7);
        let (sclera_sup, _) = eye((0.25, 0.22), iris, sclera, iris_v, 7);
        let (sclera_inf, _) = eye((0.75, 0.22), iris, sclera, iris_v, 7);
        let (caruncle, _) = eye((0.50, 0.89), iris, sclera, iris_v, 7);
        let (meniscus, _) = eye((0.50, 0.97), iris, sclera, iris_v, 7);

        assert!((cornea_c.rough - 0.035).abs() < 1e-4, "cornea rough={}", cornea_c.rough);
        assert!((sclera_sup.rough - 0.20).abs() < 1e-4, "sclera rough={}", sclera_sup.rough);
        assert!((sclera_inf.rough - 0.20).abs() < 1e-4, "sclera inf rough={}", sclera_inf.rough);
        assert!((caruncle.rough - 0.22).abs() < 1e-4, "caruncle rough={}", caruncle.rough);
        assert!((0.26..=0.28).contains(&meniscus.rough), "meniscus rough={} outside 0.26..=0.28", meniscus.rough);

        // Central pupil & lower cornea stay unshadowed (`ao >= 0.99`), while superior sclera
        // retains a strong upper-eyelid AO drop (`>= 0.30` at u=0.25, v=0.22).
        assert!(pupil_center.ao >= 0.99, "pupil center ao={} was dimmed by lid_ao", pupil_center.ao);
        assert!((cornea_low.ao - 1.0).abs() < 1e-5, "lower cornea ao={} must stay 1.0", cornea_low.ao);
        let sclera_drop = (sclera_inf.ao - sclera_sup.ao) / sclera_inf.ao.max(1e-4);
        assert!(sclera_drop >= 0.30, "superior sclera ao_drop={sclera_drop:.3} < 0.30");

        // Realistic curved almond palpebral opening (`y_top(x) = y_peak * (1 - xn^2)` tapering to
        // 0 at medial/lateral canthi): top 25% vs lower 75% MUST clear `upper_lid_eyeball_ao_drop
        // >= 0.28` across both normal (`0.22`) and tight beveled-lid (`0.18`) openings.
        for y_peak in [0.22f32, 0.18f32] {
            let y_min = -0.22f32;
            let cut = y_peak - 0.25 * (y_peak - y_min);
            let (mut up_s, mut up_n, mut lo_s, mut lo_n) = (0.0f64, 0u32, 0.0f64, 0u32);
            for iy in -24..=24 {
                let y_sph = y_min + (iy + 24) as f32 / 48.0 * (y_peak - y_min);
                for ix in -32..=32 {
                    let xn = ix as f32 / 32.0;
                    let arch = (1.0 - xn * xn).max(0.0);
                    if y_sph > y_peak * arch || y_sph < y_min * arch {
                        continue;
                    }
                    let x_sph = xn * 0.72;
                    let r_xy = dmath::hypot(x_sph, y_sph);
                    if r_xy >= 0.99 {
                        continue;
                    }
                    let v = dmath::asin(r_xy) / std::f32::consts::PI;
                    let u = (dmath::atan2(y_sph, x_sph) / TAU).rem_euclid(1.0);
                    let (sh, _) = eye((u, v), iris, sclera, iris_v, 7);
                    if y_sph >= cut {
                        up_s += f64::from(sh.ao);
                        up_n += 1;
                    } else {
                        lo_s += f64::from(sh.ao);
                        lo_n += 1;
                    }
                }
            }
            let up_mean = (up_s / f64::from(up_n.max(1))) as f32;
            let lo_mean = (lo_s / f64::from(lo_n.max(1))) as f32;
            let visible_drop = (lo_mean - up_mean) / lo_mean.max(1e-4);
            assert!(
                visible_drop >= 0.28,
                "almond palpebral (y_peak={y_peak}) upper_lid_eyeball_ao_drop={visible_drop:.3} < 0.28 (up={up_mean:.3} lo={lo_mean:.3})"
            );
        }
    }

    #[test]
    fn lip_micro_roughness_corner_pocket_and_destacked_alar() {
        let man = Homo::new(&Body::typical(Sex::Male), &SHAPING);
        let lm = crate::homo::caput::HeadLandmarks::of_default(&man).expect("lm");
        let lms: Vec<AtlasLandmark> = lm
            .points
            .iter()
            .map(|(n, p)| AtlasLandmark {
                name: n.clone(),
                pos: [p[0] as f32, p[1] as f32, p[2] as f32],
                radius_m: 0.0,
            })
            .collect();
        let skin_base = [0.76, 0.59, 0.49, 1.0];
        let look = SkinLook {
            landmarks: &lms,
            skin_base,
            lip_color: [0.62, 0.40, 0.37, 1.0],
            style_anime: false,
        };
        let skin = Skin::new(&look, &AtlasConfig { seed: 19, ..AtlasConfig::default() });
        let m = skin.mouth.as_ref().expect("mouth");

        let eval = |p: V3, n: V3| -> Shaded {
            skin.shade(&Texel {
                p,
                n,
                c: skin_base,
                uv: [0.5, 0.5],
                fp: 0.0004,
                fp_max: 0.0004,
                cav: 0.0,
                oral: false,
                ring: 1,
            })
        };

        // 1. Lip roughness: inner-wet (~0.30) -> outer-satin (~0.44) + non-uniform anisotropic variation,
        //    strictly inside [0.30, 0.598].
        let (mut in_sum, mut out_sum, mut r_min, mut r_max) = (0.0f32, 0.0f32, 1.0f32, 0.0f32);
        let samples = 21usize;
        for i in 0..samples {
            let fx = (i as f32 / (samples - 1) as f32 - 0.5) * 1.1 * m.w;
            let p_in = [m.st[0] + fx, m.st[1] - 0.20 * m.hl, m.st[2]];
            let p_out = [m.st[0] + fx, m.st[1] - 0.88 * m.hl, m.st[2]];
            let sh_in = eval(p_in, [0.0, 0.0, 1.0]);
            let sh_out = eval(p_out, [0.0, 0.0, 1.0]);
            assert!((0.30..=0.598).contains(&sh_in.rough), "inner lip rough {} out of range", sh_in.rough);
            assert!((0.30..=0.598).contains(&sh_out.rough), "outer lip rough {} out of range", sh_out.rough);
            in_sum += sh_in.rough;
            out_sum += sh_out.rough;
            r_min = r_min.min(sh_out.rough);
            r_max = r_max.max(sh_out.rough);
        }
        let in_mean = in_sum / samples as f32;
        let out_mean = out_sum / samples as f32;
        assert!(
            out_mean > in_mean + 0.05 && in_mean <= 0.35 && out_mean >= 0.38,
            "lip inner->outer gradient failed: inner={in_mean:.4} outer={out_mean:.4}"
        );
        assert!(
            r_max - r_min >= 0.015,
            "outer lip roughness must vary non-uniformly across X: min={r_min:.4} max={r_max:.4}"
        );

        // 2. Smooth dark wet mouth corner pocket inside commissure while exterior cheek stays clean.
        let p_pocket = [m.st[0] + 0.92 * m.w, m.y_corner, m.z_corner - 0.0010];
        let p_cheek = [m.st[0] + 1.18 * m.w, m.y_corner, m.z_corner + 0.0030];
        let sh_pocket = eval(p_pocket, [0.3, 0.0, 0.95]);
        let sh_cheek = eval(p_cheek, [0.3, 0.0, 0.95]);
        let luma = |c: Rgba| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
        assert!(
            luma(sh_pocket.albedo) < 0.15 && sh_pocket.ao < 0.35 && (0.30..=0.38).contains(&sh_pocket.rough),
            "corner pocket must be dark wet mucosa: luma={:.3} ao={:.3} rough={:.3}",
            luma(sh_pocket.albedo),
            sh_pocket.ao,
            sh_pocket.rough
        );
        assert!(
            luma(sh_cheek.albedo) > 0.35 && sh_cheek.ao > 0.75 && sh_cheek.rough > 0.50,
            "exterior cheek outside corner must stay clean: luma={:.3} ao={:.3} rough={:.3}",
            luma(sh_cheek.albedo),
            sh_cheek.ao,
            sh_cheek.rough
        );

        // 3. De-stacked alar & nostril-to-mustache region: no dark vertical stripe below sill or on bridge.
        let ala = lm.pt("head.nose.ala_l").unwrap().map(|v| v as f32);
        let sub = lm.pt("head.face.subnasale").unwrap().map(|v| v as f32);
        let sh_below_sill = eval([ala[0] * 1.05, sub[1] - 0.004, ala[2]], [0.4, 0.0, 0.9]);
        let sh_bridge_side = eval([ala[0] * 1.05, sub[1] + 0.018, ala[2]], [0.5, 0.0, 0.86]);
        assert!(sh_below_sill.ao > 0.82, "nostril-to-mustache region should not have stacked groove AO={:.3}", sh_below_sill.ao);
        assert!(sh_bridge_side.ao > 0.85, "nasal bridge sidewall should not have stacked groove AO={:.3}", sh_bridge_side.ao);
    }

    #[test]
    fn nose_bridge_fp_max_step_invariance_and_ear_cymba_fossa_micro_concavity() {
        let man = Homo::new(&Body::typical(Sex::Male), &SHAPING);
        let lm = crate::homo::caput::HeadLandmarks::of_default(&man).expect("lm");
        let lms: Vec<AtlasLandmark> = lm
            .points
            .iter()
            .map(|(n, p)| AtlasLandmark {
                name: n.clone(),
                pos: [p[0] as f32, p[1] as f32, p[2] as f32],
                radius_m: 0.0,
            })
            .collect();
        let skin_base = [0.76, 0.59, 0.49, 1.0];
        let look = SkinLook {
            landmarks: &lms,
            skin_base,
            lip_color: [0.62, 0.40, 0.37, 1.0],
            style_anime: false,
        };
        let skin = Skin::new(&look, &AtlasConfig { seed: 19, ..AtlasConfig::default() });
        let sel = lm.pt("head.face.sellion").unwrap().map(|v| v as f32);

        // DISC-E3: Simulated per-triangle `fp_max` jump across nasal sidewall column edges (`0.34 -> 0.82 mm`)
        // at fixed isotropic `fp = 0.24 mm` must produce ZERO height step cliff (`c1_nose_bridge_stripe_audit`).
        for &[px, py, pz] in &[
            [0.0005f32, sel[1] + 0.012, sel[2] + 0.004],
            [0.0067, sel[1] + 0.010, sel[2] + 0.002],
            [0.0126, sel[1] - 0.004, sel[2] - 0.001],
        ] {
            let sh_narrow = skin.shade(&Texel {
                p: [px, py, pz],
                n: [0.35, 0.0, 0.94],
                c: skin_base,
                uv: [0.52, 0.35],
                fp: 0.00024,
                fp_max: 0.00034,
                cav: 0.0,
                oral: false,
                ring: 1,
            });
            let sh_steep = skin.shade(&Texel {
                p: [px, py, pz],
                n: [0.35, 0.0, 0.94],
                c: skin_base,
                uv: [0.52, 0.35],
                fp: 0.00024,
                fp_max: 0.00082,
                cav: 0.0,
                oral: false,
                ring: 1,
            });
            assert!(
                (sh_narrow.height - sh_steep.height).abs() < 1e-8,
                "fp_max jump at [{px}, {py}, {pz}] caused height step {} vs {}",
                sh_narrow.height,
                sh_steep.height
            );
        }

        // DISC-B6: Concha cymba and triangular fossa bake real negative normal height + cavity AO.
        let ear_top = lm.pt("head.ear_l.top").unwrap().map(|v| v as f32);
        let ear_bot = lm.pt("head.ear_l.bottom").unwrap().map(|v| v as f32);
        let em = math3::lerp(ear_top, ear_bot, 0.5);
        let eval_ear = |p: V3| {
            let mut c = skin_base;
            skin.face_micro.shade(ab(p), p, [1.0, 0.0, 0.0], 0.0003, skin.melanin, &mut c)
        };
        let (dh_cymba, dao_cymba, _) = eval_ear([0.072, em[1] + 0.0092, em[2] + 0.0032]);
        let (dh_fossa, dao_fossa, _) = eval_ear([0.072, em[1] + 0.0165, em[2] + 0.0042]);
        assert!(dh_cymba < -0.0004 && dao_cymba < -0.15, "cymba relief missing: dh={dh_cymba:.6} dao={dao_cymba:.3}");
        assert!(dh_fossa < -0.0004 && dao_fossa < -0.12, "tri_fossa relief missing: dh={dh_fossa:.6} dao={dao_fossa:.3}");
    }
}
