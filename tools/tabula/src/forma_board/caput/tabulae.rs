//! Step 9 and 10 of C.2: the aids to choose the points by inspection on, the sheets and the
//! emitted tables.

use std::path::{Path, PathBuf};

use super::super::pictura::{self, Camera};
use super::super::littera;
use super::aptatio::Pose;
use super::textura::{self, cross, dist, dot, scale, sub, V3};
use super::mensurae::{Ball, Number, Rim};
use super::puncta::{Found, Inspected, Ours, Surf};
use super::{Log, Prepared};

/// The pose with what it was fitted from, for the pose's sheet and its table.
#[allow(dead_code)] // Staged for 10a3 sheets/tables.
pub struct Posed<'a> {
    pub ours: &'a Ours,
    /// The points as first read, before the turn.
    pub first: &'a Found,
    pub pose: &'a Pose,
    /// The keys of the points the pose used, in the order of `from` and `to`.
    pub used: &'a [&'static str],
    /// The reference's points `(y, z)` before the turn, and ours, paired by place.
    pub from: &'a [[f64; 2]],
    pub to: &'a [[f64; 2]],
}

/// A picture to draw marks, lines and labels on, over a clay rendering.
pub struct Canvas {
    pub rgba: Vec<u8>,
    pub w: usize,
    pub h: usize,
    /// Pixels a label already covers (a label that would cover one is left out).
    taken: Vec<bool>,
    cam: Camera,
}

/// The label's text scale on the aids (12 pixels a character across).
const LABEL_SCALE: usize = 2;

impl Canvas {
    pub fn new(rgba: Vec<u8>, cam: &Camera) -> Canvas {
        Canvas { w: cam.w, h: cam.h, taken: vec![false; cam.w * cam.h], rgba, cam: cam.clone() }
    }
    /// The picture's place of a point (pixels, `x` right and `y` down).
    pub fn at(&self, p: V3) -> [f64; 2] {
        let d = sub(p, self.cam.centre);
        [self.w as f64 * 0.5 + dot(d, self.cam.right) * self.cam.px_per_m, self.h as f64 * 0.5 - dot(d, self.cam.up) * self.cam.px_per_m]
    }
    fn put(&mut self, x: i64, y: i64, c: [u8; 3]) {
        if x >= 0 && y >= 0 && (x as usize) < self.w && (y as usize) < self.h {
            let o = (y as usize * self.w + x as usize) * 4;
            self.rgba[o..o + 3].copy_from_slice(&c);
        }
    }
    pub fn dot(&mut self, q: [f64; 2], r: i64, c: [u8; 3]) {
        let (x, y) = (q[0].round() as i64, q[1].round() as i64);
        for dy in -r..=r {
            for dx in -r..=r {
                if dx * dx + dy * dy <= r * r {
                    self.put(x + dx, y + dy, c);
                }
            }
        }
    }
    pub fn line(&mut self, a: [f64; 2], b: [f64; 2], width: i64, c: [u8; 3]) {
        let n = ((b[0] - a[0]).abs().max((b[1] - a[1]).abs()).ceil() as usize).clamp(1, 20_000);
        for k in 0..=n {
            let t = k as f64 / n as f64;
            let q = [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])];
            if width <= 1 {
                self.put(q[0].round() as i64, q[1].round() as i64, c);
            } else {
                self.dot(q, width / 2, c);
            }
        }
    }
    /// A label with a dark ground, its top left at `q` (pixels); left out where it would cover
    /// another label, unless `force`. Returns whether it was drawn.
    pub fn label(&mut self, q: [f64; 2], text: &str, c: [u8; 3], force: bool) -> bool {
        let (tw, th) = (text.chars().count() * 6 * LABEL_SCALE + 2, 7 * LABEL_SCALE + 2);
        let (x0, y0) = (q[0].round() as i64, q[1].round() as i64);
        if x0 < 0 || y0 < 0 || x0 as usize + tw > self.w || y0 as usize + th > self.h {
            return false;
        }
        let (x0, y0) = (x0 as usize, y0 as usize);
        if !force && (y0..y0 + th).any(|y| (x0..x0 + tw).any(|x| self.taken[y * self.w + x])) {
            return false;
        }
        for y in y0..y0 + th {
            for x in x0..x0 + tw {
                self.taken[y * self.w + x] = true;
                let o = (y * self.w + x) * 4;
                self.rgba[o..o + 3].copy_from_slice(&[12, 14, 18]);
            }
        }
        littera::draw(&mut self.rgba, self.w, self.h, x0 + 1, y0 + 1, text, LABEL_SCALE, c);
        true
    }
    pub fn png(&self, path: &Path) -> Result<(), String> {
        pictura::write_png(path, &self.rgba, self.w, self.h)
    }
}

/// An orthographic camera with the picture's axes given: `right` and `up` (unit, square to each
/// other), looking along `right × up` reversed (into the picture).
pub fn camera(right: V3, up: V3, centre: V3, px_per_m: f64, w: usize, h: usize) -> Camera {
    let forward = scale(cross(right, up), -1.0);
    Camera { right, up, forward, centre, px_per_m, w, h, keep: None, floor: false }
}

/// Which of the vertices `vs` (dense numbers) the camera sees: those whose pixel shows a place
/// within 0.3 mm of them.
fn seen(sf: &pictura::Surface, cv: &Canvas, pos: &[V3], vs: impl Iterator<Item = u32>) -> Vec<u32> {
    vs.filter(|&v| {
        let q = cv.at(pos[v as usize]);
        let (x, y) = (q[0].floor(), q[1].floor());
        if x < 0.0 || y < 0.0 || x as usize >= cv.w || y as usize >= cv.h {
            return false;
        }
        sf.at[y as usize * cv.w + x as usize].is_some_and(|(p, _)| dist(p, pos[v as usize]) < 0.0003)
    })
    .collect()
}

const INK: [u8; 3] = [250, 236, 120];
const EDGE: [u8; 3] = [40, 60, 90];
const GRID: [u8; 3] = [90, 150, 210];
const CHOSEN: [u8; 3] = [255, 70, 60];
const RING_INK: [[u8; 3]; 6] = [[255, 120, 40], [80, 220, 120], [90, 170, 255], [240, 90, 220], [255, 230, 60], [120, 240, 240]];

/// One aid: the dense skin in clay, the reference's own edges, its vertices' numbers where they
/// are seen, and a grid every `grid` metres along the picture's two axes, each line labelled
/// with its coordinate (mm, the file's frame).
#[allow(clippy::too_many_arguments)]
fn aid(c: &pictura::Clay, s: &Surf, p: &Prepared, cam: &Camera, grid: f64, axes: &[(usize, &str)], extra: &dyn Fn(&mut Canvas, &[u32]), path: &Path) -> Result<usize, String> {
    let mut cv = Canvas::new(pictura::render(c, cam), cam);
    let sf = pictura::surface(c, cam);
    let pos = &s.dense.pos;
    let vis = seen(&sf, &cv, pos, 0..p.r.skin);
    let on: std::collections::BTreeSet<u32> = vis.iter().copied().collect();
    for q in &p.r.quads {
        for k in 0..4 {
            let (a, b) = (q[k], q[(k + 1) % 4]);
            if on.contains(&a) && on.contains(&b) {
                cv.line(cv.at(pos[a as usize]), cv.at(pos[b as usize]), 1, EDGE);
            }
        }
    }
    // The grid: lines of constant coordinate along each of the picture's axes.
    for (ax, (axis, name)) in axes.iter().enumerate() {
        let dir = if ax == 0 { cam.right } else { cam.up };
        let half = if ax == 0 { cam.w } else { cam.h } as f64 * 0.5 / cam.px_per_m;
        let c0 = cam.centre[*axis];
        let sign = dir[*axis];
        let mut k = ((c0 - half) / grid).floor() as i64;
        while (k as f64) * grid <= c0 + half {
            let v = k as f64 * grid;
            let mut a = cam.centre;
            a[*axis] = v;
            let q = cv.at(a);
            let (from, to) = if ax == 0 { ([q[0], 0.0], [q[0], cv.h as f64]) } else { ([0.0, q[1]], [cv.w as f64, q[1]]) };
            if sign.abs() > 0.5 {
                cv.line(from, to, 1, GRID);
                let at = if ax == 0 { [q[0] + 2.0, 2.0] } else { [2.0, q[1] + 2.0] };
                cv.label(at, &format!("{name}{:.0}", v * 1e3), GRID, true);
            }
            k += 1;
        }
    }
    extra(&mut cv, &vis);
    for &v in &vis {
        cv.dot(cv.at(pos[v as usize]), 2, INK);
    }
    let mut labelled = 0;
    for &v in &vis {
        let q = cv.at(pos[v as usize]);
        if cv.label([q[0] + 3.0, q[1] - 7.0 * LABEL_SCALE as f64 - 2.0], &v.to_string(), INK, false) {
            labelled += 1;
        }
    }
    cv.png(path)?;
    Ok(labelled)
}

/// The tube's end (C.2 step 3, the nostril's rim): the highest skin vertex within 25 mm of the
/// file's point 35 on the left (`x > 0`) whose normal lies within 30 degrees of straight down.
pub fn tube_end(p: &Prepared, n: &[V3]) -> Result<u32, String> {
    let c = p.r.pos[p.marks.get(35).map_err(|e| e.to_string())? as usize];
    (0..p.r.skin)
        .filter(|&v| {
            let q = p.r.pos[v as usize];
            q[0] > 0.0 && dist(q, c) < 0.025 && n[v as usize][1] < -(30f64.to_radians().cos())
        })
        .max_by(|&a, &b| p.r.pos[a as usize][1].total_cmp(&p.r.pos[b as usize][1]).then(b.cmp(&a)))
        .ok_or_else(|| "no skin vertex within 25 mm of the file's 35 faces down".to_owned())
}

/// The straight edge loops about the tube's end that could be the nostril's rim, for the aid
/// only (the rim itself is chosen by inspection). Seeds: the vertices on the shortest path from
/// the tube's end `apex` to the file's 35 (`v35`), the end left out. From each seed, along each
/// of its edges, the walk goes straight on through the quads: at a vertex of four edges reached
/// along `v`-`w`, to the neighbour of `w` that shares no quad with that edge; it stops at a
/// vertex of another count of edges, at a repeat, or past 400 vertices. A walk back at its seed
/// is a loop. Loops are kept once each (by their sorted vertices) and only where
/// `rim_numbers` takes them and the tube inside is deeper than the rim; in the order found.
fn candidate_rims(p: &Prepared, nrm: &[V3], apex: u32, v35: u32) -> Vec<(Vec<u32>, Rim)> {
    let nb = &p.r.nb;
    let mut of: Vec<Vec<usize>> = vec![Vec::new(); nb.len()];
    for (k, q) in p.r.quads.iter().enumerate() {
        for &v in q {
            if let Some(o) = of.get_mut(v as usize) {
                o.push(k);
            }
        }
    }
    // Whether some quad holds the edge `a`-`b` and the vertex `c`.
    let share = |a: u32, b: u32, c: u32| of[b as usize].iter().any(|&k| p.r.quads[k].contains(&a) && p.r.quads[k].contains(&c));
    let straight = |v: u32, w: u32| -> Option<u32> {
        let around = &nb[w as usize];
        if around.len() != 4 {
            return None;
        }
        let on: Vec<u32> = around.iter().copied().filter(|&u| u != v && !share(v, w, u)).collect();
        (on.len() == 1).then(|| on[0])
    };
    let seeds = textura::shortest(&p.r.pos, nb, apex, v35).unwrap_or_default();
    let mut kept: std::collections::BTreeSet<Vec<u32>> = std::collections::BTreeSet::new();
    let mut out = Vec::new();
    for &s in seeds.iter().filter(|&&s| s != apex) {
        for &d in &nb[s as usize] {
            let mut lp = vec![s];
            let (mut v, mut w) = (s, d);
            let closed = loop {
                if w == s {
                    break true;
                }
                if lp.len() > 400 || lp.contains(&w) {
                    break false;
                }
                lp.push(w);
                match straight(v, w) {
                    Some(u) => (v, w) = (w, u),
                    None => break false,
                }
            };
            if !closed || lp.len() < 3 {
                continue;
            }
            let mut key = lp.clone();
            key.sort_unstable();
            if !kept.insert(key) {
                continue;
            }
            if let Ok(r) = super::mensurae::rim_numbers(nb, &p.r.pos, p.r.skin, nrm, &lp) {
                if r.depth > 0.0 {
                    out.push((lp, r));
                }
            }
        }
    }
    out
}

/// The aids to choose the points by inspection on (C.2 step 5 and step 3's rim): close views of
/// the dense skin with the reference's vertex numbers, for the ear from the side and from behind,
/// the jaw's angle from the side, and the nostril from below with the rings of edges about the
/// tube's end drawn. With an inspection file, what it chose is drawn on them too.
pub fn aids(p: &Prepared, s: &Surf, ins: Option<&Inspected>, out: &Path, log: &mut Log, written: &mut Vec<PathBuf>) -> Result<(), String> {
    let c = pictura::clay(&s.figure());
    let m = |k: usize| -> Result<V3, String> { Ok(s.dense.pos[p.marks.get(k).map_err(|e| e.to_string())? as usize]) };
    let pos = &s.dense.pos;
    let (x, y, z) = ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]);
    let neg = |a: V3| scale(a, -1.0);
    // The ear: behind the file's point 16 (the jaw's line at the left ear).
    let j16 = m(16)?;
    let ear_c = [j16[0], j16[1] - 0.030, j16[2] - 0.035];
    let jaw_c = {
        let (a, b) = (m(12)?, m(16)?);
        [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5 - 0.045, (a[2] + b[2]) * 0.5 - 0.035]
    };
    let ins_marks = |cv: &mut Canvas, side: bool| {
        if let Some(i) = ins {
            for (v, name) in [(i.tragion, "tragion"), (i.gonion, "gonion")] {
                let q = cv.at(pos[v as usize]);
                cv.dot(q, 6, CHOSEN);
                cv.label([q[0] + 8.0, q[1] + 6.0], name, CHOSEN, true);
            }
            if side {
                let b = &i.ear_box;
                let cs = [[b[0], b[2], b[4]], [b[0], b[3], b[4]], [b[0], b[3], b[5]], [b[0], b[2], b[5]]];
                for k in 0..4 {
                    let (a, bb) = (cv.at(cs[k]), cv.at(cs[(k + 1) % 4]));
                    cv.line(a, bb, 3, CHOSEN);
                }
            }
        }
    };
    // From the side (+x), looking along -x: the picture's right is -z (the face, which looks +z,
    // on the left) and its up +y.
    let side = |centre: V3, px: f64, w: usize, h: usize| camera(neg(z), y, [centre[0] + 0.2, centre[1], centre[2]], px, w, h);
    let mut names = Vec::new();
    let ear_side = side(ear_c, 22_000.0, 1500, 1500);
    let f = out.join("aid-ear-side.png");
    let n = aid(&c, s, p, &ear_side, 0.005, &[(2, "z"), (1, "y")], &|cv, _| ins_marks(cv, true), &f)?;
    names.push((f, n, "the ear from the side (+x), 22 px a mm, the grid every 5 mm (z across, y up)"));
    let ear_back = camera(neg(x), y, [ear_c[0], ear_c[1], ear_c[2] - 0.2], 22_000.0, 1100, 1500);
    let f = out.join("aid-ear-back.png");
    let n = aid(&c, s, p, &ear_back, 0.005, &[(0, "x"), (1, "y")], &|cv, _| {
        if let Some(i) = ins {
            let b = &i.ear_box;
            let cs = [[b[0], b[2], b[4]], [b[1], b[2], b[4]], [b[1], b[3], b[4]], [b[0], b[3], b[4]]];
            for k in 0..4 {
                let (a, bb) = (cv.at(cs[k]), cv.at(cs[(k + 1) % 4]));
                cv.line(a, bb, 3, CHOSEN);
            }
        }
    }, &f)?;
    names.push((f, n, "the ear from behind (-z), 22 px a mm, the grid every 5 mm (x across, y up)"));
    // The ear's front from the front (-z), on slabs of the skin in depth (file frame, within 40 mm
    // of the ear's centre): the slab's outline on the right is how far out (x) the skin stands
    // at each height there, so a flap (the tragus) and a notch above it show as outline.
    for (z0, z1) in [(0.004, 0.007), (0.0065, 0.0095), (0.008, 0.011), (0.013, 0.017)] {
        let slab = pictura::clay(&super::super::sectio::Figure {
            positions: pos.clone(),
            tris: s.tris.iter().copied().filter(|t| t.iter().all(|&v| dist(pos[v as usize], ear_c) < 0.040 && (z0..=z1).contains(&pos[v as usize][2]))).collect(),
        });
        let front = camera(x, y, [ear_c[0], ear_c[1], ear_c[2] + 0.2], 22_000.0, 1500, 1500);
        let f = out.join(format!("aid-ear-front-z{:.1}-{:.1}.png", z0 * 1e3, z1 * 1e3));
        let n = aid(&slab, s, p, &front, 0.005, &[(0, "x"), (1, "y")], &|cv, _| ins_marks(cv, false), &f)?;
        names.push((f, n, "the ear's front from the front (-z) on a slab of the skin in depth (the file's z in the name, mm), 22 px a mm, the grid every 5 mm (x across, y up): the outline on the right is how far out the skin stands"));
    }
    let nrm = super::mensurae::normals(s);
    // Where the skin's normal turns to face 30 deg below level (red) and 30 deg toward the back
    // (green), on the left side (x > 30 mm): the jaw's lower edge and the ramus's back.
    let turns = |cv: &mut Canvas| {
        for t in &s.tris {
            for k in 0..3 {
                let (a, b) = (t[k] as usize, t[(k + 1) % 3] as usize);
                if a > b || pos[a][0] < 0.03 {
                    continue;
                }
                for (axis, ink) in [(1usize, [255u8, 60, 60]), (2, [60, 230, 90])] {
                    let (fa, fb) = (nrm[a][axis] + 0.5, nrm[b][axis] + 0.5);
                    if fa * fb < 0.0 {
                        let u = fa / (fa - fb);
                        let q = [0, 1, 2].map(|i| pos[a][i] + u * (pos[b][i] - pos[a][i]));
                        cv.dot(cv.at(q), 2, ink);
                    }
                }
            }
        }
    };
    let jaw = side(jaw_c, 12_000.0, 1500, 1500);
    let f = out.join("aid-jaw-side.png");
    let n = aid(&c, s, p, &jaw, 0.005, &[(2, "z"), (1, "y")], &|cv, _| {
        turns(cv);
        ins_marks(cv, false);
    }, &f)?;
    names.push((f, n, "the jaw's angle from the side (+x), 12 px a mm, the grid every 5 mm; red where the skin turns to face 30 deg below level, green 30 deg toward the back (x > 30 mm)"));
    let oblique = camera(neg(z), scale([1.0, 1.0, 0.0], 0.5f64.sqrt()), [jaw_c[0] + 0.2, jaw_c[1] - 0.2, jaw_c[2]], 12_000.0, 1500, 1500);
    let f = out.join("aid-jaw-below-side.png");
    let n = aid(&c, s, p, &oblique, 0.005, &[(2, "z")], &|cv, _| {
        turns(cv);
        ins_marks(cv, false);
    }, &f)?;
    names.push((f, n, "the jaw's angle from below and the side (looking along (-1, 1, 0)), 12 px a mm, the grid every 5 mm in z only; the same red and green"));
    // The nostril from below: the picture's up toward the face's front (+z), its right +x.
    let apex = tube_end(p, &nrm)?;
    let rings = textura::rings(&p.r.nb, &[apex], 40);
    let loops = candidate_rims(p, &nrm, apex, p.marks.get(35).map_err(|e| e.to_string())?);
    for (k, (l, r)) in loops.iter().enumerate() {
        log.say(format!(
            "  candidate rim c{k}: {} vertices ({}); its normals at most {:.1} deg from straight down; the tube inside it {} vertices, {:.1} mm deep; its mean height y {:.2} mm, its mean distance from the tube's end {:.2} mm; rule (60 deg, more than 5 mm): {}",
            l.len(),
            l.iter().map(u32::to_string).collect::<Vec<_>>().join(" "),
            r.worst_deg,
            r.tube,
            r.depth * 1e3,
            l.iter().map(|&v| p.r.pos[v as usize][1]).sum::<f64>() / l.len() as f64 * 1e3,
            l.iter().map(|&v| dist(p.r.pos[v as usize], p.r.pos[apex as usize])).sum::<f64>() / l.len() as f64 * 1e3,
            if r.worst_deg <= 60.0 && r.depth > 0.005 { "passes" } else { "fails" }
        ));
    }
    let (m33, m35) = (m(33)?, m(35)?);
    let below_c = [m35[0], m35[1] - 0.2, m35[2]];
    // Only the nose: the dense skin within 30 mm of the file's 33 and above its height less 4 mm
    // (the lips and the chin would hide the nose's underside from below).
    let cut = m33[1] - 0.004;
    let nose = pictura::clay(&super::super::sectio::Figure {
        positions: pos.clone(),
        tris: s.tris.iter().copied().filter(|t| t.iter().all(|&v| pos[v as usize][1] > cut && dist(pos[v as usize], m33) < 0.030)).collect(),
    });
    log.say(format!(
        "the aids: the file's 33 at ({:.2}, {:.2}, {:.2}) mm and its 35 at ({:.2}, {:.2}, {:.2}); the view from below keeps the skin above y {:.2} mm within 30 mm of the 33",
        m33[0] * 1e3,
        m33[1] * 1e3,
        m33[2] * 1e3,
        m35[0] * 1e3,
        m35[1] * 1e3,
        m35[2] * 1e3,
        cut * 1e3
    ));
    let below = camera(x, z, below_c, 40_000.0, 1500, 1500);
    let f = out.join("aid-nostril-below.png");
    let n = aid(&nose, s, p, &below, 0.002, &[(0, "x"), (2, "z")], &|cv, vis| {
        let on: std::collections::BTreeSet<u32> = vis.iter().copied().collect();
        for (a, nbs) in p.r.nb.iter().enumerate() {
            let a = a as u32;
            let Some(ra) = rings.get(a as usize).copied().flatten() else { continue };
            if ra == 0 || !on.contains(&a) {
                continue;
            }
            for &b in nbs {
                if b > a && on.contains(&b) && rings[b as usize] == Some(ra) {
                    cv.line(cv.at(pos[a as usize]), cv.at(pos[b as usize]), 3, RING_INK[ra as usize % RING_INK.len()]);
                }
            }
        }
        let q = cv.at(pos[apex as usize]);
        // The candidate rims, thick, each labelled `c{k}` at its vertex furthest out in +x.
        for (k, (l, _)) in loops.iter().enumerate() {
            let ink = RING_INK[(k + 3) % RING_INK.len()];
            for j in 0..l.len() {
                let (a, b) = (l[j], l[(j + 1) % l.len()]);
                cv.line(cv.at(pos[a as usize]), cv.at(pos[b as usize]), 4, ink);
            }
            if let Some(&far) = l.iter().max_by(|&&a, &&b| pos[a as usize][0].total_cmp(&pos[b as usize][0])) {
                let f = cv.at(pos[far as usize]);
                cv.label([f[0] + 6.0, f[1] - 8.0], &format!("c{k}"), ink, true);
            }
        }
        cv.dot(q, 7, CHOSEN);
        if let Some(i) = ins {
            let r = &i.nostril_rim;
            for k in 0..r.len() {
                let (a, b) = (r[k], r[(k + 1) % r.len()]);
                cv.line(cv.at(pos[a as usize]), cv.at(pos[b as usize]), 5, CHOSEN);
            }
        }
    }, &f)?;
    names.push((f, n, "the nostril from below (-y), 40 px a mm, the grid every 2 mm (x across, z up); the rings of edges about the tube's end coloured by ring, the end in red"));
    let ring_list: Vec<String> = (1..=12u32).map(|k| format!("{k}: {}", textura::ring_members(&rings, k).len())).collect();
    log.say(format!(
        "the aids: the tube's end is vertex {apex} at ({:.2}, {:.2}, {:.2}) mm (the highest skin vertex within 25 mm of the file's 35 on the left whose normal lies within 30 deg of straight down); its rings' sizes {}",
        p.r.pos[apex as usize][0] * 1e3,
        p.r.pos[apex as usize][1] * 1e3,
        p.r.pos[apex as usize][2] * 1e3,
        ring_list.join(", ")
    ));
    for (f, n, what) in names {
        log.say(format!("  aid {}: {what}; {n} vertices numbered", f.display()));
        written.push(f);
    }
    Ok(())
}

/// Step 9's sheets: not built here (builder 10a3's).
#[allow(clippy::too_many_arguments)]
pub fn sheets(p: &Prepared, s: &Surf, f: &Found, ins: &Inspected, numbers: &[Number], ball: &Ball, rim: &Rim, posed: &Posed, out: &Path, log: &mut Log, written: &mut Vec<PathBuf>) -> Result<(), String> {
    let _ = (p, s, f, ins, numbers, ball, rim, posed, out, written);
    log.say("step 9, the sheets: not built: builder 10a3".to_owned());
    Ok(())
}

/// Step 10's tables: not built here (builder 10a3's).
#[allow(clippy::too_many_arguments)]
pub fn emit(p: &Prepared, s: &Surf, f: &Found, ins: &Inspected, numbers: &[Number], ball: &Ball, posed: &Posed, pivot: super::textura::V3, emit: &Path, log: &mut Log, written: &mut Vec<PathBuf>) -> Result<(), String> {
    let _ = (p, s, f, ins, numbers, ball, posed, pivot, emit, written);
    log.say("step 10, the emitted tables: not built: builder 10a3".to_owned());
    Ok(())
}
