//! Explosion: a flash, a fireball that swells and chars from the outside in, sparks and debris
//! thrown out, dust racing along the ground, a cap of smoke rising after, a scorch and a boom.
//!
//! The model, and its timescales (at the default radius, 2 m):
//! - **The pressure front** (tens of milliseconds): the flash (a light dimming over half a
//!   second, and a white bloom gone in 0.12 s) and the dust it lifts off the ground, thrown
//!   outward along it and held back by drag (a ring of dust racing out, until the particle
//!   system has flat rings).
//! - **The fireball** (a few tenths of a second): hot gas thrown out radially and stopped by
//!   drag within about its radius, buoyant, cooling by Newton's law ([`crate::heat`]) from
//!   white-yellow through orange to red; around it a shell of burning gas that chars to soot
//!   while the core still burns, so it darkens from the outside in.
//! - **The smoke** (seconds): a cap of soot that rises buoyantly, spreads as it entrains air and
//!   thins (its opacity falls as it grows).
//! - **Ballistic bodies**: sparks (hot, cooling, streaked by their speed, sliding when they
//!   land) and debris (hot when thrown, cooling to stone, landing and lying on the ground).
//!
//! Sudden and heavy: everything starts within 0.03 s, and the tail is seconds.

use crate::args::{hex, hex_of};
use crate::heat::{self, Cooling};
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
        flag("shockwave", "dust thrown out along the ground by the blast", true),
        flag("scorch", "a scorch mark on the ground", true),
        flag("blast", "also start Elementa's blast (named, not run until stage 9)", false),
    ],
    roles: &[
        Role { name: "core", default: "#fff4d8" },
        Role { name: "flame", default: "#ffb347" },
        Role { name: "ember", default: "#e2541c" },
        Role { name: "char", default: "#5a2a18" },
        Role { name: "cloud", default: "#4a4542" },
        Role { name: "soot", default: "#221c1a" },
        Role { name: "rubble", default: "#3e3632" },
        Role { name: "dust", default: "#8a8072" },
    ],
    parts: Parts { particles: true, light: true, decal: true, sound: true, behaviour: true },
    behaviour: Some(Behaviour { name: "blast", arg: "blast" }),
    builtin: false,
    make,
}];

/// The natural radius the template is written at.
const RADIUS: f64 = 2.0;

/// The heat ramps of the fireball (core, flame, ember), the charring shell (flame, char, soot),
/// the sparks (white, core, flame, ember) and the debris (flame cooling to rubble).
fn ramps(ctx: &Ctx) -> [Json; 4] {
    let (core, flame, ember, chr, soot, rubble) = (ctx.role("core"), ctx.role("flame"), ctx.role("ember"), ctx.role("char"), ctx.role("soot"), ctx.role("rubble"));
    let fireball = heat::curve(&[(1.0, core), (0.75, flame), (0.45, ember)], Cooling { k: 1.4, ambient: 0.35, power: 0.8 }, 6);
    let shell = heat::curve(&[(1.0, flame), (0.7, ember), (0.45, chr), (0.25, soot)], Cooling { k: 3.0, ambient: 0.15, power: 0.0 }, 7);
    let sparks = heat::curve(&[(1.0, "#ffffff"), (0.8, core), (0.55, flame), (0.35, ember)], Cooling { k: 1.8, ambient: 0.2, power: 0.6 }, 6);
    let debris = heat::curve(&[(1.0, flame), (0.6, ember), (0.3, rubble)], Cooling { k: 12.0, ambient: 0.0, power: 0.0 }, 6);
    [fireball, shell, sparks, debris]
}

fn template(ctx: &Ctx) -> Json {
    let [fireball, shell, sparks, debris] = ramps(ctx);
    super::template(&format!(
        r##"{{"description": "Effectus explosion: flash, fireball and charring shell, sparks, debris, ground dust and a rising cap of smoke.",
  "emitters": [
    {{"name": "flash", "bursts": [{{"time": 0, "count": 1}}], "lifetime": 0.12, "size": [[0, 2.0], [1, 3.0]], "color": "{core}",
     "alpha": [[0, 0.8], [1, 0]], "emissive": 2.5, "texture": "soft", "blend": "additive", "soft": 0.6, "priority": 5}},
    {{"name": "fireball", "bursts": [{{"time": 0, "count": 12}}], "lifetime": [0.35, 0.65], "shape": {{"kind": "sphere", "radius": 0.35}},
     "direction": "radial", "speed": [3, 7], "drag": 5, "gravity": [0, 1.5, 0], "noise": {{"strength": 0.3, "frequency": 0.8, "speed": 0.8}},
     "size": [[0, 0.6], [0.2, 1.3], [1, 1.1]], "size_random": [0.8, 1.2], "color": {fireball},
     "alpha": [[0, 1], [0.5, 0.9], [1, 0]], "emissive": 2.6, "rotation_deg": [0, 360], "spin_deg": [-60, 60], "texture": "puff",
     "flipbook": {{"cols": 4, "rows": 4, "over_life": true}}, "blend": "additive", "soft": 0.4, "priority": 4}},
    {{"name": "char", "bursts": [{{"time": 0.03, "count": 12}}], "lifetime": [0.8, 1.4], "shape": {{"kind": "sphere", "radius": 0.6}},
     "direction": "radial", "speed": [2.5, 5.5], "drag": 4.5, "gravity": [0, 1.4, 0], "noise": {{"strength": 0.3, "frequency": 0.7, "speed": 0.6}},
     "size": [[0, 0.7], [0.25, 1.2], [1, 1.5]], "size_random": [0.8, 1.2], "color": {shell},
     "alpha": [[0, 0], [0.06, 0.95], [0.6, 0.8], [1, 0]], "emissive": 1.8, "rotation_deg": [0, 360], "spin_deg": [-40, 40], "texture": "puff",
     "flipbook": {{"cols": 4, "rows": 4, "over_life": true}}, "blend": "alpha", "soft": 0.4, "priority": 4}},
    {{"name": "sparks", "bursts": [{{"time": 0, "count": 50}}], "lifetime": [0.6, 1.4], "shape": {{"kind": "sphere", "radius": 0.3}},
     "direction": "radial", "speed": [6, 12], "drag": 1.8, "gravity": [0, -9.8, 0], "size": [[0, 0.06], [1, 0.03]], "color": {sparks},
     "alpha": [[0, 1], [0.8, 1], [1, 0]], "emissive": 6, "texture": "streak", "stretch": 0.035, "blend": "additive",
     "collide": {{"ground": true, "mode": "slide"}}, "priority": 3}},
    {{"name": "debris", "bursts": [{{"time": 0, "count": 24}}], "lifetime": [1.4, 2.2], "shape": {{"kind": "sphere", "radius": 0.4}},
     "direction": [0, 1, 0], "spread_deg": 65, "speed": [4, 9], "gravity": [0, -9.8, 0], "drag": 0.2, "size": 0.18, "size_random": [0.5, 1.6],
     "color": {debris}, "alpha": [[0, 1], [0.85, 1], [1, 0]], "emissive": 2.2, "rotation_deg": [0, 360], "spin_deg": [-540, 540],
     "texture": "chunk", "blend": "alpha", "collide": {{"ground": true, "mode": "stick"}}, "priority": 2}},
    {{"name": "skirt", "bursts": [{{"time": 0.02, "count": 18}}], "lifetime": [0.9, 1.6], "shape": {{"kind": "disc", "radius": 0.6}},
     "direction": "radial", "speed": [8, 12], "drag": 3.2, "gravity": [0, 0.3, 0], "size": [[0, 0.4], [1, 1.2]], "size_random": [0.8, 1.2],
     "color": "{dust}", "alpha": [[0, 0], [0.05, 0.6], [1, 0]], "emissive": 1, "rotation_deg": [0, 360], "spin_deg": [-30, 30], "texture": "puff",
     "flipbook": {{"cols": 4, "rows": 4, "over_life": true}}, "blend": "alpha", "soft": 0.3, "lit": true, "priority": 2}},
    {{"name": "smoke", "bursts": [{{"time": 0.15, "count": 12}}], "lifetime": [4.5, 7], "shape": {{"kind": "sphere", "radius": 1.0}},
     "direction": [0, 1, 0], "spread_deg": 70, "speed": [0.2, 0.9], "drag": 0.9, "gravity": [0, 1.1, 0],
     "noise": {{"strength": 0.25, "frequency": 0.4, "speed": 0.3}}, "size": [[0, 1.0], [0.5, 2.2], [1, 2.8]], "size_random": [0.8, 1.2],
     "color": [[0, "{cloud}"], [1, "{haze}"]], "alpha": [[0, 0], [0.08, 0.75], [0.5, 0.35], [1, 0]], "emissive": 1, "rotation_deg": [-30, 30],
     "spin_deg": [-15, 15], "texture": "puff", "flipbook": {{"cols": 4, "rows": 4, "over_life": true}}, "blend": "alpha", "soft": 0.6, "lit": true, "priority": 1}}
  ],
  "light": {{"color": "{flame}", "intensity": 30, "range": 16, "offset": [0, 1.2, 0], "duration": 0.5}}}}"##,
        core = ctx.role("core"),
        flame = ctx.role("flame"),
        dust = ctx.role("dust"),
        cloud = ctx.role("cloud"),
        haze = hex_of(hex(ctx.role("cloud")).unwrap_or([0.29, 0.27, 0.26]).map(|x| (x * 1.25).min(1.0))),
    ))
}

fn drop(j: &mut Json, name: &str) {
    edit::emitters(j).retain(|e| edit::name(e) != name);
}

fn make(ctx: &Ctx) -> Made {
    let a = ctx.args;
    let mut j = template(ctx);
    let mut notes = Notes::default();
    if let Some(f) = a.changed("fireball") {
        if f <= 0.0 {
            drop(&mut j, "fireball");
            drop(&mut j, "char");
            drop(&mut j, "flash");
            if let Some(l) = edit::field(&mut j, "light") {
                edit::scale(l, "intensity", 0.25, 0.0, 1000.0, "light intensity", &mut notes);
            }
        } else {
            edit::counts(&mut j, f, Some(&["fireball", "char"]), &mut notes);
            for n in ["fireball", "char"] {
                let e = edit::emitter(&mut j, n).expect("the fireball");
                edit::scale(e, "size", f.sqrt(), 0.0, 50.0, "particle size m", &mut notes);
            }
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
            let e = edit::emitter(&mut j, "smoke").expect("the smoke");
            edit::scale(e, "lifetime", (0.6 + s) / 1.2, 0.01, 10.0, "lifetime s", &mut notes);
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
        drop(&mut j, "skirt");
    }
    let radius = a.num("radius");
    if let Some(r) = a.changed("radius") {
        let s = r / RADIUS;
        edit::froude(&mut j, s, &mut notes);
        // A larger blast throws more fire, sparks and smoke, not only larger ones (debris is
        // counted by its own argument).
        edit::counts(&mut j, s.sqrt().clamp(0.5, 3.0), Some(&["fireball", "char", "sparks", "smoke", "skirt"]), &mut notes);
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
