//! Fire: a buoyant diffusion flame, by its size, height, smoke, embers and flicker.
//!
//! The model:
//! - **Flame length** grows as the fire's size to the 0.8 (Heskestad: L ~ Q^(2/5), the heat
//!   released Q growing with the burning area); rise speeds and times as the square root of L
//!   (buoyancy: Froude). A larger fire is more tongues, each smaller than the whole (a tongue's
//!   size as L^0.48: an exponent fitted by eye, not a law), not one small fire blown up; the
//!   count is held under one instance's fill.
//! - **Tongues** are a few coherent rising columns of their own height and lean (the `flames`
//!   texture, a function: two to four tongues to a frame), born on the bed and held near it by
//!   drag (so the base stays put on what burns), rising on buoyancy, swayed by the curl noise
//!   evaluated where each one is (its own phase from its birth), shrinking as they burn out.
//! - **Colour from temperature** ([`crate::heat`]): a tongue is born at the bed's heat and
//!   cools as it rises, white-yellow to orange to deep red, its brightness falling with it; the
//!   licks that break off the tips start cooler. No pink: the hue only ever moves towards red.
//! - **Opacity is the flame's emissivity.** A sooty wood flame absorbs as well as glows: its
//!   opacity across a tongue of width w is e = 1 - exp(-k w). Drawn as a mix of glow and cover
//!   (blend 0.55, more cover than glow), so by day a flame covers the ground behind it with its
//!   own saturated colour instead of adding to it and going pale. A tongue fades out only after
//!   it has cooled: by the time it turns transparent it is dark red-brown, so a dying tongue is
//!   a dark wisp and never a pale peach ghost.
//! - **Light**: a point at the flame's centre of brightness (0.6 of the flame length up), its
//!   intensity following the flame's projected area as drawn (radius x length: S^1.8 x height,
//!   S the fire's scale from `radius` and `size` together, so the two arguments are one law) up
//!   to a brazier, and as S^1.2 above it (a compromise, said: the engine's sun and point lights
//!   are not in the units of real daylight, and the full law would let a bonfire outshine the
//!   sun on the ground around it); 0.6 at a brazier (an engine estimate: the most that leaves the
//!   ground under it orange, not washed to cream, by day); its reach where that falls to a
//!   twentieth (r = sqrt(I / 0.05)), so a candle lights a hand's breadth and a bonfire a yard. It
//!   breathes by `flicker` at the flame's **puffing frequency** (f = 1.5/√D, D the base's
//!   diameter: [`puffing_hz`]; a bonfire 3.2 m across puffs 0.84 times a second), held at 2.6 a
//!   second where a small fire would puff faster (the photosensitivity rule allows 3).
//! - **What varies over a large area follows the puffing law; what is fast is small.** A large
//!   flame's sheets are born as often as it puffs (their rate falls as 1/√D from radius 0.4 m,
//!   each living as much longer: as many alive), and the eddies that swirl its sheets, embers and
//!   smoke are carried with it, changing slowly where they are (Taylor's frozen turbulence: the
//!   factor is the engine's own estimate). Fast change is left to what is small on the screen:
//!   the tongues of a small fire, its licks, sparks and embers. The law's constant is measured
//!   (Cetegen and Ahmed; Zukoski within 4%); the factor of the eddies, the sheets' count and every
//!   size are the engine's own.
//! - **A large fire is sheets, not many tongues**: from radius 0.4 m to 1 m the tongues give
//!   way to broad, tall sheets of flame (the `blaze` texture: a wide body with a ragged ridge of
//!   tongues, lifting off its base and tearing into dark holes as it ages) that merge where they
//!   overlap, a blend over that range (no step): fewer and larger, they cover more for their
//!   fill than many small tongues. Its bed is embers glowing orange to deep red with dark between
//!   them, not white.
//! - **`height`** stretches the flame: buoyancy and tongue size follow it, and the light with
//!   it. **`flicker`** is how much the tongues sway (curl noise), change shape (their flipbook's
//!   rate) and the light wavers; at 0 the flame burns steady.
//! - **`carried`** (a torch): the flames, smoke and embers are left in the air where they are
//!   made, so a torch swung or carried streams its flame behind it.
//! - **Smoke** (by `smoke`): soot leaving the tips, rising, growing as it entrains air, thinning;
//!   lit by the light below it. **Embers** (by `embers`): hot specks carried up and swirled by the
//!   plume, cooling as they go.

use super::template;
use crate::args::{hex, hex_of};
use crate::compose::{Ctx, Made};
use crate::edit::{self, Notes};
use crate::heat::{self, Cooling};
use crate::table::{flag, num, Behaviour, Entry, Kind, Narrowed, Nature, Parts, Role, Source, Unit, BOOL_RANGE, OWN_UNWRITTEN, SIZE};
use specula_core::{dmath, Json};
use specula_scintilla::effect as fx;

pub(crate) const ENTRIES: &[Entry] = &[
    Entry {
        name: "fire",
        family: "fire",
        about: "Tongues of flame rising from a bed that stays put, cooling from white-yellow to red as they rise, a warm light that breathes; smoke and embers by number",
        kind: Kind::Loop,
        args: &[
            num(Nature::Physical, "radius", "radius of the base", Unit::Metres, 0.16, 0.03, 5.0)
                .means(Source::Calculated("D / 2, D the base's diameter in J11-4's Heskestad mean flame height"))
                .src(
                    Source::Own("a brazier's bowl (fire.rs, RADIUS)"),
                    Source::Own("the top: a fire wider than 10 m is many burning things, drawn by Elementa (EFFECTUS.md, \"Left out\"); the foot: no reason in the code"),
                ),
            // `look` until build item C puts `heat_release` in its place (EFFECTUS.md 2.1).
            num(Nature::Look, "height", "how tall the flames rise, against their natural height", Unit::Ratio, 1.0, 0.3, 3.0)
                .src(Source::Own("1: the flame's natural height, its length as Heskestad's L ~ Q^(2/5) with Q ~ area (fire.rs, make)"), Source::Unsourced),
            num(Nature::Look, "smoke", "how much smoke rises from it", Unit::Ratio, 0.0, 0.0, 1.0)
                .src(Source::Own("no smoke yield is filed; J18-2 gives soot's extinction, not how much a fire makes"), OWN_UNWRITTEN),
            num(Nature::Look, "embers", "how many embers drift up", Unit::Ratio, 0.0, 0.0, 1.0).src(Source::Own("a brazier or a torch throws few; campfire and bonfire set it"), OWN_UNWRITTEN),
            num(Nature::Look, "flicker", "how much the flames sway and change shape and the light wavers (0: steady)", Unit::Ratio, 0.22, 0.0, 0.6)
                .src(Source::Own("the default the sway is scaled from (fl = flicker / 0.22, fire.rs, make)"), Source::Own("no reason in the code")),
            flag(Nature::Choice, "carried", "it moves with what holds it (a torch): its flames, smoke and embers stay in the air where they were made, so they stream behind it", false).src(OWN_UNWRITTEN, BOOL_RANGE),
            flag(Nature::Choice, "spread", "also start Elementa's ignite (named, not run until stage 6)", false).src(Source::Own("an entry never starts a behaviour unless asked"), BOOL_RANGE),
            // The shared `size`, narrowed while the light is off (listed where `size` always
            // stands: `table::own_args`; EFFECTUS.md 2.1, "The fire's mend, as built").
            SIZE.narrow(UNLIT_SIZE),
        ],
        roles: &[
            Role { name: "core", default: "#ffe6b0", source: LOOKED },
            Role { name: "flame", default: "#ff902a", source: LOOKED },
            Role { name: "ember", default: "#a05b08", source: LOOKED },
            Role { name: "soot", default: "#2e2a28", source: LOOKED },
        ],
        parts: Parts { particles: true, light: true, decal: false, sound: true, behaviour: true },
        behaviour: Some(Behaviour { name: "ignite", arg: "spread" }),
        builtin: true,
        flashes_by_design: false,
        make,
    },
];

/// The greatest `size` a fire takes with its light off, measured (F1, 2026-12-11; EFFECTUS.md 2.1,
/// "The fire's mend, as built"). `size` scales the whole fire by Froude, so a small fire drawn
/// large has few, large, slow tongues; with no light to steady it the tongues alone pulse past the
/// rule. Over three grids of the fire's other arguments (every corner and a middle, 37,800 sets a
/// size; a finer one at radius 0.03 and 0.05, 67,032; a local one round the worst, 78,750; seed
/// 0) the worst analytic flash with the light off is 1 a second at every size measured up to 6,
/// 4 at 6.5, 7 at 7 and 8 at 8, every set over 3 at radius 0.03 (the worst passes 2 from 6.46 and
/// 3 from 6.5); with the light on it is at most 2 at every size from 0.1 to 10. The bound is the
/// largest half step where the worst is at most 2, a margin under the rule's 3.
pub(crate) const UNLIT_SIZE_MAX: f64 = 6.0;

/// `size` narrowed to 0.1 ..= [`UNLIT_SIZE_MAX`] while `light` is false.
const UNLIT_SIZE: Narrowed = Narrowed {
    by: "light",
    when: false,
    min: SIZE.min,
    max: UNLIT_SIZE_MAX,
    source: Source::Own(
        "measured: with no light, size past 6 draws few, large, slow tongues that flash at up to 8 Hz (radius 0.03; the worst over the fire's other arguments, three grids, is 1 Hz up to size 6 and 4 Hz at 6.5); for a larger fire give radius",
    ),
};

/// The source of the fire's colours (EFFECTUS.md 2.1).
const LOOKED: Source = Source::Own("judged by the look lane's picture checks");

/// The fire's natural radius (a brazier's bowl).
const RADIUS: f64 = 0.16;

/// The fire's scale `s` (radius against a brazier's) where its tongues begin to give way to
/// sheets, and where they are all sheets: radius 0.4 m and 1 m.
const SHEETS_FROM: f64 = 2.5;
const SHEETS_TO: f64 = 6.25;

/// Fire as a buoyant diffusion flame (see the module's notes): every number below is the
/// default fire's, scaled by the flame-length law from the arguments.
fn make(ctx: &Ctx) -> Made {
    let a = ctx.args;
    let mut notes = Notes::default();
    let radius = a.num("radius");
    let s = radius / RADIUS;
    let h = pw(s, 0.8) * a.num("height"); // flame length, as Heskestad's L ~ Q^(2/5) with Q ~ area
    let v = h.sqrt(); // buoyant speeds (Froude)
    let tm = h.sqrt(); // times
    let ts = pw(h, 0.48); // a tongue's size (an exponent fitted by eye: more tongues, each smaller)
    let hs = pw(h, 0.3); // a smoke puff's size
    let n = s.max(0.25).sqrt(); // counts, held under one instance's fill at 8 m
    let nf = pw(s.max(0.25), 0.12); // flames' count
    let big = pw(s.max(1.0), 0.25).min(2.0);
    let fl = a.num("flicker") / 0.22;
    let hgt = a.num("height");
    // How far the tongues have given way to sheets: a smooth blend from radius 0.4 m to 1 m.
    let b = smoothstep(SHEETS_FROM, SHEETS_TO, s);
    let carried = a.flag("carried");
    let space = if carried { r#", "space": "world""# } else { "" };
    let r_bed = 0.75 * radius;
    let (core, flame, ember, soot) = (ctx.role("core"), ctx.role("flame"), ctx.role("ember"), ctx.role("soot"));
    // Colour from temperature (crate::heat): the bed is the hottest and cools little; a tongue
    // cools from white-yellow through orange to dark red-brown as it rises, and only then fades;
    // a lick or an ember starts cooler.
    let dark = hex_of(mix(rgb(ember), rgb(soot), 0.55));
    let dark0 = hex_of(mix(rgb(ctx.own("ember")), rgb(ctx.own("soot")), 0.55));
    let dk = |t: f32| (t, dark.as_str(), dark0.as_str());
    let bed_c = heat::curve_of(&[ctx.stop(1.0, "core"), ctx.stop(0.6, "flame")], Cooling { k: 1.0, ambient: 0.75, power: 1.5 }, 3);
    let flames_c = heat::curve_of(&[ctx.stop(1.0, "core"), ctx.stop(0.75, "flame"), ctx.stop(0.5, "ember"), dk(0.25)], Cooling { k: 2.4, ambient: 0.12, power: 1.4 }, 7);
    let licks_c = heat::curve_of(&[ctx.stop(1.0, "flame"), ctx.stop(0.55, "ember"), dk(0.3)], Cooling { k: 2.0, ambient: 0.15, power: 1.4 }, 5);
    let embers_c = heat::curve_of(&[ctx.stop(1.0, "flame"), ctx.stop(0.6, "ember"), dk(0.35)], Cooling { k: 1.4, ambient: 0.3, power: 1.2 }, 4);
    let r = |x: f64| dmath::round_f64(x * 1000.0) / 1000.0;
    // A carried flame (a torch) sways on the air as it is held: a slower, wider curl.
    let (sway_s, sway_f) = if carried { (1.6, 0.6) } else { (1.0, 1.0) };
    let mut text = format!(
        r##"{{"description": "Effectus fire: a bed of flame, tongues rising and cooling, licks breaking off, a warm light that breathes.",
  "emitters": [
    {{"name": "bed", "rate": {bed_rate}, "lifetime": [{bl0}, {bl1}], "shape": {{"kind": "disc", "radius": {r_bed}}}, "speed": [{bs0}, {bs1}],
     "size": [[0, {bsz0}], [1, {bsz1}]], "size_random": [0.8, 1.2], "color": {bed_c}, "alpha": [[0, 0], [0.25, {bed_a}], [1, 0]],
     "emissive": {bed_e}, "texture": "soft", "blend": 0.6, "soft": {bsoft}, "priority": 3}},
    {{"name": "flames", "rate": {f_rate}, "lifetime": [{fl0}, {fl1}], "shape": {{"kind": "disc", "radius": {r_bed}}},
     "direction": [0, 1, 0], "spread_deg": 6, "speed": [{fs0}, {fs1}], "gravity": [0, {f_g}, 0], "drag": {f_drag}{space},
     "noise": {{"strength": {f_ns}, "frequency": {f_nf}, "speed": {f_nv}}},
     "size": [[0, {fz0}], [0.35, {fz1}], [1, {fz2}]], "size_random": [0.6, 1.4], "color": {flames_c},
     "alpha": [[0, 0], [0.12, 1], [0.5, 0.85], [0.8, 0.35], [1, 0]], "emissive": 3.4, "rotation_deg": [-16, 16], "texture": "flames",
     "flipbook": {{"cols": 4, "rows": 4, "fps": {f_fps}, "random_start": true}}, "blend": 0.55, "soft": {fsoft}, "priority": 3}},
    {{"name": "licks", "rate": {l_rate}, "lifetime": [{ll0}, {ll1}], "shape": {{"kind": "disc", "radius": {l_r}}},
     "direction": [0, 1, 0], "spread_deg": 12, "speed": [{ls0}, {ls1}], "gravity": [0, 1.2, 0], "drag": {l_drag}{space},
     "noise": {{"strength": {l_ns}, "frequency": {l_nf}, "speed": {f_nv}}},
     "size": [[0, {lz0}], [0.3, {lz1}], [1, {lz2}]], "size_random": [0.7, 1.3], "color": {licks_c}, "alpha": [[0, 0], [0.2, 0.8], [0.7, 0.4], [1, 0]],
     "emissive": 3.0, "rotation_deg": [0, 360], "texture": "billow", "flipbook": {{"cols": 4, "rows": 4, "fps": 0, "random_start": true}},
     "blend": 0.8, "soft": {lsoft}, "priority": 2}}
  ],
  "light": {{"color": "{lc}", "intensity": {li}, "range": {lr}, "offset": [0, {lo}, 0], "flicker": {flk}, "flicker_hz": {fhz}}}}}"##,
        bed_rate = r(30.0 * n),
        bl0 = r(0.25 * tm),
        bl1 = r(0.45 * tm),
        r_bed = r(r_bed),
        bs0 = r(0.05 * v),
        bs1 = r(0.15 * v),
        // The bed glows inside its own disc: a small fire's tongues stay large against it (L^0.48),
        // its bed does not (no glow wider than the bowl, whose few large blobs would each be a
        // flash of their own at a large `size`). Equal at a brazier and above.
        bsz0 = r((0.2 * ts).min(1.25 * radius)),
        bsz1 = r((0.16 * ts).min(radius)),
        bed_a = r(0.6 / n.max(1.0).sqrt()),
        bed_e = r(2.2 / pw(n.max(1.0), 0.35)),
        bsoft = r(0.08 * h),
        f_rate = r(26.0 * nf / tm.max(1.0).sqrt() * (1.0 - b)),
        fl0 = r(0.5 * tm),
        fl1 = r(0.9 * tm),
        fs0 = r(2.0 * v),
        fs1 = r(3.0 * v),
        f_drag = r(9.0 / tm),
        f_ns = r(0.25 * sway_s * pw(fl.max(1e-3), 1.5) * v),
        f_fps = r(2.5 * fl),
        f_g = r(0.9 * hgt),
        f_nf = r(2.0 * sway_f / h),
        f_nv = r(1.6 / tm),
        fz0 = r(0.22 * ts * hgt.sqrt()),
        fz1 = r(0.42 * ts * big * hgt.sqrt()),
        fz2 = r(0.3 * ts * hgt.sqrt()),
        fsoft = r(0.12 * h),
        l_rate = r(9.0 * n * (1.0 - b)),
        ll0 = r(0.3 * tm),
        ll1 = r(0.5 * tm),
        l_r = r(0.5 * radius),
        ls0 = r(1.2 * v),
        ls1 = r(1.8 * v),
        l_drag = r(1.5 / tm),
        // Licks are torn off the tips, not thrown: their curl is held under the tongues' own so a
        // high flicker does not set pieces drifting off on their own.
        l_ns = r(0.3 * pw(fl.clamp(1e-3, 1.8), 1.2) * v),
        l_nf = r(2.2 / h),
        lz0 = r(0.07 * h),
        lz1 = r(0.1 * h * big),
        lz2 = r(0.03 * h),
        lsoft = r(0.1 * h),
        lc = flame,
        li = r(light_intensity(a)),
        lr = r(light_range(a)),
        lo = r((0.6 * h).max(0.03)),
        flk = r(a.num("flicker")),
        // The light breathes with the flame's puffing (one cycle a puff), held at 2.6 cycles a
        // second, under the photosensitivity rule's 3, where a small fire would puff faster.
        fhz = r(puffing_hz(radius).min(2.6)),
    );
    let k = a.num("embers");
    let sm = a.num("smoke");
    let mut j = template(&text);
    if b > 0.0 {
        sheets_of(&mut j, ctx, s, h, v, tm, fl, b, space);
    }
    if carried {
        // A torch's head: the burning wrap the flame leaves from, a compact knot of the hottest
        // flame, so the fire has a source and not a disc of nothing.
        text = format!(
            r##"{{"name": "head", "rate": {rate}, "lifetime": [0.25, 0.4], "shape": {{"kind": "sphere", "radius": {hr}}}, "speed": [0.02, 0.08],
              "size": [[0, {z0}], [1, {z1}]], "size_random": [0.8, 1.2], "color": [[0, "{core}"], [1, "{flame}"]], "alpha": [[0, 0], [0.3, 0.9], [1, 0]],
              "emissive": 2.6, "texture": "soft", "blend": 0.35, "soft": {so}, "priority": 3{space}}}"##,
            rate = r(24.0 * n),
            hr = r(0.55 * radius),
            z0 = r(1.5 * radius),
            z1 = r(1.1 * radius),
            so = r(0.5 * radius),
        );
        edit::emitters(&mut j).push(template(&text));
    }
    if k > 0.0 {
        let tt = tm.min(3.0);
        let hh = h.min(3.0);
        // Embers: few, of many sizes, orange and dimmer than the flame (a coal's glow, not a
        // spark's white), carried up and swirled.
        text = format!(
            r##"{{"name": "embers", "rate": {rate}, "lifetime": [{l0}, {l1}], "shape": {{"kind": "disc", "radius": {rb}}}, "direction": [0, 1, 0], "spread_deg": 20,
              "speed": [{s0}, {s1}], "gravity": [0, 0.3, 0], "drag": {dr}, "noise": {{"strength": {ns}, "frequency": {nf}, "speed": {nv}}},
              "size": [[0, {z0}], [1, {z1}]], "size_random": [0.4, 1.8], "color": {embers_c}, "alpha": [[0, 0], [0.05, 1], [0.7, 0.8], [1, 0]], "emissive": 2.2,
              "texture": "spark", "stretch": 0.025, "blend": "additive", "priority": 2{space}}}"##,
            rate = r(9.0 * k * n),
            l0 = r(1.2 * tt),
            l1 = r(2.4 * tt),
            rb = r(r_bed),
            s0 = r(1.0 * v),
            s1 = r(2.2 * v),
            dr = r(0.8 / tm),
            ns = r(0.5 * v),
            nf = r(0.9 / h),
            nv = r(0.7 * carried_eddies(b)),
            z0 = r(0.035 * hh),
            z1 = r(0.018 * hh),
        );
        edit::emitters(&mut j).push(template(&text));
    }
    if sm > 0.0 {
        let tt = tm.min(2.0);
        let tail = hex_of(hex(soot).unwrap_or([0.18, 0.16, 0.16]).map(|x| (x * 1.6).min(1.0)));
        // Smoke fades in slowly, so it is thin while it rises through the fire's own light (a
        // puff lit from a few centimetres glows orange) and full only above it.
        text = format!(
            r##"{{"name": "smoke", "rate": {rate}, "lifetime": [{l0}, {l1}], "shape": {{"kind": "disc", "radius": {rs}}}, "direction": [0, 1, 0], "spread_deg": 10,
              "speed": [{s0}, {s1}], "drag": {dr}, "gravity": [0, 0.15, 0], "noise": {{"strength": {ns}, "frequency": {nf}, "speed": {nv}}},
              "size": [[0, {z0}], [0.4, {z1}], [1, {z2}]], "size_random": [0.7, 1.35], "color": [[0, "{soot}"], [1, "{tail}"]],
              "alpha": [[0, 0], [0.3, {a0}], [0.55, {a1}], [1, 0]], "emissive": 1, "rotation_deg": [0, 360], "spin_deg": [-12, 12], "texture": "billow",
              "flipbook": {{"cols": 4, "rows": 4, "fps": 0, "random_start": true}}, "blend": "alpha", "soft": {so}, "lit": true, "priority": 0.5{space}}}"##,
            // From none at `smoke` 0 (no base rate that would appear at once), full by a quarter.
            rate = r((2.0 + 5.0 * sm) * (sm / 0.25).min(1.0) * nf / (1.0 + 0.6 * b)),
            l0 = r(3.0 * tt),
            l1 = r(4.5 * tt),
            rs = r(0.6 * radius),
            s0 = r(1.4 * v),
            s1 = r(2.0 * v),
            dr = r(1.0 / tm),
            ns = r(0.2 * v),
            nf = r(0.5 / h),
            nv = r(0.25 * carried_eddies(b)),
            z0 = r(0.3 * hs),
            z1 = r(0.9 * hs),
            z2 = r(1.8 * hs),
            a0 = r((0.3 + 0.3 * sm) / hs.max(1.0)),
            a1 = r((0.2 + 0.15 * sm) / hs.max(1.0)),
            so = r(0.5 * h),
        );
        edit::emitters(&mut j).push(template(&text));
    }
    // An emitter left with no rate (all sheets: no tongues or licks; the first touch of the
    // blend, or of `smoke` or `embers`: a rate that rounds to none) is left out, not written empty.
    edit::emitters(&mut j).retain(|e| e.get("rate").and_then(Json::as_f64).is_none_or(|x| x > 0.0));
    hold(&mut j, &mut notes);
    let seed = a.num("seed") as u64;
    let mut made = Made::of(j);
    made.notes = notes;
    made.sound = Some(Box::new(move |scale| crate::sound::fire(radius * scale, seed)));
    made
}

/// The brazier's light intensity (an engine estimate, see the module's notes).
const LIGHT: f64 = 0.6;

/// The fire's scale as drawn: `radius` and the common `size` together (one law for both).
fn scale(a: &crate::args::Args) -> f64 {
    a.num("radius") / RADIUS * a.num("size")
}

/// The light's intensity: the flame's projected area as drawn, S^1.8 up to a brazier and S^1.2
/// above it (see the module's notes), times `height`, held at the effect format's ceiling of
/// 1,000 (reached only past a drawn radius, `radius` x `size`, of about 31 m with the tallest
/// flames, 43 m at twice their height, and never at their natural height within the ranges).
fn light_intensity(a: &crate::args::Args) -> f64 {
    (LIGHT * light_area(scale(a)) * a.num("height")).min(1000.0)
}

/// The light's reach where it falls to a twentieth, written so that the common `size`'s uniform
/// scale (which multiplies a light's range) lands on it.
fn light_range(a: &crate::args::Args) -> f64 {
    (light_intensity(a) / 0.05).sqrt().max(0.3) / a.num("size")
}

/// The light's intensity against a brazier's, by the fire's scale `s`: the flame's projected
/// area (s^1.8) up to a brazier, s^1.2 above it (see the module's notes).
fn light_area(s: f64) -> f64 {
    if s <= 1.0 {
        pw(s.max(1e-3), 1.8)
    } else {
        pw(s.min(400.0), 1.2)
    }
}

/// A large fire's flames as broad sheets that merge and tear (the `blaze` texture over each
/// sheet's life), at `b` of their full rate (0..1: the blend from tongues), and its bed as
/// embers glowing orange to deep red as far as the sheets have taken over.
#[allow(clippy::too_many_arguments)]
fn sheets_of(j: &mut Json, ctx: &Ctx, s: f64, h: f64, v: f64, tm: f64, fl: f64, b: f64, space: &str) {
    let r = |x: f64| dmath::round_f64(x * 1000.0) / 1000.0;
    let (core, flame, ember, soot) = (ctx.role("core"), ctx.role("flame"), ctx.role("ember"), ctx.role("soot"));
    // A sheet cools from the bed's white-yellow through orange to dark red-brown at its torn top
    // (at the library's own colours, held out of the flash rule's saturated red by the composition;
    // a colour the caller gives is drawn as given), fading only once dark.
    let dark = hex_of(mix(rgb(ember), rgb(soot), 0.5));
    let dark0 = hex_of(mix(rgb(ctx.own("ember")), rgb(ctx.own("soot")), 0.5));
    let colour = heat::curve_of(&[ctx.stop(1.0, "core"), ctx.stop(0.8, "flame"), ctx.stop(0.5, "ember"), (0.25, &dark, &dark0)], Cooling { k: 1.8, ambient: 0.2, power: 1.2 }, 6);
    let (f, e) = (rgb(flame), rgb(ember));
    let bed = format!(
        r##"[[0, "{b0}"], [0.4, "{b1}"], [1, "{b2}"]]"##,
        b0 = hex_of(mix(rgb(core), f, b as f32)),
        b1 = hex_of(mix(f, e, 0.4 * b as f32)),
        b2 = hex_of(mix(f, e, 0.7 * b as f32).map(|x| x * (1.0 - 0.3 * b as f32))),
    );
    let radius = ctx.args.num("radius");
    let hgt = ctx.args.num("height");
    // The flame length h already holds `height`; a sheet grows as its square root of it.
    let z = h / hgt.sqrt();
    // **Sheets come as often as the flame puffs.** A sheet is a piece of one puff, so they are
    // born as often as the puffing law has the flame puff: their rate falls as the puffing
    // frequency, 1/√D, from where sheets begin (radius 0.4 m, `SHEETS_FROM`), and each lives as
    // much longer, so that as many are alive (the same peak and fill). A point of a large flame is
    // passed by fewer, longer-lived sheets: at a bonfire (radius 1.6 m) half as many a second,
    // each living twice as long, where 14 a second each made the frame flicker at 8 a second.
    let puffs = puffing_hz(radius) / puffing_hz(SHEETS_FROM * RADIUS);
    let sheet = format!(
        r##"{{"name": "sheets", "rate": {rate}, "lifetime": [{l0}, {l1}], "shape": {{"kind": "disc", "radius": {rd}}},
     "direction": [0, 1, 0], "spread_deg": 6, "speed": [{s0}, {s1}], "gravity": [0, {g}, 0], "drag": {dr},
     "noise": {{"strength": {ns}, "frequency": {nf}, "speed": {nv}}},
     "size": [[0, {z0}], [0.3, {z1}], [1, {z2}]], "size_random": [0.8, 1.25], "color": {colour},
     "alpha": [[0, 0], [0.35, 0.5], [0.6, 0.44], [0.85, 0.18], [1, 0]], "emissive": 2.6, "rotation_deg": [-8, 8], "texture": "blaze",
     "flipbook": {{"cols": 4, "rows": 4, "over_life": true}}, "blend": 0.6, "soft": {so}, "priority": 3{space}}}"##,
        // As many sheets alive at any `height` (their life grows as its square root): short-lived
        // low sheets that were few at once stepped the frame's darkness together at a large size.
        rate = r(14.0 * pw(s / 10.0, 0.5) * b / hgt.sqrt() * puffs),
        l0 = r(0.52 * tm / puffs),
        l1 = r(0.8 * tm / puffs),
        rd = r(0.56 * radius),
        s0 = r(0.64 * v),
        s1 = r(1.04 * v),
        g = r(0.9 * hgt),
        dr = r(5.0 / tm),
        ns = r(0.12 * pw(fl.max(1e-3), 1.5) * v),
        nf = r(1.2 / h),
        nv = r(1.6 / tm * carried_eddies(b)),
        z0 = r(0.3 * z),
        z1 = r(0.5 * z),
        z2 = r(0.44 * z),
        so = r(0.12 * h),
    );
    let list = edit::emitters(j);
    list.push(template(&sheet));
    if let Some(bd) = list.iter_mut().find(|e| edit::name(e) == "bed") {
        bd.set("color", template(&bed));
        let e0 = bd.get("emissive").and_then(Json::as_f64).unwrap_or(2.2);
        bd.set("emissive", Json::from(r(e0 + (1.6 - e0) * b)));
    }
}

/// The puffing frequency of a fire whose base is `radius` across (Hz): f = 1.5 / √D, D = 2 ×
/// `radius` in metres (Cetegen and Ahmed 1993, pool fires of several fuels, as quoted by Taha et
/// al. 2024; research note R8-C3). Zukoski's form, f = 0.5 √(g / D), is the same within 4%
/// (1.566 / √D), and a 1 m methane pool fire was measured at 1.65 Hz (Sandia, test 17), against
/// 1.5 here. Derived again: the toroidal vortex that makes a puff forms within about one diameter
/// of the base and is carried up at the buoyant speed there, √(g D) to a constant, so its period
/// is D / √(g D) = √(D / g): f ∝ √(g / D) = 3.13 / √D, and the experiments' constant 0.48 of it
/// gives 1.5. The sources read give no range of diameters the fit holds over; it is used over the
/// entry's whole range (0.06 to 10 m across) and said so. The common `size` scales it as the
/// law does: its Froude scaling multiplies times by √`size`, so the period follows √(D × `size`).
pub(crate) fn puffing_hz(radius: f64) -> f64 {
    1.5 / (2.0 * radius.max(1e-3)).sqrt()
}

/// How fast the curl field's eddies change in time where a large fire's sheets, embers and smoke
/// are, against a small fire's: 1 for tongues, 0.3 for sheets, blended as the sheets take over.
/// A large flame's eddies are carried up with it (Taylor's frozen-turbulence hypothesis: an eddy
/// changes over its own turnover time, longer than the time the flow takes to carry it past a
/// point), so the field a sheet or an ember swirls in changes slowly where it is; at the small
/// fire's rate the field turned over under each large sheet and swung it back and forth across the
/// same place (the engine's own estimate of the factor, held by the measured flash check).
fn carried_eddies(b: f64) -> f64 {
    1.0 - 0.7 * b
}

/// Every number held inside Scintilla's limits (a tiny or a huge fire reaches them), and said.
fn hold(j: &mut Json, notes: &mut Notes) {
    for e in edit::emitters(j).iter_mut() {
        edit::scale(e, "lifetime", 1.0, 0.01, fx::MAX_LIFETIME as f64, "lifetime s", notes);
        edit::scale(e, "speed", 1.0, 0.0, fx::MAX_SPEED as f64, "speed m/s", notes);
        edit::scale(e, "size", 1.0, 0.0, fx::MAX_SIZE as f64, "particle size m", notes);
        edit::scale(e, "drag", 1.0, 0.0, fx::MAX_DRAG as f64, "drag", notes);
        edit::scale(e, "rate", 1.0, 0.0, fx::MAX_RATE as f64, "rate /s", notes);
        if let Some(n) = edit::field(e, "noise") {
            edit::scale(n, "strength", 1.0, 0.0, 50.0, "noise strength", notes);
            edit::scale(n, "frequency", 1.0, 0.001, 20.0, "noise frequency", notes);
            edit::scale(n, "speed", 1.0, 0.0, 20.0, "noise speed", notes);
        }
        edit::scale(e, "soft", 1.0, 0.0, 10.0, "soft m", notes);
        if let Some(sh) = edit::field(e, "shape") {
            edit::scale(sh, "radius", 1.0, 0.0, fx::MAX_EXTENT as f64, "spawn shape m", notes);
        }
    }
}

fn rgb(h: &str) -> [f32; 3] {
    hex(h).unwrap_or([1.0; 3])
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

/// 0 below `lo`, 1 above `hi`, smooth between (no step anywhere).
fn smoothstep(lo: f64, hi: f64, x: f64) -> f64 {
    let t = ((x - lo) / (hi - lo)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// `x` to the power `y` (x > 0), deterministically.
fn pw(x: f64, y: f64) -> f64 {
    dmath::exp_f64(y * dmath::ln_f64(x))
}
