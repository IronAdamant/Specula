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
//!   `parent` (a bone's head joint to its parent's tail joint, where the two points differ),
//!   `ring` (rays `k` and `k + 1` of one station, both placed; the ring is closed only when every
//!   ray of the station is placed), and `feature` (FABRICA, "Features at the nodes"; NERVUS
//!   section 3: a child of a plan, to the last earlier node of its own feature, the same parent and
//!   its name the same but for its last word, else to its parent: a feature's points in plan
//!   order, a digit's joints in order). Only placed nodes are linked, but for a `feature` link,
//!   which may end at a node asked only: its length is then between the drawn places (an asked
//!   point for such an end), `asked: true`, with no bound (the plan's length, never a reading).
//!   A placed link's length is read from its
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
//!   dots joined by a chain within [`DOT_RADIUS`] of each other one group with one label of their
//!   indices (`"343+344"`; each node names its `group`, listed once in the record's `together`,
//!   and at most [`COINCIDES_LISTS`] others in `coincides_with`), every other dot labelled `"i last_segment"`
//!   (`picture.labels`: `short`, `full` or `index`), at most [`MAX_LABELS`] labels laid out by
//!   [`layout`] so that none covers a dot or another label, with a leader line where a label is
//!   not beside its dot; where no box is free, the index alone, else nothing, and the node says
//!   `labelled: false` and `label_why` (`no_room`, `max_labels`). `one_source` reads the boxes
//!   and leaders as painted. Not drawn, and listed with why: a node not placed, behind the camera,
//!   or off the frame; a link with an end not drawn.
//! - **Asked only** (FABRICA, "Features at the nodes", build item 4): a node in numbers only
//!   (`Why::InNumbersOnly`) or an extreme not read (`Why::NotRead`) is listed with its asked point
//!   (`asked_at`), `drawn_as: "hollow"`, its parent and numbers (each with its unit, source and
//!   source range as fields: FABRICA section 11, build item (a)), its pixel and depth the asked
//!   point's; drawn as a ring ([`HOLLOW_RADIUS`],
//!   [`HOLLOW_WIDTH`]) at its asked point, through the surface (`hidden: "drawn_through"`); its
//!   label is any node's (the ring says "not got"). The frame record says of each dot `solid` or `hollow`, read off
//!   the painted quad, and `one_source` holds it against the answer. The answer's counts say how
//!   many are `numbers_only` and `not_read`. The view's nodes are the body's followed by those
//!   `homo::plan` emits ([`person_nodes`]).
//! - **Hidden is owed:** section 3 (b) asks for a depth-buffer test with a stated tolerance, read
//!   back off the engine thread (d). Not built: the overlay is drawn on top of everything (an
//!   x-ray, as every overlay) and every drawn node says `hidden: "unknown"`.
//! - **At rest only:** an entity playing an animation is refused (`posed`), as is one whose model
//!   is another recipe or other parameters than the call's, and one whose model is not built yet
//!   (`entity_not_built`, with its `model_state` and what to try).

use crate::response::Format;
use crate::sight::{Camera, Projection};
use crate::sight_overlay::Painter;
use crate::tools::check_keys;
use specula_core::math::{Mat4, Vec3};
use std::sync::Arc;
use specula_core::numerus::{up, Measured};
use specula_core::Json;
use specula_model::nervus::planum::{self, Plan};
use specula_model::nervus::vinculum::{self, Age, Asked, Bad, Compared, Count, Flag, Got, Kind, Miss, Nodes, Number, ParentMiss, Placed, RangeKind, Sample, Size, Source, SourceRange, Twin, Why};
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
/// and `one_source`), and each shown node (its marks, `group` and at most [`COINCIDES_LISTS`]
/// others with `coincides_more`, its rows in the record's `together`, `nodes_placed` and
/// `unlabelled`, a pixel the drawn view may give where the model's frame had none) and link (a
/// `lines_differ` pair, its `pixels`).
const PICTURE_FIXED: usize = 16 * 1024;
const PICTURE_PER_NODE: usize = 256;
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
    /// Optional explicit bone pose overrides (`{bone: {rot?, move?}}`) for `homo_body`/`homo_head`/`body_plan`.
    pub pose: Option<BTreeMap<String, inspect::PoseDelta>>,
    /// Follow the live entity's animated/facial pose in `picture` (for `homo_body`/`homo_head`/`body_plan`).
    pub live_pose: bool,
    /// Emit and draw directed rig bone segments + joint pivot rings (`show_skeleton: true`).
    pub show_skeleton: bool,
    /// Draw visual anatomical measurement spans (`show_calipers: true`).
    pub show_calipers: bool,
    /// Semantic map zoom level (`macro` | `region` | `micro`).
    pub zoom: Option<zoom::ZoomLevel>,
    /// Canonical anatomical region name (`face`, `eyes`, `hand_l`, `head_snout`, ...).
    pub region: Option<String>,
    /// Optional 0-based index into `anomalies` to focus at `micro` zoom.
    pub focus_anomaly: Option<usize>,
    /// Requested image width/height/fov for auto-framed `picture` calls without explicit `eye`/`target`.
    pub auto_width: u32,
    pub auto_height: u32,
    pub auto_fov_y_deg: Option<f32>,
    /// Set by [`fit`] where the answer was cut to its ceiling: (the ceiling, bytes; the
    /// `max_nodes` and `max_links` asked).
    pub trimmed: Option<(usize, usize, usize)>,
}

/// The picture asked with the numbers: a model entity's path and the form view to draw it in.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub entity: String,
    pub form: String,
    /// How a node's label reads in the picture (the answer keeps full names either way).
    pub labels: LabelWords,
    /// Pack primary frame + up to `K` (`0..=4`) triggered anomaly `micro` close-up tiles into one
    /// `<= 2048x2048` contact sheet PNG.
    pub auto_closeups: u8,
}

/// A label's words in the picture: `short` (`"332 menton"`: the index and the name's last
/// segment, the default), `full` (`"332 head.face.menton"`) or `index` (`"332"`). A group of
/// nodes at one place is labelled by its indices (`"343+344"`) in every mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LabelWords {
    #[default]
    Short,
    Full,
    Index,
}

/// The words [`LabelWords`] is asked by.
pub const LABEL_WORDS: [&str; 3] = ["short", "full", "index"];

/// The form views a picture may be drawn in (`sight_frame`'s `form`, plus `"world"` for normal lit render).
pub const FORMS: [&str; 5] = ["clay", "normals", "curvature", "stripes", "world"];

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
    "recipe", "params", "seed", "part", "kinds", "bone", "prefix", "max_nodes", "max_links", "response_format", "eye", "target", "fov_y_deg", "ortho", "width", "height", "picture", "pose", "live_pose", "show_skeleton", "show_calipers", "zoom", "region", "focus_anomaly",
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
        let zoom = match word(args, "zoom", 16)?.as_deref() {
            None => None,
            Some(z) => Some(zoom::ZoomLevel::parse(z).ok_or_else(|| format!("'zoom' is one of {}", zoom::ZOOM_LEVELS.join(", ")))?),
        };
        let region = word(args, "region", 32)?;
        if let Some(ref r) = region {
            if !zoom::is_known_region(r) {
                return Err(format!("unknown 'region' '{}'", crate::bounds::echo(r)));
            }
        }
        let focus_anomaly = match args.get("focus_anomaly") {
            None | Some(Json::Null) => None,
            Some(v) => match v.as_u64() {
                Some(n) if (n as usize) < specula_model::nervus::anomalies::MAX_ANOMALIES => Some(n as usize),
                _ => return Err(format!("'focus_anomaly' must be a whole number from 0 to {}", specula_model::nervus::anomalies::MAX_ANOMALIES - 1)),
            },
        };
        let pic_auto_closeups = args
            .get("picture")
            .and_then(|p| p.get("auto_closeups"))
            .and_then(Json::as_u64)
            .unwrap_or(0);
        let auto_frame_requested = zoom.is_some() || region.is_some() || focus_anomaly.is_some() || pic_auto_closeups > 0;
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
            (None, None) if auto_frame_requested && ortho.is_none() => None,
            (None, None) if fov.is_none() && ortho.is_none() && args.get("width").is_none() && args.get("height").is_none() => None,
            _ => return Err("a camera needs both 'eye' and 'target' (with 'fov_y_deg' or 'ortho', 'width' and 'height' optional)".into()),
        };
        let mut live_pose = crate::tools::bool_arg(args, "live_pose")?.unwrap_or(false);
        let mut show_skeleton = crate::tools::bool_arg(args, "show_skeleton")?.unwrap_or(false);
        let mut show_calipers = crate::tools::bool_arg(args, "show_calipers")?.unwrap_or(false);
        let pose = match args.get("pose").filter(|v| !v.is_null()) {
            None => None,
            Some(pv) => {
                let pairs = pv.as_object().ok_or("'pose' must be an object mapping bone names to {rot?, move?}")?;
                if pairs.len() > 64 {
                    return Err(format!("'pose' has {} bones; at most 64", pairs.len()));
                }
                let mut map = BTreeMap::new();
                for (bname, bval) in pairs {
                    if bname.is_empty() || bname.len() > MAX_WORD {
                        return Err(format!("'pose' bone name is {} bytes: 1 to {MAX_WORD}", bname.len()));
                    }
                    check_keys(bval, &format!("pose.{bname}"), &[&["rot", "move"]])?;
                    let mut delta = inspect::PoseDelta::default();
                    if let Some(rv) = bval.get("rot").filter(|v| !v.is_null()) {
                        let arr = rv.as_array().filter(|a| a.len() == 3).ok_or(format!("'pose.{bname}.rot' must be [rx, ry, rz] degrees"))?;
                        for (k, x) in arr.iter().enumerate() {
                            let n = x.as_f64().filter(|n| n.is_finite() && (-360.0..=360.0).contains(n)).ok_or(format!("'pose.{bname}.rot[{k}]' must be -360..360"))?;
                            delta.rot_deg[k] = n as f32;
                        }
                    }
                    if let Some(mv) = bval.get("move").filter(|v| !v.is_null()) {
                        let arr = mv.as_array().filter(|a| a.len() == 3).ok_or(format!("'pose.{bname}.move' must be [tx, ty, tz] metres"))?;
                        for (k, x) in arr.iter().enumerate() {
                            let n = x.as_f64().filter(|n| n.is_finite() && (-2.0..=2.0).contains(n)).ok_or(format!("'pose.{bname}.move[{k}]' must be -2..2"))?;
                            delta.mov_m[k] = n as f32;
                        }
                    }
                    map.insert(bname.clone(), delta);
                }
                Some(map)
            }
        };
        let picture = match args.get("picture").filter(|v| !v.is_null()) {
            None => None,
            Some(p) => {
                check_keys(p, "'picture'", &[&["entity", "form", "labels", "show_skeleton", "show_calipers", "live_pose", "auto_closeups"]])?;
                let entity = word(p, "entity", MAX_PATH)?.ok_or("'picture' needs 'entity': the path of a model entity built from this recipe (e.g. /man)")?;
                let form = word(p, "form", 16)?.unwrap_or_else(|| "clay".into());
                if !FORMS.contains(&form.as_str()) {
                    return Err(format!("'picture.form' is one of {}", FORMS.join(", ")));
                }
                let labels = match word(p, "labels", 8)?.as_deref() {
                    None | Some("short") => LabelWords::Short,
                    Some("full") => LabelWords::Full,
                    Some("index") => LabelWords::Index,
                    Some(_) => return Err(format!("'picture.labels' is one of {}", LABEL_WORDS.join(", "))),
                };
                let auto_closeups = match p.get("auto_closeups") {
                    None | Some(Json::Null) => 0u8,
                    Some(v) => match v.as_u64() {
                        Some(n) if n <= 4 => n as u8,
                        _ => return Err("'picture.auto_closeups' must be a whole number from 0 to 4".into()),
                    },
                };
                if let Some(v) = crate::tools::bool_arg(p, "show_skeleton")? {
                    show_skeleton |= v;
                }
                if let Some(v) = crate::tools::bool_arg(p, "show_calipers")? {
                    show_calipers |= v;
                }
                if let Some(v) = crate::tools::bool_arg(p, "live_pose")? {
                    live_pose |= v;
                }
                if view.is_none() && !auto_frame_requested {
                    return Err("'picture' needs a camera: 'eye' and 'target' (with 'fov_y_deg' or 'ortho'), or 'zoom'/'region'/'focus_anomaly'".into());
                }
                Some(Picture { entity, form, labels, auto_closeups })
            }
        };
        Ok(Ask {
            recipe,
            params,
            seed,
            part,
            kinds,
            bone,
            prefix,
            max_nodes,
            max_links,
            format,
            view,
            picture,
            pose,
            live_pose,
            show_skeleton,
            show_calipers,
            zoom,
            region,
            focus_anomaly,
            auto_width: width,
            auto_height: height,
            auto_fov_y_deg: fov,
            trimmed: None,
        })
    }

    fn passes(&self, p: &Placed) -> bool {
        self.kinds.as_ref().is_none_or(|k| k.contains(&p.node.kind)) && self.bone.as_ref().is_none_or(|b| *b == p.node.bone) && self.prefix.as_ref().is_none_or(|x| p.node.name.starts_with(x.as_str()))
    }
}

pub(crate) type Refusal = (&'static str, String, Vec<(&'static str, Json)>);

/// Unified `sight_nodes` dispatcher: supports modern `homo_body`, `homo_head`, and `body_plan`
/// recipes (unrigged or rigged, rest or posed, with `show_skeleton` / `show_calipers` / `live_pose`)
/// while preserving legacy unrigged `{"op": "homo"}` bit-identically.
pub fn dispatch(
    tools: &crate::tools::Tools,
    session: &specula_protocol::SessionInfo,
    ask: &Ask,
    text: &str,
    recipe: &specula_model::Recipe,
    style: &specula_model::Style,
) -> Result<ToolOutput, Refusal> {
    if let Some(modern) = inspect::inspect_recipe(text, ask, style)? {
        return if ask.picture.is_some() {
            inspect::picture_modern(tools, session, ask, modern)
        } else {
            Ok(inspect::answer_modern(&modern, ask))
        };
    }
    let refs: Vec<(&str, f64)> = ask.params.iter().map(|(k, v)| (k.as_str(), *v)).collect();
    match specula_model::recipe::persons(recipe, &refs, ask.seed, style) {
        Ok(found) if ask.picture.is_some() => {
            let (person, nodes) = person_nodes(ask, &found)?;
            picture(tools, session, ask, person, nodes)
        }
        Ok(found) => answer_people(ask, &found),
        Err(e) => Err(("recipe_error", format!("{}: {e}", ask.recipe), vec![])),
    }
}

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

/// The person asked for and its placed nodes (refusals as [`answer_people`] gives them): the
/// body's nodes followed by those the human plan emits with the person's own face and fingers
/// (`homo::plan_for`; FABRICA, "Features at the nodes", build items 4, 5 and 23).
pub fn person_nodes<'p>(ask: &Ask, found: &'p Persons) -> Result<(&'p PersonPart, Nodes), Refusal> {
    person_nodes_of(ask, found, None)
}

/// What a plan's refusal is, as a code, and its fields as the refusal carries them (names,
/// counts, measured distances and bounds; a nested reason of the node type in words).
fn plan_fields(r: &planum::Refused) -> (&'static str, Vec<(&'static str, Json)>) {
    use planum::Refused as R;
    let s = |v: &str| Json::from(v);
    match r {
        R::Count { what, index, count, least, most } => ("count", vec![("what", s(what)), ("index", index.map_or(Json::Null, Json::from)), ("count", Json::from(*count)), ("least", Json::from(*least)), ("most", Json::from(*most))]),
        R::TooManyNodes { count, limit } => ("too_many_nodes", vec![("count", Json::from(*count)), ("limit", Json::from(*limit))]),
        R::Normal { normal } => ("normal", vec![("normal", nums(normal))]),
        R::Words => ("words", Vec::new()),
        R::Name { name } => ("name", vec![("name", s(name))]),
        R::Duplicate { name } => ("duplicate", vec![("name", s(name))]),
        R::NoParent { of, parent } => ("no_parent", vec![("of", s(of)), ("parent", s(parent))]),
        R::Kind { name, kind } => ("kind", vec![("name", s(name)), ("kind", s(kind_word(*kind)))]),
        R::Unpaired { name } => ("unpaired", vec![("name", s(name))]),
        R::NoTwinBone { node, bone } => ("no_twin_bone", vec![("node", s(node)), ("bone", s(bone))]),
        R::Twin { node, why } => ("twin", vec![("node", s(node)), ("words", Json::from(format!("{why:?}")))]),
        R::Symmetry { node, twin, point, direction, point_bound, direction_bound } => ("symmetry", vec![("node", s(node)), ("twin", s(twin)), ("point", Json::from(*point)), ("direction", Json::from(*direction)), ("point_bound", Json::from(*point_bound)), ("direction_bound", Json::from(*direction_bound))]),
        R::NoNode { order, name } => ("no_node", vec![("order", Json::from(*order)), ("name", s(name))]),
        R::Order { order, below, above, below_at, above_at } => ("order", vec![("order", Json::from(*order)), ("below", s(below)), ("above", s(above)), ("below_at", Json::from(*below_at)), ("above_at", Json::from(*above_at))]),
        R::Frame { bone, twin_bone, why, ends, axes, bound } => {
            let why = match why {
                planum::FrameWhy::NoSide => "no_side",
                planum::FrameWhy::NotImage => "not_image",
            };
            ("frame", vec![("bone", s(bone)), ("twin_bone", s(twin_bone)), ("why", s(why)), ("ends", Json::from(*ends)), ("axes", Json::from(*axes)), ("bound", Json::from(*bound))])
        }
        R::SecondSide { name, word } => ("second_side", vec![("name", s(name)), ("word", s(word))]),
        R::Point { name, bad } => ("point", vec![("name", s(name)), ("words", Json::from(bad.to_string()))]),
    }
}

/// The person's face refused (`homo::facies::Refused`): the code `face_refused`, and its reason
/// with the refusal's own fields (the dimension's name; the number, its value and range; the
/// relation and its two sides; the menton's bracket, residuals and halvings; a default outside its
/// source range, with the range, its kind and its source).
fn face_refusal(r: &specula_model::homo::facies::Refused) -> Refusal {
    use specula_model::homo::facies::Refused as F;
    let (s, n) = (|v: &str| Json::from(v), |v: f64| Json::from(v));
    let fields = match r {
        F::Dimension { name } => vec![("reason", s("dimension")), ("name", s(name))],
        F::Range { feature, number, value, least, most } => vec![("reason", s("range")), ("feature", s(feature)), ("number", s(number)), ("value", n(*value)), ("least", n(*least)), ("most", n(*most))],
        F::Relation { feature, relation, left, right } => vec![("reason", s("relation")), ("feature", s(feature)), ("relation", s(relation)), ("left", n(*left)), ("right", n(*right))],
        F::Menton { length, lo, hi, h_lo, h_hi, halvings } => vec![("reason", s("menton")), ("length", n(*length)), ("lo", n(*lo)), ("hi", n(*hi)), ("h_lo", n(*h_lo)), ("h_hi", n(*h_hi)), ("halvings", Json::from(*halvings))],
        F::NoHead => vec![("reason", s("no_head"))],
        F::Source { feature, number, value, least, most, kind, source } => {
            let mut f = vec![("reason", s("source_range")), ("feature", s(feature)), ("number", s(number)), ("value", n(*value)), ("least", n(*least)), ("most", n(*most)), ("kind", s(kind.code())), ("source", s(source))];
            match kind {
                RangeKind::Human { sample } => f.push(("sample", s(sample))),
                RangeKind::Spread { points } => f.push(("points", Json::from(*points as usize))),
            }
            f
        }
    };
    ("face_refused", format!("the person's face: {r}"), fields)
}

/// The person's fingers refused (`homo::manus::Refused`): the code `hand_refused`, and its reason
/// with the refusal's own fields (the dimension's name; the bone; the digit, the relation and its
/// two sides).
fn hand_refusal(r: &specula_model::homo::manus::Refused) -> Refusal {
    use specula_model::homo::manus::Refused as H;
    let s = |v: &str| Json::from(v);
    let fields = match r {
        H::Dimension { name } => vec![("reason", s("dimension")), ("name", s(name))],
        H::NoHand { bone } => vec![("reason", s("no_hand")), ("bone", s(bone))],
        H::Relation { digit, relation, left, right } => vec![("reason", s("relation")), ("digit", s(digit)), ("relation", s(relation)), ("left", Json::from(*left)), ("right", Json::from(*right))],
    };
    ("hand_refused", format!("the person's fingers: {r}"), fields)
}

/// The person's toes refused (`homo::pes::Refused`): the code `foot_refused`, and its reason with
/// the refusal's own fields (the dimension's name; the bone; where, the relation and its two
/// sides).
fn foot_refusal(r: &specula_model::homo::pes::Refused) -> Refusal {
    use specula_model::homo::pes::Refused as P;
    let s = |v: &str| Json::from(v);
    let fields = match r {
        P::Dimension { name } => vec![("reason", s("dimension")), ("name", s(name))],
        P::NoFoot { bone } => vec![("reason", s("no_foot")), ("bone", s(bone))],
        P::Relation { digit, relation, left, right } => vec![("reason", s("relation")), ("digit", s(digit)), ("relation", s(relation)), ("left", Json::from(*left)), ("right", Json::from(*right))],
    };
    ("foot_refused", format!("the person's toes: {r}"), fields)
}

/// [`person_nodes`] with the plan given (the tests' seam: no agent passes a plan).
#[cfg(test)]
pub fn person_nodes_planned<'p>(ask: &Ask, found: &'p Persons, plan: &Plan) -> Result<(&'p PersonPart, Nodes), Refusal> {
    person_nodes_of(ask, found, Some(plan))
}

/// The person asked for and its nodes under `given`, or under the human plan with that person's
/// face and fingers.
fn person_nodes_of<'p>(ask: &Ask, found: &'p Persons, given: Option<&Plan>) -> Result<(&'p PersonPart, Nodes), Refusal> {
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
    let human;
    let plan = match given {
        Some(p) => p,
        None => {
            human = specula_model::homo::plan_for(&person.homo).map_err(|r| match r {
                specula_model::homo::PlanRefused::Face(f) => face_refusal(&f),
                specula_model::homo::PlanRefused::Hand(h) => hand_refusal(&h),
                specula_model::homo::PlanRefused::Foot(f) => foot_refusal(&f),
            })?;
            &human
        }
    };
    let nodes = vinculum::of_homo_planned(&person.homo, plan, &vinculum::BANDS).map_err(|r| {
        let code = match &r {
            vinculum::Refused::Bands(_) => "bands",
            vinculum::Refused::Duplicate { .. } => "duplicate",
            vinculum::Refused::Body(_) => "body",
            vinculum::Refused::Twin { .. } => "twin",
            vinculum::Refused::Plan(_) => "plan",
        };
        let mut fields = vec![("reason", Json::from(code))];
        if let vinculum::Refused::Twin { node, index, twin, why } = &r {
            fields.extend([("node", Json::from(node.as_str())), ("index", Json::from(*index)), ("twin", Json::from(twin.as_str())), ("twin_miss", Json::from(why.code()))]);
        }
        if let vinculum::Refused::Plan(p) = &r {
            let (code, plan) = plan_fields(p);
            fields.push(("plan_refused", Json::from(code)));
            fields.push(("plan", Json::obj(plan)));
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
    /// A node asked and not placed drawn as a solid dot (build item 4's seed).
    HollowSolid,
    /// A node asked and not placed drawn at its parent's pixel (build item 4's seed).
    HollowAtParent,
    /// The record's facts never count a label covering a dot (review 15's seed c).
    NeverCover,
    /// The record's facts never count a label away from its dot with no leader (review 15's
    /// seed d).
    NeverMissingLeader,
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

/// A node asked and not placed (in numbers only, or an extreme not read): its asked point, body
/// frame. Drawn hollow at it; never a reading.
pub fn asked_only(p: &Placed) -> Option<[f64; 3]> {
    match &p.got {
        Got::NotPlaced(Why::InNumbersOnly { at } | Why::NotRead { at }) => Some(*at),
        _ => None,
    }
}

/// Where a node is drawn: its point where placed, else its asked point where it is asked only.
fn spot(p: &Placed) -> Option<[f64; 3]> {
    point_of(p).map(|(v, _)| v).or_else(|| asked_only(p))
}

/// The node a child is linked to by a `feature` link (module doc): the last earlier node of its
/// own feature (the same parent, and its name the same but for its last word), else its parent.
fn feature_from(nodes: &Nodes, i: usize) -> Option<usize> {
    let n = &nodes.nodes[i].node;
    let parent = n.parent.as_deref()?;
    let group = |name: &str| name.rsplit_once('.').map(|(g, _)| g.to_owned());
    let own = group(&n.name);
    (0..i)
        .rev()
        .find(|&j| {
            let m = &nodes.nodes[j].node;
            m.parent.as_deref() == Some(parent) && group(&m.name) == own
        })
        .or_else(|| (0..i).rev().find(|&j| nodes.nodes[j].node.name == parent))
}

/// One link, from data.
#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub a: usize,
    pub b: usize,
    pub kind: &'static str,
    pub length: f64,
    pub bound: Option<f64>,
    /// An end is an asked point, not a reading (a `feature` link to a node asked only): the
    /// length is the plan's, between asked points, and has no bound.
    pub asked: bool,
}

fn link(points: &[Option<Point>], a: usize, b: usize, kind: &'static str) -> Link {
    let (Some((p, ep)), Some((q, eq))) = (points[a], points[b]) else {
        // (Only a seeded fault links an unplaced end: no length is read.)
        return Link { a, b, kind, length: f64::NAN, bound: None, asked: false };
    };
    let d = [p[0] - q[0], p[1] - q[1], p[2] - q[2]];
    let length = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    let bound = (0..3).map(|k| Some(ep[k]? + eq[k]?)).collect::<Option<Vec<f64>>>().map(|s| up((s[0] * s[0] + s[1] * s[1] + s[2] * s[2]).sqrt() + 8.0 * f64::EPSILON * length, 2));
    Link { a, b, kind, length, bound, asked: false }
}

/// A `feature` link: as [`link`] where both ends are placed; else between the two ends' drawn
/// places (an asked point for an end asked only), with no bound and `asked` said.
fn feature_link(nodes: &Nodes, points: &[Option<Point>], a: usize, b: usize) -> Option<Link> {
    if points[a].is_some() && points[b].is_some() {
        return Some(link(points, a, b, "feature"));
    }
    let (p, q) = (spot(&nodes.nodes[a])?, spot(&nodes.nodes[b])?);
    let d = [p[0] - q[0], p[1] - q[1], p[2] - q[2]];
    Some(Link { a, b, kind: "feature", length: (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt(), bound: None, asked: true })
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
    // A child to the node before it in its feature, or to its parent (module doc).
    for i in 0..nodes.nodes.len() {
        if let Some(l) = feature_from(nodes, i).and_then(|a| feature_link(nodes, &points, a, i)) {
            out.push(l);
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
        let placed = point_of(a).is_some() && point_of(b).is_some();
        let feature = l.kind == "feature" && spot(a).is_some() && spot(b).is_some() && l.asked == !placed && (placed || l.bound.is_none());
        if !placed && !feature {
            return Err(format!("a {} link to an unplaced node: {} - {}", l.kind, a.node.name, b.node.name));
        }
        let ok = match l.kind {
            "ring" => match (a.node.station, b.node.station) {
                (Some(x), Some(y)) => a.bone == b.bone && x.index == y.index && (x.ray + 1) % x.rays == y.ray,
                _ => false,
            },
            "bone" => a.node.kind == Kind::Joint && b.node.kind == Kind::Joint && a.bone == b.bone && a.node.t == 0.0 && b.node.t == 1.0,
            "parent" => a.node.kind == Kind::Joint && b.node.kind == Kind::Joint && a.node.t == 1.0 && b.node.t == 0.0 && b.bone.is_some_and(|c| nodes.bones[c].parent == a.bone),
            "feature" => feature_from(nodes, l.b) == Some(l.a),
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
    ["bone", "parent", "ring", "feature"].into_iter().find(|k| *k == word)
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
        Bad::Range { index } => Json::obj([("bad", Json::from("range")), ("index", Json::from(*index))]),
        Bad::Sample { index } => Json::obj([("bad", Json::from("sample")), ("index", Json::from(*index))]),
        Bad::Unsampled { index, id } => Json::obj([("bad", Json::from("unsampled")), ("index", Json::from(*index)), ("id", Json::from(id.as_str()))]),
        Bad::Extension { index } => Json::obj([("bad", Json::from("extension")), ("index", Json::from(*index))]),
        Bad::OtherRows { index, rows, person } => Json::obj([("bad", Json::from("other_rows")), ("index", Json::from(*index)), ("rows", Json::from(rows.code())), ("person", Json::from(person.code()))]),
        Bad::NonCommercial { index, id } => Json::obj([("bad", Json::from("non_commercial")), ("index", Json::from(*index)), ("id", Json::from(id.as_str()))]),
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
        Why::NotRead { at } => f.push(("at", nums(at))),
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

/// What a picture adds to an ask's answer, held as at most: charged for the nodes and links the
/// ask shows (no more than its limits, no more than pass its filters, a link only with both its
/// ends shown), never for its limits alone (a head of 67 nodes is not charged for 256).
pub(crate) fn picture_share(nodes: &Nodes, a: &Ask, all_links: &[Link]) -> usize {
    if a.picture.is_none() {
        return 0;
    }
    let c = choose(nodes, a, all_links);
    PICTURE_FIXED + c.shown.len() * PICTURE_PER_NODE + c.links_shown.len() * PICTURE_PER_LINK
}

/// The ask cut to the answer's ceiling (`ceiling` bytes, with a picture's share held as at most
/// what it adds for what is shown: [`picture_share`]), nodes and links from the end, before
/// anything is drawn (review 5's M3). Each round lowers the limits from what was shown, so every
/// round cuts something shown.
pub fn fit(nodes: &Nodes, ask: &Ask, ceiling: usize) -> Ask {
    let mut a = ask.clone();
    let all_links = links(nodes, Fault::None);
    loop {
        let bytes = answer(nodes, &a, Fault::None).to_string().len() + picture_share(nodes, &a, &all_links);
        if bytes <= ceiling || (a.max_nodes == 0 && a.max_links == 0) {
            return a;
        }
        let keep = |n: usize| ((n as u128 * ceiling as u128 / bytes as u128) as usize).min(n.saturating_sub(1));
        let c = choose(nodes, &a, &all_links);
        a.trimmed = Some((ceiling, ask.max_nodes, ask.max_links));
        a.max_nodes = keep(c.shown.len());
        a.max_links = keep(c.links_shown.len());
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
    if let Some(parent) = &p.node.parent {
        f.push(("parent", Json::from(parent.as_str())));
    }
    if !p.node.numbers.is_empty() {
        f.push(("numbers", Json::arr(p.node.numbers.iter().map(number_json))));
    }
    let asked = asked_only(p);
    if let Some(at) = asked {
        // (Asked, not got: its pixel and depth below are its asked point's, never a reading.)
        f.push(("asked_at", nums(&at)));
        f.push(("drawn_as", Json::from("hollow")));
    }
    if let (Some(view), Some(v)) = (&ask.view, point.map(|(v, _)| v).or(asked)) {
        let (px, depth) = project(view, v);
        let inside = px.is_some_and(|[x, y]| x >= 0.0 && y >= 0.0 && x < view.width as f32 && y < view.height as f32);
        f.push(("pixel", px.map_or(Json::Null, |[x, y]| Json::arr([Json::from(x), Json::from(y)]))));
        f.push(("depth", Json::from(depth)));
        f.push(("in_image", Json::from(inside)));
        // (A node asked only drawn on its parent's dot, within half a pixel: the ring and the dot
        // are one place in the picture, so the answer says which node it covers.)
        if asked.is_some() {
            let parent = p.node.parent.as_ref().and_then(|name| nodes.nodes.iter().position(|q| &q.node.name == name));
            let at_parent = parent.and_then(|k| spot(&nodes.nodes[k]).map(|w| (k, project(view, w).0)));
            if let (Some([x, y]), Some((k, Some([a, b])))) = (px, at_parent) {
                let (dx, dy) = (f64::from(x - a), f64::from(y - b));
                if (dx * dx + dy * dy).sqrt() <= COINCIDE_PX {
                    f.push(("coincides_with", Json::arr([Json::from(k)])));
                }
            }
        }
    }
    Json::obj(f)
}

/// How near, in pixels, a node asked only is drawn to its parent's dot to be said to coincide
/// with it (`coincides_with`): half a pixel, where the two dots are one in the picture.
pub const COINCIDE_PX: f64 = 0.5;

/// A node's named number, its source and its source range as fields.
fn number_json(n: &Number) -> Json {
    let source = match &n.source {
        Source::Corpus(name) => Json::obj([("kind", Json::from("corpus")), ("name", Json::from(name.as_str()))]),
        Source::Filed(id) => Json::obj([("kind", Json::from("filed")), ("id", Json::from(id.as_str()))]),
        Source::Engine => Json::obj([("kind", Json::from("engine"))]),
    };
    let mut f = vec![("name", Json::from(n.name.as_str())), ("value", Json::from(n.value)), ("unit", Json::from(n.unit.name())), ("source", source), ("range", range_json(n))];
    if let Some(s) = &n.sample {
        f.push(("sample", sample_json(s)));
    }
    if !n.compared.is_empty() {
        let record = |c: &Compared| Json::obj([("source", Json::from(c.source.as_str())), ("sample", sample_json(&c.sample)), ("reads", Json::from(c.reads)), ("unit", Json::from(c.unit.name())), ("note", Json::from(c.note.as_str()))]);
        f.push(("compared", Json::arr(n.compared.iter().map(record))));
    }
    // Made from the other sex's rows (FABRICA section 11): whose rows, and the rule as worded (at
    // most `vinculum::MAX_NAME` bytes, the node type's check).
    if let Some(e) = &n.extension {
        f.push(("extension", Json::obj([("rows", Json::from(e.rows.code())), ("rule", Json::from(e.rule.as_str()))])));
    }
    Json::obj(f)
}

/// A filed source's sample (FABRICA section 11, build item (b)) as a fixed handful of fields:
/// the study, the population, whose rows, n by sex (a count, `null` where the source does not
/// give one, or absent), the ages, the statistic and the licence. Every word is bounded by the
/// node type's checks (`vinculum::MAX_NAME` bytes); a number carries at most
/// `vinculum::MAX_COMPARED` records.
fn sample_json(s: &Sample) -> Json {
    let count = |c: Count| match c {
        Count::Of(n) => Json::from(n as usize),
        Count::NotGiven => Json::Null,
        Count::Absent => Json::from(0usize),
    };
    let n = match s.size {
        Size::BySex { men, women } => Json::obj([("men", count(men)), ("women", count(women))]),
        Size::Pooled { n } => Json::obj([("pooled", Json::from(n as usize))]),
        Size::NoPeople => Json::from("no_people"),
    };
    let age = match &s.age {
        Age::Years { least, most } => Json::arr([Json::from(*least as usize), Json::from(*most as usize)]),
        Age::Said(text) => Json::from(text.as_str()),
        Age::NotGiven => Json::Null,
    };
    Json::obj([
        ("study", Json::from(s.study.as_str())),
        ("population", Json::from(s.population.as_str())),
        ("rows", Json::from(s.sex.code())),
        ("n", n),
        ("age", age),
        ("statistic", Json::from(s.statistic.code())),
        ("licence", Json::from(s.licence.code())),
    ])
}

/// A number's source range (FABRICA section 11, "Ranges"), as a fixed handful of fields: its
/// kind; for a range its ends, its filed source, the sample or the count of design points, the
/// sample it is of (`of`: [`sample_json`]), the
/// sum it sits on (a name, at most `MAX_SUM_TERMS` term names, the sum's value and unit) and
/// whether what it is read against lies outside it (reported, never refused here); for a number
/// unresolved or owed, the text item that settles it. Every word is bounded by the node type's
/// checks (`vinculum::MAX_NAME` bytes).
fn range_json(n: &Number) -> Json {
    let mut f: Vec<(&str, Json)> = vec![("kind", Json::from(n.range.code()))];
    match &n.range {
        SourceRange::NotSourced => {}
        SourceRange::Unresolved { item } | SourceRange::Owed { item } => f.push(("item", Json::from(item.as_str()))),
        SourceRange::Range(r) => {
            f.extend([("least", Json::from(r.least)), ("most", Json::from(r.most)), ("source", Json::from(r.source.as_str()))]);
            match &r.kind {
                RangeKind::Human { sample } => f.push(("sample", Json::from(sample.as_str()))),
                RangeKind::Spread { points } => f.push(("points", Json::from(*points as usize))),
            }
            f.push(("of", sample_json(&r.sample)));
            if let Some(s) = &r.sum {
                f.push(("sum", Json::obj([("name", Json::from(s.name.as_str())), ("terms", Json::arr(s.terms.iter().map(|t| Json::from(t.as_str())))), ("value", Json::from(s.value)), ("unit", Json::from(s.unit.name()))])));
            }
            f.push(("outside", Json::from(n.outside().is_some())));
        }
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
    let why_count = |code: &str| nodes.nodes.iter().filter(|p| matches!(&p.got, Got::NotPlaced(w) if w.code() == code)).count();
    let mut j = Json::obj([
        ("pose", Json::from("rest")),
        ("frame", Json::from("the model's (the person part is not moved): metres, +Y up")),
        (
            "counts",
            Json::obj([
                ("listed", Json::from(nodes.nodes.len())),
                ("placed", Json::from(placed)),
                ("not_placed", Json::from(nodes.nodes.len() - placed)),
                ("numbers_only", Json::from(why_count("in_numbers_only"))),
                ("not_read", Json::from(why_count("not_read"))),
                ("flagged", Json::from(flagged)),
                ("buried", Json::from(nodes.buried.len())),
                ("left_out", Json::from(nodes.left_out.map_or(0, |l| l.count))),
                ("links", Json::obj([("bone", Json::from(kind_count("bone"))), ("parent", Json::from(kind_count("parent"))), ("ring", Json::from(kind_count("ring"))), ("feature", Json::from(kind_count("feature")))])),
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
            if l.asked {
                // (Between asked points: the plan's length, not a reading, so no bound.)
                f.push(("asked", Json::from(true)));
            }
            if detailed {
                f.push(("from", Json::from(nodes.nodes[l.a].node.name.as_str())));
                f.push(("to", Json::from(nodes.nodes[l.b].node.name.as_str())));
            }
            if let (Some(view), Some(p), Some(q)) = (&ask.view, spot(&nodes.nodes[l.a]), spot(&nodes.nodes[l.b])) {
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
                 a link's length is within its bound of the length between its ends' true points (|e_a + e_b| by the triangle inequality, plus 8 eps of the length, rounded up); null: an estimate; \
                 a node asked only (asked_at, drawn_as hollow) is no reading: its pixel is its asked point's, and a link with 'asked' is the plan's length between asked points, with no bound",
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
/// A feature's links (a child to the node before it, or its parent): near white, thin.
pub const FEATURE: ([f32; 4], f32) = ([0.92, 0.92, 0.95, 0.9], 1.0);
/// A node asked and not placed (in numbers only, or not read) is a hollow dot: a ring of this
/// outer radius and width, pixels, in its kind's colour, over a dark ring [`RIM`] px wider, drawn
/// through the surface at its asked point.
pub const HOLLOW_RADIUS: f32 = 4.5;
pub const HOLLOW_WIDTH: f32 = 1.5;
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
        "feature" => FEATURE,
        _ => RING,
    }
}

/// A node drawn as a dot.
#[derive(Clone, Debug, PartialEq)]
pub struct Dot {
    pub i: usize,
    pub pixel: [f32; 2],
    pub kind: Kind,
    /// Asked and not placed: drawn as a ring at its asked point.
    pub hollow: bool,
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
    /// The dots by place ([`group`]): nodes joined by a chain of pixels within [`DOT_RADIUS`]
    /// of each other, in the order of their lowest nodes; each group gets one label.
    pub groups: Vec<Group>,
    /// Where each group's label went ([`lay_out`]; empty until laid out), by group.
    pub spots: Vec<layout::Spot>,
    /// Boxes the layout tried ([`layout::place`]'s count).
    pub tried: usize,
    /// Shown nodes not drawn: `not_placed`, `behind_camera` or `off_frame`.
    pub not_drawn: Vec<(usize, &'static str)>,
    /// Shown links with an end not drawn (not drawn themselves).
    pub links_not_drawn: usize,
    /// Nodes and links past `max_nodes` and `max_links` (the answer's `cut`).
    pub cut_nodes: usize,
    pub cut_links: usize,
}

/// Dots at one place in the picture, labelled once.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    /// Node indices, in the dots' order; the first is where the group is.
    pub members: Vec<usize>,
    pub at: [f32; 2],
    /// The largest of its dots' discs (rim included).
    pub r: f32,
    pub text: String,
    /// Its words when the label finds no room: the index alone (`"343+1"` for a group).
    pub index_text: String,
    /// Whether its first node is numbers-only (drawn hollow): [`label_order`].
    pub hollow: bool,
}

/// Most indices a group's label lists before `+n`.
pub const GROUP_LISTS: usize = 4;

/// A dot's disc radius, rim included.
pub fn disc_radius(hollow: bool) -> f32 {
    if hollow {
        HOLLOW_RADIUS + RIM
    } else {
        DOT_RADIUS + RIM
    }
}

/// A label's words; a group's lists its first [`GROUP_LISTS`] indices, and where more are left
/// out, its number in the record's `together` first (`g3: 54+56+58+335 +3`), so that the whole
/// list is found under that number in the answer.
fn label_text(members: &[usize], name: &str, words: LabelWords, number: usize) -> String {
    let text = match (members, words) {
        ([i], LabelWords::Short) => format!("{i} {}", short_name(name)),
        ([i], LabelWords::Full) => format!("{i} {name}"),
        ([i], LabelWords::Index) => i.to_string(),
        _ => {
            let mut t = members.iter().take(GROUP_LISTS).map(|i| i.to_string()).collect::<Vec<_>>().join("+");
            if members.len() > GROUP_LISTS {
                t = format!("g{number}: {t} +{}", members.len() - GROUP_LISTS);
            }
            t
        }
    };
    text.chars().take(crate::sight_overlay::MAX_LABEL_CHARS).collect()
}

/// A short label's words ([`SHORT_RULE`]): the name's last segment; where the last does not carry
/// a side itself, the side's letter first from the nearest segment before it that ends in `_l` or
/// `_r`, an `@N` after it allowed (`head.brow_l.inner`, `head.eye_l.lid.edge`, `head.ear_l@1.rim`:
/// `L inner`, `L edge`, `L rim`); `head.mouth.corner_l` stays `corner_l`. Any segment so ending is
/// read as a side (`body.tail_l.tip`: `L tip`).
pub fn short_name(name: &str) -> String {
    let mut parts = name.rsplit('.');
    let last = parts.next().unwrap_or(name);
    let sided = |s: &str| {
        let s = match s.rsplit_once('@') {
            Some((head, n)) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => head,
            _ => s,
        };
        if s.ends_with("_l") {
            Some('L')
        } else if s.ends_with("_r") {
            Some('R')
        } else {
            None
        }
    };
    match (sided(last), parts.find_map(sided)) {
        (None, Some(side)) => format!("{side} {last}"),
        _ => last.to_owned(),
    }
}

/// The rule of [`short_name`], as the `labels` argument's description says it.
pub const SHORT_RULE: &str = "the index and the name's last segment, its side's letter first from the nearest segment before it that ends in _l or _r (an @N after it allowed; any segment so ending is read as a side) (head.brow_l.inner: '371 L inner'; head.ear_l@1.rim: 'L rim'; head.mouth.corner_l: '353 corner_l')";

/// The order groups are laid out in ([`layout::place_in`]): numbers-only (hollow) groups before
/// placed ones (a group is hollow when its first node is), within each a group of one node
/// before a group of coincident nodes, then the groups' own order (the answer's order of nodes).
pub fn label_order(groups: &[Group]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..groups.len()).collect();
    order.sort_by_key(|&k| (!groups[k].hollow, groups[k].members.len() > 1));
    order
}

/// The record's words for [`label_order`].
pub const LABEL_ORDER: &str = "numbers-only (hollow) nodes before placed ones; within each, a node alone before coincident nodes; then the answer's order: the label budget is spent in this order";

fn index_text(members: &[usize]) -> String {
    match members {
        [i] => i.to_string(),
        [i, rest @ ..] => format!("{i}+{}", rest.len()),
        [] => String::new(),
    }
}

/// The dots by place ([`Drawing::groups`]): the connected sets of "within [`DOT_RADIUS`] of
/// each other" (so the same whatever the dots' order), found through a [`layout::Grid`] of the
/// dots (each looks only at the dots in the buckets its reach touches). A group's members are in
/// node order, its place its lowest node's pixel; the groups are in the order of their lowest
/// nodes.
pub fn group(dots: &[Dot], name: &dyn Fn(usize) -> String, words: LabelWords) -> Vec<Group> {
    let near = DOT_RADIUS * DOT_RADIUS;
    let lo = dots.iter().fold([f32::MAX; 2], |m, d| [m[0].min(d.pixel[0]), m[1].min(d.pixel[1])]);
    let hi = dots.iter().fold([f32::MIN; 2], |m, d| [m[0].max(d.pixel[0]), m[1].max(d.pixel[1])]);
    let mut grid = layout::Grid::new(lo, [hi[0] - lo[0], hi[1] - lo[1]]);
    for d in dots {
        grid.insert([d.pixel[0], d.pixel[1], 0.0, 0.0]);
    }
    fn root(up: &mut [usize], mut k: usize) -> usize {
        while up[k] != k {
            up[k] = up[up[k]];
            k = up[k];
        }
        k
    }
    let mut up: Vec<usize> = (0..dots.len()).collect();
    for (a, d) in dots.iter().enumerate() {
        let mut mates = Vec::new();
        grid.any([d.pixel[0] - DOT_RADIUS, d.pixel[1] - DOT_RADIUS, DOT_RADIUS * 2.0, DOT_RADIUS * 2.0], |b| {
            let (dx, dy) = (d.pixel[0] - dots[b].pixel[0], d.pixel[1] - dots[b].pixel[1]);
            if b > a && dx * dx + dy * dy <= near {
                mates.push(b);
            }
            false
        });
        for b in mates {
            let (ra, rb) = (root(&mut up, a), root(&mut up, b));
            up[ra.max(rb)] = ra.min(rb);
        }
    }
    // Each set's dots (by position in `dots`), then in node order.
    let mut sets: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for k in 0..dots.len() {
        let r = root(&mut up, k);
        sets.entry(r).or_default().push(k);
    }
    let mut groups: Vec<Group> = sets
        .into_values()
        .map(|mut s| {
            s.sort_by_key(|&k| dots[k].i);
            let r = s.iter().fold(0.0f32, |m, &k| m.max(disc_radius(dots[k].hollow)));
            Group { members: s.iter().map(|&k| dots[k].i).collect(), at: dots[s[0]].pixel, r, text: String::new(), index_text: String::new(), hollow: dots[s[0]].hollow }
        })
        .collect();
    groups.sort_by_key(|g| g.members[0]);
    // (A group's number is its place among the groups of more than one: the record's `together`.)
    let mut number = 0;
    for g in &mut groups {
        g.text = label_text(&g.members, &name(g.members[0]), words, number);
        g.index_text = index_text(&g.members);
        number += usize::from(g.members.len() > 1);
    }
    groups
}

/// Lays out the groups' labels in a picture of `size` ([`layout::place`]), each box its text's
/// measured size plus the label's padding, at most [`MAX_LABELS`].
pub fn lay_out(d: &mut Drawing, size: [f32; 2], measure: &mut dyn FnMut(&str) -> [f32; 2]) {
    let pad = crate::sight_overlay::PAD;
    let mut boxed = |t: &str| {
        let m = measure(t);
        [m[0] + pad[0] * 2.0, m[1] + pad[1] * 2.0]
    };
    let wants: Vec<layout::Want> = d
        .groups
        .iter()
        .map(|g| layout::Want {
            disc: layout::Disc { at: g.at, r: g.r },
            size: boxed(&g.text),
            index_size: if g.index_text == g.text { [0.0, 0.0] } else { boxed(&g.index_text) },
        })
        .collect();
    // (Every dot's disc is kept clear, not only each group's place.)
    let discs: Vec<layout::Disc> = d.dots.iter().map(|x| layout::Disc { at: x.pixel, r: disc_radius(x.hollow) }).collect();
    let laid = layout::place_in(&wants, &label_order(&d.groups), &discs, size, MAX_LABELS);
    d.spots = laid.spots;
    d.tried = laid.tried;
}

/// A label's leader line (from the box's nearest point to its dot), where the box does not touch
/// its dot.
fn leader(g: &Group, rect: [f32; 4]) -> Option<([f32; 2], [f32; 2])> {
    layout::leader_of(rect, layout::Disc { at: g.at, r: g.r })
}

/// A leader's colour and width: the overlay's green (its Y axis's), which no link kind or dot
/// uses and which reads on clay and on the dark background; thin, under the dots and labels.
pub const LEADER: ([f32; 4], f32) = (crate::sight_overlay::AXIS_Y, 1.0);

/// The mark on a dot left with neither label nor index (`no_room`, or past `max_labels`): a small
/// filled diamond, about 6 px corner to corner, just off its disc on a diagonal, in the overlay's
/// red (its occluded colour, no dot's or link's); the number is the diamond's side. It is not an
/// obstacle of the layout (a mark is known only once the layout is done).
pub const MARK: ([f32; 4], f32) = (crate::sight_overlay::OCCLUDED, 4.25);

/// From the diamond's centre to each end of the short segment it is painted as (a segment along
/// a diagonal, as wide as [`MARK`]'s side, is a square standing on a corner).
const MARK_HALF: f32 = 1.6;

/// A mark's diamond for a group, as the segment it is painted as: on the first diagonal (upper
/// right, upper left, lower right, lower left) where the diamond (its corners) covers no
/// dot's disc; the upper right when none is free (then the third value is false: it is on a dot).
/// A diagonal under a placed label box (`boxes`) is passed over while another is free of both, so
/// the mark is seen where it can be. At most four tries against every dot and every box.
fn mark_diamond(g: &Group, dots: &[Dot], boxes: &[[f32; 4]]) -> ([f32; 2], [f32; 2], bool) {
    let k = layout::DIAG;
    // Its nearest corner 1.9 px off the disc; its corners 3 px round its centre.
    let off = g.r + 1.0 + 3.0;
    let at = |u: [f32; 2]| [g.at[0] + u[0] * off, g.at[1] + u[1] * off];
    let dirs = [[k, -k], [-k, -k], [k, k], [-k, k]];
    let free = |c: [f32; 2]| {
        dots.iter().all(|d| {
            let (dx, dy, reach) = (d.pixel[0] - c[0], d.pixel[1] - c[1], disc_radius(d.hollow) + 3.0);
            dx * dx + dy * dy >= reach * reach
        })
    };
    let open = |c: [f32; 2]| boxes.iter().all(|b| (b[0] - c[0]).max(0.0).max(c[0] - (b[0] + b[2])) + (b[1] - c[1]).max(0.0).max(c[1] - (b[1] + b[3])) >= 3.0);
    let found = dirs.into_iter().find(|&u| free(at(u)) && open(at(u))).or_else(|| dirs.into_iter().find(|&u| free(at(u))));
    let u = found.unwrap_or(dirs[0]);
    let c = at(u);
    ([c[0] - u[0] * MARK_HALF, c[1] - u[1] * MARK_HALF], [c[0] + u[0] * MARK_HALF, c[1] + u[1] * MARK_HALF], found.is_some())
}

/// Whether a group's mark can be seen in the picture: placed clear of every dot (not the
/// fallback) and under no placed label box (the diamond, corners 3 px round its centre, is the
/// set within 3 px of its centre in the sum of the axes' distances; labels are painted over it).
fn mark_seen(g: &Group, dots: &[Dot], boxes: &[[f32; 4]]) -> bool {
    let (a, b, free) = mark_diamond(g, dots, boxes);
    let c = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
    let off = |b: &[f32; 4]| {
        let dx = (b[0] - c[0]).max(0.0).max(c[0] - (b[0] + b[2]));
        let dy = (b[1] - c[1]).max(0.0).max(c[1] - (b[1] + b[3]));
        dx + dy >= 3.0
    };
    free && boxes.iter().all(off)
}

/// Whether a group's spot leaves it with no label near it (it gets a mark).
fn unplaced(spot: &layout::Spot) -> bool {
    matches!(spot, layout::Spot::None("no_room" | "max_labels"))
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
        let asked = points[i].is_none().then(|| asked_only(&nodes.nodes[i])).flatten();
        let Some(p) = points[i].map(|(p, _)| p).or(asked) else {
            d.not_drawn.push((i, "not_placed"));
            continue;
        };
        let hollow = asked.is_some();
        // (Seeded: an asked node drawn at its parent's place.)
        let parent = || nodes.nodes[i].node.parent.as_ref().and_then(|n| nodes.nodes.iter().find(|q| &q.node.name == n)).and_then(spot);
        let p = if hollow && fault == Fault::HollowAtParent { parent().unwrap_or(p) } else { p };
        match project(view, p).0 {
            None => d.not_drawn.push((i, "behind_camera")),
            Some([x, y]) if !(x >= 0.0 && y >= 0.0 && x < view.width as f32 && y < view.height as f32) => d.not_drawn.push((i, "off_frame")),
            Some(px) => {
                let pixel = if fault == Fault::DotOff { [px[0] + 1.0, px[1]] } else { px };
                at.insert(i, pixel);
                d.dots.push(Dot { i, pixel, kind: nodes.nodes[i].node.kind, hollow: hollow && fault != Fault::HollowSolid });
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
    d.groups = group(&d.dots, &|i| nodes.nodes[i].node.name.clone(), ask.picture.as_ref().map_or(LabelWords::Short, |p| p.labels));
    d
}

fn paint_dot(dot: &Dot, p: &mut Painter) {
    if dot.hollow {
        p.ring2d(dot.pixel, HOLLOW_RADIUS + RIM, RIM, RIM_COLOR);
        p.ring2d(dot.pixel, HOLLOW_RADIUS, HOLLOW_WIDTH, dot_color(dot.kind));
    } else {
        p.dot2d(dot.pixel, DOT_RADIUS + RIM, RIM_COLOR);
        p.dot2d(dot.pixel, DOT_RADIUS, dot_color(dot.kind));
    }
}

/// Paints a drawing (as [`paint`]) and reads back what the painter was given for each dot: its
/// own quad (not the rim's) by its centre, and whether that quad is a ring (hollow) or a filled
/// dot, read off the quad itself, in the drawing's order. A dot whose quad the painter dropped at
/// its limit is not in the list.
#[cfg(test)]
pub fn paint_styled(d: &Drawing, p: &mut Painter) -> Vec<(usize, [f32; 2], bool)> {
    paint_all(d, p).0
}

/// A leader as painted: its group's first node, the end at the label and the end at the dot.
pub type Leader = (usize, [f32; 2], [f32; 2]);

/// A dot as painted: its node, its pixel, and whether it is hollow.
pub type PaintedDot = (usize, [f32; 2], bool);

/// The order things are painted in, each over the ones before ([`paint_all`]; the record's
/// legend says it): a ring is on top of a solid dot at its pixel.
pub const PAINT_ORDER: &str = "links, leaders, dots (solid then hollow), marks, labels";

/// [`paint_styled`], the leader lines it gave the painter, and the groups whose dot it marked
/// (each by its first node: a group laid out with `no_room` or `max_labels`). The order is [`PAINT_ORDER`]:
/// links, then leaders, then the solid dots, then the hollow ones, then the marks, then the labels
/// (requests at their laid-out boxes, placed by the text pass). The dots read back are in the
/// drawing's order.
pub fn paint_all(d: &Drawing, p: &mut Painter) -> (Vec<PaintedDot>, Vec<Leader>, Vec<usize>) {
    for l in &d.lines {
        let (color, width) = line_style(l.kind);
        p.line2d(l.from, l.to, color, width);
    }
    let mut leaders = Vec::new();
    for (g, spot) in d.groups.iter().zip(&d.spots) {
        if let Some((from, to)) = spot.rect().and_then(|r| leader(g, r)) {
            p.line2d(from, to, LEADER.0, LEADER.1);
            leaders.push((g.members[0], from, to));
        }
    }
    let mut out: Vec<Option<PaintedDot>> = vec![None; d.dots.len()];
    for hollow in [false, true] {
        for (k, dot) in d.dots.iter().enumerate().filter(|(_, x)| x.hollow == hollow) {
            let start = p.quads.len();
            paint_dot(dot, p);
            let own = p.quads[start..].iter().find(|q| q.triangle.is_none() && q.texture.is_none() && ((q.radius == DOT_RADIUS && q.border == 0.0) || (q.radius == HOLLOW_RADIUS && q.border == HOLLOW_WIDTH)));
            out[k] = own.map(|q| (dot.i, [q.rect[0] + q.rect[2] * 0.5, q.rect[1] + q.rect[3] * 0.5], q.border > 0.0));
        }
    }
    let out: Vec<PaintedDot> = out.into_iter().flatten().collect();
    let mut marks = Vec::new();
    let boxes: Vec<[f32; 4]> = d.spots.iter().filter_map(|s| s.rect()).collect();
    for (g, spot) in d.groups.iter().zip(&d.spots) {
        if unplaced(spot) {
            let (a, b, _) = mark_diamond(g, &d.dots, &boxes);
            let start = p.quads.len();
            p.line2d(a, b, MARK.0, MARK.1);
            if p.quads.len() > start {
                marks.push(g.members[0]);
            }
        }
    }
    for (k, (g, spot)) in d.groups.iter().zip(&d.spots).enumerate() {
        let text = if matches!(spot, layout::Spot::Index(_)) { &g.index_text } else { &g.text };
        if let Some(rect) = spot.rect() {
            p.label_at(text, rect, crate::sight_overlay::WHITE, LABEL_PRIORITY - k as u64);
        }
    }
    (out, leaders, marks)
}

/// [`paint_styled`]'s pixels alone.
#[cfg(test)]
pub fn paint_read(d: &Drawing, p: &mut Painter) -> Vec<(usize, [f32; 2])> {
    paint_styled(d, p).into_iter().map(|(i, at, _)| (i, at)).collect()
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
    pub nodes: Option<Nodes>,
    /// Present for modern `homo_body` / `homo_head` / `body_plan` overlays (`nodes` is `None`).
    pub modern: Option<inspect::ModernData>,
    pub ask: Ask,
    pub fault: Fault,
}

impl std::fmt::Debug for NodesOverlay {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let count = self.nodes.as_ref().map_or_else(|| self.modern.as_ref().map_or(0, |m| m.nodes.len()), |n| n.nodes.len());
        f.debug_struct("NodesOverlay").field("entity", &self.entity).field("recipe", &self.recipe).field("nodes", &count).finish()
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
    /// The painted dots whose quad was a ring ([`paint_styled`]): the record's `hollow` per dot.
    pub hollow: Vec<usize>,
    /// The nodes whose label the text pass placed (none without a font): every member of a group
    /// whose label it placed.
    pub labels_placed: Vec<usize>,
    /// The label boxes the text pass placed, as `(group, box)` (the group's index in
    /// `drawing.groups`), and whether each is the index alone.
    pub boxes: Vec<(usize, [f32; 4], bool)>,
    /// The leader lines given to the painter ([`paint_all`]).
    pub leaders: Vec<Leader>,
    /// The groups whose dot the painter was given a mark for ([`paint_all`]), by first node.
    pub marks: Vec<usize>,
    pub text_drawn: bool,
    /// How the entity's model was drawn under the nodes, as the capture's draw list recorded it
    /// where the level was chosen ([`crate::models::Watched`]): `None`, not recorded; `Some(None)`,
    /// its draw never reached; else the level drawn or why it was not drawn on its own. Drawn
    /// means in the capture's draw list (submitted); its triangles are the submitted level's
    /// parts, before the GPU's own culling of parts.
    pub surface: Option<Option<Result<crate::models::LevelDrawn, &'static str>>>,
    /// Extra record fields emitted by modern `homo_body` / `homo_head` / `body_plan` overlays
    /// (`skeleton_drawn`, `calipers_drawn`, `live_pose_applied`, `posed_positions`).
    pub modern_extra: Option<Json>,
}

/// The picture's `surface`: the level of detail drawn under the nodes, from the frame's draw list.
pub fn surface_json(s: Option<Option<Result<crate::models::LevelDrawn, &'static str>>>) -> Json {
    let from = ("from", Json::from("the capture's draw list, where it chose the entity's level of detail: drawn true means in that list; triangles are those submitted, before the GPU's own culling"));
    match s {
        None => Json::obj([("drawn", Json::Null), ("why", Json::from("not_recorded")), from]),
        Some(None) => Json::obj([("drawn", Json::from(false)), ("why", Json::from("not_in_draw_list")), from]),
        Some(Some(Err(why))) => Json::obj([("drawn", Json::from(false)), ("why", Json::from(why)), from]),
        Some(Some(Ok(l))) => Json::obj([
            ("drawn", Json::from(true)),
            ("lod", Json::from(u64::from(l.level))),
            ("lod_chosen", Json::from(u64::from(l.chosen))),
            ("lods", Json::from(u64::from(l.levels))),
            ("triangles", Json::from(l.triangles)),
            // Levels finer than `resident_from` are still uploading (streaming): the drawn one is
            // the finest uploaded.
            ("all_resident", Json::from(l.resident_from == 0)),
            ("resident_from", Json::from(u64::from(l.resident_from))),
            from,
        ]),
    }
}

/// Refusal codes the engine side may give (a picture's answer names them).
const DRAW_REFUSALS: [&str; 7] = ["entity_not_found", "not_a_model", "other_recipe", "other_seed", "other_params", "posed", "entity_not_built"];

/// The fields a refusal of the engine side may carry (the record's, given back by the answer).
const REFUSAL_FIELDS: [&str; 6] = ["entity_recipe", "asked_recipe", "entity_seed", "asked_seed", "model_state", "try"];

/// What an entity whose model is not built yet is told to do.
pub const NOT_BUILT_TRY: &str = "model_build the recipe, or call again when the model is built";

/// One recipe path by the engine's rules: a model entity's is checked by
/// [`crate::world::validate_recipe_path`] (forward slashes, compared exactly, as `model_build`
/// keys its models); the call's passed the assets root's own check, which on Windows takes `\`.
/// So `\` is read as `/`. Case is compared exactly: a recipe named in another case on Windows
/// names the same file and is still refused (owed: the engine keys models by the exact string).
fn same_recipe(entity: &str, asked: &str) -> bool {
    entity.len() == asked.len() && entity.bytes().zip(asked.bytes()).all(|(a, b)| a == b || (a == b'/' && b == b'\\'))
}

impl NodesDrawn {
    /// Which node labels the text pass placed: a group's is placed when a label of its text was
    /// placed at its laid-out box.
    pub fn placed<'a>(&mut self, placed: impl Iterator<Item = (&'a str, [f32; 4])>, drawn: bool) {
        let placed: Vec<(&str, [f32; 4])> = placed.collect();
        self.text_drawn = drawn;
        self.boxes.clear();
        self.labels_placed.clear();
        if !drawn {
            return;
        }
        for (k, (g, spot)) in self.drawing.groups.iter().zip(&self.drawing.spots).enumerate() {
            let index = matches!(spot, layout::Spot::Index(_));
            let text = if index { &g.index_text } else { &g.text };
            if let Some(rect) = spot.rect().filter(|r| placed.iter().any(|(t, b)| t == text && b == r)) {
                self.boxes.push((k, rect, index));
                if !index {
                    self.labels_placed.extend(g.members.iter().copied());
                }
            }
        }
    }

    /// Each node not labelled and why: `no_room` (its index alone may be drawn: `index_only`),
    /// `max_labels`, or `not_placed` (laid out, and the text pass did not place it: no font, or
    /// the frame's text budget).
    fn unlabelled(&self) -> Vec<(usize, &'static str)> {
        let mut out = Vec::new();
        for (k, (g, spot)) in self.drawing.groups.iter().zip(&self.drawing.spots).enumerate() {
            let why = match spot {
                layout::Spot::None(w) => *w,
                layout::Spot::Index(_) => "no_room",
                layout::Spot::Label(_) if self.boxes.iter().any(|b| b.0 == k) => continue,
                layout::Spot::Label(_) => "not_placed",
            };
            out.extend(g.members.iter().map(|&i| (i, why)));
        }
        out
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
        j.set("surface", surface_json(self.surface));
        let first = |k: usize| Json::from(d.groups[k].members[0]);
        let unlabelled = self.unlabelled();
        let placed: Vec<[f32; 4]> = self.boxes.iter().map(|&(_, b, _)| b).collect();
        j.set(
            "labels",
            Json::obj([
                ("groups", Json::from(d.groups.len())),
                ("asked", Json::from(d.spots.iter().filter(|s| s.rect().is_some()).count())),
                ("placed", Json::from(self.boxes.len())),
                ("tried", Json::from(d.tried)),
                ("nodes_placed", Json::arr(self.labels_placed.iter().map(|i| Json::from(*i)))),
                // Each placed box: its group's first node, x, y, w, h, and "label" or "index".
                ("boxes", Json::arr(self.boxes.iter().map(|&(k, b, index)| Json::arr([first(k), px(b[0]), px(b[1]), px(b[2]), px(b[3]), Json::from(if index { "index" } else { "label" })])))),
                // Each leader painted: its group's first node, the end at the label, the end at the dot.
                ("leaders", Json::arr(self.leaders.iter().map(|&(i, a, b)| Json::arr([Json::from(i), px(a[0]), px(a[1]), px(b[0]), px(b[1])])))),
                ("together", Json::arr(d.groups.iter().filter(|g| g.members.len() > 1).map(|g| Json::arr(g.members.iter().map(|i| Json::from(*i)))))),
                // Every node whose dot the painter marked (its group had no room for a label or
                // an index near it) where the mark can be seen: off every dot and under no
                // placed label box (else the node counts as unmarked).
                ("marked", Json::arr(d.groups.iter().filter(|g| self.marks.contains(&g.members[0]) && mark_seen(g, &d.dots, &placed)).flat_map(|g| g.members.iter().map(|i| Json::from(*i))))),
                ("unlabelled", Json::arr(unlabelled.iter().map(|&(i, why)| Json::arr([Json::from(i), Json::from(why)])))),
                ("text_drawn", Json::from(self.text_drawn)),
            ]),
        );
        // (A dot the painter dropped at its quad limit is not drawn: said so.)
        let dropped = d.dots.iter().filter(|x| !self.painted.iter().any(|(i, _)| *i == x.i)).map(|x| (x.i, "dropped_at_quad_limit"));
        j.set("not_drawn", Json::arr(d.not_drawn.iter().copied().chain(dropped).map(|(i, why)| Json::arr([Json::from(i), Json::from(why)]))));
        j.set("links_not_drawn", Json::from(d.links_not_drawn));
        j.set("cut", Json::obj([("nodes", Json::from(d.cut_nodes)), ("links", Json::from(d.cut_links)), ("labels_past_most", Json::from(unlabelled.iter().filter(|u| u.1 == "max_labels").count()))]));
        j.set("hidden", Json::from("unknown: the depth test (NERVUS.md section 3 (b), (d)) is not built; the overlay is drawn over everything"));
        // Each dot where its quad was painted; each line by its pair, kind and two end pixels.
        let style = |i: &usize| Json::from(if self.hollow.contains(i) { "hollow" } else { "solid" });
        j.set("pixels", Json::arr(self.painted.iter().map(|(i, at)| Json::arr([Json::from(*i), px(at[0]), px(at[1]), style(i)]))));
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
                ("feature", Json::from(hex(FEATURE.0))),
                ("hollow", Json::from("a ring: a node asked and not placed (in numbers only, or not read), at its asked point, through the surface")),
                ("leader", Json::from(format!("{}: a thin line from a label to its dot, where the label is not beside it; it crosses no other dot, label or leader", hex(LEADER.0)))),
                ("marked", Json::from(format!("{}: a small filled diamond (about 6 px) just off a dot on a diagonal: the dot is not labelled (no room for its label or its index near it, or past the most labels); its nodes are in labels.marked when it is clear of every dot and under no label box", hex(MARK.0)))),
                ("order", Json::from(PAINT_ORDER)),
                ("label_order", Json::from(LABEL_ORDER)),
            ]),
        );
        if let Some(Json::Obj(extra)) = &self.modern_extra {
            for (k, v) in extra {
                j.set(k.as_str(), v.clone());
            }
        }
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

/// Engine-thread painting entry point that handles both legacy `{"op": "homo"}` overlays and
/// modern `homo_body` / `homo_head` / `body_plan` overlays (with `live_pose`, `show_skeleton`,
/// and `show_calipers`).
#[allow(clippy::too_many_arguments)]
pub fn paint_on_posed(
    world: &crate::world::World,
    models: &crate::models::GpuModels,
    time_s: f64,
    o: &NodesOverlay,
    camera: Camera,
    width: u32,
    height: u32,
    p: &mut Painter,
    measure: &mut dyn FnMut(&str) -> [f32; 2],
) -> NodesDrawn {
    if let Some(modern) = &o.modern {
        return inspect::paint_on(world, models, time_s, o, modern, camera, width, height, p, measure);
    }
    paint_on(world, o, camera, width, height, p, measure)
}

/// The engine thread's part: the entity checked (a model of this recipe and parameters, at
/// rest), its world matrix taken, at most [`MAX_NODES`] points projected and painted.
pub fn paint_on(world: &crate::world::World, o: &NodesOverlay, camera: Camera, width: u32, height: u32, p: &mut Painter, measure: &mut dyn FnMut(&str) -> [f32; 2]) -> NodesDrawn {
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
            // (Nodes over a model not built would sit on an empty view.)
            Some(_) if e.model_state() != "ready" => Some((
                "entity_not_built",
                format!("'{}' has no built model yet ({})", echo(&o.entity), e.model_state()),
                vec![("model_state", Json::from(e.model_state())), ("try", Json::from(NOT_BUILT_TRY))],
            )),
            Some(_) => {
                let model = if o.fault == Fault::ModelIdentity { Mat4::IDENTITY } else { e.model() };
                let view = View { camera, width, height, model };
                let nodes = o.nodes.as_ref().expect("legacy NodesOverlay carries nodes");
                d.drawing = drawing(nodes, &Ask { view: Some(view), ..o.ask.clone() }, o.fault);
                lay_out(&mut d.drawing, [width as f32, height as f32], measure);
                let (styled, leaders, marks) = paint_all(&d.drawing, p);
                d.leaders = leaders;
                d.marks = marks;
                d.hollow = styled.iter().filter(|s| s.2).map(|s| s.0).collect();
                d.painted = styled.into_iter().map(|(i, at, _)| (i, at)).collect();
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
    /// Of them, recorded hollow.
    hollow: usize,
    /// Dots not at their node's answer pixel, at no node of the answer, or recorded solid for a
    /// node asked only or hollow for a placed one.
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
    Marked { dots: m.0, hollow: m.2, differ: m.1, lines, lines_differ }
}

fn mark_lines(j: &Json, rec: &Json, nodes: &Nodes) -> (usize, Vec<(usize, usize)>) {
    let ix = |v: Option<&Json>| v.and_then(Json::as_u64).map(|i| i as usize);
    let pair = |v: Option<&Json>| v.and_then(Json::as_array).and_then(|p| Some([p.first()?.as_f64()?, p.get(1)?.as_f64()?]));
    let near = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).abs() <= PIXEL_TOLERANCE && (a[1] - b[1]).abs() <= PIXEL_TOLERANCE;
    let pixel: BTreeMap<usize, [f64; 2]> = j.get("nodes").and_then(Json::as_array).map(|a| a.iter().filter_map(|n| Some((ix(n.get("i"))?, pair(n.get("pixel"))?))).collect()).unwrap_or_default();
    // The answer's links: (a, b) -> (kind, length, bound, asked).
    type LinkRead<'a> = (&'a str, f64, Option<f64>, bool);
    let links: BTreeMap<(usize, usize), LinkRead<'_>> = j
        .get("links")
        .and_then(Json::as_array)
        .map(|a| a.iter().filter_map(|l| Some(((ix(l.get("a"))?, ix(l.get("b"))?), (l.get("kind")?.as_str()?, l.get("length")?.as_f64()?, l.get("bound").and_then(Json::as_f64), l.get("asked") == Some(&Json::Bool(true)))))).collect())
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
            (Some(&(want, length, bound, asked)), Some(kind), Some((from, to)), Some(&pa), Some(&pb)) => {
                want == kind && near(from, pa) && near(to, pb) && check_links(nodes, &[Link { a, b, kind, length, bound, asked }]).is_ok()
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

/// What the frame record says of its labels as painted: read from the boxes the text pass
/// placed, the dots' painted pixels (each its disc by its recorded style) and the leaders the
/// painter was given, never from the layout's intent.
#[derive(Debug, Default, PartialEq)]
pub struct LabelFacts {
    pub boxes: usize,
    /// (Box, dot) pairs where the box covers the dot's disc.
    pub cover_dots: usize,
    /// Pairs of boxes that share area.
    pub overlap: usize,
    pub leaders: usize,
    /// Boxes that do not touch their dot and have no leader to it.
    pub leaders_missing: usize,
    /// (Leader, dot) pairs where the leader passes over a dot's disc not at its own dot's place
    /// ([`layout::leader_over_disc`]).
    pub leaders_through_dots: usize,
    /// (Leader, box) pairs where the leader passes through another group's box.
    pub leaders_under_boxes: usize,
    /// Pairs of leaders that cross.
    pub leaders_crossing: usize,
    /// The least gap between two boxes, pixels ([`layout::box_gap`]; none with fewer than two).
    pub min_gap: Option<f32>,
    /// Nodes the record lists as marked.
    pub marked: usize,
    /// Nodes left `no_room` or past `max_labels` with no index box and no mark.
    pub unmarked: usize,
}

pub fn label_facts(rec: &Json) -> LabelFacts {
    label_facts_with(rec, Fault::None)
}

fn label_facts_with(rec: &Json, fault: Fault) -> LabelFacts {
    let rows = |o: Option<&Json>, k: &str| o.and_then(|l| l.get(k)).and_then(Json::as_array).map(|a| a.to_vec()).unwrap_or_default();
    let num = |t: &Json, k: usize| t.as_array().and_then(|a| a.get(k)).and_then(Json::as_f64).map(|v| v as f32);
    let ix = |t: &Json| t.as_array().and_then(|a| a.first()).and_then(Json::as_u64).map(|i| i as usize);
    let labels = rec.get("labels");
    let discs: BTreeMap<usize, layout::Disc> = rows(Some(rec), "pixels")
        .iter()
        .filter_map(|t| {
            let hollow = t.as_array()?.get(3)?.as_str()? == "hollow";
            Some((ix(t)?, layout::Disc { at: [num(t, 1)?, num(t, 2)?], r: disc_radius(hollow) }))
        })
        .collect();
    let together: Vec<Vec<usize>> = rows(labels, "together").iter().map(|g| g.as_array().map(|a| a.iter().filter_map(|v| v.as_u64().map(|i| i as usize)).collect()).unwrap_or_default()).collect();
    // A group's disc: its first node's place, the largest of its members' radii.
    let disc_of = |i: usize| {
        let d = *discs.get(&i)?;
        let r = together.iter().find(|g| g.contains(&i)).map_or(d.r, |g| g.iter().filter_map(|k| discs.get(k)).fold(d.r, |m, x| m.max(x.r)));
        Some(layout::Disc { at: d.at, r })
    };
    let boxes: Vec<(Option<usize>, [f32; 4])> = rows(labels, "boxes").iter().filter_map(|t| Some((ix(t), [num(t, 1)?, num(t, 2)?, num(t, 3)?, num(t, 4)?]))).collect();
    let leaders: Vec<usize> = rows(labels, "leaders").iter().filter_map(ix).collect();
    let mut f = LabelFacts { boxes: boxes.len(), leaders: leaders.len(), ..LabelFacts::default() };
    for (k, &(i, b)) in boxes.iter().enumerate() {
        if fault != Fault::NeverCover {
            f.cover_dots += discs.values().filter(|d| layout::covers(b, **d)).count();
        }
        f.overlap += boxes[k + 1..].iter().filter(|o| layout::boxes_overlap(o.1, b)).count();
        let touches = i.and_then(disc_of).is_some_and(|d| layout::touches(b, d));
        if !touches && !i.is_some_and(|i| leaders.contains(&i)) && fault != Fault::NeverMissingLeader {
            f.leaders_missing += 1;
        }
        for o in &boxes[k + 1..] {
            let g = layout::box_gap(b, o.1);
            f.min_gap = Some(f.min_gap.map_or(g, |m| m.min(g)));
        }
    }
    // The leaders as painted: over a dot, through another group's box, across each other.
    let segs: Vec<(Option<usize>, layout::Seg)> = rows(labels, "leaders").iter().filter_map(|t| Some((ix(t), ([num(t, 1)?, num(t, 2)?], [num(t, 3)?, num(t, 4)?])))).collect();
    for (k, &(i, s)) in segs.iter().enumerate() {
        let own = i.and_then(disc_of).unwrap_or(layout::Disc { at: s.1, r: 0.0 });
        f.leaders_through_dots += discs.values().filter(|d| layout::leader_over_disc(s, own, **d)).count();
        f.leaders_under_boxes += boxes.iter().filter(|b| b.0 != i && layout::seg_in_box(s, b.1)).count();
        f.leaders_crossing += segs[k + 1..].iter().filter(|t| layout::segs_cross(s, t.1)).count();
    }
    // Nodes with no room: each has an index box or a mark, read from the record.
    let members = |i: usize| together.iter().find(|g| g.contains(&i)).cloned().unwrap_or_else(|| vec![i]);
    let marked: Vec<usize> = rows(labels, "marked").iter().filter_map(|v| v.as_u64().map(|i| i as usize)).collect();
    let indexed: Vec<usize> = rows(labels, "boxes").iter().filter(|t| t.as_array().and_then(|a| a.get(5)).and_then(Json::as_str) == Some("index")).filter_map(ix).flat_map(members).collect();
    f.marked = marked.len();
    f.unmarked = rows(labels, "unlabelled")
        .iter()
        .filter(|t| matches!(t.as_array().and_then(|a| a.get(1)).and_then(Json::as_str), Some("no_room" | "max_labels")))
        .filter_map(ix)
        .filter(|i| !indexed.contains(i) && !marked.contains(i))
        .count();
    f
}

/// The answer's `counts.labels`: drawn nodes labelled, and not labelled by why (from the marks
/// [`mark_dots`] set).
fn count_labels(j: &mut Json) {
    let nodes = j.get("nodes").and_then(Json::as_array).unwrap_or(&[]);
    let drawn = || nodes.iter().filter(|n| n.get("drawn") == Some(&Json::Bool(true)));
    let why = |w: &str| drawn().filter(|n| n.get("label_why").and_then(Json::as_str) == Some(w)).count();
    let c = Json::obj([
        ("labelled", Json::from(drawn().filter(|n| n.get("labelled") == Some(&Json::Bool(true))).count())),
        ("no_room", Json::from(why("no_room"))),
        ("index_only", Json::from(drawn().filter(|n| n.get("index_shown") == Some(&Json::Bool(true))).count())),
        ("max_labels", Json::from(why("max_labels"))),
        ("not_placed", Json::from(why("not_placed"))),
        ("coinciding", Json::from(drawn().filter(|n| n.get("coincides_with").is_some()).count())),
    ]);
    if let Json::Obj(fields) = j {
        if let Some((_, counts)) = fields.iter_mut().find(|(k, _)| k == "counts") {
            counts.set("labels", c);
        }
    }
}

/// Most other nodes a node's `coincides_with` lists (the rest: `coincides_more`).
pub const COINCIDES_LISTS: usize = 4;

fn mark_dots(j: &mut Json, rec: &Json) -> (usize, Vec<usize>, usize) {
    let ix = |v: &Json| v.as_u64().map(|i| i as usize);
    let at = |t: &Json, k: usize| t.as_array().and_then(|a| a.get(k)).cloned();
    // Each dot: (x, y, recorded hollow).
    let dots: BTreeMap<usize, (f64, f64, bool)> = rec
        .get("pixels")
        .and_then(Json::as_array)
        .map(|a| a.iter().filter_map(|t| Some((ix(&at(t, 0)?)?, (at(t, 1)?.as_f64()?, at(t, 2)?.as_f64()?, at(t, 3)?.as_str()? == "hollow")))).collect())
        .unwrap_or_default();
    let not: BTreeMap<usize, String> = rec
        .get("not_drawn")
        .and_then(Json::as_array)
        .map(|a| a.iter().filter_map(|t| Some((ix(&at(t, 0)?)?, at(t, 1)?.as_str()?.to_owned()))).collect())
        .unwrap_or_default();
    let labels = rec.get("labels");
    let rows = |k: &str| labels.and_then(|l| l.get(k)).and_then(Json::as_array).unwrap_or(&[]);
    let labelled: Vec<usize> = rows("nodes_placed").iter().filter_map(ix).collect();
    let why: BTreeMap<usize, String> = rows("unlabelled").iter().filter_map(|t| Some((ix(&at(t, 0)?)?, at(t, 1)?.as_str()?.to_owned()))).collect();
    let together: Vec<Vec<usize>> = rows("together").iter().map(|g| g.as_array().map(|a| a.iter().filter_map(ix).collect()).unwrap_or_default()).collect();
    let mates = |i: usize| together.iter().find(|g| g.contains(&i)).map(|g| g.iter().copied().filter(|&k| k != i).collect::<Vec<_>>()).unwrap_or_default();
    // (An index-only box names its group by its first node.)
    let index_shown: Vec<usize> = rows("boxes").iter().filter(|b| at(b, 5).and_then(|v| v.as_str().map(|s| s == "index")) == Some(true)).filter_map(|b| ix(&at(b, 0)?)).flat_map(|i| std::iter::once(i).chain(mates(i))).collect();
    let mut seen = Vec::new();
    let mut differ = Vec::new();
    if let Json::Obj(fields) = j {
        for (k, v) in fields.iter_mut() {
            let (true, Json::Arr(list)) = (k == "nodes", v) else { continue };
            for n in list {
                let Some(i) = n.get("i").and_then(ix) else { continue };
                if let Some(&(x, y, hollow)) = dots.get(&i) {
                    let got = n.get("pixel").and_then(Json::as_array).and_then(|p| Some((p.first()?.as_f64()?, p.get(1)?.as_f64()?)));
                    // (The record's is a painted quad's centre: within [`PIXEL_TOLERANCE`]; a node
                    // asked only is hollow, a placed one solid.)
                    let asked = n.get("drawn_as").and_then(Json::as_str) == Some("hollow");
                    if !got.is_some_and(|(a, b)| (a - x).abs() <= PIXEL_TOLERANCE && (b - y).abs() <= PIXEL_TOLERANCE) || hollow != asked {
                        differ.push(i);
                    }
                    seen.push(i);
                    n.set("drawn", Json::from(true));
                    n.set("dot", Json::from(if hollow { "hollow" } else { "solid" }));
                    // (A hollow dot is drawn through the surface: its asked point is no point of it.)
                    n.set("hidden", Json::from(if hollow { "drawn_through" } else { "unknown" }));
                    n.set("labelled", Json::from(labelled.contains(&i)));
                    if let Some(w) = why.get(&i) {
                        n.set("label_why", Json::from(w.as_str()));
                    }
                    if index_shown.contains(&i) {
                        n.set("index_shown", Json::from(true));
                    }
                    // (Nodes at one place in the picture share one dot and one label: each names
                    // its group, listed whole once in the record's `together`, and at most
                    // [`COINCIDES_LISTS`] of the others, beside a ring on its parent's dot from
                    // the numbers; the rest counted, so a node's marks stay bounded.)
                    if let Some(g) = together.iter().position(|g| g.contains(&i)) {
                        n.set("group", Json::from(g));
                    }
                    let mut with: Vec<usize> = mates(i);
                    if let Some(k) = n.get("coincides_with").and_then(Json::as_array).map(|a| a.iter().filter_map(ix).collect::<Vec<_>>()) {
                        with.extend(k);
                    }
                    with.sort_unstable();
                    with.dedup();
                    if !with.is_empty() {
                        n.set("coincides_with", Json::arr(with.iter().take(COINCIDES_LISTS).map(|k| Json::from(*k))));
                    }
                    if with.len() > COINCIDES_LISTS {
                        n.set("coincides_more", Json::from(with.len() - COINCIDES_LISTS));
                    }
                } else {
                    n.set("drawn", Json::from(false));
                    n.set("not_drawn", not.get(&i).map_or(Json::from("not_shown"), |w| Json::from(w.as_str())));
                }
            }
        }
    }
    differ.extend(dots.keys().filter(|i| !seen.contains(i)));
    (dots.len(), differ, dots.values().filter(|d| d.2).count())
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
    ]);
    if pic.form != "world" {
        args.set("form", Json::from(pic.form.as_str()));
    }
    match cam.projection {
        Projection::Ortho { height_m } => args.set("ortho", Json::obj([("height_m", Json::from(height_m))])),
        Projection::Perspective => args.set("fov_y_deg", Json::from(cam.fov_y_deg)),
    };
    let mut frame = crate::tools::parse_frame(&args).map_err(|m| ("invalid_argument", m, vec![]))?;
    let overlay = Arc::new(NodesOverlay { entity: pic.entity.clone(), recipe: ask.recipe.clone(), params: ask.params.clone(), seed: ask.seed, nodes: Some(nodes), modern: None, ask: ask.clone(), fault: Fault::None });
    frame.overlays.max_labels = MAX_LABELS;
    frame.overlays.nodes = Some(overlay.clone());
    let out = tools.send(session, crate::tools::Command::Frame(frame));
    if out.is_error {
        return Ok(out);
    }
    let packet = out.content.iter().find_map(|c| if let specula_protocol::Content::Text(t) = c { Json::parse(t).ok() } else { None }).ok_or_else(|| picture_failed("a packet"))?;
    let j = picture_answer(overlay.nodes.as_ref().expect("legacy nodes"), ask, person, &packet)?;
    let mut content = vec![specula_protocol::Content::Text(j.to_string())];
    content.extend(out.content.into_iter().filter(|c| matches!(c, specula_protocol::Content::Image { .. })));
    Ok(ToolOutput { content, is_error: false })
}

fn picture_failed(w: &str) -> Refusal {
    ("picture_failed", format!("the frame came back without {w}"), vec![])
}

/// The picture's answer from the frame's packet (its `overlays.nodes` record): the answer at the
/// view the engine drew with, each node marked from the record, and the record's facts.
fn picture_answer(nodes: &Nodes, ask: &Ask, person: &PersonPart, packet: &Json) -> Result<Json, Refusal> {
    let failed = picture_failed;
    let Some(pic) = &ask.picture else {
        return Err(("invalid_argument", "no 'picture' asked".into(), vec![]));
    };
    let rec = packet.get("overlays").and_then(|o| o.get("nodes")).ok_or_else(|| failed("its nodes overlay"))?;
    if let Some(r) = rec.get("refused") {
        let code = r.get("code").and_then(Json::as_str).and_then(|c| DRAW_REFUSALS.into_iter().find(|k| *k == c)).unwrap_or("picture_failed");
        let mut fields = vec![("entity", Json::from(pic.entity.as_str()))];
        fields.extend(REFUSAL_FIELDS.into_iter().filter_map(|k| Some((k, r.get(k)?.clone()))));
        return Err((code, r.get("message").and_then(Json::as_str).unwrap_or("").to_owned(), fields));
    }
    let drawn_view = rec.get("view").and_then(view_from).ok_or_else(|| failed("the view it drew with"))?;
    let mut j = answer(nodes, &Ask { view: Some(drawn_view), ..ask.clone() }, Fault::None);
    let m = mark(&mut j, rec, nodes);
    let lf = label_facts(rec);
    count_labels(&mut j);
    j.set("recipe", Json::from(ask.recipe.as_str()));
    j.set("part", Json::from(person.part.as_str()));
    j.set("path", Json::from(person.path.as_str()));
    j.set(
        "one_source",
        Json::obj([
            ("dots", Json::from(m.dots)),
            ("hollow", Json::from(m.hollow)),
            ("at_their_answer_pixel", Json::from(m.dots - m.differ.len().min(m.dots))),
            ("differ", Json::arr(m.differ.iter().map(|i| Json::from(*i)))),
            ("lines", Json::from(m.lines)),
            ("lines_differ", Json::arr(m.lines_differ.iter().take(MAX_LINKS).map(|(a, b)| Json::arr([Json::from(*a), Json::from(*b)])))),
            ("dots_from", Json::from("each dot's painted quad, at its node's answer pixel; a ring (hollow) for a node asked only, a filled dot for a placed one")),
            ("lines_from", Json::from("each drawn line a shown link of the answer (pair and kind, from the data), its ends at its two nodes' answer pixels; each shown link with both ends drawn, drawn")),
            ("label_boxes", Json::from(lf.boxes)),
            ("labels_cover_dots", Json::from(lf.cover_dots)),
            ("labels_overlap", Json::from(lf.overlap)),
            ("leaders", Json::from(lf.leaders)),
            ("leaders_missing", Json::from(lf.leaders_missing)),
            ("leaders_through_dots", Json::from(lf.leaders_through_dots)),
            ("leaders_under_boxes", Json::from(lf.leaders_under_boxes)),
            ("leaders_crossing", Json::from(lf.leaders_crossing)),
            ("labels_min_gap_px", lf.min_gap.map_or(Json::Null, Json::from)),
            ("unlabelled_marked", Json::from(lf.marked)),
            ("unlabelled_unmarked", Json::from(lf.unmarked)),
            ("labels_from", Json::from("each label box the text pass placed, against every painted dot's disc (rim included) and every other placed box; a box not within 3 px of its dot's disc has a leader line painted to it; each leader painted, against every other dot's disc, every other box and every other leader; each node left unlabelled for no room or past the most labels (max_labels), against the index boxes and the marks painted that can be seen (off every dot, under no placed label box)")),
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
    Ok(j)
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
    let bool_prop = |d: &str| Json::obj([("type", Json::from("boolean")), ("description", Json::from(d))]);
    let pose_schema = Json::obj([
        ("type", Json::from("object")),
        ("maxProperties", Json::from(64)),
        ("propertyNames", Json::obj([("type", Json::from("string")), ("maxLength", Json::from(MAX_WORD))])),
        (
            "additionalProperties",
            Json::obj([
                ("type", Json::from("object")),
                (
                    "properties",
                    Json::obj([
                        ("rot", Json::obj([("type", Json::from("array")), ("minItems", Json::from(3)), ("maxItems", Json::from(3)), ("items", num("Angle (deg)", -360.0, 360.0))])),
                        ("move", Json::obj([("type", Json::from("array")), ("minItems", Json::from(3)), ("maxItems", Json::from(3)), ("items", num("Offset (m)", -2.0, 2.0))])),
                    ]),
                ),
            ]),
        ),
        ("description", Json::from("Optional explicit bone pose {bone: {rot?: [x,y,z] deg, move?: [x,y,z] m}} for homo_body/homo_head/body_plan")),
    ]);
    let props = vec![
        ("recipe", s("A recipe file under the assets root with homo, homo_body, homo_head or body_plan", MAX_PATH)),
        ("params", params),
        ("seed", int("The seed, as model_build's (default: the recipe's own); a picture's entity must be built at the same", 0, crate::world::MAX_MODEL_SEED as usize)),
        ("part", s("The person/body part, when the recipe has several", MAX_WORD)),
        ("kinds", kinds),
        ("bone", s("Only nodes on this bone (its name)", MAX_WORD)),
        ("prefix", s("Only nodes whose name starts with this", vinculum::MAX_NAME)),
        ("max_nodes", int("Nodes listed, 0..256 (default 48 concise, 256 detailed); the rest counted by bone", 0, MAX_NODES)),
        ("max_links", int("Links listed, 0..512 (default 72 concise, 512 detailed); the rest counted by bone", 0, MAX_LINKS)),
        ("response_format", Format::schema()),
        ("pose", pose_schema),
        ("live_pose", bool_prop("Follow the live animated/facial pose of picture.entity (homo_body/homo_head/body_plan)")),
        ("show_skeleton", bool_prop("Emit and draw directed rig bone segments and joint pivot rings")),
        ("show_calipers", bool_prop("Draw visual anatomical measurement spans with mm readings")),
        (
            "zoom",
            Json::obj([
                ("type", Json::from("string")),
                ("enum", Json::arr(zoom::ZOOM_LEVELS.map(Json::from))),
                ("maxLength", Json::from(16)),
                ("description", Json::from("Semantic map zoom level: macro (19-bone core + stations + macro calipers), region, or micro (dense landmarks + anomaly crosshair)")),
            ]),
        ),
        (
            "region",
            Json::obj([
                ("type", Json::from("string")),
                ("maxLength", Json::from(32)),
                ("description", Json::from("Canonical anatomical region to scope overlays & auto-frame (human: full_body, head, face, eyes, mouth, nose, ears, torso, pelvis_hips, arms, hand_l, hand_r, legs, foot_l, foot_r, hair; creature: full_body, head_snout, mouth_jaw, trunk, forelegs, hindlegs, tail, mane)")),
            ]),
        ),
        ("focus_anomaly", int("0-based index into anomalies to auto-frame at micro zoom", 0, specula_model::nervus::anomalies::MAX_ANOMALIES - 1)),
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
                        ("entity", s("Path of a model entity built from this recipe and params (e.g. /man)", MAX_PATH)),
                        ("form", Json::obj([("type", Json::from("string")), ("enum", Json::arr(FORMS.map(Json::from))), ("description", Json::from("The view under the nodes: clay (default), normals, curvature, stripes or world"))])),
                        ("show_skeleton", bool_prop("Draw directed rig bones and joint pivot rings on top of the view")),
                        ("show_calipers", bool_prop("Draw anatomical caliper spans and mm readings on top of the view")),
                        ("live_pose", bool_prop("Track the entity's live animated/facial pose on homo_body/homo_head/body_plan")),
                        ("auto_closeups", int("Pack primary macro frame + up to K (0..4) triggered anomaly micro close-up tiles into one <= 2048x2048 contact sheet PNG", 0, 4)),
                        (
                            "labels",
                            Json::obj([
                                ("type", Json::from("string")),
                                ("enum", Json::arr(LABEL_WORDS.map(Json::from))),
                                ("maxLength", Json::from(8)),
                                ("description", Json::from(format!("A label's words in the picture: short (default: {SHORT_RULE}), full (\"332 head.face.menton\") or index (\"332\"); nodes at one place share one label of their indices (\"343+344\"); the answer keeps full names"))),
                            ]),
                        ),
                    ]),
                ),
                ("required", Json::arr([Json::from("entity")])),
                ("description", Json::from("With eye and target: also takes a sight_frame of the entity with the nodes (and optional skeleton/calipers) drawn on it from one source")),
            ]),
        ),
    ];
    vec![ToolDef {
        name: "sight_nodes".into(),
        description: "A person recipe's named nodes as numbers (NERVUS.md, the nodes view): joints, landmarks, places and each \
                      station's ring of rays, placed on the body's true surface from its field (no mesh), each with its point \
                      (each coordinate a reading with its bound) or why it was not placed (a code with its numbers); links from \
                      the skeleton and the rings (bone, parent, ring) and a plan's features (feature) with their lengths and \
                      bounds; buried rays apart. A node asked and not placed (in numbers only, or an extreme not read) is \
                      listed with its asked point, parent and numbers, and drawn as a hollow ring through the surface (a ring \
                      on its parent's dot says coincides_with). At rest \
                      only: a recipe with a rig, or a person part moved in the model, is refused by name. With eye and target \
                      (sight_frame's camera arguments: in the model's frame, or the world's with 'picture') each node gets its \
                      pixel and depth. At most 256 nodes and 512 links, the rest counted by bone; filter by kinds, bone or name \
                      prefix. The answer's text is at most 196,608 bytes: past it, nodes and links are cut from the end (the \
                      'cut' says so). Every bound is written rounded up to three significant digits. Placed on your \
                      connection's thread (about 9,000 field readings). With 'picture': {entity} the same call takes a \
                      sight_frame of that model entity (clay by default) with the nodes drawn as dots, the links as lines and \
                      at most 64 labels (placed so that none covers a dot or another label; nodes at one place share one \
                      label, and each names its group in the record's together and at most 4 others in coincides_with), at \
                      the entity's world matrix; every node says whether it was drawn and labelled (or label_why), from the \
                      frame record (hidden by the surface: not yet known). The picture's surface says the level of detail \
                      under the nodes: drawn true means in the capture's draw list, and its triangles are those submitted, \
                      before the GPU's own culling. An entity whose model is not built yet is refused \
                      (entity_not_built, with its model_state)."
            .into(),
        input_schema: Json::obj([("type", Json::from("object")), ("properties", Json::obj(props)), ("required", Json::arr([Json::from("recipe")]))]),
    }]
}

pub mod driven_by;
pub mod inspect;
mod inspect_geom;
pub mod layout;
pub mod zoom;

#[cfg(test)]
mod tests;
