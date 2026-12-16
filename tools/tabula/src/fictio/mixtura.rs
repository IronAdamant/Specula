//! The blend: MakeHuman's macro rule (as `macro-rule/MACRO-RULE.md` of the delivery states it,
//! with `macro.json`'s breakpoints) in our own Rust. A few sliders give a list of shape targets
//! and weights (the stack); a body is the base mesh plus each target's offsets times its weight.
//!
//! 1. Each slider gives one or two ends with weights: for every part of `macro.json` whose open
//!    interval holds the value, `t = (v - lowest) / (highest - lowest)`, the low end `1 - t` and
//!    the high end `t`, each rounded to 4 decimals; an empty end name gives nothing.
//! 2. The ends are combined into target names, each weight the product of its ends' weights, kept
//!    when greater than [`CUTOFF`]: the race base (`share x gender x age`, races with a share past
//!    [`RACE_MIN`], shares as given, not normalised), `universal` (gender, age, muscle, weight),
//!    `height` (and height), the breasts (female end only, and **without** the gender weight:
//!    MPFB's behaviour, which the rule names), and `proportions` (and proportions).
//! 3. A detail slider (`details`: a target's name without its `-decr`/`-incr`) at `v` adds the
//!    `-decr` target at `|v|` when negative and the `-incr` target at `v` when positive.
//!
//! Adults only: an age under [`AGE_ADULT`] is refused before anything is read, and a stack that
//! would name a baby or child target is refused too.

use specula_core::json::Json;

use super::Error;

/// The least age read: 0.5 on MakeHuman's scale is 25 years (`modelling.json`'s age formula:
/// 25 + (v - 0.5) / (0.5 / 65) years from 0.5 up).
pub const AGE_ADULT: f64 = 0.5;
/// A stack entry's weight must be greater than this (MACRO-RULE.md, step 2).
pub const CUTOFF: f64 = 0.01;
/// A race's share must be greater than this to be taken.
pub const RACE_MIN: f64 = 0.0001;
/// The races of the macro rule's base targets.
pub const RACES: [&str; 3] = ["african", "asian", "caucasian"];
/// The most detail sliders a body may name.
pub const MAX_DETAILS: usize = 64;
/// The macro sliders, in the order the stack is read and printed.
pub const MACRO_SLIDERS: [&str; 8] = ["gender", "age", "muscle", "weight", "proportions", "height", "cupsize", "firmness"];

/// One part of a slider's breakpoints.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub lowest: f64,
    pub highest: f64,
    pub low: String,
    pub high: String,
}

/// `macro.json`: each macro slider's parts.
#[derive(Clone, Debug, PartialEq)]
pub struct Macro {
    pub sliders: Vec<(String, Vec<Part>)>,
}

impl Macro {
    /// Reads `macro.json`'s `macrotargets`; each of [`MACRO_SLIDERS`] must be there, with at most
    /// eight parts, each `lowest < highest`.
    pub fn from_json(j: &Json) -> Result<Macro, Error> {
        let bad = |m: String| Error::new("macro_json", m, &[]);
        let mt = j.get("macrotargets").and_then(Json::as_object).ok_or_else(|| bad("no \"macrotargets\" object".to_owned()))?;
        let mut sliders = Vec::new();
        for name in MACRO_SLIDERS {
            let s = mt.iter().find(|(k, _)| k == name).map(|(_, v)| v).ok_or_else(|| bad(format!("no slider {name:?}")))?;
            let parts = s.get("parts").and_then(Json::as_array).ok_or_else(|| bad(format!("{name}: no \"parts\" list")))?;
            if parts.is_empty() || parts.len() > 8 {
                return Err(bad(format!("{name}: {} parts (1 to 8 are read)", parts.len())));
            }
            let mut out = Vec::new();
            for p in parts {
                let num = |k: &str| p.get(k).and_then(Json::as_f64).filter(|v| v.is_finite()).ok_or_else(|| bad(format!("{name}: a part's {k:?} is not a number")));
                let word = |k: &str| p.get(k).and_then(Json::as_str).map(str::to_owned).ok_or_else(|| bad(format!("{name}: a part's {k:?} is not text")));
                let part = Part { lowest: num("lowest")?, highest: num("highest")?, low: word("low")?, high: word("high")? };
                if part.lowest >= part.highest {
                    return Err(bad(format!("{name}: a part runs from {} down to {}", part.lowest, part.highest)));
                }
                out.push(part);
            }
            sliders.push((name.to_owned(), out));
        }
        Ok(Macro { sliders })
    }

    fn parts(&self, name: &str) -> &[Part] {
        // from_json has every one of MACRO_SLIDERS.
        self.sliders.iter().find(|(n, _)| n == name).map_or(&[], |(_, p)| p.as_slice())
    }
}

/// `x` rounded to 4 decimals, correctly (the exact value of the double rounded, as Python's
/// `round(x, 4)` does).
pub fn round4(x: f64) -> f64 {
    format!("{x:.4}").parse().unwrap_or(x)
}

/// One slider's ends and their weights.
pub fn ends(parts: &[Part], v: f64) -> Vec<(String, f64)> {
    let mut out = Vec::new();
    for p in parts {
        if p.lowest < v && v < p.highest {
            let t = (v - p.lowest) / (p.highest - p.lowest);
            if !p.low.is_empty() {
                out.push((p.low.clone(), round4(1.0 - t)));
            }
            if !p.high.is_empty() {
                out.push((p.high.clone(), round4(t)));
            }
        }
    }
    out
}

/// A body's sliders, MakeHuman's scale (0 to 1 each).
#[derive(Clone, Debug, PartialEq)]
pub struct Sliders {
    pub gender: f64,
    pub age: f64,
    pub muscle: f64,
    pub weight: f64,
    pub proportions: f64,
    pub height: f64,
    pub cupsize: f64,
    pub firmness: f64,
    /// Race shares, in the order given.
    pub race: Vec<(String, f64)>,
    /// Detail sliders: a target's name without `-decr`/`-incr`, and a value from -1 to 1.
    pub details: Vec<(String, f64)>,
}

impl Default for Sliders {
    /// Every macro slider at 0.5 and the three races at a third each: MakeHuman's own default
    /// (not stated in the delivery; MakeHuman's `human.py` sets it).
    fn default() -> Sliders {
        Sliders {
            gender: 0.5,
            age: 0.5,
            muscle: 0.5,
            weight: 0.5,
            proportions: 0.5,
            height: 0.5,
            cupsize: 0.5,
            firmness: 0.5,
            race: RACES.iter().map(|r| ((*r).to_owned(), 1.0 / 3.0)).collect(),
            details: Vec::new(),
        }
    }
}

impl Sliders {
    fn slot(&mut self, name: &str) -> Option<&mut f64> {
        Some(match name {
            "gender" => &mut self.gender,
            "age" => &mut self.age,
            "muscle" => &mut self.muscle,
            "weight" => &mut self.weight,
            "proportions" => &mut self.proportions,
            "height" => &mut self.height,
            "cupsize" => &mut self.cupsize,
            "firmness" => &mut self.firmness,
            _ => return None,
        })
    }

    /// The value of the macro slider `name`.
    pub fn get(&self, name: &str) -> f64 {
        match name {
            "gender" => self.gender,
            "age" => self.age,
            "muscle" => self.muscle,
            "weight" => self.weight,
            "proportions" => self.proportions,
            "height" => self.height,
            "cupsize" => self.cupsize,
            "firmness" => self.firmness,
            _ => f64::NAN,
        }
    }

    /// Reads sliders from JSON: an object with a `sliders` object (as the delivery's check bodies
    /// have) or the sliders' object itself. Each macro slider is a number from 0 to 1 (left out:
    /// 0.5); `race` an object of shares from 0 to 1 (left out: a third each); `details` an object
    /// of a target's name and a value from -1 to 1. Any other key is refused.
    pub fn from_json(j: &Json) -> Result<Sliders, Error> {
        let j = j.get("sliders").unwrap_or(j);
        let obj = j.as_object().ok_or_else(|| Error::new("sliders_json", "the sliders are not a JSON object", &[]))?;
        let mut s = Sliders::default();
        for (k, v) in obj {
            match k.as_str() {
                "race" => {
                    let races = v.as_object().ok_or_else(|| Error::new("sliders_json", "\"race\" is not an object", &[]))?;
                    s.race.clear();
                    for (r, share) in races {
                        let share = share.as_f64().ok_or_else(|| Error::new("sliders_json", format!("race {r:?} is not a number"), &[]))?;
                        s.race.push((r.clone(), share));
                    }
                }
                "details" => {
                    let d = v.as_object().ok_or_else(|| Error::new("sliders_json", "\"details\" is not an object", &[]))?;
                    for (name, val) in d {
                        let val = val.as_f64().ok_or_else(|| Error::new("sliders_json", format!("detail {name:?} is not a number"), &[]))?;
                        s.details.push((name.clone(), val));
                    }
                }
                name => {
                    let val = v.as_f64().ok_or_else(|| Error::new("sliders_json", format!("{name:?} is not a number"), &[]))?;
                    *s.slot(name).ok_or_else(|| Error::new("slider_unknown", format!("{name:?} is no slider ({}, race, details)", MACRO_SLIDERS.join(", ")), &[]))? = val;
                }
            }
        }
        s.check()?;
        Ok(s)
    }

    /// Reads the short inline form, `gender=1,age=0.55,muscle=0.5,weight=0.5` (macro sliders and
    /// `african=`, `asian=`, `caucasian=` shares; left out: as [`Sliders::default`]; giving any
    /// race gives all, the others 0).
    pub fn inline(text: &str) -> Result<Sliders, Error> {
        let mut s = Sliders::default();
        let mut races: Vec<(String, f64)> = Vec::new();
        for item in text.split(',').map(str::trim).filter(|i| !i.is_empty()) {
            let (k, v) = item.split_once('=').ok_or_else(|| Error::new("sliders_inline", format!("{item:?} is not NAME=VALUE"), &[]))?;
            let val: f64 = v.trim().parse().map_err(|_| Error::new("sliders_inline", format!("{item:?}: {v:?} is not a number"), &[]))?;
            let k = k.trim();
            if RACES.contains(&k) {
                races.push((k.to_owned(), val));
            } else {
                *s.slot(k).ok_or_else(|| Error::new("slider_unknown", format!("{k:?} is no slider ({}, african, asian, caucasian)", MACRO_SLIDERS.join(", ")), &[]))? = val;
            }
        }
        if !races.is_empty() {
            s.race = RACES.iter().map(|r| ((*r).to_owned(), races.iter().find(|(n, _)| n == r).map_or(0.0, |&(_, v)| v))).collect();
        }
        s.check()?;
        Ok(s)
    }

    /// Ranges, the adult age, known races and detail names.
    pub fn check(&self) -> Result<(), Error> {
        // NaN is refused with the rest.
        if self.age.is_nan() || self.age < AGE_ADULT {
            return Err(Error::new(
                "age_under_adult",
                format!("age {} is under {AGE_ADULT} (25 years on MakeHuman's scale): only adult bodies are made", self.age),
                &[("age", self.age), ("least", AGE_ADULT)],
            ));
        }
        for name in MACRO_SLIDERS {
            let v = self.get(name);
            if !(0.0..=1.0).contains(&v) {
                return Err(Error::new("slider_range", format!("{name} is {v}; a macro slider is from 0 to 1"), &[("value", v)]));
            }
        }
        if self.race.len() > RACES.len() {
            return Err(Error::new("race_unknown", format!("{} races given; the rule has {}", self.race.len(), RACES.len()), &[]));
        }
        for (i, (r, share)) in self.race.iter().enumerate() {
            if !RACES.contains(&r.as_str()) || self.race[..i].iter().any(|(q, _)| q == r) {
                return Err(Error::new("race_unknown", format!("race {r:?} is unknown or given twice ({})", RACES.join(", ")), &[]));
            }
            if !(0.0..=1.0).contains(share) {
                return Err(Error::new("slider_range", format!("race {r} is {share}; a share is from 0 to 1"), &[("value", *share)]));
            }
        }
        if self.details.len() > MAX_DETAILS {
            return Err(Error::new("details_too_many", format!("{} detail sliders; at most {MAX_DETAILS}", self.details.len()), &[("count", self.details.len() as f64), ("limit", MAX_DETAILS as f64)]));
        }
        for (name, v) in &self.details {
            if !super::scopus::name_ok(name) || name.starts_with("macrodetails") || name.contains("baby") || name.contains("child") {
                return Err(Error::new("detail_name", format!("{name:?} is not a detail target's name (group/name, without -decr or -incr; no macro, baby or child target)"), &[]));
            }
            if !(-1.0..=1.0).contains(v) {
                return Err(Error::new("slider_range", format!("detail {name} is {v}; a detail is from -1 to 1"), &[("value", *v)]));
            }
        }
        Ok(())
    }

    /// A line saying the sliders.
    pub fn line(&self) -> String {
        let mut parts: Vec<String> = MACRO_SLIDERS.iter().map(|n| format!("{n} {}", self.get(n))).collect();
        parts.push(format!("race {}", self.race.iter().map(|(r, v)| format!("{r} {v}")).collect::<Vec<_>>().join(" ")));
        if !self.details.is_empty() {
            parts.push(format!("details {}", self.details.iter().map(|(r, v)| format!("{r} {v}")).collect::<Vec<_>>().join(" ")));
        }
        parts.join(", ")
    }
}

/// The stack of targets and weights for `s`, in the order the rule reads them.
pub fn stack(m: &Macro, s: &Sliders) -> Result<Vec<(String, f64)>, Error> {
    s.check()?;
    let c = |name: &str| ends(m.parts(name), s.get(name));
    let (g, a, mu, w, p, h, cu, f) = (c("gender"), c("age"), c("muscle"), c("weight"), c("proportions"), c("height"), c("cupsize"), c("firmness"));
    if let Some((end, _)) = a.iter().find(|(e, _)| e == "baby" || e == "child") {
        return Err(Error::new("child_target_named", format!("the age slider names the {end:?} targets: only adult bodies are made"), &[("age", s.age)]));
    }
    let mut out: Vec<(String, f64)> = Vec::new();
    let mut keep = |name: String, weight: f64| {
        if weight > CUTOFF {
            out.push((name, weight));
        }
    };
    // 1. Race x gender x age.
    for (race, share) in &s.race {
        if *share > RACE_MIN {
            for (ae, wa) in &a {
                for (ge, wg) in &g {
                    keep(format!("macrodetails/{race}-{ge}-{ae}"), share * wg * wa);
                }
            }
        }
    }
    // 2. to 5., over gender, age, muscle and weight.
    for (ge, wg) in &g {
        for (ae, wa) in &a {
            for (me, wm) in &mu {
                for (we, ww) in &w {
                    keep(format!("macrodetails/universal-{ge}-{ae}-{me}-{we}"), 1.0 * wg * wa * wm * ww);
                }
            }
        }
    }
    for (ge, wg) in &g {
        for (ae, wa) in &a {
            for (me, wm) in &mu {
                for (we, ww) in &w {
                    for (he, wh) in &h {
                        keep(format!("macrodetails/height/{ge}-{ae}-{me}-{we}-{he}"), 1.0 * wg * wa * wm * ww * wh);
                    }
                }
            }
        }
    }
    for (ge, _) in g.iter().filter(|(e, _)| e == "female") {
        for (ae, wa) in &a {
            for (me, wm) in &mu {
                for (we, ww) in &w {
                    for (ce, wc) in &cu {
                        for (fe, wf) in &f {
                            let name = format!("breast/{ge}-{ae}-{me}-{we}-{ce}-{fe}");
                            // The neutral breast has no file.
                            if !name.contains("averagecup-averagefirmness") {
                                keep(name, 1.0 * wa * wm * ww * wc * wf);
                            }
                        }
                    }
                }
            }
        }
    }
    for (ge, wg) in &g {
        for (ae, wa) in &a {
            for (me, wm) in &mu {
                for (we, ww) in &w {
                    for (pe, wp) in &p {
                        keep(format!("macrodetails/proportions/{ge}-{ae}-{me}-{we}-{pe}"), 1.0 * wg * wa * wm * ww * wp);
                    }
                }
            }
        }
    }
    for (name, v) in &s.details {
        if *v < 0.0 {
            out.push((format!("{name}-decr"), -v));
        } else if *v > 0.0 {
            out.push((format!("{name}-incr"), *v));
        }
    }
    Ok(out)
}

/// `base` plus each target's offsets times its weight, in the stack's order.
pub fn blend(base: &[[f64; 3]], targets: &[(&super::scopus::Target, f64)]) -> Vec<[f64; 3]> {
    let mut out = base.to_vec();
    for (t, w) in targets {
        for (&i, o) in t.index.iter().zip(&t.offset) {
            let p = &mut out[i as usize];
            for k in 0..3 {
                p[k] += w * o[k];
            }
        }
    }
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// `macro.json`'s breakpoints as the delivery has them (MakeHuman's, CC0), typed in for the
    /// unit tests: the real file is read by the proof.
    pub(crate) fn macro_rule() -> Macro {
        let p = |lowest: f64, highest: f64, low: &str, high: &str| Part { lowest, highest, low: low.to_owned(), high: high.to_owned() };
        let two = |a: &str, b: &str, c: &str| vec![p(-0.01, 0.49998, a, b), p(0.49999, 1.01, b, c)];
        Macro {
            sliders: vec![
                ("gender".to_owned(), vec![p(-0.01, 1.01, "female", "male")]),
                ("age".to_owned(), vec![p(-0.01, 0.1874998, "baby", "child"), p(0.1874999, 0.49998, "child", "young"), p(0.49999, 1.01, "young", "old")]),
                ("muscle".to_owned(), two("minmuscle", "averagemuscle", "maxmuscle")),
                ("weight".to_owned(), two("minweight", "averageweight", "maxweight")),
                ("proportions".to_owned(), vec![p(-0.01, 0.4999, "uncommonproportions", ""), p(0.50, 1.01, "", "idealproportions")]),
                ("height".to_owned(), vec![p(-0.01, 0.49, "minheight", ""), p(0.51, 1.01, "", "maxheight")]),
                ("cupsize".to_owned(), two("mincup", "averagecup", "maxcup")),
                ("firmness".to_owned(), vec![p(-0.01, 0.4998, "minfirmness", "averagefirmness"), p(0.4999, 1.01, "averagefirmness", "maxfirmness")]),
            ],
        }
    }

    fn man() -> Sliders {
        Sliders {
            gender: 1.0,
            age: 0.55,
            race: vec![("caucasian".to_owned(), 0.8), ("african".to_owned(), 0.1), ("asian".to_owned(), 0.1)],
            ..Sliders::default()
        }
    }

    #[test]
    fn the_average_man_stacks_as_mpfb_loaded_him() {
        // The six names and weights MPFB recorded for the delivery's average man (its shape keys,
        // at the six decimals they were written with).
        let want = [
            ("macrodetails/caucasian-male-young", 0.714449),
            ("macrodetails/caucasian-male-old", 0.077711),
            ("macrodetails/african-male-young", 0.089306),
            ("macrodetails/asian-male-young", 0.089306),
            ("macrodetails/universal-male-young-averagemuscle-averageweight", 0.893061),
            ("macrodetails/universal-male-old-averagemuscle-averageweight", 0.097139),
        ];
        let got = stack(&macro_rule(), &man()).unwrap();
        assert_eq!(got.len(), want.len(), "{got:?}");
        for (name, w) in want {
            let (_, g) = got.iter().find(|(n, _)| n == name).unwrap_or_else(|| panic!("{name} missing from {got:?}"));
            assert!((g - w).abs() < 5e-7, "{name}: {g} against {w}");
        }
        // The african and asian old ends fall under the cut-off: 0.1 x 0.9902 x 0.0981.
        assert!(!got.iter().any(|(n, _)| n == "macrodetails/african-male-old"));
    }

    #[test]
    fn ends_round_and_split_as_the_rule_says() {
        let m = macro_rule();
        assert_eq!(ends(m.parts("gender"), 1.0), [("female".to_owned(), 0.0098), ("male".to_owned(), 0.9902)]);
        // The upper part's interval is open at 0.50: at 0.5 neither end is named (the rule's "weight 0").
        assert_eq!(ends(m.parts("proportions"), 0.5), []);
        assert_eq!(ends(m.parts("proportions"), 0.75), [("idealproportions".to_owned(), round4(0.25 / 0.51))]);
        assert_eq!(ends(m.parts("height"), 0.5), []);
        assert_eq!(ends(m.parts("height"), 0.42), [("minheight".to_owned(), round4(1.0 - 0.43 / 0.5))]);
        assert_eq!(round4(0.123449999), 0.1234);
        assert_eq!(round4(0.98039), 0.9804);
    }

    #[test]
    fn a_woman_s_breasts_skip_the_neutral_and_leave_out_gender() {
        let s = Sliders { gender: 0.4, cupsize: 0.85, firmness: 0.4, ..man() };
        let st = stack(&macro_rule(), &s).unwrap();
        let breasts: Vec<&(String, f64)> = st.iter().filter(|(n, _)| n.starts_with("breast/")).collect();
        assert!(!breasts.is_empty());
        assert!(breasts.iter().all(|(n, _)| n.starts_with("breast/female-") && !n.contains("averagecup-averagefirmness")));
        // No gender weight in it: young x averagemuscle x averageweight x maxcup x averagefirmness.
        let e = |n: &str, v: f64| ends(macro_rule().parts(n), v);
        let w = |list: &[(String, f64)], end: &str| list.iter().find(|(n, _)| n == end).unwrap().1;
        let want = w(&e("age", 0.55), "young") * w(&e("muscle", 0.5), "averagemuscle") * w(&e("weight", 0.5), "averageweight") * w(&e("cupsize", 0.85), "maxcup") * w(&e("firmness", 0.4), "averagefirmness");
        let got = st.iter().find(|(n, _)| n == "breast/female-young-averagemuscle-averageweight-maxcup-averagefirmness").unwrap().1;
        assert_eq!(got, want);
    }

    #[test]
    fn an_age_under_twenty_five_is_refused_by_name() {
        for age in [0.0, 0.1875, 0.3, 0.4999] {
            let s = Sliders { age, ..man() };
            let e = s.check().unwrap_err();
            assert_eq!((e.code, e.number("age")), ("age_under_adult", Some(age)));
            assert_eq!(stack(&macro_rule(), &s).unwrap_err().code, "age_under_adult");
        }
        assert_eq!(Sliders::inline("age=0.3").unwrap_err().code, "age_under_adult");
        assert_eq!(Sliders::from_json(&Json::parse(r#"{"sliders":{"age":0.25}}"#).unwrap()).unwrap_err().code, "age_under_adult");
        assert_eq!(Sliders { age: f64::NAN, ..man() }.check().unwrap_err().code, "age_under_adult");
        assert!(stack(&macro_rule(), &Sliders { age: 0.5, ..man() }).unwrap().iter().all(|(n, _)| !n.contains("child") && !n.contains("baby")));
    }

    #[test]
    fn sliders_read_from_json_and_inline() {
        let j = Json::parse(r#"{"id":"x","sliders":{"gender":0.0,"age":0.65,"race":{"asian":0.8,"caucasian":0.1,"african":0.1},"details":{"nose/nose-scale-vert":-0.25}}}"#);
        // A key beside "sliders" is not read.
        let s = Sliders::from_json(&j.unwrap()).unwrap();
        assert_eq!((s.gender, s.age, s.muscle), (0.0, 0.65, 0.5));
        assert_eq!(s.race[0], ("asian".to_owned(), 0.8));
        let st = stack(&macro_rule(), &s).unwrap();
        assert_eq!(st.last().unwrap(), &("nose/nose-scale-vert-decr".to_owned(), 0.25));
        let i = Sliders::inline("gender=1, age=0.55, caucasian=0.8, african=0.1, asian=0.1").unwrap();
        assert_eq!((i.gender, i.age), (1.0, 0.55));
        assert_eq!(i.race.iter().map(|(_, v)| *v).sum::<f64>(), 1.0);
        assert_eq!(Sliders::inline("height=2").unwrap_err().code, "slider_range");
        assert_eq!(Sliders::inline("tall=1").unwrap_err().code, "slider_unknown");
        assert_eq!(Sliders::from_json(&Json::parse(r#"{"race":{"martian":1}}"#).unwrap()).unwrap_err().code, "race_unknown");
        assert_eq!(Sliders::from_json(&Json::parse(r#"{"details":{"../x":1}}"#).unwrap()).unwrap_err().code, "detail_name");
        assert_eq!(Sliders::from_json(&Json::parse(r#"{"details":{"macrodetails/x":1}}"#).unwrap()).unwrap_err().code, "detail_name");
    }

    #[test]
    fn the_blend_adds_each_target_times_its_weight() {
        let base = vec![[0.0, 0.0, 0.0], [1.0, 1.0, 1.0]];
        let a = super::super::scopus::Target { index: vec![1], offset: vec![[1.0, 0.0, -2.0]] };
        let b = super::super::scopus::Target { index: vec![0, 1], offset: vec![[0.5, 0.5, 0.5], [0.0, 1.0, 0.0]] };
        assert_eq!(blend(&base, &[(&a, 0.5), (&b, 2.0)]), [[1.0, 1.0, 1.0], [1.5, 3.0, 0.0]]);
    }
}
