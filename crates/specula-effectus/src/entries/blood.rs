//! Blood: a hit that draws blood (the owner, 2026-11-24: "Blood on hit with gore, yes"), and the
//! hit itself, which reads whether or not the project shows blood.
//!
//! The model, at the default radius (a blow to a body, 0.25 m):
//! - **The hit** (never gore: what a project with gore off, or unset, still sees): a hard white
//!   point of light at the blow for a twentieth of a second (the `glare` texture, no edge), a
//!   puff of dust and grit knocked off the struck surface, thrown back along the blow and falling,
//!   and a suggested camera shake. A hit landing, not a missing effect.
//! - **The spray** (gore): blood leaves the wound as a sheet thrown along the blow (the entity's
//!   +Z, a little up) and breaks into drops at once (a liquid sheet breaks into drops of about
//!   its thickness: Rayleigh-Plateau); the drops fly ballistically under gravity and drag, each
//!   drawn stretched along its velocity (the `drop` texture: a round head and a tail), the large
//!   ones slower and fewer, the fine ones faster and many; a little mist hangs and falls; a few
//!   dark chunks are thrown, land and lie. Drops die where they meet the ground.
//! - **The mark** (gore): what lands stays: a splatter drawn by a function (`splatter`: a stain
//!   where most of it fell, drops flung ahead stretched along their flight with a point at their
//!   front, fine spatter between), one of four variants mirrored or not by the seed, laid on the
//!   ground stretched along the blow, wet (lit, glossy), fading after a minute. Its box reaches
//!   1.5 m (times the size) above and below the hit, so a hit at a body's height marks the ground
//!   under it (and anything else facing up within that reach).
//!
//! **Which parts are gore** (for the project's gore setting): the emitters `spray`, `drops`,
//! `mist` and `chunks`, and the decal. The hit's parts (`flash`, `dust`, `grit`) play always.
//!
//! **What the particle system lacks for the real thing:** a mark born where a particle lands,
//! shaped by its velocity there (a decal per drop that dies on the ground, its length along the
//! drop's horizontal velocity, its size from the drop's): today one splatter is placed at the
//! hit, drawn as if every drop had landed where the throw says.

use super::template;
use crate::compose::{Ctx, Made};
use crate::edit::{self, Notes};
use crate::table::{num, Entry, Kind, Nature, Parts, Role, Source, Unit};
use specula_scintilla::effect::TextureRef;
use specula_scintilla::{DecalMode, DecalSpec};

pub(crate) const ENTRIES: &[Entry] = &[Entry {
    name: "blood_hit",
    family: "blood",
    about: "A hit that draws blood: a hard point of light and dust, blood thrown along the blow in falling drops, a few chunks, a wet splatter left on the ground (as the project's gore setting allows)",
    kind: Kind::Oneshot,
    args: &[
        num(Nature::Physical, "radius", "how big the hit is", Unit::Metres, 0.25, 0.05, 1.5).means(Source::Unsourced).src(Source::Own("a blow to a body (blood.rs)"), Source::Unsourced),
        num(Nature::Look, "amount", "how much blood is thrown", Unit::Ratio, 1.0, 0.0, 2.0),
        num(Nature::Look, "mark_s", "seconds the splatter stays before it fades over a third of that (up to an hour)", Unit::Seconds, 60.0, 1.0, 3600.0),
    ],
    roles: &[Role { name: "blood", default: "#7a0a0a", source: Source::Unsourced }, Role { name: "dark", default: "#3c0404", source: Source::Unsourced }, Role { name: "dust", default: "#9a948a", source: Source::Unsourced }],
    parts: Parts { particles: true, light: false, decal: true, sound: true, behaviour: false },
    behaviour: None,
    constants: &[],
    owed: &[],
    builtin: false,
    flashes_by_design: false,
    make,
}];

/// The radius the template is written at.
const RADIUS: f64 = 0.25;

fn make(ctx: &Ctx) -> Made {
    let a = ctx.args;
    let mut notes = Notes::default();
    let (blood, dark, dust) = (ctx.role("blood"), ctx.role("dark"), ctx.role("dust"));
    let mut j = template(&format!(
        r##"{{"description": "Effectus blood hit: a hard point of light and dust where it lands; blood thrown along the blow in drops that fall; chunks.",
  "emitters": [
    {{"name": "flash", "bursts": [{{"time": 0, "count": 1}}], "lifetime": 0.07, "size": [[0, 0.26], [1, 0.38]], "color": "#ffffff",
     "alpha": [[0, 1], [1, 0]], "emissive": 7, "texture": "glare", "blend": "additive", "soft": 0.02, "priority": 4}},
    {{"name": "dust", "bursts": [{{"time": 0.01, "count": 16}}], "lifetime": [0.45, 0.9], "shape": {{"kind": "sphere", "radius": 0.05}}, "direction": [0, 0.28, -0.96],
     "spread_deg": 75, "speed": [0.8, 1.8], "drag": 4.5, "gravity": [0, 0.2, 0], "size": [[0, 0.1], [1, 0.38]], "size_random": [0.7, 1.4], "color": "{dust}",
     "alpha": [[0, 0], [0.08, 0.65], [1, 0]], "emissive": 1, "rotation_deg": [0, 360], "texture": "billow", "flipbook": {{"cols": 4, "rows": 4, "fps": 0, "random_start": true}},
     "blend": "alpha", "lit": true, "soft": 0.1, "priority": 3}},
    {{"name": "grit", "bursts": [{{"time": 0, "count": 14}}], "lifetime": [0.35, 0.7], "shape": {{"kind": "sphere", "radius": 0.03}}, "direction": [0, 0.6, -0.8],
     "spread_deg": 65, "speed": [1.5, 3.4], "gravity": [0, -9.8, 0], "size": 0.022, "size_random": [0.5, 1.5], "color": "{dust}",
     "alpha": [[0, 1], [0.8, 1], [1, 0]], "emissive": 1, "rotation_deg": [0, 360], "spin_deg": [-720, 720], "texture": "shard",
     "flipbook": {{"cols": 4, "rows": 4, "fps": 0, "random_start": true}}, "blend": "alpha", "lit": true,
     "collide": {{"ground": true, "mode": "stick"}}, "priority": 2}},
    {{"name": "spray", "bursts": [{{"time": 0, "count": 26}}], "lifetime": [0.5, 0.9], "shape": {{"kind": "sphere", "radius": 0.03}}, "direction": [0, 0.28, 0.96],
     "spread_deg": 22, "speed": [1.8, 4.2], "gravity": [0, -9.8, 0], "drag": 0.6, "size": [[0, 0.036], [1, 0.03]], "size_random": [0.6, 1.5],
     "color": [[0, "{blood}"], [1, "{dark}"]], "alpha": [[0, 1], [0.9, 1], [1, 0]], "emissive": 1, "texture": "drop", "stretch": 0.005,
     "blend": "alpha", "lit": true, "collide": {{"ground": true, "mode": "kill"}}, "priority": 3}},
    {{"name": "drops", "bursts": [{{"time": 0, "count": 60}}], "lifetime": [0.4, 0.8], "shape": {{"kind": "sphere", "radius": 0.03}}, "direction": [0, 0.28, 0.96],
     "spread_deg": 32, "speed": [2.5, 5.5], "gravity": [0, -9.8, 0], "drag": 1.2, "size": 0.011, "size_random": [0.6, 1.4],
     "color": "{blood}", "alpha": [[0, 1], [0.9, 1], [1, 0]], "emissive": 1, "texture": "drop", "stretch": 0.004,
     "blend": "alpha", "lit": true, "collide": {{"ground": true, "mode": "kill"}}, "priority": 2}},
    {{"name": "mist", "bursts": [{{"time": 0, "count": 5}}], "lifetime": [0.35, 0.6], "shape": {{"kind": "sphere", "radius": 0.04}}, "direction": [0, 0.28, 0.96],
     "spread_deg": 30, "speed": [0.6, 1.4], "drag": 5, "gravity": [0, -0.6, 0], "size": [[0, 0.06], [1, 0.22]], "color": "{blood}",
     "alpha": [[0, 0], [0.1, 0.45], [1, 0]], "emissive": 1, "rotation_deg": [0, 360], "texture": "billow", "flipbook": {{"cols": 4, "rows": 4, "fps": 0, "random_start": true}},
     "blend": "alpha", "lit": true, "soft": 0.05, "priority": 2}},
    {{"name": "chunks", "bursts": [{{"time": 0, "count": 3}}], "lifetime": [1.5, 2.5], "shape": {{"kind": "sphere", "radius": 0.03}}, "direction": [0, 0.6, 0.8],
     "spread_deg": 30, "speed": [1.5, 3.0], "gravity": [0, -9.8, 0], "size": 0.045, "size_random": [0.7, 1.3], "color": "{dark}",
     "alpha": [[0, 1], [0.85, 1], [1, 0]], "emissive": 1, "rotation_deg": [0, 360], "spin_deg": [-360, 360], "texture": "chunk",
     "blend": "alpha", "lit": true, "collide": {{"ground": true, "mode": "stick"}}, "priority": 2}}
  ]}}"##
    ));
    let amount = a.num("amount");
    if amount <= 0.0 {
        edit::emitters(&mut j).retain(|e| !matches!(edit::name(e), "spray" | "drops" | "mist" | "chunks"));
    } else if amount != 1.0 {
        edit::counts(&mut j, amount, Some(&["spray", "drops", "mist", "chunks"]), &mut notes);
    }
    let radius = a.num("radius");
    let s = radius / RADIUS;
    if a.changed("radius").is_some() {
        edit::froude(&mut j, s, &mut notes);
    }
    let seed = a.num("seed") as u64;
    let mut made = Made::of(j);
    made.notes = notes;
    if amount > 0.0 {
        let stays = a.num("mark_s") as f32;
        // As much stain as blood: its area follows the amount (its sides as the square root).
        let k = (s * amount.sqrt()) as f32;
        made.decal = Some(DecalSpec {
            texture: TextureRef::Builtin("splatter"),
            size: [1.3 * k, 3.0 * k.max(0.5), 3.0 * k],
            color: specula_scintilla_rgb(ctx.role("blood")),
            mode: DecalMode::Lit,
            opacity: 0.95,
            // Wet: smooth and glossy, so the sun's (or the moon's) highlight lies on it.
            roughness: 0.22,
            specular: 0.7,
            uv: [0.0, 0.0, 1.0, 1.0],
            life: Some(stays * 4.0 / 3.0),
            fade_in: landing_s(radius) as f32,
            fade_out: stays / 3.0,
            ..DecalSpec::default()
        });
        made.decal_variants = Some(crate::compose::DecalVariants { cols: 2, rows: 2, mirror: true });
    }
    made.shake = Some((0.03 * s.sqrt()) as f32);
    made.sound = Some(Box::new(move |scale| crate::sound::impact(radius * scale, seed)));
    made
}

/// The height a blow is taken to land at (a body's middle), m, for the stain's timing: the
/// entry cannot know how high its origin stands, so it is said.
const HIT_HEIGHT: f64 = 1.0;

/// Seconds until the spray's median drop lands, by its own ballistics: thrown at the spray's
/// middle speed along its direction (0.28 up, 0.96 along), falling `HIT_HEIGHT` under gravity
/// (drag left out: at these speeds it shortens the flight by a few hundredths), its speed scaled
/// as the square root of the hit's size (the composition's Froude scaling). The stain fades in
/// over that time, so it is whole when the drops are down; it cannot wait for them (a decal fades
/// in from the start of its effect: a delay is the particle system's, see the lane's list).
fn landing_s(radius: f64) -> f64 {
    let s = radius / RADIUS;
    let v = 3.0 * s.sqrt(); // the middle of the spray's 1.8 to 4.2 m/s, scaled
    let vy = 0.28 * v;
    let g = 9.8;
    let t = (vy + (vy * vy + 2.0 * g * HIT_HEIGHT).sqrt()) / g;
    specula_core::dmath::round_f64(t * 1000.0) / 1000.0
}

/// An sRGB `#rrggbb` as the decal's tint (sRGB, as `DecalSpec::color` holds it).
fn specula_scintilla_rgb(hex: &str) -> [f32; 3] {
    crate::args::hex(hex).unwrap_or([0.48, 0.04, 0.04])
}
