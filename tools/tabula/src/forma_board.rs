//! `tabula form-board`: the looking rig of the form mend (FORM_MEND 1). For a body of ours, or
//! for a reference model read from a GLB, the same clay pictures and the same numbers, so that
//! ours beside a real one is something every lane can look at.
//!
//! ```text
//! tabula form-board --ours male|female|anime [--pct P] [--build B] [--subdiv 1] --out DIR
//! tabula form-board --ref PATH.glb [--mesh NAME,#K] [--up +y] [--turn 0] --out DIR
//! tabula form-board --ours male --ref PATH.glb [...] --out DIR      (the board: side by side)
//! tabula form-board --ours male --ref A.glb --ref B.glb --ref C.glb [...] --out DIR  (and the envelope)
//! tabula form-board ... --turning [--turn-scale L] [--turn-within 3] [--slack-h 0.005] [--slack-u 0.1] [--turn-arms]
//! tabula form-board ... --profile                                  (the face's profile board, FORM_MEND 3.4)
//! tabula form-board --ours male --ref A.glb [--ref B.glb ...] --trace [--credit TEXT ...]  (the trace, FORM_MEND T.1)
//! tabula form-board --ours male --ref A.glb [...] --trace --credit TEXT [...] --emit-rust FILE|--check-rust FILE
//! ```
//!
//! A reference model is looked at and compared with. Its path comes from the command line, and
//! its pictures and tables go where `--out` says, never into this repository; the one exception
//! is the trace's number table (owner, 2026-12-17: Relatum `m6/part11c/form/trace-rule`), which
//! `--emit-rust` writes as Rust data for `specula-model`, references named by file name only.

mod adaequatio;
pub mod articulus;
mod delineatio;
mod fictum;
mod flexus;
mod involucrum;
mod lectio;
mod littera;
mod pictura;
mod profilum;
mod sectio;
pub mod caput;
pub mod crinis;
mod vestigium;

use std::path::{Path, PathBuf};

use specula_corpus::{ansur, Body, Sex};
use specula_model::homo::forma::{self, BodyStyleOverrides};
use specula_model::homo::{self, Homo};

use specula_core::json::Json;

use crate::cli;
use pictura::{Camera, Clay, Row, Tile};
use sectio::Figure;

const HELP: &str = "\
tabula form-board: the same clay pictures and cut numbers for a body of ours and a reference

  tabula form-board --ours male|female|anime [--pct P] [--build B] [--subdiv 1] --out DIR
  tabula form-board --ref PATH.glb [--mesh NAME|#K,...] [--up +x|-x|+y|-y|+z|-z] [--turn 0|90|180|270] [--accept-lean] --out DIR
  tabula form-board --ours male --ref PATH.glb [...] --out DIR
  tabula form-board --ours male --ref A.glb --ref B.glb --ref C.glb [--mesh ...] --out DIR

  --ours     our body, built through specula_model::homo::forma (anime: the female body, anime style)
  --pct      its stature's percentile among the survey's people of its sex, 1 to 99 (default: the
             mean body); --build: its weight in standard errors from the usual for that stature, -3 to 3
  --subdiv   subdivision, 0 to 2 (default 1)
  --ref      a GLB or glTF file, read as stored (no skinning); its meshes are listed. Up to 6, each
             with a file name of its own; more than one needs --ours
  --mesh     which of its meshes (numbers from the list, or names), at most 16 (default: the one
             with the most triangles); one --mesh, --up, --turn and --accept-lean apply to every --ref
  --up/--turn  the file's up axis and a turn about up, when the guess (longest axis; toes ahead) is
             wrong; a figure whose toes are more than 2 deg from a quarter turn is refused unless --turn
             is given (then cut as it stands, the angle said)
  --accept-lean  cut a figure whose axis (ankles to head) is more than 4 deg from the vertical
             as it stands, the angle said; without it such a figure is refused (--turn does not
             waive this, nor --accept-lean the toes' angle)
  --from-ankles  the envelope's front-to-back positions from the ankles' vertical; without it
             they are measured from each figure's own axis (ankles to head), leaving its lean out
  --from/--to  the heights cut, fractions of stature, 0 to 1 (default 0 and 1; --to at least 0.01
             above --from): the hundred levels, the figure pictures, the tables and the envelope
             all take that range (--from 0.84 --to 1: the head at its own scale, its regions cut
             at our face's landmarks)
  --within   the envelope summary's tolerance, a fraction of stature, 0 to 0.1 (default 0): beside
             each count of rows outside the band, how many lie outside by more than it; its first
             line gives both totals. For the columns in fractions of stature only
  --within-shape  the same for the shape columns (full, widest_at), in their own units, 0 to 1
             (default 0.03)
  --turning  the turning map (a crease, a ledge, a ridge as numbers): in the front, side (the
             figure's left) and back views, how far the shading normal turns in L, along (a level
             crease) and across (a vertical one), ridge or groove; for ours alone, a reference alone,
             ours against references, or (with several --ref and no --ours) the first reference
             against the others. Writes turn-front.png, turn-side.png, turn-back.png,
             turn-envelope.tsv and turn-summary.txt (our totals past the references and short of
             them, the floor, and the twenty largest places of each)
  --turn-scale  L, a fraction of stature, 0.001 to 0.02 (default 0.004; 0.002 when --from/--to
             span less than a quarter of stature)
  --turn-arms  take the arms and hands in with the body; unless told, they are left out (what
             lies outside the trunk's and the legs' runs of each height's cut) and measured apart
  --turn-within  degrees past the references' band (with none: degrees) from which a pixel
             counts, 0 to 90 (default 3: a long weak band is a place; the ranking by size keeps
             specks out)
  --slack-h/--slack-u  how near a reference's place counts as the same place: in height, a
             fraction of stature, 0.0005 to 0.05 (default 0.005); across the outline, 0.01 to 0.5
             (default 0.1)
  --profile  the face's profile board: the midline's outline (within 2 mm of the midplane) and
             the side curves 10, 20 and 30 mm out, cut from the surface; the profile's points found
             on them by rule (glabella, nasion, the tip, subnasale, the lips, stomion, the groove,
             pogonion, menton, the throat); the measures a face is described by, beside the
             references' and the published norms (for ours, by its sex); sections across the
             nose's ridge, its base, the lips and the chin. For ours alone, a reference alone, ours
             against references, or (with several --ref and no --ours) the first reference against
             the others. The head: 0.84 to 1 of stature unless --from/--to are given. Writes
             profile.png, profile-sections.png, profile.tsv, profile-measures.tsv and
             profile-summary.txt (its first line in INDEX.txt)
  --trace    the trace (FORM_MEND T.1): our body and each reference cut at the same stations (a
             fraction inside a region between anchors found by rule on every mesh: the crotch,
             the trunk's least breadth, the armpit), each member's loop normalised by its own box,
             rho at 72 angles, its harmonics to order 8 and the remainder; needs --ours and at
             least one --ref. Writes trace-ours.tsv, trace-NAME.tsv and trace-rho-NAME.tsv for each
             figure, trace-mean.tsv, trace-miss.tsv, trace-MEMBER.png and trace.txt (its first line,
             the mean miss, in INDEX.txt). The files name each reference by its file name only
  --credit   with --trace: the source and licence of a reference, in the order of --ref (one a
             reference at most, each at most 300 characters on one line), written beside its name
  --emit-rust FILE  with --trace, --ours male|female and a --credit for each reference: writes
             that sex's block of the Rust data file (specula-model homo/vestigium/truncus_data.rs):
             the references' stations and their mean, six decimals; the other sex's block is kept
  --check-rust FILE  the same file made again from this run; exits 1 on any difference
  --ref-mh   MakeHuman's raw folder (base mesh, targets, macro rule, rig, tapes; CC0, read at run
             time): each --sliders makes an adult reference body from slider numbers, after the --ref
             files, the body group only, grounded and brought as a GLB is; NAME-joints.tsv (the
             default rig placed) and NAME-vertices.tsv (MakeHuman's index and vertex groups) beside it
  --sliders  a JSON file (an object of sliders, or one with a \"sliders\" object), or inline
             gender=1,age=0.55,muscle=0.5,weight=0.5 (and proportions, height, cupsize, firmness,
             african, asian, caucasian); 0 to 1 each; an age under 0.5 (25 years) is refused
  --tapes    with --ref-mh: MakeHuman's twenty tapes on each body made, and beside each the
             engine's measure of the same name on a body of ours, where one exists (tapes.tsv)
  --fit-survey  male, female or both, with --ref-mh and --out only: the sliders (muscle, weight,
             proportions; a woman's cupsize and firmness) whose body reads the survey's mean hip,
             waist and chest at the survey's mean heights (shares of stature), by a deterministic
             search; writes fit-SEX-RUN.tsv (the measures, the fullness of each level against the
             survey's and the default body's, the heights, MakeHuman's tapes) and
             fit-SEX-RUN.sliders.json (for --sliders)
  --fit-run  a (default; age 0.5, height 0.5), b (age free from 0.5 to 0.75) or c (height free)

Writes figure.png (front, three quarters, side, back at one scale: stature 700 px), head.png,
close.png (trunk, hand, knee, foot), cuts.tsv and INDEX.txt; with both, board-*.png side by side
(a row a model), cuts-ours.tsv, cuts-ref.tsv and cuts-diff.tsv (ours minus the reference; with
several, cuts-ref-NAME.tsv and cuts-diff-NAME.tsv), and the envelope of the references round ours:
cuts-envelope.tsv (each hundredth and column: the references' least and greatest, ours, how far
outside), envelope-summary.txt (rows outside by column and region) and envelope.png (the front and
side outlines, height upward, one scale; the references' band, ours, the rows outside marked).
With one reference the band is that one line, and the files say so.
";

/// One of the six axes a file's up may be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Axis {
    pub index: usize,
    pub negative: bool,
}

impl Axis {
    fn parse(s: &str) -> Option<Axis> {
        let (neg, name) = match s.as_bytes().first()? {
            b'-' => (true, &s[1..]),
            b'+' => (false, &s[1..]),
            _ => (false, s),
        };
        let index = ["x", "y", "z"].iter().position(|a| a.eq_ignore_ascii_case(name))?;
        Some(Axis { index, negative: neg })
    }
    fn name(self) -> String {
        format!("{}{}", if self.negative { "-" } else { "+" }, ["X", "Y", "Z"][self.index])
    }
}

/// The figure brought to our convention, and what was done to bring it.
pub struct Brought {
    pub fig: Figure,
    pub stature: f64,
    pub notes: Vec<String>,
    /// The figure's own axis, ankles to head, in the convention it was brought to.
    pub axis: sectio::BodyAxis,
}

impl Brought {
    fn short(&self) -> String {
        self.notes.join("; ")
    }
}

/// Why a figure is not brought to the convention: a code, the words, and the numbers behind it
/// (AGENTS rule 5). Written out as one JSON object.
#[derive(Clone, Debug, PartialEq)]
pub struct Refused {
    pub code: &'static str,
    pub message: String,
    pub numbers: Vec<(&'static str, f64)>,
}

impl Refused {
    fn new(code: &'static str, message: String, numbers: &[(&'static str, f64)]) -> Refused {
        Refused { code, message, numbers: numbers.to_vec() }
    }
    /// The number named `name`.
    #[cfg(test)]
    fn number(&self, name: &str) -> Option<f64> {
        self.numbers.iter().find(|(n, _)| *n == name).map(|&(_, v)| v)
    }
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut pairs = vec![("code".to_owned(), Json::from(self.code)), ("message".to_owned(), Json::from(self.message.as_str()))];
        pairs.extend(self.numbers.iter().map(|&(n, v)| (n.to_owned(), Json::from(v))));
        write!(f, "{}", Json::obj(pairs))
    }
}

impl From<Refused> for String {
    fn from(r: Refused) -> String {
        r.to_string()
    }
}

/// How far (degrees) the body's axis may lean from the vertical before a figure is refused
/// (unless `--accept-lean` is given). A real upright body measures up to 2.0 by this axis (the
/// head's middle sits naturally ahead of the ankles': MPFB m04-slim-tall), so the limit is twice
/// that.
pub const LEAN_LIMIT_DEG: f64 = 4.0;

/// How far (degrees) the toes may point from a quarter turn before a figure is refused (unless
/// `--turn` is given).
pub const TURN_LIMIT_DEG: f64 = 2.0;

/// The heights (fractions of stature) of the body's axis: the ankles' middle and the head's.
const AXIS_ANKLES: f64 = 0.08;
const AXIS_HEAD: f64 = 0.93;

/// The middle of a level cut's extent, `(x, z)`, or `None` where the cut is empty.
fn middle_of_cut(fig: &Figure, y: f64) -> Option<[f64; 2]> {
    let segs = sectio::cut(fig, y);
    let pts: Vec<[f64; 2]> = segs.iter().flat_map(|s| [s[0], s[1]]).collect();
    let ext = |k: usize| {
        let lo = pts.iter().map(|p| p[k]).fold(f64::MAX, f64::min);
        let hi = pts.iter().map(|p| p[k]).fold(f64::MIN, f64::max);
        (lo + hi) * 0.5
    };
    (!pts.is_empty()).then(|| [ext(0), ext(1)])
}

/// A proper rotation that takes the axis `a` to +Y.
fn up_to_y(p: [f64; 3], a: Axis) -> [f64; 3] {
    let [x, y, z] = p;
    match (a.index, a.negative) {
        (1, false) => [x, y, z],
        (1, true) => [x, -y, -z],
        (2, false) => [x, z, -y],
        (2, true) => [x, -z, y],
        (0, false) => [-y, x, z],
        _ => [y, -x, z],
    }
}

/// A turn about +Y by a whole number of quarter turns (exact).
fn turn_y(p: [f64; 3], quarters: i32) -> [f64; 3] {
    let [x, y, z] = p;
    match quarters.rem_euclid(4) {
        0 => [x, y, z],
        1 => [z, y, -x],
        2 => [-x, y, -z],
        _ => [-z, y, x],
    }
}

/// How many runs a level cut of the figure has across `x` and across `z`, the more of the two.
fn runs_both_ways(fig: &Figure, y: f64) -> usize {
    let segs = sectio::cut(fig, y);
    let swapped: Vec<sectio::Segment> = segs.iter().map(|s| [[s[0][1], s[0][0]], [s[1][1], s[1][0]]]).collect();
    sectio::runs(&segs).len().max(sectio::runs(&swapped).len())
}

/// Brings a figure to our convention: +Y up, facing +Z, its lowest point on the floor (`y = 0`),
/// the head's midline at `x = 0`, the vertical through the ankles at `z = 0`, metres. Says
/// what it did. `up` and `turn` (quarter turns about up) replace the guesses when given.
///
/// Turns are whole quarter turns only, so a figure whose toes point more than
/// [`TURN_LIMIT_DEG`] from a quarter turn, or whose axis (the ankles' middle at 0.08 of stature
/// to the head's at 0.93) leans more than [`LEAN_LIMIT_DEG`] from the vertical, is refused. Each
/// check has its own waiver: a told `turn` waives the toes' check, `accept_lean` the axis's. A
/// waived angle is left in and said in the notes (which the caption, the INDEX and the table's
/// header carry).
pub fn bring(mut fig: Figure, up: Option<Axis>, turn: Option<i32>, accept_lean: bool) -> Result<Brought, Refused> {
    let empty = || Refused::new("no_vertices", "the figure has no vertices".to_owned(), &[]);
    let mut notes = Vec::new();
    // A triangle of no area (its corners on one line, to rounding) bounds nothing: its cut would
    // be a run of no width, so it is left out.
    let before = fig.tris.len();
    let p = &fig.positions;
    fig.tris.retain(|t| {
        let [a, b, c] = t.map(|i| p[i as usize]);
        let (u, v) = ([b[0] - a[0], b[1] - a[1], b[2] - a[2]], [c[0] - a[0], c[1] - a[1], c[2] - a[2]]);
        let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        let w = [c[0] - b[0], c[1] - b[1], c[2] - b[2]];
        let longest = [u, v, w].iter().map(|e| e[0] * e[0] + e[1] * e[1] + e[2] * e[2]).fold(0.0, f64::max);
        (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt() > f64::EPSILON * longest
    });
    if fig.tris.len() < before {
        notes.push(format!("{} triangles of no area left out", before - fig.tris.len()));
    }
    let (lo, hi) = fig.bounds().ok_or_else(empty)?;
    // Up: as told, or the longest axis.
    let axis = match up {
        Some(a) => {
            notes.push(format!("up {} as told", a.name()));
            a
        }
        None => {
            let ext = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
            let index = (0..3).max_by(|&a, &b| ext[a].total_cmp(&ext[b]).then(b.cmp(&a))).unwrap_or(1);
            Axis { index, negative: false }
        }
    };
    for p in &mut fig.positions {
        *p = up_to_y(*p, axis);
    }
    if up.is_none() {
        // Which end is up: two feet at the floor, one head at the crown.
        let (lo, hi) = fig.bounds().ok_or_else(empty)?;
        let s0 = hi[1] - lo[1];
        let (foot, crown) = (runs_both_ways(&fig, lo[1] + 0.03 * s0), runs_both_ways(&fig, hi[1] - 0.03 * s0));
        let flip = crown >= 2 && foot == 1;
        if flip {
            for p in &mut fig.positions {
                *p = up_to_y(*p, Axis { index: 1, negative: true });
            }
        }
        let found = Axis { index: axis.index, negative: flip };
        notes.push(if found == (Axis { index: 1, negative: false }) {
            "up +Y as stored".to_owned()
        } else {
            format!("up was {} (longest axis, feet {foot} runs vs crown {crown}): turned to +Y", found.name())
        });
    }
    // Units: a person is between 0.3 and 3 metres.
    let (lo, hi) = fig.bounds().ok_or_else(empty)?;
    let tall = hi[1] - lo[1];
    let unit = if tall > 300.0 {
        notes.push(format!("{tall:.0} tall: read as millimetres"));
        0.001
    } else if tall > 30.0 {
        notes.push(format!("{tall:.1} tall: read as centimetres"));
        0.01
    } else {
        1.0
    };
    for p in &mut fig.positions {
        *p = [p[0] * unit, (p[1] - lo[1]) * unit, p[2] * unit];
    }
    let stature = tall * unit;
    if !(0.3..=3.0).contains(&stature) {
        return Err(Refused::new(
            "not_a_person_size",
            format!("{stature:.3} m tall after the unit's guess ({tall} as stored, read as {unit} m): a person is 0.3 to 3 m"),
            &[("stature_m", stature), ("as_stored", tall), ("unit_m", unit), ("least_m", 0.3), ("most_m", 3.0)],
        ));
    }
    if middle_of_cut(&fig, 0.01 * stature).is_none() || middle_of_cut(&fig, AXIS_ANKLES * stature).is_none() {
        return Err(Refused::new("no_feet", "no feet: the cut at 0.01 or 0.08 of stature is empty".to_owned(), &[("stature_m", stature)]));
    }
    // Facing: as told, or where the toes point from the ankles. The middle of a cut's extent:
    // through the soles it lies ahead of the ankles, since a foot reaches further forward of the
    // ankle than its heel does behind.
    let toes = match (middle_of_cut(&fig, 0.01 * stature), middle_of_cut(&fig, AXIS_ANKLES * stature)) {
        (Some(f), Some(a)) => {
            let d = [f[0] - a[0], f[1] - a[1]];
            (d[0].hypot(d[1]) >= 0.005 * stature).then_some(d)
        }
        _ => None,
    };
    let quarters = match turn {
        Some(q) => {
            notes.push(format!("turned {} deg about up as told", q * 90));
            q
        }
        None => match toes {
            Some(d) => {
                // The quarter turn that takes the toes' direction nearest to +Z.
                let q = if d[1].abs() >= d[0].abs() {
                    if d[1] > 0.0 { 0 } else { 2 }
                } else if d[0] > 0.0 {
                    3
                } else {
                    1
                };
                notes.push(if q == 0 {
                    format!("facing +Z as stored (toes {:.3} of stature ahead)", d[1] / stature)
                } else {
                    format!("facing was {}: turned {} deg about up", ["+Z", "-X", "-Z", "+X"][q as usize], q * 90)
                });
                q
            }
            None => {
                notes.push(if middle_of_cut(&fig, 0.01 * stature).is_some() {
                    "facing not found (toes not ahead of the ankles): left as stored".to_owned()
                } else {
                    "facing not found (no feet): left as stored".to_owned()
                });
                0
            }
        },
    };
    for p in &mut fig.positions {
        *p = turn_y(*p, quarters);
    }
    // What is left of the toes' angle after the quarter turn: degrees from +Z, toward +X.
    let toe_off = toes.map(|d| {
        let t = turn_y([d[0], 0.0, d[1]], quarters);
        t[0].atan2(t[2]).to_degrees()
    });
    // Midline: the middle of the head's run, the run of the cut at 0.93 of stature nearest the
    // middle of the figure's bounds (so that something apart from the head at its height, a
    // raised hand or a stray piece, is not taken for it).
    let (blo, bhi) = fig.bounds().ok_or_else(empty)?;
    let centre = (blo[0] + bhi[0]) * 0.5;
    let gap = |r: &sectio::Run| ((r.x0 - centre).max(centre - r.x1).max(0.0), (r.mid()[0] - centre).abs());
    let head = sectio::runs(&sectio::cut(&fig, AXIS_HEAD * stature))
        .into_iter()
        .min_by(|a, b| gap(a).partial_cmp(&gap(b)).unwrap_or(std::cmp::Ordering::Equal))
        .ok_or_else(|| Refused::new("no_head", "no head: the cut at 0.93 of stature is empty".to_owned(), &[("stature_m", stature)]))?;
    let dx = head.mid()[0];
    if (dx - centre).abs() > 0.05 * stature {
        notes.push(format!(
            "the head's middle lies {:.3} m ({:.3} of stature) from the middle of the figure's bounds: something lies apart from the body",
            (dx - centre).abs(),
            (dx - centre).abs() / stature
        ));
    }
    for p in &mut fig.positions {
        p[0] -= dx;
    }
    // The body's axis: from the ankles' middle to the head's; how far it leans from the vertical.
    let h = [0.0, head.mid()[1]];
    let ankles = middle_of_cut(&fig, AXIS_ANKLES * stature).ok_or_else(|| {
        Refused::new("no_feet", "no feet: the cut at 0.08 of stature is empty".to_owned(), &[("stature_m", stature)])
    })?;
    let rise = (AXIS_HEAD - AXIS_ANKLES) * stature;
    let (ax, az) = (h[0] - ankles[0], h[1] - ankles[1]);
    let lean_deg = ax.hypot(az).atan2(rise).to_degrees();
    // Each check is waived by its own flag only: `--accept-lean` the lean, `--turn` the facing.
    {
        let (off, side, fwd) = (lean_deg, ax.atan2(rise).to_degrees(), az.atan2(rise).to_degrees());
        let said = format!("axis ankles to head {off:.1} deg from vertical ({side:+.1} toward +x, {fwd:+.1} toward +z)");
        if off > LEAN_LIMIT_DEG {
            let Some(why) = accept_lean.then_some("--accept-lean") else {
                return Err(Refused::new(
                    "off_vertical",
                    format!("{said}: more than {LEAN_LIMIT_DEG} deg; the tables would cut it slanted (give --accept-lean to cut it as it stands)"),
                    &[("lean_deg", off), ("toward_x_deg", side), ("toward_z_deg", fwd), ("limit_deg", LEAN_LIMIT_DEG)],
                ));
            };
            notes.push(format!("{said}: LEFT IN, not corrected ({why})"));
        } else {
            notes.push(said);
        }
    }
    if let Some(off) = toe_off {
        let said = format!("toes {off:+.1} deg from +Z (toward +x) after the quarter turn");
        if off.abs() > TURN_LIMIT_DEG {
            let Some(why) = turn.is_some().then_some("--turn told") else {
                return Err(Refused::new(
                    "off_quarter_turn",
                    format!("{said}: more than {TURN_LIMIT_DEG} deg; turns are whole quarter turns (give --turn to cut it as it stands)"),
                    &[("toe_angle_deg", off), ("limit_deg", TURN_LIMIT_DEG)],
                ));
            };
            notes.push(format!("{said}: LEFT IN, not corrected ({why})"));
        } else {
            notes.push(said);
        }
    }
    // The ankles' vertical: the middle of the two legs where they are slimmest above the feet.
    let mut best: Option<(f64, f64)> = None;
    for i in 0..=14 {
        let l = sectio::level(&fig, (0.05 + 0.005 * i as f64) * stature);
        if let (Some(r), Some(lft)) = (l.leg_r, l.leg_l) {
            let depth = r.depth() + lft.depth();
            let z = (r.mid()[1] + lft.mid()[1]) * 0.5;
            if best.is_none_or(|(d, _)| depth < d) {
                best = Some((depth, z));
            }
        }
    }
    let Some((_, dz)) = best else {
        return Err(Refused::new(
            "no_feet",
            "no feet: no two legs, one each side of the midline, between 0.05 and 0.12 of stature".to_owned(),
            &[("stature_m", stature)],
        ));
    };
    for p in &mut fig.positions {
        p[2] -= dz;
    }
    notes.push(format!("floor y 0, midline x 0, ankles z 0 (moved x {:+.3}, z {:+.3} m)", -dx, -dz));
    notes.push(format!("stature {stature:.3} m"));
    let axis = sectio::BodyAxis {
        ankles: [AXIS_ANKLES * stature, ankles[1] - dz],
        head: [AXIS_HEAD * stature, h[1] - dz],
        lean_deg,
    };
    Ok(Brought { fig, stature, notes, axis })
}

/// The standard normal's quantile (Acklam's rational approximation, relative error under 1.2e-9).
fn quantile(p: f64) -> f64 {
    const A: [f64; 6] = [-3.969683028665376e1, 2.209460984245205e2, -2.759285104469687e2, 1.38357751867269e2, -3.066479806614716e1, 2.506628277459239];
    const B: [f64; 5] = [-5.447609879822406e1, 1.615858368580409e2, -1.556989798598866e2, 6.680131188771972e1, -1.328068155288572e1];
    const C: [f64; 6] = [-7.784894002430293e-3, -3.223964580411365e-1, -2.400758277161838, -2.549732539343734, 4.374664141464968, 2.938163982698783];
    const D: [f64; 4] = [7.784695709041462e-3, 3.224671290700398e-1, 2.445134137142996, 3.754408661907416];
    let tail = |q: f64| (((((C[0] * q + C[1]) * q + C[2]) * q + C[3]) * q + C[4]) * q + C[5]) / ((((D[0] * q + D[1]) * q + D[2]) * q + D[3]) * q + 1.0);
    if p < 0.02425 {
        tail((-2.0 * p.ln()).sqrt())
    } else if p > 1.0 - 0.02425 {
        -tail((-2.0 * (1.0 - p).ln()).sqrt())
    } else {
        let q = p - 0.5;
        let r = q * q;
        (((((A[0] * r + A[1]) * r + A[2]) * r + A[3]) * r + A[4]) * r + A[5]) * q / (((((B[0] * r + B[1]) * r + B[2]) * r + B[3]) * r + B[4]) * r + 1.0)
    }
}

/// What `--ours` asks for.
struct Ours {
    which: String,
    pct: Option<f64>,
    build: Option<f64>,
    subdiv: u32,
}

/// Where our body's joints are, as fractions of the stature of its mesh (from its lowest point
/// to its highest, as [`bring`] takes it): what the envelope's regions are cut at.
fn joints_of(man: &Homo, fig: &Figure, lm: &homo::caput::HeadLandmarks) -> Result<involucrum::Joints, String> {
    use specula_corpus::frame::{Joint, Side};
    let (lo, hi) = fig.bounds().ok_or("our body has no vertices")?;
    let s = hi[1] - lo[1];
    let f = |y: f64| (y - lo[1]) / s;
    let at = |j: Joint| f(man.frame.at(j)[1]);
    let both = |j: fn(Side) -> Joint| (at(j(Side::Left)) + at(j(Side::Right))) * 0.5;
    let crotch = man.body().dimension("crotch_height").ok_or("our body has no crotch height")? / 1000.0 - man.drop;
    // The face's landmarks, from the head the body was built with (all six, or none).
    let mark = |n: &str| lm.pt(n).map(|p| f(p[1]));
    let face = match ["head.face.glabella", "head.face.sellion", "head.face.subnasale", "head.mouth.sublabiale", "head.face.menton"].map(mark) {
        [Some(glabella), Some(sellion), Some(subnasale), Some(sublabiale), Some(menton)] => {
            Some(involucrum::Face { glabella, sellion, subnasale, sublabiale, menton, neck_mid: f(lm.neck_mid_y()) })
        }
        _ => None,
    };
    Ok(involucrum::Joints {
        face,
        knee: both(Joint::Knee),
        crotch: f(crotch),
        pelvis: at(Joint::Pelvis),
        waist: at(Joint::Waist),
        ribs: at(Joint::Ribs),
        chest: at(Joint::Chest),
        shoulder: both(Joint::Shoulder),
        neck: at(Joint::Neck),
        head: at(Joint::Head),
    })
}

/// Our body, built through `homo::forma`, with eyes, what it is, and where its joints are.
fn build_ours(o: &Ours) -> Result<(Figure, String, involucrum::Joints), String> {
    build_ours_with_man(o).map(|(fig, about, joints, _)| (fig, about, joints))
}

/// [`build_ours`], and the body it was built from (its skeleton's joints in the mesh's place).
fn build_ours_with_man(o: &Ours) -> Result<(Figure, String, involucrum::Joints, Homo), String> {
    let (sex, anime) = match o.which.as_str() {
        "male" => (Sex::Male, false),
        "female" => (Sex::Female, false),
        "anime" => (Sex::Female, true),
        w => return Err(format!("--ours takes male, female or anime, not {w:?}")),
    };
    let typical = Body::typical(sex);
    let body = match (o.pct, o.build) {
        (None, None) => typical,
        (pct, build) => {
            let stature = match pct {
                Some(p) => {
                    let row = ansur::row(sex, "stature").ok_or("the survey has no stature row")?;
                    (row.mean + quantile(p / 100.0) * row.sd) / 1000.0
                }
                None => typical.stature(),
            };
            Body::with_build(sex, stature, build.unwrap_or(0.0)).map_err(|e| format!("our body: {e}"))?
        }
    };
    let man = Homo::new(&body, &homo::SHAPING);
    let built = if anime { forma::build_styled(&man, o.subdiv, &BodyStyleOverrides::anime()) } else { forma::build(&man, o.subdiv) }
        .map_err(|e| format!("our body: {e}"))?;
    let mesh = built.finalize(75.0);
    let fig = Figure {
        positions: mesh.positions.iter().map(|p| p.map(f64::from)).collect(),
        tris: mesh.indices.as_chunks::<3>().0.to_vec(),
    };
    let about = format!(
        "ours {} ({} body{}{}, stature {:.3} m, weight {:.1} kg; homo::forma subdivision {}, eyes included, {} triangles)",
        o.which,
        sex.name(),
        o.pct.map_or_else(String::new, |p| format!(", stature percentile {p}")),
        if anime { ", anime style" } else { "" },
        body.stature(),
        body.weight(),
        o.subdiv,
        fig.tris.len()
    );
    let joints = joints_of(&man, &fig, &built.head_landmarks)?;
    Ok((fig, about, joints, man))
}

/// A model ready to look at: brought to the convention, its clay and what it is.
struct Model {
    label: String,
    about: String,
    brought: Brought,
    clay: Clay,
    meshes: Vec<String>,
    /// Our body's joints (a reference has none).
    joints: Option<involucrum::Joints>,
    /// Our body's sex, for the profile's norms (a reference's is not known: no norm is printed).
    sex: Option<Sex>,
    /// A name fit for a file's: the reference's file stem.
    name: String,
}

/// The views of a sheet.
struct ViewSet {
    name: &'static str,
    cams: Vec<(String, Camera)>,
}

const FIG_W: usize = 600;
const FIG_H: usize = 800;
const CLOSE: usize = 400;
/// Stature on the figure's pictures, pixels: the same for every model.
const STATURE_PX: f64 = 700.0;

const FRONT: [f64; 3] = [0.0, 0.0, 1.0];
const BACK: [f64; 3] = [0.0, 0.0, -1.0];
const RIGHT_SIDE: [f64; 3] = [-1.0, 0.0, 0.0];
const LEFT_SIDE: [f64; 3] = [1.0, 0.0, 0.0];
const THREE_QUARTER: [f64; 3] = [std::f64::consts::FRAC_1_SQRT_2, 0.0, std::f64::consts::FRAC_1_SQRT_2];

/// Where the left hand is (the figure's +x side): the lowest run of a cut beyond the body's
/// run, and a hand's length above it.
fn left_hand(fig: &Figure, s: f64) -> ([f64; 3], String) {
    let outer = |y: f64| -> Option<sectio::Run> {
        let rs = sectio::runs(&sectio::cut(fig, y));
        let body = rs.iter().position(|r| r.x0 <= 0.0 && 0.0 <= r.x1).or_else(|| rs.iter().position(|r| r.x0 > 0.0))?;
        rs.get(body + 1).copied()
    };
    for i in 0..=128 {
        let y = (0.30 + 0.0025 * i as f64) * s;
        if outer(y).is_some() {
            // The middle of the hand: the mean of the outer runs' middles over a hand's length
            // (0.1 of stature) above the fingertips, the hand slanting with the arm.
            let mids: Vec<([f64; 2], f64)> =
                (0..=16).filter_map(|j| { let yj = y + 0.00625 * j as f64 * s; outer(yj).map(|r| (r.mid(), yj)) }).collect();
            let n = mids.len() as f64;
            let c = [mids.iter().map(|m| m.0[0]).sum::<f64>() / n, mids.iter().map(|m| m.1).sum::<f64>() / n, mids.iter().map(|m| m.0[1]).sum::<f64>() / n];
            return (c, format!("left hand: fingertips at {:.3} of stature", y / s));
        }
    }
    let l = sectio::level(fig, 0.45 * s);
    let x = l.whole.map_or(0.2 * s, |w| w[1] - 0.04 * s);
    ([x, 0.45 * s, 0.0], "left hand: not apart from the body; the view is at 0.45 of stature, the outside".to_owned())
}

fn views(m: &Model, span: sectio::Span) -> (ViewSet, ViewSet, ViewSet, Vec<String>) {
    let s = m.brought.stature;
    let fig = &m.brought.fig;
    let mut notes = Vec::new();
    // The whole figure, or the range of heights told, STATURE_PX tall: its foot (the floor, for
    // the whole) at 95 % of the picture's height. A range is centred front to back on the
    // figure's axis at its middle.
    let k = STATURE_PX / ((span.to - span.from) * s);
    let mid_axis = if span.is_whole() { 0.0 } else { m.brought.axis.z_at((span.from + span.to) * 0.5 * s) };
    let centre = [0.0, span.from * s + (FIG_H as f64 * 0.95 - FIG_H as f64 * 0.5) / k, mid_axis];
    let figure_cam = |dir| {
        let mut c = Camera::looking(dir, centre, k, FIG_W, FIG_H);
        c.floor = true;
        c
    };
    let of_range = |v: &str| if span.is_whole() { v.to_owned() } else { format!("{v}, {:.3} to {:.3} of stature", span.from, span.to) };
    let figure = ViewSet {
        name: "figure",
        cams: vec![
            (of_range("front"), figure_cam(FRONT)),
            (of_range("three quarters, front left"), figure_cam(THREE_QUARTER)),
            (of_range("side, from its right"), figure_cam(RIGHT_SIDE)),
            (of_range("back"), figure_cam(BACK)),
        ],
    };
    let close = |dir, at: [f64; 3], half: f64| Camera::looking(dir, at, CLOSE as f64 * 0.5 / (half * s), CLOSE, CLOSE);
    let mid_z = |h: f64| sectio::level(fig, h * s).trunk.map_or(0.0, |r| r.mid()[1]);
    let head_c = [0.0, 0.92 * s, mid_z(0.935)];
    let head = ViewSet {
        name: "head",
        cams: vec![
            ("head, front".to_owned(), close(FRONT, head_c, 0.09)),
            ("head, three quarters".to_owned(), close(THREE_QUARTER, head_c, 0.09)),
            ("head, profile from its right".to_owned(), close(RIGHT_SIDE, head_c, 0.09)),
        ],
    };
    let trunk_c = [0.0, 0.635 * s, mid_z(0.70)];
    // The body's own run at each height: the trunk's, or below it from the right leg's outside to
    // the left leg's; a hand or an arm held away is outside it.
    let step = 0.001 * s;
    let spans: Vec<Option<[f64; 2]>> = (0..=1000)
        .map(|i| {
            let l = sectio::level(fig, i as f64 * step);
            l.trunk.map(|r| [r.x0, r.x1]).or_else(|| Some([l.leg_r?.x0, l.leg_l?.x1]))
        })
        .collect();
    let mut trunk_side = close(RIGHT_SIDE, trunk_c, 0.21);
    trunk_side.keep = Some(pictura::Band { y0: 0.0, step, spans, margin: 0.008 * s });
    let (hand_c, hand_note) = left_hand(fig, s);
    notes.push(hand_note);
    let leg_at = |h: f64| -> [f64; 3] {
        let l = sectio::level(fig, h * s);
        let c = l.leg_l.or(l.trunk).map_or([0.1 * s, 0.0], |r| r.mid());
        [c[0], h * s, c[1]]
    };
    let knee_c = leg_at(0.28);
    let foot = leg_at(0.02);
    let foot_c = [foot[0], 0.05 * s, foot[2]];
    let close_set = ViewSet {
        name: "close",
        cams: vec![
            ("trunk, front".to_owned(), close(FRONT, trunk_c, 0.21)),
            ("trunk, side from its right, arms cut away where apart from the body".to_owned(), trunk_side),
            ("trunk, back".to_owned(), close(BACK, trunk_c, 0.21)),
            ("left hand, front".to_owned(), close(FRONT, hand_c, 0.085)),
            ("left hand, outside".to_owned(), close(LEFT_SIDE, hand_c, 0.085)),
            ("left knee, front".to_owned(), close(FRONT, knee_c, 0.07)),
            ("left knee, outside".to_owned(), close(LEFT_SIDE, knee_c, 0.07)),
            ("left foot, outside".to_owned(), close(LEFT_SIDE, foot_c, 0.085)),
            ("left foot, front".to_owned(), close(FRONT, foot_c, 0.085)),
        ],
    };
    (figure, head, close_set, notes)
}

fn tiles(m: &Model, set: &ViewSet) -> Vec<Tile> {
    set.cams
        .iter()
        .map(|(name, cam)| Tile { rgba: pictura::render(&m.clay, cam), w: cam.w, h: cam.h, caption: format!("{}: {name}", m.label) })
        .collect()
}

fn write_sheet(dir: &Path, name: &str, rows: &[Row], written: &mut Vec<PathBuf>) -> Result<(), String> {
    let (img, w, h) = pictura::sheet(rows);
    let path = dir.join(name);
    pictura::write_png(&path, &img, w, h)?;
    written.push(path);
    Ok(())
}

fn write_text(path: PathBuf, text: &str, written: &mut Vec<PathBuf>) -> Result<(), String> {
    std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
    written.push(path);
    Ok(())
}

fn header(m: &Model) -> String {
    format!("{}. {}", m.about, m.brought.short())
}

fn table_about(m: &Model, how: &How) -> Vec<String> {
    let mut v = vec![m.about.clone()];
    if !how.span.is_whole() {
        v.push(range_said(how.span));
    }
    v.extend(m.brought.notes.iter().cloned());
    let (open, of) = sectio::open_loops(&m.brought.fig, m.brought.stature, how.span);
    v.push(format!("shape loops (the largest of the trunk's run and each leg's, at each level): {} of {of} closed{}", of - open, if open > 0 { ", the rest open chains closed straight across" } else { "" }));
    v
}

/// The line a range's files carry.
fn range_said(span: sectio::Span) -> String {
    format!("HEIGHTS {:.4} TO {:.4} OF STATURE (--from, --to): the hundred levels are the middles of the hundredths of that range, for every figure alike", span.from, span.to)
}

/// Pictures, table and index of one model, into `dir`.
fn one(m: &Model, how: &How, dir: &Path, written: &mut Vec<PathBuf>) -> Result<Vec<String>, String> {
    let (figure, head, close, notes) = views(m, how.span);
    let head_line = header(m);
    for set in [&figure, &head, &close] {
        write_sheet(dir, &format!("{}.png", set.name), &[Row { header: head_line.clone(), tiles: tiles(m, set) }], written)?;
    }
    let rows = sectio::table(&m.brought.fig, m.brought.stature, how.span, Some(&m.brought.axis));
    write_text(dir.join("cuts.tsv"), &sectio::tsv(&rows, &table_about(m, how), how.span), written)?;
    Ok(notes)
}

/// Ours and the references side by side (a row each), view for view, and the difference tables:
/// `cuts-ref.tsv` and `cuts-diff.tsv` with one reference, `cuts-ref-NAME.tsv` and
/// `cuts-diff-NAME.tsv` with several.
fn board(ours: &Model, refs: &[Model], how: &How, dir: &Path, written: &mut Vec<PathBuf>) -> Result<Vec<String>, String> {
    let (of, oh, oc, mut notes) = views(ours, how.span);
    let rviews: Vec<(ViewSet, ViewSet, ViewSet, Vec<String>)> = refs.iter().map(|r| views(r, how.span)).collect();
    for (i, name) in ["figure", "head", "close"].into_iter().enumerate() {
        let mut rows = vec![Row { header: header(ours), tiles: tiles(ours, [&of, &oh, &oc][i]) }];
        for (r, v) in refs.iter().zip(&rviews) {
            rows.push(Row { header: header(r), tiles: tiles(r, [&v.0, &v.1, &v.2][i]) });
        }
        write_sheet(dir, &format!("board-{name}.png"), &rows, written)?;
    }
    for v in &rviews {
        notes.extend(v.3.iter().cloned());
    }
    let table = |m: &Model| sectio::table(&m.brought.fig, m.brought.stature, how.span, Some(&m.brought.axis));
    let ot = table(ours);
    write_text(dir.join("cuts-ours.tsv"), &sectio::tsv(&ot, &table_about(ours, how), how.span), written)?;
    for r in refs {
        let suffix = if refs.len() == 1 { String::new() } else { format!("-{}", r.name) };
        let rt = table(r);
        write_text(dir.join(format!("cuts-ref{suffix}.tsv")), &sectio::tsv(&rt, &table_about(r, how), how.span), written)?;
        let mut about = vec![format!("OURS MINUS THE REFERENCE, as fractions of each one's own stature: {} minus {}", ours.label, r.label)];
        about.extend(table_about(ours, how));
        about.extend(table_about(r, how));
        write_text(dir.join(format!("cuts-diff{suffix}.tsv")), &sectio::tsv(&sectio::difference(&ot, &rt), &about, how.span), written)?;
    }
    Ok(notes)
}

/// The envelope of the references round ours (FORM_MEND 1, "The envelope"): `cuts-envelope.tsv`,
/// `envelope-summary.txt` and `envelope.png`. With no reference, nothing is written.
fn write_envelope(ours: &Model, refs: &[Model], how: &How, dir: &Path, written: &mut Vec<PathBuf>) -> Result<Vec<String>, String> {
    if refs.is_empty() {
        return Ok(Vec::new());
    }
    let joints = ours.joints.ok_or("the envelope's regions are cut at our body's joints, and this model has none")?;
    let regions = involucrum::regions(&joints, how.span);
    let rows_of = |m: &Model| involucrum::rows(&m.brought.fig, m.brought.stature, how.span, (!how.from_ankles).then_some(&m.brought.axis));
    let orows = rows_of(ours);
    let rrows: Vec<(String, Vec<involucrum::Row>)> = refs.iter().map(|r| (r.name.clone(), rows_of(r))).collect();
    let env = involucrum::envelope(&orows, &rrows.iter().map(|(_, r)| r.clone()).collect::<Vec<_>>());
    let named: Vec<String> = refs.iter().map(|r| format!("{}: {}", r.label, r.about)).collect();
    let leans: Vec<(String, sectio::BodyAxis)> = std::iter::once(ours).chain(refs).map(|m| (m.label.clone(), m.brought.axis)).collect();
    let mut said = Vec::new();
    if !how.span.is_whole() {
        said.push(range_said(how.span));
        if joints.face.is_some() {
            said.push("The head's regions are cut at OUR face's landmarks (named in each region's rule below), as fractions of our stature.".to_owned());
        }
    }
    said.extend(involucrum::positions_said(&leans, !how.from_ankles));
    let about = involucrum::about(&format!("{}: {}", ours.label, ours.about), &named, &regions, &said);
    write_text(dir.join("cuts-envelope.tsv"), &involucrum::tsv(&env, &regions, &about, how.span), written)?;
    write_text(dir.join("envelope-summary.txt"), &involucrum::summary(&env, &regions, &about, how.span, how.within), written)?;
    let names: Vec<&str> = refs.iter().map(|r| r.name.as_str()).collect();
    let plot = delineatio::Plot {
        title: format!(
            "ENVELOPE: {} AGAINST {} {}: {}",
            ours.label,
            refs.len(),
            if refs.len() == 1 { "REFERENCE" } else { "REFERENCES" },
            names.join(", ")
        ),
        ours_label: ours.about.clone(),
        ours: &orows,
        refs: &rrows,
        regions: &regions,
        span: how.span,
        side_zero: if how.from_ankles { "0 THE ANKLES" } else { "0 THE AXIS" },
        leans: leans.iter().map(|(n, a)| format!("{}: {:+.1} DEG", n.to_uppercase(), a.forward_deg())).collect::<Vec<_>>().join(", "),
    };
    let (img, w, h, outside) = delineatio::draw(&plot);
    let path = dir.join("envelope.png");
    pictura::write_png(&path, &img, w, h)?;
    written.push(path);
    let mut notes = vec![format!(
        "envelope: {} reference(s); ours outside the band at {} points of the front graph, {} of the side graph, {} of how full and {} of where widest (the rows by column and region are in envelope-summary.txt)",
        refs.len(),
        outside[0],
        outside[1],
        outside[2],
        outside[3]
    )];
    if refs.len() == 1 {
        notes.push("envelope: ONE REFERENCE, so the band is that one line and every difference from it counts as outside".to_owned());
    }
    Ok(notes)
}

/// The turning map (FORM_MEND 1, "The turning map") of `measured`, against `refs` where there are
/// any: `turn-front.png`, `turn-side.png`, `turn-back.png`, `turn-envelope.tsv` and
/// `turn-summary.txt`.
fn write_turning(measured: &Model, refs: &[Model], how: &How, t: Turning, dir: &Path, written: &mut Vec<PathBuf>) -> Result<Vec<String>, String> {
    let l = t.scale.unwrap_or_else(|| flexus::default_scale(how.span));
    let map_of = |m: &Model, view| flexus::map(&m.clay, view, m.brought.stature, how.span, l).map_err(|e| format!("{}: {e}", m.label));
    // The body's spans of x at each row's height, of each figure (the arms and hands are the rest),
    // unless they are taken in.
    let spans = |m: &Model| body_spans(&m.brought.fig, m.brought.stature, how.span, l);
    let (ours_spans, refs_spans): (Option<Spans>, Vec<Spans>) = if t.arms { (None, Vec::new()) } else { (Some(spans(measured)), refs.iter().map(spans).collect()) };
    let mut views = Vec::with_capacity(3);
    for view in flexus::View::ALL {
        let rs = refs.iter().map(|r| map_of(r, view)).collect::<Result<Vec<_>, String>>()?;
        let ours = map_of(measured, view)?;
        let tol = |m: &flexus::Map| m.pixel_m();
        let v = match &ours_spans {
            None => flexus::measure(ours, rs, t.slack, t.within),
            Some(os) => {
                let (ob, oa) = flexus::split(&ours, os, tol(&ours));
                let (rb, ra): (Vec<flexus::Map>, Vec<flexus::Map>) = rs.iter().zip(&refs_spans).map(|(r, s)| flexus::split(r, s, tol(r))).unzip();
                let mut v = flexus::measure(ob, rb, t.slack, t.within);
                v.arms = Some(Box::new(flexus::measure(oa, ra, t.slack, t.within)));
                v
            }
        };
        views.push(v);
    }
    let regions = measured.joints.map(|j| flexus::of_regions(&involucrum::regions(&j, how.span)));
    let mut about = vec![format!("TURNING MAP of {}: {}", measured.label, measured.about)];
    for (i, r) in refs.iter().enumerate() {
        about.push(format!("reference {}: {}: {}", i + 1, r.label, r.about));
    }
    if refs.is_empty() {
        about.push("NO REFERENCE: the rows and places are ours alone, against the limit in degrees".to_owned());
    } else if refs.len() == 1 {
        about.push("ONE REFERENCE: its greatest near a place is that one figure's".to_owned());
    }
    if !how.span.is_whole() {
        about.push(range_said(how.span));
    }
    about.push(format!(
        "L = {l} of stature{} ({:.1} mm on {}); a pixel is L/2. At each pixel and in each direction of the picture, the turning is the angle in degrees between the shading normals of the two pixels L/2 to either side, over their distance in space, times L: degrees turned in L of surface. A pixel whose surface faces more than {} deg from the eye is left to another view (the count is under BY VIEW). along: the pair one above the other (a level crease or ledge); across: side by side (a vertical ridge or groove). ridge: the normals fan out, (n2 - n1).(p2 - p1) > 0; groove: they close. A pair more than {} L apart in space is an overhang (the edge of something in front of something else): not a turning, counted apart.",
        if t.scale.is_none() { " (the default for this range)" } else { " (--turn-scale)" },
        l * measured.brought.stature * 1000.0,
        measured.label,
        flexus::FACING_DEG,
        flexus::OVERHANG
    ));
    about.push("The normal is the one the clay pictures are shaded with: the vertices welded by place, their triangles' normals summed by area, mixed across each triangle (a file's own normals are not read).".to_owned());
    about.push(format!(
        "Views: front, side (from the figure's left) and back, orthographic. h: the pixel's height, a fraction of stature. u: its place across the row's outline in that view: 0 at the midline (front, back) or the back edge (side), 1 at the outer or the front edge (the arms, where they reach further, are the outer edge). Each row's value of a kind: the {}th percentile over the row's pixels whose pair in that direction is whole (0 where it is of the other kind).",
        (flexus::PERCENTILE * 100.0).round()
    ));
    about.push(format!(
        "Slack: a reference's pixel within {} of stature in height and {} in u is at the same place (--slack-h, --slack-u). The envelope's least and greatest are over every reference's rows within the slack in height. The limit: {} deg (--turn-within).",
        t.slack.h, t.slack.u, t.within
    ));
    match &regions {
        Some(r) => {
            about.push("Regions by height, fractions of stature, cut at OUR body's joints (as the cuts' envelope):".to_owned());
            for b in r {
                about.push(format!("  {:<9} {:.3} to {:.3}", b.name, b.from, b.to));
            }
        }
        None => about.push("The measured figure has no joints (a reference): its rows are counted by tenth of the range only.".to_owned()),
    }
    about.push(if t.arms {
        "Arms and hands: taken in with the body (--turn-arms).".to_owned()
    } else {
        "Arms and hands: left out of the rows, the places and the totals, and measured apart at the summary's end (--turn-arms takes them in). At each row's height the body is the run of the cut that holds the midline (the trunk, the neck and head), or with none the run nearest the midline on each side (the legs), as the board's sections tell them; a pixel whose place lies outside those runs (by more than a pixel) is an arm's or a hand's, of ours and of each reference alike. An arm that touches the trunk, or a hand that touches a thigh, is in the same run and counted as the body's. u is then taken across the body's own outline.".to_owned()
    });
    about.push("What it does not say: whether a form is the right form (a smooth wrong nose passes), nor anything of a view it does not draw (under the chin, the top of the head). The references have creases where people have them (lids, lips, nostrils, ears, the buttock's fold): ours is read against theirs, place by place.".to_owned());
    write_text(dir.join("turn-envelope.tsv"), &flexus::tsv(&views, &about, how.span), written)?;
    let ref_labels: Vec<String> = refs.iter().map(|r| r.label.clone()).collect();
    let summary = flexus::summary(&views, &about, regions.as_deref(), how.span, t.within, &ref_labels);
    write_text(dir.join("turn-summary.txt"), &summary, written)?;
    let (worst, lacking) = (flexus::worst(&views), flexus::most_lacking(&views));
    for m in &views {
        let header = format!(
            "TURNING MAP, {} VIEW: {} (red ridges, blue grooves, full at {} deg; dull yellow an overhang; grey where it turns little){}",
            m.view.name().to_uppercase(),
            measured.label,
            flexus::FULL_DEG,
            if refs.is_empty() { "" } else { "; last two tiles: ours past the references' greatest, and short of their least, within the slack" }
        );
        write_sheet(dir, &format!("turn-{}.png", m.view.name()), &[Row { header, tiles: flexus::tiles(m, &measured.label, &ref_labels, &worst, &lacking) }], written)?;
    }
    Ok(flexus::total_lines(&views, &ref_labels).into_iter().map(|l| format!("turning: {l}")).collect())
}

/// The face's profile board (FORM_MEND 3.4, the lead's ruling of 2026-12-17) of `measured`, against
/// `refs` where there are any, read between the heights `span` (fractions of each figure's own
/// stature): `profile.png`, `profile-sections.png`, `profile.tsv`, `profile-measures.tsv` and
/// `profile-summary.txt`. Returns the summary's first line for INDEX.txt.
fn write_profile(measured: &Model, refs: &[Model], span: sectio::Span, dir: &Path, written: &mut Vec<PathBuf>) -> Result<Vec<String>, String> {
    let read = |m: &Model| profilum::read(&m.brought.fig, span.from * m.brought.stature, span.to * m.brought.stature);
    let face = read(measured);
    let faces: Vec<profilum::Face> = refs.iter().map(read).collect();
    let rows = profilum::table(&face, &faces.iter().collect::<Vec<_>>(), measured.sex);
    let ref_labels: Vec<String> = refs.iter().map(|r| r.label.clone()).collect();
    let named: Vec<(&str, &profilum::Face)> = refs.iter().map(|r| r.label.as_str()).zip(&faces).collect();
    let mut about = vec![format!("PROFILE of {}: {}", measured.label, measured.about)];
    for (i, r) in refs.iter().enumerate() {
        about.push(format!("reference {}: {}: {}", i + 1, r.label, r.about));
    }
    if refs.is_empty() {
        about.push("NO REFERENCE: the measures are this face's alone (out_by is not read)".to_owned());
    } else if refs.len() == 1 {
        about.push("ONE REFERENCE: its range is that one face's value".to_owned());
    }
    about.push(format!("Heights {:.3} to {:.3} of each figure's own stature (--from/--to; the head unless told).", span.from, span.to));
    about.push(match measured.sex {
        Some(s) => format!("Norms: the published means and standard deviations for {} adults, each with its source (only comparison where its licence says so).", s.name()),
        None => "Norms: none printed: the measured figure's sex is not known (a reference).".to_owned(),
    });
    about.push("out_by: how far the measured value lies outside the references' least and greatest (0 within). The first line ranks by out_by over the references' own range (at least 1 mm or deg, or 0.05 of a ratio).".to_owned());
    write_text(dir.join("profile-measures.tsv"), &profilum::measures_tsv(&rows, &measured.label, &ref_labels, &about), written)?;
    let summary = profilum::summary(&rows, (&measured.label, &face), &named, &about);
    write_text(dir.join("profile-summary.txt"), &summary, written)?;
    let all: Vec<(&str, &profilum::Face)> = std::iter::once((measured.label.as_str(), &face)).chain(named.iter().copied()).collect();
    write_text(dir.join("profile.tsv"), &profilum::curves_tsv(&all, &about), written)?;
    write_sheet(dir, "profile.png", &[profilum::picture((&measured.label, &face), &named)], written)?;
    write_sheet(dir, "profile-sections.png", &[profilum::sections_picture((&measured.label, &face), &named)], written)?;
    Ok(vec![format!("profile: {}", profilum::first_line(&rows, &measured.label, refs.len()))])
}

/// What the dense table's part of a trace gives back: the page's section, the lines said above the
/// emitted block, and the table.
struct DenseOut {
    page: String,
    lines: Vec<String>,
    table: vestigium::densa::Table,
}

/// The dense table (FORM_MEND 2.2, the fit, step 0): every body cut at 96 stations by 144 angles
/// (`trace-dense-NAME.tsv`, the men also through their alignment, `trace-dense-mapped-NAME.tsv`),
/// the table (`--ours male`: the references' mean aligned through crotch, seat and armpit;
/// `--ours female`: the first reference's own; `trace-dense-table.tsv`), ours against it through
/// the landmark map and at plain fractions (`trace-dense-miss.tsv`) and the sheet
/// (`trace-dense.png`).
#[allow(clippy::too_many_arguments, reason = "the trace's own parts, passed through once")]
fn write_dense(ours: &Model, ot: &vestigium::Trace, refs: &[Model], rts: &[vestigium::Trace], ask: &TraceAsk, head: &[String], dir: &Path, written: &mut Vec<PathBuf>) -> Result<DenseOut, String> {
    use vestigium::densa;
    let cut = |m: &Model, t: &vestigium::Trace| densa::dense(&m.brought.fig, m.brought.stature, &m.brought.axis, t.anchors, &|f| f).map_err(|e| format!("the dense cut of {}: {e}", m.label));
    let ours_d = cut(ours, ot)?;
    let own = refs.iter().zip(rts).map(|(r, t)| cut(r, t)).collect::<Result<Vec<_>, _>>()?;
    let names: Vec<&str> = refs.iter().map(|r| r.name.as_str()).collect();
    let (table, men, how) = if ask.which == "female" {
        let t = densa::own_table(&own[0]).map_err(|e| format!("the women's table ({}): {e}", refs[0].label))?;
        (t, None, format!("the women's table is {}'s own (the first reference), cut at its own plain fractions; {} kept as tables for later (their TSVs), not in the table", names[0], if names.len() > 1 { names[1..].join(", ") } else { "no other".to_owned() }))
    } else {
        let bodies: Vec<densa::Body> = refs.iter().zip(rts).map(|(r, t)| densa::Body { fig: &r.brought.fig, stature: r.brought.stature, axis: &r.brought.axis, anchors: t.anchors }).collect();
        let m = densa::men(&bodies)?;
        (m.table.clone(), Some(m), format!("the men's table is the mean of {}, each cut at the table's stations by plain fractions of his own way from crotch to armpit, the mean loop normalised by its own box again, b, d and beta plain means, the waist found on the mean's b and the seat on the mean's back line by the rules", names.join(", ")))
    };
    let with = |m: &Model, a: &vestigium::Anchors| {
        let mut h = head.to_vec();
        h.push(format!("this file: {}: {}", m.label, m.about));
        h.push(vestigium::armpit_loops_said(a, m.brought.stature));
        h
    };
    write_text(dir.join("trace-dense-ours.tsv"), &densa::dense_tsv(&ours_d, &with(ours, &ot.anchors)), written)?;
    for (i, (r, d)) in refs.iter().zip(&own).enumerate() {
        write_text(dir.join(format!("trace-dense-{}.tsv", r.name)), &densa::dense_tsv(d, &with(r, &d.anchors)), written)?;
        if let Some(m) = &men {
            write_text(dir.join(format!("trace-dense-mapped-{}.tsv", r.name)), &densa::dense_tsv(&m.mapped[i], &with(r, &d.anchors)), written)?;
        }
    }
    let mut th = head.to_vec();
    th.push(format!("this file: the table: {how}"));
    write_text(dir.join("trace-dense-table.tsv"), &densa::table_tsv(&table, &th), written)?;
    let labels: Vec<String> = refs.iter().map(|r| r.label.clone()).collect();
    let pairs: Vec<(&str, &densa::Dense)> = labels.iter().map(String::as_str).zip(&own).collect();
    let ask_page = densa::PageAsk {
        ours_label: &ours.label,
        ours: &ours_d,
        table: &table,
        how: &how,
        refs: &pairs,
        men: men.as_ref(),
        bulge_of: (ask.which == "female").then(|| (labels[0].as_str(), &own[0])),
    };
    let (page, miss) = densa::page(&ask_page)?;
    let mut mh = th.clone();
    mh.push(format!("ours: {}: {}", ours.label, ours.about));
    write_text(dir.join("trace-dense-miss.tsv"), &(mh.iter().map(|l| format!("# {l}\n")).collect::<String>() + &miss), written)?;
    let ref_cuts: Vec<&densa::Dense> = match &men {
        Some(m) => m.plain.iter().collect(),
        None => own.iter().collect(),
    };
    write_sheet(dir, "trace-dense.png", &densa::sheet(&ask_page, &ref_cuts, &labels)?, written)?;
    let mut lines = vec![
        format!("table: {how}"),
        format!("table: seat_f {:.6}, waist_f {:.6}{}", table.seat_f, table.waist_f, if table.waist_edge { " (NO WAIST BY THE RULE on the table: the middle of its least levels, at the window's edge)" } else { "" }),
        format!("table: {}", densa::flagged_said(&table)),
    ];
    if let Some(m) = &men {
        lines.push(format!("table: {}", densa::seats_said(m)));
        lines.push(densa::SPREAD_HEAD.to_owned());
        for (a, p) in m.spread_mapped.iter().zip(&m.spread_plain) {
            lines.push(format!("  {}: mean {:.4}, greatest {:.4} at f {:.3} | mean {:.4}, greatest {:.4} at f {:.3}", a.name, a.mean, a.most, a.at, p.mean, p.most, p.at));
        }
    }
    Ok(DenseOut { page, lines, table })
}

/// The trace (FORM_MEND T.1) of ours against `refs`: `trace-ours.tsv`, `trace-NAME.tsv` and
/// `trace-rho-NAME.tsv` (ours: `trace-rho-ours.tsv`), `trace-mean.tsv`, `trace-miss.tsv`,
/// `trace-MEMBER.png` and `trace.txt`. Returns the page's first line for INDEX.txt.
fn write_trace(ours: &Model, refs: &[Model], ask: &TraceAsk, dir: &Path, written: &mut Vec<PathBuf>) -> Result<Vec<String>, String> {
    if refs.is_empty() {
        return Err("the trace reads our body against references: give at least one --ref".to_owned());
    }
    let tr = |m: &Model, share: Option<f64>| vestigium::trace(&m.brought.fig, m.brought.stature, &m.brought.axis, share).map_err(|e| format!("the trace of {}: {e}", m.label));
    let rts = refs.iter().map(|r| tr(r, None)).collect::<Result<Vec<_>, String>>()?;
    // Ours, where it has no waist by the rule, takes the references' mean share (of those with one).
    let shares: Vec<f64> = rts.iter().filter(|t| !t.anchors.edge).map(|t| t.anchors.waist_share()).collect();
    let ot = tr(ours, (!shares.is_empty()).then(|| shares.iter().sum::<f64>() / shares.len() as f64))?;
    let figures: Vec<(&str, &vestigium::Trace)> = std::iter::once((ours.label.as_str(), &ot)).chain(refs.iter().map(|r| r.label.as_str()).zip(&rts)).collect();
    let about = vestigium::about(&ask.command, &figures, &ask.refs);
    let with = |m: &Model| {
        let mut h = about.clone();
        h.push(format!("this file: {}: {}", m.label, m.about));
        h
    };
    write_text(dir.join("trace-ours.tsv"), &vestigium::rows_tsv(&ot, &with(ours)), written)?;
    write_text(dir.join("trace-rho-ours.tsv"), &vestigium::rho_tsv(&ot, &with(ours)), written)?;
    for (r, t) in refs.iter().zip(&rts) {
        write_text(dir.join(format!("trace-{}.tsv", r.name)), &vestigium::rows_tsv(t, &with(r)), written)?;
        write_text(dir.join(format!("trace-rho-{}.tsv", r.name)), &vestigium::rho_tsv(t, &with(r)), written)?;
    }
    let rr: Vec<&vestigium::Trace> = rts.iter().collect();
    let cs = vestigium::compare(&ot, &rr);
    let mut head = about.clone();
    head.push(format!("ours: {}: {}", ours.label, ours.about));
    write_text(dir.join("trace-mean.tsv"), &vestigium::mean_tsv(&cs, &head), written)?;
    write_text(dir.join("trace-miss.tsv"), &vestigium::miss_tsv(&cs, &head), written)?;
    let mut page = vestigium::page(&cs, &ours.label, refs.len(), &head);
    let dense = write_dense(ours, &ot, refs, &rts, ask, &head, dir, written)?;
    page.push_str(&dense.page);
    write_text(dir.join("trace.txt"), &page, written)?;
    let mut notes = Vec::new();
    if let Some((mode, path)) = &ask.rust {
        let mut lines = vec![format!("generated by: {} --emit-rust FILE", ask.command)];
        lines.extend(ask.refs.iter().cloned());
        lines.extend(refs.iter().zip(&rts).map(|(r, t)| vestigium::anchors_line(&r.label, t)));
        lines.extend(dense.lines.iter().cloned());
        let block = vestigium::scriptura::block(&ask.which, &lines, &dense.table)?;
        let existing = std::fs::read_to_string(path).ok();
        let text = vestigium::scriptura::file(TRUNK_DATA, &vestigium::RULES, &ask.which, &block, existing.as_deref());
        match mode {
            RustMode::Emit => {
                write_text(path.clone(), &text, written)?;
                notes.push(format!("emit-rust: the {} block written", ask.which));
            }
            RustMode::Check => {
                let Some(e) = existing else { return Err(format!("--check-rust: {} cannot be read", path.display())) };
                if let Some((i, a, b)) = vestigium::scriptura::first_difference(&e, &text) {
                    return Err(format!("--check-rust: {} differs from a fresh trace at line {i}:\n  file:  {a}\n  trace: {b}", path.display()));
                }
                notes.push(format!("check-rust: {} is what a fresh trace writes", path.display()));
            }
        }
    }
    let ref_labels: Vec<String> = refs.iter().map(|r| r.label.clone()).collect();
    let mut members: Vec<vestigium::Member> = cs.iter().map(|c| c.station.member).collect();
    members.dedup();
    for m in members {
        write_sheet(dir, &format!("trace-{}.png", m.name()), &vestigium::sheet(m, &cs, &ot, &rr, &ours.label, &ref_labels), written)?;
    }
    notes.insert(0, format!("trace: {}", page.lines().next().unwrap_or_default()));
    Ok(notes)
}

/// Each row's spans of `x` (metres) that are the body ([`body_spans`]).
type Spans = Vec<Vec<[f64; 2]>>;

/// The spans of `x` (metres) that are the body at each of the turning map's rows: the cut's run
/// that holds the midline (the trunk, the neck and head), or with none the run nearest the midline
/// on each side (the legs), as the board's sections tell them ([`sectio::Level`]). What lies
/// outside them is an arm or a hand held away from the body; an arm that touches the trunk or a
/// hand that touches a thigh is in the same run, and counted as the body's.
fn body_spans(fig: &Figure, stature: f64, span: sectio::Span, l: f64) -> Spans {
    (0..flexus::rows_of(span, l))
        .map(|j| {
            let lv = sectio::level(fig, (span.from + (j as f64 + 0.5) * l * 0.5) * stature);
            [lv.trunk, lv.leg_r, lv.leg_l].into_iter().flatten().map(|r| [r.x0, r.x1]).collect()
        })
        .collect()
}

fn parse_f64(v: Option<String>, name: &str, lo: f64, hi: f64) -> Result<Option<f64>, String> {
    match v {
        None => Ok(None),
        Some(s) => match s.parse::<f64>() {
            Ok(x) if x.is_finite() && (lo..=hi).contains(&x) => Ok(Some(x)),
            _ => Err(format!("{name} takes a number from {lo} to {hi}, not {s:?}")),
        },
    }
}

/// The most meshes `--mesh` may name.
const MAX_MESH_NAMES: usize = 16;

/// The most references one call may name (each its own colour on the envelope).
const MAX_REFS: usize = delineatio::MAX_REFS;

/// A file stem fit for a file's name: letters, figures, `-` and `_`, others as `_`.
fn file_name_of(path: &Path) -> String {
    let stem = path.file_stem().map_or_else(|| "reference".to_owned(), |s| s.to_string_lossy().into_owned());
    stem.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect()
}

/// How the tables and the envelope are measured.
#[derive(Clone, Debug, PartialEq)]
struct How {
    /// Front-to-back positions in the envelope from the ankles' vertical, as before, and not
    /// from each figure's own axis.
    from_ankles: bool,
    /// The heights cut, fractions of stature (`--from`, `--to`): the whole figure unless told.
    span: sectio::Span,
    /// The envelope summary's tolerances (`--within`, `--within-shape`).
    within: involucrum::Within,
    /// The turning map, when asked for (`--turning`).
    turning: Option<Turning>,
    /// The face's profile board, when asked for (`--profile`), and the heights it reads: the head
    /// (0.84 to 1 of stature) unless `--from`/`--to` are given.
    profile: Option<sectio::Span>,
    /// The trace, when asked for (`--trace`).
    trace: Option<TraceAsk>,
}

/// What the trace's files say of the call: the command, and each reference by its file name only
/// (never a folder: the tables may be committed), with its credit where given.
#[derive(Clone, Debug, PartialEq)]
struct TraceAsk {
    command: String,
    refs: Vec<String>,
    /// `--ours`'s word (`male`, `female`), and each reference's file name.
    which: String,
    files: Vec<String>,
    /// `--emit-rust FILE` or `--check-rust FILE`.
    rust: Option<(RustMode, PathBuf)>,
}

/// What `--emit-rust` and `--check-rust` do with the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RustMode {
    /// Write the sex's block (the other sex's kept as the file has it).
    Emit,
    /// Make the file again from this run and refuse any difference.
    Check,
}

/// What the trunk's data file holds, in words.
const TRUNK_DATA: vestigium::scriptura::Kind = vestigium::scriptura::Kind { what: "the trunk" };

/// The longest path `--emit-rust` and `--check-rust` take.
const MAX_RUST_PATH: usize = 400;

/// The longest `--credit`.
const MAX_CREDIT: usize = 300;

/// Names a reference may not have with `--trace`: its files would be another file of the trace.
fn trace_name_taken(name: &str) -> bool {
    matches!(name, "ours" | "mean" | "miss" | "table") || name.starts_with("rho-") || name.starts_with("mapped-")
}

impl Default for How {
    fn default() -> How {
        How { from_ankles: false, span: sectio::Span::WHOLE, within: involucrum::Within::DEFAULT, turning: None, profile: None, trace: None }
    }
}

/// How the turning map is measured (`--turn-scale`, `--turn-within`, `--slack-h`, `--slack-u`).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Turning {
    /// `L`, fraction of stature; `None`: the text's default for the range.
    scale: Option<f64>,
    within: f64,
    slack: flexus::Slack,
    /// The arms and hands taken in with the body (`--turn-arms`); unless told, they are left out
    /// and measured apart.
    arms: bool,
}

impl Turning {
    /// Degrees past the references (or, with none, degrees) that count, unless told: the lead's
    /// ruling 3 of 2026-12-17 (the text's first was 8, which missed the long band round the head).
    const WITHIN: f64 = 3.0;
    const WITHIN_MAX: f64 = 90.0;
    #[cfg(test)]
    const DEFAULT: Turning = Turning { scale: None, within: Turning::WITHIN, slack: flexus::Slack::DEFAULT, arms: false };
}

/// The greatest `--within`: a tenth of stature (17.5 cm on a 1.75 m man), far past any form's
/// difference the envelope is read for.
const WITHIN_MAX: f64 = 0.1;

struct Request {
    ours: Option<Ours>,
    refs: Vec<PathBuf>,
    mesh: Vec<String>,
    up: Option<Axis>,
    turn: Option<i32>,
    accept_lean: bool,
    how: How,
    out: PathBuf,
    /// MakeHuman reference bodies made from sliders (`--ref-mh`, `--sliders`), after the GLBs.
    mh: Option<fictum::Ask>,
    /// `--tapes`: MakeHuman's twenty tapes on each of them.
    tapes: bool,
    /// `--fit-survey`: a MakeHuman body fitted to the survey's means (nothing else is asked).
    fit: Option<adaequatio::Ask>,
}

fn parse(mut args: cli::Args) -> Result<Request, String> {
    let fit = adaequatio::parse(&mut args)?;
    let mh = fictum::parse(&mut args, MAX_REFS, fit.is_some())?;
    let tapes = args.flag("--tapes");
    if tapes && mh.is_none() {
        return Err("--tapes reads MakeHuman's tapes on a body made from sliders: give --ref-mh FOLDER --sliders ...".to_owned());
    }
    let mh_names: Vec<String> = mh.iter().flat_map(|a| a.bodies.iter().map(|(n, _)| n.clone())).collect();
    let which = args.value("--ours")?;
    let pct = parse_f64(args.value("--pct")?, "--pct", 1.0, 99.0)?;
    let build = parse_f64(args.value("--build")?, "--build", -3.0, 3.0)?;
    let subdiv_given = args.has("--subdiv");
    let subdiv = args.number("--subdiv", 1)?;
    if subdiv > 2 {
        return Err(format!("--subdiv takes 0, 1 or 2, not {subdiv}"));
    }
    let refs: Vec<PathBuf> = args.values("--ref")?.into_iter().map(PathBuf::from).collect();
    // Every reference: the GLBs, then the bodies made from sliders.
    let n_refs = refs.len() + mh_names.len();
    if n_refs > MAX_REFS {
        return Err(format!("--ref and --sliders are given {n_refs} times; at most {MAX_REFS}"));
    }
    for (i, p) in refs.iter().enumerate() {
        if refs[..i].iter().any(|q| file_name_of(q) == file_name_of(p)) || mh_names.contains(&file_name_of(p)) {
            return Err(format!("two references are named {:?}: each needs a name of its own", file_name_of(p)));
        }
    }
    let mesh = args.list("--mesh")?;
    if mesh.len() > MAX_MESH_NAMES {
        return Err(format!("--mesh names {} meshes; at most {MAX_MESH_NAMES}", mesh.len()));
    }
    let up = match args.value("--up")? {
        None => None,
        Some(s) => Some(Axis::parse(&s).ok_or_else(|| format!("--up takes +x, -x, +y, -y, +z or -z, not {s:?}"))?),
    };
    let turn = match args.value("--turn")? {
        None => None,
        Some(s) => match s.as_str() {
            "0" => Some(0),
            "90" => Some(1),
            "180" => Some(2),
            "270" => Some(3),
            _ => return Err(format!("--turn takes 0, 90, 180 or 270, not {s:?}")),
        },
    };
    let accept_lean = args.flag("--accept-lean");
    let from_ankles = args.flag("--from-ankles");
    let from = parse_f64(args.value("--from")?, "--from", 0.0, 1.0)?;
    let to = parse_f64(args.value("--to")?, "--to", 0.0, 1.0)?;
    let span = sectio::Span { from: from.unwrap_or(0.0), to: to.unwrap_or(1.0) };
    // To a rounding: 0.21 - 0.2 is a hundredth less a few units of the last place.
    if span.to - span.from < sectio::Span::LEAST - involucrum::ROUNDING {
        return Err(format!(
            "--from {} --to {}: the range must run upward by at least {} of stature (an empty or reversed range has no levels to cut)",
            span.from,
            span.to,
            sectio::Span::LEAST
        ));
    }
    let within_given = parse_f64(args.value("--within")?, "--within", 0.0, WITHIN_MAX)?;
    let shape_given = parse_f64(args.value("--within-shape")?, "--within-shape", 0.0, 1.0)?;
    let within = involucrum::Within {
        stature: within_given.unwrap_or(involucrum::Within::DEFAULT.stature),
        shape: shape_given.unwrap_or(involucrum::Within::DEFAULT.shape),
    };
    let turning_on = args.flag("--turning");
    let turn_scale = parse_f64(args.value("--turn-scale")?, "--turn-scale", flexus::SCALE_MIN, flexus::SCALE_MAX)?;
    let turn_within = parse_f64(args.value("--turn-within")?, "--turn-within", 0.0, Turning::WITHIN_MAX)?;
    let slack_h = parse_f64(args.value("--slack-h")?, "--slack-h", flexus::Slack::H_MIN, flexus::Slack::H_MAX)?;
    let slack_u = parse_f64(args.value("--slack-u")?, "--slack-u", flexus::Slack::U_MIN, flexus::Slack::U_MAX)?;
    let turn_arms = args.flag("--turn-arms");
    if !turning_on && (turn_scale.is_some() || turn_within.is_some() || slack_h.is_some() || slack_u.is_some() || turn_arms) {
        return Err("--turn-scale, --turn-within, --slack-h, --slack-u and --turn-arms are for the turning map: give --turning".to_owned());
    }
    let turning = turning_on.then(|| Turning {
        scale: turn_scale,
        within: turn_within.unwrap_or(Turning::WITHIN),
        slack: flexus::Slack { h: slack_h.unwrap_or(flexus::Slack::DEFAULT.h), u: slack_u.unwrap_or(flexus::Slack::DEFAULT.u) },
        arms: turn_arms,
    });
    let head = sectio::Span { from: profilum::HEAD_FROM, to: 1.0 };
    let profile = args.flag("--profile").then_some(if from.is_some() || to.is_some() { span } else { head });
    let trace_on = args.flag("--trace");
    let credits = args.values("--credit")?;
    let emit_rust = args.value("--emit-rust")?;
    let check_rust = args.value("--check-rust")?;
    let out = args.value("--out")?.map(PathBuf::from).ok_or("--out DIR is needed")?;
    args.done()?;
    if let Some(f) = fit {
        let alone = which.is_none()
            && pct.is_none()
            && build.is_none()
            && refs.is_empty()
            && mesh.is_empty()
            && up.is_none()
            && turn.is_none()
            && !accept_lean
            && mh_names.is_empty()
            && !tapes
            && !trace_on
            && credits.is_empty()
            && emit_rust.is_none()
            && check_rust.is_none()
            && turning.is_none()
            && profile.is_none()
            && from.is_none()
            && to.is_none()
            && within_given.is_none()
            && shape_given.is_none()
            && !subdiv_given;
        if mh.is_none() || !alone {
            return Err("--fit-survey takes --ref-mh FOLDER and --out DIR (and --fit-run), and nothing of the board's: no --ours, --ref, --sliders, --tapes, --trace, --emit-rust, --check-rust, --turning, --profile, --from, --to, --within, --within-shape or --subdiv".to_owned());
        }
        let how = How::default();
        return Ok(Request { ours: None, refs, mesh, up, turn, accept_lean, how, out, mh, tapes, fit: Some(f) });
    }
    if !trace_on && !credits.is_empty() {
        return Err("--credit is for the trace: give --trace".to_owned());
    }
    if !trace_on && (emit_rust.is_some() || check_rust.is_some()) {
        return Err("--emit-rust and --check-rust are for the trace: give --trace".to_owned());
    }
    let rust = match (emit_rust, check_rust) {
        (Some(_), Some(_)) => return Err("give --emit-rust or --check-rust, not both".to_owned()),
        (Some(p), None) => Some((RustMode::Emit, p)),
        (None, Some(p)) => Some((RustMode::Check, p)),
        (None, None) => None,
    };
    if let Some((_, p)) = &rust {
        if p.is_empty() || p.chars().count() > MAX_RUST_PATH {
            return Err(format!("--emit-rust and --check-rust take a path of 1 to {MAX_RUST_PATH} characters"));
        }
        if !matches!(which.as_deref(), Some("male" | "female")) {
            return Err("--emit-rust and --check-rust write a sex's block: give --ours male or --ours female".to_owned());
        }
        if credits.len() != n_refs {
            return Err("--emit-rust and --check-rust write each reference's credit: give one --credit a reference".to_owned());
        }
    }
    let rust = rust.map(|(m, p)| (m, PathBuf::from(p)));
    if trace_on && (which.is_none() || n_refs == 0) {
        return Err("--trace reads our body against references: give --ours and at least one --ref".to_owned());
    }
    if credits.len() > n_refs {
        return Err(format!("--credit is given {} times for {n_refs} references: one a reference at most, in their order", credits.len()));
    }
    if let Some(c) = credits.iter().find(|c| c.chars().count() > MAX_CREDIT || c.contains(['\n', '\r'])) {
        return Err(format!("--credit takes one line of at most {MAX_CREDIT} characters, not {} characters", c.chars().count()));
    }
    if trace_on {
        if let Some(n) = refs.iter().map(|p| file_name_of(p)).chain(mh_names.iter().cloned()).find(|n| trace_name_taken(n)) {
            return Err(format!("with --trace a reference may not be named {n:?} (its tables would be another file of the trace): rename it"));
        }
    }
    let trace = trace_on.then(|| {
        let file = |p: &PathBuf| p.file_name().map_or_else(|| "reference".to_owned(), |s| s.to_string_lossy().into_owned());
        let mut cmd = vec!["tabula form-board --trace".to_owned()];
        if let Some(w) = &which {
            cmd.push(format!("--ours {w}"));
        }
        if let Some(p) = pct {
            cmd.push(format!("--pct {p}"));
        }
        if let Some(b) = build {
            cmd.push(format!("--build {b}"));
        }
        cmd.push(format!("--subdiv {subdiv}"));
        cmd.extend(refs.iter().map(|p| format!("--ref {}", file(p))));
        if !mesh.is_empty() {
            cmd.push(format!("--mesh {}", mesh.join(",")));
        }
        if up.is_some() || turn.is_some() || accept_lean {
            cmd.push("(with --up, --turn or --accept-lean as given)".to_owned());
        }
        if let Some(a) = &mh {
            cmd.push(a.command());
        }
        cmd.push("--out DIR".to_owned());
        TraceAsk {
            which: which.clone().unwrap_or_default(),
            files: refs.iter().map(file).collect(),
            rust: rust.clone(),
            command: cmd.join(" "),
            refs: refs
                .iter()
                .map(file)
                .chain(mh_names.iter().cloned())
                .enumerate()
                .map(|(i, n)| format!("reference {}: {n}; {}", i + 1, credits.get(i).map_or_else(|| "credit: not given (--credit)".to_owned(), |c| format!("credit: {c}"))))
                .collect(),
        }
    });
    let how = How { from_ankles, span, within, turning, profile, trace };
    if which.is_none() && n_refs == 0 {
        return Err("give --ours, --ref or both".to_owned());
    }
    if refs.is_empty() && (!mesh.is_empty() || up.is_some() || turn.is_some() || accept_lean) {
        return Err("--mesh, --up, --turn and --accept-lean are for --ref".to_owned());
    }
    if which.is_none() && (pct.is_some() || build.is_some()) {
        return Err("--pct and --build are for --ours".to_owned());
    }
    if which.is_none() && n_refs > 1 && how.turning.is_none() && how.profile.is_none() && !tapes {
        return Err("several --ref are an envelope round our body: give --ours too (or --turning or --profile, to read the first reference against the others)".to_owned());
    }
    if how.from_ankles && (which.is_none() || n_refs == 0) {
        return Err("--from-ankles is for the envelope: give --ours and --ref".to_owned());
    }
    if (within_given.is_some() || shape_given.is_some()) && (which.is_none() || n_refs == 0) {
        return Err("--within and --within-shape are for the envelope: give --ours and --ref".to_owned());
    }
    Ok(Request { ours: which.map(|which| Ours { which, pct, build, subdiv: subdiv as u32 }), refs, mesh, up, turn, accept_lean, how, out, mh, tapes, fit: None })
}

fn model_of_ours(o: &Ours) -> Result<Model, String> {
    let (fig, about, joints) = build_ours(o)?;
    let brought = bring(fig, None, None, false)?;
    let clay = pictura::clay(&brought.fig);
    // build_ours has refused any other word.
    let sex = Some(if o.which == "male" { Sex::Male } else { Sex::Female });
    Ok(Model { label: format!("ours {}", o.which), about, brought, clay, meshes: Vec::new(), joints: Some(joints), sex, name: format!("ours-{}", o.which) })
}

fn model_of_ref(path: &Path, mesh: &[String], up: Option<Axis>, turn: Option<i32>, accept_lean: bool) -> Result<Model, String> {
    let glb = lectio::open(path)?;
    let meshes: Vec<String> = glb.instances.iter().enumerate().map(|(i, m)| m.line(i)).collect();
    let picks = glb.pick(mesh)?;
    let (fig, mut notes) = glb.figure(&picks)?;
    notes.extend(glb.notes.iter().take(8).cloned());
    let brought = bring(fig, up, turn, accept_lean)?;
    let clay = pictura::clay(&brought.fig);
    let name = path.file_stem().map_or_else(|| "reference".to_owned(), |s| s.to_string_lossy().into_owned());
    let picked: Vec<String> = picks.iter().map(|&i| format!("#{i} {:?}", glb.instances[i].mesh_name)).collect();
    let mut about = format!("reference {name}, mesh {} ({} triangles, as stored)", picked.join(" + "), brought.fig.tris.len());
    if !notes.is_empty() {
        about.push_str(&format!("; {}", notes.join("; ")));
    }
    Ok(Model { label: format!("ref {name}"), about, brought, clay, meshes, joints: None, sex: None, name: file_name_of(path) })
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
            println!("form-board: {e}");
            1
        }
    }
}

fn run(req: &Request) -> Result<(), String> {
    std::fs::create_dir_all(&req.out).map_err(|e| format!("{}: {e}", req.out.display()))?;
    if let (Some(f), Some(mh)) = (&req.fit, &req.mh) {
        return adaequatio::run(f, &mh.dir, &req.out);
    }
    let ours = req.ours.as_ref().map(model_of_ours).transpose()?;
    let refs = req
        .refs
        .iter()
        .map(|p| model_of_ref(p, &req.mesh, req.up, req.turn, req.accept_lean).map_err(|e| format!("{}: {e}", p.display())))
        .collect::<Result<Vec<Model>, String>>()?;
    let (refs, mh_written) = fictum::run(req, ours.as_ref(), refs)?;
    if refs.is_empty() && ours.is_none() {
        // --tapes alone on several bodies: no board is asked for.
        for p in &mh_written {
            println!("wrote {}", p.display());
        }
        return Ok(());
    }
    let (index, mut written) = write_all(ours.as_ref(), &refs, &req.how, &req.out)?;
    written.extend(mh_written);
    print!("{index}");
    for p in &written {
        println!("wrote {}", p.display());
    }
    Ok(())
}

/// Everything a call writes for these models into `out`: the sheets, the tables, the envelope
/// and INDEX.txt. Returns the index's text and the files written.
fn write_all(ours: Option<&Model>, refs: &[Model], how: &How, out: &Path) -> Result<(String, Vec<PathBuf>), String> {
    let mut written = Vec::new();
    // The figure the turning map measures, and what it is read against.
    let (mut notes, measured, against) = match (ours, refs) {
        (Some(o), []) => (one(o, how, out, &mut written)?, o, refs),
        (Some(o), rs) => {
            let mut notes = board(o, rs, how, out, &mut written)?;
            notes.extend(write_envelope(o, rs, how, out, &mut written)?);
            (notes, o, rs)
        }
        (None, [r]) => (one(r, how, out, &mut written)?, r, &refs[1..]),
        (None, [r, rest @ ..]) if how.turning.is_some() || how.profile.is_some() => (one(r, how, out, &mut written)?, r, rest),
        (None, _) => return Err("give --ours with several references, and one of the two".to_owned()),
    };
    if let Some(t) = how.turning {
        notes.extend(write_turning(measured, against, how, t, out, &mut written)?);
    }
    if let Some(span) = how.profile {
        notes.extend(write_profile(measured, against, span, out, &mut written)?);
    }
    if let Some(ask) = &how.trace {
        let o = ours.ok_or("the trace reads our body against references: give --ours")?;
        notes.extend(write_trace(o, refs, ask, out, &mut written)?);
    }
    let mut index = String::from("tabula form-board (FORM_MEND 1): clay, orthographic; key light from the upper left front, a weak fill from the right; smooth normals.\nFigure pictures: stature 700 px for every model, the floor line at the feet. Close views: a fixed fraction of stature across.\nCuts: exact, from the triangles, at the middle of each hundredth of stature.\nA run of a cut is a span of x, not a loop: an arm or an object that overlaps the trunk or a leg in x is counted into that run (its width and its depth); arms are left out only where held apart.\n\n");
    if !how.span.is_whole() {
        index.push_str(&format!("{}; the figure pictures show that range, 700 px tall.\n\n", range_said(how.span)));
    }
    for m in ours.into_iter().chain(refs.iter()) {
        index.push_str(&format!("{}\n  {}\n", m.label, m.about));
        for n in &m.brought.notes {
            index.push_str(&format!("  convention: {n}\n"));
        }
        for line in &m.meshes {
            index.push_str(&format!("  file has {line}\n"));
        }
    }
    for n in &notes {
        index.push_str(&format!("{n}\n"));
    }
    write_text(out.join("INDEX.txt"), &index, &mut written)?;
    Ok((index, written))
}

#[cfg(test)]
mod tests {
    use super::sectio::tests::boxed;
    use super::*;

    /// A plain standing figure: two feet with toes ahead (+Z), two legs, a trunk, a head.
    fn standing() -> Figure {
        let mut f = Figure::default();
        boxed(&mut f, [-0.16, 0.0, -0.05], [-0.06, 0.05, 0.20]); // right foot, toes ahead
        boxed(&mut f, [0.06, 0.0, -0.05], [0.16, 0.05, 0.20]); // left foot
        boxed(&mut f, [-0.15, 0.05, -0.04], [-0.07, 0.85, 0.04]); // right leg
        boxed(&mut f, [0.07, 0.05, -0.04], [0.15, 0.85, 0.04]); // left leg
        boxed(&mut f, [-0.18, 0.85, -0.10], [0.18, 1.50, 0.10]); // trunk
        boxed(&mut f, [-0.08, 1.50, -0.09], [0.08, 1.75, 0.09]); // head
        f
    }

    fn moved(f: &Figure, m: impl Fn([f64; 3]) -> [f64; 3]) -> Figure {
        Figure { positions: f.positions.iter().map(|&p| m(p)).collect(), tris: f.tris.clone() }
    }

    #[test]
    fn a_figure_in_our_convention_is_left_as_it_is() {
        let b = bring(standing(), None, None, false).unwrap();
        assert!((b.stature - 1.75).abs() < 1e-12);
        assert_eq!(b.notes[0], "up +Y as stored");
        assert!(b.notes[1].starts_with("facing +Z as stored"), "{:?}", b.notes);
        let (lo, hi) = b.fig.bounds().unwrap();
        assert_eq!(lo[1], 0.0);
        assert!((lo[0] + 0.18).abs() < 1e-12 && (hi[0] - 0.18).abs() < 1e-12);
        // The legs are slimmest above the feet, centred on z 0.
        assert!(lo[2] + 0.10 < 1e-12 && (hi[2] - 0.20).abs() < 1e-12);
    }

    #[test]
    fn a_figure_lying_turned_and_in_centimetres_is_brought_to_the_convention() {
        let want = bring(standing(), None, None, false).unwrap();
        // Up along +Z, toes toward +X (a proper turn), in centimetres, and moved away.
        let lying = moved(&standing(), |[x, y, z]| [z * 100.0 + 3.0, x * 100.0 - 7.0, y * 100.0 + 11.0]);
        let b = bring(lying, None, None, false).unwrap();
        assert!(b.notes.iter().any(|n| n.contains("centimetres")), "{:?}", b.notes);
        assert!(b.notes[0].starts_with("up was +Z"), "{:?}", b.notes);
        assert!((b.stature - 1.75).abs() < 1e-9);
        for (p, q) in b.fig.positions.iter().zip(&want.fig.positions) {
            for k in 0..3 {
                assert!((p[k] - q[k]).abs() < 1e-9, "{p:?} vs {q:?}\n{:?}", b.notes);
            }
        }
        // Upside down is found from the feet.
        let headstand = moved(&standing(), |[x, y, z]| [x, -y, -z]);
        let b = bring(headstand, None, None, false).unwrap();
        assert!(b.notes[0].starts_with("up was -Y"), "{:?}", b.notes);
        assert!((b.fig.bounds().unwrap().1[1] - 1.75).abs() < 1e-12);
        // What is told is done, and said.
        let told = bring(moved(&standing(), |[x, y, z]| [-x, y, -z]), Some(Axis { index: 1, negative: false }), Some(2), false).unwrap();
        assert!(told.notes[0].contains("as told") && told.notes[1].contains("180"), "{:?}", told.notes);
        for (p, q) in told.fig.positions.iter().zip(&want.fig.positions) {
            assert!((p[2] - q[2]).abs() < 1e-12);
        }
    }

    /// `f` turned by `deg` about the axis `k` (0 X, 1 Y, 2 Z), right-handed.
    fn turned(f: &Figure, k: usize, deg: f64) -> Figure {
        let (s, c) = deg.to_radians().sin_cos();
        moved(f, |[x, y, z]| match k {
            0 => [x, c * y - s * z, s * y + c * z],
            1 => [c * x + s * z, y, -s * x + c * z],
            _ => [c * x - s * y, s * x + c * y, z],
        })
    }

    #[test]
    fn a_figure_off_a_quarter_turn_is_refused_or_its_angle_said() {
        // 30 deg about up: turns are whole quarter turns, so the cut would be slanted.
        let r = bring(turned(&standing(), 1, 30.0), None, None, false).err().expect("refused");
        assert_eq!(r.code, "off_quarter_turn", "{r}");
        let a = r.number("toe_angle_deg").unwrap();
        assert!((20.0..40.0).contains(&a.abs()), "{r}");
        assert!(r.to_string().starts_with("{\"code\":\"off_quarter_turn\""), "{r}");
        // `--accept-lean` waives the lean only, never the facing: still refused.
        let lean_only = bring(turned(&standing(), 1, 30.0), None, None, true).err().expect("refused");
        assert_eq!(lean_only.code, "off_quarter_turn", "{lean_only}");
        // A told turn is taken as the person's word: cut as it stands, and the angle is said
        // (caption, INDEX and table header all carry the notes).
        let t = bring(turned(&standing(), 1, 30.0), None, Some(0), false).unwrap();
        assert!(t.notes.iter().any(|n| n.starts_with("toes ") && n.contains("LEFT IN") && n.contains("--turn told")), "{:?}", t.notes);
        let about = sectio::tsv(&[], &t.notes, sectio::Span::WHOLE);
        assert!(about.contains(&format!("toes {a:+.1} deg from +Z")), "{about}");
        // Within the limit it is said, not refused.
        let small = bring(turned(&standing(), 1, 1.0), None, None, false).unwrap();
        assert!(small.notes.iter().any(|n| n.starts_with("toes ") && !n.contains("LEFT IN")), "{:?}", small.notes);
        // The figure as it is: no angle at all.
        let plain = bring(standing(), None, None, false).unwrap();
        assert!(plain.notes.iter().any(|n| n == "toes +0.0 deg from +Z (toward +x) after the quarter turn"), "{:?}", plain.notes);
        assert!(plain.notes.iter().any(|n| n.starts_with("axis ankles to head 0.0 deg")), "{:?}", plain.notes);
    }

    #[test]
    fn a_figure_off_the_vertical_is_refused_or_its_angle_said() {
        // 8 deg about Z: leaning sideways.
        let r = bring(turned(&standing(), 2, 8.0), None, None, false).err().expect("refused");
        assert_eq!(r.code, "off_vertical", "{r}");
        let a = r.number("lean_deg").unwrap();
        assert!((6.0..10.0).contains(&a), "{r}");
        // Accepted, a sideways lean this far also misreads the toes (one sole alone reaches the
        // lowest cut), and `--accept-lean` does not waive the facing: refused for that.
        let b = bring(turned(&standing(), 2, 8.0), None, None, true).err().expect("refused");
        assert_eq!(b.code, "off_quarter_turn", "{b}");
        // With both waived, the lean puts both of this figure's legs on one side of the head's
        // midline: no two legs are found and it is refused for that instead.
        let b = bring(turned(&standing(), 2, 8.0), None, Some(0), true).err().expect("refused");
        assert_eq!(b.code, "no_feet", "{b}");
        // 8 deg about X: leaning forward.
        let f = bring(turned(&standing(), 0, 8.0), None, None, false).err().expect("refused");
        assert_eq!(f.code, "off_vertical", "{f}");
        assert!(f.number("toward_z_deg").unwrap().abs() > 6.0, "{f}");
        // Accepted, it is cut as it stands and the angle said.
        let b = bring(turned(&standing(), 0, 8.0), None, None, true).unwrap();
        assert!(b.notes.iter().any(|n| n.starts_with("axis ankles to head") && n.contains("LEFT IN")), "{:?}", b.notes);
        // A told turn waives the facing only, never the lean: still refused.
        let turn_only = bring(turned(&standing(), 0, 8.0), None, Some(0), false).err().expect("refused");
        assert_eq!(turn_only.code, "off_vertical", "{turn_only}");
        // The limit is 4 deg (a real upright body measures 2.0 by this axis): 3 deg forward is
        // said, not refused; 5 deg is refused.
        let three = bring(turned(&standing(), 0, 3.0), None, None, false).unwrap();
        assert!(three.notes.iter().any(|n| n.starts_with("axis ankles to head 3.0 deg") && !n.contains("LEFT IN")), "{:?}", three.notes);
        let five = bring(turned(&standing(), 0, 5.0), None, None, false).err().expect("refused");
        assert_eq!((five.code, five.number("limit_deg")), ("off_vertical", Some(4.0)), "{five}");
    }

    #[test]
    fn the_ankles_vertical_is_where_the_legs_are_slimmest() {
        // Legs that narrow at the ankle (centred on z 0) over calves that are deeper and lie
        // further back (centred on z -0.01): z 0 is the ankles', not the calves'.
        let mut f = Figure::default();
        boxed(&mut f, [-0.16, 0.0, -0.05], [-0.06, 0.05, 0.20]); // right foot
        boxed(&mut f, [0.06, 0.0, -0.05], [0.16, 0.05, 0.20]); // left foot
        boxed(&mut f, [-0.13, 0.05, -0.03], [-0.09, 0.13, 0.03]); // right ankle
        boxed(&mut f, [0.09, 0.05, -0.03], [0.13, 0.13, 0.03]); // left ankle
        boxed(&mut f, [-0.15, 0.13, -0.07], [-0.07, 0.85, 0.05]); // right calf and thigh
        boxed(&mut f, [0.07, 0.13, -0.07], [0.15, 0.85, 0.05]); // left
        boxed(&mut f, [-0.18, 0.85, -0.10], [0.18, 1.50, 0.10]); // trunk
        boxed(&mut f, [-0.08, 1.50, -0.09], [0.08, 1.75, 0.09]); // head
        let b = bring(f, None, None, false).unwrap();
        let ankle = sectio::level(&b.fig, 0.10);
        let (r, l) = (ankle.leg_r.unwrap(), ankle.leg_l.unwrap());
        assert!(r.mid()[1].abs() < 1e-12 && l.mid()[1].abs() < 1e-12, "{ankle:?}\n{:?}", b.notes);
        let calf = sectio::level(&b.fig, 0.5).leg_r.unwrap();
        assert!((calf.mid()[1] + 0.01).abs() < 1e-12, "{calf:?}");
    }

    #[test]
    fn the_midline_is_the_heads_on_a_figure_whose_head_is_not_over_its_trunk() {
        // The head 3 cm to the figure's left of the trunk's middle.
        let mut f = Figure::default();
        boxed(&mut f, [-0.16, 0.0, -0.05], [-0.06, 0.05, 0.20]);
        boxed(&mut f, [0.06, 0.0, -0.05], [0.16, 0.05, 0.20]);
        boxed(&mut f, [-0.15, 0.05, -0.04], [-0.07, 0.85, 0.04]);
        boxed(&mut f, [0.07, 0.05, -0.04], [0.15, 0.85, 0.04]);
        boxed(&mut f, [-0.18, 0.85, -0.10], [0.18, 1.50, 0.10]);
        boxed(&mut f, [-0.05, 1.50, -0.09], [0.11, 1.75, 0.09]);
        let b = bring(f, None, None, false).unwrap();
        let head = sectio::level(&b.fig, 0.93 * b.stature).whole.unwrap();
        assert!((head[0] + 0.08).abs() < 1e-12 && (head[1] - 0.08).abs() < 1e-12, "{head:?}");
        let trunk = sectio::level(&b.fig, 1.0).trunk.unwrap();
        assert!((trunk.x0 + 0.21).abs() < 1e-12 && (trunk.x1 - 0.15).abs() < 1e-12, "{trunk:?}");
    }

    #[test]
    fn a_triangle_of_no_area_is_left_out_and_the_midline_is_the_heads_run() {
        let plain = bring(standing(), None, None, false).unwrap();
        let want = sectio::table(&plain.fig, plain.stature, sectio::Span::WHOLE, None);
        // A sliver of no area 0.6 m to the side, from the floor to the crown.
        let mut f = standing();
        let b = f.positions.len() as u32;
        f.positions.extend([[0.6, 0.0, 0.0], [0.6, 1.75, 0.0], [0.6, 0.9, 0.0]]);
        f.tris.push([b, b + 1, b + 2]);
        let s = bring(f, None, None, false).unwrap();
        assert!(s.notes.iter().any(|n| n == "1 triangles of no area left out"), "{:?}", s.notes);
        assert_eq!(sectio::table(&s.fig, s.stature, sectio::Span::WHOLE, None), want);
        // A box apart from the head at its height (a raised hand): the head's run is still the
        // midline, and the distance from the bounds' middle is said.
        let mut f = standing();
        boxed(&mut f, [0.6, 1.55, -0.03], [0.7, 1.70, 0.03]);
        let r = bring(f, None, None, false).unwrap();
        let head = sectio::level(&r.fig, 0.93 * r.stature);
        assert_eq!(head.runs, 2);
        let t = head.trunk.unwrap();
        assert!((t.x0 + 0.08).abs() < 1e-12 && (t.x1 - 0.08).abs() < 1e-12, "{head:?}");
        assert!(r.notes.iter().any(|n| n.contains("from the middle of the figure's bounds")), "{:?}", r.notes);
        assert!(!plain.notes.iter().any(|n| n.contains("bounds")), "{:?}", plain.notes);
    }

    #[test]
    fn what_is_not_a_standing_person_is_refused() {
        let code = |f: Figure| bring(f, None, None, false).err().map(|r| r.code);
        // Too small, too large, and of no size at all, after the unit's guess.
        assert_eq!(code(moved(&standing(), |p| p.map(|v| v * 0.1))), Some("not_a_person_size"));
        assert_eq!(code(moved(&standing(), |p| p.map(|v| v * 2.0))), Some("not_a_person_size"));
        assert_eq!(code(moved(&standing(), |p| p.map(|v| v * 0.0))), Some("not_a_person_size"));
        let r = bring(moved(&standing(), |p| p.map(|v| v * 0.1)), None, None, false).err().unwrap();
        assert!((r.number("stature_m").unwrap() - 0.175).abs() < 1e-12, "{r}");
        // A pillar: no two legs.
        let mut pillar = Figure::default();
        boxed(&mut pillar, [-0.15, 0.0, -0.1], [0.15, 1.7, 0.1]);
        assert_eq!(code(pillar), Some("no_feet"));
        // A lone triangle.
        let tri = Figure { positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]], tris: vec![[0, 1, 2]] };
        assert!(code(tri).is_some());
        // Nothing at the head's height.
        let mut gap = Figure::default();
        boxed(&mut gap, [-0.15, 0.0, -0.1], [0.15, 0.8, 0.1]);
        boxed(&mut gap, [-0.1, 1.6, -0.1], [0.1, 1.7, 0.1]);
        assert_eq!(code(gap), Some("no_head"));
    }

    #[test]
    fn every_figure_is_drawn_700_pixels_tall() {
        let model = |f: Figure| {
            let brought = bring(f, None, None, false).unwrap();
            let clay = pictura::clay(&brought.fig);
            Model { label: "t".to_owned(), about: String::new(), brought, clay, meshes: Vec::new(), joints: None, sex: None, name: "t".to_owned() }
        };
        let back = [54u8, 58, 66];
        let floor = [96u8, 100, 110];
        let mut heights = Vec::new();
        for f in [standing(), moved(&standing(), |p| p.map(|v| v * 1.2))] {
            let m = model(f);
            let (figure, _, _, _) = views(&m, sectio::Span::WHOLE);
            let cam = &figure.cams[0].1;
            let img = pictura::render(&m.clay, cam);
            let rows = (0..cam.h)
                .filter(|&y| {
                    (0..cam.w).any(|x| {
                        let p = [img[(y * cam.w + x) * 4], img[(y * cam.w + x) * 4 + 1], img[(y * cam.w + x) * 4 + 2]];
                        p != back && p != floor
                    })
                })
                .count();
            heights.push((m.brought.stature, rows));
        }
        assert!((heights[0].0 - 1.75).abs() < 1e-9 && (heights[1].0 - 2.1).abs() < 1e-9, "{heights:?}");
        for (_, rows) in &heights {
            assert!((699..=702).contains(rows), "{heights:?}");
        }
    }

    /// A reference model is never in this repository: the test reads one only when
    /// `SPECULA_FORM_REF_GLB` names it, and says why it skips otherwise.
    #[test]
    fn a_reference_model_named_by_the_environment_is_brought_upright_and_cut() {
        let Some(path) = std::env::var_os("SPECULA_FORM_REF_GLB") else {
            println!("skipped: SPECULA_FORM_REF_GLB names no GLB (reference models are never in this repository)");
            return;
        };
        let m = model_of_ref(Path::new(&path), &[], None, None, false).unwrap();
        let s = m.brought.stature;
        assert!((1.3..2.2).contains(&s), "stature {s}: {:?}", m.brought.notes);
        // Two feet at the floor, one head at the crown, toes ahead of the ankles.
        let feet = sectio::level(&m.brought.fig, 0.01 * s);
        assert!(feet.leg_l.is_some() && feet.leg_r.is_some(), "{feet:?}");
        assert_eq!(sectio::level(&m.brought.fig, 0.97 * s).runs, 1);
        assert!(feet.leg_l.unwrap().mid()[1] > 0.0);
        assert_eq!(sectio::table(&m.brought.fig, s, sectio::Span::WHOLE, None).len(), sectio::LEVELS);
    }

    #[test]
    fn our_body_is_built_upright_facing_ahead_and_needs_no_turn() {
        let m = model_of_ours(&Ours { which: "male".to_owned(), pct: None, build: None, subdiv: 0 }).unwrap();
        assert_eq!(m.brought.notes[0], "up +Y as stored");
        assert!(m.brought.notes[1].starts_with("facing +Z as stored"), "{:?}", m.brought.notes);
        let s = m.brought.stature;
        assert!((1.6..1.9).contains(&s), "{s}");
        let feet = sectio::level(&m.brought.fig, 0.01 * s);
        assert!(feet.leg_l.is_some() && feet.leg_r.is_some(), "{feet:?}");
        // The arms hang apart from the trunk at the chest: the whole cut is wider than the trunk.
        // Its joints, as fractions of stature, cut the regions in order: each joint in the region
        // named for it.
        let j = m.joints.unwrap();
        let r = involucrum::regions(&j, sectio::Span::WHOLE);
        assert!(r.iter().all(|r| r.to > r.from), "{r:?}");
        for (h, name) in [(j.knee, "knee"), (j.crotch + 0.005, "pelvis"), (j.chest, "chest"), (j.head + 0.01, "head"), (0.1, "lower leg"), (0.4, "thigh")] {
            assert_eq!(involucrum::region_of(&r, h), name, "{h} in {r:?}");
        }
        assert!((0.25..0.32).contains(&j.knee) && (0.44..0.5).contains(&j.crotch) && (0.9..0.96).contains(&j.head), "{j:?}");
        let chest = sectio::level(&m.brought.fig, 0.72 * s);
        assert!(chest.runs >= 3, "{chest:?}");
        assert!(chest.whole.map(|w| w[1] - w[0]).unwrap() > chest.trunk.unwrap().width() * 1.2);
    }

    /// Joints for [`standing`], as fractions of its stature (made up, in order).
    #[test]
    fn the_trace_names_its_references_by_file_name_only_and_is_written() {
        let a = |v: &[&str]| parse(cli::Args::new(v.iter().map(|s| (*s).to_owned()).collect()));
        let r = a(&["--ours", "male", "--ref", "C:/private/folder/m01.glb", "--ref", "D:/other/f02.glb", "--trace", "--credit", "MakeHuman (CC0)", "--out", "x"]).unwrap();
        let ask = r.how.trace.clone().unwrap();
        assert!(ask.command.contains("--ref m01.glb --ref f02.glb") && ask.command.ends_with("--out DIR"), "{}", ask.command);
        assert!(!format!("{ask:?}").contains("private") && !format!("{ask:?}").contains("other"), "{ask:?}");
        assert_eq!(ask.refs, ["reference 1: m01.glb; credit: MakeHuman (CC0)", "reference 2: f02.glb; credit: not given (--credit)"]);
        assert_eq!(a(&["--ours", "male", "--ref", "a.glb", "--out", "x"]).unwrap().how.trace, None, "off unless asked");
        let long = "c".repeat(MAX_CREDIT + 1);
        for bad in [
            &["--ours", "male", "--ref", "a.glb", "--credit", "x", "--out", "x"][..],
            &["--ours", "male", "--trace", "--out", "x"],
            &["--ref", "a.glb", "--trace", "--out", "x"],
            &["--ours", "male", "--ref", "a.glb", "--trace", "--credit", "x", "--credit", "y", "--out", "x"],
            &["--ours", "male", "--ref", "a.glb", "--trace", "--credit", &long, "--out", "x"],
            &["--ours", "male", "--ref", "a.glb", "--trace", "--credit", "two\nlines", "--out", "x"],
            &["--ours", "male", "--ref", "d/mean.glb", "--trace", "--out", "x"],
            &["--ours", "male", "--ref", "d/rho-a.glb", "--trace", "--out", "x"],
        ] {
            assert!(a(bad).is_err(), "{bad:?}");
        }
        assert!(a(&["--ours", "male", "--ref", "a.glb", "--trace", "--credit", &"c".repeat(MAX_CREDIT), "--out", "x"]).is_ok());
        assert!(a(&["--ours", "male", "--ref", "d/mean.glb", "--out", "x"]).is_ok(), "the name is free without --trace");
        // Written: our boxier trunk against two elliptical ones (the trace's own test figures).
        use vestigium::tests::{body, breadth, seated_z, super_rho};
        let model = |fig: Figure, name: &str| {
            let axis = sectio::BodyAxis { ankles: [0.08, 0.0], head: [0.93, 0.0], lean_deg: 0.0 };
            let clay = pictura::clay(&fig);
            let brought = Brought { fig, stature: 1.0, notes: Vec::new(), axis };
            Model { label: name.to_owned(), about: format!("{name}, made in the test"), brought, clay, meshes: Vec::new(), joints: None, sex: None, name: name.to_owned() }
        };
        // Ours boxy and with no waist (narrowing all the way up): its waist is placed at the
        // references' share.
        let ours = model(body(&|y, t| { let r = super_rho(4.0, t); [(0.25 - 0.15 * y) * r * t.sin(), 0.10 * r * t.cos()] }), "ours male");
        let refs = [model(body(&|y, t| [breadth(y) * t.sin(), seated_z(y, t, 0.10)]), "m01"), model(body(&|y, t| [breadth(y) * t.sin(), seated_z(y, t, 0.11)]), "f02")];
        let dir = std::env::temp_dir().join(format!("tabula-trace-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut written = Vec::new();
        let lines = write_trace(&ours, &refs, &ask, &dir, &mut written).unwrap();
        let names: Vec<String> = written.iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
        let want = ["trace-ours.tsv", "trace-rho-ours.tsv", "trace-m01.tsv", "trace-rho-m01.tsv", "trace-f02.tsv", "trace-rho-f02.tsv", "trace-mean.tsv", "trace-miss.tsv", "trace-dense-ours.tsv", "trace-dense-m01.tsv", "trace-dense-mapped-m01.tsv", "trace-dense-f02.tsv", "trace-dense-mapped-f02.tsv", "trace-dense-table.tsv", "trace-dense-miss.tsv", "trace-dense.png", "trace.txt", "trace-trunk.png"];
        assert_eq!(names, want);
        for f in want.iter().filter(|f| f.ends_with(".tsv") || f.ends_with(".txt")) {
            let text = std::fs::read_to_string(dir.join(f)).unwrap();
            let head: Vec<&str> = text.lines().filter(|l| l.starts_with('#')).collect();
            assert!(head.iter().any(|l| l.contains("command: tabula form-board --trace --ours male")), "{f}");
            assert!(head.iter().any(|l| l.contains("reference 1: m01.glb; credit: MakeHuman (CC0)")), "{f}");
            assert!(!text.contains("private") && !text.contains(":/"), "{f}: no folder");
        }
        assert!(lines[0].starts_with("trace: TRACE MISS 0."), "{lines:?}");
        let page = std::fs::read_to_string(dir.join("trace.txt")).unwrap();
        assert!(page.contains("ours is boxier (fuller at the four corners)"), "{page}");
        // The references' waist lies at 0.62, (0.62 - 0.46) / (0.75 - 0.46) of the way; ours is placed there.
        let share = (0.62 - 0.46) / (0.75 - 0.46);
        let line = page.lines().find(|l| l.starts_with("# ours male: ")).unwrap();
        assert!(line.contains(&format!("PLACED at the references' mean share {share:.3}")), "{line}");
        let waist: f64 = line.split("waist ").nth(1).unwrap()[..6].parse().unwrap();
        assert!((waist - (0.46 + share * 0.29)).abs() < 0.002, "{line}");
        for want in ["DENSE TABLE", "the men's spread about their mean", "ours through the map", "OURS HAS NO SEAT BY THE RULE", "ours' miss against the table", "second armpit by the loops"] {
            assert!(page.contains(want), "{want}: {page}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_trace_emits_its_rust_data_the_same_twice_and_check_refuses_one_changed_digit() {
        let a = |v: &[&str]| parse(cli::Args::new(v.iter().map(|s| (*s).to_owned()).collect()));
        let base = ["--ref", "C:/private/folder/m01.glb", "--ref", "D:/other/f02.glb", "--trace", "--credit", "MakeHuman (MPFB) body, CC0 1.0", "--credit", "MakeHuman (MPFB) body, CC0 1.0", "--out", "x"];
        let with = |ours: &str, extra: &[&str]| {
            let mut v = vec!["--ours", ours];
            v.extend_from_slice(&base);
            v.extend_from_slice(extra);
            v.iter().map(|s| (*s).to_owned()).collect::<Vec<String>>()
        };
        let ask_of = |ours: &str, extra: &[&str]| {
            let v = with(ours, extra);
            a(&v.iter().map(String::as_str).collect::<Vec<_>>()).unwrap().how.trace.unwrap()
        };
        let long = "p".repeat(MAX_RUST_PATH + 1);
        for bad in [
            vec!["--ours", "male", "--ref", "a.glb", "--emit-rust", "f.rs", "--out", "x"],
            vec!["--ours", "male", "--ref", "a.glb", "--trace", "--emit-rust", "f.rs", "--out", "x"],
            vec!["--ours", "anime", "--ref", "a.glb", "--trace", "--credit", "c", "--emit-rust", "f.rs", "--out", "x"],
            vec!["--ours", "male", "--ref", "a.glb", "--trace", "--credit", "c", "--emit-rust", "f.rs", "--check-rust", "f.rs", "--out", "x"],
            vec!["--ours", "male", "--ref", "a.glb", "--trace", "--credit", "c", "--emit-rust", &long, "--out", "x"],
        ] {
            assert!(a(&bad).is_err(), "{bad:?}");
        }
        use vestigium::tests::{body, breadth, seated_z};
        let model = |fig: Figure, name: &str| {
            let axis = sectio::BodyAxis { ankles: [0.08, 0.0], head: [0.93, 0.0], lean_deg: 0.0 };
            let clay = pictura::clay(&fig);
            let brought = Brought { fig, stature: 1.0, notes: Vec::new(), axis };
            Model { label: name.to_owned(), about: format!("{name}, made in the test"), brought, clay, meshes: Vec::new(), joints: None, sex: None, name: name.to_owned() }
        };
        let ours = model(body(&|y, t| [breadth(y) * t.sin(), 0.09 * t.cos()]), "ours");
        let refs = [model(body(&|y, t| [breadth(y) * t.sin(), seated_z(y, t, 0.10)]), "m01"), model(body(&|y, t| { let r = 1.0 + 0.04 * (3.0 * t).cos(); [breadth(y - 0.02) * r * t.sin(), seated_z(y, t, 0.11 * r)] }), "f02")];
        let dir = std::env::temp_dir().join(format!("tabula-emit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let run = |sub: &str, ask: &TraceAsk| {
            let d = dir.join(sub);
            std::fs::create_dir_all(&d).unwrap();
            let mut written = Vec::new();
            write_trace(&ours, &refs, ask, &d, &mut written).map(|notes| (notes, written))
        };
        let (f1, f2) = (dir.join("one").join("t.rs"), dir.join("two").join("t.rs"));
        let (n1, w1) = run("one", &ask_of("male", &["--emit-rust", f1.to_str().unwrap()])).unwrap();
        run("two", &ask_of("male", &["--emit-rust", f2.to_str().unwrap()])).unwrap();
        assert!(w1.contains(&f1) && n1.iter().any(|l| l == "emit-rust: the male block written"), "{n1:?}");
        let (t1, t2) = (std::fs::read(&f1).unwrap(), std::fs::read(&f2).unwrap());
        assert_eq!(t1, t2, "a second run writes the same bytes");
        let text = String::from_utf8(t1).unwrap();
        assert!(text.starts_with("//! The trunk as traced from reference bodies (FORM_MEND T.1, 2.2 the fit step 0): GENERATED"), "{}", &text[..200]);
        for want in ["LICENSE-MPFB-ASSETS-CC0.md", "MakeHuman (MPFB) body, CC0 1.0", "Anchor rule: crotch:", "Anchor rule: seat:", "// BEGIN male", "// END male", "// BEGIN female", "// not traced yet", "pub static WOMEN: Table = Table::UNTRACED;", "// reference 1: m01.glb; credit: MakeHuman (MPFB) body, CC0 1.0", "// generated by: tabula form-board --trace --ours male", "// m01: stature 1.0000 m", "// table: the men's table is the mean of m01, f02", "// the men's spread about their mean", "//   beta: mean ", "pub static MEN: Table = Table {", "    seat_f: 0.", "96 stations"] {
            assert!(text.contains(want), "{want}");
        }
        assert!(!text.contains("private") && !text.contains(":/") && !text.contains("ours:"), "no folder, nothing of ours");
        assert_eq!(text.matches("Station { b: ").count(), vestigium::densa::STATIONS, "one table, its 96 stations");
        // Each station's rho has 144 numbers of five decimals; b, d, beta six.
        let first = text.lines().find(|l| l.contains("Station { b: ")).unwrap();
        let rho: Vec<&str> = first.split("rho: [").nth(1).unwrap().trim_end_matches(" },").trim_end_matches(']').split(", ").collect();
        assert_eq!(rho.len(), vestigium::densa::ANGLES);
        assert!(rho.iter().all(|r| r.split('.').nth(1).unwrap().len() == 5), "{first}");
        let field = |l: &str, name: &str| -> f64 { l.split(&format!("{name}: ")).nth(1).unwrap().split([',', ' ']).next().unwrap().parse().unwrap() };
        // Both references stand with their loop's middle on the axis: half the depth behind it.
        assert!((field(first, "beta") - 0.5).abs() < 0.05, "{first}");
        // The half-breadth (about 0.16 at the crotch) and the half-depth (about 0.105) each as itself.
        assert!(field(first, "b") > 0.15 && (0.09..0.12).contains(&field(first, "d")), "{first}");
        assert!(text.contains("// table: flagged stations: "), "the flagged stations said above the block");
        let seat = field(&text, "seat_f");
        assert!(seat > 0.1 && seat < 0.3, "the seat at 0.52, (0.52 - 0.46) / 0.29 of the way: {seat}");
        // The woman's block is written beside the man's, which is kept to the byte.
        run("one", &ask_of("female", &["--emit-rust", f1.to_str().unwrap()])).unwrap();
        let both = std::fs::read_to_string(&f1).unwrap();
        let male = |t: &str| t[t.find("// BEGIN male").unwrap()..t.find("// END male").unwrap()].to_owned();
        assert_eq!(male(&both), male(&text));
        assert!(both.contains("// generated by: tabula form-board --trace --ours female") && !both.contains("not traced yet"));
        // The check: the file as written passes; one digit of the woman's block changed fails,
        // naming the line (a run checks its own sex's block and the header).
        let (n, _) = run("three", &ask_of("female", &["--check-rust", f1.to_str().unwrap()])).unwrap();
        assert!(n.iter().any(|l| l.starts_with("check-rust: ")), "{n:?}");
        let i = both.rfind("beta: 0.").unwrap() + 9;
        assert!(i > both.find("// BEGIN female").unwrap());
        let digit = both.as_bytes()[i];
        let mut seeded = both.clone().into_bytes();
        seeded[i] = if digit == b'9' { b'8' } else { digit + 1 };
        std::fs::write(&f1, &seeded).unwrap();
        let e = run("four", &ask_of("female", &["--check-rust", f1.to_str().unwrap()])).unwrap_err();
        assert!(e.contains("differs from a fresh trace at line"), "{e}");
        assert!(run("five", &ask_of("male", &["--check-rust", dir.join("none.rs").to_str().unwrap()])).unwrap_err().contains("cannot be read"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn standing_joints() -> involucrum::Joints {
        involucrum::Joints { knee: 0.25, crotch: 0.486, pelvis: 0.5, waist: 0.6, ribs: 0.66, chest: 0.72, shoulder: 0.8, neck: 0.85, head: 0.93, face: None }
    }

    fn model_of(f: Figure, name: &str, joints: Option<involucrum::Joints>) -> Model {
        let brought = bring(f, None, None, false).unwrap();
        let clay = pictura::clay(&brought.fig);
        Model { label: name.to_owned(), about: format!("{name}, made in the test"), brought, clay, meshes: Vec::new(), joints, sex: None, name: name.to_owned() }
    }

    /// `standing()` made `k` times as wide.
    fn widened(k: f64) -> Figure {
        moved(&standing(), move |[x, y, z]| [x * k, y, z])
    }

    #[test]
    fn each_legs_columns_are_its_own_side() {
        // `standing()` with unlike legs: the right (-x) the box 0.08 by 0.08 centred on z 0, the
        // left (+x) a kite 0.12 wide and 0.09 deep from z -0.02, widest a third of the way forward.
        let mut f = Figure::default();
        boxed(&mut f, [-0.16, 0.0, -0.05], [-0.06, 0.05, 0.20]);
        boxed(&mut f, [0.06, 0.0, -0.05], [0.16, 0.05, 0.20]);
        boxed(&mut f, [-0.15, 0.05, -0.04], [-0.07, 0.85, 0.04]);
        sectio::tests::column(&mut f, &sectio::tests::kite(0.11, -0.02, 0.12, 0.09), 0.05, 0.85);
        boxed(&mut f, [-0.18, 0.85, -0.10], [0.18, 1.50, 0.10]);
        boxed(&mut f, [-0.08, 1.50, -0.09], [0.08, 1.75, 0.09]);
        // The unlike legs move the toes' reckoning off +Z: cut as it stands (--turn 0), as given.
        let b = bring(f, None, Some(0), false).unwrap();
        let s = b.stature;
        assert!((s - 1.75).abs() < 1e-12);
        let env = involucrum::rows(&b.fig, s, sectio::Span::WHOLE, None);
        let table = sectio::table(&b.fig, s, sectio::Span::WHOLE, None);
        let near = |a: f64, b: f64| (a - b).abs() < 1e-9;
        let (box_full, kite_full) = (4.0 / std::f64::consts::PI, 2.0 / std::f64::consts::PI);
        for i in 5..45 {
            let e = |c: &str| env[i][involucrum::COLUMNS.iter().position(|k| *k == c).unwrap()].unwrap();
            let t = |c: &str| table[i].1[sectio::COLUMNS.iter().position(|k| *k == c).unwrap() - 1].unwrap();
            // Measured in metres, but the shapes.
            let em = |c: &str| e(c) * s;
            let tm = |c: &str| t(c) * s;
            for (c, want) in [("leg_r_w", 0.08), ("leg_r_d", 0.08), ("leg_l_w", 0.12), ("leg_l_d", 0.09), ("leg_gap", 0.12), ("leg_r_mid_x", -0.11), ("leg_l_mid_x", 0.11)] {
                assert!(near(em(c), want) && near(tm(c), want), "row {i} {c}: {} {} want {want}", em(c), tm(c));
            }
            for (c, want) in [("leg_r_full", box_full), ("leg_r_widest_at", 0.5), ("leg_l_full", kite_full), ("leg_l_widest_at", 1.0 / 3.0)] {
                assert!(near(e(c), want) && near(t(c), want), "row {i} {c}: {} {} want {want}", e(c), t(c));
            }
            // Fronts and backs as the figure was brought (whatever zero bring chose): the right's
            // 0.04 and -0.04, the left's 0.07 and -0.02.
            let zero = em("leg_r_front") - 0.04;
            for (c, want) in [("leg_r_back", -0.04), ("leg_l_front", 0.07), ("leg_l_back", -0.02)] {
                assert!(near(em(c) - zero, want), "row {i} {c}: {} want {want}", em(c) - zero);
            }
        }
    }

    #[test]
    fn a_body_inside_the_band_has_no_row_outside_and_one_past_it_has() {
        let rows_of = |f: Figure| {
            let b = bring(f, None, None, false).unwrap();
            involucrum::rows(&b.fig, b.stature, sectio::Span::WHOLE, Some(&b.axis))
        };
        let refs = vec![rows_of(widened(0.75)), rows_of(widened(1.25))];
        let regions = involucrum::regions(&standing_joints(), sectio::Span::WHOLE);
        let inside = involucrum::tally(&involucrum::envelope(&rows_of(standing()), &refs), &regions, sectio::Span::WHOLE, involucrum::Within::DEFAULT);
        assert_eq!(inside.iter().map(|t| t.outside).sum::<usize>(), 0, "{inside:?}");
        assert!(inside.iter().map(|t| t.compared).sum::<usize>() > 800);
        assert_eq!(inside.iter().map(|t| t.unmatched).sum::<usize>(), 0);
        // Half again as wide: every width is past the greatest, every depth still inside.
        let wide = involucrum::tally(&involucrum::envelope(&rows_of(widened(1.5)), &refs), &regions, sectio::Span::WHOLE, involucrum::Within::DEFAULT);
        let col = |name: &str| involucrum::COLUMNS.iter().position(|c| *c == name).unwrap();
        let count = |k: usize| wide.iter().filter(|t| t.column == k).map(|t| (t.outside, t.compared)).fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
        let (out, of) = count(col("trunk_w"));
        assert!(out == of && of > 0, "{out} of {of}");
        assert_eq!(count(col("trunk_d")).0, 0);
        assert_eq!(count(col("leg_r_front")).0, 0);
        // Each leg's front and back: its run's, from the ankles' vertical (the legs are 0.08 deep,
        // centred on it).
        let plain = rows_of(standing());
        let at = |k: &str| plain[30][col(k)].unwrap() * 1.75;
        let near = |a: f64, b: f64| (a - b).abs() < 1e-12;
        assert!(near(at("leg_r_front"), 0.04) && near(at("leg_r_back"), -0.04) && near(at("leg_l_front"), 0.04) && near(at("leg_l_back"), -0.04));
        assert!(plain[80][col("leg_l_front")].is_none() && near(plain[80][col("trunk_front")].unwrap() * 1.75, 0.10));
        let (out, of) = count(col("leg_gap"));
        assert!(out == of && of > 0, "{out} of {of}");
    }

    #[test]
    fn positions_from_the_axis_leave_a_lean_out_and_positions_from_the_ankles_keep_it() {
        // The same figure sheared forward by 2 deg (as the reference men lean): each level's cut
        // is the same shape, moved forward by its height times tan 2 deg.
        let t = 2f64.to_radians().tan();
        let upright = bring(standing(), None, None, false).unwrap();
        let leaning = bring(moved(&standing(), |[x, y, z]| [x, y, z + y * t]), None, None, false).unwrap();
        assert!(upright.axis.forward_deg().abs() < 1e-9, "{:?}", upright.axis);
        assert!((leaning.axis.forward_deg() - 2.0).abs() < 1e-9 && (leaning.axis.lean_deg - 2.0).abs() < 1e-9, "{:?}", leaning.axis);
        let col = |name: &str| involucrum::COLUMNS.iter().position(|c| *c == name).unwrap();
        let (a, b) = (
            involucrum::rows(&upright.fig, upright.stature, sectio::Span::WHOLE, Some(&upright.axis)),
            involucrum::rows(&leaning.fig, leaning.stature, sectio::Span::WHOLE, Some(&leaning.axis)),
        );
        let (a0, b0) = (involucrum::rows(&upright.fig, upright.stature, sectio::Span::WHOLE, None), involucrum::rows(&leaning.fig, leaning.stature, sectio::Span::WHOLE, None));
        let cell = |v: Option<f64>| v.map(|v| format!("{v:.4}"));
        let mut moved_rows = 0;
        for i in 0..sectio::LEVELS {
            for k in 0..involucrum::N {
                // From the axis: every column the same to the table's precision (and to rounding).
                assert_eq!(cell(a[i][k]), cell(b[i][k]), "row {i} {}", involucrum::COLUMNS[k]);
                assert!(a[i][k].zip(b[i][k]).is_none_or(|(x, y)| (x - y).abs() < 1e-12), "row {i} {}", involucrum::COLUMNS[k]);
                // From the ankles: the widths and depths the same, the positions not.
                if !involucrum::POSITIONS.contains(&k) {
                    assert_eq!(cell(a0[i][k]), cell(b0[i][k]), "row {i} {}", involucrum::COLUMNS[k]);
                }
            }
            if cell(a0[i][col("trunk_front")]) != cell(b0[i][col("trunk_front")]) {
                moved_rows += 1;
            }
        }
        // From the ankles, the lean moves the head (h 0.955) forward against the shin (h 0.055 on
        // the right leg) by 0.9 x tan 2 deg of stature (0.031: 0.055 m on 1.75 m), the same
        // whichever level the ankles' vertical was taken at.
        let head = |r: &[involucrum::Row]| r[95][col("trunk_front")].unwrap();
        let shin = |r: &[involucrum::Row]| r[5][col("leg_r_front")].unwrap();
        let want = (0.955 - 0.055) * t;
        let got = (head(&b0) - shin(&b0)) - (head(&a0) - shin(&a0));
        assert!((got - want).abs() < 1e-9, "{got} {want}");
        // Every row of the trunk (0.85 m up: h 0.495 to 0.995, 51 rows) moved, from the ankles.
        assert_eq!(moved_rows, 51, "rows moved by the lean from the ankles");
        // The cuts' table keeps its columns: trunk_front from the ankles, and the axis beside it.
        let ct = sectio::table(&leaning.fig, leaning.stature, sectio::Span::WHOLE, Some(&leaning.axis));
        let k = sectio::COLUMNS.iter().position(|c| *c == "axis_z").unwrap() - 1;
        assert!((ct[95].1[3].unwrap() - head(&b0)).abs() < 1e-12);
        assert!((ct[95].1[3].unwrap() - ct[95].1[k].unwrap() - head(&b)).abs() < 1e-12);
    }

    #[test]
    fn the_envelope_is_written_only_with_references_and_the_same_bytes_each_time() {
        let dir = std::env::temp_dir().join(format!("tabula-envelope-{}", std::process::id()));
        let ours = model_of(standing(), "ours", Some(standing_joints()));
        let refs = vec![model_of(widened(0.75), "narrow", None), model_of(widened(1.25), "wide", None), model_of(widened(1.5), "wider", None)];
        let mut bytes = Vec::new();
        for run in 0..2 {
            let d = dir.join(format!("{run}"));
            std::fs::create_dir_all(&d).unwrap();
            let mut written = Vec::new();
            write_envelope(&ours, &refs, &How::default(), &d, &mut written).unwrap();
            let names: Vec<String> = written.iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
            assert_eq!(names, ["cuts-envelope.tsv", "envelope-summary.txt", "envelope.png"]);
            bytes.push(written.iter().map(|p| std::fs::read(p).unwrap()).collect::<Vec<_>>());
        }
        assert_eq!(bytes[0], bytes[1], "two runs, the same bytes");
        let summary = String::from_utf8(bytes[0][1].clone()).unwrap();
        let mut lines = summary.lines();
        assert!(lines.next().unwrap().starts_with("ROWS OUTSIDE: "), "{summary}");
        assert!(lines.next().unwrap().starts_with("ENVELOPE of 3 reference(s) round ours"), "{summary}");
        assert!(!summary.contains("ONE REFERENCE"));
        // With one reference the band is that one line, and the files say so.
        let d = dir.join("one");
        std::fs::create_dir_all(&d).unwrap();
        let mut written = Vec::new();
        let notes = write_envelope(&ours, &refs[..1], &How::default(), &d, &mut written).unwrap();
        assert!(notes.iter().any(|n| n.contains("ONE REFERENCE")), "{notes:?}");
        assert!(std::fs::read_to_string(d.join("envelope-summary.txt")).unwrap().contains("ONE REFERENCE"));
        // With none, nothing is written.
        let d = dir.join("none");
        std::fs::create_dir_all(&d).unwrap();
        let mut written = Vec::new();
        assert!(write_envelope(&ours, &[], &How::default(), &d, &mut written).unwrap().is_empty());
        assert!(written.is_empty() && std::fs::read_dir(&d).unwrap().next().is_none());
        // A model with no joints (a reference in ours' place) has no regions: refused.
        assert!(write_envelope(&refs[0], &refs[1..], &How::default(), &d, &mut written).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_quantile_is_the_normal_one() {
        assert!(quantile(0.5).abs() < 1e-12);
        assert!((quantile(0.975) - 1.959_963_985).abs() < 1e-8);
        assert!((quantile(0.05) + 1.644_853_627).abs() < 1e-8);
        assert!((quantile(0.01) + 2.326_347_874).abs() < 1e-8);
        assert!((quantile(0.99) - 2.326_347_874).abs() < 1e-8);
    }

    #[test]
    fn arguments_have_limits() {
        let a = |v: &[&str]| parse(cli::Args::new(v.iter().map(|s| (*s).to_owned()).collect()));
        assert!(a(&["--ours", "male", "--out", "x"]).is_ok());
        assert!(a(&["--ours", "male"]).is_err());
        assert!(a(&["--out", "x"]).is_err());
        assert!(a(&["--ours", "male", "--pct", "0", "--out", "x"]).is_err());
        assert!(a(&["--ours", "male", "--pct", "99.5", "--out", "x"]).is_err());
        assert!(a(&["--ours", "male", "--build", "4", "--out", "x"]).is_err());
        assert!(a(&["--ours", "male", "--subdiv", "3", "--out", "x"]).is_err());
        assert!(a(&["--ours", "male", "--mesh", "body", "--out", "x"]).is_err());
        assert!(a(&["--ref", "a.glb", "--turn", "45", "--out", "x"]).is_err());
        assert!(a(&["--ref", "a.glb", "--up", "w", "--out", "x"]).is_err());
        let many = vec!["m"; 17].join(",");
        assert!(a(&["--ref", "a.glb", "--mesh", &many, "--out", "x"]).is_err());
        let r = a(&["--ref", "a.glb", "--up", "-z", "--turn", "270", "--out", "x"]).unwrap();
        assert_eq!((r.up, r.turn), (Some(Axis { index: 2, negative: true }), Some(3)));
        assert!(!r.accept_lean);
        assert!(a(&["--ref", "a.glb", "--accept-lean", "--out", "x"]).unwrap().accept_lean);
        assert!(a(&["--ours", "male", "--accept-lean", "--out", "x"]).is_err());
        // Positions from the axis unless told; --from-ankles only where there is an envelope.
        assert!(!a(&["--ours", "male", "--ref", "a.glb", "--out", "x"]).unwrap().how.from_ankles);
        assert!(a(&["--ours", "male", "--ref", "a.glb", "--from-ankles", "--out", "x"]).unwrap().how.from_ankles);
        assert!(a(&["--ours", "male", "--from-ankles", "--out", "x"]).is_err());
        // Several references: each with a name of its own, at most six, and only round ours.
        let refs = |n: usize| (0..n).flat_map(|i| ["--ref".to_owned(), format!("r{i}.glb")]).collect::<Vec<String>>();
        let with = |extra: &[&str], n: usize| {
            let mut v: Vec<String> = extra.iter().map(|s| (*s).to_owned()).collect();
            v.extend(refs(n));
            v.extend(["--out".to_owned(), "x".to_owned()]);
            parse(cli::Args::new(v))
        };
        assert_eq!(with(&["--ours", "male"], 6).unwrap().refs.len(), 6);
        assert!(with(&["--ours", "male"], 7).is_err());
        assert!(with(&[], 2).is_err(), "several references need --ours");
        assert_eq!(with(&[], 1).unwrap().refs.len(), 1);
        assert!(a(&["--ours", "male", "--ref", "a/x.glb", "--ref", "b/x.glb", "--out", "x"]).is_err(), "two named x");
        assert_eq!(file_name_of(Path::new("d/m01 (copy).glb")), "m01__copy_");
        // A range runs upward by at least a hundredth of stature, inside 0 to 1.
        let span = |v: &[&str]| {
            let mut w = vec!["--ours", "male", "--out", "x"];
            w.extend_from_slice(v);
            a(&w).map(|r| r.how.span)
        };
        assert_eq!(span(&[]).unwrap(), sectio::Span::WHOLE);
        assert_eq!(span(&["--from", "0.84"]).unwrap(), sectio::Span { from: 0.84, to: 1.0 });
        assert_eq!(span(&["--to", "0.5"]).unwrap(), sectio::Span { from: 0.0, to: 0.5 });
        assert_eq!(span(&["--from", "0.2", "--to", "0.21"]).unwrap(), sectio::Span { from: 0.2, to: 0.21 });
        assert!(span(&["--from", "0.5", "--to", "0.5"]).is_err(), "empty");
        assert!(span(&["--from", "0.6", "--to", "0.4"]).is_err(), "reversed");
        assert!(span(&["--from", "0.5", "--to", "0.505"]).is_err(), "under a hundredth");
        assert!(span(&["--from", "1"]).is_err(), "nothing above the top");
        assert!(span(&["--from", "-0.1"]).is_err() && span(&["--to", "1.1"]).is_err() && span(&["--from", "nan"]).is_err());
        // The tolerances: within their limits, and only for the envelope.
        let within = |v: &[&str]| {
            let mut w = vec!["--ours", "male", "--ref", "a.glb", "--out", "x"];
            w.extend_from_slice(v);
            a(&w).map(|r| r.how.within)
        };
        assert_eq!(within(&[]).unwrap(), involucrum::Within { stature: 0.0, shape: 0.03 });
        assert_eq!(within(&["--within", "0.004"]).unwrap(), involucrum::Within { stature: 0.004, shape: 0.03 });
        assert_eq!(within(&["--within-shape", "0.1"]).unwrap(), involucrum::Within { stature: 0.0, shape: 0.1 });
        assert!(within(&["--within", "-0.001"]).is_err() && within(&["--within", "0.2"]).is_err() && within(&["--within-shape", "1.5"]).is_err());
        assert!(a(&["--ours", "male", "--within", "0.004", "--out", "x"]).is_err());
        assert!(a(&["--ref", "a.glb", "--within-shape", "0.1", "--out", "x"]).is_err());
        // The turning map: off unless asked; its numbers within their limits, and only with it.
        let turning = |v: &[&str]| {
            let mut w = vec!["--ours", "male", "--out", "x"];
            w.extend_from_slice(v);
            a(&w).map(|r| r.how.turning)
        };
        assert_eq!(turning(&[]).unwrap(), None);
        assert_eq!(turning(&["--turning"]).unwrap(), Some(Turning::DEFAULT));
        assert_eq!(turning(&["--turning"]).unwrap().unwrap().within, 3.0, "the limit a pixel is counted from: 3 deg");
        assert_eq!(flexus::Slack::DEFAULT, flexus::Slack { h: 0.005, u: 0.10 });
        let told = turning(&["--turning", "--turn-scale", "0.003", "--turn-within", "12", "--slack-h", "0.01", "--slack-u", "0.2"]).unwrap().unwrap();
        assert_eq!(told, Turning { scale: Some(0.003), within: 12.0, slack: flexus::Slack { h: 0.01, u: 0.2 }, arms: false });
        assert!(turning(&["--turning", "--turn-arms"]).unwrap().unwrap().arms, "--turn-arms takes the arms in");
        assert!(turning(&["--turn-arms"]).is_err(), "--turn-arms without --turning");
        for bad in [
            ["--turn-scale", "0.0009"],
            ["--turn-scale", "0.021"],
            ["--turn-scale", "nan"],
            ["--turn-within", "-1"],
            ["--turn-within", "91"],
            ["--slack-h", "0.0004"],
            ["--slack-h", "0.06"],
            ["--slack-u", "0.009"],
            ["--slack-u", "0.6"],
        ] {
            let mut v = vec!["--turning"];
            v.extend_from_slice(&bad);
            assert!(turning(&v).is_err(), "{bad:?}");
            assert!(turning(&bad).is_err(), "{bad:?} without --turning");
        }
        // Several references with no --ours: only for the turning map, the first against the rest.
        assert_eq!(with(&["--turning"], 3).unwrap().refs.len(), 3);
        assert!(with(&["--within", "0.004", "--turning"], 3).is_err(), "the envelope still needs --ours");
        // The profile board: off unless asked; the head (0.84 to 1) unless a range is given, and
        // then that range; several references with no --ours, the first against the rest.
        let profile = |v: &[&str]| {
            let mut w = vec!["--ours", "male", "--out", "x"];
            w.extend_from_slice(v);
            a(&w).map(|r| (r.how.profile, r.how.span))
        };
        assert_eq!(profile(&[]).unwrap().0, None);
        assert_eq!(profile(&["--profile"]).unwrap(), (Some(sectio::Span { from: 0.84, to: 1.0 }), sectio::Span::WHOLE), "the head; the board keeps the whole");
        assert_eq!(profile(&["--profile", "--from", "0.8"]).unwrap().0, Some(sectio::Span { from: 0.8, to: 1.0 }));
        assert_eq!(profile(&["--profile", "--to", "0.95"]).unwrap().0, Some(sectio::Span { from: 0.0, to: 0.95 }));
        assert_eq!(profile(&["--profile", "--from", "0", "--to", "1"]).unwrap().0, Some(sectio::Span::WHOLE), "a range given is kept, even the whole");
        assert!(profile(&["--profile", "--from", "0.9", "--to", "0.9"]).is_err(), "an empty range is refused with it too");
        assert_eq!(with(&["--profile"], 3).unwrap().refs.len(), 3);
        assert!(with(&["--profile"], 7).is_err(), "at most six references");
        assert!(with(&["--within", "0.004", "--profile"], 3).is_err(), "the envelope still needs --ours");
    }

    /// The figures of [`standing`] in the turning map's tests: ours, and references a little
    /// wider and narrower.
    fn turning_models() -> (Model, Vec<Model>) {
        let ours = model_of(standing(), "ours", Some(standing_joints()));
        (ours, vec![model_of(widened(0.75), "narrow", None), model_of(widened(1.25), "wide", None)])
    }

    #[test]
    fn the_turning_map_is_written_for_ours_alone_a_reference_alone_ours_against_references_and_a_reference_against_others() {
        let dir = std::env::temp_dir().join(format!("tabula-turning-{}", std::process::id()));
        let (ours, refs) = turning_models();
        let how = How { turning: Some(Turning::DEFAULT), ..How::default() };
        let turn_files = ["turn-envelope.tsv", "turn-summary.txt", "turn-front.png", "turn-side.png", "turn-back.png"];
        let run = |name: &str, o: Option<&Model>, rs: &[Model], how: &How| {
            let d = dir.join(name);
            std::fs::create_dir_all(&d).unwrap();
            let (index, written) = write_all(o, rs, how, &d).unwrap();
            let names: Vec<String> = written.iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
            (index, names, d)
        };
        let mut bytes = Vec::new();
        for (name, o, rs) in [("ours", Some(&ours), &refs[..0]), ("ref", None, &refs[..1]), ("against", Some(&ours), &refs[..]), ("ref-against", None, &refs[..])] {
            let (index, names, d) = run(name, o, rs, &how);
            for f in turn_files {
                assert!(names.iter().any(|n| n == f), "{name}: {f} in {names:?}");
            }
            assert!(index.contains("turning: TURNING TOTAL, OURS: "), "{index}");
            let summary = std::fs::read_to_string(d.join("turn-summary.txt")).unwrap();
            let first = summary.lines().next().unwrap();
            let alone = rs.is_empty() || (o.is_none() && rs.len() == 1);
            assert!(first.starts_with("TURNING TOTAL, OURS: "), "{name}: {first}");
            assert_eq!(first.contains("NO REFERENCE"), alone, "{name}: {first}");
            // The floor, beside our total, where two references or more are read against.
            let against = if o.is_some() { rs.len() } else { rs.len().saturating_sub(1) };
            let second = summary.lines().nth(1).unwrap();
            assert_eq!(second.starts_with("FLOOR (each reference's totals against the other 1, as ours is against all 2): "), against >= 2, "{name}: {second}");
            // The lacks, against references only.
            assert_eq!(summary.contains("THE 20 LARGEST LACKS"), !alone, "{name}");
            assert_eq!(index.contains("turning: FLOOR"), against >= 2, "{index}");
            assert!(summary.contains("THE 20 LARGEST PLACES") &&summary.contains("BY TENTH OF THE RANGE AND VIEW"), "{summary}");
            // Regions are our body's; a reference measured has none.
            assert_eq!(summary.contains("BY REGION AND VIEW"), o.is_some(), "{name}");
            let tsv = std::fs::read_to_string(d.join("turn-envelope.tsv")).unwrap();
            let lines: Vec<&str> = tsv.lines().filter(|l| !l.starts_with('#')).collect();
            assert_eq!(lines[0], "h\tview\tkind\tleast\tgreatest\tours\toutside");
            // 500 rows of the whole at L 0.004, three views, four kinds.
            assert_eq!(lines.len() - 1, 500 * 3 * 4, "{name}");
            bytes.push(turn_files.map(|f| std::fs::read(d.join(f)).unwrap()));
        }
        // The same call, the same bytes.
        let (_, _, d) = run("again", Some(&ours), &refs, &how);
        assert!(turn_files.iter().enumerate().all(|(i, f)| std::fs::read(d.join(f)).unwrap() == bytes[2][i]));
        // Without --turning nothing of it is written; with a range the rows follow it.
        let (_, names, _) = run("off", Some(&ours), &refs, &How::default());
        assert!(!names.iter().any(|n| n.starts_with("turn-")), "{names:?}");
        let head = How { span: sectio::Span { from: 0.84, to: 1.0 }, ..how };
        let (_, _, d) = run("head", Some(&ours), &refs, &head);
        let tsv = std::fs::read_to_string(d.join("turn-envelope.tsv")).unwrap();
        assert!(tsv.contains("L = 0.002 of stature (the default for this range)"), "{}", &tsv[..400]);
        assert_eq!(tsv.lines().filter(|l| !l.starts_with('#')).count() - 1, 160 * 3 * 4);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_profile_board_is_written_for_ours_alone_a_reference_alone_ours_against_references_and_a_reference_against_others() {
        let dir = std::env::temp_dir().join(format!("tabula-profile-{}", std::process::id()));
        let (ours, refs) = turning_models();
        let how = How { profile: Some(sectio::Span { from: 0.84, to: 1.0 }), ..How::default() };
        let files = ["profile.png", "profile-sections.png", "profile.tsv", "profile-measures.tsv", "profile-summary.txt"];
        let run = |name: &str, o: Option<&Model>, rs: &[Model], how: &How| {
            let d = dir.join(name);
            std::fs::create_dir_all(&d).unwrap();
            let (index, written) = write_all(o, rs, how, &d).unwrap();
            let names: Vec<String> = written.iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
            (index, names, d)
        };
        let mut bytes = Vec::new();
        for (name, o, rs) in [("ours", Some(&ours), &refs[..0]), ("ref", None, &refs[..1]), ("against", Some(&ours), &refs[..]), ("ref-against", None, &refs[..])] {
            let (index, names, d) = run(name, o, rs, &how);
            for f in files {
                assert!(names.iter().any(|n| n == f), "{name}: {f} in {names:?}");
            }
            let summary = std::fs::read_to_string(d.join("profile-summary.txt")).unwrap();
            let first = summary.lines().next().unwrap();
            assert!(index.contains(&format!("profile: {first}")), "{name}: the summary's first line is in the index: {index}");
            let alone = rs.is_empty() || (o.is_none() && rs.len() == 1);
            assert_eq!(first.contains("NO REFERENCE"), alone, "{name}: {first}");
            // A box has no nose: the board says so, and reads no measure that needs it.
            assert!(summary.contains("NOT FOUND: the nose's tip"), "{name}: {summary}");
            bytes.push(files.map(|f| std::fs::read(d.join(f)).unwrap()));
        }
        // The same call, the same bytes; without --profile nothing of it is written.
        let (_, _, d) = run("again", Some(&ours), &refs, &how);
        assert!(files.iter().enumerate().all(|(i, f)| std::fs::read(d.join(f)).unwrap() == bytes[2][i]));
        let (index, names, _) = run("off", Some(&ours), &refs, &How::default());
        assert!(!names.iter().any(|n| n.starts_with("profile")) && !index.contains("profile:"), "{names:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The profile of faces with a nose (the profile board's own test figure, 0.24 m tall, read
    /// whole): ours read against two references, the norms by our sex, and none for a reference.
    #[test]
    fn the_profile_board_reads_a_face_against_references_with_norms_by_sex() {
        use profilum::tests::{extruded, face_profile};
        let dir = std::env::temp_dir().join(format!("tabula-profile-face-{}", std::process::id()));
        let face = |name: &str, pull: f64, sex: Option<Sex>| {
            let mut m = model_of(standing(), name, None);
            let fig = extruded(&face_profile(true), 45.0, 0.5, &|x: f64| pull * x * x);
            m.brought.stature = fig.bounds().map(|(lo, hi)| hi[1] - lo[1]).unwrap();
            m.brought.fig = fig;
            m.sex = sex;
            m
        };
        let whole = sectio::Span::WHOLE;
        let read = |name: &str, measured: &Model, refs: &[Model]| {
            let d = dir.join(name);
            std::fs::create_dir_all(&d).unwrap();
            let mut written = Vec::new();
            let lines = write_profile(measured, refs, whole, &d, &mut written).unwrap();
            assert_eq!(written.len(), 5, "{written:?}");
            (lines, std::fs::read_to_string(d.join("profile-measures.tsv")).unwrap())
        };
        let row = |tsv: &str, name: &str| -> Vec<String> { tsv.lines().find(|l| l.starts_with(name)).unwrap_or_else(|| panic!("no row {name}")).split('\t').map(str::to_owned).collect() };
        let refs = vec![face("ref a", 0.004, None), face("ref b", 0.012, None)];
        // Ours, a man: the nose's length read on all three, its norm the men's, Kesterke's.
        let (lines, tsv) = read("male", &face("ours", 0.008, Some(Sex::Male)), &refs);
        let r = row(&tsv, "nose's length, nasion to tip");
        assert_eq!(r.len(), 11, "{r:?}");
        let (o, a, b) = (r[2].parse::<f64>().unwrap(), r[3].parse::<f64>().unwrap(), r[4].parse::<f64>().unwrap());
        assert!((o - a).abs() < 0.5 && (o - b).abs() < 0.5, "the same profile: {r:?}");
        assert_eq!((r[7].as_str(), r[8].as_str()), ("49.76", "3.68"), "{r:?}");
        assert!(r[9].starts_with("B1 Kesterke 2016"), "{r:?}");
        assert!(lines[0].starts_with("profile: PROFILE OF OURS: ") && lines[0].contains("MEASURES OUTSIDE THE REFERENCES' RANGE"), "{lines:?}");
        // A woman's norm is the women's.
        let (_, tsv) = read("female", &face("ours", 0.008, Some(Sex::Female)), &refs);
        assert_eq!(row(&tsv, "nose's length, nasion to tip")[7], "47.30");
        // A reference measured: no sex, no norm.
        let (_, tsv) = read("ref", &refs[0], &refs[1..]);
        assert_eq!(row(&tsv, "nose's length, nasion to tip")[7], "-");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `standing()` with an arm held away on each side, a box 6 cm square from 0.80 to 1.45 m at
    /// |x| 0.27, turned 45 deg about up when `turned` (its corner to the front).
    fn with_arms(turned: bool) -> Figure {
        let mut f = standing();
        let s = std::f64::consts::FRAC_1_SQRT_2;
        for side in [-1.0, 1.0] {
            let mut a = Figure::default();
            boxed(&mut a, [-0.03, 0.80, -0.03], [0.03, 1.45, 0.03]);
            let base = f.positions.len() as u32;
            for p in a.positions {
                let (x, z) = if turned { (s * p[0] - s * p[2], s * p[0] + s * p[2]) } else { (p[0], p[2]) };
                f.positions.push([side * 0.27 + x, p[1], z]);
            }
            f.tris.extend(a.tris.iter().map(|t| t.map(|i| i + base)));
        }
        f
    }

    #[test]
    fn the_turning_map_leaves_the_arms_out_and_lists_them_apart_unless_told() {
        // Ours and the reference differ in their arms only: the body has no place, the arms do.
        let dir = std::env::temp_dir().join(format!("tabula-turning-arms-{}", std::process::id()));
        let ours = model_of(with_arms(true), "ours", Some(standing_joints()));
        let refs = vec![model_of(with_arms(false), "plain", None)];
        let summary = |arms: bool, name: &str| {
            let d = dir.join(name);
            std::fs::create_dir_all(&d).unwrap();
            let how = How { turning: Some(Turning { arms, ..Turning::DEFAULT }), ..How::default() };
            write_all(Some(&ours), &refs, &how, &d).unwrap();
            std::fs::read_to_string(d.join("turn-summary.txt")).unwrap()
        };
        let apart = summary(false, "apart");
        let (body, arms) = apart.split_once("THE ARMS AND HANDS, LEFT OUT").expect("the arms are reported apart");
        let listed = body.split_once("THE 20 LARGEST PLACES").unwrap().1;
        assert_eq!(listed.lines().nth(1), Some("  none"), "{listed}");
        // Each place's x, mm: the arms lie at |x| 228 to 312 mm, the trunk within 180.
        let xs = |text: &str| -> Vec<f64> { text.lines().filter_map(|l| l.split_once(" at x ")).map(|(_, r)| r.split_whitespace().next().unwrap().parse::<f64>().unwrap()).collect() };
        let on_arms = xs(arms);
        assert!(!on_arms.is_empty() && on_arms.iter().all(|x| x.abs() >= 228.0), "{arms}");
        // Taken in, the arms' places are in the one list, and nothing is reported apart.
        let taken = summary(true, "taken");
        assert!(!taken.contains("THE ARMS AND HANDS"));
        let listed = taken.split_once("THE 20 LARGEST PLACES").unwrap().1;
        assert!(xs(listed).iter().any(|x| x.abs() >= 228.0), "{listed}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A reference model is never in this repository: the turning map of one is drawn only when
    /// `SPECULA_FORM_REF_GLB` names it, and the test says why it skips otherwise.
    #[test]
    fn the_turning_map_of_a_reference_named_by_the_environment_is_drawn() {
        let Some(path) = std::env::var_os("SPECULA_FORM_REF_GLB") else {
            println!("skipped: SPECULA_FORM_REF_GLB names no GLB (reference models are never in this repository)");
            return;
        };
        let m = model_of_ref(Path::new(&path), &[], None, None, false).unwrap();
        let span = sectio::Span { from: 0.84, to: 1.0 };
        let map = flexus::map(&m.clay, flexus::View::Front, m.brought.stature, span, flexus::default_scale(span)).unwrap();
        let rows = flexus::row_values(&map);
        assert_eq!(rows.len(), 160);
        assert!(rows.iter().filter(|r| r.iter().any(Option::is_some)).count() > 100, "a head is seen in most rows");
    }

    #[test]
    fn from_0_to_1_writes_what_no_flags_write_byte_for_byte() {
        let dir = std::env::temp_dir().join(format!("tabula-range-{}", std::process::id()));
        let ours = model_of(standing(), "ours", Some(standing_joints()));
        let refs = vec![model_of(widened(0.75), "narrow", None), model_of(widened(1.25), "wide", None)];
        let a = |v: &[&str]| parse(cli::Args::new(v.iter().map(|s| (*s).to_owned()).collect())).unwrap().how;
        let plain = a(&["--ours", "male", "--ref", "a.glb", "--ref", "b.glb", "--out", "x"]);
        let whole = a(&["--ours", "male", "--ref", "a.glb", "--ref", "b.glb", "--from", "0", "--to", "1", "--out", "x"]);
        let half = a(&["--ours", "male", "--ref", "a.glb", "--ref", "b.glb", "--from", "0.5", "--out", "x"]);
        let files = |how: &How, name: &str| {
            let d = dir.join(name);
            std::fs::create_dir_all(&d).unwrap();
            let (_, written) = write_all(Some(&ours), &refs, how, &d).unwrap();
            written.iter().map(|p| (p.file_name().unwrap().to_string_lossy().into_owned(), std::fs::read(p).unwrap())).collect::<Vec<_>>()
        };
        let (p, w, h) = (files(&plain, "plain"), files(&whole, "whole"), files(&half, "half"));
        assert!(p.len() >= 10, "{:?}", p.iter().map(|f| &f.0).collect::<Vec<_>>());
        assert_eq!(p.iter().map(|f| &f.0).collect::<Vec<_>>(), w.iter().map(|f| &f.0).collect::<Vec<_>>());
        for (x, y) in p.iter().zip(&w) {
            assert!(x.1 == y.1, "{} differs between no flags and --from 0 --to 1", x.0);
        }
        // A range is said in its files and changes them.
        let text = |f: &[(String, Vec<u8>)], n: &str| String::from_utf8(f.iter().find(|x| x.0 == n).unwrap().1.clone()).unwrap();
        for n in ["cuts-ours.tsv", "cuts-envelope.tsv", "envelope-summary.txt", "INDEX.txt"] {
            assert!(!text(&p, n).contains("HEIGHTS 0.") && text(&h, n).contains("HEIGHTS 0.5000 TO 1.0000"), "{n}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
