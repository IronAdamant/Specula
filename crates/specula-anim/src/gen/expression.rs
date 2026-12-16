//! The `expression` generator: bone-driven facial expressions mapped from left/right FACS Action
//! Units (`crate::facial`), 18 basic/social + 17 Du & Martinez 2015 compound presets, truthfulness
//! vs. deception cues (Schmidt 2009 / Yan 2013), expressiveness temperament spectrum, Kwon 2013
//! blink kinematics, Kwon 2023 natural asymmetry, and B4 speech visemes.
//!
//! Automatically adapts across 41-bone full expressive rigs, 29-bone standard expressive rigs,
//! and 19-bone jaw-only rigs (`FaceBones`).

use super::*;
use crate::facial::{
    apply_micro_life, apply_speech_visemes, apply_veracity_modifiers, default_onset_s,
    kwon_blink_pulse, natural_asymmetry, natural_lr_onset_delay_s, temperament_gains, Au, AuState,
    FaceBones, FacialParams, Veracity, BLINK_TOTAL_S,
};

/// Evaluates the smooth onset/apex/offset envelope in `[0, 1]` at time `t` in `[0, duration]`.
fn emotion_envelope(t: f32, duration: f32, onset: f32, release: f32) -> f32 {
    if t < 0.0 || t > duration {
        return 0.0;
    }
    let up = if onset > 1e-4 { smoothstep((t / onset).clamp(0.0, 1.0)) } else { 1.0 };
    let dn = if release > 1e-4 {
        let rem = (duration - t).max(0.0);
        smoothstep((rem / release).clamp(0.0, 1.0))
    } else {
        1.0
    };
    up.min(dn)
}

pub(super) fn expression(
    o: &mut Obj,
    skel: &Skeleton,
    body: &Body,
    times: &[f32],
    duration: f32,
    looping: LoopMode,
) -> Result<Out, AnimError> {
    // Baked clips default micro_life to false so neutral/looped clips stay clean and predictable
    // unless micro_life is explicitly enabled; runtime FacialController defaults micro_life=true.
    let params = FacialParams::parse_from_obj(o, false, false)?;
    let preset = params.preset.as_str();

    let has_custom = !params.blend.is_empty() || !params.au_overrides.is_empty();
    let effective_preset = if preset == "neutral" && has_custom { "custom" } else { preset };
    let default_onset = default_onset_s(effective_preset, params.veracity, duration);
    let onset = o.num("onset", default_onset, 0.0, duration)?;
    let default_release = if looping == LoopMode::Loop && !matches!(effective_preset, "neutral" | "blink" | "wink" | "talk") {
        (0.35 * duration).min(duration - onset).max(0.0)
    } else {
        0.0
    };
    let release = o.num("release", default_release, 0.0, duration)?;
    let syllables = o.num("syllables", (duration * 3.5).max(1.0), 1.0, 32.0)?;
    let syllables_int = specula_core::dmath::round(syllables).max(1.0);

    let fb = FaceBones::of(skel);
    let base_au = params.compose_base_au();
    let (macro_scale, _, head_scale) = temperament_gains(params.expressiveness);
    let asym = natural_asymmetry(params.seed, params.expressiveness, params.asymmetry);
    let (l_delay, r_delay) = natural_lr_onset_delay_s(params.seed, params.expressiveness, params.asymmetry);

    let mut deltas = Vec::with_capacity(20);
    let mut frames = Vec::with_capacity(times.len());

    for &t in times {
        let s = t / duration;
        let mut f = Frame::new(skel.len(), body.legs.len());

        // Compute left/right onset envelopes (20-55 ms L/R natural lag on expressive onset).
        let (wl, wr) = match preset {
            "neutral" if !has_custom => (0.0, 0.0),
            "blink" => {
                let pulse_dur = duration.min(BLINK_TOTAL_S);
                let start = 0.5 * (duration - pulse_dur);
                let p = kwon_blink_pulse(t - start, pulse_dur) * params.intensity;
                (p, p)
            }
            "wink" => {
                let pulse_dur = duration.min(0.45);
                let start = 0.5 * (duration - pulse_dur);
                let p = kwon_blink_pulse(t - start, pulse_dur) * params.intensity;
                (p, p)
            }
            "talk" => (params.intensity, params.intensity),
            _ => {
                let el = emotion_envelope((t - l_delay).max(0.0), duration, onset, release) * params.intensity;
                let er = emotion_envelope((t - r_delay).max(0.0), duration, onset, release) * params.intensity;
                (el, er)
            }
        };
        let w_mean = 0.5 * (wl + wr);

        let mut st = AuState::zero();
        for i in 0..Au::COUNT {
            let is_eye_close = matches!(Au::ALL[i], Au::Au43 | Au::Au45 | Au::Au46);
            let sc = if is_eye_close { 1.0 } else { macro_scale };
            st.l[i] = base_au.l[i] * wl * sc;
            st.r[i] = base_au.r[i] * wr * sc;
        }
        st.gaze_deg = [base_au.gaze_deg[0] * w_mean, base_au.gaze_deg[1] * w_mean];
        st.head_deg = math3::scale(base_au.head_deg, w_mean * head_scale);
        st.neck_deg = math3::scale(base_au.neck_deg, w_mean * head_scale);
        st.chest_deg = math3::scale(base_au.chest_deg, w_mean * head_scale);

        if preset == "talk" {
            let cyc = syllables_int * s;
            let open_env = (0.5 - 0.5 * cos_turns(cyc)) * params.intensity;
            // Clear static talk baseline and let B4 visemes drive jaw/lips smoothly from 0 -> peak -> 0.
            st.set(Au::Au25, 0.0);
            st.set(Au::Au26, 0.0);
            apply_speech_visemes(&mut st, cyc, open_env, params.expressiveness);
        }

        // Apply natural Kwon 2023 asymmetry.
        st.apply_asymmetry(asym);

        // Apply truthfulness / deception delivery modifiers.
        if params.veracity != Veracity::Sincere {
            apply_veracity_modifiers(
                &mut st,
                params.veracity,
                preset,
                params.concealed_emotion.as_deref(),
                params.tell_intensity,
                t,
                duration,
                params.seed,
            );
        }

        // Optional living micro-life inside baked clip when explicitly opted in.
        if params.micro_life {
            apply_micro_life(&mut st, f64::from(t), preset, preset == "talk", params.veracity, params.expressiveness, params.seed);
        }

        if let Some([yaw, pitch]) = params.gaze {
            let gw = if preset == "neutral" { 1.0 } else { w_mean.max(0.25) };
            st.gaze_deg[0] += yaw * gw;
            st.gaze_deg[1] += pitch * gw;
        }

        st.clamp_all();

        let jaw_override = params.jaw_deg.map(|jd| {
            let jw = if preset == "neutral" && !has_custom {
                emotion_envelope(t, duration, onset, release) * params.intensity
            } else {
                w_mean
            };
            jd * jw
        });

        fb.solve(&st, jaw_override, &mut deltas);
        for d in &deltas {
            if d.mov != [0.0; 3] {
                f.mov(d.bone, d.mov);
            }
            if d.rot_deg != [0.0; 3] {
                f.rot(d.bone, qeuler(d.rot_deg));
            }
        }

        apply_wobbles(&mut f, body, s);
        frames.push(f);
    }

    Ok(Out { looping, distance: 0.0, events: Vec::new(), curves: Vec::new(), frames, gait: None, off_ground: false })
}
