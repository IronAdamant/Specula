//! The other built-in effects Scintilla held before the table (embers, motes, trail, dust_puff,
//! impact), as entries: at their defaults, byte for byte what they were; their numbers change
//! them.

use super::builtin;
use crate::compose::{Ctx, Made};
use crate::edit::{self, Notes};
use crate::table::{num, Entry, Kind, Parts, Role, Unit};

const P: Parts = Parts { particles: true, light: false, decal: false, sound: false, behaviour: false };

pub(crate) const ENTRIES: &[Entry] = &[
    Entry {
        name: "embers",
        family: "fire",
        about: "A few hot embers drifting up and wandering on the heat, dying orange",
        kind: Kind::Loop,
        args: &[num("rate", "embers a second", Unit::PerSecond, 5.0, 0.5, 60.0), num("rise", "how fast they rise", Unit::MetresPerSecond, 0.8, 0.0, 4.0)],
        roles: &[Role { name: "core", default: "#ffd27a" }, Role { name: "flame", default: "#ff7a1f" }, Role { name: "ember", default: "#c2410c" }],
        parts: P,
        behaviour: None,
        builtin: true,
        make: embers,
    },
    Entry {
        name: "motes",
        family: "magic",
        about: "Glowing motes and drifting glyphs around a thing (pale: give it its family's colour)",
        kind: Kind::Loop,
        args: &[num("radius", "how far around", Unit::Metres, 0.55, 0.1, 5.0), num("rate", "motes a second", Unit::PerSecond, 7.0, 0.5, 60.0)],
        roles: &[Role { name: "glow", default: "#ffffff" }, Role { name: "fade", default: "#a8b8c0" }],
        parts: P,
        behaviour: None,
        builtin: true,
        make: motes,
    },
    Entry {
        name: "trail",
        family: "trail",
        about: "A ghostly trail left behind something moving (it stays where it was made; pale: colour it)",
        kind: Kind::Loop,
        args: &[num("width", "how wide", Unit::Metres, 0.4, 0.05, 3.0), num("life", "how long it lingers", Unit::Seconds, 1.0, 0.2, 4.0)],
        roles: &[Role { name: "wisp", default: "#ffffff" }, Role { name: "fade", default: "#9aa4a8" }],
        parts: P,
        behaviour: None,
        builtin: true,
        make: trail,
    },
    Entry {
        name: "dust_puff",
        family: "dust",
        about: "A puff of dust and grit kicked up where something falls (lit, bone-grey)",
        kind: Kind::Oneshot,
        args: &[num("radius", "how wide the puff", Unit::Metres, 0.35, 0.05, 5.0)],
        roles: &[Role { name: "dust", default: "#9c937e" }, Role { name: "shade", default: "#5b6470" }, Role { name: "grit", default: "#7d7564" }],
        parts: P,
        behaviour: None,
        builtin: true,
        make: dust_puff,
    },
    Entry {
        name: "impact",
        family: "impact",
        about: "A spell's or a blow's impact: streaking sparks, an expanding ring, a short flash of light and a hit (pale: colour it)",
        kind: Kind::Oneshot,
        args: &[num("radius", "how big the hit", Unit::Metres, 0.3, 0.05, 3.0)],
        roles: &[Role { name: "spark", default: "#ffffff" }, Role { name: "cool", default: "#c8d8e0" }],
        parts: Parts { particles: true, light: true, decal: false, sound: true, behaviour: false },
        behaviour: None,
        builtin: true,
        make: impact,
    },
];

fn embers(ctx: &Ctx) -> Made {
    let a = ctx.args;
    let mut j = builtin("embers");
    let mut notes = Notes::default();
    if let Some(r) = a.changed("rate") {
        edit::counts(&mut j, r / 5.0, None, &mut notes);
    }
    if let Some(r) = a.changed("rise") {
        let e = edit::emitter(&mut j, "embers").expect("embers' emitter");
        edit::scale(e, "speed", r / 0.8, 0.0, 100.0, "speed m/s", &mut notes);
        edit::scale(e, "gravity", r / 0.8, -100.0, 100.0, "rise m/s²", &mut notes);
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
    let mut j = builtin("dust_puff");
    let mut notes = Notes::default();
    if let Some(r) = a.changed("radius") {
        let s = r / 0.35;
        edit::froude(&mut j, s, &mut notes);
        edit::counts(&mut j, s.sqrt().clamp(0.5, 3.0), None, &mut notes);
    }
    let mut made = Made::of(j);
    made.notes = notes;
    made
}

fn impact(ctx: &Ctx) -> Made {
    let a = ctx.args;
    let mut j = builtin("impact");
    let mut notes = Notes::default();
    if let Some(r) = a.changed("radius") {
        edit::froude(&mut j, r / 0.3, &mut notes);
    }
    let radius = a.num("radius");
    let seed = a.num("seed") as u64;
    let mut made = Made::of(j);
    made.notes = notes;
    made.sound = Some(Box::new(move |scale| crate::sound::impact(radius * scale, seed)));
    made
}
