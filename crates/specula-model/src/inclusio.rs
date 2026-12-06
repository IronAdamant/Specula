//! **The body's field enclosed** (`inclusio`, a shutting in): the exact field `E` of a body's
//! stored numbers, read in outward-rounded `f64` intervals ([`specula_core::intervallum`]).
//! DISTANCE_FIELDS.md 7.15 is the text this module is built from, and its build list the order:
//!
//! - **Item 1, the derived numbers enclosed once a body** ([`Derived`]): each part's exact frame
//!   from its bone's head, tail and chosen side (7.15, "What is enclosed"; caro keeps those and
//!   the point-bone decision as stored facts), each seam's `ν/|ν|`, a bone's `1/p`, each cap's
//!   `1 + σ²` and each piece's exact span `t_{j+1} − t_j`. caro computes each of these in `f64`
//!   and rounds it to `f32` for its field; `E` takes the exact numbers, and these are intervals
//!   that hold them.
//!
//! Only `+ − × ÷ √`, rounded outward, are used on the interval side (7.14's lemma); nothing
//! transcendental, no platform maths. An enclosure that is [`Iv::ENTIRE`] or has an infinite end
//! is "not proved" at that point, never a side.
//!
//! Why the name: the module is the enclosure (`inclusio`) of the field `certa` encloses for
//! cones, for caro's body; `ambitus` (the outline) and `certa` were taken.

use crate::caro::{Flesh, MAX_PARTS};
use crate::math3::V3;
use specula_core::intervallum::{Iv, Iv3};

/// A part's derived numbers, enclosed (DISTANCE_FIELDS.md 7.15, "What is enclosed").
#[derive(Clone, Debug, PartialEq)]
pub struct PartDerived {
    /// The exact frame's rows: the direction `e` (+Y for a point bone), toward the side `s`
    /// (the chosen side less its part along `e`, over its length) and across, `w = e × s`.
    pub frame: [Iv3; 3],
    /// Each piece's exact span `t_{j+1} − t_j` of the stored stations (none for a bone of one
    /// station or a swell).
    pub spans: Vec<Iv>,
    /// Each cap's `1 + σ²` from its stored `σ`, at the head and the tail (`None` for a swell).
    pub cap_one: Option<[Iv; 2]>,
    /// `1/p` of the bone's one squareness (`None` for a swell, or where each point has its own).
    pub inv_square: Option<Iv>,
}

/// A body's derived numbers enclosed once (build item 1): what `E` takes exactly where caro's
/// field reads a rounding.
#[derive(Clone, Debug, PartialEq)]
pub struct Derived {
    /// One a part, in the body's order.
    pub parts: Vec<PartDerived>,
    /// Each seam's unit normal `ν/|ν|` of its stored `ν`, in the body's order.
    pub seam_normals: Vec<Iv3>,
}

fn iv3_sub(a: Iv3, b: Iv3) -> Iv3 {
    Iv3([a.0[0] - b.0[0], a.0[1] - b.0[1], a.0[2] - b.0[2]])
}

fn iv3_cross(a: Iv3, b: Iv3) -> Iv3 {
    let [a0, a1, a2] = a.0;
    let [b0, b1, b2] = b.0;
    Iv3([a1 * b2 - a2 * b1, a2 * b0 - a0 * b2, a0 * b1 - a1 * b0])
}

fn point3(v: V3) -> Iv3 {
    Iv3::point(v.map(f64::from))
}

/// The exact frame of a bone from its head `a`, tail `b`, chosen side and point flag: `e =
/// (b − a)/|b − a|` (+Y for a point), `s` the side less its part along `e` over its length,
/// `w = e × s`, each row enclosed (I1; a direction's components by [`Iv3::direction`], the
/// exact range over its box).
pub fn exact_frame(head: V3, tail: V3, side: V3, point: bool) -> [Iv3; 3] {
    let e = if point { Iv3::point([0.0, 1.0, 0.0]) } else { iv3_sub(point3(tail), point3(head)).direction() };
    let side = point3(side);
    let along = side.dot(e);
    let s = iv3_sub(side, e.times(along)).direction();
    [e, s, iv3_cross(e, s)]
}

impl Derived {
    /// Encloses `flesh`'s derived numbers. Bounded: at most [`MAX_PARTS`] parts of at most
    /// [`crate::caro::MAX_STATIONS`] stations, and [`crate::caro::MAX_SEAMS`] seams.
    pub fn of(flesh: &Flesh) -> Derived {
        let parts = (0..flesh.parts().min(MAX_PARTS))
            .map(|i| {
                let f = flesh.part_facts(i);
                let st = flesh.part_stations(i);
                PartDerived {
                    frame: exact_frame(f.head, f.tail, f.side, f.point),
                    spans: st.windows(2).map(|w| Iv::point(f64::from(w[1])) - Iv::point(f64::from(w[0]))).collect(),
                    cap_one: flesh.part_caps(i).map(|(cap, _)| cap.map(|s| Iv::ONE + Iv::point(f64::from(s)).sqr())),
                    inv_square: flesh.part_square(i).map(|p| Iv::ONE / Iv::point(f64::from(p))),
                }
            })
            .collect();
        let seam_normals = (0..flesh.seams())
            .map(|j| {
                let n = point3(flesh.seam_normal(j));
                n.direction()
            })
            .collect();
        Derived { parts, seam_normals }
    }
}

#[cfg(test)]
mod tests;
