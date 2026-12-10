//! Smoke: a plume of puffs, its rate, darkness, rise and spread by number.
//!
//! The model: a buoyant plume entrains the air around it, so a puff is born small and dense over
//! its source, rises (buoyancy against drag), widens as it goes (its size grows several times
//! over its life) and thins as it widens, so that what one puff hides stays about the same until
//! it has mixed away; it turns over (each puff spins a little and the `puff` texture loosens from
//! billows into a veil over its life) and drifts on the curl noise evaluated where it is. It is
//! lit (the sun's light by day, a fire's light below it at night). `darkness` runs from white
//! steam (0) through the role colours (0.5) to black oily smoke (1).
//!
//! A plume keeps rising and widening as long as it is seen: each puff lives up to the particle
//! system's ten seconds, rising on its buoyancy against drag (its rise slows as it mixes but
//! never stops), growing to several times its birth size by the end, its opacity falling as its
//! area grows (the soot in it is spread wider) until it has dissolved. A puff is turned at any
//! angle and spins slowly, so the plume turns over rather than repeating one billow.
//!
//! **At night unlit smoke is nearly invisible, and that is right:** smoke scatters the light
//! that falls on it and emits none, so with only the moon on it it shows as a faint veil against
//! the sky. Lit from below by a fire (`fire`'s own smoke, or a fire under a `smoke`) it reads.
//! A game that must see smoke at night anyway raises `night`: an unlit veil of the same puffs at
//! that fraction of their opacity and a quarter of their colour (the game's choice, not physics;
//! it doubles the particles).
//!
//! **Each puff is its own shape**: one of sixteen billows (`billow`, a function), turned at any
//! angle and of its own size, so a plume is not one stamp repeated.
//!
//! **Steam** is its own entry: water droplets condensing as hot vapour meets cold air, so it is
//! white, thin and fibrous (`wisp`: threads of vapour, not a ball), rises fast and dissolves
//! within about one and a half seconds as the droplets evaporate again: not smoke recoloured.

use super::template;
use crate::args::{hex, hex_of};
use crate::compose::{Ctx, Made};
use crate::edit::{self, Notes};
use crate::table::{num, Entry, Kind, Nature, Parts, Role, Source, Unit};
use specula_core::Json;

pub(crate) const ENTRIES: &[Entry] = &[
Entry {
    name: "smoke",
    family: "smoke",
    about: "A rising plume of soft, lit puffs that widen, turn over and thin to nothing; white steam to black oily smoke by darkness",
    kind: Kind::Loop,
    args: &[
        num(Nature::Look, "rate", "puffs a second", Unit::PerSecond, 7.0, 0.5, 40.0),
        num(Nature::Look, "darkness", "0 white steam, 0.5 grey smoke, 1 black oily smoke", Unit::Ratio, 0.5, 0.0, 1.0),
        num(Nature::Physical, "rise", "how fast it rises", Unit::MetresPerSecond, 0.4, 0.0, 3.0).means(Source::Unsourced),
        num(Nature::Physical, "spread", "how wide a puff grows", Unit::Metres, 1.5, 0.2, 10.0).means(Source::Unsourced),
        num(Nature::Look, "night", "how much it shows with no light on it (0: only by the light that falls on it, as smoke is; a game that must see smoke at night raises it: an unlit veil, up to twice the particles)", Unit::Ratio, 0.0, 0.0, 1.0)
            .src(Source::Own("0: only by the light that falls on it, as smoke is; a game that must see smoke at night raises it (smoke.rs)"), Source::Unsourced),
    ],
    roles: &[Role { name: "body", default: "#5a5e64", source: Source::Unsourced }, Role { name: "tail", default: "#4a4e56", source: Source::Unsourced }],
    parts: Parts { particles: true, light: false, decal: false, sound: false, behaviour: false },
    behaviour: None,
    constants: &[],
    owed: &[],
    builtin: true,
    flashes_by_design: false,
    make,
},
Entry {
    name: "steam",
    family: "smoke",
    about: "White vapour that rises fast from a hot source, brightens as it condenses and dissolves within a couple of seconds",
    kind: Kind::Loop,
    args: &[
        num(Nature::Look, "rate", "puffs a second", Unit::PerSecond, 10.0, 1.0, 40.0),
        num(Nature::Physical, "rise", "how fast it leaves the source", Unit::MetresPerSecond, 1.4, 0.2, 5.0).means(Source::Unsourced),
        num(Nature::Physical, "radius", "radius of the source", Unit::Metres, 0.1, 0.02, 2.0).means(Source::Unsourced),
    ],
    roles: &[Role { name: "vapour", default: "#f4f6f8", source: Source::Unsourced }],
    parts: Parts { particles: true, light: false, decal: false, sound: false, behaviour: false },
    behaviour: None,
    constants: &[],
    owed: &[],
    builtin: false,
    flashes_by_design: false,
    make: steam,
}];

/// Steam (see the module's notes): fast at the source and slowed by drag, growing as it mixes;
/// clear at birth (vapour is invisible until it condenses), brightest a little above the source,
/// gone in about two seconds.
///
/// **Its eddies are carried, not shaken.** A plume's turbulence is advected with it (Taylor's
/// frozen-turbulence hypothesis: an eddy changes over its own turnover time, which is longer than
/// the time the flow takes to carry it past a point), so the curl field a puff swirls in changes
/// slowly where it is: its temporal speed is 0.3, against a puff's rise of 1.4 to 2.2 m/s, and its
/// strength (0.45 m/s, about a quarter of the rise, the order of a jet's turbulent fluctuation)
/// is what it was. At a speed of 1.0 the field turned over under each puff about once a second,
/// so puffs swung back and forth across the same place: the measured flash check counted 8
/// flashes a second over 3.0% to 3.7% of the view at all eight seeds (the engine's own estimate
/// of the speed, held by that check, not a measured constant).
fn steam(ctx: &Ctx) -> Made {
    let a = ctx.args;
    let mut notes = Notes::default();
    let v = ctx.role("vapour");
    let mut j = template(&format!(
        r##"{{"description": "Effectus steam: white vapour rising fast, brightening as it condenses, dissolving.",
  "emitters": [
    {{"name": "steam", "rate": 10, "lifetime": [0.9, 1.7], "shape": {{"kind": "disc", "radius": 0.1}}, "direction": [0, 1, 0], "spread_deg": 10,
     "speed": [1.4, 2.2], "gravity": [0, 0.6, 0], "drag": 1.6, "noise": {{"strength": 0.45, "frequency": 1.6, "speed": 0.3}},
     "size": [[0, 0.14], [0.4, 0.5], [1, 0.85]], "size_random": [0.7, 1.35], "color": "{v}",
     "alpha": [[0, 0], [0.15, 0.32], [0.4, 0.4], [0.7, 0.15], [1, 0]], "emissive": 1.15, "rotation_deg": [-25, 25], "spin_deg": [-20, 20],
     "texture": "wisp", "flipbook": {{"cols": 4, "rows": 4, "fps": 0, "random_start": true}}, "blend": "alpha", "soft": 0.2, "lit": true, "priority": 0.5}}
  ]}}"##
    ));
    let e = edit::emitter(&mut j, "steam").expect("steam's emitter");
    if let Some(r) = a.changed("rate") {
        edit::scale(e, "rate", r / 10.0, 0.0, 2000.0, "rate /s", &mut notes);
    }
    if let Some(r) = a.changed("rise") {
        edit::scale(e, "speed", r / 1.4, 0.0, 100.0, "speed m/s", &mut notes);
    }
    if let Some(r) = a.changed("radius") {
        let k = r / 0.1;
        if let Some(sh) = edit::field(e, "shape") {
            edit::scale(sh, "radius", k, 0.0, 100.0, "spawn shape m", &mut notes);
        }
        edit::scale(e, "size", k.sqrt(), 0.0, 50.0, "particle size m", &mut notes);
    }
    let mut made = Made::of(j);
    made.notes = notes;
    made
}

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
    {{"name": "smoke", "rate": 7, "lifetime": [7, 9.5], "shape": {{"kind": "disc", "radius": 0.15}}, "spread_deg": 10,
     "speed": [0.3, 0.5], "gravity": [0, 0.1, 0], "drag": 0.25, "noise": {{"strength": 0.3, "frequency": 0.35, "speed": 0.2}},
     "size": [[0, 0.3], [0.2, 0.9], [0.6, 2.0], [1, 3.0]], "size_random": [0.6, 1.45], "color": [[0, "{body}"], [1, "{tail}"]],
     "alpha": [[0, 0], [0.08, 0.55], [0.3, 0.34], [0.7, 0.13], [1, 0]], "emissive": 1, "rotation_deg": [0, 360], "spin_deg": [-14, 14],
     "texture": "billow", "flipbook": {{"cols": 4, "rows": 4, "fps": 0, "random_start": true}}, "blend": "alpha", "soft": 0.5, "lit": true, "priority": 0.5}}
  ]}}"##
    ));
    let rate = a.num("rate");
    let spread = a.num("spread");
    let night = a.num("night");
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
    // A large plume's puffs would outlive the format's longest life (`size` lengthens times by
    // its square root): held there, as many fewer would be alive at once, and each large puff's
    // coming and going would step the frame's darkness. So they live as long as the format allows
    // and come as much faster, the same number alive: the plume is as dense but only 1/`over` of
    // its Froude height (`over` is 9.5 sqrt(size) / 10: 3 at size 10, so a third as tall).
    let over = (9.5 * a.num("size").sqrt() / f64::from(specula_scintilla::effect::MAX_LIFETIME)).max(1.0);
    if over > 1.0 {
        edit::scale(e, "lifetime", 1.0 / over, 0.01, 100.0, "lifetime s", &mut notes);
        edit::scale(e, "rate", over, 0.0, 2000.0, "rate /s", &mut notes);
    }
    // Entrainment: a wider or a denser plume is thinner per puff, so a plume's opacity stays
    // about what one puff's is (and its fill within the frame's budget).
    let thin = (1.5 / spread).min(1.0).sqrt() * (7.0 / rate).min(1.0).sqrt().max(0.35);
    if thin < 1.0 {
        edit::scale(e, "alpha", thin, 0.0, 1.0, "alpha", &mut notes);
    }
    if night > 0.0 {
        // A veil of its own grey that no light needs to show: the same puffs, unlit, at `night`
        // of their opacity and a quarter of their colour (what a dark-adapted eye makes of smoke
        // against a night sky). Physically smoke emits nothing; this is the game's choice. Below
        // a quarter it is fewer puffs, not fainter ones, so its cost grows from none with it.
        let mut veil = e.clone();
        veil.set("name", Json::from("veil"));
        veil.set("lit", Json::from(false));
        let ramp = (night / 0.25).min(1.0);
        edit::scale(&mut veil, "rate", ramp, 0.0, 2000.0, "rate /s", &mut notes);
        edit::scale(&mut veil, "alpha", night / ramp, 0.0, 1.0, "alpha", &mut notes);
        let grey = hex_of(hex(&body).unwrap_or([0.35; 3]).map(|x| x * 0.25));
        veil.set("color", Json::from(grey));
        veil.set("priority", Json::from(0.4));
        edit::emitters(&mut j).push(veil);
    }
    let mut made = Made::of(j);
    made.notes = notes;
    made
}
