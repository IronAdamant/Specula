use super::*;
use specula_core::Json;

fn effect(text: &str) -> Effect {
    Effect::parse_unchecked(&Json::parse(text).unwrap()).unwrap()
}

/// The check as it draws and scores, under the ceiling it had until 2026-11-27 (300 million):
/// what these tests hold is the drawing; the ceiling itself is held by
/// `an_effect_over_the_ceiling_is_refused_with_its_estimate` (a beam of one stroke a second is
/// estimated at about 60 million, over today's 55).
fn check(text: &str) -> Measured {
    measure_with(&effect(text), &Params::default(), &DRAWN)
}

const DRAWN: Options = Options { texel: TEXEL, fps: FPS, seeds: SEEDS, widen: true, stop_at_failure: true, max_work: 300_000_000, fill_cap: MAX_FILL };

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
    let all = measure_with(&effect(&zap), &Params::default(), &Options { stop_at_failure: false, ..DRAWN });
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
    // The ceiling the comparison was first run under (MAX_WORK was 300 million until
    // 2026-11-27): the grid is compared on the same effects, whatever the ceiling now is.
    let coarse = Options { stop_at_failure: false, seeds: 1, max_work: 300_000_000, ..Options::default() };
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

/// A strobe that only darkens: black, alpha-blended, over the whole view four or five times a
/// second. Over black it shows nothing; over white it fails. Dropping the white background
/// passes it (the particle lane's second review: a seeded fault no test killed).
#[test]
fn a_strobe_that_only_darkens_is_refused_over_white() {
    let dark = r##"{"emitters": [{"bursts": [{"count": 1, "cycles": 0, "interval": 0.22}], "lifetime": 0.06, "size": 8, "color": "#000000", "blend": "alpha", "alpha": [[0, 1], [1, 1]]}]}"##;
    let m = check(dark);
    assert!(m.over && m.background.starts_with("white"), "{m:?}");
}

/// A grey strobe that only the ACES curve lifts over the watch's threshold: under it a linear
/// 0.0976 shows at 0.12, as it is at under 0.1 (no transition). Dropping the ACES layer passes it
/// (a seeded fault no test killed).
#[test]
fn a_strobe_only_the_aces_curve_shows_is_refused() {
    let grey = r##"{"emitters": [{"bursts": [{"count": 1, "cycles": 0, "interval": 0.22}], "lifetime": 0.06, "size": 12, "color": "#585858", "blend": "additive", "alpha": [[0, 1], [1, 1]]}]}"##;
    let m = check(grey);
    assert!(m.over && !m.background.contains("not tone-mapped"), "{m:?}");
}

/// A beam is drawn with two seeds at each placement (its path is where its randomness shows):
/// twice the frames of one seed. Dropping the second seed halves them (a seeded fault no test
/// killed; an effect refused only at its second seed is not known, so the frames are counted).
#[test]
fn a_beam_is_drawn_with_two_seeds() {
    let calm = effect(&format!(r#"{{"emitters": [{}]}}"#, beam(0.2, 0, 1.0, "")));
    let two = measure_with(&calm, &Params::default(), &Options { max_work: DRAWN.max_work, ..Options::default() });
    let one = measure_with(&calm, &Params::default(), &Options { seeds: 1, max_work: DRAWN.max_work, ..Options::default() });
    assert!(two.ok() && one.ok(), "{two:?}");
    assert_eq!(SEEDS, 2);
    assert_eq!(two.frames, 2 * one.frames, "{two:?} / {one:?}");
}

/// The particle lane's own set for the estimate: the built-ins, random effects weighted to the
/// dangerous ones, the review's beams (one stroke a second, plain, jagged, branched, reshaped)
/// and one that fills the view to the fill cap in every frame.
fn estimate_corpus(randoms: u64) -> Vec<(String, Effect)> {
    let mut corpus: Vec<(String, Effect)> = crate::library::builtins().iter().map(|(n, e)| ((*n).to_owned(), (**e).clone())).collect();
    corpus.extend((0..randoms).map(|s| (format!("random {s}"), effect(&random_effect(s)))));
    for (jag, branches, reshape) in [(0.0, 0, 0.0), (0.2, 0, 1.0), (0.6, 8, 2.0), (0.6, 8, 6.0), (0.0, 8, 30.0), (0.4, 3, 4.0)] {
        corpus.push((format!("beam jag {jag} branches {branches} reshape {reshape}"), effect(&format!(r#"{{"emitters": [{}]}}"#, beam(jag, branches, reshape, "")))));
    }
    let full = r##"{"emitters": [{"rate": 30, "lifetime": 1, "size": 24, "color": "#101010", "blend": "additive", "alpha": [[0, 0.05], [1, 0.05]]}]}"##;
    corpus.push(("full".to_owned(), effect(full)));
    corpus
}


/// The estimate is never under the work done (what makes `MAX_WORK` a ceiling said before the
/// work), and within [`ESTIMATE_FACTOR`] of it (an estimate that charged every frame the full fill
/// cap was 25 times a thin beam's work, and refused it): over the particle lane's set, and the
/// effects library's corners in `specula-effectus`. A halved estimate fails here on the full view.
#[test]
fn the_estimate_bounds_the_work() {
    let all = Options { stop_at_failure: false, max_work: u64::MAX, ..Options::default() };
    let (mut worst, mut worst_small) = ((0.0f64, String::new()), (0.0f64, String::new()));
    let mut least = f64::MAX;
    for (name, e) in &estimate_corpus(24) {
        let m = measure_with(e, &Params::default(), &all);
        assert!(m.unverified.is_none(), "{name}: {m:?}");
        assert!(m.work <= m.estimate, "{name}: work {} over its estimate {}", m.work, m.estimate);
        let f = m.estimate as f64 / m.work.max(1) as f64;
        least = least.min(f);
        let w = if m.work >= MAX_WORK / 10 { &mut worst } else { &mut worst_small };
        if f > w.0 {
            *w = (f, name.clone());
        }
    }
    assert!(worst.0 <= ESTIMATE_FACTOR && worst_small.0 <= ESTIMATE_FACTOR_SMALL, "the estimate is {:.2} times the work of {} and {:.2} times that of {} (least {least:.2})", worst.0, worst.1, worst_small.0, worst_small.1);
}

/// What one particle writes is at most what the estimate may charge it, its emitter's rect on the
/// canvas ([`most_texels`], 2026-12-11): every particle of the particle lane's set, drawn alone at
/// every frame of the check's windows and at each of its views (seed 0), widened as the check
/// widens and not, never writes more texels than its emitter's clamp.
#[test]
fn a_particle_writes_at_most_its_emitters_rect() {
    let focal = HEIGHT as f32 * 0.5 / dmath::tan((FOV_Y_DEG * 0.5).to_radians());
    let (mut drawn, mut tight) = (0u64, 0.0f64);
    for widen in [true, false] {
        let opts = Options { widen, ..Options::default() };
        for (name, e) in &estimate_corpus(24) {
            let looks = looks(e, &[]);
            let spans = windows(e, &Params::default());
            for view in views(e) {
                let inst = Instance { target: view.target, ..Instance::new(e, Params::default(), eval::seed_of(1, 0.0, 0), 0.0, Placement::at(view.at)) };
                let most: Vec<f64> = e.emitters.iter().map(|m| most_texels(&inst, m, focal, &opts)).collect();
                let (mut thin, mut ps) = (Thin::with_cap(opts.fill_cap), Vec::new());
                let mut canvas = Canvas::new(opts.texel, &[(0.0, Curve::Clamp)], widen);
                for &(a, b) in &spans {
                    for i in 0..dmath::ceil_f64((b - a) * opts.fps) as u32 {
                        let at = a + f64::from(i) / opts.fps;
                        frame_particles(&inst, at, &mut thin, &mut ps);
                        canvas.clear();
                        for q in &ps {
                            let k = usize::from(q.material).min(looks.len() - 1);
                            let frames = e.emitters[k].flipbook.map_or(looks[k].grid, |fb| [fb.cols, fb.rows]);
                            let before = canvas.writes;
                            canvas.draw(q, &looks[k], frames);
                            let w = canvas.writes - before;
                            assert!(w as f64 <= most[k], "{name} ({}, widen {widen}), emitter {k} at {at:.3} s: a particle wrote {w} texels, its emitter's rect holds {}", view.name, most[k]);
                            drawn += u64::from(w > 0);
                            tight = tight.max(w as f64 / most[k]);
                        }
                    }
                }
            }
        }
    }
    assert!(drawn > 0 && tight > 0.5, "{drawn} particles drawn; the fullest wrote {tight:.2} of its clamp");
}

/// An emitter whose rect is partly off the view is charged at most its part of the view, not the
/// view (the rect clipped before it is held to the canvas); one whose reach meets the near plane is
/// charged at most the canvas, however large its particles (a quad 20 m across on a canvas of 32
/// pixels a texel).
#[test]
fn an_emitter_is_charged_at_most_its_part_of_the_view() {
    let focal = HEIGHT as f32 * 0.5 / dmath::tan((FOV_Y_DEG * 0.5).to_radians());
    let opts = Options::default();
    let texels = f64::from(WIDTH.div_ceil(opts.texel) * HEIGHT.div_ceil(opts.texel));
    // Where the beam's view places the emitter (its centre near the view's lower left corner); a
    // reach of 1.17 m projects to about 500 pixels each way, so its square (1,000 pixels a side)
    // is larger than the view and its part on the view about two fifths of it.
    let puff = effect(r##"{"emitters": [{"bursts": [{"time": 0, "count": 1}], "lifetime": 1, "size": 1.1, "speed": 0, "color": "#ffffff", "texture": "soft"}]}"##);
    let inst = Instance::new(&puff, Params::default(), eval::seed_of(1, 0.0, 0), 0.0, Placement::at([-2.45, -1.38, 0.0]));
    let most = most_texels(&inst, &puff.emitters[0], focal, &opts);
    let looks = looks(&puff, &[]);
    let (mut thin, mut ps) = (Thin::default(), Vec::new());
    frame_particles(&inst, 0.5, &mut thin, &mut ps);
    let mut canvas = Canvas::new(opts.texel, &[(0.0, Curve::Clamp)], opts.widen);
    for q in &ps {
        canvas.draw(q, &looks[0], looks[0].grid);
    }
    assert!(canvas.writes > 0 && canvas.writes as f64 <= most && most < 0.5 * texels, "wrote {}, clamp {most} of {texels}", canvas.writes);
    // A quad 20 m across, 3 m from the eye: its reach meets the near plane.
    let huge = effect(r##"{"emitters": [{"bursts": [{"time": 0, "count": 1}], "lifetime": 1, "size": 20, "speed": 0, "color": "#ffffff", "texture": "soft"}]}"##);
    let small = Options { texel: 32, ..Options::default() };
    let canvas = f64::from(WIDTH.div_ceil(32) * HEIGHT.div_ceil(32));
    let inst = Instance::new(&huge, Params::default(), eval::seed_of(1, 0.0, 0), 0.0, Placement::at([0.0; 3]));
    assert_eq!(most_texels(&inst, &huge.emitters[0], focal, &small), canvas);
    // At most two particles a frame (a burst's count, plus the stride bound's one) over the frames
    // it lives (a second at 60 a second, and the frame it ends on), each at most the canvas.
    let est = estimate_parts(&huge, &Params::default(), &small);
    assert!(est[1] <= 2.0 * canvas * 61.0, "a quad larger than the view charged {} texels drawn, over two canvases of {canvas} a frame", est[1]);
}

/// The single-stroke beam the join's handoff names (16 segments, one stroke a second) is
/// measured again under today's ceiling: its estimate was 60 million when every frame was charged
/// the full fill cap; from its own extent it is a fraction of the ceiling.
#[test]
fn a_single_stroke_beam_is_measured_under_the_ceiling() {
    let e = effect(&format!(r#"{{"emitters": [{}]}}"#, beam(0.0, 0, 0.0, "")));
    let m = measure(&e, &Params::default());
    assert!(m.unverified.is_none() && m.estimate < MAX_WORK / 2 && m.estimate < 2 * m.work, "{m:?}");
}

/// The ceiling holds as the check runs too: a check is stopped once its work passes it (an
/// estimate under the work, were there one, could not make a check run long).
#[test]
fn a_check_stops_at_the_ceiling_while_it_runs() {
    let e = effect(&format!(r#"{{"emitters": [{}]}}"#, beam(0.6, 8, 2.0, "")));
    let whole = measure_with(&e, &Params::default(), &Options { stop_at_failure: false, max_work: u64::MAX, ..Options::default() });
    assert!(whole.ok() && whole.work > 1_000_000, "{whole:?}");
    let ceiling = whole.work / 3;
    let m = measure_in_unestimated(&e, &Params::default(), &Options { stop_at_failure: false, max_work: ceiling, ..Options::default() }, &Scene::default());
    assert!(m.unverified.as_deref().is_some_and(|u| u.contains("passed the check's ceiling")) && m.work <= ceiling + whole.work / u64::from(whole.frames.max(1)) * 2, "{m:?}");
}

/// An asset flipbook is drawn from its pixels: a 2-frame strobe (white, then clear) at 8 frames
/// a second is refused, and refused as unverifiable when its pixels are not given (review 2,
/// finding 4: drawn as a solid square it passed, and the engine's watch failed it at 11.8%).
#[test]
fn an_asset_flipbook_is_drawn_from_its_pixels() {
    let text = r##"{"emitters": [{"rate": 0.1, "bursts": [{"count": 1}], "lifetime": 10, "size": 1.5, "color": "#ffffff", "blend": "additive", "texture": "fx/strobe.png", "flipbook": {"cols": 2, "rows": 1, "fps": 8}, "alpha": [[0, 1], [1, 1]]}]}"##;
    let e = effect(text);
    let mut pixels = Vec::new();
    for _y in 0..64 {
        for x in 0..128 {
            pixels.extend_from_slice(if x < 64 { &[255, 255, 255, 255] } else { &[0, 0, 0, 0] });
        }
    }
    let strobe = crate::textures::Image { width: 128, height: 64, pixels, srgb: true, grid: [1, 1] };
    let asset = |p: &str| (p == "fx/strobe.png").then(|| strobe.clone());
    let m = measure_in(&e, &Params::default(), &Options::default(), &Scene { exposure: 1.0, asset: Some(&asset) });
    assert!(m.over && m.flashes > 3, "{m:?}");
    let blind = measure(&e, &Params::default());
    assert!(blind.unverified.as_deref().is_some_and(|u| u.contains("fx/strobe.png")), "{blind:?}");
    // A flipbook of one frame over an unknown asset is drawn as a solid square, as before.
    let still = effect(&text.replace(r#""cols": 2"#, r#""cols": 1"#));
    assert!(measure(&still, &Params::default()).unverified.is_none());
}

/// The check draws at the exposure it is given and says which: a dim grey pop four times a
/// second passes at exposure 1 and fails at 8 (review 2, finding 5: the engine's watch failed it
/// at exposure 8, 6.0% of the view without tone mapping, 8.9% with it).
#[test]
fn the_check_draws_at_the_worlds_exposure() {
    let dim = effect(r##"{"emitters": [{"bursts": [{"count": 1, "cycles": 0, "interval": 0.25}], "lifetime": 0.1, "size": 2.5, "color": "#2a2a2a", "texture": "soft", "blend": "additive"}]}"##);
    let at = |exposure: f32| measure_in(&dim, &Params::default(), &Options::default(), &Scene { exposure, asset: None });
    let one = at(1.0);
    assert!(one.ok() && one.exposure == 1.0, "{one:?}");
    let eight = at(8.0);
    assert!(eight.over && eight.exposure == 8.0 && eight.describe().contains("exposure 8"), "{eight:?}");
}

/// The ceiling is said before the work, with the estimate and the ceiling in its words.
#[test]
fn an_effect_over_the_ceiling_is_refused_with_its_estimate() {
    let heavy = effect(r##"{"emitters": [{"bursts": [{"count": 60, "cycles": 0, "interval": 1}], "lifetime": 1, "size": 0.3, "color": "#ffffff", "emissive": 6, "texture": "soft", "blend": "additive", "beam": {"segments": 64, "jag": 0.6, "branches": 8, "branch_length": 1, "reshape": 6}}]}"##);
    let m = measure(&heavy, &Params::default());
    let u = m.unverified.clone().unwrap_or_default();
    assert!(m.estimate > MAX_WORK && u.contains(&m.estimate.to_string()) && u.contains(&MAX_WORK.to_string()) && m.work == 0, "{m:?}");
}

/// A flat quad is charged its area on the screen in closed form (2026-11-28): never under the
/// texels it writes, and near them. It was charged the box of every turn of it about its normal,
/// which over-estimated it most when it was slanted to the eye (26 more corners of the effects
/// library became unverifiable for it).
#[test]
fn a_flat_quad_is_charged_its_own_area() {
    let all = Options { stop_at_failure: false, max_work: u64::MAX, ..Options::default() };
    // Falling below the eye, so that a quad facing up is seen slanted, not edge on.
    for (facing, size) in [(r#""facing": "up""#, 0.8), (r#""facing": "up""#, 2.5), (r#""plane": true"#, 1.2)] {
        let text = format!(r##"{{"emitters": [{{"rate": 6, "lifetime": 1.5, "size": {size}, "color": "#808080", "blend": "alpha", "alpha": [[0, 0.5], [1, 0.5]], "rotation_deg": [0, 360], "texture": "soft", "direction": [0, -1, 0], "speed": 1.2, {facing}}}]}}"##);
        let e = effect(&text);
        let m = measure_with(&e, &Params::default(), &all);
        let est = estimate_parts(&e, &Params::default(), &all);
        let drawn = m.work_parts[1] as f64;
        assert!(drawn > 0.0 && est[1] >= drawn, "{facing} {size}: estimated {} texels drawn for {drawn}", est[1]);
        // 6.3, 6.4 and 2.5 (the frame-to-frame margins of the estimate included); the box of
        // every turn charged 7.5 and 8.9 for the two quads facing up.
        assert!(est[1] / drawn <= 7.0, "{facing} {size}: drawn estimate over work {:.2}", est[1] / drawn);
    }
}

/// A dense effect past the fill cap: a stream of large grey puffs (about four times the cap at
/// the check's view) and, at 1 s, a burst of larger dark ones on top. Every frame of its life at
/// 60 a second, thinned as the check thins it (the engine's way: [`Thin`], then the cut of what was
/// evaluated): each particle `(emitter, id)` drawn or not.
fn thinned_life(fx: &Effect, seconds: f64) -> (Vec<std::collections::BTreeSet<(u16, u32)>>, f32, usize) {
    let inst = Instance::new(fx, Params::default(), eval::seed_of(1, 0.0, 0), 0.0, Placement::at([0.0; 3]));
    let (mut thin, mut ps) = (Thin::default(), Vec::new());
    let sight = rarus::Sight::check();
    let (mut frames, mut least, mut cut_frames) = (Vec::new(), 1.0f32, 0);
    for i in 0..dmath::ceil_f64(seconds * FPS) as u32 {
        frame_particles(&inst, f64::from(i) / FPS, &mut thin, &mut ps);
        least = thin.plans.iter().map(|p| p.keep).fold(least, f32::min);
        thin.cut.clear();
        let (ppm, long) = (thin.ppm, thin.long);
        thin.cut.extend(ps.iter().map(|q| (q.rank, rarus::quad_px(q, ppm, long, &sight))));
        let cut = rarus::fill_cut(&mut thin.cut, MAX_FILL * sight.screen());
        cut_frames += usize::from(cut.is_finite());
        frames.push(ps.iter().filter(|q| q.rank < cut && q.color[3] > 0.0).map(|q| (q.material, q.id)).collect());
    }
    (frames, least, cut_frames)
}

const DENSE: &str = r##"{"emitters": [
    {"name": "puffs", "rate": 200, "duration": 3, "lifetime": [2, 3], "shape": {"kind": "sphere", "radius": 1}, "speed": [0.1, 0.3], "size": 1.2, "color": "#808080", "alpha": [[0, 0.5], [1, 0.5]], "texture": "soft"},
    {"name": "burst", "bursts": [{"time": 1, "count": 300}], "lifetime": [1, 1.5], "shape": {"kind": "sphere", "radius": 1}, "speed": [0.1, 0.3], "size": 1.5, "color": "#303030", "alpha": [[0, 0.6], [1, 0.6]], "texture": "soft"}
]}"##;

/// **Thinning does not flicker** (`crate::rarus`): over the dense effect's whole life, thinned far
/// past the fill cap, no particle is drawn in one frame, absent in the next and drawn again in the
/// one after; and the share falls before the burst that needs it, never at once as it comes.
#[test]
fn thinning_past_the_fill_cap_never_blinks() {
    let fx = effect(DENSE);
    let (frames, least, cut_frames) = thinned_life(&fx, 5.0);
    assert!(least < 0.5, "the effect is thinned well past the cap (least keep {least})");
    assert_eq!(cut_frames, 0, "the expected share keeps what was evaluated within the cap: the per-frame cut never acts here");
    let mut blinks = Vec::new();
    for n in 0..frames.len() - 2 {
        for p in &frames[n] {
            if !frames[n + 1].contains(p) && frames[n + 2].contains(p) {
                blinks.push((n, *p));
            }
        }
    }
    assert!(blinks.is_empty(), "{} particles blink, the first {:?}", blinks.len(), &blinks[..blinks.len().min(5)]);
    // The puffs' share at 0.95 s (before the burst) is already lower than at 0.5 s.
    let inst = Instance::new(&fx, Params::default(), eval::seed_of(1, 0.0, 0), 0.0, Placement::at([0.0; 3]));
    let mut thin = Thin::default();
    let keep_at = |t: f64, thin: &mut Thin| {
        plans(&inst, t, thin);
        thin.plans[0].keep
    };
    let (early, before) = (keep_at(0.5, &mut thin), keep_at(0.95, &mut thin));
    assert!(before < early - 0.05, "the share falls ahead of the burst: {early} at 0.5 s, {before} at 0.95 s");
}

/// The share is a function of the moment alone: the same plans at the same time whatever was
/// drawn before (no state between frames; the same on every machine and at any frame rate).
#[test]
fn the_steady_share_depends_on_the_time_alone() {
    let fx = effect(DENSE);
    let inst = Instance::new(&fx, Params::default(), eval::seed_of(1, 0.0, 0), 0.0, Placement::at([0.0; 3]));
    let mut a = Thin::default();
    plans(&inst, 1.234, &mut a);
    let mut b = Thin::default();
    for i in 0..90 {
        plans(&inst, f64::from(i) / 37.0, &mut b);
    }
    plans(&inst, 1.234, &mut b);
    assert_eq!(a.plans, b.plans);
}

/// **The check's fill cap is the engine's** (the effects lane's triage of 2026-12-11, F2): 3
/// screens, the engine's own frame's `fill_cap` on a discrete adapter (`Budget::defaults` in
/// `crates/specula/src/vfx.rs`), by default in the check's options and in the thinning scratch
/// alike. 4, the check's own until then, fails it.
#[test]
fn the_checks_fill_cap_is_the_engines_by_default() {
    assert_eq!(MAX_FILL, 3.0);
    assert_eq!(Options::default().fill_cap, MAX_FILL);
    assert_eq!(Thin::default().fill_cap, MAX_FILL);
}

/// The check thins at the cap it is given ([`Options::fill_cap`]): the dense effect, past either
/// cap, draws fewer texels at 3 screens than at 4, and at the default exactly what it draws at 3.
/// A check that ignored its option drew the default's at both.
#[test]
fn the_check_thins_at_the_cap_it_is_given() {
    let fx = effect(DENSE);
    let all = Options { stop_at_failure: false, max_work: u64::MAX, ..Options::default() };
    let at = |cap: f32| measure_with(&fx, &Params::default(), &Options { fill_cap: cap, ..all });
    let (three, four) = (at(3.0), at(4.0));
    assert!(three.work_parts[1] < four.work_parts[1], "texels drawn at 3 screens {:?}, at 4 {:?}", three.work_parts, four.work_parts);
    assert_eq!(measure_with(&fx, &Params::default(), &all).work_parts, three.work_parts);
}

/// **The run's own stop bounds the check's time, whatever the estimate said** (F2, 2026-12-11: the
/// estimate is held by tests, not proven). The built-in smoke, measured whole, and then with a
/// ceiling of a third of that work and the estimate given as 1 unit (under any ceiling, as an
/// estimate short of the work would be, through [`measure_as_estimated`], which is
/// [`measure_in`] with its estimate replaced): the run passes the ceiling and is answered
/// unverified by its stop, within two frames' work of the ceiling. With its own estimate the same
/// ceiling refuses it before any work.
#[test]
fn the_runs_stop_answers_unverified_when_the_estimate_is_short() {
    let smoke = crate::library::builtin("smoke").unwrap();
    let all = Options { stop_at_failure: false, max_work: u64::MAX, ..Options::default() };
    let whole = measure_with(smoke, &Params::default(), &all);
    assert!(whole.unverified.is_none() && whole.work > 1_000_000 && whole.frames > 0, "{whole:?}");
    let ceiling = Options { max_work: whole.work / 3, ..all };
    let m = measure_as_estimated(smoke, &Params::default(), &ceiling, &Scene::default(), 1);
    let frame = whole.work / u64::from(whole.frames);
    assert!(m.estimate == 1 && m.unverified.as_deref().is_some_and(|u| u.contains("passed the check's ceiling")), "{m:?}");
    assert!(m.work > ceiling.max_work && m.work <= ceiling.max_work + 2 * frame, "{m:?}");
    let own = measure_with(smoke, &Params::default(), &ceiling);
    assert!(own.estimate > ceiling.max_work && own.work == 0 && own.unverified.as_deref().is_some_and(|u| u.contains("estimated at")), "{own:?}");
}

/// The estimate's count of particles drawn ([`drawn_bound`]) is a bound, frame by frame and
/// emitter by emitter, on what the evaluator gives at the engine's thinning of that frame, whatever
/// the seed: over the particle lane's set (the built-ins, random effects, the review's beams, the
/// full view) and the dense effect past the fill cap, at every frame the check draws. Only the
/// texels charged each particle are a mean (F2, 2026-12-11).
#[test]
fn the_estimates_count_bounds_the_particles_drawn() {
    let mut corpus = estimate_corpus(24);
    corpus.push(("dense".to_owned(), effect(DENSE)));
    let (mut thin, mut particles) = (Thin::default(), Vec::new());
    let params = Params::default();
    for (name, e) in &corpus {
        let mut count = vec![0usize; e.emitters.len()];
        for view in views(e) {
            let inst = Instance { target: view.target, ..Instance::new(e, params, eval::seed_of(1, 0.0, 0), 0.0, Placement::at(view.at)) };
            for (a, b) in windows(e, &params) {
                for i in 0..dmath::ceil_f64((b - a) * FPS) as u32 {
                    let t = a + f64::from(i) / FPS;
                    frame_particles(&inst, t, &mut thin, &mut particles);
                    count.iter_mut().for_each(|c| *c = 0);
                    particles.iter().for_each(|q| count[usize::from(q.material)] += 1);
                    for (k, em) in e.emitters.iter().enumerate() {
                        let bound = drawn_bound(em, params.rate, t, thin.plans[k].keep);
                        assert!(count[k] as f64 <= bound, "{name}, {}, emitter {k} at {t:.3} s: {} particles drawn, bounded at {bound} (keep {})", view.name, count[k], thin.plans[k].keep);
                    }
                }
            }
        }
    }
}
