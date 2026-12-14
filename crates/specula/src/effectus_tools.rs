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
//!
//! **An entry's constants** (EFFECTUS.md 1(e), build item E): `effectus_get {name, constants: true,
//! cursor}` answers a page of the entry's constants and then the numbers it owes, as the library
//! pages them (`catalogue::constants`: at most `MAX_ROWS_BYTES` a page, `next_cursor` for the
//! next), and a cursor no page gave as data (`cursor_past_end`, with the cursor and the count).
//! The page is the same whatever the session's response format: `effectus_get` takes none.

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

fn flag(args: &Json, key: &str) -> Result<bool, String> {
    match args.get(key) {
        None | Some(Json::Null) => Ok(false),
        Some(v) => v.as_bool().ok_or_else(|| format!("'{key}' must be true or false")),
    }
}

/// Fixed schema ceiling on `effectus_get`'s `cursor`: a stable tool-schema constant (not derived
/// dynamically from today's largest entry), so adding or retiring constants never silently moves
/// the schema boundary. Any cursor at or past an entry's own row count up to this ceiling is
/// refused as data (`cursor_past_end`); past this ceiling, by the schema limit.
pub const MAX_CONSTANTS_CURSOR: usize = 1024;

/// The greatest `cursor` the schema takes ([`MAX_CONSTANTS_CURSOR`]).
pub fn cursor_max() -> usize {
    MAX_CONSTANTS_CURSOR
}

pub fn call(tools: &crate::tools::Tools, _session: &SessionInfo, name: &str, args: &Json) -> ToolOutput {
    let out = match name {
        "effectus_list" => list(args).map_err(|m| argument_error(&m)),
        "effectus_get" => get(args, &tools.effects),
        other => Err(argument_error(&format!("unknown effectus tool '{other}'"))),
    };
    match out {
        Ok(j) => {
            let s = j.to_string();
            if s.len() > MAX_ANSWER_BYTES {
                return ToolOutput::error(argument_error(&format!("the answer is {} bytes, over the ceiling of {MAX_ANSWER_BYTES}: ask without 'full'", s.len())).to_pretty());
            }
            ToolOutput::text(s)
        }
        Err(j) => ToolOutput::error(j.to_pretty()),
    }
}

/// `effectus_get`: with `constants: true` a page of the entry's constants ([`constants_page`]),
/// else the entry at the arguments given ([`entry`]). `cursor` pages the constants only, and is
/// refused by name without `constants: true`.
fn get(args: &Json, published: &crate::effectus::Published) -> Result<Json, Json> {
    let words = |m: String| argument_error(&m);
    check_keys(args, "effectus_get", &[&["name", "args", "full", "constants", "cursor"]]).map_err(words)?;
    let constants = flag(args, "constants").map_err(words)?;
    let cursor = int_arg(args, "cursor", 0, cursor_max() as u64).map_err(words)?;
    if !constants {
        if cursor.is_some() {
            return Err(words("'cursor' pages an entry's constants: give it with constants: true (a page's next_cursor; 0 or none for the first)".into()));
        }
        return entry(args, published).map_err(words);
    }
    constants_page(args, cursor.unwrap_or(0) as usize)
}

/// A page of an entry's constants, then the numbers it owes, from `cursor`, as the library pages
/// them (EFFECTUS.md 1(e)). The constants are the entry's own and no argument changes them, so
/// `args` and `full: true` are refused by name with it; an alias answers its entry's page.
fn constants_page(args: &Json, cursor: usize) -> Result<Json, Json> {
    let words = |m: String| argument_error(&m);
    let name = text(args, "name", MAX_WORD).map_err(words)?.ok_or_else(|| words("'name' is required: an entry's name or alias (effectus_list names them)".into()))?;
    if args.get("args").is_some_and(|a| !a.is_null()) {
        return Err(words("'args': with constants: true the answer is the entry's constants, which no argument changes: ask without args".into()));
    }
    if flag(args, "full").map_err(words)? {
        return Err(words("'full': with constants: true the answer is a page of the entry's constants: ask for full without constants".into()));
    }
    let found = fx::find(&name).map_err(|near| words(format!("'name': no effect named '{name}'{} (effectus_list names them all)", if near.is_empty() { String::new() } else { format!("; nearest: {}", near.join(", ")) })))?;
    let page = catalogue::constants(found.entry, cursor).map_err(|e| {
        Json::obj([
            ("error", Json::from(e.code)),
            ("message", Json::from(e.to_string())),
            ("field", Json::from("cursor")),
            ("cursor", Json::from(e.cursor)),
            ("total", Json::from(e.total)),
        ])
    })?;
    let bytes = page.to_string().len();
    if bytes > MAX_ROWS_BYTES {
        return Err(words(format!("internal: the constants page of '{name}' from {cursor} is {bytes} bytes, over {MAX_ROWS_BYTES}")));
    }
    Ok(page)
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

/// One entry at the arguments given: what it is, its numbers, its cost, what to paste.
fn entry(args: &Json, published: &crate::effectus::Published) -> Result<Json, String> {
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
                 a component's colours follow the project's palette (<family>_<role> in assets/style.json) unless args give them. \
                 constants: true answers instead the entry's constants (`name values unit × law source`), then the numbers it owes \
                 (`name owed unit: what (by item; replaces)`), at most {MAX_ROWS_BYTES} bytes a page from cursor, with total and \
                 next_cursor (null on the last page); a cursor at or past total is refused as cursor_past_end with both. Read-only."
            ),
            input_schema: schema(
                vec![
                    ("name", s(MAX_WORD, "An entry's name or alias (effectus_list names them).")),
                    ("args", Json::obj([("type", Json::from("object")), ("maxProperties", Json::from(fx::args::MAX_ARGS)), ("description", Json::from("The entry's arguments, {name: value}: numbers, true/false, colours \"#rrggbb\"."))])),
                    ("full", boolean("Add the composed effect, decal and sound recipe, and arg_sources (where each argument's means, default and range come from).")),
                    ("constants", boolean("Answer a page of the entry's constants and then the numbers it owes, in place of the entry (not with args or full).")),
                    ("cursor", int(0, cursor_max() as u64, "With constants: true, the page's first row: 0 (or none) first, then a page's next_cursor.")),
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
        let session = SessionInfo { id: "t".into(), client_name: "t".into(), client_version: "0".into(), protocol_version: "0".into(), ..Default::default() };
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
            // The constants' first page, as the tool writes it (item E; every page:
            // every_constants_page_is_at_most_8_kib_as_the_tool_answers_it).
            let (err, page) = ask("effectus_get", &format!(r#"{{"name": "{}", "constants": true}}"#, e.name));
            assert!(!err && page.len() <= MAX_ROWS_BYTES, "{}: {} bytes: {page}", e.name, page.len());
        }
        let (err, rows) = ask("effectus_list", r#"{"rows": true}"#);
        assert!(!err && rows.len() <= MAX_ROWS_BYTES, "{} bytes", rows.len());
        let (err, fam) = ask("effectus_list", r#"{"family": "fire"}"#);
        assert!(!err && fam.contains("embers"));
    }

    /// Every page of an entry's constants as the tool answers it, followed from cursor 0 by
    /// `next_cursor`: `(cursor asked, the answer's text, the answer)`. A refused page fails.
    fn constant_pages(name: &str) -> Vec<(usize, String, Json)> {
        let (mut out, mut cursor) = (Vec::new(), 0usize);
        loop {
            let (err, text) = ask("effectus_get", &format!(r#"{{"name": "{name}", "constants": true, "cursor": {cursor}}}"#));
            assert!(!err, "{name} from {cursor}: {text}");
            let page = Json::parse(&text).unwrap();
            let next = page.get("next_cursor").and_then(Json::as_u64).map(|n| n as usize);
            out.push((cursor, text, page));
            match next {
                Some(n) => {
                    assert!(n > cursor && out.len() < 1000, "{name}: next_cursor {n} after {cursor}");
                    cursor = n;
                }
                None => return out,
            }
        }
    }

    fn lines(page: &Json, key: &str) -> Vec<String> {
        page.get(key).and_then(Json::as_array).unwrap_or_default().iter().map(|l| l.as_str().unwrap().to_string()).collect()
    }

    /// EFFECTUS.md 1(e) and build item E: a page is at most `MAX_ROWS_BYTES`, 8 KiB, measured on
    /// the JSON the tool writes (the envelope with the rows), for every page of every entry.
    #[test]
    fn every_constants_page_is_at_most_8_kib_as_the_tool_answers_it() {
        assert_eq!(MAX_ROWS_BYTES, 8 * 1024);
        for e in fx::entries() {
            for (cursor, text, _) in constant_pages(e.name) {
                assert!(text.len() <= MAX_ROWS_BYTES, "{} from {cursor}: {} bytes", e.name, text.len());
            }
        }
    }

    /// Following `next_cursor` from 0 reaches every constant and then every owed row of every
    /// entry exactly once, in the library's order, and each page's `next_cursor` is its cursor
    /// plus its rows. Fire spans more than one page, so a page left out is seen.
    #[test]
    fn following_next_cursor_reaches_every_constant_and_owed_row_once_in_order() {
        let fire = fx::entry("fire").unwrap();
        assert!(fire.constants.iter().any(|c| c.name == "fire.law.flame_length_ref"), "fire.law.flame_length_ref is filled");
        assert!(constant_pages("fire").len() >= 2, "fire's constants span pages");
        for e in fx::entries() {
            let want: Vec<String> = e.constants.iter().map(catalogue::constant_line).chain(e.owed.iter().map(catalogue::owed_line)).collect();
            let mut got = Vec::new();
            let pages = constant_pages(e.name);
            for (i, (cursor, _, page)) in pages.iter().enumerate() {
                assert_eq!(page.get("name").and_then(Json::as_str), Some(e.name));
                assert_eq!(page.get("total").and_then(Json::as_u64), Some(want.len() as u64), "{}", e.name);
                let (c, o) = (lines(page, "constants"), lines(page, "owed"));
                // An owed row only after the last constant.
                assert!(o.is_empty() || got.len() + c.len() >= e.constants.len(), "{}: an owed row before a constant", e.name);
                let rows = c.len() + o.len();
                assert!(rows > 0 || want.is_empty(), "{}: an empty page from {cursor}", e.name);
                got.extend(c);
                got.extend(o);
                let next = page.get("next_cursor").and_then(Json::as_u64);
                if i + 1 < pages.len() {
                    assert_eq!(next, Some((cursor + rows) as u64), "{}: next_cursor from {cursor}", e.name);
                }
            }
            assert_eq!(got, want, "{}: the pages' rows against the library's", e.name);
        }
        // Any owed rows appear on the last page, after every constant.
        let last = constant_pages("fire").pop().unwrap().2;
        assert_eq!(lines(&last, "owed"), fire.owed.iter().map(catalogue::owed_line).collect::<Vec<_>>());
    }

    fn refusal(args: &str) -> Json {
        let (err, text) = ask("effectus_get", args);
        assert!(err, "{args} is refused: {text}");
        Json::parse(&text).unwrap()
    }

    /// A cursor at or past the entry's count of rows is one no page gave: refused as data,
    /// `cursor_past_end` with the cursor and the count (EFFECTUS.md 1(e)); but for 0 on an entry
    /// with no rows, whose one page is empty. Past the schema's greatest cursor, the limit refuses.
    #[test]
    fn a_cursor_at_or_past_the_count_is_refused_as_cursor_past_end() {
        let fire = fx::entry("fire").unwrap();
        let total = fire.constants.len() + fire.owed.len();
        let r = refusal(&format!(r#"{{"name": "fire", "constants": true, "cursor": {total}}}"#));
        assert_eq!(r.get("error").and_then(Json::as_str), Some("cursor_past_end"), "{r}");
        assert_eq!(r.get("cursor").and_then(Json::as_u64), Some(total as u64));
        assert_eq!(r.get("total").and_then(Json::as_u64), Some(total as u64));
        assert_eq!(r.get("field").and_then(Json::as_str), Some("cursor"));
        // Past the count: an entry with fewer rows than the greatest, at its count, one past and
        // at the greatest cursor the schema takes.
        let small = fx::entries().iter().find(|e| e.constants.len() + e.owed.len() < cursor_max()).expect("an entry with fewer rows than fire");
        let n = small.constants.len() + small.owed.len();
        for cursor in [n.max(1), n + 1, cursor_max()] {
            let r = refusal(&format!(r#"{{"name": "{}", "constants": true, "cursor": {cursor}}}"#, small.name));
            assert_eq!(r.get("error").and_then(Json::as_str), Some("cursor_past_end"), "{} from {cursor}: {r}", small.name);
            assert_eq!(r.get("cursor").and_then(Json::as_u64), Some(cursor as u64));
            assert_eq!(r.get("total").and_then(Json::as_u64), Some(n as u64));
        }
        // An entry with no rows: its one page is empty, from 0.
        if let Some(none) = fx::entries().iter().find(|e| e.constants.is_empty() && e.owed.is_empty()) {
            let pages = constant_pages(none.name);
            assert_eq!(pages.len(), 1);
            assert_eq!(pages[0].2.get("total").and_then(Json::as_u64), Some(0));
            assert!(lines(&pages[0].2, "constants").is_empty() && lines(&pages[0].2, "owed").is_empty());
        }
        let r = refusal(&format!(r#"{{"name": "fire", "constants": true, "cursor": {}}}"#, cursor_max() + 1));
        assert_eq!(r.get("field").and_then(Json::as_str), Some("cursor"), "{r}");
        assert!(r.get("message").and_then(Json::as_str).unwrap().contains(&format!("from 0 to {}", cursor_max())), "{r}");
    }

    /// `cursor` pages the constants only: without `constants: true` it is refused by name, as
    /// are `args` and `full: true` with it; an unknown key is refused with or without it.
    #[test]
    fn cursor_without_constants_and_unknown_keys_are_refused_by_name() {
        for args in [r#"{"name": "fire", "cursor": 0}"#, r#"{"name": "fire", "constants": false, "cursor": 1}"#] {
            let r = refusal(args);
            assert_eq!(r.get("field").and_then(Json::as_str), Some("cursor"), "{r}");
            assert!(r.get("message").and_then(Json::as_str).unwrap().contains("constants: true"), "{r}");
        }
        let r = refusal(r#"{"name": "fire", "constants": true, "args": {"radius": 1}}"#);
        assert_eq!(r.get("field").and_then(Json::as_str), Some("args"), "{r}");
        let r = refusal(r#"{"name": "fire", "constants": true, "full": true}"#);
        assert_eq!(r.get("field").and_then(Json::as_str), Some("full"), "{r}");
        let r = refusal(r#"{"name": "fire", "constants": "yes"}"#);
        assert_eq!(r.get("field").and_then(Json::as_str), Some("constants"), "{r}");
        for args in [r#"{"name": "fire", "constants": true, "extra": 1}"#, r#"{"name": "fire", "constants": true, "cursor": 0, "curser": 1}"#, r#"{"name": "fire", "extra": 1}"#] {
            let r = refusal(args);
            assert!(r.get("message").and_then(Json::as_str).unwrap().contains("is not an argument of effectus_get"), "{r}");
        }
        // An alias answers its entry's page.
        let (err, page) = ask("effectus_get", r#"{"name": "torch", "constants": true}"#);
        assert!(!err && page.contains("\"name\":\"fire\""), "{page}");
    }

    /// The schema states both new arguments' limits: `constants` a boolean, `cursor` an integer
    /// from 0 to the fixed constant [`MAX_CONSTANTS_CURSOR`] (not derived dynamically from today's
    /// largest entry).
    #[test]
    fn the_schema_states_the_limits_of_constants_and_cursor() {
        let d = definitions().into_iter().find(|d| d.name == "effectus_get").unwrap();
        let p = d.input_schema.get("properties").unwrap();
        assert_eq!(p.get("constants").and_then(|c| c.get("type")).and_then(Json::as_str), Some("boolean"));
        let c = p.get("cursor").unwrap();
        assert_eq!(c.get("type").and_then(Json::as_str), Some("integer"));
        assert_eq!(c.get("minimum").and_then(Json::as_u64), Some(0));
        assert_eq!(c.get("maximum").and_then(Json::as_u64), Some(MAX_CONSTANTS_CURSOR as u64));
        let most = fx::entries().iter().map(|e| e.constants.len() + e.owed.len()).max().unwrap();
        assert!(MAX_CONSTANTS_CURSOR >= most, "MAX_CONSTANTS_CURSOR ({MAX_CONSTANTS_CURSOR}) must cover the largest entry ({most})");
    }

    /// The answer without `constants` stays stable after item E and F2 (`flash_measured` now
    /// reports actual `"work"` instead of `"estimate"`, and `fire` has no `"owed"` rows once
    /// `fire.law.flame_length_ref` is filled).
    #[test]
    fn the_answer_without_constants_is_what_it_was_before_item_e() {
        let (err, t) = ask("effectus_get", r#"{"name": "fire"}"#);
        assert!(!err, "{t}");
        let mut h = specula_core::hash::StableHasher::with_seed(0xEFFE_C70E);
        h.write_str(&t);
        assert_eq!((t.len(), h.finish()), PIN_FIRE, "fire: {t}");
        let (err, ex) = ask("effectus_get", r#"{"name": "explosion"}"#);
        assert!(!err, "{ex}");
        let ej = Json::parse(&ex).unwrap();
        assert_eq!(ej.get("name").and_then(Json::as_str), Some("explosion"));
        assert!(ej.get("flash_measured").and_then(|m| m.get("work")).and_then(Json::as_u64).is_some_and(|w| w > 0), "{ex}");
        let (err, full) = ask("effectus_get", r#"{"name": "fire", "full": true}"#);
        assert!(!err, "{full}");
        let j = Json::parse(&full).unwrap();
        assert!(j.get("owed").is_none(), "fire has no owed rows once flame_length_ref is filled: {full}");
        assert!(j.get("effect").is_some() && j.get("arg_sources").is_some(), "{full}");
    }

    const PIN_FIRE: (usize, u64) = (1795, 772_599_630_549_603_945);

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
