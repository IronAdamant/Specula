//! The tests of item 6 (NERVUS.md, "The mesh tied to the field", sections 1 and 7): `A`'s singular
//! values, D1 and D2 on the ball, the capsule and the moved vertex, the two-sided bracket, the far
//! point, the transform that is no similarity, the ceilings, and the seeds the text names (`σ`
//! dropped from D1, caught only by a reading pushed by `σ`, T14; `d_hi` taken from another point
//! than the bracket's far end).

use super::*;
use crate::nervus::vinculum::cases::capsule;

/// A reading function, as `off_by` takes it.
type Read<'a> = &'a dyn Fn([f32; 3]) -> Value;

/// Runs `run` with the faults set to `f`, then puts them back.
fn with<T>(f: Faults, run: impl FnOnce() -> T) -> T {
    FAULTS.with(|c| c.set(f));
    let out = run();
    FAULTS.with(|c| c.set(Faults::default()));
    out
}

fn affine(cols: [[f32; 3]; 3], t: [f32; 3]) -> Affine {
    Affine { cols, t }
}

/// `s_min ≤ lo` and `s_max ≥ hi`, each within `1e-12` of itself.
fn holds_singular(a: &Affine, lo: f64, hi: f64) {
    let m = ToModel::of(a).unwrap_or_else(|e| panic!("{a:?}: {e}"));
    assert!(m.s_min() <= lo && lo - m.s_min() <= 1.0e-12 * lo, "{a:?}: s_min {} against {lo}", m.s_min());
    assert!(m.s_max() >= hi && m.s_max() - hi <= 1.0e-12 * hi, "{a:?}: s_max {} against {hi}", m.s_max());
}

#[test]
fn singular_values_hold_on_known_transforms() {
    holds_singular(&Affine::IDENTITY, 1.0, 1.0);
    holds_singular(&Affine::scale([2.0, 3.0, 0.5]), 0.5, 3.0);
    holds_singular(&Affine::scale([-1.0, 2.0, 1.0]), 1.0, 2.0);
    // A shear: x' = x + y. Its singular values are (√5 ± 1)/2 and 1.
    let shear = affine([[1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 0.0, 1.0]], [0.3, -0.2, 7.0]);
    let r5 = 5.0f64.sqrt();
    holds_singular(&shear, (r5 - 1.0) / 2.0, (r5 + 1.0) / 2.0);
    // A turn stored in f32, scaled by 2: AᵀA = diag(4 (c² + s²), 4, 4 (c² + s²)) exactly, with c and
    // s the f32 cosine and sine, so the singular values are 2 √(c² + s²) and 2.
    let turn = Affine::rotate_axis_deg(1, 30.0);
    let (c, s) = (f64::from(turn.cols[0][0]), f64::from(turn.cols[2][0]));
    let k = (c * c + s * s).sqrt();
    let scaled = affine(turn.cols.map(|col| col.map(|x| 2.0 * x)), [0.0; 3]);
    holds_singular(&scaled, 2.0 * k.min(1.0), 2.0 * k.max(1.0));
}

#[test]
fn a_transform_that_cannot_be_inverted_is_refused() {
    assert_eq!(ToModel::of(&Affine::scale([0.0, 1.0, 1.0])), Err(NotTied::Singular));
    assert_eq!(ToModel::of(&affine([[1.0, 2.0, 3.0], [0.0, 1.0, 0.0], [1.0, 2.0, 3.0]], [0.0; 3])), Err(NotTied::Singular));
    assert_eq!(ToModel::of(&affine([[f32::NAN, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], [0.0; 3])), Err(NotTied::NotFinite));
    assert_eq!(ToModel::of(&Affine::translate([f32::INFINITY, 0.0, 0.0])), Err(NotTied::NotFinite));
    assert_eq!(NotTied::Singular.to_string(), "not measured: the part's transform cannot be inverted");
}

/// A transform whose inverse is exact in `f64` (powers of two): `ρ` covers `q`'s distance from the
/// preimage, which is the rounding to `f32` alone.
#[test]
fn rho_covers_the_rounding_of_the_preimage() {
    let a = affine([[2.0, 0.0, 0.0], [0.0, 4.0, 0.0], [0.0, 0.0, 0.5]], [0.5, -0.25, 1.0]);
    let m = ToModel::of(&a).unwrap();
    for y in [[0.123_456_7f32, -3.3, 0.75], [10.1, 0.000_3, -2.2]] {
        let (q, rho) = m.to_field(y);
        let p = [(f64::from(y[0]) - 0.5) / 2.0, (f64::from(y[1]) + 0.25) / 4.0, (f64::from(y[2]) - 1.0) / 0.5];
        let off = norm([0, 1, 2].map(|k| f64::from(q[k]) - p[k]));
        assert!(off <= rho, "{y:?}: q is {off:e} from the preimage, rho {rho:e}");
        assert!(rho > 0.0 && rho < 1.0e-5, "{rho}");
    }
}

/// A closed-form ball reading: `H(q) = |q − c| − R` in `f64`, read as `[v − σ, v + σ]` where `v`
/// is `H` pushed by `push` (a share of `σ`) away from the surface (T14's reading).
fn ball_read(sigma: f64, push: f64) -> impl Fn([f32; 3]) -> Value {
    move |q: [f32; 3]| {
        let h = norm([0, 1, 2].map(|k| f64::from(q[k]) - f64::from(CENTRE[k]))) - f64::from(R);
        let v = h + push * sigma * if h < 0.0 { -1.0 } else { 1.0 };
        Value::about(v, sigma)
    }
}

/// The caro ball's reading pushed by `push` of its slack away from the surface.
fn pushed(flesh: &Flesh, push: f64) -> impl Fn([f32; 3]) -> Value + '_ {
    move |q: [f32; 3]| {
        let s = side(flesh, q);
        let sigma = (s.hi - s.lo) / 2.0;
        let v = (s.lo + s.hi) / 2.0;
        Value::about(v + push * sigma * if v < 0.0 { -1.0 } else { 1.0 }, sigma)
    }
}

/// The ball's vertex moved `eps` along the normal `[0.6, 0, 0.8]` (f32), with the normal.
fn moved(eps: f64) -> ([f32; 3], [f64; 3]) {
    (on_ball([0.6, 0.0, 0.8], f64::from(R) + eps), [0.6, 0.0, 0.8])
}

/// The slack of the caro ball at `y`.
fn slack_at(flesh: &Flesh, y: [f32; 3]) -> f64 {
    let s = side(flesh, y);
    (s.hi - s.lo) / 2.0
}

/// D1 within its slack of `ε` (section 7), and D2 above the truth, on the caro ball's vertex moved
/// 2 mm out and in.
#[test]
fn a_vertex_moved_two_millimetres_is_read_within_its_slack() {
    let ball = ball(CENTRE);
    let a = ToModel::identity();
    for eps in [2.0e-3, -2.0e-3] {
        let (y, n) = moved(eps);
        let truth = ball_truth(y);
        let o = off(&ball, &a, y, n, FAR_CAP).unwrap();
        let sigma = slack_at(&ball, y);
        let hi = o.far.expect("a bracket under the cap");
        assert_eq!(o.side, if eps > 0.0 { Sided::Outside } else { Sided::Inside });
        assert!(o.near <= truth && truth <= hi, "{eps}: [{}, {hi}] against {truth}", o.near);
        // The f32 reading's own error is about 5,000 times under σ: 1e-7 m is kept for it.
        assert!(o.near >= truth - sigma - o.rho - 1.0e-7, "{eps}: d_lo {} under {truth} - sigma {sigma:e} - rho {:e}", o.near, o.rho);
        assert!(o.readings <= MAX_VERTEX_READINGS, "{}", o.readings);
        let b = o.bracket.unwrap();
        assert!(!b.two_sided && b.bisections > 0, "{b:?}");
    }
}

/// T14: on the moved vertex, `σ` left out of D1 passes with any reading whose error is under the
/// truth (the caro ball's, the closed form's), and fails only with a reading pushed by `σ` toward
/// the far side.
#[test]
fn seed_sigma_dropped_from_d1_is_caught_only_by_a_pushed_reading() {
    let a = ToModel::identity();
    let ball = ball(CENTRE);
    for eps in [2.0e-3, -2.0e-3] {
        let (y, n) = moved(eps);
        let truth = ball_truth(y);
        let exact = ball_read(1.0e-5, 0.0);
        let push = ball_read(1.0e-5, 0.99);
        let caro_push = pushed(&ball, 0.99);
        let reads: [(&str, Read, bool); 4] = [
            ("the caro ball", &|q| side(&ball, q), false),
            ("the closed form", &exact, false),
            ("the closed form pushed by 0.99 sigma", &push, true),
            ("the caro ball pushed by 0.99 of its slack", &caro_push, true),
        ];
        for (name, read, catches) in reads {
            let near = off_by(read, &a, y, n, FAR_CAP).unwrap().near;
            assert!(near <= truth, "{name}, {eps}: d_lo {near} over {truth}");
            let seeded = with(Faults { sigma_dropped: true, ..Faults::default() }, || off_by(read, &a, y, n, FAR_CAP).unwrap().near);
            assert_eq!(seeded > truth, catches, "{name}, {eps}: seeded d_lo {seeded} against {truth}");
        }
    }
}

/// `d_hi` from the bracket's far end: from its near end (the last step of the vertex's own side)
/// it falls under the truth on the moved vertex.
#[test]
fn seed_the_far_end_taken_from_the_near_end_is_caught() {
    let ball = ball(CENTRE);
    let a = ToModel::identity();
    for eps in [2.0e-3, -2.0e-3] {
        let (y, n) = moved(eps);
        let truth = ball_truth(y);
        let hi = off(&ball, &a, y, n, FAR_CAP).unwrap().far.unwrap();
        assert!(hi >= truth);
        let seeded = with(Faults { far_near_end: true, ..Faults::default() }, || off(&ball, &a, y, n, FAR_CAP).unwrap().far.unwrap());
        assert!(seeded < truth, "{eps}: seeded d_hi {seeded} against {truth}");
    }
}

/// The side read at the bracket's last point read (`q + last u`, as the search read it in `f32`).
fn side_at_last(read: &dyn Fn([f32; 3]) -> Value, o: &Off) -> Sided {
    let b = o.bracket.expect("a bracket under the cap");
    read(f32s([0, 1, 2].map(|k| f64::from(o.q[k]) + b.last * o.direction[k]))).side()
}

/// The last point the search read in place of the far end. The moved vertex's ray is the ball's
/// radius, where the field is the distance: a last point certified on the vertex's own side lies
/// short of the crossing by its own `|H|`, more than `σ` less the reading's error, far over
/// `ends + ρ` (about 1e-7 m), so there the seed must be caught; a last point certified on the other
/// side is the far end itself, where the seed cannot show (`d_hi` unchanged); a last point of
/// unknown side lies in the band `|H| ≤ σ` on either side of the crossing, where the text
/// guarantees nothing. Under caro's slack (about 4e-5 m) the bisection ends on such a point, so on
/// caro the seed shows or not by where in the band the midpoint fell: each of the six vertices is
/// held to the implication its last point's side gives. A sound reading whose unknown band lies
/// wholly on the vertex's own side (`[h − 2σ, h]` outside, `[h, h + 2σ]` inside, `σ` = 0.25 mm)
/// puts every unknown midpoint short of the crossing: there the seed must be caught on every one
/// of the six.
#[test]
fn seed_the_far_end_taken_from_the_last_point_read_is_caught() {
    let ball = ball(CENTRE);
    let a = ToModel::identity();
    let last_read = Faults { far_last_read: true, ..Faults::default() };
    let caro = |q: [f32; 3]| side(&ball, q);
    for eps in [2.0e-3, -2.0e-3, 1.0e-3, -1.0e-3, 3.0e-3, -3.0e-3] {
        let (y, n) = moved(eps);
        let truth = ball_truth(y);
        // caro's reading: the implication of the last point's side.
        let o = off_by(&caro, &a, y, n, FAR_CAP).unwrap();
        let hi = o.far.unwrap();
        assert!(o.near <= truth && truth <= hi, "{eps}: [{}, {hi}] against {truth}", o.near);
        let seeded = with(last_read, || off_by(&caro, &a, y, n, FAR_CAP).unwrap().far.unwrap());
        let at_last = side_at_last(&caro, &o);
        if at_last == o.side {
            assert!(seeded < truth, "{eps}: the last point is of the own side, seeded d_hi {seeded} against {truth}");
        } else if at_last == o.side.other() {
            assert_eq!(seeded, hi, "{eps}: the last point is the far end");
        }
        // The reading whose unknown band is on the vertex's own side: caught on every vertex.
        let s = if eps > 0.0 { 1.0 } else { -1.0 };
        let band = move |q: [f32; 3]| {
            let h = norm([0, 1, 2].map(|k| f64::from(q[k]) - f64::from(CENTRE[k]))) - f64::from(R);
            Value::about(h - s * 2.5e-4, 2.5e-4)
        };
        let o = off_by(&band, &a, y, n, FAR_CAP).unwrap();
        let hi = o.far.unwrap();
        assert!(o.near <= truth && truth <= hi && o.side != Sided::Unknown, "band, {eps}: [{}, {hi}] against {truth}", o.near);
        assert_ne!(side_at_last(&band, &o), o.side.other(), "band, {eps}: the bisection ended on the far end");
        let seeded = with(last_read, || off_by(&band, &a, y, n, FAR_CAP).unwrap().far.unwrap());
        assert!(seeded < truth, "band, {eps}: seeded d_hi {seeded} against {truth}");
    }
}

/// T2's `ρ` in D1. Where the transform is no power of two, `q = fl₃₂(A⁻¹ y)` is off the preimage by
/// up to half of `f32`'s step a coordinate, at most `2⁻²⁴ |q|∞`; against caro's slack
/// `σ = 2⁻¹⁴ (|q|₁ + W)` that is at most `2⁻¹⁰ σ`, under the `0.01 σ` a reading pushed by `0.99 σ`
/// (T14) leaves: with caro's slack no reading of the text's form shows `ρ` dropped. A closed-form
/// reading of slack `1e-7` m pushed by 0.99 of it leaves `1e-9` m, under `q`'s rounding here (up to
/// about `1.6e-8` m along the normal) and under `ρ` (about `1.6e-7` m). Under `A = 3 I` every
/// vertex of the ball moved 2 mm out and in holds `d_lo ≤ truth`; where `q` rounded away from the
/// surface by more than `2e-9` m, `s_min` times the free radius with `ρ` left out passes the truth.
#[test]
fn rho_left_out_of_d1_is_caught_where_q_rounds_away_from_the_surface() {
    let three = ToModel::of(&Affine::scale([3.0, 3.0, 3.0])).unwrap();
    let read = ball_read(1.0e-7, 0.99);
    let h = |x: [f64; 3]| norm([0, 1, 2].map(|k| x[k] - f64::from(CENTRE[k]))) - f64::from(R);
    let mut must = 0;
    for eps in [2.0e-3, -2.0e-3] {
        for d in ball_directions() {
            let y = f32s([0, 1, 2].map(|k| 3.0 * (f64::from(CENTRE[k]) + (f64::from(R) + eps) * d[k])));
            // The truth in the model: the sphere of centre 3c and radius 3R (both exact in f64).
            let truth = (norm([0, 1, 2].map(|k| f64::from(y[k]) - 3.0 * f64::from(CENTRE[k]))) - 3.0 * f64::from(R)).abs();
            let o = off_by(&read, &three, y, d, FAR_CAP).unwrap();
            assert!(o.near <= truth && truth <= o.far.unwrap(), "{y:?}: [{}, {:?}] against {truth}", o.near, o.far);
            assert!(o.rho > 1.0e-7, "{y:?}: rho {:e}", o.rho);
            // How far q's rounding moved the point away from the surface.
            let away = h(f64s(o.q)).abs() - truth / 3.0;
            if away > 2.0e-9 {
                must += 1;
                let dropped = three.s_min() * o.value.free();
                assert!(dropped > truth, "{y:?}: q {away:e} away, d_lo without rho {dropped} against {truth}");
            }
        }
    }
    assert!(must > 0, "no vertex where q rounded away from the surface by more than the slack left");
}

/// T4 (a): on the surface the side is unknown, the bracket two-sided at the first step, `d_lo` 0.
#[test]
fn on_the_surface_the_bracket_is_two_sided() {
    let ball = ball(CENTRE);
    let a = ToModel::identity();
    for d in ball_directions() {
        let y = on_ball(d, f64::from(R));
        let o = off(&ball, &a, y, d, FAR_CAP).unwrap();
        let truth = ball_truth(y);
        assert_eq!(o.side, Sided::Unknown, "{y:?}");
        assert_eq!(o.near, 0.0);
        let b = o.bracket.unwrap();
        assert!(b.two_sided && b.t_a == -STEPS[0] && b.t_b == STEPS[0], "{b:?}");
        let hi = o.far.unwrap();
        assert!(truth <= hi && hi <= STEPS[0] + 1.0e-6, "{hi} against {truth}");
    }
}

/// T4 (a): a two-sided bracket needs both ends certified, of opposite sides. Under a closed-form
/// reading of slack 1.2 mm the vertex 1 mm inside is unknown; at the first steps the inner end is
/// certified inside and the outer unknown (`H` from −0.75 mm to +1 mm is within the slack), so the
/// bracket is first found at ±4 mm. One certified end and one unknown taken as a bracket would give
/// `d_hi` of 0.25 mm against a truth of 1 mm (review rev-vinc/1, finding 1, seed R3).
#[test]
fn a_two_sided_bracket_needs_both_ends_certified() {
    let a = ToModel::identity();
    let read = ball_read(1.2e-3, 0.0);
    let (y, n) = moved(-1.0e-3);
    let truth = ball_truth(y);
    let o = off_by(&read, &a, y, n, FAR_CAP).unwrap();
    let b = o.bracket.expect("a bracket under the cap");
    let far = o.far.unwrap();
    assert_eq!(o.side, Sided::Unknown);
    assert!(b.two_sided, "{b:?}");
    assert!(o.near <= truth && truth <= far, "[{}, {far}] against {truth}", o.near);
}

/// No bracket under the cap is "far", never the cap: a vertex 5 cm off (past 1.6 cm, the last
/// step), and the moved vertex under a cap of 1 mm.
#[test]
fn no_bracket_under_the_cap_is_not_measured() {
    let ball = ball(CENTRE);
    let a = ToModel::identity();
    let (y, n) = moved(5.0e-2);
    let o = off(&ball, &a, y, n, FAR_CAP).unwrap();
    assert!(o.far.is_none() && o.bracket.is_none() && o.far_reading().is_err() && o.near_reading().is_err(), "{o:?}");
    assert!(o.near > 0.04 && o.near <= ball_truth(y), "{}", o.near);
    let (y, n) = moved(2.0e-3);
    let o = off(&ball, &a, y, n, 1.0e-3).unwrap();
    assert!(o.far.is_none(), "{o:?}");
    assert!(matches!(off(&ball, &a, y, n, f64::NAN), Err(NotTied::Cap { .. })));
    assert!(matches!(off(&ball, &a, y, n, -1.0), Err(NotTied::Cap { .. })));
    assert_eq!(off(&ball, &a, y, [0.0; 3], FAR_CAP), Err(NotTied::NoDirection));
}

/// The capsule: points on its side and caps, and moved 2 mm out and in: every truth in
/// `[d_lo, d_hi]`.
#[test]
fn the_capsule_s_points_hold() {
    let (capsule, _) = capsule();
    let a = ToModel::identity();
    let r = f64::from(R);
    let pts = [[r, 0.0, 0.2], [0.0, r, 0.1], [-0.6 * r, 0.8 * r, 0.3], [0.0, 0.0, -r], [0.0, 0.0, 0.4 + r], [0.0, -(r + 2.0e-3), 0.25], [0.0, -(r - 2.0e-3), 0.25], [r + 2.0e-3, 0.0, -0.0]];
    for p in pts {
        let y = f32s(p);
        let u = capsule.normal_at(p, &mut Vec::new()).map_or([0.0, 1.0, 0.0], f64s);
        let o = off(&capsule, &a, y, u, FAR_CAP).unwrap();
        let truth = capsule_truth(y);
        assert!(o.near <= truth && truth <= o.far.unwrap(), "{p:?}: [{}, {:?}] against {truth}", o.near, o.far);
    }
}

/// T2: no similarity is asked for. Under `A = diag(1, 1, 2)` the ball becomes an ellipsoid; the
/// vertex moved `ε` off its long axis's pole is `2ε` from it in the model (the pole is nearest to
/// any point outside on that axis). `[s_min (ε − …), s_max (ε + …)]` holds it; `s_max` taken as
/// `s_min` does not. Under `2I` and a mirror both ends are tight.
#[test]
fn under_a_transform_that_is_no_similarity_the_interval_holds() {
    let ball = ball(CENTRE);
    let eps = 2.0e-3;
    for (cols, scale) in [([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 2.0f32]], 2.0), ([[2.0, 0.0, 0.0], [0.0, 2.0, 0.0], [0.0, 0.0, 2.0]], 2.0), ([[-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], 1.0)] {
        let a = ToModel::of(&affine(cols, [0.01, -0.02, 0.5])).unwrap();
        let p = [f64::from(CENTRE[0]), f64::from(CENTRE[1]), f64::from(CENTRE[2]) + f64::from(R) + eps];
        let y = f32s(a.apply(p));
        let truth = scale * eps;
        let o = off(&ball, &a, y, [0.0, 0.0, 1.0], FAR_CAP).unwrap();
        let hi = o.far.unwrap();
        assert!(o.near <= truth && truth <= hi, "{cols:?}: [{}, {hi}] against {truth}", o.near);
        if cols[0][0].abs() == cols[2][2] {
            assert!(truth - o.near < 1.0e-3 * scale, "{cols:?}: d_lo {} against {truth}", o.near);
        } else {
            let seeded = with(Faults { no_s_max: true, ..Faults::default() }, || off(&ball, &a, y, [0.0, 0.0, 1.0], FAR_CAP).unwrap().far.unwrap());
            assert!(seeded < truth, "s_max as s_min: {seeded} against {truth}");
        }
    }
    // The same ellipsoid's vertex moved `ε` off the pole of its short axis (x, scale 1): the pole is
    // its nearest point (the ellipsoid is convex and the point lies on the pole's normal), so the
    // truth is `1 · ε`, and only `s_min` (1) in D1 keeps `d_lo` under it; `s_max` (2) would put it
    // near `2 ε` (review rev-vinc/1, finding 2, seed R5).
    let a = ToModel::of(&affine([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 2.0]], [0.01, -0.02, 0.5])).unwrap();
    let p = [f64::from(CENTRE[0]) + f64::from(R) + eps, f64::from(CENTRE[1]), f64::from(CENTRE[2])];
    let y = f32s(a.apply(p));
    let o = off(&ball, &a, y, [1.0, 0.0, 0.0], FAR_CAP).unwrap();
    let hi = o.far.unwrap();
    assert!(o.near <= eps && eps <= hi, "short axis: [{}, {hi}] against {eps}", o.near);
    assert!(eps - o.near < 1.0e-3, "short axis: d_lo {} against {eps}", o.near);
}

/// `off` takes any direction and makes it unit: `[0, 0, 2]` reads as `[0, 0, 1]` does, to the bit.
/// Left unnormalised, the bracket's steps would be walked twice as far as `d_hi` says (review
/// rev-vinc/1, finding 4, seed R10).
#[test]
fn a_direction_not_unit_reads_as_its_unit() {
    let ball = ball(CENTRE);
    let a = ToModel::of(&affine([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 2.0]], [0.01, -0.02, 0.5])).unwrap();
    let p = [f64::from(CENTRE[0]), f64::from(CENTRE[1]), f64::from(CENTRE[2]) + f64::from(R) + 2.0e-3];
    let y = f32s(a.apply(p));
    let unit = off(&ball, &a, y, [0.0, 0.0, 1.0], FAR_CAP).unwrap();
    assert!(unit.far.is_some(), "{unit:?}");
    assert_eq!(off(&ball, &a, y, [0.0, 0.0, 2.0], FAR_CAP).unwrap(), unit);
}

/// The bisection stops at its ceiling or where the midpoint rounds to an end: a reading with no
/// slack never finds an unknown midpoint.
#[test]
fn the_bisection_is_bounded() {
    let a = ToModel::identity();
    for eps in [2.0e-3, -1.0e-3, 7.0e-3] {
        let (y, n) = moved(eps);
        let o = off_by(&ball_read(0.0, 0.0), &a, y, n, FAR_CAP).unwrap();
        let b = o.bracket.unwrap();
        assert!(b.bisections <= MAX_BISECTIONS && o.readings <= MAX_VERTEX_READINGS - 6, "{b:?} {}", o.readings);
        assert!(o.near <= ball_truth(y) && ball_truth(y) <= o.far.unwrap());
    }
}

/// The bisection's ceiling reached. An exact reading of the plane `x = c`, `c = 1e-12` m, read from
/// the origin along `+x`: the origin is certified inside, the first step's ends are inside (−0.25 mm)
/// and outside (+0.25 mm), and every midpoint after is certified (no slack) and near the origin, where
/// `f32`'s step (about `1e-19` m at `c`) is far under the interval left after 40 halvings (`2.3e-16`
/// m): so the bisection ends by its ceiling, never by rounding. The readings are counted exactly: the
/// point, the first step's two and the 40 bisections, which is the vertex's bound less the slope's
/// six and the six doubling steps not taken (review rev-vinc/1, finding 5, seeds R8 and R9).
#[test]
fn the_bisection_runs_into_its_ceiling_and_the_readings_are_counted() {
    let c = 1.0e-12;
    let plane = move |q: [f32; 3]| Value::about(f64::from(q[0]) - c, 0.0);
    let o = off_by(&plane, &ToModel::identity(), [0.0; 3], [1.0, 0.0, 0.0], FAR_CAP).unwrap();
    let b = o.bracket.expect("a bracket at the first step");
    assert_eq!(o.side, Sided::Inside);
    assert_eq!(b.bisections, MAX_BISECTIONS, "{b:?}");
    assert_eq!(o.readings, MAX_VERTEX_READINGS - 6 - 2 * (STEPS.len() - 1), "{b:?}");
    assert_eq!(o.readings, 1 + 2 + 40);
    assert!(o.near <= c && c <= o.far.unwrap(), "[{}, {:?}] against {c}", o.near, o.far);
}

/// A mesh of the ball's 26 vertices, one moved 2 mm out (index 7) and one copied (index 3 again
/// at the end).
fn ball_mesh() -> MeshData {
    let r = f64::from(R);
    let mut positions: Vec<[f32; 3]> = ball_directions().into_iter().map(|d| on_ball(d, r)).collect();
    positions[7] = on_ball(ball_directions()[7], r + 2.0e-3);
    positions.push(positions[3]);
    MeshData { positions, ..MeshData::default() }
}

/// Section 7's first seed's case: the vertex moved 2 mm is listed first among the farthest, at
/// its index, with `d_lo ≥ 2 mm − σ − ρ` (and the reading's own error); copies are read once.
#[test]
fn the_moved_vertex_is_listed_farthest_and_copies_are_read_once() {
    let ball = ball(CENTRE);
    let mesh = ball_mesh();
    let tied = tie_vertices(&ball, &ToModel::identity(), &mesh, FAR_CAP).unwrap();
    assert_eq!(tied.vertices.len(), 26);
    assert_eq!(tied.vertices[3].copies, 2);
    let first = tied.farthest(3)[0];
    assert_eq!(first.index, 7);
    let truth = ball_truth(mesh.positions[7]);
    let sigma = slack_at(&ball, first.off.q);
    assert!(first.off.near >= truth - sigma - first.off.rho - 1.0e-7 && first.off.near <= truth, "{} against {truth}", first.off.near);
    for v in &tied.vertices {
        let t = ball_truth(mesh.positions[v.index as usize]);
        assert!(v.off.near <= t && t <= v.off.far.unwrap(), "{}: {t}", v.index);
    }
    assert!(tied.readings <= 26 * MAX_VERTEX_READINGS);
    assert_eq!(tie_vertices(&ball, &ToModel::identity(), &mesh, FAR_CAP).unwrap(), tied, "the same mesh reads the same");
}

/// Where the field gives no slope the tie's bracket runs along `+Y`, and the answer says so: a
/// vertex 1 m from the ball (no part near, so `normal_at` has none) is `no_slope`; the ball's own
/// vertices, whose `+Y` neighbour `[0, 1, 0]` is a true slope, are not; `off` with a caller's
/// direction never is (review rev-vinc/1, finding 7).
#[test]
fn a_missing_slope_is_said() {
    let ball = ball(CENTRE);
    let far: [f32; 3] = [CENTRE[0], CENTRE[1] + 1.0, CENTRE[2]];
    assert!(ball.normal_at(f64s(far), &mut Vec::new()).is_none(), "the ball has a slope 1 m off");
    let mut mesh = ball_mesh();
    mesh.positions.push(far);
    let tied = tie_vertices(&ball, &ToModel::identity(), &mesh, FAR_CAP).unwrap();
    let last = tied.vertices.last().unwrap();
    assert_eq!(last.index as usize, mesh.positions.len() - 1);
    assert!(last.off.no_slope && last.off.direction == [0.0, 1.0, 0.0], "{:?}", last.off);
    for v in &tied.vertices[..tied.vertices.len() - 1] {
        assert!(!v.off.no_slope, "{}: {:?}", v.index, v.off);
    }
    // The vertex straight above the centre has the slope +Y itself, and is no fallback.
    let top = tied.vertices.iter().find(|v| mesh.positions[v.index as usize] == on_ball([0.0, 1.0, 0.0], f64::from(R))).unwrap();
    assert!(!top.off.no_slope && top.off.direction[1] > 0.99, "{:?}", top.off);
    assert!(!off(&ball, &ToModel::identity(), far, [0.0, 1.0, 0.0], FAR_CAP).unwrap().no_slope);
    // A tie given no slope to read runs every vertex along +Y and says so.
    let blind = vertices_within(&|q| side(&ball, q), None, &ToModel::identity(), &mesh, FAR_CAP, MAX_TIE_READINGS).unwrap();
    assert!(blind.vertices.iter().all(|v| v.off.no_slope));
}

#[test]
fn the_tie_stops_before_its_ceiling() {
    let ball = ball(CENTRE);
    let mesh = ball_mesh();
    let limit = 3 * MAX_VERTEX_READINGS + 1;
    match vertices_within(&|q| side(&ball, q), Some(&ball), &ToModel::identity(), &mesh, FAR_CAP, limit) {
        Err(NotTied::Ceiling { done, of, readings }) => {
            assert!(done >= 3 && of == 27 && readings <= limit, "{done} {of} {readings}");
        }
        other => panic!("{other:?}"),
    }
}
