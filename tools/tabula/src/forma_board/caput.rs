//! `tabula caput`: the reference face prepared for tracing (FORM_MEND_CAPUT C.2, "10a").
//!
//! ```text
//! tabula caput --ref FILE.glb --landmarks FILE.csv --skin-below N --face-below N
//!                  --out DIR --emit DIR [--inspect FILE]
//! ```
//!
//! It reads a reference head (a GLB that keeps its source's vertex order, triangles two by two),
//! checks it against the source's landmark file, recovers its quads, finds its open loops and the
//! rings about them, lays the lid's margin, the lips' contact lines, the corners' chains and the
//! red borders by rule, subdivides the whole skin twice and then takes the half `x >= 0`, finds
//! the anatomical points, fits the pose, measures the reference's sizes by their own definitions,
//! fits the eyeball's sphere, draws the sheets and writes the tables. The reference's files are
//! data: their paths come from the command line, and nothing of them goes into this repository.

mod aptatio;
mod mensurae;
pub(super) mod propinquus;
mod puncta;
mod subdivisio;
mod tabulae;
pub(super) mod textura;

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use super::sectio::Figure;
use super::{lectio, Refused};
use crate::cli;
use textura::{dist, length, V3};

const HELP: &str = "\
tabula caput: the reference face prepared for tracing (FORM_MEND_CAPUT C.2)

  tabula caput --ref FILE.glb --landmarks FILE.csv --skin-below N --face-below N
                   --out DIR --emit DIR [--inspect FILE]

  --ref         the reference's GLB: one mesh, its source's vertex order, each quad written as
                the triangles (a, b, c), (a, c, d), positions in metres.
  --landmarks   the source's 68 points: multipie_point_0based,vertex_index_0based,x,y,z, the
                coordinates in centimetres (the check of the units and the numbering).
  --skin-below  the skin is the vertices below this number (the reference's face and head).
  --face-below  of the skin, the face is the vertices below this number (a zone of the prints).
  --out         where the sheets go.
  --emit        where the tables go (the dense half surface, the points, the rings, the numbers,
                the pose, the eyeball).
  --inspect     the points chosen by inspection on the sheets (the tragion, the gonion, the ear's
                box, the nostril's rim): without it the run draws the aids to choose them on and
                stops before the pose.
";

/// The reader's limits on the side files.
const MAX_TEXT_BYTES: u64 = 1 << 20;
const MAX_MARKS: usize = 1000;
const MAX_VERTICES: u64 = 4_000_000;

/// The landmark file gives centimetres; the GLB metres.
pub const CM_PER_M: f64 = 100.0;
/// The landmark file numbers vertices from 0.
pub const INDEX_BASE: u32 = 0;
/// The check of the units and the numbering: each point within this, centimetres.
pub const MARK_TOLERANCE_CM: f64 = 1e-4;
/// Every skin vertex's mirror image lies within this of the skin, metres (C.2 step 2).
pub const MIRROR_TOLERANCE: f64 = 0.0002;
/// A vertex within this of `x = 0` is on the midplane, metres.
pub const MIDPLANE: f64 = 1e-6;

/// The MultiPIE scheme's points the rules read, by their numbers in the landmark file.
pub mod mp {
    pub const RIGHT_EYE: [usize; 6] = [36, 37, 38, 39, 40, 41];
    pub const LEFT_EYE: [usize; 6] = [42, 43, 44, 45, 46, 47];
    pub const LEFT_LID: [usize; 4] = [43, 44, 46, 47];
    pub const RIGHT_LID: [usize; 4] = [37, 38, 40, 41];
    pub const INNER_LIPS: [usize; 8] = [60, 61, 62, 63, 64, 65, 66, 67];
    pub const UPPER_INNER: [usize; 3] = [61, 62, 63];
    pub const LOWER_INNER: [usize; 3] = [65, 66, 67];
    pub const LOWER_BORDER: [usize; 7] = [48, 59, 58, 57, 56, 55, 54];
    pub const UPPER_BORDER: [usize; 7] = [48, 49, 50, 51, 52, 53, 54];
    pub const CHEILION_L: usize = 54;
    pub const CHEILION_R: usize = 48;
    pub const INNER_L: usize = 42;
    pub const OUTER_L: usize = 45;
    pub const INNER_R: usize = 39;
    pub const OUTER_R: usize = 36;
    pub const BORDER_UPPER_MID: usize = 51;
    pub const BORDER_LOWER_MID: usize = 57;
    pub const FIRST: usize = 0;
}

/// The licence's notice (C.9), in the header of every table written.
pub const NOTICE: &str = "\
Derived from generic_neutral_mesh of ICT FaceKit (USC Institute for Creative Technologies, Vision
and Graphics Lab; Li et al. 2020), under the MIT License:

Copyright (c) 2020 USC Institute for Creative Technologies

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the \"Software\"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED \"AS IS\", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.";

/// What the run prints, kept for `run.txt`.
#[derive(Default)]
pub struct Log {
    pub lines: Vec<String>,
}

impl Log {
    pub fn say(&mut self, s: impl Into<String>) {
        let s = s.into();
        println!("{s}");
        self.lines.push(s);
    }
    /// A held count or an expectation beside what was found.
    pub fn held(&mut self, what: &str, expected: &str, found: impl std::fmt::Display) {
        let found = found.to_string();
        let same = expected == found;
        self.say(format!("{what}: found {found}; the text expects {expected}{}", if same { "" } else { "  <-- DIFFERS" }));
    }
    /// A number beside the text's approximate expectation.
    pub fn about(&mut self, what: &str, expected: f64, found: f64, within: f64, more: &str) {
        let off = (found - expected).abs() > within;
        self.say(format!("{what}: found {found:.3}{more}; the text expects about {expected}{}", if off { "  <-- DIFFERS" } else { "" }));
    }
}

/// One row of the landmark file.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mark {
    pub point: usize,
    pub vertex: u32,
    pub cm: V3,
}

/// The landmark file's rows. Its header must be the one this reader knows.
pub fn parse_marks(text: &str) -> Result<Vec<Mark>, Refused> {
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let head = lines.next().unwrap_or_default().trim();
    if head != "multipie_point_0based,vertex_index_0based,x,y,z" {
        return Err(Refused::new("landmarks_header", format!("the landmark file's header is {head:?}, not multipie_point_0based,vertex_index_0based,x,y,z"), &[]));
    }
    let mut out = Vec::new();
    for (k, l) in lines.enumerate() {
        if out.len() >= MAX_MARKS {
            return Err(Refused::new("landmarks_too_many", format!("the landmark file has more than {MAX_MARKS} rows"), &[("limit", MAX_MARKS as f64)]));
        }
        let f: Vec<&str> = l.split(',').map(str::trim).collect();
        let bad = || Refused::new("landmarks_row", format!("row {} of the landmark file is not five numbers: {l:?}", k + 2), &[("row", (k + 2) as f64)]);
        if f.len() != 5 {
            return Err(bad());
        }
        let point: usize = f[0].parse().map_err(|_| bad())?;
        let vertex: u32 = f[1].parse().map_err(|_| bad())?;
        let c: Vec<f64> = f[2..].iter().map(|s| s.parse::<f64>()).collect::<Result<_, _>>().map_err(|_| bad())?;
        out.push(Mark { point, vertex, cm: [c[0], c[1], c[2]] });
    }
    Ok(out)
}

/// The check of the units and the numbering (C.1): each point's vertex, taken from
/// [`INDEX_BASE`], at its coordinates times [`CM_PER_M`], within [`MARK_TOLERANCE_CM`]. Returns
/// the worst miss (cm) and its point.
pub fn check_marks(pos: &[V3], marks: &[Mark]) -> Result<(f64, usize), Refused> {
    let mut worst = (0.0, 0);
    for m in marks {
        let Some(v) = m.vertex.checked_sub(INDEX_BASE).map(|v| v as usize).filter(|&v| v < pos.len()) else {
            return Err(Refused::new("landmark_vertex", format!("point {} names vertex {}, past the file's {} vertices", m.point, m.vertex, pos.len()), &[("point", m.point as f64)]));
        };
        let d = dist(textura::scale(pos[v], CM_PER_M), m.cm);
        if d > worst.0 {
            worst = (d, m.point);
        }
    }
    if worst.0 > MARK_TOLERANCE_CM {
        return Err(Refused::new(
            "landmarks_disagree",
            format!("point {} lies {:.6} cm from its vertex (times {CM_PER_M}), past {MARK_TOLERANCE_CM} cm: the units or the numbering are not the file's", worst.1, worst.0),
            &[("point", worst.1 as f64), ("cm", worst.0)],
        ));
    }
    Ok(worst)
}

/// The landmark file's points as vertices.
#[derive(Clone, Debug, Default)]
pub struct Marks {
    pub v: std::collections::BTreeMap<usize, u32>,
}

impl Marks {
    pub fn of(marks: &[Mark]) -> Marks {
        Marks { v: marks.iter().map(|m| (m.point, m.vertex - INDEX_BASE)).collect() }
    }
    pub fn get(&self, point: usize) -> Result<u32, Refused> {
        self.v.get(&point).copied().ok_or_else(|| Refused::new("landmark_missing", format!("the landmark file has no point {point}"), &[("point", point as f64)]))
    }
}

/// The skin as quads, its edges, its loops, and the eyeballs.
pub struct Reference {
    /// Every vertex of the file, metres.
    pub pos: Vec<V3>,
    // Staged for 10a3 sheets/tables.
    #[allow(dead_code)]
    pub tris: Vec<[u32; 3]>,
    pub skin: u32,
    pub quads: Vec<[u32; 4]>,
    pub nb: Vec<Vec<u32>>,
    /// The four loops: the left eye's, the right eye's, the mouth's and the neck's end.
    pub eye_l: Vec<u32>,
    pub eye_r: Vec<u32>,
    pub mouth: Vec<u32>,
    #[allow(dead_code)]
    pub neck: Vec<u32>,
    /// The eyeballs' vertices, the left one first.
    pub ball_l: Vec<u32>,
    #[allow(dead_code)]
    pub ball_r: Vec<u32>,
    /// The other closed parts near the left eye, not taken as its eyeball (the lead's ruling:
    /// their fits are printed beside the eyeball's, so a reader can see which is the white).
    pub others_l: Vec<Vec<u32>>,
    pub pupil_l: u32,
    pub pupil_r: u32,
}

fn centroid(pos: &[V3], vs: impl Iterator<Item = u32>) -> V3 {
    let (mut s, mut n) = ([0.0; 3], 0.0f64);
    for v in vs {
        s = textura::add(s, pos[v as usize]);
        n += 1.0;
    }
    textura::scale(s, 1.0 / n.max(1.0))
}

/// The connected parts of the triangles among the vertices from `from` on, each its vertices
/// ascending, in the order of their least vertex.
fn parts(n: usize, tris: &[[u32; 3]], from: u32) -> Vec<Vec<u32>> {
    let mut parent: Vec<u32> = (0..n as u32).collect();
    fn root(p: &mut [u32], mut v: u32) -> u32 {
        while p[v as usize] != v {
            p[v as usize] = p[p[v as usize] as usize];
            v = p[v as usize];
        }
        v
    }
    for t in tris.iter().filter(|t| t.iter().all(|&v| v >= from)) {
        for k in 1..3 {
            let (a, b) = (root(&mut parent, t[0]), root(&mut parent, t[k]));
            if a != b {
                parent[a.max(b) as usize] = a.min(b);
            }
        }
    }
    let mut groups: std::collections::BTreeMap<u32, Vec<u32>> = std::collections::BTreeMap::new();
    let used: std::collections::BTreeSet<u32> = tris.iter().filter(|t| t.iter().all(|&v| v >= from)).flatten().copied().collect();
    for v in used {
        let r = root(&mut parent, v);
        groups.entry(r).or_default().push(v);
    }
    groups.into_values().collect()
}

type EyeballParts = (Vec<u32>, u32, Vec<Vec<u32>>);

/// The eyeball by rule: of the parts outside the skin whose middle lies within 20 mm of the eye's
/// loop's middle, the closed one (no edge on one triangle) that comes furthest forward (the outer
/// surface, the white and the cornea: a closed part inside it is not the eyeball's skin); its pupil the
/// vertex of greatest `z` (the front pole, in the file's own frame).
fn eyeball(pos: &[V3], tris: &[[u32; 3]], all: &[Vec<u32>], eye: &[u32], log: &mut Log, side: &str) -> Result<EyeballParts, Refused> {
    let c = centroid(pos, eye.iter().copied());
    let near: Vec<&Vec<u32>> = all.iter().filter(|p| dist(centroid(pos, p.iter().copied()), c) < 0.020).collect();
    let mut closed = Vec::new();
    for p in &near {
        let set: std::collections::BTreeSet<u32> = p.iter().copied().collect();
        let mut edges: std::collections::BTreeMap<(u32, u32), usize> = std::collections::BTreeMap::new();
        for t in tris.iter().filter(|t| set.contains(&t[0])) {
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                *edges.entry((a.min(b), a.max(b))).or_default() += 1;
            }
        }
        let open = edges.values().filter(|&&n| n == 1).count();
        let front = *p.iter().max_by(|&&a, &&b| pos[a as usize][2].total_cmp(&pos[b as usize][2])).unwrap_or(&p[0]);
        let fit = aptatio::sphere(&p.iter().map(|&v| pos[v as usize]).collect::<Vec<_>>());
        log.say(format!(
            "  {side} eye: a part of {} vertices (from {}), {open} open edges; its frontmost vertex {front} at z {:.2} mm; its sphere r {:.2} mm, worst miss {:.3} mm",
            p.len(),
            p[0],
            pos[front as usize][2] * 1e3,
            fit.map_or(0.0, |s| s.radius * 1e3),
            fit.map_or(0.0, |s| s.worst * 1e3)
        ));
        if open == 0 {
            closed.push(*p);
        }
    }
    let front_z = |p: &&Vec<u32>| p.iter().map(|&v| pos[v as usize][2]).fold(f64::MIN, f64::max);
    let ball = closed.iter().max_by(|a, b| front_z(a).total_cmp(&front_z(b)).then(b[0].cmp(&a[0]))).ok_or_else(|| Refused::new("no_eyeball", format!("no closed part outside the skin lies within 20 mm of the {side} eye's loop"), &[]))?;
    let pupil = *ball.iter().max_by(|&&a, &&b| pos[a as usize][2].total_cmp(&pos[b as usize][2]).then(b.cmp(&a))).unwrap_or(&ball[0]);
    let others = closed.iter().filter(|p| p[0] != ball[0]).map(|p| (*p).clone()).collect();
    Ok(((*ball).clone(), pupil, others))
}

/// The subject's left is at +X (C.2 step 1): the file's point 0 at `x < 0` and the left
/// eyeball's pole at `x > 0`.
pub fn sides(first: V3, pupil_l: V3) -> Result<(), Refused> {
    if first[0] < 0.0 && pupil_l[0] > 0.0 {
        Ok(())
    } else {
        Err(Refused::new(
            "sides_swapped",
            format!("the file's point 0 is at x {:.4} m and the left eyeball's pole at x {:.4} m, where the subject's left is at +X: point 0 at x < 0, the left pole at x > 0", first[0], pupil_l[0]),
            &[("first_x", first[0]), ("pupil_l_x", pupil_l[0])],
        ))
    }
}

impl Reference {
    /// Step 1: the skin's quads, edges and loops; the loops named by the landmark file's points
    /// nearest each; the eyeballs.
    pub fn read(fig: Figure, skin: u32, marks: &Marks, log: &mut Log) -> Result<Reference, Refused> {
        if skin as usize > fig.positions.len() {
            return Err(Refused::new("skin_past_the_file", format!("--skin-below {skin} is past the file's {} vertices", fig.positions.len()), &[("skin", f64::from(skin))]));
        }
        let quads = textura::pair(&fig.tris, skin)?;
        let e = textura::edges(&quads);
        textura::manifold(&e)?;
        let lps = textura::loops(&e)?;
        log.held("quads of the skin", "11144", quads.len());
        log.say(format!("edges of the skin: {}; none on three faces", e.len()));
        let sizes: Vec<String> = lps.iter().map(|l| format!("{} (from {})", l.len(), l[0])).collect();
        log.say(format!("open loops: {}", sizes.join(", ")));
        let pos = fig.positions;
        // Each loop is named by the landmark file's points nearest its middle.
        let mid = |pts: &[usize]| -> Result<V3, Refused> { Ok(centroid(&pos, pts.iter().map(|&p| marks.get(p)).collect::<Result<Vec<u32>, _>>()?.into_iter())) };
        let (le, re, mo) = (mid(&mp::LEFT_EYE)?, mid(&mp::RIGHT_EYE)?, mid(&mp::INNER_LIPS)?);
        let nearest = |c: V3, taken: &[usize]| -> Option<usize> {
            (0..lps.len()).filter(|k| !taken.contains(k)).min_by(|&a, &b| dist(centroid(&pos, lps[a].iter().copied()), c).total_cmp(&dist(centroid(&pos, lps[b].iter().copied()), c)))
        };
        let missing = || Refused::new("loops_missing", format!("the skin has {} open loops, where the eyes, the mouth and the neck's end make four", lps.len()), &[("loops", lps.len() as f64)]);
        let kl = nearest(le, &[]).ok_or_else(missing)?;
        let kr = nearest(re, &[kl]).ok_or_else(missing)?;
        let km = nearest(mo, &[kl, kr]).ok_or_else(missing)?;
        let rest: Vec<usize> = (0..lps.len()).filter(|k| ![kl, kr, km].contains(k)).collect();
        let kn = *rest.first().ok_or_else(missing)?;
        log.held("loops", "4", lps.len());
        log.held("the left eye's loop (vertices, from)", "42 from 6548", format!("{} from {}", lps[kl].len(), lps[kl][0]));
        log.held("the right eye's loop (vertices, from)", "42 from 6590", format!("{} from {}", lps[kr].len(), lps[kr][0]));
        log.held("the mouth's loop (vertices, from)", "74 from 6632", format!("{} from {}", lps[km].len(), lps[km][0]));
        log.held("the neck's end (vertices, from)", "54 from 10652", format!("{} from {}", lps[kn].len(), lps[kn][0]));
        let nb = textura::neighbours(skin as usize, &e);
        let all = parts(pos.len(), &fig.tris, skin);
        log.say(format!("parts outside the skin: {}", all.len()));
        let (ball_l, pupil_l, others_l) = eyeball(&pos, &fig.tris, &all, &lps[kl], log, "left")?;
        let (ball_r, pupil_r, _) = eyeball(&pos, &fig.tris, &all, &lps[kr], log, "right")?;
        log.held("the left eyeball's front pole (pupil)", "21458", pupil_l);
        log.say(format!("the left eyeball: {} vertices from {}; the right: {} from {} (pole {pupil_r})", ball_l.len(), ball_l[0], ball_r.len(), ball_r[0]));
        sides(pos[marks.get(mp::FIRST)? as usize], pos[pupil_l as usize])?;
        log.say(format!("the subject's left at +X: the file's point 0 at x {:.2} mm, the left pole at x {:.2} mm", pos[marks.get(mp::FIRST)? as usize][0] * 1e3, pos[pupil_l as usize][0] * 1e3));
        Ok(Reference {
            tris: fig.tris,
            skin,
            quads,
            nb,
            eye_l: lps[kl].clone(),
            eye_r: lps[kr].clone(),
            mouth: lps[km].clone(),
            neck: lps[kn].clone(),
            ball_l,
            others_l,
            ball_r,
            pupil_l,
            pupil_r,
            pos,
        })
    }

    pub fn skin_pos(&self) -> &[V3] {
        &self.pos[..self.skin as usize]
    }

    pub fn skin_tris(&self) -> Vec<[u32; 3]> {
        self.quads.iter().flat_map(|q| [[q[0], q[1], q[2]], [q[0], q[2], q[3]]]).collect()
    }
}

/// Step 2: the worst distance of a skin vertex's mirror image from the skin (metres), and the
/// vertex; refused past [`MIRROR_TOLERANCE`].
pub fn mirror(pos: &[V3], tris: &[[u32; 3]]) -> Result<(f64, u32), Refused> {
    let near = propinquus::Near::new(pos, tris, 0.006);
    let mut worst = (0.0, 0u32);
    for (v, p) in pos.iter().enumerate() {
        let m = [-p[0], p[1], p[2]];
        let d = near.nearest(m, 0.01).map_or(0.01, |h| h.d);
        if d > worst.0 {
            worst = (d, v as u32);
        }
    }
    if worst.0 > MIRROR_TOLERANCE {
        return Err(Refused::new(
            "not_mirrored",
            format!("vertex {}'s mirror image lies {:.3} mm from the skin, past {:.1} mm", worst.1, worst.0 * 1e3, MIRROR_TOLERANCE * 1e3),
            &[("vertex", f64::from(worst.1)), ("mm", worst.0 * 1e3)],
        ));
    }
    Ok(worst)
}

/// Step 3's lines.
#[derive(Clone, Debug, Default)]
pub struct Lines {
    pub eye_rings: Vec<Option<u32>>,
    pub eye_rings_r: Vec<Option<u32>>,
    pub mouth_rings: Vec<Option<u32>>,
    pub margin_ring: u32,
    /// The lid's margin as a cycle, its inner and outer ends, its upper and lower arcs (each from
    /// the inner end to the outer).
    pub margin: Vec<u32>,
    pub margin_ends: (u32, u32),
    pub margin_upper: Vec<u32>,
    pub margin_lower: Vec<u32>,
    pub margin_r: Vec<u32>,
    pub upper_ring: u32,
    pub lower_ring: u32,
    /// Each lip's contact arc from its midline vertex to its ring's lateral end (+X), and the
    /// corner's chain from there to the cheilion.
    pub upper_arc: Vec<u32>,
    pub lower_arc: Vec<u32>,
    pub upper_chain: Vec<u32>,
    pub lower_chain: Vec<u32>,
    pub chains_meet: u32,
    /// The vermilion's borders, the right cheilion to the left, each the shortest paths between
    /// consecutive file points.
    pub border_upper: Vec<u32>,
    pub border_lower: Vec<u32>,
    // Staged for 10a3 sheets/tables.
    #[allow(dead_code)]
    pub nostril_rim: Vec<u32>,
}

/// The ring all of `vs` lie on, or `None`.
fn one_ring(rings: &[Option<u32>], vs: &[u32]) -> Option<u32> {
    let r = rings.get(*vs.first()? as usize).copied()??;
    vs.iter().all(|&v| rings.get(v as usize).copied().flatten() == Some(r)).then_some(r)
}

/// A cycle's two ends by `x`: its least and its greatest (the lower vertex number on a tie).
fn ends_by_x(pos: &[V3], cyc: &[u32]) -> (u32, u32) {
    let x = |v: u32| pos[v as usize][0];
    let lo = cyc.iter().copied().min_by(|&a, &b| x(a).total_cmp(&x(b)).then(a.cmp(&b))).unwrap_or(0);
    let hi = cyc.iter().copied().min_by(|&a, &b| x(b).total_cmp(&x(a)).then(a.cmp(&b))).unwrap_or(0);
    (lo, hi)
}

fn mean_y(pos: &[V3], vs: &[u32]) -> f64 {
    vs.iter().map(|&v| pos[v as usize][1]).sum::<f64>() / vs.len().max(1) as f64
}

/// The arcs of a ring between its ends by `x`: (upper, lower), each from the least `x` to the
/// greatest.
fn upper_lower(pos: &[V3], cyc: &[u32]) -> Option<(Vec<u32>, Vec<u32>)> {
    let (lo, hi) = ends_by_x(pos, cyc);
    let (a, b) = textura::arcs(cyc, lo, hi)?;
    Some(if mean_y(pos, &a) >= mean_y(pos, &b) { (a, b) } else { (b, a) })
}

/// The part of an arc (from its least `x` to its greatest) from its midline vertex (on the
/// midplane, or else the nearest to it) to its end at +X.
fn from_midline(pos: &[V3], arc: &[u32]) -> Vec<u32> {
    let k = (0..arc.len()).min_by(|&a, &b| pos[arc[a] as usize][0].abs().total_cmp(&pos[arc[b] as usize][0].abs()).then(a.cmp(&b))).unwrap_or(0);
    arc[k..].to_vec()
}

/// The corner's chain (r2, change 2): the shortest path over edges, by length, from the lip's
/// arc's lateral end to the cheilion.
pub fn corner_chain(pos: &[V3], nb: &[Vec<u32>], arc: &[u32], cheilion: u32) -> Option<Vec<u32>> {
    textura::shortest(pos, nb, *arc.last()?, cheilion)
}

/// A path through the points `pts` in turn, each stretch the shortest over edges by length.
#[allow(dead_code)] // Staged for 10a3 sheets/tables.
pub fn through(pos: &[V3], nb: &[Vec<u32>], pts: &[u32]) -> Option<Vec<u32>> {
    let mut out = vec![*pts.first()?];
    for w in pts.windows(2) {
        let p = textura::shortest(pos, nb, w[0], w[1])?;
        out.extend_from_slice(&p[1..]);
    }
    Some(out)
}

/// The least distance from `p` to a polyline's segments.
fn to_polyline(pos: &[V3], p: V3, line: &[u32]) -> f64 {
    line.windows(2)
        .map(|w| {
            let (a, b) = (pos[w[0] as usize], pos[w[1] as usize]);
            let ab = textura::sub(b, a);
            let t = (textura::dot(textura::sub(p, a), ab) / textura::dot(ab, ab).max(1e-30)).clamp(0.0, 1.0);
            dist(p, textura::add(a, textura::scale(ab, t)))
        })
        .fold(f64::MAX, f64::min)
}

fn ring_name(r: Option<u32>) -> String {
    r.map_or_else(|| "far".to_owned(), |r| r.to_string())
}

/// Step 3: the rings and the lines laid on them, by rule; every expectation printed beside.
pub fn lines(r: &Reference, marks: &Marks, log: &mut Log) -> Result<Lines, Refused> {
    let pos = r.skin_pos();
    let nb = &r.nb;
    let mut l = Lines { eye_rings: textura::rings(nb, &r.eye_l, 40), eye_rings_r: textura::rings(nb, &r.eye_r, 40), mouth_rings: textura::rings(nb, &r.mouth, 40), ..Lines::default() };
    let counts = |rings: &[Option<u32>], n: u32| -> String { (0..=n).map(|k| textura::ring_members(rings, k).len().to_string()).collect::<Vec<_>>().join(", ") };
    log.held("the left eye's rings 0 to 5 (vertices each)", "42, 42, 42, 44, 46, 48", counts(&l.eye_rings, 5));
    log.held("the mouth's rings 0 to 14 (vertices each)", &["74"; 15].join(", "), counts(&l.mouth_rings, 14));
    let loops_of = |rings: &[Option<u32>], n: u32| -> String { (0..=n).map(|k| if textura::cycle(nb, &textura::ring_members(rings, k)).is_some() { "loop" } else { "no" }).collect::<Vec<_>>().join(", ") };
    log.say(format!("the left eye's rings 0 to 5 as edge loops: {}", loops_of(&l.eye_rings, 5)));
    log.say(format!("the mouth's rings 0 to 16 as edge loops: {}", loops_of(&l.mouth_rings, 16)));
    // The lid's margin: the eye's ring that carries the file's lid points.
    let get = |p: usize| marks.get(p);
    let lid: Vec<u32> = mp::LEFT_LID.iter().map(|&p| get(p)).collect::<Result<_, _>>()?;
    let ring_list = |rings: &[Option<u32>], vs: &[u32]| vs.iter().map(|&v| ring_name(rings[v as usize])).collect::<Vec<_>>().join(", ");
    let m = one_ring(&l.eye_rings, &lid).ok_or_else(|| Refused::new("lid_points_not_on_one_ring", format!("the file's lid points 43, 44, 46, 47 lie on the left eye's rings {}", ring_list(&l.eye_rings, &lid)), &[]))?;
    log.held("the lid's margin: the left eye's ring of the file's 43, 44, 46, 47", "2", m);
    let lid_r: Vec<u32> = mp::RIGHT_LID.iter().map(|&p| get(p)).collect::<Result<_, _>>()?;
    let mr = one_ring(&l.eye_rings_r, &lid_r).ok_or_else(|| Refused::new("lid_points_not_on_one_ring", format!("the file's lid points 37, 38, 40, 41 lie on the right eye's rings {}", ring_list(&l.eye_rings_r, &lid_r)), &[]))?;
    log.held("the lid's margin: the right eye's ring of the file's 37, 38, 40, 41", "2", mr);
    l.margin_ring = m;
    l.margin = textura::cycle(nb, &textura::ring_members(&l.eye_rings, m)).ok_or_else(|| Refused::new("margin_not_a_loop", format!("the left eye's ring {m} is no edge loop"), &[]))?;
    l.margin_r = textura::cycle(nb, &textura::ring_members(&l.eye_rings_r, mr)).ok_or_else(|| Refused::new("margin_not_a_loop", format!("the right eye's ring {mr} is no edge loop"), &[]))?;
    l.margin_ends = ends_by_x(pos, &l.margin);
    let (up, lo) = upper_lower(pos, &l.margin).ok_or_else(|| Refused::new("margin_arcs", "the margin's ends are not on it".to_owned(), &[]))?;
    l.margin_upper = up;
    l.margin_lower = lo;
    log.say(format!(
        "the left margin: {} vertices; inner end {} and outer end {}; upper arc {} vertices, lower {}",
        l.margin.len(),
        l.margin_ends.0,
        l.margin_ends.1,
        l.margin_upper.len(),
        l.margin_lower.len()
    ));
    let (il, ir) = (get(mp::INNER_L)?, get(mp::INNER_R)?);
    log.held("the file's inner corners 42 and 39: their rings", "7, 7", format!("{}, {}", ring_name(l.eye_rings[il as usize]), ring_name(l.eye_rings_r[ir as usize])));
    log.about("the inner corner 42 to the margin's inner end (mm)", 3.6, dist(pos[il as usize], pos[l.margin_ends.0 as usize]) * 1e3, 0.3, "");
    // The lips' slit, each lip by itself (r2, change 3).
    let upper: Vec<u32> = mp::UPPER_INNER.iter().map(|&p| get(p)).collect::<Result<_, _>>()?;
    let lower: Vec<u32> = mp::LOWER_INNER.iter().map(|&p| get(p)).collect::<Result<_, _>>()?;
    let ru = one_ring(&l.mouth_rings, &upper).ok_or_else(|| Refused::new("lip_points_not_on_one_ring", format!("the file's upper inner-lip points 61, 62, 63 lie on the mouth's rings {}", ring_list(&l.mouth_rings, &upper)), &[]))?;
    let rl = one_ring(&l.mouth_rings, &lower).ok_or_else(|| Refused::new("lip_points_not_on_one_ring", format!("the file's lower inner-lip points 65, 66, 67 lie on the mouth's rings {}", ring_list(&l.mouth_rings, &lower)), &[]))?;
    log.held("the upper lip's contact ring (of 61, 62, 63)", "8", ru);
    log.held("the lower lip's contact ring (of 65, 66, 67)", "7", rl);
    l.upper_ring = ru;
    l.lower_ring = rl;
    let ring_cycle = |k: u32| textura::cycle(nb, &textura::ring_members(&l.mouth_rings, k)).ok_or_else(|| Refused::new("lip_ring_not_a_loop", format!("the mouth's ring {k} is no edge loop"), &[]));
    let (cu, cl) = (ring_cycle(ru)?, ring_cycle(rl)?);
    let arcs_err = || Refused::new("lip_arcs", "a lip ring's ends are not on it".to_owned(), &[]);
    let upper_arc = upper_lower(pos, &cu).ok_or_else(arcs_err)?.0;
    let lower_arc = upper_lower(pos, &cl).ok_or_else(arcs_err)?.1;
    for (name, arc, pts) in [("upper", &upper_arc, &upper), ("lower", &lower_arc, &lower)] {
        if let Some(v) = pts.iter().find(|v| !arc.contains(v)) {
            return Err(Refused::new("lip_point_off_its_arc", format!("the file's {name} inner-lip vertex {v} is not on its ring's {name} arc"), &[("vertex", f64::from(*v))]));
        }
    }
    l.upper_arc = from_midline(pos, &upper_arc);
    l.lower_arc = from_midline(pos, &lower_arc);
    let cheilion = get(mp::CHEILION_L)?;
    let chain_err = || Refused::new("no_corner_chain", "no path over edges joins a lip's lateral end and the cheilion".to_owned(), &[]);
    l.upper_chain = corner_chain(pos, nb, &l.upper_arc, cheilion).ok_or_else(chain_err)?;
    l.lower_chain = corner_chain(pos, nb, &l.lower_arc, cheilion).ok_or_else(chain_err)?;
    l.chains_meet = *l.upper_chain.iter().find(|v| l.lower_chain.contains(v)).unwrap_or(&cheilion);
    log.say(format!(
        "the upper arc: {} vertices from the midline's {} to ring {ru}'s lateral end {}; its chain to the cheilion {cheilion}: {} vertices, {:.2} mm (ring {} at its end)",
        l.upper_arc.len(),
        l.upper_arc[0],
        l.upper_arc.last().unwrap_or(&0),
        l.upper_chain.len(),
        length(pos, &l.upper_chain) * 1e3,
        ring_name(l.mouth_rings[cheilion as usize]),
    ));
    log.say(format!(
        "the lower arc: {} vertices from the midline's {} to ring {rl}'s lateral end {}; its chain: {} vertices, {:.2} mm",
        l.lower_arc.len(),
        l.lower_arc[0],
        l.lower_arc.last().unwrap_or(&0),
        l.lower_chain.len(),
        length(pos, &l.lower_chain) * 1e3,
    ));
    log.say(format!("the two chains first share vertex {} (ring {}), {:.2} mm from the cheilion", l.chains_meet, ring_name(l.mouth_rings[l.chains_meet as usize]), dist(pos[l.chains_meet as usize], pos[cheilion as usize]) * 1e3));
    let shared: Vec<u32> = l.upper_chain.iter().copied().filter(|v| l.lower_chain.contains(v)).collect();
    log.say(format!(
        "the vertices the two lips' chains share: {} of the upper chain's {} ({}){}",
        shared.len(),
        l.upper_chain.len(),
        shared.iter().map(u32::to_string).collect::<Vec<_>>().join(" "),
        if shared.len() == l.upper_chain.len() { ": the lips' chains share the upper lip's whole chain" } else { "" }
    ));
    // The greatest x of each ring, the rule review 2 refused: printed for the record.
    let greatest: Vec<u32> = (rl.min(ru)..=13).map(|k| *textura::ring_members(&l.mouth_rings, k).iter().max_by(|a, b| pos[**a as usize][0].total_cmp(&pos[**b as usize][0])).unwrap_or(&0)).collect();
    log.say(format!("(refused rule, for the record: the greatest x of rings {} to 13 is {:?}; ring 13's lies {:.2} mm from the cheilion)", rl.min(ru), greatest, dist(pos[*greatest.last().unwrap_or(&0) as usize], pos[cheilion as usize]) * 1e3));
    let gap_u = l.upper_arc.iter().map(|&v| to_polyline(pos, pos[v as usize], &l.lower_arc)).fold(0.0, f64::max);
    let gap_l = l.lower_arc.iter().map(|&v| to_polyline(pos, pos[v as usize], &l.upper_arc)).fold(0.0, f64::max);
    let nearest_pair = l.upper_arc.iter().flat_map(|&a| l.lower_arc.iter().map(move |&b| (a, b))).map(|(a, b)| (dist(pos[a as usize], pos[b as usize]), a, b)).fold((f64::MAX, 0, 0), |x, y| if y.0 < x.0 { y } else { x });
    let vv = |a: &[u32], b: &[u32]| a.iter().map(|&v| b.iter().map(|&w| dist(pos[v as usize], pos[w as usize])).fold(f64::MAX, f64::min)).fold(0.0, f64::max);
    log.say(format!(
        "along the slit, the two arcs at most apart: {:.3} mm from a vertex to the other arc's line, {:.3} mm from a vertex to the other arc's nearest vertex; the text expects about 1.2 (bar 1.5){}",
        gap_u.max(gap_l) * 1e3,
        vv(&l.upper_arc, &l.lower_arc).max(vv(&l.lower_arc, &l.upper_arc)) * 1e3,
        if (vv(&l.upper_arc, &l.lower_arc).max(vv(&l.lower_arc, &l.upper_arc)) * 1e3 - 1.2).abs() > 0.2 { "  <-- DIFFERS" } else { "" }
    ));
    log.about("the pair across the slit at the midline (mm)", 0.81, dist(pos[l.upper_arc[0] as usize], pos[l.lower_arc[0] as usize]) * 1e3, 0.1, &format!(" ({} to {})", l.upper_arc[0], l.lower_arc[0]));
    log.say(format!("the nearest pair across the slit anywhere: {:.3} mm ({} to {})", nearest_pair.0 * 1e3, nearest_pair.1, nearest_pair.2));
    if gap_u.max(gap_l) > 0.0015 {
        return Err(Refused::new("slit_too_wide", format!("the lips' two arcs lie {:.2} mm apart somewhere, past 1.5 mm", gap_u.max(gap_l) * 1e3), &[("mm", gap_u.max(gap_l) * 1e3)]));
    }
    // The vermilion's borders (r2, change 6).
    for (name, pts, target) in [("lower", &mp::LOWER_BORDER[..], &mut l.border_lower), ("upper", &mp::UPPER_BORDER[..], &mut l.border_upper)] {
        let vs: Vec<u32> = pts.iter().map(|&p| get(p)).collect::<Result<_, _>>()?;
        let mut path = vec![vs[0]];
        for (k, w) in vs.windows(2).enumerate() {
            let p = textura::shortest(pos, nb, w[0], w[1]).ok_or_else(chain_err)?;
            let rings: std::collections::BTreeSet<String> = p.iter().map(|&v| ring_name(l.mouth_rings[v as usize])).collect();
            log.say(format!(
                "  the {name} border, {} to {}: {} vertices on rings {}; length over the straight distance {:.3}",
                pts[k],
                pts[k + 1],
                p.len(),
                rings.into_iter().collect::<Vec<_>>().join(" "),
                length(pos, &p) / dist(pos[w[0] as usize], pos[w[1] as usize])
            ));
            path.extend_from_slice(&p[1..]);
        }
        let ends = format!("{}, {}", ring_name(l.mouth_rings[vs[0] as usize]), ring_name(l.mouth_rings[*vs.last().unwrap_or(&0) as usize]));
        log.held(&format!("the {name} border's ends' rings (48, 54)"), "13, 13", ends);
        *target = path;
    }
    let mid_lower = get(mp::BORDER_LOWER_MID)?;
    log.held("the lower border's middle (57): ring", "12", ring_name(l.mouth_rings[mid_lower as usize]));
    Ok(l)
}

/// What the run is asked.
struct Request {
    glb: PathBuf,
    marks: PathBuf,
    skin: u32,
    face: u32,
    out: PathBuf,
    emit: PathBuf,
    inspect: Option<PathBuf>,
}

fn parse(mut a: cli::Args) -> Result<Request, String> {
    if a.flag("--help") || a.flag("-h") {
        return Err(String::new());
    }
    let need = |v: Option<String>, n: &str| v.ok_or_else(|| format!("{n} is needed"));
    let glb = PathBuf::from(need(a.value("--ref")?, "--ref")?);
    let marks = PathBuf::from(need(a.value("--landmarks")?, "--landmarks")?);
    let skin = a.number("--skin-below", 0)?;
    let face = a.number("--face-below", 0)?;
    if skin == 0 || skin > MAX_VERTICES || face == 0 || face > skin {
        return Err(format!("--skin-below takes 1 to {MAX_VERTICES} and --face-below 1 to the skin's; given {skin} and {face}"));
    }
    let out = PathBuf::from(need(a.value("--out")?, "--out")?);
    let emit = PathBuf::from(need(a.value("--emit")?, "--emit")?);
    let inspect = a.value("--inspect")?.map(PathBuf::from);
    a.done()?;
    Ok(Request { glb, marks, skin: skin as u32, face: face as u32, out, emit, inspect })
}

fn read_text(p: &Path) -> Result<String, String> {
    let meta = std::fs::metadata(p).map_err(|e| format!("{}: {e}", p.display()))?;
    if meta.len() > MAX_TEXT_BYTES {
        return Err(format!("{}: {} bytes; the limit is {MAX_TEXT_BYTES}", p.display(), meta.len()));
    }
    std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))
}

pub fn main(args: cli::Args) -> i32 {
    let req = match parse(args) {
        Ok(r) => r,
        Err(e) => {
            println!("{e}\n\n{HELP}");
            return 2;
        }
    };
    match run(&req) {
        Ok(()) => 0,
        Err(e) => {
            println!("caput: {e}");
            1
        }
    }
}

/// Steps 1 to 4: the reference read, checked and subdivided.
pub struct Prepared {
    pub r: Reference,
    pub marks: Marks,
    pub lines: Lines,
    pub whole: subdivisio::Dense,
    // Staged for 10a3 sheets/tables.
    #[allow(dead_code)]
    pub half: subdivisio::Dense,
}

/// Reads and prepares the reference (steps 1 to 4).
fn prepare(glb: &Path, marks_path: &Path, skin: u32, face: u32, log: &mut Log) -> Result<Prepared, String> {
    let g = lectio::open(glb)?;
    if g.instances.len() != 1 {
        return Err(format!("the file places {} meshes, where the reference is one", g.instances.len()));
    }
    let (fig, notes) = g.figure(&[0])?;
    for n in notes {
        log.say(format!("reader: {n}"));
    }
    log.say(format!("read: {} vertices, {} triangles", fig.positions.len(), fig.tris.len()));
    let rows = parse_marks(&read_text(marks_path)?)?;
    let (worst, at) = check_marks(&fig.positions, &rows)?;
    log.held("the landmark file's points", "68", rows.len());
    log.say(format!("the landmark file's check: every point's vertex times {CM_PER_M} within {worst:.2e} cm of its coordinates (worst at point {at}; the bar {MARK_TOLERANCE_CM} cm)"));
    let marks = Marks::of(&rows);
    log.say(format!("  point 30 is vertex {}: {:?} m against {:?} cm", marks.get(30)?, fig.positions[marks.get(30)? as usize], rows.iter().find(|m| m.point == 30).map(|m| m.cm)));
    let r = Reference::read(fig, skin, &marks, log)?;
    let tris = r.skin_tris();
    let (w, v) = mirror(r.skin_pos(), &tris)?;
    log.about("the worst mirror image's distance from the skin (mm; bar 0.2)", 0.052, w * 1e3, 0.05, &format!(" at vertex {v}"));
    let on_mid = r.skin_pos().iter().filter(|p| p[0].abs() <= MIDPLANE).count();
    log.say(format!("skin vertices on the midplane (within 1e-6 m): {on_mid}"));
    let lines = lines(&r, &marks, log)?;
    let (whole, half) = subdivisio::dense_half(r.skin_pos(), &r.quads);
    log.say(format!("dense (twice subdivided, the whole skin): {} vertices, {} quads; the half x >= 0: {} quads", whole.pos.len(), whole.quads.len(), half.quads.len()));
    // How far the old vertices moved, by zone.
    type ZoneFilter<'a> = (&'static str, Box<dyn Fn(usize) -> bool + 'a>);
    let ln = &lines;
    let zones: [ZoneFilter<'_>; 5] = [
        ("the face", Box::new(move |v: usize| v < face as usize)),
        ("the head and neck", Box::new(move |v: usize| v >= face as usize)),
        ("the eyes (rings 0 to 8)", Box::new(move |v: usize| ln.eye_rings[v].is_some_and(|k| k <= 8) || ln.eye_rings_r[v].is_some_and(|k| k <= 8))),
        ("the mouth (rings 0 to 16)", Box::new(move |v: usize| ln.mouth_rings[v].is_some_and(|k| k <= 16))),
        ("the face less the eyes and the mouth", Box::new(move |v: usize| v < face as usize && !ln.eye_rings[v].is_some_and(|k| k <= 8) && !ln.eye_rings_r[v].is_some_and(|k| k <= 8) && !ln.mouth_rings[v].is_some_and(|k| k <= 16))),
    ];
    for (name, f) in &zones {
        let mut d: Vec<f64> = (0..skin as usize).filter(|&v| f(v)).map(|v| dist(r.pos[v], whole.pos[v]) * 1e3).collect();
        d.sort_by(f64::total_cmp);
        if d.is_empty() {
            continue;
        }
        let mean = d.iter().sum::<f64>() / d.len() as f64;
        let p95 = d[((d.len() - 1) as f64 * 0.95).round() as usize];
        log.say(format!("  the old vertices moved, {name}: {} vertices, mean {mean:.3} mm, 95th hundredth {p95:.3}, greatest {:.3} (the text expects under 0.1 on the face)", d.len(), d.last().unwrap_or(&0.0)));
    }
    drop(zones);
    Ok(Prepared { r, marks, lines, whole, half })
}

fn run(req: &Request) -> Result<(), String> {
    let mut log = Log::default();
    log.say(format!("tabula caput (FORM_MEND_CAPUT C.2): the reference {}", super::file_name_of(&req.glb)));
    let prep = prepare(&req.glb, &req.marks, req.skin, req.face, &mut log)?;
    std::fs::create_dir_all(&req.out).map_err(|e| format!("{}: {e}", req.out.display()))?;
    std::fs::create_dir_all(&req.emit).map_err(|e| format!("{}: {e}", req.emit.display()))?;
    let inspected = match &req.inspect {
        Some(p) => Some(puncta::Inspected::parse(&read_text(p)?, &prep)?),
        None => None,
    };
    let mut written = Vec::new();
    let result = puncta::rest(prep, inspected, &req.out, &req.emit, &mut log, &mut written);
    let mut txt = String::new();
    let _ = writeln!(txt, "{NOTICE}\n");
    for l in &log.lines {
        let _ = writeln!(txt, "{l}");
    }
    if let Err(e) = &result {
        let _ = writeln!(txt, "STOPPED: {e}");
    }
    let p = req.emit.join("run.txt");
    std::fs::write(&p, txt).map_err(|e| format!("{}: {e}", p.display()))?;
    written.push(p);
    for p in &written {
        println!("wrote {}", p.display());
    }
    result
}

#[cfg(test)]
mod tests {
    use super::textura::tests::{annulus, as_tris};
    use super::*;

    #[test]
    fn the_landmark_file_is_held_to_its_units_and_numbering() {
        let pos: Vec<V3> = (0..10).map(|k| [k as f64 * 0.01, 0.02 - k as f64 * 0.003, 0.1]).collect();
        let text = "multipie_point_0based,vertex_index_0based,x,y,z\n0,3,3,1.1,10\n1,7,7,-0.1,10\n";
        let marks = parse_marks(text).unwrap();
        assert_eq!(marks.len(), 2);
        let (worst, _) = check_marks(&pos, &marks).unwrap();
        assert!(worst < 1e-9);
        // A file that numbers from 1, or gives metres, is refused.
        let from1 = "multipie_point_0based,vertex_index_0based,x,y,z\n0,4,3,1.1,10\n";
        assert_eq!(check_marks(&pos, &parse_marks(from1).unwrap()).expect_err("refused").code, "landmarks_disagree");
        let metres = "multipie_point_0based,vertex_index_0based,x,y,z\n0,3,0.03,0.011,0.1\n";
        assert_eq!(check_marks(&pos, &parse_marks(metres).unwrap()).expect_err("refused").code, "landmarks_disagree");
        assert_eq!(parse_marks("a,b\n").expect_err("refused").code, "landmarks_header");
    }

    #[test]
    fn the_subjects_left_is_at_plus_x() {
        assert!(sides([-0.07, 0.0, 0.0], [0.03, 0.0, 0.1]).is_ok());
        assert_eq!(sides([0.07, 0.0, 0.0], [-0.03, 0.0, 0.1]).expect_err("refused").code, "sides_swapped");
        assert_eq!(sides([-0.07, 0.0, 0.0], [-0.03, 0.0, 0.1]).expect_err("refused").code, "sides_swapped");
    }

    /// A made head: a dome of quads, symmetric about x = 0 (a hemisphere's front, its meridians
    /// in planes through the y axis, one of them the midline).
    pub(crate) fn dome(n_lat: usize, n_lon: usize) -> (Vec<V3>, Vec<[u32; 4]>) {
        let mut pos = Vec::new();
        for i in 0..=n_lat {
            let lat = (i as f64 / n_lat as f64 - 0.5) * 2.4;
            for j in 0..=n_lon {
                let lon = (j as f64 / n_lon as f64 - 0.5) * 2.6;
                let r = 0.1 * (1.0 + 0.15 * lat.sin() * lat.sin());
                pos.push([r * lat.cos() * lon.sin(), r * lat.sin(), r * lat.cos() * lon.cos()]);
            }
        }
        let at = |i: usize, j: usize| (i * (n_lon + 1) + j) as u32;
        let mut quads = Vec::new();
        for i in 0..n_lat {
            for j in 0..n_lon {
                quads.push([at(i, j), at(i, j + 1), at(i + 1, j + 1), at(i + 1, j)]);
            }
        }
        (pos, quads)
    }

    #[test]
    fn a_made_head_with_one_vertex_moved_a_millimetre_is_not_mirrored() {
        let (mut pos, quads) = dome(12, 16);
        let tris = as_tris(&quads);
        let (w, _) = mirror(&pos, &tris).unwrap();
        assert!(w < 1e-12, "{w}");
        pos[5 * 17 + 3][2] += 0.001;
        let e = mirror(&pos, &tris).expect_err("caught");
        assert_eq!(e.code, "not_mirrored");
    }

    #[test]
    fn the_whole_is_subdivided_before_the_half_is_taken() {
        // On the made dome, the midline's dense vertices are those of the whole subdivided; a half
        // subdivided alone treats the midline as an open edge and stands off by a known amount.
        let (pos, quads) = dome(8, 8);
        let (whole, half) = subdivisio::dense_half(&pos, &quads);
        let mid: Vec<usize> = (0..whole.pos.len()).filter(|&v| whole.pos[v][0].abs() < 1e-12).collect();
        assert!(mid.len() >= 30, "{}", mid.len());
        let used: std::collections::BTreeSet<u32> = half.quads.iter().flatten().copied().collect();
        for &v in &mid {
            assert!(used.contains(&(v as u32)), "midline vertex {v} is not in the half");
        }
        // The half first, then subdivided: its midline stands off the whole's.
        let keep: Vec<[u32; 4]> = quads.iter().copied().filter(|q| q.iter().map(|&v| pos[v as usize][0]).sum::<f64>() >= 0.0).collect();
        let alone = subdivisio::step(&subdivisio::step(&subdivisio::level0(&pos, &keep), true), true);
        let off = (0..pos.len()).filter(|&v| pos[v][0].abs() < 1e-12).map(|v| dist(alone.pos[v], half.pos[v])).fold(0.0, f64::max);
        assert!(off > 1e-4, "the half alone stands off by {off}");
        let near = propinquus::Near::new(&half.pos, &half.tris(), 0.01);
        let worst = mid.iter().map(|&v| near.nearest(half.pos[v], 0.01).map_or(1.0, |h| h.d)).fold(0.0, f64::max);
        assert!(worst < 1e-12);
    }

    #[test]
    fn the_lines_follow_their_rules_on_a_made_mouth_of_rings() {
        // An annulus as the mouth: its loop ring 0; the file's points placed on rings 2 (upper) and
        // 1 (lower), the cheilion on ring 4 off the greatest x.
        let (mut pos, quads) = annulus(16, 6, 0.01);
        for p in &mut pos {
            p[0] *= 0.002;
            p[1] *= 0.001;
        }
        let e = textura::edges(&quads);
        let nb = textura::neighbours(pos.len(), &e);
        let rings = textura::rings(&nb, &(0..16).collect::<Vec<u32>>(), 10);
        let at = |k: usize, j: usize| (j * 16 + k % 16) as u32;
        let upper = [at(3, 2), at(4, 2), at(5, 2)];
        let lower = [at(11, 1), at(12, 1), at(13, 1)];
        assert_eq!(one_ring(&rings, &upper), Some(2));
        assert_eq!(one_ring(&rings, &lower), Some(1));
        assert_eq!(one_ring(&rings, &[upper[0], lower[0]]), None);
        let cu = textura::cycle(&nb, &textura::ring_members(&rings, 2)).unwrap();
        let (ua, _) = upper_lower(&pos, &cu).unwrap();
        assert!(upper.iter().all(|v| ua.contains(v)));
        // From the midline (k = 4, x = 0) to the lateral end (k = 0, greatest x).
        let arc = from_midline(&pos, &ua);
        assert_eq!((arc[0], *arc.last().unwrap()), (at(4, 2), at(0, 2)));
        // The corner's chain ends on the cheilion, wherever it lies.
        let cheilion = at(1, 4);
        let chain = corner_chain(&pos, &nb, &arc, cheilion).unwrap();
        assert_eq!((chain[0], *chain.last().unwrap()), (at(0, 2), cheilion));
        // The margin's ends are its least and greatest x.
        assert_eq!(ends_by_x(&pos, &cu), (at(8, 2), at(0, 2)));
    }
}
