//! The `wheeled` plan built by the modeller (EXEMPLARIA.md, "For the plans' lanes": the tests a
//! plan owes): at every number's least and greatest, at each relation's edge, at random accepted
//! kinds and seeds, and every library kind at its seeds; each body closed, of its parts' volume,
//! with no two parts sharing a face, standing on its wheels, inside the bounds its parts say; the
//! backstops never acting; one step past a least or a relation's edge refused by name.

use crate::kind::Kind;
use crate::plan::resolve;
use crate::plans::wheeled::PLAN;
use crate::tests_build::{mesh_volume, ByStyle};
use crate::write::expand;
use crate::{Plan, Resolved};
use specula_core::Json;
use specula_model::{build, BuildParams, Style};

/// A style with the plan's roles as presets of their own names.
const STYLE: &str = r##"{ "style": "probe", "materials": { "hull": { "color": "#8a3a2e" }, "panel": { "color": "#5a5e62" }, "glass": { "color": "#9cb4c4" }, "tyre": { "color": "#26262a" } } }"##;

/// Two faces of two parts closer than this are one face (the written grid is 0.05 mm).
const SAME: f64 = 2e-5;

/// A part as the modeller builds it: its bounds, its flat faces on each axis, its volume.
struct Solid {
    name: String,
    /// The bone it moves with.
    bone: String,
    /// A cylinder's radius inscribed in its sides (its faces' distance from the axis), or none for a box.
    inner_radius: Option<f64>,
    bounds: [[f64; 2]; 3],
    flat: [bool; 3],
    volume: f64,
}

/// Every part of a written recipe: a box (standing on its bottom face's centre, moved), or a
/// cylinder laid along X by the plan's ops (turned about its axis, laid down, moved: its inner end
/// at the move's x, its axis through the move's y and z), whose only flat faces are its ends.
fn solids(recipe: &str) -> Vec<Solid> {
    let j = Json::parse(recipe).unwrap();
    let num = |v: &Json, i: usize| v.as_array().unwrap()[i].as_f64().unwrap();
    j.get("parts")
        .and_then(Json::as_array)
        .unwrap()
        .iter()
        .map(|p| {
            let name = p.get("name").and_then(Json::as_str).unwrap().to_string();
            let bone = p.get("bones").and_then(Json::as_str).unwrap().to_string();
            let shape = p.get("shape").unwrap();
            let ops = p.get("ops").and_then(Json::as_array).unwrap();
            let by = ops.last().unwrap().get("by").unwrap().clone();
            let (x, y, z) = (num(&by, 0), num(&by, 1), num(&by, 2));
            match shape.get("op").and_then(Json::as_str) {
                Some("box") => {
                    let size = shape.get("size").unwrap();
                    let (sx, sy, sz) = (num(size, 0), num(size, 1), num(size, 2));
                    Solid { name, bone, inner_radius: None, bounds: [[x - sx / 2.0, x + sx / 2.0], [y, y + sy], [z - sz / 2.0, z + sz / 2.0]], flat: [true; 3], volume: sx * sy * sz }
                }
                Some("cylinder") => {
                    assert_eq!(ops.len(), 3, "{name}: turned, laid down, moved");
                    let r = shape.get("radius").and_then(Json::as_f64).unwrap();
                    let h = shape.get("height").and_then(Json::as_f64).unwrap();
                    let n = shape.get("sides").and_then(Json::as_f64).unwrap();
                    let area = 0.5 * n * r * r * specula_core::dmath::sin_f64(std::f64::consts::TAU / n);
                    Solid { name, bone, inner_radius: Some(r * specula_core::dmath::cos_f64(std::f64::consts::PI / n)), bounds: [[x, x + h], [y - r, y + r], [z - r, z + r]], flat: [true, false, false], volume: area * h }
                }
                other => panic!("{name}: a {other:?}"),
            }
        })
        .collect()
}

/// No two parts share a face: two parts either stand apart, or no flat face of one lies in the
/// plane of a flat face of the other.
fn no_shared_face(s: &[Solid]) -> Result<(), String> {
    for (i, p) in s.iter().enumerate() {
        for q in &s[i + 1..] {
            let (a, b) = (&p.bounds, &q.bounds);
            if (0..3).any(|k| a[k][1] < b[k][0] - SAME || b[k][1] < a[k][0] - SAME) {
                continue;
            }
            for k in (0..3).filter(|&k| p.flat[k] && q.flat[k]) {
                for fp in a[k] {
                    for fq in b[k] {
                        if (fp - fq).abs() <= SAME {
                            return Err(format!("{} and {} share a face on axis {k} at {fp}", p.name, q.name));
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

/// One specimen built and held to everything the plan promises.
fn whole(r: &Resolved, seed: Option<u64>, style: &Style) -> Result<(), String> {
    let x = expand(r, seed, &ByStyle(style), "t").map_err(|e| format!("{e}"))?;
    let model = build(&x.recipe, &BuildParams { seed, ..BuildParams::new(style) }).map_err(|e| format!("{e}\n{}", x.recipe))?;
    if model.open_edges != 0 {
        return Err(format!("{} open edges\n{}", model.open_edges, x.recipe));
    }
    let parts = solids(&x.recipe);
    no_shared_face(&parts).map_err(|m| format!("{m}\n{}", x.recipe))?;
    if let Some(p) = parts.iter().find(|p| (0..3).any(|k| p.bounds[k][1] - p.bounds[k][0] <= SAME)) {
        return Err(format!("{} has no volume", p.name));
    }
    let want: f64 = parts.iter().map(|p| p.volume).sum();
    let mesh = mesh_volume(&model.lods[0]);
    if !(mesh > 0.0 && (mesh - want).abs() <= 1e-4 * want) {
        return Err(format!("mesh volume {mesh} against its parts' {want}\n{}", x.recipe));
    }
    // The model's bounds are its parts' (so the cylinders lie where the plan says: along X).
    for k in 0..3 {
        let lo = parts.iter().map(|p| p.bounds[k][0]).fold(f64::INFINITY, f64::min);
        let hi = parts.iter().map(|p| p.bounds[k][1]).fold(f64::NEG_INFINITY, f64::max);
        let (mlo, mhi) = (f64::from(model.bounds.min[k]), f64::from(model.bounds.max[k]));
        let tol = 1e-3 + 1e-5 * hi.abs().max(lo.abs());
        if (mlo - lo).abs() > tol || (mhi - hi).abs() > tol {
            return Err(format!("axis {k}: built {mlo}..{mhi}, its parts {lo}..{hi}"));
        }
    }
    if f64::from(model.bounds.min[1]).abs() > 1e-3 {
        return Err(format!("it does not stand on the ground: {}", model.bounds.min[1]));
    }
    crate::tests::relations_hold(r, &x.specimen)?;
    // Every wheel's centre its radius above the ground, left wheels on the left.
    let s = &x.specimen;
    let rig = model.rig.as_ref().ok_or("no rig")?;
    let wheels: Vec<_> = rig.bones.iter().filter(|b| b.name.starts_with("wheel_")).collect();
    let want_wheels = 2 * axle_count(s.option("axles"));
    if wheels.len() != want_wheels {
        return Err(format!("{} wheels, not {want_wheels}", wheels.len()));
    }
    for b in wheels {
        let [hx, hy, _] = b.head.map(f64::from);
        let left = b.name.ends_with('l');
        if (hy - s.get("wheel_radius")).abs() > 1e-4 || (hx > 0.0) != left || (hx.abs() - s.get("track") / 2.0).abs() > 1e-4 {
            return Err(format!("{} at ({hx}, {hy}) for a wheel of {} on a track of {}", b.name, s.get("wheel_radius"), s.get("track")));
        }
    }
    // Its clips are ones the anim library accepts (review rev-machina/1, finding 5), and over
    // them no wheel passes into another part, posed against posed.
    let anims = x.anims.as_deref().ok_or("no anims")?;
    let set = specula_anim::AnimSet::load(anims, specula_anim::Skeleton::from_rig(rig).map_err(|e| format!("{e}"))?).map_err(|e| format!("the anims are refused: {e}"))?;
    posed_clear(&set, &model.lods[0], &parts)
}

/// How far `p` (in the part's own rest space) lies inside the part: positive inside. A cylinder
/// is taken at its sides' inscribed radius, so a vertex on its faces is not inside.
fn depth(p: [f64; 3], s: &Solid) -> f64 {
    let b = &s.bounds;
    let along = |k: usize| (p[k] - b[k][0]).min(b[k][1] - p[k]);
    match s.inner_radius {
        None => along(0).min(along(1)).min(along(2)),
        Some(ri) => {
            let (cy, cz) = ((b[1][0] + b[1][1]) / 2.0, (b[2][0] + b[2][1]) / 2.0);
            along(0).min(ri - ((p[1] - cy) * (p[1] - cy) + (p[2] - cz) * (p[2] - cz)).sqrt())
        }
    }
}

/// No wheel's vertex enters another part, each posed by its own bone, over every clip (review
/// rev-machina/1, finding 4: the clearance was held at rest only, and posed only at the library's
/// three kinds). The steer clip at nine times (both locks among them), the roll at three. A wheel
/// runs on its own axle by design.
fn posed_clear(set: &specula_anim::AnimSet, mesh: &specula_model::MeshData, parts: &[Solid]) -> Result<(), String> {
    use specula_anim::blend::{sample, Base};
    let skel = &set.skeleton;
    let bone_of: Vec<Option<usize>> = parts.iter().map(|p| skel.find(&p.bone)).collect();
    for (id, clip) in set.clips() {
        let steps = if clip.name == "steer" { 8 } else { 2 };
        let (mut pose, mut m, mut skin) = (skel.rest_pose(), Vec::new(), Vec::new());
        for k in 0..=steps {
            let t = clip.duration * k as f32 / steps as f32;
            sample(skel, clip, set.track_bones(id), t, Base::Rest, &mut pose);
            skel.model_space(&pose, &mut m);
            skel.skin_matrices(&m, &mut skin);
            let inv: Vec<_> = skin.iter().map(specula_anim::math::inverse).collect();
            for (i, pos) in mesh.positions.iter().enumerate() {
                let j = mesh.joints[i][0] as usize;
                let bone = &skel.names[j];
                if !bone.starts_with("wheel_") {
                    continue;
                }
                let p = skin[j].apply_point(*pos);
                let axle = format!("axle_{}", &bone[6..7]);
                for (q, qb) in parts.iter().zip(&bone_of) {
                    let Some(qb) = *qb else { return Err(format!("{} is on no bone of the rig", q.name)) };
                    if q.bone == *bone || q.name == axle {
                        continue;
                    }
                    let Some(back) = &inv[qb] else { return Err(format!("{}'s bone has no inverse", q.name)) };
                    let d = depth(back.apply_point(p).map(f64::from), q);
                    if d > 1e-4 {
                        return Err(format!("{} at {t} s: {bone}'s vertex {i} is {d} m inside {}", clip.name, q.name));
                    }
                }
            }
        }
    }
    Ok(())
}

/// A size with no spread: the numbers are where the test puts them.
const FIXED: &str = r#", "size": {"length": {"mean": 4.3, "unit": "m", "own": "x"}}"#;

fn kind_text(name: &str, rest: &str) -> String {
    format!(r#"{{"kind": 1, "name": "{name}", "plan": "wheeled", "about": "x"{rest}}}"#)
}

fn resolved(text: &str) -> Result<Resolved, crate::error::Error> {
    resolve(&Kind::parse(text).unwrap_or_else(|e| panic!("{text}: {e}")), None)
}

/// Every number set by `f`, with no traits varying.
fn every(f: &dyn Fn(&crate::plan::NumberDef) -> f64) -> String {
    let rows: Vec<String> = PLAN.numbers().iter().map(|n| format!(r#""{}": {{"mean": {}, "own": "x"}}"#, n.name, f(n))).collect();
    format!(r#"{FIXED}, "numbers": {{{}}}, "vary": {{"width": {{"spread": 0.0, "own": "x"}}, "height": {{"spread": 0.0, "own": "x"}}, "wheels": {{"spread": 0.0, "own": "x"}}}}"#, rows.join(", "))
}

/// The motions a kind of `steering` asks for: a roll, and a steer where it steers (so that `whole`
/// poses its wheels over both clips).
fn motions(steering: &str) -> &'static str {
    if steering == "front" { r#", "motion": {"roll": {}, "steer": {}}"# } else { r#", "motion": {"roll": {}}"# }
}

/// Every layout: axles, steering, top.
fn layouts() -> Vec<String> {
    let mut out = Vec::new();
    for axles in ["two", "three", "four"] {
        for steering in ["front", "none"] {
            for top in ["cabin", "bed", "cab_bed", "none"] {
                out.push(format!(r#", "axles": "{axles}", "steering": "{steering}", "top": "{top}"{}"#, motions(steering)));
            }
        }
    }
    out
}

/// The plan's ranges are where its geometry breaks: every number at its least, and at its most
/// (the yielding numbers at theirs, the rest where every relation still holds), in every layout,
/// whole; and one step under each least, refused by name.
#[test]
fn the_wheeled_plan_builds_whole_at_its_limits() {
    let style = Style::parse(STYLE).unwrap();
    let least = every(&|n| n.range[0]);
    let most = every(&|n| n.range[1]);
    for layout in layouts() {
        for (name, numbers) in [("least", &least), ("most", &most)] {
            let r = resolved(&kind_text(name, &format!("{numbers}{layout}"))).unwrap_or_else(|e| panic!("{name}{layout}: {e}"));
            for seed in [None, Some(3)] {
                whole(&r, seed, &style).unwrap_or_else(|m| panic!("{name}{layout} {seed:?}: {m}"));
            }
        }
    }
    let tiny = resolved(&kind_text("least", &least)).unwrap().draw(None);
    assert!(PLAN.numbers().iter().all(|n| tiny.get(n.name) == n.range[0]), "{tiny:?}");
    for n in PLAN.numbers() {
        let text = kind_text("under", &format!(r#"{FIXED}, "numbers": {{"{}": {{"mean": {}, "own": "x"}}}}"#, n.name, n.range[0] - n.unit.step()));
        // (A least one step above zero: a mean of zero is the parser's to refuse.)
        let e = match Kind::parse(&text) {
            Ok(k) => resolve(&k, None).unwrap_err(),
            Err(e) => {
                assert_eq!((e.code, e.path.clone()), ("out_of_range", format!("numbers.{}.mean", n.name)), "{e}");
                continue;
            }
        };
        assert_eq!((e.code, e.path.clone()), ("outside_plan", format!("numbers.{}.mean", n.name)), "{e}");
    }
    // Game-realistic upper and size bounds are enforced by name (no sub-5 cm toy wheels,
    // 20 m mega-wheels, or 100 m hulls).
    for (name, val) in [("wheel_radius", 0.015), ("wheel_radius", 20.0), ("wheel_width", 5.0), ("track", 20.0)] {
        let text = kind_text("out", &format!(r#"{FIXED}, "numbers": {{"{name}": {{"mean": {val}, "own": "x"}}}}"#));
        let e = resolved(&text).unwrap_err();
        assert_eq!((e.code, e.path.clone()), ("outside_plan", format!("numbers.{name}.mean")), "{name} = {val}: {e}");
    }
    for len in [0.05, 100.0] {
        let text = kind_text("size_out", &format!(r#", "size": {{"length": {{"mean": {len}, "unit": "m", "own": "x"}}}}"#));
        let e = resolved(&text).unwrap_err();
        assert_eq!((e.code, e.path.clone()), ("outside_plan", "size.length.mean".to_string()), "length = {len}: {e}");
    }
}

/// Each relation at its edge: its yielding number three steps inside it builds whole in every layout,
/// and two steps outside it the kind is refused, naming the relation. (Where the plan's defaults
/// would break another relation of the same yielding number first, a term is set apart.)
#[test]
fn the_wheeled_plan_builds_whole_at_its_relations_edges() {
    let style = Style::parse(STYLE).unwrap();
    let mean = |n: &str| PLAN.numbers().iter().find(|d| d.name == n).unwrap().share * PLAN.size().mean;
    for rel in PLAN.relations() {
        let mut set: Vec<(&str, f64)> = PLAN.numbers().iter().map(|n| (n.name, crate::draw::round(mean(n.name), n.unit))).collect();
        let put = |set: &mut Vec<(&str, f64)>, n: &str, v: f64| set.iter_mut().find(|x| x.0 == n).unwrap().1 = v;
        match rel.name {
            // The deck's other relation is the stricter one at the defaults; the wheels smaller.
            "frame_has_depth" => put(&mut set, "wheel_radius", 0.05),
            "turns_outside_track" => {
                put(&mut set, "wheel_radius", 0.2);
                put(&mut set, "wheel_width", 0.1);
            }
            // Wheels wider than their radius: at a lock of 45° a steered wheel then sweeps out
            // nearly as far as the relation's bound `r + w/2` (the plan's own wheels, 0.65 of the
            // radius wide, stay well inside it, so a weakened width term would pass there).
            // (The track then wide enough for the frame's relation.)
            "frame_clears_wheels" => put(&mut set, "wheel_width", 0.6),
            "axles_apart_in_group" => {
                put(&mut set, "wheel_width", 0.6);
                put(&mut set, "track", 1.6);
            }
            _ => {}
        }
        // At the greatest lock, where a steered wheel sweeps furthest (the relations that keep
        // wheels clear bound that sweep): `whole` poses them there.
        put(&mut set, "steer_lock", crate::plans::wheeled::MAX_LOCK);
        let get = |set: &Vec<(&str, f64)>, n: &str| set.iter().find(|x| x.0 == n).unwrap().1;
        let (_, cy) = rel.terms.iter().find(|(n, _)| *n == rel.yields).unwrap();
        let others: f64 = rel.terms.iter().filter(|(n, _)| *n != rel.yields).map(|(n, c)| c * get(&set, n)).sum();
        let need = (rel.margin - others) / cy;
        // (Steps of the sum: three inside, two outside, the yielding number rounded to its own.)
        let step = 1e-4 / cy;
        for (k, ok) in [(3.0, true), (-2.0, false)] {
            let v = crate::draw::round(need + k * step, crate::plan::Unit::Metre);
            put(&mut set, rel.yields, v);
            let rows: Vec<String> = set.iter().map(|(n, v)| format!(r#""{n}": {{"mean": {v}, "own": "x"}}"#)).collect();
            let numbers = format!(r#"{FIXED}, "numbers": {{{}}}, "vary": {{"width": {{"spread": 0.0, "own": "x"}}, "height": {{"spread": 0.0, "own": "x"}}, "wheels": {{"spread": 0.0, "own": "x"}}}}"#, rows.join(", "));
            if ok {
                for layout in layouts() {
                    let r = resolved(&kind_text("edge", &format!("{numbers}{layout}"))).unwrap_or_else(|e| panic!("{} at {v}{layout}: {e}", rel.name));
                    whole(&r, None, &style).unwrap_or_else(|m| panic!("{} at {v}{layout}: {m}", rel.name));
                }
            } else {
                let e = resolved(&kind_text("past", &numbers)).unwrap_err();
                assert_eq!((e.code, e.relation.as_ref().map(|b| b.relation.as_str())), ("outside_plan", Some(rel.name)), "{} at {v}: {e}", rel.name);
            }
        }
    }
}

/// A random kind of the plan: sizes from a toy's to a large machine's, shares, exponents,
/// spreads and ranges far from the defaults, random layouts; ratios and the lock by mean.
fn random_kind(seed: u64) -> String {
    let mut g = specula_core::rng::Rng::new(seed, 0x7768_6565_6c73);
    let mut u = || (g.next_u64() >> 11) as f64 / (1u64 << 53) as f64;
    let ln = specula_core::dmath::ln_f64;
    let exp = specula_core::dmath::exp_f64;
    let mut f = Vec::new();
    let mut size_mean = PLAN.size().mean;
    if u() < 0.8 {
        size_mean = exp(ln(0.2) + u() * (ln(30.0) - ln(0.2)));
        let mut row = vec![format!(r#""mean": {size_mean}"#)];
        if u() < 0.8 {
            row.push(format!(r#""sd": {}"#, size_mean * 0.12 * u()));
        }
        if u() < 0.3 {
            row.push(format!(r#""range": [{}, {}]"#, size_mean * (1.0 - 0.3 * u()), size_mean * (1.0 + 0.3 * u())));
        }
        row.push(r#""unit": "m", "own": "x""#.into());
        f.push(format!(r#""size": {{"length": {{{}}}}}"#, row.join(", ")));
    }
    let mut numbers = Vec::new();
    for n in PLAN.numbers() {
        if u() >= 0.6 {
            continue;
        }
        let mut row = Vec::new();
        if n.exponent == 0.0 {
            let [lo, hi] = n.range;
            row.push(format!(r#""mean": {}"#, lo + (hi - lo) * u()));
        } else {
            let share = n.share * exp((u() * 2.0 - 1.0) * ln(2.5));
            row.push(if u() < 0.2 { format!(r#""mean": {}"#, share * size_mean) } else { format!(r#""share": {share}"#) });
            if u() < 0.15 {
                row.push(format!(r#""exponent": {}"#, 0.7 + 0.6 * u()));
            }
            if u() < 0.3 {
                row.push(format!(r#""spread": {}"#, 0.15 * u() * u()));
            }
            if u() < 0.1 {
                let at = share * size_mean;
                row.push(format!(r#""range": [{}, {}]"#, at * (1.0 - 0.4 * u()), at * (1.0 + 0.4 * u())));
            }
        }
        row.push(r#""own": "x""#.into());
        numbers.push(format!(r#""{}": {{{}}}"#, n.name, row.join(", ")));
    }
    if !numbers.is_empty() {
        f.push(format!(r#""numbers": {{{}}}"#, numbers.join(", ")));
    }
    let mut vary = Vec::new();
    for t in ["width", "height", "wheels"] {
        if u() < 0.6 {
            vary.push(format!(r#""{t}": {{"spread": {}, "own": "x"}}"#, 0.12 * u() * u()));
        }
    }
    if !vary.is_empty() {
        f.push(format!(r#""vary": {{{}}}"#, vary.join(", ")));
    }
    let pick = |x: f64, of: &[&str]| of[((x * of.len() as f64) as usize).min(of.len() - 1)].to_string();
    let (axles, steering, top) = (pick(u(), &["two", "three", "four"]), pick(u(), &["front", "none"]), pick(u(), &["cabin", "bed", "cab_bed", "none"]));
    f.push(format!(r#""axles": "{axles}", "steering": "{steering}", "top": "{top}"{}"#, motions(&steering)));
    kind_text("random", &format!(", {}", f.join(", ")))
}

/// The random kinds the parser and the reach accept, from `seed` on, until `n` are found.
fn accepted(n: usize, seed: u64) -> (Vec<Resolved>, u64) {
    let (mut out, mut tried) = (Vec::new(), 0u64);
    while out.len() < n {
        assert!(tried < 200 * n as u64, "{} of {tried} random kinds accepted", out.len());
        let text = random_kind(seed + tried);
        tried += 1;
        if let Ok(r) = resolved(&text) {
            out.push(r);
        }
    }
    (out, tried)
}

/// Random accepted kinds at random seeds: every draw inside the reach the catalogue prints and
/// every relation held, with **no backstop acting** (100,000 draws); and 1,200 of them built by
/// the modeller, each whole.
#[test]
fn random_accepted_wheeled_kinds_draw_inside_their_reach_and_build_whole() {
    let style = Style::parse(STYLE).unwrap();
    let (kinds, tried) = accepted(1_000, 1);
    assert!(kinds.len() * 50 > tried as usize, "{} of {tried} accepted: the random kinds test little", kinds.len());
    let mut g = specula_core::rng::Rng::new(5, 0);
    let before = crate::draw::backstops::counts();
    let mut sizes = (f64::INFINITY, 0.0f64);
    for (i, r) in kinds.iter().enumerate() {
        let reach = r.reach().unwrap();
        for _ in 0..100 {
            let s = r.draw(Some(g.next_u64() >> 11));
            crate::tests::relations_hold(r, &s).unwrap_or_else(|m| panic!("kind {i}: {m}"));
            for (v, b) in std::iter::once(&s.size).chain(&s.numbers).zip(&reach) {
                assert_eq!(v.name, b.name);
                let (lo, hi) = b.printed();
                assert!(v.value >= lo && v.value <= hi, "kind {i}: {} {} outside its printed reach {lo}..{hi}", v.name, v.value);
            }
        }
        if i < 400 {
            for _ in 0..3 {
                let seed = g.next_u64() >> 11;
                whole(r, Some(seed), &style).unwrap_or_else(|m| panic!("kind {i} seed {seed}: {m}\n{}", r.kind.to_json()));
            }
        }
        let l = r.draw(None).size.value;
        sizes = (sizes.0.min(l), sizes.1.max(l));
    }
    let after = crate::draw::backstops::counts();
    assert_eq!((after.0 - before.0, after.1 - before.1), (0, 0), "the backstops acted (held, kept)");
    assert!(sizes.0 < 0.8 && sizes.1 > 20.0, "the kinds span sizes {sizes:?}");
}

/// The library's kinds of this plan: each accepted within the reach's ceiling of work (the
/// figure is printed), and whole at its mean and 32 seeds with no backstop acting; each kind's
/// specimens differ in what the brief asks (proportions, wheel size, body height).
#[test]
fn the_library_wheeled_kinds_build_whole_and_vary() {
    let style = Style::parse(STYLE).unwrap();
    let before = crate::draw::backstops::counts();
    for e in crate::library::ENTRIES.iter().filter(|e| e.path.starts_with("wheeled/")) {
        let r = e.resolved().unwrap();
        let (_, work) = r.reach_within(crate::draw::MAX_REACH_WORK).unwrap();
        // (Measured 2026-11-28: 96, 116 and 96 evaluations; a quarter of the ceiling is room to grow.)
        assert!(work <= crate::draw::MAX_REACH_WORK / 4, "{}: the reach took {work} evaluations", e.name());
        whole(&r, None, &style).unwrap_or_else(|m| panic!("{} at its mean: {m}", e.name()));
        let mut seen = (Vec::new(), Vec::new(), Vec::new());
        for seed in (0..32u64).map(|k| k * 7_919 + 1) {
            whole(&r, Some(seed), &style).unwrap_or_else(|m| panic!("{} seed {seed}: {m}", e.name()));
            let s = r.draw(Some(seed));
            seen.0.push(s.get("wheelbase") / s.get("track"));
            seen.1.push(s.get("wheel_radius"));
            seen.2.push(s.get("deck_height") + s.get("hull_depth"));
        }
        let spread = |v: &[f64]| {
            let (lo, hi) = (v.iter().copied().fold(f64::INFINITY, f64::min), v.iter().copied().fold(0.0, f64::max));
            (hi - lo) / lo
        };
        let (p, w, h) = (spread(&seen.0), spread(&seen.1), spread(&seen.2));
        assert!(p > 0.05 && w > 0.05 && h > 0.05, "{}: specimens alike ({p}, {w}, {h})", e.name());
    }
    assert_eq!(crate::draw::backstops::counts(), before, "no backstop acted");
}

/// A kind the plan accepts writes anims the anim library accepts (review rev-machina/1, finding
/// 5): at four steered axles with every number at its greatest and a roll of Froude 0.01, the
/// roll's duration stays within what the anim library generates for its 14-bone rig (at most
/// `(24,000 / 14 - 1) / 30 = 57.1 s`; with the game-realistic 2.5 m wheel ceiling the natural
/// one-turn roll is ~31.72 s, well inside that limit).
#[test]
fn the_slowest_roll_of_the_largest_rig_is_one_the_anim_library_generates() {
    assert_eq!(crate::plans::wheeled::CLIP_WORK, specula_anim::gen::MAX_CLIP_WORK, "the plan's copy of the anim library's bound");
    let style = Style::parse(STYLE).unwrap();
    let most = every(&|n| n.range[1]);
    let motion = r#", "motion": {"roll": {"froude": 0.01, "own": "x"}, "steer": {}}"#;
    let r = resolved(&kind_text("most", &format!(r#"{most}, "axles": "four", "steering": "front", "top": "cabin"{motion}"#))).unwrap();
    whole(&r, None, &style).unwrap();
    let x = expand(&r, None, &ByStyle(&style), "t").unwrap();
    let anims = Json::parse(x.anims.as_deref().unwrap()).unwrap();
    let roll = anims.get("clips").and_then(Json::as_array).unwrap().iter().find(|c| c.get("name").and_then(Json::as_str) == Some("roll")).unwrap();
    let duration = roll.get("duration").and_then(Json::as_f64).unwrap();
    // 14 bones: (24,000 / 14 rounded down, less one) frames at 30 Hz = 57.1 s; at r = 2.5 m and
    // Froude 0.01, one turn takes 2π·2.5 / √(0.01·9.80665·2.5) ≈ 31.724 s.
    let natural = std::f64::consts::TAU * 2.5 / (0.01 * 9.806_65 * 2.5f64).sqrt();
    assert!(duration <= 1_713.0 / 30.0 && (duration - natural).abs() < 1e-3, "{duration} against {natural}");
}

/// Every roll the plan writes is keyed at least `KEYS_A_TURN` (48) times a turn of its wheels
/// (review rev-machina/2, finding 1: the anim library's default keys a clip at most 120 times a
/// second, so a one-turn roll shorter than 0.4 s had fewer: 12 a turn on a 5 cm cart wheel at
/// Froude 20, which then failed its own `rolling`). At the corners of the wheel's radius (every
/// number at its least, and at its most) and the roll's Froude number (0.01 and 20), each wheel's
/// turn is keyed at least 48 times by the clip the anim library generates; the roll at the least
/// radius and Froude 20 lasts 0.05 s and says its rate. The plan's copies of the anim library's
/// rates are the anim library's.
#[test]
fn every_roll_the_plan_writes_is_keyed_48_times_a_turn() {
    use crate::plans::wheeled::{keys_a_turn_rate, DEFAULT_RATE_MOST, KEYS_A_TURN, MAX_RATE};
    assert_eq!((DEFAULT_RATE_MOST as f32, MAX_RATE as f32, KEYS_A_TURN as f32), (specula_anim::gen::DEFAULT_RATE_MOST, specula_anim::gen::MAX_RATE, specula_anim::gen::KEYS_A_TURN), "the plan's copies of the anim library's rates");
    let style = Style::parse(STYLE).unwrap();
    let mut said = 0;
    for (end, numbers) in [("least", every(&|n| n.range[0])), ("most", every(&|n| n.range[1]))] {
        for fr in [0.01, 20.0] {
            let layout = format!(r#", "axles": "two", "steering": "none", "top": "none", "motion": {{"roll": {{"froude": {fr}, "own": "x"}}}}"#);
            let r = resolved(&kind_text(end, &format!("{numbers}{layout}"))).unwrap_or_else(|e| panic!("{end} at Froude {fr}: {e}"));
            let x = expand(&r, None, &ByStyle(&style), "t").unwrap();
            let model = build(&x.recipe, &BuildParams { seed: None, ..BuildParams::new(&style) }).unwrap();
            let rig = model.rig.as_ref().unwrap();
            let set = specula_anim::AnimSet::load(x.anims.as_deref().unwrap(), specula_anim::Skeleton::from_rig(rig).unwrap()).unwrap();
            let roll = set.clip(set.id("roll").unwrap());
            let wheels: Vec<&str> = rig.bones.iter().map(|b| b.name.as_str()).filter(|n| n.starts_with("wheel_")).collect();
            assert_eq!(wheels.len(), 4, "{end} at Froude {fr}");
            for w in wheels {
                let k = specula_anim::checks::keys_per_turn(roll, w).unwrap_or_else(|| panic!("{end} at Froude {fr}: {w} does not turn"));
                assert!(k >= KEYS_A_TURN as f32 - 1e-3, "{end} at Froude {fr}: {w} keyed {k} times a turn over {} s", roll.duration);
            }
            if keys_a_turn_rate(f64::from(roll.duration)).is_some() {
                said += 1;
            }
            // Within the game-realistic [0.05, 2.5] m wheel range, every corner roll fits inside
            // [0.05, 60] s naturally (~0.100 s at least@Fr 20 to ~31.72 s at most@Fr 0.01), so
            // none needs speed clamping.
            let anims = Json::parse(x.anims.as_deref().unwrap()).unwrap();
            let clip = anims.get("clips").and_then(Json::as_array).unwrap().iter().find(|c| c.get("name").and_then(Json::as_str) == Some("roll")).unwrap();
            let note = clip.get("note").and_then(Json::as_str).unwrap();
            let r = f64::from(rig.bones.iter().find(|b| b.name.starts_with("wheel_")).unwrap().head[1]);
            let (asked, made) = ((fr * 9.806_65 * r).sqrt(), std::f64::consts::TAU * r / f64::from(roll.duration));
            assert!(note.contains(&format!("{asked:.3} m/s")), "{end} at Froude {fr}: {note}");
            assert!(!note.contains("(made "), "{end} at Froude {fr}: {note} (asked {asked}, made {made})");
        }
    }
    assert_eq!(said, 1, "only the least radius at Froude 20 rolls in under 0.4 s");
    // (At the shortest roll the rate is the anim library's most: 48 keys in 0.05 s.)
    assert_eq!(keys_a_turn_rate(0.05), Some(MAX_RATE));
    assert_eq!(keys_a_turn_rate(0.4), None);
    // The anim library's own rule, by which its `mechanism` generator keys a spec with no `rate`
    // (this crate does not depend on the anim library, so the plan keeps a copy): for one turn,
    // the same rate at every duration the plan writes, 0.05 s to 60 s by the ratio's step near
    // the turn and by tenths past it.
    let mut durations: Vec<f64> = (500..6000).map(|k| f64::from(k) * 1e-4).collect();
    durations.extend((6..=600).map(|k| f64::from(k) * 0.1));
    for d in durations {
        assert_eq!(keys_a_turn_rate(d), specula_anim::gen::keys_a_turn_rate(1.0, d), "a roll of {d} s");
    }
}

/// The axles an option's word names.
pub(crate) fn axle_count(word: &str) -> usize {
    match word {
        "three" => 3,
        "four" => 4,
        _ => 2,
    }
}

// ---------------------------------------------------------------------------------------------
// Build item 5 of "The rolling check's limit" (docs/design/EXEMPLARIA.md): `rolling` reads the
// wheels' chains in f64 from the stored keys, its limit raised by the keys' rounding (D1), and
// reports the player's own precision beside it, never in its verdict (D3).

/// The plan's largest bare rig (every number at its most: wheels of 2.5 m; two axles, no steering,
/// no top) and its roll at Froude `fr`, as the plan writes it: the anim set on the built rig, and
/// the anims' text.
fn plans_largest_roll(fr: f64) -> (specula_anim::AnimSet, String) {
    let style = Style::parse(STYLE).unwrap();
    let layout = format!(r#", "axles": "two", "steering": "none", "top": "none", "motion": {{"roll": {{"froude": {fr}, "own": "x"}}}}"#);
    let r = resolved(&kind_text("most", &format!("{}{layout}", every(&|n| n.range[1])))).unwrap_or_else(|e| panic!("Froude {fr}: {e}"));
    let x = expand(&r, None, &ByStyle(&style), "t").unwrap();
    let model = build(&x.recipe, &BuildParams { seed: None, ..BuildParams::new(&style) }).unwrap();
    let rig = model.rig.as_ref().unwrap();
    let radius = rig.bones.iter().find(|b| b.name.starts_with("wheel_")).unwrap().head[1];
    assert!((radius - 2.5).abs() < 1e-3, "the plan's most wheel is 2.5 m: {radius}");
    let anims = x.anims.unwrap();
    (specula_anim::AnimSet::load(&anims, specula_anim::Skeleton::from_rig(rig).unwrap()).unwrap(), anims)
}

/// Every `radius` under a `wheels` list multiplied by `by`.
fn radii_scaled(j: &mut Json, by: f64, under_wheels: bool) {
    match j {
        Json::Obj(pairs) => {
            for (k, v) in pairs.iter_mut() {
                match (k.as_str(), &mut *v) {
                    ("radius", Json::Num(r)) if under_wheels => *r *= by,
                    _ => radii_scaled(v, by, under_wheels || k == "wheels"),
                }
            }
        }
        Json::Arr(items) => items.iter_mut().for_each(|v| radii_scaled(v, by, under_wheels)),
        _ => {}
    }
}

fn detail_of(c: &specula_anim::checks::Check, k: &str) -> f32 {
    c.detail.iter().find(|(n, _)| *n == k).map(|(_, v)| *v).unwrap_or_else(|| panic!("no {k}: {c:?}"))
}

/// D1's worked case: a slide of 1% on the plan's largest wheels (r = 2.5 m) fails at every speed
/// where 1% exceeds the 1 cm/s floor: Froude 0.1 (1.57 m/s, 1% = 1.57 cm/s), 2 (7.00 m/s) and
/// 20 (22.14 m/s). At Froude 0.01 (0.50 m/s), 1% is 0.50 cm/s, below the 1 cm/s floor. Each roll
/// has its wheels said to be larger by 1/0.99 so they turn 0.99 of what rolling needs.
#[test]
fn a_one_per_cent_slide_fails_the_plans_largest_wheels() {
    let rules = specula_anim::checks::MotionRules::default();
    for fr in [0.1, 2.0, 20.0] {
        let (exact, anims) = plans_largest_roll(fr);
        let id = exact.id("roll").unwrap();
        let c = specula_anim::checks::check_rolling(&exact, "plan", id, &rules).checks[0].clone();
        assert!(c.passed, "Froude {fr}: the exact roll: {c:?}");
        let mut j = Json::parse(&anims).unwrap();
        radii_scaled(&mut j, 1.0 / 0.99, false);
        let slid = specula_anim::AnimSet::load(&j.to_string(), exact.skeleton.clone()).unwrap();
        let c = specula_anim::checks::check_rolling(&slid, "plan", slid.id("roll").unwrap(), &rules).checks[0].clone();
        let v = detail_of(&c, "ground_speed_cm_s");
        eprintln!("Froude {fr}: a 1% slide ({} cm/s) reads {} against {} (P_rot {}, P_trans {})", 0.01 * v, c.value, c.limit, detail_of(&c, "precision_rotation_cm_s"), detail_of(&c, "precision_translation_cm_s"));
        assert!(!c.passed, "Froude {fr}: a 1% slide passed: {c:?}");
    }
}

/// D3: the player's two figures are reported and never gate. On the plan's largest roll (r = 2.5 m)
/// at Froude 0.01: `player_rotation_cm_s` is the most, over the frames read, of |the slip read
/// through the engine's f32 player − the slip read in f64|, recomputed here, and is over 0;
/// `player_translation_cm_s` is `2 ulp(X)/span` at its greatest (X the largest coordinate of the
/// root's or the hub's translation at the two samples of the player's pose); and the line's limit
/// is exactly `max(floor, ratio · v) + P_rot + P_trans` at the worst frame (with `P_trans == 0`
/// on this static-hub roll, proving `player_translation_cm_s` does not enter the limit).
#[test]
fn the_players_figures_are_reported_and_never_gate() {
    use specula_anim::blend::{sample, Base};
    let rules = specula_anim::checks::MotionRules::default();
    let (set, _) = plans_largest_roll(0.01);
    let id = set.id("roll").unwrap();
    let rep = specula_anim::checks::check_rolling(&set, "plan", id, &rules);
    let c = &rep.checks[0];
    let (skel, clip, bones) = (&set.skeleton, set.clip(id), set.track_bones(id));
    // The check's frames and interval.
    let n = (specula_core::dmath::ceil(clip.duration * rules.sample_hz) as usize).clamp(2, specula_anim::checks::MAX_FRAMES);
    let dt = clip.duration / n as f32;
    let eps = (0.25 * dt).min(1e-3);
    let in_place = !clip.tracks.iter().zip(bones).any(|(t, &b)| b == 0 && t.channel == specula_anim::Channel::Translation);
    let v = if in_place { f64::from(clip.speed()) } else { 0.0 };
    let wheels: Vec<usize> = skel.names.iter().enumerate().filter(|(_, n)| n.starts_with("wheel")).map(|(b, _)| b).collect();
    let orthonormal = |cols: [[f64; 3]; 3]| {
        let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let x = cols[0].map(|c| c / dot(cols[0], cols[0]).sqrt());
        let along = dot(x, cols[1]);
        let y0 = [cols[1][0] - along * x[0], cols[1][1] - along * x[1], cols[1][2] - along * x[2]];
        let y = y0.map(|c| c / dot(y0, y0).sqrt());
        [x, y, [x[1] * y[2] - x[2] * y[1], x[2] * y[0] - x[0] * y[2], x[0] * y[1] - x[1] * y[0]]]
    };
    // The slip from two hub positions and two frames' columns, the lever r straight down.
    let slip = |h0: [f64; 3], h1: [f64; 3], r0: [[f64; 3]; 3], r1: [[f64; 3]; 3], r: f64, span: f64| {
        let d = |i: usize, k: usize| (0..3).map(|j| r1[j][i] * r0[j][k]).sum::<f64>();
        let w = [0.5 * (d(2, 1) - d(1, 2)), 0.5 * (d(0, 2) - d(2, 0)), 0.5 * (d(1, 0) - d(0, 1))];
        let s = (w[0] * w[0] + w[1] * w[1] + w[2] * w[2]).sqrt();
        let omega = if s == 0.0 { [0.0; 3] } else { w.map(|x| x / s * specula_core::dmath::atan2_f64(s, 0.5 * (d(0, 0) + d(1, 1) + d(2, 2) - 1.0)) / span) };
        let mut hub: [f64; 3] = std::array::from_fn(|i| h1[i] - h0[i]);
        hub[2] += v * span;
        let hub = hub.map(|x| x / span);
        // ω × (0, −r, 0) in the ground plane: (ω_z r, ·, −ω_x r).
        let (x, z) = (hub[0] + omega[2] * r, hub[2] - omega[0] * r);
        (x * x + z * z).sqrt() * 100.0
    };
    let (mut pose, mut before, mut after) = (skel.rest_pose(), Vec::new(), Vec::new());
    let (mut rotation, mut translation) = (0.0f64, 0.0f64);
    for k in 0..=n {
        let t = (k as f32 * dt).min(clip.duration);
        let (t0, t1) = ((t - eps).max(0.0), (t + eps).min(clip.duration));
        let span = f64::from(t1) - f64::from(t0);
        sample(skel, clip, bones, t0, Base::Rest, &mut pose);
        skel.model_space(&pose, &mut before);
        sample(skel, clip, bones, t1, Base::Rest, &mut pose);
        skel.model_space(&pose, &mut after);
        for &b in &wheels {
            let r = f64::from(skel.heads[b][1]);
            let (m0, m1) = (&before[b], &after[b]);
            let wide = |m: &specula_anim::math::Affine| m.cols.map(|c| c.map(f64::from));
            let s32 = slip(m0.t.map(f64::from), m1.t.map(f64::from), orthonormal(wide(m0)), orthonormal(wide(m1)), r, span);
            let (p0, p1) = (specula_anim::checks::chain_pose_f64(skel, clip, bones, b, t0), specula_anim::checks::chain_pose_f64(skel, clip, bones, b, t1));
            let (a0, a1) = (p0[p0.len() - 1].1, p1[p1.len() - 1].1);
            let s64 = slip(a0.t, a1.t, orthonormal(a0.cols), orthonormal(a1.cols), r, span);
            rotation = rotation.max((s32 - s64).abs());
            let most = [m0.t, m1.t, before[0].t, after[0].t].iter().flatten().fold(0.0f32, |m, &x| m.max(x.abs()));
            let ulp = f64::from(f32::from_bits(most.to_bits() + 1)) - f64::from(most);
            translation = translation.max(2.0 * ulp / span * 100.0);
        }
    }
    let (said_rot, said_trans) = (detail_of(c, "player_rotation_cm_s"), detail_of(c, "player_translation_cm_s"));
    eprintln!("the plan's 20 m roll at Froude 0.01: {} against {} cm/s; player_rotation_cm_s {said_rot} (recomputed {rotation}), player_translation_cm_s {said_trans} (recomputed {translation})", c.value, c.limit);
    assert!(rotation > 0.0 && (f64::from(said_rot) - rotation).abs() <= 1e-6 * rotation, "player_rotation_cm_s {said_rot} against {rotation}: {c:?}");
    assert!((f64::from(said_trans) - translation).abs() <= 1e-6 * translation, "player_translation_cm_s {said_trans} against {translation}: {c:?}");
    let by = (rules.rolling_cm_s).max(rules.rolling_ratio * detail_of(c, "hub_speed_cm_s"));
    let limit = by + detail_of(c, "precision_rotation_cm_s") + detail_of(c, "precision_translation_cm_s");
    assert!((c.limit - limit).abs() <= 1e-5 * limit, "the limit {} is not max(floor, ratio v) + P_rot + P_trans = {limit}: {c:?}", c.limit);
    assert!((detail_of(c, "precision_cm_s") - detail_of(c, "precision_rotation_cm_s") - detail_of(c, "precision_translation_cm_s")).abs() <= 1e-6, "{c:?}");
    assert_eq!(detail_of(c, "precision_translation_cm_s"), 0.0, "static hub keeps P_trans at 0 while player_translation_cm_s is reported: {c:?}");
}

// ---------------------------------------------------------------------------------------------
// Deterministic CPU 3-panel visual capture helper for the wheeled library kinds (env-gated on
// `SPECULA_WHEELED_CAPTURES`; returns immediately when unset so normal CI touches no disk).

/// Renders one `MeshData` from 3 orthographic views (3/4 front-left, left side, front) over a
/// grounded reference grid at y = 0 into a 1200×400 RGBA8 PNG. Uses `specula_core::dmath` only.
fn render_wheeled_triptych(mesh: &specula_model::MeshData, bounds: &specula_model::Bounds) -> Vec<u8> {
    use specula_core::dmath::{ceil_f64, floor_f64, sin_cos_f64};
    const PW: usize = 400;
    const PH: usize = 400;
    const W: usize = PW * 3;
    const H: usize = PH;
    let mut rgba = vec![0u8; W * H * 4];
    let mut depth = vec![f64::INFINITY; W * H];
    // Studio background gradient with crisp vertical dividers between panels.
    for y in 0..H {
        let t = y as f64 / (H - 1) as f64;
        let bg = [(222.0 - 24.0 * t) as u8, (227.0 - 22.0 * t) as u8, (234.0 - 18.0 * t) as u8, 255];
        for x in 0..W {
            let p = if x == PW || x == 2 * PW { [152, 160, 170, 255] } else { bg };
            let i = (y * W + x) * 4;
            rgba[i..i + 4].copy_from_slice(&p);
        }
    }
    let bmin = bounds.min.map(f64::from);
    let bmax = bounds.max.map(f64::from);
    let center = [(bmin[0] + bmax[0]) * 0.5, (bmin[1] + bmax[1]) * 0.5, (bmin[2] + bmax[2]) * 0.5];
    let extent = [bmax[0] - bmin[0], bmax[1] - bmin[1], bmax[2] - bmin[2]];
    let diag = (extent[0] * extent[0] + extent[1] * extent[1] + extent[2] * extent[2]).sqrt().max(0.2);
    let scale = (PW as f64 * 0.78) / diag;
    let norm3 = |v: [f64; 3]| -> [f64; 3] {
        let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        if l > 1e-12 { [v[0] / l, v[1] / l, v[2] / l] } else { [0.0, 1.0, 0.0] }
    };
    let dot3 = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let cross3 = |a: [f64; 3], b: [f64; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    let sub3 = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let l_key = norm3([0.45, 0.82, 0.36]);
    let l_fill = norm3([-0.55, 0.35, -0.50]);
    let pad = extent[0].max(extent[2]) * 0.72;
    let gy = -0.0005;
    let g_quad = [
        [center[0] - pad, gy, center[2] - pad],
        [center[0] + pad, gy, center[2] - pad],
        [center[0] + pad, gy, center[2] + pad],
        [center[0] - pad, gy, center[2] + pad],
    ];
    let g_tris = [[g_quad[0], g_quad[1], g_quad[2]], [g_quad[0], g_quad[2], g_quad[3]]];
    // Views: (yaw_deg from +Z toward +X, pitch_deg above horizon).
    let views: [(f64, f64); 3] = [(38.0, 20.0), (90.0, 5.0), (0.0, 8.0)];
    for (panel, &(yaw_deg, pitch_deg)) in views.iter().enumerate() {
        let (sy, cy) = sin_cos_f64(yaw_deg.to_radians());
        let (sp, cp) = sin_cos_f64(pitch_deg.to_radians());
        // Camera looks from `fwd` direction back toward `center`.
        let fwd = [sy * cp, sp, cy * cp];
        let right = norm3(cross3([0.0, 1.0, 0.0], fwd));
        let up = cross3(fwd, right);
        let x_off = panel * PW;
        let project = |p: [f64; 3]| -> [f64; 3] {
            let d = sub3(p, center);
            let sx = (x_off as f64) + (PW as f64) * 0.5 + dot3(d, right) * scale;
            let sy_px = (PH as f64) * 0.52 - dot3(d, up) * scale;
            let z_cam = -dot3(d, fwd);
            [sx, sy_px, z_cam]
        };
        let mut raster = |v: [[f64; 3]; 3], base_rgb: [f64; 3], ground: bool| {
            let p = [project(v[0]), project(v[1]), project(v[2])];
            let area = (p[1][0] - p[0][0]) * (p[2][1] - p[0][1]) - (p[1][1] - p[0][1]) * (p[2][0] - p[0][0]);
            if area.abs() < 1e-6 {
                return;
            }
            let min_x = (floor_f64(p[0][0].min(p[1][0]).min(p[2][0])) as isize).max(x_off as isize);
            let max_x = (ceil_f64(p[0][0].max(p[1][0]).max(p[2][0])) as isize).min((x_off + PW - 1) as isize);
            let min_y = (floor_f64(p[0][1].min(p[1][1]).min(p[2][1])) as isize).max(0);
            let max_y = (ceil_f64(p[0][1].max(p[1][1]).max(p[2][1])) as isize).min((PH - 1) as isize);
            if min_x > max_x || min_y > max_y {
                return;
            }
            let (min_x, max_x, min_y, max_y) = (min_x as usize, max_x as usize, min_y as usize, max_y as usize);
            let inv = 1.0 / area;
            for py in min_y..=max_y {
                let fy = py as f64 + 0.5;
                for px in min_x..=max_x {
                    let fx = px as f64 + 0.5;
                    let w0 = ((p[1][0] - fx) * (p[2][1] - fy) - (p[1][1] - fy) * (p[2][0] - fx)) * inv;
                    let w1 = ((p[2][0] - fx) * (p[0][1] - fy) - (p[2][1] - fy) * (p[0][0] - fx)) * inv;
                    let w2 = 1.0 - w0 - w1;
                    if w0 < -1e-6 || w1 < -1e-6 || w2 < -1e-6 {
                        continue;
                    }
                    let z = w0 * p[0][2] + w1 * p[1][2] + w2 * p[2][2];
                    let idx = py * W + px;
                    if z < depth[idx] {
                        depth[idx] = z;
                        let rgb = if ground {
                            let wx = w0 * v[0][0] + w1 * v[1][0] + w2 * v[2][0];
                            let wz = w0 * v[0][2] + w1 * v[1][2] + w2 * v[2][2];
                            let gx = (wx * 2.0 - floor_f64(wx * 2.0)).min(1.0 - (wx * 2.0 - floor_f64(wx * 2.0)));
                            let gz = (wz * 2.0 - floor_f64(wz * 2.0)).min(1.0 - (wz * 2.0 - floor_f64(wz * 2.0)));
                            let line = if gx < 0.035 || gz < 0.035 { 0.84 } else { 1.0 };
                            [base_rgb[0] * line, base_rgb[1] * line, base_rgb[2] * line]
                        } else {
                            base_rgb
                        };
                        let o = idx * 4;
                        rgba[o] = rgb[0].clamp(0.0, 255.0) as u8;
                        rgba[o + 1] = rgb[1].clamp(0.0, 255.0) as u8;
                        rgba[o + 2] = rgb[2].clamp(0.0, 255.0) as u8;
                        rgba[o + 3] = 255;
                    }
                }
            }
        };
        for tri in g_tris {
            raster(tri, [176.0, 182.0, 190.0], true);
        }
        for tri in mesh.indices.as_chunks::<3>().0 {
            let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
            let v = [mesh.positions[i0].map(f64::from), mesh.positions[i1].map(f64::from), mesh.positions[i2].map(f64::from)];
            let mut n = norm3(cross3(sub3(v[1], v[0]), sub3(v[2], v[0])));
            if dot3(n, fwd) < 0.0 {
                n = [-n[0], -n[1], -n[2]];
            }
            let diff = dot3(n, l_key).max(0.0) * 0.62 + dot3(n, l_fill).max(0.0) * 0.22 + 0.28;
            let c0 = mesh.colors[i0];
            let c1 = mesh.colors[i1];
            let c2 = mesh.colors[i2];
            let rgb = [
                (f64::from(c0[0]) + f64::from(c1[0]) + f64::from(c2[0])) / 3.0 * diff,
                (f64::from(c0[1]) + f64::from(c1[1]) + f64::from(c2[1])) / 3.0 * diff,
                (f64::from(c0[2]) + f64::from(c1[2]) + f64::from(c2[2])) / 3.0 * diff,
            ];
            raster(v, rgb, false);
        }
    }
    specula_core::png::encode_rgba8(W as u32, H as u32, &rgba, specula_core::deflate::Level::Fastest)
}

#[test]
fn capture_wheeled_kinds_when_requested() {
    let Ok(dir) = std::env::var("SPECULA_WHEELED_CAPTURES") else { return };
    if dir.trim().is_empty() {
        return;
    }
    std::fs::create_dir_all(&dir).unwrap();
    let style = Style::parse(STYLE).unwrap();
    for name in ["hand_cart", "small_car", "flatbed_truck"] {
        let entry = crate::library::entry(name).unwrap();
        let r = entry.resolved().unwrap();
        let x = expand(&r, None, &ByStyle(&style), name).unwrap();
        let model = build(&x.recipe, &BuildParams { seed: None, ..BuildParams::new(&style) }).unwrap();
        let png = render_wheeled_triptych(&model.lods[0], &model.bounds);
        assert!(png.len() > 1024 && &png[..8] == b"\x89PNG\r\n\x1a\n", "{name}: bad png");
        let path = std::path::Path::new(&dir).join(format!("{name}.png"));
        std::fs::write(&path, png).unwrap();
    }
}
