//! Numerus: the number record of the engine's nerve (docs/design/NERVUS.md, "The number
//! record"). Every number a measure gives an agent is a [`Reading`]: a value with its [`Unit`],
//! what it was read from, which [`Instrument`] read it, and its [`Bound`] (`exact`, `within ±e`,
//! or the engine's own `estimate`). The other answer a measure gives is [`NotMeasured`], with
//! why: a measure that cannot state a bound gives no number. A [`Measured`] is one or the other.
//!
//! **A bound comes only from an instrument or from the arithmetic here.** [`Reading`]'s fields
//! are private: the only ways to a reading with a bound are [`Instrument::exact`],
//! [`Instrument::within`] and [`Instrument::decimal`], and the arithmetic ([`Reading::add`],
//! [`Reading::sub`], [`Reading::scale`], [`Reading::mul`], [`Reading::ratio`]), whose bounds are
//! proved below and held by this module's tests against exact truths. An instrument is a private
//! `static` of a module named `nervus` in its crate, listed in that module's `calibrated()` with
//! cases whose true value is known independently; `crates/specula/tests/calibratio.rs` runs every
//! crate's list and scans the workspace so that no instrument is declared anywhere else, under a
//! name used twice, or left out of a list. [`Reading::estimate`] is open to anyone: it claims
//! nothing and says so. A reading made by arithmetic names no instrument (`by` is `None`): its
//! bound is the arithmetic's, proved here.
//!
//! **Bounds are rounded outwards.** Every bound computed here is the sum of worst cases plus the
//! rounding of the arithmetic that made it, rounded up by whole steps of the float
//! ([`f64::next_up`]), so a bound is never smaller than the truth by a rounding.
//!
//! **Deterministic.** Only IEEE basic operations (`+ − × ÷`, square root), comparisons, and Rust's
//! exact decimal formatting and parsing; no fused multiply-add (on this toolchain `f64::mul_add`
//! is not correctly rounded on windows-gnu: docs/design/NERVUS.md), no platform maths, no hashed
//! containers (`crates/specula/tests/calibratio.rs` holds it). The same reading prints the same
//! bytes on every machine, in debug and release.
//!
//! **JSON** ([`Reading::to_json`], [`Readings::to_json`]): a reading is
//! `{"value":0.4123,"within":0.000051,"unit":"m","from":"a mesh","by":"mesh.extent"}`; an exact
//! one has `"exact":true` in place of `within`, an estimate `"estimate":true`, `"by"` is left out
//! when no instrument read it, and a number not measured is `{"not_measured":"why"}`. A value
//! with a bound is printed to at most [`SIGNIFICANT`] significant digits and no finer than a tenth
//! of its bound, and the bound to two significant digits, widened by the value's rounding and
//! rounded up, so what is printed is still true. A list ([`Readings`]) names its units, sources
//! and instruments once (see [`Readings::to_json`]).

use crate::json::Json;
use std::collections::{BTreeMap, BTreeSet};

/// The unit of a reading. The engine computes angles in radians ([`Unit::Rad`]); [`Unit::Deg`] is
/// for what a table or a person states in degrees.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Unit {
    /// A ratio of two quantities of one unit (no unit).
    Ratio,
    /// A number of things (faces, edges, pieces): no unit.
    Count,
    /// Metres.
    M,
    /// Square metres.
    M2,
    /// Cubic metres.
    M3,
    /// Kilograms.
    Kg,
    /// Years.
    Year,
    /// Seconds.
    Second,
    /// Degrees of angle, as stated by a table or a person.
    Deg,
    /// Radians: the engine's own angles.
    Rad,
    /// Pixels of a frame.
    Pixel,
}

impl Unit {
    /// Its name in JSON.
    pub fn name(self) -> &'static str {
        match self {
            Unit::Ratio => "ratio",
            Unit::Count => "count",
            Unit::M => "m",
            Unit::M2 => "m2",
            Unit::M3 => "m3",
            Unit::Kg => "kg",
            Unit::Year => "yr",
            Unit::Second => "s",
            Unit::Deg => "deg",
            Unit::Rad => "rad",
            Unit::Pixel => "px",
        }
    }

    /// The unit of a product, where one is kept: m × m is m², m × m² (either order) m³, and
    /// anything times a ratio or a count is itself (a count by a ratio is a count). `None` for
    /// any other pair.
    pub fn times(self, o: Unit) -> Option<Unit> {
        match (self, o) {
            (Unit::M, Unit::M) => Some(Unit::M2),
            (Unit::M, Unit::M2) | (Unit::M2, Unit::M) => Some(Unit::M3),
            (Unit::Count, Unit::Ratio) | (Unit::Ratio, Unit::Count) => Some(Unit::Count),
            (u, Unit::Ratio | Unit::Count) | (Unit::Ratio | Unit::Count, u) => Some(u),
            _ => None,
        }
    }
}

/// How far a reading may be from the true value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Bound {
    /// The value, the binary number the f64 holds, is the truth. A decimal source the f64 cannot
    /// hold (a table's `0.1`) is not exact: it is read by [`Instrument::decimal`], within half a
    /// step of the float and the print's own rounding.
    Exact,
    /// The true value is within this distance of the value, in the reading's unit (finite, > 0).
    Within(f64),
    /// The engine's own estimate: no bound is claimed. Never a pass against a band.
    Estimate,
}

/// Why a measure gave no number.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotMeasured {
    why: String,
}

impl NotMeasured {
    /// Not measured, and why (said to the agent as it is).
    pub fn new(why: impl Into<String>) -> NotMeasured {
        NotMeasured { why: why.into() }
    }
    /// Why.
    pub fn why(&self) -> &str {
        &self.why
    }
}

/// A number the nerve gives, or why there is none.
pub type Measured = Result<Reading, NotMeasured>;

/// `Err(NotMeasured::new(why))`.
pub fn not_measured(why: impl Into<String>) -> Measured {
    Err(NotMeasured::new(why))
}

/// What reads a number: one measure, with the bound it claims. Declared only as a private
/// `static` of a `nervus` module, with a string literal for its name, and listed with its cases
/// in that module's `calibrated()` ([`Calibrated`]); the workspace's scan holds it
/// (`crates/specula/tests/calibratio.rs`). Not `Clone`: an instrument is its one static.
#[derive(Debug)]
pub struct Instrument {
    name: &'static str,
    unit: Unit,
    reads: &'static str,
    claim: &'static str,
}

/// Half the step of the float at `x` (the larger step, at a power of two): how far the f64
/// nearest a decimal number can be from it.
pub fn half_step(x: f64) -> f64 {
    let a = x.abs();
    (a.next_up() - a) / 2.0
}

impl Instrument {
    /// An instrument named `name` (dotted, unique in the workspace: `mesh.volume`), giving
    /// numbers in `unit`, reading `reads`, whose bound is derived as `claim` says.
    pub const fn new(name: &'static str, unit: Unit, reads: &'static str, claim: &'static str) -> Instrument {
        Instrument { name, unit, reads, claim }
    }
    /// Its name.
    pub fn name(&self) -> &'static str {
        self.name
    }
    /// The unit it gives.
    pub fn unit(&self) -> Unit {
        self.unit
    }
    /// What it reads.
    pub fn reads(&self) -> &'static str {
        self.reads
    }
    /// How its bound is derived.
    pub fn claim(&self) -> &'static str {
        self.claim
    }
    /// An exact reading: `value`, the binary number, is the truth (see [`Bound::Exact`]). Not
    /// measured when the value is not a finite number.
    pub fn exact(&'static self, value: f64, from: impl Into<String>) -> Measured {
        Reading::make(value, Bound::Exact, self.unit, Sources::one(from.into()), Lineage::Read(self))
    }
    /// A reading within `e` of the truth. Not measured when either is not a finite number or
    /// `e` is negative; `e = 0` is [`Bound::Exact`].
    pub fn within(&'static self, value: f64, e: f64, from: impl Into<String>) -> Measured {
        if !e.is_finite() || e < 0.0 {
            return not_measured(format!("{}: the bound {e} is not a distance", self.name));
        }
        let bound = if e == 0.0 { Bound::Exact } else { Bound::Within(e) };
        Reading::make(value, bound, self.unit, Sources::one(from.into()), Lineage::Read(self))
    }
    /// A decimal number as printed (a table's entry): `value` is the f64 nearest the printed
    /// decimal, and `printed_to` how far the printed decimal may be from the truth (the print's
    /// own rounding, half a unit of its last digit; 0 when the decimal is the truth). The bound is
    /// their sum with half the float's step at `value`, rounded up: so `0.1 + 0.2` read this way
    /// holds the decimal `0.3`.
    pub fn decimal(&'static self, value: f64, printed_to: f64, from: impl Into<String>) -> Measured {
        if !printed_to.is_finite() || printed_to < 0.0 {
            return not_measured(format!("{}: the print's rounding {printed_to} is not a distance", self.name));
        }
        let e = if printed_to == 0.0 { half_step(value) } else { up(printed_to + half_step(value), 1) };
        self.within(value, e, from)
    }
}

/// Who read a reading: one instrument, arithmetic on one instrument's readings only (kept so a
/// calibration case may be a difference of two readings), or anything else. Only the first is
/// said as `by`.
#[derive(Clone, Copy, Debug)]
enum Lineage {
    Read(&'static Instrument),
    Combined(&'static Instrument),
    Mixed,
}

impl Lineage {
    fn instrument(self) -> Option<&'static Instrument> {
        match self {
            Lineage::Read(i) | Lineage::Combined(i) => Some(i),
            Lineage::Mixed => None,
        }
    }
    fn of(self) -> Lineage {
        self.instrument().map_or(Lineage::Mixed, Lineage::Combined)
    }
    fn with(self, o: Lineage) -> Lineage {
        match (self.instrument(), o.instrument()) {
            (Some(a), Some(b)) if std::ptr::eq(a, b) => Lineage::Combined(a),
            _ => Lineage::Mixed,
        }
    }
}

impl PartialEq for Lineage {
    fn eq(&self, o: &Lineage) -> bool {
        match (self, o) {
            (Lineage::Read(a), Lineage::Read(b)) | (Lineage::Combined(a), Lineage::Combined(b)) => std::ptr::eq(*a, *b),
            (Lineage::Mixed, Lineage::Mixed) => true,
            _ => false,
        }
    }
}

/// At most this many sources are named in a reading's `from`; past them, a count.
pub const MAX_SOURCES: usize = 4;

/// What a reading was read or combined from: up to [`MAX_SOURCES`] names, each once, in the order
/// first met, and how many more operands' sources were not named (counted with repeats).
#[derive(Clone, Debug, PartialEq)]
struct Sources {
    names: Vec<String>,
    more: usize,
}

impl Sources {
    fn one(name: String) -> Sources {
        Sources { names: vec![name], more: 0 }
    }
    fn join(&self, o: &Sources) -> Sources {
        let mut out = self.clone();
        for n in &o.names {
            if !out.names.contains(n) {
                if out.names.len() < MAX_SOURCES {
                    out.names.push(n.clone());
                } else {
                    out.more += 1;
                }
            }
        }
        out.more += o.more;
        out
    }
    fn text(&self) -> String {
        let mut t = self.names.join(" and ");
        if self.more > 0 {
            t += &format!(" and {} more", self.more);
        }
        t
    }
}

/// A number with its unit, its source, its instrument and its bound. Made only by an
/// [`Instrument`], [`Reading::estimate`] or the arithmetic here.
#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    value: f64,
    bound: Bound,
    unit: Unit,
    from: Sources,
    lineage: Lineage,
}

/// A band a reading is held against ([`Reading::against`]): `lo ≤ x ≤ hi`, in `unit`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Band {
    /// The least value inside.
    pub lo: f64,
    /// The greatest value inside.
    pub hi: f64,
    /// Its unit.
    pub unit: Unit,
}

/// Where a reading stands against a [`Band`].
#[derive(Clone, Debug, PartialEq)]
pub enum Against {
    /// Every value the bound allows is inside.
    Inside,
    /// Every value the bound allows is outside: by how far past the nearest edge (negative
    /// below the band, positive above), with its bound.
    Outside(Reading),
    /// The bound reaches across an edge: it cannot be said.
    Straddles,
    /// It cannot be held against the band (an estimate, another unit, not measured): never a pass.
    Unknown(NotMeasured),
}

/// The unit roundoff of `f64` (2⁻⁵³).
pub const U: f64 = 1.0 / 9_007_199_254_740_992.0;

/// `x` rounded up by `n` whole steps of the float: a bound computed by `n` roundings to nearest
/// (each at most half a step of its result) is still a bound after it.
pub fn up(mut x: f64, n: u32) -> f64 {
    for _ in 0..n {
        x = x.next_up();
    }
    x
}

/// `a + b` and its exact rounding error (Knuth's TwoSum: `a + b = s + err` exactly).
pub fn two_sum(a: f64, b: f64) -> (f64, f64) {
    let s = a + b;
    let bb = s - a;
    let err = (a - (s - bb)) + (b - bb);
    (s, err)
}

/// Veltkamp's split of `a` into two halves of 26 bits, `a = hi + lo` exactly.
fn split(a: f64) -> (f64, f64) {
    let c = 134_217_729.0 * a; // 2^27 + 1
    let hi = c - (c - a);
    (hi, a - hi)
}

/// `a × b` and its exact rounding error (Dekker's TwoProduct from Veltkamp's split, with plain
/// products and sums only, never a fused multiply-add: `a × b = p + err` exactly when nothing
/// overflows or underflows). Tested against products in integers.
pub fn two_prod(a: f64, b: f64) -> (f64, f64) {
    let p = a * b;
    let (ah, al) = split(a);
    let (bh, bl) = split(b);
    let err = ((ah * bh - p) + ah * bl + al * bh) + al * bl;
    (p, err)
}

/// Inside this, [`two_prod`]'s split neither overflows nor loses bits to underflow. A product of
/// 0 is safe only when a factor is 0: one that underflowed to 0 has lost all of itself (review 2
/// of the lane, defect 3: `exact(1e-200).scale(1e-200)` read Exact 0 where the truth is 1e-400).
fn prod_safe(a: f64, b: f64) -> bool {
    let big = 1.0e290;
    let small = 1.0e-280;
    a.abs() < big && b.abs() < big && (a == 0.0 || a.abs() > small) && (b == 0.0 || b.abs() > small) && (a == 0.0 || b == 0.0 || (a * b).abs() > small)
}

/// The sign of the exact sum of `terms` (Shewchuk's growing expansion, with [`two_sum`]): −1, 0
/// or 1; `None` when a term or a partial sum is not finite.
pub fn exact_sign(terms: &[f64]) -> Option<i8> {
    let mut h: Vec<f64> = Vec::with_capacity(terms.len());
    for &b in terms {
        let mut q = b;
        for x in h.iter_mut() {
            let (s, e) = two_sum(q, *x);
            *x = e;
            q = s;
        }
        h.push(q);
    }
    if h.iter().any(|x| !x.is_finite()) {
        return None;
    }
    Some(match h.iter().rev().find(|x| **x != 0.0) {
        None => 0,
        Some(x) if *x > 0.0 => 1,
        Some(_) => -1,
    })
}

/// A double-double number `hi + lo`, for calibration truths computed independently of the
/// instruments (exact for sums and products of a few floats; a quotient or a square root is
/// within 2⁻¹⁰⁰ of itself, which a case adds to its allowance).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dd {
    /// The leading part.
    pub hi: f64,
    /// The rest, under half a step of `hi`.
    pub lo: f64,
}

impl Dd {
    /// `x` exactly.
    pub fn new(x: f64) -> Dd {
        Dd { hi: x, lo: 0.0 }
    }
    fn quick(a: f64, b: f64) -> Dd {
        let s = a + b;
        Dd { hi: s, lo: b - (s - a) }
    }
    /// An integer, exactly when its size is under 2¹⁰⁶.
    pub fn from_i128(x: i128) -> Dd {
        let hi = x as f64;
        let lo = (x - hi as i128) as f64;
        Dd::quick(hi, lo)
    }
    /// The square root (one Newton step from the float's); 0 at or below 0.
    pub fn sqrt(self) -> Dd {
        if self.hi <= 0.0 {
            return Dd::new(0.0);
        }
        let s = self.hi.sqrt();
        let r = self - Dd::new(s) * Dd::new(s);
        Dd::new(s) + r / Dd::new(2.0 * s)
    }
    /// The size.
    pub fn abs(self) -> Dd {
        if self.hi < 0.0 || (self.hi == 0.0 && self.lo < 0.0) {
            -self
        } else {
            self
        }
    }
}

/// The sum.
impl std::ops::Add for Dd {
    type Output = Dd;
    fn add(self, y: Dd) -> Dd {
        let (s, e) = two_sum(self.hi, y.hi);
        let (t, f) = two_sum(self.lo, y.lo);
        let r = Dd::quick(s, e + t);
        Dd::quick(r.hi, r.lo + f)
    }
}

/// The negative.
impl std::ops::Neg for Dd {
    type Output = Dd;
    fn neg(self) -> Dd {
        Dd { hi: -self.hi, lo: -self.lo }
    }
}

/// The difference.
impl std::ops::Sub for Dd {
    type Output = Dd;
    fn sub(self, y: Dd) -> Dd {
        self + -y
    }
}

/// The product.
impl std::ops::Mul for Dd {
    type Output = Dd;
    fn mul(self, y: Dd) -> Dd {
        let (p, e) = two_prod(self.hi, y.hi);
        Dd::quick(p, e + (self.hi * y.lo + self.lo * y.hi))
    }
}

/// The quotient (three steps of long division).
impl std::ops::Div for Dd {
    type Output = Dd;
    fn div(self, y: Dd) -> Dd {
        let q1 = self.hi / y.hi;
        let r = self - y * Dd::new(q1);
        let q2 = r.hi / y.hi;
        let r = r - y * Dd::new(q2);
        let q3 = r.hi / y.hi;
        Dd::quick(q1, q2) + Dd::new(q3)
    }
}

impl Reading {
    fn make(value: f64, bound: Bound, unit: Unit, from: Sources, lineage: Lineage) -> Measured {
        let who = || lineage.instrument().map_or("a reading", |i| i.name);
        if !value.is_finite() {
            return not_measured(format!("{}: the value is not a finite number", who()));
        }
        if let Bound::Within(e) = bound {
            if !e.is_finite() {
                return not_measured(format!("{}: the bound grew past every number", who()));
            }
        }
        // Canonical zero: -0.0 and 0.0 are one number here and print as one.
        let value = if value == 0.0 { 0.0 } else { value };
        Ok(Reading { value, bound, unit, from, lineage })
    }

    /// The engine's own estimate: no bound claimed, labelled so. Not measured when the value is
    /// not a finite number.
    pub fn estimate(value: f64, unit: Unit, from: impl Into<String>) -> Measured {
        Reading::make(value, Bound::Estimate, unit, Sources::one(from.into()), Lineage::Mixed)
    }

    /// The value.
    pub fn value(&self) -> f64 {
        self.value
    }
    /// The bound.
    pub fn bound(&self) -> Bound {
        self.bound
    }
    /// The largest distance from the truth the bound allows: 0 when exact, `None` for an estimate.
    pub fn error(&self) -> Option<f64> {
        match self.bound {
            Bound::Exact => Some(0.0),
            Bound::Within(e) => Some(e),
            Bound::Estimate => None,
        }
    }
    /// The unit.
    pub fn unit(&self) -> Unit {
        self.unit
    }
    /// What it was read or combined from (at most [`MAX_SOURCES`] named, then a count).
    pub fn from(&self) -> String {
        self.from.text()
    }
    /// The instrument that read it: `None` for arithmetic's results and estimates.
    pub fn by(&self) -> Option<&'static str> {
        match self.lineage {
            Lineage::Read(i) => Some(i.name),
            _ => None,
        }
    }

    /// Whether the bound allows `truth`, with `allowance` more for what the input itself is off
    /// from the truth (a faceted sphere's volume from the sphere's): `|value − truth| ≤ e +
    /// allowance`, decided exactly. An estimate never holds. `truth` is the binary number: a
    /// decimal truth the f64 cannot hold has [`half_step`] of it in the allowance.
    pub fn holds(&self, truth: f64, allowance: f64) -> bool {
        self.holds_dd(Dd::new(truth), allowance)
    }

    /// [`Reading::holds`] with a truth of two parts (a [`Dd`]).
    pub fn holds_dd(&self, truth: Dd, allowance: f64) -> bool {
        let Some(e) = self.error() else { return false };
        if !truth.hi.is_finite() || !truth.lo.is_finite() || !allowance.is_finite() || allowance < 0.0 {
            return false;
        }
        let over = exact_sign(&[self.value, -truth.hi, -truth.lo, -e, -allowance]);
        let under = exact_sign(&[self.value, -truth.hi, -truth.lo, e, allowance]);
        matches!(over, Some(-1 | 0)) && matches!(under, Some(0 | 1))
    }

    fn sum(&self, o: &Reading, negate: bool) -> Measured {
        let (verb, ov) = if negate { ("a difference", -o.value) } else { ("a sum", o.value) };
        if self.unit != o.unit {
            return not_measured(format!("{verb} of {} and {}: the units differ", self.unit.name(), o.unit.name()));
        }
        let (s, err) = two_sum(self.value, ov);
        let bound = match (self.error(), o.error()) {
            (Some(a), Some(b)) if a == 0.0 && b == 0.0 && err == 0.0 => Bound::Exact,
            (Some(a), Some(b)) => Bound::Within(up(a + b + err.abs(), 2)),
            _ => Bound::Estimate,
        };
        let lineage = if bound == Bound::Estimate { Lineage::Mixed } else { self.lineage.with(o.lineage) };
        Reading::make(s, bound, self.unit, self.from.join(&o.from), lineage)
    }

    /// The sum. Its bound is the sum of the two bounds and the sum's own rounding (found exactly,
    /// by TwoSum): exact when both are and the sum is. Not measured when the units differ.
    pub fn add(&self, o: &Reading) -> Measured {
        self.sum(o, false)
    }

    /// The difference, as [`Reading::add`] of its negative (negation is exact).
    pub fn sub(&self, o: &Reading) -> Measured {
        self.sum(o, true)
    }

    /// The reading times an exact number `k` (a constant, not a measured number). The bound is
    /// `|k| e` and the product's rounding (found exactly, by TwoProduct). The unit is kept.
    pub fn scale(&self, k: f64) -> Measured {
        if !k.is_finite() {
            return not_measured("scaled by a number that is not finite");
        }
        if !prod_safe(self.value, k) {
            return not_measured("scaled past the range where the rounding can be bounded");
        }
        let (p, err) = two_prod(self.value, k);
        let bound = match self.error() {
            Some(e) if e == 0.0 && err == 0.0 => Bound::Exact,
            Some(e) => Bound::Within(up(up(e * k.abs(), 1) + err.abs(), 1)),
            None => Bound::Estimate,
        };
        let lineage = if bound == Bound::Estimate { Lineage::Mixed } else { self.lineage.of() };
        Reading::make(p, bound, self.unit, self.from.clone(), lineage)
    }

    /// The product of two readings, in the unit [`Unit::times`] gives (m × m is m², m × m² is
    /// m³, anything by a ratio or a count is itself); not measured for any other pair. With
    /// `|a − A| ≤ ea` and `|b − B| ≤ eb`, `|AB − ab| ≤ |a| eb + |b| ea + ea eb`, and the
    /// product's rounding (found exactly, by TwoProduct).
    pub fn mul(&self, o: &Reading) -> Measured {
        let Some(unit) = self.unit.times(o.unit) else {
            return not_measured(format!("a product of {} and {}: no unit is kept for it", self.unit.name(), o.unit.name()));
        };
        if !prod_safe(self.value, o.value) {
            return not_measured("a product past the range where the rounding can be bounded");
        }
        let (p, err) = two_prod(self.value, o.value);
        let bound = match (self.error(), o.error()) {
            (Some(ea), Some(eb)) if ea == 0.0 && eb == 0.0 && err == 0.0 => Bound::Exact,
            (Some(ea), Some(eb)) => {
                let spread = up(up(self.value.abs() * eb, 1) + up(o.value.abs() * ea, 1) + up(ea * eb, 1), 2);
                Bound::Within(up(spread + err.abs(), 1))
            }
            _ => Bound::Estimate,
        };
        let lineage = if bound == Bound::Estimate { Lineage::Mixed } else { self.lineage.with(o.lineage) };
        Reading::make(p, bound, unit, self.from.join(&o.from), lineage)
    }

    /// The ratio of two readings of one unit (a share, a proportion, a number of spreads): a
    /// [`Unit::Ratio`]. With `|a − A| ≤ ea` and `|b − B| ≤ eb`, `|A/B − a/b| = |(A−a) b − a (B−b)|
    /// / |B b| ≤ (ea + |a/b| eb) / (|b| − eb)`, and the quotient's rounding. Not measured when the
    /// divisor's bound reaches zero (a share of nothing is not a number), or the units differ.
    pub fn ratio(&self, o: &Reading) -> Measured {
        if self.unit != o.unit {
            return not_measured(format!("a ratio of {} to {}: only a ratio of one unit is kept", self.unit.name(), o.unit.name()));
        }
        let from = self.from.join(&o.from);
        let (Some(ea), Some(eb)) = (self.error(), o.error()) else {
            if o.value == 0.0 {
                return not_measured("a share of nothing: the divisor is zero");
            }
            return Reading::make(self.value / o.value, Bound::Estimate, Unit::Ratio, from, Lineage::Mixed);
        };
        let b = o.value.abs();
        if b <= eb || o.value == 0.0 {
            return not_measured(format!("a share of nothing: the divisor {} reaches zero within its bound {eb}", o.value));
        }
        let r = self.value / o.value;
        if !r.is_finite() {
            return not_measured("the ratio is past every number");
        }
        let exact = ea == 0.0 && eb == 0.0 && prod_safe(r, o.value) && two_prod(r, o.value) == (self.value, 0.0);
        let bound = if exact {
            Bound::Exact
        } else {
            // Numerator and denominator rounded up (each by its own roundings), the quotient up.
            let num = up(ea + up(r.abs() * eb, 1), 1);
            let den = (b - eb).next_down();
            Bound::Within(up(up(num / den, 1) + up(r.abs() * U, 1), 1))
        };
        Reading::make(r, bound, Unit::Ratio, from, self.lineage.with(o.lineage))
    }

    /// Where the reading stands against `band`, its bound counted (see [`Against`]).
    pub fn against(&self, band: Band) -> Against {
        if self.unit != band.unit {
            return Against::Unknown(NotMeasured::new(format!("held in {} against a band in {}", self.unit.name(), band.unit.name())));
        }
        let Some(e) = self.error() else {
            return Against::Unknown(NotMeasured::new("an estimate has no bound to hold against a band"));
        };
        if band.lo.is_nan() || band.hi.is_nan() || band.lo > band.hi {
            return Against::Unknown(NotMeasured::new("the band is empty"));
        }
        let (low, high) = if e == 0.0 { (self.value, self.value) } else { ((self.value - e).next_down(), (self.value + e).next_up()) };
        if low >= band.lo && high <= band.hi {
            return Against::Inside;
        }
        let edge = if high < band.lo {
            band.lo
        } else if low > band.hi {
            band.hi
        } else {
            return Against::Straddles;
        };
        let edge = Reading { value: edge, bound: Bound::Exact, unit: band.unit, from: Sources::one("the band".into()), lineage: Lineage::Mixed };
        match self.sub(&edge) {
            Ok(by) => Against::Outside(Reading { from: self.from.clone(), ..by }),
            Err(why) => Against::Unknown(why),
        }
    }

    /// The reading as JSON, every field said (`by` only where an instrument read it).
    pub fn to_json(&self) -> Json {
        write_item(&Ok(self.clone()), None)
    }
}

// ── printing ─────────────────────────────────────────────────────────────────────────────

/// Up to this many significant digits of a value with a bound are printed.
pub const SIGNIFICANT: i64 = 7;

#[cfg(test)]
thread_local! {
    /// Decimal formatting and parsing calls made by this thread's printing (tests count them).
    static FORMATS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Counts one decimal formatting or parsing call (in tests).
fn counted() {
    #[cfg(test)]
    FORMATS.with(|c| c.set(c.get() + 1));
}

/// About `floor(log10 |x|)` for a finite `x ≠ 0`, from the float's exponent (off by one at
/// most for normal numbers: it chooses how many digits are printed, never what is true).
fn exp10(x: f64) -> i64 {
    let e2 = ((x.abs().to_bits() >> 52) & 0x7ff) as i64 - 1023;
    (e2 * 30_103).div_euclid(100_000)
}

/// `x` rounded up to two significant digits, read back: the least such decimal at or over `x`
/// (`x` itself when that cannot be printed).
fn up2(x: f64) -> f64 {
    if x == 0.0 {
        return 0.0;
    }
    counted();
    let text = format!("{x:.1e}");
    counted();
    let Ok(b) = text.parse::<f64>() else { return x };
    if b >= x && b.is_finite() {
        return b;
    }
    // One unit more in the second digit: "4.3e-5" → "4.4e-5", "9.9e-5" → "1.0e-4".
    let (mant, exp) = text.split_once('e').unwrap_or((&text, "0"));
    let digits: i64 = mant.replace('.', "").parse().unwrap_or(0) + 1;
    let exp: i64 = exp.parse().unwrap_or(0);
    let (digits, exp) = if digits >= 100 { (digits / 10, exp + 1) } else { (digits, exp) };
    counted();
    let next = format!("{}.{}e{exp}", digits / 10, digits % 10);
    counted();
    match next.parse::<f64>() {
        Ok(b) if b >= x && b.is_finite() => b,
        _ => x,
    }
}

/// The value and bound as printed: the value to at most [`SIGNIFICANT`] significant digits and
/// no finer than about a tenth of the bound; the bound widened by how far the printed value is
/// from the value (found exactly) and rounded up to two significant digits.
fn printed(value: f64, e: f64) -> (Json, Json) {
    let shown = if value == 0.0 {
        0.0
    } else {
        // Decimals d with 10^-d about a tenth of e; significant digits n to reach them.
        let d = 1 - exp10(e);
        let n = (exp10(value) + 1 + d).min(SIGNIFICANT);
        if n >= 1 {
            counted();
            let text = format!("{:.*e}", (n - 1) as usize, value);
            counted();
            text.parse::<f64>().unwrap_or(value)
        } else {
            0.0
        }
    };
    let shown = if shown == 0.0 { 0.0 } else { shown };
    // How far the printed value is from the value, and the bound widened by it, each rounded up
    // only where it rounded (TwoSum says).
    let (d, err) = two_sum(shown, -value);
    let moved = if err == 0.0 { d.abs() } else { up(d.abs() + err.abs(), 1) };
    let wide = if moved == 0.0 {
        e
    } else {
        let (s, r) = two_sum(moved, e);
        if r == 0.0 {
            s
        } else {
            up(s, 1)
        }
    };
    if !wide.is_finite() {
        // Past every number: the value as it is, with its own bound.
        return (Json::Num(value), Json::Num(e));
    }
    (Json::Num(shown), Json::Num(up2(wide)))
}

/// An estimate's value: six significant digits (it claims nothing finer).
fn estimate_shown(value: f64) -> Json {
    counted();
    let text = format!("{value:.5e}");
    counted();
    let v = text.parse().unwrap_or(value);
    Json::Num(if v == 0.0 { 0.0 } else { v })
}

/// What a list says once, for its items to refer to ([`Readings::to_json`]).
struct Shared<'a> {
    unit: Option<Unit>,
    from: &'a BTreeMap<String, usize>,
    /// Every reading's instrument when they all have one and the same; else each says its index.
    by_all: Option<&'static str>,
    by: &'a BTreeMap<&'static str, usize>,
}

fn write_item(m: &Measured, shared: Option<&Shared>) -> Json {
    let r = match m {
        Ok(r) => r,
        Err(why) => return Json::obj([("not_measured", Json::from(why.why()))]),
    };
    let mut pairs: Vec<(&str, Json)> = Vec::with_capacity(5);
    match r.bound {
        Bound::Exact => {
            pairs.push(("value", Json::Num(r.value)));
            pairs.push(("exact", Json::Bool(true)));
        }
        Bound::Within(e) => {
            let (v, b) = printed(r.value, e);
            pairs.push(("value", v));
            pairs.push(("within", b));
        }
        Bound::Estimate => {
            pairs.push(("value", estimate_shown(r.value)));
            pairs.push(("estimate", Json::Bool(true)));
        }
    }
    let by = r.by();
    match shared {
        None => {
            pairs.push(("unit", Json::from(r.unit.name())));
            pairs.push(("from", Json::from(r.from.text())));
            if let Some(b) = by {
                pairs.push(("by", Json::from(b)));
            }
        }
        Some(s) => {
            if s.unit != Some(r.unit) {
                pairs.push(("unit", Json::from(r.unit.name())));
            }
            let k = s.from.get(&r.from.text()).copied().unwrap_or(0);
            if k != 0 {
                pairs.push(("from", Json::Num(k as f64)));
            }
            if s.by_all.is_none() {
                if let Some(k) = by.and_then(|b| s.by.get(b)) {
                    pairs.push(("by", Json::Num(*k as f64)));
                }
            }
        }
    }
    Json::obj(pairs)
}

/// A name a list already holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DuplicateName(pub String);

/// A named list of readings: what a measure of several numbers answers. Names are unique.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Readings {
    items: Vec<(String, Measured)>,
    names: BTreeSet<String>,
}

/// The keys of `counts` (count, first met) ordered commonest first, the first met on a tie.
fn ranked<K: Clone + Ord>(counts: &BTreeMap<K, (usize, usize)>) -> Vec<K> {
    let mut all: Vec<(&K, &(usize, usize))> = counts.iter().collect();
    all.sort_by(|a, b| b.1 .0.cmp(&a.1 .0).then(a.1 .1.cmp(&b.1 .1)));
    all.into_iter().map(|(k, _)| k.clone()).collect()
}

impl Readings {
    /// An empty list.
    pub fn new() -> Readings {
        Readings::default()
    }
    /// Adds a reading (or why there is none) under `name`; refused when the name is taken.
    pub fn push(&mut self, name: impl Into<String>, m: Measured) -> Result<(), DuplicateName> {
        let name = name.into();
        if !self.names.insert(name.clone()) {
            return Err(DuplicateName(name));
        }
        self.items.push((name, m));
        Ok(())
    }
    /// The reading named `name`.
    pub fn get(&self, name: &str) -> Option<&Measured> {
        self.items.iter().find(|(n, _)| n == name).map(|(_, m)| m)
    }
    /// The readings in order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &Measured)> {
        self.items.iter().map(|(n, m)| (n.as_str(), m))
    }
    /// How many.
    pub fn len(&self) -> usize {
        self.items.len()
    }
    /// Whether there are none.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// `{"unit":U,"from":F,"by":B,"read":{name:item,...}}`, in one pass over the readings and one
    /// over their counts. `unit` is the commonest unit; an item in another says its own. `from`
    /// is the one source every reading shares, or a table of sources, commonest first, which an
    /// item refers to by index (`"from":2`; the first is said by nothing). `by` is the one
    /// instrument every reading was read by, or a table of instruments which an item refers to by
    /// index: an item with no `by` was read by no instrument (arithmetic). Each is left out when
    /// no reading has one.
    pub fn to_json(&self) -> Json {
        let (mut units, mut froms, mut bys) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
        let mut unread_by = false;
        for (i, (_, m)) in self.items.iter().enumerate() {
            let Ok(r) = m else { continue };
            units.entry(r.unit).or_insert((0, i)).0 += 1;
            froms.entry(r.from.text()).or_insert((0, i)).0 += 1;
            match r.by() {
                Some(b) => bys.entry(b).or_insert((0, i)).0 += 1,
                None => unread_by = true,
            }
        }
        let unit = ranked(&units).first().copied();
        let from_order = ranked(&froms);
        let from: BTreeMap<String, usize> = from_order.iter().enumerate().map(|(k, f)| (f.clone(), k)).collect();
        let by_order = ranked(&bys);
        let by_all = if by_order.len() == 1 && !unread_by { Some(by_order[0]) } else { None };
        let by: BTreeMap<&'static str, usize> = by_order.iter().enumerate().map(|(k, b)| (*b, k)).collect();
        let mut out: Vec<(&str, Json)> = Vec::with_capacity(4);
        if let Some(u) = unit {
            out.push(("unit", Json::from(u.name())));
        }
        match from_order.len() {
            0 => {}
            1 => out.push(("from", Json::from(from_order[0].as_str()))),
            _ => out.push(("from", Json::Arr(from_order.iter().map(|f| Json::from(f.as_str())).collect()))),
        }
        match (by_all, by_order.len()) {
            (Some(b), _) => out.push(("by", Json::from(b))),
            (None, 0) => {}
            (None, _) => out.push(("by", Json::Arr(by_order.iter().map(|b| Json::from(*b)).collect()))),
        }
        let shared = Shared { unit, from: &from, by_all, by: &by };
        let items = self.items.iter().map(|(n, m)| (n.clone(), write_item(m, Some(&shared))));
        out.push(("read", Json::obj(items)));
        Json::obj(out)
    }
}

// ── calibration ──────────────────────────────────────────────────────────────────────────

/// A case stresses its instrument's bound when its allowance is at most this share of the
/// bound...
pub const STRESS_ALLOWANCE: f64 = 0.1;
/// ...and its error at least this share of it. Every bounded instrument has such a case, or its
/// bound is never exercised: a bound set to zero, or a thousandth of itself, would pass.
pub const STRESS_USED: f64 = 1.0e-3;

/// One calibration case: a reading of a listed instrument on an input whose true value is
/// known independently (in closed form, in integers, or in double-double).
#[derive(Clone, Debug)]
pub struct Case {
    /// What the input is (`sphere r=0.5 detail 32`).
    pub name: String,
    /// What the instrument read.
    pub reading: Measured,
    /// The true value (its leading part)...
    pub truth: f64,
    /// ...and the rest of it, where a truth needs more than one float (0 otherwise).
    pub truth_low: f64,
    /// How far the input itself may be from the truth, derived for this case (0 when the input
    /// is the true solid exactly): a faceted sphere's volume is under the sphere's by at most
    /// the shell between its radius and its radius less its chord error.
    pub allowance: f64,
    /// The largest bound the instrument may claim here: a bound looser than this fails, so a
    /// loose constant cannot pass by being loose.
    pub tight: f64,
    /// How the truth and the allowance were derived.
    pub why: String,
}

/// What a case came to.
#[derive(Clone, Debug, PartialEq)]
pub struct Checked {
    /// `|value − truth|` (to a float's rounding).
    pub error: f64,
    /// The bound claimed.
    pub bound: f64,
    /// The case's allowance.
    pub allowance: f64,
}

impl Checked {
    /// How much of what was allowed the error used (`error / (bound + allowance)`; 0 when both
    /// are 0 and the error is too).
    pub fn used(&self) -> f64 {
        let room = self.bound + self.allowance;
        if room > 0.0 {
            self.error / room
        } else if self.error == 0.0 {
            0.0
        } else {
            f64::INFINITY
        }
    }
    /// Whether the case stresses the bound ([`STRESS_ALLOWANCE`], [`STRESS_USED`]).
    pub fn stresses(&self) -> bool {
        self.bound > 0.0 && self.allowance <= STRESS_ALLOWANCE * self.bound && self.error >= STRESS_USED * self.bound
    }
}

impl Case {
    /// Holds the case against `instrument`: the reading must be one, by it (or arithmetic on its
    /// readings alone), with a bound (no estimate), no looser than `tight`, that allows the
    /// truth with the case's allowance (decided exactly). `Err` says which failed and the numbers.
    pub fn check(&self, instrument: &Instrument) -> Result<Checked, String> {
        let r = match &self.reading {
            Ok(r) => r,
            Err(why) => return Err(format!("{} on {}: not measured ({})", instrument.name, self.name, why.why())),
        };
        if !r.lineage.instrument().is_some_and(|i| std::ptr::eq(i, instrument)) {
            let who = r.lineage.instrument().map_or("no instrument", |i| i.name);
            return Err(format!("{} on {}: read by {who}, not by the instrument", instrument.name, self.name));
        }
        if r.unit != instrument.unit {
            return Err(format!("{} on {}: in {} where it reads {}", instrument.name, self.name, r.unit.name(), instrument.unit.name()));
        }
        let Some(e) = r.error() else {
            return Err(format!("{} on {}: an estimate is not calibrated", instrument.name, self.name));
        };
        if self.tight.is_nan() || e > self.tight {
            return Err(format!("{} on {}: claims ±{e:e}, looser than the case allows (±{:e})", instrument.name, self.name, self.tight));
        }
        let (d, err) = two_sum(r.value, -self.truth);
        let checked = Checked { error: (d + (err - self.truth_low)).abs(), bound: e, allowance: self.allowance };
        if !r.holds_dd(Dd { hi: self.truth, lo: self.truth_low }, self.allowance) {
            return Err(format!(
                "{} on {}: read {} ±{e:e} where the truth is {} (+{:e}) with an allowance of {:e} (off by {:e}; {})",
                instrument.name, self.name, r.value, self.truth, self.truth_low, self.allowance, checked.error, self.why
            ));
        }
        Ok(checked)
    }
}

/// An instrument with its calibration cases: one entry of a `nervus` module's `calibrated()`.
/// The instrument is kept private: a list hands out its name, unit and claim and runs its cases,
/// never the instrument itself (which would let anyone mint its readings).
pub struct Calibrated {
    instrument: &'static Instrument,
    cases: fn() -> Vec<Case>,
    /// For an instrument exact on every input: the cases (by index) and what a naive computation
    /// of each gives.
    naive: Option<Naive>,
}

/// For an instrument exact on every input: the cases (by index) and what a naive computation of
/// each gives.
pub type Naive = fn() -> Vec<(usize, f64)>;

/// What a list's entry came to ([`Calibrated::run`]).
#[derive(Clone, Debug)]
pub struct Run {
    /// The instrument's name.
    pub name: &'static str,
    /// Each case that held, with its numbers.
    pub held: Vec<(String, Checked)>,
    /// How many cases there were.
    pub cases: usize,
    /// Every failure, each naming the instrument.
    pub failures: Vec<String>,
    /// The case that stresses the bound most (error over bound highest), with its error over
    /// bound and allowance over bound.
    pub stress: Option<(String, f64, f64)>,
}

impl Run {
    /// One line: the name, the cases, the case that stresses the bound most with its error and
    /// allowance over the bound, and the most of bound and allowance any case used.
    pub fn summary(&self) -> String {
        let worst = self.held.iter().map(|(_, c)| c.used()).fold(0.0f64, f64::max);
        let stress = match &self.stress {
            Some((case, used, allowed)) => format!("{case} | {used:.3e} | {allowed:.3e}"),
            None => "none | - | -".to_owned(),
        };
        format!("{} | {} | {stress} | {worst:.3e} | {} failed", self.name, self.cases, self.failures.len())
    }
}

impl Calibrated {
    /// An instrument whose bound is exercised by its cases: one of them must stress it.
    pub const fn new(instrument: &'static Instrument, cases: fn() -> Vec<Case>) -> Calibrated {
        Calibrated { instrument, cases, naive: None }
    }
    /// An instrument exact on every input: every case must read exact, and for at least one of
    /// the cases `naive` names, a naive computation must be wrong where the instrument is right.
    pub const fn exact_everywhere(instrument: &'static Instrument, cases: fn() -> Vec<Case>, naive: Naive) -> Calibrated {
        Calibrated { instrument, cases, naive: Some(naive) }
    }
    /// The instrument's name.
    pub fn name(&self) -> &'static str {
        self.instrument.name
    }
    /// Its unit.
    pub fn unit(&self) -> Unit {
        self.instrument.unit
    }
    /// What it reads.
    pub fn reads(&self) -> &'static str {
        self.instrument.reads
    }
    /// Its claim.
    pub fn claim(&self) -> &'static str {
        self.instrument.claim
    }
    /// Whether it is declared exact on every input.
    pub fn exact_on_every_input(&self) -> bool {
        self.naive.is_some()
    }
    /// Its cases, built now.
    pub fn cases(&self) -> Vec<Case> {
        (self.cases)()
    }
    /// Holds one case against the instrument ([`Case::check`]).
    pub fn check(&self, case: &Case) -> Result<Checked, String> {
        case.check(self.instrument)
    }
    /// Runs every case: each must hold; there must be one; a bounded instrument must have a case
    /// that stresses its bound ([`Checked::stresses`]); an exact one must read exact everywhere
    /// and be right, with no allowance, where a naive computation is wrong.
    pub fn run(&self) -> Run {
        let name = self.instrument.name;
        let cases = self.cases();
        let mut run = Run { name, held: Vec::new(), cases: cases.len(), failures: Vec::new(), stress: None };
        if cases.is_empty() {
            run.failures.push(format!("{name}: no calibration case"));
            return run;
        }
        for case in &cases {
            match case.check(self.instrument) {
                Ok(c) => run.held.push((case.name.clone(), c)),
                Err(why) => run.failures.push(why),
            }
        }
        match self.naive {
            None => {
                for (case, c) in &run.held {
                    if c.stresses() && run.stress.as_ref().is_none_or(|(_, u, _)| c.error / c.bound > *u) {
                        run.stress = Some((case.clone(), c.error / c.bound, c.allowance / c.bound));
                    }
                }
                if run.stress.is_none() {
                    run.failures.push(format!(
                        "{name}: no case stresses its bound (allowance at most {STRESS_ALLOWANCE} of the bound and error at least {STRESS_USED} of it): the bound is never exercised"
                    ));
                }
            }
            Some(naive) => {
                for (case, c) in &run.held {
                    if c.bound != 0.0 {
                        run.failures.push(format!("{name} on {case}: declared exact on every input, read ±{:e}", c.bound));
                    }
                }
                // A case that shows the naive computation wrong allows nothing for its input, holds
                // (so, read exactly with no allowance, the reading is the truth), and the naive
                // value differs from the reading (review 2 of the lane, defect 4: a reading of 2
                // against a truth of 1 passed with an allowance of 1e300).
                let mut wrong = false;
                for (i, v) in naive() {
                    let Some(c) = cases.get(i) else {
                        run.failures.push(format!("{name}: a naive value names case {i}, and there is none"));
                        continue;
                    };
                    if c.allowance != 0.0 {
                        run.failures.push(format!("{name} on {}: shows a naive computation wrong with an allowance of {:e} (it must allow nothing)", c.name, c.allowance));
                        continue;
                    }
                    if let (Ok(r), Ok(_)) = (&c.reading, c.check(self.instrument)) {
                        wrong |= v != r.value;
                    }
                }
                if !wrong {
                    run.failures.push(format!("{name}: declared exact on every input, and no case shows a naive computation wrong where it is right"));
                }
            }
        }
        run
    }
}

#[cfg(test)]
mod tests;
