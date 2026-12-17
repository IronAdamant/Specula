//! The trunk's address, cut, axis, landmarks and stage: their tests and the probe.

#![allow(clippy::disallowed_methods, reason = "test harness")]

use std::collections::BTreeSet;

use specula_core::hash::StableHasher;
use specula_corpus::{Body, Sex};

use super::super::{build, build_with_trunk, caelatura, subdivided_body, BodyStyleOverrides, BuiltBody, HeadLandmarks, MorphedSkeleton};
use super::*;
use crate::homo::{self, Homo};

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
            println!("HASH {label} L{level} 0x{:016x} verts {}", body_hash(&b), b.body.positions.len());
        }
    }
}

/// With the stage off (every build but `build_with_trunk`), the four bodies are bit for bit what
/// they were before this module was in the build's path.
#[test]
fn with_the_stage_off_the_four_bodies_are_bit_for_bit_the_bases() {
    let bodies = four_bodies();
    for &(label, level, want) in &BASE_HASHES {
        let body = &bodies.iter().find(|b| b.0 == label).expect("body").1;
        let got = body_hash(&build(&Homo::new(body, &homo::SHAPING), level).expect("body"));
        assert_eq!(got, want, "{label} at level {level}: 0x{got:016x}, the base 0x{want:016x}");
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
    let arm = arm_ring(&f.mesh, &f.cage, level).expect("arm ring");
    landmarks(man, &f.sk, &f.cage.heights, &f.mesh, &arm).expect("landmarks")
}

fn sub3(a: D3, b: D3) -> D3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn norm3(a: D3) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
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
            println!("RINGS {label} L{level}: {} rings of {} vertices ({} trunk vertices)", rings.len(), ROUND * n, rings.len() * ROUND * n);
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
            let t = 2.0 * std::f64::consts::PI * i as f64 / n as f64;
            let (s, c) = (t.sin(), t.cos());
            let pw = |v: f64| v.signum() * v.abs().powf(2.0 / p);
            [b * pw(s), 0.07 + d * pw(c)]
        })
        .collect()
}

#[test]
fn the_ellipses_perimeter_is_its_series_value() {
    // A circle; and the ellipse of half-axes 2 and 1: 9.688448220547675 (8 E(3/4), to 16 places).
    assert!((ellipse_perimeter(0.3, 0.3) - 2.0 * std::f64::consts::PI * 0.3).abs() < 1e-15);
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
        println!("CUT exponent {p}: b {:.4} d {:.4} tape {:.5} fullness {:.5}", s.b, s.d, s.tape, s.fullness);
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
    for level in [1u32, 2] {
        let f = figure(&man, level);
        let built = build(&man, level).expect("body");
        let ours: Vec<[u32; 3]> = triangles(&f.mesh).iter().map(|t| t.map(|i| i as u32)).collect();
        assert_eq!(ours, built.body.tris, "level {level}");
        let worst = f.mesh.verts.iter().zip(&built.body.positions).map(|(v, p)| (0..3).map(|k| (v.pos[k] - f64::from(p[k])).abs()).fold(0.0, f64::max)).fold(0.0, f64::max);
        assert!(worst < 1e-6, "level {level}: the figure lies {worst} m from the built body");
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
// 4. The landmarks

fn marks_lines(label: &str, level: u32, m: &TrunkLandmarks) -> String {
    let s = m.stature;
    let mm = |y: f64| format!("{:.1} mm ({:.4})", y * 1e3, y / s);
    let r = m.region_lengths();
    format!(
        "MARKS {label} L{level}: crotch {} seat {} navel {} waist {} chest {} armpit {}\nMARKS {label} L{level}: regions crotch-seat {:.1} mm, seat-waist {:.1} mm, waist-armpit {:.1} mm; waist unfloored {} floor {:?}; waist {:.3} of navel to chest, {:.3} of crotch to armpit; on the mesh: crotch {} armpit {}",
        mm(m.crotch),
        mm(m.seat),
        mm(m.navel),
        mm(m.waist),
        mm(m.chest),
        mm(m.armpit),
        r[0] * 1e3,
        r[1] * 1e3,
        r[2] * 1e3,
        mm(m.waist_unfloored),
        m.waist_floor,
        (m.waist - m.navel) / (m.chest - m.navel),
        (m.waist - m.crotch) / (m.armpit - m.crotch),
        mm(m.crotch_on_mesh),
        mm(m.armpit_on_mesh)
    )
}

#[test]
fn the_four_bodies_landmarks_are_the_cages_rows_in_order() {
    for (label, body) in four_bodies() {
        let man = Homo::new(&body, &homo::SHAPING);
        let f = figure(&man, 1);
        let m = marks_of(&man, &f, 1);
        println!("{}", marks_lines(label, 1, &m));
        assert!(m.in_order(), "{label}: {m:?}");
        let h = f.cage.heights;
        assert_eq!([m.crotch, m.seat, m.navel, m.chest, m.armpit], [h.crotch, h.seat, h.navel, h.chest, h.armpit]);
        // The waist is the rib's and the crest's mean, through the rows' own `posed_y`/`trunk_y`.
        let at = |n: &str| f.sk.trunk_y(body.dimension(n).expect("dimension") / 1000.0 - man.drop);
        assert_eq!(m.waist_unfloored, 0.5 * (at("tenth_rib_height") + at("iliocristale_height")));
        let (lo, hi) = (h.navel + WAIST_OVER_NAVEL * h.s_h, h.armpit - WAIST_UNDER_ARMPIT * h.s_h);
        assert_eq!(m.waist, m.waist_unfloored.clamp(lo, hi));
    }
}

#[test]
fn the_landmarks_keep_their_order_at_the_corpus_limits() {
    // `homo::LIMIT_BODIES`: the bodies `homo_bodies` builds at the corpus's limits.
    for l in &homo::LIMIT_BODIES {
        let body = l.body().unwrap_or_else(|e| panic!("{}: {e}", l.name));
        let man = Homo::new(&body, &homo::SHAPING);
        let f = figure(&man, 0);
        let m = marks_of(&man, &f, 0);
        println!("{}", marks_lines(l.name, 0, &m));
        assert!(m.in_order(), "{}: {m:?}", l.name);
        assert!(m.region_lengths().iter().all(|&r| r >= 0.010), "{}: regions {:?}", l.name, m.region_lengths());
    }
}

#[test]
fn landmarks_out_of_order_are_not_in_order() {
    let man = Homo::new(&Body::typical(Sex::Male), &homo::SHAPING);
    let f = figure(&man, 0);
    let good = marks_of(&man, &f, 0);
    assert!(good.in_order());
    for bad in [
        TrunkLandmarks { seat: good.crotch - 0.001, ..good },
        TrunkLandmarks { waist: good.seat, ..good },
        TrunkLandmarks { armpit: good.waist - 0.001, ..good },
        TrunkLandmarks { navel: good.waist + 0.001, ..good },
        TrunkLandmarks { chest: good.armpit + 0.001, ..good },
    ] {
        assert!(!bad.in_order(), "{bad:?}");
    }
}

// -------------------------------------------------------------------------------------------------
// 5. The address

#[test]
fn theta_is_the_angle_in_the_rings_own_box() {
    let bx = RingBox { b: 0.2, d: 0.1, xc: 0.0, zc: 0.05 };
    for k in 0..36 {
        let t = (k as f64 + 0.3) * 10.0f64.to_radians();
        let p = [0.2 * 0.8 * t.sin(), 1.0, 0.05 + 0.1 * 0.8 * t.cos()];
        assert!((theta(p, &bx) - t).abs() < 1e-12, "{t}: {}", theta(p, &bx));
    }
}

#[test]
fn every_trunk_vertex_has_its_address_and_every_ring_rises_in_theta() {
    for (label, body) in four_bodies() {
        let man = Homo::new(&body, &homo::SHAPING);
        for level in [1u32, 2] {
            let f = figure(&man, level);
            let rings = rings(&f.mesh, &f.cage, level).expect("rings");
            let marks = marks_of(&man, &f, level);
            let bad: Vec<usize> = (0..rings.len()).filter(|&r| !in_order(&f.mesh, &rings[r])).collect();
            println!("ORDER {label} L{level}: {} rings out of order {bad:?}", bad.len());
            assert!(bad.is_empty(), "{label} L{level}: rings out of order {bad:?}");
            let a = addresses(&f.mesh, &rings, &marks);
            assert_eq!(a.len(), rings.len() * ROUND * (1 << level));
            for ad in &a {
                assert_eq!(ad.region, region_of(ad.y, &marks));
                assert!((0.0..2.0 * std::f64::consts::PI).contains(&ad.theta));
            }
        }
    }
}

// -------------------------------------------------------------------------------------------------
// 6. The stage

#[test]
fn the_fades_weights_are_the_fits() {
    let man = Homo::new(&Body::typical(Sex::Male), &homo::SHAPING);
    let f = figure(&man, 0);
    let m = marks_of(&man, &f, 0);
    let top = upper_fade_from(&m);
    assert_eq!(top, m.chest.min(m.armpit - 0.025 * m.stature));
    assert_eq!(fade(m.crotch, &m), 0.0);
    assert_eq!(fade(m.crotch - 0.01, &m), 0.0);
    assert_eq!(fade(m.seat, &m), 1.0);
    assert!((fade(0.5 * (m.crotch + m.seat), &m) - 0.5).abs() < 1e-12);
    assert_eq!(fade(m.waist, &m), 1.0);
    assert_eq!(fade(top, &m), 1.0);
    assert!((fade(0.5 * (top + m.armpit), &m) - 0.5).abs() < 1e-12);
    assert_eq!(fade(m.armpit, &m), 0.0);
}

#[test]
fn laid_on_the_present_surface_every_vertex_stays_within_a_hundredth_of_a_millimetre() {
    for (label, body) in four_bodies() {
        let man = Homo::new(&body, &homo::SHAPING);
        for level in [1u32, 2] {
            let f = figure(&man, level);
            let before = positions(&f.mesh);
            let mut mesh = f.mesh.clone();
            let st = stage(&mut mesh, &f.cage, &man, &f.sk, level, TrunkFunction::Present).expect("stage");
            let worst = before.iter().zip(&mesh.verts).map(|(p, v)| norm3(sub3(v.pos, *p))).fold(0.0, f64::max);
            println!("ROUNDTRIP {label} L{level}: {} rings, {} vertices, worst move {:.2e} mm", st.rings, st.vertices, worst * 1e3);
            assert!(worst < 1e-5, "{label} L{level}: a vertex moved {:.4} mm", worst * 1e3);
            assert_eq!(st.out_of_order, 0);
        }
    }
}

#[test]
fn the_hook_lays_the_present_surface_and_moves_nothing_through_the_public_build() {
    let man = Homo::new(&Body::typical(Sex::Female), &homo::SHAPING);
    let style = BodyStyleOverrides::default();
    for level in [1u32, 2] {
        let plain = build(&man, level).expect("body");
        let (laid, st) = build_with_trunk(&man, level, &style, TrunkFunction::Present).expect("laid");
        assert!(st.vertices > 0);
        let worst = plain.body.positions.iter().zip(&laid.body.positions).map(|(a, b)| (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0f32, f32::max)).fold(0.0f32, f32::max);
        assert!(worst < 1e-5, "level {level}: {worst} m");
        assert_eq!(plain.body.tris, laid.body.tris);
        assert_eq!(plain.body_weights, laid.body_weights);
    }
}

#[test]
fn laid_on_an_ellipse_in_the_present_box_the_trunk_moves_and_nothing_else_does() {
    let man = Homo::new(&Body::typical(Sex::Male), &homo::SHAPING);
    for level in [1u32, 2] {
        let f = figure(&man, level);
        let rings = rings(&f.mesh, &f.cage, level).expect("rings");
        let on_ring: BTreeSet<usize> = rings.iter().flat_map(|r| r.ids.iter().copied()).collect();
        let before = positions(&f.mesh);
        let mut mesh = f.mesh.clone();
        let st = stage(&mut mesh, &f.cage, &man, &f.sk, level, TrunkFunction::PresentBoxEllipse).expect("stage");
        let m = st.landmarks;
        for (i, (p, v)) in before.iter().zip(&mesh.verts).enumerate() {
            if !on_ring.contains(&i) || fade(p[1], &m) == 0.0 {
                assert_eq!(*p, v.pos, "vertex {i} moved");
            }
            assert_eq!(p[1], v.pos[1], "vertex {i}'s height");
            if v.on_midline {
                assert_eq!(v.pos[0], 0.0);
            }
        }
        // At full weight a vertex lies on the ellipse of (near enough) its own ring's box.
        let mut worst: f64 = 0.0;
        for ring in &rings {
            let bx = ring_box(&f.mesh, ring);
            for &i in &ring.ids {
                if fade(before[i][1], &m) == 1.0 {
                    let q = mesh.verts[i].pos;
                    let r = ((q[0] / bx.b).powi(2) + ((q[2] - bx.zc) / bx.d).powi(2)).sqrt();
                    worst = worst.max((r - 1.0).abs());
                }
            }
        }
        println!("ELLIPSE man L{level}: largest move {:.1} mm; at full weight the radius in the ring's box is 1 within {worst:.4}", st.moved_max_m * 1e3);
        assert!(st.moved_max_m > 0.002, "the ellipse moved nothing");
        assert!(worst < 0.1, "{worst}");
    }
}

// -------------------------------------------------------------------------------------------------
// 7. The probe: the base line the fit is judged against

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
    let mut out = String::new();
    out += &format!("# truncus probe: {label}, subdivision {level}; stature {:.1} mm (the figure's, floor to crown)\n", s * 1e3);
    for l in marks_lines(label, level, &m).lines() {
        out += &format!("# {l}\n");
    }
    out += &format!(
        "# axis: ankles (y {:.1}, z {:.1}) to head (y {:.1}, z {:.1}) mm; upper fade from {:.1} mm\n",
        axis.ankles[0] * 1e3,
        axis.ankles[1] * 1e3,
        axis.head[0] * 1e3,
        axis.head[1] * 1e3,
        upper_fade_from(&m) * 1e3
    );
    out += "# a line a ring, from the crotch's seam up; lengths mm. h: the ring's mean height (lo, hi: its least and greatest); region, frac: of the three (crotch-seat, seat-waist, waist-armpit); b_p, d_p: the ring's own box (half-breadth, half-depth); back, front: the box's back and front less the body's axis there; beta: the share of the depth behind the axis; tape, full: the ring's convex hull's perimeter and over the ellipse of b_p, d_p; cut_tape, cut_full: the same of the level cut at h; n: vertices; order: rising in theta; mark: the ring nearest the navel's and the chest's rows\n";
    out += "ring\trow.step\th\tlo\thi\tregion\tfrac\tb_p\td_p\tback\tfront\tbeta\ttape\tfull\tcut_tape\tcut_full\tn\torder\tmark\n";
    for (ri, ring) in rings.iter().enumerate() {
        let bx = ring_box(&f.mesh, ring);
        let h = mean_y[ri];
        let (lo, hi) = ring.ids.iter().fold((f64::MAX, f64::MIN), |(a, b), &i| (a.min(pos[i][1]), b.max(pos[i][1])));
        let ax = axis.z_at(h);
        let (back, front) = (bx.zc - bx.d - ax, bx.zc + bx.d - ax);
        let beta = (ax - (bx.zc - bx.d)) / (2.0 * bx.d);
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
            bx.b * 1e3,
            bx.d * 1e3,
            back * 1e3,
            front * 1e3,
            sec.tape * 1e3,
            sec.fullness,
            cut.map_or_else(|| "-".to_owned(), |c| format!("{:.1}", c.tape * 1e3)),
            cut.map_or_else(|| "-".to_owned(), |c| format!("{:.4}", c.fullness)),
            ring.ids.len(),
            if in_order(&f.mesh, ring) { "yes" } else { "NO" },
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
                println!("PROBE {name}\t{line}");
            }
        }
    }
}

// -------------------------------------------------------------------------------------------------
// 8. Against the looking tool's trace

/// Reads a trace's `trace-ours.tsv` (`tabula form-board --trace`): the anchors (shares of stature)
/// from its header, and each station's `h, b, d, zc_axis, hull_girth` (shares of stature).
/// A trace read back: the anchors, and each station's name with its five numbers.
type Trace = (Option<[f64; 3]>, Vec<(String, [f64; 5])>);

fn read_trace(text: &str) -> Trace {
    let mut anchors = None;
    let mut cols: Vec<String> = Vec::new();
    let mut rows = Vec::new();
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("# ") {
            if rest.starts_with("ours") && rest.contains("; crotch ") {
                let num = |key: &str| rest.split(key).nth(1).and_then(|t| t.split([',', ' ', '(']).next()).and_then(|t| t.parse::<f64>().ok());
                if let (Some(c), Some(w), Some(a)) = (num("crotch "), num("waist "), num("armpit ")) {
                    anchors = Some([c, w, a]);
                }
            }
            continue;
        }
        let f: Vec<&str> = line.split('\t').collect();
        if cols.is_empty() {
            cols = f.iter().map(|s| (*s).to_owned()).collect();
            continue;
        }
        let get = |name: &str| cols.iter().position(|c| c == name).and_then(|i| f.get(i)).and_then(|v| v.parse::<f64>().ok());
        if let (Some(h), Some(b), Some(d), Some(z), Some(t)) = (get("h"), get("b"), get("d"), get("zc_axis"), get("hull_girth")) {
            rows.push((f[0].to_owned(), [h, b, d, z, t]));
        }
    }
    (anchors, rows)
}

/// Our cut at the tool's own station heights beside the tool's numbers. `TRUNCUS_TRACE` names
/// the trace's folder (with `male-l1`, `male-l2`, `female-l1`, `female-l2` in it).
#[test]
#[ignore = "needs the looking tool's trace of the mean pair (TRUNCUS_TRACE)"]
fn the_trunk_against_the_tools_trace() {
    let Ok(dir) = std::env::var("TRUNCUS_TRACE") else {
        println!("TRUNCUS_TRACE not set: nothing compared");
        return;
    };
    for (sex, word) in [(Sex::Male, "male"), (Sex::Female, "female")] {
        let man = Homo::new(&Body::typical(sex), &homo::SHAPING);
        for level in [1u32, 2] {
            let path = format!("{dir}/{word}-l{level}/trace-ours.tsv");
            let Ok(text) = std::fs::read_to_string(&path) else {
                println!("AGAINST {word} L{level}: no {path}");
                continue;
            };
            let (anchors, rows) = read_trace(&text);
            let f = figure(&man, level);
            let m = marks_of(&man, &f, level);
            let pos = positions(&f.mesh);
            let tris = triangles(&f.mesh);
            let axis = body_axis(&pos, &tris).expect("axis");
            let s = axis.stature;
            let (mut db, mut dd, mut dz, mut dt): (f64, f64, f64, f64) = (0.0, 0.0, 0.0, 0.0);
            println!("AGAINST {word} L{level}: station\th\tb ours tool\td ours tool\tzc-axis ours tool\ttape ours tool (mm)");
            for (name, [h, b, d, z, t]) in &rows {
                let y = axis.floor + h * s;
                let Some((_, c)) = trunk_section(&pos, &tris, y) else {
                    println!("AGAINST {word} L{level}: {name}: no trunk loop at {y}");
                    continue;
                };
                let zc = c.zc - axis.z_at(y);
                let (eb, ed, ez, et) = (c.b - b * s, c.d - d * s, zc - z * s, c.tape / (t * s) - 1.0);
                db = db.max(eb.abs());
                dd = dd.max(ed.abs());
                dz = dz.max(ez.abs());
                dt = dt.max(et.abs());
                println!(
                    "AGAINST {word} L{level}: {name}\t{h:.5}\t{:.2} {:.2}\t{:.2} {:.2}\t{:.2} {:.2}\t{:.2} {:.2}",
                    c.b * 1e3,
                    b * s * 1e3,
                    c.d * 1e3,
                    d * s * 1e3,
                    zc * 1e3,
                    z * s * 1e3,
                    c.tape * 1e3,
                    t * s * 1e3
                );
            }
            println!(
                "AGAINST {word} L{level}: {} stations; worst |ours - tool|: b {:.3} mm, d {:.3} mm, zc-axis {:.3} mm, tape {:.4} %",
                rows.len(),
                db * 1e3,
                dd * 1e3,
                dz * 1e3,
                dt * 100.0
            );
            if let Some([c, w, a]) = anchors {
                let floor = axis.floor;
                println!(
                    "AGAINST {word} L{level}: the tool's crotch {:.1} mm, waist {:.1} mm, armpit {:.1} mm (to 4 places of stature); ours: crotch {:.1} (cage) {:.1} (mesh), waist {:.1}, armpit {:.1} (cage, row 8) {:.1} (mesh, the arm's first ring); crotch cage - tool {:.1} mm, mesh - tool {:.1} mm; armpit cage - tool {:.1} mm, mesh - tool {:.1} mm",
                    (floor + c * s) * 1e3,
                    (floor + w * s) * 1e3,
                    (floor + a * s) * 1e3,
                    m.crotch * 1e3,
                    m.crotch_on_mesh * 1e3,
                    m.waist * 1e3,
                    m.armpit * 1e3,
                    m.armpit_on_mesh * 1e3,
                    (m.crotch - floor - c * s) * 1e3,
                    (m.crotch_on_mesh - floor - c * s) * 1e3,
                    (m.armpit - floor - a * s) * 1e3,
                    (m.armpit_on_mesh - floor - a * s) * 1e3
                );
            }
        }
    }
}

// -------------------------------------------------------------------------------------------------
// The pictures of step 6: the mean man laid on an ellipse in the present box, written as a GLB for
// the looking tool's board (a check of the stage's plumbing, not a body anyone keeps).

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

/// Writes `ellipse-l1.glb` and `ellipse-l2.glb` (the mean man laid on an ellipse in his present
/// box, through the public build) into `TRUNCUS_GLB_DIR`.
#[test]
#[ignore = "writes the pictures' GLBs (TRUNCUS_GLB_DIR)"]
fn the_ellipse_body_written_for_the_board() {
    let Ok(dir) = std::env::var("TRUNCUS_GLB_DIR") else {
        println!("TRUNCUS_GLB_DIR not set: nothing written");
        return;
    };
    let man = Homo::new(&Body::typical(Sex::Male), &homo::SHAPING);
    for level in [1u32, 2] {
        let (laid, st) = build_with_trunk(&man, level, &BodyStyleOverrides::default(), TrunkFunction::PresentBoxEllipse).expect("laid");
        let path = format!("{dir}/ellipse-l{level}.glb");
        std::fs::write(&path, glb(&laid.body.positions, &laid.body.tris)).expect("write");
        println!("GLB {path}: {} vertices, largest move {:.1} mm", laid.body.positions.len(), st.moved_max_m * 1e3);
    }
}
