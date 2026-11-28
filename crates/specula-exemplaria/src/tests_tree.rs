//! The tree plan's tests (docs/design/EXEMPLARIA.md, "For the plans' lanes", and stage T): the
//! plan built by the real modeller at every number's least and most and at its relation's
//! corner, a soundness search over random accepted kinds, the library's three kinds against
//! their allometry, 32 seeds unlike, budgets, and the plan's ranges inside the generator's.

use crate::kind::Kind;
use crate::plan::{resolve, Resolved};
use crate::plans::tree::PLAN;
use crate::tests_build::ByStyle;
use crate::write::{expand, Expansion};
use crate::{library, Plan};
use specula_core::dmath;
use specula_model::{build, BuildParams, Model, Style};

const STYLE: &str = r##"{ "style": "probe", "materials": { "bark": { "color": "#6a5a48" }, "leaf": { "color": "#4f7a3a" } } }"##;

fn style() -> Style {
    Style::parse(STYLE).unwrap()
}

/// A specimen written and built by the modeller.
fn built(r: &Resolved, seed: Option<u64>, style: &Style) -> Result<(Expansion, Model), String> {
    let x = expand(r, seed, &ByStyle(style), "t").map_err(|e| format!("{e}"))?;
    let m = build(&x.recipe, &BuildParams { seed, ..BuildParams::new(style) }).map_err(|e| format!("{e}\n{}", x.recipe))?;
    Ok((x, m))
}

/// Everything the plan promises of a built specimen: the wood closed (the only open edges are
/// the cards' own, four each), standing on the ground, its top no higher than its height (and
/// what the lean and a card add), and inside its kind's budget.
fn whole(r: &Resolved, seed: Option<u64>, style: &Style) -> Result<Model, String> {
    let (x, m) = built(r, seed, style)?;
    let s = &x.specimen;
    let cards = if s.option("season") == "bare" { 0 } else { dmath::round_f64(s.get("leaf_cards")).max(1.0) as usize };
    if m.open_edges != 4 * cards {
        return Err(format!("{} open edges where {cards} cards have {}\n{}", m.open_edges, 4 * cards, x.recipe));
    }
    let (h, lean) = (s.get("height"), s.get("lean"));
    // What leans above the height: the widest the tree is from its axis, its crown (and the
    // tenth a branch may pass it) or its trunk's base (search 1's random_523: a trunk 9 m across
    // on a tree 0.2 m tall, its rings tilted 6 cm up by a lean under a degree).
    let base = m.extras.stats.iter().find_map(|(_, j)| j.get("base_radius")).and_then(|b| b.as_f64()).unwrap_or(0.0);
    let widest = (specula_model::tree::SLACK * s.get("crown_radius")).max(base);
    // (Twice: the tree is raised by what the lean takes below the ground, at most as much.)
    let reach = h + 2.0 * widest * dmath::sin_f64(lean.to_radians()) + s.get("leaf_card") + 1e-3;
    // Standing on the ground: the wood's lowest point at it (a low card may hang a side below).
    let low = f64::from(m.bounds.min[1]);
    if low > 1e-3 || low < -s.get("leaf_card") - 1e-3 {
        return Err(format!("its lowest point at {} m: it does not stand on the ground\n{}", m.bounds.min[1], x.recipe));
    }
    let top = f64::from(m.bounds.max[1]);
    if !(top <= reach && top >= 0.5 * h * dmath::cos_f64(lean.to_radians())) {
        return Err(format!("its top at {top} m for a height of {h} m (leaning {lean}°)\n{}", x.recipe));
    }
    if let Some(&near) = r.kind.levels.get("near") {
        if m.lods[0].triangle_count() > near as usize {
            return Err(format!("{} triangles over the near level's {near}", m.lods[0].triangle_count()));
        }
    }
    Ok(m)
}

fn trees() -> Vec<Resolved> {
    library::ENTRIES.iter().filter(|e| e.path.starts_with("tree/")).map(|e| e.resolved().unwrap()).collect()
}

/// A kind of the tree plan from fields; refused kinds come back as the error.
fn kind(name: &str, size: &str, numbers: &[(String, String)], rest: &str) -> Result<Resolved, crate::Error> {
    let rows: Vec<String> = numbers.iter().map(|(n, v)| format!(r#""{n}": {v}"#)).collect();
    let text = format!(r#"{{"kind": 1, "name": "{name}", "plan": "tree", "about": "a test tree", "size": {{"dbh": {size}}}, "numbers": {{{}}}{rest}}}"#, rows.join(", "));
    resolve(&Kind::parse(&text).unwrap_or_else(|e| panic!("{name}: {e}\n{text}")), None)
}

fn at(f: &dyn Fn(&crate::plan::NumberDef) -> f64) -> Vec<(String, String)> {
    PLAN.numbers().iter().map(|n| (n.name.to_string(), format!(r#"{{"mean": {}, "own": "x"}}"#, f(n)))).collect()
}

const FIXED: &str = r#"{"mean": 0.3, "unit": "m", "own": "x"}"#;
const NO_TRAIT: &str = r#", "vary": {"crown": {"spread": 0.0, "own": "x"}}"#;

/// Each library tree at its mean and 32 seeds: whole, every seed's recipe and mesh its own.
#[test]
fn the_library_trees_build_whole_at_32_seeds_each_unlike_the_others() {
    let style = style();
    let before = crate::draw::backstops::counts();
    for r in trees() {
        let mut texts = std::collections::BTreeSet::new();
        let mut hashes = std::collections::BTreeSet::new();
        for seed in std::iter::once(None).chain((0..32u64).map(|k| Some(k * 7_919 + 11))) {
            let m = whole(&r, seed, &style).unwrap_or_else(|e| panic!("{} {seed:?}: {e}", r.kind.name));
            texts.insert(expand(&r, seed, &crate::AsNamed, "t").unwrap().recipe);
            hashes.insert(m.hash);
        }
        assert_eq!((texts.len(), hashes.len()), (33, 33), "{}: every seed is a tree of its own", r.kind.name);
    }
    assert_eq!(crate::draw::backstops::counts(), before, "no backstop acted");
}

/// A median from S6's 5% quantile of height (times it) or 95% quantile of crown radius (divided
/// by it): `exp(1.645 σ)`, σ = 0.2 the engine's own spread of `ln h` and `ln cr` about the curve
/// (each kind's note says so).
const MEDIAN: f64 = 1.389_537_176_833_66;

/// The trees are not squat: each kind's mean height at its mean trunk is a central estimate,
/// inside what the derivation gives for a spread of `ln h` from 0.1 to 0.3 about S6's 5% curve
/// (1.18 to 1.64 times it), and not the curve itself (research E1 caveat 3: the 5% quantile).
#[test]
fn each_kinds_height_is_a_median_not_the_five_percent_quantile() {
    let z = 1.644_853_626_951_472_2;
    for (name, a, alpha) in [("pedunculate_oak", -0.5239, 0.7163), ("silver_birch", 0.6952, 0.5490), ("norway_spruce", -0.1753, 0.9113)] {
        let r = library::entry(name).unwrap().resolved().unwrap();
        let s = r.draw(None);
        let quantile = dmath::exp_f64(a + alpha * dmath::ln_f64(100.0 * s.get("trunk_diameter")));
        let (lo, hi) = (quantile * dmath::exp_f64(z * 0.1), quantile * dmath::exp_f64(z * 0.3));
        let h = s.get("height");
        println!("{name}: {h:.2} m at a {:.2} m trunk; S6's 5% curve {quantile:.2} m; the band {lo:.2} to {hi:.2} m", s.get("trunk_diameter"));
        assert!(h >= lo && h <= hi, "{name}: {h} m outside {lo}..{hi} m");
        assert!((MEDIAN - dmath::exp_f64(z * 0.2)).abs() < 1e-12);
    }
}

/// The crowns are not all wide: each kind's mean crown radius at its mean trunk is a central
/// estimate, inside what the derivation gives for a spread of `ln cr` from 0.1 to 0.3 below S6's
/// 95% curve (1.18 to 1.64 times under it), and not the curve itself (research E1 caveat 3).
#[test]
fn each_kinds_crown_is_a_median_not_the_ninety_five_percent_quantile() {
    let z = 1.644_853_626_951_472_2;
    for (name, a, alpha) in [("pedunculate_oak", -1.4370, 0.8157), ("silver_birch", -0.9688, 0.6483), ("norway_spruce", -0.6713, 0.5083)] {
        let r = library::entry(name).unwrap().resolved().unwrap();
        let s = r.draw(None);
        let quantile = dmath::exp_f64(a + alpha * dmath::ln_f64(100.0 * s.get("trunk_diameter")));
        let (lo, hi) = (quantile / dmath::exp_f64(z * 0.3), quantile / dmath::exp_f64(z * 0.1));
        let cr = s.get("crown_radius");
        println!("{name}: a crown radius of {cr:.2} m at a {:.2} m trunk; S6's 95% curve {quantile:.2} m; the band {lo:.2} to {hi:.2} m", s.get("trunk_diameter"));
        assert!(cr >= lo && cr <= hi, "{name}: {cr} m outside {lo}..{hi} m");
    }
}

/// Stage T: a specimen's height and crown are its kind's allometry at its drawn trunk (Pretzsch
/// et al. 2015: `ln y = a + α ln d`, d in cm; the height raised from S6's 5% quantile to a median
/// by [`MEDIAN`], the crown's radius lowered from S6's 95% quantile to one by the same factor),
/// its crown's depth the kind's crown ratio of that height, the crown's two numbers moved
/// together by the seed's `crown` trait and nothing else.
#[test]
fn heights_and_crowns_follow_each_kinds_allometry() {
    // (kind, height a, α, crown radius a, α, crown ratio): research E1 S6 Tables 2 and 4, S24.
    let rows = [("pedunculate_oak", -0.5239, 0.7163, -1.4370, 0.8157, 0.60), ("silver_birch", 0.6952, 0.5490, -0.9688, 0.6483, 0.58), ("norway_spruce", -0.1753, 0.9113, -0.6713, 0.5083, 0.61)];
    for (name, ah, bh, ac, bc, ratio) in rows {
        let r = library::entry(name).unwrap().resolved().unwrap();
        for seed in std::iter::once(None).chain((0..32u64).map(Some)) {
            let s = r.draw(seed);
            let d = s.get("dbh");
            let curve = |a: f64, b: f64| dmath::exp_f64(a + b * dmath::ln_f64(100.0 * d));
            let t = 1.0 + s.traits.iter().find(|x| x.0 == "crown").unwrap().1;
            let close = |got: f64, want: f64, what: &str| assert!((got - want).abs() <= 2e-4 + 1e-4 * want, "{name} {seed:?} {what}: {got} against {want}");
            close(s.get("height"), MEDIAN * curve(ah, bh), "height");
            close(s.get("crown_radius"), curve(ac, bc) / MEDIAN * t, "crown radius");
            close(s.get("crown_depth"), ratio * MEDIAN * curve(ah, bh) * t, "crown depth");
            close(s.get("trunk_diameter"), d, "trunk");
        }
    }
}

/// The library's three trees at their means prune nothing, are whole, and say their build (the
/// figures the lane's report gives: triangles and the work spent).
#[test]
fn each_kind_at_its_mean_prunes_nothing_and_says_its_build() {
    let style = style();
    for r in trees() {
        let m = whole(&r, None, &style).unwrap();
        let (_, j) = m.extras.stats.iter().find(|(_, j)| j.get("op").and_then(|o| o.as_str()) == Some("tree")).unwrap();
        let n = |k: &str| j.get(k).and_then(|v| v.as_u64()).unwrap();
        let pruned = j.get("pruned").unwrap();
        for rule in ["short", "crowded", "thin"] {
            assert_eq!(pruned.get(rule).and_then(|v| v.as_u64()), Some(0), "{}: pruned {rule}", r.kind.name);
        }
        let b = j.get("branches").and_then(|v| v.as_array()).unwrap().iter().map(|v| v.as_u64().unwrap() as u32).collect::<Vec<_>>();
        let (vertices, _) = specula_model::tree::wood_of([b[0], b[1], b[2], b[3]]);
        println!("{}: branches {b:?}, {} wood and {} card triangles, {vertices} wood vertices, work {}", r.kind.name, n("wood_triangles"), n("card_triangles"), n("work"));
    }
}

/// A number of exponent 0 a kind leaves out takes the plan's default as it is (the frame's rule),
/// but the plan's defaults are one spruce's: every library tree sets each such number by its
/// mean, with its own source or anchor.
#[test]
fn every_library_tree_sets_every_number_that_does_not_follow_its_size() {
    for r in trees() {
        for n in PLAN.numbers().iter().filter(|n| n.exponent == 0.0) {
            let set = r.kind.numbers.get(n.name).unwrap_or_else(|| panic!("{} leaves {} out", r.kind.name, n.name));
            assert!(set.mean.is_some(), "{} sets {} by a share", r.kind.name, n.name);
        }
    }
}

/// The plan's ranges lie inside what the generator builds (`specula_model::tree`), so a number
/// the reach accepts is never refused by the modeller.
#[test]
fn the_plans_ranges_lie_inside_the_generators() {
    use specula_model::tree as g;
    let within = |name: &str, [lo, hi]: [f64; 2]| {
        let n = PLAN.numbers().iter().find(|n| n.name == name).unwrap();
        assert!(n.range[0] >= lo && n.range[1] <= hi, "{name}: {:?} outside the generator's {lo}..{hi}", n.range);
    };
    within("height", g::HEIGHT);
    within("trunk_diameter", g::DBH);
    within("crown_depth", g::CROWN);
    within("crown_radius", g::CROWN);
    for k in 1..=3 {
        within(&format!("branches_{k}"), [0.0, f64::from(g::MAX_COUNT[k - 1])]);
        within(&format!("angle_{k}"), g::ANGLE);
        within(&format!("length_{k}"), g::LENGTH);
        within(&format!("aim_{k}"), [0.0, 180.0]);
        within(&format!("pull_{k}"), [0.0, 1.0]);
        within(&format!("divergence_{k}"), [0.0, 360.0]);
    }
    within("angle_1_top", g::ANGLE);
    within("whorl_1", [1.0, 12.0]);
    within("pipe", g::PIPE);
    within("lean", g::LEAN);
    within("spread", [0.0, 45.0]);
    within("leaf_cards", [1.0, f64::from(g::MAX_CARDS)]);
    within("leaf_card", g::LEAF);
    // The mask's repeat, a recipe's `uv_scale`, is 0.01 to 1,000 m.
    let leaf = PLAN.numbers().iter().find(|n| n.name == "leaf_size").unwrap();
    assert!(crate::plans::tree::LEAVES_A_REPEAT * leaf.range[0] >= 0.01 - 1e-12 && crate::plans::tree::LEAVES_A_REPEAT * leaf.range[1] <= 1000.0);
}

/// The plan's ranges are where its geometry breaks, found by building at them: every number at
/// its least, every number at its most, the relation at its corner (the crown as deep as the tree
/// is tall but for the margin), in leaf and bare, every crown shape, every number of orders and
/// both masks; and one step under each least is refused by name.
#[test]
fn the_tree_builds_whole_at_its_limits() {
    let style = style();
    let least = at(&|n| n.range[0]);
    let most = at(&|n| if n.name == "crown_depth" { 199.9 } else { n.range[1] });
    let corner = at(&|n| match n.name {
        "height" => 0.05,
        "crown_depth" => 0.0495,
        _ => n.range[0],
    });
    let tall_corner = at(&|n| match n.name {
        "height" => 200.0,
        "crown_depth" => 199.9995,
        _ => n.range[1],
    });
    let mut count = 0;
    for (label, numbers) in [("least", &least), ("most", &most), ("corner", &corner), ("tall_corner", &tall_corner)] {
        for shape in ["ellipsoid", "dome", "cone", "column"] {
            for (orders, foliage, season) in [("three", "broad", "leaf"), ("two", "needles", "leaf"), ("one", "broad", "bare")] {
                let rest = format!(r#"{NO_TRAIT}, "crown_shape": "{shape}", "orders": "{orders}", "foliage": "{foliage}", "season": "{season}""#);
                let r = kind(label, FIXED, numbers, &rest).unwrap_or_else(|e| panic!("{label} is refused: {e}"));
                for seed in [None, Some(5)] {
                    whole(&r, seed, &style).unwrap_or_else(|e| panic!("{label} {shape} {orders} {season} {seed:?}: {e}"));
                    count += 1;
                }
            }
        }
    }
    assert_eq!(count, 96);
    for n in PLAN.numbers() {
        let step = if n.unit == crate::plan::Unit::Degree { 0.01 } else { 0.0001 };
        let text = format!(r#"{{"kind": 1, "name": "under", "plan": "tree", "about": "x", "numbers": {{"{}": {{"mean": {}, "own": "x"}}}}}}"#, n.name, n.range[0] - step);
        if n.range[0] - step <= 0.0 {
            continue;
        }
        let e = resolve(&Kind::parse(&text).unwrap(), None).unwrap_err();
        assert_eq!((e.code, e.path.clone()), ("outside_plan", format!("numbers.{}.mean", n.name)), "{e}");
    }
    // The relation, past its margin: refused, naming it.
    let past = at(&|n| match n.name {
        "height" => 1.0,
        "crown_depth" => 1.0,
        _ => n.range[0],
    });
    let e = kind("past", FIXED, &past, NO_TRAIT).unwrap_err();
    assert_eq!(e.code, "outside_plan", "{e}");
    assert!(e.relation.as_ref().is_some_and(|x| x.relation == "crown_within_height"), "{e}");
}

/// The soundness search ("For the plans' lanes"): random accepted kinds, any size from a
/// sapling's to a giant's, every number anywhere in its range with exponents, spreads and a
/// crown trait far from the library's: 2,000 draws each with no backstop acting and no relation
/// broken, and the first of them built by the modeller, whole.
#[test]
fn random_accepted_trees_draw_sound_and_build_whole() {
    let (accepted, refused, pruned) = search(17);
    println!("seed 17: {accepted} kinds accepted, {refused} refused; the 40 built pruned {pruned:?} (short, crowded, thin)");
}

/// The same search from ten other seeds (run by hand: `cargo test -p specula-exemplaria --
/// --ignored the_search_holds_from_ten_more_seeds`).
#[test]
#[ignore = "about ten times the soundness search; run by hand when the generator or the plan changes"]
fn the_search_holds_from_ten_more_seeds() {
    for seed in 1..=10 {
        let (accepted, refused, pruned) = search(seed);
        println!("seed {seed}: {accepted} kinds accepted, {refused} refused; the 40 built pruned {pruned:?} (short, crowded, thin)");
    }
}

/// The most random kinds one search tries.
const MAX_TRIES: u64 = 20_000;

/// The soundness search from one seed: the kinds accepted and refused, and what the built ones
/// pruned in all (short, crowded, thin).
fn search(seed: u64) -> (u32, u32, [u64; 3]) {
    let style = style();
    let mut g = specula_core::rng::Rng::new(seed, 0);
    let mut pruned = [0u64; 3];
    let mut f = |lo: f64, hi: f64| lo + (hi - lo) * f64::from(g.f32());
    let before = crate::draw::backstops::counts();
    let (mut accepted, mut refused, mut builds) = (0, 0, 0);
    let shapes = ["ellipsoid", "dome", "cone", "column"];
    // (About one random kind in twenty-five is accepted: the search tries until a hundred are, the
    // first 400 tries those it always made.)
    for i in 0..MAX_TRIES {
        if accepted == 100 {
            break;
        }
        let size = dmath::exp_f64(f(dmath::ln_f64(0.01), dmath::ln_f64(3.0)));
        let sd = size * f(0.0, 0.3);
        let mut numbers = Vec::new();
        for n in PLAN.numbers() {
            let (lo, hi) = (n.range[0], n.range[1]);
            let mean = if n.unit == crate::plan::Unit::Metre { dmath::exp_f64(f(dmath::ln_f64(lo), dmath::ln_f64(hi))) } else { f(lo, hi) };
            let mean = dmath::round_f64(mean * 1e4) / 1e4;
            let mut row = format!(r#"{{"mean": {}"#, mean.max(lo).min(hi));
            if n.unit == crate::plan::Unit::Metre && n.name != "trunk_diameter" && f(0.0, 1.0) < 0.7 {
                row.push_str(&format!(r#", "exponent": {:.3}"#, f(0.2, 1.3)));
            }
            if f(0.0, 1.0) < 0.3 {
                row.push_str(&format!(r#", "spread": {:.3}"#, f(0.0, 0.25)));
            }
            row.push_str(r#", "own": "x"}"#);
            numbers.push((n.name.to_string(), row));
        }
        let shape = shapes[(f(0.0, 4.0) as usize).min(3)];
        let rest = format!(r#", "vary": {{"crown": {{"spread": {:.3}, "own": "x"}}}}, "crown_shape": "{shape}", "orders": "{}", "season": "{}""#, f(0.0, 0.3), ["one", "two", "three"][(f(0.0, 3.0) as usize).min(2)], if f(0.0, 1.0) < 0.5 { "leaf" } else { "bare" });
        let size = format!(r#"{{"mean": {size:.4}, "sd": {sd:.4}, "unit": "m", "own": "x"}}"#);
        match kind(&format!("random_{i}"), &size, &numbers, &rest) {
            Ok(r) => {
                accepted += 1;
                for k in 0..2_000u64 {
                    let s = r.draw(Some(k * 1_000_003 + i));
                    assert!(s.get("height") - s.get("crown_depth") >= 0.0003 - 1e-9, "random_{i} seed {k}: the crown deeper than the tree");
                }
                if builds < 40 {
                    let m = whole(&r, Some(i), &style).unwrap_or_else(|e| panic!("search {seed}, random_{i}: {e}\n{}", r.kind.to_json()));
                    for (_, j) in &m.extras.stats {
                        for (k, rule) in ["short", "crowded", "thin"].iter().enumerate() {
                            pruned[k] += j.get("pruned").and_then(|p| p.get(rule)).and_then(|n| n.as_u64()).unwrap_or(0);
                        }
                    }
                    builds += 1;
                }
            }
            Err(_) => refused += 1,
        }
    }
    assert_eq!(crate::draw::backstops::counts(), before, "search {seed}: no backstop acted over {accepted} kinds");
    assert!(accepted >= 100 && builds == 40, "search {seed}: {accepted} accepted, {refused} refused");
    (accepted, refused, pruned)
}

/// The same seed writes the same text and builds the same mesh, twice.
#[test]
fn the_same_seed_writes_and_builds_the_same_bytes() {
    let style = style();
    for r in trees() {
        let (a, ma) = built(&r, Some(3), &style).unwrap();
        let (b, mb) = built(&r, Some(3), &style).unwrap();
        assert_eq!(a.recipe, b.recipe);
        let category = specula_core::Json::parse(&a.recipe).unwrap().get("category").and_then(|c| c.as_str().map(str::to_string));
        assert_eq!(category.as_deref(), Some("tree"), "{}: a tree's recipe is listed under its plan's category", r.kind.name);
        assert_eq!(ma.hash, mb.hash);
    }
}

/// What a library tree costs at its mean, by level: the modeller's own levels (the plan writes
/// none of its own), each under the kind's near budget, and the counts printed for the record.
#[test]
fn the_library_trees_are_inside_their_budget() {
    let style = style();
    for r in trees() {
        let m = whole(&r, None, &style).unwrap();
        let near = *r.kind.levels.get("near").unwrap() as usize;
        let tris: Vec<usize> = m.lods.iter().map(|l| l.triangle_count()).collect();
        let pruned = m.extras.stats.iter().find_map(|(_, j)| j.get("pruned")).map(|p| p.to_string());
        let branches = m.extras.stats.iter().find_map(|(_, j)| j.get("branches")).map(|p| p.to_string());
        println!("{}: triangles by level {tris:?}, near budget {near}; branches built {branches:?}, pruned {pruned:?}", r.kind.name);
        assert!(tris.iter().all(|t| *t <= near));
    }
}
