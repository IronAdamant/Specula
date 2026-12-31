#![forbid(unsafe_code)]
//! Physiological perioral antagonist inhibition and muscle-force simplex projection (`DISC-A4`).
//!
//! Prevents mutually exclusive orbicularis-oris sphincter contraction (`AU18` pucker, `AU22`
//! funnel) and radial dilator contraction (`AU12` zygomaticus smile, `AU20` risorius stretch,
//! `AU10` upper-lip raiser, `AU16` lower-lip depressor) from co-firing at `1.0..1.5` and driving
//! vertices across the sagittal midline (`x = 0`), while bounding the coupled `Viseme::O`
//! corrective budget to `[0, 1]` with zero `/ 0.612` (`1.95x`) amplification overshoot.

use super::au::{Au, AuState};
use super::blendshape::{idx, BlendshapeWeights};

/// Reference `Viseme::O` corrective factors (`jawOpen = 0.441`, `funnel = 0.85`, `pucker = 0.45`):
/// `W_FN_O = sqrt(0.441 * 0.85) = 0.61225`, `W_PK_O = sqrt(0.441 * 0.45) = 0.44548`.
pub const VISEME_O_CORR_FN_REF: f32 = 0.612_25;
pub const VISEME_O_CORR_PK_REF: f32 = 0.445_48;

/// Minimum-norm Moore-Penrose reconstruction gains `w_ref / (w_fn^2 + w_pk^2)` matching
/// `viseme_trumpet.rs` (`0.61225 * K_FN + 0.44548 * K_PK == 1.0`).
pub const VISEME_O_GAIN_FN: f32 = 1.067_94;
pub const VISEME_O_GAIN_PK: f32 = 0.777_05;

/// Controls whether perioral antagonist inhibition & simplex projection are active (`DISC-A4`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AuSolveMode {
    /// Default physiological muscle-force simplex projection and `Viseme::O` corrective bounding.
    #[default]
    Physiological,
    /// Opt-in raw un-inhibited linear mapping for debug inspection or external FACS curve import.
    RawLinear,
}

/// Diagnostic snapshot of perioral Sphincter vs. Radial Dilator simplex projection.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AntagonistDemand {
    pub sphincter: f32,
    pub dilator: f32,
    pub projected_sphincter: f32,
    pub projected_dilator: f32,
    pub sphincter_scale: f32,
    pub dilator_scale: f32,
    pub corr_o_weight: f32,
}

#[inline]
fn clean_au(v: f32) -> f32 {
    if v.is_finite() { v.clamp(0.0, 1.5) } else { 0.0 }
}

/// Computes `w_corr_O = sqrt(w_funnel * w_pucker)` strictly bounded to `[0.0, 1.0]`.
#[inline]
pub fn coupled_viseme_o_weight(w_funnel: f32, w_pucker: f32) -> f32 {
    let f = if w_funnel.is_finite() { w_funnel.max(0.0) } else { 0.0 };
    let p = if w_pucker.is_finite() { w_pucker.max(0.0) } else { 0.0 };
    if f <= 0.0 || p <= 0.0 {
        return 0.0;
    }
    ((f64::from(f) * f64::from(p)).sqrt() as f32).clamp(0.0, 1.0)
}

/// Evaluates perioral Sphincter Demand `S = max(pucker, funnel)` and Radial Dilator Demand
/// `D = max(smile, stretch, 0.7 * upperRaise, 0.7 * lowerDepress)`, projecting `(S, D)` smoothly
/// onto `(S, D) / (S + D) * (1.0 - 0.15 * min(S, D))` whenever `S + D > 1.0`.
pub fn evaluate_antagonist_simplex(st: &AuState) -> AntagonistDemand {
    let pk = clean_au(st.get_l(Au::Au18)).max(clean_au(st.get_r(Au::Au18)));
    let fnl = clean_au(st.get_l(Au::Au22)).max(clean_au(st.get_r(Au::Au22)));
    let sm = clean_au(st.get_l(Au::Au12)).max(clean_au(st.get_r(Au::Au12)));
    let strch = clean_au(st.get_l(Au::Au20)).max(clean_au(st.get_r(Au::Au20)));
    let up = clean_au(st.get_l(Au::Au10)).max(clean_au(st.get_r(Au::Au10)));
    let lo = clean_au(st.get_l(Au::Au16)).max(clean_au(st.get_r(Au::Au16)));

    let s = pk.max(fnl);
    let d = sm.max(strch).max(0.7 * up).max(0.7 * lo);
    let sum = s + d;
    let (ps, pd) = if sum > 1.0 {
        let mutual = s.min(d).min(1.0);
        let factor = (1.0 - 0.15 * mutual) / sum;
        (s * factor, d * factor)
    } else {
        (s, d)
    };
    let ks = if s > 1e-6 { (ps / s).clamp(0.0, 1.0) } else { 1.0 };
    let kd = if d > 1e-6 { (pd / d).clamp(0.0, 1.0) } else { 1.0 };
    let corr_o = coupled_viseme_o_weight(fnl * ks, pk * ks);
    AntagonistDemand {
        sphincter: s,
        dilator: d,
        projected_sphincter: ps,
        projected_dilator: pd,
        sphincter_scale: ks,
        dilator_scale: kd,
        corr_o_weight: corr_o,
    }
}

/// Returns a copy of `st` with physiological perioral antagonist simplex scaling applied when
/// `mode == AuSolveMode::Physiological` (no-op under `AuSolveMode::RawLinear` or `S + D <= 1.0`).
pub fn inhibit_au_state(st: &AuState, mode: AuSolveMode) -> (AuState, AntagonistDemand) {
    let demand = evaluate_antagonist_simplex(st);
    if mode == AuSolveMode::RawLinear || demand.sphincter + demand.dilator <= 1.0 {
        return (*st, demand);
    }
    let mut out = *st;
    for au in [Au::Au18, Au::Au22] {
        let i = au as usize;
        out.l[i] = clean_au(out.l[i]) * demand.sphincter_scale;
        out.r[i] = clean_au(out.r[i]) * demand.sphincter_scale;
    }
    for au in [Au::Au10, Au::Au12, Au::Au16, Au::Au20] {
        let i = au as usize;
        out.l[i] = clean_au(out.l[i]) * demand.dilator_scale;
        out.r[i] = clean_au(out.r[i]) * demand.dilator_scale;
    }
    (out, demand)
}

/// Bounds open-jaw sphincter pair stacking and caps combined `Viseme::O` corrective gain in `[0, 1]`
/// (or `<= 1.15` for pure un-conflicted vocal rounding) so no AU vector can overshoot across `x = 0`.
pub fn bound_perioral_blendshape_weights(
    bw: &mut BlendshapeWeights,
    demand: &AntagonistDemand,
    mode: AuSolveMode,
) {
    if mode == AuSolveMode::RawLinear {
        return;
    }
    let has_conflict = demand.sphincter > 1e-4 && demand.dilator > 1e-4;
    let jaw = bw.atomic[idx::JAW_OPEN];
    let sp_sum = bw.atomic[idx::MOUTH_FUNNEL] + bw.atomic[idx::MOUTH_PUCKER];
    let sp_cap = if has_conflict && demand.sphincter + demand.dilator > 1.0 {
        (0.62 * demand.projected_sphincter).clamp(0.05, 0.90)
    } else if jaw > 0.35 {
        1.50
    } else {
        f32::INFINITY
    };
    if sp_sum > sp_cap && sp_sum > 1e-6 {
        let sc = sp_cap / sp_sum;
        bw.atomic[idx::MOUTH_FUNNEL] *= sc;
        bw.atomic[idx::MOUTH_PUCKER] *= sc;
        for slot in [7usize, 8] {
            bw.corrective[slot] = super::blendshape::CORRECTIVE_SHAPES[slot].evaluate(&bw.atomic);
        }
    }
    // Bound effective `Viseme::O` corrective reconstruction gain so `corr_jawOpen_funnel` (`7`) +
    // `corr_jawOpen_pucker` (`8`) never produces the legacy `1.95x` midline-crossing explosion.
    let (cfn, cpk) = (bw.corrective[7], bw.corrective[8]);
    let mut eff_o = VISEME_O_GAIN_FN * cfn + VISEME_O_GAIN_PK * cpk;
    let w_corr_o = coupled_viseme_o_weight(bw.atomic[idx::MOUTH_FUNNEL], bw.atomic[idx::MOUTH_PUCKER]);
    let max_eff = if demand.dilator > 1e-4 {
        (w_corr_o * (1.0 - 0.78 * demand.projected_dilator).clamp(0.0, 1.0)).clamp(0.0, 1.0)
    } else {
        1.15
    };
    if eff_o > max_eff && eff_o > 1e-6 {
        let sc = max_eff / eff_o;
        bw.corrective[7] *= sc;
        bw.corrective[8] *= sc;
        eff_o = max_eff;
    }
    // Partition mutually competing open-jaw dilator vs sphincter AUs during antagonist conflict:
    // prevent `smile + stretch` double-stacking and `jawOpen > 1.0` overdrive without starving
    // dilator strain-relief correctives (`corr_shout`, `corr_jawOpen_smile`).
    if has_conflict {
        if bw.atomic[idx::JAW_OPEN] > 1.0 {
            bw.atomic[idx::JAW_OPEN] = 1.0;
        }
        let dil_cap = (0.88 * demand.projected_dilator).clamp(0.05, 1.00);
        for (i_sm, i_st) in [(idx::MOUTH_SMILE_L, idx::MOUTH_STRETCH_L), (idx::MOUTH_SMILE_R, idx::MOUTH_STRETCH_R)] {
            let dsum = bw.atomic[i_sm] + bw.atomic[i_st];
            if dsum > dil_cap && dsum > 1e-6 {
                let sc = dil_cap / dsum;
                bw.atomic[i_sm] *= sc;
                bw.atomic[i_st] *= sc;
            }
        }
        for slot in [0usize, 1, 2, 7, 8, 9, 10] {
            bw.corrective[slot] = super::blendshape::CORRECTIVE_SHAPES[slot].evaluate(&bw.atomic);
        }
        // Damping radial-smile open-jaw corrective during sphincter co-contraction prevents
        // simultaneous `corr_jawOpen_smile` + `mouthFunnel` radial lip thinning (`lam_v < 0.78`).
        let k_jsm = (1.0 - 0.68 * demand.projected_sphincter).clamp(0.0, 1.0);
        bw.corrective[1] *= k_jsm;
        bw.corrective[2] *= k_jsm;
        let e2 = VISEME_O_GAIN_FN * bw.corrective[7] + VISEME_O_GAIN_PK * bw.corrective[8];
        if e2 > eff_o && e2 > 1e-6 {
            let sc = eff_o / e2;
            bw.corrective[7] *= sc;
            bw.corrective[8] *= sc;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::facial::blendshape::{solve_blendshape_weights, solve_blendshape_weights_with_mode};
    use crate::facial::viseme::{viseme_to_au, Viseme};

    #[test]
    fn simplex_projects_conflicting_chaos_aus_smoothly_while_preserving_pure_visemes_and_shout() {
        // 1. Pure Viseme::O (`S = 0.85, D = 0`) and pure shout (`S = 0, D = 0.95`) stay untouched.
        let vo = viseme_to_au(Viseme::O, 1.0);
        let (vo_inh, vo_d) = inhibit_au_state(&vo, AuSolveMode::Physiological);
        assert_eq!(vo_inh, vo);
        assert!((vo_d.sphincter - 0.85).abs() < 1e-6 && vo_d.dilator == 0.0);

        let mut shout = AuState::zero();
        for (au, v) in [(Au::Au10, 1.0), (Au::Au16, 1.0), (Au::Au20, 0.95), (Au::Au27, 1.0)] {
            shout.set(au, v);
        }
        let (sh_inh, sh_d) = inhibit_au_state(&shout, AuSolveMode::Physiological);
        assert_eq!(sh_inh, shout);
        assert_eq!(sh_d.sphincter, 0.0);
        assert!((sh_d.dilator - 0.95).abs() < 1e-6);

        // 2. Adversarial chaos AUs (full smile + stretch + pucker + funnel + upper/lower + jaw + blink).
        let mut chaos = AuState::zero();
        for au in [Au::Au10, Au::Au12, Au::Au16, Au::Au18, Au::Au20, Au::Au22, Au::Au26, Au::Au27] {
            chaos.set(au, 1.5);
        }
        chaos.set(Au::Au45, 1.0);
        let d = evaluate_antagonist_simplex(&chaos);
        assert!((d.projected_sphincter + d.projected_dilator - 0.85).abs() < 1e-5);
        assert!((0.0..=1.0).contains(&d.corr_o_weight));

        let bw = solve_blendshape_weights(&chaos, [0.0; 2], [0.0; 2]);
        let eff_o = VISEME_O_GAIN_FN * bw.corrective[7] + VISEME_O_GAIN_PK * bw.corrective[8];
        assert!(eff_o <= 1.0 + 1e-5, "coupled O corrective overshot 1.0: {eff_o}");
        assert!(bw.atomic[idx::MOUTH_SMILE_L] < 0.45 && bw.atomic[idx::MOUTH_FUNNEL] < 0.45);

        // 3. Opt-in RawLinear preserves un-inhibited weights.
        let bw_raw = solve_blendshape_weights_with_mode(&chaos, [0.0; 2], [0.0; 2], AuSolveMode::RawLinear);
        assert!(bw_raw.atomic[idx::MOUTH_SMILE_L] > 1.4 && bw_raw.atomic[idx::MOUTH_FUNNEL] > 1.4);
    }
}
