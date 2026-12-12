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
    let cards = if s.option("season") == "bare" { 0 } else { crate::plans::tree::sprays(s.get("leaf_cards")) as usize };
    if m.open_edges != 4 * cards {
        return Err(format!("{} open edges where {cards} cards have {}\n{}", m.open_edges, 4 * cards, x.recipe));
    }
    let (h, lean) = (s.get("height"), s.get("lean"));
    // What leans above the height: the widest the tree is from its axis, its crown (and the
    // tenth a branch may pass it) or its trunk's base (search 1's random_523: a trunk 9 m across
    // on a tree 0.2 m tall, its rings tilted 6 cm up by a lean under a degree).
    let base = m.extras.stats.iter().find_map(|(_, j)| j.get("base_radius")).and_then(|b| b.as_f64()).unwrap_or(0.0);
    let widest = (specula_model::tree::SLACK * s.get("crown_radius")).max(base);
    // Upright, everything lies under the height and a card, and within the widest and a card of
    // the axis: the lean lifts that far by its sine, and a raise by what it takes below the
    // ground is at most as much again (random_1035: cards 3.6 m on a tree 0.2 m tall).
    let card = s.get("leaf_card");
    let reach = h + card + (2.0 * widest + card) * dmath::sin_f64(lean.to_radians()) + 1e-3;
    // Standing on the ground: its lowest point no higher than a millimetre and at most
    // `2 r sin(lean)` below, `r` the foot's widest (a low card may hang a side below). (That no
    // point of the foot is above the ground and its axis is `r sin(lean)` below it, the generator's
    // test holds: `a_leaning_trees_foot_stands_on_the_ground`.)
    let low = f64::from(m.bounds.min[1]);
    let sunk = 2.0 * base * dmath::sin_f64(lean.to_radians());
    if low > 1e-3 || low < -sunk - s.get("leaf_card") - 1e-3 {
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

/// The library's trees are open-grown (the owner, 2026-11-28: "Open grown will do"): each kind's
/// height and crown radius are S6's quantile curves themselves, the 5% of height and the 95% of
/// crown radius, which research E1 reads as open-grown (section 4: "as for open-grown trees",
/// "open-grown maximum crown"; caveat 3), at the specimen's drawn trunk, and its crown's depth
/// the kind's own open-grown crown ratio of that height (the engine's own: E1 has none), the
/// crown's two numbers moved together by the seed's `crown` trait and nothing else.
#[test]
fn heights_and_crowns_are_each_kinds_open_grown_allometry() {
    // (kind, height a, α, crown radius a, α, open-grown crown ratio): research E1 S6 Tables 2
    // and 4; the ratios the kinds' own.
    let rows = [("pedunculate_oak", -0.5239, 0.7163, -1.4370, 0.8157, 0.75), ("silver_birch", 0.6952, 0.5490, -0.9688, 0.6483, 0.83), ("norway_spruce", -0.1753, 0.9113, -0.6713, 0.5083, 0.92)];
    for (name, ah, bh, ac, bc, ratio) in rows {
        let r = library::entry(name).unwrap().resolved().unwrap();
        for seed in std::iter::once(None).chain((0..32u64).map(Some)) {
            let s = r.draw(seed);
            let d = s.get("dbh");
            let curve = |a: f64, b: f64| dmath::exp_f64(a + b * dmath::ln_f64(100.0 * d));
            let t = 1.0 + s.traits.iter().find(|x| x.0 == "crown").unwrap().1;
            let close = |got: f64, want: f64, what: &str| assert!((got - want).abs() <= 2e-4 + 1e-4 * want, "{name} {seed:?} {what}: {got} against {want}");
            close(s.get("height"), curve(ah, bh), "height");
            close(s.get("crown_radius"), curve(ac, bc) * t, "crown radius");
            close(s.get("crown_depth"), ratio * curve(ah, bh) * t, "crown depth");
            close(s.get("trunk_diameter"), d, "trunk");
        }
    }
}

/// The tolerances the open-grown measures are answered within (the plan's): the top within the
/// lean's reach and a card of the height; the trunk's diameter at breast height the one given;
/// the lowest branch within a quarter of a whorl's spacing above the crown's base, the bare
/// leader between three quarters of a spacing and one; the crown's reach from the trunk (wood
/// and cards) between half its radius and a tenth past it and a card; the height over the
/// trunk's diameter as the numbers make it.
#[test]
fn each_kinds_tree_answers_its_open_grown_numbers_at_five_seeds() {
    let style = style();
    for r in trees() {
        for seed in 1..=5u64 {
            let (x, m) = built(&r, Some(seed), &style).unwrap();
            let s = &x.specimen;
            let (h, d, depth, cr, card) = (s.get("height"), s.get("trunk_diameter"), s.get("crown_depth"), s.get("crown_radius"), s.get("leaf_card"));
            let stat = |k: &str| m.extras.stats.iter().find_map(|(_, j)| j.get(k)).and_then(|v| v.as_f64()).unwrap();
            let name = &r.kind.name;
            let lean = dmath::sin_f64(s.get("lean").to_radians());
            let top = f64::from(m.bounds.max[1]);
            assert!(top <= h + 2.0 * (1.1 * cr) * lean + card && top >= h * (1.0 - lean) - 1e-3 - 0.05 * h, "{name} {seed}: top {top} for {h}");
            assert!((stat("breast_radius") - 0.5 * d).abs() <= 1e-5, "{name} {seed}: breast radius {}", stat("breast_radius"));
            // The whorls' spacing, as the generator shares the crown (`tree::TreeSpec::whorls`).
            let base = (h - depth).min(0.8 * h).max(0.02 * h);
            let nodes = dmath::ceil_f64(dmath::round_f64(s.get("branches_1")) / dmath::round_f64(s.get("whorl_1")));
            let gap = (h - base) / nodes;
            let (low, leader) = (stat("lowest_branch"), stat("leader"));
            assert!(low >= base - 1e-4 && low <= base + 0.25 * gap + 1e-4, "{name} {seed}: lowest branch at {low} for a crown base of {base} (spacing {gap})");
            assert!(leader >= 0.75 * gap - 1e-4 && leader <= gap + 1e-4, "{name} {seed}: a leader of {leader} for a spacing of {gap}");
            let reach = m.lods[0].positions.iter().map(|p| dmath::hypot_f64(f64::from(p[0]), f64::from(p[2]))).fold(0.0, f64::max);
            assert!(reach >= 0.5 * cr && reach <= 1.1 * cr + card + h * lean, "{name} {seed}: a crown reaching {reach} m for a radius of {cr}");
            let slender = h / d;
            assert!(slender > 10.0 && slender < 80.0, "{name} {seed}: {slender} times as tall as its trunk is wide");
        }
    }
}

/// The library's three trees at their means prune nothing and are whole.
#[test]
fn each_kind_at_its_mean_prunes_nothing() {
    let style = style();
    for r in trees() {
        let m = whole(&r, None, &style).unwrap();
        let (_, j) = m.extras.stats.iter().find(|(_, j)| j.get("op").and_then(|o| o.as_str()) == Some("tree")).unwrap();
        let pruned = j.get("pruned").unwrap();
        for rule in ["short", "crowded", "thin", "bent", "orphaned"] {
            assert_eq!(pruned.get(rule).and_then(|v| v.as_u64()), Some(0), "{}: pruned {rule}", r.kind.name);
        }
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
    assert!(PLAN.size().range[0] >= g::DBH[0] && PLAN.size().range[1] <= g::DBH[1], "size: {:?} outside {:?}", PLAN.size().range, g::DBH);
    let slender = PLAN.relations().iter().find(|r| r.name == "trunk_holds_height").expect("trunk_holds_height relation");
    assert_eq!(slender.terms, &[("trunk_diameter", g::MAX_SLENDERNESS), ("height", -1.0)]);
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
    within("aim_1_top", [0.0, 180.0]);
    within("flare", g::FLARE);
    // The flare's height is a share of the trunk's diameter: at the most of both, inside the generator's.
    let fh = PLAN.numbers().iter().find(|n| n.name == "flare_height").unwrap();
    assert!(fh.range[1] * g::DBH[1] <= g::FLARE_HEIGHT[1] && fh.range[0] >= 0.0);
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
    let most = at(&|n| if n.name == "crown_depth" { 59.9 } else { n.range[1] });
    let corner = at(&|n| match n.name {
        "height" => 0.05,
        "crown_depth" => 0.0495,
        _ => n.range[0],
    });
    let tall_corner = at(&|n| match n.name {
        "height" => 60.0,
        "crown_depth" => 59.9995,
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
    // Both relations, past their margins: refused, naming each.
    let past = at(&|n| match n.name {
        "height" => 1.0,
        "crown_depth" => 1.0,
        "trunk_diameter" => 0.01,
        _ => n.range[0],
    });
    let e = kind("past", FIXED, &past, NO_TRAIT).unwrap_err();
    assert_eq!(e.code, "outside_plan", "{e}");
    assert!(e.relation.as_ref().is_some_and(|x| x.relation == "crown_within_height"), "{e}");
    let pole = at(&|n| match n.name {
        "height" => 60.0,
        "crown_depth" => 20.0,
        "trunk_diameter" => 0.1,
        _ => n.range[0],
    });
    let e = kind("pole", FIXED, &pole, NO_TRAIT).unwrap_err();
    assert_eq!(e.code, "outside_plan", "{e}");
    assert!(e.relation.as_ref().is_some_and(|x| x.relation == "trunk_holds_height"), "{e}");
}

/// The soundness search ("For the plans' lanes"): random accepted kinds, any size from a
/// sapling's to a giant's, every number anywhere in its range with exponents, spreads and a
/// crown trait far from the library's: 2,000 draws each with no backstop acting and no relation
/// broken, and the first of them built by the modeller, whole.
#[test]
fn random_accepted_trees_draw_sound_and_build_whole() {
    let (accepted, _, _) = search(17);
    assert!(accepted >= 100);
}

/// The same search from ten other seeds (run by hand: `cargo test -p specula-exemplaria --
/// --ignored the_search_holds_from_ten_more_seeds`).
#[test]
#[ignore = "about ten times the soundness search; run by hand when the generator or the plan changes"]
fn the_search_holds_from_ten_more_seeds() {
    for seed in 1..=10 {
        let (accepted, _, _) = search(seed);
        assert!(accepted >= 100, "seed {seed}");
    }
}

/// The most random kinds one search tries.
const MAX_TRIES: u64 = 20_000;

/// The soundness search from one seed: the kinds accepted and refused, and what the built ones
/// pruned in all (short, crowded, thin, bent).
fn search(seed: u64) -> (u32, u32, [u64; 4]) {
    let style = style();
    let mut g = specula_core::rng::Rng::new(seed, 0);
    let mut pruned = [0u64; 4];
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
                        for (k, rule) in ["short", "crowded", "thin", "bent"].iter().enumerate() {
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

/// The side of a cell of the raster the side-on measures are taken on, metres.
const CELL: f64 = 0.1;

/// The eight bearings the side-on measures look from, degrees round the tree.
const BEARINGS: [f64; 8] = [0.0, 45.0, 90.0, 135.0, 180.0, 225.0, 270.0, 315.0];

/// The tree's leaf cards seen from the side at `bearing` (a viewer level with the tree, far
/// off: a parallel projection along the horizontal), on a raster of [`CELL`]: for each row, the
/// cells a card covers (a cell is covered where its centre lies in a card's triangle).
fn side_raster(m: &Model, bearing: f64) -> (Vec<Vec<bool>>, f64) {
    let mesh = &m.lods[0];
    let (s, c) = (dmath::sin_f64(bearing.to_radians()), dmath::cos_f64(bearing.to_radians()));
    // Screen right is (cos, 0, sin) of the bearing; screen up is +Y.
    let to = |i: u32| {
        let p = mesh.positions[i as usize];
        [f64::from(p[0]) * c + f64::from(p[2]) * s, f64::from(p[1])]
    };
    let mut tris: Vec<[[f64; 2]; 3]> = Vec::new();
    for part in mesh.parts.iter().filter(|p| p.material.starts_with("leaf")) {
        let ix = &mesh.indices[part.first_index as usize..(part.first_index + part.index_count) as usize];
        tris.extend(ix.as_chunks::<3>().0.iter().map(|t| [to(t[0]), to(t[1]), to(t[2])]));
    }
    assert!(!tris.is_empty(), "the tree has leaf cards: parts {:?}", mesh.parts.iter().map(|p| (p.material.clone(), p.index_count)).collect::<Vec<_>>());
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in tris.iter().flatten() {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let cols = (dmath::ceil_f64((hi[0] - lo[0]) / CELL) as usize).max(1);
    let rows = (dmath::ceil_f64((hi[1] - lo[1]) / CELL) as usize).max(1);
    let mut grid = vec![vec![false; cols]; rows];
    let edge = |a: [f64; 2], b: [f64; 2], p: [f64; 2]| (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
    for t in &tris {
        let x0 = (dmath::floor_f64((t.iter().map(|p| p[0]).fold(f64::MAX, f64::min) - lo[0]) / CELL) as usize).min(cols - 1);
        let x1 = (dmath::floor_f64((t.iter().map(|p| p[0]).fold(f64::MIN, f64::max) - lo[0]) / CELL) as usize).min(cols - 1);
        let y0 = (dmath::floor_f64((t.iter().map(|p| p[1]).fold(f64::MAX, f64::min) - lo[1]) / CELL) as usize).min(rows - 1);
        let y1 = (dmath::floor_f64((t.iter().map(|p| p[1]).fold(f64::MIN, f64::max) - lo[1]) / CELL) as usize).min(rows - 1);
        for (y, row) in grid.iter_mut().enumerate().take(y1 + 1).skip(y0) {
            for (x, cell) in row.iter_mut().enumerate().take(x1 + 1).skip(x0) {
                let p = [lo[0] + (x as f64 + 0.5) * CELL, lo[1] + (y as f64 + 0.5) * CELL];
                let e = [edge(t[0], t[1], p), edge(t[1], t[2], p), edge(t[2], t[0], p)];
                if e.iter().all(|v| *v >= 0.0) || e.iter().all(|v| *v <= 0.0) {
                    *cell = true;
                }
            }
        }
    }
    (grid, lo[1])
}

/// The crown seen from the side: the share of its silhouette the cards cover (the silhouette
/// is, row by row, the span from the leftmost covered cell to the rightmost), and the
/// silhouette's width, metres, in each tenth of its height (its widest row there: a tenth holds
/// one or two whorls and the rows between, so a mean would read the whorls' phase) from `from`
/// metres up (the
/// crown's base: the lowest whorls' drooping tips hang below it) to its top.
fn side_on(m: &Model, bearing: f64, from: f64) -> (f64, [f64; 10]) {
    let (grid, y0) = side_raster(m, bearing);
    let first = dmath::ceil_f64(((from - y0) / CELL - 0.5).max(0.0)) as usize;
    let (mut covered, mut spanned) = (0usize, 0usize);
    let mut widths = Vec::with_capacity(grid.len());
    for row in &grid {
        let first = row.iter().position(|c| *c);
        let last = row.iter().rposition(|c| *c);
        let span = match (first, last) {
            (Some(a), Some(b)) => b - a + 1,
            _ => 0,
        };
        covered += row.iter().filter(|c| **c).count();
        spanned += span;
        widths.push(span as f64 * CELL);
    }
    let mut tenths = [0.0; 10];
    let widths = &widths[first.min(widths.len() - 1)..];
    let n = widths.len();
    for (k, t) in tenths.iter_mut().enumerate() {
        let (a, b) = (k * n / 10, ((k + 1) * n / 10).max(k * n / 10 + 1).min(n));
        *t = widths[a..b].iter().copied().fold(0.0, f64::max);
    }
    (covered as f64 / spanned.max(1) as f64, tenths)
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
        assert!(tris.iter().all(|t| *t <= near), "{}: triangles by level {tris:?}, near budget {near}", r.kind.name);
    }
}


/// The leaf cards' mean facing seen level from `bearing`: each card triangle's projected area
/// over its area (`|n·v|`), averaged by area; and the least over the cards' sprays of three.
fn facing(m: &Model, bearing: f64) -> (f64, f64) {
    let mesh = &m.lods[0];
    let v = [dmath::sin_f64(bearing.to_radians()), 0.0, -dmath::cos_f64(bearing.to_radians())];
    let (mut sum, mut area) = (0.0, 0.0);
    let mut per: Vec<f64> = Vec::new();
    for part in mesh.parts.iter().filter(|p| p.material.starts_with("leaf")) {
        let ix = &mesh.indices[part.first_index as usize..(part.first_index + part.index_count) as usize];
        for t in ix.as_chunks::<3>().0 {
            let p = |i: u32| mesh.positions[i as usize].map(f64::from);
            let (a, b, c) = (p(t[0]), p(t[1]), p(t[2]));
            let (u, w) = ([b[0] - a[0], b[1] - a[1], b[2] - a[2]], [c[0] - a[0], c[1] - a[1], c[2] - a[2]]);
            let n = [u[1] * w[2] - u[2] * w[1], u[2] * w[0] - u[0] * w[2], u[0] * w[1] - u[1] * w[0]];
            let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
            let d = (n[0] * v[0] + n[1] * v[1] + n[2] * v[2]).abs();
            sum += d;
            area += len;
            per.push(d / len.max(1e-30));
        }
    }
    // Six triangles a spray of three cards (the plan writes whole sprays).
    assert_eq!(per.len() % 6, 0, "whole sprays");
    let least = per.chunks(6).map(|c| c.iter().sum::<f64>() / c.len() as f64).fold(f64::MAX, f64::min);
    (sum / area, least)
}

/// The least share of its crown's silhouette a library tree's cards cover seen from the side,
/// at every one of eight bearings and five seeds (measured 0.79 at the least on 2026-11-28,
/// the oak's seed 5; before the sprays and the open-grown crowns, 0.86).
const SIDE_ON: f64 = 0.75;

/// Foliage is seen from every side: for each library kind at five seeds, from eight bearings
/// level with the tree, its cards cover at least [`SIDE_ON`] of its crown's silhouette on a
/// raster of [`CELL`]; every spray of three presents at least `√2/3` of its cards' area, but
/// for what the tree's lean of a few degrees tilts it (at most 1.5% less); and the spruce's
/// silhouette is a cone by the numbers: from its crown's base to its top, its width averaged
/// over the eight bearings falls from each tenth of the height to the next (a tenth at most 5%
/// wider than the one below, the raster's grain); seen from one bearing alone, a whorl of four
/// looks up to √2 wider or narrower by its branches' azimuth to the viewer (measured: a tenth
/// 15% wider than the one below), so each bearing holds only that its widest tenth is one of
/// its lowest three. (Not held: how narrow the top tenth is. Taken at its widest row it was up
/// to half the widest, the seed 2 spruce seen from 90°, not explained: the finisher's pictures.)
#[test]
fn foliage_is_seen_from_every_side_and_the_spruce_is_a_cone() {
    let style = style();
    for r in trees() {
        for seed in 1..=5u64 {
            let (_, m) = built(&r, Some(seed), &style).unwrap();
            let mut all = [0.0f64; 10];
            for b in BEARINGS {
                let name = &r.kind.name;
                let base = m.extras.stats.iter().find_map(|(_, j)| j.get("lowest_branch")).and_then(|v| v.as_f64()).unwrap();
                let (share, tenths) = side_on(&m, b, base);
                assert!(share >= SIDE_ON, "{name} {seed} at {b}°: the cards cover {share} of the crown's silhouette");
                let (_, least) = facing(&m, b);
                assert!(least >= specula_model::tree::SPRAY_LEVEL * 0.985, "{name} {seed} at {b}°: a spray shows {least} of its area");
                if name == "norway_spruce" {
                    let low = tenths[..3].iter().copied().fold(0.0, f64::max);
                    assert!(tenths.iter().all(|t| *t <= low), "{name} {seed} at {b}°: widest above its lowest three tenths: {tenths:?}");
                    for (a, t) in all.iter_mut().zip(tenths) {
                        *a += t / BEARINGS.len() as f64;
                    }
                }
            }
            if r.kind.name == "norway_spruce" {
                for w in all.windows(2) {
                    assert!(w[1] <= 1.05 * w[0], "{} {seed}: the silhouette by tenths, the mean of eight bearings: {all:?}", r.kind.name);
                }
            }
        }
    }
}

/// The trunk meets the ground in a flare on every kind: its mean radius at the ground is the
/// kind's `1 + flare` of the trunk's own radius there (no more than its breast height's by
/// more than the pipe rule's taper below it: at most 5%), the radius at breast height half the
/// trunk's diameter, the foot standing on the ground, closed. (Its radius at the ground over its
/// breast height's is the flare and the pipe rule's taper between, where branches leave below
/// the breast: the birch's seed 2, 1.30 for a flare of 1.196.)
#[test]
fn every_kind_meets_the_ground_in_a_flare() {
    let style = style();
    for r in trees() {
        for seed in [None, Some(1), Some(2)] {
            let (x, m) = built(&r, seed, &style).unwrap();
            let s = &x.specimen;
            let stat = |k: &str| m.extras.stats.iter().find_map(|(_, j)| j.get(k)).and_then(|v| v.as_f64()).unwrap();
            let ratio = stat("foot_radius") / stat("ground_radius");
            let flare = 1.0 + s.get("flare");
            assert!((ratio - flare).abs() <= 1e-3, "{} {seed:?}: the ground's radius {ratio} times the trunk's own there, for a flare of {flare}", r.kind.name);
            // (The trunk's own radius is the pipe rule's: no thinner at the ground than at breast height.)
            assert!(stat("ground_radius") >= stat("breast_radius") - 1e-5);
            assert!((stat("breast_radius") - 0.5 * s.get("trunk_diameter")).abs() <= 1e-5);
            // The sides by the foot's girth (one every 6 cm, 10 to 32); three to five lobes, at most a
            // quarter of the sides.
            let sides = dmath::ceil_f64(std::f64::consts::PI * s.get("trunk_diameter") * flare / specula_model::tree::TRUNK_EDGE).clamp(10.0, 32.0);
            assert_eq!(stat("trunk_sides"), sides, "{} {seed:?}", r.kind.name);
            assert!(stat("lobes") >= 3.0 && stat("lobes") <= 5.0f64.min(dmath::floor_f64(sides / 4.0)), "{} {seed:?}: {} lobes on {sides} sides", r.kind.name, stat("lobes"));
            whole(&r, seed, &style).unwrap();
        }
    }
}

/// Wharton's stump-to-breast ratio (1984, research E2 7a: `DBH = a + b · stump`, inches, inside
/// bark, a stump of about one foot) at a breast diameter of `dbh` metres: the equation inverted.
fn wharton(dbh: f64, a: f64, b: f64) -> f64 {
    let d = dbh / 0.0254;
    (d - a) / b / d
}

/// Each kind's Wharton group: spruce and fir (Table 2) for the spruce, all hardwoods (Table 3) for
/// the oak and the birch.
const WHARTON: [(&str, f64, f64); 3] = [("norway_spruce", 0.96596, 0.79667), ("pedunculate_oak", 1.08806, 0.83487), ("silver_birch", 1.08806, 0.83487)];

/// The trunk's stump radius as built over its breast radius, from a built specimen's stat line.
fn stump_ratio(m: &Model) -> f64 {
    let stat = |k: &str| m.extras.stats.iter().find_map(|(_, j)| j.get(k)).and_then(|v| v.as_f64()).unwrap();
    stat("stump_radius") / stat("breast_radius")
}

/// Each kind at its mean numbers reproduces its Wharton equation's stump-to-breast ratio at its
/// own breast diameter within 0.5%, read from the trunk as built at 0.3 m (`stump_radius`): its
/// flare is fitted to that (review rev-arbor/1, finding 4: the pipe radius at 0.3 m is not the
/// breast's where branches leave below the breast).
#[test]
fn each_kind_at_its_mean_has_its_wharton_stump() {
    let style = style();
    for (name, a, b) in WHARTON {
        let r = library::entry(name).unwrap().resolved().unwrap();
        let (x, m) = built(&r, None, &style).unwrap();
        let want = wharton(x.specimen.get("trunk_diameter"), a, b);
        let got = stump_ratio(&m);
        assert!((got / want - 1.0).abs() <= 0.005, "{name}: a stump {got} times the breast radius against Wharton's {want}");
    }
}

/// Over 120 seeds each kind's stump-to-breast ratio stays inside the range its flare's note gives
/// (measured, rounded outward): the seed moves the breast diameter, the lean, the crown and where
/// the lowest branch leaves, and so the pipe radius at 0.3 m.
#[test]
#[ignore = "360 trees; run by hand when the generator or a kind changes"]
fn each_kinds_stump_stays_in_its_notes_range_over_120_seeds() {
    let style = style();
    for (name, lo, hi) in STUMP_RANGES {
        let r = library::entry(name).unwrap().resolved().unwrap();
        let (mut least, mut most) = (f64::INFINITY, 0.0f64);
        for seed in 1..=120u64 {
            let (_, m) = built(&r, Some(seed), &style).unwrap();
            let q = stump_ratio(&m);
            (least, most) = (least.min(q), most.max(q));
        }
        println!("{name}: {least:.4} to {most:.4}");
        assert!(least >= lo && most <= hi, "{name}: the stump ratio {least} to {most} over 120 seeds, outside its note's {lo} to {hi}");
    }
}

/// The ranges the kinds' notes give.
const STUMP_RANGES: [(&str, f64, f64); 3] = [("norway_spruce", 1.08, 1.20), ("pedunculate_oak", 1.08, 1.16), ("silver_birch", 1.04, 1.14)];

/// The largest tree the clamped ranges allow (60 m, its crown as deep and wide as they go, every
/// count and card at its most) with the thinnest branches they allow (the pipe exponent at its
/// least, so a parent's radius is shared out thinnest), on a trunk at the slenderness ceiling
/// (0.241 m), at 1 m and at its most (6 m), at three seeds: its wood closed, the only open edges
/// the cards' own; and extreme out-of-game heights (150–200 m) or thin poles at 60 m (1 mm, 10 cm)
/// are cleanly refused by name.
#[test]
fn the_largest_tree_with_the_thinnest_branches_is_closed() {
    let style = style();
    let rest = format!(r#"{NO_TRAIT}, "crown_shape": "ellipsoid", "orders": "three", "foliage": "broad", "season": "leaf""#);
    // Extreme 150–200 m thin-trunked trees are refused by height.
    for (h, trunk) in [(150.0, 0.2), (200.0, 0.001), (200.0, 0.5)] {
        let numbers = at(&|n| match n.name {
            "height" => h,
            "crown_depth" => 20.0,
            "trunk_diameter" => trunk,
            _ => n.range[0],
        });
        let e = kind("too_tall", FIXED, &numbers, &rest).unwrap_err();
        assert_eq!((e.code, e.path.as_str()), ("outside_plan", "numbers.height.mean"), "{h} m / {trunk} m: {e}");
    }
    // Extreme thin poles at max height are refused by `trunk_holds_height`.
    for trunk in [0.001, 0.1] {
        let numbers = at(&|n| match n.name {
            "height" => 60.0,
            "crown_depth" => 59.9995,
            "pipe" => n.range[0],
            "trunk_diameter" => trunk,
            _ => n.range[1],
        });
        let e = kind("too_slender", FIXED, &numbers, &rest).unwrap_err();
        assert_eq!(e.code, "outside_plan", "{trunk}: {e}");
        assert!(e.relation.as_ref().is_some_and(|x| x.relation == "trunk_holds_height"), "{trunk}: {e}");
    }
    for trunk in [0.241, 1.0, 6.0] {
        let numbers = at(&|n| match n.name {
            "height" => 60.0,
            "crown_depth" => 59.9995,
            "pipe" => n.range[0],
            "trunk_diameter" => trunk,
            _ => n.range[1],
        });
        let r = kind("largest", FIXED, &numbers, &rest).unwrap_or_else(|e| panic!("the largest tree ({trunk} m) is refused: {e}"));
        for seed in 1..=3u64 {
            let m = whole(&r, Some(seed), &style).unwrap_or_else(|e| panic!("trunk {trunk} seed {seed}: {e}"));
            let (_, j) = m.extras.stats.iter().find(|(_, j)| j.get("op").and_then(|o| o.as_str()) == Some("tree")).unwrap();
            println!("trunk {trunk} seed {seed}: open edges {}, branches {}, pruned {}, least radius {}", m.open_edges, j.get("branches").unwrap(), j.get("pruned").unwrap(), j.get("least_radius").unwrap());
        }
    }
}

/// Visual check helper (env-gated on `SPECULA_TREE_CAPTURES=<dir>`): renders each of the three
/// library tree kinds (`norway_spruce`, `pedunculate_oak`, `silver_birch`) to `<dir>/<name>.png`
/// as a 3-panel sheet (front in leaf with baked alpha-cutout mask, 3/4 view in leaf, front bare
/// wood) so visual reviewers can inspect crown silhouette, foliage coverage, branching and root
/// flare without needing a GPU.
#[test]
fn capture_tree_species_when_requested() {
    let Some(dir) = std::env::var_os("SPECULA_TREE_CAPTURES") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("create SPECULA_TREE_CAPTURES dir");
    for r in trees() {
        let bark = r.kind.roles.get("bark").map_or("#6a5a48", String::as_str);
        let leaf = r.kind.roles.get("leaf").map_or("#4f7a3a", String::as_str);
        let st = Style::parse(&format!(
            r#"{{ "style": "capture", "materials": {{ "bark": {{ "color": "{bark}" }}, "leaf": {{ "color": "{leaf}" }} }} }}"#
        ))
        .unwrap();
        let (_, leafy) = built(&r, None, &st).unwrap();
        let mut bare_r = r.clone();
        bare_r.kind.options.insert("season".into(), "bare".into());
        let (_, bare) = built(&bare_r, None, &st).unwrap();
        let (pw, ph) = (320u32, 360u32);
        let sw = pw * 3;
        let mut sheet = vec![0u8; (sw * ph * 4) as usize];
        let b = leafy.bounds;
        render_panel(&mut sheet, sw, &leafy, b, Panel { x_off: 0, w: pw, h: ph, az_deg: 0.0, el_deg: 6.0 });
        render_panel(&mut sheet, sw, &leafy, b, Panel { x_off: pw, w: pw, h: ph, az_deg: 55.0, el_deg: 14.0 });
        render_panel(&mut sheet, sw, &bare, b, Panel { x_off: 2 * pw, w: pw, h: ph, az_deg: 0.0, el_deg: 6.0 });
        let png = specula_core::png::encode_rgba8(sw, ph, &sheet, specula_core::deflate::Level::Fast);
        let out = dir.join(format!("{}.png", r.kind.name));
        std::fs::write(&out, &png).expect("write tree png");
        println!("captured {} ({} x {}, {} KB)", out.display(), sw, ph, png.len() / 1024);
    }
}

struct Panel {
    x_off: u32,
    w: u32,
    h: u32,
    az_deg: f64,
    el_deg: f64,
}

fn render_panel(sheet: &mut [u8], sheet_w: u32, m: &Model, bounds: specula_model::Bounds, p: Panel) {
    let (x_off, w, h) = (p.x_off, p.w, p.h);
    let (sa, ca) = dmath::sin_cos_f64(p.az_deg.to_radians());
    let (se, ce) = dmath::sin_cos_f64(p.el_deg.to_radians());
    let right = [ca, 0.0, -sa];
    let up = [-sa * se, ce, -ca * se];
    let fwd = [sa * ce, se, ca * ce];
    let cx = 0.5 * (f64::from(bounds.min[0]) + f64::from(bounds.max[0]));
    let cy = 0.5 * (f64::from(bounds.min[1]) + f64::from(bounds.max[1]));
    let cz = 0.5 * (f64::from(bounds.min[2]) + f64::from(bounds.max[2]));
    let size = bounds.size();
    let span_x = dmath::hypot_f64(f64::from(size[0]), f64::from(size[2])).max(1.0);
    let span_y = f64::from(size[1]).max(1.0);
    let scale = (0.86 * f64::from(w) / span_x).min(0.86 * f64::from(h) / span_y);
    let dot3 = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let proj = |p: [f64; 3]| -> [f64; 3] {
        let q = [p[0] - cx, p[1] - cy, p[2] - cz];
        [0.5 * f64::from(w) + dot3(q, right) * scale, 0.52 * f64::from(h) - dot3(q, up) * scale, dot3(q, fwd)]
    };
    let ground_y = proj([cx, 0.0, cz])[1];
    // Background sky gradient + soft ground strip below y = 0.
    for py in 0..h {
        let t = f64::from(py) / f64::from(h.max(1));
        let bg = if f64::from(py) >= ground_y {
            [176u8, 184, 166, 255]
        } else {
            [
                (212.0 + 20.0 * t) as u8,
                (226.0 + 14.0 * t) as u8,
                (242.0 + 6.0 * t) as u8,
                255,
            ]
        };
        for px in 0..w {
            let o = ((py * sheet_w + x_off + px) * 4) as usize;
            sheet[o..o + 4].copy_from_slice(&bg);
        }
    }
    let mut zbuf = vec![f64::NEG_INFINITY; (w * h) as usize];
    let light = {
        let l = [0.55f64, 0.75, 0.36];
        let len = dot3(l, l).sqrt();
        [l[0] / len, l[1] / len, l[2] / len]
    };
    let mesh = &m.lods[0];
    let has_uvs = mesh.uvs.len() == mesh.positions.len();
    for part in &mesh.parts {
        let tex = m.extras.textures.iter().find(|(k, _)| *k == part.material).map(|(_, t)| t.as_ref());
        let is_leaf = part.material.starts_with("leaf");
        let ix = &mesh.indices[part.first_index as usize..(part.first_index + part.index_count) as usize];
        for tri in ix.as_chunks::<3>().0 {
            let p3 = |i: u32| mesh.positions[i as usize].map(f64::from);
            let n3 = |i: u32| mesh.normals[i as usize].map(f64::from);
            let c3 = |i: u32| mesh.colors[i as usize];
            let uv2 = |i: u32| if has_uvs { mesh.uvs[i as usize].map(f64::from) } else { [0.0, 0.0] };
            let s = [proj(p3(tri[0])), proj(p3(tri[1])), proj(p3(tri[2]))];
            let area = (s[1][0] - s[0][0]) * (s[2][1] - s[0][1]) - (s[1][1] - s[0][1]) * (s[2][0] - s[0][0]);
            if area.abs() < 1e-6 {
                continue;
            }
            let x0 = (dmath::floor_f64(s[0][0].min(s[1][0]).min(s[2][0])).max(0.0) as u32).min(w.saturating_sub(1));
            let x1 = (dmath::ceil_f64(s[0][0].max(s[1][0]).max(s[2][0])).max(0.0) as u32).min(w.saturating_sub(1));
            let y0 = (dmath::floor_f64(s[0][1].min(s[1][1]).min(s[2][1])).max(0.0) as u32).min(h.saturating_sub(1));
            let y1 = (dmath::ceil_f64(s[0][1].max(s[1][1]).max(s[2][1])).max(0.0) as u32).min(h.saturating_sub(1));
            let (n0, n1, n2) = (n3(tri[0]), n3(tri[1]), n3(tri[2]));
            let (c0, c1, c2) = (c3(tri[0]), c3(tri[1]), c3(tri[2]));
            let (u0, u1, u2) = (uv2(tri[0]), uv2(tri[1]), uv2(tri[2]));
            for py in y0..=y1 {
                let fy = f64::from(py) + 0.5;
                for px in x0..=x1 {
                    let fx = f64::from(px) + 0.5;
                    let w0 = ((s[1][0] - fx) * (s[2][1] - fy) - (s[1][1] - fy) * (s[2][0] - fx)) / area;
                    let w1 = ((s[2][0] - fx) * (s[0][1] - fy) - (s[2][1] - fy) * (s[0][0] - fx)) / area;
                    let w2 = 1.0 - w0 - w1;
                    if w0 < -1e-6 || w1 < -1e-6 || w2 < -1e-6 {
                        continue;
                    }
                    let z = w0 * s[0][2] + w1 * s[1][2] + w2 * s[2][2];
                    let zi = (py * w + px) as usize;
                    if z <= zbuf[zi] {
                        continue;
                    }
                    let mut rgb = [
                        w0 * f64::from(c0[0]) + w1 * f64::from(c1[0]) + w2 * f64::from(c2[0]),
                        w0 * f64::from(c0[1]) + w1 * f64::from(c1[1]) + w2 * f64::from(c2[1]),
                        w0 * f64::from(c0[2]) + w1 * f64::from(c1[2]) + w2 * f64::from(c2[2]),
                    ];
                    if let Some(t) = tex {
                        let u = w0 * u0[0] + w1 * u1[0] + w2 * u2[0];
                        let v = w0 * u0[1] + w1 * u1[1] + w2 * u2[1];
                        let fu = u - dmath::floor_f64(u);
                        let fv = v - dmath::floor_f64(v);
                        let tx = (dmath::floor_f64(fu * f64::from(t.size)) as usize).min(t.size as usize - 1);
                        let ty = (dmath::floor_f64(fv * f64::from(t.size)) as usize).min(t.size as usize - 1);
                        let to = (ty * t.size as usize + tx) * 4;
                        let alpha = f64::from(t.base_color[to + 3]) / 255.0;
                        if t.alpha_cutoff > 0.0 && alpha < f64::from(t.alpha_cutoff) {
                            continue;
                        }
                        rgb = [
                            f64::from(t.base_color[to]),
                            f64::from(t.base_color[to + 1]),
                            f64::from(t.base_color[to + 2]),
                        ];
                    }
                    let nx = w0 * n0[0] + w1 * n1[0] + w2 * n2[0];
                    let ny = w0 * n0[1] + w1 * n1[1] + w2 * n2[1];
                    let nz = w0 * n0[2] + w1 * n1[2] + w2 * n2[2];
                    let nl = (nx * nx + ny * ny + nz * nz).sqrt().max(1e-12);
                    let ndl = (nx * light[0] + ny * light[1] + nz * light[2]) / nl;
                    let diff = if is_leaf { ndl.abs() * 0.65 + 0.35 } else { ndl.max(0.0) * 0.72 + 0.28 };
                    zbuf[zi] = z;
                    let o = ((py * sheet_w + x_off + px) * 4) as usize;
                    sheet[o] = (rgb[0] * diff).clamp(0.0, 255.0) as u8;
                    sheet[o + 1] = (rgb[1] * diff).clamp(0.0, 255.0) as u8;
                    sheet[o + 2] = (rgb[2] * diff).clamp(0.0, 255.0) as u8;
                    sheet[o + 3] = 255;
                }
            }
        }
    }
}
