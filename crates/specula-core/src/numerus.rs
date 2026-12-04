//! Numerus: the number record of the engine's nerve (docs/design/NERVUS.md, "The number
//! record"). Every number a measure gives an agent is a [`Reading`]: a value with its [`Unit`],
//! what it was read from, which [`Instrument`] read it, and its [`Bound`] (`exact`, `within ±e`,
//! or the engine's own `estimate`). The other answer a measure gives is [`NotMeasured`], with
//! why: a measure that cannot state a bound gives no number. A [`Measured`] is one or the other.
//!
//! **A bound comes only from an instrument.** [`Reading`]'s fields are private: the only ways to
//! a reading with a bound are [`Instrument::exact`] and [`Instrument::within`], and the
//! arithmetic here ([`Reading::add`], [`Reading::sub`], [`Reading::scale`], [`Reading::ratio`]),
//! whose bounds are proved below and held by this module's tests. An instrument is a `static`
//! listed in the calibration registry (`specula_model::nervus::REGISTRY`) with cases whose true
//! value is known in closed form; a test fails when a claimed bound does not hold on a case, when
//! a listed instrument has no case, and when an instrument is declared anywhere in the workspace
//! but not listed. [`Reading::estimate`] is open to anyone: it claims nothing and says so.
//!
//! **Bounds are rounded outwards.** Every bound computed here is the sum of worst cases plus the
//! rounding of the arithmetic that made it, rounded up by whole steps of the float
//! ([`f64::next_up`]), so a bound is never smaller than the truth by a rounding.
//!
//! **Deterministic.** Only IEEE basic operations, comparisons and Rust's exact decimal
//! formatting, so the same reading prints the same bytes on every machine, in debug and release.
//!
//! **JSON** ([`Reading::to_json`], [`Readings::to_json`]): a reading is
//! `{"value":0.4123,"within":0.00006,"unit":"m","from":"mesh","by":"mesh.extent"}`; an exact one
//! has `"exact":true` in place of `within`, an estimate `"estimate":true`, and a number not
//! measured is `{"not_measured":"why"}`. A value with a bound is printed to the decimals its
//! bound makes meaningful (a tenth of the bound or finer), and the bound printed is widened by
//! that rounding and rounded up, so what is printed is still true. A list ([`Readings`]) says its
//! commonest unit, source and instrument once, and each item only where it differs.

use crate::json::Json;

/// The unit of a reading.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Unit {
    /// A ratio of two quantities of one unit (no unit).
    Ratio,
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
    /// Degrees of angle.
    Deg,
}

impl Unit {
    /// Its name in JSON.
    pub fn name(self) -> &'static str {
        match self {
            Unit::Ratio => "ratio",
            Unit::M => "m",
            Unit::M2 => "m2",
            Unit::M3 => "m3",
            Unit::Kg => "kg",
            Unit::Year => "yr",
            Unit::Deg => "deg",
        }
    }
}

/// How far a reading may be from the true value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Bound {
    /// The value is the source's own number (a table's entry), or arithmetic proved exact.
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

/// What reads a number: one measure, with the bound it claims. Declared as a `static` beside its
/// measure, and listed with its calibration cases in the registry (the module's documentation).
#[derive(Debug)]
pub struct Instrument {
    name: &'static str,
    unit: Unit,
    reads: &'static str,
    claim: &'static str,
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
    /// An exact reading. Not measured when the value is not a finite number.
    pub fn exact(&'static self, value: f64, from: impl Into<String>) -> Measured {
        Reading::make(value, Bound::Exact, self.unit, from.into(), Some(self.name))
    }
    /// A reading within `e` of the truth. Not measured when either is not a finite number or
    /// `e` is negative; `e = 0` is [`Bound::Exact`].
    pub fn within(&'static self, value: f64, e: f64, from: impl Into<String>) -> Measured {
        if !e.is_finite() || e < 0.0 {
            return not_measured(format!("{}: the bound {e} is not a distance", self.name));
        }
        let bound = if e == 0.0 { Bound::Exact } else { Bound::Within(e) };
        Reading::make(value, bound, self.unit, from.into(), Some(self.name))
    }
}

/// A number with its unit, its source, its instrument and its bound. Made only by an
/// [`Instrument`], [`Reading::estimate`] or the arithmetic here.
#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    value: f64,
    bound: Bound,
    unit: Unit,
    from: String,
    by: Option<&'static str>,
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

/// `a × b` and its exact rounding error (Dekker's TwoProduct, without a fused multiply-add:
/// `a × b = p + err` exactly when nothing overflows or underflows).
pub fn two_prod(a: f64, b: f64) -> (f64, f64) {
    let p = a * b;
    let (ah, al) = split(a);
    let (bh, bl) = split(b);
    let err = ((ah * bh - p) + ah * bl + al * bh) + al * bl;
    (p, err)
}

/// Inside this, [`two_prod`]'s split neither overflows nor loses bits to underflow.
fn prod_safe(a: f64, b: f64) -> bool {
    let big = 1.0e290;
    let small = 1.0e-280;
    a.abs() < big && b.abs() < big && (a == 0.0 || a.abs() > small) && (b == 0.0 || b.abs() > small) && (a * b == 0.0 || (a * b).abs() > small)
}

impl Reading {
    fn make(value: f64, bound: Bound, unit: Unit, from: String, by: Option<&'static str>) -> Measured {
        if !value.is_finite() {
            return not_measured(format!("{}: the value is not a finite number", by.unwrap_or("a reading")));
        }
        if let Bound::Within(e) = bound {
            if !e.is_finite() {
                return not_measured(format!("{}: the bound grew past every number", by.unwrap_or("a reading")));
            }
        }
        // Canonical zero: -0.0 and 0.0 are one number here and print as one.
        let value = if value == 0.0 { 0.0 } else { value };
        Ok(Reading { value, bound, unit, from, by })
    }

    /// The engine's own estimate: no bound claimed, labelled so. Not measured when the value is
    /// not a finite number.
    pub fn estimate(value: f64, unit: Unit, from: impl Into<String>) -> Measured {
        Reading::make(value, Bound::Estimate, unit, from.into(), None)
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
    /// What it was read from.
    pub fn from(&self) -> &str {
        &self.from
    }
    /// The instrument that read it (`None`: arithmetic on readings of different instruments, or
    /// an estimate).
    pub fn by(&self) -> Option<&'static str> {
        self.by
    }

    /// Whether the bound allows `truth`, with `allowance` more for what the input itself is off
    /// from the truth (a faceted sphere's volume from the sphere's): `|value − truth| ≤ e +
    /// allowance`, every rounding of the comparison against the reading (the distance found
    /// exactly by TwoSum and rounded up, the room rounded down). An estimate never holds.
    pub fn holds(&self, truth: f64, allowance: f64) -> bool {
        let Some(e) = self.error() else { return false };
        if !truth.is_finite() || allowance.is_nan() || allowance < 0.0 {
            return false;
        }
        let (d, err) = two_sum(self.value, -truth);
        let far = if err == 0.0 { d.abs() } else { (d.abs() + err.abs()).next_up() };
        let room = if allowance == 0.0 {
            e
        } else if e == 0.0 {
            allowance
        } else {
            (e + allowance).next_down()
        };
        far <= room
    }

    fn joined(&self, o: &Reading) -> (String, Option<&'static str>) {
        // Each source named once, in the order first met.
        let mut parts: Vec<&str> = self.from.split(" and ").collect();
        for p in o.from.split(" and ") {
            if !parts.contains(&p) {
                parts.push(p);
            }
        }
        let from = parts.join(" and ");
        let by = if self.by == o.by { self.by } else { None };
        (from, by)
    }

    /// The sum. Its bound is the sum of the two bounds and the sum's own rounding (found exactly,
    /// by TwoSum): exact when both are and the sum is. Not measured when the units differ.
    pub fn add(&self, o: &Reading) -> Measured {
        if self.unit != o.unit {
            return not_measured(format!("a sum of {} and {}: the units differ", self.unit.name(), o.unit.name()));
        }
        let (from, by) = self.joined(o);
        let (s, err) = two_sum(self.value, o.value);
        let bound = match (self.error(), o.error()) {
            (Some(a), Some(b)) if a == 0.0 && b == 0.0 && err == 0.0 => Bound::Exact,
            (Some(a), Some(b)) => Bound::Within(up(a + b + err.abs(), 2)),
            _ => Bound::Estimate,
        };
        Reading::make(s, bound, self.unit, from, if bound == Bound::Estimate { None } else { by })
    }

    /// The difference, as [`Reading::add`] of its negative.
    pub fn sub(&self, o: &Reading) -> Measured {
        let neg = Reading { value: -o.value, ..o.clone() };
        self.add(&neg)
    }

    /// The reading times an exact number `k` (a constant, not a measured number). The bound is
    /// `|k| e` and the product's rounding (found exactly, by TwoProduct).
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
        Reading::make(p, bound, self.unit, self.from.clone(), self.by)
    }

    /// The ratio of two readings of one unit (a share, a proportion, a number of spreads): a
    /// [`Unit::Ratio`]. With `|a − A| ≤ ea` and `|b − B| ≤ eb`, `|A/B − a/b| = |(A−a) b − a (B−b)|
    /// / |B b| ≤ (ea + |a/b| eb) / (|b| − eb)`, and the quotient's rounding. Not measured when the
    /// divisor's bound reaches zero (a share of nothing is not a number), or the units differ.
    pub fn ratio(&self, o: &Reading) -> Measured {
        if self.unit != o.unit {
            return not_measured(format!("a ratio of {} to {}: only a ratio of one unit is kept", self.unit.name(), o.unit.name()));
        }
        let (from, by) = self.joined(o);
        let (Some(ea), Some(eb)) = (self.error(), o.error()) else {
            if o.value == 0.0 {
                return not_measured("a share of nothing: the divisor is zero");
            }
            return Reading::make(self.value / o.value, Bound::Estimate, Unit::Ratio, from, None);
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
        Reading::make(r, bound, Unit::Ratio, from, by)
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
        let edge = Reading { value: edge, bound: Bound::Exact, unit: band.unit, from: "the band".into(), by: self.by };
        match self.sub(&edge) {
            Ok(by) => Against::Outside(Reading { from: self.from.clone(), ..by }),
            Err(why) => Against::Unknown(why),
        }
    }

    /// The reading as JSON, every field said.
    pub fn to_json(&self) -> Json {
        write_item(&Ok(self.clone()), None, None, None)
    }
}

/// Up to this many decimals are printed.
const MAX_DECIMALS: usize = 17;
/// Up to this many significant digits of a value with a bound are printed.
pub const SIGNIFICANT: i64 = 7;

/// The value and bound as printed: the value to the decimals that keep its rounding under a tenth
/// of the bound, the bound widened by that rounding and rounded up at those decimals.
/// `(value, bound)`.
fn printed(value: f64, e: f64) -> (Json, Json) {
    // The fewest decimals d (0 to MAX_DECIMALS) with 10^-d at most a tenth of e, and never more
    // than SIGNIFICANT significant digits of the value: past them the bound printed is the
    // rounding's (an agent has no use for a length to the femtometre, and pays for each digit).
    let ten = |d: usize| format!("1e-{d}").parse::<f64>().unwrap_or(0.0);
    let d = (0..=MAX_DECIMALS).find(|&d| ten(d) <= e / 10.0).unwrap_or(MAX_DECIMALS);
    let d = if value == 0.0 {
        d
    } else {
        let e10: i64 = format!("{:e}", value.abs()).split('e').nth(1).and_then(|x| x.parse().ok()).unwrap_or(0);
        d.min((SIGNIFICANT - 1 - e10).clamp(0, MAX_DECIMALS as i64) as usize)
    };
    let shown: f64 = format!("{value:.d$}").parse().unwrap_or(value);
    // A reader gets `shown` exactly (the writer prints the shortest decimal that reads back as
    // it); the bound grows by how far it is from the value, the sum rounded up.
    let moved = (shown - value).abs();
    let wide = if moved == 0.0 { e } else { up(up(moved, 1) + e, 1) };
    // The least decimal of d places that reads back at or over `wide`, from its digits.
    let decimal = |k: u64| {
        let digits = k.to_string();
        if d == 0 {
            digits
        } else if digits.len() > d {
            format!("{}.{}", &digits[..digits.len() - d], &digits[digits.len() - d..])
        } else {
            format!("0.{}{}", "0".repeat(d - digits.len()), digits)
        }
    };
    let scaled = wide * format!("1e{d}").parse::<f64>().unwrap_or(1.0);
    let bound = if scaled < 1.0e15 {
        let mut k = crate::dmath::ceil_f64(scaled) as u64;
        while decimal(k).parse::<f64>().unwrap_or(f64::INFINITY) < wide {
            k += 1;
        }
        decimal(k).parse::<f64>().unwrap_or(wide)
    } else {
        wide
    };
    (Json::Num(shown), Json::Num(bound))
}

/// An estimate's value: six significant digits (it claims nothing finer).
fn estimate_shown(value: f64) -> Json {
    let text = format!("{value:.5e}");
    Json::Num(text.parse().unwrap_or(value))
}

fn write_item(m: &Measured, unit: Option<Unit>, from: Option<&str>, by: Option<Option<&'static str>>) -> Json {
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
    if unit != Some(r.unit) {
        pairs.push(("unit", Json::from(r.unit.name())));
    }
    if from != Some(r.from.as_str()) {
        pairs.push(("from", Json::from(r.from.as_str())));
    }
    match by {
        // Every field said: the instrument where there is one.
        None => {
            if let Some(b) = r.by {
                pairs.push(("by", Json::from(b)));
            }
        }
        Some(group) if group != r.by => pairs.push(("by", r.by.map_or(Json::Null, Json::from))),
        Some(_) => {}
    }
    Json::obj(pairs)
}

/// A named list of readings: what a measure of several numbers answers.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Readings {
    items: Vec<(String, Measured)>,
}

/// The commonest of a list (the first of the commonest on a tie): deterministic.
fn commonest<T: PartialEq + Clone>(list: &[T]) -> Option<T> {
    let mut best: Option<(usize, &T)> = None;
    for (i, x) in list.iter().enumerate() {
        if list[..i].contains(x) {
            continue;
        }
        let n = list.iter().filter(|y| *y == x).count();
        if best.is_none_or(|(m, _)| n > m) {
            best = Some((n, x));
        }
    }
    best.map(|(_, x)| x.clone())
}

impl Readings {
    /// An empty list.
    pub fn new() -> Readings {
        Readings::default()
    }
    /// Adds a reading (or why there is none) under `name`.
    pub fn push(&mut self, name: impl Into<String>, m: Measured) {
        self.items.push((name.into(), m));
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

    /// `{"unit":U,"from":F,"by":B,"read":{name:item,...}}`: the commonest unit, source and
    /// instrument said once (each left out when no reading has one), and each item saying only
    /// what differs (`"by":null` for a reading no single instrument read).
    pub fn to_json(&self) -> Json {
        let read: Vec<&Reading> = self.items.iter().filter_map(|(_, m)| m.as_ref().ok()).collect();
        let unit = commonest(&read.iter().map(|r| r.unit).collect::<Vec<_>>());
        let from = commonest(&read.iter().map(|r| r.from.as_str()).collect::<Vec<_>>());
        let by = commonest(&read.iter().map(|r| r.by).collect::<Vec<_>>());
        let mut out: Vec<(&str, Json)> = Vec::with_capacity(4);
        if let Some(u) = unit {
            out.push(("unit", Json::from(u.name())));
        }
        if let Some(f) = from {
            out.push(("from", Json::from(f)));
        }
        if let Some(Some(b)) = by {
            out.push(("by", Json::from(b)));
        }
        // An item whose `by` is the group's absent `by` (None) says nothing; null only where the
        // group names one.
        let by_default = match by {
            Some(Some(b)) => Some(Some(b)),
            _ => Some(None),
        };
        let items = self.items.iter().map(|(n, m)| (n.clone(), write_item(m, unit, from, by_default)));
        out.push(("read", Json::obj(items)));
        Json::obj(out)
    }
}

/// One calibration case: a reading of a listed instrument on an input whose true value is
/// known in closed form.
#[derive(Clone, Debug)]
pub struct Case {
    /// What the input is (`sphere r=0.5 detail 32`).
    pub name: String,
    /// What the instrument read.
    pub reading: Measured,
    /// The true value, in closed form.
    pub truth: f64,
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
    /// `|value − truth|`.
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
}

impl Case {
    /// Holds the case against `instrument`: the reading must be one, by it (or arithmetic on its
    /// readings alone), with a bound (no estimate), no looser than `tight`, that allows the
    /// truth with the case's allowance. `Err` says which failed and the numbers.
    pub fn check(&self, instrument: &Instrument) -> Result<Checked, String> {
        let r = match &self.reading {
            Ok(r) => r,
            Err(why) => return Err(format!("{} on {}: not measured ({})", instrument.name, self.name, why.why())),
        };
        if r.by != Some(instrument.name) {
            return Err(format!("{} on {}: read by {:?}, not by the instrument", instrument.name, self.name, r.by));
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
        let checked = Checked { error: (r.value - self.truth).abs(), bound: e, allowance: self.allowance };
        if !r.holds(self.truth, self.allowance) {
            return Err(format!(
                "{} on {}: read {} ±{e:e} where the truth is {} with an allowance of {:e} (off by {:e}; {})",
                instrument.name, self.name, r.value, self.truth, self.allowance, checked.error, self.why
            ));
        }
        Ok(checked)
    }
}

/// An instrument with its calibration cases: one entry of the registry.
pub struct Calibrated {
    /// The instrument.
    pub instrument: &'static Instrument,
    /// Its cases (built when run: the cases build meshes and bodies).
    pub cases: fn() -> Vec<Case>,
}

#[cfg(test)]
mod tests {
    use super::*;

    static T: Instrument = Instrument::new("test.length", Unit::M, "a test", "as given");
    static T2: Instrument = Instrument::new("test.other", Unit::M, "a test", "as given");

    fn w(v: f64, e: f64) -> Reading {
        T.within(v, e, "here").unwrap()
    }

    /// Every value inside two intervals, combined, lands inside the result's interval.
    fn corners(a: &Reading, b: &Reading, f: impl Fn(f64, f64) -> f64, r: &Reading) {
        let ea = a.error().unwrap();
        let eb = b.error().unwrap();
        let e = r.error().unwrap();
        for i in 0..=8 {
            for j in 0..=8 {
                let x = a.value - ea + 2.0 * ea * f64::from(i) / 8.0;
                let y = b.value - eb + 2.0 * eb * f64::from(j) / 8.0;
                let t = f(x, y);
                // The corners are computed in floats: an ulp of slack for that alone.
                assert!((t - r.value).abs() <= e + 4.0 * U * (t.abs() + ea + eb), "{x} {y}: {t} against {} ±{e}", r.value);
            }
        }
    }

    #[test]
    fn a_bound_comes_from_an_instrument_and_a_number_is_finite() {
        assert_eq!(T.within(1.0, 0.0, "x").unwrap().bound(), Bound::Exact);
        assert!(T.within(1.0, -1.0, "x").is_err());
        assert!(T.within(1.0, f64::NAN, "x").is_err());
        assert!(T.exact(f64::INFINITY, "x").is_err());
        assert!(Reading::estimate(f64::NAN, Unit::M, "x").is_err());
        let r = T.exact(-0.0, "x").unwrap();
        assert_eq!(r.value().to_bits(), 0.0f64.to_bits());
        assert_eq!(r.by(), Some("test.length"));
        assert_eq!(Reading::estimate(1.0, Unit::M, "x").unwrap().by(), None);
    }

    #[test]
    fn sums_and_differences_bound_every_value_their_parts_allow() {
        let a = w(0.1, 1e-3);
        let b = w(0.2, 2e-4);
        let s = a.add(&b).unwrap();
        corners(&a, &b, |x, y| x + y, &s);
        let d = a.sub(&b).unwrap();
        corners(&a, &b, |x, y| x - y, &d);
        assert_eq!(s.by(), Some("test.length"));
        // Exact parts whose sum rounds are no longer exact; one that does not round stays exact.
        let x = T.exact(0.1, "a").unwrap().add(&T.exact(0.2, "a").unwrap()).unwrap();
        assert!(matches!(x.bound(), Bound::Within(e) if e > 0.0 && e < 1e-16));
        let y = T.exact(0.5, "a").unwrap().add(&T.exact(0.25, "a").unwrap()).unwrap();
        assert_eq!(y.bound(), Bound::Exact);
        // Another unit, or an estimate.
        let m3 = Reading::make(1.0, Bound::Exact, Unit::M3, "x".into(), None).unwrap();
        assert!(a.add(&m3).is_err());
        let est = Reading::estimate(1.0, Unit::M, "x").unwrap();
        assert_eq!(a.add(&est).unwrap().bound(), Bound::Estimate);
        // Two instruments: no single one read it.
        assert_eq!(a.add(&T2.exact(1.0, "here").unwrap()).unwrap().by(), None);
    }

    #[test]
    fn a_scale_bounds_every_value_and_keeps_exact_products_exact() {
        let a = w(0.3, 1e-4);
        let s = a.scale(-3.7).unwrap();
        for i in 0..=8 {
            let x = 0.3 - 1e-4 + 2e-4 * f64::from(i) / 8.0;
            assert!((x * -3.7 - s.value()).abs() <= s.error().unwrap());
        }
        assert_eq!(T.exact(0.75, "x").unwrap().scale(4.0).unwrap().bound(), Bound::Exact);
        let third = T.exact(1.0, "x").unwrap().scale(1.0 / 3.0).unwrap();
        assert_eq!(third.bound(), Bound::Exact, "1 × fl(1/3) is exactly fl(1/3)");
        let r = T.exact(0.1, "x").unwrap().scale(0.1).unwrap();
        assert!(matches!(r.bound(), Bound::Within(_)));
        assert!(a.scale(f64::NAN).is_err());
        assert!(a.scale(1e300).is_err());
    }

    #[test]
    fn a_ratio_bounds_every_value_and_a_share_of_nothing_is_no_number() {
        let a = w(1.0, 0.01);
        let b = w(4.0, 0.05);
        let r = a.ratio(&b).unwrap();
        assert_eq!(r.unit(), Unit::Ratio);
        corners(&a, &b, |x, y| x / y, &r);
        let a = w(-2.0, 0.3);
        let b = w(-0.5, 0.2);
        corners(&a, &b, |x, y| x / y, &a.ratio(&b).unwrap());
        assert!(a.ratio(&w(0.1, 0.1)).is_err(), "a divisor whose bound reaches zero");
        assert!(a.ratio(&T.exact(0.0, "x").unwrap()).is_err());
        assert_eq!(T.exact(3.0, "x").unwrap().ratio(&T.exact(4.0, "x").unwrap()).unwrap().bound(), Bound::Exact);
        assert!(matches!(T.exact(1.0, "x").unwrap().ratio(&T.exact(3.0, "x").unwrap()).unwrap().bound(), Bound::Within(_)));
        let m3 = Reading::make(1.0, Bound::Exact, Unit::M3, "x".into(), None).unwrap();
        assert!(a.ratio(&m3).is_err());
    }

    #[test]
    fn a_band_is_passed_only_by_every_value_the_bound_allows() {
        let band = Band { lo: 1.0, hi: 2.0, unit: Unit::M };
        assert_eq!(w(1.5, 0.1).against(band), Against::Inside);
        assert_eq!(w(1.05, 0.1).against(band), Against::Straddles);
        match w(2.5, 0.1).against(band) {
            Against::Outside(by) => assert!(by.holds(0.5, 0.0) && by.value() > 0.0),
            other => panic!("{other:?}"),
        }
        match w(0.5, 0.1).against(band) {
            Against::Outside(by) => assert!(by.value() < 0.0),
            other => panic!("{other:?}"),
        }
        // Exactly on the edge is inside; an estimate and another unit are never a pass.
        assert_eq!(T.exact(2.0, "x").unwrap().against(band), Against::Inside);
        assert!(matches!(Reading::estimate(1.5, Unit::M, "x").unwrap().against(band), Against::Unknown(_)));
        assert!(matches!(w(1.5, 0.1).against(Band { unit: Unit::M2, ..band }), Against::Unknown(_)));
        assert!(matches!(w(1.5, 0.1).against(Band { lo: 3.0, hi: 1.0, unit: Unit::M }), Against::Unknown(_)));
    }

    #[test]
    fn what_is_printed_is_still_true() {
        for (v, e) in [(0.412_345_678_9, 5e-5), (1234.5678, 0.3), (12.0, 40.0), (-0.000_123_456, 1e-9), (1.0 / 3.0, 1e-17), (98_765.432_1, 1e-12)] {
            let j = w(v, e).to_json();
            let text = j.to_string();
            let back = Json::parse(&text).unwrap();
            let pv = back.get("value").unwrap().as_f64().unwrap();
            let pe = back.get("within").unwrap().as_f64().unwrap();
            assert!(pe >= e, "{text}: the bound printed is under the bound");
            assert!((pv - v).abs() + e <= pe, "{text}: the value printed is not within the printed bound of the value");
            assert!(pe <= 1.2 * e.max(5e-7 * v.abs()) + v.abs() * 8.0 * U, "{text}: the printed bound grew too far");
        }
        assert_eq!(w(0.412_345_678_9, 5e-5).to_json().to_string(), r#"{"value":0.412346,"within":0.000051,"unit":"m","from":"here","by":"test.length"}"#);
        // Seven significant digits at most: the bound printed grows to the rounding's.
        assert_eq!(w(0.232_805_931_182_580_08, 2.6e-16).to_json().to_string(), r#"{"value":0.2328059,"within":0.0000001,"unit":"m","from":"here","by":"test.length"}"#);
        assert_eq!(T.exact(1.75, "table").unwrap().to_json().to_string(), r#"{"value":1.75,"exact":true,"unit":"m","from":"table","by":"test.length"}"#);
        assert_eq!(Reading::estimate(0.123_456_789, Unit::Ratio, "x").unwrap().to_json().to_string(), r#"{"value":0.123457,"estimate":true,"unit":"ratio","from":"x"}"#);
    }

    #[test]
    fn a_list_says_its_common_unit_source_and_instrument_once() {
        let mut list = Readings::new();
        list.push("a", T.within(1.0, 0.01, "mesh"));
        list.push("b", T.within(2.0, 0.01, "mesh"));
        list.push("c", w(1.0, 0.01).ratio(&w(2.0, 0.01)));
        list.push("d", not_measured("nothing to measure"));
        let text = list.to_json().to_string();
        assert_eq!(
            text,
            r#"{"unit":"m","from":"mesh","by":"test.length","read":{"a":{"value":1,"within":0.01},"b":{"value":2,"within":0.01},"c":{"value":0.5,"within":0.0076,"unit":"ratio","from":"here"},"d":{"not_measured":"nothing to measure"}}}"#
        );
        // The same list prints the same bytes.
        assert_eq!(text, list.clone().to_json().to_string());
        assert_eq!(list.len(), 4);
        assert!(list.get("d").unwrap().is_err());
    }

    #[test]
    fn a_case_fails_on_a_loose_claim_a_wrong_reading_or_another_instrument() {
        let case = |reading: Measured, truth: f64, allowance: f64, tight: f64| Case { name: "c".into(), reading, truth, allowance, tight, why: "test".into() };
        assert!(case(T.within(1.0, 0.01, "here"), 1.005, 0.0, 0.1).check(&T).is_ok());
        assert!(case(T.within(1.0, 0.01, "here"), 1.02, 0.0, 0.1).check(&T).is_err(), "outside the bound");
        assert!(case(T.within(1.0, 0.01, "here"), 1.02, 0.015, 0.1).check(&T).is_ok(), "inside with the allowance");
        assert!(case(T.within(1.0, 0.5, "here"), 1.0, 0.0, 0.1).check(&T).is_err(), "looser than the case allows");
        assert!(case(T.within(1.0, 0.01, "here"), 1.0, 0.0, 0.1).check(&T2).is_err(), "another instrument's reading");
        assert!(case(Reading::estimate(1.0, Unit::M, "x"), 1.0, 0.0, 0.1).check(&T).is_err());
        assert!(case(not_measured("no"), 1.0, 0.0, 0.1).check(&T).is_err());
        let c = case(T.within(1.0, 0.01, "here"), 1.005, 0.0, 0.1).check(&T).unwrap();
        assert!((c.used() - 0.5).abs() < 1e-9);
    }

    #[test]
    fn the_float_tools_are_exact() {
        let (s, e) = two_sum(0.1, 0.2);
        assert_eq!(s, 0.30000000000000004);
        assert!(e != 0.0 && (s - 0.30000000000000004).abs() == 0.0);
        let (p, e) = two_prod(0.1, 0.1);
        assert!(e != 0.0 && p == 0.1 * 0.1);
        assert_eq!(two_prod(0.5, 3.0), (1.5, 0.0));
        assert_eq!(up(1.0, 1), 1.0f64.next_up());
    }
}
