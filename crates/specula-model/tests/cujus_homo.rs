//! Whose surface, on the median man: the two outline instruments label his stations by one rule
//! (docs/design/NERVUS.md, "Whose surface: own, joined, another's"), so they agree on what a station
//! is. The thigh at its knee end (`t = 1`) was measured by the field outline (joined with the shin)
//! and refused by the mesh instrument (one of 59 points nearer the shin) before the rule was one.
//!
//! What is asserted: the thigh and the upper arm at `t = 1` and at their girth stations are not
//! fused by either instrument and have one status from both (own, or joined with the same parts:
//! the mesh's points are labelled with a distance from the surface certified from the field,
//! `cujus::within`, where its `δ_P`, about 2.8 cm here, would leave them uncertain); the four limb
//! heads at `t = 0` stay refused by both. A seed it holds: `cujus::within` returning its cap
//! always (the mesh's points labelled at `δ_P`) fails here at the thigh's girth station (`thigh_l`
//! at 0.170, the two instruments disagree: by review 2 of the rule, the mesh instrument then
//! joined with `hips` and `thigh_r` and the field outline with `hips`), not at the limb heads
//! (seen, 2026-12-06). With `SPECULA_CUJUS_HOMO_REPORT` set, every station
//! of every bone is labelled by both and the counts written there.

use specula_corpus::{Body, Sex};
use specula_model::homo::{self, Homo};
use specula_model::nervus::ambitus::{self, Parts};
use specula_model::nervus::sectio::{section_beside, Skeleton, Welded};
use specula_model::{build, BuildParams, Model, Style};
use std::collections::BTreeMap;

/// The surface's move under the field's rounding (as `sectio_homo` takes it: an estimate).
const SIGMA_D: f64 = 2.8e-4;
/// The bands the field outline is tried at, metres (as `ambitus_homo`).
const BANDS: [f64; 5] = [1.0e-3, 1.25e-3, 1.5e-3, 2.0e-3, 3.0e-3];

fn style() -> Style {
    Style::parse(r##"{ "style": "t", "palette": { "dark": "#202020" }, "materials": { "skin": { "color": "#c8a08a", "roughness": 0.7 } } }"##).unwrap()
}

struct Man {
    man: Homo,
    skeleton: Skeleton,
    mesh: Welded,
    /// The mesh instrument's `δ_P`: `√3 h + σ_d` (h the build's cell; an estimate).
    delta: f64,
}

fn median_man() -> Man {
    let body = Body::typical(Sex::Male);
    let man = Homo::new(&body, &homo::SHAPING);
    let shape = man.recipe(homo::resolution_for(&body));
    let text = format!(r#"{{ "name": "homo", "lods": [], "parts": [ {{ "name": "flesh", "material": "skin", "shape": {shape} }} ] }}"#);
    let s = style();
    let lib = BTreeMap::new();
    let model: Model = build(&text, &BuildParams { library: Some(&lib), ..BuildParams::new(&s) }).unwrap();
    let stat = model.extras.stats.iter().find(|(_, j)| j.get("cell_m").is_some()).map(|(_, j)| j.clone()).expect("the body's meshing stat");
    let h = stat.get("cell_m").and_then(|c| c.as_f64()).unwrap() + 0.5e-4;
    Man { skeleton: Skeleton::of_body(&shape).unwrap(), mesh: Welded::new(&model.lods[0]).unwrap(), man, delta: 3.0f64.sqrt() * h + SIGMA_D }
}

/// What an instrument said of a station.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Status {
    Own,
    /// Joined with these parts (`uncertain` for points not certainly either's).
    Joined(Vec<String>),
    Fused(String),
    /// Not measured for another reason (the field outline at every band: its floor, the chain).
    Refused(String),
}

impl Status {
    fn word(&self) -> &'static str {
        match self {
            Status::Own => "own",
            Status::Joined(_) => "joined",
            Status::Fused(_) => "fused",
            Status::Refused(_) => "refused",
        }
    }
}

fn by_mesh(m: &Man, flesh: &specula_model::caro::Flesh, bone: usize, t: f64, delta: f64) -> Status {
    match section_beside(&m.mesh, flesh, &m.skeleton, bone, t, delta) {
        Err(e) => Status::Refused(e.why().to_owned()),
        Ok(sec) => match sec.breadth.as_ref().err() {
            Some(e) if e.why().contains("fused with") => Status::Fused(e.why().to_owned()),
            Some(e) => Status::Refused(e.why().to_owned()),
            None if sec.joined.is_empty() => Status::Own,
            None => {
                let mut parts: Vec<String> = sec.joined.iter().map(|sp| sp.part.clone()).collect();
                parts.sort();
                parts.dedup();
                Status::Joined(parts)
            }
        },
    }
}

fn by_field(m: &Man, flesh: &specula_model::caro::Flesh, bone: usize, t: f64) -> Status {
    let mut last = String::new();
    for band in BANDS {
        match ambitus::read(flesh, &m.skeleton, bone, t, band, Parts::Own) {
            Ok(o) => {
                return match o.breadth.as_ref().err() {
                    Some(e) if e.why().contains("fused with") => Status::Fused(e.why().to_owned()),
                    Some(e) => Status::Refused(e.why().to_owned()),
                    None if o.spans.is_empty() => Status::Own,
                    None => {
                        let mut parts: Vec<String> = o.spans.iter().map(|sp| sp.part.clone()).collect();
                        parts.sort();
                        parts.dedup();
                        Status::Joined(parts)
                    }
                };
            }
            Err(e) if e.why().contains("fused with") => return Status::Fused(e.why().to_owned()),
            Err(e) => last = e.why().to_owned(),
        }
    }
    Status::Refused(last)
}

/// The station `t` of `bone` at its girth `what` (its own section's place).
fn girth_t(m: &Man, bone: &str, what: &str) -> f64 {
    let b = m.man.bones.iter().find(|b| b.name == bone).unwrap();
    let k = b.stations.iter().position(|st| st.what == what).unwrap();
    let i = m.skeleton.find(bone).unwrap();
    f64::from(m.skeleton.bones()[i].stations[k])
}

#[test]
fn both_instruments_say_one_thing_of_the_median_mans_limbs() {
    let m = median_man();
    let field = m.man.field().unwrap_or_else(|e| panic!("his field: {e}"));
    let flesh = field.flesh();
    let mut lines = Vec::new();
    for (bone, what) in [("thigh_l", "thigh"), ("upperarm_l", "upper arm")] {
        let i = m.skeleton.find(bone).unwrap();
        for t in [1.0, girth_t(&m, bone, what)] {
            let (mesh, fld) = (by_mesh(&m, flesh, i, t, m.delta), by_field(&m, flesh, i, t));
            lines.push(format!("{bone} at {t:.4}: mesh {mesh:?}; field {fld:?}"));
            assert!(!matches!(mesh, Status::Fused(_) | Status::Refused(_)), "{bone} at {t}: the mesh instrument says {mesh:?}");
            assert!(!matches!(fld, Status::Fused(_) | Status::Refused(_)), "{bone} at {t}: the field outline says {fld:?}");
            assert_eq!(mesh, fld, "{bone} at {t}: the two instruments disagree");
        }
    }
    for bone in ["thigh_l", "thigh_r", "upperarm_l", "upperarm_r"] {
        let i = m.skeleton.find(bone).unwrap();
        let (mesh, fld) = (by_mesh(&m, flesh, i, 0.0, m.delta), by_field(&m, flesh, i, 0.0));
        lines.push(format!("{bone} at 0: mesh {}; field {}", mesh.word(), fld.word()));
        assert!(matches!(mesh, Status::Fused(_)), "{bone} at 0: the mesh instrument says {mesh:?}");
        assert!(matches!(fld, Status::Fused(_) | Status::Refused(_)), "{bone} at 0: the field outline reads it: {fld:?}");
    }
    if let Ok(path) = std::env::var("SPECULA_CUJUS_HOMO_REPORT") {
        // Every station of every bone, by both.
        let mut counts: BTreeMap<(&'static str, &'static str), usize> = BTreeMap::new();
        let mut rows = Vec::new();
        let (mut at_delta_p, mut field_evals, mut part_evals) = (0usize, 0usize, 0usize);
        for (i, b) in m.skeleton.bones().iter().enumerate() {
            for &t in &b.stations {
                let t = f64::from(t);
                let (mesh, fld) = (by_mesh(&m, flesh, i, t, m.delta), by_field(&m, flesh, i, t));
                if let Ok(sec) = section_beside(&m.mesh, flesh, &m.skeleton, i, t, m.delta) {
                    (at_delta_p, field_evals, part_evals) = (at_delta_p + sec.at_delta_p, field_evals + sec.field_evals, part_evals + sec.part_evals);
                }
                *counts.entry(("mesh", mesh.word())).or_default() += 1;
                *counts.entry(("field", fld.word())).or_default() += 1;
                rows.push(format!("{} {t:.4}: mesh {}; field {}{}", b.name, mesh.word(), fld.word(), if mesh.word() == fld.word() { "" } else { "  (differ)" }));
            }
        }
        let mut head: Vec<String> = counts.iter().map(|((who, w), n)| format!("{who} {w}: {n}")).collect();
        head.push(format!("mesh points labelled at delta_P (no certified distance): {at_delta_p}; readings of the body's field {field_evals}, of parts {part_evals}"));
        let _ = std::fs::write(&path, lines.join("\n") + "\n\n" + &head.join("\n") + "\n\n" + &rows.join("\n") + "\n");
    }
}
