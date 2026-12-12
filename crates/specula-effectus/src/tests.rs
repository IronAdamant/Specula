//! The whole-table tests (docs/design/EFFECTUS.md, "How an entry is verified"): every entry is
//! tested by being in the table.

use crate::catalogue::{self, MAX_ANSWER_BYTES, MAX_INDEX_BYTES, MAX_ROWS_BYTES, MAX_SHORT_BYTES};
// The whole-table tests compose without the governor's refusal, so an entry that flashes by
// design is still composed at every corner (EFFECTUS.md, "Not shown before the governor,
// enforced (L2)"); the refusal itself is tested through `crate::compose::compose` by its path.
use crate::compose::{compose_unguarded as compose, Cost, Palette, SoundPart};
use crate::table::{aliases, args_of, entries, find, nearest, Default, Entry, Found, Kind, Unit};
use crate::{Args, ProjectEffect};
use specula_core::rng::Rng;
use specula_core::Json;
use specula_scintilla::check::Limits;
use specula_scintilla::eval::{self, EmitterPlan, EvalStats, Instance, Placement};
use specula_scintilla::{library, Params};

mod numeri;
mod old_explosion;

fn found(e: &'static Entry) -> Found {
    Found { entry: e, alias: None }
}

/// The numeric arguments whose corners are drawn: the entry's own numbers, `size`, `intensity`
/// and a loop's `duration` (sound, volume and seed change no particle).
fn corner_args(e: &Entry) -> Vec<crate::table::Arg> {
    args_of(e).into_iter().filter(|a| !matches!(a.unit, Unit::Bool | Unit::Colour) && !matches!(a.name, "seed" | "volume")).collect()
}

/// The range `arg` takes in a set whose booleans read as `flag` says: its narrowed range when its
/// choice is at the narrowing's `when` (EFFECTUS.md 1(g)), else its static range.
fn range_in(arg: &crate::table::Arg, flag: impl Fn(&str) -> bool) -> (f64, f64) {
    match arg.narrowed {
        Some(n) => arg.range_when(flag(n.by)),
        None => (arg.min, arg.max),
    }
}

/// Every corner of the numeric arguments (and with `duration` left out), with `plane` off and on;
/// an argument `plane` narrows takes its narrowed ends with `plane` on (L1). Set together, so the
/// narrowing is judged once.
fn corners(e: &'static Entry) -> Vec<Args> {
    let f = found(e);
    let nums = corner_args(e);
    let defaults = Args::defaults(&f);
    let mut out = Vec::new();
    for bits in 0u32..(1 << nums.len()) {
        for plane in [false, true] {
            let mut a = defaults.clone();
            let flag = |name: &str| if name == "plane" { plane } else { defaults.flag(name) };
            let mut pairs: Vec<(String, Json)> = Vec::new();
            for (i, n) in nums.iter().enumerate() {
                let (lo, hi) = range_in(n, flag);
                pairs.push((n.name.into(), Json::from(if bits >> i & 1 == 1 { hi } else { lo })));
            }
            pairs.push(("plane".into(), Json::from(plane)));
            a.set_all(&f, &pairs).unwrap();
            out.push(a);
        }
    }
    out
}

/// Arguments drawn inside the box (32 per entry, seeded), with booleans drawn too. The draws are
/// taken in the catalogue's order, as they always were (so no entry without a narrowing draws
/// anything else), and the booleans are applied first: a number a drawn choice narrows is drawn
/// inside its narrowed range (L1).
fn inside(e: &'static Entry, n: usize) -> Vec<Args> {
    let f = found(e);
    let mut rng = Rng::named(7, e.name);
    (0..n)
        .map(|_| {
            let mut a = Args::defaults(&f);
            // (argument, a JSON value, or the fraction of its range drawn for a number).
            let mut draws: Vec<(crate::table::Arg, Result<Json, f32>)> = Vec::new();
            for arg in args_of(e) {
                let v = match arg.unit {
                    Unit::Bool => Ok(Json::from(rng.chance(0.5))),
                    Unit::Colour => Ok(Json::from(crate::args::hex_of([rng.f32(), rng.f32(), rng.f32()]))),
                    _ if arg.default == Default::None && rng.chance(0.5) => continue,
                    _ => Err(rng.f32()),
                };
                draws.push((arg, v));
            }
            let flag = |name: &str| draws.iter().find(|(d, _)| d.name == name).and_then(|(_, v)| v.as_ref().ok()).and_then(Json::as_bool).unwrap_or_else(|| a.flag(name));
            let pairs: Vec<(String, Json)> = draws
                .iter()
                .map(|(arg, v)| {
                    let v = match v {
                        Ok(j) => j.clone(),
                        Err(u) => {
                            let (lo, hi) = range_in(arg, flag);
                            let x = lo + (hi - lo) * f64::from(*u);
                            Json::from(match (arg.integer, arg.narrowed.is_some()) {
                                (false, _) => x,
                                (true, false) => specula_core::dmath::round_f64(x),
                                (true, true) => specula_core::dmath::round_f64(x).clamp(specula_core::dmath::ceil_f64(lo), specula_core::dmath::floor_f64(hi)),
                            })
                        }
                    };
                    (arg.name.to_owned(), v)
                })
                .collect();
            a.set_all(&f, &pairs).unwrap();
            a
        })
        .collect()
}

/// Turns the boolean `name` over; an argument it narrows, outside its narrowed range once the
/// choice is at the narrowing's `when`, moves to the nearer end of that range (L1). Set together.
fn flip(e: &'static Entry, a: &mut Args, name: &str) {
    let on = !a.flag(name);
    let mut pairs = vec![(name.to_owned(), Json::from(on))];
    pairs.extend(narrowed_ends(e, a, name, on));
    a.set_all(&found(e), &pairs).unwrap();
}

/// The narrowed arguments of `e` that the choice `name` at `on` narrows and that `a` holds outside
/// their narrowed range, each moved to the nearer end of it.
fn narrowed_ends(e: &'static Entry, a: &Args, name: &str, on: bool) -> Vec<(String, Json)> {
    let mut out = Vec::new();
    for arg in args_of(e) {
        if let (Some(n), Some(crate::args::Value::Num(x))) = (arg.narrowed, a.get(arg.name)) {
            if n.by == name && n.when == on && !(n.min..=n.max).contains(&x) {
                out.push((arg.name.to_owned(), Json::from(x.clamp(n.min, n.max))));
            }
        }
    }
    out
}

/// Every role at one colour.
fn coloured(e: &'static Entry, base: &Args, hex: &str) -> Args {
    let f = found(e);
    let mut a = base.clone();
    for r in e.roles {
        a.set(&f, r.name, &Json::from(hex)).unwrap();
    }
    a
}

/// The composer changed the entry to keep it under three flashes a second (faded, dimmed, greyed
/// or left a part out): an entry keeps the rule by its own formula, so this is a fault of it.
fn repaired(c: &crate::Composite) -> bool {
    c.notes.iter().any(|n| n.contains("to stay within 3 flashes a second"))
}

/// A colour given flashes and is drawn as given ([`crate::RED_GIVEN`], [`crate::FLASH_GIVEN`]).
fn red_given(c: &crate::Composite) -> bool {
    blamed(c).is_some()
}

/// Composes and holds everything the design guarantees of one composition.
fn holds(e: &'static Entry, a: &Args, what: &str) -> Cost {
    let f = found(e);
    let c = compose(&f, a, None).unwrap_or_else(|err| panic!("{} {what} {}: {err}", e.name, a.given_json()));
    assert!(!repaired(&c), "{} {what} {}: the entry was repaired against flashing: {:?}", e.name, a.given_json(), c.notes);
    if red_given(&c) {
        // A saturated red the caller gave, drawn as given: the check refuses it with its figure.
        let cost = Cost::of(&c);
        let flash = crate::compose::checks(&c, &cost, true).into_iter().find(|x| x.check == "flash_rate").unwrap();
        assert!(!flash.ok && flash.value > 3.0, "{} {what} {}: said to flash, measured {}", e.name, a.given_json(), flash.value);
        return cost;
    }
    let back = specula_scintilla::Effect::parse(&c.effect.to_json()).unwrap_or_else(|err| panic!("{} {what}: round trip {err}", e.name));
    assert_eq!(back, c.effect, "{} {what}: the effect reads back the same", e.name);
    let cost = Cost::of(&c);
    let checks = crate::compose::checks(&c, &cost, true);
    let get = |n: &str| checks.iter().find(|x| x.check == n).unwrap_or_else(|| panic!("check {n}"));
    let limits = Limits::default();
    assert_eq!(get("peak_particles").value, f64::from(cost.particles), "{} {what}: cost.particles is vfx_check's peak", e.name);
    assert_eq!(get("overdraw").value, f64::from(cost.fill_framed), "{} {what}: cost.fill_framed is vfx_check's overdraw at the framing view", e.name);
    let at_8m = crate::compose::checks(&c, &cost, false);
    assert_eq!(at_8m.iter().find(|x| x.check == "overdraw").unwrap().value, f64::from(cost.fill), "{} {what}: cost.fill is vfx_check's overdraw", e.name);
    assert_eq!(get("flash_rate").value, f64::from(cost.flash_hz), "{} {what}: cost.flash_hz is vfx_check's flash rate", e.name);
    assert!(cost.particles <= limits.max_per_effect, "{} {what} {}: {} particles at its peak, over {}", e.name, a.given_json(), cost.particles, limits.max_per_effect);
    assert!(cost.fill_framed <= limits.fill_cap, "{} {what} {}: {} screens of fill at {} m, over {}", e.name, a.given_json(), cost.fill_framed, cost.view_m, limits.fill_cap);
    assert!(cost.flash_hz <= 3.0, "{} {what} {}: flashes {} a second", e.name, a.given_json(), cost.flash_hz);
    let errors: Vec<_> = checks.iter().filter(|x| !x.ok && x.severity == "error").collect();
    assert!(errors.is_empty(), "{} {what} {}: {errors:?}", e.name, a.given_json());
    assert_eq!(cost.lights, u32::from(c.effect.light.is_some()));
    assert_eq!(cost.decals, u32::from(c.decal.is_some()));
    assert_eq!(cost.draw_calls, 0);
    if e.kind == Kind::Oneshot {
        assert!(cost.ends_s.is_some(), "{} {what}: a one-shot ends", e.name);
    }
    cost
}

#[test]
fn every_entry_holds_at_its_defaults_and_every_corner() {
    let mut n = 0;
    for e in entries() {
        holds(e, &Args::defaults(&found(e)), "defaults");
        for a in corners(e) {
            holds(e, &a, "corner");
            n += 1;
        }
        // Colours at the extremes: white, saturated red (the red-flash signal), black, at the
        // defaults and the largest and smallest corners.
        let cs = corners(e);
        let picks = [Args::defaults(&found(e)), cs[cs.len() - 2].clone(), cs[0].clone()];
        for base in &picks {
            for hex in ["#ffffff", "#ff0000", "#000000"] {
                holds(e, &coloured(e, base, hex), hex);
            }
        }
        // Every boolean flipped by itself at the defaults and both extreme corners.
        for base in &picks {
            for arg in args_of(e).into_iter().filter(|a| a.unit == Unit::Bool) {
                let mut a = base.clone();
                flip(e, &mut a, arg.name);
                holds(e, &a, arg.name);
            }
        }
    }
    assert!(n > 100, "{n} corners");
}

#[test]
fn every_entry_holds_inside_its_box() {
    for e in entries() {
        for a in inside(e, 32) {
            holds(e, &a, "inside");
        }
    }
}

/// At its defaults, and as every alias, an entry fits `vfx_check`'s own reference view (8 m) on
/// one instance's fill cap: what an agent that names it and changes nothing gets passes the check.
#[test]
fn every_entry_and_alias_as_named_passes_vfx_check_at_8_m() {
    let words = entries().iter().map(|e| e.name).chain(aliases().iter().map(|a| a.name));
    for w in words {
        let f = find(w).unwrap();
        let c = compose(&f, &Args::defaults(&f), None).unwrap();
        let cost = Cost::of(&c);
        let failed: Vec<_> = crate::compose::checks(&c, &cost, false).into_iter().filter(|x| !x.ok && x.severity == "error").collect();
        assert!(failed.is_empty(), "{w}: {failed:?}");
        assert!(cost.fill <= Limits::default().fill_cap, "{w}: {} screens at 8 m", cost.fill);
    }
}

#[test]
fn every_alias_names_an_entry_with_numbers_in_range() {
    for al in aliases() {
        let f = find(al.name).unwrap_or_else(|_| panic!("{}", al.name));
        assert_eq!(f.entry.name, al.of);
        assert!(crate::table::entry(al.name).is_none(), "{}: an alias is not also an entry", al.name);
        for (k, v) in al.sets {
            let arg = args_of(f.entry).into_iter().find(|a| a.name == *k).unwrap_or_else(|| panic!("{}: no argument {k}", al.name));
            assert!((arg.min..=arg.max).contains(v), "{}: {k} = {v}", al.name);
        }
        holds(f.entry, &Args::defaults(&f), al.name);
    }
    let mut words: Vec<&str> = entries().iter().map(|e| e.name).chain(aliases().iter().map(|a| a.name)).collect();
    let n = words.len();
    words.sort();
    words.dedup();
    assert_eq!(words.len(), n, "names and aliases are unique");
}

#[test]
fn every_argument_is_well_formed() {
    for e in entries() {
        let all = args_of(e);
        for (i, a) in all.iter().enumerate() {
            assert!(a.name.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'), "{}.{}", e.name, a.name);
            assert!(all[..i].iter().all(|b| b.name != a.name), "{}.{} twice", e.name, a.name);
            if let Default::Num(d) = a.default {
                assert!(a.min <= d && d <= a.max, "{}.{}: default outside its range", e.name, a.name);
            }
            if let Default::Colour(c) = a.default {
                assert!(crate::args::hex(c).is_some(), "{}.{}", e.name, a.name);
            }
        }
        if let Some(b) = e.behaviour {
            assert!(e.args.iter().any(|a| a.name == b.arg && a.default == Default::Bool(false)), "{}: a behaviour is off unless asked", e.name);
        }
        assert!(e.parts.particles);
        assert!(!e.about.is_empty() && e.about.len() <= 200);
    }
}

/// The eight old built-in names stay entries of the table (a saved world naming one still plays
/// something). What they compose is the table's to change: a game that keeps the old look
/// carries its own copies (Sepulcra does: the engine's
/// `every_effect_sepulcra_plays_composes_byte_for_byte_as_before_the_library`).
#[test]
fn the_eight_old_built_in_names_are_entries() {
    let mut seen = 0;
    for (name, _) in library::builtins() {
        let e = crate::table::entry(name).unwrap_or_else(|| panic!("built-in {name} is an entry"));
        assert!(e.builtin);
        compose(&found(e), &Args::defaults(&found(e)), None).unwrap_or_else(|err| panic!("{name}: {err}"));
        seen += 1;
    }
    assert_eq!(seen, 8);
    assert_eq!(entries().iter().filter(|e| e.builtin).count(), 8);
}

/// Sepulcra's palette names its fire colours `fire_core`, `fire_flame`, `fire_ember`, the very
/// colours of the built-in fire: through its palette, its fire is unchanged.
#[test]
fn sepulcras_palette_colours_the_fire() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../games/sepulcra/assets/style.json");
    let style = Json::parse(&std::fs::read_to_string(path).expect("Sepulcra's style.json")).unwrap();
    let pal = Palette::from_style(&style);
    assert!(pal.role("fire", "core").is_some(), "the palette names fire_core");
    // Sepulcra plays its own copies of the old effects (games/sepulcra/assets/effects); the
    // table's entries under its palette take the palette's colours.
    for (name, _) in library::builtins() {
        let e = crate::table::entry(name).unwrap();
        compose(&found(e), &Args::defaults(&found(e)), Some(&pal)).unwrap_or_else(|err| panic!("{name}: {err}"));
    }
    let fire = find("fire").unwrap();
    let flame = crate::args::hex_of(pal.role("fire", "flame").unwrap());
    let c = compose(&fire, &Args::defaults(&fire), Some(&pal)).unwrap();
    assert!(c.effect.to_json().to_string().contains(&flame), "the fire's light is Sepulcra's fire_flame {flame}");
    // A palette that differs gives the entry its colour; a call's colour wins over it.
    let green = Palette { colours: vec![("fire_flame".into(), [0.2, 0.9, 0.3])], roles: vec![], ..Palette::default() };
    let c = compose(&fire, &Args::defaults(&fire), Some(&green)).unwrap();
    assert!(c.effect.to_json().to_string().contains("#33e64d"), "{}", c.effect.to_json());
    let a = Args::parse(&fire, Some(&Json::parse(r##"{"flame": "#0000ff"}"##).unwrap())).unwrap();
    let c = compose(&fire, &a, Some(&green)).unwrap();
    assert!(c.effect.to_json().to_string().contains("#0000ff") && !c.effect.to_json().to_string().contains("#33e64d"));
    // The effects section maps a role to a palette colour of another name.
    let mapped = Palette { colours: vec![("rune_glow".into(), [0.2, 0.9, 0.3])], roles: vec![("fire".into(), "flame".into(), "rune_glow".into())], ..Palette::default() };
    let c = compose(&fire, &Args::defaults(&fire), Some(&mapped)).unwrap();
    assert!(c.effect.to_json().to_string().contains("#33e64d"));
}

#[test]
fn one_shots_end_when_they_say() {
    for e in entries().iter().filter(|e| e.kind == Kind::Oneshot) {
        let mut sets = vec![Args::defaults(&found(e))];
        sets.extend(corners(e).into_iter().step_by(7));
        for a in sets {
            let c = compose(&found(e), &a, None).unwrap();
            let end = c.ends_after().unwrap_or_else(|| panic!("{} ends", e.name));
            let fx_end = c.effect.finished_after().unwrap();
            let t = f64::from(fx_end) + 0.01;
            let inst = Instance { effect: &c.effect, params: Params::default(), seed: 1, start: 0.0, placement: Placement::at([0.0; 3]), track: None, ground: None, target: None, wind: eval::Wind::NONE };
            let mut out = Vec::new();
            let mut st = EvalStats::default();
            eval::evaluate(&inst, t, &[EmitterPlan::default(); 8], 100_000, u64::MAX, &mut out, &mut st);
            assert_eq!(st.live, 0, "{} {}: particles alive after the end", e.name, a.given_json());
            if let Some(l) = &c.effect.light {
                assert_eq!(l.level(f64::from(end) + 0.01, 1), 0.0, "{}: the light is out", e.name);
            }
            if let Some(s) = &c.sound {
                if let SoundPart::Recipe(r) = &s.part {
                    assert!(r.get("duration").and_then(Json::as_f64).unwrap() as f32 <= end, "{}: the sound ends by the end", e.name);
                }
            }
            if let Some(d) = &c.decal {
                let mut d = d.clone();
                d.start = Some(0.0);
                assert_eq!(d.opacity_at(f64::from(end) + 0.01), 0.0, "{}: the decal is gone", e.name);
            }
        }
    }
}

#[test]
fn the_live_count_never_passes_the_predicted_peak() {
    for e in entries() {
        let mut sets = vec![Args::defaults(&found(e))];
        sets.extend(corners(e).into_iter().step_by(5));
        for a in sets {
            let c = compose(&found(e), &a, None).unwrap();
            let peak = c.effect.peak();
            let span = f64::from(c.effect.finished_after().unwrap_or(3.0 * c.effect.max_lifetime()));
            for i in 0..16 {
                let t = span * f64::from(i) / 15.0;
                for seed in [1, 99] {
                    let inst = Instance { effect: &c.effect, params: Params::default(), seed, start: 0.0, placement: Placement::at([0.0; 3]), track: None, ground: None, target: None, wind: eval::Wind::NONE };
                    let mut out = Vec::new();
                    let mut st = EvalStats::default();
                    eval::evaluate(&inst, t, &[EmitterPlan::default(); 8], 100_000, u64::MAX, &mut out, &mut st);
                    // Scintilla's peak counts a stream as rate x lifetime; births jittered inside
                    // their slot can put up to two more of each stream alive at once (the window
                    // of a lifetime holds ceil(rate x lifetime) + 1 slots).
                    let streams = c.effect.emitters.iter().filter(|m| m.rate > 0.0).count() as f32;
                    assert!(st.live as f32 <= peak + 2.0 * streams, "{} {} at {t:.2} s: {} alive, peak {peak}", e.name, a.given_json(), st.live);
                }
            }
        }
    }
}

/// The golden hashes' writer: one composition's bytes, under the word it was asked by.
fn golden_put(h: &mut specula_core::hash::StableHasher, word: &str, c: &crate::Composite) {
    h.write_str(word);
    h.write_str(&c.effect.to_json().to_string());
    h.write_str(&c.decal.as_ref().map_or(String::new(), |d| d.to_json().to_string()));
    h.write_str(&format!("{:?}", c.decal_variants));
    h.write_str(&c.sound.as_ref().map_or(String::new(), |s| match &s.part {
        SoundPart::Recipe(r) => r.to_string(),
        SoundPart::Named(n) => n.clone(),
    }));
    h.write_f32(c.shake.unwrap_or(-1.0));
    h.write_str(&c.notes.join("\n"));
}

/// A golden hash's start (the seed every one of the three takes).
fn golden_hasher() -> specula_core::hash::StableHasher {
    specula_core::hash::StableHasher::with_seed(0xEFFE_C705)
}

/// The alias whose numbers build item C moves with fire's (its `height` 1.2 becomes a heat
/// release): its compositions are held by (iii), not (i) (EFFECTUS.md, the build list, item B).
const GOLDEN_FIRE_ALIAS: &str = "torch";

/// The bytes of every entry composed at its defaults, held in three hashes (EFFECTUS.md, the build
/// list, item B, split on the code of 138e643c): any change to the table's composition is a
/// decision (change the number with it, and say why in the commit). **(i)** every entry and every
/// alias at its defaults but [`GOLDEN_FIRE_ALIAS`], with gore unset and on, and every texture the
/// entries draw with, by its pixels. An entry added to the table after the split goes here at its
/// defaults and into (ii) by its corners (the rule's words: "every entry ... but `torch`"; "every
/// entry's corners but fire's").
#[test]
fn the_table_at_its_defaults_is_held_by_a_golden_hash() {
    let mut h = golden_hasher();
    // Every entry and every alias at its defaults, with blood on (gore unset leaves it out).
    let on = with_gore(crate::Gore::On);
    for w in entries().iter().map(|e| e.name).chain(aliases().iter().map(|a| a.name)).filter(|w| *w != GOLDEN_FIRE_ALIAS) {
        let f = find(w).unwrap();
        golden_put(&mut h, w, &compose(&f, &Args::defaults(&f), None).unwrap());
        golden_put(&mut h, w, &compose(&f, &Args::defaults(&f), Some(&on)).unwrap());
    }
    // Every texture the entries draw with, by its pixels.
    for n in specula_scintilla::textures::PARTICLE_NAMES.iter().chain(specula_scintilla::textures::DECAL_NAMES) {
        let img = specula_scintilla::textures::builtin(n).unwrap();
        h.write_str(n);
        h.write_u32(img.width);
        h.write_u32(img.height);
        h.write_bytes(&img.pixels);
    }
    let got = h.finish();
    assert_eq!(got, GOLDEN, "the table's composition at its defaults changed: {got:#018x}");
}

/// **(ii)** every eleventh corner (the numbers' extremes, plane on and off, as the one hash took
/// them before the split) of every entry but fire, with blood on.
#[test]
fn every_entrys_corners_but_fires_are_held_by_a_golden_hash() {
    let mut h = golden_hasher();
    let on = with_gore(crate::Gore::On);
    for e in entries().iter().filter(|e| e.name != "fire") {
        for a in corners(e).iter().step_by(11) {
            golden_put(&mut h, e.name, &compose(&found(e), a, Some(&on)).unwrap());
        }
    }
    let got = h.finish();
    assert_eq!(got, GOLDEN_CORNERS, "the corners' composition changed: {got:#018x}");
}

/// **(iii)** fire's every eleventh corner, with blood on, and [`GOLDEN_FIRE_ALIAS`] at its
/// defaults, with gore unset and on: what build item C takes again when `heat_release` replaces
/// `height`.
#[test]
fn fires_corners_and_the_torch_are_held_by_a_golden_hash() {
    let mut h = golden_hasher();
    let on = with_gore(crate::Gore::On);
    let fire = crate::table::entry("fire").unwrap();
    for a in corners(fire).iter().step_by(11) {
        golden_put(&mut h, fire.name, &compose(&found(fire), a, Some(&on)).unwrap());
    }
    let f = find(GOLDEN_FIRE_ALIAS).unwrap();
    golden_put(&mut h, GOLDEN_FIRE_ALIAS, &compose(&f, &Args::defaults(&f), None).unwrap());
    golden_put(&mut h, GOLDEN_FIRE_ALIAS, &compose(&f, &Args::defaults(&f), Some(&on)).unwrap());
    let got = h.finish();
    assert_eq!(got, GOLDEN_FIRE, "fire's corners or the torch changed: {got:#018x}");
}

// Re-pinned in the fourth round of the look (2026-11-27): the hash now covers every alias, every
// eleventh corner, the textures' pixels, the decal atlases and the notes; it holds the third
// round's new looks (billowed smoke, sheets for large fires, burn and splatter drawn anew, the one
// light law of fire and of the blast), the rule that a colour given is never moved, and the mends
// that keep the flash rule by formula over 2,000 drawn sets a word (sheets as many alive at any
// height; a large plume's puffs living no longer than the format allows).
// Re-pinned at the join of the look onto the engine side (2026-11-28): only blood_hit and its
// aliases composed with gore unset changed (the engine side keeps an all-gore effect's timing by
// a silent keeper emitter, `GORE_KEEPER`); the same hash without those compositions is
// 0xd3be4ad54cb7aacc on both the look branch (f4bb5015) and the join.
// Re-pinned on purpose (2026-11-28, the colour rule stop by stop): the library's red role colours
// and the sparks' constant were put inside the flash rule by their own values (fire flame #ff902a
// and ember #a05b08, explosion ember #e2801c, embers flame #ff921f and ember #c26f0c, sparks and
// welding cool #ff902a and their last stop #a05b08), so the hold no longer moves them; and the
// impact's light reaches 1.549 m by its own law at every radius and size (it was 1.2 m, and 15 m
// at radius 3). Particles seeded by an emitter's name move no composition.
// Re-pinned on purpose (2026-11-28, every entry under the measured check at eight seeds): only
// the fire (and its aliases torch, campfire, bonfire, brazier) and steam moved. A fire's light
// breathes at its puffing frequency (1.5/√D, held at 2.6: the campfire's and the bonfire's
// changed, the fire's, torch's and brazier's stayed 2.6), a large fire's sheets are born at the
// puffing rate and live as much longer, and its sheets', embers' and smoke's eddies change more
// slowly as the sheets take over (none of this where there are no sheets); steam's curl field
// changes at 0.3 where it was 1.0. The black-is-black commit before it left the hash as it was.
// Re-pinned on purpose (2026-11-28, the explosion one flash as a whole): only the explosion and
// its aliases (blast, boom, grenade) moved, the one entry whose source changed. Its charring
// shell is the smoke's first second (no `char` emitter; the smoke born at 0.03 s with the
// shell's heat ramp over its first 0.15 of life), its dust skirt is held back by a drag of 8, its
// debris is smaller and thrown slower, and its sparks are held back by a drag of 3.5.
// Split into three on 2026-12-11 (EFFECTUS.md, the build list, item B, its first commit), each
// taken on the code of 138e643c, whose one hash was 0x6094_e9ee_73da_8590 and is unmoved there:
// (i) the defaults but the torch, and the textures; (ii) the corners but fire's; (iii) fire's
// corners and the torch.
const GOLDEN: u64 = 0xf2cb_062d_cc69_d942;
const GOLDEN_CORNERS: u64 = 0x0d8f_2103_34d1_64ba;
const GOLDEN_FIRE: u64 = 0xb0db_3507_1c1c_eb4f;

#[test]
fn words_are_found_and_typos_answered_with_the_nearest() {
    assert_eq!(find("torch").unwrap().entry.name, "fire");
    assert_eq!(find("explosion").unwrap().alias, None);
    let near = find("explosoin").unwrap_err();
    assert_eq!(near.first(), Some(&"explosion"), "{near:?}");
    assert!(nearest("sprk").contains(&"sparks"), "{:?}", nearest("sprk"));
    assert!(find("").is_err());
    let f = find("bonfire").unwrap();
    let a = Args::defaults(&f);
    assert_eq!(a.num("radius"), 1.6);
    assert!(a.given("radius") && !a.given("height"));
}

#[test]
fn arguments_are_refused_as_data() {
    let f = find("fire").unwrap();
    let bad = |s: &str| Args::parse(&f, Some(&Json::parse(s).unwrap())).unwrap_err();
    let e = bad(r#"{"radios": 1}"#);
    assert_eq!((e.code, e.field.as_str()), ("unknown_arg", "args.radios"));
    assert!(e.allowed.unwrap().contains("radius"));
    assert_eq!(bad(r#"{"radius": 9}"#).code, "out_of_range");
    assert_eq!(bad(r#"{"radius": "big"}"#).code, "bad_type");
    assert_eq!(bad(r#"{"core": "red"}"#).code, "bad_type");
    assert_eq!(bad(r#"{"seed": 1.5}"#).code, "not_integer");
    assert_eq!(bad(r#"{"light": 1}"#).code, "bad_type");
    assert_eq!(bad("[1]").code, "bad_type");
    let many = format!("{{{}}}", (0..40).map(|i| format!("\"a{i}\": 1")).collect::<Vec<_>>().join(","));
    assert_eq!(bad(&many).code, "too_many");
    // A behaviour is named only when asked, and never run here.
    let c = compose(&f, &Args::defaults(&f), None).unwrap();
    assert!(c.behaviour.is_none());
    let a = Args::parse(&f, Some(&Json::parse(r#"{"spread": true, "radius": 1}"#).unwrap())).unwrap();
    let c = compose(&f, &a, None).unwrap();
    assert_eq!(c.behaviour.as_ref().map(|b| b.name), Some("ignite"));
}

#[test]
fn answers_stay_under_their_ceilings() {
    let index = catalogue::index().to_string();
    assert!(index.len() <= MAX_INDEX_BYTES, "the index is {} bytes", index.len());
    for e in entries() {
        assert!(index.contains(e.name), "{} is in the index", e.name);
    }
    for al in aliases() {
        assert!(index.contains(al.name), "{} is in the index", al.name);
    }
    let words = entries().iter().map(|e| e.name).chain(aliases().iter().map(|a| a.name));
    for w in words {
        let f = find(w).unwrap();
        let short = catalogue::describe(&f, &Args::defaults(&f), None, false).unwrap().to_string();
        assert!(short.len() <= MAX_SHORT_BYTES, "{w}: {} bytes", short.len());
        let full = catalogue::describe(&f, &Args::defaults(&f), None, true).unwrap().to_string();
        assert!(full.len() <= MAX_ANSWER_BYTES, "{w}: {} bytes full", full.len());
    }
    let mut cursor = 0;
    let mut seen = 0;
    loop {
        let page = catalogue::rows(None, None, cursor, 64);
        let s = page.to_string();
        assert!(s.len() <= MAX_ROWS_BYTES, "a page is {} bytes", s.len());
        seen += page.get("rows").and_then(Json::as_array).unwrap().len();
        match page.get("next_cursor").and_then(Json::as_u64) {
            Some(n) => cursor = n as usize,
            None => break,
        }
    }
    assert_eq!(seen, entries().len());
    assert_eq!(catalogue::rows(Some("fire"), None, 0, 64).get("total").and_then(Json::as_u64), Some(2));
}

#[test]
fn a_composition_is_the_same_bytes_every_time() {
    for e in entries() {
        for a in inside(e, 4) {
            let x = compose(&found(e), &a, None).unwrap();
            let y = compose(&found(e), &a, None).unwrap();
            assert_eq!(x.effect.to_json().to_string(), y.effect.to_json().to_string());
            assert_eq!(x, y);
        }
    }
}

#[test]
fn project_files_keep_an_entry_or_a_whole_effect() {
    let pe = ProjectEffect::parse(&Json::parse(r##"{"effectus": 1, "from": "explosion", "args": {"radius": 4, "core": "#9cff4f"}, "sound": "my_boom"}"##).unwrap()).unwrap();
    let c = pe.compose(None, None).unwrap();
    assert_eq!(c.entry, "explosion");
    assert!(matches!(&c.sound.as_ref().unwrap().part, SoundPart::Named(n) if n == "my_boom"));
    let c2 = pe.compose(Some(&Json::parse(r#"{"radius": 1}"#).unwrap()), None).unwrap();
    assert_ne!(c.effect, c2.effect, "a component's args go over the file's");
    let whole = ProjectEffect::parse(&Json::parse(r#"{"effectus": 1, "effect": {"emitters": [{"rate": 4}]}}"#).unwrap()).unwrap();
    assert!(whole.compose(None, None).is_ok());
    assert!(whole.compose(Some(&Json::parse(r#"{"radius": 1}"#).unwrap()), None).is_err());
    for bad in [
        r#"{"from": "fire"}"#,
        r#"{"effectus": 2, "from": "fire"}"#,
        r#"{"effectus": 1, "from": "fier"}"#,
        r#"{"effectus": 1, "from": "fire", "args": {"radius": 99}}"#,
        r#"{"effectus": 1, "from": "fire", "effect": {}}"#,
        r#"{"effectus": 1, "effect": {"emitters": []}}"#,
        r#"{"effectus": 1, "from": "fire", "sound": "../x"}"#,
        r#"{"effectus": 1, "from": "fire", "evil": 1}"#,
        "[]",
    ] {
        assert!(ProjectEffect::parse(&Json::parse(bad).unwrap()).is_err(), "{bad}");
    }
    let e = ProjectEffect::parse(&Json::parse(r#"{"effectus": 1, "from": "fier"}"#).unwrap()).unwrap_err();
    assert_eq!(e.code, "unknown_effect");
    assert!(e.message.contains("fire"));
}


fn with_gore(g: crate::Gore) -> Palette {
    Palette { gore: g, ..Palette::default() }
}

/// Gore is the project owner's choice: off (and unset) is complete. Over the whole table and
/// every alias, at the defaults and at every corner of the arguments: no part marked as blood or
/// gore is composed, no decal so marked, and unset says why in the engine's own words; on keeps
/// every marked part (so a name in the list that is no part of the entry fails here).
#[test]
fn gore_off_and_unset_leave_out_every_marked_part_of_every_entry() {
    for (name, parts) in crate::entries::GORE {
        let e = crate::table::entry(name).unwrap_or_else(|| panic!("the gore list names '{name}', an entry"));
        let on = compose(&found(e), &Args::defaults(&found(e)), Some(&with_gore(crate::Gore::On))).unwrap();
        for p in *parts {
            assert!(*p == "decal" && on.decal.is_some() || on.effect.emitters.iter().any(|m| m.name == *p), "{name}: '{p}' is a part of it");
        }
    }
    let mut checked = 0;
    for e in entries() {
        let parts = crate::table::gore_parts(e.name);
        let mut sets = corners(e);
        sets.push(Args::defaults(&found(e)));
        for args in &sets {
            for g in [crate::Gore::Off, crate::Gore::Unset] {
                let c = compose(&found(e), args, Some(&with_gore(g))).unwrap();
                assert!(c.effect.emitters.iter().all(|m| !parts.contains(&m.name.as_str())), "{}: gore shown when {g:?}", e.name);
                assert!(!(parts.contains(&"decal") && c.decal.is_some()), "{}: a gore decal when {g:?}", e.name);
                assert_eq!(c.gore_unset, g == crate::Gore::Unset && !parts.is_empty(), "{}", e.name);
                assert_eq!(c.notes.iter().any(|n| n == crate::GORE_UNSET), c.gore_unset, "{}", e.name);
                checked += 1;
            }
        }
    }
    for a in aliases() {
        let f = find(a.name).unwrap();
        let c = compose(&f, &Args::defaults(&f), Some(&with_gore(crate::Gore::Off))).unwrap();
        let parts = crate::table::gore_parts(f.entry.name);
        assert!(c.effect.emitters.iter().all(|m| !parts.contains(&m.name.as_str())), "{}", a.name);
    }
    assert!(checked > 0);
}

/// A project's own whole effect marks its blood (`"gore": [..]`): off and unset leave it out
/// (unset says so), on keeps it, recoloured gives it the project's colour at its own
/// brightness; an effect that is all blood shows nothing when off.
#[test]
fn a_project_effect_files_blood_follows_the_gore_setting() {
    let file = |gore: &str| {
        Json::parse(&format!(
            r##"{{"effectus": 1, "gore": {gore}, "effect": {{"emitters": [
                {{"name": "blood", "rate": 12, "lifetime": 0.5, "speed": 2, "size": 0.05, "color": [[0, "#c00000"], [1, "#600000"]], "alpha": [[0, 1], [1, 0]]}},
                {{"name": "dust", "rate": 6, "lifetime": 0.8, "speed": 0.5, "size": 0.2, "color": "#9c937e", "alpha": [[0, 0.6], [1, 0]]}}]}}}}"##
        ))
        .unwrap()
    };
    let pe = ProjectEffect::parse(&file(r#"["blood"]"#)).unwrap();
    let names = |g: crate::Gore| {
        let c = pe.compose(None, Some(&with_gore(g))).unwrap();
        (c.effect.emitters.iter().map(|m| m.name.clone()).collect::<Vec<_>>(), c)
    };
    let (off, c) = names(crate::Gore::Off);
    assert_eq!(off, vec!["dust".to_owned()]);
    assert!(!c.gore_unset && !c.effect.to_json().to_string().contains("c00000"));
    let (unset, c) = names(crate::Gore::Unset);
    assert_eq!(unset, vec!["dust".to_owned()]);
    assert!(c.gore_unset && c.notes.iter().any(|n| n == crate::GORE_UNSET));
    let (none, c) = (names(crate::Gore::Unset).0, pe.compose(None, None).unwrap());
    assert_eq!(none, vec!["dust".to_owned()], "no palette is unset");
    assert!(c.gore_unset);
    assert_eq!(names(crate::Gore::On).0, vec!["blood".to_owned(), "dust".to_owned()]);
    let (_, c) = names(crate::Gore::Recoloured([0.2, 0.3, 1.0]));
    let blood = c.effect.emitters.iter().find(|m| m.name == "blood").unwrap();
    let j = blood.to_json().to_string();
    assert!(!j.contains("c00000") && !j.contains("600000"), "recoloured: {j}");
    assert!(c.effect.emitters.iter().find(|m| m.name == "dust").unwrap().to_json().to_string().contains("9c937e"), "the dust keeps its colour");
    // All blood, off: nothing shows.
    let all = ProjectEffect::parse(&file(r#"["blood", "dust"]"#)).unwrap();
    let c = all.compose(None, Some(&with_gore(crate::Gore::Off))).unwrap();
    assert_eq!(c.effect.emitters.len(), 1);
    let m = &c.effect.emitters[0];
    assert!(m.name != "blood" && m.emissive == 0.0 && c.effect.peak() < 1.0, "nothing shows: {}", c.effect.to_json());
    assert!(m.alpha.to_json().to_string().contains('0') && !m.alpha.to_json().to_string().contains('1'), "invisible: {}", m.alpha.to_json());
    // The list names the effect's own emitters, and only a whole effect has one.
    assert!(ProjectEffect::parse(&file(r#"["guts"]"#)).is_err());
    assert!(ProjectEffect::parse(&Json::parse(r#"{"effectus": 1, "from": "fire", "gore": ["flames"]}"#).unwrap()).is_err());
    // The setting from a style: on, off, a colour; anything else is unset (and refused by the style's own check).
    for (v, g) in [(r#""on""#, crate::Gore::On), (r#""off""#, crate::Gore::Off), (r##""#3050ff""##, crate::Gore::Recoloured(crate::args::hex("#3050ff").unwrap())), ("7", crate::Gore::Unset)] {
        let s = Json::parse(&format!(r#"{{"effects": {{"gore": {v}}}}}"#)).unwrap();
        assert_eq!(Palette::from_style(&s).gore, g, "{v}");
    }
    assert_eq!(Palette::from_style(&Json::parse("{}").unwrap()).gore, crate::Gore::Unset, "unset in a new project");
}

/// Gore off and unset keep an effect's own timing and show nothing of what is gore, over the
/// whole table: every entry composed with all of its parts marked as gore (and, again, with
/// only its first emitter marked), through the same path an entry with blood takes
/// (`compose_with_gore`). With on, off, unset and a colour the effect ends at the same time
/// (its particles' end and its whole end); with off and unset and everything marked, nothing is
/// seen: no emitter but the one that keeps the time (unseen), no light, no decal, no sound, no
/// shake. Two players with different settings share a world: an effect that ends itself must
/// end at the same tick for both.
#[test]
fn gore_off_and_unset_keep_every_entrys_timing_and_show_nothing_of_it() {
    let settings = [crate::Gore::On, crate::Gore::Off, crate::Gore::Unset, crate::Gore::Recoloured([0.2, 0.4, 1.0])];
    let mut checked = 0;
    for e in entries() {
        let f = found(e);
        let mut sets = vec![Args::defaults(&f)];
        sets.extend(corners(e).into_iter().step_by(7));
        for args in &sets {
            let on = compose(&f, args, Some(&with_gore(crate::Gore::On))).unwrap();
            let names: Vec<String> = on.effect.emitters.iter().map(|m| m.name.clone()).collect();
            let mut all: Vec<&str> = names.iter().map(String::as_str).collect();
            all.push("decal");
            for parts in [all.clone(), vec![all[0]]] {
                let plain = crate::compose::compose_with_gore(&f, args, Some(&with_gore(crate::Gore::On)), &parts).unwrap();
                for g in settings {
                    let c = crate::compose::compose_with_gore(&f, args, Some(&with_gore(g)), &parts).unwrap();
                    assert_eq!(c.effect.finished_after(), plain.effect.finished_after(), "{} {:?} {g:?}: the particles end when they would have", e.name, parts);
                    // The whole end (its light, sound and decal too).
                    assert_eq!(c.ends_after(), plain.ends_after(), "{} {:?} {g:?}: the effect ends when it would have", e.name, parts);
                    if parts.len() == all.len() && matches!(g, crate::Gore::Off | crate::Gore::Unset) {
                        assert!(c.effect.emitters.iter().all(|m| m.name == crate::GORE_KEEPER), "{} {g:?}: only the unseen keeper", e.name);
                        assert!(c.effect.light.is_none() && c.decal.is_none() && c.sound.is_none() && c.shake.is_none(), "{} {g:?}: nothing seen or heard", e.name);
                        assert!(c.effect.emitters.iter().all(|m| m.emissive == 0.0 && m.alpha.to_json().to_string() == "0"), "{} {g:?}", e.name);
                    }
                    // A gore decal recoloured keeps its own brightness, as its emitters do.
                    if let (crate::Gore::Recoloured(to), Some(d0), Some(d)) = (g, &plain.decal, &c.decal) {
                        if parts.contains(&"decal") {
                            let max = |c: [f32; 3]| c.iter().copied().fold(0.0f32, f32::max);
                            assert!((max(d.color) - max(d0.color).min(1.0)).abs() < 1e-4, "{}: {:?} from {:?}", e.name, d.color, d0.color);
                            assert!((d.color[0] * to[2] - d.color[2] * to[0]).abs() < 1e-4, "{}: the setting's hue {:?}", e.name, d.color);
                        }
                    }
                    checked += 1;
                }
            }
        }
    }
    assert!(checked > 100, "{checked}");
}

/// A project's whole effect that is all blood, one shot with a red light: with on, off, unset
/// and a colour it ends at the same time; off and unset show nothing and have no light (before
/// 2026-11-25 the one emitter kept lost its bursts and played for ever, its light on).
#[test]
fn a_one_shot_project_effect_all_of_blood_keeps_its_end_and_loses_its_light() {
    let pe = ProjectEffect::parse(
        &Json::parse(
            r##"{"effectus": 1, "gore": ["blood", "drops"], "effect": {"emitters": [
                {"name": "blood", "bursts": [{"time": 0, "count": 30}], "lifetime": [0.3, 0.6], "speed": 3, "size": 0.05, "color": "#c00000"},
                {"name": "drops", "bursts": [{"time": 0.1, "count": 4, "cycles": 3, "interval": 0.2}], "lifetime": 0.9, "speed": 1, "size": 0.03, "color": "#900000"}],
                "light": {"color": "#ff0000", "intensity": 4, "range": 3}}}"##,
        )
        .unwrap(),
    )
    .unwrap();
    let on = pe.compose(None, Some(&with_gore(crate::Gore::On))).unwrap();
    let end = on.effect.finished_after().expect("a one-shot");
    assert!((end - 1.4).abs() < 1e-5, "{end}");
    for g in [crate::Gore::On, crate::Gore::Off, crate::Gore::Unset, crate::Gore::Recoloured([0.1, 0.9, 0.2])] {
        let c = pe.compose(None, Some(&with_gore(g))).unwrap();
        assert_eq!(c.effect.finished_after(), Some(end), "{g:?}: the same end");
        assert_eq!(c.ends_after(), on.ends_after(), "{g:?}: the same end, its light's too");
        assert_eq!(c.kind, Kind::Oneshot, "{g:?}");
        if matches!(g, crate::Gore::Off | crate::Gore::Unset) {
            assert!(c.effect.light.is_none(), "{g:?}: no light");
            assert!(c.effect.emitters.iter().all(|m| m.name == crate::GORE_KEEPER), "{g:?}");
        } else {
            assert!(c.effect.light.is_some(), "{g:?}");
        }
    }
    // None given: unset.
    assert_eq!(pe.compose(None, None).unwrap().effect.finished_after(), Some(end));
}

/// Words that say an entry is blood or gore. An entry whose name, line or emitters say one of
/// them must be in the gore list (`entries::GORE`) with each such emitter marked: else gore off
/// would show it. (The table has no blood entry yet: the look lane brings `blood_hit` and its
/// kin, and this holds them to the list as they come.)
const GORE_WORDS: [&str; 14] = ["blood", "gore", "gory", "gib", "viscera", "guts", "entrail", "flesh", "splatter", "bleed", "wound", "dismember", "innards", "offal"];

#[test]
fn every_entry_that_says_blood_or_gore_is_in_the_gore_list() {
    let says = |s: &str| {
        let s = s.to_ascii_lowercase();
        GORE_WORDS.iter().any(|w| s.contains(w))
    };
    assert!(says("blood_hit") && says("Gibs") && !says("fire") && !says("embers"), "the words are found");
    for e in entries() {
        let c = compose(&found(e), &Args::defaults(&found(e)), Some(&with_gore(crate::Gore::On))).unwrap();
        let parts = crate::table::gore_parts(e.name);
        if says(e.name) || says(e.about) {
            assert!(!parts.is_empty(), "'{}' says blood or gore ({}) and is not in entries::GORE", e.name, e.about);
        }
        for m in &c.effect.emitters {
            if says(&m.name) {
                assert!(parts.contains(&m.name.as_str()), "'{}': its emitter '{}' says blood or gore and is not marked in entries::GORE", e.name, m.name);
            }
        }
    }
    for a in aliases() {
        if says(a.name) {
            assert!(!crate::table::gore_parts(a.of).is_empty(), "the alias '{}' says blood or gore and its entry '{}' is not in entries::GORE", a.name, a.of);
        }
    }
}

/// One rule with the style's own check (specula-model `Style::parse`): a gore colour is six
/// digits; an alpha is refused, never read as unset without a word.
#[test]
fn a_gore_colour_with_an_alpha_is_refused() {
    assert!(crate::Gore::parse(Some(&Json::from("#20a02080"))).is_err());
    assert!(crate::Gore::parse(Some(&Json::from("#20a020"))).is_ok());
}

/// A decal's variant is chosen at play time from the instance's seed (a composition no longer
/// holds the seed): 64 seeds use every cell of a 4 x 4 atlas, mirrored and not, the same seed
/// always the same cell, and a cell's rect lies inside the decal's.
#[test]
fn a_decals_variant_is_the_instances_own_from_its_seed() {
    let v = crate::DecalVariants { cols: 4, rows: 4, mirror: true };
    let mut seen = std::collections::BTreeSet::new();
    for seed in 0..64u32 {
        let (cell, mirror) = v.pick(seed);
        assert!(cell < 16);
        assert_eq!(v.pick(seed), (cell, mirror), "the same seed, the same cell");
        seen.insert(cell);
        let uv = v.uv([0.0, 0.5, 1.0, 1.0], seed);
        let (lo, hi) = (uv[0].min(uv[2]), uv[0].max(uv[2]));
        assert!(lo >= 0.0 && hi <= 1.0 + 1e-6 && uv[1] >= 0.5 && uv[3] <= 1.0 + 1e-6 && (hi - lo - 0.25).abs() < 1e-6, "{uv:?}");
        assert_eq!(uv[0] > uv[2], mirror, "a mirrored cell has u0 and u1 swapped");
    }
    assert_eq!(seen.len(), 16, "64 seeds use every cell");
    let flips = (0..64u32).filter(|s| v.pick(*s).1).count();
    assert!(flips > 8 && flips < 56, "{flips} mirrored of 64");
    let plain = crate::DecalVariants { mirror: false, ..v };
    assert!((0..64u32).all(|s| !plain.pick(s).1));
}

/// Every entry, as named and as every alias, passes the measured flash check at its defaults
/// (one instance, still, at the reference view: `specula_scintilla::pictura`), at each of eight
/// seeds, **with no exception**. The engine measures an agent's own call only past the defaults,
/// so an entry at its defaults is held here; its corners are measured by the ignored test below
/// (minutes). There is no list of entries allowed to flash: one that fails fails this test.
///
/// **At eight seeds, not one** (2026-11-28, the seventh builder): the check draws one seed of
/// particles, and a game's instances each draw their own (each emitter's stream keyed anew by a
/// suffix to its name). `steam`, `bonfire` and the explosion's alias `grenade` had passed at the
/// one seed by the luck of where their particles fell.
///
/// **The record:** the bonfire and steam were mended in their own formulas (2026-11-28, the
/// eighth builder: the puffing law; a slower curl field). The explosion (and its aliases) failed
/// at all eight seeds (8 flashes over 23% to 38% of the view, over white at about 1 s) and the
/// grenade at five, and they were the last on a list of entries allowed to flash; the list was
/// removed when they came to pass (2026-11-28, the ninth builder: at most 2.2% and 0.4%). Their
/// flashes were the composition's: at the 3 m view its particles came to ten screens of fill,
/// past the frame's cap of four, so the cap's thinning by each particle's hash dropped and
/// restored large dark puffs from frame to frame; the dust skirt, sparks and debris passed
/// through the eye; and the charring shell's own puffs faded out as the smoke's faded in. Now
/// the shell is the smoke's first second, the skirt is held back within about the fireball's
/// radius, and debris and sparks land short of the view (docs/design/EFFECTUS.md, the explosion).
#[test]
fn every_entry_passes_the_measured_check_at_its_defaults() {
    let words = entries().iter().map(|e| e.name).chain(aliases().iter().map(|a| a.name));
    let mut failing = Vec::new();
    for w in words {
        let f = find(w).unwrap();
        let c = compose(&f, &Args::defaults(&f), None).unwrap();
        for s in 0..8u32 {
            let mut e = c.effect.clone();
            if s > 0 {
                e.emitters.iter_mut().for_each(|m| m.name = format!("{}~{s}", m.name));
            }
            if let Err(err) = e.check_measured() {
                failing.push((w, format!("seed {s}: {err}")));
            }
        }
    }
    assert!(failing.is_empty(), "{failing:#?}");
}

/// What the engine decides at a spawn of `e` (`specula::effectus_compose::caller_flash`, its memo
/// and budget left out): the analytic flash rule, then the measured check at the instance's
/// params (seed 0, the world's exposure taken as 1, no asset textures). `Err`: the code and the
/// numbers that failed, as the refusal says them.
fn spawn_decision(e: &specula_scintilla::Effect) -> Result<(), (String, String)> {
    let p = Params { seed: 0, ..Params::default() };
    let hz = specula_scintilla::flash::flash(e, &p).hz;
    if hz > specula_scintilla::effect::MAX_FLASH_HZ {
        return Err(("photosensitive".into(), format!("the analytic rule: {hz:.2} flashes a second")));
    }
    e.check_measured_with(&p).map_err(|err| (err.code.to_owned(), err.message.chars().take(160).collect()))
}

/// An instance of `e` as the `s`-th instance of a game draws it (each emitter's stream keyed
/// anew by a suffix to its name), through the measured check.
fn at_seed(e: &specula_scintilla::Effect, s: u32) -> Result<(), String> {
    let mut e = e.clone();
    e.emitters.iter_mut().for_each(|m| m.name = format!("{}~{s}", m.name));
    e.check_measured().map_err(|err| err.message.chars().take(160).collect())
}

/// The seeds past the spawn's own that an accepted corner is held at.
const CORNER_SEEDS: u32 = 3;

/// **What a corner guarantees** (the lead, 2026-11-28): at every corner of every entry's arguments
/// the entry **either passes the measured check or is refused at spawn with the number that
/// failed**; never is it accepted and drawn flashing. Each corner is put to the engine's spawn
/// decision ([`spawn_decision`]); one refused is counted by entry and code (not a failure); one
/// accepted is measured again as [`CORNER_SEEDS`] more of a game's instances draw it, and fails
/// the test, named with its figures, if any of them fails the check. The table of refusals is
/// written beside the build (`target/effectus-corners.txt`).
#[test]
#[ignore = "minutes: every entry's corners through the measured flash check"]
fn every_entry_passes_the_measured_check_or_is_refused_at_every_corner() {
    let (mut accepted_failing, mut table) = (Vec::new(), std::collections::BTreeMap::<(&str, String), usize>::new());
    let mut n = 0;
    for e in entries() {
        for a in corners(e) {
            n += 1;
            let c = compose(&found(e), &a, None).unwrap();
            match spawn_decision(&c.effect) {
                Err((code, _)) => *table.entry((e.name, code)).or_default() += 1,
                Ok(()) => {
                    for s in 1..=CORNER_SEEDS {
                        if let Err(why) = at_seed(&c.effect, s) {
                            accepted_failing.push(format!("{} {} seed {s}: {why}", e.name, a.given_json()));
                        }
                    }
                }
            }
        }
    }
    let mut md = String::from("| entry | refused as | corners |\n|---|---|---|\n");
    for ((name, code), k) in &table {
        md.push_str(&format!("| {name} | {code} | {k} |\n"));
    }
    md.push_str(&format!("\n{} of {n} corners refused at spawn; {} accepted corners fail at another seed\n", table.values().sum::<usize>(), accepted_failing.len()));
    let _ = std::fs::write(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/effectus-corners.txt"), &md);
    assert!(accepted_failing.is_empty(), "{} corners accepted at spawn fail the measured check:\n{}\n\n{md}", accepted_failing.len(), accepted_failing.join("\n"));
}

/// Black is black and white is white (the lead, 2026-11-28), on every emitter that takes a role,
/// for every entry and alias: with one role given black or white (and each harsh colour), every
/// emitter key that at the defaults is that role's colour exactly (the role drawn whole, as at a
/// stop's θ of one) is the given colour bit for bit; and with every role given black, every key
/// of every emitter is black but those a library constant takes part in (the white-hot first
/// stop of a spark, its last stop), and the light is black. An offset added at compose time (the
/// library's lift moved onto a caller's colours) fails the second: it drew the fire's tail lifted.
#[test]
fn a_callers_colour_is_drawn_bit_for_bit_black_and_white_included() {
    let keys = |c: &crate::Composite| -> Vec<(String, Vec<String>)> { c.effect.emitters.iter().map(|m| (m.name.clone(), m.color.keys.iter().map(|k| crate::args::hex_of(k.1)).collect())).collect() };
    let mut bad = Vec::new();
    for w in words() {
        let f = find(w).unwrap();
        let d = Args::defaults(&f);
        let dk = keys(&compose(&f, &d, None).unwrap());
        for r in f.entry.roles {
            for x in ["#000000", "#ffffff"].iter().chain(HARSH.iter()) {
                let mut a = d.clone();
                a.set(&f, r.name, &Json::from(*x)).unwrap();
                let gk = keys(&compose(&f, &a, None).unwrap());
                for ((name, dkeys), (_, gkeys)) in dk.iter().zip(&gk) {
                    for (i, k) in dkeys.iter().enumerate() {
                        if k.eq_ignore_ascii_case(r.default) && gkeys.get(i).is_none_or(|g| !g.eq_ignore_ascii_case(x)) {
                            bad.push(format!("{w} {} {x}: {name}'s key {i} is {:?}", r.name, gkeys.get(i)));
                        }
                    }
                }
            }
        }
        let mut black = d.clone();
        for r in f.entry.roles {
            black.set(&f, r.name, &Json::from("#000000")).unwrap();
        }
        let c = compose(&f, &black, None).unwrap();
        for (name, ks) in keys(&c) {
            for (i, k) in ks.iter().enumerate() {
                if k != "#000000" && !CONSTANT_STOPS.contains(&(f.entry.name, name.as_str())) {
                    bad.push(format!("{w} all black: {name}'s key {i} is {k}"));
                }
            }
        }
        if let Some(l) = &c.effect.light {
            if l.color != [0.0; 3] {
                bad.push(format!("{w} all black: the light is {:?}", l.color));
            }
        }
    }
    assert!(bad.is_empty(), "{} keys not as given:\n{}", bad.len(), bad.join("\n"));
}

/// `(entry, emitter)`: an emitter whose colour has a stop of the library's own that is no role
/// (a spark's white-hot start and its last stop), or is a constant colour (an impact's grey
/// chips and dust, a blood hit's white flash), so a caller's black does not reach all of it.
const CONSTANT_STOPS: &[(&str, &str)] = &[("explosion", "sparks"), ("sparks", "sparks"), ("welding", "spatter"), ("impact", "chips"), ("impact", "dust"), ("blood_hit", "flash")];

/// The fire's puffing law (research note R8-C3): f = 1.5/√D, so 1.5 a second at a metre across
/// and half that at four times the diameter; the light breathes at it for a large fire (the
/// bonfire, 3.2 m across: 0.84 a second) and at 2.6 where a small one would puff faster; and a
/// large fire's sheets are born as often as it puffs, each living as much longer, so that as many
/// are alive at every radius where they are all sheets.
#[test]
fn a_large_fire_puffs_by_its_diameter() {
    use crate::entries::fire::puffing_hz;
    assert!((puffing_hz(0.5) - 1.5).abs() < 1e-12 && (puffing_hz(2.0) / puffing_hz(0.5) - 0.5).abs() < 1e-12);
    let light = |w: &str, sets: &[(&str, f64)]| {
        let f = find(w).unwrap();
        let mut a = Args::defaults(&f);
        for (k, v) in sets {
            a.set(&f, k, &Json::from(*v)).unwrap();
        }
        let c = compose(&f, &a, None).unwrap();
        let sheets = c.effect.emitters.iter().find(|m| m.name == "sheets").map(|m| (m.rate, m.lifetime[1]));
        (c.effect.light.unwrap().flicker_hz, sheets)
    };
    assert!((light("bonfire", &[]).0 - specula_core::dmath::round_f64(puffing_hz(1.6) * 1000.0) as f32 / 1000.0).abs() < 1e-6);
    assert_eq!(light("fire", &[]).0, 2.6);
    assert_eq!(light("torch", &[]).0, 2.6);
    // All sheets from radius 1 m: rate x life is the stream's (14 (s/10)^0.5 a second x 0.8 tm)
    // at every radius, the rate falling as the puffing frequency.
    for r in [1.0f64, 1.6, 2.5, 4.0] {
        let (_, sheets) = light("fire", &[("radius", r), ("smoke", 0.0)]);
        let (rate, life) = sheets.unwrap();
        let s = r / 0.16;
        let h = specula_core::dmath::exp_f64(0.8 * specula_core::dmath::ln_f64(s));
        let stream = 14.0 * (s / 10.0).sqrt() * 0.8 * h.sqrt();
        let want_rate = 14.0 * (s / 10.0).sqrt() * puffing_hz(r) / puffing_hz(0.4);
        assert!((f64::from(rate) - want_rate).abs() < 2e-3, "radius {r}: rate {rate} against {want_rate}");
        if f64::from(life) < 9.99 {
            assert!((f64::from(rate * life) / stream - 1.0).abs() < 2e-3, "radius {r}: {rate} x {life} alive against {stream}");
        }
    }
}

/// Every word an agent can name: the entries and their aliases.
fn words() -> Vec<&'static str> {
    entries().iter().map(|e| e.name).chain(aliases().iter().map(|a| a.name)).collect()
}

/// Colours a caller may give that are hardest on the flash rule: white, saturated and dark reds,
/// black, pure green and blue.
const HARSH: [&str; 7] = ["#ffffff", "#ff0000", "#000000", "#ff2000", "#800000", "#00ff00", "#0000ff"];

/// One argument set drawn inside a word's box: each number at its minimum, its maximum or between
/// (a quarter each end), every flag drawn, and three colours in ten from [`HARSH`]; an alias keeps
/// the numbers it sets. A number outside the range a drawn choice narrows it to moves to the
/// nearer end of that range (L1); all are set together, so the narrowing is judged once.
fn drawn(f: &Found, rng: &mut Rng) -> Args {
    let mut a = Args::defaults(f);
    let mut pairs: Vec<(String, Json)> = Vec::new();
    for arg in args_of(f.entry) {
        if f.alias.is_some_and(|al| al.sets.iter().any(|(k, _)| *k == arg.name)) {
            continue;
        }
        let v = match arg.unit {
            Unit::Bool => Json::from(rng.chance(0.5)),
            Unit::Colour => {
                if rng.chance(0.7) {
                    continue;
                }
                Json::from(HARSH[(rng.f32() * 6.999) as usize])
            }
            _ => {
                if arg.default == Default::None && rng.chance(0.5) {
                    continue;
                }
                let u = match (rng.f32() * 4.0) as u32 {
                    0 => 0.0,
                    1 => 1.0,
                    _ => f64::from(rng.f32()),
                };
                let x = arg.min + (arg.max - arg.min) * u;
                Json::from(if arg.integer { specula_core::dmath::round_f64(x) } else { x })
            }
        };
        pairs.push((arg.name.to_owned(), v));
    }
    // The drawn set as it would stand, to read the drawn choices and numbers from.
    let mut as_drawn = a.clone();
    for (k, v) in &pairs {
        as_drawn.values.iter_mut().filter(|s| s.0.name == k).for_each(|s| s.1 = match v.as_bool() {
            Some(b) => crate::args::Value::Bool(b),
            None => v.as_f64().map_or(s.1, crate::args::Value::Num),
        });
    }
    for arg in args_of(f.entry).into_iter().filter(|x| x.unit == Unit::Bool) {
        let on = as_drawn.flag(arg.name);
        for (k, v) in narrowed_ends(f.entry, &as_drawn, arg.name, on) {
            match pairs.iter_mut().find(|p| p.0 == k) {
                Some(p) => p.1 = v,
                None => pairs.push((k, v)),
            }
        }
    }
    a.set_all(f, &pairs).unwrap();
    a
}

/// `n` drawn sets a word, seeded: no entry is repaired against flashing, and each composition
/// keeps the rule or, where a given colour is the cause (the flash goes with it put back to the
/// library's own), says so and is refused by the check: a flash no given colour causes, and a note
/// that blames a colour whose reset does not cure it, both fail ([`holds_blame`]).
fn no_repair_over(n: usize, seed: u64) {
    for w in words() {
        let f = find(w).unwrap();
        let mut rng = Rng::named(seed, w);
        for _ in 0..n {
            let a = drawn(&f, &mut rng);
            let c = compose(&f, &a, None).unwrap_or_else(|err| panic!("{w} {}: {err}", a.given_json()));
            assert!(!repaired(&c), "{w} {}: repaired against flashing: {:?}", a.given_json(), c.notes);
            holds_blame(&f, &a, &c, "drawn");
        }
    }
}

/// No entry needs the composer's repair against flashing: 150 drawn sets a word, harsh colours
/// among them (the defaults and every corner are held by `holds` above).
#[test]
fn no_entry_is_repaired_against_flashing_over_drawn_arguments() {
    no_repair_over(150, 0x5EED_F1A6);
}

/// The same over 2,000 drawn sets a word (minutes in a debug build).
#[test]
#[ignore = "2,000 sets a word: run by hand after an entry's numbers change"]
fn no_entry_is_repaired_against_flashing_over_many_drawn_arguments() {
    no_repair_over(2000, 0x5EED_F1A5);
}

/// The roles a composition's note blames for its flash (`given: flame #ff0000, ember #0000ff`), if
/// it says a given colour flashes ([`crate::RED_GIVEN`] or [`crate::FLASH_GIVEN`]).
fn blamed(c: &crate::Composite) -> Option<Vec<String>> {
    let n = c.notes.iter().find(|n| n.starts_with(crate::RED_GIVEN) || n.starts_with(crate::FLASH_GIVEN))?;
    let list = n.split("(given: ").nth(1)?.split(';').next()?;
    Some(list.split(", ").map(|x| x.split(' ').next().unwrap_or("").to_owned()).collect())
}

/// Holds what a flash a composition has is said to be: none over 3 a second unless a given colour
/// is blamed, and a blamed colour truly the cause (with it put back to the library's own the same
/// numbers flash 3 a second or less); `a`'s colours are the call's (no palette).
fn holds_blame(f: &Found, a: &Args, c: &crate::Composite, what: &str) {
    let hz = Cost::of(c).flash_hz;
    match blamed(c) {
        None => assert!(hz <= 3.0, "{} {what} {}: flashes {hz} a second and blames no given colour: the library's own fault", f.name(), a.given_json()),
        Some(roles) => {
            assert!(hz > 3.0, "{} {what} {}: blames {roles:?} but flashes {hz} a second", f.name(), a.given_json());
            let mut back = a.clone();
            for r in &roles {
                let role = f.entry.roles.iter().find(|x| x.name == r).unwrap_or_else(|| panic!("{} blames {r}, no role of it", f.name()));
                back.set(f, r, &Json::from(role.default)).unwrap();
            }
            let b = compose(f, &back, None).unwrap();
            let cured = Cost::of(&b).flash_hz;
            assert!(cured <= 3.0 && blamed(&b).is_none(), "{} {what} {}: blames {roles:?}, but with them back to the library's own it still flashes {cured} a second", f.name(), a.given_json());
        }
    }
}

/// A composition's colour keys before any hold (what the entry made from the colours it was
/// given) and its light's colour.
fn unheld(f: &Found, a: &Args, palette: Option<&Palette>) -> specula_scintilla::Effect {
    let parts = crate::table::gore_parts(f.entry.name);
    let colours = crate::compose::Colours::of(f, a, palette, parts);
    crate::compose::parse_unrepaired(&crate::compose::build(f, a, parts, &colours).json).unwrap()
}

/// The colour rule, stop by stop, of one composition `a` against the same numbers at the
/// library's own colours `d`: every emitter is the default composition's but for its colours (no
/// other field moves); a colour key no given colour reached (the same before any hold at both) is
/// the default composition's key exactly, held as it is there; a key a given colour reached is
/// drawn as the entry made it from what was given, bit for bit; the light's colour likewise.
/// Returns how many emitters a given colour reached.
fn holds_stops(f: &Found, d: &Args, a: &Args, palette: Option<&Palette>, own_palette: Option<&Palette>, what: &str) -> usize {
    let at = || format!("{} {what} {}", f.name(), a.given_json());
    let (dc, gc) = (compose(f, d, own_palette).unwrap(), compose(f, a, palette).unwrap());
    assert!(!repaired(&gc), "{}: repaired: {:?}", at(), gc.notes);
    let (du, gu) = (unheld(f, d, own_palette), unheld(f, a, palette));
    assert_eq!(dc.effect.emitters.len(), gc.effect.emitters.len(), "{}: the emitters", at());
    let strip = |e: &specula_scintilla::Effect, k: usize| {
        let mut j = e.to_json();
        let m = &mut crate::edit::emitters(&mut j)[k];
        crate::edit::remove(m, "color");
        m.clone()
    };
    let mut reached = 0;
    for (k, (dm, gm)) in dc.effect.emitters.iter().zip(&gc.effect.emitters).enumerate() {
        assert_eq!(strip(&dc.effect, k), strip(&gc.effect, k), "{}: emitter {} moved in more than its colours", at(), dm.name);
        let (dk, gk) = (&du.emitters[k].color.keys, &gu.emitters[k].color.keys);
        assert_eq!(dk.len(), gk.len(), "{}: {}'s keys", at(), dm.name);
        let held_at = |keys: &[(f32, [f32; 3])], u: f32| keys.iter().find(|x| (x.0 - u).abs() < 6e-4).map(|x| x.1);
        let mut any = false;
        for (i, (dkey, gkey)) in dk.iter().zip(gk).enumerate() {
            let drawn = held_at(&gm.color.keys, gkey.0).unwrap_or_else(|| panic!("{}: {} lost its key {i}", at(), dm.name));
            if dkey.1 == gkey.1 {
                assert_eq!(Some(drawn), held_at(&dm.color.keys, dkey.0), "{}: {}'s key {i}, which no given colour reached, is not the library's", at(), dm.name);
            } else {
                any = true;
                assert_eq!(drawn, gkey.1, "{}: {}'s key {i}, a given colour's, is not drawn as given", at(), dm.name);
            }
        }
        // A key the hold put between two keys is the default composition's.
        for key in gm.color.keys.iter().filter(|x| !gk.iter().any(|g| (g.0 - x.0).abs() < 6e-4)) {
            assert!(dm.color.keys.contains(key), "{}: {} has a key {key:?} the library's composition has not", at(), dm.name);
        }
        reached += usize::from(any);
    }
    match (&dc.effect.light, &gc.effect.light, &du.light, &gu.light) {
        (Some(dl), Some(gl), Some(dul), Some(gul)) => {
            let want = if dul.color == gul.color { dl.color } else { gul.color };
            assert_eq!(gl.color, want, "{}: the light's colour", at());
            assert_eq!((dl.intensity, dl.range), (gl.intensity, gl.range), "{}: the light", at());
        }
        (None, None, _, _) => {}
        _ => panic!("{}: a light came or went", at()),
    }
    reached
}

/// A colour one step of a byte off `hex` (its blue, down where it can).
fn one_bit_off(hex: &str) -> String {
    let b = u8::from_str_radix(&hex[5..7], 16).unwrap();
    format!("{}{:02x}", &hex[..5], if b > 0 { b - 1 } else { 1 })
}

/// Giving one colour changes nothing it does not reach: for every entry and every colour role,
/// that role alone given each of the harsh colours, an arbitrary one, its own colour (drawn as
/// the default is) and one a step off it, at the entry's defaults: every other stop of every
/// emitter, every other field and the light are the default composition's, and what it reaches
/// is drawn as given ([`holds_stops`]); a flash is said only when that colour is its cause.
#[test]
fn a_given_colour_changes_nothing_it_does_not_reach() {
    for e in entries() {
        let f = found(e);
        let d = Args::defaults(&f);
        let on = with_gore(crate::Gore::On);
        for r in e.roles {
            for x in HARSH.iter().map(|h| (*h).to_owned()).chain(["#3a7f22".to_owned(), r.default.to_owned(), one_bit_off(r.default)]) {
                let mut a = d.clone();
                a.set(&f, r.name, &Json::from(x.as_str())).unwrap();
                let n = holds_stops(&f, &d, &a, Some(&on), Some(&on), &format!("{} {x}", r.name));
                holds_blame(&f, &a, &compose(&f, &a, None).unwrap(), "one colour");
                if x == r.default {
                    assert_eq!(compose(&f, &a, Some(&on)).unwrap().effect, compose(&f, &d, Some(&on)).unwrap().effect, "{} {}: its own colour given is the default", e.name, r.name);
                    assert_eq!(n, 0);
                }
            }
        }
    }
}

/// The largest step, in bytes, between two compositions' colour keys (the same emitters and keys).
fn colour_jump(a: &crate::Composite, b: &crate::Composite) -> f32 {
    let mut most = 0.0f32;
    for (x, y) in a.effect.emitters.iter().zip(&b.effect.emitters) {
        assert_eq!(x.color.keys.len(), y.color.keys.len(), "{}'s keys", x.name);
        for (p, q) in x.color.keys.iter().zip(&y.color.keys) {
            for c in 0..3 {
                most = most.max((p.1[c] - q.1[c]).abs() * 255.0);
            }
        }
    }
    most
}

/// A colour a step off its default draws a step off the default (the lead, 2026-11-28: "a library
/// colour is stored as it is drawn"): for every entry and every alias (the fire's torch, campfire,
/// bonfire and brazier among them) and every colour role, at the defaults and at a large and a
/// small set of numbers, the default, the default given explicitly and a colour one step of a byte
/// off it are neighbours: no key of any emitter moves by more than one step (the cooling laws'
/// lift of the library's own keys once moved them by up to 36), the default given is the default
/// exactly, the flash rate is the default's and nothing is blamed (review 2 of the look lane: a
/// brazier's core one bit off flashed 14 a second, an explosion's flame 3).
#[test]
fn a_colour_a_step_off_its_default_draws_a_step_off() {
    let mut bad = Vec::new();
    for w in entries().iter().map(|e| e.name).chain(aliases().iter().map(|a| a.name)) {
        let f = find(w).unwrap();
        let mut sets = vec![Args::defaults(&f)];
        for hi in [true, false] {
            let mut a = Args::defaults(&f);
            for arg in args_of(f.entry).into_iter().filter(|x| matches!(x.name, "radius" | "size" | "intensity" | "height" | "amount" | "rate")) {
                a.set(&f, arg.name, &Json::from(if hi { arg.max } else { arg.min })).unwrap();
            }
            sets.push(a);
        }
        for d in &sets {
            let dc = compose(&f, d, None).unwrap();
            let hz = Cost::of(&dc).flash_hz;
            for r in f.entry.roles {
                let mut given = d.clone();
                given.set(&f, r.name, &Json::from(r.default)).unwrap();
                if compose(&f, &given, None).unwrap().effect != dc.effect {
                    bad.push(format!("{w} {} at {}: its own colour given is not the default", r.name, d.given_json()));
                }
                let mut a = d.clone();
                a.set(&f, r.name, &Json::from(one_bit_off(r.default).as_str())).unwrap();
                let c = compose(&f, &a, None).unwrap();
                let jump = colour_jump(&dc, &c);
                let h = Cost::of(&c).flash_hz;
                let steps = crate::table::DERIVED_BY_A_GAIN.iter().find(|x| (x.0, x.1) == (f.entry.name, r.name)).map_or(1.0, |x| specula_core::dmath::ceil(x.3));
                if jump > steps + 1e-3 || (h - hz).abs() > 1e-3 || blamed(&c).is_some() {
                    bad.push(format!("{w} {} at {}: jump {jump:.0}, {h} Hz against {hz}", r.name, d.given_json()));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{} steps off draw more than a step off:\n{}", bad.len(), bad.join("\n"));
}

/// The review's own cases (review 2 of the look lane), each against the same numbers at the
/// library's colours: a fire with a blue flame flashed 10 a second red and blamed the caller's
/// red; a brazier whose core is one step off flashed 14 a second.
#[test]
fn the_reviews_colour_cases_draw_as_the_library_does() {
    let set = |w: &str, nums: &[(&str, f64)], colours: &[(&str, &str)]| {
        let f = find(w).unwrap();
        let mut d = Args::defaults(&f);
        for (k, v) in nums {
            d.set(&f, k, &Json::from(*v)).unwrap();
        }
        let mut a = d.clone();
        for (k, v) in colours {
            a.set(&f, k, &Json::from(*v)).unwrap();
        }
        (f, d, a)
    };
    // Fire, flame #0000ff: every library stop as at the defaults, and it flashes as they do.
    let (f, d, a) = set("fire", &[("radius", 0.03), ("size", 4.65), ("intensity", 0.53), ("flicker", 0.6), ("smoke", 0.87), ("embers", 0.5)], &[("flame", "#0000ff")]);
    assert!(holds_stops(&f, &d, &a, None, None, "flame #0000ff") >= 2);
    let (dc, c) = (compose(&f, &d, None).unwrap(), compose(&f, &a, None).unwrap());
    let (hd, hg) = (Cost::of(&dc).flash_hz, Cost::of(&c).flash_hz);
    assert!(hg <= hd + 1e-3 && hg <= 3.0 && blamed(&c).is_none(), "fire flame #0000ff: {hg} a second against {hd} at the library's colours: {:?}", c.notes);
    // Brazier, core #ffe6b1 (its own is #ffe6b0): flashes as the default does.
    let (f, d, a) = set("brazier", &[("radius", 0.03), ("height", 2.49), ("size", 9.44), ("intensity", 2.85)], &[("core", "#ffe6b1")]);
    holds_stops(&f, &d, &a, None, None, "core #ffe6b1");
    let (dc, c) = (compose(&f, &d, None).unwrap(), compose(&f, &a, None).unwrap());
    let (hd, hg) = (Cost::of(&dc).flash_hz, Cost::of(&c).flash_hz);
    assert!((hg - hd).abs() <= 1e-3 && hg <= 3.0 && blamed(&c).is_none(), "brazier core one step off: {hg} a second against {hd}");
    // A library colour is stored as it is drawn: no key moves by more than the one step given.
    assert!(colour_jump(&dc, &c) <= 1.0 + 1e-3, "brazier core one step off: a key jumps {}", colour_jump(&dc, &c));
}

/// A colour the caller gives is drawn as given, never moved, on **every emitter it reaches** (not
/// on the light alone): a pure red flame on a bonfire is drawn, in each of the emitters its
/// stops reach, exactly as the bonfire made it from that red (unheld); if it flashes, the note
/// blames the flame and putting the flame back cures it. At its own colours the bonfire says
/// nothing; every role given as its default is the default composition, byte for byte.
#[test]
fn a_colour_given_is_drawn_as_given() {
    let f = find("bonfire").unwrap();
    let d = Args::defaults(&f);
    let own = compose(&f, &d, None).unwrap();
    assert!(own.notes.iter().all(|n| !n.contains("flash") && !n.contains("red")), "the default bonfire says nothing of flashing: {:?}", own.notes);
    let mut a = d.clone();
    a.set(&f, "flame", &Json::from("#ff0000")).unwrap();
    let reached = holds_stops(&f, &d, &a, None, None, "flame #ff0000");
    assert!(reached >= 3, "the flame reaches the bed, the tongues, the licks and the embers: {reached} emitters");
    let c = compose(&f, &a, None).unwrap();
    // Some key of a large emitter is a saturated red the hold would have moved: drawn, not moved.
    let u = unheld(&f, &a, None);
    let red_kept = c.effect.emitters.iter().zip(&u.emitters).any(|(m, n)| m.color.keys.iter().zip(&n.color.keys).any(|(x, y)| x == y && crate::heat::saturated_red(x.1, m.emissive.max(1.0))));
    assert!(red_kept, "a saturated red the caller gave is drawn");
    holds_blame(&f, &a, &c, "flame #ff0000");
    let mut all = Args::defaults(&f);
    for r in f.entry.roles {
        all.set(&f, r.name, &Json::from(r.default)).unwrap();
    }
    assert_eq!(compose(&f, &all, None).unwrap().effect, own.effect);
}

/// An explosion is one flash: at most one a second by the crate's measure, at every radius
/// (geometric steps from 0.2 to 30 m) and size, and never repaired; and so with colours given:
/// each role a step off its own, one at a time and all at once through a project's palette, at
/// radii from 0.2 to 30 m and sizes 0.1 to 10.
#[test]
fn an_explosion_flashes_at_most_once_at_every_radius_and_size() {
    let f = find("explosion").unwrap();
    let once = |a: &Args, palette: Option<&Palette>, what: &str| {
        let c = compose(&f, a, palette).unwrap();
        assert!(!repaired(&c), "{what} {}: {:?}", a.given_json(), c.notes);
        let hz = Cost::of(&c).flash_hz;
        assert!(hz <= 1.0 + 1e-3, "{what} {}: {hz} flashes a second", a.given_json());
    };
    for k in 0..=24 {
        let radius = 0.2 * specula_core::dmath::exp_f64(f64::from(k) / 24.0 * specula_core::dmath::ln_f64(150.0));
        for size in [0.1, 1.0, 10.0] {
            let mut a = Args::defaults(&f);
            a.set(&f, "radius", &Json::from(radius.min(30.0))).unwrap();
            a.set(&f, "size", &Json::from(size)).unwrap();
            once(&a, None, "the library's colours");
            if k % 6 != 0 {
                continue;
            }
            for r in f.entry.roles {
                let mut b = a.clone();
                b.set(&f, r.name, &Json::from(one_bit_off(r.default).as_str())).unwrap();
                once(&b, None, &format!("{} a step off", r.name));
            }
            let palette = Palette { colours: f.entry.roles.iter().map(|r| (format!("{}_{}", f.entry.family, r.name), crate::args::hex(&one_bit_off(r.default)).unwrap())).collect(), ..Palette::default() };
            once(&a, Some(&palette), "every role a step off by the palette");
        }
    }
}

/// The explosion at `radius` and `size` through the measured flash check at eight seeds (each
/// emitter's stream keyed anew by a suffix to its name): the seeds it fails at, with the error.
fn explosion_measured(radius: f64, size: f64) -> Vec<String> {
    let f = find("explosion").unwrap();
    let mut a = Args::defaults(&f);
    a.set(&f, "radius", &Json::from(radius)).unwrap();
    a.set(&f, "size", &Json::from(size)).unwrap();
    let c = compose(&f, &a, None).unwrap();
    (0..8u32)
        .filter_map(|s| {
            let mut e = c.effect.clone();
            if s > 0 {
                e.emitters.iter_mut().for_each(|m| m.name = format!("{}~{s}", m.name));
            }
            e.check_measured().err().map(|err| format!("radius {radius} size {size} seed {s}: {err}"))
        })
        .collect()
}

/// An explosion is one flash under the measured check too, at every one of eight seeds, from a
/// small radius to its natural one (0.5 m and the default 2 m; its alias the grenade, 1.2 m, by
/// the defaults test): one rise of light and one fall, its dark parts coming in under the fading
/// fire and thinning slowly, its fill at the check's 3 m view under the frame's cap.
#[test]
fn an_explosion_passes_the_measured_check_up_to_its_natural_radius() {
    let failing: Vec<String> = [0.5, 2.0].iter().flat_map(|&r| explosion_measured(r, 1.0)).collect();
    assert!(failing.is_empty(), "{failing:#?}");
}

/// The explosion at radius 0.5, 2 (the default), 3 and 10 m at sizes 1 and 10: at each, it
/// **passes the measured check or is refused at spawn with the number that failed** (as every
/// corner, [`every_entry_passes_the_measured_check_or_is_refused_at_every_corner`]): a size
/// refused at spawn ([`spawn_decision`]) is not a failure; one accepted is measured again at seven
/// more seeds (each emitter's stream keyed anew), and any of them failing is. Where the check's
/// eye, 3 m from the centre, stands inside the blast's reach, a spawn is refused (the governor's
/// case: docs/design/VFX.md, "Photosensitivity").
#[test]
#[ignore = "minutes: eight sizes of the explosion through the measured check"]
fn an_explosion_passes_the_measured_check_or_is_refused_at_radii_and_sizes() {
    let f = find("explosion").unwrap();
    let mut failing = Vec::new();
    for (r, s) in [0.5, 2.0, 3.0, 10.0].iter().flat_map(|&r| [1.0, 10.0].map(|s| (r, s))) {
        let mut a = Args::defaults(&f);
        a.set(&f, "radius", &Json::from(r)).unwrap();
        a.set(&f, "size", &Json::from(s)).unwrap();
        let c = compose(&f, &a, None).unwrap();
        if spawn_decision(&c.effect).is_ok() {
            failing.extend((1..8).filter_map(|k| at_seed(&c.effect, k).err().map(|why| format!("radius {r} size {s}: accepted at spawn, fails at seed {k}: {why}"))));
        }
    }
    assert!(failing.is_empty(), "{failing:#?}");
}

/// **The thinning that does not flicker, on the case that showed the flicker:** the explosion as it
/// was before its fill was thinned (`tests/old_explosion.rs`, from 81a9d9e4: ten screens of fill
/// at the check's 3 m view). The check thinned it by each particle's hash against that frame's
/// fill, so its large dark puffs dropped out and came back from frame to frame. Now, over its first
/// three seconds at 60 frames a second at the check's view (as the engine's frame thins it:
/// `pictura::plans`), no particle is drawn in one frame, absent in the next and drawn in the one
/// after, except where the cut of what was evaluated acts (`rarus::fill_cut`, per frame: counted,
/// and the frames it acts in are excused). Measured (2026-11-28, whole runs, eight seeds): it still
/// fails the check, 8 flashes over 11% to 30% of the view (it was 23% to 38%): what is left is the
/// ninth builder's other causes (the skirt, debris and sparks through the eye; the char's puffs
/// fading out as the smoke fades in), which it measured at 27% with the cap taken away.
#[test]
fn the_old_explosion_is_thinned_without_blinking() {
    use specula_scintilla::{pictura, rarus};
    let old = Found { entry: &old_explosion::ENTRIES[0], alias: None };
    let c = compose(&old, &Args::defaults(&old), None).unwrap();
    let inst = Instance::new(&c.effect, Params::default(), eval::seed_of(1, 0.0, 0), 0.0, Placement::at([0.0; 3]));
    let (mut thin, mut ps, mut cut) = (pictura::Thin::default(), Vec::new(), Vec::new());
    let sight = rarus::Sight::check();
    let mut frames: Vec<(bool, std::collections::BTreeSet<(u16, u32)>)> = Vec::new();
    for i in 0..180 {
        let t = f64::from(i) / 60.0;
        pictura::plans(&inst, t, &mut thin);
        ps.clear();
        let mut st = EvalStats::default();
        eval::evaluate(&inst, t, &thin.plans, pictura::MAX_PARTICLES * 2, u64::MAX, &mut ps, &mut st);
        cut.clear();
        cut.extend(ps.iter().map(|q| (q.rank, rarus::quad_px(q, thin.ppm, thin.long, &sight))));
        let k = rarus::fill_cut(&mut cut, pictura::MAX_FILL * sight.screen());
        frames.push((k.is_finite(), ps.iter().filter(|q| q.rank < k && q.color[3] > 0.0).map(|q| (q.material, q.id)).collect()));
    }
    let mut blinks = Vec::new();
    for n in 0..frames.len() - 2 {
        if frames[n].0 || frames[n + 1].0 || frames[n + 2].0 {
            continue;
        }
        blinks.extend(frames[n].1.iter().filter(|p| !frames[n + 1].1.contains(p) && frames[n + 2].1.contains(p)).map(|p| (n, *p)));
    }
    assert!(blinks.is_empty(), "{} blink, the first {:?}", blinks.len(), &blinks[..blinks.len().min(5)]);
}

/// What one composition measures for the continuity and order checks.
#[derive(Clone, Copy, Debug)]
struct Measure {
    peak: f64,
    fill: f64,
    light: f64,
    range: f64,
    decal: f64,
    reach: f64,
}

fn measure(f: &Found, a: &Args) -> Measure {
    let c = compose(f, a, Some(&with_gore(crate::Gore::On))).unwrap_or_else(|err| panic!("{} {}: {err}", f.name(), a.given_json()));
    let cost = Cost::of(&c);
    let (light, range) = c.effect.light.as_ref().map_or((0.0, 0.0), |l| (f64::from(l.intensity), f64::from(l.range)));
    Measure {
        peak: f64::from(cost.particles),
        fill: f64::from(cost.fill),
        light,
        range,
        decal: c.decal.as_ref().map_or(0.0, |d| f64::from(d.size[0]) * f64::from(d.size[2])),
        reach: f64::from(cost.reach_m),
    }
}

/// `n + 1` values from `lo` to `hi`: geometric where the range spans more than ten times.
fn steps(lo: f64, hi: f64, n: usize) -> Vec<f64> {
    let geometric = lo > 0.0 && hi / lo > 10.0;
    (0..=n)
        .map(|i| {
            let t = i as f64 / n as f64;
            if geometric {
                lo * specula_core::dmath::exp_f64(t * specula_core::dmath::ln_f64(hi / lo))
            } else {
                lo + (hi - lo) * t
            }
            .clamp(lo, hi)
        })
        .collect()
}

/// The measures along one argument of a word, the others at their defaults.
fn strip(w: &str, arg: &str, n: usize) -> Vec<(f64, Measure)> {
    let f = find(w).unwrap();
    let x = args_of(f.entry).into_iter().find(|a| a.name == arg).unwrap_or_else(|| panic!("{w}: no argument {arg}"));
    steps(x.min, x.max, n)
        .into_iter()
        .map(|v| {
            let v = if x.integer { specula_core::dmath::round_f64(v) } else { v };
            let mut a = Args::defaults(&f);
            a.set(&f, arg, &Json::from(v)).unwrap();
            (v, measure(&f, &a))
        })
        .collect()
}

/// The steps of a strip of values that are seams: in log scale (a floor of a thousandth of the
/// strip's largest value), a step unlike **both** its neighbours by more than [`SEAM`] (a factor
/// of about 1.35) is a seam in a formula, whichever way the strip grows; a step from or to almost
/// nothing (under the floor) is a part appearing, not a seam, and a strip's own curve (a power
/// law, a cap reached) changes its steps slowly or once, never one step against both sides.
fn seams_of(s: &[f64]) -> Vec<usize> {
    let top = s.iter().copied().fold(0.0, f64::max);
    if top <= 0.0 {
        return Vec::new();
    }
    let floor = top / 1000.0;
    let l: Vec<f64> = s.iter().map(|v| specula_core::dmath::ln_f64(v + floor)).collect();
    let r: Vec<f64> = l.windows(2).map(|w| w[1] - w[0]).collect();
    (0..r.len())
        .filter(|&i| {
            if s[i].min(s[i + 1]) < floor {
                return false;
            }
            let unlike = |j: Option<usize>| j.and_then(|j| r.get(j)).is_none_or(|x| (r[i] - x).abs() > SEAM);
            (i > 0 || i + 1 < r.len()) && unlike(i.checked_sub(1)) && unlike(Some(i + 1))
        })
        .collect()
}

/// How far, in log scale, a step may differ from both its neighbours (a factor of e^0.3, 1.35).
const SEAM: f64 = 0.3;

/// One measure of a strip: its name and how it is read.
type Field = (&'static str, fn(&Measure) -> f64);

/// The measures of one strip, by name.
fn fields() -> [Field; 5] {
    [("peak", |m| m.peak), ("fill", |m| m.fill), ("light", |m| m.light), ("range", |m| m.range), ("decal", |m| m.decal)]
}

/// Every number of every entry changes what it draws smoothly: along 48 steps of each (geometric
/// where its range spans more than ten times), no step of the peak, the fill, the light's
/// intensity and reach or the decal's area is a seam ([`seams_of`]: a step several times unlike
/// both its neighbours).
#[test]
fn every_number_changes_what_is_drawn_smoothly() {
    let mut seams = Vec::new();
    for e in entries() {
        for arg in args_of(e).into_iter().filter(|a| !matches!(a.unit, Unit::Bool | Unit::Colour) && !matches!(a.name, "seed" | "volume" | "duration")) {
            let s = strip(e.name, arg.name, 48);
            for (name, get) in fields() {
                let v: Vec<f64> = s.iter().map(|(_, m)| get(m)).collect();
                for i in seams_of(&v) {
                    seams.push(format!("{} {}: {name} goes from {} to {} between {} and {}", e.name, arg.name, v[i], v[i + 1], s[i].0, s[i + 1].0));
                }
            }
        }
    }
    assert!(seams.is_empty(), "{} seams:\n{}", seams.len(), seams.join("\n"));
}

/// The seam test fails on the seams it guards (review 2 of the look lane, major 3): on the eight
/// strips the review seeded, every value after the 24th step taken down by 38% (x0.62) or 75%
/// (x0.25) is found, and so is review 1's seam (the fire's peak from 139 to 80 at radius 0.64).
#[test]
fn the_seam_test_finds_a_step_seeded_into_a_real_strip() {
    let strips: [(&str, &str, &str); 8] = [("fire", "radius", "peak"), ("fire", "radius", "fill"), ("fire", "radius", "light"), ("fire", "height", "peak"), ("explosion", "radius", "peak"), ("explosion", "radius", "light"), ("smoke", "rate", "peak"), ("fire", "smoke", "peak")];
    for (w, arg, what) in strips {
        let get = fields().into_iter().find(|f| f.0 == what).unwrap().1;
        let s: Vec<f64> = strip(w, arg, 48).iter().map(|(_, m)| get(m)).collect();
        assert!(seams_of(&s).is_empty(), "{w} {arg} {what} has a seam as it is");
        for k in [0.62, 0.25] {
            let seeded: Vec<f64> = s.iter().enumerate().map(|(i, v)| if i > 24 { v * k } else { *v }).collect();
            assert!(!seams_of(&seeded).is_empty(), "{w} {arg} {what}: a step of x{k} after the 24th is not found");
        }
    }
    let s = strip("fire", "radius", 48);
    let v: Vec<f64> = s.iter().map(|(r, m)| if *r >= 0.64 { m.peak * 80.0 / 139.0 } else { m.peak }).collect();
    assert!(!seams_of(&v).is_empty(), "review 1's seam on the fire's peak is not found");
}

/// What a number promises, it does: more never draws less.
#[test]
fn the_numbers_that_promise_more_give_more() {
    let rises = |w: &str, arg: &str, what: &str, get: fn(&Measure) -> f64| {
        let s = strip(w, arg, 32);
        for p in s.windows(2) {
            assert!(get(&p[1].1) >= get(&p[0].1) * (1.0 - 1e-6), "{w} {arg}: {what} falls from {} to {} between {} and {}", get(&p[0].1), get(&p[1].1), p[0].0, p[1].0);
        }
        assert!(get(&s[s.len() - 1].1) > get(&s[0].1), "{w} {arg}: {what} does not grow");
    };
    rises("fire", "radius", "light", |m| m.light);
    rises("fire", "radius", "range", |m| m.range);
    rises("fire", "height", "light", |m| m.light);
    rises("explosion", "radius", "light", |m| m.light);
    rises("explosion", "radius", "decal", |m| m.decal);
    rises("blood_hit", "amount", "decal", |m| m.decal);
    rises("blood_hit", "amount", "peak", |m| m.peak);
    rises("impact", "radius", "reach", |m| m.reach);
    rises("welding", "brightness", "light", |m| m.light);
    // `rate` is the rate of the emitter it names.
    for (w, emitter) in [("smoke", "smoke"), ("steam", "steam"), ("sparks", "sparks"), ("embers", "embers"), ("welding", "spatter")] {
        let f = find(w).unwrap();
        for r in [1.0, 5.0, 20.0] {
            let mut a = Args::defaults(&f);
            a.set(&f, "rate", &Json::from(r)).unwrap();
            let c = compose(&f, &a, None).unwrap();
            let m = c.effect.emitters.iter().find(|m| m.name == emitter).unwrap_or_else(|| panic!("{w}: an emitter {emitter}"));
            assert!((f64::from(m.rate) - r).abs() < 1e-3 * r, "{w}: rate {r} gives {emitter} {}", m.rate);
        }
    }
    // One law for `radius` and `size`: a fire of radius 1.6 m lights as a brazier at size 10.
    let f = find("fire").unwrap();
    let mut big = Args::defaults(&f);
    big.set(&f, "radius", &Json::from(1.6)).unwrap();
    let mut scaled = Args::defaults(&f);
    scaled.set(&f, "size", &Json::from(10.0)).unwrap();
    let (b, s) = (measure(&f, &big), measure(&f, &scaled));
    assert!((b.light - s.light).abs() <= 1e-3 * b.light, "light {} against {}", b.light, s.light);
    assert!((b.range - s.range).abs() <= 1e-3 * b.range, "reach {} against {}", b.range, s.range);
    // Almost no blood leaves almost no mark.
    let f = find("blood_hit").unwrap();
    let mut little = Args::defaults(&f);
    little.set(&f, "amount", &Json::from(0.01)).unwrap();
    let (l, d) = (measure(&f, &little), measure(&f, &Args::defaults(&f)));
    assert!(l.decal < 0.05 * d.decal, "amount 0.01 leaves {} m2 against {} m2", l.decal, d.decal);
}

/// The composer's own handling of a red that flashes, on an effect that does (bursts of a large
/// saturated red ten times a second) and is the library's own: it is greyed and said. (A colour
/// the caller gave is never greyed: `a_flash_is_blamed_on_a_given_colour_only_when_its_reset_cures_it`.)
#[test]
fn a_librarys_own_red_that_flashes_is_greyed() {
    let text = r##"{"emitters": [{"name": "red", "bursts": [{"count": 1, "cycles": 0, "interval": 0.1}], "lifetime": 0.05, "size": 0.5, "emissive": 1, "color": "#ff0000", "alpha": [[0, 1], [1, 1]]}]}"##;
    let json = Json::parse(text).unwrap();
    assert!(specula_scintilla::Effect::parse(&json).is_err_and(|e| e.code == "photosensitive"), "the probe effect flashes");
    let mut own = crate::edit::Notes::default();
    crate::compose::parse_within_flash_rule(json, &mut own).unwrap();
    assert!(own.0.iter().any(|n| n.contains("to stay within 3 flashes a second")), "{:?}", own.0);
}

/// The measured check's estimate over the library (`pictura::estimate`, what the ceiling is held
/// against before any work): over every word at its defaults and the corners `step` apart, never
/// under the work the check then does (all of it, no stop at a failing frame), and within
/// `pictura::ESTIMATE_FACTOR` of it where the work is a tenth of the ceiling or more
/// (`ESTIMATE_FACTOR_SMALL` below). Prints estimate over work: least, median, greatest.
fn estimate_holds_over_the_library(step: usize) -> String {
    use specula_scintilla::pictura::{self, Options};
    let all = Options { stop_at_failure: false, max_work: u64::MAX, ..Options::default() };
    let mut sets: Vec<(String, crate::Composite)> = Vec::new();
    for w in words() {
        let f = find(w).unwrap();
        sets.push((w.to_owned(), compose(&f, &Args::defaults(&f), None).unwrap()));
    }
    for e in entries() {
        for a in corners(e).into_iter().step_by(step) {
            sets.push((format!("{} {}", e.name, a.given_json()), compose(&found(e), &a, None).unwrap()));
        }
    }
    // The corner the sweep of 2026-11-28 found under its work (smoke at rate 40, spread 10, size
    // 10, rise 0, darkness 0, intensity 0, emitting for 0.1 s: 12.88 M estimated for 13.83 M of
    // work, its few puffs each larger than the view, which shows their fuller middles), with its
    // plane and its night at both ends, whatever `step` leaves out.
    let f = find("smoke").unwrap();
    for (plane, night) in [(false, 0.0), (true, 0.0), (false, 1.0), (true, 1.0)] {
        let mut a = Args::defaults(&f);
        for (k, v) in [("rate", 40.0), ("spread", 10.0), ("size", 10.0), ("rise", 0.0), ("darkness", 0.0), ("intensity", 0.0), ("duration", 0.1), ("night", night)] {
            a.set(&f, k, &Json::from(v)).unwrap();
        }
        a.set(&f, "plane", &Json::from(plane)).unwrap();
        sets.push((format!("smoke {} (the corner once under its work)", a.given_json()), compose(&f, &a, None).unwrap()));
    }
    let mut ratios: Vec<(f64, u64, String)> = Vec::new();
    for (name, c) in &sets {
        let m = pictura::measure_with(&c.effect, &Params::default(), &all);
        if m.unverified.is_some() {
            // Past the check's seconds of frames (not the ceiling: the ceiling is not held here).
            continue;
        }
        assert!(m.work <= m.estimate, "{name}: work {} over its estimate {}", m.work, m.estimate);
        let p = pictura::estimate_parts(&c.effect, &Params::default(), &all);
        ratios.push((m.estimate as f64 / m.work.max(1) as f64, m.work, format!("{name} [eval {:.0}/{} draw {:.0}/{} watch {:.0}/{} frames {}]", p[0], m.work_parts[0], p[1], m.work_parts[1], p[2], m.work_parts[2], m.frames)));
    }
    ratios.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (least, median, most) = (&ratios[0], &ratios[ratios.len() / 2], &ratios[ratios.len() - 1]);
    let big = ratios.iter().filter(|r| r.1 >= pictura::MAX_WORK / 10).map(|r| r.0).fold(0.0, f64::max);
    // What the figures are (said only when it fails: a test prints nothing, `print_guard`).
    let large: Vec<&(f64, u64, String)> = ratios.iter().filter(|r| r.1 >= pictura::MAX_WORK / 10).collect();
    let said = || {
        let l = |i: usize| large.get(i).map_or_else(|| "none".to_owned(), |r| format!("{:.2} ({})", r.0, r.2));
        format!(
            "estimate over work, {} sets: least {:.2} ({}), median {:.2}, greatest {:.2} ({}, work {}); where the work is a tenth of the ceiling or more ({} sets): least {}, median {}, greatest {}",
            ratios.len(),
            least.0,
            least.2,
            median.0,
            most.0,
            most.2,
            most.1,
            large.len(),
            l(0),
            l(large.len() / 2),
            l(large.len().saturating_sub(1))
        )
    };
    assert!(big <= pictura::ESTIMATE_FACTOR, "{}", said());
    assert!(most.0 <= pictura::ESTIMATE_FACTOR_SMALL, "{}", said());
    said()
}

#[test]
fn the_measured_checks_estimate_holds_over_the_library() {
    let _ = estimate_holds_over_the_library(37);
}

#[test]
#[ignore = "minutes: every corner of every entry measured whole"]
fn the_measured_checks_estimate_holds_over_every_corner() {
    let _ = estimate_holds_over_the_library(1);
}

/// Each particle an emitter draws: its position's bits and its id.
type Placed = Vec<([u32; 3], u32)>;


/// Particles are seeded by their emitter's own name, not its place (review 2 of the look lane,
/// minor): at a fire's radius 0.41 m (the sheets have come in before the embers and the smoke)
/// and 1.01 m (the tongues and licks have gone), every emitter of the composition draws the same
/// particles, at the same places, with any one other emitter taken out.
#[test]
fn an_emitter_that_comes_or_goes_reshuffles_no_other() {
    let f = find("fire").unwrap();
    for radius in [0.41, 1.01] {
        let mut a = Args::defaults(&f);
        for (k, v) in [("radius", radius), ("smoke", 0.8), ("embers", 0.8)] {
            a.set(&f, k, &Json::from(v)).unwrap();
        }
        let c = compose(&f, &a, None).unwrap();
        let names: Vec<String> = c.effect.emitters.iter().map(|m| m.name.clone()).collect();
        assert!(names.len() >= 3, "{names:?}");
        // Each emitter's particles at 2 s, by name (its material is its index in the plans).
        let drawn = |e: &specula_scintilla::Effect| -> Vec<(String, Placed)> {
            let inst = Instance { effect: e, params: Params::default(), seed: 7, start: 0.0, placement: Placement::at([0.0; 3]), track: None, ground: None, target: None, wind: eval::Wind::NONE };
            let plans: Vec<EmitterPlan> = (0..e.emitters.len()).map(|k| EmitterPlan { material: k as u16, ..EmitterPlan::default() }).collect();
            let (mut out, mut st) = (Vec::new(), EvalStats::default());
            eval::evaluate(&inst, 2.0, &plans, 100_000, u64::MAX, &mut out, &mut st);
            e.emitters.iter().enumerate().map(|(k, m)| (m.name.clone(), out.iter().filter(|p| usize::from(p.material) == k).map(|p| (p.position.map(f32::to_bits), p.id)).collect())).collect()
        };
        let whole = drawn(&c.effect);
        // These are where an emitter comes or goes (2 cm below, the set of emitters differs), and
        // the composition with only the emitters the other side also has draws each as the whole.
        let mut below = a.clone();
        below.set(&f, "radius", &Json::from(radius - 0.02)).unwrap();
        let other: Vec<String> = compose(&f, &below, None).unwrap().effect.emitters.iter().map(|m| m.name.clone()).collect();
        assert_ne!(names, other, "an emitter comes or goes between radius {} and {radius}", radius - 0.02);
        let mut common = c.effect.clone();
        common.emitters.retain(|m| other.contains(&m.name));
        assert!(!common.emitters.is_empty() && common.emitters.len() < names.len().max(other.len()), "{names:?} against {other:?}");
        for (name, ps) in drawn(&common) {
            assert!(ps == whole.iter().find(|w| w.0 == name).unwrap().1, "radius {radius}: {name} draws other particles with only the emitters radius {} has", radius - 0.02);
        }
        for gone in &names {
            let mut less = c.effect.clone();
            less.emitters.retain(|m| &m.name != gone);
            for (name, ps) in drawn(&less) {
                let before = &whole.iter().find(|w| w.0 == name).unwrap().1;
                assert!(&ps == before, "radius {radius}: without {gone}, {name} draws other particles");
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The arguments' natures and sources (docs/design/EFFECTUS.md, "Each number's source", build
// item A).

/// The research library's file names (`docs/research/library/`), sorted.
fn library_names() -> Vec<String> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/research/library");
    let mut out: Vec<String> = std::fs::read_dir(&dir).expect("docs/research/library").filter_map(|d| d.ok()?.file_name().into_string().ok()).collect();
    out.sort();
    out
}

fn read_library(name: &str) -> Option<String> {
    std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/research/library").join(name)).ok()
}

/// The line `line` (from 1) of the one file of the research library whose id is `id`.
fn library_line(names: &[String], id: &str, line: usize) -> String {
    let files = crate::fontes::files_of(names, id);
    assert_eq!(files.len(), 1, "{id}: {files:?}");
    read_library(files[0]).expect("readable").replace("\r\n", "\n").lines().nth(line - 1).unwrap_or("").to_string()
}

/// W0's test 1 (EFFECTUS.md, "Wind, as numbers", W0): G1's numbered heading `## 6.` is the section
/// G1-6, found by its number, over the real file.
#[test]
fn g1s_numbered_heading_6_resolves_as_g1_6() {
    let names = library_names();
    let read = |n: &str| read_library(n);
    let lib = crate::fontes::Library { names: &names, read: &read };
    assert!(library_line(&names, "G1", 114).starts_with("## 6. Wave height against wind"), "G1's heading moved: {}", library_line(&names, "G1", 114));
    let r = crate::fontes::resolve_tag(&lib, "G1-6").unwrap_or_else(|r| panic!("{r}"));
    assert_eq!((r.line, r.numbered), (114, true), "{r:?}");
    assert!(r.file_name.starts_with("G1-"), "{r:?}");
}

/// W0's test 2: over the real F1, F1-6 is `## 6.` at line 147 and not `## 6.1` at line 158 (a
/// number is followed by a full stop and a space).
#[test]
fn f1_6_is_the_heading_6_and_not_6_1() {
    let names = library_names();
    let read = |n: &str| read_library(n);
    let lib = crate::fontes::Library { names: &names, read: &read };
    assert!(library_line(&names, "F1", 147).starts_with("## 6. "), "F1's heading moved: {}", library_line(&names, "F1", 147));
    assert!(library_line(&names, "F1", 158).starts_with("## 6.1 "), "F1's heading moved: {}", library_line(&names, "F1", 158));
    let r = crate::fontes::resolve_tag(&lib, "F1-6").unwrap_or_else(|r| panic!("{r}"));
    assert_eq!((r.line, r.numbered), (147, true), "{r:?}");
}

/// W0's test 3: over the real I3, I3-5b is refused as before W0: `## 5b.` (line 148) is no
/// numbered heading, its number being followed by a letter.
#[test]
fn i3_5b_stays_no_section() {
    let names = library_names();
    let read = |n: &str| read_library(n);
    let lib = crate::fontes::Library { names: &names, read: &read };
    assert!(library_line(&names, "I3", 148).starts_with("## 5b. "), "I3's heading moved: {}", library_line(&names, "I3", 148));
    let r = crate::fontes::resolve_tag(&lib, "I3-5b").map(|r| (r.line, r.numbered)).expect_err("I3-5b is no section");
    assert_eq!(r.part, "section", "{r}");
    assert!(r.message.contains("has no heading of the section I3-5b"), "{r}");
}

/// Over the real R7-6, whose `### 1.` to `### 10.` (lines 64 to 134) are subsections of
/// `## Detailed rows`, R7-6-1 and R7-6-10 are refused, as before W0: a level-3 heading of a
/// number is no numbered heading (rev-fxnum/4, finding 4, w0b).
#[test]
fn r7_6s_level_3_numbered_headings_are_no_sections() {
    let names = library_names();
    let read = |n: &str| read_library(n);
    let lib = crate::fontes::Library { names: &names, read: &read };
    assert!(library_line(&names, "R7-6", 64).starts_with("### 1. "), "R7-6's heading moved: {}", library_line(&names, "R7-6", 64));
    assert!(library_line(&names, "R7-6", 134).starts_with("### 10. "), "R7-6's heading moved: {}", library_line(&names, "R7-6", 134));
    for tag in ["R7-6-1", "R7-6-10"] {
        let r = crate::fontes::resolve_tag(&lib, tag).map(|r| (r.line, r.numbered)).expect_err(&format!("{tag} is no section"));
        assert_eq!(r.part, "section", "{r}");
        assert!(r.message.contains(&format!("has no heading of the section {tag}")), "{r}");
    }
}

/// The arguments that still carry `Unsourced`, entry by entry: `<arg>: <part> ...`, the parts being
/// `means`, `source` (the default's) and `range_from`. A built entry's row may only shrink; a new
/// entry brings its own row (EFFECTUS.md, "The unsourced list").
const UNSOURCED: &[(&str, &[&str])] = &[
    ("fire", &["height: range_from"]),
    (
        "smoke",
        &["rate: source range_from", "darkness: source range_from", "rise: means source range_from", "spread: means source range_from", "night: range_from", "body: source", "tail: source"],
    ),
    ("steam", &["rate: source range_from", "rise: means source range_from", "radius: means source range_from", "vapour: source"]),
    (
        "explosion",
        &[
            "radius: means source range_from",
            "smoke: source range_from",
            "debris: source range_from",
            "fireball: source range_from",
            "shockwave: source",
            "scorch: source",
            "scorch_s: source range_from",
            "core: source",
            "flame: source",
            "ember: source",
            "char: source",
            "cloud: source",
            "soot: source",
            "rubble: source",
            "dust: source",
        ],
    ),
    ("sparks", &["rate: source range_from", "speed: means source range_from", "hot: source", "cool: source"]),
    ("welding", &["rate: source range_from", "speed: means source range_from", "brightness: source range_from", "arc: source", "hot: source", "cool: source"]),
    ("embers", &["rate: source range_from", "rise: means source range_from", "core: source", "flame: source", "ember: source"]),
    ("motes", &["radius: source range_from", "rate: source range_from", "glow: source", "fade: source"]),
    ("trail", &["width: source range_from", "life: source range_from", "wisp: source", "fade: source"]),
    ("dust_puff", &["radius: means source range_from", "dust: source", "shade: source", "grit: source"]),
    ("impact", &["radius: means source range_from", "spark: source", "cool: source"]),
    ("blood_hit", &["radius: means range_from", "amount: source range_from", "mark_s: source range_from", "blood: source", "dark: source", "dust: source"]),
];

/// An entry's arguments, then its constants (build item B, test 3), that carry `Unsourced`, in
/// [`UNSOURCED`]'s form (a constant by its name: `fire.flames.rate: source`).
fn unsourced_of(e: &Entry) -> Vec<String> {
    use crate::table::Source::Unsourced;
    let mut out: Vec<String> = args_of(e)
        .iter()
        .filter_map(|a| {
            let parts: Vec<&str> = [(a.means == Some(Unsourced), "means"), (a.source == Unsourced, "source"), (a.range_from == Unsourced, "range_from")]
                .into_iter()
                .filter_map(|(on, p)| on.then_some(p))
                .collect();
            (!parts.is_empty()).then(|| format!("{}: {}", a.name, parts.join(" ")))
        })
        .collect();
    out.extend(e.constants.iter().filter(|c| c.source == Unsourced).map(|c| format!("{}: source", c.name)));
    out
}

/// Whether an entry is on the unsourced list.
fn on_the_unsourced_list(entry: &str) -> bool {
    UNSOURCED.iter().any(|(n, row)| *n == entry && !row.is_empty())
}

/// What is wrong with an argument's declaration (A's test 1): empty when it holds.
fn declaration_faults(entry: &str, a: &crate::table::Arg, lib: &crate::fontes::Library) -> Vec<String> {
    use crate::table::{Nature, Source};
    let mut out = Vec::new();
    let at = format!("{entry}.{}", a.name);
    if a.unit == Unit::Class {
        out.push(format!("{at}: no argument's unit is class"));
    }
    match a.nature {
        Nature::Physical => {
            if !Unit::PHYSICAL.contains(&a.unit) {
                out.push(format!("{at}: a physical argument's unit is one of 1(a)'s physical units, not {}", a.unit.name()));
            }
            match a.means {
                Some(Source::Filed { .. } | Source::Calculated(_)) => {}
                Some(Source::Unsourced) if on_the_unsourced_list(entry) => {}
                other => out.push(format!("{at}: a physical argument's means is Filed or Calculated (Unsourced only in an entry on the unsourced list), not {other:?}")),
            }
        }
        Nature::Look | Nature::Choice => {
            if a.means.is_some() {
                out.push(format!("{at}: a {} argument has no means", a.nature.name()));
            }
            if a.nature == Nature::Choice && !matches!(a.unit, Unit::Bool | Unit::Count) {
                out.push(format!("{at}: a choice's unit is bool or count, not {}", a.unit.name()));
            }
        }
    }
    // A narrowing's source is a source as the others are: stated, and resolved when calculated.
    if let Some(n) = a.narrowed {
        if matches!(n.source, Source::Unsourced | Source::Own("") | Source::Limit("") | Source::Calculated("")) {
            out.push(format!("{at}: its narrowing by {} has no source: {:?}", n.by, n.source));
        }
    }
    for (what, s) in [("means", a.means), ("source", Some(a.source)), ("range_from", Some(a.range_from)), ("narrowed", a.narrowed.map(|n| n.source))] {
        if let Some(Source::Calculated(c)) = s {
            if !crate::fontes::tags_in(c).iter().any(|t| crate::fontes::resolve_tag(lib, t).is_ok()) {
                out.push(format!("{at}: its {what} is calculated from no filed tag that resolves: '{c}'"));
            }
        }
    }
    out
}

/// A's test 1: every argument of every entry, the common ones and the colour roles included,
/// declares a nature its unit and its `means` agree with.
#[test]
fn every_argument_declares_its_nature_and_its_physical_ones_what_they_mean() {
    let names = library_names();
    let read = |n: &str| read_library(n);
    let lib = crate::fontes::Library { names: &names, read: &read };
    let faults: Vec<String> = entries().iter().flat_map(|e| args_of(e).into_iter().flat_map(|a| declaration_faults(e.name, &a, &lib)).collect::<Vec<_>>()).collect();
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}

/// Each way test 1 can fail, on an argument made so (the seeds of A's test 1, held for good).
#[test]
fn the_declaration_check_refuses_each_fault() {
    use crate::table::{Nature, Source};
    let names = library_names();
    let read = |n: &str| read_library(n);
    let lib = crate::fontes::Library { names: &names, read: &read };
    let radius = args_of(crate::table::entry("fire").unwrap())[0];
    assert_eq!(radius.name, "radius");
    assert!(declaration_faults("fire", &radius, &lib).is_empty());
    let faulty = [
        crate::table::Arg { nature: Nature::Look, ..radius },
        crate::table::Arg { unit: Unit::Decibels, ..radius },
        crate::table::Arg { means: Some(Source::Own("a brazier")), ..radius },
        crate::table::Arg { means: Some(Source::Calculated("half the base's diameter D, by eye")), ..radius },
        crate::table::Arg { means: Some(Source::Calculated("half of D from Z9-1 (no such file)")), ..radius },
        crate::table::Arg { means: None, ..radius },
        crate::table::Arg { nature: Nature::Choice, means: None, ..radius },
        crate::table::Arg { unit: Unit::Class, ..radius },
        // A look argument in `class`: only the refusal of `class` itself catches it (a physical
        // one is caught first by the physical units, a choice by bool or count).
        crate::table::Arg { nature: Nature::Look, means: None, unit: Unit::Class, ..radius },
    ];
    for a in faulty {
        assert!(!declaration_faults("fire", &a, &lib).is_empty(), "{a:?} passed");
    }
    // A narrowing's source: unresolvable when calculated, or empty (finding 5 of L1's review).
    let height = NARROWED_ARGS[1];
    assert!(declaration_faults("fire", &height, &lib).is_empty());
    for source in [Source::Calculated("0.5 to 2 from Z9-1 (no such file)"), Source::Own(""), Source::Unsourced] {
        let a = crate::table::Arg { narrowed: Some(crate::table::Narrowed { source, ..HEIGHT_NARROWED }), ..height };
        assert!(!declaration_faults("fire", &a, &lib).is_empty(), "a narrowing sourced {source:?} passed");
    }
    let calculated = crate::table::Arg { means: Some(Source::Calculated("D / 2, D the base's diameter in J11-4's correlation")), ..radius };
    assert!(declaration_faults("fire", &calculated, &lib).is_empty());
    // An entry on the unsourced list may leave a physical argument's means unsourced; fire is on it
    // only for its height's range, so the label is allowed there too, and nowhere off the list.
    let unsourced = crate::table::Arg { means: Some(Source::Unsourced), ..radius };
    assert!(declaration_faults("smoke", &unsourced, &lib).is_empty());
    assert!(!declaration_faults("no_such_entry", &unsourced, &lib).is_empty());
}

/// The units' printed names, every one, and the physical units are exactly 1(a)'s list
/// (EFFECTUS.md, "Each number's source": `m`, `s`, `m/s`, `/s`, `hz`, `kW`, `K`, `kW/m2`, `W/m`,
/// `kA`; `deg`; `ratio` and `count`).
#[test]
fn the_units_print_their_names_and_the_physical_ones_are_1as_list() {
    let names: Vec<&str> = Unit::ALL.iter().map(|u| u.name()).collect();
    assert_eq!(names, ["m", "s", "m/s", "/s", "deg", "count", "ratio", "hz", "db", "colour", "bool", "kW", "K", "kW/m2", "W/m", "kA", "m/s2", "deg/s", "/m", "hz·√m", "class"]);
    let physical: Vec<&str> = Unit::PHYSICAL.iter().map(|u| u.name()).collect();
    assert_eq!(physical, ["m", "s", "m/s", "/s", "hz", "kW", "K", "kW/m2", "W/m", "kA", "deg", "ratio", "count"]);
}

/// A calculated source prints `calc` (1(e)), and fire's radius means is one.
#[test]
fn a_calculated_source_prints_calc() {
    use crate::table::Source;
    assert_eq!(Source::Calculated("D / 2, D the base's diameter in J11-4's Heskestad mean flame height").tag(), "calc");
    let radius = args_of(crate::table::entry("fire").unwrap())[0];
    assert_eq!(radius.means.map(|m| m.tag()).as_deref(), Some("calc"));
}

/// A's test 2: fire's `radius` line, exactly.
#[test]
fn fires_radius_line_says_its_nature_and_its_defaults_source() {
    let fire = crate::table::entry("fire").unwrap();
    let radius = args_of(fire).into_iter().find(|a| a.name == "radius").unwrap();
    assert_eq!(catalogue::arg_line(&radius), "radius m 0.16 (0.03..5) physical own");
    let lines: Vec<String> = args_of(fire).iter().map(catalogue::arg_line).collect();
    assert!(lines.contains(&"flicker ratio 0.22 (0..0.6) look own".to_string()), "{lines:?}");
    assert!(lines.contains(&"carried bool false choice own".to_string()), "{lines:?}");
    assert!(lines.contains(&"core colour #ffe6b0 look own".to_string()), "{lines:?}");
    assert!(lines.contains(&"duration s none (0.1..3600) look own".to_string()), "{lines:?}");
    let smoke = args_of(crate::table::entry("smoke").unwrap());
    assert_eq!(catalogue::arg_line(&smoke[0]), "rate /s 7 (0.5..40) look unsourced");
}

/// Under `full`, every argument's `means`, `source` and `range_from` in words; not in the short
/// answer.
#[test]
fn full_says_where_every_arguments_numbers_come_from() {
    let f = find("fire").unwrap();
    let full = catalogue::describe(&f, &Args::defaults(&f), None, true).unwrap();
    let s = full.get("arg_sources").unwrap();
    let radius = s.get("radius").unwrap();
    assert_eq!(radius.get("means").and_then(Json::as_str), Some("calculated: D / 2, D the base's diameter in J11-4's Heskestad mean flame height"));
    assert_eq!(radius.get("source").and_then(Json::as_str), Some("own: a brazier's bowl (fire.rs, RADIUS)"));
    assert!(radius.get("range_from").and_then(Json::as_str).unwrap().starts_with("own: the top: a fire wider than 10 m"));
    assert!(s.get("smoke").unwrap().get("means").is_none());
    assert_eq!(s.as_object().unwrap().len(), args_of(f.entry).len());
    let short = catalogue::describe(&f, &Args::defaults(&f), None, false).unwrap();
    assert!(short.get("arg_sources").is_none());
}

/// The arguments whose default's or range's source is [`crate::table::OWN_UNWRITTEN`] (an `Own`
/// that says no reason was ever written: the engine's choice, owed a reason), in [`UNSOURCED`]'s
/// form: the common arguments once, as every entry that takes one carries it ...
const OWN_UNWRITTEN_COMMON: &[&str] = &["size: range_from", "intensity: source range_from", "light: source", "sound: source", "volume: source range_from", "duration: range_from", "plane: source", "seed: source"];
/// ... and each entry's own arguments and colour roles, entry by entry. Both may only shrink.
const OWN_UNWRITTEN_OWN: &[(&str, &[&str])] = &[("fire", &["smoke: range_from", "embers: range_from", "carried: source", "fire.light.min_range: source"])];

/// An entry's arguments whose sources are [`crate::table::OWN_UNWRITTEN`]: (its own, the common
/// ones), in [`UNSOURCED`]'s form.
fn own_unwritten_of(e: &Entry) -> (Vec<String>, Vec<String>) {
    use crate::table::{INTENSITY, LIGHT, OWN_UNWRITTEN, PLANE, SEED, SIZE, SOUND, VOLUME};
    let common: Vec<&str> = [SIZE, INTENSITY, LIGHT, SOUND, VOLUME, crate::table::DURATION, PLANE, SEED].iter().map(|a| a.name).collect();
    let (mut own, mut shared) = (Vec::new(), Vec::new());
    for a in args_of(e) {
        let parts: Vec<&str> = [(a.source == OWN_UNWRITTEN, "source"), (a.range_from == OWN_UNWRITTEN, "range_from")].into_iter().filter_map(|(on, p)| on.then_some(p)).collect();
        if !parts.is_empty() {
            let line = format!("{}: {}", a.name, parts.join(" "));
            if common.contains(&a.name) {
                shared.push(line);
            } else {
                own.push(line);
            }
        }
    }
    // The entry's constants whose reason was never written (build item B), by name.
    own.extend(e.constants.iter().filter(|c| c.source == crate::table::OWN_UNWRITTEN_CONSTANT).map(|c| format!("{}: source", c.name)));
    (own, shared)
}

/// 1(a): a number whose `Own` says no reason was written is listed, so what is owed is seen: the
/// arguments carrying [`crate::table::OWN_UNWRITTEN`] are exactly the two lists above, in every
/// entry (and it prints `own`, as every `Own` does).
#[test]
fn the_numbers_whose_reason_was_never_written_are_exactly_the_list() {
    use crate::table::OWN_UNWRITTEN;
    for e in entries() {
        let (own, shared) = own_unwritten_of(e);
        let want: Vec<String> = OWN_UNWRITTEN_OWN.iter().find(|(n, _)| *n == e.name).map_or(Vec::new(), |(_, row)| row.iter().map(|s| s.to_string()).collect());
        assert_eq!(own, want, "{}'s own arguments whose reason was never written", e.name);
        let names: Vec<&str> = args_of(e).iter().map(|a| a.name).collect();
        let want_shared: Vec<String> = OWN_UNWRITTEN_COMMON.iter().filter(|l| names.contains(&l.split(':').next().unwrap())).map(|s| s.to_string()).collect();
        assert_eq!(shared, want_shared, "{}'s common arguments whose reason was never written", e.name);
    }
    for (n, _) in OWN_UNWRITTEN_OWN {
        assert!(crate::table::entry(n).is_some(), "the list names {n}, which is no entry");
    }
    assert_eq!(OWN_UNWRITTEN.tag(), "own");
}

/// A's test 4: the arguments carrying `Unsourced`, entry by entry, are exactly [`UNSOURCED`].
#[test]
fn the_unsourced_list_is_exactly_what_the_table_leaves_unsourced() {
    let listed: Vec<&str> = UNSOURCED.iter().map(|(n, _)| *n).collect();
    for e in entries() {
        let want: Vec<String> = UNSOURCED.iter().find(|(n, _)| *n == e.name).map_or(Vec::new(), |(_, row)| row.iter().map(|s| s.to_string()).collect());
        assert_eq!(unsourced_of(e), want, "{}'s unsourced row", e.name);
    }
    for n in listed {
        assert!(crate::table::entry(n).is_some(), "the unsourced list names {n}, which is no entry");
    }
}

/// L2's test entry (EFFECTUS.md, "Not shown before the governor, enforced (L2)"): `fire`'s fields
/// with `flashes_by_design` true, under a name of its own. Never in the table: no flagged name is
/// until L5a. `Entry::make` is `pub(crate)`, so only this crate can build an entry at all.
static FLASHING: Entry = Entry { name: "flashing_fire", flashes_by_design: true, ..crate::entries::fire::ENTRIES[0] };

/// An alias of the test entry, for the refusal's words.
static FLASHING_ALIAS: crate::Alias = crate::Alias { name: "flashing_torch", of: "flashing_fire", sets: &[] };

/// The sentence every refusal of the test entry carries.
const GOVERNOR_WORDS: &str = "it flashes by design; it is not drawn before the flash governor holds the frame";

fn assert_governor_missing(err: &crate::ComposeError, word: &str, by: &str) {
    assert_eq!((err.code.as_str(), err.field.as_str()), ("governor_missing", "effect"), "{by}: {err}");
    for part in [format!("'{word}'"), "stage 1c".into(), GOVERNOR_WORDS.into()] {
        assert!(err.message.contains(&part), "{by}: the refusal names {part}: {}", err.message);
    }
    // The code is carried in `code` only: `Display` appends it, once.
    assert!(!err.message.contains("governor_missing"), "{by}: the code is in the message: {}", err.message);
    assert!(!err.message.contains("lightning"), "{by}: the refusal names lightning for another entry: {}", err.message);
    assert_eq!(err.to_string().matches("governor_missing").count(), 1, "{by}: {err}");
}

#[test]
fn the_public_compose_refuses_an_entry_that_flashes_by_design() {
    let f = found(&FLASHING);
    let err = crate::compose::compose(&f, &Args::defaults(&f), None).unwrap_err();
    assert_governor_missing(&err, "flashing_fire", "compose");
    let al = Found { entry: &FLASHING, alias: Some(&FLASHING_ALIAS) };
    let err = crate::compose::compose(&al, &Args::defaults(&al), None).unwrap_err();
    assert_governor_missing(&err, "flashing_torch", "compose by an alias");
    assert!(err.message.contains("an alias of 'flashing_fire'"), "{}", err.message);
    // Every table entry still composes through it.
    for e in entries() {
        assert!(crate::compose::compose(&found(e), &Args::defaults(&found(e)), None).is_ok(), "{}", e.name);
    }
}

#[test]
fn compose_unrepaired_refuses_an_entry_that_flashes_by_design() {
    let f = found(&FLASHING);
    let err = crate::compose_unrepaired(&f, &Args::defaults(&f), None).unwrap_err();
    assert_governor_missing(&err, "flashing_fire", "compose_unrepaired");
    for e in entries() {
        assert!(crate::compose_unrepaired(&found(e), &Args::defaults(&found(e)), None).is_ok(), "{}", e.name);
    }
}

#[test]
fn the_public_cost_refuses_an_entry_that_flashes_by_design() {
    let f = found(&FLASHING);
    let err = crate::cost(&f, &Args::defaults(&f), None).unwrap_err();
    assert_governor_missing(&err, "flashing_fire", "cost");
    for e in entries() {
        assert!(crate::cost(&found(e), &Args::defaults(&found(e)), None).is_ok(), "{}", e.name);
    }
}

/// A project file `from` a flagged entry is refused by its `compose` (`project.rs`, through the
/// public `compose`), with and without arguments over the file's (review 1 of L2, finding 2).
#[test]
fn a_project_file_from_an_entry_that_flashes_by_design_is_refused() {
    let p = ProjectEffect::From { found: Found { entry: &FLASHING, alias: None }, args: Json::Null, sound: None };
    let err = p.compose(None, None).unwrap_err();
    assert_governor_missing(&err, "flashing_fire", "a project file");
    let over = Json::parse(r#"{"radius": 0.3}"#).unwrap();
    let err = p.compose(Some(&over), None).unwrap_err();
    assert_governor_missing(&err, "flashing_fire", "a project file with arguments over the file's");
}

/// `describe` answers a refused entry's numbers (arguments, sources, cost, the paste) and its
/// refusal as `refused`, with and without `full`; what was composed is never handed back for it;
/// every other entry has no `refused`, and `full` hands back its effect.
#[test]
fn describe_answers_a_flagged_entrys_numbers_and_never_what_it_composed() {
    let f = found(&FLASHING);
    let a = Args::defaults(&f);
    let words = crate::compose::compose(&f, &a, None).unwrap_err().message;
    let cost = Cost::of(&compose(&f, &a, None).unwrap()).to_json();
    for full in [false, true] {
        let d = catalogue::describe(&f, &a, None, full).unwrap();
        let s = d.to_string();
        assert!(s.len() <= if full { MAX_ANSWER_BYTES } else { MAX_SHORT_BYTES }, "full {full}: {} bytes", s.len());
        assert_eq!(d.get("refused").and_then(Json::as_str), Some(words.as_str()), "full {full}: {s}");
        assert_eq!(d.get("composed").and_then(Json::as_str), full.then_some("governor_missing"), "full {full}: the code in the effect's place: {s}");
        assert_eq!(d.get("cost"), Some(&cost), "full {full}: the cost is answered");
        for k in ["args", "component", "file"] {
            assert!(d.get(k).is_some(), "full {full}: {k} is answered");
        }
        for k in ["effect", "decal", "sound", "sound_gain_db"] {
            assert!(d.get(k).is_none(), "full {full}: {k} is handed back for a refused entry");
        }
        assert_eq!(d.get("arg_sources").is_some(), full, "full {full}: the sources");
        // The answer's exact keys, in order (review 1 of L2, finding 3): nothing else is handed
        // back, under any name.
        let keys: Vec<&str> = d.as_object().unwrap().iter().map(|(k, _)| k.as_str()).collect();
        let mut want = vec!["name", "family", "kind", "parts", "about", "args", "cost", "component", "file", "refused"];
        if full {
            want.push("arg_sources");
            // Its owed numbers (fire's, which it copies; build item B), under `full`.
            if !FLASHING.owed.is_empty() {
                want.push("owed");
            }
            want.push("composed");
        }
        assert_eq!(keys, want, "full {full}: the flagged answer's keys");
    }
    for w in entries().iter().map(|e| e.name).chain(aliases().iter().map(|a| a.name)) {
        let f = find(w).unwrap();
        for full in [false, true] {
            let d = catalogue::describe(&f, &Args::defaults(&f), None, full).unwrap();
            assert!(d.get("refused").is_none(), "{w} full {full}: said to be refused");
            assert!(d.get("composed").is_none(), "{w} full {full}: said to be refused as composed");
            assert_eq!(d.get("effect").is_some(), full, "{w} full {full}: the effect");
        }
    }
}

#[test]
fn only_the_test_entry_is_refused_until_the_governor() {
    assert!(crate::refused_until_governor(&FLASHING), "the test entry flashes by design and there is no governor");
    assert!(find(FLASHING.name).is_err(), "the test entry is not in the table");
    for e in entries() {
        assert!(!crate::refused_until_governor(e), "{} is refused", e.name);
    }
}

/// The whole-table tests compose a flagged entry at every corner (they import the unguarded
/// compose): the test entry holds there as `fire` does.
#[test]
fn the_flagged_test_entry_holds_at_its_defaults_and_every_corner() {
    holds(&FLASHING, &Args::defaults(&found(&FLASHING)), "defaults");
    let mut n = 0;
    for a in corners(&FLASHING) {
        holds(&FLASHING, &a, "corner");
        n += 1;
    }
    assert!(n > 100, "{n} corners");
}

/// L1's test entry (EFFECTUS.md, "Lightning, as numbers", build item L1): `fire`'s fields with
/// `flicker` narrowed to 0.3 ..= 0.5 while `plane` is on, and `height` narrowed to 0.5 ..= 2 while
/// `carried` is off (a narrowing at `when: false`, which holds at the defaults), under a name of
/// its own (and fire's own `size`, narrowed while `light` is off). Never in the table. The first
/// narrowed range leaves out the default (0.22), so that turning `plane` on over the
/// defaults is refused unless `flicker` comes inside it in the same call.
static NARROWED: Entry = Entry { name: "narrowed_fire", args: &NARROWED_ARGS, ..crate::entries::fire::ENTRIES[0] };

const FIRE_ARGS: &[crate::table::Arg] = crate::entries::fire::ENTRIES[0].args;

/// `fire`'s arguments, `height` (the second) narrowed by `carried` off and `flicker` (the fifth) by
/// `plane` on; its `size` (the eighth) keeps fire's own narrowing by `light` off.
static NARROWED_ARGS: [crate::table::Arg; 8] = [
    FIRE_ARGS[0],
    FIRE_ARGS[1].narrow(HEIGHT_NARROWED),
    FIRE_ARGS[2],
    FIRE_ARGS[3],
    FIRE_ARGS[4].narrow(crate::table::Narrowed { by: "plane", when: true, min: 0.3, max: 0.5, source: crate::table::Source::Own("L1's test entry: a narrowing that leaves the default out") }),
    FIRE_ARGS[5],
    FIRE_ARGS[6],
    FIRE_ARGS[7],
];

/// The test entry's second narrowing: `height` inside 0.5 ..= 2 while `carried` is false.
const HEIGHT_NARROWED: crate::table::Narrowed = crate::table::Narrowed { by: "carried", when: false, min: 0.5, max: 2.0, source: crate::table::Source::Own("L1's test entry: a narrowing at when false, holding at the defaults") };

/// `flicker` at `x` refused under `plane`: the code of a narrowing, the choice as data, the whole
/// message (the narrowed range first, the static one after it) and the narrowed range allowed.
fn narrowed_refusal(err: &crate::ArgError, x: f64, by: &str) {
    assert_eq!((err.code, err.field.as_str(), err.narrowed_by), ("out_of_narrowed_range", "args.flicker", Some("plane")), "{by}: {err}");
    assert_eq!(err.message, format!("{x} is outside 0.3..0.5 ratio when plane is true (0..0.6 otherwise)"), "{by}");
    assert_eq!(err.allowed.as_deref(), Some("0.3..=0.5 when plane is true"), "{by}");
}

/// `height` at `x` refused under `carried` off, as [`narrowed_refusal`].
fn height_refusal(err: &crate::ArgError, x: f64, by: &str) {
    assert_eq!((err.code, err.field.as_str(), err.narrowed_by), ("out_of_narrowed_range", "args.height", Some("carried")), "{by}: {err}");
    assert_eq!(err.message, format!("{x} is outside 0.5..2 ratio when carried is false (0.3..3 otherwise)"), "{by}");
    assert_eq!(err.allowed.as_deref(), Some("0.5..=2 when carried is false"), "{by}");
}

#[test]
fn the_narrowed_test_entry_is_fires_arguments_with_flicker_and_height_narrowed() {
    assert_eq!(FIRE_ARGS.len(), NARROWED_ARGS.len());
    for (a, b) in FIRE_ARGS.iter().zip(NARROWED_ARGS.iter()) {
        assert_eq!(*a, crate::table::Arg { narrowed: a.narrowed, ..*b }, "{}", a.name);
        assert_eq!(b.narrowed.map(|n| (n.by, n.when)), match b.name { "flicker" => Some(("plane", true)), "height" => Some(("carried", false)), "size" => Some(("light", false)), _ => None }, "{}", b.name);
    }
    assert!(find(NARROWED.name).is_err(), "the test entry is not in the table");
    // Its declarations hold as the table's do, the narrowings' sources included (finding 5).
    let names = library_names();
    let read = |n: &str| read_library(n);
    let lib = crate::fontes::Library { names: &names, read: &read };
    let faults: Vec<String> = args_of(&NARROWED).iter().flat_map(|a| declaration_faults(NARROWED.name, a, &lib)).collect();
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}

/// A value inside the static range and outside the narrowed one is refused, naming `plane`, whether
/// it is set before `plane` is turned on or after; one inside the narrowed range is accepted; a
/// refusal leaves the arguments as they were.
#[test]
fn a_value_outside_a_narrowed_range_is_refused_naming_the_choice_whichever_is_set_last() {
    let f = found(&NARROWED);
    // The argument first, then the choice.
    let mut a = Args::defaults(&f);
    a.set(&f, "flicker", &Json::from(0.55)).unwrap();
    let before = a.clone();
    narrowed_refusal(&a.set(&f, "plane", &Json::from(true)).unwrap_err(), 0.55, "plane set last");
    assert_eq!(a, before, "a refusal leaves the arguments as they were");
    // The choice first, then the argument.
    let mut a = Args::defaults(&f);
    narrowed_refusal(&a.set(&f, "plane", &Json::from(true)).unwrap_err(), 0.22, "plane over the default 0.22");
    a.set(&f, "flicker", &Json::from(0.4)).unwrap();
    a.set(&f, "plane", &Json::from(true)).unwrap();
    // A refusal of a key given a value that is not its default puts that value back, given.
    let before = a.clone();
    narrowed_refusal(&a.set(&f, "flicker", &Json::from(0.55)).unwrap_err(), 0.55, "flicker 0.55 over a given 0.4");
    assert_eq!(a, before, "a refused set leaves a given value as it was");
    assert!(a.given("flicker") && a.num("flicker") == 0.4);
    for x in [0.0, 0.29, 0.51, 0.6] {
        narrowed_refusal(&a.set(&f, "flicker", &Json::from(x)).unwrap_err(), x, &format!("flicker {x} set last"));
    }
    for x in [0.3, 0.45, 0.5] {
        a.set(&f, "flicker", &Json::from(x)).unwrap();
    }
    // With the choice off the static range holds.
    a.set(&f, "plane", &Json::from(false)).unwrap();
    for x in [0.0, 0.29, 0.51, 0.6] {
        a.set(&f, "flicker", &Json::from(x)).unwrap();
    }
    // `Args::parse` sets every key and judges once: the order of the keys never decides.
    for (json, ok) in [(r#"{"plane": true, "flicker": 0.4}"#, true), (r#"{"flicker": 0.4, "plane": true}"#, true), (r#"{"plane": true, "flicker": 0.55}"#, false), (r#"{"flicker": 0.55, "plane": true}"#, false)] {
        let r = Args::parse(&f, Some(&Json::parse(json).unwrap()));
        match ok {
            true => assert_eq!(r.unwrap().num("flicker"), 0.4, "{json}"),
            false => narrowed_refusal(&r.unwrap_err(), 0.55, json),
        }
    }
    // A static refusal is still the static one.
    let err = Args::parse(&f, Some(&Json::parse(r#"{"plane": true, "flicker": 0.7}"#).unwrap())).unwrap_err();
    assert_eq!((err.code, err.field.as_str(), err.narrowed_by), ("out_of_range", "args.flicker", None));
    assert_eq!(err.message, "0.7 is outside 0..0.6 ratio", "{err}");
    // `set_all` whose third key fails its static check leaves every given value as it was.
    let mut a = Args::defaults(&f);
    a.set_all(&f, &[("plane".into(), Json::from(true)), ("flicker".into(), Json::from(0.4)), ("radius".into(), Json::from(1.0))]).unwrap();
    let before = a.clone();
    let err = a.set_all(&f, &[("radius".into(), Json::from(2.0)), ("flicker".into(), Json::from(0.45)), ("smoke".into(), Json::from(1.5))]).unwrap_err();
    assert_eq!((err.code, err.field.as_str()), ("out_of_range", "args.smoke"), "{err}");
    assert_eq!(a, before, "a refused set_all leaves the arguments as they were");
    // And one refused by a narrowing.
    let err = a.set_all(&f, &[("radius".into(), Json::from(2.0)), ("flicker".into(), Json::from(0.55))]).unwrap_err();
    narrowed_refusal(&err, 0.55, "set_all");
    assert_eq!(a, before, "a set_all refused by a narrowing leaves the arguments as they were");
}

/// The test entry's narrowing at `when: false` (`height` inside 0.5 ..= 2 while `carried` is off):
/// refused naming `carried` whichever is set last, judged with the first narrowing in one call, and
/// free with `carried` on.
#[test]
fn a_narrowing_at_when_false_is_judged_as_one_at_when_true() {
    let f = found(&NARROWED);
    // At the defaults `carried` is off, so the narrowing holds there.
    let mut a = Args::defaults(&f);
    for x in [0.3, 0.49, 2.01, 3.0] {
        height_refusal(&a.set(&f, "height", &Json::from(x)).unwrap_err(), x, &format!("height {x} with carried off"));
    }
    assert_eq!(a, Args::defaults(&f), "the refusals left the defaults");
    for x in [0.5, 1.5, 2.0] {
        a.set(&f, "height", &Json::from(x)).unwrap();
    }
    // With `carried` on the static range holds; turning it off over a height outside is refused.
    a.set(&f, "carried", &Json::from(true)).unwrap();
    a.set(&f, "height", &Json::from(2.5)).unwrap();
    let before = a.clone();
    height_refusal(&a.set(&f, "carried", &Json::from(false)).unwrap_err(), 2.5, "carried turned off last");
    assert_eq!(a, before);
    // Both narrowings in one call: each is judged, whichever comes first in the catalogue.
    for (json, ok) in [
        (r#"{"carried": false, "height": 2.5, "plane": true, "flicker": 0.4}"#, Some("height")),
        (r#"{"plane": true, "flicker": 0.55, "height": 1.5}"#, Some("flicker")),
        (r#"{"plane": true, "flicker": 0.4, "carried": true, "height": 3.0}"#, None),
        (r#"{"plane": true, "flicker": 0.4, "height": 2.0}"#, None),
    ] {
        match (Args::parse(&f, Some(&Json::parse(json).unwrap())), ok) {
            (Ok(_), None) => {}
            (Err(e), Some("height")) => height_refusal(&e, 2.5, json),
            (Err(e), Some(_)) => narrowed_refusal(&e, 0.55, json),
            (r, want) => panic!("{json}: {r:?}, want a refusal of {want:?}"),
        }
    }
}

/// An override over a project file whose `flicker` is at its static top: one that turns `plane` on
/// and brings `flicker` inside the narrowed range is accepted in both key orders, by the write's
/// check and by the compose; one that ends outside it is refused in both.
#[test]
fn an_override_over_a_project_file_is_judged_once_in_either_key_order() {
    let p = ProjectEffect::From { found: found(&NARROWED), args: Json::parse(r#"{"flicker": 0.6}"#).unwrap(), sound: None };
    for (json, ok) in [
        (r#"{"plane": true, "flicker": 0.35}"#, true),
        (r#"{"flicker": 0.35, "plane": true}"#, true),
        (r#"{"plane": true, "flicker": 0.25}"#, false),
        (r#"{"flicker": 0.25, "plane": true}"#, false),
        (r#"{"plane": true}"#, false),
    ] {
        let over = Json::parse(json).unwrap();
        let checked = p.check_args(Some(&over));
        let composed = p.compose(Some(&over), None);
        if ok {
            assert!(checked.is_ok(), "check_args {json}: {checked:?}");
            assert!(composed.is_ok(), "compose {json}: {:?}", composed.err());
        } else {
            // The code of a narrowing passes through unchanged (finding 8).
            let x = if json.contains("0.25") { 0.25 } else { 0.6 };
            for (by, err) in [("check_args", checked.unwrap_err()), ("compose", composed.err().unwrap())] {
                assert_eq!((err.code.as_str(), err.field.as_str()), ("out_of_narrowed_range", "args.flicker"), "{by} {json}: {err}");
                assert_eq!(err.message, format!("'args.flicker': {x} is outside 0.3..0.5 ratio when plane is true (0..0.6 otherwise) (allowed: 0.3..=0.5 when plane is true)"), "{by} {json}");
            }
        }
    }
}

/// `corners()` gives the narrowed ends with `plane` on and the static ends with it off.
#[test]
fn corners_take_the_narrowed_ends_when_the_choice_is_on() {
    let mut seen = std::collections::BTreeSet::new();
    let mut heights = std::collections::BTreeSet::new();
    for a in corners(&NARROWED) {
        let x = a.num("flicker");
        let want: &[f64] = if a.flag("plane") { &[0.3, 0.5] } else { &[0.0, 0.6] };
        assert!(want.contains(&x), "plane {}: flicker {x}", a.flag("plane"));
        seen.insert((a.flag("plane"), x.to_bits()));
        // `carried` stays at its default, off, where `height` takes its narrowed ends.
        assert!(!a.flag("carried") && [0.5, 2.0].contains(&a.num("height")), "height {}", a.num("height"));
        heights.insert(a.num("height").to_bits());
    }
    assert_eq!(seen.len(), 4, "every end, with plane off and on");
    assert_eq!(heights.len(), 2, "both of height's narrowed ends");
}

/// The test entry holds at its defaults, every corner, every boolean flipped at the defaults and
/// the extreme corners, inside its box and over drawn sets: every draw composes (L1).
#[test]
fn the_narrowed_test_entry_holds_at_its_corners_flips_and_draws() {
    let e = &NARROWED;
    holds(e, &Args::defaults(&found(e)), "defaults");
    let cs = corners(e);
    for a in &cs {
        holds(e, a, "corner");
    }
    // A base with `carried` on and `height` at its static top, so that flipping `carried` off
    // moves `height` to its narrowed end.
    let mut carried = Args::defaults(&found(e));
    carried.set_all(&found(e), &[("carried".into(), Json::from(true)), ("height".into(), Json::from(3.0))]).unwrap();
    let picks = [Args::defaults(&found(e)), cs[cs.len() - 2].clone(), cs[0].clone(), carried];
    let (mut moved, mut moved_height) = (0, 0);
    for base in &picks {
        for arg in args_of(e).into_iter().filter(|a| a.unit == Unit::Bool) {
            let mut a = base.clone();
            flip(e, &mut a, arg.name);
            if arg.name == "plane" {
                assert!((0.3..=0.5).contains(&a.num("flicker")), "plane flipped on: flicker {}", a.num("flicker"));
                moved += usize::from(a.num("flicker") != base.num("flicker"));
            }
            if !a.flag("carried") {
                assert!((0.5..=2.0).contains(&a.num("height")), "{} flipped, carried off: height {}", arg.name, a.num("height"));
            }
            if arg.name == "carried" {
                moved_height += usize::from(a.num("height") != base.num("height"));
            }
            holds(e, &a, arg.name);
        }
    }
    assert_eq!(moved, 4, "each flip of plane moved flicker to its narrowed end");
    assert_eq!(moved_height, 1, "the flip of carried off moved height to its narrowed end");
    let mut narrowed_on = 0;
    let mut carried_off = 0;
    for a in inside(e, 32) {
        if a.flag("plane") {
            assert!((0.3..=0.5).contains(&a.num("flicker")), "inside: flicker {}", a.num("flicker"));
            narrowed_on += 1;
        }
        if !a.flag("carried") {
            assert!((0.5..=2.0).contains(&a.num("height")), "inside: height {}", a.num("height"));
            carried_off += 1;
        }
        holds(e, &a, "inside");
    }
    assert!(narrowed_on > 0, "a draw with plane on");
    assert!(carried_off > 0, "a draw with carried off");
    let f = found(e);
    let mut rng = Rng::named(0x5EED_F1A6, e.name);
    for _ in 0..32 {
        let a = drawn(&f, &mut rng);
        if a.flag("plane") {
            assert!((0.3..=0.5).contains(&a.num("flicker")), "drawn: flicker {}", a.num("flicker"));
        }
        if !a.flag("carried") {
            assert!((0.5..=2.0).contains(&a.num("height")), "drawn: height {}", a.num("height"));
        }
        let c = compose(&f, &a, None).unwrap_or_else(|err| panic!("drawn {}: {err}", a.given_json()));
        assert!(!repaired(&c), "drawn {}: {:?}", a.given_json(), c.notes);
    }
}

/// Every narrowing, in the table and on the test entry, is a boolean choice of its entry narrowing
/// a number inside its static range, and every entry's defaults (and every alias's) stand under it.
#[test]
fn every_narrowing_is_a_choice_inside_the_static_range() {
    let words: Vec<Found> = entries().iter().map(found).chain(aliases().iter().map(|al| find(al.name).unwrap())).chain([found(&NARROWED)]).collect();
    let mut n = 0;
    for f in words {
        let all = args_of(f.entry);
        for arg in &all {
            n += usize::from(arg.narrowed.is_some());
            let faults = narrowing_faults(f.entry.name, arg, &all);
            assert!(faults.is_empty(), "{}", faults.join("\n"));
        }
        Args::defaults(&f).set_all(&f, &[]).unwrap_or_else(|err| panic!("{}: its defaults: {err}", f.name()));
    }
    assert!(n >= 2, "the test entry's narrowings are seen");
}

/// What is wrong with an argument's narrowing among its entry's arguments `all`: empty when it
/// holds (or when it has none). A boolean choice of its entry narrows a number inside its static
/// range, and a whole-number argument's narrowed ends are whole.
fn narrowing_faults(entry: &str, arg: &crate::table::Arg, all: &[crate::table::Arg]) -> Vec<String> {
    let Some(nw) = arg.narrowed else { return Vec::new() };
    let at = format!("{entry}.{}", arg.name);
    let mut out = Vec::new();
    match all.iter().find(|b| b.name == nw.by) {
        None => out.push(format!("{at}: narrowed by {}, no argument", nw.by)),
        Some(by) if !(by.unit == Unit::Bool && by.nature == crate::table::Nature::Choice) => out.push(format!("{at}: narrowed by {}, not a boolean choice", nw.by)),
        Some(_) => {}
    }
    if matches!(arg.unit, Unit::Bool | Unit::Colour) {
        out.push(format!("{at}: only a number is narrowed"));
    }
    if !(arg.min <= nw.min && nw.min <= nw.max && nw.max <= arg.max) {
        out.push(format!("{at}: {}..{} is not inside {}..{}", nw.min, nw.max, arg.min, arg.max));
    }
    if arg.integer && (specula_core::dmath::fract_f64(nw.min) != 0.0 || specula_core::dmath::fract_f64(nw.max) != 0.0) {
        out.push(format!("{at}: a whole-number argument narrowed to {}..{}, ends that are not whole", nw.min, nw.max));
    }
    out
}

/// Each way a narrowing can be wrong, on an argument made so (the seeds of the narrowing check,
/// held for good; finding 6 of L1's review: a count narrowed to 1.5).
#[test]
fn the_narrowing_check_refuses_each_fault() {
    use crate::table::Arg;
    let all = args_of(&NARROWED);
    let height = NARROWED_ARGS[1];
    assert!(narrowing_faults("narrowed_fire", &height, &all).is_empty());
    let count = Arg { name: "strands", unit: Unit::Count, integer: true, min: 0.0, max: 8.0, default: crate::table::Default::Num(2.0), narrowed: None, ..height };
    let narrowed = |min: f64, max: f64, by: &'static str| crate::table::Narrowed { by, min, max, ..HEIGHT_NARROWED };
    assert!(narrowing_faults("narrowed_fire", &Arg { narrowed: Some(narrowed(1.0, 3.0, "carried")), ..count }, &all).is_empty());
    let faulty = [
        Arg { narrowed: Some(narrowed(1.5, 3.0, "carried")), ..count },
        Arg { narrowed: Some(narrowed(1.0, 2.5, "carried")), ..count },
        Arg { narrowed: Some(narrowed(0.2, 2.0, "carried")), ..height },
        Arg { narrowed: Some(narrowed(0.5, 3.5, "carried")), ..height },
        Arg { narrowed: Some(narrowed(1.0, 0.5, "carried")), ..height },
        Arg { narrowed: Some(narrowed(0.5, 2.0, "no_such_choice")), ..height },
        Arg { narrowed: Some(narrowed(0.5, 2.0, "smoke")), ..height },
        Arg { unit: Unit::Colour, ..height },
    ];
    for a in faulty {
        assert!(!narrowing_faults("narrowed_fire", &a, &all).is_empty(), "{a:?} passed");
    }
}

/// The measure's kinds L1 builds (EFFECTUS.md 1(c)): `At` prints each point with both units and
/// refuses a ninth point; `Class` refuses a word outside its list; `Colour` prints `#rrggbb`.
#[test]
fn a_measures_value_prints_and_refuses_as_the_schema_says() {
    use crate::table::{MeasureValue, MAX_MEASURE_POINTS};
    let points: Vec<(f64, f64)> = (1..=8).map(|i| (f64::from(i) * 100.0, f64::from(i) * 100.0 / 343.0)).collect();
    assert_eq!(MAX_MEASURE_POINTS, 8);
    let at = MeasureValue::at("d", Unit::Metres, &points).unwrap();
    let j = at.to_json(Unit::Seconds).unwrap();
    assert_eq!(j.get("at").and_then(Json::as_str), Some("d"));
    let ps = j.get("points").and_then(Json::as_array).unwrap();
    assert_eq!(ps.len(), 8);
    for (p, (x, y)) in ps.iter().zip(&points) {
        assert_eq!(p.get("param").and_then(Json::as_f64), Some(*x), "{p}");
        assert_eq!(p.get("param_unit").and_then(Json::as_str), Some("m"), "{p}");
        assert_eq!(p.get("value").and_then(Json::as_f64), Some(*y), "{p}");
        assert_eq!(p.get("unit").and_then(Json::as_str), Some("s"), "{p}");
    }
    let mut nine = points.clone();
    nine.push((900.0, 900.0 / 343.0));
    let err = MeasureValue::at("d", Unit::Metres, &nine).unwrap_err();
    assert_eq!((err.code, err.field.as_str()), ("too_many_points", "points"), "{err}");
    assert_eq!(MeasureValue::at("d", Unit::Metres, &[]).unwrap_err().code, "no_points");
    // A point that is not finite, in its value or its parameter, wherever it is (finding 2).
    for (pts, at) in [(&[(1.0, f64::NAN)][..], "points[0]"), (&[(f64::NAN, 1.0)][..], "points[0]"), (&[(1.0, 1.0), (f64::INFINITY, 2.0)][..], "points[1]"), (&[(1.0, 1.0), (2.0, f64::NEG_INFINITY)][..], "points[1]")] {
        let err = MeasureValue::at("d", Unit::Metres, pts).unwrap_err();
        assert_eq!((err.code, err.field.as_str()), ("not_finite", at), "{pts:?}: {err}");
    }
    let err = MeasureValue::At { param: "d", param_unit: Unit::Metres, points: nine.clone() }.check().unwrap_err();
    assert_eq!(err.code, "too_many_points", "a literal is refused by check: {err}");
    // Parameters that do not strictly increase, an empty parameter, a parameter unit that is not
    // physical (finding 3).
    for (pts, at) in [(&[(2.0, 1.0), (1.0, 2.0)][..], "points[1]"), (&[(1.0, 1.0), (2.0, 1.0), (2.0, 3.0)][..], "points[2]")] {
        let err = MeasureValue::at("d", Unit::Metres, pts).unwrap_err();
        assert_eq!((err.code, err.field.as_str()), ("params_not_increasing", at), "{pts:?}: {err}");
    }
    let err = MeasureValue::at("", Unit::Metres, &points).unwrap_err();
    assert_eq!((err.code, err.field.as_str()), ("empty_param", "param"), "{err}");
    for u in Unit::ALL {
        let r = MeasureValue::at("d", u, &points);
        if Unit::PHYSICAL.contains(&u) {
            assert!(r.is_ok(), "{}: {r:?}", u.name());
        } else {
            let err = r.unwrap_err();
            assert_eq!((err.code, err.field.as_str()), ("param_unit_not_physical", "param_unit"), "{}: {err}", u.name());
        }
    }
    // `to_json` checks before it prints: a literal the constructors would refuse is not printed.
    let nan = MeasureValue::At { param: "d", param_unit: Unit::Metres, points: vec![(f64::NAN, 1.0)] };
    assert_eq!(nan.to_json(Unit::Seconds).unwrap_err().code, "not_finite");
    assert_eq!(MeasureValue::At { param: "d", param_unit: Unit::Metres, points: nine }.to_json(Unit::Seconds).unwrap_err().code, "too_many_points");
    // An `At` takes a physical unit for its value, and nothing else.
    for u in Unit::ALL {
        let r = at.to_json(u);
        if Unit::PHYSICAL.contains(&u) {
            assert!(r.is_ok(), "{}: {r:?}", u.name());
        } else {
            let err = r.unwrap_err();
            assert_eq!((err.code, err.field.as_str()), ("wrong_unit", "unit"), "{}: {err}", u.name());
        }
    }

    const KINDS: &[&str] = &["cloud_to_ground", "intracloud", "arc"];
    let c = MeasureValue::class("intracloud", KINDS).unwrap();
    assert_eq!(c.to_json(Unit::Class).unwrap().to_string(), r#"{"is":"intracloud","of":["cloud_to_ground","intracloud","arc"]}"#);
    for u in Unit::ALL.into_iter().filter(|u| *u != Unit::Class) {
        let err = c.to_json(u).unwrap_err();
        assert_eq!((err.code, err.field.as_str()), ("wrong_unit", "unit"), "{}: {err}", u.name());
    }
    let err = MeasureValue::class("arc", &["arc", "intracloud", "arc"]).unwrap_err();
    assert_eq!((err.code, err.field.as_str()), ("repeated_class_word", "of"), "{err}");
    // A literal outside its list is refused by `to_json`, not printed.
    assert_eq!(MeasureValue::Class { is: "ball", of: KINDS }.to_json(Unit::Class).unwrap_err().code, "not_in_class");
    let err = MeasureValue::class("ball", KINDS).unwrap_err();
    assert_eq!((err.code, err.field.as_str()), ("not_in_class", "is"), "{err}");
    assert!(err.message.contains("'ball'"), "{err}");
    assert_eq!(MeasureValue::class("arc", &[]).unwrap_err().code, "empty_class");

    for (rgb, want) in [([0xa2, 0xbb, 0xff], "#a2bbff"), ([0x00, 0x01, 0xff], "#0001ff"), ([0xc1, 0xd1, 0x0f], "#c1d10f")] {
        assert_eq!(MeasureValue::Colour(rgb).to_json(Unit::Colour).unwrap().as_str(), Some(want));
    }
    for u in Unit::ALL.into_iter().filter(|u| *u != Unit::Colour) {
        let err = MeasureValue::Colour([0xa2, 0xbb, 0xff]).to_json(u).unwrap_err();
        assert_eq!((err.code, err.field.as_str()), ("wrong_unit", "unit"), "{}: {err}", u.name());
    }
}

// ---------------------------------------------------------------------------------------------
// The fire's mend (F1, 2026-12-11; EFFECTUS.md 2.1, "The fire's mend, as built"): `size` narrowed
// to 0.1 ..= 6 while `light` is off, a measured limit, and no fire's composition moved by it.

/// The five unlit sets of the first measurement that flashed (4 to 7 Hz on the analytic rule at
/// `size` 10, repaired by the composer), each as given.
const UNLIT_FLASHING: [&str; 5] = [
    r#"{"radius":0.03,"size":10,"height":1,"intensity":0.7,"light":false,"smoke":0,"embers":1,"flicker":0.4}"#,
    r#"{"radius":0.03,"size":10,"height":1,"intensity":1,"light":false,"smoke":0,"embers":1,"flicker":0.4}"#,
    r#"{"radius":0.03,"size":10,"height":1.465,"intensity":0.42,"light":false,"smoke":0,"embers":1,"flicker":0.4}"#,
    r#"{"radius":0.03,"size":10,"height":1.465,"intensity":0.7,"light":false,"smoke":0,"embers":1,"flicker":0.4}"#,
    r#"{"radius":0.03,"size":10,"height":1.465,"intensity":0.42,"light":false,"smoke":0.76,"embers":1,"flicker":0.4}"#,
];

/// Each of the five is refused before it is composed, naming `light`: the code of a narrowing, the
/// choice as data, the narrowed range allowed. (Without the narrowing they compose, and the
/// composer repairs them: the failure says so.)
#[test]
fn an_unlit_fire_past_size_6_is_refused_naming_light() {
    let f = find("fire").unwrap();
    for s in UNLIT_FLASHING {
        match Args::parse(&f, Some(&Json::parse(s).unwrap())) {
            Ok(a) => {
                let c = compose(&f, &a, None).unwrap();
                panic!("{s}: accepted, and composed with the notes {:?}", c.notes);
            }
            Err(err) => {
                assert_eq!((err.code, err.field.as_str(), err.narrowed_by), ("out_of_narrowed_range", "args.size", Some("light")), "{s}: {err}");
                assert_eq!(err.allowed.as_deref(), Some("0.1..=6 when light is false"), "{s}: {err}");
                assert_eq!(err.message, "10 is outside 0.1..6 ratio when light is false (0.1..10 otherwise)", "{s}");
            }
        }
    }
    // Every alias of fire takes the same narrowing.
    for w in ["torch", "campfire", "bonfire", "brazier"] {
        let f = find(w).unwrap();
        let err = Args::parse(&f, Some(&Json::parse(r#"{"light":false,"size":6.5}"#).unwrap())).unwrap_err();
        assert_eq!((err.code, err.narrowed_by), ("out_of_narrowed_range", Some("light")), "{w}: {err}");
        Args::parse(&f, Some(&Json::parse(r#"{"light":false,"size":6}"#).unwrap())).unwrap_or_else(|e| panic!("{w}: {e}"));
    }
}

/// The same fires with the light on take `size` 10, and compose unrepaired (the narrowing holds
/// only while the light is off).
#[test]
fn the_same_fire_with_its_light_on_takes_size_10() {
    let f = find("fire").unwrap();
    for s in UNLIT_FLASHING {
        for lit in [s.replace(r#""light":false"#, r#""light":true"#), s.replace(r#","light":false"#, "")] {
            let a = Args::parse(&f, Some(&Json::parse(&lit).unwrap())).unwrap_or_else(|e| panic!("{lit}: {e}"));
            let c = compose(&f, &a, None).unwrap();
            assert!(!repaired(&c), "{lit}: {:?}", c.notes);
        }
    }
}

/// Fire's arguments inside its declared ranges, light off and on: every corner of its seven
/// numbers (`size` to its narrowed top with the light off), and the middles where the measurement
/// found the tongues worst (radius 0.03 at the top of `size`, with the heights, intensities,
/// smokes, embers and flickers of the five sets above and of the three grids' worst sets: height
/// 1.35 or 1.5, intensity 0.7 to 0.85, flicker 0 or 0.5), each read on the analytic rule at most
/// 3 a second with no repair.
#[test]
fn every_corner_and_middle_of_the_fire_reads_at_most_3_hz_unrepaired() {
    let f = find("fire").unwrap();
    let fire = f.entry;
    let nums: Vec<crate::table::Arg> = args_of(fire).into_iter().filter(|a| !matches!(a.unit, Unit::Bool | Unit::Colour) && !matches!(a.name, "seed" | "volume" | "duration")).collect();
    assert_eq!(nums.len(), 7, "fire's numbers");
    let mut sets: Vec<Vec<(String, Json)>> = Vec::new();
    for light in [false, true] {
        let flag = |name: &str| if name == "light" { light } else { Args::defaults(&f).flag(name) };
        for bits in 0u32..(1 << nums.len()) {
            let mut p: Vec<(String, Json)> = nums
                .iter()
                .enumerate()
                .map(|(i, n)| {
                    let (lo, hi) = range_in(n, flag);
                    (n.name.to_owned(), Json::from(if bits >> i & 1 == 1 { hi } else { lo }))
                })
                .collect();
            p.push(("light".into(), Json::from(light)));
            sets.push(p);
        }
        let top = range_in(nums.iter().find(|n| n.name == "size").unwrap(), flag).1;
        for h in [1.0, 1.35, 1.465, 1.5] {
            for i in [0.42, 0.7, 0.8, 0.85, 1.0] {
                for smoke in [0.0, 0.76] {
                    for embers in [0.0, 1.0] {
                        for flicker in [0.0, 0.22, 0.4, 0.5] {
                            let p = [("radius", 0.03), ("size", top), ("height", h), ("intensity", i), ("smoke", smoke), ("embers", embers), ("flicker", flicker)];
                            let mut p: Vec<(String, Json)> = p.iter().map(|(k, v)| ((*k).to_owned(), Json::from(*v))).collect();
                            p.push(("light".into(), Json::from(light)));
                            sets.push(p);
                        }
                    }
                }
            }
        }
    }
    assert_eq!(sets.len(), 2 * (128 + 320));
    let mut worst = 0.0f32;
    for p in &sets {
        let mut a = Args::defaults(&f);
        a.set_all(&f, p).unwrap_or_else(|e| panic!("{p:?}: {e}"));
        let c = compose(&f, &a, None).unwrap();
        assert!(!repaired(&c), "{}: repaired against flashing: {:?}", a.given_json(), c.notes);
        let hz = specula_scintilla::flash::flash(&c.effect, &Params::default()).hz;
        assert!(hz <= 3.0, "{}: {hz} Hz on the analytic rule", a.given_json());
        worst = worst.max(hz);
    }
    assert!(worst <= 3.0);
}

/// One composition, written out whole, as the dump before the mend was (F1, 2026-12-11).
fn written(word: &str, given: &str, c: &crate::Composite) -> String {
    let sound = c.sound.as_ref().map_or(String::new(), |s| match &s.part {
        SoundPart::Recipe(r) => r.to_string(),
        SoundPart::Named(n) => n.clone(),
    });
    format!(
        "{word} {given}\n effect {}\n decal {}\n sound {sound}\n shake {:?}\n behaviour {:?}\n notes {:?}\n",
        c.effect.to_json(),
        c.decal.as_ref().map_or(String::new(), |d| d.to_json().to_string()),
        c.shake,
        c.behaviour,
        c.notes
    )
}

/// Twenty sets of fire's arguments inside the narrowed range (light off at `size` 0.1 to 3, light on
/// up to 10), colours, flags and a duration among them.
const INSIDE_THE_NARROWING: [&str; 20] = [
    r##"{"light":false}"##,
    r##"{"light":false,"size":0.1}"##,
    r##"{"light":false,"size":1,"radius":0.03,"height":1.465,"intensity":0.42}"##,
    r##"{"light":false,"size":2,"radius":0.03,"height":1,"intensity":1,"embers":1,"flicker":0.4}"##,
    r##"{"light":false,"size":3,"radius":0.03,"height":1.465,"intensity":0.7,"smoke":0.76,"embers":1,"flicker":0.4}"##,
    r##"{"light":false,"size":3,"radius":5,"height":3,"intensity":4,"smoke":1,"embers":1,"flicker":0.6}"##,
    r##"{"light":false,"size":2.5,"radius":1.6,"smoke":0.4,"embers":0.6,"spread":true}"##,
    r##"{"light":false,"size":0.5,"radius":0.08,"height":1.2,"carried":true}"##,
    r##"{"light":false,"size":1.5,"radius":0.35,"smoke":0.3,"embers":0.3,"plane":true}"##,
    r##"{"light":false,"size":3,"radius":0.16,"height":0.3,"intensity":0,"flicker":0}"##,
    r##"{"light":false,"size":2,"radius":2.5,"height":2,"intensity":2,"smoke":0.5,"embers":0.5,"flicker":0.3,"sound":false}"##,
    r##"{"light":false,"size":1,"core":"#ff0000","flame":"#00ff00"}"##,
    r##"{"light":false,"size":3,"radius":0.05,"height":1.465,"intensity":1,"embers":1,"flicker":0.4,"spread":true,"carried":true,"plane":true}"##,
    r##"{"light":true,"size":10,"radius":0.03,"height":1.465,"intensity":0.42}"##,
    r##"{"light":true,"size":10,"radius":5,"height":3,"intensity":4,"smoke":1,"embers":1,"flicker":0.6}"##,
    r##"{"light":true,"size":7,"radius":0.03,"height":1,"intensity":1,"embers":1,"flicker":0.4}"##,
    r##"{"light":true,"size":0.1,"radius":0.03}"##,
    r##"{"light":true,"size":4,"radius":0.16,"volume":-40,"duration":30}"##,
    r##"{"light":true,"size":5,"radius":1,"smoke":0.76,"seed":19374080}"##,
    r##"{"light":false,"size":2,"radius":0.5,"duration":3266,"seed":7}"##,
];

/// The narrowing moves no composition: the default fire, each alias of it and the twenty sets
/// above compose byte for byte as before it (the dump at `d7542422`, hashed).
#[test]
fn the_narrowing_moves_no_fires_composition() {
    let mut out = String::new();
    for w in ["fire", "torch", "campfire", "bonfire", "brazier"] {
        let f = find(w).unwrap();
        out.push_str(&written(w, "{}", &compose(&f, &Args::defaults(&f), None).unwrap()));
    }
    let f = find("fire").unwrap();
    for s in INSIDE_THE_NARROWING {
        let a = Args::parse(&f, Some(&Json::parse(s).unwrap())).unwrap_or_else(|e| panic!("{s}: {e}"));
        out.push_str(&written("fire", s, &compose(&f, &a, None).unwrap()));
    }
    let mut h = specula_core::hash::StableHasher::with_seed(0xF1);
    h.write_str(&out);
    let got = h.finish();
    assert_eq!(got, BEFORE_THE_NARROWING, "a fire's composition moved: {got:#018x}");
}

/// The hash of those compositions at `d7542422`, before the narrowing.
const BEFORE_THE_NARROWING: u64 = 0x4fa0_a67f_d38c_d659;

/// Fire's `size` line in `effectus_get` and `effectus_list` carries its narrowed range after its
/// static one (1(e)), and `full` its reason.
#[test]
fn fires_size_line_carries_its_narrowed_range() {
    let size = args_of(crate::table::entry("fire").unwrap()).into_iter().find(|a| a.name == "size").unwrap();
    assert_eq!(catalogue::arg_line(&size), "size ratio 1 (0.1..10; 0.1..6 when light is false) look own");
    let words = catalogue::arg_sources(&size);
    assert!(words.get("narrowed_from").and_then(Json::as_str).is_some_and(|s| s.contains("for a larger fire give radius")), "{words}");
    // An argument with no narrowing prints as before.
    assert_eq!(catalogue::arg_line(&crate::table::SIZE), "size ratio 1 (0.1..10) look own");
    // The row of fire lists `size` once, where the common `size` stands (after the colour roles).
    let names: Vec<&str> = args_of(crate::table::entry("fire").unwrap()).iter().map(|a| a.name).collect();
    assert_eq!(names.iter().filter(|n| **n == "size").count(), 1, "{names:?}");
    assert_eq!(names.iter().position(|n| *n == "size"), names.iter().position(|n| *n == "soot").map(|k| k + 1), "{names:?}");
}
