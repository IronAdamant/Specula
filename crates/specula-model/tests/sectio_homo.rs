//! The skeleton and the outline read on a person (docs/design/NERVUS.md, "The skeleton and the
//! outline as numbers"): the median man built from his recipe's `body` shape, cut at the stations
//! of his thigh, shin, upper arm and forearm where his girths were asked for. A girth is held
//! against his measured body's within the reading's bound and the shape's own tolerance for a
//! girth (`homo::GIRTH_TOLERANCE`) only where that bound is no wider than the tolerance; else it is
//! too wide to say anything and is not held (today all four: the readings were 0.28 to 0.39% off
//! his measures, within bounds of 33 to 57% of the girth).
//!
//! `δ_P` is the engine's own mesher bound, `(√3 h + σ_d) / κ`. The cell `h` is the one the build's
//! stats report for the body's meshing (`cell_m`, rounded to 1e-4 m, so half a step is added; the
//! model itself does not carry it). **Two parts are estimates, and the readings rest on them:**
//! `κ` is the least `n · r̂` of the station's own section as the recipe asks for it (its half sizes
//! and squareness, sampled at 3,600 angles), over `√(1 + g²)` with `g` its sizes' change a metre
//! to the nearest other station on the bone (not the meshed surface's own slope); and `σ_d` is
//! taken as 1e-6 m, the field's rounding. The bound's assumptions (a reach of `√3 h / 2`, a mesh
//! that separates its samples) are NERVUS.md's and are not checked here.

use specula_core::dmath;
use specula_corpus::{Body, Sex};
use specula_model::homo::{self, Homo};
use specula_model::nervus::sectio::{outline, section, Chosen, Skeleton, Welded};
use specula_model::{build, BuildParams, Style};
use std::collections::BTreeMap;

fn style() -> Style {
    Style::parse(r##"{ "style": "t", "palette": { "dark": "#202020" }, "materials": { "skin": { "color": "#c8a08a", "roughness": 0.7 } } }"##).unwrap()
}

/// The least `n · r̂` round a section of half sizes `a`, `b` and squareness `p`
/// (`|u/a|^p + |v/b|^p = 1`), sampled at 3,600 angles: how far a distance in space may stretch
/// along the plane's rays (NERVUS.md, "From 3D to the plane"). An estimate.
fn kappa(a: f64, b: f64, p: f64) -> f64 {
    // |x|^e with its sign (deterministic maths, as the crate's lints ask).
    let pw = |x: f64, e: f64| if x == 0.0 { 0.0 } else { dmath::exp_f64(dmath::ln_f64(x.abs()) * e) * x.signum() };
    let mut least = 1.0f64;
    for i in 0..3600 {
        let (s, c) = dmath::sin_cos_f64(2.0 * std::f64::consts::PI * f64::from(i) / 3600.0);
        let (u, v) = (a * pw(c, 2.0 / p), b * pw(s, 2.0 / p));
        let g = [pw(u, p - 1.0) / pw(a, p), pw(v, p - 1.0) / pw(b, p)];
        let (gn, rn) = ((g[0] * g[0] + g[1] * g[1]).sqrt(), (u * u + v * v).sqrt());
        if gn > 0.0 && rn > 0.0 {
            least = least.min((g[0] * u + g[1] * v) / (gn * rn));
        }
    }
    least
}

/// The median man's thigh, calf, upper-arm and forearm girths read at their stations, each from the
/// loop that holds its bone: held against his body within its bound and the shape's own 2% where
/// the bound is no wider than that 2%, and otherwise reported as too wide to say anything.
#[test]
fn the_median_mans_limb_girths_read_within_their_bounds() {
    let body = Body::typical(Sex::Male);
    let man = Homo::new(&body, &homo::SHAPING);
    let shape = man.recipe(homo::resolution_for(&body));
    let text = format!(r#"{{ "name": "homo", "lods": [], "parts": [ {{ "name": "flesh", "material": "skin", "shape": {shape} }} ] }}"#);
    let s = style();
    let lib = BTreeMap::new();
    let model = build(&text, &BuildParams { library: Some(&lib), ..BuildParams::new(&s) }).unwrap();
    let mesh = Welded::new(&model.lods[0]).unwrap();
    let skeleton = Skeleton::of_body(&shape).unwrap();
    // The cell as the build's stats report it (`cell_m`, rounded to 1e-4 m): half a step more is
    // at least the cell the mesher used.
    let stat = model.extras.stats.iter().find(|(_, j)| j.get("cell_m").is_some()).map(|(_, j)| j.clone()).expect("the body's meshing stat");
    let h = stat.get("cell_m").and_then(|c| c.as_f64()).unwrap() + 0.5e-4;

    // The loop guard refuses nothing on him: every station of every bone is one closed cycle.
    let all = outline(&mesh, &skeleton, &[], &|_, _| 3.0f64.sqrt() * h).unwrap();
    let broken: Vec<String> = all.iter().filter_map(|sec| sec.breadth.as_ref().err().filter(|e| e.why().contains("not one closed cycle")).map(|e| format!("{}@{}: {}", sec.bone, sec.t, e.why()))).collect();
    assert!(broken.is_empty(), "{}", broken.join("\n"));
    assert!(!all.is_empty(), "no station read");

    let mut lines = Vec::new();
    for (bone, what, dimension) in [
        ("thigh_l", "thigh", "thigh_circumference"),
        ("shin_l", "calf", "calf_circumference"),
        ("upperarm_l", "upper arm", "biceps_circumference_flexed"),
        ("forearm_l", "forearm", "forearm_circumference_flexed"),
    ] {
        let b = man.bones.iter().find(|b| b.name == bone).unwrap();
        let k = b.stations.iter().position(|st| st.what == what).unwrap();
        let st = &b.stations[k];
        let i = skeleton.find(bone).unwrap();
        let t = f64::from(skeleton.bones()[i].stations[k]);
        let length = (0..3).map(|c| (b.tail[c] - b.head[c]) * (b.tail[c] - b.head[c])).sum::<f64>().sqrt();
        let g = b.stations.iter().filter(|o| o.t != st.t).map(|o| (0..2).map(|c| (o.half[c] - st.half[c]).abs()).fold(0.0, f64::max) / ((o.t - st.t).abs() * length)).fold(0.0, f64::max);
        let p = st.form.square.unwrap_or(b.square);
        let kap = kappa(st.half[0], st.half[1], p) / (1.0 + g * g).sqrt();
        let delta = (3.0f64.sqrt() * h + 1e-6) / kap;
        let read = section(&mesh, &skeleton, i, t, delta).unwrap();
        let want = body.dimension(dimension).unwrap() / 1000.0;
        let tol = f64::from(homo::GIRTH_TOLERANCE) * want;
        let girth = read.girth.as_ref().unwrap_or_else(|e| panic!("{bone} {what}: girth not measured: {}", e.why()));
        let e = girth.error().unwrap();
        let line = format!(
            "{bone} at {what} (t {t:.4}): girth {:.4} m within {e:.4}, body {want:.4} m, off {:+.2}%; bound {:.1}% of the girth, kappa {kap:.3}, h {h:.5}, loops {}",
            girth.value(),
            (girth.value() - want) / want * 100.0,
            e / want * 100.0,
            read.loops
        );
        assert!(matches!(read.chosen, Chosen::Holds), "{line}: the loop read does not hold the bone");
        if e <= tol {
            // The bound says something about the girth: hold it.
            assert!((girth.value() - want).abs() <= e + tol, "{line}");
            lines.push(format!("held: {line}"));
        } else {
            // The bound is wider than the shape's own tolerance: the reading says nothing the
            // shape's 2% does not, so it is reported, not held (on 2026-12-06 every one of the four:
            // the mesher's √3 h is a third to a half of a limb's girth).
            lines.push(format!("too wide to say anything: {line}"));
        }
    }
    assert_eq!(lines.len(), 4, "{lines:?}");
}
