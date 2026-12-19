//! Parallel-transport Bishop frames and watertight 3D lofting for [`ProfileSpine`].
//!
//! Frenet-Serret frames flip 180 degrees at inflection points and vanish on straight segments.
//! A **Bishop (rotation-minimizing) parallel-transport frame** `(tangent, u, v)` propagates cleanly
//! along any 3D polyline — horizontal quadruped spines, S-curved necks, angled limbs, sword
//! blades, or twisted branches — with zero sudden twist.

use core::f64::consts::TAU;

use specula_core::dmath;

use super::ProfileSpine;
use crate::shape::{Rgba, Shape, TAG_FACE};

/// Right-handed orthonormal cross-section frame along a 3D spine.
///
/// - `tangent`: unit direction along the spine (`+s`).
/// - `u`: primary cross-section axis (`theta = 0` in [`super::HarmonicProfile`]).
/// - `v`: secondary cross-section axis (`theta = pi/2`, with `u x v = tangent`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BishopFrame {
    pub pos: [f64; 3],
    pub tangent: [f64; 3],
    pub u: [f64; 3],
    pub v: [f64; 3],
    /// Cumulative normalized arc-length `s in [0, 1]`.
    pub s: f64,
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn scale(a: [f64; 3], k: f64) -> [f64; 3] {
    [a[0] * k, a[1] * k, a[2] * k]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn len(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}

fn normalize(a: [f64; 3]) -> Option<[f64; 3]> {
    let l = len(a);
    if l <= 1e-12 || !l.is_finite() { None } else { Some(scale(a, 1.0 / l)) }
}

/// Computes a twist-minimizing orthonormal [`BishopFrame`] at every vertex of `chain`.
///
/// `u_hint` seeds the initial `u` axis at `chain[0]` (projected perpendicular to the initial
/// tangent; falls back automatically if parallel to the tangent). Returns `(frames, total_length)`.
pub fn bishop_frames(chain: &[[f64; 3]], u_hint: [f64; 3]) -> Result<(Vec<BishopFrame>, f64), String> {
    if chain.len() < 2 {
        return Err("bishop_frames requires at least 2 points".to_owned());
    }
    let mut cum = Vec::with_capacity(chain.len());
    cum.push(0.0);
    for i in 1..chain.len() {
        let d = len(sub(chain[i], chain[i - 1]));
        cum.push(cum[i - 1] + d);
    }
    let total = *cum.last().unwrap_or(&0.0);
    if total <= 1e-9 || !total.is_finite() {
        return Err("bishop_frames chain has zero length".to_owned());
    }

    // Compute smooth per-vertex tangents.
    let n = chain.len();
    let mut tangents = Vec::with_capacity(n);
    for i in 0..n {
        let raw = if i == 0 {
            sub(chain[1], chain[0])
        } else if i == n - 1 {
            sub(chain[n - 1], chain[n - 2])
        } else {
            let t0 = normalize(sub(chain[i], chain[i - 1])).unwrap_or([0.0, 1.0, 0.0]);
            let t1 = normalize(sub(chain[i + 1], chain[i])).unwrap_or(t0);
            add(t0, t1)
        };
        let t = normalize(raw)
            .or_else(|| if i > 0 { Some(tangents[i - 1]) } else { None })
            .ok_or_else(|| format!("degenerate tangent at chain vertex {i}"))?;
        tangents.push(t);
    }

    // Seed initial `u` orthogonal to `tangents[0]`.
    let t0 = tangents[0];
    let proj_hint = sub(u_hint, scale(t0, dot(u_hint, t0)));
    let u0 = normalize(proj_hint)
        .or_else(|| {
            let fallback = if t0[0].abs() < 0.8 { [1.0, 0.0, 0.0] } else { [0.0, 0.0, 1.0] };
            normalize(sub(fallback, scale(t0, dot(fallback, t0))))
        })
        .ok_or_else(|| "could not construct initial Bishop frame".to_owned())?;
    let v0 = normalize(cross(t0, u0)).ok_or_else(|| "degenerate initial cross product".to_owned())?;

    let mut frames = Vec::with_capacity(n);
    frames.push(BishopFrame { pos: chain[0], tangent: t0, u: u0, v: v0, s: 0.0 });

    // Parallel transport along the polyline by minimal-angle rotation from t_{i-1} to t_i.
    for i in 1..n {
        let prev = frames[i - 1];
        let ti = tangents[i];
        let axis = cross(prev.tangent, ti);
        let sin_a = len(axis);
        let cos_a = dot(prev.tangent, ti).clamp(-1.0, 1.0);
        let mut ui = if sin_a > 1e-10 {
            let k = scale(axis, 1.0 / sin_a);
            // Rodrigues' rotation formula: u' = u cos a + (k x u) sin a + k (k . u) (1 - cos a)
            let kxu = cross(k, prev.u);
            let kdu = dot(k, prev.u);
            add(add(scale(prev.u, cos_a), scale(kxu, sin_a)), scale(k, kdu * (1.0 - cos_a)))
        } else {
            prev.u
        };
        // Re-orthonormalize strictly against numerical drift.
        ui = normalize(sub(ui, scale(ti, dot(ui, ti)))).unwrap_or(prev.u);
        let vi = normalize(cross(ti, ui)).unwrap_or(prev.v);
        frames.push(BishopFrame {
            pos: chain[i],
            tangent: ti,
            u: ui,
            v: vi,
            s: cum[i] / total,
        });
    }
    Ok((frames, total))
}

/// Samples a [`BishopFrame`] at arbitrary normalized arc-length `s in [0, 1]` along `frames`.
pub fn sample_frame(frames: &[BishopFrame], s: f64) -> BishopFrame {
    let n = frames.len();
    if n == 1 || s <= frames[0].s {
        return frames[0];
    }
    if s >= frames[n - 1].s {
        return frames[n - 1];
    }
    let seg = frames.partition_point(|f| f.s <= s).saturating_sub(1).min(n - 2);
    let a = frames[seg];
    let b = frames[seg + 1];
    let span = (b.s - a.s).max(1e-12);
    let t = ((s - a.s) / span).clamp(0.0, 1.0);
    let pos = add(scale(a.pos, 1.0 - t), scale(b.pos, t));
    let tangent = normalize(add(scale(a.tangent, 1.0 - t), scale(b.tangent, t))).unwrap_or(a.tangent);
    let u_raw = add(scale(a.u, 1.0 - t), scale(b.u, t));
    let u = normalize(sub(u_raw, scale(tangent, dot(u_raw, tangent)))).unwrap_or(a.u);
    let v = normalize(cross(tangent, u)).unwrap_or(a.v);
    BishopFrame { pos, tangent, u, v, s }
}

/// Lofts a [`ProfileSpine`] along any 3D polyline `chain` into a watertight, CCW-outward [`Shape`].
///
/// - `u_hint` defines the `theta = 0` orientation (e.g. `[0, 0, 1]` forward on a vertical human
///   trunk, or `[0, 1, 0]` dorsal-up on a horizontal quadruped spine).
/// - `rings >= 2` stations along `s in [0, 1]`, `ring_segs >= 6` vertices per ring.
pub fn loft_spine(
    spine: &ProfileSpine,
    chain: &[[f64; 3]],
    u_hint: [f64; 3],
    rings: usize,
    ring_segs: usize,
    color: Rgba,
) -> Result<Shape, String> {
    spine.validate()?;
    if rings < 2 || ring_segs < 6 {
        return Err("loft_spine requires rings >= 2 and ring_segs >= 6".to_owned());
    }
    let (frames, total_len) = bishop_frames(chain, u_hint)?;
    let mut shape = Shape::default();
    let mut ring_starts = Vec::with_capacity(rings);
    let mut ring_centers = Vec::with_capacity(rings);

    for r in 0..rings {
        let s = (r as f64) / ((rings - 1) as f64);
        let st = spine.sample(s);
        let fr = sample_frame(&frames, s);
        let center = add(
            fr.pos,
            add(scale(fr.u, st.off_u * total_len), scale(fr.v, st.off_v * total_len)),
        );
        let hu = (st.half_u * total_len).max(1e-5);
        let hv = (st.half_v * total_len).max(1e-5);
        let start = shape.positions.len() as u32;
        ring_starts.push(start);
        ring_centers.push(center);

        for j in 0..ring_segs {
            let th = TAU * (j as f64) / (ring_segs as f64);
            let rho = st.profile.eval_clamped(th);
            let (sin_t, cos_t) = dmath::sin_cos_f64(th);
            let pt = add(
                center,
                add(scale(fr.u, hu * rho * cos_t), scale(fr.v, hv * rho * sin_t)),
            );
            shape.positions.push([pt[0] as f32, pt[1] as f32, pt[2] as f32]);
            shape.colors.push(color);
        }
    }

    // Side quads: frame `(u, v, tangent)` is right-handed (`u x v = tangent`), so as `theta`
    // advances from `+u` toward `+v`, moving `(a0 -> a1 -> b1)` produces outward CCW normals!
    for r in 0..(rings - 1) {
        let r0 = ring_starts[r];
        let r1 = ring_starts[r + 1];
        for j in 0..ring_segs {
            let jn = (j + 1) % ring_segs;
            let a0 = r0 + j as u32;
            let a1 = r0 + jn as u32;
            let b0 = r1 + j as u32;
            let b1 = r1 + jn as u32;
            shape.tris.push([a0, a1, b1]);
            shape.tags.push(TAG_FACE);
            shape.tris.push([a0, b1, b0]);
            shape.tags.push(TAG_FACE);
        }
    }

    // Start cap (normal along -tangent -> reversed winding).
    let cap_start = shape.positions.len() as u32;
    let c0 = ring_centers[0];
    shape.positions.push([c0[0] as f32, c0[1] as f32, c0[2] as f32]);
    shape.colors.push(color);
    let r0 = ring_starts[0];
    for j in 0..ring_segs {
        let jn = (j + 1) % ring_segs;
        shape.tris.push([cap_start, r0 + jn as u32, r0 + j as u32]);
        shape.tags.push(TAG_FACE);
    }

    // End cap (normal along +tangent -> forward winding).
    let cap_end = shape.positions.len() as u32;
    let c1 = ring_centers[rings - 1];
    shape.positions.push([c1[0] as f32, c1[1] as f32, c1[2] as f32]);
    shape.colors.push(color);
    let r1 = ring_starts[rings - 1];
    for j in 0..ring_segs {
        let jn = (j + 1) % ring_segs;
        shape.tris.push([cap_end, r1 + j as u32, r1 + jn as u32]);
        shape.tags.push(TAG_FACE);
    }

    Ok(shape)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nervus;
    use crate::vestigium::{HarmonicProfile, ProfileSpine, SpineStation};

    #[test]
    fn harmonic_profile_reconstructs_symmetric_and_asymmetric_loops_sub_mm() {
        let n = 144;
        // Anatomical-style symmetric cross-section: flat back, pectoral/chest fullness, waist indent.
        let mut rho_sym = Vec::with_capacity(n);
        for j in 0..n {
            let th = TAU * (j as f64) / (n as f64);
            let (_, c1) = dmath::sin_cos_f64(th);
            let (_, c2) = dmath::sin_cos_f64(2.0 * th);
            let (_, c3) = dmath::sin_cos_f64(3.0 * th);
            let (_, c4) = dmath::sin_cos_f64(4.0 * th);
            rho_sym.push(1.0 + 0.08 * c1 + 0.06 * c2 - 0.04 * c3 - 0.05 * c4);
        }
        let (prof, err) = HarmonicProfile::fit_polar(&rho_sym, 6, true);
        assert!(err.rms < 1e-12, "exact band-limited symmetric fit failed: rms={}", err.rms);
        assert!(err.energy_ratio > 0.999_999);
        assert!(prof.symmetric);
        // Verify exact analytical derivative against central finite difference.
        let th = 0.73;
        let eps = 1e-6;
        let fd = (prof.eval(th + eps) - prof.eval(th - eps)) / (2.0 * eps);
        let analytic = prof.eval_deriv(th);
        assert!((fd - analytic).abs() < 1e-7, "fd={fd} analytic={analytic}");

        // Asymmetric limb/tendon cross-section with sine terms.
        let mut rho_asym = Vec::with_capacity(n);
        for j in 0..n {
            let th = TAU * (j as f64) / (n as f64);
            let (s1, c1) = dmath::sin_cos_f64(th);
            let (s2, c2) = dmath::sin_cos_f64(2.0 * th);
            rho_asym.push(1.0 + 0.07 * c1 - 0.05 * s1 + 0.04 * c2 + 0.06 * s2);
        }
        let (prof_a, err_a) = HarmonicProfile::fit_polar(&rho_asym, 4, false);
        assert!(err_a.rms < 1e-12, "exact full fit failed: rms={}", err_a.rms);
        let fd_a = (prof_a.eval(th + eps) - prof_a.eval(th - eps)) / (2.0 * eps);
        assert!((fd_a - prof_a.eval_deriv(th)).abs() < 1e-7);
    }

    #[test]
    fn monotone_spine_has_zero_overshoot_and_roundtrips_json() {
        let p_lo = HarmonicProfile::from_symmetric(&[1.0, 0.05, -0.04]).unwrap();
        let p_hi = HarmonicProfile::from_symmetric(&[1.0, -0.06, 0.08]).unwrap();
        let spine = ProfileSpine {
            name: "test_ribcage".to_owned(),
            symmetric: true,
            order: 2,
            landmarks: vec![("withers".to_owned(), 0.7)],
            stations: vec![
                SpineStation { s: 0.0, off_u: 0.0, off_v: 0.0, half_u: 0.10, half_v: 0.10, profile: p_lo.clone() },
                SpineStation { s: 0.4, off_u: 0.0, off_v: 0.0, half_u: 0.10, half_v: 0.10, profile: p_lo.clone() },
                SpineStation { s: 0.7, off_u: 0.02, off_v: 0.0, half_u: 0.22, half_v: 0.18, profile: p_hi.clone() },
                SpineStation { s: 1.0, off_u: 0.02, off_v: 0.0, half_u: 0.22, half_v: 0.18, profile: p_hi.clone() },
            ],
        };
        // Flat plateau must not overshoot/undershoot.
        for i in 0..=40 {
            let s = i as f64 / 40.0;
            let st = spine.sample(s);
            assert!(st.half_u >= 0.10 - 1e-12 && st.half_u <= 0.22 + 1e-12, "overshoot at s={s}: {}", st.half_u);
        }
        let json = spine.to_json();
        let back = ProfileSpine::from_json(&json).unwrap();
        assert_eq!(spine, back);
    }

    #[test]
    fn loft_spine_curved_3d_chain_is_watertight_with_positive_volume() {
        let prof = HarmonicProfile::from_symmetric(&[1.0, 0.08, -0.06, 0.03]).unwrap();
        let spine = ProfileSpine {
            name: "curved_neck".to_owned(),
            symmetric: true,
            order: 3,
            landmarks: Vec::new(),
            stations: vec![
                SpineStation { s: 0.0, off_u: 0.0, off_v: 0.0, half_u: 0.18, half_v: 0.14, profile: prof.clone() },
                SpineStation { s: 0.5, off_u: 0.01, off_v: 0.0, half_u: 0.14, half_v: 0.11, profile: prof.clone() },
                SpineStation { s: 1.0, off_u: 0.0, off_v: 0.0, half_u: 0.10, half_v: 0.09, profile: prof },
            ],
        };
        let chain = [
            [0.0, 0.0, 0.0],
            [0.0, 0.35, 0.18],
            [0.0, 0.72, 0.42],
            [0.0, 1.0, 0.75],
        ];
        let shape = loft_spine(&spine, &chain, [0.0, 1.0, 0.0], 16, 24, [0.7, 0.65, 0.6, 1.0]).unwrap();
        let mesh = shape.finalize(30.0, "default");
        assert_eq!(mesh.open_edge_count(), 0, "traced loft must be strictly watertight");
        let vol = nervus::volume(&mesh).expect("watertight loft must have measurable volume");
        assert!(vol.value() > 0.0, "loft winding must be CCW outward, got volume {}", vol.value());
    }
}
