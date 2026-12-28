//! The head cage's instrument (FORM_MEND 3.4, kept 2026-12-17): the curvature of every vertex of
//! the head's quad cage along its column and along its row, with the spacing to its neighbours,
//! and each vertex's place. A turning map names a pixel; this names a row and a column.
//!
//! It runs only when `SPECULA_CAGE_PROBE` names a folder, and then writes `cage-male.txt` and
//! `cage-female.txt` there; without it the test does nothing. The grid is read back from the
//! built cage's texture coordinates (each column its own `u` from 0.5 at the front midline to 1.0
//! at the back, `v = 0.96 - 0.88 r / 30`): the columns are the distinct `u` on a forehead row,
//! counted and put in order, not assumed.

#![allow(clippy::disallowed_methods, reason = "test-side instrument: square roots of lengths for a printed table")]

use specula_corpus::{Body, Sex};
use specula_model::homo::caput::{self, HeadLandmarks};
use specula_model::homo::{Homo, SHAPING};

const ROWS: usize = 31;

type P = [f64; 3];

fn sub(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn dot(a: P, b: P) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: P, b: P) -> P {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn len(a: P) -> f64 {
    dot(a, a).sqrt()
}
fn unit(a: P) -> P {
    let l = len(a).max(1e-12);
    [a[0] / l, a[1] / l, a[2] / l]
}

fn row_v(r: usize) -> f64 {
    0.96 - 0.88 * (r as f64 / (ROWS - 1) as f64)
}

/// The cage of the `+X` half as a grid `[row][column]` (rows from the collar), read back from the
/// built head's texture coordinates; `None` where the grid has no vertex (the eye's and the ear's
/// patches, the neck's fewer columns).
pub fn cage_grid(sex: Sex) -> (Vec<Vec<Option<P>>>, f64) {
    let homo = Homo::new(&Body::typical(sex), &SHAPING);
    let lm = HeadLandmarks::of_default(&homo).expect("landmarks");
    let b = caput::build(&lm, 0);
    // The columns: the distinct `u` on a forehead row (no patch reaches it).
    let mut us: Vec<f64> = Vec::new();
    for (t, tri) in b.head.tris.iter().enumerate() {
        for k in 0..3 {
            let uv = b.head_tri_uvs[t][k];
            if b.head.positions[tri[k] as usize][0] < -1e-6 || (f64::from(uv[1]) - row_v(ROWS - 3)).abs() > 1e-4 || f64::from(uv[0]) < 0.5 - 1e-4 {
                continue;
            }
            let u = f64::from(uv[0]);
            if !us.iter().any(|&x| (x - u).abs() < 1e-4) {
                us.push(u);
            }
        }
    }
    us.sort_by(f64::total_cmp);
    let cols = us.len();
    assert!(cols >= 3, "no grid row found ({cols} columns)");
    let mut g: Vec<Vec<Option<P>>> = vec![vec![None; cols]; ROWS];
    for (t, tri) in b.head.tris.iter().enumerate() {
        for k in 0..3 {
            let uv = b.head_tri_uvs[t][k];
            let p = b.head.positions[tri[k] as usize];
            if p[0] < -1e-6 {
                continue;
            }
            let Some(c) = us.iter().position(|&u| (f64::from(uv[0]) - u).abs() < 1e-4) else {
                continue;
            };
            let r = ((0.96 - f64::from(uv[1])) / 0.88 * (ROWS - 1) as f64).round();
            // The neck's rows (0 to 2) carry the head's `u` at the columns their own columns end in.
            if !(0.0..=(ROWS - 1) as f64).contains(&r)|| (f64::from(uv[1]) - row_v(r as usize)).abs() > 1e-4 {
                continue;
            }
            g[r as usize][c] = Some([f64::from(p[0]), f64::from(p[1]), f64::from(p[2])]);
        }
    }
    // The eye's opening has no grid vertex inside its ring (row 21, columns 4 to 6): the socket's
    // rings carry the patch's texture coordinates there, and their places are not the grid's.
    if cols == 19 {
        for cell in &mut g[21][4..=6] {
            *cell = None;
        }
    }
    (g, lm.vertex[1] - 0.12)
}

/// The table: vertical curvature (1/m, positive convex) with the spacing to the row above, the
/// horizontal curvature with the spacing to the next column, and each vertex's place (mm).
pub fn cage_table(sex: Sex) -> String {
    let (g, cy) = cage_grid(sex);
    let cols = g[ROWS - 3].len();
    let cen = [0.0, cy, 0.0];
    // Signed curvature of the polyline a-p-q, the surface's normal across `across` and along it.
    let kappa = |a: P, p: P, q: P, across: P| -> f64 {
        let (d0, d1) = (sub(p, a), sub(q, p));
        let (h0, h1) = (len(d0), len(d1));
        let along = unit(sub(q, a));
        let mut n = unit(cross(across, along));
        if dot(n, sub(p, cen)) < 0.0 {
            n = [-n[0], -n[1], -n[2]];
        }
        let sd = sub([d1[0] / h1, d1[1] / h1, d1[2] / h1], [d0[0] / h0, d0[1] / h0, d0[2] / h0]);
        -2.0 * dot(sd, n) / (h0 + h1)
    };
    let mut out = format!("# head cage, {sex:?}, {cols} columns a half, {ROWS} rows\n");
    out.push_str("# vertical curvature (1/m, + convex) at each grid vertex, rows top to bottom; spacing to the row above in mm after '/'\n");
    for r in (4..ROWS - 1).rev() {
        out.push_str(&format!("r{r:2} y={:7.1} |", g[r][0].map(|p| p[1] * 1e3).unwrap_or(0.0)));
        for c in 0..cols {
            match (g[r - 1][c], g[r][c], g[r + 1][c]) {
                (Some(a), Some(p), Some(q)) => {
                    let l = if c + 1 < cols { g[r][c + 1] } else { None };
                    let rr = if c > 0 { g[r][c - 1] } else { None };
                    let across = match (rr, l) {
                        (Some(x), Some(y)) => sub(y, x),
                        (None, Some(y)) => sub(y, p),
                        (Some(x), None) => sub(p, x),
                        _ => [1.0, 0.0, 0.0],
                    };
                    out.push_str(&format!("{:5.0}/{:4.1}", kappa(a, p, q, across), len(sub(q, p)) * 1e3));
                }
                _ => out.push_str("    .     "),
            }
        }
        out.push('\n');
    }
    out.push_str("# horizontal curvature (1/m, + convex) along each row; spacing to the next column in mm after '/'\n");
    for r in (4..ROWS).rev() {
        out.push_str(&format!("r{r:2} |"));
        for c in 0..cols {
            let a = if c == 0 { g[r][1].map(|p| [-p[0], p[1], p[2]]) } else { g[r][c - 1] };
            let q = if c == cols - 1 { g[r][c - 1].map(|p| [-p[0], p[1], p[2]]) } else { g[r][c + 1] };
            match (a, g[r][c], q) {
                (Some(a), Some(p), Some(q)) => {
                    let up = match (g.get(r + 1).and_then(|x| x[c]), g[r - 1][c]) {
                        (Some(u), Some(d)) => sub(u, d),
                        _ => [0.0, 1.0, 0.0],
                    };
                    out.push_str(&format!("{:5.0}/{:4.1}", kappa(a, p, q, up), len(sub(q, p)) * 1e3));
                }
                _ => out.push_str("    .     "),
            }
        }
        out.push('\n');
    }
    out.push_str("# place of each grid vertex (x y z, mm)\n");
    for r in (3..ROWS).rev() {
        out.push_str(&format!("r{r:2} |"));
        for cell in &g[r] {
            match cell {
                Some(p) => out.push_str(&format!(" {:5.1} {:6.1} {:6.1} |", p[0] * 1e3, p[1] * 1e3, p[2] * 1e3)),
                None => out.push_str("          .           |"),
            }
        }
        out.push('\n');
    }
    out
}

/// Curvature below this (1/m, a radius of 333 mm) has no sign in the banded count of alternations.
const FLAT_K: f64 = 3.0;

/// An alternation's line (`"column"` or `"row"`), row and column.
type Alternation = (&'static str, usize, usize);

/// The grid's vertex `k` steps from `(r, c)` along its column (`vertical`) or its row, mirrored
/// across the midlines; `None` where the grid has none.
fn step(g: &[Vec<Option<P>>], r: usize, c: usize, k: isize, vertical: bool) -> Option<P> {
    let cols = g[ROWS - 3].len() as isize;
    if vertical {
        let rr = r as isize + k;
        if !(0..ROWS as isize).contains(&rr) {
            return None;
        }
        return g[rr as usize][c];
    }
    let cc = c as isize + k;
    let (cc, m) = if cc < 0 {
        (-cc, true)
    } else if cc >= cols {
        (2 * (cols - 1) - cc, true)
    } else {
        (cc, false)
    };
    g[r][cc as usize].map(|p| if m { [-p[0], p[1], p[2]] } else { p })
}

/// What the cage's fairing reads (FORM_MEND 3.4, "plain skin carries no form narrower than six
/// rings"), over plain skin only ([`caput::cage_zone`]): along columns and along rows, how many
/// vertices have a curvature whose sign differs from both neighbours' (an alternation: all signs,
/// and with curvatures under [`FLAT_K`] counted as unsigned), and the largest departure (mm) of a
/// vertex from the cubic through its four neighbours (two each side, by arc length), measured
/// along the surface's normal. Each alternation is listed with its row, column and curvatures.
pub fn fair_summary(sex: Sex) -> (String, [usize; 4], [f64; 2], Vec<Alternation>) {
    let (g, cy) = cage_grid(sex);
    let cols = g[ROWS - 3].len();
    let cen = [0.0, cy, 0.0];
    let plain = |r: usize, c: usize| caput::cage_zone(r, c).is_none();
    let normal = |r: usize, c: usize, p: P| -> Option<P> {
        let t = |v: bool| -> Option<P> {
            match (step(&g, r, c, -1, v), step(&g, r, c, 1, v)) {
                (Some(a), Some(b)) => Some(sub(b, a)),
                (None, Some(b)) => Some(sub(b, p)),
                (Some(a), None) => Some(sub(p, a)),
                _ => None,
            }
        };
        let mut n = unit(cross(t(true)?, t(false)?));
        if dot(n, sub(p, cen)) < 0.0 {
            n = [-n[0], -n[1], -n[2]];
        }
        Some(n)
    };
    // Signed curvature (1/m, + convex) of the polyline through the neighbours one step each side.
    let kappa = |r: usize, c: usize, v: bool| -> Option<f64> {
        let p = g[r][c]?;
        let (a, q) = (step(&g, r, c, -1, v)?, step(&g, r, c, 1, v)?);
        let n = normal(r, c, p)?;
        let (d0, d1) = (sub(p, a), sub(q, p));
        let (h0, h1) = (len(d0), len(d1));
        let sd = sub([d1[0] / h1, d1[1] / h1, d1[2] / h1], [d0[0] / h0, d0[1] / h0, d0[2] / h0]);
        Some(-2.0 * dot(sd, n) / (h0 + h1))
    };
    // The cubic through the four neighbours by arc length, at the vertex: its departure along the normal.
    let departure = |r: usize, c: usize, v: bool| -> Option<f64> {
        let p = g[r][c]?;
        let pts = [step(&g, r, c, -2, v)?, step(&g, r, c, -1, v)?, step(&g, r, c, 1, v)?, step(&g, r, c, 2, v)?];
        let tm1 = -len(sub(p, pts[1]));
        let ts = [tm1 - len(sub(pts[1], pts[0])), tm1, len(sub(pts[2], p)), len(sub(pts[2], p)) + len(sub(pts[3], pts[2]))];
        let mut q = [0.0; 3];
        for (i, (ti, pi)) in ts.iter().zip(pts.iter()).enumerate() {
            let mut w = 1.0;
            for (j, tj) in ts.iter().enumerate() {
                if j != i {
                    w *= -tj / (ti - tj);
                }
            }
            for (qa, pa) in q.iter_mut().zip(pi) {
                *qa += w * pa;
            }
        }
        Some(dot(sub(q, p), normal(r, c, p)?))
    };
    let mut out = String::new();
    let lm = HeadLandmarks::of_default(&Homo::new(&Body::typical(sex), &SHAPING)).expect("landmarks");
    let steps = caput::cage_fair_steps(&lm);
    out.push_str(&format!("# the fairing's steps (held at its bound): {}\n", steps.len()));
    for (r, c, m) in &steps {
        out.push_str(&format!("#   r{r} c{c}: asked {:.3} mm\n", m * 1e3));
    }
    // The broad forms the fairing must keep: a vertex's height (mm, + outward) off the chord between
    // its line's points `a` steps before it and `b` after.
    let height = |r: usize, c: usize, v: bool, a: isize, b: isize| -> f64 {
        let (Some(p), Some(pa), Some(pb)) = (g[r][c], step(&g, r, c, -a, v), step(&g, r, c, b, v)) else {
            return f64::NAN;
        };
        let u = unit(sub(pb, pa));
        let e = sub(sub(p, pa), {
            let t = dot(sub(p, pa), u);
            [u[0] * t, u[1] * t, u[2] * t]
        });
        let s = normal(r, c, p).map_or(1.0, |n| dot(e, n).signum());
        s * len(e) * 1e3
    };
    out.push_str(&format!(
        "# forms (mm off the chord, + outward): cheekbone r18 c7 along its row {:.2}, along its column {:.2}; brow r25 c7 along its column {:.2}, c8 {:.2}; temple r26 c10 along its row {:.2}, r27 c10 {:.2}; jaw's border r4 c9 along its column {:.2}, c12 {:.2}\n",
        height(18, 7, false, 3, 3),
        height(18, 7, true, 3, 3),
        height(25, 7, true, 3, 3),
        height(25, 8, true, 3, 3),
        height(26, 10, false, 3, 3),
        height(27, 10, false, 3, 3),
        height(4, 9, true, 2, 3),
        height(4, 12, true, 2, 3),
    ));
    let mut counts = [0usize; 4];
    let mut banded_at: Vec<Alternation> = Vec::new();
    let mut worst = [0.0f64; 2];
    for (i, (v, name)) in [(true, "column"), (false, "row")].into_iter().enumerate() {
        let (mut raw, mut banded) = (0, 0);
        let (mut dmax, mut dat) = (0.0f64, (0, 0));
        let mut listed = String::new();
        for (r, row) in g.iter().enumerate().skip(3) {
            for (c, cell) in row.iter().enumerate().take(cols) {
                if !plain(r, c) || cell.is_none() {
                    continue;
                }
                if let Some(d) = departure(r, c, v) {
                    if d.abs() > dmax.abs() {
                        dmax = d;
                        dat = (r, c);
                    }
                }
                let at = |k: isize| -> Option<f64> {
                    if v {
                        let rr = r as isize + k;
                        if !(0..ROWS as isize).contains(&rr) {
                            return None;
                        }
                        kappa(rr as usize, c, v)
                    } else {
                        let cc = c as isize + k;
                        let cc = if cc < 0 { -cc } else if cc >= cols as isize { 2 * (cols as isize - 1) - cc } else { cc };
                        kappa(r, cc as usize, v)
                    }
                };
                let (Some(k0), Some(km), Some(kp)) = (at(0), at(-1), at(1)) else {
                    continue;
                };
                let sgn = |k: f64, band: f64| if k > band { 1 } else if k < -band { -1 } else { 0 };
                let alt = |band: f64| {
                    let s0 = sgn(k0, band);
                    s0 != 0 && sgn(km, band) == -s0 && sgn(kp, band) == -s0
                };
                if alt(0.0) {
                    raw += 1;
                    listed.push_str(&format!("#   {name} r{r} c{c}: {km:.1} {k0:.1} {kp:.1} /m{}\n", if alt(FLAT_K) { "" } else { " (under the band)" }));
                }
                if alt(FLAT_K) {
                    banded += 1;
                    banded_at.push((name, r, c));
                }
            }
        }
        counts[2 * i] = raw;
        counts[2 * i + 1] = banded;
        worst[i] = dmax.abs();
        out.push_str(&format!(
            "# along {name}s over plain skin: {raw} alternations ({banded} with |k| >= {FLAT_K} /m); largest departure from the cubic {:.3} mm at r{} c{}\n",
            dmax * 1e3,
            dat.0,
            dat.1
        ));
        out.push_str(&listed);
    }
    (out, counts, worst, banded_at)
}

/// The side's columns (FORM_MEND 3.4): on every row from the jaw's angle to the brow, the two
/// columns between the face's last column (9) and the ring column (12) lie on the head's convex
/// side, outward of the chord from column 9 to the ring in the row's plane, neither on it (a column
/// at its neighbours' mean, which carries each row's own depth across) nor far out of it. The
/// bounds are ESTIMATES of ours from the typical man and woman (measured 2026-12-17: 0.25 to 4.95 mm).
const SIDE_BULGE_MIN: f64 = 0.0002;
const SIDE_BULGE_MAX: f64 = 0.0060;

#[test]
fn the_side_columns_lie_outward_of_their_neighbours_chord() {
    for sex in [Sex::Male, Sex::Female] {
        let (g, _) = cage_grid(sex);
        assert_eq!(g[ROWS - 3].len(), 19, "{sex:?}: the head has 19 columns a half");
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        for (r, row) in g.iter().enumerate().take(26).skip(4) {
            let (Some(a), Some(b)) = (row[9], row[12]) else {
                panic!("{sex:?}: row {r} lacks column 9 or the ring");
            };
            // Outward in the row's plane: the chord's normal in (x, z) pointing away from the midline.
            let (dx, dz) = (b[0] - a[0], b[2] - a[2]);
            let l = (dx * dx + dz * dz).sqrt().max(1e-9);
            let mut n = (-dz / l, dx / l);
            if n.0 < 0.0 {
                n = (-n.0, -n.1);
            }
            for c in [10, 11] {
                let p = row[c].unwrap_or_else(|| panic!("{sex:?}: row {r} lacks side column {c}"));
                let d = (p[0] - a[0]) * n.0 + (p[2] - a[2]) * n.1;
                lo = lo.min(d);
                hi = hi.max(d);
                assert!(
                    (SIDE_BULGE_MIN..=SIDE_BULGE_MAX).contains(&d),
                    "{sex:?}: row {r} column {c} lies {:.2} mm outward of the chord from column 9 to the ring (allowed {:.1} to {:.1})",
                    d * 1e3,
                    SIDE_BULGE_MIN * 1e3,
                    SIDE_BULGE_MAX * 1e3
                );
            }
        }
        eprintln!("{sex:?}: the side's columns lie {:.2} to {:.2} mm outward of the chord", lo * 1e3, hi * 1e3);
    }
}

/// The alternations the fairing leaves (FORM_MEND 3.4), each beside a feature where its line ends
/// and the fairing takes no move along it: row 22 at column 14 just over the ear's ring (its
/// column's line ends at the ring), row 19 at column 7 right beside the outer corner of the
/// unlocked eye-sulcus ring (row 20 cols 4..=6), and column 5 on rows 6 and 7 between the chin and
/// the lips and the cheek (its row's line ends at the chin's side and the lips' corner).
const LEFT_BESIDE_A_FEATURE: [Alternation; 4] = [("column", 22, 14), ("column", 19, 7), ("row", 6, 5), ("row", 7, 5)];

/// Plain skin carries no form narrower than six rings (FORM_MEND 3.4): over plain skin, along
/// columns and along rows, no vertex's curvature (of at least [`FLAT_K`]) has a sign other than
/// both its neighbours', on the man and the woman, but those listed with their cause. Before the
/// fairing (switched off, 2026-12-17) the man had 9 along rows and none along columns.
#[test]
fn plain_skin_alternates_only_beside_a_feature() {
    for sex in [Sex::Male, Sex::Female] {
        let (_, counts, _, at) = fair_summary(sex);
        let left: Vec<&Alternation> = at.iter().filter(|a| !LEFT_BESIDE_A_FEATURE.contains(a)).collect();
        assert!(left.is_empty(), "{sex:?}: alternations over plain skin ({counts:?}): {left:?}");
    }
}

#[test]
fn cage_probe_writes_its_tables_when_asked() {
    let Ok(dir) = std::env::var("SPECULA_CAGE_PROBE") else {
        return;
    };
    std::fs::create_dir_all(&dir).expect("probe folder");
    for (sex, name) in [(Sex::Male, "male"), (Sex::Female, "female")] {
        let path = std::path::Path::new(&dir).join(format!("cage-{name}.txt"));
        let (summary, counts, worst, _) = fair_summary(sex);
        eprintln!("{sex:?}: alternations column {} ({} banded), row {} ({} banded); departure column {:.3} mm, row {:.3} mm", counts[0], counts[1], counts[2], counts[3], worst[0] * 1e3, worst[1] * 1e3);
        std::fs::write(&path, summary + &cage_table(sex)).expect("probe table");
    }
}
