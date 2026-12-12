//! Changes to an effect's JSON before Scintilla parses it: a uniform scale (lengths by `s`,
//! times by the square root of `s`, so falling and rising keep their look: Froude scaling),
//! counts, brightness, colours by role, a loop's length and the 2D variant. Every number is held
//! inside Scintilla's limits, and a number held is said (the composite's `notes`).
//!
//! Only what an argument changes is touched: at an entry's defaults its JSON is left exactly as
//! written, which is how the old built-ins compose byte for byte.

use specula_core::{dmath, Json};
use specula_scintilla::effect as fx;

/// What was held at a limit, said once each.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Notes(pub Vec<String>);

impl Notes {
    pub fn add(&mut self, s: impl Into<String>) {
        let s = s.into();
        if !self.0.contains(&s) && self.0.len() < 16 {
            self.0.push(s);
        }
    }
}

fn clamp(v: f64, lo: f64, hi: f64, what: &str, notes: &mut Notes) -> f64 {
    if v > hi {
        notes.add(format!("{what} held at {hi}"));
        hi
    } else if v < lo {
        notes.add(format!("{what} held at {lo}"));
        lo
    } else {
        v
    }
}

/// The emitters of an effect's JSON.
pub fn emitters(effect: &mut Json) -> &mut Vec<Json> {
    match effect {
        Json::Obj(pairs) => match pairs.iter_mut().find(|(k, _)| k == "emitters") {
            Some((_, Json::Arr(a))) => a,
            _ => panic!("an effect template without emitters"),
        },
        _ => panic!("an effect template is an object"),
    }
}

/// A member of an object, mutable.
pub fn field<'a>(j: &'a mut Json, key: &str) -> Option<&'a mut Json> {
    match j {
        Json::Obj(pairs) => pairs.iter_mut().find(|(k, _)| k == key).map(|(_, v)| v),
        _ => None,
    }
}

/// Removes a member of an object.
pub fn remove(j: &mut Json, key: &str) {
    if let Json::Obj(pairs) = j {
        pairs.retain(|(k, _)| k != key);
    }
}

/// Multiplies a number (or each number of a list, or each value of a curve's keys) by `k`,
/// held to `lo..=hi`.
pub fn scale(j: &mut Json, key: &str, k: f64, lo: f64, hi: f64, what: &str, notes: &mut Notes) {
    let Some(v) = field(j, key) else { return };
    scale_value(v, k, lo, hi, what, notes);
}

fn scale_value(v: &mut Json, k: f64, lo: f64, hi: f64, what: &str, notes: &mut Notes) {
    match v {
        Json::Num(n) => *n = clamp(*n * k, lo, hi, what, notes),
        Json::Arr(items) => {
            for it in items.iter_mut() {
                match it {
                    // A curve's key [u, value]: only the value.
                    Json::Arr(pair) if pair.len() == 2 => {
                        if let Json::Num(n) = &mut pair[1] {
                            *n = clamp(*n * k, lo, hi, what, notes);
                        }
                    }
                    Json::Num(n) => *n = clamp(*n * k, lo, hi, what, notes),
                    _ => {}
                }
            }
        }
        Json::Obj(_) => {
            if let Some(keys) = field(v, "keys") {
                scale_value(keys, k, lo, hi, what, notes);
            }
        }
        _ => {}
    }
}

/// Lengths by `s`, times by `√s`: speeds by `√s`, accelerations unchanged (gravity and buoyancy
/// keep their look), rates by `1/√s` (as many alive at once), drag and frequencies by `1/√s`.
pub fn froude(effect: &mut Json, s: f64, notes: &mut Notes) {
    let t = s.sqrt();
    for e in emitters(effect).iter_mut() {
        froude_emitter(e, s, t, notes);
    }
    if let Some(l) = field(effect, "light") {
        scale(l, "range", s, 0.01, 100.0, "light range m", notes);
        scale(l, "offset", s, -fx::MAX_EXTENT as f64, fx::MAX_EXTENT as f64, "light offset m", notes);
        let visible = field(l, "flicker").and_then(|f| f.as_f64()).is_some_and(|f| f >= 0.1);
        scale(l, "flicker_hz", 1.0 / t, 0.0, if visible { fx::MAX_FLASH_HZ as f64 } else { 30.0 }, "light flicker hz", notes);
        scale(l, "duration", t, 0.01, fx::MAX_DURATION as f64, "light duration s", notes);
    }
}

fn froude_emitter(e: &mut Json, s: f64, t: f64, notes: &mut Notes) {
    let ext = fx::MAX_EXTENT as f64;
    scale(e, "lifetime", t, 0.01, fx::MAX_LIFETIME as f64, "lifetime s", notes);
    scale(e, "speed", s / t, 0.0, fx::MAX_SPEED as f64, "speed m/s", notes);
    scale(e, "drag", 1.0 / t, 0.0, fx::MAX_DRAG as f64, "drag", notes);
    scale(e, "size", s, 0.0, fx::MAX_SIZE as f64, "particle size m", notes);
    scale(e, "spin_deg", 1.0 / t, -3600.0, 3600.0, "spin deg/s", notes);
    scale(e, "stretch", t, 0.0, 1.0, "stretch s", notes);
    scale(e, "delay", t, 0.0, fx::MAX_DURATION as f64, "delay s", notes);
    scale(e, "duration", t, 0.0, fx::MAX_DURATION as f64, "duration s", notes);
    scale(e, "rate", 1.0 / t, 0.0, fx::MAX_RATE as f64, "rate /s", notes);
    if let Some(n) = field(e, "noise") {
        scale(n, "strength", s / t, 0.0, 50.0, "noise strength", notes);
        scale(n, "frequency", 1.0 / s, 0.001, 20.0, "noise frequency", notes);
        scale(n, "speed", 1.0 / t, 0.0, 20.0, "noise speed", notes);
    }
    if let Some(sh) = field(e, "shape") {
        for k in ["radius", "length", "size"] {
            scale(sh, k, s, 0.0, ext, "spawn shape m", notes);
        }
    }
    if let Some(c) = field(e, "collide") {
        scale(c, "plane", s, -ext, ext, "collision plane m", notes);
        scale(c, "radius", s, 0.0, 10.0, "collision radius m", notes);
    }
    if let Some(f) = field(e, "flipbook") {
        scale(f, "fps", 1.0 / t, 0.0, 120.0, "flipbook fps", notes);
    }
    if let Some(l) = field(e, "lod") {
        scale(l, "start", s, 0.0, 10_000.0, "lod m", notes);
        scale(l, "end", s, 0.0, 10_000.0, "lod m", notes);
    }
    if let Some(Json::Arr(bursts)) = field(e, "bursts") {
        for b in bursts.iter_mut() {
            scale(b, "time", t, 0.0, fx::MAX_DURATION as f64, "burst time s", notes);
            scale(b, "interval", t, 0.0, fx::MAX_DURATION as f64, "burst interval s", notes);
        }
    }
}

/// Rates and burst counts of every emitter (or those named) by `k`.
pub fn counts(effect: &mut Json, k: f64, only: Option<&[&str]>, notes: &mut Notes) {
    for e in emitters(effect).iter_mut() {
        if only.is_some_and(|o| !o.contains(&name(e))) {
            continue;
        }
        scale(e, "rate", k, 0.0, fx::MAX_RATE as f64, "rate /s", notes);
        if let Some(Json::Arr(bursts)) = field(e, "bursts") {
            for b in bursts.iter_mut() {
                if let Some(Json::Num(c)) = field(b, "count") {
                    *c = clamp(dmath::round_f64(*c * k), 1.0, fx::MAX_BURST_COUNT as f64, "burst count", notes);
                }
            }
        }
    }
}

/// An emitter's name.
pub fn name(e: &Json) -> &str {
    e.get("name").and_then(Json::as_str).unwrap_or("")
}

/// The emitter of this name.
pub fn emitter<'a>(effect: &'a mut Json, n: &str) -> Option<&'a mut Json> {
    emitters(effect).iter_mut().find(|e| name(e) == n)
}

/// Emissive brightness and the light's intensity by `k`.
pub fn intensity(effect: &mut Json, k: f64, notes: &mut Notes) {
    for e in emitters(effect).iter_mut() {
        if e.get("emissive").is_none() {
            e.set("emissive", Json::from(1.0));
        }
        scale(e, "emissive", k, 0.0, fx::MAX_EMISSIVE as f64, "emissive", notes);
    }
    if let Some(l) = field(effect, "light") {
        if l.get("intensity").is_none() {
            l.set("intensity", Json::from(1.0));
        }
        scale(l, "intensity", k, 0.0, 1000.0, "light intensity", notes);
    }
}

/// Every rate emitter stops after `d` seconds (a loop given a length).
pub fn duration(effect: &mut Json, d: f64) {
    for e in emitters(effect).iter_mut() {
        let rated = e.get("rate").and_then(Json::as_f64).is_some_and(|r| r > 0.0);
        if rated {
            let end = e.get("duration").and_then(Json::as_f64).map_or(d, |x| x.min(d));
            e.set("duration", Json::from(end));
        }
    }
}

/// Every colour written exactly `from` (any case) becomes `to`, in the emitters' colours and the
/// light's.
pub fn recolour(effect: &mut Json, from: &str, to: &str) {
    fn walk(j: &mut Json, from: &str, to: &str) {
        match j {
            Json::Str(s) if s.eq_ignore_ascii_case(from) => *s = to.to_owned(),
            Json::Arr(items) => items.iter_mut().for_each(|x| walk(x, from, to)),
            Json::Obj(pairs) => {
                for (_, v) in pairs.iter_mut() {
                    walk(v, from, to);
                }
            }
            _ => {}
        }
    }
    for e in emitters(effect).iter_mut() {
        if let Some(c) = field(e, "color") {
            walk(c, from, to);
        }
    }
    if let Some(l) = field(effect, "light") {
        if let Some(c) = field(l, "color") {
            walk(c, from, to);
        }
    }
}

/// The 2D variant as far as Scintilla takes it today: no soft edges (a soft edge fades against a
/// coplanar sprite), and a ground disc becomes a line along X (a fire's base seen from the side).
pub fn plane(effect: &mut Json) {
    for e in emitters(effect).iter_mut() {
        remove(e, "soft");
        if let Some(sh) = field(e, "shape") {
            if sh.get("kind").and_then(Json::as_str) == Some("disc") {
                let r = sh.get("radius").and_then(Json::as_f64).unwrap_or(0.5);
                *sh = Json::obj([("kind", Json::from("line")), ("length", Json::from((2.0 * r).min(fx::MAX_EXTENT as f64)))]);
            }
        }
    }
}

/// An emitter's alpha curve as keys `[u, alpha]` (a number is a constant; missing: Scintilla's
/// default fade from 1 to 0).
fn alpha_keys(e: &Json) -> Vec<[f64; 2]> {
    let at = specula_scintilla::error::Path::root("alpha");
    let curve = match e.get("alpha") {
        None | Some(Json::Null) => specula_scintilla::curve::Curve { keys: vec![[0.0, 1.0], [1.0, 0.0]] },
        Some(v) => match specula_scintilla::curve::Curve::parse(v, &at, 0.0, 1.0) {
            Ok(c) => c,
            Err(_) => return Vec::new(),
        },
    };
    curve.keys.iter().map(|k| [f64::from(k[0]), f64::from(k[1])]).collect()
}

fn eval_keys(k: &[[f64; 2]], u: f64) -> f64 {
    if u <= k[0][0] {
        return k[0][1];
    }
    for w in k.windows(2) {
        if u <= w[1][0] {
            let span = w[1][0] - w[0][0];
            let f = if span > 0.0 { (u - w[0][0]) / span } else { 1.0 };
            return w[0][1] + (w[1][1] - w[0][1]) * f;
        }
    }
    k[k.len() - 1][1]
}

/// The one emitter a refusal's field names (`emitters[i]…`), if it names one.
pub fn named_of(field: &str) -> Option<usize> {
    field.strip_prefix("emitters[").and_then(|r| r.split(']').next()).and_then(|i| i.parse::<usize>().ok())
}

/// The emitters a flash refusal's field names (`emitters[2]`: that one; otherwise all of them).
fn named(field: &str, n: usize) -> Vec<usize> {
    named_of(field).filter(|i| *i < n).map_or_else(|| (0..n).collect(), |i| vec![i])
}

/// The first step against flashing: particles fade in over the first 15% of their life instead
/// of appearing at once (a stream of large particles each appearing is a flash each).
pub fn soften(effect: &mut Json, field: &str, ramp: f64) {
    let list = emitters(effect);
    for i in named(field, list.len()) {
        let e = &mut list[i];
        let keys = alpha_keys(e);
        if keys.is_empty() || keys[0][1] <= 0.0 {
            continue;
        }
        let mut us: Vec<f64> = (0..=4).map(|i| ramp * f64::from(i) / 4.0).collect();
        us.extend(keys.iter().map(|k| k[0]).filter(|u| *u > ramp));
        us.push(1.0);
        us.dedup();
        let new: Vec<Json> = us.iter().map(|u| Json::arr([Json::from(*u), Json::from(eval_keys(&keys, *u) * (u / ramp).min(1.0))])).collect();
        e.set("alpha", Json::Arr(new));
    }
}

/// The next steps: the named emitters' alpha (and the light) by `k`.
pub fn dim(effect: &mut Json, field: &str, k: f64) {
    let light = field.starts_with("light");
    let n = emitters(effect).len();
    if !light {
        let list = emitters(effect);
        for i in named(field, n) {
            let e = &mut list[i];
            if e.get("alpha").is_none() {
                e.set("alpha", Json::arr([Json::arr([Json::from(0.0), Json::from(1.0)]), Json::arr([Json::from(1.0), Json::from(0.0)])]));
            }
            let mut notes = Notes::default();
            scale(e, "alpha", k, 0.0, 1.0, "alpha", &mut notes);
        }
    }
    if light || !field.starts_with("emitters[") {
        if let Some(l) = field_of_light(effect) {
            let mut notes = Notes::default();
            scale(l, "flicker", k, 0.0, 1.0, "flicker", &mut notes);
            scale(l, "range", k, 0.01, 100.0, "range", &mut notes);
        }
    }
}

fn field_of_light(effect: &mut Json) -> Option<&mut Json> {
    field(effect, "light")
}

/// Moves the named emitters' colours (and the light's) a fraction `k` towards the grey of the
/// same luminance: saturated red is what the red-flash rule counts.
pub fn desaturate(effect: &mut Json, field: &str, k: f32) {
    fn walk(j: &mut Json, k: f32) {
        match j {
            Json::Str(s) => {
                if let Some(c) = crate::args::hex(s) {
                    let y = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
                    *s = crate::args::hex_of(c.map(|x| x + (y - x) * k));
                }
            }
            Json::Arr(items) => items.iter_mut().for_each(|x| walk(x, k)),
            _ => {}
        }
    }
    let list = emitters(effect);
    for i in named(field, list.len()) {
        if let Some(c) = self::field(&mut list[i], "color") {
            walk(c, k);
        }
    }
    if let Some(l) = self::field(effect, "light") {
        if let Some(c) = self::field(l, "color") {
            walk(c, k);
        }
    }
}

/// The last step: the named emitter is left out (when it is one of several).
pub fn drop_named(effect: &mut Json, field: &str) -> bool {
    let list = emitters(effect);
    let n = named(field, list.len());
    if n.len() == 1 && list.len() > 1 {
        list.remove(n[0]);
        true
    } else {
        false
    }
}

/// The name of the emitter that keeps an effect's own timing when its blood and gore are left
/// out (`off`, and unset): a copy of the gore emitter that lasted longest, emitting nothing
/// anyone sees (alpha 0, no glow) and evaluated by nobody (the engine's frames, previews and
/// the light's fade leave an emitter of this name out). So the effect ends exactly when it
/// would have with gore on: two players with different settings share a world, and an effect
/// that ends itself must end at the same tick for both.
pub const GORE_KEEPER: &str = "(gore left out: keeps the effect's time)";

/// What [`gore`] did.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GoreEdit {
    /// A part was left out.
    pub left_out: bool,
    /// Every emitter was gore and was left out: nothing of the effect is seen (no particles, no
    /// light; its caller leaves its decal, sound and shake out too), and it keeps its timing.
    pub all: bool,
}

/// Seconds after an effect starts when one emitter's last particle is gone, read from its JSON
/// as Scintilla reads it (`Emitter::finished_after`; `None`: it never ends).
fn emitter_end(e: &Json) -> Option<f64> {
    let num = |k: &str, d: f64| e.get(k).and_then(Json::as_f64).unwrap_or(d);
    let delay = num("delay", 0.0);
    let rate = num("rate", 0.0);
    let mut last = if rate > 0.0 { delay + e.get("duration").and_then(Json::as_f64)? } else { delay };
    for b in e.get("bursts").and_then(Json::as_array).unwrap_or(&[]) {
        let cycles = b.get("cycles").and_then(Json::as_f64).unwrap_or(1.0);
        if cycles == 0.0 {
            return None;
        }
        let at = |k: &str| b.get(k).and_then(Json::as_f64).unwrap_or(0.0);
        last = last.max(delay + at("time") + at("interval") * (cycles - 1.0));
    }
    let life = match e.get("lifetime") {
        Some(Json::Arr(l)) => l.iter().filter_map(Json::as_f64).fold(0.0, f64::max),
        Some(l) => l.as_f64().unwrap_or(1.0),
        None => 1.0,
    };
    Some(last + life)
}

/// The project's gore setting on the emitters named in `parts` (an entry's or a project file's
/// blood and gore, `crate::table::gore_parts`): `on` leaves them; recoloured gives each of their
/// colours the setting's colour at the colour's own brightness; `off` and unset take them out,
/// **and the effect keeps its own timing**: when an emitter taken out lasted longer than every
/// one kept, a silent copy of it stays ([`GORE_KEEPER`]), so the effect ends exactly when it
/// would have with gore on. When every emitter is gore, the effect's light goes too, and the
/// caller leaves its decal, sound and shake out ([`GoreEdit::all`]).
pub fn gore(effect: &mut Json, parts: &[&str], gore: crate::compose::Gore) -> GoreEdit {
    use crate::compose::Gore;
    let named = |e: &Json| e.get("name").and_then(Json::as_str).is_some_and(|n| parts.contains(&n));
    match gore {
        Gore::On => GoreEdit::default(),
        Gore::Recoloured(c) => {
            fn walk(j: &mut Json, to: [f32; 3]) {
                match j {
                    Json::Str(s) => {
                        if let Some(from) = crate::args::hex(s) {
                            let v = from.iter().copied().fold(0.0f32, f32::max);
                            let m = to.iter().copied().fold(0.0f32, f32::max).max(1e-3);
                            *s = crate::args::hex_of([to[0] * v / m, to[1] * v / m, to[2] * v / m].map(|x| x.clamp(0.0, 1.0)));
                        }
                    }
                    Json::Arr(items) => items.iter_mut().for_each(|x| walk(x, to)),
                    Json::Obj(pairs) => pairs.iter_mut().for_each(|(_, x)| walk(x, to)),
                    _ => {}
                }
            }
            for e in emitters(effect).iter_mut().filter(|e| named(e)) {
                if let Some(col) = field(e, "color") {
                    walk(col, c);
                }
            }
            GoreEdit::default()
        }
        Gore::Off | Gore::Unset => {
            let list = emitters(effect);
            if !list.iter().any(named) {
                return GoreEdit::default();
            }
            let all = list.iter().all(named);
            // The end of an effect: its emitters' latest (`None`, a loop, beats every number).
            let end = |l: &[Json]| l.iter().map(emitter_end).try_fold(0.0f64, |a, e| e.map(|e| a.max(e)));
            let before = end(list);
            let gone: Vec<Json> = list.iter().filter(|e| named(e)).cloned().collect();
            list.retain(|e| !named(e));
            if list.is_empty() || end(list) != before {
                // The gore emitter that lasted longest keeps the time, unseen.
                let longest = gone.iter().max_by(|a, b| match (emitter_end(a), emitter_end(b)) {
                    (None, None) => std::cmp::Ordering::Equal,
                    (None, _) => std::cmp::Ordering::Greater,
                    (_, None) => std::cmp::Ordering::Less,
                    (Some(x), Some(y)) => x.total_cmp(&y),
                });
                if let Some(Json::Obj(mut p)) = longest.cloned() {
                    // Its times as they were (delay, duration, lifetimes, bursts' times and
                    // cycles), as few particles as keep them (a stream of 0.1 a second, bursts of
                    // one), none of them seen.
                    for (k, v) in p.iter_mut() {
                        match k.as_str() {
                            "rate" => *v = Json::from(v.as_f64().unwrap_or(0.0).min(0.1)),
                            "bursts" => {
                                let list = match v {
                                    Json::Arr(l) => l.as_mut_slice(),
                                    _ => &mut [],
                                };
                                for b in list {
                                    if let Some(c) = field(b, "count") {
                                        *c = Json::from(1);
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                    p.retain(|(k, _)| !["name", "alpha", "emissive", "color"].contains(&k.as_str()));
                    p.push(("name".into(), Json::from(GORE_KEEPER)));
                    p.push(("alpha".into(), Json::from(0)));
                    p.push(("emissive".into(), Json::from(0)));
                    p.push(("color".into(), Json::from("#000000")));
                    list.push(Json::Obj(p));
                }
            }
            if all {
                remove(effect, "light");
            }
            GoreEdit { left_out: true, all }
        }
    }
}
