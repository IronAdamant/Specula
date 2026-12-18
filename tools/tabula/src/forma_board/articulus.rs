//! `tabula articulus`: the ball (FORM_MEND_JOINTS J.2). A joint's surface read as a distance
//! from a centre near it along every direction of a grid of 2.5 degrees, for the reference
//! bodies posed with the arms 35 degrees out and for our own mean man and mean woman, at the
//! shoulder and the hip, on both sides; their tables, the references' mean and spread, ours
//! against them, the page, and the numbers the trunk's seam needs.
//!
//! ```text
//! tabula articulus --refs DIR --out DIR [--ours male,female] [--subdiv 2]
//! ```
//!
//! **The centre is common to all bodies of a sex** and placed on each by rule from its surface
//! (J.2, r1 defect 1, r2 defect 5): the average body of the sex (`mpfb-m01-average`,
//! `mpfb-f01-average`) gives `c_x`, `c_y`, `c_z` from its own joint (the head of `upperarm01`,
//! the head of `upperleg01`) in these terms: `c_x S` out from the midline; the shoulder at the
//! height `c_y S`, the hip `c_y S` above the crotch's level (T.1's rule); `c_z S` before the
//! body's axis at the centre's height. Each body's own joint less its centre is printed, and the
//! spread of every coordinate over the bodies of a sex by both rules J.2 names.
//!
//! **Frame.** `e_y` up and `e_z` forward on both sides; `e_x` outward from the midline (+x on
//! the body's left, -x on its right), so the right side's table is the left's as seen in a
//! mirror. The mesh and its normals are used as they are.
//!
//! The references are data read at run time from the folder `--refs` names: its GLB files
//! named `*-arms-35.glb` (the body's mesh: the one with the most triangles) and `JOINTS.csv`
//! (every bone's head and tail in each pose). Nothing from that folder is written into the
//! repository; the tables and the page name each reference by its id only and the folder as
//! `<refs>`.

pub mod pagina;
pub mod radii;

use std::path::{Path, PathBuf};

use specula_corpus::frame::{Joint as FrameJoint, Side as FrameSide};
use specula_corpus::Sex;

use super::sectio::{BodyAxis, Figure};
use super::{bring, lectio, vestigium, Ours};
use crate::cli;
use radii::{at, lat_deg, lon_deg, Ball, Side, Soup, GRAZING_DEG, LATS, LONS, NEAR_SHARE};

const HELP: &str = "\
tabula articulus: the ball (FORM_MEND_JOINTS J.2), a joint's surface as a distance from a centre

  tabula articulus --refs DIR --out DIR [--ours male,female|none] [--subdiv 0..2]

  --refs    the folder of posed reference bodies: every *-arms-35.glb in it (at most 32; the
            body's mesh, the one with the most triangles, read as stored) and JOINTS.csv (each
            bone's head in each pose); the average body of each sex traced (mpfb-m01-average,
            mpfb-f01-average) must be among them: it gives the sex's common centre
  --ours    which of our mean bodies are traced beside the references (default male,female)
  --subdiv  our bodies' subdivision, 0 to 2 (default 2)
  --out     where the tables, the pages and INDEX.txt are written

Writes, for every body, ball-BODY-JOINT.tsv (both sides and their mean at every sample: r, the
grazing angle, the exit point's height and distance from the midline, far, near the limit, open);
ball-mean-SEX-JOINT.tsv (the references' mean and spread, ours and the miss); ball-centres.tsv
(the rule, each body's centre and its own joint less the centre, the spreads by both rules);
ball-counts.tsv (far, grazing, near and open samples by lat); ball-seam.tsv (the shoulder's
armpit roof, the trunk's side under it and the cap, ours and the references' mean, mm at our
stature); articulus-SEX.png (the page) and INDEX.txt.
";

/// The most reference bodies read in one run.
pub const MAX_BALL_REFS: usize = 32;
/// The longest path accepted for `--refs` or `--out` (characters).
const MAX_PATH: usize = 400;
/// The largest `JOINTS.csv` read (bytes).
const MAX_JOINTS_BYTES: u64 = 16 << 20;
/// The pose traced, and its file suffix.
const POSE: &str = "arms-35";
/// The average bodies whose joints give each sex's centre (J.2, r2 defect 5).
const AVERAGE: [(Sex, &str); 2] = [(Sex::Male, "mpfb-m01-average"), (Sex::Female, "mpfb-f01-average")];
/// How far a level is moved down under the armpit for the trunk's side, mm at our stature.
pub const UNDER_MM: [f64; 4] = [0.0, 20.0, 40.0, 60.0];

/// The joints a ball is traced at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Joint {
    Shoulder,
    Hip,
}

pub const JOINTS: [Joint; 2] = [Joint::Shoulder, Joint::Hip];

impl Joint {
    pub fn name(self) -> &'static str {
        match self {
            Joint::Shoulder => "shoulder",
            Joint::Hip => "hip",
        }
    }
    /// The far limit, a share of stature (J.2; both ESTIMATES).
    pub fn limit(self) -> f64 {
        match self {
            Joint::Shoulder => 0.12,
            Joint::Hip => 0.10,
        }
    }
    /// The reference rig's bone whose head is the joint.
    fn bone(self) -> &'static str {
        match self {
            Joint::Shoulder => "upperarm01",
            Joint::Hip => "upperleg01",
        }
    }
    fn of(self, side: FrameSide) -> FrameJoint {
        match self {
            Joint::Shoulder => FrameJoint::Shoulder(side),
            Joint::Hip => FrameJoint::Hip(side),
        }
    }
}

/// A sex's common centre in shares of stature (J.2): `c_x` out from the midline; `c_y` the
/// height (shoulder) or the height above the crotch (hip); `c_z` before the body's axis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rule {
    pub cx: f64,
    pub cy: f64,
    pub cz: f64,
}

/// A body ready to trace: in our convention, its anchors and its own joints.
pub struct Bod {
    pub name: String,
    pub sex: Sex,
    pub ours: bool,
    pub stature: f64,
    pub axis: BodyAxis,
    pub crotch: f64,
    pub armpit: f64,
    pub fig: Figure,
    pub about: String,
    /// The body's own joints, `[joint][side]` (left, right), in our convention.
    pub own: [[[f64; 3]; 2]; 2],
}

fn side_index(side: Side) -> usize {
    match side {
        Side::Left => 0,
        Side::Right => 1,
    }
}

fn joint_index(j: Joint) -> usize {
    match j {
        Joint::Shoulder => 0,
        Joint::Hip => 1,
    }
}

impl Bod {
    /// The centre by the rule on this body, on `side`.
    pub fn centre(&self, j: Joint, r: &Rule, side: Side) -> [f64; 3] {
        let s = self.stature;
        let y = match j {
            Joint::Shoulder => r.cy * s,
            Joint::Hip => self.crotch + r.cy * s,
        };
        [side.sign() * r.cx * s, y, self.axis.z_at(y) + r.cz * s]
    }
    /// The body's own joint less the centre, in the side's frame (`x` outward), metres.
    pub fn off(&self, j: Joint, r: &Rule, side: Side) -> [f64; 3] {
        let (own, c) = (self.own[joint_index(j)][side_index(side)], self.centre(j, r, side));
        [side.sign() * (own[0] - c[0]), own[1] - c[1], own[2] - c[2]]
    }
}

/// The rule a body gives as the average of its sex: its own joint (the mean of its left and its
/// mirrored right) in the rule's terms.
pub fn rule_of(j: Joint, avg: &Bod) -> Rule {
    let [l, r] = avg.own[joint_index(j)];
    let p = [(l[0] - r[0]) * 0.5, (l[1] + r[1]) * 0.5, (l[2] + r[2]) * 0.5];
    let s = avg.stature;
    let cy = match j {
        Joint::Shoulder => p[1] / s,
        Joint::Hip => (p[1] - avg.crotch) / s,
    };
    Rule { cx: p[0] / s, cy, cz: (p[2] - avg.axis.z_at(p[1])) / s }
}

/// One sample, in shares of stature.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cell {
    /// `r / S`, or `None` when far.
    pub r: Option<f64>,
    /// The grazing angle, degrees (`NAN` when far).
    pub deg: f64,
    /// The exit point's height from the floor and distance from the midline (`NAN` when far).
    pub h: f64,
    pub m: f64,
    pub open: bool,
}

impl Cell {
    pub fn grazing(&self) -> bool {
        self.deg >= GRAZING_DEG
    }
}

/// A ball's samples in shares of the stature `s`.
pub fn cells(b: &Ball, s: f64) -> Vec<Cell> {
    b.samples.iter().map(|x| Cell { r: x.r.map(|r| r / s), deg: x.graze_deg, h: x.exit[1] / s, m: x.exit[0].abs() / s, open: x.open }).collect()
}

/// The two sides' mean (the right's table is the left's in a mirror): a number where both have
/// one; grazing where either grazes.
pub fn both(l: &[Cell], r: &[Cell]) -> Vec<Cell> {
    l.iter()
        .zip(r)
        .map(|(a, b)| match (a.r, b.r) {
            (Some(x), Some(y)) => Cell { r: Some((x + y) * 0.5), deg: a.deg.max(b.deg), h: (a.h + b.h) * 0.5, m: (a.m + b.m) * 0.5, open: a.open || b.open },
            _ => Cell { r: None, deg: f64::NAN, h: f64::NAN, m: f64::NAN, open: a.open || b.open },
        })
        .collect()
}

/// How far the two sides agree: the greatest `|r_left - r_right|` (shares) where both have a
/// number, and how many samples have a number on one side only.
pub fn agreement(l: &[Cell], r: &[Cell]) -> (f64, usize) {
    let worst = l.iter().zip(r).filter_map(|(a, b)| Some((a.r? - b.r?).abs())).fold(0.0, f64::max);
    let one = l.iter().zip(r).filter(|(a, b)| a.r.is_some() != b.r.is_some()).count();
    (worst, one)
}

/// The counts at one `lat`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LatCount {
    pub far: usize,
    pub grazing: usize,
    /// Not far, within a tenth of the limit below it.
    pub near: usize,
    pub open: usize,
}

/// The counts by `lat` of a table whose far limit is `limit` (in the table's unit).
pub fn counts(cells: &[Cell], limit: f64) -> Vec<LatCount> {
    (0..LATS)
        .map(|i| {
            let row = &cells[at(i, 0)..at(i, 0) + LONS];
            LatCount {
                far: row.iter().filter(|c| c.r.is_none()).count(),
                grazing: row.iter().filter(|c| c.grazing()).count(),
                near: row.iter().filter(|c| c.r.is_some_and(|r| r >= (1.0 - NEAR_SHARE) * limit)).count(),
                open: row.iter().filter(|c| c.open).count(),
            }
        })
        .collect()
}

/// The references' mean at each sample, where at least half of them have a number, and their
/// spread there (the greatest `|r_i - mean|`).
pub struct Mean {
    pub r: Vec<Option<f64>>,
    pub spread: Vec<Option<f64>>,
    pub n: Vec<usize>,
    pub of: usize,
}

pub fn mean(tables: &[&[Cell]]) -> Mean {
    let of = tables.len();
    let k = LATS * LONS;
    let mut out = Mean { r: vec![None; k], spread: vec![None; k], n: vec![0; k], of };
    for s in 0..k {
        let rs: Vec<f64> = tables.iter().filter_map(|t| t[s].r).collect();
        out.n[s] = rs.len();
        if of > 0 && 2 * rs.len() >= of && !rs.is_empty() {
            let m = rs.iter().sum::<f64>() / rs.len() as f64;
            out.r[s] = Some(m);
            out.spread[s] = Some(rs.iter().map(|r| (r - m).abs()).fold(0.0, f64::max));
        }
    }
    out
}

/// One joint of one body, traced on both sides.
pub struct JointRead {
    pub centre: [[f64; 3]; 2],
    /// `[left, right]` and their mean.
    pub sides: [Vec<Cell>; 2],
    pub both: Vec<Cell>,
    pub winding: [i32; 2],
    pub agreeing: [usize; 2],
    pub open: [usize; 2],
    /// The median of `r` within 10 degrees of `e_x`, a share.
    pub scale: [Option<f64>; 2],
    /// The body's own joint less the centre, metres, side frame.
    pub off: [[f64; 3]; 2],
    /// The sides whose centre was refused (J.2: a centre outside the solid), each said in full.
    pub refused: Vec<String>,
}

/// A body traced at both joints.
pub struct Traced {
    pub name: String,
    pub sex: Sex,
    pub ours: bool,
    pub stature: f64,
    pub armpit: f64,
    pub reads: [JointRead; 2],
}

impl Traced {
    pub fn read(&self, j: Joint) -> &JointRead {
        &self.reads[joint_index(j)]
    }
}

/// Traces a body's two joints on both sides about the centres of `rules` (shoulder, hip).
pub fn trace(b: &Bod, rules: &[Rule; 2]) -> Result<Traced, String> {
    let soup = Soup::new(&[&b.fig]);
    let mut reads = Vec::new();
    for j in JOINTS {
        let rule = &rules[joint_index(j)];
        let mut balls = Vec::new();
        let mut refused = Vec::new();
        for side in [Side::Left, Side::Right] {
            let c = b.centre(j, rule, side);
            match radii::ball(&soup, c, side, j.limit() * b.stature) {
                Ok(ball) => balls.push(ball),
                // A refused centre is said by name and its table is left empty (every sample
                // far); the run goes on with the other joints and bodies.
                Err(e) => {
                    refused.push(format!("{} {} {}: {e}", b.name, j.name(), side.name()));
                    balls.push(Ball { centre: c, side, limit: j.limit() * b.stature, winding: e.numbers.iter().find(|n| n.0 == "winding").map_or(0, |n| n.1 as i32), agreeing: 0, samples: vec![radii::FAR; LATS * LONS] });
                }
            }
        }
        let sides = [cells(&balls[0], b.stature), cells(&balls[1], b.stature)];
        let both = both(&sides[0], &sides[1]);
        reads.push(JointRead {
            centre: [balls[0].centre, balls[1].centre],
            both,
            winding: [balls[0].winding, balls[1].winding],
            agreeing: [balls[0].agreeing, balls[1].agreeing],
            open: [balls[0].open(), balls[1].open()],
            scale: [balls[0].scale().map(|v| v / b.stature), balls[1].scale().map(|v| v / b.stature)],
            off: [b.off(j, rule, Side::Left), b.off(j, rule, Side::Right)],
            sides,
            refused,
        });
    }
    let reads: [JointRead; 2] = reads.try_into().map_err(|_| "two joints".to_owned())?;
    Ok(Traced { name: b.name.clone(), sex: b.sex, ours: b.ours, stature: b.stature, armpit: b.armpit, reads })
}

// ------------------------------------------------------------------------------------------
// Reading the bodies.

/// The heads of the bones of each body in the pose traced: `(id, bone) -> head`.
pub struct Heads(Vec<(String, String, [f64; 3])>);

impl Heads {
    /// Reads `JOINTS.csv`'s rows of the pose traced (`id,pose,bone,parent,head_x,head_y,head_z,...`).
    pub fn parse(text: &str) -> Result<Heads, String> {
        let mut lines = text.lines();
        let head = lines.next().ok_or("JOINTS.csv is empty")?;
        let cols: Vec<&str> = head.split(',').map(str::trim).collect();
        let col = |n: &str| cols.iter().position(|c| *c == n).ok_or_else(|| format!("JOINTS.csv has no column {n:?}"));
        let (ci, cp, cb, cx, cy, cz) = (col("id")?, col("pose")?, col("bone")?, col("head_x")?, col("head_y")?, col("head_z")?);
        let mut out = Vec::new();
        for (k, line) in lines.enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            let f: Vec<&str> = line.split(',').collect();
            let get = |c: usize| f.get(c).copied().ok_or_else(|| format!("JOINTS.csv line {}: too few fields", k + 2));
            if get(cp)? != POSE {
                continue;
            }
            let num = |c: usize| -> Result<f64, String> {
                let v = get(c)?;
                v.trim().parse::<f64>().ok().filter(|x| x.is_finite()).ok_or_else(|| format!("JOINTS.csv line {}: {v:?} is not a number", k + 2))
            };
            out.push((get(ci)?.to_owned(), get(cb)?.to_owned(), [num(cx)?, num(cy)?, num(cz)?]));
        }
        Ok(Heads(out))
    }
    fn of(&self, id: &str, bone: &str) -> Result<[f64; 3], String> {
        self.0.iter().find(|(i, b, _)| i == id && b == bone).map(|t| t.2).ok_or_else(|| format!("JOINTS.csv has no {bone} of {id} in the pose {POSE}"))
    }
}

/// How far the convention moved a figure: one step for every vertex, or a refusal when it was
/// turned or scaled (its joints could not be carried by a step).
pub fn moved_by(raw: &Figure, brought: &Figure) -> Result<[f64; 3], String> {
    let (Some(a), Some(b)) = (raw.positions.first(), brought.positions.first()) else { return Err("no vertices".to_owned()) };
    if raw.positions.len() != brought.positions.len() {
        return Err("the convention changed the vertices' count".to_owned());
    }
    let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let worst = raw.positions.iter().zip(&brought.positions).map(|(p, q)| (0..3).map(|k| (q[k] - p[k] - d[k]).abs()).fold(0.0, f64::max)).fold(0.0, f64::max);
    if worst > 1e-9 {
        return Err(format!("the convention turned or scaled the figure (a vertex {worst:.3e} m from one step): its joints cannot be carried"));
    }
    Ok(d)
}

fn add(p: [f64; 3], d: [f64; 3]) -> [f64; 3] {
    [p[0] + d[0], p[1] + d[1], p[2] + d[2]]
}

/// The reference body `path` (its id: the file stem less `-arms-35`).
fn load_ref(path: &Path, heads: &Heads) -> Result<Bod, String> {
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let id = stem.strip_suffix(&format!("-{POSE}")).ok_or_else(|| format!("{stem}: not a *-{POSE} file"))?.to_owned();
    let sex = match id.strip_prefix("mpfb-").and_then(|r| r.chars().next()) {
        Some('m') => Sex::Male,
        Some('f') => Sex::Female,
        _ => return Err(format!("{id}: the sex is read from the id (mpfb-m.. or mpfb-f..)")),
    };
    let glb = lectio::open(path)?;
    let picks = glb.pick(&[])?;
    let (raw, _) = glb.figure(&picks)?;
    let mesh = format!("{} ({} triangles)", glb.instances[picks[0]].mesh_name, glb.instances[picks[0]].triangles);
    let brought = bring(raw.clone(), None, None, false).map_err(|e| format!("{id}: {e}"))?;
    let d = moved_by(&raw, &brought.fig).map_err(|e| format!("{id}: {e}"))?;
    let s = brought.stature;
    let (crotch, armpit) = vestigium::crotch_and_armpit(&brought.fig, s).map_err(|e| format!("{id}: {e}"))?;
    let mut own = [[[0.0; 3]; 2]; 2];
    for j in JOINTS {
        for (k, suffix) in ["L", "R"].iter().enumerate() {
            own[joint_index(j)][k] = add(heads.of(&id, &format!("{}.{suffix}", j.bone()))?, d);
        }
    }
    let open = open_edges(&brought.fig);
    Ok(Bod {
        about: format!("{id}: mesh {mesh:?}, stature {s:.4} m, crotch {:.4}, armpit {:.4} of stature, {open} open edges", crotch / s, armpit / s),
        name: id,
        sex,
        ours: false,
        stature: s,
        axis: brought.axis,
        crotch,
        armpit,
        fig: brought.fig,
        own,
    })
}

/// Our mean body of `sex` at subdivision `subdiv`, in our rest pose.
fn load_ours(sex: Sex, subdiv: u32) -> Result<Bod, String> {
    let which = if sex == Sex::Male { "male" } else { "female" };
    let (raw, about, _, man) = super::build_ours_with_man(&Ours { which: which.to_owned(), pct: None, build: None, subdiv })?;
    let brought = bring(raw.clone(), None, None, false)?;
    let d = moved_by(&raw, &brought.fig).map_err(|e| format!("ours {which}: {e}"))?;
    let s = brought.stature;
    let (crotch, armpit) = vestigium::crotch_and_armpit(&brought.fig, s).map_err(|e| format!("ours {which}: {e}"))?;
    let mut own = [[[0.0; 3]; 2]; 2];
    for j in JOINTS {
        let a = add(man.frame.at(j.of(FrameSide::Left)), d);
        let b = add(man.frame.at(j.of(FrameSide::Right)), d);
        // Left is +x in our convention: placed by the sign, not by the frame's name.
        let (l, r) = if a[0] >= b[0] { (a, b) } else { (b, a) };
        if !(l[0] > 0.0 && r[0] < 0.0) {
            return Err(format!("ours {which}: the {} joints do not lie one each side of the midline", j.name()));
        }
        own[joint_index(j)] = [l, r];
    }
    let open = open_edges(&brought.fig);
    Ok(Bod {
        about: format!("ours {which}: {about}; stature {s:.4} m as brought, crotch {:.4}, armpit {:.4} of stature, {open} open edges", crotch / s, armpit / s),
        name: format!("ours-{which}"),
        sex,
        ours: true,
        stature: s,
        axis: brought.axis,
        crotch,
        armpit,
        fig: brought.fig,
        own,
    })
}

/// How many edges are met by one triangle only (a closed mesh has none).
fn open_edges(f: &Figure) -> usize {
    let mut e: Vec<(u32, u32)> = f.tris.iter().flat_map(|t| (0..3).map(move |k| (t[k].min(t[(k + 1) % 3]), t[k].max(t[(k + 1) % 3])))).collect();
    e.sort_unstable();
    let mut open = 0;
    let mut i = 0;
    while i < e.len() {
        let mut j = i;
        while j < e.len() && e[j] == e[i] {
            j += 1;
        }
        open += usize::from(j - i == 1);
        i = j;
    }
    open
}

// ------------------------------------------------------------------------------------------
// The command.

struct Request {
    refs: PathBuf,
    out: PathBuf,
    ours: Vec<Sex>,
    subdiv: u32,
}

fn parse(mut args: cli::Args) -> Result<Request, String> {
    let refs = args.value("--refs")?.ok_or("--refs DIR is needed (the posed reference bodies)")?;
    let out = args.value("--out")?.ok_or("--out DIR is needed")?;
    for (n, v) in [("--refs", &refs), ("--out", &out)] {
        if v.chars().count() > MAX_PATH {
            return Err(format!("{n}: at most {MAX_PATH} characters"));
        }
    }
    let list = args.list("--ours")?;
    let ours = if list.is_empty() {
        vec![Sex::Male, Sex::Female]
    } else if list == ["none"] {
        Vec::new()
    } else {
        let mut v = Vec::new();
        for w in &list {
            let s = match w.as_str() {
                "male" => Sex::Male,
                "female" => Sex::Female,
                _ => return Err(format!("--ours takes male, female (comma-separated) or none, not {w:?}")),
            };
            if !v.contains(&s) {
                v.push(s);
            }
        }
        v
    };
    let subdiv = args.number("--subdiv", 2)?;
    if subdiv > 2 {
        return Err("--subdiv is 0 to 2".to_owned());
    }
    args.done()?;
    Ok(Request { refs: PathBuf::from(refs), out: PathBuf::from(out), ours, subdiv: subdiv as u32 })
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
            println!("articulus: {e}");
            1
        }
    }
}

/// The reference files of the folder, by name.
fn ref_files(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| format!("--refs: {e}"))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().ends_with(&format!("-{POSE}.glb"))))
        .collect();
    files.sort();
    if files.is_empty() {
        return Err(format!("--refs: no *-{POSE}.glb in the folder"));
    }
    if files.len() > MAX_BALL_REFS {
        return Err(format!("--refs: {} bodies; at most {MAX_BALL_REFS}", files.len()));
    }
    Ok(files)
}

fn run(req: &Request) -> Result<(), String> {
    std::fs::create_dir_all(&req.out).map_err(|e| format!("{}: {e}", req.out.display()))?;
    let files = ref_files(&req.refs)?;
    let jpath = req.refs.join("JOINTS.csv");
    let meta = std::fs::metadata(&jpath).map_err(|e| format!("JOINTS.csv: {e}"))?;
    if meta.len() > MAX_JOINTS_BYTES {
        return Err(format!("JOINTS.csv: {} bytes; at most {MAX_JOINTS_BYTES}", meta.len()));
    }
    let heads = Heads::parse(&std::fs::read_to_string(&jpath).map_err(|e| format!("JOINTS.csv: {e}"))?)?;
    let mut bods = Vec::new();
    for f in &files {
        bods.push(load_ref(f, &heads)?);
    }
    for &sex in &req.ours {
        bods.push(load_ours(sex, req.subdiv)?);
    }
    // The rules: each sex's average body.
    let mut rules: Vec<(Sex, [Rule; 2])> = Vec::new();
    for (sex, id) in AVERAGE {
        if !bods.iter().any(|b| b.sex == sex) {
            continue;
        }
        let avg = bods.iter().find(|b| b.name == id).ok_or_else(|| format!("the {} bodies' centre is the average body's ({id}): it is not in --refs", sex.name()))?;
        rules.push((sex, [rule_of(Joint::Shoulder, avg), rule_of(Joint::Hip, avg)]));
    }
    let rule_for = |sex: Sex| rules.iter().find(|(s, _)| *s == sex).map(|(_, r)| *r);
    let mut traced = Vec::new();
    for b in &bods {
        let r = rule_for(b.sex).ok_or("no rule")?;
        traced.push(trace(b, &r)?);
    }
    let command = format!(
        "tabula articulus --refs <refs> --out <out> --ours {} --subdiv {}",
        if req.ours.is_empty() { "none".to_owned() } else { req.ours.iter().map(|s| s.name()).collect::<Vec<_>>().join(",") },
        req.subdiv
    );
    let mut written = Vec::new();
    let index = write(&command, &bods, &traced, &rules, &req.out, &mut written)?;
    print!("{index}");
    for p in &written {
        println!("wrote {}", p.display());
    }
    Ok(())
}

// ------------------------------------------------------------------------------------------
// What is written.

fn put(path: PathBuf, text: &str, written: &mut Vec<PathBuf>) -> Result<(), String> {
    std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
    written.push(path);
    Ok(())
}

fn n6(v: Option<f64>) -> String {
    v.filter(|x| x.is_finite()).map_or_else(|| "-".to_owned(), |x| format!("{x:.6}"))
}

fn n1(v: f64) -> String {
    if v.is_finite() { format!("{v:.1}") } else { "-".to_owned() }
}

fn rule_said(j: Joint, r: &Rule) -> String {
    match j {
        Joint::Shoulder => format!("c_x {:.4} out, at the height c_y {:.4}, c_z {:+.4} before the axis (shares of stature)", r.cx, r.cy, r.cz),
        Joint::Hip => format!("c_x {:.4} out, c_y {:.4} above the crotch, c_z {:+.4} before the axis (shares of stature)", r.cx, r.cy, r.cz),
    }
}

/// The lines every table begins with.
fn head(command: &str, extra: &[String]) -> String {
    let mut v = vec![
        format!("command: {command}"),
        "FORM_MEND_JOINTS J.2, the ball: r(u) to the first point where the running count from the centre's winding number reaches 0 (the outside of the union); far past 0.12 of stature at the shoulder, 0.10 at the hip (ESTIMATES); grid of 2.5 degrees (73 lat by 144 lon; ESTIMATE); lat above the level plane, lon from e_x (outward, 0) toward e_z (forward, 90), 180 at the midline, 270 back; the right side mirrored".to_owned(),
        format!("grazing: {GRAZING_DEG} degrees or more between the ray and the outward normal of the triangle it leaves through (ESTIMATE); near: within a tenth of the limit below it; open: the ray's own sum of signs differs from the centre's winding number"),
        "references: MakeHuman (MPFB) bodies, CC0 1.0, named by id only".to_owned(),
    ];
    v.extend(extra.iter().cloned());
    v.iter().map(|l| format!("# {l}\n")).collect()
}

fn write(command: &str, bods: &[Bod], traced: &[Traced], rules: &[(Sex, [Rule; 2])], out: &Path, written: &mut Vec<PathBuf>) -> Result<String, String> {
    let mut index = String::from("tabula articulus (FORM_MEND_JOINTS J.2): the ball at the shoulder and the hip, arms 35 degrees out\n");
    index.push_str(&format!("command: {command}\n"));
    for b in bods {
        index.push_str(&format!("  {}\n", b.about));
    }
    for (sex, r) in rules {
        for j in JOINTS {
            index.push_str(&format!("centre, {} {}: {} (from {})\n", sex.name(), j.name(), rule_said(j, &r[joint_index(j)]), AVERAGE.iter().find(|a| a.0 == *sex).map_or("", |a| a.1)));
        }
    }
    // Every body's table.
    for t in traced {
        for j in JOINTS {
            let jr = t.read(j);
            let mut lines = vec![
                format!("body: {} (stature {:.4} m)", t.name, t.stature),
                format!("joint: {}; centre left ({:.4}, {:.4}, {:.4}) m, right ({:.4}, {:.4}, {:.4}) m", j.name(), jr.centre[0][0], jr.centre[0][1], jr.centre[0][2], jr.centre[1][0], jr.centre[1][1], jr.centre[1][2]),
            ];
            for (k, side) in ["left", "right"].iter().enumerate() {
                lines.push(format!(
                    "{side}: winding {} ({} of {} rays agree; {} open), scale (median r within 10 deg of e_x) {} of stature = {} mm; own joint less centre (x out, y, z) {} {} {} mm",
                    jr.winding[k],
                    jr.agreeing[k],
                    LATS * LONS,
                    jr.open[k],
                    n6(jr.scale[k]),
                    n1(jr.scale[k].map_or(f64::NAN, |v| v * t.stature * 1000.0)),
                    n1(jr.off[k][0] * 1000.0),
                    n1(jr.off[k][1] * 1000.0),
                    n1(jr.off[k][2] * 1000.0)
                ));
            }
            let (worst, one) = agreement(&jr.sides[0], &jr.sides[1]);
            lines.push(format!("left against right (mirrored): greatest |r_left - r_right| {worst:.6} of stature ({:.2} mm), {one} samples with a number on one side only", worst * t.stature * 1000.0));
            let mut text = head(command, &lines);
            text.push_str("lat\tlon\tr_left\tr_right\tr\tdeg_left\tdeg_right\tgrazing\th\tm\tfar\tnear\topen\n");
            let limit = j.limit();
            for i in 0..LATS {
                for jj in 0..LONS {
                    let k = at(i, jj);
                    let (a, b, c) = (jr.sides[0][k], jr.sides[1][k], jr.both[k]);
                    text.push_str(&format!(
                        "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
                        lat_deg(i),
                        lon_deg(jj),
                        n6(a.r),
                        n6(b.r),
                        n6(c.r),
                        n1(a.deg),
                        n1(b.deg),
                        u8::from(a.grazing() || b.grazing()),
                        n6(Some(c.h)),
                        n6(Some(c.m)),
                        u8::from(c.r.is_none()),
                        u8::from(c.r.is_some_and(|r| r >= (1.0 - NEAR_SHARE) * limit)),
                        u8::from(c.open)
                    ));
                }
            }
            put(out.join(format!("ball-{}-{}.tsv", t.name, j.name())), &text, written)?;
            for r in &jr.refused {
                index.push_str(&format!("REFUSED: {r}\n"));
            }
            index.push_str(&format!(
                "{} {}: winding {}/{}, open rays {}/{}, scale {}/{} mm, left-right worst {:.2} mm ({one} one-sided), far {}, grazing {} of {} (both sides' mean)\n",
                t.name,
                j.name(),
                jr.winding[0],
                jr.winding[1],
                jr.open[0],
                jr.open[1],
                n1(jr.scale[0].map_or(f64::NAN, |v| v * t.stature * 1000.0)),
                n1(jr.scale[1].map_or(f64::NAN, |v| v * t.stature * 1000.0)),
                worst * t.stature * 1000.0,
                jr.both.iter().filter(|c| c.r.is_none()).count(),
                jr.both.iter().filter(|c| c.grazing()).count(),
                LATS * LONS
            ));
        }
    }
    index.push_str(&write_centres(command, bods, traced, rules, out, written)?);
    write_counts(command, traced, out, written)?;
    // The means, the pages and the seam, by sex.
    let mut seam_rows = Vec::new();
    for (sex, r) in rules {
        let refs: Vec<&Traced> = traced.iter().filter(|t| t.sex == *sex && !t.ours).collect();
        let ours = traced.iter().find(|t| t.sex == *sex && t.ours);
        let means: Vec<Mean> = JOINTS.iter().map(|&j| mean(&refs.iter().filter(|t| t.read(j).refused.is_empty()).map(|t| t.read(j).both.as_slice()).collect::<Vec<_>>())).collect();
        for (k, &j) in JOINTS.iter().enumerate() {
            let m = &means[k];
            let mut text = head(command, &[format!("the {} references' mean ({} bodies) at the {}; a sample where fewer than half have a number has no mean; spread: the greatest |r_i - mean|; miss: (r_ours - r_mean), shares of stature", sex.name(), refs.len(), j.name()), format!("ours: {}", ours.map_or("none", |o| o.name.as_str()))]);
            text.push_str("lat\tlon\tn\tmean\tspread\tours\tmiss\n");
            for i in 0..LATS {
                for jj in 0..LONS {
                    let s = at(i, jj);
                    let o = ours.and_then(|o| o.read(j).both[s].r);
                    let miss = match (o, m.r[s]) {
                        (Some(a), Some(b)) => Some(a - b),
                        _ => None,
                    };
                    text.push_str(&format!("{}\t{}\t{}\t{}\t{}\t{}\t{}\n", lat_deg(i), lon_deg(jj), m.n[s], n6(m.r[s]), n6(m.spread[s]), n6(o), n6(miss)));
                }
            }
            put(out.join(format!("ball-mean-{}-{}.tsv", sex.name(), j.name())), &text, written)?;
            if let Some(o) = ours {
                let miss: Vec<f64> = (0..LATS * LONS).filter_map(|s| Some((o.read(j).both[s].r? - m.r[s]?).abs())).collect();
                let worst = miss.iter().copied().fold(0.0, f64::max);
                let avg = if miss.is_empty() { f64::NAN } else { miss.iter().sum::<f64>() / miss.len() as f64 };
                index.push_str(&format!(
                    "miss, {} {}: {} samples with ours and a mean; mean |miss| {:.5} ({:.1} mm), greatest {:.5} ({:.1} mm) of stature\n",
                    sex.name(),
                    j.name(),
                    miss.len(),
                    avg,
                    avg * o.stature * 1000.0,
                    worst,
                    worst * o.stature * 1000.0
                ));
            }
        }
        if let Some(o) = ours {
            let rows = pagina::page(*sex, o, &refs, &means, r);
            let (rgba, w, h) = super::pictura::sheet(&rows);
            let path = out.join(format!("articulus-{}.png", sex.name()));
            super::pictura::write_png(&path, &rgba, w, h)?;
            written.push(path);
            seam_rows.push(seam(o, &refs, bods));
        }
    }
    if !seam_rows.is_empty() {
        let (text, said) = seam_tsv(command, &seam_rows);
        put(out.join("ball-seam.tsv"), &text, written)?;
        index.push_str(&said);
    }
    put(out.join("INDEX.txt"), &index, written)?;
    Ok(index)
}

/// `ball-centres.tsv`: the rule, every body's centre and own joint less it, and the spreads by
/// both rules of each coordinate. Returns the spreads' lines for the index.
fn write_centres(command: &str, bods: &[Bod], traced: &[Traced], rules: &[(Sex, [Rule; 2])], out: &Path, written: &mut Vec<PathBuf>) -> Result<String, String> {
    let mut text = head(command, &[]);
    for (sex, r) in rules {
        for j in JOINTS {
            text.push_str(&format!("# rule, {} {}: {}\n", sex.name(), j.name(), rule_said(j, &r[joint_index(j)])));
        }
    }
    text.push_str("body\tsex\tjoint\tside\tstature_m\tcentre_x\tcentre_y\tcentre_z\town_less_centre_x_mm\town_less_centre_y_mm\town_less_centre_z_mm\n");
    for t in traced {
        for j in JOINTS {
            let jr = t.read(j);
            for (k, side) in ["left", "right"].iter().enumerate() {
                let c = jr.centre[k];
                let o = jr.off[k];
                text.push_str(&format!("{}\t{}\t{}\t{side}\t{:.4}\t{:.5}\t{:.5}\t{:.5}\t{:.1}\t{:.1}\t{:.1}\n", t.name, t.sex.name(), j.name(), t.stature, c[0], c[1], c[2], o[0] * 1000.0, o[1] * 1000.0, o[2] * 1000.0));
            }
        }
    }
    // The spreads (J.2, r2): over the references of a sex, the range of each body's own joint
    // less the rule's place for it, in mm, by the rule used and by the other one tried.
    text.push_str("\n# spreads over the references of a sex (range of the joint less the rule's place, mm; the mean of the left and the mirrored right): x as a share of stature against x in metres unscaled; y as a share of stature against y above the anchor (the crotch at the hip, the armpit at the shoulder) as a share; z before the axis against z before the ankles' vertical, as shares\n");
    text.push_str("sex\tjoint\tcoordinate\trule\tspread_mm\tother_rule\tother_spread_mm\n");
    let mut said = String::new();
    for (sex, _) in rules {
        let refs: Vec<&Bod> = bods.iter().filter(|b| b.sex == *sex && !b.ours).collect();
        let Some(avg) = refs.iter().find(|b| AVERAGE.iter().any(|a| a.1 == b.name)) else { continue };
        for j in JOINTS {
            let own = |b: &Bod| {
                let [l, r] = b.own[joint_index(j)];
                [(l[0] - r[0]) * 0.5, (l[1] + r[1]) * 0.5, (l[2] + r[2]) * 0.5]
            };
            let anchor = |b: &Bod| if j == Joint::Hip { b.crotch } else { b.armpit };
            let a = own(avg);
            let s0 = avg.stature;
            // Each rule: the joint's coordinate less the rule's place, metres.
            type F<'a> = Box<dyn Fn(&Bod) -> f64 + 'a>;
            let rules_of: [(&str, &str, F, F); 3] = [
                ("x", "share of stature", Box::new(move |b: &Bod| own(b)[0] - a[0] / s0 * b.stature), Box::new(move |b: &Bod| own(b)[0] - a[0])),
                (
                    "y",
                    if j == Joint::Hip { "above the crotch, share" } else { "share of stature" },
                    Box::new(move |b: &Bod| match j {
                        Joint::Hip => own(b)[1] - b.crotch - (a[1] - avg.crotch) / s0 * b.stature,
                        Joint::Shoulder => own(b)[1] - a[1] / s0 * b.stature,
                    }),
                    Box::new(move |b: &Bod| match j {
                        Joint::Hip => own(b)[1] - a[1] / s0 * b.stature,
                        Joint::Shoulder => own(b)[1] - anchor(b) - (a[1] - anchor(avg)) / s0 * b.stature,
                    }),
                ),
                (
                    "z",
                    "before the axis, share",
                    Box::new(move |b: &Bod| own(b)[2] - b.axis.z_at(own(b)[1]) - (a[2] - avg.axis.z_at(a[1])) / s0 * b.stature),
                    Box::new(move |b: &Bod| own(b)[2] - a[2] / s0 * b.stature),
                ),
            ];
            let other_name = |c: &str| match (c, j) {
                ("x", _) => "metres unscaled",
                ("y", Joint::Hip) => "share of stature",
                ("y", Joint::Shoulder) => "above the armpit, share",
                _ => "before the ankles' vertical, share",
            };
            for (c, name, used, other) in &rules_of {
                let range = |f: &F| {
                    let v: Vec<f64> = refs.iter().map(|b| f(b)).collect();
                    (v.iter().copied().fold(f64::MIN, f64::max) - v.iter().copied().fold(f64::MAX, f64::min)) * 1000.0
                };
                let (u, o) = (range(used), range(other));
                text.push_str(&format!("{}\t{}\t{c}\t{name}\t{u:.1}\t{}\t{o:.1}\n", sex.name(), j.name(), other_name(c)));
                said.push_str(&format!("spread, {} {} {c} over {} bodies: {name} {u:.1} mm; {} {o:.1} mm{}\n", sex.name(), j.name(), refs.len(), other_name(c), if o < u { "  <- THE OTHER RULE IS TIGHTER" } else { "" }));
            }
        }
    }
    put(out.join("ball-centres.tsv"), &text, written)?;
    Ok(said)
}

/// `ball-counts.tsv`: far, grazing, near and open samples by `lat`, each side and their mean.
fn write_counts(command: &str, traced: &[Traced], out: &Path, written: &mut Vec<PathBuf>) -> Result<(), String> {
    let mut text = head(command, &[format!("each row: {LONS} samples at one lat; both: the two sides' mean (far where either is far)")]);
    text.push_str("body\tjoint\ttable\tlat\tfar\tgrazing\tnear\topen\n");
    for t in traced {
        for j in JOINTS {
            let jr = t.read(j);
            for (name, cells) in [("left", &jr.sides[0]), ("right", &jr.sides[1]), ("both", &jr.both)] {
                for (i, c) in counts(cells, j.limit()).iter().enumerate() {
                    text.push_str(&format!("{}\t{}\t{name}\t{}\t{}\t{}\t{}\t{}\n", t.name, j.name(), lat_deg(i), c.far, c.grazing, c.near, c.open));
                }
            }
        }
    }
    put(out.join("ball-counts.tsv"), &text, written)
}

// ------------------------------------------------------------------------------------------
// The numbers for the trunk's seam (the brief's item 6): the shoulder only.

/// Where the armpit's roof and the trunk's side lie on one body, shares of its stature.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Seam {
    /// The exit point straight down from the centre (lat -90): height, distance from the midline.
    pub down: Option<[f64; 2]>,
    /// The run of samples under the centre on the meridians lon 0 and 180, unbroken by a far one,
    /// that holds the ray straight down: its highest exit point and its lowest (height, distance,
    /// and the sample's lat and lon).
    pub apex: Option<[f64; 4]>,
    pub lowest: Option<[f64; 4]>,
    /// The armpit's level (T.1) as a share.
    pub armpit: f64,
    /// The trunk's side at the armpit's level and 20, 40, 60 mm (at our stature) under it: by a
    /// level cut of the trunk's loop (the mean of both sides), and by the exit points of the
    /// meridian lon 180 under the centre.
    pub side_cut: [Option<f64>; 4],
    pub side_ray: [Option<f64>; 4],
    /// The cap: on the meridian lon 0 from straight up down to the first far sample, the greatest
    /// distance from the midline and its height.
    pub cap: Option<[f64; 2]>,
}

/// The ordered samples under the centre on the front meridians: lon 180 from lat 0 down to -90,
/// then lon 0 from -87.5 up to 0. `(lat index, lon index)`.
fn under() -> Vec<(usize, usize)> {
    let mid = LATS / 2;
    let mut v: Vec<(usize, usize)> = (0..=mid).rev().map(|i| (i, LONS / 2)).collect();
    v.extend((1..=mid).map(|i| (i, 0)));
    v
}

/// Reads the seam's numbers off one body's shoulder (the two sides' mean), its stature `s`,
/// and its trunk's level cuts; `under_share`: 20, 40 and 60 mm as shares of our stature.
pub fn seam_of(t: &Traced, fig: &Figure, under_share: &[f64; 4]) -> Seam {
    let both = &t.read(Joint::Shoulder).both;
    let s = t.stature;
    let mut out = Seam { armpit: t.armpit / s, ..Seam::default() };
    let path = under();
    let down_k = path.iter().position(|&(i, _)| i == 0).unwrap_or(0);
    let cell = |(i, j): (usize, usize)| both[at(i, j)];
    if cell(path[down_k]).r.is_some() {
        let c = cell(path[down_k]);
        out.down = Some([c.h, c.m]);
        let (mut a, mut b) = (down_k, down_k);
        while a > 0 && cell(path[a - 1]).r.is_some() {
            a -= 1;
        }
        while b + 1 < path.len() && cell(path[b + 1]).r.is_some() {
            b += 1;
        }
        let run = &path[a..=b];
        let pick = |hi: bool| {
            run.iter().copied().max_by(|&p, &q| {
                let (x, y) = (cell(p).h, cell(q).h);
                if hi { x.total_cmp(&y) } else { y.total_cmp(&x) }
            })
        };
        out.apex = pick(true).map(|p| [cell(p).h, cell(p).m, lat_deg(p.0), lon_deg(p.1)]);
        out.lowest = pick(false).map(|p| [cell(p).h, cell(p).m, lat_deg(p.0), lon_deg(p.1)]);
    }
    // The trunk's side.
    let ray: Vec<(f64, f64)> = (0..LATS / 2).filter_map(|i| {
        let c = both[at(i, LONS / 2)];
        c.r.map(|_| (c.h, c.m))
    }).collect();
    for (k, &u) in under_share.iter().enumerate() {
        let y = t.armpit - u * s;
        out.side_cut[k] = vestigium::trunk_loop(fig, y).map(|l| {
            let e = l.extent();
            (e[1] - e[0]) * 0.5 / s
        });
        let h = y / s;
        out.side_ray[k] = ray.windows(2).find(|w| (w[0].0 - h) * (w[1].0 - h) <= 0.0 && w[0].0 != w[1].0).map(|w| w[0].1 + (h - w[0].0) / (w[1].0 - w[0].0) * (w[1].1 - w[0].1));
    }
    // The cap.
    let mut best: Option<[f64; 2]> = None;
    for i in (0..LATS).rev() {
        let c = both[at(i, 0)];
        if c.r.is_none() {
            break;
        }
        if best.is_none_or(|b| c.m > b[1]) {
            best = Some([c.h, c.m]);
        }
    }
    out.cap = best.map(|b| [b[0], b[1]]);
    out
}

/// One sex's seam: ours and each reference.
pub struct SeamRow {
    pub sex: Sex,
    pub ours: (String, f64, Seam),
    pub refs: Vec<(String, Seam)>,
}

fn seam(o: &Traced, refs: &[&Traced], bods: &[Bod]) -> SeamRow {
    let under: [f64; 4] = UNDER_MM.map(|mm| mm / 1000.0 / o.stature);
    let fig = |name: &str| bods.iter().find(|b| b.name == name).map(|b| &b.fig);
    let empty = Figure::default();
    SeamRow {
        sex: o.sex,
        ours: (o.name.clone(), o.stature, seam_of(o, fig(&o.name).unwrap_or(&empty), &under)),
        refs: refs.iter().map(|r| (r.name.clone(), seam_of(r, fig(&r.name).unwrap_or(&empty), &under))).collect(),
    }
}

/// `ball-seam.tsv` and the index's lines: every value in mm at our stature, ours and the
/// references' mean (with their count and range).
fn seam_tsv(command: &str, rows: &[SeamRow]) -> (String, String) {
    let mut text = head(
        command,
        &[
            "the shoulder's seam numbers (the two sides' mean), mm at ours' stature (a reference's share of its stature times ours'); heights from the floor".to_owned(),
            "down: the exit straight down from the centre (lat -90); apex/lowest: the highest and the lowest exit point of the run of samples under the centre on the meridians lon 0 and 180 that holds the ray straight down, unbroken by a far sample".to_owned(),
            "armpit: T.1's level (the highest at which both arms' runs lie apart from the trunk's); side_cut: half the breadth of the trunk's loop (the largest loop across the midline) by a level cut; side_ray: the distance from the midline of the exit points on the meridian lon 180 under the centre, at that height".to_owned(),
            "cap: on the meridian lon 0 from straight up to the first far sample, the greatest distance from the midline and its height".to_owned(),
        ],
    );
    text.push_str("sex\tquantity\tours_mm\trefs_mean_mm\trefs_n\trefs_least_mm\trefs_most_mm\n");
    let mut said = String::from("seam numbers (shoulder; mm at ours' stature; ours, then the references' mean [least, most] of n):\n");
    for row in rows {
        let s = row.ours.1 * 1000.0;
        type Q = (String, Box<dyn Fn(&Seam) -> Option<f64>>);
        let mut qs: Vec<Q> = vec![
            ("down height".to_owned(), Box::new(|x: &Seam| x.down.map(|v| v[0]))),
            ("down from midline".to_owned(), Box::new(|x: &Seam| x.down.map(|v| v[1]))),
            ("apex height".to_owned(), Box::new(|x: &Seam| x.apex.map(|v| v[0]))),
            ("apex from midline".to_owned(), Box::new(|x: &Seam| x.apex.map(|v| v[1]))),
            ("apex lat".to_owned(), Box::new(|x: &Seam| x.apex.map(|v| v[2]))),
            ("apex lon".to_owned(), Box::new(|x: &Seam| x.apex.map(|v| v[3]))),
            ("lowest height".to_owned(), Box::new(|x: &Seam| x.lowest.map(|v| v[0]))),
            ("lowest from midline".to_owned(), Box::new(|x: &Seam| x.lowest.map(|v| v[1]))),
            ("lowest lat".to_owned(), Box::new(|x: &Seam| x.lowest.map(|v| v[2]))),
            ("lowest lon".to_owned(), Box::new(|x: &Seam| x.lowest.map(|v| v[3]))),
            ("armpit level (T.1) height".to_owned(), Box::new(|x: &Seam| Some(x.armpit))),
            ("apex above the armpit level".to_owned(), Box::new(|x: &Seam| x.apex.map(|v| v[0] - x.armpit))),
        ];
        for (k, mm) in UNDER_MM.iter().enumerate() {
            qs.push((format!("trunk side, level cut, {mm:.0} mm under the armpit level"), Box::new(move |x: &Seam| x.side_cut[k])));
            qs.push((format!("trunk side, meridian lon 180, {mm:.0} mm under the armpit level"), Box::new(move |x: &Seam| x.side_ray[k])));
        }
        qs.push(("cap greatest from midline".to_owned(), Box::new(|x: &Seam| x.cap.map(|v| v[1]))));
        qs.push(("cap greatest: its height".to_owned(), Box::new(|x: &Seam| x.cap.map(|v| v[0]))));
        for (name, f) in &qs {
            let angle = name.ends_with(" lat") || name.ends_with(" lon");
            let unit = if angle { 1.0 } else { s };
            let ours = f(&row.ours.2).map(|v| v * unit);
            let vs: Vec<f64> = row.refs.iter().filter_map(|(_, x)| f(x)).map(|v| v * unit).collect();
            let m = if vs.is_empty() { None } else { Some(vs.iter().sum::<f64>() / vs.len() as f64) };
            let lo = vs.iter().copied().fold(f64::INFINITY, f64::min);
            let hi = vs.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            let f1 = |v: Option<f64>| v.filter(|x| x.is_finite()).map_or_else(|| "-".to_owned(), |x| format!("{x:.1}"));
            text.push_str(&format!("{}\t{name}{}\t{}\t{}\t{}\t{}\t{}\n", row.sex.name(), if angle { " (deg)" } else { "" }, f1(ours), f1(m), vs.len(), f1(Some(lo)), f1(Some(hi))));
            said.push_str(&format!("  {} {name}{}: ours {}, references {} [{}, {}] of {}\n", row.sex.name(), if angle { " (deg)" } else { "" }, f1(ours), f1(m), f1(Some(lo)), f1(Some(hi)), vs.len()));
        }
    }
    (text, said)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> cli::Args {
        cli::Args::new(list.iter().map(|s| (*s).to_owned()).collect())
    }

    #[test]
    fn the_command_needs_its_folders_and_keeps_its_limits() {
        assert!(parse(args(&["--out", "o"])).is_err());
        assert!(parse(args(&["--refs", "r"])).is_err());
        let r = parse(args(&["--refs", "r", "--out", "o"])).unwrap();
        assert_eq!((r.ours, r.subdiv), (vec![Sex::Male, Sex::Female], 2));
        assert_eq!(parse(args(&["--refs", "r", "--out", "o", "--ours", "none"])).unwrap().ours, Vec::<Sex>::new());
        assert_eq!(parse(args(&["--refs", "r", "--out", "o", "--ours", "female"])).unwrap().ours, vec![Sex::Female]);
        assert!(parse(args(&["--refs", "r", "--out", "o", "--ours", "anime"])).is_err());
        assert!(parse(args(&["--refs", "r", "--out", "o", "--subdiv", "3"])).is_err());
        assert!(parse(args(&["--refs", "r", "--out", "o", "--extra"])).is_err());
        let long = "x".repeat(MAX_PATH + 1);
        assert!(parse(args(&["--refs", &long, "--out", "o"])).is_err());
    }

    #[test]
    fn joints_csv_is_read_for_the_pose_traced_only() {
        let text = "id,pose,bone,parent,head_x,head_y,head_z,tail_x,tail_y,tail_z,length\n\
            b,rest,upperarm01.L,shoulder01.L,9,9,9,0,0,0,1\n\
            b,arms-35,upperarm01.L,shoulder01.L,0.18,1.39,0.02,0,0,0,1\n";
        let h = Heads::parse(text).unwrap();
        assert_eq!(h.of("b", "upperarm01.L").unwrap(), [0.18, 1.39, 0.02]);
        assert!(h.of("b", "upperleg01.L").is_err());
        assert!(Heads::parse("id,pose\n").is_err());
        assert!(Heads::parse("id,pose,bone,parent,head_x,head_y,head_z\nb,arms-35,x,y,1,nan,2\n").is_err());
    }

    #[test]
    fn a_figure_moved_by_one_step_carries_its_joints_and_a_turned_one_is_refused() {
        let raw = Figure { positions: vec![[0.0, 0.0, 0.0], [1.0, 2.0, 3.0]], tris: vec![] };
        let moved = Figure { positions: vec![[0.5, -1.0, 0.25], [1.5, 1.0, 3.25]], tris: vec![] };
        assert_eq!(moved_by(&raw, &moved).unwrap(), [0.5, -1.0, 0.25]);
        let turned = Figure { positions: vec![[0.0, 0.0, 0.0], [-1.0, 2.0, -3.0]], tris: vec![] };
        assert!(moved_by(&raw, &turned).is_err());
    }

    /// A body of boxes in our convention, for the rule's arithmetic.
    fn bod(stature: f64, crotch: f64, shoulder: [f64; 3], hip: [f64; 3]) -> Bod {
        let mirror = |p: [f64; 3]| [-p[0], p[1], p[2]];
        Bod {
            name: "b".to_owned(),
            sex: Sex::Male,
            ours: false,
            stature,
            axis: BodyAxis { ankles: [0.08 * stature, 0.01], head: [0.93 * stature, 0.05], lean_deg: 0.0 },
            crotch,
            armpit: 0.75 * stature,
            fig: Figure::default(),
            about: String::new(),
            own: [[shoulder, mirror(shoulder)], [hip, mirror(hip)]],
        }
    }

    #[test]
    fn the_rule_puts_the_average_bodys_joint_at_its_own_centre_and_scales_to_another() {
        let avg = bod(1.75, 0.80, [0.187, 1.40, 0.02], [0.110, 0.886, 0.01]);
        for j in JOINTS {
            let r = rule_of(j, &avg);
            for side in [Side::Left, Side::Right] {
                let off = avg.off(j, &r, side);
                assert!(off.iter().all(|v| v.abs() < 1e-12), "{j:?} {side:?}: {off:?}");
            }
        }
        let r = rule_of(Joint::Hip, &avg);
        assert!((r.cy - 0.086 / 1.75).abs() < 1e-12, "the hip's height above the crotch");
        // Another body: the hip's centre keeps its height above that body's crotch, the
        // shoulder's its share of stature; x is mirrored on the right.
        let other = bod(1.60, 0.70, [0.0; 3], [0.0; 3]);
        let c = other.centre(Joint::Hip, &r, Side::Right);
        assert!((c[1] - (0.70 + 0.086 / 1.75 * 1.60)).abs() < 1e-12 && c[0] < 0.0);
        let rs = rule_of(Joint::Shoulder, &avg);
        let c = other.centre(Joint::Shoulder, &rs, Side::Left);
        assert!((c[1] - 1.40 / 1.75 * 1.60).abs() < 1e-12 && (c[0] - 0.187 / 1.75 * 1.60).abs() < 1e-12);
        assert!((c[2] - (other.axis.z_at(c[1]) + rs.cz * 1.60)).abs() < 1e-12);
    }

    #[test]
    fn a_mean_needs_half_the_references_and_its_spread_is_the_farthest_from_it() {
        let cell = |r: Option<f64>| Cell { r, deg: 0.0, h: 0.0, m: 0.0, open: false };
        let k = LATS * LONS;
        let a: Vec<Cell> = (0..k).map(|s| cell(if s == 0 { None } else { Some(0.05) })).collect();
        let b: Vec<Cell> = (0..k).map(|s| cell(if s <= 1 { None } else { Some(0.07) })).collect();
        let c: Vec<Cell> = (0..k).map(|_| cell(Some(0.09))).collect();
        let m = mean(&[&a, &b, &c]);
        assert_eq!((m.n[0], m.r[0]), (1, None), "one of three: no mean");
        assert_eq!(m.n[1], 2);
        assert!((m.r[1].unwrap() - 0.07).abs() < 1e-12 && (m.spread[1].unwrap() - 0.02).abs() < 1e-12);
        assert!((m.r[5].unwrap() - 0.07).abs() < 1e-12);
        let both = both(&a, &c);
        assert_eq!(both[0].r, None);
        assert!((both[3].r.unwrap() - 0.07).abs() < 1e-12);
        assert_eq!(agreement(&a, &c).1, 1);
    }

    /// The real references, when a folder of them is named (never in the repository).
    #[test]
    fn the_average_mans_centre_and_both_sides_agree_on_the_posed_reference() {
        let Some(dir) = std::env::var_os("SPECULA_TABULA_POSED") else {
            println!("the_average_mans_centre_and_both_sides_agree_on_the_posed_reference: skipped: SPECULA_TABULA_POSED names no folder of posed reference bodies (they are never in this repository)");
            return;
        };
        let dir = PathBuf::from(dir);
        let heads = Heads::parse(&std::fs::read_to_string(dir.join("JOINTS.csv")).unwrap()).unwrap();
        let avg = load_ref(&dir.join("mpfb-m01-average-arms-35.glb"), &heads).unwrap();
        let rules = [rule_of(Joint::Shoulder, &avg), rule_of(Joint::Hip, &avg)];
        // J.2's figures from the joints' table: the shoulder 0.107 out at 0.800; the hip 0.063
        // out, 0.049 above the crotch.
        assert!((rules[0].cx - 0.107).abs() < 0.0006 && (rules[0].cy - 0.800).abs() < 0.0006, "{:?}", rules[0]);
        assert!((rules[1].cx - 0.063).abs() < 0.0006 && (rules[1].cy - 0.049).abs() < 0.0006, "{:?}", rules[1]);
        let t = trace(&avg, &rules).unwrap();
        for j in JOINTS {
            let jr = t.read(j);
            assert_eq!(jr.winding, [1, 1], "{j:?}");
            let (worst, _) = agreement(&jr.sides[0], &jr.sides[1]);
            // The posed MakeHuman GLB has hip vertices mirror-symmetric to 0.0001 mm, but
            // Blender triangulates non-planar gluteal/sacral quads with opposite diagonals on
            // the left and right sides, creating up to ~4.6 mm (0.0027 of stature) dihedral bow
            // at the hip while the shoulder stays under 0.1 mm (0.00005). Check both the peak
            // and the median so any frame/mirror sign error fails immediately.
            let mut diffs: Vec<f64> = jr.sides[0].iter().zip(&jr.sides[1]).filter_map(|(a, b)| Some((a.r? - b.r?).abs())).collect();
            let med = radii::median(&mut diffs).unwrap_or(f64::INFINITY);
            let peak_limit = match j {
                Joint::Shoulder => 0.0005,
                Joint::Hip => 0.003,
            };
            assert!(worst < peak_limit, "{j:?}: left and right differ by {worst} of stature (limit {peak_limit})");
            assert!(med < 0.0003, "{j:?}: median left-right difference {med} of stature");
            let numbered = jr.both.iter().filter(|c| c.r.is_some()).count();
            assert!(numbered > LATS * LONS / 4, "{j:?}: {numbered} samples with a number");
        }
    }

    /// Documents and proves the upstream `specula-model` (`homo::forma`) shoulder defect:
    /// our mean man's mesh is closed and outward-wound at his own shoulder joint, but under the
    /// J.2 male common-centre rule (`cz = -0.0174` behind the body axis, from `mpfb-m01-average`)
    /// the centre lands ~3 mm behind his elliptical upper-back skin (`forma.rs` rows 9-10), so
    /// `radii::ball` legitimately refuses both shoulders with `centre_outside_the_solid`
    /// (winding 0 on all rays). His hip and the mean woman's shoulder and hip stay inside, and
    /// left and right agree to sub-micrometre precision on our symmetric triangulation.
    #[test]
    fn our_mean_mans_shoulder_common_centre_lies_behind_his_back_skin() {
        let male_rules = [
            Rule { cx: 0.107229, cy: 0.800089, cz: -0.017428 },
            Rule { cx: 0.063349, cy: 0.049374, cz: -0.021978 },
        ];
        let female_rules = [
            Rule { cx: 0.096969, cy: 0.793929, cz: -0.015422 },
            Rule { cx: 0.059670, cy: 0.049677, cz: -0.013091 },
        ];

        let ours_m = load_ours(Sex::Male, 2).unwrap();
        let soup_m = Soup::new(&[&ours_m.fig]);
        // At our mean man's own shoulder joint, the mesh is closed and outward-wound (winding 1).
        let own_ball = radii::ball(&soup_m, ours_m.own[0][0], Side::Left, Joint::Shoulder.limit() * ours_m.stature).unwrap();
        assert_eq!((own_ball.winding, own_ball.agreeing, own_ball.open()), (1, LATS * LONS, 0));

        // Under the J.2 common-centre rule, the shoulder centre lies behind the back skin (~3 mm
        // outside in -z): +z ray enters the skin first (+1) then exits the front (-1), winding 0.
        let c_sh = ours_m.centre(Joint::Shoulder, &male_rules[0], Side::Left);
        let fwd_hits = soup_m.crossings(c_sh, [0.0, 0.0, 1.0]);
        assert_eq!(fwd_hits.len(), 2, "expected entry + exit along +z from outside back skin: {fwd_hits:?}");
        assert_eq!((fwd_hits[0].sign, fwd_hits[1].sign), (1, -1));
        assert!(fwd_hits[0].t > 0.001 && fwd_hits[0].t < 0.010, "back skin clearance: {:.4} m", fwd_hits[0].t);
        assert!(soup_m.crossings(c_sh, [0.0, 0.0, -1.0]).is_empty(), "nothing behind back skin along -z");

        let tm = trace(&ours_m, &male_rules).unwrap();
        assert_eq!(tm.read(Joint::Shoulder).winding, [0, 0]);
        assert_eq!(tm.read(Joint::Shoulder).refused.len(), 2);
        assert!(tm.read(Joint::Shoulder).refused.iter().all(|s| s.contains("centre_outside_the_solid")));
        assert_eq!(tm.read(Joint::Hip).winding, [1, 1]);
        let (hip_m_lr, hip_m_one) = agreement(&tm.read(Joint::Hip).sides[0], &tm.read(Joint::Hip).sides[1]);
        assert!(hip_m_lr < 1e-6 && hip_m_one == 0, "ours male hip L/R diff {hip_m_lr}, one-sided {hip_m_one}");

        // Our mean woman's shoulder and hip both stay inside under the female J.2 rule.
        let ours_f = load_ours(Sex::Female, 2).unwrap();
        let tf = trace(&ours_f, &female_rules).unwrap();
        for j in JOINTS {
            let jr = tf.read(j);
            assert_eq!(jr.winding, [1, 1], "ours female {j:?}");
            assert!(jr.refused.is_empty(), "ours female {j:?}: {:?}", jr.refused);
            let (lr, one) = agreement(&jr.sides[0], &jr.sides[1]);
            assert!(lr < 1e-6 && one == 0, "ours female {j:?} L/R diff {lr}, one-sided {one}");
        }
    }
}
