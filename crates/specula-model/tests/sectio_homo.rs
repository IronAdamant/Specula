//! The skeleton and the outline read on a person (docs/design/NERVUS.md, "The skeleton and the
//! outline as numbers"): the median man built from his recipe's `body` shape, cut at the stations
//! of his thigh, shin, upper arm and forearm where his girths were asked for.
//!
//! **This test reports; it does not hold the tapes against his body.** The bound each tape carries
//! comes from `δ_P = (√3 h + σ_d) / κ`, and on a mesh the engine's mesher made that is the engine's
//! own estimate, not a proof (NERVUS.md, "What the mesh is to the surface"):
//!
//! - `√3 h` is shown for the mesh's vertices only (each is kept in its cell); for the faces between
//!   them, the weld of the sheet polygons, and the other direction (a surface point near the mesh,
//!   which needs the mesh to separate its samples) it is not shown. The cell `h` is the build's
//!   stat `cell_m`, rounded to 1e-4 m, so half a step is added.
//! - `σ_d`, the surface's move under the field's rounding, is caro's `slack` times its divisor.
//!   The number is review 2's probe of it at these four stations: slack 1.58e-4 to 2.22e-4 m, divisor
//!   1.25, so 2.0e-4 to 2.8e-4 m; [`SIGMA_D`] takes the largest. The slack itself is counted and
//!   tested, not proved line by line (DISTANCE_FIELDS.md 7.6).
//! - `κ` is an estimate, not a bound: the least `n · r̂` of the section the recipe asks for (its
//!   half breadth, its depths in front and behind, its offset and squareness), sampled at 3,600
//!   angles from the bone's point, over `√(1 + g²)` with `g` twice the steepest chord of its sizes
//!   to the neighbouring stations (inside a piece the slope reaches 1.5 to 2 times the chord:
//!   DISTANCE_FIELDS.md 7.1). The meshed surface's own normals are not used.
//!
//! What is asserted: the loop guard refuses no station of any bone, each read with his flesh beside
//! the mesh (`section_beside`); the stations at the head of a limb that joins the trunk are not
//! measured, fused with another part by name ([`the_loop_at_a_limbs_join_with_the_trunk_is_not_measured`]);
//! at each of the four girth stations the loop read holds the bone and its tape is measured. The four
//! lines (the tape, its bound, the body's girth, how far off) go to the file named by
//! `SPECULA_SECTIO_HOMO_REPORT` when it is set.

use specula_core::dmath;
use specula_corpus::{Body, Sex};
use specula_model::homo::{self, Homo};
use specula_model::nervus::sectio::{section_beside, Chosen, Skeleton, Welded};
use specula_model::{build, BuildParams, Model, Style};
use std::collections::BTreeMap;

/// The surface's move under the field's rounding at the four stations, metres: review 2's probe
/// of caro's `slack` (1.58e-4 to 2.22e-4 m) times the divisor 1.25, the largest taken.
const SIGMA_D: f64 = 2.8e-4;

/// The limbs whose head joins the trunk: their station at `t = 0` cuts the limb fused with the
/// trunk, and is not measured (NERVUS.md, "Known fault: a station where the limb is fused with its
/// neighbour", mended by the flesh beside the mesh).
const JOINS_TRUNK: [&str; 4] = ["thigh_l", "thigh_r", "upperarm_l", "upperarm_r"];

fn style() -> Style {
    Style::parse(r##"{ "style": "t", "palette": { "dark": "#202020" }, "materials": { "skin": { "color": "#c8a08a", "roughness": 0.7 } } }"##).unwrap()
}

/// The median man, his recipe's body shape and his build.
fn median_man() -> (Body, Homo, specula_core::Json, Model) {
    let body = Body::typical(Sex::Male);
    let man = Homo::new(&body, &homo::SHAPING);
    let shape = man.recipe(homo::resolution_for(&body));
    let text = format!(r#"{{ "name": "homo", "lods": [], "parts": [ {{ "name": "flesh", "material": "skin", "shape": {shape} }} ] }}"#);
    let s = style();
    let lib = BTreeMap::new();
    let model = build(&text, &BuildParams { library: Some(&lib), ..BuildParams::new(&s) }).unwrap();
    (body, man, shape, model)
}

/// The least `n · r̂` round the section of DISTANCE_FIELDS.md 7.12 seen from the bone's point:
/// half breadth `a`, depth `front` where `V ≥ 0` and `back` below, middle at `offset`, squareness
/// `p`; sampled at 3,600 angles. An estimate (sampled, and of the section asked for).
fn kappa(a: f64, front: f64, back: f64, p: f64, offset: [f64; 2]) -> f64 {
    // |x|^e with its sign (deterministic maths, as the crate's lints ask).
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

/// The median man's thigh, calf, upper-arm and forearm tapes read at their girth stations, each
/// from the loop that holds its bone, and reported beside his measured girths (not held: the
/// bound is an estimate on this mesh, above). The loop guard refuses no station.
#[test]
fn the_median_mans_limb_tapes_are_read_and_reported() {
    let (body, man, shape, model) = median_man();
    let mesh = Welded::new(&model.lods[0]).unwrap();
    let skeleton = Skeleton::of_body(&shape).unwrap();
    let field = man.field().unwrap_or_else(|e| panic!("his field: {e}"));
    let flesh = field.flesh();
    let stat = model.extras.stats.iter().find(|(_, j)| j.get("cell_m").is_some()).map(|(_, j)| j.clone()).expect("the body's meshing stat");
    let h = stat.get("cell_m").and_then(|c| c.as_f64()).unwrap() + 0.5e-4;

    // The loop guard refuses nothing on him: every station of every bone is one closed cycle; the
    // head of a limb that joins the trunk is read and not measured, fused.
    let (mut read, mut fused, mut refused) = (0, 0, Vec::new());
    for (i, b) in skeleton.bones().iter().enumerate() {
        for &t in &b.stations {
            let joins = t == 0.0 && JOINS_TRUNK.contains(&b.name.as_str());
            match section_beside(&mesh, flesh, &skeleton, i, f64::from(t), 3.0f64.sqrt() * h) {
                Err(e) => assert!(!e.why().contains("not one closed cycle") && !joins, "{}@{t}: {}", b.name, e.why()),
                Ok(sec) => {
                    let why = sec.breadth.as_ref().err().map(|e| e.why().to_owned()).unwrap_or_default();
                    assert!(!joins || why.contains("fused with"), "{}@{t}: the head of a limb that joins the trunk is read: {sec:?}", b.name);
                    if why.contains("fused with") {
                        fused += 1;
                        refused.push(why);
                    }
                }
            }
            read += 1;
        }
    }
    assert!(read > 0, "no station read");
    assert!(fused >= JOINS_TRUNK.len(), "{fused} stations fused");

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
        assert!(t > 0.0, "{bone} {what}: a girth station at the limb's head");
        let length = (0..3).map(|c| (b.tail[c] - b.head[c]) * (b.tail[c] - b.head[c])).sum::<f64>().sqrt();
        // The steepest chord of the sizes to the neighbouring stations, doubled (an estimate).
        let neighbours = [k.checked_sub(1), (k + 1 < b.stations.len()).then_some(k + 1)];
        let chord = neighbours
            .iter()
            .flatten()
            .map(|&j| {
                let o = &b.stations[j];
                (0..2).map(|c| (o.half[c] - st.half[c]).abs()).fold(0.0, f64::max) / ((o.t - st.t).abs() * length)
            })
            .fold(0.0, f64::max);
        let g = 2.0 * chord;
        let p = st.form.square.unwrap_or(b.square);
        let kap = kappa(st.half[0], st.half[1], st.form.back.unwrap_or(st.half[1]), p, st.form.offset) / (1.0 + g * g).sqrt();
        let delta = (3.0f64.sqrt() * h + SIGMA_D) / kap;
        let read = section_beside(&mesh, flesh, &skeleton, i, t, delta).unwrap_or_else(|e| panic!("{bone} {what}: not measured: {}", e.why()));
        assert!(matches!(read.chosen, Chosen::Holds), "{bone} {what}: the loop read does not hold the bone");
        // What was read is counted: six for each point's slope, at least two for its distance.
        assert!(read.field_evals >= 8 && read.part_evals > 0 && read.joined_left == 0, "{bone} {what}: field {} and part {} readings, {} joined parts past the cap", read.field_evals, read.part_evals, read.joined_left);
        let tape = read.tape.as_ref().unwrap_or_else(|e| panic!("{bone} {what}: tape not measured: {}", e.why()));
        let e = tape.error().unwrap();
        let want = body.dimension(dimension).unwrap() / 1000.0;
        lines.push(format!(
            "{bone} at {what} (t {t:.4}): tape {:.4} m within an estimated {e:.4} ({:.1}% of it), body {want:.4} m, off {:+.2}%; kappa (estimate) {kap:.3}, g {g:.3}, h {h:.5}, sigma_d {SIGMA_D:e}, loops {}",
            tape.value(),
            e / want * 100.0,
            (tape.value() - want) / want * 100.0,
            read.loops
        ));
    }
    assert_eq!(lines.len(), 4, "{lines:?}");
    if let Ok(path) = std::env::var("SPECULA_SECTIO_HOMO_REPORT") {
        let _ = std::fs::write(&path, lines.join("\n") + "\n\n[not measured, fused]\n" + &refused.join("\n") + "\n");
    }
}

/// NERVUS.md, "Known fault: a station where the limb is fused with its neighbour", mended. At the head of the median man's thigh and upper arm (`t = 0`) the
/// plane cuts the limb fused with the trunk, one closed loop that passes the loop guard, and today
/// it was read and labelled as the limb by `section` (review 2: `thigh_l` at 0, breadth 0.343 m
/// against an asked 0.159, tape 1.019 m). With his flesh beside the mesh it is not measured, since
/// points of the loop are certainly another part's surface (NERVUS.md, "Whose surface").
#[test]
fn the_loop_at_a_limbs_join_with_the_trunk_is_not_measured() {
    let (_, man, shape, model) = median_man();
    let field = man.field().unwrap_or_else(|e| panic!("his field: {e}"));
    let mesh = Welded::new(&model.lods[0]).unwrap();
    let skeleton = Skeleton::of_body(&shape).unwrap();
    for bone in ["thigh_l", "upperarm_l"] {
        let i = skeleton.find(bone).unwrap();
        let read = section_beside(&mesh, field.flesh(), &skeleton, i, 0.0, 0.03);
        let fused = match &read {
            Err(e) => e.why().contains("fused"),
            Ok(sec) => sec.breadth.as_ref().err().is_some_and(|e| e.why().contains("fused")),
        };
        assert!(fused, "{bone} at 0: read as the limb, where its loop is fused with another bone: {read:?}");
    }
}
