//! A game's style: named palette colours and material presets that recipes refer to by name.
//!
//! Recipes never carry raw material parameters, so a swarm stays on-style: they pick a preset
//! (`carved_stone`, `rune_glow`) and optionally a palette colour. Format (JSON):
//!
//! ```text
//! { "style": "sepulcra",
//!   "palette":   { "carved_highlight": "#aab4c0", ... },
//!   "materials": { "carved_stone": { "color": "#8c96a3", "roughness": 0.75 },
//!                  "wraith": { "kind": "glass", "color": "#9cff4f", "emissive": 0.8, "opacity": 0.35 } },
//!   "roles":     { "coat": "carved_stone" } }
//! ```
//!
//! **Roles** (docs/design/EXEMPLARIA.md, "The look is the project's"): a library entry names what
//! a part is for (`coat`, `claw`, `hull`), never a preset of any one style. [`Style::role`]
//! resolves a role to this style's preset of the same name, else through `roles`, else it is
//! refused with the presets nearest in colour to the role's hint, so the same creature is built
//! in each game's own materials.

use std::collections::BTreeMap;

use specula_core::hash::StableHasher;
use specula_core::Json;

use crate::error::{ErrorCode, RecipeError};
use crate::shape::Rgba;
use crate::texgraph::{self, MicroDetailParams, MicroDetailPreset, TexGraph};

/// How a preset is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaterialKind {
    /// The engine's opaque `standard` material.
    Standard,
    /// The engine's blended `glass` shell (`opacity` is its alpha).
    Glass,
}

/// A material preset: what the engine needs to draw a part.
#[derive(Clone, Debug, PartialEq)]
pub struct MaterialPreset {
    pub kind: MaterialKind,
    /// sRGB base colour (vertex colours replace it per vertex; this is the default).
    pub color: Rgba,
    pub roughness: f32,
    pub metallic: f32,
    /// Emission as a multiple of the colour (0 = none).
    pub emissive: f32,
    /// Highlight strength.
    pub specular: f32,
    /// Opacity of `glass`.
    pub opacity: f32,
}

/// Optional procedural organic surface micro-detail attached to a material preset.
#[derive(Clone, Debug, PartialEq)]
pub struct MicroDetailConfig {
    pub preset: MicroDetailPreset,
    pub size: u32,
    pub seed: u64,
    pub normal_strength: Option<f32>,
    pub roughness_base: Option<f32>,
    pub color_variation: Option<f32>,
    pub ao_strength: Option<f32>,
}

impl MicroDetailConfig {
    pub fn from_preset(preset: MicroDetailPreset) -> Self {
        Self {
            preset,
            size: texgraph::DEFAULT_SIZE,
            seed: 1,
            normal_strength: None,
            roughness_base: None,
            color_variation: None,
            ao_strength: None,
        }
    }

    /// Build a [`TexGraph`] tinted by `base_color` using this config's overrides over preset defaults.
    pub fn to_graph(&self, base_color: Rgba) -> TexGraph {
        let mut p = MicroDetailParams::for_preset(self.preset, base_color);
        p.size = self.size;
        p.seed = self.seed;
        if let Some(v) = self.normal_strength {
            p.normal_strength = v;
        }
        if let Some(v) = self.roughness_base {
            p.roughness_base = v;
        }
        if let Some(v) = self.color_variation {
            p.color_variation = v;
        }
        if let Some(v) = self.ao_strength {
            p.ao_strength = v;
        }
        TexGraph::organic_preset(&p)
    }
}

/// Optional anisotropic hair/fur shading metadata attached to a material preset (kept separate from
/// [`MaterialKind`] so existing material consumers stay backward-compatible).
#[derive(Clone, Debug, PartialEq)]
pub struct HairStyleMeta {
    /// Kajiya-Kay / Marschner-style secondary sheen strength (`0.0..=1.0`).
    pub sheen: f32,
    /// Strand tangent anisotropy (`0.0..=1.0`).
    pub anisotropy: f32,
    /// Optional darker root tint (`#rrggbb`).
    pub root_color: Option<Rgba>,
    /// Optional lighter tip tint (`#rrggbb`).
    pub tip_color: Option<Rgba>,
    /// Optional micro-detail surface preset (typically `fur` or `feathers`).
    pub micro_detail: Option<MicroDetailPreset>,
    /// Optional built-in optical preset (`black`, `brown`, `auburn`, `blonde`, `silver`, `fur`, `anime`).
    pub preset: Option<String>,
    /// Optional Chiang 2016 / pbrt-v4 eumelanin concentration (`0.0..=10.0`).
    pub eumelanin: Option<f32>,
    /// Optional Chiang 2016 / pbrt-v4 pheomelanin concentration (`0.0..=10.0`).
    pub pheomelanin: Option<f32>,
    /// Optional Marschner primary cuticle tilt `α_R` in degrees (`-15.0..=15.0`).
    pub cuticle_tilt_deg: Option<f32>,
    /// Optional longitudinal roughness shift (`-0.5..=0.5`).
    pub roughness_shift: Option<f32>,
    /// Optional Yan 2015 animal-fur medulla scatter strength (`0.0..=1.0`).
    pub medulla_scatter: Option<f32>,
    /// Optional anime/stylised cel halo band strength (`0.0..=1.0`).
    pub stylised_band: Option<f32>,
    /// Optional alpha cutoff (`0.0..=1.0`) for textured strand cards.
    pub alpha_cutoff: Option<f32>,
}

impl Default for HairStyleMeta {
    fn default() -> Self {
        Self {
            sheen: 0.35,
            anisotropy: 0.65,
            root_color: None,
            tip_color: None,
            micro_detail: None,
            preset: None,
            eumelanin: None,
            pheomelanin: None,
            cuticle_tilt_deg: None,
            roughness_shift: None,
            medulla_scatter: None,
            stylised_band: None,
            alpha_cutoff: None,
        }
    }
}

/// Optional skin subsurface-scattering metadata attached to a material preset (`"skin"`: a preset
/// name or an object). The engine turns it into `specula_gpu::SkinStyle` (scatter tint, wrap
/// strength, sebum lobe, baked cavity AO); every field left `None` takes the preset's value.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SkinStyleMeta {
    /// Built-in preset (`realistic`, `fitzpatrick_1`..`fitzpatrick_6`, `anime`); `None` = realistic.
    pub preset: Option<String>,
    /// sRGB tint of light scattered under the skin.
    pub scatter_color: Option<Rgba>,
    /// Wrap width and translucency (`0.0..=1.0`).
    pub scatter_strength: Option<f32>,
    /// Weight of the tight oily (sebum) specular lobe (`0.0..=1.0`).
    pub dual_spec_lobe: Option<f32>,
    /// The atlas's metallic-roughness red channel is baked cavity occlusion.
    pub orm_ao: Option<bool>,
}

/// Skin preset names a style may name (the engine's `specula_gpu::SKIN_PRESETS`).
pub const SKIN_PRESET_NAMES: [&str; 8] =
    ["realistic", "fitzpatrick_1", "fitzpatrick_2", "fitzpatrick_3", "fitzpatrick_4", "fitzpatrick_5", "fitzpatrick_6", "anime"];

impl SkinStyleMeta {
    /// Feeds every field into `h` (a model's content hash).
    pub fn hash_into(&self, h: &mut StableHasher) {
        h.write_str(self.preset.as_deref().unwrap_or(""));
        for v in self.scatter_color.iter().flatten().chain(&self.scatter_strength).chain(&self.dual_spec_lobe) {
            h.write_u32(v.to_bits());
        }
        h.write_u8(self.scatter_color.is_some() as u8 | (self.scatter_strength.is_some() as u8) << 1 | (self.dual_spec_lobe.is_some() as u8) << 2);
        h.write_u8(self.orm_ao.map_or(2, u8::from));
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Style {
    pub name: String,
    pub palette: BTreeMap<String, Rgba>,
    pub materials: BTreeMap<String, MaterialPreset>,
    /// A role (what a library entry's part is for) to one of `materials` by name.
    pub roles: BTreeMap<String, String>,
    /// Optional organic surface micro-detail preset configuration keyed by material name.
    pub micro_details: BTreeMap<String, MicroDetailConfig>,
    /// Optional hair shading metadata keyed by material name.
    pub hair_styles: BTreeMap<String, HairStyleMeta>,
    /// Optional skin subsurface-scattering metadata keyed by material name (`"skin"` field).
    pub skin_styles: BTreeMap<String, SkinStyleMeta>,
    /// Materials that explicitly opted out of skin SSS (`"skin": false` / `"skin_sss": false`),
    /// preventing automatic atlas-tier SSS injection.
    pub skin_opt_out: std::collections::BTreeSet<String>,
    /// The project's character surface tier (`"surface_tier"`: `auto | parts | atlas`; `None` = auto).
    pub surface_tier: Option<crate::atlas_bake::SurfaceTier>,
    /// The project's procedural atlas size (`"atlas_size"`: 256, 512 or 1024; `None` = by tier).
    pub atlas_size: Option<u32>,
}

/// Presets [`RoleMissing`] names: the nearest in colour to the role's hint.
pub const ROLE_NEAREST: usize = 3;

/// A role the style can't resolve: no preset of its name and no line in `roles`.
#[derive(Clone, Debug, PartialEq)]
pub struct RoleMissing {
    pub role: String,
    /// The style's presets nearest in colour to the hint (at most [`ROLE_NEAREST`]; by name when
    /// there is no hint).
    pub nearest: Vec<String>,
}

impl std::fmt::Display for RoleMissing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "the style has no preset for the role '{}': add \"roles\": {{\"{}\": PRESET}} to style.json", self.role, self.role)?;
        if !self.nearest.is_empty() {
            write!(f, " (nearest presets by colour: {})", self.nearest.join(", "))?;
        }
        Ok(())
    }
}

/// `#rrggbb` or `#rrggbbaa` → sRGB 0..1.
pub fn parse_hex(s: &str) -> Option<Rgba> {
    let h = s.strip_prefix('#')?;
    if !(h.len() == 6 || h.len() == 8) || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok().map(|v| v as f32 / 255.0);
    Some([byte(0)?, byte(2)?, byte(4)?, if h.len() == 8 { byte(6)? } else { 1.0 }])
}

fn style_err(path: &str, msg: impl Into<String>) -> RecipeError {
    RecipeError::new(path, ErrorCode::Style, msg)
}

impl Style {
    pub fn parse(text: &str) -> Result<Style, RecipeError> {
        let json = Json::parse(text).map_err(|e| RecipeError::new("", ErrorCode::Json, e.message.clone()).with_offset(e.offset))?;
        crate::error::check_duplicate_keys(&json, "")?;
        let obj = json.as_object().ok_or_else(|| style_err("", "style must be a JSON object"))?;
        let mut style = Style::default();
        for (k, v) in obj {
            match k.as_str() {
                "style" => style.name = v.as_str().ok_or_else(|| style_err("style", "must be a string"))?.to_string(),
                "description" | "proposals" => {}
                "palette" => {
                    for (name, c) in v.as_object().ok_or_else(|| style_err("palette", "must be an object"))? {
                        let path = format!("palette.{name}");
                        let col = c.as_str().and_then(parse_hex).ok_or_else(|| style_err(&path, "must be \"#rrggbb\""))?;
                        style.palette.insert(name.clone(), col);
                    }
                }
                "materials" => {
                    for (name, m) in v.as_object().ok_or_else(|| style_err("materials", "must be an object"))? {
                        let path = format!("materials.{name}");
                        let (preset, micro, hair, skin, skin_off) = parse_material(&path, m)?;
                        style.materials.insert(name.clone(), preset);
                        if let Some(mc) = micro {
                            style.micro_details.insert(name.clone(), mc);
                        }
                        if let Some(hm) = hair {
                            style.hair_styles.insert(name.clone(), hm);
                        }
                        if let Some(sk) = skin {
                            style.skin_styles.insert(name.clone(), sk);
                        } else if skin_off {
                            style.skin_opt_out.insert(name.clone());
                        }
                    }
                }
                "surface_tier" => {
                    let t = v.as_str().and_then(crate::atlas_bake::SurfaceTier::parse);
                    style.surface_tier = Some(t.ok_or_else(|| style_err("surface_tier", "must be \"auto\", \"parts\" or \"atlas\""))?);
                }
                "atlas_size" => {
                    let n = v.as_f64().filter(|n| crate::atlas_bake::ATLAS_SIZES.iter().any(|s| f64::from(*s) == *n));
                    style.atlas_size = Some(n.ok_or_else(|| RecipeError::new("atlas_size", ErrorCode::OutOfRange, "must be 256, 512 or 1024"))? as u32);
                }
                "roles" => {
                    for (role, to) in v.as_object().ok_or_else(|| style_err("roles", "must be an object: {\"coat\": PRESET}"))? {
                        let to = to.as_str().ok_or_else(|| style_err(&format!("roles.{role}"), "must be a material preset's name"))?;
                        style.roles.insert(role.clone(), to.to_string());
                    }
                }
                // The library of effects' section (specula-effectus reads it: which palette colour
                // a family's role takes, and the project's gore setting); models don't use it.
                "effects" => {
                    let o = v.as_object().ok_or_else(|| style_err("effects", "must be an object: {family: {role: palette colour}, gore: \"on\" | \"off\" | \"#rrggbb\"}"))?;
                    if let Some((_, g)) = o.iter().find(|(k, _)| k == "gore") {
                        // One rule with the library of effects (specula_effectus::Gore::parse): a
                        // colour is #rrggbb, six digits; an alpha (#rrggbbaa) is refused, since
                        // blood is recoloured, never made see-through.
                        let ok = g.is_null() || g.as_str().is_some_and(|s| s == "on" || s == "off" || (s.len() == 7 && parse_hex(s).is_some()));
                        if !ok {
                            return Err(style_err("effects.gore", "is \"on\", \"off\" or a colour \"#rrggbb\" (blood recoloured; six digits, no alpha): the project owner's choice"));
                        }
                    }
                }
                other => return Err(RecipeError::new(other, ErrorCode::UnknownField, "style accepts style, description, proposals, palette, materials, roles, effects, surface_tier, atlas_size")),
            }
        }
        // (Checked once every preset is read: `roles` may come before `materials`.)
        for (role, to) in &style.roles {
            if !style.materials.contains_key(to) {
                let names: Vec<&str> = style.materials.keys().map(String::as_str).collect();
                return Err(RecipeError::new(format!("roles.{role}"), ErrorCode::UnknownMaterial, format!("'{to}' is not a preset ({})", names.join(", "))));
            }
        }
        Ok(style)
    }

    /// The preset a role is drawn with: the preset of the role's own name, else the one `roles`
    /// names; else refused with the presets nearest in colour to `hint` (sRGB, `#rrggbb`).
    pub fn role(&self, role: &str, hint: Option<&str>) -> Result<&str, RoleMissing> {
        if let Some((name, _)) = self.materials.get_key_value(role) {
            return Ok(name);
        }
        if let Some(to) = self.roles.get(role) {
            return Ok(to);
        }
        Err(RoleMissing { role: role.to_string(), nearest: self.nearest_presets(hint.and_then(parse_hex), ROLE_NEAREST) })
    }

    /// A scoped preset for `"{scope}.{role}"` (`materials` first, then `roles`), or `None` when
    /// the style does not override `role` for `scope`.
    pub fn scoped_role(&self, scope: &str, role: &str) -> Option<&str> {
        if scope.is_empty() {
            return None;
        }
        let key = format!("{scope}.{role}");
        if let Some((name, _)) = self.materials.get_key_value(&key) {
            return Some(name);
        }
        self.roles.get(&key).map(String::as_str)
    }

    /// The preset `role` is drawn with for a named kind/species `scope`: checks `"{scope}.{role}"`
    /// in `materials` and `roles` first, falling back to unscoped [`Style::role`].
    pub fn role_for(&self, scope: &str, role: &str, hint: Option<&str>) -> Result<&str, RoleMissing> {
        if let Some(preset) = self.scoped_role(scope, role) {
            return Ok(preset);
        }
        self.role(role, hint)
    }

    /// Up to `n` presets nearest in colour to `hint` (squared distance in sRGB, ties by name),
    /// or the first `n` by name without one.
    pub fn nearest_presets(&self, hint: Option<Rgba>, n: usize) -> Vec<String> {
        let mut all: Vec<(f32, &String)> = self
            .materials
            .iter()
            .map(|(name, m)| (hint.map_or(0.0, |h| (0..3).map(|i| (m.color[i] - h[i]) * (m.color[i] - h[i])).sum()), name))
            .collect();
        all.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(b.1)));
        all.into_iter().take(n).map(|(_, name)| name.clone()).collect()
    }

    /// A colour by `#hex`, palette name or material name (its base colour).
    pub fn color(&self, name: &str) -> Option<Rgba> {
        if name.starts_with('#') {
            return parse_hex(name);
        }
        self.palette.get(name).copied().or_else(|| self.materials.get(name).map(|m| m.color))
    }

    /// A scoped colour for `"{scope}.{name}"` (`palette`, `materials`, then `roles`), or `None`
    /// when the style does not override `name` for `scope`.
    pub fn scoped_color(&self, scope: &str, name: &str) -> Option<Rgba> {
        if scope.is_empty() || name.starts_with('#') {
            return None;
        }
        let key = format!("{scope}.{name}");
        if let Some(c) = self.palette.get(&key).copied() {
            return Some(c);
        }
        if let Some(m) = self.materials.get(&key) {
            return Some(m.color);
        }
        self.roles.get(&key).and_then(|to| self.materials.get(to).map(|m| m.color))
    }

    /// A colour for `name` scoped to `scope`: checks `"{scope}.{name}"` in `palette`, `materials`,
    /// and `roles` before falling back to unscoped `palette`, `materials`, and `roles`.
    pub fn color_for(&self, scope: &str, name: &str) -> Option<Rgba> {
        if name.starts_with('#') {
            return parse_hex(name);
        }
        self.scoped_color(scope, name)
            .or_else(|| self.color(name))
            .or_else(|| self.roles.get(name).and_then(|to| self.materials.get(to).map(|m| m.color)))
    }

    /// Optional organic micro-detail configuration attached to `material`.
    pub fn micro_detail(&self, material: &str) -> Option<&MicroDetailConfig> {
        self.micro_details.get(material)
    }

    /// Build the procedural [`TexGraph`] for `material`'s organic micro-detail preset, if configured.
    pub fn micro_detail_graph(&self, material: &str) -> Option<TexGraph> {
        let cfg = self.micro_details.get(material)?;
        let mat = self.materials.get(material)?;
        Some(cfg.to_graph(mat.color))
    }

    /// Optional anisotropic hair/fur shading metadata attached to `material`.
    pub fn hair_meta(&self, material: &str) -> Option<&HairStyleMeta> {
        self.hair_styles.get(material)
    }

    /// Optional skin subsurface-scattering metadata attached to `material`.
    pub fn skin_meta(&self, material: &str) -> Option<&SkinStyleMeta> {
        self.skin_styles.get(material)
    }

    /// Whether `material` explicitly opted out of skin SSS (`"skin": false` / `"skin_sss": false`).
    pub fn skin_opted_out(&self, material: &str) -> bool {
        self.skin_opt_out.contains(material)
    }
}

fn parse_skin_meta(path: &str, v: &Json) -> Result<Option<SkinStyleMeta>, RecipeError> {
    if let Some(enabled) = v.as_bool() {
        return Ok(enabled.then(SkinStyleMeta::default));
    }
    let preset = |fpath: &str, name: &str| {
        if SKIN_PRESET_NAMES.contains(&name) {
            Ok(name.to_string())
        } else {
            Err(style_err(fpath, format!("must be one of: {}", SKIN_PRESET_NAMES.join(", "))))
        }
    };
    if let Some(name) = v.as_str() {
        return Ok(Some(SkinStyleMeta { preset: Some(preset(path, name)?), ..Default::default() }));
    }
    let obj = v.as_object().ok_or_else(|| style_err(path, "skin must be a boolean, preset name or object"))?;
    let mut s = SkinStyleMeta::default();
    for (k, val) in obj {
        let fpath = format!("{path}.{k}");
        let unit = || {
            val.as_f64()
                .map(|x| x as f32)
                .filter(|x| x.is_finite() && (0.0..=1.0).contains(x))
                .ok_or_else(|| RecipeError::new(fpath.as_str(), ErrorCode::OutOfRange, "must be a number in 0..=1"))
        };
        match k.as_str() {
            "preset" => s.preset = Some(preset(&fpath, val.as_str().ok_or_else(|| style_err(&fpath, "must be a skin preset name string"))?)?),
            "scatter_color" => {
                s.scatter_color = Some(val.as_str().and_then(parse_hex).ok_or_else(|| style_err(&fpath, "must be \"#rrggbb\""))?);
            }
            "scatter_strength" => s.scatter_strength = Some(unit()?),
            "dual_spec_lobe" => s.dual_spec_lobe = Some(unit()?),
            "orm_ao" => s.orm_ao = Some(val.as_bool().ok_or_else(|| style_err(&fpath, "must be true or false"))?),
            _ => {
                return Err(RecipeError::new(fpath, ErrorCode::UnknownField, "skin fields: preset, scatter_color, scatter_strength, dual_spec_lobe, orm_ao"));
            }
        }
    }
    Ok(Some(s))
}

fn parse_micro_detail(path: &str, v: &Json) -> Result<MicroDetailConfig, RecipeError> {
    if let Some(name) = v.as_str() {
        let preset = MicroDetailPreset::parse(name)
            .ok_or_else(|| style_err(path, "micro_detail preset must be one of: skin, fur, scales, feathers, chitin, horn_claw"))?;
        return Ok(MicroDetailConfig::from_preset(preset));
    }
    let obj = v.as_object().ok_or_else(|| style_err(path, "micro_detail must be a preset name or object"))?;
    let mut preset: Option<MicroDetailPreset> = None;
    let mut cfg = MicroDetailConfig::from_preset(MicroDetailPreset::Skin);
    for (k, val) in obj {
        let fpath = format!("{path}.{k}");
        let ranged = |lo: f32, hi: f32| {
            val.as_f64()
                .map(|x| x as f32)
                .filter(|x| x.is_finite() && *x >= lo && *x <= hi)
                .ok_or_else(|| RecipeError::new(fpath.as_str(), ErrorCode::OutOfRange, format!("must be a number in {lo}..={hi}")))
        };
        match k.as_str() {
            "preset" => {
                let name = val.as_str().ok_or_else(|| style_err(&fpath, "must be a string"))?;
                preset = Some(
                    MicroDetailPreset::parse(name)
                        .ok_or_else(|| style_err(&fpath, "must be one of: skin, fur, scales, feathers, chitin, horn_claw"))?,
                );
            }
            "size" => {
                let s = ranged(texgraph::MIN_SIZE as f32, texgraph::MAX_SIZE as f32)?;
                if crate::dmath::fract(s) != 0.0 || !(s as u32).is_power_of_two() {
                    return Err(RecipeError::new(
                        &fpath,
                        ErrorCode::OutOfRange,
                        format!("size must be a power of two in {}..={}", texgraph::MIN_SIZE, texgraph::MAX_SIZE),
                    ));
                }
                cfg.size = s as u32;
            }
            "seed" => {
                let n = val
                    .as_f64()
                    .filter(|x| x.is_finite() && *x >= 0.0 && *x <= (u32::MAX as f64) && crate::dmath::fract(*x as f32) == 0.0)
                    .ok_or_else(|| RecipeError::new(&fpath, ErrorCode::OutOfRange, "seed must be a non-negative integer"))?;
                cfg.seed = n as u64;
            }
            "normal_strength" => cfg.normal_strength = Some(ranged(0.0, 16.0)?),
            "roughness_base" => cfg.roughness_base = Some(ranged(0.05, 0.95)?),
            "color_variation" => cfg.color_variation = Some(ranged(0.0, 0.5)?),
            "ao_strength" => cfg.ao_strength = Some(ranged(0.0, 1.0)?),
            _ => {
                return Err(RecipeError::new(
                    fpath,
                    ErrorCode::UnknownField,
                    "micro_detail fields: preset, size, seed, normal_strength, roughness_base, color_variation, ao_strength",
                ));
            }
        }
    }
    cfg.preset = preset.ok_or_else(|| RecipeError::new(format!("{path}.preset"), ErrorCode::MissingField, "micro_detail object requires preset"))?;
    Ok(cfg)
}

fn parse_hair_meta(path: &str, v: &Json) -> Result<HairStyleMeta, RecipeError> {
    let obj = v.as_object().ok_or_else(|| style_err(path, "hair metadata must be an object"))?;
    let mut h = HairStyleMeta::default();
    for (k, val) in obj {
        let fpath = format!("{path}.{k}");
        let ranged = |lo: f32, hi: f32| {
            val.as_f64()
                .map(|x| x as f32)
                .filter(|x| x.is_finite() && *x >= lo && *x <= hi)
                .ok_or_else(|| RecipeError::new(fpath.as_str(), ErrorCode::OutOfRange, format!("must be a number in {lo}..={hi}")))
        };
        match k.as_str() {
            "sheen" => h.sheen = ranged(0.0, 1.0)?,
            "anisotropy" => h.anisotropy = ranged(0.0, 1.0)?,
            "root_color" => {
                h.root_color = Some(val.as_str().and_then(parse_hex).ok_or_else(|| style_err(&fpath, "must be \"#rrggbb\""))?);
            }
            "tip_color" => {
                h.tip_color = Some(val.as_str().and_then(parse_hex).ok_or_else(|| style_err(&fpath, "must be \"#rrggbb\""))?);
            }
            "micro_detail" => {
                let name = val.as_str().ok_or_else(|| style_err(&fpath, "must be a preset name string"))?;
                h.micro_detail = Some(
                    MicroDetailPreset::parse(name)
                        .ok_or_else(|| style_err(&fpath, "must be one of: skin, fur, scales, feathers, chitin, horn_claw"))?,
                );
            }
            "preset" => {
                let name = val.as_str().ok_or_else(|| style_err(&fpath, "must be a hair preset name string"))?;
                if !matches!(name, "black" | "brown" | "auburn" | "blonde" | "silver" | "fur" | "anime") {
                    return Err(style_err(&fpath, "must be one of: black, brown, auburn, blonde, silver, fur, anime"));
                }
                h.preset = Some(name.to_string());
            }
            "eumelanin" => h.eumelanin = Some(ranged(0.0, 10.0)?),
            "pheomelanin" => h.pheomelanin = Some(ranged(0.0, 10.0)?),
            "cuticle_tilt_deg" => h.cuticle_tilt_deg = Some(ranged(-15.0, 15.0)?),
            "roughness_shift" => h.roughness_shift = Some(ranged(-0.5, 0.5)?),
            "medulla_scatter" => h.medulla_scatter = Some(ranged(0.0, 1.0)?),
            "stylised_band" => h.stylised_band = Some(ranged(0.0, 1.0)?),
            "alpha_cutoff" => h.alpha_cutoff = Some(ranged(0.0, 1.0)?),
            _ => {
                return Err(RecipeError::new(
                    fpath,
                    ErrorCode::UnknownField,
                    "hair fields: preset, sheen, anisotropy, root_color, tip_color, micro_detail, eumelanin, pheomelanin, cuticle_tilt_deg, roughness_shift, medulla_scatter, stylised_band, alpha_cutoff",
                ));
            }
        }
    }
    Ok(h)
}

/// A material's preset and its optional micro-detail, hair, skin metadata, and explicit skin opt-out.
type ParsedMaterial = (MaterialPreset, Option<MicroDetailConfig>, Option<HairStyleMeta>, Option<SkinStyleMeta>, bool);

fn parse_material(path: &str, m: &Json) -> Result<ParsedMaterial, RecipeError> {
    let obj = m.as_object().ok_or_else(|| style_err(path, "material must be an object"))?;
    let mut p = MaterialPreset {
        kind: MaterialKind::Standard,
        color: [1.0; 4],
        roughness: 0.8,
        metallic: 0.0,
        emissive: 0.0,
        specular: 0.25,
        opacity: 1.0,
    };
    let mut micro: Option<MicroDetailConfig> = None;
    let mut hair: Option<HairStyleMeta> = None;
    let mut skin: Option<SkinStyleMeta> = None;
    let mut skin_seen = false;
    let mut skin_off = false;
    for (k, v) in obj {
        let fpath = format!("{path}.{k}");
        let num = |lo: f32, hi: f32| {
            v.as_f64()
                .map(|x| x as f32)
                .filter(|x| *x >= lo && *x <= hi)
                .ok_or_else(|| RecipeError::new(fpath.as_str(), ErrorCode::OutOfRange, format!("must be a number in {lo}..={hi}")))
        };
        match k.as_str() {
            "kind" => {
                p.kind = match v.as_str() {
                    Some("standard") => MaterialKind::Standard,
                    Some("glass") => MaterialKind::Glass,
                    _ => return Err(style_err(&fpath, "must be \"standard\" or \"glass\"")),
                }
            }
            "color" => p.color = v.as_str().and_then(parse_hex).ok_or_else(|| style_err(&fpath, "must be \"#rrggbb\""))?,
            "roughness" => p.roughness = num(0.0, 1.0)?,
            "metallic" => p.metallic = num(0.0, 1.0)?,
            "emissive" => p.emissive = num(0.0, 100.0)?,
            "specular" => p.specular = num(0.0, 1.0)?,
            "opacity" => p.opacity = num(0.0, 1.0)?,
            "micro_detail" => micro = Some(parse_micro_detail(&fpath, v)?),
            "hair" => hair = Some(parse_hair_meta(&fpath, v)?),
            "skin" | "skin_sss" => {
                if skin_seen {
                    return Err(style_err(&fpath, "material already specifies skin / skin_sss"));
                }
                skin_seen = true;
                skin = parse_skin_meta(&fpath, v)?;
                if skin.is_none() {
                    skin_off = true;
                }
            }
            "notes" => {}
            _ => return Err(RecipeError::new(fpath, ErrorCode::UnknownField, "material fields: kind, color, roughness, metallic, emissive, specular, opacity, micro_detail, hair, skin, skin_sss, notes")),
        }
    }
    Ok((p, micro, hair, skin, skin_off))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_palette_and_materials() {
        let s = Style::parse(
            r##"{"style":"t","palette":{"pale":"#b8fff6"},"materials":{"stone":{"color":"#8c96a3","roughness":0.75},
                "ghost":{"kind":"glass","color":"#9cff4f80","opacity":0.35}}}"##,
        )
        .unwrap();
        assert_eq!(s.color("pale").unwrap()[0], 0xb8 as f32 / 255.0);
        assert_eq!(s.color("stone").unwrap()[2], 0xa3 as f32 / 255.0);
        assert_eq!(s.color("#ff000080").unwrap(), [1.0, 0.0, 0.0, 128.0 / 255.0]);
        assert_eq!(s.materials["ghost"].kind, MaterialKind::Glass);
        assert!(s.color("nope").is_none());
        assert!(parse_hex("#12345").is_none() && parse_hex("123456").is_none() && parse_hex("#gg0000").is_none());
    }

    #[test]
    fn roles_resolve_by_name_then_table_else_nearest() {
        let s = Style::parse(r##"{"roles":{"coat":"fur"},"materials":{"fur":{"color":"#776a5a"},"bone":{"color":"#e0d8c0"},"claw":{"color":"#2a2420"},"ice":{"color":"#a0d0ff"}}}"##).unwrap();
        assert_eq!(s.role("claw", None), Ok("claw"), "a preset of the role's own name");
        assert_eq!(s.role("coat", Some("#000000")), Ok("fur"), "through the table");
        let miss = s.role("underside", Some("#b8ab98")).unwrap_err();
        assert_eq!(miss.nearest, ["bone", "fur", "ice"], "nearest by colour to the hint");
        assert!(miss.to_string().contains("\"roles\"") && miss.to_string().contains("underside"), "{miss}");
        assert_eq!(s.role("eye", None).unwrap_err().nearest, ["bone", "claw", "fur"], "by name with no hint");
        let bad = Style::parse(r##"{"roles":{"coat":"felt"},"materials":{"fur":{"color":"#776a5a"}}}"##).unwrap_err();
        assert_eq!((bad.code, bad.path.as_str()), (ErrorCode::UnknownMaterial, "roles.coat"));
        assert_eq!(Style::parse(r#"{"roles":{"coat":3}}"#).unwrap_err().path, "roles.coat");
    }

    #[test]
    fn rejects_bad_fields() {
        assert_eq!(Style::parse(r##"{"materials":{"a":{"colour":"#000000"}}}"##).unwrap_err().code, ErrorCode::UnknownField);
        assert_eq!(Style::parse(r#"{"palette":{"a":"red"}}"#).unwrap_err().path, "palette.a");
        assert_eq!(Style::parse("{").unwrap_err().code, ErrorCode::Json);
    }

    /// The gore setting is one rule here and in the library of effects: on, off or a colour of
    /// six digits; an alpha is refused (it was accepted here and read as unset there).
    #[test]
    fn the_gore_setting_is_on_off_or_six_digits() {
        for ok in [r#""on""#, r#""off""#, r##""#20a020""##, "null"] {
            assert!(Style::parse(&format!(r#"{{"effects": {{"gore": {ok}}}}}"#)).is_ok(), "{ok}");
        }
        for bad in [r##""#20a02080""##, r##""#2a2""##, r#""red""#, "1"] {
            assert_eq!(Style::parse(&format!(r#"{{"effects": {{"gore": {bad}}}}}"#)).unwrap_err().path, "effects.gore", "{bad}");
        }
    }

    #[test]
    fn scoped_roles_override_species_without_affecting_fallback() {
        let s = Style::parse(
            r##"{
              "palette": { "arctic_wolf.eye": "#4a80b0" },
              "materials": {
                "fur": { "color": "#776a5a" },
                "snow_fur": { "color": "#f0f4f8" },
                "grey_wolf.coat": { "color": "#6e6c6a" }
              },
              "roles": {
                "coat": "fur",
                "bear.coat": "snow_fur"
              }
            }"##,
        )
        .unwrap();
        assert_eq!(s.role_for("bear", "coat", None), Ok("snow_fur"), "scoped role in roles table");
        assert_eq!(s.role_for("grey_wolf", "coat", None), Ok("grey_wolf.coat"), "scoped material preset");
        assert_eq!(s.role_for("fox", "coat", None), Ok("fur"), "unscoped fallback for other species");
        assert_eq!(s.color_for("bear", "coat"), Some(s.materials["snow_fur"].color));
        assert_eq!(s.color_for("grey_wolf", "coat"), Some(s.materials["grey_wolf.coat"].color));
        assert_eq!(s.color_for("fox", "coat"), Some(s.materials["fur"].color));
        assert_eq!(s.color_for("arctic_wolf", "eye"), s.palette.get("arctic_wolf.eye").copied());
        assert_eq!(s.scoped_role("fox", "coat"), None);
    }

    #[test]
    fn parses_skin_metadata_surface_tier_and_atlas_size() {
        let s = Style::parse(
            r##"{ "surface_tier": "atlas", "atlas_size": 1024,
                  "materials": { "skin": { "color": "#8d5a3c", "skin": { "preset": "fitzpatrick_5", "scatter_color": "#e04020", "scatter_strength": 0.3, "dual_spec_lobe": 0.6, "orm_ao": false } },
                                 "sss_on": { "color": "#d6a488", "skin_sss": true },
                                 "sss_off": { "color": "#d6a488", "skin_sss": false },
                                 "toon": { "color": "#ffd8c0", "skin": "anime" }, "stone": { "color": "#808080" } } }"##,
        )
        .unwrap();
        assert_eq!((s.surface_tier, s.atlas_size), (Some(crate::atlas_bake::SurfaceTier::Atlas), Some(1024)));
        assert_eq!(s.skin_meta("sss_on"), Some(&SkinStyleMeta::default()));
        assert!(s.skin_meta("sss_off").is_none());
        let k = s.skin_meta("skin").unwrap();
        assert_eq!(k.preset.as_deref(), Some("fitzpatrick_5"));
        assert_eq!((k.scatter_strength, k.dual_spec_lobe, k.orm_ao), (Some(0.3), Some(0.6), Some(false)));
        assert_eq!(k.scatter_color.unwrap()[0], 0xe0 as f32 / 255.0);
        assert_eq!(s.skin_meta("toon").unwrap(), &SkinStyleMeta { preset: Some("anime".into()), ..Default::default() });
        assert!(s.skin_meta("stone").is_none());
        let defaults = Style::parse(r#"{"materials":{}}"#).unwrap();
        assert_eq!((defaults.surface_tier, defaults.atlas_size), (None, None));
        // Hashes differ by every field.
        let hash = |m: &SkinStyleMeta| {
            let mut h = StableHasher::new();
            m.hash_into(&mut h);
            h.finish()
        };
        assert_ne!(hash(k), hash(&SkinStyleMeta { orm_ao: Some(true), ..k.clone() }));
        assert_ne!(hash(&SkinStyleMeta::default()), hash(&SkinStyleMeta { orm_ao: Some(true), ..Default::default() }));
        // Validation errors.
        for (bad, path) in [
            (r##"{"materials":{"a":{"skin":"plastic"}}}"##, "materials.a.skin"),
            (r##"{"materials":{"a":{"skin":{"scatter_strength":1.5}}}}"##, "materials.a.skin.scatter_strength"),
            (r##"{"materials":{"a":{"skin":{"glow":1}}}}"##, "materials.a.skin.glow"),
            (r##"{"materials":{"a":{"skin":{"orm_ao":1}}}}"##, "materials.a.skin.orm_ao"),
            (r#"{"surface_tier":"ultra"}"#, "surface_tier"),
            (r#"{"atlas_size":300}"#, "atlas_size"),
        ] {
            assert_eq!(Style::parse(bad).unwrap_err().path, path, "{bad}");
        }
    }

    #[test]
    fn parses_organic_micro_detail_and_hair_metadata_and_bakes() {
        let s = Style::parse(
            r##"{
              "style": "organic_test",
              "materials": {
                "human_skin": { "color": "#d6a488", "roughness": 0.48, "micro_detail": "skin" },
                "dragon_hide": {
                  "color": "#3d5c3a",
                  "micro_detail": {
                    "preset": "scales",
                    "size": 64,
                    "seed": 9,
                    "normal_strength": 4.0,
                    "roughness_base": 0.36,
                    "color_variation": 0.15,
                    "ao_strength": 0.7
                  }
                },
                "head_hair": {
                  "color": "#3a281c",
                  "roughness": 0.62,
                  "hair": {
                    "sheen": 0.45,
                    "anisotropy": 0.75,
                    "root_color": "#211610",
                    "tip_color": "#583d2b",
                    "micro_detail": "fur"
                  }
                }
              }
            }"##,
        )
        .unwrap();

        assert_eq!(s.micro_detail("human_skin").unwrap().preset, MicroDetailPreset::Skin);
        let dragon = s.micro_detail("dragon_hide").unwrap();
        assert_eq!((dragon.preset, dragon.size, dragon.seed), (MicroDetailPreset::Scales, 64, 9));
        let graph = s.micro_detail_graph("dragon_hide").unwrap();
        let set = texgraph::bake(&graph, 2).unwrap();
        assert_eq!(set.size, 64);
        assert!(set.normal.is_some());

        let hair = s.hair_meta("head_hair").unwrap();
        assert!((hair.sheen - 0.45).abs() < 1e-6);
        assert!((hair.anisotropy - 0.75).abs() < 1e-6);
        assert!(hair.root_color.is_some() && hair.tip_color.is_some());
        assert_eq!(hair.micro_detail, Some(MicroDetailPreset::Fur));

        // Validation errors.
        assert_eq!(
            Style::parse(r##"{"materials":{"a":{"color":"#ffffff","micro_detail":"marble"}}}"##).unwrap_err().path,
            "materials.a.micro_detail"
        );
        assert_eq!(
            Style::parse(r##"{"materials":{"a":{"color":"#ffffff","micro_detail":{"preset":"skin","size":100}}}}"##).unwrap_err().code,
            ErrorCode::OutOfRange
        );
        assert_eq!(
            Style::parse(r##"{"materials":{"a":{"color":"#ffffff","hair":{"sheen":1.5}}}}"##).unwrap_err().code,
            ErrorCode::OutOfRange
        );
    }
}
