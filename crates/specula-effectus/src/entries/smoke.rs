//! Smoke: a plume of puffs, its rate, darkness, rise and spread by number.
//!
//! The model: a buoyant plume entrains the air around it, so a puff is born small and dense over
//! its source, rises (buoyancy against drag), widens as it goes (its size grows several times
//! over its life) and thins as it widens, so that what one puff hides stays about the same until
//! it has mixed away; it turns over (each puff spins a little and the `puff` texture loosens from
//! billows into a veil over its life) and drifts on the curl noise evaluated where it is. It is
//! lit (the sun's light by day, a fire's light below it at night). `darkness` runs from white
//! steam (0) through the role colours (0.5) to black oily smoke (1).

use super::template;
use crate::args::{hex, hex_of};
use crate::compose::{Ctx, Made};
use crate::edit::{self, Notes};
use crate::table::{num, Entry, Kind, Parts, Role, Unit};

pub(crate) const ENTRIES: &[Entry] = &[Entry {
    name: "smoke",
    family: "smoke",
    about: "A rising plume of soft, lit puffs that widen, turn over and thin to nothing; white steam to black oily smoke by darkness",
    kind: Kind::Loop,
    args: &[
        num("rate", "puffs a second", Unit::PerSecond, 7.0, 0.5, 40.0),
        num("darkness", "0 white steam, 0.5 grey smoke, 1 black oily smoke", Unit::Ratio, 0.5, 0.0, 1.0),
        num("rise", "how fast it rises", Unit::MetresPerSecond, 0.4, 0.0, 3.0),
        num("spread", "how wide a puff grows", Unit::Metres, 1.5, 0.2, 10.0),
    ],
    roles: &[Role { name: "body", default: "#5a5e64" }, Role { name: "tail", default: "#4a4e56" }],
    parts: Parts { particles: true, light: false, decal: false, sound: false, behaviour: false },
    behaviour: None,
    builtin: true,
    make,
}];

/// White steam and black soot, the ends `darkness` runs between.
const STEAM: [f32; 3] = [0.85, 0.86, 0.87];
const SOOT: [f32; 3] = [0.06, 0.055, 0.05];

fn shade(c: [f32; 3], d: f32) -> String {
    let mix = |a: [f32; 3], b: [f32; 3], t: f32| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t];
    hex_of(if d < 0.5 { mix(STEAM, c, d / 0.5) } else { mix(c, SOOT, (d - 0.5) / 0.5) })
}

fn make(ctx: &Ctx) -> Made {
    let a = ctx.args;
    let mut notes = Notes::default();
    let d = a.num("darkness") as f32;
    let body = shade(hex(ctx.role("body")).unwrap_or([0.35; 3]), d);
    let tail = shade(hex(ctx.role("tail")).unwrap_or([0.3; 3]), d);
    let mut j = template(&format!(
        r##"{{"description": "Effectus smoke: a plume of lit puffs that widen, turn over and thin.",
  "emitters": [
    {{"name": "smoke", "rate": 7, "lifetime": [3.5, 5], "shape": {{"kind": "disc", "radius": 0.15}}, "spread_deg": 10,
     "speed": [0.3, 0.5], "gravity": [0, 0.12, 0], "drag": 0.35, "noise": {{"strength": 0.22, "frequency": 0.5, "speed": 0.25}},
     "size": [[0, 0.3], [0.3, 0.9], [1, 1.9]], "size_random": [0.8, 1.25], "color": [[0, "{body}"], [1, "{tail}"]],
     "alpha": [[0, 0], [0.08, 0.7], [0.4, 0.45], [1, 0]], "emissive": 1, "rotation_deg": [-25, 25], "spin_deg": [-12, 12],
     "texture": "puff", "flipbook": {{"cols": 4, "rows": 4, "over_life": true}}, "blend": "alpha", "soft": 0.5, "lit": true, "priority": 0.5}}
  ]}}"##
    ));
    let rate = a.num("rate");
    let spread = a.num("spread");
    let e = edit::emitter(&mut j, "smoke").expect("smoke's emitter");
    if a.changed("rate").is_some() {
        edit::scale(e, "rate", rate / 7.0, 0.0, 2000.0, "rate /s", &mut notes);
    }
    if let Some(r) = a.changed("rise") {
        let k = r / 0.4;
        edit::scale(e, "speed", k, 0.0, 100.0, "speed m/s", &mut notes);
        edit::scale(e, "gravity", k, -100.0, 100.0, "rise m/s²", &mut notes);
    }
    if a.changed("spread").is_some() {
        edit::scale(e, "size", spread / 1.5, 0.0, 50.0, "particle size m", &mut notes);
    }
    // Entrainment: a wider or a denser plume is thinner per puff, so a plume's opacity stays
    // about what one puff's is (and its fill within the frame's budget).
    let thin = (1.5 / spread).min(1.0).sqrt() * (7.0 / rate).min(1.0).sqrt().max(0.35);
    if thin < 1.0 {
        edit::scale(e, "alpha", thin, 0.0, 1.0, "alpha", &mut notes);
    }
    let mut made = Made::of(j);
    made.notes = notes;
    made
}
