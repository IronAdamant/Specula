//! Motion checks as data: measured numbers with thresholds from the game's `style.toml`, so a
//! failure is an error agents act on rather than a judgement call (docs/design/ANIMATION.md,
//! docs/research/AGENT_GAMEMAKING.md).
//!
//! | check | measures | unit |
//! |---|---|---|
//! | `foot_sliding` | feet's ground speed while their soles are within `contact_m` (2.5 cm) of the ground, weighted `2 − 2^(h/contact)` (the standard foot-skating metric), averaged over contact frames; the fastest frame is reported too | cm/s |
//! | `floating` | how high the lowest sole stays above the ground over the whole subject (a creature that never touches down hovers); for play-once subjects (deaths, leaps, strikes) how high the body (its soles, or its lowest point when it is off its feet) rests at the end | cm |
//! | `hover` | for flyers (`[motion.hover]`): how far the body's lowest point leaves the subject's hover band above the ground (the band is in the check's `band_low_cm` / `band_high_cm`; limit 0) | cm |
//! | `leap_apex` | for leaps (a `takeoff` event carrying the spec height, as the `leap` generator writes): how far the root's apex between takeoff and land misses that height | cm |
//! | `ground_penetration` | how far the lowest joint (or skinned vertex, when a mesh is given) goes below the ground | cm |
//! | `joint_limits` | the largest excess past a graph's `limits` (Euler degrees, rest-relative) | deg |
//! | `pops` | at a transition: the largest per-frame joint jump beyond what the states moved on their own, scaled to a 1.8 m figure (a giant's hand may travel further in a frame than a person's) | cm/frame |
//! | `root_drift` | root-motion travel per cycle against the clip's declared `distance` (in-place clips: the root leaving home) | cm |
//! | `loop_seam` | the joint gap between a looping clip's last and first frame | mm |
//! | `rolling` | for machines: a rig with bones named `wheel*` ([`check_clip`] runs it there by [`check_rolling`], and not for a rig without wheels): each wheel's point touching the ground, its speed from the hub's velocity and the wheel's angular velocity (read from its rotation across the interval; the chain read in f64 from the stored keys), against the ground the clip travels over, in the ground plane; at each frame against the greater of `rolling_cm_s` (the floor) and `rolling_ratio` times that wheel's hub's ground speed at that frame (a slip ratio), raised by what the keys' rounding and the translations' single precision cannot tell (`precision_cm_s`); the worst frame by its slip over its limit (a roll keyed under about 48 keys a turn slips between its keys as it is played, and this reads it: `keys_per_turn_least` in its detail) | cm/s |
//! | `footfalls` | for clips carrying gait metadata (`pattern`/`froude`): measured ground-contact intervals per foot against expected contact order, relative phase (`footfalls_phase`, cycles), and duty factor (`footfalls_duty`) | cycle |
//! | `stride` | for travelling clips carrying gait metadata (`pattern`/`froude`): declared `distance` against hip/leg height for the requested Froude band (Alexander & Jayes C2 §3, `stride_ratio`) or pattern band | ratio |
//!
//! Subjects are clips (moving over the ground at their natural speed), graph states held with
//! parameters (moving at their `match_speed` parameter), and transitions between two parameter
//! sets. Everything is sampled at `sample_hz` (60, a game's frame rate) in the model's own space:
//! y = 0 is the ground. Soles are the skinned vertices each foot bone drives, when the model's
//! mesh is given (the engine and the examples always give it); without one, the foot bone's
//! lowest point, taking the lowest foot of the rest pose as standing on the ground.
//!
//! ```toml
//! [motion]
//! contact_m = 0.025
//! foot_sliding_cm_s = 6.0
//! floating_cm = 2.5
//! ground_penetration_cm = 3.0
//! joint_limits_deg = 5.0
//! pops_cm = 6.0
//! root_drift_cm = 2.0
//! loop_seam_mm = 1.0
//! leap_apex_cm = 5.0
//! rolling_cm_s = 1.0
//! rolling_ratio = 0.002
//! sample_hz = 60
//!
//! [motion.allow]          # what a subject is exempt from: "rig/subject" (* matches anything)
//! "skeleton_runner/*death" = ["joint_limits"]      # the bones fly apart: no joints left to limit
//! "shambler/*walk" = ["foot_sliding:foot_r"]       # one check for one bone: the dragged foot scrapes
//!
//! [motion.hover]          # flyers: the band (cm above the ground) the body's lowest point keeps
//! "wraith/*" = [3, 90]
//! ```
//!
//! A graph state is exempt from what the clips it plays are exempt from (`"shambler/climb"`
//! exempts the state that plays the climb). Checks a subject skips (foot sliding for a play-once
//! clip that doesn't travel, a fall) are listed in the report's `skipped`, so a verdict never
//! claims more than ran.
//!
//! A hover subject has no feet on the ground: `foot_sliding` and `floating` don't apply to it,
//! `hover` does (exempt a flyer's death from it to let it rise away).
//!
//! Foot sliding is measured per foot and reported for the worst one; an exempt foot is left out.

use specula_core::Json;

use crate::clip::LoopMode;
use crate::error::{err, AnimError, AnimErrorCode};
use crate::graph::{AnimGraph, Limit, Value};
use crate::math::{euler_of, math3, qconj, qmul, Affine, V3};
use crate::play::{self, Entry, GraphPlay, GraphPlayer, Graphed, LayerPlay, Scratch, Surroundings, Timing};
use crate::set::{AnimSet, ClipId};
use crate::skeleton::Pose;

pub use crate::gait_checks::{check_footfalls, check_stride, FOOTFALLS_DUTY, FOOTFALLS_PHASE, STRIDE_RATIO};

/// Most frames one subject is sampled at (40 s at 60 Hz).
pub const MAX_FRAMES: usize = 2400;
/// Most notes a report's JSON lists.
pub const MAX_NOTES: usize = 16;
/// Check names, in report order.
pub const CHECKS: [&str; 12] = ["foot_sliding", "floating", "ground_penetration", "joint_limits", "pops", "root_drift", "loop_seam", "hover", "leap_apex", "rolling", "footfalls", "stride"];

/// Thresholds (the `[motion]` table of `style.toml`).
#[derive(Clone, Debug, PartialEq)]
pub struct MotionRules {
    pub contact_m: f32,
    pub foot_sliding_cm_s: f32,
    pub floating_cm: f32,
    pub ground_penetration_cm: f32,
    pub joint_limits_deg: f32,
    pub pops_cm: f32,
    pub root_drift_cm: f32,
    pub loop_seam_mm: f32,
    pub leap_apex_cm: f32,
    /// A wheel's contact point's fastest speed against the ground (`rolling`).
    pub rolling_cm_s: f32,
    /// `rolling`'s slip ratio: past the floor, the limit at a frame is this share of the wheel's
    /// hub's ground speed at that frame.
    pub rolling_ratio: f32,
    /// Maximum pairwise relative touchdown phase error (cycles) for `footfalls`.
    pub footfalls_phase: f32,
    /// Maximum per-foot duty factor error (fraction of cycle) for `footfalls`.
    pub footfalls_duty: f32,
    /// Maximum fractional error against Alexander & Jayes Froude stride prediction (`stride`).
    pub stride_ratio: f32,
    pub sample_hz: f32,
    /// `(subject pattern, checks it is exempt from)`.
    pub allow: Vec<(String, Vec<String>)>,
    /// `(subject pattern, [lowest, highest] cm)`: flyers' hover bands (the first match counts).
    pub hover: Vec<(String, [f32; 2])>,
    /// Where the rules came from (a file path, or "defaults").
    pub source: String,
}

impl Default for MotionRules {
    fn default() -> Self {
        MotionRules {
            contact_m: 0.025,
            foot_sliding_cm_s: 6.0,
            floating_cm: 2.5,
            ground_penetration_cm: 3.0,
            joint_limits_deg: 5.0,
            pops_cm: 6.0,
            root_drift_cm: 2.0,
            loop_seam_mm: 1.0,
            leap_apex_cm: 5.0,
            rolling_cm_s: ROLLING_CM_S,
            rolling_ratio: ROLLING_RATIO,
            footfalls_phase: FOOTFALLS_PHASE,
            footfalls_duty: FOOTFALLS_DUTY,
            stride_ratio: STRIDE_RATIO,
            sample_hz: 60.0,
            allow: Vec::new(),
            hover: Vec::new(),
            source: "defaults".into(),
        }
    }
}

impl MotionRules {
    /// The `[motion]` table of a `style.toml` (defaults for what it leaves out; a file without
    /// the table gives the defaults). Unknown keys in the table are errors.
    pub fn from_toml(text: &str, source: &str) -> Result<MotionRules, AnimError> {
        let doc = specula_core::toml::parse(text).map_err(|e| {
            let mut er = err(&format!("line {}", e.line), AnimErrorCode::Json, format!("{source}: {}", e.message));
            er.offset = Some(e.offset);
            er
        })?;
        let mut r = MotionRules { source: source.to_string(), ..MotionRules::default() };
        let Some(m) = doc.get("motion") else { return Ok(r) };
        let pairs = m.as_object().ok_or_else(|| err("motion", AnimErrorCode::WrongType, "[motion] is a table"))?;
        for (k, v) in pairs {
            let p = format!("motion.{k}");
            let num = |lo: f32, hi: f32| crate::error::num(v, &p, lo, hi);
            match k.as_str() {
                "contact_m" => r.contact_m = num(0.001, 1.0)?,
                "foot_sliding_cm_s" => r.foot_sliding_cm_s = num(0.0, 1e4)?,
                "floating_cm" => r.floating_cm = num(0.0, 1e4)?,
                "ground_penetration_cm" => r.ground_penetration_cm = num(0.0, 1e4)?,
                "joint_limits_deg" => r.joint_limits_deg = num(0.0, 360.0)?,
                "pops_cm" => r.pops_cm = num(0.0, 1e4)?,
                "root_drift_cm" => r.root_drift_cm = num(0.0, 1e5)?,
                "loop_seam_mm" => r.loop_seam_mm = num(0.0, 1e5)?,
                "leap_apex_cm" => r.leap_apex_cm = num(0.0, 1e4)?,
                "rolling_cm_s" => r.rolling_cm_s = num(0.0, 1e4)?,
                "rolling_ratio" => r.rolling_ratio = num(0.0, 1.0)?,
                "footfalls_phase" => r.footfalls_phase = num(0.0, 0.5)?,
                "footfalls_duty" => r.footfalls_duty = num(0.0, 1.0)?,
                "stride_ratio" => r.stride_ratio = num(0.0, 10.0)?,
                "sample_hz" => r.sample_hz = num(10.0, 480.0)?,
                "allow" => {
                    let allow = v.as_object().ok_or_else(|| err(&p, AnimErrorCode::WrongType, "[motion.allow] maps \"rig/subject\" to a list of check names"))?;
                    for (subject, checks) in allow {
                        let cp = format!("{p}.{subject}");
                        let list = checks.as_array().ok_or_else(|| err(&cp, AnimErrorCode::WrongType, "a list of check names"))?;
                        let mut names = Vec::new();
                        for (i, c) in list.iter().enumerate() {
                            let n = c
                                .as_str()
                                .filter(|n| CHECKS.contains(&n.split(':').next().unwrap_or("")))
                                .ok_or_else(|| err(&format!("{cp}[{i}]"), AnimErrorCode::UnknownName, format!("a check name, optionally with a bone (\"foot_sliding:foot_r\"): {}", CHECKS.join(", "))))?;
                            names.push(n.to_string());
                        }
                        r.allow.push((subject.clone(), names));
                    }
                }
                "hover" => {
                    let bands = v.as_object().ok_or_else(|| err(&p, AnimErrorCode::WrongType, "[motion.hover] maps \"rig/subject\" to [lowest_cm, highest_cm]"))?;
                    for (subject, band) in bands {
                        let bp = format!("{p}.{subject}");
                        let pair = band.as_array().filter(|a| a.len() == 2).ok_or_else(|| err(&bp, AnimErrorCode::WrongType, "[lowest_cm, highest_cm]"))?;
                        let lo = crate::error::num(&pair[0], &format!("{bp}[0]"), -1e4, 1e4)?;
                        let hi = crate::error::num(&pair[1], &format!("{bp}[1]"), lo, 1e4)?;
                        r.hover.push((subject.clone(), [lo, hi]));
                    }
                }
                other => return Err(err(&p, AnimErrorCode::UnknownField, format!("'{other}' is not a motion rule (contact_m, foot_sliding_cm_s, floating_cm, ground_penetration_cm, joint_limits_deg, pops_cm, root_drift_cm, loop_seam_mm, leap_apex_cm, rolling_cm_s, rolling_ratio, footfalls_phase, footfalls_duty, stride_ratio, sample_hz, allow, hover)"))),
            }
        }
        Ok(r)
    }

    /// Whether `subject` (`"rig/name"`) is exempt from `check` (for `bone`, when given: an entry
    /// `"check:bone"` exempts that bone only).
    pub fn allows(&self, subject: &str, check: &str, bone: Option<&str>) -> bool {
        self.allow.iter().any(|(pat, checks)| {
            glob(pat, subject)
                && checks.iter().any(|c| match c.split_once(':') {
                    None => c == check,
                    Some((k, b)) => k == check && bone == Some(b),
                })
        })
    }

    /// The hover band (cm) of `subject`, when it is a flyer's.
    pub fn hover_band(&self, subject: &str) -> Option<[f32; 2]> {
        self.hover.iter().find(|(pat, _)| glob(pat, subject)).map(|(_, b)| *b)
    }

    fn limit(&self, check: &str) -> f32 {
        match check {
            "foot_sliding" => self.foot_sliding_cm_s,
            "floating" => self.floating_cm,
            "hover" => 0.0,
            "leap_apex" => self.leap_apex_cm,
            "rolling" => self.rolling_cm_s,
            "footfalls" => self.footfalls_phase,
            "stride" => self.stride_ratio,
            "ground_penetration" => self.ground_penetration_cm,
            "joint_limits" => self.joint_limits_deg,
            "pops" => self.pops_cm,
            "root_drift" => self.root_drift_cm,
            _ => self.loop_seam_mm,
        }
    }

    pub fn to_json(&self) -> Json {
        Json::obj([
            ("source", Json::Str(self.source.clone())),
            ("contact_m", Json::Num(self.contact_m as f64)),
            ("foot_sliding_cm_s", Json::Num(self.foot_sliding_cm_s as f64)),
            ("floating_cm", Json::Num(self.floating_cm as f64)),
            ("ground_penetration_cm", Json::Num(self.ground_penetration_cm as f64)),
            ("joint_limits_deg", Json::Num(self.joint_limits_deg as f64)),
            ("pops_cm", Json::Num(self.pops_cm as f64)),
            ("root_drift_cm", Json::Num(self.root_drift_cm as f64)),
            ("loop_seam_mm", Json::Num(self.loop_seam_mm as f64)),
            ("leap_apex_cm", Json::Num(self.leap_apex_cm as f64)),
            ("rolling_cm_s", Json::Num(self.rolling_cm_s as f64)),
            ("rolling_ratio", Json::Num(self.rolling_ratio as f64)),
            ("footfalls_phase", Json::Num(self.footfalls_phase as f64)),
            ("footfalls_duty", Json::Num(self.footfalls_duty as f64)),
            ("stride_ratio", Json::Num(self.stride_ratio as f64)),
            ("sample_hz", Json::Num(self.sample_hz as f64)),
            ("allow", Json::obj(self.allow.iter().map(|(p, c)| (p.clone(), Json::arr(c.iter().map(|n| Json::Str(n.clone()))))))),
            ("hover", Json::obj(self.hover.iter().map(|(p, b)| (p.clone(), Json::arr([Json::Num(b[0] as f64), Json::Num(b[1] as f64)]))))),
        ])
    }
}

/// `*` matches any run of characters; everything else matches itself.
fn glob(pat: &str, s: &str) -> bool {
    let parts: Vec<&str> = pat.split('*').collect();
    if parts.len() == 1 {
        return pat == s;
    }
    let (first, last) = (parts[0], parts[parts.len() - 1]);
    if !s.starts_with(first) || !s[first.len()..].ends_with(last) || s.len() < first.len() + last.len() {
        return false;
    }
    let mut rest = &s[first.len()..s.len() - last.len()];
    for mid in &parts[1..parts.len() - 1] {
        match rest.find(mid) {
            Some(i) => rest = &rest[i + mid.len()..],
            None => return false,
        }
    }
    true
}

/// One measurement.
#[derive(Clone, Debug, PartialEq)]
pub struct Check {
    pub check: &'static str,
    pub subject: String,
    pub value: f32,
    pub limit: f32,
    pub unit: &'static str,
    /// Within the limit, or exempt.
    pub passed: bool,
    pub exempt: bool,
    /// Seconds into the subject where the worst value was.
    pub at_s: Option<f32>,
    pub bone: Option<String>,
    /// More numbers (e.g. the fastest contact frame, contact fraction).
    pub detail: Vec<(&'static str, f32)>,
}

impl Check {
    pub fn to_json(&self) -> Json {
        let r = |x: f32| Json::Num(specula_core::dmath::round_f64(x as f64 * 1000.0) / 1000.0);
        let mut f = vec![
            ("check", Json::from(self.check)),
            ("subject", Json::Str(self.subject.clone())),
            ("value", r(self.value)),
            ("limit", r(self.limit)),
            ("unit", Json::from(self.unit)),
            ("passed", Json::Bool(self.passed)),
        ];
        if self.exempt {
            f.push(("exempt", Json::Bool(true)));
        }
        if let Some(t) = self.at_s {
            f.push(("at_s", r(t)));
        }
        if let Some(b) = &self.bone {
            f.push(("bone", Json::Str(b.clone())));
        }
        for (k, v) in &self.detail {
            f.push((k, r(*v)));
        }
        Json::obj(f)
    }

    /// The failure as a structured error (`None` when it passed).
    pub fn error_json(&self) -> Option<Json> {
        (!self.passed).then(|| {
            let mut e = self.to_json();
            e.set("error", Json::from(self.check));
            e
        })
    }
}

/// Every check of one or more subjects.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    pub checks: Vec<Check>,
    /// What else an agent should know (a state its parameters don't hold, ...).
    pub notes: Vec<String>,
    /// Checks this subject skipped, with why (`"foot_sliding: off its feet"`).
    pub skipped: Vec<String>,
}

impl Report {
    pub fn failures(&self) -> impl Iterator<Item = &Check> {
        self.checks.iter().filter(|c| !c.passed)
    }

    pub fn passed(&self) -> bool {
        self.checks.iter().all(|c| c.passed)
    }

    /// `{passed, errors: [...], checks: [...]}`: `checks` at most `max_checks`, failures first;
    /// `errors` at most `max_checks` too (the rest counted in `errors_omitted`); notes at most
    /// [`MAX_NOTES`].
    pub fn to_json(&self, max_checks: usize) -> Json {
        let mut sorted: Vec<&Check> = self.checks.iter().collect();
        sorted.sort_by_key(|c| c.passed);
        let shown: Vec<Json> = sorted.iter().take(max_checks).map(|c| c.to_json()).collect();
        let failed = self.failures().count();
        let mut out = vec![
            ("passed", Json::Bool(self.passed())),
            ("errors", Json::arr(self.failures().take(max_checks).filter_map(Check::error_json))),
            ("checks", Json::Arr(shown)),
        ];
        if failed > max_checks {
            out.push(("errors_omitted", Json::from(failed - max_checks)));
        }
        if !self.notes.is_empty() {
            out.push(("notes", Json::arr(self.notes.iter().take(MAX_NOTES).map(|n| Json::Str(n.clone())))));
            if self.notes.len() > MAX_NOTES {
                out.push(("notes_omitted", Json::from(self.notes.len() - MAX_NOTES)));
            }
        }
        if self.checks.len() > max_checks {
            out.push(("checks_omitted", Json::from(self.checks.len() - max_checks)));
        }
        if !self.skipped.is_empty() {
            out.push(("skipped", Json::arr(self.skipped.iter().take(MAX_NOTES).map(|n| Json::Str(n.clone())))));
        }
        Json::obj(out)
    }

    /// The names of the checks skipped (without the reasons), for labels.
    pub fn skipped_checks(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for s in &self.skipped {
            let n = s.split(':').next().unwrap_or(s).to_string();
            if !out.contains(&n) {
                out.push(n);
            }
        }
        out
    }

    /// Names of the checks that passed only because the rules exempt them (`"check"` or
    /// `"check:bone"`), for labels.
    pub fn exemptions(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for c in self.checks.iter().filter(|c| c.exempt) {
            let n = match &c.bone {
                Some(b) if c.check == "foot_sliding" => format!("{}:{b}", c.check),
                _ => c.check.to_string(),
            };
            if !out.contains(&n) {
                out.push(n);
            }
        }
        out
    }
}

/// What a subject did, frame by frame (model space, travel included: the ground is y = 0).
pub(crate) struct Sampled {
    pub(crate) dt: f32,
    /// Bone heads and tails per frame, world-ish (model + travel).
    pub(crate) heads: Vec<Vec<V3>>,
    pub(crate) tails: Vec<Vec<V3>>,
    /// Local poses (joint limits).
    pub(crate) poses: Vec<Pose>,
}

fn tails_of(set: &AnimSet, model: &[Affine]) -> Vec<V3> {
    let s = &set.skeleton;
    model.iter().enumerate().map(|(b, m)| m.apply_point(math3::sub(s.tails[b], s.heads[b]))).collect()
}

fn push_frame(out: &mut Sampled, set: &AnimSet, pose: &Pose, model: &[Affine], travel: V3) {
    out.heads.push(model.iter().map(|m| math3::add(m.t, travel)).collect());
    out.tails.push(tails_of(set, model).into_iter().map(|p| math3::add(p, travel)).collect());
    out.poses.push(pose.clone());
}

fn frames_for(duration: f32, hz: f32) -> usize {
    (specula_core::dmath::ceil(duration * hz) as usize).clamp(2, MAX_FRAMES)
}

/// A clip moving over the ground at its natural speed.
pub(crate) fn sample_clip(set: &AnimSet, id: ClipId, hz: f32) -> Sampled {
    let clip = set.clip(id);
    let n = frames_for(clip.duration, hz);
    let dt = clip.duration / n as f32;
    // A clip with a root translation track travels by itself; others move at their natural speed.
    let v = if set.bound(id).root_t.is_some() { 0.0 } else { clip.speed() };
    let mut out = Sampled { dt, heads: Vec::with_capacity(n + 1), tails: Vec::with_capacity(n + 1), poses: Vec::with_capacity(n + 1) };
    let mut pose = set.skeleton.rest_pose();
    let mut model = Vec::new();
    for k in 0..=n {
        let t = (k as f32 * dt).min(clip.duration);
        crate::blend::sample(&set.skeleton, clip, set.track_bones(id), t, crate::blend::Base::Rest, &mut pose);
        set.skeleton.model_space(&pose, &mut model);
        push_frame(&mut out, set, &pose, &model, [0.0, 0.0, v * t]);
    }
    out
}

/// A play over world times `t0..t1`, moving `speed` model metres per second along +Z plus its
/// extracted root motion.
fn sample_play(g: Graphed, play: &GraphPlay, timing: Timing, t0: f64, t1: f64, hz: f32, speed: f32) -> Sampled {
    let n = frames_for((t1 - t0) as f32, hz);
    let dt = ((t1 - t0) / n as f64) as f32;
    let mut out = Sampled { dt, heads: Vec::with_capacity(n + 1), tails: Vec::with_capacity(n + 1), poses: Vec::with_capacity(n + 1) };
    let mut player = GraphPlayer::new();
    let mut s = Scratch::default();
    let mut root = [0.0f32; 3];
    let mut prev_t = t0;
    for k in 0..=n {
        let t = t0 + (t1 - t0) * k as f64 / n as f64;
        if k > 0 {
            let d = play::root_motion(g, play, timing, prev_t, t, &mut s);
            root = math3::add(root, d);
        }
        prev_t = t;
        let pose = player.evaluate(g, play, timing, t, &Surroundings::default()).clone();
        let travel = math3::add(root, [0.0, 0.0, speed * (t - t0) as f32]);
        let model = player.model().to_vec();
        push_frame(&mut out, g.set, &pose, &model, travel);
    }
    out
}

/// Context every check of a subject shares.
pub(crate) struct Ctx<'a> {
    pub(crate) set: &'a AnimSet,
    pub(crate) rules: &'a MotionRules,
    pub(crate) subject: String,
    /// More subjects whose exemptions apply (a state's clips, `"rig/clip"`).
    pub(crate) also: Vec<String>,
}

impl Ctx<'_> {
    pub(crate) fn allows(&self, check: &str, bone: Option<&str>) -> bool {
        self.rules.allows(&self.subject, check, bone) || self.also.iter().any(|s| self.rules.allows(s, check, bone))
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn check(&self, out: &mut Report, check: &'static str, value: f32, unit: &'static str, at_s: Option<f32>, bone: Option<usize>, detail: Vec<(&'static str, f32)>) {
        self.check_at(out, check, value, self.rules.limit(check), unit, at_s, bone, detail);
    }

    /// As [`Ctx::check`], against a limit the check computed itself (`rolling`'s, which follows
    /// each wheel's hub's speed at the frame).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn check_at(&self, out: &mut Report, check: &'static str, value: f32, limit: f32, unit: &'static str, at_s: Option<f32>, bone: Option<usize>, detail: Vec<(&'static str, f32)>) {
        let exempt = self.allows(check, None);
        let passed = exempt || (value.is_finite() && value <= limit);
        out.checks.push(Check {
            check,
            subject: self.subject.clone(),
            value,
            limit,
            unit,
            passed,
            exempt,
            at_s,
            bone: bone.map(|b| self.set.skeleton.names[b].clone()),
            detail,
        });
    }
}

/// The bones checked as feet: the graph's `feet`, else the clip's footstep bones or gait
/// metadata legs, else bones named `foot*` (or `paw*`/`hoof*`/`tarsus*`/`tarsometatarsus*`).
pub fn feet_of(set: &AnimSet, graph: Option<&AnimGraph>, clip: Option<ClipId>) -> Vec<usize> {
    if let Some(g) = graph.filter(|g| !g.feet.is_empty()) {
        return g.feet.clone();
    }
    let mut out: Vec<usize> = Vec::new();
    if let Some(id) = clip {
        for e in &set.clip(id).events {
            if let Some(b) = set.skeleton.find(&e.data) {
                if (e.name == "footstep" || e.name == "stomp") && !out.contains(&b) {
                    out.push(b);
                }
            }
        }
        if out.is_empty() {
            if let Some(meta) = &set.clip(id).gait {
                for l in &meta.legs {
                    if let Some(b) = set.skeleton.find(&l.bone) {
                        if !out.contains(&b) {
                            out.push(b);
                        }
                    }
                }
            }
        }
    }
    if out.is_empty() {
        out = set.skeleton.names.iter().enumerate().filter(|(_, n)| n.starts_with("foot")).map(|(i, _)| i).collect();
    }
    if out.is_empty() {
        out = set
            .skeleton
            .names
            .iter()
            .enumerate()
            .filter(|(_, n)| {
                n.starts_with("paw")
                    || n.starts_with("hoof")
                    || n.starts_with("tarsus")
                    || n.starts_with("tarsometatarsus")
                    || n.contains("_paw")
                    || n.contains("_hoof")
                    || n.contains("_foot")
            })
            .map(|(i, _)| i)
            .collect();
    }
    out
}

/// Joint limits from every graph of the set (a clip has none of its own).
pub fn limits_of(set: &AnimSet) -> Vec<Limit> {
    let mut out: Vec<Limit> = Vec::new();
    for (_, g) in set.graphs() {
        for l in &g.limits {
            if !out.iter().any(|o| o.bone == l.bone) {
                out.push(l.clone());
            }
        }
    }
    out
}

/// Per foot and frame: the ground contact point (bone head for plantigrade flat feet; distal
/// tip for upright metapodials and arthropod tarsi, travel included) and the sole's height above
/// the ground.
pub(crate) struct FootTrack {
    pub(crate) bone: usize,
    pub(crate) frames: Vec<(V3, f32)>,
}

pub(crate) fn foot_tracks(set: &AnimSet, s: &Sampled, feet: &[usize], mesh: Option<&specula_model::MeshData>) -> Vec<FootTrack> {
    let skel = &set.skeleton;
    // Upright digitigrade/unguligrade metapodials and arthropod tarsi pivot over their distal
    // tip (`tail`) while planted; flat plantigrade feet track their ankle (`head`).
    let use_tail: Vec<bool> = feet
        .iter()
        .map(|&f| {
            let nm = skel.names[f].as_str();
            crate::gen::is_upright_metapodial(skel, f)
                || nm.starts_with("tarsus")
                || nm.starts_with("tarsometatarsus")
                || nm.starts_with("metatarsal")
                || nm.starts_with("metacarpal")
                || nm.starts_with("cannon")
        })
        .collect();
    // Each foot's vertices: those it drives most (at least half the weight).
    let verts: Vec<Vec<u32>> = feet
        .iter()
        .map(|&f| match mesh.filter(|m| m.is_skinned()) {
            Some(m) => (0..m.positions.len() as u32)
                .filter(|&i| {
                    let (j, w) = (m.joints[i as usize], m.weights[i as usize]);
                    (0..4).any(|k| j[k] as usize == f && w[k] >= 128)
                })
                .collect(),
            None => Vec::new(),
        })
        .collect();
    let clearance = feet.iter().map(|&f| skel.heads[f][1].min(skel.tails[f][1])).fold(f32::MAX, f32::min);
    let (mut model, mut skin) = (Vec::new(), Vec::new());
    let mut out: Vec<FootTrack> = feet.iter().map(|&f| FootTrack { bone: f, frames: Vec::with_capacity(s.heads.len()) }).collect();
    for k in 0..s.heads.len() {
        let need_skin = verts.iter().any(|v| !v.is_empty());
        if need_skin {
            skel.model_space(&s.poses[k], &mut model);
            skel.skin_matrices(&model, &mut skin);
        }
        for (i, &f) in feet.iter().enumerate() {
            let contact = if use_tail[i] { s.tails[k][f] } else { s.heads[k][f] };
            let sole = if verts[i].is_empty() {
                s.heads[k][f][1].min(s.tails[k][f][1]) - clearance
            } else {
                let m = mesh.expect("verts come from the mesh");
                verts[i].iter().map(|&vi| skin_vertex(m, &skin, vi as usize)[1]).fold(f32::MAX, f32::min)
            };
            out[i].frames.push((contact, sole));
        }
    }
    out
}

/// One skinned vertex position (linear blend skinning, like `skin::skin_into`).
fn skin_vertex(m: &specula_model::MeshData, skin: &[Affine], i: usize) -> V3 {
    let (j, w) = (m.joints[i], m.weights[i]);
    let mut p = [0.0f32; 3];
    for k in 0..4 {
        if w[k] == 0 {
            continue;
        }
        let q = skin[j[k] as usize].apply_point(m.positions[i]);
        p = math3::add(p, math3::scale(q, w[k] as f32 * (1.0 / 255.0)));
    }
    p
}

/// Feet sliding: the worst foot the rules check is one check; each foot the rules exempt is
/// measured too and reported as its own exempt check (so a label can say what passed only by
/// exemption, and how much that foot slides).
fn foot_sliding(ctx: &Ctx, s: &Sampled, tracks: &[FootTrack], out: &mut Report) {
    if tracks.is_empty() || s.heads.len() < 2 {
        return;
    }
    let skel = &ctx.set.skeleton;
    let h = ctx.rules.contact_m;
    // Per foot: (weighted mean m/s, fastest m/s, when, contact fraction, bone).
    let measure = |tr: &FootTrack| {
        let (mut sum, mut n, mut fastest, mut at) = (0.0f64, 0usize, 0.0f32, 0.0f32);
        for k in 0..tr.frames.len() - 1 {
            let ((p, hp), (q, hq)) = (tr.frames[k], tr.frames[k + 1]);
            let height = 0.5 * (hp + hq);
            if height > h {
                continue;
            }
            let speed = math3::length([q[0] - p[0], 0.0, q[2] - p[2]]) / s.dt;
            let weight = (2.0 - specula_core::dmath::exp2(height.max(0.0) / h)).max(0.0);
            sum += (speed * weight) as f64;
            n += 1;
            if speed > fastest {
                (fastest, at) = (speed, k as f32 * s.dt);
            }
        }
        let mean = if n > 0 { (sum / n as f64) as f32 } else { 0.0 };
        (mean, fastest, at, n as f32 / (tr.frames.len() - 1) as f32, tr.bone)
    };
    let mut worst: Option<(f32, f32, f32, f32, usize)> = None;
    let mut exempt = Vec::new();
    for tr in tracks {
        let m = measure(tr);
        if ctx.allows("foot_sliding", Some(&skel.names[tr.bone])) {
            exempt.push(m);
        } else if worst.is_none_or(|w| m.0 > w.0) {
            worst = Some(m);
        }
    }
    if let Some((mean, fastest, at, contact, foot)) = worst {
        let mut detail = vec![("fastest_cm_s", fastest * 100.0), ("contact", contact)];
        if !exempt.is_empty() {
            detail.push(("exempt_feet", exempt.len() as f32));
        }
        ctx.check(out, "foot_sliding", mean * 100.0, "cm/s", Some(at), Some(foot), detail);
    }
    for (mean, fastest, at, contact, foot) in exempt {
        let mut one = Report::default();
        ctx.check(&mut one, "foot_sliding", mean * 100.0, "cm/s", Some(at), Some(foot), vec![("fastest_cm_s", fastest * 100.0), ("contact", contact)]);
        for c in &mut one.checks {
            (c.exempt, c.passed) = (true, true);
        }
        out.checks.extend(one.checks);
    }
}

/// The lowest sole over the whole subject should reach the ground.
fn floating(ctx: &Ctx, s: &Sampled, tracks: &[FootTrack], out: &mut Report) {
    let mut low: Option<(f32, f32, usize)> = None;
    for tr in tracks {
        for (k, (_, h)) in tr.frames.iter().enumerate() {
            if low.is_none_or(|l| *h < l.0) {
                low = Some((*h, k as f32 * s.dt, tr.bone));
            }
        }
    }
    if let Some((h, at, bone)) = low {
        ctx.check(out, "floating", h.max(0.0) * 100.0, "cm", Some(at), Some(bone), vec![("lowest_sole_m", h)]);
    }
}

/// Scratch for [`lowest_at`].
type SkinScratch = (Vec<Affine>, Vec<Affine>, Vec<V3>, Vec<V3>);

/// The lowest point of the body at frame `k`: skinned vertices with a mesh, else joints (not the
/// root) and bone ends. Travel doesn't change heights.
fn lowest_at(set: &AnimSet, s: &Sampled, mesh: Option<&specula_model::MeshData>, k: usize, scratch: &mut SkinScratch) -> f32 {
    match mesh {
        Some(m) => {
            let (model, sk, pos, nor) = scratch;
            set.skeleton.model_space(&s.poses[k], model);
            set.skeleton.skin_matrices(model, sk);
            crate::skin::skin_into(m, sk, pos, nor);
            pos.iter().map(|p| p[1]).fold(f32::MAX, f32::min)
        }
        None => (1..s.heads[k].len()).flat_map(|b| [s.heads[k][b][1], s.tails[k][b][1]]).fold(f32::MAX, f32::min),
    }
}

/// A play-once subject should come to rest on the ground: how high its lowest point (soles
/// standing, the body lying) is at the end.
fn floating_end(ctx: &Ctx, s: &Sampled, mesh: Option<&specula_model::MeshData>, out: &mut Report) {
    let Some(last) = s.heads.len().checked_sub(1) else { return };
    let h = lowest_at(ctx.set, s, mesh, last, &mut SkinScratch::default());
    ctx.check(out, "floating", h.max(0.0) * 100.0, "cm", Some(last as f32 * s.dt), None, vec![("end_lowest_m", h)]);
}

/// A flyer's lowest point stays within its hover band (every fourth frame and the last).
fn hover(ctx: &Ctx, s: &Sampled, band: [f32; 2], mesh: Option<&specula_model::MeshData>, out: &mut Report) {
    let Some(last) = s.heads.len().checked_sub(1) else { return };
    let mut scratch = SkinScratch::default();
    let (mut worst, mut at, mut low, mut high) = (0.0f32, 0.0f32, f32::MAX, f32::MIN);
    for k in (0..=last).step_by(4).chain((last % 4 != 0).then_some(last)) {
        let h = lowest_at(ctx.set, s, mesh, k, &mut scratch) * 100.0;
        (low, high) = (low.min(h), high.max(h));
        let excess = (band[0] - h).max(h - band[1]).max(0.0);
        if excess > worst {
            (worst, at) = (excess, k as f32 * s.dt);
        }
    }
    ctx.check(out, "hover", worst, "cm", Some(at), None, vec![("lowest_cm", low), ("highest_cm", high), ("band_low_cm", band[0]), ("band_high_cm", band[1])]);
}

fn ground_penetration(ctx: &Ctx, s: &Sampled, mesh: Option<&specula_model::MeshData>, out: &mut Report) {
    if s.heads.is_empty() {
        return;
    }
    // The lowest joint (not the root) or, with a mesh, skinned vertex (labelled with the bone that
    // drives it most); every frame for joints, every fourth plus the last for the mesh.
    let (mut low, mut at, mut bone) = (f32::MAX, 0.0f32, 0usize);
    let last = s.heads.len() - 1;
    let mut end_low = f32::MAX;
    for k in 0..s.heads.len() {
        for b in 1..s.heads[k].len() {
            for p in [s.heads[k][b], s.tails[k][b]] {
                if p[1] < low {
                    (low, at, bone) = (p[1], k as f32 * s.dt, b);
                }
                if k == last {
                    end_low = end_low.min(p[1]);
                }
            }
        }
    }
    let mut detail = Vec::new();
    if let Some(m) = mesh {
        let skel = &ctx.set.skeleton;
        let (mut model, mut sk) = (Vec::new(), Vec::new());
        let (mut pos, mut nor) = (Vec::new(), Vec::new());
        let mut mesh_low = f32::MAX;
        let frames = (0..s.poses.len()).step_by(4).chain((!last.is_multiple_of(4)).then_some(last));
        let mut mesh_end = f32::MAX;
        for k in frames {
            skel.model_space(&s.poses[k], &mut model);
            skel.skin_matrices(&model, &mut sk);
            crate::skin::skin_into(m, &sk, &mut pos, &mut nor);
            // Travel doesn't change heights.
            for (i, p) in pos.iter().enumerate() {
                if k == last {
                    mesh_end = mesh_end.min(p[1]);
                }
                if p[1] < mesh_low {
                    mesh_low = p[1];
                    if mesh_low < low {
                        let driver = if m.is_skinned() {
                            let (j, w) = (m.joints[i], m.weights[i]);
                            j[(0..4).max_by_key(|&q| w[q]).unwrap_or(0)] as usize
                        } else {
                            0
                        };
                        (low, at, bone) = (mesh_low, k as f32 * s.dt, driver);
                    }
                }
            }
        }
        detail.push(("mesh_lowest_m", mesh_low));
        end_low = mesh_end;
    }
    detail.push(("lowest_m", low));
    // Where it ends up: a death should end on the ground, not above it.
    detail.push(("end_lowest_m", end_low));
    ctx.check(out, "ground_penetration", (-low).max(0.0) * 100.0, "cm", Some(at), Some(bone), detail);
}

fn joint_limits(ctx: &Ctx, s: &Sampled, limits: &[Limit], out: &mut Report) {
    if limits.is_empty() {
        return;
    }
    let skel = &ctx.set.skeleton;
    let (mut worst, mut at, mut bone, mut angle) = (0.0f32, 0.0f32, limits[0].bone, 0.0f32);
    for (k, pose) in s.poses.iter().enumerate() {
        for l in limits {
            let rel = qmul(qconj(skel.rest[l.bone].r), pose.local[l.bone].r);
            let e = euler_of(rel);
            for (ax, range) in l.axes.iter().enumerate() {
                let Some([lo, hi]) = range else { continue };
                let excess = (lo - e[ax]).max(e[ax] - hi).max(0.0);
                if excess > worst {
                    (worst, at, bone, angle) = (excess, k as f32 * s.dt, l.bone, e[ax]);
                }
            }
        }
    }
    ctx.check(out, "joint_limits", worst, "deg", Some(at), Some(bone), vec![("angle_deg", angle)]);
}

fn loop_and_drift(ctx: &Ctx, id: ClipId, s: &Sampled, out: &mut Report) {
    let clip = ctx.set.clip(id);
    if let Some(seam) = crate::measure::loop_seam(ctx.set, id) {
        ctx.check(out, "loop_seam", seam * 1000.0, "mm", None, None, Vec::new());
    }
    // Root drift: a root-motion clip's travel against its declared distance; an in-place one's root leaving home.
    let b = ctx.set.bound(id);
    let first = &s.heads[0][0];
    let last = &s.heads[s.heads.len() - 1][0];
    let drift = if b.root_t.is_some() {
        let moved = [last[0] - first[0], 0.0, last[2] - first[2]];
        let expect = if clip.looping == LoopMode::PingPong { 0.0 } else { clip.distance };
        math3::length([moved[0], 0.0, moved[2] - expect])
    } else {
        let home = ctx.set.skeleton.heads[0];
        s.heads.iter().enumerate().map(|(k, h)| math3::length([h[0][0] - home[0], 0.0, h[0][2] - home[2] - clip.speed() * k as f32 * s.dt])).fold(0.0, f32::max)
    };
    ctx.check(out, "root_drift", drift * 100.0, "cm", None, Some(0), Vec::new());
}

/// Checks one clip of `set` (`rig`: its name in subjects, `"rig/clip"`). `mesh`: the model's
/// mesh, for penetration by skinned vertices.
pub fn check_clip(set: &AnimSet, rig: &str, id: ClipId, rules: &MotionRules, mesh: Option<&specula_model::MeshData>) -> Report {
    let clip = set.clip(id);
    let ctx = Ctx { set, rules, subject: format!("{rig}/{}", clip.name), also: Vec::new() };
    let s = sample_clip(set, id, rules.sample_hz);
    let mut out = Report::default();
    // Feet slide only matters for clips that stand or move on them (not deaths, not flyers).
    let feet = feet_of(set, None, Some(id));
    let tracks = foot_tracks(set, &s, &feet, mesh);
    // Feet only matter for clips that stand or move on them (not deaths, not once-off moves).
    let grounded = (clip.looping != LoopMode::Once || clip.distance > 0.0) && !clip.tracks.is_empty();
    // A clip that moves no foot nor anything above one (a flinch on the upper body) leaves the
    // feet where the rest pose has them: nothing to check.
    let skel = &set.skeleton;
    let above = |b: usize, foot: usize| {
        let mut x = Some(foot as u16);
        while let Some(i) = x {
            if i as usize == b {
                return true;
            }
            x = skel.parents[i as usize];
        }
        false
    };
    let moves_feet = set.track_bones(id).iter().any(|&b| feet.iter().any(|&f| above(b as usize, f)));
    let band = rules.hover_band(&ctx.subject);
    match band {
        Some(band) => hover(&ctx, &s, band, mesh, &mut out),
        None if clip.tracks.is_empty() || tracks.is_empty() || clip.off_ground => {}
        None => {
            if grounded {
                foot_sliding(&ctx, &s, &tracks, &mut out);
            }
            if !moves_feet {
            } else if clip.looping != LoopMode::Once {
                floating(&ctx, &s, &tracks, &mut out);
            } else {
                floating_end(&ctx, &s, mesh, &mut out);
            }
        }
    }
    let none = if clip.tracks.is_empty() {
        Some("an empty clip (the rest pose)")
    } else if clip.off_ground {
        Some("an off-ground clip (airborne flight or aquatic swim; set [motion.hover] to check height band)")
    } else if tracks.is_empty() {
        Some("no feet found (a graph's feet, footstep events or bones named foot*)")
    } else {
        None
    };
    let slide_why = none.unwrap_or("a play-once clip that doesn't travel (a graph state that plays it on its feet checks it)");
    let float_why = none.unwrap_or("it moves no foot nor anything above one (an upper-body clip)");
    let expect: &[(&str, &str)] = if band.is_some() {
        &[("hover", ""), ("ground_penetration", ""), ("joint_limits", NO_LIMITS), ("root_drift", "")]
    } else {
        &[("foot_sliding", slide_why), ("floating", float_why), ("ground_penetration", ""), ("joint_limits", NO_LIMITS), ("root_drift", "")]
    };
    ground_penetration(&ctx, &s, mesh, &mut out);
    joint_limits(&ctx, &s, &limits_of(set), &mut out);
    loop_and_drift(&ctx, id, &s, &mut out);
    leap_apex(&ctx, clip, &s, 1.0 / clip.duration.max(1e-6) as f64, &mut out);
    // A machine's wheels roll without slipping; a rig without wheels has nothing to roll, and its
    // report is as it was before the check existed.
    if has_wheels(set) {
        let rolled = check_rolling(set, rig, id, rules);
        out.checks.extend(rolled.checks);
        out.notes.extend(rolled.notes);
        out.skipped.extend(rolled.skipped);
    }
    // Pattern/Froude gait clips also check footfall timing/order and dynamic-similarity stride;
    // clips without gait metadata keep their report unchanged.
    if clip.gait.is_some() {
        crate::gait_checks::footfalls(&ctx, id, &s, &tracks, mesh, &mut out);
        crate::gait_checks::stride(&ctx, id, &mut out);
    }
    skip_missing(&mut out, expect);
    out
}

/// The default of `[motion] rolling_cm_s`: the fastest a wheel's contact point may move against
/// the ground while it rolls (cm/s): the floor of its limit, for slow rolls and a wheel at rest.
pub const ROLLING_CM_S: f32 = 1.0;

/// The default of `[motion] rolling_ratio`: past the floor, the most a wheel's contact point may
/// slip as a share of its hub's ground speed at that frame (a slip ratio, as vehicle dynamics
/// reads a tyre's), before the precision terms ([`check_rolling`]) are added. An exact roll keyed
/// 48 times a turn reads 0.0003 to 0.0008 of its speed on wheels of 20 cm to 20 m, less on smaller
/// ones (measured 2026-12-11 through the engine's f32 player, before the check read in f64:
/// docs/design/EXEMPLARIA.md, stage M; those shares are taken again through the f64 reading,
/// build item 8 of "The rolling check's limit"): 0.002 is two and a half times the most of it,
/// and a fifth of one per cent, under a free-rolling tyre's slip. Read in f64, what the stored
/// keys' rounding can add is the rotation term in the limit, not a share of the speed: the plan's
/// 20 m wheel at Froude 0.01, which read 0.0025 of its speed through the f32 player, is the
/// player's rounding, which the check no longer reads.
pub const ROLLING_RATIO: f32 = 0.002;

/// ε₃₂ = 2⁻²³: read as an angle (rad), the most a unit quaternion rounded once per component to
/// f32 can turn its rotation (docs/design/EXEMPLARIA.md, "The rolling check's limit").
pub const EPS32: f64 = 1.0 / 8_388_608.0;

/// The most a wheel's rotation tracks may turn its chain across the interval for the check to
/// read it: half a turn (rad).
const HALF_TURN: f64 = std::f64::consts::PI;

/// The least length of a rotation track's unnormalised sample (`h`) the rotation term holds at:
/// under it a wheel is read as too fast (D1).
pub const LEAST_H: f64 = 1e-3;

/// D1's rotation term for one wheel over one window `[t0, t1]` (docs/design/EXEMPLARIA.md, "The
/// rolling check's limit"): what the stored keys' rounding can do to the rotation the check reads
/// in f64 across the window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RotationTerm {
    /// Θ (rad): the most the read angle across the window is off by the keys' rounding.
    pub theta: f64,
    /// T (rad): the sum of [`crate::clip::Keys::turned_at_most`] over the chain's rotation tracks.
    pub turned: f64,
    /// The least h of the chain's rotation tracks (1 with none).
    pub least_h: f64,
    /// `Σ_i ε₃₂ W_i / h_i` (rad): the most a sample's rotation is off, which turns the lever's
    /// direction.
    pub lever: f64,
}

impl RotationTerm {
    /// D1's Θ over the window `[t0, t1]` for a chain of `bones` bones (k + 1) whose rotation tracks
    /// are `tracks` (each read with the clip's `wrap`) and of which `turned_rests` have a rest
    /// rotation other than the identity:
    ///
    /// `Θ = (1 + 2×10⁻⁴ (k + 1)) [ Σ_i (ε₃₂/h_i)(D_i + 3 W_i T) + Σ_j ε₃₂ T + 64 (k + 1) 2⁻⁵³ ]`
    ///
    /// i over the tracks (`D_i` by [`crate::clip::Keys::error_change`], `W_i` by
    /// [`crate::clip::Interp::weights`], `h_i` the least h [`crate::clip::Keys::turned_at_most`]
    /// gives), j over the turned rests, T the sum of every track's `turned_at_most`. The factor is
    /// the first order's (products of two errors, each at most `1.5 ε₃₂/h ≤ 1.8 × 10⁻⁴` a bone
    /// where h ≥ 10⁻³), and multiplies the f64 arithmetic's part too.
    pub fn of(tracks: &[&crate::clip::Keys], wrap: Option<f32>, bones: usize, turned_rests: usize, t0: f32, t1: f32) -> RotationTerm {
        let each: Vec<crate::clip::Turned> = tracks.iter().map(|k| k.turned_at_most(t0, t1, wrap)).collect();
        let turned: f64 = each.iter().map(|x| x.most).sum();
        let least_h = each.iter().map(|x| x.least_h).fold(f64::INFINITY, f64::min);
        let (mut sum, mut lever) = (0.0f64, 0.0f64);
        for (keys, x) in tracks.iter().zip(&each) {
            let (w, _) = keys.interp.weights();
            sum += EPS32 / x.least_h * (keys.error_change(t0, t1) + 3.0 * w * turned);
            lever += EPS32 * w / x.least_h;
        }
        sum += turned_rests as f64 * EPS32 * turned;
        sum += 64.0 * bones as f64 * f64::EPSILON / 2.0;
        RotationTerm { theta: (1.0 + 2e-4 * bones as f64) * sum, turned, least_h: if least_h.is_finite() { least_h } else { 1.0 }, lever }
    }

    /// `P_rot` (cm/s), D1: `100 [ r g(T) Θ / span + r |ω| (Σ_i ε₃₂ W_i / h_i) / cos λ ]`, r the
    /// wheel's radius (m), `span` the window (s), `omega` the angular speed read (rad/s), `cos_lambda`
    /// the axle's tilt from level (1 for the lever straight below the hub, as the check reads it
    /// until D4, build item 7, reads the rim's lowest point).
    pub fn cm_s(&self, r: f64, span: f64, omega: f64, cos_lambda: f64) -> f64 {
        100.0 * (r * log_gain(self.turned) * self.theta / span + r * omega * self.lever / cos_lambda)
    }
}

/// `g(T) = (T/2)/sin(T/2)` (1 at 0, π/2 at π): the most the logarithm of a rotation that turns T
/// magnifies an error across its axis (D1).
pub fn log_gain(turned: f64) -> f64 {
    if turned == 0.0 {
        1.0
    } else {
        0.5 * turned / specula_core::dmath::sin_f64(0.5 * turned)
    }
}

/// `rolling`: a machine's wheels roll without slipping (docs/design/EXEMPLARIA.md, stage M, and
/// "The rolling check's limit"). For each bone named `wheel*`, standing on the ground at rest (its
/// head, the wheel's centre, is its radius r above it), the speed against the ground of the
/// wheel's point touching it, at every frame at `sample_hz`, from the clip sampled ε either side
/// (ε = min(dt/4, 1 ms): a rolling wheel's contact point is at rest only at that instant, so a
/// frame-to-frame difference would read the rim's arc). The slip at a frame is
/// `v_hub + ω × (c − hub)` in the ground plane (x, z) only (the contact point accelerates upwards,
/// v²/r, which is not slip).
///
/// **It reads the wheel's chain in f64 from the stored keys** ([`chain_pose_f64`], build item 5
/// of "The rolling check's limit"), taking every decision the engine's f32 player takes, at
/// t − ε and t + ε:
/// - `v_hub`, the hub's velocity: its f64 model translation's displacement over the interval,
///   with the travel of an in-place clip added as the clip declares it (its `distance` over its
///   duration, the only speed an in-place clip gives), or carried in the root of a clip with root
///   motion;
/// - ω, the wheel's angular velocity, from its f64 model rotation (its columns made orthonormal)
///   across the interval: the rotation `R₁R₀ᵀ`, its axis and angle (`atan2(|w|, (tr − 1)/2)`, w
///   the vector of its antisymmetric part) over the interval. This is exact for a constant ω at
///   any ε (a rim point followed across the interval reads a slip of about v(ωε)²/6 on an exact
///   roll, past the ratio once ω passes 110 rad/s);
/// - `c − hub`, the lever from the hub to the contact point: the rim's lowest point at rest, r
///   straight below the hub (as before the f64 reading; the rim's lowest point read from the
///   axle is build item 7).
///
/// ω read so assumes the wheel turns under half a turn across the interval (ω < π / 2ε, 1,571
/// rad/s at ε = 1 ms): over it the rotation's angle is not told from a smaller one the other
/// way. So before it reads a wheel the check bounds, at every frame, the angle the rotation
/// tracks of the wheel and of every bone above it can turn across the interval
/// ([`crate::clip::Keys::turned_at_most`]; a product of rotations turns at most the sum of what
/// each turns), and a wheel whose bound reaches half a turn at any frame is not judged: it is
/// named in `skipped` with that bound, left out of `wheels_checked` and counted in
/// `wheels_too_fast`, never passed. **So is a wheel any of whose chain's rotation tracks has an
/// unnormalised sample shorter than [`LEAST_H`] (10⁻³) in a window** (the least h
/// `turned_at_most` gives): there the normalisation is too ill-conditioned for the rotation
/// term's first order; it is named with its h, and its turn is taken as unbounded. Where no wheel
/// is judged and some are too fast, the `rolling` line is still given, and fails: its value the
/// fastest wheel's bound (rad/s, at its frame and bone; unbounded, so not finite, for a wheel too
/// fast by its h), its limit the most the check reads, π / 2ε (1,571 rad/s at ε = 1 ms), unit
/// `rad/s`, with `wheels`, `wheels_checked` (0) and `wheels_too_fast` in the detail. Each model
/// rotation is read from its matrix's columns made orthonormal (x, then y, then z = x × y): exact
/// for a bone scaled along its own axes, by any scale, constant or changing; a frame sheared or
/// scaled along other axes (a parent scaled unevenly and turned) is read as the rotation of that
/// orthonormalised frame. A wheel that cannot be followed (its f32 matrix, the pose the player
/// takes, has no inverse at the frame, or a column too short to normalise at either sample, in
/// the f32 pose or in the f64 one) is named in `skipped` and not counted.
///
/// **The limit.** Each frame's limit is `max(floor, ratio · |v_hub|) + P_rot + P_trans`: the
/// greater of the floor, the rules' `rolling_cm_s` (by default [`ROLLING_CM_S`]: for slow rolls
/// and a wheel at rest, turning on the spot), and the rules' `rolling_ratio` (by default
/// [`ROLLING_RATIO`]) times the hub's ground speed at that frame, plus:
/// - `P_rot`, what the stored keys' rounding can do to the rotation read in f64 (the keys are
///   taken to be their exact values rounded once to f32, as the `mechanism` generator writes
///   them): [`RotationTerm::cm_s`] of [`RotationTerm::of`] over the frame's window, with
///   `cos λ` 1 (the lever straight below). On the plan's 20 m wheels keyed 30 times a second it is
///   0.029 cm/s; it grows with the radius and with the keys a second (each key's rounding is
///   spread over a shorter interval): 17.9 cm/s on a 1000 m wheel keyed 960 times a second, and
///   twice that at the clip's first and last frames, read over ε;
/// - `P_trans`, the translations' term: `0` when no track in the wheel's chain can move its hub
///   (no `Translation` track on the chain and no track on an ancestor above the wheel), and
///   otherwise `2 ulp(X) / (t₁ − t₀)`, ulp the step of an f32 at the largest coordinate X of the
///   root's or the hub's model translation at the two samples of the player's pose (6.1 cm/s at
///   1,000 m over 2 ms; for a hub within 1 m, 0.006 cm/s at a frame read over 2ε and up to
///   0.0125 cm/s at the clip's first and last frames, read over ε).
///
/// The detail says what the limit was made of at the worst frame: `precision_cm_s`
/// (`P_rot + P_trans`), `precision_rotation_cm_s` and `precision_translation_cm_s`; and
/// `resolution_cm_s`, the greatest `P_rot + P_trans` over every frame read and wheel judged: a
/// slip past the floor or the ratio by less than it may pass at some frame. Where the resolution
/// passes the floor a note names the wheel, its radius, the frame and the part that set it ("its
/// rotation keys are single precision, N a second, over a R m lever", or "its chain's translation
/// reaches X m").
///
/// **The player's own precision, reported and never part of the limit, the verdict or the
/// resolution:** `player_rotation_cm_s`, measured: the most, over the frames read and the wheels
/// judged, of |the slip read through the engine's f32 player (the pose it plays: `Keys::sample`,
/// `blend::sample`, `Skeleton::model_space`) − the slip read in f64|; and
/// `player_translation_cm_s`, derived: the translations' term above at its greatest over the
/// frames read, with its note when it passes the floor ("the root is N m from the origin: a slip
/// under X cm/s cannot be told; keep a clip's root near its origin").
///
/// The check reads a clip at the rules' `sample_hz` (60 a second by default; at least 2 frames,
/// at most [`MAX_FRAMES`]): a roll shorter than about twenty frames (a third of a second) is read
/// at few frames, and a small wheel's worst frame may fall between them. The answer does not say
/// how many frames it read.
///
/// The check is the worst frame by its slip over its limit, reported as that frame's slip and
/// limit, the detail giving the hub's speed there (`hub_speed_cm_s`), `ratio`, `limit_by_ratio`
/// (1 when the ratio, not the floor, set that limit), `floor_cm_s` and the fields above. A roll
/// keyed under about 48 keys a turn slips between its keys as it is played (its angle is a
/// curve through the keys, which leaves the exact angle between them), and this check reads
/// that slip (docs/design/EXEMPLARIA.md, stage M). The detail says why a roll fails:
/// `keys_per_turn_least` is, over the wheels judged, the least of a wheel's keys over the turns
/// it makes ([`keys_per_turn`]: its own rotation track's key intervals over the angle turned
/// from key to key; a wheel that turns less than a thousandth of a turn has none and is left
/// out, and with no wheel turning the field is not given). `ground_speed_cm_s` is the clip's
/// `distance` over its duration, whether the clip carries it in its root or travels in place;
/// `wheels_checked` counts the wheels judged. [`check_clip`] runs it on every clip of a rig with
/// wheels, and not on a rig without them.
pub fn check_rolling(set: &AnimSet, rig: &str, id: ClipId, rules: &MotionRules) -> Report {
    let clip = set.clip(id);
    let skel = &set.skeleton;
    let mut out = Report::default();
    let wheels: Vec<(usize, f32)> = skel.names.iter().enumerate().filter(|(_, n)| n.starts_with("wheel")).map(|(b, _)| (b, skel.heads[b][1])).collect();
    if wheels.is_empty() {
        out.skipped.push("rolling: no wheels (bones named wheel*)".into());
        return out;
    }
    // What its generator said about its keys (a rate held under what its wheels needed).
    out.notes.extend(clip.notes.iter().map(|n| format!("rolling: clip '{}' {n}", clip.name)));
    let v = if set.bound(id).root_t.is_some() { 0.0 } else { clip.speed() };
    let n = frames_for(clip.duration, rules.sample_hz);
    let dt = clip.duration / n as f32;
    let eps = (0.25 * dt).min(1e-3);
    // Frame k: its time and the interval it is read over (one-sided at the clip's ends).
    let frame = |k: usize| {
        let t = (k as f32 * dt).min(clip.duration);
        (t, (t - eps).max(0.0), (t + eps).min(clip.duration))
    };
    let (wrap, tracked) = (clip.wrap(), set.track_bones(id));
    // Each wheel's chain (the wheel up to the root): the rotation term over its rotation tracks at
    // every frame, the densest of its rotation tracks (keys a second, for the note), and whether
    // any track on the chain can move the hub (translation on any bone in the chain, or any track
    // on an ancestor above the wheel).
    struct Chain {
        terms: Vec<RotationTerm>,
        keys_a_second: f64,
        hub_moves: bool,
    }
    // Wheels that may turn half a turn or more across the interval at some frame, or whose
    // sample is too short to normalise soundly (h under LEAST_H): not judged. (bone, time,
    // bound in rad/s, the h where that is why.)
    let mut fast: Vec<(usize, f32, f64, Option<f64>)> = Vec::new();
    let mut chains: Vec<Chain> = Vec::with_capacity(wheels.len());
    for &(b, _) in &wheels {
        let mut chain = vec![b];
        while let Some(p) = skel.parents[chain[chain.len() - 1]] {
            chain.push(usize::from(p));
        }
        let hub_moves = clip.tracks.iter().zip(tracked).any(|(tr, &tb)| {
            let tb = usize::from(tb);
            chain.contains(&tb) && (tr.channel == crate::clip::Channel::Translation || tb != b)
        });
        let tracks: Vec<&crate::clip::Keys> = clip.tracks.iter().zip(tracked).filter(|(tr, &tb)| tr.channel == crate::clip::Channel::Rotation && chain.contains(&usize::from(tb))).map(|(tr, _)| &tr.keys).collect();
        let turned_rests = chain.iter().filter(|&&c| skel.rest[c].r != crate::math::QID).count();
        let keys_a_second = tracks.iter().filter(|k| k.times.len() >= 2).map(|k| (k.times.len() - 1) as f64 / (f64::from(k.times[k.times.len() - 1]) - f64::from(k.times[0]))).fold(0.0f64, f64::max);
        let mut terms = Vec::with_capacity(n + 1);
        for k in 0..=n {
            let (t, t0, t1) = frame(k);
            let term = RotationTerm::of(&tracks, wrap, chain.len(), turned_rests, t0, t1);
            if term.turned >= HALF_TURN || term.turned.is_nan() {
                fast.push((b, t, term.turned / (f64::from(t1) - f64::from(t0)), None));
                break;
            }
            if term.least_h < LEAST_H {
                fast.push((b, t, f64::INFINITY, Some(term.least_h)));
                break;
            }
            terms.push(term);
        }
        chains.push(Chain { terms, keys_a_second, hub_moves });
    }
    let (mut pose, mut model) = (skel.rest_pose(), Vec::new());
    let mut at = |t: f32, model: &mut Vec<Affine>| {
        crate::blend::sample(skel, clip, set.track_bones(id), t, crate::blend::Base::Rest, &mut pose);
        skel.model_space(&pose, model);
    };
    let (mut before, mut after) = (Vec::new(), Vec::new());
    let (floor, ratio) = (f64::from(rules.rolling_cm_s), f64::from(rules.rolling_ratio));
    // The worst frame: the greatest slip over that frame's limit (ties: the greater slip).
    let mut worst = Worst { excess: -1.0, slip_cm_s: 0.0, limit_cm_s: rules.rolling_cm_s, hub_cm_s: 0.0, rotation_cm_s: 0.0, translation_cm_s: 0.0, by_ratio: false, at_s: 0.0, bone: wheels[0].0 };
    // The greatest translations' term over the clip (the player's derived figure), with the
    // coordinate it came from.
    let mut far = (0.0f64, 0.0f32);
    // The greatest P_rot + P_trans over the frames read and the wheels judged: (its value, the
    // wheel, its radius, the time, P_rot there, the coordinate P_trans came from there, the
    // wheel's rotation keys a second).
    let mut coarsest = (0.0f64, wheels[0].0, 0.0f32, 0.0f32, 0.0f64, 0.0f32, 0.0f64);
    // The most |f32 slip − f64 slip| (the player's measured figure).
    let mut player = 0.0f64;
    // Wheels that cannot be followed at some frame: not followed, and named in `skipped`, so that
    // `wheels_checked` says how many the value covers (the wheel, the time, and why).
    let mut lost: Vec<(usize, f32, &str)> = Vec::new();
    // In the ground plane (x, z), in cm/s.
    let plane = |x: f64, z: f64| (x * x + z * z).sqrt() * 100.0;
    for k in 0..=n {
        let (t, t0, t1) = frame(k);
        at(t, &mut model);
        at(t0, &mut before);
        at(t1, &mut after);
        let span = f64::from(t1) - f64::from(t0);
        for (w_i, &(b, r)) in wheels.iter().enumerate() {
            if lost.iter().any(|&(x, ..)| x == b) || fast.iter().any(|&(x, ..)| x == b) {
                continue;
            }
            let (m0, m1) = (&before[b], &after[b]);
            // Found on the f32 pose the player takes, as before the f64 reading.
            let (Some(_), Some(r0), Some(r1)) = (crate::math::inverse(&model[b]), orthonormal(m0), orthonormal(m1)) else {
                lost.push((b, t, "its matrix has no inverse at that time (scaled to nothing)"));
                continue;
            };
            // The same wheel read in f64 from the stored keys (the chain's last transform).
            let (p0, p1) = (chain_pose_f64(skel, clip, tracked, b, t0), chain_pose_f64(skel, clip, tracked, b, t1));
            let (a0, a1) = (p0[p0.len() - 1].1, p1[p1.len() - 1].1);
            let (Some(q0), Some(q1)) = (orthonormal_cols(a0.cols), orthonormal_cols(a1.cols)) else {
                lost.push((b, t, "its pose read in f64 has a column too short to normalise at that time"));
                continue;
            };
            // The slip from a hub's two translations and a wheel's two rotations, with the
            // in-place travel v·Δt, and the lever r straight below the hub: (slip, hub speed, |ω|).
            let slip_of = |h0: [f64; 3], h1: [f64; 3], r0: &[[f64; 3]; 3], r1: &[[f64; 3]; 3]| {
                let mut hub: [f64; 3] = std::array::from_fn(|i| h1[i] - h0[i]);
                hub[2] += f64::from(v) * span;
                let hub = hub.map(|d| d / span);
                let lever = [0.0, -f64::from(r), 0.0];
                let w = angular_velocity(r0, r1, span);
                let spin = [w[1] * lever[2] - w[2] * lever[1], w[2] * lever[0] - w[0] * lever[2], w[0] * lever[1] - w[1] * lever[0]];
                (plane(hub[0] + spin[0], hub[2] + spin[2]), plane(hub[0], hub[2]), (w[0] * w[0] + w[1] * w[1] + w[2] * w[2]).sqrt())
            };
            // The player's reading (its displacement in f64 from the matrices' own f32 entries:
            // added to a point a long way from the start, single precision would read the
            // difference to a few µm), beside the f64 reading the check judges.
            let (slip32, ..) = slip_of(m0.t.map(f64::from), m1.t.map(f64::from), &r0, &r1);
            let (slip_cm_s, hub_cm_s, omega) = slip_of(a0.t, a1.t, &q0, &q1);
            player = player.max((slip32 - slip_cm_s).abs());
            // The player's derived translation precision (`far`) always tracks the player's pose
            // coordinate; `P_trans` in the f64 check's limit is 0 when no track in the wheel's
            // chain can move its hub.
            let most = [m0.t, m1.t, before[0].t, after[0].t].iter().flatten().fold(0.0f32, |m, &x| m.max(x.abs()));
            let player_trans = 2.0 * ulp_f32(most) / span * 100.0;
            if player_trans > far.0 {
                far = (player_trans, most);
            }
            let translation = if chains[w_i].hub_moves { player_trans } else { 0.0 };
            let rotation = chains[w_i].terms[k].cm_s(f64::from(r), span, omega, 1.0);
            if rotation + translation > coarsest.0 {
                coarsest = (rotation + translation, b, r, t, rotation, most, chains[w_i].keys_a_second);
            }
            let limit = floor.max(ratio * hub_cm_s) + rotation + translation;
            let excess = if limit > 0.0 { slip_cm_s / limit } else if slip_cm_s > 0.0 { f64::INFINITY } else { 0.0 };
            if excess > worst.excess || (excess == worst.excess && slip_cm_s > f64::from(worst.slip_cm_s)) {
                worst = Worst { excess, slip_cm_s: slip_cm_s as f32, limit_cm_s: limit as f32, hub_cm_s: hub_cm_s as f32, rotation_cm_s: rotation, translation_cm_s: translation, by_ratio: ratio * hub_cm_s > floor, at_s: t, bone: b };
            }
        }
    }
    lost.sort_by_key(|&(b, ..)| b);
    for &(b, t, why) in &lost {
        out.skipped.push(format!("rolling: '{}' not followed at {t} s: {why}", skel.names[b]));
    }
    for &(b, t, most, h) in &fast {
        out.skipped.push(match h {
            None => format!(
                "rolling: '{}' not judged: at {t} s it may turn {most:.0} rad/s, half a turn or more across the check's {:.2} ms interval (the check reads a wheel's turn from its rotation across that interval, which tells only turns under half a turn)",
                skel.names[b],
                2000.0 * eps
            ),
            Some(h) => format!(
                "rolling: '{}' not judged: at {t} s a rotation track of its chain has an unnormalised sample as short as {h:.2e} across the check's {:.2} ms interval, under {LEAST_H:e} (its keys' rounding is not bounded there: read as too fast)",
                skel.names[b],
                2000.0 * eps
            ),
        });
    }
    let checked = wheels.len() - lost.len() - fast.len();
    if checked == 0 && !fast.is_empty() {
        // Every wheel that could be followed is too fast to read: the line is given, never
        // passed, as the fastest wheel's bound on its turn (rad/s) against the most the check
        // reads (half a turn across its 2ε interval), with the wheels not judged counted, and
        // the clip's notes kept (they reach an agent through this line only).
        let (b, t, most, _) = fast.iter().fold(fast[0], |m, &f| if f.2 > m.2 { f } else { m });
        let ctx = Ctx { set, rules, subject: format!("{rig}/{}", clip.name), also: Vec::new() };
        let readable = std::f64::consts::PI / (2.0 * f64::from(eps));
        let detail = vec![("wheels", wheels.len() as f32), ("wheels_checked", 0.0), ("wheels_too_fast", fast.len() as f32)];
        ctx.check_at(&mut out, "rolling", most as f32, readable as f32, "rad/s", Some(t), Some(b), detail);
        return out;
    }
    if checked == 0 {
        out.skipped.push("rolling: no wheel could be followed".into());
        return out;
    }
    if far.0 > floor {
        out.notes.push(format!("rolling: the root is {:.0} m from the origin: a slip under {:.2} cm/s cannot be told; keep a clip's root near its origin", far.1, far.0));
    }
    let (resolution, cb, cr, ct, crot, cmost, keys_rate) = coarsest;
    if resolution > floor {
        let part = if crot >= resolution - crot { format!("its rotation keys are single precision, {keys_rate:.0} a second, over a {cr} m lever") } else { format!("its chain's translation reaches {cmost:.0} m") };
        out.notes.push(format!("rolling: '{}' (r {cr} m) at {ct} s: a slip under {resolution:.2} cm/s above its floor cannot be told: {part}", skel.names[cb]));
    }
    let ctx = Ctx { set, rules, subject: format!("{rig}/{}", clip.name), also: Vec::new() };
    // The ground the rig covers: the clip's declared travel over its duration, whether the clip
    // carries it in its root or travels in place.
    let ground = clip.speed() * 100.0;
    let mut detail = vec![
        ("hub_speed_cm_s", worst.hub_cm_s),
        ("ratio", rules.rolling_ratio),
        ("limit_by_ratio", if worst.by_ratio { 1.0 } else { 0.0 }),
        ("floor_cm_s", rules.rolling_cm_s),
        ("precision_cm_s", (worst.rotation_cm_s + worst.translation_cm_s) as f32),
        ("precision_rotation_cm_s", worst.rotation_cm_s as f32),
        ("precision_translation_cm_s", worst.translation_cm_s as f32),
        ("resolution_cm_s", resolution as f32),
        ("player_rotation_cm_s", player as f32),
        ("player_translation_cm_s", far.0 as f32),
        ("ground_speed_cm_s", ground),
    ];
    let judged = |b: usize| !lost.iter().any(|&(x, ..)| x == b) && !fast.iter().any(|&(x, ..)| x == b);
    let least = wheels.iter().filter(|(b, _)| judged(*b)).filter_map(|&(b, _)| keys_per_turn(clip, &skel.names[b])).fold(None, |m: Option<f32>, k| Some(m.map_or(k, |m| m.min(k))));
    if let Some(k) = least {
        detail.push(("keys_per_turn_least", k));
    }
    detail.extend([("wheels", wheels.len() as f32), ("wheels_checked", checked as f32)]);
    if !fast.is_empty() {
        detail.push(("wheels_too_fast", fast.len() as f32));
    }
    ctx.check_at(&mut out, "rolling", worst.slip_cm_s, worst.limit_cm_s, "cm/s", Some(worst.at_s), Some(worst.bone), detail);
    out
}

/// A model rotation from an affine's columns made orthonormal: x normalised, y with its part
/// along x taken out and normalised, z = x × y (as columns, in f64). `None` where x or y is
/// (nearly) nothing.
fn orthonormal(m: &Affine) -> Option<[[f64; 3]; 3]> {
    orthonormal_cols([m.cols[0].map(f64::from), m.cols[1].map(f64::from), m.cols[2].map(f64::from)])
}

/// As [`orthonormal`], from columns in f64 (the chain's f64 pose, [`chain_pose_f64`]).
fn orthonormal_cols(cols: [[f64; 3]; 3]) -> Option<[[f64; 3]; 3]> {
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let unit = |a: [f64; 3]| {
        let l = dot(a, a).sqrt();
        (l > 1e-12 && l.is_finite()).then(|| a.map(|x| x / l))
    };
    let x = unit(cols[0])?;
    let c1 = cols[1];
    let along = dot(x, c1);
    let y = unit([c1[0] - along * x[0], c1[1] - along * x[1], c1[2] - along * x[2]])?;
    let z = [x[1] * y[2] - x[2] * y[1], x[2] * y[0] - x[0] * y[2], x[0] * y[1] - x[1] * y[0]];
    Some([x, y, z])
}

/// A bone's model transform in f64: `p' = t + Σ cols[k] p[k]` (its rotation's columns, each
/// times the bone's scale along it, composed down the chain).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Affine64 {
    pub cols: [[f64; 3]; 3],
    pub t: [f64; 3],
}

impl Affine64 {
    /// `self ∘ inner`: `inner` applied first.
    fn then_after(&self, inner: &Affine64) -> Affine64 {
        let apply = |v: [f64; 3]| -> [f64; 3] { std::array::from_fn(|r| self.cols[0][r] * v[0] + self.cols[1][r] * v[1] + self.cols[2][r] * v[2]) };
        let t = apply(inner.t);
        Affine64 { cols: [apply(inner.cols[0]), apply(inner.cols[1]), apply(inner.cols[2])], t: std::array::from_fn(|r| t[r] + self.t[r]) }
    }
}

/// The model transforms of the chain from the root down to `bone` at clip time `t`, read in f64
/// from the stored f32 keys and the stored rest (docs/design/EXEMPLARIA.md, "The rolling check's
/// limit", D1 and build item 3): root first, `(bone index, model transform)`, the last `bone`'s.
/// `bones[i]` is the skeleton bone of `clip.tracks[i]`, as [`crate::blend::sample`] takes it.
///
/// Each bone's local transform is made as [`crate::blend::sample`] makes it with
/// [`crate::blend::Base::Rest`], every branch taken as it takes it, and in f64: the rest, widened,
/// where a bone has no track of a channel; the rest's translation plus the sampled one; the
/// rest's rotation times the sampled one (the sample alone where the stored rest rotation is
/// the identity, as the player decides it); the rest's scale times the sampled one; each
/// sample by [`crate::clip::Keys::sample_f64`] with the clip's `wrap`. **The rest's rotation is
/// made unit in f64** (a stated divergence, as a stored key is: the player takes the stored
/// quaternion as it is; the f64 reading takes the rotation it stands for). The local transform
/// is then its rotation's columns (the form of [`crate::math::qcols`]) each times its scale,
/// and its translation; and the chain is composed parent first, as
/// [`crate::skeleton::Skeleton::model_space`] composes it. [`check_rolling`] reads it (build
/// item 5): the wheel's hub (the last
/// translation), its rotation (the last columns, made orthonormal by the check), the other
/// bones' translations and column lengths (D2's terms).
pub fn chain_pose_f64(skel: &crate::skeleton::Skeleton, clip: &crate::clip::Clip, bones: &[u16], bone: usize, t: f32) -> Vec<(usize, Affine64)> {
    use crate::clip::Channel;
    let mut chain = vec![bone];
    while let Some(p) = skel.parents[chain[chain.len() - 1]] {
        chain.push(usize::from(p));
    }
    chain.reverse();
    let wrap = clip.wrap();
    let mut out: Vec<(usize, Affine64)> = Vec::with_capacity(chain.len());
    for &b in &chain {
        let rest = skel.rest[b];
        let (mut tr, mut sc) = (rest.t.map(f64::from), rest.s.map(f64::from));
        // The rest's rotation made unit (a quaternion of no length is what `qcols` reads it as,
        // the identity).
        let rest_r = rest.r.map(f64::from);
        let l = (rest_r[0] * rest_r[0] + rest_r[1] * rest_r[1] + rest_r[2] * rest_r[2] + rest_r[3] * rest_r[3]).sqrt();
        let rest_unit = if l > 1e-12 { rest_r.map(|x| x / l) } else { [0.0, 0.0, 0.0, 1.0] };
        let mut rot = rest_unit;
        for (track, &tb) in clip.tracks.iter().zip(bones) {
            if usize::from(tb) != b {
                continue;
            }
            let v = track.keys.sample_f64(t, track.channel == Channel::Rotation, wrap);
            match track.channel {
                Channel::Translation => tr = std::array::from_fn(|k| tr[k] + v[k]),
                Channel::Rotation => rot = if rest.r == crate::math::QID { v } else { qmul64(rest_unit, v) },
                Channel::Scale => sc = std::array::from_fn(|k| sc[k] * v[k]),
            }
        }
        let c = qcols64(rot);
        let local = Affine64 { cols: [c[0].map(|x| x * sc[0]), c[1].map(|x| x * sc[1]), c[2].map(|x| x * sc[2])], t: tr };
        let model = match out.last() {
            Some((_, parent)) => parent.then_after(&local),
            None => local,
        };
        out.push((b, model));
    }
    out
}

/// [`crate::math::qmul`] in f64: `b` applied first.
fn qmul64(a: [f64; 4], b: [f64; 4]) -> [f64; 4] {
    [
        a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
        a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ]
}

/// [`crate::math::qcols`] in f64: the rotation matrix columns of unit `q`.
fn qcols64(q: [f64; 4]) -> [[f64; 3]; 3] {
    let [x, y, z, w] = q;
    let (xx, yy, zz) = (x * x, y * y, z * z);
    let (xy, xz, yz) = (x * y, x * z, y * z);
    let (wx, wy, wz) = (w * x, w * y, w * z);
    [
        [1.0 - 2.0 * (yy + zz), 2.0 * (xy + wz), 2.0 * (xz - wy)],
        [2.0 * (xy - wz), 1.0 - 2.0 * (xx + zz), 2.0 * (yz + wx)],
        [2.0 * (xz + wy), 2.0 * (yz - wx), 1.0 - 2.0 * (xx + yy)],
    ]
}

/// The angular velocity (rad/s, model space) that turns rotation `r0` into `r1` (columns) in
/// `span` seconds at a constant rate: the axis and angle of `Δ = R₁R₀ᵀ` (under half a turn), its
/// angle `atan2(|w|, (tr Δ − 1)/2)` with `w = sin θ · axis` from Δ's antisymmetric part.
fn angular_velocity(r0: &[[f64; 3]; 3], r1: &[[f64; 3]; 3], span: f64) -> [f64; 3] {
    // Δ[i][k] = Σⱼ R₁[i][j] R₀[k][j]; a column j holds R[·][j].
    let d = |i: usize, k: usize| (0..3).map(|j| r1[j][i] * r0[j][k]).sum::<f64>();
    let w = [0.5 * (d(2, 1) - d(1, 2)), 0.5 * (d(0, 2) - d(2, 0)), 0.5 * (d(1, 0) - d(0, 1))];
    let s = (w[0] * w[0] + w[1] * w[1] + w[2] * w[2]).sqrt();
    if s == 0.0 {
        return [0.0; 3];
    }
    let theta = specula_core::dmath::atan2_f64(s, 0.5 * (d(0, 0) + d(1, 1) + d(2, 2) - 1.0));
    w.map(|x| x / s * theta / span)
}

/// The step of an f32 at `x`'s magnitude (the next f32 up from |x|, less |x|), in f64.
fn ulp_f32(x: f32) -> f64 {
    let x = x.abs();
    f64::from(f32::from_bits(x.to_bits() + 1)) - f64::from(x)
}

/// `rolling`'s worst frame: its slip over its limit, and what the limit was made of there.
struct Worst {
    excess: f64,
    slip_cm_s: f32,
    limit_cm_s: f32,
    hub_cm_s: f32,
    /// The precision terms in that limit: the rotation's (`P_rot`) and the translations'.
    rotation_cm_s: f64,
    translation_cm_s: f64,
    /// Whether the limit there was the ratio of the hub's speed (past the floor).
    by_ratio: bool,
    at_s: f32,
    bone: usize,
}

/// The keys a turn of `bone` in `clip`: its own rotation track's key intervals over the turns it
/// makes, the angle turned from each key to the next (the shorter way round) summed over the
/// track and divided by a whole turn. `None` for a bone with no rotation track, or one that turns
/// less than a thousandth of a turn. (A track keyed under two keys a turn reads more keys a turn
/// than it has: from key to key it is read the shorter way round.)
pub fn keys_per_turn(clip: &crate::clip::Clip, bone: &str) -> Option<f32> {
    let track = clip.tracks.iter().find(|t| t.bone == bone && t.channel == crate::clip::Channel::Rotation)?;
    let v = &track.keys.values;
    let mut turned = 0.0f64;
    for w in v.windows(2) {
        // The angle between two unit quaternions a and b (b's sign taken so that they are on one
        // side): |b − a| = 2 sin(θ/2) and |b + a| = 2 cos(θ/2), θ half the rotation between them.
        let dot: f64 = (0..4).map(|i| f64::from(w[0][i]) * f64::from(w[1][i])).sum();
        let s = if dot < 0.0 { -1.0 } else { 1.0 };
        let (mut diff, mut sum) = (0.0f64, 0.0f64);
        for i in 0..4 {
            let (a, b) = (f64::from(w[0][i]), s * f64::from(w[1][i]));
            diff += (b - a) * (b - a);
            sum += (b + a) * (b + a);
        }
        turned += 4.0 * specula_core::dmath::atan2_f64(diff.sqrt(), sum.sqrt());
    }
    let turns = turned / std::f64::consts::TAU;
    (turns >= 1e-3).then(|| ((v.len() - 1) as f64 / turns) as f32)
}

/// Whether the rig declares wheels (bones named `wheel*`): `rolling` applies to it.
fn has_wheels(set: &AnimSet) -> bool {
    set.skeleton.names.iter().any(|n| n.starts_with("wheel"))
}

/// Checks poses recorded from outside the animation (a ragdoll's, from physics; A4): `poses`
/// are local poses `dt` seconds apart in model space, the ground at y = 0 as for clips. Runs
/// ground penetration, where the body comes to rest (`floating`, at the last frame), joint
/// limits against `limits` and pops where physics takes over (the first frames): a joint jumping
/// off the path it was moving on (the change of its per-frame motion, so a fast smooth fall isn't
/// a pop and a teleport is), per frame at the rules' `sample_hz` (a change of motion over a
/// 30 Hz tick is four 60 Hz frames' worth) and scaled to a 1.8 m figure like the transition check.
pub fn check_frames(set: &AnimSet, subject: &str, poses: &[Pose], dt: f32, limits: &[Limit], rules: &MotionRules, mesh: Option<&specula_model::MeshData>) -> Report {
    let ctx = Ctx { set, rules, subject: subject.to_string(), also: Vec::new() };
    let mut s = Sampled { dt, heads: Vec::with_capacity(poses.len()), tails: Vec::with_capacity(poses.len()), poses: Vec::with_capacity(poses.len()) };
    let mut model = Vec::new();
    for p in poses.iter().take(MAX_FRAMES) {
        if p.local.len() != set.skeleton.len() {
            continue;
        }
        set.skeleton.model_space(p, &mut model);
        push_frame(&mut s, set, p, &model, [0.0; 3]);
    }
    let mut out = Report::default();
    if s.heads.len() < 2 {
        out.skipped.push("all: fewer than two frames recorded".into());
        return out;
    }
    ground_penetration(&ctx, &s, mesh, &mut out);
    floating_end(&ctx, &s, mesh, &mut out);
    joint_limits(&ctx, &s, limits, &mut out);
    // Pops where physics takes over (the first frames): the largest change of a joint's
    // per-frame motion (second difference). Later ones are impacts, which physics resolves.
    let height = set.skeleton.heads.iter().chain(&set.skeleton.tails).map(|p| p[1]).fold(0.0f32, f32::max).max(0.1);
    let to_human = 1.8 / height;
    // A second difference grows with the square of the step: bring it to sample_hz frames.
    let ratio = 1.0 / (rules.sample_hz * dt).max(1e-3);
    let per_frame = ratio * ratio;
    let (mut worst, mut at, mut bone) = (0.0f32, 0.0f32, 0usize);
    for k in 2..s.heads.len().min(TAKEOVER_FRAMES) {
        for b in 1..s.heads[k].len() {
            let (p0, p1, p2) = (s.heads[k - 2][b], s.heads[k - 1][b], s.heads[k][b]);
            let d = math3::length(math3::sub(math3::sub(p2, p1), math3::sub(p1, p0)));
            if d > worst {
                (worst, at, bone) = (d, k as f32 * dt, b);
            }
        }
    }
    ctx.check(&mut out, "pops", worst * per_frame * 100.0 * to_human, "cm", Some(at), Some(bone), vec![("unscaled_cm", worst * per_frame * 100.0), ("recorded_cm", worst * 100.0), ("frame_s", dt)]);
    if limits.is_empty() {
        out.skipped.push(format!("joint_limits: {NO_LIMITS}"));
    }
    out
}

/// Frames after a recording starts that [`check_frames`] looks at for pops.
const TAKEOVER_FRAMES: usize = 6;

/// Why a joint-limits check didn't run.
const NO_LIMITS: &str = "no joint limits are given (a graph's `limits`)";

/// Lists each check of `expect` (those that apply to this kind of subject) that didn't run and
/// isn't listed yet, with its reason, so a verdict never claims more than ran.
fn skip_missing(out: &mut Report, expect: &[(&str, &str)]) {
    for (name, why) in expect {
        let ran = out.checks.iter().any(|c| c.check == *name);
        let listed = out.skipped.iter().any(|s| s.split(':').next() == Some(*name));
        if !ran && !listed {
            let why = if why.is_empty() { "not measured for this subject" } else { why };
            out.skipped.push(format!("{name}: {why}"));
        }
    }
}

/// A leap's apex: the root's highest point between `takeoff` and `land` over its height at
/// takeoff, against the height the `takeoff` event carries. `rate`: clip cycles per second of
/// the sampled subject.
fn leap_apex(ctx: &Ctx, clip: &crate::clip::Clip, s: &Sampled, rate: f64, out: &mut Report) {
    let ev = |n: &str| clip.events.iter().find(|e| e.name == n);
    let (Some(up), Some(down)) = (ev("takeoff"), ev("land")) else { return };
    let Ok(spec) = up.data.trim().parse::<f32>() else { return };
    let frame = |time: f32| (specula_core::dmath::round_f64(time as f64 / clip.duration.max(1e-6) as f64 / rate / s.dt as f64) as usize).min(s.heads.len().saturating_sub(1));
    let (k0, k1) = (frame(up.time), frame(down.time));
    if k1 <= k0 {
        return;
    }
    let base = s.heads[k0][0][1];
    let (mut apex, mut at) = (f32::MIN, k0);
    for (k, h) in s.heads.iter().enumerate().take(k1 + 1).skip(k0) {
        if h[0][1] - base > apex {
            (apex, at) = (h[0][1] - base, k);
        }
    }
    ctx.check(out, "leap_apex", (apex - spec).abs() * 100.0, "cm", Some(at as f32 * s.dt), Some(0), vec![("apex_m", apex), ("spec_m", spec)]);
}

/// The clips (not additive layers' deltas) a node plays, at most [`crate::graph::MAX_LEAVES`].
fn clips_under(g: Graphed, node: crate::graph::NodeId) -> Vec<ClipId> {
    use crate::graph::Node;
    let mut out = Vec::new();
    let mut todo = vec![node];
    while let Some(n) = todo.pop() {
        if out.len() as u64 >= crate::graph::MAX_LEAVES {
            break;
        }
        match &g.graph.nodes[n.0 as usize] {
            Node::Clip { clip, .. } => {
                if !out.contains(clip) {
                    out.push(*clip);
                }
            }
            Node::Blend1 { points, .. } => todo.extend(points.iter().map(|(_, c)| *c)),
            Node::Blend2 { points, .. } => todo.extend(points.iter().map(|(_, c)| *c)),
            Node::Additive { base, .. } => todo.push(*base),
            Node::External => {}
        }
    }
    out
}

/// A play of `graph` held in `state` (base layer) with `params`, for `cycles` cycles of it.
fn state_play(graph_name: &str, state: &str, params: &[(String, Value)]) -> GraphPlay {
    let mut p = GraphPlay::new(graph_name);
    for (n, v) in params {
        p.set_param(n, v.clone());
    }
    p.layers.push(LayerPlay { layer: "base".into(), stack: vec![Entry { state: state.to_string(), phase: 0.0, fade: None }] });
    p
}

/// Checks a graph state held with parameters for `cycles` of its cycle (at most 40 s), moving at
/// its `match_speed` parameter (world m/s over `scale`). Reports where it left the state if the
/// parameters don't hold it there.
#[allow(clippy::too_many_arguments)]
pub fn check_state(g: Graphed, rig: &str, graph_name: &str, state: &str, params: &[(String, Value)], cycles: f32, rules: &MotionRules, mesh: Option<&specula_model::MeshData>) -> Result<Report, AnimError> {
    let li_state = g.graph.layers[0].state(state).ok_or_else(|| err("state", AnimErrorCode::UnknownName, format!("no state '{state}' in graph '{graph_name}' (states: {})", g.graph.layers[0].states.iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(", "))))?;
    let play = state_play(graph_name, state, params);
    let timing = Timing { anchor: 0.0, speed: 1.0 };
    let mut sc = Scratch::default();
    let now = play::state_at(g, &play, timing, 0.0, &mut sc);
    let rate = now[0].stack.iter().find(|e| e.state == state).map_or(1.0, |e| e.rate).max(1e-3);
    let window = (cycles.max(0.25) as f64 / rate).min(MAX_FRAMES as f64 / rules.sample_hz as f64);
    let st = &g.graph.layers[0].states[li_state as usize];
    let speed = st.match_speed.map_or(0.0, |p| match play.param(&g.graph.params[p as usize].name) {
        Some(Value::Num(x)) => *x,
        _ => 0.0,
    }) / g.scale.max(1e-6);
    let st_clips = clips_under(g, st.node);
    let also = st_clips.iter().map(|&c| format!("{rig}/{}", g.set.clip(c).name)).collect();
    let ctx = Ctx { set: g.set, rules, subject: format!("{rig}/{graph_name}.{state}"), also };
    let s = sample_play(g, &play, timing, 0.0, window, rules.sample_hz, speed);
    let mut out = Report::default();
    let feet = feet_of(g.set, Some(g.graph), None);
    // Feet IK weight 0 marks a state off its feet (a death, a leap).
    let feet_off = st.ik.iter().any(|(i, w)| matches!(g.graph.ik[*i as usize].solver, crate::graph::Solver::Feet(_)) && *w == 0.0);
    let tracks = foot_tracks(g.set, &s, &feet, mesh);
    let once = !g.graph.node_loops[st.node.0 as usize];
    let off_ground = !st_clips.is_empty() && st_clips.iter().all(|&c| g.set.clip(c).off_ground);
    match rules.hover_band(&ctx.subject) {
        Some(band) => hover(&ctx, &s, band, mesh, &mut out),
        None if off_ground => {}
        None if feet_off => {
            // Off its feet (feet IK off): a climb or a leap still moves on its feet, a fall doesn't.
            let travels = st_clips.iter().any(|&c| {
                let c = g.set.clip(c);
                c.looping != LoopMode::Once || c.distance > 0.0
            });
            if travels {
                foot_sliding(&ctx, &s, &tracks, &mut out);
            } else if !tracks.is_empty() {
                out.skipped.push("foot_sliding: off its feet (feet IK off) in a fall".into());
            }
            floating_end(&ctx, &s, mesh, &mut out);
        }
        None => {
            foot_sliding(&ctx, &s, &tracks, &mut out);
            if once {
                floating_end(&ctx, &s, mesh, &mut out);
            } else {
                floating(&ctx, &s, &tracks, &mut out);
            }
        }
    }
    ground_penetration(&ctx, &s, mesh, &mut out);
    let mut limits = g.graph.limits.clone();
    for l in limits_of(g.set) {
        if !limits.iter().any(|o| o.bone == l.bone) {
            limits.push(l);
        }
    }
    joint_limits(&ctx, &s, &limits, &mut out);
    if let [c] = st_clips[..] {
        leap_apex(&ctx, g.set.clip(c), &s, rate, &mut out);
    }
    if rules.hover_band(&ctx.subject).is_some() {
        skip_missing(&mut out, &[("hover", ""), ("ground_penetration", ""), ("joint_limits", NO_LIMITS)]);
    } else {
        let why = if off_ground {
            "an off-ground state (airborne flight or aquatic swim; set [motion.hover] to check height band)"
        } else if tracks.is_empty() {
            "no feet found (a graph's feet, footstep events or bones named foot*)"
        } else {
            "not measured for this state"
        };
        skip_missing(&mut out, &[("foot_sliding", why), ("floating", why), ("ground_penetration", ""), ("joint_limits", NO_LIMITS)]);
    }
    // The parameters may move the state on: say so (the checks then cover what played).
    let end = play::state_at(g, &play, timing, window, &mut sc);
    if let Some(top) = end[0].stack.last().filter(|e| e.state != state) {
        out.notes.push(format!("with these parameters '{state}' moves on to '{}' within {window:.2} s: the checks cover what played; give parameters that hold it", top.state));
    }
    Ok(out)
}

/// Checks the transition caused by changing parameters from `from` to `to` after `settle_s`
/// seconds: the pops it makes (excess per-frame joint jumps over the window the blend spans,
/// against both sides moving on their own), plus penetration and floating over the window (a
/// blend that lifts the body off its feet hovers).
#[allow(clippy::too_many_arguments)]
pub fn check_transition(g: Graphed, rig: &str, graph_name: &str, from: &[(String, Value)], to: &[(String, Value)], settle_s: f32, rules: &MotionRules, mesh: Option<&specula_model::MeshData>) -> Report {
    let mut before = GraphPlay::new(graph_name);
    for (n, v) in from {
        before.set_param(n, v.clone());
    }
    let t0 = Timing { anchor: 0.0, speed: 1.0 };
    let ts = settle_s.max(0.0) as f64;
    let mut sc = Scratch::default();
    let (mut after, _) = play::settle(g, &before, t0, ts, &mut sc);
    for (n, v) in to {
        after.set_param(n, v.clone());
    }
    let t1 = Timing { anchor: ts, speed: 1.0 };
    let names = |p: &GraphPlay, tm: Timing, t: f64, sc: &mut Scratch| play::state_at(g, p, tm, t, sc)[0].stack.last().map(|e| e.state.clone()).unwrap_or_default();
    let (a, b) = (names(&before, t0, ts, &mut sc), names(&after, t1, ts + 1.5, &mut sc));
    let ctx = Ctx { set: g.set, rules, subject: format!("{rig}/{graph_name}.{a}->{b}"), also: Vec::new() };
    // The longest blend the change could start, plus a margin.
    let blend = g.graph.layers.iter().flat_map(|l| l.transitions.iter().map(|t| t.blend)).fold(0.0f32, f32::max).min(2.0) as f64;
    let (w0, w1) = (ts - 0.1, ts + blend + 0.2);
    let hz = rules.sample_hz;
    let n = frames_for((w1 - w0) as f32, hz);
    let dt = (w1 - w0) / n as f64;
    let mut player = GraphPlayer::new();
    let eval = |player: &mut GraphPlayer, p: &GraphPlay, tm: Timing, t: f64| -> Vec<V3> {
        player.evaluate(g, p, tm, t, &Surroundings::default());
        player.model().iter().map(|m| m.t).collect()
    };
    // The target side on its own: the play after the change with its blends collapsed.
    let (settled_to, _) = play::settle(g, &after, t1, ts + blend + 0.25, &mut sc);
    let tm_to = Timing { anchor: ts + blend + 0.25, speed: 1.0 };
    let (mut worst, mut worst_at, mut worst_bone) = (0.0f32, 0.0f32, 0usize);
    let mut prev: Option<(Vec<V3>, Vec<V3>, Vec<V3>)> = None;
    let mut s = Sampled { dt: dt as f32, heads: Vec::new(), tails: Vec::new(), poses: Vec::new() };
    for k in 0..=n {
        let t = w0 + dt * k as f64;
        let actual = if t < ts { eval(&mut player, &before, t0, t) } else { eval(&mut player, &after, t1, t) };
        let pose = player.pose().clone();
        let model = player.model().to_vec();
        push_frame(&mut s, g.set, &pose, &model, [0.0; 3]);
        let src = eval(&mut player, &before, t0, t);
        let dst = eval(&mut player, &settled_to, tm_to, t);
        if let Some((pa, ps, pd)) = &prev {
            for j in 1..actual.len() {
                let jump = math3::length(math3::sub(actual[j], pa[j]));
                let own = math3::length(math3::sub(src[j], ps[j])).max(math3::length(math3::sub(dst[j], pd[j])));
                let excess = jump - own;
                if excess > worst {
                    (worst, worst_at, worst_bone) = (excess, (t - ts) as f32, j);
                }
            }
        }
        prev = Some((actual, src, dst));
    }
    let mut out = Report::default();
    // Scaled to a 1.8 m figure: the rest pose's height.
    let skel = &g.set.skeleton;
    let height = skel.heads.iter().chain(&skel.tails).map(|p| p[1]).fold(0.0f32, f32::max).max(0.1);
    let to_human = 1.8 / height;
    ctx.check(&mut out, "pops", worst * 100.0 * to_human, "cm", Some(worst_at), Some(worst_bone), vec![("blend_s", blend as f32), ("unscaled_cm", worst * 100.0), ("height_m", height)]);
    ground_penetration(&ctx, &s, mesh, &mut out);
    let mut limits = g.graph.limits.clone();
    for l in limits_of(g.set) {
        if !limits.iter().any(|o| o.bone == l.bone) {
            limits.push(l);
        }
    }
    joint_limits(&ctx, &s, &limits, &mut out);
    match rules.hover_band(&ctx.subject) {
        Some(band) => {
            hover(&ctx, &s, band, mesh, &mut out);
            skip_missing(&mut out, &[("joint_limits", NO_LIMITS)]);
        }
        None => {
            let tracks = foot_tracks(g.set, &s, &feet_of(g.set, Some(g.graph), None), mesh);
            floating(&ctx, &s, &tracks, &mut out);
            skip_missing(&mut out, &[("foot_sliding", "a blend window (feet slide in a crossfade by design; the states on each side are checked)"), ("joint_limits", NO_LIMITS)]);
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Pillar 7: Landmark-to-landmark IK interaction verification (`anim_check { interactions: true }`)

/// Gaze angular accuracy limit within the actor's head+eye cone (degrees).
pub const GAZE_ANGLE_DEG_LIMIT: f32 = 1.5;
/// Minimum eyelid-to-cornea clearance (mm).
pub const EYELID_CLEARANCE_MM_MIN: f32 = 0.8;
/// Maximum palm-to-handle surface contact error (mm).
pub const GRIP_CONTACT_MM_LIMIT: f32 = 4.0;
/// Maximum opposed-thumb distal phalanx wrap distance error (mm).
pub const GRIP_THUMB_WRAP_MM_LIMIT: f32 = 4.0;
/// Maximum handle penetration by palm/fingers/thumb (mm).
pub const GRIP_PENETRATION_MM_LIMIT: f32 = 2.0;
/// Maximum arm 2-bone IK reach miss (mm).
pub const ARM_IK_MISS_MM_LIMIT: f32 = 4.0;
/// Maximum rider pelvis-to-saddle seat error (mm).
pub const MOUNT_SEAT_MM_LIMIT: f32 = 6.0;
/// Maximum rider seat penetration below saddle surface (mm).
pub const MOUNT_PENETRATION_MM_LIMIT: f32 = 2.0;
/// Maximum foot-ball-to-stirrup error (mm).
pub const MOUNT_STIRRUP_MM_LIMIT: f32 = 8.0;
/// Maximum hand-to-rein error (mm).
pub const MOUNT_REIN_MM_LIMIT: f32 = 8.0;

/// Snapshot of one actor participating in [`check_interactions`].
#[derive(Clone, Debug)]
pub struct InteractionCheckActor {
    pub entity_id: u64,
    pub label: String,
    pub world_transform: Affine,
    pub skeleton: Option<crate::skeleton::Skeleton>,
    pub landmarks: Vec<specula_model::ModelLandmark>,
    pub parent_socket: Option<crate::interact::SocketBind>,
    pub interactions: Vec<crate::interact::InteractionContract>,
    pub facial: Option<crate::facial::FacialController>,
}

/// Summary of one evaluated interaction contract across all sampled frames.
#[derive(Clone, Debug, PartialEq)]
pub struct InteractionContractSummary {
    pub kind: &'static str,
    pub target_entity: u64,
    pub target_landmark: String,
    pub out_of_cone: bool,
    pub metrics: Vec<(&'static str, f32)>,
}

/// Full report returned by [`check_interactions`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct InteractionCheckReport {
    pub report: Report,
    pub frames_sampled: usize,
    pub sample_hz: f32,
    pub duration_s: f32,
    pub topo_order: Vec<u64>,
    pub cycle_nodes: Vec<u64>,
    pub summaries: Vec<InteractionContractSummary>,
}

impl InteractionCheckReport {
    pub fn passed(&self) -> bool {
        self.report.passed()
    }

    pub fn to_json(&self, max_checks: usize) -> Json {
        let r = |x: f32| Json::Num(specula_core::dmath::round_f64(f64::from(x) * 1000.0) / 1000.0);
        let mut out = self.report.to_json(max_checks);
        out.set("frames_sampled", Json::from(self.frames_sampled));
        out.set("sample_hz", r(self.sample_hz));
        out.set("duration_s", r(self.duration_s));
        out.set("topo_order", Json::arr(self.topo_order.iter().map(|id| Json::from(*id))));
        out.set("cycle_nodes", Json::arr(self.cycle_nodes.iter().map(|id| Json::from(*id))));
        out.set(
            "interactions",
            Json::arr(self.summaries.iter().map(|s| {
                let mut f = vec![
                    ("kind", Json::from(s.kind)),
                    ("target_entity", Json::from(s.target_entity)),
                    ("target_landmark", Json::from(s.target_landmark.as_str())),
                ];
                if s.out_of_cone {
                    f.push(("out_of_cone", Json::from(true)));
                }
                for (k, v) in &s.metrics {
                    f.push((*k, r(*v)));
                }
                Json::obj(f)
            })),
        );
        out
    }
}

/// Verifies every [`crate::interact::InteractionContract`] on `subject_id` across frames in
/// `[t0, t0 + duration_s]` at `sample_hz` using the exact [`crate::interact::solve_scene`] solver.
///
/// `base_pose_at(entity_id, time_s)` supplies each rigged actor's base pose from its clip or graph
/// at `time_s` (`None` falls back to the skeleton's rest pose).
pub fn check_interactions(
    subject_id: u64,
    actors: &[InteractionCheckActor],
    sample_hz: f32,
    duration_s: f32,
    t0: f64,
    mut base_pose_at: impl FnMut(u64, f64) -> Option<Pose>,
) -> InteractionCheckReport {
    let hz = if sample_hz.is_finite() { sample_hz.clamp(1.0, 240.0) } else { 30.0 };
    let dur = if duration_s.is_finite() { duration_s.clamp(0.0, 10.0) } else { 1.0 };
    let n_steps = if dur <= 1e-6 {
        0usize
    } else {
        (specula_core::dmath::ceil(dur * hz) as usize).clamp(1, MAX_FRAMES)
    };

    let subject_label = actors
        .iter()
        .find(|a| a.entity_id == subject_id)
        .map(|a| a.label.clone())
        .unwrap_or_else(|| format!("entity:{subject_id}"));

    #[derive(Clone, Default)]
    struct GazeAcc {
        target_entity: u64,
        target_landmark: String,
        worst_angle: f32,
        worst_angle_at: f32,
        worst_miss_mm: f32,
        worst_head_deg: f32,
        min_lid_mm: f32,
        min_lid_at: f32,
        out_of_cone: bool,
        missing: bool,
    }
    #[derive(Clone, Default)]
    struct GripAcc {
        target_entity: u64,
        target_landmark: String,
        hand: Option<crate::interact::HandSide>,
        worst_contact_mm: f32,
        worst_contact_at: f32,
        worst_thumb_mm: Option<f32>,
        worst_thumb_at: f32,
        worst_thumb_dot: Option<f32>,
        worst_pen_mm: f32,
        worst_pen_at: f32,
        worst_arm_mm: f32,
        worst_arm_at: f32,
        worst_orient_deg: f32,
        has_hand_bones: bool,
        missing: bool,
    }
    #[derive(Clone, Default)]
    struct MountAcc {
        mount_entity: u64,
        seat_landmark: String,
        worst_seat_mm: f32,
        worst_seat_at: f32,
        worst_pen_mm: f32,
        worst_pen_at: f32,
        worst_stirrup_l: Option<(f32, f32)>,
        worst_stirrup_r: Option<(f32, f32)>,
        worst_rein_l: Option<(f32, f32)>,
        worst_rein_r: Option<(f32, f32)>,
        missing: bool,
    }

    let mut gaze_accs: Vec<GazeAcc> = Vec::new();
    let mut grip_accs: Vec<GripAcc> = Vec::new();
    let mut mount_accs: Vec<MountAcc> = Vec::new();
    let mut topo_order = Vec::new();
    let mut cycle_nodes = Vec::new();

    for k in 0..=n_steps {
        let rel_t = if n_steps == 0 { 0.0 } else { dur * (k as f32 / n_steps as f32) };
        let t = t0 + f64::from(rel_t);
        let mut frame_actors: Vec<crate::interact::InteractActor<'_>> = actors
            .iter()
            .map(|a| {
                let base_pose = a.skeleton.as_ref().map(|sk| {
                    base_pose_at(a.entity_id, t).unwrap_or_else(|| sk.rest_pose())
                });
                crate::interact::InteractActor {
                    entity_id: a.entity_id,
                    world_transform: a.world_transform,
                    skeleton: a.skeleton.as_ref(),
                    base_pose,
                    landmarks: &a.landmarks,
                    parent_socket: a.parent_socket.as_ref(),
                    interactions: &a.interactions,
                    facial: a.facial.as_ref(),
                    time_s: t,
                    lip_flap: 0.0,
                    secondary: None,
                    wind: crate::secondary::WindField::calm(),
                    secondary_dt_s: 0.0,
                }
            })
            .collect();

        let solved = crate::interact::solve_scene(&mut frame_actors);
        if k == 0 {
            topo_order = solved.plan.topo_order;
            cycle_nodes = solved.plan.cycle_nodes;
        }
        let Some(sub) = solved.actors.get(&subject_id) else {
            continue;
        };

        if gaze_accs.len() < sub.gazes.len() {
            for g in &sub.gazes[gaze_accs.len()..] {
                gaze_accs.push(GazeAcc {
                    target_entity: g.target_entity,
                    target_landmark: g.target_landmark.clone(),
                    min_lid_mm: f32::MAX,
                    ..Default::default()
                });
            }
        }
        for (acc, g) in gaze_accs.iter_mut().zip(&sub.gazes) {
            if g.missing_target {
                acc.missing = true;
            }
            if g.gaze_angle_deg >= acc.worst_angle {
                acc.worst_angle = g.gaze_angle_deg;
                acc.worst_angle_at = rel_t;
            }
            acc.worst_miss_mm = acc.worst_miss_mm.max(g.gaze_miss_mm);
            acc.worst_head_deg = acc.worst_head_deg.max(g.head_turned_deg);
            if g.eyelid_clearance_mm < acc.min_lid_mm {
                acc.min_lid_mm = g.eyelid_clearance_mm;
                acc.min_lid_at = rel_t;
            }
            acc.out_of_cone |= g.out_of_cone;
        }

        if grip_accs.len() < sub.grips.len() {
            for g in &sub.grips[grip_accs.len()..] {
                grip_accs.push(GripAcc {
                    target_entity: g.target_entity,
                    target_landmark: g.target_landmark.clone(),
                    hand: g.hand,
                    ..Default::default()
                });
            }
        }
        for (acc, g) in grip_accs.iter_mut().zip(&sub.grips) {
            if g.missing_target {
                acc.missing = true;
            }
            acc.has_hand_bones |= g.has_hand_bones;
            if g.grip_contact_mm > acc.worst_contact_mm + 1e-5 {
                acc.worst_contact_mm = g.grip_contact_mm;
                acc.worst_contact_at = rel_t;
            }
            if let Some(tw) = g.grip_thumb_wrap_mm {
                if acc.worst_thumb_mm.is_none_or(|w| tw > w + 1e-5) {
                    acc.worst_thumb_mm = Some(tw);
                    acc.worst_thumb_at = rel_t;
                }
            }
            if let Some(dot) = g.thumb_finger_dot {
                // Worst (largest, i.e. least opposed) dot product across frames.
                if acc.worst_thumb_dot.is_none_or(|w| dot > w + 1e-5) {
                    acc.worst_thumb_dot = Some(dot);
                }
            }
            if g.grip_penetration_mm > acc.worst_pen_mm + 1e-5 {
                acc.worst_pen_mm = g.grip_penetration_mm;
                acc.worst_pen_at = rel_t;
            }
            if g.arm_ik_miss_mm > acc.worst_arm_mm + 1e-5 {
                acc.worst_arm_mm = g.arm_ik_miss_mm;
                acc.worst_arm_at = rel_t;
            }
            acc.worst_orient_deg = acc.worst_orient_deg.max(g.arm_orient_err_deg);
        }

        if mount_accs.len() < sub.mounts.len() {
            for m in &sub.mounts[mount_accs.len()..] {
                mount_accs.push(MountAcc {
                    mount_entity: m.mount_entity,
                    seat_landmark: m.seat_landmark.clone(),
                    ..Default::default()
                });
            }
        }
        for (acc, m) in mount_accs.iter_mut().zip(&sub.mounts) {
            if m.missing_target {
                acc.missing = true;
            }
            if m.mount_seat_mm >= acc.worst_seat_mm {
                acc.worst_seat_mm = m.mount_seat_mm;
                acc.worst_seat_at = rel_t;
            }
            if m.mount_penetration_mm >= acc.worst_pen_mm {
                acc.worst_pen_mm = m.mount_penetration_mm;
                acc.worst_pen_at = rel_t;
            }
            let upd = |slot: &mut Option<(f32, f32)>, v: Option<f32>| {
                if let Some(x) = v {
                    if slot.is_none_or(|(w, _)| x >= w) {
                        *slot = Some((x, rel_t));
                    }
                }
            };
            upd(&mut acc.worst_stirrup_l, m.mount_stirrup_l_mm);
            upd(&mut acc.worst_stirrup_r, m.mount_stirrup_r_mm);
            upd(&mut acc.worst_rein_l, m.mount_rein_l_mm);
            upd(&mut acc.worst_rein_r, m.mount_rein_r_mm);
        }
    }

    let mut report = Report::default();
    let mut summaries = Vec::new();

    for acc in &gaze_accs {
        let subj = format!("{subject_label}/gaze:{}", acc.target_landmark);
        if acc.missing {
            report.notes.push(format!("missing_target: gaze target entity {} landmark '{}'", acc.target_entity, acc.target_landmark));
        }
        if acc.out_of_cone {
            report.notes.push(format!("out_of_cone: gaze target entity {} landmark '{}' lies outside head+eye cone", acc.target_entity, acc.target_landmark));
        }
        let lid_mm = if acc.min_lid_mm < f32::MAX * 0.5 { acc.min_lid_mm } else { 0.0 };
        report.checks.push(Check {
            check: "gaze_angle_deg",
            subject: subj.clone(),
            value: if acc.missing { 180.0 } else { acc.worst_angle },
            limit: GAZE_ANGLE_DEG_LIMIT,
            unit: "deg",
            passed: !acc.missing && !acc.out_of_cone && acc.worst_angle <= GAZE_ANGLE_DEG_LIMIT,
            exempt: false,
            at_s: Some(acc.worst_angle_at),
            bone: Some("head".into()),
            detail: vec![
                ("gaze_miss_mm", acc.worst_miss_mm),
                ("head_turned_deg", acc.worst_head_deg),
                ("out_of_cone", if acc.out_of_cone { 1.0 } else { 0.0 }),
            ],
        });
        report.checks.push(Check {
            check: "eyelid_clearance_mm",
            subject: subj,
            value: lid_mm,
            limit: EYELID_CLEARANCE_MM_MIN,
            unit: "mm",
            passed: !acc.missing && lid_mm >= EYELID_CLEARANCE_MM_MIN,
            exempt: false,
            at_s: Some(acc.min_lid_at),
            bone: Some("eyelid_l".into()),
            detail: Vec::new(),
        });
        summaries.push(InteractionContractSummary {
            kind: "gaze",
            target_entity: acc.target_entity,
            target_landmark: acc.target_landmark.clone(),
            out_of_cone: acc.out_of_cone,
            metrics: vec![
                ("gaze_angle_deg", acc.worst_angle),
                ("gaze_miss_mm", acc.worst_miss_mm),
                ("eyelid_clearance_mm", lid_mm),
            ],
        });
    }

    for acc in &grip_accs {
        let hand_name = acc.hand.map_or("hand", |h| h.name());
        let hand_bone = acc.hand.map(|h| format!("hand_{}", h.suffix()));
        let subj = format!("{subject_label}/grip:{hand_name}:{}", acc.target_landmark);
        if acc.missing {
            report.notes.push(format!("missing_target: grip target entity {} landmark '{}'", acc.target_entity, acc.target_landmark));
        }
        report.checks.push(Check {
            check: "grip_contact_mm",
            subject: subj.clone(),
            value: if acc.missing { 999.0 } else { acc.worst_contact_mm },
            limit: GRIP_CONTACT_MM_LIMIT,
            unit: "mm",
            passed: !acc.missing && acc.worst_contact_mm <= GRIP_CONTACT_MM_LIMIT,
            exempt: false,
            at_s: Some(acc.worst_contact_at),
            bone: hand_bone.clone(),
            detail: vec![
                ("arm_ik_miss_mm", acc.worst_arm_mm),
                ("arm_orient_err_deg", acc.worst_orient_deg),
            ],
        });
        report.checks.push(Check {
            check: "grip_penetration_mm",
            subject: subj.clone(),
            value: if acc.missing { 999.0 } else { acc.worst_pen_mm },
            limit: GRIP_PENETRATION_MM_LIMIT,
            unit: "mm",
            passed: !acc.missing && acc.worst_pen_mm <= GRIP_PENETRATION_MM_LIMIT,
            exempt: false,
            at_s: Some(acc.worst_pen_at),
            bone: hand_bone.clone(),
            detail: Vec::new(),
        });
        report.checks.push(Check {
            check: "arm_ik_miss_mm",
            subject: subj.clone(),
            value: if acc.missing { 999.0 } else { acc.worst_arm_mm },
            limit: ARM_IK_MISS_MM_LIMIT,
            unit: "mm",
            passed: !acc.missing && acc.worst_arm_mm <= ARM_IK_MISS_MM_LIMIT,
            exempt: false,
            at_s: Some(acc.worst_arm_at),
            bone: hand_bone.clone(),
            detail: vec![("arm_orient_err_deg", acc.worst_orient_deg)],
        });
        let mut metrics = vec![
            ("grip_contact_mm", acc.worst_contact_mm),
            ("grip_penetration_mm", acc.worst_pen_mm),
            ("arm_ik_miss_mm", acc.worst_arm_mm),
        ];
        if let Some(tw) = acc.worst_thumb_mm {
            let dot = acc.worst_thumb_dot.unwrap_or(0.0);
            let opposed = dot < 0.0;
            if !opposed {
                report.notes.push(format!("grip_thumb_wrap: {subj} thumb is not on opposite hemisphere (dot={dot:.3} >= 0)"));
            }
            report.checks.push(Check {
                check: "grip_thumb_wrap_mm",
                subject: subj,
                value: tw,
                limit: GRIP_THUMB_WRAP_MM_LIMIT,
                unit: "mm",
                passed: !acc.missing && opposed && tw <= GRIP_THUMB_WRAP_MM_LIMIT,
                exempt: false,
                at_s: Some(acc.worst_thumb_at),
                bone: acc.hand.map(|h| format!("thumb_3_{}", h.suffix())),
                detail: vec![("thumb_finger_dot", dot)],
            });
            metrics.push(("grip_thumb_wrap_mm", tw));
            metrics.push(("thumb_finger_dot", dot));
        }
        summaries.push(InteractionContractSummary {
            kind: "grip",
            target_entity: acc.target_entity,
            target_landmark: acc.target_landmark.clone(),
            out_of_cone: false,
            metrics,
        });
    }

    for acc in &mount_accs {
        let subj = format!("{subject_label}/mount:{}", acc.seat_landmark);
        if acc.missing {
            report.notes.push(format!("missing_target: mount entity {} seat landmark '{}'", acc.mount_entity, acc.seat_landmark));
        }
        report.checks.push(Check {
            check: "mount_seat_mm",
            subject: subj.clone(),
            value: if acc.missing { 999.0 } else { acc.worst_seat_mm },
            limit: MOUNT_SEAT_MM_LIMIT,
            unit: "mm",
            passed: !acc.missing && acc.worst_seat_mm <= MOUNT_SEAT_MM_LIMIT,
            exempt: false,
            at_s: Some(acc.worst_seat_at),
            bone: Some("hips".into()),
            detail: Vec::new(),
        });
        report.checks.push(Check {
            check: "mount_penetration_mm",
            subject: subj.clone(),
            value: if acc.missing { 999.0 } else { acc.worst_pen_mm },
            limit: MOUNT_PENETRATION_MM_LIMIT,
            unit: "mm",
            passed: !acc.missing && acc.worst_pen_mm <= MOUNT_PENETRATION_MM_LIMIT,
            exempt: false,
            at_s: Some(acc.worst_pen_at),
            bone: Some("hips".into()),
            detail: Vec::new(),
        });
        let mut metrics = vec![
            ("mount_seat_mm", acc.worst_seat_mm),
            ("mount_penetration_mm", acc.worst_pen_mm),
        ];
        let mut push_opt = |name: &'static str, slot: Option<(f32, f32)>, limit: f32, bone: &str| {
            if let Some((val, at)) = slot {
                report.checks.push(Check {
                    check: name,
                    subject: subj.clone(),
                    value: val,
                    limit,
                    unit: "mm",
                    passed: !acc.missing && val <= limit,
                    exempt: false,
                    at_s: Some(at),
                    bone: Some(bone.into()),
                    detail: Vec::new(),
                });
                metrics.push((name, val));
            }
        };
        push_opt("mount_stirrup_l_mm", acc.worst_stirrup_l, MOUNT_STIRRUP_MM_LIMIT, "foot_l");
        push_opt("mount_stirrup_r_mm", acc.worst_stirrup_r, MOUNT_STIRRUP_MM_LIMIT, "foot_r");
        push_opt("mount_rein_l_mm", acc.worst_rein_l, MOUNT_REIN_MM_LIMIT, "hand_l");
        push_opt("mount_rein_r_mm", acc.worst_rein_r, MOUNT_REIN_MM_LIMIT, "hand_r");
        summaries.push(InteractionContractSummary {
            kind: "mount",
            target_entity: acc.mount_entity,
            target_landmark: acc.seat_landmark.clone(),
            out_of_cone: false,
            metrics,
        });
    }

    InteractionCheckReport {
        report,
        frames_sampled: n_steps + 1,
        sample_hz: hz,
        duration_s: dur,
        topo_order,
        cycle_nodes,
        summaries,
    }
}

#[cfg(test)]
mod rotation_term_tests {
    //! D1's rotation term by its formula, on hand windows (docs/design/EXEMPLARIA.md, "The rolling
    //! check's limit", the test `the_rotation_term_is_its_formula`).

    use super::{log_gain, RotationTerm, EPS32};
    use crate::clip::{Interp, Keys};

    /// The f64 arithmetic's part, `64 (k + 1) 2⁻⁵³`.
    fn arithmetic(bones: f64) -> f64 {
        64.0 * bones * f64::EPSILON / 2.0
    }

    /// The first-order factor `1 + 2 × 10⁻⁴ (k + 1)`.
    fn factor(bones: f64) -> f64 {
        1.0 + 2e-4 * bones
    }

    /// A rotation about X by `rad`, as a stored f32 key.
    fn about_x(rad: f64) -> [f32; 4] {
        let (s, c) = specula_core::dmath::sin_cos_f64(0.5 * rad);
        [s as f32, 0.0, 0.0, c as f32]
    }

    fn keys(interp: Interp, times: &[f32], values: &[[f32; 4]]) -> Keys {
        Keys { interp, times: times.to_vec(), values: values.to_vec() }
    }

    /// `a` equals `b` to the rounding of the sums that make them (relative 10⁻¹⁴).
    fn same(a: f64, b: f64, what: &str) {
        assert!((a - b).abs() <= 1e-14 * b.abs().max(1e-30), "{what}: {a:e} against {b:e}");
    }

    #[test]
    fn the_rotation_term_is_its_formula() {
        let id = [0.0f32, 0.0, 0.0, 1.0];
        // Linear, Δk = span = 2 ms, no turn: D = 2, h = 1, Θ = 2 ε₃₂ (and the f64 arithmetic)
        // times the factor.
        let lin = keys(Interp::Linear, &[0.0, 0.002], &[id, id]);
        assert_eq!(lin.error_change(0.0, 0.002), 2.0);
        let th = RotationTerm::of(&[&lin], None, 1, 0, 0.0, 0.002);
        assert_eq!((th.turned, th.least_h), (0.0, 1.0));
        same(th.theta, factor(1.0) * (2.0 * EPS32 + arithmetic(1.0)), "linear, Δk = span");
        // Cubic keyed 30 a second, a 2 ms window inside an interval: D = W′ span/Δk = 4 × 0.06.
        let t30: Vec<f32> = (0..6).map(|k| k as f32 / 30.0).collect();
        let cub = keys(Interp::Cubic, &t30, &[id; 6]);
        let d = cub.error_change(0.05, 0.052);
        let expect = 4.0 * (f64::from(0.052f32) - f64::from(0.05f32)) / (f64::from(t30[2]) - f64::from(t30[1]));
        same(d, expect, "cubic at 30 a second");
        assert!((d - 0.24).abs() < 1e-5, "{d}");
        // Cubic keyed every 0.5 ms, a 2 ms window: W′ Σ len/Δk = 16, held at 2 W = 3.
        let t2k: Vec<f32> = (0..10).map(|k| k as f32 * 0.0005).collect();
        let dense = keys(Interp::Cubic, &t2k, &[id; 10]);
        assert_eq!(dense.error_change(0.001, 0.003), 3.0, "the min's second part, 2 W of a cubic");
        // A window straddling a key sums its two parts: linear keys 10 ms apart, 1 ms each side.
        let straddle = keys(Interp::Linear, &[0.0, 0.01, 0.02], &[id; 3]);
        let parts = (f64::from(0.01f32) - f64::from(0.009f32)) / f64::from(0.01f32) + (f64::from(0.011f32) - f64::from(0.01f32)) / (f64::from(0.02f32) - f64::from(0.01f32));
        same(straddle.error_change(0.009, 0.011), 2.0 * parts, "straddling a key");
        // Step: a key inside the window, D = 2; the window is (t₀, t₁]: a key at exactly t₀
        // adds 0, one at exactly t₁ adds 2.
        let step = keys(Interp::Step, &[0.0, 0.01, 0.02], &[id; 3]);
        assert_eq!(step.error_change(0.009, 0.011), 2.0);
        assert_eq!(step.error_change(0.01, 0.012), 0.0, "a key at exactly t₀");
        assert_eq!(step.error_change(0.008, 0.01), 2.0, "a key at exactly t₁");
        assert_eq!(keys(Interp::Linear, &[0.0], &[id]).error_change(0.0, 0.002), 0.0, "one key");
        // T in the 3WT coefficient: a linear track, Δk = span, turning about 0.5 rad across it:
        // its own part is (ε₃₂/h)(2 + 3T), T as `turned_at_most` returns it.
        let (a, b) = (id, about_x(0.5));
        let turning = keys(Interp::Linear, &[0.0, 0.002], &[a, b]);
        let turned = turning.turned_at_most(0.0, 0.002, None).most;
        assert!((turned - 0.5).abs() < 1e-6, "{turned}");
        let unit = |q: [f32; 4]| {
            let q = q.map(f64::from);
            let l = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
            q.map(|x| x / l)
        };
        let h_of = |a: [f32; 4], b: [f32; 4]| {
            let (a, b) = (unit(a), unit(b));
            ((1.0 + (a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3]).abs()) / 2.0).sqrt()
        };
        let h = h_of(a, b);
        let th = RotationTerm::of(&[&turning], None, 1, 0, 0.0, 0.002);
        same(th.turned, turned, "T");
        same(th.theta, factor(1.0) * (EPS32 / h * (2.0 + 3.0 * turned) + arithmetic(1.0)), "the 3WT coefficient");
        // 1/h for linear keys at h other than 1: two keys 90° apart, a·b = cos 45°, so
        // h = √((1 + cos 45°)/2) = cos 22.5°.
        let right = keys(Interp::Linear, &[0.0, 0.002], &[id, about_x(std::f64::consts::FRAC_PI_2)]);
        let th = RotationTerm::of(&[&right], None, 1, 0, 0.0, 0.002);
        let h = specula_core::dmath::cos_f64(std::f64::consts::PI / 8.0);
        assert!((th.least_h - h).abs() < 1e-7, "h {} against cos 22.5° {h}", th.least_h);
        let expect = factor(1.0) * (EPS32 / th.least_h * (2.0 + 3.0 * th.turned) + arithmetic(1.0));
        same(th.theta, expect, "1/h at 90°");
        assert!(th.theta > factor(1.0) * EPS32 / 0.93 * (2.0 + 3.0 * th.turned), "h read as 1: {th:?}");
        // The factor: a chain of k + 1 = 3 bones, one of them with the track above.
        let th = RotationTerm::of(&[&lin], None, 3, 0, 0.0, 0.002);
        same(th.theta, (1.0 + 2e-4 * 3.0) * (2.0 * EPS32 + arithmetic(3.0)), "the factor at k + 1 = 3");
        // A turned rest adds ε₃₂ T.
        let th = RotationTerm::of(&[&turning], None, 2, 1, 0.0, 0.002);
        same(th.theta, factor(2.0) * (EPS32 / h_of(a, b) * (2.0 + 3.0 * turned) + EPS32 * turned + arithmetic(2.0)), "a turned rest");
        // g(π/2) = (π/4)/sin(π/4), and P_rot's two parts, the lever's at cos λ = 0.5.
        let quarter = std::f64::consts::FRAC_PI_4;
        same(log_gain(2.0 * quarter), quarter / specula_core::dmath::sin_f64(quarter), "g(π/2)");
        assert_eq!(log_gain(0.0), 1.0);
        let term = RotationTerm { theta: 3e-7, turned: 2.0 * quarter, least_h: 0.5, lever: 2e-7 };
        let (r, span, omega) = (20.0, 0.002, 3.0);
        same(term.cm_s(r, span, 0.0, 1.0), 100.0 * r * log_gain(term.turned) * term.theta / span, "P_rot with g");
        same(term.cm_s(r, span, omega, 0.5), 100.0 * (r * log_gain(term.turned) * term.theta / span + r * omega * term.lever / 0.5), "P_rot's lever part at cos λ = 0.5");
        // The lever part is Σ ε₃₂ W_i / h_i.
        let th = RotationTerm::of(&[&right, &cub], None, 2, 0, 0.0, 0.002);
        let cub_h = cub.turned_at_most(0.0, 0.002, None).least_h;
        same(th.lever, EPS32 * (1.0 / th_least(&right) + 1.5 / cub_h), "the lever part");
        // A cubic's h is the least m `turned_at_most` finds: keys 5 × 10⁻⁴ long (no clip the
        // anim library accepts has them: it holds a rotation key unit within 10⁻³) read h under
        // 10⁻³, which the check reads as too fast.
        let short = keys(Interp::Cubic, &t30, &[[0.0, 0.0, 0.0, 5e-4]; 6]);
        let th = RotationTerm::of(&[&short], None, 1, 0, 0.05, 0.052);
        assert!((th.least_h - f64::from(5e-4f32)).abs() < 1e-12 && th.least_h < super::LEAST_H && th.turned == 0.0, "{th:?}");
    }

    fn th_least(k: &Keys) -> f64 {
        k.turned_at_most(0.0, 0.002, None).least_h
    }

    /// Exercises `check_rolling`'s `term.least_h < LEAST_H` guard directly (unreachable from
    /// validated clips because `Clip::validate` requires unit rotation keys within 1e-3, where a
    /// cubic's `h >= ~0.2`): a wheel whose unnormalised cubic sample drops below `LEAST_H` is
    /// skipped as too fast and named in `skipped`, never judged.
    #[test]
    fn short_unnormalised_cubic_sample_is_skipped_as_too_fast() {
        use crate::clip::{Channel, Clip, LoopMode, Track};
        use crate::set::{AnimSet, Bound, ClipId};
        use crate::skeleton::Skeleton;
        use specula_model::{Bone, Rig};
        let rig = Rig {
            bones: vec![
                Bone { name: "root".into(), parent: None, head: [0.0; 3], tail: [0.0, 0.1, 0.0] },
                Bone { name: "wheel_1l".into(), parent: Some(0), head: [0.5, 0.3, 0.0], tail: [0.6, 0.3, 0.0] },
            ],
        };
        let skel = Skeleton::from_rig(&rig).unwrap();
        let t30: Vec<f32> = (0..=6).map(|k| k as f32 / 30.0).collect();
        let clip = Clip {
            name: "short_h".into(),
            duration: t30[6],
            looping: LoopMode::Once,
            distance: 0.0,
            tracks: vec![Track {
                bone: "wheel_1l".into(),
                channel: Channel::Rotation,
                keys: keys(Interp::Cubic, &t30, &[[0.0, 0.0, 0.0, 5e-4]; 7]),
            }],
            curves: Vec::new(),
            events: Vec::new(),
            notes: Vec::new(),
            gait: None,
            off_ground: false,
        };
        let mut set = AnimSet::new(skel);
        set.clips.push(Bound { clip, bones: vec![1], root_t: None });
        let rep = super::check_rolling(&set, "short_h", ClipId(0), &super::MotionRules::default());
        assert!(
            rep.skipped.iter().any(|s| s.contains("wheel_1l") && s.contains("under 1e-3")),
            "expected short-h skip note: {rep:?}"
        );
        let c = &rep.checks[0];
        assert!(!c.passed, "clip with only a short-h wheel must fail: {c:?}");
        let detail = |k: &str| c.detail.iter().find(|(n, _)| *n == k).map(|(_, v)| *v);
        assert_eq!(detail("wheels_checked"), Some(0.0), "{c:?}");
        assert_eq!(detail("wheels_too_fast"), Some(1.0), "{c:?}");
    }

    #[test]
    fn check_interactions_reports_gaze_out_of_cone_and_passing_contracts() {
        use crate::interact::{GripKind, HandSide, InteractionContract};
        use crate::skeleton::Skeleton;
        use specula_model::{Bone, ModelLandmark, Rig};

        let b = |name: &str, parent: Option<usize>, head: [f32; 3], tail: [f32; 3]| Bone {
            name: name.into(),
            parent,
            head,
            tail,
        };
        let skel = Skeleton::from_rig(&Rig {
            bones: vec![
                b("root", None, [0.0, 0.0, 0.0], [0.0, 0.1, 0.0]),
                b("hips", Some(0), [0.0, 0.95, 0.0], [0.0, 1.12, 0.0]),
                b("chest", Some(1), [0.0, 1.30, 0.0], [0.0, 1.48, 0.0]),
                b("neck", Some(2), [0.0, 1.48, 0.0], [0.0, 1.58, 0.0]),
                b("head", Some(3), [0.0, 1.58, 0.0], [0.0, 1.78, 0.0]),
                b("eye_l", Some(4), [0.032, 1.67, 0.085], [0.032, 1.67, 0.10]),
                b("eye_r", Some(4), [-0.032, 1.67, 0.085], [-0.032, 1.67, 0.10]),
                b("eyelid_l", Some(4), [0.032, 1.67, 0.085], [0.032, 1.68, 0.10]),
                b("eyelid_r", Some(4), [-0.032, 1.67, 0.085], [-0.032, 1.68, 0.10]),
                b("upperarm_r", Some(2), [-0.19, 1.43, 0.0], [-0.24, 1.14, 0.0]),
                b("forearm_r", Some(9), [-0.24, 1.14, 0.0], [-0.26, 0.87, 0.02]),
                b("hand_r", Some(10), [-0.26, 0.87, 0.02], [-0.26, 0.78, 0.02]),
            ],
        })
        .unwrap();

        let target_lms = vec![ModelLandmark {
            name: "target.pt".into(),
            bone_idx: None,
            pos: [0.0, 0.0, 0.0],
            frame: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            radius_m: 0.018,
        }];

        // 1. In-cone gaze + reachable right-hand grip passes every tolerance.
        let actors = vec![
            super::InteractionCheckActor {
                entity_id: 1,
                label: "/hero".into(),
                world_transform: crate::math::Affine::IDENTITY,
                skeleton: Some(skel.clone()),
                landmarks: Vec::new(),
                parent_socket: None,
                interactions: vec![
                    InteractionContract::Gaze {
                        target_entity: 2,
                        target_landmark: "target.pt".into(),
                        weight: 1.0,
                        head_share: 0.65,
                        max_head_deg: 65.0,
                        eye_vergence: true,
                    },
                    InteractionContract::Grip {
                        hand: HandSide::Right,
                        target_entity: 3,
                        target_landmark: "target.pt".into(),
                        grip_kind: GripKind::Power,
                        grip_shape: None,
                        grip_radius_m: 0.018,
                        thumb_oppose: true,
                        pole_hint: None,
                    },
                ],
                facial: None,
            },
            super::InteractionCheckActor {
                entity_id: 2,
                label: "/focus".into(),
                world_transform: crate::math::Affine::translate([0.4, 1.75, 1.6]),
                skeleton: None,
                landmarks: target_lms.clone(),
                parent_socket: None,
                interactions: Vec::new(),
                facial: None,
            },
            super::InteractionCheckActor {
                entity_id: 3,
                label: "/hilt".into(),
                world_transform: crate::math::Affine::translate([-0.22, 1.08, 0.32]),
                skeleton: None,
                landmarks: target_lms.clone(),
                parent_socket: None,
                interactions: Vec::new(),
                facial: None,
            },
        ];
        let rep = super::check_interactions(1, &actors, 10.0, 0.2, 0.0, |_, _| None);
        assert!(rep.passed(), "in-cone gaze + grip should pass: {}", rep.to_json(40));
        assert_eq!(rep.frames_sampled, 3);

        // 2. Target directly behind actor triggers explicit "out_of_cone" diagnostic.
        let mut behind = actors.clone();
        behind[1].world_transform = crate::math::Affine::translate([0.0, 1.67, -2.0]);
        let rep_behind = super::check_interactions(1, &behind, 10.0, 0.0, 0.0, |_, _| None);
        assert!(!rep_behind.passed(), "behind-actor gaze must report out_of_cone failure");
        assert!(
            rep_behind.report.notes.iter().any(|n| n.contains("out_of_cone")),
            "notes must explicitly contain out_of_cone: {:?}",
            rep_behind.report.notes
        );
        assert!(rep_behind.summaries[0].out_of_cone);
    }
}
