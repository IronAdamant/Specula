//! Sparks: a shower of hot metal thrown up, cooling as it flies, falling and skidding on the
//! ground.
//!
//! The model: each spark is a hot body thrown at its speed, under gravity and air drag (the
//! ballistic solution the particle system evaluates exactly). It cools by Newton's law
//! ([`crate::heat`]): white when thrown, yellow, then orange and red as it slows. It is drawn
//! streaked along its velocity (`streak`, a function: a hot head and a thinning tail), so a fast
//! spark is a long line and a slow one a dot: the streak's length is its speed times the eye's
//! persistence. On the ground it skids (it keeps its run along the ground and loses its fall)
//! until it dies; a true bounce needs a stepped simulation (docs/design/VFX.md).
//!
//! **Welding** is its own entry: an electric arc is a point of plasma far hotter than any flame
//! (about 6000 K and more), so it is blue-white, not yellow, and so bright that the eye and the
//! camera see glare around a point too small to see itself. It is drawn as a stream of tiny
//! `glare` particles each living a few hundredths of a second at its own size and brightness,
//! so the point crackles; spatter is thrown from it (hot metal, cooling white to orange, falling
//! and skidding); and its light is hard, blue-white and small-ranged, wavering. **Within the
//! flash rules:** the crackle is in an area far below the quarter of the central field a flash
//! must cover to count (WCAG 2.3.1), so it may change as fast as it likes; the light, which
//! covers its whole range, wavers at 2.8 changes a second (under 3) and by at most a half.

use super::template;
use crate::compose::{Ctx, Made};
use crate::edit::{self, Notes};
use crate::heat::{self, Cooling};
use crate::table::{num, Entry, Kind, Nature, Parts, Role, Source, Unit};

pub(crate) const ENTRIES: &[Entry] = &[
Entry {
    name: "sparks",
    family: "sparks",
    about: "A shower of hot streaks thrown up, cooling from white to orange as they arc and fall, skidding on the ground",
    kind: Kind::Loop,
    args: &[num(Nature::Look, "rate", "sparks a second", Unit::PerSecond, 90.0, 1.0, 400.0), num(Nature::Physical, "speed", "how fast they are thrown", Unit::MetresPerSecond, 3.75, 0.5, 12.0).means(Source::Unsourced)],
    roles: &[Role { name: "hot", default: "#fff0b0", source: Source::Unsourced }, Role { name: "cool", default: "#ff902a", source: Source::Unsourced }],
    parts: Parts { particles: true, light: false, decal: false, sound: false, behaviour: false },
    behaviour: None,
    constants: &[],
    owed: &[],
    builtin: true,
    flashes_by_design: false,
    make,
},
Entry {
    name: "welding",
    family: "sparks",
    about: "An electric arc: a crackling blue-white point of glare with a hard wavering light on what is near, and spatter thrown from it that cools and falls",
    kind: Kind::Loop,
    args: &[
        num(Nature::Look, "rate", "spatter thrown a second", Unit::PerSecond, 45.0, 1.0, 200.0),
        num(Nature::Physical, "speed", "how fast the spatter is thrown", Unit::MetresPerSecond, 2.2, 0.5, 8.0).means(Source::Unsourced),
        num(Nature::Look, "brightness", "how bright the arc is (its current)", Unit::Ratio, 1.0, 0.2, 2.0),
    ],
    roles: &[Role { name: "arc", default: "#dce8ff", source: Source::Unsourced }, Role { name: "hot", default: "#fff0b0", source: Source::Unsourced }, Role { name: "cool", default: "#ff902a", source: Source::Unsourced }],
    parts: Parts { particles: true, light: true, decal: false, sound: false, behaviour: false },
    behaviour: None,
    constants: &[],
    owed: &[],
    builtin: false,
    flashes_by_design: false,
    make: welding,
}];

fn welding(ctx: &Ctx) -> Made {
    let a = ctx.args;
    let mut notes = Notes::default();
    let arc = ctx.role("arc");
    let k = a.num("brightness");
    let spatter = heat::curve_of(&[(1.0, "#ffffff", "#ffffff"), ctx.stop(0.85, "hot"), ctx.stop(0.55, "cool"), (0.3, "#a05b08", "#a05b08")], Cooling { k: 2.2, ambient: 0.2, power: 0.5 }, 6);
    let r = |x: f64| specula_core::dmath::round_f64(x * 1000.0) / 1000.0;
    let mut j = template(&format!(
        r##"{{"description": "Effectus welding: a crackling blue-white arc, its hard light, spatter thrown from it.",
  "emitters": [
    {{"name": "arc", "rate": 70, "lifetime": [0.02, 0.06], "shape": {{"kind": "sphere", "radius": 0.006}}, "speed": 0,
     "size": [[0, 0.09], [1, 0.14]], "size_random": [0.5, 1.6], "color": "{arc}", "alpha": [[0, 1], [1, 0.4]], "emissive": {ae},
     "rotation_deg": [0, 360], "texture": "glare", "blend": "additive", "soft": 0.0, "priority": 5}},
    {{"name": "spatter", "rate": 45, "lifetime": [0.3, 0.9], "shape": {{"kind": "sphere", "radius": 0.01}}, "direction": [0, 1, 0], "spread_deg": 70,
     "speed": [1.2, 3.2], "gravity": [0, -9.8, 0], "drag": 1.2, "size": [[0, 0.014], [1, 0.009]], "color": {spatter},
     "alpha": [[0, 1], [0.8, 1], [1, 0]], "emissive": 7, "texture": "streak", "stretch": 0.05, "blend": "additive",
     "collide": {{"ground": true, "mode": "slide"}}, "priority": 3}}
  ],
  "light": {{"color": "{arc}", "intensity": {li}, "range": {lr}, "offset": [0, 0.15, 0], "flicker": 0.45, "flicker_hz": 2.8}}}}"##,
        ae = r(30.0 * k),
        li = r(0.2 * k),
        lr = r((0.2 * k / 0.05f64).sqrt()),
    ));
    let e = edit::emitter(&mut j, "spatter").expect("the spatter");
    if let Some(x) = a.changed("rate") {
        edit::scale(e, "rate", x / 45.0, 0.0, 2000.0, "rate /s", &mut notes);
    }
    if let Some(v) = a.changed("speed") {
        edit::scale(e, "speed", v / 2.2, 0.0, 100.0, "speed m/s", &mut notes);
    }
    let mut made = Made::of(j);
    made.notes = notes;
    made
}

fn make(ctx: &Ctx) -> Made {
    let a = ctx.args;
    let mut notes = Notes::default();
    let colour = heat::curve_of(&[(1.0, "#ffffff", "#ffffff"), ctx.stop(0.85, "hot"), ctx.stop(0.55, "cool"), (0.3, "#a05b08", "#a05b08")], Cooling { k: 1.8, ambient: 0.25, power: 0.5 }, 6);
    let mut j = template(&format!(
        r##"{{"description": "Effectus sparks: hot streaks thrown up, cooling as they arc and fall, skidding on the ground.",
  "emitters": [
    {{"name": "sparks", "rate": 90, "lifetime": [0.5, 1.2], "shape": {{"kind": "sphere", "radius": 0.03}}, "direction": [0, 1, 0], "spread_deg": 35,
     "speed": [2.5, 5], "gravity": [0, -9.8, 0], "drag": 0.9, "size": [[0, 0.022], [1, 0.014]], "color": {colour},
     "alpha": [[0, 1], [0.8, 1], [1, 0]], "emissive": 6, "texture": "streak", "stretch": 0.07, "blend": "additive",
     "collide": {{"ground": true, "mode": "slide"}}, "priority": 1}}
  ]}}"##
    ));
    let e = edit::emitter(&mut j, "sparks").expect("sparks' emitter");
    if let Some(r) = a.changed("rate") {
        edit::scale(e, "rate", r / 90.0, 0.0, 2000.0, "rate /s", &mut notes);
    }
    if let Some(v) = a.changed("speed") {
        edit::scale(e, "speed", v / 3.75, 0.0, 100.0, "speed m/s", &mut notes);
    }
    let mut made = Made::of(j);
    made.notes = notes;
    made
}
