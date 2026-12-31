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
    glabella: Option<V3>,
    vertex: Option<V3>,
    trichion: Option<V3>,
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
            glabella: pt("head.face.glabella"),
            vertex: pt("head.vertex").or_else(|| pt("head.face.vertex")),
            trichion: pt("head.hair.trichion"),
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

    /// Smooth damping mask (`0..1`) over the upper nasal bridge & medial canthus border
    /// (`|x| <= eye_in + 4 mm`, `y ∈ [tip .. sellion + 14 mm]`) so steep vertex-concavity AO
    /// transitions (`t.cav`) at `eye_in` never paint a vertical dark baked-AO stripe along the
    /// nasal sidewall while real eyelid/socket and nostril occlusion remain intact.
    pub(super) fn nasal_bridge_cav_damp(&self, q: V3) -> f32 {
        let (Some(ei), Some(sel), Some(tip)) = (self.eye_in, self.sellion, self.nose_tip) else {
            return 0.0;
        };
        let s = (self.h / 0.12).clamp(0.4, 2.5);
        let x_m = 1.0 - ss(ei[0] + 0.001 * s, ei[0] + 0.008 * s, q[0]);
        let y_m = ss(tip[1] - 0.002 * s, tip[1] + 0.006 * s, q[1])
            * (1.0 - ss(sel[1] + 0.008 * s, sel[1] + 0.018 * s, q[1]));
        let z_m = ss(ei[2] - 0.014 * s, ei[2] - 0.002 * s, q[2]);
        x_m * y_m * z_m
    }

    /// Evaluates high-resolution facial micro-relief `(dh_m, dao, open_floor)` on mirrored `(q, n)`,
    /// modulating `a` with Fitzpatrick-aware 3-zone dermal chromatics and feathered cheek stubble.
    /// `open_floor` preserves high ORM openness/translucency on thin exposed anatomy (ears, nasal
    /// alae, eyelid margins) while deep anatomical creases stay cleanly occluded.
    pub(super) fn shade(&self, q: V3, p_world: V3, n: V3, fp: f32, melanin: f32, a: &mut Rgba) -> (f32, f32, f32) {
        let s = (self.h / 0.12).clamp(0.4, 2.5);
        // Dermal hemoglobin/vascular visibility scales gracefully across Fitzpatrick I–VI so both
        // light and melanin-rich skin stay alive without turning chalky, orange, or ashy.
        let hb_vis = (1.0 - 0.52 * melanin).clamp(0.38, 1.0);
        let mut dh = 0.0f32;
        let mut dao = 0.0f32;
        let mut open_floor = 0.0f32;

        // 1. Arc-aligned supratarsal crease & lower pretarsal groove normal + AO tracking the 3D
        //    concentric curved eyelids (`sigma_arc = 1.8 mm`, `dh = -0.35 mm`, `dao = -0.18`),
        //    eliminating the old flat horizontal smudges (`sigma = 5.2 / 14 mm`).
        if let (Some(ei), Some(eo), Some(eu), Some(el)) = (self.eye_in, self.eye_out, self.eye_up, self.eye_lo) {
            let span_x = (eo[0] - ei[0]).max(0.015 * s);
            let tx = (q[0] - ei[0]) / span_x;
            if (-0.15..=1.15).contains(&tx) && q[2] > ei[2] - 0.016 * s {
                let tc = tx.clamp(0.0, 1.0);
                let arch = 4.0 * tc * (1.0 - tc);
                let arch_p = arch.max(0.0).sqrt();
                let y_canth_mid = 0.5 * (ei[1] + eo[1]);
                let y_lid_up = ei[1] * (1.0 - tc) + eo[1] * tc + (eu[1] - y_canth_mid) * arch_p;
                // Concentric arc-aligned supratarsal crease (`eye_sulcus` ~5.5 mm above upper lash).
                let y_crease = y_lid_up + (0.0055 * s) * (0.35 + 0.65 * arch_p);
                let d_arch_dx = (2.0 * (1.0 - 2.0 * tc)) / (span_x * arch_p.max(0.28));
                let slope_up = (eo[1] - ei[1]) / span_x + ((eu[1] - y_canth_mid) + 0.0036 * s) * d_arch_dx;
                let d_arc_up = (q[1] - y_crease) / (1.0 + slope_up * slope_up).sqrt();
                let edge_fade = ss(0.06, 0.22, tx) * (1.0 - ss(0.76, 0.94, tx));
                let du_c = d_arc_up / (0.0024 * s);
                let crease = dmath::exp(-(du_c * du_c)) * edge_fade;
                dh -= 0.00022 * s * crease;
                dao -= 0.16 * crease;
                a[0] *= 1.0 - 0.018 * crease;
                a[1] *= 1.0 - 0.022 * crease;
                a[2] *= 1.0 - 0.022 * crease;
                // Crisp lash-root occlusion along the curved upper palpebral margin.
                let lash_fade = ss(0.04, 0.16, tx) * (1.0 - ss(0.76, 0.92, tx));
                let dy_lash = (q[1] - y_lid_up) / (0.0012 * s);
                let lash = dmath::exp(-(dy_lash * dy_lash)) * lash_fade;
                a[0] *= 1.0 - 0.09 * lash;
                a[1] *= 1.0 - 0.11 * lash;
                a[2] *= 1.0 - 0.12 * lash;
                dao -= 0.10 * lash;
                // Arc-aligned lower pretarsal groove below the convex lower orbicularis roll
                // (de-stacked so 3D `rete.rs` lid cushion + micro-relief never form a horizontal under-eye smudge band).
                let y_lid_lo = ei[1] * (1.0 - tc) + eo[1] * tc + (el[1] - y_canth_mid) * arch_p;
                let y_lo_groove = y_lid_lo - (0.0038 * s) * (0.55 + 0.45 * arch_p);
                let slope_lo = (eo[1] - ei[1]) / span_x + ((el[1] - y_canth_mid) - 0.0017 * s) * d_arch_dx;
                let d_arc_lo = (q[1] - y_lo_groove) / (1.0 + slope_lo * slope_lo).sqrt();
                let dl_c = d_arc_lo / (0.0020 * s);
                let lo_fold = dmath::exp(-(dl_c * dl_c)) * edge_fade;
                dh -= 0.00014 * s * lo_fold;
                dao -= 0.055 * lo_fold;
                // Preserve thin central pretarsal eyelid margin openness outside lash root & crease trough.
                let lid_center = dmath::exp(-(((q[1] - 0.5 * (y_lid_up + y_crease)) / (0.0028 * s)) * ((q[1] - 0.5 * (y_lid_up + y_crease)) / (0.0028 * s))))
                    * ss(0.10, 0.24, tx)
                    * (1.0 - ss(0.56, 0.74, tx));
                let lid_thin = ss(0.24, 0.68, lid_center) * (1.0 - ss(0.35, 0.80, crease.max(lash)));
                open_floor = open_floor.max(0.84 * lid_thin);
                // Delicate oblique medial tear-trough vascular undertone (strictly medial, zero horizontal under-eye band).
                let y_tear_arc = y_lo_groove - (0.0022 + 0.0038 * tc) * s;
                let dy_tear = (q[1] - y_tear_arc) / (0.0028 * s * (1.0 + slope_lo * slope_lo).sqrt());
                let tear_hollow = dmath::exp(-(dy_tear * dy_tear)) * ss(0.04, 0.18, tx) * (1.0 - ss(0.22, 0.58, tx));
                let tear_cool = 0.020 * hb_vis * tear_hollow;
                a[0] *= 1.0 - tear_cool;
                a[1] *= 1.0 - 0.55 * tear_cool;
                a[2] *= 1.0 + 0.35 * tear_cool;
            }
        }

        // 2. Sheet 06: Subtle de-stacked alar-cheek crease pocket + shadowed oval nostril openings
        //    (8.5 x 12 mm) + subtle warm nasal/ear subsurface translucency (strictly gated above
        //    nostril sill & below upper nasal sidewall so zero dark vertical stripe climbs the nose
        //    bridge or cuts down into the upper lip/mustache).
        if let (Some(sel), Some(tip), Some(ala), Some(sub)) = (self.sellion, self.nose_tip, self.nose_ala, self.subnasale) {
            if q[1] >= sub[1] - 0.006 * s && q[1] <= sel[1] + 0.005 * s && q[0] <= ala[0] * 1.45 && q[2] > ala[2] - 0.015 * s {
                // De-stacked micro-accent strictly inside the alar-cheek crease pocket (above
                // nostril sill and below upper nasal sidewall; complements 3D `rete.rs` + `face.rs`).
                let alar_y_gate = ss(sub[1] + 0.0008 * s, sub[1] + 0.0038 * s, q[1])
                    * (1.0 - ss(sub[1] + 0.0085 * s, sub[1] + 0.0125 * s, q[1]));
                let da_x = (q[0] - ala[0] * 1.10) / (0.0028 * s);
                let da_y = (q[1] - (sub[1] + 0.0050 * s)) / (0.0036 * s);
                let alar = dmath::exp(-(da_x * da_x + da_y * da_y)) * alar_y_gate;
                dh -= 0.00055 * s * alar;
                dao -= 0.11 * alar;
                // Recessed shadowed oval nostril opening on the underside of the nose.
                let under_nose = ss(-0.15, -0.68, n[1]);
                if under_nose > 0.01 {
                    let nx_c = 0.0076 * s;
                    let nz_c = sub[2] + 0.0042 * s;
                    let dnx = (q[0] - nx_c) / (0.0038 * s);
                    let dnz = (q[2] - nz_c) / (0.0050 * s);
                    let dny = (q[1] - (sub[1] + 0.0010 * s)) / (0.0055 * s);
                    let naris = dmath::exp(-(dnx * dnx + dnz * dnz + dny * dny)) * under_nose * ss(0.0018 * s, 0.0045 * s, q[0]);
                    if naris > 0.01 {
                        a[0] *= 1.0 - 0.76 * naris;
                        a[1] *= 1.0 - 0.82 * naris;
                        a[2] *= 1.0 - 0.84 * naris;
                        dh -= 0.0021 * s * naris;
                        dao -= 0.72 * naris;
                    }
                }
                // Warm nasal bridge, tip & alar rim capillary translucency (Skin Zones Sheet: 2.8 mm thin skin).
                let tip_d = math3::length(math3::sub(q, tip)) / (0.014 * s);
                let ala_d = math3::length(math3::sub(q, ala)) / (0.011 * s);
                let ala_glow = dmath::exp(-(ala_d * ala_d));
                let bridge_x = q[0] / (0.010 * s);
                let bridge_y = ss(tip[1], tip[1] + 0.006 * s, q[1]) * (1.0 - ss(sel[1] - 0.004 * s, sel[1] + 0.004 * s, q[1]));
                let bridge_glow = dmath::exp(-(bridge_x * bridge_x)) * bridge_y;
                let nose_sss = dmath::exp(-(tip_d * tip_d)).max(ala_glow).max(0.65 * bridge_glow);
                a[0] = (a[0] * (1.0 + 0.082 * hb_vis * nose_sss)).clamp(0.0, 1.0);
                a[1] = (a[1] * (1.0 - 0.012 * hb_vis * nose_sss)).clamp(0.0, 1.0);
                a[2] = (a[2] * (1.0 - 0.042 * hb_vis * nose_sss)).clamp(0.0, 1.0);
                // Outward-facing thin nasal ala wing stays open for SSS while deep alar crease & naris stay occluded.
                let ala_open = ss(0.20, 0.65, ala_glow) * ss(-0.10, 0.25, n[1]) * (1.0 - ss(0.55, 0.90, alar));
                open_floor = open_floor.max(0.88 * ala_open);
            }
        }
        // Auricular Reference Sheets + Skin SSS Map: warm 4.5 mm ear-helix & lobule subsurface
        // translucency + crisp Hero pinna micro-relief (rolled helix crest, recessed scapha groove,
        // raised Y-shaped antihelix ridge, deepened conchal bowl & external auditory meatus).
        if let Some(em) = self.ear_mid {
            let de = math3::length(math3::sub(q, em)) / (0.032 * s);
            if de < 1.35 {
                let ear_w = dmath::exp(-(de * de)) * ss(0.052 * s, 0.070 * s, q[0]);
                // Local pinna coordinates relative to `ear_mid`: `dy` up (+superior), `dz` forward (+anterior).
                let dy = (q[1] - em[1]) / (0.028 * s);
                let dz = (q[2] - em[2]) / (0.017 * s);
                let r_pinna = (dy * dy + dz * dz).sqrt();
                let lat_env = ss(0.056 * s, 0.068 * s, q[0]);
                // Natural warm hemoglobin translucency on thin outer helix & lobule (never dark muddy red).
                let rim_sss = ear_w * ss(0.068 * s, 0.088 * s, q[0]);
                a[0] = (a[0] * (1.0 + (0.11 * ear_w + 0.05 * rim_sss) * hb_vis)).clamp(0.0, 1.0);
                a[1] = (a[1] * (1.0 + 0.03 * ear_w * hb_vis)).clamp(0.0, 1.0);
                a[2] = (a[2] * (1.0 - 0.03 * ear_w * hb_vis)).clamp(0.0, 1.0);
                // Rolled outer helix crest (`r_pinna ≈ 0.88`, superior/posterior rim).
                let post_sup = ss(-0.35, 0.15, dy) * (1.0 - ss(0.45, 0.95, dz));
                let helix_band = dmath::exp(-(((r_pinna - 0.90) / 0.16) * ((r_pinna - 0.90) / 0.16))) * post_sup * lat_env;
                dh += 0.00055 * s * helix_band;
                // Recessed scapha trough running concentrically just inside the superior/posterior helix rim.
                let scapha = dmath::exp(-(((r_pinna - 0.68) / 0.13) * ((r_pinna - 0.68) / 0.13)))
                    * post_sup
                    * lat_env
                    * (1.0 - ss(0.080 * s, 0.090 * s, q[0]));
                dh -= 0.00095 * s * scapha;
                dao -= 0.24 * scapha;
                // Raised curved antihelix ridge + bifurcated Y-crura framing the triangular fossa.
                let antihelix = dmath::exp(-(((r_pinna - 0.46) / 0.14) * ((r_pinna - 0.46) / 0.14)))
                    * ss(-0.55, 0.10, dy)
                    * (1.0 - ss(0.35, 0.85, dz))
                    * lat_env;
                dh += 0.00075 * s * antihelix;
                // Triangular fossa micro-concavity nestled between superior & inferior antihelix crura (`DISC-B6`).
                let dtf_y = (q[1] - (em[1] + 0.0165 * s)) / (0.0052 * s);
                let dtf_z = (q[2] - (em[2] + 0.0042 * s)) / (0.0054 * s);
                let tri_fossa = dmath::exp(-(dtf_y * dtf_y + dtf_z * dtf_z)) * lat_env * (1.0 - ss(0.079 * s, 0.089 * s, q[0]));
                dh -= 0.00092 * s * tri_fossa;
                dao -= 0.24 * tri_fossa;
                // Superior concha cymba pocket tucked above the crus helicis (`DISC-B6`).
                let dcy_y = (q[1] - (em[1] + 0.0092 * s)) / (0.0048 * s);
                let dcy_z = (q[2] - (em[2] + 0.0032 * s)) / (0.0060 * s);
                let cymba = dmath::exp(-(dcy_y * dcy_y + dcy_z * dcy_z)) * lat_env * (1.0 - ss(0.078 * s, 0.088 * s, q[0]));
                dh -= 0.00118 * s * cymba;
                dao -= 0.30 * cymba;
                // Deepened cavum conchae bowl & external auditory meatus shadow anterior-inferior to ear_mid.
                let dc_y = (q[1] - (em[1] - 0.003 * s)) / (0.011 * s);
                let dc_z = (q[2] - (em[2] + 0.004 * s)) / (0.008 * s);
                let concha = dmath::exp(-(dc_y * dc_y + dc_z * dc_z)) * lat_env * (1.0 - ss(0.078 * s, 0.088 * s, q[0]));
                let bowl_occ = concha.max(0.70 * cymba);
                dh -= 0.00175 * s * concha;
                dao -= 0.46 * concha;
                a[0] *= 1.0 - 0.07 * bowl_occ;
                a[1] *= 1.0 - 0.09 * bowl_occ;
                a[2] *= 1.0 - 0.09 * bowl_occ;
                // Keep thin outer ear helix & lobule open in ORM.R (`sk.thickness`) outside concha/cymba/fossa.
                let ear_pocket = concha.max(0.85 * cymba).max(0.75 * tri_fossa);
                let ear_thin = ss(0.15, 0.55, ear_w) * (1.0 - ss(0.25, 0.75, ear_pocket));
                open_floor = open_floor.max(0.90 * ear_thin);
            }
        }

        // 3. Sheet 07: 11.5 mm philtrum twin ridges & hollow + 6.0 mm mentolabial sulcus + recessed
        //    bilateral modiolus mouth-corner AO pits + submental neck-jaw crease AO.
        if let (Some(sub), Some(ul), Some(ll), Some(sublab)) = (self.subnasale, self.upper_lip, self.lower_lip, self.sublabiale) {
            if q[1] >= ul[1] - 0.001 * s && q[1] <= sub[1] + 0.002 * s && q[0] <= 0.016 * s && q[2] > sub[2] - 0.012 * s {
                let py = ss(ul[1], ul[1] + 0.0028 * s, q[1]) * (1.0 - ss(sub[1] - 0.0028 * s, sub[1], q[1]));
                let dimple = dmath::exp(-((q[0] / (0.0032 * s)) * (q[0] / (0.0032 * s)))) * py;
                let rx_p = (q[0] - 0.0056 * s) / (0.0020 * s);
                let rx_m = (q[0] + 0.0056 * s) / (0.0020 * s);
                let ridge = (dmath::exp(-(rx_p * rx_p)) + dmath::exp(-(rx_m * rx_m))) * py;
                dh += (0.00075 * ridge - 0.00085 * dimple) * s;
                dao -= 0.14 * dimple;
            }
            if q[1] <= ll[1] && q[1] >= sublab[1] - 0.010 * s && q[0] <= 0.028 * s && q[2] > sublab[2] - 0.015 * s {
                let mx = dmath::exp(-((q[0] / (0.017 * s)) * (q[0] / (0.017 * s))));
                let my = dmath::exp(-(((q[1] - sublab[1]) / (0.0048 * s)) * ((q[1] - sublab[1]) / (0.0048 * s))));
                let mento = mx * my;
                dh -= 0.00060 * s * mento;
                dao -= 0.11 * mento;
            }
        }
        // Soft bilateral modiolus corner shading framing closed & smiling lips organically.
        if let Some(mc) = self.mouth_corner {
            let dmx = (q[0] - (mc[0] + 0.0010 * s)) / (0.0050 * s);
            let dmy = (q[1] - (mc[1] - 0.0005 * s)) / (0.0045 * s);
            let dmz = (q[2] - mc[2]) / (0.011 * s);
            let modiolus = dmath::exp(-(dmx * dmx + dmy * dmy + dmz * dmz));
            if modiolus > 0.01 {
                dh -= 0.00050 * s * modiolus;
                dao -= 0.16 * modiolus;
                a[0] *= 1.0 - 0.045 * modiolus;
                a[1] *= 1.0 - 0.050 * modiolus;
                a[2] *= 1.0 - 0.045 * modiolus;
            }
        }
        // Submental / neck-jaw crease AO strictly along the downward-facing mandibular underside.
        if let (Some(men), Some(gon)) = (self.menton, self.gonion) {
            let under_jaw = ss(-0.18, -0.62, n[1]);
            if under_jaw > 0.01 && q[1] <= gon[1] + 0.008 * s && q[1] >= men[1] - 0.032 * s {
                let t_jaw = (q[0] / gon[0].max(0.03 * s)).clamp(0.0, 1.0);
                let y_jaw = men[1] * (1.0 - t_jaw) + (gon[1] - 0.006 * s) * t_jaw;
                let dy = (q[1] - (y_jaw - 0.006 * s)) / (0.012 * s);
                let jaw_ao = dmath::exp(-(dy * dy)) * under_jaw * (1.0 - ss(gon[0] * 0.92, gon[0] * 1.18, q[0]));
                dao -= 0.24 * jaw_ao;
            }
        }

        // 4. Sheet 02: Soft youthful athletic submalar plane transition (never gaunt/dark).
        if let (Some(ch), Some(gon), Some(st)) = (self.cheek, self.gonion, self.stomion) {
            if q[1] >= gon[1] - 0.025 * s && q[1] <= ch[1] + 0.015 * s && q[2] > gon[2] - 0.025 * s {
                let y_h = st[1] + 0.42 * (ch[1] - st[1]);
                let x_h = 0.55 * ch[0] + 0.45 * gon[0];
                let bx = (q[0] - x_h) / (0.024 * s);
                let by = (q[1] - y_h) / (0.021 * s);
                let buccal = dmath::exp(-(bx * bx + by * by)) * ss(0.026 * s, 0.044 * s, q[0]);
                dh -= 0.00030 * s * buccal;
                dao -= 0.030 * buccal;
            }
        }

        // 4b. Forehead supraorbital ridge, AU4 glabellar vertical crease priming (8 mm spacing),
        //     temporal plane, feathered eyebrow-arch skin-base (20 mm glabella gap, 52 mm span),
        //     and 4.5 mm hairline / 18–22 mm temple-to-sideburn vellus root fade.
        if let (Some(sel), Some(eo), Some(eu)) = (self.sellion, self.eye_out, self.eye_up) {
            if q[1] >= sel[1] - 0.024 * s && q[1] <= sel[1] + 0.125 * s && q[2] > sel[2] - 0.105 * s {
                let fy = (q[1] - (sel[1] + 0.018 * s)) / (0.014 * s);
                let fx_p = (q[0] - 0.62 * eo[0]) / (0.026 * s);
                let fx_m = (q[0] + 0.62 * eo[0]) / (0.026 * s);
                let brow_arch = (dmath::exp(-(fx_p * fx_p)) + dmath::exp(-(fx_m * fx_m))) * dmath::exp(-(fy * fy)) / 1.09;
                // Broad, soft glabella plane (no static rest-pose vertical AU4 groove at x = ±4 mm,
                // eliminating vertical normal-map-delta stripes over the nasal bridge/glabella!).
                let glab = dmath::exp(-((q[0] / (0.014 * s)) * (q[0] / (0.014 * s)) + ((q[1] - (sel[1] + 0.014 * s)) / (0.014 * s)) * ((q[1] - (sel[1] + 0.014 * s)) / (0.014 * s))));
                let temple = dmath::exp(-(((q[0] - (eo[0] + 0.018 * s)) / (0.016 * s)) * ((q[0] - (eo[0] + 0.018 * s)) / (0.016 * s)) + ((q[1] - (sel[1] + 0.032 * s)) / (0.022 * s)) * ((q[1] - (sel[1] + 0.032 * s)) / (0.022 * s))));
                dh += (0.00022 * brow_arch - 0.00012 * glab - 0.00055 * temple) * s;
                dao -= 0.025 * glab + 0.08 * temple;
                // Do NOT paint a static dark brow bar onto the upper eyelid (`eu + 10.2 mm`):
                // real 3D eyebrow hair (`PART_BROWS`) sits above the supraorbital ridge and moves
                // dynamically with AU1/AU2/AU4, whereas a static painted stripe beneath it creates
                // an uncanny double-eyelid / double-eyebrow illusion in rest & surprise expressions!
                let _ = eu;

                // Anchor scalp-root micro-follicle fade right AT `y_trich - 0.003 * s` with a soft
                // 10.5 mm (`9–12 mm`) directional baby-hair gradient (`k_hl = 0.38`) blending forehead
                // skin seamlessly into the 3D frontal hair roots without an abrupt contrast cliff.
                let y_trich = if let Some(tr) = self.trichion {
                    tr[1]
                } else if let (Some(gl), Some(vt)) = (self.glabella, self.vertex) {
                    gl[1] + 0.39 * (vt[1] - gl[1])
                } else if let Some(gl) = self.glabella {
                    gl[1] + 0.052 * s
                } else {
                    sel[1] + 0.060 * s
                };
                let hl_wave = fbm3(self.seed ^ 0x7c31, math3::scale(p_world, 1.0 / (0.016 * s)), 2) * (0.0020 * s);
                let y_hl = y_trich - 0.0030 * s - 0.0020 * s * ss(0.038 * s, 0.066 * s, q[0]) + hl_wave;
                let front_hl = ss(y_hl - 0.0020 * s, y_hl + 0.0085 * s, q[1])
                    * ss(sel[2] - 0.105 * s, sel[2] - 0.062 * s, q[2]);
                let fol_vis = (0.64 + 0.36 * (1.0 - melanin)).clamp(0.60, 1.0);
                if front_hl > 0.004 {
                    let cell_x = (0.00075 * s).max(1.5 * fp);
                    let cell_y = (0.0055 * s).max(2.0 * fp);
                    let (f1, _, _) = worley3(
                        self.seed ^ 0x3a91,
                        [p_world[0] / cell_x, p_world[1] / cell_y, p_world[2] / cell_x],
                    );
                    let wisp_fine = 1.0 - ss(0.12, 0.56, f1);
                    let wisp_tuft = 0.5
                        + 0.5
                            * fbm3(
                                self.seed ^ 0x51a7,
                                [p_world[0] / (0.0032 * s), p_world[1] / (0.011 * s), p_world[2] / (0.0032 * s)],
                                2,
                            );
                    let strand_mod = (0.76 + 0.24 * wisp_fine) * (0.90 + 0.16 * wisp_tuft);
                    let k_hl = (0.20 * fol_vis * front_hl * strand_mod).clamp(0.0, 0.20);
                    a[0] *= 1.0 - k_hl * 0.82;
                    a[1] *= 1.0 - k_hl * 0.92;
                    a[2] *= 1.0 - k_hl;
                    dao -= 0.06 * front_hl;
                    dh += 0.000028 * s * front_hl * (wisp_fine - 0.45);
                }
                if self.stubble > 0.001 {
                    let side_fade = ss(eo[0] + 0.010 * s, eo[0] + 0.028 * s, q[0])
                        * ss(sel[1] - 0.032 * s, sel[1] + 0.008 * s, q[1])
                        * (1.0 - ss(sel[2] - 0.036 * s, sel[2] - 0.002 * s, q[2]));
                    if side_fade > 0.01 {
                        let cell = (0.0010 * s).max(1.6 * fp);
                        let (f1, _, _) = worley3(self.seed ^ 0x3a95, math3::scale(p_world, 1.0 / cell));
                        let strand = 0.45 + 0.55 * (1.0 - ss(0.16, 0.56, f1));
                        let k = 0.22 * self.stubble * fol_vis * (side_fade * side_fade) * strand;
                        a[0] *= 1.0 - k * 0.86;
                        a[1] *= 1.0 - k * 0.92;
                        a[2] *= 1.0 - k;
                        dao -= 0.05 * side_fade * side_fade;
                    }
                }
            }
        }

        // 5. Living 3-zone physiological facial chromatics (scaled across Fitzpatrick I–VI):
        //    - Upper third (forehead, temples, brow ridge): cooler golden-ochre bony undertone
        //      + albedo-only 2.5 cm dermal melanin mottle (zero lumpy bump height!).
        //    - Middle third (malar cheek apples, nasal bridge/tip, ear helix/lobe, upper-lip
        //      vermilion halo): warm capillary hemoglobin rosiness (`cheek_vs_forehead_redness_delta > 0`).
        //    - Lower third (jawline, chin, perioral): subtle cool slate/olive vascular undertone.
        let mut upper_w = 0.0f32;
        if let (Some(sel), Some(sub), Some(men)) = (self.sellion, self.subnasale, self.menton) {
            if q[1] >= men[1] - 0.030 * s && q[1] <= sel[1] + 0.115 * s && q[2] > sel[2] - 0.095 * s {
                // Wide 52 mm smooth transitions across brow/nose/subnasale eliminate any visible
                // horizontal forehead-to-cheek albedo band while preserving subtle living 3-zone
                // facial chromaticity (`cheek_vs_forehead_redness_delta > 0`, warm forehead > jaw).
                upper_w = ss(sel[1] - 0.010 * s, sel[1] + 0.042 * s, q[1]);
                let mid_band = ss(sub[1] - 0.024 * s, sub[1] + 0.018 * s, q[1])
                    * (1.0 - ss(sel[1] - 0.008 * s, sel[1] + 0.040 * s, q[1]));
                let malar = self.cheek.map_or(0.0, |ch| {
                    let dx = (q[0] - ch[0]) / (0.034 * s);
                    let dy = (q[1] - ch[1]) / (0.028 * s);
                    let dz = (q[2] - ch[2]) / (0.036 * s);
                    dmath::exp(-(dx * dx + dy * dy + dz * dz))
                });
                let mid_w = (mid_band + 0.45 * malar).min(1.20);
                let lower_w = 1.0 - ss(sub[1] - 0.030 * s, sub[1] + 0.014 * s, q[1]);
                // Upper bony forehead & temples: subtle golden-ochre warmth without a value cliff
                // against the midface so the face reads as ONE continuous living human skin.
                a[0] *= 1.0 - 0.012 * hb_vis * upper_w;
                a[1] *= 1.0 + 0.014 * hb_vis * upper_w;
                a[2] *= 1.0 - 0.056 * hb_vis * upper_w;
                // Vascular midface (malar apples, cheeks, nose): soft natural capillary rosiness.
                a[0] *= 1.0 + 0.044 * hb_vis * mid_w;
                a[1] *= 1.0 - 0.020 * hb_vis * mid_w;
                a[2] *= 1.0 - 0.026 * hb_vis * mid_w;
                // Lower third (jawline, chin, perioral): subtle cool slate/olive vascular undertone.
                a[0] *= 1.0 - 0.048 * hb_vis * lower_w;
                a[1] *= 1.0 - 0.008 * hb_vis * lower_w;
                a[2] *= 1.0 + 0.032 * hb_vis * lower_w;
            }
        }
        // Subtle warm capillary halo right above the upper-lip vermilion border.
        if let (Some(ul), Some(mc)) = (self.upper_lip, self.mouth_corner) {
            if q[2] > ul[2] - 0.020 * s && (q[1] - ul[1]).abs() < 0.018 * s && q[0] < mc[0] * 1.45 {
                let ux = q[0] / (mc[0] * 1.12).max(0.016 * s);
                let uy = (q[1] - (ul[1] + 0.0025 * s)) / (0.0055 * s);
                let uz = (q[2] - ul[2]) / (0.014 * s);
                let hw = 0.065 * hb_vis * dmath::exp(-(ux * ux * 0.9 + uy * uy + uz * uz));
                a[0] *= 1.0 + hw;
                a[1] *= 1.0 - 0.42 * hw;
                a[2] *= 1.0 - 0.48 * hw;
            }
        }
        // Low-frequency dermal melanin mottle (2.5 cm scale, purely albedo — zero `dh` bump height!)
        // + fine pore grain breaks up flat uniform forehead/cheek shading across all Fitzpatrick tones.
        let mel_mottle = fbm3(self.seed ^ 0x4b2f, math3::scale(p_world, 1.0 / (0.025 * s)), 2);
        let mel_amp = (0.026 + 0.020 * upper_w) * (0.75 + 0.25 * melanin);
        a[0] = (a[0] * (1.0 + 0.55 * mel_amp * mel_mottle)).clamp(0.0, 1.0);
        a[1] = (a[1] * (1.0 + 0.85 * mel_amp * mel_mottle)).clamp(0.0, 1.0);
        a[2] = (a[2] * (1.0 + 1.15 * mel_amp * mel_mottle)).clamp(0.0, 1.0);

        let macro_var = fbm3(self.seed ^ 0x19a3, math3::scale(p_world, 1.0 / 0.045), 2);
        let micro_var = fbm3(self.seed ^ 0x71c5, math3::scale(p_world, 1.0 / 0.012), 2);
        let pore_scale = 0.0024 * s;
        let aa_grain = 1.0 - ss(0.80 * pore_scale, 1.60 * pore_scale, fp);
        let dermal_grain = fbm3(self.seed ^ 0x3d8b, math3::scale(p_world, 1.0 / pore_scale), 2) * aa_grain;
        let warm = (0.018 * macro_var + 0.016 * micro_var + 0.015 * dermal_grain) * (0.65 + 0.35 * hb_vis);
        a[0] = (a[0] * (1.0 + warm)).clamp(0.0, 1.0);
        a[1] = (a[1] * (1.0 + 0.48 * warm)).clamp(0.0, 1.0);
        a[2] = (a[2] * (1.0 - 0.12 * warm)).clamp(0.0, 1.0);
        // Pure isotropic dermal micro-grain normal relief (zero periodic horizontal forehead waves).
        dh += 0.000058 * s * dermal_grain;
        dao -= 0.020 * dermal_grain.max(0.0);

        // 6. Sheets 08 & 12: Organic feathered facial beard-stubble / follicle shadow along the 28°
        //    cheek line, sideburns, upper lip, soul patch, jawline, chin, and submental neckline,
        //    with scattered dermal follicles feathering 10–14 mm past the cheek beard line.
        if self.stubble > 0.001 {
            if let (Some(sub), Some(st), Some(mc), Some(ll), Some(men), Some(gon)) =
                (self.subnasale, self.stomion, self.mouth_corner, self.lower_lip, self.menton, self.gonion)
            {
                let ear_y = self.ear_mid.map_or(sub[1] + 0.012 * s, |e| e[1] + 0.014 * s);
                if q[1] >= men[1] - 0.030 * s && q[1] <= ear_y + 0.024 * s && q[2] > gon[2] - 0.030 * s {
                    // Organic multi-scale meandering 28° cheek-line boundary descending from sideburn
                    // to mouth corner with wide soft-feathered albedo falloff (zero hard painted edge).
                    let t_side = ((q[0] - mc[0]) / (gon[0] - mc[0]).max(0.02 * s)).clamp(0.0, 1.0);
                    let line_jitter = (fbm3(self.seed ^ 0x6f29, math3::scale(p_world, 1.0 / (0.022 * s)), 2) * 0.0030
                        + fbm3(self.seed ^ 0x9d43, math3::scale(p_world, 1.0 / (0.009 * s)), 2) * 0.0014)
                        * s;
                    let y_line = (mc[1] + 0.004 * s) * (1.0 - t_side) + ear_y * t_side + line_jitter;
                    // Wide C1/C2-feathered core-to-cheek gradient (22 mm core taper + 22 mm sparse
                    // dermal follicle feather up to ~16 mm past `y_line`) eliminates any hard cheek step.
                    let below_core = 1.0 - ss(y_line - 0.015 * s, y_line + 0.007 * s, q[1]);
                    let below_feather = 1.0 - ss(y_line - 0.006 * s, y_line + 0.016 * s, q[1]);
                    let neck_jitter = fbm3(self.seed ^ 0x2c71, math3::scale(p_world, 1.0 / (0.020 * s)), 2) * (0.0035 * s);
                    let above_neck = ss(men[1] - 0.026 * s + neck_jitter, men[1] - 0.004 * s + neck_jitter, q[1]);
                    let front_of_ear = ss(gon[2] - 0.024 * s, gon[2] + 0.012 * s, q[2]);
                    let core_lower = below_core * above_neck * front_of_ear;
                    let feather_lower = below_feather * above_neck * front_of_ear;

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

                    let core_mask = (core_lower * mouth_clear).max(must_zone).max(soul_zone).clamp(0.0, 1.0);
                    let feather_mask = (feather_lower * mouth_clear).max(must_zone).max(soul_zone).clamp(0.0, 1.0);
                    if feather_mask > 0.005 {
                        // Fine follicle stipple (0.75 mm Worley cells, anti-aliased against texel footprint).
                        let cell = (0.00075 * s).max(1.6 * fp);
                        let (f1, _, id) = worley3(self.seed ^ 0x5b1d, math3::scale(p_world, 1.0 / cell));
                        let dot = 1.0 - ss(0.18, 0.62, f1);
                        // Smooth organic density ramp: dense inside core beard, vanishing smoothly
                        // to scattered dermal follicles across the outer cheek feather band (zero hard edge).
                        let cell_u = ((id >> 8) as f32) * (1.0 / 16_777_216.0);
                        let core_soft = core_mask * core_mask * (3.0 - 2.0 * core_mask);
                        let falloff = feather_mask * feather_mask;
                        let density = ((0.10 + 0.90 * feather_mask) * ss(0.0, 0.22, feather_mask)).clamp(0.0, 1.0);
                        let sparse = ss(cell_u - 0.12, cell_u + 0.12, density);
                        let wash = 0.36 * core_soft + 0.095 * (1.0 - core_soft) * falloff;
                        let stipple = 0.42
                            * dot
                            * sparse
                            * (core_soft + (1.0 - core_soft) * feather_mask * (0.45 + 0.55 * feather_mask));
                        let cover = self.stubble * (wash + stipple).clamp(0.0, 1.0);
                        let fol_vis = (0.58 + 0.42 * (1.0 - melanin)).clamp(0.55, 1.0);
                        // Realistic dark-brown/cool-slate follicle shadow tint (never harsh black).
                        let dark_r = 1.0 - 0.50 * fol_vis * cover;
                        let dark_g = 1.0 - 0.56 * fol_vis * cover;
                        let dark_b = 1.0 - 0.60 * fol_vis * cover;
                        a[0] *= dark_r;
                        a[1] *= dark_g;
                        a[2] *= dark_b;
                        dh += 0.00018 * s * cover * dot * (0.5 + 0.5 * n[2].abs());
                        dao -= 0.14 * cover;
                    }
                }
            }
        }

        (dh, dao, open_floor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_landmarks() -> Vec<AtlasLandmark> {
        let mk = |name: &str, pos: V3| AtlasLandmark { name: name.to_owned(), pos, radius_m: 0.0 };
        vec![
            mk("head.eye_l.inner", [0.017, 0.025, 0.088]),
            mk("head.eye_l.outer", [0.047, 0.026, 0.075]),
            mk("head.eye_l.upper", [0.032, 0.031, 0.087]),
            mk("head.eye_l.lower", [0.032, 0.020, 0.086]),
            mk("head.face.sellion", [0.0, 0.026, 0.095]),
            mk("head.nose.tip", [0.0, -0.008, 0.118]),
            mk("head.nose.ala_l", [0.018, -0.014, 0.096]),
            mk("head.face.subnasale", [0.0, -0.018, 0.098]),
            mk("head.mouth.upper_mid", [0.0, -0.032, 0.098]),
            mk("head.mouth.lower_mid", [0.0, -0.046, 0.095]),
            mk("head.mouth.stomion", [0.0, -0.038, 0.097]),
            mk("head.mouth.corner_l", [0.026, -0.038, 0.086]),
            mk("head.mouth.sublabiale", [0.0, -0.056, 0.091]),
            mk("head.face.menton", [0.0, -0.082, 0.078]),
            mk("head.jaw.gonion_l", [0.058, -0.054, 0.022]),
            mk("head.cheek_l.apex", [0.044, -0.002, 0.084]),
            mk("head.ear_l.top", [0.076, 0.030, 0.002]),
            mk("head.ear_l.bottom", [0.074, -0.030, 0.004]),
        ]
    }

    fn redness_rg(c: Rgba) -> f32 {
        (c[0] - c[1]) / (c[0] + c[1] + c[2]).max(1e-5)
    }

    fn warmth_rb(c: Rgba) -> f32 {
        (c[0] - c[2]) / (c[0] + c[1] + c[2]).max(1e-5)
    }

    #[test]
    fn three_zone_chromatics_hold_for_light_and_dark_fitzpatrick() {
        let fm = FaceMicro::new(&sample_landmarks(), 0.12, 0.0, 17);
        for (label, base) in [("fitzpatrick_2", [0.80f32, 0.62, 0.52, 1.0]), ("fitzpatrick_6", [0.28, 0.19, 0.14, 1.0])] {
            let melanin = (1.0 - (0.2126 * base[0] + 0.7152 * base[1] + 0.0722 * base[2])).clamp(0.0, 1.0);
            let eval = |p: V3| {
                let mut c = base;
                fm.shade(ab(p), p, [0.0, 0.0, 1.0], 0.0005, melanin, &mut c);
                c
            };
            let forehead = eval([0.012, 0.068, 0.090]);
            let cheek = eval([0.044, -0.002, 0.084]);
            let jaw = eval([0.032, -0.064, 0.070]);
            assert!(
                redness_rg(cheek) > redness_rg(forehead) + 0.015,
                "{label}: cheek redness {:.4} must exceed forehead {:.4}",
                redness_rg(cheek),
                redness_rg(forehead)
            );
            assert!(
                warmth_rb(forehead) > warmth_rb(jaw) + 0.012,
                "{label}: forehead warmth {:.4} must exceed jaw {:.4}",
                warmth_rb(forehead),
                warmth_rb(jaw)
            );
            assert!(jaw[0] > jaw[1] && jaw[1] > jaw[2], "{label}: jaw must stay natural warm umber, got {jaw:?}");
        }
    }

    #[test]
    fn cheek_stubble_feathers_smoothly_10_to_14mm_past_line_and_open_floor_preserves_thin_anatomy() {
        let lms = sample_landmarks();
        let bare = FaceMicro::new(&lms, 0.12, 0.0, 23);
        let stub = FaceMicro::new(&lms, 0.12, 0.85, 23);
        let base = [0.80, 0.62, 0.52, 1.0];
        let melanin = 0.35;
        let mean_drop = |dy_above_line: f32| -> f32 {
            let mut sum = 0.0f32;
            let n = 16;
            for i in 0..n {
                let x = 0.034 + (i as f32) * 0.0012;
                let t = ((x - 0.026) / (0.058 - 0.026)).clamp(0.0, 1.0);
                let y_line = (-0.038 + 0.004) * (1.0 - t) + (0.0 + 0.014) * t;
                let p = [x, y_line + dy_above_line, 0.062];
                let (mut a0, mut a1) = (base, base);
                bare.shade(ab(p), p, [0.4, 0.0, 0.9], 0.0004, melanin, &mut a0);
                stub.shade(ab(p), p, [0.4, 0.0, 0.9], 0.0004, melanin, &mut a1);
                sum += a0[0] - a1[0];
            }
            sum / n as f32
        };
        let core = mean_drop(-0.012);
        let feather = mean_drop(0.007);
        let clean = mean_drop(0.022);
        assert!(core > 0.12 && feather > 0.004 && feather < core * 0.55 && clean.abs() < 1e-6, "core={core:.4} feather={feather:.4} clean={clean:.4}");

        let (mut c_ear, mut c_naris, mut c_ala) = (base, base, base);
        let (_, _, ear_open) = bare.shade([0.078, 0.014, -0.006], [0.078, 0.014, -0.006], [1.0, 0.0, 0.0], 0.0004, melanin, &mut c_ear);
        let (_, dao_naris, naris_open) = bare.shade([0.0076, -0.017, 0.102], [0.0076, -0.017, 0.102], [0.0, -0.9, 0.2], 0.0004, melanin, &mut c_naris);
        let (_, _, ala_open) = bare.shade([0.017, -0.012, 0.098], [0.017, -0.012, 0.098], [0.8, 0.3, 0.5], 0.0004, melanin, &mut c_ala);
        assert!(ear_open > 0.75 && ala_open > 0.70, "thin ear/ala must preserve openness: ear={ear_open:.3} ala={ala_open:.3}");
        assert!(naris_open < 0.10 && dao_naris < -0.40, "recessed naris must keep deep AO: open={naris_open:.3} dao={dao_naris:.3}");
    }

    #[test]
    fn feathered_cheek_stubble_ramp_is_monotonic_and_destacked_alar_stays_in_pocket() {
        let lms = sample_landmarks();
        let bare = FaceMicro::new(&lms, 0.12, 0.0, 29);
        let stub = FaceMicro::new(&lms, 0.12, 0.85, 29);
        let base = [0.80, 0.62, 0.52, 1.0];
        let melanin = 0.35;

        let mean_drop = |dy_above_line: f32| -> f32 {
            let mut sum = 0.0f32;
            let n = 20;
            for i in 0..n {
                let x = 0.032 + (i as f32) * 0.0012;
                let t = ((x - 0.026) / (0.058 - 0.026)).clamp(0.0, 1.0);
                let y_line = (-0.038 + 0.004) * (1.0 - t) + (0.0 + 0.014) * t;
                let p = [x, y_line + dy_above_line, 0.062];
                let (mut a0, mut a1) = (base, base);
                bare.shade(ab(p), p, [0.4, 0.0, 0.9], 0.0004, melanin, &mut a0);
                stub.shade(ab(p), p, [0.4, 0.0, 0.9], 0.0004, melanin, &mut a1);
                sum += a0[0] - a1[0];
            }
            sum / n as f32
        };

        let stations = [-0.012f32, -0.005, 0.000, 0.004, 0.008, 0.014, 0.022];
        let drops: Vec<f32> = stations.iter().map(|&dy| mean_drop(dy)).collect();
        for w in drops.windows(2) {
            assert!(w[0] >= w[1], "cheek stubble ramp must decay monotonically: {drops:?}");
        }
        // No abrupt cliff between adjacent 4-7 mm stations across the cheek boundary.
        let max_step = drops.windows(2).map(|w| w[0] - w[1]).fold(0.0f32, f32::max);
        assert!(
            drops[0] > 0.12 && drops[4] > 0.003 && drops[6].abs() < 1e-6 && max_step < drops[0] * 0.50,
            "stubble ramp must be softly feathered without a cliff: drops={drops:?} max_step={max_step:.4}"
        );

        // De-stacked alar crease: mild pocket at sub+5mm, zero dark stripe below sill or up bridge.
        let mut c0 = base;
        let (dh_pkt, dao_pkt, _) = bare.shade([0.018 * 1.10, -0.018 + 0.005, 0.096], [0.018 * 1.10, -0.018 + 0.005, 0.096], [0.5, 0.0, 0.86], 0.0004, melanin, &mut c0);
        let mut c1 = base;
        let (_, dao_sill, _) = bare.shade([0.018 * 1.10, -0.018 - 0.003, 0.096], [0.018 * 1.10, -0.018 - 0.003, 0.096], [0.5, 0.0, 0.86], 0.0004, melanin, &mut c1);
        let mut c2 = base;
        let (_, dao_side, _) = bare.shade([0.018 * 1.10, -0.018 + 0.016, 0.096], [0.018 * 1.10, -0.018 + 0.016, 0.096], [0.5, 0.0, 0.86], 0.0004, melanin, &mut c2);
        assert!(
            (-0.0008..=-0.0002).contains(&dh_pkt) && (-0.16..=-0.05).contains(&dao_pkt),
            "alar pocket should stay gentle and de-stacked: dh={dh_pkt:.6} dao={dao_pkt:.4}"
        );
        assert!(dao_sill > -0.05 && dao_side > -0.05, "no stacked alar stripe below sill or on bridge: sill={dao_sill:.4} side={dao_side:.4}");
    }
}
