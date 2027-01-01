//! The animation tools (`anim_*`, stage A3): read a model's anim set, write clips and graphs
//! into the world as anim assets (journaled, claimable, undoable), inspect an entity's play,
//! check motion against the game's `style.toml` rules, and render filmstrips and contact sheets
//! with the checks attached. See [`crate::anim`] for how assets and graph plays work.

use super::*;
use crate::anim::{self as eanim, ASSET_PROP, ASSET_TAG};
use crate::world::{EntityKey, Op, OpResult, Shape, SpawnSpec, UpdateSpec};
use specula_anim::checks::{self, MotionRules, Report};
use specula_anim::graph::{AnimGraph, ParamKind, Value};
use specula_anim::play::{self as aplay, Entry, GraphPlay, GraphPlayer, Graphed, LayerPlay, Scratch, Surroundings, Timing};
use specula_anim::{blend, film, AnimSet, Clip, LoopMode, Pose};
use specula_core::math::{Mat4, Vec3};
use specula_protocol::ToolDef;
use std::sync::Arc;

mod anim_steps;

/// Rows one filmstrip may have.
pub const MAX_ROWS: usize = 12;
/// Frames per filmstrip row.
pub const MAX_FRAMES: u32 = 16;
/// Largest filmstrip sheet side in pixels (tiles shrink to fit; the sight tools' cap).
pub const MAX_SHEET_PX: u32 = 2048;
/// Most tiles one filmstrip renders (rows × frames).
pub const MAX_RENDERS: usize = 128;
/// Below this mean luma (0..1) a tile's subject is reported as too dark to judge.
pub const DARK_LUMA: f32 = 0.1;
/// Largest clip or graph JSON `anim_get` returns whole (bigger ones are summarised).
pub const MAX_JSON_BYTES: usize = 24 * 1024;
/// Longest window `anim_state` and entity filmstrips look at (seconds).
pub const MAX_WINDOW_S: f64 = 30.0;
/// Checks a report lists by default (failures first; the rest counted).
const DEFAULT_MAX_CHECKS: usize = 40;

/// What `anim_set` writes.
pub enum SetWhat {
    Clip(Json),
    Graph(Json),
    /// A JSON merge patch (RFC 7386) on the graph as it is now.
    Patch(Json),
    Delete,
}

/// A graph state to check or film, held with parameters (`None`: the graph's defaults, plus any
/// enum parameter with a value named like the state set to it).
pub struct StateSubject {
    pub state: String,
    pub params: Option<Json>,
}

/// A transition caused by changing parameters `from` → `to` after `settle_s` seconds.
pub struct TransitionSubject {
    pub from: Json,
    pub to: Json,
    pub settle_s: f32,
}

/// One filmstrip row.
pub enum Row {
    Clip(String),
    State(StateSubject),
    Transition(TransitionSubject),
}

/// Pending `parent_socket` write parsed by `anim_interact` (target resolved on the engine thread).
pub enum SocketSpec {
    Clear,
    Set {
        target: EntityKey,
        landmark: String,
        offset_pos: [f32; 3],
        offset_rot_deg: [f32; 3],
    },
}

/// Pending interaction contract parsed by `anim_interact` (target resolved on the engine thread).
pub enum ContractSpec {
    Gaze {
        target: EntityKey,
        target_landmark: String,
        weight: f32,
        head_share: f32,
        max_head_deg: f32,
        eye_vergence: bool,
    },
    Grip {
        hand: specula_anim::interact::HandSide,
        target: EntityKey,
        target_landmark: String,
        grip_kind: specula_anim::interact::GripKind,
        grip_radius_m: f32,
        grip_shape: Option<specula_anim::interact::GripShape>,
        thumb_oppose: bool,
        pole_hint: Option<[f32; 3]>,
    },
    Mount {
        mount: EntityKey,
        seat_landmark: String,
        stirrup_l: Option<String>,
        stirrup_r: Option<String>,
        rein_l: Option<String>,
        rein_r: Option<String>,
        bounce_damping: f32,
    },
}

pub enum AnimCall {
    Get { source: String, seed: Option<u64>, clip: Option<String>, graph: Option<String> },
    Set { source: String, seed: Option<u64>, name: String, what: SetWhat, expect_version: Option<u64> },
    State { key: EntityKey, time_s: Option<f64>, window_s: f64 },
    Expression { key: EntityKey, clear: bool, set: Option<specula_anim::facial::FacialParams>, blend_s: f32 },
    Interact { key: EntityKey, parent_socket: Option<SocketSpec>, contract: Option<ContractSpec>, replace: bool, expect_version: Option<u64> },
    InteractClear { key: EntityKey, kind: Option<String>, hand: Option<specula_anim::interact::HandSide>, clear_socket: bool, expect_version: Option<u64> },
    Check { source: Option<String>, seed: Option<u64>, key: Option<EntityKey>, graph: String, clips: Option<Vec<String>>, states: Option<Vec<StateSubject>>, transitions: Vec<TransitionSubject>, scale: Option<f32>, max_checks: usize, interactions: bool, sample_hz: f32, duration_s: f32 },
    Filmstrip { source: Option<String>, seed: Option<u64>, key: Option<EntityKey>, graph: String, rows: Vec<Row>, frames: u32, tile: u32, window_s: f32, scale: Option<f32>, checks: bool },
}

/// The schedule class of an anim call (filmstrips render).
pub fn call_class(call: &AnimCall) -> schedule::Class {
    match call {
        AnimCall::Filmstrip { .. } => schedule::Class::Render,
        AnimCall::Set { .. } | AnimCall::Interact { .. } | AnimCall::InteractClear { .. } => schedule::Class::Edit,
        AnimCall::Check { .. } => schedule::Class::Big,
        AnimCall::Get { .. } | AnimCall::State { .. } | AnimCall::Expression { .. } => schedule::Class::Read,
    }
}

// ---------------------------------------------------------------------------------------------
// Parsing

fn source_arg(args: &Json, required: bool) -> Result<Option<String>, String> {
    match tools::string_arg(args, "recipe")? {
        Some(r) if !r.is_empty() && r.len() <= 256 && !r.contains("..") => Ok(Some(r.to_string())),
        Some(_) => Err("'recipe' must be a recipe (or .glb/.gltf) path under the assets root, like \"recipes/shambler.json\"".into()),
        None if required => Err("'recipe' is required: the model the animation is for, like \"recipes/shambler.json\"".into()),
        None => Ok(None),
    }
}

fn seed_arg(args: &Json) -> Result<Option<u64>, String> {
    tools::int_arg(args, "seed", 0, crate::world::MAX_MODEL_SEED)
}

fn name_arg(args: &Json, key: &str) -> Result<Option<String>, String> {
    match tools::string_arg(args, key)? {
        Some(n) if n.len() <= specula_anim::graph::MAX_NAME && n.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_') && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') => Ok(Some(n.to_string())),
        Some(n) => Err(format!("'{key}' must be an identifier (letters, digits, _; at most {} characters): '{n}'", specula_anim::graph::MAX_NAME)),
        None => Ok(None),
    }
}

fn entity_arg(args: &Json, tool: &str) -> Result<Option<EntityKey>, String> {
    let present = ["id", "path", "entity"].iter().any(|k| args.get(k).is_some_and(|v| !v.is_null()));
    if !present {
        return Ok(None);
    }
    if let Some(v) = args.get("entity").filter(|v| !v.is_null()) {
        return tools::key_value(v, "entity").map(Some);
    }
    tools::entity_key(args, tool).map(Some)
}

fn object_arg(args: &Json, key: &str) -> Result<Option<Json>, String> {
    match args.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(v @ Json::Obj(_)) => Ok(Some(v.clone())),
        Some(_) => Err(format!("'{key}' must be an object")),
    }
}

fn state_subject(v: &Json, path: &str) -> Result<StateSubject, String> {
    match v {
        Json::Str(s) => Ok(StateSubject { state: s.clone(), params: None }),
        Json::Obj(_) => {
            let state = v.get("state").and_then(Json::as_str).ok_or_else(|| format!("'{path}.state' (a state name) is required"))?;
            for (k, _) in v.as_object().into_iter().flatten() {
                if !matches!(k.as_str(), "state" | "params") {
                    return Err(format!("'{path}.{k}' is not a state field (state, params)"));
                }
            }
            Ok(StateSubject { state: state.to_string(), params: object_arg(v, "params")? })
        }
        _ => Err(format!("'{path}' is a state name or {{state, params}}")),
    }
}

fn transition_subject(v: &Json, path: &str) -> Result<TransitionSubject, String> {
    for (k, _) in v.as_object().ok_or_else(|| format!("'{path}' is {{from: params, to: params, settle_s?}}"))? {
        if !matches!(k.as_str(), "from" | "to" | "settle_s") {
            return Err(format!("'{path}.{k}' is not a transition field (from, to, settle_s)"));
        }
    }
    let from = object_arg(v, "from")?.ok_or_else(|| format!("'{path}.from' (the parameters before) is required"))?;
    let to = object_arg(v, "to")?.ok_or_else(|| format!("'{path}.to' (the parameters after) is required"))?;
    let settle_s = match v.get("settle_s") {
        None | Some(Json::Null) => 1.37,
        Some(s) => s.as_f64().filter(|x| (0.0..=30.0).contains(x)).ok_or_else(|| format!("'{path}.settle_s' must be 0..30 seconds"))? as f32,
    };
    Ok(TransitionSubject { from, to, settle_s })
}

fn list<'a>(args: &'a Json, key: &str, max: usize) -> Result<Option<&'a [Json]>, String> {
    match args.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(Json::Arr(items)) if items.len() <= max => Ok(Some(items)),
        Some(Json::Arr(items)) => Err(format!("'{key}' has {} items; at most {max}", items.len())),
        Some(_) => Err(format!("'{key}' must be a list")),
    }
}

/// The anim call `name` names, if it is one of these tools.
pub fn parse(name: &str, args: &Json) -> Option<Result<AnimCall, String>> {
    let r = match name {
        "anim_get" => (|| {
            tools::check_keys(args, name, &[&["recipe", "seed", "clip", "graph"]])?;
            Ok(AnimCall::Get { source: source_arg(args, true)?.expect("required"), seed: seed_arg(args)?, clip: name_arg(args, "clip")?, graph: name_arg(args, "graph")? })
        })(),
        "anim_set" => (|| {
            tools::check_keys(args, name, &[&["recipe", "seed", "name", "clip", "graph", "patch", "delete", "expect_version"]])?;
            let source = source_arg(args, true)?.expect("required");
            let seed = seed_arg(args)?;
            let n = name_arg(args, "name")?.ok_or("'name' is required: the clip's or graph's name")?;
            let given: Vec<&str> = ["clip", "graph", "patch", "delete"].into_iter().filter(|k| args.get(k).is_some_and(|v| !v.is_null() && *v != Json::Bool(false))).collect();
            if given.len() != 1 {
                return Err("give exactly one of 'clip' (a keyed clip or generator spec), 'graph', 'patch' (merge patch on a graph) or 'delete': true".into());
            }
            let what = match given[0] {
                "clip" => SetWhat::Clip(object_arg(args, "clip")?.expect("given")),
                "graph" => SetWhat::Graph(object_arg(args, "graph")?.expect("given")),
                "patch" => SetWhat::Patch(object_arg(args, "patch")?.expect("given")),
                _ => match tools::bool_arg(args, "delete")? {
                    Some(true) => SetWhat::Delete,
                    _ => return Err("'delete' must be true".into()),
                },
            };
            let expect_version = tools::int_arg(args, "expect_version", 1, u64::MAX >> 11)?;
            Ok(AnimCall::Set { source, seed, name: n, what, expect_version })
        })(),
        "anim_state" => (|| {
            tools::check_keys(args, name, &[&["id", "path", "entity", "time_s", "window_s"]])?;
            let key = entity_arg(args, name)?.ok_or("anim_state needs the entity: 'id', 'path' or 'entity'")?;
            let time_s = args.get("time_s").filter(|v| !v.is_null()).map(|v| v.as_f64().filter(|t| t.is_finite() && t.abs() <= 1e9).ok_or("'time_s' must be world seconds")).transpose()?;
            let window_s = args.get("window_s").filter(|v| !v.is_null()).map(|v| v.as_f64().filter(|t| (0.0..=MAX_WINDOW_S).contains(t)).ok_or(format!("'window_s' must be 0..{MAX_WINDOW_S} seconds"))).transpose()?.unwrap_or(2.0);
            Ok(AnimCall::State { key, time_s, window_s })
        })(),
        "anim_expression" => (|| {
            const EXPR_KEYS: &[&str] = &[
                "preset", "blend", "au_overrides", "intensity", "veracity", "concealed_emotion",
                "tell_intensity", "temperament", "expressiveness", "asymmetry", "gaze", "jaw_deg",
                "seed", "speaker_id", "micro_life",
            ];
            tools::check_keys(args, name, &[&["id", "path", "entity", "clear", "blend_s"], EXPR_KEYS])?;
            let key = entity_arg(args, name)?.ok_or("anim_expression needs the entity: 'id', 'path' or 'entity'")?;
            let clear = tools::bool_arg(args, "clear")?.unwrap_or(false);
            let blend_s = tools::num_in(args, "blend_s", 0.0..=5.0)?.unwrap_or(0.35);
            let has_expr_fields = EXPR_KEYS.iter().any(|k| args.get(k).is_some_and(|v| !v.is_null()));
            if clear && has_expr_fields {
                return Err("give either 'clear': true or expression parameters, not both".into());
            }
            let set = if has_expr_fields {
                let mut pairs = Vec::new();
                for &k in EXPR_KEYS {
                    if let Some(v) = args.get(k).filter(|v| !v.is_null()) {
                        pairs.push((k, v.clone()));
                    }
                }
                let parsed = specula_anim::facial::FacialParams::from_json(&Json::obj(pairs), "anim_expression")
                    .map_err(|e| e.to_string())?;
                Some(parsed)
            } else {
                None
            };
            Ok(AnimCall::Expression { key, clear, set, blend_s })
        })(),
        "anim_interact" => (|| {
            tools::check_keys(
                args,
                name,
                &[&[
                    "id", "path", "entity", "parent_socket", "kind", "target_entity", "target_landmark",
                    "weight", "head_share", "max_head_deg", "eye_vergence", "hand", "grip_kind",
                    "grip_radius_m", "grip_shape", "thumb_oppose", "pole_hint", "mount_entity", "seat_landmark",
                    "stirrup_l", "stirrup_r", "rein_l", "rein_r", "bounce_damping", "replace",
                    "expect_version",
                ]],
            )?;
            let key = entity_arg(args, name)?.ok_or("anim_interact needs the entity: 'id', 'path' or 'entity'")?;
            let replace = tools::bool_arg(args, "replace")?.unwrap_or(true);
            let expect_version = tools::int_arg(args, "expect_version", 1, u64::MAX >> 11)?;

            let parent_socket = match args.get("parent_socket") {
                None => None,
                Some(Json::Null) | Some(Json::Bool(false)) => Some(SocketSpec::Clear),
                Some(v @ Json::Obj(pairs)) => {
                    for (k, _) in pairs {
                        if !matches!(k.as_str(), "target_entity" | "landmark" | "offset_pos" | "offset_rot_deg") {
                            return Err(format!("'parent_socket.{k}' is not a valid field (target_entity, landmark, offset_pos, offset_rot_deg)"));
                        }
                    }
                    let target_v = v.get("target_entity").filter(|x| !x.is_null()).ok_or("'parent_socket.target_entity' is required")?;
                    let target = tools::key_value(target_v, "parent_socket.target_entity")?;
                    let landmark = v.get("landmark").and_then(Json::as_str).ok_or("'parent_socket.landmark' must be a string")?.to_owned();
                    if !specula_anim::interact::is_valid_landmark_name(&landmark) {
                        return Err(format!("'parent_socket.landmark' must be a valid landmark name (1..={} chars)", specula_anim::interact::MAX_LANDMARK_NAME));
                    }
                    let offset_pos = tools::vec3_arg(v, "offset_pos")?.map_or([0.0; 3], |p| [p.x, p.y, p.z]);
                    let offset_rot_deg = tools::vec3_arg(v, "offset_rot_deg")?.map_or([0.0; 3], |r| [r.x, r.y, r.z]);
                    Some(SocketSpec::Set { target, landmark, offset_pos, offset_rot_deg })
                }
                Some(_) => return Err("'parent_socket' must be {target_entity, landmark, offset_pos?, offset_rot_deg?} or false/null".into()),
            };

            let contract = match tools::string_arg(args, "kind")? {
                None => None,
                Some("gaze") => {
                    let target_v = args.get("target_entity").filter(|x| !x.is_null()).ok_or("'target_entity' is required for kind 'gaze'")?;
                    let target = tools::key_value(target_v, "target_entity")?;
                    let target_landmark = tools::string_arg(args, "target_landmark")?.unwrap_or("head.eyes_mid").to_owned();
                    if !specula_anim::interact::is_valid_landmark_name(&target_landmark) {
                        return Err("'target_landmark' is not a valid landmark name".into());
                    }
                    Some(ContractSpec::Gaze {
                        target,
                        target_landmark,
                        weight: tools::num_in(args, "weight", 0.0..=1.0)?.unwrap_or(1.0),
                        head_share: tools::num_in(args, "head_share", 0.0..=1.0)?.unwrap_or(0.65),
                        max_head_deg: tools::num_in(args, "max_head_deg", 0.0..=90.0)?.unwrap_or(65.0),
                        eye_vergence: tools::bool_arg(args, "eye_vergence")?.unwrap_or(true),
                    })
                }
                Some("grip") => {
                    let hand_s = tools::string_arg(args, "hand")?.ok_or("'hand' ('left' or 'right') is required for kind 'grip'")?;
                    let hand = specula_anim::interact::HandSide::parse(hand_s).ok_or("'hand' must be 'left' or 'right'")?;
                    let target_v = args.get("target_entity").filter(|x| !x.is_null()).ok_or("'target_entity' is required for kind 'grip'")?;
                    let target = tools::key_value(target_v, "target_entity")?;
                    let target_landmark = tools::string_arg(args, "target_landmark")?.ok_or("'target_landmark' is required for kind 'grip'")?.to_owned();
                    if !specula_anim::interact::is_valid_landmark_name(&target_landmark) {
                        return Err("'target_landmark' is not a valid landmark name".into());
                    }
                    let grip_kind = match tools::string_arg(args, "grip_kind")? {
                        None => specula_anim::interact::GripKind::Power,
                        Some(s) => specula_anim::interact::GripKind::parse(s).ok_or("'grip_kind' must be power, pinch, rein or flat")?,
                    };
                    let default_thumb = grip_kind != specula_anim::interact::GripKind::Flat;
                    let (grip_radius_m, grip_shape) = specula_anim::interact::GripShape::from_grip_fields(args)?;
                    let pole_hint = tools::vec3_arg(args, "pole_hint")?.map(|v| [v.x, v.y, v.z]);
                    if let Some(p) = pole_hint {
                        if (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt() < 1e-5 {
                            return Err("'pole_hint' must be non-zero".into());
                        }
                    }
                    Some(ContractSpec::Grip {
                        hand,
                        target,
                        target_landmark,
                        grip_kind,
                        grip_radius_m,
                        grip_shape,
                        thumb_oppose: tools::bool_arg(args, "thumb_oppose")?.unwrap_or(default_thumb),
                        pole_hint,
                    })
                }
                Some("mount") => {
                    let mount_v = args.get("mount_entity").or_else(|| args.get("target_entity")).filter(|x| !x.is_null()).ok_or("'mount_entity' is required for kind 'mount'")?;
                    let mount = tools::key_value(mount_v, "mount_entity")?;
                    let seat_landmark = tools::string_arg(args, "seat_landmark")?.unwrap_or("saddle.seat").to_owned();
                    let lm_opt = |k: &str| -> Result<Option<String>, String> {
                        match tools::string_arg(args, k)? {
                            None => Ok(None),
                            Some(s) if specula_anim::interact::is_valid_landmark_name(s) => Ok(Some(s.to_owned())),
                            Some(_) => Err(format!("'{k}' is not a valid landmark name")),
                        }
                    };
                    if !specula_anim::interact::is_valid_landmark_name(&seat_landmark) {
                        return Err("'seat_landmark' is not a valid landmark name".into());
                    }
                    Some(ContractSpec::Mount {
                        mount,
                        seat_landmark,
                        stirrup_l: lm_opt("stirrup_l")?,
                        stirrup_r: lm_opt("stirrup_r")?,
                        rein_l: lm_opt("rein_l")?,
                        rein_r: lm_opt("rein_r")?,
                        bounce_damping: tools::num_in(args, "bounce_damping", 0.0..=1.0)?.unwrap_or(0.35),
                    })
                }
                Some(other) => return Err(format!("'kind' must be 'gaze', 'grip' or 'mount' (got '{other}')")),
            };

            if parent_socket.is_none() && contract.is_none() {
                return Err("anim_interact requires 'kind' (gaze, grip or mount) and/or 'parent_socket'".into());
            }
            Ok(AnimCall::Interact { key, parent_socket, contract, replace, expect_version })
        })(),
        "anim_interact_clear" => (|| {
            tools::check_keys(args, name, &[&["id", "path", "entity", "kind", "hand", "parent_socket", "expect_version"]])?;
            let key = entity_arg(args, name)?.ok_or("anim_interact_clear needs the entity: 'id', 'path' or 'entity'")?;
            let kind = match tools::string_arg(args, "kind")? {
                None => None,
                Some(k @ ("gaze" | "grip" | "mount")) => Some(k.to_owned()),
                Some(other) => return Err(format!("'kind' must be 'gaze', 'grip' or 'mount' (got '{other}')")),
            };
            let hand = match tools::string_arg(args, "hand")? {
                None => None,
                Some(h) => Some(specula_anim::interact::HandSide::parse(h).ok_or("'hand' must be 'left' or 'right'")?),
            };
            if hand.is_some() && kind.as_deref().is_some_and(|k| k != "grip") {
                return Err("'hand' only applies when clearing grip contracts".into());
            }
            let clear_socket = tools::bool_arg(args, "parent_socket")?.unwrap_or(kind.is_none() && hand.is_none());
            let expect_version = tools::int_arg(args, "expect_version", 1, u64::MAX >> 11)?;
            Ok(AnimCall::InteractClear { key, kind, hand, clear_socket, expect_version })
        })(),
        "anim_check" => (|| {
            tools::check_keys(args, name, &[&["recipe", "seed", "id", "path", "entity", "graph", "clips", "states", "transitions", "scale", "max_checks", "interactions", "sample_hz", "duration_s"]])?;
            let source = source_arg(args, false)?;
            let seed = seed_arg(args)?;
            let key = entity_arg(args, name)?;
            let interactions = tools::bool_arg(args, "interactions")?.unwrap_or(false);
            let sample_hz = tools::num_in(args, "sample_hz", 1.0..=240.0)?.unwrap_or(30.0);
            let duration_s = tools::num_in(args, "duration_s", 0.0..=10.0)?.unwrap_or(1.0);
            if source.is_some() == key.is_some() {
                return Err("anim_check takes 'recipe' (check the model's clips and states) or the entity ('id', 'path' or 'entity'), not both".into());
            }
            if interactions && key.is_none() {
                return Err("'interactions': true requires an entity ('id', 'path' or 'entity')".into());
            }
            if key.is_some() && seed.is_some() {
                return Err("'seed' goes with 'recipe' (an entity uses its own model's seed)".into());
            }
            let clips = list(args, "clips", 256)?.map(|l| l.iter().map(|c| c.as_str().map(str::to_string).ok_or("'clips' is a list of clip names")).collect::<Result<Vec<_>, _>>()).transpose()?;
            let states = list(args, "states", 64)?.map(|l| l.iter().enumerate().map(|(i, s)| state_subject(s, &format!("states[{i}]"))).collect::<Result<Vec<_>, _>>()).transpose()?;
            let transitions = list(args, "transitions", 32)?.map(|l| l.iter().enumerate().map(|(i, t)| transition_subject(t, &format!("transitions[{i}]"))).collect::<Result<Vec<_>, _>>()).transpose()?.unwrap_or_default();
            Ok(AnimCall::Check {
                source,
                seed,
                key,
                graph: name_arg(args, "graph")?.unwrap_or_else(|| "creature".into()),
                clips,
                states,
                transitions,
                scale: tools::num_in(args, "scale", 0.01..=100.0)?,
                max_checks: tools::int_arg(args, "max_checks", 1, 500)?.unwrap_or(DEFAULT_MAX_CHECKS as u64) as usize,
                interactions,
                sample_hz,
                duration_s,
            })
        })(),
        "anim_filmstrip" => (|| {
            tools::check_keys(args, name, &[&["recipe", "seed", "id", "path", "entity", "graph", "rows", "frames", "tile", "window_s", "scale", "checks"]])?;
            let source = source_arg(args, false)?;
            let seed = seed_arg(args)?;
            let key = entity_arg(args, name)?;
            if source.is_some() == key.is_some() {
                return Err("anim_filmstrip takes 'recipe' (rows of clips, states, transitions) or the entity ('id', 'path' or 'entity': its play over time in the world), not both".into());
            }
            if key.is_some() && seed.is_some() {
                return Err("'seed' goes with 'recipe' (an entity uses its own model's seed)".into());
            }
            let rows = match list(args, "rows", MAX_ROWS)? {
                None => Vec::new(),
                Some(items) => items
                    .iter()
                    .enumerate()
                    .map(|(i, r)| {
                        let p = format!("rows[{i}]");
                        if let Some(c) = r.get("clip") {
                            return c.as_str().map(|c| Row::Clip(c.to_string())).ok_or(format!("'{p}.clip' is a clip name"));
                        }
                        if r.get("state").is_some() {
                            return state_subject(r, &p).map(Row::State);
                        }
                        if let Some(t) = r.get("transition") {
                            return transition_subject(t, &format!("{p}.transition")).map(Row::Transition);
                        }
                        Err(format!("'{p}' is {{clip}}, {{state, params?}} or {{transition: {{from, to, settle_s?}}}}"))
                    })
                    .collect::<Result<Vec<_>, _>>()?,
            };
            if key.is_some() && !rows.is_empty() {
                return Err("an entity filmstrip films the entity's own play: leave 'rows' out (use 'recipe' for clips and states)".into());
            }
            Ok(AnimCall::Filmstrip {
                source,
                seed,
                key,
                graph: name_arg(args, "graph")?.unwrap_or_else(|| "creature".into()),
                rows,
                frames: tools::int_arg(args, "frames", 2, MAX_FRAMES as u64)?.unwrap_or(8) as u32,
                tile: tools::int_arg(args, "tile", 64, 320)?.unwrap_or(160) as u32,
                window_s: tools::num_in(args, "window_s", 0.1..=MAX_WINDOW_S as f32)?.unwrap_or(2.0),
                scale: tools::num_in(args, "scale", 0.01..=100.0)?,
                checks: tools::bool_arg(args, "checks")?.unwrap_or(true),
            })
        })(),
        _ => return None,
    };
    Some(r)
}

// ---------------------------------------------------------------------------------------------
// Tool definitions

/// Structured JSON Schema for `anim_set.properties.clip`, covering keyed clips and all 17
/// procedural motion generator kinds (`specula_anim::gen::KINDS`).
fn clip_schema() -> Json {
    let s = |d: &str| Json::obj([("type", Json::from("string")), ("description", Json::from(d))]);
    let b = |d: &str| Json::obj([("type", Json::from("boolean")), ("description", Json::from(d))]);
    let n = |d: &str| Json::obj([("type", Json::from("number")), ("description", Json::from(d))]);
    let nr = |lo: f64, hi: f64, d: &str| {
        Json::obj([("type", Json::from("number")), ("minimum", Json::from(lo)), ("maximum", Json::from(hi)), ("description", Json::from(d))])
    };
    let nmin = |lo: f64, d: &str| Json::obj([("type", Json::from("number")), ("minimum", Json::from(lo)), ("description", Json::from(d))]);
    let en = |vals: &[&str], d: &str| {
        Json::obj([("type", Json::from("string")), ("enum", Json::arr(vals.iter().map(|v| Json::from(*v)))), ("description", Json::from(d))])
    };
    let obj_of = |props: Vec<(&str, Json)>, d: &str| {
        Json::obj([("type", Json::from("object")), ("properties", Json::obj(props)), ("description", Json::from(d))])
    };
    let arr_of = |max: usize, items: Json, d: &str| {
        Json::obj([("type", Json::from("array")), ("maxItems", Json::from(max)), ("items", items), ("description", Json::from(d))])
    };
    let str_arr = |max: usize, d: &str| arr_of(max, Json::obj([("type", Json::from("string"))]), d);
    let axis = |d: &str| en(&["x", "y", "z"], d);
    let mut kinds: Vec<&str> = specula_anim::gen::KINDS.to_vec();
    kinds.push("clip");

    Json::obj([
        ("type", Json::from("object")),
        ("description", Json::from("A keyed clip or a generator spec (e.g. gait: {\"kind\":\"gait\",\"duration\":1.0,\"stride\":1.2,\"body\":\"auto\"}; stride is meters per full cycle, required for gait unless froude is given and omitted by idle).")),
        (
            "properties",
            Json::obj([
                ("kind", en(&kinds, "Generator kind (or \"clip\"/omitted for a keyed clip)")),
                ("duration", nr(0.05, 600.0, "Cycle duration in seconds (optional for gait with froude, or flap with mass_kg)")),
                ("loop", en(&["once", "loop", "ping_pong"], "Loop mode (default depends on kind)")),
                ("rate", nr(1.0, 960.0, "Generator sampling rate in keys/s (default 30..120; mechanism auto-keys >=48/turn)")),
                ("distance", nr(0.0, 10000.0, "Metres travelled per cycle for speed matching (keyed clip, leap, mechanism, undulate, flap, glide)")),
                ("note", s("Optional provenance or authoring note")),
                // Keyed clip fields (`tracks` items stay free-form so large keyframe arrays up to MAX_KEYS are never capped).
                ("tracks", arr_of(specula_anim::clip::MAX_TRACKS, Json::obj([("type", Json::from("object")), ("description", Json::from("{bone, channel: rotation|translation|scale, interp?: step|linear|cubic, times: [s...], values: [[x,y,z]|quat|scale...]}"))]), "Keyed clip bone tracks")),
                ("curves", arr_of(specula_anim::clip::MAX_CURVES, Json::obj([("type", Json::from("object")), ("description", Json::from("{name, interp?, times, values}"))]), "Keyed clip scalar curves (e.g. opacity)")),
                ("events", arr_of(specula_anim::clip::MAX_EVENTS, obj_of(vec![("name", s("Event name")), ("time", nmin(0.0, "Seconds from clip start")), ("data", s("Optional payload"))], "Timed event"), "Extra timed events [{name, time, data?}]")),
                ("wobble", arr_of(specula_anim::gen::MAX_WOBBLES, obj_of(vec![("bone", s("Target bone")), ("axis", axis("Rotation/scale axis")), ("deg", nr(-180.0, 180.0, "Angle amplitude (deg)")), ("scale", nr(-0.9, 2.0, "Axis scale swell amplitude (-0.9..2)")), ("cycles", nr(0.0, 64.0, "Cycles per loop")), ("phase", nr(-1.0, 1.0, "Phase offset (-1..1)"))], "Sine oscillation layer"), "Sine oscillation layers (all generators; primary for kind=wobble)")),
                // Shared body / gait / idle fields.
                ("body", en(&["auto"], "\"auto\" discovers pelvis/spine/head/legs/arms/wings by bone names (2-, 3- and 4-segment IK legs)")),
                ("pelvis", s("Root pelvis/hips bone name")),
                ("spine", str_arr(32, "Spine bone chain, lower first")),
                ("head", s("Head bone name")),
                ("legs", arr_of(specula_anim::gen::MAX_LIMBS, obj_of(vec![("coxa", s("Optional proximal coxa/hip bone (4-segment leg)")), ("thigh", s("Upper leg bone")), ("shin", s("Lower leg bone")), ("metapodial", s("Optional 3rd limb segment")), ("foot", s("Optional foot bone")), ("phase", nr(0.0, 1.0, "Cycle phase offset 0..1")), ("duty", nr(0.15, 0.95, "Optional per-leg stance fraction")), ("lift", nr(0.0, 3.0, "Swing lift multiplier")), ("foot_pitch", nr(-180.0, 180.0, "Swing foot pitch (deg)")), ("z", nr(-10.0, 10.0, "Stance centre Z offset (m)")), ("ankle_y", nr(-10.0, 100.0, "Override stance ankle height (m)")), ("foot_posture", en(&["auto", "plantigrade", "digitigrade", "unguligrade"], "Per-leg stance posture"))], "IK leg"), "IK legs [{coxa?, thigh, shin, metapodial?, foot?, phase, duty?, z?, ankle_y?, foot_posture?}]")),
                ("arms", arr_of(specula_anim::gen::MAX_LIMBS, obj_of(vec![("upper", s("Upper arm bone")), ("fore", s("Forearm bone")), ("phase", n("Cycle phase offset 0..1")), ("swing", n("Swing angle (deg)")), ("bend", n("Elbow bend (deg)")), ("roll", n("Arm roll (deg)")), ("lag", n("Forearm lag (cycles)")), ("adduct", n("Adduction angle (deg)"))], "Arm swing spec"), "Arms [{upper, fore, phase, swing, bend, adduct?}]")),
                ("stride", nr(0.0, 50.0, "gait: metres per full cycle (e.g. 1.2 for human walk; optional when froude given; omitted by idle)")),
                ("froude", nr(0.01, 20.0, "gait: dimensionless Froude speed v^2/(g*h) auto-sizing duration, stride and duty")),
                ("stride_law", en(&["cursorial", "non_cursorial", "elephant"], "gait: Alexander & Jayes stride-length scaling law")),
                ("hip_height", nr(0.01, 100.0, "gait: override hip height (m) for Froude scaling")),
                ("pattern", en(&["lateral_walk", "trot", "pace", "canter", "transverse_gallop", "rotary_gallop", "bound", "sprawl_walk", "biped_walk", "biped_run", "hop", "tripod", "tetrapod", "wave", "spider"], "gait: footfall coordination pattern")),
                ("style", en(&["measured", "human_walk", "human_run", "stairs", "turn", "topple", "crumble", "scatter", "fade"], "gait style (measured|human_walk|human_run|stairs|turn) or collapse style (topple|crumble|scatter|fade)")),
                ("turn_deg", nr(-360.0, 360.0, "gait(style=turn): in-place pivot angle (deg)")),
                ("duty", nr(0.2, 0.9, "gait: stance fraction of cycle (default 0.6)")),
                ("duties", Json::obj([("description", Json::from("gait: per-leg stance fractions [0.2..0.9...] or {fore, hind}"))])),
                ("foot_posture", en(&["auto", "plantigrade", "digitigrade", "unguligrade"], "gait: stance foot posture")),
                ("spine_flex", n("gait: sagittal spine flexion amplitude (deg)")),
                ("spine_lateral", n("gait: lateral spine bend amplitude (deg)")),
                ("clear", n("gait: minimum swing-foot ground clearance (m)")),
                ("lift", n("gait: swing foot lift (m); undulate: vertical lift fraction (0..0.25)")),
                ("bounce", n("gait: vertical pelvis bounce (m)")),
                ("sway", n("gait/idle: lateral pelvis sway (m)")),
                ("roll", n("gait/undulate: body or pelvis roll amplitude (deg)")),
                ("twist", n("gait: pelvis/spine counter-twist (deg)")),
                ("lean", n("gait: forward trunk lean (deg)")),
                ("nod", n("gait/idle: head pitch nod amplitude (deg)")),
                ("limp", n("gait: asymmetric limp factor")),
                ("crouch", n("gait/idle/leap: pelvis drop (m)")),
                ("footstep", s("gait: footstep event name (default \"footstep\")")),
                // undulate fields.
                ("mode", en(&["anguilliform", "subcarangiform", "carangiform", "thunniform", "lateral_undulation", "concertina", "sidewinding", "rectilinear"], "undulate: swimming or crawling wave mode")),
                ("wavelength", nr(0.15, 4.0, "undulate: travelling wave length in body lengths")),
                ("amplitude", nr(0.0, 0.45, "undulate: lateral tail amplitude in body lengths")),
                ("vertical_phase", n("undulate: vertical-to-horizontal wave phase lag (rad, default 1.51)")),
                ("heading", nr(-60.0, 60.0, "undulate(sidewinding): oblique heading angle (deg)")),
                ("ground_align", b("undulate: keep ventral body flush on y=0")),
                ("head_stabilize", nr(0.0, 1.0, "undulate: head yaw counter-stabilisation fraction")),
                ("head_bone", s("undulate: explicit head bone to counter-stabilise")),
                ("fins", arr_of(16, obj_of(vec![("bone", s("Fin bone")), ("axis", axis("Oscillation axis")), ("deg", n("Sweep angle (deg)")), ("phase", n("Phase offset (0..1)"))], "Fin oscillation"), "undulate: pectoral/dorsal fin oscillation specs")),
                // flap & glide fields.
                ("wings", arr_of(specula_anim::gen::MAX_LIMBS, obj_of(vec![("upper", s("Upper wing bone")), ("lower", s("Optional forearm wing bone")), ("tip", s("Optional primary/tip bone")), ("side", nr(-1.0, 1.0, "+1 left / -1 right (inferred if omitted)"))], "Wing chain"), "flap/glide: wing chains [{upper, lower?, tip?, side?}] (auto-detected if omitted)")),
                ("mass_kg", nr(0.002, 500.0, "flap/glide: body mass in kg for Pennycuick wingbeat frequency and cruise speed")),
                ("wingspan", nr(0.05, 20.0, "flap: wingspan in metres")),
                ("wing_area", nr(0.0005, 50.0, "flap: wing area in m^2")),
                ("stroke", nr(0.0, 150.0, "flap: wingbeat stroke angle (deg)")),
                ("recovery", en(&["flexed", "tip_reversal", "extended"], "flap: upstroke folding recovery style")),
                ("fold", nr(0.0, 1.0, "flap: avian Z-fold wing tuck (0=flight, 1=folded)")),
                ("dihedral", nr(-45.0, 45.0, "flap/glide: wing dihedral angle (deg)")),
                ("bank", nr(-45.0, 45.0, "glide: soaring bank roll amplitude (deg)")),
                ("pitch", nr(-45.0, 45.0, "flap/glide: body pitch angle (deg)")),
                ("wrist_sweep", nr(0.0, 60.0, "glide: outer wing sweep angle (deg)")),
                ("tip_flex", nr(0.0, 25.0, "glide: wingtip flex amplitude (deg)")),
                ("tuck_legs", b("flap/glide: streamline legs backward in flight")),
                ("tail", s("flap/glide: tail bone for pitch/bank trim")),
                // expression fields (18 basic/social + 17 Du & Martinez compounds, veracity, temperament, AU overrides).
                ("preset", en(specula_anim::facial::ALL_PRESETS, "expression: FACS facial preset (18 basic/social + 17 Du & Martinez compounds)")),
                ("blend", Json::obj([("type", Json::from("object")), ("maxProperties", Json::from(specula_anim::facial::MAX_BLEND_ENTRIES)), ("additionalProperties", nr(0.0, 1.5, "Preset weight")), ("description", Json::from("expression: weighted blend of named presets {preset: weight}"))])),
                ("au_overrides", Json::obj([("type", Json::from("object")), ("maxProperties", Json::from(specula_anim::facial::MAX_AU_OVERRIDES)), ("additionalProperties", nr(0.0, 1.5, "AU activation")), ("description", Json::from("expression: direct L/R FACS Action Unit overrides e.g. {\"au12_l\": 0.8, \"au6\": 0.5}"))])),
                ("intensity", nr(0.0, 1.5, "expression: AU intensity multiplier (0..1.5, default 1.0)")),
                ("veracity", en(&specula_anim::facial::Veracity::NAMES, "expression: truthfulness/deception delivery (sincere, guarded, deceptive)")),
                ("concealed_emotion", en(specula_anim::facial::ALL_PRESETS, "expression(deceptive): leaked Yan 2013 <0.50 s micro-expression preset")),
                ("tell_intensity", nr(0.0, 1.0, "expression(deceptive): deception tell strength (0..1, default 0.7)")),
                ("temperament", en(&specula_anim::facial::Temperament::NAMES, "expression: expressiveness preset (static, stoic, reserved, natural, animated, theatrical)")),
                ("expressiveness", nr(0.0, 1.5, "expression: continuous expressiveness scale (0..1.5, default 1.0)")),
                ("asymmetry", nr(-1.0, 1.0, "expression: explicit L/R lateral asymmetry (-1..1; omitted = Kwon 2023 86.7% natural asymmetry)")),
                ("seed", Json::obj([("type", Json::from("integer")), ("minimum", Json::from(0)), ("maximum", Json::from(crate::world::MAX_MODEL_SEED)), ("description", Json::from("expression: deterministic seed for asymmetry, micro-expression timing and micro-life"))])),
                ("micro_life", b("expression: include deterministic blinks, micro-saccades and soft breathing inside the clip (default false)")),
                ("onset", nmin(0.0, "expression: envelope onset duration (s; defaults to Schmidt 2009 timing)")),
                ("release", nmin(0.0, "expression: envelope release duration (s)")),
                ("gaze", arr_of(2, nr(-35.0, 35.0, "Angle (deg)"), "expression: eye gaze [yaw_deg, pitch_deg]")),
                ("jaw_deg", nr(0.0, 35.0, "expression: explicit jaw opening angle (deg)")),
                ("syllables", nr(1.0, 32.0, "expression(talk): speech syllable count")),
                // mechanism fields.
                ("wheels", arr_of(16, obj_of(vec![("bone", s("Wheel bone")), ("radius", nr(0.0001, 1000.0, "Wheel radius (m)"))], "Rolling wheel"), "mechanism: rolling wheels [{bone, radius (m)}]")),
                ("steer", obj_of(vec![("deg", nr(0.0, 80.0, "Max lock angle (deg)")), ("cycles", nr(1.0, 16.0, "Whole lock-to-lock cycles")), ("centre", n("Rear-axle Z (m)")), ("reference", n("Steered-axle Z ahead of centre (m)")), ("knuckles", str_arr(16, "Steering knuckle bones"))], "mechanism: Ackermann steering sweep")),
                ("rotors", arr_of(16, obj_of(vec![("bone", s("Rotor bone")), ("axis", axis("Spin axis (x|y|z, default y)")), ("turns", nr(-64.0, 64.0, "Revolutions per clip (whole when looping)")), ("phase", nr(-1.0, 1.0, "Initial phase (turns)"))], "Spinning rotor"), "mechanism: spinning rotors [{bone, axis, turns, phase?}]")),
                ("joints", arr_of(16, obj_of(vec![("bone", s("Joint bone")), ("axis", axis("Hinge axis (x|y|z, default x)")), ("from", nr(-360.0, 360.0, "Start angle (deg)")), ("to", nr(-360.0, 360.0, "Peak angle (deg)")), ("cycles", nr(0.5, 16.0, "Cycles per clip")), ("phase", nr(-1.0, 1.0, "Phase offset")), ("wave", en(&["cosine", "sine", "ramp"], "Waveform"))], "Articulated hinge"), "mechanism: articulated hinges [{bone, axis, from (deg), to (deg), cycles?, phase?, wave?}]")),
                ("pistons", arr_of(16, obj_of(vec![("barrel", s("Cylinder barrel bone")), ("rod", s("Child piston rod bone")), ("target", s("Anchor target bone")), ("pin", arr_of(3, n("Coordinate (m)"), "Optional rest pin [x,y,z] (m)")), ("stroke", arr_of(2, n("Length (m)"), "Optional [min, max] stroke (m)"))], "Hydraulic piston IK"), "mechanism: hydraulic cylinders [{barrel, rod, target, pin?, stroke?}]")),
                // hover, swing, leap, collapse, keys, pose, recoil, breathe, chain fields.
                ("bob", nr(0.0, 2.0, "hover/flap/glide: vertical bob amplitude (m)")),
                ("drift", n("hover: horizontal figure-8 drift (m)")),
                ("cycles", nr(0.0, 32.0, "undulate/flap/glide/hover: cycles per clip")),
                ("bones", str_arr(32, "undulate/chain: ordered bone list (alias for chain)")),
                ("chain", Json::obj([("anyOf", Json::arr([str_arr(32, "undulate/chain: ordered bone list"), obj_of(vec![("bones", str_arr(32, "Trailing chain bones")), ("deg", n("Wave angle (deg)")), ("roll", n("Roll angle (deg)")), ("delay", n("Per-bone phase delay")), ("trail", n("Trailing lean (deg)"))], "hover: trailing wave chain")])), ("description", Json::from("undulate/chain: bone name list; hover: trailing wave object {bones, deg, roll, delay, trail}"))])),
                ("source", s("chain: earlier clip name driving secondary spring motion")),
                ("stiffness", n("chain: spring stiffness")),
                ("damping", n("chain/recoil: damping ratio")),
                ("gravity", n("chain: downward gravity pull")),
                ("pose", Json::obj([("type", Json::from("object")), ("description", Json::from("pose/recoil: map of {bone: {rot?: [x,y,z] deg, move?: [x,y,z] m, scale?: n|[x,y,z]}}"))])),
                ("windup", nr(0.0, 1.0, "swing: windup phase fraction of duration (default 0.35)")),
                ("strike", nr(0.01, 1.0, "swing: strike phase fraction of duration (default 0.15)")),
                ("hold", nr(0.0, 1.0, "swing: impact hold phase fraction of duration (default 0.1)")),
                ("event", s("swing: event name fired at strike impact (default \"hit\")")),
                ("windup_pose", Json::obj([("type", Json::from("object")), ("description", Json::from("swing: windup bone pose map"))])),
                ("strike_pose", Json::obj([("type", Json::from("object")), ("description", Json::from("swing: strike/impact bone pose map"))])),
                ("keys", arr_of(specula_anim::gen::MAX_POSE_KEYS, obj_of(vec![("time", nmin(0.0, "Key time (s)")), ("pose", Json::obj([("type", Json::from("object"))]))], "Timed pose key"), "keys: timed bone pose list [{time (s), pose}]")),
                ("interp", en(&["step", "linear", "cubic"], "keys: pose interpolation mode")),
                ("height", n("leap: ballistic jump apex height (m)")),
                ("reach", n("collapse(topple): forward arm reach angle (deg)")),
                ("attack", n("recoil: snap-in attack time (s)")),
                ("frequency", n("recoil: spring oscillation frequency (Hz)")),
                ("deg", n("breathe: chest pitch amplitude (deg)")),
                ("scale", n("breathe: ribcage swell factor")),
                ("breaths", n("breathe: breaths per loop")),
            ]),
        ),
    ])
}

pub fn definitions() -> Vec<ToolDef> {
    let schema = |props: Vec<(&str, Json)>, required: &[&str]| {
        Json::obj([("type", Json::from("object")), ("properties", Json::obj(props)), ("required", Json::arr(required.iter().map(|r| Json::from(*r))))])
    };
    let t = |ty: &str, d: &str| Json::obj([("type", Json::from(ty)), ("description", Json::from(d))]);
    let recipe = |d: &str| t("string", d);
    let seed = || {
        Json::obj([
            ("type", Json::from("integer")),
            ("minimum", Json::from(0)),
            ("maximum", Json::from(crate::world::MAX_MODEL_SEED)),
            ("description", Json::from("Optional model seed (0..=1000000, matching model_build's seed) to look up a seeded build directly from cache")),
        ])
    };
    let entity = || {
        vec![
            ("id", t("integer", "The entity's id")),
            ("path", t("string", "The entity's path, like \"/live/enemies/shambler_12\"")),
            ("entity", Json::obj([("description", Json::from("The entity: id, \"/path\" or a unique name"))])),
        ]
    };
    let params_doc = "graph parameters {name: value} (numbers, true/false, enum names, [x, y, z])";
    vec![
        ToolDef {
            name: "anim_get".into(),
            description: "A model's animation: its skeleton (bones), masks, clips (duration, loop, distance per cycle, events; \
                          whether each is the recipe's own or a world anim asset) and graphs (parameters with types and \
                          ranges, layers with states and transitions, IK solvers), plus problems with the world's anim \
                          assets for it. Give 'clip' or 'graph' to get that one as JSON (bounded; anim_set takes the same \
                          form). The model must be built (an entity uses it, or call model_build first; pass 'seed' to match \
                          a seeded model_build directly)."
                .into(),
            input_schema: schema(
                vec![
                    ("recipe", recipe("The model: a recipe path under the assets root (\"recipes/shambler.json\") or a .glb/.gltf")),
                    ("seed", seed()),
                    ("clip", t("string", "Return this clip as JSON")),
                    ("graph", t("string", "Return this graph as JSON")),
                ],
                &["recipe"],
            ),
        },
        ToolDef {
            name: "anim_set".into(),
            description: "Writes a clip or an animation graph for a model, live: it becomes a world anim asset (a Group \
                          entity at /anims/<recipe stem>/clips/<name> or .../graphs/<name>, tagged anim_asset), journaled \
                          under you, claim-checked (claim /anims/<stem> to own a model's animation), saved with the world \
                          and undone with world_undo. Same-named clips and graphs replace the recipe's own for every \
                          entity of that model at once; new ones add. Validated against the built anim set (pass 'seed' to \
                          match a seeded model_build; without a built model only the structure is checked). \
                          clip: keyed clip or generator spec — see clip.properties for all 17 generator kinds and typed fields \
                          (gait required: kind, duration [s], stride [m per full cycle, omitted by idle], body:\"auto\" or pelvis+legs). \
                          graph: {params, nodes, states, entry, transitions, layers, ik, limits, feet}. \
                          patch: RFC 7386 merge patch on the graph as it is now. delete: true removes the world's version."
                .into(),
            input_schema: schema(
                vec![
                    ("recipe", recipe("The model the clip or graph is for (\"recipes/shambler.json\")")),
                    ("seed", seed()),
                    ("name", t("string", "The clip's or graph's name (an identifier)")),
                    ("clip", clip_schema()),
                    ("graph", t("object", "A whole graph: {params, nodes, states, entry, transitions, layers, ik, limits, feet}")),
                    ("patch", t("object", "A JSON merge patch on the graph as it is now (null removes a key)")),
                    ("delete", t("boolean", "true: remove the world's version")),
                    ("expect_version", t("integer", "Only if the asset entity is still at this version (another agent hasn't changed it)")),
                ],
                &["recipe", "name"],
            ),
        },
        ToolDef {
            name: "anim_state".into(),
            description: "What an animated entity is doing at a moment (default: now): for a graph play, each layer's \
                          blend stack (state, crossfade weight, phase in cycles, rate, the clips it blends with their \
                          shares), the parameters in effect (defaults filled in), the events it fires and the root \
                          motion it makes over the next window_s seconds, what its IK did (feet: the ground found under \
                          each, offset, miss; pelvis), and problems (unknown parameters or states). For a clip anim: the \
                          clip, its time and fade. Change parameters with world_set {anim: {graph, params}}: the play \
                          settles at the write and blends; parameters you leave out keep their values."
                .into(),
            input_schema: schema(
                {
                    let mut p = entity();
                    p.push(("time_s", t("number", "World time in seconds (default: now)")));
                    p.push(("window_s", t("number", "Seconds of events and root motion to report from time_s, 0..30 (default 2)")));
                    p
                },
                &[],
            ),
        },
        ToolDef {
            name: "anim_expression".into(),
            description: "Presentation-only runtime facial expression controller for a rigged entity (automatic 41 -> 29 -> 19 \
                          bone rig fallback, living Bentivoglio blinks/micro-saccades/breathing, truthfulness vs. deception \
                          cues with Yan 2013 <0.50 s leaked micro-expressions, temperament spectrum, and real-time audio \
                          lip_flap speech sync). Pass only the entity to read current state; pass expression fields to set \
                          and smoothly blend; pass clear:true to remove. Never mutates the simulation World or world_hash."
                .into(),
            input_schema: schema(
                {
                    let en = |vals: &[&str], d: &str| {
                        Json::obj([("type", Json::from("string")), ("enum", Json::arr(vals.iter().map(|v| Json::from(*v)))), ("description", Json::from(d))])
                    };
                    let nr = |lo: f64, hi: f64, d: &str| {
                        Json::obj([("type", Json::from("number")), ("minimum", Json::from(lo)), ("maximum", Json::from(hi)), ("description", Json::from(d))])
                    };
                    let mut p = entity();
                    p.extend([
                        ("clear", t("boolean", "true: remove the entity's runtime facial controller")),
                        ("blend_s", nr(0.0, 5.0, "Smooth transition duration in seconds (default 0.35)")),
                        ("preset", en(specula_anim::facial::ALL_PRESETS, "Named FACS preset (18 basic/social + 17 Du & Martinez compounds)")),
                        ("blend", Json::obj([("type", Json::from("object")), ("maxProperties", Json::from(specula_anim::facial::MAX_BLEND_ENTRIES)), ("additionalProperties", nr(0.0, 1.5, "Weight")), ("description", Json::from("Optional weighted preset blend {preset: weight}"))])),
                        ("au_overrides", Json::obj([("type", Json::from("object")), ("maxProperties", Json::from(specula_anim::facial::MAX_AU_OVERRIDES)), ("additionalProperties", nr(0.0, 1.5, "AU activation")), ("description", Json::from("Optional direct L/R FACS AU overrides e.g. {\"au12_l\": 0.8}"))])),
                        ("intensity", nr(0.0, 1.5, "Macro facial AU intensity multiplier (0..1.5, default 1.0)")),
                        ("veracity", en(&specula_anim::facial::Veracity::NAMES, "Truthfulness/deception delivery: sincere, guarded or deceptive")),
                        ("concealed_emotion", en(specula_anim::facial::ALL_PRESETS, "Deceptive leaked micro-expression preset (<0.50 s Yan 2013 window)")),
                        ("tell_intensity", nr(0.0, 1.0, "Deception tell intensity (0..1, default 0.7)")),
                        ("temperament", en(&specula_anim::facial::Temperament::NAMES, "Expressiveness preset: static, stoic, reserved, natural, animated, theatrical")),
                        ("expressiveness", nr(0.0, 1.5, "Continuous expressiveness scale (0..1.5, default 1.0)")),
                        ("asymmetry", nr(-1.0, 1.0, "Explicit L/R asymmetry (-1..1; omitted = Kwon 2023 natural 86.7% asymmetry)")),
                        ("gaze", Json::obj([("type", Json::from("array")), ("minItems", Json::from(2)), ("maxItems", Json::from(2)), ("items", nr(-35.0, 35.0, "Angle deg")), ("description", Json::from("Additive eye gaze [yaw_deg, pitch_deg]"))])),
                        ("jaw_deg", nr(0.0, 35.0, "Explicit jaw opening angle in degrees")),
                        ("seed", Json::obj([("type", Json::from("integer")), ("minimum", Json::from(0)), ("maximum", Json::from(crate::world::MAX_MODEL_SEED)), ("description", Json::from("Deterministic seed for asymmetry, micro-life and micro-expression timing"))])),
                        ("speaker_id", Json::obj([("type", Json::from("string")), ("maxLength", Json::from(specula_anim::facial::MAX_SPEAKER_ID)), ("description", Json::from("Optional AudioService speaker id for live lip_flap speech sync (defaults to entity name)"))])),
                        ("micro_life", t("boolean", "Enable living Bentivoglio blinks, Fang micro-saccades and breathing (default true)")),
                    ]);
                    p
                },
                &[],
            ),
        },
        ToolDef {
            name: "anim_interact".into(),
            description: "Declares a landmark-to-landmark IK interaction contract (gaze, grip or mount; up to 8 per entity) \
                          and/or a parent_socket attachment on an entity. Committed via write_policy::Rule::World \
                          (claim-checked, journaled, undoable, saved in .specsave). Targets may be given by entity id, \
                          path or unique name. Verify accuracy with anim_check {entity, interactions: true}."
                .into(),
            input_schema: schema(
                {
                    let en = |vals: &[&str], d: &str| {
                        Json::obj([("type", Json::from("string")), ("enum", Json::arr(vals.iter().map(|v| Json::from(*v)))), ("description", Json::from(d))])
                    };
                    let nr = |lo: f64, hi: f64, d: &str| {
                        Json::obj([("type", Json::from("number")), ("minimum", Json::from(lo)), ("maximum", Json::from(hi)), ("description", Json::from(d))])
                    };
                    let mut p = entity();
                    p.extend([
                        ("parent_socket", Json::obj([("description", Json::from("{target_entity, landmark, offset_pos?, offset_rot_deg?} or false/null to clear"))])),
                        ("kind", en(&["gaze", "grip", "mount"], "Interaction contract kind")),
                        ("target_entity", Json::obj([("description", Json::from("Target entity (id, /path or name) for gaze or grip"))])),
                        ("target_landmark", t("string", "Target landmark name (e.g. head.eyes_mid, hilt.grip)")),
                        ("weight", nr(0.0, 1.0, "Gaze blend weight (default 1.0)")),
                        ("head_share", nr(0.0, 1.0, "Gaze head/neck/chest share (default 0.65)")),
                        ("max_head_deg", nr(0.0, 90.0, "Gaze max head turn degrees (default 65)")),
                        ("eye_vergence", t("boolean", "Per-eye independent vergence (default true)")),
                        ("hand", en(&["left", "right"], "Hand side for grip")),
                        ("grip_kind", en(&["power", "pinch", "rein", "flat"], "Grip finger posture (default power)")),
                        ("grip_radius_m", nr(0.0, 0.25, "Handle cylinder radius in metres (default 0.018)")),
                        ("grip_shape", Json::obj([
                            ("type", Json::from("object")),
                            ("description", Json::from("Explicit world-space handle section, overriding prop landmarks. Omit for automatic detection.")),
                            ("additionalProperties", Json::Bool(false)),
                            ("properties", Json::obj([
                                ("kind", en(&["cylinder", "elliptical_hilt", "tapered_haft", "curved_riser"], "Section type (default cylinder)")),
                                ("r", nr(0.001, 0.25, "Cylinder or riser radius (m)")),
                                ("rx", nr(0.001, 0.25, "Elliptical X radius (m)")),
                                ("rz", nr(0.001, 0.25, "Elliptical Z radius (m)")),
                                ("r0", nr(0.001, 0.25, "Haft start radius (m)")),
                                ("r1", nr(0.001, 0.25, "Haft end radius (m)")),
                                ("span", nr(0.01, 5.0, "Haft taper length (m)")),
                                ("curvature", nr(-25.0, 25.0, "Riser curvature (1/m)")),
                            ])),
                        ])),
                        ("thumb_oppose", t("boolean", "Wrap thumb onto opposite hemisphere (default true except flat)")),
                        ("pole_hint", t("array", "Optional model-space elbow pole direction [x, y, z]")),
                        ("mount_entity", Json::obj([("description", Json::from("Mount entity (id, /path or name) for kind=mount"))])),
                        ("seat_landmark", t("string", "Seat landmark on mount (default saddle.seat)")),
                        ("stirrup_l", t("string", "Optional left stirrup landmark on mount")),
                        ("stirrup_r", t("string", "Optional right stirrup landmark on mount")),
                        ("rein_l", t("string", "Optional left rein landmark on mount")),
                        ("rein_r", t("string", "Optional right rein landmark on mount")),
                        ("bounce_damping", nr(0.0, 1.0, "Mount pitch/roll damping 0..1 (default 0.35)")),
                        ("replace", t("boolean", "Replace matching contract slot (default true)")),
                        ("expect_version", t("integer", "Only if entity is still at this version")),
                    ]);
                    p
                },
                &[],
            ),
        },
        ToolDef {
            name: "anim_interact_clear".into(),
            description: "Clears landmark-to-landmark IK interaction contracts (all, or filtered by kind/hand) and/or \
                          parent_socket on an entity via write_policy::Rule::World (claim-checked, journaled, undoable)."
                .into(),
            input_schema: schema(
                {
                    let en = |vals: &[&str], d: &str| {
                        Json::obj([("type", Json::from("string")), ("enum", Json::arr(vals.iter().map(|v| Json::from(*v)))), ("description", Json::from(d))])
                    };
                    let mut p = entity();
                    p.extend([
                        ("kind", en(&["gaze", "grip", "mount"], "Optional contract kind to clear (omitted: clear all)")),
                        ("hand", en(&["left", "right"], "Optional hand filter for grip contracts")),
                        ("parent_socket", t("boolean", "Also clear parent_socket (default true when kind/hand omitted)")),
                        ("expect_version", t("integer", "Only if entity is still at this version")),
                    ]);
                    p
                },
                &[],
            ),
        },
        ToolDef {
            name: "anim_check".into(),
            description: "Measures motion and reports it as data against the game's style.toml [motion] rules (found next to \
                          the recipe or above it in the assets root; defaults otherwise): foot_sliding (cm/s while a sole is \
                          within contact_m, 2.5 cm, of the ground), floating (cm the lowest sole stays above it), \
                          ground_penetration (cm below, by skinned vertices), joint_limits (deg past a graph's limits), pops \
                          (cm per frame a transition jumps beyond the states' own motion, at 1.8 m scale), root_drift (cm), \
                          loop_seam (mm), hover (cm a flyer's lowest point leaves its [motion.hover] band), leap_apex (cm a \
                          leap's apex misses its spec), footfalls (cycle error in foot contact order, relative phase and duty \
                          against a clip's gait pattern), stride (ratio error of stride against hip/leg height for its Froude \
                          or pattern band). With interactions:true on an entity, runs the multi-actor IK interaction solver off \
                          the engine thread and reports mm/deg tolerances (gaze_angle_deg, gaze_miss_mm, eyelid_clearance_mm, \
                          out_of_cone, grip_contact_mm, grip_thumb_wrap_mm, grip_penetration_mm, arm_ik_miss_mm, \
                          mount_seat_mm, mount_penetration_mm, mount_stirrup_l/r_mm, mount_rein_l/r_mm)."
                .into(),
            input_schema: schema(
                {
                    let mut p = vec![("recipe", recipe("The model to check (or give the entity)")), ("seed", seed())];
                    p.extend(entity());
                    p.extend([
                        ("graph", t("string", "The graph whose states to check (default \"creature\")")),
                        ("clips", t("array", "Only these clips ([] for none)")),
                        ("states", t("array", &format!("Only these states: names or {{state, params}} ({params_doc}; default: the graph's defaults with any enum parameter named like the state set to it)"))),
                        ("transitions", t("array", &format!("Parameter changes to check for pops: [{{from: {{...}}, to: {{...}}, settle_s?}}] ({params_doc})"))),
                        ("scale", t("number", "World metres per model metre for match_speed states (default 1; an entity's own)")),
                        ("max_checks", t("integer", "Checks listed, failures first (default 40, at most 500); the rest are counted")),
                        ("interactions", t("boolean", "Entity mode: verify Gaze/Grip/Mount IK interaction contracts over time")),
                        ("sample_hz", t("number", "Interaction sampling rate in Hz, 1..240 (default 30)")),
                        ("duration_s", t("number", "Interaction sampling window in seconds, 0..10 (default 1)")),
                    ]);
                    p
                },
                &[],
            ),
        },
        ToolDef {
            name: "anim_filmstrip".into(),
            description: "Animation sight: a contact sheet of poses over time, returned like sight captures (PNG plus a \
                          packet saved in the captures folder) with the motion checks of every row attached \
                          (checks_failed counts them; if they could not run it is null and checks_error says why). With \
                          'recipe': one row per clip, state ({state, params}) or transition ({transition: {from, to}}), \
                          'frames' poses across its cycle (default: every clip), side view on a neutral stage with a \
                          ground plane. With an entity: one row of its own play in the world over window_s seconds from \
                          now (IK on the real ground, the world around it), side and front."
                .into(),
            input_schema: schema(
                {
                    let mut p = vec![("recipe", recipe("The model (or give the entity)")), ("seed", seed())];
                    p.extend(entity());
                    p.extend([
                        ("graph", t("string", "The graph states and transitions belong to (default \"creature\")")),
                        ("rows", t("array", "[{clip: name} | {state: name, params?} | {transition: {from: params, to: params, settle_s?}}], at most 12")),
                        ("frames", t("integer", "Poses per row, 2..16 (default 8)")),
                        ("tile", t("integer", "Tile size in pixels, 64..320 (default 160)")),
                        ("window_s", t("number", "Entity filmstrips: seconds to film from now (default 2)")),
                        ("scale", t("number", "World metres per model metre for match_speed states (default 1)")),
                        ("checks", t("boolean", "Attach the motion checks of each row (default true)")),
                    ]);
                    p
                },
                &[],
            ),
        },
    ]
}

// ---------------------------------------------------------------------------------------------
// Helpers

fn error(code: &str, message: impl Into<String>) -> ToolOutput {
    ToolOutput::error(Json::obj([("error", Json::from(code)), ("message", Json::from(message.into()))]).to_pretty())
}

fn anim_error(e: &specula_anim::AnimError, context: &str) -> ToolOutput {
    let mut j = e.to_json();
    j.set("error", Json::from("invalid_anim"));
    j.set("context", Json::from(context));
    ToolOutput::error(j.to_pretty())
}

/// RFC 7386 JSON merge patch.
fn merge_patch(target: &Json, patch: &Json) -> Json {
    let Json::Obj(changes) = patch else { return patch.clone() };
    let mut out: Vec<(String, Json)> = match target {
        Json::Obj(pairs) => pairs.clone(),
        _ => Vec::new(),
    };
    for (k, v) in changes {
        let i = out.iter().position(|(n, _)| n == k);
        match (v, i) {
            (Json::Null, Some(i)) => {
                out.remove(i);
            }
            (Json::Null, None) => {}
            (v, Some(i)) => out[i].1 = merge_patch(&out[i].1, v),
            (v, None) => out.push((k.clone(), merge_patch(&Json::Null, v))),
        }
    }
    Json::Obj(out)
}

/// The recipe stem a source's assets live under (`recipes/shambler.json` → `shambler`).
pub(crate) fn stem_of(source: &str) -> String {
    let file = source.rsplit(['/', '\\']).next().unwrap_or(source);
    let stem = file.split('.').next().unwrap_or(file);
    let clean: String = stem.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' }).collect();
    if clean.is_empty() {
        "model".into()
    } else {
        clean
    }
}

/// The folder under `/anims/` a source's assets live in: its whole path, with `/` as `:`
/// (`recipes/shambler.json` → `recipes:shambler.json`), so sources sharing a file stem don't share
/// a folder. Longer than a name may be, it keeps the end; [`Engine::anim_set`] refuses to touch
/// an asset whose `for` is another source either way.
fn folder_of(source: &str) -> String {
    let flat: String = source.chars().map(|c| if c == '/' || c == '\\' { ':' } else if c.is_control() { '_' } else { c }).collect();
    let flat = flat.trim().trim_matches(':').to_string();
    let n = flat.chars().count();
    let flat: String = flat.chars().skip(n.saturating_sub(crate::world::MAX_NAME_CHARS)).collect();
    if flat.is_empty() || flat == "." || flat == ".." {
        "model".into()
    } else {
        flat
    }
}

/// Parameters for `graph` from JSON (checked), or the defaults with any enum parameter that has a
/// value named `state` set to it.
fn params_for(graph: &AnimGraph, params: Option<&Json>, state: Option<&str>) -> Result<Vec<(String, Value)>, ToolOutput> {
    match params {
        Some(p) => aplay::params_from_json(graph, p, "params").map_err(|e| anim_error(&e, "parameters")),
        None => Ok(graph
            .params
            .iter()
            .filter_map(|p| match (&p.kind, state) {
                (ParamKind::Enum(values), Some(s)) if values.iter().any(|v| v == s) => Some((p.name.clone(), Value::Name(s.to_string()))),
                _ => None,
            })
            .collect()),
    }
}

/// A parameter value for a label (numbers to two places).
fn short(v: &Value) -> String {
    match v {
        Value::Num(x) => format!("{x:.2}"),
        Value::Bool(b) => b.to_string(),
        Value::Name(n) => n.clone(),
        Value::Vec3(p) => format!("{:.1},{:.1},{:.1}", p[0], p[1], p[2]),
    }
}

fn value_json(v: &Value) -> Json {
    v.to_json()
}

fn round(x: f64, places: i32) -> Json {
    let k = 10f64.powi(places);
    Json::from((x * k).round() / k)
}

fn v3(v: [f32; 3]) -> Json {
    Json::arr(v.iter().map(|x| round(*x as f64, 4)))
}

/// A play of `graph` held in base-layer `state` with `params` from its start.
fn held_play(graph_name: &str, state: &str, params: &[(String, Value)]) -> GraphPlay {
    let mut p = GraphPlay::new(graph_name);
    for (n, v) in params {
        p.set_param(n, v.clone());
    }
    p.layers.push(LayerPlay { layer: "base".into(), stack: vec![Entry { state: state.to_string(), phase: 0.0, fade: None }] });
    p
}

/// What a model source resolves to: its build and anim set (the world's assets laid over it).
struct Source {
    built: Arc<models::Built>,
    set: Arc<AnimSet>,
    /// Whether an entity's live handle gave it (else a fresh build, without the handle cache).
    problems: Vec<String>,
}

/// The stage the filmstrip renders on: STYLE.md's moonlight, brightened for small tiles, with
/// the moon's shadow so feet visibly meet the ground. The shadow map has the shape of the world's
/// (`window`: what the window and sight captures use) when the world has shadows: every graph
/// shares one shadow map, and a map of another shape is swapped in only after the GPU goes idle,
/// which a filmstrip would cost the window twice (scripts/shadow_rebind_check.py).
fn stage(window: &specula_gpu::ShadowSettings) -> specula_gpu::Environment {
    let mut shadow = specula_gpu::ShadowSettings { enabled: true, resolution: 2048, cascades: 1, distance: 120.0, softness: 1.5, bias: 1.0 };
    if window.enabled {
        (shadow.resolution, shadow.cascades) = (window.resolution, window.cascades);
    }
    let (el, az) = (35.0f32.to_radians(), 50.0f32.to_radians());
    let rgb = |r: u8, g: u8, b: u8| [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0];
    specula_gpu::Environment {
        sun_direction: [el.cos() * az.sin(), el.sin(), el.cos() * az.cos()],
        sun_color: rgb(0xc9, 0xd6, 0xff),
        sun_intensity: 1.8,
        ambient_color: rgb(0x2a, 0x34, 0x48),
        ambient_intensity: 3.0,
        exposure: 1.2,
        tonemap: true,
        shadow,
        ..specula_gpu::Environment::default()
    }
}

/// One row of a recipe filmstrip, before rendering: what it is and its poses.
struct FilmRow {
    label: String,
    subject: String,
    times: Vec<f64>,
    poses: Vec<Pose>,
    report: Option<Report>,
    /// Per frame, how far the root has risen (model metres): a graph state's root motion is taken
    /// out of its poses, so the sheet puts the vertical part back (a leap leaves the ground).
    lift: Vec<f32>,
}

impl Engine {
    /// Answers an anim tool.
    pub(crate) fn anim_call(&mut self, call: AnimCall, w: Writer, tick: u64) -> ToolOutput {
        let _z = profile::zone("anim_tool");
        match call {
            AnimCall::Get { source, seed, clip, graph } => self.anim_get(&source, seed, clip.as_deref(), graph.as_deref()),
            AnimCall::Set { source, seed, name, what, expect_version } => self.anim_set(&source, seed, &name, what, expect_version, w, tick),
            AnimCall::State { key, time_s, window_s } => self.anim_state(&key, time_s, window_s),
            AnimCall::Expression { key, clear, set, blend_s } => self.anim_expression(&key, clear, set, blend_s),
            AnimCall::Interact { key, parent_socket, contract, replace, expect_version } => {
                self.anim_interact(&key, parent_socket, contract, replace, expect_version, w, tick)
            }
            AnimCall::InteractClear { key, kind, hand, clear_socket, expect_version } => {
                self.anim_interact_clear(&key, kind.as_deref(), hand, clear_socket, expect_version, w, tick)
            }
            // Step jobs (see `anim_steps`), started by `Engine::handle`.
            AnimCall::Check { .. } | AnimCall::Filmstrip { .. } => error("internal", "anim_check and anim_filmstrip run as step jobs"),
        }
    }

    /// The build and anim set of a model source (an entity's when one uses it, else built now
    /// if the build cache has it). Pass `seed` to match a seeded `model_build` directly.
    fn anim_source(&mut self, source: &str, seed: Option<u64>) -> Result<Source, ToolOutput> {
        let lib = self.library.lock();
        if let Some(h) = lib.handle_for_source_seed(source, seed) {
            let built = Arc::clone(lib.built(h).expect("handle_for_source_seed has a build"));
            let set = lib.anim_set(h).ok_or_else(|| error("not_rigged", format!("{source} has no rig: nothing to animate")))?;
            let problems = lib.anim_overlay_problems(h);
            return Ok(Source { built, set, problems });
        }
        drop(lib);
        // On the engine thread. A source the library knows (an entity uses it, or a request
        // worked it out) is requested without the disk. One it does not know is requested the
        // old way, which reads its folder here: the answer never depends on a worker.
        let mut spec = world::ModelSpec::new(source);
        spec.seed = seed;
        let requested = {
            let mut library = self.library.lock();
            match library.request_known(&spec) {
                Some(requested) => requested,
                None => library.request(&spec),
            }
        };
        let built = match requested {
            Err(e) => return Err(world_error(&e)),
            Ok(models::BuildRequest::Pending(_)) => {
                return Err(error("model_building", format!("{source} is building (no entity uses it yet); call again in a moment, or model_build to wait for it")))
            }
            Ok(models::BuildRequest::Ready(b, _)) => b,
        };
        let lib = self.library.lock();
        let base = match &built.anims {
            Some(s) => Arc::clone(s),
            None => match built.model.rig.as_ref().and_then(|r| specula_anim::Skeleton::from_rig(r).ok()) {
                Some(skel) => Arc::new(AnimSet::new(skel)),
                None => return Err(error("not_rigged", format!("{source} has no rig: nothing to animate"))),
            },
        };
        let (set, problems) = match lib.anim_assets_for(source) {
            Some(a) => {
                let (s, p) = base.with_overlay(&a.clips, &a.graphs);
                (Arc::new(s), p.iter().map(|p| format!("{} '{}': {}", p.kind, p.name, p.error)).collect())
            }
            None => (base, Vec::new()),
        };
        Ok(Source { built, set, problems })
    }

    /// The motion rules for a source: the first `style.toml` from its folder up to the assets root,
    /// read strictly from the in-memory mirrored `World::files` store (never synchronous disk I/O
    /// on the engine thread; AGENTS rule 15).
    pub(crate) fn motion_rules(&self, source: &str) -> Result<MotionRules, ToolOutput> {
        let files = self.world.files();
        let norm = source.replace('\\', "/");
        let rel = norm.strip_prefix("assets/").unwrap_or(&norm);
        let mut dir = rel.rsplit_once('/').map_or("", |(d, _)| d);
        loop {
            let candidates = if dir.is_empty() {
                ["assets/style.toml".to_owned(), "style.toml".to_owned()]
            } else {
                [format!("assets/{dir}/style.toml"), format!("{dir}/style.toml")]
            };
            for key in candidates {
                if let Some(f) = files.get(&key) {
                    return MotionRules::from_toml(&f.text, &key).map_err(|e| anim_error(&e, "style.toml"));
                }
            }
            if dir.is_empty() {
                return Ok(MotionRules::default());
            }
            dir = dir.rsplit_once('/').map_or("", |(parent, _)| parent);
        }
    }

    fn anim_get(&mut self, source: &str, seed: Option<u64>, clip: Option<&str>, graph: Option<&str>) -> ToolOutput {
        let src = match self.anim_source(source, seed) {
            Ok(s) => s,
            Err(e) => return e,
        };
        let set = &src.set;
        let assets = self.library.lock().anim_assets_for(source).cloned().unwrap_or_default();
        let from_world = |kind: &str, n: &str| if kind == "clip" { assets.clips.iter().any(|(m, _)| m == n) } else { assets.graphs.iter().any(|(m, _)| m == n) };
        let bounded = |j: Json, what: &str| -> Json {
            let text = j.to_string();
            if text.len() <= MAX_JSON_BYTES {
                j
            } else {
                Json::obj([("truncated", Json::from(true)), ("bytes", Json::from(text.len())), ("note", Json::from(format!("the {what} is over {MAX_JSON_BYTES} bytes as JSON; anim_get's summary lists its parts")))])
            }
        };
        if let Some(c) = clip {
            let Some(id) = set.id(c) else {
                return error("unknown_clip", format!("{source} has no clip '{c}' (clips: {})", set.clips().map(|(_, c)| c.name.as_str()).take(64).collect::<Vec<_>>().join(", ")));
            };
            return ToolOutput::text(Json::obj([("recipe", Json::from(source)), ("source", Json::from(if from_world("clip", c) { "world" } else { "recipe" })), ("clip", bounded(set.clip(id).to_json(), "clip"))]).to_string());
        }
        if let Some(g) = graph {
            let Some(gr) = set.graph(g) else {
                return error("unknown_graph", format!("{source} has no graph '{g}' (graphs: {})", set.graphs().map(|(n, _)| n).collect::<Vec<_>>().join(", ")));
            };
            return ToolOutput::text(Json::obj([("recipe", Json::from(source)), ("source", Json::from(if from_world("graph", g) { "world" } else { "recipe" })), ("graph", bounded(gr.source.clone(), "graph"))]).to_string());
        }
        let skel = &set.skeleton;
        let clips = Json::arr(set.clips().take(256).map(|(_, c)| {
            let mut events: Vec<&str> = c.events.iter().map(|e| e.name.as_str()).collect();
            events.dedup();
            events.truncate(16);
            Json::obj([
                ("name", Json::from(c.name.as_str())),
                ("duration", round(c.duration as f64, 4)),
                ("loop", Json::from(c.looping.name())),
                ("distance", round(c.distance as f64, 4)),
                ("events", Json::arr(events.into_iter().map(Json::from))),
                ("source", Json::from(if from_world("clip", &c.name) { "world" } else { "recipe" })),
            ])
        }));
        let graphs = Json::arr(set.graphs().map(|(n, g)| {
            let params = Json::arr(g.params.iter().map(|p| {
                let mut f = vec![("name", Json::from(p.name.as_str())), ("type", Json::from(p.kind.name()))];
                match &p.kind {
                    ParamKind::Float { min, max } => {
                        f.push(("min", Json::from(*min)));
                        f.push(("max", Json::from(*max)));
                    }
                    ParamKind::Enum(values) => f.push(("values", Json::arr(values.iter().map(|v| Json::from(v.as_str()))))),
                    _ => {}
                }
                if let Some(d) = &p.default {
                    f.push(("default", value_json(d)));
                }
                Json::obj(f)
            }));
            let layers = Json::arr(g.layers.iter().map(|l| {
                Json::obj([
                    ("name", Json::from(l.name.as_str())),
                    ("mode", Json::from(match l.mode {
                        specula_anim::LayerMode::Override => "override",
                        specula_anim::LayerMode::Additive => "additive",
                    })),
                    ("states", Json::arr(l.states.iter().map(|s| Json::from(s.name.as_str())))),
                    ("entry", Json::from(l.states[l.entry as usize].name.as_str())),
                    ("transitions", Json::from(l.transitions.len())),
                ])
            }));
            Json::obj([
                ("name", Json::from(n)),
                ("source", Json::from(if from_world("graph", n) { "world" } else { "recipe" })),
                ("params", params),
                ("layers", layers),
                ("ik", Json::arr(g.ik.iter().map(|k| Json::from(k.name.as_str())))),
            ])
        }));
        let mut out = Json::obj([
            ("recipe", Json::from(source)),
            ("bones", Json::from(skel.len())),
            ("bone_names", Json::arr(skel.names.iter().take(128).map(|n| Json::from(n.as_str())))),
            ("masks", Json::arr(set.mask_names().into_iter().map(Json::from))),
            ("clips", clips),
            ("graphs", graphs),
            ("assets", Json::arr(assets.entities.iter().map(|(p, id, v)| Json::obj([("path", Json::from(p.as_str())), ("id", Json::from(*id)), ("version", Json::from(*v))])))),
        ]);
        let mut problems = src.problems.clone();
        problems.extend(self.models.anim_asset_problems().iter().cloned());
        if !problems.is_empty() {
            out.set("problems", Json::arr(problems.into_iter().take(32).map(Json::from)));
        }
        ToolOutput::text(out.to_string())
    }

    #[allow(clippy::too_many_arguments)]
    fn anim_set(&mut self, source: &str, seed: Option<u64>, name: &str, what: SetWhat, expect_version: Option<u64>, w: Writer, tick: u64) -> ToolOutput {
        let kind = match &what {
            SetWhat::Clip(_) => "clip",
            SetWhat::Delete => {
                // Whichever exists (a clip or a graph of that name).
                let clip_path = format!("/anims/{}/clips/{name}", folder_of(source));
                if self.world.find_path(&clip_path).is_ok() {
                    "clip"
                } else {
                    "graph"
                }
            }
            _ => "graph",
        };
        let stem = folder_of(source);
        let folder = format!("/anims/{stem}/{}s", kind);
        let path = format!("{folder}/{name}");
        let existing = self.world.find_path(&path).ok();
        // Never another source's asset (two sources whose folders came out the same).
        if let Some(other) = existing.and_then(|id| self.world.get(id)).and_then(|e| eanim::asset_of(e).ok()).map(|a| a.source.to_string()).filter(|f| f != source) {
            return error("asset_conflict", format!("{path} holds the {kind} '{name}' for {other}, not {source}: move or delete it first"));
        }
        // The data to write.
        let data = match &what {
            SetWhat::Clip(j) | SetWhat::Graph(j) => Some(j.clone()),
            SetWhat::Patch(p) => {
                let base = match existing.and_then(|id| self.world.get(id)).and_then(|e| eanim::asset_of(e).ok().map(|a| a.data.clone())) {
                    Some(d) => d,
                    None => match self.anim_source(source, seed).ok().and_then(|s| s.set.graph(name).map(|g| g.source.clone())) {
                        Some(d) => d,
                        None => return error("unknown_graph", format!("no graph '{name}' for {source} to patch (give 'graph' to write a new one)")),
                    },
                };
                Some(merge_patch(&base, p))
            }
            SetWhat::Delete => None,
        };
        if data.is_none() && existing.is_none() {
            return error("not_found", format!("no world {kind} '{name}' for {source} at {path} (the recipe's own clips and graphs are in its files)"));
        }
        // Validate against the anim set it will join (the other assets included).
        let mut validated = "structure only: no built model uses this recipe yet (it is checked against the rig when one does)".to_string();
        let mut warnings: Vec<String> = Vec::new();
        let mut summary = Json::Null;
        if let Some(d) = &data {
            match self.anim_source(source, seed) {
                Ok(src) => {
                    let mut assets = self.library.lock().anim_assets_for(source).cloned().unwrap_or_default();
                    let list = if kind == "clip" { &mut assets.clips } else { &mut assets.graphs };
                    match list.iter_mut().find(|(n, _)| n == name) {
                        Some(entry) => entry.1 = d.clone(),
                        None => list.push((name.to_string(), d.clone())),
                    }
                    let base = match &src.built.anims {
                        Some(s) => Arc::clone(s),
                        None => match src.built.model.rig.as_ref().and_then(|r| specula_anim::Skeleton::from_rig(r).ok()) {
                            Some(skel) => Arc::new(AnimSet::new(skel)),
                            None => return error("not_rigged", format!("{source} has no rig: nothing to animate")),
                        },
                    };
                    let (set, problems) = base.with_overlay(&assets.clips, &assets.graphs);
                    if let Some(p) = problems.iter().find(|p| p.kind == kind && p.name == name) {
                        return anim_error(&p.error, &format!("{kind} '{name}' for {source}"));
                    }
                    warnings.extend(problems.iter().map(|p| format!("with this change, {} '{}' no longer binds: {}", p.kind, p.name, p.error)));
                    validated = format!("against the built anim set of {source} ({} bones)", set.skeleton.len());
                    summary = if kind == "clip" {
                        let c = set.clip(set.id(name).expect("added"));
                        Json::obj([("duration", round(c.duration as f64, 4)), ("loop", Json::from(c.looping.name())), ("tracks", Json::from(c.tracks.len())), ("events", Json::from(c.events.len())), ("distance", round(c.distance as f64, 4))])
                    } else {
                        let g = set.graph(name).expect("added");
                        Json::obj([
                            ("params", Json::arr(g.params.iter().map(|p| Json::from(p.name.as_str())))),
                            ("layers", Json::arr(g.layers.iter().map(|l| Json::obj([("name", Json::from(l.name.as_str())), ("states", Json::arr(l.states.iter().map(|s| Json::from(s.name.as_str()))))])))),
                        ])
                    };
                }
                Err(_) => {
                    // No build: check what can be checked without a skeleton.
                    let structural = if kind == "graph" {
                        AnimGraph::check_structure(d).map(|_| ())
                    } else if d.get("kind").and_then(Json::as_str).unwrap_or("clip") == "clip" {
                        let mut c = d.clone();
                        c.set("name", Json::from(name));
                        Clip::from_json(&c, "").map(|_| ())
                    } else {
                        Ok(())
                    };
                    if let Err(e) = structural {
                        return anim_error(&e, &format!("{kind} '{name}' for {source}"));
                    }
                }
            }
        }
        // The world change: parents as needed, then the asset entity.
        let mut ops = Vec::new();
        if let Some(d) = data {
            let mut parent = String::new();
            for seg in ["anims".to_string(), stem.clone(), format!("{kind}s")] {
                let p = format!("{parent}/{seg}");
                if self.world.find_path(&p).is_err() {
                    let mut g = SpawnSpec::new(Shape::Group);
                    g.name = Some(seg.clone());
                    g.parent = (!parent.is_empty()).then(|| EntityKey::Path(parent.clone()));
                    ops.push(Op::Spawn(g));
                }
                parent = p;
            }
            let asset = Json::obj([("for", Json::from(source)), ("kind", Json::from(kind)), ("data", d)]);
            match existing {
                Some(id) => {
                    let mut u = UpdateSpec { expect_version, ..UpdateSpec::default() };
                    u.props = Some(Json::obj([(ASSET_PROP, asset)]));
                    u.add_tags = vec![ASSET_TAG.into()];
                    ops.push(Op::Set(EntityKey::Id(id), u));
                }
                None => {
                    if expect_version.is_some() {
                        return error("version_conflict", format!("{path} doesn't exist yet, so it has no version to expect"));
                    }
                    let mut s = SpawnSpec::new(Shape::Group);
                    s.name = Some(name.to_string());
                    s.parent = Some(EntityKey::Path(folder.clone()));
                    s.tags.insert(ASSET_TAG.into());
                    s.props = Json::obj([(ASSET_PROP, asset)]);
                    ops.push(Op::Spawn(s));
                }
            }
        } else {
            ops.push(Op::Delete(EntityKey::Id(existing.expect("checked")), expect_version));
        }
        let by = w.name.to_string();
        let result = self.world.commit(&mut self.swarm, tick, w, Kind::Batch, crate::write_policy::Rule::World, |wd| wd.apply_batch(ops, &by).map_err(|(_, e)| e));
        let (results, seq) = match result {
            Ok(r) => r,
            Err(mut e) => {
                if e.code == "props_too_big" || e.message.contains("props") {
                    e.message.push_str(" (anim assets live in props, at most 16 KiB as JSON: write long keyframed clips as generator specs, or split them)");
                }
                return world_error(&e);
            }
        };
        // The assets reach the library (and every entity of the model) at once.
        self.models.refresh_anim_env(&self.library, &self.world, self.world_generation);
        let last = results.last();
        let (id, version) = match last {
            Some(OpResult::Spawned { id, .. }) => (*id, self.world.get(*id).map_or(0, |e| e.version)),
            Some(OpResult::Updated { id, version, .. }) => (*id, *version),
            Some(OpResult::Deleted { id, .. }) => (*id, 0),
            None => (0, 0),
        };
        let mut out = Json::obj([
            ("path", Json::from(path.as_str())),
            ("id", Json::from(id)),
            ("kind", Json::from(kind)),
            ("journal", Json::from(seq)),
            ("validated", Json::from(validated.as_str())),
        ]);
        if version > 0 {
            out.set("version", Json::from(version));
        } else {
            out.set("deleted", Json::from(true));
        }
        if !summary.is_null() {
            out.set(kind, summary);
        }
        if !warnings.is_empty() {
            out.set("warnings", Json::arr(warnings.into_iter().map(Json::from)));
        }
        ToolOutput::text(out.to_string())
    }

    fn anim_state(&mut self, key: &EntityKey, time_s: Option<f64>, window_s: f64) -> ToolOutput {
        let id = match self.world.resolve(key) {
            Ok(id) => id,
            Err(e) => return world_error(&e),
        };
        let e = self.world.get(id).expect("resolved").clone();
        let path = self.world.path_of(id);
        let Some(a) = e.anim.clone() else { return error("not_animated", format!("{path} has no anim (world_set it one: a clip name or {{graph, params}})")) };
        let t = time_s.unwrap_or_else(|| self.time_s());
        let set = crate::anim::anim_set_of(&self.world, &e);
        let mut out = Json::obj([("entity", Json::from(path.as_str())), ("time_s", round(t, 4))]);
        let Some(gp) = a.graph.as_deref() else {
            out.set("mode", Json::from("clip"));
            out.set("clip", Json::from(a.clip.as_str()));
            out.set("clip_time_s", round(a.clip_time(t), 4));
            out.set("speed", Json::from(a.speed));
            out.set("fade", round(a.fade_weight(t) as f64, 4));
            if let Some(f) = &a.from {
                out.set("from", Json::from(if f.graph.is_some() { "(a graph)" } else { f.clip.as_str() }));
            }
            if let Some(p) = models::anim_problem(&self.library.lock(), &e) {
                out.set("problems", Json::arr([Json::from(p)]));
            }
            return ToolOutput::text(out.to_string());
        };
        out.set("mode", Json::from("graph"));
        out.set("graph", Json::from(gp.graph.as_str()));
        out.set("speed", Json::from(a.speed));
        let Some(set) = set else {
            out.set("problems", Json::arr([Json::from("the model is still building (or has no anim set): the play isn't evaluated yet")]));
            return ToolOutput::text(out.to_string());
        };
        let Some(graph) = set.graph(&gp.graph) else {
            out.set("problems", Json::arr([Json::from(crate::anim::graph_problem(&set, &e, &a).unwrap_or_default())]));
            return ToolOutput::text(out.to_string());
        };
        let g = Graphed { set: &set, graph, scale: crate::anim::entity_scale(&e) };
        let timing = Timing { anchor: a.start.unwrap_or(0.0), speed: a.speed };
        let mut sc = Scratch::default();
        let layers = aplay::state_at(g, gp, timing, t, &mut sc);
        out.set(
            "layers",
            Json::arr(layers.iter().map(|l| {
                Json::obj([
                    ("layer", Json::from(l.layer.as_str())),
                    ("weight", round(l.weight as f64, 3)),
                    ("truncated", Json::from(l.truncated)),
                    (
                        "states",
                        Json::arr(l.stack.iter().map(|s| {
                            Json::obj([
                                ("state", Json::from(s.state.as_str())),
                                ("fade", round(s.fade as f64, 3)),
                                ("phase", round(s.phase, 4)),
                                ("rate_hz", round(s.rate, 4)),
                                ("clips", Json::arr(s.clips.iter().map(|(c, w)| Json::arr([Json::from(c.as_str()), round(*w as f64, 3)])))),
                            ])
                        })),
                    ),
                ])
            })),
        );
        // Parameters in effect.
        let params = Json::obj(graph.params.iter().map(|p| {
            let v = gp.param(&p.name).and_then(|v| p.accept(v).ok()).or_else(|| p.default.clone());
            (p.name.clone(), v.map_or(Json::Null, |v| value_json(&v)))
        }));
        out.set("params", params);
        let mut events = Vec::new();
        let dropped = aplay::events(g, gp, timing, t, t + window_s, &mut sc, &mut events);
        out.set(
            "events",
            Json::arr(events.iter().take(64).map(|ev| {
                let mut f = vec![("time_s", round(ev.time, 4)), ("layer", Json::from(ev.layer.as_str())), ("state", Json::from(ev.state.as_str())), ("name", Json::from(ev.name.as_str()))];
                if !ev.data.is_empty() {
                    f.push(("data", Json::from(ev.data.as_str())));
                }
                Json::obj(f)
            })),
        );
        if dropped || events.len() > 64 {
            out.set("events_truncated", Json::from(true));
        }
        let rm = aplay::root_motion(g, gp, timing, t, t + window_s, &mut sc);
        out.set("root_motion_m", v3(rm));
        let m = e.model();
        let world_rm = m.transform_point(Vec3::new(rm[0], rm[1], rm[2])) - m.transform_point(Vec3::ZERO);
        out.set("root_motion_world_m", v3([world_rm.x, world_rm.y, world_rm.z]));
        // What the IK did now (on the real ground).
        let mut player = GraphPlayer::new();
        player.report_ik = true;
        let ground = self.models.ground().cloned();
        let m = e.model();
        let c = &m.cols;
        let to_world = specula_anim::math::Affine { cols: [[c[0][0], c[0][1], c[0][2]], [c[1][0], c[1][1], c[1][2]], [c[2][0], c[2][1], c[2][2]]], t: [c[3][0], c[3][1], c[3][2]] };
        let around = Surroundings { to_world: Some(to_world), ground: ground.as_deref().map(|g| g as &dyn specula_anim::ik::Ground), external: None };
        player.evaluate(g, gp, timing, t, &around);
        out.set(
            "ik",
            Json::arr(player.ik.solvers.iter().map(|(n, w, feet)| {
                let mut f = vec![("name", Json::from(n.as_str())), ("weight", round(*w as f64, 3))];
                if let Some(r) = feet {
                    f.push(("pelvis_m", round(r.pelvis as f64, 4)));
                    f.push((
                        "feet",
                        Json::arr(r.legs[..r.count].iter().map(|l| {
                            Json::obj([
                                ("ground_m", l.ground.map_or(Json::Null, |g| round(g as f64, 4))),
                                ("offset_m", round(l.offset as f64, 4)),
                                ("miss_m", round(l.reach.miss as f64, 4)),
                            ])
                        })),
                    ));
                }
                if let Some(tb) = player.ik.two_bone.iter().find(|t| t.name == *n) {
                    f.push(("miss_m", round(tb.reach.miss as f64, 4)));
                    f.push(("stretch", round(tb.reach.stretch as f64, 4)));
                    f.push(("orient_err_deg", round(tb.orient_err_deg as f64, 3)));
                }
                if let Some(la) = player.ik.look_at.iter().find(|l| l.name == *n) {
                    f.push(("turned_deg", round(la.turned_deg as f64, 3)));
                    f.push(("residual_deg", round(la.residual_deg as f64, 3)));
                    if la.out_of_cone {
                        f.push(("out_of_cone", Json::from(true)));
                    }
                }
                Json::obj(f)
            })),
        );
        if ground.is_none() {
            out.set("ground", Json::from("none: no entity is tagged 'ground', so feet keep their animated height"));
        }
        let problems = aplay::bind_problems(graph, gp);
        if !problems.is_empty() {
            out.set("problems", Json::arr(problems.into_iter().map(Json::from)));
        }
        ToolOutput::text(out.to_string())
    }

    /// Reads, sets, or clears the presentation-only [`specula_anim::facial::FacialController`] on
    /// a rigged entity (zero World mutation, zero `world_hash` or replay drift).
    fn anim_expression(
        &mut self,
        key: &EntityKey,
        clear: bool,
        set: Option<specula_anim::facial::FacialParams>,
        blend_s: f32,
    ) -> ToolOutput {
        let id = match self.world.resolve(key) {
            Ok(id) => id,
            Err(e) => return world_error(&e),
        };
        let e = self.world.get(id).expect("resolved").clone();
        let path = self.world.path_of(id);
        let now_s = self.time_s();

        // Discover rig skeleton (from anim set or directly from the built model's rig) so
        // standalone rigged `homo_body` / `homo_head` entities work even without an `.anims.json`.
        let mut rig_skel: Option<(u64, Arc<specula_anim::Skeleton>)> = None;
        let mut tier_name = "unknown";
        if let Some(rm) = e.resolved_model() {
            let lib = self.library.lock();
            if let Some(built) = lib.built(rm.handle) {
                let skel_opt = built.anims.as_ref().map(|a| a.skeleton.clone()).or_else(|| {
                    built.model.rig.as_ref().and_then(|r| specula_anim::Skeleton::from_rig(r).ok())
                });
                if let Some(sk) = skel_opt {
                    let tier = specula_anim::facial::FaceBones::of(&sk).tier;
                    tier_name = match tier {
                        specula_anim::facial::RigTier::Full41 => "full_41",
                        specula_anim::facial::RigTier::Standard29 => "standard_29",
                        specula_anim::facial::RigTier::Jaw19 => "jaw_19",
                        specula_anim::facial::RigTier::Minimal => "minimal",
                    };
                    if built.anims.is_none() {
                        rig_skel = Some((built.id, Arc::new(sk)));
                    }
                }
            }
        }

        if clear {
            self.models.set_facial(id, None, None, now_s, 0.0);
            specula_core::trace_event!(&crate::trace_sink::ENGINE, Info, "anim.expression.clear", entity = path.as_str());
        } else if let Some(params) = set {
            let preset = params.preset.clone();
            let veracity = params.veracity.name();
            self.models.set_facial(id, rig_skel, Some(params), now_s, blend_s);
            specula_core::trace_event!(
                &crate::trace_sink::ENGINE,
                Info,
                "anim.expression.set",
                entity = path.as_str(),
                preset = preset.as_str(),
                veracity = veracity,
                blend_s = f64::from(blend_s),
                rig_tier = tier_name
            );
        }

        let current = self.models.get_facial(id);
        let live_lip_flap = if let Some(audio) = &self.audio {
            let spk = current.as_ref().and_then(|c| c.speaker_id.as_deref()).unwrap_or(e.name.as_str());
            audio.sample_lip_flap(spk).clamp(0.0, 1.0)
        } else {
            self.models.lip_flap_of(id)
        };
        let mut out = Json::obj([
            ("entity", Json::from(path.as_str())),
            ("presentation_only", Json::from(true)),
            ("active", Json::from(current.is_some())),
            ("rig_tier", Json::from(tier_name)),
            ("lip_flap", round(f64::from(live_lip_flap), 4)),
        ]);
        if let Some(p) = current {
            out.set("expression", p.to_json());
        }
        ToolOutput::text(out.to_string())
    }

    /// Declares or updates `parent_socket` and/or an [`crate::world::InteractionContract`] on an
    /// entity through `write_policy::Rule::World` (claim-checked, journaled, undoable).
    #[allow(clippy::too_many_arguments)]
    fn anim_interact(
        &mut self,
        key: &EntityKey,
        parent_socket: Option<SocketSpec>,
        contract: Option<ContractSpec>,
        replace: bool,
        expect_version: Option<u64>,
        w: Writer,
        tick: u64,
    ) -> ToolOutput {
        let id = match self.world.resolve(key) {
            Ok(id) => id,
            Err(e) => return world_error(&e),
        };
        let ent = self.world.get(id).expect("resolved").clone();
        let path = self.world.path_of(id);
        let world_scopes = self.swarm.world_scopes_of_key(w.session.unwrap_or(w.name)).to_vec();
        if !world_scopes.is_empty() {
            if let Err(e) = crate::authority::require_world_scope(&world_scopes, &path, "anim_interact") {
                return world_error(&e);
            }
        }

        let resolve_other = |target_key: &EntityKey, field: &str| -> Result<u64, ToolOutput> {
            let tid = self.world.resolve(target_key).map_err(|e| world_error(&e))?;
            if !world_scopes.is_empty() {
                let tpath = self.world.path_of(tid);
                crate::authority::require_world_scope(&world_scopes, &tpath, "anim_interact")
                    .map_err(|e| world_error(&e))?;
            }
            if tid == id {
                return Err(error("self_target", format!("{field} cannot target the same entity ({path})")));
            }
            Ok(tid)
        };

        let mut change = UpdateSpec { expect_version, ..UpdateSpec::default() };
        if let Some(sock_spec) = parent_socket {
            change.parent_socket = Some(match sock_spec {
                SocketSpec::Clear => None,
                SocketSpec::Set { target, landmark, offset_pos, offset_rot_deg } => {
                    let target_entity = match resolve_other(&target, "parent_socket.target_entity") {
                        Ok(tid) => tid,
                        Err(out) => return out,
                    };
                    let bind = crate::world::SocketBind { target_entity, landmark, offset_pos, offset_rot_deg };
                    if let Err(m) = bind.check() {
                        return error("invalid_argument", m);
                    }
                    Some(bind)
                }
            });
        }

        if let Some(c_spec) = contract {
            let resolved = match c_spec {
                ContractSpec::Gaze { target, target_landmark, weight, head_share, max_head_deg, eye_vergence } => {
                    let target_entity = match resolve_other(&target, "target_entity") {
                        Ok(tid) => tid,
                        Err(out) => return out,
                    };
                    crate::world::InteractionContract::Gaze {
                        target_entity,
                        target_landmark,
                        weight,
                        head_share,
                        max_head_deg,
                        eye_vergence,
                    }
                }
                ContractSpec::Grip { hand, target, target_landmark, grip_kind, grip_radius_m, grip_shape, thumb_oppose, pole_hint } => {
                    let target_entity = match resolve_other(&target, "target_entity") {
                        Ok(tid) => tid,
                        Err(out) => return out,
                    };
                    crate::world::InteractionContract::Grip {
                        hand,
                        target_entity,
                        target_landmark,
                        grip_kind,
                        grip_radius_m,
                        grip_shape,
                        thumb_oppose,
                        pole_hint,
                    }
                }
                ContractSpec::Mount { mount, seat_landmark, stirrup_l, stirrup_r, rein_l, rein_r, bounce_damping } => {
                    let mount_entity = match resolve_other(&mount, "mount_entity") {
                        Ok(tid) => tid,
                        Err(out) => return out,
                    };
                    crate::world::InteractionContract::Mount {
                        mount_entity,
                        seat_landmark,
                        stirrup_l,
                        stirrup_r,
                        rein_l,
                        rein_r,
                        bounce_damping,
                    }
                }
            };
            if let Err(m) = resolved.check() {
                return error("invalid_argument", m);
            }
            let mut list = ent.interactions.clone();
            if replace {
                let same_slot = |a: &crate::world::InteractionContract, b: &crate::world::InteractionContract| match (a, b) {
                    (crate::world::InteractionContract::Gaze { .. }, crate::world::InteractionContract::Gaze { .. }) => true,
                    (crate::world::InteractionContract::Grip { hand: h1, .. }, crate::world::InteractionContract::Grip { hand: h2, .. }) => h1 == h2,
                    (crate::world::InteractionContract::Mount { .. }, crate::world::InteractionContract::Mount { .. }) => true,
                    _ => false,
                };
                if let Some(slot) = list.iter_mut().find(|existing| same_slot(existing, &resolved)) {
                    *slot = resolved;
                } else {
                    list.push(resolved);
                }
            } else {
                list.push(resolved);
            }
            if list.len() > crate::world::MAX_ENTITY_INTERACTIONS {
                return error(
                    "limit",
                    format!(
                        "entity {path} would have {} interaction contracts; at most {}",
                        list.len(),
                        crate::world::MAX_ENTITY_INTERACTIONS
                    ),
                );
            }
            change.interactions = Some(list);
        }

        let by = w.name.to_owned();
        let res = self.world.commit(&mut self.swarm, tick, w, Kind::Set, crate::write_policy::Rule::World, |wd| {
            wd.update(&EntityKey::Id(id), change, &by).map(|e| e.version)
        });
        let (version, seq) = match res {
            Ok(r) => r,
            Err(e) => return world_error(&e),
        };
        let updated = self.world.get(id).expect("updated");
        specula_core::trace_event!(
            &crate::trace_sink::ENGINE,
            Info,
            "anim.interact.set",
            entity = path.as_str(),
            count = updated.interactions.len() as u64
        );
        let mut out = Json::obj([
            ("entity", Json::from(path.as_str())),
            ("id", Json::from(id)),
            ("version", Json::from(version)),
            ("journal", Json::from(seq)),
            (
                "interactions",
                Json::arr(updated.interactions.iter().map(crate::world::InteractionContract::to_json)),
            ),
        ]);
        if let Some(sock) = &updated.parent_socket {
            out.set("parent_socket", sock.to_json());
        }
        ToolOutput::text(out.to_string())
    }

    /// Clears `interactions` (all, or filtered by `kind`/`hand`) and/or `parent_socket` on an
    /// entity through `write_policy::Rule::World` (claim-checked, journaled, undoable).
    #[allow(clippy::too_many_arguments)]
    fn anim_interact_clear(
        &mut self,
        key: &EntityKey,
        kind: Option<&str>,
        hand: Option<specula_anim::interact::HandSide>,
        clear_socket: bool,
        expect_version: Option<u64>,
        w: Writer,
        tick: u64,
    ) -> ToolOutput {
        let id = match self.world.resolve(key) {
            Ok(id) => id,
            Err(e) => return world_error(&e),
        };
        let ent = self.world.get(id).expect("resolved").clone();
        let path = self.world.path_of(id);
        let world_scopes = self.swarm.world_scopes_of_key(w.session.unwrap_or(w.name)).to_vec();
        if !world_scopes.is_empty() {
            if let Err(e) = crate::authority::require_world_scope(&world_scopes, &path, "anim_interact_clear") {
                return world_error(&e);
            }
        }

        let before_n = ent.interactions.len();
        let had_socket = ent.parent_socket.is_some();
        let mut remaining = Vec::with_capacity(before_n);
        for c in &ent.interactions {
            let matches_filter = match (kind, hand) {
                (None, None) => true,
                (Some(k), None) => c.kind_name() == k,
                (None | Some("grip"), Some(h)) => {
                    matches!(c, crate::world::InteractionContract::Grip { hand: ch, .. } if *ch == h)
                }
                _ => false,
            };
            if !matches_filter {
                remaining.push(c.clone());
            }
        }
        let cleared_interactions = before_n - remaining.len();
        let cleared_socket = clear_socket && had_socket;

        let mut change = UpdateSpec { expect_version, ..UpdateSpec::default() };
        if cleared_interactions > 0 || (kind.is_none() && hand.is_none()) {
            change.interactions = Some(remaining);
        }
        if clear_socket {
            change.parent_socket = Some(None);
        }
        if change.is_empty() {
            return ToolOutput::text(
                Json::obj([
                    ("entity", Json::from(path.as_str())),
                    ("id", Json::from(id)),
                    ("version", Json::from(ent.version)),
                    ("cleared_interactions", Json::from(0)),
                    ("cleared_socket", Json::from(false)),
                    ("remaining", Json::from(ent.interactions.len())),
                ])
                .to_string(),
            );
        }

        let by = w.name.to_owned();
        let res = self.world.commit(&mut self.swarm, tick, w, Kind::Set, crate::write_policy::Rule::World, |wd| {
            wd.update(&EntityKey::Id(id), change, &by).map(|e| e.version)
        });
        let (version, seq) = match res {
            Ok(r) => r,
            Err(e) => return world_error(&e),
        };
        let updated = self.world.get(id).expect("updated");
        specula_core::trace_event!(
            &crate::trace_sink::ENGINE,
            Info,
            "anim.interact.clear",
            entity = path.as_str(),
            cleared = cleared_interactions as u64
        );
        ToolOutput::text(
            Json::obj([
                ("entity", Json::from(path.as_str())),
                ("id", Json::from(id)),
                ("version", Json::from(version)),
                ("journal", Json::from(seq)),
                ("cleared_interactions", Json::from(cleared_interactions)),
                ("cleared_socket", Json::from(cleared_socket)),
                ("remaining", Json::from(updated.interactions.len())),
            ])
            .to_string(),
        )
    }

    /// Renders one stage tile: `draws` (with `bones`) through `eye` → `target`, into `sheet`.
    #[allow(clippy::too_many_arguments)]
    fn film_tile(&mut self, eye: Vec3, target: Vec3, fov: f32, draws: &[DrawItem], bones: &[[f32; 16]], tile: u32, sheet: &mut [u8], sw: u32, x0: u32, y0: u32) -> Result<(), String> {
        let view_proj = (Mat4::perspective_vk_reverse_z(fov.to_radians(), 1.0, 0.05) * Mat4::look_at_rh(eye, target, Vec3::new(0.0, 1.0, 0.0))).to_cols_array();
        let target_id = self.offscreen_target(tile, tile)?;
        let srgb = |r: u8, g: u8, b: u8| [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0];
        let frame = FrameDesc {
            view_proj,
            clear_color: srgb(0x0b, 0x10, 0x20),
            draws,
            reverse_z: true,
            environment: stage(&self.world.env().light.shadow),
            lights: &[],
            time_s: 0.0,
            overlay: &[],
            draws_2d: &[],
            bones,
            effects: Default::default(),
            gi: Default::default(),
            terrains: &[],
            text: Default::default(),
            ..Default::default()
        };
        self.gpu.render(target_id, &frame).map_err(|e| capture::gpu_failure("render", &e, self.windowed))?;
        let px = self.gpu.read_rgba8(target_id).map_err(|e| capture::gpu_failure("readback", &e, self.windowed))?;
        film::blit(sheet, sw, x0, y0, &px, tile, tile);
        Ok(())
    }

    /// The feet IK on the world's ground at each of `times`: per foot the ground under it, how
    /// high the ankle stands over it after the IK, and how high the animation had it over its
    /// own ground; the check (`feet_on_ground`) is the largest difference against the rules'
    /// `contact_m` (a foot the IK couldn't put where the animation meant it). `None` for an
    /// entity without a graph play with feet IK.
    fn feet_in_world(&mut self, e: &crate::world::Entity, times: &[f64]) -> Option<Json> {
        let a = e.anim.as_ref()?;
        let gp = a.graph.as_deref()?;
        let set = crate::anim::anim_set_of(&self.world, e)?;
        let graph = set.graph(&gp.graph)?;
        let feet = graph.ik.iter().find_map(|k| match &k.solver {
            specula_anim::graph::Solver::Feet(f) => Some(f.clone()),
            _ => None,
        })?;
        let source = e.resolved_model().and_then(|r| self.library.lock().handle_spec(r.handle).map(|s| s.recipe.to_string()));
        let contact = source.and_then(|s| self.motion_rules(&s).ok()).map_or(MotionRules::default().contact_m, |r| r.contact_m);
        let g = Graphed { set: &set, graph, scale: crate::anim::entity_scale(e) };
        let timing = Timing { anchor: a.start.unwrap_or(0.0), speed: a.speed };
        let ground = self.models.ground().cloned();
        let m = e.model();
        let c = &m.cols;
        let to_world = specula_anim::math::Affine { cols: [[c[0][0], c[0][1], c[0][2]], [c[1][0], c[1][1], c[1][2]], [c[2][0], c[2][1], c[2][2]]], t: [c[3][0], c[3][1], c[3][2]] };
        let around = Surroundings { to_world: Some(to_world), ground: ground.as_deref().map(|g| g as &dyn specula_anim::ik::Ground), external: None };
        let (mut planted, mut free) = (GraphPlayer::new(), GraphPlayer::new());
        planted.report_ik = true;
        let mut frames = Vec::new();
        let (mut worst, mut worst_at, mut worst_leg) = (0.0f32, times.first().copied().unwrap_or(0.0), 0usize);
        for &t in times {
            planted.evaluate(g, gp, timing, t, &around);
            free.evaluate(g, gp, timing, t, &Surroundings { to_world: Some(to_world), ground: None, external: None });
            let Some(r) = planted.ik.solvers.iter().find_map(|(_, _, f)| *f) else { continue };
            let mut legs = Vec::new();
            for (i, leg) in feet.legs.iter().enumerate().take(r.count) {
                let res = r.legs[i];
                let after = to_world.apply_point(planted.model()[leg.end].t);
                let before = free.model()[leg.end].t;
                let meant = to_world.apply_point(before)[1] - to_world.apply_point([before[0], 0.0, before[2]])[1];
                let mut f = vec![("ground_m", res.ground.map_or(Json::Null, |g| round(g as f64, 4))), ("offset_m", round(res.offset as f64, 4)), ("miss_m", round(res.reach.miss as f64, 4))];
                if let Some(gh) = res.ground {
                    let stands = after[1] - gh;
                    f.push(("ankle_over_ground_m", round(stands as f64, 4)));
                    f.push(("animated_over_ground_m", round(meant as f64, 4)));
                    let err = (stands - meant).abs();
                    if err > worst {
                        (worst, worst_at, worst_leg) = (err, t, i);
                    }
                }
                legs.push(Json::obj(f));
            }
            frames.push(Json::obj([("time_s", round(t, 4)), ("pelvis_m", round(r.pelvis as f64, 4)), ("feet", Json::Arr(legs))]));
        }
        let passed = worst <= contact;
        Some(Json::obj([
            ("frames", Json::Arr(frames)),
            ("ground", Json::from(if ground.is_some() { "the world's ground entities" } else { "none (no entity is tagged 'ground'): feet keep their animated height" })),
            (
                "check",
                Json::obj([
                    ("check", Json::from("feet_on_ground")),
                    ("value", round(worst as f64 * 100.0, 3)),
                    ("limit", round(contact as f64 * 100.0, 3)),
                    ("unit", Json::from("cm")),
                    ("passed", Json::from(passed)),
                    ("at_s", round(worst_at, 4)),
                    ("leg", Json::from(worst_leg)),
                ]),
            ),
        ]))
    }
}

/// A tile size that keeps a sheet of `cols × rows` tiles (each row with a `label_h` strip under
/// it) within [`MAX_SHEET_PX`] on both sides.
fn fit_tile(tile: u32, cols: u32, rows: u32, label_h: u32) -> u32 {
    tile.min(MAX_SHEET_PX / cols.max(1)).min((MAX_SHEET_PX / rows.max(1)).saturating_sub(label_h)).max(16)
}

/// "CHECKS OK", with what the rules exempted and what the subject skipped.
fn ok_verdict(exempt: &[String], skipped: &[String]) -> String {
    let mut parts = Vec::new();
    if !exempt.is_empty() {
        parts.push(format!("EXEMPT: {}", exempt.join(", ")));
    }
    if !skipped.is_empty() {
        parts.push(format!("SKIPPED: {}", skipped.join(", ")));
    }
    if parts.is_empty() {
        "CHECKS OK".to_string()
    } else {
        format!("CHECKS OK ({})", parts.join("; "))
    }
}

/// A row's verdict label: what failed, or "checks ok" with what the rules exempted.
fn verdict_of(r: &Report) -> String {
    if r.passed() {
        ok_verdict(&r.exemptions(), &r.skipped_checks())
    } else {
        r.failures().take(3).map(|c| format!("FAIL {} {:.1}{}", c.check, c.value, c.unit)).collect::<Vec<_>>().join("  ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_validates_and_definitions_are_well_formed() {
        let ok = |name: &str, a: &str| parse(name, &Json::parse(a).unwrap()).expect("an anim tool").unwrap_or_else(|e| panic!("{name} {a}: {e}"));
        let bad = |name: &str, a: &str| parse(name, &Json::parse(a).unwrap()).expect("an anim tool").err().unwrap_or_else(|| panic!("{name} {a} should fail"));
        assert!(matches!(ok("anim_get", r#"{"recipe": "recipes/shambler.json"}"#), AnimCall::Get { .. }));
        assert!(bad("anim_get", r#"{}"#).contains("recipe"));
        assert!(bad("anim_get", r#"{"recipe": "../x.json"}"#).contains("assets root"));
        assert!(matches!(ok("anim_set", r#"{"recipe": "r.json", "name": "wave", "clip": {"kind": "pose", "pose": {}}}"#), AnimCall::Set { what: SetWhat::Clip(_), .. }));
        assert!(bad("anim_set", r#"{"recipe": "r.json", "name": "wave", "clip": {}, "graph": {}}"#).contains("exactly one"));
        assert!(bad("anim_set", r#"{"recipe": "r.json", "name": "9lives", "delete": true}"#).contains("identifier"));
        assert!(matches!(ok("anim_state", r#"{"path": "/live/x", "window_s": 3}"#), AnimCall::State { .. }));
        assert!(bad("anim_state", r#"{"path": "/x", "window_s": 99}"#).contains("window_s"));
        assert!(bad("anim_check", r#"{"recipe": "r.json", "id": 3}"#).contains("not both"));
        assert!(matches!(ok("anim_check", r#"{"recipe": "r.json", "states": ["idle", {"state": "move", "params": {"speed": 1}}], "transitions": [{"from": {"act": "idle"}, "to": {"act": "move"}}]}"#), AnimCall::Check { .. }));
        assert!(bad("anim_check", r#"{"recipe": "r.json", "transitions": [{"from": {}}]}"#).contains("to"));
        assert!(matches!(ok("anim_filmstrip", r#"{"recipe": "r.json", "rows": [{"clip": "walk"}, {"state": "move"}, {"transition": {"from": {}, "to": {}}}], "frames": 6}"#), AnimCall::Filmstrip { .. }));
        assert!(bad("anim_filmstrip", r#"{"id": 4, "rows": [{"clip": "walk"}]}"#).contains("own play"));
        assert!(bad("anim_filmstrip", r#"{"recipe": "r.json", "frames": 40}"#).contains("frames"));
        assert!(parse("world_spawn", &Json::Null).is_none());
        for d in definitions() {
            assert!(d.name.len() <= 64 && d.name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'), "{}", d.name);
            assert!(d.description.len() > 80, "{} is documented", d.name);
            assert_eq!(d.input_schema.get("type"), Some(&Json::from("object")));
        }
        let anim_set = definitions().into_iter().find(|d| d.name == "anim_set").expect("anim_set");
        assert!(anim_set.description.contains("stride [m per full cycle"), "anim_set documents gait.stride");
        assert!(anim_set.description.contains("required: kind, duration"), "anim_set lists gait required fields");
        let clip_desc = anim_set.input_schema.get("properties").and_then(|p| p.get("clip")).and_then(|c| c.get("description")).and_then(Json::as_str).unwrap_or("");
        assert!(clip_desc.contains("\"stride\":1.2"), "anim_set clip schema shows runnable gait example");
    }

    /// Review round 1, finding 6: sheets went up to 5120 x 4080 px.
    #[test]
    fn sheets_stay_within_the_sight_cap() {
        let label_h = 2 * film::CHAR_H + 6;
        for (tile, cols, rows) in [(320u32, 16u32, 12u32), (320, 16, 3), (320, 2, 12), (64, 16, 12), (160, 8, 7)] {
            let t = fit_tile(tile, cols, rows, label_h);
            assert!(t <= tile && cols * t <= MAX_SHEET_PX && rows * (t + label_h) <= MAX_SHEET_PX, "{tile} {cols}x{rows}: {t}");
        }
        assert_eq!(fit_tile(160, 8, 7, label_h), 160, "small sheets keep their tile");
        assert!(MAX_ROWS * MAX_FRAMES as usize > MAX_RENDERS, "the render cap binds");
    }

    #[test]
    fn verdicts_name_exemptions() {
        let c = |exempt: bool, passed: bool| specula_anim::checks::Check { check: "ground_penetration", subject: "s".into(), value: 9.0, limit: 3.0, unit: "cm", passed, exempt, at_s: None, bone: None, detail: Vec::new() };
        assert_eq!(verdict_of(&Report { checks: vec![c(false, true)], notes: Vec::new(), ..Default::default() }), "CHECKS OK");
        assert_eq!(verdict_of(&Report { checks: vec![c(true, true)], notes: Vec::new(), ..Default::default() }), "CHECKS OK (EXEMPT: ground_penetration)");
        assert!(verdict_of(&Report { checks: vec![c(false, false)], notes: Vec::new(), ..Default::default() }).starts_with("FAIL ground_penetration 9.0cm"));
        let skipped = Report { checks: vec![c(true, true)], skipped: vec!["foot_sliding: off its feet".into()], ..Default::default() };
        assert_eq!(verdict_of(&skipped), "CHECKS OK (EXEMPT: ground_penetration; SKIPPED: foot_sliding)");
    }

    #[test]
    fn merge_patches_and_stems() {
        let a = Json::parse(r#"{"states": {"idle": "idle", "move": "walk"}, "entry": "idle"}"#).unwrap();
        let p = Json::parse(r#"{"states": {"move": "run", "idle": null}, "entry": "move"}"#).unwrap();
        assert_eq!(merge_patch(&a, &p), Json::parse(r#"{"states": {"move": "run"}, "entry": "move"}"#).unwrap());
        assert_eq!(stem_of("recipes/shambler.json"), "shambler");
        assert_eq!(stem_of("models/hero.glb"), "hero");
        assert_eq!(stem_of("a b/odd name!.json"), "odd_name_");
        // Review round 1, finding 7: asset folders come from the whole source path.
        assert_eq!(folder_of("recipes/shambler.json"), "recipes:shambler.json");
        assert_ne!(folder_of("recipes/shambler.json"), folder_of("models/shambler.glb"));
        assert_ne!(folder_of("a/shambler.json"), folder_of("b/shambler.json"));
        let long = format!("{}/x.json", "d".repeat(300));
        assert!(folder_of(&long).chars().count() <= crate::world::MAX_NAME_CHARS && folder_of(&long).ends_with("x.json"));
        assert!(crate::world::validate_name(&folder_of("a\\b/ c.json ")).is_ok());
    }

    #[test]
    fn anim_tools_accept_optional_seed_and_reject_invalid_combinations() {
        let ok = |name: &str, a: &str| parse(name, &Json::parse(a).unwrap()).expect("anim tool").unwrap_or_else(|e| panic!("{name} {a}: {e}"));
        let bad = |name: &str, a: &str| parse(name, &Json::parse(a).unwrap()).expect("anim tool").err().unwrap_or_else(|| panic!("{name} {a} should fail"));
        assert!(matches!(ok("anim_get", r#"{"recipe": "models/grey_wolf.kind.json", "seed": 7}"#), AnimCall::Get { seed: Some(7), .. }));
        assert!(matches!(ok("anim_get", r#"{"recipe": "models/grey_wolf.kind.json"}"#), AnimCall::Get { seed: None, .. }));
        assert!(matches!(ok("anim_check", r#"{"recipe": "models/grey_wolf.kind.json", "seed": 7}"#), AnimCall::Check { seed: Some(7), .. }));
        assert!(matches!(ok("anim_check", r#"{"recipe": "models/grey_wolf.kind.json"}"#), AnimCall::Check { seed: None, .. }));
        assert!(matches!(ok("anim_set", r#"{"recipe": "models/grey_wolf.kind.json", "seed": 7, "name": "pose1", "clip": {"kind": "pose", "pose": {}}}"#), AnimCall::Set { seed: Some(7), .. }));
        assert!(matches!(ok("anim_filmstrip", r#"{"recipe": "models/grey_wolf.kind.json", "seed": 7}"#), AnimCall::Filmstrip { seed: Some(7), .. }));
        assert!(matches!(ok("anim_filmstrip", r#"{"recipe": "models/grey_wolf.kind.json"}"#), AnimCall::Filmstrip { seed: None, .. }));
        assert!(bad("anim_get", r#"{"recipe": "r.json", "seed": 1000001}"#).contains("seed"));
        assert!(bad("anim_check", r#"{"id": 3, "seed": 7}"#).contains("seed"));
        assert!(bad("anim_filmstrip", r#"{"recipe": "r.json", "seed": 1000001}"#).contains("seed"));
        assert!(bad("anim_filmstrip", r#"{"id": 3, "seed": 7}"#).contains("seed"));
        let film_def = definitions().into_iter().find(|d| d.name == "anim_filmstrip").expect("anim_filmstrip");
        assert!(film_def.input_schema.get("properties").and_then(|p| p.get("seed")).is_some(), "anim_filmstrip schema must expose seed");
    }

    #[test]
    fn anim_set_clip_schema_is_structured_and_bounded() {
        let mut defs = definitions();
        crate::bounds::add_to_schemas(&mut defs);
        let anim_set = defs.into_iter().find(|d| d.name == "anim_set").expect("anim_set");
        assert!(anim_set.description.len() < 2048, "anim_set description trimmed from prose blob: {} bytes", anim_set.description.len());
        let clip = anim_set.input_schema.get("properties").and_then(|p| p.get("clip")).expect("clip property");
        assert_eq!(clip.get("type").and_then(Json::as_str), Some("object"));
        let props = clip.get("properties").expect("structured clip.properties");
        let kind_enum: Vec<&str> = props
            .get("kind")
            .and_then(|k| k.get("enum"))
            .and_then(Json::as_array)
            .expect("kind enum")
            .iter()
            .filter_map(Json::as_str)
            .collect();
        for &k in specula_anim::gen::KINDS {
            assert!(kind_enum.contains(&k), "missing generator kind '{k}' from clip.properties.kind.enum");
        }
        assert!(kind_enum.contains(&"clip"), "keyed clip kind listed");
        for field in [
            "duration", "loop", "rate", "distance", "tracks", "events", "wobble",
            "body", "pelvis", "spine", "head", "legs", "arms", "stride", "froude", "stride_law", "hip_height", "pattern", "style", "duty", "duties", "foot_posture",
            "mode", "wavelength", "amplitude", "fins",
            "wings", "mass_kg", "wingspan", "wing_area", "stroke", "recovery", "fold", "bank", "pitch", "dihedral",
            "preset", "intensity", "onset", "release", "gaze", "jaw_deg", "syllables",
            "wheels", "steer", "rotors", "joints", "pistons",
            "bob", "drift", "bones", "chain", "source", "stiffness", "damping", "gravity",
            "pose", "windup", "strike", "hold", "event", "windup_pose", "strike_pose", "keys", "interp", "height", "reach", "attack", "frequency", "deg", "scale", "breaths",
        ] {
            assert!(props.get(field).is_some(), "missing structured clip property '{field}'");
        }
        let leg_props = props.get("legs").and_then(|l| l.get("items")).and_then(|i| i.get("properties")).expect("legs.items.properties");
        for lf in ["coxa", "thigh", "shin", "metapodial", "foot", "phase", "duty", "lift", "foot_pitch", "z", "ankle_y", "foot_posture"] {
            assert!(leg_props.get(lf).is_some(), "missing legs[] property '{lf}'");
        }
        let wobble_props = props.get("wobble").and_then(|w| w.get("items")).and_then(|i| i.get("properties")).expect("wobble.items.properties");
        for wf in ["bone", "axis", "deg", "scale", "cycles", "phase"] {
            assert!(wobble_props.get(wf).is_some(), "missing wobble[] property '{wf}'");
        }
        // Representative calls across generator kinds pass bounds checking cleanly.
        for sample in [
            r#"{"recipe": "r.json", "name": "walk", "clip": {"kind": "gait", "duration": 1.0, "stride": 1.2, "body": "auto"}}"#,
            r#"{"recipe": "r.json", "name": "walk_el", "clip": {"kind": "gait", "froude": 0.15, "stride_law": "elephant", "hip_height": 1.4, "legs": [{"coxa": "c0", "thigh": "t0", "shin": "s0", "foot": "f0", "phase": 0.0, "duty": 0.72, "z": 0.1, "ankle_y": 0.05, "foot_posture": "digitigrade"}], "wobble": [{"bone": "head", "axis": "y", "scale": 0.05, "cycles": 1}]}}"#,
            r#"{"recipe": "r.json", "name": "smile", "clip": {"kind": "expression", "preset": "happy", "duration": 1.0, "intensity": 0.9, "gaze": [10, 0]}}"#,
            r#"{"recipe": "r.json", "name": "spin", "clip": {"kind": "mechanism", "duration": 1.0, "rotors": [{"bone": "blade", "axis": "y", "turns": 4}]}}"#,
            r#"{"recipe": "r.json", "name": "soar", "clip": {"kind": "glide", "duration": 2.0, "wings": [{"upper": "wing_l"}], "bank": 15}}"#,
            r#"{"recipe": "r.json", "name": "swim", "clip": {"kind": "undulate", "duration": 1.2, "mode": "carangiform", "chain": ["spine_0", "spine_1", "tail"]}}"#,
            r#"{"recipe": "r.json", "name": "float", "clip": {"kind": "hover", "duration": 2.0, "chain": {"bones": ["tail_0", "tail_1"], "deg": 12}}}"#,
        ] {
            let v = Json::parse(sample).unwrap();
            crate::bounds::check_args(&anim_set, &v).unwrap_or_else(|e| panic!("sample rejected by bounds: {sample}: {}", e.message));
        }
    }

    #[test]
    fn seeded_anim_lookup_hits_cached_model_without_cache_miss() {
        let dir = std::env::temp_dir().join(format!("specula-anim-seed-cache-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("models")).unwrap();
        std::fs::write(dir.join("style.json"), crate::models::MINIMAL_STYLE_HINT).unwrap();
        let wolf = specula_exemplaria::library::entry("grey_wolf").expect("grey_wolf").text;
        std::fs::write(dir.join("models/grey_wolf.kind.json"), wolf).unwrap();

        // Pure CPU Library check (runs even without Vulkan): seed 7 hits cache directly, while
        // default seed (None) has its own independent cache slot.
        let mut lib = crate::models::Library::new(&dir, None);
        let spec7 = crate::world::ModelSpec { seed: Some(7), ..crate::world::ModelSpec::new("models/grey_wolf.kind.json") };
        let spec_default = crate::world::ModelSpec::new("models/grey_wolf.kind.json");
        let started = std::time::Instant::now();
        let built7 = loop {
            match lib.request(&spec7).unwrap() {
                crate::models::BuildRequest::Ready(b, _) => break b,
                crate::models::BuildRequest::Pending(_) => {
                    assert!(started.elapsed() < specula_core::HANG_BOUND, "seeded build timed out");
                    let _ = lib.finish(Some(std::time::Duration::from_millis(50)));
                }
            }
        };
        // Immediate follow-up with seed=7 hits the cached build with zero Pending cache-miss.
        let hit7 = lib.request_known(&spec7).expect("known recipe").unwrap();
        match hit7 {
            crate::models::BuildRequest::Ready(b, cached) => {
                assert!(cached && b.id == built7.id, "seed 7 must hit cached build directly");
            }
            crate::models::BuildRequest::Pending(_) => panic!("spurious model_building cache-miss for seed 7"),
        }
        // Default seed (None) parity: builds independently without colliding with seed 7.
        let started = std::time::Instant::now();
        let built_default = loop {
            match lib.request(&spec_default).unwrap() {
                crate::models::BuildRequest::Ready(b, _) => break b,
                crate::models::BuildRequest::Pending(_) => {
                    assert!(started.elapsed() < specula_core::HANG_BOUND, "default-seed build timed out");
                    let _ = lib.finish(Some(std::time::Duration::from_millis(50)));
                }
            }
        };
        assert_ne!(built7.id, built_default.id, "seed 7 and default seed keep distinct cached builds");
        assert_eq!(lib.handle_for_source_seed("models/grey_wolf.kind.json", Some(7)), None);

        // Full Engine anim_get / anim_check / anim_set round-trip when Vulkan is available.
        if specula_gpu::is_available() {
            if let Ok(gpu) = specula_gpu::Gpu::new(&specula_gpu::GpuOptions { validation: specula_gpu::Validation::Auto, ..Default::default() }) {
                let mut e = Engine::new(gpu, &dir.join("captures"), crate::models::Library::new(&dir, None)).expect("engine");
                // Pre-build seed 7 only (no entity spawned, default seed NOT built).
                let started = std::time::Instant::now();
                loop {
                    let ready = {
                        let mut l = e.library.lock();
                        let r = l.request(&spec7).unwrap();
                        if matches!(r, crate::models::BuildRequest::Pending(_)) {
                            let _ = l.finish(Some(std::time::Duration::from_millis(50)));
                        }
                        matches!(r, crate::models::BuildRequest::Ready(_, _))
                    };
                    if ready {
                        break;
                    }
                    assert!(started.elapsed() < specula_core::HANG_BOUND, "engine seed-7 build timed out");
                }
                let get7 = e.anim_get("models/grey_wolf.kind.json", Some(7), None, None);
                assert!(!get7.is_error, "anim_get with seed=7 must hit cache: {:?}", get7.content);
                let check7 = anim_steps::CheckJob::new(&mut e, Some("models/grey_wolf.kind.json".into()), Some(7), None, "creature", None, None, Vec::new(), None, 40);
                assert!(check7.is_ok(), "anim_check with seed=7 must hit cache with zero model_building");
                let session = crate::editor_engine::window_session();
                let film7 = anim_steps::FilmJob::new(&mut e, "models/grey_wolf.kind.json", Some(7), "creature", Vec::new(), 4, 64, None, false, &session, 0);
                assert!(film7.is_ok(), "anim_filmstrip with seed=7 must hit cache with zero model_building");
                // Without seed (None), default-seed build was never triggered so it cleanly starts pending.
                let miss_default = e.anim_get("models/grey_wolf.kind.json", None, None, None);
                assert!(miss_default.is_error && format!("{:?}", miss_default.content).contains("model_building"), "default seed stays independent: {:?}", miss_default.content);
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Follow-up #1 (ROADMAP.md:876): the first `anim_get` of an uncached rigged model prepares
    /// its recipe on the caller's thread (`Tools::send` -> `SharedLibrary::prepare_specs`), so
    /// `anim_source` hits `request_known` with zero engine-thread disk reads.
    #[test]
    fn first_anim_get_of_uncached_rigged_model_performs_zero_engine_thread_disk_reads() {
        let dir = std::env::temp_dir().join(format!("specula-anim-no-engine-disk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("models")).unwrap();
        std::fs::write(dir.join("style.json"), crate::models::MINIMAL_STYLE_HINT).unwrap();
        let wolf = specula_exemplaria::library::entry("grey_wolf").expect("grey_wolf").text;
        std::fs::write(dir.join("models/grey_wolf.kind.json"), wolf).unwrap();

        let shared = Arc::new(crate::models::SharedLibrary::new(crate::models::Library::new(&dir, None)));
        let (tx, rx) = std::sync::mpsc::channel::<crate::tools::Request>();
        let tools = Arc::new(crate::tools::Tools::new(tx, Vec::new()).with_library(Arc::clone(&shared)));
        let engine_tid = std::thread::current().id();
        let engine_reads = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let caller_reads = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let (er, cr) = (Arc::clone(&engine_reads), Arc::clone(&caller_reads));
        let _watch = crate::models::watch_disk_reads(&dir, move || {
            if std::thread::current().id() == engine_tid {
                er.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            } else {
                cr.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
        });
        let session = specula_protocol::SessionInfo { id: "caller".into(), client_name: "test".into(), client_version: "1".into(), protocol_version: "1".into(), auth: Default::default() };
        let (t, s) = (Arc::clone(&tools), session.clone());
        let args = Json::parse(r#"{"recipe":"models/grey_wolf.kind.json"}"#).unwrap();
        let caller = std::thread::spawn(move || specula_protocol::ToolHandler::call(&*t, &s, "anim_get", &args));
        let req = rx.recv_timeout(std::time::Duration::from_secs(60)).expect("engine receives anim_get");
        let crate::tools::Command::Anim(AnimCall::Get { source, seed, .. }) = req.command else { panic!("expected AnimCall::Get") };
        let mut spec = crate::world::ModelSpec::new(&source);
        spec.seed = seed;
        // `request_known` must answer without falling back to `library.request`!
        let known = shared.lock().request_known(&spec).expect("caller-prepared rigged model must hit request_known");
        assert!(known.is_ok(), "unexpected error: {:?}", known.err());
        let _ = req.reply.send(ToolOutput::text("{}"));
        let out = caller.join().unwrap();
        assert!(!out.is_error, "{out:?}");
        assert_eq!(engine_reads.load(std::sync::atomic::Ordering::Relaxed), 0, "engine thread read disk on first anim_get");
        assert!(caller_reads.load(std::sync::atomic::Ordering::Relaxed) > 0, "caller thread prepared the uncached model");

        // Also test a missing model through `anim_get`: `request_known` answers with the prepared
        // error instead of falling back to a synchronous engine-thread folder scan.
        let (t, s) = (Arc::clone(&tools), session);
        let missing_args = Json::parse(r#"{"recipe":"models/does_not_exist.json"}"#).unwrap();
        let caller = std::thread::spawn(move || specula_protocol::ToolHandler::call(&*t, &s, "anim_get", &missing_args));
        let req = rx.recv_timeout(std::time::Duration::from_secs(60)).expect("engine receives missing anim_get");
        let crate::tools::Command::Anim(AnimCall::Get { source, seed, .. }) = req.command else { panic!("expected AnimCall::Get") };
        let mut spec = crate::world::ModelSpec::new(&source);
        spec.seed = seed;
        let known = shared.lock().request_known(&spec).expect("caller-prepared missing model must not fall back to disk");
        assert_eq!(known.err().map(|e| e.code), Some("recipe_not_found"));
        let _ = req.reply.send(ToolOutput::text("{}"));
        let _ = caller.join().unwrap();
        assert_eq!(engine_reads.load(std::sync::atomic::Ordering::Relaxed), 0, "engine thread read disk on missing anim_get");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn anim_expression_parses_passes_bounds_and_preserves_world_hash() {
        // 1. Parse get / set / clear and reject invalid combinations.
        let get_call = parse("anim_expression", &Json::parse(r#"{"path":"/npc"}"#).unwrap()).unwrap().unwrap();
        assert!(matches!(get_call, AnimCall::Expression { clear: false, set: None, .. }));

        let set_args = Json::parse(
            r#"{"path":"/npc","preset":"happy","veracity":"deceptive","concealed_emotion":"contempt","tell_intensity":0.85,"temperament":"animated","au_overrides":{"au14_l":0.6},"speaker_id":"warden","blend_s":0.4,"seed":7}"#,
        )
        .unwrap();
        let set_call = parse("anim_expression", &set_args).unwrap().unwrap();
        let AnimCall::Expression { clear: false, set: Some(params), blend_s, .. } = set_call else {
            panic!("expected set expression");
        };
        assert_eq!(params.preset, "happy");
        assert_eq!(params.veracity, specula_anim::facial::Veracity::Deceptive);
        assert_eq!(params.concealed_emotion.as_deref(), Some("contempt"));
        assert_eq!(params.speaker_id.as_deref(), Some("warden"));
        assert!((blend_s - 0.4).abs() < 1e-4);

        let clear_call = parse("anim_expression", &Json::parse(r#"{"path":"/npc","clear":true}"#).unwrap()).unwrap().unwrap();
        assert!(matches!(clear_call, AnimCall::Expression { clear: true, set: None, .. }));

        assert!(parse("anim_expression", &Json::parse(r#"{"path":"/npc","clear":true,"preset":"sad"}"#).unwrap()).unwrap().is_err());

        // 2. Tool schema bounds check passes cleanly.
        let def = definitions().into_iter().find(|d| d.name == "anim_expression").expect("anim_expression def");
        assert!(crate::bounds::check_args(&def, &set_args).is_ok());

        // 3. Presentation-only FacialController updates NEVER mutate World or world_hash!
        let mut world = crate::world::World::default();
        let mut spec = SpawnSpec::model(crate::world::ModelSpec::new("recipes/woman.json"));
        spec.name = Some("npc".into());
        let id = world.spawn(spec, "t").unwrap().id;
        let hash_before = world.state_hash();
        let models = crate::models::GpuModels::default();
        models.set_facial(id, None, Some(params.clone()), 1.0, 0.4);
        assert!(models.has_facial(id));
        assert_eq!(models.get_facial(id).unwrap().preset, "happy");
        assert_eq!(models.facial_speakers(), vec![(id, Some("warden".to_string()))]);
        let mut flaps = std::collections::BTreeMap::new();
        flaps.insert(id, 0.72);
        models.set_lip_flaps(flaps);
        assert!((models.lip_flap_of(id) - 0.72).abs() < 1e-5);
        models.set_facial(id, None, None, 2.0, 0.0);
        assert!(!models.has_facial(id));
        assert_eq!(world.state_hash(), hash_before, "presentation facial controller must produce ZERO world_hash drift");
    }

    #[test]
    fn anim_interact_and_interact_check_parse_and_pass_bounds() {
        let ok = |name: &str, a: &str| {
            let v = Json::parse(a).unwrap();
            let def = definitions().into_iter().find(|d| d.name == name).expect(name);
            assert!(crate::bounds::check_args(&def, &v).is_ok(), "{name} bounds failed for {a}");
            parse(name, &v).expect(name).unwrap_or_else(|e| panic!("{name} {a}: {e}"))
        };
        let bad = |name: &str, a: &str| {
            parse(name, &Json::parse(a).unwrap())
                .expect(name)
                .err()
                .unwrap_or_else(|| panic!("{name} {a} should fail"))
        };

        assert!(matches!(
            ok("anim_interact", r#"{"path":"/hero","kind":"gaze","target_entity":"/npc","target_landmark":"head.eyes_mid","weight":0.9}"#),
            AnimCall::Interact { contract: Some(ContractSpec::Gaze { .. }), .. }
        ));
        assert!(matches!(
            ok("anim_interact", r#"{"path":"/hero","kind":"grip","hand":"right","target_entity":"/sword","target_landmark":"hilt.grip","grip_kind":"power","grip_radius_m":0.018}"#),
            AnimCall::Interact { contract: Some(ContractSpec::Grip { grip_shape: None, .. }), .. }
        ));
        assert!(matches!(
            ok("anim_interact", r#"{"path":"/hero","kind":"grip","hand":"right","target_entity":"/sword","target_landmark":"hilt.grip","grip_shape":{"kind":"elliptical_hilt","rx":0.011,"rz":0.017}}"#),
            AnimCall::Interact { contract: Some(ContractSpec::Grip {
                grip_shape: Some(specula_anim::interact::GripShape::EllipticalHilt { rx, rz }), ..
            }), .. } if rx == 0.011 && rz == 0.017
        ));
        assert!(matches!(
            ok("anim_interact", r#"{"path":"/rider","kind":"mount","mount_entity":"/horse","seat_landmark":"saddle.seat","stirrup_l":"saddle.stirrup_l","rein_r":"bridle.rein_r"}"#),
            AnimCall::Interact { contract: Some(ContractSpec::Mount { .. }), .. }
        ));
        assert!(matches!(
            ok("anim_interact", r#"{"path":"/sword","parent_socket":{"target_entity":"/hero","landmark":"hand.grip_r","offset_pos":[0,0.01,0]}}"#),
            AnimCall::Interact { parent_socket: Some(SocketSpec::Set { .. }), .. }
        ));
        assert!(bad("anim_interact", r#"{"path":"/hero"}"#).contains("requires"));
        assert!(bad("anim_interact", r#"{"path":"/hero","kind":"grip","target_entity":2,"target_landmark":"hilt.grip"}"#).contains("hand"));

        assert!(matches!(
            ok("anim_interact_clear", r#"{"path":"/hero"}"#),
            AnimCall::InteractClear { kind: None, clear_socket: true, .. }
        ));
        assert!(matches!(
            ok("anim_interact_clear", r#"{"path":"/hero","kind":"grip","hand":"left"}"#),
            AnimCall::InteractClear { kind: Some(_), hand: Some(specula_anim::interact::HandSide::Left), clear_socket: false, .. }
        ));
        assert!(bad("anim_interact_clear", r#"{"path":"/hero","kind":"gaze","hand":"left"}"#).contains("grip"));

        assert!(matches!(
            ok("anim_check", r#"{"path":"/hero","interactions":true,"sample_hz":30,"duration_s":1.0}"#),
            AnimCall::Check { interactions: true, .. }
        ));
        assert!(bad("anim_check", r#"{"recipe":"recipes/woman.json","interactions":true}"#).contains("entity"));

        // Finding #8: check_world_scope_args enforces world_scopes on anim_interact,
        // anim_interact_clear, and anim_check.
        let mut scoped_session = specula_protocol::SessionInfo { id: "s_scope".into(), ..Default::default() };
        scoped_session.auth.world_scopes = vec!["/zone_a".into()];
        assert!(crate::tools::check_world_scope_args(
            &scoped_session,
            "anim_interact",
            &Json::parse(r#"{"path":"/zone_a/hero","kind":"gaze","target_entity":"/secret/boss","target_landmark":"head.eyes_mid"}"#).unwrap()
        ).is_err());
        assert!(crate::tools::check_world_scope_args(
            &scoped_session,
            "anim_interact",
            &Json::parse(r#"{"path":"/zone_a/hero","kind":"mount","mount_entity":"/secret/horse","seat_landmark":"saddle.seat"}"#).unwrap()
        ).is_err());
        assert!(crate::tools::check_world_scope_args(
            &scoped_session,
            "anim_interact",
            &Json::parse(r#"{"path":"/zone_a/hero","parent_socket":{"target_entity":"/secret/holder","landmark":"hand.r"}}"#).unwrap()
        ).is_err());
        assert!(crate::tools::check_world_scope_args(
            &scoped_session,
            "anim_interact_clear",
            &Json::parse(r#"{"path":"/secret/boss"}"#).unwrap()
        ).is_err());
        assert!(crate::tools::check_world_scope_args(
            &scoped_session,
            "anim_check",
            &Json::parse(r#"{"path":"/secret/boss","interactions":true}"#).unwrap()
        ).is_err());
        assert!(crate::tools::check_world_scope_args(
            &scoped_session,
            "anim_interact",
            &Json::parse(r#"{"path":"/zone_a/hero","kind":"gaze","target_entity":"/zone_a/npc","target_landmark":"head.eyes_mid"}"#).unwrap()
        ).is_ok());

        // Finding #8 (engine-side oracle check): numeric-ID `anim_interact_clear` on an
        // out-of-scope entity must fail with scope refusal BEFORE the empty-change fast path.
        assert!(crate::authority::require_world_scope(&["/zone_a".into()], "/secret_boss", "anim_interact_clear").is_err());
        if specula_gpu::is_available() {
            if let Ok(gpu) = specula_gpu::Gpu::new(&specula_gpu::GpuOptions {
                validation: specula_gpu::Validation::Auto,
                ..Default::default()
            }) {
                let dir = std::env::temp_dir().join(format!("specula-anim-scope-clear-{}", std::process::id()));
                let _ = std::fs::remove_dir_all(&dir);
                std::fs::create_dir_all(&dir).unwrap();
                let mut engine = Engine::new(gpu, &dir.join("captures"), crate::models::Library::new(&dir, None)).expect("engine");
                let mut s_auth = specula_protocol::SessionInfo { id: "s_scoped_clear".into(), ..Default::default() };
                s_auth.auth.world_scopes = vec!["/zone_a".into()];
                engine.swarm.sync_session_auth(&s_auth);
                let _ = engine.swarm.hello(&s_auth, "scout".into(), "builder".into(), None, &[]);
                let secret_id = engine
                    .world
                    .commit(
                        &mut engine.swarm,
                        0,
                        crate::Writer::new("setup", None),
                        crate::Kind::Spawn,
                        crate::write_policy::Rule::World,
                        |wd| {
                            wd.spawn(
                                crate::world::SpawnSpec {
                                    name: Some("secret_boss".into()),
                                    ..crate::world::SpawnSpec::new(crate::world::Shape::Cube)
                                },
                                "setup",
                            )
                            .map(|e| e.id)
                        },
                    )
                    .unwrap()
                    .0;
                let out = engine.anim_interact_clear(
                    &crate::world::EntityKey::Id(secret_id),
                    Some("gaze"),
                    None,
                    false,
                    None,
                    crate::Writer::new("scout", Some(&s_auth.id)),
                    1,
                );
                assert!(out.is_error, "scoped anim_interact_clear by numeric ID must be refused: {out:?}");
                let msg = out
                    .content
                    .iter()
                    .find_map(|c| match c {
                        specula_protocol::Content::Text(t) => Some(t.as_str()),
                        _ => None,
                    })
                    .unwrap_or_default();
                assert!(!msg.contains("\"version\""), "must not leak out-of-scope entity metadata: {msg}");
                let _ = std::fs::remove_dir_all(&dir);
            }
        }
    }
}
