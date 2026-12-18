//! The two fits of C.2: the eyeball's sphere (step 8) and the pose (step 6).

use super::super::Refused;
use super::textura::{dist, sub, V3};

/// Solves the 4 × 4 system `a x = b` by Gaussian elimination with partial pivoting.
fn solve4(mut a: [[f64; 4]; 4], mut b: [f64; 4]) -> Option<[f64; 4]> {
    for c in 0..4 {
        let p = (c..4).max_by(|&i, &j| a[i][c].abs().total_cmp(&a[j][c].abs()))?;
        if a[p][c].abs() < 1e-300 {
            return None;
        }
        a.swap(c, p);
        b.swap(c, p);
        for r in c + 1..4 {
            let f = a[r][c] / a[c][c];
            for k in c..4 {
                a[r][k] -= f * a[c][k];
            }
            b[r] -= f * b[c];
        }
    }
    let mut x = [0.0; 4];
    for c in (0..4).rev() {
        let s: f64 = (c + 1..4).map(|k| a[c][k] * x[k]).sum();
        x[c] = (b[c] - s) / a[c][c];
    }
    Some(x)
}

/// A sphere: its centre and radius, its greatest miss over the points fitted, and their count.
#[derive(Clone, Copy, Debug)]
pub struct Sphere {
    pub centre: V3,
    pub radius: f64,
    pub worst: f64,
    pub rms: f64,
    pub count: usize,
}

/// The sphere by least squares on the distances: first the algebraic fit
/// (`|p|^2 + D x + E y + F z + G = 0`, linear), then Gauss and Newton's steps on
/// `sum (|p - c| - r)^2` until a step moves the centre less than 1e-15 m (at most 100).
pub fn sphere(pts: &[V3]) -> Option<Sphere> {
    if pts.len() < 4 {
        return None;
    }
    // Centred on the points' mean, for conditioning.
    let n = pts.len() as f64;
    let m = pts.iter().fold([0.0; 3], |s, p| [s[0] + p[0] / n, s[1] + p[1] / n, s[2] + p[2] / n]);
    let mut ata = [[0.0; 4]; 4];
    let mut atb = [0.0; 4];
    for p in pts {
        let q = sub(*p, m);
        let row = [q[0], q[1], q[2], 1.0];
        let rhs = -(q[0] * q[0] + q[1] * q[1] + q[2] * q[2]);
        for i in 0..4 {
            for j in 0..4 {
                ata[i][j] += row[i] * row[j];
            }
            atb[i] += row[i] * rhs;
        }
    }
    let x = solve4(ata, atb)?;
    let mut c = [-x[0] / 2.0, -x[1] / 2.0, -x[2] / 2.0];
    let mut r = (c[0] * c[0] + c[1] * c[1] + c[2] * c[2] - x[3]).max(0.0).sqrt();
    for _ in 0..100 {
        let mut jtj = [[0.0; 4]; 4];
        let mut jtr = [0.0; 4];
        for p in pts {
            let q = sub(*p, m);
            let d = dist(q, c);
            if d == 0.0 {
                continue;
            }
            let res = d - r;
            let row = [(c[0] - q[0]) / d, (c[1] - q[1]) / d, (c[2] - q[2]) / d, -1.0];
            for i in 0..4 {
                for j in 0..4 {
                    jtj[i][j] += row[i] * row[j];
                }
                jtr[i] -= row[i] * res;
            }
        }
        let Some(s) = solve4(jtj, jtr) else { break };
        c = [c[0] + s[0], c[1] + s[1], c[2] + s[2]];
        r += s[3];
        if (s[0] * s[0] + s[1] * s[1] + s[2] * s[2]).sqrt() < 1e-15 {
            break;
        }
    }
    let centre = [c[0] + m[0], c[1] + m[1], c[2] + m[2]];
    let miss: Vec<f64> = pts.iter().map(|p| (dist(*p, centre) - r).abs()).collect();
    let worst = miss.iter().copied().fold(0.0, f64::max);
    let rms = (miss.iter().map(|d| d * d).sum::<f64>() / n).sqrt();
    Some(Sphere { centre, radius: r, worst, rms, count: pts.len() })
}

/// The pose's limit (C.2 step 6, ESTIMATE): a turn of more than this many degrees stops the run.
pub const POSE_LIMIT_DEG: f64 = 6.0;

/// The pose: the turn about +X (degrees; positive turns +Y toward +Z, the top of the head
/// forward), the scale and the shift that best lay `from` on `to` in the side view, and the
/// root-mean-square miss after it.
#[derive(Clone, Copy, Debug)]
pub struct Pose {
    pub deg: f64,
    pub scale: f64,
    // Staged for 10a3 sheets/tables.
    #[allow(dead_code)]
    pub shift: [f64; 2],
    pub rms: f64,
}

/// The least-squares turn, shift and one scale (a similarity in the side view, `(y, z)`) that lay
/// the points `from` on `to` (each `(y, z)`, paired by place). Refused past [`POSE_LIMIT_DEG`].
pub fn pose(from: &[[f64; 2]], to: &[[f64; 2]]) -> Result<Pose, Refused> {
    let n = from.len().min(to.len());
    if n < 2 || from.len() != to.len() {
        return Err(Refused::new("pose_needs_points", format!("the pose needs two pairs of points or more, paired one to one; it was given {} and {}", from.len(), to.len()), &[("from", from.len() as f64), ("to", to.len() as f64)]));
    }
    let nf = n as f64;
    let ma = from.iter().fold([0.0; 2], |s, p| [s[0] + p[0] / nf, s[1] + p[1] / nf]);
    let mb = to.iter().fold([0.0; 2], |s, p| [s[0] + p[0] / nf, s[1] + p[1] / nf]);
    // With a = from - its mean and b = to - its mean, as complex numbers y + i z, the best turn
    // is the argument of sum(conj(a) b), the scale its modulus over sum |a|^2.
    let (mut re, mut im, mut aa) = (0.0, 0.0, 0.0);
    for (p, q) in from.iter().zip(to) {
        let a = [p[0] - ma[0], p[1] - ma[1]];
        let b = [q[0] - mb[0], q[1] - mb[1]];
        re += a[0] * b[0] + a[1] * b[1];
        im += a[0] * b[1] - a[1] * b[0];
        aa += a[0] * a[0] + a[1] * a[1];
    }
    let th = im.atan2(re);
    let s = re.hypot(im) / aa;
    let (sn, cs) = th.sin_cos();
    let turn = |p: [f64; 2]| [s * (cs * p[0] - sn * p[1]), s * (sn * p[0] + cs * p[1])];
    let tm = turn(ma);
    let shift = [mb[0] - tm[0], mb[1] - tm[1]];
    let rms = (from.iter().zip(to).map(|(p, q)| {
        let t = turn(*p);
        (t[0] + shift[0] - q[0]).powi(2) + (t[1] + shift[1] - q[1]).powi(2)
    }).sum::<f64>() / nf).sqrt();
    let deg = th.to_degrees();
    if deg.abs() > POSE_LIMIT_DEG {
        return Err(Refused::new(
            "pose_past_its_limit",
            format!("the reference is turned {deg:.3} deg from ours in the side view; past {POSE_LIMIT_DEG} deg (ESTIMATE) the run stops"),
            &[("deg", deg), ("limit_deg", POSE_LIMIT_DEG)],
        ));
    }
    Ok(Pose { deg, scale: s, shift, rms })
}

/// `p` turned about the line through `pivot` along +X by `deg` (positive turns +Y toward +Z).
pub fn turn_about_x(p: V3, pivot: V3, deg: f64) -> V3 {
    let (sn, cs) = deg.to_radians().sin_cos();
    let (y, z) = (p[1] - pivot[1], p[2] - pivot[2]);
    [p[0], pivot[1] + cs * y - sn * z, pivot[2] + sn * y + cs * z]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sphere_is_fitted_to_a_made_cap_to_a_nanometre() {
        let (c, r) = ([0.031, 1.62, 0.084], 0.0121);
        let mut pts = Vec::new();
        // A cap of 70 degrees about +Z, unevenly sampled.
        for i in 0..40 {
            for j in 0..12 {
                let pol = (f64::from(i) + 0.3) / 40.0 * 70f64.to_radians();
                let az = f64::from(j) / 12.0 * std::f64::consts::TAU + f64::from(i) * 0.1;
                pts.push([c[0] + r * pol.sin() * az.cos(), c[1] + r * pol.sin() * az.sin(), c[2] + r * pol.cos()]);
            }
        }
        let s = sphere(&pts).unwrap();
        assert!((s.radius - r).abs() < 1e-9, "radius {}", s.radius);
        assert!(dist(s.centre, c) < 1e-9, "{:?}", s.centre);
        assert!(s.worst < 1e-9);
        assert_eq!(s.count, 480);
    }

    #[test]
    fn the_pose_is_recovered_at_three_degrees_and_refused_at_eight() {
        let ours: Vec<[f64; 2]> = vec![[1.70, 0.10], [1.68, 0.12], [1.65, 0.125], [1.63, 0.105], [1.61, 0.11], [1.59, 0.09], [1.57, 0.095]];
        for (deg, ok) in [(3.0, true), (-3.0, true), (8.0, false)] {
            // The reference: ours turned by -deg, scaled by 0.93 and moved; the fit must turn it
            // back by +deg.
            let (sn, cs) = (-f64::to_radians(deg)).sin_cos();
            let refr: Vec<[f64; 2]> = ours.iter().map(|p| [0.93 * (cs * p[0] - sn * p[1]) + 0.2, 0.93 * (sn * p[0] + cs * p[1]) - 0.05]).collect();
            match pose(&refr, &ours) {
                Ok(p) => {
                    assert!(ok, "{deg} should be refused");
                    assert!((p.deg - deg).abs() < 1e-9, "{} against {deg}", p.deg);
                    assert!((p.scale - 1.0 / 0.93).abs() < 1e-9 && p.rms < 1e-12);
                }
                Err(e) => {
                    assert!(!ok, "{deg}: {e}");
                    assert_eq!(e.code, "pose_past_its_limit");
                }
            }
        }
        // The turn about the axis: +Y toward +Z.
        let t = turn_about_x([0.5, 1.0, 0.0], [0.0; 3], 90.0);
        assert!(dist(t, [0.5, 0.0, 1.0]) < 1e-15);
    }
}
