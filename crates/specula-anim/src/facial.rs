//! Dynamic human facial expressions, truthfulness/deception cues, expressiveness spectrum,
//! and runtime additive [`FacialController`] (`docs/design/ANATOMY_HAIR_EXPRESSIONS.md` §8).
//!
//! Pure, deterministic, simulation-clean (`BTreeMap`, `specula_core::dmath`, zero `HashMap`/threads/clocks).
//! In the live engine, [`FacialController`] runs exclusively on the presentation pose path so
//! expression changes, micro-life, and real-time audio `lip_flap` speech sync produce **zero**
//! `World` mutation, `world_hash` drift, or replay drift.

pub mod au;
pub mod blendshape;
pub mod presets;
pub mod viseme;

use std::collections::BTreeMap;

use specula_core::Json;

pub use au::{solve_morph_weights, solve_wrinkle_weights, Au, AuState, BoneDelta, FaceBones, RigTier, SideMask};
pub use blendshape::{
    solve_blendshape_weights, solve_wrinkle_weights_lr, solve_wrinkle_zones_lr, BlendshapeWeights,
    CorrectiveFactor, CorrectiveRule, WrinkleWeightsLr, ATOMIC_SHAPES, ATOMIC_SHAPE_COUNT,
    CORRECTIVE_SHAPES, CORRECTIVE_SHAPE_COUNT, FACIAL_ATOMIC_COUNT, HAND_PSD_COUNT,
};
pub use presets::{
    apply_micro_life, apply_speech_visemes, apply_veracity_modifiers, blink_rate_per_min,
    default_concealed_emotion, default_onset_s, hash_u01, kwon_blink_pulse, preset_au,
    temperament_gains, Temperament, Veracity, ALL_PRESETS, BASIC_PRESETS, BLINK_CLOSE_S,
    BLINK_HOLD_S, BLINK_OPEN_S, BLINK_TOTAL_S, COMPOUND_PRESETS,
};
pub use viseme::{blend_viseme_sequence, viseme_to_au, viseme_to_blendshapes, Viseme};

use crate::error::{err, num, vecn, AnimError, AnimErrorCode, Obj};
use crate::math::{cos_turns, smoothstep};
use crate::skeleton::{Pose, Skeleton};

/// Maximum number of weighted presets in a single `blend` map.
pub const MAX_BLEND_ENTRIES: usize = 16;
/// Maximum number of explicit AU overrides in `au_overrides`.
pub const MAX_AU_OVERRIDES: usize = 32;
/// Maximum byte length of an optional `speaker_id` binding.
pub const MAX_SPEAKER_ID: usize = 128;

/// Computes the effective facial lateral asymmetry in `[-1.0, 1.0]`.
///
/// When `explicit` is `None` and `expressiveness > 0.25`, enables Kwon 2023 natural human
/// asymmetry (86.7% of seeds asymmetric with slight left-side dominance; 13.3% symmetric).
pub fn natural_asymmetry(seed: u64, expressiveness: f32, explicit: Option<f32>) -> f32 {
    if let Some(a) = explicit {
        return if a.is_finite() { a.clamp(-1.0, 1.0) } else { 0.0 };
    }
    if expressiveness <= 0.25 {
        return 0.0;
    }
    // Kwon 2023: 86.7% of humans exhibit measurable facial asymmetry; ~62% left-dominant.
    if hash_u01(seed, 701) < 0.133 {
        return 0.0;
    }
    let sign = if hash_u01(seed, 702) < 0.62 { 1.0 } else { -1.0 };
    let mag = 0.28 + 0.34 * hash_u01(seed, 703);
    sign * mag
}

/// Computes natural `(left_delay_s, right_delay_s)` onset phase offset (`20–55 ms` on the
/// non-dominant side) when `expressiveness > 0.25` and asymmetry is not explicitly forced to `0`.
pub fn natural_lr_onset_delay_s(seed: u64, expressiveness: f32, explicit_asym: Option<f32>) -> (f32, f32) {
    if expressiveness <= 0.25 || explicit_asym == Some(0.0) {
        return (0.0, 0.0);
    }
    let asym = natural_asymmetry(seed, expressiveness, explicit_asym);
    if asym.abs() < 1e-4 {
        return (0.0, 0.0);
    }
    let lag = 0.020 + 0.035 * hash_u01(seed, 704);
    if asym > 0.0 {
        (0.0, lag) // left leads
    } else {
        (lag, 0.0) // right leads
    }
}

/// Bounded, serialisable configuration for an expression clip or runtime [`FacialController`].
#[derive(Clone, Debug, PartialEq)]
pub struct FacialParams {
    pub preset: String,
    pub blend: BTreeMap<String, f32>,
    pub au_overrides: BTreeMap<String, f32>,
    pub intensity: f32,
    pub veracity: Veracity,
    pub concealed_emotion: Option<String>,
    pub tell_intensity: f32,
    pub expressiveness: f32,
    pub asymmetry: Option<f32>,
    pub gaze: Option<[f32; 2]>,
    pub jaw_deg: Option<f32>,
    pub seed: u64,
    pub speaker_id: Option<String>,
    pub micro_life: bool,
}

impl Default for FacialParams {
    fn default() -> Self {
        Self {
            preset: "neutral".to_string(),
            blend: BTreeMap::new(),
            au_overrides: BTreeMap::new(),
            intensity: 1.0,
            veracity: Veracity::Sincere,
            concealed_emotion: None,
            tell_intensity: 0.7,
            expressiveness: 1.0,
            asymmetry: None,
            gaze: None,
            jaw_deg: None,
            seed: 1,
            speaker_id: None,
            micro_life: true,
        }
    }
}

impl FacialParams {
    /// Parses a standalone JSON object (rejecting any unknown fields).
    pub fn from_json(v: &Json, path: &str) -> Result<Self, AnimError> {
        let mut o = Obj::new(v, path, "facial expression parameters")?;
        let params = Self::parse_from_obj(&mut o, true, true)?;
        o.finish("preset, blend, au_overrides, intensity, veracity, concealed_emotion, tell_intensity, temperament, expressiveness, asymmetry, gaze, jaw_deg, seed, speaker_id, micro_life")?;
        Ok(params)
    }

    /// Reads facial fields from an open [`Obj`] so both clip generation and MCP tools share
    /// identical validation and bounds.
    pub(crate) fn parse_from_obj(
        o: &mut Obj<'_>,
        default_micro_life: bool,
        allow_speaker_id: bool,
    ) -> Result<Self, AnimError> {
        let preset = o.str("preset")?.unwrap_or("neutral");
        if !ALL_PRESETS.contains(&preset) {
            return Err(err(
                &o.at("preset"),
                AnimErrorCode::UnknownName,
                format!("unknown expression preset '{preset}' (see ALL_PRESETS)"),
            ));
        }

        let mut blend = BTreeMap::new();
        if let Some(bv) = o.get("blend") {
            let bp = o.at("blend");
            let pairs = bv
                .as_object()
                .ok_or_else(|| err(&bp, AnimErrorCode::WrongType, "expected an object mapping preset names to weights"))?;
            if pairs.len() > MAX_BLEND_ENTRIES {
                return Err(err(&bp, AnimErrorCode::Limit, format!("blend has {} entries; at most {MAX_BLEND_ENTRIES}", pairs.len()))
                    .with_numbers(pairs.len() as f64, MAX_BLEND_ENTRIES as f64));
            }
            for (k, wv) in pairs {
                let kp = format!("{bp}.{k}");
                if !ALL_PRESETS.contains(&k.as_str()) {
                    return Err(err(&kp, AnimErrorCode::UnknownName, format!("unknown expression preset '{k}' in blend")));
                }
                let w = num(wv, &kp, 0.0, 1.5)?;
                blend.insert(k.clone(), w);
            }
        }

        let mut au_overrides = BTreeMap::new();
        if let Some(av) = o.get("au_overrides") {
            let ap = o.at("au_overrides");
            let pairs = av
                .as_object()
                .ok_or_else(|| err(&ap, AnimErrorCode::WrongType, "expected an object mapping AU keys (e.g. 'au12_l') to intensities"))?;
            if pairs.len() > MAX_AU_OVERRIDES {
                return Err(err(&ap, AnimErrorCode::Limit, format!("au_overrides has {} entries; at most {MAX_AU_OVERRIDES}", pairs.len()))
                    .with_numbers(pairs.len() as f64, MAX_AU_OVERRIDES as f64));
            }
            for (k, val) in pairs {
                let kp = format!("{ap}.{k}");
                if Au::parse_key(k).is_none() {
                    return Err(err(&kp, AnimErrorCode::UnknownName, format!("unknown FACS Action Unit key '{k}' (expected e.g. 'au12', 'au6_l', 'au14_r')")));
                }
                let v = num(val, &kp, 0.0, 1.5)?;
                au_overrides.insert(k.clone(), v);
            }
        }

        let intensity = o.num("intensity", 1.0, 0.0, 1.5)?;

        let veracity = match o.str("veracity")? {
            None => Veracity::Sincere,
            Some(s) => Veracity::parse(s).ok_or_else(|| {
                err(&o.at("veracity"), AnimErrorCode::UnknownName, format!("unknown veracity '{s}' (sincere, guarded, deceptive)"))
            })?,
        };

        let concealed_emotion = match o.str("concealed_emotion")? {
            None => None,
            Some(s) => {
                if !ALL_PRESETS.contains(&s) {
                    return Err(err(&o.at("concealed_emotion"), AnimErrorCode::UnknownName, format!("unknown concealed_emotion preset '{s}'")));
                }
                Some(s.to_string())
            }
        };

        let tell_intensity = o.num("tell_intensity", 0.7, 0.0, 1.0)?;

        let temp_default = match o.str("temperament")? {
            None => 1.0,
            Some(s) => Temperament::parse(s)
                .ok_or_else(|| {
                    err(&o.at("temperament"), AnimErrorCode::UnknownName, format!("unknown temperament '{s}' ({})", Temperament::NAMES.join(", ")))
                })?
                .expressiveness(),
        };
        let expressiveness = o.num("expressiveness", temp_default, 0.0, 1.5)?;

        let asymmetry = match o.get("asymmetry") {
            None => None,
            Some(v) => Some(num(v, &o.at("asymmetry"), -1.0, 1.0)?),
        };

        let gaze = match o.get("gaze") {
            None => None,
            Some(v) => {
                let g: [f32; 2] = vecn(v, &o.at("gaze"), -35.0, 35.0)?;
                Some([g[0].clamp(-25.0, 25.0), g[1].clamp(-18.0, 18.0)])
            }
        };

        let jaw_deg = match o.get("jaw_deg") {
            None => None,
            Some(v) => Some(num(v, &o.at("jaw_deg"), 0.0, 35.0)?),
        };

        let seed = match o.get("seed") {
            None => 1u64,
            Some(v) => {
                let sp = o.at("seed");
                let x = v.as_f64().ok_or_else(|| err(&sp, AnimErrorCode::WrongType, "expected a non-negative integer seed"))?;
                if !x.is_finite() || x < 0.0 || x > 9_007_199_254_740_992.0 {
                    return Err(err(&sp, AnimErrorCode::OutOfRange, "seed must be in 0..=2^53"));
                }
                x as u64
            }
        };

        let speaker_id = if allow_speaker_id {
            match o.str("speaker_id")? {
                None => None,
                Some(s) => {
                    if s.is_empty() || s.len() > MAX_SPEAKER_ID {
                        return Err(err(&o.at("speaker_id"), AnimErrorCode::Limit, format!("speaker_id must be 1..={MAX_SPEAKER_ID} bytes")));
                    }
                    Some(s.to_string())
                }
            }
        } else {
            None
        };

        let micro_life = match o.get("micro_life") {
            None => default_micro_life,
            Some(v) => v.as_bool().ok_or_else(|| err(&o.at("micro_life"), AnimErrorCode::WrongType, "expected a boolean"))?,
        };

        Ok(Self {
            preset: preset.to_string(),
            blend,
            au_overrides,
            intensity,
            veracity,
            concealed_emotion,
            tell_intensity,
            expressiveness,
            asymmetry,
            gaze,
            jaw_deg,
            seed,
            speaker_id,
            micro_life,
        })
    }

    /// Serializes these facial parameters to structured JSON for tool inspection.
    pub fn to_json(&self) -> Json {
        let mut pairs = vec![
            ("preset", Json::Str(self.preset.clone())),
            ("intensity", Json::Num(f64::from(self.intensity))),
            ("veracity", Json::Str(self.veracity.name().to_string())),
            ("tell_intensity", Json::Num(f64::from(self.tell_intensity))),
            ("expressiveness", Json::Num(f64::from(self.expressiveness))),
            ("seed", Json::Num(self.seed as f64)),
            ("micro_life", Json::Bool(self.micro_life)),
        ];
        if !self.blend.is_empty() {
            pairs.push((
                "blend",
                Json::obj(self.blend.iter().map(|(k, v)| (k.clone(), Json::Num(f64::from(*v))))),
            ));
        }
        if !self.au_overrides.is_empty() {
            pairs.push((
                "au_overrides",
                Json::obj(self.au_overrides.iter().map(|(k, v)| (k.clone(), Json::Num(f64::from(*v))))),
            ));
        }
        if let Some(ref c) = self.concealed_emotion {
            pairs.push(("concealed_emotion", Json::Str(c.clone())));
        }
        if let Some(a) = self.asymmetry {
            pairs.push(("asymmetry", Json::Num(f64::from(a))));
        }
        if let Some([y, p]) = self.gaze {
            pairs.push(("gaze", Json::arr([Json::Num(f64::from(y)), Json::Num(f64::from(p))])));
        }
        if let Some(j) = self.jaw_deg {
            pairs.push(("jaw_deg", Json::Num(f64::from(j))));
        }
        if let Some(ref sp) = self.speaker_id {
            pairs.push(("speaker_id", Json::Str(sp.clone())));
        }
        Json::obj(pairs)
    }

    /// Builds the raw base [`AuState`] from `preset` + `blend` + `au_overrides` (before time
    /// envelopes, temperament scaling, veracity tells, or micro-life).
    pub fn compose_base_au(&self) -> AuState {
        let mut st = preset_au(&self.preset).unwrap_or_else(AuState::zero);
        for (name, &w) in &self.blend {
            if let Some(p) = preset_au(name) {
                st.add_scaled(&p, w);
            }
        }
        for (key, &val) in &self.au_overrides {
            if val.is_finite() {
                if let Some((au, mask)) = Au::parse_key(key) {
                    st.set_masked(au, mask, val);
                }
            }
        }
        st
    }
}

/// Evaluates [`FacialParams`] at runtime timestamp `time_s` with real-time speech `lip_flap` in `[0, 1]`.
pub fn evaluate_params_at(params: &FacialParams, time_s: f64, lip_flap: f32) -> AuState {
    let time_s = if time_s.is_finite() && time_s.abs() <= 1e12 { time_s } else { 0.0 };
    let lip_flap = if lip_flap.is_finite() { lip_flap.clamp(0.0, 1.0) } else { 0.0 };
    let intensity = if params.intensity.is_finite() { params.intensity.clamp(0.0, 2.0) } else { 1.0 };
    let expr = if params.expressiveness.is_finite() { params.expressiveness.clamp(0.0, 1.5) } else { 1.0 };
    let (macro_scale, _, head_scale) = temperament_gains(expr);
    let mut st = params.compose_base_au();
    let wrap_f64 = |period: f64| -> f32 { (time_s - specula_core::dmath::floor_f64(time_s / period) * period) as f32 };
    let t_veracity = wrap_f64(3.2 * 1024.0);

    // Dynamic base presets inside continuous runtime playback.
    match params.preset.as_str() {
        "blink" => {
            st.scale_channels(intensity * macro_scale, intensity * head_scale);
            let local_t = wrap_f64(2.6);
            let p = kwon_blink_pulse(local_t, BLINK_TOTAL_S) * intensity;
            st.set(Au::Au45, p);
        }
        "wink" => {
            let local_t = wrap_f64(2.2);
            let p = kwon_blink_pulse(local_t, 0.45) * intensity;
            st.scale_channels(p * macro_scale, p * head_scale);
            st.set_lr(Au::Au46, p, 0.0);
        }
        "talk" => {
            st.scale_channels(intensity * macro_scale, intensity * head_scale);
            if lip_flap <= 0.01 {
                let cyc = (time_s * 3.5 - specula_core::dmath::floor_f64(time_s * 3.5)) as f32;
                let open = (0.5 - 0.5 * cos_turns(cyc)) * intensity;
                apply_speech_visemes(&mut st, cyc, open, expr);
            }
        }
        _ => {
            st.scale_channels(intensity * macro_scale, intensity * head_scale);
        }
    }

    // Apply natural Kwon 2023 asymmetry (86.7% human default when expressiveness > 0.25).
    let asym = natural_asymmetry(params.seed, expr, params.asymmetry);
    st.apply_asymmetry(asym);

    // Apply truthfulness / deception cues (3.2 s continuous conversational cycle).
    apply_veracity_modifiers(
        &mut st,
        params.veracity,
        &params.preset,
        params.concealed_emotion.as_deref(),
        if params.tell_intensity.is_finite() { params.tell_intensity } else { 0.0 },
        t_veracity,
        3.2,
        params.seed,
    );

    // Real-time speech lip_flap modulation (B4 visemes driven by AudioService::sample_lip_flap).
    let speaking = lip_flap > 0.01 || params.preset == "talk";
    if lip_flap > 0.005 {
        let cyc = (time_s * 3.8 - specula_core::dmath::floor_f64(time_s * 3.8)) as f32 + hash_u01(params.seed, 801);
        apply_speech_visemes(&mut st, cyc, lip_flap, expr);
    }

    // Living micro-life (Bentivoglio 1997 blinks, Fang 2015 micro-saccades + eye-head lag, breathing).
    if params.micro_life {
        apply_micro_life(&mut st, time_s, &params.preset, speaking, params.veracity, expr, params.seed);
    }

    if let Some([yaw, pitch]) = params.gaze {
        if yaw.is_finite() {
            st.gaze_deg[0] += yaw;
        }
        if pitch.is_finite() {
            st.gaze_deg[1] += pitch;
        }
    }

    st.clamp_all();
    st
}

/// Lightweight deterministic runtime additive facial controller (presentation-side only).
///
/// Smoothly blends between expressions via Schmidt 2009 / caller-specified transition windows,
/// drives living micro-life (blinks, micro-saccades, breathing) and truthfulness/deception cues,
/// and layers real-time audio `lip_flap` visemes onto any `Pose` (41-bone, 29-bone, or 19-bone).
#[derive(Clone, Debug)]
pub struct FacialController {
    current: FacialParams,
    previous: Option<FacialParams>,
    transition_start_s: f64,
    transition_dur_s: f32,
}

impl FacialController {
    /// Creates a new active facial controller with `params` starting at `now_s`.
    pub fn new(params: FacialParams, now_s: f64) -> Self {
        Self { current: params, previous: None, transition_start_s: now_s, transition_dur_s: 0.0 }
    }

    /// Transitions smoothly to `params` over `blend_s` seconds (defaults to Schmidt 2009 onset
    /// when `blend_s <= 0.0` is not desired; pass `0.0` for an instant snap).
    pub fn set_params(&mut self, params: FacialParams, now_s: f64, blend_s: f32) {
        if blend_s > 1e-4 {
            self.previous = Some(self.current.clone());
            self.transition_start_s = now_s;
            self.transition_dur_s = blend_s.clamp(0.0, 5.0);
        } else {
            self.previous = None;
            self.transition_dur_s = 0.0;
        }
        self.current = params;
    }

    pub fn params(&self) -> &FacialParams {
        &self.current
    }

    pub fn speaker_id(&self) -> Option<&str> {
        self.current.speaker_id.as_deref()
    }

    /// Pure deterministic AU evaluation at `(time_s, lip_flap)`.
    pub fn evaluate_au(&self, time_s: f64, lip_flap: f32) -> AuState {
        let cur = evaluate_params_at(&self.current, time_s, lip_flap);
        if let Some(ref prev) = self.previous {
            if self.transition_dur_s > 1e-4 && time_s >= self.transition_start_s {
                let u = ((time_s - self.transition_start_s) as f32 / self.transition_dur_s).clamp(0.0, 1.0);
                if u < 1.0 {
                    let prev_au = evaluate_params_at(prev, time_s, lip_flap);
                    return prev_au.lerp(&cur, smoothstep(u));
                }
            }
        }
        cur
    }

    /// Evaluates the facial state and applies it additively onto `pose` (unit quaternions,
    /// automatic 41 -> 29 -> 19 rig fallback, zero hip/leg/foot modification).
    pub fn evaluate(&self, skel: &Skeleton, time_s: f64, lip_flap: f32, pose: &mut Pose) {
        let au = self.evaluate_au(time_s, lip_flap);
        let fb = FaceBones::of(skel);
        let au_jaw = (2.8 * au.mean(Au::Au25) + 17.5 * au.mean(Au::Au26) + 27.0 * au.mean(Au::Au27)
            + 2.5 * au.mean(Au::Au16)
            - 1.2 * au.mean(Au::Au24))
            .clamp(0.0, 32.0);
        let lip_active = lip_flap.is_finite() && lip_flap > 0.005;
        let resolve_jaw = |ov: Option<f32>| -> Option<f32> {
            let v = ov.filter(|x| x.is_finite())?;
            Some(if lip_active { v.max(au_jaw) } else { v })
        };
        let blended_jaw = if let Some(ref prev) = self.previous {
            if self.transition_dur_s > 1e-4 && time_s >= self.transition_start_s {
                let u = ((time_s - self.transition_start_s) as f32 / self.transition_dur_s).clamp(0.0, 1.0);
                if u < 1.0 {
                    let w = smoothstep(u);
                    match (resolve_jaw(prev.jaw_deg), resolve_jaw(self.current.jaw_deg)) {
                        (Some(a), Some(b)) => Some(a + (b - a) * w),
                        (Some(a), None) => Some(a + (au_jaw - a) * w),
                        (None, Some(b)) => Some(au_jaw + (b - au_jaw) * w),
                        (None, None) => None,
                    }
                } else {
                    resolve_jaw(self.current.jaw_deg)
                }
            } else {
                resolve_jaw(self.current.jaw_deg)
            }
        } else {
            resolve_jaw(self.current.jaw_deg)
        };
        let mut deltas = Vec::with_capacity(20);
        fb.solve(&au, blended_jaw, &mut deltas);
        FaceBones::apply_to_pose(&deltas, pose);
    }

    /// Hybrid arc-bone + blendshape runtime evaluation: applies only rigid & non-skin interior
    /// bone deltas ([`FaceBones::solve_hybrid`]) onto `pose` and returns the solved [`AuState`]
    /// for driving `BlendshapeLibrary` (`solve_blendshape_weights`) and split L/R dynamic wrinkles
    /// (`solve_wrinkle_weights_lr`) with zero soft-tissue double-displacement.
    pub fn evaluate_hybrid(&self, skel: &Skeleton, time_s: f64, lip_flap: f32, pose: &mut Pose) -> AuState {
        let au = self.evaluate_au(time_s, lip_flap);
        let fb = FaceBones::of(skel);
        let blended_jaw = if let Some(ref prev) = self.previous {
            if self.transition_dur_s > 1e-4 && time_s >= self.transition_start_s {
                let u = ((time_s - self.transition_start_s) as f32 / self.transition_dur_s).clamp(0.0, 1.0);
                if u < 1.0 {
                    let w = smoothstep(u);
                    match (
                        prev.jaw_deg.filter(|x| x.is_finite()),
                        self.current.jaw_deg.filter(|x| x.is_finite()),
                    ) {
                        (Some(a), Some(b)) => Some(a + (b - a) * w),
                        (Some(a), None) => Some(a * (1.0 - w)),
                        (None, Some(b)) => Some(b * w),
                        (None, None) => None,
                    }
                } else {
                    self.current.jaw_deg.filter(|x| x.is_finite())
                }
            } else {
                self.current.jaw_deg.filter(|x| x.is_finite())
            }
        } else {
            self.current.jaw_deg.filter(|x| x.is_finite())
        };
        let mut deltas = Vec::with_capacity(8);
        fb.solve_hybrid(&au, blended_jaw, &mut deltas);
        FaceBones::apply_to_pose(&deltas, pose);
        au
    }
}
