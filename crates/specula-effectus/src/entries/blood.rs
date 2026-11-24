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
use crate::table::{num, Entry, Kind, Parts, Role, Unit};
use specula_scintilla::effect::TextureRef;
use specula_scintilla::{DecalMode, DecalSpec};

pub(crate) const ENTRIES: &[Entry] = &[Entry {
    name: "blood_hit",
    family: "blood",
    about: "A hit that draws blood: a hard point of light and dust, blood thrown along the blow in falling drops, a few chunks, a wet splatter left on the ground (as the project's gore setting allows)",
    kind: Kind::Oneshot,
    args: &[
        num("radius", "how big the hit is", Unit::Metres, 0.25, 0.05, 1.5),
        num("amount", "how much blood is thrown", Unit::Ratio, 1.0, 0.0, 2.0),
        num("mark_s", "seconds the splatter stays before it fades over a third of that (up to an hour)", Unit::Seconds, 60.0, 1.0, 3600.0),
    ],
    roles: &[Role { name: "blood", default: "#7a0a0a" }, Role { name: "dark", default: "#3c0404" }, Role { name: "dust", default: "#9a948a" }],
    parts: Parts { particles: true, light: false, decal: true, sound: true, behaviour: false },
    behaviour: None,
    builtin: false,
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
    {{"name": "flash", "bursts": [{{"time": 0, "count": 1}}], "lifetime": 0.06, "size": [[0, 0.22], [1, 0.32]], "color": "#ffffff",
     "alpha": [[0, 1], [1, 0]], "emissive": 7, "texture": "glare", "blend": "additive", "soft": 0.02, "priority": 4}},
    {{"name": "dust", "bursts": [{{"time": 0.01, "count": 10}}], "lifetime": [0.4, 0.8], "shape": {{"kind": "sphere", "radius": 0.04}}, "direction": [0, 0.28, -0.96],
     "spread_deg": 70, "speed": [0.6, 1.4], "drag": 4.5, "gravity": [0, 0.2, 0], "size": [[0, 0.08], [1, 0.3]], "color": "{dust}",
     "alpha": [[0, 0], [0.1, 0.5], [1, 0]], "emissive": 1, "rotation_deg": [0, 360], "texture": "puff", "flipbook": {{"cols": 4, "rows": 4, "over_life": true}},
     "blend": "alpha", "lit": true, "soft": 0.1, "priority": 3}},
    {{"name": "grit", "bursts": [{{"time": 0, "count": 8}}], "lifetime": [0.3, 0.6], "shape": {{"kind": "sphere", "radius": 0.03}}, "direction": [0, 0.6, -0.8],
     "spread_deg": 60, "speed": [1.5, 3.0], "gravity": [0, -9.8, 0], "size": 0.02, "size_random": [0.6, 1.4], "color": "{dust}",
     "alpha": [[0, 1], [0.8, 1], [1, 0]], "emissive": 1, "rotation_deg": [0, 360], "texture": "chunk", "blend": "alpha", "lit": true,
     "collide": {{"ground": true, "mode": "stick"}}, "priority": 2}},
    {{"name": "spray", "bursts": [{{"time": 0, "count": 26}}], "lifetime": [0.5, 0.9], "shape": {{"kind": "sphere", "radius": 0.03}}, "direction": [0, 0.28, 0.96],
     "spread_deg": 22, "speed": [1.8, 4.2], "gravity": [0, -9.8, 0], "drag": 0.6, "size": [[0, 0.036], [1, 0.03]], "size_random": [0.6, 1.5],
     "color": [[0, "{blood}"], [1, "{dark}"]], "alpha": [[0, 1], [0.9, 1], [1, 0]], "emissive": 1, "texture": "drop", "stretch": 0.012,
     "blend": "alpha", "lit": true, "collide": {{"ground": true, "mode": "kill"}}, "priority": 3}},
    {{"name": "drops", "bursts": [{{"time": 0, "count": 60}}], "lifetime": [0.4, 0.8], "shape": {{"kind": "sphere", "radius": 0.03}}, "direction": [0, 0.28, 0.96],
     "spread_deg": 32, "speed": [2.5, 5.5], "gravity": [0, -9.8, 0], "drag": 1.2, "size": 0.011, "size_random": [0.6, 1.4],
     "color": "{blood}", "alpha": [[0, 1], [0.9, 1], [1, 0]], "emissive": 1, "texture": "drop", "stretch": 0.01,
     "blend": "alpha", "lit": true, "collide": {{"ground": true, "mode": "kill"}}, "priority": 2}},
    {{"name": "mist", "bursts": [{{"time": 0, "count": 5}}], "lifetime": [0.35, 0.6], "shape": {{"kind": "sphere", "radius": 0.04}}, "direction": [0, 0.28, 0.96],
     "spread_deg": 30, "speed": [0.6, 1.4], "drag": 5, "gravity": [0, -0.6, 0], "size": [[0, 0.06], [1, 0.22]], "color": "{blood}",
     "alpha": [[0, 0], [0.1, 0.45], [1, 0]], "emissive": 1, "rotation_deg": [0, 360], "texture": "puff", "flipbook": {{"cols": 4, "rows": 4, "over_life": true}},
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
        let k = (s * amount.max(0.25).sqrt()) as f32;
        made.decal = Some(DecalSpec {
            texture: TextureRef::Builtin("splatter"),
            size: [1.3 * k, 3.0 * k.max(0.5), 3.0 * k],
            color: specula_scintilla_rgb(ctx.role("blood")),
            mode: DecalMode::Lit,
            opacity: 0.95,
            roughness: 0.3,
            specular: 0.5,
            uv: ahead(super::explosion::variant(seed ^ 0xb100d)),
            life: Some(stays * 4.0 / 3.0),
            fade_in: 0.6,
            fade_out: stays / 3.0,
            ..DecalSpec::default()
        });
    }
    made.shake = Some((0.03 * s.sqrt()) as f32);
    made.sound = Some(Box::new(move |scale| crate::sound::impact(radius * scale, seed)));
    made
}

/// A variant's rectangle turned so that the image's lower rows (where `splatter` throws its
/// drops) lie along the entity's +Z, the blow's direction.
fn ahead(uv: [f32; 4]) -> [f32; 4] {
    [uv[0], uv[3], uv[2], uv[1]]
}

/// An sRGB `#rrggbb` as the decal's tint (sRGB, as `DecalSpec::color` holds it).
fn specula_scintilla_rgb(hex: &str) -> [f32; 3] {
    crate::args::hex(hex).unwrap_or([0.48, 0.04, 0.04])
}
