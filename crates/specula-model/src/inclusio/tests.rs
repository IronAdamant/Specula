//! The enclosures held to what DISTANCE_FIELDS.md 7.15's build list asks: containment only
//! against the same expression in `f64` or an exact oracle, agreement with caro as a tolerance.

use super::*;
use crate::caro::{joints_of, Bone, Form, Swell};

/// `2⁻²⁴`, the unit roundoff of `f32`.
const U32: f64 = 1.0 / 16_777_216.0;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    fn range(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.unit()
    }
    fn pick(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn v3(&mut self, a: f64, b: f64) -> V3 {
        [self.range(a, b) as f32, self.range(a, b) as f32, self.range(a, b) as f32]
    }
}

/// A random bone: slanted any way, a side given (sometimes along the bone, so that the fallback
/// is chosen, sometimes none), one to five stations, forms with backs, offsets and their own
/// squareness now and then, and now and then a point.
fn random_bone(r: &mut Rng, at: V3) -> Bone {
    let point = r.unit() < 0.15;
    let d = r.v3(-0.4, 0.4);
    let tail = if point { at } else { [at[0] + d[0], at[1] + d[1], at[2] + d[2]] };
    let side = match r.pick(3) {
        0 => None,
        1 => Some(d),
        _ => Some(r.v3(-1.0, 1.0)),
    };
    let n = if point { 1 } else { 1 + r.pick(5) };
    let mut t = r.range(-0.1, 0.1);
    let mut sections = Vec::new();
    for _ in 0..n {
        sections.push([t as f32, r.range(0.02, 0.08) as f32, r.range(0.02, 0.08) as f32]);
        t += r.range(0.15, 0.4);
    }
    let square = [2.0, 4.0, 8.0, r.range(2.0, 12.0) as f32][r.pick(4)];
    let forms = if r.unit() < 0.5 {
        let own = r.unit() < 0.5;
        sections
            .iter()
            .map(|s| Form { back: s[2] * r.range(0.6, 1.4) as f32, offset: [r.range(-0.005, 0.005) as f32, r.range(-0.005, 0.005) as f32], square: if own { r.range(2.0, 12.0) as f32 } else { square } })
            .collect()
    } else {
        Vec::new()
    };
    Bone { head: at, tail, side, square, sections, forms }
}

/// A random body: two to six bones (a chain, so that some joints have seams), swells now and
/// then, somewhere within a few metres of the origin.
fn random_body(r: &mut Rng) -> Flesh {
    loop {
        let n = 2 + r.pick(5);
        let mut at = r.v3(-3.0, 3.0);
        let mut bones = Vec::new();
        let mut parents = Vec::new();
        for i in 0..n {
            let b = random_bone(r, at);
            at = b.tail;
            bones.push(b);
            parents.push(i.checked_sub(1));
        }
        let swells: Vec<Swell> = (0..r.pick(3)).map(|_| Swell { bone: r.pick(n), at: [r.range(0.0, 1.0) as f32, r.range(-0.02, 0.02) as f32, r.range(-0.02, 0.02) as f32], radii: r.v3(0.02, 0.06) }).collect();
        let smooth = r.range(0.005, 0.05) as f32;
        if let Ok(f) = Flesh::jointed(&bones, &swells, smooth, 0.04, &joints_of(&bones, &parents)) {
            return f;
        }
    }
}

fn bodies() -> Vec<Flesh> {
    let mut r = Rng(0x15_17_7A);
    let mut out: Vec<Flesh> = (0..200).map(|_| random_body(&mut r)).collect();
    for sex in [specula_corpus::Sex::Male, specula_corpus::Sex::Female] {
        let body = specula_corpus::Body::typical(sex);
        out.push(crate::homo::Homo::new(&body, &crate::homo::SHAPING).field().expect("the median body builds").flesh().clone());
    }
    out
}

/// How far `x` is outside `iv` (0 inside).
fn off(iv: Iv, x: f64) -> f64 {
    (iv.lo() - x).max(x - iv.hi()).max(0.0)
}

/// Item 1: each part's exact frame has orthonormal rows within their widths, and lies within
/// `4u` of caro's stored frame; each seam's normal is a unit within its width and within `4u`
/// of the stored one; the spans hold the `f64` difference of the stored stations; `1 + σ²` and
/// `1/p` hold their `f64` evaluations and lie within `f32` rounding of what caro stores.
#[test]
fn the_derived_numbers_are_enclosed() {
    let (mut widest, mut most_off, mut frames, mut points, mut fallbacks, mut seams, mut spans) = (0.0f64, 0.0f64, 0, 0, 0, 0, 0);
    for flesh in bodies() {
        let d = Derived::of(&flesh);
        assert_eq!(d.parts.len(), flesh.parts());
        for (i, p) in d.parts.iter().enumerate() {
            let facts = flesh.part_facts(i);
            points += usize::from(facts.point);
            fallbacks += usize::from(facts.side == [0.0, 0.0, 1.0] || facts.side == [1.0, 0.0, 0.0]);
            frames += 1;
            for a in 0..3 {
                for b in 0..3 {
                    let dot = p.frame[a].dot(p.frame[b]);
                    let want = if a == b { 1.0 } else { 0.0 };
                    assert!(dot.contains(want), "part {i}: row {a} · row {b} = {dot:?}, not {want}");
                }
            }
            let stored = flesh.part_frame(i);
            for (row, srow) in p.frame.iter().zip(stored) {
                for (c, &sc) in row.0.iter().zip(&srow) {
                    widest = widest.max(c.width());
                    let o = off(*c, f64::from(sc));
                    most_off = most_off.max(o);
                    assert!(o <= 4.0 * U32, "part {i}: stored {sc} is {o:e} off the exact frame's {c:?}");
                }
            }
            let st = flesh.part_stations(i);
            assert_eq!(p.spans.len(), st.len().saturating_sub(1));
            for (s, w) in p.spans.iter().zip(st.windows(2)) {
                spans += 1;
                assert!(s.contains(f64::from(w[1]) - f64::from(w[0])), "part {i}: span {s:?}");
                assert!(s.lo() > 0.0, "part {i}: a span is positive");
            }
            if let (Some(one), Some((cap, stored_one))) = (p.cap_one, flesh.part_caps(i)) {
                for e in 0..2 {
                    let s = f64::from(cap[e]);
                    assert!(one[e].contains(1.0 + s * s), "part {i}: 1 + σ² {:?}", one[e]);
                    assert!(off(one[e], f64::from(stored_one[e])) <= U32 * 2.0, "part {i}: stored 1 + σ² {}", stored_one[e]);
                }
            }
            if let (Some(inv), Some(sq)) = (p.inv_square, flesh.part_square(i)) {
                assert!(inv.contains(1.0 / f64::from(sq)), "part {i}: 1/p {inv:?}");
                assert!(off(inv, f64::from(1.0 / sq)) <= U32, "part {i}: fl(1/p)");
            }
        }
        for (j, n) in d.seam_normals.iter().enumerate() {
            seams += 1;
            assert!(n.dot(*n).contains(1.0), "seam {j}: |ν̂|² = {:?}", n.dot(*n));
            for (c, &sc) in n.0.iter().zip(&flesh.seam_normal(j)) {
                widest = widest.max(c.width());
                assert!(off(*c, f64::from(sc)) <= 4.0 * U32, "seam {j}: stored {sc} off {c:?}");
            }
        }
    }
    assert!(points > 0 && fallbacks > 0 && seams > 0 && spans > 0, "the bodies have point bones ({points}), fallback sides ({fallbacks}), seams ({seams}) and spans ({spans})");
    // Measured: the widest component 8.2e-14 (a side nearly along its bone: the side's row is
    // its part across `e` over that part's length, which the picking allows down to 1e-6 of
    // it), the stored frame at most 2.98e-8 off the exact one (half an f32 step), over 1,096
    // frames (154 point bones, 666 fallback sides) and 21 seams.
    assert!(widest < 1e-12, "widest component {widest:e}");
    assert!(most_off <= U32, "the stored frame is {most_off:e} off: more than f32's rounding");
    assert!(frames > 500, "{frames} frames");
}

/// A frame whose numbers are exact in `f32` (along X, the side Y) is enclosed as itself, and a
/// point bone's direction is +Y exactly.
#[test]
fn an_exact_frame_is_itself() {
    let f = exact_frame([1.0, 2.0, 3.0], [3.0, 2.0, 3.0], [0.5, 4.0, 0.0], false);
    for (row, want) in f.iter().zip([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]) {
        for (c, w) in row.0.iter().zip(want) {
            assert!(c.contains(w) && c.width() < 4e-15, "{c:?} against {w}");
        }
    }
    let p = exact_frame([1.0, 2.0, 3.0], [1.0, 2.0, 3.0], [1.0, 0.0, 0.0], true);
    assert_eq!(p[0], Iv3::point([0.0, 1.0, 0.0]));
}
