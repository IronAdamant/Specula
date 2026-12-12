use super::*;
use crate::{build, BuildParams, Style};

const STYLE: &str = r##"{ "style": "probe", "materials": { "bark": { "color": "#6a5a48" }, "leaf": { "color": "#4f7a3a" } } }"##;

fn order(count: u32, angle: f64, length: f64, aim: f64, pull: f64, divergence: f64, whorl: u32) -> Order {
    Order { count, angle, angle_top: angle, length, aim, aim_top: aim, pull, divergence, whorl }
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
        flare: 0.0,
        flare_height: 0.0,
        leaves: None,
        seed,
    }
}

/// Open edges as the model counts them: the tree's parts are meshed with the exact weld only
/// ([`crate::shape::Weld::Exact`]), and the model counts after an exact weld.
fn open_edges(s: &Shape) -> usize {
    s.open_edge_count()
}

/// How the tree is apart, from its own mesh (each wood triangle's branch in `owners`): the open
/// edges of its tubes each taken by itself, the points (by their bits) two tubes share, the
/// points two cards share, and the points a card shares with the wood.
fn apart(spec: &TreeSpec) -> [usize; 4] {
    let sk = spec.grow().unwrap();
    let (wood, leaves, _) = spec.mesh(&sk);
    assert_eq!(wood.owners.len(), wood.tris.len());
    let key = |p: V3| p.map(f32::to_bits);
    // Every directed edge with its tube, sorted: a closed tube has each edge once, and once back.
    let mut edges: Vec<(u32, [u32; 3], [u32; 3])> = Vec::with_capacity(3 * wood.tris.len());
    for (t, o) in wood.tris.iter().zip(&wood.owners) {
        for k in 0..3 {
            edges.push((*o, key(wood.positions[t[k] as usize]), key(wood.positions[t[(k + 1) % 3] as usize])));
        }
    }
    edges.sort_unstable();
    let uses = |e: &(u32, [u32; 3], [u32; 3])| edges.partition_point(|x| x <= e) - edges.partition_point(|x| x < e);
    let open = edges.iter().filter(|e| uses(e) != 1 || uses(&(e.0, e.2, e.1)) != 1).count();
    // Each point with its tube (or card), sorted and each pair once: a point of two is shared.
    let points = |s: &Shape, owner: &dyn Fn(usize) -> u32| {
        let mut v: Vec<([u32; 3], u32)> = s.tris.iter().enumerate().flat_map(|(i, t)| t.map(|x| (key(s.positions[x as usize]), owner(i)))).collect();
        v.sort_unstable();
        v.dedup();
        v
    };
    let shared = |v: &[([u32; 3], u32)]| v.windows(2).filter(|w| w[0].0 == w[1].0).count();
    let w = points(&wood, &|i| wood.owners[i]);
    let c = points(&leaves, &|i| (i / 2) as u32);
    let in_wood = c.iter().filter(|(p, _)| w.binary_search_by(|x| x.0.cmp(p)).is_ok()).count();
    [open, shared(&w), shared(&c), in_wood]
}

/// Each tube is closed by itself, no two tubes share a point, and no card shares a point with
/// another card or with the wood: what lets the model mesh the tree with the exact weld only.
/// The library's three kinds (as the plan writes them at their means), the whorled spruce and
/// the two the soundness search found open (random_370, random_524).
#[test]
fn every_tube_is_closed_by_itself_and_shares_no_point() {
    let spruce = TreeSpec {
        crown: Crown::Cone,
        crown_depth: 11.0,
        orders: vec![Order { angle_top: 60.0, ..order(45, 84.0, 1.0, 100.0, 0.2, 30.0, 5) }, order(225, 60.0, 0.45, 95.0, 0.1, 180.0, 1)],
        leaves: Some(Leaves { cards: 900, size: 0.4 }),
        ..broadleaf(18.0, 0.3, 3)
    };
    let leafy = TreeSpec { leaves: Some(Leaves { cards: 700, size: 1.0 }), ..broadleaf(15.0, 0.6, 1) };
    let tiny = TreeSpec { orders: every_branch(64), pipe: PIPE[0], leaves: Some(Leaves { cards: MAX_CARDS, size: 0.01 }), ..broadleaf(HEIGHT[0], DBH[0], 2) };
    for (name, spec) in [("spruce", spruce), ("leafy", leafy), ("tiny", tiny), ("random_370", random_370()), ("random_524", random_524()), ("random_462", random_462())] {
        assert_eq!(apart(&spec), [0, 0, 0, 0], "{name}: [open edges of tubes alone, points two tubes share, two cards, a card and the wood]");
    }
}

/// Every branch the count asked for is built or counted as left off (by a rule, or orphaned), and
/// what was built is what its branches make.
fn accounted(spec: &TreeSpec, t: &Built) {
    let c = spec.count();
    let kept: u32 = t.stats.branches[1..].iter().sum();
    let (placed, counted) = (kept + t.stats.pruned.iter().sum::<u32>(), c.branches[1..].iter().sum::<u32>());
    // (An order with nothing kept below it had nothing to grow on: counted as orphaned.)
    assert_eq!(placed, counted, "kept {:?}, pruned {:?}, counted {:?}", t.stats.branches, t.stats.pruned, c.branches);
    assert_eq!(t.wood.triangle_count(), wood_of(t.stats.branches, spec.trunk()).1, "what was built is what its branches make");
    assert!(t.wood.triangle_count() <= c.wood_triangles && t.stats.work <= c.work);
}

#[test]
fn a_bare_tree_builds_closed_at_three_sizes() {
    for (h, d) in [(1.5, 0.02), (12.0, 0.4), (60.0, 3.0)] {
        let spec = broadleaf(h, d, 7);
        let c = spec.count();
        let t = spec.build(u64::MAX).unwrap();
        assert_eq!(open_edges(&t.wood), 0, "a tree {h} m tall has open edges");
        accounted(&spec, &t);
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
        accounted(&spec, &t);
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
                let s = b.along[r];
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
                let sides = if p.order == 0 { spec.trunk_sides() } else { SIDES[p.order] };
                let room = INSIDE * dmath::cos_f64(dmath::PI / f64::from(sides)) * p.radius_at(q);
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
    assert_eq!(c.triangles(), 57_600);
    // The most: every count at its ceiling on the roundest trunk with every ring (a flare's four).
    let most = wood_of([1, MAX_COUNT[0], MAX_COUNT[1], MAX_COUNT[2]], (SEGMENTS[0] + 5, TRUNK_SIDES[1])).1 + 2 * MAX_CARDS as usize;
    assert_eq!(most, 57_856);
    assert!(c.triangles() <= most && most <= MAX_TRIANGLES);
    let t = full.build(u64::MAX).unwrap();
    assert_eq!(open_edges(&t.wood), 0);
    accounted(&full, &t);
    assert_eq!(t.leaves.triangle_count(), c.card_triangles, "every card is built, however many branches were pruned");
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
    // Meshed with the exact weld only: no triangle of the tree's is dropped or joined.
    let said = |k: &str| m.extras.stats.iter().find_map(|(_, j)| j.get(k)).and_then(|n| n.as_u64()).unwrap() as usize;
    assert_eq!(m.lods[0].triangle_count(), said("wood_triangles") + said("card_triangles"));
    assert!(m.extras.stats.iter().all(|(_, j)| j.get("pruned").is_some_and(|p| p.get("joined").is_none())));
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

fn every_branch(n: u32) -> Vec<Order> {
    vec![order(MAX_COUNT[0].min(n), 60.0, 1.0, 80.0, 0.1, 137.5, 1), order(MAX_COUNT[1].min(8 * n), 45.0, 0.5, 80.0, 0.1, 137.5, 1), order(MAX_COUNT[2].min(16 * n), 40.0, 0.5, 80.0, 0.1, 137.5, 1)]
}

/// What a kept branch is, by the three rules: as long as the least, as thick as the mesh's least
/// ring where it leaves, and no nearer to the branch before it on its parent than the least gap
/// (two of one whorl leave at one point).
fn kept_by_the_rules(spec: &TreeSpec) {
    let sk = spec.grow().unwrap();
    let least = (LEAST_LENGTH[1] * spec.height).max(LEAST_LENGTH[0]);
    for (i, b) in sk.branches.iter().enumerate().skip(1) {
        assert!(b.length >= least * (1.0 - 1e-12), "branch {i}: {} m long, the least {least}", b.length);
        assert!(b.radii[0] >= MIN_RADIUS, "branch {i}: {} m thick where it leaves", b.radii[0]);
    }
    for p in &sk.branches {
        for w in p.children.windows(2) {
            let (a, c) = (sk.branches[w[0]].at, sk.branches[w[1]].at);
            assert!(a == c || c - a >= LEAST_GAP, "siblings {} and {} start {} m apart", w[0], w[1], c - a);
        }
    }
    assert!(sk.branches.iter().flat_map(|b| b.radii.iter()).all(|r| *r >= MIN_RADIUS));
    let floor = BEND_MARGIN * f64::from(crate::mesh::MIN_TRIANGLE_AREA);
    for (i, b) in sk.branches.iter().enumerate().skip(1) {
        let least = least_band_area(&b.points, &b.radii, SIDES[b.order] as usize);
        assert!(least >= floor, "branch {i}: a triangle of its bend may be {least} m², under {floor}");
    }
}

/// A tiny tree asked for every branch keeps what the mesh can hold, says what it left off, and
/// is closed.
#[test]
fn a_tiny_trunk_with_every_branch_prunes_what_the_mesh_cannot_hold_and_stays_closed() {
    let spec = TreeSpec { orders: every_branch(64), pipe: PIPE[0], ..broadleaf(HEIGHT[0], DBH[0], 2) };
    let t = spec.build(u64::MAX).unwrap();
    assert!(t.stats.pruned.iter().sum::<u32>() > 0, "{:?}", t.stats);
    assert!(t.stats.least_radius >= MIN_RADIUS);
    assert_eq!(open_edges(&t.wood), 0);
    accounted(&spec, &t);
    kept_by_the_rules(&spec);
    let big = TreeSpec { crown_depth: HEIGHT[1], crown_radius: CROWN[1], pipe: PIPE[1], lean: LEAN[1], ..broadleaf(HEIGHT[1], DBH[1], 2) };
    assert_eq!(open_edges(&big.build(u64::MAX).unwrap().wood), 0);
}

fn random_370() -> TreeSpec {
    let f = |x: f64| f64::from(x as f32);
    let o = |count: u32, angle: f64, angle_top: f64, length: f64, aim: f64, pull: f64, divergence: f64, whorl: u32| Order { count, angle: f(angle), angle_top: f(angle_top), length: f(length), aim: f(aim), aim_top: f(aim), pull: f(pull), divergence: f(divergence), whorl };
    TreeSpec {
        height: f(0.3788),
        dbh: f(0.0078),
        crown_depth: f(0.0106),
        crown_radius: f(5.434),
        crown: Crown::Ellipsoid,
        orders: vec![o(35, 12.25, 109.32, 0.9249, 108.61, 0.8748, 41.65, 9), o(471, 164.57, 164.57, 0.1549, 118.1, 0.2902, 37.32, 1), o(548, 149.82, 149.82, 1.189, 113.11, 0.436, 111.44, 1)],
        pipe: f(2.1701),
        lean: f(35.58),
        spread: f(9.43),
        flare: 0.0,
        flare_height: 0.0,
        leaves: None,
        seed: specula_core::hash::stream_seed(370, "tree"),
    }
}

/// Found by the plan's soundness search (random_370): a 0.38 m tree whose first order lay below
/// its 1 cm crown, every branch lifted to the least length (0.5 mm), its second order 13 to a
/// branch. Two of them started 16 µm apart in one direction and the finalize's 10 µm weld joined
/// their rings along an edge (4 open edges; each tube alone was closed). Now each branch its
/// rule makes shorter than the least is pruned, the wood is meshed with the exact weld only, and
/// the tree is closed.
#[test]
fn random_370_is_pruned_closed() {
    let spec = random_370();
    let t = spec.build(u64::MAX).unwrap();
    assert_eq!(open_edges(&t.wood), 0, "{:?}", t.stats);
    assert!(t.stats.pruned[0] > 0, "{:?}", t.stats);
    accounted(&spec, &t);
    kept_by_the_rules(&spec);
}

/// A tree built through a recipe is meshed with the exact weld: random_524's numbers at the
/// recipe's seed 222, written as a recipe (its numbers are f32 as the recipe reads them, and its
/// seed is the recipe's 222 taken by the part named `tree`), keep every triangle their wood is
/// made of and are closed. The finalize's 10 µm grid finds two of its points in one cell and
/// opens 2 edges (measured 2026-12-11: 1,810 triangles kept, 2 edges open); the exact weld joins
/// only points with the same bits. (Until the bend rule, random_370 was this test's tree: the
/// two of its tubes the grid joined were bent ones, now left off, and the grid weld keeps what is
/// left of it closed.)
#[test]
fn a_recipe_tree_is_meshed_with_the_exact_weld() {
    let style = Style::parse(STYLE).unwrap();
    let text = r#"{ "recipe": 1, "name": "random_524", "seed": 222, "parts": [ { "name": "tree", "material": "bark",
        "generate": { "op": "tree", "height": 0.5467, "dbh": 0.0027, "crown_depth": 0.2612, "crown_radius": 3.3731, "crown": "column",
          "orders": [ { "count": 23, "angle": 121.57, "angle_top": 9.26, "length": 0.3523, "aim": 117.89, "pull": 0.7607, "divergence": 187.47, "whorl": 12 } ],
          "pipe": 2.4007, "lean": 14.47, "spread": 11.22 } } ] }"#;
    let m = build(text, &BuildParams::new(&style)).unwrap_or_else(|e| panic!("{e:?}"));
    // The recipe built random_524's wood at seed 222.
    let spec = TreeSpec { seed: specula_core::hash::stream_seed(222, "tree"), ..random_524() };
    let wood = spec.build(u64::MAX).unwrap().wood;
    let said = m.extras.stats.iter().find_map(|(_, j)| j.get("wood_triangles")).and_then(|n| n.as_u64()).unwrap() as usize;
    assert_eq!(said, wood.triangle_count(), "the recipe did not build random_524 at seed 222");
    // The 10 µm grid weld opens it (what the test is for).
    let mut grid = wood.clone();
    grid.weld(1e-5);
    assert!(open_edges(&grid) > 0, "the grid weld keeps random_524 at seed 222 closed: the test no longer tells the welds apart");
    // Every triangle kept, and closed.
    assert_eq!(m.lods[0].triangle_count(), wood.triangle_count(), "a triangle of the wood was dropped when it was meshed: not the exact weld");
    assert_eq!(m.open_edges, 0, "the wood is open when it is meshed: not the exact weld");
}

/// Each rule, met by itself: a branch shorter than the least, siblings crowded on a parent, a
/// twig thinner than the least ring; each tree closed and every kept branch by the rules.
#[test]
fn each_rule_prunes_and_the_tree_stays_closed() {
    // Short: a second order whose share of what its parent has left is under the least.
    let short = TreeSpec { orders: vec![order(12, 60.0, 0.3, 80.0, 0.1, 137.5, 1), order(60, 45.0, 0.01, 80.0, 0.1, 137.5, 1)], ..broadleaf(2.0, 0.03, 4) };
    // Crowded: 512 second-order branches on four first-order ones a millimetre long.
    let crowded = TreeSpec { orders: vec![order(4, 60.0, 0.01, 80.0, 0.1, 137.5, 1), order(512, 45.0, 1.0, 80.0, 0.1, 137.5, 1)], ..broadleaf(0.3, 0.004, 6) };
    // Thin: every branch of a 0.8 m tree with a 4 mm trunk.
    let thin = TreeSpec { orders: every_branch(64), ..broadleaf(0.8, 0.004, 8) };
    for (k, spec) in [short, crowded, thin].iter().enumerate() {
        let t = spec.build(u64::MAX).unwrap();
        assert!(t.stats.pruned[k] > 0, "rule {k}: {:?}", t.stats);
        assert_eq!(open_edges(&t.wood), 0, "rule {k}");
        accounted(spec, &t);
        kept_by_the_rules(spec);
    }
}

/// The smallest trunk the mesh holds builds (closed, its branches pruned to what it can carry);
/// one under it is refused by name, with the number to give.
#[test]
fn the_smallest_trunk_builds_and_one_under_it_is_refused() {
    let least = TreeSpec { orders: every_branch(64), ..broadleaf(HEIGHT[0], 2.0 * MIN_RADIUS, 3) };
    let t = least.build(u64::MAX).unwrap();
    assert_eq!(open_edges(&t.wood), 0);
    assert!(t.stats.least_radius >= MIN_RADIUS);
    let er = TreeSpec { dbh: 1.99 * MIN_RADIUS, ..least.clone() }.build(u64::MAX).unwrap_err();
    assert_eq!((er.field, er.limit, er.max), ("dbh", false, Some(2.0 * MIN_RADIUS)), "{er:?}");
}

// The recipe's least trunk is above the least the mesh holds.
const _: () = assert!(DBH[0] >= 2.0 * MIN_RADIUS);

fn random_524() -> TreeSpec {
    let f = |x: f64| f64::from(x as f32);
    TreeSpec {
        height: f(0.5467),
        dbh: f(0.0027),
        crown_depth: f(0.2612),
        crown_radius: f(3.3731),
        crown: Crown::Column,
        orders: vec![Order { count: 23, angle: f(121.57), angle_top: f(9.26), length: f(0.3523), aim: f(117.89), aim_top: f(117.89), pull: f(0.7607), divergence: f(187.47), whorl: 12 }],
        pipe: f(2.4007),
        lean: f(14.47),
        spread: f(11.22),
        flare: 0.0,
        flare_height: 0.0,
        leaves: None,
        seed: specula_core::hash::stream_seed(524, "tree"),
    }
}

/// Found by the search from seed 3 (random_524): twelve first-order branches of one whorl, 0.36
/// mm thick, leaving one point of a 2.7 mm trunk nearly level. Each ring's first point is its
/// direction's nearest to straight up, so the rings of two level branches from one point share
/// their top and bottom points, and the finalize's weld made their caps share a diagonal (4
/// open edges). Now the wood is meshed with the exact weld only (its points were near, not the
/// same: [`PHASE`] no longer decides it, `a_level_whorl_shares_no_point` does), and every branch
/// is kept.
#[test]
fn random_524_is_closed_with_every_branch() {
    let spec = random_524();
    let t = spec.build(u64::MAX).unwrap();
    assert_eq!(open_edges(&t.wood), 0, "{:?}", t.stats);
    assert_eq!(t.stats.branches, [1, 23, 0, 0], "{:?}", t.stats);
    accounted(&spec, &t);
    assert!(t.wood.owners.is_empty(), "each triangle's branch is not handed over");
    // Its foot stands on the ground: the lean takes its highest point there and its lowest at
    // most `2 r sin(lean)` below (the branches the lean takes under the ground raise the rest).
    let low = f64::from(t.wood.bounds().min[1]);
    assert!(low <= 1e-6 && low >= -2.0 * t.stats.base_radius * dmath::sin_f64(spec.lean.to_radians()) - 1e-6, "it stands on the ground: {:?}", t.wood.bounds());
}

/// Found by the plan's soundness search (random_149, scaled into the clamped 60 m ceiling with
/// the same crown ratio, whorl and angle spread): a tall thin column with one order.
#[test]
fn a_tall_thin_column_of_one_order_is_closed() {
    let spec = TreeSpec {
        height: 51.5,
        dbh: 0.2802,
        crown_depth: 16.9,
        crown_radius: 0.7127,
        crown: Crown::Column,
        orders: vec![Order { angle_top: 27.12, ..order(48, 11.36, 0.1444, 29.84, 0.6888, 249.1, 8) }],
        pipe: 1.543,
        lean: 6.73,
        spread: 44.25,
        flare: 0.0,
        flare_height: 0.0,
        leaves: None,
        seed: 149,
    };
    // (Its jitter took angles under 0 at a whorl of eight: identical tubes sharing every vertex.)
    let t = spec.build(u64::MAX).unwrap();
    assert_eq!(open_edges(&t.wood), 0);
}

/// A conifer as the library's spruce is written: whorls of four from a low crown's base, the
/// low ones drooping, a root flare.
fn conifer(seed: u64) -> TreeSpec {
    TreeSpec {
        crown: Crown::Cone,
        crown_depth: 17.5,
        crown_radius: 2.9,
        orders: vec![Order { angle_top: 60.0, aim_top: 75.0, ..order(80, 84.0, 1.0, 135.0, 0.25, 30.0, 4) }, order(200, 65.0, 0.45, 95.0, 0.1, 180.0, 1)],
        flare: 0.45,
        flare_height: 0.36,
        lean: 1.0,
        leaves: Some(Leaves { cards: 800, size: 0.5 }),
        ..broadleaf(18.6, 0.3, seed)
    }
}

/// Foliage is seen from every side: every spray of three cards presents at least `√2/3` of its
/// cards' area to a viewer level with it from any of 72 bearings, and at least a third from any
/// direction of a sphere's 600 (`|n·v|` summed over its cards, each card's normal from its own
/// corners as built, the lean included).
#[test]
fn every_spray_is_seen_from_every_side() {
    let t = conifer(3).build(u64::MAX).unwrap();
    let l = &t.leaves;
    assert_eq!(l.tris.len(), 1600);
    let normal = |k: usize| {
        let p = |i: u32| l.positions[i as usize].map(f64::from);
        let [a, b, c] = l.tris[2 * k].map(p);
        unit(cross(sub(b, a), sub(c, a)))
    };
    let views = |elev: f64, az: f64| {
        let (se, ce) = sin_cos(elev);
        let (sa, ca) = sin_cos(az);
        [ce * ca, se, ce * sa]
    };
    let (mut level, mut any) = (f64::MAX, f64::MAX);
    for s in 0..(800 / CARDS_A_SPRAY as usize) {
        let n: Vec<P> = (0..3).map(|k| normal(3 * s + k)).collect();
        let seen = |v: P| n.iter().map(|x| dot(*x, v).abs()).sum::<f64>() / 3.0;
        for b in 0..72 {
            level = level.min(seen(views(0.0, 5.0 * f64::from(b))));
        }
        for e in 0..25 {
            for b in 0..24 {
                any = any.min(seen(views(-90.0 + 7.5 * f64::from(e), 15.0 * f64::from(b))));
            }
        }
    }
    // (The lean of a degree tilts the sprays with the tree: a level viewer then sees a little
    // less, never under the rule by more than the lean's cosine allows.)
    assert!(level >= SPRAY_LEVEL * 0.999, "a spray level with the viewer shows {level} of its area");
    assert!(any >= 1.0 / 3.0 - 1e-9, "a spray from some direction shows {any} of its area");
}

/// The trunk meets the ground in a flare: its mean radius at the ground is `1 + flare` of the
/// trunk's own there (the lobes average out), its diameter at breast height is the one given,
/// its foot's lowest point at most `2 r sin(lean)` below the ground (that no point of it is above
/// the ground: `a_leaning_trees_foot_stands_on_the_ground`), its
/// sides are by its girth, and every face of it looks out (upright, from its axis).
#[test]
fn the_trunk_meets_the_ground_in_a_flare_and_looks_out() {
    for (spec, sides) in [(conifer(5), 23), (TreeSpec { flare: 0.5, flare_height: 0.6, ..broadleaf(11.0, 0.6, 2) }, 32), (TreeSpec { flare: 0.3, flare_height: 0.25, ..broadleaf(11.7, 0.25, 4) }, 18)] {
        let t = spec.build(u64::MAX).unwrap();
        let sk = spec.grow().unwrap();
        let r0 = sk.branches[0].radii[0];
        assert!((t.stats.foot_radius - (1.0 + spec.flare) * r0).abs() < 1e-9 * r0, "{:?}", t.stats);
        assert!((t.stats.breast_radius - 0.5 * spec.dbh).abs() < 1e-12, "{:?}", t.stats);
        assert_eq!((t.stats.trunk_sides, spec.trunk_sides()), (sides, sides));
        assert!(t.stats.lobes >= LOBES[0] && t.stats.lobes <= LOBES[1].min(sides / 4), "{:?}", t.stats);
        assert_eq!(open_edges(&t.wood), 0);
        accounted(&spec, &t);
        let low = f64::from(t.wood.bounds().min[1]);
        let sunk = 2.0 * t.stats.base_radius * dmath::sin_f64(spec.lean.to_radians());
        assert!(low <= 1e-6 && low >= -sunk - 1e-6, "the foot's lowest point at {low}, {sunk} allowed");
        // Upright, every trunk face looks away from the axis or down (the foot's cap) or up (its tip).
        let up = TreeSpec { lean: 0.0, ..spec.clone() };
        let sk = up.grow().unwrap();
        let (wood, _, _) = up.mesh(&sk);
        let mut faces = 0;
        for (tri, o) in wood.tris.iter().zip(&wood.owners).filter(|(_, o)| **o == 0) {
            let _ = o;
            let [a, b, c] = tri.map(|i| wood.positions[i as usize].map(f64::from));
            let n = cross(sub(b, a), sub(c, a));
            let mid = mul(add(add(a, b), c), 1.0 / 3.0);
            let away = [mid[0], 0.0, mid[2]];
            let out = dot(n, away) > 0.0 || (dot(away, away) < 1e-18 && n[1] != 0.0) || (n[1] < 0.0 && mid[1] <= 1e-6) || n[1] > 0.0 && dot(n, away) >= 0.0;
            assert!(out, "a trunk face turned in at {mid:?}: {n:?}");
            faces += 1;
        }
        assert_eq!(faces, wood_of([1, 0, 0, 0], up.trunk()).1);
    }
    // No flare: the same rule of sides, no lobes, the trunk's own radius at the ground.
    let t = broadleaf(12.0, 0.4, 7).build(u64::MAX).unwrap();
    assert_eq!((t.stats.trunk_sides, t.stats.lobes), (21, 0));
}

/// The first order from the crown's base to its top: the lowest whorl within a quarter of a
/// spacing above the crown's base, the bare leader above the highest between three quarters
/// of a spacing and one; on a cone, the branches shorten whorl by whorl to the top (each
/// whorl's longest no longer than the one below's), and the low ones droop (their tips below
/// where they leave) while the high ones rise.
#[test]
fn whorls_run_from_the_crowns_base_to_its_top_and_shorten_on_a_cone() {
    for seed in 1..=5 {
        let spec = conifer(seed);
        let (base, nodes, gap) = spec.whorls().unwrap();
        assert_eq!(nodes, 20);
        let t = spec.build(u64::MAX).unwrap();
        assert!(t.stats.lowest_branch >= base && t.stats.lowest_branch < base + 0.25 * gap, "{:?} base {base} gap {gap}", t.stats);
        assert!(t.stats.leader > 0.75 * gap && t.stats.leader <= gap, "{:?} gap {gap}", t.stats);
        let sk = spec.grow().unwrap();
        let firsts: Vec<&Branch> = sk.branches.iter().filter(|b| b.order == 1).collect();
        assert_eq!(firsts.len(), 80);
        let mut by_whorl: Vec<(f64, f64)> = Vec::new();
        for b in &firsts {
            match by_whorl.last_mut() {
                Some(w) if w.0 == b.at => w.1 = w.1.max(b.length),
                _ => by_whorl.push((b.at, b.length)),
            }
        }
        assert_eq!(by_whorl.len(), 20);
        for w in by_whorl.windows(2) {
            assert!(w[1].1 <= w[0].1 * (1.0 + 1e-9), "seed {seed}: a whorl at {} m is {} m long over one of {} m", w[1].0, w[1].1, w[0].1);
        }
        let droop = |b: &Branch| b.points.last().unwrap()[1] - b.points[0][1];
        assert!(firsts[..8].iter().all(|b| droop(b) < 0.0), "seed {seed}: the lowest two whorls droop: {:?}", firsts[..8].iter().map(|b| (b.at, b.length, droop(b))).collect::<Vec<_>>());
        assert!(firsts[firsts.len() - 8..].iter().all(|b| droop(b) > 0.0), "seed {seed}: the highest two rise");
    }
}

fn random_462() -> TreeSpec {
    let f = |x: f64| f64::from(x as f32);
    TreeSpec {
        height: f(0.1669),
        dbh: f(0.0227),
        crown_depth: f(0.0261),
        crown_radius: f(0.0256),
        crown: Crown::Column,
        orders: vec![Order { count: 68, angle: f(29.75), angle_top: f(17.74), length: f(0.2445), aim: f(54.64), aim_top: f(137.59), pull: f(0.1217), divergence: f(135.27), whorl: 8 }],
        pipe: f(2.7586),
        lean: f(40.69),
        spread: f(15.09),
        flare: f(0.5623),
        flare_height: f(0.0631),
        leaves: Some(Leaves { cards: 831, size: f(0.0906) }),
        seed: specula_core::hash::stream_seed(462, "tree"),
    }
}

/// Found by the ten-seed search, at seed 7 (review rev-arbor/1, finding 1): random_462, every
/// number inside its range, had a short, thick first-order branch whose rings 1 and 2 met within
/// 1e-7 m on the inside of its bend; two slivers of 5.8e-11 m² fell under the modeller's least
/// triangle, the weld dropped them and four edges opened. Now that branch is left off by the bend
/// rule (`bent`, [`least_band_area`]) and counted, and the tree is closed: its only open edges are
/// its cards' own, by the generator and through a recipe.
#[test]
fn random_462_leaves_off_its_bent_branch_and_is_closed() {
    let spec = random_462();
    let t = spec.build(u64::MAX).unwrap();
    assert_eq!(open_edges(&t.wood), 0, "{:?}", t.stats);
    let mut all = t.wood.clone();
    all.merge(&t.leaves);
    assert_eq!(open_edges(&all), 4 * 831, "the open edges are the cards' own: {:?}", t.stats);
    assert!(t.stats.pruned[3] >= 1, "{:?}", t.stats);
    accounted(&spec, &t);
    kept_by_the_rules(&spec);
    let style = Style::parse(STYLE).unwrap();
    let text = r#"{"recipe":1,"name":"random_462","seed":462,"parts":[{"name":"tree","material":"leaf","generate":{"op":"tree","height":0.1669,"dbh":0.0227,"crown_depth":0.0261,"crown_radius":0.0256,"crown":"column","orders":[{"count":68,"angle":29.75,"angle_top":17.74,"length":0.2445,"aim":54.64,"aim_top":137.59,"pull":0.1217,"divergence":135.27,"whorl":8}],"pipe":2.7586,"lean":40.69,"spread":15.09,"flare":0.5623,"flare_height":0.0631,"leaves":{"cards":831,"size":0.0906},"materials":{"bark":"bark"}}}]}"#;
    let m = build(text, &BuildParams::new(&style)).unwrap();
    assert_eq!(m.open_edges, 4 * 831);
    let bent = m.extras.stats.iter().find_map(|(_, j)| j.get("pruned")).and_then(|p| p.get("bent")).and_then(|n| n.as_u64());
    assert_eq!(bent, Some(u64::from(t.stats.pruned[3])), "the recipe says what the bend rule left off");
}

/// A branch of `segs` segments of `l` metres turning `theta` degrees at each ring toward +Y (the
/// inside of its bend is its frame's first direction, so a ring's first point lies there), its
/// rings `r` thick tapering by a tenth a ring.
fn bend(order: usize, l: f64, theta: f64, r: f64) -> Branch {
    let segs = SEGMENTS[order] as usize;
    let mut points = vec![[0.0; 3]];
    for i in 0..segs {
        let (s, c) = sin_cos(theta * i as f64);
        let p = *points.last().unwrap();
        points.push(add(p, [c * l, s * l, 0.0]));
    }
    let radii = (0..segs).map(|i| (r * (1.0 - 0.1 * i as f64)).max(MIN_RADIUS)).collect();
    Branch { order, parent: Some(0), at: 0.0, length: l * segs as f64, points, along: even(l * segs as f64, segs), children: Vec::new(), radii, weight: Vec::new() }
}

/// The bend's bound around its margin, on short thick bent branches of every order: a branch whose
/// segments are a thousandth longer than the bound asks is built with every triangle at least the
/// bound (and the margin times the modeller's least), none dropped by the weld, closed; a
/// thousandth shorter, the bound is under the margin and the rule leaves it off. The bound is a
/// lower bound: no triangle of the built tube is under it.
#[test]
fn the_bends_bound_keeps_every_triangle_and_leaves_off_what_it_cannot() {
    let floor = BEND_MARGIN * f64::from(crate::mesh::MIN_TRIANGLE_AREA);
    let area = |s: &Shape| s.tris.iter().map(|t| {
        let [a, b, c] = t.map(|i| s.positions[i as usize].map(f64::from));
        0.5 * dot(cross(sub(b, a), sub(c, a)), cross(sub(b, a), sub(c, a))).sqrt()
    }).fold(f64::INFINITY, f64::min);
    let mut cases = 0;
    for (order, sides) in SIDES.iter().enumerate().skip(1) {
        let n = *sides as usize;
        for theta in [15.0, 40.0, 70.0] {
            for r in [MIN_RADIUS, 4e-4, 2e-3] {
                let least = |l: f64| { let b = bend(order, l, theta, r); least_band_area(&b.points, &b.radii, n) };
                // The bound grows with the segment's length: the length at the margin, by halving.
                let (mut lo, mut hi) = (0.0, 1.0);
                for _ in 0..200 {
                    let mid = 0.5 * (lo + hi);
                    if least(mid) < floor { lo = mid } else { hi = mid }
                }
                assert!(least(hi * 0.999) < floor, "order {order}, {theta}°, r {r}: a thousandth shorter is left off");
                let b = bend(order, hi * 1.001, theta, r);
                let bound = least_band_area(&b.points, &b.radii, n);
                assert!(bound >= floor);
                let mut s = Shape::default();
                tube(&mut s, &b, n, 0.0, &|p| canon([p[0] as f32, p[1] as f32, p[2] as f32]));
                let built = area(&s);
                assert!(built >= bound * (1.0 - 1e-3), "order {order}, {theta}°, r {r}: a triangle of {built} m² under the bound {bound}");
                let tris = s.triangle_count();
                let mut welded = s.clone();
                welded.weld_exact();
                assert_eq!((welded.triangle_count(), open_edges(&s)), (tris, 0), "order {order}, {theta}°, r {r}: just inside the bound, closed");
                cases += 1;
            }
        }
    }
    assert_eq!(cases, 27);
}

/// The trunk needs no bend rule: at the corners of the generator's ranges (the shortest tree on
/// the widest flared foot of 32 sides, leaning its most, with a whorl spacing at its least; the
/// tallest at the slenderness ceiling; the thinnest legal trunk at its tallest) every triangle of
/// its tube is at least the margin times the modeller's least ([`least_band_area`], "The trunk").
#[test]
fn every_trunk_triangle_keeps_the_margin_at_the_ranges_corners() {
    let floor = BEND_MARGIN * f64::from(crate::mesh::MIN_TRIANGLE_AREA);
    let squat = TreeSpec { orders: vec![order(MAX_COUNT[0], 60.0, 1.0, 80.0, 0.1, 137.5, 1)], crown_depth: HEIGHT[0], pipe: PIPE[0], lean: LEAN[1], flare: FLARE[1], flare_height: FLARE_HEIGHT[1], ..broadleaf(HEIGHT[0], 0.24, 5) };
    let tall = TreeSpec { orders: every_branch(64), lean: LEAN[1], flare: FLARE[1], flare_height: 1.0, ..broadleaf(HEIGHT[1], HEIGHT[1] / MAX_SLENDERNESS, 6) };
    let slender = TreeSpec { orders: every_branch(64), lean: LEAN[1], flare: FLARE[1], flare_height: 0.05, ..broadleaf(MAX_SLENDERNESS * DBH[0], DBH[0], 7) };
    for (name, spec, sides) in [("squat", squat, 32), ("tall", tall, 32), ("slender", slender, 10)] {
        assert!(spec.check(u64::MAX).is_ok(), "{name} must be a legal corner");
        assert_eq!(spec.trunk_sides(), sides, "{name}");
        let sk = spec.grow().unwrap();
        let (wood, _, _) = spec.mesh(&sk);
        let mut least = f64::INFINITY;
        for (t, _) in wood.tris.iter().zip(&wood.owners).filter(|(_, o)| **o == 0) {
            let [a, b, c] = t.map(|i| wood.positions[i as usize].map(f64::from));
            let n = cross(sub(b, a), sub(c, a));
            least = least.min(0.5 * dot(n, n).sqrt());
        }
        assert!(least >= floor, "{name}: a trunk triangle of {least} m², under {floor}");
    }
}


/// A leaning tree's foot stands on the ground (review rev-arbor/1, finding 2): its lowest ring is
/// sunk `r tan(lean)`, `r` its widest radius, so the lean takes the highest point of the circle of
/// that radius to the ground. No point of the ring is above the ground, the point on its axis is
/// `r sin(lean)` below it, and the ring's highest point comes within the polygon's sag and its
/// lobes of the ground (`r sin(lean)` times what a side's sag and the narrowest lobe leave). The
/// first `sides` points of the wood are that ring and the next is its axis's (the raise for a low
/// branch moves neither). (A polygon's highest point is on the ground only where a corner of its
/// widest lies toward the lean: within 1e-6 of it is not what a ring of corners can promise.)
#[test]
fn a_leaning_trees_foot_stands_on_the_ground() {
    let lobed = TreeSpec { lean: 30.0, flare: 0.5, flare_height: 0.6, ..broadleaf(11.0, 0.6, 2) };
    let round = TreeSpec { lean: LEAN[1], ..broadleaf(12.0, 0.4, 7) };
    for (name, spec) in [("lobed", lobed), ("round", round), ("conifer", TreeSpec { lean: 12.0, ..conifer(4) }), ("random_462", random_462())] {
        let t = spec.build(u64::MAX).unwrap();
        let n = t.stats.trunk_sides as usize;
        let (sl, _) = sin_cos(spec.lean);
        let r = t.stats.base_radius;
        let highest = t.wood.positions[..n].iter().map(|p| f64::from(p[1])).fold(f64::NEG_INFINITY, f64::max);
        let axis = f64::from(t.wood.positions[n][1]);
        assert!(highest <= 1e-6, "{name}: the foot's highest point at {highest}, above the ground");
        assert!((axis + r * sl).abs() <= 1e-6, "{name}: the foot's axis at {axis}, not -r sin(lean) = {}", -r * sl);
        // The narrowest corner's radius against the widest, and a side's sag.
        let sag = 1.0 - dmath::cos_f64(dmath::PI / n as f64);
        let narrowest = t.wood.positions[..n].iter().map(|p| { let q = sub(p.map(f64::from), t.wood.positions[n].map(f64::from)); dot(q, q).sqrt() }).fold(f64::INFINITY, f64::min);
        let room = r * sl * sag + (r - narrowest) * sl + 1e-6;
        assert!(highest >= -room, "{name}: the foot's highest point at {highest}, more than {room} below the ground");
    }
}

/// Branches asked of an order whose every parent was left off (review rev-arbor/1, finding 11)
/// are counted, as orphaned, by the generator and in the recipe's stat line: a first order too
/// short to keep (a hundredth of the way to a crown a millimetre wide) leaves the second and third
/// with nothing to grow on.
#[test]
fn branches_with_no_parent_left_are_counted_as_orphaned() {
    let style = Style::parse(STYLE).unwrap();
    let text = r#"{ "recipe": 1, "name": "orphans", "seed": 4, "parts": [ { "name": "tree", "material": "bark",
        "generate": { "op": "tree", "height": 2, "dbh": 0.03, "crown_depth": 1, "crown_radius": 0.001,
          "orders": [ { "count": 10, "length": 0.01 }, { "count": 50 }, { "count": 100 } ] } } ] }"#;
    let m = build(text, &BuildParams::new(&style)).unwrap();
    let pruned = m.extras.stats.iter().find_map(|(_, j)| j.get("pruned")).unwrap();
    let said = |k: &str| pruned.get(k).and_then(|n| n.as_u64()).unwrap();
    assert_eq!((said("short"), said("orphaned")), (10, 150), "{pruned:?}");
    let spec = TreeSpec { orders: vec![order(10, 45.0, 0.01, 90.0, 0.0, 137.5, 1), order(50, 45.0, 0.5, 90.0, 0.0, 137.5, 1), order(100, 45.0, 0.5, 90.0, 0.0, 137.5, 1)], crown_depth: 1.0, crown_radius: 0.001, lean: 0.0, spread: 0.0, ..broadleaf(2.0, 0.03, 4) };
    let t = spec.build(u64::MAX).unwrap();
    assert_eq!((t.stats.branches, t.stats.pruned), ([1, 0, 0, 0], [10, 0, 0, 0, 150]));
    accounted(&spec, &t);
}

/// `TreeSpec::check` ranges every number as a recipe does (review rev-arbor/1, finding 10), so
/// the public type builds no NaN radius without the recipe's glue: a pipe exponent that is not a
/// number, a whorl past its most, a lean past its most, an order's pull that is not a number and a
/// card past its largest are each refused by name, with the range's most.
#[test]
fn check_ranges_every_number_and_refuses_what_is_not_one() {
    let ok = broadleaf(12.0, 0.4, 7);
    assert!(ok.check(u64::MAX).is_ok());
    let field = |spec: TreeSpec| spec.check(u64::MAX).map(|_| ()).unwrap_err();
    let er = field(TreeSpec { pipe: f64::NAN, ..ok.clone() });
    assert_eq!((er.field, er.max), ("pipe", Some(PIPE[1])), "{er:?}");
    let mut whorl = ok.clone();
    whorl.orders[0].whorl = WHORL[1] + 1;
    let er = field(whorl);
    assert_eq!((er.field, er.max), ("orders", Some(f64::from(WHORL[1]))), "{er:?}");
    assert!(er.message.contains("order 1's whorl"), "{}", er.message);
    let er = field(TreeSpec { lean: LEAN[1] + 1.0, ..ok.clone() });
    assert_eq!(er.field, "lean", "{er:?}");
    let mut pull = ok.clone();
    pull.orders[2].pull = f64::NAN;
    let er = field(pull);
    assert!(er.field == "orders" && er.message.contains("order 3's pull"), "{er:?}");
    let er = field(TreeSpec { leaves: Some(Leaves { cards: 3, size: LEAF[1] * 2.0 }), ..ok.clone() });
    assert_eq!(er.field, "leaves", "{er:?}");
    let er = field(TreeSpec { height: f64::INFINITY, ..ok });
    assert_eq!(er.field, "height", "{er:?}");
}

/// What [`PHASE`] does (review rev-arbor/1, finding 3): two branches of one whorl that leave their
/// point alike (level, at one angle and one radius, no jitter) would start their rings at the
/// same points, the top and bottom of their bases, and their caps would share the diagonal
/// between them. Each starts its rings a golden share of a side round from the one before, so
/// no two tubes share a point and the tree is closed.
#[test]
fn a_level_whorl_shares_no_point() {
    let spec = TreeSpec { orders: vec![Order { angle_top: 90.0, ..order(2, 90.0, 0.5, 90.0, 0.0, 137.5, 2) }], lean: 0.0, spread: 0.0, crown: Crown::Ellipsoid, ..broadleaf(2.0, 0.03, 1) };
    let sk = spec.grow().unwrap();
    let whorl: Vec<&Branch> = sk.branches.iter().filter(|b| b.order == 1).collect();
    assert_eq!(whorl.len(), 2);
    assert_eq!((whorl[0].at, whorl[0].radii[0]), (whorl[1].at, whorl[1].radii[0]), "the two leave one point at one radius");
    assert!(whorl.iter().all(|b| { let d = unit(sub(b.points[1], b.points[0])); d[1].abs() < 1e-12 }), "both level");
    assert_eq!(apart(&spec), [0, 0, 0, 0], "[open edges of tubes alone, points two tubes share, two cards, a card and the wood]");
    assert_eq!(open_edges(&spec.build(u64::MAX).unwrap().wood), 0);
}

/// The flare is the cubic it is said to be (review rev-arbor/1, finding 3): the trunk's rings at a
/// quarter and a half of the flare's height are, on average round them (the lobes average out),
/// `1 + flare (1 - y/h)³` times the pipe rule's radius there.
#[test]
fn the_flare_follows_its_cubic_at_two_heights() {
    let spec = TreeSpec { flare: 0.5, flare_height: 0.8, lean: 0.0, ..broadleaf(12.0, 0.4, 3) };
    let sk = spec.grow().unwrap();
    let (wood, _, _) = spec.mesh(&sk);
    let (trunk, n) = (&sk.branches[0], spec.trunk_sides() as usize);
    for k in [0.25, 0.5] {
        let y = k * 0.8;
        let i = trunk.along.iter().position(|a| (a - y).abs() < 1e-12).unwrap_or_else(|| panic!("no ring at {y}"));
        let first = i * n + 1;
        let mean = wood.positions[first..first + n].iter().map(|p| dmath::hypot_f64(f64::from(p[0]), f64::from(p[2]))).sum::<f64>() / n as f64;
        let u = 1.0 - k;
        let want = trunk.radii[i] * (1.0 + 0.5 * u * u * u);
        assert!((mean / want - 1.0).abs() < 1e-6, "at {y} m the ring's mean radius is {mean}, the cubic's {want}");
    }
}

/// The recipe's stat line says what the generator left off, rule by rule (review rev-arbor/1,
/// finding 3): random_370 (short), random_462 (bent) and the orphans' recipe, each against the
/// generator's own stats.
#[test]
fn the_recipes_stat_line_says_what_was_left_off() {
    let style = Style::parse(STYLE).unwrap();
    let r370 = r#"{ "recipe": 1, "name": "random_370", "seed": 370, "parts": [ { "name": "tree", "material": "bark",
        "generate": { "op": "tree", "height": 0.3788, "dbh": 0.0078, "crown_depth": 0.0106, "crown_radius": 5.434, "crown": "ellipsoid",
          "orders": [ { "count": 35, "angle": 12.25, "angle_top": 109.32, "length": 0.9249, "aim": 108.61, "pull": 0.8748, "divergence": 41.65, "whorl": 9 },
                      { "count": 471, "angle": 164.57, "length": 0.1549, "aim": 118.1, "pull": 0.2902, "divergence": 37.32 },
                      { "count": 548, "angle": 149.82, "length": 1.189, "aim": 113.11, "pull": 0.436, "divergence": 111.44 } ],
          "pipe": 2.1701, "lean": 35.58, "spread": 9.43 } } ] }"#;
    let r462 = r#"{"recipe":1,"name":"random_462","seed":462,"parts":[{"name":"tree","material":"leaf","generate":{"op":"tree","height":0.1669,"dbh":0.0227,"crown_depth":0.0261,"crown_radius":0.0256,"crown":"column","orders":[{"count":68,"angle":29.75,"angle_top":17.74,"length":0.2445,"aim":54.64,"aim_top":137.59,"pull":0.1217,"divergence":135.27,"whorl":8}],"pipe":2.7586,"lean":40.69,"spread":15.09,"flare":0.5623,"flare_height":0.0631,"leaves":{"cards":831,"size":0.0906},"materials":{"bark":"bark"}}}]}"#;
    let mut seen = [0u32; 5];
    for (name, text, spec) in [("random_370", r370, random_370()), ("random_462", r462, random_462())] {
        let m = build(text, &BuildParams::new(&style)).unwrap();
        let pruned = m.extras.stats.iter().find_map(|(_, j)| j.get("pruned")).unwrap();
        let said: Vec<u64> = ["short", "crowded", "thin", "bent", "orphaned"].iter().map(|k| pruned.get(k).and_then(|n| n.as_u64()).unwrap()).collect();
        let t = spec.build(u64::MAX).unwrap();
        assert_eq!(said, t.stats.pruned.map(u64::from).to_vec(), "{name}");
        for (s, p) in seen.iter_mut().zip(t.stats.pruned) {
            *s += p;
        }
    }
    assert!(seen[0] > 0 && seen[3] > 0, "short and bent are each met: {seen:?}");
}

/// What was built is held to what was counted in every build, not only a debug one (review
/// rev-arbor/1, finding 3): work past the count, or wood other than its branches make, is refused
/// by name, as a ceiling.
#[test]
fn a_build_past_its_count_is_refused_by_name() {
    let c = Count { wood_triangles: 100, work: 1_000, ..Count::default() };
    assert!(held_to(&c, 100, 100, 1_000).is_ok());
    let er = held_to(&c, 100, 100, 1_001).unwrap_err();
    assert_eq!((er.field, er.limit, er.measured, er.max), ("orders", true, Some(1_001.0), Some(1_000.0)), "{er:?}");
    let er = held_to(&c, 101, 101, 10).unwrap_err();
    assert_eq!((er.field, er.limit, er.max), ("orders", true, Some(100.0)), "{er:?}");
    assert!(held_to(&c, 98, 100, 10).is_err(), "wood other than its branches make");
}

/// Extreme out-of-game heights (150–200 m) and extreme thin poles at tall heights are refused
/// by name rather than building a mesh whose top rings approach f32 weld precision; a tree at
/// the height and slenderness ceiling (`HEIGHT[1]`, `HEIGHT[1] / MAX_SLENDERNESS`) still builds
/// closed.
#[test]
fn extreme_heights_and_slender_poles_are_refused_by_name() {
    let style = Style::parse(STYLE).unwrap();
    // 150–200 m thin-trunked trees refused by height (both API and recipe).
    for (h, d) in [(150.0, 0.2), (200.0, 0.001), (200.0, 0.5)] {
        let spec = broadleaf(h, d, 3);
        let er = spec.check(u64::MAX).unwrap_err();
        assert_eq!((er.field, er.limit, er.max), ("height", false, Some(HEIGHT[1])), "{h} m / {d} m: {er:?}");
        assert_eq!(spec.build(u64::MAX).unwrap_err().field, "height");
        let text = format!(
            r#"{{ "recipe": 1, "name": "giant", "seed": 3, "parts": [ {{ "name": "tree", "material": "bark",
               "generate": {{ "op": "tree", "height": {h}, "dbh": {d}, "crown_depth": 20, "crown_radius": 5 }} }} ] }}"#
        );
        let er = build(&text, &BuildParams::new(&style)).unwrap_err();
        assert_eq!(er.path, "parts[0].generate.height", "{er:?}");
    }
    // Extreme thin poles inside HEIGHT are refused by dbh with the slenderness ratio.
    for (h, d) in [(60.0, 0.001), (60.0, 0.1), (60.0, 0.23), (20.0, 0.01)] {
        let spec = broadleaf(h, d, 4);
        let er = spec.check(u64::MAX).unwrap_err();
        assert_eq!((er.field, er.limit, er.max), ("dbh", false, Some(MAX_SLENDERNESS)), "{h} m / {d} m: {er:?}");
        assert!(er.measured.is_some_and(|m| (m - h / d).abs() < 1e-9), "{er:?}");
        assert_eq!(spec.build(u64::MAX).unwrap_err().field, "dbh");
        let text = format!(
            r#"{{ "recipe": 1, "name": "pole", "seed": 4, "parts": [ {{ "name": "tree", "material": "bark",
               "generate": {{ "op": "tree", "height": {h}, "dbh": {d}, "crown_depth": 5, "crown_radius": 2 }} }} ] }}"#
        );
        let er = build(&text, &BuildParams::new(&style)).unwrap_err();
        assert_eq!(er.path, "parts[0].generate.dbh", "{er:?}");
    }
    // Clamped upper ceilings on dbh, crown and flare_height refuse past their limits.
    assert_eq!(TreeSpec { dbh: DBH[1] + 1.0, ..broadleaf(20.0, 1.0, 1) }.check(u64::MAX).unwrap_err().field, "dbh");
    assert_eq!(TreeSpec { crown_radius: CROWN[1] + 1.0, ..broadleaf(20.0, 1.0, 1) }.check(u64::MAX).unwrap_err().field, "crown_radius");
    assert_eq!(TreeSpec { flare_height: FLARE_HEIGHT[1] + 1.0, ..broadleaf(20.0, 1.0, 1) }.check(u64::MAX).unwrap_err().field, "flare_height");
    // The tallest legal slender tree builds 100% closed with every branch order and thinnest pipe.
    let edge = TreeSpec {
        orders: every_branch(64),
        crown_depth: HEIGHT[1] - 0.1,
        crown_radius: CROWN[1],
        pipe: PIPE[0],
        lean: LEAN[1],
        ..broadleaf(HEIGHT[1], HEIGHT[1] / MAX_SLENDERNESS, 5)
    };
    let t = edge.build(u64::MAX).unwrap();
    assert_eq!(open_edges(&t.wood), 0, "{:?}", t.stats);
    accounted(&edge, &t);
}

/// Direct checks on [`least_band_area`] closing surviving mutation gaps:
/// (1) the tip segment (`i + 1 == segs`) with both straight and bent last ring (`* cos_a`);
/// (2) interior band first term vs second term independently, with taper (`r(i)` vs `r(i+1)`);
/// (3) flooring ring radii under [`MIN_RADIUS`] inside `least_band_area` (as `grow` calls it
/// before its own flooring pass).
#[test]
fn least_band_area_covers_tip_band_both_terms_and_floor() {
    let sides = 6usize;
    let (s, _) = sin_cos(180.0 / sides as f64); // sin(30°) = 0.5
    // (1a) Straight branch whose tip segment is short and thin: the tip band is the unique minimum.
    let pts = [[0.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 2.0, 0.0], [0.0, 2.002, 0.0]];
    let rad = [0.01, 0.01, 2e-4];
    let want_tip = 2e-4 * s * 0.002;
    let got = least_band_area(&pts, &rad, sides);
    assert!((got - want_tip).abs() <= 1e-12 * want_tip, "straight tip: got {got}, want {want_tip}");

    // (1b) Bent at the last ring (60° turn into the tip segment): `cos_a = cos(30°)`.
    let (s60, c60) = sin_cos(60.0);
    let l_tip = 0.002;
    let pts_bent_tip = [[0.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 2.0, 0.0], [l_tip * s60, 2.0 + l_tip * c60, 0.0]];
    let (_, cos30) = sin_cos(30.0);
    let want_bent_tip = 2e-4 * s * l_tip * cos30;
    let got_bent_tip = least_band_area(&pts_bent_tip, &rad, sides);
    assert!((got_bent_tip - want_bent_tip).abs() <= 1e-12 * want_bent_tip, "bent tip: got {got_bent_tip}, want {want_bent_tip}");
    assert!(got_bent_tip < want_tip * 0.9, "bend at last ring lowers tip bound by cos(30°)");

    // (2a) Interior band where term 1 (`r(i) * s * (l * cos_a - r(i+1) * sin_phi)`) is strictly
    // smaller than term 2: seg 0 -> seg 1 bends 60° (so ring 1 has cos_a = cos 30°), seg 1 -> seg 2
    // is straight (ring 2 has cos_b = 1.0, sin_phi = sin 30°), uniform radius `r`, long tip.
    let l1 = 0.02;
    let r = 0.002;
    let pts_t1 = [
        [0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [l1 * s60, 1.0 + l1 * c60, 0.0],
        [(l1 + 1.0) * s60, 1.0 + (l1 + 1.0) * c60, 0.0],
    ];
    let rad_u = [r, r, r];
    let (sin30, _) = sin_cos(30.0);
    let want_t1 = r * s * (l1 * cos30 - r * sin30);
    let term_2 = r * s * (l1 * 1.0 - r * sin30);
    assert!(want_t1 < term_2 * 0.9, "term 1 must be strictly smaller than term 2");
    let got_t1 = least_band_area(&pts_t1, &rad_u, sides);
    assert!((got_t1 - want_t1).abs() <= 1e-12 * want_t1, "interior term 1: got {got_t1}, want {want_t1}");

    // (2b) Interior band where term 2 (`r(i+1) * s * (l * cos_b - r(i) * sin_phi)`) is strictly
    // smaller than term 1, with taper `r0 > r1`: seg 0 is straight at ring 0 (cos_a = 1), bends
    // 60° at ring 1 (cos_b = cos 30°, sin_phi = sin 30°), long seg 1 and tip.
    let (r0, r1) = (0.003, 0.001);
    let l0 = 0.01;
    let pts_t2 = [
        [0.0, 0.0, 0.0],
        [0.0, l0, 0.0],
        [1.0 * s60, l0 + 1.0 * c60, 0.0],
        [2.0 * s60, l0 + 2.0 * c60, 0.0],
    ];
    let rad_taper = [r0, r1, r1];
    let term_1 = r0 * s * (l0 * 1.0 - r1 * sin30);
    let want_t2 = r1 * s * (l0 * cos30 - r0 * sin30);
    let swapped = r1 * s * (l0 * cos30 - r1 * sin30);
    assert!(want_t2 < term_1 * 0.5 && want_t2 < swapped * 0.9, "tapered term 2 must be distinct from term 1 and un-tapered");
    let got_t2 = least_band_area(&pts_t2, &rad_taper, sides);
    assert!((got_t2 - want_t2).abs() <= 1e-12 * want_t2, "interior tapered term 2: got {got_t2}, want {want_t2}");

    // (3) Radii below MIN_RADIUS are floored to MIN_RADIUS inside `least_band_area`.
    let pts_floor = [[0.0, 0.0, 0.0], [0.0, 0.1, 0.0], [0.0, 0.2, 0.0], [0.0, 0.205, 0.0]];
    let sub_min = least_band_area(&pts_floor, &[1e-3, 1e-6, 1e-6], sides);
    let at_min = least_band_area(&pts_floor, &[1e-3, MIN_RADIUS, MIN_RADIUS], sides);
    let want_floor = MIN_RADIUS * s * 0.005;
    assert!((sub_min - at_min).abs() <= 1e-15 && (sub_min - want_floor).abs() <= 1e-12 * want_floor, "floored: {sub_min} vs {at_min} vs {want_floor}");
}

/// The 4th pruning rule (`bent`) prunes at `BEND_MARGIN = 4.0` times `MIN_TRIANGLE_AREA` (checked
/// against literal `4.0`, so any change to `BEND_MARGIN` fails this test): on a single sharply
/// curving branch, the bisected threshold splits right at `4e-10 m²`.
#[test]
fn bend_pruning_threshold_holds_at_four_times_min_area() {
    assert_eq!(BEND_MARGIN, 4.0);
    let min_area = f64::from(crate::mesh::MIN_TRIANGLE_AREA);
    let expected_floor = 4.0 * min_area;
    let make = |len_share: f64| TreeSpec {
        height: 0.5,
        dbh: 0.02,
        crown_depth: 0.4,
        crown_radius: 0.1,
        crown: Crown::Column,
        orders: vec![Order { angle_top: 90.0, aim_top: 0.0, ..order(1, 90.0, len_share, 0.0, 0.9, 137.5, 1) }],
        pipe: 2.0,
        lean: 0.0,
        spread: 0.0,
        flare: 0.0,
        flare_height: 0.0,
        leaves: None,
        seed: 1,
    };
    assert_eq!(make(0.05).grow().unwrap().pruned[3], 1, "short curved branch must be pruned as bent");
    assert_eq!(make(1.0).grow().unwrap().pruned[3], 0, "long curved branch must be kept");
    let (mut lo, mut hi) = (0.05, 1.0);
    for _ in 0..50 {
        let mid = 0.5 * (lo + hi);
        if make(mid).grow().unwrap().pruned[3] == 1 {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let sk_hi = make(hi).grow().unwrap();
    assert_eq!((sk_hi.pruned, sk_hi.branches.len()), ([0, 0, 0, 0, 0], 2));
    let br = &sk_hi.branches[1];
    let area_hi = least_band_area(&br.points, &br.radii, SIDES[1] as usize);
    assert!(area_hi >= expected_floor && area_hi < 4.01 * min_area, "just kept: area {area_hi} against {expected_floor}");
    let scale = lo / hi;
    let origin = br.points[0];
    let pts_lo: Vec<P> = br.points.iter().map(|p| add(origin, mul(sub(*p, origin), scale))).collect();
    let area_lo = least_band_area(&pts_lo, &br.radii, SIDES[1] as usize);
    assert!(area_lo <= expected_floor && area_lo > 3.99 * min_area, "just pruned: area {area_lo} against {expected_floor}");
    let t_lo = make(lo).build(u64::MAX).unwrap();
    let t_hi = make(hi).build(u64::MAX).unwrap();
    assert_eq!((t_lo.stats.branches[1], t_lo.stats.pruned[3], open_edges(&t_lo.wood)), (0, 1, 0));
    assert_eq!((t_hi.stats.branches[1], t_hi.stats.pruned[3], open_edges(&t_hi.wood)), (1, 0, 0));
}

/// Envelope probes (`WORK_PROBE = 60`) are charged in both [`TreeSpec::count`] and
/// [`TreeSpec::build`], counting `reach` (march + bisect) and `trim` (initial check plus every
/// bisection step): pins exact probe counts and work charges so dropping `WORK_PROBE` or any
/// probe increment fails.
#[test]
fn probes_are_charged_at_work_probe_in_count_and_build() {
    assert_eq!((WORK_VERTEX, WORK_PROBE), (400, 60));
    // Trunk-only tree: zero probes, work is purely vertex work.
    let bare_trunk = TreeSpec { orders: Vec::new(), ..broadleaf(4.0, 0.2, 1) };
    let sk0 = bare_trunk.grow().unwrap();
    let t0 = bare_trunk.build(u64::MAX).unwrap();
    let c0 = bare_trunk.count();
    assert_eq!(sk0.probes, 0);
    assert_eq!(c0.work, c0.vertices * 400);
    assert_eq!(t0.stats.work, t0.wood.positions.len() as u64 * 400);

    // One horizontal branch in a Column crown: `far = 2 * (2.0625 + 0.9375) = 6.0`,
    // `step = 6.0 / 48 = 0.125` (exact binary fraction), so `i = 1..=16` lie strictly inside
    // `2.0625` and `i = 17` (`2.125`) exits -> 17 march probes + `BISECT` (14) = 31 reach probes.
    let single = |len_share: f64| TreeSpec {
        height: 4.0,
        dbh: 0.2,
        crown_depth: 0.9375,
        crown_radius: 2.0625,
        crown: Crown::Column,
        orders: vec![Order { angle_top: 90.0, aim_top: 90.0, ..order(1, 90.0, len_share, 90.0, 0.0, 137.5, 1) }],
        pipe: 2.0,
        lean: 0.0,
        spread: 0.0,
        flare: 0.0,
        flare_height: 0.0,
        leaves: None,
        seed: 1,
    };
    let untrimmed_spec = single(0.5);
    let trimmed_spec = single(1.5);
    let c = untrimmed_spec.count();
    let s1 = SEGMENTS[1] as u64;
    let max_probes_1 = u64::from(MARCH + BISECT) + (s1 + 1) * u64::from(BISECT + 1);
    assert_eq!(c.work, c.vertices * 400 + max_probes_1 * 60);

    let sk_u = untrimmed_spec.grow().unwrap();
    let t_u = untrimmed_spec.build(u64::MAX).unwrap();
    let reach_probes = 17 + u64::from(BISECT);
    let want_u_probes = reach_probes + (s1 + 1);
    let v_work_u = t_u.wood.positions.len() as u64 * 400;
    assert_eq!(t_u.stats.trimmed, 0);
    assert_eq!(sk_u.probes, want_u_probes);
    assert_eq!(t_u.stats.work, v_work_u + want_u_probes * 60);

    let sk_t = trimmed_spec.grow().unwrap();
    let t_t = trimmed_spec.build(u64::MAX).unwrap();
    let want_t_probes = reach_probes + (s1 + 1) * u64::from(BISECT + 1);
    let v_work_t = t_t.wood.positions.len() as u64 * 400;
    assert_eq!(t_t.stats.trimmed, 1);
    assert_eq!(sk_t.probes, want_t_probes);
    assert_eq!(t_t.stats.work, v_work_t + want_t_probes * 60);
    assert_eq!(t_t.stats.work - t_u.stats.work, u64::from(BISECT) * (s1 + 1) * 60);
    assert!(t_t.stats.work <= c.work);

    // Multi-order tree with leaves: `count()` and `build()` both include probe work at 60/probe.
    let multi = TreeSpec { leaves: Some(Leaves { cards: 30, size: 0.4 }), ..broadleaf(12.0, 0.4, 7) };
    let cm = multi.count();
    let max_probes_m: u64 = (1..=MAX_ORDERS)
        .map(|k| u64::from(cm.branches[k]) * (u64::from(MARCH + BISECT) + (SEGMENTS[k] as u64 + 1) * u64::from(BISECT + 1)))
        .sum();
    assert_eq!(cm.work, (cm.vertices + 4 * u64::from(cm.cards)) * 400 + max_probes_m * 60);
    let sk_m = multi.grow().unwrap();
    let t_m = multi.build(u64::MAX).unwrap();
    let vm = (t_m.wood.positions.len() + t_m.leaves.positions.len()) as u64 * 400;
    assert!(sk_m.probes > 0 && t_m.stats.work == vm + sk_m.probes * 60 && t_m.stats.work <= cm.work);
}
