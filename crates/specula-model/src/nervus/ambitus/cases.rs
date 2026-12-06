//! The calibration cases of the outline read from the field (docs/design/NERVUS.md, "The outline
//! read from the field"): caro bodies whose sections are known in closed form (a round bone, two
//! bones at an angle away from their join, a section of 7.12 with a front, a back, an offset and
//! squareness 3, two round bones side by side whose section is not convex), and the round bone
//! read through a field that errs by 0.99 of caro's slack, the worst the slack allows. Each case's
//! `tight` is the width the derivation expects (NERVUS.md, "How wide, on a round bone"): a bound
//! wider than that fails.

use super::{read_by, Outline, Parts};
use crate::caro::{Bone, Flesh, Form};
use crate::dmath;
use crate::nervus::sectio::{Skeleton, SkeletonBone};
use specula_core::numerus::{Case, Measured, U};

const PI: f64 = dmath::PI;

/// How many stations the calibration reads.
#[cfg(test)]
pub(super) const STATIONS: usize = 14;

/// `2⁻¹⁴`, caro's slack's share, caro's own constant.
const SLACK: f64 = crate::caro::SLACK as f64;

/// A station: its name, what was read, and for breadth, front, back and tape the truth, its
/// allowance and the widest bound allowed.
struct Station {
    name: String,
    read: Result<Outline, String>,
    truth: [(f64, f64); 4],
    tight: [f64; 4],
}

/// A bone of constant sections `[half breadth, half depth]` (and a form of 7.12) from `head` to
/// `tail`, as caro and the skeleton both take it.
fn bone(head: [f32; 3], tail: [f32; 3], side: Option<[f32; 3]>, half: [f32; 2], form: Option<Form>) -> Bone {
    let sections = vec![[0.0, half[0], half[1]], [1.0, half[0], half[1]]];
    let forms = form.map(|f| vec![f, f]).unwrap_or_default();
    Bone { head, tail, side, square: form.map_or(2.0, |f| f.square), sections, forms }
}

fn skeleton(bones: &[(&str, &Bone)]) -> Skeleton {
    let list = bones.iter().map(|(n, b)| SkeletonBone { name: (*n).to_owned(), parent: None, head: b.head, tail: b.tail, side: b.side, stations: Vec::new() }).collect();
    Skeleton::new(list).unwrap_or_else(|e| panic!("a calibration skeleton: {}", e.why()))
}

fn flesh(bones: &[Bone], smooth: f32) -> Flesh {
    Flesh::new(bones, &[], smooth, 0.05).unwrap_or_else(|e| panic!("a calibration body: {e}"))
}

/// The most slack within `reach` of `c` on `flesh`: `2⁻¹⁴ (|c|₁ + √3 reach + W)`, computed here
/// apart from the instrument.
fn slack_near(flesh: &Flesh, c: [f64; 3], reach: f64) -> f64 {
    SLACK * (c[0].abs() + c[1].abs() + c[2].abs() + 1.75 * reach + f64::from(flesh.scale()))
}

/// The width the derivation expects of one support interval on a round section of radius `r`
/// read with band `w` where the slack is at most `sigma` (NERVUS.md, "How wide, on a round
/// bone"): `ω = W/2 + ε + 2σ + 0.32 (W/2 + ε + σ)²/R`, `ε = W/16 + 2σ`, and 1e-7 m for `z` and `η`.
fn omega(w: f64, r: f64, sigma: f64) -> f64 {
    let eps = w / 16.0 + 2.0 * sigma;
    let reach = w / 2.0 + eps + sigma;
    w / 2.0 + eps + 2.0 * sigma + 0.32 * reach * reach / r + 1.0e-7
}

/// The tights of breadth, front, back and tape from one support interval's width `om`.
fn tights(om: f64) -> [f64; 4] {
    [om, om / 2.0, om / 2.0, PI * om]
}

fn station_point(b: &Bone, t: f64) -> [f64; 3] {
    [0, 1, 2].map(|k| f64::from(b.head[k]) + t * (f64::from(b.tail[k]) - f64::from(b.head[k])))
}

/// The truths of a circle of radius `r`: breadth `2r`, depths `r`, tape `2πr` (the last within
/// `2πr` computed in `f64`, a few `u`).
fn circle(r: f64) -> [(f64, f64); 4] {
    [(2.0 * r, 0.0), (r, 0.0), (r, 0.0), (2.0 * PI * r, 8.0 * U * r)]
}

fn run(field: Option<&dyn Fn([f32; 3]) -> f32>, flesh: &Flesh, s: &Skeleton, bone: usize, t: f64, band: f64, parts: Parts) -> Result<Outline, String> {
    let plain = |q: [f32; 3]| flesh.value(q);
    let f: &dyn Fn([f32; 3]) -> f32 = field.unwrap_or(&plain);
    read_by(f, flesh, s, bone, t, band, parts).map_err(|e| e.why().to_owned())
}

/// A round bone of radius 5 cm along Z, 0.4 m long: at its quarters with a band of 1 mm, and at
/// its middle with 3 mm; then read at its middle through a field that errs by 0.99 of the slack
/// away from zero (the free balls then read 0.99 σ too large, which only the slack's subtraction
/// keeps true) and toward it.
fn capsule(out: &mut Vec<Station>) {
    let r32 = 0.05f32;
    let b = bone([0.0; 3], [0.0, 0.0, 0.4], None, [r32, r32], None);
    let f = flesh(std::slice::from_ref(&b), 0.0);
    let s = skeleton(&[("capsule", &b)]);
    let r = f64::from(r32);
    for (t, band) in [(0.25, 1.0e-3), (0.5, 1.0e-3), (0.75, 1.0e-3), (0.5, 3.0e-3)] {
        let sigma = slack_near(&f, station_point(&b, t), r + band);
        out.push(Station { name: format!("capsule r 0.05 at {t}, band {band}"), read: run(None, &f, &s, 0, t, band, Parts::Own), truth: circle(r), tight: tights(omega(band, r, sigma)) });
    }
    let w = f64::from(f.scale());
    let slack = |q: [f32; 3]| SLACK * (f64::from(q[0]).abs() + f64::from(q[1]).abs() + f64::from(q[2]).abs() + w);
    let away = |q: [f32; 3]| {
        let v = f64::from(f.value(q));
        (v + 0.99 * slack(q) * if v < 0.0 { -1.0 } else { 1.0 }) as f32
    };
    let toward = |q: [f32; 3]| {
        let v = f64::from(f.value(q));
        (v - 0.99 * slack(q) * if v < 0.0 { -1.0 } else { 1.0 }) as f32
    };
    let band = 1.0e-3;
    let sigma = slack_near(&f, station_point(&b, 0.5), r + band);
    for (name, field) in [("away from zero", &away as &dyn Fn([f32; 3]) -> f32), ("toward zero", &toward)] {
        out.push(Station { name: format!("capsule r 0.05 at 0.5, band {band}, read at the worst slack {name}"), read: run(Some(field), &f, &s, 0, 0.5, band, Parts::Own), truth: circle(r), tight: tights(omega(band, r, sigma)) });
    }
}

/// A round bone of radius 4 cm, 0.4 m long, turned off every axis and 1 m from the origin, with
/// its own side: its middle with a band of 1 mm.
fn skew_bone() -> Bone {
    let r32 = 0.04f32;
    let head = [0.2f32, 0.9, -0.3];
    let d = [0.3f64, 1.0, 0.2];
    let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    let tail = [0, 1, 2].map(|k| (f64::from(head[k]) + 0.4 * d[k] / l) as f32);
    bone(head, tail, Some([1.0, 0.0, 0.4]), [r32, r32], None)
}

/// The skewed round bone's body (the instrument's tests).
#[cfg(test)]
pub(super) fn skew_body() -> (Flesh, Skeleton) {
    let b = skew_bone();
    let s = skeleton(&[("skew", &b)]);
    (flesh(std::slice::from_ref(&b), 0.0), s)
}

fn skew(out: &mut Vec<Station>) {
    let b = skew_bone();
    let r32 = b.sections[0][1];
    let f = flesh(std::slice::from_ref(&b), 0.0);
    let s = skeleton(&[("skew", &b)]);
    let (r, band) = (f64::from(r32), 1.0e-3);
    let sigma = slack_near(&f, station_point(&b, 0.5), r + band);
    out.push(Station { name: "a skewed capsule r 0.04 at 0.5, band 0.001".into(), read: run(None, &f, &s, 0, 0.5, band, Parts::Own), truth: circle(r), tight: tights(omega(band, r, sigma)) });
}

/// Two round bones of radius 5 cm bent 60 degrees at their joint (they meet at 120), joined with
/// a width of 2 cm: the upper at 0.25 and the lower at 0.5 and 0.75, where the plane cuts only
/// the bone read and the other's field is far above the join's width.
pub(super) fn bent_body() -> (Flesh, Skeleton) {
    let r32 = 0.05f32;
    let (sn, cs) = dmath::sin_cos_f64(PI / 3.0);
    let upper = bone([0.0; 3], [0.0, 0.0, 0.4], None, [r32, r32], None);
    let lower = bone([0.0, 0.0, 0.4], [(0.4 * sn) as f32, 0.0, (0.4 + 0.4 * cs) as f32], None, [r32, r32], None);
    let s = skeleton(&[("upper", &upper), ("lower", &lower)]);
    (flesh(&[upper, lower], 0.02), s)
}

fn bent(out: &mut Vec<Station>) {
    let (f, s) = bent_body();
    let r = f64::from(0.05f32);
    let band = 1.0e-3;
    for (bone, t) in [(0usize, 0.25), (1, 0.5), (1, 0.75)] {
        let sb = &s.bones()[bone];
        let c = [0, 1, 2].map(|k| f64::from(sb.head[k]) + t * (f64::from(sb.tail[k]) - f64::from(sb.head[k])));
        let sigma = slack_near(&f, c, r + band);
        out.push(Station { name: format!("bent limbs: {} at {t}", sb.name), read: run(None, &f, &s, bone, t, band, Parts::Own), truth: circle(r), tight: tights(omega(band, r, sigma)) });
    }
}

/// A point of 7.12's section at angle `θ` about its middle.
fn section_point(theta: f64, a: f64, front: f64, back: f64, p: f64, o: [f64; 2]) -> [f64; 2] {
    let (sn, cs) = dmath::sin_cos_f64(theta);
    let pw = |c: f64| if c == 0.0 { 0.0 } else { dmath::exp_f64(dmath::ln_f64(c.abs()) * 2.0 / p) * c.signum() };
    let v = pw(sn);
    [o[0] + a * pw(cs), o[1] + v * if v >= 0.0 { front } else { back }]
}

/// The curve's gradient there (up to a positive factor).
fn section_normal(q: [f64; 2], a: f64, front: f64, back: f64, p: f64, o: [f64; 2]) -> [f64; 2] {
    let (u, v) = (q[0] - o[0], q[1] - o[1]);
    let b = if v >= 0.0 { front } else { back };
    let pw = |x: f64, s: f64| if x == 0.0 { 0.0 } else { dmath::exp_f64(dmath::ln_f64(x.abs()) * (p - 1.0)) * x.signum() / dmath::exp_f64(dmath::ln_f64(s) * p) };
    [pw(u, a), pw(v, b)]
}

/// The perimeter of the convex curve through `pts` (in order round it), bracketed by the
/// inscribed polygon (under) and the circumscribed one of the tangents at the same points (over).
fn bracket(pts: &[[f64; 2]], normals: &[[f64; 2]]) -> (f64, f64) {
    let n = pts.len();
    let (mut p_in, mut p_out) = (0.0, 0.0);
    let mut q: Vec<[f64; 2]> = Vec::with_capacity(n);
    for i in 0..n {
        let (a, b) = (pts[i], pts[(i + 1) % n]);
        p_in += ((b[0] - a[0]) * (b[0] - a[0]) + (b[1] - a[1]) * (b[1] - a[1])).sqrt();
        let (ga, gb) = (normals[i], normals[(i + 1) % n]);
        let (ca, cb) = (ga[0] * a[0] + ga[1] * a[1], gb[0] * b[0] + gb[1] * b[1]);
        let det = ga[0] * gb[1] - ga[1] * gb[0];
        q.push([(ca * gb[1] - cb * ga[1]) / det, (ga[0] * cb - gb[0] * ca) / det]);
    }
    for i in 0..n {
        let (a, b) = (q[i], q[(i + 1) % n]);
        p_out += ((b[0] - a[0]) * (b[0] - a[0]) + (b[1] - a[1]) * (b[1] - a[1])).sqrt();
    }
    (p_in * (1.0 - 1.0e-12), p_out * (1.0 + 1.0e-12))
}

/// A bone along a skewed direction whose every section has 7.12's words: half breadth 6 cm, 5 cm
/// deep in front and 3.5 behind, its middle 1 cm toward the side and 8 mm behind, squareness 3.
/// Its section is that convex curve: breadth `2A`, front `o_v + B⁺`, back `B⁻ − o_v`, the tape
/// its perimeter bracketed by polygons of 4,096 points. Its field is not the distance: it reads at
/// least `m / R_far` of it (the gauge's least slope, `m` the least half size and `R_far` the
/// curve's farthest point from its middle), and the rays meet the curve aslant (the least cosine
/// `κ`, sampled): the width expected is the round bone's with the band over `κ m / R_far`, the
/// engine's estimate.
fn shaped(out: &mut Vec<Station>) {
    let (a32, f32_, b32, o32) = (0.06f32, 0.05f32, 0.035f32, [0.01f32, -0.008]);
    let form = Form { back: b32, offset: o32, square: 3.0 };
    let head = [0.1f32, -0.2, 0.3];
    let d = [0.3f64, 1.0, 0.2];
    let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    let tail = [0, 1, 2].map(|k| (f64::from(head[k]) + 0.4 * d[k] / l) as f32);
    let b = bone(head, tail, Some([1.0, 0.0, 0.4]), [a32, f32_], Some(form));
    let fl = flesh(std::slice::from_ref(&b), 0.0);
    let s = skeleton(&[("shaped", &b)]);
    let (a, front, back, p, o) = (f64::from(a32), f64::from(f32_), f64::from(b32), 3.0, o32.map(f64::from));
    let fine: Vec<[f64; 2]> = (0..4096).map(|i| section_point(2.0 * PI * i as f64 / 4096.0, a, front, back, p, o)).collect();
    let normals: Vec<[f64; 2]> = fine.iter().map(|q| section_normal(*q, a, front, back, p, o)).collect();
    let (p_lo, p_hi) = bracket(&fine, &normals);
    let r_far = fine.iter().map(|q| ((q[0] - o[0]) * (q[0] - o[0]) + (q[1] - o[1]) * (q[1] - o[1])).sqrt()).fold(0.0f64, f64::max);
    let kappa = fine
        .iter()
        .zip(&normals)
        .map(|(q, g)| (q[0] * g[0] + q[1] * g[1]) / ((q[0] * q[0] + q[1] * q[1]).sqrt() * (g[0] * g[0] + g[1] * g[1]).sqrt()))
        .fold(1.0f64, f64::min);
    let m = a.min(front).min(back);
    let slope = kappa * m / r_far;
    let truth = [(2.0 * a, 0.0), (o[1] + front, 2.0 * U), (back - o[1], 2.0 * U), ((p_lo + p_hi) / 2.0, (p_hi - p_lo) / 2.0)];
    let band = 1.0e-3;
    for t in [0.25, 0.5, 0.75] {
        let sigma = slack_near(&fl, station_point(&b, t), r_far + 0.02 + band);
        let om = omega(band / slope, m / 2.0, sigma);
        out.push(Station { name: format!("a section with a front, a back, an offset and squareness 3 at {t}, band {band}"), read: run(None, &fl, &s, 0, t, band, Parts::Own), truth, tight: tights(om) });
    }
}

/// Two round bones of radius 5 cm side by side, 6.25 cm apart, joined plainly (a width of 0):
/// a section of two overlapping circles, not convex, read whole at the first bone's middle.
/// Breadth `2r + D`, depths `r`, tape `2πr + 2D` (the hull's: the two circles and the two lines
/// that bridge the neck).
fn peanut(out: &mut Vec<Station>) {
    let r32 = 0.05f32;
    let gap = 0.0625f32;
    let one = bone([0.0; 3], [0.0, 0.0, 0.4], None, [r32, r32], None);
    let two = bone([gap, 0.0, 0.0], [gap, 0.0, 0.4], None, [r32, r32], None);
    let s = skeleton(&[("one", &one), ("two", &two)]);
    let f = flesh(&[one.clone(), two], 0.0);
    let (r, dd, band) = (f64::from(r32), f64::from(gap), 1.0e-3);
    let truth = [(2.0 * r + dd, 0.0), (r, 0.0), (r, 0.0), (2.0 * PI * r + 2.0 * dd, 8.0 * U * r)];
    let sigma = slack_near(&f, station_point(&one, 0.5), r + dd + band);
    out.push(Station { name: "two round bones side by side, not convex, read whole at 0.5".into(), read: run(None, &f, &s, 0, 0.5, band, Parts::Whole), truth, tight: tights(omega(band, r, sigma)) });
}

/// A round bone 10 m from the origin, where the slack is about 1.9 mm: what a band under the
/// floor is refused on (the instrument's tests).
#[cfg(test)]
pub(super) fn far_capsule() -> (Flesh, Skeleton) {
    let r32 = 0.05f32;
    let b = bone([10.0, 0.0, 0.0], [10.0, 0.0, 0.4], None, [r32, r32], None);
    let s = skeleton(&[("far", &b)]);
    (flesh(std::slice::from_ref(&b), 0.0), s)
}

/// The round bone 10 m out with its round section 2 cm off its point: the crossing moves along
/// the rays as they turn (up to 24 degrees aslant), so a kept pair off its crossing shows.
#[cfg(test)]
pub(super) fn far_offset() -> (Flesh, Skeleton) {
    let r32 = 0.05f32;
    let form = Form { back: r32, offset: [0.02, 0.0], square: 2.0 };
    let b = bone([10.0, 0.0, 0.0], [10.0, 0.0, 0.4], None, [r32, r32], Some(form));
    let s = skeleton(&[("far", &b)]);
    (flesh(std::slice::from_ref(&b), 0.0), s)
}

/// Review 1's hook: round bones along Z, the read one of radius 2 cm at the origin, a bridge of
/// 1.2 cm at 3 cm, and seventeen of 1.2 cm on a 300 degree arc of radius 5 cm. Its section is one
/// piece, not star-shaped about the bone's point (rays past the bridge cross the surface three
/// times), and the instrument is to refuse it.
#[cfg(test)]
pub(super) fn hook_body() -> (Flesh, Skeleton) {
    let mut discs = vec![([0.0f32, 0.0], 0.02f32), ([0.03, 0.0], 0.012)];
    for i in 0..17 {
        let (sn, cs) = dmath::sin_cos_f64(300.0 * PI / 180.0 * f64::from(i) / 16.0);
        discs.push(([(0.05 * cs) as f32, (0.05 * sn) as f32], 0.012));
    }
    let bones: Vec<Bone> = discs.iter().map(|(p, r)| bone([p[0], p[1], 0.0], [p[0], p[1], 0.4], None, [*r, *r], None)).collect();
    let names: Vec<String> = (0..bones.len()).map(|i| format!("b{i}")).collect();
    let list: Vec<(&str, &Bone)> = names.iter().map(String::as_str).zip(&bones).collect();
    let s = skeleton(&list);
    (flesh(&bones, 0.0), s)
}

fn stations() -> Vec<Station> {
    let mut out = Vec::new();
    capsule(&mut out);
    skew(&mut out);
    bent(&mut out);
    shaped(&mut out);
    peanut(&mut out);
    out
}

/// The cases of one reading (`k`: 0 breadth, 1 front, 2 back, 3 tape) at every station.
fn field_cases(pick: fn(&Outline) -> &Measured, k: usize, what: &str) -> Vec<Case> {
    stations()
        .into_iter()
        .map(|st| {
            let reading = match &st.read {
                Ok(o) => pick(o).clone(),
                Err(why) => specula_core::numerus::not_measured(why.clone()),
            };
            Case {
                name: format!("{} ({what})", st.name),
                reading,
                truth: st.truth[k].0,
                truth_low: 0.0,
                allowance: st.truth[k].1,
                tight: st.tight[k],
                why: "the section in closed form; the width the derivation expects as the tight".into(),
            }
        })
        .collect()
}

pub(super) fn breadth() -> Vec<Case> {
    field_cases(|o| &o.breadth, 0, "breadth")
}

pub(super) fn depth() -> Vec<Case> {
    let mut v = field_cases(|o| &o.front, 1, "in front");
    v.extend(field_cases(|o| &o.back, 2, "behind"));
    v
}

pub(super) fn tape() -> Vec<Case> {
    field_cases(|o| &o.tape, 3, "tape")
}

/// One line a station: the readings against the truths, the rays and readings taken.
#[cfg(test)]
pub(super) fn report() -> String {
    let show = |m: &Measured, truth: f64, tight: f64| match m {
        Ok(r) => {
            let e = r.error().unwrap_or(f64::NAN);
            format!("{:.6} +- {e:.2e} (truth {truth:.6}; error {:.3} of the bound; the bound {:.3} of the expected width)", r.value(), (r.value() - truth).abs() / e, e / tight)
        }
        Err(e) => format!("not measured: {}", e.why()),
    };
    stations()
        .iter()
        .map(|st| match &st.read {
            Ok(o) => format!(
                "{}: breadth {}; front {}; back {}; tape {}; {} rays, {} readings, {} of parts; slack {:.2e}, least disc {:.2e}",
                st.name,
                show(&o.breadth, st.truth[0].0, st.tight[0]),
                show(&o.front, st.truth[1].0, st.tight[1]),
                show(&o.back, st.truth[2].0, st.tight[2]),
                show(&o.tape, st.truth[3].0, st.tight[3]),
                o.rays,
                o.evaluations,
                o.part_evaluations,
                o.most_slack,
                o.least_disc
            ),
            Err(why) => format!("{}: not measured: {why}", st.name),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The stations where any reading is not measured.
#[cfg(test)]
pub(super) fn unread() -> Vec<String> {
    stations()
        .into_iter()
        .filter_map(|st| match &st.read {
            Err(why) => Some(format!("{}: {why}", st.name)),
            Ok(o) => [&o.breadth, &o.front, &o.back, &o.tape].iter().find_map(|m| m.as_ref().err()).map(|e| format!("{}: {}", st.name, e.why())),
        })
        .collect()
}

/// Two round bones (r 5 cm) side by side 0.3 m apart, joined with a width of 1 mm and kept to
/// 0.5 mm: at a band of 2 mm the other bone is not read at the first's crossings (it is past caro's
/// reach), and its reach does not clear the own bound's margin, so every crossing is uncertain
/// with no other part read (review 2 of the rule, its fix 5).
#[cfg(test)]
pub(super) fn apart_body() -> (Flesh, Skeleton) {
    let r32 = 0.05f32;
    let a = bone([0.0; 3], [0.0, 0.0, 0.4], None, [r32, r32], None);
    let b = bone([0.3, 0.0, 0.0], [0.3, 0.0, 0.4], None, [r32, r32], None);
    let s = skeleton(&[("a", &a), ("b", &b)]);
    (Flesh::new(&[a, b], &[], 0.001, 0.0005).unwrap_or_else(|e| panic!("a calibration body: {e}")), s)
}
