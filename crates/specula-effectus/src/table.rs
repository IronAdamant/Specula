//! The table: every entry and alias, their arguments, and finding them by the words people use.

use crate::compose::{Ctx, Made};
use std::sync::OnceLock;

/// How an entry plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// Plays until removed (a torch), or for its `duration`.
    Loop,
    /// Ends by itself (a blast).
    Oneshot,
    /// From here to a target (a laser): stage 2.
    Beam,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Loop => "loop",
            Kind::Oneshot => "oneshot",
            Kind::Beam => "beam",
        }
    }
}

/// What an argument's number is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    Metres,
    Seconds,
    MetresPerSecond,
    PerSecond,
    Degrees,
    Count,
    Ratio,
    Hertz,
    Decibels,
    Colour,
    Bool,
}

impl Unit {
    /// The unit's name as the catalogue writes it (`m`, `s`, `m/s`, `/s`, `deg`, `count`, `ratio`,
    /// `hz`, `db`, `colour`, `bool`).
    pub fn name(self) -> &'static str {
        match self {
            Unit::Metres => "m",
            Unit::Seconds => "s",
            Unit::MetresPerSecond => "m/s",
            Unit::PerSecond => "/s",
            Unit::Degrees => "deg",
            Unit::Count => "count",
            Unit::Ratio => "ratio",
            Unit::Hertz => "hz",
            Unit::Decibels => "db",
            Unit::Colour => "colour",
            Unit::Bool => "bool",
        }
    }
}

/// An argument's value when not given.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Default {
    Num(f64),
    Bool(bool),
    /// An sRGB colour as `#rrggbb` (a colour role's).
    Colour(&'static str),
    /// Not set unless given (a loop's `duration`: until removed).
    None,
}

/// One argument of an entry.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Arg {
    /// snake_case ASCII.
    pub name: &'static str,
    /// What it is, in a few words.
    pub about: &'static str,
    pub unit: Unit,
    pub default: Default,
    /// The least and greatest number (ignored for booleans and colours).
    pub min: f64,
    pub max: f64,
    /// Must be a whole number.
    pub integer: bool,
}

pub(crate) const fn num(name: &'static str, about: &'static str, unit: Unit, default: f64, min: f64, max: f64) -> Arg {
    Arg { name, about, unit, default: Default::Num(default), min, max, integer: false }
}
pub(crate) const fn count(name: &'static str, about: &'static str, default: f64, min: f64, max: f64) -> Arg {
    Arg { name, about, unit: Unit::Count, default: Default::Num(default), min, max, integer: true }
}
pub(crate) const fn flag(name: &'static str, about: &'static str, default: bool) -> Arg {
    Arg { name, about, unit: Unit::Bool, default: Default::Bool(default), min: 0.0, max: 1.0, integer: false }
}

/// A colour an entry is drawn in, by role (`core`, `flame`, `ember`, `smoke`): the default is
/// sRGB `#rrggbb`, and every place the entry's natural look uses exactly that colour takes the
/// role's colour (docs/design/EFFECTUS.md, "The look is the project's").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Role {
    pub name: &'static str,
    pub default: &'static str,
}

/// A colour an entry draws as one of its roles times a gain over one, so that one step of a byte
/// of the role is up to the gain's steps of that colour (rounded up): `(entry, role, what it
/// colours, gain)`. Every other colour an entry draws from a role is the role's, a mix of roles or
/// the role at a brightness under one, and moves at most one step for one.
pub const DERIVED_BY_A_GAIN: &[(&str, &str, &str, f32)] = &[("fire", "soot", "the smoke's tail", 1.6), ("explosion", "cloud", "the smoke's haze", 1.25)];

/// The parts an entry can make.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Parts {
    pub particles: bool,
    pub light: bool,
    pub decal: bool,
    pub sound: bool,
    /// An Elementa behaviour it can start (named, not run: stage 6).
    pub behaviour: bool,
}

impl Parts {
    /// `P L D S B` as the design's table writes them.
    pub fn letters(self) -> String {
        let mut s = Vec::new();
        for (on, l) in [(self.particles, "P"), (self.light, "L"), (self.decal, "D"), (self.sound, "S"), (self.behaviour, "B")] {
            if on {
                s.push(l);
            }
        }
        s.join(" ")
    }
}

/// The Elementa behaviour an entry can start, and the boolean argument that asks for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Behaviour {
    /// `ignite`, `blast`, ...
    pub name: &'static str,
    /// The argument that starts it (`spread`, `blast`): off by default (an entry never starts a
    /// behaviour unless asked).
    pub arg: &'static str,
}

/// One entry of the table.
#[derive(Clone, Copy)]
pub struct Entry {
    /// snake_case ASCII, unique over names and aliases.
    pub name: &'static str,
    /// What it is listed with.
    pub family: &'static str,
    /// One line.
    pub about: &'static str,
    pub kind: Kind,
    /// Its own arguments (the common ones are added by [`args_of`]).
    pub args: &'static [Arg],
    pub roles: &'static [Role],
    pub parts: Parts,
    pub behaviour: Option<Behaviour>,
    /// One of the eight effects Scintilla had built in before the table (its name stays an
    /// entry; its look is the table's to change).
    pub builtin: bool,
    pub(crate) make: fn(&Ctx) -> Made,
}

impl std::fmt::Debug for Entry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Entry").field("name", &self.name).finish()
    }
}

/// Another word for an entry, perhaps with numbers set (`torch` is `fire` with `radius` 0.08).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Alias {
    pub name: &'static str,
    pub of: &'static str,
    pub sets: &'static [(&'static str, f64)],
}

/// Common to every entry: a multiplier on its natural size.
pub const SIZE: Arg = num("size", "multiplier on its natural size (a uniform scale, with time as the square root)", Unit::Ratio, 1.0, 0.1, 10.0);
/// Emissive brightness and the light.
pub const INTENSITY: Arg = num("intensity", "multiplier on its glow and its light", Unit::Ratio, 1.0, 0.0, 4.0);
/// Its light (entries with one).
pub const LIGHT: Arg = flag("light", "its light is on", true);
/// Its sound (entries with one).
pub const SOUND: Arg = flag("sound", "its sound plays", true);
/// Gain on its sound (entries with one), dB: a playback gain, the recipe keeps its loudness.
pub const VOLUME: Arg = num("volume", "gain on its sound", Unit::Decibels, 0.0, -40.0, 6.0);
/// A loop's length (none: until removed).
pub const DURATION: Arg = Arg { name: "duration", about: "seconds it plays (none: until removed)", unit: Unit::Seconds, default: Default::None, min: 0.1, max: 3600.0, integer: false };
/// The 2D variant.
pub const PLANE: Arg = flag("plane", "the 2D variant (stage 1: no soft edges, ground discs become lines; motion along Z stays until stage 3)", false);
/// Varies the pattern between instances.
pub const SEED: Arg = count("seed", "varies the pattern between instances", 0.0, 0.0, 4_294_967_295.0);

/// Every argument of an entry, in the order the catalogue lists them: its own, its colour roles,
/// then the common ones its parts and kind take.
pub fn args_of(entry: &Entry) -> Vec<Arg> {
    let mut out: Vec<Arg> = entry.args.to_vec();
    for r in entry.roles {
        out.push(Arg { name: r.name, about: "colour of this role", unit: Unit::Colour, default: Default::Colour(r.default), min: 0.0, max: 1.0, integer: false });
    }
    out.push(SIZE);
    out.push(INTENSITY);
    if entry.parts.light {
        out.push(LIGHT);
    }
    if entry.parts.sound {
        out.push(SOUND);
        out.push(VOLUME);
    }
    if entry.kind == Kind::Loop {
        out.push(DURATION);
    }
    out.push(PLANE);
    out.push(SEED);
    out
}

/// Every entry, in catalogue order.
pub fn entries() -> &'static [Entry] {
    static ALL: OnceLock<Vec<Entry>> = OnceLock::new();
    ALL.get_or_init(|| crate::entries::LISTS.iter().flat_map(|l| l.iter().copied()).collect())
}

/// Every alias.
pub fn aliases() -> &'static [Alias] {
    crate::entries::ALIASES
}

/// The families in catalogue order (each entry's, first seen first).
pub fn families() -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::new();
    for e in entries() {
        if !out.contains(&e.family) {
            out.push(e.family);
        }
    }
    out
}

/// The entry of this exact name (no aliases).
pub fn entry(name: &str) -> Option<&'static Entry> {
    entries().iter().find(|e| e.name == name)
}

/// What a word found: an entry, and the alias it was reached by.
#[derive(Clone, Copy, Debug)]
pub struct Found {
    pub entry: &'static Entry,
    pub alias: Option<&'static Alias>,
}

impl Found {
    /// The word it was found by.
    pub fn name(&self) -> &'static str {
        self.alias.map_or(self.entry.name, |a| a.name)
    }
}

/// An entry by its name or an alias; `Err` holds the nearest words (at most five).
pub fn find(word: &str) -> Result<Found, Vec<&'static str>> {
    if let Some(e) = entry(word) {
        return Ok(Found { entry: e, alias: None });
    }
    if let Some(a) = aliases().iter().find(|a| a.name == word) {
        if let Some(e) = entry(a.of) {
            return Ok(Found { entry: e, alias: Some(a) });
        }
    }
    Err(nearest(word))
}

/// The words nearest to `word` by edit distance (names and aliases), closest first, at most five.
pub fn nearest(word: &str) -> Vec<&'static str> {
    let words = entries().iter().map(|e| e.name).chain(aliases().iter().map(|a| a.name));
    let w: Vec<u8> = word.bytes().take(64).collect();
    let mut scored: Vec<(usize, &'static str)> = words
        .map(|x| (edit_distance(&w, x.as_bytes()), x))
        .filter(|(d, x)| *d <= (x.len() / 2).max(2) || (!w.is_empty() && x.as_bytes().windows(w.len()).any(|y| y == w.as_slice())))
        .collect();
    scored.sort();
    scored.dedup_by(|a, b| a.1 == b.1);
    scored.into_iter().take(5).map(|(_, x)| x).collect()
}

fn edit_distance(a: &[u8], b: &[u8]) -> usize {
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut cur = vec![i + 1; b.len() + 1];
        for (j, cb) in b.iter().enumerate() {
            cur[j + 1] = (prev[j] + usize::from(ca != cb)).min(prev[j + 1] + 1).min(cur[j] + 1);
        }
        prev = cur;
    }
    prev[b.len()]
}

/// The parts of entry `name` that are blood or gore ([`crate::entries`]'s `GORE`): emitter names,
/// and `"decal"` for its decal. Empty for an entry without any.
pub fn gore_parts(name: &str) -> &'static [&'static str] {
    crate::entries::GORE.iter().find(|(n, _)| *n == name).map_or(&[], |(_, p)| *p)
}
