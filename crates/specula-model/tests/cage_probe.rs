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
            if !(3.0..=(ROWS - 1) as f64).contains(&r) || (f64::from(uv[1]) - row_v(r as usize)).abs() > 1e-4 {
                continue;
            }
            g[r as usize][c] = Some([f64::from(p[0]), f64::from(p[1]), f64::from(p[2])]);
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
        for c in 0..cols {
            match g[r][c] {
                Some(p) => out.push_str(&format!(" {:5.1} {:6.1} {:6.1} |", p[0] * 1e3, p[1] * 1e3, p[2] * 1e3)),
                None => out.push_str("          .           |"),
            }
        }
        out.push('\n');
    }
    out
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

#[test]
fn cage_probe_writes_its_tables_when_asked() {
    let Ok(dir) = std::env::var("SPECULA_CAGE_PROBE") else {
        return;
    };
    std::fs::create_dir_all(&dir).expect("probe folder");
    for (sex, name) in [(Sex::Male, "male"), (Sex::Female, "female")] {
        let path = std::path::Path::new(&dir).join(format!("cage-{name}.txt"));
        std::fs::write(&path, cage_table(sex)).expect("probe table");
    }
}
