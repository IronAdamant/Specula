//! Pure JSON parsers for world entities and environment specs.
//!
//! Shared by world persistence (`persist.rs`), module requests (`logic/handler.rs`), and (when the
//! `agent` feature is enabled) the MCP tools (`tools.rs`). Zero protocol dependency so stripped
//! shipping builds can load saves, worlds, and module spawns without `specula-protocol`.

use crate::world::{self, parse_material, Body, Collider, EntityKey, EnvPatch, LightSpec, LookPatch, Profile, Shape, SpawnSpec, UpdateSpec, MATERIAL_NAMES};
use specula_core::math::Vec3;
use specula_core::Json;
use std::collections::BTreeSet;

pub(crate) const LOOK_KEYS: &[&str] = &["material", "opacity", "emissive", "metallic", "roughness", "specular", "color2", "seed", "light"];
pub(crate) const COMPONENT_KEYS: &[&str] = &[
    "tags", "props", "collider", "body", "anim", "vfx", "decal", "water",
    "hidden_zones", "skin_host", "parent_socket", "interactions",
];
pub(crate) const SPAWN_KEYS: &[&str] = &[
    "shape", "name", "parent", "path", "position", "rotation_deg", "scale", "color", "profile", "segments", "recipe",
    "params", "visible", "layer", "transient", "sprite", "tilemap", "shape2d", "text",
];
pub(crate) const SET_KEYS: &[&str] = &[
    "id", "path", "name", "expect_version", "rename", "parent", "position", "rotation_deg", "scale", "color", "profile",
    "segments", "add_tags", "remove_tags", "recipe", "params", "visible", "layer", "sprite", "tilemap", "shape2d", "text",
];
pub(crate) const SHAPE_LIST: &str = "group, cube, quad, sphere, lathe, model, sprite, tilemap, shape2d or text";
const TWO_D_KEYS: [&str; 4] = ["sprite", "tilemap", "shape2d", "text"];
pub(crate) const ENV_KEYS: &[&str] = &[
    "sun_direction", "sun_color", "sun_intensity", "ambient_color", "ambient_intensity", "exposure", "tonemap",
    "background", "shadow", "bloom", "fxaa", "sky", "fog", "grading", "ssao", "physics", "wind",
];

/// How many of a tool's argument names a refusal lists.
pub(crate) const TAKES_LISTED: usize = 16;

/// Rejects keys of `args` (an object, or null for none) that are in none of `allowed`.
pub(crate) fn check_keys(args: &Json, what: &str, allowed: &[&[&str]]) -> Result<(), String> {
    let pairs = match args {
        Json::Null => return Ok(()),
        Json::Obj(pairs) => pairs,
        _ => return Err(format!("{what} must be a JSON object")),
    };
    let known = || allowed.iter().flat_map(|list| list.iter().copied());
    for (key, _) in pairs {
        if !known().any(|k| k == key) {
            if key.chars().count() > crate::bounds::MAX_KEY_CHARS {
                return Err(format!("'{}' is not an argument of {what} (argument names are at most {} characters)", crate::bounds::echo(key), crate::bounds::MAX_KEY_CHARS));
            }
            let hint = closest(key, known()).map(|c| format!("; did you mean '{c}'?")).unwrap_or_else(|| takes(known()));
            return Err(format!("'{key}' is not an argument of {what}{hint}"));
        }
    }
    Ok(())
}

fn takes<'a>(known: impl Iterator<Item = &'a str>) -> String {
    let all: Vec<&str> = known.collect();
    if all.is_empty() {
        return "; it takes no arguments".to_owned();
    }
    let more = all.len().saturating_sub(TAKES_LISTED);
    format!(
        "; it takes: {}{}",
        all[..all.len().min(TAKES_LISTED)].join(", "),
        if more > 0 { format!(" and {more} more (its schema lists them)") } else { String::new() }
    )
}

pub(crate) fn closest<'a>(key: &str, candidates: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    let distance = |a: &str, b: &str| -> usize {
        if a.starts_with(b) || b.starts_with(a) {
            return 1;
        }
        let b: Vec<char> = b.chars().collect();
        let mut row: Vec<usize> = (0..=b.len()).collect();
        for (i, ca) in a.chars().enumerate() {
            let mut prev = row[0];
            row[0] = i + 1;
            for (j, cb) in b.iter().enumerate() {
                let next = (row[j + 1] + 1).min(row[j] + 1).min(prev + usize::from(ca != *cb));
                prev = row[j + 1];
                row[j + 1] = next;
            }
        }
        row[b.len()]
    };
    let limit = (key.chars().count() / 3).max(2);
    candidates.map(|c| (distance(key, c), c)).filter(|(d, _)| *d <= limit).min().map(|(_, c)| c)
}

pub(crate) fn value_error(e: world::WorldError) -> String {
    e.message
}

pub(crate) fn entity_key(args: &Json, tool: &str) -> Result<EntityKey, String> {
    let present = |k: &str| args.get(k).is_some_and(|v| !v.is_null());
    if ["id", "path", "name"].iter().filter(|k| present(k)).count() > 1 {
        let hint = if tool == "world_set" { " (to rename an entity use 'rename')" } else { "" };
        return Err(format!("{tool}: give one of 'id', 'path' or 'name', not both{hint}"));
    }
    match (args.get("id"), args.get("path"), args.get("name")) {
        (Some(id), _, _) if !id.is_null() => id.as_u64().map(EntityKey::Id).ok_or_else(|| "'id' must be a non-negative integer".into()),
        (_, Some(Json::Str(p)), _) => Ok(EntityKey::Path(p.clone())),
        (_, Some(p), _) if !p.is_null() => Err("'path' must be a string like \"/slab/stones\"".into()),
        (_, _, Some(Json::Str(n))) => Ok(EntityKey::Name(n.clone())),
        (_, _, Some(n)) if !n.is_null() => Err("'name' must be a string".into()),
        _ => Err(format!("{tool} needs 'id' (integer), 'path' (\"/a/b\") or 'name' (unique in the world)")),
    }
}

pub(crate) fn key_value(v: &Json, key: &str) -> Result<EntityKey, String> {
    match v {
        Json::Str(s) if s.starts_with('/') => Ok(EntityKey::Path(s.clone())),
        Json::Str(s) => Ok(EntityKey::Name(s.clone())),
        v => v.as_u64().map(EntityKey::Id).ok_or_else(|| format!("'{key}' must be an entity id, a path like \"/slab\" or a unique name")),
    }
}

fn parent_arg(args: &Json) -> Result<Option<Option<EntityKey>>, String> {
    match args.get("parent") {
        None => Ok(None),
        Some(Json::Null) => Ok(Some(None)),
        Some(v) => key_value(v, "parent").map(|k| Some(Some(k))),
    }
}

pub(crate) fn version_arg(args: &Json) -> Result<Option<u64>, String> {
    match args.get("expect_version") {
        None | Some(Json::Null) => Ok(None),
        Some(v) => match v.as_u64() {
            Some(n) if n >= 1 => Ok(Some(n)),
            _ => Err("'expect_version' must be an integer >= 1 (the version you last read)".into()),
        },
    }
}

pub(crate) fn bool_arg(args: &Json, key: &str) -> Result<Option<bool>, String> {
    match args.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(v) => v.as_bool().map(Some).ok_or_else(|| format!("'{key}' must be true or false")),
    }
}

pub(crate) fn string_arg<'a>(args: &'a Json, key: &str) -> Result<Option<&'a str>, String> {
    match args.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(Json::Str(s)) => Ok(Some(s)),
        Some(_) => Err(format!("'{key}' must be a string")),
    }
}

pub(crate) fn num_arg(args: &Json, key: &str) -> Result<Option<f32>, String> {
    match args.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(v) => match v.as_f64() {
            Some(f) if f.is_finite() && f.abs() <= f64::from(f32::MAX) => Ok(Some(f as f32)),
            _ => Err(format!("'{key}' must be a finite number")),
        },
    }
}

pub(crate) fn num_in(args: &Json, key: &str, range: std::ops::RangeInclusive<f32>) -> Result<Option<f32>, String> {
    let v = num_arg(args, key)?;
    match v {
        Some(f) if !range.contains(&f) => Err(format!("'{key}' must be a number from {} to {}", range.start(), range.end())),
        _ => Ok(v),
    }
}

pub(crate) fn name_arg(v: Option<&Json>) -> Result<Option<String>, String> {
    match v {
        None | Some(Json::Null) => Ok(None),
        Some(Json::Str(s)) => {
            let n = s.trim();
            world::validate_name(n).map_err(|e| {
                if n.contains('/') {
                    format!("{} (to place an entity under a parent use 'parent' or 'path')", e.message)
                } else {
                    e.message
                }
            })?;
            Ok(Some(n.to_owned()))
        }
        Some(_) => Err("names must be strings".into()),
    }
}

pub(crate) fn vec3_arg(args: &Json, key: &str) -> Result<Option<Vec3>, String> {
    match args.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(v) => {
            let nums: Option<Vec<f64>> = v.as_array().and_then(|a| a.iter().map(Json::as_f64).collect());
            match nums.as_deref() {
                Some(&[x, y, z]) if [x, y, z].iter().all(|c| c.is_finite() && c.abs() <= f32::MAX as f64) => Ok(Some(Vec3::new(x as f32, y as f32, z as f32))),
                _ => Err(format!("'{key}' must be an array of 3 finite numbers")),
            }
        }
    }
}

pub(crate) fn position_arg(args: &Json, key: &str) -> Result<Option<Vec3>, String> {
    let p = vec3_arg(args, key)?;
    if let Some(p) = p {
        world::check_point(key, p).map_err(value_error)?;
    }
    Ok(p)
}

fn scale_arg(args: &Json) -> Result<Option<Vec3>, String> {
    match args.get("scale") {
        Some(Json::Num(_)) => Ok(num_arg(args, "scale")?.map(|s| Vec3::new(s, s, s))),
        _ => vec3_arg(args, "scale"),
    }
}

fn color_arg(args: &Json, key: &str) -> Result<Option<[f32; 3]>, String> {
    let err = || format!("'{key}' must be \"#rrggbb\", \"#rgb\" or [r, g, b] with components 0..1");
    match args.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(Json::Str(s)) => world::color_from_hex(s).map(Some).ok_or_else(err),
        Some(Json::Arr(a)) => match a.iter().map(Json::as_f64).collect::<Option<Vec<_>>>().as_deref() {
            Some(&[r, g, b]) if [r, g, b].iter().all(|c| c.is_finite() && c.abs() <= f64::from(f32::MAX)) => Ok(Some([r as f32, g as f32, b as f32])),
            _ => Err(err()),
        },
        Some(_) => Err(err()),
    }
}

pub(crate) fn tags_arg(args: &Json, key: &str) -> Result<Option<Vec<String>>, String> {
    let Some(v) = args.get(key).filter(|v| !v.is_null()) else { return Ok(None) };
    let err = || format!("'{key}' must be an array of up to {} tags (A-Z a-z 0-9 _ - . :)", world::MAX_TAGS);
    let items = v.as_array().ok_or_else(err)?;
    if items.len() > world::MAX_TAGS {
        return Err(err());
    }
    let mut tags = Vec::with_capacity(items.len());
    for item in items {
        let t = item.as_str().ok_or_else(err)?;
        world::validate_tag(t).map_err(|e| format!("'{key}': {}", e.message))?;
        tags.push(t.to_owned());
    }
    Ok(Some(tags))
}

pub(crate) fn params_arg(args: &Json) -> Result<Option<Vec<(String, f64)>>, String> {
    const ERR: &str = "'params' must be an object of recipe parameters to numbers, e.g. {\"tier\": 2}";
    let Some(v) = args.get("params").filter(|v| !v.is_null()) else { return Ok(None) };
    let pairs = v.as_object().ok_or(ERR)?;
    let mut sorted = std::collections::BTreeMap::new();
    for (k, v) in pairs {
        let n = v.as_f64().filter(|n| n.is_finite()).ok_or(ERR)?;
        if sorted.insert(k.clone(), n).is_some() {
            return Err(format!("'params': '{k}' is given twice"));
        }
    }
    Ok(Some(sorted.into_iter().collect()))
}

fn layer_arg(args: &Json) -> Result<Option<world::Layer>, String> {
    match string_arg(args, "layer")? {
        None => Ok(None),
        Some(l) => world::Layer::parse(l).map(Some).ok_or_else(|| format!("'layer' must be \"world\" or \"ui\", not '{l}'")),
    }
}

fn props_arg(args: &Json) -> Result<Option<Json>, String> {
    match args.get("props") {
        None | Some(Json::Null) => Ok(None),
        Some(v @ Json::Obj(_)) => Ok(Some(v.clone())),
        Some(_) => Err("'props' must be a JSON object".into()),
    }
}

fn collider_arg(args: &Json) -> Result<Option<Option<Collider>>, String> {
    crate::physics::collider_arg(args)
}

fn anim_arg(args: &Json) -> Result<Option<Option<world::AnimSpec>>, String> {
    match args.get("anim") {
        None | Some(Json::Null) => Ok(None),
        Some(Json::Bool(false)) => Ok(Some(None)),
        Some(v) => world::AnimSpec::from_json(v).map(|a| Some(Some(a))),
    }
}

fn body_arg(args: &Json) -> Result<Option<Option<Body>>, String> {
    crate::physics::body_arg(args)
}

fn look_arg(args: &Json) -> Result<LookPatch, String> {
    let material = match args.get("material") {
        None | Some(Json::Null) => None,
        Some(Json::Str(m)) => Some(parse_material(m).ok_or_else(|| format!("'material' must be one of {}, not '{m}'", MATERIAL_NAMES.join(", ")))?),
        Some(_) => return Err(format!("'material' must be a string: {}", MATERIAL_NAMES.join(", "))),
    };
    Ok(LookPatch {
        material,
        opacity: num_arg(args, "opacity")?,
        emissive: num_arg(args, "emissive")?,
        metallic: num_arg(args, "metallic")?,
        roughness: num_arg(args, "roughness")?,
        specular: num_arg(args, "specular")?,
        color2: color_arg(args, "color2")?,
        seed: num_arg(args, "seed")?,
    })
}

fn light_arg(args: &Json) -> Result<Option<Option<LightSpec>>, String> {
    const ERR: &str = "'light' must be false or {intensity, range?, color?, offset?}";
    match args.get("light") {
        None | Some(Json::Null) => Ok(None),
        Some(Json::Bool(false)) => Ok(Some(None)),
        Some(l @ Json::Obj(_)) => {
            check_keys(l, "light", &[&["intensity", "range", "color", "offset"]]).map_err(|e| e.replacen('\'', "'light.", 1))?;
            let intensity = num_arg(l, "intensity")?.ok_or("'light' needs 'intensity' (0..1000000)")?;
            Ok(Some(Some(LightSpec {
                intensity,
                range: num_arg(l, "range")?.unwrap_or(5.0),
                color: color_arg(l, "color").map_err(|e| e.replacen('\'', "'light.", 1))?,
                offset: vec3_arg(l, "offset")?.unwrap_or(Vec3::ZERO),
            })))
        }
        Some(_) => Err(ERR.into()),
    }
}

fn profile_arg(args: &Json) -> Result<Option<Profile>, String> {
    const ERR: &str = "'profile' must be 2..256 [radius, height] pairs of numbers";
    let Some(v) = args.get("profile").filter(|v| !v.is_null()) else {
        if args.get("segments").is_some_and(|s| !s.is_null()) {
            return Err("'segments' is only used with 'profile'".into());
        }
        return Ok(None);
    };
    let items = v.as_array().filter(|a| world::PROFILE_POINTS.contains(&a.len())).ok_or(ERR)?;
    let mut points = Vec::with_capacity(items.len());
    for item in items {
        let pair: Option<Vec<f64>> = item.as_array().and_then(|a| a.iter().map(Json::as_f64).collect());
        match pair.as_deref() {
            Some(&[r, y]) if [r, y].iter().all(|c| c.is_finite() && c.abs() <= f64::from(f32::MAX)) => points.push([r as f32, y as f32]),
            _ => return Err(ERR.into()),
        }
    }
    let segments = match args.get("segments") {
        None | Some(Json::Null) => 32,
        Some(s) => match s.as_u64() {
            Some(n) if n <= u64::from(u32::MAX) => n as u32,
            _ => return Err("'segments' must be an integer from 3 to 256".into()),
        },
    };
    Ok(Some(Profile { points, segments }))
}

fn two_d_arg(args: &Json) -> Result<Option<crate::two_d::TwoD>, String> {
    let present: Vec<&str> = TWO_D_KEYS.into_iter().filter(|k| args.get(k).is_some_and(|v| !v.is_null())).collect();
    match present.as_slice() {
        [] => Ok(None),
        [k] => crate::two_d::parse(k, args.get(k).expect("present")).map(Some),
        _ => Err(format!("give one 2D component, not {}", present.join(" and "))),
    }
}

fn effect_arg<T>(args: &Json, key: &str, parse: fn(&Json) -> Result<T, String>) -> Result<Option<T>, String> {
    match args.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(v) => parse(v).map(Some),
    }
}

fn hidden_zones_arg(args: &Json) -> Result<Option<u32>, String> {
    match args.get("hidden_zones") {
        None | Some(Json::Null) => Ok(None),
        Some(v) => v
            .as_u64()
            .filter(|&x| x <= u64::from(u32::MAX))
            .map(|x| Some(x as u32))
            .ok_or_else(|| "'hidden_zones' must be an unsigned 32-bit integer bitmask".into()),
    }
}

fn skin_host_arg(args: &Json) -> Result<Option<Option<u64>>, String> {
    match args.get("skin_host") {
        None => Ok(None),
        Some(Json::Null) | Some(Json::Bool(false)) => Ok(Some(None)),
        Some(v) => v
            .as_u64()
            .filter(|&id| id > 0)
            .map(|id| Some(Some(id)))
            .ok_or_else(|| "'skin_host' must be a positive entity id, null or false".into()),
    }
}

fn parent_socket_arg(args: &Json) -> Result<Option<Option<world::SocketBind>>, String> {
    match args.get("parent_socket") {
        None => Ok(None),
        Some(Json::Null) | Some(Json::Bool(false)) => Ok(Some(None)),
        Some(v) => world::SocketBind::from_json(v).map(|s| Some(Some(s))),
    }
}

fn interactions_arg(args: &Json) -> Result<Option<Vec<world::InteractionContract>>, String> {
    match args.get("interactions") {
        None => Ok(None),
        Some(Json::Null) | Some(Json::Bool(false)) => Ok(Some(Vec::new())),
        Some(Json::Arr(items)) => {
            if items.len() > world::MAX_ENTITY_INTERACTIONS {
                return Err(format!(
                    "'interactions' has {} contracts; at most {}",
                    items.len(),
                    world::MAX_ENTITY_INTERACTIONS
                ));
            }
            let mut out = Vec::with_capacity(items.len());
            for it in items {
                out.push(world::InteractionContract::from_json(it)?);
            }
            Ok(Some(out))
        }
        Some(_) => Err("'interactions' must be an array of interaction contracts".into()),
    }
}

pub(crate) fn parse_spawn(args: &Json) -> Result<SpawnSpec, String> {
    check_keys(args, "world_spawn", &[SPAWN_KEYS, LOOK_KEYS, COMPONENT_KEYS])?;
    parse_spawn_fields(args)
}

pub(crate) fn parse_spawn_fields(args: &Json) -> Result<SpawnSpec, String> {
    let shape_name = match args.get("shape") {
        None | Some(Json::Null) => return Err("'shape' is required".into()),
        Some(Json::Str(s)) => s,
        Some(_) => return Err(format!("'shape' must be a string: {SHAPE_LIST}")),
    };
    let shape = Shape::parse(shape_name).ok_or_else(|| format!("'shape' must be {SHAPE_LIST}, not '{shape_name}'"))?;
    let profile = profile_arg(args)?;
    if (shape == Shape::Lathe) != profile.is_some() {
        return Err("'profile' is required for shape 'lathe' and only allowed for it".into());
    }
    let recipe = string_arg(args, "recipe")?;
    let params = params_arg(args)?;
    if (shape == Shape::Model) != recipe.is_some() {
        return Err("'recipe' is required for shape 'model' and only allowed for it".into());
    }
    if params.is_some() && shape != Shape::Model {
        return Err("'params' is only for shape 'model'".into());
    }
    let two_d = two_d_arg(args)?;
    match (&two_d, shape.is_2d()) {
        (Some(t), true) if t.key() == shape.name() => {}
        (None, true) if shape == Shape::Sprite => {}
        (None, true) => return Err(format!("shape '{0}' needs '{0}' (see the tool description)", shape.name())),
        (Some(t), _) => return Err(format!("'{0}' is only for shape '{0}'", t.key())),
        (None, false) => {}
    }
    let mut spec = SpawnSpec::new(shape);
    spec.two_d = match two_d {
        Some(t) => Some(t),
        None if shape == Shape::Sprite => Some(crate::two_d::TwoD::Sprite(Box::default())),
        None => None,
    };
    spec.name = name_arg(args.get("name"))?;
    spec.parent = parent_arg(args)?.flatten();
    if let Some(path) = string_arg(args, "path")? {
        if spec.name.is_some() || spec.parent.is_some() {
            return Err("give 'path', or 'name' and 'parent', not both".into());
        }
        let (parent, name) = path
            .strip_prefix('/')
            .and_then(|_| path.rsplit_once('/'))
            .ok_or("'path' must look like \"/parent/name\" (the new entity's full path)")?;
        spec.name = name_arg(Some(&Json::from(name))).map_err(|e| format!("'path': {e}"))?;
        spec.parent = (!parent.is_empty()).then(|| EntityKey::Path(parent.to_owned()));
    }
    spec.position = vec3_arg(args, "position")?.unwrap_or(Vec3::ZERO);
    spec.rotation_deg = vec3_arg(args, "rotation_deg")?.unwrap_or(Vec3::ZERO);
    spec.scale = scale_arg(args)?.unwrap_or(Vec3::ONE);
    if let Some(c) = color_arg(args, "color")? {
        spec.color = c;
    }
    let mut look = look_arg(args)?;
    if let Some(recipe) = recipe {
        let seed = match args.get("seed") {
            None | Some(Json::Null) => None,
            Some(v) => Some(v.as_u64().filter(|s| *s <= world::MAX_MODEL_SEED).ok_or_else(|| format!("'seed' of a model must be an integer 0..{}", world::MAX_MODEL_SEED))?),
        };
        look.seed = None;
        spec.model = Some(world::ModelSpec { recipe: recipe.to_owned(), params: params.unwrap_or_default(), seed });
    }
    look.apply(&mut spec.look);
    spec.visible = bool_arg(args, "visible")?.unwrap_or(true);
    spec.layer = layer_arg(args)?.unwrap_or_default();
    if bool_arg(args, "transient")? == Some(true) {
        return Err("'transient' is reserved for the hosted game's presentation (its in-process API): agents' entities are always saved and journaled".into());
    }
    if spec.look.material != specula_gpu::Material::Lit && args.get("opacity").is_none() {
        spec.look.opacity = match spec.look.material {
            specula_gpu::Material::Glass => 0.15,
            specula_gpu::Material::BlobShadow => 0.6,
            _ => 1.0,
        };
    }
    spec.light = light_arg(args)?.flatten();
    spec.profile = profile;
    spec.tags = tags_arg(args, "tags")?.map(BTreeSet::from_iter).unwrap_or_default();
    spec.props = props_arg(args)?.unwrap_or(Json::Null);
    spec.collider = collider_arg(args)?.flatten();
    spec.body = body_arg(args)?.flatten();
    spec.anim = anim_arg(args)?.flatten();
    spec.vfx = crate::vfx::vfx_arg(args)?.flatten();
    spec.decal = crate::vfx::decal_arg(args)?.flatten();
    spec.water = crate::water::water_arg(args)?.flatten();
    spec.hidden_zones = hidden_zones_arg(args)?.unwrap_or(0);
    spec.skin_host = skin_host_arg(args)?.flatten();
    spec.parent_socket = parent_socket_arg(args)?.flatten();
    spec.interactions = interactions_arg(args)?.unwrap_or_default();
    world::check_spawn(&spec).map_err(value_error)?;
    Ok(spec)
}

pub(crate) fn parse_env(args: &Json) -> Result<EnvPatch, String> {
    let patch = EnvPatch {
        sun_direction: vec3_arg(args, "sun_direction")?,
        sun_color: color_arg(args, "sun_color")?,
        sun_intensity: num_arg(args, "sun_intensity")?,
        ambient_color: color_arg(args, "ambient_color")?,
        ambient_intensity: num_arg(args, "ambient_intensity")?,
        exposure: num_arg(args, "exposure")?,
        tonemap: bool_arg(args, "tonemap")?,
        background: color_arg(args, "background")?,
        shadow: effect_arg(args, "shadow", crate::effects::ShadowPatch::parse)?,
        bloom: effect_arg(args, "bloom", crate::effects::BloomPatch::parse)?,
        fxaa: bool_arg(args, "fxaa")?,
        sky: effect_arg(args, "sky", crate::effects::SkyPatch::parse)?,
        fog: effect_arg(args, "fog", crate::effects::FogPatch::parse)?,
        grading: effect_arg(args, "grading", crate::effects::GradingPatch::parse)?,
        ssao: effect_arg(args, "ssao", crate::effects::SsaoPatch::parse)?,
        wind: effect_arg(args, "wind", crate::effects::WindPatch::parse)?,
        physics: effect_arg(args, "physics", crate::physics::PhysicsPatch::parse)?,
        wind_history: None,
    };
    world::check_env(&patch).map_err(value_error)?;
    Ok(patch)
}

pub(crate) fn parse_set(args: &Json) -> Result<(EntityKey, UpdateSpec), String> {
    check_keys(args, "world_set", &[SET_KEYS, LOOK_KEYS, COMPONENT_KEYS])?;
    parse_set_fields(args)
}

pub(crate) fn parse_set_fields(args: &Json) -> Result<(EntityKey, UpdateSpec), String> {
    let key = entity_key(args, "world_set")?;
    let change = UpdateSpec {
        name: name_arg(args.get("rename"))?,
        parent: parent_arg(args)?,
        position: vec3_arg(args, "position")?,
        rotation_deg: vec3_arg(args, "rotation_deg")?,
        scale: scale_arg(args)?,
        color: color_arg(args, "color")?,
        look: look_arg(args)?,
        light: light_arg(args)?,
        profile: profile_arg(args)?,
        tags: tags_arg(args, "tags")?.map(BTreeSet::from_iter),
        add_tags: tags_arg(args, "add_tags")?.unwrap_or_default(),
        remove_tags: tags_arg(args, "remove_tags")?.unwrap_or_default(),
        props: props_arg(args)?,
        collider: collider_arg(args)?,
        body: body_arg(args)?,
        anim: anim_arg(args)?,
        vfx: crate::vfx::vfx_arg(args)?,
        decal: crate::vfx::decal_arg(args)?,
        water: crate::water::water_arg(args)?,
        hidden_zones: hidden_zones_arg(args)?,
        skin_host: skin_host_arg(args)?,
        parent_socket: parent_socket_arg(args)?,
        interactions: interactions_arg(args)?,
        recipe: string_arg(args, "recipe")?.map(str::to_owned),
        params: params_arg(args)?,
        visible: bool_arg(args, "visible")?,
        layer: layer_arg(args)?,
        two_d: two_d_arg(args)?,
        tiles: None,
        expect_version: version_arg(args)?,
    };
    if change.is_empty() {
        return Err("world_set needs at least one change: rename, parent, position, rotation_deg, scale, color, a look field (material, opacity, emissive, metallic, roughness, specular, color2, seed), light, profile, tags, add_tags, remove_tags, props, collider, body, anim, vfx, decal, water, recipe, params, visible or layer".into());
    }
    world::check_update(&change).map_err(value_error)?;
    Ok((key, change))
}
