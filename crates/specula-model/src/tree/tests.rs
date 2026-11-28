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
    let (wood, leaves) = spec.mesh(&sk);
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
    for (name, spec) in [("spruce", spruce), ("leafy", leafy), ("tiny", tiny), ("random_370", random_370()), ("random_524", random_524())] {
        assert_eq!(apart(&spec), [0, 0, 0, 0], "{name}: [open edges of tubes alone, points two tubes share, two cards, a card and the wood]");
    }
}

/// Every branch the count placed is built or counted as pruned (each order had a branch to grow
/// on), and what was built is what its branches make.
fn accounted(spec: &TreeSpec, t: &Built) {
    let c = spec.count();
    let kept: u32 = t.stats.branches[1..].iter().sum();
    let (placed, counted) = (kept + t.stats.pruned.iter().sum::<u32>(), c.branches[1..].iter().sum::<u32>());
    // (An order with nothing kept below it may have had nothing to grow on.)
    if (1..=MAX_ORDERS).all(|k| c.branches[k] == 0 || t.stats.branches[k] > 0) {
        assert_eq!(placed, counted, "kept {:?}, pruned {:?}, counted {:?}", t.stats.branches, t.stats.pruned, c.branches);
    } else {
        assert!(placed <= counted, "kept {:?}, pruned {:?}, counted {:?}", t.stats.branches, t.stats.pruned, c.branches);
    }
    assert_eq!(t.wood.triangle_count(), wood_of(t.stats.branches).1, "what was built is what its branches make");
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
    let o = |count: u32, angle: f64, angle_top: f64, length: f64, aim: f64, pull: f64, divergence: f64, whorl: u32| Order { count, angle: f(angle), angle_top: f(angle_top), length: f(length), aim: f(aim), pull: f(pull), divergence: f(divergence), whorl };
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

/// Each rule, met by itself: a branch shorter than the least, siblings crowded on a parent, a
/// twig thinner than the least ring; each tree closed and every kept branch by the rules.
#[test]
fn each_rule_prunes_and_the_tree_stays_closed() {
    // Short: a second order whose share of what its parent has left is under the least.
    let short = TreeSpec { orders: vec![order(12, 60.0, 0.3, 80.0, 0.1, 137.5, 1), order(60, 45.0, 0.01, 80.0, 0.1, 137.5, 1)], ..broadleaf(2.0, 0.03, 4) };
    // Crowded: 512 second-order branches on four first-order ones a millimetre long.
    let crowded = TreeSpec { orders: vec![order(4, 60.0, 0.01, 80.0, 0.1, 137.5, 1), order(512, 45.0, 1.0, 80.0, 0.1, 137.5, 1)], ..broadleaf(0.3, 0.004, 6) };
    // Thin: every branch of a 2 m tree with a 4 mm trunk.
    let thin = TreeSpec { orders: every_branch(64), ..broadleaf(2.0, 0.004, 8) };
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
        orders: vec![Order { count: 23, angle: f(121.57), angle_top: f(9.26), length: f(0.3523), aim: f(117.89), pull: f(0.7607), divergence: f(187.47), whorl: 12 }],
        pipe: f(2.4007),
        lean: f(14.47),
        spread: f(11.22),
        leaves: None,
        seed: specula_core::hash::stream_seed(524, "tree"),
    }
}

/// Found by the search from seed 3 (random_524): twelve first-order branches of one whorl, 0.36
/// mm thick, leaving one point of a 2.7 mm trunk nearly level. Each ring's first point is its
/// direction's nearest to straight up, so the rings of two level branches from one point share
/// their top and bottom points, and the finalize's weld made their caps share a diagonal (4
/// open edges). Now each branch of a whorl starts its rings [`PHASE`] of a side round from the
/// one before it, the wood is meshed with the exact weld only, and every branch is kept.
#[test]
fn random_524_is_closed_with_every_branch() {
    let spec = random_524();
    let t = spec.build(u64::MAX).unwrap();
    assert_eq!(open_edges(&t.wood), 0, "{:?}", t.stats);
    assert_eq!(t.stats.branches, [1, 23, 0, 0], "{:?}", t.stats);
    accounted(&spec, &t);
    assert!(t.wood.owners.is_empty(), "each triangle's branch is not handed over");
    assert!(t.wood.bounds().min[1].abs() < 1e-6, "it stands on the ground: {:?}", t.wood.bounds());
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
