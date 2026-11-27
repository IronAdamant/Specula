use super::*;
use crate::{build, BuildParams, Style};

const STYLE: &str = r##"{ "style": "probe", "materials": { "bark": { "color": "#6a5a48" }, "leaf": { "color": "#4f7a3a" } } }"##;

fn order(count: u32, angle: f64, length: f64, aim: f64, pull: f64, divergence: f64, whorl: u32) -> Order {
    Order { count, angle, angle_top: angle, length, aim, pull, divergence, whorl }
}

/// A broadleaf of `height` metres, three orders.
fn broadleaf(height: f64, dbh: f64, seed: u64) -> TreeSpec {
    TreeSpec {
        height,
        dbh,
        crown_depth: 0.6 * height,
        crown_radius: 0.35 * height,
        crown: Crown::Dome,
        orders: vec![
            Order { angle_top: 30.0, ..order(24, 60.0, 1.0, 70.0, 0.15, 137.5, 1) },
            order(140, 45.0, 0.5, 80.0, 0.1, 144.0, 1),
            order(280, 40.0, 0.5, 100.0, 0.1, 137.5, 1),
        ],
        pipe: 2.0,
        lean: 4.0,
        spread: 10.0,
        leaves: None,
        seed,
    }
}

fn open_edges(s: &Shape) -> usize {
    s.open_edge_count()
}

#[test]
fn a_bare_tree_builds_closed_at_three_sizes() {
    for (h, d) in [(1.5, 0.02), (12.0, 0.4), (60.0, 3.0)] {
        let spec = broadleaf(h, d, 7);
        let c = spec.count();
        let t = spec.build(u64::MAX).unwrap();
        assert_eq!(open_edges(&t.wood), 0, "a tree {h} m tall has open edges");
        assert_eq!(t.wood.triangle_count(), c.wood_triangles, "the count before building is what was built");
        assert_eq!(c.branches, [1, 24, 140, 280]);
        assert!(t.stats.work <= c.work, "the work counted before ({}) bounds what was done ({})", c.work, t.stats.work);
        let b = t.wood.bounds();
        assert!(b.max[1] as f64 <= h * 1.01 && b.max[1] as f64 > 0.9 * h, "{h} m tall: the top at {}", b.max[1]);
    }
}

#[test]
fn every_whorled_and_drooping_tree_is_closed_too() {
    let spruce = TreeSpec {
        crown: Crown::Cone,
        crown_depth: 11.0,
        orders: vec![Order { angle_top: 60.0, ..order(45, 84.0, 1.0, 100.0, 0.2, 30.0, 5) }, order(225, 60.0, 0.45, 95.0, 0.1, 180.0, 1)],
        ..broadleaf(18.0, 0.3, 3)
    };
    let birch = TreeSpec {
        crown: Crown::Ellipsoid,
        crown_radius: 3.0,
        orders: vec![order(30, 40.0, 1.0, 60.0, 0.1, 151.1, 1), order(180, 50.0, 0.6, 170.0, 0.5, 151.1, 1), order(400, 35.0, 0.6, 175.0, 0.7, 151.1, 1)],
        ..broadleaf(12.0, 0.25, 9)
    };
    for spec in [spruce, birch] {
        let t = spec.build(u64::MAX).unwrap();
        assert_eq!(open_edges(&t.wood), 0);
        assert_eq!(t.wood.triangle_count(), spec.count().wood_triangles);
    }
}

#[test]
fn the_same_numbers_make_the_same_bytes_and_another_seed_another_tree() {
    let bits = |s: &Shape| s.positions.iter().flat_map(|p| p.map(f32::to_bits)).collect::<Vec<u32>>();
    let a = broadleaf(12.0, 0.4, 7).build(u64::MAX).unwrap();
    let b = broadleaf(12.0, 0.4, 7).build(u64::MAX).unwrap();
    let c = broadleaf(12.0, 0.4, 8).build(u64::MAX).unwrap();
    assert_eq!(bits(&a.wood), bits(&b.wood));
    assert_eq!(a.wood.tris, b.wood.tris);
    assert_ne!(bits(&a.wood), bits(&c.wood));
}

#[test]
fn the_trunk_is_the_diameter_given_at_breast_height() {
    for (h, d) in [(12.0, 0.4), (2.4, 0.05)] {
        let spec = broadleaf(h, d, 1);
        let sk = spec.grow().unwrap();
        let breast = 1.3f64.min(h / 3.0);
        assert!((sk.branches[0].radius_at(breast) - d / 2.0).abs() < 1e-12 * d, "{h} m: {}", sk.branches[0].radius_at(breast));
    }
}

/// The pipe model: past each ring a branch's cross-section (`r^Δ`) is its own foliage's pipes
/// and its children's, exactly, where nothing was thinned; and every child starts inside its
/// parent wherever it was.
#[test]
fn radii_follow_the_pipe_rule_and_every_child_starts_inside_its_parent() {
    for pipe in [1.8, 2.0, 2.3] {
        let spec = TreeSpec { pipe, ..broadleaf(14.0, 0.5, 4) };
        let sk = spec.grow().unwrap();
        let twig = |b: &Branch| b.radii[0] / root(b.weight[0], pipe);
        let pw = |x: f64| dmath::exp_f64(pipe * dmath::ln_f64(x));
        let mut checked = 0;
        for (i, b) in sk.branches.iter().enumerate() {
            let unit = twig(b);
            for (r, radius) in b.radii.iter().enumerate() {
                let s = b.length * r as f64 / b.radii.len() as f64;
                let own = PIPES.iter().filter(|f| *f * b.length > s).count() as f64 * pw(unit);
                let kids: Vec<&Branch> = b.children.iter().map(|c| &sk.branches[*c]).filter(|c| c.at > s).collect();
                // (Where a child was thinned, its subtree carries less than the rule: only the
                // rings whose children were all left as the rule made them are exact.)
                if kids.iter().all(|c| (twig(c) - unit).abs() <= 1e-12 * unit) {
                    let sum = own + kids.iter().map(|c| pw(c.radii[0])).sum::<f64>();
                    assert!((pw(*radius) - sum).abs() <= 1e-9 * sum, "branch {i} ring {r}: {} against {sum}", pw(*radius));
                    checked += 1;
                }
            }
            if let Some(p) = b.parent {
                let p = &sk.branches[p];
                let q = (b.at + b.radii[0]).min(p.last_ring());
                let room = INSIDE * dmath::cos_f64(dmath::PI / f64::from(SIDES[p.order])) * p.radius_at(q);
                assert!(b.radii[0] <= room * (1.0 + 1e-12), "branch {i}: radius {} where its parent holds {room}", b.radii[0]);
                assert!(b.radii[0] < p.radius_at(b.at), "a child is thinner than its parent where it leaves");
            }
        }
        assert!(checked > sk.branches.len(), "pipe {pipe}: {checked} rings checked");
    }
}

#[test]
fn every_branch_lies_inside_the_crown_envelope() {
    let mut spec = broadleaf(12.0, 0.4, 11);
    spec.orders[1].length = 1.2;
    let sk = spec.grow().unwrap();
    let least = 1e-3 * spec.height;
    let mut inside = 0;
    for b in sk.branches.iter().filter(|b| b.order > 0 && b.length > least * 1.0001) {
        for p in &b.points[1..] {
            assert!(spec.inside(*p, SLACK), "a point {p:?} outside the envelope");
        }
        inside += 1;
    }
    assert!(inside > 400);
    assert!(sk.trimmed > 0, "the envelope shortened some");
}

#[test]
fn leaves_are_the_cards_counted_and_leave_the_wood_as_it_was() {
    let bare = broadleaf(12.0, 0.4, 5).build(u64::MAX).unwrap();
    let spec = TreeSpec { leaves: Some(Leaves { cards: 700, size: 0.9 }), ..broadleaf(12.0, 0.4, 5) };
    let leafy = spec.build(u64::MAX).unwrap();
    assert_eq!(leafy.wood, bare.wood, "the leaves draw from a stream of their own");
    assert_eq!(leafy.leaves.triangle_count(), 1400);
    assert_eq!(leafy.leaves.positions.len(), 2800);
    assert_eq!(spec.count().card_triangles, 1400);
    // A card is a quad of its side: open, four edges.
    assert_eq!(open_edges(&leafy.leaves), 4 * 700);
}

#[test]
fn the_ceilings_hold_and_are_refused_by_name() {
    let full = TreeSpec {
        orders: vec![order(MAX_COUNT[0], 60.0, 1.0, 80.0, 0.1, 137.5, 1), order(MAX_COUNT[1], 45.0, 0.5, 80.0, 0.1, 137.5, 1), order(MAX_COUNT[2], 40.0, 0.5, 80.0, 0.1, 137.5, 1)],
        leaves: Some(Leaves { cards: MAX_CARDS, size: 0.5 }),
        ..broadleaf(20.0, 0.6, 2)
    };
    let c = full.count();
    assert_eq!(c.triangles(), 54_854);
    assert!(c.triangles() <= MAX_TRIANGLES);
    let t = full.build(u64::MAX).unwrap();
    assert_eq!(open_edges(&t.wood), 0);
    assert_eq!(t.wood.triangle_count() + t.leaves.triangle_count(), c.triangles());
    let mut over = full.clone();
    over.orders[1].count += 1;
    assert_eq!(over.check(u64::MAX).unwrap_err().field, "orders");
    let mut over = full.clone();
    over.leaves = Some(Leaves { cards: MAX_CARDS + 1, size: 0.5 });
    assert_eq!(over.check(u64::MAX).unwrap_err().field, "leaves");
    let er = full.check(c.work - 1).unwrap_err();
    assert!(er.limit && er.field == "orders", "{er:?}");
    let er = TreeSpec { crown_depth: 21.0, ..full.clone() }.check(u64::MAX).unwrap_err();
    assert_eq!(er.field, "crown_depth");
}

#[test]
fn a_recipe_builds_a_tree_and_says_what_it_built() {
    let style = Style::parse(STYLE).unwrap();
    let text = r#"{ "recipe": 1, "name": "probe_tree", "seed": 3, "parts": [ { "name": "tree", "material": "leaf",
        "generate": { "op": "tree", "height": 12, "dbh": 0.4, "crown_depth": 7, "crown_radius": 4, "crown": "dome",
          "orders": [ { "count": 20, "angle": 60, "angle_top": 30, "aim": 70, "pull": 0.15 }, { "count": 100, "angle": 45, "length": 0.5 } ],
          "leaves": { "cards": 300, "size": 0.8 }, "materials": { "bark": "bark" } } } ] }"#;
    let m = build(text, &BuildParams::new(&style)).unwrap();
    let again = build(text, &BuildParams::new(&style)).unwrap();
    assert_eq!(m.hash, again.hash);
    // Open only where the cards are: each a quad.
    assert_eq!(m.open_edges, 4 * 300);
    let bare = text.replace(r#""leaves": { "cards": 300, "size": 0.8 }, "#, "");
    let b = build(&bare, &BuildParams::new(&style)).unwrap();
    assert_eq!(b.open_edges, 0);
    let er = build(&text.replace(r#""crown_depth": 7"#, r#""crown_depth": 13"#), &BuildParams::new(&style)).unwrap_err();
    assert_eq!(er.path, "parts[0].generate.crown_depth");
    let er = build(&text.replace(r#""count": 100"#, r#""count": 513"#), &BuildParams::new(&style)).unwrap_err();
    assert!(er.path.starts_with("parts[0].generate.orders"), "{}", er.path);
}

#[test]
fn shares_are_whole_and_add_up() {
    assert_eq!(share_out(10, &[1.0, 1.0, 2.0]), vec![3, 2, 5]);
    assert_eq!(share_out(7, &[0.0, 0.0]), vec![4, 3]);
    assert_eq!(share_out(0, &[1.0]), vec![0]);
    let s = share_out(1000, &[0.3, 1.7, 2.2, 0.01]);
    assert_eq!(s.iter().sum::<u32>(), 1000);
}

#[test]
fn a_tiny_trunk_with_every_branch_is_built_at_the_least_radius_and_stays_closed() {
    let spec = TreeSpec {
        orders: vec![order(MAX_COUNT[0], 60.0, 1.0, 80.0, 0.1, 137.5, 1), order(MAX_COUNT[1], 45.0, 0.5, 80.0, 0.1, 137.5, 1), order(MAX_COUNT[2], 40.0, 0.5, 80.0, 0.1, 137.5, 1)],
        pipe: PIPE[0],
        ..broadleaf(HEIGHT[0], DBH[0], 2)
    };
    let t = spec.build(u64::MAX).unwrap();
    assert!(t.stats.floored > 0);
    assert_eq!(t.stats.least_radius, MIN_RADIUS);
    assert_eq!(open_edges(&t.wood), 0);
    let big = TreeSpec { crown_depth: HEIGHT[1], crown_radius: CROWN[1], pipe: PIPE[1], lean: LEAN[1], ..broadleaf(HEIGHT[1], DBH[1], 2) };
    assert_eq!(open_edges(&big.build(u64::MAX).unwrap().wood), 0);
}

/// Found by the plan's soundness search (random_149): a tall thin column with one order.
#[test]
fn a_tall_thin_column_of_one_order_is_closed() {
    let spec = TreeSpec {
        height: 102.9994,
        dbh: 0.2802,
        crown_depth: 33.8139,
        crown_radius: 0.7127,
        crown: Crown::Column,
        orders: vec![Order { angle_top: 27.12, ..order(48, 11.36, 0.1444, 29.84, 0.6888, 249.1, 8) }],
        pipe: 1.543,
        lean: 6.73,
        spread: 44.25,
        leaves: None,
        seed: 149,
    };
    // (Its jitter took angles under 0 at a whorl of eight: identical tubes sharing every vertex.)
    let t = spec.build(u64::MAX).unwrap();
    assert_eq!(open_edges(&t.wood), 0);
}
