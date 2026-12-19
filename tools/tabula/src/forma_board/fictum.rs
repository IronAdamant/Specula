//! A MakeHuman reference body made from slider numbers (`--ref-mh FOLDER --sliders FILE.json`,
//! or `--sliders gender=1,age=0.55,...`) brought onto the board as a reference: metres, grounded
//! and brought as a GLB reference is ([`super::bring`]), the body group's triangles only. Beside
//! it in `--out`: its joints (the default rig placed by `crate::fictio::articuli`) and each
//! vertex's MakeHuman index and vertex groups, moved as the figure was.
//!
//! The folder comes from the command line and is never written into a file: the tables name it by
//! its last part only.

use std::path::{Path, PathBuf};

use crate::fictio::articuli::{self, Placed};
use crate::fictio::crudum::Raw;
use crate::fictio::mixtura::Sliders;
use crate::fictio::taeniae::{self, Tape};

use super::{bring, pictura, sectio::Figure, write_text, Model};

/// What the delivery's check bodies do not reach (its four: gender 0 and 1, age 0.5 to 0.65,
/// muscle up to 0.5, proportions 0.5 only): said wherever a made body is described.
pub(super) const UNCHECKED_BLENDS: &str = "proportions, muscle above 0.5, cup below 0.5, firmness above 0.5, gender between 0 and 1 and age above 0.65 follow the delivery's rule text and are not checked against a body MakeHuman made";

/// The largest sliders file read.
const MAX_SLIDERS_FILE: u64 = 1 << 20;

/// What the command line asked for: the folder and one body a `--sliders`.
pub struct Ask {
    pub dir: PathBuf,
    /// A name fit for a file's, and its sliders.
    pub bodies: Vec<(String, Sliders)>,
}

impl Ask {
    /// The words for the trace's command line: the folder by its last part only.
    pub fn command(&self) -> String {
        let folder = self.dir.file_name().map_or_else(|| "FOLDER".to_owned(), |s| s.to_string_lossy().into_owned());
        let mut out = format!("--ref-mh {folder}");
        for (name, _) in &self.bodies {
            out.push_str(&format!(" --sliders {name}"));
        }
        out
    }
}

/// Takes `--ref-mh` and `--sliders` out of the arguments: `None` when neither is given.
pub fn parse(args: &mut crate::cli::Args, max: usize, sliders_optional: bool) -> Result<Option<Ask>, String> {
    let dir = args.value("--ref-mh")?;
    let sliders = args.values("--sliders")?;
    let Some(dir) = dir else {
        return if sliders.is_empty() { Ok(None) } else { Err("--sliders is for --ref-mh FOLDER".to_owned()) };
    };
    if sliders.is_empty() && !sliders_optional {
        return Err("--ref-mh FOLDER needs at least one --sliders (a JSON file, or gender=..,age=..,muscle=..,weight=..)".to_owned());
    }
    if sliders.len() > max {
        return Err(format!("--sliders is given {} times; at most {max}", sliders.len()));
    }
    let mut bodies: Vec<(String, Sliders)> = Vec::new();
    for (i, v) in sliders.iter().enumerate() {
        let (name, s) = if v.to_ascii_lowercase().ends_with(".json") {
            let path = Path::new(v);
            let text = crate::fictio::read_text_capped(path, MAX_SLIDERS_FILE)?;
            let s = Sliders::from_json(&crate::fictio::parse_json(&text, "sliders")?)?;
            (format!("mh-{}", super::file_name_of(path)), s)
        } else {
            (if sliders.len() == 1 { "mh".to_owned() } else { format!("mh-{}", i + 1) }, Sliders::inline(v)?)
        };
        if bodies.iter().any(|(n, _)| *n == name) {
            return Err(format!("two --sliders are named {name:?}: each needs a name of its own"));
        }
        bodies.push((name, s));
    }
    Ok(Some(Ask { dir: PathBuf::from(dir), bodies }))
}

/// A reference body made, on the board, and what is kept beside it.
pub struct Made {
    pub model: Model,
    /// Its bones, in the board's frame (metres, as brought).
    pub joints: Vec<Placed>,
    /// Each figure vertex's MakeHuman index.
    pub index: Vec<u32>,
    /// The body in MakeHuman's frame (decimetres, not grounded), every vertex, helpers too.
    pub positions_mh: Vec<[f64; 3]>,
    /// The sliders it was made from.
    pub sliders: Sliders,
}

/// The bodies asked for, made and brought.
pub fn make(ask: &Ask) -> Result<(Raw, Vec<Made>), String> {
    let raw = Raw::open(&ask.dir)?;
    let rig = articuli::open(&raw)?;
    let tris = raw.body_triangles()?;
    let mut out = Vec::new();
    for (name, s) in &ask.bodies {
        let body = raw.build(s).map_err(|e| format!("{name}: {e}"))?;
        // The body group's vertices, as the figure's, in order; a triangle's corners renumbered.
        let mut index: Vec<u32> = tris.iter().flatten().copied().collect();
        index.sort_unstable();
        index.dedup();
        let mut at = vec![u32::MAX; body.positions.len()];
        for (k, &v) in index.iter().enumerate() {
            at[v as usize] = k as u32;
        }
        let fig = Figure {
            positions: index.iter().map(|&v| body.positions[v as usize].map(|c| c * 0.1)).collect(),
            tris: tris.iter().map(|t| t.map(|v| at[v as usize])).collect(),
        };
        let first = fig.positions[0];
        let brought = bring(fig, None, None, false).map_err(|e| format!("{name}: {e}"))?;
        // `bring` only moves this figure (it stands up, facing +Z): the same move for every
        // vertex, which is what carries the joints; a turn would be refused here.
        let moved = [0, 1, 2].map(|k| brought.fig.positions[0][k] - first[k]);
        for (k, &v) in index.iter().enumerate() {
            let p = body.positions[v as usize];
            let q = brought.fig.positions[k];
            if (0..3).any(|c| (p[c] * 0.1 + moved[c] - q[c]).abs() > 1e-9) {
                return Err(format!("{name}: the figure was turned as it was brought; its joints would not follow ({})", brought.short()));
            }
        }
        let joints = articuli::place_all(&rig, &body.positions)
            .into_iter()
            .map(|p| Placed { head: [0, 1, 2].map(|k| p.head[k] * 0.1 + moved[k]), tail: [0, 1, 2].map(|k| p.tail[k] * 0.1 + moved[k]), ..p })
            .collect();
        let clay = pictura::clay(&brought.fig);
        let about = format!(
            "MakeHuman reference {name}, made from sliders ({}): {} targets; the body group only ({} triangles, {} vertices, no helper geometry); MakeHuman's frame in metres moved by ({:.6}, {:.6}, {:.6}) m to the board's; {UNCHECKED_BLENDS}",
            s.line(),
            body.stack.len(),
            brought.fig.tris.len(),
            brought.fig.positions.len(),
            moved[0],
            moved[1],
            moved[2]
        );
        let model = Model { label: format!("ref {name}"), about, brought, clay, meshes: Vec::new(), joints: None, sex: None, name: name.clone() };
        out.push(Made { model, joints, index, positions_mh: body.positions, sliders: s.clone() });
    }
    Ok((raw, out))
}

/// Writes `NAME-joints.tsv` and `NAME-vertices.tsv` beside the board's files.
pub fn write_beside(raw: &Raw, m: &Made, out: &Path, written: &mut Vec<PathBuf>) -> Result<(), String> {
    let name = &m.model.name;
    let mut t = String::from("# The default rig's bones placed on this body (head and tail: metres, the board's frame).\nbone\tparent\thead_x\thead_y\thead_z\ttail_x\ttail_y\ttail_z\trule\n");
    for j in &m.joints {
        t.push_str(&format!(
            "{}\t{}\t{:.6}\t{:.6}\t{:.6}\t{:.6}\t{:.6}\t{:.6}\t{}\n",
            j.name, j.parent, j.head[0], j.head[1], j.head[2], j.tail[0], j.tail[1], j.tail[2], j.rule
        ));
    }
    write_text(out.join(format!("{name}-joints.tsv")), &t, written)?;
    // Each figure vertex: its MakeHuman index, where it is, and its vertex groups.
    let mut groups: Vec<Vec<&str>> = vec![Vec::new(); m.positions_mh.len()];
    for (g, verts) in &raw.groups {
        for &v in verts {
            groups[v as usize].push(g.as_str());
        }
    }
    let mut t = String::from("# Each vertex of the figure (in its order): MakeHuman's index, where it is (metres, the board's frame), its vertex groups.\nvertex\tmh_index\tx\ty\tz\tgroups\n");
    for (k, &v) in m.index.iter().enumerate() {
        let p = m.model.brought.fig.positions[k];
        t.push_str(&format!("{k}\t{v}\t{:.6}\t{:.6}\t{:.6}\t{}\n", p[0], p[1], p[2], groups[v as usize].join(",")));
    }
    write_text(out.join(format!("{name}-vertices.tsv")), &t, written)?;
    Ok(())
}

/// The tapes of the folder, for `--tapes`.
pub fn tapes(raw: &Raw) -> Result<Vec<Tape>, String> {
    Ok(taeniae::open(&raw.dir, raw.base.positions.len())?)
}

/// The board's part for `--ref-mh`: the bodies made and put after the GLB references, their
/// joints and vertices written beside them, and the tapes when asked. Answers the references
/// for the boards (none when only `--tapes` was asked of several bodies) and the files written.
pub(super) fn run(req: &super::Request, ours: Option<&Model>, mut refs: Vec<Model>) -> Result<(Vec<Model>, Vec<PathBuf>), String> {
    let Some(ask) = &req.mh else { return Ok((refs, Vec::new())) };
    let mut written = Vec::new();
    let (raw, made) = make(ask)?;
    for m in &made {
        write_beside(&raw, m, &req.out, &mut written)?;
    }
    if req.tapes {
        let text = tapes_table(&raw, &made)?;
        print!("{text}");
        write_text(req.out.join("tapes.tsv"), &text, &mut written)?;
    }
    refs.extend(made.into_iter().map(|m| m.model));
    let only_tapes = req.tapes && ours.is_none() && refs.len() > 1 && req.how.turning.is_none() && req.how.profile.is_none();
    Ok((if only_tapes { Vec::new() } else { refs }, written))
}

/// Which of MakeHuman's tapes has a partner of the same name among the engine's own measures of
/// a body of ours (`Homo::forma_marks`, measured on its mesh by `homo::measure`): the tape's key,
/// the mark's name, and what differs in how the two are taken.
pub const PAIRS: [(&str, &str, &str); 9] = [
    ("ME-Neck Circ", "neck girth", "ours level at mid-neck below the chin; MakeHuman's loop runs round the neck's base, slanting"),
    ("ME-UArm Circ", "upper-arm girth", "the survey's is the biceps flexed; MakeHuman's list does not close its loop"),
    ("ME-LArm Circ", "wrist girth", ""),
    ("ME-Torso BustCirc", "chest girth", "ours level at the survey's chest height; MakeHuman's list runs over the bust and does not close"),
    ("ME-Torso WaistCirc", "waist girth", "ours level at the navel (omphalion)"),
    ("ME-Hips Circ", "hip girth", "ours level at buttock height"),
    ("ME-ULeg Circ", "thigh girth", ""),
    ("ME-LLeg Circ", "calf girth", ""),
    ("ME-Ankle Circ", "ankle girth", ""),
];

/// The tapes with no partner, and why.
pub const UNPAIRED: [(&str, &str); 11] = [
    ("ME-Neck Height", "the engine has no neck-height measure"),
    ("ME-UArm Length", "the engine measures the whole arm (shoulder joint to fingertip), not the upper arm alone"),
    ("ME-LArm Length", "the engine has no forearm-length measure"),
    ("ME-Torso ShoulderDist", "MakeHuman's is a vertex to vertex run on one side; the engine's shoulder breadth is bideltoid, across both"),
    ("ME-Torso ChestDist", "the engine has no front-chest distance"),
    ("ME-Torso UBustCirc", "the engine has no band (under-bust) girth"),
    ("ME-Torso NapeWaist", "the engine has no nape-to-waist length"),
    ("ME-Torso WaistHip", "the engine has no waist-to-hip length"),
    ("ME-Knee Circ", "the engine's \"knee girth (lower thigh)\" is taken above the knee, not round it"),
    ("ME-ULeg Height", "the engine has no thigh-height measure"),
    ("ME-LLeg Height", "the engine has no lower-leg-height measure"),
];

/// One of the engine's measures: its name, what the mesh gives and what the survey wants, metres.
pub(super) type OursMark = (&'static str, f32, f32);

/// The engine's measures on its typical body of `sex` (subdivision 1, the body without eyes): each
/// mark's name, what was measured and what the survey wants, metres.
pub(super) fn ours_measured(sex: specula_corpus::Sex) -> Result<Vec<OursMark>, String> {
    use specula_model::homo::{self, forma, Homo};
    let man = Homo::new(&specula_corpus::Body::typical(sex), &homo::SHAPING);
    let built = forma::build(&man, 1).map_err(|e| format!("our body: {e}"))?;
    let surface = homo::Surface { positions: built.body.positions.clone(), tris: built.body.tris.clone() };
    Ok(homo::measure(&man.forma_marks(&built.head_landmarks), &surface, None).into_iter().map(|m| (m.mark.what, m.got, m.mark.want)).collect())
}

/// MakeHuman's tapes on each body made, centimetres, as MakeHuman's ruler measures them (on the
/// body as made, in decimetres: a tape does not change with grounding), and beside each paired
/// tape the engine's measure of that name on our typical body of the nearer sex (gender 0.5 and
/// up: male).
fn tapes_table(raw: &Raw, made: &[Made]) -> Result<String, String> {
    use specula_corpus::Sex;
    let tapes = tapes(raw)?;
    let male = |m: &Made| m.sliders.gender >= 0.5;
    let sexes: Vec<Sex> = [(made.iter().any(male), Sex::Male), (made.iter().any(|m| !male(m)), Sex::Female)].into_iter().filter(|p| p.0).map(|p| p.1).collect();
    let ours: Vec<(Sex, Vec<OursMark>)> = sexes.iter().map(|&s| ours_measured(s).map(|m| (s, m))).collect::<Result<_, _>>()?;
    let mut t = String::from(
        "# MakeHuman's tapes (measure/modelling.json): the sum of the straight runs from each listed vertex to the next, centimetres, on each body made.\n\
         # Beside a paired tape, the engine's measure of the same name on our typical body (homo::forma, subdivision 1): what the mesh gives and what the survey wants. A different body: the columns are put beside each other, not compared.\n\
         key\tname\tshape\tvertices",
    );
    for m in made {
        t.push_str(&format!("\t{}_cm", m.model.name));
    }
    t.push_str("\tengine_measure");
    for (s, _) in &ours {
        t.push_str(&format!("\tours_{0}_mesh_cm\tours_{0}_survey_cm", s.name()));
    }
    t.push_str("\tnote\n");
    for tape in &tapes {
        t.push_str(&format!("{}\t{}\t{}\t{}", tape.key, tape.name, if tape.closed() { "loop" } else { "path" }, tape.vertices.len()));
        for m in made {
            t.push_str(&format!("\t{:.2}", tape.length(&m.positions_mh) * 10.0));
        }
        let pair = PAIRS.iter().find(|p| p.0 == tape.key);
        match pair {
            Some((_, what, note)) => {
                t.push_str(&format!("\t{what}"));
                for (_, list) in &ours {
                    match list.iter().find(|m| m.0 == *what) {
                        Some(&(_, got, want)) => t.push_str(&format!("\t{:.2}\t{:.2}", got * 100.0, want * 100.0)),
                        None => t.push_str("\t-\t-"),
                    }
                }
                t.push_str(&format!("\t{note}\n"));
            }
            None => {
                t.push_str("\t-");
                for _ in &ours {
                    t.push_str("\t-\t-");
                }
                let why = UNPAIRED.iter().find(|u| u.0 == tape.key).map_or("not in the engine's list of pairs", |u| u.1);
                t.push_str(&format!("\tno partner: {why}\n"));
            }
        }
    }
    Ok(t)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::Args;

    fn ask(v: &[&str]) -> Result<Option<Ask>, String> {
        let mut a = Args::new(v.iter().map(|s| (*s).to_owned()).collect());
        parse(&mut a, 6, false)
    }

    #[test]
    fn the_command_line_pairs_the_folder_and_its_sliders() {
        assert!(ask(&[]).unwrap().is_none());
        assert!(ask(&["--sliders", "age=0.6"]).err().unwrap().contains("--ref-mh"));
        assert!(ask(&["--ref-mh", "x"]).err().unwrap().contains("--sliders"));
        let a = ask(&["--ref-mh", "some/where/raw", "--sliders", "gender=1,age=0.6", "--sliders", "gender=0,age=0.7"]).unwrap().unwrap();
        assert_eq!(a.bodies.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(), ["mh-1", "mh-2"]);
        // The folder by its last part only.
        assert_eq!(a.command(), "--ref-mh raw --sliders mh-1 --sliders mh-2");
        assert!(ask(&["--ref-mh", "x", "--sliders", "age=0.4"]).err().unwrap().contains("age_under_adult"));
        let seven: Vec<&str> = ["--ref-mh", "x"].into_iter().chain(std::iter::repeat_n(["--sliders", "age=0.6"], 7).flatten()).collect();
        assert!(ask(&seven).err().unwrap().contains("at most 6"));
        // The board refuses --tapes and --sliders without --ref-mh.
        let board = |v: &[&str]| super::super::parse(Args::new(v.iter().map(|s| (*s).to_owned()).collect())).err().unwrap_or_default();
        assert!(board(&["--ours", "male", "--tapes", "--out", "o"]).contains("--tapes"));
        assert!(board(&["--ours", "male", "--trace", "--out", "o"]).contains("at least one --ref"));
    }

    /// On the real files: the figure is the body group, at MakeHuman's indices, its lowest point on
    /// the floor, and the joints moved with it.
    #[test]
    fn a_made_reference_is_the_body_group_with_its_joints() {
        let Some(dir) = crate::fictio::verum::raw_dir("a_made_reference_is_the_body_group_with_its_joints") else { return };
        let a = Ask { dir, bodies: vec![("mh".to_owned(), Sliders::inline("gender=1,age=0.55,caucasian=0.8,african=0.1,asian=0.1").unwrap())] };
        let (raw, made) = make(&a).unwrap();
        let m = &made[0];
        assert_eq!(m.index, (0..13_380).collect::<Vec<u32>>());
        let fig = &m.model.brought.fig;
        assert_eq!((fig.positions.len(), fig.tris.len()), (13_380, 26_756));
        let lowest = fig.positions.iter().map(|p| p[1]).fold(f64::MAX, f64::min);
        assert_eq!(lowest, 0.0);
        // The root's head, placed on the body as made and moved as vertex 0 was.
        let rig = articuli::open(&raw).unwrap();
        let root = rig.iter().position(|b| b.name == "root").unwrap();
        let unmoved = articuli::place_all(&rig, &m.positions_mh)[root].head;
        let shift = [0, 1, 2].map(|k| fig.positions[0][k] - m.positions_mh[0][k] * 0.1);
        let want = [0, 1, 2].map(|k| unmoved[k] * 0.1 + shift[k]);
        let got = m.joints.iter().find(|j| j.name == "root").unwrap().head;
        assert!((0..3).all(|k| (got[k] - want[k]).abs() < 1e-12), "{got:?} against {want:?}");
        // The same body's JOINTS.csv root, grounded the same way (the average man's), to 0.1 mm.
        if let Some(rows) = crate::fictio::verum::joints_csv(&a.dir, "mpfb-m01-average") {
            let (_, head, _) = rows.iter().find(|r| r.0 == "root").unwrap();
            assert!((got[1] - head[1]).abs() < 1e-4, "root height {} against {}", got[1], head[1]);
        }
    }
}

#[cfg(test)]
mod pairs {
    use super::*;

    /// Every paired name is one of the engine's own measures, and no tape is both paired and not.
    #[test]
    fn each_pair_names_an_engine_measure() {
        use specula_model::homo::{self, Homo};
        for sex in [specula_corpus::Sex::Male, specula_corpus::Sex::Female] {
            let marks = Homo::new(&specula_corpus::Body::typical(sex), &homo::SHAPING).marks();
            for (_, what, _) in PAIRS {
                assert!(marks.iter().any(|m| m.what == what), "{what} is not a mark of ours");
            }
        }
        for (key, _, _) in PAIRS {
            assert!(!UNPAIRED.iter().any(|u| u.0 == key), "{key} is both");
        }
    }

    /// On the real files: each of MakeHuman's twenty tapes is paired or named with its reason.
    #[test]
    fn every_tape_is_paired_or_said_unpaired() {
        let Some(dir) = crate::fictio::verum::raw_dir("every_tape_is_paired_or_said_unpaired") else { return };
        let raw = Raw::open(&dir).unwrap();
        let tapes = tapes(&raw).unwrap();
        assert_eq!(tapes.len(), PAIRS.len() + UNPAIRED.len());
        for t in &tapes {
            assert!(PAIRS.iter().any(|p| p.0 == t.key) || UNPAIRED.iter().any(|u| u.0 == t.key), "{} is neither paired nor said unpaired", t.key);
        }
    }
}
