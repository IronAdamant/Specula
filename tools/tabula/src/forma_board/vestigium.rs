//! The trace (FORM_MEND T.1): a member's section at a station, normalised by its own box, as
//! `rho` at 72 angles and its harmonics to order 8, for the references and for our own figure
//! alike, and where ours differs (`tabula form-board --trace`).
//!
//! The frame of a section: `x` toward the body's left (a limb's outer side: only the left limbs
//! are traced), `z` forward. The loop is normalised by its own box: `(x - x_c) / b`,
//! `(z - z_c) / d`, with `b` and `d` the box's half-breadth and half-depth and `(x_c, z_c)` its
//! middle. `rho(theta)` is the distance from the box's middle to the loop along the ray at
//! `theta` from the front, turning toward the left: the ray's direction is `(sin theta,
//! cos theta)`. An ellipse gives 1 at every angle; a box `sqrt 2` at its corners.
//!
//! The harmonics are T.1's, `rho = a_0 + sum_k (a_k cos k theta + b_k sin k theta)`. With
//! `theta` from the front, a box's corners lie at 45 degrees, where `cos 4 theta` is -1: **a
//! box's `a_4` is negative** (a superellipse of exponent 4: -0.093). T.1's words ("positive:
//! full at the four corners") have the sign the other way; the formula is kept and the words
//! are the ones that are wrong.

/// A point of a section, `(x, z)`.
pub type P2 = [f64; 2];

/// How many angles `rho` is sampled at: every 5 degrees.
pub const ANGLES: usize = 72;

/// The highest order of the harmonics.
pub const ORDER: usize = 8;

/// The angle of sample `j`, radians from the front, turning toward the body's left.
pub fn angle(j: usize) -> f64 {
    (j as f64 * 360.0 / ANGLES as f64).to_radians()
}

/// Two crossings of one ray nearer than this (in the box's units) are one: a ray through a
/// vertex meets the two edges that share it at the same place.
const SAME: f64 = 1e-9;

/// `rho` at the 72 angles of a loop already normalised by its box, with the box's middle at the
/// origin: the outermost crossing of each ray, how many rays cross the loop more than once (the
/// loop is then not star-shaped about the middle), and how many meet it nowhere (an open chain;
/// their `rho` is 0).
#[derive(Clone, Debug, PartialEq)]
pub struct Rays {
    pub rho: [f64; ANGLES],
    pub many: usize,
    pub none: usize,
}

/// `a x b`, the `y` part of the cross product of two vectors of the level plane.
fn cross(a: P2, b: P2) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

/// The rays of a loop normalised by its box (its points in order; closed by the edge from the
/// last point to the first).
pub fn rays(pts: &[P2]) -> Rays {
    let mut rho = [0.0; ANGLES];
    let (mut many, mut none) = (0, 0);
    let n = pts.len();
    for (j, r) in rho.iter_mut().enumerate() {
        let u = [angle(j).sin(), angle(j).cos()];
        let mut ts: Vec<f64> = Vec::new();
        for i in 0..n {
            let (a, b) = (pts[i], pts[(i + 1) % n]);
            let e = [b[0] - a[0], b[1] - a[1]];
            let den = cross(u, e);
            if den.abs() < 1e-15 {
                continue;
            }
            // origin + t u = a + s e.
            let t = cross(a, e) / den;
            let s = cross(a, u) / den;
            // Both ends taken, a little beyond: a ray through a vertex must not slip between its
            // two edges by a rounding; the two crossings it then makes are one (below).
            if t > SAME && (-SAME..=1.0 + SAME).contains(&s) {
                ts.push(t);
            }
        }
        ts.sort_by(f64::total_cmp);
        ts.dedup_by(|a, b| (*a - *b).abs() < SAME);
        match ts.last() {
            Some(&t) => *r = t,
            None => none += 1,
        }
        if ts.len() > 1 {
            many += 1;
        }
    }
    Rays { rho, many, none }
}

/// A member with a left and a right half (the trunk): `rho(theta)` and `rho(-theta)` averaged,
/// and the greatest difference of the two halves.
pub fn mirrored(rho: &[f64; ANGLES]) -> ([f64; ANGLES], f64) {
    let mut out = [0.0; ANGLES];
    let mut most = 0.0f64;
    for j in 0..ANGLES {
        let k = (ANGLES - j) % ANGLES;
        out[j] = (rho[j] + rho[k]) * 0.5;
        most = most.max((rho[j] - rho[k]).abs());
    }
    (out, most)
}

/// The harmonics of `rho` to order 8: `rho(theta) = a_0 + sum_k (a_k cos k theta + b_k sin k
/// theta)`. `b[0]` is always 0.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Harmonics {
    pub a: [f64; ORDER + 1],
    pub b: [f64; ORDER + 1],
}

impl Harmonics {
    /// The harmonics of the samples (exact for the 72 samples as a trigonometric sum).
    pub fn of(rho: &[f64; ANGLES]) -> Harmonics {
        let (mut a, mut b) = ([0.0; ORDER + 1], [0.0; ORDER + 1]);
        let n = ANGLES as f64;
        a[0] = rho.iter().sum::<f64>() / n;
        for k in 1..=ORDER {
            for (j, r) in rho.iter().enumerate() {
                let t = k as f64 * angle(j);
                a[k] += r * t.cos();
                b[k] += r * t.sin();
            }
            a[k] *= 2.0 / n;
            b[k] *= 2.0 / n;
        }
        Harmonics { a, b }
    }
    /// `rho_8` at `theta` (radians).
    pub fn at(&self, theta: f64) -> f64 {
        self.a[0] + (1..=ORDER).map(|k| self.a[k] * (k as f64 * theta).cos() + self.b[k] * (k as f64 * theta).sin()).sum::<f64>()
    }
    /// The mean of several, harmonic by harmonic.
    pub fn mean(hs: &[Harmonics]) -> Harmonics {
        let n = hs.len().max(1) as f64;
        let mut m = Harmonics { a: [0.0; ORDER + 1], b: [0.0; ORDER + 1] };
        for h in hs {
            for k in 0..=ORDER {
                m.a[k] += h.a[k] / n;
                m.b[k] += h.b[k] / n;
            }
        }
        m
    }
}

/// The remainder `rho - rho_8` where it is greatest: its value (with its sign) and its angle in
/// degrees.
pub fn remainder(rho: &[f64; ANGLES], h: &Harmonics) -> (f64, f64) {
    let mut best = (0.0f64, 0.0);
    for (j, r) in rho.iter().enumerate() {
        let v = r - h.at(angle(j));
        if v.abs() > best.0.abs() {
            best = (v, j as f64 * 360.0 / ANGLES as f64);
        }
    }
    best
}

/// The length round a closed polygon.
pub fn perimeter(pts: &[P2]) -> f64 {
    let n = pts.len();
    (0..n).map(|i| (pts[(i + 1) % n][0] - pts[i][0]).hypot(pts[(i + 1) % n][1] - pts[i][1])).sum()
}

/// The convex hull of the points, counter-clockwise (the monotone chain).
pub fn hull(pts: &[P2]) -> Vec<P2> {
    let mut p: Vec<P2> = pts.to_vec();
    p.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    p.dedup();
    if p.len() < 3 {
        return p;
    }
    let turn = |o: P2, a: P2, b: P2| cross([a[0] - o[0], a[1] - o[1]], [b[0] - o[0], b[1] - o[1]]);
    let mut lower: Vec<P2> = Vec::new();
    for &q in &p {
        while lower.len() >= 2 && turn(lower[lower.len() - 2], lower[lower.len() - 1], q) <= 0.0 {
            lower.pop();
        }
        lower.push(q);
    }
    let mut upper: Vec<P2> = Vec::new();
    for &q in p.iter().rev() {
        while upper.len() >= 2 && turn(upper[upper.len() - 2], upper[upper.len() - 1], q) <= 0.0 {
            upper.pop();
        }
        upper.push(q);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

/// The perimeter of the ellipse of half-axes `b` and `d` (the trapezoid rule over the whole
/// turn, which for a smooth periodic integrand is exact to the last places at this count).
pub fn ellipse_perimeter(b: f64, d: f64) -> f64 {
    const N: usize = 4096;
    let step = std::f64::consts::TAU / N as f64;
    (0..N).map(|i| (b * (i as f64 * step).cos()).hypot(d * (i as f64 * step).sin())).sum::<f64>() * step
}

/// A member's section at a station, traced (T.1). Lengths in metres.
#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    /// The box: half-breadth, half-depth and middle.
    pub b: f64,
    pub d: f64,
    pub xc: f64,
    pub zc: f64,
    /// `rho` at the 72 angles (for a member with two halves, the halves averaged).
    pub rho: [f64; ANGLES],
    /// Rays that cross the loop more than once, and rays that meet it nowhere.
    pub many: usize,
    pub none: usize,
    /// For a member with two halves: the greatest difference of `rho(theta)` and `rho(-theta)`.
    pub halves: Option<f64>,
    pub h: Harmonics,
    /// The remainder `rho - rho_8` where greatest, and its angle (degrees).
    pub rem: (f64, f64),
    /// The loop's length round, and its convex hull's (the tape's).
    pub girth: f64,
    pub hull: f64,
    /// The tape's fullness: the hull's perimeter over the perimeter of the ellipse of half-axes
    /// `b` and `d`.
    pub fullness: f64,
    /// Where the loop is widest front to back: 0 at its back, 1 at its front
    /// ([`super::sectio::Shape::widest_at`]).
    pub widest_at: f64,
    /// Whether the cut's chain closed.
    pub closed: bool,
}

/// The section of a loop (its points in order, `(x, z)` in metres, in the frame above), or
/// `None` for a loop of no breadth or depth. `two_halves`: the trunk (its halves averaged, its
/// sines left out).
pub fn section(pts: &[P2], closed: bool, two_halves: bool) -> Option<Section> {
    if pts.len() < 3 {
        return None;
    }
    let e = pts.iter().fold([f64::MAX, f64::MIN, f64::MAX, f64::MIN], |e, p| [e[0].min(p[0]), e[1].max(p[0]), e[2].min(p[1]), e[3].max(p[1])]);
    let (b, d) = ((e[1] - e[0]) * 0.5, (e[3] - e[2]) * 0.5);
    if b <= 0.0 || d <= 0.0 {
        return None;
    }
    let (xc, zc) = ((e[0] + e[1]) * 0.5, (e[2] + e[3]) * 0.5);
    let normal: Vec<P2> = pts.iter().map(|p| [(p[0] - xc) / b, (p[1] - zc) / d]).collect();
    let r = rays(&normal);
    let (rho, halves) = if two_halves {
        let (m, most) = mirrored(&r.rho);
        (m, Some(most))
    } else {
        (r.rho, None)
    };
    let mut h = Harmonics::of(&rho);
    if two_halves {
        h.b = [0.0; ORDER + 1];
    }
    let rem = remainder(&rho, &h);
    let hull_len = perimeter(&hull(pts));
    let lp = super::sectio::Loop { pts: pts.to_vec(), closed };
    let widest_at = super::sectio::shape(&lp).map_or(f64::NAN, |s| s.widest_at);
    Some(Section {
        b,
        d,
        xc,
        zc,
        rho,
        many: r.many,
        none: r.none,
        halves,
        h,
        rem,
        girth: perimeter(pts),
        hull: hull_len,
        fullness: hull_len / ellipse_perimeter(b, d),
        widest_at,
        closed,
    })
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use std::f64::consts::{PI, SQRT_2, TAU};

    /// A closed curve `x = b r(t) sin t`, `z = c + d r(t) cos t` of `n` points, from the front
    /// turning toward the left.
    pub fn curve(n: usize, f: &dyn Fn(f64) -> P2) -> Vec<P2> {
        (0..n).map(|i| f(TAU * i as f64 / n as f64)).collect()
    }

    fn ellipse(b: f64, d: f64, n: usize) -> Vec<P2> {
        curve(n, &|t| [0.3 + b * t.sin(), -0.2 + d * t.cos()])
    }

    /// The superellipse `|x|^p + |z|^p = 1`, its `rho` at `t` in closed form.
    fn super_rho(p: f64, t: f64) -> f64 {
        (t.sin().abs().powf(p) + t.cos().abs().powf(p)).powf(-1.0 / p)
    }

    #[test]
    fn an_ellipse_cut_gives_a0_one_and_nothing_else() {
        for two in [false, true] {
            let s = section(&ellipse(0.16, 0.11, 1440), true, two).unwrap();
            assert!((s.b - 0.16).abs() < 1e-9 && (s.d - 0.11).abs() < 1e-9, "{} {}", s.b, s.d);
            assert!((s.h.a[0] - 1.0).abs() < 1e-3, "{:?}", s.h);
            for k in 1..=ORDER {
                assert!(s.h.a[k].abs() < 1e-3 && s.h.b[k].abs() < 1e-3, "k {k}: {:?}", s.h);
            }
            assert!(s.rem.0.abs() < 1e-3 && s.many == 0 && s.none == 0, "{s:?}");
            // Every fourth point of 1440 lies on a sampled ray: a ray through a vertex is met.
            assert!(s.rho.iter().all(|r| (r - 1.0).abs() < 1e-5), "{:?}", s.rho);
            assert!((s.fullness - 1.0).abs() < 1e-3, "an ellipse's tape is its own: {}", s.fullness);
            assert!((s.girth - ellipse_perimeter(0.16, 0.11)).abs() < 1e-4);
            assert!((s.widest_at - 0.5).abs() < 0.01, "{}", s.widest_at);
            assert_eq!(s.halves.is_some(), two);
        }
    }

    #[test]
    fn a_superellipse_of_exponent_4_gives_its_closed_form_a4() {
        let p = 4.0;
        let pts = curve(2880, &|t| {
            let r = super_rho(p, t);
            [0.2 * r * t.sin(), 0.1 * r * t.cos()]
        });
        let s = section(&pts, true, true).unwrap();
        // The closed form: a_4 = (1/pi) integral of rho cos 4t, by the trapezoid rule on a fine
        // grid (independent of the 72 samples).
        let n = 100_000;
        let a4 = (0..n).map(|i| { let t = TAU * i as f64 / n as f64; super_rho(p, t) * (4.0 * t).cos() }).sum::<f64>() * TAU / n as f64 / PI;
        let a0 = (0..n).map(|i| super_rho(p, TAU * i as f64 / n as f64)).sum::<f64>() / n as f64;
        // Full at the corners, which lie at 45 degrees from the front, where cos 4t is -1: a_4 < 0
        // (T.1 says positive; its own convention gives the sign here).
        assert!(a4 < -0.02, "full at the corners: {a4}");
        assert!((s.h.a[4] - a4).abs() < 1e-3, "{} against {a4}", s.h.a[4]);
        assert!((s.h.a[0] - a0).abs() < 1e-3, "{} against {a0}", s.h.a[0]);
        for k in [1, 2, 3, 5, 6, 7] {
            assert!(s.h.a[k].abs() < 1e-3, "k {k}: {:?}", s.h.a);
        }
    }

    #[test]
    fn a_square_reaches_root_two_at_45_degrees() {
        let sq = vec![[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]];
        let s = section(&sq, true, false).unwrap();
        assert!((s.rho[9] - SQRT_2).abs() < 1e-9, "45 deg: {}", s.rho[9]);
        assert!((s.rho[0] - 1.0).abs() < 1e-9 && (s.rho[18] - 1.0).abs() < 1e-9);
        assert!(s.h.a[4] < -0.05 && s.many == 0, "the corners at 45 deg: a_4 < 0: {s:?}");
        assert!((s.fullness - 8.0 / ellipse_perimeter(1.0, 1.0)).abs() < 1e-9, "the box's tape over the circle's");
    }

    /// Two half-ellipses of the same breadth: in front of depth `front`, behind of depth `back`.
    fn egg(front: f64, back: f64) -> Vec<P2> {
        curve(1440, &|t| [0.12 * t.sin(), if t.cos() >= 0.0 { front } else { back } * t.cos()])
    }

    #[test]
    fn the_box_centres_a_loop_so_an_egg_s_a1_says_where_its_fullness_sits() {
        // Broad behind (the deeper half in front is the narrow end of the egg): the widest is
        // behind the box's middle, so a_1 < 0; and the other way round.
        let behind = section(&egg(0.15, 0.05), true, true).unwrap();
        let front = section(&egg(0.05, 0.15), true, true).unwrap();
        assert!(behind.h.a[1] < -0.02 && front.h.a[1] > 0.02, "{} {}", behind.h.a[1], front.h.a[1]);
        assert!((behind.h.a[1] + front.h.a[1]).abs() < 1e-9, "mirror images");
        assert!(behind.widest_at < 0.5 && front.widest_at > 0.5);
        // A circle off the box's middle cannot be: the box centres it.
        let c = section(&curve(720, &|t| [0.4 + 0.1 * t.sin(), 0.7 + 0.1 * t.cos()]), true, false).unwrap();
        assert!(c.h.a[1].abs() < 1e-4 && c.h.b[1].abs() < 1e-4, "{:?}", c.h);
    }

    #[test]
    fn a_loop_not_star_shaped_is_counted() {
        // A ring open over 60 degrees behind: the rays toward the ring cross its inner and its
        // outer edge.
        let mut pts: Vec<P2> = (0..=300).map(|i| { let t = (-150.0 + i as f64).to_radians(); [t.sin(), t.cos()] }).collect();
        pts.extend((0..=300).rev().map(|i| { let t = (-150.0 + i as f64).to_radians(); [0.6 * t.sin(), 0.6 * t.cos()] }));
        let s = section(&pts, true, false).unwrap();
        assert!(s.many > 40, "{}", s.many);
        // A star-shaped one is not.
        assert_eq!(section(&egg(0.1, 0.07), true, false).unwrap().many, 0);
    }

    #[test]
    fn the_halves_are_averaged_and_their_difference_said() {
        // A triangle turned a little: its halves differ (a first harmonic alone would be a
        // circle off the middle, which the box takes out).
        let pts = curve(1440, &|t| { let r = 1.0 + 0.05 * (3.0 * (t - 0.3)).cos(); [r * t.sin(), r * t.cos()] });
        let one = section(&pts, true, false).unwrap();
        let two = section(&pts, true, true).unwrap();
        assert!(one.h.b[3].abs() > 0.02 && two.h.b == [0.0; ORDER + 1], "{:?}", one.h);
        assert!(two.halves.unwrap() > 0.01, "{:?}", two.halves);
        for j in 0..ANGLES {
            assert!((two.rho[j] - two.rho[(ANGLES - j) % ANGLES]).abs() < 1e-12);
            assert!((two.rho[j] - (one.rho[j] + one.rho[(ANGLES - j) % ANGLES]) * 0.5).abs() < 1e-12);
        }
    }

    #[test]
    fn turning_a_section_turns_its_harmonics() {
        // rho = 1 + e cos 3(t - phi): the box moves by e squared, so (a_3, b_3) turn by 3 phi.
        let e = 0.02;
        let at = |phi: f64| {
            let pts = curve(2880, &|t| { let r = 1.0 + e * (3.0 * (t - phi)).cos(); [r * t.sin(), r * t.cos()] });
            section(&pts, true, false).unwrap().h
        };
        let (h0, h30) = (at(0.0), at(30f64.to_radians()));
        assert!((h0.a[3] - e).abs() < 2e-3 && h0.b[3].abs() < 2e-3, "{:?}", h0);
        // 3 x 30 deg: the cosine goes to the sine.
        assert!(h30.a[3].abs() < 2e-3 && (h30.b[3] - e).abs() < 2e-3, "{:?}", h30);
    }

    #[test]
    fn the_harmonics_give_back_a_trigonometric_sum() {
        let mut rho = [0.0; ANGLES];
        for (j, r) in rho.iter_mut().enumerate() {
            let t = angle(j);
            *r = 1.0 + 0.1 * t.cos() - 0.05 * (2.0 * t).sin() + 0.03 * (4.0 * t).cos() + 0.01 * (8.0 * t).sin();
        }
        let h = Harmonics::of(&rho);
        let want = [(0, 1.0, 0.0), (1, 0.1, 0.0), (2, 0.0, -0.05), (4, 0.03, 0.0), (8, 0.0, 0.01)];
        for (k, a, b) in want {
            assert!((h.a[k] - a).abs() < 1e-12 && (h.b[k] - b).abs() < 1e-12, "k {k}: {:?}", h);
        }
        assert!(remainder(&rho, &h).0.abs() < 1e-12);
        assert!((h.at(1.0) - (1.0 + 0.1 * 1f64.cos() - 0.05 * 2f64.sin() + 0.03 * 4f64.cos() + 0.01 * 8f64.sin())).abs() < 1e-12);
    }
}
