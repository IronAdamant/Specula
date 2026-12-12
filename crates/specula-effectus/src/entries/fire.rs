//! Fire: a buoyant diffusion flame, by its size, height, smoke, embers and flicker.
//!
//! The model:
//! - **Flame length** follows Heskestad's full correlation `L = 0.23 Q^(2/5) − 1.02 D` (J11-4,
//!   "Same, simplified"; R8-C3/C3-3), with heat release `Q` scaling with burning area (`Q = Q_ref
//!   s²`, `s = radius / 0.16`, `Q_ref = 79.9 kW` at `D_ref = 0.32 m`), normalised to `1.0` at the
//!   default brazier; rise speeds and times as the square root of L (buoyancy: Froude). A larger
//!   fire is more tongues, each smaller than the whole (a tongue's size as L^0.48: an exponent
//!   fitted by eye, not a law), not one small fire blown up; the count is held under one
//!   instance's fill.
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
use crate::table::{flag, num, Behaviour, Constant, Entry, Kind, Narrowed, Nature, Owed, Parts, Role, Source, Unit, BOOL_RANGE, OWN_UNWRITTEN, OWN_UNWRITTEN_CONSTANT, SIZE};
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
        constants: CONSTANTS,
        owed: OWED,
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

// ---------------------------------------------------------------------------------------------
// The fire's own numbers, named (EFFECTUS.md, "Each number's source", 1(b) and 2.4; build item
// B). The composer below reads each from its constant and writes none as a literal; its
// templates take every number but 1(b)'s structural forms by a placeholder. A curve's constant
// holds its keys as (place, value) pairs, one after the other; a pair's, its two ends. The laws
// in "times": s = radius / `fire.law.radius_ref`; h = s^`flame_length_exp` × height (the flame
// length in L₀); √L = h^`buoyant_exp` (the code's `v` and `tm`); ts = h^`tongue_exp`; hs =
// h^`puff_exp`; n = max(s, `count_floor`)^`count_exp`; nf = max(s, `count_floor`)^
// `flames_count_exp`; big = min(max(s, 1)^`big_exp`, `big_max`); fl = flicker / `flicker_ref`;
// b the blend from tongues to sheets; eddies = 1 − `eddies_slow` × b.

/// E1 of EFFECTUS.md 2.4.
const E1: Source = Source::Own(
    "E1: a size, time, speed or count of the default fire chosen by eye (fire.rs: the factor of the eddies, the sheets' count and every size are the engine's own)",
);
/// E2 of EFFECTUS.md 2.4.
const E2: Source = Source::Own("E2: held so that the measured flash check passes (the lead's decisions of 2026-11-28)");
/// E3 of EFFECTUS.md 2.4.
const E3: Source = Source::Own("E3: a count held under one instance's fill at 8 m");

const RADIUS_REF: Constant = Constant { name: "fire.law.radius_ref", values: &[0.16], unit: Unit::Metres, times: "", source: Source::Own("a brazier's bowl") };
const FLAME_LENGTH_EXP: Constant = Constant {
    name: "fire.law.flame_length_exp",
    values: &[0.8],
    unit: Unit::Ratio,
    times: "s",
    source: Source::Calculated("Heskestad's L ~ Q^(2/5) (J11-4) with Q ~ area, a larger bed of the same fuel: L ~ s^0.8; with heat_release it serves only height_ratio's natural flame (EFFECTUS.md 2.2)"),
};
const FLAME_LENGTH_REF: Constant = Constant {
    name: "fire.law.flame_length_ref",
    values: &[0.280],
    unit: Unit::Metres,
    times: "",
    source: Source::Own("L0, the drawn default flame's 50% luminous height over black (tau = 0.1, 2.5 mm pixel, nearest texel; EFFECTUS.md 2.5, tests/flamma.rs)"),
};
const HESKESTAD_COEFF: Constant = Constant {
    name: "fire.law.heskestad_coeff",
    values: &[0.23],
    unit: Unit::Ratio,
    times: "Q^(2/5), Q in kW",
    source: Source::Filed { file: "J11", section: "J11-4", row: "Same, simplified" },
};
const HESKESTAD_Q_EXP: Constant = Constant {
    name: "fire.law.heskestad_q_exp",
    values: &[0.4],
    unit: Unit::Ratio,
    times: "Q in kW (2/5)",
    source: Source::Filed { file: "J11", section: "J11-4", row: "Same, simplified" },
};
const HESKESTAD_DIAM: Constant = Constant {
    name: "fire.law.heskestad_diam",
    values: &[1.02],
    unit: Unit::Ratio,
    times: "D = 2 radius in metres",
    source: Source::Filed { file: "J11", section: "J11-4", row: "Same, simplified" },
};
const HESKESTAD_Q_REF: Constant = Constant {
    name: "fire.law.heskestad_q_ref",
    values: &[79.9],
    unit: Unit::Kilowatts,
    times: "s² (Q ~ area, 1 MW/m² pool fire at radius 0.16 m)",
    source: Source::Calculated("Q_ref = ((1.0 + 1.02 * 0.32) / 0.23)^(5/2) = 79.9 kW at D_ref = 0.32 m so L(Q_ref, D_ref) = 1.000 m (J11-4; EFFECTUS.md 2.2)"),
};
const BUOYANT_EXP: Constant = Constant { name: "fire.law.buoyant_exp", values: &[0.5], unit: Unit::Ratio, times: "h", source: Source::Own("the law of buoyancy (Froude): speeds and times as √L") };
const TONGUE_EXP: Constant = Constant { name: "fire.law.tongue_exp", values: &[0.48], unit: Unit::Ratio, times: "h", source: Source::Own("an exponent fitted by eye, not a law") };
const PUFF_EXP: Constant = Constant { name: "fire.law.puff_exp", values: &[0.3], unit: Unit::Ratio, times: "h", source: E1 };
const COUNT_FLOOR: Constant = Constant { name: "fire.law.count_floor", values: &[0.25], unit: Unit::Ratio, times: "s", source: E3 };
const COUNT_EXP: Constant = Constant { name: "fire.law.count_exp", values: &[0.5], unit: Unit::Ratio, times: "max(s, count_floor)", source: E3 };
const FLAMES_COUNT_EXP: Constant = Constant { name: "fire.law.flames_count_exp", values: &[0.12], unit: Unit::Ratio, times: "max(s, count_floor)", source: E3 };
const BIG_EXP: Constant = Constant { name: "fire.law.big_exp", values: &[0.25], unit: Unit::Ratio, times: "max(s, 1)", source: E1 };
const BIG_MAX: Constant = Constant { name: "fire.law.big_max", values: &[2.0], unit: Unit::Ratio, times: "", source: E1 };
const FLICKER_REF: Constant = Constant { name: "fire.law.flicker_ref", values: &[0.22], unit: Unit::Ratio, times: "", source: Source::Own("the default flicker") };
const SHEETS_FROM: Constant = Constant {
    name: "fire.law.sheets_from",
    values: &[2.5],
    unit: Unit::Ratio,
    times: "s (radius 0.4 m)",
    source: Source::Own("where the tongues begin to give way to sheets (EFFECTUS.md, \"The look, round 4\")"),
};
const SHEETS_TO: Constant = Constant {
    name: "fire.law.sheets_to",
    values: &[6.25],
    unit: Unit::Ratio,
    times: "s (radius 1 m)",
    source: Source::Own("where the flame is all sheets (EFFECTUS.md, \"The look, round 4\")"),
};
const PUFFING: Constant = Constant {
    name: "fire.law.puffing",
    values: &[1.5],
    unit: Unit::HertzRootMetres,
    times: "1/√D, D = 2 radius in metres",
    source: Source::Filed { file: "R8-C3", section: "C3-1", row: "The coefficient 1.5" },
};
const EDDIES_SLOW: Constant = Constant {
    name: "fire.law.eddies_slow",
    values: &[0.7],
    unit: Unit::Ratio,
    times: "b",
    source: Source::Own("Taylor's frozen turbulence in kind: the engine's own estimate of the factor, held by the measured flash check"),
};

const BED_RADIUS: Constant = Constant { name: "fire.bed.radius", values: &[0.75], unit: Unit::Ratio, times: "radius", source: E1 };
const DARK_MIX: Constant = Constant { name: "fire.dark.mix", values: &[0.55], unit: Unit::Ratio, times: "ember to soot", source: E1 };
const SHEETS_DARK_MIX: Constant = Constant { name: "fire.sheets.dark.mix", values: &[0.5], unit: Unit::Ratio, times: "ember to soot", source: E1 };
const CARRIED_SWAY: Constant = Constant {
    name: "fire.carried.sway",
    values: &[1.6, 0.6],
    unit: Unit::Ratio,
    times: "the tongues' curl: strength, frequency",
    source: Source::Own("a slower, wider curl for a torch held"),
};

/// A cooling curve's numbers (EFFECTUS.md 2.4, `fire.cooling.*`): its stops' θ, the law's `k`,
/// `ambient` and `power` ([`Cooling`]), and its keys.
struct Cool {
    stops: Constant,
    k: Constant,
    ambient: Constant,
    power: Constant,
    keys: Constant,
}

impl Cool {
    fn cooling(&self) -> Cooling {
        Cooling { k: self.k.one() as f32, ambient: self.ambient.one() as f32, power: self.power.one() as f32 }
    }
    fn keys(&self) -> usize {
        self.keys.one() as usize
    }
}

const COOL_BED: Cool = Cool {
    stops: Constant { name: "fire.cooling.bed.stops", values: &[1.0, 0.6], unit: Unit::Ratio, times: "θ of core, flame", source: Source::Own("the bed is the hottest and cools little") },
    k: Constant { name: "fire.cooling.bed.k", values: &[1.0], unit: Unit::Ratio, times: "u", source: Source::Own("the bed is the hottest and cools little") },
    ambient: Constant { name: "fire.cooling.bed.ambient", values: &[0.75], unit: Unit::Ratio, times: "", source: Source::Own("the bed is the hottest and cools little") },
    power: Constant { name: "fire.cooling.bed.power", values: &[1.5], unit: Unit::Ratio, times: "θ", source: Source::Own("the bed is the hottest and cools little") },
    keys: Constant { name: "fire.cooling.bed.keys", values: &[3.0], unit: Unit::Count, times: "", source: Source::Own("the bed is the hottest and cools little") },
};
/// The cooling law's form is Newton's (`heat.rs`); its numbers by eye.
const NEWTON_BY_EYE: Source = Source::Own("the cooling law's form is Newton's (heat.rs); its numbers by eye");
const COOL_FLAMES: Cool = Cool {
    stops: Constant { name: "fire.cooling.flames.stops", values: &[1.0, 0.75, 0.5, 0.25], unit: Unit::Ratio, times: "θ of core, flame, ember, dark", source: NEWTON_BY_EYE },
    k: Constant { name: "fire.cooling.flames.k", values: &[2.4], unit: Unit::Ratio, times: "u", source: NEWTON_BY_EYE },
    ambient: Constant { name: "fire.cooling.flames.ambient", values: &[0.12], unit: Unit::Ratio, times: "", source: NEWTON_BY_EYE },
    power: Constant { name: "fire.cooling.flames.power", values: &[1.4], unit: Unit::Ratio, times: "θ", source: NEWTON_BY_EYE },
    keys: Constant { name: "fire.cooling.flames.keys", values: &[7.0], unit: Unit::Count, times: "", source: NEWTON_BY_EYE },
};
/// A lick or an ember starts cooler.
const STARTS_COOLER: Source = Source::Own("a lick or an ember starts cooler");
const COOL_LICKS: Cool = Cool {
    stops: Constant { name: "fire.cooling.licks.stops", values: &[1.0, 0.55, 0.3], unit: Unit::Ratio, times: "θ of flame, ember, dark", source: STARTS_COOLER },
    k: Constant { name: "fire.cooling.licks.k", values: &[2.0], unit: Unit::Ratio, times: "u", source: STARTS_COOLER },
    ambient: Constant { name: "fire.cooling.licks.ambient", values: &[0.15], unit: Unit::Ratio, times: "", source: STARTS_COOLER },
    power: Constant { name: "fire.cooling.licks.power", values: &[1.4], unit: Unit::Ratio, times: "θ", source: STARTS_COOLER },
    keys: Constant { name: "fire.cooling.licks.keys", values: &[5.0], unit: Unit::Count, times: "", source: STARTS_COOLER },
};
const COOL_EMBERS: Cool = Cool {
    stops: Constant { name: "fire.cooling.embers.stops", values: &[1.0, 0.6, 0.35], unit: Unit::Ratio, times: "θ of flame, ember, dark", source: STARTS_COOLER },
    k: Constant { name: "fire.cooling.embers.k", values: &[1.4], unit: Unit::Ratio, times: "u", source: STARTS_COOLER },
    ambient: Constant { name: "fire.cooling.embers.ambient", values: &[0.3], unit: Unit::Ratio, times: "", source: STARTS_COOLER },
    power: Constant { name: "fire.cooling.embers.power", values: &[1.2], unit: Unit::Ratio, times: "θ", source: STARTS_COOLER },
    keys: Constant { name: "fire.cooling.embers.keys", values: &[4.0], unit: Unit::Count, times: "", source: STARTS_COOLER },
};
const COOL_SHEETS: Cool = Cool {
    stops: Constant { name: "fire.cooling.sheets.stops", values: &[1.0, 0.8, 0.5, 0.25], unit: Unit::Ratio, times: "θ of core, flame, ember, dark", source: NEWTON_BY_EYE },
    k: Constant { name: "fire.cooling.sheets.k", values: &[1.8], unit: Unit::Ratio, times: "u", source: NEWTON_BY_EYE },
    ambient: Constant { name: "fire.cooling.sheets.ambient", values: &[0.2], unit: Unit::Ratio, times: "", source: NEWTON_BY_EYE },
    power: Constant { name: "fire.cooling.sheets.power", values: &[1.2], unit: Unit::Ratio, times: "θ", source: NEWTON_BY_EYE },
    keys: Constant { name: "fire.cooling.sheets.keys", values: &[6.0], unit: Unit::Count, times: "", source: NEWTON_BY_EYE },
};

/// No glow wider than the bowl, whose blobs flash at a large `size`.
const BED_BOWL: Source = Source::Own("no glow wider than the bowl, whose few large blobs would each flash at a large size (E2)");
const BED_RATE: Constant = Constant { name: "fire.bed.rate", values: &[30.0], unit: Unit::PerSecond, times: "n", source: E3 };
const BED_LIFETIME: Constant = Constant { name: "fire.bed.lifetime", values: &[0.25, 0.45], unit: Unit::Seconds, times: "√L", source: E1 };
const BED_SPEED: Constant = Constant { name: "fire.bed.speed", values: &[0.05, 0.15], unit: Unit::MetresPerSecond, times: "√L", source: E1 };
const BED_SIZE: Constant = Constant { name: "fire.bed.size", values: &[0.0, 0.2, 1.0, 0.16], unit: Unit::Metres, times: "ts, at most fire.bed.size.cap × radius", source: BED_BOWL };
const BED_SIZE_CAP: Constant = Constant { name: "fire.bed.size.cap", values: &[1.25, 1.0], unit: Unit::Ratio, times: "radius", source: BED_BOWL };
const BED_SIZE_RANDOM: Constant = Constant { name: "fire.bed.size_random", values: &[0.8, 1.2], unit: Unit::Ratio, times: "", source: E1 };
const BED_ALPHA: Constant = Constant { name: "fire.bed.alpha", values: &[0.0, 0.0, 0.25, 0.6, 1.0, 0.0], unit: Unit::Ratio, times: "1 / √max(n, 1) (the middle key's value)", source: E1 };
const BED_EMISSIVE: Constant = Constant { name: "fire.bed.emissive", values: &[2.2], unit: Unit::Ratio, times: "1 / max(n, 1)^fire.bed.emissive.exp", source: E1 };
const BED_EMISSIVE_EXP: Constant = Constant { name: "fire.bed.emissive.exp", values: &[0.35], unit: Unit::Ratio, times: "max(n, 1)", source: E1 };
const BED_EMISSIVE_SHEETS: Constant = Constant { name: "fire.bed.emissive.sheets", values: &[1.6], unit: Unit::Ratio, times: "b (the glow the sheets' bed is drawn at)", source: E1 };
const BED_BLEND: Constant = Constant { name: "fire.bed.blend", values: &[0.6], unit: Unit::Ratio, times: "", source: E1 };
const BED_SOFT: Constant = Constant { name: "fire.bed.soft", values: &[0.08], unit: Unit::Metres, times: "h", source: E1 };
const BED_PRIORITY: Constant = Constant { name: "fire.bed.priority", values: &[3.0], unit: Unit::Ratio, times: "", source: E1 };

const FLAMES_RATE: Constant = Constant { name: "fire.flames.rate", values: &[26.0], unit: Unit::PerSecond, times: "nf / √max(√L, 1) × (1 − b)", source: E3 };
const FLAMES_LIFETIME: Constant = Constant { name: "fire.flames.lifetime", values: &[0.5, 0.9], unit: Unit::Seconds, times: "√L", source: E1 };
const FLAMES_SPEED: Constant = Constant { name: "fire.flames.speed", values: &[2.0, 3.0], unit: Unit::MetresPerSecond, times: "√L", source: E1 };
const FLAMES_SPREAD: Constant = Constant { name: "fire.flames.spread_deg", values: &[6.0], unit: Unit::Degrees, times: "", source: E1 };
const FLAMES_GRAVITY: Constant = Constant { name: "fire.flames.gravity", values: &[0.9], unit: Unit::MetresPerSecondSquared, times: "height (up)", source: Source::Own("buoyancy, by eye") };
const FLAMES_DRAG: Constant = Constant { name: "fire.flames.drag", values: &[9.0], unit: Unit::PerSecond, times: "1/√L", source: Source::Own("held near the bed by drag, so the base stays put") };
const FLAMES_NOISE_STRENGTH: Constant = Constant { name: "fire.flames.noise.strength", values: &[0.25], unit: Unit::MetresPerSecond, times: "sway × fl^exp × √L", source: E1 };
const FLAMES_NOISE_STRENGTH_EXP: Constant = Constant { name: "fire.flames.noise.strength_exp", values: &[1.5], unit: Unit::Ratio, times: "fl", source: E1 };
const FLAMES_NOISE_FREQUENCY: Constant = Constant { name: "fire.flames.noise.frequency", values: &[2.0], unit: Unit::PerMetre, times: "sway / h", source: E1 };
const FLAMES_NOISE_SPEED: Constant = Constant { name: "fire.flames.noise.speed", values: &[1.6], unit: Unit::PerSecond, times: "1/√L", source: E1 };
const FLAMES_SIZE: Constant = Constant { name: "fire.flames.size", values: &[0.0, 0.22, 0.35, 0.42, 1.0, 0.3], unit: Unit::Metres, times: "ts × √height (× big at the middle key)", source: E1 };
const FLAMES_SIZE_RANDOM: Constant = Constant { name: "fire.flames.size_random", values: &[0.6, 1.4], unit: Unit::Ratio, times: "", source: E1 };
const FLAMES_ALPHA: Constant = Constant { name: "fire.flames.alpha", values: &[0.0, 0.0, 0.12, 1.0, 0.5, 0.85, 0.8, 0.35, 1.0, 0.0], unit: Unit::Ratio, times: "", source: E1 };
const FLAMES_EMISSIVE: Constant = Constant { name: "fire.flames.emissive", values: &[3.4], unit: Unit::Ratio, times: "", source: E1 };
const FLAMES_ROTATION: Constant = Constant { name: "fire.flames.rotation_deg", values: &[-16.0, 16.0], unit: Unit::Degrees, times: "", source: E1 };
const FLAMES_FPS: Constant = Constant { name: "fire.flames.fps", values: &[2.5], unit: Unit::PerSecond, times: "fl", source: E1 };
const FLAMES_BLEND: Constant = Constant {
    name: "fire.flames.blend",
    values: &[0.55],
    unit: Unit::Ratio,
    times: "",
    source: Source::Own("the opacity of a flame as its emissivity, e = 1 - exp(-k w): more cover than glow; the blend's number by eye"),
};
const FLAMES_FLIPBOOK: Constant = Constant { name: "fire.flames.flipbook", values: &[4.0, 4.0], unit: Unit::Count, times: "cols, rows", source: Source::Limit("the flames texture's atlas (specula-scintilla textures.rs)") };
const FLAMES_SOFT: Constant = Constant { name: "fire.flames.soft", values: &[0.12], unit: Unit::Metres, times: "h", source: E1 };
const FLAMES_PRIORITY: Constant = Constant { name: "fire.flames.priority", values: &[3.0], unit: Unit::Ratio, times: "", source: E1 };

const LICKS_RATE: Constant = Constant { name: "fire.licks.rate", values: &[9.0], unit: Unit::PerSecond, times: "n × (1 − b)", source: E3 };
const LICKS_LIFETIME: Constant = Constant { name: "fire.licks.lifetime", values: &[0.3, 0.5], unit: Unit::Seconds, times: "√L", source: E1 };
const LICKS_SPEED: Constant = Constant { name: "fire.licks.speed", values: &[1.2, 1.8], unit: Unit::MetresPerSecond, times: "√L", source: E1 };
const LICKS_SPREAD: Constant = Constant { name: "fire.licks.spread_deg", values: &[12.0], unit: Unit::Degrees, times: "", source: E1 };
const LICKS_DISC: Constant = Constant { name: "fire.licks.disc", values: &[0.5], unit: Unit::Ratio, times: "radius", source: E1 };
const LICKS_GRAVITY: Constant = Constant { name: "fire.licks.gravity", values: &[1.2], unit: Unit::MetresPerSecondSquared, times: "(up)", source: E1 };
const LICKS_DRAG: Constant = Constant { name: "fire.licks.drag", values: &[1.5], unit: Unit::PerSecond, times: "1/√L", source: E1 };
/// Licks are torn off the tips, not thrown.
const LICKS_HELD: Source = Source::Own("held under the tongues' own curl, so a high flicker does not set pieces drifting off on their own");
const LICKS_NOISE_STRENGTH: Constant = Constant { name: "fire.licks.noise.strength", values: &[0.3], unit: Unit::MetresPerSecond, times: "min(fl, cap)^exp × √L", source: LICKS_HELD };
const LICKS_NOISE_STRENGTH_CAP: Constant = Constant { name: "fire.licks.noise.strength_cap", values: &[1.8], unit: Unit::Ratio, times: "fl", source: LICKS_HELD };
const LICKS_NOISE_STRENGTH_EXP: Constant = Constant { name: "fire.licks.noise.strength_exp", values: &[1.2], unit: Unit::Ratio, times: "fl", source: LICKS_HELD };
const LICKS_NOISE_FREQUENCY: Constant = Constant { name: "fire.licks.noise.frequency", values: &[2.2], unit: Unit::PerMetre, times: "1/h", source: LICKS_HELD };
const LICKS_SIZE: Constant = Constant { name: "fire.licks.size", values: &[0.0, 0.07, 0.3, 0.1, 1.0, 0.03], unit: Unit::Metres, times: "h (× big at the middle key)", source: E1 };
const LICKS_SIZE_RANDOM: Constant = Constant { name: "fire.licks.size_random", values: &[0.7, 1.3], unit: Unit::Ratio, times: "", source: E1 };
const LICKS_ALPHA: Constant = Constant { name: "fire.licks.alpha", values: &[0.0, 0.0, 0.2, 0.8, 0.7, 0.4, 1.0, 0.0], unit: Unit::Ratio, times: "", source: E1 };
const LICKS_EMISSIVE: Constant = Constant { name: "fire.licks.emissive", values: &[3.0], unit: Unit::Ratio, times: "", source: E1 };
const LICKS_FLIPBOOK: Constant = Constant { name: "fire.licks.flipbook", values: &[4.0, 4.0], unit: Unit::Count, times: "cols, rows", source: Source::Limit("the billow texture's atlas (specula-scintilla textures.rs)") };
const LICKS_BLEND: Constant = Constant { name: "fire.licks.blend", values: &[0.8], unit: Unit::Ratio, times: "", source: E1 };
const LICKS_SOFT: Constant = Constant { name: "fire.licks.soft", values: &[0.1], unit: Unit::Metres, times: "h", source: E1 };
const LICKS_PRIORITY: Constant = Constant { name: "fire.licks.priority", values: &[2.0], unit: Unit::Ratio, times: "", source: E1 };

const LIGHT_BRAZIER: Constant = Constant {
    name: "fire.light.brazier",
    values: &[0.6],
    unit: Unit::Ratio,
    times: "A(S) × height",
    source: Source::Own("the most that leaves the ground under it orange, not washed to cream, by day"),
};
const LIGHT_AREA_EXP: Constant = Constant {
    name: "fire.light.area_exp",
    values: &[1.8, 1.2],
    unit: Unit::Ratio,
    times: "S = radius / radius_ref × size: to a brazier, above it",
    source: Source::Calculated(
        "1.8: the flame's projected area as drawn, radius × flame length with L ~ S^0.8 by Heskestad's law (J11-4, as fire.law.flame_length_exp), so S × S^0.8 (EFFECTUS.md, \"The look, round 4\", fire's light); 1.2: the engine's own, a compromise, said (the engine's lights are not in the units of real daylight)",
    ),
};
const LIGHT_MAX: Constant = Constant { name: "fire.light.max", values: &[1000.0], unit: Unit::Ratio, times: "", source: Source::Limit("the effect format's ceiling of a light's intensity") };
const LIGHT_FALL: Constant = Constant { name: "fire.light.fall", values: &[0.05], unit: Unit::Ratio, times: "", source: Source::Own("the reach where the light falls to a twentieth (EFFECTUS.md, \"The look, round 4\")") };
const LIGHT_MIN_RANGE: Constant = Constant { name: "fire.light.min_range", values: &[0.3], unit: Unit::Metres, times: "", source: OWN_UNWRITTEN_CONSTANT };
const LIGHT_OFFSET: Constant = Constant {
    name: "fire.light.offset",
    values: &[0.6, 0.03],
    unit: Unit::Metres,
    times: "h, at least the second",
    source: Source::Own("the flame's centre of brightness"),
};
const LIGHT_BREATH_MAX: Constant = Constant { name: "fire.light.breath_max", values: &[2.6], unit: Unit::Hertz, times: "", source: Source::Own("under the flash rule's 3 a second") };

/// A torch's head: a compact knot of the hottest flame, so the fire has a source.
const HEAD: Source = Source::Own("a compact knot of the hottest flame, so the fire has a source");
const HEAD_RATE: Constant = Constant { name: "fire.head.rate", values: &[24.0], unit: Unit::PerSecond, times: "n", source: HEAD };
const HEAD_LIFETIME: Constant = Constant { name: "fire.head.lifetime", values: &[0.25, 0.4], unit: Unit::Seconds, times: "", source: HEAD };
const HEAD_SPHERE: Constant = Constant { name: "fire.head.sphere", values: &[0.55], unit: Unit::Ratio, times: "radius", source: HEAD };
const HEAD_SPEED: Constant = Constant { name: "fire.head.speed", values: &[0.02, 0.08], unit: Unit::MetresPerSecond, times: "", source: HEAD };
const HEAD_SIZE: Constant = Constant { name: "fire.head.size", values: &[0.0, 1.5, 1.0, 1.1], unit: Unit::Ratio, times: "radius (the values)", source: HEAD };
const HEAD_SIZE_RANDOM: Constant = Constant { name: "fire.head.size_random", values: &[0.8, 1.2], unit: Unit::Ratio, times: "", source: HEAD };
const HEAD_ALPHA: Constant = Constant { name: "fire.head.alpha", values: &[0.0, 0.0, 0.3, 0.9, 1.0, 0.0], unit: Unit::Ratio, times: "", source: HEAD };
const HEAD_EMISSIVE: Constant = Constant { name: "fire.head.emissive", values: &[2.6], unit: Unit::Ratio, times: "", source: HEAD };
const HEAD_BLEND: Constant = Constant { name: "fire.head.blend", values: &[0.35], unit: Unit::Ratio, times: "", source: HEAD };
const HEAD_SOFT: Constant = Constant { name: "fire.head.soft", values: &[0.5], unit: Unit::Ratio, times: "radius", source: HEAD };
const HEAD_PRIORITY: Constant = Constant { name: "fire.head.priority", values: &[3.0], unit: Unit::Ratio, times: "", source: HEAD };

/// A coal's glow, not a spark's white.
const COAL: Source = Source::Own("a coal's glow, not a spark's white");
const EMBERS_CAPS: Constant = Constant { name: "fire.embers.caps", values: &[3.0, 3.0], unit: Unit::Ratio, times: "√L, h: each at most", source: E1 };
const EMBERS_RATE: Constant = Constant { name: "fire.embers.rate", values: &[9.0], unit: Unit::PerSecond, times: "embers × n", source: E3 };
const EMBERS_LIFETIME: Constant = Constant { name: "fire.embers.lifetime", values: &[1.2, 2.4], unit: Unit::Seconds, times: "capped √L", source: E1 };
const EMBERS_SPREAD: Constant = Constant { name: "fire.embers.spread_deg", values: &[20.0], unit: Unit::Degrees, times: "", source: E1 };
const EMBERS_SPEED: Constant = Constant { name: "fire.embers.speed", values: &[1.0, 2.2], unit: Unit::MetresPerSecond, times: "√L", source: E1 };
const EMBERS_GRAVITY: Constant = Constant { name: "fire.embers.gravity", values: &[0.3], unit: Unit::MetresPerSecondSquared, times: "(up)", source: E1 };
const EMBERS_DRAG: Constant = Constant { name: "fire.embers.drag", values: &[0.8], unit: Unit::PerSecond, times: "1/√L", source: E1 };
const EMBERS_NOISE_STRENGTH: Constant = Constant { name: "fire.embers.noise.strength", values: &[0.5], unit: Unit::MetresPerSecond, times: "√L", source: E2 };
const EMBERS_NOISE_FREQUENCY: Constant = Constant { name: "fire.embers.noise.frequency", values: &[0.9], unit: Unit::PerMetre, times: "1/h", source: E2 };
const EMBERS_NOISE_SPEED: Constant = Constant { name: "fire.embers.noise.speed", values: &[0.7], unit: Unit::PerSecond, times: "eddies", source: E2 };
const EMBERS_SIZE: Constant = Constant { name: "fire.embers.size", values: &[0.0, 0.035, 1.0, 0.018], unit: Unit::Metres, times: "capped h (the values)", source: E1 };
const EMBERS_SIZE_RANDOM: Constant = Constant { name: "fire.embers.size_random", values: &[0.4, 1.8], unit: Unit::Ratio, times: "", source: COAL };
const EMBERS_ALPHA: Constant = Constant { name: "fire.embers.alpha", values: &[0.0, 0.0, 0.05, 1.0, 0.7, 0.8, 1.0, 0.0], unit: Unit::Ratio, times: "", source: COAL };
const EMBERS_EMISSIVE: Constant = Constant { name: "fire.embers.emissive", values: &[2.2], unit: Unit::Ratio, times: "", source: COAL };
const EMBERS_STRETCH: Constant = Constant { name: "fire.embers.stretch", values: &[0.025], unit: Unit::Seconds, times: "", source: COAL };
const EMBERS_PRIORITY: Constant = Constant { name: "fire.embers.priority", values: &[2.0], unit: Unit::Ratio, times: "", source: E1 };

const SMOKE_CAP: Constant = Constant { name: "fire.smoke.cap", values: &[2.0], unit: Unit::Ratio, times: "√L: at most", source: E1 };
const SMOKE_TAIL_GAIN: Constant = Constant { name: "fire.smoke.tail_gain", values: &[1.6], unit: Unit::Ratio, times: "soot", source: Source::Own("the smoke's tail, the soot's colour brightened (DERIVED_BY_A_GAIN)") };
const SMOKE_TAIL_FALLBACK: Constant = Constant {
    name: "fire.smoke.tail_gain.fallback",
    values: &[0.18, 0.16, 0.16],
    unit: Unit::Colour,
    times: "a soot colour that does not read",
    source: Source::Own("a dark grey for a soot colour that does not read"),
};
/// From none at `smoke` 0, full by a quarter.
const SMOKE_FADE_IN: Source = Source::Own("from none at smoke 0 (no base rate that would appear at once), full by a quarter");
const SMOKE_RATE: Constant = Constant { name: "fire.smoke.rate", values: &[2.0, 5.0], unit: Unit::PerSecond, times: "(the first + the second × smoke) × min(smoke / full_at, 1) × nf / (1 + sheets × b)", source: SMOKE_FADE_IN };
const SMOKE_RATE_FULL_AT: Constant = Constant { name: "fire.smoke.rate.full_at", values: &[0.25], unit: Unit::Ratio, times: "smoke", source: SMOKE_FADE_IN };
const SMOKE_RATE_SHEETS: Constant = Constant { name: "fire.smoke.rate.sheets", values: &[0.6], unit: Unit::Ratio, times: "b", source: E1 };
const SMOKE_LIFETIME: Constant = Constant { name: "fire.smoke.lifetime", values: &[3.0, 4.5], unit: Unit::Seconds, times: "capped √L", source: E1 };
const SMOKE_SPREAD: Constant = Constant { name: "fire.smoke.spread_deg", values: &[10.0], unit: Unit::Degrees, times: "", source: E1 };
const SMOKE_DISC: Constant = Constant { name: "fire.smoke.disc", values: &[0.6], unit: Unit::Ratio, times: "radius", source: E1 };
const SMOKE_SPEED: Constant = Constant { name: "fire.smoke.speed", values: &[1.4, 2.0], unit: Unit::MetresPerSecond, times: "√L", source: E1 };
const SMOKE_DRAG: Constant = Constant { name: "fire.smoke.drag", values: &[1.0], unit: Unit::PerSecond, times: "1/√L", source: E1 };
const SMOKE_GRAVITY: Constant = Constant { name: "fire.smoke.gravity", values: &[0.15], unit: Unit::MetresPerSecondSquared, times: "(up)", source: E1 };
const SMOKE_NOISE_STRENGTH: Constant = Constant { name: "fire.smoke.noise.strength", values: &[0.2], unit: Unit::MetresPerSecond, times: "√L", source: E2 };
const SMOKE_NOISE_FREQUENCY: Constant = Constant { name: "fire.smoke.noise.frequency", values: &[0.5], unit: Unit::PerMetre, times: "1/h", source: E2 };
const SMOKE_NOISE_SPEED: Constant = Constant { name: "fire.smoke.noise.speed", values: &[0.25], unit: Unit::PerSecond, times: "eddies", source: E2 };
const SMOKE_SIZE: Constant = Constant {
    name: "fire.smoke.size",
    values: &[0.0, 0.3, 0.4, 0.9, 1.0, 1.8],
    unit: Unit::Metres,
    times: "hs (the values)",
    source: Source::Own("the plume widens as it entrains (smoke's model, smoke.rs), by eye"),
};
/// Smoke fades in slowly, so it is thin while it rises through the fire's own light.
const SMOKE_THIN: Source = Source::Own("fades in slowly, so it is thin while it rises through the fire's own light");
const SMOKE_ALPHA: Constant = Constant {
    name: "fire.smoke.alpha",
    values: &[0.0, 0.0, 0.3, 0.3, 0.55, 0.2, 1.0, 0.0],
    unit: Unit::Ratio,
    times: "(the middle keys' values + fire.smoke.alpha.smoke × smoke) / max(hs, 1)",
    source: SMOKE_THIN,
};
const SMOKE_ALPHA_SMOKE: Constant = Constant { name: "fire.smoke.alpha.smoke", values: &[0.3, 0.15], unit: Unit::Ratio, times: "smoke (the middle keys)", source: SMOKE_THIN };
const SMOKE_SIZE_RANDOM: Constant = Constant { name: "fire.smoke.size_random", values: &[0.7, 1.35], unit: Unit::Ratio, times: "", source: E1 };
const SMOKE_SPIN: Constant = Constant { name: "fire.smoke.spin_deg", values: &[-12.0, 12.0], unit: Unit::DegreesPerSecond, times: "", source: E1 };
const SMOKE_EMISSIVE: Constant = Constant { name: "fire.smoke.emissive", values: &[1.0], unit: Unit::Ratio, times: "", source: E1 };
const SMOKE_FLIPBOOK: Constant = Constant { name: "fire.smoke.flipbook", values: &[4.0, 4.0], unit: Unit::Count, times: "cols, rows", source: Source::Limit("the billow texture's atlas (specula-scintilla textures.rs)") };
const SMOKE_SOFT: Constant = Constant { name: "fire.smoke.soft", values: &[0.5], unit: Unit::Metres, times: "h", source: E1 };
const SMOKE_PRIORITY: Constant = Constant { name: "fire.smoke.priority", values: &[0.5], unit: Unit::Ratio, times: "", source: E1 };

const SHEETS_RATE: Constant = Constant {
    name: "fire.sheets.rate",
    values: &[14.0],
    unit: Unit::PerSecond,
    times: "(s / scale)^exp × b / √height × puffs",
    source: Source::Own("as many alive at any height (E2)"),
};
const SHEETS_RATE_SCALE: Constant = Constant { name: "fire.sheets.rate.scale", values: &[10.0], unit: Unit::Ratio, times: "s", source: E2 };
const SHEETS_RATE_EXP: Constant = Constant { name: "fire.sheets.rate.exp", values: &[0.5], unit: Unit::Ratio, times: "s / scale", source: E2 };
const SHEETS_LIFETIME: Constant = Constant { name: "fire.sheets.lifetime", values: &[0.52, 0.8], unit: Unit::Seconds, times: "√L / puffs", source: E2 };
const SHEETS_DISC: Constant = Constant { name: "fire.sheets.disc", values: &[0.56], unit: Unit::Ratio, times: "radius", source: E1 };
const SHEETS_SPEED: Constant = Constant { name: "fire.sheets.speed", values: &[1.05, 1.65], unit: Unit::MetresPerSecond, times: "√L × puffs", source: E1 };
const SHEETS_SPREAD: Constant = Constant { name: "fire.sheets.spread_deg", values: &[6.0], unit: Unit::Degrees, times: "", source: E1 };
const SHEETS_GRAVITY: Constant = Constant { name: "fire.sheets.gravity", values: &[1.2], unit: Unit::MetresPerSecondSquared, times: "height × puffs² (up)", source: E1 };
const SHEETS_DRAG: Constant = Constant { name: "fire.sheets.drag", values: &[3.0], unit: Unit::PerSecond, times: "puffs / √L", source: E1 };
const SHEETS_NOISE_STRENGTH: Constant = Constant { name: "fire.sheets.noise.strength", values: &[0.12], unit: Unit::MetresPerSecond, times: "fl^exp × √L × puffs", source: E2 };
const SHEETS_NOISE_STRENGTH_EXP: Constant = Constant { name: "fire.sheets.noise.strength_exp", values: &[1.5], unit: Unit::Ratio, times: "fl", source: E2 };
const SHEETS_NOISE_FREQUENCY: Constant = Constant { name: "fire.sheets.noise.frequency", values: &[1.2], unit: Unit::PerMetre, times: "1/h", source: E2 };
const SHEETS_NOISE_SPEED: Constant = Constant { name: "fire.sheets.noise.speed", values: &[1.6], unit: Unit::PerSecond, times: "1/√L × eddies", source: E2 };
const SHEETS_SIZE: Constant = Constant {
    name: "fire.sheets.size",
    values: &[0.0, 0.3, 0.3, 0.5, 1.0, 0.44],
    unit: Unit::Metres,
    times: "h / √height (the values)",
    source: Source::Own("a sheet grows as the square root of the flame's height"),
};
const SHEETS_SIZE_RANDOM: Constant = Constant { name: "fire.sheets.size_random", values: &[0.8, 1.25], unit: Unit::Ratio, times: "", source: E1 };
const SHEETS_ALPHA: Constant = Constant { name: "fire.sheets.alpha", values: &[0.0, 0.0, 0.35, 0.5, 0.6, 0.44, 0.85, 0.18, 1.0, 0.0], unit: Unit::Ratio, times: "", source: E1 };
const SHEETS_EMISSIVE: Constant = Constant { name: "fire.sheets.emissive", values: &[2.6], unit: Unit::Ratio, times: "", source: E1 };
const SHEETS_ROTATION: Constant = Constant { name: "fire.sheets.rotation_deg", values: &[-8.0, 8.0], unit: Unit::Degrees, times: "", source: E1 };
const SHEETS_FLIPBOOK: Constant = Constant { name: "fire.sheets.flipbook", values: &[4.0, 4.0], unit: Unit::Count, times: "cols, rows, over each sheet's life", source: Source::Limit("the blaze texture's atlas (specula-scintilla textures.rs)") };
const SHEETS_BLEND: Constant = Constant { name: "fire.sheets.blend", values: &[0.6], unit: Unit::Ratio, times: "", source: E1 };
const SHEETS_SOFT: Constant = Constant { name: "fire.sheets.soft", values: &[0.12], unit: Unit::Metres, times: "h", source: E1 };
const SHEETS_PRIORITY: Constant = Constant { name: "fire.sheets.priority", values: &[3.0], unit: Unit::Ratio, times: "", source: E1 };
/// A bed of embers glowing orange to deep red with dark between.
const EMBER_BED: Source = Source::Own("a bed of embers glowing orange to deep red with dark between");
const SHEETS_BED_COLOUR: Constant = Constant {
    name: "fire.sheets.bed_colour",
    values: &[0.4, 0.7, 0.3],
    unit: Unit::Ratio,
    times: "b: flame to ember at the middle key, at the last, and the last darkened",
    source: EMBER_BED,
};
const SHEETS_BED_COLOUR_AT: Constant = Constant { name: "fire.sheets.bed_colour.at", values: &[0.0, 0.4, 1.0], unit: Unit::Ratio, times: "the keys' places", source: EMBER_BED };

/// The format's own floor of a particle's life.
const HOLD: Source = Source::Limit("Scintilla's limits and the effect format's (specula-scintilla effect.rs): held, and said");
const HOLD_LIFETIME: Constant = Constant { name: "fire.hold.lifetime", values: &[0.01], unit: Unit::Seconds, times: "the least, to Scintilla's MAX_LIFETIME", source: HOLD };
const HOLD_NOISE_STRENGTH: Constant = Constant { name: "fire.hold.noise.strength", values: &[50.0], unit: Unit::MetresPerSecond, times: "the most", source: HOLD };
const HOLD_NOISE_FREQUENCY: Constant = Constant { name: "fire.hold.noise.frequency", values: &[0.001, 20.0], unit: Unit::PerMetre, times: "the least, the most", source: HOLD };
const HOLD_NOISE_SPEED: Constant = Constant { name: "fire.hold.noise.speed", values: &[20.0], unit: Unit::PerSecond, times: "the most", source: HOLD };
const HOLD_SOFT: Constant = Constant { name: "fire.hold.soft", values: &[10.0], unit: Unit::Metres, times: "the most", source: HOLD };

/// Fire's constants, in EFFECTUS.md 2.4's order, then the cooling model's (`heat.rs`, which fire
/// draws its colours with).
pub(crate) const CONSTANTS: &[Constant] = &[
    RADIUS_REF,
    FLAME_LENGTH_EXP,
    FLAME_LENGTH_REF,
    HESKESTAD_COEFF,
    HESKESTAD_Q_EXP,
    HESKESTAD_DIAM,
    HESKESTAD_Q_REF,
    BUOYANT_EXP,
    TONGUE_EXP,
    PUFF_EXP,
    COUNT_FLOOR,
    COUNT_EXP,
    FLAMES_COUNT_EXP,
    BIG_EXP,
    BIG_MAX,
    FLICKER_REF,
    SHEETS_FROM,
    SHEETS_TO,
    PUFFING,
    EDDIES_SLOW,
    BED_RADIUS,
    DARK_MIX,
    SHEETS_DARK_MIX,
    CARRIED_SWAY,
    COOL_BED.stops,
    COOL_BED.k,
    COOL_BED.ambient,
    COOL_BED.power,
    COOL_BED.keys,
    COOL_FLAMES.stops,
    COOL_FLAMES.k,
    COOL_FLAMES.ambient,
    COOL_FLAMES.power,
    COOL_FLAMES.keys,
    COOL_LICKS.stops,
    COOL_LICKS.k,
    COOL_LICKS.ambient,
    COOL_LICKS.power,
    COOL_LICKS.keys,
    COOL_EMBERS.stops,
    COOL_EMBERS.k,
    COOL_EMBERS.ambient,
    COOL_EMBERS.power,
    COOL_EMBERS.keys,
    COOL_SHEETS.stops,
    COOL_SHEETS.k,
    COOL_SHEETS.ambient,
    COOL_SHEETS.power,
    COOL_SHEETS.keys,
    BED_RATE,
    BED_LIFETIME,
    BED_SPEED,
    BED_SIZE,
    BED_SIZE_CAP,
    BED_SIZE_RANDOM,
    BED_ALPHA,
    BED_EMISSIVE,
    BED_EMISSIVE_EXP,
    BED_EMISSIVE_SHEETS,
    BED_BLEND,
    BED_SOFT,
    BED_PRIORITY,
    FLAMES_RATE,
    FLAMES_LIFETIME,
    FLAMES_SPEED,
    FLAMES_SPREAD,
    FLAMES_GRAVITY,
    FLAMES_DRAG,
    FLAMES_NOISE_STRENGTH,
    FLAMES_NOISE_STRENGTH_EXP,
    FLAMES_NOISE_FREQUENCY,
    FLAMES_NOISE_SPEED,
    FLAMES_SIZE,
    FLAMES_SIZE_RANDOM,
    FLAMES_ALPHA,
    FLAMES_EMISSIVE,
    FLAMES_ROTATION,
    FLAMES_FPS,
    FLAMES_BLEND,
    FLAMES_FLIPBOOK,
    FLAMES_SOFT,
    FLAMES_PRIORITY,
    LICKS_RATE,
    LICKS_LIFETIME,
    LICKS_SPEED,
    LICKS_SPREAD,
    LICKS_DISC,
    LICKS_GRAVITY,
    LICKS_DRAG,
    LICKS_NOISE_STRENGTH,
    LICKS_NOISE_STRENGTH_CAP,
    LICKS_NOISE_STRENGTH_EXP,
    LICKS_NOISE_FREQUENCY,
    LICKS_SIZE,
    LICKS_SIZE_RANDOM,
    LICKS_ALPHA,
    LICKS_EMISSIVE,
    LICKS_FLIPBOOK,
    LICKS_BLEND,
    LICKS_SOFT,
    LICKS_PRIORITY,
    LIGHT_BRAZIER,
    LIGHT_AREA_EXP,
    LIGHT_MAX,
    LIGHT_FALL,
    LIGHT_MIN_RANGE,
    LIGHT_OFFSET,
    LIGHT_BREATH_MAX,
    HEAD_RATE,
    HEAD_LIFETIME,
    HEAD_SPHERE,
    HEAD_SPEED,
    HEAD_SIZE,
    HEAD_SIZE_RANDOM,
    HEAD_ALPHA,
    HEAD_EMISSIVE,
    HEAD_BLEND,
    HEAD_SOFT,
    HEAD_PRIORITY,
    EMBERS_CAPS,
    EMBERS_RATE,
    EMBERS_LIFETIME,
    EMBERS_SPREAD,
    EMBERS_SPEED,
    EMBERS_GRAVITY,
    EMBERS_DRAG,
    EMBERS_NOISE_STRENGTH,
    EMBERS_NOISE_FREQUENCY,
    EMBERS_NOISE_SPEED,
    EMBERS_SIZE,
    EMBERS_SIZE_RANDOM,
    EMBERS_ALPHA,
    EMBERS_EMISSIVE,
    EMBERS_STRETCH,
    EMBERS_PRIORITY,
    SMOKE_CAP,
    SMOKE_TAIL_GAIN,
    SMOKE_TAIL_FALLBACK,
    SMOKE_RATE,
    SMOKE_RATE_FULL_AT,
    SMOKE_RATE_SHEETS,
    SMOKE_LIFETIME,
    SMOKE_SPREAD,
    SMOKE_DISC,
    SMOKE_SPEED,
    SMOKE_DRAG,
    SMOKE_GRAVITY,
    SMOKE_NOISE_STRENGTH,
    SMOKE_NOISE_FREQUENCY,
    SMOKE_NOISE_SPEED,
    SMOKE_SIZE,
    SMOKE_ALPHA,
    SMOKE_ALPHA_SMOKE,
    SMOKE_SIZE_RANDOM,
    SMOKE_SPIN,
    SMOKE_EMISSIVE,
    SMOKE_FLIPBOOK,
    SMOKE_SOFT,
    SMOKE_PRIORITY,
    SHEETS_RATE,
    SHEETS_RATE_SCALE,
    SHEETS_RATE_EXP,
    SHEETS_LIFETIME,
    SHEETS_DISC,
    SHEETS_SPEED,
    SHEETS_SPREAD,
    SHEETS_GRAVITY,
    SHEETS_DRAG,
    SHEETS_NOISE_STRENGTH,
    SHEETS_NOISE_STRENGTH_EXP,
    SHEETS_NOISE_FREQUENCY,
    SHEETS_NOISE_SPEED,
    SHEETS_SIZE,
    SHEETS_SIZE_RANDOM,
    SHEETS_ALPHA,
    SHEETS_EMISSIVE,
    SHEETS_ROTATION,
    SHEETS_FLIPBOOK,
    SHEETS_BLEND,
    SHEETS_SOFT,
    SHEETS_PRIORITY,
    SHEETS_BED_COLOUR,
    SHEETS_BED_COLOUR_AT,
    HOLD_LIFETIME,
    HOLD_NOISE_STRENGTH,
    HOLD_NOISE_FREQUENCY,
    HOLD_NOISE_SPEED,
    HOLD_SOFT,
    heat::RADIANCE_FLOOR_EXP,
    heat::LUMINANCE,
    heat::RED_SHARE,
    heat::HELD_SHARE,
    heat::MAX_KEYS,
];

/// Fire has no remaining owed numbers: `fire.law.flame_length_ref` (0.280 m) is filled in
/// [`CONSTANTS`] from item L's drawn-flame measurement (`tests/flamma.rs`).
pub(crate) const OWED: &[Owed] = &[];

/// A constant's values as a JSON list: `[a, b]`.
fn list(c: &Constant) -> String {
    let v: Vec<String> = c.values.iter().map(|x| format!("{x}")).collect();
    format!("[{}]", v.join(", "))
}

/// A curve's keys as JSON, `[[place, value], ...]`: the places from `c` (its even values) and the
/// values as given (one a key, in order).
fn curve(c: &Constant, values: &[f64]) -> String {
    let keys: Vec<String> = c.values.as_chunks::<2>().0.iter().zip(values).map(|(k, v)| format!("[{}, {v}]", k[0])).collect();
    format!("[{}]", keys.join(", "))
}

/// A curve's keys as JSON, places and values both from `c`.
fn keys(c: &Constant) -> String {
    let keys: Vec<String> = c.values.as_chunks::<2>().0.iter().map(|k| format!("[{}, {}]", k[0], k[1])).collect();
    format!("[{}]", keys.join(", "))
}

/// Fire as a buoyant diffusion flame (see the module's notes): every number below is the
/// default fire's, scaled by the flame-length law from the arguments.
fn make(ctx: &Ctx) -> Made {
    let a = ctx.args;
    let mut notes = Notes::default();
    let radius = a.num("radius");
    let s = radius / RADIUS_REF.one();
    let h = natural_flame_scale(radius) * a.num("height"); // Heskestad L = 0.23 Q^(2/5) - 1.02 D with Q ~ area
    let v = pow_of(h, BUOYANT_EXP.one()); // buoyant speeds (Froude)
    let tm = pow_of(h, BUOYANT_EXP.one()); // times
    let ts = pw(h, TONGUE_EXP.one()); // a tongue's size (an exponent fitted by eye: more tongues, each smaller)
    let hs = pw(h, PUFF_EXP.one()); // a smoke puff's size
    let n = pow_of(s.max(COUNT_FLOOR.one()), COUNT_EXP.one()); // counts, held under one instance's fill at 8 m
    let nf = pw(s.max(COUNT_FLOOR.one()), FLAMES_COUNT_EXP.one()); // flames' count
    let big = pw(s.max(1.0), BIG_EXP.one()).min(BIG_MAX.one());
    let fl = a.num("flicker") / FLICKER_REF.one();
    let hgt = a.num("height");
    // How far the tongues have given way to sheets: a smooth blend from radius 0.4 m to 1 m.
    let b = smoothstep(SHEETS_FROM.one(), SHEETS_TO.one(), s);
    let carried = a.flag("carried");
    let space = if carried { r#", "space": "world""# } else { "" };
    let r_bed = BED_RADIUS.one() * radius;
    let (core, flame, ember, soot) = (ctx.role("core"), ctx.role("flame"), ctx.role("ember"), ctx.role("soot"));
    // Colour from temperature (crate::heat): the bed is the hottest and cools little; a tongue
    // cools from white-yellow through orange to dark red-brown as it rises, and only then fades;
    // a lick or an ember starts cooler.
    let dark = hex_of(mix(rgb(ember), rgb(soot), DARK_MIX.one() as f32));
    let dark0 = hex_of(mix(rgb(ctx.own("ember")), rgb(ctx.own("soot")), DARK_MIX.one() as f32));
    let dk = |t: f64| (t as f32, dark.as_str(), dark0.as_str());
    let (cb, cf, cl, ce) = (COOL_BED.stops.values, COOL_FLAMES.stops.values, COOL_LICKS.stops.values, COOL_EMBERS.stops.values);
    let bed_c = heat::curve_of(&[ctx.stop(cb[0] as f32, "core"), ctx.stop(cb[1] as f32, "flame")], COOL_BED.cooling(), COOL_BED.keys());
    let flames_c = heat::curve_of(
        &[ctx.stop(cf[0] as f32, "core"), ctx.stop(cf[1] as f32, "flame"), ctx.stop(cf[2] as f32, "ember"), dk(cf[3])],
        COOL_FLAMES.cooling(),
        COOL_FLAMES.keys(),
    );
    let licks_c = heat::curve_of(&[ctx.stop(cl[0] as f32, "flame"), ctx.stop(cl[1] as f32, "ember"), dk(cl[2])], COOL_LICKS.cooling(), COOL_LICKS.keys());
    let embers_c = heat::curve_of(&[ctx.stop(ce[0] as f32, "flame"), ctx.stop(ce[1] as f32, "ember"), dk(ce[2])], COOL_EMBERS.cooling(), COOL_EMBERS.keys());
    let r = |x: f64| dmath::round_f64(x * 1000.0) / 1000.0;
    // A carried flame (a torch) sways on the air as it is held: a slower, wider curl.
    let (sway_s, sway_f) = if carried { (CARRIED_SWAY.values[0], CARRIED_SWAY.values[1]) } else { (1.0, 1.0) };
    let (bz, fz, lz) = (BED_SIZE.values, FLAMES_SIZE.values, LICKS_SIZE.values);
    let mut text = format!(
        r##"{{"description": "Effectus fire: a bed of flame, tongues rising and cooling, licks breaking off, a warm light that breathes.",
  "emitters": [
    {{"name": "bed", "rate": {bed_rate}, "lifetime": [{bl0}, {bl1}], "shape": {{"kind": "disc", "radius": {r_bed}}}, "speed": [{bs0}, {bs1}],
     "size": {b_size}, "size_random": {b_sr}, "color": {bed_c}, "alpha": {b_alpha},
     "emissive": {bed_e}, "texture": "soft", "blend": {b_blend}, "soft": {bsoft}, "priority": {b_pri}}},
    {{"name": "flames", "rate": {f_rate}, "lifetime": [{fl0}, {fl1}], "shape": {{"kind": "disc", "radius": {r_bed}}},
     "direction": [0, 1, 0], "spread_deg": {f_spread}, "speed": [{fs0}, {fs1}], "gravity": [0, {f_g}, 0], "drag": {f_drag}{space},
     "noise": {{"strength": {f_ns}, "frequency": {f_nf}, "speed": {f_nv}}},
     "size": {f_size}, "size_random": {f_sr}, "color": {flames_c},
     "alpha": {f_alpha}, "emissive": {f_em}, "rotation_deg": {f_rot}, "texture": "flames",
     "flipbook": {{"cols": {f_cols}, "rows": {f_rows}, "fps": {f_fps}, "random_start": true}}, "blend": {f_blend}, "soft": {fsoft}, "priority": {f_pri}}},
    {{"name": "licks", "rate": {l_rate}, "lifetime": [{ll0}, {ll1}], "shape": {{"kind": "disc", "radius": {l_r}}},
     "direction": [0, 1, 0], "spread_deg": {l_spread}, "speed": [{ls0}, {ls1}], "gravity": [0, {l_g}, 0], "drag": {l_drag}{space},
     "noise": {{"strength": {l_ns}, "frequency": {l_nf}, "speed": {f_nv}}},
     "size": {l_size}, "size_random": {l_sr}, "color": {licks_c}, "alpha": {l_alpha},
     "emissive": {l_em}, "rotation_deg": [0, 360], "texture": "billow", "flipbook": {{"cols": {l_cols}, "rows": {l_rows}, "fps": 0, "random_start": true}},
     "blend": {l_blend}, "soft": {lsoft}, "priority": {l_pri}}}
  ],
  "light": {{"color": "{lc}", "intensity": {li}, "range": {lr}, "offset": [0, {lo}, 0], "flicker": {flk}, "flicker_hz": {fhz}}}}}"##,
        bed_rate = r(BED_RATE.one() * n),
        bl0 = r(BED_LIFETIME.values[0] * tm),
        bl1 = r(BED_LIFETIME.values[1] * tm),
        r_bed = r(r_bed),
        bs0 = r(BED_SPEED.values[0] * v),
        bs1 = r(BED_SPEED.values[1] * v),
        // The bed glows inside its own disc: a small fire's tongues stay large against it (L^0.48),
        // its bed does not (no glow wider than the bowl, whose few large blobs would each be a
        // flash of their own at a large `size`). Equal at a brazier and above.
        b_size = curve(&BED_SIZE, &[r((bz[1] * ts).min(BED_SIZE_CAP.values[0] * radius)), r((bz[3] * ts).min(BED_SIZE_CAP.values[1] * radius))]),
        b_sr = list(&BED_SIZE_RANDOM),
        b_alpha = curve(&BED_ALPHA, &[BED_ALPHA.values[1], r(BED_ALPHA.values[3] / n.max(1.0).sqrt()), BED_ALPHA.values[5]]),
        bed_e = r(BED_EMISSIVE.one() / pw(n.max(1.0), BED_EMISSIVE_EXP.one())),
        b_blend = BED_BLEND.one(),
        bsoft = r(BED_SOFT.one() * h),
        b_pri = BED_PRIORITY.one(),
        f_rate = r(FLAMES_RATE.one() * nf / tm.max(1.0).sqrt() * (1.0 - b)),
        fl0 = r(FLAMES_LIFETIME.values[0] * tm),
        fl1 = r(FLAMES_LIFETIME.values[1] * tm),
        f_spread = FLAMES_SPREAD.one(),
        fs0 = r(FLAMES_SPEED.values[0] * v),
        fs1 = r(FLAMES_SPEED.values[1] * v),
        f_drag = r(FLAMES_DRAG.one() / tm),
        f_ns = r(FLAMES_NOISE_STRENGTH.one() * sway_s * pw(fl.max(1e-3), FLAMES_NOISE_STRENGTH_EXP.one()) * v),
        f_fps = r(FLAMES_FPS.one() * fl),
        f_g = r(FLAMES_GRAVITY.one() * hgt),
        f_nf = r(FLAMES_NOISE_FREQUENCY.one() * sway_f / h),
        f_nv = r(FLAMES_NOISE_SPEED.one() / tm),
        f_size = curve(&FLAMES_SIZE, &[r(fz[1] * ts * hgt.sqrt()), r(fz[3] * ts * big * hgt.sqrt()), r(fz[5] * ts * hgt.sqrt())]),
        f_sr = list(&FLAMES_SIZE_RANDOM),
        f_alpha = keys(&FLAMES_ALPHA),
        f_em = FLAMES_EMISSIVE.one(),
        f_rot = list(&FLAMES_ROTATION),
        f_cols = FLAMES_FLIPBOOK.values[0],
        f_rows = FLAMES_FLIPBOOK.values[1],
        f_blend = FLAMES_BLEND.one(),
        fsoft = r(FLAMES_SOFT.one() * h),
        f_pri = FLAMES_PRIORITY.one(),
        l_rate = r(LICKS_RATE.one() * n * (1.0 - b)),
        ll0 = r(LICKS_LIFETIME.values[0] * tm),
        ll1 = r(LICKS_LIFETIME.values[1] * tm),
        l_r = r(LICKS_DISC.one() * radius),
        l_spread = LICKS_SPREAD.one(),
        ls0 = r(LICKS_SPEED.values[0] * v),
        ls1 = r(LICKS_SPEED.values[1] * v),
        l_g = LICKS_GRAVITY.one(),
        l_drag = r(LICKS_DRAG.one() / tm),
        // Licks are torn off the tips, not thrown: their curl is held under the tongues' own so a
        // high flicker does not set pieces drifting off on their own.
        l_ns = r(LICKS_NOISE_STRENGTH.one() * pw(fl.clamp(1e-3, LICKS_NOISE_STRENGTH_CAP.one()), LICKS_NOISE_STRENGTH_EXP.one()) * v),
        l_nf = r(LICKS_NOISE_FREQUENCY.one() / h),
        l_size = curve(&LICKS_SIZE, &[r(lz[1] * h), r(lz[3] * h * big), r(lz[5] * h)]),
        l_sr = list(&LICKS_SIZE_RANDOM),
        l_alpha = keys(&LICKS_ALPHA),
        l_em = LICKS_EMISSIVE.one(),
        l_cols = LICKS_FLIPBOOK.values[0],
        l_rows = LICKS_FLIPBOOK.values[1],
        l_blend = LICKS_BLEND.one(),
        lsoft = r(LICKS_SOFT.one() * h),
        l_pri = LICKS_PRIORITY.one(),
        lc = flame,
        li = r(light_intensity(a)),
        lr = r(light_range(a)),
        lo = r((LIGHT_OFFSET.values[0] * h).max(LIGHT_OFFSET.values[1])),
        flk = r(a.num("flicker")),
        // The light breathes with the flame's puffing (one cycle a puff), held at 2.6 cycles a
        // second, under the photosensitivity rule's 3, where a small fire would puff faster.
        fhz = r(puffing_hz(radius).min(LIGHT_BREATH_MAX.one())),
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
        let hz = HEAD_SIZE.values;
        text = format!(
            r##"{{"name": "head", "rate": {rate}, "lifetime": {life}, "shape": {{"kind": "sphere", "radius": {hr}}}, "speed": {speed},
              "size": {size}, "size_random": {sr}, "color": [[0, "{core}"], [1, "{flame}"]], "alpha": {alpha},
              "emissive": {em}, "texture": "soft", "blend": {blend}, "soft": {so}, "priority": {pri}{space}}}"##,
            rate = r(HEAD_RATE.one() * n),
            life = list(&HEAD_LIFETIME),
            hr = r(HEAD_SPHERE.one() * radius),
            speed = list(&HEAD_SPEED),
            size = curve(&HEAD_SIZE, &[r(hz[1] * radius), r(hz[3] * radius)]),
            sr = list(&HEAD_SIZE_RANDOM),
            alpha = keys(&HEAD_ALPHA),
            em = HEAD_EMISSIVE.one(),
            blend = HEAD_BLEND.one(),
            so = r(HEAD_SOFT.one() * radius),
            pri = HEAD_PRIORITY.one(),
        );
        edit::emitters(&mut j).push(template(&text));
    }
    if k > 0.0 {
        let tt = tm.min(EMBERS_CAPS.values[0]);
        let hh = h.min(EMBERS_CAPS.values[1]);
        let ez = EMBERS_SIZE.values;
        // Embers: few, of many sizes, orange and dimmer than the flame (a coal's glow, not a
        // spark's white), carried up and swirled.
        text = format!(
            r##"{{"name": "embers", "rate": {rate}, "lifetime": [{l0}, {l1}], "shape": {{"kind": "disc", "radius": {rb}}}, "direction": [0, 1, 0], "spread_deg": {spread},
              "speed": [{s0}, {s1}], "gravity": [0, {g}, 0], "drag": {dr}, "noise": {{"strength": {ns}, "frequency": {nf}, "speed": {nv}}},
              "size": {size}, "size_random": {sr}, "color": {embers_c}, "alpha": {alpha}, "emissive": {em},
              "texture": "spark", "stretch": {stretch}, "blend": "additive", "priority": {pri}{space}}}"##,
            rate = r(EMBERS_RATE.one() * k * n),
            l0 = r(EMBERS_LIFETIME.values[0] * tt),
            l1 = r(EMBERS_LIFETIME.values[1] * tt),
            rb = r(r_bed),
            spread = EMBERS_SPREAD.one(),
            s0 = r(EMBERS_SPEED.values[0] * v),
            s1 = r(EMBERS_SPEED.values[1] * v),
            g = EMBERS_GRAVITY.one(),
            dr = r(EMBERS_DRAG.one() / tm),
            ns = r(EMBERS_NOISE_STRENGTH.one() * v),
            nf = r(EMBERS_NOISE_FREQUENCY.one() / h),
            nv = r(EMBERS_NOISE_SPEED.one() * carried_eddies(b)),
            size = curve(&EMBERS_SIZE, &[r(ez[1] * hh), r(ez[3] * hh)]),
            sr = list(&EMBERS_SIZE_RANDOM),
            alpha = keys(&EMBERS_ALPHA),
            em = EMBERS_EMISSIVE.one(),
            stretch = EMBERS_STRETCH.one(),
            pri = EMBERS_PRIORITY.one(),
        );
        edit::emitters(&mut j).push(template(&text));
    }
    if sm > 0.0 {
        let tt = tm.min(SMOKE_CAP.one());
        let fb = SMOKE_TAIL_FALLBACK.values;
        let tail = hex_of(hex(soot).unwrap_or([fb[0] as f32, fb[1] as f32, fb[2] as f32]).map(|x| (x * SMOKE_TAIL_GAIN.one() as f32).min(1.0)));
        let (sz, sa, sa_sm) = (SMOKE_SIZE.values, SMOKE_ALPHA.values, SMOKE_ALPHA_SMOKE.values);
        // Smoke fades in slowly, so it is thin while it rises through the fire's own light (a
        // puff lit from a few centimetres glows orange) and full only above it.
        text = format!(
            r##"{{"name": "smoke", "rate": {rate}, "lifetime": [{l0}, {l1}], "shape": {{"kind": "disc", "radius": {rs}}}, "direction": [0, 1, 0], "spread_deg": {spread},
              "speed": [{s0}, {s1}], "drag": {dr}, "gravity": [0, {g}, 0], "noise": {{"strength": {ns}, "frequency": {nf}, "speed": {nv}}},
              "size": {size}, "size_random": {sr}, "color": [[0, "{soot}"], [1, "{tail}"]],
              "alpha": {alpha}, "emissive": {em}, "rotation_deg": [0, 360], "spin_deg": {spin}, "texture": "billow",
              "flipbook": {{"cols": {cols}, "rows": {rows}, "fps": 0, "random_start": true}}, "blend": "alpha", "soft": {so}, "lit": true, "priority": {pri}{space}}}"##,
            // From none at `smoke` 0 (no base rate that would appear at once), full by a quarter.
            rate = r((SMOKE_RATE.values[0] + SMOKE_RATE.values[1] * sm) * (sm / SMOKE_RATE_FULL_AT.one()).min(1.0) * nf / (1.0 + SMOKE_RATE_SHEETS.one() * b)),
            l0 = r(SMOKE_LIFETIME.values[0] * tt),
            l1 = r(SMOKE_LIFETIME.values[1] * tt),
            rs = r(SMOKE_DISC.one() * radius),
            spread = SMOKE_SPREAD.one(),
            s0 = r(SMOKE_SPEED.values[0] * v),
            s1 = r(SMOKE_SPEED.values[1] * v),
            dr = r(SMOKE_DRAG.one() / tm),
            g = SMOKE_GRAVITY.one(),
            ns = r(SMOKE_NOISE_STRENGTH.one() * v),
            nf = r(SMOKE_NOISE_FREQUENCY.one() / h),
            nv = r(SMOKE_NOISE_SPEED.one() * carried_eddies(b)),
            size = curve(&SMOKE_SIZE, &[r(sz[1] * hs), r(sz[3] * hs), r(sz[5] * hs)]),
            sr = list(&SMOKE_SIZE_RANDOM),
            alpha = curve(&SMOKE_ALPHA, &[sa[1], r((sa[3] + sa_sm[0] * sm) / hs.max(1.0)), r((sa[5] + sa_sm[1] * sm) / hs.max(1.0)), sa[7]]),
            em = SMOKE_EMISSIVE.one(),
            spin = list(&SMOKE_SPIN),
            cols = SMOKE_FLIPBOOK.values[0],
            rows = SMOKE_FLIPBOOK.values[1],
            so = r(SMOKE_SOFT.one() * h),
            pri = SMOKE_PRIORITY.one(),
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

/// The fire's scale as drawn: `radius` and the common `size` together (one law for both).
fn scale(a: &crate::args::Args) -> f64 {
    a.num("radius") / RADIUS_REF.one() * a.num("size")
}

/// The light's intensity: the flame's projected area as drawn, S^1.8 up to a brazier and S^1.2
/// above it (see the module's notes), times `height`, held at the effect format's ceiling of
/// 1,000 (reached only past a drawn radius, `radius` x `size`, of about 31 m with the tallest
/// flames, 43 m at twice their height, and never at their natural height within the ranges).
fn light_intensity(a: &crate::args::Args) -> f64 {
    (LIGHT_BRAZIER.one() * light_area(scale(a)) * a.num("height")).min(LIGHT_MAX.one())
}

/// The light's reach where it falls to a twentieth, written so that the common `size`'s uniform
/// scale (which multiplies a light's range) lands on it.
fn light_range(a: &crate::args::Args) -> f64 {
    (light_intensity(a) / LIGHT_FALL.one()).sqrt().max(LIGHT_MIN_RANGE.one()) / a.num("size")
}

/// The light's intensity against a brazier's, by the fire's scale `s`: the flame's projected
/// area (s^1.8) up to a brazier, s^1.2 above it (see the module's notes).
fn light_area(s: f64) -> f64 {
    if s <= 1.0 {
        pw(s.max(1e-3), LIGHT_AREA_EXP.values[0])
    } else {
        pw(s.min(400.0), LIGHT_AREA_EXP.values[1])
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
    let dark = hex_of(mix(rgb(ember), rgb(soot), SHEETS_DARK_MIX.one() as f32));
    let dark0 = hex_of(mix(rgb(ctx.own("ember")), rgb(ctx.own("soot")), SHEETS_DARK_MIX.one() as f32));
    let cs = COOL_SHEETS.stops.values;
    let colour = heat::curve_of(
        &[ctx.stop(cs[0] as f32, "core"), ctx.stop(cs[1] as f32, "flame"), ctx.stop(cs[2] as f32, "ember"), (cs[3] as f32, &dark, &dark0)],
        COOL_SHEETS.cooling(),
        COOL_SHEETS.keys(),
    );
    let (f, e) = (rgb(flame), rgb(ember));
    let (bc, at) = (SHEETS_BED_COLOUR.values, SHEETS_BED_COLOUR_AT.values);
    let bed = format!(
        r##"[[{p0}, "{b0}"], [{p1}, "{b1}"], [{p2}, "{b2}"]]"##,
        p0 = at[0],
        p1 = at[1],
        p2 = at[2],
        b0 = hex_of(mix(rgb(core), f, b as f32)),
        b1 = hex_of(mix(f, e, bc[0] as f32 * b as f32)),
        b2 = hex_of(mix(f, e, bc[1] as f32 * b as f32).map(|x| x * (1.0 - bc[2] as f32 * b as f32))),
    );
    let radius = ctx.args.num("radius");
    let hgt = ctx.args.num("height");
    // The flame length h already holds `height`; a sheet grows as its square root of it.
    let z = h / hgt.sqrt();
    // **Sheets come as often as the flame puffs.** A sheet is a piece of one puff, so they are
    // born as often as the puffing law has the flame puff: their rate falls as the puffing
    // frequency, 1/√D, from where sheets begin (radius 0.4 m, `fire.law.sheets_from`), and each
    // lives as much longer, so that as many are alive (the same peak and fill). A point of a large
    // flame is passed by fewer, longer-lived sheets: at a bonfire (radius 1.6 m) half as many a
    // second, each living twice as long, where 14 a second each made the frame flicker at 8 a
    // second.
    let puffs = puffing_hz(radius) / puffing_hz(SHEETS_FROM.one() * RADIUS_REF.one());
    let sz = SHEETS_SIZE.values;
    let sheet = format!(
        r##"{{"name": "sheets", "rate": {rate}, "lifetime": [{l0}, {l1}], "shape": {{"kind": "disc", "radius": {rd}}},
     "direction": [0, 1, 0], "spread_deg": {spread}, "speed": [{s0}, {s1}], "gravity": [0, {g}, 0], "drag": {dr},
     "noise": {{"strength": {ns}, "frequency": {nf}, "speed": {nv}}},
     "size": {size}, "size_random": {sr}, "color": {colour},
     "alpha": {alpha}, "emissive": {em}, "rotation_deg": {rot}, "texture": "blaze",
     "flipbook": {{"cols": {cols}, "rows": {rows}, "over_life": true}}, "blend": {blend}, "soft": {so}, "priority": {pri}{space}}}"##,
        // As many sheets alive at any `height` (their life grows as its square root): short-lived
        // low sheets that were few at once stepped the frame's darkness together at a large size.
        rate = r(SHEETS_RATE.one() * pw(s / SHEETS_RATE_SCALE.one(), SHEETS_RATE_EXP.one()) * b / hgt.sqrt() * puffs),
        l0 = r(SHEETS_LIFETIME.values[0] * tm / puffs),
        l1 = r(SHEETS_LIFETIME.values[1] * tm / puffs),
        rd = r(SHEETS_DISC.one() * radius),
        spread = SHEETS_SPREAD.one(),
        s0 = r(SHEETS_SPEED.values[0] * v * puffs),
        s1 = r(SHEETS_SPEED.values[1] * v * puffs),
        g = r(SHEETS_GRAVITY.one() * puffs * puffs * hgt),
        dr = r(SHEETS_DRAG.one() * puffs / tm),
        ns = r(SHEETS_NOISE_STRENGTH.one() * pw(fl.max(1e-3), SHEETS_NOISE_STRENGTH_EXP.one()) * v * puffs),
        nf = r(SHEETS_NOISE_FREQUENCY.one() / h),
        nv = r(SHEETS_NOISE_SPEED.one() / tm * carried_eddies(b)),
        size = curve(&SHEETS_SIZE, &[r(sz[1] * z), r(sz[3] * z), r(sz[5] * z)]),
        sr = list(&SHEETS_SIZE_RANDOM),
        alpha = keys(&SHEETS_ALPHA),
        em = SHEETS_EMISSIVE.one(),
        rot = list(&SHEETS_ROTATION),
        cols = SHEETS_FLIPBOOK.values[0],
        rows = SHEETS_FLIPBOOK.values[1],
        blend = SHEETS_BLEND.one(),
        so = r(SHEETS_SOFT.one() * h),
        pri = SHEETS_PRIORITY.one(),
    );
    let list = edit::emitters(j);
    list.push(template(&sheet));
    if let Some(bd) = list.iter_mut().find(|e| edit::name(e) == "bed") {
        bd.set("color", template(&bed));
        let e0 = bd.get("emissive").and_then(Json::as_f64).unwrap_or(BED_EMISSIVE.one());
        bd.set("emissive", Json::from(r(e0 + (BED_EMISSIVE_SHEETS.one() - e0) * b)));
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
    PUFFING.one() / (2.0 * radius.max(1e-3)).sqrt()
}

/// Heskestad mean flame height in metres: `L = 0.23 Q^(2/5) − 1.02 D` (J11-4, "Same, simplified";
/// R8-C3/C3-3), with heat release `q_kw` in kW and base diameter `diameter_m` in metres.
pub(crate) fn heskestad_flame_length(q_kw: f64, diameter_m: f64) -> f64 {
    HESKESTAD_COEFF.one() * pw(q_kw, HESKESTAD_Q_EXP.one()) - HESKESTAD_DIAM.one() * diameter_m
}

/// Dimensionless natural flame-length ratio `L(radius) / L(radius_ref)` from Heskestad's full
/// equation `L = 0.23 Q^(2/5) − 1.02 D` with `Q = Q_ref · s²` (`s = radius / radius_ref`,
/// `D = 2 · radius`). Equals `1.0` bit-for-bit at the default brazier (`radius = 0.16 m`) and
/// remains strictly inside Heskestad's validity domain `7 < Q^(2/5)/D < 700` across `0.03..5.0 m`.
pub(crate) fn natural_flame_scale(radius: f64) -> f64 {
    let r_ref = RADIUS_REF.one();
    let s = radius / r_ref;
    let q_ref = HESKESTAD_Q_REF.one();
    let l_ref = heskestad_flame_length(q_ref, r_ref + r_ref);
    let l = heskestad_flame_length(q_ref * s * s, radius + radius);
    l / l_ref
}

/// How fast the curl field's eddies change in time where a large fire's sheets, embers and smoke
/// are, against a small fire's: 1 for tongues, 0.3 for sheets, blended as the sheets take over.
/// A large flame's eddies are carried up with it (Taylor's frozen-turbulence hypothesis: an eddy
/// changes over its own turnover time, longer than the time the flow takes to carry it past a
/// point), so the field a sheet or an ember swirls in changes slowly where it is; at the small
/// fire's rate the field turned over under each large sheet and swung it back and forth across the
/// same place (the engine's own estimate of the factor, held by the measured flash check).
fn carried_eddies(b: f64) -> f64 {
    1.0 - EDDIES_SLOW.one() * b
}

/// Every number held inside Scintilla's limits (a tiny or a huge fire reaches them), and said.
fn hold(j: &mut Json, notes: &mut Notes) {
    for e in edit::emitters(j).iter_mut() {
        edit::scale(e, "lifetime", 1.0, HOLD_LIFETIME.one(), fx::MAX_LIFETIME as f64, "lifetime s", notes);
        edit::scale(e, "speed", 1.0, 0.0, fx::MAX_SPEED as f64, "speed m/s", notes);
        edit::scale(e, "size", 1.0, 0.0, fx::MAX_SIZE as f64, "particle size m", notes);
        edit::scale(e, "drag", 1.0, 0.0, fx::MAX_DRAG as f64, "drag", notes);
        edit::scale(e, "rate", 1.0, 0.0, fx::MAX_RATE as f64, "rate /s", notes);
        if let Some(n) = edit::field(e, "noise") {
            edit::scale(n, "strength", 1.0, 0.0, HOLD_NOISE_STRENGTH.one(), "noise strength", notes);
            edit::scale(n, "frequency", 1.0, HOLD_NOISE_FREQUENCY.values[0], HOLD_NOISE_FREQUENCY.values[1], "noise frequency", notes);
            edit::scale(n, "speed", 1.0, 0.0, HOLD_NOISE_SPEED.one(), "noise speed", notes);
        }
        edit::scale(e, "soft", 1.0, 0.0, HOLD_SOFT.one(), "soft m", notes);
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
pub(crate) fn pw(x: f64, y: f64) -> f64 {
    dmath::exp_f64(y * dmath::ln_f64(x))
}

/// `x` to the power `e` a constant gives: by `f64::sqrt` where `e` is one half (the square roots
/// the composer has always taken, bit for bit), else by [`pw`]. The branch is held by a test:
/// `pw(x, 0.5)` differs from `x.sqrt()` in the last bit at 649,361 of the values k / 1000 for k
/// from 1 to 1,000,000 (`pow_of_takes_the_square_root_for_one_half`, `src/tests/numeri.rs`).
pub(crate) fn pow_of(x: f64, e: f64) -> f64 {
    if e == 0.5 {
        x.sqrt()
    } else {
        pw(x, e)
    }
}
