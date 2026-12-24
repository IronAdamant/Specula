//! Procedural motion generators: small JSON specs that produce ordinary [`Clip`]s, so agents
//! author creature motion with parameters (stride, bounce, sway, swing) instead of keyframes.
//!
//! Every spec has `name`, `kind`, `duration` (s) and optionally `rate` (keys/s, default 30),
//! `loop`, `events` (extra `{name, time, data}`) and `wobble` (sine layers on any bone). Kinds:
//!
//! | kind | motion | default loop |
//! |---|---|---|
//! | `gait` | walk/run/stomp cycle: IK feet (planted stance, lifted swing), pelvis bounce/sway/roll/twist, spine lean and counter-twist, arm swing, limp; `footstep` events; `distance` = `stride` for speed matching | loop |
//! | `idle` | `gait` with no stride: breathing, sway and a slow look while the feet stay planted | loop |
//! | `hover` | float: pelvis bob and drift, a bone `chain` (tail, shroud) waving with a delay per bone | loop |
//! | `swing` | rest → `windup` pose → `strike` pose → hold → rest, with a `hit` event; feet stay planted | once |
//! | `leap` | crouch, ballistic root arc (`distance`, `height`) with tucked legs, landing absorb; `takeoff`/`land` events; root motion | once |
//! | `collapse` | death: `topple`, `crumble`, `scatter` (bones fly apart, seeded) or `fade` (rise, spin, shrink, `opacity` curve); `reach` (deg) swings the arms forward over the head as a topple falls, so a body face down ends with them along the ground | once |
//! | `wobble` | only the `wobble` layers (mechanisms, flames) | loop |
//! | `keys` | keyframed poses: `keys: [{time, pose: {bone: {rot, move, scale}}}]`, `interp` (`step`, `linear`, `cubic`); bones missing from a key are at rest in it; feet stay planted when `legs` are given | once |
//! | `pose` | one held `pose` (a hand-authored stance, a grip) | loop |
//! | `recoil` | a hit or kick: snaps to `pose` over `attack` s, then springs back (`frequency` Hz, `damping` ratio); made for additive layers | once |
//! | `breathe` | breathing only: the last `spine` bone pitches `deg` and swells `scale`, `breaths` per loop, the head counters; made for additive layers | loop |
//! | `chain` | secondary motion over another clip (`source`, earlier in the set): a bone `chain` (tail, shroud, cloth strip) simulated as a damped spring chain (`stiffness`, `damping`, `gravity`) driven by the source's motion and travel, then baked; loops seamlessly | the source's |
//! | `mechanism` | rigid machines: `wheels` turn by `distance` over their `radius` (no slip), knuckles `steer` lock to lock by Ackermann's geometry (the inner wheel more) | loop |
//!
//! `"body": "auto"` fills `pelvis`, `spine`, `head`, `legs` and `arms` from the rig's bone names
//! (`hips`/`pelvis`, `spine*`/`chest`, `head`, `thigh_X`/`shin_X`/`foot_X`, `upperarm_X`/`forearm_X`
//! for every side `X`), legs half a cycle apart and each arm against its side's leg: a walk cycle
//! from a rig and a gait description (`{"kind": "gait", "body": "auto", "stride": 1.0, ...}`).
//! Anything given explicitly wins.
//!
//! Body parts are named bones: `pelvis`, `spine` (list, lower first), `head`, `legs`
//! (`{thigh, shin, foot, phase, lift, foot_pitch, z, ankle_y}`), `arms`
//! (`{upper, fore, phase, swing, bend, roll, lag, adduct}`). Angles are degrees about the model axes
//! (rest frames are model-aligned): +X pitches forward/down (bends knees, nods, opens jaws),
//! −X swings a hanging arm forward. Generators need a skeleton with model-aligned rest frames
//! (every recipe rig).
//!
//! The legs are solved with analytic two-bone IK every key, so a gait's planted foot moves
//! backwards in a straight line at exactly `stride / duration`: playing the clip at the matched
//! rate leaves no foot sliding. The pelvis is lowered automatically (`crouch`) when a leg would
//! have to over-stretch.

use specula_core::rng::Rng;
use specula_core::Json;

use crate::clip::{Channel, Clip, Curve, Event, GaitMeta, Interp, Keys, LoopMode, Track};
use crate::error::{err, num, vecn, AnimError, AnimErrorCode, Obj};
use crate::ik::{Chain3, Chain4, FootPosture};
use crate::math::{
    self, cos_turns, frac, inverse, math3, qaxis, qconj, qeuler, qframe, qmul, qnorm, qrot, rotation_of, sin_turns, smoothstep, Affine, Transform, V3, Q, QID,
};
use crate::set::AnimSet;
use crate::skeleton::{Pose, Skeleton};

/// Generator kinds.
pub const KINDS: &[&str] = &["gait", "idle", "hover", "swing", "leap", "collapse", "wobble", "keys", "pose", "recoil", "breathe", "chain", "mechanism", "undulate", "flap", "glide", "expression"];
/// Most keys a `keys` spec may list.
pub const MAX_POSE_KEYS: usize = 256;
/// Most bones a `chain` may simulate.
pub const MAX_CHAIN: usize = 16;

/// Most a leg may stretch, as a fraction of its full length, before the pelvis is lowered.
pub const MAX_REACH: f32 = 0.97;
/// Most a leg may stretch during standing `idle` before the pelvis is lowered: avoids the forced
/// ~26 mm / ~22° knee squat imposed by locomotion's `0.97` while preserving a relaxed 5–7° soft
/// standing knee (never locking into hyperextension at `1.0`).
pub const IDLE_MAX_REACH: f32 = 0.994;
/// Most legs or arms a generator spec may list.
pub const MAX_LIMBS: usize = 8;
/// Most `wobble` layers in one spec.
pub const MAX_WOBBLES: usize = 64;
/// Most generation work one generated clip may take, in frames × bones (a 60 s gait at 120 Hz on
/// an 18-bone rig is about 130,000: refused; Sepulcra's clips run about 30 to 121 frames each).
pub const MAX_CLIP_WORK: u64 = 24_000;
/// Most generation work all the generated clips of one anim set may take together, in frames ×
/// bones (overlays of world assets count too). Sepulcra's largest set (the colossus) is about
/// 11,000. About a quarter of a second of generation at the limit (release).
pub const MAX_SET_WORK: u64 = 160_000;
/// The most keys a second a generated clip takes by default: 48 keys over the clip, at least 30
/// and at most this a second.
pub const DEFAULT_RATE_MOST: f32 = 120.0;
/// The most keys a second a generator spec may ask for (`rate`): 48 keys over the shortest clip
/// (0.05 s), so that a wheel's one turn in the shortest roll keeps 48 keys (EXEMPLARIA.md, stage
/// M: a roll keyed under about 48 keys a turn slips between its keys as it is played). What
/// bounds the work is [`MAX_CLIP_WORK`], not the rate; the clip format has no rate of its own
/// (its keys are times, increasing, at most `clip::MAX_KEYS` a track).
pub const MAX_RATE: f32 = 960.0;
/// The least keys a turn a turning part is keyed at by default (EXEMPLARIA.md, stage M): a roll
/// keyed under about 48 keys a turn slips between its keys as it is played, and `rolling` reads
/// it.
pub const KEYS_A_TURN: f32 = 48.0;

/// The rate (keys a second) that keys a part making `turns` turns in `duration` seconds at least
/// [`KEYS_A_TURN`] times a turn, where the default rate (48 keys over the clip, at least 30 and
/// at most [`DEFAULT_RATE_MOST`] a second) keys it fewer: [`KEYS_A_TURN`] a turn, rounded up to a
/// ten-thousandth, at most [`MAX_RATE`]; `None` where the default already keys it so. The wheeled
/// plan (specula-exemplaria) says the rate of its one-turn rolls shorter than 0.4 s by it; the
/// `mechanism` generator with no `rate` no longer keys by a rate but by a count of key intervals
/// ([`mechanism_intervals`]).
pub fn keys_a_turn_rate(turns: f64, duration: f64) -> Option<f64> {
    let wanted = f64::from(KEYS_A_TURN) * turns / duration;
    let default = (48.0 / duration).clamp(30.0, f64::from(DEFAULT_RATE_MOST));
    (wanted > default).then(|| (specula_core::dmath::ceil_f64(wanted * 1e4) / 1e4).min(f64::from(MAX_RATE)))
}

/// What held a `mechanism` clip with no `rate` under [`KEYS_A_TURN`] keys a turn (EXEMPLARIA.md,
/// "The rolling check's limit", D5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Held {
    /// [`MAX_RATE`] keys a second.
    Rate,
    /// A track's `clip::MAX_KEYS` keys.
    Track,
    /// [`MAX_CLIP_WORK`] frames × bones a clip.
    Work,
}

/// The key intervals of a `mechanism` clip with no `rate` whose fastest wheel makes `turns` turns
/// (`mechanism::turns_most`) in `duration` seconds on a rig of `bones` bones, given `n0`, the
/// intervals of the default every generator uses (`round(duration × clamp(48/duration, 30, 120))`
/// in f32). EXEMPLARIA.md, "The rolling check's limit", D5:
///
/// `n = max(n₀, min(⌈48 N (1 − 10⁻⁶)⌉, n_cap))`, with
/// `n_cap = min(round(duration × 960), MAX_KEYS − 1, ⌊MAX_CLIP_WORK / bones⌋ − 1)`.
///
/// `48 N (1 − 10⁻⁶)` is in f64 (N is read from the spec's text in f64); the factor is the spec's
/// numbers' precision (the generator turns its wheels by f32 distance and radius), so a one-turn
/// roll whose distance is written as `2πr` in decimal stays at 48 intervals, not 49.
/// `round(duration × 960)` is in f32, as a given `rate` of 960 is keyed. With the limits that
/// held it where `n < 48 N (1 − 10⁻⁶)` (those equal to `n_cap`), else none.
fn mechanism_intervals(turns: f64, duration: f32, bones: usize, n0: usize) -> (usize, Vec<Held>) {
    let wanted = f64::from(KEYS_A_TURN) * turns * (1.0 - 1e-6);
    let by_rate = specula_core::dmath::round(duration * MAX_RATE) as usize;
    let by_track = crate::clip::MAX_KEYS - 1;
    let by_work = (MAX_CLIP_WORK / (bones as u64).max(1)).saturating_sub(1) as usize;
    let cap = by_rate.min(by_track).min(by_work);
    let ceil = specula_core::dmath::ceil_f64(wanted.min(cap as f64 + 1.0)) as usize;
    let n = n0.max(ceil.min(cap));
    let held = if (n as f64) < wanted {
        [(Held::Rate, by_rate), (Held::Track, by_track), (Held::Work, by_work)].into_iter().filter(|&(_, v)| v == cap).map(|(h, _)| h).collect()
    } else {
        Vec::new()
    };
    (n, held)
}

/// The note a `mechanism` clip carries where [`mechanism_intervals`] held it under
/// [`KEYS_A_TURN`] keys a turn, naming the limit that held it.
fn held_note(held: &[Held], n: usize, turns: f64, duration: f32, bones: usize) -> String {
    let says = |h: Held| match h {
        Held::Rate => "the most a generator keys".to_string(),
        Held::Track => format!("as many as a track's {} keys allow", crate::clip::MAX_KEYS),
        Held::Work => format!("as many as the {MAX_CLIP_WORK} frames × bones a clip allows ({bones} bones)"),
    };
    let rate = if held.first() == Some(&Held::Rate) { f64::from(MAX_RATE) } else { n as f64 / f64::from(duration) };
    let hint = match held.first() {
        Some(Held::Track) => "fewer turns",
        Some(Held::Work) => "fewer turns or fewer bones",
        _ => "fewer turns or a longer clip",
    };
    let held: Vec<String> = held.iter().map(|&h| says(h)).collect();
    format!("keyed {} times a second, {}: its fastest wheel makes {turns:.3} turns in {duration} s, so {:.1} keys a turn, under the {KEYS_A_TURN} under which `rolling` reads the slip between keys ({hint})", specula_core::dmath::round_f64(rate * 100.0) / 100.0, held.join(", and "), n as f64 / turns)
}

use specula_model::rig::MAX_BONES;

// Each generator kind is a file of its own (gen/<kind>.rs).
mod gait;
mod hover;
mod swing;
mod leap;
mod collapse;
mod keyed;
mod recoil;
mod breathe;
mod chain;
mod mechanism;
mod undulate;
mod flap;
mod expression;
pub use flap::{cruise_speed_ms, pennycuick_freq_hz, stroke_angle_deg};
use {gait::gait, hover::hover, swing::swing, leap::leap, collapse::collapse, keyed::keyed, recoil::recoil, breathe::breathe, chain::chain, mechanism::mechanism, undulate::undulate, flap::{flap, glide}, expression::expression};

/// Generates the clip a spec describes, for `skel`. Errors carry paths under `path`. Kinds that
/// build on other clips (`chain`) need [`generate_in`].
pub fn generate(spec: &Json, path: &str, skel: &Skeleton) -> Result<Clip, AnimError> {
    generate_inner(spec, skel, None).map(|(c, _)| c).map_err(|e| e.under(path))
}

/// [`generate`] for a clip of `set`: generators may build on the set's clips.
pub fn generate_in(spec: &Json, path: &str, set: &AnimSet) -> Result<Clip, AnimError> {
    generate_counted(spec, path, set).map(|(c, _)| c)
}

/// [`generate_in`], with the generation work it took (frames × bones), refused past
/// [`MAX_CLIP_WORK`] or past what is left of the set's [`MAX_SET_WORK`].
pub(crate) fn generate_counted(spec: &Json, path: &str, set: &AnimSet) -> Result<(Clip, u64), AnimError> {
    generate_inner(spec, &set.skeleton, Some(set)).map_err(|e| e.under(path))
}

// ---------------------------------------------------------------------------------------------
// Body description

/// True when `bone` descends steeply toward the ground (a digitigrade/unguligrade metapodial
/// or arthropod tarsus, as opposed to a flat plantigrade foot extending horizontally forward).
/// The `1.05` threshold keeps every plantigrade human/Sepulcra foot (max `-dy/dh = 1.00`) on the
/// two-bone plantigrade path.
pub(crate) fn is_upright_metapodial(skel: &Skeleton, bone: usize) -> bool {
    let d = math3::sub(skel.tails[bone], skel.heads[bone]);
    let len = math3::length(d);
    let horiz = specula_core::dmath::hypot(d[0], d[2]);
    len > 1e-4 && -d[1] > 1.05 * horiz
}

#[derive(Clone, Debug)]
enum LegSolver {
    Two,
    Three(Chain3),
    Four(Chain4),
}

#[derive(Clone, Debug)]
struct Leg {
    coxa: Option<usize>,
    /// Optional dorsal scapula (`*blade*` / `*scapula*`) parent of `thigh` on cursorial forelimbs.
    scapula: Option<usize>,
    thigh: usize,
    shin: usize,
    metapodial: Option<usize>,
    foot: Option<usize>,
    /// Bone whose sole/tip contacts the ground (`foot` if given, else `metapodial`, else `shin`).
    contact_bone: usize,
    solver: LegSolver,
    posture: FootPosture,
    phase: f32,
    /// True when `phase` was explicitly set in the leg spec (wins over a named `pattern`).
    phase_explicit: bool,
    /// Optional per-leg duty factor override.
    duty: Option<f32>,
    lift: f32,
    foot_pitch: f32,
    /// Rest model-space IK end point (ankle for two-bone; paw/hoof/tarsus tip for 3-/4-bone).
    ankle: V3,
    /// Stance centre (model space, root at rest).
    plant: V3,
    /// Rest thigh and shin vectors (used by legacy two-bone IK).
    a: V3,
    b: V3,
    /// Rest bend-plane normal and knee side (used by legacy two-bone IK).
    n0: V3,
    side: f32,
    /// Full straightened length of the solved IK chain (for auto-crouch scaling).
    reach_len: f32,
    /// Total rest length of all segments of this leg (reference for sprawling/arthropod bands).
    total_len: f32,
}

#[derive(Clone, Debug)]
struct Arm {
    upper: usize,
    fore: Option<usize>,
    phase: f32,
    swing: f32,
    bend: f32,
    roll: f32,
    lag: f32,
    adduct: f32,
    /// True when `adduct` was explicitly set in the arm spec (wins over automatic A-pose adduction).
    adduct_explicit: bool,
}

#[derive(Clone, Debug)]
struct Wobble {
    bone: usize,
    axis: usize,
    deg: f32,
    scale: f32,
    cycles: f32,
    phase: f32,
}

#[derive(Clone, Debug, Default)]
struct Body {
    pelvis: Option<usize>,
    spine: Vec<usize>,
    head: Option<usize>,
    legs: Vec<Leg>,
    arms: Vec<Arm>,
    wobbles: Vec<Wobble>,
    /// True when multi-segment IK, named gait patterns, explicit postures, Froude scaling or
    /// per-leg duties are active; false keeps the legacy two-bone path bit-identical.
    enhanced: bool,
}

impl Body {
    /// Mean vertical height of the legs' top joints above the shared rest ground plane (hip /
    /// withers height for Alexander & Jayes dynamic similarity).
    fn hip_height(&self, skel: &Skeleton) -> f32 {
        if self.legs.is_empty() {
            return self.pelvis.map_or(1.0, |p| skel.heads[p][1].max(0.05));
        }
        let ground = self.legs.iter().map(|l| skel.heads[l.contact_bone][1].min(skel.tails[l.contact_bone][1])).fold(f32::MAX, f32::min);
        let sum: f32 = self.legs.iter().map(|l| (skel.heads[l.coxa.unwrap_or(l.thigh)][1] - ground).max(0.01)).sum();
        (sum / self.legs.len() as f32).max(0.05)
    }

    /// Mean total rest length across all legs (reference for sprawling/arthropod gaits).
    fn mean_leg_length(&self) -> f32 {
        if self.legs.is_empty() {
            return 1.0;
        }
        let sum: f32 = self.legs.iter().map(|l| l.total_len).sum();
        (sum / self.legs.len() as f32).max(0.05)
    }
}

/// Rest-relative deltas for every bone at one key, plus IK foot targets.
#[derive(Clone, Debug)]
struct Frame {
    d: Vec<Transform>,
    /// Per leg: ankle target (model space with the root at rest) and foot pitch (deg).
    feet: Vec<Option<(V3, f32)>>,
    /// Optional per-leg foot world yaw (deg about +Y, 0.0 for straight locomotion).
    foot_yaws: Vec<f32>,
}

impl Frame {
    fn new(bones: usize, legs: usize) -> Frame {
        Frame { d: vec![Transform::IDENTITY; bones], feet: vec![None; legs], foot_yaws: vec![0.0; legs] }
    }
    fn rot(&mut self, b: usize, q: Q) {
        self.d[b].r = qmul(self.d[b].r, q);
    }
    fn mov(&mut self, b: usize, v: V3) {
        self.d[b].t = math3::add(self.d[b].t, v);
    }
    fn scale(&mut self, b: usize, s: V3) {
        self.d[b].s = math3::mul(self.d[b].s, s);
    }
}

fn bone_of(skel: &Skeleton, name: &str, path: &str) -> Result<usize, AnimError> {
    skel.find(name).ok_or_else(|| err(path, AnimErrorCode::UnknownBone, format!("no bone '{name}' (bones: {})", skel.names.join(", "))))
}

fn opt_bone(o: &mut Obj, k: &str, skel: &Skeleton) -> Result<Option<usize>, AnimError> {
    let p = o.at(k);
    o.str(k)?.map(|n| bone_of(skel, n, &p)).transpose()
}

fn req_bone(o: &mut Obj, k: &str, skel: &Skeleton) -> Result<usize, AnimError> {
    let p = o.at(k);
    bone_of(skel, o.req_str(k)?, &p)
}

fn opt_bone_any(o: &mut Obj, keys: &[&'static str], skel: &Skeleton) -> Result<Option<(usize, &'static str)>, AnimError> {
    let mut found: Option<(usize, &'static str)> = None;
    for &k in keys {
        if let Some(b) = opt_bone(o, k, skel)? {
            if let Some((_, first)) = found {
                return Err(err(&o.at(k), AnimErrorCode::Duplicate, format!("'{k}' duplicates '{first}'")));
            }
            found = Some((b, k));
        }
    }
    Ok(found)
}

fn req_bone_any(o: &mut Obj, keys: &[&'static str], skel: &Skeleton) -> Result<(usize, &'static str), AnimError> {
    match opt_bone_any(o, keys, skel)? {
        Some(found) => Ok(found),
        None => Err(err(&o.at(keys[0]), AnimErrorCode::MissingField, format!("missing \"{}\"", keys[0]))),
    }
}

fn parse_posture(o: &mut Obj, key: &str) -> Result<Option<FootPosture>, AnimError> {
    match o.str(key)? {
        None | Some("auto") => Ok(None),
        Some(s) => FootPosture::parse(s)
            .map(Some)
            .ok_or_else(|| err(&o.at(key), AnimErrorCode::UnknownName, format!("foot_posture '{s}' (auto, plantigrade, digitigrade, unguligrade)"))),
    }
}

/// Fails with `Limit` (before any work) if a list has more than `max` entries.
fn capped<'a>(o: &mut Obj<'a>, k: &str, max: usize) -> Result<Option<&'a [Json]>, AnimError> {
    let p = o.at(k);
    match o.arr(k)? {
        Some(items) if items.len() > max => {
            Err(err(&p, AnimErrorCode::Limit, format!("{} entries; at most {max}", items.len())).with_numbers(items.len() as f64, max as f64))
        }
        other => Ok(other),
    }
}

fn bone_list(o: &mut Obj, k: &str, skel: &Skeleton) -> Result<Vec<usize>, AnimError> {
    let p = o.at(k);
    let Some(items) = capped(o, k, MAX_BONES)? else { return Ok(Vec::new()) };
    items
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let ip = format!("{p}[{i}]");
            bone_of(skel, v.as_str().ok_or_else(|| err(&ip, AnimErrorCode::WrongType, "expected a bone name"))?, &ip)
        })
        .collect()
}

fn child_of(skel: &Skeleton, child: usize, parent: usize, path: &str) -> Result<(), AnimError> {
    if skel.parents[child] != Some(parent as u16) {
        return Err(err(path, AnimErrorCode::InvalidRig, format!("'{}' must be a child of '{}'", skel.names[child], skel.names[parent])));
    }
    Ok(())
}

/// The body parts a rig's bone names suggest (`"body": "auto"`), as spec JSON.
/// Supports 2-bone humanoids/bipeds, 3-segment digitigrade/unguligrade quadrupeds and birds,
/// and 4-segment 6- or 8-legged arthropods (`coxa*` → `femur*` → `tibia*` → `tarsus*`).
fn auto_body(skel: &Skeleton, has_pattern: bool) -> Vec<(&'static str, Json)> {
    let find = |names: &[&str]| names.iter().find_map(|n| skel.find(n));
    let find_child = |parent: usize, prefixes: &[&str], side: &str| -> Option<usize> {
        prefixes.iter().find_map(|pref| {
            let nm = format!("{pref}{side}");
            skel.find(&nm).filter(|&b| skel.parents[b] == Some(parent as u16))
        })
    };
    let mut out: Vec<(&'static str, Json)> = Vec::new();
    let pelvis = find(&["hips", "pelvis", "thorax", "cephalothorax", "body"]);
    if let Some(p) = pelvis {
        out.push(("pelvis", Json::Str(skel.names[p].clone())));
    }
    let head = find(&["head"]);
    // The spine: the head's ancestors below it and above the pelvis, lowest first.
    if let (Some(h), Some(p)) = (head, pelvis) {
        let mut chain = Vec::new();
        let mut k = skel.parents[h];
        while let Some(i) = k {
            if i as usize == p {
                break;
            }
            chain.push(i as usize);
            k = skel.parents[i as usize];
        }
        chain.reverse();
        if !chain.is_empty() {
            out.push(("spine", Json::arr(chain.iter().map(|&b| Json::Str(skel.names[b].clone())))));
        }
    }
    if let Some(h) = head {
        out.push(("head", Json::Str(skel.names[h].clone())));
    }
    let ground_y = (1..skel.len()).flat_map(|b| [skel.heads[b][1], skel.tails[b][1]]).fold(f32::MAX, f32::min);
    let top_y = (1..skel.len()).flat_map(|b| [skel.heads[b][1], skel.tails[b][1]]).fold(f32::MIN, f32::max);
    let skel_height = (top_y - ground_y).max(0.1);
    let mut used = vec![false; skel.len()];
    let mut legs = Vec::new();
    let mut arms = Vec::new();
    // Pass 1: 4-segment arthropod legs (`coxa{side}` → `femur{side}` → `tibia{side}` → `tarsus{side}`).
    for (i, name) in skel.names.iter().enumerate() {
        if used[i] {
            continue;
        }
        let Some(side) = name.strip_prefix("coxa") else { continue };
        let Some(fe) = find_child(i, &["femur", "thigh", "upper"], side) else { continue };
        let Some(ti) = find_child(fe, &["tibia", "shin", "middle"], side) else { continue };
        let Some(ta) = find_child(ti, &["tarsus", "metatarsus", "metapodial", "foot"], side) else { continue };
        let end = find_child(ta, &["claw", "pretarsus", "foot", "paw"], side);
        if used[fe] || used[ti] || used[ta] || end.is_some_and(|e| used[e]) {
            continue;
        }
        used[i] = true;
        used[fe] = true;
        used[ti] = true;
        used[ta] = true;
        if let Some(e) = end {
            used[e] = true;
        }
        let phase = if legs.len() % 2 == 0 { 0.0 } else { 0.5 };
        let mut leg = vec![
            ("coxa", Json::Str(name.clone())),
            ("thigh", Json::Str(skel.names[fe].clone())),
            ("shin", Json::Str(skel.names[ti].clone())),
            ("metapodial", Json::Str(skel.names[ta].clone())),
        ];
        if !has_pattern {
            leg.push(("phase", Json::Num(phase)));
        }
        if let Some(e) = end {
            leg.push(("foot", Json::Str(skel.names[e].clone())));
        }
        legs.push(Json::obj(leg));
    }
    // Pass 2: vertebrate legs (`thigh*`, `femur*`, ground-reaching `humerus*`, and prefixed
    // quadruped layouts such as `{front|hind|fore|rear|back}_upper{side}` → `*_lower` → `*_paw`,
    // or → `*_meta` → `*_paw` with a metapodial).
    for (i, name) in skel.names.iter().enumerate() {
        if used[i] {
            continue;
        }
        let (lead, side, is_thigh, is_humerus) = if let Some(s) = name.strip_prefix("thigh") {
            ("", s, true, false)
        } else if let Some(s) = name.strip_prefix("femur") {
            ("", s, false, false)
        } else if let Some(s) = name.strip_prefix("humerus") {
            ("", s, false, true)
        } else if let Some((pref, s)) = ["front_", "hind_", "fore_", "rear_", "back_"].into_iter().find_map(|p| {
            let rest = name.strip_prefix(p)?;
            ["upper", "thigh", "femur", "humerus"].into_iter().find_map(|u| rest.strip_prefix(u).map(|s| (p, s)))
        }) {
            (pref, s, false, false)
        } else {
            continue;
        };
        let find_seg = |parent: usize, mids: &[&str]| -> Option<usize> {
            mids.iter().find_map(|m| {
                let nm = format!("{lead}{m}{side}");
                skel.find(&nm).filter(|&b| skel.parents[b] == Some(parent as u16))
            })
        };
        let Some(sh) = find_seg(i, &["shin", "lower", "tibia", "tibiotarsus", "radius", "ulna"]) else { continue };
        if used[sh] {
            continue;
        }
        let meta = find_seg(sh, &["metatarsal", "metacarpal", "metapodial", "meta", "tarsometatarsus", "cannon", "tarsus"]).filter(|&m| !used[m]);
        let foot = match meta {
            Some(m) => find_seg(m, &["foot", "paw", "hoof", "digits", "toes", "claw"]).filter(|&f| !used[f]),
            None => find_seg(sh, &["foot", "paw", "hoof", "digits", "toes"]).filter(|&f| !used[f]),
        };
        // Guard against bird wings (`humerus` → `ulna` → `carpometacarpus`): only treat `humerus*`
        // as a weight-bearing foreleg when its distal end reaches near the ground.
        if is_humerus {
            let end_b = foot.or(meta).unwrap_or(sh);
            let tip_y = skel.heads[end_b][1].min(skel.tails[end_b][1]);
            if tip_y > ground_y + 0.25 * skel_height {
                continue;
            }
        }
        used[i] = true;
        used[sh] = true;
        if let Some(m) = meta {
            used[m] = true;
        }
        if let Some(f) = foot {
            used[f] = true;
        }
        let phase = if legs.len() % 2 == 0 { 0.0 } else { 0.5 };
        let mut leg = vec![("thigh", Json::Str(name.clone())), ("shin", Json::Str(skel.names[sh].clone()))];
        if !has_pattern {
            leg.push(("phase", Json::Num(phase)));
        }
        if let Some(m) = meta {
            leg.push(("metapodial", Json::Str(skel.names[m].clone())));
        }
        if let Some(f) = foot {
            leg.push(("foot", Json::Str(skel.names[f].clone())));
        }
        legs.push(Json::obj(leg));
        if is_thigh {
            let (upper, fore) = (format!("upperarm{side}"), format!("forearm{side}"));
            if let Some(u) = skel.find(&upper) {
                let mut arm = vec![("upper", Json::Str(upper)), ("phase", Json::Num(if phase == 0.0 { 0.5 } else { 0.0 })), ("swing", Json::Num(12.0)), ("bend", Json::Num(10.0))];
                if skel.find(&fore).is_some_and(|f| skel.parents[f] == Some(u as u16)) {
                    arm.push(("fore", Json::Str(fore)));
                }
                arms.push(Json::obj(arm));
            }
        }
    }
    if !legs.is_empty() {
        out.push(("legs", Json::Arr(legs)));
    }
    if !arms.is_empty() {
        out.push(("arms", Json::Arr(arms)));
    }
    out
}

fn parse_body(o: &mut Obj, skel: &Skeleton, looping: bool, enhanced_hint: bool) -> Result<Body, AnimError> {
    let top_posture = parse_posture(o, "foot_posture")?;
    let mut body = Body { pelvis: opt_bone(o, "pelvis", skel)?, spine: bone_list(o, "spine", skel)?, head: opt_bone(o, "head", skel)?, ..Body::default() };
    let mut any_leg_posture = false;
    if let Some(items) = capped(o, "legs", MAX_LIMBS)? {
        let base = o.at("legs");
        let mut explicit_y = Vec::new();
        let mut explicit_z = Vec::new();
        for (i, v) in items.iter().enumerate() {
            let p = format!("{base}[{i}]");
            let mut lo = Obj::new(v, &p, "a leg")?;
            let coxa = opt_bone(&mut lo, "coxa", skel)?;
            let (thigh, thigh_k) = req_bone_any(&mut lo, &["thigh", "upper", "femur", "humerus"], skel)?;
            let (shin, shin_k) = req_bone_any(&mut lo, &["shin", "middle", "tibia", "radius", "tibiotarsus"], skel)?;
            let metapodial = opt_bone_any(&mut lo, &["metapodial", "lower", "metatarsal", "metacarpal", "tarsometatarsus", "cannon", "tarsus"], skel)?;
            let foot = opt_bone_any(&mut lo, &["foot", "paw", "hoof", "digits", "toes", "claw"], skel)?;
            if let Some(c) = coxa {
                child_of(skel, thigh, c, &lo.at(thigh_k))?;
            }
            child_of(skel, shin, thigh, &lo.at(shin_k))?;
            if let Some((m, mk)) = metapodial {
                child_of(skel, m, shin, &lo.at(mk))?;
                if let Some((f, fk)) = foot {
                    child_of(skel, f, m, &lo.at(fk))?;
                }
            } else if let Some((f, fk)) = foot {
                child_of(skel, f, shin, &lo.at(fk))?;
            }
            let leg_posture = parse_posture(&mut lo, "foot_posture")?;
            if leg_posture.is_some() {
                any_leg_posture = true;
            }
            let phase_explicit = lo.get("phase").is_some();
            let phase = lo.num("phase", 0.0, 0.0, 1.0)?;
            let duty = match lo.get("duty") {
                Some(v) => Some(num(v, &lo.at("duty"), 0.15, 0.95)?),
                None => None,
            };
            let lift = lo.num("lift", 1.0, 0.0, 3.0)?;
            let foot_pitch = lo.num("foot_pitch", 0.0, -180.0, 180.0)?;
            let z = lo.num("z", 0.0, -10.0, 10.0)?;
            explicit_z.push(z);
            explicit_y.push(match lo.get("ankle_y") {
                Some(v) => Some(num(v, &lo.at("ankle_y"), -10.0, 100.0)?),
                None => None,
            });
            lo.finish("coxa, thigh, shin, metapodial, foot, phase, duty, lift, foot_pitch, z, ankle_y, foot_posture")?;
            let meta_b = metapodial.map(|(b, _)| b);
            let foot_b = foot.map(|(b, _)| b);
            // Two legs can't drive the same bone (the second solve would overwrite the first).
            let mine = [coxa, Some(thigh), Some(shin), meta_b, foot_b];
            if let Some(other) = body.legs.iter().position(|l| [l.coxa, Some(l.thigh), Some(l.shin), l.metapodial, l.foot].iter().flatten().any(|b| mine.contains(&Some(*b)))) {
                return Err(err(&p, AnimErrorCode::Duplicate, format!("this leg shares a bone with legs[{other}]")));
            }
            let hip = skel.heads[thigh];
            let knee = skel.heads[shin];
            let ankle_two = foot_b.map_or(skel.tails[shin], |f| skel.heads[f]);
            let a = math3::sub(knee, hip);
            let b = math3::sub(ankle_two, knee);
            let chosen_posture = leg_posture.or(top_posture);
            let (solver, posture, contact_bone, ankle, reach_len, total_len) = if let Some(c) = coxa {
                let (lower, end) = match (meta_b, foot_b) {
                    (Some(m), f) => (m, f),
                    (None, Some(f)) => (f, None),
                    (None, None) => return Err(err(&p, AnimErrorCode::InvalidRig, "a 4-segment leg with 'coxa' needs a fourth segment ('metapodial'/'tarsus' or 'foot')")),
                };
                let posture = chosen_posture.unwrap_or(FootPosture::Digitigrade);
                let ch = Chain4::new(skel, c, thigh, shin, lower, end, posture)
                    .ok_or_else(|| err(&p, AnimErrorCode::InvalidRig, "4-segment leg segments must all have positive length"))?;
                let tip = end.map_or(skel.tails[lower], |e| skel.heads[e]);
                let reach = ch.leg.rest_length(skel);
                let tot = ch.rest_length(skel);
                (LegSolver::Four(ch), posture, end.unwrap_or(lower), tip, reach, tot)
            } else if let Some(m) = meta_b {
                let posture = chosen_posture.unwrap_or(FootPosture::Digitigrade);
                let ch = Chain3::new(skel, thigh, shin, m, foot_b, posture)
                    .ok_or_else(|| err(&p, AnimErrorCode::InvalidRig, "3-segment leg segments must all have positive length"))?;
                let tip = foot_b.map_or(skel.tails[m], |f| skel.heads[f]);
                let reach = ch.rest_length(skel);
                (LegSolver::Three(ch), posture, foot_b.unwrap_or(m), tip, reach, reach)
            } else if let Some(f) = foot_b {
                let use_three = match chosen_posture {
                    Some(FootPosture::Plantigrade) => false,
                    Some(FootPosture::Digitigrade | FootPosture::Unguligrade) => true,
                    None => is_upright_metapodial(skel, f),
                };
                if use_three {
                    let posture = chosen_posture.unwrap_or(FootPosture::Digitigrade);
                    let ch = Chain3::new(skel, thigh, shin, f, None, posture)
                        .ok_or_else(|| err(&p, AnimErrorCode::InvalidRig, "3-segment leg segments must all have positive length (thigh, shin and foot need length)"))?;
                    let tip = skel.tails[f];
                    let reach = ch.rest_length(skel);
                    (LegSolver::Three(ch), posture, f, tip, reach, reach)
                } else {
                    if math3::length(a) < 1e-3 || math3::length(b) < 1e-3 {
                        return Err(err(&p, AnimErrorCode::InvalidRig, "thigh and shin must both have length (the shin needs a foot bone or a tail)"));
                    }
                    let reach = math3::length(a) + math3::length(b);
                    let tot = reach + math3::length(math3::sub(skel.tails[f], skel.heads[f]));
                    (LegSolver::Two, FootPosture::Plantigrade, f, ankle_two, reach, tot)
                }
            } else {
                if math3::length(a) < 1e-3 || math3::length(b) < 1e-3 {
                    return Err(err(&p, AnimErrorCode::InvalidRig, "thigh and shin must both have length (the shin needs a foot bone or a tail)"));
                }
                let reach = math3::length(a) + math3::length(b);
                (LegSolver::Two, FootPosture::Plantigrade, shin, ankle_two, reach, reach)
            };
            let cr = math3::cross(a, b);
            let n0 = if math3::length(cr) > 1e-4 * math3::length(a) * math3::length(b) { math3::normalize(cr) } else { [1.0, 0.0, 0.0] };
            let c = math3::normalize(math3::add(a, b));
            let k_side = math3::sub(a, math3::scale(c, math3::dot(a, c)));
            let side = if math3::length(k_side) > 1e-4 {
                if math3::dot(k_side, math3::cross(n0, c)) >= 0.0 {
                    1.0
                } else {
                    -1.0
                }
            } else {
                -1.0 // a straight rest leg bends its knee forward (+Z)
            };
            let scapula = if coxa.is_none() {
                skel.parents[thigh].map(|p| p as usize).filter(|&p| {
                    let n = skel.names[p].as_str();
                    n.contains("blade") || n.contains("scapula")
                })
            } else {
                None
            };
            body.legs.push(Leg {
                coxa,
                scapula,
                thigh,
                shin,
                metapodial: meta_b,
                foot: foot_b,
                contact_bone,
                solver,
                posture,
                phase,
                phase_explicit,
                duty,
                lift,
                foot_pitch,
                ankle,
                plant: [ankle[0], 0.0, hip[2] + z],
                a,
                b,
                n0,
                side,
                reach_len,
                total_len,
            });
        }
        body.enhanced = enhanced_hint || top_posture.is_some() || any_leg_posture || body.legs.iter().any(|l| !matches!(l.solver, LegSolver::Two) || l.duty.is_some());
        if !body.enhanced {
            // Legacy two-bone plant height: explicit, else lowest rest ankle (bit-identical to prior behaviour).
            let ground = body.legs.iter().map(|l| l.ankle[1]).fold(f32::MAX, f32::min);
            for (l, y) in body.legs.iter_mut().zip(explicit_y) {
                l.plant[1] = y.unwrap_or(ground);
            }
        } else {
            // Enhanced / multi-segment plant position: each leg's sole lands on the shared rest
            // ground regardless of differing fore/hind wrist vs hock heights, and preserves the
            // rest footprint Z (essential for radially splayed arthropod and reptile legs).
            let rest_ground = body.legs.iter().map(|l| skel.heads[l.contact_bone][1].min(skel.tails[l.contact_bone][1])).fold(f32::MAX, f32::min);
            for ((l, y), z) in body.legs.iter_mut().zip(explicit_y).zip(explicit_z) {
                let rest_sole = skel.heads[l.contact_bone][1].min(skel.tails[l.contact_bone][1]);
                let default_y = rest_ground + (l.ankle[1] - rest_sole);
                l.plant = [l.ankle[0], y.unwrap_or(default_y), l.ankle[2] + z];
            }
        }
    } else {
        body.enhanced = enhanced_hint || top_posture.is_some();
    }
    if let Some(items) = capped(o, "arms", MAX_LIMBS)? {
        let base = o.at("arms");
        for (i, v) in items.iter().enumerate() {
            let p = format!("{base}[{i}]");
            let mut ao = Obj::new(v, &p, "an arm")?;
            let upper = req_bone(&mut ao, "upper", skel)?;
            let fore = opt_bone(&mut ao, "fore", skel)?;
            if let Some(f) = fore {
                child_of(skel, f, upper, &ao.at("fore"))?;
            }
            let adduct_explicit = ao.get("adduct").is_some();
            let arm = Arm {
                upper,
                fore,
                phase: ao.num("phase", 0.0, 0.0, 1.0)?,
                swing: ao.num("swing", 0.0, -180.0, 180.0)?,
                bend: ao.num("bend", 0.0, -180.0, 180.0)?,
                roll: ao.num("roll", 0.0, -180.0, 180.0)?,
                lag: ao.num("lag", 0.0, 0.0, 1.0)?,
                adduct: ao.num("adduct", 0.0, -180.0, 180.0)?,
                adduct_explicit,
            };
            ao.finish("upper, fore, phase, swing, bend, roll, lag, adduct")?;
            body.arms.push(arm);
        }
    }
    if let Some(items) = capped(o, "wobble", MAX_WOBBLES)? {
        let base = o.at("wobble");
        for (i, v) in items.iter().enumerate() {
            let p = format!("{base}[{i}]");
            let mut wo = Obj::new(v, &p, "a wobble")?;
            let bone = req_bone(&mut wo, "bone", skel)?;
            let axis = match wo.str("axis")? {
                None | Some("x") => 0,
                Some("y") => 1,
                Some("z") => 2,
                Some(other) => return Err(err(&wo.at("axis"), AnimErrorCode::UnknownName, format!("axis '{other}' (x, y or z)"))),
            };
            let w = Wobble {
                bone,
                axis,
                deg: wo.num("deg", 0.0, -180.0, 180.0)?,
                scale: wo.num("scale", 0.0, -0.9, 2.0)?,
                cycles: wo.num("cycles", 1.0, 0.0, 64.0)?,
                phase: wo.num("phase", 0.0, -1.0, 1.0)?,
            };
            if looping && w.cycles != specula_core::dmath::round(w.cycles) {
                return Err(err(&wo.at("cycles"), AnimErrorCode::OutOfRange, "a looping clip's wobble needs a whole number of cycles (seamless loop)"));
            }
            wo.finish("bone, axis, deg, scale, cycles, phase")?;
            body.wobbles.push(w);
        }
    }
    Ok(body)
}

fn axis_vec(a: usize) -> V3 {
    let mut v = [0.0; 3];
    v[a] = 1.0;
    v
}

fn apply_wobbles(f: &mut Frame, body: &Body, s: f32) {
    for w in &body.wobbles {
        if w.deg != 0.0 {
            f.rot(w.bone, qaxis(axis_vec(w.axis), w.deg * sin_turns(w.cycles * s + w.phase)));
        }
    }
    apply_wobble_scales(f, body, s);
}

/// The wobbles' scales alone (the `mechanism` generator keys their rotations in f64 itself).
fn apply_wobble_scales(f: &mut Frame, body: &Body, s: f32) {
    for w in &body.wobbles {
        if w.scale != 0.0 {
            let mut sc = [1.0; 3];
            sc[w.axis] = 1.0 + w.scale * sin_turns(w.cycles * s + w.phase);
            f.scale(w.bone, sc);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Kinematics

fn local_affine(skel: &Skeleton, d: &[Transform], b: usize) -> Affine {
    let r = skel.rest[b];
    Transform { t: math3::add(r.t, d[b].t), r: qmul(r.r, d[b].r), s: math3::mul(r.s, d[b].s) }.to_affine()
}

/// Model-space transform of bone `b` under deltas `d`.
fn global(skel: &Skeleton, d: &[Transform], b: usize) -> Affine {
    let mut chain = Vec::with_capacity(8);
    let mut k = Some(b as u16);
    while let Some(i) = k {
        chain.push(i as usize);
        k = skel.parents[i as usize];
    }
    let mut m = Affine::IDENTITY;
    for &j in chain.iter().rev() {
        m = m.then_after(&local_affine(skel, d, j));
    }
    m
}

/// Model-space transforms of every bone.
fn fk(skel: &Skeleton, d: &[Transform]) -> Vec<Affine> {
    let mut out: Vec<Affine> = Vec::with_capacity(skel.len());
    for b in 0..skel.len() {
        let l = local_affine(skel, d, b);
        let m = match skel.parents[b] {
            Some(p) => out[p as usize].then_after(&l),
            None => l,
        };
        out.push(m);
    }
    out
}

/// Solves every leg with a foot target; returns the largest stretch ratio asked for.
fn solve(skel: &Skeleton, body: &Body, f: &mut Frame) -> f32 {
    let mut worst = 0.0f32;
    let mut has_multi = false;
    for (li, leg) in body.legs.iter().enumerate() {
        let Some((target, pitch)) = f.feet[li] else { continue };
        if !matches!(leg.solver, LegSolver::Two) {
            has_multi = true;
            continue;
        }
        let g_root = global(skel, &f.d, 0);
        let q_root = rotation_of(&g_root);
        // Targets are written with the root at rest; carry them with the root.
        let target = g_root.apply_point(math3::sub(target, skel.heads[0]));
        let parent = skel.parents[leg.thigh].map_or(0, |p| p as usize);
        let gp = if skel.parents[leg.thigh].is_some() { global(skel, &f.d, parent) } else { Affine::IDENTITY };
        // Solve in the thigh's parent space: rest vectors are in its units, so a scaled body
        // (crumbling, shrinking) stays consistent.
        let foot_yaw = f.foot_yaws.get(li).copied().unwrap_or(0.0);
        let q_pitch = qaxis([1.0, 0.0, 0.0], pitch + leg.foot_pitch);
        let q_foot_model = if foot_yaw != 0.0 {
            qmul(q_root, qmul(qaxis([0.0, 1.0, 0.0], foot_yaw), q_pitch))
        } else {
            qmul(q_root, q_pitch)
        };
        let qp_model = rotation_of(&gp);
        let target = inverse(&gp).unwrap_or(Affine::IDENTITY).apply_point(target);
        let qp = QID;
        let hip = math3::add(skel.rest[leg.thigh].t, f.d[leg.thigh].t);
        let (l1, l2) = (math3::length(leg.a), math3::length(leg.b));
        let dv = math3::sub(target, hip);
        let want = math3::length(dv);
        worst = worst.max(want / (l1 + l2));
        let dn = if want > 1e-6 { math3::scale(dv, 1.0 / want) } else { [0.0, -1.0, 0.0] };
        let d = want.clamp((l1 - l2).abs() + 1e-4, (l1 + l2) * (1.0 - 1e-4));
        let np = qrot(qp, leg.n0);
        let mut n1 = math3::sub(np, math3::scale(dn, math3::dot(np, dn)));
        if math3::length(n1) < 1e-4 {
            n1 = math3::perpendicular(dn);
        }
        let n1 = math3::normalize(n1);
        let cos_a = ((l1 * l1 + d * d - l2 * l2) / (2.0 * l1 * d)).clamp(-1.0, 1.0);
        let sin_a = (1.0 - cos_a * cos_a).max(0.0).sqrt();
        let kdir = math3::add(math3::scale(dn, cos_a), math3::scale(math3::cross(n1, dn), sin_a * leg.side));
        let knee = math3::add(hip, math3::scale(kdir, l1));
        let ankle = math3::add(hip, math3::scale(dn, d));
        let q_thigh = qframe(leg.a, leg.n0, kdir, n1);
        let q_shin = qframe(leg.b, leg.n0, math3::sub(ankle, knee), n1);
        f.d[leg.thigh].r = qnorm(qmul(qconj(qp), q_thigh));
        f.d[leg.shin].r = qnorm(qmul(qconj(q_thigh), q_shin));
        if let Some(foot) = leg.foot {
            // Foot model rotation = qp_model · q_shin(parent space) · local.
            f.d[foot].r = qnorm(qmul(qconj(qmul(qp_model, q_shin)), q_foot_model));
        }
    }
    if has_multi {
        let mut pose = Pose {
            local: (0..skel.len())
                .map(|b| {
                    let r = skel.rest[b];
                    Transform { t: math3::add(r.t, f.d[b].t), r: qmul(r.r, f.d[b].r), s: math3::mul(r.s, f.d[b].s) }
                })
                .collect(),
        };
        let mut model = Vec::with_capacity(skel.len());
        skel.model_space(&pose, &mut model);
        let g_root = model[0];
        let q_root = rotation_of(&g_root);
        let write_back = |f: &mut Frame, pose: &Pose, b: usize| {
            f.d[b].r = qnorm(qmul(qconj(skel.rest[b].r), pose.local[b].r));
        };
        let set_end = |pose: &mut Pose, model: &mut [Affine], end: usize, q_foot_model: Q| {
            let p_rot = skel.parents[end].map_or(QID, |p| rotation_of(&model[p as usize]));
            pose.local[end].r = qnorm(qmul(qconj(p_rot), q_foot_model));
            crate::ik::fk_from(skel, pose, model, end);
        };
        for (li, leg) in body.legs.iter().enumerate() {
            let Some((target, pitch)) = f.feet[li] else { continue };
            let target_m = g_root.apply_point(math3::sub(target, skel.heads[0]));
            let foot_yaw = f.foot_yaws.get(li).copied().unwrap_or(0.0);
            let q_pitch = qaxis([1.0, 0.0, 0.0], pitch + leg.foot_pitch);
            let q_foot_model = if foot_yaw != 0.0 {
                qmul(q_root, qmul(qaxis([0.0, 1.0, 0.0], foot_yaw), q_pitch))
            } else {
                qmul(q_root, q_pitch)
            };
            match &leg.solver {
                LegSolver::Two => {}
                LegSolver::Three(ch) => {
                    if let Some(sc) = leg.scapula {
                        let sc_head = model[sc].t;
                        let rest_v = math3::sub(leg.ankle, skel.heads[sc]);
                        let a_rest = specula_core::dmath::atan2(rest_v[2], (-rest_v[1]).max(1e-4));
                        let now_v = qrot(qconj(q_root), math3::sub(target_m, sc_head));
                        let a_now = specula_core::dmath::atan2(now_v[2], (-now_v[1]).max(1e-4));
                        let delta_deg = ((a_now - a_rest).to_degrees() * 0.55).clamp(-28.0, 32.0);
                        if delta_deg.abs() > 1e-4 {
                            let x_axis = qrot(q_root, [1.0, 0.0, 0.0]);
                            let q_swing = qaxis(x_axis, -delta_deg);
                            let p_rot = skel.parents[sc].map_or(QID, |p| rotation_of(&model[p as usize]));
                            let want_m = qnorm(qmul(q_swing, rotation_of(&model[sc])));
                            pose.local[sc].r = qnorm(qmul(qconj(p_rot), want_m));
                            crate::ik::fk_from(skel, &pose, &mut model, sc);
                            write_back(f, &pose, sc);
                        }
                    }
                    let r = crate::ik::three_bone(skel, &mut pose, &mut model, ch, target_m, 1.0, false);
                    worst = worst.max(r.stretch);
                    if let Some(e) = ch.end {
                        set_end(&mut pose, &mut model, e, q_foot_model);
                        write_back(f, &pose, e);
                    }
                    write_back(f, &pose, ch.upper);
                    write_back(f, &pose, ch.middle);
                    write_back(f, &pose, ch.lower);
                }
                LegSolver::Four(ch) => {
                    let r = crate::ik::four_bone(skel, &mut pose, &mut model, ch, target_m, 1.0, false);
                    worst = worst.max(r.stretch);
                    if let Some(e) = ch.leg.end {
                        set_end(&mut pose, &mut model, e, q_foot_model);
                        write_back(f, &pose, e);
                    }
                    write_back(f, &pose, ch.coxa);
                    write_back(f, &pose, ch.leg.upper);
                    write_back(f, &pose, ch.leg.middle);
                    write_back(f, &pose, ch.leg.lower);
                }
            }
        }
    }
    worst
}

/// Converts desired model-space transforms of every bone into rest-relative deltas.
fn deltas_from_globals(skel: &Skeleton, g: &[Affine]) -> Vec<Transform> {
    (0..skel.len())
        .map(|b| {
            let local = match skel.parents[b] {
                Some(p) => inverse(&g[p as usize]).unwrap_or(Affine::IDENTITY).then_after(&g[b]),
                None => g[b],
            };
            let s = [math3::length(local.cols[0]), math3::length(local.cols[1]), math3::length(local.cols[2])];
            Transform { t: math3::sub(local.t, skel.rest[b].t), r: rotation_of(&local), s }
        })
        .collect()
}

// ---------------------------------------------------------------------------------------------
// Kinds

struct Out {
    looping: LoopMode,
    distance: f32,
    events: Vec<Event>,
    curves: Vec<Curve>,
    frames: Vec<Frame>,
    gait: Option<GaitMeta>,
    off_ground: bool,
}

fn generate_inner(spec: &Json, skel: &Skeleton, set: Option<&AnimSet>) -> Result<(Clip, u64), AnimError> {
    if !skel.model_aligned() {
        return Err(err("", AnimErrorCode::InvalidRig, "generators need model-aligned rest frames (recipe rigs)"));
    }
    let has_pattern = spec.get("pattern").is_some();
    // `body: "auto"`: the parts the bone names suggest, under anything given explicitly.
    let auto;
    let spec = match spec.get("body") {
        Some(Json::Str(a)) if a == "auto" => {
            let mut j = spec.clone();
            if let Json::Obj(pairs) = &mut j {
                pairs.retain(|(k, _)| k != "body");
            }
            for (k, v) in auto_body(skel, has_pattern) {
                if j.get(k).is_none() {
                    j.set(k, v);
                }
            }
            auto = j;
            &auto
        }
        Some(_) => return Err(err("body", AnimErrorCode::WrongType, "\"body\": \"auto\" (or leave it out and name the parts)")),
        None => spec,
    };
    let mut o = Obj::new(spec, "", "a generator spec")?;
    let name = o.req_str("name")?.to_string();
    let kind = o.req_str("kind")?;
    let enhanced_hint = kind == "gait" && ["pattern", "froude", "duties", "foot_posture", "spine_flex", "spine_lateral", "hip_height", "style", "turn_deg"].iter().any(|k| spec.get(k).is_some());
    // A chain takes its source's duration and loop mode unless told otherwise.
    let source = if kind == "chain" {
        let sp = o.at("source");
        let src = o.req_str("source")?;
        let set = set.ok_or_else(|| err(&sp, AnimErrorCode::MissingField, "a chain builds on a clip of its anim set: generate it inside the set"))?;
        let id = set.id(src).ok_or_else(|| err(&sp, AnimErrorCode::UnknownName, format!("no clip '{src}' before this one in the set (clips: {})", set.clips().map(|(_, c)| c.name.as_str()).collect::<Vec<_>>().join(", "))))?;
        Some((set, id))
    } else {
        None
    };
    let default_loop = match source {
        Some((set, id)) => set.clip(id).looping,
        None if matches!(kind, "gait" | "idle" | "hover" | "wobble" | "pose" | "breathe" | "mechanism" | "undulate" | "flap" | "glide") => LoopMode::Loop,
        None => LoopMode::Once,
    };
    let looping = match o.str("loop")? {
        None => default_loop,
        Some("loop") => LoopMode::Loop,
        Some("once") => LoopMode::Once,
        Some("ping_pong") => LoopMode::PingPong,
        Some(other) => return Err(err("loop", AnimErrorCode::UnknownName, format!("unknown loop mode '{other}'"))),
    };
    // When `duration` is omitted on a `gait` with `froude`, compute the period from Alexander &
    // Jayes dynamic similarity before bounding keys and work.
    let mut parsed_body: Option<Body> = None;
    let duration = match (o.get("duration"), source) {
        (Some(d), _) => num(d, &o.at("duration"), 0.05, 60.0)?,
        (None, Some((set, id))) => set.clip(id).duration.max(0.05),
        (None, None) if kind == "pose" => 1.0,
        (None, None) if kind == "gait" && spec.get("froude").is_some() => {
            let fp = o.at("froude");
            let fr = num(o.get("froude").expect("checked"), &fp, 0.01, 20.0)?;
            let body = parse_body(&mut o, skel, looping == LoopMode::Loop, enhanced_hint)?;
            let hip_h = match o.get("hip_height") {
                Some(v) => num(v, &o.at("hip_height"), 0.01, 100.0)?,
                None => body.hip_height(skel),
            };
            let pat = match o.str("pattern")? {
                Some(pn) => Some(crate::gait_patterns::pattern(pn).ok_or_else(|| err(&o.at("pattern"), AnimErrorCode::UnknownName, format!("unknown gait pattern '{pn}' ({})", crate::gait_patterns::pattern_names())))?),
                None => None,
            };
            let walk = pat.map_or(fr < 0.5, |p| p.walk);
            let cycle = crate::gait_patterns::froude_cycle(fr, hip_h, walk);
            let stride = match o.get("stride") {
                Some(v) => num(v, &o.at("stride"), 0.0, 50.0)?,
                None => cycle.stride,
            };
            let dur = if stride > 0.0 { stride / cycle.speed.max(1e-6) } else { cycle.period };
            parsed_body = Some(body);
            dur.clamp(0.05, 60.0)
        }
        (None, None) if kind == "flap" && spec.get("mass_kg").is_some() => flap::pennycuick_auto_duration(&mut o, skel)?,
        (None, None) => return Err(err("duration", AnimErrorCode::MissingField, "missing \"duration\"")),
    };
    // At least 48 keys per clip, so fast cycles (a 0.5 s sprint) stay smooth and planted; a
    // mechanism with no `rate` whose wheels travel keys its fastest wheel at least KEYS_A_TURN
    // times a turn (a roll keyed under that slips between its keys as it is played, and
    // `rolling` reads it), up to what MAX_RATE, a track's keys and the clip's work allow, and
    // says so where one of them holds it under (`mechanism_intervals`).
    let mut notes = Vec::new();
    let given = o.get("rate").is_some();
    let default_rate = (48.0 / duration).clamp(30.0, DEFAULT_RATE_MOST);
    let rate = o.num("rate", default_rate, 4.0, MAX_RATE)?;
    let mut n = (specula_core::dmath::round(duration * rate) as usize).max(2);
    if kind == "mechanism" && !given {
        if let Some(turns) = mechanism::turns_most(spec, looping == LoopMode::Loop) {
            let (keyed, held) = mechanism_intervals(turns, duration, skel.len(), n);
            n = keyed;
            if !held.is_empty() {
                notes.push(held_note(&held, n, turns, duration, skel.len()));
            }
        }
    }
    // A track holds at most clip::MAX_KEYS keys: refused here, by the spec's own names, before
    // anything is generated.
    if n + 1 > crate::clip::MAX_KEYS {
        let at = if given { "rate" } else { "duration" };
        return Err(err(at, AnimErrorCode::Limit, format!("{} keys a track at {rate} keys a second over {duration} s; at most {}: a lower \"rate\" or a shorter \"duration\"", n + 1, crate::clip::MAX_KEYS)).with_numbers((n + 1) as f64, crate::clip::MAX_KEYS as f64));
    }
    // Generation work is bounded before any of it is done (it runs on whatever thread loads the
    // set, the engine's included).
    let work = (n as u64 + 1) * skel.len() as u64;
    if work > MAX_CLIP_WORK {
        return Err(err("duration", AnimErrorCode::Limit, format!("generating this clip takes {} frames × {} bones = {work}; at most {MAX_CLIP_WORK}: shorten it or lower its \"rate\"", n + 1, skel.len())).with_numbers(work as f64, MAX_CLIP_WORK as f64));
    }
    if let Some(set) = set {
        if set.generated + work > MAX_SET_WORK {
            return Err(err("", AnimErrorCode::Limit, format!("the anim set's generated clips would take {} frames × bones in all with this one; at most {MAX_SET_WORK}: fewer, shorter or sparser generated clips", set.generated + work)).with_numbers((set.generated + work) as f64, MAX_SET_WORK as f64));
        }
    }
    let times: Vec<f32> = (0..=n).map(|k| if k == n { duration } else { duration * k as f32 / n as f32 }).collect();
    let body = match parsed_body {
        Some(b) => b,
        None => parse_body(&mut o, skel, looping == LoopMode::Loop, enhanced_hint)?,
    };
    let mut out = match kind {
        "gait" | "idle" => gait(&mut o, skel, &body, &times, duration, kind == "idle", looping)?,
        "hover" => hover(&mut o, skel, &body, &times, duration)?,
        "swing" => swing(&mut o, skel, &body, &times, duration)?,
        "leap" => leap(&mut o, skel, &body, &times, duration)?,
        "collapse" => collapse(&mut o, skel, &body, &times, duration)?,
        "keys" | "pose" => keyed(&mut o, skel, &body, &times, duration, kind == "pose", looping)?,
        "recoil" => recoil(&mut o, skel, &body, &times, duration)?,
        "breathe" => breathe(&mut o, skel, &body, &times, duration)?,
        "mechanism" => mechanism(&mut o, skel, &body, &times, duration, looping == LoopMode::Loop)?,
        "undulate" => undulate(&mut o, skel, &body, &times, duration, looping == LoopMode::Loop)?,
        "flap" => flap(&mut o, skel, &body, &times, duration, looping == LoopMode::Loop)?,
        "glide" => glide(&mut o, skel, &body, &times, duration, looping == LoopMode::Loop)?,
        "expression" => expression(&mut o, skel, &body, &times, duration, looping)?,
        "chain" => {
            let (set, id) = source.expect("chain has a source");
            chain(&mut o, set, id, &times, duration, looping)?
        }
        "wobble" => {
            let frames = times
                .iter()
                .map(|&t| {
                    let mut f = Frame::new(skel.len(), body.legs.len());
                    apply_wobbles(&mut f, &body, t / duration);
                    f
                })
                .collect();
            Out { looping: LoopMode::Loop, distance: 0.0, events: Vec::new(), curves: Vec::new(), frames, gait: None, off_ground: false }
        }
        other => return Err(err("kind", AnimErrorCode::UnknownName, format!("unknown generator kind '{other}' ({})", KINDS.join(", ")))),
    };
    out.looping = looping;
    if let Some(items) = o.arr("events")? {
        for (i, ev) in items.iter().enumerate() {
            let p = format!("events[{i}]");
            let mut eo = Obj::new(ev, &p, "an event")?;
            let e = Event { name: eo.req_str("name")?.to_string(), time: eo.req_num("time", 0.0, duration)?, data: eo.str("data")?.unwrap_or("").to_string() };
            eo.finish("name, time, data")?;
            out.events.push(e);
        }
    }
    o.finish("name, kind, duration, rate, loop, events, body, foot_posture, pelvis, spine, head, legs, arms, wobble and the kind's parameters")?;
    if looping == LoopMode::Loop {
        // A seamless loop: the last key repeats the first exactly.
        let first = out.frames[0].clone();
        *out.frames.last_mut().unwrap() = first;
    }
    let mut clip = Clip {
        name,
        duration,
        looping,
        distance: out.distance,
        tracks: bake(skel, &times, &out.frames, kind == "mechanism"),
        curves: out.curves,
        events: out.events,
        notes,
        gait: out.gait,
        off_ground: out.off_ground,
    };
    clip.sort_events();
    clip.validate()?;
    Ok((clip, work))
}

/// Turns per-key deltas into cubic tracks, skipping channels that never leave rest.
///
/// `rounded_once`: the frames' rotations are each an exact rotation rounded to f32 once (the
/// `mechanism` generator's; EXEMPLARIA.md, "The rolling check's limit", build item 2). Such a key
/// that is unit by the parser's own rule (`|l² − 1| ≤ 10⁻⁶`, `l²` summed x, y, z, w in f32, as
/// `clip.rs` reads a stored quaternion) keeps its bits: it is not normalised again, and only
/// `qalign`'s sign flip, which is exact, applies. Every other generator's keys are normalised as
/// before, bit for bit.
fn bake(skel: &Skeleton, times: &[f32], frames: &[Frame], rounded_once: bool) -> Vec<Track> {
    let mut tracks = Vec::new();
    for b in 0..skel.len() {
        let moved = frames.iter().any(|f| f.d[b].t.iter().any(|v| v.abs() > 1e-6));
        let turned = frames.iter().any(|f| (1.0 - f.d[b].r[3].abs()) > 1e-9 || f.d[b].r[..3].iter().any(|v| v.abs() > 1e-6));
        let scaled = frames.iter().any(|f| f.d[b].s.iter().any(|v| (v - 1.0).abs() > 1e-6));
        let keys = |values: Vec<[f32; 4]>| Keys { interp: Interp::Cubic, times: times.to_vec(), values };
        if moved {
            tracks.push(Track { bone: skel.names[b].clone(), channel: Channel::Translation, keys: keys(frames.iter().map(|f| [f.d[b].t[0], f.d[b].t[1], f.d[b].t[2], 0.0]).collect()) });
        }
        if turned {
            // Keep consecutive keys in one hemisphere so cubic tangents follow the short way.
            let mut prev = QID;
            let values = frames
                .iter()
                .map(|f| {
                    let r = f.d[b].r;
                    let l2 = r[0] * r[0] + r[1] * r[1] + r[2] * r[2] + r[3] * r[3];
                    let q = math::qalign(prev, if rounded_once && (l2 - 1.0).abs() <= 1e-6 { r } else { qnorm(r) });
                    prev = q;
                    q
                })
                .collect();
            tracks.push(Track { bone: skel.names[b].clone(), channel: Channel::Rotation, keys: keys(values) });
        }
        if scaled {
            tracks.push(Track { bone: skel.names[b].clone(), channel: Channel::Scale, keys: keys(frames.iter().map(|f| [f.d[b].s[0], f.d[b].s[1], f.d[b].s[2], 0.0]).collect()) });
        }
    }
    tracks
}

/// The most the pelvis may be lowered: 60% of its height above the planted ankles/ground.
fn max_crouch(skel: &Skeleton, body: &Body) -> f32 {
    let ground = if body.enhanced {
        body.legs.iter().map(|l| skel.heads[l.contact_bone][1].min(skel.tails[l.contact_bone][1])).fold(f32::MAX, f32::min)
    } else {
        body.legs.iter().map(|l| l.plant[1]).fold(f32::MAX, f32::min)
    };
    body.pelvis.map_or(0.0, |p| 0.6 * (skel.heads[p][1] - ground).max(0.0))
}

/// Solves every key; with `auto_crouch`, lowers the pelvis until no leg needs to stretch past
/// [`MAX_REACH`] over the whole clip. When that can't work (the crouch would pass
/// [`max_crouch`], or lowering stops helping), fails with `OutOfRange` at `path`, giving the
/// reach the motion needs against the reach the legs have.
fn solve_all(skel: &Skeleton, body: &Body, make: &dyn Fn(f32, f32) -> Frame, times: &[f32], auto_crouch: bool, path: &str) -> Result<(Vec<Frame>, f32), AnimError> {
    solve_all_with_reach(skel, body, make, times, auto_crouch, MAX_REACH, path)
}

/// Parameterized [`solve_all`] accepting a custom `max_reach` fraction (e.g. [`IDLE_MAX_REACH`]
/// for standing `idle`, [`MAX_REACH`] for locomotion gaits).
fn solve_all_with_reach(
    skel: &Skeleton,
    body: &Body,
    make: &dyn Fn(f32, f32) -> Frame,
    times: &[f32],
    auto_crouch: bool,
    max_reach: f32,
    path: &str,
) -> Result<(Vec<Frame>, f32), AnimError> {
    let mut crouch = 0.0f32;
    let total: f32 = body.legs.iter().map(|l| l.reach_len).fold(0.0, f32::max);
    let limit = max_crouch(skel, body);
    let mut prev = f32::MAX;
    for _ in 0..16 {
        let mut frames: Vec<Frame> = times.iter().map(|&t| make(t, crouch)).collect();
        let worst = frames.iter_mut().map(|f| solve(skel, body, f)).fold(0.0f32, f32::max);
        if !auto_crouch || body.pelvis.is_none() || worst <= max_reach + 1e-4 {
            return Ok((frames, crouch));
        }
        // Avoid overshooting the pelvis drop when barely above `max_reach` (critical for standing
        // `idle` at `IDLE_MAX_REACH = 0.994` where 2 mm of extra drop adds ~4° of knee bend).
        let excess = worst - max_reach;
        let next = if excess < 0.02 {
            crouch + excess * total * 1.02 + 2e-4
        } else {
            crouch + excess * total * 1.15 + 1e-3
        };
        if next > limit || worst >= prev - 1e-5 {
            return Err(err(
                path,
                AnimErrorCode::OutOfRange,
                format!(
                    "the legs would need to reach {:.2} m but are {:.2} m long, even with the hips lowered {:.2} m: shorten the stride (or raise the duty / lower the lift)",
                    worst * total,
                    total,
                    crouch
                ),
            )
            .with_numbers((worst * total) as f64, (max_reach * total) as f64));
        }
        prev = worst;
        crouch = next;
    }
    Err(err(path, AnimErrorCode::OutOfRange, "the legs can't reach the foot targets").with_numbers(prev as f64 * total as f64, (max_reach * total) as f64))
}

fn footstep_events(body: &Body, skel: &Skeleton, phases: &[f32], duration: f32, name: &str, phase_offset: f32) -> Vec<Event> {
    body.legs
        .iter()
        .enumerate()
        .map(|(i, l)| Event { name: name.to_string(), time: frac(phases[i] + phase_offset) * duration, data: skel.names[l.contact_bone].clone() })
        .collect()
}

/// A target pose for some bones: Euler rotation, translation offset and uniform scale.
#[derive(Clone, Debug)]
struct PoseKey {
    bone: usize,
    rot: V3,
    mov: V3,
    scale: f32,
}

fn parse_pose(o: &mut Obj, k: &str, skel: &Skeleton) -> Result<Vec<PoseKey>, AnimError> {
    let p = o.at(k);
    let Some(v) = o.get(k) else { return Ok(Vec::new()) };
    let pairs = v.as_object().ok_or_else(|| err(&p, AnimErrorCode::WrongType, "expected {\"bone\": {\"rot\": [x, y, z], \"move\": [x, y, z], \"scale\": s}}"))?;
    let mut out: Vec<PoseKey> = Vec::new();
    for (name, spec) in pairs {
        let bp = format!("{p}.{name}");
        let bone = bone_of(skel, name, &bp)?;
        if out.iter().any(|q| q.bone == bone) {
            return Err(err(&bp, AnimErrorCode::Duplicate, "bone listed twice"));
        }
        let mut bo = Obj::new(spec, &bp, "a bone pose")?;
        let key = PoseKey { bone, rot: bo.vec("rot", [0.0; 3], -720.0, 720.0)?, mov: bo.vec("move", [0.0; 3], -100.0, 100.0)?, scale: bo.num("scale", 1.0, 0.0, 10.0)? };
        bo.finish("rot, move, scale")?;
        out.push(key);
    }
    Ok(out)
}

/// Applies `Σ w_k · pose_k` (Euler and offsets blended linearly, scales too).
fn apply_poses(f: &mut Frame, poses: &[(&[PoseKey], f32)]) {
    let mut acc: Vec<(usize, V3, V3, f32)> = Vec::new();
    for (pose, w) in poses {
        for k in pose.iter() {
            let i = match acc.iter().position(|a| a.0 == k.bone) {
                Some(i) => i,
                None => {
                    acc.push((k.bone, [0.0; 3], [0.0; 3], 0.0));
                    acc.len() - 1
                }
            };
            acc[i].1 = math3::add(acc[i].1, math3::scale(k.rot, *w));
            acc[i].2 = math3::add(acc[i].2, math3::scale(k.mov, *w));
            acc[i].3 += (k.scale - 1.0) * w;
        }
    }
    for (b, rot, mov, sc) in acc {
        f.mov(b, mov);
        f.rot(b, qeuler(rot));
        if sc != 0.0 {
            f.scale(b, [1.0 + sc; 3]);
        }
    }
}

fn planted(f: &mut Frame, body: &Body) {
    for (i, l) in body.legs.iter().enumerate() {
        f.feet[i] = Some((l.plant, 0.0));
    }
}

/// Reads a `[x, y, z]` from JSON (helper for tests and tools).
pub fn vec3(v: &Json, path: &str) -> Result<V3, AnimError> {
    vecn(v, path, -1e6, 1e6)
}
