//! Every entry's generated sound, at its defaults and at the corners of the numbers that shape
//! it: the recipe parses in `specula-audio`, lasts at most 10 s, is within the synthesiser's work
//! limit, and rendered, meets its declared loudness within 1 LU with its peak at or under −1 dBFS
//! (rendered here, off any engine).

use specula_audio::synth::recipe::MAX_WORK;
use specula_audio::{synth, Recipe, RenderOptions};
use specula_core::Json;
use specula_effectus::{args_of, compose, entries, Args, Found, SoundPart, Unit};

#[test]
fn every_generated_sound_parses_renders_and_meets_its_loudness() {
    let mut rendered: Vec<String> = Vec::new();
    for e in entries().iter().filter(|e| e.parts.sound) {
        let f = Found { entry: e, alias: None };
        // The numbers a sound depends on: the entry's own numbers and its size.
        let nums: Vec<_> = args_of(e).into_iter().filter(|a| !matches!(a.unit, Unit::Bool | Unit::Colour) && !matches!(a.name, "seed" | "volume" | "intensity" | "duration")).collect();
        let mut sets = vec![Args::defaults(&f)];
        for bits in 0u32..(1 << nums.len()) {
            let mut a = Args::defaults(&f);
            for (i, n) in nums.iter().enumerate() {
                a.set(&f, n.name, &Json::from(if bits >> i & 1 == 1 { n.max } else { n.min })).unwrap();
            }
            sets.push(a);
        }
        for a in sets {
            let c = compose(&f, &a, None).unwrap();
            let s = c.sound.as_ref().unwrap_or_else(|| panic!("{}: a sound", e.name));
            let SoundPart::Recipe(r) = &s.part else { panic!("{}: a generated recipe", e.name) };
            let text = r.to_string();
            if rendered.contains(&text) {
                continue;
            }
            let recipe = Recipe::from_json(r).unwrap_or_else(|err| panic!("{} {}: {err}\n{text}", e.name, a.given_json()));
            assert!(recipe.duration <= 10.0, "{}: {} s", e.name, recipe.duration);
            assert!(recipe.work_estimate(48_000) <= MAX_WORK, "{}: work", e.name);
            assert_eq!(s.looping, recipe.loop_crossfade.is_some());
            let out = synth::render(&recipe, &RenderOptions::default()).unwrap_or_else(|err| panic!("{}: {err}", e.name));
            let m = out.metrics();
            let want = recipe.loudness.expect("a declared loudness");
            assert!((m.lufs - want).abs() <= 1.0, "{} {}: {:.2} LUFS against {want}", e.name, a.given_json(), m.lufs);
            assert!(m.peak_dbfs <= -1.0 + 1e-3, "{} {}: peak {:.2} dBFS", e.name, a.given_json(), m.peak_dbfs);
            rendered.push(text);
        }
    }
    assert!(rendered.len() >= 6, "{} recipes rendered", rendered.len());
}
