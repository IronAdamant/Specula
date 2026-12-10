//! The nearest point on a mesh (NERVUS.md 8a.1): its tests as the text names them, a test that
//! tries to break each bound against distances computed exactly (in integers, then double-double),
//! and the grid held against reading every face on meshes the engine makes.

use super::*;
use crate::homo::{self, Homo};
use crate::sdf::{self, Combine, Kind, MeshOptions, Modifiers, Prim, SdfNode};
use specula_core::numerus::Dd;
use specula_core::rng::Rng;
use specula_corpus::{Body, Sex};
use std::collections::BTreeMap;

// ---- helpers -------------------------------------------------------------------------------

fn dd(x: f64) -> Dd {
    Dd::new(x)
}

fn dd3(a: D3) -> [Dd; 3] {
    a.map(dd)
}

fn dsub(a: [Dd; 3], b: [Dd; 3]) -> [Dd; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn ddot(a: [Dd; 3], b: [Dd; 3]) -> Dd {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn dcross(a: [Dd; 3], b: [Dd; 3]) -> [Dd; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// The distance from `y` to the segment `[a, b]`, in double-double.
fn dd_segment(y: D3, a: D3, b: D3) -> Dd {
    let (y, a, b) = (dd3(y), dd3(a), dd3(b));
    let (e, f) = (dsub(b, a), dsub(y, a));
    let ee = ddot(e, e);
    let fe = ddot(f, e);
    let t = if ee.hi <= 0.0 || fe.hi <= 0.0 {
        dd(0.0)
    } else if (fe - ee).hi >= 0.0 {
        dd(1.0)
    } else {
        fe / ee
    };
    let w = [f[0] - t * e[0], f[1] - t * e[1], f[2] - t * e[2]];
    ddot(w, w).sqrt()
}

/// The distance from `y` to the plane of `v`, in double-double.
fn dd_plane(y: D3, v: [D3; 3]) -> Dd {
    let v = v.map(dd3);
    let n = dcross(dsub(v[1], v[0]), dsub(v[2], v[0]));
    let h = ddot(n, dsub(dd3(y), v[0]));
    h.abs() / ddot(n, n).sqrt()
}

/// `x` lies in `[lo, hi]`, allowing `x` its own relative error `2⁻⁹⁰`.
fn holds(lo: f64, hi: f64, x: Dd) -> bool {
    let slack = x.hi.abs() * two_to(-90);
    (x - dd(lo)).hi >= -slack && (dd(hi) - x).hi >= -slack
}

fn tris(idx: &[u32]) -> Vec<[u32; 3]> {
    idx.as_chunks::<3>().0.to_vec()
}

/// A lat-long ball of radius `r` about `c`, `lat` rings of `lon` points and two poles, wound
/// outward (or inward when `inward`).
fn ball(r: f64, c: D3, lat: usize, lon: usize, inward: bool) -> (Vec<V3>, Vec<u32>) {
    let mut pos: Vec<V3> = vec![[c[0] as f32, c[1] as f32, (c[2] + r) as f32]];
    for i in 1..lat {
        let (st, ct) = dmath::sin_cos_f64(std::f64::consts::PI * i as f64 / lat as f64);
        for j in 0..lon {
            let (sp, cp) = dmath::sin_cos_f64(2.0 * std::f64::consts::PI * j as f64 / lon as f64);
            pos.push([(c[0] + r * st * cp) as f32, (c[1] + r * st * sp) as f32, (c[2] + r * ct) as f32]);
        }
    }
    pos.push([c[0] as f32, c[1] as f32, (c[2] - r) as f32]);
    let south = (pos.len() - 1) as u32;
    let ring = |i: usize, j: usize| (1 + (i - 1) * lon + j % lon) as u32;
    let mut idx = Vec::new();
    for j in 0..lon {
        idx.extend([0, ring(1, j), ring(1, j + 1)]);
    }
    for i in 1..lat - 1 {
        for j in 0..lon {
            let (u0, l0, l1, u1) = (ring(i, j), ring(i + 1, j), ring(i + 1, j + 1), ring(i, j + 1));
            idx.extend([u0, l0, l1, u0, l1, u1]);
        }
    }
    for j in 0..lon {
        idx.extend([ring(lat - 1, j), south, ring(lat - 1, j + 1)]);
    }
    if inward {
        for t in idx.as_chunks_mut::<3>().0 {
            t.swap(1, 2);
        }
    }
    (pos, idx)
}

fn corners_of(pos: &[V3], t: [u32; 3]) -> [D3; 3] {
    t.map(|v| d3(pos[v as usize]))
}

// ---- one face ----------------------------------------------------------------------------

/// The seven regions of one face, each against its closed form: the region named and the
/// distance inside its interval.
#[test]
fn the_seven_regions_of_a_face_hold_their_closed_forms() {
    let v = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
    let cases: [(D3, Region, f64); 7] = [
        ([-1.0, -1.0, 1.0], Region::Corner(0), 3.0f64.sqrt()),
        ([2.0, -1.0, 0.0], Region::Corner(1), 2.0f64.sqrt()),
        ([-1.0, 2.0, 0.5], Region::Corner(2), 1.5),
        ([0.5, -1.0, 1.0], Region::Edge(0), 2.0f64.sqrt()),
        ([1.0, 1.0, 1.0], Region::Edge(1), 1.5f64.sqrt()),
        ([-1.0, 0.5, -2.0], Region::Edge(2), 5.0f64.sqrt()),
        ([0.25, 0.25, 2.0], Region::Face, 2.0),
    ];
    for (y, region, want) in cases {
        let r = read_face(v, y);
        assert_eq!(r.region, region, "at {y:?}");
        assert!(r.lo <= want && want <= r.hi && r.lo <= r.distance && r.distance <= r.hi, "at {y:?}: {r:?} against {want}");
        assert!((r.distance - want).abs() < 1e-15, "at {y:?}: {} against {want}", r.distance);
    }
}

/// Faces of no area (three collinear corners, two corners the same, all three the same): each is
/// read by its edges, nothing reads NaN, and each interval holds the closed-form distance.
#[test]
fn faces_of_no_area_are_read_by_their_edges_and_hold_the_distance() {
    let faces: [([D3; 3], D3, D3); 4] = [
        ([[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0]], [0.0, 0.0, 0.0], [2.0, 0.0, 0.0]),
        ([[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [1.0, 0.0, 0.0]], [0.0, 0.0, 0.0], [2.0, 0.0, 0.0]),
        ([[0.0, 0.0, 0.0], [1.0, 1.0, 0.0], [1.0, 1.0, 0.0]], [0.0, 0.0, 0.0], [1.0, 1.0, 0.0]),
        ([[0.5, 0.5, 0.5]; 3], [0.5, 0.5, 0.5], [0.5, 0.5, 0.5]),
    ];
    let mut g = Rng::new(7, 1);
    let mut read = 0;
    for (v, a, b) in faces {
        for _ in 0..200 {
            let y = [0, 1, 2].map(|_| f64::from(g.range_f32(-1.5, 2.5)));
            let r = read_face(v, y);
            assert!(r.kappa.is_infinite(), "{v:?}: κ {}", r.kappa);
            assert!(r.distance.is_finite() && r.lo.is_finite() && r.hi.is_finite(), "{v:?} at {y:?}: {r:?}");
            assert_ne!(r.region, Region::Face);
            let want = dd_segment(y, a, b);
            assert!(holds(r.lo, r.hi, want), "{v:?} at {y:?}: [{}, {}] misses {}", r.lo, r.hi, want.hi);
            read += 1;
        }
    }
    assert_eq!(read, 800);
}

/// **A distance whose square underflows** (rev-prox/1, finding 5): a face of one point at the
/// origin, and a face with a corner there, read from a point 1e-200 m (and nearer, to `f64`'s least
/// normal) off that corner. `w·w` underflows, so `d̂` may read 0; the interval still holds the
/// distance, through `e_e`'s floor of `2⁻⁵⁰⁰` m (Lemma E counts relative roundings only).
#[test]
fn a_distance_whose_square_underflows_is_still_held() {
    let point = [[0.0; 3]; 3];
    let face = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
    for d in [1e-200, 1e-170, 1e-300, f64::MIN_POSITIVE] {
        let r = read_face(point, [d, 0.0, 0.0]);
        assert!(r.lo <= d && d <= r.hi, "a face of one point, {d:e} off: [{:e}, {:e}] (d̂ {:e})", r.lo, r.hi, r.distance);
        // Off the corner, outside the face, in its plane: the distance is d√2, held as [d, 2d].
        let r = read_face(face, [-d, -d, 0.0]);
        assert!(r.lo <= d && 2.0 * d <= r.hi, "a face's corner, {d:e} off on both axes: [{:e}, {:e}] (d̂ {:e})", r.lo, r.hi, r.distance);
    }
}

/// **The band the test above misses** (rev-prox/2, finding 2; its probe `zz_floor_band`, brought
/// in): `w·w` subnormal but not 0 (`|w|` between `2⁻⁵³⁷` and `2⁻⁵¹¹`), where the root of the rounded
/// square is off by up to about `2⁻⁵⁴¹`. The derivation needs the floor at least `2⁻⁵¹⁰`; a floor of
/// `2⁻⁵⁶⁰` passed the test above and misses here (at `d = 2⁻⁵³⁶` it read `[4.44552e-162,
/// 4.44552e-162]`).
#[test]
fn a_distance_whose_square_is_subnormal_is_still_held() {
    let point = [[0.0; 3]; 3];
    for m in 0..2000u64 {
        let d = (1.0 + m as f64 / 2000.0) * two_to(-537) * (1u64 << (m % 26)) as f64;
        let r = read_face(point, [d, 0.0, 0.0]);
        assert!(r.lo <= d && d <= r.hi, "d {d:e}: [{:e}, {:e}] (d̂ {:e})", r.lo, r.hi, r.distance);
    }
}

/// **The certified path's underflow** (rev-prox/2, finding 1; its probe `zz_certified_underflow`,
/// brought in): a 1 mm face tilted off the axes, its corner v0 at the origin, and a point a few
/// 1e-308 m from it, its foot inside. n·f's products are subnormal and round by up to half of
/// 2⁻¹⁰⁷⁴ each, which d̂ = n·f/|n| magnifies by 1/|n| ≈ 2²⁰; without `UNDERFLOW_FLOOR` on the
/// spread it collapses to up(0), and all 400 intervals missed the distance (by up to about
/// 2⁻¹⁰⁵⁵ m).
#[test]
fn a_certified_reading_whose_products_underflow_is_still_held() {
    let c = f64::from(0.3f32);
    let s = two_to(-10);
    let v = [[0.0, 0.0, 0.0], [s, 0.0, c * s], [0.0, s, 0.0]];
    let pos: Vec<V3> = v.iter().map(|p| p.map(|x| x as f32)).collect();
    for p in &v {
        for &x in p {
            assert_eq!(f64::from(x as f32), x);
        }
    }
    let unit = f64::from_bits(1); // 2^-1074
    let to_units = |x: f64| x * two_to(600) * two_to(474);
    let (mut certified, mut missed, mut worst) = (0, 0, 0.0f64);
    let prox = Proximus::new(&pos, &[0, 1, 2]).unwrap();
    for k in 0..400u64 {
        let yx = (1u64 << 35) + k * (1 << 13) + 3 * k;
        let yz = 1u64 << 35;
        let yy = 1u64 << 40;
        let y = [yx as f64 * unit, yy as f64 * unit, yz as f64 * unit];
        let r = read_face(v, y);
        // n = s²(-c, 0, 1): d = |yz - c yx| / sqrt(1 + c²), in units.
        let num = (Dd::new(yz as f64) - Dd::new(c) * Dd::new(yx as f64)).abs();
        let truth = num / Dd::new(1.0 + c * c).sqrt();
        let t = truth.hi;
        if r.region == Region::Face {
            certified += 1;
        }
        let (lo, hi) = (to_units(r.lo), to_units(r.hi));
        if !(lo <= t && t <= hi) {
            missed += 1;
            worst = worst.max(if t < lo { lo - t } else { t - hi });
        }
        let n = prox.nearest(y).unwrap();
        assert!(n.distance.is_finite());
    }
    assert!(certified > 0, "no certified reading");
    assert_eq!(missed, 0, "intervals that miss the distance: {missed}, worst by {worst} units of 2^-1074");
}

/// The shell as it stood at 5aa3f594 (before rev-prox/1's fix clamped its loops), its cells in
/// order: the reference the shell's visit order is held against.
fn shell_before_the_clamp(g: &Grid, c: [usize; 3], k: usize) -> Vec<usize> {
    let mut out = Vec::new();
    let k = k as i64;
    let c = c.map(|x| x as i64);
    let n = g.n.map(|x| x as i64);
    for dz in -k..=k {
        let z = c[2] + dz;
        if z < 0 || z >= n[2] {
            continue;
        }
        for dy in -k..=k {
            let y = c[1] + dy;
            if y < 0 || y >= n[1] {
                continue;
            }
            let rim = dz.abs() == k || dy.abs() == k;
            let mut dx = -k;
            while dx <= k {
                let x = c[0] + dx;
                if x >= 0 && x < n[0] {
                    out.push(g.flat([x as usize, y as usize, z as usize]));
                }
                dx += if rim || k == 0 { 1 } else { 2 * k };
            }
        }
    }
    out
}

/// **The shell against brute force** (rev-prox/2, finding 3; its probe
/// `zz_shell_matches_old_and_bounds_its_passes`, brought in): on 75 grid shapes (1×1×1, the thin
/// ones, up to 10×1×1, and 60 drawn up to 8³), every centre cell and `k` from 0 to the reach + 2:
/// the shell's cells are exactly the cells at Chebyshev distance `k`, each once, in the order the
/// shell before the clamp gave; its loops pass at most three times the cells; every shell within
/// reach reads a cell; past the reach it makes no pass.
#[test]
fn the_shell_is_the_chebyshev_shell_in_its_old_order_within_three_passes_a_cell() {
    let mut shapes: Vec<[usize; 3]> = vec![
        [1, 1, 1],
        [1, 1, 9],
        [9, 1, 1],
        [1, 9, 1],
        [2, 1, 1],
        [1, 2, 1],
        [1, 1, 2],
        [2, 3, 1],
        [4, 4, 4],
        [5, 1, 6],
        [9, 2, 3],
        [1, 7, 4],
        [3, 1, 8],
        [7, 6, 5],
        [10, 1, 1],
    ];
    let mut g = Rng::new(77, 3);
    for _ in 0..60 {
        shapes.push([0, 1, 2].map(|_| 1 + (g.next_u64() % 8) as usize));
    }
    for n in shapes {
        let grid = Grid { origin: [0.0; 3], cell: 1.0, n };
        for cz in 0..n[2] {
            for cy in 0..n[1] {
                for cx in 0..n[0] {
                    let c = [cx, cy, cz];
                    let reach = (0..3).map(|i| c[i].max(n[i] - 1 - c[i])).max().unwrap();
                    let mut seen = std::collections::BTreeSet::new();
                    for k in 0..=reach + 2 {
                        let mut new = Vec::new();
                        let passes = grid.shell(c, k, |cell| new.push(cell));
                        let old = shell_before_the_clamp(&grid, c, k);
                        assert_eq!(new, old, "grid {n:?}, c {c:?}, k {k}");
                        // The brute set at Chebyshev distance k.
                        let mut brute = Vec::new();
                        for z in 0..n[2] {
                            for y in 0..n[1] {
                                for x in 0..n[0] {
                                    let d = [x, y, z].iter().zip(c).map(|(&a, b)| a.abs_diff(b)).max().unwrap();
                                    if d == k {
                                        brute.push(grid.flat([x, y, z]));
                                    }
                                }
                            }
                        }
                        let mut sorted = new.clone();
                        sorted.sort();
                        assert_eq!(sorted, brute, "grid {n:?}, c {c:?}, k {k}: not the shell");
                        assert!(passes <= 3 * new.len() as u64, "grid {n:?}, c {c:?}, k {k}: {passes} passes for {} cells", new.len());
                        // The count is each plane, row and cell walked, and no plane or row is
                        // walked that holds no cell visited (the shell's documentation): so it is
                        // the cells, their rows and their planes, exactly.
                        let rows: std::collections::BTreeSet<usize> = new.iter().map(|&x| x / n[0]).collect();
                        let planes: std::collections::BTreeSet<usize> = new.iter().map(|&x| x / (n[0] * n[1])).collect();
                        let exact = (new.len() + rows.len() + planes.len()) as u64;
                        assert_eq!(passes, exact, "grid {n:?}, c {c:?}, k {k}: {passes} passes for {} cells, {} rows, {} planes", new.len(), rows.len(), planes.len());
                        if k <= reach {
                            assert!(!new.is_empty(), "grid {n:?}, c {c:?}, k {k}: a shell within reach read no cell");
                        } else {
                            assert_eq!(passes, 0, "grid {n:?}, c {c:?}, k {k} past reach walked");
                        }
                        for x in &new {
                            assert!(seen.insert(*x), "cell {x} visited twice");
                        }
                    }
                    assert_eq!(seen.len(), n[0] * n[1] * n[2]);
                }
            }
        }
    }
}

/// A sliver below the floor (altitude about 2⁻²² of its length), read at its incentre in its plane,
/// where the true distance is 0 but for the point's own rounding: the interval's low end is at most
/// that rounding, twice.
///
/// - **Turned off the axes** (its plane's normal is along (1, 1, −2)), so that the face's number
///   `κ`, the cross product's condition in the model's axes, is past `κ₀` (asserted before it
///   reads): the face is read by its edges, whose distance is the inradius, and Lemma B's `b_T`
///   brings `lo_T` down to the rounding.
/// - **Lying in a coordinate plane** with its long edge along an axis: `κ` is 1 however thin the
///   face (NERVUS 8a part 1 (c)), so the certified test is used and the foot is the nearest point.
///
/// The incentre is computed from the corners (each coordinate at most 1 m): each coordinate within
/// a few roundings of a point inside the face (the weights are positive, so any rounding of them
/// still names a point inside), so its distance from the face is under `√3 · 6u` m, and `32u` is
/// taken.
#[test]
fn a_sliver_below_the_floor_reads_at_most_its_points_rounding_at_its_incentre() {
    let incentre = |v: [D3; 3]| {
        let side = |a: D3, b: D3| dot(sub(a, b), sub(a, b)).sqrt();
        let (la, lb, lc) = (side(v[1], v[2]), side(v[2], v[0]), side(v[0], v[1]));
        let p = la + lb + lc;
        [0, 1, 2].map(|i| (la * v[0][i] + lb * v[1][i] + lc * v[2][i]) / p)
    };
    let rounding = 32.0 * two_to(-53);
    // Turned: (0,0,0), (1,1,1) and (½ + δ, ½ − δ, ½), δ = 5·2⁻²⁴ (exact in f32); the third corner
    // lies δ√2 off the long edge's line, along (1, −1, 0): an altitude of 1.02 · 2⁻²² of its √3.
    let d = 5.0 * two_to(-24);
    let turned = [[0.0, 0.0, 0.0], [1.0, 1.0, 1.0], [0.5 + d, 0.5 - d, 0.5]];
    // In the plane z = 0, the long edge along x: altitude 2⁻²² of its length.
    let flat = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.5, two_to(-22), 0.0]];
    for v in [turned, flat] {
        for p in v {
            for x in p {
                assert_eq!(f64::from(x as f32), x, "a corner off f32");
            }
        }
    }
    let r = read_face(turned, incentre(turned));
    assert!(r.kappa > KAPPA_MOST, "turned off the axes: κ {} not past κ₀", r.kappa);
    assert_ne!(r.region, Region::Face);
    assert!(r.distance > 1e-8, "the edges' distance is the inradius: {}", r.distance);
    assert!(r.lo <= rounding, "turned: lo_T {} above the point's own rounding {rounding}", r.lo);
    assert!(r.hi >= 0.0);
    let r = read_face(flat, incentre(flat));
    assert!(r.kappa < 1.0 + 1e-9, "in a coordinate plane: κ {}", r.kappa);
    assert_eq!(r.region, Region::Face, "in a coordinate plane the certified test is used");
    assert!(r.lo <= rounding, "in a coordinate plane: lo_T {} above the point's own rounding {rounding}", r.lo);
    assert!(r.hi >= 0.0);
}

/// **Lemma B's per-side term at work** (`2⁻⁴⁶ κ |y − v_i|`, part 1 (c)): a sliver in the plane
/// z = 0 turned 45° (so `κ = 2¹⁹`, under `κ₀`, and the face's own region is tried), read at a point
/// in its plane and inside it, `2⁻³⁴ √2` m (about 8.2e-11 m) from its long side, at that side's
/// middle. That side is not certified (`ŝ ≤ ε`, at about half of `ε`), the other two are, and the
/// nearest edge reads the distance to the side, while the true distance is 0. `lo_T` is held at or
/// under 0 by `b_T`, which is the per-side term (6.6e-10 m; the inradius bound `r̄` is about
/// 8.4e-8 m): the same term four bits smaller (`2⁻⁵⁰`, 4.1e-11 m) leaves `lo_T` about 4e-11 m
/// above the distance.
#[test]
fn lemma_bs_per_side_term_holds_a_foot_inside_by_an_uncertified_side() {
    let (l, s) = (0.125, two_to(-24));
    let v = [[0.0, 0.0, 0.0], [l, l, 0.0], [l / 2.0 + 2.0 * s, l / 2.0 - 2.0 * s, 0.0]];
    for p in v {
        for x in p {
            assert_eq!(f64::from(x as f32), x, "the corners are f32");
        }
    }
    let y = [l / 2.0 + two_to(-34), l / 2.0 - two_to(-34), 0.0];
    let r = read_face(v, y);
    assert!(r.kappa <= KAPPA_MOST && r.kappa > 5e5, "κ {:e}", r.kappa);
    assert_eq!(r.region, Region::Edge(0), "{r:?}");
    assert!(r.lo <= 0.0 && r.hi >= 0.0, "a point in the face's plane and inside it: [{:e}, {:e}]", r.lo, r.hi);
    let side_term = up(two_to(-46) * r.kappa * len_up(y));
    assert!(r.distance - r.lo > side_term && r.distance - r.lo < 1e-9, "b_T is the per-side term: {r:?}, term {side_term:e}");
    assert!(r.distance > up(two_to(-50) * r.kappa * len_up(y)) + 1e-11, "the case separates 2⁻⁴⁶ from 2⁻⁵⁰: {r:?}");
}

/// What the exact-reference test saw, per bound: how many readings each bound was tried on, and
/// the largest share of its bound an error took (error over the bound's half-width on that side).
#[derive(Default)]
struct Worst {
    lemma_e: (usize, f64),
    certified: (usize, f64),
    certified_thin: usize,
    by_edges_above: (usize, f64),
    lemma_b: (usize, f64),
}

/// **Each bound tried against the exact distance.** Corners on a lattice of 2⁻²⁴ m (exact in
/// `f32`), points on it too (exact in `f64`); the distance to each edge and to each face computed
/// exactly in integers (signs and squares) and then in double-double. Faces random, slivers whose
/// third corner lies a few steps off the line of the other two (κ up to about 2²⁴, above and below
/// κ₀), faces of no area, tiny faces, and slivers lying in a coordinate plane with an edge along an
/// axis (κ about 1, however thin: read by the certified test); points anywhere near, in the plane
/// (inside the slivers too), a few steps off it. Lemma E holds at every edge, and every face's
/// `[lo_T, hi_T]` holds its distance: a certified face's (the foot's), a face read by its edges
/// above (`hi_T`) and, where the exact foot is inside the face, below by Lemma B (`lo_T`). The
/// bounds are not widened: the only allowance is the double-double reference's own `2⁻⁹⁰`. With
/// `SPECULA_PROXIMUS_REPORT` set, the counts and the worst shares are written there.
#[test]
fn every_bound_holds_against_the_exact_distance() {
    const S: f64 = 1.0 / 16_777_216.0;
    let mut g = Rng::new(0x5eed_9a7e, 3);
    let (mut faces, mut certified, mut over_floor, mut edges) = (0usize, 0usize, 0usize, 0usize);
    let mut w = Worst::default();
    let share = |worst: &mut (usize, f64), off: f64, bound: f64| {
        worst.0 += 1;
        if off > 0.0 {
            worst.1 = worst.1.max(off / bound);
        }
    };
    for case in 0..3500 {
        let kind = case % 7;
        let m = 1i64 << 22;
        let a: [i64; 3] = [0, 1, 2].map(|_| 8 * int(-m / 8, m / 8, &mut g));
        // For the coordinate-plane sliver: the axis its long edge lies along, and the axis it is
        // thin across (the third coordinate is the same at every corner).
        let (along, across) = ((case / 7) % 3, (case / 7 + 1 + (case / 21) % 2) % 3);
        let b: [i64; 3] = match kind {
            4 => [0, 1, 2].map(|i| a[i] + 8 * int(-4, 4, &mut g)),
            6 => {
                let length = 64 * int(1, m / 64, &mut g);
                [0, 1, 2].map(|i| a[i] + if i == along { length } else { 0 })
            }
            _ => [0, 1, 2].map(|_| 8 * int(-m / 8, m / 8, &mut g)),
        };
        let c: [i64; 3] = match kind {
            // A sliver: on the line from a to b, at an eighth, then a few steps off it.
            1 | 2 => {
                let j = int(1, 7, &mut g);
                [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) / 8 * j + int(-3, 3, &mut g))
            }
            // No area: on the line (or a corner repeated).
            3 => {
                let j = int(0, 8, &mut g);
                [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) / 8 * j)
            }
            4 => [0, 1, 2].map(|i| a[i] + 8 * int(-4, 4, &mut g)),
            // In a coordinate plane, an eighth along the long edge and 8 to 24 steps across it.
            6 => {
                let (j, h) = (int(1, 7, &mut g), 8 * int(1, 3, &mut g) * if g.below(2) == 0 { 1 } else { -1 });
                [0, 1, 2].map(|i| a[i] + if i == along { (b[i] - a[i]) / 8 * j } else if i == across { h } else { 0 })
            }
            _ => [0, 1, 2].map(|_| 8 * int(-m / 8, m / 8, &mut g)),
        };
        let vi = [a, b, c];
        let v: [D3; 3] = vi.map(|p| p.map(|x| x as f64 * S));
        for &p in &v {
            for x in p {
                assert_eq!(f64::from(x as f32), x, "a corner off f32");
            }
        }
        for q in 0..8 {
            // A point: anywhere near, in the face's plane (a lattice combination of its corners),
            // or a few steps off the plane.
            let yi: [i64; 3] = match q % 4 {
                0 if kind != 1 && kind != 2 => [0, 1, 2].map(|_| int(-2 * m, 2 * m, &mut g)),
                1 | 2 => {
                    let (s, t) = (int(-2, 10, &mut g), int(-2, 10, &mut g));
                    let off = if q % 4 == 2 { int(-5, 5, &mut g) } else { 0 };
                    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) / 8 * s + (c[i] - a[i]) / 8 * t + off)
                }
                // A sliver's centroid, a step or two off (often its foot inside: Lemma B's case).
                _ if kind == 1 || kind == 2 => [0, 1, 2].map(|i| (a[i] + b[i] + c[i]) / 3 + int(-2, 2, &mut g)),
                _ => [0, 1, 2].map(|i| (a[i] + b[i] + c[i]) / 3 + int(-1000, 1000, &mut g)),
            };
            let y = yi.map(|x| x as f64 * S);
            let r = read_face(v, y);
            faces += 1;
            certified += usize::from(r.region == Region::Face);
            over_floor += usize::from(r.kappa > KAPPA_MOST);
            // Exactly: each edge's distance, and the face's. The least starts at the first edge's
            // (a double-double infinity is not a number).
            let mut truth: Option<Dd> = None;
            for k in 0..3 {
                let (p0, p1) = (vi[k], vi[(k + 1) % 3]);
                let e: [i128; 3] = [0, 1, 2].map(|i| (p1[i] - p0[i]) as i128);
                let f: [i128; 3] = [0, 1, 2].map(|i| (yi[i] - p0[i]) as i128);
                let dot_i = |x: [i128; 3], z: [i128; 3]| x[0] * z[0] + x[1] * z[1] + x[2] * z[2];
                let (fe, ee) = (dot_i(f, e), dot_i(e, e));
                let sq = if ee == 0 || fe <= 0 {
                    Dd::from_i128(dot_i(f, f))
                } else if fe >= ee {
                    let w: [i128; 3] = [0, 1, 2].map(|i| (yi[i] - p1[i]) as i128);
                    Dd::from_i128(dot_i(w, w))
                } else {
                    let x = [f[1] * e[2] - f[2] * e[1], f[2] * e[0] - f[0] * e[2], f[0] * e[1] - f[1] * e[0]];
                    Dd::from_i128(dot_i(x, x)) / Dd::from_i128(ee)
                };
                let exact = sq.sqrt() * dd(S);
                let (de, err, _, _) = edge(v[k], v[(k + 1) % 3], y);
                let off = (dd(de) - exact).hi.abs();
                share(&mut w.lemma_e, off, err);
                assert!(off <= err + exact.hi * two_to(-90), "Lemma E fails: face {v:?}, point {y:?}, edge {k}: d̂_e {de}, exact {}, e_e {err}", exact.hi);
                edges += 1;
                if truth.is_none_or(|t| (exact - t).hi < 0.0) {
                    truth = Some(exact);
                }
            }
            let mut truth = truth.expect("three edges");
            let e01: [i128; 3] = [0, 1, 2].map(|i| (b[i] - a[i]) as i128);
            let e02: [i128; 3] = [0, 1, 2].map(|i| (c[i] - a[i]) as i128);
            let cr = |x: [i128; 3], z: [i128; 3]| [x[1] * z[2] - x[2] * z[1], x[2] * z[0] - x[0] * z[2], x[0] * z[1] - x[1] * z[0]];
            let n = cr(e01, e02);
            let inside = n != [0; 3]
                && (0..3).all(|k| {
                    let (p0, p1) = (vi[k], vi[(k + 1) % 3]);
                    let e: [i128; 3] = [0, 1, 2].map(|i| (p1[i] - p0[i]) as i128);
                    let gk: [i128; 3] = [0, 1, 2].map(|i| (yi[i] - p0[i]) as i128);
                    let x = cr(e, gk);
                    n[0] * x[0] + n[1] * x[1] + n[2] * x[2] > 0
                });
            if inside {
                let f: [i128; 3] = [0, 1, 2].map(|i| (yi[i] - a[i]) as i128);
                let nf = Dd::from_i128(n[0] * f[0] + n[1] * f[1] + n[2] * f[2]).abs();
                truth = nf / Dd::from_i128(n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt() * dd(S);
            }
            assert!(holds(r.lo, r.hi, truth), "a face's interval misses its distance: face {v:?}, point {y:?}: [{}, {}] (d̂ {}, {:?}, κ {}) against {}", r.lo, r.hi, r.distance, r.region, r.kappa, truth.hi);
            assert!(r.lo <= r.distance && r.distance <= r.hi);
            // How much of each bound the error took.
            let below = (dd(r.distance) - truth).hi;
            if r.region == Region::Face {
                share(&mut w.certified, below.abs(), if below > 0.0 { r.distance - r.lo } else { r.hi - r.distance });
                w.certified_thin += usize::from(kind == 6);
            } else if inside {
                share(&mut w.lemma_b, below, r.distance - r.lo);
            } else {
                share(&mut w.by_edges_above, -below, r.hi - r.distance);
            }
        }
    }
    if let Some(path) = std::env::var_os("SPECULA_PROXIMUS_REPORT") {
        let text = format!(
            "readings {faces}, edges {edges}, certified {certified}, over the floor {over_floor}\n\
             Lemma E: {} edges, worst share {:e}\n\
             certified faces: {} readings ({} coordinate-plane slivers), worst share {:e}\n\
             read by edges, foot outside (hi_T side): {} readings, worst share {:e}\n\
             read by edges, foot inside (Lemma B, lo_T side): {} readings, worst share {:e}\n",
            w.lemma_e.0, w.lemma_e.1, w.certified.0, w.certified_thin, w.certified.1, w.by_edges_above.0, w.by_edges_above.1, w.lemma_b.0, w.lemma_b.1
        );
        std::fs::write(path, text).expect("the report's file");
    }
    // (The draw reached what it means to: faces certified, thin faces certified in a coordinate
    // plane, faces over the floor, feet inside faces read by their edges, every edge.)
    assert!(
        certified > 1000 && w.certified_thin > 100 && over_floor > 1500 && w.lemma_b.0 > 500 && edges == 3 * faces,
        "{certified} certified ({} thin), {over_floor} over the floor, {} by Lemma B, {edges} edges of {faces} readings",
        w.certified_thin,
        w.lemma_b.0
    );
}

/// Exact arithmetic on integer points (units of a lattice), for the off-lattice reference.
fn icross(x: [i128; 3], z: [i128; 3]) -> [i128; 3] {
    [x[1] * z[2] - x[2] * z[1], x[2] * z[0] - x[0] * z[2], x[0] * z[1] - x[1] * z[0]]
}

fn idot(x: [i128; 3], z: [i128; 3]) -> i128 {
    x[0] * z[0] + x[1] * z[1] + x[2] * z[2]
}

fn isub(a: [i64; 3], b: [i64; 3]) -> [i128; 3] {
    [0, 1, 2].map(|i| (a[i] - b[i]) as i128)
}

/// The distance, in lattice units, from `y` to the triangle `v` (all integers): from the exact
/// signs, the squares exact and then double-double; and whether the foot is strictly inside.
fn exact_triangle(y: [i64; 3], v: [[i64; 3]; 3]) -> (Dd, bool) {
    let segment = |p0: [i64; 3], p1: [i64; 3]| {
        let (e, f) = (isub(p1, p0), isub(y, p0));
        let (fe, ee) = (idot(f, e), idot(e, e));
        if ee == 0 || fe <= 0 {
            Dd::from_i128(idot(f, f))
        } else if fe >= ee {
            let w = isub(y, p1);
            Dd::from_i128(idot(w, w))
        } else {
            let x = icross(f, e);
            Dd::from_i128(idot(x, x)) / Dd::from_i128(ee)
        }
        .sqrt()
    };
    let n = icross(isub(v[1], v[0]), isub(v[2], v[0]));
    let inside = n != [0; 3] && (0..3).all(|k| idot(n, icross(isub(v[(k + 1) % 3], v[k]), isub(y, v[k]))) > 0);
    if inside {
        return (Dd::from_i128(idot(n, isub(y, v[0]))).abs() / Dd::from_i128(idot(n, n)).sqrt(), true);
    }
    let mut best: Option<Dd> = None;
    for k in 0..3 {
        let d = segment(v[k], v[(k + 1) % 3]);
        if best.is_none_or(|b| (d - b).hi < 0.0) {
            best = Some(d);
        }
    }
    (best.expect("three edges"), false)
}

/// **Each face's bound off the lattice, where the normal rounds** (rev-prox/1, finding 4). On the
/// 2⁻²⁴ m lattice of the test above the cross product is exact, so the normal's rounding, and the
/// `κ` term the certified bound and Lemma B's per-side term are there for, are never reached. Here
/// the corners have full `f32` mantissas (multiples of 2⁻³², under 0.25 m) and the points are
/// multiples of 2⁻³²: 6,000 faces (a quarter random, the rest slivers off a line through two
/// corners), 8 points each; every reading's interval holds the distance computed exactly (in
/// integers, then double-double), not widened. The draw reaches readings whose normal is inexact,
/// certified faces with an inexact normal, faces past `κ₀` and feet inside faces read by their
/// edges (the reviewer's run: 1,208 readings with an inexact normal, 425 of them certified).
#[test]
fn every_bound_holds_off_the_lattice_where_the_normal_rounds() {
    let q = two_to(-32);
    let mut g = Rng::new(0xbad_5eed, 7);
    let units = |x: f64| {
        let v = x / q;
        assert_eq!(dmath::fract_f64(v), 0.0);
        v as i64
    };
    let draw = |g: &mut Rng| f64::from(g.range_f32(0.001953125, 0.2499));
    let (mut inexact, mut certified_inexact, mut over_floor, mut lemma_b) = (0usize, 0usize, 0usize, 0usize);
    for case in 0..6000 {
        let a: D3 = [0, 1, 2].map(|_| draw(&mut g));
        let b: D3 = [0, 1, 2].map(|_| draw(&mut g));
        let c: D3 = match case % 4 {
            0 => [0, 1, 2].map(|_| draw(&mut g)),
            _ => {
                let j = int(1, 7, &mut g) as f64 / 8.0;
                let r = [1i64, 8, 64, 512, 4096][int(0, 4, &mut g) as usize];
                [0, 1, 2].map(|i| f64::from((a[i] + (b[i] - a[i]) * j + int(-r, r, &mut g) as f64 * two_to(-27)) as f32))
            }
        };
        let v = [a, b, c];
        let vi = v.map(|p| p.map(units));
        let n_hat = cross(sub(v[1], v[0]), sub(v[2], v[0]));
        let n_exact = icross(isub(vi[1], vi[0]), isub(vi[2], vi[0]));
        let exact = (0..3).all(|k| (Dd::from_i128(n_exact[k]) - dd(n_hat[k] / (q * q))).hi == 0.0);
        for t in 0..8 {
            let yi: [i64; 3] = match t % 4 {
                0 => [0, 1, 2].map(|_| int(0, 1 << 30, &mut g)),
                1 | 2 => {
                    let (s1, s2) = (int(-2, 10, &mut g), int(-2, 10, &mut g));
                    let off = if t % 4 == 2 { int(-50, 50, &mut g) } else { 0 };
                    [0, 1, 2].map(|i| vi[0][i] + ((vi[1][i] - vi[0][i]) * s1 + (vi[2][i] - vi[0][i]) * s2) / 8 + off)
                }
                _ => [0, 1, 2].map(|i| (vi[0][i] + vi[1][i] + vi[2][i]) / 3 + int(-3, 3, &mut g)),
            };
            let y = yi.map(|x| x as f64 * q);
            let r = read_face(v, y);
            let (truth, inside) = exact_triangle(yi, vi);
            let truth = truth * dd(q);
            assert!(holds(r.lo, r.hi, truth), "case {case}: face {v:?}, point {y:?}: [{:e}, {:e}] (d̂ {:e}, {:?}, κ {:e}) misses {:e}", r.lo, r.hi, r.distance, r.region, r.kappa, truth.hi);
            inexact += usize::from(!exact);
            certified_inexact += usize::from(!exact && r.region == Region::Face);
            over_floor += usize::from(r.kappa > KAPPA_MOST);
            lemma_b += usize::from(inside && r.region != Region::Face);
        }
    }
    assert!(inexact > 500 && certified_inexact > 100 && over_floor > 1000 && lemma_b > 500, "{inexact} readings with an inexact normal ({certified_inexact} certified), {over_floor} past κ₀, {lemma_b} by Lemma B");
}

/// A whole number in `[lo, hi]`.
fn int(lo: i64, hi: i64, g: &mut Rng) -> i64 {
    lo + (g.next_u64() % (hi - lo + 1) as u64) as i64
}

// ---- the mesh and the grid ---------------------------------------------------------------

/// A random soup of faces in the unit cube, some long and thin across many cells.
fn soup(seed: u64, count: usize) -> (Vec<V3>, Vec<u32>) {
    let mut g = Rng::new(seed, 2);
    let mut pos = Vec::new();
    for f in 0..count {
        let a = [0, 1, 2].map(|_| g.range_f32(0.0, 1.0));
        let spread = if f.is_multiple_of(7) { 0.8 } else { 0.08 };
        let b = a.map(|x| x + g.range_f32(-spread, spread));
        let c = if f.is_multiple_of(11) { a.map(|x| x + g.range_f32(-0.001, 0.001)) } else { a.map(|x| x + g.range_f32(-0.08, 0.08)) };
        let c = if f.is_multiple_of(13) { b } else { c };
        pos.extend([a, b, c]);
    }
    let idx = (0..pos.len() as u32).collect();
    (pos, idx)
}

/// Against reading every face, on seeded random meshes: the same face and `d̂`, to the bit, and
/// both intervals hold `d̂`.
#[test]
fn the_grid_names_the_face_every_face_names_to_the_bit() {
    for (seed, count, cell) in [(1u64, 400usize, None), (2, 1500, None), (3, 300, Some(0.02)), (4, 200, Some(0.3))] {
        let (pos, idx) = soup(seed, count);
        let p = Proximus::with_cell(&pos, &idx, cell).unwrap();
        let mut g = Rng::new(seed, 9);
        for _ in 0..1500 {
            let y = [0, 1, 2].map(|_| f64::from(g.range_f32(-0.3, 1.3)));
            let (a, b) = (p.nearest(y).unwrap(), p.nearest_by_every_face(y).unwrap());
            assert_eq!((a.face, a.distance.to_bits(), a.region), (b.face, b.distance.to_bits(), b.region), "seed {seed} at {y:?}");
            for n in [a, b] {
                assert!(n.lo <= n.distance && n.distance <= n.hi && n.eta >= n.hi - n.distance && n.eta >= n.distance - n.lo);
            }
        }
    }
}

/// A long thin face across buckets that is nearer than the face in the query's own cell: the
/// search must go on past shell 0 to find it (a search stopped one shell early does not).
#[test]
fn a_long_thin_face_across_buckets_is_found_past_the_querys_own_cell() {
    let pos: Vec<V3> = vec![
        // X: small, in the query's cell, 0.9 above it.
        [0.45, 0.45, 0.95],
        [0.55, 0.45, 0.95],
        [0.5, 0.55, 0.95],
        // Y: long and thin, in the cells at x = 1.05 only, 0.55 from the query.
        [1.05, -3.0, 0.0],
        [1.05, 3.0, 0.0],
        [1.05, 0.0, 0.1],
        // An anchor far off, so the grid's corner is at -5.
        [-5.0, -5.0, -5.0],
        [-4.9, -5.0, -5.0],
        [-5.0, -4.9, -5.0],
    ];
    let idx: Vec<u32> = (0..9).collect();
    let p = Proximus::with_cell(&pos, &idx, Some(1.0)).unwrap();
    assert_eq!(p.cell(), 1.0);
    let y = [0.5, 0.5, 0.05];
    let n = p.nearest(y).unwrap();
    assert_eq!(n.face, 1, "{n:?}");
    assert_eq!(n.distance.to_bits(), p.nearest_by_every_face(y).unwrap().distance.to_bits());
}

/// **The search's work is bounded by its steps, however thin the grid** (rev-prox/1, finding 1).
/// Two tiny faces 1 m apart on a line, the query between them: the grid is one cell thick and
/// about `2¹⁰` or `2¹²` cells long, and the search walks out about half of it. Its loops pass at
/// most three times a cell read (each plane and row walked holds a cell of the shell), so the
/// passes grow as the steps do, and four times the cells along the grid is about four times the
/// passes, not sixteen. What is asserted is what the code walked (its own count), not a time.
#[test]
fn a_thin_grids_search_walks_no_more_than_its_steps_say() {
    let mut passes = Vec::new();
    for pw in [10i64, 12] {
        let e = two_to(-pw) as f32;
        let pos: Vec<V3> = vec![[0.0, 0.0, 0.0], [e, 0.0, 0.0], [e / 2.0, e / 4.0, 0.0], [1.0 - e, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0 - e / 2.0, e / 4.0, 0.0]];
        let idx: Vec<u32> = (0..6).collect();
        let p = Proximus::new(&pos, &idx).unwrap();
        assert!(p.n[0] as u64 >= (1 << pw) - 1 && p.n[1] == 1 && p.n[2] == 1, "a grid one cell thick: {:?}", p.n);
        let (n, walk) = p.nearest_counted([0.5, 0.0, 0.0], MOST_STEPS).unwrap();
        assert_eq!(n.face, 0);
        assert!(walk.shells as usize >= p.n[0] / 2 - 2, "the search walked out about half the grid: {walk:?} of {:?}", p.n);
        assert!(walk.passes <= 3 * walk.steps, "{} cells along: {walk:?}", p.n[0]);
        passes.push(walk.passes);
    }
    assert!(passes[1] <= 5 * passes[0], "four times the cells along, {} times the passes: {passes:?}", passes[1] as f64 / passes[0] as f64);
}

/// A point on a face (corners and point on a dyadic lattice, so the point is exactly on it): its
/// distance is within `η_M`.
#[test]
fn a_point_on_a_face_is_within_eta_m() {
    let (pos, idx) = soup(5, 300);
    // Snap the soup to 2⁻¹⁶ so that dyadic combinations are exact.
    let pos: Vec<V3> = pos.iter().map(|p| p.map(|x| (x * 65536.0) as i32 as f32 / 65536.0)).collect();
    let p = Proximus::new(&pos, &idx).unwrap();
    let mut g = Rng::new(5, 4);
    for f in 0..300usize {
        let v = corners_of(&pos, [idx[3 * f], idx[3 * f + 1], idx[3 * f + 2]]);
        let (i, j) = (g.below(9) as f64, g.below(9) as f64);
        if i + j > 8.0 {
            continue;
        }
        let y = [0, 1, 2].map(|k| v[0][k] + (v[1][k] - v[0][k]) * (i / 8.0) + (v[2][k] - v[0][k]) * (j / 8.0));
        let n = p.nearest(y).unwrap();
        assert!(n.distance <= n.eta && n.lo <= 0.0, "face {f} at {y:?}: {n:?}");
    }
}

/// **The shell's pad for a cell index's rounding is subtracted** (`s_k` uses `k g − pad`). The grid's
/// corner is at −1 and its cell 1 m, so the boundary between the cells 0 and 1 along x is at x = 0,
/// where `f32` corners and the query can lie within `pad = 2⁻²⁸` m of it. The query is in cell 0,
/// `2⁻³⁰` m before the boundary; face 0, in its own cell, is `2⁻²⁹` from it; face 1, on the
/// boundary and so in cell 1, is `2⁻³⁰` from it and nearer. Shell 0 has read face 0 only, and its
/// bound on what lies past it is 0: the search goes on to shell 1 and names face 1. A pad added in
/// place of subtracted makes that bound `2⁻²⁸` m, past face 0's `2⁻²⁹`, and the search would stop
/// after shell 0 with face 0.
#[test]
fn a_face_just_past_the_querys_cell_is_found_within_the_pad() {
    let x0 = -3.0 * two_to(-30);
    let pos: Vec<V3> = vec![
        // Face 0: in the plane x = −3·2⁻³⁰, in cell 0 along x.
        [x0 as f32, 0.49, 0.49],
        [x0 as f32, 0.52, 0.49],
        [x0 as f32, 0.49, 0.52],
        // Face 1: in the plane x = 0, the boundary: cell 1 along x.
        [0.0, 0.49, 0.49],
        [0.0, 0.52, 0.49],
        [0.0, 0.49, 0.52],
        // Two small faces at the grid's far corners: its corner at −1, three cells along each axis.
        [-1.0, -1.0, -1.0],
        [-0.99, -1.0, -1.0],
        [-1.0, -0.99, -1.0],
        [1.5, 1.5, 1.5],
        [1.49, 1.5, 1.5],
        [1.5, 1.49, 1.5],
    ];
    let idx: Vec<u32> = (0..12).collect();
    let p = Proximus::with_cell(&pos, &idx, Some(1.0)).unwrap();
    assert_eq!((p.cell(), p.n), (1.0, [3, 3, 3]));
    let y = [-two_to(-30), 0.5, 0.5];
    let grid = p.grid();
    assert_eq!(grid.index(y), [0, 1, 1], "the query is in cell 0 along x");
    assert_eq!(grid.span(p.corners(0)), ([0, 1, 1], [0, 1, 1]), "face 0 is in the query's cell only");
    assert_eq!(grid.span(p.corners(1)), ([1, 1, 1], [1, 1, 1]), "face 1 is in the next cell only");
    let (a, b) = (p.nearest(y).unwrap(), p.nearest_by_every_face(y).unwrap());
    assert_eq!(b.face, 1, "{b:?}");
    assert_eq!((a.face, a.distance.to_bits()), (b.face, b.distance.to_bits()), "the grid stopped before the face every face names");
}

/// A lat-long ball: points out from its vertices (nearest: the vertex), from its faces' centroids
/// onto the sphere (nearest: the face's plane, where its foot is inside), and from its edges'
/// middles onto the sphere (nearest: the edge, where the edge's normal cone holds the point): each
/// closed-form distance inside the mesh's interval, and the region the closed form's.
#[test]
fn a_lat_long_balls_points_hold_their_closed_forms() {
    let r = 0.5;
    let (pos, idx) = ball(r, [0.1, -0.2, 0.3], 24, 48, false);
    let p = Proximus::new(&pos, &idx).unwrap();
    let c = [0.1, -0.2, 0.3];
    let (mut corners, mut faces, mut edges) = (0, 0, 0);
    for v in &pos {
        let v = d3(*v);
        let out = sub(v, c);
        let s = add(v, scale(out, 0.05 / dot(out, out).sqrt()));
        let n = p.nearest(s).unwrap();
        let want = dd_segment(s, v, v);
        assert!(holds(n.lo, n.hi, want), "vertex {v:?}: [{}, {}] misses {}", n.lo, n.hi, want.hi);
        assert!(matches!(n.region, Region::Corner(_)), "vertex {v:?}: {:?}", n.region);
        corners += 1;
    }
    let t = tris(&idx);
    let mut edge_faces: BTreeMap<(u32, u32), Vec<usize>> = BTreeMap::new();
    for (f, tri) in t.iter().enumerate() {
        let v = corners_of(&pos, *tri);
        if v[0] == v[1] || v[1] == v[2] || v[2] == v[0] {
            continue;
        }
        for k in 0..3 {
            let (a, b) = (tri[k], tri[(k + 1) % 3]);
            edge_faces.entry((a.min(b), a.max(b))).or_default().push(f);
        }
        let g = scale(add(add(v[0], v[1]), v[2]), 1.0 / 3.0);
        let out = sub(g, c);
        let s = add(c, scale(out, r / dot(out, out).sqrt()));
        // The foot inside the face (in double-double).
        let vv = v.map(dd3);
        let nn = dcross(dsub(vv[1], vv[0]), dsub(vv[2], vv[0]));
        let inside = (0..3).all(|k| ddot(nn, dcross(dsub(vv[(k + 1) % 3], vv[k]), dsub(dd3(s), vv[k]))).hi > 0.0);
        if !inside {
            continue;
        }
        let want = dd_plane(s, v);
        let n = p.nearest(s).unwrap();
        assert!(holds(n.lo, n.hi, want), "face {f}: [{}, {}] misses {}", n.lo, n.hi, want.hi);
        faces += 1;
    }
    for ((a, b), fs) in &edge_faces {
        let (va, vb) = (d3(pos[*a as usize]), d3(pos[*b as usize]));
        let m = scale(add(va, vb), 0.5);
        let out = sub(m, c);
        let s = add(c, scale(out, r / dot(out, out).sqrt()));
        // The point is in the edge's normal cone: its foot on the edge, and every corner of both
        // faces behind the plane through the foot across the point's direction.
        let foot = {
            let e = sub(vb, va);
            add(va, scale(e, dot(sub(s, va), e) / dot(e, e)))
        };
        let dir = sub(s, foot);
        let held = fs.iter().all(|&f| t[f].iter().all(|&w| dot(dir, sub(d3(pos[w as usize]), foot)) < -1e-12 || w == *a || w == *b));
        if !held || fs.len() != 2 {
            continue;
        }
        let want = dd_segment(s, va, vb);
        let n = p.nearest(s).unwrap();
        assert!(holds(n.lo, n.hi, want), "edge {a}-{b}: [{}, {}] misses {}", n.lo, n.hi, want.hi);
        assert!(matches!(n.region, Region::Edge(_)), "edge {a}-{b}: {:?}", n.region);
        edges += 1;
    }
    assert!(corners == pos.len() && faces > 1500 && edges > 1500, "{corners} vertices, {faces} faces, {edges} edges read");
}

/// **The nearest point lies at its barycentrics on the face named** (rev-prox/1, finding 2: item
/// 8a.2 interpolates by them): on a seeded soup, at 3,000 points, the barycentrics sum to 1 and are
/// not negative, the point they name on the face is `Nearest::point`, that point is `d̂` from the
/// query, and they say the region (1 at a corner, 0 at the corner off an edge, all positive inside
/// the face); every region is met. A ray's first hit likewise lies at its barycentrics, at its `t`.
#[test]
fn the_nearest_point_and_a_rays_hit_lie_at_their_barycentrics() {
    let (pos, idx) = soup(3, 400);
    let p = Proximus::new(&pos, &idx).unwrap();
    let mut g = Rng::new(3, 5);
    let corners = |f: u32| corners_of(&pos, [idx[3 * f as usize], idx[3 * f as usize + 1], idx[3 * f as usize + 2]]);
    let at = |v: [D3; 3], b: [f64; 3]| [0, 1, 2].map(|i| b[0] * v[0][i] + b[1] * v[1][i] + b[2] * v[2][i]);
    let length = |a: D3| dot(a, a).sqrt();
    let (mut corner, mut edge, mut face, mut hit) = (0, 0, 0, 0);
    for _ in 0..3000 {
        let y = [0, 1, 2].map(|_| f64::from(g.range_f32(-0.3, 1.3)));
        let n = p.nearest(y).unwrap();
        let sum = n.bary[0] + n.bary[1] + n.bary[2];
        assert!((sum - 1.0).abs() < 1e-9 && n.bary.iter().all(|&b| b >= 0.0), "at {y:?}: barycentrics {:?}", n.bary);
        let on = at(corners(n.face), n.bary);
        assert!(length(sub(on, n.point)) < 1e-9, "at {y:?}: point {:?} is not at its barycentrics {:?} ({on:?})", n.point, n.bary);
        assert!((length(sub(n.point, y)) - n.distance).abs() < 1e-9, "at {y:?}: point {:?} is {} away, d̂ {}", n.point, length(sub(n.point, y)), n.distance);
        match n.region {
            Region::Corner(k) => {
                corner += 1;
                assert_eq!(n.bary[k as usize], 1.0);
            }
            Region::Edge(k) => {
                edge += 1;
                assert_eq!(n.bary[(k as usize + 2) % 3], 0.0);
            }
            Region::Face => {
                face += 1;
                assert!(n.bary.iter().all(|&b| b > 0.0), "{:?}", n.bary);
            }
        }
        let dir = [0, 1, 2].map(|_| f64::from(g.range_f32(-1.0, 1.0)));
        if let Some(h) = p.hits(y, dir, 2.0).unwrap().first {
            hit += 1;
            let ray = [0, 1, 2].map(|i| y[i] + h.t * dir[i]);
            assert!(length(sub(at(corners(h.face), h.bary), ray)) < 1e-9, "{h:?}: its barycentrics against the ray's point {ray:?}");
        }
    }
    assert!(corner > 100 && edge > 100 && face > 100 && hit > 100, "corners {corner}, edges {edge}, faces {face}, hits {hit}");
}

/// **Ties go to the lower face index** (the face named; rev-prox/1, finding 2): two faces with the
/// same corners, listed second and third, read alike from every point; both the grid and reading
/// every face name the second (index 1).
#[test]
fn two_faces_with_the_same_corners_name_the_lower_index() {
    let pos: Vec<V3> = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [5.0, 5.0, 5.0], [5.1, 5.0, 5.0], [5.0, 5.1, 5.0]];
    let idx = [3u32, 4, 5, 0, 1, 2, 0, 1, 2];
    let p = Proximus::new(&pos, &idx).unwrap();
    for y in [[0.2, 0.2, 0.3], [-1.0, -1.0, 0.0], [0.5, -0.3, -0.2]] {
        assert_eq!(p.nearest(y).unwrap().face, 1, "the grid at {y:?}");
        assert_eq!(p.nearest_by_every_face(y).unwrap().face, 1, "every face at {y:?}");
    }
}

/// **The stop's rounding term is needed** (rev-prox/1, findings 2 and 3; two meshes the reviewer
/// built from a bit-exact replica, `margin_search3.py`). Face 1 read at a corner (an edge's clamped
/// end, `t = 1`, through `(y − a) − (b − a)`) reads below the rounded-down gap to its own box, and
/// face 0's reading lies between the two: a stop without the term (`gap > d̂`) passes face 1 over
/// after face 0 and the grid names face 0, where every face names face 1. The term keeps it read.
#[test]
fn a_face_read_below_its_boxs_rounded_gap_is_still_found() {
    let cases: [([u64; 3], [[u32; 3]; 6]); 2] = [
        (
            [4576620312786725055, 4577749823615130886, 4574805598863899553],
            [[1011792689, 1013896567, 1001680858], [1050677107, 1050742853, 1050438489], [1051012651, 1050407309, 1050438489], [1050760684, 1050831050, 1050055783], [1010003821, 1011319217, 1010570716], [1049967790, 1051115254, 1050315931]],
        ),
        (
            [4577620718754674977, 4576441179648307447, 4574334965969008864],
            [[1014576938, 1012379875, 999883388], [1050764115, 1050695457, 1050410404], [1051099659, 1050359912, 1050410404], [1051008563, 1050337888, 1050293267], [1012298659, 1009097396, 1011426715], [1051100682, 1050242162, 1050246098]],
        ),
    ];
    for (yb, pb) in cases {
        let pos: Vec<V3> = pb.iter().map(|p| p.map(f32::from_bits)).collect();
        let idx: Vec<u32> = (0..6).collect();
        let p = Proximus::new(&pos, &idx).unwrap();
        let y = yb.map(f64::from_bits);
        let (a, b) = (p.nearest(y).unwrap(), p.nearest_by_every_face(y).unwrap());
        assert_eq!(b.face, 1, "the case was built for every face to name face 1");
        assert_eq!((a.face, a.distance.to_bits()), (b.face, b.distance.to_bits()), "the grid names another face than every face");
    }
}

// ---- rays --------------------------------------------------------------------------------

/// A ray through a shared edge and a ray through a shared corner each hit once.
#[test]
fn a_ray_through_a_shared_edge_or_a_corner_hits_once() {
    // A square of two faces sharing its diagonal, and a fan of six about the origin.
    let pos: Vec<V3> = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]];
    let idx = vec![0, 1, 2, 0, 2, 3];
    let p = Proximus::new(&pos, &idx).unwrap();
    for (o, d) in [([0.5, 0.5, 1.0], [0.0, 0.0, -1.0]), ([0.25, 0.25, -1.0], [0.0, 0.0, 1.0]), ([0.0, 0.0, 1.0], [0.6, 0.6, -1.0])] {
        let h = p.hits(o, d, 10.0).unwrap();
        assert_eq!(h.count, 1, "the square's diagonal from {o:?} along {d:?}");
    }
    let mut fan: Vec<V3> = vec![[0.0, 0.0, 0.0]];
    for j in 0..6 {
        let (s, c) = dmath::sin_cos_f64(std::f64::consts::PI * j as f64 / 3.0);
        fan.push([c as f32, s as f32, 0.0]);
    }
    let fi: Vec<u32> = (0..6u32).flat_map(|j| [0, 1 + j, 1 + (j + 1) % 6]).collect();
    let p = Proximus::new(&fan, &fi).unwrap();
    for d in [[0.0, 0.0, -1.0], [0.0, 0.0, 1.0], [1.0, 0.0, -1.0], [-1.0, 0.0, -1.0], [0.0, 1.0, -1.0], [0.0, -1.0, 1.0]] {
        let o = scale(d, -1.0);
        let h = p.hits(o, d, 2.0).unwrap();
        assert_eq!(h.count, 1, "the fan's corner along {d:?}");
    }
    // Through each corner of a closed ball, from its centre: out once; from outside: in and out.
    let c = [0.0, 0.0, 0.0];
    let (pos, idx) = ball(0.5, c, 12, 24, false);
    let p = Proximus::new(&pos, &idx).unwrap();
    for v in &pos {
        let v = d3(*v);
        let h = p.hits(c, v, 1.5).unwrap();
        assert_eq!(h.count, 1, "out through {v:?}");
        assert!(!h.first.unwrap().entering);
        let h = p.hits(scale(v, 2.0), scale(v, -1.0), 3.5).unwrap();
        assert_eq!(h.count, 2, "in and out through {v:?}");
        assert!(h.first.unwrap().entering && (h.first.unwrap().t - 1.0).abs() < 1e-6);
    }
}

// ---- the winding number ------------------------------------------------------------------

/// A closed ball: 1 inside, 0 outside, not judged on its surface; two balls wound alike, one inside
/// the other: wrapped 2 times inside the inner; a ball wound inside out: wrapped −1 times inside.
#[test]
fn the_winding_number_is_judged_and_a_wrapping_is_named() {
    let c = [0.0, 0.0, 0.0];
    let (pos, idx) = ball(0.5, c, 16, 32, false);
    let p = Proximus::new(&pos, &idx).unwrap();
    assert_eq!(p.side([0.05, 0.02, -0.1]).unwrap().judged, Judged::Inside);
    assert_eq!(p.side([0.9, 0.0, 0.0]).unwrap().judged, Judged::Outside);
    assert_eq!(p.side(d3(pos[5])).unwrap().judged, Judged::NotJudged(Unjudged::NearFace));
    let (mut pos2, mut idx2) = (pos.clone(), idx.clone());
    let (inner, ii) = ball(0.25, c, 10, 20, false);
    let base = pos2.len() as u32;
    pos2.extend(inner);
    idx2.extend(ii.iter().map(|i| i + base));
    let p = Proximus::new(&pos2, &idx2).unwrap();
    assert_eq!(p.side([0.01, 0.0, 0.02]).unwrap().judged, Judged::Wrapped { times: 2 });
    assert_eq!(p.side([0.4, 0.0, 0.0]).unwrap().judged, Judged::Inside);
    let (pos3, idx3) = ball(0.5, c, 16, 32, true);
    let p = Proximus::new(&pos3, &idx3).unwrap();
    assert_eq!(p.side([0.05, 0.02, -0.1]).unwrap().judged, Judged::Wrapped { times: -1 });
    assert_eq!(p.side([0.9, 0.0, 0.0]).unwrap().judged, Judged::Outside);
}

/// A regular tetrahedron's corner: four faces wound outward.
fn tetra() -> (Vec<V3>, Vec<u32>) {
    (vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], vec![0, 2, 1, 0, 1, 3, 0, 3, 2, 1, 2, 3])
}

/// **A point off a face by less than `η_M`, and not on it, is not judged** (rev-prox/1, finding 2):
/// a closed tetrahedron, a point 1e-18 m and 1e-17 m inside its base and 1e-18 m outside it (each
/// `d̂ > 0`, each under `η_M`, about 1e-15 m): `NearFace`, never inside or outside. The points
/// well inside and outside are judged.
#[test]
fn a_point_off_a_face_by_less_than_eta_m_is_not_judged() {
    let (pos, idx) = tetra();
    let p = Proximus::new(&pos, &idx).unwrap();
    assert_eq!(p.side([0.2, 0.2, 0.3]).unwrap().judged, Judged::Inside);
    assert_eq!(p.side([0.2, 0.2, -0.3]).unwrap().judged, Judged::Outside);
    for y in [[0.2, 0.2, 1e-18], [0.2, 0.2, -1e-18], [0.2, 0.2, 1e-17]] {
        let s = p.side(y).unwrap();
        assert!(s.nearest.distance > 0.0 && s.nearest.distance < s.nearest.eta, "at {y:?}: {:?}", s.nearest);
        assert_eq!(s.judged, Judged::NotJudged(Unjudged::NearFace), "at {y:?}");
    }
}

/// **An open mesh's winding number is off an integer: not judged** (rev-prox/1, finding 2): one
/// face, a point 0.01 m above its inside (its winding about −0.49).
#[test]
fn an_open_meshs_winding_is_off_an_integer_and_not_judged() {
    let pos: Vec<V3> = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
    let idx = [0u32, 1, 2];
    let p = Proximus::new(&pos, &idx).unwrap();
    let s = p.side([0.3, 0.3, 0.01]).unwrap();
    assert!(s.nearest.lo > s.nearest.eta, "{:?}", s.nearest);
    assert_eq!(s.judged, Judged::NotJudged(Unjudged::OffInteger), "winding {}", s.winding);
}

// ---- refusals ----------------------------------------------------------------------------

/// Every refusal by name, with its numbers.
#[test]
fn every_refusal_is_named() {
    let pos: Vec<V3> = vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
    assert_eq!(Proximus::new(&pos, &[0, 1]).err(), Some(Refused::NotTriangles { indices: 2 }));
    assert_eq!(Proximus::new(&pos, &[]).err(), Some(Refused::NoTriangles));
    assert_eq!(Proximus::new(&pos, &[0, 1, 3]).err(), Some(Refused::IndexOutOfRange { face: 0, index: 3, vertices: 3 }));
    let bad: Vec<V3> = vec![[0.0; 3], [f32::NAN, 0.0, 0.0], [0.0, 1.0, 0.0]];
    assert_eq!(Proximus::new(&bad, &[0, 1, 2]).err().map(|e| e.code()), Some("bad_corner"));
    let far: Vec<V3> = vec![[0.0; 3], [1e8, 0.0, 0.0], [0.0, 1.0, 0.0]];
    assert_eq!(Proximus::new(&far, &[0, 1, 2]).err().map(|e| e.code()), Some("bad_corner"));
    let idx = [0, 1, 2];
    let p = Proximus::new(&pos, &idx).unwrap();
    assert_eq!(p.nearest([f64::NAN, 0.0, 0.0]).err(), Some(Refused::BadQuery { what: "point" }));
    assert_eq!(p.nearest([1e9, 0.0, 0.0]).err(), Some(Refused::BadQuery { what: "point" }));
    assert_eq!(p.hits([0.0; 3], [0.0; 3], 1.0).err(), Some(Refused::BadQuery { what: "direction" }));
    assert_eq!(p.hits([0.0; 3], [0.0, 0.0, 1.0], f64::INFINITY).err(), Some(Refused::BadQuery { what: "t_max" }));
    assert_eq!(p.nearest_within([0.2, 0.2, 1.0], 1).err().map(|e| e.code()), Some("too_much_work"));
    assert_eq!(p.hits_within([0.2, 0.2, 1.0], [0.0, 0.0, -1.0], 2.0, 1).err().map(|e| e.code()), Some("too_much_work"));
}

// ---- the engine's own meshes -------------------------------------------------------------

fn style() -> crate::Style {
    crate::Style::parse(r##"{ "style": "t", "palette": { "dark": "#202020" }, "materials": { "skin": { "color": "#c8a08a", "roughness": 0.7 } } }"##).unwrap()
}

/// The median man at the least resolution a person is built at: its finest level.
fn coarse_person() -> crate::mesh::MeshData {
    let man = Homo::new(&Body::typical(Sex::Male), &homo::SHAPING);
    let shape = man.recipe(homo::LEAST_RESOLUTION);
    let text = format!(r#"{{ "name": "homo", "lods": [], "parts": [ {{ "name": "flesh", "material": "skin", "shape": {shape} }} ] }}"#);
    let s = style();
    let lib = BTreeMap::new();
    crate::build(&text, &crate::BuildParams { library: Some(&lib), ..crate::BuildParams::new(&s) }).unwrap().lods[0].clone()
}

fn two_balls() -> crate::shape::Shape {
    let prim = |p: Prim, at: V3| {
        let mut n = SdfNode { kind: Kind::Prim(p), m: Modifiers::default() };
        n.m.at = at;
        n
    };
    let tree = SdfNode {
        kind: Kind::Group { op: Combine::Union, kids: vec![prim(Prim::Sphere { radius: 0.3 }, [-0.2, 0.0, 0.0]), prim(Prim::Sphere { radius: 0.3 }, [0.2, 0.0, 0.0])], smooth: 0.1 },
        m: Modifiers::default(),
    };
    let opt = MeshOptions { resolution: 48, bounds: None, seed: 1, max_triangles: 400_000, max_work: sdf::MAX_WORK, color: [1.0; 4] };
    sdf::mesh(&tree, &opt).unwrap().0
}

/// The median man at the resolution his stature is built at: the full mesh, its finest level.
fn full_person() -> crate::mesh::MeshData {
    let body = Body::typical(Sex::Male);
    let man = Homo::new(&body, &homo::SHAPING);
    let shape = man.recipe(homo::resolution_for(&body));
    let text = format!(r#"{{ "name": "homo", "lods": [], "parts": [ {{ "name": "flesh", "material": "skin", "shape": {shape} }} ] }}"#);
    let s = style();
    let lib = BTreeMap::new();
    crate::build(&text, &crate::BuildParams { library: Some(&lib), ..crate::BuildParams::new(&s) }).unwrap().lods[0].clone()
}

/// **The costs' ceilings on a full person's mesh.** A ray along the whole diagonal of the mesh's
/// box (the dearest `hits` reading: its box is the grid) finishes within [`MOST_STEPS`], says how
/// many it took, and is refused by name one step short of that; it enters and leaves the closed
/// mesh as many times (an even count). A point past the box's corner is judged outside by `side`,
/// which reads every face once.
#[test]
fn a_long_diagonal_ray_on_a_full_person_finishes_within_its_ceiling() {
    let person = full_person();
    let p = Proximus::new(&person.positions, &person.indices).unwrap();
    let (lo, hi) = (p.lo, p.hi);
    let origin = [0, 1, 2].map(|i| lo[i] - 0.1);
    let dir = [0, 1, 2].map(|i| hi[i] - lo[i] + 0.2);
    let h = p.hits(origin, dir, 1.0).unwrap();
    assert!(h.steps > 0 && h.steps <= MOST_STEPS, "{} steps", h.steps);
    assert!(h.count.is_multiple_of(2), "a closed mesh crossed {} times from outside to outside", h.count);
    assert_eq!(p.hits_within(origin, dir, 1.0, h.steps - 1).err(), Some(Refused::TooMuchWork { steps: h.steps, most: h.steps - 1 }));
    let s = p.side(origin).unwrap();
    assert_eq!(s.judged, Judged::Outside, "{s:?}");
}

/// Part 1 (c)'s stop, which counts the rounding: a face known to lie at least `s` from the query
/// is passed over only when `s (1 − 2⁻²⁷) − 2⁻²⁷ ℓ_max > d̂`, not merely when `s > d̂`: the rule's
/// arithmetic, held directly. (Two meshes where the term decides which face is named are in
/// `a_face_read_below_its_boxs_rounded_gap_is_still_found`.)
#[test]
fn the_stop_counts_the_rounding_as_the_text_gives_it() {
    let e = two_to(-27);
    for (best, longest) in [(1.0, 1.0), (0.01, 0.5), (0.3, 0.0), (2.0, 1e-3)] {
        let at = |m: f64| best + m * e * (best + longest);
        // Just past the margin: passed over; just inside it (and past d̂ alone): read.
        assert!(beyond(at(1.5), best, longest), "{best}, {longest}");
        assert!(!beyond(at(0.5), best, longest), "{best}, {longest}");
        assert!(at(0.5) > best);
    }
}

/// On a sculpt and on a person's mesh at a coarse level: 1,500 deterministic points each (near the
/// vertices, either side, and anywhere in the box), the grid's face and `d̂` the same, to the bit,
/// as reading every face.
#[test]
fn on_the_engines_own_meshes_the_grid_agrees_with_every_face() {
    let sculpt = two_balls();
    let sculpt_idx: Vec<u32> = sculpt.tris.as_flattened().to_vec();
    let person = coarse_person();
    for (name, pos, idx) in [("two balls", &sculpt.positions, &sculpt_idx), ("person", &person.positions, &person.indices)] {
        let p = Proximus::new(pos, idx).unwrap();
        let mut g = Rng::named(11, name);
        let (lo, hi) = (p.lo, p.hi);
        for k in 0..1500 {
            let y = if k % 3 == 2 {
                [0, 1, 2].map(|i| lo[i] - 0.05 + (hi[i] - lo[i] + 0.1) * f64::from(g.f32()))
            } else {
                let v = d3(pos[g.below(pos.len() as u32) as usize]);
                [0, 1, 2].map(|i| v[i] + f64::from(g.range_f32(-0.03, 0.03)))
            };
            let (a, b) = (p.nearest(y).unwrap(), p.nearest_by_every_face(y).unwrap());
            assert_eq!((a.face, a.distance.to_bits()), (b.face, b.distance.to_bits()), "{name} at {y:?}");
            assert!(a.lo <= a.distance && a.distance <= a.hi && a.eta < 1e-6, "{name} at {y:?}: {a:?}");
        }
    }
}
