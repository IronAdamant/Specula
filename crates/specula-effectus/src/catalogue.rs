//! What an agent reads: the catalogue (every name by family, under [`MAX_INDEX_BYTES`]), rows
//! with each argument (a page under [`MAX_ROWS_BYTES`]), and one entry with its cost and what to
//! paste (under [`MAX_SHORT_BYTES`] unless `full`). The engine's `effectus_list` and
//! `effectus_get` answer these as they are.

use crate::args::{value_json, Args, Value};
use crate::compose::{compose_unguarded, governor_refusal, ComposeError, Composite, Cost, Palette, SoundPart};
use crate::table::{aliases, args_of, entries, families, Arg, Constant, Default, Entry, Found, Owed, Unit};
use specula_core::Json;

/// The first answer (nothing asked), bytes.
pub const MAX_INDEX_BYTES: usize = 3 * 1024;
/// A page of rows, bytes.
pub const MAX_ROWS_BYTES: usize = 8 * 1024;
/// One entry without `full`, bytes.
pub const MAX_SHORT_BYTES: usize = 3 * 1024;
/// Any answer, bytes.
pub const MAX_ANSWER_BYTES: usize = 64 * 1024;
/// Rows a page holds at most.
pub const MAX_ROWS: usize = 64;

fn num(x: f64) -> String {
    format!("{x}")
}

/// One argument as a line: its unit, default and range, then its nature and its default's source
/// tag: `radius m 0.16 (0.03..5) physical own`, `carried bool false choice own`. A narrowed range
/// follows the static one inside its brackets (EFFECTUS.md 1(e)): `(0.1..10; 0.1..6 when light is
/// false)`, `(0..38.8; 0..28.2 when plane)`.
pub fn arg_line(a: &Arg) -> String {
    let range = match a.narrowed {
        None => format!("({}..{})", num(a.min), num(a.max)),
        Some(n) => {
            let when = if n.when { n.by.to_string() } else { format!("{} is false", n.by) };
            format!("({}..{}; {}..{} when {when})", num(a.min), num(a.max), num(n.min), num(n.max))
        }
    };
    let head = match (a.unit, a.default) {
        (Unit::Bool, Default::Bool(b)) => format!("{} bool {b}", a.name),
        (Unit::Colour, Default::Colour(c)) => format!("{} colour {c}", a.name),
        (_, Default::None) => format!("{} {} none {range}", a.name, a.unit.name()),
        (_, Default::Num(d)) => format!("{} {} {} {range}", a.name, a.unit.name(), num(d)),
        _ => a.name.to_string(),
    };
    format!("{head} {} {}", a.nature.name(), a.source.tag())
}

/// Where an argument's numbers come from, in words (for `full`): what physical quantity it is
/// (`means`, a physical argument's only), its default's source and its range's.
pub fn arg_sources(a: &Arg) -> Json {
    let mut f = Vec::new();
    if let Some(m) = &a.means {
        f.push(("means", Json::from(m.words())));
    }
    f.push(("source", Json::from(a.source.words())));
    f.push(("range_from", Json::from(a.range_from.words())));
    if let Some(n) = &a.narrowed {
        f.push(("narrowed_from", Json::from(n.source.words())));
    }
    Json::obj(f)
}

/// One constant as a line (EFFECTUS.md 1(e)): its name, its values, its unit, the law it is
/// multiplied by and its source's tag: `fire.flames.rate 26 /s × nf / √max(√L, 1) × (1 − b) own`.
pub fn constant_line(c: &Constant) -> String {
    let values: Vec<String> = c.values.iter().map(|v| num(*v)).collect();
    let times = if c.times.is_empty() { String::new() } else { format!(" × {}", c.times) };
    format!("{} {} {}{times} {}", c.name, values.join(", "), c.unit.name(), c.source.tag())
}

/// One owed number as a line (EFFECTUS.md 1(b), 1(e)): its name, `owed`, its unit, what must be
/// worked out, the item that owes it and the provisional constant it replaces:
/// `fire.law.flame_length_ref owed m: <what> (by item L; replaces none)`.
pub fn owed_line(o: &Owed) -> String {
    format!("{} owed {}: {} (by {}; replaces {})", o.name, o.unit.name(), o.what, o.by, o.replaces.unwrap_or("none"))
}

/// A cursor [`constants`] never gave: at or past the end of an entry's rows (rev-fxb/1, finding 8).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CursorError {
    /// `cursor_past_end`.
    pub code: &'static str,
    /// The cursor given.
    pub cursor: usize,
    /// The entry's rows, constants and owed rows together: a cursor is below it.
    pub total: usize,
}

impl std::fmt::Display for CursorError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "'cursor': {} is past the end of the {} rows; a page's next_cursor is the cursor to give ({})", self.cursor, self.total, self.code)
    }
}

/// A page of an entry's constants, then its owed rows (EFFECTUS.md 1(e)): from `cursor` (counted
/// over the constants and then the owed rows), as many as fit under [`MAX_ROWS_BYTES`], with
/// `next_cursor` (`null` on the last page). `total` counts both. A cursor at or past `total` is
/// refused, with the count as data ([`CursorError`]), but for 0 on an entry with no rows: its
/// one page is empty.
pub fn constants(e: &Entry, cursor: usize) -> Result<Json, CursorError> {
    let lines: Vec<(bool, String)> = e.constants.iter().map(|c| (false, constant_line(c))).chain(e.owed.iter().map(|o| (true, owed_line(o)))).collect();
    if cursor >= lines.len() && !(cursor == 0 && lines.is_empty()) {
        return Err(CursorError { code: "cursor_past_end", cursor, total: lines.len() });
    }
    let (mut kept, mut owed) = (Vec::new(), Vec::new());
    // The page's own words (its name, keys, counts and cursor), counted before its rows.
    let mut bytes = 96 + e.name.len();
    let mut at = cursor;
    while at < lines.len() {
        let (is_owed, line) = &lines[at];
        let n = Json::from(line.as_str()).to_string().len() + 1;
        if (!kept.is_empty() || !owed.is_empty()) && bytes + n > MAX_ROWS_BYTES - 128 {
            break;
        }
        bytes += n;
        if *is_owed {
            owed.push(Json::from(line.as_str()));
        } else {
            kept.push(Json::from(line.as_str()));
        }
        at += 1;
    }
    let mut f = vec![("name", Json::from(e.name)), ("total", Json::from(lines.len())), ("constants", Json::Arr(kept))];
    if !owed.is_empty() {
        f.push(("owed", Json::Arr(owed)));
    }
    f.push(("next_cursor", if at < lines.len() { Json::from(at) } else { Json::Null }));
    Ok(Json::obj(f))
}

fn aliases_of(e: &Entry) -> Vec<&'static str> {
    aliases().iter().filter(|a| a.of == e.name).map(|a| a.name).collect()
}

/// Every name by family, one line each, and how to ask for more.
pub fn index() -> Json {
    let fams: Vec<Json> = families()
        .into_iter()
        .map(|f| {
            let names: Vec<String> = entries()
                .iter()
                .filter(|e| e.family == f)
                .map(|e| {
                    let al = aliases_of(e);
                    if al.is_empty() {
                        e.name.to_string()
                    } else {
                        format!("{} ({})", e.name, al.join(", "))
                    }
                })
                .collect();
            Json::obj([("family", Json::from(f)), ("entries", Json::from(names.join(", ")))])
        })
        .collect();
    Json::obj([
        ("entries", Json::from(entries().len())),
        ("families", Json::Arr(fams)),
        (
            "next",
            Json::from(
                "effectus_get {name, args?} for one entry: its numbers (unit default (range) nature source; full: where each comes from), what it costs, and the vfx component to paste into world_spawn; \
                 effectus_list {family | word, rows: true} for rows with every argument. Every entry takes size, intensity and seed; loops take duration; colours by role \
                 (a project's palette names them <family>_<role>).",
            ),
        ),
    ])
}

/// One entry as a row: what it is, its kind, parts, aliases and every argument.
pub fn row(e: &Entry) -> Json {
    let mut f = vec![
        ("name", Json::from(e.name)),
        ("family", Json::from(e.family)),
        ("kind", Json::from(e.kind.name())),
        ("parts", Json::from(e.parts.letters())),
        ("about", Json::from(e.about)),
    ];
    let al = aliases_of(e);
    if !al.is_empty() {
        f.push(("aliases", Json::from(al.join(", "))));
    }
    f.push(("args", Json::arr(args_of(e).iter().map(|a| Json::from(arg_line(a))))));
    Json::obj(f)
}

/// A page of rows: entries of `family`, or whose name, alias, family or line contains `word`
/// (`None`: all), from `cursor`, at most `limit`, ending early before [`MAX_ROWS_BYTES`].
pub fn rows(family: Option<&str>, word: Option<&str>, cursor: usize, limit: usize) -> Json {
    let all: Vec<&Entry> = entries()
        .iter()
        .filter(|e| family.is_none_or(|f| e.family == f))
        .filter(|e| word.is_none_or(|w| e.name.contains(w) || e.family.contains(w) || e.about.contains(w) || aliases_of(e).iter().any(|a| a.contains(w))))
        .collect();
    let mut out = Vec::new();
    let mut bytes = 64;
    let mut at = cursor;
    while at < all.len() && out.len() < limit.min(MAX_ROWS) {
        let r = row(all[at]);
        let n = r.to_string().len() + 1;
        if !out.is_empty() && bytes + n > MAX_ROWS_BYTES - 128 {
            break;
        }
        bytes += n;
        out.push(r);
        at += 1;
    }
    Json::obj([("total", Json::from(all.len())), ("rows", Json::Arr(out)), ("next_cursor", if at < all.len() { Json::from(at) } else { Json::Null })])
}

/// The `vfx` component that plays this entry with the given arguments.
pub fn component(found: &Found, args: &Args) -> Json {
    let given = args.given_json();
    let mut f = vec![("effect", Json::from(found.name()))];
    // An alias's own numbers are its; only the caller's go into `args`.
    let own: Vec<(String, Json)> = given.as_object().unwrap_or(&[]).iter().filter(|(k, _)| found.alias.is_none_or(|a| !a.sets.iter().any(|(n, _)| n == k))).cloned().collect();
    if !own.is_empty() {
        f.push(("args", Json::Obj(own)));
    }
    Json::obj(f)
}

/// A project file (`effects/<name>.json`) that keeps this entry with these numbers.
pub fn file(found: &Found, args: &Args) -> Json {
    Json::obj([("effectus", Json::from(1)), ("from", Json::from(found.entry.name)), ("args", args.given_json())])
}

/// One entry, its arguments' values, what it costs at them, and what to paste. `full` adds the
/// composed Scintilla effect, decal and sound recipe.
///
/// An entry refused until the flash governor exists ([`crate::refused_until_governor`]) is
/// answered as any entry is (its arguments, sources, cost and the paste), with `refused`: the
/// refusal's sentence (the words [`crate::compose()`]'s `governor_missing` error carries), with
/// and without `full`; and what was composed (the effect, the decal, the sound) is never handed
/// back for it, `full` included: with `full`, `composed` holds the refusal's code
/// (`governor_missing`) in their place.
pub fn describe(found: &Found, args: &Args, palette: Option<&Palette>, full: bool) -> Result<Json, ComposeError> {
    let refused = crate::refused_until_governor(found.entry).then(|| governor_refusal(found));
    let c = compose_unguarded(found, args, palette)?;
    let cost = Cost::of(&c);
    let e = found.entry;
    let mut f = vec![("name", Json::from(found.name()))];
    if found.alias.is_some() {
        f.push(("entry", Json::from(e.name)));
    }
    f.extend([
        ("family", Json::from(e.family)),
        ("kind", Json::from(e.kind.name())),
        ("parts", Json::from(e.parts.letters())),
        ("about", Json::from(e.about)),
        ("args", Json::arr(args_of(e).iter().map(|a| Json::from(arg_line(a))))),
    ]);
    let given = args.given_json();
    if given.as_object().is_some_and(|o| !o.is_empty()) {
        f.push(("given", given));
    }
    f.push(("cost", cost.to_json()));
    if let Some(b) = &c.behaviour {
        f.push(("behaviour", Json::obj([("name", Json::from(b.name)), ("run", Json::from(false)), ("args", Json::obj(b.args.iter().map(|(k, v)| (*k, Json::from(*v)))))])));
    }
    if let Some(s) = c.shake {
        f.push(("shake_m", Json::from(specula_core::dmath::round_f64(f64::from(s) * 1000.0) / 1000.0)));
    }
    if !c.notes.is_empty() {
        f.push(("notes", Json::arr(c.notes.iter().map(|n| Json::from(n.as_str())))));
    }
    f.push(("component", Json::obj([("vfx", component(found, args))])));
    f.push(("file", file(found, args)));
    if let Some(why) = &refused {
        f.push(("refused", Json::from(why.message.as_str())));
    }
    if full {
        f.push(("arg_sources", Json::obj(args_of(e).iter().map(|a| (a.name, arg_sources(a))))));
        // The entry's owed numbers (EFFECTUS.md 1(e)); its constants are on their own pages.
        if !e.owed.is_empty() {
            f.push(("owed", Json::arr(e.owed.iter().map(|o| Json::from(owed_line(o))))));
        }
    }
    if let (true, Some(why)) = (full, &refused) {
        // In the place of the effect, the decal and the sound: the refusal's code (EFFECTUS.md,
        // "Not shown before the governor, enforced (L2)").
        f.push(("composed", Json::from(why.code.as_str())));
    }
    if full && refused.is_none() {
        f.push(("effect", c.effect.to_json()));
        if let Some(d) = &c.decal {
            f.push(("decal", d.to_json()));
        }
        if let Some(s) = &c.sound {
            f.push(("sound", match &s.part {
                SoundPart::Recipe(r) => r.clone(),
                SoundPart::Named(n) => Json::from(n.as_str()),
            }));
            f.push(("sound_gain_db", Json::from(s.gain_db)));
        }
    }
    Ok(Json::obj(f))
}

/// Every argument and its value (for an answer that lists them all).
pub fn values(args: &Args) -> Json {
    Json::obj(args.iter().filter(|(_, v)| !matches!(v, Value::None)).map(|(a, v)| (a.name, value_json(v))))
}

/// What a composite is, in one line (for tools that list many).
pub fn line(c: &Composite) -> String {
    let cost = Cost::of(c);
    format!("{} ({}): {} particles at peak, {} light, {} decal, sound {:.1} s", c.name, c.entry, cost.particles, cost.lights, cost.decals, cost.sound_s)
}
