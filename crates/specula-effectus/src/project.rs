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
use crate::compose::{compose, ComposeError, Composite, Palette, Sound, SoundPart};
use crate::table::{find, Found, Kind};
use specula_core::Json;
use specula_scintilla::Effect;

/// The file format's version.
pub const VERSION: u64 = 1;
/// Characters of a project sound's name.
pub const MAX_SOUND_NAME: usize = 64;

/// A project effect file, read.
#[derive(Clone, Debug)]
pub enum ProjectEffect {
    /// An entry with its numbers (and a project sound in place of the generated one).
    From { found: Found, args: Json, sound: Option<String> },
    /// A whole effect.
    Whole(Box<Effect>),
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
            if !["effectus", "from", "args", "sound", "effect", "notes"].contains(&k.as_str()) {
                return Err(err("", format!("unknown key '{}' (an effect file takes effectus, from, args, sound, notes, or effectus and effect)", words(k))));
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
                Effect::parse(e).map(|e| ProjectEffect::Whole(Box::new(e))).map_err(|e| ComposeError { code: e.code.to_owned(), field: format!("effect.{}", e.field), message: e.message })
            }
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
            ProjectEffect::Whole(_) => match over.and_then(Json::as_object) {
                Some(o) if !o.is_empty() => Err(err("args", "this project effect is a whole effect: it takes no args")),
                _ => Ok(()),
            },
            ProjectEffect::From { found, args, .. } => {
                let mut a = Args::parse(found, Some(args)).map_err(|e| ComposeError { code: e.code.into(), field: e.field.clone(), message: e.to_string() })?;
                if let Some(o) = over.and_then(Json::as_object) {
                    for (k, x) in o {
                        a.set(found, k, x).map_err(|e| ComposeError { code: e.code.into(), field: e.field.clone(), message: e.to_string() })?;
                    }
                }
                Ok(())
            }
        }
    }

    /// Composes the file's effect, a component's `args` (if any) over the file's.
    pub fn compose(&self, over: Option<&Json>, palette: Option<&Palette>) -> Result<Composite, ComposeError> {
        match self {
            ProjectEffect::Whole(e) => {
                if over.is_some_and(|o| o.as_object().is_some_and(|o| !o.is_empty())) {
                    return Err(err("args", "this project effect is a whole effect: it takes no args"));
                }
                Ok(Composite {
                    name: "(project effect)",
                    entry: "(project effect)",
                    kind: if e.finished_after().is_some() { Kind::Oneshot } else { Kind::Loop },
                    effect: (**e).clone(),
                    decal: None,
                    sound: None,
                    shake: None,
                    behaviour: None,
                    seed: 0,
                    notes: Vec::new(),
                })
            }
            ProjectEffect::From { found, args, sound } => {
                let mut a = Args::parse(found, Some(args)).map_err(|e| ComposeError { code: e.code.into(), field: e.field.clone(), message: e.to_string() })?;
                if let Some(o) = over.and_then(Json::as_object) {
                    for (k, x) in o {
                        a.set(found, k, x).map_err(|e| ComposeError { code: e.code.into(), field: e.field.clone(), message: e.to_string() })?;
                    }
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
