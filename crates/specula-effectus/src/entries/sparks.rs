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

use super::template;
use crate::compose::{Ctx, Made};
use crate::edit::{self, Notes};
use crate::heat::{self, Cooling};
use crate::table::{num, Entry, Kind, Parts, Role, Unit};

pub(crate) const ENTRIES: &[Entry] = &[Entry {
    name: "sparks",
    family: "sparks",
    about: "A shower of hot streaks thrown up, cooling from white to orange as they arc and fall, skidding on the ground",
    kind: Kind::Loop,
    args: &[num("rate", "sparks a second", Unit::PerSecond, 90.0, 1.0, 400.0), num("speed", "how fast they are thrown", Unit::MetresPerSecond, 3.75, 0.5, 12.0)],
    roles: &[Role { name: "hot", default: "#fff0b0" }, Role { name: "cool", default: "#ff8a2a" }],
    parts: Parts { particles: true, light: false, decal: false, sound: false, behaviour: false },
    behaviour: None,
    builtin: true,
    make,
}];

fn make(ctx: &Ctx) -> Made {
    let a = ctx.args;
    let mut notes = Notes::default();
    let colour = heat::curve(&[(1.0, "#ffffff"), (0.85, ctx.role("hot")), (0.55, ctx.role("cool")), (0.3, "#a02808")], Cooling { k: 1.8, ambient: 0.25, power: 0.5 }, 6);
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
