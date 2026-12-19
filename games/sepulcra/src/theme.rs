//! Data-driven biome visual, audio and story configuration (`theme.json`).
//!
//! Presentation metadata only: [`BiomeTheme`] is never hashed into `Content::hash` or
//! `State::hash`, so tuning lighting, colours, recipes or music never invalidates replays or
//! saved runs. Strict JSON parsing rejects unknown keys and malformed hex colours on load.

use std::collections::BTreeMap;

use specula_core::Json;

use crate::error::{DataError, ErrorCode, Obj};

/// Converts a `0xRRGGBB` integer to sRGB `[f32; 3]`.
pub const fn hex(h: u32) -> [f32; 3] {
    [((h >> 16) & 255) as f32 / 255.0, ((h >> 8) & 255) as f32 / 255.0, (h & 255) as f32 / 255.0]
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SkyTheme {
    pub top: [f32; 3],
    pub horizon: [f32; 3],
    pub void: [f32; 3],
    pub light_color: [f32; 3],
    pub disc_color: [f32; 3],
    pub light_dir: [f32; 3],
    pub light_intensity: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LightTheme {
    pub color: [f32; 3],
    pub intensity: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FogTheme {
    pub color: [f32; 3],
    pub start_y: f32,
    pub end_y: f32,
    pub density: f32,
    pub falloff: f32,
    pub sun_scatter: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GradeTheme {
    pub exposure: f32,
    pub saturation: f32,
    pub vibrance: f32,
    pub bloom: f32,
    pub bloom_threshold: f32,
    pub lift: [f32; 3],
    pub gain: [f32; 3],
    pub vignette: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SlabTheme {
    pub top: [f32; 3],
    pub cliff_a: [f32; 3],
    pub cliff_b: [f32; 3],
    pub fissure: [f32; 3],
    pub bottom: [f32; 3],
    pub graveyard: [f32; 3],
    pub chalk: [f32; 3],
    pub root_normal: [f32; 3],
    pub root_immune: [f32; 3],
    pub root_burn: [f32; 3],
    pub root_charred: [f32; 3],
    pub has_grass: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ProjectileShape {
    Bolt,
    Orb,
    Needle,
    None,
}

impl ProjectileShape {
    pub fn as_str(self) -> &'static str {
        match self {
            ProjectileShape::Bolt => "bolt",
            ProjectileShape::Orb => "orb",
            ProjectileShape::Needle => "needle",
            ProjectileShape::None => "none",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct StoneVisual {
    pub recipe: String,
    pub light_color: Option<[f32; 3]>,
    pub light_y: f32,
    pub light_intensity: f32,
    pub light_range: f32,
    /// Minimum tier (1-based) at which the stone emits its local point light.
    pub light_min_tier: u8,
    pub projectile_color: [f32; 3],
    pub projectile_shape: ProjectileShape,
    pub icon_id: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CreatureVisual {
    pub recipe: String,
    pub anim_set: String,
    pub scale: f32,
    pub special_s: f32,
    pub death_s: f32,
    pub look: f32,
    pub ragdoll: bool,
}

/// Complete visual, atmosphere, audio and story theme for a Sepulcra map (`theme.json`).
#[derive(Clone, Debug, PartialEq)]
pub struct BiomeTheme {
    pub id: String,
    pub name: String,
    pub subtitle: String,
    pub story_beat: String,
    pub victory_story_beat: Option<String>,
    pub music_set: String,
    pub sky: SkyTheme,
    pub ambient: LightTheme,
    pub fill: LightTheme,
    pub fog: FogTheme,
    pub grade: GradeTheme,
    pub slab: SlabTheme,
    pub wall_recipe: String,
    pub tombstone_recipe: String,
    pub fence_recipe: String,
    pub props_style: String,
    pub stones: BTreeMap<String, StoneVisual>,
    pub creatures: BTreeMap<String, CreatureVisual>,
}

impl BiomeTheme {
    /// Built-in theme matching Map 1's exact existing Dark Graveyard look (`looks.rs` & `game.rs::night`).
    pub fn map_1() -> BiomeTheme {
        let mut stones = BTreeMap::new();
        stones.insert(
            "warding".to_owned(),
            StoneVisual {
                recipe: "recipes/warding_stone.json".to_owned(),
                light_color: Some(hex(0x3fe0d0)),
                light_y: 2.9,
                light_intensity: 1.4,
                light_range: 3.5,
                light_min_tier: 3,
                projectile_color: hex(0x3fe0d0),
                projectile_shape: ProjectileShape::Bolt,
                icon_id: "warding".to_owned(),
            },
        );
        stones.insert(
            "rune_pillar".to_owned(),
            StoneVisual {
                recipe: "recipes/rune_pillar.json".to_owned(),
                light_color: Some(hex(0x3fe0d0)),
                light_y: 2.9,
                light_intensity: 1.4,
                light_range: 3.5,
                light_min_tier: 3,
                projectile_color: hex(0x3fe0d0),
                projectile_shape: ProjectileShape::None,
                icon_id: "rune_pillar".to_owned(),
            },
        );
        stones.insert(
            "brazier".to_owned(),
            StoneVisual {
                recipe: "recipes/brazier_cairn.json".to_owned(),
                light_color: Some(hex(0xff7a1f)),
                light_y: 1.9,
                light_intensity: 2.2,
                light_range: 4.5,
                light_min_tier: 1,
                projectile_color: hex(0xffd27a),
                projectile_shape: ProjectileShape::Orb,
                icon_id: "brazier".to_owned(),
            },
        );
        stones.insert(
            "sky_obelisk".to_owned(),
            StoneVisual {
                recipe: "recipes/sky_obelisk.json".to_owned(),
                light_color: Some(hex(0x3fe0d0)),
                light_y: 3.6,
                light_intensity: 1.4,
                light_range: 3.5,
                light_min_tier: 3,
                projectile_color: hex(0xb8fff6),
                projectile_shape: ProjectileShape::Needle,
                icon_id: "sky_obelisk".to_owned(),
            },
        );

        let mut creatures = BTreeMap::new();
        creatures.insert(
            "shambler".to_owned(),
            CreatureVisual {
                recipe: "recipes/shambler.json".to_owned(),
                anim_set: "anims/shambler.json".to_owned(),
                scale: 1.2,
                special_s: 1.3,
                death_s: 2.4,
                look: 0.5,
                ragdoll: true,
            },
        );
        creatures.insert(
            "runner".to_owned(),
            CreatureVisual {
                recipe: "recipes/skeleton_runner.json".to_owned(),
                anim_set: "anims/skeleton_runner.json".to_owned(),
                scale: 1.2,
                special_s: 0.95,
                death_s: 1.6,
                look: 0.4,
                ragdoll: false,
            },
        );
        creatures.insert(
            "wraith".to_owned(),
            CreatureVisual {
                recipe: "recipes/wraith.json".to_owned(),
                anim_set: "anims/wraith.json".to_owned(),
                scale: 1.2,
                special_s: 1.75,
                death_s: 1.8,
                look: 0.7,
                ragdoll: false,
            },
        );
        creatures.insert(
            "colossus".to_owned(),
            CreatureVisual {
                recipe: "recipes/bone_colossus.json".to_owned(),
                anim_set: "anims/bone_colossus.json".to_owned(),
                scale: 1.0,
                special_s: 3.0,
                death_s: 3.4,
                look: 0.5,
                ragdoll: false,
            },
        );

        BiomeTheme {
            id: "map_1".to_owned(),
            name: "The Graveyard".to_owned(),
            subtitle: "I · The Graveyard".to_owned(),
            story_beat: "map_1_intro".to_owned(),
            victory_story_beat: None,
            music_set: "music/map1_set.json".to_owned(),
            sky: SkyTheme {
                top: hex(0x0b1020),
                horizon: hex(0x2a3448),
                void: hex(0x06080e),
                light_color: hex(0xd0d9f0),
                disc_color: hex(0xc9d6ff),
                // Elevation 30 deg, azimuth 60 deg: cos(30)*sin(60), sin(30), cos(30)*cos(60).
                light_dir: [0.75, 0.5, 0.433_012_7],
                light_intensity: 0.55,
            },
            ambient: LightTheme { color: hex(0x2f3850), intensity: 1.7 },
            fill: LightTheme { color: hex(0x2a3448), intensity: 0.25 },
            fog: FogTheme { color: hex(0x2a3448), start_y: -14.0, end_y: -30.0, density: 0.08, falloff: 0.35, sun_scatter: 0.15 },
            grade: GradeTheme {
                exposure: 1.0,
                saturation: 0.8,
                vibrance: -1.0,
                bloom: 0.6,
                bloom_threshold: 1.0,
                lift: [-0.01, -0.004, 0.012],
                gain: [1.03, 1.0, 0.97],
                vignette: 0.25,
            },
            slab: SlabTheme {
                top: hex(0x5b6470),
                cliff_a: hex(0x3d434d),
                cliff_b: hex(0x4a515c),
                fissure: hex(0x262a31),
                bottom: hex(0x353b45),
                graveyard: hex(0xa7a39a),
                chalk: hex(0xd6d2c4),
                root_normal: hex(0x5a4632),
                root_immune: hex(0x3fe0d0),
                root_burn: hex(0xff7a1f),
                root_charred: hex(0x1e1c1b),
                has_grass: true,
            },
            wall_recipe: "recipes/wall_segment.json".to_owned(),
            tombstone_recipe: "recipes/tombstone.json".to_owned(),
            fence_recipe: "recipes/graveyard_fence.json".to_owned(),
            props_style: "graveyard".to_owned(),
            stones,
            creatures,
        }
    }

    /// Parses and strictly validates a `theme.json` document.
    pub fn parse(text: &str, file: &str) -> Result<BiomeTheme, DataError> {
        let json = Json::parse(text).map_err(|e| DataError::new(file, format!("byte {}", e.offset), ErrorCode::Syntax, e.message))?;
        let root = Obj::new(&json, file, "")?;
        root.only(&[
            "notes",
            "id",
            "name",
            "subtitle",
            "story_beat",
            "victory_story_beat",
            "music_set",
            "sky",
            "ambient",
            "fill",
            "fog",
            "grade",
            "slab",
            "wall_recipe",
            "tombstone_recipe",
            "fence_recipe",
            "props_style",
            "stones",
            "creatures",
        ])?;
        let sky = parse_sky(&root.obj("sky")?)?;
        let ambient = parse_light(&root.obj("ambient")?)?;
        let fill = parse_light(&root.obj("fill")?)?;
        let fog = parse_fog(&root.obj("fog")?)?;
        let grade = parse_grade(&root.obj("grade")?)?;
        let slab = parse_slab(&root.obj("slab")?)?;
        let stones = parse_stones(&root.obj("stones")?)?;
        let creatures = parse_creatures(&root.obj("creatures")?)?;
        Ok(BiomeTheme {
            id: non_empty(&root, "id")?,
            name: non_empty(&root, "name")?,
            subtitle: non_empty(&root, "subtitle")?,
            story_beat: root.str("story_beat")?.to_owned(),
            victory_story_beat: match root.get("victory_story_beat") {
                None | Some(Json::Null) => None,
                Some(_) => {
                    let s = root.str("victory_story_beat")?.trim();
                    (!s.is_empty()).then(|| s.to_owned())
                }
            },
            music_set: non_empty(&root, "music_set")?,
            sky,
            ambient,
            fill,
            fog,
            grade,
            slab,
            wall_recipe: non_empty(&root, "wall_recipe")?,
            tombstone_recipe: non_empty(&root, "tombstone_recipe")?,
            fence_recipe: non_empty(&root, "fence_recipe")?,
            props_style: non_empty(&root, "props_style")?,
            stones,
            creatures,
        })
    }
}

fn non_empty(o: &Obj, key: &str) -> Result<String, DataError> {
    let s = o.str(key)?;
    if s.trim().is_empty() {
        return Err(o.err(key, ErrorCode::Invalid, "must not be empty"));
    }
    Ok(s.to_owned())
}

fn parse_hex_str(o: &Obj, key: &str, s: &str) -> Result<[f32; 3], DataError> {
    let b = s.as_bytes();
    if b.len() != 7 || b[0] != b'#' || !b[1..].iter().all(u8::is_ascii_hexdigit) {
        return Err(o.err(key, ErrorCode::Invalid, format!("expected #RRGGBB hex colour, got {s:?}")));
    }
    let val = u32::from_str_radix(&s[1..], 16).map_err(|_| o.err(key, ErrorCode::Invalid, format!("invalid hex colour {s:?}")))?;
    Ok(hex(val))
}

fn parse_hex(o: &Obj, key: &str) -> Result<[f32; 3], DataError> {
    parse_hex_str(o, key, o.str(key)?)
}

fn parse_opt_hex(o: &Obj, key: &str) -> Result<Option<[f32; 3]>, DataError> {
    match o.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(Json::Str(s)) => Ok(Some(parse_hex_str(o, key, s)?)),
        Some(_) => Err(o.err(key, ErrorCode::BadType, "expected #RRGGBB hex string or null")),
    }
}

fn parse_vec3(o: &Obj, key: &str, min: f64, max: f64) -> Result<[f32; 3], DataError> {
    let arr = o.arr(key)?;
    if arr.len() != 3 {
        return Err(o.err(key, ErrorCode::BadType, "expected [x, y, z]"));
    }
    let mut out = [0.0f32; 3];
    for (i, item) in arr.iter().enumerate() {
        let v = item.as_f64().ok_or_else(|| o.err(&format!("{key}[{i}]"), ErrorCode::BadType, "expected a number"))?;
        if !(min..=max).contains(&v) {
            return Err(o.err(&format!("{key}[{i}]"), ErrorCode::OutOfRange, format!("{v} is outside {min}..={max}")));
        }
        out[i] = v as f32;
    }
    Ok(out)
}

fn parse_vec3_or(o: &Obj, key: &str, default: [f32; 3], min: f64, max: f64) -> Result<[f32; 3], DataError> {
    if o.get(key).is_none() {
        return Ok(default);
    }
    parse_vec3(o, key, min, max)
}

fn parse_sky(o: &Obj) -> Result<SkyTheme, DataError> {
    o.only(&["top", "horizon", "void", "light_color", "disc_color", "light_dir", "light_intensity"])?;
    let light_color = parse_hex(o, "light_color")?;
    let disc_color = match o.get("disc_color") {
        None => light_color,
        Some(_) => parse_hex(o, "disc_color")?,
    };
    let light_dir = parse_vec3(o, "light_dir", -100.0, 100.0)?;
    let len2 = light_dir[0] * light_dir[0] + light_dir[1] * light_dir[1] + light_dir[2] * light_dir[2];
    if len2 < 1e-6 {
        return Err(o.err("light_dir", ErrorCode::Invalid, "light_dir must be non-zero"));
    }
    Ok(SkyTheme {
        top: parse_hex(o, "top")?,
        horizon: parse_hex(o, "horizon")?,
        void: parse_hex(o, "void")?,
        light_color,
        disc_color,
        light_dir,
        light_intensity: o.num("light_intensity", 0.0, 20.0)? as f32,
    })
}

fn parse_light(o: &Obj) -> Result<LightTheme, DataError> {
    o.only(&["color", "intensity"])?;
    Ok(LightTheme { color: parse_hex(o, "color")?, intensity: o.num("intensity", 0.0, 20.0)? as f32 })
}

fn parse_fog(o: &Obj) -> Result<FogTheme, DataError> {
    o.only(&["color", "start_y", "end_y", "density", "falloff", "sun_scatter"])?;
    Ok(FogTheme {
        color: parse_hex(o, "color")?,
        start_y: o.num("start_y", -500.0, 500.0)? as f32,
        end_y: o.num("end_y", -500.0, 500.0)? as f32,
        density: o.num("density", 0.0, 10.0)? as f32,
        falloff: o.num_or("falloff", 0.35, 0.0, 10.0)? as f32,
        sun_scatter: o.num_or("sun_scatter", 0.15, 0.0, 2.0)? as f32,
    })
}

fn parse_grade(o: &Obj) -> Result<GradeTheme, DataError> {
    o.only(&["exposure", "saturation", "vibrance", "bloom", "bloom_threshold", "lift", "gain", "vignette"])?;
    Ok(GradeTheme {
        exposure: o.num("exposure", 0.05, 10.0)? as f32,
        saturation: o.num("saturation", 0.0, 4.0)? as f32,
        vibrance: o.num("vibrance", -2.0, 2.0)? as f32,
        bloom: o.num("bloom", 0.0, 5.0)? as f32,
        bloom_threshold: o.num_or("bloom_threshold", 1.0, 0.0, 10.0)? as f32,
        lift: parse_vec3_or(o, "lift", [0.0, 0.0, 0.0], -1.0, 1.0)?,
        gain: parse_vec3_or(o, "gain", [1.0, 1.0, 1.0], 0.0, 4.0)?,
        vignette: o.num_or("vignette", 0.25, 0.0, 1.0)? as f32,
    })
}

fn parse_slab(o: &Obj) -> Result<SlabTheme, DataError> {
    o.only(&["top", "cliff_a", "cliff_b", "fissure", "bottom", "graveyard", "chalk", "root_normal", "root_immune", "root_burn", "root_charred", "has_grass"])?;
    Ok(SlabTheme {
        top: parse_hex(o, "top")?,
        cliff_a: parse_hex(o, "cliff_a")?,
        cliff_b: parse_hex(o, "cliff_b")?,
        fissure: parse_hex(o, "fissure")?,
        bottom: parse_hex(o, "bottom")?,
        graveyard: parse_hex(o, "graveyard")?,
        chalk: parse_hex(o, "chalk")?,
        root_normal: parse_hex(o, "root_normal")?,
        root_immune: parse_hex(o, "root_immune")?,
        root_burn: parse_hex(o, "root_burn")?,
        root_charred: parse_hex(o, "root_charred")?,
        has_grass: o.bool("has_grass")?,
    })
}

fn parse_stones(o: &Obj) -> Result<BTreeMap<String, StoneVisual>, DataError> {
    let mut out = BTreeMap::new();
    for (id, v) in o.json.as_object().unwrap_or(&[]) {
        let so = Obj::new(v, o.file, o.path(id))?;
        so.only(&["recipe", "light_color", "light_y", "light_intensity", "light_range", "light_min_tier", "projectile_color", "projectile_shape", "icon_id"])?;
        let projectile_shape = match so.str("projectile_shape")? {
            "bolt" => ProjectileShape::Bolt,
            "orb" => ProjectileShape::Orb,
            "needle" => ProjectileShape::Needle,
            "none" => ProjectileShape::None,
            _ => return Err(so.err("projectile_shape", ErrorCode::BadChoice, "expected \"bolt\", \"orb\", \"needle\" or \"none\"")),
        };
        let visual = StoneVisual {
            recipe: non_empty(&so, "recipe")?,
            light_color: parse_opt_hex(&so, "light_color")?,
            light_y: so.num_or("light_y", 2.5, -20.0, 20.0)? as f32,
            light_intensity: so.num_or("light_intensity", 0.0, 0.0, 20.0)? as f32,
            light_range: so.num_or("light_range", 0.0, 0.0, 50.0)? as f32,
            light_min_tier: so.int_or("light_min_tier", 3, 1, 5)? as u8,
            projectile_color: parse_hex(&so, "projectile_color")?,
            projectile_shape,
            icon_id: non_empty(&so, "icon_id")?,
        };
        if out.insert(id.clone(), visual).is_some() {
            return Err(o.err(id, ErrorCode::Duplicate, format!("duplicate stone visual {id:?}")));
        }
    }
    Ok(out)
}

fn parse_creatures(o: &Obj) -> Result<BTreeMap<String, CreatureVisual>, DataError> {
    let mut out = BTreeMap::new();
    for (id, v) in o.json.as_object().unwrap_or(&[]) {
        let co = Obj::new(v, o.file, o.path(id))?;
        co.only(&["recipe", "anim_set", "scale", "special_s", "death_s", "look", "ragdoll"])?;
        let visual = CreatureVisual {
            recipe: non_empty(&co, "recipe")?,
            anim_set: non_empty(&co, "anim_set")?,
            scale: co.num("scale", 0.1, 10.0)? as f32,
            special_s: co.num("special_s", 0.05, 60.0)? as f32,
            death_s: co.num("death_s", 0.05, 60.0)? as f32,
            look: co.num("look", 0.0, 1.0)? as f32,
            ragdoll: co.bool("ragdoll")?,
        };
        if out.insert(id.clone(), visual).is_some() {
            return Err(o.err(id, ErrorCode::Duplicate, format!("duplicate creature visual {id:?}")));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r##"{
      "id": "map_2",
      "name": "Frozen Wasteland",
      "subtitle": "II · Frozen Wasteland",
      "story_beat": "map_2_intro",
      "music_set": "music/map2_frost_set.json",
      "sky": { "top": "#081324", "horizon": "#253c56", "void": "#040812", "light_color": "#dceaff", "light_dir": [0.6, 0.57, 0.55], "light_intensity": 0.7 },
      "ambient": { "color": "#38506e", "intensity": 1.55 },
      "fill": { "color": "#253c56", "intensity": 0.3 },
      "fog": { "color": "#253c56", "start_y": -14.0, "end_y": -32.0, "density": 0.07 },
      "grade": { "exposure": 1.05, "saturation": 0.85, "vibrance": -0.6, "bloom": 0.55 },
      "slab": {
        "top": "#6d7d8f", "cliff_a": "#3e4c5e", "cliff_b": "#4e6075", "fissure": "#1f2836",
        "bottom": "#475566", "graveyard": "#b8c4d0", "chalk": "#e4edf5",
        "root_normal": "#5a4632", "root_immune": "#3fe0d0", "root_burn": "#ff7a1f", "root_charred": "#1e1c1b",
        "has_grass": false
      },
      "wall_recipe": "recipes/wall_frost.json",
      "tombstone_recipe": "recipes/tombstone.json",
      "fence_recipe": "recipes/graveyard_fence.json",
      "props_style": "frozen",
      "stones": {
        "gelu": {
          "recipe": "recipes/gelu.json",
          "light_color": "#3fe0d0",
          "light_y": 2.8,
          "light_intensity": 1.3,
          "light_range": 3.5,
          "projectile_color": "#b8fff6",
          "projectile_shape": "bolt",
          "icon_id": "gelu"
        },
        "ventus": {
          "recipe": "recipes/ventus.json",
          "light_color": null,
          "projectile_color": "#3fe0d0",
          "projectile_shape": "none",
          "icon_id": "ventus"
        }
      },
      "creatures": {
        "frost_stalker": {
          "recipe": "recipes/frost_stalker.json",
          "anim_set": "anims/frost_stalker.json",
          "scale": 1.15,
          "special_s": 1.1,
          "death_s": 1.7,
          "look": 0.5,
          "ragdoll": false
        }
      }
    }"##;

    #[test]
    fn theme_parses_strictly_and_validates_errors() {
        let t = BiomeTheme::parse(SAMPLE, "theme.json").expect("valid sample theme");
        assert_eq!(t.id, "map_2");
        assert!(!t.slab.has_grass);
        assert_eq!(t.stones["gelu"].light_min_tier, 3);
        assert_eq!(t.stones["ventus"].light_color, None);
        assert_eq!(t.stones["ventus"].projectile_shape, ProjectileShape::None);
        assert_eq!(t.creatures["frost_stalker"].scale, 1.15);

        // Unknown field rejected loudly.
        let bad = SAMPLE.replace("\"props_style\":", "\"prop_style\":");
        let e = BiomeTheme::parse(&bad, "theme.json").unwrap_err();
        assert_eq!((e.code, e.field.as_str()), (ErrorCode::UnknownField, "prop_style"));

        // Malformed hex colour rejected.
        let bad = SAMPLE.replace("#081324", "081324");
        let e = BiomeTheme::parse(&bad, "theme.json").unwrap_err();
        assert_eq!((e.code, e.field.as_str()), (ErrorCode::Invalid, "sky.top"));

        // Zero light direction rejected.
        let bad = SAMPLE.replace("[0.6, 0.57, 0.55]", "[0, 0, 0]");
        let e = BiomeTheme::parse(&bad, "theme.json").unwrap_err();
        assert_eq!((e.code, e.field.as_str()), (ErrorCode::Invalid, "sky.light_dir"));
    }

    #[test]
    fn map_1_theme_matches_classic_palette_and_roster() {
        let t = BiomeTheme::map_1();
        assert_eq!(t.id, "map_1");
        assert!(t.slab.has_grass);
        assert_eq!(t.slab.top, hex(0x5b6470));
        assert_eq!(t.slab.root_immune, hex(0x3fe0d0));
        assert_eq!(t.stones.len(), 4);
        assert_eq!(t.creatures.len(), 4);
        assert_eq!(t.stones["brazier"].light_min_tier, 1);
        assert!(t.creatures["shambler"].ragdoll);
    }
}
