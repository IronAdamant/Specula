//! Fire: the brazier's flames grown to any size, with smoke and embers by number.

use super::{builtin, template};
use crate::compose::{Ctx, Made};
use crate::edit::{self, field, Notes};
use crate::table::{flag, num, Behaviour, Entry, Kind, Parts, Role, Unit};
use specula_core::Json;

pub(crate) const ENTRIES: &[Entry] = &[
    Entry {
        name: "fire",
        family: "fire",
        about: "Flames rising from a base, a hot core and a warm flickering light; smoke and embers by number. At its defaults, the brazier fire it always was",
        kind: Kind::Loop,
        args: &[
            num("radius", "radius of the base", Unit::Metres, 0.16, 0.03, 5.0),
            num("height", "how tall the flames rise, against their natural height", Unit::Ratio, 1.0, 0.3, 3.0),
            num("smoke", "how much smoke rises from it", Unit::Ratio, 0.0, 0.0, 1.0),
            num("embers", "how many embers drift up", Unit::Ratio, 0.0, 0.0, 1.0),
            num("flicker", "how much the light and flames waver", Unit::Ratio, 0.22, 0.0, 0.6),
            flag("spread", "also start Elementa's ignite (named, not run until stage 6)", false),
        ],
        roles: &[Role { name: "core", default: "#ffd27a" }, Role { name: "flame", default: "#ff7a1f" }, Role { name: "ember", default: "#c2410c" }, Role { name: "soot", default: "#4a515c" }],
        parts: Parts { particles: true, light: true, decal: false, sound: true, behaviour: true },
        behaviour: Some(Behaviour { name: "ignite", arg: "spread" }),
        builtin: true,
        make,
    },
];

/// The fire's natural radius (the brazier's bowl).
const RADIUS: f64 = 0.16;

fn make(ctx: &Ctx) -> Made {
    let a = ctx.args;
    let mut j = builtin("fire");
    let mut notes = Notes::default();
    if let Some(h) = a.changed("height") {
        for n in ["flames", "core"] {
            let e = edit::emitter(&mut j, n).expect("fire's emitters");
            edit::scale(e, "lifetime", h, 0.01, 10.0, "lifetime s", &mut notes);
            edit::scale(e, "rate", 1.0 / h, 0.0, 2000.0, "rate /s", &mut notes);
        }
    }
    if let Some(f) = a.changed("flicker") {
        if let Some(l) = field(&mut j, "light") {
            l.set("flicker", Json::from(f));
        }
        let e = edit::emitter(&mut j, "flames").expect("fire's flames");
        if let Some(n) = field(e, "noise") {
            edit::scale(n, "strength", f / 0.22, 0.0, 50.0, "noise strength", &mut notes);
        }
    }
    if let Some(k) = a.changed("embers").filter(|k| *k > 0.0) {
        let embers = template(&format!(
            r##"{{"name": "embers", "rate": {rate}, "lifetime": [1.4, 2.6], "shape": {{"kind": "disc", "radius": 0.16}}, "spread_deg": 25,
              "speed": [0.5, 1.1], "gravity": [0, 0.35, 0], "drag": 0.6, "noise": {{"strength": 0.45, "frequency": 0.9, "speed": 0.7}},
              "size": [[0, 0.05], [1, 0.025]], "color": [[0, "#ffd27a"], [0.5, "#ff7a1f"], [1, "#c2410c"]],
              "alpha": [[0, 0], [0.08, 1], [0.8, 0.8], [1, 0]], "emissive": 4.5, "texture": "spark", "stretch": 0.05, "blend": "additive", "priority": 2}}"##,
            rate = 12.0 * k
        ));
        edit::emitters(&mut j).push(embers);
    }
    if let Some(k) = a.changed("smoke").filter(|k| *k > 0.0) {
        let c = crate::args::hex(ctx.role("soot")).unwrap_or([0.29, 0.32, 0.36]);
        let tail = crate::args::hex_of(c.map(|x| x * 0.6));
        let smoke = template(&format!(
            r##"{{"name": "smoke", "rate": {rate}, "lifetime": [2.5, 4], "shape": {{"kind": "disc", "radius": 0.12}}, "spread_deg": 12,
              "speed": [0.35, 0.55], "gravity": [0, 0.15, 0], "drag": 0.4, "noise": {{"strength": 0.2, "frequency": 0.6, "speed": 0.3}},
              "size": [[0, 0.3], [1, 1.3]], "color": [[0, "{body}"], [1, "{tail}"]], "alpha": [[0, 0], [0.2, {alpha}], [1, 0]],
              "emissive": 1, "rotation_deg": [0, 360], "spin_deg": [-20, 20], "texture": "smoke",
              "flipbook": {{"cols": 4, "rows": 4, "over_life": true}}, "blend": "alpha", "soft": 0.5, "lit": true, "priority": 0.5}}"##,
            rate = 1.0 + 4.0 * k,
            body = ctx.role("soot"),
            alpha = 0.15 + 0.25 * k,
        ));
        edit::emitters(&mut j).push(smoke);
    }
    let radius = a.num("radius");
    if let Some(r) = a.changed("radius") {
        let s = r / RADIUS;
        edit::froude(&mut j, s, &mut notes);
        // A larger fire has more tongues of flame rather than only larger ones: its particles
        // grow as the square root of its radius, and there are more of them in the wider ring.
        for e in edit::emitters(&mut j).iter_mut() {
            edit::scale(e, "size", 1.0 / s.sqrt(), 0.0, 50.0, "particle size m", &mut notes);
        }
        edit::counts(&mut j, s.sqrt(), None, &mut notes);
    }
    let seed = a.num("seed") as u64;
    let mut made = Made::of(j);
    made.notes = notes;
    made.sound = Some(Box::new(move |scale| crate::sound::fire(radius * scale, seed)));
    made
}
