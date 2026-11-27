//! A game's style: named palette colours and material presets that recipes refer to by name.
//!
//! Recipes never carry raw material parameters, so a swarm stays on-style: they pick a preset
//! (`carved_stone`, `rune_glow`) and optionally a palette colour. Format (JSON):
//!
//! ```text
//! { "style": "sepulcra",
//!   "palette":   { "carved_highlight": "#aab4c0", ... },
//!   "materials": { "carved_stone": { "color": "#8c96a3", "roughness": 0.75 },
//!                  "wraith": { "kind": "glass", "color": "#9cff4f", "emissive": 0.8, "opacity": 0.35 } } }
//! ```

use std::collections::BTreeMap;

use specula_core::Json;

use crate::error::{ErrorCode, RecipeError};
use crate::shape::Rgba;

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

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Style {
    pub name: String,
    pub palette: BTreeMap<String, Rgba>,
    pub materials: BTreeMap<String, MaterialPreset>,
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
                        style.materials.insert(name.clone(), parse_material(&path, m)?);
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
                other => return Err(RecipeError::new(other, ErrorCode::UnknownField, "style accepts style, description, proposals, palette, materials, effects")),
            }
        }
        Ok(style)
    }

    /// A colour by `#hex`, palette name or material name (its base colour).
    pub fn color(&self, name: &str) -> Option<Rgba> {
        if name.starts_with('#') {
            return parse_hex(name);
        }
        self.palette.get(name).copied().or_else(|| self.materials.get(name).map(|m| m.color))
    }
}

fn parse_material(path: &str, m: &Json) -> Result<MaterialPreset, RecipeError> {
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
            "notes" => {}
            _ => return Err(RecipeError::new(fpath, ErrorCode::UnknownField, "material fields: kind, color, roughness, metallic, emissive, specular, opacity, notes")),
        }
    }
    Ok(p)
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
}
