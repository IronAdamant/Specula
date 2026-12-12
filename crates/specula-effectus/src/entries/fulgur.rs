//! Lightning and electric arcs (`fulgur`, docs/design/EFFECTUS.md "Lightning, as numbers"):
//!
//! - `lightning` (`Kind::Oneshot`, aliases `sky_lightning`, `lightning_shot`): a return-stroke
//!   discharge with a white-blue 30,000 K plasma core, soft blue corona glow, forked branches, and
//!   a decaying flash light. Strokes are spaced at 0.40 s (above BT.1702's 0.36 s floor) so a
//!   single flash stays within 3 flashes/s; rapid combined flashes are held under WCAG 2.3.1 by
//!   the active Flash Governor (`specula_scintilla::vigil::Governor` / `EffectGovernor`).
//! - `arc` (`Kind::Beam`, aliases `arc_lightning`, `zap`, `electric`, `lightning_stream`): a
//!   sustained electric arc between emitter and target (or `reach` metres along direction) that
//!   re-strikes into a fresh random jagged path every `restrike` seconds (>= 1.0 s).
//!
//! **Size scales the look, never the span or flash timing** (EFFECTUS.md, "Lightning, as numbers"):
//! `size` scales core width, corona glow width, and light range (capped proportionally to `reach`
//! so short bolts never blow past `fill_cap`), leaving `reach`, `restrike`, and stroke spacing in
//! real physical units.

use crate::compose::{Ctx, Made};
use crate::table::{count, num, Entry, Kind, Nature, Parts, Role, Source, Unit};
use specula_core::dmath;

pub(crate) const ENTRIES: &[Entry] = &[
    Entry {
        name: "lightning",
        family: "lightning",
        about: "A lightning discharge: jagged white-blue plasma core, glowing corona, forked branches and flash light; size scales width and glow, governed under WCAG 2.3.1",
        kind: Kind::Oneshot,
        args: &[
            num(Nature::Physical, "reach", "length of the bolt when no target is given", Unit::Metres, 12.0, 1.0, 80.0)
                .means(Source::Calculated("channel span from strike point to cloud or emitter (J13-1)"))
                .src(Source::Own("a mid-height game bolt (EFFECTUS.md, Lightning, as numbers)"), Source::Own("small discharge to storm cloud")),
            num(Nature::Look, "width", "core bolt width (held proportionally to reach so short bolts never overdraw)", Unit::Metres, 0.06, 0.005, 0.4)
                .src(Source::Own("the visible luminous plasma core"), Source::Own("thin spark to heavy bolt")),
            count(Nature::Physical, "strikes", "return strokes in one flash (0.40 s apart, within WCAG 2.3.1)", 2.0, 1.0, 3.0)
                .means(Source::Calculated("discrete return strokes in one lightning flash, held to 1..3 for WCAG 2.3.1 (J13-1, R8-C5/C5-2)"))
                .src(Source::Own("a double-stroke flash"), Source::Own("1 to 3 strokes fits under WCAG 2.3.1's 3 flashes/s ceiling")),
            count(Nature::Look, "branches", "side leaders leaving the main channel", 3.0, 0.0, 8.0)
                .src(Source::Own("a forked storm bolt"), Source::Limit("Scintilla beam branches cap (0..8)")),
            num(Nature::Look, "jag", "midpoint displacement ratio of the channel", Unit::Ratio, 0.32, 0.0, 0.6)
                .src(Source::Own("jagged channel displacement (EFFECTUS.md, Lightning)"), Source::Limit("Scintilla MAX_JAG (0.6)")),
        ],
        roles: &[
            Role { name: "core", default: "#eef6ff", source: Source::Calculated("30,000 K blackbody channel core (J12-2)") },
            Role { name: "glow", default: "#7cb4ff", source: Source::Own("blue-violet ionised corona around the plasma core") },
        ],
        parts: Parts { particles: true, light: true, decal: false, sound: false, behaviour: false },
        behaviour: None,
        constants: &[],
        owed: &[],
        builtin: false,
        flashes_by_design: true,
        make: make_lightning,
    },
    Entry {
        name: "arc",
        family: "lightning",
        about: "A sustained electric arc between two ends: jagged plasma core, soft blue corona and periodic restrikes; size scales width and glow, governed under WCAG 2.3.1",
        kind: Kind::Beam,
        args: &[
            num(Nature::Physical, "reach", "length of the arc when no target is given", Unit::Metres, 2.5, 0.2, 30.0)
                .means(Source::Calculated("discharge channel span between emitter and target (J13-1)"))
                .src(Source::Own("a caster-to-target arc"), Source::Own("hand spark to long beam")),
            num(Nature::Look, "width", "core arc width (held proportionally to reach)", Unit::Metres, 0.02, 0.002, 0.25)
                .src(Source::Own("narrow electric filament"), Source::Own("hairline spark to heavy arc")),
            count(Nature::Look, "branches", "side tendrils off the main arc", 1.0, 0.0, 6.0)
                .src(Source::Own("one side tendril"), Source::Own("clean beam to branching arc")),
            num(Nature::Look, "jag", "midpoint displacement ratio of the arc", Unit::Ratio, 0.28, 0.0, 0.6)
                .src(Source::Own("electric arc jag"), Source::Limit("Scintilla MAX_JAG (0.6)")),
            num(Nature::Look, "restrike", "seconds between new channel shapes (held >= 1.0 s for WCAG 2.3.1)", Unit::Seconds, 1.5, 1.0, 10.0)
                .src(Source::Own("steady restrike cadence under WCAG 2.3.1"), Source::Own("1 s floor keeps restrikes at most 1 Hz")),
        ],
        roles: &[
            Role { name: "core", default: "#f0f7ff", source: Source::Calculated("30,000 K blackbody arc core (J12-2)") },
            Role { name: "glow", default: "#66aaff", source: Source::Own("blue corona halo around the electric arc") },
        ],
        parts: Parts { particles: true, light: true, decal: false, sound: false, behaviour: false },
        behaviour: None,
        constants: &[],
        owed: &[],
        builtin: false,
        flashes_by_design: true,
        make: make_arc,
    },
];

fn r3(x: f64) -> f64 {
    dmath::round_f64(x * 1000.0) / 1000.0
}

fn make_lightning(ctx: &Ctx) -> Made {
    let a = ctx.args;
    let reach = a.num("reach");
    let width = a.num("width");
    let strikes = dmath::round_f64(a.num("strikes")).clamp(1.0, 3.0) as u32;
    let branches = dmath::round_f64(a.num("branches")).clamp(0.0, 8.0) as u32;
    let jag = a.num("jag");
    let size = a.num("size");
    let (core, glow) = (ctx.role("core"), ctx.role("glow"));
    // Hold drawn width proportionally to reach and branch count so short or scaled bolts stay
    // well inside fill_cap at both the framing view and 8 m.
    let branch_div = 1.0 + 0.35 * f64::from(branches);
    let core_w = (width * size).clamp(0.002, (0.025 * reach / branch_div).max(0.002));
    let glow_w = (core_w * 2.8).min((0.070 * reach / branch_div).max(0.005));
    let interval = 0.40;
    let lifetime = 0.14;
    let light_dur = lifetime + f64::from(strikes - 1) * interval;
    let light_int = (12.0 * (reach / 12.0).sqrt()).clamp(4.0, 60.0);
    let light_range = (reach * 0.9 * size.sqrt()).clamp(3.0, 100.0);
    let text = format!(
        r##"{{"description": "Effectus lightning: jagged white-blue plasma core, blue corona glow, forked branches and decaying flash light.",
  "emitters": [
    {{"name": "core", "bursts": [{{"time": 0, "count": 1, "cycles": {strikes}, "interval": {interval}}}], "lifetime": {lifetime},
     "direction": [0, 1, 0], "size": {core_w}, "color": "{core}", "alpha": [[0, 1], [0.55, 0.9], [1, 0]], "emissive": 10,
     "texture": "streak", "blend": "additive", "soft": 0, "priority": 5,
     "beam": {{"segments": 24, "jag": {jag}, "branches": {branches}, "branch_length": 0.38, "reshape": 0, "length": {reach}, "taper": 0.35, "branch_width": 0.45, "branch_taper": 0.1, "branch_brightness": 0.55, "roughness": 0.15, "brightness_end": 0.85}}}},
    {{"name": "glow", "bursts": [{{"time": 0, "count": 1, "cycles": {strikes}, "interval": {interval}}}], "lifetime": {lifetime},
     "direction": [0, 1, 0], "size": {glow_w}, "color": "{glow}", "alpha": [[0, 0.55], [0.45, 0.38], [1, 0]], "emissive": 3.5,
     "texture": "soft", "blend": "additive", "soft": 0, "priority": 4,
     "beam": {{"segments": 24, "jag": {jag}, "branches": 0, "branch_length": 0.38, "reshape": 0, "length": {reach}, "taper": 0.4, "branch_width": 0.45, "branch_taper": 0.15, "branch_brightness": 0.45, "roughness": 0.15, "brightness_end": 0.75}}}}
  ],
  "light": {{"color": "{glow}", "intensity": {light_int}, "range": {light_range}, "offset": [0, {offset_y}, 0], "duration": {light_dur}, "flicker": 0, "flicker_hz": 0}}}}"##,
        core_w = r3(core_w),
        glow_w = r3(glow_w),
        jag = r3(jag),
        reach = r3(reach),
        light_int = r3(light_int),
        light_range = r3(light_range),
        offset_y = r3((reach * 0.25).min(6.0)),
        light_dur = r3(light_dur),
    );
    Made::of(super::template(&text))
}

fn make_arc(ctx: &Ctx) -> Made {
    let a = ctx.args;
    let reach = a.num("reach");
    let width = a.num("width");
    let branches = dmath::round_f64(a.num("branches")).clamp(0.0, 6.0) as u32;
    let jag = a.num("jag");
    let restrike = a.num("restrike");
    let size = a.num("size");
    let (core, glow) = (ctx.role("core"), ctx.role("glow"));
    let branch_div = 1.0 + 0.35 * f64::from(branches);
    let core_w = (width * size).clamp(0.002, (0.022 * reach / branch_div).max(0.002));
    let glow_w = (core_w * 3.0).min((0.065 * reach / branch_div).max(0.005));
    let light_int = (2.5 * (reach / 2.5).sqrt()).clamp(0.8, 25.0);
    let light_range = (reach * 1.4 * size.sqrt()).clamp(1.5, 60.0);
    let text = format!(
        r##"{{"description": "Effectus electric arc: jagged white-blue plasma filament, soft blue corona and periodic restrikes.",
  "emitters": [
    {{"name": "core", "bursts": [{{"time": 0, "count": 1, "cycles": 0, "interval": {restrike}}}], "lifetime": {restrike},
     "direction": [0, 1, 0], "size": {core_w}, "color": "{core}", "alpha": [[0, 0.95], [0.5, 0.85], [0.95, 0.7], [1, 0]], "emissive": 8,
     "texture": "streak", "blend": "additive", "soft": 0, "priority": 5,
     "beam": {{"segments": 20, "jag": {jag}, "branches": {branches}, "branch_length": 0.32, "reshape": 0, "length": {reach}, "taper": 0.75, "branch_width": 0.45, "branch_taper": 0.15, "branch_brightness": 0.5, "roughness": 0.12, "brightness_end": 0.9}}}},
    {{"name": "glow", "bursts": [{{"time": 0, "count": 1, "cycles": 0, "interval": {restrike}}}], "lifetime": {restrike},
     "direction": [0, 1, 0], "size": {glow_w}, "color": "{glow}", "alpha": [[0, 0.5], [0.5, 0.4], [0.95, 0.3], [1, 0]], "emissive": 3,
     "texture": "soft", "blend": "additive", "soft": 0, "priority": 4,
     "beam": {{"segments": 20, "jag": {jag}, "branches": 0, "branch_length": 0.32, "reshape": 0, "length": {reach}, "taper": 0.8, "branch_width": 0.45, "branch_taper": 0.2, "branch_brightness": 0.4, "roughness": 0.12, "brightness_end": 0.85}}}}
  ],
  "light": {{"color": "{glow}", "intensity": {light_int}, "range": {light_range}, "offset": [0, {offset_y}, 0], "flicker": 0.15, "flicker_hz": 2.4}}}}"##,
        restrike = r3(restrike),
        core_w = r3(core_w),
        glow_w = r3(glow_w),
        jag = r3(jag),
        reach = r3(reach),
        light_int = r3(light_int),
        light_range = r3(light_range),
        offset_y = r3((reach * 0.5).min(4.0)),
    );
    Made::of(super::template(&text))
}
