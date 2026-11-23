//! Smoke: slow lit smoke, its rate, darkness, rise and spread by number.

use super::builtin;
use crate::args::{hex, hex_of};
use crate::compose::{Ctx, Made};
use crate::edit::{self, Notes};
use crate::table::{num, Entry, Kind, Parts, Role, Unit};

pub(crate) const ENTRIES: &[Entry] = &[Entry {
    name: "smoke",
    family: "smoke",
    about: "Slow lit smoke rising and spreading, dark and cool so it reads against the night. At its defaults, the smoke it always was",
    kind: Kind::Loop,
    args: &[
        num("rate", "puffs a second", Unit::PerSecond, 4.0, 0.5, 40.0),
        num("darkness", "0 pale grey, 1 black", Unit::Ratio, 0.5, 0.0, 1.0),
        num("rise", "how fast it rises", Unit::MetresPerSecond, 0.4, 0.0, 3.0),
        num("spread", "how wide a puff grows", Unit::Metres, 1.5, 0.2, 10.0),
    ],
    roles: &[Role { name: "body", default: "#4a515c" }, Role { name: "tail", default: "#2a3448" }],
    parts: Parts { particles: true, light: false, decal: false, sound: false, behaviour: false },
    behaviour: None,
    builtin: true,
    make,
}];

fn make(ctx: &Ctx) -> Made {
    let a = ctx.args;
    let mut j = builtin("smoke");
    let mut notes = Notes::default();
    if let Some(r) = a.changed("rate") {
        edit::counts(&mut j, r / 4.0, None, &mut notes);
    }
    let e = edit::emitter(&mut j, "smoke").expect("smoke's emitter");
    if let Some(r) = a.changed("rise") {
        let k = r / 0.4;
        edit::scale(e, "speed", k, 0.0, 100.0, "speed m/s", &mut notes);
        edit::scale(e, "gravity", k, -100.0, 100.0, "rise m/s²", &mut notes);
    }
    if let Some(s) = a.changed("spread") {
        edit::scale(e, "size", s / 1.5, 0.0, 50.0, "particle size m", &mut notes);
    }
    if let Some(d) = a.changed("darkness") {
        // Twice as bright at 0, black at 1: the role colours (given, the palette's or the
        // entry's) are what darkness works on.
        let f = (2.0 * (1.0 - d)) as f32;
        for r in ["body", "tail"] {
            let from = match r {
                "body" => "#4a515c",
                _ => "#2a3448",
            };
            let c = hex(ctx.role(r)).unwrap_or([0.3; 3]);
            edit::recolour(&mut j, from, &hex_of(c.map(|x| (x * f).min(1.0))));
        }
    }
    let mut made = Made::of(j);
    made.notes = notes;
    made
}
