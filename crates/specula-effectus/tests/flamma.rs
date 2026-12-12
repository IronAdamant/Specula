//! The drawn flame's height, L₀ (docs/design/EFFECTUS.md 2.5; build item L-1): the image of 2.5
//! (2), the statistic of (5), the stand-in and its formula of (6), and the measuring of (7) as an
//! ignored test that prints its table (`measure_l0`). The checks of L-1 are 2.5 (8)'s tests 2, 4
//! and 5, and a first small run held against the specification run's figure.
//!
//! Seeded faults: one build, chosen at run time by `FLAMMA_FAULT` (`flamma/imago.rs`, `Fault`).

#[path = "flamma/imago.rs"]
mod imago;
#[path = "flamma/mensura.rs"]
mod mensura;
#[path = "flamma/vicarius.rs"]
mod vicarius;

use imago::{Drawn, Fault, Sampler, Textures};
use mensura::{flame_mask, read, run, spread, Look, SeedOut, Spec, Sum, FLAME, NOT_FLAME};
use specula_core::{dmath, Json};
use specula_effectus::{aliases, compose_word, entry};
use specula_scintilla::curve::srgb_to_linear;
use specula_scintilla::effect::Effect;
use specula_scintilla::eval::Particle;
use specula_scintilla::textures;

/// τ, `fire.law.luminous_floor` (2.5 (3)): a constant of this file until L-2 writes it in fire's
/// constants.
const TAU: f32 = 0.1;
/// The display's 0.1 as scene light (aces⁻¹(0.1), 2.5 (3)).
const DISPLAY_FLOOR: f32 = 0.0852;
/// The specification run's L₀ (A) (2.5 (2): 32 seeds × 32 instants, 2.5 mm, nearest): the rows
/// drawn start at 0.4 of it by the law (2.5 (7)), and test 5's band is about it until L-2 writes
/// `fire.law.flame_length_ref`.
const L0_SPEC: f64 = 0.2812;
/// The specification run's L₀ (B) at the same sample.
const L0_SPEC_B: f64 = 0.2818;
/// The pixel at the default, metres (2.5 (2)).
const PX0: f64 = 0.0025;
/// At most this many threads (other builds share the machine).
const THREADS: usize = 6;

fn threads() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get()).clamp(1, THREADS)
}

fn constant(name: &str) -> f64 {
    let fire = entry("fire").expect("fire");
    fire.constants.iter().find(|c| c.name == name).unwrap_or_else(|| panic!("fire has no constant {name}")).values[0]
}

/// s = radius / `fire.law.radius_ref`, and Heskestad's dimensionless flame-length scale
/// `L(Q_ref · s², 2·radius) / L(Q_ref, 2·radius_ref)` with `L = 0.23 Q^(2/5) − 1.02 D` (J11-4).
fn law(radius: f64) -> (f64, f64) {
    let r_ref = constant("fire.law.radius_ref");
    let s = radius / r_ref;
    let c = constant("fire.law.heskestad_coeff");
    let exp = constant("fire.law.heskestad_q_exp");
    let diam = constant("fire.law.heskestad_diam");
    let q_ref = constant("fire.law.heskestad_q_ref");
    let hesk = |q: f64, d: f64| c * dmath::exp_f64(exp * dmath::ln_f64(q)) - diam * d;
    let l_ref = hesk(q_ref, 2.0 * r_ref);
    let l = hesk(q_ref * s * s, 2.0 * radius);
    (s, l / l_ref)
}

fn compose_with(word: &str, args: &str) -> Effect {
    let args = Json::parse(args).expect("args");
    compose_word(word, Some(&args), None).expect("composes").effect
}

fn compose_radius(radius: f64) -> Effect {
    compose_with("fire", &format!("{{\"radius\": {radius}}}"))
}

/// The longest life of the flame emitters, plus 0.1 s: T₀ (2.5 (7)).
fn t0_of(e: &Effect) -> f64 {
    e.emitters.iter().filter(|m| FLAME.contains(&m.name.as_str())).map(|m| m.lifetime[1] as f64).fold(0.0, f64::max) + 0.1
}

/// z_lo = 0.4 × 0.2812 m × s^0.8 × height (2.5 (7)).
fn z_lo(s08: f64, height: f64) -> f64 {
    0.4 * L0_SPEC * s08 * height
}

fn spec<'a>(label: &str, e: &'a Effect, drawn: Vec<bool>, seeds: std::ops::Range<u32>, t0: f64, main: Look, floors: Vec<f32>) -> Spec<'a> {
    Spec { label: label.to_string(), effect: e, drawn, seeds, t0, instants: 64, main, floors, extras: Vec::new(), extras_below: 0, stand_in: Some(TAU), no_image: false }
}

// ---------------------------------------------------------------------------------------------
// 2.5 (8) test 2: the image's top against a brute texel scan, written apart from the image.

/// A texture as the scan reads it (its own reading of the bytes).
struct ScanTex {
    cols: usize,
    frames: usize,
    cw: usize,
    ch: usize,
    w: usize,
    /// T = α_t · g per atlas texel.
    t: Vec<f32>,
    alpha: Vec<f32>,
}

fn scan_tex(name: &str) -> ScanTex {
    let img = textures::builtin(name).expect("texture");
    let (w, h) = (img.width as usize, img.height as usize);
    let cols = img.grid[0] as usize;
    let rows = img.grid[1] as usize;
    let alpha: Vec<f32> = (0..w * h).map(|k| img.pixels[4 * k + 3] as f32 / 255.0).collect();
    let t = (0..w * h).map(|k| alpha[k] * srgb_to_linear(img.pixels[4 * k] as f32 / 255.0)).collect();
    ScanTex { cols, frames: cols * rows, cw: w / cols, ch: h / rows, w, t, alpha }
}

impl ScanTex {
    fn at(&self, f: usize, r: usize, c: usize) -> usize {
        ((f / self.cols) * self.ch + r) * self.w + (f % self.cols) * self.cw + c
    }
}

struct Scan {
    /// The highest pixel row whose centre lies inside a luminous texel's square.
    top_row: Option<i64>,
    /// The highest luminous texel centre's height.
    top_centre: Option<f64>,
}

/// Walks every texel of `p` (luminous when P · T ≥ τ, the particle alone), maps its cell to its
/// rotated square in (x, y), and finds the highest pixel centre inside one.
fn scan(p: &Particle, tx: &ScanTex, px: f64, tau: f32) -> Scan {
    let pl = p.color[3].clamp(0.0, 1.0) * imago::luminance([p.color[0], p.color[1], p.color[2]]);
    let f = p.frame as usize % tx.frames;
    let (s, c) = dmath::sin_cos_f64(p.rotation as f64);
    let (x0, y0, size) = (p.position[0] as f64, p.position[1] as f64, p.size as f64);
    let world = |qx: f64, qy: f64| (x0 + size * (qx * c - qy * s), y0 + size * (qx * s + qy * c));
    let mut out = Scan { top_row: None, top_centre: None };
    for r in 0..tx.ch {
        for col in 0..tx.cw {
            if pl * tx.t[tx.at(f, r, col)] < tau {
                continue;
            }
            let (qa, qb) = (col as f64 / tx.cw as f64 - 0.5, (col + 1) as f64 / tx.cw as f64 - 0.5);
            let (ra, rb) = (0.5 - (r + 1) as f64 / tx.ch as f64, 0.5 - r as f64 / tx.ch as f64);
            let (cx, cy) = world((qa + qb) / 2.0, (ra + rb) / 2.0);
            let _ = cx;
            out.top_centre = Some(out.top_centre.map_or(cy, |v: f64| v.max(cy)));
            let corners = [world(qa, ra), world(qb, ra), world(qb, rb), world(qa, rb)];
            let inside = |x: f64, y: f64| {
                let mut sign = 0.0f64;
                for k in 0..4 {
                    let (ax, ay) = corners[k];
                    let (bx, by) = corners[(k + 1) % 4];
                    let cr = (bx - ax) * (y - ay) - (by - ay) * (x - ax);
                    if cr == 0.0 || (sign != 0.0 && cr.signum() != sign) {
                        return false;
                    }
                    sign = cr.signum();
                }
                true
            };
            let (ya, yb) = corners.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |m, k| (m.0.min(k.1), m.1.max(k.1)));
            let (xa, xb) = corners.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |m, k| (m.0.min(k.0), m.1.max(k.0)));
            let (ja, jb) = (dmath::floor_f64(ya / px) as i64 - 1, dmath::ceil_f64(yb / px) as i64 + 1);
            let (ia, ib) = (dmath::floor_f64(xa / px) as i64 - 1, dmath::ceil_f64(xb / px) as i64 + 1);
            for j in (ja..=jb).rev() {
                if out.top_row.is_some_and(|t| t >= j) {
                    break;
                }
                let yc = (j as f64 + 0.5) * px;
                if (ia..=ib).any(|i| inside((i as f64 + 0.5) * px, yc)) {
                    out.top_row = Some(j);
                    break;
                }
            }
        }
    }
    out
}

#[allow(clippy::too_many_arguments, reason = "a constructed particle of test 2, every field the text names given")]
fn particle(x: f32, y: f32, z: f32, size: f32, rotation: f32, frame: u16, color: [f32; 4], additive: f32) -> Particle {
    Particle { position: [x, y, z], size, color, rotation, additive, frame, ..Default::default() }
}

/// The image's highest luminous row at τ, drawn from row 0 (or from the lowest row a quad reaches).
fn image_top(parts: &[Particle], texs: &[&imago::Tex], px: f32) -> Option<i64> {
    let mut d: Vec<Drawn> = parts.iter().zip(texs).map(|(p, &tex)| Drawn { p, tex }).collect();
    imago::order(&mut d);
    let mut cv = imago::Canvas::new();
    imago::draw(&d, px, i64::MIN, i64::MAX, Sampler::Nearest, &mut cv);
    cv.row_max().filter(|&(_, m)| m >= TAU).map(|(j, _)| j).max()
}

/// 2.5 (8) test 2 (i)'s two tongues: because particle alpha is clamped to `[0, 1]`, the target
/// particle luminance `P = τ / (0.99 T*)` is supplied via HDR linear colour `[p, p, p, 1.0]`
/// (the same representation emissive particles use), verifying both the image top row and the
/// stand-in hull top against the brute texel scan.
#[test]
fn two_tongues_by_the_colour_reading() {
    let tex = Textures::load();
    let px = PX0 as f32;
    let flames = tex.get("flames").unwrap();
    let st = scan_tex("flames");
    let place = [(0.1013f32, 0.2013f32, 0.0f32, 0usize), (-0.6013, 0.2013, 0.7, 5)];
    let mut tongues = Vec::new();
    for &(x, y, r, f) in &place {
        let top_row = (0..st.ch).find(|&row| (0..st.cw).any(|c| st.alpha[st.at(f, row, c)] > 0.0)).expect("a frame with alpha");
        assert!(top_row > 0, "frame {f}: its highest texel row with alpha is the cell's top row");
        let (t_star, _c_star) = (0..st.cw).map(|c| (st.t[st.at(f, top_row, c)], c)).fold((0.0f32, 0), |m, v| if v.0 > m.0 { v } else { m });
        let p = TAU / (0.99 * t_star);
        tongues.push(particle(x, y, 0.0, 0.6, r, f as u16, [p, p, p, 1.0], 1.0));
    }
    let image = image_top(&tongues, &[flames, flames], px);
    let scans: Vec<Scan> = tongues.iter().map(|p| scan(p, &st, PX0, TAU)).collect();
    let scan_top = scans.iter().filter_map(|s| s.top_row).max();
    assert!(scan_top.is_some(), "the scan finds a luminous texel");
    assert_eq!(image, scan_top, "(i): the image's top row against the brute scan's");
    for (p, s) in tongues.iter().zip(&scans) {
        let hull = imago::stand_in_top(p, flames, TAU).map(|v| v as f64);
        let brute = s.top_centre;
        assert!(
            matches!((hull, brute), (Some(a), Some(b)) if (a - b).abs() <= 1e-6),
            "(i): the stand-in's hull top {hull:?} against the scan's highest luminous texel centre {brute:?}"
        );
    }
}

#[test]
fn the_image_top_is_the_texels_own() {
    let tex = Textures::load();
    let px = PX0 as f32;
    // (i)'s tongues are stopped (`two_tongues_by_the_colour_reading`); (i)'s support check stands.
    // The support alone, every frame of the three textures, at three thresholds and three angles.
    for name in ["flames", "billow", "blaze"] {
        let tx = tex.get(name).unwrap();
        let st = scan_tex(name);
        for f in 0..tx.frames() {
            for t in [0.1f32, 0.2, 0.4] {
                for r in [0.0f32, 0.7, 2.0] {
                    let (s, c) = dmath::sin_cos(r);
                    let hull = tx.hulls[f].support(t, s, c);
                    let mut brute: Option<f32> = None;
                    for row in 0..st.ch {
                        for col in 0..st.cw {
                            if st.t[st.at(f, row, col)] >= t {
                                let (qx, qy) = ((col as f32 + 0.5) / st.cw as f32 - 0.5, 0.5 - (row as f32 + 0.5) / st.ch as f32);
                                let v = qx * s + qy * c;
                                brute = Some(brute.map_or(v, |b| b.max(v)));
                            }
                        }
                    }
                    assert!(
                        matches!((hull, brute), (None, None)) || matches!((hull, brute), (Some(a), Some(b)) if (a - b).abs() <= 1e-6),
                        "(i): {name} frame {f} at T ≥ {t}, r {r}: the hull's support {hull:?} against the texels' {brute:?}"
                    );
                }
            }
        }
    }
    // (ii) Two `soft` quads at one place, each under τ alone: together luminous to the closed form.
    let soft = tex.get("soft").unwrap();
    let st_soft = scan_tex("soft");
    let (size, y) = (0.2f32, 0.5013f32);
    let pair = [particle(0.0013, y, 0.0, size, 0.0, 0, [1.0, 1.0, 1.0, 0.06], 1.0), particle(0.0013, y, 0.0, size, 0.0, 0, [1.0, 1.0, 1.0, 0.06], 1.0)];
    for p in &pair {
        assert!(scan(p, &st_soft, PX0, TAU).top_row.is_none(), "(ii): one quad alone is not luminous");
    }
    let top = image_top(&pair, &[soft, soft], px).expect("(ii): the two together are luminous");
    let expected = y as f64 + (size as f64 / 2.0) * (1.0 - (TAU as f64 / (2.0 * 0.06)).sqrt()).sqrt();
    let z = (top as f64 + 0.5) * PX0;
    assert!((z - expected).abs() <= size as f64 / 64.0 + PX0, "(ii): the top {z} against the closed form {expected}, to a texel and a pixel");
    // (iii) A dark quad over a lit one: nearer, it hides it; farther, it changes nothing.
    let lit = particle(0.0, 0.5, 0.0, 0.1, 0.0, 0, [1.0, 1.0, 1.0, 1.0], 1.0);
    let dark_near = particle(0.0, 0.5, 0.1, 0.2, 0.0, 0, [0.0, 0.0, 0.0, 1.0], 0.0);
    let dark_far = particle(0.0, 0.5, -0.1, 0.2, 0.0, 0, [0.0, 0.0, 0.0, 1.0], 0.0);
    assert_eq!(image_top(&[lit, dark_near], &[soft, soft], px), None, "(iii): a dark quad nearer the eye leaves no luminous pixel");
    let top = image_top(&[lit, dark_far], &[soft, soft], px).expect("(iii): the lit quad over a farther dark one");
    let z = (top as f64 + 0.5) * PX0;
    let expected = 0.5 + 0.05 * (1.0 - (TAU as f64).sqrt()).sqrt();
    assert!((z - expected).abs() <= 0.1 / 64.0 + PX0, "(iii): the lit top {z} against {expected} (0.5413 m), to a texel and a pixel");
}

// ---------------------------------------------------------------------------------------------
// 2.5 (8) test 4: the emitters fire composes are the classified seven.

#[test]
fn the_flame_emitters_are_the_classified_seven() {
    let not_flame: Vec<&str> = NOT_FLAME.iter().copied().filter(|n| !(imago::fault() == Fault::HeadDropped && *n == "head")).collect();
    let mut seen: Vec<String> = Vec::new();
    let mut effects = Vec::new();
    for r in [0.03, 0.08, 0.16, 0.35, 0.6, 1.6, 5.0] {
        effects.push((format!("radius {r}"), compose_radius(r)));
        effects.push((format!("radius {r}, carried, embers 1, smoke 1"), compose_with("fire", &format!("{{\"radius\": {r}, \"carried\": true, \"embers\": 1, \"smoke\": 1}}"))));
    }
    for a in aliases().iter().filter(|a| a.of == "fire") {
        effects.push((format!("alias {}", a.name), compose_word(a.name, None, None).expect("an alias composes").effect));
    }
    for (label, e) in &effects {
        for m in &e.emitters {
            assert!(FLAME.contains(&m.name.as_str()) || not_flame.contains(&m.name.as_str()), "{label}: the emitter `{}` is neither flame nor classified as not flame (EFFECTUS.md 2.5 (1))", m.name);
            if !seen.contains(&m.name) {
                seen.push(m.name.clone());
            }
        }
    }
    seen.sort();
    let mut seven: Vec<String> = FLAME.iter().chain(NOT_FLAME.iter()).map(|s| s.to_string()).collect();
    seven.sort();
    assert_eq!(seen, seven, "the names fire composes are exactly the seven");
}

// ---------------------------------------------------------------------------------------------
// 2.5 (8) test 5: the counts are the same on any number of threads.

fn band() -> Look {
    let lo = dmath::ceil_f64((L0_SPEC - 0.06) / PX0 - 0.5) as i64;
    let hi = dmath::floor_f64((L0_SPEC + 0.06) / PX0 - 0.5) as i64;
    Look { px: PX0 as f32, sampler: Sampler::Nearest, j_lo: lo, j_hi: hi }
}

#[test]
fn the_counts_are_the_same_on_any_number_of_threads() {
    let tex = Textures::load();
    let e = compose_radius(0.16);
    let mut sp = spec("threads", &e, flame_mask(&e, None), 0..9, 1.0, band(), vec![TAU]);
    sp.stand_in = None;
    let one = run(&sp, &tex, 1);
    let four = run(&sp, &tex, 4);
    assert_eq!(one.len(), 9);
    assert_eq!(one, four, "every seed's counts on one thread and on four");
    let (s1, s4) = (Sum::of(one.iter().map(|o| &o.main[0])), Sum::of(four.iter().map(|o| &o.main[0])));
    assert_eq!(s1, s4);
    let (r1, r4) = (read(&s1, &sp.main), read(&s4, &sp.main));
    assert_eq!(r1.a.to_bits(), r4.a.to_bits(), "L₀ read on one thread and on four");
    assert_eq!(r1.b.to_bits(), r4.b.to_bits());
}

// ---------------------------------------------------------------------------------------------
// The first small run against the specification run (2.5 (2): 32 seeds × 32 instants at the
// default, 2.5 mm, nearest: A 0.2812 m, B 0.2818 m), within the 0.0007 m the text gives as the
// spread of blocks of the test's size (2.5 (8) test 1).

#[test]
fn the_first_small_run_reads_the_specification_runs_figure() {
    let tex = Textures::load();
    let e = compose_radius(0.16);
    let main = Look::from(PX0 as f32, Sampler::Nearest, z_lo(1.0, 1.0));
    let mut sp = spec("small", &e, flame_mask(&e, None), 0..32, 1.0, main, vec![TAU]);
    sp.instants = 32;
    sp.stand_in = None;
    let out = run(&sp, &tex, threads());
    let r = read(&Sum::of(out.iter().map(|o| &o.main[0])), &sp.main);
    println!("small run (32 seeds × 32 instants): A {:.5} m, B {:.5} m; I_B at the lowest row drawn {:.4}", r.a, r.b, r.i_b_lowest);
    assert!(r.i_b_lowest >= 0.95, "the rows drawn start under the printed range");
    assert!((r.a - L0_SPEC).abs() <= 0.0007, "L₀ (A) {:.5} m against the specification run's {L0_SPEC}", r.a);
    assert!((r.b - L0_SPEC_B).abs() <= 0.0007, "L₀ (B) {:.5} m against the specification run's {L0_SPEC_B}", r.b);
}

/// Regression for the `r = 1.0 m` sheet-height dip (0.48× Heskestad's law before puffs-invariant
/// sheet kinematics): `fire.law.flame_length_ref` is 0.280 m, and drawn 50% luminous flame height
/// scales strictly monotonically across `0.4..5.0 m` with `ρ = L(r) / (0.280 × h_heskestad(r))`
/// staying smoothly near 1.0 at every radius (no dip at `r = 1.0 m`).
#[test]
fn sheets_scale_monotonically_without_radius_1_dip() {
    let l0 = constant("fire.law.flame_length_ref");
    assert_eq!(l0, 0.280, "fire.law.flame_length_ref must be 0.280 m");
    let tex = Textures::load();
    let radii = [0.4, 0.7, 1.0, 1.6, 2.5, 5.0];
    let mut prev_l = 0.0f64;
    for r in radii {
        let e = compose_radius(r);
        let (_s, h_law) = law(r);
        let px = (PX0 * h_law) as f32;
        let mut sp = spec(&format!("r={r}"), &e, flame_mask(&e, None), 0..8, t0_of(&e), Look::from(px, Sampler::Nearest, z_lo(h_law, 1.0)), vec![TAU]);
        sp.instants = 16;
        sp.stand_in = None;
        let out = run(&sp, &tex, threads());
        let reading = read(&Sum::of(out.iter().map(|o| &o.main[0])), &sp.main);
        let rho = reading.a / (l0 * h_law);
        assert!(reading.a > prev_l, "radius {r}: drawn height {:.4} m must exceed previous {:.4} m", reading.a, prev_l);
        assert!(
            (0.75..=1.35).contains(&rho),
            "radius {r}: ρ = L / (0.280 × h_heskestad) = {rho:.3} (L = {:.4} m) outside [0.75, 1.35]",
            reading.a
        );
        prev_l = reading.a;
    }
}

// ---------------------------------------------------------------------------------------------
// The measuring (2.5 (7)).

struct Stops(Vec<String>);

impl Stops {
    fn check(&mut self, ok: bool, what: String) {
        if !ok {
            println!("STOP: {what}");
            self.0.push(what);
        }
    }
}

/// Runs a spec, drawing it again from z = 0 when I_B at its lowest row is under 0.95 (2.5 (7)).
fn run_ruled(sp: &mut Spec, tex: &Textures, stops: &mut Stops) -> Vec<SeedOut> {
    let out = run(sp, tex, threads());
    let low = |out: &[SeedOut], sp: &Spec| {
        let mut worst = read(&Sum::of(out.iter().map(|o| &o.main[0])), &sp.main).i_b_lowest;
        for (k, x) in sp.extras.iter().enumerate() {
            let s = Sum::of(out.iter().filter(|o| o.extras.len() > k).map(|o| &o.extras[k]));
            if s.n > 0 {
                worst = worst.min(read(&s, x).i_b_lowest);
            }
        }
        worst
    };
    if sp.no_image || low(&out, sp) >= 0.95 {
        return out;
    }
    if sp.main.j_lo == 0 && sp.extras.iter().all(|x| x.j_lo == 0) {
        // Drawn from z = 0 already (each flame emitter alone): there is nothing lower to draw,
        // and the rule of 2.5 (7) is for runs that start at z_lo.
        println!("{}: I_B at row 0 is {:.4} (drawn from z = 0; the redraw rule does not apply)", sp.label, low(&out, sp));
        return out;
    }
    println!("{}: I_B at the lowest row drawn {:.4} < 0.95: drawn again from z = 0", sp.label, low(&out, sp));
    sp.main.j_lo = 0;
    for x in sp.extras.iter_mut() {
        x.j_lo = 0;
    }
    let out = run(sp, tex, threads());
    let w = low(&out, sp);
    stops.check(w >= 0.95, format!("{}: drawn again from z = 0, I_B at row 0 is {w:.4}, still under 0.95", sp.label));
    out
}

fn sum_main(out: &[SeedOut], k: usize) -> Sum {
    Sum::of(out.iter().map(|o| &o.main[k]))
}

/// Each seed's own L (A) at floor k.
fn per_seed(out: &[SeedOut], look: &Look, k: usize) -> Vec<f64> {
    out.iter().map(|o| read(&Sum::of(std::iter::once(&o.main[k])), look).a).collect()
}

fn print_reading(label: &str, sp: &Spec, out: &[SeedOut], stops: &mut Stops) -> Vec<mensura::Reading> {
    let mut rs = Vec::new();
    for (k, &f) in sp.floors.iter().enumerate() {
        let r = read(&sum_main(out, k), &sp.main);
        println!("  {label} floor {f}: A {:.4} B {:.4} |A−B| {:.4}; downward crossings of ½ by I_A {}", r.a, r.b, (r.a - r.b).abs(), r.down_a);
        if k == 0 {
            stops.check(r.down_a <= 1, format!("{label}: {} downward crossings of ½ by I_A at τ", r.down_a));
        }
        rs.push(r);
    }
    rs
}

/// A paired image (extra k) against the main at the first floor, on the seeds that drew both.
fn paired(label: &str, sp: &Spec, out: &[SeedOut], k: usize) -> (f64, f64, f64, f64) {
    let both: Vec<&SeedOut> = out.iter().filter(|o| o.extras.len() > k).collect();
    let main = read(&Sum::of(both.iter().map(|o| &o.main[0])), &sp.main);
    let x = read(&Sum::of(both.iter().map(|o| &o.extras[k])), &sp.extras[k]);
    let diffs: Vec<f64> = both.iter().map(|o| read(&Sum::of(std::iter::once(&o.extras[k])), &sp.extras[k]).a - read(&Sum::of(std::iter::once(&o.main[0])), &sp.main).a).collect();
    let (dm, dsd, _, _) = spread(&diffs);
    let se = dsd / (diffs.len() as f64).sqrt();
    println!(
        "  {label} (paired on {} seeds): A {:.4} B {:.4} against nearest at {} mm A {:.4} B {:.4}; shift (A) {:+.4} m (per-seed mean {dm:+.4}, standard error {se:.4}); downward crossings {}",
        both.len(),
        x.a,
        x.b,
        sp.main.px * 1000.0,
        main.a,
        main.b,
        x.a - main.a,
        x.down_a
    );
    (x.a, main.a, x.a - main.a, se)
}

fn stand_in_line(label: &str, out: &[SeedOut]) -> f64 {
    let tops: Vec<f32> = out.iter().flat_map(|o| o.stand.iter().copied()).collect();
    let l = mensura::stand_in_median(&tops);
    println!("  {label}: the stand-in's L_pp (B) {:.4} m over {} instants", l, tops.len());
    l
}

#[test]
#[ignore = "the measuring of EFFECTUS.md 2.5 (7): about an hour on six threads, release"]
fn measure_l0() {
    let tex = Textures::load();
    let mut stops = Stops(Vec::new());
    let floors = vec![TAU, TAU / 2.0, 2.0 * TAU, DISPLAY_FLOOR];
    println!("EFFECTUS 2.5 (7): the measuring. τ = {TAU}; threads {}; fault {:?}", threads(), imago::fault());

    // ---- 1. The default, seeds 0..1023, with the pixel halved and the engine's filter paired on 0..63.
    let d = compose_radius(0.16);
    for m in &d.emitters {
        println!("emitter {} rate {} life {:?} texture {:?} additive {} spin {:?} noise {:?}", m.name, m.rate, m.lifetime, m.texture, m.additive, m.spin_deg, m.noise.map(|n| (n.strength, n.frequency, n.speed)));
    }
    let zl = z_lo(1.0, 1.0);
    let mut sp = spec("default", &d, flame_mask(&d, None), 0..1024, 1.0, Look::from(PX0 as f32, Sampler::Nearest, zl), floors.clone());
    sp.extras = vec![Look::from((PX0 / 2.0) as f32, Sampler::Nearest, zl), Look::from(PX0 as f32, Sampler::Engine, zl)];
    sp.extras_below = 64;
    let out = run_ruled(&mut sp, &tex, &mut stops);
    println!("\n== 1. The default (radius 0.16 m), seeds 0..1023 × 64 instants (T0 1 s), p {} mm, rows from {} (z {:.4} m)", PX0 * 1000.0, sp.main.j_lo, (sp.main.j_lo as f64 + 0.5) * PX0);
    let rs = print_reading("default", &sp, &out, &mut stops);
    let (l0, l0_b) = (rs[0].a, rs[0].b);
    stops.check((l0 - l0_b).abs() <= 0.001, format!("default: |L₀(A) − L₀(B)| = {:.5} m > 0.001 m", (l0 - l0_b).abs()));
    let s = sum_main(&out, 0);
    let (ia, ib) = (s.i_a(), s.i_b());
    println!("  rows where 0.05 ≤ I_B ≤ 0.95 (and one each side): j, z_j, I_A, I_B");
    let rows: Vec<usize> = (0..ib.len()).filter(|&j| ib[j] >= 0.05 && ib[j] <= 0.95).collect();
    if let (Some(&a), Some(&b)) = (rows.first(), rows.last()) {
        for j in a.saturating_sub(1)..=(b + 1).min(ib.len() - 1) {
            println!("    {j} {:.5} {:.4} {:.4}", (j as f64 + 0.5) * PX0, ia[j], ib[j]);
        }
    }
    let seeds_l = per_seed(&out, &sp.main, 0);
    let (m, sd, lo, hi) = spread(&seeds_l);
    let se0 = sd / (seeds_l.len() as f64).sqrt();
    println!("  each seed's own L (A) over its 64 instants: mean {m:.4}, σ_s {sd:.4}, least {lo:.4}, greatest {hi:.4}; the pooled L₀'s standard error σ_s/√1024 = {se0:.5}");
    let blocks: Vec<f64> = (0..16).map(|b| read(&Sum::of(out[b * 64..(b + 1) * 64].iter().map(|o| &o.main[0])), &sp.main).a).collect();
    let (bm, bsd, blo, bhi) = spread(&blocks);
    let l0_ref = dmath::round_f64(l0 * 1000.0) / 1000.0;
    let e = blocks[0] - l0_ref;
    println!("  the sixteen blocks of 64 seeds (A): {}", blocks.iter().map(|b| format!("{b:.4}")).collect::<Vec<_>>().join(" "));
    println!("  blocks: mean {bm:.4}, SD {bsd:.5}, range {blo:.4}..{bhi:.4}; L₀ rounded {l0_ref:.3}; e = L(block 0) − {l0_ref:.3} = {e:+.5}; |e| + 3 SD = {:.5} (test 1 is final when ≤ 0.004)", e.abs() + 3.0 * bsd);
    stops.check(e.abs() + 3.0 * bsd <= 0.004, format!("default: |e| + 3 SD = {:.5} m > 0.004 m", e.abs() + 3.0 * bsd));
    let dd = 2.0 * 0.16;
    let q25 = (l0 + 1.02 * dd) / 0.23;
    let q = q25 * q25 * q25.sqrt();
    println!("  McCaffrey (J11-4), a comparison: Q_auto from L₀ by 0.23 Q^0.4 − 1.02 D (D {dd} m) = {q:.2} kW; persistent 0.08 Q^0.4 = {:.4} m, intermittent 0.20 Q^0.4 = {:.4} m", 0.08 * q25, 0.20 * q25);
    for (k, f) in floors.iter().enumerate().skip(1) {
        let qk = (rs[k].a + 1.02 * dd) / 0.23;
        println!("  at floor {f}: L {:.4} m; Q_auto {:.2} kW", rs[k].a, qk * qk * qk.sqrt());
    }
    let (_, _, shift_h, se_h) = paired("default, the pixel halved (1.25 mm)", &sp, &out, 0);
    stops.check(shift_h.abs() <= 0.0015, format!("default: the halved pixel moves L by {shift_h:+.5} m, over 0.0015 m"));
    let (_, _, shift_e, se_e) = paired("default, the engine's filter (trilinear, box mips)", &sp, &out, 1);
    let _ = (se_h, shift_e, se_e);
    stand_in_line("default, with noise", &out);

    // ---- 2. The noise off: the image at 64 seeds; the stand-in at 256 beside the exact product.
    println!("\n== 2. The noise off (every flame emitter's `noise` None after composing)");
    let mut d0 = d.clone();
    for m in d0.emitters.iter_mut() {
        m.noise = None;
    }
    let mut sp0 = spec("noise off", &d0, flame_mask(&d0, None), 0..64, 1.0, Look::from(PX0 as f32, Sampler::Nearest, zl), vec![TAU]);
    let out0 = run_ruled(&mut sp0, &tex, &mut stops);
    let r0 = print_reading("noise off (64 seeds)", &sp0, &out0, &mut stops);
    let block0 = read(&Sum::of(out[..64].iter().map(|o| &o.main[0])), &sp.main).a;
    println!("  the noise's share: block 0 with noise {block0:.4} − without {:.4} = {:+.4} m", r0[0].a, block0 - r0[0].a);
    let mut sp_pp = spec("stand-in, noise off", &d0, flame_mask(&d0, None), 0..256, 1.0, sp0.main, vec![TAU]);
    sp_pp.no_image = true;
    let out_pp = run(&sp_pp, &tex, threads());
    let l_pp = stand_in_line("the stand-in, noise off, seeds 0..255", &out_pp);
    let product_line = |label: &str, e: &Effect, only: Option<&str>, l_pp: f64, stops: &mut Stops| {
        let mask = flame_mask(e, only);
        let q4 = vicarius::quadrature(e, &mask, &tex, TAU, 4000);
        let q8 = vicarius::quadrature(e, &mask, &tex, TAU, 8000);
        let (a4, b4, p4) = q4.heights();
        let (a8, b8, p8) = q8.heights();
        let change = (p8 - p4).abs();
        println!("  {label}: z(μ = ln 2) {a8:.4} (4,000 draws {a4:.4}), z(μ = ½) {b8:.4} ({b4:.4}), the product's 50% {p8:.4} ({p4:.4}); the stand-in {l_pp:.4}; |L_pp − product| {:.4} against 0.001 + 3 × {change:.4}", (l_pp - p8).abs());
        // The agreement of 2.5 (7) 2 is the whole flame's at 256 seeds; an emitter alone at 64
        // is printed beside its product (2.5 (7) 3) and stops nothing.
        stops.check(only.is_some() || (l_pp - p8).abs() <= 0.001 + 3.0 * change, format!("{label}: the stand-in {l_pp:.4} and the product {p8:.4} disagree (EFFECTUS.md 2.5 (7) 2: the evaluator, the top rule or (6) is wrong)"));
    };
    product_line("all flame, noise off", &d0, None, l_pp, &mut stops);

    // ---- 3. Each flame emitter alone, with and without its noise (64 seeds, rows from 0).
    println!("\n== 3. Each flame emitter alone (seeds 0..63, rows from z = 0)");
    for name in ["bed", "flames", "licks"] {
        let mut pp = [f64::NAN; 2];
        for (ni, eff) in [&d, &d0].into_iter().enumerate() {
            let mut sp1 = spec(&format!("{name} alone"), eff, flame_mask(eff, Some(name)), 0..64, 1.0, Look::from(PX0 as f32, Sampler::Nearest, 0.0), vec![TAU]);
            let o = run_ruled(&mut sp1, &tex, &mut stops);
            let label = format!("{name} alone, noise {}", if ni == 0 { "on" } else { "off" });
            print_reading(&label, &sp1, &o, &mut stops);
            pp[ni] = stand_in_line(&label, &o);
        }
        product_line(&format!("{name} alone, noise off (stand-in at 64 seeds)"), &d0, Some(name), pp[1], &mut stops);
    }

    // ---- 4. The radii, seeds 0..255; the engine's filter paired on 0..63 (and the pixel halved at 1.6).
    println!("\n== 4. The radii (height 1), seeds 0..255 × 64 instants, p 2.5 mm × s^0.8");
    let mut rho_rows = Vec::new();
    for r in [0.4, 0.6, 1.0, 1.6, 3.0, 5.0] {
        let e = compose_radius(r);
        let (s, s08) = law(r);
        let px = (PX0 * s08) as f32;
        let zl = z_lo(s08, 1.0);
        let mut spr = spec(&format!("radius {r}"), &e, flame_mask(&e, None), 0..256, t0_of(&e), Look::from(px, Sampler::Nearest, zl), vec![TAU, TAU / 2.0, 2.0 * TAU]);
        spr.extras = vec![Look::from(px, Sampler::Engine, zl)];
        if r == 1.6 {
            spr.extras.push(Look::from(px / 2.0, Sampler::Nearest, zl));
        }
        spr.extras_below = 64;
        let o = run_ruled(&mut spr, &tex, &mut stops);
        let names: Vec<&str> = e.emitters.iter().map(|m| m.name.as_str()).collect();
        println!("radius {r} m (s {s:.4}, s^0.8 {s08:.4}, p {:.2} mm, T0 {:.3} s, rows from {}; emitters {names:?})", px * 1000.0, spr.t0, spr.main.j_lo);
        let rs = print_reading(&format!("radius {r}"), &spr, &o, &mut stops);
        let ls = per_seed(&o, &spr.main, 0);
        let (m, sd, lo, hi) = spread(&ls);
        let se = sd / (ls.len() as f64).sqrt();
        let rho = rs[0].a / (l0_ref * s08);
        let rho_se = se / (l0_ref * s08);
        println!("  each seed's L (A): mean {m:.4}, σ_s {sd:.4}, least {lo:.4}, greatest {hi:.4}; standard error {se:.5}; ρ = L / ({l0_ref:.3} × s^0.8) = {rho:.4} ± {rho_se:.4}");
        paired(&format!("radius {r}, the engine's filter"), &spr, &o, 0);
        if r == 1.6 {
            let (_, _, sh, _) = paired("radius 1.6, the pixel halved", &spr, &o, 1);
            stops.check(sh.abs() <= 0.0015 * s08, format!("radius 1.6: the halved pixel moves L by {sh:+.5} m, over 0.0015 × s^0.8 = {:.5}", 0.0015 * s08));
        }
        stand_in_line(&format!("radius {r}"), &o);
        if r == 0.4 {
            stops.check((rho - 1.0).abs() <= 0.01 + 3.0 * rho_se, format!("radius 0.4: ρ = {rho:.4}, |ρ − 1| over 0.01 + 3 × {rho_se:.4}"));
        }
        rho_rows.push((r, s, rs[0].a, rs[0].b, rho, rho_se));
    }

    // ---- 5. The aliases as composed (seeds 0..63).
    println!("\n== 5. The aliases as composed (seeds 0..63)");
    for (alias, radius, height) in [("torch", 0.08, 1.2), ("campfire", 0.35, 1.0), ("bonfire", 1.6, 1.0)] {
        let e = compose_word(alias, None, None).expect("alias").effect;
        if alias != "torch" {
            let bare = compose_radius(radius);
            let same = FLAME.iter().all(|n| e.emitters.iter().find(|m| m.name == *n) == bare.emitters.iter().find(|m| m.name == *n));
            println!("  {alias}: its flame emitters the same numbers as fire at radius {radius}: {same}");
        }
        let (s, s08) = law(radius);
        let px = (PX0 * s08) as f32;
        let mut spa = spec(alias, &e, flame_mask(&e, None), 0..64, t0_of(&e), Look::from(px, Sampler::Nearest, z_lo(s08, height)), vec![TAU, TAU / 2.0, 2.0 * TAU]);
        let o = run_ruled(&mut spa, &tex, &mut stops);
        let names: Vec<&str> = e.emitters.iter().map(|m| m.name.as_str()).collect();
        println!("{alias} (radius {radius}, height {height}, s {s:.4}, p {:.2} mm, T0 {:.3} s; emitters {names:?}, drawn {:?})", px * 1000.0, spa.t0, FLAME);
        let rs = print_reading(alias, &spa, &o, &mut stops);
        println!("  ratio to {l0_ref:.3} × s^0.8 × height: {:.4}", rs[0].a / (l0_ref * s08 * height));
        stand_in_line(alias, &o);
    }

    // ---- 6. The seeded faults, forecast on the image (block 0, T0 1 s).
    println!("\n== 6. The seeded faults on the composed tongues (forecasts; block 0, seeds 0..63)");
    type Change = fn(&mut specula_scintilla::effect::Emitter);
    let changes: [(&str, Change); 5] = [
        ("speed × 1.1", |m| m.speed = [m.speed[0] * 1.1, m.speed[1] * 1.1]),
        ("emissive × 1.15", |m| m.emissive *= 1.15),
        ("lifetime × 1.05", |m| m.lifetime = [m.lifetime[0] * 1.05, m.lifetime[1] * 1.05]),
        ("size × 1.1", |m| {
            for k in m.size.keys.iter_mut() {
                k[1] *= 1.1;
            }
        }),
        ("gravity × 1.5", |m| m.gravity[1] *= 1.5),
    ];
    for (name, change) in changes {
        let mut es = d.clone();
        for m in es.emitters.iter_mut().filter(|m| m.name == "flames") {
            change(m);
        }
        let mut sps = spec(name, &es, flame_mask(&es, None), 0..64, 1.0, Look::from(PX0 as f32, Sampler::Nearest, zl), vec![TAU]);
        sps.stand_in = None;
        let o = run_ruled(&mut sps, &tex, &mut stops);
        let r = read(&sum_main(&o, 0), &sps.main);
        let shift = r.a - block0;
        println!("  tongues' {name}: L {:.4}, shift {shift:+.4} m; |e + shift| = {:.4} {} 0.004 (downward crossings {})", r.a, (e + shift).abs(), if (e + shift).abs() > 0.004 { ">" } else { "≤" }, r.down_a);
    }

    // ---- What L-2 would write (measured, not written anywhere by L-1).
    println!("\n== Values L-2 would write");
    println!("  fire.law.flame_length_ref = {l0_ref:.3} m (L₀ (A) {l0:.5}); a (τ/2) {:.3} m, b (2τ) {:.3} m", rs[1].a, rs[2].a);
    for (r, s, a, b, rho, se) in &rho_rows {
        let written = if *r == 0.4 && (rho - 1.0).abs() <= 0.01 + 3.0 * se { "1 (exactly)".to_string() } else { format!("{rho:.3}") };
        println!("  radius {r}: s {s:.4}, L (A) {a:.4}, L (B) {b:.4}, ρ {rho:.4} ± {se:.4} → written {written}");
    }
    println!("\nSTOPS: {}", if stops.0.is_empty() { "none".to_string() } else { stops.0.join("; ") });
}
