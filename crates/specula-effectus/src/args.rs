//! An entry's arguments as given: checked against the entry (names, types, ranges, whole
//! numbers), with every one the caller left out at its default.

use crate::table::{args_of, Arg, Default, Found, Unit};
use specula_core::Json;

/// Arguments one call may give.
pub const MAX_ARGS: usize = 32;

/// One argument's value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Value {
    Num(f64),
    Bool(bool),
    /// sRGB, 0..1.
    Colour([f32; 3]),
    /// Not set (a loop's `duration`).
    None,
}

/// Why arguments were refused: structured, with the argument it is about.
#[derive(Clone, Debug, PartialEq)]
pub struct ArgError {
    /// `unknown_arg`, `bad_type`, `out_of_range`, `out_of_narrowed_range`, `not_integer`,
    /// `too_many`.
    pub code: &'static str,
    /// The argument (`args.radius`), or `args`.
    pub field: String,
    pub message: String,
    /// For an unknown argument: the entry's argument names; for a value out of range: the range.
    pub allowed: Option<String>,
    /// For `out_of_narrowed_range`: the boolean choice whose value narrows the range (`plane`), so
    /// a caller tells it from a static `out_of_range` without reading the message.
    pub narrowed_by: Option<&'static str>,
}

impl std::fmt::Display for ArgError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "'{}': {}", self.field, self.message)?;
        if let Some(a) = &self.allowed {
            write!(f, " (allowed: {a})")?;
        }
        Ok(())
    }
}

/// Every argument of one entry, resolved (given, set by the alias, or default).
#[derive(Clone, Debug, PartialEq)]
pub struct Args {
    pub(crate) values: Vec<(Arg, Value, bool)>,
}

impl Args {
    /// Every argument at its default (an alias's numbers set).
    pub fn defaults(found: &Found) -> Args {
        let mut values: Vec<(Arg, Value, bool)> = args_of(found.entry)
            .into_iter()
            .map(|a| {
                let v = match a.default {
                    Default::Num(n) => Value::Num(n),
                    Default::Bool(b) => Value::Bool(b),
                    Default::Colour(c) => Value::Colour(hex(c).expect("a role's default is #rrggbb")),
                    Default::None => Value::None,
                };
                (a, v, false)
            })
            .collect();
        if let Some(al) = found.alias {
            for (name, x) in al.sets {
                if let Some(slot) = values.iter_mut().find(|s| s.0.name == *name) {
                    // A boolean argument an alias sets takes 0 as false and anything else as true.
                    slot.1 = if matches!(slot.0.default, Default::Bool(_)) { Value::Bool(*x != 0.0) } else { Value::Num(*x) };
                    slot.2 = true;
                }
            }
        }
        Args { values }
    }

    /// The arguments `v` gives (an object, or null for none) over the defaults.
    pub fn parse(found: &Found, v: Option<&Json>) -> Result<Args, ArgError> {
        let mut args = Args::defaults(found);
        let Some(v) = v.filter(|v| !v.is_null()) else { return Ok(args) };
        let o = v.as_object().ok_or_else(|| ArgError { code: "bad_type", field: "args".into(), message: "'args' must be an object of the entry's arguments: {name: value}".into(), allowed: None, narrowed_by: None })?;
        if o.len() > MAX_ARGS {
            return Err(ArgError { code: "too_many", field: "args".into(), message: format!("{} arguments; at most {MAX_ARGS}", o.len()), allowed: None, narrowed_by: None });
        }
        args.set_all(found, o)?;
        Ok(args)
    }

    /// Sets one argument from JSON (checked), and then judges every narrowed range
    /// ([`crate::table::Narrowed`]) as the arguments now stand: setting a narrowed argument checks
    /// it against its choice, and turning a choice on checks what it narrows, so whichever of the
    /// pair is set last is refused, naming the choice. A refusal leaves the arguments as they were.
    pub fn set(&mut self, found: &Found, name: &str, x: &Json) -> Result<(), ArgError> {
        let before = self.values.clone();
        let judged = self.put(found, name, x).and_then(|()| self.judge_narrowed());
        if judged.is_err() {
            self.values = before;
        }
        judged
    }

    /// Sets every `(name, value)` (an object's pairs) and then judges the narrowed ranges once, so
    /// that the order of an object's keys never decides: a choice turned on and the argument it
    /// narrows brought inside the narrower range are accepted in either order. Each value is
    /// checked against its static range as it is set. A refusal leaves the arguments as they were.
    pub fn set_all(&mut self, found: &Found, pairs: &[(String, Json)]) -> Result<(), ArgError> {
        let before = self.values.clone();
        let judged = pairs.iter().try_for_each(|(k, x)| self.put(found, k, x)).and_then(|()| self.judge_narrowed());
        if judged.is_err() {
            self.values = before;
        }
        judged
    }

    /// Every narrowed range as the arguments stand, in the catalogue's order: the first argument
    /// whose choice is at its `when` and whose number lies outside the narrower range is refused,
    /// with a code of its own, `out_of_narrowed_range`, and the choice in `narrowed_by`.
    fn judge_narrowed(&self) -> Result<(), ArgError> {
        for (a, v, _) in &self.values {
            let (Some(n), Value::Num(x)) = (a.narrowed, *v) else { continue };
            let Some(Value::Bool(on)) = self.get(n.by) else { continue };
            if on == n.when && !(n.min..=n.max).contains(&x) {
                return Err(ArgError {
                    code: "out_of_narrowed_range",
                    field: format!("args.{}", a.name),
                    message: format!("{x} is outside {}..{} {} when {} is {} ({}..{} otherwise)", n.min, n.max, a.unit.name(), n.by, n.when, a.min, a.max),
                    allowed: Some(format!("{}..={} when {} is {}", n.min, n.max, n.by, n.when)),
                    narrowed_by: Some(n.by),
                });
            }
        }
        Ok(())
    }

    /// Sets one argument from JSON, checked against its name, type and static range only.
    fn put(&mut self, found: &Found, name: &str, x: &Json) -> Result<(), ArgError> {
        let field = format!("args.{}", crate::project::words(name));
        let Some(slot) = self.values.iter_mut().find(|s| s.0.name == name) else {
            let names: Vec<&str> = self.values.iter().map(|s| s.0.name).collect();
            return Err(ArgError { code: "unknown_arg", field, message: format!("'{}' takes no argument '{}'", found.entry.name, crate::project::words(name)), allowed: Some(names.join(", ")), narrowed_by: None });
        };
        let a = slot.0;
        let value = match a.unit {
            Unit::Bool => Value::Bool(x.as_bool().ok_or_else(|| ArgError { code: "bad_type", field: field.clone(), message: "must be true or false".into(), allowed: None, narrowed_by: None })?),
            Unit::Colour => Value::Colour(colour(x).ok_or_else(|| ArgError { code: "bad_type", field: field.clone(), message: "must be an sRGB colour: \"#rrggbb\" or [r, g, b] from 0 to 1".into(), allowed: None, narrowed_by: None })?),
            _ => {
                if x.is_null() && a.default == Default::None {
                    Value::None
                } else {
                    let n = x.as_f64().filter(|n| n.is_finite()).ok_or_else(|| ArgError { code: "bad_type", field: field.clone(), message: format!("must be a number ({})", a.unit.name()), allowed: None, narrowed_by: None })?;
                    if !(a.min..=a.max).contains(&n) {
                        return Err(ArgError { code: "out_of_range", field, message: format!("{n} is outside {}..{} {}", a.min, a.max, a.unit.name()), allowed: Some(format!("{}..={}", a.min, a.max)), narrowed_by: None });
                    }
                    if a.integer && specula_core::dmath::fract_f64(n) != 0.0 {
                        return Err(ArgError { code: "not_integer", field, message: format!("{n} must be a whole number"), allowed: None, narrowed_by: None });
                    }
                    Value::Num(n)
                }
            }
        };
        slot.1 = value;
        slot.2 = true;
        Ok(())
    }

    /// A number (a missing name or a non-number is a fault of the entry's own code).
    pub fn num(&self, name: &str) -> f64 {
        match self.get(name) {
            Some(Value::Num(n)) => n,
            other => panic!("argument {name} is not a number here ({other:?})"),
        }
    }

    /// A number only when it is not the argument's default (`None` at the default: the
    /// composition then leaves that part of the natural look exactly as it is).
    pub fn changed(&self, name: &str) -> Option<f64> {
        let (a, v, _) = self.values.iter().find(|s| s.0.name == name)?;
        match (*v, a.default) {
            (Value::Num(n), Default::Num(d)) if n.to_bits() != d.to_bits() => Some(n),
            (Value::Num(n), Default::None) => Some(n),
            _ => None,
        }
    }

    pub fn flag(&self, name: &str) -> bool {
        matches!(self.get(name), Some(Value::Bool(true)))
    }

    /// The optional number (a loop's `duration`).
    pub fn opt(&self, name: &str) -> Option<f64> {
        match self.get(name) {
            Some(Value::Num(n)) => Some(n),
            _ => None,
        }
    }

    pub fn get(&self, name: &str) -> Option<Value> {
        self.values.iter().find(|s| s.0.name == name).map(|s| s.1)
    }

    /// Whether the caller (or the alias) gave this argument.
    pub fn given(&self, name: &str) -> bool {
        self.values.iter().any(|s| s.0.name == name && s.2)
    }

    /// Every argument and its value, in the catalogue's order.
    pub fn iter(&self) -> impl Iterator<Item = (&Arg, &Value)> {
        self.values.iter().map(|s| (&s.0, &s.1))
    }

    /// The arguments given (and set by an alias), canonical: in the entry's order, numbers as
    /// numbers, colours as `#rrggbb` when that reads back exactly.
    pub fn given_json(&self) -> Json {
        Json::obj(self.values.iter().filter(|s| s.2).map(|(a, v, _)| (a.name, value_json(v))))
    }

    /// Every argument and its value.
    pub fn to_json(&self) -> Json {
        Json::obj(self.values.iter().map(|(a, v, _)| (a.name, value_json(v))))
    }
}

pub(crate) fn value_json(v: &Value) -> Json {
    match v {
        Value::Num(n) => Json::from(*n),
        Value::Bool(b) => Json::from(*b),
        Value::Colour(c) => {
            let h = hex_of(*c);
            if hex(&h) == Some(*c) {
                Json::from(h)
            } else {
                Json::arr(c.map(Json::from))
            }
        }
        Value::None => Json::Null,
    }
}

/// `#rrggbb` to sRGB 0..1 (as Scintilla reads it: each byte / 255).
pub fn hex(s: &str) -> Option<[f32; 3]> {
    let h = s.strip_prefix('#')?;
    if h.len() != 6 || !h.is_ascii() {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok().map(|b| b as f32 / 255.0);
    Some([byte(0)?, byte(2)?, byte(4)?])
}

/// sRGB 0..1 to `#rrggbb`, nearest byte.
pub fn hex_of(c: [f32; 3]) -> String {
    let b = |x: f32| (x.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    format!("#{:02x}{:02x}{:02x}", b(c[0]), b(c[1]), b(c[2]))
}

/// `"#rrggbb"` or `[r, g, b]` (0..1).
pub fn colour(x: &Json) -> Option<[f32; 3]> {
    if let Some(s) = x.as_str() {
        return hex(s);
    }
    match x.as_array() {
        Some([r, g, b]) => {
            let c = |v: &Json| v.as_f64().filter(|v| (0.0..=1.0).contains(v)).map(|v| v as f32);
            Some([c(r)?, c(g)?, c(b)?])
        }
        _ => None,
    }
}
