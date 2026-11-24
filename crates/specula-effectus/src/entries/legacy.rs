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
use crate::table::{num, Entry, Kind, Parts, Role, Unit};

const P: Parts = Parts { particles: true, light: false, decal: false, sound: false, behaviour: false };

pub(crate) const ENTRIES: &[Entry] = &[
    Entry {
        name: "embers",
        family: "fire",
        about: "Hot embers carried up and swirled on the heat, cooling from yellow to a dull red as they rise",
        kind: Kind::Loop,
        args: &[num("rate", "embers a second", Unit::PerSecond, 8.0, 0.5, 60.0), num("rise", "how fast they rise", Unit::MetresPerSecond, 0.7, 0.0, 4.0)],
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
        about: "A puff of dust thrown out along the ground where something lands, settling and thinning, with grit that falls (lit, bone-grey)",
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
    let mut notes = Notes::default();
    let colour = heat::curve(&[(1.0, ctx.role("core")), (0.75, ctx.role("flame")), (0.45, ctx.role("ember"))], Cooling { k: 1.3, ambient: 0.3, power: 1.2 }, 4);
    let coals = heat::curve(&[(1.0, ctx.role("flame")), (0.6, ctx.role("ember"))], Cooling { k: 0.6, ambient: 0.5, power: 1.0 }, 3);
    let mut j = template(&format!(
        r##"{{"description": "Effectus embers: hot specks carried up and swirled on the heat, cooling as they rise.",
  "emitters": [
    {{"name": "embers", "rate": 8, "lifetime": [1.6, 3.0], "shape": {{"kind": "disc", "radius": 0.25}}, "direction": [0, 1, 0], "spread_deg": 20,
     "speed": [0.4, 1.0], "gravity": [0, 0.35, 0], "drag": 0.7, "noise": {{"strength": 0.55, "frequency": 1.1, "speed": 0.8}},
     "size": [[0, 0.03], [1, 0.014]], "size_random": [0.7, 1.3], "color": {colour}, "alpha": [[0, 0], [0.06, 1], [0.75, 0.9], [1, 0]],
     "emissive": 7, "texture": "streak", "stretch": 0.08, "blend": "additive", "priority": 2}},
    {{"name": "coals", "rate": 2.5, "lifetime": [2.0, 3.2], "shape": {{"kind": "disc", "radius": 0.2}}, "speed": 0, "size": [[0, 0.07], [1, 0.05]],
     "size_random": [0.6, 1.4], "color": {coals}, "alpha": [[0, 0], [0.3, 0.9], [0.7, 0.9], [1, 0]], "emissive": 2.5, "texture": "soft",
     "blend": "additive", "soft": 0.03, "priority": 2}}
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
    {{"name": "puff", "bursts": [{{"time": 0, "count": 14}}], "lifetime": [0.9, 1.6], "shape": {{"kind": "disc", "radius": 0.25}}, "direction": "radial",
     "speed": [1.2, 2.4], "gravity": [0, 0.25, 0], "drag": 3.5, "size": [[0, 0.2], [0.3, 0.45], [1, 0.75]], "size_random": [0.8, 1.25],
     "color": [[0, "{dust}"], [1, "{shade}"]], "alpha": [[0, 0], [0.06, 0.8], [0.4, 0.5], [1, 0]], "emissive": 1, "rotation_deg": [0, 360],
     "spin_deg": [-40, 40], "texture": "puff", "flipbook": {{"cols": 4, "rows": 4, "over_life": true}}, "blend": "alpha", "soft": 0.2, "lit": true, "priority": 1.5}},
    {{"name": "rise", "bursts": [{{"time": 0.02, "count": 6}}], "lifetime": [1.0, 1.8], "shape": {{"kind": "disc", "radius": 0.12}}, "direction": [0, 1, 0],
     "spread_deg": 25, "speed": [0.6, 1.1], "gravity": [0, 0.1, 0], "drag": 1.6, "size": [[0, 0.2], [1, 0.6]], "size_random": [0.8, 1.2],
     "color": "{dust}", "alpha": [[0, 0], [0.1, 0.55], [1, 0]], "emissive": 1, "rotation_deg": [0, 360], "spin_deg": [-30, 30], "texture": "puff",
     "flipbook": {{"cols": 4, "rows": 4, "over_life": true}}, "blend": "alpha", "soft": 0.2, "lit": true, "priority": 1.5}},
    {{"name": "grit", "bursts": [{{"time": 0, "count": 14}}], "lifetime": [0.4, 0.8], "shape": {{"kind": "disc", "radius": 0.2}}, "direction": [0, 1, 0],
     "spread_deg": 60, "speed": [1.5, 3.0], "gravity": [0, -9.8, 0], "size": 0.035, "size_random": [0.6, 1.4], "color": "{grit}",
     "alpha": [[0, 1], [0.8, 1], [1, 0]], "emissive": 1, "rotation_deg": [0, 360], "texture": "chunk", "blend": "alpha", "lit": true,
     "collide": {{"ground": true, "mode": "stick"}}, "priority": 1.5}}
  ]}}"##
    ));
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
    let mut notes = Notes::default();
    let (spark, cool) = (ctx.role("spark"), ctx.role("cool"));
    let mut j = template(&format!(
        r##"{{"description": "Effectus impact: sparks thrown out and stopped fast, a hard bright point at the blow, a soft burst of dust.",
  "emitters": [
    {{"name": "sparks", "bursts": [{{"time": 0, "count": 30}}], "lifetime": [0.2, 0.45], "shape": {{"kind": "sphere", "radius": 0.05}}, "direction": "radial",
     "speed": [3, 6], "drag": 5, "gravity": [0, -3, 0], "size": [[0, 0.03], [1, 0.015]], "color": [[0, "{spark}"], [1, "{cool}"]],
     "alpha": [[0, 1], [0.7, 1], [1, 0]], "emissive": 5, "texture": "streak", "stretch": 0.05, "blend": "additive", "priority": 4}},
    {{"name": "glow", "bursts": [{{"time": 0, "count": 1}}], "lifetime": 0.09, "direction": [0, 1, 0], "speed": 4, "drag": 40,
     "size": [[0, 0.35], [1, 0.5]], "color": "{spark}", "alpha": [[0, 1], [0.4, 0.6], [1, 0]], "emissive": 14, "texture": "glare",
     "blend": "additive", "soft": 0.02, "priority": 4}},
    {{"name": "dust", "bursts": [{{"time": 0.01, "count": 9}}], "lifetime": [0.4, 0.8], "shape": {{"kind": "sphere", "radius": 0.05}}, "direction": "radial",
     "speed": [0.8, 1.8], "drag": 4.5, "size": [[0, 0.08], [1, 0.32]], "color": "#9aa0a6", "alpha": [[0, 0], [0.1, 0.45], [1, 0]], "emissive": 1,
     "rotation_deg": [0, 360], "texture": "puff", "flipbook": {{"cols": 4, "rows": 4, "over_life": true}}, "blend": "alpha", "lit": true, "soft": 0.1, "priority": 3}}
  ],
  "light": {{"color": "{spark}", "intensity": 0.12, "range": 1.2, "offset": [0, 0.12, 0], "duration": 0.25}}}}"##
    ));
    if let Some(r) = a.changed("radius") {
        let s = r / 0.3;
        edit::froude(&mut j, s, &mut notes);
        if s > 1.0 {
            if let Some(g) = edit::emitter(&mut j, "glow") {
                edit::scale(g, "emissive", 1.0 / s, 0.0, 100.0, "emissive", &mut notes);
            }
        }
    }
    let radius = a.num("radius");
    let seed = a.num("seed") as u64;
    let mut made = Made::of(j);
    made.notes = notes;
    made.sound = Some(Box::new(move |scale| crate::sound::impact(radius * scale, seed)));
    made
}
