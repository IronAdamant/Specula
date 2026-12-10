use super::*;

/// A seeded stream (SplitMix64) of numbers in [0, 1).
struct Seq(u64);

impl Seq {
    fn unit(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) >> 11) as f64 / 9_007_199_254_740_992.0
    }

    /// A number in `[a, b)` that an `f32` holds exactly (so the sculpt has the same constant).
    fn range(&mut self, a: f64, b: f64) -> f64 {
        (a + (b - a) * self.unit()) as f32 as f64
    }

    fn point(&mut self, a: f64, b: f64) -> P3 {
        [self.range(a, b), self.range(a, b), self.range(a, b)]
    }

    /// A round cone of every kind: long and short, either end the larger, one ball holding
    /// the other, both ends at one point.
    fn cone(&mut self) -> Cone {
        let a = self.point(-0.3, 0.3);
        let kind = (self.unit() * 6.0) as u32;
        let b = match kind {
            0 => a,
            1 => std::array::from_fn(|i| (a[i] + self.range(-0.02, 0.02)) as f32 as f64),
            _ => self.point(-0.3, 0.3),
        };
        let (ra, rb) = (self.range(0.0, 0.15), self.range(0.005, 0.15));
        if kind == 2 {
            Cone::new(a, b, rb, ra)
        } else {
            Cone::new(a, b, ra, rb)
        }
    }

    /// A tree of the family: cones, joins of two (any width, zero included) and placements.
    fn tree(&mut self, depth: u32) -> Certum {
        let pick = if depth == 0 { 0 } else { (self.unit() * 4.0) as u32 };
        match pick {
            0 | 1 => Certum::Cone(Box::new(self.cone())),
            2 => {
                let k = if self.unit() < 0.15 { 0.0 } else { self.range(0.001, 0.2) };
                Certum::Join(Box::new(self.tree(depth - 1)), Box::new(self.tree(depth - 1)), k)
            }
            _ => {
                let turn = [self.range(-180.0, 180.0), self.range(-180.0, 180.0), self.range(-180.0, 180.0)];
                Certum::Placed(Placement::new(self.point(-0.2, 0.2), turn), Box::new(self.tree(depth - 1)))
            }
        }
    }
}

fn f32p(p: P3) -> crate::math3::V3 {
    p.map(|x| x as f32)
}

#[test]
fn the_same_field_as_the_sculpt() {
    let mut s = Seq(11);
    let mut worst = 0.0f64;
    for _ in 0..400 {
        let t = s.tree(3);
        let node = t.sdf();
        for _ in 0..40 {
            let p = s.point(-0.6, 0.6);
            let mine = t.at(p).value;
            let theirs = f64::from(crate::sdf::field_at(&node, f32p(p)));
            worst = worst.max((mine - theirs).abs());
            assert!((mine - theirs).abs() < 2e-5, "{t:?} at {p:?}: {mine} against the sculpt's {theirs}");
        }
    }
    // The two differ by the sculpt's f32 rounding only.
    assert!(worst > 0.0);
}

#[test]
fn the_limb_is_the_sculpts_limb() {
    for angle in [0.0, 60.0, 120.0, 150.0] {
        let limb = Limb::bent(angle);
        let (t, node) = (limb.certum(), limb.certum().sdf());
        let (lo, hi) = limb.bounds();
        let mut s = Seq(12);
        for _ in 0..2000 {
            let p: P3 = std::array::from_fn(|i| s.range(lo[i], hi[i]));
            let d = (t.at(p).value - f64::from(crate::sdf::field_at(&node, f32p(p)))).abs();
            assert!(d < 2e-6, "{angle}: {d}");
        }
    }
}

#[test]
fn the_gradient_is_the_fields_slope() {
    let mut s = Seq(13);
    let h = 1e-6;
    let mut checked = 0;
    for _ in 0..300 {
        let t = s.tree(3);
        for _ in 0..30 {
            let p = s.point(-0.5, 0.5);
            let r = t.at(p);
            if r.axis < 1e-3 {
                continue;
            }
            let mut same = true;
            let mut fd = [0.0; 3];
            for k in 0..3 {
                let (mut a, mut b) = (p, p);
                a[k] += h;
                b[k] -= h;
                let (ra, rb) = (t.at(a), t.at(b));
                same &= ra.case == r.case && rb.case == r.case && ra.axis >= 1e-3 && rb.axis >= 1e-3;
                fd[k] = (ra.value - rb.value) / (2.0 * h);
            }
            if !same {
                continue;
            }
            for k in 0..3 {
                assert!((fd[k] - r.grad[k]).abs() < 1e-5, "{t:?} at {p:?}: slope {fd:?} against {:?}", r.grad);
            }
            checked += 1;
        }
    }
    assert!(checked > 6000, "{checked}");
}

/// Samples a box on a grid with its corners and at random points.
fn samples(s: &mut Seq, x: Iv3, n: usize) -> Vec<P3> {
    let mut out = Vec::with_capacity(n + 8);
    for c in 0..8u32 {
        out.push(std::array::from_fn(|k| if (c >> k) & 1 == 0 { x.0[k].lo() } else { x.0[k].hi() }));
    }
    for _ in 0..n {
        out.push(std::array::from_fn(|k| (x.0[k].lo() + (x.0[k].hi() - x.0[k].lo()) * s.unit()).clamp(x.0[k].lo(), x.0[k].hi())));
    }
    out
}

/// The pointwise value is an `f64` evaluation; what the box encloses is the real value. They
/// differ by rounding, a few steps of the float: this is all the slack a check allows.
const EPS: f64 = 1e-12;

fn inside(i: Iv, v: f64) -> bool {
    i.lo() - EPS <= v && v <= i.hi() + EPS
}

/// For many trees, boxes of several sizes about points near and far: every sampled value and
/// gradient lies in the box's intervals. Returns how many samples failed.
fn soundness_failures(seed: u64, trees: usize) -> (usize, usize) {
    let mut s = Seq(seed);
    let (mut bad, mut seen) = (0, 0);
    for _ in 0..trees {
        let t = s.tree(3);
        for side in [1e-4, 1e-3, 1e-2, 0.05, 0.3] {
            for _ in 0..6 {
                let c = s.point(-0.4, 0.4);
                let x = Iv3::new(c.map(|v| v - side * 0.5), c.map(|v| v + side * 0.5)).unwrap();
                let o = t.over(x);
                for p in samples(&mut s, x, 48) {
                    let r = t.at(p);
                    seen += 1;
                    if !inside(o.value, r.value) || (0..3).any(|k| !inside(o.grad.0[k], r.grad[k])) {
                        bad += 1;
                    }
                }
            }
        }
    }
    (bad, seen)
}

#[test]
fn value_and_slope_hold_over_every_box() {
    let (bad, seen) = soundness_failures(14, 600);
    assert_eq!(bad, 0, "of {seen}");
    assert!(seen > 900_000);
}

#[test]
fn the_limbs_value_and_slope_hold_over_its_boxes() {
    // Boxes along the limb at every angle, the elbow included, at the descent's sizes.
    let mut s = Seq(15);
    for angle in [0.0, 60.0, 120.0, 150.0] {
        let limb = Limb::bent(angle);
        let t = limb.certum();
        let (lo, hi) = limb.bounds();
        for side in [0.0015, 0.006, 0.025, 0.1] {
            for _ in 0..300 {
                let c: P3 = std::array::from_fn(|i| s.range(lo[i], hi[i]));
                let x = Iv3::new(c.map(|v| v - side * 0.5), c.map(|v| v + side * 0.5)).unwrap();
                let (u, l) = (limb.links[0].over(x), limb.links[1].over(x));
                let o = join_over(u, l, limb.k);
                assert_eq!(o, t.over(x));
                for p in samples(&mut s, x, 24) {
                    let r = t.at(p);
                    assert!(inside(o.value, r.value), "{angle} {side} {p:?}");
                    assert!((0..3).all(|k| inside(o.grad.0[k], r.grad[k])), "{angle} {side} {p:?}: {:?} not in {:?}", r.grad, o.grad);
                    let (ru, rl) = (limb.links[0].at(p), limb.links[1].at(p));
                    assert!(inside(u.value, ru.value) && inside(l.value, rl.value));
                }
            }
        }
    }
}

#[test]
fn boxes_across_a_cones_regions_hold_every_case_they_meet() {
    // The hull of cases is exercised: boxes that meet two or three cases, and a box on the
    // axis (where the side's gradient is undefined).
    let c = Cone::new([0.0; 3], [0.0, 0.5, 0.0], 0.2, 0.05);
    let mut s = Seq(16);
    let mut many = 0;
    for _ in 0..3000 {
        let ctr = s.point(-0.4, 0.8);
        let side = s.range(0.001, 0.4);
        let x = Iv3::new(ctr.map(|v| v - side * 0.5), ctr.map(|v| v + side * 0.5)).unwrap();
        let cases = c.cases(x);
        assert!(!cases.is_empty());
        let mut met = std::collections::BTreeSet::new();
        for p in samples(&mut s, x, 64) {
            met.insert(c.at(p).case);
        }
        for m in &met {
            assert!(cases.iter().any(|k| *k as u32 == *m), "a case met at a sample is not among the box's");
        }
        if cases.len() > 1 {
            many += 1;
        }
    }
    assert!(many > 300, "{many}");
    // On the axis, inside: the side's gradient is undefined, its components [-1, 1] across it.
    let x = Iv3::new([-0.01, 0.2, -0.01], [0.01, 0.22, 0.01]).unwrap();
    let o = c.over(x);
    assert!(o.grad.0[0].lo() <= -0.9 && o.grad.0[0].hi() >= 0.9);
}

#[test]
fn the_classes_are_what_they_say() {
    let limb = Limb::bent(60.0);
    let cube = |c: P3, h: f64| Iv3::new(c.map(|v| v - h), c.map(|v| v + h)).unwrap();
    assert_eq!(classify(&limb, cube([0.0, 0.5, 0.5], 0.05), 0.5), Class::Empty);
    assert_eq!(classify(&limb, cube([0.15, 0.0, 0.0], 0.01), 0.5), Class::Solid);
    // A small box on the upper link's side, far from the elbow: one sheet.
    let side_pt = limb.links[0].at([0.12, 0.2, 0.0]);
    let on: P3 = [0.12, 0.2 - side_pt.value, 0.0];
    assert_eq!(classify(&limb, cube(on, 0.003), 0.5), Class::OneSheet);
    // A box holding the whole limb proves nothing.
    let (lo, hi) = limb.bounds();
    assert_eq!(classify(&limb, Iv3::new(lo, hi).unwrap(), 0.5), Class::Unproved);
}

/// The fixed-direction test's inequality is strict at the low end: a short capsule held whole
/// in the box has `G · n` across zero (the line along `n` through its middle crosses its
/// surface twice in the box), and it is not a graph (the second review's box: with `hi() > 0`
/// in place of `lo() > 0` it is called one).
#[test]
fn a_box_whose_slope_along_n_straddles_zero_is_not_a_graph() {
    let limb = Limb::new(vec![Cone::new([0.0; 3], [0.001, 0.0, 0.0], 0.01, 0.01)], 0.0).unwrap();
    let x = Iv3::new([-0.012; 3], [0.015; 3]).unwrap();
    let (n, _) = directions(&limb, x);
    let along = limb_over(&limb, x, Round::NONE).joined.grad.dot_point(n.unwrap());
    assert!(along.lo() < 0.0 && along.hi() > 0.0, "{along:?}");
    let class = classify_with(&limb, x, SheetTest::Fixed, false);
    assert!(!class.proved_graph(), "{class:?}");
    assert_eq!(class, Class::Unproved);
}

/// **The fixed-direction test's answer is a graph, not one sheet** (the second review's
/// example): two capsules side by side, each crossing the box, are a graph along `n` in two
/// pieces; the fixed test calls the box `Graph`, the pairwise test (one piece) proves nothing.
/// The line along y through the box crosses the exact surface four times.
#[test]
fn two_pieces_along_a_graph_are_a_graph_not_one_sheet() {
    let limb = Limb::new(vec![Cone::new([-0.05, -0.012, 0.0], [0.05, -0.012, 0.0], 0.01, 0.01), Cone::new([-0.05, 0.012, 0.0], [0.05, 0.012, 0.0], 0.01, 0.01)], 0.001).unwrap();
    let x = Iv3::new([0.0, -0.02, 0.0095], [0.01, 0.02, 0.0105]).unwrap();
    assert_eq!(classify_with(&limb, x, SheetTest::Fixed, true), Class::Graph);
    assert!(!classify(&limb, x, 0.5).proved_sheet());
    let f = limb.certum();
    let mut crossings = 0;
    let mut last = f.at([0.005, -0.02, 0.0098]).value;
    for i in 1..=4000 {
        let v = f.at([0.005, -0.02 + 0.04 * f64::from(i) / 4000.0, 0.0098]).value;
        if (v < 0.0) != (last < 0.0) {
            crossings += 1;
        }
        last = v;
    }
    assert_eq!(crossings, 4);
}

/// The directions the fixed-direction and web tests take for a box (as [`judge`] takes them).
fn directions(limb: &Limb, x: Iv3) -> (Option<P3>, Option<P3>) {
    let o = limb_over(limb, x, Round::F32);
    let c = limb_over(limb, Iv3::point(x.0.map(Iv::mid)), Round::F32);
    let mut sum = [0.0; 3];
    for i in (0..o.n).filter(|i| o.live & (1 << i) != 0) {
        if let Some(g) = unit_mid(c.links[i].grad) {
            sum = [sum[0] + g[0], sum[1] + g[1], sum[2] + g[2]];
        }
    }
    (unit_mid(c.joined.grad), unit_mid(Iv3::point(sum)))
}

/// Every leaf a descent proved, held by sampling (a check of the proofs by points, not a
/// proof): an `Empty` or `Solid` leaf has no exact value and no sculpt's value of the other
/// sign; a `OneSheet` leaf of the pairwise test has its sampled gradients within 60° of one
/// another; a `OneSheet` leaf of the fixed-direction test, and a `Web` leaf, has the field
/// rising along its direction between sampled pairs of points. Returns the leaves checked by
/// class index.
fn check_leaves(limb: &Limb, d: &Descent, seed: u64) -> [u32; CLASSES] {
    let f = limb.certum();
    let node = f.sdf();
    let mut s = Seq(seed);
    let mut checked = [0u32; CLASSES];
    let mut stack = vec![(d.root_lo, d.root_side, 0u32)];
    while let Some((lo, side, depth)) = stack.pop() {
        let x = Iv3::new(lo, lo.map(|v| v + side)).unwrap();
        let class = classify_with(limb, x, d.test, d.web);
        let split = match class {
            Class::OneSheet | Class::Graph | Class::Web => depth < d.target_depth,
            Class::Empty | Class::Solid => false,
            _ => depth < d.floor_depth,
        };
        if split {
            let h = side * 0.5;
            for c in 0..8u32 {
                stack.push(([lo[0] + f64::from(c & 1) * h, lo[1] + f64::from((c >> 1) & 1) * h, lo[2] + f64::from((c >> 2) & 1) * h], h, depth + 1));
            }
            continue;
        }
        let pts = samples(&mut s, x, 30);
        let sculpt = |p: &P3| crate::sdf::field_at(&node, f32p(*p));
        let rising = |n: P3| {
            for p in &pts {
                // A second point along n, still in the box.
                let step = side * (0.05 + 0.9 * s_unit(p));
                let q: P3 = std::array::from_fn(|k| p[k] + step * n[k]);
                if x.contains(q) {
                    assert!(f.at(q).value > f.at(*p).value - 1e-12, "{class:?} at {p:?} along {n:?}");
                }
            }
        };
        match class {
            Class::Empty => assert!(pts.iter().all(|p| f.at(*p).value > 0.0 && sculpt(p) > 0.0)),
            Class::Solid => assert!(pts.iter().all(|p| f.at(*p).value < 0.0 && sculpt(p) < 0.0)),
            Class::OneSheet => {
                let SheetTest::Pairwise(c) = d.test else { panic!("OneSheet from the fixed test at {x:?}") };
                let g: Vec<P3> = pts.iter().map(|p| f.at(*p).grad).collect();
                for a in &g {
                    for b in &g {
                        let n = (dot(*a, *a) * dot(*b, *b)).sqrt();
                        assert!(dot(*a, *b) > c * n, "{a:?} {b:?}");
                    }
                }
            }
            Class::Graph => rising(directions(limb, x).0.unwrap()),
            Class::Web => rising(directions(limb, x).1.unwrap()),
            _ => {}
        }
        checked[class.index()] += 1;
    }
    checked
}

/// A number in [0, 1) from a point (a second stream would do; this keeps `rising` a `Fn`).
fn s_unit(p: &P3) -> f64 {
    let mut z = p[0].to_bits() ^ p[1].to_bits().rotate_left(21) ^ p[2].to_bits().rotate_left(42);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    ((z ^ (z >> 31)) >> 11) as f64 / 9_007_199_254_740_992.0
}

#[test]
fn a_descents_proofs_hold_at_sampled_points() {
    let limb = Limb::bent(120.0);
    let d = Descent::matching(limb.bounds(), 16).unwrap();
    let checked = check_leaves(&limb, &d, 17);
    assert!(checked[..3].iter().all(|c| *c > 20), "{checked:?}");
    // The fixed-direction test, and the web test, on the folded limb.
    let folded = Limb::bent(150.0);
    let d = Descent { test: SheetTest::Fixed, web: true, ..Descent::matching(folded.bounds(), 24).unwrap() };
    let checked = check_leaves(&folded, &d, 18);
    assert!([0, 1, 7].iter().all(|i| checked[*i] > 20), "{checked:?}");
    assert_eq!(checked[2], 0, "the fixed test never answers OneSheet: {checked:?}");
}

/// **The counts are the build's, not the machine's**: the descent of the limb bent 60° at the
/// mesher's resolution 64, as the release build of a probe outside the tree counted it
/// (2026-12-05). This test runs in the debug build: equal counts are the same descent.
#[test]
fn the_counts_are_the_same_in_every_build() {
    let limb = Limb::bent(60.0);
    let t = descend(&limb, &Descent::matching(limb.bounds(), 64).unwrap()).unwrap();
    assert!(t.complete);
    assert_eq!(t.evaluations, 24_201);
    assert_eq!(t.by_depth[6], [2110, 1408, 2232, 266, 1040, 0, 0, 0]);
    assert_eq!(t.by_depth[8], [828, 1212, 2152, 0, 0, 0, 0, 0]);
    // One evaluation a cell: the root and eight for every cell split.
    let leaves: u64 = t.leaves_by_depth.iter().map(|r| r.iter().sum::<u64>()).sum();
    assert_eq!(t.evaluations, 1 + 8 * (t.evaluations - leaves));
}

/// The descent stops at its cap, having run exactly that many evaluations.
#[test]
fn the_descent_stops_at_its_cap() {
    let limb = Limb::bent(150.0);
    let d = Descent { max_evaluations: 1000, ..Descent::matching(limb.bounds(), 64).unwrap() };
    let t = descend(&limb, &d).unwrap();
    assert!(!t.complete);
    assert_eq!(t.evaluations, 1000);
}

/// The straight limb is proved to the floor: every cell where the surface may be is one sheet
/// by depth two below the mesher's cell, at either resolution.
#[test]
fn a_straight_limb_is_proved_to_the_floor() {
    let limb = Limb::bent(0.0);
    for res in [64, 96] {
        let t = descend(&limb, &Descent::matching(limb.bounds(), res).unwrap()).unwrap();
        assert!(t.complete);
        assert_eq!(t.floor_count, [0, 0, 0], "{res}");
    }
}

/// Folded to 150° at resolution 64, cells are left unproved at the floor, and they lie where
/// the two links' surfaces come within the join's reach of each other: the inner crease.
fn crease_check(limb: &Limb, t: &Tally) {
    for c in &t.floor {
        let (u, l) = (limb.links[0].at(c.centre).value, limb.links[1].at(c.centre).value);
        assert!(u > -0.002 && l > -0.002, "a floor cell inside a link: {c:?}");
        assert!(u < limb.k && l < limb.k, "a floor cell away from the crease: {c:?} ({u}, {l})");
    }
}

#[test]
fn the_folded_limbs_unproved_cells_lie_in_the_crease() {
    let limb = Limb::bent(150.0);
    let t = descend(&limb, &Descent::matching(limb.bounds(), 64).unwrap()).unwrap();
    assert!(t.complete);
    assert_eq!(t.floor_count, [0, 604, 0]);
    assert_eq!(t.floor.len(), 604);
    crease_check(&limb, &t);
}

/// **The table of the slice's report** (item 4): every angle at both resolutions, the descent
/// and today's mesher on the same tree and box. It writes nothing (prints are not allowed);
/// the numbers in the report come from a probe outside the tree that calls these same
/// functions and times them. Run with `--ignored`.
#[test]
#[ignore = "the whole table: about a second in release, longer in debug"]
fn the_table() {
    for angle in [0.0, 60.0, 120.0, 150.0] {
        let limb = Limb::bent(angle);
        for res in [64u32, 96] {
            let t = descend(&limb, &Descent::matching(limb.bounds(), res).unwrap()).unwrap();
            assert!(t.complete);
            crease_check(&limb, &t);
            let tree = limb.certum().sdf();
            let b = limb.bounds();
            let opt = crate::sdf::MeshOptions { resolution: res, bounds: Some((f32p(b.0), f32p(b.1))), seed: 1, max_triangles: 20_000_000, max_work: u64::MAX / 4, color: [1.0; 4] };
            let (shape, stats) = crate::sdf::mesh(&tree, &opt).unwrap();
            let idx: Vec<u32> = shape.tris.iter().flat_map(|t| t.iter().copied()).collect();
            let turned = crate::sdf::turned_faces(&tree, 1, &shape.positions, &idx);
            assert!(stats.triangles > 0);
            assert_eq!(turned.count, 0, "{angle} {res}");
        }
    }
}

/// A box of f32 corners about `c`, `h` each way (rounded outward to f32, so every f32 point
/// sampled between the corners is in it).
fn f32_box(c: P3, h: f64) -> Iv3 {
    let lo = c.map(|v| {
        let f = (v - h) as f32;
        f64::from(if f64::from(f) > v - h { f.next_down() } else { f })
    });
    let hi = c.map(|v| {
        let f = (v + h) as f32;
        f64::from(if f64::from(f) < v + h { f.next_up() } else { f })
    });
    Iv3::new(lo, hi).unwrap()
}

/// f32 points of a box: its corners and random points rounded to f32 (still inside: the
/// corners are f32).
fn f32_samples(s: &mut Seq, x: Iv3, n: usize) -> Vec<P3> {
    samples(s, x, n).into_iter().map(|p| p.map(f32x)).collect()
}

/// **The sculpt's value is held**: over boxes of random trees (cones, joins of any width,
/// placements) and of the limbs, every f32 point's sculpt value lies in the box's `sculpt`
/// interval.
#[test]
fn the_sculpts_value_is_held_over_every_box() {
    let mut s = Seq(21);
    let mut seen = 0;
    let mut wider = 0.0f64;
    for i in 0..500 {
        let t = if i % 5 == 0 { Limb::bent(s.range(0.0, 160.0)).certum() } else { s.tree(3) };
        let node = t.sdf();
        for side in [1e-6, 1e-4, 1e-3, 1e-2, 0.05] {
            for _ in 0..4 {
                let x = f32_box(s.point(-0.4, 0.6), side * 0.5);
                let o = t.over(x);
                wider = wider.max(o.value.lo() - o.sculpt.lo()).max(o.sculpt.hi() - o.value.hi());
                for p in f32_samples(&mut s, x, 24) {
                    let v = f64::from(crate::sdf::field_at(&node, f32p(p)));
                    assert!(o.sculpt.contains(v), "{t:?} at {p:?}: the sculpt's {v} not in {:?} (exact {:?})", o.sculpt, o.value);
                    seen += 1;
                }
            }
        }
    }
    assert!(seen > 300_000, "{seen}");
    // The sculpt's interval is wider than the exact one somewhere (it carries the rounding).
    assert!(wider > 0.0);
}

/// Points near the limbs' surfaces, as f32, each pulled onto the surface and nudged off it by
/// up to 0.2 µm: how many are classed `Empty` or `Solid` (as a point box) with the sculpt's own
/// value of the other sign, how many are `Skin`, and how many were judged.
fn sweep(r: Round, per_angle: usize) -> (usize, usize, usize) {
    let mut s = Seq(22);
    let (mut wrong, mut skin, mut seen) = (0, 0, 0);
    for angle in [0.0, 60.0, 120.0, 150.0] {
        let limb = Limb::bent(angle);
        let (f, node) = (limb.certum(), limb.certum().sdf());
        let (lo, hi) = limb.bounds();
        for _ in 0..per_angle {
            let mut p: P3 = std::array::from_fn(|i| lo[i] + (hi[i] - lo[i]) * s.unit());
            for _ in 0..8 {
                let q = f.at(p);
                p = std::array::from_fn(|i| p[i] - q.value * q.grad[i]);
            }
            let p: P3 = std::array::from_fn(|i| f32x(p[i] + (s.unit() - 0.5) * 4e-7));
            let v = crate::sdf::field_at(&node, f32p(p));
            let class = judge(&limb, Iv3::point(p), SheetTest::Pairwise(0.5), false, r, &mut || true).unwrap();
            seen += 1;
            match class {
                Class::Empty if v <= 0.0 => wrong += 1,
                Class::Solid if v >= 0.0 => wrong += 1,
                Class::Skin => skin += 1,
                _ => {}
            }
        }
    }
    (wrong, skin, seen)
}

/// **No point is classed `Empty` or `Solid` where the sculpt's own field has the other sign**,
/// and the check can fail: with no rounding carried (the sculpt's interval taken as the exact
/// one, an ε of 0) the same sweep finds such points.
#[test]
fn empty_and_solid_hold_for_the_sculpts_field() {
    let (wrong, skin, seen) = sweep(Round::F32, 3000);
    assert_eq!(wrong, 0, "of {seen}");
    assert!(skin > 0, "no point near the surface is in the skin: {seen}");
    let (wrong, _, _) = sweep(Round::NONE, 3000);
    assert!(wrong > 0, "the sweep cannot tell an ε of 0");
}

/// The first review's point at 120°: the exact field is above zero there and the sculpt's below;
/// it is not called `Empty`.
#[test]
fn the_reviews_point_is_not_called_empty() {
    let limb = Limb::bent(120.0);
    let p = [0.140_052_229_166_030_88, 0.217_033_937_573_432_92, -0.002_394_672_483_205_795_3];
    let v = f64::from(crate::sdf::field_at(&limb.certum().sdf(), f32p(p)));
    let o = limb.certum().over(Iv3::point(p));
    assert!(o.sculpt.contains(v), "{v} not in {:?}", o.sculpt);
    let class = classify(&limb, Iv3::point(p), 0.5);
    assert!(!(class == Class::Empty && v <= 0.0) && !(class == Class::Solid && v >= 0.0), "{class:?} with the sculpt's {v} (exact {:?})", o.value);
    // The two fields disagree there: with no rounding carried it would be called empty.
    assert!(o.value.lo() > 0.0 && v < 0.0, "{:?} {v}", o.value);
    assert_eq!(judge(&limb, Iv3::point(p), SheetTest::Pairwise(0.5), false, Round::NONE, &mut || true), Some(Class::Empty));
    assert_eq!(class, Class::Skin);
}

/// With `k = 0` the links' difference may change sign in a box: that is a crease of both, not
/// one link's sheet (the first review's box at 150°).
#[test]
fn a_crease_at_k_zero_is_a_blend() {
    let bent = Limb::bent(150.0);
    let limb = Limb::new(bent.links, 0.0).unwrap();
    let x = Iv3::new([0.15665, 0.03945, -0.01010], [0.16179, 0.04459, -0.00496]).unwrap();
    // The two links' values do take both orders in the box.
    let mut s = Seq(23);
    let (mut below, mut above) = (false, false);
    for p in samples(&mut s, x, 400) {
        let d = limb.links[1].at(p).value - limb.links[0].at(p).value;
        below |= d < 0.0;
        above |= d > 0.0;
    }
    assert!(below && above);
    let class = classify(&limb, x, 0.5);
    assert!(!matches!(class, Class::TwoParts { blend: false, .. }), "{class:?}");
}

/// A box reaching just past a cone's end-B edge takes the end's gradient too (the first
/// review's box for its F8: an open edge there drops it).
#[test]
fn the_end_b_edge_is_closed() {
    let c = Cone::new([0.0; 3], [0.3, 0.0, 0.0], 0.04, 0.04);
    let x = Iv3::new([0.299, 0.04 - 1e-6, -1e-6], [0.30002, 0.04 + 1e-6, 1e-6]).unwrap();
    assert_eq!(c.cases(x), vec![Case::EndB, Case::Side]);
    let corner = [0.30002, 0.04 + 1e-6, 1e-6];
    let at = c.at(corner);
    assert_eq!(at.case, Case::EndB as u32);
    let o = c.over(x);
    assert!((0..3).all(|k| o.grad.0[k].contains(at.grad[k])), "{:?} not in {:?}", at.grad, o.grad);
    assert!(o.grad.0[0].hi() > 4e-4);
}

/// The descent's sizes are refused past their limits, never overflowed.
#[test]
fn a_descent_past_its_limits_is_refused() {
    let limb = Limb::bent(60.0);
    let b = limb.bounds();
    assert_eq!(Descent::matching(b, 3_000_000_000).unwrap_err().code, "resolution");
    assert_eq!(Descent::matching(b, 0).unwrap_err().code, "resolution");
    assert!(Descent::matching(b, MOST_RESOLUTION).is_ok());
    let d = Descent::matching(b, 64).unwrap();
    assert_eq!(descend(&limb, &Descent { floor_depth: MOST_DEPTH + 1, ..d }).unwrap_err().code, "floor_depth");
    assert_eq!(descend(&limb, &Descent { floor_depth: u32::MAX, ..d }).unwrap_err().code, "floor_depth");
    assert_eq!(descend(&limb, &Descent { target_depth: d.floor_depth + 1, ..d }).unwrap_err().code, "target_depth");
    assert_eq!(Limb::new(vec![], 0.01).unwrap_err().code, "links");
    assert_eq!(Limb::new(vec![limb.links[0].clone(); MOST_LINKS + 1], 0.01).unwrap_err().code, "links");
}

/// The three shapes of [`the_mesher_turns_faces_where_the_proof_does_not_hold`]: each limb, the
/// mesher's resolution, its turned-face count, and the box holding every turned face.
pub(crate) fn pinned() -> [(Limb, u32, usize, P3, P3); 3] {
    [
        (Limb::new(vec![Cone::new([0.0; 3], [0.4, 0.0, 0.0], 0.03, 0.03), Cone::new([0.0, 0.063_593_75, 0.013], [0.4, 0.063_593_75, 0.013], 0.03, 0.027)], 0.007_187_5).unwrap(), 64, 55, [-0.002, 0.029, 0.006], [0.109, 0.032, 0.009]),
        (Limb::new(vec![Cone::new([0.0, -0.25, 0.0], [0.0, 0.25, 0.0], 0.08, 0.08), Cone::new([0.096_312_5, -0.259_807_62, -0.15], [0.096_312_5, 0.259_807_62, 0.15], 0.006, 0.006)], 0.004).unwrap(), 64, 191, [0.096, -0.263, -0.152], [0.101, 0.254, 0.148]),
        (Limb::new(vec![Cone::new([0.0; 3], [0.0, 0.4, 0.0], 0.035, 0.025), Cone::new([0.0; 3], [0.079_006_44, 0.371_696_08, 0.0], 0.03, 0.02), Cone::new([0.0; 3], [-0.071_693_69, 0.337_292_28, 0.103_448_28], 0.03, 0.02)], 0.005).unwrap(), 96, 21, [-0.015, 0.163, -0.011], [0.031, 0.262, 0.028]),
    ]
}

/// Every face `against_field` calls turned, not only the 64 it lists: the triangles judged in
/// chunks of 64, each with a degenerate triangle on the whole mesh's corners so that its step
/// is the whole mesh's (a degenerate triangle is not judged).
pub(crate) fn every_turned_face(turned: &dyn Fn(&[crate::math3::V3], &[u32]) -> crate::inversa::Turned, positions: &[crate::math3::V3], tris: &[[u32; 3]]) -> Vec<crate::inversa::TurnedFace> {
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for t in tris {
        for &i in t {
            let p = positions[i as usize];
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
    }
    let mut pos = positions.to_vec();
    let (ilo, ihi) = (pos.len() as u32, pos.len() as u32 + 1);
    pos.push(lo);
    pos.push(hi);
    let mut out = Vec::new();
    for (c, chunk) in tris.chunks(64).enumerate() {
        let mut ix: Vec<u32> = chunk.iter().flat_map(|t| t.iter().copied()).collect();
        ix.extend([ilo, ilo, ihi]);
        let part = turned(&pos, &ix);
        assert_eq!(part.faces.len(), part.count);
        // Each face's index in the whole mesh.
        out.extend(part.faces.into_iter().map(|f| crate::inversa::TurnedFace { triangle: f.triangle + 64 * c as u32, ..f }));
    }
    out
}

/// **Three shapes where today's mesher turns faces** (found by a seeded search of 784 shapes of
/// this family, outside the tree): two links nearly touching, a thin link by a thick one, a fork
/// of three. Pinned: the mesher's turned-face count, where **every** turned face is (judged in
/// chunks, so none is past the 64 a call lists), and that the mesher's cell holding each face's
/// centroid is not proved one sheet by the pairwise test.
#[test]
fn the_mesher_turns_faces_where_the_proof_does_not_hold() {
    for (limb, res, count, lo, hi) in pinned() {
        let tree = limb.certum().sdf();
        let b = limb.bounds();
        let (blo, bhi) = (f32p(b.0), f32p(b.1));
        let opt = crate::sdf::MeshOptions { resolution: res, bounds: Some((blo, bhi)), seed: 1, max_triangles: 20_000_000, max_work: u64::MAX / 4, color: [1.0; 4] };
        let (shape, stats) = crate::sdf::mesh(&tree, &opt).unwrap();
        let idx: Vec<u32> = shape.tris.iter().flat_map(|t| t.iter().copied()).collect();
        let turned = crate::sdf::turned_faces(&tree, 1, &shape.positions, &idx);
        assert_eq!(turned.count, count, "{limb:?}");
        let every = every_turned_face(&|p, i| crate::sdf::turned_faces(&tree, 1, p, i), &shape.positions, &shape.tris);
        assert_eq!(every.len(), count, "the chunks' turned faces against the whole's");
        let cell = stats.cell;
        let origin = [0, 1, 2].map(|k| blo[k] - 1.5 * cell);
        for f in &every {
            assert!((0..3).all(|k| (lo[k]..=hi[k]).contains(&f.centroid[k])), "{:?}", f.centroid);
            let i = [0, 1, 2].map(|k| crate::dmath::floor((f.centroid[k] as f32 - origin[k]) / cell));
            let c = [0, 1, 2].map(|k| f64::from(origin[k] + i[k] * cell));
            let x = Iv3::new(c, c.map(|v| v + f64::from(cell))).unwrap();
            assert!(!classify(&limb, x, 0.5).proved_sheet(), "{:?}", f.centroid);
        }
    }
}

/// **Every degenerate cone the docs allow is enclosed tightly** (review 3, defect 1: a ball
/// `Cone::new(m, m, r, r)` took its zero-length side in, and its value over a box 0.01 m wide
/// was 4.6 m wide). For each, over seeded boxes about it, the value interval holds the field
/// sampled on a 5×5×5 grid of the box and is at most four times as wide as the samples' spread
/// (plus 1e-12 m).
#[test]
fn degenerate_cones_are_enclosed_tightly() {
    let m = [0.1, -0.2, 0.05];
    let cones = [
        ("ball", Cone::new(m, m, 0.125, 0.125)),
        ("ball by radii", Cone::new(m, m, 0.1, 0.05)),
        ("near ball", Cone::new(m, [m[0] + 1e-7, m[1], m[2]], 0.125, 0.125)),
        ("ball inside", Cone::new(m, [m[0] + 0.01, m[1], m[2]], 0.2, 0.05)),
        ("touching inside", Cone::new([0.0; 3], [0.1, 0.0, 0.0], 0.2, 0.1)),
        ("segment", Cone::new(m, [0.4, 0.1, 0.05], 0.0, 0.0)),
        ("point", Cone::new(m, m, 0.0, 0.0)),
    ];
    let mut seq = Seq(5);
    for (name, c) in &cones {
        let mut worst = 0.0f64;
        for _ in 0..40 {
            let at: P3 = std::array::from_fn(|k| m[k] + 0.6 * seq.unit() - 0.3);
            let h = if seq.unit() < 0.5 { 0.005 } else { 0.02 };
            let x = Iv3::new(at, at.map(|v| v + h)).unwrap();
            let o = c.over(x);
            let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
            for i in 0..125 {
                let p: P3 = std::array::from_fn(|k| at[k] + h * f64::from((i / [1, 5, 25][k]) % 5) / 4.0);
                let v = c.at(p).value;
                assert!(o.value.lo() <= v + 1e-12 && o.value.hi() >= v - 1e-12, "{name}: {v} outside {:?} at {p:?}", o.value);
                lo = lo.min(v);
                hi = hi.max(v);
            }
            let ratio = (o.value.width() - 1e-12) / (hi - lo).max(1e-15);
            worst = worst.max(ratio);
            assert!(o.value.width() <= 4.0 * (hi - lo) + 1e-12, "{name}: width {} against a spread of {} over {x:?}", o.value.width(), hi - lo);
        }
        assert!(worst > 0.0, "{name}");
    }
    // The ball's field is the ball's alone, and its formula is the ball's at every point.
    let ball = &cones[0].1;
    assert!(ball.ball_exact() && cones[1].1.ball_exact() && cones[3].1.ball_exact() && cones[6].1.ball_exact());
    assert!(!cones[2].1.ball_exact() && !cones[5].1.ball_exact());
    let x = Iv3::new([0.40, 0.0, 0.0], [0.41, 0.01, 0.01]).unwrap();
    let o = Cone::new([0.0; 3], [0.0; 3], 0.125, 0.125).over(x);
    assert!(o.value.width() < 0.02 && o.value.lo() > 0.27, "{:?}", o.value);
}

/// `a2`'s sign is decided exactly where its rounded value is wrong or zero.
#[test]
fn a2_is_signed_exactly() {
    assert_eq!(a2_sign([0.0; 3], [0.0; 3], 0.5, 0.5), 0);
    assert_eq!(a2_sign([0.0; 3], [1e-30, 0.0, 0.0], 0.5, 0.5), 1);
    assert_eq!(a2_sign([0.0; 3], [0.0; 3], 0.5, 0.25), -1);
    // |b − a| = 3 × 2^-40 and |ra − rb| = 3 × 2^-40 + 2^-53 (the last bit of 0.5): the
    // difference of squares is 6 × 2^-93 + 2^-106 below zero.
    let e = 1.0 / 1_099_511_627_776.0;
    assert_eq!(a2_sign([1.0, 0.0, 0.0], [1.0 + 3.0 * e, 0.0, 0.0], 0.5 + 3.0 * e + f64::EPSILON / 2.0, 0.5), -1);
    assert_eq!(a2_sign([1.0, 0.0, 0.0], [1.0 + 3.0 * e, 0.0, 0.0], 0.5 + 3.0 * e, 0.5), 0);
}
