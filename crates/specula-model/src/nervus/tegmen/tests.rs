//! The cover's tests (NERVUS.md 8a, build item 8a.3, tests (i) to (x)): fields in closed form read
//! through a reading function of the test's own (a ball, two balls, a plane, a capsule; a reading
//! pushed outward by `σ`, T14), against lat-long meshes whose distances are known in closed form or
//! read by every face. The truths are computed from the vertices as stored in `f32`.

use super::*;
use crate::dmath;
use crate::math3::V3;

type D3 = [f64; 3];

fn sub(a: D3, b: D3) -> D3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn dot(a: D3, b: D3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: D3, b: D3) -> D3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn norm(a: D3) -> f64 {
    dot(a, a).sqrt()
}
fn d3(p: [f32; 3]) -> D3 {
    p.map(f64::from)
}

/// A mesh as positions and indices (Proximus borrows them).
struct Mesh {
    pos: Vec<V3>,
    idx: Vec<u32>,
}

impl Mesh {
    fn prox(&self) -> Proximus<'_> {
        Proximus::new(&self.pos, &self.idx).unwrap_or_else(|e| panic!("the mesh: {}", e.code()))
    }
    fn corners(&self, f: usize) -> [D3; 3] {
        [0, 1, 2].map(|k| d3(self.pos[self.idx[3 * f + k] as usize]))
    }
    fn faces(&self) -> usize {
        self.idx.len() / 3
    }
}

/// The ring index of a lat-long ball's vertex `j` on ring `i` (rings 1 to `lat − 1`).
fn ring(lon: usize, i: usize, j: usize) -> u32 {
    (1 + (i - 1) * lon + j % lon) as u32
}

/// A lat-long ball of radius `r` about `c`: `lat` bands, `lon` points a ring, two poles (as 8a.1's
/// tests make it). Its quads are planar (two corners at each of two heights, symmetric), so it is
/// the convex hull of its vertices up to their `f32` rounding.
fn ball_mesh(r: f64, c: D3, lat: usize, lon: usize) -> Mesh {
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
    let mut idx = Vec::new();
    for j in 0..lon {
        idx.extend([0, ring(lon, 1, j), ring(lon, 1, j + 1)]);
    }
    for i in 1..lat - 1 {
        for j in 0..lon {
            let (u0, l0, l1, u1) = (ring(lon, i, j), ring(lon, i + 1, j), ring(lon, i + 1, j + 1), ring(lon, i, j + 1));
            idx.extend([u0, l0, l1, u0, l1, u1]);
        }
    }
    for j in 0..lon {
        idx.extend([ring(lon, lat - 1, j), south, ring(lon, lat - 1, j + 1)]);
    }
    Mesh { pos, idx }
}

/// The ball's field in closed form, `|q − c| − r`, from the point as read.
fn ball_h(c: D3, r: f64, q: [f32; 3]) -> f64 {
    norm(sub(d3(q), c)) - r
}

/// A box about `c`, `reach` each way.
fn about(c: D3, reach: f64) -> (D3, D3) {
    (c.map(|x| x - reach), c.map(|x| x + reach))
}

/// The ball's centre in the tests.
const C: D3 = [0.1, 0.2, 0.3];
/// The reading's slack where a test names none: 0.002 mm (test (iv)'s).
const SIGMA_FINE: f64 = 2.0e-6;

/// The most a sample's middle may be from where the bracket was sought (field frame).
fn from_centre(k: &Kept) -> f64 {
    k.sample.map_or(0.0, |s| norm(sub(s.middle, k.centre)))
}

// ---- (i) to (iii): the cover on closed-form fields --------------------------------------------

/// (i) A ball's field against a lat-long ball, `A` the identity: `D′` at or above the true most
/// (the chord's sag, in closed form: the mesh is convex, so the farthest point of the sphere from it
/// is above the face whose plane is nearest the centre, at `R − d_f`), and at most `T`.
#[test]
fn a_balls_cover_is_at_or_above_its_sag_and_at_most_t() {
    let (r, t) = (0.02, 1.0e-3);
    let mesh = ball_mesh(r, C, 24, 48);
    let prox = mesh.prox();
    let read = |q: [f32; 3]| Value::about(ball_h(C, r, q), SIGMA_FINE);
    let slope = |o: D3| Some(sub(o, C));
    let opts = Options::at(t, 4.0e-3);
    let cover = cover_by(&Field { read: &read, slope: &slope }, &ToModel::identity(), &prox, about(C, r + 1.0e-3), &opts).unwrap_or_else(|e| panic!("{e}"));
    // The sag: R less the least distance from the centre to a face's plane, and a point of the
    // sphere proved that far from the mesh (8a.1's lower end, every face read).
    let mut planes: Vec<(f64, D3)> = (0..mesh.faces())
        .map(|f| {
            let v = mesh.corners(f);
            let n = cross(sub(v[1], v[0]), sub(v[2], v[0]));
            let n = n.map(|x| x / norm(n));
            (dot(n, sub(v[0], C)).abs(), n)
        })
        .collect();
    planes.sort_by(|a, b| a.0.total_cmp(&b.0));
    let sag = r - planes[0].0;
    let truth = planes
        .iter()
        .take(8)
        .map(|(_, n)| prox.nearest_by_every_face([0, 1, 2].map(|k| C[k] + r * n[k])).map_or(0.0, |n| n.lo))
        .fold(0.0f64, f64::max);
    assert!((truth - sag).abs() < 1.0e-8, "the sag {sag} and the farthest point read {truth} differ");
    assert!(cover.d_prime >= truth - 1.0e-15, "D' {} under the true most {truth}", cover.d_prime);
    assert!(cover.d_prime <= t, "D' {} over T {t}", cover.d_prime);
    assert!(cover.faults.is_empty() && cover.unsettled.is_empty(), "{} faults, {} unsettled", cover.faults.len(), cover.unsettled.len());
    assert!(cover.clean.count > 0, "{:?}", cover.counts);
    println!("(i) D' {:.6e} m, the sag {sag:.6e} m, T {t}; {:?}", cover.d_prime, cover.counts);
}

/// A ball's lat-long mesh with its north cap (the pole's fan and the bands down to ring `k`) taken
/// out and the hole closed flat by a fan from the ring's centre on the axis.
fn capped_ball(r: f64, c: D3, lat: usize, lon: usize, k: usize) -> Mesh {
    let full = ball_mesh(r, c, lat, lon);
    // Rings at and below `k` (and the south pole) have the indices from ring k's first on.
    let mut idx: Vec<u32> = full.idx.chunks(3).filter(|t| t.iter().all(|&v| v >= ring(lon, k, 0))).flat_map(|t| t.to_vec()).collect();
    let (_, ct) = dmath::sin_cos_f64(std::f64::consts::PI * k as f64 / lat as f64);
    let mut pos = full.pos.clone();
    pos.push([c[0] as f32, c[1] as f32, (c[2] + r * ct) as f32]);
    let hub = (pos.len() - 1) as u32;
    for j in 0..lon {
        idx.extend([hub, ring(lon, k, j), ring(lon, k, j + 1)]);
    }
    Mesh { pos, idx }
}

/// (ii) The same mesh with a cap of faces taken out and the hole closed flat: the cap's far point
/// (the pole) is found, a fault, its lower reading at least its true distance less the cube's
/// half-diagonal and the bracket (the sampler's text: `dist(A z, M) − s_max ((√3/2) g + |m − o| +
/// w/2) − η_M`, the bracket's reach and the middle's `η_M` as the code takes them).
#[test]
fn a_cap_taken_out_is_found_as_a_fault_at_its_far_point() {
    let (r, t) = (0.02, 1.0e-3);
    let mesh = capped_ball(r, C, 24, 48, 4);
    let prox = mesh.prox();
    // No face of the cap is left: every vertex of a face is at or below ring 4.
    let ring4 = f64::from(mesh.pos[ring(48, 4, 0) as usize][2]);
    assert!((0..mesh.faces()).all(|f| mesh.corners(f).iter().all(|v| v[2] <= ring4 + 1.0e-9)), "a face of the cap is left");
    let read = |q: [f32; 3]| Value::about(ball_h(C, r, q), SIGMA_FINE);
    let slope = |o: D3| Some(sub(o, C));
    let opts = Options::at(t, 4.0e-3);
    let cover = cover_by(&Field { read: &read, slope: &slope }, &ToModel::identity(), &prox, about(C, r + 1.0e-3), &opts).unwrap_or_else(|e| panic!("{e}"));
    let pole = [C[0], C[1], C[2] + r];
    let truth = prox.nearest_by_every_face(pole).unwrap_or_else(|e| panic!("{}", e.code()));
    assert!(truth.lo > 2.0 * t, "the pole is {} from the mesh: not a cap", truth.lo);
    let holding: Vec<&Kept> = cover.faults.iter().filter(|k| (0..3).all(|c| (k.centre[c] - pole[c]).abs() <= k.side / 2.0)).collect();
    assert!(!holding.is_empty(), "no fault holds the pole: {} faults, {} unsettled; {:?}", cover.faults.len(), cover.unsettled.len(), cover.counts);
    for k in &holding {
        let s = k.sample.unwrap_or_else(|| unreachable!("a fault has a sample"));
        let half = HALF_ROOT3 * k.side;
        let least = truth.lo - cover.s_max * (half + from_centre(k) + s.reach) - 2.0 * s.eta - 1.0e-15;
        assert!(s.lower >= least, "the pole's fault reads {} under {least} (truth {})", s.lower, truth.lo);
        assert!(s.lower > t, "a fault whose lower reading {} is not past T", s.lower);
    }
    assert!(cover.d_prime >= truth.lo, "D' {} under the pole's {}", cover.d_prime, truth.lo);
    println!("(ii) the pole {:.6e} m from the mesh; {} faults hold it, the best reads {:.6e}; D' {:.6e}; {:?}", truth.lo, holding.len(), holding.iter().map(|k| k.sample.map_or(0.0, |s| s.lower)).fold(0.0, f64::max), cover.d_prime, cover.counts);
}

/// (iii) Two balls' field with only one ball meshed: the other is a fault (every fault is at the
/// second ball, none at the first, whose cubes are all clean), and `D′` is at least its far point's
/// distance from the mesh.
#[test]
fn of_two_balls_with_one_meshed_the_other_is_a_fault() {
    let (r, t) = (0.005, 1.0e-3);
    let c2 = [C[0] + 0.02, C[1], C[2]];
    let mesh = ball_mesh(r, C, 16, 32);
    let prox = mesh.prox();
    let read = |q: [f32; 3]| Value::about(ball_h(C, r, q).min(ball_h(c2, r, q)), SIGMA_FINE);
    let slope = |o: D3| Some(if norm(sub(o, C)) <= norm(sub(o, c2)) { sub(o, C) } else { sub(o, c2) });
    let opts = Options::at(t, 4.0e-3);
    let start = ([C[0] - r - 1.0e-3, C[1] - r - 1.0e-3, C[2] - r - 1.0e-3], [c2[0] + r + 1.0e-3, c2[1] + r + 1.0e-3, c2[2] + r + 1.0e-3]);
    let cover = cover_by(&Field { read: &read, slope: &slope }, &ToModel::identity(), &prox, start, &opts).unwrap_or_else(|e| panic!("{e}"));
    assert!(!cover.faults.is_empty(), "no fault: {:?}", cover.counts);
    let sphere = |o: D3, c: D3| (norm(sub(o, c)) - r).abs();
    for k in cover.faults.iter().chain(cover.unsettled.iter()) {
        assert!(sphere(k.centre, c2) <= k.side, "a fault or unsettled cube at {:?} is not at the second ball", k.centre);
    }
    let far = prox.nearest_by_every_face([c2[0] + r, c2[1], c2[2]]).unwrap_or_else(|e| panic!("{}", e.code()));
    assert!(cover.d_prime >= far.lo, "D' {} under the second ball's far point {}", cover.d_prime, far.lo);
    println!("(iii) {} faults, {} unsettled, all at the second ball; D' {:.6e} (its far point {:.6e}); {:?}", cover.faults.len(), cover.unsettled.len(), cover.d_prime, far.lo, cover.counts);
}

// ---- the ceiling and the lattice ---------------------------------------------------------------

/// Past the ceiling the cover is refused by name with the share done, never refined on.
#[test]
fn past_its_ceiling_the_cover_is_refused_with_the_share_done() {
    let (r, t) = (0.005, 1.0e-3);
    let mesh = ball_mesh(r, C, 16, 32);
    let prox = mesh.prox();
    let read = |q: [f32; 3]| Value::about(ball_h(C, r, q), SIGMA_FINE);
    let slope = |o: D3| Some(sub(o, C));
    let opts = Options { most_readings: 500, ..Options::at(t, 4.0e-3) };
    match cover_by(&Field { read: &read, slope: &slope }, &ToModel::identity(), &prox, about(C, r + 1.0e-3), &opts) {
        Err(Refused::Ceiling { readings, most, cubes, roots_done, roots, counts }) => {
            assert_eq!(counts.readings(), readings, "the counts by kind add up to the readings");
            assert_eq!(most, 500);
            assert!(readings + MAX_VERTEX_READINGS > most && readings <= most, "{readings} readings");
            assert!(cubes > 0 && roots_done < roots, "{cubes} cubes, {roots_done} of {roots}");
        }
        other => panic!("not refused at the ceiling: {:?}", other.map(|c| c.counts)),
    }
}

/// Every cube's centre is exact: a lattice corner is an integer of quanta, and a centre is the
/// exact middle of its two corners.
#[test]
fn the_lattices_corners_and_centres_are_exact() {
    let opts = Options::at(1.0e-3, 4.0e-3);
    let l = Lattice::of([-0.0123, 0.456, 1.0], [0.3, 0.5, 1.2], &opts).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(l.g_min << l.levels, l.g_min * 16);
    for c in 0..3 {
        assert!(l.corner(c, 0) <= [-0.0123, 0.456, 1.0][c]);
        let end = l.corner(c, l.roots[c] as i64 * (1 << l.levels));
        assert!(end >= [0.3, 0.5, 1.2][c], "axis {c}: the cubes end at {end}");
    }
    for (i, s) in [([3i64, 17, 255], 0u32), ([16, 32, 48], 4), ([0, 0, 0], 2)] {
        let o = l.centre(i, s);
        for c in 0..3 {
            let (a, b) = (l.corner(c, i[c]), l.corner(c, i[c] + (1 << s)));
            assert_eq!(o[c] - a, b - o[c], "axis {c}: the centre is not the middle");
            assert_eq!((b - a) / QUANTUM, (l.g_min << s) as f64);
        }
    }
    // An option or a box it cannot take is refused by name.
    assert_eq!(Lattice::of([0.0; 3], [1.0; 3], &Options { g_min: 0.0, ..opts }).map(|_| ()).unwrap_err().code(), "option");
    assert_eq!(Lattice::of([0.0; 3], [2000.0; 3], &opts).map(|_| ()).unwrap_err().code(), "start_box");
}

// ---- (iv) and (v): the parts lost between samples ------------------------------------------

/// The small ball's case: a ball of radius `R_SMALL` at a corner shared by eight cubes at every
/// level (a start cubes' corner), about 10 mm from the meshed ball (radius `R_BIG`), both in the
/// field, only the big one meshed; `T` = 1 mm, `g_min` = 0.25 mm, read with `σ` (pushed outward by
/// `σ` where `push`).
struct Small {
    cover: Cover,
    centre: D3,
    /// `dist(c_s, M)`'s interval, every face read.
    near: Nearest,
}

const R_SMALL: f64 = 5.0e-5;
const R_BIG: f64 = 3.0e-3;

fn small_ball(sigma: f64, push: bool) -> Small {
    let t = 1.0e-3;
    let opts = Options::at(t, 4.0e-3);
    let start = ([C[0] - 4.0e-3, C[1] - 4.0e-3, C[2] - 4.0e-3], [C[0] + 0.018, C[1] + 4.0e-3, C[2] + 4.0e-3]);
    let l = Lattice::of(start.0, start.1, &opts).unwrap_or_else(|e| panic!("{e}"));
    let step = 1i64 << l.levels;
    // The start cubes' corner nearest C + (13 mm, 0, 0): a corner of eight cubes at every level.
    let target = [C[0] + 0.013, C[1], C[2]];
    let centre = [0, 1, 2].map(|c| {
        let j = dmath::round_f64((target[c] - l.corner(c, 0)) / (l.g_min << l.levels) as f64 / QUANTUM) as i64;
        l.corner(c, j * step)
    });
    let mesh = ball_mesh(R_BIG, C, 16, 32);
    let prox = mesh.prox();
    let lift = if push { sigma } else { 0.0 };
    let h = |q: [f32; 3]| (norm(sub(d3(q), C)) - R_BIG).min(norm(sub(d3(q), centre)) - R_SMALL);
    let read = |q: [f32; 3]| Value::about(h(q) + lift, sigma);
    let slope = |o: D3| Some(if norm(sub(o, C)) - R_BIG <= norm(sub(o, centre)) - R_SMALL { sub(o, C) } else { sub(o, centre) });
    let cover = cover_by(&Field { read: &read, slope: &slope }, &ToModel::identity(), &prox, start, &opts).unwrap_or_else(|e| panic!("{e}"));
    let near = prox.nearest_by_every_face(centre).unwrap_or_else(|e| panic!("{}", e.code()));
    Small { cover, centre, near }
}

/// Whether a kept cube is one of the eight about the small ball's centre at `g_min`.
fn round_small(k: &Kept, centre: D3) -> bool {
    k.side < 3.0e-4 && (0..3).all(|c| (k.centre[c] - centre[c]).abs() <= k.side / 2.0 + 1.0e-12)
}

/// (iv) A small ball between samples (radius 0.05 mm at a corner shared by eight cubes at every
/// level, not meshed, about 10 mm from the meshed ball), `T` = 1 mm, `g_min` = 0.25 mm, `σ` = 0.002
/// mm so that its inside can be certified: found, a fault, its lower reading at most its true
/// distance (every point of the small ball lies within `dist(c_s, M) + r` of the mesh).
#[test]
fn a_small_ball_between_samples_is_found_as_a_fault() {
    let s = small_ball(SIGMA_FINE, false);
    assert!(s.near.lo > 5.0e-3, "the small ball is {} from the mesh", s.near.lo);
    let found: Vec<&Kept> = s.cover.faults.iter().filter(|k| round_small(k, s.centre)).collect();
    assert!(!found.is_empty(), "the small ball is lost: {} faults, {} unsettled, D' {:e}; {:?}", s.cover.faults.len(), s.cover.unsettled.len(), s.cover.d_prime, s.cover.counts);
    let most = s.near.hi + R_SMALL;
    for k in &found {
        let lower = k.sample.map_or(f64::NAN, |sm| sm.lower);
        assert!(lower <= most, "a fault reads {lower}, past the small ball's farthest {most}");
    }
    assert!(s.cover.d_prime >= s.near.lo - R_SMALL, "D' {} under the ball's distance {}", s.cover.d_prime, s.near.lo - R_SMALL);
    println!("(iv) {} faults round the small ball, lower readings up to {:.6e} (its farthest {most:.6e}); D' {:.6e}; {:?}", found.len(), found.iter().map(|k| k.sample.map_or(0.0, |sm| sm.lower)).fold(0.0, f64::max), s.cover.d_prime, s.cover.counts);
}

/// (v) The same small ball under a reading pushed outward by `σ` (`F̃ = H + σ`), `σ` = 0.2 mm (the
/// median man's): no point of it is certified inside, so it is never bracketed; the eight cubes
/// round it are kept, unsettled, at every level (the eight at `g_min` are there), and `D′` is at
/// least the ball's distance from the mesh (`dist(c_s, M) − r`).
#[test]
fn a_small_ball_under_the_push_is_kept_unsettled_and_bounded_by_d_prime() {
    let s = small_ball(2.0e-4, true);
    let kept: Vec<&Kept> = s.cover.unsettled.iter().filter(|k| round_small(k, s.centre)).collect();
    assert_eq!(kept.len(), 8, "the eight cubes round the small ball: {} kept unsettled ({} faults there)", kept.len(), s.cover.faults.iter().filter(|k| round_small(k, s.centre)).count());
    let truth = s.near.lo - R_SMALL;
    assert!(s.cover.d_prime >= truth, "D' {} under the ball's distance {truth}", s.cover.d_prime);
    println!("(v) the eight kept unsettled; D' {:.6e}, the ball's distance {truth:.6e}; {:?}", s.cover.d_prime, s.cover.counts);
}

// ---- (vi) and (vii): the cube's bound and the faults' lower readings -------------------------

/// (vi) The cube's bound, cube by cube: a plane field (`H` the height above a plane set `g_min/64`
/// above a start cubes' grid plane, a grid plane at every level) against a mesh of the parallel
/// plane `ε = 0.6 T` above it in the model frame, under `A = 2I`, the mesh wide enough that every
/// kept cube's points have their nearest mesh point straight above: every kept cube that meets `Z`
/// has `u(Q)` at least `ε` (the farthest point of `A (Z ∩ Q)` from the mesh, in closed form: all
/// of it is `ε` below the mesh).
#[test]
fn every_kept_cube_meeting_a_plane_bounds_its_distance() {
    let t = 1.0e-3;
    let opts = Options { list_clean: true, ..Options::at(t, 2.0e-3) };
    let start = ([-4.0e-3, -3.0e-3, -4.0e-3], [4.0e-3, 3.0e-3, 4.0e-3]);
    let l = Lattice::of(start.0, start.1, &opts).unwrap_or_else(|e| panic!("{e}"));
    let g_min = l.g_min as f64 * QUANTUM;
    // A start cubes' grid plane near the box's middle, and the plane g_min/64 above it.
    let y0 = l.corner(1, (l.roots[1] as i64 / 2) * (1 << l.levels));
    let p = y0 + g_min / 64.0;
    let two = ToModel::of(&crate::math3::Affine { cols: [[2.0, 0.0, 0.0], [0.0, 2.0, 0.0], [0.0, 0.0, 2.0]], t: [0.0; 3] }).unwrap_or_else(|e| panic!("{e}"));
    let height = (2.0 * p + 0.6 * t) as f32;
    let eps = f64::from(height) - 2.0 * p;
    let w = 0.05f32;
    let mesh = Mesh { pos: vec![[-w, height, -w], [w, height, -w], [w, height, w], [-w, height, w]], idx: vec![0, 2, 1, 0, 3, 2] };
    let prox = mesh.prox();
    let read = |q: [f32; 3]| Value::about(f64::from(q[1]) - p, SIGMA_FINE);
    let slope = |_: D3| Some([0.0, 1.0, 0.0]);
    let cover = cover_by(&Field { read: &read, slope: &slope }, &two, &prox, start, &opts).unwrap_or_else(|e| panic!("{e}"));
    let meeting: Vec<&Kept> = cover.clean_cubes.iter().chain(cover.faults.iter()).chain(cover.unsettled.iter()).filter(|k| (k.centre[1] - k.side / 2.0) <= p && p <= k.centre[1] + k.side / 2.0).collect();
    let levels: std::collections::BTreeSet<u32> = meeting.iter().map(|k| k.level).collect();
    assert!(!meeting.is_empty(), "no kept cube meets the plane: {:?}", cover.counts);
    for k in &meeting {
        assert!(k.u >= eps, "a cube of side {} at {:?} reads u {} under {eps}", k.side, k.centre, k.u);
    }
    println!("(vi) {} kept cubes meet Z at levels {levels:?}, least u {:.6e} against eps {eps:.6e}; s_max {}; {:?}", meeting.len(), meeting.iter().map(|k| k.u).fold(f64::INFINITY, f64::min), cover.s_max, cover.counts);
}

/// The points where the segment `[a, b]` crosses the sphere of radius `r` about `c` (in `f64`).
fn crossings(a: D3, b: D3, c: D3, r: f64) -> Vec<D3> {
    let d = sub(b, a);
    let f = sub(a, c);
    let (qa, qb, qc) = (dot(d, d), 2.0 * dot(f, d), dot(f, f) - r * r);
    let disc = qb * qb - 4.0 * qa * qc;
    if disc < 0.0 || qa == 0.0 {
        return Vec::new();
    }
    let s = disc.sqrt();
    [(-qb - s) / (2.0 * qa), (-qb + s) / (2.0 * qa)].into_iter().filter(|l| (-1.0e-9..=1.0 + 1.0e-9).contains(l)).map(|l| [0, 1, 2].map(|k| a[k] + l.clamp(0.0, 1.0) * d[k])).collect()
}

/// (vii) Each fault's lower reading is at most the true distance of the point it brackets: the
/// ball's field read pushed outward by `σ` (0.2 mm) against its lat-long mesh grown outward by 2 mm,
/// at `T` = 1 mm: for each fault, the lower reading is at most the upper end of `dist(A z*, M)`
/// (8a.1's interval), `z*` the bracket's segment's crossing of the sphere in closed form.
#[test]
fn each_faults_lower_reading_is_at_most_its_points_distance() {
    let (r, t, sigma) = (0.005, 1.0e-3, 2.0e-4);
    let mesh = ball_mesh(r + 2.0e-3, C, 16, 32);
    let prox = mesh.prox();
    let read = |q: [f32; 3]| Value::about(ball_h(C, r, q) + sigma, sigma);
    let slope = |o: D3| Some(sub(o, C));
    let cover = cover_by(&Field { read: &read, slope: &slope }, &ToModel::identity(), &prox, about(C, r + 3.0e-3), &Options::at(t, 4.0e-3)).unwrap_or_else(|e| panic!("{e}"));
    assert!(!cover.faults.is_empty(), "no fault: {:?}", cover.counts);
    let mut least_gap = f64::INFINITY;
    for k in &cover.faults {
        let s = k.sample.unwrap_or_else(|| unreachable!("a fault has a sample"));
        let zs = crossings(d3(s.ends[0]), d3(s.ends[1]), C, r);
        assert!(!zs.is_empty(), "a fault's segment {:?} crosses no sphere", s.ends);
        for z in zs {
            let hi = prox.nearest(z).unwrap_or_else(|e| panic!("{}", e.code())).hi;
            assert!(s.lower <= hi, "a fault at {:?} (side {}, value {:?}) reads {} past its point {z:?}'s {hi}: {s:?}", k.centre, k.side, k.value, s.lower);
            least_gap = least_gap.min(hi - s.lower);
        }
    }
    println!("(vii) {} faults, each lower reading under its point's distance by at least {least_gap:.3e}; {:?}", cover.faults.len(), cover.counts);
}

// ---- (viii): the shrunk capsule ----------------------------------------------------------

/// A lat-long capsule of radius `r` round the segment from `c` to `c + (0, 0, len)`: `lat` bands a
/// cap, `lon` points a ring, the two equators joined by one band.
fn capsule_mesh(r: f64, c: D3, len: f64, lat: usize, lon: usize) -> Mesh {
    let mut pos: Vec<V3> = vec![[c[0] as f32, c[1] as f32, (c[2] + len + r) as f32]];
    let mut rings: Vec<(f64, f64)> = Vec::new();
    for i in 1..=lat {
        let (st, ct) = dmath::sin_cos_f64(std::f64::consts::FRAC_PI_2 * i as f64 / lat as f64);
        rings.push((r * st, c[2] + len + r * ct));
    }
    for i in (1..=lat).rev() {
        let (st, ct) = dmath::sin_cos_f64(std::f64::consts::FRAC_PI_2 * i as f64 / lat as f64);
        rings.push((r * st, c[2] - r * ct));
    }
    for &(rr, z) in &rings {
        for j in 0..lon {
            let (sp, cp) = dmath::sin_cos_f64(2.0 * std::f64::consts::PI * j as f64 / lon as f64);
            pos.push([(c[0] + rr * cp) as f32, (c[1] + rr * sp) as f32, z as f32]);
        }
    }
    pos.push([c[0] as f32, c[1] as f32, (c[2] - r) as f32]);
    let south = (pos.len() - 1) as u32;
    let n = rings.len();
    let mut idx = Vec::new();
    for j in 0..lon {
        idx.extend([0, ring(lon, 1, j), ring(lon, 1, j + 1)]);
    }
    for i in 1..n {
        for j in 0..lon {
            let (u0, l0, l1, u1) = (ring(lon, i, j), ring(lon, i + 1, j), ring(lon, i + 1, j + 1), ring(lon, i, j + 1));
            idx.extend([u0, l0, l1, u0, l1, u1]);
        }
    }
    for j in 0..lon {
        idx.extend([ring(lon, n, j), south, ring(lon, n, j + 1)]);
    }
    Mesh { pos, idx }
}

/// An upper bound of how far a point of the capsule of radius `r` (its surface, round `c` to `c +
/// (0, 0, len)`) lies from its lat-long mesh: at a cap's point, the ray from the cap's centre meets
/// one of the cap's faces at a point `p`, and `|z − p| ≤ r − d_f` (`d_f` the face plane's distance
/// from that centre); on the band, likewise from the axis. Plus a micrometre's thousandth for the
/// vertices' `f32` rounding.
fn capsule_sag(m: &Mesh, r: f64, c: D3, len: f64) -> f64 {
    let top = [c[0], c[1], c[2] + len];
    (0..m.faces())
        .map(|f| {
            let v = m.corners(f);
            let n = cross(sub(v[1], v[0]), sub(v[2], v[0]));
            let n = n.map(|x| x / norm(n));
            let zmin = v.iter().map(|p| p[2]).fold(f64::INFINITY, f64::min);
            let from = if zmin >= top[2] - 1.0e-9 { top } else { c };
            r - dot(n, sub(v[0], from)).abs()
        })
        .fold(0.0, f64::max)
        + 1.0e-9
}

/// (viii) A capsule mesh shrunk by `ε` = 2 mm, at `T` = 1 mm and `g_sample = g_min` (`σ` = 0.2
/// mm): `D′` at least `ε`, and at most `ε` plus the sag, `√3 g_min`, `2σ`, `2ρ` and `η_M` (a kept
/// cube's centre is within `(√3/2) g + 2σ + 2ρ` of a capsule's surface in value, and a capsule's
/// field is its distance).
#[test]
fn a_shrunk_capsules_d_prime_lies_between_its_shrink_and_the_bound() {
    let (r, eps, len, t, sigma) = (0.005, 2.0e-3, 0.01, 1.0e-3, 2.0e-4);
    let mesh = capsule_mesh(r - eps, C, len, 8, 32);
    let sag = capsule_sag(&mesh, r - eps, C, len);
    let prox = mesh.prox();
    let h = |q: D3| {
        let z = (q[2] - C[2]).clamp(0.0, len);
        norm([q[0] - C[0], q[1] - C[1], q[2] - C[2] - z]) - r
    };
    let read = |q: [f32; 3]| Value::about(h(d3(q)), sigma);
    let slope = |o: D3| {
        let z = (o[2] - C[2]).clamp(0.0, len);
        Some([o[0] - C[0], o[1] - C[1], o[2] - C[2] - z])
    };
    let start = ([C[0] - r - 1.0e-3, C[1] - r - 1.0e-3, C[2] - r - 1.0e-3], [C[0] + r + 1.0e-3, C[1] + r + 1.0e-3, C[2] + len + r + 1.0e-3]);
    let cover = cover_by(&Field { read: &read, slope: &slope }, &ToModel::identity(), &prox, start, &Options::at(t, 4.0e-3)).unwrap_or_else(|e| panic!("{e}"));
    let kept = || cover.faults.iter().chain(cover.unsettled.iter());
    let rho = kept().map(|k| rounding(k.centre)).fold(0.0, f64::max);
    let eta = kept().map(|k| k.eta).fold(0.0, f64::max);
    let most = eps + sag + 3.0f64.sqrt() * cover.g_min + 2.0 * sigma + 2.0 * rho + eta;
    assert!(cover.d_prime >= eps, "D' {} under the shrink {eps}", cover.d_prime);
    assert!(cover.d_prime <= most, "D' {} over {most} (sag {sag}, g_min {}, rho {rho}, eta {eta})", cover.d_prime, cover.g_min);
    println!("(viii) D' {:.6e} in [{eps:.3e}, {most:.6e}] (sag {sag:.3e}); {} faults, {} unsettled; {:?}", cover.d_prime, cover.faults.len(), cover.unsettled.len(), cover.counts);
}

// ---- (ix) and (x): a person and the seven bodies -----------------------------------------

/// A body built through a recipe: its level 0 and the flesh it was made from.
struct Built {
    lod0: crate::MeshData,
    flesh: Flesh,
    /// The mesher's cell (the build's `cell_m` stat), metres.
    cell: f64,
}

fn style() -> crate::Style {
    crate::Style::parse(r##"{ "style": "t", "palette": { "dark": "#202020" }, "materials": { "skin": { "color": "#c8a08a", "roughness": 0.7 } } }"##).unwrap_or_else(|e| panic!("{e:?}"))
}

/// A recipe of one `body` part whose shape is `shape`, built, with the flesh its shape makes.
fn built(shape: &specula_core::Json) -> Built {
    let text = format!(r#"{{ "name": "body", "lods": [], "parts": [ {{ "name": "flesh", "material": "skin", "shape": {shape} }} ] }}"#);
    let s = style();
    let lib = std::collections::BTreeMap::new();
    let model = crate::build(&text, &crate::BuildParams { library: Some(&lib), ..crate::BuildParams::new(&s) }).unwrap_or_else(|e| panic!("{e:?}"));
    let cell = model.extras.stats.iter().find_map(|(_, j)| j.get("cell_m").and_then(|c| c.as_f64())).unwrap_or_else(|| panic!("no cell_m stat"));
    let (flesh, _) = crate::recipe::body_flesh(shape).unwrap_or_else(|e| panic!("{e:?}"));
    Built { lod0: model.lods[0].clone(), flesh, cell }
}

/// The median man or woman.
fn person(sex: specula_corpus::Sex) -> Built {
    let body = specula_corpus::Body::typical(sex);
    let man = crate::homo::Homo::new(&body, &crate::homo::SHAPING);
    built(&man.recipe(crate::homo::resolution_for(&body)))
}

/// How a body of test (x) is made.
type MakeBody = fn() -> Built;

/// One of the five test bodies (`tests/bodies/*.json`): its first part's shape.
fn test_body(text: &str) -> Built {
    let json = specula_core::Json::parse(text).unwrap_or_else(|e| panic!("{e:?}"));
    let shape = json.get("parts").and_then(|p| p.as_array()).and_then(|p| p.first()).and_then(|p| p.get("shape")).unwrap_or_else(|| panic!("no shape"));
    built(shape)
}

/// (ix) One person's cover counted: the median man at `lods[0]`, `T` = 2 mm, under the slack, from
/// start cubes of about four of the level's cells: the readings spent (kept, freed, parents,
/// brackets) and the time, reported and not held (it says whether a person fits under the ceiling
/// before 8a.6 commits to a `T`). Ignored: minutes in release. Run alone:
/// `cargo test -p specula-model --release --lib nervus::tegmen::tests::the_median_mans_cover_counted -- --ignored --nocapture`.
#[test]
#[ignore = "one person's cover: minutes in release, run by hand (build item 8a.3, test (ix))"]
fn the_median_mans_cover_counted() {
    let m = person(specula_corpus::Sex::Male);
    let prox = Proximus::new(&m.lod0.positions, &m.lod0.indices).unwrap_or_else(|e| panic!("{}", e.code()));
    let opts = Options::at(2.0e-3, 4.0 * m.cell);
    #[allow(clippy::disallowed_methods, reason = "reported, not held: the time is measured outside every result")]
    let start = std::time::Instant::now();
    let got = cover(&m.flesh, &ToModel::identity(), &prox, &opts);
    #[allow(clippy::disallowed_methods, reason = "reported, not held")]
    let took = start.elapsed();
    match got {
        Ok(c) => println!(
            "(ix) the median man, lods[0] {} triangles, cell {:.4e} m; T {} g0 {:.4e} g_min {:.4e}; roots {:?}; D' {:.6e}; clean {} (extent {:.4e} m2), faults {}, unsettled {}; {:?}; readings {}; took {:.1} s",
            m.lod0.indices.len() / 3,
            m.cell,
            c.t,
            c.g0,
            c.g_min,
            c.roots,
            c.d_prime,
            c.clean.count,
            c.clean.extent,
            c.faults.len(),
            c.unsettled.len(),
            c.counts,
            c.counts.readings(),
            took.as_secs_f64()
        ),
        Err(e) => println!("(ix) refused after {:.1} s: {e}; {e:?}", took.as_secs_f64()),
    }
}

/// (x) A regression check of `B₀` (`reach_box(0)`, proved given B): every certified point of `Z`
/// the sampler finds on the seven bodies' `lods[0]` lies inside it (both ends of each bracket's
/// segment, so the segment and its crossing). `T` = 2 mm under the slack. Ignored: a person's cover
/// each. Run alone:
/// `cargo test -p specula-model --release --lib nervus::tegmen::tests::the_seven_bodies_samples_lie_in_their_start_box -- --ignored --nocapture`.
#[test]
#[ignore = "seven bodies' covers: minutes in release, run by hand (build item 8a.3, test (x))"]
fn the_seven_bodies_samples_lie_in_their_start_box() {
    let bodies: [(&str, MakeBody); 7] = [
        ("median man", || person(specula_corpus::Sex::Male)),
        ("median woman", || person(specula_corpus::Sex::Female)),
        ("biped", || test_body(include_str!("../../../tests/bodies/biped.json"))),
        ("quadruped", || test_body(include_str!("../../../tests/bodies/quadruped.json"))),
        ("serpent", || test_body(include_str!("../../../tests/bodies/serpent.json"))),
        ("forked", || test_body(include_str!("../../../tests/bodies/forked.json"))),
        ("pelvis_legs", || test_body(include_str!("../../../tests/bodies/pelvis_legs.json"))),
    ];
    for (name, make) in bodies {
        let b = make();
        let (lo, hi) = b.flesh.reach_box(0.0).unwrap_or_else(|| panic!("{name}: no box"));
        let prox = Proximus::new(&b.lod0.positions, &b.lod0.indices).unwrap_or_else(|e| panic!("{name}: {}", e.code()));
        // A person passes section 5's ceiling at T = 2 mm (test (ix)): this check reads the samples,
        // not the cost, so its ceiling is raised.
        let opts = Options { most_readings: 1_000_000_000, ..Options::at(2.0e-3, 4.0 * b.cell) };
        let c = cover(&b.flesh, &ToModel::identity(), &prox, &opts).unwrap_or_else(|e| panic!("{name}: {e}"));
        let mut samples = 0usize;
        for k in c.faults.iter().chain(c.unsettled.iter()) {
            if let Some(s) = k.sample {
                samples += 1;
                for e in s.ends {
                    assert!((0..3).all(|i| lo[i] <= e[i] && e[i] <= hi[i]), "{name}: a sample's end {e:?} lies outside B0 {lo:?} to {hi:?}");
                }
            }
        }
        println!("(x) {name}: {samples} samples inside B0; faults {}, unsettled {}, D' {:.4e}; {:?}", c.faults.len(), c.unsettled.len(), c.d_prime, c.counts);
    }
}

// ---- rev-tegmen/1 fixes: M1 (fault place & cube-scale cap), M2 (list ceilings),
//      m3 (direct cover()), m4 (four rounding terms) -----------------------------------------

/// M1: every reported fault is placed at its bracketed point (`k.place == s.middle`), its bracket
/// stays under the cube-scale cap (`√3 g + 2σ + ρ`), and its middle lies within the cube widened
/// by its reach. A cube that holds no point of `Z` (whose nearest surface point lies past `g/2`
/// along an axis, so the cube is not freed yet does not intersect `Z`) is not marked a fault even
/// though a bracket from its centre finds the nearby surface outside the cube.
#[test]
fn faults_are_placed_at_their_bracketed_point_within_the_cube_scale() {
    let (r, t, sigma) = (0.005, 1.0e-3, 2.0e-4);
    let mesh = ball_mesh(r + 2.0e-3, C, 16, 32);
    let prox = mesh.prox();
    let read = |q: [f32; 3]| Value::about(ball_h(C, r, q) + sigma, sigma);
    let slope = |o: D3| Some(sub(o, C));
    let cover = cover_by(&Field { read: &read, slope: &slope }, &ToModel::identity(), &prox, about(C, r + 3.0e-3), &Options::at(t, 4.0e-3)).unwrap_or_else(|e| panic!("{e}"));
    assert!(!cover.faults.is_empty());
    for k in &cover.faults {
        let s = k.sample.unwrap_or_else(|| unreachable!("a fault has a sample"));
        assert_eq!(k.place, s.middle, "fault place must be sample.middle");
        let half = up(HALF_ROOT3 * k.side, 3);
        let width = (k.value.hi - k.value.lo).max(0.0);
        let cube_cap = up(up(2.0 * half + width, 1) + rounding(k.centre), 1);
        assert!(s.bracket.reach() < cube_cap, "bracket reach {} >= cube cap {cube_cap}", s.bracket.reach());
        let limit = up(k.side / 2.0 + s.reach, 1);
        for c in 0..3 {
            assert!((k.place[c] - k.centre[c]).abs() <= limit, "fault place {:?} outside cube {:?} (side {}, reach {})", k.place, k.centre, k.side, s.reach);
        }
    }
    // A single cube whose centre sits 0.18 mm from a plane Z along +x (side g = 0.25 mm, so
    // g/2 = 0.125 mm < 0.18 mm < (√3/2) g = 0.2165 mm): not freed by Lemma C (ii), and a bracket
    // at e = 0.25 mm crosses Z at x = 0.18 mm outside the cube (|m_x - o_x| ≈ 0.18 > 0.125 + reach).
    // It must not be marked a fault of this cube; it stays unsettled.
    let g = 1.0 / ((1u64 << 12) as f64); // 2^-12 ≈ 0.2441 mm, g/2 ≈ 0.1221 mm, half ≈ 0.2114 mm
    let o = [0.0; 3];
    let lo = o.map(|x| x - g / 2.0);
    let hi = o.map(|x| x + g / 2.0);
    let plane_x = 1.8e-4; // strictly between g/2 (0.1221 mm) and half (0.2114 mm)
    let read_plane = |q: [f32; 3]| Value::about(f64::from(q[0]) - plane_x, SIGMA_FINE);
    let slope_x = |_: D3| Some([1.0, 0.0, 0.0]);
    let w = 0.05f32;
    let far_x = 0.01f32;
    let far_mesh = Mesh { pos: vec![[far_x, -w, -w], [far_x, w, -w], [far_x, w, w], [far_x, -w, w]], idx: vec![0, 1, 2, 0, 2, 3] };
    let far_prox = far_mesh.prox();
    let opts = Options { t: 1.0e-3, g_min: g, g0: g, g_sample: g, ..Options::at(1.0e-3, g) };
    let outside = cover_by(&Field { read: &read_plane, slope: &slope_x }, &ToModel::identity(), &far_prox, (lo, hi), &opts).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(outside.counts.faults, 0, "cube holding no Z must not be marked a fault: {:?}", outside.faults);
    assert_eq!(outside.counts.unsettled, 1, "cube must remain unsettled: {:?}", outside.counts);
}

/// M2: hard ceilings on `clean_cubes`, `faults` and `unsettled` list lengths, worst-first order,
/// exact omitted and per-level counts, bit-identical `D′`, and refusal of invalid `g_sample` and
/// `most_listed`.
#[test]
fn kept_cube_lists_obey_hard_ceilings_and_keep_worst_first() {
    let (r, t, sigma) = (0.01, 1.0e-3, 2.0e-4);
    let mesh = capped_ball(r, C, 12, 24, 4);
    let prox = mesh.prox();
    let read = |q: [f32; 3]| Value::about(ball_h(C, r, q) + sigma, sigma);
    let slope = |o: D3| Some(sub(o, C));
    let field = Field { read: &read, slope: &slope };
    let b0 = about(C, r + 2.0e-3);
    let full = cover_by(&field, &ToModel::identity(), &prox, b0, &Options { list_clean: true, most_listed: MAX_LISTED, ..Options::at(t, 4.0e-3) }).unwrap_or_else(|e| panic!("{e}"));
    let capped = cover_by(&field, &ToModel::identity(), &prox, b0, &Options { list_clean: true, most_listed: 8, ..Options::at(t, 4.0e-3) }).unwrap_or_else(|e| panic!("{e}"));
    assert!(full.counts.clean > 8 && full.counts.faults > 8 && full.counts.unsettled > 8, "case must exceed ceiling on all three lists: {:?}", full.counts);
    assert_eq!(capped.clean_cubes.len(), 8);
    assert_eq!(capped.faults.len(), 8);
    assert_eq!(capped.unsettled.len(), 8);
    assert_eq!(capped.clean_cubes.len() as u64 + capped.clean_omitted, capped.counts.clean);
    assert_eq!(capped.faults.len() as u64 + capped.faults_omitted, capped.counts.faults);
    assert_eq!(capped.unsettled.len() as u64 + capped.unsettled_omitted, capped.counts.unsettled);
    assert_eq!(capped.d_prime, full.d_prime, "list ceiling must not move D'");
    assert_eq!(capped.counts, full.counts);
    assert_eq!(capped.by_level, full.by_level);
    assert_eq!(capped.by_level.iter().map(|l| l.clean).sum::<u64>(), capped.counts.clean);
    assert_eq!(capped.by_level.iter().map(|l| l.faults).sum::<u64>(), capped.counts.faults);
    assert_eq!(capped.by_level.iter().map(|l| l.unsettled).sum::<u64>(), capped.counts.unsettled);
    assert_eq!(capped.faults, full.faults[..8], "capped faults must keep the exact 8 worst");
    assert_eq!(capped.unsettled, full.unsettled[..8], "capped unsettled must keep the exact 8 worst");
    assert_eq!(capped.clean_cubes, full.clean_cubes[..8], "capped clean must keep the exact 8 worst");
    assert!(capped.faults.windows(2).all(|w| w[0].sample.unwrap().lower >= w[1].sample.unwrap().lower));
    // Zero listing still computes exact counts and D'.
    let zero = cover_by(&field, &ToModel::identity(), &prox, b0, &Options { list_clean: true, most_listed: 0, ..Options::at(t, 4.0e-3) }).unwrap_or_else(|e| panic!("{e}"));
    assert!(zero.clean_cubes.is_empty() && zero.faults.is_empty() && zero.unsettled.is_empty());
    assert_eq!(zero.d_prime, full.d_prime);
    assert_eq!((zero.clean_omitted, zero.faults_omitted, zero.unsettled_omitted), (full.counts.clean, full.counts.faults, full.counts.unsettled));
    // Refusals: g_sample < g_min and most_listed > MAX_LISTED.
    let base = Options::at(t, 4.0e-3);
    assert_eq!(Lattice::of(b0.0, b0.1, &Options { g_sample: 0.0, ..base }).unwrap_err().code(), "option");
    assert_eq!(Lattice::of(b0.0, b0.1, &Options { g_sample: base.g_min * 0.5, ..base }).unwrap_err().code(), "option");
    assert_eq!(Lattice::of(b0.0, b0.1, &Options { most_listed: MAX_LISTED + 1, ..base }).unwrap_err().code(), "option");
}

/// m4 (1/4): `ρ(o)` in the free test (`visit`). At `o ≈ [600, 600, 600]`, `fl₃₂(o)` rounds down
/// on all three axes by `3 · 2⁻¹⁷` m (`3.96e-5` m along the cube diagonal), pushing `|H(fl₃₂(o))|`
/// past `(√3/2) g + σ` even though `Z` cuts strictly inside the cube near its `(+,+,+)` corner.
/// Dropping `ρ(o)` frees the cube and drops `D′` to 0.
#[test]
fn free_test_holds_centre_f32_rounding_at_far_coordinates() {
    let g = 1.0 / ((1u64 << 12) as f64); // 2^-12
    let p17 = 1.0 / ((1u64 << 17) as f64);
    let o = [600.0 + 3.0 * p17; 3];
    assert_eq!(f32s(o), [600.0f32; 3], "centre must round down to 600 on all axes");
    let half = up(HALF_ROOT3 * g, 3);
    let inv_r3 = 1.0 / 3.0f64.sqrt();
    let n_dir = [inv_r3; 3];
    // Plane Z at distance `half - 1e-5` from `o` along `n_dir`: strictly inside the cube.
    let read = |q: [f32; 3]| Value::about(dot(sub(d3(q), o), n_dir) - (half - 1.0e-5), 1.0e-6);
    let slope = |_: D3| Some(n_dir);
    let mx = (600.0 + 0.01) as f32;
    let mesh = Mesh { pos: vec![[mx, 599.9, 599.9], [mx, 600.1, 599.9], [mx, 600.1, 600.1], [mx, 599.9, 600.1]], idx: vec![0, 1, 2, 0, 2, 3] };
    let prox = mesh.prox();
    let lo = o.map(|x| x - g / 2.0);
    let hi = o.map(|x| x + g / 2.0);
    let opts = Options { t: 1.0e-3, g_min: g, g0: g, g_sample: g, ..Options::at(1.0e-3, g) };
    let c = cover_by(&Field { read: &read, slope: &slope }, &ToModel::identity(), &prox, (lo, hi), &opts).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(c.counts.freed, 0, "cube holding Z must not be freed by f32 centre rounding");
    assert!(c.d_prime >= 9.0e-3, "D' {} must bound the surface 10 mm from the mesh", c.d_prime);
}

/// m4 (2/4): `ρ_ends` (`bracket.ends`) in `reach` (`sampled`). At `o = [600 + 3·2⁻¹⁶, 2⁻¹⁴, 0]`,
/// every `f32` bracket end along `+Y` rounds `x` up by `+2⁻¹⁶ ≈ 15.3 µm` toward a vertical mesh
/// plane, while bisection along `y` shrinks `w/2` to ~1 nm. Dropping `ρ_ends` puts `s.lower`
/// above `dist(z*, M)` by ~15 µm.
#[test]
fn sampler_reach_holds_bracket_ends_rounding_at_far_coordinates() {
    let g = 1.0 / ((1u64 << 12) as f64); // 2^-12
    let p14 = 1.0 / ((1u64 << 14) as f64);
    let p16 = 1.0 / ((1u64 << 16) as f64);
    let o = [600.0 + 3.0 * p16, p14, 0.0];
    let x_end = f64::from(o[0] as f32);
    assert!((x_end - o[0] - p16).abs() < 1.0e-12, "x must round up by 2^-16: {x_end} vs {}", o[0]);
    let mx = (x_end + 2.0e-3) as f32;
    let mesh = Mesh { pos: vec![[mx, -0.1, -0.1], [mx, 0.1, -0.1], [mx, 0.1, 0.1], [mx, -0.1, 0.1]], idx: vec![0, 1, 2, 0, 2, 3] };
    let prox = mesh.prox();
    let read = |q: [f32; 3]| Value::about(f64::from(q[1]), 1.0e-9);
    let slope = |_: D3| Some([0.0, 1.0, 0.0]);
    let lo = o.map(|x| x - g / 2.0);
    let hi = o.map(|x| x + g / 2.0);
    let opts = Options { t: 1.0e-3, g_min: g, g0: g, g_sample: g, ..Options::at(1.0e-3, g) };
    let c = cover_by(&Field { read: &read, slope: &slope }, &ToModel::identity(), &prox, (lo, hi), &opts).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(c.faults.len(), 1, "expected 1 fault: {:?}", c.counts);
    let s = c.faults[0].sample.unwrap();
    assert_eq!(s.ends[0][0], s.ends[1][0]);
    let z_star = [f64::from(s.ends[0][0]), 0.0, 0.0];
    let hi_dist = prox.nearest(z_star).unwrap_or_else(|e| panic!("{}", e.code())).hi;
    assert!(s.lower <= hi_dist, "lower {} exceeds true distance {hi_dist} at z* {z_star:?}", s.lower);
}

/// m4 (3/4): `ρ_A` (`a.apply_rounding(x)`) in `nearest`. With `A = I + [2²³, 0, 0]` and
/// `o = [2⁻³⁰, 0, 0]` on `Z: x = 2⁻³⁰`, `A o` in `f64` rounds `2²³ + 2⁻³⁰` down to `2²³` (on the
/// mesh plane `x = 2²³`), so `n.distance == 0` and `n.eta ≈ 5e-18`, while `s_max (√3/2) g` at
/// `g = 2⁻³³` is ~9 times smaller than the true distance `2⁻³⁰`. Dropping `ρ_A` puts `D′ < 2⁻³⁰`.
#[test]
fn cube_bound_holds_transform_apply_rounding() {
    let g = 1.0 / ((1u64 << 33) as f64); // 2^-33 = 128 * QUANTUM
    let p30 = 1.0 / ((1u64 << 30) as f64);
    let o = [p30, 0.0, 0.0];
    let tx = 8_388_608.0f32; // 2^23, within Proximus::MOST_COORDINATE (2^24)
    let a = ToModel::of(&crate::math3::Affine { cols: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], t: [tx, 0.0, 0.0] }).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(a.apply(o)[0], f64::from(tx), "2^23 + 2^-30 must round to 2^23 in f64");
    let w = 1.0f32 / 1024.0;
    let mesh = Mesh { pos: vec![[tx, -w, -w], [tx, w, -w], [tx, w, w], [tx, -w, w]], idx: vec![0, 1, 2, 0, 2, 3] };
    let prox = mesh.prox();
    let read = |q: [f32; 3]| Value::about(f64::from(q[0]) - p30, 1.0e-13);
    let slope = |_: D3| Some([1.0, 0.0, 0.0]);
    let lo = o.map(|x| x - g / 2.0);
    let hi = o.map(|x| x + g / 2.0);
    let opts = Options { t: 1.0e-6, g_min: g, g0: g, g_sample: g, ..Options::at(1.0e-6, g) };
    let c = cover_by(&Field { read: &read, slope: &slope }, &a, &prox, (lo, hi), &opts).unwrap_or_else(|e| panic!("{e}"));
    assert!(c.d_prime >= p30, "D' {} under true dist(A o, M) = {p30}", c.d_prime);
}

/// m4 (4/4): `η_M` in `u(Q)` (`visit`), independent of `ρ_A` (`A = I`, so `ρ_A == 0`). A triangle
/// with edge `[-2²³, 0, 0] → [0, 0, 0]` read at `o = [2⁻³⁰, 0, 0]` rounds `f = o - a` to `2²³`,
/// giving `n.distance == 0` while the true distance is `2⁻³⁰` and `s_max (√3/2) g` at `g = 2⁻³³`
/// is ~9 times smaller. Dropping `η_M` from `u(Q)` puts `D′ < 2⁻³⁰`.
#[test]
fn cube_bound_holds_nearest_mesh_eta() {
    let g = 1.0 / ((1u64 << 33) as f64); // 2^-33 = 128 * QUANTUM
    let p30 = 1.0 / ((1u64 << 30) as f64);
    let o = [p30, 0.0, 0.0];
    let mesh = Mesh { pos: vec![[-8_388_608.0, 0.0, 0.0], [0.0, 0.0, 0.0], [-8_388_608.0, 1.0, 0.0]], idx: vec![0, 1, 2] };
    let prox = mesh.prox();
    let n = prox.nearest(o).unwrap_or_else(|e| panic!("{}", e.code()));
    assert_eq!(n.distance, 0.0, "clamped edge must read 0 by f64 cancellation");
    assert!(n.eta > p30, "n.eta {} must cover the cancellation {p30}", n.eta);
    let read = |q: [f32; 3]| Value::about(f64::from(q[0]) - p30, 1.0e-13);
    let slope = |_: D3| Some([1.0, 0.0, 0.0]);
    let lo = o.map(|x| x - g / 2.0);
    let hi = o.map(|x| x + g / 2.0);
    let opts = Options { t: 1.0e-6, g_min: g, g0: g, g_sample: g, ..Options::at(1.0e-6, g) };
    let c = cover_by(&Field { read: &read, slope: &slope }, &ToModel::identity(), &prox, (lo, hi), &opts).unwrap_or_else(|e| panic!("{e}"));
    assert!(c.d_prime >= p30, "D' {} under true dist(o, M) = {p30}", c.d_prime);
}

/// m3: fast non-ignored test calling public [`cover`] directly on a one-bone capsule [`Flesh`]
/// at `T = 5 mm`, holding its wiring (`reach_box(0)`, `vinculum::side`, `Flesh::normal_at`),
/// `D′ ≥` the mesh's sag on a coarse mesh, and every sample inside `B₀` on a shrunk mesh.
#[test]
fn public_cover_runs_on_a_one_bone_capsule_flesh_with_samples_inside_reach_box() {
    let (r, len) = (0.015f32, 0.02f32);
    let bone = crate::caro::Bone { head: [0.0; 3], tail: [0.0, 0.0, len], side: None, square: 2.0, sections: vec![[0.0, r, r], [1.0, r, r]], forms: Vec::new() };
    let flesh = Flesh::new(&[bone], &[], 0.0, 0.01).unwrap_or_else(|e| panic!("capsule flesh: {e}"));
    let (lo, hi) = flesh.reach_box(0.0).unwrap_or_else(|| panic!("no reach_box"));
    // Coarse mesh on the surface: D' >= sag and <= T = 5 mm.
    let coarse = capsule_mesh(f64::from(r), [0.0; 3], f64::from(len), 4, 8);
    let sag_pt = {
        let (sp, cp) = dmath::sin_cos_f64(std::f64::consts::PI / 8.0);
        [f64::from(r) * cp, f64::from(r) * sp, f64::from(len) * 0.5]
    };
    let coarse_prox = coarse.prox();
    let truth_sag = coarse_prox.nearest_by_every_face(sag_pt).unwrap_or_else(|e| panic!("{}", e.code())).lo;
    assert!(truth_sag > 1.0e-3, "coarse capsule sag {truth_sag}");
    let opts = Options::at(5.0e-3, 0.02);
    let clean = cover(&flesh, &ToModel::identity(), &coarse_prox, &opts).unwrap_or_else(|e| panic!("{e}"));
    assert!(clean.d_prime >= truth_sag, "D' {} under sag {truth_sag}", clean.d_prime);
    assert!(clean.d_prime <= 5.0e-3, "D' {} over T", clean.d_prime);
    assert!(clean.clean.count > 0 && clean.counts.faults == 0);
    // Shrunk mesh (7 mm off): produces faults via cover(); every bracket's certified-inside end
    // (where H <= 0) lies inside reach_box(0), and every sample's middle lies within its reach of B0.
    let shrunk = capsule_mesh(f64::from(r) - 7.0e-3, [0.0; 3], f64::from(len), 4, 8);
    let shrunk_prox = shrunk.prox();
    let c = cover(&flesh, &ToModel::identity(), &shrunk_prox, &opts).unwrap_or_else(|e| panic!("{e}"));
    assert!(c.d_prime >= 7.0e-3, "D' {} under 7 mm shrink", c.d_prime);
    assert!(c.counts.faults > 0 && !c.faults.is_empty());
    let mut checked = 0usize;
    for k in c.faults.iter().chain(c.unsettled.iter()) {
        if let Some(s) = k.sample {
            checked += 1;
            let inside = s.ends.into_iter().find(|&e| super::super::vinculum::side(&flesh, e).side() == super::super::vinculum::Sided::Inside).expect("a bracket has an inside end");
            assert!((0..3).all(|i| lo[i] <= inside[i] && inside[i] <= hi[i]), "inside end {inside:?} outside reach_box {lo:?}..{hi:?}");
            assert!((0..3).all(|i| f64::from(lo[i]) - s.reach <= s.middle[i] && s.middle[i] <= f64::from(hi[i]) + s.reach), "sample middle {:?} more than reach {} outside reach_box {lo:?}..{hi:?}", s.middle, s.reach);
        }
    }
    assert!(checked > 0);
}
