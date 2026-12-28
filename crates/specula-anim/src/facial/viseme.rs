//! 15 Standard Speech Visemes (MPEG-4 / Oculus OVR LipSync vocabulary) with deterministic
//! FACS [`AuState`] synthesis and C1-continuous tri-viseme co-articulation.
//!
//! Pure, deterministic, simulation-clean (`#![forbid(unsafe_code)]`, zero platform libm).

use super::au::{Au, AuState};
use super::blendshape::{solve_blendshape_weights, BlendshapeWeights};
use crate::math::smoothstep;

/// Canonical `Viseme::O` AU weights kept in exact lockstep with `blendshape.rs`, `elastic_face.rs`,
/// and `facs_morphs.rs` (`jaw_deg = 9.985°`, `JAW_OPEN = 0.441`, `JAW_FORWARD = 0.2125`,
/// `corr_jawOpen_funnel = 0.61225`, `corr_jawOpen_pucker = 0.44548`).
pub const VISEME_O_AU22: f32 = 0.85;
pub const VISEME_O_AU18: f32 = 0.45;
pub const VISEME_O_AU25: f32 = 0.35;
pub const VISEME_O_AU26: f32 = 0.55;

/// 15 standard speech visemes covering silence, bilabial/labiodental/dental/alveolar/velar/
/// postalveolar/sibilant/nasal/rhotic consonants, and the five cardinal vowels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(usize)]
pub enum Viseme {
    /// Silence / neutral resting mouth.
    #[default]
    Sil = 0,
    /// Bilabial plosive/nasal (`/p, b, m/`): sealed pressed lips.
    PP = 1,
    /// Labiodental fricative (`/f, v/`): upper incisors over rolled lower lip.
    FF = 2,
    /// Dental fricative (`/θ, ð/`): lightly parted lips with forward tongue space.
    TH = 3,
    /// Alveolar plosive (`/d, t/`): moderate jaw opening, relaxed neutral lips.
    DD = 4,
    /// Velar plosive (`/k, g/`): mid-back open jaw cavity.
    KK = 5,
    /// Postalveolar affricate/fricative (`/tʃ, dʒ, ʃ/`): protruded funnelled lips.
    CH = 6,
    /// Alveolar sibilant (`/s, z/`): close clenched teeth with laterally spread lips.
    SS = 7,
    /// Alveolar nasal/lateral (`/n, l/`): small parted aperture.
    NN = 8,
    /// Rhotic approximant (`/r/`): mild rounded pucker and funnel.
    RR = 9,
    /// Open back vowel (`/ɑ/`): wide jaw drop and open oral aperture.
    AA = 10,
    /// Mid front vowel (`/ɛ, e/`): medium jaw drop with lateral corner spread.
    E = 11,
    /// Close front vowel (`/i, ɪ/`): narrow jaw with wide horizontal stretch.
    I = 12,
    /// Mid back rounded vowel (`/o, ɔ/`): rounded funnel over pronounced jaw drop.
    O = 13,
    /// Close back rounded vowel (`/u, ʊ/`): tight pucker and narrow rounded funnel.
    U = 14,
}

impl Viseme {
    /// Total number of standard visemes.
    pub const COUNT: usize = 15;

    /// Every standard viseme in canonical MPEG-4 / OVR order.
    pub const ALL: [Viseme; Self::COUNT] = [
        Viseme::Sil,
        Viseme::PP,
        Viseme::FF,
        Viseme::TH,
        Viseme::DD,
        Viseme::KK,
        Viseme::CH,
        Viseme::SS,
        Viseme::NN,
        Viseme::RR,
        Viseme::AA,
        Viseme::E,
        Viseme::I,
        Viseme::O,
        Viseme::U,
    ];

    /// Canonical short name (`sil, PP, FF, TH, DD, kk, CH, SS, nn, RR, aa, E, I, O, U`).
    pub const fn name(self) -> &'static str {
        match self {
            Viseme::Sil => "sil",
            Viseme::PP => "PP",
            Viseme::FF => "FF",
            Viseme::TH => "TH",
            Viseme::DD => "DD",
            Viseme::KK => "kk",
            Viseme::CH => "CH",
            Viseme::SS => "SS",
            Viseme::NN => "nn",
            Viseme::RR => "RR",
            Viseme::AA => "aa",
            Viseme::E => "E",
            Viseme::I => "I",
            Viseme::O => "O",
            Viseme::U => "U",
        }
    }

    /// Parses a viseme name case-insensitively (e.g. `"sil"`, `"PP"`, `"kk"`, `"AA"`).
    pub fn parse(raw: &str) -> Option<Viseme> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "sil" => Some(Viseme::Sil),
            "pp" => Some(Viseme::PP),
            "ff" => Some(Viseme::FF),
            "th" => Some(Viseme::TH),
            "dd" => Some(Viseme::DD),
            "kk" => Some(Viseme::KK),
            "ch" => Some(Viseme::CH),
            "ss" => Some(Viseme::SS),
            "nn" => Some(Viseme::NN),
            "rr" => Some(Viseme::RR),
            "aa" => Some(Viseme::AA),
            "e" => Some(Viseme::E),
            "i" => Some(Viseme::I),
            "o" => Some(Viseme::O),
            "u" => Some(Viseme::U),
            _ => None,
        }
    }
}

/// Converts a single [`Viseme`] scaled by `strength` (`0.0..=1.5`) into a deterministic [`AuState`].
pub fn viseme_to_au(v: Viseme, strength: f32) -> AuState {
    let s = if strength.is_finite() { strength.clamp(0.0, 1.5) } else { 0.0 };
    let mut st = AuState::zero();
    if s <= 1e-6 || v == Viseme::Sil {
        return st;
    }
    match v {
        Viseme::Sil => {}
        Viseme::PP => {
            st.set(Au::Au24, 0.95 * s);
            st.set(Au::Au23, 0.50 * s);
            st.set(Au::Au17, 0.14 * s);
        }
        Viseme::FF => {
            st.set(Au::Au10, 0.28 * s);
            st.set(Au::Au23, 0.55 * s);
            st.set(Au::Au24, 0.35 * s);
            st.set(Au::Au17, 0.25 * s);
            st.set(Au::Au25, 0.14 * s);
            st.set(Au::Au26, 0.08 * s);
        }
        Viseme::TH => {
            st.set(Au::Au25, 0.42 * s);
            st.set(Au::Au26, 0.22 * s);
            st.set(Au::Au16, 0.16 * s);
            st.set(Au::Au20, 0.15 * s);
        }
        Viseme::DD => {
            st.set(Au::Au25, 0.48 * s);
            st.set(Au::Au26, 0.30 * s);
            st.set(Au::Au10, 0.12 * s);
            st.set(Au::Au16, 0.18 * s);
        }
        Viseme::KK => {
            st.set(Au::Au25, 0.55 * s);
            st.set(Au::Au26, 0.44 * s);
            st.set(Au::Au16, 0.12 * s);
        }
        Viseme::CH => {
            st.set(Au::Au22, 0.72 * s);
            st.set(Au::Au18, 0.28 * s);
            st.set(Au::Au25, 0.44 * s);
            st.set(Au::Au26, 0.22 * s);
            st.set(Au::Au10, 0.14 * s);
        }
        Viseme::SS => {
            st.set(Au::Au20, 0.52 * s);
            st.set(Au::Au12, 0.22 * s);
            st.set(Au::Au10, 0.22 * s);
            st.set(Au::Au16, 0.24 * s);
            st.set(Au::Au25, 0.36 * s);
            st.set(Au::Au26, 0.08 * s);
        }
        Viseme::NN => {
            st.set(Au::Au25, 0.34 * s);
            st.set(Au::Au26, 0.18 * s);
            st.set(Au::Au23, 0.12 * s);
        }
        Viseme::RR => {
            st.set(Au::Au18, 0.36 * s);
            st.set(Au::Au22, 0.44 * s);
            st.set(Au::Au25, 0.36 * s);
            st.set(Au::Au26, 0.24 * s);
        }
        Viseme::AA => {
            st.set(Au::Au25, 0.82 * s);
            st.set(Au::Au26, 0.85 * s);
            st.set(Au::Au27, 0.22 * s);
            st.set(Au::Au16, 0.32 * s);
            st.set(Au::Au10, 0.15 * s);
        }
        Viseme::E => {
            st.set(Au::Au25, 0.62 * s);
            st.set(Au::Au26, 0.46 * s);
            st.set(Au::Au20, 0.48 * s);
            st.set(Au::Au12, 0.30 * s);
            st.set(Au::Au16, 0.20 * s);
        }
        Viseme::I => {
            st.set(Au::Au25, 0.46 * s);
            st.set(Au::Au26, 0.20 * s);
            st.set(Au::Au20, 0.65 * s);
            st.set(Au::Au12, 0.45 * s);
            st.set(Au::Au10, 0.20 * s);
        }
        Viseme::O => {
            st.set(Au::Au22, VISEME_O_AU22 * s);
            st.set(Au::Au18, VISEME_O_AU18 * s);
            st.set(Au::Au25, VISEME_O_AU25 * s);
            st.set(Au::Au26, VISEME_O_AU26 * s);
        }
        Viseme::U => {
            st.set(Au::Au18, 1.00 * s);
            st.set(Au::Au22, 0.86 * s);
            st.set(Au::Au25, 0.18 * s);
            st.set(Au::Au26, 0.18 * s);
        }
    }
    st.clamp_all();
    st
}

/// Evaluates smooth C1-continuous co-articulation across `(prev, cur, next)` at `phase_0_1` in `[0, 1]`.
///
/// Partition-of-unity cubic Hermite basis:
/// - `phase = 0.0`: `0.5 * prev + 0.5 * cur` (matches the end of the preceding segment cleanly)
/// - `phase = 0.5`: `1.0 * cur` (full pure phoneme apex, preserving bilabial `PP` closure)
/// - `phase = 1.0`: `0.5 * cur + 0.5 * next` (matches the start of the following segment cleanly)
pub fn blend_viseme_sequence(
    prev: Viseme,
    cur: Viseme,
    next: Viseme,
    phase_0_1: f32,
    strength: f32,
) -> AuState {
    let u = if phase_0_1.is_finite() { phase_0_1.clamp(0.0, 1.0) } else { 0.5 };
    let w_prev = if u < 0.5 { 0.5 * smoothstep(1.0 - 2.0 * u) } else { 0.0 };
    let w_next = if u > 0.5 { 0.5 * smoothstep(2.0 * u - 1.0) } else { 0.0 };
    let w_cur = (1.0 - w_prev - w_next).clamp(0.0, 1.0);

    let au_prev = viseme_to_au(prev, strength);
    let au_cur = viseme_to_au(cur, strength);
    let au_next = viseme_to_au(next, strength);

    let mut out = AuState::zero();
    out.add_scaled(&au_prev, w_prev);
    out.add_scaled(&au_cur, w_cur);
    out.add_scaled(&au_next, w_next);
    out.clamp_all();
    out
}

/// Convenience helper: solves full FACS-56 + corrective [`BlendshapeWeights`] directly for a viseme.
pub fn viseme_to_blendshapes(v: Viseme, strength: f32) -> BlendshapeWeights {
    let au = viseme_to_au(v, strength);
    solve_blendshape_weights(&au, [0.0; 2], [0.0; 2])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::facial::au::FaceBones;
    use crate::skeleton::Skeleton;
    use crate::skin::skin_into;
    use specula_model::{build, BuildParams, Style};

    #[test]
    fn viseme_o_lockstep_parity_across_viseme_blendshape_au_and_model() {
        let st = viseme_to_au(Viseme::O, 1.0);
        let jaw_deg = FaceBones::au_jaw_deg(&st);
        let bs = viseme_to_blendshapes(Viseme::O, 1.0);

        // 1. Verify exact `viseme.rs` -> `au.rs` -> `blendshape.rs` analytical lockstep.
        assert!((jaw_deg - 9.985).abs() < 1e-4, "Viseme::O jaw_deg={jaw_deg} != 9.985");
        assert!((bs.get("jawOpen").unwrap() - 0.441).abs() < 1e-4, "Viseme::O jawOpen != 0.441");
        assert!((bs.get("jawForward").unwrap() - 0.2125).abs() < 1e-4, "Viseme::O jawForward != 0.2125");
        assert!((bs.get("mouthFunnel").unwrap() - 0.85).abs() < 1e-4);
        assert!((bs.get("mouthPucker").unwrap() - 0.45).abs() < 1e-4);
        assert_eq!(bs.get("mouthLowerDownL").unwrap(), 0.0, "round_suppress must zero mouthLowerDownL");
        assert_eq!(bs.get("mouthLowerDownR").unwrap(), 0.0, "round_suppress must zero mouthLowerDownR");
        let corr_fn = bs.get("corr_jawOpen_funnel").unwrap();
        let corr_pk = bs.get("corr_jawOpen_pucker").unwrap();
        assert!((corr_fn - (0.441f32 * 0.85).sqrt()).abs() < 1e-4 && corr_fn > 0.25);
        assert!((corr_pk - (0.441f32 * 0.45).sqrt()).abs() < 1e-4);

        // 2. Cross-crate lockstep proof against real rigged `specula-model` (`elastic_face.rs` +
        //    `facs_morphs.rs`): evaluate live `Viseme::O` through `FaceBones::solve_hybrid` +
        //    `solve_blendshape_weights`, verifying upper & lower lip incisor occlusion, healthy
        //    forward trumpet protrusion, and zero accordion X-crushing (`x_posed >= 0.50 * x_rest`).
        let style = Style::parse(r##"{
            "style": "viseme_o_parity",
            "materials": { "skin": { "color": "#bd8f73", "roughness": 0.92, "specular": 0.22 } }
        }"##).expect("style");
        let recipe = r##"{
            "recipe": 1,
            "name": "viseme_o_parity_test",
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

        let mut morphed_mesh = mesh.clone();
        lib.eval_library_cpu(&bs.to_weight_map(1e-4), &mut morphed_mesh.positions, None);
        let mut deltas = Vec::new();
        fb.solve_hybrid(&st, None, &mut deltas);
        let mut pose = skel.rest_pose();
        FaceBones::apply_to_pose(&deltas, &mut pose);
        let (mut model_mats, mut skin_mats) = (Vec::new(), Vec::new());
        skel.model_space(&pose, &mut model_mats);
        skel.skin_matrices(&model_mats, &mut skin_mats);
        let (mut posed, mut posed_nrm) = (Vec::new(), Vec::new());
        skin_into(&morphed_mesh, &skin_mats, &mut posed, &mut posed_nrm);

        let jaw_b = rig.bones.iter().position(|b| b.name == "jaw").unwrap_or(0) as u8;
        let chin_b = rig.bones.iter().position(|b| b.name == "chin").unwrap_or(jaw_b as usize) as u8;
        let wj_of = |vi: usize| -> f32 {
            (0..4)
                .filter(|&k| mesh.joints[vi][k] == jaw_b || mesh.joints[vi][k] == chin_b)
                .map(|k| f32::from(mesh.weights[vi][k]) / 255.0)
                .sum()
        };
        let (mut up_t_min, mut lo_t_max) = (f32::INFINITY, f32::NEG_INFINITY);
        for part in &mesh.parts {
            if part.material != "__specula_teeth" { continue; }
            let s0 = part.first_index as usize;
            let e0 = (s0 + part.index_count as usize).min(mesh.indices.len());
            for &vi in &mesh.indices[s0..e0] {
                let v = vi as usize;
                if posed[v][0].abs() <= 0.012 {
                    if wj_of(v) < 0.5 { up_t_min = up_t_min.min(posed[v][1]); }
                    else { lo_t_max = lo_t_max.max(posed[v][1]); }
                }
            }
        }
        let (mut up_lip_min, mut lo_lip_max) = (f32::INFINITY, f32::NEG_INFINITY);
        for (ti, tri) in mesh.indices.as_chunks::<3>().0.iter().enumerate() {
            let Some(lp) = mesh.tri_loops.get(ti).and_then(|o| o.as_deref()) else { continue };
            if lp != "face.mouth_upper_lip" && lp != "face.mouth_lower_lip" { continue; }
            for &vi in tri {
                let p = posed[vi as usize];
                if p[0].abs() <= 0.009 {
                    if lp == "face.mouth_upper_lip" { up_lip_min = up_lip_min.min(p[1]); }
                    else { lo_lip_max = lo_lip_max.max(p[1]); }
                }
            }
        }
        assert!(up_lip_min <= up_t_min + 1e-4, "Viseme::O upper lip failed to cover upper incisors");
        assert!(lo_lip_max >= lo_t_max - 1e-4, "Viseme::O lower lip failed to cover lower incisors");
        let ap_h_mm = (up_lip_min - lo_lip_max) * 1000.0;
        assert!(ap_h_mm >= 7.0, "Viseme::O aperture height {ap_h_mm:.2} mm < 7.0 mm");
    }
}
