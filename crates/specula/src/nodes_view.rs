//! `sight_nodes`: a person recipe's named nodes and their links **as numbers**
//! (docs/design/NERVUS.md, "The mesh tied to the field", section 3, the nodes view's numbers side).
//! The drawing (dots, links and labels over clay) is another slice's: it reads exactly what this
//! answers, and draws a node at the pixel given here.
//!
//! - **Nodes** are `specula_model::nervus::vinculum::of_homo`'s, at [`vinculum::BANDS`], for the
//!   person a recipe's part makes (`{"op": "homo"}` as the part's own shape, resolved as a build
//!   resolves it: `specula_model::recipe::persons`). Each is listed with its name, kind, bone,
//!   station and ray, what was asked, its twin, and either its point (each coordinate a reading
//!   with its bound) or why it was not placed, as a code with its numbers (never words to parse).
//! - **Links come from data, never by eye:** `bone` (a bone's head joint to its tail joint),
//!   `parent` (a bone's head joint to its parent's tail joint, where the two points differ) and
//!   `ring` (rays `k` and `k + 1` of one station, both placed; the ring is closed only when every
//!   ray of the station is placed). Only placed nodes are linked. A link's length is read from its
//!   ends' points and is within `bound` of the length between the true points: each true point
//!   lies within its coordinates' bounds `e_p`, `e_q`, so the true difference is the read one
//!   moved by at most `e_p + e_q` per coordinate, and by the triangle inequality the length moves
//!   by at most `|e_p + e_q|`; the length's own rounding (`8 ε` of it) is added and the sum
//!   rounded up. An end whose bound is an estimate gives the link no bound (`null`).
//! - **Rest pose only** (section 3, (a)): a recipe is read at rest; a recipe that binds a skin
//!   (`rig`) or a person part moved in the model (`ops`, or a placing field) is refused by name,
//!   so the nodes' frame is the model's.
//! - **A camera** (optional): `sight_frame`'s own arguments (`eye`, `target`, `fov_y_deg`,
//!   `ortho {height_m}`, `width`, `height`), in the model's frame, as a model entity at the origin
//!   unturned and unscaled sees it; with a picture, in the world's (the entity's transform applies
//!   to the nodes; the answer's `view.frame` says which). Each shown node gets its pixel from
//!   [`crate::sight_overlay::Painter::project`] on [`Camera::view_proj`], the overlay's own
//!   projection (no second one is written), and its depth along the view.
//! - **Bounds** (AGENTS rule 15; section 3's ceilings): at most [`MAX_NODES`] nodes and
//!   [`MAX_LINKS`] links an answer, the rest counted and named by bone; filters by kind, bone and
//!   name prefix; concise by default (the concise answer at its defaults is under
//!   [`CONCISE_BYTES`], held by a test). The placement (about 9,000 field readings) runs on the
//!   caller's thread, with the procgen tools' recipe folder and their slots, never the engine's.

//!
//! **The picture** (section 3; `picture: {entity, form}` with a camera): the same call takes a
//! `sight_frame` of a model entity built from the recipe, in a form view (`clay` by default), with
//! the nodes overlay on top. The nodes are placed here, on the caller's thread; the engine thread
//! only projects at most [`MAX_NODES`] points and paints them ([`paint_on`]), with the entity's own
//! world matrix (`Entity::model`) applied to the nodes. What it drew goes into the frame record
//! ([`crate::sight::FrameRecord::nodes`]) and the packet's `overlays.nodes`; the answer is then
//! [`answer`]'s own at the very view the engine drew with, each node marked drawn or why not, and
//! a check that every dot sits at its node's answer pixel (`one_source`).
//! - **Drawn:** each shown, placed node in the frame a dot ([`DOT_RADIUS`] px over a dark rim
//!   [`RIM`] px wider; colour by kind: [`JOINT`], [`STATION`], [`PLACE`], [`LANDMARK`]); each shown
//!   link whose two ends are drawn a line ([`BONE`] 2.5 px, [`PARENT`] 1.5 px, [`RING`] 1.5 px);
//!   the first [`MAX_LABELS`] dots in the answer's order labelled `"i name"` (the others are dots
//!   whose number `i` is in the list). Not drawn, and listed with why: a node not placed, behind
//!   the camera, or off the frame; a link with an end not drawn.
//! - **Hidden is owed:** section 3 (b) asks for a depth-buffer test with a stated tolerance, read
//!   back off the engine thread (d). Not built: the overlay is drawn on top of everything (an
//!   x-ray, as every overlay) and every drawn node says `hidden: "unknown"`.
//! - **At rest only:** an entity playing an animation is refused (`posed`), as is one whose model
//!   is another recipe or other parameters than the call's.

use crate::response::Format;
use crate::sight::{Camera, Projection};
use crate::sight_overlay::Painter;
use crate::tools::check_keys;
use specula_core::math::{Mat4, Vec3};
use std::sync::Arc;
use specula_core::numerus::{up, Measured};
use specula_core::Json;
use specula_model::nervus::vinculum::{self, Asked, Bad, Flag, Got, Kind, Miss, Nodes, ParentMiss, Placed, Twin, Why};
use specula_model::recipe::{NotBuilt, PersonPart, Persons};
use specula_protocol::{ToolDef, ToolOutput};
use std::collections::BTreeMap;

/// Most nodes one answer lists (section 3).
pub const MAX_NODES: usize = 256;
/// Most links one answer lists (section 3).
pub const MAX_LINKS: usize = 512;
/// Labels the drawing may write (section 3): the drawing's ceiling, said here so the two agree.
pub const MAX_LABELS: usize = 64;
/// Nodes and links shown by default, concise.
pub const CONCISE_DEFAULT: (usize, usize) = (48, 72);
/// What the concise answer at its defaults stays under, bytes (section 3: "under 16 KB"; held by a test).
#[cfg(test)]
pub const CONCISE_BYTES: usize = 16 * 1024;
/// The stated ceiling of one answer's text, bytes (review 5's M3), under the engine's own
/// (262,144: TOOLS.md) with a quarter to spare. An answer that would pass it is cut from the end
/// (nodes and links alike, by the share over) before anything is drawn ([`fit`]), and its `cut`
/// says so, with the ceiling and what was asked; a filter (kinds, bone, prefix) reaches the rest.
pub const ANSWER_BYTES: usize = 192 * 1024;
/// What a picture adds to the numbers' answer, held as at most: the whole (the record's summary
/// and `one_source`), and each shown node (its marks, a pixel the drawn view may give where the
/// model's frame had none) and link (a `lines_differ` pair, its `pixels`).
const PICTURE_FIXED: usize = 16 * 1024;
const PICTURE_PER_NODE: usize = 128;
const PICTURE_PER_LINK: usize = 32;
/// A bound is written at least this, metres (rounded up: sound), and null past [`MOST_BOUND`].
pub const LEAST_BOUND: f64 = 1.0e-9;
pub const MOST_BOUND: f64 = 1.0e9;
/// The longest bone name or part name argument.
pub const MAX_WORD: usize = 64;
/// The longest recipe path.
pub const MAX_PATH: usize = 256;

/// What a call asks.
#[derive(Clone, Debug)]
pub struct Ask {
    pub recipe: String,
    /// The recipe's parameter values, sorted by name, checked as `model_build`'s are.
    pub params: Vec<(String, f64)>,
    /// The seed the person is resolved at, as `model_build`'s (`None`: the recipe's own).
    pub seed: Option<u64>,
    pub part: Option<String>,
    pub kinds: Option<Vec<Kind>>,
    pub bone: Option<String>,
    pub prefix: Option<String>,
    pub max_nodes: usize,
    pub max_links: usize,
    pub format: Format,
    pub view: Option<View>,
    pub picture: Option<Picture>,
    /// Set by [`fit`] where the answer was cut to its ceiling: (the ceiling, bytes; the
    /// `max_nodes` and `max_links` asked).
    pub trimmed: Option<(usize, usize, usize)>,
}

/// The picture asked with the numbers: a model entity's path and the form view to draw it in.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub entity: String,
    pub form: String,
}

/// The form views a picture may be drawn in (`sight_frame`'s `form`).
pub const FORMS: [&str; 4] = ["clay", "normals", "curvature", "stripes"];

/// A camera and the image it is for. `model` takes the nodes' frame (the model's) to the world:
/// the identity for numbers alone, the entity's world matrix for a picture.
#[derive(Clone, Copy, Debug)]
pub struct View {
    pub camera: Camera,
    pub width: u32,
    pub height: u32,
    pub model: Mat4,
}

const KEYS: &[&str] = &[
    "recipe", "params", "seed", "part", "kinds", "bone", "prefix", "max_nodes", "max_links", "response_format", "eye", "target", "fov_y_deg", "ortho", "width", "height", "picture",
];

/// Every kind of node, in the words [`kind_word`] gives and [`kind_of`] reads.
const KINDS: [Kind; 5] = [Kind::Joint, Kind::Station, Kind::Place, Kind::Landmark, Kind::Extreme];

fn kind_of(word: &str) -> Option<Kind> {
    KINDS.into_iter().find(|&k| kind_word(k) == word)
}

fn kind_word(k: Kind) -> &'static str {
    match k {
        Kind::Joint => "joint",
        Kind::Station => "station",
        Kind::Place => "place",
        Kind::Landmark => "landmark",
        Kind::Extreme => "extreme",
    }
}

fn word(args: &Json, key: &str, max: usize) -> Result<Option<String>, String> {
    match args.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(Json::Str(s)) if !s.is_empty() && s.len() <= max => Ok(Some(s.clone())),
        Some(Json::Str(s)) => Err(format!("'{key}' is {} bytes: 1 to {max}", s.len())),
        Some(_) => Err(format!("'{key}' must be a string")),
    }
}

fn count(args: &Json, key: &str, default: usize, most: usize) -> Result<usize, String> {
    match args.get(key) {
        None | Some(Json::Null) => Ok(default),
        Some(v) => match v.as_u64() {
            Some(n) if n as usize <= most => Ok(n as usize),
            _ => Err(format!("'{key}' must be a whole number from 0 to {most}")),
        },
    }
}

fn size(args: &Json, key: &str, default: u32) -> Result<u32, String> {
    match args.get(key) {
        None | Some(Json::Null) => Ok(default),
        Some(v) => match v.as_u64() {
            Some(n) if (64..=2048).contains(&n) => Ok(n as u32),
            _ => Err(format!("'{key}' must be a whole number from 64 to 2048")),
        },
    }
}

impl Ask {
    /// The arguments, checked before anything is read.
    pub fn parse(args: &Json) -> Result<Ask, String> {
        check_keys(args, "sight_nodes", &[KEYS])?;
        let recipe = word(args, "recipe", MAX_PATH)?.ok_or("'recipe' is required: a person recipe under the assets root (e.g. recipes/person.json)")?;
        // (Checked as `model_build`'s are, before the recipe file is read.)
        let params = crate::tools::params_arg(args)?.unwrap_or_default();
        let seed = crate::tools::int_arg(args, "seed", 0, crate::world::MAX_MODEL_SEED)?;
        crate::world::ModelSpec { recipe: recipe.clone(), params: params.clone(), seed }.check().map_err(|e| e.message)?;
        let part = word(args, "part", MAX_WORD)?;
        let kinds = match args.get("kinds") {
            None | Some(Json::Null) => None,
            Some(v) => {
                let list = v.as_array().ok_or("'kinds' must be a list of joint, station, place, landmark, extreme")?;
                if list.is_empty() || list.len() > KINDS.len() {
                    return Err("'kinds' lists 1 to 5 of joint, station, place, landmark, extreme".into());
                }
                let mut out = Vec::new();
                for k in list {
                    let k = k.as_str().and_then(kind_of).ok_or("'kinds' takes joint, station, place, landmark or extreme")?;
                    if !out.contains(&k) {
                        out.push(k);
                    }
                }
                Some(out)
            }
        };
        let bone = word(args, "bone", MAX_WORD)?;
        let prefix = word(args, "prefix", vinculum::MAX_NAME)?;
        let format = Format::arg(args, Format::Concise)?;
        let (dn, dl) = if format == Format::Detailed { (MAX_NODES, MAX_LINKS) } else { CONCISE_DEFAULT };
        let max_nodes = count(args, "max_nodes", dn, MAX_NODES)?;
        let max_links = count(args, "max_links", dl, MAX_LINKS)?;
        let eye = crate::tools::position_arg(args, "eye")?;
        let target = crate::tools::position_arg(args, "target")?;
        let fov = crate::tools::num_in(args, "fov_y_deg", 10.0..=120.0)?;
        let ortho = match args.get("ortho").filter(|v| !v.is_null()) {
            None => None,
            Some(o) => {
                check_keys(o, "'ortho'", &[&["height_m"]])?;
                Some(crate::tools::num_in(o, "height_m", 0.01..=1.0e5)?.ok_or("'ortho' needs 'height_m': metres of the view's height")?)
            }
        };
        let (width, height) = (size(args, "width", 960)?, size(args, "height", 540)?);
        let view = match (eye, target) {
            (Some(eye), Some(target)) => {
                if (target - eye).length() <= 1.0e-6 {
                    return Err("'target' must differ from 'eye'".into());
                }
                if fov.is_some() && ortho.is_some() {
                    return Err("give 'fov_y_deg' (perspective) or 'ortho' (orthographic), not both".into());
                }
                let mut camera = Camera::new(eye, target, fov.unwrap_or(50.0));
                if let Some(height_m) = ortho {
                    camera.projection = Projection::Ortho { height_m };
                }
                Some(View { camera, width, height, model: Mat4::IDENTITY })
            }
            (None, None) if fov.is_none() && ortho.is_none() && args.get("width").is_none() && args.get("height").is_none() => None,
            _ => return Err("a camera needs both 'eye' and 'target' (with 'fov_y_deg' or 'ortho', 'width' and 'height' optional)".into()),
        };
        let picture = match args.get("picture").filter(|v| !v.is_null()) {
            None => None,
            Some(p) => {
                check_keys(p, "'picture'", &[&["entity", "form"]])?;
                let entity = word(p, "entity", MAX_PATH)?.ok_or("'picture' needs 'entity': the path of a model entity built from this recipe (e.g. /man)")?;
                let form = word(p, "form", 16)?.unwrap_or_else(|| "clay".into());
                if !FORMS.contains(&form.as_str()) {
                    return Err(format!("'picture.form' is one of {}", FORMS.join(", ")));
                }
                if view.is_none() {
                    return Err("'picture' needs a camera: 'eye' and 'target' (with 'fov_y_deg' or 'ortho')".into());
                }
                Some(Picture { entity, form })
            }
        };
        Ok(Ask { recipe, params, seed, part, kinds, bone, prefix, max_nodes, max_links, format, view, picture, trimmed: None })
    }

    fn passes(&self, p: &Placed) -> bool {
        self.kinds.as_ref().is_none_or(|k| k.contains(&p.node.kind)) && self.bone.as_ref().is_none_or(|b| *b == p.node.bone) && self.prefix.as_ref().is_none_or(|x| p.node.name.starts_with(x.as_str()))
    }
}

pub(crate) type Refusal = (&'static str, String, Vec<(&'static str, Json)>);

/// The person asked for among a recipe's, refused by name where it is none, several, moved or
/// skinned; then its nodes placed and answered.
pub fn answer_people(ask: &Ask, found: &Persons) -> Result<ToolOutput, Refusal> {
    let (person, nodes) = person_nodes(ask, found)?;
    let ask = &fit(&nodes, ask, ANSWER_BYTES);
    let mut j = answer(&nodes, ask, Fault::None);
    j.set("recipe", Json::from(ask.recipe.as_str()));
    j.set("part", Json::from(person.part.as_str()));
    j.set("path", Json::from(person.path.as_str()));
    Ok(ToolOutput::text(j.to_string()))
}

/// The person asked for and its placed nodes (refusals as [`answer_people`] gives them).
pub fn person_nodes<'p>(ask: &Ask, found: &'p Persons) -> Result<(&'p PersonPart, Nodes), Refusal> {
    let people = found.people.as_slice();
    let names = || Json::arr(people.iter().map(|p| Json::from(p.part.as_str())));
    if found.skinned {
        return Err(("skinned", "the recipe binds a skin ('rig'): nodes are read at rest only, until a node can follow its bone's pose (NERVUS.md, section 3 (a))".into(), vec![]));
    }
    // A person part the build does not make (its `when` is 0 at these values), named or the only
    // kind there is, is refused with the `when` that switched it off.
    let unbuilt = |nb: &NotBuilt| -> Refusal {
        ("not_built", format!("the build does not make the person part '{}': its '{}' is 0 at these params", nb.part, nb.when), vec![("part", Json::from(nb.part.as_str())), ("when", Json::from(nb.when.as_str()))])
    };
    if let Some(nb) = ask.part.as_ref().and_then(|name| found.not_built.iter().find(|nb| &nb.part == name)) {
        return Err(unbuilt(nb));
    }
    if let (None, [], [nb, ..]) = (&ask.part, people, found.not_built.as_slice()) {
        return Err(unbuilt(nb));
    }
    let person = match (&ask.part, people) {
        (_, []) => return Err(("not_a_person", "no part of the recipe is a person ({\"op\": \"homo\"} as the part's own shape): nodes are read from a person's field".into(), vec![])),
        (Some(name), _) => people.iter().find(|p| &p.part == name).ok_or_else(|| ("part_not_found", format!("no person part named '{}'", crate::bounds::echo(name)), vec![("people", names())]))?,
        (None, [one]) => one,
        (None, _) => return Err(("several_people", format!("{} parts are people: name one with 'part'", people.len()), vec![("people", names())])),
    };
    if !person.moved_by.is_empty() {
        let by = Json::arr(person.moved_by.iter().map(|m| Json::from(m.as_str())));
        return Err(("moved", "the person part is moved or reshaped in the model, so its body's frame is not the model's: its nodes are not answered in it".into(), vec![("moved_by", by)]));
    }
    let nodes = vinculum::of_homo(&person.homo, &vinculum::BANDS).map_err(|r| {
        let code = match &r {
            vinculum::Refused::Bands(_) => "bands",
            vinculum::Refused::Duplicate { .. } => "duplicate",
            vinculum::Refused::Body(_) => "body",
            vinculum::Refused::Twin { .. } => "twin",
        };
        let mut fields = vec![("reason", Json::from(code))];
        if let vinculum::Refused::Twin { node, index, twin, why } = &r {
            fields.extend([("node", Json::from(node.as_str())), ("index", Json::from(*index)), ("twin", Json::from(twin.as_str())), ("twin_miss", Json::from(why.code()))]);
        }
        ("nodes_refused", r.to_string(), fields)
    })?;
    Ok((person, nodes))
}

/// A seeded fault the tests are shown to fail on (only `None` outside them).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    None,
    /// Ring links drawn whether or not their ends are placed.
    LinkUnplaced,
    /// Every dot drawn one pixel right of its node's pixel.
    DotOff,
    /// The entity's world matrix left out: the nodes projected as if the model sat at the
    /// origin (review 5's seed A).
    ModelIdentity,
    /// A drawn line's far end another drawn node's (review 5's seed B; NERVUS.md section 3's "a
    /// link drawn to the wrong end").
    LineEnd,
}

/// A node's point: coordinates and each one's bound (`None`: an estimate).
type Point = ([f64; 3], [Option<f64>; 3]);

fn point_of(p: &Placed) -> Option<Point> {
    let read = |ms: &[Measured; 3]| -> Option<Point> {
        let mut v = [0.0; 3];
        let mut e = [None; 3];
        for k in 0..3 {
            let r = ms[k].as_ref().ok()?;
            v[k] = r.value();
            e[k] = r.error();
        }
        Some((v, e))
    };
    match &p.got {
        Got::Point(ms) => read(ms),
        Got::Surface(c) => read(&c.point),
        Got::NotPlaced(_) => None,
    }
}

/// One link, from data.
#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub a: usize,
    pub b: usize,
    pub kind: &'static str,
    pub length: f64,
    pub bound: Option<f64>,
}

fn link(points: &[Option<Point>], a: usize, b: usize, kind: &'static str) -> Link {
    let (Some((p, ep)), Some((q, eq))) = (points[a], points[b]) else {
        // (Only a seeded fault links an unplaced end: no length is read.)
        return Link { a, b, kind, length: f64::NAN, bound: None };
    };
    let d = [p[0] - q[0], p[1] - q[1], p[2] - q[2]];
    let length = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    let bound = (0..3).map(|k| Some(ep[k]? + eq[k]?)).collect::<Option<Vec<f64>>>().map(|s| up((s[0] * s[0] + s[1] * s[1] + s[2] * s[2]).sqrt() + 8.0 * f64::EPSILON * length, 2));
    Link { a, b, kind, length, bound }
}

/// Every link of the nodes, from the skeleton's bones and the stations' rings (module doc).
pub fn links(nodes: &Nodes, fault: Fault) -> Vec<Link> {
    let points: Vec<Option<Point>> = nodes.nodes.iter().map(point_of).collect();
    let joint = |bone: usize, t: f64| nodes.nodes.iter().position(|p| p.node.kind == Kind::Joint && p.bone == Some(bone) && p.node.t == t);
    let mut out = Vec::new();
    for (b, bl) in nodes.bones.iter().enumerate() {
        let (head, tail) = (joint(b, 0.0), joint(b, 1.0));
        if let (Some(h), Some(t)) = (head, tail) {
            if points[h].is_some() && points[t].is_some() {
                out.push(link(&points, h, t, "bone"));
            }
        }
        if let (Some(h), Some(pt)) = (head, bl.parent.and_then(|p| joint(p, 1.0))) {
            if let (Some((x, _)), Some((y, _))) = (points[h], points[pt]) {
                if x != y {
                    out.push(link(&points, pt, h, "parent"));
                }
            }
        }
    }
    // Each station's rays by (bone, station), in the list's order.
    let mut rings: BTreeMap<(usize, usize), (usize, BTreeMap<usize, usize>)> = BTreeMap::new();
    for (i, p) in nodes.nodes.iter().enumerate() {
        if let (Some(st), Some(b)) = (p.node.station, p.bone) {
            rings.entry((b, st.index)).or_insert((st.rays, BTreeMap::new())).1.insert(st.ray, i);
        }
    }
    for (rays, by_ray) in rings.values() {
        let placed = |k: usize| by_ray.get(&k).copied().filter(|&i| fault == Fault::LinkUnplaced || points[i].is_some());
        let whole = (0..*rays).all(|k| by_ray.get(&k).is_some_and(|&i| points[i].is_some()));
        for k in 0..*rays {
            let next = (k + 1) % rays;
            if next == 0 && !whole && fault != Fault::LinkUnplaced {
                continue;
            }
            if let (Some(a), Some(b)) = (placed(k), placed(next)) {
                out.push(link(&points, a, b, "ring"));
            }
        }
    }
    out
}

/// What a link must be (module doc): both ends placed, a ring's ends rays of one station, a
/// bone's the head and tail of one bone, a parent's a tail and a head of different bones; its
/// length finite and its bound not negative.
fn check_links(nodes: &Nodes, links: &[Link]) -> Result<(), String> {
    for l in links {
        let (Some(a), Some(b)) = (nodes.nodes.get(l.a), nodes.nodes.get(l.b)) else {
            return Err(format!("a {} link {}-{} past the {} nodes", l.kind, l.a, l.b, nodes.nodes.len()));
        };
        if point_of(a).is_none() || point_of(b).is_none() {
            return Err(format!("a {} link to an unplaced node: {} - {}", l.kind, a.node.name, b.node.name));
        }
        let ok = match l.kind {
            "ring" => match (a.node.station, b.node.station) {
                (Some(x), Some(y)) => a.bone == b.bone && x.index == y.index && (x.ray + 1) % x.rays == y.ray,
                _ => false,
            },
            "bone" => a.node.kind == Kind::Joint && b.node.kind == Kind::Joint && a.bone == b.bone && a.node.t == 0.0 && b.node.t == 1.0,
            "parent" => a.node.kind == Kind::Joint && b.node.kind == Kind::Joint && a.node.t == 1.0 && b.node.t == 0.0 && b.bone.is_some_and(|c| nodes.bones[c].parent == a.bone),
            _ => false,
        };
        if !ok {
            return Err(format!("a {} link not from the data: {} - {}", l.kind, a.node.name, b.node.name));
        }
        if !(l.length.is_finite() && l.bound.is_none_or(|e| e >= 0.0)) {
            return Err(format!("a link's length {} or bound {:?}", l.length, l.bound));
        }
    }
    Ok(())
}

fn link_kind(word: &str) -> Option<&'static str> {
    ["bone", "parent", "ring"].into_iter().find(|k| *k == word)
}

fn bad_json(b: &Bad) -> Json {
    match b {
        Bad::Name { bytes } => Json::obj([("bad", Json::from("name")), ("bytes", Json::from(*bytes))]),
        Bad::Bands { count } => Json::obj([("bad", Json::from("bands")), ("count", Json::from(*count))]),
        Bad::NoBone => Json::obj([("bad", Json::from("no_bone"))]),
        Bad::NoLength { bone } => Json::obj([("bad", Json::from("no_length")), ("bone", Json::from(*bone))]),
        Bad::OutOfReach { t, offset } => Json::obj([("bad", Json::from("out_of_reach")), ("t", Json::from(*t)), ("offset", nums(offset))]),
        Bad::NoDirection => Json::obj([("bad", Json::from("no_direction"))]),
        Bad::OffBone { offset, direction } => Json::obj([("bad", Json::from("off_bone")), ("offset", nums(offset)), ("direction", nums(direction))]),
        Bad::Child { kind } => Json::obj([("bad", Json::from("child")), ("kind", Json::from(kind_word(*kind)))]),
        Bad::Numbers { index } => Json::obj([("bad", Json::from("numbers")), ("index", Json::from(*index))]),
        Bad::Source { index } => Json::obj([("bad", Json::from("source")), ("index", Json::from(*index))]),
        Bad::Serves { index } => Json::obj([("bad", Json::from("serves")), ("index", index.map_or(Json::Null, Json::from))]),
        Bad::NoPart { name } => Json::obj([("bad", Json::from("no_part")), ("name", Json::from(name.as_str()))]),
    }
}

fn miss_json(band: f64, m: &Miss) -> Json {
    let mut f = vec![("band", Json::from(band))];
    match m {
        Miss::Origin { v, sigma } => f.extend([("miss", Json::from("origin")), ("v", Json::from(*v)), ("sigma", Json::from(*sigma))]),
        // (`ambitus`'s reasons are not yet fields: its words are carried as they are.)
        Miss::NoPair { why } => f.extend([("miss", Json::from("no_pair")), ("words", Json::from(why.as_str()))]),
        Miss::OffRay { inner, outer } => f.extend([("miss", Json::from("off_ray")), ("inner", Json::from(*inner)), ("outer", Json::from(*outer))]),
        Miss::CoverFloor { to, ball, v, inner, outer } => f.extend([
            ("miss", Json::from("cover_floor")),
            ("to", Json::from(*to)),
            ("ball", Json::from(*ball)),
            ("v", Json::from(*v)),
            ("inner", Json::from(*inner)),
            ("outer", Json::from(*outer)),
        ]),
        Miss::Ceiling { readings, to } => f.extend([("miss", Json::from("ceiling")), ("readings", Json::from(*readings)), ("to", to.map_or(Json::Null, Json::from))]),
    }
    Json::obj(f)
}

fn why_json(w: &Why, parts: &[String]) -> Json {
    let part = |k: usize| Json::from(parts.get(k).map_or("", String::as_str));
    let mut f = vec![("code", Json::from(w.code()))];
    match w {
        Why::Bad(b) => f.push(("detail", bad_json(b))),
        Why::NotBuilt { t } => f.push(("t", Json::from(*t))),
        Why::NoFlesh { bone } => f.push(("bone", Json::from(*bone))),
        Why::Another { part: k, lo, hi } | Why::OwnNotListed { part: k, lo, hi } => f.extend([("part", Json::from(*k)), ("part_name", part(*k)), ("lo", Json::from(*lo)), ("hi", Json::from(*hi))]),
        Why::FartherThanCap { lo, hi, cap } => f.extend([("lo", Json::from(*lo)), ("hi", Json::from(*hi)), ("cap", Json::from(*cap))]),
        Why::Uncertified(tries) => f.push(("tries", Json::arr(tries.iter().map(|t| miss_json(t.band, &t.miss))))),
        Why::BodyCeiling { readings } => f.push(("readings", Json::from(*readings))),
        Why::InNumbersOnly { at } => f.push(("at", nums(at))),
        Why::ParentNotPlaced { parent, miss } => {
            f.extend([("parent", Json::from(parent.as_str())), ("miss", Json::from(miss.code()))]);
            match miss {
                ParentMiss::OtherBone { bone } => f.push(("bone", Json::from(bone.as_str()))),
                ParentMiss::NoPoint { code } => f.push(("parent_code", Json::from(*code))),
                ParentMiss::NotBefore | ParentMiss::AsksADistance | ParentMiss::Alone => {}
            }
        }
        Why::NotRead => {}
    }
    Json::obj(f)
}

fn flag_json(fl: &Flag, parts: &[String]) -> Json {
    let name = |k: usize| Json::from(parts.get(k).map_or("", String::as_str));
    match fl {
        Flag::Joined { part } => Json::obj([("code", Json::from("joined")), ("part", part.map_or(Json::Null, Json::from)), ("part_name", part.map_or(Json::Null, name))]),
        Flag::Another { part } => Json::obj([("code", Json::from("another")), ("part", Json::from(*part)), ("part_name", name(*part))]),
    }
}

fn flag_code(fl: &Flag) -> &'static str {
    match fl {
        Flag::Joined { .. } => "joined",
        Flag::Another { .. } => "another",
    }
}

fn nums(v: &[f64]) -> Json {
    Json::arr(v.iter().map(|x| Json::from(*x)))
}

fn bounds_json(e: &[Option<f64>; 3]) -> Json {
    Json::arr(e.iter().map(|x| x.map_or(Json::Null, bound_num)))
}

/// A bound as the answer writes it (review 5's m1): rounded **up** to three significant digits
/// (a bound may only grow), at least [`LEAST_BOUND`] (0 stays 0), null past [`MOST_BOUND`] or
/// not a number. The written value is the nearest f64 to a decimal of three digits, checked not
/// under the exact bound.
pub fn bound_num(x: f64) -> Json {
    if x == 0.0 {
        return Json::from(0.0);
    }
    if x.is_nan() || x < 0.0 || x > MOST_BOUND {
        return Json::Null;
    }
    if x <= LEAST_BOUND {
        return Json::from(LEAST_BOUND);
    }
    let (mut m, mut e) = (x, 0i32);
    while m >= 1000.0 {
        m /= 10.0;
        e += 1;
    }
    while m < 100.0 {
        m *= 10.0;
        e -= 1;
    }
    let mut r = specula_core::dmath::ceil_f64(m) as u64;
    loop {
        match format!("{r}e{e}").parse::<f64>() {
            Ok(v) if v >= x => return Json::from(v),
            Ok(_) => r += 1,
            Err(_) => return Json::Null,
        }
    }
}

/// The ask cut to the answer's ceiling (`ceiling` bytes, with a picture's share held as at most
/// what it adds), nodes and links from the end, before anything is drawn (review 5's M3).
pub fn fit(nodes: &Nodes, ask: &Ask, ceiling: usize) -> Ask {
    let mut a = ask.clone();
    let extra = |a: &Ask| if a.picture.is_some() { PICTURE_FIXED + a.max_nodes * PICTURE_PER_NODE + a.max_links * PICTURE_PER_LINK } else { 0 };
    loop {
        let bytes = answer(nodes, &a, Fault::None).to_string().len() + extra(&a);
        if bytes <= ceiling || (a.max_nodes == 0 && a.max_links == 0) {
            return a;
        }
        let keep = |n: usize| ((n as u128 * ceiling as u128 / bytes as u128) as usize).min(n.saturating_sub(1));
        a.trimmed = Some((ceiling, ask.max_nodes, ask.max_links));
        a.max_nodes = keep(a.max_nodes);
        a.max_links = keep(a.max_links);
    }
}

/// A node's pixel in a view: `(pixel, depth along the view, in the image)`, `None` behind the
/// near plane.
pub fn project(view: &View, p: [f64; 3]) -> (Option<[f32; 2]>, f32) {
    let painter = Painter::new(view.camera.view_proj(view.width, view.height), view.width, view.height);
    let at = view.model.transform_point(Vec3::new(p[0] as f32, p[1] as f32, p[2] as f32));
    let forward = (view.camera.target - view.camera.eye).normalize();
    (painter.project(at), (at - view.camera.eye).dot(forward))
}

fn node_json(i: usize, p: &Placed, point: Option<Point>, nodes: &Nodes, ask: &Ask) -> Json {
    let detailed = ask.format == Format::Detailed;
    let flag = match &p.got {
        Got::Surface(c) => c.flagged.as_ref(),
        _ => None,
    };
    let mut f: Vec<(&str, Json)> = vec![("i", Json::from(i)), ("name", Json::from(p.node.name.as_str())), ("kind", Json::from(kind_word(p.node.kind))), ("bone", p.bone.map_or(Json::Null, Json::from))];
    if detailed {
        f.push(("bone_name", Json::from(p.node.bone.as_str())));
        f.push(("t", Json::from(p.node.t)));
        if let Some(st) = p.node.station {
            f.push(("station", Json::obj([("index", Json::from(st.index)), ("ray", Json::from(st.ray)), ("rays", Json::from(st.rays))])));
        }
        f.push((
            "asked",
            match p.node.asked {
                Asked::Point(q) => Json::obj([("point", nums(&q))]),
                Asked::Distance(d) => Json::obj([("distance", Json::from(d))]),
                Asked::Ray => Json::obj([("ray", Json::from(true))]),
            },
        ));
        if let Twin::Of(of) = &p.node.twin {
            f.push(("twin", Json::from(of.as_str())));
        }
        f.push(("evaluations", Json::from(p.evaluations)));
    }
    f.push(("placed", Json::from(point.is_some())));
    if let Some((v, e)) = point {
        f.push(("point", nums(&v)));
        if detailed {
            f.push(("bound", bounds_json(&e)));
        } else {
            // (The largest coordinate's bound; null when any is an estimate.)
            let most = e.iter().try_fold(0.0f64, |m, x| x.map(|x| m.max(x)));
            f.push(("e", most.map_or(Json::Null, bound_num)));
        }
    }
    match &p.got {
        Got::Surface(c) if detailed => f.push((
            "surface",
            Json::obj([
                ("along", c.along.as_ref().map_or(Json::Null, |r| Json::from(r.value()))),
                ("bound", c.along.as_ref().ok().and_then(|r| r.error()).map_or(Json::Null, bound_num)),
                ("lo", Json::from(c.lo)),
                ("hi", Json::from(c.hi)),
                ("band", Json::from(c.band)),
            ]),
        )),
        Got::NotPlaced(w) => f.push(("why", if detailed { why_json(w, &nodes.parts) } else { Json::from(w.code()) })),
        Got::Point(ms) if point.is_none() => {
            // (A joint whose skeleton point did not read: which coordinate and why.)
            let (k, e) = ms.iter().enumerate().find_map(|(k, m)| m.as_ref().err().map(|e| (k, e))).map_or((0, ""), |(k, e)| (k, e.why()));
            f.push(("why", Json::obj([("code", Json::from("not_measured")), ("coordinate", Json::from(k)), ("words", Json::from(e))])));
        }
        _ => {}
    }
    if let Some(fl) = flag {
        f.push(("flag", if detailed { flag_json(fl, &nodes.parts) } else { Json::from(flag_code(fl)) }));
    }
    if let (Some(view), Some((v, _))) = (&ask.view, point) {
        let (px, depth) = project(view, v);
        let inside = px.is_some_and(|[x, y]| x >= 0.0 && y >= 0.0 && x < view.width as f32 && y < view.height as f32);
        f.push(("pixel", px.map_or(Json::Null, |[x, y]| Json::arr([Json::from(x), Json::from(y)]))));
        f.push(("depth", Json::from(depth)));
        f.push(("in_image", Json::from(inside)));
    }
    Json::obj(f)
}

fn by_bone(counts: &BTreeMap<String, usize>) -> Json {
    Json::obj(counts.iter().map(|(k, v)| (k.clone(), Json::from(*v))))
}

/// What one call shows: the nodes passing its filters, the first `max_nodes` of them, and the
/// links between two shown nodes, the first `max_links` (the answer and the drawing alike).
struct Chosen<'l> {
    passing: Vec<usize>,
    shown: Vec<usize>,
    links_shown: Vec<&'l Link>,
    link_filtered: usize,
}

fn choose<'l>(nodes: &Nodes, ask: &Ask, all_links: &'l [Link]) -> Chosen<'l> {
    let passing: Vec<usize> = (0..nodes.nodes.len()).filter(|&i| ask.passes(&nodes.nodes[i])).collect();
    let shown: Vec<usize> = passing.iter().copied().take(ask.max_nodes).collect();
    let is_shown = |i: usize| shown.binary_search(&i).is_ok();
    let links_shown: Vec<&Link> = all_links.iter().filter(|l| is_shown(l.a) && is_shown(l.b)).take(ask.max_links).collect();
    let link_filtered = all_links.iter().filter(|l| ask.passes(&nodes.nodes[l.a]) && ask.passes(&nodes.nodes[l.b])).count();
    Chosen { passing, shown, links_shown, link_filtered }
}

/// The answer for placed nodes (the tool's, past the recipe; tests call it on `of_homo`'s).
pub fn answer(nodes: &Nodes, ask: &Ask, fault: Fault) -> Json {
    let detailed = ask.format == Format::Detailed;
    let points: Vec<Option<Point>> = nodes.nodes.iter().map(point_of).collect();
    let all_links = links(nodes, fault);
    let Chosen { passing, shown, links_shown, link_filtered } = choose(nodes, ask, &all_links);
    let mut nodes_cut: BTreeMap<String, usize> = BTreeMap::new();
    for &i in &passing[shown.len()..] {
        *nodes_cut.entry(nodes.nodes[i].node.bone.clone()).or_default() += 1;
    }
    let mut links_cut: BTreeMap<String, usize> = BTreeMap::new();
    for l in all_links.iter().filter(|l| ask.passes(&nodes.nodes[l.a]) && ask.passes(&nodes.nodes[l.b])).filter(|l| !links_shown.iter().any(|s| s == l)) {
        *links_cut.entry(nodes.nodes[l.a].node.bone.clone()).or_default() += 1;
    }
    let kind_count = |k: &str| all_links.iter().filter(|l| l.kind == k).count();
    let flagged = nodes.nodes.iter().filter(|p| matches!(&p.got, Got::Surface(c) if c.flagged.is_some())).count();
    let placed = points.iter().filter(|p| p.is_some()).count();
    let mut j = Json::obj([
        ("pose", Json::from("rest")),
        ("frame", Json::from("the model's (the person part is not moved): metres, +Y up")),
        (
            "counts",
            Json::obj([
                ("listed", Json::from(nodes.nodes.len())),
                ("placed", Json::from(placed)),
                ("not_placed", Json::from(nodes.nodes.len() - placed)),
                ("flagged", Json::from(flagged)),
                ("buried", Json::from(nodes.buried.len())),
                ("left_out", Json::from(nodes.left_out.map_or(0, |l| l.count))),
                ("links", Json::obj([("bone", Json::from(kind_count("bone"))), ("parent", Json::from(kind_count("parent"))), ("ring", Json::from(kind_count("ring")))])),
            ]),
        ),
        ("evaluations", Json::from(nodes.evaluations)),
        ("shown", Json::obj([("nodes", Json::from(shown.len())), ("links", Json::from(links_shown.len()))])),
    ]);
    if passing.len() < nodes.nodes.len() || link_filtered < all_links.len() {
        j.set("filtered_out", Json::obj([("nodes", Json::from(nodes.nodes.len() - passing.len())), ("links", Json::from(all_links.len() - link_filtered))]));
    }
    let links_cut_n: usize = links_cut.values().sum();
    if !nodes_cut.is_empty() || links_cut_n > 0 {
        let mut cut: Vec<(&str, Json)> = vec![
            ("nodes", Json::from(passing.len() - shown.len())),
            ("links", Json::from(links_cut_n)),
            ("nodes_by_bone", by_bone(&nodes_cut)),
            ("links_by_bone", by_bone(&links_cut)),
            ("why", Json::from(format!("past max_nodes {} or max_links {} (at most {MAX_NODES} and {MAX_LINKS}); a link is shown only with both its ends", ask.max_nodes, ask.max_links))),
        ];
        if let Some((ceiling, asked_nodes, asked_links)) = ask.trimmed {
            cut.push(("ceiling_bytes", Json::from(ceiling)));
            cut.push(("asked", Json::obj([("max_nodes", Json::from(asked_nodes)), ("max_links", Json::from(asked_links))])));
            cut.push(("rest", Json::from("the answer was cut from the end to its byte ceiling before anything was drawn: ask with 'kinds', 'bone' or 'prefix' (or concise) for the rest")));
        }
        j.set("cut", Json::obj(cut));
    }
    j.set("nodes", Json::arr(shown.iter().map(|&i| node_json(i, &nodes.nodes[i], points[i], nodes, ask))));
    j.set(
        "links",
        Json::arr(links_shown.iter().map(|l| {
            let mut f: Vec<(&str, Json)> = vec![("a", Json::from(l.a)), ("b", Json::from(l.b)), ("kind", Json::from(l.kind)), ("length", Json::from(l.length)), ("bound", l.bound.map_or(Json::Null, bound_num))];
            if detailed {
                f.push(("from", Json::from(nodes.nodes[l.a].node.name.as_str())));
                f.push(("to", Json::from(nodes.nodes[l.b].node.name.as_str())));
            }
            if let (Some(view), Some((p, _)), Some((q, _))) = (&ask.view, points[l.a], points[l.b]) {
                if let ((Some(x), _), (Some(y), _)) = (project(view, p), project(view, q)) {
                    f.push(("pixels", Json::from(f64::from(x[0] - y[0]).hypot(f64::from(x[1] - y[1])))));
                }
            }
            Json::obj(f)
        })),
    );
    let buried: Vec<&vinculum::Buried> = nodes
        .buried
        .iter()
        .filter(|b| ask.kinds.as_ref().is_none_or(|k| k.contains(&b.node.kind)) && ask.bone.as_ref().is_none_or(|x| *x == b.node.bone) && ask.prefix.as_ref().is_none_or(|x| b.node.name.starts_with(x.as_str())))
        .take(ask.max_nodes)
        .collect();
    j.set(
        "buried",
        Json::arr(buried.iter().map(|b| {
            let mut f: Vec<(&str, Json)> = vec![("name", Json::from(b.node.name.as_str())), ("part_name", Json::from(nodes.parts.get(b.part).map_or("", String::as_str))), ("depth", Json::from(b.depth))];
            if detailed {
                f.extend([("bone", Json::from(b.bone)), ("part", Json::from(b.part)), ("at", nums(&b.at)), ("why", why_json(&b.why, &nodes.parts))]);
            } else {
                f.push(("why", Json::from(b.why.code())));
            }
            Json::obj(f)
        })),
    );
    if let Some(l) = nodes.left_out {
        j.set("left_out", Json::obj([("first", Json::from(l.first)), ("count", Json::from(l.count)), ("why", Json::from(format!("past the {} nodes one body lists", vinculum::MAX_NODES)))]));
    }
    j.set("unplaced_landmarks", Json::arr(nodes.unplaced_landmarks.iter().map(|s| Json::from(*s))));
    if detailed {
        j.set("parts", Json::arr(nodes.parts.iter().map(|s| Json::from(s.as_str()))));
        j.set(
            "bounds",
            Json::from(
                "a point's coordinate k is within bound[k] of the true one (node.point and skeleton.point readings, on caro's slack and the field's bound B); \
                 a link's length is within its bound of the length between its ends' true points (|e_a + e_b| by the triangle inequality, plus 8 eps of the length, rounded up); null: an estimate",
            ),
        );
    }
    if let Some(v) = &ask.view {
        let (projection, size) = match v.camera.projection {
            Projection::Perspective => ("perspective", ("fov_y_deg", Json::from(v.camera.fov_y_deg))),
            Projection::Ortho { height_m } => ("ortho", ("height_m", Json::from(height_m))),
        };
        j.set(
            "view",
            Json::obj([
                ("eye", nums(&[v.camera.eye.x, v.camera.eye.y, v.camera.eye.z].map(f64::from))),
                ("target", nums(&[v.camera.target.x, v.camera.target.y, v.camera.target.z].map(f64::from))),
                ("projection", Json::from(projection)),
                size,
                ("width", Json::from(v.width)),
                ("height", Json::from(v.height)),
                ("max_labels", Json::from(MAX_LABELS)),
                // (Review 5's m2: which frame eye and target were read in.)
                ("frame", Json::from(if ask.picture.is_some() { "world" } else { "model" })),
                ("pixels", Json::from("origin top-left, the overlay's projection (sight_overlay::Painter::project); null behind the near plane; depth along the view, metres")),
            ]),
        );
    }
    j
}

// ---------------------------------------------------------------------------------------------
// The picture: the drawing (from the answer's own selection and projection), its paint, and what
// the frame record says of it.

/// A dot's radius, pixels.
pub const DOT_RADIUS: f32 = 3.0;
/// The dark rim round each dot, pixels past its radius (so a dot reads over light and dark clay).
pub const RIM: f32 = 1.5;
/// The rim's colour: near black.
pub const RIM_COLOR: [f32; 4] = [0.04, 0.04, 0.06, 0.95];
/// Dot colours by kind, told apart by lightness as well as hue: yellow (lightest), sky blue,
/// orange, magenta (darkest).
pub const JOINT: [f32; 4] = [1.0, 0.88, 0.15, 1.0];
pub const STATION: [f32; 4] = [0.2, 0.8, 1.0, 1.0];
pub const LANDMARK: [f32; 4] = [1.0, 0.5, 0.05, 1.0];
pub const PLACE: [f32; 4] = [0.85, 0.15, 0.6, 1.0];
/// Link colours and widths (pixels): the skeleton dark and widest, parent joins violet, rings blue.
pub const BONE: ([f32; 4], f32) = ([0.06, 0.06, 0.1, 0.95], 2.5);
pub const PARENT: ([f32; 4], f32) = ([0.55, 0.3, 0.85, 0.95], 1.5);
pub const RING: ([f32; 4], f32) = ([0.1, 0.5, 0.85, 0.9], 1.5);
/// A label's anchor, pixels above its dot (so the text does not cover it).
pub const LABEL_LIFT: f32 = 12.0;
/// Node labels are placed before any other overlay's, in the answer's order.
const LABEL_PRIORITY: u64 = u64::MAX / 8;

fn dot_color(k: Kind) -> [f32; 4] {
    match k {
        Kind::Joint => JOINT,
        Kind::Station => STATION,
        Kind::Place => PLACE,
        Kind::Landmark => LANDMARK,
        Kind::Extreme => PLACE,
    }
}

fn line_style(kind: &str) -> ([f32; 4], f32) {
    match kind {
        "bone" => BONE,
        "parent" => PARENT,
        _ => RING,
    }
}

/// A node drawn as a dot.
#[derive(Clone, Debug, PartialEq)]
pub struct Dot {
    pub i: usize,
    pub pixel: [f32; 2],
    pub kind: Kind,
}

/// A link drawn as a line between its two ends' dots.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub a: usize,
    pub b: usize,
    pub kind: &'static str,
    pub from: [f32; 2],
    pub to: [f32; 2],
}

/// What the nodes overlay draws for one view, made from [`choose`] and [`project`] as the answer is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Drawing {
    pub dots: Vec<Dot>,
    pub lines: Vec<Line>,
    /// `(node, text, anchor)` for the first [`MAX_LABELS`] dots, in the answer's order.
    pub labels: Vec<(usize, String, [f32; 2])>,
    /// Shown nodes not drawn: `not_placed`, `behind_camera` or `off_frame`.
    pub not_drawn: Vec<(usize, &'static str)>,
    /// Shown links with an end not drawn (not drawn themselves).
    pub links_not_drawn: usize,
    /// Nodes and links past `max_nodes` and `max_links` (the answer's `cut`).
    pub cut_nodes: usize,
    pub cut_links: usize,
}

fn label_text(i: usize, name: &str) -> String {
    format!("{i} {name}").chars().take(crate::sight_overlay::MAX_LABEL_CHARS).collect()
}

/// The drawing for `ask`'s view (empty without one).
pub fn drawing(nodes: &Nodes, ask: &Ask, fault: Fault) -> Drawing {
    let Some(view) = &ask.view else { return Drawing::default() };
    let points: Vec<Option<Point>> = nodes.nodes.iter().map(point_of).collect();
    let all_links = links(nodes, fault);
    let c = choose(nodes, ask, &all_links);
    let mut d = Drawing { cut_nodes: c.passing.len() - c.shown.len(), cut_links: c.link_filtered.saturating_sub(c.links_shown.len()), ..Drawing::default() };
    let mut at: BTreeMap<usize, [f32; 2]> = BTreeMap::new();
    for &i in &c.shown {
        let Some((p, _)) = points[i] else {
            d.not_drawn.push((i, "not_placed"));
            continue;
        };
        match project(view, p).0 {
            None => d.not_drawn.push((i, "behind_camera")),
            Some([x, y]) if !(x >= 0.0 && y >= 0.0 && x < view.width as f32 && y < view.height as f32) => d.not_drawn.push((i, "off_frame")),
            Some(px) => {
                let pixel = if fault == Fault::DotOff { [px[0] + 1.0, px[1]] } else { px };
                at.insert(i, pixel);
                if d.labels.len() < MAX_LABELS {
                    d.labels.push((i, label_text(i, &nodes.nodes[i].node.name), [pixel[0], pixel[1] - LABEL_LIFT]));
                }
                d.dots.push(Dot { i, pixel, kind: nodes.nodes[i].node.kind });
            }
        }
    }
    for l in &c.links_shown {
        match (at.get(&l.a), at.get(&l.b)) {
            (Some(&from), Some(&to)) if fault == Fault::LineEnd => {
                let b = at.keys().copied().find(|&k| k != l.a && k != l.b).unwrap_or(l.b);
                d.lines.push(Line { a: l.a, b, kind: l.kind, from, to: at.get(&b).copied().unwrap_or(to) });
            }
            (Some(&from), Some(&to)) => d.lines.push(Line { a: l.a, b: l.b, kind: l.kind, from, to }),
            _ => d.links_not_drawn += 1,
        }
    }
    d
}

/// Paints a drawing: lines first, then dots over them, then the labels (placed with the
/// capture's other text).
pub fn paint(d: &Drawing, p: &mut Painter) {
    for l in &d.lines {
        let (color, width) = line_style(l.kind);
        p.line2d(l.from, l.to, color, width);
    }
    for dot in &d.dots {
        p.dot2d(dot.pixel, DOT_RADIUS + RIM, RIM_COLOR);
        p.dot2d(dot.pixel, DOT_RADIUS, dot_color(dot.kind));
    }
    for (k, (_, text, anchor)) in d.labels.iter().enumerate() {
        p.label(text, *anchor, crate::sight_overlay::WHITE, LABEL_PRIORITY - k as u64);
    }
}

/// Paints a drawing and reads back what the painter was given: each dot's quad (its own, not
/// the rim's) by its centre, in the drawing's order. A dot whose quad the painter dropped at its
/// limit is not in the list.
pub fn paint_read(d: &Drawing, p: &mut Painter) -> Vec<(usize, [f32; 2])> {
    let start = p.quads.len();
    paint(d, p);
    let quads = p.quads[start..].iter().filter(|q| q.triangle.is_none() && q.texture.is_none() && q.radius == DOT_RADIUS);
    d.dots.iter().zip(quads).map(|(dot, q)| (dot.i, [q.rect[0] + q.rect[2] * 0.5, q.rect[1] + q.rect[3] * 0.5])).collect()
}

/// How far a pixel read back may lie from the one compared with it: a quad's centre is its
/// corner plus half its size, in f32 (a few ulps); a seeded fault of one pixel is far past it.
pub const PIXEL_TOLERANCE: f64 = 1.0 / 64.0;

/// What a frame is asked to draw: the nodes (placed on the caller's thread) and the entity
/// whose model they are.
pub struct NodesOverlay {
    pub entity: String,
    pub recipe: String,
    /// Sorted by name, as a model entity keeps them.
    pub params: Vec<(String, f64)>,
    /// The seed the nodes were placed at (`None`: the recipe's own, as `sight_nodes` names none).
    pub seed: Option<u64>,
    pub nodes: Nodes,
    pub ask: Ask,
    pub fault: Fault,
}

impl std::fmt::Debug for NodesOverlay {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NodesOverlay").field("entity", &self.entity).field("recipe", &self.recipe).field("nodes", &self.nodes.nodes.len()).finish()
    }
}

impl PartialEq for NodesOverlay {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}

/// What the nodes overlay drew in one frame (the frame record's: [`crate::sight::FrameRecord::nodes`]).
#[derive(Clone, Debug, Default)]
pub struct NodesDrawn {
    pub entity: String,
    /// `(code, words, fields)`: nothing was drawn.
    pub refused: Option<Refusal>,
    /// The camera, image and the entity's world matrix the nodes were projected with.
    pub view: Option<View>,
    pub drawing: Drawing,
    /// Each dot as the painter was given it ([`paint_read`]): the record's `pixels`.
    pub painted: Vec<(usize, [f32; 2])>,
    /// The nodes whose label the text pass placed (none without a font).
    pub labels_placed: Vec<usize>,
    pub text_drawn: bool,
}

/// Refusal codes the engine side may give (a picture's answer names them).
const DRAW_REFUSALS: [&str; 6] = ["entity_not_found", "not_a_model", "other_recipe", "other_seed", "other_params", "posed"];

/// The fields a refusal of the engine side may carry (the record's, given back by the answer).
const REFUSAL_FIELDS: [&str; 4] = ["entity_recipe", "asked_recipe", "entity_seed", "asked_seed"];

/// One recipe path by the engine's rules: a model entity's is checked by
/// [`crate::world::validate_recipe_path`] (forward slashes, compared exactly, as `model_build`
/// keys its models); the call's passed the assets root's own check, which on Windows takes `\`.
/// So `\` is read as `/`. Case is compared exactly: a recipe named in another case on Windows
/// names the same file and is still refused (owed: the engine keys models by the exact string).
fn same_recipe(entity: &str, asked: &str) -> bool {
    entity.len() == asked.len() && entity.bytes().zip(asked.bytes()).all(|(a, b)| a == b || (a == b'/' && b == b'\\'))
}

impl NodesDrawn {
    /// Which node labels the text pass placed, by their text.
    pub fn placed<'a>(&mut self, texts: impl Iterator<Item = &'a str>, drawn: bool) {
        let texts: Vec<&str> = texts.collect();
        self.text_drawn = drawn;
        self.labels_placed = if drawn { self.drawing.labels.iter().filter(|(_, t, _)| texts.contains(&t.as_str())).map(|(i, _, _)| *i).collect() } else { Vec::new() };
    }

    /// As the packet's `overlays.nodes` says it (bounded: at most [`MAX_NODES`] dots and
    /// [`MAX_LINKS`] lines, each a few numbers).
    pub fn to_json(&self) -> Json {
        let mut j = Json::obj([("entity", Json::from(self.entity.as_str()))]);
        if let Some((code, words, fields)) = &self.refused {
            let mut r = Json::obj([("code", Json::from(*code)), ("message", Json::from(words.as_str()))]);
            for (k, v) in fields {
                r.set(*k, v.clone());
            }
            j.set("refused", r);
            return j;
        }
        let d = &self.drawing;
        let px = |v: f32| Json::from(v);
        j.set("dots", Json::from(self.painted.len()));
        j.set("links", Json::from(d.lines.len()));
        j.set(
            "labels",
            Json::obj([
                ("asked", Json::from(d.labels.len())),
                ("placed", Json::from(self.labels_placed.len())),
                ("nodes_placed", Json::arr(self.labels_placed.iter().map(|i| Json::from(*i)))),
                ("text_drawn", Json::from(self.text_drawn)),
            ]),
        );
        // (A dot the painter dropped at its quad limit is not drawn: said so.)
        let dropped = d.dots.iter().filter(|x| !self.painted.iter().any(|(i, _)| *i == x.i)).map(|x| (x.i, "dropped_at_quad_limit"));
        j.set("not_drawn", Json::arr(d.not_drawn.iter().copied().chain(dropped).map(|(i, why)| Json::arr([Json::from(i), Json::from(why)]))));
        j.set("links_not_drawn", Json::from(d.links_not_drawn));
        j.set("cut", Json::obj([("nodes", Json::from(d.cut_nodes)), ("links", Json::from(d.cut_links)), ("labels_past_most", Json::from(d.dots.len().saturating_sub(d.labels.len())))]));
        j.set("hidden", Json::from("unknown: the depth test (NERVUS.md section 3 (b), (d)) is not built; the overlay is drawn over everything"));
        // Each dot where its quad was painted; each line by its pair, kind and two end pixels.
        j.set("pixels", Json::arr(self.painted.iter().map(|(i, at)| Json::arr([Json::from(*i), px(at[0]), px(at[1])]))));
        j.set("lines", Json::arr(d.lines.iter().map(|l| Json::arr([Json::from(l.a), Json::from(l.b), Json::from(l.kind), px(l.from[0]), px(l.from[1]), px(l.to[0]), px(l.to[1])]))));
        if let Some(v) = &self.view {
            j.set("view", view_json(v));
        }
        let hex = crate::sight_overlay::hex;
        j.set(
            "legend",
            Json::obj([
                ("joint", Json::from(hex(JOINT))),
                ("station", Json::from(hex(STATION))),
                ("landmark", Json::from(hex(LANDMARK))),
                ("place", Json::from(hex(PLACE))),
                ("bone", Json::from(hex(BONE.0))),
                ("parent", Json::from(hex(PARENT.0))),
                ("ring", Json::from(hex(RING.0))),
            ]),
        );
        j
    }
}

fn view_json(v: &View) -> Json {
    let c = &v.camera;
    let mut j = Json::obj([
        ("eye", nums(&[c.eye.x, c.eye.y, c.eye.z].map(f64::from))),
        ("target", nums(&[c.target.x, c.target.y, c.target.z].map(f64::from))),
        ("fov_y_deg", Json::from(c.fov_y_deg)),
        ("roll_deg", Json::from(c.roll_deg)),
        ("width", Json::from(v.width)),
        ("height", Json::from(v.height)),
        ("model", Json::arr(v.model.cols.iter().flatten().map(|x| Json::from(*x)))),
    ]);
    if let Projection::Ortho { height_m } = c.projection {
        j.set("ortho_height_m", Json::from(height_m));
    }
    j
}

/// A view as [`view_json`] wrote it (every number an f32 written as an f64: read back exactly).
fn view_from(j: &Json) -> Option<View> {
    let f = |v: &Json| v.as_f64().map(|x| x as f32);
    let v3 = |k: &str| -> Option<Vec3> {
        let a = j.get(k)?.as_array()?;
        Some(Vec3::new(f(a.first()?)?, f(a.get(1)?)?, f(a.get(2)?)?))
    };
    let mut camera = Camera::new(v3("eye")?, v3("target")?, f(j.get("fov_y_deg")?)?).rolled(f(j.get("roll_deg")?)?);
    if let Some(h) = j.get("ortho_height_m").and_then(f) {
        camera.projection = Projection::Ortho { height_m: h as _ };
    }
    let m = j.get("model")?.as_array()?;
    if m.len() != 16 {
        return None;
    }
    let mut model = Mat4::IDENTITY;
    for (k, x) in m.iter().enumerate() {
        model.cols[k / 4][k % 4] = f(x)?;
    }
    Some(View { camera, width: j.get("width")?.as_u64()? as u32, height: j.get("height")?.as_u64()? as u32, model })
}

/// The engine thread's part: the entity checked (a model of this recipe and parameters, at
/// rest), its world matrix taken, at most [`MAX_NODES`] points projected and painted.
pub fn paint_on(world: &crate::world::World, o: &NodesOverlay, camera: Camera, width: u32, height: u32, p: &mut Painter) -> NodesDrawn {
    let mut d = NodesDrawn { entity: o.entity.clone(), ..NodesDrawn::default() };
    let echo = crate::bounds::echo;
    let seed = |s: Option<u64>| s.map_or(Json::Null, Json::from);
    let refused: Option<Refusal> = match world.find_path(&o.entity).ok().and_then(|id| world.get(id)) {
        None => Some(("entity_not_found", format!("no entity at '{}'", echo(&o.entity)), vec![])),
        Some(e) => match &e.model {
            None => Some(("not_a_model", format!("'{}' is not a model entity", echo(&o.entity)), vec![])),
            Some(m) if !same_recipe(&m.recipe, &o.recipe) => Some((
                "other_recipe",
                format!("'{}' is built from '{}', not '{}'", echo(&o.entity), echo(&m.recipe), echo(&o.recipe)),
                vec![("entity_recipe", Json::from(m.recipe.as_str())), ("asked_recipe", Json::from(o.recipe.as_str()))],
            )),
            Some(m) if m.seed != o.seed => Some((
                "other_seed",
                format!("'{}' is built with another seed than the nodes were placed at (null: the recipe's own)", echo(&o.entity)),
                vec![("entity_seed", seed(m.seed)), ("asked_seed", seed(o.seed))],
            )),
            Some(m) if m.params != o.params => Some(("other_params", format!("'{}' is built with other parameter values than the call's 'params'", echo(&o.entity)), vec![])),
            Some(_) if e.anim.is_some() => Some(("posed", "the entity plays an animation: nodes are drawn at rest only, until a node can follow its bone's pose (NERVUS.md, section 3 (a))".to_owned(), vec![])),
            Some(_) => {
                let model = if o.fault == Fault::ModelIdentity { Mat4::IDENTITY } else { e.model() };
                let view = View { camera, width, height, model };
                d.drawing = drawing(&o.nodes, &Ask { view: Some(view), ..o.ask.clone() }, o.fault);
                d.painted = paint_read(&d.drawing, p);
                d.view = Some(view);
                None
            }
        },
    };
    d.refused = refused;
    d
}

/// What [`mark`] compared: the record's dots and lines against the answer.
#[derive(Debug, Default, PartialEq)]
struct Marked {
    dots: usize,
    /// Dots not at their node's answer pixel, or at no node of the answer.
    differ: Vec<usize>,
    lines: usize,
    /// Lines not of an answer's link (pair and kind), not from the data ([`check_links`]), or
    /// not ending at their two nodes' answer pixels; and links whose two ends were drawn with no
    /// line drawn for them.
    lines_differ: Vec<(usize, usize)>,
}

/// Marks each node of an answer drawn (`hidden: "unknown"`, `labelled`) or not (and why), from
/// the frame record's `overlays.nodes`, and holds the record's dots and lines against the answer
/// ([`Marked`]).
fn mark(j: &mut Json, rec: &Json, nodes: &Nodes) -> Marked {
    let m = mark_dots(j, rec);
    let (lines, lines_differ) = mark_lines(j, rec, nodes);
    Marked { dots: m.0, differ: m.1, lines, lines_differ }
}

fn mark_lines(j: &Json, rec: &Json, nodes: &Nodes) -> (usize, Vec<(usize, usize)>) {
    let ix = |v: Option<&Json>| v.and_then(Json::as_u64).map(|i| i as usize);
    let pair = |v: Option<&Json>| v.and_then(Json::as_array).and_then(|p| Some([p.first()?.as_f64()?, p.get(1)?.as_f64()?]));
    let near = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).abs() <= PIXEL_TOLERANCE && (a[1] - b[1]).abs() <= PIXEL_TOLERANCE;
    let pixel: BTreeMap<usize, [f64; 2]> = j.get("nodes").and_then(Json::as_array).map(|a| a.iter().filter_map(|n| Some((ix(n.get("i"))?, pair(n.get("pixel"))?))).collect()).unwrap_or_default();
    // The answer's links: (a, b) -> (kind, length, bound).
    let links: BTreeMap<(usize, usize), (&str, f64, Option<f64>)> = j
        .get("links")
        .and_then(Json::as_array)
        .map(|a| a.iter().filter_map(|l| Some(((ix(l.get("a"))?, ix(l.get("b"))?), (l.get("kind")?.as_str()?, l.get("length")?.as_f64()?, l.get("bound").and_then(Json::as_f64))))).collect())
        .unwrap_or_default();
    let drawn: Vec<usize> = rec.get("pixels").and_then(Json::as_array).map(|a| a.iter().filter_map(|t| ix(t.as_array()?.first())).collect()).unwrap_or_default();
    let mut seen = Vec::new();
    let mut differ = Vec::new();
    let recorded = rec.get("lines").and_then(Json::as_array).unwrap_or(&[]);
    for t in recorded {
        let t = t.as_array().unwrap_or(&[]);
        let num = |k: usize| t.get(k).and_then(Json::as_f64);
        let (Some(a), Some(b)) = (ix(t.first()), ix(t.get(1))) else {
            differ.push((usize::MAX, usize::MAX));
            continue;
        };
        let ends = match (num(3), num(4), num(5), num(6)) {
            (Some(fx), Some(fy), Some(tx), Some(ty)) => Some(([fx, fy], [tx, ty])),
            _ => None,
        };
        let kind = t.get(2).and_then(Json::as_str).and_then(link_kind);
        let ok = match (links.get(&(a, b)), kind, ends, pixel.get(&a), pixel.get(&b)) {
            (Some(&(want, length, bound)), Some(kind), Some((from, to)), Some(&pa), Some(&pb)) => {
                want == kind && near(from, pa) && near(to, pb) && check_links(nodes, &[Link { a, b, kind, length, bound }]).is_ok()
            }
            _ => false,
        };
        if ok {
            seen.push((a, b));
        } else {
            differ.push((a, b));
        }
    }
    // A link of the answer with both ends drawn is drawn.
    differ.extend(links.keys().copied().filter(|(a, b)| drawn.contains(a) && drawn.contains(b) && !seen.contains(&(*a, *b))));
    (recorded.len(), differ)
}

fn mark_dots(j: &mut Json, rec: &Json) -> (usize, Vec<usize>) {
    let ix = |v: &Json| v.as_u64().map(|i| i as usize);
    let at = |t: &Json, k: usize| t.as_array().and_then(|a| a.get(k)).cloned();
    let dots: BTreeMap<usize, (f64, f64)> = rec
        .get("pixels")
        .and_then(Json::as_array)
        .map(|a| a.iter().filter_map(|t| Some((ix(&at(t, 0)?)?, (at(t, 1)?.as_f64()?, at(t, 2)?.as_f64()?)))).collect())
        .unwrap_or_default();
    let not: BTreeMap<usize, String> = rec
        .get("not_drawn")
        .and_then(Json::as_array)
        .map(|a| a.iter().filter_map(|t| Some((ix(&at(t, 0)?)?, at(t, 1)?.as_str()?.to_owned()))).collect())
        .unwrap_or_default();
    let labelled: Vec<usize> = rec.get("labels").and_then(|l| l.get("nodes_placed")).and_then(Json::as_array).map(|a| a.iter().filter_map(ix).collect()).unwrap_or_default();
    let mut seen = Vec::new();
    let mut differ = Vec::new();
    if let Json::Obj(fields) = j {
        for (k, v) in fields.iter_mut() {
            let (true, Json::Arr(list)) = (k == "nodes", v) else { continue };
            for n in list {
                let Some(i) = n.get("i").and_then(ix) else { continue };
                if let Some(&(x, y)) = dots.get(&i) {
                    let got = n.get("pixel").and_then(Json::as_array).and_then(|p| Some((p.first()?.as_f64()?, p.get(1)?.as_f64()?)));
                    // (The record's is a painted quad's centre: within [`PIXEL_TOLERANCE`].)
                    if !got.is_some_and(|(a, b)| (a - x).abs() <= PIXEL_TOLERANCE && (b - y).abs() <= PIXEL_TOLERANCE) {
                        differ.push(i);
                    }
                    seen.push(i);
                    n.set("drawn", Json::from(true));
                    n.set("hidden", Json::from("unknown"));
                    n.set("labelled", Json::from(labelled.contains(&i)));
                } else {
                    n.set("drawn", Json::from(false));
                    n.set("not_drawn", not.get(&i).map_or(Json::from("not_shown"), |w| Json::from(w.as_str())));
                }
            }
        }
    }
    differ.extend(dots.keys().filter(|i| !seen.contains(i)));
    (dots.len(), differ)
}

/// The call with a picture: the frame is asked of the engine with the nodes overlay, and the
/// answer made at the view the engine drew with, checked against what it drew.
pub fn picture(tools: &crate::tools::Tools, session: &specula_protocol::SessionInfo, ask: &Ask, person: &PersonPart, nodes: Nodes) -> Result<ToolOutput, Refusal> {
    // (Cut to the ceiling before the frame is asked: what is drawn is what is answered.)
    let ask = &fit(&nodes, ask, ANSWER_BYTES);
    let (Some(pic), Some(view)) = (&ask.picture, &ask.view) else {
        return Err(("invalid_argument", "'picture' needs a camera: 'eye' and 'target'".into(), vec![]));
    };
    let cam = view.camera;
    let mut args = Json::obj([
        ("eye", nums(&[cam.eye.x, cam.eye.y, cam.eye.z].map(f64::from))),
        ("target", nums(&[cam.target.x, cam.target.y, cam.target.z].map(f64::from))),
        ("width", Json::from(view.width)),
        ("height", Json::from(view.height)),
        ("form", Json::from(pic.form.as_str())),
    ]);
    match cam.projection {
        Projection::Ortho { height_m } => args.set("ortho", Json::obj([("height_m", Json::from(height_m))])),
        Projection::Perspective => args.set("fov_y_deg", Json::from(cam.fov_y_deg)),
    };
    let mut frame = crate::tools::parse_frame(&args).map_err(|m| ("invalid_argument", m, vec![]))?;
    let overlay = Arc::new(NodesOverlay { entity: pic.entity.clone(), recipe: ask.recipe.clone(), params: ask.params.clone(), seed: ask.seed, nodes, ask: ask.clone(), fault: Fault::None });
    frame.overlays.max_labels = MAX_LABELS;
    frame.overlays.nodes = Some(overlay.clone());
    let out = tools.send(session, crate::tools::Command::Frame(frame));
    if out.is_error {
        return Ok(out);
    }
    let failed = |w: &str| ("picture_failed", format!("the frame came back without {w}"), vec![]);
    let packet = out.content.iter().find_map(|c| if let specula_protocol::Content::Text(t) = c { Json::parse(t).ok() } else { None }).ok_or_else(|| failed("a packet"))?;
    let rec = packet.get("overlays").and_then(|o| o.get("nodes")).ok_or_else(|| failed("its nodes overlay"))?;
    if let Some(r) = rec.get("refused") {
        let code = r.get("code").and_then(Json::as_str).and_then(|c| DRAW_REFUSALS.into_iter().find(|k| *k == c)).unwrap_or("picture_failed");
        let mut fields = vec![("entity", Json::from(pic.entity.as_str()))];
        fields.extend(REFUSAL_FIELDS.into_iter().filter_map(|k| Some((k, r.get(k)?.clone()))));
        return Err((code, r.get("message").and_then(Json::as_str).unwrap_or("").to_owned(), fields));
    }
    let drawn_view = rec.get("view").and_then(view_from).ok_or_else(|| failed("the view it drew with"))?;
    let mut j = answer(&overlay.nodes, &Ask { view: Some(drawn_view), ..ask.clone() }, Fault::None);
    let m = mark(&mut j, rec, &overlay.nodes);
    j.set("recipe", Json::from(ask.recipe.as_str()));
    j.set("part", Json::from(person.part.as_str()));
    j.set("path", Json::from(person.path.as_str()));
    j.set(
        "one_source",
        Json::obj([
            ("dots", Json::from(m.dots)),
            ("at_their_answer_pixel", Json::from(m.dots - m.differ.len().min(m.dots))),
            ("differ", Json::arr(m.differ.iter().map(|i| Json::from(*i)))),
            ("lines", Json::from(m.lines)),
            ("lines_differ", Json::arr(m.lines_differ.iter().take(MAX_LINKS).map(|(a, b)| Json::arr([Json::from(*a), Json::from(*b)])))),
            ("dots_from", Json::from("each dot's painted quad, at its node's answer pixel")),
            ("lines_from", Json::from("each drawn line a shown link of the answer (pair and kind, from the data), its ends at its two nodes' answer pixels; each shown link with both ends drawn, drawn")),
        ]),
    );
    let mut pic_json = rec.clone();
    for k in ["pixels", "lines", "not_drawn", "view"] {
        if let Json::Obj(f) = &mut pic_json {
            f.retain(|(n, _)| n != k);
        }
    }
    pic_json.set("form", Json::from(pic.form.as_str()));
    pic_json.set("drawn_by", Json::from("the frame record (the packet's overlays.nodes); each node's drawn, hidden and labelled are its"));
    for k in ["image", "packet"] {
        if let Some(v) = packet.get(k) {
            pic_json.set(k, v.clone());
        }
    }
    j.set("picture", pic_json);
    let mut content = vec![specula_protocol::Content::Text(j.to_string())];
    content.extend(out.content.into_iter().filter(|c| matches!(c, specula_protocol::Content::Image { .. })));
    Ok(ToolOutput { content, is_error: false })
}

/// The tool's schema.
pub fn definitions() -> Vec<ToolDef> {
    let s = |d: &str, max: usize| Json::obj([("type", Json::from("string")), ("maxLength", Json::from(max)), ("description", Json::from(d))]);
    let int = |d: &str, lo: usize, hi: usize| Json::obj([("type", Json::from("integer")), ("minimum", Json::from(lo)), ("maximum", Json::from(hi)), ("description", Json::from(d))]);
    let num = |d: &str, lo: f64, hi: f64| Json::obj([("type", Json::from("number")), ("minimum", Json::from(lo)), ("maximum", Json::from(hi)), ("description", Json::from(d))]);
    // (Each coordinate within ±MAX_COORD, as `check_point` holds every position argument.)
    let most = f64::from(crate::world::MAX_COORD);
    let vec3 = |d: &str| {
        let item = Json::obj([("type", Json::from("number")), ("minimum", Json::from(-most)), ("maximum", Json::from(most))]);
        Json::obj([("type", Json::from("array")), ("items", item), ("minItems", Json::from(3)), ("maxItems", Json::from(3)), ("description", Json::from(d))])
    };
    let params = Json::obj([
        ("type", Json::from("object")),
        ("maxProperties", Json::from(crate::world::MAX_MODEL_PARAMS)),
        ("propertyNames", Json::obj([("type", Json::from("string")), ("pattern", Json::from("^[A-Za-z0-9_]{1,64}$"))])),
        ("additionalProperties", Json::obj([("type", Json::from("number")), ("minimum", Json::from(-1.0e9)), ("maximum", Json::from(1.0e9))])),
        ("description", Json::from("The recipe's parameter values, as model_build's (checked the same way, before the recipe is read)")),
    ]);
    let kinds = Json::obj([
        ("type", Json::from("array")),
        ("items", Json::obj([("type", Json::from("string")), ("enum", Json::arr(KINDS.map(|k| Json::from(kind_word(k)))))])),
        ("minItems", Json::from(1)),
        ("maxItems", Json::from(KINDS.len())),
        ("uniqueItems", Json::from(true)),
        ("description", Json::from("Only nodes of these kinds")),
    ]);
    let ortho = Json::obj([
        ("type", Json::from("object")),
        ("properties", Json::obj([("height_m", num("Metres of the view's height", 0.01, 1.0e5))])),
        ("description", Json::from("{height_m}: an orthographic camera (with eye and target)")),
    ]);
    let props = vec![
        ("recipe", s("A recipe file under the assets root whose part is a person ({\"op\": \"homo\"})", MAX_PATH)),
        ("params", params),
        ("seed", int("The seed, as model_build's (default: the recipe's own); a picture's entity must be built at the same", 0, crate::world::MAX_MODEL_SEED as usize)),
        ("part", s("The person part, when the recipe has several", MAX_WORD)),
        ("kinds", kinds),
        ("bone", s("Only nodes on this bone (its name)", MAX_WORD)),
        ("prefix", s("Only nodes whose name starts with this", vinculum::MAX_NAME)),
        ("max_nodes", int("Nodes listed, 0..256 (default 48 concise, 256 detailed); the rest counted by bone", 0, MAX_NODES)),
        ("max_links", int("Links listed, 0..512 (default 72 concise, 512 detailed); the rest counted by bone", 0, MAX_LINKS)),
        ("response_format", Format::schema()),
        ("eye", vec3("Camera position (with target): in the model's frame without 'picture', in the world's with it (the entity's transform then applies to the nodes); the answer's view.frame says which. Each node gets its pixel")),
        ("target", vec3("Point the camera looks at (with eye; must differ from eye), in the same frame as eye")),
        ("fov_y_deg", num("Vertical field of view, 10..120 (default 50)", 10.0, 120.0)),
        ("ortho", ortho),
        ("width", int("Image width 64..2048 (default 960)", 64, 2048)),
        ("height", int("Image height 64..2048 (default 540)", 64, 2048)),
        (
            "picture",
            Json::obj([
                ("type", Json::from("object")),
                (
                    "properties",
                    Json::obj([
                        ("entity", s("Path of a model entity built from this recipe and params, at rest (e.g. /man)", MAX_PATH)),
                        ("form", Json::obj([("type", Json::from("string")), ("enum", Json::arr(FORMS.map(Json::from))), ("description", Json::from("The form view under the nodes (default clay)"))])),
                    ]),
                ),
                ("required", Json::arr([Json::from("entity")])),
                ("description", Json::from("With eye and target: also takes a sight_frame of the entity with the nodes drawn on it (dots, links, at most 64 labels); each node is then marked drawn or why not, from the frame record")),
            ]),
        ),
    ];
    vec![ToolDef {
        name: "sight_nodes".into(),
        description: "A person recipe's named nodes as numbers (NERVUS.md, the nodes view): joints, landmarks, places and each \
                      station's ring of rays, placed on the body's true surface from its field (no mesh), each with its point \
                      (each coordinate a reading with its bound) or why it was not placed (a code with its numbers); links from \
                      the skeleton and the rings (bone, parent, ring) with their lengths and bounds; buried rays apart. At rest \
                      only: a recipe with a rig, or a person part moved in the model, is refused by name. With eye and target \
                      (sight_frame's camera arguments: in the model's frame, or the world's with 'picture') each node gets its \
                      pixel and depth. At most 256 nodes and 512 links, the rest counted by bone; filter by kinds, bone or name \
                      prefix. The answer's text is at most 196,608 bytes: past it, nodes and links are cut from the end (the \
                      'cut' says so). Every bound is written rounded up to three significant digits. Placed on your \
                      connection's thread (about 9,000 field readings). With 'picture': {entity} the same call takes a \
                      sight_frame of that model entity (clay by default) with the nodes drawn as dots, the links as lines and \
                      at most 64 labels, at the entity's world matrix; every node says whether it was drawn, from the frame \
                      record (hidden by the surface: not yet known)."
            .into(),
        input_schema: Json::obj([("type", Json::from("object")), ("properties", Json::obj(props)), ("required", Json::arr([Json::from("recipe")]))]),
    }]
}

#[cfg(test)]
mod tests;
