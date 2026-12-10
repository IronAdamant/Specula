//! Colour from temperature: what a hot thing looks like as it cools.
//!
//! A particle of flame, a spark or a fireball is hot gas or a hot body that cools from the
//! moment it is made. Its temperature, as a fraction θ of the hottest it starts at, falls as
//! Newton's law of cooling has it:
//!
//! ```text
//! θ(u) = θa + (1 − θa) · e^(−k·u)      u = age / lifetime, θa the fraction it cools towards
//! ```
//!
//! Its hue follows θ along the stops an entry gives (by default a blackbody's: white-yellow,
//! orange, deep red, dark soot; each stop is a colour role, so a project's palette still decides
//! the look), and its brightness falls as a power of θ (radiance rises as T⁴; `power` softens it
//! to what a frame's exposure keeps visible). So a flame's colour comes from its age because it
//! is cooling, not from a gradient picked by hand. The result is an ordinary colour curve the
//! particle system takes (up to 16 keys).

use crate::args::{hex, hex_of};
use crate::table::{Constant, Source, Unit};
use specula_core::dmath;
use specula_core::Json;

// The cooling model's own numbers, named (EFFECTUS.md 2.4, "And in heat.rs"; build item B): the
// code reads each from its constant. They are listed among fire's constants, the entry this model
// was first named for, and are read by more than fire: `curve_of` (the floor's exponent, the
// luminance weights and the most keys) also draws `explosion`'s fireball, shell, sparks, debris
// and glow, `sparks`' colours and the old built-ins' fire (`entries/legacy.rs`); `hold_gradient`
// and `hold_red` (the red share and the held share) hold every large emitter of every entry out
// of saturated red (`compose.rs`, the flash rule's hold).

/// Radiance never falls below the first key's × θ to this power.
pub(crate) const RADIANCE_FLOOR_EXP: Constant = Constant {
    name: "heat.radiance_floor_exp",
    values: &[4.0],
    unit: Unit::Ratio,
    times: "θ (no key dimmer than the first × θ to it)",
    source: Source::Calculated("radiant exitance as T^4 (J12-2's note), applied to θ, the model's coordinate, not T over its first value (EFFECTUS.md 2.2)"),
};
/// The weights of relative luminance, in linear light.
pub(crate) const LUMINANCE: Constant = Constant {
    name: "heat.luminance",
    values: &[0.2126, 0.7152, 0.0722],
    unit: Unit::Ratio,
    times: "linear R, G, B",
    source: Source::Filed { file: "R8-C5", section: "C5-3", row: "L = 0.2126 R + 0.7152 G + 0.0722 B" },
};
/// The flash rule's saturated red: red's least share of the sum, in linear light.
pub(crate) const RED_SHARE: Constant = Constant {
    name: "heat.red_share",
    values: &[0.8],
    unit: Unit::Ratio,
    times: "linear R + G + B",
    source: Source::Filed { file: "R8-C5", section: "C5-2", row: "Note 3" },
};
/// The red share a held colour is brought to.
pub(crate) const HELD_SHARE: Constant = Constant {
    name: "heat.held_share",
    values: &[0.78],
    unit: Unit::Ratio,
    times: "linear R + G + B",
    source: Source::Own("under the rule's 0.8, with room for rounding"),
};
/// Most keys a gradient may have.
pub(crate) const MAX_KEYS: Constant = Constant { name: "heat.max_keys", values: &[16.0], unit: Unit::Count, times: "", source: Source::Limit("Scintilla's most keys a gradient may have") };

/// How a part cools: `k` the rate over its life, `ambient` the fraction θ falls towards,
/// `power` the brightness against θ.
#[derive(Clone, Copy, Debug)]
pub struct Cooling {
    pub k: f32,
    pub ambient: f32,
    pub power: f32,
}

/// θ at `u` (0..1 of a life).
pub fn theta(c: Cooling, u: f32) -> f32 {
    c.ambient + (1.0 - c.ambient) * dmath::exp(-c.k * u)
}

/// A colour curve of `n` keys (2..16) from stops `(θ, colour, the library's own colour)`, from
/// the hottest (θ = 1) down; a stop whose colour is its own is the library's, any other the
/// caller's (given in the call, by the project's palette, or a colour the entry derives from one).
///
/// **Black is black** (the lead, 2026-11-28). A curve is its stops' colour at each key's θ times
/// the curve's own brightness at that key, and nothing else: no colour is added to a key at
/// compose time, the library's or a caller's. The brightness is θ^power and, where the cooling
/// laws lift the library's own keys (a cooling thing never brightens; radiance never falls below
/// θ⁴ of the first key), a gain in linear light **made once from the library's own stops and
/// stored with the curve** ([`Ramp`]): it is the curve's, as its `power` is, and acts the same on
/// every colour, so the library's defaults are drawn exactly as the laws made them (the table's
/// golden hash did not move), a key a caller's colours alone reach is the cooling model of those
/// colours exactly (a black given is black, a white given is white where θ is 1), a default
/// given explicitly is the default, and a colour one step of a byte off a default draws at most
/// one step off it (the gains are at most a few, and θ^power is under one where they act). No
/// law looks at a colour given. Giving one colour changes no key it does not reach: such a key is
/// the library's, byte for byte.
pub fn curve_of(stops: &[(f32, &str, &str)], c: Cooling, n: usize) -> Json {
    let n = n.clamp(2, max_keys());
    let own: Vec<(f32, &str)> = stops.iter().map(|(t, _, o)| (*t, *o)).collect();
    let (library, ramp) = library_curve(&own, c, n);
    let given: Vec<bool> = stops.iter().map(|(_, s, o)| !s.eq_ignore_ascii_case(o)).collect();
    if !given.iter().any(|g| *g) {
        return library;
    }
    let cols: Vec<(f32, [f32; 3])> = stops.iter().map(|(t, s, _)| (*t, hex(s).unwrap_or([1.0; 3]))).collect();
    let lib: Vec<Json> = library.as_array().map(<[Json]>::to_vec).unwrap_or_default();
    Json::arr((0..n).map(|i| {
        let u = i as f32 / (n - 1) as f32;
        let t = theta(c, u);
        let (col, reached) = stops_at(&cols, &given, t);
        if !reached {
            return lib.get(i).cloned().unwrap_or(Json::Null);
        }
        let b = dmath::pow(t.max(1e-4), c.power);
        let drawn = ramp.0[i].apply(col.map(|x| x * b));
        Json::arr([Json::from(dmath::round_f64(f64::from(u) * 1000.0) / 1000.0), Json::from(hex_of(drawn).as_str())])
    }))
}

/// A curve's own brightness beyond θ^power, key by key: the gains in linear light the cooling
/// laws gave the library's own keys, made once from the library's stops ([`library_curve`]) and
/// applied the same to every colour. A gain of none is no change (the laws did not act there).
#[derive(Clone, Debug, PartialEq)]
pub struct Ramp(pub Vec<Gain>);

/// The two laws' gains at one key, in the order they act: `dim` (a cooling thing never
/// brightens: at most one) then `lift` (radiance never below θ⁴ of the first key: the floor's
/// luminance over the key's, at least one), each as the library's own arithmetic made it.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Gain {
    pub dim: Option<f32>,
    pub lift: Option<(f32, f32)>,
}

impl Gain {
    /// A colour (sRGB) at this key's brightness: each gain in linear light, in order (the lift
    /// held at white), then rounded to bytes. Black stays black.
    pub fn apply(&self, srgb: [f32; 3]) -> [f32; 3] {
        let mut col = srgb;
        if let Some(k) = self.dim {
            col = col.map(|x| srgb_of(lin(x) * k));
        }
        if let Some((floor, y)) = self.lift {
            col = col.map(|x| srgb_of((lin(x) * floor / y).min(1.0)));
        }
        let col = col.map(|x| x.clamp(0.0, 1.0));
        crate::args::hex(&hex_of(col)).unwrap_or(col)
    }
}

/// The stops' colour at `t` (interpolated between the two stops either side) and whether a
/// stop marked in `given` takes part in it.
fn stops_at(cols: &[(f32, [f32; 3])], given: &[bool], t: f32) -> ([f32; 3], bool) {
    if t >= cols[0].0 {
        return (cols[0].1, given[0]);
    }
    for (i, w) in cols.windows(2).enumerate() {
        let ((t0, c0), (t1, c1)) = (w[0], w[1]);
        if t >= t1 {
            let f = (t - t1) / (t0 - t1).max(1e-6);
            let reached = (f > 0.0 && given[i]) || given[i + 1];
            return ([c1[0] + (c0[0] - c1[0]) * f, c1[1] + (c0[1] - c1[1]) * f, c1[2] + (c0[2] - c1[2]) * f], reached);
        }
    }
    (cols[cols.len() - 1].1, given[cols.len() - 1])
}

/// [`curve_of`] with every stop the library's own.
pub fn curve(stops: &[(f32, &str)], c: Cooling, n: usize) -> Json {
    let own: Vec<(f32, &str, &str)> = stops.iter().map(|(t, s)| (*t, *s, *s)).collect();
    curve_of(&own, c, n)
}

/// The library's own curve from its own stops, and the curve's [`Ramp`]: the cooling model and
/// two laws, which are worked out here on the library's own colours only and kept as the gains
/// they came to. **A cooling thing never brightens:** a key brighter (in luminance) than the key
/// before it is dimmed to that key's luminance, keeping its hue.
pub fn library_curve(stops: &[(f32, &str)], c: Cooling, n: usize) -> (Json, Ramp) {
    let n = n.clamp(2, max_keys());
    let stops: Vec<(f32, [f32; 3])> = stops.iter().map(|(t, s)| (*t, hex(s).unwrap_or([1.0; 3]))).collect();
    let at = |t: f32| -> [f32; 3] {
        let first = stops[0];
        if t >= first.0 {
            return first.1;
        }
        for w in stops.windows(2) {
            let ((t0, c0), (t1, c1)) = (w[0], w[1]);
            if t >= t1 {
                let f = (t - t1) / (t0 - t1).max(1e-6);
                return [c1[0] + (c0[0] - c1[0]) * f, c1[1] + (c0[1] - c1[1]) * f, c1[2] + (c0[2] - c1[2]) * f];
            }
        }
        stops[stops.len() - 1].1
    };
    let mut prev = f32::INFINITY;
    let mut first = 0.0f32;
    let mut last_col = [1.0f32; 3];
    let mut ramp = Vec::with_capacity(n);
    let keys = Json::arr((0..n).map(|i| {
        let u = i as f32 / (n - 1) as f32;
        let t = theta(c, u);
        let b = dmath::pow(t.max(1e-4), c.power);
        let mut col = at(t).map(|x| x * b);
        let mut gain = Gain::default();
        let y = luminance(col);
        if i == 0 {
            first = y;
        }
        if y > prev {
            // Dimmed in linear light to the last key's luminance (hue and saturation kept).
            let k = prev / y;
            col = col.map(|x| srgb_of(lin(x) * k));
            gain.dim = Some(k);
        }
        // **Nor does it go dark at once:** radiance falls as T⁴, so a key is never dimmer than the
        // first key times θ⁴ at its age (θ^power scales sRGB, so with the stops' own darkening the
        // model alone falls faster: it does on the fire's bed and tongues, and this lifts them).
        // A black key takes the last key's hue at that brightness (no library stop is black, so
        // the library's own curves never come to it; it is no gain, and a caller's colour reaching
        // such a key is drawn at θ^power alone).
        let floor = (0..RADIANCE_FLOOR_EXP.one() as usize).fold(first, |x, _| x * t).min(prev);
        let y = luminance(col);
        if y < floor && floor > 0.0 {
            let base = if y > 1e-5 { col } else { last_col };
            let yb = luminance(base).max(1e-6);
            col = base.map(|x| srgb_of((lin(x) * floor / yb).min(1.0)));
            if y > 1e-5 {
                gain.lift = Some((floor, yb));
            }
        }
        let col = crate::args::hex(&hex_of(col)).unwrap_or(col);
        prev = prev.min(luminance(col));
        last_col = col;
        ramp.push(gain);
        Json::arr([Json::from(dmath::round_f64(f64::from(u) * 1000.0) / 1000.0), Json::from(hex_of(col).as_str())])
    }));
    (keys, Ramp(ramp))
}

/// Relative luminance of an sRGB colour (linear light, Rec. 709 weights).
pub fn luminance(srgb: [f32; 3]) -> f32 {
    let l = srgb.map(lin);
    let w = LUMINANCE.values;
    w[0] as f32 * l[0] + w[1] as f32 * l[1] + w[2] as f32 * l[2]
}

/// The flash rule's saturated red (WCAG 2.3.1 as Scintilla's `flash` measures it): a colour in
/// linear light, times its glow and clipped at white, whose red is at least 0.8 of its sum. The
/// rule weighs it by how far red stands above green and blue together (fully from 1/16), so even
/// a dim deep red counts in part: a large area of it appearing or going is a red flash by itself.
pub fn saturated_red(srgb: [f32; 3], glow: f32) -> bool {
    let l = srgb.map(|x| (lin(x) * glow).min(1.0));
    let sum = l[0] + l[1] + l[2];
    sum > 0.0 && l[0] / sum >= RED_SHARE.one() as f32 && l[0] - l[1] - l[2] > 0.0
}

/// The red share a held colour is brought to (under the rule's 0.8, with room for rounding).
/// [`HELD_SHARE`] as the colour arithmetic takes it.
fn held_share() -> f32 {
    HELD_SHARE.one() as f32
}

/// `srgb` held out of [`saturated_red`] at `glow`: its green is raised (at the glow, after the
/// clip) until red is [`HELD_SHARE`] of the sum, which keeps its brightness and moves its hue the
/// least distance towards orange: the nearest colour the rule does not count as a red flash.
/// A colour that is not saturated red comes back as it was.
pub fn hold_red(srgb: [f32; 3], glow: f32) -> [f32; 3] {
    if glow <= 0.0 || !saturated_red(srgb, glow) {
        return srgb;
    }
    let l = srgb.map(lin);
    let r = (l[0] * glow).min(1.0);
    let b = (l[2] * glow).min(1.0);
    // r / (r + g + b) = share  =>  g = r / share - r - b (at the glow; below the clip).
    let g = (r / held_share() - r - b).clamp(0.0, 1.0);
    let held = [l[0], (g / glow).max(l[1]), l[2]].map(srgb_of);
    // Rounding to bytes can land back on the rule's edge: step green up until it is clear.
    let mut c = crate::args::hex(&hex_of(held)).unwrap_or(held);
    for _ in 0..8 {
        if !saturated_red(c, glow) {
            break;
        }
        c[1] = (c[1] + 1.0 / 255.0).min(1.0);
        c = crate::args::hex(&hex_of(c)).unwrap_or(c);
    }
    c
}

/// Most keys a gradient may have (Scintilla's limit).
fn max_keys() -> usize {
    MAX_KEYS.one() as usize
}

/// A gradient's keys `(u, sRGB)` held out of saturated red at `glow`, between its keys as well:
/// Scintilla blends keys in linear light, and a blend of two held colours can still cross the
/// rule's edge where red is clipped at white and green is not, so wherever a blend is red a held
/// key is put in its place (up to the 16 keys a gradient has; past them every key is held with
/// the clip left out, which no blend can cross). Returns whether anything changed.
pub fn hold_gradient(keys: &mut Vec<(f32, [f32; 3])>, glow: f32) -> bool {
    hold_gradient_traced(keys, glow).0
}

/// Where a held gradient's key came from: the key of that index before the hold, or a key the
/// hold put between that index's key and the next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    Key(usize),
    Between(usize),
}

/// [`hold_gradient`], saying where each key of the held gradient came from.
pub fn hold_gradient_traced(keys: &mut Vec<(f32, [f32; 3])>, glow: f32) -> (bool, Vec<Origin>) {
    let cooling = keys.len() > 1 && keys.windows(2).all(|w| luminance(w[1].1) <= luminance(w[0].1) + 1e-4);
    if !cooling || glow <= 0.0 {
        return hold_gradient_keys(keys, glow);
    }
    // A cooling ramp (each key no brighter than the one before) stays one: every key is held by
    // its unclipped red share, which no blend of keys and no dimming can cross (the share does
    // not change with brightness), and a key its held green made brighter than the key before is
    // dimmed back, keeping its hue. So a cooling thing still only darkens, through dark
    // red-brown to nothing.
    let before = keys.clone();
    let mut prev = f32::INFINITY;
    for k in keys.iter_mut() {
        if keys_red_between(k.1, glow) {
            let l = k.1.map(lin);
            let g = (l[0] / held_share() - l[0] - l[2]).max(l[1]);
            k.1 = [l[0], g.min(1.0), l[2]].map(srgb_of);
        }
        let y = luminance(k.1);
        if y > prev && y > 0.0 {
            let f = prev / y;
            k.1 = k.1.map(|x| srgb_of(lin(x) * f));
        }
        // Bytes, then green a step up wherever rounding put the share back on the edge.
        k.1 = crate::args::hex(&hex_of(k.1)).unwrap_or(k.1);
        for _ in 0..8 {
            if !keys_red_between(k.1, glow) {
                break;
            }
            k.1[1] = (k.1[1] + 1.0 / 255.0).min(1.0);
            k.1 = crate::args::hex(&hex_of(k.1)).unwrap_or(k.1);
        }
        prev = prev.min(luminance(k.1));
    }
    (*keys != before, (0..keys.len()).map(Origin::Key).collect())
}

fn hold_gradient_keys(keys: &mut Vec<(f32, [f32; 3])>, glow: f32) -> (bool, Vec<Origin>) {
    let before = keys.clone();
    let mut origin: Vec<Origin> = (0..keys.len()).map(Origin::Key).collect();
    for k in keys.iter_mut() {
        k.1 = hold_red(k.1, glow);
    }
    let mixed = |a: [f32; 3], b: [f32; 3], t: f32| -> [f32; 3] {
        let (a, b) = (a.map(lin), b.map(lin));
        [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t].map(srgb_of)
    };
    'search: loop {
        for i in 0..keys.len().saturating_sub(1) {
            let ((u0, c0), (u1, c1)) = (keys[i], keys[i + 1]);
            for s in 1..32 {
                let t = s as f32 / 32.0;
                let c = mixed(c0, c1, t);
                if saturated_red(c, glow) {
                    if keys.len() >= max_keys() {
                        break 'search;
                    }
                    let u = dmath::round(1000.0 * (u0 + (u1 - u0) * t)) / 1000.0;
                    keys.insert(i + 1, (u, hold_red(c, glow)));
                    let from = match origin[i] {
                        Origin::Key(j) | Origin::Between(j) => j,
                    };
                    origin.insert(i + 1, Origin::Between(from));
                    continue 'search;
                }
            }
        }
        return (*keys != before, origin);
    }
    // Out of keys: hold every key against its unclipped red, which a blend cannot cross (the
    // rule's share is linear in the colour, and the clip only ever lowers red).
    *keys = before;
    for k in keys.iter_mut() {
        if saturated_red(k.1, glow) || keys_red_between(k.1, glow) {
            let l = k.1.map(lin);
            let g = (l[0] / held_share() - l[0] - l[2]).max(l[1]);
            k.1 = [l[0], g.min(1.0), l[2]].map(srgb_of);
            k.1 = crate::args::hex(&hex_of(k.1)).unwrap_or(k.1);
        }
    }
    (true, (0..keys.len()).map(Origin::Key).collect())
}

/// Whether a colour's unclipped red share passes the rule's (a blend with it may be red).
fn keys_red_between(srgb: [f32; 3], glow: f32) -> bool {
    let l = srgb.map(lin);
    let sum = l[0] + l[1] + l[2];
    glow > 0.0 && sum > 0.0 && l[0] / sum >= held_share()
}

/// sRGB to linear light, exactly as Scintilla converts a gradient's keys.
fn lin(c: f32) -> f32 {
    specula_scintilla::curve::srgb_to_linear(c)
}

fn srgb_of(l: f32) -> f32 {
    specula_scintilla::curve::linear_to_srgb(l)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_held_red_is_not_the_flash_rules_red_and_other_colours_are_untouched() {
        for glow in [0.5f32, 1.0, 2.6, 3.6, 7.0, 30.0] {
            for c in [[1.0f32, 0.0, 0.0], [0.63, 0.16, 0.03], [0.8, 0.05, 0.05], [0.3, 0.0, 0.0], [1.0, 0.13, 0.0]] {
                let h = hold_red(c, glow);
                assert!(!saturated_red(h, glow), "{c:?} at {glow}: held {h:?}");
                assert!((h[0] - c[0]).abs() <= 1.0 / 255.0 && (h[2] - c[2]).abs() <= 1.0 / 255.0 && h[1] >= c[1], "only green rises (to the byte): {c:?} -> {h:?}");
            }
            for c in [[1.0f32, 0.55, 0.16], [0.9, 0.9, 0.9], [0.2, 0.3, 1.0], [0.0, 0.0, 0.0]] {
                if !saturated_red(c, glow) {
                    assert_eq!(hold_red(c, glow), c);
                }
            }
        }
        // The rule's own figures: pure red is red, and so is a dim deep red (weighed in part).
        assert!(saturated_red([1.0, 0.0, 0.0], 1.0) && saturated_red([0.1, 0.0, 0.0], 1.0) && !saturated_red([1.0, 0.6, 0.2], 1.0));
    }

    /// The keys of a curve as bytes.
    fn bytes(j: &Json) -> Vec<String> {
        j.as_array().unwrap().iter().map(|k| k.as_array().unwrap()[1].as_str().unwrap().to_owned()).collect()
    }

    /// The fire's tongues: the cooling laws lift four of their seven keys (by up to a gain of 2.2
    /// in linear light), so they are where a colour added at compose time would show.
    const TONGUES: Cooling = Cooling { k: 2.4, ambient: 0.12, power: 1.4 };
    const OWN: [&str; 4] = ["#ffe6b0", "#ff902a", "#a05b08", "#61401a"];
    const AT: [f32; 4] = [1.0, 0.75, 0.5, 0.25];

    fn given(colours: [&str; 4]) -> Json {
        let stops: Vec<(f32, &str, &str)> = (0..4).map(|i| (AT[i], colours[i], OWN[i])).collect();
        curve_of(&stops, TONGUES, 7)
    }

    /// Black is black (the lead, 2026-11-28): a caller's black is drawn black at every key it
    /// reaches, where the library's own keys there are lifted; a white given for the first stop is
    /// white at θ = 1; nothing is added to a key at compose time.
    #[test]
    fn a_callers_black_is_black_and_its_white_white() {
        let own: Vec<(f32, &str)> = (0..4).map(|i| (AT[i], OWN[i])).collect();
        let (lib, ramp) = library_curve(&own, TONGUES, 7);
        assert!(ramp.0.iter().filter(|g| g.lift.is_some()).count() >= 3, "the tongues' keys are lifted by the laws: {ramp:?}");
        assert!(bytes(&given(["#000000"; 4])).iter().all(|k| k == "#000000"), "all black: {:?}", bytes(&given(["#000000"; 4])));
        // The tail alone black: every key only the tail's stops reach is black.
        let tail = given([OWN[0], OWN[1], "#000000", "#000000"]);
        let (b, l) = (bytes(&tail), bytes(&lib));
        for i in 0..7 {
            let t = theta(TONGUES, i as f32 / 6.0);
            if t <= 0.5 {
                assert_eq!(b[i], "#000000", "key {i} (θ {t}) is the black's alone: {b:?}");
            }
            if t >= 0.75 {
                assert_eq!(b[i], l[i], "key {i} (θ {t}) is no given stop's: {b:?}");
            }
        }
        assert_eq!(bytes(&given(["#ffffff", OWN[1], OWN[2], OWN[3]]))[0], "#ffffff");
        // The library's defaults are what the laws made: the default given is the default.
        assert_eq!(given(OWN), lib);
    }

    /// The ramp is the library's lift, stored: applied to the library's own stops it gives the
    /// library's own keys byte for byte; a colour one step of a byte off a stop moves no key by
    /// more than one step.
    #[test]
    fn the_ramp_is_the_librarys_own_lift_and_one_step_is_one_step() {
        let own: Vec<(f32, &str)> = (0..4).map(|i| (AT[i], OWN[i])).collect();
        let (lib, ramp) = library_curve(&own, TONGUES, 7);
        let cols: Vec<(f32, [f32; 3])> = own.iter().map(|(t, s)| (*t, hex(s).unwrap())).collect();
        let yes = [true; 4];
        for (i, key) in bytes(&lib).iter().enumerate() {
            let t = theta(TONGUES, i as f32 / 6.0);
            let (c, _) = stops_at(&cols, &yes, t);
            let b = dmath::pow(t.max(1e-4), TONGUES.power);
            assert_eq!(&hex_of(ramp.0[i].apply(c.map(|x| x * b))), key, "key {i}");
        }
        let l = bytes(&lib).iter().map(|k| hex(k).unwrap()).collect::<Vec<_>>();
        for s in 0..4 {
            for ch in 0..3 {
                for d in [-1.0f32, 1.0] {
                    let mut c = hex(OWN[s]).unwrap();
                    c[ch] = (c[ch] + d / 255.0).clamp(0.0, 1.0);
                    let off = hex_of(c);
                    let mut colours = OWN;
                    colours[s] = off.as_str();
                    for (i, k) in bytes(&given(colours)).iter().enumerate() {
                        let k = hex(k).unwrap();
                        let most = (0..3).map(|j| (k[j] - l[i][j]).abs() * 255.0).fold(0.0f32, f32::max);
                        assert!(most <= 1.0 + 1e-3, "stop {s} channel {ch} {d}: key {i} moves {most} steps");
                    }
                }
            }
        }
    }

    #[test]
    fn a_cooling_part_darkens_and_reddens_with_age() {
        let c = Cooling { k: 1.6, ambient: 0.2, power: 1.5 };
        let j = curve(&[(1.0, "#ffe6b0"), (0.6, "#ff8a2a"), (0.3, "#a02808")], c, 6);
        let keys = j.as_array().unwrap();
        assert_eq!(keys.len(), 6);
        let col = |i: usize| hex(keys[i].as_array().unwrap()[1].as_str().unwrap()).unwrap();
        let lum = |c: [f32; 3]| c[0] + c[1] + c[2];
        for i in 1..6 {
            assert!(lum(col(i)) < lum(col(i - 1)), "key {i} is not darker");
        }
        // Green falls faster than red: the hue moves from yellow to red, never to pink or blue.
        let (a, b) = (col(0), col(5));
        assert!(a[1] / a[0] > b[1] / b[0]);
        assert!(b[2] <= b[1] + 0.01);
        assert!(theta(c, 0.0) == 1.0 && theta(c, 1.0) > 0.2);
    }
}
