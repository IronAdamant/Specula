//! The fit to the survey (lectio item 2): a MakeHuman body made as heavy as the survey's mean
//! soldier, found by its sliders, and measured through the board's own cuts, so that the board can
//! say whether such a body is as square in section as the survey says the soldier is
//! (`tabula form-board --ref-mh FOLDER --fit-survey male|female|both [--fit-run a|b|c] --out DIR`).
//!
//! **The measures** of a made body are read at three heights, each a share of the body's own
//! stature: the trunk's loop there (the largest loop across the midline, as the trace takes it,
//! [`vestigium::trunk_loop`]), its breadth and depth (twice the box's half-breadth and
//! half-depth), the tape (the convex hull's length round, as a tape spans a hollow) and the tape's
//! fullness (the tape over the perimeter of the ellipse of the same breadth and depth).
//!
//! **The aim** is the survey's (ANSUR II, `specula_corpus::ansur`): each sex's means, each as a
//! share of that sex's mean stature, read at the survey's own mean heights as shares of the same.
//!
//! **The cost** is the sum over the eight measures of `((made - survey) / survey)^2`. **The
//! search** varies the free sliders one at a time, a golden-section search over each one's whole
//! range, sweep after sweep until a sweep lowers the cost by less than [`SWEEP_GAIN`] or
//! [`SWEEPS`] are done; a slider moves only where the cost falls. No randomness: the same call
//! gives the same sliders to the last digit.

use std::collections::BTreeMap;

use specula_corpus::{ansur, Sex};

use crate::fictio::crudum::{Raw, BODY_GROUP};
use crate::fictio::mixtura::{self, Sliders};
use crate::fictio::scopus::{self, Target};

use super::sectio::Figure;
use super::{bring, vestigium, Brought};

/// One level of a trunk, measured: the height cut (metres), the box's half-breadth and half-depth,
/// the tape (the hull's length round) and its fullness.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Girth {
    pub y: f64,
    pub b: f64,
    pub d: f64,
    pub tape: f64,
    pub fullness: f64,
}

impl Girth {
    /// Breadth over depth.
    pub fn ratio(&self) -> f64 {
        self.b / self.d
    }
}

/// The trunk of a figure in our convention (stature `stature`, metres) measured at `share` of its
/// stature, or `None` where no loop there holds the midline.
pub fn girth_at(fig: &Figure, stature: f64, share: f64) -> Option<Girth> {
    let y = share * stature;
    let l = vestigium::trunk_loop(fig, y)?;
    let s = vestigium::section(&l.pts, l.closed, true)?;
    Some(Girth { y, b: s.b, d: s.d, tape: s.hull, fullness: s.fullness })
}

/// The three levels: their names and the survey's height each is read at.
pub const LEVELS: [(&str, &str); 3] = [("buttock", "buttock_height"), ("waist", "waist_height_omphalion"), ("chest", "chest_height")];

/// What a measure takes of its level's girth.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The box's whole breadth, `2 b`.
    Breadth,
    /// The box's whole depth, `2 d`.
    Depth,
    /// The hull's length round.
    Tape,
}

impl Kind {
    fn of(self, g: &Girth) -> f64 {
        match self {
            Kind::Breadth => 2.0 * g.b,
            Kind::Depth => 2.0 * g.d,
            Kind::Tape => g.tape,
        }
    }
}

/// The eight measures fitted: the survey's name, the level (an index of [`LEVELS`]) and what is
/// taken there. The survey's `chest_breadth` is left out: it is taken with the arms' flesh in the
/// way, not a skin measure (printed, not fitted).
pub const MEASURES: [(&str, usize, Kind); 8] = [
    ("hip_breadth", 0, Kind::Breadth),
    ("buttock_depth", 0, Kind::Depth),
    ("buttock_circumference", 0, Kind::Tape),
    ("waist_breadth", 1, Kind::Breadth),
    ("waist_depth", 1, Kind::Depth),
    ("waist_circumference", 1, Kind::Tape),
    ("chest_depth", 2, Kind::Depth),
    ("chest_circumference", 2, Kind::Tape),
];

/// The survey's heights printed beside the made body's anchors.
pub const HEIGHTS: [&str; 7] = ["crotch_height", "buttock_height", "waist_height_omphalion", "tenth_rib_height", "iliocristale_height", "chest_height", "axilla_height"];

/// What a body is fitted to: the three heights and the eight measures, shares of stature.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aim {
    pub heights: [f64; 3],
    pub values: [f64; 8],
}

/// The survey's means for one sex.
#[derive(Clone, Debug, PartialEq)]
pub struct Survey {
    pub sex: Sex,
    /// Mean stature, millimetres.
    pub stature_mm: f64,
    pub aim: Aim,
    /// `chest_breadth` as a share of stature (arms' flesh in: not fitted).
    pub chest_breadth: f64,
    /// The survey's fullness at each level: its girth over the perimeter of the ellipse of its
    /// breadth and depth; the chest's is `None` (no skin breadth there).
    pub fullness: [Option<f64>; 3],
    /// The chest's fullness with `chest_breadth` as the breadth (not a skin measure: said apart).
    pub chest_fullness_arms_in: f64,
    /// [`HEIGHTS`], shares of stature.
    pub heights: Vec<(&'static str, f64)>,
}

fn mean(sex: Sex, name: &str) -> Result<f64, String> {
    ansur::row(sex, name).map(|r| r.mean).ok_or_else(|| format!("the survey has no dimension {name:?}"))
}

/// The survey's means for `sex`, each a share of the mean stature.
pub fn survey(sex: Sex) -> Result<Survey, String> {
    let s = mean(sex, "stature")?;
    let share = |n: &str| mean(sex, n).map(|v| v / s);
    let mut heights = [0.0; 3];
    for (k, (_, h)) in LEVELS.iter().enumerate() {
        heights[k] = share(h)?;
    }
    let mut values = [0.0; 8];
    for (k, (n, _, _)) in MEASURES.iter().enumerate() {
        values[k] = share(n)?;
    }
    let full = |breadth: f64, depth: f64, girth: f64| girth / vestigium::ellipse_perimeter(breadth * 0.5, depth * 0.5);
    let chest_breadth = share("chest_breadth")?;
    Ok(Survey {
        sex,
        stature_mm: s,
        aim: Aim { heights, values },
        chest_breadth,
        fullness: [Some(full(values[0], values[1], values[2])), Some(full(values[3], values[4], values[5])), None],
        chest_fullness_arms_in: full(chest_breadth, values[6], values[7]),
        heights: HEIGHTS.iter().map(|h| share(h).map(|v| (*h, v))).collect::<Result<_, _>>()?,
    })
}

/// A body measured at an aim's heights: its stature (metres), the three girths and the eight
/// measures as shares of its own stature.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reading {
    pub stature: f64,
    pub girths: [Girth; 3],
    pub values: [f64; 8],
}

/// Why a body was not read.
#[derive(Clone, Debug, PartialEq)]
pub enum Unread {
    /// A level outside the trunk: at or above the body's armpit anchor, where the arms join the
    /// trunk's loop, or at or below its crotch anchor (all shares of the body's stature).
    Outside { level: &'static str, share: f64, crotch: f64, armpit: f64 },
    /// Anything else: no anchors, no trunk loop, a body not made.
    Other(String),
}

impl std::fmt::Display for Unread {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Unread::Outside { level, share, crotch, armpit } => {
                write!(f, "the {level} level ({share:.4} of stature) is outside the trunk, which runs from the crotch at {crotch:.4} to the armpit at {armpit:.4}")
            }
            Unread::Other(s) => f.write_str(s),
        }
    }
}

impl From<String> for Unread {
    fn from(s: String) -> Unread {
        Unread::Other(s)
    }
}

impl From<Unread> for String {
    fn from(u: Unread) -> String {
        u.to_string()
    }
}

/// Reads a figure (in our convention, of stature `stature`) at `heights` (shares of stature).
/// A level at or above the figure's armpit anchor, or at or below its crotch anchor
/// ([`vestigium::crotch_and_armpit`]), is refused: there the loop is not the trunk's alone.
pub fn read(fig: &Figure, stature: f64, heights: &[f64; 3]) -> Result<Reading, Unread> {
    let (crotch, armpit) = vestigium::crotch_and_armpit(fig, stature)?;
    for (k, h) in heights.iter().enumerate() {
        let y = h * stature;
        if y >= armpit || y <= crotch {
            return Err(Unread::Outside { level: LEVELS[k].0, share: *h, crotch: crotch / stature, armpit: armpit / stature });
        }
    }
    let mut girths = [Girth { y: 0.0, b: 0.0, d: 0.0, tape: 0.0, fullness: 0.0 }; 3];
    for (k, g) in girths.iter_mut().enumerate() {
        *g = girth_at(fig, stature, heights[k]).ok_or_else(|| format!("no trunk loop at {} ({:.4} of stature)", LEVELS[k].0, heights[k]))?;
    }
    let mut values = [0.0; 8];
    for (k, (_, level, kind)) in MEASURES.iter().enumerate() {
        values[k] = kind.of(&girths[*level]) / stature;
    }
    Ok(Reading { stature, girths, values })
}

/// The cost of a reading against an aim: the sum of `((made - aim) / aim)^2` over the eight.
pub fn cost(values: &[f64; 8], aim: &Aim) -> f64 {
    values.iter().zip(&aim.values).map(|(v, a)| ((v - a) / a).powi(2)).sum()
}

/// Makes bodies from sliders over and over: the folder read once, each target read once.
pub struct Maker {
    pub raw: Raw,
    /// The body group's vertices (MakeHuman's indices, ascending) and its triangles, renumbered.
    index: Vec<u32>,
    tris: Vec<[u32; 3]>,
    targets: BTreeMap<String, Target>,
    /// How many bodies were made.
    pub made: usize,
}

impl Maker {
    pub fn new(raw: Raw) -> Result<Maker, String> {
        let tris = raw.body_triangles()?;
        let mut index: Vec<u32> = tris.iter().flatten().copied().collect();
        index.sort_unstable();
        index.dedup();
        let mut at = vec![u32::MAX; raw.base.positions.len()];
        for (k, &v) in index.iter().enumerate() {
            at[v as usize] = k as u32;
        }
        let tris = tris.iter().map(|t| t.map(|v| at[v as usize])).collect();
        debug_assert!(raw.group(BODY_GROUP).is_some());
        Ok(Maker { raw, index, tris, targets: BTreeMap::new(), made: 0 })
    }

    /// Every vertex of the body made from `s`, MakeHuman's frame and units (as [`Raw::build`]).
    pub fn positions(&mut self, s: &Sliders) -> Result<Vec<[f64; 3]>, String> {
        let stack = mixtura::stack(&self.raw.rule, s)?;
        if stack.len() > crate::fictio::crudum::MAX_STACK {
            return Err(format!("{} targets; at most {}", stack.len(), crate::fictio::crudum::MAX_STACK));
        }
        let dir = self.raw.dir.join("targets");
        let n = self.raw.base.positions.len();
        for (name, _) in &stack {
            if !self.targets.contains_key(name) {
                let t = scopus::load(&dir, name, n)?;
                self.targets.insert(name.clone(), t);
            }
        }
        let pairs: Vec<(&Target, f64)> = stack.iter().map(|(name, w)| (&self.targets[name], *w)).collect();
        self.made += 1;
        Ok(mixtura::blend(&self.raw.base.positions, &pairs))
    }

    /// The body made from `s` as the board takes it: the body group only, metres, brought.
    pub fn figure(&mut self, s: &Sliders) -> Result<Brought, String> {
        let p = self.positions(s)?;
        let fig = Figure { positions: self.index.iter().map(|&v| p[v as usize].map(|c| c * 0.1)).collect(), tris: self.tris.clone() };
        Ok(bring(fig, None, None, false)?)
    }

    /// The body made from `s`, read at `heights`.
    pub fn read(&mut self, s: &Sliders, heights: &[f64; 3]) -> Result<(Brought, Reading), Unread> {
        let b = self.figure(s)?;
        let r = read(&b.fig, b.stature, heights)?;
        Ok((b, r))
    }
}

/// The most sweeps of the search.
pub const SWEEPS: usize = 12;
/// A sweep that lowers the cost by less than this ends the search.
pub const SWEEP_GAIN: f64 = 1e-6;
/// The golden-section search on one slider stops when its bracket is narrower than this share of
/// the slider's range (ESTIMATE: the brief gives none; a millionth is far below what moves a
/// body by a hundredth of a millimetre).
pub const GOLDEN_TOL: f64 = 1e-6;

/// The free sliders and their ranges.
#[derive(Clone, Debug, PartialEq)]
pub struct Space {
    pub names: Vec<&'static str>,
    pub lo: Vec<f64>,
    pub hi: Vec<f64>,
}

/// What a search found.
#[derive(Clone, Debug, PartialEq)]
pub struct Searched {
    pub start: Vec<f64>,
    pub start_cost: f64,
    pub x: Vec<f64>,
    pub cost: f64,
    pub sweeps: usize,
    pub evals: usize,
}

/// The golden-section search for the least of `f` on `[lo, hi]`, to a bracket of `tol`: where it
/// is and its value. Every point tried lies in `[lo, hi]`.
pub fn golden(f: &mut dyn FnMut(f64) -> f64, lo: f64, hi: f64, tol: f64) -> (f64, f64) {
    let g = (5f64.sqrt() - 1.0) * 0.5;
    let (mut a, mut b) = (lo, hi);
    let mut c = (b - g * (b - a)).clamp(lo, hi);
    let mut d = (a + g * (b - a)).clamp(lo, hi);
    let (mut fc, mut fd) = (f(c), f(d));
    while b - a > tol {
        if fc <= fd {
            b = d;
            d = c;
            fd = fc;
            c = (b - g * (b - a)).clamp(lo, hi);
            fc = f(c);
        } else {
            a = c;
            c = d;
            fc = fd;
            d = (a + g * (b - a)).clamp(lo, hi);
            fd = f(d);
        }
    }
    if fc <= fd {
        (c, fc)
    } else {
        (d, fd)
    }
}

/// The search: coordinate by coordinate, a golden-section search on each slider's whole range, a
/// slider moved only where the cost falls; sweeps until one lowers the cost by less than
/// [`SWEEP_GAIN`] or [`SWEEPS`] are done.
pub fn search(f: &mut dyn FnMut(&[f64]) -> f64, space: &Space, start: &[f64]) -> Searched {
    let mut x = start.to_vec();
    let mut evals = 1;
    let start_cost = f(&x);
    let mut best = start_cost;
    let mut sweeps = 0;
    while sweeps < SWEEPS {
        sweeps += 1;
        let before = best;
        for i in 0..x.len() {
            let (lo, hi) = (space.lo[i], space.hi[i]);
            let mut probe = x.clone();
            let mut one = |v: f64| {
                probe[i] = v;
                evals += 1;
                f(&probe)
            };
            let (v, c) = golden(&mut one, lo, hi, GOLDEN_TOL * (hi - lo));
            if c < best {
                x[i] = v;
                best = c;
            }
        }
        if before - best < SWEEP_GAIN {
            break;
        }
    }
    Searched { start: start.to_vec(), start_cost, x, cost: best, sweeps, evals }
}

/// Which run of the fit: A (age 0.5, height 0.5), B (age free from 0.5 to [`AGE_MOST`]), C (height
/// free).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Run {
    A,
    B,
    C,
}

impl Run {
    pub fn parse(s: &str) -> Option<Run> {
        match s {
            "a" => Some(Run::A),
            "b" => Some(Run::B),
            "c" => Some(Run::C),
            _ => None,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Run::A => "a",
            Run::B => "b",
            Run::C => "c",
        }
    }
}

/// The oldest run B lets the search reach (the brief's: 0.75 on MakeHuman's scale).
pub const AGE_MOST: f64 = 0.75;

/// The free sliders of a run for a sex, each with its range. Age never under
/// [`mixtura::AGE_ADULT`].
pub fn space(sex: Sex, run: Run) -> Space {
    let mut names = vec!["muscle", "weight", "proportions"];
    if sex == Sex::Female {
        // The bust's two, by the macro rule's names.
        names.extend(["cupsize", "firmness"]);
    }
    let mut lo = vec![0.0; names.len()];
    let mut hi = vec![1.0; names.len()];
    match run {
        Run::A => {}
        Run::B => {
            names.push("age");
            lo.push(mixtura::AGE_ADULT);
            hi.push(AGE_MOST);
        }
        Run::C => {
            names.push("height");
            lo.push(0.0);
            hi.push(1.0);
        }
    }
    Space { names, lo, hi }
}

/// The sliders of a point of `space`: gender 1 (a man) or 0 (a woman), age 0.5, height 0.5 and
/// the three races at a third each unless free.
pub fn sliders_of(sex: Sex, space: &Space, x: &[f64]) -> Sliders {
    let mut s = Sliders { gender: if sex == Sex::Male { 1.0 } else { 0.0 }, age: mixtura::AGE_ADULT, height: 0.5, ..Sliders::default() };
    for (n, &v) in space.names.iter().zip(x) {
        let slot = match *n {
            "muscle" => &mut s.muscle,
            "weight" => &mut s.weight,
            "proportions" => &mut s.proportions,
            "cupsize" => &mut s.cupsize,
            "firmness" => &mut s.firmness,
            "age" => &mut s.age,
            "height" => &mut s.height,
            other => unreachable!("{other} is not a free slider"),
        };
        *slot = v;
    }
    s
}

/// The two starts: every free slider at 0.5, and the same with `weight` at 0.8 (a check against a
/// second hollow).
pub fn starts(space: &Space) -> [Vec<f64>; 2] {
    let first: Vec<f64> = space.lo.iter().zip(&space.hi).map(|(lo, hi)| 0.5f64.clamp(*lo, *hi)).collect();
    let mut second = first.clone();
    if let Some(k) = space.names.iter().position(|n| *n == "weight") {
        second[k] = 0.8;
    }
    [first, second]
}

/// Two ends further apart than this in any slider are said.
pub const ENDS_APART: f64 = 0.01;

/// A fit: both searches, which was kept (the lower cost) and the sliders whose ends lie apart.
#[derive(Clone, Debug, PartialEq)]
pub struct Fit {
    pub sex: Sex,
    pub run: Run,
    pub space: Space,
    pub ends: [Searched; 2],
    pub kept: usize,
    pub apart: Vec<&'static str>,
    /// Bodies the board could not read (cost taken as infinite).
    pub failed: usize,
    /// Of those, the bodies refused for a level outside the trunk ([`Unread::Outside`]).
    pub outside: usize,
}

impl Fit {
    pub fn best(&self) -> &Searched {
        &self.ends[self.kept]
    }
    pub fn sliders(&self) -> Sliders {
        sliders_of(self.sex, &self.space, &self.best().x)
    }
}

/// Fits a body of `sex` to `aim` by `run`'s free sliders, from both starts.
pub fn fit(maker: &mut Maker, sex: Sex, run: Run, aim: &Aim) -> Fit {
    let space = space(sex, run);
    let (mut failed, mut outside) = (0, 0);
    let ends = starts(&space).map(|st| {
        let mut f = |x: &[f64]| match maker.read(&sliders_of(sex, &space, x), &aim.heights) {
            Ok((_, r)) => cost(&r.values, aim),
            Err(e) => {
                failed += 1;
                outside += usize::from(matches!(e, Unread::Outside { .. }));
                f64::INFINITY
            }
        };
        search(&mut f, &space, &st)
    });
    let kept = kept(&ends);
    let apart = space.names.iter().enumerate().filter(|(i, _)| (ends[0].x[*i] - ends[1].x[*i]).abs() > ENDS_APART).map(|(_, n)| *n).collect();
    Fit { sex, run, space, ends, kept, apart, failed, outside }
}

/// Which of a fit's two ends is kept: the one of the lower cost (the first on a tie).
pub fn kept(ends: &[Searched; 2]) -> usize {
    usize::from(ends[1].cost < ends[0].cost)
}

/// What `--fit-survey` asked: the sexes and the run.
#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    pub sexes: Vec<Sex>,
    pub run: Run,
}

/// Takes `--fit-survey` and `--fit-run` out of the arguments: `None` when no fit is asked.
pub fn parse(args: &mut crate::cli::Args) -> Result<Option<Ask>, String> {
    let sex = args.value("--fit-survey")?;
    let run = args.value("--fit-run")?;
    let Some(sex) = sex else {
        return if run.is_some() { Err("--fit-run is for --fit-survey".to_owned()) } else { Ok(None) };
    };
    let sexes = match sex.as_str() {
        "male" => vec![Sex::Male],
        "female" => vec![Sex::Female],
        "both" => vec![Sex::Male, Sex::Female],
        _ => return Err(format!("--fit-survey takes male, female or both, not {sex:?}")),
    };
    let run = match run {
        None => Run::A,
        Some(r) => Run::parse(&r).ok_or_else(|| format!("--fit-run takes a, b or c, not {r:?}"))?,
    };
    Ok(Some(Ask { sexes, run }))
}

/// The sliders as `--sliders` reads them.
pub fn sliders_json(s: &Sliders) -> String {
    let races: Vec<String> = s.race.iter().map(|(r, v)| format!("\"{r}\": {v}")).collect();
    format!(
        "{{\"sliders\": {{\"gender\": {}, \"age\": {}, \"muscle\": {}, \"weight\": {}, \"proportions\": {}, \"height\": {}, \"cupsize\": {}, \"firmness\": {}, \"race\": {{{}}}}}}}\n",
        s.gender,
        s.age,
        s.muscle,
        s.weight,
        s.proportions,
        s.height,
        s.cupsize,
        s.firmness,
        races.join(", ")
    )
}

/// The levels between the crotch and the waist (the board's anchors) where the trunk's loop is
/// deepest and where its back stands furthest behind (least `z`), metres, scanned every
/// thousandth of stature.
pub fn back_levels(fig: &Figure, stature: f64, a: &vestigium::Anchors) -> Option<(f64, f64)> {
    let step = 0.001 * stature;
    let n = ((a.waist - a.crotch) / step).floor() as usize;
    let mut deepest: Option<(f64, f64)> = None;
    let mut behind: Option<(f64, f64)> = None;
    for i in 1..=n {
        let y = a.crotch + step * i as f64;
        if let Some(l) = vestigium::trunk_loop(fig, y) {
            let e = l.extent();
            if deepest.is_none_or(|(d, _)| e[3] - e[2] > d) {
                deepest = Some((e[3] - e[2], y));
            }
            if behind.is_none_or(|(z, _)| e[2] < z) {
                behind = Some((e[2], y));
            }
        }
    }
    Some((deepest?.1, behind?.1))
}

fn xs(space: &Space, x: &[f64]) -> String {
    space.names.iter().zip(x).map(|(n, v)| format!("{n} {v:.6}")).collect::<Vec<_>>().join(", ")
}

fn opt(v: Option<f64>, places: usize) -> String {
    v.map_or_else(|| "-".to_owned(), |v| format!("{v:.places$}"))
}

/// The table of a fit (`fit-SEX-RUN.tsv`) and its summary lines for the console.
pub fn report(maker: &mut Maker, sv: &Survey, f: &Fit, folder: &str) -> Result<(String, Vec<String>), String> {
    let aim = &sv.aim;
    let mm = sv.stature_mm;
    let fitted = f.sliders();
    let (fb, fr) = maker.read(&fitted, &aim.heights)?;
    let start = sliders_of(f.sex, &f.space, &f.best().start);
    let (_, sr) = maker.read(&start, &aim.heights)?;
    let a_space = space(f.sex, Run::A);
    let default = sliders_of(f.sex, &a_space, &starts(&a_space)[0]);
    let (_, dr) = maker.read(&default, &aim.heights)?;
    let (_, nr) = maker.read(&Sliders::default(), &aim.heights)?;
    let sex = f.sex.name();
    let mut t = String::new();
    t.push_str(&format!("# tabula form-board --ref-mh {folder} --fit-survey {sex} --fit-run {} --out DIR (lectio item 2: a MakeHuman body fitted to the survey's means)\n", f.run.name()));
    t.push_str(&format!(
        "# the survey: ANSUR II, the means of the {} {sex} soldiers measured (specula_corpus::ansur), each a share of their mean stature, {mm:.1} mm; the made body's measures are shares of its own stature (the body group's height as the board brings it), cut at the survey's three heights as shares of it\n",
        ansur::people(f.sex)
    ));
    t.push_str("# a level: the trunk's loop there (the largest loop across the midline, as the trace takes it); breadth and depth: its box; tape: its convex hull's length round; fullness: the tape over the perimeter of the ellipse of the same breadth and depth\n");
    t.push_str("# the cost: the sum over the eight measures of ((made - survey) / survey)^2\n");
    t.push_str(&format!("# the made bodies: {}\n", super::fictum::UNCHECKED_BLENDS));
    let ranges: Vec<String> = f.space.names.iter().enumerate().map(|(i, n)| format!("{n} {} to {}", f.space.lo[i], f.space.hi[i])).collect();
    t.push_str(&format!(
        "# the search: free {}; fixed gender {}, age {} unless free, height {} unless free, the three races a third each; coordinate by coordinate, a golden-section search over each slider's whole range to {GOLDEN_TOL} of it, a slider moved only where the cost falls; sweeps until one lowers the cost by less than {SWEEP_GAIN}, or {SWEEPS}\n",
        ranges.join(", "),
        fitted.gender,
        mixtura::AGE_ADULT,
        0.5
    ));
    for (k, e) in f.ends.iter().enumerate() {
        t.push_str(&format!(
            "# start {} ({}; cost {:.8}) -> {} (cost {:.8}); {} sweeps, {} bodies made\n",
            k + 1,
            xs(&f.space, &e.start),
            e.start_cost,
            xs(&f.space, &e.x),
            e.cost,
            e.sweeps,
            e.evals
        ));
    }
    t.push_str(&format!(
        "# kept: start {} (the lower cost); the two ends {}\n",
        f.kept + 1,
        if f.apart.is_empty() { format!("agree within {ENDS_APART} in every slider") } else { format!("DIFFER by more than {ENDS_APART} in: {}", f.apart.join(", ")) }
    ));
    t.push_str(&format!(
        "# bodies the board could not read during the search (cost taken as infinite): {}, of which {} were refused for a level outside the trunk (at or above the body's armpit anchor or at or below its crotch anchor)\n",
        f.failed, f.outside
    ));
    t.push_str(&format!("# fitted: {}; its stature {:.4} m as made\n", fitted.line(), fb.stature));
    t.push_str(&format!("# start: {}\n# default: {} (the sex's body, every other slider 0.5)\n# neutral: MakeHuman's default body, every slider 0.5 (gender too)\n\n", start.line(), default.line()));

    // The eight measures.
    t.push_str("measure\tlevel\theight_share\tsurvey_share\tmade_share\tdiff_mm\tdiff_pct\tstart_share\tstart_diff_pct\tdefault_share\tdefault_diff_pct\n");
    let pct = |v: f64, s: f64| 100.0 * (v - s) / s;
    let mut lines = vec![format!("fit {sex} run {}: {} (cost {:.6}; start {} kept; ends {})", f.run.name(), xs(&f.space, &f.best().x), f.best().cost, f.kept + 1, if f.apart.is_empty() { "agree".to_owned() } else { format!("differ in {}", f.apart.join(", ")) })];
    let mut res = Vec::new();
    for (k, (name, level, _)) in MEASURES.iter().enumerate() {
        let s = aim.values[k];
        t.push_str(&format!(
            "{name}\t{}\t{:.5}\t{s:.5}\t{:.5}\t{:+.1}\t{:+.2}\t{:.5}\t{:+.2}\t{:.5}\t{:+.2}\n",
            LEVELS[*level].0,
            aim.heights[*level],
            fr.values[k],
            (fr.values[k] - s) * mm,
            pct(fr.values[k], s),
            sr.values[k],
            pct(sr.values[k], s),
            dr.values[k],
            pct(dr.values[k], s)
        ));
        res.push(format!("{name} {:+.2}%", pct(fr.values[k], s)));
    }
    let cb = |r: &Reading| 2.0 * r.girths[2].b / r.stature;
    t.push_str(&format!(
        "chest_breadth (NOT FITTED: the survey's is taken with the arms' flesh in the way)\tchest\t{:.5}\t{:.5}\t{:.5}\t{:+.1}\t{:+.2}\t{:.5}\t{:+.2}\t{:.5}\t{:+.2}\n\n",
        aim.heights[2],
        sv.chest_breadth,
        cb(&fr),
        (cb(&fr) - sv.chest_breadth) * mm,
        pct(cb(&fr), sv.chest_breadth),
        cb(&sr),
        pct(cb(&sr), sv.chest_breadth),
        cb(&dr),
        pct(cb(&dr), sv.chest_breadth)
    ));
    lines.push(format!("  residuals: {}", res.join(", ")));
    lines.push(format!("  bodies not read in the search: {}, of which {} refused for a level outside the trunk (crotch to armpit)", f.failed, f.outside));

    // Fullness and breadth over depth.
    t.push_str("# fullness: the tape over the perimeter of the ellipse of the same breadth and depth (1: an ellipse; a box 1.273). The survey's at the chest is blank: its breadth there is not a skin measure\n");
    t.push_str("fullness\tlevel\tsurvey\tfitted\tdefault\tstart\tneutral\n");
    let mut full = Vec::new();
    for (k, (level, _)) in LEVELS.iter().enumerate() {
        t.push_str(&format!(
            "fullness\t{level}\t{}\t{:.4}\t{:.4}\t{:.4}\t{:.4}\n",
            opt(sv.fullness[k], 4),
            fr.girths[k].fullness,
            dr.girths[k].fullness,
            sr.girths[k].fullness,
            nr.girths[k].fullness
        ));
        full.push(format!("{level} {} / {:.4} / {:.4}", opt(sv.fullness[k], 4), fr.girths[k].fullness, dr.girths[k].fullness));
    }
    t.push_str(&format!("# the chest's fullness by the survey with chest_breadth (arms' flesh in, not skin) as its breadth: {:.4}\n", sv.chest_fullness_arms_in));
    t.push_str("breadth_over_depth\tlevel\tsurvey\tfitted\tdefault\tstart\tneutral\n");
    let sbd = [Some(aim.values[0] / aim.values[1]), Some(aim.values[3] / aim.values[4]), None];
    for (k, (level, _)) in LEVELS.iter().enumerate() {
        t.push_str(&format!(
            "breadth_over_depth\t{level}\t{}\t{:.4}\t{:.4}\t{:.4}\t{:.4}\n",
            opt(sbd[k], 4),
            fr.girths[k].ratio(),
            dr.girths[k].ratio(),
            sr.girths[k].ratio(),
            nr.girths[k].ratio()
        ));
    }
    t.push_str(&format!("# the chest's breadth over depth by the survey with chest_breadth (arms in): {:.4}\n\n", sv.chest_breadth / aim.values[6]));
    lines.push(format!("  fullness (survey / fitted / default): {}", full.join("; ")));

    // Heights.
    t.push_str("# heights: the fitted body's anchors as the board finds them (vestigium::anchors) and two levels of its back between the crotch and the waist anchor, beside the survey's means; shares of stature, and mm at the survey's mean stature\n");
    t.push_str("height\tsource\tshare\tmm_at_survey_stature\n");
    let a = vestigium::anchors(&fb.fig, fb.stature, &fb.axis)?;
    let s = fb.stature;
    let mut row = |name: &str, source: &str, share: f64| t.push_str(&format!("{name}\t{source}\t{share:.5}\t{:.1}\n", share * mm));
    row("crotch", "fitted (anchor: the lowest level whose largest loop holds the midline)", a.crotch / s);
    row("waist", &format!("fitted (anchor: the trunk's least breadth{})", if a.edge { "; AT THE WINDOW'S EDGE: no waist by the rule" } else { "" }), a.waist / s);
    row("armpit", "fitted (anchor: both arms apart from the trunk)", a.armpit / s);
    if let Some((deep, behind)) = back_levels(&fb.fig, s, &a) {
        row("deepest trunk loop, crotch to waist", "fitted (vestigium has no level of the back's furthest point: this is the level of greatest depth)", deep / s);
        row("back furthest behind, crotch to waist", "fitted (the level of the trunk loop's least z)", behind / s);
    }
    for (name, share) in &sv.heights {
        row(name, "survey mean", *share);
    }
    t.push('\n');

    // MakeHuman's tapes, a second opinion.
    let p = maker.positions(&fitted)?;
    let tapes = super::fictum::tapes(&maker.raw)?;
    let ours = super::fictum::ours_measured(f.sex)?;
    let scale = mm / 1000.0 / fb.stature;
    t.push_str(&format!(
        "# MakeHuman's twenty tapes (measure/modelling.json) on the fitted body, cm as made and scaled to the survey's mean stature (x {scale:.5}); beside each paired one the engine's measure of the same name on our typical {sex} body (homo::forma, subdivision 1: what its mesh gives and what the survey wants of it)\n"
    ));
    t.push_str("tape\tname\tshape\tfitted_cm\tfitted_cm_at_survey_stature\tengine_measure\tours_mesh_cm\tours_survey_cm\tfitted_scaled_minus_survey_pct\n");
    for tape in &tapes {
        let cm = tape.length(&p) * 10.0;
        let shape = if tape.closed() { "loop" } else { "path" };
        match super::fictum::PAIRS.iter().find(|q| q.0 == tape.key) {
            Some((_, what, _)) => {
                let m = ours.iter().find(|m| m.0 == *what);
                let (mesh, want) = m.map_or((None, None), |m| (Some(f64::from(m.1) * 100.0), Some(f64::from(m.2) * 100.0)));
                let diff = want.map(|w| pct(cm * scale, w));
                t.push_str(&format!("{}\t{}\t{shape}\t{cm:.2}\t{:.2}\t{what}\t{}\t{}\t{}\n", tape.key, tape.name, cm * scale, opt(mesh, 2), opt(want, 2), diff.map_or_else(|| "-".to_owned(), |d| format!("{d:+.2}"))));
            }
            None => t.push_str(&format!("{}\t{}\t{shape}\t{cm:.2}\t{:.2}\t-\t-\t-\t-\n", tape.key, tape.name, cm * scale)),
        }
    }
    Ok((t, lines))
}

/// `--fit-survey`: each sex fitted, its table and sliders written into `out`.
pub fn run(ask: &Ask, dir: &std::path::Path, out: &std::path::Path) -> Result<(), String> {
    let raw = Raw::open(dir)?;
    let mut maker = Maker::new(raw)?;
    let folder = dir.file_name().map_or_else(|| "FOLDER".to_owned(), |s| s.to_string_lossy().into_owned());
    let mut written = Vec::new();
    for &sex in &ask.sexes {
        let sv = survey(sex)?;
        let f = fit(&mut maker, sex, ask.run, &sv.aim);
        let (text, lines) = report(&mut maker, &sv, &f, &folder)?;
        let stem = format!("fit-{}-{}", sex.name(), ask.run.name());
        super::write_text(out.join(format!("{stem}.tsv")), &text, &mut written)?;
        super::write_text(out.join(format!("{stem}.sliders.json")), &sliders_json(&f.sliders()), &mut written)?;
        for l in lines {
            println!("{l}");
        }
    }
    println!("bodies made: {}", maker.made);
    for p in &written {
        println!("wrote {}", p.display());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::vestigium::tests::{super_rho, tube};
    use super::*;

    /// A figure of stature 1 in our convention: two legs to 0.50, two arms held apart from 0.40
    /// to 0.85 (its armpit anchor at 0.85, above every level read; its crotch at 0.46), a head
    /// above 0.88, and a trunk from 0.46 to 0.88 of `cols` columns whose ring at `y` is
    /// `trunk(y, t)`.
    fn standing(cols: usize, trunk: &dyn Fn(f64, f64) -> P2) -> Figure {
        standing_arms(cols, 0.85, trunk)
    }

    /// [`standing`] with the arms' top (the armpit anchor) at `arm_top`.
    fn standing_arms(cols: usize, arm_top: f64, trunk: &dyn Fn(f64, f64) -> P2) -> Figure {
        let mut f = Figure::default();
        let arm_rings = ((arm_top - 0.40) / 0.01).round() as usize + 1;
        for side in [-1.0, 1.0] {
            tube(&mut f, 0.0, 0.50, 51, 48, &|_, t| [side * 0.08 + 0.06 * t.sin(), 0.06 * t.cos()]);
            tube(&mut f, 0.40, arm_top, arm_rings, 24, &|_, t| [side * 0.30 + 0.04 * t.sin(), 0.04 * t.cos()]);
        }
        tube(&mut f, 0.46, 0.88, 85, cols, trunk);
        tube(&mut f, 0.88, 1.0, 13, 48, &|_, t| [0.07 * t.sin(), 0.08 * t.cos()]);
        f
    }

    type P2 = vestigium::P2;

    /// The superellipse's half-breadth at `y`: it widens upward, so that each level has its own.
    fn half_breadth(y: f64) -> f64 {
        0.10 + 0.10 * (y - 0.46)
    }
    /// Its half-depth at `y`: deepening upward at another rate.
    fn half_depth(y: f64) -> f64 {
        0.08 + 0.05 * (y - 0.46)
    }
    const P: f64 = 3.0;
    const HEIGHTS3: [f64; 3] = [0.50, 0.62, 0.80];

    /// The superellipse `|x / b|^3 + |z / d|^3 = 1` round its whole length, by a sum over a million
    /// pieces (independent of the figure's 144 columns).
    fn super_length(b: f64, d: f64) -> f64 {
        let n = 1_000_000;
        let at = |i: usize| {
            let t = std::f64::consts::TAU * i as f64 / n as f64;
            let r = super_rho(P, t);
            [b * r * t.sin(), d * r * t.cos()]
        };
        (0..n).map(|i| { let (p, q) = (at(i), at(i + 1)); (q[0] - p[0]).hypot(q[1] - p[1]) }).sum()
    }

    #[test]
    fn a_superellipse_trunk_reads_its_closed_form_breadth_depth_and_tape_at_each_height() {
        let fig = standing(144, &|y, t| {
            let r = super_rho(P, t);
            [half_breadth(y) * r * t.sin(), half_depth(y) * r * t.cos()]
        });
        let r = read(&fig, 1.0, &HEIGHTS3).unwrap();
        // Each measure's height and what it is, written here apart from MEASURES: the hip and the
        // buttock at the first height, the waist at the second, the chest at the third.
        let (b, d) = (|y: f64| half_breadth(y), |y: f64| half_depth(y));
        let want: [(&str, f64); 8] = [
            ("hip_breadth", 2.0 * b(0.50)),
            ("buttock_depth", 2.0 * d(0.50)),
            ("buttock_circumference", super_length(b(0.50), d(0.50))),
            ("waist_breadth", 2.0 * b(0.62)),
            ("waist_depth", 2.0 * d(0.62)),
            ("waist_circumference", super_length(b(0.62), d(0.62))),
            ("chest_depth", 2.0 * d(0.80)),
            ("chest_circumference", super_length(b(0.80), d(0.80))),
        ];
        for (k, (name, w)) in want.iter().enumerate() {
            assert_eq!(MEASURES[k].0, *name);
            assert!(((r.values[k] - w) / w).abs() < 1e-3, "{name}: {} against {w}", r.values[k]);
        }
        for (k, g) in r.girths.iter().enumerate() {
            let (b, d) = (half_breadth(HEIGHTS3[k]), half_depth(HEIGHTS3[k]));
            let want = super_length(b, d) / vestigium::ellipse_perimeter(b, d);
            assert!((g.fullness - want).abs() < 1e-3 && want > 1.04, "fullness {} against {want}", g.fullness);
            assert!((g.y - HEIGHTS3[k]).abs() < 1e-12);
        }
    }

    /// The superellipse trunk of the closed-form test.
    fn super_trunk(y: f64, t: f64) -> P2 {
        let r = super_rho(P, t);
        [half_breadth(y) * r * t.sin(), half_depth(y) * r * t.cos()]
    }

    #[test]
    fn a_level_at_or_above_the_armpit_or_at_or_below_the_crotch_is_refused() {
        // The arms end at 0.75: the armpit anchor is there, under the chest's level at 0.80.
        let low = standing_arms(144, 0.75, &super_trunk);
        match read(&low, 1.0, &HEIGHTS3) {
            Err(Unread::Outside { level: "chest", share, crotch, armpit }) => {
                assert!(share == HEIGHTS3[2] && (armpit - 0.75).abs() < 2e-3 && (crotch - 0.46).abs() < 2e-3, "{share} {crotch} {armpit}");
            }
            other => panic!("the chest at 0.80 over an armpit at 0.75 was not refused: {other:?}"),
        }
        // The same trunk with the arms to 0.85 is read at the same heights.
        let fig = standing(144, &super_trunk);
        assert!(read(&fig, 1.0, &HEIGHTS3).is_ok());
        // A level at the crotch (0.46) or under it is refused, by its name.
        for under in [0.45, 0.455] {
            assert!(matches!(read(&fig, 1.0, &[under, 0.62, 0.80]), Err(Unread::Outside { level: "buttock", .. })), "{under}");
        }
    }

    #[test]
    fn the_fit_s_armpit_and_crotch_are_the_trace_s_on_one_body() {
        // The fit refuses by the crotch and armpit it reads; the trace's anchors on the same body
        // give the same two numbers, to the bit (one rule: vestigium::crotch_and_armpit). The body
        // is the one where the anchor (by spans of x, under 0.73) and the second armpit (by the
        // loops, at 0.75) differ, so a fit that took the other rule would be seen.
        use super::super::vestigium::tests::{body_arms, breadth};
        let mut low = body_arms(&[], &|y, t| [breadth(y) * t.sin(), 0.10 * t.cos()]);
        for side in [-1.0, 1.0] {
            tube(&mut low, 0.40, 0.75, 36, 24, &|y, t| [side * (0.17 + 0.5 * (0.75 - y)) + 0.04 * t.sin(), 0.15 + 0.04 * t.cos()]);
        }
        let axis = super::super::sectio::BodyAxis { ankles: [0.08, 0.0], head: [0.93, 0.0], lean_deg: 0.0 };
        let a = vestigium::anchors(&low, 1.0, &axis).unwrap();
        assert!(a.armpit_loops.is_some_and(|l| l - a.armpit > 0.02), "the two rules must differ on this body: {a:?}");
        match read(&low, 1.0, &HEIGHTS3) {
            Err(Unread::Outside { crotch, armpit, .. }) => {
                assert!(crotch == a.crotch && armpit == a.armpit, "the fit: crotch {crotch}, armpit {armpit}; the trace: {a:?}");
            }
            other => panic!("the chest at 0.80 over an armpit under 0.73 was not refused: {other:?}"),
        }
    }

    #[test]
    fn the_tape_spans_a_hollow_as_a_tape_does() {
        // A box 0.30 by 0.20 with a notch 0.06 wide and 0.04 deep in its back: the tape is the
        // box's, the loop round is 0.08 longer.
        let corners: [P2; 8] = [[-0.15, -0.10], [-0.03, -0.10], [-0.03, -0.06], [0.03, -0.06], [0.03, -0.10], [0.15, -0.10], [0.15, 0.10], [-0.15, 0.10]];
        let fig = standing(8, &|_, t| corners[((t / std::f64::consts::TAU * 8.0).round() as usize) % 8]);
        let r = read(&fig, 1.0, &HEIGHTS3).unwrap();
        for k in [2, 5, 7] {
            assert!((r.values[k] - 1.0).abs() < 1e-9, "{}: the box's tape 1.0, not {}", MEASURES[k].0, r.values[k]);
        }
        assert!((r.values[0] - 0.30).abs() < 1e-9 && (r.values[1] - 0.20).abs() < 1e-9, "{:?}", r.values);
    }

    #[test]
    fn the_cost_is_nought_on_the_aim_and_the_sum_of_squared_shares_off_it() {
        let aim = survey(Sex::Male).unwrap().aim;
        assert_eq!(cost(&aim.values, &aim), 0.0);
        let mut v = aim.values;
        v[0] *= 1.01;
        v[5] *= 0.98;
        let c = cost(&v, &aim);
        assert!((c - (1e-4 + 4e-4)).abs() < 1e-12, "{c}");
    }

    #[test]
    fn the_survey_is_each_sex_s_own_means() {
        // The survey's report (ansur.rs, the_computed_rows_are_the_reports): stature 162.85 and
        // 175.62 cm, hip breadth 35.38 and 34.57 cm.
        for (sex, stature, hip) in [(Sex::Female, 1628.5, 353.8), (Sex::Male, 1756.2, 345.7)] {
            let s = survey(sex).unwrap();
            assert!((s.stature_mm - stature).abs() < 0.06, "{sex:?}: {}", s.stature_mm);
            assert!((s.aim.values[0] - hip / stature).abs() < 1e-4, "{sex:?}: {}", s.aim.values[0]);
            assert!(s.fullness[2].is_none() && s.fullness[0].is_some_and(|f| f > 1.0));
            // The heights in order up the body.
            assert!(s.aim.heights[0] < s.aim.heights[1] && s.aim.heights[1] < s.aim.heights[2], "{:?}", s.aim.heights);
        }
    }

    #[test]
    fn the_survey_s_fullnesses_and_heights_are_the_corpus_means_worked_by_hand() {
        // specula-corpus's means (ansur_data.rs, millimetres), women then men:
        //   stature 1628.47, 1756.21; buttock_height 833.742, 887.867;
        //   waist_height_omphalion 980.149, 1056.49; chest_height 1171.64, 1291.12;
        //   hip_breadth 353.837, 345.733; buttock_depth 232.927, 245.849;
        //   buttock_circumference 1021.25, 1019.52; waist_breadth 299.894, 326.437;
        //   waist_depth 213.031, 237.771; waist_circumference 860.905, 940.577;
        //   chest_breadth 269.33, 289.441; chest_depth 247.404, 253.847;
        //   chest_circumference 946.858, 1058.71.
        // A height is its mean over the stature (women's buttock 833.742 / 1628.47 = 0.511979).
        // A fullness is the girth over the perimeter of the ellipse of half the breadth and half
        // the depth, by Ramanujan's second formula pi (a + b) (1 + 3h / (10 + sqrt(4 - 3h))),
        // h = ((a - b) / (a + b))^2 (within a millionth of the perimeter at these shapes):
        // women's buttock a 176.9185, b 116.4635, h 0.042462, perimeter 931.497, fullness
        // 1021.25 / 931.497 = 1.096353; the waist from the waist's three, the chest's (arms in)
        // from chest_breadth, chest_depth and chest_circumference.
        let want = [
            (Sex::Female, [0.511979, 0.601883, 0.719473], [1.096353, 1.060897], 1.166011),
            (Sex::Male, [0.505559, 0.601574, 0.735174], [1.089359, 1.054770], 1.239256),
        ];
        for (sex, heights, full, arms_in) in want {
            let s = survey(sex).unwrap();
            for k in 0..3 {
                assert!((s.aim.heights[k] - heights[k]).abs() < 2e-6, "{sex:?} {}: {} against {}", LEVELS[k].0, s.aim.heights[k], heights[k]);
            }
            for k in 0..2 {
                let f = s.fullness[k].unwrap();
                assert!((f - full[k]).abs() < 2e-6, "{sex:?} {}: fullness {f} against {}", LEVELS[k].0, full[k]);
            }
            assert!(s.fullness[2].is_none());
            assert!((s.chest_fullness_arms_in - arms_in).abs() < 2e-6, "{sex:?}: chest (arms in) {} against {arms_in}", s.chest_fullness_arms_in);
        }
    }

    #[test]
    fn the_fullness_spans_a_hollow_as_the_tape_does() {
        // The notched box of the test above: the fullness is the box's tape (1.0) over the
        // perimeter of the ellipse of half-axes 0.15 and 0.10, not the loop's 1.08 over it.
        let corners: [P2; 8] = [[-0.15, -0.10], [-0.03, -0.10], [-0.03, -0.06], [0.03, -0.06], [0.03, -0.10], [0.15, -0.10], [0.15, 0.10], [-0.15, 0.10]];
        let fig = standing(8, &|_, t| corners[((t / std::f64::consts::TAU * 8.0).round() as usize) % 8]);
        let want = 1.0 / vestigium::ellipse_perimeter(0.15, 0.10);
        for g in read(&fig, 1.0, &HEIGHTS3).unwrap().girths {
            assert!((g.fullness - want).abs() < 1e-9, "fullness {} against {want}", g.fullness);
        }
    }

    #[test]
    fn a_fit_keeps_the_end_of_the_lower_cost() {
        let end = |cost: f64| Searched { start: vec![0.5], start_cost: 1.0, x: vec![cost], cost, sweeps: 1, evals: 1 };
        assert_eq!(kept(&[end(0.2), end(0.1)]), 1);
        assert_eq!(kept(&[end(0.1), end(0.2)]), 0);
        assert_eq!(kept(&[end(0.1), end(0.1)]), 0, "the first on a tie");
    }

    #[test]
    fn the_search_never_takes_a_move_that_raises_the_cost() {
        // The start is the least (nought), alone: every other point costs at least 0.5, and the
        // least along each slider lies elsewhere. No move is taken.
        let space = Space { names: vec!["muscle", "weight"], lo: vec![0.0, 0.0], hi: vec![1.0, 1.0] };
        let start = [0.5, 0.5];
        let mut f = |x: &[f64]| if x == start { 0.0 } else { 0.5 + (x[0] - 0.9).powi(2) + (x[1] - 0.1).powi(2) };
        let s = search(&mut f, &space, &start);
        assert_eq!((s.x.as_slice(), s.cost, s.start_cost), (&start[..], 0.0, 0.0), "{s:?}");
    }

    #[test]
    fn the_two_starts_differ_in_the_weight_alone() {
        for sex in Sex::BOTH {
            for run in [Run::A, Run::B, Run::C] {
                let sp = space(sex, run);
                let [a, b] = starts(&sp);
                assert_ne!(a, b, "{sex:?} {run:?}");
                let k = sp.names.iter().position(|n| *n == "weight").unwrap();
                assert_eq!((a[k], b[k]), (0.5, 0.8));
                assert!((0..a.len()).filter(|i| *i != k).all(|i| a[i] == b[i]), "{a:?} {b:?}");
            }
        }
    }

    #[test]
    fn the_back_stands_furthest_behind_where_the_figure_puts_it() {
        // A trunk whose back alone swells behind round 0.55 (a bell 0.03 deep and 0.03 wide):
        // its back is furthest behind there, and its loop deepest there.
        let fig = standing(144, &|y: f64, t: f64| {
            let back = if t.cos() < 0.0 { 0.03 * (-((y - 0.55) / 0.03).powi(2)).exp() } else { 0.0 };
            [0.12 * t.sin(), (0.09 + back) * t.cos()]
        });
        let a = vestigium::Anchors { crotch: 0.47, waist: 0.66, armpit: 0.85, edge: false, edge_waist: 0.66, placed: None, seat: None, seat_level: f64::NAN, seat_back: f64::NAN, armpit_loops: None };
        let (deep, behind) = back_levels(&fig, 1.0, &a).unwrap();
        assert!((behind - 0.55).abs() < 3e-3, "furthest behind at {behind}");
        assert!((deep - 0.55).abs() < 3e-3, "deepest at {deep}");
    }

    #[test]
    fn the_search_finds_a_coupled_least_in_more_than_one_sweep() {
        // A bowl tilted across both sliders: one sweep leaves x 0.05 from its least.
        let space = Space { names: vec!["muscle", "weight"], lo: vec![0.0, 0.0], hi: vec![1.0, 1.0] };
        let mut f = |x: &[f64]| {
            let (u, v) = (x[0] - 0.3, x[1] - 0.6);
            u * u + v * v + u * v
        };
        let s = search(&mut f, &space, &[0.5, 0.5]);
        assert!((s.x[0] - 0.3).abs() < 1e-3 && (s.x[1] - 0.6).abs() < 1e-3, "{s:?}");
        assert!(s.sweeps > 1 && s.sweeps < SWEEPS && s.cost < s.start_cost, "{s:?}");
        // Deterministic to the last digit.
        assert_eq!(search(&mut f, &space, &[0.5, 0.5]), s);
    }

    #[test]
    fn a_slider_never_leaves_its_range_and_age_never_goes_under_adult() {
        for sex in Sex::BOTH {
            for run in [Run::A, Run::B, Run::C] {
                let sp = space(sex, run);
                assert!(sp.lo.iter().zip(&sp.hi).all(|(l, h)| 0.0 <= *l && l < h && *h <= 1.0), "{sp:?}");
                assert_eq!(sp.names.len(), if sex == Sex::Female { 5 } else { 3 } + usize::from(run != Run::A));
                for st in starts(&sp) {
                    assert!(sliders_of(sex, &sp, &st).check().is_ok());
                }
            }
        }
        // A cost that wants a child's age and more than all the weight there is.
        let sp = space(Sex::Male, Run::B);
        let mut tried: Vec<Vec<f64>> = Vec::new();
        let mut f = |x: &[f64]| {
            tried.push(x.to_vec());
            (x[3] - 0.3).powi(2) + (x[1] - 1.4).powi(2) + (x[0] - 0.5).powi(2) + (x[2] - 0.5).powi(2)
        };
        let s = search(&mut f, &sp, &starts(&sp)[0]);
        assert_eq!(sp.names[3], "age");
        assert!((s.x[3] - mixtura::AGE_ADULT).abs() < 1e-5 && (s.x[1] - 1.0).abs() < 1e-5, "{s:?}");
        for x in &tried {
            assert!(x.iter().enumerate().all(|(i, v)| sp.lo[i] <= *v && *v <= sp.hi[i]), "{x:?} outside {sp:?}");
            assert!(sliders_of(Sex::Male, &sp, x).check().is_ok(), "{x:?}");
        }
    }

    #[test]
    fn the_command_line_takes_a_sex_and_a_run() {
        let ask = |v: &[&str]| parse(&mut crate::cli::Args::new(v.iter().map(|s| (*s).to_owned()).collect()));
        assert_eq!(ask(&[]).unwrap(), None);
        assert_eq!(ask(&["--fit-survey", "both"]).unwrap(), Some(Ask { sexes: vec![Sex::Male, Sex::Female], run: Run::A }));
        assert_eq!(ask(&["--fit-survey", "female", "--fit-run", "b"]).unwrap(), Some(Ask { sexes: vec![Sex::Female], run: Run::B }));
        assert!(ask(&["--fit-run", "b"]).is_err() && ask(&["--fit-survey", "x"]).is_err() && ask(&["--fit-survey", "male", "--fit-run", "d"]).is_err());
        // The board refuses anything else beside it.
        let board = |v: &[&str]| super::super::parse(crate::cli::Args::new(v.iter().map(|s| (*s).to_owned()).collect())).err().unwrap_or_default();
        assert!(board(&["--ref-mh", "x", "--fit-survey", "male", "--ours", "male", "--out", "o"]).contains("--fit-survey takes"));
        assert!(board(&["--fit-survey", "male", "--out", "o"]).contains("--fit-survey takes"));
        assert!(board(&["--ref-mh", "x", "--fit-survey", "male", "--out", "o"]).is_empty());
        // The board's levels, envelope and subdivision too: refused, not ignored.
        for extra in [["--from", "0.2"], ["--to", "0.8"], ["--within", "0.01"], ["--within-shape", "0.1"], ["--subdiv", "1"]] {
            let got = board(&["--ref-mh", "x", "--fit-survey", "male", "--out", "o", extra[0], extra[1]]);
            assert!(got.contains("--fit-survey takes"), "{extra:?}: {got:?}");
        }
    }

    #[test]
    fn the_sliders_are_written_as_sliders_reads_them() {
        let sp = space(Sex::Female, Run::C);
        let s = sliders_of(Sex::Female, &sp, &[0.123456789, 0.7, 0.4, 0.9, 0.1, 0.65]);
        let j = crate::fictio::parse_json(&sliders_json(&s), "sliders").unwrap();
        assert_eq!(Sliders::from_json(&j).unwrap(), s);
    }

    /// On the real files: the maker's figure is the one `--ref-mh --sliders` brings, to the bit.
    #[test]
    fn the_maker_makes_the_board_s_own_figure() {
        let Some(dir) = crate::fictio::verum::raw_dir("the_maker_makes_the_board_s_own_figure") else { return };
        let s = Sliders::inline("gender=0,age=0.6,muscle=0.3,weight=0.7,proportions=0.2,cupsize=0.8").unwrap();
        let ask = super::super::fictum::Ask { dir: dir.clone(), bodies: vec![("mh".to_owned(), s.clone())] };
        let (_, made) = super::super::fictum::make(&ask).unwrap();
        let mut m = Maker::new(Raw::open(&dir).unwrap()).unwrap();
        // Twice: the second from the targets kept.
        for _ in 0..2 {
            let b = m.figure(&s).unwrap();
            assert_eq!(b.fig.positions, made[0].model.brought.fig.positions);
            assert_eq!(b.fig.tris, made[0].model.brought.fig.tris);
            assert_eq!(b.stature, made[0].model.brought.stature);
        }
    }

    /// On the real files: a body made at known sliders and read at the survey's heights is found
    /// again by the search from 0.5, to its measures within 0.1 per cent, the same twice.
    #[test]
    fn a_made_body_s_measures_are_found_again() {
        let Some(dir) = crate::fictio::verum::raw_dir("a_made_body_s_measures_are_found_again") else { return };
        let mut m = Maker::new(Raw::open(&dir).unwrap()).unwrap();
        let heights = survey(Sex::Male).unwrap().aim.heights;
        let sp = space(Sex::Male, Run::A);
        let (_, made) = m.read(&sliders_of(Sex::Male, &sp, &[0.7, 0.62, 0.4]), &heights).unwrap();
        let aim = Aim { heights, values: made.values };
        let mut once = || {
            let mut f = |x: &[f64]| m.read(&sliders_of(Sex::Male, &sp, x), &heights).map_or(f64::INFINITY, |(_, r)| cost(&r.values, &aim));
            search(&mut f, &sp, &starts(&sp)[0])
        };
        let s = once();
        let again = once();
        assert_eq!(again, s, "the same sliders to the last digit");
        let (_, got) = m.read(&sliders_of(Sex::Male, &sp, &s.x), &heights).unwrap();
        for (k, (name, _, _)) in MEASURES.iter().enumerate() {
            assert!(((got.values[k] - aim.values[k]) / aim.values[k]).abs() < 1e-3, "{name}: {} against {} ({s:?})", got.values[k], aim.values[k]);
        }
    }
}
