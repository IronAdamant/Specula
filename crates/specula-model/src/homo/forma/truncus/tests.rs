//! The trunk's address, cut, frame, axis, landmarks and stage: their tests and the probe.

#![allow(clippy::disallowed_methods, reason = "test harness")]

use std::collections::BTreeSet;
use std::sync::OnceLock;

use specula_core::hash::StableHasher;
use specula_corpus::{Body, Sex};

use super::super::{build, build_staged_with, build_with_trunk, caelatura, subdivided_body, BodyStyleOverrides, BuiltBody, HeadLandmarks, MorphedSkeleton, Relief, BONE_FOREARM_L, BONE_FOREARM_R, BONE_HAND_L, BONE_HAND_R};
use super::*;
use crate::homo::{self, Homo};

const PI: f64 = std::f64::consts::PI;

static TRACE: specula_core::trace::Subsystem = specula_core::trace::Subsystem::new("forma_truncus_test");

macro_rules! log_line {
    () => {};
    ($($arg:tt)*) => {{
        let line = format!($($arg)*);
        specula_core::trace_event!(&TRACE, Info, "truncus.report", line = line.as_str());
    }};
}

/// The bodies the lane reads: the typical man and woman, and a lean man and woman (the typical
/// stature at a mass index of 20 and 19), as the relief's probe takes them.
fn four_bodies() -> Vec<(&'static str, Body)> {
    let lean = |sex: Sex, bmi: f64| {
        let st = Body::typical(sex).stature();
        let [lo, hi] = Body::weights(sex, st);
        Body::new(sex, st, (bmi * st * st).clamp(lo, hi)).expect("lean body")
    };
    vec![
        ("man", Body::typical(Sex::Male)),
        ("woman", Body::typical(Sex::Female)),
        ("lean man", lean(Sex::Male, 20.0)),
        ("lean woman", lean(Sex::Female, 19.0)),
    ]
}

/// A hash of everything a body's buffers hold: positions, triangles, joints, weights, UVs.
fn body_hash(b: &BuiltBody) -> u64 {
    let mut h = StableHasher::new();
    for p in &b.body.positions {
        for v in p {
            h.write_u32(v.to_bits());
        }
    }
    for t in &b.body.tris {
        for &i in t {
            h.write_u32(i);
        }
    }
    for j in &b.body_joints {
        h.write_bytes(j);
    }
    for w in &b.body_weights {
        h.write_bytes(w);
    }
    for t in &b.body_tri_uvs {
        for uv in t {
            h.write_u32(uv[0].to_bits());
            h.write_u32(uv[1].to_bits());
        }
    }
    h.finish()
}

/// The four bodies' hashes at levels 1 and 2, taken at `b6861de4` (the relief lane's tip, with
/// this module not yet in the build's path) by `the_four_bodies_hashes_printed`.
const BASE_HASHES: [(&str, u32, u64); 8] = [
    ("man", 1, 0xdfa1a23c3e1d9eb3),
    ("man", 2, 0xf9ea7fc8e277f0bf),
    ("woman", 1, 0x0ff8eb6f0291fd73),
    ("woman", 2, 0x20d0581f37df469e),
    ("lean man", 1, 0xcbe43cc2a48cfc80),
    ("lean man", 2, 0x79a80fa5fe32d12d),
    ("lean woman", 1, 0xeb38bb7d9b6e717f),
    ("lean woman", 2, 0x8da4a1fafa730417),
];

#[test]
#[ignore = "prints the four bodies' hashes, to pin them"]
fn the_four_bodies_hashes_printed() {
    for (label, body) in four_bodies() {
        let man = Homo::new(&body, &homo::SHAPING);
        for level in [1u32, 2] {
            let b = build(&man, level).expect("body");
            log_line!("HASH {label} L{level} 0x{:016x} verts {}", body_hash(&b), b.body.positions.len());
        }
    }
}

/// With the stage off (`build_staged_with(..., None)`), the four bodies are bit-for-bit identical
/// to `TrunkFunction::Present`, and the default `build()` applies `TracedTrunk` cleanly (identical
/// to `build_with_trunk(..., Surface(&TracedTrunk::of(&man)))`, 0 non-star cuts, 0 unread, closed
/// manifold mesh with positive signed volume).
#[test]
fn with_the_stage_off_the_four_bodies_are_bit_for_bit_the_bases() {
    let bodies = four_bodies();
    let style = BodyStyleOverrides::default();
    for &(label, level, _) in &BASE_HASHES {
        let body = &bodies.iter().find(|b| b.0 == label).expect("body").1;
        let man = Homo::new(body, &homo::SHAPING);
        let lm = HeadLandmarks::of_overrides(&man, &style.head_style.face).expect("landmarks");
        let (off, _) = build_staged_with(&man, lm, level, &style, Relief::On, None).expect("stage off");
        let (present, _) = build_with_trunk(&man, level, &style, TrunkFunction::Present).expect("present");
        assert_eq!(body_hash(&off), body_hash(&present), "{label} L{level}: Present must match stage-off bit-for-bit");

        let default_built = build(&man, level).expect("default build");
        let traced = TracedTrunk::of(&man).expect("traced trunk");
        let (explicit_traced, st) = build_with_trunk(&man, level, &style, TrunkFunction::Surface(&traced)).expect("traced build");
        assert_eq!(body_hash(&default_built), body_hash(&explicit_traced), "{label} L{level}: default build must match TracedTrunk bit-for-bit");
        assert_eq!(st.not_star, 0, "{label} L{level}: non-star cuts");
        assert_eq!(st.unread, 0, "{label} L{level}: unread vertices");
        assert!(st.moved > 0, "{label} L{level}: TracedTrunk must move vertices");
        let mut edges = std::collections::BTreeMap::<(u32, u32), usize>::new();
        for &[a, b, c] in &default_built.body.tris {
            for (u, v) in [(a, b), (b, c), (c, a)] {
                let key = if u < v { (u, v) } else { (v, u) };
                *edges.entry(key).or_insert(0) += 1;
            }
        }
        let open_edges = edges.values().filter(|&&n| n != 2).count();
        assert_eq!(open_edges, 0, "{label} L{level}: open/non-manifold edges");
        let vol6: f64 = default_built.body.tris.iter().map(|&[a, b, c]| {
            let p = |i: u32| default_built.body.positions[i as usize].map(f64::from);
            let (pa, pb, pc) = (p(a), p(b), p(c));
            pa[0] * (pb[1] * pc[2] - pb[2] * pc[1])
                + pa[1] * (pb[2] * pc[0] - pb[0] * pc[2])
                + pa[2] * (pb[0] * pc[1] - pb[1] * pc[0])
        }).sum();
        assert!(vol6 > 0.0, "{label} L{level}: signed volume {}", vol6 / 6.0);
    }
}

/// The figure the stage reads, built as `build_staged_with` builds it up to the stage.
struct Fig {
    mesh: BodyQuadMesh,
    cage: TrunkCage,
    sk: MorphedSkeleton,
}

fn figure(man: &Homo, level: u32) -> Fig {
    let style = BodyStyleOverrides::default();
    let lm = HeadLandmarks::of_overrides(man, &style.head_style.face).expect("landmarks");
    let sd = subdivided_body(man, lm, level, &style).expect("subdivided body");
    let mut mesh = sd.mesh;
    caelatura::apply(&mut mesh, &sd.places, level);
    for v in &mut mesh.verts {
        if v.pos[1] < 0.0 {
            v.pos[1] = 0.0;
        }
    }
    Fig { mesh, cage: sd.trunk, sk: sd.sk }
}

fn positions(mesh: &BodyQuadMesh) -> Vec<D3> {
    mesh.verts.iter().map(|v| v.pos).collect()
}

fn marks_of(man: &Homo, f: &Fig, level: u32) -> TrunkLandmarks {
    let pos = positions(&f.mesh);
    let tris = triangles(&f.mesh);
    let mut frames = Frames::new(Sections::new(&pos, &tris));
    let rs = rings(&f.mesh, &f.cage, level).expect("rings");
    let nbrs = neighbours(pos.len(), &tris);
    let arm = arm_ring(&f.mesh, &f.cage, level).expect("arm ring");
    let arm_r = arm_ring_r(&f.mesh, &f.cage, level).expect("arm ring r");
    let arms: Vec<usize> = arm.iter().chain(&arm_r).copied().collect();
    landmarks(man, &f.sk, &f.cage.heights, &mut frames, &pos, &rs, &nbrs, &arm, &arms).expect("landmarks").0
}

fn sub3(a: D3, b: D3) -> D3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn norm3(a: D3) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

fn cross3(a: D3, b: D3) -> D3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn dot3(a: D3, b: D3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The angle between two vectors, degrees.
fn angle_between(a: D3, b: D3) -> f64 {
    norm3(cross3(a, b)).atan2(dot3(a, b)).to_degrees()
}

// -------------------------------------------------------------------------------------------------
// 1. The rings

#[test]
fn every_ring_is_closed_holds_the_midline_front_and_back_and_no_vertex_is_in_two() {
    for (label, body) in four_bodies() {
        let man = Homo::new(&body, &homo::SHAPING);
        for level in [1u32, 2] {
            let f = figure(&man, level);
            let rings = rings(&f.mesh, &f.cage, level).expect("rings");
            let n = 1usize << level;
            let (_, nbrs) = f.mesh.one_rings();
            let mut owner = vec![usize::MAX; f.mesh.verts.len()];
            for (ri, ring) in rings.iter().enumerate() {
                let m = ring.ids.len();
                assert_eq!(m, ROUND * n, "{label} L{level} ring {ri}: {m} vertices");
                for i in 0..m {
                    let (a, b) = (ring.ids[i], ring.ids[(i + 1) % m]);
                    assert!(nbrs[a].contains(&b), "{label} L{level} ring {ri}: {a} and {b} share no edge (not closed)");
                }
                let mids: Vec<usize> = (0..m).filter(|&i| f.mesh.verts[ring.ids[i]].on_midline).collect();
                assert_eq!(mids, vec![0, m / 2], "{label} L{level} ring {ri}: the midline's vertices at {mids:?}");
                let (front, back) = (f.mesh.verts[ring.ids[0]].pos, f.mesh.verts[ring.ids[m / 2]].pos);
                assert!(front[2] > back[2], "{label} L{level} ring {ri}: the front's midline is not before the back's");
                for &v in &ring.ids {
                    assert_eq!(owner[v], usize::MAX, "{label} L{level}: vertex {v} in rings {} and {ri}", owner[v]);
                    owner[v] = ri;
                }
            }
            assert_eq!(rings.len(), 7 * n - 1, "{label} L{level}: rings");
            log_line!("RINGS {label} L{level}: {} rings of {} vertices ({} trunk vertices)", rings.len(), ROUND * n, rings.len() * ROUND * n);
        }
    }
}

// -------------------------------------------------------------------------------------------------
// 2. The cut

/// A closed tube of the loop's points round, from `y0` to `y1`: the loop at each end, joined by
/// quads split into triangles, each end capped by a fan to its middle.
fn tube(loop_pts: &[[f64; 2]], y0: f64, y1: f64) -> (Vec<D3>, Vec<[usize; 3]>) {
    let n = loop_pts.len();
    let mut pos: Vec<D3> = Vec::new();
    for &y in &[y0, y1] {
        for p in loop_pts {
            pos.push([p[0], y, p[1]]);
        }
    }
    let mid = loop_pts.iter().fold([0.0, 0.0], |m, p| [m[0] + p[0] / n as f64, m[1] + p[1] / n as f64]);
    pos.push([mid[0], y0, mid[1]]);
    pos.push([mid[0], y1, mid[1]]);
    let mut tris = Vec::new();
    for i in 0..n {
        let j = (i + 1) % n;
        tris.push([i, j, n + j]);
        tris.push([i, n + j, n + i]);
        tris.push([2 * n, j, i]);
        tris.push([2 * n + 1, n + i, n + j]);
    }
    (pos, tris)
}

/// A superellipse `|x / b|^p + |(z - 0.07) / d|^p = 1`, `n` points from the front toward +x.
fn superellipse(b: f64, d: f64, p: f64, n: usize) -> Vec<[f64; 2]> {
    (0..n)
        .map(|i| {
            let t = 2.0 * PI * i as f64 / n as f64;
            let (s, c) = (t.sin(), t.cos());
            let pw = |v: f64| v.signum() * v.abs().powf(2.0 / p);
            [b * pw(s), 0.07 + d * pw(c)]
        })
        .collect()
}

#[test]
fn the_ellipses_perimeter_is_its_series_value() {
    // A circle; and the ellipse of half-axes 2 and 1: 9.688448220547675 (8 E(3/4), to 16 places).
    assert!((ellipse_perimeter(0.3, 0.3) - 2.0 * PI * 0.3).abs() < 1e-15);
    assert!((ellipse_perimeter(2.0, 1.0) - 9.688_448_220_547_675).abs() < 1e-12, "{}", ellipse_perimeter(2.0, 1.0));
    assert!((ellipse_perimeter(1.0, 2.0) - ellipse_perimeter(2.0, 1.0)).abs() < 1e-15);
}

#[test]
fn a_tubes_cut_reads_its_box_and_fullness() {
    // An elliptical tube reads 1.0000; superellipses of 2.71 and 3.40 in the survey's men's waist
    // and hip boxes (326 x 238 and 346 x 246 mm) read 1.0537 and 1.0895 (the text's review,
    // `rev-mend-trace/1`, D1).
    for (b, d, p, want) in [(0.163, 0.119, 2.0, 1.0), (0.163, 0.119, 2.71, 1.0537), (0.173, 0.123, 3.40, 1.0895)] {
        let (pos, tris) = tube(&superellipse(b, d, p, 4096), -0.2, 0.5);
        let (l, s) = trunk_section(&pos, &tris, 0.1).expect("the tube's loop");
        assert!(l.closed && l.pts.len() >= 4096, "the loop: {} points, closed {}", l.pts.len(), l.closed);
        assert!((s.b - b).abs() < 1e-9 && (s.d - d).abs() < 1e-9 && (s.zc - 0.07).abs() < 1e-9, "box {s:?}");
        assert!((s.fullness - want).abs() < 0.001, "exponent {p}: fullness {:.5}, wanted {want}", s.fullness);
        log_line!("CUT exponent {p}: b {:.4} d {:.4} tape {:.5} fullness {:.5}", s.b, s.d, s.tape, s.fullness);
    }
}

#[test]
fn a_narrow_groove_leaves_the_tape_as_it_was() {
    let plain = superellipse(0.15, 0.11, 2.5, 720);
    // A groove 8 mm deep and three points wide down the back's midline.
    let mut grooved = plain.clone();
    for k in [359usize, 360, 361] {
        let w = if k == 360 { 1.0 } else { 0.5 };
        grooved[k][1] += 0.008 * w;
    }
    let (p0, t0) = tube(&plain, 0.0, 1.0);
    let (p1, t1) = tube(&grooved, 0.0, 1.0);
    let (l0, s0) = trunk_section(&p0, &t0, 0.4).expect("plain");
    let (l1, s1) = trunk_section(&p1, &t1, 0.4).expect("grooved");
    assert!(perimeter(&l1.pts) > perimeter(&l0.pts) + 0.003, "the groove lengthens the loop itself: {} against {}", perimeter(&l1.pts), perimeter(&l0.pts));
    // The hull steps over the groove on a chord where the plain loop turns over four points: a
    // few hundredths of a micrometre.
    assert!((s1.tape - s0.tape).abs() < 1e-6, "tape {} against {}", s1.tape, s0.tape);
}

#[test]
fn the_cut_takes_the_loop_across_the_midline_and_leaves_an_arm_out() {
    let (mut pos, mut tris) = tube(&superellipse(0.15, 0.10, 2.0, 360), 0.0, 1.0);
    let arm: Vec<[f64; 2]> = superellipse(0.04, 0.04, 2.0, 90).into_iter().map(|p| [p[0] + 0.25, p[1]]).collect();
    let (pa, ta) = tube(&arm, 0.0, 1.0);
    let off = pos.len();
    pos.extend(pa);
    tris.extend(ta.into_iter().map(|t| t.map(|i| i + off)));
    assert_eq!(cut_loops(&pos, &tris, 0.5).len(), 2);
    let (_, s) = trunk_section(&pos, &tris, 0.5).expect("trunk");
    assert!((s.b - 0.15).abs() < 1e-9, "{s:?}");
}

#[test]
fn the_cut_is_of_the_built_bodys_own_triangles() {
    let man = Homo::new(&Body::typical(Sex::Male), &homo::SHAPING);
    let style = BodyStyleOverrides::default();
    for level in [1u32, 2] {
        let f = figure(&man, level);
        let (pre_trunk, _) = build_with_trunk(&man, level, &style, TrunkFunction::Present).expect("pre-trunk body");
        let built = build(&man, level).expect("body");
        let ours: Vec<[u32; 3]> = triangles(&f.mesh).iter().map(|t| t.map(|i| i as u32)).collect();
        assert_eq!(ours, pre_trunk.body.tris, "level {level}");
        assert_eq!(ours.len(), built.body.tris.len(), "level {level}: default trunk stage keeps triangle count");
        let worst = f.mesh.verts.iter().zip(&pre_trunk.body.positions).map(|(v, p)| (0..3).map(|k| (v.pos[k] - f64::from(p[k])).abs()).fold(0.0, f64::max)).fold(0.0, f64::max);
        assert!(worst < 1e-6, "level {level}: the figure lies {worst} m from the pre-trunk body");
    }
}

// -------------------------------------------------------------------------------------------------
// 2a. The index of the triangles by height (step 1)

/// A vertex exactly on the plane counts as above: a triangle whose top vertex lies on it is in
/// the cut (its piece ends at that vertex), one whose bottom vertex lies on it is not.
#[test]
fn a_vertex_on_the_plane_counts_as_above_in_the_index() {
    // Triangle 0 rises from y 0 to two vertices at y 1; triangle 1 rises from y 1 to y 2.
    let pos: Vec<D3> = vec![[0.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 1.0], [1.0, 2.0, 0.0], [0.0, 2.0, 1.0]];
    let tris = vec![[0, 1, 2], [1, 3, 2], [3, 4, 2]];
    let sec = Sections::new(&pos, &tris);
    assert_eq!(sec.spanning(1.0).collect::<Vec<_>>(), vec![0], "at y 1: only the triangle whose top vertices lie on the plane");
    assert_eq!(sec.spanning(0.0).count(), 0, "at y 0: the bottom vertex on the plane counts as above");
    assert_eq!(sec.spanning(0.5).collect::<Vec<_>>(), vec![0]);
    assert_eq!(sec.spanning(1.5).collect::<Vec<_>>(), vec![1, 2]);
    assert_eq!(sec.spanning(2.0).collect::<Vec<_>>(), vec![1, 2], "at y 2: the top vertices on the plane");
    for y in [0.0, 0.5, 1.0, 1.5, 2.0, 2.5] {
        assert_eq!(sec.loops(y), cut_loops(&pos, &tris, y), "y {y}");
    }
    // The piece of triangle 0 at y 1 runs between its two top vertices themselves.
    let l = sec.loops(1.0);
    assert_eq!(l.len(), 1);
    assert_eq!(l[0].pts, vec![[1.0, 0.0], [0.0, 1.0]]);
}

/// The indexed cut is the full cut to the bit (the same loops, the same points in the same order)
/// at 200 heights on each of the four bodies and both levels: 100 at vertices' own heights, 100
/// evenly up the figure.
#[test]
fn the_indexed_cut_is_the_full_cut_to_the_bit_at_200_heights() {
    for (label, body) in four_bodies() {
        let man = Homo::new(&body, &homo::SHAPING);
        for level in [1u32, 2] {
            let f = figure(&man, level);
            let pos = positions(&f.mesh);
            let tris = triangles(&f.mesh);
            let sec = Sections::new(&pos, &tris);
            let (floor, s) = floor_and_stature(&pos);
            let mut ys: Vec<f64> = (0..100).map(|i| pos[i * pos.len() / 100 + 7][1]).collect();
            ys.extend((0..100).map(|i| floor + s * (i as f64 + 0.5) / 100.0));
            let mut loops = 0;
            for &y in &ys {
                let (a, b) = (sec.loops(y), cut_loops(&pos, &tris, y));
                assert_eq!(a, b, "{label} L{level} at y {y}");
                loops += a.len();
            }
            log_line!("INDEX {label} L{level}: {} heights, {loops} loops, each the full cut's to the bit", ys.len());
        }
    }
}

// -------------------------------------------------------------------------------------------------
// 2b. The level frame (step 2)

/// How many times the ray at `theta` crosses the closed loop `q` (crossings nearer than 1e-9 are
/// one), as the looking tool counts them.
fn crossings(q: &[[f64; 2]], theta: f64) -> usize {
    let u = [theta.sin(), theta.cos()];
    let n = q.len();
    let mut ts: Vec<f64> = Vec::new();
    for i in 0..n {
        let (a, b) = (q[i], q[(i + 1) % n]);
        let e = [b[0] - a[0], b[1] - a[1]];
        let den = u[0] * e[1] - u[1] * e[0];
        if den.abs() < 1e-15 {
            continue;
        }
        let t = (a[0] * e[1] - a[1] * e[0]) / den;
        let s = (a[0] * u[1] - a[1] * u[0]) / den;
        if t > 1e-9 && (-1e-9..=1.0 + 1e-9).contains(&s) {
            ts.push(t);
        }
    }
    ts.sort_by(f64::total_cmp);
    ts.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
    ts.len()
}

/// The rays' own test: through every point of the loop and midway between neighbouring angles,
/// each crosses the loop once.
fn rays_once(q: &[[f64; 2]]) -> bool {
    let mut a: Vec<f64> = q.iter().map(|&p| angle(p)).collect();
    a.sort_by(f64::total_cmp);
    a.dedup();
    let n = a.len();
    let mut rays = a.clone();
    for i in 0..n {
        let next = if i + 1 < n { a[i + 1] } else { a[0] + 2.0 * PI };
        rays.push(0.5 * (a[i] + next));
    }
    rays.iter().all(|&t| crossings(q, t) == 1)
}

fn frame_of_tube(pts: &[[f64; 2]]) -> Level {
    let (pos, tris) = tube(pts, 0.0, 1.0);
    let sec = Sections::new(&pos, &tris);
    Level::at(&sec, 0.4).expect("frame")
}

#[test]
fn the_frame_of_an_ellipse_reads_one_everywhere() {
    let (b, d, n) = (0.15, 0.10, 720);
    let f = frame_of_tube(&superellipse(b, d, 2.0, n));
    assert!((f.b - b).abs() < 1e-12 && (f.d - d).abs() < 1e-12 && (f.zc - 0.07).abs() < 1e-12, "box {} {} {}", f.b, f.d, f.zc);
    // The middle in x is the midline: the point (0, zc) is the place (0, 0).
    assert_eq!(f.place(0.0, f.zc), [0.0, 0.0]);
    assert!(f.star && rays_once(&f.q));
    let chord = (PI / n as f64).cos();
    for k in 0..360 {
        let t = (k as f64 + 0.25) * PI / 180.0;
        let (r, h, dl) = (f.outline(t).expect("R_p"), f.hull_at(t).expect("H_p"), f.inside(t).expect("delta_p"));
        assert!(r <= 1.0 + 1e-12 && r >= chord - 1e-12, "R_p({t}) {r}");
        assert!((h - r).abs() < 1e-12 && dl < 1e-12, "H_p {h} R_p {r}");
    }
    // At each loop point its own angle reads its own radius.
    for p in &f.q {
        let r = (p[0] * p[0] + p[1] * p[1]).sqrt();
        assert!((f.outline(angle(*p)).expect("R_p") - r).abs() < 1e-12);
    }
    assert!((unit_length(b, d, 0.0) - d).abs() < 1e-15 && (unit_length(b, d, 0.5 * PI) - b).abs() < 1e-15);
    assert!((unit_length(b, d, 0.25 * PI) - (0.5 * (b * b + d * d)).sqrt()).abs() < 1e-15);
}

#[test]
fn the_frame_of_a_superellipse_reads_its_own_radius_at_its_points() {
    let f = frame_of_tube(&superellipse(0.17, 0.12, 4.0, 1440));
    assert!(f.star && rays_once(&f.q));
    let mut worst: f64 = 0.0;
    for p in &f.q {
        let t = angle(*p);
        let r = (p[0] * p[0] + p[1] * p[1]).sqrt();
        worst = worst.max((f.outline(t).expect("R_p") - r).abs());
        // Convex: the hull is the loop.
        assert!(f.inside(t).expect("delta_p") < 1e-9, "delta_p at {t}");
    }
    // At 45 degrees a superellipse of exponent 4 reaches 2^(1/4) of a circle's radius in its box.
    let r45 = f.outline(0.25 * PI).expect("R_p");
    assert!((r45 - 2f64.sqrt() * 2f64.powf(-0.25)).abs() < 1e-5, "R_p(45 deg) {r45}");
    assert!(worst < 1e-12, "{worst}");
}

#[test]
fn a_groove_lies_inside_the_hull_by_its_depth_in_millimetres() {
    let (b, d) = (0.15, 0.11);
    let mut pts = superellipse(b, d, 2.0, 720);
    // A groove 8 mm deep down the back's midline (z rises into the body there), five points wide.
    for (k, w) in [(358usize, 0.25), (359, 0.75), (360, 1.0), (361, 0.75), (362, 0.25)] {
        pts[k][1] += 0.008 * w;
    }
    let f = frame_of_tube(&pts);
    let depth = f.inside(PI).expect("delta_p") * unit_length(f.b, f.d, PI);
    log_line!("GROOVE: delta_p at the back's midline {:.4} mm (the groove 8 mm deep); star-shaped {}", depth * 1e3, f.star);
    // The hull bridges the groove on a chord 3.5 points wide: it sags about 0.05 mm under the
    // ellipse, and the box's back moves in by as much.
    assert!((depth - 0.008).abs() < 0.0002, "{depth}");
    assert!(f.inside(0.5 * PI).expect("delta_p") < 1e-9 && f.inside(0.0).expect("delta_p") < 1e-9);
    assert!(f.star && rays_once(&f.q));
}

/// Two lobes and a neck, the box's middle below the neck and outside the loop.
fn lobes() -> Vec<[f64; 2]> {
    let (c, r, top, bot): (f64, f64, f64, f64) = (0.08, 0.06, 0.055, 0.04);
    // The right lobe (centre (c, 0), angles from +z toward +x about it), from where the neck's top
    // meets it, round its outside, to where the neck's bottom meets it.
    let (from, to) = (-(top / r).acos(), 2.0 * PI - (bot / r).acos());
    let right: Vec<[f64; 2]> = (0..=180).map(|i| from + (to - from) * i as f64 / 180.0).map(|a| [c + r * a.sin(), r * a.cos()]).collect();
    let mut out = vec![[0.0, top]];
    out.extend(right.iter().copied());
    out.push([0.0, bot]);
    // The left lobe, its mirror, from the neck's bottom round to its top.
    out.extend(right.iter().rev().map(|p| [-p[0], p[1]]));
    out
}

#[test]
fn two_lobes_and_a_neck_with_the_middle_outside_are_not_star_shaped() {
    let pts = lobes();
    let f = frame_of_tube(&pts);
    // The middle (0, zc) lies below the neck, outside the loop: rays downward meet nothing. The
    // box's middle is the circles' middle height, 0, to within the sag of one sample's step of
    // arc (the 181 samples need not fall on a circle's top or bottom): the step is
    // (2 pi - acos(40/60) - acos(55/60)) / 180 = 0.0326 rad, its sag r (1 - cos(step / 2)) = 8.0e-6 m,
    // so each end of the box lies within 8.0e-6 of +-r and the middle within half of that.
    // (Measured: zc = -9.94e-7. The first form asked 1e-9, as if a sample fell on each.)
    let step = (2.0 * PI - (0.04f64 / 0.06).acos() - (0.055f64 / 0.06).acos()) / 180.0;
    let sag = 0.06 * (1.0 - (0.5 * step).cos());
    assert!(f.zc.abs() <= 0.5 * sag + 1e-15 && f.zc < 0.04, "zc {}, the sag {sag}", f.zc);
    assert_eq!(crossings(&f.q, PI), 0);
    assert!(crossings(&f.q, 0.0) >= 2);
    assert!(!f.star && !rays_once(&f.q));
    log_line!("LOBES: star-shaped {} (rays {}); R_p at 180 deg {:?}", f.star, rays_once(&f.q), f.outline(PI));
}

/// A point repeated in a row (as a cut at a vertex's own height holds that vertex, once for each
/// edge running down from it) is one point to the star test: the loop is the same curve.
#[test]
fn a_point_repeated_in_a_row_is_one_point_to_the_star_test() {
    let circle: Vec<[f64; 2]> = (0..72).map(|i| 2.0 * PI * i as f64 / 72.0).map(|t| [0.9 * t.sin(), 0.9 * t.cos()]).collect();
    assert!(star_shaped(&circle));
    for (at, copies) in [(0usize, 1usize), (10, 2), (71, 3)] {
        let mut q = circle.clone();
        for _ in 0..copies {
            q.insert(at, circle[at]);
        }
        assert!(star_shaped(&q), "the point {at} repeated {copies} times");
        assert!(rays_once(&q));
    }
    // A copy one unit in the last place off, as the crossing's rounding leaves it, whose edge
    // turns the wrong way by 1e-17.
    let mut q = circle.clone();
    let p = circle[9];
    q.insert(10, [p[0], f64::from_bits(p[1].to_bits() + 1)]);
    // The loop turns with cross2 < 0 (sin(t - t') between neighbours); the copy's edge has
    // x * 1 ulp > 0 at the point 9 (x = z = 0.9 sin 45 deg, both above 0).
    assert!(cross2(q[8], q[9]) < 0.0 && cross2(q[9], q[10]) > 0.0);
    assert!(star_shaped(&q), "a copy one unit in the last place off");
    // Three copies of one point are no loop.
    assert!(!star_shaped(&[[1.0, 0.0], [1.0, 0.0], [1.0, 0.0]]));
    // On the mean man: the cuts at the heights of taken vertices hold a vertex twice in a row,
    // and every one above y_s and below the upper fade's start is star-shaped.
    let man = Homo::new(&Body::typical(Sex::Male), &homo::SHAPING);
    let (_, before, _, st) = staged(&man, 1, TrunkFunction::Present, Weighting::Fades);
    let m = st.stats.landmarks;
    let sec = Sections::new(&before, &st.tris);
    let (mut repeated, mut looked) = (0, 0);
    for l in st.laid.iter().filter(|l| l.y > m.star_from && l.y < m.upper_fade) {
        let lv = Level::at(&sec, l.y).expect("frame");
        looked += 1;
        if (0..lv.q.len()).any(|i| lv.q[i] == lv.q[(i + 1) % lv.q.len()]) {
            repeated += 1;
        }
        assert!(lv.star, "vertex {} at {:.2} mm: its cut not star-shaped", l.vid, l.y * 1e3);
    }
    log_line!("REPEATED man L1: of {looked} cuts at taken vertices' heights, {repeated} hold a point twice in a row; every one star-shaped");
    assert!(repeated > 0);
}

/// The frame's star test against the rays' own on the four bodies' cuts from the crotch up 30 mm.
#[test]
fn the_star_test_is_the_rays_test_on_the_bodies_cuts() {
    for (label, body) in four_bodies() {
        let man = Homo::new(&body, &homo::SHAPING);
        let f = figure(&man, 1);
        let pos = positions(&f.mesh);
        let tris = triangles(&f.mesh);
        let sec = Sections::new(&pos, &tris);
        let m = marks_of(&man, &f, 1);
        let (mut yes, mut no) = (0, 0);
        for k in 0..60 {
            let y = m.crotch + 0.0005 * k as f64;
            let Some(l) = Level::at(&sec, y) else { continue };
            assert_eq!(l.star, l.closed && rays_once(&l.q), "{label} at {:.2} mm over the crotch", (y - m.crotch) * 1e3);
            if l.star {
                yes += 1;
            } else {
                no += 1;
            }
        }
        log_line!("STAR {label} L1: of 60 cuts from the crotch up, {yes} star-shaped, {no} not");
    }
}

// -------------------------------------------------------------------------------------------------
// 3. The body's axis

/// A box from `lo` to `hi`, as triangles.
fn boxed(pos: &mut Vec<D3>, tris: &mut Vec<[usize; 3]>, lo: D3, hi: D3) {
    let o = pos.len();
    for k in 0..8 {
        pos.push([if k & 1 == 0 { lo[0] } else { hi[0] }, if k & 2 == 0 { lo[1] } else { hi[1] }, if k & 4 == 0 { lo[2] } else { hi[2] }]);
    }
    for f in [[0, 1, 3, 2], [4, 6, 7, 5], [0, 4, 5, 1], [2, 3, 7, 6], [0, 2, 6, 4], [1, 5, 7, 3]] {
        tris.push([o + f[0], o + f[1], o + f[2]]);
        tris.push([o + f[0], o + f[2], o + f[3]]);
    }
}

#[test]
fn the_axis_runs_from_the_ankles_middle_to_the_heads() {
    // Two legs from the floor to 0.5 m, together front to back from -0.04 to 0.14 (middle 0.05);
    // a head from 0.85 to 1.0 m, from 0.12 to 0.32 (middle 0.22). Stature 1.0 m.
    let (mut pos, mut tris) = (Vec::new(), Vec::new());
    boxed(&mut pos, &mut tris, [-0.15, 0.0, -0.02], [-0.05, 0.5, 0.14]);
    boxed(&mut pos, &mut tris, [0.05, 0.0, -0.04], [0.15, 0.5, 0.10]);
    boxed(&mut pos, &mut tris, [-0.1, 0.85, 0.12], [0.1, 1.0, 0.32]);
    let a = body_axis(&pos, &tris).expect("axis");
    assert!((a.stature - 1.0).abs() < 1e-12);
    assert!((a.ankles[1] - 0.05).abs() < 1e-12 && (a.head[1] - 0.22).abs() < 1e-12, "{a:?}");
    let want = 0.05 + (0.5 - 0.08) * (0.22 - 0.05) / (0.93 - 0.08);
    assert!((a.z_at(0.5) - want).abs() < 1e-12, "{} against {want}", a.z_at(0.5));
}

// -------------------------------------------------------------------------------------------------
// 4. The landmarks (step 3)

fn marks_lines(label: &str, level: u32, m: &TrunkLandmarks) -> String {
    let s = m.stature;
    let mm = |y: f64| format!("{:.1} mm ({:.4})", y * 1e3, y / s);
    let r = m.region_lengths();
    format!(
        "MARKS {label} L{level}: crotch {} y_s {} seat {} navel {} waist {} chest {} armpit {}; upper fade from {}\nMARKS {label} L{level}: y_s - crotch {:.2} mm; regions crotch-seat {:.1} mm, seat-waist {:.1} mm, waist-armpit {:.1} mm; waist unfloored {} floor {:?}; the cage's crotch {} (tool - cage {:.2} mm), armpit row {} (tool - row {:.2} mm), the arm ring's lowest {}",
        mm(m.crotch),
        mm(m.star_from),
        mm(m.seat),
        mm(m.navel),
        mm(m.waist),
        mm(m.chest),
        mm(m.armpit),
        mm(m.upper_fade),
        (m.star_from - m.crotch) * 1e3,
        r[0] * 1e3,
        r[1] * 1e3,
        r[2] * 1e3,
        mm(m.waist_unfloored),
        m.waist_floor,
        mm(m.crotch_cage),
        (m.crotch - m.crotch_cage) * 1e3,
        mm(m.armpit_cage),
        (m.armpit - m.armpit_cage) * 1e3,
        mm(m.arm_ring_low),
    )
}

#[test]
fn the_four_bodies_landmarks_are_the_tools_ends_and_the_cages_rows_in_order() {
    for (label, body) in four_bodies() {
        let man = Homo::new(&body, &homo::SHAPING);
        let f = figure(&man, 1);
        let m = marks_of(&man, &f, 1);
        log_line!("{}", marks_lines(label, 1, &m));
        assert!(m.in_order(), "{label}: {m:?}");
        let h = f.cage.heights;
        assert_eq!([m.seat, m.navel, m.chest, m.crotch_cage, m.armpit_cage], [h.seat, h.navel, h.chest, h.crotch, h.armpit]);
        let pos = positions(&f.mesh);
        let tris = triangles(&f.mesh);
        let (floor, s) = floor_and_stature(&pos);
        assert_eq!((m.crotch, m.armpit), anchors(&Sections::new(&pos, &tris), floor, s).expect("anchors"));
        // The waist is the rib's and the crest's mean, through the rows' own `posed_y`/`trunk_y`,
        // its upper floor under the armpit found by the tool's rule.
        let at = |n: &str| f.sk.trunk_y(body.dimension(n).expect("dimension") / 1000.0 - man.drop);
        assert_eq!(m.waist_unfloored, 0.5 * (at("tenth_rib_height") + at("iliocristale_height")));
        let (lo, hi) = (h.navel + WAIST_OVER_NAVEL * h.s_h, m.armpit - WAIST_UNDER_ARMPIT * h.s_h);
        assert_eq!(m.waist, m.waist_unfloored.clamp(lo, hi));
    }
}

#[test]
fn the_landmarks_keep_their_order_at_the_corpus_limits() {
    // `homo::LIMIT_BODIES`: the bodies `homo_bodies` builds at the corpus's limits.
    for l in &homo::LIMIT_BODIES {
        let body = l.body().unwrap_or_else(|e| panic!("{}: {e}", l.name));
        let man = Homo::new(&body, &homo::SHAPING);
        let f = figure(&man, 1);
        let m = marks_of(&man, &f, 1);
        log_line!("{}", marks_lines(l.name, 1, &m));
        assert!(m.in_order(), "{}: {m:?}", l.name);
        assert!(m.region_lengths().iter().all(|&r| r >= 0.010), "{}: regions {:?}", l.name, m.region_lengths());
    }
}

#[test]
fn landmarks_out_of_order_are_not_in_order() {
    let man = Homo::new(&Body::typical(Sex::Male), &homo::SHAPING);
    let f = figure(&man, 1);
    let good = marks_of(&man, &f, 1);
    assert!(good.in_order());
    for bad in [
        TrunkLandmarks { seat: good.crotch - 0.001, ..good },
        TrunkLandmarks { star_from: good.crotch - 0.001, ..good },
        TrunkLandmarks { star_from: good.seat, ..good },
        TrunkLandmarks { waist: good.navel, ..good },
        TrunkLandmarks { armpit: good.waist - 0.001, ..good },
        TrunkLandmarks { navel: good.waist + 0.001, ..good },
        TrunkLandmarks { chest: good.armpit + 0.001, ..good },
        TrunkLandmarks { upper_fade: good.chest - 0.001, ..good },
        TrunkLandmarks { upper_fade: good.armpit, ..good },
    ] {
        assert!(!bad.in_order(), "{bad:?}");
    }
}

/// One body at one level in [`TOOL`]: its label, the level, the crotch and the armpit (shares of
/// stature) and the axis at two stations (`[h, zc_axis]`).
type ToolRow = (&'static str, u32, f64, f64, [[f64; 2]; 2]);

/// The looking tool's anchors (crotch and armpit, shares of the figure's stature to 4 places)
/// and its body's axis read at two stations (`h`, and the box's middle less the axis there,
/// `zc_axis`, both shares of stature to 5 places), matching `tabula form-board --trace --ours
/// male|female --subdiv 1|2` on the four bodies (`man`, `woman`, `lean man`, `lean woman`).
const TOOL: [ToolRow; 8] = [
    ("man", 1, 0.4820, 0.7592, [[0.48905, -0.00430], [0.74706, 0.00406]]),
    ("man", 2, 0.4825, 0.7598, [[0.48957, -0.00425], [0.74787, 0.00432]]),
    ("woman", 1, 0.4807, 0.7642, [[0.49052, -0.00365], [0.75497, -0.00170]]),
    ("woman", 2, 0.4812, 0.7645, [[0.49111, -0.00355], [0.75507, -0.00117]]),
    ("lean man", 1, 0.4873, 0.7640, [[0.49502, -0.00450], [0.75408, 0.00080]]),
    ("lean man", 2, 0.4878, 0.7636, [[0.49544, -0.00438], [0.75381, 0.00113]]),
    ("lean woman", 1, 0.4841, 0.7665, [[0.49295, -0.00416], [0.75749, -0.00226]]),
    ("lean woman", 2, 0.4846, 0.7657, [[0.49356, -0.00408], [0.75701, -0.00161]]),
];

/// The same thing twice (2.2, the fit, step 6, 5d): the stage's crotch, armpit and axis on the
/// four bodies against the tool's own numbers, within 0.5 mm.
#[test]
fn the_crotch_armpit_and_axis_are_the_tools_on_the_four_bodies() {
    let bodies = four_bodies();
    for &(label, level, crotch, armpit, stations) in &TOOL {
        let body = &bodies.iter().find(|b| b.0 == label).expect("body").1;
        let man = Homo::new(body, &homo::SHAPING);
        let f = figure(&man, level);
        let pos = positions(&f.mesh);
        let tris = triangles(&f.mesh);
        let sec = Sections::new(&pos, &tris);
        let (floor, s) = floor_and_stature(&pos);
        let (c, a) = anchors(&sec, floor, s).expect("anchors");
        let (dc, da) = (c - (floor + crotch * s), a - (floor + armpit * s));
        let axis = body_axis(&pos, &tris).expect("axis");
        let mut dz: f64 = 0.0;
        for [h, zc_axis] in stations {
            let y = floor + h * s;
            let (_, sec) = trunk_section(&pos, &tris, y).expect("the station's cut");
            dz = dz.max((axis.z_at(y) - (sec.zc - zc_axis * s)).abs());
        }
        log_line!("TWICE {label} L{level}: crotch {:.2} mm (ours - tool {:+.3} mm), armpit {:.2} mm ({:+.3} mm), axis at two stations within {:.3} mm", c * 1e3, dc * 1e3, a * 1e3, da * 1e3, dz * 1e3);
        assert!(dc.abs() < 0.0005 && da.abs() < 0.0005 && dz < 0.0005, "{label} L{level}: crotch {dc}, armpit {da}, axis {dz}");
    }
}

/// `y_s` (2.2, the fit, step 1a; ruling 6x(a)): every cut 0.5 mm apart and every taken vertex's
/// own height strictly above `y_s` up to the seat is star-shaped, the cut at `y_s` is not (unless
/// it is the crotch), and `y_s - y_crotch` lies under a third of the way from the crotch to the
/// seat on the four bodies; its worst share over the corpus's limit bodies is printed.
#[test]
fn y_s_lies_under_a_third_of_the_way_to_the_seat() {
    let mut over = Vec::new();
    for (label, body) in four_bodies() {
        let man = Homo::new(&body, &homo::SHAPING);
        for level in [1u32, 2] {
            let f = figure(&man, level);
            let pos = positions(&f.mesh);
            let tris = triangles(&f.mesh);
            let rs = rings(&f.mesh, &f.cage, level).expect("rings");
            let nbrs = neighbours(pos.len(), &tris);
            let arm = arm_ring(&f.mesh, &f.cage, level).expect("arm ring");
            let arm_r = arm_ring_r(&f.mesh, &f.cage, level).expect("arm ring r");
            let arms: Vec<usize> = arm.iter().chain(&arm_r).copied().collect();
            let mut frames = Frames::new(Sections::new(&pos, &tris));
            let (m, taken_ids) = landmarks(&man, &f.sk, &f.cage.heights, &mut frames, &pos, &rs, &nbrs, &arm, &arms).expect("landmarks");
            let mut k = 0;
            while m.crotch + STAR_STEP * k as f64 <= m.star_from {
                k += 1;
            }
            let mut star = 0;
            while m.crotch + STAR_STEP * (k as f64) < m.seat {
                let y = m.crotch + STAR_STEP * k as f64;
                assert!(frames.at(y).is_some_and(|l| l.star), "{label} L{level}: the cut {:.2} mm over the crotch, above y_s", (y - m.crotch) * 1e3);
                star += 1;
                k += 1;
            }
            let mut v_checked = 0;
            for &vid in &taken_ids {
                let y = pos[vid][1];
                if y > m.star_from && y < m.seat {
                    assert!(frames.at(y).is_some_and(|l| l.star), "{label} L{level}: taken vertex {vid} at {:.3} mm over the crotch, above y_s", (y - m.crotch) * 1e3);
                    v_checked += 1;
                }
            }
            if m.star_from > m.crotch {
                assert!(!frames.at(m.star_from).is_some_and(|l| l.star), "{label} L{level}: the cut at y_s is star-shaped");
            }
            let share = (m.star_from - m.crotch) / (m.seat - m.crotch);
            log_line!(
                "Y_S {label} L{level}: y_s - crotch {:.3} mm ({:.3} of crotch-seat {:.1} mm); {star} grid cuts and {v_checked} vertex heights above it to the seat, every one star-shaped",
                (m.star_from - m.crotch) * 1e3,
                share,
                (m.seat - m.crotch) * 1e3
            );
            if share >= STAR_MAX_SHARE {
                over.push(format!("{label} L{level}: {:.3} ({:.2} mm of {:.1} mm)", share, (m.star_from - m.crotch) * 1e3, (m.seat - m.crotch) * 1e3));
            }
        }
    }
    let mut worst_limit = (0.0f64, "", 0.0f64, 0.0f64);
    for l in &homo::LIMIT_BODIES {
        let body = l.body().unwrap_or_else(|e| panic!("{}: {e}", l.name));
        let man = Homo::new(&body, &homo::SHAPING);
        let f = figure(&man, 1);
        let m = marks_of(&man, &f, 1);
        let span = m.seat - m.crotch;
        let share = (m.star_from - m.crotch) / span;
        if share > worst_limit.0 {
            worst_limit = (share, l.name, m.star_from - m.crotch, span);
        }
    }
    log_line!(
        "Y_S LIMIT_BODIES worst: {:.3} ({:.2} mm of {:.1} mm) on {}",
        worst_limit.0,
        worst_limit.2 * 1e3,
        worst_limit.3 * 1e3,
        worst_limit.1
    );
    assert!(over.is_empty(), "y_s at or above a third of crotch-to-seat: {over:?}");
}

// -------------------------------------------------------------------------------------------------
// 5. The level frame's angle, the rings as a check, the weights

#[test]
fn theta_is_the_angle_in_the_level_frames_own_box() {
    let (pos, tris) = tube(&superellipse(0.2, 0.1, 2.0, 720), 0.0, 1.0);
    let sec = Sections::new(&pos, &tris);
    let f = Level::at(&sec, 0.5).expect("frame");
    for k in 0..36 {
        let t = (k as f64 + 0.3) * 10.0f64.to_radians();
        let (x, z) = (0.2 * 0.8 * t.sin(), 0.07 + 0.1 * 0.8 * t.cos());
        let q = f.place(x, z);
        assert!((angle(q) - t).abs() < 1e-9, "{t}: {}", angle(q));
        assert!(((q[0] * q[0] + q[1] * q[1]).sqrt() - 0.8).abs() < 1e-9);
    }
}

#[test]
fn the_weights_are_the_fits() {
    let man = Homo::new(&Body::typical(Sex::Male), &homo::SHAPING);
    let f = figure(&man, 1);
    let m = marks_of(&man, &f, 1);
    let top = upper_fade_from(&m);
    let s = m.stature;
    assert_eq!(top, m.chest.max(m.armpit - 0.025 * s).min(m.armpit - 0.012 * s));
    assert!(top >= m.chest.min(m.armpit - 0.012 * s) && top <= m.armpit - 0.012 * s);
    assert_eq!(weight(m.crotch, &m), 0.0);
    assert_eq!(weight(m.star_from, &m), 0.0);
    assert_eq!(weight(0.5 * (m.crotch + m.star_from), &m), 0.0);
    assert!(weight(m.star_from + 1e-4, &m) > 0.0);
    assert_eq!(weight(m.seat, &m), 1.0);
    assert_eq!(weight(m.navel, &m), 1.0);
    assert_eq!(weight(m.chest, &m), 1.0);
    assert!((weight(0.5 * (m.star_from + m.seat), &m) - 0.5).abs() < 1e-12);
    assert_eq!(weight(m.waist, &m), 1.0);
    assert_eq!(weight(top, &m), 1.0);
    assert!((weight(0.5 * (top + m.armpit), &m) - 0.5).abs() < 1e-12);
    assert_eq!(weight(m.armpit, &m), 0.0);
    assert_eq!(weight(m.armpit + 0.01, &m), 0.0);
    // Where the text's numbers put it (5d): at the chest's row on the mean man (his chest row is
    // more than 0.025 of stature under his armpit), and higher on the mean woman.
    log_line!("FADE man: upper fade from {:.1} mm, the chest's row {:.1} mm, armpit {:.1} mm", top * 1e3, m.chest * 1e3, m.armpit * 1e3);
}

// -------------------------------------------------------------------------------------------------
// 6. Which vertices (step 4)

/// What the stage read for a body at a level, on a surface.
fn staged(man: &Homo, level: u32, f: TrunkFunction<'_>, w: Weighting) -> (Fig, Vec<D3>, Vec<D3>, Staged) {
    let fig = figure(man, level);
    let before = positions(&fig.mesh);
    let mut mesh = fig.mesh.clone();
    let st = stage_with(&mut mesh, &fig.cage, man, &fig.sk, level, f, w).expect("stage");
    let after = positions(&mesh);
    (fig, before, after, st)
}

#[test]
fn the_taken_vertices_reach_the_seams_and_no_arm() {
    for (label, body) in four_bodies() {
        let man = Homo::new(&body, &homo::SHAPING);
        for level in [1u32, 2] {
            let (fig, before, _, st) = staged(&man, level, TrunkFunction::Present, Weighting::Fades);
            let m = st.stats.landmarks;
            let c = st.stats.counts;
            let taken: BTreeSet<usize> = st.laid.iter().map(|l| l.vid).collect();
            log_line!(
                "TAKEN {label} L{level}: taken {}; off the closed rings {}; on the legs' seam row {}; on the chest's row {}; of the legs {}; of the arm's root {}; other {}",
                c.taken, c.off_rings, c.seam_row, c.chest_row, c.legs, c.arm_root, c.other
            );
            let between = |v: usize| m.crotch < before[v][1] && before[v][1] < m.armpit;
            // No hand, no forearm.
            for &v in &taken {
                assert!(before[v][0].abs() <= 0.30 * m.stature, "{label} L{level}: vertex {v} {:.0} mm from the midline", before[v][0].abs() * 1e3);
                let w = &fig.mesh.verts[v].weights;
                let top = (0..w.len()).fold(0, |b, i| if w[i] > w[b] { i } else { b }) as u8;
                assert!(![BONE_FOREARM_L, BONE_FOREARM_R, BONE_HAND_L, BONE_HAND_R].contains(&top), "{label} L{level}: vertex {v} is a forearm's or a hand's");
                assert!(between(v));
            }
            // Every vertex of every closed ring, of the legs' seam row, of the chest's row and of
            // each arm's first ring that lies between the levels.
            let seam = row_loop(&fig.mesh, &fig.cage, 0, level).expect("seam");
            let chest = row_loop(&fig.mesh, &fig.cage, CAGE_ROWS - 1, level).expect("chest");
            let arm = arm_ring(&fig.mesh, &fig.cage, level).expect("arm");
            let arm_r = arm_ring_r(&fig.mesh, &fig.cage, level).expect("arm r");
            for (what, ids) in [("a ring", st.rings.iter().flat_map(|r| r.ids.iter().copied()).collect::<Vec<_>>()), ("the seam row", seam), ("the chest's row", chest), ("the left arm's root", arm), ("the right arm's root", arm_r)] {
                let missed: Vec<usize> = ids.iter().copied().filter(|&v| between(v) && !taken.contains(&v)).collect();
                assert!(missed.is_empty(), "{label} L{level}: vertices of {what} between the levels not taken: {missed:?}");
            }
            assert!(c.seam_row > 0 && c.chest_row > 0 && c.arm_root > 0 && c.legs > 0, "{label} L{level}: {c:?}");
        }
    }
}

// -------------------------------------------------------------------------------------------------
// 7. The function's side: the present moves nothing (step 5)

#[test]
fn laid_on_the_present_with_every_weight_at_one_nothing_moves_to_the_bit() {
    for (label, body) in four_bodies() {
        let man = Homo::new(&body, &homo::SHAPING);
        for level in [1u32, 2] {
            let (_, before, after, st) = staged(&man, level, TrunkFunction::Present, Weighting::One);
            assert_eq!(before, after, "{label} L{level}");
            assert!(st.laid.iter().filter(|l| l.w == 1.0).count() + st.stats.unread == st.laid.len());
            // The count of taken vertices with a weight above 0 whose cut is not star-shaped, taken
            // again here by the rays' own test (not by the stage's `star_shaped`): with every
            // weight at 1 the cuts from the crotch to y_s are in it, and they are not star-shaped.
            let sec = Sections::new(&before, &st.tris);
            let recount = st.laid.iter().filter(|l| l.w > 0.0 && !Level::at(&sec, l.y).is_some_and(|lv| lv.closed && rays_once(&lv.q))).count();
            log_line!("PRESENT {label} L{level}: {} vertices laid at weight 1, {} unread; nothing moved; not star-shaped {} (by the rays {recount})", st.stats.moved, st.stats.unread, st.stats.not_star);
            assert_eq!(st.stats.not_star, recount, "{label} L{level}");
            assert!(recount > 0, "{label} L{level}: no cut under y_s was taken");
        }
    }
}

/// A vertex inside the outline keeps its share of the radius (2.2, the fit, step 1a, "the move"):
/// on a made tube whose loop has a groove (so the hull and the outline differ), a lone vertex at
/// half the outline's radius, laid on the shifted ellipse with the present inside kept and on the
/// plain shifted ellipse, lands at half the target's radius on its own ray of the target box.
#[test]
fn a_vertex_inside_the_outline_keeps_its_share_of_the_radius() {
    let mut pts = superellipse(0.15, 0.11, 2.6, 720);
    for (k, w) in [(358usize, 0.25), (359, 0.75), (360, 1.0), (361, 0.75), (362, 0.25)] {
        pts[k][1] += 0.008 * w;
    }
    let (mut pos, tris) = tube(&pts, 0.0, 1.0);
    let y = 0.4;
    let sec0 = Sections::new(&pos, &tris);
    let lv = Level::at(&sec0, y).expect("frame");
    // Lone vertices at angles in the groove (180 deg), beside it and on a side, at half the
    // outline's radius; and one on the outline itself.
    let mut lone = Vec::new();
    for (deg, share) in [(180.0f64, 0.5), (179.9, 0.5), (100.0, 0.5), (33.0, 0.25), (33.0, 1.0)] {
        let t = deg.to_radians();
        let r = share * lv.outline(t).expect("R_p");
        pos.push([lv.b * r * t.sin(), y, lv.zc + lv.d * r * t.cos()]);
        lone.push((pos.len() - 1, t, share));
    }
    let taken: Vec<usize> = lone.iter().map(|l| l.0).collect();
    let on_midline = vec![false; pos.len()];
    let man = Homo::new(&Body::typical(Sex::Male), &homo::SHAPING);
    let marks = marks_of(&man, &figure(&man, 1), 1);
    for f in [TrunkFunction::ShiftedEllipse, TrunkFunction::ShiftedEllipseInsideKept] {
        let mut frames = Frames::new(Sections::new(&pos, &tris));
        let laid = warp(&mut frames, &pos, &on_midline, &taken, &marks, f, Weighting::One);
        for (l, &(vid, t, share)) in laid.iter().zip(&lone) {
            assert_eq!(l.vid, vid);
            assert!((l.r - share * l.r_p).abs() < 1e-12, "the vertex's share {}", l.r / l.r_p);
            let [bt, dt, zt] = l.target_box;
            let qn = [l.to[0] / bt, (l.to[2] - zt) / dt];
            let r = (qn[0] * qn[0] + qn[1] * qn[1]).sqrt();
            let turned = (angle(qn) - t).abs().min(2.0 * PI - (angle(qn) - t).abs());
            log_line!("INNER at {:.1} deg, share {share}: R_p {:.5}, T {:.5}, landed at {:.5} of T", t.to_degrees(), l.r_p, l.t, r / l.t);
            assert!((r - share * l.t).abs() < 1e-12 && turned < 1e-9, "at {:.1} deg: landed at {r}, wanted {} (T {}), turned {turned}", t.to_degrees(), share * l.t, l.t);
            assert!(l.t != l.r_p, "the target is the outline: nothing tested");
        }
    }
}

#[test]
fn the_hook_lays_the_present_and_moves_nothing_through_the_public_build() {
    let man = Homo::new(&Body::typical(Sex::Female), &homo::SHAPING);
    let style = BodyStyleOverrides::default();
    for level in [1u32, 2] {
        let lm = HeadLandmarks::of_overrides(&man, &style.head_style.face).expect("landmarks");
        let (plain, _) = build_staged_with(&man, lm, level, &style, Relief::On, None).expect("stage off body");
        let (laid, st) = build_with_trunk(&man, level, &style, TrunkFunction::Present).expect("laid");
        assert!(st.moved > 0);
        assert_eq!(plain.body.positions, laid.body.positions, "level {level}");
        assert_eq!(plain.body.tris, laid.body.tris);
        assert_eq!(plain.body_weights, laid.body_weights);
    }
}

/// A surface given through the trait that has no level anywhere.
struct NoLevel;

impl TrunkSurface for NoLevel {
    fn level(&self, _y: f64, _marks: &TrunkLandmarks) -> Option<SurfaceLevel> {
        None
    }
}

/// A surface given through the trait: an ellipse of 720 points in the shifted box, its loop read
/// back by the stage (its hull the loop, nothing inside it).
struct EllipseLoop {
    b: f64,
    d: f64,
    zc: f64,
}

impl TrunkSurface for EllipseLoop {
    fn level(&self, _y: f64, _marks: &TrunkLandmarks) -> Option<SurfaceLevel> {
        let pts = (0..720).map(|i| 2.0 * PI * i as f64 / 720.0).map(|t| [t.sin(), t.cos()]).collect();
        Some(SurfaceLevel { b: self.b, d: self.d, zc: self.zc, pts })
    }
}

/// Through the trait: where the weight is 1, a vertex on the present outline lands on the given
/// loop in the given box (within the 720-gon's chord, 1e-5 of the radius).
#[test]
fn a_surface_given_as_a_loop_is_reached_where_the_weight_is_one() {
    let man = Homo::new(&Body::typical(Sex::Male), &homo::SHAPING);
    let e = EllipseLoop { b: 0.18, d: 0.13, zc: 0.03 };
    let (_, _, after, st) = staged(&man, 1, TrunkFunction::Surface(&e), Weighting::Fades);
    let mut n = 0;
    for l in st.laid.iter().filter(|l| l.w == 1.0 && (l.r - l.r_p).abs() < 1e-9) {
        let a = after[l.vid];
        let r = ((a[0] / e.b).powi(2) + ((a[2] - e.zc) / e.d).powi(2)).sqrt();
        assert!((r - 1.0).abs() < 2e-5, "vertex {}: radius {r} in the given box", l.vid);
        n += 1;
    }
    log_line!("SURFACE: {n} vertices at weight 1 on the outline, each on the given ellipse");
    assert!(n > 100);
}

#[test]
fn a_surface_with_no_level_leaves_every_vertex() {
    let man = Homo::new(&Body::typical(Sex::Male), &homo::SHAPING);
    let (_, before, after, st) = staged(&man, 1, TrunkFunction::Surface(&NoLevel), Weighting::Fades);
    assert_eq!(before, after);
    assert!(st.laid.iter().all(|l| l.w == 0.0));
}

// -------------------------------------------------------------------------------------------------
// 8. The seamless ends (step 7), on the two shifted surfaces, the four bodies, both levels

struct Run {
    label: &'static str,
    level: u32,
    surface: &'static str,
    before: Vec<D3>,
    after: Vec<D3>,
    st: Staged,
    joints: [(&'static str, D3); 3],
    /// The same surface laid with every weight at 1: the move the surface asks of each taken vertex.
    full: Vec<D3>,
    full_laid: Vec<Laid>,
}

fn runs() -> &'static [Run] {
    static RUNS: OnceLock<Vec<Run>> = OnceLock::new();
    RUNS.get_or_init(|| {
        let mut out = Vec::new();
        for (label, body) in four_bodies() {
            let man = Homo::new(&body, &homo::SHAPING);
            for level in [1u32, 2] {
                for (surface, f) in [("ellipse", TrunkFunction::ShiftedEllipse), ("ellipse, inside kept", TrunkFunction::ShiftedEllipseInsideKept)] {
                    let (fig, before, after, st) = staged(&man, level, f, Weighting::Fades);
                    let joints = [("pelvis", fig.sk.pelvis), ("spine (waist)", fig.sk.waist), ("chest", fig.sk.chest)];
                    let (_, _, full, fst) = staged(&man, level, f, Weighting::One);
                    let full_laid = fst.laid;
                    out.push(Run { label, level, surface, before, after, st, joints, full, full_laid });
                }
            }
        }
        out
    })
}

fn moved_xz(a: D3, b: D3) -> f64 {
    ((a[0] - b[0]) * (a[0] - b[0]) + (a[2] - b[2]) * (a[2] - b[2])).sqrt()
}

/// *Ends*: no vertex outside the two levels, none between the crotch and `y_s`, none not taken,
/// moves at all; a vertex at `e` inside a fade of length `L` from its zero end moves less than
/// `3 (e / L)^2` times the greatest move at its angle (bins of 15 degrees) in that fade.
///
/// "The greatest move" is the move the surface asks there, at full weight (the same surface laid
/// with every weight at 1), as review 5's D4 worked it ("0.00174 x 65 to 125 mm": the weight times
/// the whole gap between the legs). The first form of this test took the greatest move the
/// weighted stage made in the fade, which is not a bound of the design: the full move changes
/// along a fade (at the mean man's front, subdivision 1, it is 31.5 mm just above `y_s` and 5.1 mm
/// 14 mm higher), so the weighted move near the fade's zero end exceeded the greatest weighted
/// move by up to 9.9 times on a stage laid as written (the relief lane's builder 5b, by a probe).
///
/// And the move is not the weight times the full move: the target box is blended by `w` and the
/// shape in it by `w` too, so `x' = (b + w Db) q_x (1 + w k1)` (and `z'` alike, with the middle's
/// shift), `k1 = T1 / R_p - 1` at full weight: the move is `w A + w^2 B`, `B = (Db q_x k1, Dd q_z
/// k1)`, the text's own cross term (step 1a, "the cross term is about 1 mm at the chest"). Then
/// `|A| <= |A + B| + |B|` and the move is at most `w (full + 2 |B|)`, with `w <= 3 (e / L)^2`. So the
/// greatest move at an angle is read as the greatest of `full + 2 |B|` in the bin. (Without the
/// cross term the full move alone was passed by up to 4.5 per cent, at 0.0002 to 0.18 mm, 30
/// times over the sixteen runs, the relief lane's builder 5b.) Where the inside is carried, `s_T`
/// is not linear in `w` either; that part is not in the bound, and a vertex past it would show
/// here (with it, the worst over the sixteen runs is 0.998 of the bound).
#[test]
fn seamless_ends_the_ends_hold_still_and_fade_as_the_square() {
    let mut over = Vec::new();
    for r in runs() {
        let m = r.st.stats.landmarks;
        let taken: BTreeSet<usize> = r.st.laid.iter().map(|l| l.vid).collect();
        for (v, (a, b)) in r.before.iter().zip(&r.after).enumerate() {
            if !taken.contains(&v) || a[1] <= m.star_from || a[1] <= m.crotch || a[1] >= m.armpit {
                assert_eq!(a, b, "{} L{} {}: vertex {v} at {:.2} mm moved", r.label, r.level, r.surface, a[1] * 1e3);
            }
        }
        let top = m.upper_fade;
        let mut worst = [0.0f64; 2];
        for (k, (fade, lo, hi, zero_low)) in [("lower", m.star_from, m.seat, true), ("upper", top, m.armpit, false)].into_iter().enumerate() {
            let len = hi - lo;
            let inside: Vec<&Laid> = r.st.laid.iter().filter(|l| l.y > lo && l.y < hi).collect();
            let bin = |l: &Laid| ((l.theta / (PI / 12.0)) as usize).min(23);
            let sec0 = Sections::new(&r.before, &r.st.tris);
            let mut most = [0.0f64; 24];
            for (l, lf) in r.st.laid.iter().zip(&r.full_laid) {
                if !(l.y > lo && l.y < hi && l.theta.is_finite() && lf.r_p.is_finite()) {
                    continue;
                }
                assert_eq!(l.vid, lf.vid);
                let lv = Level::at(&sec0, l.y).expect("frame");
                let k1 = lf.t / lf.r_p - 1.0;
                let q = [l.r * l.theta.sin(), l.r * l.theta.cos()];
                let cross = ((lf.target_box[0] - lv.b) * q[0] * k1).hypot((lf.target_box[1] - lv.d) * q[1] * k1);
                most[bin(l)] = most[bin(l)].max(moved_xz(r.before[l.vid], r.full[l.vid]) + 2.0 * cross);
            }
            for l in &inside {
                let mv = moved_xz(r.before[l.vid], r.after[l.vid]);
                if mv == 0.0 {
                    continue;
                }
                let e = if zero_low { l.y - lo } else { hi - l.y };
                let bound = 3.0 * (e / len) * (e / len) * most[bin(l)];
                worst[k] = worst[k].max(mv / bound);
                if mv > bound + 1e-12 {
                    over.push(format!("{} L{} {} {fade} fade: vertex {} at e/L {:.3} (w {:.4}, theta {:.0} deg) moved {:.4} mm, the bound {:.4} mm", r.label, r.level, r.surface, l.vid, e / len, l.w, l.theta.to_degrees(), mv * 1e3, bound * 1e3));
                }
            }
        }
        log_line!("ENDS {} L{} {}: the largest move over its bound, lower fade {:.3}, upper {:.3}; largest move {:.1} mm", r.label, r.level, r.surface, worst[0], worst[1], r.st.stats.moved_max_m * 1e3);
    }
    assert!(over.is_empty(), "{} over the bound: {over:#?}", over.len());
}

/// *Reach*: every taken vertex on the present outline lands within 0.01 mm of `T` at its angle,
/// `T` worked here again from the text's own formula; with the counts of what was taken.
#[test]
fn seamless_ends_reach_every_vertex_on_the_outline_lands_on_the_target() {
    log_line!("REACH body level surface: taken / off rings / seam row / chest row / legs / arm root / other / moved / on the outline checked / worst miss (mm)");
    for r in runs() {
        let m = r.st.stats.landmarks;
        let sec = Sections::new(&r.before, &r.st.tris);
        let (mut checked, mut worst) = (0usize, 0.0f64);
        for l in r.st.laid.iter().filter(|l| l.w > 0.0) {
            let Some(lv) = Level::at(&sec, l.y) else { continue };
            let p = r.before[l.vid];
            let q = lv.place(p[0], p[2]);
            let (t, rr) = (angle(q), (q[0] * q[0] + q[1] * q[1]).sqrt());
            let (rp, hp) = (lv.outline(t).expect("R_p"), lv.hull_at(t).expect("H_p"));
            if (rr - rp).abs() > 1e-9 {
                continue;
            }
            let dp = (hp - rp).max(0.0);
            let w = weight(l.y, &m);
            let (bf, df, zf) = (SHIFT_BREADTH * lv.b, SHIFT_DEPTH * lv.d, lv.zc + SHIFT_FORWARD);
            let (hf, deltaf) = if r.surface == "ellipse" { (1.0, 0.0) } else { (1.0, dp) };
            let (bt, dt, zt) = ((1.0 - w) * lv.b + w * bf, (1.0 - w) * lv.d + w * df, (1.0 - w) * lv.zc + w * zf);
            let s = |b: f64, d: f64| ((b * t.sin()).powi(2) + (d * t.cos()).powi(2)).sqrt();
            let target = (1.0 - w) * hp + w * hf - ((1.0 - w) * dp * s(lv.b, lv.d) + w * deltaf * s(bf, df)) / s(bt, dt);
            let a = r.after[l.vid];
            let qn = [a[0] / bt, (a[2] - zt) / dt];
            let landed = (qn[0] * qn[0] + qn[1] * qn[1]).sqrt();
            let miss = (landed - target).abs() * s(bt, dt);
            let turned = (angle(qn) - t).abs().min(2.0 * PI - (angle(qn) - t).abs());
            worst = worst.max(miss);
            checked += 1;
            assert!(miss < 1e-5 && turned < 1e-9, "{} L{} {}: vertex {} misses T by {:.5} mm, turned {turned}", r.label, r.level, r.surface, l.vid, miss * 1e3);
        }
        let c = r.st.stats.counts;
        log_line!(
            "REACH {} L{} {}: {} / {} / {} / {} / {} / {} / {} / {} / {checked} / {:.6}",
            r.label, r.level, r.surface, c.taken, c.off_rings, c.seam_row, c.chest_row, c.legs, c.arm_root, c.other, r.st.stats.moved, worst * 1e3
        );
        assert!(checked > c.taken / 2, "{} L{} {}: only {checked} on the outline", r.label, r.level, r.surface);
    }
}

/// No triangle with a taken vertex turns over (its normal against its normal before, its area not
/// under a fifth of what it was; ESTIMATE), no taken vertex with a weight above 0 has a cut that is
/// not star-shaped, and no ring is out of order in `theta`.
#[test]
fn seamless_ends_no_triangle_turns_over_and_every_cut_is_star_shaped() {
    let mut stars = Vec::new();
    for r in runs() {
        let taken: BTreeSet<usize> = r.st.laid.iter().map(|l| l.vid).collect();
        let (mut looked, mut least_dot, mut least_area): (usize, f64, f64) = (0, 1.0, f64::MAX);
        for t in &r.st.tris {
            if !t.iter().any(|v| taken.contains(v)) {
                continue;
            }
            let n0 = cross3(sub3(r.before[t[1]], r.before[t[0]]), sub3(r.before[t[2]], r.before[t[0]]));
            let n1 = cross3(sub3(r.after[t[1]], r.after[t[0]]), sub3(r.after[t[2]], r.after[t[0]]));
            let (a0, a1) = (norm3(n0), norm3(n1));
            looked += 1;
            let cos = dot3(n0, n1) / (a0 * a1);
            least_dot = least_dot.min(cos);
            least_area = least_area.min(a1 / a0);
            assert!(dot3(n0, n1) > 0.0 && a1 >= 0.2 * a0, "{} L{} {}: triangle {t:?} turned (cos {cos:.3}, area {:.3} of before)", r.label, r.level, r.surface, a1 / a0);
        }
        let not_star: Vec<String> = r.st.laid.iter().filter(|l| l.w > 0.0 && !l.star).map(|l| format!("{:.3} mm (w {:.5})", (l.y - r.st.stats.landmarks.crotch) * 1e3, l.w)).collect();
        let bad = not_star.len();
        log_line!(
            "TURN {} L{} {}: {looked} triangles with a taken vertex; least cosine of the turn {least_dot:.4}, least area over before {least_area:.3}; star-shaped count {} (stats {}); rings out of order {}{}",
            r.label, r.level, r.surface, bad, r.st.stats.not_star, r.st.stats.out_of_order,
            if bad > 0 { format!("; not star-shaped over the crotch at {not_star:?}") } else { String::new() }
        );
        assert_eq!(r.st.stats.not_star, bad);
        assert_eq!(r.st.stats.out_of_order, 0);
        if bad > 0 {
            stars.push(format!("{} L{} {}: {bad}", r.label, r.level, r.surface));
        }
    }
    assert!(stars.is_empty(), "taken vertices with a weight above 0 on cuts not star-shaped: {stars:?}");
}

/// The point at `theta` on the trunk's outline at `y`, in the level frame of `y`.
fn outline_point(sec: &Sections, y: f64, theta: f64) -> Option<D3> {
    let lv = Level::at(sec, y)?;
    let r = lv.outline(theta)?;
    Some([lv.b * r * theta.sin(), y, lv.zc + lv.d * r * theta.cos()])
}

/// The turn (degrees) of the line at `theta` across `y` (from `y - h` to `y + h`).
fn turn_at(sec: &Sections, y: f64, h: f64, theta: f64) -> Option<f64> {
    let (a, b, c) = (outline_point(sec, y - h, theta)?, outline_point(sec, y, theta)?, outline_point(sec, y + h, theta)?);
    Some(angle_between(sub3(b, a), sub3(c, b)))
}

/// *No crease* (ruling 6x(a) and 6x(b), points 2 and 5):
/// - The three survey rows (`seat`, `navel`, `chest`) stay at weight 1 (`upper_fade >= chest`).
/// - On level cuts, along the 24 lines 15 degrees apart, at `y_s` (with step `(y_s - crotch) / 2`),
///   `seat`, `chest row`, `upper fade` and `armpit` (with step `0.004 * stature`), the stage's turn
///   is no greater than `max(t_today, t_weight_one) + 3.0 + stage_kink_there`.
/// - Where no warning was raised for a fade, the stage's measured kink in that fade is at most
///   [`KINK_LIMIT_DEG`] (5 degrees).
#[test]
fn seamless_ends_no_crease_at_the_fades_ends_or_the_chests_row() {
    let mut fails = Vec::new();
    for r in runs() {
        let m = r.st.stats.landmarks;
        // Point 2 (B4): the three rows stay at weight 1.
        assert_eq!(weight(m.seat, &m), 1.0, "{} L{} {}: seat weight != 1", r.label, r.level, r.surface);
        assert_eq!(weight(m.navel, &m), 1.0, "{} L{} {}: navel weight != 1", r.label, r.level, r.surface);
        assert_eq!(weight(m.chest, &m), 1.0, "{} L{} {}: chest weight != 1", r.label, r.level, r.surface);
        assert!(m.upper_fade >= m.chest && m.upper_fade <= upper_fade_from(&m) + 1e-12);

        let sec = Sections::new(&r.after, &r.st.tris);
        let sec0 = Sections::new(&r.before, &r.st.tris);
        let sec1 = Sections::new(&r.full, &r.st.tris);
        let h_std = 0.004 * m.stature;
        let h_ys = 0.5 * (m.star_from - m.crotch);
        let ends = [
            ("y_s", m.star_from, h_ys),
            ("seat", m.seat, h_std),
            ("chest row", m.chest, h_std),
            ("upper fade", m.upper_fade, h_std),
            ("armpit", m.armpit, h_std),
        ];
        let mut line = format!(
            "CREASE {} L{} {} (upper fade {:.1} mm -> {:.1} mm, warnings {}):",
            r.label,
            r.level,
            r.surface,
            upper_fade_from(&m) * 1e3,
            m.upper_fade * 1e3,
            r.st.stats.warnings.len()
        );
        for (ei, &(name, e, h)) in ends.iter().enumerate() {
            let (mut worst_margin, mut at, mut lines) = (f64::MIN, 0.0, 0);
            for k in 0..KINK_LINES {
                let th = k as f64 * PI / 12.0;
                let Some(t) = turn_at(&sec, e, h, th) else { continue };
                let Some(t0) = turn_at(&sec0, e, h, th) else { continue };
                let base = match turn_at(&sec1, e, h, th) {
                    Some(t1) => t0.max(t1),
                    None => t0,
                };
                let kink = r.st.end_kinks[ei][k];
                let bar = base + 3.0 + kink;
                let margin = t - bar;
                lines += 1;
                if margin > worst_margin {
                    worst_margin = margin;
                    at = th.to_degrees();
                }
                if t > bar {
                    fails.push(format!(
                        "{} L{} {} at the {name}, {:.0} deg: turn {t:.2} > bar {bar:.2} (today {t0:.2}, base {base:.2}, kink {kink:.2})",
                        r.label,
                        r.level,
                        r.surface,
                        th.to_degrees()
                    ));
                }
            }
            if lines == 0 {
                fails.push(format!("{} L{} {}: nothing read at the {name}", r.label, r.level, r.surface));
            }
            line += &format!(" {name}: worst (t-bar) {worst_margin:+.2} deg at {at:.0} deg over {lines} lines;");
        }
        log_line!("{line}");
        for w in &r.st.stats.warnings {
            log_line!("  WARNING: {w}");
        }
    }
    assert!(fails.is_empty(), "{} creases past 6x(b) bar: {fails:#?}", fails.len());
}

/// Ruling 6x(a) seeds:
/// 1. A non-star cut at a taken vertex's own height strictly between two `0.5 mm` grid steps is
///    missed by grid-only `star_from` and caught when vertex heights are supplied.
/// 2. A non-star cut at or above `seat` is ignored by `star_from` and never breaks landmark order.
#[test]
fn ruling_6xa_star_from_sees_vertex_heights_and_ignores_above_seat() {
    // Build a multi-ring closed tube from y = 0.0 to y = 0.10: star-shaped everywhere EXCEPT at
    // two thin rings: one at y_between = 0.00125 (between 0.0010 and 0.0015, under seat = 0.04)
    // and one at y_above = 0.050 (above seat), where a deep inward hook folds back across a ray.
    let n = 64usize;
    let ring_ok: Vec<[f64; 2]> = (0..n)
        .map(|i| {
            let t = 2.0 * PI * i as f64 / n as f64;
            [0.15 * t.sin(), 0.11 * t.cos()]
        })
        .collect();
    let mut ring_bad = ring_ok.clone();
    // Fold a local hook in +x/-z so the loop is NOT star-shaped about (0, 0).
    ring_bad[16] = [0.08, -0.05];
    ring_bad[17] = [0.14, 0.04];

    let crotch = 0.0;
    let seat = 0.040;
    let y_between = 0.00125; // strictly between 0.0010 and 0.0015 (STAR_STEP = 0.0005)
    let y_above = 0.050;
    let ys = [
        (0.0, &ring_ok),
        (0.0011, &ring_ok),
        (y_between, &ring_bad),
        (0.0014, &ring_ok),
        (0.049, &ring_ok),
        (y_above, &ring_bad),
        (0.051, &ring_ok),
        (0.10, &ring_ok),
    ];
    let mut pos: Vec<D3> = Vec::new();
    for &(y, r) in &ys {
        for p in r {
            pos.push([p[0], y, p[1]]);
        }
    }
    let mut tris: Vec<[usize; 3]> = Vec::new();
    for ri in 0..ys.len() - 1 {
        let a0 = ri * n;
        let b0 = (ri + 1) * n;
        for i in 0..n {
            let j = (i + 1) % n;
            tris.push([a0 + i, a0 + j, b0 + j]);
            tris.push([a0 + i, b0 + j, b0 + i]);
        }
    }
    let mut frames = Frames::new(Sections::new(&pos, &tris));
    // Verify the synthetic cuts themselves behave as intended.
    assert!(frames.at(0.0010).is_some_and(|l| l.star));
    assert!(!frames.at(y_between).is_some_and(|l| l.star));
    assert!(frames.at(0.0015).is_some_and(|l| l.star));
    assert!(!frames.at(y_above).is_some_and(|l| l.star));

    // Seed 1: leaving out vertex heights misses `y_between`.
    let ys_grid_only = star_from(&mut frames, crotch, seat, std::iter::empty());
    assert_eq!(ys_grid_only, crotch, "grid-only search must miss the between-step non-star cut");

    // With taken vertex heights, `y_between` is caught.
    let ys_with_verts = star_from(&mut frames, crotch, seat, [y_between]);
    assert_eq!(ys_with_verts, y_between, "vertex-height search must raise y_s to the exact non-star height");

    // Seed 2: a non-star cut above `seat` must NEVER move `y_s` above `seat`.
    let ys_with_above = star_from(&mut frames, crotch, seat, [y_between, y_above]);
    assert_eq!(ys_with_above, y_between, "cuts at or above seat must never move y_s");
    assert!(ys_with_above < seat);
}

/// A surface that shifts the trunk box forward by `shift_z` metres while keeping the present loop
/// shape: lets us test gentle moves where bisection lengthens the woman's upper fade below 5 deg
/// (zero upper warning) and per-line move sensitivity (`front` moves, `side` barely moves).
struct ShiftForwardSurface {
    shift_z: f64,
    ref_pos: Vec<D3>,
    ref_tris: Vec<[usize; 3]>,
}

impl TrunkSurface for ShiftForwardSurface {
    fn level(&self, y: f64, _marks: &TrunkLandmarks) -> Option<SurfaceLevel> {
        let sec = Sections::new(&self.ref_pos, &self.ref_tris);
        let lv = Level::at(&sec, y)?;
        Some(SurfaceLevel { b: lv.b, d: lv.d, zc: lv.zc + self.shift_z, pts: lv.q })
    }
}

/// Ruling 6x(b) points 1–5 & seeds:
/// - Point 1 kink formula matches `FORM_MEND.md` (`8.04 deg` at L1 / `8.00 deg` at L2).
/// - Seed (straight ramp): straight ramp leaves a much larger kink than smoothstep at the ends
///   and fails the 5-degree bar where smoothstep passes.
/// - Seed (bisection / unlengthened fade): on the mean woman with a moderate move, the stage
///   lengthens `upper_fade` downward inside `[chest, upper_fade_default]` to bring worst upper
///   kink `<= 5.0 deg` with zero upper warning (whereas unlengthened `upper_fade_default` exceeds
///   5 degrees).
/// - Point 4 (binding limit warning): on the mean man with `ShiftedEllipse`, `chest` binds, the
///   figure still builds, and a named `"upper"` `TrunkWarning` is recorded.
/// - Point 2 (B4): `seat`, `navel`, and `chest` remain at weight `1.0`.
/// - Seed (per-line `M`): a pure forward shift produces large kink at the front/back (`0`/`180`
///   deg) and small kink at the sides (`90`/`270` deg) — `M` is per line, never a global fade max.
#[test]
fn ruling_6xb_kink_bisection_warnings_and_seeds() {
    // Point 1 analytic formula verification (FORM_MEND.md: 6 M H / L^2).
    let smooth = |lo: f64, hi: f64| move |y: f64| smoothstep_f64(lo, hi, y);
    let ramp = |lo: f64, hi: f64| move |y: f64| ((y - lo) / (hi - lo)).clamp(0.0, 1.0);
    // For M = 30 mm, H = 14 mm, L = 134 mm, peak smoothstep kink at lo + H is ~6.4 deg (asymptotic 6 M H / L^2 = 8.04 deg).
    let k_l1 = kink_deg(0.030, 0.014, 0.014, smooth(0.0, 0.134));
    assert!(k_l1 > 5.0 && k_l1 < 8.5, "L1 smoothstep kink {k_l1:.2} deg");
    // Seed: straight ramp fails <= 5 deg where smoothstep passes (L = 70 mm, H = 7 mm, M = 10 mm).
    let k_smooth_end = kink_deg(0.010, 0.0, 0.007, smooth(0.0, 0.070)).max(kink_deg(0.010, 0.007, 0.007, smooth(0.0, 0.070)));
    let k_ramp_end = kink_deg(0.010, 0.0, 0.007, ramp(0.0, 0.070));
    assert!(k_smooth_end <= KINK_LIMIT_DEG, "smoothstep must pass 5 deg bar: {k_smooth_end:.2}");
    assert!(k_ramp_end > KINK_LIMIT_DEG, "straight ramp seed must fail 5 deg bar: {k_ramp_end:.2}");

    // Seed: mean woman's upper fade lengthens by bisection on a moderate 6 mm forward shift
    // (L2 rows ~8 mm, 41 mm default fade has >5 deg kink, 69 mm chest-to-armpit has <5 deg kink).
    let woman = Homo::new(&Body::typical(Sex::Female), &homo::SHAPING);
    let fig_w = figure(&woman, 2);
    let ref_pos = positions(&fig_w.mesh);
    let ref_tris = triangles(&fig_w.mesh);
    let surf = ShiftForwardSurface { shift_z: 0.006, ref_pos, ref_tris };
    let (_, _, _, st_w) = staged(&woman, 2, TrunkFunction::Surface(&surf), Weighting::Fades);
    let mw = st_w.stats.landmarks;
    let default_top = upper_fade_from(&mw);
    assert!(mw.upper_fade < default_top - 1e-4, "woman upper fade should lengthen below default {:.1} mm, got {:.1} mm", default_top * 1e3, mw.upper_fade * 1e3);
    assert!(mw.upper_fade >= mw.chest, "upper fade must never start below chest");
    assert_eq!(weight(mw.seat, &mw), 1.0);
    assert_eq!(weight(mw.navel, &mw), 1.0);
    assert_eq!(weight(mw.chest, &mw), 1.0);
    assert!(
        !st_w.stats.warnings.iter().any(|w| w.fade == "upper"),
        "lengthened woman upper fade should clear 5 deg with no upper warning: {:?}",
        st_w.stats.warnings
    );
    // Every upper-fade end kink (index 3 = upper_fade, index 4 = armpit) must be <= KINK_LIMIT_DEG.
    for ei in [3usize, 4] {
        for (k, &kd) in st_w.end_kinks[ei].iter().enumerate() {
            assert!(kd <= KINK_LIMIT_DEG + 1e-6, "unwarned upper end {ei} line {k}: kink {kd:.2} > 5.0");
        }
    }

    // Seed (binding limit warning): mean man L1 on ShiftedEllipse has chest binding; builds cleanly
    // with a named upper warning.
    let man = Homo::new(&Body::typical(Sex::Male), &homo::SHAPING);
    let (_, _, _, st_m) = staged(&man, 1, TrunkFunction::ShiftedEllipse, Weighting::Fades);
    let mm = st_m.stats.landmarks;
    assert_eq!(mm.upper_fade, mm.chest);
    let upper_warn = st_m.stats.warnings.iter().find(|w| w.fade == "upper").expect("expected binding upper warning on man");
    assert!(upper_warn.kink_deg > KINK_LIMIT_DEG);
    let msg = upper_warn.to_string();
    assert!(msg.contains("the trunk's upper end") && msg.contains("kink of"), "unexpected warning format: {msg}");

    // Seed (per-line M, not global max): on mean man L1 ShiftedEllipse, front/back (0/180) vs
    // sides (90/270) have distinct kinks at chest row (index 2).
    let max_kink = st_m.end_kinks[2].iter().copied().fold(0.0f64, f64::max);
    let min_kink = st_m.end_kinks[2].iter().copied().fold(f64::MAX, f64::min);
    assert!(max_kink > 2.0 * min_kink, "per-line kinks must reflect per-line moves, not one global max: min {min_kink:.2}, max {max_kink:.2}");
}

/// The least distance between two closed polygons (0 where they cross).
fn gap(a: &[[f64; 2]], b: &[[f64; 2]]) -> f64 {
    let seg = |p: [f64; 2], a: [f64; 2], b: [f64; 2]| {
        let (e, w) = ([b[0] - a[0], b[1] - a[1]], [p[0] - a[0], p[1] - a[1]]);
        let l2 = e[0] * e[0] + e[1] * e[1];
        let t = if l2 > 0.0 { ((w[0] * e[0] + w[1] * e[1]) / l2).clamp(0.0, 1.0) } else { 0.0 };
        ((w[0] - t * e[0]).powi(2) + (w[1] - t * e[1]).powi(2)).sqrt()
    };
    let cr = |o: [f64; 2], a: [f64; 2], b: [f64; 2]| (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0]);
    let bx = b.iter().fold([f64::MAX, f64::MIN, f64::MAX, f64::MIN], |e, p| [e[0].min(p[0]), e[1].max(p[0]), e[2].min(p[1]), e[3].max(p[1])]);
    let mut best = f64::MAX;
    for i in 0..a.len() {
        let (p, q) = (a[i], a[(i + 1) % a.len()]);
        let far = (p[0].min(q[0]) - bx[1]).max(bx[0] - p[0].max(q[0])).max(p[1].min(q[1]) - bx[3]).max(bx[2] - p[1].max(q[1]));
        if far > best {
            continue;
        }
        for j in 0..b.len() {
            let (u, v) = (b[j], b[(j + 1) % b.len()]);
            if cr(p, q, u) * cr(p, q, v) < 0.0 && cr(u, v, p) * cr(u, v, q) < 0.0 {
                return 0.0;
            }
            best = best.min(seg(p, u, v)).min(seg(q, u, v)).min(seg(u, p, q)).min(seg(v, p, q));
        }
    }
    best
}

/// The least gaps between the trunk's loop and each arm's (the loops of the cut whose middle lies
/// to the left, and to the right), over the levels 1 mm apart from the crotch to the armpit, and
/// where they are least.
fn arm_gaps(sec: &Sections, m: &TrunkLandmarks) -> [(f64, f64); 2] {
    let mut out = [(f64::MAX, 0.0); 2];
    let mut k = 1;
    loop {
        let y = m.crotch + 0.001 * k as f64;
        if y >= m.armpit {
            break;
        }
        k += 1;
        let loops = sec.loops(y);
        let Some(trunk) = largest_across_midline(loops.clone()) else { continue };
        for l in loops.iter().filter(|l| **l != trunk) {
            let mid = l.pts.iter().map(|p| p[0]).sum::<f64>() / l.pts.len() as f64;
            let side = usize::from(mid < 0.0);
            let g = gap(&trunk.pts, &l.pts);
            if g < out[side].0 {
                out[side] = (g, y);
            }
        }
    }
    out
}

/// *Clear of the arms*: after the stage the trunk's loop meets no arm's at any level between the
/// crotch and the armpit; the least gaps before and after are printed.
#[test]
fn seamless_ends_the_trunk_stays_clear_of_the_arms() {
    let mut touch = Vec::new();
    for r in runs() {
        let m = r.st.stats.landmarks;
        let before = arm_gaps(&Sections::new(&r.before, &r.st.tris), &m);
        let after = arm_gaps(&Sections::new(&r.after, &r.st.tris), &m);
        log_line!(
            "ARMS {} L{} {}: least gap to the left arm {:.1} mm at {:.0} mm before, {:.1} mm at {:.0} mm after; to the right {:.1} mm at {:.0} before, {:.1} mm at {:.0} after",
            r.label,
            r.level,
            r.surface,
            before[0].0 * 1e3,
            before[0].1 * 1e3,
            after[0].0 * 1e3,
            after[0].1 * 1e3,
            before[1].0 * 1e3,
            before[1].1 * 1e3,
            after[1].0 * 1e3,
            after[1].1 * 1e3
        );
        for (side, g) in [("left", after[0]), ("right", after[1])] {
            if g.0 <= 0.0 {
                touch.push(format!("{} L{} {}: the {side} arm at {:.1} mm", r.label, r.level, r.surface, g.1 * 1e3));
            }
        }
    }
    assert!(touch.is_empty(), "the trunk meets an arm: {touch:?}");
}

/// Whether a point lies inside a closed polygon (even-odd).
fn inside(pts: &[[f64; 2]], p: [f64; 2]) -> bool {
    let mut c = false;
    let n = pts.len();
    for i in 0..n {
        let (a, b) = (pts[i], pts[(i + n - 1) % n]);
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0] {
            c = !c;
        }
    }
    c
}

/// The least distance from a point to a closed polygon's edges.
fn to_loop(pts: &[[f64; 2]], p: [f64; 2]) -> f64 {
    let n = pts.len();
    (0..n)
        .map(|i| {
            let (a, b) = (pts[i], pts[(i + 1) % n]);
            let (e, w) = ([b[0] - a[0], b[1] - a[1]], [p[0] - a[0], p[1] - a[1]]);
            let l2 = e[0] * e[0] + e[1] * e[1];
            let t = if l2 > 0.0 { ((w[0] * e[0] + w[1] * e[1]) / l2).clamp(0.0, 1.0) } else { 0.0 };
            ((w[0] - t * e[0]).powi(2) + (w[1] - t * e[1]).powi(2)).sqrt()
        })
        .fold(f64::MAX, f64::min)
}

/// The binding (Relatum `m6/part11c/form/binding-rule`): on the mean man and woman, for the two
/// shifted surfaces, each trunk joint (pelvis, waist, chest) and how far it stands inside the
/// trunk's loop of the level cut at its own height, before the move and after it (mm; negative:
/// outside). A joint within 5 mm of the skin, or outside it, is a finding: this table is printed,
/// not held, and a finding is reported, not mended.
#[test]
fn the_trunks_joints_inside_their_level_cut_before_and_after() {
    log_line!("JOINTS body level surface | joint: height mm, between the levels | inside before mm | inside after mm");
    let mut findings = Vec::new();
    for r in runs().iter().filter(|r| r.label == "man" || r.label == "woman") {
        let m = r.st.stats.landmarks;
        let (sec0, sec1) = (Sections::new(&r.before, &r.st.tris), Sections::new(&r.after, &r.st.tris));
        for (name, j) in r.joints {
            let depth = |sec: &Sections| {
                sec.trunk_loop(j[1]).map(|l| {
                    let d = to_loop(&l.pts, [j[0], j[2]]);
                    if inside(&l.pts, [j[0], j[2]]) { d } else { -d }
                })
            };
            let (b, a) = (depth(&sec0), depth(&sec1));
            let between = m.crotch < j[1] && j[1] < m.armpit;
            let mm = |d: Option<f64>| d.map_or_else(|| "no loop".to_owned(), |d| format!("{:.1}", d * 1e3));
            log_line!("JOINTS {} L{} {} | {name}: {:.1}, {between} | {} | {}", r.label, r.level, r.surface, j[1] * 1e3, mm(b), mm(a));
            for (when, d) in [("before", b), ("after", a)] {
                if d.is_none_or(|d| d < 0.005) {
                    findings.push(format!("{} L{} {}: {name} {when}: {}", r.label, r.level, r.surface, mm(d)));
                }
            }
        }
    }
    log_line!("JOINTS: within 5 mm of the skin or outside it: {findings:?}");
}

/// No skin weight changes: through the public build the stage leaves every joint and weight as it
/// was (and the vertices' order); only positions move.
#[test]
fn the_stage_changes_no_skin_weight() {
    for sex in [Sex::Male, Sex::Female] {
        let man = Homo::new(&Body::typical(sex), &homo::SHAPING);
        for level in [1u32, 2] {
            let plain = build(&man, level).expect("body");
            for f in [TrunkFunction::ShiftedEllipse, TrunkFunction::ShiftedEllipseInsideKept] {
                let (laid, st) = build_with_trunk(&man, level, &BodyStyleOverrides::default(), f).expect("laid");
                assert!(st.moved_max_m > 0.002);
                assert_eq!(plain.body.positions.len(), laid.body.positions.len());
                assert_eq!(plain.body_joints, laid.body_joints, "{sex:?} L{level}");
                assert_eq!(plain.body_weights, laid.body_weights, "{sex:?} L{level}");
                let split: usize = plain.body.tris.iter().zip(&laid.body.tris).filter(|(a, b)| a != b).count();
                log_line!("SKIN {sex:?} L{level}: joints and weights unchanged; triangles split the other way after the move: {split}");
            }
        }
    }
}

/// The time the stage adds to a build, at both levels, beside the build's own (printed, not held:
/// a time is not a design guarantee; ESTIMATE of what is acceptable: a quarter of the build).
#[test]
#[ignore = "times the stage; run alone (--test-threads=1)"]
fn the_stages_time_beside_the_builds() {
    for sex in [Sex::Male, Sex::Female] {
        let man = Homo::new(&Body::typical(sex), &homo::SHAPING);
        for level in [1u32, 2] {
            let _ = build(&man, level).expect("warm");
            let t0 = std::time::Instant::now();
            let _ = build(&man, level).expect("body");
            let plain = t0.elapsed();
            let t1 = std::time::Instant::now();
            let (_, st) = build_with_trunk(&man, level, &BodyStyleOverrides::default(), TrunkFunction::ShiftedEllipse).expect("laid");
            let staged = t1.elapsed();
            log_line!(
                "TIME {sex:?} L{level}: the build {:.0} ms, with the stage {:.0} ms: the stage adds {:.0} ms ({:.0} per cent); {} heights cut for {} taken vertices",
                plain.as_secs_f64() * 1e3,
                staged.as_secs_f64() * 1e3,
                (staged.as_secs_f64() - plain.as_secs_f64()) * 1e3,
                100.0 * (staged.as_secs_f64() / plain.as_secs_f64() - 1.0),
                st.cuts,
                st.counts.taken
            );
        }
    }
}

// -------------------------------------------------------------------------------------------------
// 9. The probe: the base line the fit is judged against

/// A ring's own box: half-breadth, half-depth and middle.
fn ring_box(pos: &[D3], ring: &Ring) -> [f64; 4] {
    let e = ring.ids.iter().fold([f64::MAX, f64::MIN, f64::MAX, f64::MIN], |e, &i| {
        let p = pos[i];
        [e[0].min(p[0]), e[1].max(p[0]), e[2].min(p[2]), e[3].max(p[2])]
    });
    [0.5 * (e[1] - e[0]), 0.5 * (e[3] - e[2]), 0.5 * (e[0] + e[1]), 0.5 * (e[2] + e[3])]
}

/// One table: a line a ring, for a body at a level.
fn probe_table(label: &str, body: &Body, level: u32) -> String {
    let man = Homo::new(body, &homo::SHAPING);
    let f = figure(&man, level);
    let rings = rings(&f.mesh, &f.cage, level).expect("rings");
    let m = marks_of(&man, &f, level);
    let pos = positions(&f.mesh);
    let tris = triangles(&f.mesh);
    let axis = body_axis(&pos, &tris).expect("axis");
    let s = axis.stature;
    let mean_y: Vec<f64> = rings.iter().map(|r| r.ids.iter().map(|&i| pos[i][1]).sum::<f64>() / r.ids.len() as f64).collect();
    let nearest = |y: f64| (0..rings.len()).min_by(|&a, &b| (mean_y[a] - y).abs().total_cmp(&(mean_y[b] - y).abs())).unwrap_or(0);
    let (at_navel, at_chest) = (nearest(m.navel), nearest(m.chest));
    let mut frames = Frames::new(Sections::new(&pos, &tris));
    let mut out = String::new();
    out += &format!("# truncus probe: {label}, subdivision {level}; stature {:.1} mm (the figure's, floor to crown)\n", s * 1e3);
    for l in marks_lines(label, level, &m).lines() {
        out += &format!("# {l}\n");
    }
    out += &format!("# axis: ankles (y {:.1}, z {:.1}) to head (y {:.1}, z {:.1}) mm\n", axis.ankles[0] * 1e3, axis.ankles[1] * 1e3, axis.head[0] * 1e3, axis.head[1] * 1e3);
    out += "# a line a ring, from the crotch's seam up; lengths mm. h: the ring's mean height (lo, hi: its least and greatest); region, frac: of the three (crotch-seat, seat-waist, waist-armpit); b_p, d_p: the ring's own box (half-breadth, half-depth); back, front: the box's back and front less the body's axis there; beta: the share of the depth behind the axis; tape, full: the ring's convex hull's perimeter and over the ellipse of b_p, d_p; cut_tape, cut_full: the same of the level cut at h; n: vertices; order: rising in theta, each vertex in its own level's frame; mark: the ring nearest the navel's and the chest's rows\n";
    out += "ring\trow.step\th\tlo\thi\tregion\tfrac\tb_p\td_p\tback\tfront\tbeta\ttape\tfull\tcut_tape\tcut_full\tn\torder\tmark\n";
    for (ri, ring) in rings.iter().enumerate() {
        let [b, d, _, zc] = ring_box(&pos, ring);
        let h = mean_y[ri];
        let (lo, hi) = ring.ids.iter().fold((f64::MAX, f64::MIN), |(a, b), &i| (a.min(pos[i][1]), b.max(pos[i][1])));
        let ax = axis.z_at(h);
        let (back, front) = (zc - d - ax, zc + d - ax);
        let beta = (ax - (zc - d)) / (2.0 * d);
        let pts: Vec<[f64; 2]> = ring.ids.iter().map(|&i| [pos[i][0], pos[i][2]]).collect();
        let sec = section(&pts).expect("ring section");
        let cut = trunk_section(&pos, &tris, h).map(|(_, c)| c);
        let (region, frac) = region_of(h, &m).map_or(("-", f64::NAN), |(r, fr)| (r.name(), fr));
        let mark = match (ri == at_navel, ri == at_chest) {
            (true, _) => "navel",
            (_, true) => "chest",
            _ => "",
        };
        out += &format!(
            "{ri}\t{}.{}\t{:.1}\t{:.1}\t{:.1}\t{region}\t{frac:.3}\t{:.1}\t{:.1}\t{:.1}\t{:.1}\t{beta:.3}\t{:.1}\t{:.4}\t{}\t{}\t{}\t{}\t{mark}\n",
            ring.row,
            ring.step,
            h * 1e3,
            lo * 1e3,
            hi * 1e3,
            b * 1e3,
            d * 1e3,
            back * 1e3,
            front * 1e3,
            sec.tape * 1e3,
            sec.fullness,
            cut.map_or_else(|| "-".to_owned(), |c| format!("{:.1}", c.tape * 1e3)),
            cut.map_or_else(|| "-".to_owned(), |c| format!("{:.4}", c.fullness)),
            ring.ids.len(),
            if ring_in_order(&mut frames, &pos, ring) { "yes" } else { "NO" },
        );
    }
    out
}

/// The eight tables (four bodies, subdivision 1 and 2), each line prefixed with its file's name
/// (`PROBE <name>\t`) so that the run's log splits into the tables.
#[test]
#[ignore = "the probe: prints the eight tables"]
fn the_trunks_rings_measured() {
    for (label, body) in four_bodies() {
        for level in [1u32, 2] {
            let name = format!("{}-l{level}", label.replace(' ', "-"));
            for line in probe_table(label, &body, level).lines() {
                log_line!("PROBE {name}\t{line}");
            }
        }
    }
}

// -------------------------------------------------------------------------------------------------
// 10. The pictures of step 8: the mean man and woman laid on the shifted ellipse, written as GLBs
// for the looking tool's board (a check of the stage, not a body anyone keeps).

/// A GLB of one mesh named `body`: its positions and triangles, nothing else.
fn glb(positions: &[[f32; 3]], tris: &[[u32; 3]]) -> Vec<u8> {
    let mut bin: Vec<u8> = Vec::new();
    for p in positions {
        for v in p {
            bin.extend_from_slice(&v.to_le_bytes());
        }
    }
    let pos_len = bin.len();
    for t in tris {
        for i in t {
            bin.extend_from_slice(&i.to_le_bytes());
        }
    }
    let idx_len = bin.len() - pos_len;
    while !bin.len().is_multiple_of(4) {
        bin.push(0);
    }
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for p in positions {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let json = format!(
        concat!(
            r#"{{"asset":{{"version":"2.0","generator":"specula truncus test"}},"scene":0,"scenes":[{{"nodes":[0]}}],"nodes":[{{"mesh":0,"name":"body"}}],"#,
            r#""meshes":[{{"name":"body","primitives":[{{"attributes":{{"POSITION":0}},"indices":1}}]}}],"#,
            r#""buffers":[{{"byteLength":{}}}],"bufferViews":[{{"buffer":0,"byteOffset":0,"byteLength":{}}},{{"buffer":0,"byteOffset":{},"byteLength":{}}}],"#,
            r#""accessors":[{{"bufferView":0,"componentType":5126,"count":{},"type":"VEC3","min":[{},{},{}],"max":[{},{},{}]}},{{"bufferView":1,"componentType":5125,"count":{},"type":"SCALAR"}}]}}"#
        ),
        bin.len(),
        pos_len,
        pos_len,
        idx_len,
        positions.len(),
        lo[0],
        lo[1],
        lo[2],
        hi[0],
        hi[1],
        hi[2],
        tris.len() * 3
    );
    let mut js = json.into_bytes();
    while js.len() % 4 != 0 {
        js.push(b' ');
    }
    let total = 12 + 8 + js.len() + 8 + bin.len();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&(js.len() as u32).to_le_bytes());
    out.extend_from_slice(&0x4E4F_534Au32.to_le_bytes());
    out.extend_from_slice(&js);
    out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    out.extend_from_slice(&0x004E_4942u32.to_le_bytes());
    out.extend_from_slice(&bin);
    out
}

/// Writes `{male,female}-{ellipse,inside}-l{1,2}.glb` (the mean man and woman laid on the shifted
/// ellipse, and on it with the present inside kept, through the public build) into
/// `TRUNCUS_GLB_DIR`.
#[test]
#[ignore = "writes the pictures' GLBs (TRUNCUS_GLB_DIR)"]
fn the_ellipse_bodies_written_for_the_board() {
    let Ok(dir) = std::env::var("TRUNCUS_GLB_DIR") else {
        log_line!("TRUNCUS_GLB_DIR not set: nothing written");
        return;
    };
    for (sex, word) in [(Sex::Male, "male"), (Sex::Female, "female")] {
        let man = Homo::new(&Body::typical(sex), &homo::SHAPING);
        for level in [1u32, 2] {
            for (name, f) in [("ellipse", TrunkFunction::ShiftedEllipse), ("inside", TrunkFunction::ShiftedEllipseInsideKept)] {
                let (laid, st) = build_with_trunk(&man, level, &BodyStyleOverrides::default(), f).expect("laid");
                let path = format!("{dir}/{word}-{name}-l{level}.glb");
                std::fs::write(&path, glb(&laid.body.positions, &laid.body.tris)).expect("write");
                log_line!("GLB {path}: {} vertices, largest move {:.1} mm", laid.body.positions.len(), st.moved_max_m * 1e3);
            }
        }
    }
}

// -------------------------------------------------------------------------------------------------
// 11. The traced function (2.2, the fit, steps 1, 2, 3 and 5; T.2, 6v): its pieces, its pictures
// and its numbers

use super::functio::{limited, loop_at, tape, three_knot_slopes, TrunkFit, LOOP_POINTS};
use crate::homo::vestigium::{self, station_f, Table};

/// What the stage read laying a body on its traced function at a level, with the fades and with
/// every weight at 1 (the move the function asks of each taken vertex), and the fit.
struct Traced {
    fig: Fig,
    before: Vec<D3>,
    after: Vec<D3>,
    st: Staged,
    fit: TrunkFit,
    full: Vec<D3>,
}

fn traced(man: &Homo, level: u32) -> Traced {
    let tt = TracedTrunk::of(man).expect("traced function");
    let (fig, before, after, st) = staged(man, level, TrunkFunction::Surface(&tt), Weighting::Fades);
    let fit = tt.fit(&st.stats.landmarks).expect("fit");
    let (_, _, full, _) = staged(man, level, TrunkFunction::Surface(&tt), Weighting::One);
    Traced { fig, before, after, st, fit, full }
}

/// The mean man's figure at level 1, his landmarks and his function.
fn mean_man_fit() -> (Homo, TrunkLandmarks, TracedTrunk, TrunkFit) {
    let man = Homo::new(&Body::typical(Sex::Male), &homo::SHAPING);
    let m = marks_of(&man, &figure(&man, 1), 1);
    let tt = TracedTrunk::of(&man).expect("traced function");
    let fit = tt.fit(&m).expect("fit");
    (man, m, tt, fit)
}

/// The ellipse's perimeter by summing 200,000 chords (apart from the series the code uses).
fn ellipse_by_chords(b: f64, d: f64) -> f64 {
    let n = 200_000;
    let p = |i: usize| {
        let t = 2.0 * PI * i as f64 / n as f64;
        [b * t.sin(), d * t.cos()]
    };
    (0..n).map(|i| {
        let (a, c) = (p(i), p(i + 1));
        ((c[0] - a[0]).powi(2) + (c[1] - a[1]).powi(2)).sqrt()
    }).sum()
}

/// The landmark map sends our four landmarks to the table's four (step 1).
/// Seed: in `TracedTrunk::fit`, `waist: marks.waist` -> `waist: marks.navel`.
#[test]
fn the_traced_map_sends_our_four_landmarks_to_the_tables_four() {
    for (label, body) in four_bodies() {
        let man = Homo::new(&body, &homo::SHAPING);
        let m = marks_of(&man, &figure(&man, 1), 1);
        let tt = TracedTrunk::of(&man).expect("traced");
        let t = tt.table();
        let fit = tt.fit(&m).expect("fit");
        for (ours, theirs) in [(m.crotch, 0.0), (m.seat, t.seat_f), (m.waist, t.waist_f), (m.armpit, 1.0)] {
            assert!((fit.map.table_f(ours) - theirs).abs() < 1e-12, "{label}: {ours} went to {} not {theirs}", fit.map.table_f(ours));
        }
        // And the navel's and the chest's rows lie strictly between, read where the map puts them.
        assert!(fit.rows[1].f > t.seat_f && fit.rows[2].f > fit.rows[1].f && fit.rows[2].f < 1.0, "{label}");
        assert_eq!(tt.table_name(), if body.sex() == Sex::Male { "men" } else { "women" });
    }
}

/// The box at the three rows (6v and step 3), worked again apart from the code on the mean man:
/// at the seat's and the navel's rows the depth over the breadth is the survey's, and the table's
/// loop laid in the box is the survey's girth round; breadth and depth are `C_s / (F_tab(q) E(1,
/// q))` and `q` times it, with the ellipse's perimeter summed by chords and the hull taken by the
/// stage's own hull and summed here; at the chest's row the depth is the survey's half.
///
/// The mean man, worked (half-sizes, mm, at subdivision 1; the test prints them as WORKED):
/// - seat: the calipers' box 172.867 by 122.925, so `q` = 0.711097; the table's loop at the seat's
///   `f` in the box (1, q) has `F_tab` 1.045116; the survey's trio has `F_s` 1.089356; so the box is
///   the calipers' times `F_s / F_tab` = 1.04233: 180.184 by 128.128 (`k_b` 1.10821, `k_d` 1.17065);
/// - navel: calipers 163.219 by 118.887, `q` 0.728387, `F_tab` 1.030090, `F_s` 1.054772, factor
///   1.02396: 167.130 by 121.735 (`k_b` 1.23595, `k_d` 1.31357);
/// - chest: the survey's half-depth 126.924; the half-breadth whose hull is the girth (1,058.70)
///   round: 187.691 (the caliper's 144.721; `k_b` 1.10220, `k_d` 1.10826).
///
/// Seeds: `let q = depth / breadth` -> `breadth / depth` in `fit` (seat/navel proportion);
/// `let b = girth / (f_tab * e)` -> `girth / e` (no fullness); `let d = 0.5 * depth` (chest) ->
/// `let d = 0.5 * depth * 1.01`.
#[test]
fn the_traced_box_at_the_three_rows_is_6vs_and_the_chests_rule() {
    let (man, _m, tt, fit) = mean_man_fit();
    let sz = tt.sizes();
    let t = tt.table();
    for (name, row, [girth, breadth, depth]) in [("seat", fit.rows[0], sz.seat), ("navel", fit.rows[1], sz.navel)] {
        let pts = loop_at(t, row.f);
        let q = depth / breadth;
        let hull = convex_hull(&pts.iter().map(|p| [p[0], q * p[1]]).collect::<Vec<_>>());
        let hull_len = perimeter(&hull);
        let f_tab = hull_len / ellipse_by_chords(1.0, q);
        let b = girth / (f_tab * ellipse_by_chords(1.0, q));
        log_line!("WORKED {name}: q {q:.6}, F_tab {f_tab:.6}, F_s {:.6}, half-breadth {:.3} mm (calipers {:.3}), half-depth {:.3} mm (calipers {:.3}), k_b {:.5}, k_d {:.5}", girth / ellipse_by_chords(0.5 * breadth, 0.5 * depth), b * 1e3, 0.5 * breadth * 1e3, q * b * 1e3, 0.5 * depth * 1e3, row.k_b, row.k_d);
        assert!((row.b - b).abs() < 1e-7 && (row.d - q * b).abs() < 1e-7, "{name}: {} {} against {b} {}", row.b, row.d, q * b);
        assert!((row.d / row.b - q).abs() < 1e-12, "{name}: the survey's proportion");
        assert!((tape(&pts, row.b, row.d) - girth).abs() < 1e-9, "{name}: the tape is the girth");
        assert!((row.f_tab - f_tab).abs() < 1e-6 && (row.b / (0.5 * breadth) - row.f_s / row.f_tab).abs() < 1e-9, "{name}: the factor over the calipers is F_s / F_tab");
        let (b2, d2, _, f2) = fit.box_at(t, row.y);
        assert!((b2 - row.b).abs() < 1e-12 && (d2 - row.d).abs() < 1e-12 && f2 == row.f, "{name}: the box at the row is the row's");
    }
    let c = fit.rows[2];
    assert_eq!(c.d, 0.5 * sz.chest[1], "the chest's depth is the survey's");
    let (b2, d2, _, _) = fit.box_at(t, c.y);
    assert!((b2 - c.b).abs() < 1e-12 && (d2 - c.d).abs() < 1e-12);
    log_line!("WORKED chest: half-depth {:.3} mm, solved half-breadth {:.3} mm (caliper {:.3}), k_b {:.5}, k_d {:.5}", c.d * 1e3, c.b * 1e3, c.caliper_b * 1e3, c.k_b, c.k_d);
    // The table's half-sizes on our stature at a row are the table's shares times it.
    let (tb, td) = vestigium::half_sizes(t, fit.rows[1].f);
    assert!((fit.rows[1].table_b - tb * man.body().stature()).abs() < 1e-15 && (fit.rows[1].table_d - td * man.body().stature()).abs() < 1e-15);
}

/// The chest's bisection meets the tape: the solved half-breadth's hull is the girth round within
/// a micrometre, a micrometre either side brackets it, and on the mean woman the depth is her bust's.
/// Seed: `if tape(&pts, mid, d) < girth` -> `if tape(&pts, mid, d) > girth` in `fit`.
#[test]
fn the_chests_breadth_is_bisected_on_the_hulls_tape() {
    for sex in [Sex::Male, Sex::Female] {
        let man = Homo::new(&Body::typical(sex), &homo::SHAPING);
        let m = marks_of(&man, &figure(&man, 1), 1);
        let tt = TracedTrunk::of(&man).expect("traced");
        let fit = tt.fit(&m).expect("fit");
        let c = fit.rows[2];
        let pts = loop_at(tt.table(), c.f);
        let girth = tt.sizes().chest[0];
        assert!((tape(&pts, c.b, c.d) - girth).abs() < 1e-6, "{sex:?}: {} against {girth}", tape(&pts, c.b, c.d));
        assert!(tape(&pts, c.b - 1e-6, c.d) < girth && tape(&pts, c.b + 1e-6, c.d) > girth, "{sex:?}");
        log_line!("CHEST {sex:?}: half-breadth {:.2} mm, half-depth {:.2} mm, tape {:.2} mm, girth {:.2} mm", c.b * 1e3, c.d * 1e3, c.tape * 1e3, girth * 1e3);
    }
}

/// Front to back, one rule at every level (step 2): the back's line is `axis - 2 beta d` and the
/// front's the back's plus `2 d`, `beta` the table's at the mapped height.
/// Seed: in `box_at`, `d * (1.0 - 2.0 * beta)` -> `d * (1.0 - beta)`.
#[test]
fn beta_divides_the_depth_about_the_axis_at_every_level() {
    let (_man, m, tt, fit) = mean_man_fit();
    let t = tt.table();
    for k in 1..60 {
        let y = m.crotch + (m.armpit - m.crotch) * k as f64 / 60.0;
        let (_, d, zc, f) = fit.box_at(t, y);
        let (back, front) = (zc - d, zc + d);
        let beta = vestigium::beta(t, f);
        assert!(((m.axis_z(y) - back) - 2.0 * beta * d).abs() < 1e-12, "at {y}: the back stands {} behind the axis, not {}", m.axis_z(y) - back, 2.0 * beta * d);
        assert!(((front - back) - 2.0 * d).abs() < 1e-12);
    }
}

/// The box's run between the rows (step 2): level half-breadth from the crotch to the seat,
/// no slope of the half-breadth just above the seat unless the limit held (then the slope left is
/// the one printed), `k_d` level below the seat, `k` level above the chest's row with no slope at
/// it, and the cubic's limit.
/// Seeds: `let b = if y < r[0].y { r[0].b }` -> `if y < r[0].y { r[0].k_b * tb * s }` (the breadth
/// not level below the seat); `three_knot_slopes(ys, .., seat_slope_wanted)` -> `.., 0.0)` for
/// `slopes_b` (no slope wanted); `[a, b, c]` -> `[a, b, limited(1.0, s1)]` (a slope at the chest).
#[test]
fn the_box_runs_level_below_the_seat_and_above_the_chest_and_smooth_between() {
    for (label, body) in four_bodies() {
        let man = Homo::new(&body, &homo::SHAPING);
        let m = marks_of(&man, &figure(&man, 1), 1);
        let tt = TracedTrunk::of(&man).expect("traced");
        let t = tt.table();
        let fit = tt.fit(&m).expect("fit");
        let r = fit.rows;
        let bx = |y: f64| fit.box_at(t, y);
        for k in 0..20 {
            let y = m.crotch + (r[0].y - m.crotch) * k as f64 / 20.0;
            assert_eq!(bx(y).0, r[0].b, "{label}: the breadth below the seat is the seat's");
            let (_, td) = vestigium::half_sizes(t, fit.map.table_f(y));
            assert!((bx(y).1 - r[0].k_d * td * m.stature).abs() < 1e-15, "{label}: k_d level below the seat");
        }
        let h = 1e-6;
        let left = (bx(r[0].y + h).0 - r[0].b) / h;
        assert!((left - fit.seat_breadth_slope).abs() < 1e-4, "{label}: the breadth's slope above the seat {left} against {}", fit.seat_breadth_slope);
        if fit.slopes_b[0] == fit.seat_slope_wanted {
            assert!(left.abs() < 1e-4, "{label}: the breadth has a slope {left} at the seat");
        }
        assert_eq!((fit.slopes_b[2], fit.slopes_d[2], fit.slopes_d[0]), (0.0, 0.0, 0.0), "{label}");
        let kb_at = |y: f64| {
            let (tb, _) = vestigium::half_sizes(t, fit.map.table_f(y));
            bx(y).0 / (tb * m.stature)
        };
        for y in [r[2].y, r[2].y + 0.3 * (m.armpit - r[2].y), m.armpit - 1e-4] {
            assert!((kb_at(y) - r[2].k_b).abs() < 1e-12, "{label}: k_b level above the chest's row");
        }
        assert!(((kb_at(r[2].y - h) - r[2].k_b) / h).abs() < 1e-3, "{label}: no slope at the chest's row");
        // Between the rows the cubic stays within its knots' values on each piece (monotone).
        for i in 0..2 {
            let (lo, hi) = (r[i].k_b.min(r[i + 1].k_b), r[i].k_b.max(r[i + 1].k_b));
            for q in 1..50 {
                let y = r[i].y + (r[i + 1].y - r[i].y) * q as f64 / 50.0;
                let v = kb_at(y);
                assert!(v >= lo - 1e-12 && v <= hi + 1e-12, "{label}: k_b {v} outside {lo}..{hi}");
            }
        }
        log_line!(
            "BOX {label} L1: k_b {:.4} {:.4} {:.4}, k_d {:.4} {:.4} {:.4}; k_b's slope at the seat wanted {:.4} /m, laid {:.4} /m; the breadth's slope left there {:.5}",
            r[0].k_b, r[1].k_b, r[2].k_b, r[0].k_d, r[1].k_d, r[2].k_d, fit.seat_slope_wanted, fit.slopes_b[0], fit.seat_breadth_slope
        );
    }
    // The limit, by itself.
    assert_eq!(limited(1.0, 0.0), 0.0);
    assert_eq!(limited(-1.0, 2.0), 0.0);
    assert_eq!(limited(7.0, 2.0), 6.0);
    assert_eq!(limited(-7.0, -2.0), -6.0);
    assert_eq!(limited(1.5, 2.0), 1.5);
    let s = three_knot_slopes([0.0, 1.0, 2.0], [1.0, 2.0, 1.5], 9.0);
    assert_eq!(s, [3.0, 0.0, 0.0], "a hump: no slope at its top; the first slope limited to 3 times the secant");
}

/// The table's loop as laid is the reader's own: at every point `rho` is [`vestigium::rho`] at its
/// angle, linearly between the table's angles; and the reader's slope along `f` is its cubic's.
/// Seeds: `let kk = if k > LOOP_POINTS / 2 { LOOP_POINTS - k } else { k }` -> `let kk = k % (LOOP_POINTS / 2)`;
/// `(6.0 * t * t - 6.0 * t)` -> `(6.0 * t * t + 6.0 * t)` in `along_slope`.
#[test]
fn the_laid_loop_is_the_tables_reading_and_the_slope_its_cubics() {
    let t = &vestigium::truncus_data::WOMEN;
    for f in [0.0, 0.013, 0.3, 0.6372, 0.84, 0.97, 1.0] {
        let pts = loop_at(t, f);
        assert_eq!(pts.len(), LOOP_POINTS);
        for (k, p) in pts.iter().enumerate() {
            let th = 2.0 * PI * k as f64 / LOOP_POINTS as f64;
            let r = (p[0] * p[0] + p[1] * p[1]).sqrt();
            assert!((r - vestigium::rho(t, f, th)).abs() < 1e-12, "f {f}, point {k}: {r} against {}", vestigium::rho(t, f, th));
            assert!((angle(*p) - th).abs() < 1e-9 || r == 0.0, "f {f}, point {k}: on its own ray");
        }
    }
    for f in [0.0105, 0.2, 0.5, 0.77, 0.95] {
        let h = 1e-6;
        let (b1, d1) = vestigium::half_sizes(t, f + h);
        let (b0, d0) = vestigium::half_sizes(t, f - h);
        let (sb, sd) = vestigium::half_sizes_slope(t, f);
        assert!((sb - (b1 - b0) / (2.0 * h)).abs() < 1e-6 && (sd - (d1 - d0) / (2.0 * h)).abs() < 1e-6, "f {f}: {sb} {sd}");
    }
    assert_eq!(vestigium::half_sizes_slope(t, 0.0), (0.0, 0.0));
    assert_eq!(vestigium::half_sizes_slope(t, 1.0), (0.0, 0.0));
}

/// A body whose table is not traced is refused, by the table's name (no function is laid).
/// Seed: `if table.stations.iter().any(|s| !(s.b > 0.0 && s.d > 0.0))` -> `.all(..)`.
#[test]
fn an_untraced_table_is_refused_by_name() {
    static HALF: OnceLock<Table> = OnceLock::new();
    let man = Homo::new(&Body::typical(Sex::Female), &homo::SHAPING);
    match TracedTrunk::with_table(&man, &Table::UNTRACED, "untraced test") {
        Err(TruncusError::Untraced { table }) => assert_eq!(table, "untraced test"),
        other => panic!("not refused: {:?}", other.map(|t| t.table_name())),
    }
    // A table with one station of no size is not a traced table either.
    let half = HALF.get_or_init(|| {
        let mut t = vestigium::truncus_data::WOMEN.clone();
        t.stations[40].b = 0.0;
        t
    });
    assert!(matches!(TracedTrunk::with_table(&man, half, "one station"), Err(TruncusError::Untraced { table: "one station" })));
    assert!(TracedTrunk::with_table(&man, &vestigium::truncus_data::WOMEN, "women").is_ok());
    let e = TruncusError::Untraced { table: "women" };
    assert!(e.to_string().contains("women's table is not traced"), "{e}");
}

/// The traced function laid on the mean man and woman through the public build: it moves the
/// trunk, changes no skin weight and leaves every other vertex.
#[test]
fn the_traced_function_lays_through_the_public_build_and_changes_no_skin_weight() {
    for sex in [Sex::Male, Sex::Female] {
        let man = Homo::new(&Body::typical(sex), &homo::SHAPING);
        let tt = TracedTrunk::of(&man).expect("traced");
        let plain = build(&man, 1).expect("body");
        let (laid, st) = build_with_trunk(&man, 1, &BodyStyleOverrides::default(), TrunkFunction::Surface(&tt)).expect("laid");
        assert!(st.moved > 100 && st.moved_max_m > 0.002, "{sex:?}: {} moved, {} m", st.moved, st.moved_max_m);
        log_line!("TRACED {sex:?} L1: moved {}, unread {}, not star-shaped {}, largest move {:.1} mm", st.moved, st.unread, st.not_star, st.moved_max_m * 1e3);
        assert_eq!(plain.body_joints, laid.body_joints);
        assert_eq!(plain.body_weights, laid.body_weights);
        let m = st.landmarks;
        for (a, b) in plain.body.positions.iter().zip(&laid.body.positions) {
            let y = f64::from(a[1]);
            if y <= m.crotch - 1e-6 || y >= m.armpit + 1e-6 {
                assert_eq!(a, b, "{sex:?}: a vertex outside the trunk's levels moved");
            }
        }
    }
}

/// Writes `{male,female,leanmale,leanfemale}-traced-l{1,2}.glb` (the four bodies laid on the
/// traced function, through the public build) into `TRUNCUS_GLB_DIR`.
#[test]
#[ignore = "writes the traced bodies' GLBs (TRUNCUS_GLB_DIR)"]
fn the_traced_bodies_written_for_the_board() {
    let Ok(dir) = std::env::var("TRUNCUS_GLB_DIR") else {
        log_line!("TRUNCUS_GLB_DIR not set: nothing written");
        return;
    };
    for (label, body) in four_bodies() {
        let man = Homo::new(&body, &homo::SHAPING);
        let word = label.replace("lean ", "lean").replace("woman", "female").replace("man", "male");
        let tt = TracedTrunk::of(&man).expect("traced");
        for level in [1u32, 2] {
            let (laid, st) = build_with_trunk(&man, level, &BodyStyleOverrides::default(), TrunkFunction::Surface(&tt)).expect("laid");
            let path = format!("{dir}/{word}-traced-l{level}.glb");
            std::fs::write(&path, glb(&laid.body.positions, &laid.body.tris)).expect("write");
            log_line!("GLB {path}: {} vertices, moved {}, unread {}, not star-shaped {}, largest move {:.1} mm", laid.body.positions.len(), st.moved, st.unread, st.not_star, st.moved_max_m * 1e3);
        }
    }
}

// ---- the numbers (the brief's ten questions), printed as tables, a prefix a question ----

/// The trunk's section at `y` of a figure through its index.
fn sect(sec: &Sections, y: f64) -> Option<Section> {
    section(&sec.trunk_loop(y)?.pts)
}

/// The worst crease excess at `e` (the crease test's measure) on the figure and on today's.
fn crease_at(sec: &Sections, sec0: &Sections, e: f64, h: f64) -> (Option<f64>, Option<f64>) {
    let (mut worst, mut worst0) = (None::<f64>, None::<f64>);
    for k in 0..24 {
        let th = k as f64 * PI / 12.0;
        if let (Some(t), Some(lo), Some(hi)) = (turn_at(sec, e, h, th), turn_at(sec, e - h, h, th), turn_at(sec, e + h, h, th)) {
            worst = Some(worst.map_or(t - lo.max(hi), |w| w.max(t - lo.max(hi))));
        }
        if let (Some(t), Some(lo), Some(hi)) = (turn_at(sec0, e, h, th), turn_at(sec0, e - h, h, th), turn_at(sec0, e + h, h, th)) {
            worst0 = Some(worst0.map_or(t - lo.max(hi), |w| w.max(t - lo.max(hi))));
        }
    }
    (worst, worst0)
}

/// The greatest rise of evenly spaced samples over the straight line between the first and the
/// last (`None` where any is missing).
fn bulge(v: &[Option<f64>]) -> Option<f64> {
    let n = v.len() - 1;
    let (a, b) = ((*v.first()?)?, (*v.last()?)?);
    let mut most = f64::MIN;
    for (k, x) in v.iter().enumerate().take(n).skip(1) {
        most = most.max((*x)? - (a + (b - a) * k as f64 / n as f64));
    }
    Some(most)
}

fn opt(v: Option<f64>, digits: usize) -> String {
    v.map_or_else(|| "-".to_owned(), |v| format!("{v:+.digits$}"))
}

/// The greatest exterior turn (degrees) of the trunk's loop at `y` at a point within `lo..hi` of
/// `theta` (degrees, either side) in its level frame.
fn corner_at(sec: &Sections, y: f64, lo: f64, hi: f64) -> Option<f64> {
    let lv = Level::at(sec, y)?;
    let n = lv.q.len();
    let real: Vec<[f64; 2]> = lv.q.iter().map(|q| [q[0] * lv.b, q[1] * lv.d]).collect();
    let mut worst: Option<f64> = None;
    for i in 0..n {
        let deg = angle(lv.q[i]).to_degrees();
        let fold = if deg > 180.0 { 360.0 - deg } else { deg };
        if fold < lo || fold > hi {
            continue;
        }
        let (a, b, c) = (real[(i + n - 1) % n], real[i], real[(i + 1) % n]);
        let (u, v) = ([b[0] - a[0], b[1] - a[1]], [c[0] - b[0], c[1] - b[1]]);
        if u[0].hypot(u[1]) < 1e-7 || v[0].hypot(v[1]) < 1e-7 {
            continue;
        }
        let turn = (u[0] * v[1] - u[1] * v[0]).atan2(u[0] * v[0] + u[1] * v[1]).abs().to_degrees();
        worst = Some(worst.map_or(turn, |w| w.max(turn)));
    }
    worst
}

/// The brief's ten questions on the four bodies at both levels: one table a question, each line
/// prefixed with `N<k> ` so that the run's log splits into the tables.
#[test]
#[ignore = "prints the traced function's numbers (the brief's ten tables)"]
fn the_traced_trunks_numbers_printed() {
    log_line!("N1 | body | L | row | weight | tape mm | over girth % | today tape | today % | 2b mm | 2d mm | today 2b | today 2d | 6v/rule 2b | 6v/rule 2d | calipers 2b | calipers 2d | d/b | survey q | today d/b | F_s/F_tab | k_b | k_d | today k_b | today k_d | function's own tape | other choice's tape |");
    log_line!("N1 |---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|");
    log_line!("N2 | body | L | waist girth / navel girth | today | least breadth at (share of S) | minus placed waist mm | today at | today minus | greatest breadth seat-navel / hip breadth | today | greatest depth crotch-navel / buttock depth | today | breadth slope left at the seat |");
    log_line!("N2 |---|---|---|---|---|---|---|---|---|---|---|---|---|");
    log_line!("N3 | body | L | fade | from mm | to mm | length mm | M mm | atan(1.5 M / L) deg | M on the 24 lines (0, 15, .. 345 deg), mm | crease worst excess deg at its low end (today) | at its high end (today) |");
    log_line!("N3 |---|---|---|---|---|---|---|---|---|---|---|");
    log_line!("N4 | body | L | y_s - crotch mm | taken with w > 0 on cuts not star-shaped | 0.5 mm cuts not star-shaped crotch to seat | station 0: height mm over crotch, weight | station 1 | station 2 | greatest move below the seat mm |");
    log_line!("N4 |---|---|---|---|---|---|---|---|---|");
    log_line!("N5 | body | L | joint | height mm | inside before mm | inside after mm |");
    log_line!("N5 |---|---|---|---|---|---|");
    log_line!("N6 | body | L | left arm least gap before mm (at mm) | after | right arm before | after | contact |");
    log_line!("N6 |---|---|---|---|---|---|---|");
    log_line!("N7 | body | L | triangles with a taken vertex | least cosine of the turn | least area / before | split the other way (public build) | joints and weights equal (public build) |");
    log_line!("N7 |---|---|---|---|---|---|---|");
    log_line!("N8 | body | L | ring | height mm | f | table bands with inside > 0.02 of the box (deg, folded) | table's greatest inside there | ring vertices | of them in the bands | ours after: greatest inside in the bands |");
    log_line!("N8 |---|---|---|---|---|---|---|---|---|---|---|");
    log_line!("N9 | body | L | table f | our height mm (share of S) | weight | table rho at the front | table's greatest rho 0-45 deg | ours before: front, greatest 0-45 | ours after: front, greatest 0-45 |");
    log_line!("N9 |---|---|---|---|---|---|---|---|---|");
    log_line!("N10 | body | L | what | before | after |");
    log_line!("N10 |---|---|---|---|---|---|");
    for (label, body) in four_bodies() {
        let man = Homo::new(&body, &homo::SHAPING);
        for level in [1u32, 2] {
            let tr = traced(&man, level);
            let m = tr.st.stats.landmarks;
            let s = m.stature;
            let tt = TracedTrunk::of(&man).expect("traced");
            let t = tt.table();
            let fit = &tr.fit;
            let (sec0, sec1) = (Sections::new(&tr.before, &tr.st.tris), Sections::new(&tr.after, &tr.st.tris));
            let mm = |v: f64| format!("{:.1}", v * 1e3);
            // 1. Sizes at the rows.
            for (name, row) in ["seat", "navel", "chest"].iter().zip(fit.rows) {
                let (a, b) = (sect(&sec1, row.y), sect(&sec0, row.y));
                let (Some(a), Some(b)) = (a, b) else {
                    log_line!("N1 | {label} | {level} | {name} | no cut |");
                    continue;
                };
                let survey_q = if *name == "chest" { f64::NAN } else { row.caliper_d / row.caliper_b };
                log_line!(
                    "N1 | {label} | {level} | {name} | {:.3} | {} | {:+.2} | {} | {:+.2} | {} | {} | {} | {} | {} | {} | {} | {} | {:.4} | {:.4} | {:.4} | {:.4} | {:.4} | {:.4} | {:.4} | {:.4} | {} | {} |",
                    weight(row.y, &m),
                    mm(a.tape),
                    100.0 * (a.tape / row.girth - 1.0),
                    mm(b.tape),
                    100.0 * (b.tape / row.girth - 1.0),
                    mm(2.0 * a.b),
                    mm(2.0 * a.d),
                    mm(2.0 * b.b),
                    mm(2.0 * b.d),
                    mm(2.0 * row.b),
                    mm(2.0 * row.d),
                    mm(2.0 * row.caliper_b),
                    mm(2.0 * row.caliper_d),
                    a.d / a.b,
                    survey_q,
                    b.d / b.b,
                    row.f_s / row.f_tab,
                    row.k_b,
                    row.k_d,
                    b.b / row.table_b,
                    b.d / row.table_d,
                    mm(row.tape),
                    if row.f_s.is_finite() { mm(row.calipers_tape()) } else { "-".to_owned() },
                );
            }
            // 2. The waist.
            let girth_ratio = |sec: &Sections| Some(sect(sec, m.waist)?.tape / sect(sec, m.navel)?.tape);
            let scan = |sec: &Sections, lo: f64, hi: f64, of: &dyn Fn(&Section) -> f64, least: bool| {
                let mut best: Option<(f64, f64)> = None;
                let n = ((hi - lo) / 0.001) as usize;
                for k in 0..=n {
                    let y = lo + (hi - lo) * k as f64 / n.max(1) as f64;
                    if let Some(c) = sect(sec, y) {
                        let v = of(&c);
                        if best.is_none_or(|(b, _)| if least { v < b } else { v > b }) {
                            best = Some((v, y));
                        }
                    }
                }
                best
            };
            let way = m.armpit - m.crotch;
            let (w_lo, w_hi) = (m.crotch + 0.25 * way, m.crotch + 0.75 * way);
            let br = |c: &Section| 2.0 * c.b;
            let dp = |c: &Section| 2.0 * c.d;
            let (hip_b, butt_d) = (2.0 * fit.rows[0].caliper_b, 2.0 * fit.rows[0].caliper_d);
            let least1 = scan(&sec1, w_lo, w_hi, &br, true);
            let least0 = scan(&sec0, w_lo, w_hi, &br, true);
            let fmt_least = |l: Option<(f64, f64)>| l.map_or_else(|| "- | -".to_owned(), |(_, y)| format!("{:.4} | {:+.1}", y / s, (y - m.waist) * 1e3));
            log_line!(
                "N2 | {label} | {level} | {} | {} | {} | {} | {} | {} | {} | {} | {:.5} |",
                girth_ratio(&sec1).map_or("-".to_owned(), |v| format!("{v:.4}")),
                girth_ratio(&sec0).map_or("-".to_owned(), |v| format!("{v:.4}")),
                fmt_least(least1),
                fmt_least(least0),
                scan(&sec1, m.seat, m.navel, &br, false).map_or("-".to_owned(), |(v, y)| format!("{:.4} (at {:.1} mm over the seat)", v / hip_b, (y - m.seat) * 1e3)),
                scan(&sec0, m.seat, m.navel, &br, false).map_or("-".to_owned(), |(v, y)| format!("{:.4} (at {:.1})", v / hip_b, (y - m.seat) * 1e3)),
                scan(&sec1, m.crotch + 0.001, m.navel, &dp, false).map_or("-".to_owned(), |(v, y)| format!("{:.4} (at {:.1} mm over the crotch)", v / butt_d, (y - m.crotch) * 1e3)),
                scan(&sec0, m.crotch + 0.001, m.navel, &dp, false).map_or("-".to_owned(), |(v, y)| format!("{:.4} (at {:.1})", v / butt_d, (y - m.crotch) * 1e3)),
                fit.seat_breadth_slope,
            );
            // 3. The fades.
            let top = upper_fade_from(&m);
            let h = 0.004 * s;
            for (fade, lo, hi) in [("lower", m.star_from, m.seat), ("upper", top, m.armpit)] {
                let mut lines = [0.0f64; 24];
                let mut big = 0.0f64;
                for l in tr.st.laid.iter().filter(|l| l.y > lo && l.y < hi && l.theta.is_finite()) {
                    let mv = moved_xz(tr.before[l.vid], tr.full[l.vid]);
                    big = big.max(mv);
                    let k = ((l.theta / (PI / 12.0)) as usize).min(23);
                    lines[k] = lines[k].max(mv);
                }
                let (c_lo, c_lo0) = crease_at(&sec1, &sec0, lo, h);
                let (c_hi, c_hi0) = crease_at(&sec1, &sec0, hi, h);
                log_line!(
                    "N3 | {label} | {level} | {fade} | {} | {} | {} | {} | {:.1} | {} | {} ({}) | {} ({}) |",
                    mm(lo),
                    mm(hi),
                    mm(hi - lo),
                    mm(big),
                    (1.5 * big / (hi - lo)).atan().to_degrees(),
                    lines.iter().map(|v| format!("{:.1}", v * 1e3)).collect::<Vec<_>>().join(" "),
                    opt(c_lo, 1),
                    opt(c_lo0, 1),
                    opt(c_hi, 1),
                    opt(c_hi0, 1)
                );
            }
            let (c, c0) = crease_at(&sec1, &sec0, m.chest, h);
            log_line!("N3 | {label} | {level} | the chest's row | {} | | | | | | {} ({}) | |", mm(m.chest), opt(c, 1), opt(c0, 1));
            // 4. The lowest stations.
            let mut cuts_bad = 0;
            let mut k = 0usize;
            loop {
                let y = m.crotch + STAR_STEP * k as f64;
                if y >= m.seat {
                    break;
                }
                if !Level::at(&sec0, y).is_some_and(|l| l.star) {
                    cuts_bad += 1;
                }
                k += 1;
            }
            let st_at = |i: usize| {
                let y = fit.map.height_of(station_f(i));
                format!("{:.2}, {:.5}", (y - m.crotch) * 1e3, weight(y, &m))
            };
            let below = tr.st.laid.iter().filter(|l| l.y < m.seat).map(|l| moved_xz(tr.before[l.vid], tr.after[l.vid])).fold(0.0f64, f64::max);
            log_line!("N4 | {label} | {level} | {:.2} | {} | {cuts_bad} | {} | {} | {} | {} |", (m.star_from - m.crotch) * 1e3, tr.st.stats.not_star, st_at(0), st_at(1), st_at(2), mm(below));
            // 5. Joints.
            let joints = [("pelvis", tr.fig.sk.pelvis), ("spine (waist)", tr.fig.sk.waist), ("chest", tr.fig.sk.chest)];
            for (name, j) in joints {
                let depth = |sec: &Sections| {
                    sec.trunk_loop(j[1]).map(|l| {
                        let d = to_loop(&l.pts, [j[0], j[2]]);
                        if inside(&l.pts, [j[0], j[2]]) { d } else { -d }
                    })
                };
                log_line!("N5 | {label} | {level} | {name} | {} | {} | {} |", mm(j[1]), depth(&sec0).map_or("-".to_owned(), mm), depth(&sec1).map_or("-".to_owned(), mm));
            }
            // 6. Arms.
            let (ab, aa) = (arm_gaps(&sec0, &m), arm_gaps(&sec1, &m));
            let g = |x: (f64, f64)| format!("{:.1} ({:.0})", x.0 * 1e3, x.1 * 1e3);
            let contact: Vec<String> = [("left", aa[0]), ("right", aa[1])].iter().filter(|(_, x)| x.0 <= 0.0).map(|(n, x)| format!("{n} at {:.0} mm", x.1 * 1e3)).collect();
            log_line!("N6 | {label} | {level} | {} | {} | {} | {} | {} |", g(ab[0]), g(aa[0]), g(ab[1]), g(aa[1]), if contact.is_empty() { "none".to_owned() } else { contact.join(", ") });
            // 7. Turn-over, and the public build's skin.
            let taken: BTreeSet<usize> = tr.st.laid.iter().map(|l| l.vid).collect();
            let (mut looked, mut least_dot, mut least_area) = (0usize, 1.0f64, f64::MAX);
            for tri in &tr.st.tris {
                if !tri.iter().any(|v| taken.contains(v)) {
                    continue;
                }
                let n0 = cross3(sub3(tr.before[tri[1]], tr.before[tri[0]]), sub3(tr.before[tri[2]], tr.before[tri[0]]));
                let n1 = cross3(sub3(tr.after[tri[1]], tr.after[tri[0]]), sub3(tr.after[tri[2]], tr.after[tri[0]]));
                looked += 1;
                least_dot = least_dot.min(dot3(n0, n1) / (norm3(n0) * norm3(n1)));
                least_area = least_area.min(norm3(n1) / norm3(n0));
            }
            let plain = build(&man, level).expect("body");
            let (laid, _) = build_with_trunk(&man, level, &BodyStyleOverrides::default(), TrunkFunction::Surface(&tt)).expect("laid");
            let split: Vec<usize> = (0..plain.body.tris.len()).filter(|&i| plain.body.tris[i] != laid.body.tris[i]).collect();
            let skin_same = plain.body_joints == laid.body_joints && plain.body_weights == laid.body_weights;
            log_line!("N7 | {label} | {level} | {looked} | {least_dot:.4} | {least_area:.3} | {} | {skin_same} |", split.len());
            // 8. The cleft and the midline forms, at the rings between the crotch and the waist.
            let mut frames1 = Frames::new(Sections::new(&tr.after, &tr.st.tris));
            for (ri, ring) in tr.st.rings.iter().enumerate() {
                let ym = ring.ids.iter().map(|&i| tr.before[i][1]).sum::<f64>() / ring.ids.len() as f64;
                if !(ym > m.crotch && ym < m.waist) {
                    continue;
                }
                let f = fit.map.table_f(ym);
                let pts = loop_at(t, f);
                let hull = convex_hull(&pts);
                let deep = |deg: f64| {
                    let th = deg.to_radians();
                    match (outermost(&hull, th), outermost(&pts, th)) {
                        (Some(hh), Some(r)) => (hh - r).max(0.0),
                        _ => 0.0,
                    }
                };
                let mut bands: Vec<[f64; 2]> = Vec::new();
                let mut greatest = 0.0f64;
                for k in 0..=360 {
                    let deg = 0.5 * k as f64;
                    let v = deep(deg);
                    if v > 0.02 {
                        greatest = greatest.max(v);
                        match bands.last_mut() {
                            Some(b) if (deg - b[1]) < 0.75 => b[1] = deg,
                            _ => bands.push([deg, deg]),
                        }
                    }
                }
                let in_band = |deg: f64| bands.iter().any(|b| deg >= b[0] - 0.25 && deg <= b[1] + 0.25);
                let mut n_in = 0;
                let mut ours = 0.0f64;
                for &v in &ring.ids {
                    let l = tr.st.laid.iter().find(|l| l.vid == v);
                    let Some(l) = l else { continue };
                    if !l.theta.is_finite() {
                        continue;
                    }
                    let deg = l.theta.to_degrees();
                    let fold = if deg > 180.0 { 360.0 - deg } else { deg };
                    if in_band(fold) {
                        n_in += 1;
                        if let Some(lv) = frames1.at(tr.after[v][1]) {
                            let a = tr.after[v];
                            let q = lv.place(a[0], a[2]);
                            if let Some(d) = lv.inside(angle(q)) {
                                ours = ours.max(d);
                            }
                        }
                    }
                }
                let bands_s = if bands.is_empty() { "none".to_owned() } else { bands.iter().map(|b| format!("{:.1}-{:.1}", b[0], b[1])).collect::<Vec<_>>().join(", ") };
                log_line!("N8 | {label} | {level} | {ri} | {} | {f:.4} | {bands_s} | {greatest:.3} | {} | {n_in} | {ours:.3} |", mm(ym), ring.ids.len());
            }
            // 9. A woman's chest.
            if body.sex() == Sex::Female {
                for ft in [0.82, 0.84, 0.86, 0.90] {
                    let y = fit.map.height_of(ft);
                    let pts = loop_at(t, ft);
                    let front_max = |r: &dyn Fn(f64) -> Option<f64>| {
                        let f0 = r(0.0);
                        let mx = (0..=90).filter_map(|k| r((0.5 * k as f64).to_radians())).fold(f64::MIN, f64::max);
                        format!("{}, {:.4}", f0.map_or("-".to_owned(), |v| format!("{v:.4}")), mx)
                    };
                    let ours = |sec: &Sections| match Level::at(sec, y) {
                        Some(lv) => front_max(&|th| lv.outline(th)),
                        None => "-".to_owned(),
                    };
                    log_line!(
                        "N9 | {label} | {level} | {ft:.2} | {} ({:.4}) | {:.3} | {:.4} | {} | {} | {} |",
                        mm(y),
                        y / s,
                        weight(y, &m),
                        vestigium::rho(t, ft, 0.0),
                        front_max(&|th| outermost(&pts, th)).split(", ").nth(1).unwrap_or("-"),
                        ours(&sec0),
                        ours(&sec1)
                    );
                }
                let (lo, hi) = (m.chest - 0.05 * s, m.armpit);
                let moved: Vec<f64> = tr
                    .st
                    .laid
                    .iter()
                    .filter(|l| l.y >= lo && l.y <= hi && l.theta.is_finite() && (l.theta <= 60f64.to_radians() || l.theta >= 300f64.to_radians()))
                    .map(|l| moved_xz(tr.before[l.vid], tr.after[l.vid]))
                    .collect();
                log_line!(
                    "N9 | {label} | {level} | the bust's place (front within 60 deg, {} to {} mm) | moved over 1 mm: {} of {} | greatest move {} mm | | | | |",
                    mm(lo),
                    mm(hi),
                    moved.iter().filter(|&&v| v > 0.001).count(),
                    moved.len(),
                    mm(moved.iter().copied().fold(0.0, f64::max))
                );
            }
            // 10. What a reader of the ellipse boards saw.
            // (a) A lump behind the arm, from the side, 0.72 to 0.78 of stature: the trunk's back
            // line (its least z) and its outline at 135 degrees, against the straight line between
            // the window's ends, the greatest bulge outward.
            let ys: Vec<f64> = (0..=60).map(|k| 0.72 * s + 0.06 * s * k as f64 / 60.0).collect();
            let back = |sec: &Sections| ys.iter().map(|&y| sec.trunk_loop(y).map(|l| -l.extent()[2])).collect::<Vec<_>>();
            let at135 = |sec: &Sections| {
                ys.iter()
                    .map(|&y| {
                        let lv = Level::at(sec, y)?;
                        let th = 135f64.to_radians();
                        Some(lv.outline(th)? * unit_length(lv.b, lv.d, th))
                    })
                    .collect::<Vec<_>>()
            };
            let mmo = |v: Option<f64>| v.map_or("-".to_owned(), |v| format!("{:+.1} mm", v * 1e3));
            log_line!("N10 | {label} | {level} | (a) the back line's greatest bulge out of its chord, 0.72-0.78 S | {} | {} |", mmo(bulge(&back(&sec0))), mmo(bulge(&back(&sec1))));
            log_line!("N10 | {label} | {level} | (a) the outline at 135 deg, greatest bulge out of its chord, 0.72-0.78 S | {} | {} |", mmo(bulge(&at135(&sec0))), mmo(bulge(&at135(&sec1))));
            // (b) The front near 0.74 of stature: the front middle line's greatest turn over 2 mm
            // steps from 0.72 to 0.76, and the triangles there split the other way.
            let front_turn = |sec: &Sections| {
                let mut most = f64::MIN;
                let mut k = 0;
                loop {
                    let y = 0.72 * s + 0.002 * k as f64;
                    if y > 0.76 * s {
                        break;
                    }
                    if let Some(t) = turn_at(sec, y, 0.002, 0.0) {
                        most = most.max(t);
                    }
                    k += 1;
                }
                most
            };
            let band = |i: usize| {
                let y = f64::from(plain.body.positions[plain.body.tris[i][0] as usize][1]);
                y > 0.72 * s && y < 0.76 * s
            };
            log_line!("N10 | {label} | {level} | (b) the front middle line's greatest turn, 2 mm steps, 0.72-0.76 S (deg) | {:.2} | {:.2} |", front_turn(&sec0), front_turn(&sec1));
            log_line!("N10 | {label} | {level} | (b) triangles split the other way, 0.72-0.76 S | 0 | {} |", split.iter().filter(|&&i| band(i)).count());
            // (c) The corner where the trunk meets the arm's root: the trunk's loop's greatest
            // exterior turn at a point within 45 to 135 degrees, from 25 mm to 2 mm under the armpit.
            let corner = |sec: &Sections| (2..=25).filter_map(|k| corner_at(sec, m.armpit - 0.001 * k as f64, 45.0, 135.0)).fold(f64::MIN, f64::max);
            log_line!("N10 | {label} | {level} | (c) the trunk loop's sharpest corner at its side, 2-25 mm under the armpit (deg) | {:.1} | {:.1} |", corner(&sec0), corner(&sec1));
        }
    }
}

#[test]
fn truncus_math_guards_ellipse_bisect_and_non_positive_torso_width() {
    // Degenerate flat ellipse has exact perimeter 4a (never 0 or NaN).
    assert!((ellipse_perimeter(1.0, 0.0) - 4.0).abs() < 1e-12);
    assert!((ellipse_perimeter(0.0, 2.5) - 10.0).abs() < 1e-12);
    assert_eq!(ellipse_perimeter(0.0, 0.0), 0.0);
    assert_eq!(ellipse_perimeter(f64::NAN, 1.0), 0.0);

    // bisect terminates even with tol == 0.0 or ULP-bound interval.
    let r0 = bisect(0.0, 1.0, 0.0, &|x| x >= 0.5);
    assert!((r0 - 0.5).abs() < 1e-12);
    let big = 1e16_f64;
    let r1 = bisect(big, big + 16.0, 1e-6, &|x| x >= big + 8.0);
    assert!(r1.is_finite());

    // TracedTrunk rejects zero/negative/NaN torso_width cleanly.
    let body = Body::typical(Sex::Female);
    let man = Homo::new(&body, &homo::SHAPING);
    let mut bad_style = BodyStyleOverrides { torso_width: [0.0, 1.0, 1.0], ..BodyStyleOverrides::default() };
    assert!(matches!(TracedTrunk::of_styled(&man, &bad_style), Err(TruncusError::InvalidScale { .. })));
    bad_style.torso_width = [1.0, -0.5, 1.0];
    assert!(matches!(TracedTrunk::of_styled(&man, &bad_style), Err(TruncusError::InvalidScale { .. })));
    bad_style.torso_width = [1.0, 1.0, f64::NAN];
    assert!(matches!(TracedTrunk::of_styled(&man, &bad_style), Err(TruncusError::InvalidScale { .. })));
}
