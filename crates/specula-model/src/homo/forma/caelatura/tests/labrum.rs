//! The seam's probe (FORM_MEND_RELIEF, the lead's rulings 7, 8 and 11a): the lip at the leg's
//! root, measured across the seam. For each of the twelve places of the leg's first ring the
//! surface is cut by the half-plane through the thigh's axis (the hip's joint to the knee's) and
//! that place, and the distance from the axis is read every 2 mm from 12 cm above the seam to
//! 12 cm below. The lip's height at a place is the largest departure, within 3 cm of the seam, of
//! that profile from a cubic fitted to it outside those 3 cm; its width, how far either side of
//! that largest departure the departure stays above half of it. Printed with `--nocapture`, with
//! the cage's own rings beside it (rows 2, 1 and 0 of the trunk and the thigh's first two rings).

use super::*;

/// Samples each side of the seam, 2 mm apart (12 cm).
const HALF_SAMPLES: i32 = 60;
const STEP_M: f64 = 0.002;
/// The cubic is fitted outside this distance from the seam, and the lip read inside it.
const NEAR_M: f64 = 0.030;

/// The body's triangles, split as the drawn mesh splits its quads (the shorter diagonal).
fn triangles(mesh: &BodyQuadMesh) -> Vec<[usize; 3]> {
    let mut tris = Vec::with_capacity(mesh.quads.len() * 2);
    for &[a, b, c, d] in &mesh.quads {
        let p = |i: usize| mesh.verts[i].pos;
        let dac = dot(sub(p(a), p(c)), sub(p(a), p(c)));
        let dbd = dot(sub(p(b), p(d)), sub(p(b), p(d)));
        if dac <= dbd {
            tris.push([a, b, c]);
            tris.push([a, c, d]);
        } else {
            tris.push([a, b, d]);
            tris.push([b, c, d]);
        }
    }
    tris
}

/// The nearest hit of the ray `o + t dir` (`t > 0`) on the triangles (Moller and Trumbore 1997).
fn first_hit(o: D3, dir: D3, pos: &[D3], tris: &[[usize; 3]]) -> Option<(f64, D3)> {
    let mut best: Option<(f64, D3)> = None;
    for &[a, b, c] in tris {
        let (pa, pb, pc) = (pos[a], pos[b], pos[c]);
        let (e1, e2) = (sub(pb, pa), sub(pc, pa));
        let h = cross(dir, e2);
        let det = dot(e1, h);
        if det.abs() < 1e-14 {
            continue;
        }
        let f = 1.0 / det;
        let s = sub(o, pa);
        let u = f * dot(s, h);
        if !(-1e-12..=1.0 + 1e-12).contains(&u) {
            continue;
        }
        let q = cross(s, e1);
        let v = f * dot(dir, q);
        if v < -1e-12 || u + v > 1.0 + 1e-12 {
            continue;
        }
        let t = f * dot(e2, q);
        if t > 1e-7 && best.is_none_or(|(bt, _)| t < bt) {
            best = Some((t, add(o, scale(dir, t))));
        }
    }
    best
}

/// A least-squares cubic through `(x, y)`, its coefficients from the constant up.
fn cubic_fit(xs: &[f64], ys: &[f64]) -> [f64; 4] {
    let mut m = [[0.0f64; 5]; 4];
    for (&x, &y) in xs.iter().zip(ys) {
        let pw = [1.0, x, x * x, x * x * x];
        for i in 0..4 {
            for j in 0..4 {
                m[i][j] += pw[i] * pw[j];
            }
            m[i][4] += pw[i] * y;
        }
    }
    // Gauss-Jordan with partial pivoting.
    for col in 0..4 {
        let piv = (col..4).max_by(|&a, &b| m[a][col].abs().total_cmp(&m[b][col].abs())).unwrap_or(col);
        m.swap(col, piv);
        let d = m[col][col];
        if d.abs() < 1e-300 {
            continue;
        }
        for v in m[col][col..5].iter_mut() {
            *v /= d;
        }
        for r in 0..4 {
            if r != col {
                let f = m[r][col];
                for j in col..5 {
                    m[r][j] -= f * m[col][j];
                }
            }
        }
    }
    [m[0][4], m[1][4], m[2][4], m[3][4]]
}

/// One place's reading.
#[derive(Clone, Copy, Debug)]
pub(super) struct Lip {
    /// The largest departure from the cubic within 3 cm of the seam, mm (absolute).
    pub(super) height_mm: f64,
    /// The ridge's (outward) and the groove's (inward) largest departures, mm, and where each
    /// lies (mm along the axis from the seam, + toward the knee).
    pub(super) ridge_mm: f64,
    pub(super) ridge_at_mm: f64,
    pub(super) groove_mm: f64,
    pub(super) groove_at_mm: f64,
    /// The extent over which the departure stays above half the height, mm.
    pub(super) width_mm: f64,
    /// Samples lost (the ray met nothing, or met the other half's surface first).
    pub(super) lost: usize,
}

/// The axis-distance profile at one place and its lip.
fn read_place(pos: &[D3], tris: &[[usize; 3]], hip: D3, axis: D3, place: D3) -> (Vec<Option<f64>>, Lip) {
    let s0 = dot(sub(place, hip), axis);
    let u = unit(sub(sub(place, hip), scale(axis, s0)));
    let mut prof = Vec::with_capacity((2 * HALF_SAMPLES + 1) as usize);
    for j in -HALF_SAMPLES..=HALF_SAMPLES {
        let o = add(hip, scale(axis, s0 + STEP_M * j as f64));
        prof.push(first_hit(o, u, pos, tris).and_then(|(t, p)| (p[0] >= -1e-9).then_some(t)));
    }
    let off = |i: usize| STEP_M * (i as i32 - HALF_SAMPLES) as f64;
    let (mut xs, mut ys) = (Vec::new(), Vec::new());
    for (i, d) in prof.iter().enumerate() {
        if let Some(d) = d {
            if off(i).abs() > NEAR_M + 1e-12 {
                xs.push(off(i) / 0.12);
                ys.push(*d);
            }
        }
    }
    let k = cubic_fit(&xs, &ys);
    let fit = |x: f64| k[0] + x * (k[1] + x * (k[2] + x * k[3]));
    let dep: Vec<Option<f64>> = prof.iter().enumerate().map(|(i, d)| d.map(|d| d - fit(off(i) / 0.12))).collect();
    let near: Vec<usize> = (0..prof.len()).filter(|&i| off(i).abs() <= NEAR_M + 1e-12).collect();
    let (mut ridge, mut ridge_i, mut groove, mut groove_i) = (0.0f64, 0usize, 0.0f64, 0usize);
    for &i in &near {
        if let Some(e) = dep[i] {
            if e > ridge {
                (ridge, ridge_i) = (e, i);
            }
            if e < groove {
                (groove, groove_i) = (e, i);
            }
        }
    }
    let (height, peak) = if ridge >= -groove { (ridge, ridge_i) } else { (-groove, groove_i) };
    let mut width = 0.0;
    if height > 0.0 {
        let above = |i: usize| dep[i].is_some_and(|e| e.abs() >= 0.5 * height && e.signum() == dep[peak].unwrap_or(0.0).signum());
        let (mut lo, mut hi) = (peak, peak);
        while lo > 0 && above(lo - 1) {
            lo -= 1;
        }
        while hi + 1 < prof.len() && above(hi + 1) {
            hi += 1;
        }
        width = STEP_M * (hi - lo + 1) as f64;
    }
    let lost = prof.iter().filter(|d| d.is_none()).count();
    let lip = Lip {
        height_mm: height * 1e3,
        ridge_mm: ridge * 1e3,
        ridge_at_mm: off(ridge_i) * 1e3,
        groove_mm: groove * 1e3,
        groove_at_mm: off(groove_i) * 1e3,
        width_mm: width * 1e3,
        lost,
    };
    (prof, lip)
}

/// The bodies the lip is read on: the typical man and woman, and a lean man and woman (the
/// typical stature, at a mass index of 20 and 19, inside the corpus's range for it).
pub(super) fn probe_bodies() -> Vec<(&'static str, Body)> {
    let lean = |sex: Sex, bmi: f64| {
        let st = Body::typical(sex).stature();
        let [lo, hi] = Body::weights(sex, st);
        Body::new(sex, st, (bmi * st * st).clamp(lo, hi)).expect("lean body")
    };
    vec![
        ("man", Body::typical(Sex::Male)),
        ("woman", Body::typical(Sex::Female)),
        ("lean man", lean(Sex::Male, 20.0)),
        ("lean woman", lean(Sex::Female, 19.0)),
    ]
}

/// The lip at each of the twelve places of the leg's first ring, at level `level`, printed with
/// the profiles and the cage's rings. Returns the twelve readings.
pub(super) fn lip_at_leg_root(label: &str, body: &Body, level: u32) -> [Lip; 12] {
    let man = Homo::new(body, &homo::SHAPING);
    let sd = subdivided(&man, level);
    let pos: Vec<D3> = sd.mesh.verts.iter().map(|v| v.pos).collect();
    let (hip, knee) = (sd.sk.hip, sd.sk.knee);
    let axis = unit(sub(knee, hip));
    // Only the triangles near the hip (within 0.45 m of its joint) can be met.
    let tris: Vec<[usize; 3]> = triangles(&sd.mesh).into_iter().filter(|t| t.iter().any(|&i| norm(sub(pos[i], hip)) < 0.45)).collect();
    let axis_pt = |p: D3| -> (f64, f64) {
        let s = dot(sub(p, hip), axis);
        (s * 1e3, norm(sub(sub(p, hip), scale(axis, s))) * 1e3)
    };
    log_line!("\n=== lip at the leg's root: {label}, level {level} (s: mm along the thigh's axis from the hip's joint, + toward the knee; d: mm from the axis) ===");
    let mut out = [Lip { height_mm: 0.0, ridge_mm: 0.0, ridge_at_mm: 0.0, groove_mm: 0.0, groove_at_mm: 0.0, width_mm: 0.0, lost: 0 }; 12];
    for k in 0..12 {
        let place = pos[sd.places.leg_r0[k]];
        let (prof, lip) = read_place(&pos, &tris, hip, axis, place);
        out[k] = lip;
        let (s0, d0) = axis_pt(place);
        log_line!(
            "LIP {label} L{level} k={k:2}: height {:6.2} mm  ridge {:+6.2} at {:+5.0}  groove {:+6.2} at {:+5.0}  width {:5.1} mm  lost {:3}  (seam s={s0:6.1} d={d0:6.1})",
            lip.height_mm, lip.ridge_mm, lip.ridge_at_mm, lip.groove_mm, lip.groove_at_mm, lip.width_mm, lip.lost
        );
        let line: Vec<String> = prof.iter().map(|d| d.map_or("-".to_string(), |d| format!("{:.1}", d * 1e3))).collect();
        log_line!("PROFILE {label} L{level} k={k:2}: {}", line.join(" "));
        // The cage's column through this place: rows 2, 1, 0 of the trunk (columns 1 to 9 meet
        // the ring's places 11 to 3), then the thigh's first two rings.
        let cage = |id: usize| axis_pt(sd.cage[id]);
        let mut col: Vec<(&str, (f64, f64))> = Vec::new();
        if (3..12).contains(&k) {
            let c = 12 - k;
            for (name, r) in [("r2", 2usize), ("r1", 1), ("r0", 0)] {
                col.push((name, cage(sd.places.trunk_low[r][c])));
            }
        } else {
            col.push(("r0", cage(sd.places.leg_r0[k])));
        }
        col.push(("T0", cage(sd.places.thigh_top[0][k])));
        col.push(("S1", cage(sd.places.thigh_top[1][k])));
        let text: Vec<String> = col.iter().map(|(n, (s, d))| format!("{n} s={s:6.1} d={d:6.1}")).collect();
        log_line!("CAGE {label} L{level} k={k:2}: {}", text.join(" | "));
    }
    // The trunk's level cut at the buttock's height (where the audit reads the hip's girth and
    // the buttock's depth), the arms left out, beside what the pelvis's fit predicted.
    {
        let y = body.dimension("buttock_height").unwrap_or(0.0) / 1000.0 - man.drop;
        let half = 0.62 * body.dimension("hip_breadth").unwrap_or(0.0) / 1000.0;
        let mut cut: Vec<[f64; 2]> = Vec::new();
        for t in triangles(&sd.mesh) {
            for e in 0..3 {
                let (a, b) = (pos[t[e]], pos[t[(e + 1) % 3]]);
                if (a[1] - y) * (b[1] - y) < 0.0 {
                    let s = (y - a[1]) / (b[1] - a[1]);
                    let p = [a[0] + s * (b[0] - a[0]), a[2] + s * (b[2] - a[2])];
                    if p[0].abs() <= half {
                        cut.push(p);
                    }
                }
            }
        }
        let (zmin, zmax) = cut.iter().fold((f64::MAX, f64::MIN), |(lo, hi), p| (lo.min(p[1]), hi.max(p[1])));
        log_line!(
            "CUT {label} L{level}: girth {:.4} depth {:.4} at y {y:.4}",
            crate::homo::forma::hull_perimeter_2d(&cut),
            zmax - zmin
        );
    }
    let worst = out.iter().map(|l| l.height_mm).fold(0.0f64, f64::max);
    log_line!("LIP {label} L{level}: worst height {worst:.2} mm");
    out
}

/// Prints the lip at every place on the four bodies at level 2 (and level 1 for the typical two).
#[test]
fn the_lip_at_the_legs_root_measured() {
    for (label, body) in probe_bodies() {
        lip_at_leg_root(label, &body, 2);
    }
    for (label, body) in probe_bodies().into_iter().take(2) {
        lip_at_leg_root(label, &body, 1);
    }
}
