//! A project's own effects: files `effects/<name>.json` (docs/design/EFFECTUS.md, "Change and
//! keep"). Either an entry kept with its numbers, which the library's later improvements reach:
//!
//! ```json
//! {"effectus": 1, "from": "explosion", "args": {"radius": 4, "core": "#9cff4f"}, "sound": "my_boom"}
//! ```
//!
//! or a whole Scintilla effect for a look no entry gives: `{"effectus": 1, "effect": {...}}`.
//! `from` names an entry of the table (or an alias), never another file: there are no chains.

use crate::args::Args;
use crate::compose::{compose, ComposeError, Composite, Gore, Palette, Sound, SoundPart, GORE_UNSET};
use crate::table::{find, Found, Kind};
use specula_core::Json;
use specula_scintilla::Effect;

/// The file format's version.
pub const VERSION: u64 = 1;
/// Characters of a project sound's name.
pub const MAX_SOUND_NAME: usize = 64;
/// Emitters a whole effect file may mark as blood or gore.
pub const MAX_GORE_PARTS: usize = 8;

/// A project effect file, read.
#[derive(Clone, Debug)]
pub enum ProjectEffect {
    /// An entry with its numbers (and a project sound in place of the generated one).
    From { found: Found, args: Json, sound: Option<String> },
    /// A whole effect, and the names of its emitters that are blood or gore (the file's
    /// `"gore": [..]`: left out or recoloured by the project's gore setting, as an entry's are).
    Whole(Box<Effect>, Vec<String>),
}

/// Characters of a file's own word quoted in a message (a key, a name): the rest is cut, and
/// control characters are dropped. A file's words are data, never the engine's sentence.
pub const MAX_QUOTED: usize = 32;

/// A word from a file or a call, as a message quotes it (see [`MAX_QUOTED`]).
pub fn words(s: &str) -> String {
    let mut out: String = s.chars().filter(|c| !c.is_control()).take(MAX_QUOTED).collect();
    if s.chars().filter(|c| !c.is_control()).count() > MAX_QUOTED {
        out.push_str("...");
    }
    out
}

fn err(field: &str, message: impl Into<String>) -> ComposeError {
    ComposeError { code: "invalid_effect_file".into(), field: field.into(), message: message.into() }
}

impl ProjectEffect {
    /// Reads a file's JSON. The arguments are checked against the entry here, so a file that
    /// reads composes.
    pub fn parse(v: &Json) -> Result<ProjectEffect, ComposeError> {
        let o = v.as_object().ok_or_else(|| err("", "an effect file is an object: {\"effectus\": 1, \"from\": NAME, \"args\": {...}} or {\"effectus\": 1, \"effect\": {...}}"))?;
        for (k, _) in o {
            if !["effectus", "from", "args", "sound", "effect", "gore", "notes"].contains(&k.as_str()) {
                return Err(err("", format!("unknown key '{}' (an effect file takes effectus, from, args, sound, notes, or effectus, effect and gore)", words(k))));
            }
        }
        if v.get("effectus").and_then(Json::as_u64) != Some(VERSION) {
            return Err(err("effectus", format!("an effect file starts with \"effectus\": {VERSION}")));
        }
        if let Some(n) = v.get("notes").filter(|n| !n.is_null()) {
            if n.as_str().is_none_or(|s| s.chars().count() > 400) {
                return Err(err("notes", "'notes' is text of at most 400 characters"));
            }
        }
        match (v.get("from"), v.get("effect")) {
            (Some(_), Some(_)) => Err(err("effect", "give 'from' (an entry and its numbers) or 'effect' (a whole effect), not both")),
            (None, Some(e)) => {
                if v.get("args").is_some() || v.get("sound").is_some() {
                    return Err(err("args", "a whole effect takes no 'args' or 'sound' (those are an entry's: use 'from')"));
                }
                let effect = Effect::parse(e).map_err(|e| ComposeError { code: e.code.to_owned(), field: format!("effect.{}", e.field), message: e.message })?;
                let mut gore = Vec::new();
                if let Some(g) = v.get("gore").filter(|g| !g.is_null()) {
                    let list = g.as_array().filter(|a| a.len() <= MAX_GORE_PARTS).ok_or_else(|| err("gore", format!("'gore' lists the effect's emitters that are blood or gore, by name: at most {MAX_GORE_PARTS}")))?;
                    for n in list {
                        let n = n.as_str().filter(|n| effect.emitters.iter().any(|m| m.name == *n)).ok_or_else(|| err("gore", "each name in 'gore' is one of the effect's emitters (by its name)"))?;
                        gore.push(n.to_owned());
                    }
                }
                Ok(ProjectEffect::Whole(Box::new(effect), gore))
            }
            (Some(_), None) if v.get("gore").is_some() => Err(err("gore", "'gore' marks a whole effect's emitters; an entry's blood and gore are the entry's own")),
            (Some(f), None) => {
                let name = f.as_str().ok_or_else(|| err("from", "'from' is an entry's name (effectus_list names them)"))?;
                let found = find(name).map_err(|near| {
                    let mut e = err("from", format!("no entry named '{}'{}", words(name), if near.is_empty() { String::new() } else { format!(": nearest {}", near.join(", ")) }));
                    e.code = "unknown_effect".into();
                    e
                })?;
                let args = v.get("args").cloned().unwrap_or(Json::Null);
                Args::parse(&found, Some(&args)).map_err(|e| ComposeError { code: e.code.into(), field: e.field.clone(), message: e.to_string() })?;
                let sound = match v.get("sound").filter(|s| !s.is_null()) {
                    None => None,
                    Some(s) => {
                        let s = s.as_str().filter(|s| !s.is_empty() && s.len() <= MAX_SOUND_NAME && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')).ok_or_else(|| err("sound", format!("'sound' is a project sound's name: 1 to {MAX_SOUND_NAME} of a-z 0-9 _ -")))?;
                        Some(s.to_owned())
                    }
                };
                Ok(ProjectEffect::From { found, args, sound })
            }
            (None, None) => Err(err("from", "an effect file names 'from' (an entry) or gives 'effect' (a whole effect)")),
        }
    }

    /// Checks a component's `args` (if any) over the file's without composing: what a write
    /// needs to know (a whole effect takes none; an entry's are its names, units and ranges).
    pub fn check_args(&self, over: Option<&Json>) -> Result<(), ComposeError> {
        match self {
            ProjectEffect::Whole(..) => match over.and_then(Json::as_object) {
                Some(o) if !o.is_empty() => Err(err("args", "this project effect is a whole effect: it takes no args")),
                _ => Ok(()),
            },
            ProjectEffect::From { found, args, .. } => {
                let mut a = Args::parse(found, Some(args)).map_err(|e| ComposeError { code: e.code.into(), field: e.field.clone(), message: e.to_string() })?;
                if let Some(o) = over.and_then(Json::as_object) {
                    // All set, then the narrowed ranges judged once: the keys' order never decides.
                    a.set_all(found, o).map_err(|e| ComposeError { code: e.code.into(), field: e.field.clone(), message: e.to_string() })?;
                }
                Ok(())
            }
        }
    }

    /// Composes the file's effect, a component's `args` (if any) over the file's.
    pub fn compose(&self, over: Option<&Json>, palette: Option<&Palette>) -> Result<Composite, ComposeError> {
        match self {
            ProjectEffect::Whole(e, gore_parts) => {
                if over.is_some_and(|o| o.as_object().is_some_and(|o| !o.is_empty())) {
                    return Err(err("args", "this project effect is a whole effect: it takes no args"));
                }
                // Its blood and gore as the project chose (unset: left out, and the answer says so).
                let gore = palette.map_or(Gore::Unset, |p| p.gore);
                let mut gore_end = None;
                let (effect, gore_unset, notes) = if gore_parts.is_empty() || gore == Gore::On {
                    ((**e).clone(), false, Vec::new())
                } else {
                    let parts: Vec<&str> = gore_parts.iter().map(String::as_str).collect();
                    let mut j = e.to_json();
                    if crate::edit::gore(&mut j, &parts, gore).all {
                        // Everything was gore: it ends when it would have with it (its light too).
                        gore_end = Some(e.finished_after().map(|f| e.light.as_ref().map_or(f, |l| f.max(l.duration.unwrap_or(0.0)))));
                    }
                    let effect = Effect::parse(&j).map_err(|x| ComposeError { code: x.code.to_owned(), field: format!("gore.{}", x.field), message: format!("with the project's gore setting ({}): {}", gore.line(), x.message) })?;
                    let unset = gore == Gore::Unset;
                    (effect, unset, if unset { vec![GORE_UNSET.to_owned()] } else { Vec::new() })
                };
                Ok(Composite {
                    name: "(project effect)",
                    entry: "(project effect)",
                    kind: if effect.finished_after().is_some() { Kind::Oneshot } else { Kind::Loop },
                    effect,
                    decal: None,
                    decal_variants: None,
                    sound: None,
                    shake: None,
                    behaviour: None,
                    seed: 0,
                    gore_unset,
                    gore_end,
                    notes,
                })
            }
            ProjectEffect::From { found, args, sound } => {
                let mut a = Args::parse(found, Some(args)).map_err(|e| ComposeError { code: e.code.into(), field: e.field.clone(), message: e.to_string() })?;
                if let Some(o) = over.and_then(Json::as_object) {
                    // All set, then the narrowed ranges judged once: the keys' order never decides.
                    a.set_all(found, o).map_err(|e| ComposeError { code: e.code.into(), field: e.field.clone(), message: e.to_string() })?;
                }
                let mut c = compose(found, &a, palette)?;
                if let (Some(n), Some(s)) = (sound, c.sound.as_mut()) {
                    s.part = SoundPart::Named(n.clone());
                }
                if let (Some(n), None) = (sound, &c.sound) {
                    if found.entry.parts.sound && a.flag("sound") {
                        c.sound = Some(Sound { part: SoundPart::Named(n.clone()), gain_db: a.num("volume") as f32, looping: found.entry.kind == Kind::Loop });
                    }
                }
                Ok(c)
            }
        }
    }
}
