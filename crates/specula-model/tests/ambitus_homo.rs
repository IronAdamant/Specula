//! The outline read from the field on a person (docs/design/NERVUS.md, "The outline read from the
//! field"): the median man's thigh, shin, upper arm and forearm at their middles and at the
//! stations where his girths were asked for, read from his body's field with no mesh, each tape
//! an interval that holds the section's tape (resting on caro's slack, counted and tested, not
//! proved), beside the mesh instrument's reading of his built mesh at the same station.
//!
//! **What is asserted, and only that:** where both the field's tape and the mesh's are measured,
//! the mesh's tape lies inside the certified interval widened by the mesh instrument's own stated
//! bound (an estimate on the engine's mesher: NERVUS.md, "What the mesh is to the surface"). The
//! rest is reported, not held: each station is tried at a band of 1 mm, else 1.25, 1.5, 2 or 3 mm; a station
//! refused at every band, or read and not measured (a ray that meets another part first), is a
//! line saying so with its reason; a girth station's tape is said to be within the shape's 2% of
//! his measured girth only where the whole certified interval lies within it, outside only where
//! the whole interval is outside, and not decided otherwise. The mesh's tape less the interval's
//! middle is the mesher's error there.
//! The lines go to the file `SPECULA_AMBITUS_HOMO_REPORT` names when it is set, with each reading's
//! bits (to hold debug against release) and each station's time apart from them.

#![allow(clippy::disallowed_methods, reason = "a test harness: the times reported are measurements outside every result")]
use specula_core::dmath;
use specula_corpus::{Body, Sex};
use specula_model::caro::PartOf;
use specula_model::homo::{self, Homo};
use specula_model::nervus::ambitus::{self, Parts};
use specula_model::nervus::sectio::{section, Skeleton, Welded};
use specula_model::{build, BuildParams, Style};
use std::collections::BTreeMap;
use std::time::Instant;

/// The shape's tolerance on a girth (homo's).
const TOLERANCE: f64 = 0.02;
/// The surface's move under the field's rounding, for the mesh instrument's `δ_P` (as
/// `sectio_homo` takes it: review 2's probe, an estimate).
const SIGMA_D: f64 = 2.8e-4;

fn style() -> Style {
    Style::parse(r##"{ "style": "t", "palette": { "dark": "#202020" }, "materials": { "skin": { "color": "#c8a08a", "roughness": 0.7 } } }"##).unwrap()
}

/// The least `n · r̂` round the section asked for, from the bone's point (an estimate, as
/// `sectio_homo` takes it).
fn kappa(a: f64, front: f64, back: f64, p: f64, offset: [f64; 2]) -> f64 {
    let pw = |x: f64, e: f64| if x == 0.0 { 0.0 } else { dmath::exp_f64(dmath::ln_f64(x.abs()) * e) * x.signum() };
    let mut least = 1.0f64;
    for i in 0..3600 {
        let (s, c) = dmath::sin_cos_f64(2.0 * std::f64::consts::PI * f64::from(i) / 3600.0);
        let v = pw(s, 2.0 / p);
        let b = if v >= 0.0 { front } else { back };
        let (u, vv) = (a * pw(c, 2.0 / p), b * v);
        let g = [pw(u, p - 1.0) / pw(a, p), pw(vv, p - 1.0) / pw(b, p)];
        let q = [offset[0] + u, offset[1] + vv];
        let (gn, rn) = ((g[0] * g[0] + g[1] * g[1]).sqrt(), (q[0] * q[0] + q[1] * q[1]).sqrt());
        if gn > 0.0 && rn > 0.0 {
            least = least.min((g[0] * q[0] + g[1] * q[1]) / (gn * rn));
        }
    }
    least
}

#[test]
fn the_median_mans_limb_outlines_read_from_his_field() {
    let body = Body::typical(Sex::Male);
    let man = Homo::new(&body, &homo::SHAPING);
    let shape = man.recipe(homo::resolution_for(&body));
    let skeleton = Skeleton::of_body(&shape).unwrap();
    let field = man.field().unwrap_or_else(|e| panic!("his field: {e}"));
    let flesh = field.flesh();
    let text = format!(r#"{{ "name": "homo", "lods": [], "parts": [ {{ "name": "flesh", "material": "skin", "shape": {shape} }} ] }}"#);
    let st = style();
    let lib = BTreeMap::new();
    let model = build(&text, &BuildParams { library: Some(&lib), ..BuildParams::new(&st) }).unwrap();
    let mesh = Welded::new(&model.lods[0]).unwrap();
    let stat = model.extras.stats.iter().find(|(_, j)| j.get("cell_m").is_some()).map(|(_, j)| j.clone()).expect("the body's meshing stat");
    let h = stat.get("cell_m").and_then(|c| c.as_f64()).unwrap() + 0.5e-4;

    let mut lines = Vec::new();
    let (mut bits, mut times, mut failures) = (Vec::new(), Vec::new(), Vec::<String>::new());
    for (bone, what, dimension) in [
        ("thigh_l", "thigh", "thigh_circumference"),
        ("shin_l", "calf", "calf_circumference"),
        ("upperarm_l", "upper arm", "biceps_circumference_flexed"),
        ("forearm_l", "forearm", "forearm_circumference_flexed"),
    ] {
        let i = skeleton.find(bone).unwrap();
        // The skeleton numbers its bones as the flesh does.
        let part = field.part(bone).expect("the bone has flesh");
        assert_eq!(flesh.part_of(part), PartOf::Bone(i), "{bone}: the skeleton's numbering is not the flesh's");
        let b = man.bones.iter().find(|b| b.name == bone).unwrap();
        let k = b.stations.iter().position(|s| s.what == what).unwrap();
        let sk = &b.stations[k];
        let girth_t = f64::from(skeleton.bones()[i].stations[k]);
        let p = sk.form.square.unwrap_or(b.square);
        let kap = kappa(sk.half[0], sk.half[1], sk.form.back.unwrap_or(sk.half[1]), p, sk.form.offset);
        let delta = (3.0f64.sqrt() * h + SIGMA_D) / kap;
        let want = body.dimension(dimension).unwrap() / 1000.0;
        for (label, t) in [("middle", 0.5), (what, girth_t)] {
            let start = Instant::now();
            let mut tried = Vec::new();
            let mut got = None;
            for band in [1.0e-3, 1.25e-3, 1.5e-3, 2.0e-3, 3.0e-3] {
                match ambitus::read(flesh, &skeleton, i, t, band, Parts::Own) {
                    Ok(o) => {
                        got = Some(o);
                        break;
                    }
                    Err(e) => tried.push(format!("band {band}: {}", e.why())),
                }
            }
            let secs = start.elapsed().as_secs_f64();
            let head = format!("{bone} at {label} (t {t:.4})");
            let mesh_read = section(&mesh, &skeleton, i, t, delta);
            let mesh_tape = match &mesh_read {
                Ok(sec) => sec.tape.as_ref().map_err(|e| format!("mesh tape not measured: {}", e.why())),
                Err(e) => Err(format!("mesh not measured: {}", e.why())),
            };
            let mesh_text = match &mesh_tape {
                Ok(m) => format!("mesh tape {:.5} (+- {:.4}, its estimate)", m.value(), m.error().unwrap()),
                Err(why) => why.clone(),
            };
            let Some(o) = got else {
                lines.push(format!("{head}: REFUSED at every band: {}; {mesh_text}", tried.join(" / ")));
                times.push(format!("{head}: {secs:.3} s (refused)"));
                continue;
            };
            let spans: Vec<String> = o.spans.iter().map(|s| format!("{:?} {} over {:.3} rad ({} rays)", s.met, s.part, s.to - s.from, s.rays)).collect();
            let spans = if spans.is_empty() { String::new() } else { format!("; spans: {}", spans.join(", ")) };
            let counts = format!("{} rays, {} readings + {} of parts, slack up to {:.2e}", o.rays, o.evaluations, o.part_evaluations, o.most_slack);
            times.push(format!("{head}: {secs:.3} s, {} readings + {} of parts", o.evaluations, o.part_evaluations));
            let tape = match o.tape.as_ref() {
                Ok(tape) => tape,
                Err(e) => {
                    lines.push(format!("{head}, band {}: NOT MEASURED: {}; {mesh_text}; {counts}{spans}", o.band, e.why()));
                    continue;
                }
            };
            let (mid, half) = (tape.value(), tape.error().unwrap());
            let (lo, hi) = (mid - half, mid + half);
            bits.push(format!("{head}: tape {:016x} +- {:016x}, breadth {}, front {}, back {}, mesh {}", mid.to_bits(), half.to_bits(), hex(&o.breadth), hex(&o.front), hex(&o.back), mesh_tape.as_ref().map_or_else(|_| "-".to_string(), |m| format!("{:016x}", m.value().to_bits()))));
            let girth = if label == what {
                let (glo, ghi) = (want * (1.0 - TOLERANCE), want * (1.0 + TOLERANCE));
                // "Within" only where the whole certified interval is.
                let verdict = if lo >= glo && hi <= ghi {
                    "within the 2% tolerance (the whole interval)"
                } else if hi < glo || lo > ghi {
                    "OUTSIDE the 2% tolerance (the whole interval)"
                } else {
                    "not decided: the interval straddles the tolerance's edge"
                };
                format!("; body girth {want:.4} m, tolerance [{glo:.4}, {ghi:.4}]: {verdict}")
            } else {
                String::new()
            };
            let mesh_part = match &mesh_tape {
                Ok(m) => {
                    let off = m.value() - mid;
                    // The mesh's tape must lie in the certified interval widened by the mesh
                    // instrument's own stated bound.
                    if off.abs() > half + m.error().unwrap() {
                        failures.push(format!("{head}: the mesh's tape {} +- {} lies outside the certified [{lo}, {hi}] widened by its bound", m.value(), m.error().unwrap()));
                    }
                    let outside = if m.value() < lo { m.value() - lo } else if m.value() > hi { m.value() - hi } else { 0.0 };
                    format!("; {mesh_text}, mesh less the interval's middle {off:+.5} m, outside the interval by {outside:+.5}")
                }
                Err(why) => format!("; {why}"),
            };
            lines.push(format!(
                "{head}, band {}: tape [{lo:.5}, {hi:.5}] (width {:.2e}), breadth {}, front {}, back {}{girth}{mesh_part}; {counts}{spans}{}",
                o.band,
                hi - lo,
                fmt(&o.breadth),
                fmt(&o.front),
                fmt(&o.back),
                if tried.is_empty() { String::new() } else { format!("; first refused: {}", tried.join(" / ")) }
            ));
        }
    }
    // The report first, so that a failed assertion still leaves it; the readings' bits (for debug
    // against release) and the times are apart from the readings.
    if let Ok(path) = std::env::var("SPECULA_AMBITUS_HOMO_REPORT") {
        let text = format!("{}

[bits]
{}

[times]
{}
", lines.join("
"), bits.join("
"), times.join("
"));
        let _ = std::fs::write(&path, text);
    }
    assert_eq!(lines.len(), 8, "{lines:?}");
    assert!(failures.is_empty(), "{}", failures.join("
"));
}

fn hex(m: &specula_core::numerus::Measured) -> String {
    match m {
        Ok(r) => format!("{:016x} +- {:016x}", r.value().to_bits(), r.error().unwrap_or(f64::NAN).to_bits()),
        Err(_) => "-".into(),
    }
}

fn fmt(m: &specula_core::numerus::Measured) -> String {
    match m {
        Ok(r) => format!("{:.5} +- {:.1e}", r.value(), r.error().unwrap_or(f64::NAN)),
        Err(e) => format!("not measured ({})", e.why()),
    }
}
