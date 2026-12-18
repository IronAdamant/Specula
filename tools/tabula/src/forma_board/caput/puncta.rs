//! Steps 5 and 6 of C.2: the anatomical points on the dense surface, each by its rule, and the
//! pose; then steps 7 to 10 in their order.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use specula_corpus::{Body, Sex};
use specula_model::homo::{self, forma, Homo};

use super::super::profilum;
use super::super::sectio::Figure;
use super::propinquus::Near;
use super::subdivisio::Dense;
use super::textura::{dist, V3};
use super::{aptatio, mensurae, mp, tabulae, Log, Prepared};

/// The points chosen by inspection on the sheets (C.2 step 5): vertices of the reference (the
/// left side), and the ear's box in the file's own frame (metres).
#[derive(Clone, Debug, Default)]
pub struct Inspected {
    pub tragion: u32,
    pub gonion: u32,
    pub ear_box: [f64; 6],
    pub nostril_rim: Vec<u32>,
    /// The rim is an ESTIMATE: its line's comment starts with `ESTIMATE` (no loop met the rule;
    /// its numbers are printed and the run goes on, where otherwise a failed check stops it).
    pub rim_estimate: bool,
    // Staged for 10a3 sheets/tables.
    #[allow(dead_code)]
    pub text: String,
}

/// The longest nostril rim read.
const MAX_RIM: usize = 200;

impl Inspected {
    /// Reads `key values...` lines (`#` starts a comment): `tragion_l V`, `gonion_l V`,
    /// `ear_box_l X0 X1 Y0 Y1 Z0 Z1` (metres) and `nostril_rim_l V V V ...` (a closed chain).
    pub fn parse(text: &str, p: &Prepared) -> Result<Inspected, String> {
        Inspected::parse_for(text, p.r.skin)
    }

    pub fn parse_for(text: &str, skin: u32) -> Result<Inspected, String> {
        let mut out = Inspected { text: text.to_owned(), ..Inspected::default() };
        let mut seen = BTreeSet::new();
        for whole in text.lines() {
            let mut halves = whole.splitn(2, '#');
            let line = halves.next().unwrap_or("").trim();
            let said = halves.next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            let mut f = line.split_whitespace();
            let key = f.next().unwrap_or_default();
            let rest: Vec<&str> = f.collect();
            let vertex = |s: &str| -> Result<u32, String> {
                let v: u32 = s.parse().map_err(|_| format!("inspection: {key} takes vertex numbers, not {s:?}"))?;
                if v >= skin {
                    return Err(format!("inspection: {key}'s vertex {v} is not skin"));
                }
                Ok(v)
            };
            match key {
                "tragion_l" if rest.len() == 1 => out.tragion = vertex(rest[0])?,
                "gonion_l" if rest.len() == 1 => out.gonion = vertex(rest[0])?,
                "ear_box_l" if rest.len() == 6 => {
                    for (k, s) in rest.iter().enumerate() {
                        let v: f64 = s.parse().map_err(|_| format!("inspection: ear_box_l takes six numbers (metres), not {s:?}"))?;
                        if !v.is_finite() || v.abs() > 10.0 {
                            return Err(format!("inspection: ear_box_l's {v} is not a place in metres"));
                        }
                        out.ear_box[k] = v;
                    }
                }
                "nostril_rim_l" if (3..=MAX_RIM).contains(&rest.len()) => {
                    out.nostril_rim = rest.iter().map(|s| vertex(s)).collect::<Result<_, _>>()?;
                    out.rim_estimate = said.starts_with("ESTIMATE");
                }
                _ => return Err(format!("inspection: the line {line:?} is not tragion_l V, gonion_l V, ear_box_l X0 X1 Y0 Y1 Z0 Z1 or nostril_rim_l V V V ... (3 to {MAX_RIM})")),
            }
            seen.insert(key.to_owned());
        }
        for k in ["tragion_l", "gonion_l", "ear_box_l", "nostril_rim_l"] {
            if !seen.contains(k) {
                return Err(format!("inspection: no {k} line"));
            }
        }
        Ok(out)
    }

    /// Whether a place (in the file's own frame) lies inside the ear's box.
    pub fn in_box(&self, q: V3) -> bool {
        let b = &self.ear_box;
        (b[0]..=b[1]).contains(&q[0]) && (b[2]..=b[3]).contains(&q[1]) && (b[4]..=b[5]).contains(&q[2])
    }
}

/// How a point was found.
#[derive(Clone, Debug)]
pub enum How {
    Rule(&'static str),
    Board(&'static str),
    File(usize),
    Inspection,
}

impl How {
    pub fn said(&self) -> String {
        match self {
            How::Rule(r) => format!("rule: {r}"),
            How::Board(k) => format!("the profile board's {k} (profilum RULES)"),
            How::File(n) => format!("the landmark file's point {n}"),
            How::Inspection => "by inspection (chosen on the sheets; not a test of anything)".to_owned(),
        }
    }
}

/// A point of the reference.
#[derive(Clone, Debug)]
pub struct Point {
    pub key: &'static str,
    pub name: &'static str,
    pub how: How,
    pub p: V3,
    /// The reference's vertex it is, where it is one.
    pub vertex: Option<u32>,
    /// The dense triangle it lies on and its weights there (with the dense face's source quad and
    /// `(u, v)`, its address on the reference), where it is on the skin.
    pub on: Option<(usize, [f64; 3])>,
    /// How far the rule's place was moved to reach the surface, metres.
    pub moved: f64,
    pub note: String,
}

/// The dense whole surface in one pose, with its search grid.
pub struct Surf {
    pub dense: Dense,
    pub tris: Vec<[u32; 3]>,
    pub near: Near,
    /// Every vertex of the file in the same pose (the eyeballs among them).
    pub base: Vec<V3>,
    /// For each dense vertex, a triangle it is a corner of and which corner.
    corner: Vec<(u32, u8)>,
}

impl Surf {
    pub fn new(dense: Dense, base: Vec<V3>) -> Surf {
        let tris = dense.tris();
        let near = Near::new(&dense.pos, &tris, 0.004);
        let mut corner = vec![(u32::MAX, 0u8); dense.pos.len()];
        for (t, tri) in tris.iter().enumerate() {
            for (k, &v) in tri.iter().enumerate() {
                if corner[v as usize].0 == u32::MAX {
                    corner[v as usize] = (t as u32, k as u8);
                }
            }
        }
        Surf { dense, tris, near, base, corner }
    }
    pub fn figure(&self) -> Figure {
        Figure { positions: self.dense.pos.clone(), tris: self.tris.clone() }
    }
    /// The dense vertex `v`'s place and a triangle it lies on.
    pub fn vertex(&self, v: u32) -> (V3, Option<(usize, [f64; 3])>) {
        let (t, k) = self.corner[v as usize];
        let on = (t != u32::MAX).then(|| {
            let mut w = [0.0; 3];
            w[k as usize] = 1.0;
            (t as usize, w)
        });
        (self.dense.pos[v as usize], on)
    }
    /// The address on the reference of a place on the dense triangle `t` with weights `w`: the
    /// source quad and `(u, v)` in quarters.
    pub fn address(&self, t: usize, w: [f64; 3]) -> (u32, [f64; 2]) {
        let q = t / 2;
        let uv = self.dense.uv[q];
        let corners = if t.is_multiple_of(2) { [0, 1, 2] } else { [0, 2, 3] };
        let mut a = [0.0; 2];
        for (k, &c) in corners.iter().enumerate() {
            a[0] += w[k] * f64::from(uv[c][0]);
            a[1] += w[k] * f64::from(uv[c][1]);
        }
        (self.dense.src[q], a)
    }
}

/// The point named by a place: moved onto the surface, the distance kept.
fn onto(near: &Near, key: &'static str, name: &'static str, how: How, q: V3, note: String) -> Point {
    match near.nearest(q, 0.05) {
        Some(h) => Point { key, name, how, p: h.p, vertex: None, on: Some((h.tri, h.w)), moved: h.d, note },
        None => Point { key, name, how, p: q, vertex: None, on: None, moved: f64::NAN, note: format!("{note}; no surface within 50 mm") },
    }
}

fn at_vertex(s: &Surf, key: &'static str, name: &'static str, how: How, v: u32, note: String) -> Point {
    let (p, on) = s.vertex(v);
    Point { key, name, how, p, vertex: Some(v), on, moved: 0.0, note }
}

/// The pieces where the plane `p[axis] = value` meets the triangles, each with the keys of the
/// two edges it crosses (so that the pieces chain exactly).
pub type Piece = ([V3; 2], [(u32, u32); 2]);

pub fn section(pos: &[V3], tris: &[[u32; 3]], axis: usize, value: f64) -> Vec<Piece> {
    let mut out = Vec::new();
    for t in tris {
        let p = t.map(|v| pos[v as usize]);
        let above = p.map(|q| q[axis] >= value);
        if above[0] == above[1] && above[1] == above[2] {
            continue;
        }
        let mut ends = [[0.0; 3]; 2];
        let mut keys = [(0, 0); 2];
        let mut k = 0;
        for (a, b) in [(0usize, 1usize), (1, 2), (2, 0)] {
            if above[a] != above[b] && k < 2 {
                let (i, j) = if t[a] < t[b] { (a, b) } else { (b, a) };
                let s = (value - p[i][axis]) / (p[j][axis] - p[i][axis]);
                ends[k] = [0, 1, 2].map(|c| p[i][c] + s * (p[j][c] - p[i][c]));
                keys[k] = (t[i], t[j]);
                k += 1;
            }
        }
        if k == 2 {
            out.push((ends, keys));
        }
    }
    out
}

/// The section's pieces chained into polylines (a closed one ends where it began).
pub fn chains(segs: &[Piece]) -> Vec<Vec<V3>> {
    let mut by: BTreeMap<(u32, u32), Vec<usize>> = BTreeMap::new();
    for (i, s) in segs.iter().enumerate() {
        for k in s.1 {
            by.entry(k).or_default().push(i);
        }
    }
    let mut used = vec![false; segs.len()];
    let mut out = Vec::new();
    for start in 0..segs.len() {
        if used[start] {
            continue;
        }
        used[start] = true;
        let mut line: Vec<V3> = vec![segs[start].0[0], segs[start].0[1]];
        let mut keys: Vec<(u32, u32)> = vec![segs[start].1[0], segs[start].1[1]];
        for dir in 0..2 {
            loop {
                let key = if dir == 0 { keys[keys.len() - 1] } else { keys[0] };
                let Some(&next) = by.get(&key).and_then(|l| l.iter().find(|&&i| !used[i])) else { break };
                used[next] = true;
                let (pts, ks) = segs[next];
                let (far_p, far_k) = if ks[0] == key { (pts[1], ks[1]) } else { (pts[0], ks[0]) };
                if dir == 0 {
                    line.push(far_p);
                    keys.push(far_k);
                } else {
                    line.insert(0, far_p);
                    keys.insert(0, far_k);
                }
            }
        }
        out.push(line);
    }
    out
}

/// The wing's side at the level `h` (C.2 step 5, r2 change 5): the groove beside the wing by the
/// profile board's own rule on the level cut (the frontmost surface across `x`; the greatest
/// concave turn 6 to 30 mm out, chords 1.5 mm, 10 deg or more), then the greatest `x` of the
/// cut's outline walked from the midline's front outward to where it meets the groove. Returns
/// the place and the groove's `x`.
pub fn wing_at(pos: &[V3], tris: &[[u32; 3]], head: &profilum::Head, h: f64) -> Option<(V3, f64)> {
    let across = profilum::level(head, String::new(), h, 0.035, 0.00025);
    let xg = across.groove_out(1.0)?;
    let k = across.xs.iter().position(|&x| (x - xg).abs() < 1e-9)?;
    let zg = across.v[k]?;
    let lines = chains(&section(pos, tris, 1, h));
    // The outline that holds the frontmost place within 1 mm of the midline.
    let (li, pi) = lines
        .iter()
        .enumerate()
        .flat_map(|(li, l)| l.iter().enumerate().filter(|(_, p)| p[0].abs() <= 0.001).map(move |(pi, p)| (li, pi, p[2])))
        .max_by(|a, b| a.2.total_cmp(&b.2))
        .map(|(li, pi, _)| (li, pi))?;
    let line = &lines[li];
    let n = line.len();
    let closed = n > 2 && dist(line[0], line[n - 1]) < 1e-12;
    // Walk toward +x.
    let next = |i: usize, step: isize| -> Option<usize> {
        let j = i as isize + step;
        if closed {
            Some(j.rem_euclid(n as isize - 1) as usize)
        } else {
            (j >= 0 && (j as usize) < n).then_some(j as usize)
        }
    };
    let step: isize = match (next(pi, 1), next(pi, -1)) {
        (Some(a), Some(b)) => {
            if line[a][0] >= line[b][0] {
                1
            } else {
                -1
            }
        }
        (Some(_), None) => 1,
        _ => -1,
    };
    let mut i = pi;
    let mut best = line[pi];
    for _ in 0..n {
        let j = next(i, step)?;
        let (a, b) = (line[i], line[j]);
        // The outline reaches the groove: it crosses x = xg at the frontmost surface's depth. The
        // walk ends there, the crossing itself the last place it counts (not the piece's far
        // end, which lies past the groove).
        if (a[0] - xg) * (b[0] - xg) <= 0.0 && a[0] != b[0] {
            let t = (xg - a[0]) / (b[0] - a[0]);
            let z = a[2] + t * (b[2] - a[2]);
            if (z - zg).abs() < 0.0003 {
                let at = [xg, a[1] + t * (b[1] - a[1]), z];
                return Some((if at[0] > best[0] { at } else { best }, xg));
            }
        }
        if b[0] > best[0] {
            best = b;
        }
        i = j;
    }
    None
}

/// The alare's scan result: `((alare_point, level_y), wing_profile_levels)`.
pub type AlareScan = ((V3, f64), Vec<(f64, f64)>);

/// The alare's scan (C.2 step 5, r2 change 5): [`wing_at`] on level cuts every 0.5 mm from
/// `from` up to `to` (subnasale's height to the tip's). Returns the wing's side where it is
/// greatest and its level, and each level's `(height over from, x)`.
pub fn alare(pos: &[V3], tris: &[[u32; 3]], head: &profilum::Head, from: f64, to: f64) -> Option<AlareScan> {
    let mut wing = Vec::new();
    let mut best: Option<(V3, f64)> = None;
    let mut k = 0;
    while from + f64::from(k) * 0.0005 <= to + 1e-12 {
        let h = from + f64::from(k) * 0.0005;
        if let Some((q, _)) = wing_at(pos, tris, head, h) {
            wing.push((h - from, q[0]));
            if best.is_none_or(|b| q[0] > b.0[0]) {
                best = Some((q, h));
            }
        }
        k += 1;
    }
    best.map(|b| (b, wing))
}

/// The highest vertex (the vertex's rule).
pub fn highest(pos: &[V3]) -> usize {
    (0..pos.len()).max_by(|&a, &b| pos[a][1].total_cmp(&pos[b][1]).then(b.cmp(&a))).unwrap_or(0)
}

/// The rearmost point of the midplane's section at the height `y` or above (the
/// opisthocranion's rule, `y` the glabella's height).
pub fn rearmost_midline(pos: &[V3], tris: &[[u32; 3]], y: f64) -> Option<V3> {
    section(pos, tris, 0, 0.0).iter().flat_map(|(e, _)| e.iter().copied()).filter(|q| q[1] >= y).min_by(|a, b| a[2].total_cmp(&b[2]))
}

/// The vertex of greatest `x` above the height `y` (the euryon's rule, `y` the ear's top).
pub fn greatest_x_above(pos: &[V3], y: f64) -> Option<usize> {
    (0..pos.len()).filter(|&v| pos[v][1] > y).max_by(|&a, &b| pos[a][0].total_cmp(&pos[b][0]).then(b.cmp(&a)))
}

/// The zygion's rule: of the vertices within 15 mm above or below the tragion's height and
/// between the tragion's depth and the outer lid end's (which leaves out everything behind the
/// tragion, the lead's ruling), and outside the ear's box (the same ruling), the one of greatest
/// `x`. `pos` is the surface as posed; `unposed` the same vertices in the file's own frame, where
/// the box is.
pub fn zygion(pos: &[V3], unposed: &[V3], ins: &Inspected, tragion: V3, lid_outer: V3) -> Option<usize> {
    let (z0, z1) = (tragion[2].min(lid_outer[2]), tragion[2].max(lid_outer[2]));
    (0..pos.len())
        .filter(|&v| {
            let q = pos[v];
            (q[1] - tragion[1]).abs() <= 0.015 && q[2] >= z0 && q[2] <= z1 && !ins.in_box(unposed[v])
        })
        .max_by(|&a, &b| pos[a][0].total_cmp(&pos[b][0]).then(b.cmp(&a)))
}

/// The board's ten points, each moved from the midplane onto the surface.
pub fn board_points(face: &profilum::Face, near: &Near) -> Result<Vec<Point>, String> {
    let mut pts = Vec::new();
    for (k, (key, name, short)) in BOARD.iter().enumerate() {
        let Some([z, y]) = face.point(k) else { return Err(format!("the profile board found no {short}")) };
        pts.push(onto(near, key, name, How::Board(short), [0.0, y, z], String::new()));
    }
    Ok(pts)
}

/// What the points' pass found, beside the points.
pub struct Found {
    pub points: Vec<Point>,
    // Staged for 10a3 sheets/tables.
    #[allow(dead_code)]
    pub face: profilum::Face,
    /// The wing's side at each level, `(height over subnasale, x)`, metres.
    #[allow(dead_code)]
    pub wing: Vec<(f64, f64)>,
    #[allow(dead_code)]
    pub ear: Vec<u32>,
}

impl Found {
    pub fn get(&self, key: &str) -> Option<&Point> {
        self.points.iter().find(|p| p.key == key)
    }
    pub fn p(&self, key: &str) -> Result<V3, String> {
        self.get(key).map(|p| p.p).ok_or_else(|| format!("the point {key} was not found"))
    }
}

/// The board's points, in the order of [`profilum::POINTS`], with their keys.
pub const BOARD: [(&str, &str, &str); 10] = [
    ("glabella", "glabella", "G"),
    ("sellion", "sellion (nasion)", "N"),
    ("pronasale", "the nose's tip", "PRN"),
    ("subnasale", "subnasale", "SN"),
    ("labrale_sup", "the upper lip's front", "LS"),
    ("stomion", "stomion", "STO"),
    ("labrale_inf", "the lower lip's front", "LI"),
    ("sublabiale", "the groove above the chin", "SI"),
    ("pogonion", "pogonion", "PG"),
    ("menton", "menton", "ME"),
];

/// Step 5: every point of the table, by its rule, on the surface `s`.
pub fn find(p: &Prepared, s: &Surf, ins: &Inspected, log: &mut Log) -> Result<Found, String> {
    let mut pts: Vec<Point> = Vec::new();
    let skin = p.r.skin as usize;
    let fig = s.figure();
    let (lo, hi) = (0..skin).fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(s.dense.pos[v][1]), b.max(s.dense.pos[v][1])));
    let lo_closed = profilum::closed_bottom(&fig, lo, hi);
    if lo_closed > lo {
        log.say(format!("  profile board foot raised from {:.2} to {:.2} mm (above slanted open neck)", lo * 1e3, lo_closed * 1e3));
    }
    let face = profilum::read(&fig, lo_closed, hi);
    for m in &face.points.missing {
        log.say(format!("  the board found no {m}"));
    }
    pts.extend(board_points(&face, &s.near).map_err(|e| format!("{e} on the reference"))?);
    let get = |pts: &[Point], k: &str| pts.iter().find(|q| q.key == k).map(|q| q.p).ok_or_else(|| format!("no {k}"));
    let gl = get(&pts, "glabella")?;
    // The vertex: the highest point.
    let top = highest(&s.dense.pos) as u32;
    pts.push(at_vertex(s, "vertex", "vertex (the top of the head)", How::Rule("the highest point (of the dense skin's vertices)"), top, String::new()));
    // The opisthocranion: the rearmost midline point at the glabella's height or above.
    let back = rearmost_midline(&s.dense.pos, &s.tris, gl[1]).ok_or("no midline section above the glabella")?;
    pts.push(onto(&s.near, "opisthocranion", "opisthocranion", How::Rule("the rearmost point of the midplane's section at the glabella's height or above"), back, String::new()));
    // The ear's vertices (the box, in the file's frame) and its points.
    let ear: Vec<u32> = (0..p.r.skin).filter(|&v| ins.in_box(p.r.pos[v as usize])).collect();
    if ear.is_empty() {
        return Err("the ear's box holds no skin vertex".to_owned());
    }
    let by = |f: &dyn Fn(V3) -> f64| *ear.iter().max_by(|&&a, &&b| f(s.dense.pos[a as usize]).total_cmp(&f(s.dense.pos[b as usize])).then(b.cmp(&a))).unwrap_or(&ear[0]);
    let (et, eb, er, eo) = (by(&|q| q[1]), by(&|q| -q[1]), by(&|q| -q[2]), by(&|q| q[0]));
    pts.push(at_vertex(s, "ear_top_l", "the ear's top", How::Rule("the highest of the ear's vertices (those the inspected box encloses)"), et, String::new()));
    pts.push(at_vertex(s, "ear_bottom_l", "the ear's bottom", How::Rule("the lowest of the ear's vertices"), eb, String::new()));
    pts.push(at_vertex(s, "ear_back_l", "the ear's rearmost point", How::Rule("the rearmost of the ear's vertices"), er, String::new()));
    pts.push(at_vertex(s, "ear_out_l", "the ear's most lateral point", How::Rule("the most lateral (greatest x) of the ear's vertices"), eo, String::new()));
    pts.push(at_vertex(s, "tragion_l", "tragion", How::Inspection, ins.tragion, "the notch above the tragus".to_owned()));
    pts.push(at_vertex(s, "gonion_l", "gonion", How::Inspection, ins.gonion, "the jaw's corner on the side view".to_owned()));
    // The euryon: the greatest half breadth of the skull above the ear's top.
    let ear_top_y = s.dense.pos[et as usize][1];
    let eu = greatest_x_above(&s.dense.pos, ear_top_y).ok_or("nothing above the ear's top")?;
    pts.push(at_vertex(s, "euryon_l", "euryon", How::Rule("the greatest x of the dense skin above the ear's top"), eu as u32, String::new()));
    // The file's points.
    let m = |k: usize| p.marks.get(k).map_err(|e| e.to_string());
    for (key, name, k) in [
        ("border_upper", "the upper vermilion border at the midline", mp::BORDER_UPPER_MID),
        ("border_lower", "the lower vermilion border at the midline", mp::BORDER_LOWER_MID),
        ("cheilion_l", "cheilion", mp::CHEILION_L),
        ("cheilion_r", "cheilion (right)", mp::CHEILION_R),
        ("endocanthion_l", "the eye's inner corner", mp::INNER_L),
        ("exocanthion_l", "the eye's outer corner", mp::OUTER_L),
        ("endocanthion_r", "the eye's inner corner (right)", mp::INNER_R),
        ("exocanthion_r", "the eye's outer corner (right)", mp::OUTER_R),
    ] {
        pts.push(at_vertex(s, key, name, How::File(k), m(k)?, String::new()));
    }
    // The lid's margin: its ends, and its arcs where they cross the pupil's x.
    let l = &p.lines;
    pts.push(at_vertex(s, "margin_inner_l", "the lid margin's inner end", How::Rule("the margin's vertex of least x (step 3)"), l.margin_ends.0, String::new()));
    pts.push(at_vertex(s, "margin_outer_l", "the lid margin's outer end", How::Rule("the margin's vertex of greatest x (step 3)"), l.margin_ends.1, String::new()));
    let pupil = s.base[p.r.pupil_l as usize];
    pts.push(Point { key: "pupil_l", name: "pupil (the left eyeball's front pole)", how: How::Rule("the left eyeball's vertex of greatest z in the file's frame"), p: pupil, vertex: Some(p.r.pupil_l), on: None, moved: 0.0, note: "not skin".to_owned() });
    pts.push(Point { key: "pupil_r", name: "pupil (right)", how: How::Rule("the right eyeball's vertex of greatest z in the file's frame"), p: s.base[p.r.pupil_r as usize], vertex: Some(p.r.pupil_r), on: None, moved: 0.0, note: "not skin".to_owned() });
    for (key, name, arc) in [("lid_upper_l", "the upper lid's point", &l.margin_upper), ("lid_lower_l", "the lower lid's point", &l.margin_lower)] {
        let q = cross_x(&s.dense.pos, arc, pupil[0]).ok_or_else(|| format!("the margin's arc does not cross the pupil's x for {key}"))?;
        pts.push(onto(&s.near, key, name, How::Rule("the margin's arc where it crosses the pupil's x"), q, String::new()));
    }
    // The alare and the wing's side at subnasale's height.
    let (sn, tip) = (get(&pts, "subnasale")?, get(&pts, "pronasale")?);
    let head = profilum::head(&fig, sn[1] - 0.002, tip[1] + 0.002);
    let ((al, ah), wing) = alare(&s.dense.pos, &s.tris, &head, sn[1], tip[1]).ok_or("no level from subnasale to the tip has a groove beside the wing")?;
    pts.push(onto(&s.near, "alare_l", "alare", How::Rule("the wing's side (the greatest x of the level cut's outline from the midline out to the groove beside the wing, by the board's groove rule) at the level, every 0.5 mm from subnasale to the tip, where it is greatest"), al, format!("{:.1} mm above subnasale, {:.2} mm out", (ah - sn[1]) * 1e3, al[0] * 1e3)));
    let (w0, _) = wing_at(&s.dense.pos, &s.tris, &head, sn[1]).ok_or("no groove beside the wing at subnasale's height")?;
    pts.push(onto(&s.near, "wing_sn_l", "the wing's side at subnasale's height", How::Rule("the same rule on the one level cut at subnasale's height"), w0, String::new()));
    // The zygion.
    let tr = s.dense.pos[ins.tragion as usize];
    let mo = s.dense.pos[l.margin_ends.1 as usize];
    let zy = zygion(&s.dense.pos, &p.whole.pos, ins, tr, mo).ok_or("nothing between the tragion's depth and the outer lid end's outside the ear's box")?;
    pts.push(at_vertex(
        s,
        "zygion_l",
        "zygion",
        How::Rule("the greatest x of the dense skin within 15 mm above or below the tragion's height, between the tragion's depth and the outer lid end's, the ear's box and everything behind the tragion left out"),
        zy as u32,
        String::new(),
    ));
    Ok(Found { points: pts, face, wing, ear })
}

/// The landmark file's points that name what a rule's point names (or nearly): their distance is
/// printed and never used to choose (C.2 step 5).
pub const FILE_ALIKE: [(&str, usize, &str); 8] = [
    ("sellion", 27, "the text: 4 to 7 mm under the board's N"),
    ("pronasale", 30, "the text: 3 mm from the board's tip"),
    ("subnasale", 33, ""),
    ("menton", 8, "the text: the file's 8 is not the menton"),
    ("labrale_sup", 51, "the upper border's middle, not the lip's front"),
    ("labrale_inf", 57, "the text: 57 is on the lower border's ring, not the lower lip's front"),
    ("stomion", 62, "the upper inner lip's middle"),
    ("stomion", 66, "the lower inner lip's middle"),
];

/// Where a chain of dense vertices crosses `x = x0` (the first crossing).
fn cross_x(pos: &[V3], chain: &[u32], x0: f64) -> Option<V3> {
    chain.windows(2).find_map(|w| {
        let (a, b) = (pos[w[0] as usize], pos[w[1] as usize]);
        ((a[0] - x0) * (b[0] - x0) <= 0.0 && a[0] != b[0]).then(|| {
            let t = (x0 - a[0]) / (b[0] - a[0]);
            [x0, a[1] + t * (b[1] - a[1]), a[2] + t * (b[2] - a[2])]
        })
    })
}

/// Our mean man's points for the pose: the board's midline points, and the eye's corners and the
/// mouth's corner where they lie on our skin (within 0.5 mm), each `(y, z)` metres.
pub struct Ours {
    pub pts: BTreeMap<&'static str, [f64; 2]>,
    // Staged for 10a3 sheets/tables.
    #[allow(dead_code)]
    pub outline: Vec<[f64; 2]>,
    #[allow(dead_code)]
    pub about: String,
}

pub fn ours(log: &mut Log) -> Result<Ours, String> {
    let body = Body::typical(Sex::Male);
    let man = Homo::new(&body, &homo::SHAPING);
    let built = forma::build(&man, 1).map_err(|e| format!("our body: {e}"))?;
    let mesh = built.finalize(75.0);
    let fig = Figure { positions: mesh.positions.iter().map(|p| p.map(f64::from)).collect(), tris: mesh.indices.as_chunks::<3>().0.to_vec() };
    let lm = &built.head_landmarks;
    let me = lm.pt("head.face.menton").ok_or("our head has no menton")?;
    let (y0, y1) = (me[1] - 0.06, lm.vertex[1] + 0.01);
    let face = profilum::read(&fig, y0, y1);
    let mut pts = BTreeMap::new();
    for (k, (key, _, short)) in BOARD.iter().enumerate() {
        let [z, y] = face.point(k).ok_or_else(|| format!("the profile board found no {short} on our mean man"))?;
        pts.insert(*key, [y, z]);
    }
    let head: Vec<[u32; 3]> = fig.tris.iter().copied().filter(|t| t.iter().any(|&v| fig.positions[v as usize][1] > y0)).collect();
    let near = Near::new(&fig.positions, &head, 0.006);
    for (key, name) in [("endocanthion_l", "head.eye_l.inner"), ("exocanthion_l", "head.eye_l.outer"), ("cheilion_l", "head.mouth.corner_l")] {
        let q = lm.pt(name).ok_or_else(|| format!("our head has no {name}"))?;
        let d = near.nearest(q, 0.05).map_or(f64::INFINITY, |h| h.d);
        log.say(format!("  ours: {name} lies {:.2} mm from our skin{}", d * 1e3, if d <= 0.0005 { "" } else { ": not a surface point, left out of the pose" }));
        if d <= 0.0005 {
            pts.insert(key, [q[1], q[2]]);
        }
    }
    let about = format!("our mean man: the typical male body (stature {:.3} m), homo::forma subdivision 1", body.stature());
    Ok(Ours { pts, outline: face.outline.clone(), about })
}

/// Paired `(from, to, keys)` points in `(y, z)` for fitting the head's pose.
pub type PosePairs = (Vec<[f64; 2]>, Vec<[f64; 2]>, Vec<&'static str>);

/// The reference's points paired with ours for the pose: midline points as they are, a pair by
/// its mean, each `(y, z)`.
pub fn pairs_for_pose(f: &Found, ours: &Ours) -> Result<PosePairs, String> {
    let pairs = [("endocanthion_l", "endocanthion_r"), ("exocanthion_l", "exocanthion_r"), ("cheilion_l", "cheilion_r")];
    let (mut from, mut to, mut used) = (Vec::new(), Vec::new(), Vec::new());
    for (key, o) in &ours.pts {
        let q = match pairs.iter().find(|p| p.0 == *key) {
            Some((l, r)) => {
                let (a, b) = (f.p(l)?, f.p(r)?);
                [(a[1] + b[1]) * 0.5, (a[2] + b[2]) * 0.5]
            }
            None => {
                let a = f.p(key)?;
                [a[1], a[2]]
            }
        };
        from.push(q);
        to.push(*o);
        used.push(*key);
    }
    Ok((from, to, used))
}

/// The points' table: each point's key, its rule (or "by inspection"), its vertex or its place on
/// the dense surface (the dense triangle's source quad and `(u, v)` in quarters), its coordinates
/// and how far its rule's place was moved onto the surface; then the landmark file's points that
/// name the same thing, with their distance (printed, never used).
pub fn print_points(p: &Prepared, s: &Surf, f: &Found, log: &mut Log) -> Result<(), String> {
    let mm = |q: V3| format!("({:8.2}, {:8.2}, {:8.2})", q[0] * 1e3, q[1] * 1e3, q[2] * 1e3);
    log.say("the points (the reference as posed; mm, the file's axes turned by the pose):".to_owned());
    for q in &f.points {
        let at = match (q.vertex, q.on) {
            (Some(v), Some((t, w))) => {
                let (src, uv) = s.address(t, w);
                format!("vertex {v}; quad {src} at ({:.2}, {:.2})", uv[0], uv[1])
            }
            (Some(v), None) => format!("vertex {v}"),
            (None, Some((t, w))) => {
                let (src, uv) = s.address(t, w);
                format!("on quad {src} at ({:.2}, {:.2}), moved {:.3} mm onto the surface", uv[0], uv[1], q.moved * 1e3)
            }
            (None, None) => "off the surface".to_owned(),
        };
        let note = if q.note.is_empty() { String::new() } else { format!("; {}", q.note) };
        log.say(format!("  {:<16} {}  {at}  [{}] {}{note}", q.key, mm(q.p), q.how.said(), q.name));
    }
    log.say("the landmark file's points beside the rules' points that name the same thing (printed, never used):".to_owned());
    for (key, k, said) in FILE_ALIKE {
        let a = f.p(key)?;
        let b = s.base[p.marks.get(k).map_err(|e| e.to_string())? as usize];
        let said = if said.is_empty() { String::new() } else { format!(" ({said})") };
        log.say(format!("  the file's {k:>2} to the rule's {key:<12} {:6.2} mm (dx {:+.2}, dy {:+.2}, dz {:+.2}){said}", dist(a, b) * 1e3, (b[0] - a[0]) * 1e3, (b[1] - a[1]) * 1e3, (b[2] - a[2]) * 1e3));
    }
    for q in &f.points {
        if let How::File(k) = q.how {
            let b = s.base[p.marks.get(k).map_err(|e| e.to_string())? as usize];
            log.say(format!("  the file's {k:>2} is the point {} itself; on the dense surface it stands {:.3} mm from the file's place (the subdivision's move)", q.key, dist(q.p, b) * 1e3));
        }
    }
    Ok(())
}

/// Steps 5 to 10, after the reference is prepared.
pub fn rest(p: Prepared, ins: Option<Inspected>, out: &Path, emit: &Path, log: &mut Log, written: &mut Vec<PathBuf>) -> Result<(), String> {
    let s0 = Surf::new(p.whole.clone(), p.r.pos.clone());
    tabulae::aids(&p, &s0, ins.as_ref(), out, log, written)?;
    let Some(ins) = ins else {
        return Err("no --inspect file: the aids to choose the tragion, the gonion, the ear's box and the nostril's rim are drawn; the run stops before the points".to_owned());
    };
    let rim = if ins.rim_estimate {
        let r = mensurae::rim_numbers(&p.r.nb, &p.r.pos, p.r.skin, &mensurae::normals(&s0), &ins.nostril_rim)?;
        log.say(format!(
            "the nostril's rim: ESTIMATE, by inspection: no loop met the rule; {} vertices, a closed chain of edges; every normal within {:.1} deg of straight down (bar 60: {}); the tube inside it {} vertices, {:.1} mm deep above the rim's mean height (bar more than 5: {})",
            ins.nostril_rim.len(),
            r.worst_deg,
            if r.worst_deg <= 60.0 { "met" } else { "not met" },
            r.tube,
            r.depth * 1e3,
            if r.depth > 0.005 { "met" } else { "not met" }
        ));
        r
    } else {
        mensurae::rim_check(&p.r.nb, &p.r.pos, p.r.skin, &mensurae::normals(&s0), &ins.nostril_rim, log)?
    };
    log.say("step 5, the points (the reference as read):".to_owned());
    let f0 = find(&p, &s0, &ins, log)?;
    log.say("step 6, the pose:".to_owned());
    let ours = ours(log)?;
    let (from, to, used) = pairs_for_pose(&f0, &ours)?;
    let pose = aptatio::pose(&from, &to).map_err(|e| e.to_string())?;
    log.say(format!(
        "the pose: the reference is turned {:+.3} deg about the tragion's axis (+ turns the top of the head forward), from {} points ({}); the fit's scale {:.4}, its miss {:.2} mm rms",
        pose.deg,
        used.len(),
        used.join(", "),
        pose.scale,
        pose.rms * 1e3
    ));
    // The turn about the tragion's axis (the line along x through the tragion and its mirror).
    let t = s0.dense.pos[ins.tragion as usize];
    let pivot = [0.0, t[1], t[2]];
    let turn = |q: V3| aptatio::turn_about_x(q, pivot, pose.deg);
    let mut dense = p.whole.clone();
    dense.pos = dense.pos.iter().map(|&q| turn(q)).collect();
    let s1 = Surf::new(dense, p.r.pos.iter().map(|&q| turn(q)).collect());
    log.say(format!("step 5 again, on the reference turned {:+.3} deg about the axis through y {:.2}, z {:.2} mm:", pose.deg, pivot[1] * 1e3, pivot[2] * 1e3));
    let f1 = find(&p, &s1, &ins, log)?;
    for q in &f1.points {
        if let Some(a) = f0.get(q.key) {
            let d = dist(turn(a.p), q.p);
            if d > 0.0002 {
                log.say(format!("  {} is {:.2} mm from its first reading turned (its rule reads the pose)", q.key, d * 1e3));
            }
        }
    }
    print_points(&p, &s1, &f1, log)?;
    let ball = mensurae::eyeball(&p, &s1, &f1, log)?;
    let numbers = mensurae::measures(&p, &s1, &f1, &ins, &ball, log)?;
    let posed = tabulae::Posed { ours: &ours, first: &f0, pose: &pose, used: &used, from: &from, to: &to };
    tabulae::sheets(&p, &s1, &f1, &ins, &numbers, &ball, &rim, &posed, out, log, written)?;
    tabulae::emit(&p, &s1, &f1, &ins, &numbers, &ball, &posed, pivot, emit, log, written)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::super::profilum::tests::{extruded, face_profile, PUT};
    use super::*;

    /// An ellipsoid of semi-axes `a` (x), `b` (y), `c` (z) about the origin: rows every 10 deg of
    /// latitude from -80 to 80, columns every 15 deg of longitude (column 0 at +z, 6 at +x, 12 at
    /// -z, on the midplane exactly), and a vertex at each pole (the top one last).
    fn ellipsoid(a: f64, b: f64, c: f64) -> (Vec<V3>, Vec<[u32; 3]>) {
        let (rows, cols) = (17usize, 24usize);
        let mut pos = Vec::new();
        for i in 0..rows {
            let lat = (-80.0 + 10.0 * i as f64).to_radians();
            for j in 0..cols {
                let lon = (15.0 * j as f64).to_radians();
                let x = if j % 12 == 0 { 0.0 } else { a * lat.cos() * lon.sin() };
                pos.push([x, b * lat.sin(), c * lat.cos() * lon.cos()]);
            }
        }
        let at = |i: usize, j: usize| (i * cols + j % cols) as u32;
        let mut tris = Vec::new();
        for i in 0..rows - 1 {
            for j in 0..cols {
                tris.push([at(i, j), at(i, j + 1), at(i + 1, j + 1)]);
                tris.push([at(i, j), at(i + 1, j + 1), at(i + 1, j)]);
            }
        }
        let (bottom, top) = (pos.len() as u32, pos.len() as u32 + 1);
        pos.push([0.0, -b, 0.0]);
        pos.push([0.0, b, 0.0]);
        for j in 0..cols {
            tris.push([bottom, at(0, j + 1), at(0, j)]);
            tris.push([top, at(rows - 1, j), at(rows - 1, j + 1)]);
        }
        (pos, tris)
    }

    #[test]
    fn the_rim_is_an_estimate_only_where_its_line_says_so() {
        let lines = "tragion_l 1\ngonion_l 2\near_box_l 0 1 0 1 0 1\n";
        let plain = Inspected::parse_for(&format!("{lines}nostril_rim_l 3 4 5 # the outermost loop\n"), 10).unwrap();
        assert!(!plain.rim_estimate);
        assert_eq!(plain.nostril_rim, vec![3, 4, 5]);
        let est = Inspected::parse_for(&format!("{lines}nostril_rim_l 3 4 5 # ESTIMATE, by inspection: no loop met the rule\n"), 10).unwrap();
        assert!(est.rim_estimate);
        assert_eq!(est.nostril_rim, vec![3, 4, 5]);
        // The word elsewhere in a comment, or on another line, makes no estimate.
        let other = Inspected::parse_for(&format!("# ESTIMATE\n{lines}nostril_rim_l 3 4 5 # not an ESTIMATE\n"), 10).unwrap();
        assert!(!other.rim_estimate);
    }

    #[test]
    fn a_board_point_is_the_boards_own_point_on_the_midplane_moved_onto_the_surface() {
        let fig = extruded(&face_profile(true), 45.0, 0.5, &|_| 0.0);
        let face = profilum::read(&fig, 0.0, 0.24);
        let near = Near::new(&fig.positions, &fig.tris, 0.004);
        let pts = board_points(&face, &near).unwrap();
        assert_eq!(pts.len(), 10);
        for (k, q) in pts.iter().enumerate() {
            assert_eq!(q.key, BOARD[k].0);
            let [z, y] = face.point(k).unwrap();
            // The board's place, (z, y) on the midplane, as (0, y, z); moved onto the surface.
            assert!((dist(q.p, [0.0, y, z]) - q.moved).abs() < 1e-12 && q.moved < 0.0005, "{}: moved {}", q.key, q.moved);
            assert!(q.p[0].abs() < 1e-9, "{}: off the midplane at x {}", q.key, q.p[0]);
            // And where the made profile put it (within the board's own 1 mm).
            let (_, put) = PUT.iter().find(|(i, _)| *i == k).unwrap();
            assert!((q.p[2] * 1e3 - put[0]).hypot(q.p[1] * 1e3 - put[1]) < 1.0, "{} at {:?}, put at {put:?}", q.key, q.p);
            assert!(matches!(q.how, How::Board(s) if s == BOARD[k].2));
        }
    }

    #[test]
    fn the_vertex_and_the_opisthocranion_on_a_made_ellipsoid() {
        let (a, b, c) = (0.075, 0.11, 0.095);
        let (pos, tris) = ellipsoid(a, b, c);
        // The vertex: the top pole, the last vertex.
        assert_eq!(highest(&pos), pos.len() - 1);
        // The opisthocranion with the glabella at the latitude 20 deg: the rearmost midline point
        // at that height or above is the back's vertex at 20 deg (the equator, further back, is
        // below it).
        let lat = 20f64.to_radians();
        let q = rearmost_midline(&pos, &tris, b * lat.sin()).unwrap();
        assert!(dist(q, [0.0, b * lat.sin(), -c * lat.cos()]) < 1e-12, "{q:?}");
        // With the glabella below the equator, the equator's back.
        let q = rearmost_midline(&pos, &tris, -0.01).unwrap();
        assert!(dist(q, [0.0, 0.0, -c]) < 1e-12, "{q:?}");
    }

    #[test]
    fn the_euryon_is_the_greatest_x_above_the_ears_top() {
        let (a, b, c) = (0.075, 0.11, 0.095);
        let (pos, _) = ellipsoid(a, b, c);
        // The ear's top at 5 deg: the greatest x above it is on the row at 10 deg, at +x.
        let v = greatest_x_above(&pos, b * 5f64.to_radians().sin()).unwrap();
        assert_eq!(v, 9 * 24 + 6);
        assert!((pos[v][0] - a * 10f64.to_radians().cos()).abs() < 1e-12);
        // Below the equator, the equator's.
        let v = greatest_x_above(&pos, -0.01).unwrap();
        assert!((pos[v][0] - a).abs() < 1e-12);
    }

    #[test]
    fn the_zygion_leaves_out_the_ears_box_and_what_lies_behind_the_tragion() {
        let tragion = [0.07, 0.0, 0.0];
        let lid_outer = [0.045, 0.02, 0.06];
        let ins = Inspected { ear_box: [0.06, 0.1, -0.03, 0.03, -0.03, 0.008], ..Inspected::default() };
        let pos = vec![
            [0.068, 0.005, 0.02],  // 0: the zygion
            [0.080, 0.000, 0.004], // 1: in the ear's box
            [0.075, 0.000, -0.01], // 2: behind the tragion (and in the box)
            [0.090, 0.020, 0.03],  // 3: more than 15 mm above the tragion
            [0.085, 0.000, 0.07],  // 4: before the outer lid end
            [0.060, -0.01, 0.03],  // 5: in the band, less x
        ];
        // The box is in the file's own frame: here the same as the posed one.
        assert_eq!(zygion(&pos, &pos, &ins, tragion, lid_outer), Some(0));
        // A vertex behind the tragion but outside the box is still left out.
        let mut p2 = pos.clone();
        p2[2] = [0.079, 0.0, -0.035];
        assert_eq!(zygion(&p2, &p2, &ins, tragion, lid_outer), Some(0));
        // The box read in the unposed frame: moved out of it there, the ear's vertex is taken.
        let mut unposed = pos.clone();
        unposed[1][2] = 0.02;
        assert_eq!(zygion(&pos, &unposed, &ins, tragion, lid_outer), Some(1));
    }

    /// A made nose as a height field across x every 0.25 mm (its columns off the board's samples by
    /// 0.1 mm, so that the cut's pieces end off them): a ridge 12 mm proud and, each side,
    /// a groove 4 mm deep and 3 mm wide whose middle lies `g(y)` out: 19 mm at y = 12 mm, half a
    /// millimetre less for each millimetre above or below (one level of the scan apart is two of
    /// the board's steps across, so the greatest is one level only). Rows every 0.1 mm.
    fn groove_out_at(y: f64) -> f64 {
        0.019 - 0.5 * (y - 0.012).abs()
    }

    fn made_nose() -> Figure {
        let (nx, ny) = (280usize, 320usize);
        let mut fig = Figure::default();
        for j in 0..=ny {
            // The rows stand off the levels the scan cuts at (every 0.5 mm from 0).
            let y = -0.004 + 0.00003 + j as f64 * 0.0001;
            let g = groove_out_at(y);
            for i in 0..=nx {
                let x = -0.0349 + i as f64 * 0.00025;
                let z = 0.012 * (-(x / 0.008).powi(2)).exp() - 0.004 * (-((x.abs() - g) / 0.003).powi(2)).exp();
                fig.positions.push([x, y, z]);
            }
        }
        let at = |i: usize, j: usize| (j * (nx + 1) + i) as u32;
        for j in 0..ny {
            for i in 0..nx {
                fig.tris.push([at(i, j), at(i + 1, j), at(i + 1, j + 1)]);
                fig.tris.push([at(i, j), at(i + 1, j + 1), at(i, j + 1)]);
            }
        }
        fig
    }

    #[test]
    fn the_alare_is_the_wings_side_by_the_groove_rule_at_the_level_where_it_is_greatest() {
        let fig = made_nose();
        let head = profilum::head(&fig, -0.002, 0.026);
        let ((al, h), wing) = alare(&fig.positions, &fig.tris, &head, 0.0, 0.024).unwrap();
        // Each level's wing is its groove's place, to the board's sampling (0.25 mm), and the walk
        // ends at the crossing itself: on one of the board's samples, not at a piece's far end.
        assert_eq!(wing.len(), 49);
        for &(dh, x) in &wing {
            assert!((x - groove_out_at(dh)).abs() <= 0.00026, "at {dh}: {x} against {}", groove_out_at(dh));
            let k = (x - 0.006) / 0.00025;
            assert!((k - k.round()).abs() < 1e-6, "at {dh}: {x} is not one of the board's samples");
        }
        // The alare: the greatest, 19 mm out, 12 mm up.
        assert!((al[0] - 0.019).abs() < 1e-9, "{al:?}");
        assert!((h - 0.012).abs() < 1e-12, "{h}");
        assert!((al[1] - h).abs() < 1e-12, "the alare lies on its level's cut");
    }

    #[test]
    fn board_points_finds_glabella_on_a_slanted_open_neck_head() {
        let fig = profilum::tests::slanted_open_neck_head();
        let (lo, hi) = fig.positions.iter().fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p[1]), b.max(p[1])));
        assert!(lo < -0.055, "synthetic head should extend to slanted front neck tip: {lo}");
        let lo_closed = profilum::closed_bottom(&fig, lo, hi);
        assert!(lo_closed > lo + 0.05, "closed_bottom should rise above slanted neck: {lo} -> {lo_closed}");
        let face = profilum::read(&fig, lo_closed, hi);
        assert!(face.points.missing.is_empty(), "{:?}", face.points.missing);
        let near = Near::new(&fig.positions, &fig.tris, 0.004);
        let pts = board_points(&face, &near).expect("board_points must find G and all 10 midline points");
        assert_eq!(pts.len(), BOARD.len());
        let gl = pts.iter().find(|p| p.key == "glabella").expect("glabella");
        assert!((gl.p[1] - 0.160).abs() < 0.001 && (gl.p[2] - 0.052).abs() < 0.001, "glabella at {:?}", gl.p);
    }
}
