//! The other built-in names Scintilla held before the table (embers, motes, trail, dust_puff,
//! impact), as entries. Embers, the dust puff and the impact are composed from what they are
//! (below); motes and the trail are still the old built-ins, changed by their numbers.
//!
//! - **Embers**: hot specks carried up on a plume, swirled by the curl noise where each one is,
//!   cooling by Newton's law ([`crate::heat`]) from yellow to a dull red as they rise, drawn as
//!   short streaks along their motion. They come from somewhere: a few coals glowing on the
//!   ground below them (deep orange to red, breathing slowly), and each ember is bright enough
//!   for the frame's bloom to give it a glow.
//! - **Dust puff**: dust lifted by a blow and thrown out along the ground, held back by drag,
//!   widening and settling as it thins; a little rises on the disturbed air; grit thrown
//!   ballistically lands and lies. Lit, so it is the ground's colour in the light that falls on it.
//! - **Impact**: a hit's sparks thrown out from the point and stopped fast by drag, a hard bright
//!   point of light at the blow (the `glare` texture: no edge, the bloom gives it its glare), a
//!   soft burst of the struck surface's dust, and a small light that dims over a quarter of a
//!   second: its intensity is the glow's, a few centimetres up, so it lights a hand's breadth of
//!   ground and not the whole yard. Pale, so a tint gives it a family. A larger hit is not a
//!   brighter one: above its natural radius the point's glow is scaled down as the burst grows,
//!   so radius 3 is a big hit and not a white sphere.

use super::{builtin, template};
use crate::heat::{self, Cooling};
use crate::compose::{Ctx, Made};
use crate::edit::{self, Notes};
use crate::table::{num, Entry, Kind, Nature, Parts, Role, Source, Unit};
use specula_core::{dmath, Json};

/// `x` to the power `y` (x > 0), deterministically.
fn pw(x: f64, y: f64) -> f64 {
    dmath::exp_f64(y * dmath::ln_f64(x))
}

const P: Parts = Parts { particles: true, light: false, decal: false, sound: false, behaviour: false };

pub(crate) const ENTRIES: &[Entry] = &[
    Entry {
        name: "embers",
        family: "fire",
        about: "Hot embers carried up and swirled on the heat, cooling from yellow to a dull red as they rise",
        kind: Kind::Loop,
        args: &[num(Nature::Look, "rate", "embers a second", Unit::PerSecond, 8.0, 0.5, 60.0), num(Nature::Physical, "rise", "how fast they rise", Unit::MetresPerSecond, 0.7, 0.0, 4.0).means(Source::Unsourced)],
        roles: &[Role { name: "core", default: "#ffd27a", source: Source::Unsourced }, Role { name: "flame", default: "#ff921f", source: Source::Unsourced }, Role { name: "ember", default: "#c26f0c", source: Source::Unsourced }],
        parts: P,
        behaviour: None,
        constants: &[],
        owed: &[],
        builtin: true,
        flashes_by_design: false,
        make: embers,
    },
    Entry {
        name: "motes",
        family: "magic",
        about: "Glowing motes and drifting glyphs around a thing (pale: give it its family's colour)",
        kind: Kind::Loop,
        args: &[num(Nature::Look, "radius", "how far around", Unit::Metres, 0.55, 0.1, 5.0), num(Nature::Look, "rate", "motes a second", Unit::PerSecond, 7.0, 0.5, 60.0)],
        roles: &[Role { name: "glow", default: "#ffffff", source: Source::Unsourced }, Role { name: "fade", default: "#a8b8c0", source: Source::Unsourced }],
        parts: P,
        behaviour: None,
        constants: &[],
        owed: &[],
        builtin: true,
        flashes_by_design: false,
        make: motes,
    },
    Entry {
        name: "trail",
        family: "trail",
        about: "A ghostly trail left behind something moving (it stays where it was made; pale: colour it)",
        kind: Kind::Loop,
        args: &[num(Nature::Look, "width", "how wide", Unit::Metres, 0.4, 0.05, 3.0), num(Nature::Look, "life", "how long it lingers", Unit::Seconds, 1.0, 0.2, 4.0)],
        roles: &[Role { name: "wisp", default: "#ffffff", source: Source::Unsourced }, Role { name: "fade", default: "#9aa4a8", source: Source::Unsourced }],
        parts: P,
        behaviour: None,
        constants: &[],
        owed: &[],
        builtin: true,
        flashes_by_design: false,
        make: trail,
    },
    Entry {
        name: "dust_puff",
        family: "dust",
        about: "A puff of dust thrown out along the ground where something lands, settling and thinning, with grit that falls (lit, bone-grey)",
        kind: Kind::Oneshot,
        args: &[num(Nature::Physical, "radius", "how wide the puff", Unit::Metres, 0.35, 0.05, 5.0).means(Source::Unsourced)],
        roles: &[Role { name: "dust", default: "#9c937e", source: Source::Unsourced }, Role { name: "shade", default: "#5b6470", source: Source::Unsourced }, Role { name: "grit", default: "#7d7564", source: Source::Unsourced }],
        parts: P,
        behaviour: None,
        constants: &[],
        owed: &[],
        builtin: true,
        flashes_by_design: false,
        make: dust_puff,
    },
    Entry {
        name: "impact",
        family: "impact",
        about: "A spell's or a blow's impact: streaking sparks, an expanding ring, a short flash of light and a hit (pale: colour it)",
        kind: Kind::Oneshot,
        args: &[num(Nature::Physical, "radius", "how big the hit", Unit::Metres, 0.3, 0.05, 3.0).means(Source::Unsourced)],
        roles: &[Role { name: "spark", default: "#ffffff", source: Source::Unsourced }, Role { name: "cool", default: "#c8d8e0", source: Source::Unsourced }],
        parts: Parts { particles: true, light: true, decal: false, sound: true, behaviour: false },
        behaviour: None,
        constants: &[],
        owed: &[],
        builtin: true,
        flashes_by_design: false,
        make: impact,
    },
];

fn embers(ctx: &Ctx) -> Made {
    let a = ctx.args;
    let mut notes = Notes::default();
    let colour = heat::curve_of(&[ctx.stop(1.0, "core"), ctx.stop(0.75, "flame"), ctx.stop(0.45, "ember")], Cooling { k: 1.3, ambient: 0.3, power: 1.2 }, 4);
    let coals = heat::curve_of(&[ctx.stop(1.0, "flame"), ctx.stop(0.6, "ember")], Cooling { k: 0.6, ambient: 0.5, power: 1.0 }, 3);
    let mut j = template(&format!(
        r##"{{"description": "Effectus embers: hot specks carried up and swirled on the heat, cooling as they rise.",
  "emitters": [
    {{"name": "embers", "rate": 8, "lifetime": [1.6, 3.0], "shape": {{"kind": "disc", "radius": 0.25}}, "direction": [0, 1, 0], "spread_deg": 20,
     "speed": [0.4, 1.0], "gravity": [0, 0.35, 0], "drag": 0.7, "noise": {{"strength": 0.55, "frequency": 1.1, "speed": 0.8}},
     "size": [[0, 0.03], [1, 0.014]], "size_random": [0.7, 1.3], "color": {colour}, "alpha": [[0, 0], [0.06, 1], [0.75, 0.9], [1, 0]],
     "emissive": 7, "texture": "streak", "stretch": 0.08, "blend": "additive", "priority": 2}},
    {{"name": "coals", "rate": 3, "lifetime": [2.0, 3.2], "shape": {{"kind": "disc", "radius": 0.2}}, "speed": 0, "size": [[0, 0.11], [1, 0.08]],
     "size_random": [0.6, 1.5], "color": {coals}, "alpha": [[0, 0], [0.3, 0.9], [0.7, 0.9], [1, 0]], "emissive": 3.2, "texture": "soft",
     "blend": "additive", "soft": 0.03, "priority": 2}},
    {{"name": "glow", "rate": 1.2, "lifetime": [3.0, 4.0], "shape": {{"kind": "disc", "radius": 0.08}}, "speed": 0, "size": [[0, 0.6], [1, 0.55]],
     "color": {coals}, "alpha": [[0, 0], [0.4, 0.3], [0.6, 0.3], [1, 0]], "emissive": 1.2, "texture": "soft", "blend": "additive", "soft": 0.15, "priority": 1}}
  ]}}"##
    ));
    let e = edit::emitter(&mut j, "embers").expect("embers' emitter");
    if let Some(r) = a.changed("rate") {
        edit::scale(e, "rate", r / 8.0, 0.0, 2000.0, "rate /s", &mut notes);
    }
    if let Some(r) = a.changed("rise") {
        edit::scale(e, "speed", r / 0.7, 0.0, 100.0, "speed m/s", &mut notes);
        edit::scale(e, "gravity", r / 0.7, -100.0, 100.0, "rise m/s²", &mut notes);
    }
    let mut made = Made::of(j);
    made.notes = notes;
    made
}

fn motes(ctx: &Ctx) -> Made {
    let a = ctx.args;
    let mut j = builtin("motes");
    let mut notes = Notes::default();
    if let Some(r) = a.changed("rate") {
        edit::counts(&mut j, r / 7.0, None, &mut notes);
    }
    if let Some(r) = a.changed("radius") {
        let k = r / 0.55;
        for n in ["motes", "glyphs"] {
            let e = edit::emitter(&mut j, n).expect("motes' emitters");
            if let Some(sh) = edit::field(e, "shape") {
                edit::scale(sh, "radius", k, 0.0, 100.0, "spawn shape m", &mut notes);
            }
            edit::scale(e, "size", k.sqrt(), 0.0, 50.0, "particle size m", &mut notes);
        }
    }
    let mut made = Made::of(j);
    made.notes = notes;
    made
}

fn trail(ctx: &Ctx) -> Made {
    let a = ctx.args;
    let mut j = builtin("trail");
    let mut notes = Notes::default();
    let e = edit::emitter(&mut j, "wisps").expect("trail's emitter");
    // Each wisp a billow of its own shape, held (not a flipbook stepping over its life in step
    // with its neighbours: a stream of those flickers as a whole, the flash rule's combined count).
    e.set("texture", Json::from("billow"));
    e.set("flipbook", template(r#"{"cols": 4, "rows": 4, "fps": 0, "random_start": true}"#));
    // A wisp fades in over the first fifth of its life instead of appearing at once: a stream of
    // wisps each appearing is a step at every birth.
    e.set("alpha", template("[[0, 0], [0.2, 0.55], [1, 0]]"));
    if let Some(w) = a.changed("width") {
        let k = w / 0.4;
        if let Some(sh) = edit::field(e, "shape") {
            edit::scale(sh, "radius", k, 0.0, 100.0, "spawn shape m", &mut notes);
        }
        edit::scale(e, "size", k, 0.0, 50.0, "particle size m", &mut notes);
    }
    if let Some(l) = a.changed("life") {
        edit::scale(e, "lifetime", l, 0.01, 10.0, "lifetime s", &mut notes);
        edit::scale(e, "rate", 1.0 / l, 0.0, 2000.0, "rate /s", &mut notes);
    }
    let mut made = Made::of(j);
    made.notes = notes;
    made
}

fn dust_puff(ctx: &Ctx) -> Made {
    let a = ctx.args;
    let mut notes = Notes::default();
    let (dust, shade, grit) = (ctx.role("dust"), ctx.role("shade"), ctx.role("grit"));
    let mut j = template(&format!(
        r##"{{"description": "Effectus dust puff: dust thrown out along the ground, settling and thinning, and grit that falls.",
  "emitters": [
    {{"name": "puff", "bursts": [{{"time": 0, "count": 16}}], "lifetime": [1.0, 1.8], "shape": {{"kind": "disc", "radius": 0.25}}, "direction": "radial",
     "speed": [1.3, 2.6], "gravity": [0, 0.25, 0], "drag": 3.5, "size": [[0, 0.24], [0.3, 0.55], [1, 0.9]], "size_random": [0.7, 1.35],
     "color": [[0, "{dust}"], [1, "{shade}"]], "alpha": [[0, 0], [0.06, 0.9], [0.4, 0.6], [1, 0]], "emissive": 1.15, "rotation_deg": [0, 360],
     "spin_deg": [-40, 40], "texture": "billow", "flipbook": {{"cols": 4, "rows": 4, "fps": 0, "random_start": true}}, "blend": "alpha", "soft": 0.2, "lit": true, "priority": 1.5}},
    {{"name": "rise", "bursts": [{{"time": 0.02, "count": 7}}], "lifetime": [1.1, 2.0], "shape": {{"kind": "disc", "radius": 0.12}}, "direction": [0, 1, 0],
     "spread_deg": 25, "speed": [0.6, 1.2], "gravity": [0, 0.1, 0], "drag": 1.6, "size": [[0, 0.22], [1, 0.7]], "size_random": [0.7, 1.3],
     "color": "{dust}", "alpha": [[0, 0], [0.1, 0.65], [1, 0]], "emissive": 1.15, "rotation_deg": [0, 360], "spin_deg": [-30, 30], "texture": "billow",
     "flipbook": {{"cols": 4, "rows": 4, "fps": 0, "random_start": true}}, "blend": "alpha", "soft": 0.2, "lit": true, "priority": 1.5}},
    {{"name": "grit", "bursts": [{{"time": 0, "count": 16}}], "lifetime": [0.4, 0.8], "shape": {{"kind": "disc", "radius": 0.2}}, "direction": [0, 1, 0],
     "spread_deg": 60, "speed": [1.5, 3.2], "gravity": [0, -9.8, 0], "size": 0.035, "size_random": [0.5, 1.5], "color": "{grit}",
     "alpha": [[0, 1], [0.8, 1], [1, 0]], "emissive": 1, "rotation_deg": [0, 360], "spin_deg": [-600, 600], "texture": "shard",
     "flipbook": {{"cols": 4, "rows": 4, "fps": 0, "random_start": true}}, "blend": "alpha", "lit": true,
     "collide": {{"ground": true, "mode": "stick"}}, "priority": 1.5}}
  ]}}"##
    ));
    if let Some(r) = a.changed("radius") {
        let s = r / 0.35;
        edit::froude(&mut j, s, &mut notes);
        // A larger puff is fewer of larger, thinner billows than its size alone would give: what
        // a viewer sees of a dust cloud is its outline and its overall veil, not each puff, so
        // past the natural size the count grows only as s^0.25 and each puff thins as 1/√s.
        edit::counts(&mut j, pw(s, 0.25).clamp(0.6, 2.0), Some(&["puff", "rise"]), &mut notes);
        if s > 1.0 {
            for n in ["puff", "rise"] {
                if let Some(e) = edit::emitter(&mut j, n) {
                    edit::scale(e, "alpha", 1.0 / s.sqrt(), 0.0, 1.0, "alpha", &mut notes);
                }
            }
        }
    }
    let mut made = Made::of(j);
    made.notes = notes;
    made
}

fn impact(ctx: &Ctx) -> Made {
    let a = ctx.args;
    let mut notes = Notes::default();
    let (spark, cool) = (ctx.role("spark"), ctx.role("cool"));
    let mut j = template(&format!(
        r##"{{"description": "Effectus impact: sparks thrown out and stopped fast, a hard bright point at the blow, a soft burst of dust.",
  "emitters": [
    {{"name": "sparks", "bursts": [{{"time": 0, "count": 26}}], "lifetime": [0.25, 0.6], "shape": {{"kind": "sphere", "radius": 0.05}}, "direction": "radial",
     "speed": [2.5, 6.5], "drag": 2.5, "gravity": [0, -9.8, 0], "size": [[0, 0.018], [1, 0.01]], "size_random": [0.5, 1.6], "color": [[0, "{spark}"], [1, "{cool}"]],
     "alpha": [[0, 1], [0.7, 1], [1, 0]], "emissive": 5, "texture": "streak", "stretch": 0.035, "blend": "additive", "priority": 4}},
    {{"name": "chips", "bursts": [{{"time": 0, "count": 6}}], "lifetime": [0.5, 0.9], "shape": {{"kind": "sphere", "radius": 0.04}}, "direction": [0, 1, 0],
     "spread_deg": 70, "speed": [1.5, 3.2], "gravity": [0, -9.8, 0], "size": 0.022, "size_random": [0.5, 1.6], "color": "#8a8a86",
     "alpha": [[0, 1], [0.85, 1], [1, 0]], "emissive": 1, "rotation_deg": [0, 360], "spin_deg": [-720, 720], "texture": "shard",
     "flipbook": {{"cols": 4, "rows": 4, "fps": 0, "random_start": true}}, "blend": "alpha", "lit": true, "collide": {{"ground": true, "mode": "stick"}}, "priority": 3}},
    {{"name": "glow", "bursts": [{{"time": 0, "count": 1}}], "lifetime": 0.09, "direction": [0, 1, 0], "speed": 4, "drag": 40,
     "size": [[0, 0.35], [1, 0.5]], "color": "{spark}", "alpha": [[0, 1], [0.4, 0.6], [1, 0]], "emissive": 14, "texture": "glare",
     "blend": "additive", "soft": 0.02, "priority": 4}},
    {{"name": "dust", "bursts": [{{"time": 0.01, "count": 9}}], "lifetime": [0.4, 0.8], "shape": {{"kind": "sphere", "radius": 0.05}}, "direction": "radial",
     "speed": [0.8, 1.8], "drag": 4.5, "size": [[0, 0.08], [1, 0.32]], "color": "#9aa0a6", "alpha": [[0, 0], [0.1, 0.45], [1, 0]], "emissive": 1,
     "rotation_deg": [0, 360], "texture": "billow", "flipbook": {{"cols": 4, "rows": 4, "fps": 0, "random_start": true}}, "blend": "alpha", "lit": true, "soft": 0.1, "priority": 3}}
  ],
  "light": {{"color": "{spark}", "intensity": 0.12, "range": 1.549, "offset": [0, 0.12, 0], "duration": 0.25}}}}"##
    ));
    if let Some(r) = a.changed("radius") {
        let s = r / 0.3;
        edit::froude(&mut j, s, &mut notes);
        if s > 1.0 {
            // A larger hit is not a larger sun: the point's glare grows as the square root of
            // the hit and dims as it grows, so radius 3 is a big hit and not a white disc.
            if let Some(g) = edit::emitter(&mut j, "glow") {
                edit::scale(g, "emissive", 1.0 / s, 0.0, 100.0, "emissive", &mut notes);
                edit::scale(g, "size", 1.0 / s.sqrt(), 0.0, 50.0, "particle size m", &mut notes);
            }
        }
    }
    // The light's reach is its own law's (r = sqrt(I / 0.05), EFFECTUS.md), written divided by
    // `size` as every entry's is: a larger hit is not a brighter one, so it does not reach
    // further (the radius's Froude scaling above would have taken it from 1.5 m to 15).
    if let Some(l) = edit::field(&mut j, "light") {
        l.set("range", Json::from(specula_core::dmath::round_f64((0.12f64 / 0.05).sqrt() / a.num("size") * 1000.0) / 1000.0));
    }
    let radius = a.num("radius");
    let seed = a.num("seed") as u64;
    let mut made = Made::of(j);
    made.notes = notes;
    made.sound = Some(Box::new(move |scale| crate::sound::impact(radius * scale, seed)));
    made
}
