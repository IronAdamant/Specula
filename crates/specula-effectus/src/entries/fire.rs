//! Fire: a buoyant diffusion flame, by its size, height, smoke, embers and flicker.
//!
//! The model:
//! - **Flame length** grows as the fire's size to the 0.8 (Heskestad: L ~ Q^(2/5), the heat
//!   released Q growing with the burning area); rise speeds and times as the square root of L
//!   (buoyancy: Froude). A larger fire is more tongues, each smaller than the whole (a tongue's
//!   size as L^0.65), not one small fire blown up; the count is held under one instance's fill.
//! - **Tongues** are a few coherent rising columns of their own height and lean (the `flames`
//!   texture, a function: two to four tongues to a frame), born on the bed and held near it by
//!   drag (so the base stays put on what burns), rising on buoyancy, swayed by the curl noise
//!   evaluated where each one is (its own phase from its birth), shrinking as they burn out.
//! - **Colour from temperature** ([`crate::heat`]): a tongue is born at the bed's heat and
//!   cools as it rises, white-yellow to orange to deep red, its brightness falling with it; the
//!   licks that break off the tips start cooler. No pink: the hue only ever moves towards red.
//! - **Light**: the flame colour, breathing by `flicker` (never more than 3 changes a second,
//!   the photosensitivity rule), its reach growing with the flame length.
//! - **Smoke** (by `smoke`): soot leaving the tips, rising, growing as it entrains air, thinning;
//!   lit by the light below it. **Embers** (by `embers`): hot specks carried up and swirled by the
//!   plume, cooling as they go.

use super::template;
use crate::args::{hex, hex_of};
use crate::compose::{Ctx, Made};
use crate::edit::{self, Notes};
use crate::heat::{self, Cooling};
use crate::table::{flag, num, Behaviour, Entry, Kind, Parts, Role, Unit};
use specula_core::{dmath, Json};
use specula_scintilla::effect as fx;

pub(crate) const ENTRIES: &[Entry] = &[
    Entry {
        name: "fire",
        family: "fire",
        about: "Tongues of flame rising from a bed that stays put, cooling from white-yellow to red as they rise, a warm light that breathes; smoke and embers by number",
        kind: Kind::Loop,
        args: &[
            num("radius", "radius of the base", Unit::Metres, 0.16, 0.03, 5.0),
            num("height", "how tall the flames rise, against their natural height", Unit::Ratio, 1.0, 0.3, 3.0),
            num("smoke", "how much smoke rises from it", Unit::Ratio, 0.0, 0.0, 1.0),
            num("embers", "how many embers drift up", Unit::Ratio, 0.0, 0.0, 1.0),
            num("flicker", "how much the light and flames waver", Unit::Ratio, 0.22, 0.0, 0.6),
            flag("spread", "also start Elementa's ignite (named, not run until stage 6)", false),
        ],
        roles: &[Role { name: "core", default: "#ffe6b0" }, Role { name: "flame", default: "#ff8a2a" }, Role { name: "ember", default: "#a02808" }, Role { name: "soot", default: "#2e2a28" }],
        parts: Parts { particles: true, light: true, decal: false, sound: true, behaviour: true },
        behaviour: Some(Behaviour { name: "ignite", arg: "spread" }),
        builtin: true,
        make,
    },
];

/// The fire's natural radius (a brazier's bowl).
const RADIUS: f64 = 0.16;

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
    let ts = pw(h, 0.48); // a tongue's size: a larger fire is more tongues, each smaller than the whole
    let hs = pw(h, 0.3); // a smoke puff's size
    let n = s.max(0.25).sqrt(); // counts, held under one instance's fill at 8 m
    let nf = pw(s.max(0.25), 0.12); // flames' count
    let big = pw(s.max(1.0), 0.25).min(2.0);
    let fl = a.num("flicker") / 0.22;
    let r_bed = 0.75 * radius;
    let (core, flame, ember, soot) = (ctx.role("core"), ctx.role("flame"), ctx.role("ember"), ctx.role("soot"));
    // Colour from temperature (crate::heat): the bed is the hottest and cools little; a tongue
    // cools from white-yellow through orange to deep red as it rises; a lick or an ember starts
    // cooler.
    let bed_c = heat::curve(&[(1.0, core), (0.6, flame)], Cooling { k: 1.0, ambient: 0.75, power: 1.5 }, 3);
    let flames_c = heat::curve(&[(1.0, core), (0.7, flame), (0.4, ember)], Cooling { k: 1.6, ambient: 0.2, power: 1.5 }, 6);
    let licks_c = heat::curve(&[(1.0, flame), (0.5, ember)], Cooling { k: 1.6, ambient: 0.25, power: 1.5 }, 5);
    let embers_c = heat::curve(&[(1.0, core), (0.75, flame), (0.45, ember)], Cooling { k: 1.4, ambient: 0.35, power: 1.2 }, 4);
    let r = |x: f64| dmath::round_f64(x * 1000.0) / 1000.0;
    let mut text = format!(
        r##"{{"description": "Effectus fire: a bed of flame, tongues rising and cooling, licks breaking off, a warm light that breathes.",
  "emitters": [
    {{"name": "bed", "rate": {bed_rate}, "lifetime": [{bl0}, {bl1}], "shape": {{"kind": "disc", "radius": {r_bed}}}, "speed": [{bs0}, {bs1}],
     "size": [[0, {bsz0}], [1, {bsz1}]], "size_random": [0.8, 1.2], "color": {bed_c}, "alpha": [[0, 0], [0.25, {bed_a}], [1, 0]],
     "emissive": {bed_e}, "texture": "soft", "blend": 0.85, "soft": {bsoft}, "priority": 3}},
    {{"name": "flames", "rate": {f_rate}, "lifetime": [{fl0}, {fl1}], "shape": {{"kind": "disc", "radius": {r_bed}}},
     "direction": [0, 1, 0], "spread_deg": 6, "speed": [{fs0}, {fs1}], "gravity": [0, 0.9, 0], "drag": {f_drag},
     "noise": {{"strength": {f_ns}, "frequency": {f_nf}, "speed": {f_nv}}},
     "size": [[0, {fz0}], [0.35, {fz1}], [1, {fz2}]], "size_random": [0.6, 1.4], "color": {flames_c},
     "alpha": [[0, 0], [0.12, 1], [0.6, 0.8], [0.9, 0]], "emissive": 3.6, "rotation_deg": [-16, 16], "texture": "flames",
     "flipbook": {{"cols": 4, "rows": 4, "fps": 0, "random_start": true}}, "blend": 0.75, "soft": {fsoft}, "priority": 3}},
    {{"name": "licks", "rate": {l_rate}, "lifetime": [{ll0}, {ll1}], "shape": {{"kind": "disc", "radius": {l_r}}},
     "direction": [0, 1, 0], "spread_deg": 12, "speed": [{ls0}, {ls1}], "gravity": [0, 1.2, 0], "drag": {l_drag},
     "noise": {{"strength": {l_ns}, "frequency": {l_nf}, "speed": {f_nv}}},
     "size": [[0, {lz0}], [0.3, {lz1}], [1, {lz2}]], "size_random": [0.7, 1.3], "color": {licks_c}, "alpha": [[0, 0], [0.2, 0.8], [1, 0]],
     "emissive": 3.2, "rotation_deg": [0, 360], "texture": "puff", "flipbook": {{"cols": 4, "rows": 4, "over_life": true}},
     "blend": 0.8, "soft": {lsoft}, "priority": 2}}
  ],
  "light": {{"color": "{flame}", "intensity": {li}, "range": {lr}, "offset": [0, {lo}, 0], "flicker": {flk}, "flicker_hz": 2.6}}}}"##,
        bed_rate = r(30.0 * n),
        bl0 = r(0.25 * tm),
        bl1 = r(0.45 * tm),
        r_bed = r(r_bed),
        bs0 = r(0.05 * v),
        bs1 = r(0.15 * v),
        bsz0 = r(0.2 * ts),
        bsz1 = r(0.16 * ts),
        bed_a = r(0.6 / n.max(1.0).sqrt()),
        bed_e = r(2.2 / pw(n.max(1.0), 0.35)),
        bsoft = r(0.08 * h),
        f_rate = r(26.0 * nf / tm.max(1.0).sqrt()),
        fl0 = r(0.5 * tm),
        fl1 = r(0.9 * tm),
        fs0 = r(2.0 * v),
        fs1 = r(3.0 * v),
        f_drag = r(9.0 / tm),
        f_ns = r(0.18 * fl * v),
        f_nf = r(2.0 / h),
        f_nv = r(1.6 / tm),
        fz0 = r(0.22 * ts),
        fz1 = r(0.42 * ts * big),
        fz2 = r(0.3 * ts),
        fsoft = r(0.12 * h),
        l_rate = r(9.0 * n),
        ll0 = r(0.3 * tm),
        ll1 = r(0.5 * tm),
        l_r = r(0.5 * radius),
        ls0 = r(1.2 * v),
        ls1 = r(1.8 * v),
        l_drag = r(1.5 / tm),
        l_ns = r(0.35 * fl * v),
        l_nf = r(2.2 / h),
        lz0 = r(0.07 * h),
        lz1 = r(0.1 * h * big),
        lz2 = r(0.03 * h),
        lsoft = r(0.1 * h),
        li = r(1.8 * s.min(30.0).sqrt()),
        lr = r(3.5 * pw(h, 0.6)),
        lo = r(0.35 * h),
        flk = r(a.num("flicker")),
    );
    let k = a.num("embers");
    let sm = a.num("smoke");
    let mut j = template(&text);
    if k > 0.0 {
        let tt = tm.min(3.0);
        let hh = h.min(3.0);
        text = format!(
            r##"{{"name": "embers", "rate": {rate}, "lifetime": [{l0}, {l1}], "shape": {{"kind": "disc", "radius": {rb}}}, "direction": [0, 1, 0], "spread_deg": 20,
              "speed": [{s0}, {s1}], "gravity": [0, 0.3, 0], "drag": {dr}, "noise": {{"strength": {ns}, "frequency": {nf}, "speed": 0.7}},
              "size": [[0, {z0}], [1, {z1}]], "color": {embers_c}, "alpha": [[0, 0], [0.05, 1], [0.7, 0.9], [1, 0]], "emissive": 5,
              "texture": "streak", "stretch": 0.06, "blend": "additive", "priority": 2}}"##,
            rate = r(14.0 * k * n),
            l0 = r(1.2 * tt),
            l1 = r(2.4 * tt),
            rb = r(r_bed),
            s0 = r(1.0 * v),
            s1 = r(2.2 * v),
            dr = r(0.8 / tm),
            ns = r(0.5 * v),
            nf = r(0.9 / h),
            z0 = r(0.03 * hh),
            z1 = r(0.015 * hh),
        );
        edit::emitters(&mut j).push(template(&text));
    }
    if sm > 0.0 {
        let tt = tm.min(2.0);
        let tail = hex_of(hex(soot).unwrap_or([0.18, 0.16, 0.16]).map(|x| (x * 1.6).min(1.0)));
        text = format!(
            r##"{{"name": "smoke", "rate": {rate}, "lifetime": [{l0}, {l1}], "shape": {{"kind": "disc", "radius": {rs}}}, "direction": [0, 1, 0], "spread_deg": 10,
              "speed": [{s0}, {s1}], "drag": {dr}, "gravity": [0, 0.15, 0], "noise": {{"strength": {ns}, "frequency": {nf}, "speed": 0.25}},
              "size": [[0, {z0}], [0.4, {z1}], [1, {z2}]], "size_random": [0.8, 1.25], "color": [[0, "{soot}"], [1, "{tail}"]],
              "alpha": [[0, 0], [0.15, {a0}], [0.5, {a1}], [1, 0]], "emissive": 1, "rotation_deg": [-25, 25], "spin_deg": [-12, 12], "texture": "puff",
              "flipbook": {{"cols": 4, "rows": 4, "over_life": true}}, "blend": "alpha", "soft": {so}, "lit": true, "priority": 0.5}}"##,
            rate = r((2.0 + 5.0 * sm) * nf),
            l0 = r(3.0 * tt),
            l1 = r(4.5 * tt),
            rs = r(0.6 * radius),
            s0 = r(1.4 * v),
            s1 = r(2.0 * v),
            dr = r(1.0 / tm),
            ns = r(0.2 * v),
            nf = r(0.5 / h),
            z0 = r(0.3 * hs),
            z1 = r(0.9 * hs),
            z2 = r(1.8 * hs),
            a0 = r((0.3 + 0.3 * sm) / hs.max(1.0)),
            a1 = r((0.2 + 0.15 * sm) / hs.max(1.0)),
            so = r(0.5 * h),
        );
        edit::emitters(&mut j).push(template(&text));
    }
    hold(&mut j, &mut notes);
    let seed = a.num("seed") as u64;
    let mut made = Made::of(j);
    made.notes = notes;
    made.sound = Some(Box::new(move |scale| crate::sound::fire(radius * scale, seed)));
    made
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

/// `x` to the power `y` (x > 0), deterministically.
fn pw(x: f64, y: f64) -> f64 {
    dmath::exp_f64(y * dmath::ln_f64(x))
}
