//! The calibration cases of the skeleton's and the outline's instruments (docs/design/NERVUS.md,
//! "The skeleton and the outline as numbers"): shapes whose answers are known in closed form, or
//! bracketed between an inscribed and a circumscribed polygon of the exact curve, each mesh's
//! `δ_P` derived from how it was made.

use super::{half_step, section, skeleton, Section, Skeleton, SkeletonBone, Welded, PI_UP};
use crate::dmath;
use crate::mesh::MeshData;
use specula_core::numerus::{not_measured, up, Case, Dd, Measured, U};
use specula_core::Json;

const PI: f64 = dmath::PI;

/// A small fixed generator (Knuth's MMIX LCG with an xor of its high bits).
struct Lcg(u64);

impl Lcg {
    fn unit(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        ((self.0 ^ (self.0 >> 29)) >> 11) as f64 * U
    }
}

// ── the skeleton ────────────────────────────────────────────────────────────────────────

/// A skeleton asked for in `f64` and the one built on it: (name, head, tail) as asked.
struct Asked {
    built: Skeleton,
    asked: Vec<([f64; 3], [f64; 3])>,
    name: &'static str,
}

/// The median man's skeleton as his recipe asks for it (its numbers read from the recipe's JSON,
/// a twin's mirrored), a random one of 40 bones within 2 m, and one 1 km from the origin.
fn skeletons() -> Vec<Asked> {
    let mut out = Vec::new();
    let body = specula_corpus::Body::typical(specula_corpus::Sex::Male);
    let json = crate::homo::Homo::new(&body, &crate::homo::SHAPING).recipe(crate::homo::resolution_for(&body));
    if let Ok(built) = Skeleton::of_body(&json) {
        let mut asked = Vec::new();
        let num = |b: &Json, f: &str| -> [f64; 3] {
            let a = b.get(f).and_then(Json::as_array).map(|a| a.iter().map(|x| x.as_f64().unwrap_or(0.0)).collect::<Vec<_>>()).unwrap_or_default();
            if a.len() == 3 { [a[0], a[1], a[2]] } else { [0.0; 3] }
        };
        for b in json.get("bones").and_then(Json::as_array).unwrap_or(&[]) {
            let head = num(b, "head");
            let tail = if b.get("tail").is_some() { num(b, "tail") } else { head };
            asked.push((head, tail));
            if b.get("mirror").and_then(Json::as_bool) == Some(true) {
                asked.push(([-head[0], head[1], head[2]], [-tail[0], tail[1], tail[2]]));
            }
        }
        out.push(Asked { built, asked, name: "the median man" });
    }
    for (name, at, spread, seed) in [("a random skeleton", 0.0, 2.0, 0x736b_656c_u64), ("a skeleton 1 km out", 1000.0, 3.0, 0x0066_6172_u64)] {
        let mut r = Lcg(seed);
        let mut bones = Vec::new();
        let mut asked = Vec::new();
        for i in 0..40usize {
            let mut p = || [0, 1, 2].map(|_| at + spread * (2.0 * r.unit() - 1.0));
            let (head, tail) = (p(), p());
            asked.push((head, tail));
            bones.push(SkeletonBone { name: format!("b{i}"), parent: i.checked_sub(1), head: head.map(|x| x as f32), tail: tail.map(|x| x as f32), side: None, stations: Vec::new() });
        }
        if let Ok(built) = Skeleton::new(bones) {
            out.push(Asked { built, asked, name });
        }
    }
    out
}

/// What the rounding of a bone's two ends to `f32` moves it by at most (the bound's own first
/// term, computed here apart from the instrument).
fn moved(b: &SkeletonBone) -> f64 {
    let n = |v: [f32; 3]| {
        let h = v.map(half_step);
        (h[0] * h[0] + h[1] * h[1] + h[2] * h[2]).sqrt()
    };
    n(b.head) + n(b.tail)
}

/// [`super::POINT`]'s cases: every coordinate of the three skeletons against the number asked.
pub(super) fn point() -> Vec<Case> {
    let mut out = Vec::new();
    for s in skeletons() {
        for ((b, r), (head, tail)) in s.built.bones().iter().zip(skeleton(&s.built)).zip(&s.asked) {
            for (k, axis) in ["x", "y", "z"].iter().enumerate() {
                for (end, m, truth, y) in [("head", &r.head[k], head[k], b.head[k]), ("tail", &r.tail[k], tail[k], b.tail[k])] {
                    out.push(Case {
                        name: format!("{}: {}.{end}.{axis}", s.name, b.name),
                        reading: m.clone(),
                        truth,
                        truth_low: 0.0,
                        allowance: 0.0,
                        tight: half_step(y) * 1.01,
                        why: "the number asked for".into(),
                    });
                }
            }
        }
    }
    out
}

/// The asked bone's vector and length in double-double.
fn asked_vector(head: [f64; 3], tail: [f64; 3]) -> ([Dd; 3], Dd) {
    let d = [0, 1, 2].map(|k| Dd::new(tail[k]) - Dd::new(head[k]));
    let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    (d, l)
}

/// [`super::LENGTH`]'s cases: every bone's length against the asked one's, in double-double.
pub(super) fn length() -> Vec<Case> {
    let mut out = Vec::new();
    for s in skeletons() {
        for ((b, r), (head, tail)) in s.built.bones().iter().zip(skeleton(&s.built)).zip(&s.asked) {
            let (_, l) = asked_vector(*head, *tail);
            out.push(Case {
                name: format!("{}: {}", s.name, b.name),
                reading: r.length.clone(),
                truth: l.hi,
                truth_low: l.lo,
                allowance: l.hi.abs() * 1e-27,
                tight: (moved(b) + 4.0 * U * l.hi) * 1.01 + 1e-300,
                why: "the asked ends' distance in double-double".into(),
            });
        }
    }
    out
}

/// [`super::DIRECTION`]'s cases: every bone's direction against the asked one's.
pub(super) fn direction() -> Vec<Case> {
    let mut out = Vec::new();
    for s in skeletons() {
        for ((b, r), (head, tail)) in s.built.bones().iter().zip(skeleton(&s.built)).zip(&s.asked) {
            let (d, l) = asked_vector(*head, *tail);
            // A bone shorter than caro's least length has no direction (as the instrument says).
            let built = [0, 1, 2].map(|k| f64::from(b.tail[k]) - f64::from(b.head[k]));
            if (built[0] * built[0] + built[1] * built[1] + built[2] * built[2]).sqrt() < f64::from(crate::caro::LEAST_LENGTH) {
                continue;
            }
            for (k, axis) in ["x", "y", "z"].iter().enumerate() {
                let c = d[k] / l;
                let lb = l.hi * (1.0 - 1e-6) - moved(b);
                out.push(Case {
                    name: format!("{}: {}.direction.{axis}", s.name, b.name),
                    reading: r.direction[k].clone(),
                    truth: c.hi,
                    truth_low: c.lo,
                    allowance: 1e-27,
                    tight: (2.0 * moved(b) / lb + 6.0 * U) * 1.01,
                    why: "the asked vector over its length, in double-double".into(),
                });
            }
        }
    }
    out
}

// ── the outline: meshes ─────────────────────────────────────────────────────────────────

/// A frame in `f64`: a bone's direction, toward its side (made square to it), and across.
fn frame_of(dir: [f64; 3], side: [f64; 3]) -> [[f64; 3]; 3] {
    let n = |v: [f64; 3]| (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    let e = dir.map(|x| x / n(dir));
    let d = side[0] * e[0] + side[1] * e[1] + side[2] * e[2];
    let s0 = [0, 1, 2].map(|k| side[k] - d * e[k]);
    let s = s0.map(|x| x / n(s0));
    [e, s, [e[1] * s[2] - e[2] * s[1], e[2] * s[0] - e[0] * s[2], e[0] * s[1] - e[1] * s[0]]]
}

/// A closed mesh of rings round an axis: `profile` is `(height, radius)` from the bottom pole to
/// the top one (a pole's radius is ignored: one point), `n` points a ring at angles `phase +
/// 2πi/n` from the side toward the front, wound outward; and how far rounding its points to
/// `f32` moved one at most. `ring(θ)` gives a ring's point for a unit radius in the plane
/// (`[toward the side, across]`), so a ring may be any star-shaped curve.
fn revolve(origin: [f64; 3], f: [[f64; 3]; 3], profile: &[(f64, f64)], n: usize, ring: &dyn Fn(usize) -> [f64; 2]) -> (MeshData, f64) {
    let [e, s, w] = f;
    let mut m = MeshData::default();
    let mut most = 0.0f64;
    let mut put = |m: &mut MeshData, p: [f64; 3]| {
        let q = p.map(|x| x as f32);
        let d = [0, 1, 2].map(|k| f64::from(q[k]) - p[k]);
        most = most.max((d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt());
        m.positions.push(q);
        (m.positions.len() - 1) as u32
    };
    let last = profile.len() - 1;
    let mut rings: Vec<Vec<u32>> = Vec::new();
    for (j, &(y, rho)) in profile.iter().enumerate() {
        let at = |uv: [f64; 2], y: f64| [0, 1, 2].map(|k| origin[k] + e[k] * y + s[k] * uv[0] + w[k] * uv[1]);
        if j == 0 || j == last {
            rings.push(vec![put(&mut m, at([0.0, 0.0], y))]);
        } else {
            let r: Vec<u32> = (0..n).map(|i| {
                let uv = ring(i);
                put(&mut m, at([uv[0] * rho, uv[1] * rho], y))
            }).collect();
            rings.push(r);
        }
    }
    for j in 0..last {
        let (lo, hi) = (&rings[j], &rings[j + 1]);
        for i in 0..n {
            let i1 = (i + 1) % n;
            match (lo.len(), hi.len()) {
                (1, _) => m.indices.extend([lo[0], hi[i1], hi[i]]),
                (_, 1) => m.indices.extend([lo[i], lo[i1], hi[0]]),
                _ => m.indices.extend([lo[i], lo[i1], hi[i1], lo[i], hi[i1], hi[i]]),
            }
        }
    }
    (m, up(most, 1))
}

/// A capsule's profile: a bottom cap of `k` steps round its head, its tail's ring at `length`,
/// a top cap of `k` steps (heights from the head).
fn capsule_profile(r: f64, length: f64, k: usize) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    for j in 0..=k {
        let (sn, cs) = dmath::sin_cos_f64(-PI / 2.0 + PI / 2.0 * j as f64 / k as f64);
        out.push((r * sn, r * cs));
    }
    for j in 0..=k {
        let (sn, cs) = dmath::sin_cos_f64(PI / 2.0 * j as f64 / k as f64);
        out.push((length + r * sn, r * cs));
    }
    out
}

/// How far in from a sphere of radius `r` the faces of an inscribed lat-long mesh come: the least
/// distance from the centre to any face's plane, `√(r² − ρ²)` with `ρ` the face's circumradius.
fn inscribed_depth(m: &MeshData, r: f64, cap: &dyn Fn([f64; 3]) -> bool) -> f64 {
    let mut least = r;
    for t in m.indices.as_chunks::<3>().0 {
        let p = t.map(|i| m.positions[i as usize].map(f64::from));
        if !p.iter().all(|q| cap(*q)) {
            continue;
        }
        let d = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
        let n = |v: [f64; 3]| (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        let (a, b) = (d(p[0], p[2]), d(p[1], p[2]));
        let x = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
        let rho = n(a) * n(b) * n(d(p[0], p[1])) / (2.0 * n(x));
        least = least.min((r * r - rho * rho).max(0.0).sqrt());
    }
    least * (1.0 - 1e-9)
}

/// One station of a calibration: the section read, what is true there, and `δ_P`.
struct Station {
    name: String,
    read: Result<Section, String>,
    /// Breadth, depth in front, depth behind and tape: each a truth and its own error.
    truth: [(f64, f64); 4],
    delta: f64,
}

fn read(mesh: &Welded, s: &Skeleton, bone: usize, t: f64, delta: f64) -> Result<Section, String> {
    section(mesh, s, bone, t, delta).map_err(|e| e.why().to_string())
}

/// A circle of radius `r` as the truth: breadth, depths, tape (each rounded once or twice).
fn circle(r: f64) -> [(f64, f64); 4] {
    [(2.0 * r, 0.0), (r, 0.0), (r, 0.0), (2.0 * PI * r, 4.0 * U * 2.0 * PI * r)]
}

/// The capsule: radius 0.1 over a bone 0.6 long, skewed, 256 points a ring, 32 steps a cap,
/// turned a third of a step from its side; read at its head, quarters and tail (circles of the
/// radius), and in its top cap half a radius past the tail (a circle of `√(r² − z²)`).
fn capsule(out: &mut Vec<Station>) {
    let (r, len, n, k) = (0.1, 0.6, 256usize, 32usize);
    let asked_head = [0.3, -0.2, 0.5];
    let asked_dir = frame_of([0.2, 1.0, -0.3], [1.0, 0.0, 0.0])[0];
    let asked_tail = [0, 1, 2].map(|c| asked_head[c] + len * asked_dir[c]);
    // The mesh is made on the bone as built (its ends rounded to f32), so δ_P holds no rounding
    // of the bone.
    let (bone_head, bone_tail, head, dir, built_len) = built(asked_head, asked_tail);
    let f = frame_of(dir, [1.0, 0.0, 0.0]);
    let phase = 0.37 * 2.0 * PI / n as f64;
    let ring = |i: usize| {
        let (sn, cs) = dmath::sin_cos_f64(phase + 2.0 * PI * i as f64 / n as f64);
        [cs, sn]
    };
    let (mesh, m) = revolve(head, f, &capsule_profile(r, built_len, k), n, &ring);
    let tail = [0, 1, 2].map(|c| head[c] + built_len * f[0][c]);
    let bone = SkeletonBone { name: "capsule".into(), parent: None, head: bone_head, tail: bone_tail, side: Some([1.0, 0.0, 0.0]), stations: Vec::new() };
    let (Ok(s), Ok(welded)) = (Skeleton::new(vec![bone]), Welded::new(&mesh)) else { return };
    let band = r * (1.0 - dmath::sin_cos_f64(PI / n as f64).1) + 4.0 * m;
    for t in [0.0, 0.25, 0.5, 0.75, 1.0] {
        out.push(Station { name: format!("capsule r 0.1, station {t}"), read: read(&welded, &s, 0, t, band), truth: circle(r), delta: band });
    }
    // In the top cap at z = r/2: the faces of the cap are inscribed in the sphere of the tail.
    let z = 0.5 * r;
    let t = 1.0 + z / built_len;
    let in_cap = |q: [f64; 3]| ((q[0] - tail[0]) * f[0][0] + (q[1] - tail[1]) * f[0][1] + (q[2] - tail[2]) * f[0][2]) >= -1e-6;
    let r_in = inscribed_depth(&mesh, r, &in_cap);
    let rho = (r * r - z * z).sqrt();
    let delta = rho - (r_in * r_in - z * z).sqrt() + 4.0 * m + 1e-9;
    out.push(Station { name: "capsule r 0.1, in its cap at z = r/2".into(), read: read(&welded, &s, 0, t, delta), truth: circle(rho), delta });
}

/// A bone asked for in `f64` as the body is built on it: its ends in `f32`, and in `f64` its
/// head, unit direction and length (what a calibration mesh is made on).
fn built(head: [f64; 3], tail: [f64; 3]) -> ([f32; 3], [f32; 3], [f64; 3], [f64; 3], f64) {
    let (h, t) = (head.map(|x| x as f32), tail.map(|x| x as f32));
    let (h64, t64) = (h.map(f64::from), t.map(f64::from));
    let d = [0, 1, 2].map(|k| t64[k] - h64[k]);
    let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    (h, t, h64, d.map(|x| x / l), l)
}

/// Two capsules of radius 0.1, each a metre long, whose bones meet at 120 degrees (a bend of 60):
/// read at the quarters of each, where each plane also cuts the other limb (two loops; the one
/// that holds the bone is the circle).
fn bent(out: &mut Vec<Station>) {
    let (r, n, k) = (0.1, 256usize, 32usize);
    let j = [0.0, 1.0, 0.0];
    let dir2 = [0.75f64.sqrt(), -0.5, 0.0];
    // Each mesh on its bone as built (the ends rounded to f32).
    let (ha, hj, a, d1, l1) = built([0.0, 0.0, 0.0], j);
    let (_, hb, j2, d2, l2) = built(j, [0, 1, 2].map(|c| j[c] + dir2[c]));
    let ring = |i: usize| {
        let (sn, cs) = dmath::sin_cos_f64(0.21 + 2.0 * PI * i as f64 / n as f64);
        [cs, sn]
    };
    let (m1, mv1) = revolve(a, frame_of(d1, [1.0, 0.0, 0.0]), &capsule_profile(r, l1, k), n, &ring);
    let (m2, mv2) = revolve(j2, frame_of(d2, [0.0, 0.0, 1.0]), &capsule_profile(r, l2, k), n, &ring);
    let mut mesh = m1;
    let base = mesh.positions.len() as u32;
    mesh.positions.extend(m2.positions);
    mesh.indices.extend(m2.indices.iter().map(|i| i + base));
    let bones = vec![
        SkeletonBone { name: "upper".into(), parent: None, head: ha, tail: hj, side: None, stations: Vec::new() },
        SkeletonBone { name: "lower".into(), parent: Some(0), head: hj, tail: hb, side: Some([0.0, 0.0, 1.0]), stations: Vec::new() },
    ];
    let (Ok(s), Ok(welded)) = (Skeleton::new(bones), Welded::new(&mesh)) else { return };
    let delta = r * (1.0 - dmath::sin_cos_f64(PI / n as f64).1) + 4.0 * mv1.max(mv2);
    for (bone, name) in [(0usize, "upper"), (1, "lower")] {
        for t in [0.25, 0.5, 0.75] {
            out.push(Station { name: format!("bent limbs: {name} at {t}"), read: read(&welded, &s, bone, t, delta), truth: circle(r), delta });
        }
    }
}

/// A point of the section of 7.12 at angle `θ`: `|U/A|^p + |V/B|^p = 1` with `B` the front's
/// depth where `V ≥ 0` and the back's below, about the offset middle.
fn section_point(theta: f64, a: f64, front: f64, back: f64, p: f64, o: [f64; 2]) -> [f64; 2] {
    let (sn, cs) = dmath::sin_cos_f64(theta);
    let pw = |c: f64| if c == 0.0 { 0.0 } else { dmath::exp_f64(dmath::ln_f64(c.abs()) * 2.0 / p) * c.signum() };
    let v = pw(sn);
    [o[0] + a * pw(cs), o[1] + v * if v >= 0.0 { front } else { back }]
}

/// The curve's gradient there (up to a positive factor), for its tangent.
fn section_normal(q: [f64; 2], a: f64, front: f64, back: f64, p: f64, o: [f64; 2]) -> [f64; 2] {
    let (u, v) = (q[0] - o[0], q[1] - o[1]);
    let b = if v >= 0.0 { front } else { back };
    let pw = |x: f64, s: f64| if x == 0.0 { 0.0 } else { dmath::exp_f64(dmath::ln_f64(x.abs()) * (p - 1.0)) * x.signum() / dmath::exp_f64(dmath::ln_f64(s) * p) };
    [pw(u, a), pw(v, b)]
}

/// The perimeter of the convex curve through `pts` (in order round it), bracketed: the inscribed
/// polygon's (under) and the circumscribed one's of the tangents at the same points (over).
fn bracket(pts: &[[f64; 2]], normals: &[[f64; 2]]) -> (f64, f64) {
    let n = pts.len();
    let (mut p_in, mut p_out) = (0.0, 0.0);
    let mut q: Vec<[f64; 2]> = Vec::with_capacity(n);
    for i in 0..n {
        let (a, b) = (pts[i], pts[(i + 1) % n]);
        p_in += ((b[0] - a[0]) * (b[0] - a[0]) + (b[1] - a[1]) * (b[1] - a[1])).sqrt();
        // Where the tangents at a and b meet: g_a · x = g_a · a and g_b · x = g_b · b.
        let (ga, gb) = (normals[i], normals[(i + 1) % n]);
        let (ca, cb) = (ga[0] * a[0] + ga[1] * a[1], gb[0] * b[0] + gb[1] * b[1]);
        let det = ga[0] * gb[1] - ga[1] * gb[0];
        q.push([(ca * gb[1] - cb * ga[1]) / det, (ga[0] * cb - gb[0] * ca) / det]);
    }
    for i in 0..n {
        let (a, b) = (q[i], q[(i + 1) % n]);
        p_out += ((b[0] - a[0]) * (b[0] - a[0]) + (b[1] - a[1]) * (b[1] - a[1])).sqrt();
    }
    let slack = |x: f64| x.abs() * 1e-12;
    (p_in - slack(p_in), p_out + slack(p_out))
}

/// The most a chord of consecutive `pts` lies inside the curve: at most the distance from the
/// tangents' meeting point to the chord (the arc lies in that triangle).
fn most_sag(pts: &[[f64; 2]], normals: &[[f64; 2]]) -> f64 {
    let n = pts.len();
    let mut most = 0.0f64;
    for i in 0..n {
        let (a, b) = (pts[i], pts[(i + 1) % n]);
        let (ga, gb) = (normals[i], normals[(i + 1) % n]);
        let (ca, cb) = (ga[0] * a[0] + ga[1] * a[1], gb[0] * b[0] + gb[1] * b[1]);
        let det = ga[0] * gb[1] - ga[1] * gb[0];
        let q = [(ca * gb[1] - cb * ga[1]) / det, (ga[0] * cb - gb[0] * ca) / det];
        let d = [b[0] - a[0], b[1] - a[1]];
        let l = (d[0] * d[0] + d[1] * d[1]).sqrt();
        most = most.max(((q[0] - a[0]) * d[1] - (q[1] - a[1]) * d[0]).abs() / l);
    }
    most * (1.0 + 1e-9)
}

/// A prism 0.4 m long on a skewed bone whose section has the words of DISTANCE_FIELDS.md 7.12:
/// half breadth 6 cm, 5 cm deep in front and 3.5 behind, its middle 1 cm toward the side and
/// 8 mm behind, squareness 3; 512 points of the exact curve a ring, flat ends. Read at its
/// quarters: breadth `2A`, front `o_v + B⁺`, back `B⁻ − o_v`, perimeter bracketed by
/// polygons of 4,096 points of the exact curve.
fn shaped(out: &mut Vec<Station>) {
    let (a, front, back, p, o) = (0.06, 0.05, 0.035, 3.0, [0.01, -0.008]);
    let (len, n) = (0.4, 512usize);
    let asked_head = [0.2, 0.1, -0.3];
    let asked_dir = frame_of([0.3, 1.0, 0.2], [1.0, 0.0, 0.0])[0];
    // The bone and its side as built (f32): the mesh is made on them.
    let (bone_head, bone_tail, head, dir, len) = built(asked_head, [0, 1, 2].map(|c| asked_head[c] + len * asked_dir[c]));
    let side32 = [1.0f32, 0.0, 0.4];
    let f = frame_of(dir, side32.map(f64::from));
    let phase = 0.29 * 2.0 * PI / n as f64;
    let at = |i: usize, count: usize, phase: f64| section_point(phase + 2.0 * PI * i as f64 / count as f64, a, front, back, p, o);
    // The mesh: two rings and two flat ends, the ends' middles at the offset.
    let ring = |i: usize| at(i, n, phase);
    let profile = [(0.0, 0.0), (0.0, 1.0), (len, 1.0), (len, 0.0)];
    let (mut mesh, m) = revolve(head, f, &profile, n, &ring);
    // (`revolve` puts a pole on the axis; this section's middle is off it: move both poles.)
    for (k, y) in [(0usize, 0.0), (mesh.positions.len() - 1, len)] {
        mesh.positions[k] = [0, 1, 2].map(|c| (head[c] + f[0][c] * y + f[1][c] * o[0] + f[2][c] * o[1]) as f32);
    }
    let bone = SkeletonBone { name: "shaped".into(), parent: None, head: bone_head, tail: bone_tail, side: Some(side32), stations: Vec::new() };
    let (Ok(s), Ok(welded)) = (Skeleton::new(vec![bone]), Welded::new(&mesh)) else { return };
    let mesh_pts: Vec<[f64; 2]> = (0..n).map(ring).collect();
    let mesh_normals: Vec<[f64; 2]> = mesh_pts.iter().map(|q| section_normal(*q, a, front, back, p, o)).collect();
    let delta = most_sag(&mesh_pts, &mesh_normals) + 4.0 * m + 1e-9;
    let fine: Vec<[f64; 2]> = (0..4096).map(|i| at(i, 4096, 0.0)).collect();
    let fine_normals: Vec<[f64; 2]> = fine.iter().map(|q| section_normal(*q, a, front, back, p, o)).collect();
    let (p_lo, p_hi) = bracket(&fine, &fine_normals);
    let truth = [(2.0 * a, 0.0), (o[1] + front, 2.0 * U), (back - o[1], 2.0 * U), ((p_lo + p_hi) / 2.0, (p_hi - p_lo) / 2.0)];
    for t in [0.25, 0.5, 0.75] {
        out.push(Station { name: format!("a section with a front, a back, an offset and squareness 3, station {t}"), read: read(&welded, &s, 0, t, delta), truth, delta });
    }
}

/// The engine's mesher's capsule (radius 0.1, half height 0.3, on a grid of 48 cells over 0.9 m):
/// `δ = √3 h` and the field's rounding (a capsule's exact distance in `f32`, under 1e-6 m), and
/// `κ = 1` on its cylinder. Read at its quarters.
fn meshed(out: &mut Vec<Station>) {
    use crate::sdf::{mesh, Kind, MeshOptions, Modifiers, Prim, SdfNode, MAX_WORK};
    let tree = SdfNode { kind: Kind::Prim(Prim::Capsule { radius: 0.1, half_height: 0.3 }), m: Modifiers::default() };
    let opts = MeshOptions { resolution: 48, bounds: Some(([-0.15, -0.45, -0.15], [0.15, 0.45, 0.15])), seed: 1, max_triangles: 200_000, max_work: MAX_WORK, color: [1.0; 4] };
    let Ok((shape, stats)) = mesh(&tree, &opts) else { return };
    let bone = SkeletonBone { name: "meshed".into(), parent: None, head: [0.0, -0.3, 0.0], tail: [0.0, 0.3, 0.0], side: None, stations: Vec::new() };
    let (Ok(s), Ok(welded)) = (Skeleton::new(vec![bone]), Welded::of_triangles(&shape.positions, &shape.tris)) else { return };
    let delta = 3.0f64.sqrt() * f64::from(stats.cell) * (1.0 + 1e-9) + 1e-6;
    for t in [0.25, 0.5, 0.75] {
        out.push(Station { name: format!("the mesher's capsule (cell {:.4} m), station {t}", stats.cell), read: read(&welded, &s, 0, t, delta), truth: circle(0.1), delta });
    }
}

/// A peanut: the union of two discs of radius 5 cm whose middles are 4 cm either side of the
/// bone (a neck 2 cm deep at each side), extruded 0.3 m along a skewed bone, flat ends; 128
/// points of each disc's outer arc, from one cusp of the neck to the point a step short of the
/// other, so every chord is a chord of one circle at one step. The section is not convex (it is
/// star-shaped about the bone): its tape is the hull's perimeter, `2πr + 4c`, and not its curve's
/// length (longer by 0.0255 m); breadth `2(c + r)`, depths `r`. Read at its middle.
fn peanut(out: &mut Vec<Station>) {
    let (r, c, m, len) = (0.05f64, 0.04f64, 128usize, 0.3);
    // The cusps lie where the circles meet: at x = 0, y = ±√(r² − c²) = ±0.03; seen from a disc's
    // middle, β off its far axis.
    let beta = dmath::atan2_f64(0.03, c);
    let span = 2.0 * PI - 2.0 * beta;
    let step = span / m as f64;
    let ring = |i: usize| {
        if i < m {
            let (sn, cs) = dmath::sin_cos_f64(-(PI - beta) + step * i as f64);
            [c + r * cs, r * sn]
        } else {
            let (sn, cs) = dmath::sin_cos_f64(beta + step * (i - m) as f64);
            [-c + r * cs, r * sn]
        }
    };
    let asked_head = [-0.1, 0.25, 0.15];
    let asked_dir = frame_of([-0.4, 1.0, 0.3], [1.0, 0.0, 0.0])[0];
    let (bone_head, bone_tail, head, dir, len) = built(asked_head, [0, 1, 2].map(|k| asked_head[k] + len * asked_dir[k]));
    let side32 = [1.0f32, 0.2, 0.0];
    let f = frame_of(dir, side32.map(f64::from));
    let (mesh, moved) = revolve(head, f, &[(0.0, 0.0), (0.0, 1.0), (len, 1.0), (len, 0.0)], 2 * m, &ring);
    let bone = SkeletonBone { name: "peanut".into(), parent: None, head: bone_head, tail: bone_tail, side: Some(side32), stations: Vec::new() };
    let (Ok(s), Ok(welded)) = (Skeleton::new(vec![bone]), Welded::new(&mesh)) else { return };
    // Every chord is of a circle of radius r at an angle `step`: its sag, and the points' rounding.
    let delta = r * (1.0 - dmath::sin_cos_f64(step / 2.0).1) + 4.0 * moved + 1e-12;
    let tape = 2.0 * PI * r + 4.0 * c;
    let truth = [(2.0 * (c + r), 2.0 * U), (r, 0.0), (r, 0.0), (tape, 4.0 * U * tape)];
    out.push(Station { name: "a peanut (two discs, a neck 2 cm deep), its middle".into(), read: read(&welded, &s, 0, 0.5, delta), truth, delta });
}

/// A zigzag: a circle of radius 0.1 as the truth, and a prism 0.4 m long on a skewed bone whose
/// ring alternates `r + d` and `r − d` (`d` = 4 mm) at 256 points, so the loop's own length is
/// about 3.4 times the circle's while every point of it is within `δ_P` of the circle. Each chord
/// spans `φ = 2π/256`; a point `X` of it is no farther from the middle than its farther end
/// (`r + d`), and no nearer than `(r − d) cos(φ/2)` (its component along the chord's bisector is
/// a mean of the ends' `|P| cos(φ/2)`), and each ray of the wedge meets the chord: so the two are
/// within `δ_P = r − (r − d) cos(φ/2)` both ways, and the rounding. Read at its middle.
fn zigzag(out: &mut Vec<Station>) {
    let (r, d, n, len) = (0.1f64, 0.004f64, 256usize, 0.4);
    let phase = 0.41 * 2.0 * PI / n as f64;
    let ring = |i: usize| {
        let (sn, cs) = dmath::sin_cos_f64(phase + 2.0 * PI * i as f64 / n as f64);
        let rho = if i.is_multiple_of(2) { r + d } else { r - d };
        [rho * cs, rho * sn]
    };
    let asked_head = [0.05, -0.3, 0.2];
    let asked_dir = frame_of([0.6, 0.2, 1.0], [1.0, 0.0, 0.0])[0];
    let (bone_head, bone_tail, head, dir, len) = built(asked_head, [0, 1, 2].map(|k| asked_head[k] + len * asked_dir[k]));
    let side32 = [0.0f32, 1.0, 0.0];
    let f = frame_of(dir, side32.map(f64::from));
    let (mesh, moved) = revolve(head, f, &[(0.0, 0.0), (0.0, 1.0), (len, 1.0), (len, 0.0)], n, &ring);
    let bone = SkeletonBone { name: "zigzag".into(), parent: None, head: bone_head, tail: bone_tail, side: Some(side32), stations: Vec::new() };
    let (Ok(s), Ok(welded)) = (Skeleton::new(vec![bone]), Welded::new(&mesh)) else { return };
    let delta = r - (r - d) * dmath::sin_cos_f64(PI / n as f64).1 + 4.0 * moved + 1e-12;
    out.push(Station { name: "a zigzag of 4 mm about a circle of radius 0.1, its middle".into(), read: read(&welded, &s, 0, 0.5, delta), truth: circle(r), delta });
}

fn stations() -> Vec<Station> {
    let mut out = Vec::new();
    capsule(&mut out);
    bent(&mut out);
    shaped(&mut out);
    meshed(&mut out);
    peanut(&mut out);
    zigzag(&mut out);
    out
}

/// The cases of one reading of the outline: `pick` takes it from a section, `k` is which truth,
/// `tight` the largest bound allowed from `δ_P` and the truth.
fn outline_cases(pick: fn(&Section) -> &Measured, k: usize, tight: fn(f64, f64) -> f64) -> Vec<Case> {
    let mut out = Vec::new();
    for st in stations() {
        let (truth, own) = st.truth[k];
        let reading = match &st.read {
            Ok(sec) => pick(sec).clone(),
            Err(why) => not_measured(why.clone()),
        };
        out.push(Case {
            name: st.name.clone(),
            reading,
            truth,
            truth_low: 0.0,
            allowance: own,
            tight: tight(st.delta, truth),
            why: format!("the closed form (or its bracket); delta_P {:e} m from how the mesh was made", st.delta),
        });
    }
    out
}

/// [`super::BREADTH`]'s cases.
pub(super) fn breadth() -> Vec<Case> {
    outline_cases(|s| &s.breadth, 0, |d, _| 1.05 * 2.0 * d + 1e-7)
}

/// [`super::DEPTH`]'s cases: in front and behind.
pub(super) fn depth() -> Vec<Case> {
    let mut out = outline_cases(|s| &s.front, 1, |d, _| 1.05 * d + 1e-7);
    for c in &mut out {
        c.name = format!("{} (front)", c.name);
    }
    let mut back = outline_cases(|s| &s.back, 2, |d, _| 1.05 * d + 1e-7);
    for c in &mut back {
        c.name = format!("{} (back)", c.name);
    }
    out.extend(back);
    out
}

/// [`super::TAPE`]'s cases.
pub(super) fn tape() -> Vec<Case> {
    outline_cases(|s| &s.tape, 3, |d, _| 1.05 * 2.0 * PI_UP * d + 1e-6)
}

/// A test's view of every station: name, loops, chosen, and the readings as JSON (for reports).
#[cfg(test)]
pub(super) fn report() -> String {
    use super::{outline_readings, Chosen};
    let mut text = String::new();
    for st in stations() {
        match &st.read {
            Ok(sec) => {
                let chosen = match sec.chosen {
                    Chosen::Holds => "holds".to_string(),
                    Chosen::Nearest(d) => format!("nearest at {d}"),
                };
                text += &format!("{} | loops {} | {chosen} | delta {:e} | {}\n", st.name, sec.loops, st.delta, outline_readings(std::slice::from_ref(sec)).map_or_else(|e| format!("not measured: {}", e.why()), |r| r.to_json().to_string()));
            }
            Err(why) => text += &format!("{} | not measured: {why}\n", st.name),
        }
    }
    text
}

/// Every station of the calibration that was not built, or not read on one of the readings it
/// is a case of (tests only).
#[cfg(test)]
pub(super) fn unread() -> Vec<String> {
    let mut out = Vec::new();
    for st in stations() {
        match &st.read {
            Ok(sec) => {
                for (what, m) in [("breadth", &sec.breadth), ("front", &sec.front), ("back", &sec.back), ("tape", &sec.tape)] {
                    if let Err(why) = m {
                        out.push(format!("{}: {what} not measured ({})", st.name, why.why()));
                    }
                }
            }
            Err(why) => out.push(format!("{}: not measured ({why})", st.name)),
        }
    }
    out
}

/// A cylinder of radius 0.1 with 64 points a ring on a bone 0.4 m long along Z, flat ends, as
/// `revolve` makes it (wound outward), and how far its cut at mid-height is from the circle:
/// intact, and with one face of its side turned (wound inward) or removed, on the ray toward the
/// side (+U, where the winding is counted) or across from it (tests only).
#[cfg(test)]
pub(super) fn damaged_cylinders() -> (Skeleton, f64, Vec<(String, MeshData)>) {
    let (r, n, len) = (0.1, 64usize, 0.4);
    let ring = |i: usize| {
        let (sn, cs) = dmath::sin_cos_f64(0.3 * 2.0 * PI / n as f64 + 2.0 * PI * i as f64 / n as f64);
        [cs, sn]
    };
    let f = frame_of([0.0, 0.0, 1.0], [1.0, 0.0, 0.0]);
    let (base, m) = revolve([0.0; 3], f, &[(0.0, 0.0), (0.0, r), (len, r), (len, 0.0)], n, &ring);
    let bone = SkeletonBone { name: "cylinder".into(), parent: None, head: [0.0; 3], tail: [0.0, 0.0, len as f32], side: Some([1.0, 0.0, 0.0]), stations: Vec::new() };
    let s = Skeleton::new(vec![bone]).expect("one bone");
    let delta = r * (1.0 - dmath::sin_cos_f64(PI / n as f64).1) + 4.0 * m;
    // The bottom cap's n triangles come first; then each side quad i is two triangles.
    let side = |i: usize| 3 * n + 6 * i;
    let mut out = vec![("intact".to_string(), base.clone())];
    for (place, i) in [("on the ray toward the side", n - 1), ("across from it", n / 2)] {
        let mut turned = base.clone();
        turned.indices.swap(side(i) + 1, side(i) + 2);
        out.push((format!("one face turned, {place}"), turned));
        let mut removed = base.clone();
        removed.indices.drain(side(i)..side(i) + 3);
        out.push((format!("one face removed, {place}"), removed));
    }
    (s, delta, out)
}
