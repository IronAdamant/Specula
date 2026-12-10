//! The library of effects' tools (docs/design/EFFECTUS.md, "How an agent uses it"):
//! `effectus_list` (every name by family in one short answer, or rows with every argument) and
//! `effectus_get` (one entry: its numbers, what it costs at the arguments given, and what to
//! paste).
//!
//! **Where the work runs.** Both are answered on the calling agent's own protocol thread
//! (`CallerThread::Effectus`), never on the engine thread: they read nothing of the world (the
//! table is pure), so nothing waits on the engine. `effectus_get` composes in the project's
//! palette as the engine last read it (`crate::effectus::Published`), as the world does, and
//! says which colours it used. Every argument has a limit in the schema and every answer a ceiling (64 KiB; the
//! index under 3 KiB and one entry without `full` under 3 KiB, held by tests).

use crate::tools::{argument_error, check_keys, int_arg, string_arg};
use specula_core::Json;
use specula_effectus::catalogue::{self, MAX_ANSWER_BYTES, MAX_INDEX_BYTES, MAX_ROWS, MAX_ROWS_BYTES, MAX_SHORT_BYTES};
use specula_effectus::{self as fx, Args};
use specula_protocol::{SessionInfo, ToolDef, ToolOutput};

/// Bytes of a word or a family.
pub const MAX_WORD: usize = 64;

fn text(args: &Json, key: &str, max: usize) -> Result<Option<String>, String> {
    match string_arg(args, key)? {
        Some(s) if s.len() > max => Err(format!("'{key}' is {} bytes; at most {max}", s.len())),
        s => Ok(s.map(str::to_string)),
    }
}

pub fn call(tools: &crate::tools::Tools, _session: &SessionInfo, name: &str, args: &Json) -> ToolOutput {
    let out = match name {
        "effectus_list" => list(args),
        "effectus_get" => get(args, &tools.effects),
        other => Err(format!("unknown effectus tool '{other}'")),
    };
    match out {
        Ok(j) => {
            let s = j.to_string();
            if s.len() > MAX_ANSWER_BYTES {
                return ToolOutput::error(argument_error(&format!("the answer is {} bytes, over the ceiling of {MAX_ANSWER_BYTES}: ask without 'full'", s.len())).to_pretty());
            }
            ToolOutput::text(s)
        }
        Err(m) => ToolOutput::error(argument_error(&m).to_pretty()),
    }
}

fn list(args: &Json) -> Result<Json, String> {
    check_keys(args, "effectus_list", &[&["family", "word", "rows", "cursor", "limit"]])?;
    let family = text(args, "family", MAX_WORD)?;
    let word = text(args, "word", MAX_WORD)?;
    let rows = match args.get("rows") {
        None | Some(Json::Null) => false,
        Some(v) => v.as_bool().ok_or("'rows' must be true or false")?,
    };
    let cursor = int_arg(args, "cursor", 0, 1 << 16)?.unwrap_or(0) as usize;
    let limit = int_arg(args, "limit", 1, MAX_ROWS as u64)?.unwrap_or(MAX_ROWS as u64) as usize;
    if family.is_none() && word.is_none() && !rows {
        return Ok(catalogue::index());
    }
    if let Some(f) = &family {
        if !fx::families().contains(&f.as_str()) {
            return Err(format!("'family': no family '{f}' (there are {})", fx::families().join(", ")));
        }
    }
    Ok(catalogue::rows(family.as_deref(), word.as_deref(), cursor, limit))
}

fn get(args: &Json, published: &crate::effectus::Published) -> Result<Json, String> {
    check_keys(args, "effectus_get", &[&["name", "args", "full"]])?;
    let name = text(args, "name", MAX_WORD)?.ok_or("'name' is required: an entry's name or alias (effectus_list names them)")?;
    let full = match args.get("full") {
        None | Some(Json::Null) => false,
        Some(v) => v.as_bool().ok_or("'full' must be true or false")?,
    };
    let found = fx::find(&name).map_err(|near| format!("'name': no effect named '{name}'{} (effectus_list names them all)", if near.is_empty() { String::new() } else { format!("; nearest: {}", near.join(", ")) }))?;
    let given = args.get("args").filter(|a| !a.is_null());
    let a = Args::parse(&found, given).map_err(|e| e.to_string())?;
    // In the project's colours, as the world composes it (the project's palette as the engine
    // last read it), and its cost with them.
    let effects = published.effects();
    let palette = effects.as_ref().and_then(|f| f.palette.as_ref());
    let mut out = catalogue::describe(&found, &a, palette, full).map_err(|e| e.to_string())?;
    // Blood or gore while the project has not chosen its gore setting: left out, and said in
    // the engine's own fixed words with the call that sets it.
    let gore = palette.map_or(fx::Gore::Unset, |p| p.gore);
    if gore == fx::Gore::Unset && !fx::gore_parts(found.entry.name).is_empty() {
        out.set("gore", Json::from(fx::GORE_UNSET));
        out.set("gore_set", Json::from(fx::GORE_SET_CALL));
    }
    out.set(
        "colours",
        Json::from(if palette.is_some() { "the project's palette (assets/style.json) where args give none: as the world composes it" } else { "the entry's own (no project palette)" }),
    );
    // What to paste: the component as world_spawn takes it, and the project file that keeps it.
    let component = catalogue::component(&found, &a);
    let spawn = Json::obj([("shape", Json::from("group")), ("name", Json::from(format!("{}_1", found.name()))), ("position", Json::arr([Json::from(0), Json::from(0), Json::from(0)])), ("vfx", component)]);
    out.set("spawn", Json::from(format!("specula call world_spawn '{spawn}'")));
    out.set("save", Json::from(format!("project_write assets/effects/my_{}.json (then \"vfx\": \"my_{}\" plays it)", found.entry.name, found.entry.name)));
    // The measured flash check of what this call would play (one instance at the reference view,
    // at the world's exposure): an author's tool, as vfx_check's.
    out.set("flash_measured", crate::effectus_compose::entry_flash(&name, given, published));
    if found.entry.parts.sound {
        out.set("plays", Json::from("a vfx component plays the particles, the light and the decal; the sound plays with a one-shot cue (stage 1c)"));
    }
    if let Json::Obj(pairs) = &mut out {
        pairs.retain(|(k, _)| k != "component");
    }
    let s = out.to_string();
    if !full && s.len() > MAX_SHORT_BYTES {
        return Err(format!("internal: the answer for '{name}' is {} bytes, over {MAX_SHORT_BYTES}", s.len()));
    }
    Ok(out)
}

pub fn definitions() -> Vec<ToolDef> {
    let s = |max: usize, d: &str| Json::obj([("type", Json::from("string")), ("maxLength", Json::from(max)), ("description", Json::from(d))]);
    let int = |lo: u64, hi: u64, d: &str| Json::obj([("type", Json::from("integer")), ("minimum", Json::from(lo)), ("maximum", Json::from(hi)), ("description", Json::from(d))]);
    let boolean = |d: &str| Json::obj([("type", Json::from("boolean")), ("description", Json::from(d))]);
    let schema = |props: Vec<(&str, Json)>, required: &[&str]| Json::obj([("type", Json::from("object")), ("properties", Json::obj(props)), ("required", Json::arr(required.iter().map(|r| Json::from(*r))))]);
    vec![
        ToolDef {
            name: "effectus_list".into(),
            description: format!(
                "The library of effects: fire, smoke, explosions, sparks and more, each started by name and changed by numbers, cheaper than \
                 writing an effect. With nothing asked: every name by family (aliases in brackets) in under {MAX_INDEX_BYTES} bytes, and how to \
                 ask for more. With family, word (in a name, alias, family or line) or rows: true: rows with every argument as `name unit \
                 default (least..greatest) nature source` (nature physical, look or choice; source the default's: a filed tag, calc, own, \
                 limit or unsourced), at most {MAX_ROWS} rows and {MAX_ROWS_BYTES} bytes a page, next_cursor for the next. Read-only."
            ),
            input_schema: schema(
                vec![
                    ("family", s(MAX_WORD, "Only this family (fire, smoke, explosion, sparks, magic, trail, dust, impact).")),
                    ("word", s(MAX_WORD, "Only entries whose name, alias, family or line has this word.")),
                    ("rows", boolean("Rows of every entry, paged, with no filter.")),
                    ("cursor", int(0, 1 << 16, "next_cursor of the page before.")),
                    ("limit", int(1, MAX_ROWS as u64, "Rows a page (default and most 64).")),
                ],
                &[],
            ),
        },
        ToolDef {
            name: "effectus_get".into(),
            description: format!(
                "One entry of the library of effects by name or alias (an unknown word answers the nearest names), with 'args' its numbers \
                 (checked: unit, range, whole numbers; colours by role as \"#rrggbb\"). Answers what it is, every argument, its cost at those \
                 numbers before anything is spawned (particles at peak, CPU work, fill in screens at a reference view, lights, decals, draw \
                 calls added, seconds of sound, flashes a second, when it ends), the world_spawn call to paste (a vfx component with \
                 {{effect, args}}), and the project file that keeps it. Under {MAX_SHORT_BYTES} bytes; full: true adds the composed Scintilla \
                 effect, decal and sound recipe, and arg_sources: where each argument's means, default and range come from. In a project, \
                 a component's colours follow the project's palette (<family>_<role> in assets/style.json) unless args give them. Read-only."
            ),
            input_schema: schema(
                vec![
                    ("name", s(MAX_WORD, "An entry's name or alias (effectus_list names them).")),
                    ("args", Json::obj([("type", Json::from("object")), ("maxProperties", Json::from(fx::args::MAX_ARGS)), ("description", Json::from("The entry's arguments, {name: value}: numbers, true/false, colours \"#rrggbb\"."))])),
                    ("full", boolean("Add the composed effect, decal and sound recipe, and arg_sources (where each argument's means, default and range come from).")),
                ],
                &["name"],
            ),
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(name: &str, args: &str) -> (bool, String) {
        let session = SessionInfo { id: "t".into(), client_name: "t".into(), client_version: "0".into(), protocol_version: "0".into() };
        let (tx, _rx) = std::sync::mpsc::channel();
        let tools = crate::tools::Tools::new(tx, Vec::new());
        let out = call(&tools, &session, name, &Json::parse(args).unwrap());
        let text = out
            .content
            .iter()
            .map(|c| match c {
                specula_protocol::Content::Text(t) => t.clone(),
                _ => String::new(),
            })
            .collect();
        (out.is_error, text)
    }

    #[test]
    fn the_index_and_every_answer_stay_under_their_ceilings() {
        let (err, index) = ask("effectus_list", "{}");
        assert!(!err && index.len() <= MAX_INDEX_BYTES, "{} bytes", index.len());
        for e in fx::entries() {
            assert!(index.contains(e.name));
            let (err, one) = ask("effectus_get", &format!(r#"{{"name": "{}"}}"#, e.name));
            assert!(!err, "{one}");
            assert!(one.len() <= MAX_SHORT_BYTES, "{}: {} bytes", e.name, one.len());
            assert!(one.contains("world_spawn") && one.contains("\"cost\""), "{one}");
            let (err, full) = ask("effectus_get", &format!(r#"{{"name": "{}", "full": true}}"#, e.name));
            assert!(!err && full.len() <= MAX_ANSWER_BYTES);
        }
        let (err, rows) = ask("effectus_list", r#"{"rows": true}"#);
        assert!(!err && rows.len() <= MAX_ROWS_BYTES, "{} bytes", rows.len());
        let (err, fam) = ask("effectus_list", r#"{"family": "fire"}"#);
        assert!(!err && fam.contains("embers"));
    }

    #[test]
    fn arguments_have_limits_and_mistakes_are_answered_as_data() {
        let (err, m) = ask("effectus_get", r#"{"name": "explosoin"}"#);
        assert!(err && m.contains("nearest: explosion"), "{m}");
        let (err, m) = ask("effectus_get", r#"{"name": "fire", "args": {"radius": 99}}"#);
        assert!(err && m.contains("args.radius"), "{m}");
        let (err, m) = ask("effectus_get", r#"{"name": "fire", "args": {"radios": 1}}"#);
        assert!(err && m.contains("radius"), "{m}");
        let (err, _) = ask("effectus_get", r#"{"name": "fire", "extra": 1}"#);
        assert!(err);
        let (err, _) = ask("effectus_get", &format!(r#"{{"name": "{}"}}"#, "x".repeat(MAX_WORD + 1)));
        assert!(err);
        let (err, _) = ask("effectus_list", r#"{"limit": 1000}"#);
        assert!(err);
        let (err, m) = ask("effectus_list", r#"{"family": "nope"}"#);
        assert!(err && m.contains("fire"), "{m}");
        // An alias answers as its entry with its numbers set.
        let (err, m) = ask("effectus_get", r#"{"name": "torch"}"#);
        assert!(!err && m.contains("\"entry\":\"fire\"") && m.contains("\"radius\":0.08"), "{m}");
    }
}
