//! The library of sample assets in the engine (docs/design/EXEMPLARIA.md, A.8 and A.9): the
//! read-only tools `exemplar_list` (the catalogue) and `exemplar_get` (one kind, and with a seed
//! the specimen it draws), the writing tool `exemplar_take` (a copy of a kind into the project),
//! and what the model library and the project's validation call to read a `*.kind.json` as a
//! recipe ([`expand_for_build`], [`check_kind`]).
//!
//! **Where the work runs.** All three tools are answered on the calling agent's own protocol
//! thread (`CallerThread::Exemplar`), never on the engine thread: the library is built into the
//! engine and pure. `exemplar_take` writes through `project_write` (the project tools' rule of
//! the write policy, claim-checked and journaled as the caller; one commit). A kind is expanded
//! to its recipe on the model library's build worker ([`expand_for_build`]), and checked at the
//! mean where a recipe is parsed (a few dozen bones and parts: bounded by the format's ceilings).
//!
//! **Bounds.** Every argument has a limit in its schema; the first answer of `exemplar_list` and
//! the short answer of `exemplar_get` are under [`MAX_INDEX_BYTES`] and [`MAX_SHORT_BYTES`] (held
//! by tests), a page of rows under [`MAX_ROWS_BYTES`], anything else under [`MAX_ANSWER_BYTES`].

use crate::catalog_names;
pub use crate::exemplar_expand::FolderKinds;
use crate::tools::{argument_error, check_keys, int_arg, string_arg, Tools};
use specula_core::Json;
use specula_exemplaria::kind::Taken;
use specula_exemplaria::library::{self, Entry};
use specula_exemplaria::{expand, AsNamed, Kind, Resolved, Roles, Why};
use specula_model::Style;
use specula_protocol::{SessionInfo, ToolDef, ToolOutput};
use std::collections::BTreeMap;

/// The ceiling of the first answer (`exemplar_list` with nothing asked), bytes.
pub const MAX_INDEX_BYTES: usize = 3 * 1024;
/// What `exemplar_get` answers without `full` stays under, bytes.
pub const MAX_SHORT_BYTES: usize = 3 * 1024;
/// A page of rows' ceiling, bytes.
pub const MAX_ROWS_BYTES: usize = 8 * 1024;
/// The ceiling of any answer, bytes.
pub const MAX_ANSWER_BYTES: usize = 64 * 1024;
/// Rows a page (default, most).
pub const LIMITS: (usize, usize) = (10, 100);
/// The longest word or name argument.
pub const MAX_WORD: usize = 64;
/// The folder of the project's assets a kind is taken into.
pub const TAKE_FOLDER: &str = "assets/models";

/// A string argument of at most `max` bytes.
fn text(args: &Json, key: &str, max: usize) -> Result<Option<String>, String> {
    match string_arg(args, key)? {
        Some(s) if s.len() > max => Err(format!("'{key}' is {} bytes; at most {max}", s.len())),
        s => Ok(s.map(str::to_string)),
    }
}

fn flag(args: &Json, key: &str) -> Result<bool, String> {
    match args.get(key) {
        None | Some(Json::Null) => Ok(false),
        Some(v) => v.as_bool().ok_or_else(|| format!("'{key}' is true or false")),
    }
}

/// Answers an `exemplar_*` tool call (on the calling agent's protocol thread).
pub fn call(tools: &Tools, session: &SessionInfo, name: &str, args: &Json) -> ToolOutput {
    let out = match name {
        "exemplar_list" => list_tool(args),
        "exemplar_get" => get_tool(args),
        "exemplar_take" => return take_tool(tools, session, args).unwrap_or_else(|m| ToolOutput::error(argument_error(&m).to_pretty())),
        other => Err(format!("unknown exemplar tool '{other}'")),
    };
    match out {
        Ok(j) => ToolOutput::text(j.to_string()),
        Err(m) => ToolOutput::error(argument_error(&m).to_pretty()),
    }
}

/// A word looked up in the library (a name or an alias), or the nearest names across every
/// list an agent meets (shapes too).
fn look_up(word: &str) -> Result<&'static Entry, String> {
    library::find(word).ok_or_else(|| {
        let all = catalog_names::sources();
        let near = catalog_names::nearest(word, &all, catalog_names::MAX_NEAREST);
        let said = if near.is_empty() {
            format!("nothing near it; look in {}", catalog_names::also(&all, ""))
        } else {
            near.iter().map(|n| format!("{} (a {}: {})", n.name, n.what, n.call)).collect::<Vec<_>>().join("; ")
        };
        // (The field first in quotes, so the error names it; the code at the end.)
        format!("'name' names no kind: no kind is called \"{word}\"; nearest across the lists: {said} [error: not_found]")
    })
}

/// The snippets that use a kind once it is in the project, for the specimen of `seed`. A spawn's
/// or a build's seed is the model library's (0..=[`crate::world::MAX_MODEL_SEED`]): for a larger
/// seed (a scatter variant's) the answer says so and offers what does build that specimen, never
/// a snippet for another one.
fn after_take(name: &str, seed: u64) -> Json {
    let recipe = format!("models/{name}.kind.json");
    let mut o = vec![("take", Json::from(format!("exemplar_take {{\"name\": \"{name}\"}}: a copy into {TAKE_FOLDER}/{name}.kind.json")))];
    if seed <= crate::world::MAX_MODEL_SEED {
        o.push(("build", Json::obj([("recipe", Json::from(recipe.as_str())), ("seed", Json::from(seed))])));
        o.push(("spawn", Json::obj([("shape", Json::from("model")), ("recipe", Json::from(recipe.as_str())), ("seed", Json::from(seed))])));
    } else {
        o.push((
            "seed_too_large",
            Json::from(format!(
                "a spawn or a build takes a seed of 0..{} (the model library's), so no spawn or build of the kind makes the specimen of seed {seed} (a scatter's variant seeds are this large). To build that one specimen: exemplar_get {{\"name\": \"{name}\", \"seed\": {seed}, \"full\": true}} gives its recipe, which project_write saves as a recipe of its own (it no longer varies by seed)",
                crate::world::MAX_MODEL_SEED
            )),
        ));
    }
    o.push((
        "scatter",
        Json::from(format!(
            "a scatter item in a recipe beside the copy ({TAKE_FOLDER}/): {{\"kind\": \"{name}\", \"variants\": {}}}, each variant another specimen",
            specula_model::recipe::MAX_KIND_VARIANTS
        )),
    ));
    Json::obj(o)
}

/// Each number's value at the kind's mean, the least and most a seed gives it (rounded outward
/// to its step, so every written value lies inside), and its unit, on one line
/// (`body_length 0.72 (0.57..0.87) m`): the rows' numbers.
fn numbers_line(r: &Resolved) -> String {
    match r.reach() {
        Ok(bounds) => bounds
            .iter()
            .map(|b| {
                let (lo, hi) = b.printed();
                format!("{} {} ({lo}..{hi}) {}", b.name, b.mean, b.unit.name())
            })
            .collect::<Vec<_>>()
            .join("; "),
        Err(e) => format!("does not resolve: {e}"),
    }
}

fn why_json(w: &Why) -> (&'static str, Json) {
    match w {
        Why::Source(s) => ("source", Json::from(s.as_str())),
        Why::Own(s) => ("own", Json::from(s.as_str())),
    }
}

/// One row of the catalogue: what the kind is, its size and roles, and what to paste.
fn row(e: &Entry, r: &Resolved) -> Json {
    let k = &r.kind;
    let size = r.plan.size();
    let (mean, unit) = k.size.as_ref().map_or((size.mean, size.unit.name().to_string()), |s| (s.mean, s.unit.clone()));
    let mut o = vec![
        ("name", Json::from(k.name.as_str())),
        ("plan", Json::from(r.plan.name())),
        ("about", Json::from(k.about.as_str())),
        ("size", Json::from(format!("{} {mean} {unit}", size.name))),
        ("roles", Json::from(k.roles.iter().map(|(n, h)| format!("{n} {h}")).collect::<Vec<_>>().join(", "))),
        ("clips", Json::from(k.motion.keys().cloned().collect::<Vec<_>>().join(", "))),
    ];
    if !k.aliases.is_empty() {
        o.push(("aliases", Json::from(k.aliases.join(", "))));
    }
    o.push(("numbers", Json::from(numbers_line(r))));
    o.push(("own_numbers", Json::from(r.own().len())));
    o.push(("from", Json::from(e.from())));
    o.push(("use", after_take(&k.name, 1)));
    Json::obj(o)
}

/// The first answer: every kind by plan, a line a plan, the other lists, and how to ask.
fn index() -> Json {
    let mut by_plan: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for e in library::ENTRIES {
        if let Ok(k) = e.kind() {
            by_plan.entry(specula_exemplaria::plan(&k.plan).map_or("?", |p| p.name())).or_default().push(k.name);
        }
    }
    let plans = specula_exemplaria::plans::PLANS;
    let also = format!("also: {}", catalog_names::also(&catalog_names::sources(), "exemplar_list"));
    let ask = "exemplar_get {\"name\": NAME, \"seed\": N}: kind numbers, provenance and drawn specimen. \
               exemplar_take {\"name\": NAME}: copy into assets/models/NAME.kind.json, then model_build \
               {\"recipe\": \"models/NAME.kind.json\", \"seed\": N} or spawn {\"shape\": \"model\", ...}. \
               exemplar_list {\"plan\" | \"word\" | \"role\"}: rows.";
    let answer = |with_about: bool, cut: Option<usize>| {
        let lines: Vec<Json> = plans
            .iter()
            .map(|p| {
                let kinds = by_plan.get(p.name()).cloned().unwrap_or_default();
                let shown = match cut {
                    Some(0) if !kinds.is_empty() => format!("{} kinds", kinds.len()),
                    Some(n) if kinds.len() > n => format!("{} +{} more", kinds[..n].join(" "), kinds.len() - n),
                    _ if kinds.is_empty() => "no kinds yet".to_string(),
                    _ => kinds.join(" "),
                };
                if with_about {
                    Json::from(format!("{} ({}): {}", p.name(), p.about(), shown))
                } else {
                    Json::from(format!("{}: {}", p.name(), shown))
                }
            })
            .collect();
        Json::obj([
            ("kinds", Json::from(library::ENTRIES.len())),
            // (The other lists first: an agent that wanted a shape is one call from it.)
            ("also", Json::from(also.as_str())),
            ("plans", Json::arr(lines)),
            ("ask", Json::from(ask)),
        ])
    };
    let fits = |j: &Json| j.to_string().len() <= MAX_INDEX_BYTES;
    let widest = by_plan.values().map(Vec::len).max().unwrap_or(0);
    // Prefer full plan descriptions when every kind still fits; otherwise keep every kind name
    // visible in compact `plan: kind1 kind2 ...` lines before trimming per-plan counts.
    for with_about in [true, false] {
        let all = answer(with_about, None);
        if fits(&all) {
            return all;
        }
    }
    for n in (0..widest).rev() {
        let cut = answer(false, Some(n));
        if fits(&cut) {
            return cut;
        }
    }
    answer(false, Some(0))
}

fn list_tool(args: &Json) -> Result<Json, String> {
    check_keys(args, "exemplar_list", &[&["plan", "word", "role", "cursor", "limit", "rows"]])?;
    let rows_asked = flag(args, "rows")?;
    let filtered = ["plan", "word", "role", "cursor", "limit"].iter().any(|k| args.get(k).is_some_and(|v| !v.is_null()));
    if !filtered && !rows_asked {
        return Ok(index());
    }
    let plan = text(args, "plan", MAX_WORD)?;
    let word = text(args, "word", MAX_WORD)?.map(|w| w.to_ascii_lowercase());
    let role = text(args, "role", MAX_WORD)?;
    let limit = int_arg(args, "limit", 1, LIMITS.1 as u64)?.map_or(LIMITS.0, |l| l as usize);
    let cursor = match text(args, "cursor", 16)? {
        None => 0,
        Some(c) => c.parse::<usize>().map_err(|_| "'cursor' is the next_cursor of the page before".to_string())?,
    };
    if let Some(p) = &plan {
        if specula_exemplaria::plan(p).is_none() {
            let names: Vec<&str> = specula_exemplaria::plans::PLANS.iter().map(|x| x.name()).collect();
            let near = specula_exemplaria::words::nearest(p, names.iter().copied(), 3);
            // (The field is the argument's name; with no plan near the word, every plan is named.)
            let near = if near.is_empty() { format!("none near that word, so every plan: {}", names.join(", ")) } else { near.join(", ") };
            return Err(format!("'plan' names no plan: no plan is called \"{p}\" (plans: {}; nearest: {near}) [error: not_found]", names.join(", ")));
        }
    }
    let mut matched = Vec::new();
    for e in library::ENTRIES {
        let Ok(r) = e.resolved() else { continue };
        let k = &r.kind;
        let ok = plan.as_deref().is_none_or(|p| r.plan.name() == p)
            && role.as_deref().is_none_or(|x| k.roles.contains_key(x))
            && word.as_deref().is_none_or(|w| k.name.contains(w) || k.about.to_ascii_lowercase().contains(w) || k.aliases.iter().any(|a| a.contains(w)));
        if ok {
            matched.push((e, r));
        }
    }
    let mut rows = Vec::new();
    let mut bytes = 0;
    let mut next = None;
    for (i, (e, r)) in matched.iter().enumerate().skip(cursor) {
        let j = row(e, r);
        let n = j.to_string().len();
        if rows.len() >= limit || bytes + n > MAX_ROWS_BYTES {
            next = Some(i);
            break;
        }
        bytes += n;
        rows.push(j);
    }
    let mut out = vec![("kinds", Json::arr(rows)), ("matched", Json::from(matched.len())), ("of", Json::from(library::ENTRIES.len()))];
    if matched.is_empty() {
        if let Some(w) = &word {
            out.push(("elsewhere", catalog_names::not_found(w, &catalog_names::sources())));
        }
    }
    out.push(("next", Json::from("exemplar_get {\"name\": NAME, \"seed\": N} for one kind and the specimen a seed draws")));
    if let Some(n) = next {
        out.push(("next_cursor", Json::from(n.to_string())));
    }
    Ok(Json::obj(out))
}

/// A seed argument of `exemplar_get`: any seed a specimen is written with (0..=2^53 - 1), so
/// every specimen a scatter makes (its variant seeds are folded to 53 bits) can be previewed.
/// A spawn's and a build's seed is the model library's, 0..=[`crate::world::MAX_MODEL_SEED`].
fn seed_arg(args: &Json) -> Result<Option<u64>, String> {
    int_arg(args, "seed", 0, specula_exemplaria::draw::MAX_SEED)
}

fn get_tool(args: &Json) -> Result<Json, String> {
    check_keys(args, "exemplar_get", &[&["name", "seed", "full"]])?;
    let name = text(args, "name", MAX_WORD)?.ok_or("'name' (a kind's name or alias) is required")?;
    let seed = seed_arg(args)?;
    let full = flag(args, "full")?;
    let entry = look_up(&name)?;
    let r = entry.resolved().map_err(|e| format!("the library's {} does not resolve: {e}", entry.path))?;
    let k = &r.kind;
    let plan = r.plan;
    let mut out: Vec<(&'static str, Json)> = vec![("name", Json::from(k.name.as_str()))];
    if name != k.name {
        out.push(("alias_of", Json::from(k.name.as_str())));
    }
    out.push(("plan", Json::from(format!("{}: {}", plan.name(), plan.about()))));
    out.push(("about", Json::from(k.about.as_str())));
    let sdef = plan.size();
    out.push((
        "size",
        Json::from(match &k.size {
            Some(s) => format!(
                "{} mean {} {}{}{}; {}",
                s.name,
                s.mean,
                s.unit,
                s.sd.map_or(String::new(), |x| format!(", sd {x}")),
                s.range.map_or(String::new(), |[a, b]| format!(", range {a}..{b}")),
                if s.why.is_own() { "the engine's own" } else { "measured" }
            ),
            None => format!("{} mean {} {} (the plan's default)", sdef.name, sdef.mean, sdef.unit.name()),
        }),
    ));
    let own = r.own();
    out.push(("numbers", Json::from(format!("{} set by the kind, {} measured, {} the engine's own; {} at the plan's default share", k.numbers.len(), k.numbers.len() - own.iter().filter(|o| o.0.starts_with("numbers.")).count(), own.iter().filter(|o| o.0.starts_with("numbers.")).count(), r.defaulted().len()))));
    out.push(("vary", Json::from(plan.traits().iter().map(|t| format!("{} {}", t.name, k.vary.get(t.name).map_or(t.spread, |v| v.spread))).collect::<Vec<_>>().join(", "))));
    out.push(("roles", Json::from(k.roles.iter().map(|(n, h)| format!("{n} {h}")).collect::<Vec<_>>().join(", "))));
    out.push(("clips", Json::from(k.motion.keys().cloned().collect::<Vec<_>>().join(", "))));
    // (How a seed draws, in one line: the window the size is drawn in, without a pile at its ends.)
    let draws_window = r.reach().ok().and_then(|b| b.into_iter().next()).map(|b| {
        let (lo, hi) = b.printed();
        (b.name, lo, hi, b.unit.name())
    });
    if let Some((bname, lo, hi, unit)) = &draws_window {
        out.push(("draws", Json::from(format!("each residual from a normal truncated to 2.5 spreads (and to a measured range, where one is given), so nothing piles at an end: {bname} {lo}..{hi} {unit} over every seed"))));
    }
    out.push(("own", Json::from(if own.is_empty() { "none: every number is measured".to_string() } else { own.iter().map(|o| o.0.as_str()).collect::<Vec<_>>().join(", ") })));
    out.push(("from", Json::from(entry.from())));
    let x = expand(&r, seed, &AsNamed, &entry.from()).map_err(|e| format!("{e}"))?;
    let drawn_items: Vec<String> = std::iter::once(&x.specimen.size).chain(&x.specimen.numbers).map(|v| format!("{}={}", v.name, v.value)).collect();
    if let Some(s) = seed {
        let mut sp = vec![
            ("seed", Json::from(s)),
            ("drawn", Json::from(drawn_items.join(" "))),
            ("traits", Json::from(x.specimen.traits.iter().map(|(t, v)| format!("{t} {v:+}")).collect::<Vec<_>>().join(", "))),
            ("written", Json::from(format!("{} bones, {} parts, {} clips; recipe {} bytes", x.counts.bones, x.counts.parts, x.counts.clips, x.recipe.len()))),
            ("facts", Json::from(x.facts.iter().map(|(n, v, u)| format!("{n} {v:.4} {u}")).collect::<Vec<_>>().join(", "))),
        ];
        if !x.specimen.assumed.is_empty() {
            sp.push(("assumed", Json::arr(x.specimen.assumed.iter().map(|a| Json::from(a.as_str())))));
        }
        out.push(("specimen", Json::obj(sp)));
    }
    out.push(("use", after_take(&k.name, seed.unwrap_or(1))));
    if !full {
        out.push(("full", Json::from("\"full\": true adds every number with its source or reason, the kind file, and the recipe and clips the seed writes (roles named as roles: your style.json resolves them when it builds)")));
        let mut answer = Json::obj(out);
        if answer.to_string().len() > MAX_SHORT_BYTES {
            // Stage 1: trim verbose boilerplate and repetitive `numbers.` prefixes in `own` while
            // keeping every drawn value, fact, and usage snippet intact.
            if let Some((bname, lo, hi, unit)) = &draws_window {
                answer.set("draws", Json::from(format!("2.5-sd truncated normal: {bname} {lo}..{hi} {unit}")));
            }
            if !own.is_empty() {
                let short_names: Vec<&str> = own.iter().map(|o| o.0.strip_prefix("numbers.").unwrap_or(o.0.as_str())).collect();
                let show = short_names.len().min(10);
                let tail = if short_names.len() > show { format!(" +{} more (full: true)", short_names.len() - show) } else { String::new() };
                answer.set("own", Json::from(format!("{} own: {}{tail}", own.len(), short_names[..show].join(", "))));
            }
            answer.set("full", Json::from("\"full\": true adds every number's provenance, the kind file, and the generated recipe/clips"));
        }
        if answer.to_string().len() > MAX_SHORT_BYTES {
            // Stage 2: further compact `own` and cap `specimen.drawn` for very large plans.
            if !own.is_empty() {
                answer.set("own", Json::from(format!("{} own entries (see \"full\": true)", own.len())));
            }
            if drawn_items.len() > 16 {
                if let Some(mut sp) = answer.get("specimen").cloned() {
                    sp.set("drawn", Json::from(format!("{} (+{} more; full: true)", drawn_items[..16].join(" "), drawn_items.len() - 16)));
                    answer.set("specimen", sp);
                }
            }
        }
        if answer.to_string().len() > MAX_SHORT_BYTES {
            return Err(format!("the short answer for '{}' would pass {MAX_SHORT_BYTES} bytes: ask with \"full\": true", k.name));
        }
        return Ok(answer);
    }
    let mut numbers: Vec<Json> = Vec::new();
    for n in plan.numbers() {
        let mut o = vec![("name", Json::from(n.name)), ("unit", Json::from(n.unit.name())), ("about", Json::from(n.about))];
        match k.numbers.get(n.name) {
            Some(set) => {
                if let Some(s) = set.share {
                    o.push(("share", Json::from(s)));
                }
                if let Some(m) = set.mean {
                    o.push(("mean", Json::from(m)));
                }
                if let Some(sp) = set.spread {
                    o.push(("spread", Json::from(sp)));
                }
                o.push(why_json(&set.why));
            }
            None => {
                o.push(("share", Json::from(n.share)));
                o.push(("own", Json::from("the plan's default")));
            }
        }
        if !n.traits.is_empty() {
            o.push(("moved_by", Json::from(n.traits.iter().map(|(t, w)| format!("{t} x{w}")).collect::<Vec<_>>().join(", "))));
        }
        numbers.push(Json::obj(o));
    }
    out.push(("number_rows", Json::arr(numbers)));
    out.push(("kind_file", Json::from(entry.text)));
    out.push(("recipe", Json::from(x.recipe.as_str())));
    if let Some(a) = &x.anims {
        out.push(("anims", Json::from(a.as_str())));
    }
    let answer = Json::obj(out);
    if answer.to_string().len() > MAX_ANSWER_BYTES {
        return Err(format!("the answer for '{}' would pass {MAX_ANSWER_BYTES} bytes", k.name));
    }
    Ok(answer)
}

/// What `exemplar_take` writes.
#[derive(Debug)]
struct Copy {
    entry: &'static Entry,
    as_name: String,
    /// Its project path (`assets/models/NAME.kind.json`).
    path: String,
    body: String,
    /// The library's kind had a base, now written into the copy.
    based: bool,
}

/// The copy of a library kind a project takes: the kind with its base under it (one file, so one
/// commit), named `as_name`, with where it came from.
#[cfg(test)]
fn copy_of(name: &str, as_name: Option<&str>) -> Result<Copy, String> {
    copy_of_with(name, as_name, BTreeMap::new(), false, None)
}

/// Parses and bounds-checks the optional `colors` object argument of `exemplar_take`.
fn colors_arg(args: &Json) -> Result<BTreeMap<String, String>, String> {
    let Some(v) = args.get("colors").filter(|v| !v.is_null()) else {
        return Ok(BTreeMap::new());
    };
    let pairs = v.as_object().ok_or("'colors' must be an object: {role: \"#rrggbb\" | style_preset}")?;
    let cap = specula_exemplaria::kind::MAX_COLOR_OVERRIDES;
    if pairs.len() > cap {
        return Err(format!("'colors' has {} entries; at most {cap}", pairs.len()));
    }
    let mut out = BTreeMap::new();
    for (k, val) in pairs {
        let s = val.as_str().ok_or_else(|| format!("'colors.{k}' must be a colour string (\"#rrggbb\" or a style.json preset name)"))?;
        if s.is_empty() || s.len() > MAX_WORD {
            return Err(format!("'colors.{k}' must be 1..={MAX_WORD} bytes"));
        }
        if out.insert(k.clone(), s.to_string()).is_some() {
            return Err(format!("'colors.{k}' is given twice"));
        }
    }
    Ok(out)
}

/// Active `Style` governing recipes in [`TAKE_FOLDER`] (`--style` override, else nearest `style.json`).
fn active_style(tools: &Tools, session: &SessionInfo) -> Option<Style> {
    if let Some(over) = &tools.procgen.style {
        return crate::project::read_text(over).ok().and_then(|(t, _)| Style::parse(&t).ok());
    }
    let mut dir = TAKE_FOLDER.to_string();
    loop {
        let path = format!("{dir}/style.json");
        let read = crate::project_tools::call(tools, session, "project_read", &Json::obj([("path", Json::from(path.as_str()))]));
        if !read.is_error {
            if let Some(text) = answer_json(&read).and_then(|a| a.get("text").and_then(Json::as_str).map(str::to_owned)) {
                return Style::parse(&text).ok();
            }
            return None;
        }
        match dir.rsplit_once('/') {
            Some((up, _)) => dir = up.to_string(),
            None => return None,
        }
    }
}

/// Validates per-role `colors` overrides against the kind's plan roles and `#rrggbb` / `style.json` presets.
fn validate_colors(r: &Resolved, colors: &BTreeMap<String, String>, style: Option<&Style>) -> Result<(), String> {
    let valid_roles: Vec<&str> = r.plan.roles().iter().map(|role| role.name).collect();
    let roles_list = valid_roles.join(", ");
    for (role, col) in colors {
        if !valid_roles.contains(&role.as_str()) {
            return Err(format!(
                "'colors.{role}' is not a role of '{}' (valid roles: {roles_list}) [error: invalid_role]",
                r.kind.name
            ));
        }
        if let Some(hex) = col.strip_prefix('#') {
            if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(format!(
                    "'colors.{role}' must be \"#rrggbb\" (6 hex digits) or a style.json preset name, got '{col}' (valid roles for '{}': {roles_list}) [error: invalid_color]",
                    r.kind.name
                ));
            }
            continue;
        }
        if col.is_empty() || !col.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.')) {
            return Err(format!(
                "'colors.{role}' must be \"#rrggbb\" or a style.json preset name, got '{col}' (valid roles for '{}': {roles_list}) [error: invalid_color]",
                r.kind.name
            ));
        }
        match style {
            Some(st) if st.color(col).is_some() => {}
            Some(st) => {
                const MAX_SHOWN: usize = 24;
                let mut presets: Vec<&str> = st.materials.keys().map(String::as_str).collect();
                presets.extend(st.palette.keys().map(String::as_str));
                let shown = if presets.len() > MAX_SHOWN {
                    format!("{}, ... (+{} more)", presets[..MAX_SHOWN].join(", "), presets.len() - MAX_SHOWN)
                } else {
                    presets.join(", ")
                };
                return Err(format!(
                    "'colors.{role}' names unknown style preset '{col}' (available presets: {shown}; valid roles for '{}': {roles_list}) [error: invalid_color]",
                    r.kind.name
                ));
            }
            None => {
                return Err(format!(
                    "'colors.{role}' names preset '{col}', which needs style.json to verify: pass \"#rrggbb\" or create assets/style.json first (valid roles for '{}': {roles_list}) [error: invalid_color]",
                    r.kind.name
                ));
            }
        }
    }
    Ok(())
}

/// [`copy_of`] with optional per-role colour overrides and `use_kind_colors`.
fn copy_of_with(
    name: &str,
    as_name: Option<&str>,
    colors: BTreeMap<String, String>,
    use_kind_colors: bool,
    style: Option<&Style>,
) -> Result<Copy, String> {
    let entry = look_up(name)?;
    let r = entry.resolved().map_err(|e| format!("the library's {} does not resolve: {e}", entry.path))?;
    let as_name = as_name.map_or_else(|| r.kind.name.clone(), str::to_string);
    if !specula_exemplaria::words::valid_name(&as_name) {
        return Err(format!("'as' is a kind's name in the project: a lowercase letter, then lowercase letters, digits and _ (at most {})", specula_exemplaria::words::MAX_NAME));
    }
    validate_colors(&r, &colors, style)?;
    let mut copy: Kind = r.kind.clone();
    copy.name = as_name.clone();
    copy.base = None;
    copy.aliases.retain(|a| *a != as_name);
    copy.from = Some(entry.from());
    copy.colors = colors;
    copy.use_kind_colors = use_kind_colors;
    let mut check_r = r.clone();
    check_r.kind.colors = copy.colors.clone();
    check_r.kind.use_kind_colors = copy.use_kind_colors;
    let checked = checked_at_take(&check_r, &entry.from(), style)?;
    let own = u32::try_from(r.own().len()).unwrap_or(u32::MAX);
    // (Its draws stay keyed on the library kind's name: renamed or not, seed N of the copy is
    // the specimen `exemplar_get` showed at seed N.)
    let streams = Some(r.stream_key().to_string());
    copy.taken = Some(Taken { library: format!("{:016x}", library::version()), base: r.base.clone(), checked, own, streams });
    let body = copy.to_json().to_pretty() + "\n";
    Ok(Copy { entry, path: format!("{TAKE_FOLDER}/{as_name}.kind.json"), as_name, body, based: r.base.is_some() })
}

/// The seeds a take writes and checks before it is written (the mean and these).
const TAKE_SEEDS: [u64; 3] = [1, 2, 3];

/// What a take checks of a kind, and says it checked in the copy: written at its mean and at
/// [`TAKE_SEEDS`], each recipe parsed (its roles as materials of their hint colours, plus any
/// presets from `project_style`) and its clips generated on its rig. A few dozen bones and parts
/// a specimen: bounded by the format.
fn checked_at_take(r: &Resolved, from: &str, project_style: Option<&Style>) -> Result<String, String> {
    let mut style = project_style.cloned().unwrap_or_default();
    for (n, h) in roles_written(r) {
        style.materials.entry(n).or_insert_with(|| {
            let color = specula_model::style::parse_hex(&h).unwrap_or([0.5, 0.5, 0.5, 1.0]);
            specula_model::style::MaterialPreset {
                kind: specula_model::style::MaterialKind::Standard,
                color,
                roughness: 0.8,
                metallic: 0.0,
                emissive: 0.0,
                specular: 0.25,
                opacity: 1.0,
            }
        });
    }
    for seed in std::iter::once(None).chain(TAKE_SEEDS.map(Some)) {
        let at = seed.map_or("its mean".to_string(), |s| format!("seed {s}"));
        let x = expand(r, seed, &AsNamed, from).map_err(|e| format!("the library's kind does not write at {at}: {e}"))?;
        let recipe = specula_model::Recipe::parse(&x.recipe, &style).map_err(|e| format!("the library's kind writes a recipe that does not parse at {at}: {e}"))?;
        if let Some(anims) = &x.anims {
            let params = specula_model::BuildParams { seed, ..specula_model::BuildParams::new(&style) };
            let rig = specula_model::recipe::build_rig_only(&recipe, &params).map_err(|e| format!("its rig at {at}: {e}"))?.ok_or_else(|| format!("its clips have no rig at {at}"))?;
            specula_anim::Skeleton::from_rig(&rig).and_then(|s| specula_anim::AnimSet::load(anims, s)).map_err(|e| format!("its clips at {at}: {e}"))?;
        }
    }
    Ok(format!("at the take: written at its mean and at seeds {}; each recipe parsed and its clips generated on its rig", TAKE_SEEDS.map(|s| s.to_string()).join(", ")))
}

/// The text of a tool's answer, as JSON.
fn answer_json(out: &ToolOutput) -> Option<Json> {
    out.content.iter().find_map(|c| match c {
        specula_protocol::Content::Text(t) => Json::parse(t).ok(),
        specula_protocol::Content::Image { .. } => None,
    })
}

/// A take refused because the project's style resolves some of the kind's roles to nothing (a
/// new project's style has none of them) gets the one call that adds them all, each to the
/// preset nearest in colour to the role's hint: `project_patch` of the style the copy is checked
/// against, at its version. Without it an agent learns one role a refusal (the check stops at
/// the first). Nothing is written here: the agent makes the patch, and may choose other presets.
fn with_roles_fix(tools: &Tools, session: &SessionInfo, out: ToolOutput, roles: &BTreeMap<String, String>, kind: &str, origin: &str) -> ToolOutput {
    let Some(mut answer) = answer_json(&out) else { return out };
    if !answer.to_string().contains("role_unresolved") {
        return out;
    }
    // Under the engine's --style FILE every recipe is checked against that file, not the
    // project's style.json: a patch of the project's would change nothing, so none is offered.
    if let Some(over) = &tools.procgen.style {
        let file = over.file_name().map_or_else(|| "--style".to_string(), |f| f.to_string_lossy().to_string());
        answer.set(
            "fix",
            Json::obj([(
                "why",
                Json::from(format!(
                    "this engine runs with --style ({file}): every recipe is checked against that file, not the project's style.json. Name these roles there (its \"roles\": {{ROLE: PRESET}}), or start the engine without --style: {}",
                    roles.keys().cloned().collect::<Vec<_>>().join(", ")
                )),
            )]),
        );
        return ToolOutput::error(answer.to_string());
    }
    // The style a recipe in the take folder is checked against: the nearest above it.
    let mut found = None;
    let mut dir = TAKE_FOLDER.to_string();
    loop {
        let path = format!("{dir}/style.json");
        let read = crate::project_tools::call(tools, session, "project_read", &Json::obj([("path", Json::from(path.as_str()))]));
        if !read.is_error {
            found = answer_json(&read).map(|a| (path, a));
            break;
        }
        match dir.rsplit_once('/') {
            Some((up, _)) => dir = up.to_string(),
            None => break,
        }
    }
    let Some((path, read)) = found else { return out };
    let (Some(text), Some(version)) = (read.get("text").and_then(Json::as_str), read.get("version").and_then(Json::as_u64)) else { return out };
    let Ok(style) = Style::parse(text) else { return out };
    let ops: Vec<Json> = roles
        .iter()
        .filter(|(role, _)| style.scoped_role(kind, role).is_none() && (origin == kind || style.scoped_role(origin, role).is_none()))
        .filter_map(|(role, hint)| style.role(role, Some(hint)).err().and_then(|m| m.nearest.into_iter().next()).map(|p| Json::obj([("set", Json::from(format!("roles.{role}"))), ("value", Json::from(p))])))
        .collect();
    if ops.is_empty() {
        return out;
    }
    answer.set(
        "fix",
        Json::obj([
            ("why", Json::from(format!("{path} resolves {} of the kind's roles to no preset: this one call names each to the preset nearest its hint colour (choose others if you like); then exemplar_take again", ops.len()))),
            ("call", Json::from("project_patch")),
            ("args", Json::obj([("path", Json::from(path.as_str())), ("expect_version", Json::from(version)), ("ops", Json::arr(ops))])),
        ]),
    );
    ToolOutput::error(answer.to_string())
}

/// Every role a kind's specimen is written in, with the hint colour the write hands the style
/// (the kind's own, its base's, or the plan's default): what a style must resolve.
fn roles_written(r: &Resolved) -> BTreeMap<String, String> {
    struct Recorder(std::cell::RefCell<BTreeMap<String, String>>);
    impl Roles for Recorder {
        fn preset(&self, role: &str, hint: &str) -> Result<String, String> {
            self.0.borrow_mut().insert(role.to_string(), hint.to_string());
            Ok(role.to_string())
        }
    }
    let seen = Recorder(std::cell::RefCell::new(BTreeMap::new()));
    let _ = expand(r, None, &seen, "");
    seen.0.into_inner()
}

fn is_windows_reserved_stem(id: &str) -> bool {
    let stem = id.split('.').next().unwrap_or(id);
    let lower = stem.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "con" | "prn" | "aux" | "nul"
            | "com1" | "com2" | "com3" | "com4" | "com5" | "com6" | "com7" | "com8" | "com9"
            | "lpt1" | "lpt2" | "lpt3" | "lpt4" | "lpt5" | "lpt6" | "lpt7" | "lpt8" | "lpt9"
    )
}

/// Builds a starter `assets/characters/<dna_id>.dna.json` from a `biped` exemplar specimen
/// (at `seed`, or the kind's mean when `None`), stamped with its OS SHA-256 `identity_hash`.
fn dna_from_exemplar(
    entry: &Entry,
    dna_id: &str,
    seed: Option<u64>,
) -> Result<(String, specula_studio::dna::CharacterDna, String), String> {
    if is_windows_reserved_stem(dna_id) {
        return Err(format!("'create_dna' cannot use reserved Windows device name '{dna_id}'"));
    }
    if !specula_studio::dna::valid_id(dna_id) {
        return Err(format!(
            "'create_dna' must be 1..={} lowercase ASCII chars starting with a letter (a-z, 0-9, _, -)",
            specula_studio::dna::MAX_ID_LEN
        ));
    }
    let path = format!("assets/characters/{dna_id}.dna.json");
    crate::project::check_path(&path).map_err(|e| e.message)?;
    let r = entry.resolved().map_err(|e| format!("the library's {} does not resolve: {e}", entry.path))?;
    if r.plan.name() != "biped" {
        return Err(format!(
            "'create_dna' is supported only for 'biped' exemplars ('{}' uses plan '{}')",
            r.kind.name,
            r.plan.name()
        ));
    }
    let x = expand(&r, seed, &AsNamed, &entry.from()).map_err(|e| format!("could not expand '{}': {e}", r.kind.name))?;
    let build_factor = x.specimen.numbers.iter().find(|v| v.name == "build_factor").map(|v| v.value);
    let mut dna = specula_studio::dna::CharacterDna::from_recipe_json(dna_id, &x.recipe, build_factor)
        .map_err(|e| format!("could not stamp character DNA from '{}': {e}", r.kind.name))?;
    let hash = crate::project_kinds::dna_identity_hash(&dna)
        .map_err(|e| format!("could not compute identity hash for character DNA '{dna_id}': {e}"))?;
    dna.identity_hash = Some(hash);
    let body = dna.to_json().to_pretty() + "\n";
    Ok((path, dna, body))
}

/// `exemplar_take`: the copy ([`copy_of_with`]) through `project_write` (or one atomic
/// `ProjectCall::CommitFiles` when `create_dna` also stamps `assets/characters/<id>.dna.json`).
fn take_tool(tools: &Tools, session: &SessionInfo, args: &Json) -> Result<ToolOutput, String> {
    check_keys(args, "exemplar_take", &[&["name", "as", "expect_version", "colors", "use_kind_colors", "create_dna", "seed"]])?;
    let name = text(args, "name", MAX_WORD)?.ok_or("'name' (a kind's name or alias) is required")?;
    let as_name = text(args, "as", specula_exemplaria::words::MAX_NAME)?;
    let expect = int_arg(args, "expect_version", 0, u64::MAX >> 11)?.unwrap_or(0);
    let colors = colors_arg(args)?;
    let use_kind_colors = flag(args, "use_kind_colors")?;
    let create_dna = text(args, "create_dna", specula_studio::dna::MAX_ID_LEN)?;
    let seed = seed_arg(args)?;
    if seed.is_some() && create_dna.is_none() {
        return Err("'seed' on exemplar_take is used only with 'create_dna' to pick which specimen stamps the DNA".to_owned());
    }
    let project_style = if colors.values().any(|c| !c.starts_with('#')) { active_style(tools, session) } else { None };
    let Copy { entry, as_name, path, body, based } = copy_of_with(&name, as_name.as_deref(), colors, use_kind_colors, project_style.as_ref())?;

    if let Some(dna_id) = create_dna {
        let (dna_path, dna, dna_body) = dna_from_exemplar(entry, &dna_id, seed)?;
        // Validate the kind copy with dry_run first so role-resolution fixes and conflict checks
        // behave identically to a plain exemplar_take before committing both files atomically.
        let dry = Json::obj([
            ("path", Json::from(path.as_str())),
            ("text", Json::from(body.as_str())),
            ("expect_version", Json::from(expect)),
            ("dry_run", Json::from(true)),
        ]);
        let check = crate::project_tools::call(tools, session, "project_write", &dry);
        if check.is_error {
            let (roles, origin) = entry.resolved().map(|r| (roles_written(&r), r.stream_key().to_string())).unwrap_or_default();
            return Ok(with_roles_fix(tools, session, check, &roles, &as_name, &origin));
        }
        // Also dry-run `project_write` on `dna_path` so path checks, claims, and version checks
        // run consistently on both files before atomic `CommitFiles`.
        let dna_dry = Json::obj([
            ("path", Json::from(dna_path.as_str())),
            ("text", Json::from(dna_body.as_str())),
            ("expect_version", Json::from(0u64)),
            ("dry_run", Json::from(true)),
        ]);
        let dna_check = crate::project_tools::call(tools, session, "project_write", &dna_dry);
        if dna_check.is_error {
            return Ok(dna_check);
        }
        let dna_problems = crate::project_kinds::validate(&dna_path, crate::project::FileKind::CharacterDna, &dna_body, None, &[]);
        if dna_problems.iter().any(crate::project_kinds::Problem::is_error) {
            let j = Json::obj([
                ("error", Json::from("validation_failed")),
                ("problems", Json::arr(dna_problems.iter().map(crate::project_kinds::Problem::to_json))),
            ]);
            return Ok(ToolOutput::error(j.to_string()));
        }
        let kind_base = if expect == 0 {
            (0u64, 0u64)
        } else {
            let read = crate::project_tools::call(tools, session, "project_read", &Json::obj([("path", Json::from(path.as_str()))]));
            if read.is_error {
                return Ok(read);
            }
            let a = answer_json(&read);
            let ver = a.as_ref().and_then(|j| j.get("version")).and_then(Json::as_u64).unwrap_or(expect);
            let hash = a
                .as_ref()
                .and_then(|j| j.get("text"))
                .and_then(Json::as_str)
                .map(crate::project::text_hash)
                .unwrap_or(0);
            (ver, hash)
        };
        let total_bytes = (body.len() as u64).saturating_add(dna_body.len() as u64);
        if let Err(err_out) = tools.charge_disk_bytes(session, total_bytes) {
            return Ok(err_out);
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let files = vec![
            (path.clone(), kind_base, (crate::project::FileKind::Recipe, std::sync::Arc::from(body.as_str()))),
            (dna_path.clone(), (0, 0), (crate::project::FileKind::CharacterDna, std::sync::Arc::from(dna_body.as_str()))),
        ];
        let sent = tools.send(session, crate::tools::Command::Project(crate::project_tools::ProjectCall::CommitFiles { files, reply: tx }));
        if sent.is_error {
            return Ok(sent);
        }
        let committed = match rx.recv_timeout(crate::project_tools::DEFERRED_WAIT) {
            Ok(crate::project_tools::Committed::Done(j)) => j,
            Ok(crate::project_tools::Committed::Refused(e)) => return Ok(ToolOutput::error(e.to_json().to_string())),
            Ok(crate::project_tools::Committed::Changed) => {
                return Ok(ToolOutput::error(
                    Json::obj([("error", Json::from("stale_version")), ("message", Json::from("file already exists or changed concurrently; retry exemplar_take"))]).to_string(),
                ));
            }
            Err(_) => {
                return Ok(ToolOutput::error(
                    Json::obj([("error", Json::from("no_answer")), ("message", Json::from("timed out waiting for project commit"))]).to_string(),
                ));
            }
        };
        let mut o = vec![("taken", Json::from(path.as_str())), ("from", Json::from(entry.from())), ("bytes", Json::from(body.len()))];
        if based {
            o.push(("base", Json::from("its base is written into the copy: one file holds the whole kind")));
        }
        if let Some(jseq) = committed.get("journal") {
            o.push(("journal", jseq.clone()));
        }
        let mut dna_obj = vec![
            ("id", Json::from(dna.id.as_str())),
            ("path", Json::from(dna_path.as_str())),
            ("anchor_age_years", Json::from(dna.anchor_age_years)),
            ("sex", Json::from(dna.sex.as_str())),
            ("stature_m", Json::from(dna.locked.stature_m)),
        ];
        if let Some(h) = &dna.identity_hash {
            dna_obj.push(("identity_hash", Json::from(h.as_str())));
        }
        if let Some(s) = seed {
            dna_obj.push(("seed", Json::from(s)));
        }
        o.push(("dna", Json::obj(dna_obj)));
        let recipe = format!("models/{as_name}.kind.json");
        o.push(("build", Json::obj([("recipe", Json::from(recipe.as_str())), ("seed", Json::from(seed.unwrap_or(1)))])));
        o.push(("next", Json::from(format!("model_build {{\"recipe\": \"{recipe}\", \"seed\": {}}}; add \"dna\": \"{dna_id}\" to character recipes bound to {dna_path}", seed.unwrap_or(1)))));
        return Ok(ToolOutput::text(Json::obj(o).to_string()));
    }

    let write = Json::obj([("path", Json::from(path.as_str())), ("text", Json::from(body.as_str())), ("expect_version", Json::from(expect))]);
    let out = crate::project_tools::call(tools, session, "project_write", &write);
    if out.is_error {
        let (roles, origin) = entry.resolved().map(|r| (roles_written(&r), r.stream_key().to_string())).unwrap_or_default();
        return Ok(with_roles_fix(tools, session, out, &roles, &as_name, &origin));
    }
    let answer = answer_json(&out);
    let mut o = vec![("taken", Json::from(path.as_str())), ("from", Json::from(entry.from())), ("bytes", Json::from(body.len()))];
    if based {
        o.push(("base", Json::from("its base is written into the copy: one file holds the whole kind")));
    }
    for key in ["version", "journal", "unchanged"] {
        if let Some(v) = answer.as_ref().and_then(|a| a.get(key)) {
            o.push((key, v.clone()));
        }
    }
    let recipe = format!("models/{as_name}.kind.json");
    o.push(("build", Json::obj([("recipe", Json::from(recipe.as_str())), ("seed", Json::from(1))])));
    o.push(("next", Json::from(format!("model_build {{\"recipe\": \"{recipe}\", \"seed\": N}}: each seed another specimen (no seed: the mean); world_spawn {{\"shape\": \"model\", \"recipe\": \"{recipe}\", \"seed\": N}}; change the copy's numbers to change every specimen"))));
    Ok(ToolOutput::text(Json::obj(o).to_string()))
}

pub fn definitions() -> Vec<ToolDef> {
    let s = |max: usize, d: &str| Json::obj([("type", Json::from("string")), ("maxLength", Json::from(max)), ("description", Json::from(d))]);
    let int = |lo: u64, hi: u64, d: &str| Json::obj([("type", Json::from("integer")), ("minimum", Json::from(lo)), ("maximum", Json::from(hi)), ("description", Json::from(d))]);
    let boolean = |d: &str| Json::obj([("type", Json::from("boolean")), ("description", Json::from(d))]);
    let schema = |props: Vec<(&str, Json)>, required: &[&str]| Json::obj([("type", Json::from("object")), ("properties", Json::obj(props)), ("required", Json::arr(required.iter().map(|r| Json::from(*r))))]);
    vec![
        ToolDef {
            name: "exemplar_list".into(),
            description: format!(
                "The library of sample assets: kinds (animals, creatures, machines, trees, plants...) made by code from measured numbers, each seed a different specimen \
                 (two seeds of a kind are two individuals). With nothing asked: every kind by plan on a few lines (under {MAX_INDEX_BYTES} bytes), the other \
                 lists (shapes), and how to ask. With plan, word or role, or rows: true: rows with each kind's size, each number's mean and range over seeds, roles, clips and the calls (spawn, build, scatter) that use it; \
                 at most {} rows and {MAX_ROWS_BYTES} bytes a page, next_cursor for the next. Read-only.",
                LIMITS.1
            ),
            input_schema: schema(
                vec![
                    ("plan", s(MAX_WORD, "Only this plan's kinds (box_creature...: exemplar_list with nothing asked names them).")),
                    ("word", s(MAX_WORD, "Only kinds whose name, an alias or its line has this word.")),
                    ("role", s(MAX_WORD, "Only kinds drawn in this role (coat, claw, hull...).")),
                    ("cursor", s(16, "next_cursor of the page before.")),
                    ("limit", int(1, LIMITS.1 as u64, "Rows a page (default 10).")),
                    ("rows", boolean("Rows of every kind, paged, with no filter.")),
                ],
                &[],
            ),
        },
        ToolDef {
            name: "exemplar_get".into(),
            description: format!(
                "One kind of the library by its name or an alias, short (under {MAX_SHORT_BYTES} bytes): its plan, size, how far it varies, roles, clips, which \
                 numbers are the engine's own, and the calls that take and build it. seed (0..{}): the specimen that seed draws: its numbers, and its bones, \
                 parts and clips counted before any build (any seed a scatter writes; a spawn or a build takes 0..{}). full: true adds every number with its source or reason, the kind file and the recipe and clips \
                 the seed writes. An unknown name answers with the nearest across the kinds and the shapes. Read-only.",
                specula_exemplaria::draw::MAX_SEED,
                crate::world::MAX_MODEL_SEED
            ),
            input_schema: schema(
                vec![
                    ("name", s(MAX_WORD, "The kind's name or an alias.")),
                    ("seed", int(0, specula_exemplaria::draw::MAX_SEED, "A specimen's seed (left out: the kind's mean).")),
                    ("full", boolean("Add the numbers with their sources, the kind file and the written recipe and clips.")),
                ],
                &["name"],
            ),
        },
        ToolDef {
            name: "exemplar_take".into(),
            description: format!(
                "Copies a kind of the library into the project, as {TAKE_FOLDER}/NAME.kind.json (its base, if any, written into it: one file), with where it \
                 came from. Then model_build {{\"recipe\": \"models/NAME.kind.json\", \"seed\": N}} (or model_build_all) or a model entity with that recipe and seed builds a \
                 specimen in the project's own style (its roles resolve to style.json's scoped \"<kind>.<role>\" presets first, then unscoped presets of the same name, or through style.json's \"roles\"). \
                 Pass 'colors' ({{role: \"#rrggbb\" | preset}}) to spawn biome/species variants in one call, or 'use_kind_colors': true to bake the kind's natural hex hints while keeping style.json material finish. \
                 A copy, never a reference: the project's kind changes only when it is edited. Written through project_write (validated, claim-checked, \
                 journaled as you; expect_version 0, the default, means the file must not exist yet)."
            ),
            input_schema: schema(
                vec![
                    ("name", s(MAX_WORD, "The kind's name or an alias.")),
                    ("as", s(specula_exemplaria::words::MAX_NAME, "The copy's name in the project (default: the kind's).")),
                    ("expect_version", int(0, u64::MAX >> 11, "The copy's current version, to overwrite it (0: it must not exist yet).")),
                    (
                        "colors",
                        Json::obj([
                            ("type", Json::from("object")),
                            ("maxProperties", Json::from(specula_exemplaria::kind::MAX_COLOR_OVERRIDES)),
                            ("additionalProperties", Json::obj([("type", Json::from("string")), ("maxLength", Json::from(MAX_WORD))])),
                            ("description", Json::from("Optional per-role colour overrides {role: \"#rrggbb\" | style_preset} (at most 32 entries) to create biome or species colour variants while keeping style.json material finish.")),
                        ]),
                    ),
                    ("use_kind_colors", boolean("When true, bake each role's natural .kind.json default hex hint into the generated recipe while keeping style.json material finish (default false).")),
                    ("create_dna", s(specula_studio::dna::MAX_ID_LEN, "Optional character DNA id (biped exemplars only): also stamps assets/characters/<id>.dna.json atomically from the specimen with OS SHA-256 identity_hash.")),
                    ("seed", int(0, specula_exemplaria::draw::MAX_SEED, "Optional specimen seed used with create_dna (omitted: the kind's mean).")),
                ],
                &["name"],
            ),
        },
    ]
}

#[cfg(test)]
mod tests;
