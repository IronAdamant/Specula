use super::*;
use specula_core::Json;

fn effect(text: &str) -> Effect {
    Effect::parse_unchecked(&Json::parse(text).unwrap()).unwrap()
}

fn check(text: &str) -> Measured {
    measure(&effect(text), &Params::default())
}

/// One stroke a second, white, bright, additive: the review's beams (scin-review1.md).
fn beam(jag: f32, branches: u32, reshape: f32, extra: &str) -> String {
    format!(
        r##"{{"bursts": [{{"count": 1, "cycles": 0, "interval": 1}}], "lifetime": 1, "size": 0.3, "color": "#ffffff", "emissive": 6, "texture": "soft", "blend": "additive"{extra},
            "beam": {{"segments": 16, "jag": {jag}, "branches": {branches}, "branch_length": 1, "reshape": {reshape}}}}}"##
    )
}

#[test]
fn the_reviews_flashing_effects_are_refused() {
    // 1: a straight beam whose eight branches jump at every reshape (the watch: 8 flashes over 35%).
    let zap = format!(r#"{{"emitters": [{}]}}"#, beam(0.0, 8, 30.0, ""));
    let m = check(&zap);
    assert!(m.over && m.area >= crate::vigil::AREA, "zap: {m:?}");
    let all = measure_with(&effect(&zap), &Params::default(), &Options { stop_at_failure: false, ..Options::default() });
    assert!(all.area > 0.2, "zap, every frame: {all:?}");
    // 2: two emitters on different paths, each at 6 shapes a second.
    let two = format!(r#"{{"emitters": [{}, {}]}}"#, beam(0.6, 8, 6.0, ""), beam(0.6, 8, 6.0, r#", "delay": 0.08"#));
    assert!(check(&two).over, "two");
    // 3: a beam at 6 shapes a second whose alpha pulses twice a second.
    let pulse = format!(r#"{{"emitters": [{}]}}"#, beam(0.6, 8, 6.0, r#", "alpha": [[0, 1], [0.25, 0.1], [0.5, 1], [0.75, 0.1], [1, 1]]"#));
    assert!(check(&pulse).over, "pulse");
    // 3b: the same beam beside a pop three times a second.
    let pop = r##"{"bursts": [{"count": 1, "cycles": 0, "interval": 0.3334}], "lifetime": 0.1, "size": 3, "color": "#ffffff", "emissive": 1, "texture": "soft", "blend": "additive"}"##;
    let beside = format!(r#"{{"emitters": [{}, {pop}]}}"#, beam(0.6, 8, 6.0, ""));
    let m = check(&beside);
    assert!(m.over, "beside: {m:?}");
    // A control: one jagged emitter at 2 shapes a second passes. (At 6 the review's probe
    // measured 1.6% of the view failing; this check, which widens what is thin and draws at the
    // brighter of two display curves, finds 2.9% and refuses it: stricter, never looser.)
    let one = format!(r#"{{"emitters": [{}]}}"#, beam(0.6, 8, 2.0, ""));
    let m = check(&one);
    assert!(m.ok(), "one: {m:?}");
}

#[test]
fn a_strobe_fails_and_a_steady_glow_passes() {
    let strobe = r##"{"emitters": [{"bursts": [{"count": 1, "cycles": 0, "interval": 0.2}], "lifetime": 0.05, "size": 2, "emissive": 6, "color": "#ffffff", "alpha": [[0, 1], [1, 1]]}]}"##;
    let m = check(strobe);
    assert!(m.over && m.flashes > 3, "{m:?}");
    let steady = r##"{"emitters": [{"rate": 40, "lifetime": 1, "size": 0.4, "emissive": 2, "color": "#ffcc88", "alpha": [[0, 0], [0.3, 1], [1, 0]]}]}"##;
    let m = check(steady);
    assert!(m.ok(), "{m:?}");
    // Red: a saturated red strobe slower than any general flash still fails on red.
    let red = r##"{"emitters": [{"bursts": [{"count": 1, "cycles": 0, "interval": 0.2}], "lifetime": 0.1, "size": 3, "emissive": 1, "color": "#ff0000", "blend": "alpha", "alpha": [[0, 1], [1, 1]]}]}"##;
    let m = check(red);
    assert!(m.over && m.red_flashes > 3, "{m:?}");
}

#[test]
fn every_built_in_effect_passes() {
    for (name, e) in crate::library::builtins() {
        let m = measure(e, &Params::default());
        assert!(m.ok(), "{name}: {m:?}");
    }
}

#[test]
fn the_same_effect_measures_the_same() {
    let text = format!(r#"{{"emitters": [{}]}}"#, beam(0.4, 3, 4.0, ""));
    assert_eq!(check(&text), check(&text));
}

#[test]
fn windows_see_late_starts_and_ends() {
    let e = effect(r#"{"emitters": [{"rate": 4, "lifetime": 1, "delay": 5, "duration": 2}, {"bursts": [{"time": 9, "count": 3}], "lifetime": 0.5}]}"#);
    let w = windows(&e, &Params::default());
    let covers = |t: f64| w.iter().any(|(a, b)| (*a..*b).contains(&t));
    for t in [0.1, 5.1, 6.6, 7.6, 9.1] {
        assert!(covers(t), "{t}: {w:?}");
    }
    assert!(w.iter().map(|(a, b)| b - a).sum::<f64>() <= MAX_SECONDS);
}

#[test]
fn a_late_strobe_is_found() {
    // Quiet for 6 s, then a strobe for a second.
    let text = r##"{"emitters": [{"rate": 2, "lifetime": 0.5, "size": 0.2}, {"delay": 6, "bursts": [{"count": 1, "cycles": 5, "interval": 0.2}], "lifetime": 0.05, "size": 3, "emissive": 4}]}"##;
    assert!(check(text).over);
}

/// Random effects weighted to the dangerous ones (beams straight and jagged, with and without
/// branches, pops, pulsing alphas, saturated red, flat rings, the plane variant, several
/// emitters), from a seed.
fn random_effect(seed: u64) -> String {
    let mut s = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let mut f = move || {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        (s >> 40) as f32 / (1u64 << 24) as f32
    };
    let r3 = |v: f32| dmath::round(v * 1000.0) / 1000.0;
    let n = 1 + (f() * 3.0) as usize;
    let mut ems = Vec::new();
    for k in 0..n {
        let colour = ["#ffffff", "#ff1010", "#bfe6ff", "#fa0d71"][(f() * 4.0) as usize];
        let alpha = if f() < 0.3 { "[[0, 1], [0.25, 0.1], [0.5, 1], [0.75, 0.1], [1, 1]]" } else { "[[0, 0], [0.2, 1], [1, 0]]" };
        let blend = if f() < 0.7 { "additive" } else { "alpha" };
        let delay = r3(f() * 0.5);
        ems.push(match (f() * 4.0) as usize {
            0 | 1 => format!(
                r#"{{"name": "e{k}", "delay": {delay}, "bursts": [{{"count": 1, "cycles": 0, "interval": {}}}], "lifetime": {}, "size": {}, "color": "{colour}", "emissive": {}, "alpha": {alpha}, "blend": "{blend}", "beam": {{"segments": {}, "jag": {}, "branches": {}, "branch_length": {}, "reshape": {}}}}}"#,
                r3(0.3 + f() * 1.5),
                r3(0.1 + f() * 1.5),
                r3(0.005 + f() * 0.3),
                r3(0.3 + f() * 5.0),
                4 + (f() * 60.0) as u32,
                if f() < 0.25 { 0.0 } else { r3(f() * 0.6) },
                (f() * 9.0) as u32,
                r3(0.1 + f() * 0.9),
                if f() < 0.3 { 0.0 } else { r3(f() * 30.0) }
            ),
            2 => format!(
                r#"{{"name": "e{k}", "delay": {delay}, "bursts": [{{"count": {}, "cycles": 0, "interval": {}}}], "lifetime": {}, "size": {}, "color": "{colour}", "emissive": {}, "alpha": {alpha}, "blend": "{blend}"}}"#,
                1 + (f() * 3.0) as u32,
                r3(0.12 + f()),
                r3(0.03 + f() * 0.4),
                r3(0.3 + f() * 2.7),
                r3(0.3 + f() * 4.0)
            ),
            _ => format!(
                r#"{{"name": "e{k}", "delay": {delay}, "bursts": [{{"count": 1, "cycles": 0, "interval": {}}}], "lifetime": {}, "size": [[0, 0.2], [1, {}]], "color": "{colour}", "emissive": {}, "alpha": {alpha}, "texture": "ring", "blend": "additive", {}}}"#,
                r3(0.2 + f() * 1.3),
                r3(0.1 + f() * 0.9),
                r3(1.0 + f() * 5.0),
                r3(0.3 + f() * 4.0),
                if f() < 0.5 { r#""facing": "up""# } else { r#""plane": true"# }
            ),
        });
    }
    format!(r#"{{"emitters": [{}]}}"#, ems.join(", "))
}

/// The check's coarse grid is never looser than the watch's own resolution (2-pixel texels,
/// nothing widened) on the same drawing: a sample here; `coarse_never_looser_many` runs 400.
#[test]
fn the_coarse_grid_is_never_looser_than_the_watchs_own() {
    coarse_against_fine(0..6);
}

#[test]
#[ignore = "minutes: 400 random effects at the watch's own resolution"]
fn coarse_never_looser_many() {
    coarse_against_fine(0..400);
}

fn coarse_against_fine(seeds: std::ops::Range<u64>) {
    let fine = Options { texel: 2, widen: false, stop_at_failure: false, seeds: 1, max_work: u64::MAX, ..Options::default() };
    let coarse = Options { stop_at_failure: false, seeds: 1, ..Options::default() };
    let (mut both, mut stricter) = (0, 0);
    for seed in seeds {
        let text = random_effect(seed);
        let e = effect(&text);
        let c = measure_with(&e, &Params::default(), &coarse);
        if c.unverified.is_some() {
            continue;
        }
        let f = measure_with(&e, &Params::default(), &fine);
        assert!(c.over || !f.over, "seed {seed}: the coarse grid passed what the watch's own resolution fails ({c:?} / {f:?}): {text}");
        both += usize::from(c.over == f.over);
        stricter += usize::from(c.over && !f.over);
    }
    assert!(both > 0, "{both} agreed, {stricter} stricter");
}
