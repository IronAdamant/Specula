//! The `expression` generator: bone-driven facial expressions mapped from FACS Action Units
//! (docs/research/library/B3-facs-expressions.md) and speech visemes (B4-visemes.md).
//!
//! Drives `jaw` and the 10 optional facial bones (`brow_l/r`, `eyelid_l/r`, `cheek_l/r`,
//! `mouth_l/r`, `eye_l/r`) beneath `head` with mm-scale translations (scaled to head size) and
//! hinge rotations. Missing optional facial bones are skipped gracefully so the same spec works
//! on both 29-bone expressive rigs and 19-bone jaw-only rigs.

use super::*;

/// Supported named facial expression presets.
pub const PRESETS: &[&str] = &["neutral", "happy", "angry", "surprised", "sad", "blink", "talk"];

struct FaceBones {
    head_scale: f32,
    jaw: Option<usize>,
    brow_l: Option<usize>,
    brow_r: Option<usize>,
    eyelid_l: Option<usize>,
    eyelid_r: Option<usize>,
    cheek_l: Option<usize>,
    cheek_r: Option<usize>,
    mouth_l: Option<usize>,
    mouth_r: Option<usize>,
    eye_l: Option<usize>,
    eye_r: Option<usize>,
}

impl FaceBones {
    fn of(skel: &Skeleton) -> Self {
        let head_scale = skel
            .find("head")
            .map(|h| (math3::length(math3::sub(skel.tails[h], skel.heads[h])) / 0.140).clamp(0.25, 4.0))
            .unwrap_or(1.0);
        Self {
            head_scale,
            jaw: skel.find("jaw"),
            brow_l: skel.find("brow_l"),
            brow_r: skel.find("brow_r"),
            eyelid_l: skel.find("eyelid_l"),
            eyelid_r: skel.find("eyelid_r"),
            cheek_l: skel.find("cheek_l"),
            cheek_r: skel.find("cheek_r"),
            mouth_l: skel.find("mouth_l"),
            mouth_r: skel.find("mouth_r"),
            eye_l: skel.find("eye_l"),
            eye_r: skel.find("eye_r"),
        }
    }
}

/// Evaluates the smooth onset/apex/offset envelope in `[0, 1]` at time `t` in `[0, duration]`.
fn emotion_envelope(t: f32, duration: f32, onset: f32, release: f32) -> f32 {
    let up = if onset > 1e-4 { smoothstep((t / onset).clamp(0.0, 1.0)) } else { 1.0 };
    let dn = if release > 1e-4 {
        let rem = (duration - t).max(0.0);
        smoothstep((rem / release).clamp(0.0, 1.0))
    } else {
        1.0
    };
    up.min(dn)
}

/// Asymmetric blink pulse (AU45: fast closure, brief closed apex, slightly slower reopening).
fn blink_pulse(t: f32, duration: f32) -> f32 {
    let pulse_dur = duration.min(0.30);
    let start = 0.5 * (duration - pulse_dur);
    let u = (t - start) / pulse_dur.max(1e-4);
    if !(0.0..=1.0).contains(&u) {
        return 0.0;
    }
    if u < 0.28 {
        smoothstep(u / 0.28)
    } else if u < 0.42 {
        1.0
    } else {
        1.0 - smoothstep((u - 0.42) / 0.58)
    }
}

fn apply_pair_mov(f: &mut Frame, left: Option<usize>, right: Option<usize>, l_vec: V3, scale: f32) {
    let lv = math3::scale(l_vec, scale);
    let rv = [-lv[0], lv[1], lv[2]];
    if let Some(b) = left {
        f.mov(b, lv);
    }
    if let Some(b) = right {
        f.mov(b, rv);
    }
}

fn apply_pair_rot(f: &mut Frame, left: Option<usize>, right: Option<usize>, l_deg: V3, weight: f32) {
    if weight.abs() < 1e-6 {
        return;
    }
    let ld = math3::scale(l_deg, weight);
    // Mirroring across X=0 keeps X pitch equal and negates Y yaw & Z roll.
    let rd = [ld[0], -ld[1], -ld[2]];
    if let Some(b) = left {
        f.rot(b, qeuler(ld));
    }
    if let Some(b) = right {
        f.rot(b, qeuler(rd));
    }
}

pub(super) fn expression(
    o: &mut Obj,
    skel: &Skeleton,
    body: &Body,
    times: &[f32],
    duration: f32,
    looping: LoopMode,
) -> Result<Out, AnimError> {
    let preset = o.str("preset")?.unwrap_or("neutral");
    if !PRESETS.contains(&preset) {
        return Err(err(
            &o.at("preset"),
            AnimErrorCode::UnknownName,
            format!("unknown expression preset '{preset}' ({})", PRESETS.join(", ")),
        ));
    }
    let intensity = o.num("intensity", 1.0, 0.0, 1.5)?;
    let default_onset = match preset {
        // Schmidt et al. 2009 Table 1 (0.544 s deliberate smile) & Table 2 (0.489 s brow raise).
        "happy" => (0.54_f32).min(0.35 * duration),
        "surprised" => (0.49_f32).min(0.35 * duration),
        "neutral" | "blink" | "talk" => 0.0,
        _ => (0.42_f32).min(0.35 * duration),
    };
    let onset = o.num("onset", default_onset, 0.0, duration)?;
    let default_release = if looping == LoopMode::Loop && !matches!(preset, "neutral" | "blink" | "talk") {
        (0.35 * duration).min(duration - onset).max(0.0)
    } else {
        0.0
    };
    let release = o.num("release", default_release, 0.0, duration)?;
    let gaze = match o.get("gaze") {
        Some(v) => {
            let g: [f32; 2] = vecn(v, &o.at("gaze"), -35.0, 35.0)?;
            Some([g[0].clamp(-25.0, 25.0), g[1].clamp(-18.0, 18.0)])
        }
        None => None,
    };
    let jaw_override = match o.get("jaw_deg") {
        Some(v) => Some(num(v, &o.at("jaw_deg"), 0.0, 35.0)?),
        None => None,
    };
    let syllables = o.num("syllables", (duration * 3.5).max(1.0), 1.0, 32.0)?;
    let syllables_int = specula_core::dmath::round(syllables).max(1.0);

    let fb = FaceBones::of(skel);
    let m_scale = fb.head_scale;
    let mut frames = Vec::with_capacity(times.len());

    for &t in times {
        let s = t / duration;
        let mut f = Frame::new(skel.len(), body.legs.len());
        let w = match preset {
            "neutral" => 0.0,
            "blink" => blink_pulse(t, duration) * intensity,
            "talk" => intensity,
            _ => emotion_envelope(t, duration, onset, release) * intensity,
        };

        match preset {
            "neutral" => {}
            "happy" => {
                // B3 Table 2 (AU6 + AU12) & Table 4 (Schutte et al. 2023: cheilion ~9.4 mm 3D).
                apply_pair_mov(&mut f, fb.mouth_l, fb.mouth_r, [0.0050, 0.0058, -0.0038], w * m_scale);
                apply_pair_rot(&mut f, fb.mouth_l, fb.mouth_r, [0.0, 0.0, 8.0], w);
                apply_pair_mov(&mut f, fb.cheek_l, fb.cheek_r, [0.0012, 0.0046, 0.0018], w * m_scale);
                apply_pair_rot(&mut f, fb.eyelid_l, fb.eyelid_r, [4.5, 0.0, 0.0], w);
                apply_pair_mov(&mut f, fb.brow_l, fb.brow_r, [0.0, 0.0014, 0.0], w * m_scale);
            }
            "angry" => {
                // B3 Table 2 (AU4 brow furrow + AU7 lid tighten + AU23/26 tense mouth/jaw).
                apply_pair_mov(&mut f, fb.brow_l, fb.brow_r, [-0.0032, -0.0056, 0.0018], w * m_scale);
                apply_pair_rot(&mut f, fb.brow_l, fb.brow_r, [4.0, 0.0, 15.0], w);
                apply_pair_rot(&mut f, fb.eyelid_l, fb.eyelid_r, [12.0, 0.0, 0.0], w);
                apply_pair_mov(&mut f, fb.cheek_l, fb.cheek_r, [0.0, 0.0022, 0.0012], w * m_scale);
                apply_pair_mov(&mut f, fb.mouth_l, fb.mouth_r, [-0.0016, -0.0032, 0.0014], w * m_scale);
                if let Some(jaw) = fb.jaw {
                    f.rot(jaw, qaxis([1.0, 0.0, 0.0], 4.5 * w));
                }
            }
            "surprised" => {
                // B3 Table 2 (AU1+2+5+26) & Table 4 (da Cruz 2004: 7.57-9.20 mm brow raise).
                apply_pair_mov(&mut f, fb.brow_l, fb.brow_r, [0.0, 0.0086, 0.0010], w * m_scale);
                apply_pair_rot(&mut f, fb.eyelid_l, fb.eyelid_r, [-15.0, 0.0, 0.0], w);
                apply_pair_mov(&mut f, fb.mouth_l, fb.mouth_r, [-0.0034, -0.0032, 0.0022], w * m_scale);
                if let Some(jaw) = fb.jaw {
                    f.rot(jaw, qaxis([1.0, 0.0, 0.0], 18.0 * w));
                }
            }
            "sad" => {
                // B3 Table 2 (AU1 inner brow raise + AU4 + AU15 lip corner depressor + AU41 droop).
                apply_pair_mov(&mut f, fb.brow_l, fb.brow_r, [-0.0022, 0.0026, 0.0], w * m_scale);
                apply_pair_rot(&mut f, fb.brow_l, fb.brow_r, [0.0, 0.0, -14.0], w);
                apply_pair_rot(&mut f, fb.eyelid_l, fb.eyelid_r, [9.0, 0.0, 0.0], w);
                apply_pair_mov(&mut f, fb.mouth_l, fb.mouth_r, [-0.0012, -0.0052, -0.0010], w * m_scale);
            }
            "blink" => {
                // B3 Table 1 (AU45): upper eyelid sweeps cleanly down over the eyeball.
                apply_pair_rot(&mut f, fb.eyelid_l, fb.eyelid_r, [40.0, 0.0, 0.0], w);
                apply_pair_mov(&mut f, fb.brow_l, fb.brow_r, [0.0, -0.0008, 0.0], w * m_scale);
            }
            "talk" => {
                // B4 viseme speech modulation (2-7 Hz syllable rate, Chandrasekaran et al. 2009):
                // alternates open vowel (aa), bilabial closure (PP), spread (E) and rounded (O/U).
                let cyc = syllables_int * s;
                let open_env = 0.5 - 0.5 * cos_turns(cyc); // 0 at t=0 & t=duration (seamless loop)
                let vowel_mod = sin_turns(0.5 * cyc); // spread (+1) vs rounded (-1)
                let jaw_deg = (13.5 * open_env * (0.75 + 0.25 * cos_turns(0.5 * cyc))) * w;
                if let Some(jaw) = fb.jaw {
                    f.rot(jaw, qaxis([1.0, 0.0, 0.0], jaw_deg));
                }
                let mx = 0.0040 * vowel_mod * open_env;
                let my = -0.0015 * open_env;
                let mz = -0.0028 * vowel_mod * open_env + 0.0020 * (1.0 - vowel_mod.abs()) * open_env;
                apply_pair_mov(&mut f, fb.mouth_l, fb.mouth_r, [mx, my, mz], w * m_scale);
                apply_pair_mov(&mut f, fb.brow_l, fb.brow_r, [0.0, 0.0020 * open_env, 0.0], w * m_scale);
            }
            _ => {}
        }

        if let Some(jd) = jaw_override {
            let jw = if preset == "neutral" {
                emotion_envelope(t, duration, onset, release) * intensity
            } else {
                w
            };
            if let Some(jaw) = fb.jaw {
                f.d[jaw].r = qaxis([1.0, 0.0, 0.0], jd * jw);
            }
        }

        if let Some([yaw, pitch]) = gaze {
            let gw = if preset == "neutral" { 1.0 } else { w.max(0.25) };
            let q = qeuler([pitch * gw, yaw * gw, 0.0]);
            if let Some(el) = fb.eye_l {
                f.rot(el, q);
            }
            if let Some(er) = fb.eye_r {
                f.rot(er, q);
            }
        }

        apply_wobbles(&mut f, body, s);
        frames.push(f);
    }

    Ok(Out { looping, distance: 0.0, events: Vec::new(), curves: Vec::new(), frames, gait: None, off_ground: false })
}
