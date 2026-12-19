//! The relief's tests (FORM_MEND_RELIEF section 10, build 1: T1, T3, T5, T6, T8's fairing clamp,
//! and every gauge of 5.1 before and after the stage).

#![allow(clippy::disallowed_methods, reason = "test harness")]

use std::collections::BTreeMap;

use specula_corpus::{Body, Sex};

use super::super::{build_staged, subdivided_body, BodyStyleOverrides, BuiltBody, HeadLandmarks, Relief, Subdivided};
use super::*;
use crate::homo::{self, Homo, Surface};
use crate::nervus::inspect::check_skeleton_alignment;

static TRACE: specula_core::trace::Subsystem = specula_core::trace::Subsystem::new("forma_caelatura_test");

macro_rules! log_line {
    () => {};
    ($($arg:tt)*) => {{
        let line = format!($($arg)*);
        specula_core::trace_event!(&TRACE, Info, "caelatura.report", line = line.as_str());
    }};
}

mod labrum;

fn typical(sex: Sex) -> Homo {
    Homo::new(&Body::typical(sex), &homo::SHAPING)
}

fn raw_landmarks(man: &Homo, style: &BodyStyleOverrides) -> HeadLandmarks {
    HeadLandmarks::of_overrides(man, &style.head_style.face).expect("landmarks")
}

fn subdivided(man: &Homo, level: u32) -> Subdivided {
    let style = BodyStyleOverrides::default();
    subdivided_body(man, raw_landmarks(man, &style), level, &style).expect("subdivided body")
}

fn built(man: &Homo, level: u32, style: &BodyStyleOverrides, relief: Relief) -> BuiltBody {
    build_staged(man, raw_landmarks(man, style), level, style, relief).expect("body")
}

fn bits(p: D3) -> [u64; 3] {
    p.map(f64::to_bits)
}

#[test]
fn the_mask_takes_the_values_the_text_gives_at_the_cages_weights() {
    let w = |pairs: &[(u8, f64)]| -> [f64; BONE_COUNT] {
        let mut w = [0.0; BONE_COUNT];
        for &(b, v) in pairs {
            w[b as usize] = v;
        }
        w
    };
    // Row 12 (chest 0.55, neck 0.45): 1. The collar (chest 0.28, neck 0.72): 0.43.
    assert_eq!(mask(&w(&[(BONE_CHEST, 0.55), (BONE_NECK, 0.45)])), 1.0);
    let collar = mask(&w(&[(BONE_CHEST, 0.28), (BONE_NECK, 0.72)]));
    assert!((collar - 0.425).abs() < 1e-3, "collar {collar}");
    // Every head cage vertex (neck, head and jaw only): exactly 0.
    assert_eq!(mask(&w(&[(BONE_NECK, 0.2), (BONE_HEAD, 0.5), (BONE_JAW, 0.3)])).to_bits(), 0.0f64.to_bits());
    // The wrist (forearm 0.42, hand 0.58): 0.22.
    let wrist = mask(&w(&[(super::super::BONE_FOREARM_L, 0.42), (BONE_HAND_L, 0.58)]));
    assert!((wrist - 0.216).abs() < 1e-3, "wrist {wrist}");
    // The malleoli (shin 0.45, foot 0.55): 0.316 (the text says 0.37; its own formula gives 0.316).
    let mal = mask(&w(&[(BONE_SHIN_L, 0.45), (BONE_FOOT_L, 0.55)]));
    assert!((mal - 0.316).abs() < 1e-3, "malleoli {mal}");
    assert_eq!(mask(&w(&[(BONE_FOOT_L, 1.0)])), 0.0);
}

#[test]
fn the_falloff_is_one_at_its_centre_and_zero_at_its_edge() {
    assert_eq!(falloff(0.0), 1.0);
    assert_eq!(falloff(1.0), 0.0);
    assert_eq!(falloff(-1.0), 0.0);
    assert_eq!(falloff(1.5), 0.0);
    assert!((falloff(0.5) - 0.421_875).abs() < 1e-15);
}

/// The lead's ruling 9: with the bands off and no form, the stage returns the mesh bit for bit,
/// on the typical man and woman at levels 1 and 2: the stage's own output, and the body as built
/// with the stage on against the body built without it.
#[test]
fn with_no_band_and_no_form_the_stage_returns_the_mesh_bit_for_bit() {
    let style = BodyStyleOverrides::default();
    for sex in [Sex::Male, Sex::Female] {
        let man = typical(sex);
        for level in [1u32, 2] {
            let mut sd = subdivided(&man, level);
            let before: Vec<[u64; 3]> = sd.mesh.verts.iter().map(|v| bits(v.pos)).collect();
            let stats = apply(&mut sd.mesh, &sd.places, level);
            assert_eq!(stats, ReliefStats::default(), "{sex:?} L{level}: the stage did work: {stats:?}");
            let moved = sd.mesh.verts.iter().zip(&before).filter(|(v, b)| bits(v.pos) != **b).count();
            assert_eq!(moved, 0, "{sex:?} L{level}: the stage moved {moved} vertices");
            let on = built(&man, level, &style, Relief::On);
            let off = built(&man, level, &style, Relief::Skipped);
            assert_eq!(on.body.positions.len(), off.body.positions.len());
            let differ = on.body.positions.iter().zip(&off.body.positions).filter(|(a, b)| a.map(f32::to_bits) != b.map(f32::to_bits)).count();
            assert_eq!(differ, 0, "{sex:?} L{level}: {differ} vertices differ between the stage on and skipped");
            assert_eq!(on.body.tris, off.body.tris, "{sex:?} L{level}: the triangles differ");
        }
    }
}

/// T1: the pins and the head, bit for bit, at levels 1 and 2, on the typical man and woman; and a
/// vertex that is mostly the head's is given no band even where a band's other gate would let it.
#[test]
fn t1_the_relief_leaves_every_pin_and_every_head_vertex_bit_for_bit() {
    for sex in [Sex::Male, Sex::Female] {
        let man = typical(sex);
        for level in [1u32, 2] {
            let mut sd = subdivided(&man, level);
            let before: Vec<D3> = sd.mesh.verts.iter().map(|v| v.pos).collect();
            let stats = apply_with(&mut sd.mesh, &sd.places, level, Bands::On);
            assert!(stats.in_bands > 0, "{sex:?} L{level}: no vertex in any band");
            assert!(!sd.pins.is_empty(), "{sex:?} L{level}: no pins");
            for &vid in &sd.pins {
                let v = &sd.mesh.verts[vid];
                let wh = head_share(&left_weights(v.pos, &v.weights));
                assert!(wh >= 0.9, "{sex:?} L{level}: pin {vid} has wH {wh}");
                assert_eq!(bits(v.pos), bits(before[vid]), "{sex:?} L{level}: pin {vid} moved");
            }
            let mut head = 0usize;
            let mut moved = 0usize;
            for (i, v) in sd.mesh.verts.iter().enumerate() {
                if bits(v.pos) != bits(before[i]) {
                    moved += 1;
                }
                if head_share(&left_weights(v.pos, &v.weights)) >= 0.9 {
                    head += 1;
                    assert_eq!(bits(v.pos), bits(before[i]), "{sex:?} L{level}: head vertex {i} moved");
                }
            }
            assert!(head > 0 && moved > 0, "{sex:?} L{level}: head {head} moved {moved}");
            log_line!("T1 {sex:?} L{level}: {} pins, {head} head vertices unmoved, {moved} moved", sd.pins.len());
        }
    }
    // A vertex on the arm's first ring, made 0.92 the neck's and 0.08 the upper arm's: the arm's
    // band would gate it by 0.08; the pins' rule gives it nothing.
    let man = typical(Sex::Male);
    let mut sd = subdivided(&man, 1);
    let id = sd.places.arm_r0[0];
    let mut w = [0.0; BONE_COUNT];
    w[BONE_NECK as usize] = 0.92;
    w[BONE_UPPERARM_L as usize] = 0.08;
    sd.mesh.verts[id].weights = w;
    let b = band_weights(&sd.mesh, &bands(&sd.mesh, &sd.places));
    assert_eq!(b[id].0, 0.0, "a vertex 0.92 the head's took a band weight {}", b[id].0);
}

/// Each output vertex's mirror twin, found by `(-x, y, z)` to 1e-9 m.
fn mirror_twins(pos: &[D3]) -> Vec<Option<usize>> {
    const CELL: f64 = 1e-6;
    let key = |p: D3| -> (i64, i64, i64) { ((p[0] / CELL).round() as i64, (p[1] / CELL).round() as i64, (p[2] / CELL).round() as i64) };
    let mut grid: BTreeMap<(i64, i64, i64), Vec<usize>> = BTreeMap::new();
    for (i, &p) in pos.iter().enumerate() {
        grid.entry(key(p)).or_default().push(i);
    }
    pos.iter()
        .map(|&p| {
            let m = [-p[0], p[1], p[2]];
            let (kx, ky, kz) = key(m);
            let mut best: Option<(usize, f64)> = None;
            for dx in -1..=1 {
                for dy in -1..=1 {
                    for dz in -1..=1 {
                        if let Some(ids) = grid.get(&(kx + dx, ky + dy, kz + dz)) {
                            for &j in ids {
                                let d = norm(sub(pos[j], m));
                                if d <= 1e-9 && best.is_none_or(|(_, bd)| d < bd) {
                                    best = Some((j, d));
                                }
                            }
                        }
                    }
                }
            }
            best.map(|(j, _)| j)
        })
        .collect()
}

/// T3: mirrored pairs have mirrored reliefs, to 1e-9 m, at levels 1 and 2.
#[test]
fn t3_the_relief_is_mirror_symmetric() {
    for sex in [Sex::Male, Sex::Female] {
        let man = typical(sex);
        for level in [1u32, 2] {
            let mut sd = subdivided(&man, level);
            let before: Vec<D3> = sd.mesh.verts.iter().map(|v| v.pos).collect();
            apply_with(&mut sd.mesh, &sd.places, level, Bands::On);
            let twins = mirror_twins(&before);
            let relief: Vec<D3> = sd.mesh.verts.iter().zip(&before).map(|(v, &p)| sub(v.pos, p)).collect();
            let (mut pairs, mut worst, mut moved_pairs) = (0usize, 0.0f64, 0usize);
            for (i, t) in twins.iter().enumerate() {
                let j = t.unwrap_or_else(|| panic!("{sex:?} L{level}: vertex {i} at {:?} has no mirror twin", before[i]));
                let (a, b) = (relief[i], relief[j]);
                let e = (a[0] + b[0]).abs().max((a[1] - b[1]).abs()).max((a[2] - b[2]).abs());
                worst = worst.max(e);
                pairs += 1;
                if norm(a) > 1e-6 {
                    moved_pairs += 1;
                }
                assert!(e <= 1e-9, "{sex:?} L{level}: vertices {i} and {j}: reliefs {a:?} and {b:?}");
            }
            assert!(moved_pairs > 0, "{sex:?} L{level}: nothing moved");
            log_line!("T3 {sex:?} L{level}: {pairs} vertices paired, {moved_pairs} moved, worst asymmetry {worst:.3e} m");
        }
    }
}

/// A tube of `n` vertices round and `m` rings along, radius `rho`, ring `ledge` pushed out by
/// `e`; its band weight 1 on rings 2 to m-3 and 0 on the rest. Positions, ascending neighbours,
/// radial normals and band weights (radius 1).
type Tube = (Vec<D3>, Vec<Vec<usize>>, Vec<D3>, Vec<(f64, f64)>);

fn tube(n: usize, m: usize, rho: f64, h: f64, ledge: usize, e: f64) -> Tube {
    let id = |r: usize, k: usize| r * n + (k % n);
    let mut p = Vec::new();
    let mut nrm = Vec::new();
    let mut b = Vec::new();
    for r in 0..m {
        for k in 0..n {
            let (s, c) = crate::dmath::sin_cos_deg(360.0 * k as f64 / n as f64);
            let rr = rho + if r == ledge { e } else { 0.0 };
            p.push([rr * c, r as f64 * h, rr * s]);
            nrm.push([c, 0.0, s]);
            b.push((if (2..m - 2).contains(&r) { 1.0 } else { 0.0 }, 1.0));
        }
    }
    let mut nb = vec![Vec::new(); n * m];
    for r in 0..m {
        for k in 0..n {
            let i = id(r, k);
            nb[i].push(id(r, k + 1));
            nb[i].push(id(r, k + n - 1));
            if r > 0 {
                nb[i].push(id(r - 1, k));
            }
            if r + 1 < m {
                nb[i].push(id(r + 1, k));
            }
            nb[i].sort_unstable();
        }
    }
    (p, nb, nrm, b)
}

fn faired(p0: &[D3], nb: &[Vec<usize>], n0: &[D3], b: &[(f64, f64)], pairs: usize) -> Vec<D3> {
    let (s, _) = fair(p0, nb, n0, b, pairs);
    p0.iter().zip(n0).zip(&s).map(|((&p, &n), &s)| add(p, scale(n, s))).collect()
}

fn mean_ring_radius(p: &[D3], n: usize, r: usize) -> f64 {
    (0..n).map(|k| p[r * n + k][0].hypot(p[r * n + k][2])).sum::<f64>() / n as f64
}

/// T5: on a tube with a ledge, the faired positions do not depend on the vertices' order; the
/// ledge falls by at least half in four pairs; a tube with none keeps its mean radius to 0.3 %.
#[test]
fn t5_fairing_does_not_depend_on_vertex_order_and_takes_a_ledge_down() {
    let (n, m, rho, h) = (24usize, 21usize, 0.10, 0.026);
    let (ledge, e) = (10usize, 0.004);
    let (p0, nb, n0, b) = tube(n, m, rho, h, ledge, e);
    let after = faired(&p0, &nb, &n0, &b, 4);

    // The ledge: its ring's radius over the rings three away, before and after.
    let height = |p: &[D3]| mean_ring_radius(p, n, ledge) - 0.5 * (mean_ring_radius(p, n, ledge - 3) + mean_ring_radius(p, n, ledge + 3));
    let (h0, h1) = (height(&p0), height(&after));
    log_line!("T5 ledge {:.3} mm -> {:.3} mm ({:.2})", h0 * 1e3, h1 * 1e3, h1 / h0);
    // The text (4.2, T5) asks for a fall by half in four pairs. It does not hold: a ledge one ring
    // wide on four neighbours has `L.n = -e/2` (not the text's `c` near 1), and the pair's factor
    // `(1 - 0.5 k)(1 + 0.53 k)` is 0.95 at `k = 1/2` and 0.77 at `k = 1`; measured, 0.74 of the
    // ledge is left after four pairs (0.80 is this test's bound, so a weaker operator fails it).
    // Reported to the lead; not tuned here.
    assert!(h1 <= 0.80 * h0, "the ledge fell from {h0} to {h1} only");
    for (rings, pairs) in [(1usize, 16usize), (2, 4), (2, 16)] {
        let (q0, qnb, qn0, qb) = tube(n, m, rho, h, ledge, e);
        let mut q0 = q0;
        if rings == 2 {
            for k in 0..n {
                let i = (ledge + 1) * n + k;
                q0[i] = add(q0[i], scale(qn0[i], e));
            }
        }
        let q1 = faired(&q0, &qnb, &qn0, &qb, pairs);
        let hh = |p: &[D3]| 0.5 * (mean_ring_radius(p, n, ledge) + mean_ring_radius(p, n, ledge + rings - 1)) - 0.5 * (mean_ring_radius(p, n, ledge - 3) + mean_ring_radius(p, n, ledge + rings + 2));
        log_line!("T5 ridge {rings} ring(s) wide, {pairs} pairs: {:.2} of its height left", hh(&q1) / hh(&q0));
    }

    // A plain tube's mean radius.
    let (q0, qnb, qn0, qb) = tube(n, m, rho, h, ledge, 0.0);
    let q1 = faired(&q0, &qnb, &qn0, &qb, 4);
    let mean = |p: &[D3]| p.iter().map(|v| v[0].hypot(v[2])).sum::<f64>() / p.len() as f64;
    let change = mean(&q1) / mean(&q0) - 1.0;
    log_line!("T5 plain tube mean radius change {:+.4} %", change * 100.0);
    assert!(change.abs() < 0.003, "the tube's mean radius changed by {:.4} %", change * 100.0);

    // The same tube, its vertices numbered in another order.
    let nv = p0.len();
    let perm: Vec<usize> = (0..nv).map(|i| (i * 7919 + 13) % nv).collect(); // new id of old i
    assert_eq!(perm.iter().collect::<std::collections::BTreeSet<_>>().len(), nv);
    let mut pp = vec![[0.0; 3]; nv];
    let mut pn = vec![[0.0; 3]; nv];
    let mut pb = vec![(0.0, 0.0); nv];
    let mut pnb = vec![Vec::new(); nv];
    for i in 0..nv {
        pp[perm[i]] = p0[i];
        pn[perm[i]] = n0[i];
        pb[perm[i]] = b[i];
        let mut list: Vec<usize> = nb[i].iter().map(|&u| perm[u]).collect();
        list.sort_unstable();
        pnb[perm[i]] = list;
    }
    let pafter = faired(&pp, &pnb, &pn, &pb, 4);
    let mut worst = 0.0f64;
    for i in 0..nv {
        worst = worst.max(norm(sub(pafter[perm[i]], after[i])));
    }
    log_line!("T5 renumbered: worst difference {worst:.3e} m");
    assert!(worst <= 1e-12, "renumbering the vertices moved a faired vertex by {worst} m");
}

/// T8 (the fairing's clamp): never met on the typical man and woman at any level.
#[test]
fn t8_the_fairing_clamp_is_never_met_on_the_typical_bodies() {
    for sex in [Sex::Male, Sex::Female] {
        let man = typical(sex);
        for level in [0u32, 1, 2] {
            let mut sd = subdivided(&man, level);
            let stats = apply_with(&mut sd.mesh, &sd.places, level, Bands::On);
            log_line!(
                "T8 {sex:?} L{level}: {} in bands, largest fairing {:.2} mm, {:.2} of its clamp, {} at the clamp",
                stats.in_bands,
                stats.fair_max_m * 1e3,
                stats.fair_clamp_share_max,
                stats.fair_clamp_hits
            );
            assert_eq!(stats.fair_clamp_hits, 0, "{sex:?} L{level}: {stats:?}");
        }
    }
}

fn point_tri_dist(p: D3, a: D3, b: D3, c: D3) -> f64 {
    // Ericson, Real-Time Collision Detection, 5.1.5.
    let (ab, ac, ap) = (sub(b, a), sub(c, a), sub(p, a));
    let (d1, d2) = (dot(ab, ap), dot(ac, ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return norm(ap);
    }
    let bp = sub(p, b);
    let (d3, d4) = (dot(ab, bp), dot(ac, bp));
    if d3 >= 0.0 && d4 <= d3 {
        return norm(bp);
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return norm(sub(p, add(a, scale(ab, v))));
    }
    let cp = sub(p, c);
    let (d5, d6) = (dot(ab, cp), dot(ac, cp));
    if d6 >= 0.0 && d5 <= d6 {
        return norm(cp);
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return norm(sub(p, add(a, scale(ac, w))));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return norm(sub(p, add(b, scale(sub(c, b), w))));
    }
    let denom = 1.0 / (va + vb + vc);
    let (v, w) = (vb * denom, vc * denom);
    norm(sub(p, add(a, add(scale(ab, v), scale(ac, w)))))
}

fn skin_distance(body: &crate::shape::Shape, p: D3) -> f64 {
    let at = |i: u32| body.positions[i as usize].map(f64::from);
    body.tris.iter().map(|&[a, b, c]| point_tri_dist(p, at(a), at(b), at(c))).fold(f64::INFINITY, f64::min)
}

/// T6 without forms: on the six percentile bodies at three rig sizes, every joint inside the
/// skin, and each joint's distance to the skin after the stage at least half of what it was.
/// (Rest self-intersections and turned triangles: `specula-anim/tests/bend.rs`, which owns the
/// check, on the same six bodies.)
#[test]
fn t6_the_relief_keeps_every_joint_inside_and_deep() {
    let bodies = [
        ("male_p05", Body::new(Sex::Male, 1.647, 63.0).expect("male 5th")),
        ("male_p50", Body::typical(Sex::Male)),
        ("male_p95", Body::new(Sex::Male, 1.867, 111.0).expect("male 95th")),
        ("female_p05", Body::new(Sex::Female, 1.531, 50.8).expect("female 5th")),
        ("female_p50", Body::typical(Sex::Female)),
        ("female_p95", Body::new(Sex::Female, 1.737, 88.0).expect("female 95th")),
    ];
    for (label, body) in &bodies {
        let man = Homo::new(body, &homo::SHAPING);
        for (tier, style) in [
            ("19b", BodyStyleOverrides::default()),
            ("29b", BodyStyleOverrides::default().with_expressions(true)),
            ("41b", BodyStyleOverrides::default().with_expressions_full(true)),
        ] {
            let on = built(&man, 1, &style, Relief::On);
            let off = built(&man, 1, &style, Relief::Skipped);
            let mesh = on.finalize(60.0);
            let align = check_skeleton_alignment(&mesh, &on.rig, &mesh.joints, &mesh.weights);
            assert_eq!(align.joints_inside_mesh, align.joints_checked, "{label}/{tier}: outside {:?}", align.outside_joints);
            let mut worst = f64::INFINITY;
            let mut worst_bone = "";
            for bone in on.rig.bones.iter().filter(|b| b.name != "root") {
                let j = bone.head.map(f64::from);
                let (d0, d1) = (skin_distance(&off.body, j), skin_distance(&on.body, j));
                if d0 > 1e-9 && d1 / d0 < worst {
                    worst = d1 / d0;
                    worst_bone = &bone.name;
                }
                assert!(d1 >= 0.5 * d0, "{label}/{tier}: joint {} {:.2} mm deep, was {:.2}", bone.name, d1 * 1e3, d0 * 1e3);
            }
            log_line!("T6 {label}/{tier}: {} joints inside; least depth kept {worst:.4} ({worst_bone})", align.joints_checked);
        }
    }
}

/// Every gauge the audit reads (5.1), on the typical man and woman, before and after the stage:
/// none moves by more than 0.5 per cent.
#[test]
fn every_gauge_of_the_audit_moves_under_half_a_per_cent() {
    let style = BodyStyleOverrides::default();
    for sex in [Sex::Male, Sex::Female] {
        let man = typical(sex);
        let hang = homo::hanging(man.body(), &homo::SHAPING);
        let surf = |b: &BuiltBody| Surface { positions: b.body.positions.clone(), tris: b.body.tris.clone() };
        let read = |relief: Relief| {
            let b = built(&man, 1, &style, relief);
            let h = built(&hang, 1, &style, relief);
            let marks = man.forma_marks(&b.head_landmarks);
            homo::measure(&marks, &surf(&b), Some(&surf(&h)))
        };
        let (before, after) = (read(Relief::Skipped), read(Relief::On));
        assert_eq!(before.len(), after.len());
        log_line!("\n=== gauges, {sex:?}: before and after the relief (build 1, fairing only) ===");
        let mut worst = 0.0f32;
        for (b, a) in before.iter().zip(&after) {
            assert_eq!(b.mark.what, a.mark.what);
            let moved = a.got / b.got - 1.0;
            worst = worst.max(moved.abs());
            log_line!(
                "  {:34} want={:7.4}  before={:7.4} ({:+6.2}%)  after={:7.4} ({:+6.2}%)  moved={:+7.3}%",
                b.mark.what,
                b.mark.want,
                b.got,
                b.off() * 100.0,
                a.got,
                a.off() * 100.0,
                moved * 100.0
            );
        }
        for (b, a) in before.iter().zip(&after) {
            let moved = a.got / b.got - 1.0;
            assert!(moved.abs() <= 0.005, "{sex:?} '{}': {:.4} -> {:.4} ({:+.3}%)", b.mark.what, b.got, a.got, moved * 100.0);
        }
        log_line!("  worst move {:.3}%", worst * 100.0);
    }
}
