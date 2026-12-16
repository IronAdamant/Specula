//! Tests on the real files: MakeHuman's raw folder, named by the environment variable
//! `SPECULA_MAKEHUMAN_RAW` (it is outside this repository and is never named here). Without the
//! variable each test says why and passes, so the gate elsewhere stays green.

use std::path::PathBuf;

use super::crudum::Raw;
use super::mixtura::Sliders;
use super::obj;

/// The raw folder, or `None` (said) when the variable is not set.
pub(crate) fn raw_dir(test: &str) -> Option<PathBuf> {
    match std::env::var_os("SPECULA_MAKEHUMAN_RAW") {
        Some(d) if !d.is_empty() => Some(PathBuf::from(d)),
        _ => {
            println!("{test}: skipped: SPECULA_MAKEHUMAN_RAW is not set (MakeHuman's raw folder, outside the repository)");
            None
        }
    }
}

/// The check bodies of the folder: each `check/NAME.json` with sliders, its JSON and its name.
pub(crate) fn check_bodies(dir: &std::path::Path) -> Vec<(String, specula_core::json::Json)> {
    let mut out = Vec::new();
    let mut names: Vec<PathBuf> = std::fs::read_dir(dir.join("check")).expect("the check folder").map(|e| e.expect("an entry").path()).collect();
    names.sort();
    for p in names {
        if p.extension().is_none_or(|e| e != "json") {
            continue;
        }
        let text = super::read_text_capped(&p, 1 << 20).expect("a check body's JSON");
        let j = super::parse_json(&text, "check body").expect("JSON");
        if j.get("sliders").is_some() {
            let name = p.file_stem().expect("a name").to_string_lossy().into_owned();
            out.push((name, j));
        }
    }
    out
}

/// The proof (lectio step 3): each check body rebuilt from its sliders agrees with its `.obj` to
/// 0.001 mm or better at every vertex, and its stack is the one MPFB loaded, name for name and
/// weight for weight (to the six decimals it was written with).
#[test]
fn the_four_check_bodies_are_rebuilt_to_a_thousandth_of_a_millimetre() {
    let Some(dir) = raw_dir("the_four_check_bodies_are_rebuilt_to_a_thousandth_of_a_millimetre") else { return };
    let raw = Raw::open(&dir).expect("the raw folder");
    let bodies = check_bodies(&dir);
    assert_eq!(bodies.len(), 4, "four check bodies");
    let body_count = raw.group("body").expect("body group").len();
    for (name, j) in &bodies {
        let s = Sliders::from_json(j).expect("sliders");
        let body = raw.build(&s).expect("the body");
        // The stack against MPFB's own.
        let theirs: Vec<(String, f64)> = j
            .get("resolved_target_stack_from_blender_shape_keys")
            .and_then(|a| a.as_array())
            .expect("the stack MPFB loaded")
            .iter()
            .map(|e| {
                let t = e.get("target").and_then(|t| t.as_str()).expect("target");
                (t.strip_prefix("macrodetail-").unwrap_or(t).to_owned(), e.get("weight").and_then(|w| w.as_f64()).expect("weight"))
            })
            .collect();
        let short = |n: &str| n.rsplit('/').next().unwrap_or(n).to_owned();
        let mut ours: Vec<(String, f64)> = body.stack.iter().map(|(n, w)| (short(n), *w)).collect();
        let mut sorted = theirs.clone();
        ours.sort_by(|a, b| a.0.cmp(&b.0));
        sorted.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(ours.iter().map(|p| &p.0).collect::<Vec<_>>(), sorted.iter().map(|p| &p.0).collect::<Vec<_>>(), "{name}: the stack's names");
        let weight_diff = ours.iter().zip(&sorted).map(|(a, b)| (a.1 - b.1).abs()).fold(0.0, f64::max);
        assert!(weight_diff <= 5e-7, "{name}: a weight differs from MPFB's by {weight_diff}");
        // Every vertex against the check body's file.
        let check = obj::open(&dir.join("check").join(format!("{name}.obj")), &obj::Limits::default()).expect("the check body's obj");
        assert_eq!(check.positions.len(), body.positions.len(), "{name}: vertex count");
        let mut worst = (0.0f64, 0usize);
        let mut body_worst = 0.0f64;
        let mut sum = 0.0;
        for (i, (a, b)) in body.positions.iter().zip(&check.positions).enumerate() {
            // Decimetres to millimetres.
            let d = ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt() * 100.0;
            sum += d;
            if d > worst.0 {
                worst = (d, i);
            }
            if i < body_count {
                body_worst = body_worst.max(d);
            }
        }
        let group = raw.groups.iter().filter(|(g, v)| !matches!(g.as_str(), "Left" | "Right" | "Mid" | "HelperGeometry" | "JointCubes") && v.binary_search(&(worst.1 as u32)).is_ok()).map(|(g, _)| g.as_str()).collect::<Vec<_>>();
        println!(
            "proof {name}: {} targets, stack weights within {weight_diff:.1e} of MPFB's; greatest difference {:.6} mm at vertex {} ({}), mean {:.6} mm, body only {:.6} mm",
            body.stack.len(),
            worst.0,
            worst.1,
            group.join(", "),
            sum / body.positions.len() as f64,
            body_worst
        );
        assert!(worst.0 <= 0.001, "{name}: {:.6} mm at vertex {}", worst.0, worst.1);
    }
}

/// The body's triangles are the `body` group's quads, and none touches a helper vertex.
#[test]
fn the_reference_body_has_no_helper_geometry() {
    let Some(dir) = raw_dir("the_reference_body_has_no_helper_geometry") else { return };
    let raw = Raw::open(&dir).expect("the raw folder");
    let tris = raw.body_triangles().expect("the body's triangles");
    let body = raw.group("body").expect("body");
    let last = *body.last().expect("a vertex");
    assert_eq!((body.len(), last as usize + 1), (13_380, 13_380), "the body is vertices 0 to 13379");
    assert!(tris.iter().flatten().all(|&v| v <= last));
    let helpers: Vec<&str> = raw.groups.iter().filter(|(g, _)| g.starts_with("helper-") || g.starts_with("joint-")).map(|(g, _)| g.as_str()).collect();
    assert!(helpers.contains(&"helper-genital"));
    for (g, verts) in raw.groups.iter().filter(|(g, _)| g.starts_with("helper-") || g.starts_with("joint-")) {
        assert!(verts.iter().all(|&v| v > last), "{g} shares a vertex with the body");
    }
    println!("body: {} triangles from {} vertices; {} helper and joint groups left out", tris.len(), body.len(), helpers.len());
}
