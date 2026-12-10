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
    /// Kilowatts: a heat release.
    Kilowatts,
    /// Kelvin: a temperature.
    Kelvin,
    /// Kilowatts a square metre: a heat flux.
    KilowattsPerSquareMetre,
    /// Watts a metre: a power along a length.
    WattsPerMetre,
    /// Kiloamperes: a current.
    Kiloamperes,
    /// Metres a second squared: an acceleration (a part's buoyancy, `gravity`). A constant's unit
    /// (build item B: fire's `gravity` constants), in no argument today and not in [`Unit::PHYSICAL`]
    /// (wind's W5b-1, EFFECTUS.md, is to put it there for its `g`).
    MetresPerSecondSquared,
    /// Degrees a second: a spin rate (`spin_deg`). A constant's unit, and in no argument.
    DegreesPerSecond,
    /// A spatial frequency, a metre's (the curl noise's lattice cells a metre). A constant's unit,
    /// and in no argument.
    PerMetre,
    /// A frequency times the square root of a metre: the coefficient of a law f = c / √D, D a length
    /// in metres (the flame's puffing, R8-C3: 1.5 hz·√m). A constant's unit, in no argument and not
    /// in [`Unit::PHYSICAL`] (rev-fxb/1, finding 10: the coefficient was in `hz`).
    HertzRootMetres,
    /// One of a closed list of names (no argument has it yet: a class is a measure's).
    Class,
}

impl Unit {
    /// The unit's name as the catalogue writes it (`m`, `s`, `m/s`, `/s`, `deg`, `count`, `ratio`,
    /// `hz`, `db`, `colour`, `bool`, `kW`, `K`, `kW/m2`, `W/m`, `kA`, `m/s2`, `deg/s`, `/m`, `hz·√m`, `class`).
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
            Unit::Kilowatts => "kW",
            Unit::Kelvin => "K",
            Unit::KilowattsPerSquareMetre => "kW/m2",
            Unit::WattsPerMetre => "W/m",
            Unit::Kiloamperes => "kA",
            Unit::MetresPerSecondSquared => "m/s2",
            Unit::DegreesPerSecond => "deg/s",
            Unit::PerMetre => "/m",
            Unit::HertzRootMetres => "hz·√m",
            Unit::Class => "class",
        }
    }

    /// Every unit, in the order of [`Unit::name`].
    pub const ALL: [Unit; 21] = [
        Unit::Metres,
        Unit::Seconds,
        Unit::MetresPerSecond,
        Unit::PerSecond,
        Unit::Degrees,
        Unit::Count,
        Unit::Ratio,
        Unit::Hertz,
        Unit::Decibels,
        Unit::Colour,
        Unit::Bool,
        Unit::Kilowatts,
        Unit::Kelvin,
        Unit::KilowattsPerSquareMetre,
        Unit::WattsPerMetre,
        Unit::Kiloamperes,
        Unit::MetresPerSecondSquared,
        Unit::DegreesPerSecond,
        Unit::PerMetre,
        Unit::HertzRootMetres,
        Unit::Class,
    ];

    /// The units a physical argument may be in (docs/design/EFFECTUS.md, "Each number's source",
    /// 1(a)): an SI unit or SI multiple, the degree where a source measures the angle, or the SI's
    /// unit one written `ratio` or `count`.
    pub const PHYSICAL: [Unit; 13] = [
        Unit::Metres,
        Unit::Seconds,
        Unit::MetresPerSecond,
        Unit::PerSecond,
        Unit::Hertz,
        Unit::Kilowatts,
        Unit::Kelvin,
        Unit::KilowattsPerSquareMetre,
        Unit::WattsPerMetre,
        Unit::Kiloamperes,
        Unit::Degrees,
        Unit::Ratio,
        Unit::Count,
    ];
}

/// What an argument's number is, declared by its entry and never read from its unit
/// (docs/design/EFFECTUS.md, "Each number's source", 1(a)).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Nature {
    /// A quantity of the thing itself (a length, a time, a heat release, a temperature), with a
    /// source saying which ([`Arg::means`]).
    Physical,
    /// A knob of appearance: a multiplier on a natural size, how much smoke, a colour, a rate of
    /// drawn particles, how long it plays.
    Look,
    /// A switch, a seed, or a count that selects.
    Choice,
}

impl Nature {
    /// `physical`, `look` or `choice`.
    pub fn name(self) -> &'static str {
        match self {
            Nature::Physical => "physical",
            Nature::Look => "look",
            Nature::Choice => "choice",
        }
    }
}

/// Where a number comes from (docs/design/EFFECTUS.md, "Each number's source", 1(a)).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// A filed research file's section, and the opening words of the row read there, by the
    /// grammar of [`crate::fontes`].
    Filed { file: &'static str, section: &'static str, row: &'static str },
    /// Worked out by a stated calculation: the formula, naming every filed id and constant it uses;
    /// it holds at least one filed tag that resolves (what it was calculated from).
    Calculated(&'static str),
    /// The engine's own, with its reason.
    Own(&'static str),
    /// A limit of the engine or of a format, by name.
    Limit(&'static str),
    /// Not sourced yet: the entry is on the unsourced list (a label of work owed, never a default).
    Unsourced,
}

impl Source {
    /// How the source prints in an argument's line: the filed tag (`J11-4`, `R8-C3/C3-1`), `calc`,
    /// `own`, `limit` or `unsourced`.
    pub fn tag(&self) -> String {
        match self {
            Source::Filed { file, section, .. } => crate::fontes::tag(file, section),
            Source::Calculated(_) => "calc".into(),
            Source::Own(_) => "own".into(),
            Source::Limit(_) => "limit".into(),
            Source::Unsourced => "unsourced".into(),
        }
    }

    /// The source in words: `J11-4, row 'Heskestad mean flame height'`, `calculated: <formula>`,
    /// `own: <reason>`, `limit: <name>`, `unsourced`.
    pub fn words(&self) -> String {
        match self {
            Source::Filed { file, section, row } => format!("{}, row '{row}'", crate::fontes::tag(file, section)),
            Source::Calculated(c) => format!("calculated: {c}"),
            Source::Own(r) => format!("own: {r}"),
            Source::Limit(n) => format!("limit: {n}"),
            Source::Unsourced => "unsourced".into(),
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
    /// What its number is, declared (never read from its unit).
    pub nature: Nature,
    /// For a physical argument only: the source saying which physical quantity it is.
    pub means: Option<Source>,
    /// Where its default comes from.
    pub source: Source,
    /// Where its range comes from (a boolean's and a colour's: the format's limit).
    pub range_from: Source,
    /// A narrower range that holds while a boolean choice has a given value (`turn` under
    /// `plane`): a value outside it is refused then, naming the choice (EFFECTUS.md, "Each
    /// number's source", 1(g)). In the table: fire's `size`, narrowed while its `light` is off
    /// (EFFECTUS.md 2.1, "The fire's mend, as built").
    pub narrowed: Option<Narrowed>,
}

impl Arg {
    /// The same argument, saying which physical quantity it is.
    pub(crate) const fn means(self, means: Source) -> Arg {
        Arg { means: Some(means), ..self }
    }
    /// The same argument with its default's source and its range's.
    pub(crate) const fn src(self, source: Source, range_from: Source) -> Arg {
        Arg { source, range_from, ..self }
    }
    /// The same argument with a range a choice narrows.
    pub(crate) const fn narrow(self, narrowed: Narrowed) -> Arg {
        Arg { narrowed: Some(narrowed), ..self }
    }
    /// The range that holds while the choice `by` is `on`: the narrowed one when `on` is its
    /// `when`, else the static one.
    pub fn range_when(&self, on: bool) -> (f64, f64) {
        match self.narrowed {
            Some(n) if n.when == on => (n.min, n.max),
            _ => (self.min, self.max),
        }
    }
}

/// A range a boolean choice narrows (EFFECTUS.md, "Each number's source", 1(g)): while the
/// argument `by` is `when`, the argument's value must lie in `min..=max`, inside its static range.
/// A choice may narrow a range, never widen it; a number never narrows another number's range.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Narrowed {
    /// The boolean choice that narrows it (`plane`).
    pub by: &'static str,
    /// The choice's value at which the narrower range holds.
    pub when: bool,
    pub min: f64,
    pub max: f64,
    /// Where the narrower range comes from.
    pub source: Source,
}

/// A measure's most points at a parameter that is not an argument (EFFECTUS.md, "Each number's
/// source", 1(c) and 1(h)).
pub const MAX_MEASURE_POINTS: usize = 8;

/// A measure's value of a kind that is not one number (EFFECTUS.md, "Each number's source", 1(c),
/// where the type is written `Value`; named `MeasureValue` here because [`crate::args::Value`] is
/// an argument's). Lightning's first build item (L1) builds these three kinds; the plain number
/// and the range arrive with the measures themselves (the schema's item C).
///
/// Make an `At` with [`MeasureValue::at`] and a `Class` with [`MeasureValue::class`], which refuse
/// what [`MeasureValue::check`] refuses; a value written as a literal is checked by `check`, and
/// [`MeasureValue::to_json`] checks it before printing it.
#[derive(Clone, Debug, PartialEq)]
pub enum MeasureValue {
    /// An sRGB colour, printed `#rrggbb` (unit `colour`).
    Colour([u8; 3]),
    /// One word of a closed list the measure names (unit `class`, which no argument may take).
    Class { is: &'static str, of: &'static [&'static str] },
    /// A function of a parameter that is not an argument, at the measure's own listed points (at
    /// most [`MAX_MEASURE_POINTS`]): (the parameter's value, the measure's value). `param_unit` is
    /// the parameter's unit (`m` for a distance d); the value's unit is the measure's own.
    At { param: &'static str, param_unit: Unit, points: Vec<(f64, f64)> },
}

/// Why a measure's value was refused: structured, with the part it is about.
#[derive(Clone, Debug, PartialEq)]
pub struct MeasureError {
    /// `too_many_points`, `no_points`, `not_finite`, `params_not_increasing`, `empty_param`,
    /// `param_unit_not_physical`, `not_in_class`, `empty_class`, `repeated_class_word`,
    /// `wrong_unit`.
    pub code: &'static str,
    /// `points`, `points[i]`, `param`, `param_unit`, `is`, `of` or `unit`.
    pub field: String,
    pub message: String,
}

impl std::fmt::Display for MeasureError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "'{}': {} ({})", self.field, self.message, self.code)
    }
}

impl MeasureValue {
    /// A measure at a parameter's points, refused as [`MeasureValue::check`] refuses it.
    pub fn at(param: &'static str, param_unit: Unit, points: &[(f64, f64)]) -> Result<MeasureValue, MeasureError> {
        let v = MeasureValue::At { param, param_unit, points: points.to_vec() };
        v.check()?;
        Ok(v)
    }

    /// One word of a closed list, refused as [`MeasureValue::check`] refuses it.
    pub fn class(is: &'static str, of: &'static [&'static str]) -> Result<MeasureValue, MeasureError> {
        let v = MeasureValue::Class { is, of };
        v.check()?;
        Ok(v)
    }

    /// What the constructors refuse, for a value however it was made. A class: an empty list, a
    /// word named twice in it, a word not in it. An `At`: an empty parameter name, a parameter
    /// unit that is not one of 1(a)'s physical units (EFFECTUS.md 1(i): `class` is a `Class`
    /// measure's only), no point or more than [`MAX_MEASURE_POINTS`], a point that is not
    /// finite, and parameters that do not strictly increase.
    pub fn check(&self) -> Result<(), MeasureError> {
        match self {
            MeasureValue::Colour(_) => Ok(()),
            MeasureValue::Class { is, of } => {
                if of.is_empty() {
                    return Err(MeasureError { code: "empty_class", field: "of".into(), message: "a class names its closed list, and it is empty".into() });
                }
                if let Some(i) = (1..of.len()).find(|&i| of[..i].contains(&of[i])) {
                    return Err(MeasureError { code: "repeated_class_word", field: "of".into(), message: format!("'{}' is named twice in the closed list (at {i})", of[i]) });
                }
                if !of.contains(is) {
                    return Err(MeasureError { code: "not_in_class", field: "is".into(), message: format!("'{is}' is not one of {}", of.join(", ")) });
                }
                Ok(())
            }
            MeasureValue::At { param, param_unit, points } => {
                if param.is_empty() {
                    return Err(MeasureError { code: "empty_param", field: "param".into(), message: "a measure at a parameter names it (`d` in `thunder_delay(d)`)".into() });
                }
                if !Unit::PHYSICAL.contains(param_unit) {
                    return Err(MeasureError { code: "param_unit_not_physical", field: "param_unit".into(), message: format!("the parameter {param}'s unit is {}, not one of the physical units", param_unit.name()) });
                }
                if points.len() > MAX_MEASURE_POINTS {
                    return Err(MeasureError { code: "too_many_points", field: "points".into(), message: format!("{} points at {param}; at most {MAX_MEASURE_POINTS}", points.len()) });
                }
                if points.is_empty() {
                    return Err(MeasureError { code: "no_points", field: "points".into(), message: format!("a measure at {param} has at least one point") });
                }
                if let Some(i) = points.iter().position(|(x, y)| !x.is_finite() || !y.is_finite()) {
                    return Err(MeasureError { code: "not_finite", field: format!("points[{i}]"), message: format!("the point {:?} is not finite", points[i]) });
                }
                if let Some(i) = (1..points.len()).find(|&i| points[i].0 <= points[i - 1].0) {
                    return Err(MeasureError { code: "params_not_increasing", field: format!("points[{i}]"), message: format!("{param} {} follows {}: the points' parameters strictly increase", points[i].0, points[i - 1].0) });
                }
                Ok(())
            }
        }
    }

    /// The value as an answer prints it, after [`MeasureValue::check`] (a value that bypassed the
    /// constructors is refused, never printed); `unit` is the measure's own (the value's, at each
    /// point of an `At`), as 1(i) allows it: `colour` for a colour, printed `"#rrggbb"` (lower
    /// case); `class` for a class, `{"is": word, "of": [words]}`; one of 1(a)'s physical units for
    /// an `At`, `{"at": param, "points": [{"param": x, "param_unit": u, "value": y, "unit": v},
    /// ...]}`, each point with both units. Any other unit is refused (`wrong_unit`).
    pub fn to_json(&self, unit: Unit) -> Result<specula_core::Json, MeasureError> {
        use specula_core::Json;
        self.check()?;
        let wrong = |want: &str| MeasureError { code: "wrong_unit", field: "unit".into(), message: format!("a {want}, not {}", unit.name()) };
        Ok(match self {
            MeasureValue::Colour([r, g, b]) => {
                if unit != Unit::Colour {
                    return Err(wrong("colour measure's unit is colour"));
                }
                Json::from(format!("#{r:02x}{g:02x}{b:02x}"))
            }
            MeasureValue::Class { is, of } => {
                if unit != Unit::Class {
                    return Err(wrong("class measure's unit is class"));
                }
                Json::obj([("is", Json::from(*is)), ("of", Json::arr(of.iter().map(|w| Json::from(*w))))])
            }
            MeasureValue::At { param, param_unit, points } => {
                if !Unit::PHYSICAL.contains(&unit) {
                    return Err(wrong("measure at a parameter has one of the physical units"));
                }
                Json::obj([
                    ("at", Json::from(*param)),
                    (
                        "points",
                        Json::arr(points.iter().map(|(x, y)| {
                            Json::obj([("param", Json::from(*x)), ("param_unit", Json::from(param_unit.name())), ("value", Json::from(*y)), ("unit", Json::from(unit.name()))])
                        })),
                    ),
                ])
            }
        })
    }
}

/// One of the model's own numbers, named (EFFECTUS.md, "Each number's source", 1(b)): what a
/// composer reads where it once wrote a literal, so that an agent finds the number behind any
/// field of a composed effect by that field's name. A constant always has values; a number nobody
/// has worked out yet is an [`Owed`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Constant {
    /// `<entry>.<part>.<field>`: `fire.flames.rate`, `fire.cooling.flames.k`, `fire.light.brazier`
    /// (the part an emitter, `light`, `cooling.<curve>` or `law`; the field as Scintilla's format
    /// names it), mechanical whatever the Rust item is called.
    pub name: &'static str,
    /// One number, or the ends or keys of a pair or a curve, as the code uses them (a curve's keys
    /// as (place, value) pairs, one after the other).
    pub values: &'static [f64],
    pub unit: Unit,
    /// The law it is multiplied by, in words: "√L", "n", "radius" ("" when none).
    pub times: &'static str,
    pub source: Source,
}

impl Constant {
    /// Its first value (a constant of one number: its value).
    pub const fn one(&self) -> f64 {
        self.values[0]
    }
}

/// A number the model needs and nobody has worked out (EFFECTUS.md 1(b)): it has no value, so no
/// composer and no measure reads it. When the owing item delivers, the row goes and a [`Constant`]
/// of its name takes the item's source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Owed {
    /// The name the constant will take: `fire.law.flame_length_ref`.
    pub name: &'static str,
    pub unit: Unit,
    /// What must be worked out, in words.
    pub what: &'static str,
    /// The item of EFFECTUS.md that owes it (`item L`).
    pub by: &'static str,
    /// The provisional constant it will replace, by that constant's name (`<name>_provisional`,
    /// never the owed row's own name), or `None` when the composer needs no number before it is
    /// worked out.
    pub replaces: Option<&'static str>,
}

/// A boolean's range, as a source: the format's two values.
pub const BOOL_RANGE: Source = Source::Limit("a switch: true or false");
/// A colour's range, as a source: the format's.
pub const COLOUR_RANGE: Source = Source::Limit("sRGB #rrggbb, each channel 0 to 255");

/// A number of `nature` (its sources [`Source::Unsourced`] until given by [`Arg::src`]).
pub(crate) const fn num(nature: Nature, name: &'static str, about: &'static str, unit: Unit, default: f64, min: f64, max: f64) -> Arg {
    Arg { name, about, unit, default: Default::Num(default), min, max, integer: false, nature, means: None, source: Source::Unsourced, range_from: Source::Unsourced, narrowed: None }
}
/// A whole number of `nature`.
pub(crate) const fn count(nature: Nature, name: &'static str, about: &'static str, default: f64, min: f64, max: f64) -> Arg {
    Arg { name, about, unit: Unit::Count, default: Default::Num(default), min, max, integer: true, nature, means: None, source: Source::Unsourced, range_from: Source::Unsourced, narrowed: None }
}
/// A boolean of `nature` (its range is the format's).
pub(crate) const fn flag(nature: Nature, name: &'static str, about: &'static str, default: bool) -> Arg {
    Arg { name, about, unit: Unit::Bool, default: Default::Bool(default), min: 0.0, max: 1.0, integer: false, nature, means: None, source: Source::Unsourced, range_from: BOOL_RANGE, narrowed: None }
}

/// A colour an entry is drawn in, by role (`core`, `flame`, `ember`, `smoke`): the default is
/// sRGB `#rrggbb`, and every place the entry's natural look uses exactly that colour takes the
/// role's colour (docs/design/EFFECTUS.md, "The look is the project's").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Role {
    pub name: &'static str,
    pub default: &'static str,
    /// Where its default comes from (a colour role is a `look` argument; its range is the format's).
    pub source: Source,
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
    /// Its own arguments (the common ones are added by [`args_of`]; a `size` here stands in the
    /// shared one's place: [`own_args`]).
    pub args: &'static [Arg],
    pub roles: &'static [Role],
    pub parts: Parts,
    pub behaviour: Option<Behaviour>,
    /// The model's own numbers, named (EFFECTUS.md 1(b)): `effectus_get`'s constants pages list
    /// them ([`crate::catalogue::constants`]). Empty for an entry whose numbers are not yet named.
    pub constants: &'static [Constant],
    /// The numbers its model needs and nobody has worked out (EFFECTUS.md 1(b)), listed after its
    /// constants and under `full`.
    pub owed: &'static [Owed],
    /// One of the eight effects Scintilla had built in before the table (its name stays an
    /// entry; its look is the table's to change).
    pub builtin: bool,
    /// It flashes by design (lightning, arc): every public path refuses it with
    /// `governor_missing` until the flash governor (stage 1c) exists, and its numbers are still
    /// answered ([`crate::refused_until_governor`]; EFFECTUS.md, "Not shown before the governor,
    /// enforced (L2)"). Read it only through that predicate, so that [`crate::GOVERNOR`] lifts
    /// the refusal everywhere at once. Crate-private, so that no caller can clear it on a copy
    /// of an entry and compose the copy; read from outside by [`Entry::flashes_by_design()`].
    pub(crate) flashes_by_design: bool,
    pub(crate) make: fn(&Ctx) -> Made,
}

impl Entry {
    /// Whether the entry flashes by design (read-only: the field is the crate's own). A refusal
    /// asks [`crate::refused_until_governor`], never this alone.
    pub fn flashes_by_design(&self) -> bool {
        self.flashes_by_design
    }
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

/// The source where docs/design/EFFECTUS.md gives "own" and no reason for an argument (2.1): its
/// words as they were before build item B, so an argument's answer is unchanged by it.
pub const OWN_UNWRITTEN: Source = Source::Own("the engine's own; no reason is written in the code or the design (EFFECTUS.md 2.1)");
/// The same for a constant (2.4: `fire.light.min_range`), in words of its own (rev-fxb/1, finding
/// 11: the constant's section is no noise on every entry's common arguments).
pub const OWN_UNWRITTEN_CONSTANT: Source = Source::Own("the engine's own; no reason is written in the code or the design (EFFECTUS.md 2.4)");

/// Common to every entry: a multiplier on its natural size.
pub const SIZE: Arg = num(Nature::Look, "size", "multiplier on its natural size (a uniform scale, with time as the square root)", Unit::Ratio, 1.0, 0.1, 10.0)
    .src(Source::Own("the knob of Froude scaling (the scaling is the law, the multiplier a choice)"), OWN_UNWRITTEN);
/// Emissive brightness and the light.
pub const INTENSITY: Arg = num(Nature::Look, "intensity", "multiplier on its glow and its light", Unit::Ratio, 1.0, 0.0, 4.0).src(OWN_UNWRITTEN, OWN_UNWRITTEN);
/// Its light (entries with one).
pub const LIGHT: Arg = flag(Nature::Choice, "light", "its light is on", true).src(OWN_UNWRITTEN, BOOL_RANGE);
/// Its sound (entries with one).
pub const SOUND: Arg = flag(Nature::Choice, "sound", "its sound plays", true).src(OWN_UNWRITTEN, BOOL_RANGE);
/// Gain on its sound (entries with one), dB: a playback gain, the recipe keeps its loudness.
pub const VOLUME: Arg = num(Nature::Look, "volume", "gain on its sound", Unit::Decibels, 0.0, -40.0, 6.0).src(OWN_UNWRITTEN, OWN_UNWRITTEN);
/// A loop's length (none: until removed). `look`: how long the effect plays, not a burning time
/// any source gives.
pub const DURATION: Arg = Arg { default: Default::None, ..num(Nature::Look, "duration", "seconds it plays (none: until removed)", Unit::Seconds, 0.0, 0.1, 3600.0) }
    .src(Source::Own("the caller's (until removed)"), OWN_UNWRITTEN);
/// The 2D variant.
pub const PLANE: Arg = flag(Nature::Choice, "plane", "the 2D variant (stage 1: no soft edges, ground discs become lines; motion along Z stays until stage 3)", false).src(OWN_UNWRITTEN, BOOL_RANGE);
/// Varies the pattern between instances.
pub const SEED: Arg = count(Nature::Choice, "seed", "varies the pattern between instances", 0.0, 0.0, 4_294_967_295.0).src(OWN_UNWRITTEN, Source::Limit("a 32-bit word"));

/// An entry's own arguments, without the one that stands in a common argument's place: an entry
/// may declare its own `size` (the shared [`SIZE`] with a narrowing of its own: fire's, while its
/// light is off), which [`args_of`] lists where `size` always stands, never among the entry's own,
/// and which is no number of its behaviour.
pub fn own_args(entry: &Entry) -> impl Iterator<Item = &Arg> {
    entry.args.iter().filter(|a| a.name != SIZE.name)
}

/// Every argument of an entry, in the order the catalogue lists them: its own, its colour roles,
/// then the common ones its parts and kind take (its own `size` in the shared one's place).
pub fn args_of(entry: &Entry) -> Vec<Arg> {
    let mut out: Vec<Arg> = own_args(entry).copied().collect();
    for r in entry.roles {
        out.push(Arg {
            name: r.name,
            about: "colour of this role",
            unit: Unit::Colour,
            default: Default::Colour(r.default),
            min: 0.0,
            max: 1.0,
            integer: false,
            nature: Nature::Look,
            means: None,
            source: r.source,
            range_from: COLOUR_RANGE,
            narrowed: None,
        });
    }
    out.push(entry.args.iter().find(|a| a.name == SIZE.name).copied().unwrap_or(SIZE));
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
