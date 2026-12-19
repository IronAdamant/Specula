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

/// A bone of `JOINTS.csv`: its name, head and tail.
type JointRow = (String, [f64; 3], [f64; 3]);

/// The rest rows of the delivery's `JOINTS.csv` (beside the raw folder, in
/// `../reference-models/posed/`) for the body `id`: bone, head and tail, metres, grounded.
pub(crate) fn joints_csv(dir: &std::path::Path, id: &str) -> Option<Vec<JointRow>> {
    let path = dir.parent()?.join("reference-models").join("posed").join("JOINTS.csv");
    let text = super::read_text_capped(&path, 16 << 20).ok()?;
    let mut out = Vec::new();
    for line in text.lines().skip(1) {
        let f: Vec<&str> = line.split(',').collect();
        if f.len() < 11 || f[0] != id || f[1] != "rest" {
            continue;
        }
        let n = |i: usize| f[i].parse::<f64>().expect("a number in JOINTS.csv");
        out.push((f[2].to_owned(), [n(4), n(5), n(6)], [n(7), n(8), n(9)]));
    }
    Some(out)
}

/// The joints (lectio step 4): every bone's head and tail placed by the rig file's rule on each
/// rebuilt check body agrees with the delivery's `JOINTS.csv` rest rows of the body it was made
/// from to 0.1 mm, after one lift in height that is the body's own grounding: the lowest vertex of
/// the body group (helpers left out) taken to the floor.
#[test]
fn the_rig_s_joints_land_where_mpfb_put_them() {
    let Some(dir) = raw_dir("the_rig_s_joints_land_where_mpfb_put_them") else { return };
    let raw = Raw::open(&dir).expect("the raw folder");
    let rig = super::articuli::open(&raw).expect("the rig");
    assert_eq!(rig.len(), 163, "the default rig's bones");
    // On MakeHuman's default body (every slider 0.5, a third of each race), the rule against the
    // rig file's own positions (said, not held: the file does not say what body they are of).
    let default_body = raw.build(&Sliders::default()).expect("the default body");
    let base = super::articuli::place_all(&rig, &default_body.positions);
    let mut base_worst = (0.0f64, String::new());
    for (b, p) in rig.iter().zip(&base) {
        for (got, want) in [(p.head, b.head_default), (p.tail, b.tail_default)] {
            let d = (0..3).map(|k| (got[k] - want[k]).powi(2)).sum::<f64>().sqrt() * 100.0;
            if d > base_worst.0 {
                base_worst = (d, b.name.clone());
            }
        }
    }
    println!("joints on the default body against the rig file's default_position: greatest {:.4} mm ({})", base_worst.0, base_worst.1);
    let mut matched = 0;
    for (name, j) in check_bodies(&dir) {
        let spec = j.get("from_spec").and_then(|s| s.as_str()).expect("from_spec").to_owned();
        let Some(rows) = joints_csv(&dir, &spec) else {
            println!("joints {name}: JOINTS.csv not found beside the raw folder; not checked");
            continue;
        };
        assert_eq!(rows.len(), 163, "{spec}: rest rows");
        let body = raw.build(&Sliders::from_json(&j).expect("sliders")).expect("body");
        let placed = super::articuli::place_all(&rig, &body.positions);
        let lowest_all = body.positions.iter().map(|p| p[1]).fold(f64::MAX, f64::min) * 0.1;
        let lowest_body = body.positions[..13_380].iter().map(|p| p[1]).fold(f64::MAX, f64::min) * 0.1;
        let lift = -lowest_body;
        let (mut worst, mut worst_at, mut lifts) = (0.0f64, String::new(), Vec::new());
        for (bone, head, tail) in &rows {
            let p = placed.iter().find(|p| &p.name == bone).unwrap_or_else(|| panic!("{spec}: bone {bone} is not in the rig"));
            for (ours, theirs, end) in [(p.head, head, "head"), (p.tail, tail, "tail")] {
                let m = [ours[0] * 0.1, ours[1] * 0.1 + lift, ours[2] * 0.1];
                lifts.push(theirs[1] - ours[1] * 0.1);
                let d = (0..3).map(|k| (m[k] - theirs[k]).powi(2)).sum::<f64>().sqrt() * 1000.0;
                if d > worst {
                    worst = d;
                    worst_at = format!("{bone} {end}");
                }
            }
        }
        let (lo, hi) = (lifts.iter().copied().fold(f64::MAX, f64::min), lifts.iter().copied().fold(f64::MIN, f64::max));
        println!(
            "joints {name} (as {spec}): 326 ends, greatest difference {worst:.4} mm at {worst_at}; JOINTS.csv lies {:.6} to {:.6} m above ours unlifted; the body's lowest vertex lifts {lift:.6} m, the lowest of all (helpers too) {:.6} m",
            lo, hi, -lowest_all
        );
        assert!(worst <= 0.1, "{name}: {worst} mm at {worst_at}");
        matched += 1;
    }
    println!("joints: {matched} of 4 check bodies held against JOINTS.csv");
}

/// The tapes (lectio step 6): MakeHuman's twenty tapes measured on the base mesh and on each
/// rebuilt check body agree with the delivery's `MEASUREMENTS.csv` to 0.1 mm (its numbers are
/// given to the hundredth of a centimetre).
#[test]
fn the_tapes_give_the_delivered_measurements() {
    let Some(dir) = raw_dir("the_tapes_give_the_delivered_measurements") else { return };
    let raw = Raw::open(&dir).expect("the raw folder");
    let tapes = super::taeniae::open(&dir, raw.base.positions.len()).expect("the tapes");
    assert_eq!(tapes.len(), 20);
    let text = super::read_text_capped(&dir.join("measure").join("MEASUREMENTS.csv"), 1 << 20).expect("MEASUREMENTS.csv");
    let mut lines = text.lines();
    let header: Vec<&str> = lines.next().expect("a header").split(',').collect();
    let col = |name: &str| header.iter().position(|h| *h == format!("length_cm_{name}")).unwrap_or_else(|| panic!("no column for {name}"));
    let mut bodies: Vec<(String, Vec<[f64; 3]>)> = vec![("base".to_owned(), raw.base.positions.clone())];
    for (name, j) in check_bodies(&dir) {
        bodies.push((name, raw.build(&Sliders::from_json(&j).expect("sliders")).expect("body").positions));
    }
    let rows: Vec<Vec<&str>> = lines.filter(|l| !l.is_empty()).map(|l| l.split(',').collect()).collect();
    assert_eq!(rows.len(), 20);
    let mut worst = (0.0f64, String::new());
    for row in &rows {
        let tape = tapes.iter().find(|t| t.key == row[0]).unwrap_or_else(|| panic!("{} is not in modelling.json", row[0]));
        for (name, pos) in &bodies {
            let want: f64 = row[col(name)].parse().expect("a length");
            let got = tape.length(pos) * 10.0;
            let d = (got - want).abs() * 10.0; // millimetres
            if d > worst.0 {
                worst = (d, format!("{} on {name}: {got:.4} cm against {want:.2}", tape.key));
            }
            assert!(d <= 0.1, "{} on {name}: {got:.4} cm against {want:.2} cm", tape.key);
        }
    }
    println!("tapes: 20 tapes on {} bodies agree with MEASUREMENTS.csv; the greatest difference {:.4} mm ({})", bodies.len(), worst.0, worst.1);
}
