//! Explosion: a flash, a fireball that swells and chars from the outside in, sparks and debris
//! thrown out, dust racing along the ground, a cap of smoke rising after, a scorch and a boom.
//!
//! The model, and its timescales (at the default radius, 2 m):
//! - **The pressure front** (tens of milliseconds): the flash, which is light and not a solid:
//!   a small white-hot core lifted off the ground by the expanding gas, so bright that the
//!   frame's bloom spreads it into glare (its texture, `glare`, falls off as 1/r^2 and has no
//!   edge), gone in a tenth of a second; and a light thrown on the ground and on what stands near
//!   (40 at 1.2 m up, dimming over 0.6 s: the fireball's own glow after the flash). And the dust
//!   it lifts off the ground, thrown
//!   outward along it and held back by drag within about the fireball's radius (a ring of dust
//!   racing out, until the particle system has flat rings).
//! - **The fireball** (a few tenths of a second): hot gas thrown out radially and stopped by
//!   drag within about its radius, buoyant, cooling by Newton's law ([`crate::heat`]) from
//!   white-yellow through orange to red; around it a shell of burning gas that chars to soot
//!   while the core still burns, so it darkens from the outside in. **The shell is the smoke's
//!   first second**: the smoke is born round the fireball as it swells, burning (the shell's heat
//!   ramp over its first 0.15 of life), and is the soot that rises after; one dark layer that
//!   comes in under the fading fire and only thins, where a shell of its own faded out as the
//!   smoke faded in over the same pixels (a rise and a fall again).
//! - **The smoke** (seconds): a cap of soot that rises buoyantly, spreads as it entrains air and
//!   thins (its opacity falls as it grows).
//! - **Ballistic bodies**: sparks (hot, cooling, streaked by their speed, sliding when they
//!   land, held back within about one and a half radii) and debris (hot when thrown, cooling to
//!   stone, landing within about one and a half radii and lying on the ground).
//!
//! - **A larger blast is not a brighter one**: a fireball's surface is as hot at any size, and a
//!   large one is optically thick, so above the natural radius the fireball is drawn more as
//!   cover than as added glow (its additive share falls as 1/sqrt(s)): a 30 m blast is a
//!   fireball, not a white sphere.
//! - **The scorch** (`burn`, a function: a re-lit decal whose colour is the ground's new albedo,
//!   a warm char that is dark but never black, flecked and ringed with pale ash that catches
//!   whatever light falls on it, rays of soot of uneven length, angle and width, some forked and
//!   broken, an outline lobed and off round): one of four drawn variants, mirrored or not, picked
//!   per play from the instance's seed (`DecalVariants`), so two scorches differ; it darkens in
//!   as the fireball burns and stays `scorch_s` seconds, then fades over a third of that (up to
//!   an hour). For its first seconds coals glow at its centre (particles, fading as they cool).
//! - **One flash, at any size**: the onset is one rise of light to its peak and one smooth fall
//!   (the fireball cools, the light dims over 0.6 s); every large part's own colours are held out
//!   of the photosensitivity rule's saturated red (the composition's hold, on the library's own
//!   colours only: a colour the caller gives is drawn as given), so the measure counts at most one
//!   flash for a blast at every radius and size and leaves room for two more in the same second.
//!   **And under the measured check** (`specula_scintilla::pictura`, the eye 3 m from the centre),
//!   at every seed up to the natural radius: what is large stays out of the eye's reach and its
//!   fill under the frame's cap there (four screens; past it the frame thins particles by their
//!   hash, and a dark puff dropped and restored from frame to frame is a flash over the whole of
//!   it), and what is dark comes in once and thins once. Larger blasts put the eye inside them,
//!   and the window's watch is what sees those.
//!
//! Sudden and heavy: everything starts within 0.03 s, and the tail is seconds.

use crate::args::{hex, hex_of};
use crate::heat::{self, Cooling};
use crate::compose::{Ctx, Made};
use crate::edit::{self, Notes};
use crate::table::{count, flag, num, Behaviour, Entry, Kind, Nature, Parts, Role, Source, Unit, BOOL_RANGE};
use specula_core::{dmath, Json};
use specula_scintilla::effect::TextureRef;
use specula_scintilla::{DecalMode, DecalSpec};

pub(crate) const ENTRIES: &[Entry] = &[Entry {
    name: "explosion",
    family: "explosion",
    about: "A blast: fireball and flash, sparks and debris thrown out, a shock ring, smoke rising after, a scorch on the ground and a boom",
    kind: Kind::Oneshot,
    args: &[
        num(Nature::Physical, "radius", "how far the fireball reaches", Unit::Metres, 2.0, 0.2, 30.0).means(Source::Unsourced),
        num(Nature::Look, "smoke", "how much smoke rises after", Unit::Ratio, 0.6, 0.0, 1.0),
        count(Nature::Look, "debris", "pieces thrown out", 24.0, 0.0, 200.0),
        num(Nature::Look, "fireball", "how much fire there is in it", Unit::Ratio, 1.0, 0.0, 1.0),
        flag(Nature::Choice, "shockwave", "dust thrown out along the ground by the blast", true),
        flag(Nature::Choice, "scorch", "a scorch mark on the ground", true),
        num(Nature::Look, "scorch_s", "seconds the scorch stays before it fades over a third of that (up to an hour)", Unit::Seconds, 30.0, 1.0, 3600.0),
        flag(Nature::Choice, "blast", "also start Elementa's blast (named, not run until stage 9)", false).src(Source::Own("an entry never starts a behaviour unless asked (table.rs, Behaviour)"), BOOL_RANGE),
    ],
    roles: &[
        Role { name: "core", default: "#fff4d8", source: Source::Unsourced },
        Role { name: "flame", default: "#ffb347", source: Source::Unsourced },
        Role { name: "ember", default: "#e2801c", source: Source::Unsourced },
        Role { name: "char", default: "#5a2a18", source: Source::Unsourced },
        Role { name: "cloud", default: "#4a4542", source: Source::Unsourced },
        Role { name: "soot", default: "#221c1a", source: Source::Unsourced },
        Role { name: "rubble", default: "#3e3632", source: Source::Unsourced },
        Role { name: "dust", default: "#8a8072", source: Source::Unsourced },
    ],
    parts: Parts { particles: true, light: true, decal: true, sound: true, behaviour: true },
    behaviour: Some(Behaviour { name: "blast", arg: "blast" }),
    constants: &[],
    owed: &[],
    builtin: false,
    flashes_by_design: false,
    make,
}];

/// The natural radius the template is written at.
const RADIUS: f64 = 2.0;

/// The heat ramps of the fireball (core, flame, ember), the charring shell (flame, char, soot),
/// the sparks (white, core, flame, ember) and the debris (flame cooling to rubble).
fn ramps(ctx: &Ctx) -> [Json; 4] {
    let s = |t: f32, r: &str| ctx.stop(t, r);
    let fireball = heat::curve_of(&[s(1.0, "core"), s(0.75, "flame"), s(0.45, "ember")], Cooling { k: 1.4, ambient: 0.35, power: 0.8 }, 6);
    let shell = heat::curve_of(&[s(1.0, "flame"), s(0.7, "ember"), s(0.45, "char"), s(0.25, "soot")], Cooling { k: 3.0, ambient: 0.15, power: 0.0 }, 7);
    let sparks = heat::curve_of(&[(1.0, "#ffffff", "#ffffff"), s(0.8, "core"), s(0.55, "flame"), s(0.35, "ember")], Cooling { k: 1.8, ambient: 0.2, power: 0.6 }, 6);
    let debris = heat::curve_of(&[s(1.0, "flame"), s(0.6, "ember"), s(0.3, "rubble")], Cooling { k: 12.0, ambient: 0.0, power: 0.0 }, 6);
    [fireball, shell, sparks, debris]
}

fn template(ctx: &Ctx) -> Json {
    let [fireball, shell, sparks, debris] = ramps(ctx);
    super::template(&format!(
        r##"{{"description": "Effectus explosion: flash, fireball and charring shell, sparks, debris, ground dust and a rising cap of smoke.",
  "emitters": [
    {{"name": "flash", "bursts": [{{"time": 0, "count": 1}}], "lifetime": 0.1, "direction": [0, 1, 0], "speed": 14, "drag": 30,
     "size": [[0, 1.0], [1, 1.8]], "color": "{core}", "alpha": [[0, 1], [0.3, 0.7], [1, 0]], "emissive": 30, "texture": "glare",
     "blend": "additive", "soft": 0.1, "priority": 5}},
    {{"name": "fireball", "bursts": [{{"time": 0, "count": 12}}], "lifetime": [0.35, 0.65], "shape": {{"kind": "sphere", "radius": 0.35}},
     "direction": "radial", "speed": [3, 7], "drag": 5, "gravity": [0, 1.5, 0], "noise": {{"strength": 0.3, "frequency": 0.8, "speed": 0.8}},
     "size": [[0, 0.6], [0.2, 1.3], [1, 1.1]], "size_random": [0.8, 1.2], "color": {fireball},
     "alpha": [[0, 1], [0.5, 0.9], [1, 0]], "emissive": 2.6, "rotation_deg": [0, 360], "spin_deg": [-60, 60], "texture": "billow",
     "flipbook": {{"cols": 4, "rows": 4, "fps": 0, "random_start": true}}, "blend": "additive", "soft": 0.4, "priority": 4}},
    {{"name": "sparks", "bursts": [{{"time": 0, "count": 50}}], "lifetime": [0.6, 1.4], "shape": {{"kind": "sphere", "radius": 0.3}},
     "direction": "radial", "speed": [6, 12], "drag": 3.5, "gravity": [0, -9.8, 0], "size": [[0, 0.06], [1, 0.03]], "color": {sparks},
     "alpha": [[0, 1], [0.8, 1], [1, 0]], "emissive": 6, "texture": "streak", "stretch": 0.035, "blend": "additive",
     "collide": {{"ground": true, "mode": "slide"}}, "priority": 3}},
    {{"name": "debris", "bursts": [{{"time": 0, "count": 24}}], "lifetime": [1.4, 2.2], "shape": {{"kind": "sphere", "radius": 0.4}},
     "direction": [0, 1, 0], "spread_deg": 50, "speed": [2.5, 5.5], "gravity": [0, -9.8, 0], "drag": 0.2, "size": 0.1, "size_random": [0.4, 1.2],
     "color": {debris}, "alpha": [[0, 1], [0.85, 1], [1, 0]], "emissive": 2.2, "rotation_deg": [0, 360], "spin_deg": [-270, 270],
     "texture": "shard", "flipbook": {{"cols": 4, "rows": 4, "fps": 0, "random_start": true}}, "blend": "alpha", "collide": {{"ground": true, "mode": "stick"}}, "priority": 2}},
    {{"name": "skirt", "bursts": [{{"time": 0.02, "count": 18}}], "lifetime": [0.9, 1.6], "shape": {{"kind": "disc", "radius": 0.6}},
     "direction": "radial", "speed": [8, 12], "drag": 8, "gravity": [0, 0.3, 0], "size": [[0, 0.4], [1, 1.0]], "size_random": [0.8, 1.2],
     "color": "{dust}", "alpha": [[0, 0], [0.05, 0.45], [1, 0]], "emissive": 1, "rotation_deg": [0, 360], "spin_deg": [-30, 30], "texture": "billow",
     "flipbook": {{"cols": 4, "rows": 4, "fps": 0, "random_start": true}}, "blend": "alpha", "soft": 0.3, "lit": true, "priority": 2}},
    {{"name": "smoke", "bursts": [{{"time": 0.03, "count": 12}}], "lifetime": [4.5, 7], "shape": {{"kind": "sphere", "radius": 1.0}},
     "direction": [0, 1, 0], "spread_deg": 70, "speed": [0.2, 0.9], "drag": 0.9, "gravity": [0, 1.1, 0],
     "noise": {{"strength": 0.25, "frequency": 0.4, "speed": 0.3}}, "size": [[0, 1.0], [0.5, 2.2], [1, 2.8]], "size_random": [0.7, 1.3],
     "color": {smoke}, "alpha": [[0, 0], [0.02, 0.9], [0.15, 0.75], [0.5, 0.35], [1, 0]], "emissive": 1, "rotation_deg": [0, 360],
     "spin_deg": [-15, 15], "texture": "billow", "flipbook": {{"cols": 4, "rows": 4, "fps": 0, "random_start": true}}, "blend": "alpha", "soft": 0.6, "lit": true, "priority": 1}}
  ],
  "light": {{"color": "{flash}", "intensity": 40, "range": 16, "offset": [0, 1.2, 0], "duration": 0.6}}}}"##,
        core = ctx.role("core"),
        flash = hex_of({
            let (c, f) = (hex(ctx.role("core")).unwrap_or([1.0; 3]), hex(ctx.role("flame")).unwrap_or([1.0; 3]));
            [0.5 * (c[0] + f[0]), 0.5 * (c[1] + f[1]), 0.5 * (c[2] + f[2])]
        }),
        dust = ctx.role("dust"),
        smoke = smoke_colour(ctx, Some(&shell)),
    ))
}

/// The share of the smoke's life its burning shell takes (about its first second at the defaults).
const SHELL: f64 = 0.15;

/// The smoke's colour over its life. With `shell`, the burning shell's heat ramp (flame through
/// ember and char to soot) over its first [`SHELL`] of it, then the cloud by twice that, thinning to
/// its haze: the charring shell **is** the smoke's first second, one dark layer that comes in under
/// the fading fireball and only thins after. Without (no fireball), the cloud from the start.
fn smoke_colour(ctx: &Ctx, shell: Option<&Json>) -> Json {
    let cloud = ctx.role("cloud");
    let haze = hex_of(hex(cloud).unwrap_or([0.29, 0.27, 0.26]).map(|x| (x * 1.25).min(1.0)));
    let mut keys: Vec<Json> = Vec::new();
    let ramp = shell.map(|s| s.get("keys").unwrap_or(s)).and_then(Json::as_array);
    if let Some(ramp) = ramp {
        for k in ramp {
            let Some([t, c]) = k.as_array().and_then(|p| <&[Json; 2]>::try_from(p).ok()) else { continue };
            let Some(t) = t.as_f64() else { continue };
            keys.push(Json::arr([Json::from(dmath::round_f64(t * SHELL * 1000.0) / 1000.0), c.clone()]));
        }
        keys.push(Json::arr([Json::from(2.0 * SHELL), Json::from(cloud)]));
    } else {
        keys.push(Json::arr([Json::from(0.0), Json::from(cloud)]));
    }
    keys.push(Json::arr([Json::from(1.0), Json::from(haze.as_str())]));
    Json::arr(keys)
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
            drop(&mut j, "flash");
            // No fire, no burning shell: the smoke is the cloud from the start.
            if let Some(e) = edit::emitter(&mut j, "smoke") {
                e.set("color", smoke_colour(ctx, None));
            }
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
    if a.flag("scorch") {
        // The burn's first seconds: coals glowing in the scorched ground at its centre, fading
        // as they cool (the decal holds the char; a glow that dies has to be particles).
        let glow = heat::curve_of(&[ctx.stop(1.0, "flame"), ctx.stop(0.6, "ember"), ctx.stop(0.3, "char")], Cooling { k: 1.6, ambient: 0.2, power: 1.0 }, 5);
        edit::emitters(&mut j).push(super::template(&format!(
            r##"{{"name": "coals", "bursts": [{{"time": 0.12, "count": 7}}], "lifetime": [1.8, 3.4], "shape": {{"kind": "disc", "radius": 0.55}}, "speed": 0,
              "size": [[0, 0.45], [1, 0.3]], "size_random": [0.6, 1.4], "color": {glow}, "alpha": [[0, 0], [0.12, 0.85], [0.5, 0.5], [1, 0]],
              "emissive": 1.8, "texture": "soft", "blend": "additive", "soft": 0.25, "priority": 2}}"##
        )));
    }
    let s = radius / RADIUS;
    if a.changed("radius").is_some() {
        edit::froude(&mut j, s, &mut notes);
        // A larger blast throws more fire, sparks and smoke, not only larger ones (debris is
        // counted by its own argument).
        edit::counts(&mut j, s.sqrt().clamp(0.5, 3.0), Some(&["fireball", "sparks", "smoke", "skirt"]), &mut notes);
        if s > 1.0 {
            // Optically thick: a larger fireball covers more than it adds (see the notes).
            if let Some(e) = edit::emitter(&mut j, "fireball") {
                e.set("blend", Json::from(dmath::round_f64(1000.0 / s.sqrt()) / 1000.0));
            }
            // Glare is the eye's and the lens's answer to a point too bright to see, not the
            // fireball's size: past the natural radius it grows as the square root of it, so a
            // 30 m blast is not a 30 m white disc standing on the ground.
            if let Some(e) = edit::emitter(&mut j, "flash") {
                edit::scale(e, "size", 1.0 / s.sqrt(), 0.0, 50.0, "particle size m", &mut notes);
            }
            // Its smoke and dust are more, larger puffs, each thinner (what is seen of a large
            // cloud is its outline and veil): opacity as 1/√s.
            for n in ["smoke", "skirt"] {
                if let Some(e) = edit::emitter(&mut j, n) {
                    edit::scale(e, "alpha", 1.0 / s.sqrt(), 0.0, 1.0, "alpha", &mut notes);
                }
            }
        }
    }
    // The light follows the blast's size, `radius` and `size` as one scale S: its intensity as
    // the fireball's glowing area (S²) up to the natural radius and as S above it (a compromise,
    // said: the engine's light is not in daylight's units, and the full law would white out a
    // yard around a large blast), its reach where it falls to the same fraction at any size
    // (r ∝ √I), and the flash's brightness with it below the natural radius.
    let big = s * a.num("size");
    let law = if big <= 1.0 { big * big } else { big };
    let f = a.num("fireball");
    if let Some(l) = edit::field(&mut j, "light") {
        let i = 40.0 * law * if f < 1.0 { 0.25 + 0.75 * f } else { 1.0 };
        l.set("intensity", Json::from(dmath::round_f64(i.clamp(0.001, 1000.0) * 1000.0) / 1000.0));
        let range = (16.0 * (i / 40.0).sqrt()).clamp(0.3, 100.0) / a.num("size");
        l.set("range", Json::from(dmath::round_f64(range.max(0.01) * 1000.0) / 1000.0));
    }
    if big < 1.0 {
        if let Some(e) = edit::emitter(&mut j, "flash") {
            edit::scale(e, "emissive", big.sqrt(), 0.0, 100.0, "emissive", &mut notes);
        }
    }
    let debris = a.num("debris");
    let seed = a.num("seed") as u64;
    let mut made = Made::of(j);
    made.notes = notes;
    if a.flag("scorch") {
        let w = (2.4 * radius) as f32;
        let stays = a.num("scorch_s") as f32;
        // Re-lit, not multiplied: char and ash are an albedo the frame's sun, sky and lights
        // fall on, so at night the mark is a grey, broken patch and not a black hole. One of
        // four drawn marks, mirrored or not, picked per play from the instance's seed.
        made.decal = Some(DecalSpec {
            texture: TextureRef::Builtin("burn"),
            size: [w, (0.75 * radius).max(0.5) as f32, w],
            mode: DecalMode::Lit,
            color: [1.0; 3],
            roughness: 1.0,
            specular: 0.0,
            opacity: 0.95,
            uv: [0.0, 0.0, 1.0, 1.0],
            life: Some(stays * 4.0 / 3.0),
            fade_in: 0.3,
            fade_out: stays / 3.0,
            ..DecalSpec::default()
        });
        made.decal_variants = Some(crate::compose::DecalVariants { cols: 2, rows: 2, mirror: true });
    }
    made.shake = Some((0.12 * (radius / RADIUS).sqrt()) as f32);
    made.sound = Some(Box::new(move |scale| crate::sound::explosion(radius * scale, debris, seed)));
    made
}

