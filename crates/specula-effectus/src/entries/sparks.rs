//! Sparks: fast streaks thrown up, falling and dying on the ground.

use super::builtin;
use crate::compose::{Ctx, Made};
use crate::edit::{self, Notes};
use crate::table::{num, Entry, Kind, Parts, Role, Unit};

pub(crate) const ENTRIES: &[Entry] = &[Entry {
    name: "sparks",
    family: "sparks",
    about: "Metal sparks: fast streaks thrown up, falling and dying on the ground. At its defaults, the sparks they always were",
    kind: Kind::Loop,
    args: &[num("rate", "sparks a second", Unit::PerSecond, 18.0, 1.0, 200.0), num("speed", "how fast they are thrown", Unit::MetresPerSecond, 3.0, 0.5, 12.0)],
    roles: &[Role { name: "hot", default: "#fff2c8" }, Role { name: "cool", default: "#ff7a1f" }],
    parts: Parts { particles: true, light: false, decal: false, sound: false, behaviour: false },
    behaviour: None,
    builtin: true,
    make,
}];

fn make(ctx: &Ctx) -> Made {
    let a = ctx.args;
    let mut j = builtin("sparks");
    let mut notes = Notes::default();
    if let Some(r) = a.changed("rate") {
        edit::counts(&mut j, r / 18.0, None, &mut notes);
    }
    if let Some(v) = a.changed("speed") {
        let e = edit::emitter(&mut j, "sparks").expect("sparks' emitter");
        edit::scale(e, "speed", v / 3.0, 0.0, 100.0, "speed m/s", &mut notes);
    }
    let mut made = Made::of(j);
    made.notes = notes;
    made
}
