//! Explosion: a fireball, a flash of light, sparks and debris thrown out, a shock ring, smoke
//! rising after, a scorch on the ground and a boom.

use super::template;
use crate::compose::{Ctx, Made};
use crate::edit::{self, Notes};
use crate::table::{count, flag, num, Behaviour, Entry, Kind, Parts, Role, Unit};
use specula_core::Json;
use specula_scintilla::effect::TextureRef;
use specula_scintilla::{DecalMode, DecalSpec};

pub(crate) const ENTRIES: &[Entry] = &[Entry {
    name: "explosion",
    family: "explosion",
    about: "A blast: fireball and flash, sparks and debris thrown out, a shock ring, smoke rising after, a scorch on the ground and a boom",
    kind: Kind::Oneshot,
    args: &[
        num("radius", "how far the fireball reaches", Unit::Metres, 2.0, 0.2, 30.0),
        num("smoke", "how much smoke rises after", Unit::Ratio, 0.6, 0.0, 1.0),
        count("debris", "pieces thrown out", 24.0, 0.0, 200.0),
        num("fireball", "how much fire there is in it", Unit::Ratio, 1.0, 0.0, 1.0),
        flag("shockwave", "an expanding ring at the start", true),
        flag("scorch", "a scorch mark on the ground", true),
        flag("blast", "also start Elementa's blast (named, not run until stage 9)", false),
    ],
    roles: &[
        Role { name: "core", default: "#fff2c8" },
        Role { name: "flame", default: "#ffb347" },
        Role { name: "ember", default: "#e2541c" },
        Role { name: "char", default: "#5a2a1a" },
        Role { name: "cloud", default: "#4a4440" },
        Role { name: "soot", default: "#2a2624" },
        Role { name: "rubble", default: "#3a3430" },
    ],
    parts: Parts { particles: true, light: true, decal: true, sound: true, behaviour: true },
    behaviour: Some(Behaviour { name: "blast", arg: "blast" }),
    builtin: false,
    make,
}];

/// The natural radius the template is written at.
const RADIUS: f64 = 2.0;

const TEMPLATE: &str = r##"{"description": "Effectus explosion: fireball, flash, sparks, debris, shock ring and smoke.",
  "emitters": [
    {"name": "fireball", "bursts": [{"time": 0, "count": 24}], "lifetime": [0.55, 0.95], "shape": {"kind": "sphere", "radius": 0.45},
     "direction": "radial", "speed": [2.2, 4.6], "drag": 3.5, "gravity": [0, 1.6, 0], "noise": {"strength": 0.35, "frequency": 0.8, "speed": 0.8},
     "size": [[0, 0.6], [0.3, 1.25], [1, 0.9]], "size_random": [0.8, 1.15],
     "color": [[0, "#fff2c8"], [0.2, "#ffb347"], [0.55, "#e2541c"], [1, "#5a2a1a"]], "alpha": [[0, 0], [0.06, 1], [0.6, 0.75], [1, 0]],
     "emissive": 2.6, "rotation_deg": [0, 360], "spin_deg": [-40, 40], "texture": "flame", "flipbook": {"cols": 4, "rows": 4, "over_life": true},
     "blend": 0.85, "soft": 0.4, "priority": 4},
    {"name": "flash", "bursts": [{"time": 0, "count": 1}], "lifetime": 0.3, "size": [[0, 2.6], [1, 4.4]], "color": "#fff2c8",
     "alpha": [[0, 0.75], [1, 0]], "emissive": 1.8, "texture": "soft", "blend": "additive", "soft": 0.5, "priority": 5},
    {"name": "sparks", "bursts": [{"time": 0, "count": 40}], "lifetime": [0.5, 1.2], "shape": {"kind": "sphere", "radius": 0.3},
     "direction": "radial", "speed": [6, 13], "drag": 1.4, "gravity": [0, -9.8, 0], "size": [[0, 0.07], [1, 0.03]],
     "color": [[0, "#fff2c8"], [1, "#e2541c"]], "alpha": [[0, 1], [0.7, 1], [1, 0]], "emissive": 4.5, "texture": "spark", "stretch": 0.03,
     "blend": "additive", "collide": {"ground": true, "mode": "kill"}, "priority": 3},
    {"name": "debris", "bursts": [{"time": 0, "count": 24}], "lifetime": [1.2, 2.0], "shape": {"kind": "sphere", "radius": 0.4},
     "direction": [0, 1, 0], "spread_deg": 70, "speed": [4, 9], "gravity": [0, -9.8, 0], "drag": 0.3, "size": 0.12, "size_random": [0.6, 1.4],
     "color": "#3a3430", "alpha": 1, "emissive": 1, "rotation_deg": [0, 360], "spin_deg": [-360, 360], "texture": "dust", "blend": "alpha",
     "lit": true, "collide": {"ground": true, "mode": "stick"}, "priority": 2},
    {"name": "smoke", "bursts": [{"time": 0.12, "count": 18}], "lifetime": [2.6, 4.0], "shape": {"kind": "sphere", "radius": 0.9},
     "direction": "radial", "speed": [0.5, 1.4], "drag": 0.9, "gravity": [0, 0.45, 0], "noise": {"strength": 0.3, "frequency": 0.5, "speed": 0.3},
     "size": [[0, 1.1], [1, 3.2]], "size_random": [0.8, 1.2], "color": [[0, "#4a4440"], [1, "#2a2624"]], "alpha": [[0, 0], [0.12, 0.5], [1, 0]],
     "emissive": 1, "rotation_deg": [0, 360], "spin_deg": [-25, 25], "texture": "smoke", "flipbook": {"cols": 4, "rows": 4, "over_life": true},
     "blend": "alpha", "soft": 0.6, "lit": true, "priority": 1},
    {"name": "ring", "bursts": [{"time": 0, "count": 1}], "lifetime": 0.4, "size": [[0, 0.6], [1, 6.0]], "color": "#fff2c8",
     "alpha": [[0, 0.7], [1, 0]], "emissive": 1.6, "texture": "ring", "blend": "additive", "priority": 4}
  ],
  "light": {"color": "#ffb347", "intensity": 9, "range": 14, "offset": [0, 1.0, 0], "duration": 0.7}}"##;

fn drop(j: &mut Json, name: &str) {
    edit::emitters(j).retain(|e| edit::name(e) != name);
}

fn make(ctx: &Ctx) -> Made {
    let a = ctx.args;
    let mut j = template(TEMPLATE);
    let mut notes = Notes::default();
    if let Some(f) = a.changed("fireball") {
        if f <= 0.0 {
            drop(&mut j, "fireball");
            drop(&mut j, "flash");
            if let Some(l) = edit::field(&mut j, "light") {
                edit::scale(l, "intensity", 0.25, 0.0, 1000.0, "light intensity", &mut notes);
            }
        } else {
            edit::counts(&mut j, f, Some(&["fireball"]), &mut notes);
            let e = edit::emitter(&mut j, "fireball").expect("the fireball");
            edit::scale(e, "size", f.sqrt(), 0.0, 50.0, "particle size m", &mut notes);
            if let Some(l) = edit::field(&mut j, "light") {
                edit::scale(l, "intensity", 0.25 + 0.75 * f, 0.0, 1000.0, "light intensity", &mut notes);
            }
        }
    }
    if let Some(s) = a.changed("smoke") {
        if s <= 0.0 {
            drop(&mut j, "smoke");
        } else {
            edit::counts(&mut j, s / 0.6, Some(&["smoke"]), &mut notes);
        }
    }
    if let Some(d) = a.changed("debris") {
        if d <= 0.0 {
            drop(&mut j, "debris");
        } else {
            let e = edit::emitter(&mut j, "debris").expect("the debris");
            if let Some(Json::Arr(b)) = edit::field(e, "bursts") {
                b[0].set("count", Json::from(d));
            }
        }
    }
    if !a.flag("shockwave") {
        drop(&mut j, "ring");
    }
    let radius = a.num("radius");
    if let Some(r) = a.changed("radius") {
        let s = r / RADIUS;
        edit::froude(&mut j, s, &mut notes);
        // A larger blast throws more fire, sparks and smoke, not only larger ones (debris is
        // counted by its own argument).
        edit::counts(&mut j, s.sqrt().clamp(0.5, 3.0), Some(&["fireball", "sparks", "smoke"]), &mut notes);
    }
    let debris = a.num("debris");
    let seed = a.num("seed") as u64;
    let mut made = Made::of(j);
    made.notes = notes;
    if a.flag("scorch") {
        let w = (2.4 * radius) as f32;
        made.decal = Some(DecalSpec {
            texture: TextureRef::Builtin("scorch"),
            size: [w, (0.75 * radius).max(0.5) as f32, w],
            mode: DecalMode::Multiply,
            opacity: 0.9,
            life: Some(30.0),
            fade_in: 0.05,
            fade_out: 10.0,
            ..DecalSpec::default()
        });
    }
    made.shake = Some((0.12 * (radius / RADIUS).sqrt()) as f32);
    made.sound = Some(Box::new(move |scale| crate::sound::explosion(radius * scale, debris, seed)));
    made
}
