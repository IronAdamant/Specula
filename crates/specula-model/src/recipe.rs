//! Recipes: JSON descriptions of a model as parts made of a shape and a list of operations.
//!
//! See the crate docs for the format. Parsing validates the **whole** recipe (every field of
//! every op, including ones switched off by `when`) before anything is built, so an agent gets
//! all structural errors up front, each with a path like `parts[2].ops[0].amount`.

use std::collections::{BTreeMap, BTreeSet};

use specula_core::hash::StableHasher;
use specula_core::rng::Rng;
use specula_core::Json;

use crate::collider::{self, Collider, ColliderKind};
use crate::dmath;
use crate::error::{ErrorCode, RecipeError};
use crate::expr::Expr;
use crate::lod::{self, LodInput};
use crate::made;
use crate::math3::{self, Affine, V2, V3};
use crate::mesh::{Bounds, MeshData};
use crate::poly;
use crate::rig::{Bone, Rig, MAX_BONES};
use crate::shape::{Gradient, Jitter, Rgba, Shape};
use crate::style::{MaterialPreset, Style};

/// The recipe format version this crate reads.
pub const FORMAT_VERSION: u32 = 1;
/// The longest `about` line a recipe may have, in characters.
pub const MAX_ABOUT_CHARS: usize = 400;
// Safety limits. Recipes are agent-written input: every size that drives allocation or time is
// bounded, and counts are *predicted* before a shape or op is generated, so a hostile recipe
// gets a structured `Limit` error instead of exhausting memory.

/// Triangles in one part (any shape, any op).
pub const MAX_PART_TRIANGLES: usize = 81_920;
/// Triangles in a whole model (LOD 0), counted across parts and includes as they are built.
pub const MAX_MODEL_TRIANGLES: usize = 229_376;
/// Deepest include nesting.
pub const MAX_INCLUDE_DEPTH: usize = 4;
/// Include expansions in one build (all levels together).
pub const MAX_INCLUDES: usize = 64;
/// Parts in one recipe.
pub const MAX_PARTS: usize = 256;
/// Ops in one part's `ops` or in `finish`.
pub const MAX_OPS: usize = 64;
/// Rows in a lathe profile, loft stations or a sweep path (before smoothing).
pub const MAX_ROWS: usize = 512;
/// Points in an outline after resampling and bevelling.
pub const MAX_OUTLINE_POINTS: usize = 1024;
/// Points in a sweep profile.
pub const MAX_PROFILE_POINTS: usize = 256;
/// Rings in a sweep after smoothing.
pub const MAX_SWEEP_RINGS: usize = 4096;
/// Largest coordinate (metres) any vertex may reach.
pub const MAX_EXTENT_M: f32 = 10_000.0;

// ---------------------------------------------------------------------------------------------
// Schema

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Num,
    Int,
    Bool,
    Axis,
    Color,
    Vec2,
    Vec3,
    /// A number (uniform) or a 3-vector.
    Scale,
    Nums,
    /// A list of number lists, each 2–4 long.
    Rows,
    Colors,
    Outline,
    Jitter,
    /// Boolean operands: shape nodes, each with optional `ops` (tier 2).
    Operands,
    /// An SDF node or a list of them (tier 3).
    Sdf,
    Sdfs,
    /// A sub-object with its own schema, or a list of them.
    Obj(&'static [Field]),
    Objs(&'static [Field]),
    /// A material preset name of the style.
    Material,
    /// One of these strings.
    Choice(&'static [&'static str]),
    /// A number (or expression) or one of these named presets.
    NumOrChoice(&'static [&'static str]),
    /// One shape node with optional `ops` (scatter items).
    ShapeOps,
    /// Parameter ranges: `{name: n | [min, max]}`.
    Ranges,
    /// An identifier (a part name, a texture name).
    Name,
    /// A form's parameters by name (`args` of a `form` shape or outline: `recipe::form`).
    FormArgs,
    /// An inline [`crate::nervus::planum_data::BodyPlanData`] JSON object.
    BodyPlan,
    /// A rig-only or full [`crate::nervus::planum_data::BodyPlanRigData`] JSON object.
    BodyPlanRig,
    /// A safe relative plan file path (`plans/<name>.plan.json` or `<name>`).
    PlanFile,
    /// A map of named numbers/expressions (`scales`).
    NumMap,
    /// A map of role/part names to colours (`#rrggbb`, palette, material or style role).
    ColorMap,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Field {
    name: &'static str,
    kind: Kind,
    required: bool,
}

const fn o(name: &'static str, kind: Kind) -> Field {
    Field { name, kind, required: false }
}
const fn r(name: &'static str, kind: Kind) -> Field {
    Field { name, kind, required: true }
}

use Kind::*;

const OUTLINE: &[Field] = &[
    o("points", Rows),
    o("rect", Vec2),
    o("sides", Int),
    o("radius", Num),
    o("arch", Vec2),
    o("segments", Int),
    o("star", Int),
    o("inner", Num),
    o("rotate", Num),
    o("bevel", Num),
    o("roundness", Num),
    o("resample", Int),
    o("jitter", Num),
    o("scale", Vec2),
    o("offset", Vec2),
    o("form", Name),
    o("args", FormArgs),
    o("detail", Int),
];
const JITTER: &[Field] = &[o("offset", Vec3), o("rotate", Vec3), o("scale", Num)];

/// A recipe's own fields (the parser refuses any other; [`schema`] says what each is).
const TOP_FIELDS: &[&str] =
    &["recipe", "name", "about", "description", "category", "dna", "seed", "params", "let", "budget", "lods", "collider", "smooth_angle", "rig", "parts", "finish", "textures", "wind", "edits"];
/// A part's fields (likewise).
const PART_FIELDS: &[&str] =
    &["name", "material", "color", "when", "shape", "include", "generate", "params", "ops", "smooth_angle", "lod_detail", "bones", "blend", "texture", "uv_scale", "note"];

/// Shape generators (a part's `shape`).
const SHAPES: &[(&str, &[Field])] = &[
    ("box", &[r("size", Vec3), o("bevel", Num)]),
    ("cylinder", &[r("radius", Num), r("height", Num), o("sides", Int), o("bevel", Num), o("radius_top", Num)]),
    ("cone", &[r("radius", Num), r("height", Num), o("sides", Int)]),
    ("sphere", &[r("radius", Num), o("subdivisions", Int)]),
    ("torus", &[r("radius", Num), r("tube", Num), o("segments", Int), o("sides", Int)]),
    ("capsule", &[r("radius", Num), r("height", Num), o("segments", Int), o("rings", Int)]),
    ("plane", &[r("size", Vec2), o("divisions", Vec2)]),
    (
        "extrude",
        &[
            r("outline", Outline),
            r("height", Num),
            o("taper", Num),
            o("bevel", Num),
            o("corner_bevel", Num),
            o("segments", Int),
            o("cap_inset", Vec2),
        ],
    ),
    ("loft", &[r("outline", Outline), r("stations", Rows), o("corner_bevel", Num)]),
    ("lathe", &[r("profile", Rows), o("segments", Int), o("caps", Bool)]),
    (
        "sweep",
        &[
            r("profile", Outline),
            r("path", Rows),
            o("scales", Nums),
            o("twist", Num),
            o("closed", Bool),
            o("caps", Bool),
            o("up", Vec3),
            o("smooth", Int),
        ],
    ),
    ("union", procgen::CSG_FIELDS),
    ("difference", procgen::CSG_FIELDS),
    ("intersection", procgen::CSG_FIELDS),
    ("sdf", procgen::SDF_FIELDS),
    ("figure", procgen::FIGURE_FIELDS),
    ("homo", procgen::HOMO_FIELDS),
    ("homo_head", procgen::HOMO_HEAD_FIELDS),
    ("homo_body", procgen::HOMO_BODY_FIELDS),
    ("body_plan", procgen::BODY_PLAN_FIELDS),
    ("pilus", procgen::PILUS_FIELDS),
    ("garment", procgen::GARMENT_FIELDS),
    ("body", caro::BODY_FIELDS),
    ("form", form::FORM_FIELDS),
];

/// Operations (a part's `ops`, the recipe's `finish`).
const OPS: &[(&str, &[Field])] = &[
    ("move", &[r("by", Vec3)]),
    ("rotate", &[r("deg", Vec3), o("pivot", Vec3)]),
    ("scale", &[r("by", Scale), o("pivot", Vec3)]),
    ("mirror", &[r("axis", Axis), o("keep", Bool)]),
    ("array", &[r("count", Int), r("offset", Vec3), o("jitter", Jitter)]),
    ("radial", &[r("count", Int), o("axis", Vec3), o("angle", Num), o("jitter", Jitter)]),
    ("subdivide", &[o("levels", Int)]),
    ("displace", &[r("amount", Num), o("scale", Num), o("octaves", Int), o("axes", Vec3)]),
    ("taper", &[o("axis", Axis), o("from", Num), r("to", Num)]),
    ("twist", &[r("deg_per_m", Num)]),
    ("lean", &[o("x", Num), o("z", Num)]),
    ("bend", &[r("deg_per_m", Num)]),
    ("weld", &[o("eps", Num)]),
    ("color", &[r("color", Color)]),
    ("gradient", &[o("axis", Axis), r("from", Color), r("to", Color), o("range", Vec2), o("absolute", Bool), o("strength", Num), o("keep_outside", Bool)]),
    ("bands", &[o("axis", Axis), r("colors", Colors), r("width", Num), o("wobble", Num)]),
    ("noise_tint", &[r("amount", Num), o("scale", Num)]),
    ("ao", &[o("amount", Num)]),
    ("ground_shade", &[o("amount", Num), o("height", Num)]),
    ("bevel_tint", &[r("color", Color), o("amount", Num)]),
];

/// Names of every shape generator (for docs and tools).
pub fn shape_names() -> Vec<&'static str> {
    SHAPES.iter().map(|(n, _)| *n).collect()
}

/// A shape generator's fields as the recipe's own field table declares them: `(name, required,
/// what it takes)`, for tools that show them (`formae_list`'s figure); `None` for no such
/// generator.
pub fn shape_fields(name: &str) -> Option<Vec<(&'static str, bool, &'static str)>> {
    SHAPES.iter().find(|(n, _)| *n == name).map(|(_, fields)| fields.iter().map(|f| (f.name, f.required, f.kind.word())).collect())
}

impl Kind {
    /// What a field of this kind takes, in a word or two.
    fn word(self) -> &'static str {
        match self {
            Num => "number",
            Int => "whole number",
            Bool => "true or false",
            Axis => "axis",
            Color => "colour",
            Vec2 => "[x, y]",
            Vec3 => "[x, y, z]",
            Scale => "number or [x, y, z]",
            Nums => "numbers",
            Rows => "rows of numbers",
            Colors => "colours",
            Outline => "outline",
            Jitter => "jitter",
            Operands => "shapes",
            Sdf | Sdfs => "distance-field nodes",
            Obj(_) => "object",
            Objs(_) => "objects",
            Material => "material",
            Choice(_) => "one of a list",
            NumOrChoice(_) => "number or preset",
            ShapeOps => "a shape",
            Ranges => "ranges",
            Name => "name",
            FormArgs => "a form's parameters",
            BodyPlan => "body plan object",
            BodyPlanRig => "body plan rig object",
            PlanFile => "plan path (plans/<name>.plan.json)",
            NumMap => "named numbers",
            ColorMap => "named colours",
        }
    }
}

/// Names of every operation.
pub fn op_names() -> Vec<&'static str> {
    OPS.iter().map(|(n, _)| *n).collect()
}

// ---------------------------------------------------------------------------------------------
// Parsed recipe

#[derive(Clone, Debug)]
enum Val {
    Num(Expr),
    Bool(bool),
    Str(String),
    List(Vec<Val>),
    Obj(Node),
    BodyPlan(Box<crate::nervus::planum_data::BodyPlanData>),
    BodyPlanRig(Box<crate::nervus::planum_data::BodyPlanRigData>),
}

#[derive(Clone, Debug)]
struct Node {
    path: String,
    op: String,
    when: Option<Expr>,
    fields: Vec<(String, Val)>,
}

impl Node {
    fn get(&self, name: &str) -> Option<&Val> {
        self.fields.iter().find(|(k, _)| k == name).map(|(_, v)| v)
    }
    fn at(&self, name: &str) -> String {
        format!("{}.{name}", self.path)
    }
}

/// A declared parameter.
#[derive(Clone, Debug, PartialEq)]
pub struct ParamDef {
    pub name: String,
    pub default: f64,
    pub min: f64,
    pub max: f64,
    pub integer: bool,
}

#[derive(Clone, Debug)]
enum Source {
    Shape(Node),
    Include { asset: String, params: Vec<(String, Expr)> },
    /// A tier-4 generator (building, scatter, terrain): several pieces.
    Generate(Node),
}

#[derive(Clone, Debug)]
struct PartDef {
    path: String,
    name: String,
    material: Option<String>,
    color: Option<String>,
    when: Option<Expr>,
    source: Source,
    ops: Vec<Node>,
    smooth_angle: Option<Expr>,
    lod_detail: Option<Expr>,
    /// Bones this part's vertices may bind to (names in the recipe's rig; empty = the root).
    bones: Vec<String>,
    /// Joint blend band in metres (overrides the rig's `blend`).
    blend: Option<Expr>,
    /// A texture graph (by name in `textures`) and its metres per repeat.
    texture: Option<String>,
    uv_scale: Option<Expr>,
    /// Optional prop sockets / landmarks declared directly on this part (`"sockets"` / `"landmarks"`).
    sockets: Vec<landmarks::SocketDef>,
}

/// A bone as written in the recipe (a `mirror` bone also produces a twin with `mirror_x`).
#[derive(Clone, Debug)]
struct BoneDef {
    path: String,
    name: String,
    parent: Option<usize>,
    head: Val,
    tail: Option<Val>,
    /// The `_r` twin of a mirrored `_l` bone: X is negated.
    mirror_x: bool,
}

#[derive(Clone, Debug)]
struct RigDef {
    blend: Option<Expr>,
    bones: Vec<BoneDef>,
    /// A rig made from a measured body (`"figure"`): the bones are [`crate::figure::BONES`]
    /// and their places come from the body when the recipe is built.
    figure: Option<Node>,
    /// A rig made from a measured person (`"homo"`): the bones are [`crate::figure::BONES`]
    /// and their places come from [`crate::figure::bones`] with zero SDF work.
    homo: Option<Node>,
    /// A rig extracted from a species-agnostic [`crate::nervus::planum_data::BodyPlanData`]
    /// (`"body_plan"`) with zero mesh or subdivision work.
    body_plan: Option<Node>,
}

/// A parsed, validated recipe (not yet built).
#[derive(Clone, Debug)]
pub struct Recipe {
    pub name: String,
    pub category: Option<String>,
    /// Optional character DNA identifier (`"dna": "<id>"` -> `assets/characters/<id>.dna.json`).
    pub dna: Option<String>,
    pub seed: u64,
    pub params: Vec<ParamDef>,
    lets: Vec<(String, Expr)>,
    max_triangles: Option<Expr>,
    min_triangles: Option<Expr>,
    pub lod_ratios: Vec<f32>,
    pub collider: ColliderKind,
    smooth_angle: Option<Expr>,
    parts: Vec<PartDef>,
    finish: Vec<Node>,
    rig: Option<RigDef>,
    /// Texture graphs by name: parsed inline, or a library recipe's name.
    textures: Vec<(String, TexSource)>,
    /// How the model sways in the world's wind (foliage), if at all.
    pub wind: Option<WindDef>,
    /// Paint strokes, applied to the built model's vertex colours in order ([`PaintEdit`]).
    pub edits: Vec<PaintEdit>,
    /// Optional top-level prop sockets / landmarks (`"sockets"` / `"landmarks"`).
    sockets: Vec<landmarks::SocketDef>,
}

/// Most strokes a recipe's `"edits"` hold (as a terrain's).
pub const MAX_PAINT_EDITS: usize = 512;
/// A stroke's radius, metres.
pub const PAINT_RADIUS: (f64, f64) = (0.005, 64.0);
/// How far from the model's origin a stroke may be centred, metres.
pub const PAINT_REACH: f64 = 10_000.0;

/// One of a recipe's `"edits"`: a paint stroke as data, `{"op": "paint", "at": [x, y, z],
/// "radius": m, "color": "#rrggbb" or a palette name, "amount": 0..1}`. Every vertex of the built
/// model within `radius` of `at` (model space, metres) takes the colour, fully at the centre and
/// easing to nothing at the rim, times `amount`; alpha (the wind's painted weight) is left as it
/// is. Strokes apply in order, after the parts are built and before the LODs are made, so every
/// LOD carries them. Textured parts don't read vertex colours and are left alone. A recipe's
/// edits are its own model's: they are not applied where another recipe includes it.
///
/// This is the editor's vertex-paint tool as data (docs/design/EDITOR.md, "Draw tools"): a stroke
/// is a line in the recipe's file, so it is journaled, undoable and readable like the rest.
#[derive(Clone, Debug, PartialEq)]
pub struct PaintEdit {
    pub at: [f32; 3],
    pub radius: f32,
    /// A palette or material name, or `#rrggbb` (known to the style the recipe was parsed with).
    pub color: String,
    pub amount: f32,
}

fn paint_edits(v: &Json, style: &Style) -> Result<Vec<PaintEdit>, RecipeError> {
    let items = v.as_array().ok_or_else(|| type_err("edits", "a list of strokes {op, at, radius, color, amount}"))?;
    if items.len() > MAX_PAINT_EDITS {
        return Err(e("edits", ErrorCode::Limit, format!("{} strokes; at most {MAX_PAINT_EDITS} (bake them into the parts' colours, or start the list again)", items.len()))
            .with_numbers(items.len() as f64, MAX_PAINT_EDITS as f64));
    }
    let mut out = Vec::with_capacity(items.len());
    for (i, item) in items.iter().enumerate() {
        let at_path = |k: &str| format!("edits[{i}].{k}");
        let o = item.as_object().ok_or_else(|| type_err(&format!("edits[{i}]"), "an object {op, at, radius, color, amount}"))?;
        for (k, _) in o {
            if !["op", "at", "radius", "color", "amount", "note"].contains(&k.as_str()) {
                return Err(e(&at_path(k), ErrorCode::UnknownField, "a stroke accepts: op, at, radius, color, amount, note"));
            }
        }
        let g = |k: &str| o.iter().find(|(n, _)| n == k).map(|(_, v)| v);
        if let Some(op) = g("op") {
            if op.as_str() != Some("paint") {
                return Err(e(&at_path("op"), ErrorCode::OutOfRange, "the only op is \"paint\""));
            }
        }
        let at = g("at").and_then(Json::as_array).filter(|a| a.len() == 3).ok_or_else(|| e(&at_path("at"), ErrorCode::MissingField, "a stroke needs \"at\": [x, y, z] in the model's metres"))?;
        let mut centre = [0.0f32; 3];
        for (k, c) in at.iter().enumerate() {
            let x = c.as_f64().filter(|x| x.is_finite()).ok_or_else(|| type_err(&at_path("at"), "three finite numbers"))?;
            if x.abs() > PAINT_REACH {
                return Err(e(&at_path("at"), ErrorCode::OutOfRange, format!("a stroke is centred within {PAINT_REACH} m of the model's origin")).with_numbers(x, PAINT_REACH));
            }
            centre[k] = x as f32;
        }
        let radius = g("radius").and_then(Json::as_f64).ok_or_else(|| e(&at_path("radius"), ErrorCode::MissingField, "a stroke needs a \"radius\" in metres"))?;
        if !(PAINT_RADIUS.0..=PAINT_RADIUS.1).contains(&radius) {
            return Err(e(&at_path("radius"), ErrorCode::OutOfRange, format!("radius must be {}..{} m", PAINT_RADIUS.0, PAINT_RADIUS.1)).with_numbers(radius, PAINT_RADIUS.1));
        }
        let color = g("color").and_then(Json::as_str).ok_or_else(|| e(&at_path("color"), ErrorCode::MissingField, "a stroke needs a \"color\": #rrggbb or a palette name"))?;
        if style.color(color).is_none() {
            return Err(e(&at_path("color"), ErrorCode::OutOfRange, "not #rrggbb, nor a colour or material of the style"));
        }
        let amount = match g("amount") {
            None => 1.0,
            Some(a) => a.as_f64().filter(|a| (0.0..=1.0).contains(a)).ok_or_else(|| e(&at_path("amount"), ErrorCode::OutOfRange, "amount must be 0..1").with_numbers(a.as_f64().unwrap_or(f64::NAN), 1.0))?,
        };
        out.push(PaintEdit { at: centre, radius: radius as f32, color: color.to_owned(), amount: amount as f32 });
    }
    Ok(out)
}

/// Applies a recipe's paint strokes to its built parts (see [`PaintEdit`]). Work: every stroke
/// looks at every vertex once (charged before it starts).
fn apply_paint(edits: &[PaintEdit], built: &mut [BuiltPart], style: &Style, tally: &Tally) -> Result<(), RecipeError> {
    if edits.is_empty() {
        return Ok(());
    }
    let vertices: u64 = built.iter().filter(|b| b.uv_scale.is_none()).map(|b| b.shape.positions.len() as u64).sum();
    charge(tally, "edits", vertices.saturating_mul(edits.len() as u64).saturating_mul(crate::work::PAINT_VERTEX))?;
    for ed in edits {
        let color = style.color(&ed.color).unwrap_or([1.0; 4]);
        let r2 = ed.radius * ed.radius;
        for b in built.iter_mut().filter(|b| b.uv_scale.is_none()) {
            for (p, c) in b.shape.positions.iter().zip(b.shape.colors.iter_mut()) {
                let (dx, dy, dz) = (p[0] - ed.at[0], p[1] - ed.at[1], p[2] - ed.at[2]);
                let d2 = dx * dx + dy * dy + dz * dz;
                if d2 >= r2 {
                    continue;
                }
                // 1 at the centre, 0 at the rim, eased (no square root: the same on every platform).
                let t = 1.0 - d2 / r2;
                let w = ed.amount * t * t * (3.0 - 2.0 * t);
                for k in 0..3 {
                    c[k] += (color[k] - c[k]) * w;
                }
            }
        }
    }
    Ok(())
}

/// A recipe's `"wind"`: its draws sway in the world's wind (`world_env {wind}`), weighted by
/// height (0 at y = 0, rising as the square to 1 at `height`) or by paint (the vertex colour's
/// alpha). Deterministic in simulation time; the scene, the sun's shadow and sight's ID buffer
/// all move the same vertices.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindDef {
    /// Metres of sway at full weight in a strength-1 wind, 0.005..=1.
    pub amount: f32,
    /// Where the weight reaches 1 (m, 0.03..=8); `None`: the model's height.
    pub height: Option<f32>,
    pub painted: bool,
}

/// A built model's wind term (see [`WindDef`]), its height resolved.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wind {
    pub amount: f32,
    pub height: f32,
    pub painted: bool,
}

fn wind_def(v: &Json) -> Result<WindDef, RecipeError> {
    let o = v.as_object().ok_or_else(|| type_err("wind", "an object: {amount, height, painted}"))?;
    for (k, _) in o {
        if !["amount", "height", "painted", "note"].contains(&k.as_str()) {
            return Err(e(&format!("wind.{k}"), ErrorCode::UnknownField, "wind accepts: amount, height, painted, note"));
        }
    }
    let g = |k: &str| o.iter().find(|(n, _)| n == k).map(|(_, v)| v);
    let num = |k: &str, lo: f64, hi: f64| -> Result<Option<f32>, RecipeError> {
        match g(k) {
            None => Ok(None),
            Some(v) => {
                let x = v.as_f64().ok_or_else(|| type_err(&format!("wind.{k}"), "a number"))?;
                if !(lo..=hi).contains(&x) {
                    return Err(e(&format!("wind.{k}"), ErrorCode::OutOfRange, format!("{k} must be {lo}..{hi}")).with_numbers(x, hi));
                }
                Ok(Some(x as f32))
            }
        }
    };
    let amount = num("amount", 0.005, 1.0)?.ok_or_else(|| e("wind.amount", ErrorCode::MissingField, "wind needs an \"amount\": metres of sway at the tips in a breeze (0.005..1; grass about 0.08)"))?;
    let height = num("height", 0.03, 8.0)?;
    let painted = match g("painted") {
        None => false,
        Some(v) => v.as_bool().ok_or_else(|| type_err("wind.painted", "true or false"))?,
    };
    Ok(WindDef { amount, height, painted })
}

#[derive(Clone, Debug)]
enum TexSource {
    Inline(Box<crate::texgraph::TexGraph>),
    Library(String),
}

fn e(path: &str, code: ErrorCode, msg: impl Into<String>) -> RecipeError {
    RecipeError::new(path, code, msg)
}

fn type_err(path: &str, want: &str) -> RecipeError {
    e(path, ErrorCode::WrongType, format!("expected {want}"))
}

struct Parser<'a> {
    style: &'a Style,
    known: BTreeSet<String>,
}

impl Parser<'_> {
    fn expr(&self, path: &str, v: &Json) -> Result<Expr, RecipeError> {
        let ex = match v {
            Json::Num(x) => {
                if !x.is_finite() {
                    return Err(e(path, ErrorCode::OutOfRange, "number must be finite"));
                }
                Expr::Num(*x)
            }
            Json::Str(s) => Expr::parse(s).map_err(|er| e(path, ErrorCode::Expression, format!("{} in \"{s}\"", er.message)).with_offset(er.offset))?,
            _ => return Err(type_err(path, "a number or an expression string")),
        };
        let mut names = Vec::new();
        ex.vars(&mut names);
        if let Some(bad) = names.iter().find(|n| !self.known.contains(*n)) {
            let known: Vec<&str> = self.known.iter().map(|s| s.as_str()).collect();
            return Err(e(path, ErrorCode::UnknownName, format!("unknown name '{bad}' (known: {})", known.join(", "))));
        }
        Ok(ex)
    }

    fn color_name(&self, path: &str, v: &Json) -> Result<String, RecipeError> {
        let s = v.as_str().ok_or_else(|| type_err(path, "a colour string (\"#rrggbb\" or a palette name)"))?;
        if self.style.color(s).is_none() {
            let mut names: Vec<&str> = self.style.palette.keys().map(|k| k.as_str()).collect();
            names.extend(self.style.materials.keys().map(|k| k.as_str()));
            return Err(e(path, ErrorCode::UnknownColor, format!("'{s}' is not #rrggbb or a palette/material name ({})", names.join(", "))));
        }
        Ok(s.to_string())
    }

    fn list<'j>(&self, path: &str, v: &'j Json, want: &str) -> Result<&'j [Json], RecipeError> {
        v.as_array().ok_or_else(|| type_err(path, want))
    }

    fn value(&self, path: &str, kind: Kind, v: &Json) -> Result<Val, RecipeError> {
        Ok(match kind {
            Num | Int => Val::Num(self.expr(path, v)?),
            Bool => Val::Bool(v.as_bool().ok_or_else(|| type_err(path, "true or false"))?),
            Axis => match v.as_str() {
                Some(a @ ("x" | "y" | "z")) => Val::Str(a.to_string()),
                _ => return Err(type_err(path, "\"x\", \"y\" or \"z\"")),
            },
            Color => Val::Str(self.color_name(path, v)?),
            Vec2 | Vec3 => {
                let n = if kind == Vec2 { 2 } else { 3 };
                let items = self.list(path, v, &format!("a list of {n} numbers"))?;
                if items.len() != n {
                    return Err(type_err(path, &format!("a list of {n} numbers (got {})", items.len())));
                }
                Val::List(items.iter().enumerate().map(|(i, x)| self.expr(&format!("{path}[{i}]"), x).map(Val::Num)).collect::<Result<_, _>>()?)
            }
            Scale => match v {
                Json::Arr(_) => self.value(path, Vec3, v)?,
                _ => Val::Num(self.expr(path, v)?),
            },
            Nums => {
                let items = self.list(path, v, "a list of numbers")?;
                Val::List(items.iter().enumerate().map(|(i, x)| self.expr(&format!("{path}[{i}]"), x).map(Val::Num)).collect::<Result<_, _>>()?)
            }
            Rows => {
                let items = self.list(path, v, "a list of points")?;
                if items.is_empty() {
                    return Err(type_err(path, "at least one point"));
                }
                let mut rows = Vec::with_capacity(items.len());
                for (i, row) in items.iter().enumerate() {
                    let p = format!("{path}[{i}]");
                    let cells = self.list(&p, row, "a point [a, b] (2 to 7 numbers)")?;
                    if !(2..=7).contains(&cells.len()) {
                        return Err(type_err(&p, "a point with 2 to 7 numbers"));
                    }
                    rows.push(Val::List(cells.iter().enumerate().map(|(k, x)| self.expr(&format!("{p}[{k}]"), x).map(Val::Num)).collect::<Result<_, _>>()?));
                }
                Val::List(rows)
            }
            Colors => {
                let items = self.list(path, v, "a list of colours")?;
                if items.is_empty() {
                    return Err(type_err(path, "at least one colour"));
                }
                Val::List(items.iter().enumerate().map(|(i, x)| self.color_name(&format!("{path}[{i}]"), x).map(Val::Str)).collect::<Result<_, _>>()?)
            }
            Outline => match v {
                Json::Arr(_) => self.value(path, Rows, v)?,
                Json::Obj(_) => {
                    let n = self.node(path, v, "outline", OUTLINE, false)?;
                    let forms = ["points", "rect", "sides", "arch", "star", "form"].iter().filter(|f| n.get(f).is_some()).count();
                    if forms != 1 {
                        return Err(e(path, ErrorCode::WrongType, "an outline needs exactly one of points, rect, sides (+radius), arch, star (+radius, inner), form (+args, detail)"));
                    }
                    if n.get("form").is_some() {
                        // (A field that would do nothing beside a form is refused, never ignored: its
                        // own numbers are in `args`.)
                        if let Some(k) = ["radius", "inner", "segments", "roundness"].iter().find(|k| n.get(k).is_some()) {
                            return Err(e(&n.at(k), ErrorCode::Geometry, format!("\"{k}\" would do nothing beside a \"form\": the form's own numbers go in \"args\"")));
                        }
                        self.check_form(&n, true)?;
                    } else if let Some(k) = ["args", "detail"].iter().find(|k| n.get(k).is_some()) {
                        return Err(e(&n.at(k), ErrorCode::Geometry, format!("\"{k}\" is a \"form\" outline's: it would do nothing here")));
                    }
                    if (n.get("sides").is_some() || n.get("star").is_some()) && n.get("radius").is_none() {
                        return Err(e(&n.at("radius"), ErrorCode::MissingField, "sides/star outlines need a radius"));
                    }
                    Val::Obj(n)
                }
                _ => return Err(type_err(path, "an outline: a list of [x, z] points or an object")),
            },
            Jitter => Val::Obj(self.node(path, v, "jitter", JITTER, false)?),
            FormArgs => self.form_args(path, v)?,
            Operands | Sdf | Sdfs | Obj(_) | Objs(_) | Material | Choice(_) | NumOrChoice(_) | ShapeOps | Ranges | Name | BodyPlan | BodyPlanRig | PlanFile | NumMap | ColorMap => {
                self.procgen_value(path, kind, v)?
            }
        })
    }

    /// Parses an object against `schema`. `with_op`: the object carries `op` and `when`.
    fn node(&self, path: &str, v: &Json, op: &str, schema: &[Field], with_op: bool) -> Result<Node, RecipeError> {
        let obj = v.as_object().ok_or_else(|| type_err(path, "an object"))?;
        let mut node = Node { path: path.to_string(), op: op.to_string(), when: None, fields: Vec::new() };
        for (k, val) in obj {
            let fpath = format!("{path}.{k}");
            if with_op && k == "op" {
                continue;
            }
            if with_op && k == "when" {
                node.when = Some(self.expr(&fpath, val)?);
                continue;
            }
            if k == "note" {
                continue; // free-text comment for humans and agents
            }
            let Some(f) = schema.iter().find(|f| f.name == k) else {
                let names: Vec<&str> = schema.iter().map(|f| f.name).collect();
                // An outline written as a library word (`{"heart": ...}`) is told how to name it.
                let hint = if op == "outline" { form::library_hint(k, false).map_or(String::new(), |h| format!("; {h}")) } else { String::new() };
                return Err(e(&fpath, ErrorCode::UnknownField, format!("'{k}' is not a field of '{op}'{hint}; it accepts: {}{}", names.join(", "), if with_op { ", when, note" } else { "" })));
            };
            if node.get(k).is_some() {
                return Err(e(&fpath, ErrorCode::WrongType, "duplicate field"));
            }
            node.fields.push((k.clone(), self.value(&fpath, f.kind, val)?));
        }
        for f in schema.iter().filter(|f| f.required) {
            if node.get(f.name).is_none() {
                return Err(e(&format!("{path}.{}", f.name), ErrorCode::MissingField, format!("'{op}' needs '{}'", f.name)));
            }
        }
        if op == "form" {
            self.check_form(&node, false)?;
        }
        if op == "body_plan" {
            self.check_body_plan(&node)?;
        }
        if op == "pilus" {
            self.check_pilus(&node)?;
        }
        if op == "garment" {
            self.check_garment(&node)?;
        }
        Ok(node)
    }

    fn op_node(&self, path: &str, v: &Json, table: &[(&str, &[Field])], what: &str) -> Result<Node, RecipeError> {
        let obj = v.as_object().ok_or_else(|| type_err(path, "an object with an \"op\""))?;
        let name = obj
            .iter()
            .find(|(k, _)| k == "op")
            .and_then(|(_, v)| v.as_str())
            .ok_or_else(|| e(&format!("{path}.op"), ErrorCode::MissingField, format!("every {what} needs \"op\"")))?;
        let Some((_, schema)) = table.iter().find(|(n, _)| *n == name) else {
            let names: Vec<&str> = table.iter().map(|(n, _)| *n).collect();
            // A shape the modeller does not know may be one of the shape library's: said first,
            // with how to write it (or the library's nearest names).
            let hint = if what == "shape" { form::library_hint(name, true).map_or(String::new(), |h| format!("; {h}")) } else { String::new() };
            return Err(e(&format!("{path}.op"), ErrorCode::UnknownOp, format!("unknown {what} '{name}'{hint} (known {what}s: {})", names.join(", "))));
        };
        self.node(path, v, name, schema, true)
    }

    fn ops(&self, path: &str, v: Option<&Json>) -> Result<Vec<Node>, RecipeError> {
        let Some(v) = v else { return Ok(Vec::new()) };
        let items = v.as_array().ok_or_else(|| type_err(path, "a list of ops"))?;
        if items.len() > MAX_OPS {
            return Err(e(path, ErrorCode::Limit, format!("{} ops; at most {MAX_OPS}", items.len())).with_numbers(items.len() as f64, MAX_OPS as f64));
        }
        items.iter().enumerate().map(|(i, x)| self.op_node(&format!("{path}[{i}]"), x, OPS, "op")).collect()
    }

    /// The `rig` section: bones parents-first, `_l` bones with `"mirror": true` gain an `_r` twin
    /// right after them. Or `"figure"` / `"homo"` / `"body_plan"`, a body's skeleton extracted
    /// directly without mesh work.
    fn rig(&self, v: &Json) -> Result<RigDef, RecipeError> {
        let o = v.as_object().ok_or_else(|| type_err("rig", "{\"bones\": [...], \"blend\": metres}"))?;
        let mut blend = None;
        let mut items = None;
        let mut figure = None;
        let mut homo = None;
        let mut body_plan = None;
        for (k, x) in o {
            match k.as_str() {
                "blend" => blend = Some(self.expr("rig.blend", x)?),
                "bones" => items = Some(x.as_array().ok_or_else(|| type_err("rig.bones", "a list of bones"))?),
                "figure" => figure = Some(self.node("rig.figure", x, "figure", procgen::FIGURE_FIELDS, false)?),
                "homo" => homo = Some(self.node("rig.homo", x, "homo", procgen::HOMO_RIG_FIELDS, false)?),
                "body_plan" => body_plan = Some(self.node("rig.body_plan", x, "body_plan", procgen::BODY_PLAN_RIG_FIELDS, false)?),
                "note" => {}
                _ => return Err(e(&format!("rig.{k}"), ErrorCode::UnknownField, "a rig accepts: bones, figure, homo, body_plan, blend, note")),
            }
        }
        let body_bones = |path: &str| -> Vec<BoneDef> {
            crate::figure::BONES
                .iter()
                .map(|(name, parent)| BoneDef {
                    path: path.to_string(),
                    name: (*name).to_string(),
                    parent: parent.and_then(|p| crate::figure::BONES.iter().position(|(n, _)| *n == p)),
                    head: Val::List(Vec::new()),
                    tail: None,
                    mirror_x: false,
                })
                .collect()
        };
        if let Some(figure) = figure {
            if items.is_some() {
                return Err(e("rig.bones", ErrorCode::InvalidRig, "a rig has \"bones\" or a \"figure\", not both"));
            }
            if homo.is_some() {
                return Err(e("rig.homo", ErrorCode::InvalidRig, "a rig has \"figure\" or \"homo\", not both"));
            }
            if body_plan.is_some() {
                return Err(e("rig.body_plan", ErrorCode::InvalidRig, "a rig has \"figure\" or \"body_plan\", not both"));
            }
            return Ok(RigDef { blend, bones: body_bones("rig.figure"), figure: Some(figure), homo: None, body_plan: None });
        }
        if let Some(homo) = homo {
            if items.is_some() {
                return Err(e("rig.bones", ErrorCode::InvalidRig, "a rig has \"bones\" or \"homo\", not both"));
            }
            if body_plan.is_some() {
                return Err(e("rig.body_plan", ErrorCode::InvalidRig, "a rig has \"homo\" or \"body_plan\", not both"));
            }
            let mut bones = body_bones("rig.homo");
            let has_expr_full = matches!(homo.get("expressions_full"), Some(Val::Bool(true)));
            let has_expr = matches!(homo.get("expressions"), Some(Val::Bool(true))) || has_expr_full;
            let head_idx = bones.iter().position(|b| b.name == "head");
            let jaw_idx = if matches!(homo.get("jaw"), Some(Val::Bool(true))) || has_expr {
                let idx = bones.len();
                bones.push(BoneDef { path: "rig.homo".to_string(), name: "jaw".to_string(), parent: head_idx, head: Val::List(Vec::new()), tail: None, mirror_x: false });
                Some(idx)
            } else {
                None
            };
            if has_expr {
                for name in crate::homo::forma::EXPRESSION_BONE_NAMES {
                    bones.push(BoneDef { path: "rig.homo".to_string(), name: name.to_string(), parent: head_idx, head: Val::List(Vec::new()), tail: None, mirror_x: false });
                }
            }
            if has_expr_full {
                for (i, &name) in crate::homo::forma::FULL_EXPRESSION_BONE_NAMES.iter().enumerate() {
                    let parent = if 29 + i >= crate::homo::forma::BONE_LIP_LO as usize { jaw_idx } else { head_idx };
                    bones.push(BoneDef { path: "rig.homo".to_string(), name: name.to_string(), parent, head: Val::List(Vec::new()), tail: None, mirror_x: false });
                }
            }
            return Ok(RigDef { blend, bones, figure: None, homo: Some(homo), body_plan: None });
        }
        if let Some(bp) = body_plan {
            if items.is_some() {
                return Err(e("rig.bones", ErrorCode::InvalidRig, "a rig has \"bones\" or \"body_plan\", not both"));
            }
            self.check_body_plan(&bp)?;
            let known_rig = match (bp.get("plan"), bp.get("file")) {
                (Some(Val::BodyPlanRig(d)), _) => Some(d.build_rig().map_err(|er| e("rig.body_plan", ErrorCode::InvalidRig, er.to_string()))?),
                (_, Some(Val::Str(stem))) => match crate::nervus::planum_data::builtin_plan(stem) {
                    Some(text) => {
                        let d = crate::nervus::planum_data::BodyPlanRigData::from_json_str(text)
                            .map_err(|er| e("rig.body_plan.file", ErrorCode::InvalidRig, er.to_string()))?;
                        Some(d.build_rig().map_err(|er| e("rig.body_plan.file", ErrorCode::InvalidRig, er.to_string()))?)
                    }
                    None => None,
                },
                _ => None,
            };
            let bones = known_rig
                .map(|r| {
                    r.bones
                        .into_iter()
                        .map(|b| BoneDef {
                            path: "rig.body_plan".to_string(),
                            name: b.name,
                            parent: b.parent,
                            head: Val::List(Vec::new()),
                            tail: None,
                            mirror_x: false,
                        })
                        .collect()
                })
                .unwrap_or_default();
            return Ok(RigDef { blend, bones, figure: None, homo: None, body_plan: Some(bp) });
        }
        let items = items.ok_or_else(|| e("rig.bones", ErrorCode::MissingField, "a rig needs \"bones\""))?;
        if items.is_empty() {
            return Err(e("rig.bones", ErrorCode::MissingField, "a rig needs at least one bone (the root)"));
        }
        let mut bones: Vec<BoneDef> = Vec::new();
        for (i, b) in items.iter().enumerate() {
            let path = format!("rig.bones[{i}]");
            let bo = b.as_object().ok_or_else(|| type_err(&path, "a bone object"))?;
            let (mut name, mut parent, mut head, mut tail, mut mirror) = (None, None, None, None, false);
            for (k, x) in bo {
                let fp = format!("{path}.{k}");
                match k.as_str() {
                    "name" => name = Some(x.as_str().ok_or_else(|| type_err(&fp, "a bone name"))?.to_string()),
                    "parent" => parent = Some(x.as_str().ok_or_else(|| type_err(&fp, "a bone name"))?.to_string()),
                    "head" => head = Some(self.value(&fp, Vec3, x)?),
                    "tail" => tail = Some(self.value(&fp, Vec3, x)?),
                    "mirror" => mirror = x.as_bool().ok_or_else(|| type_err(&fp, "true or false"))?,
                    "note" => {}
                    _ => return Err(e(&fp, ErrorCode::UnknownField, "a bone accepts: name, parent, head, tail, mirror, note")),
                }
            }
            let name = name.ok_or_else(|| e(&format!("{path}.name"), ErrorCode::MissingField, "a bone needs a \"name\""))?;
            if !is_ident(&name) {
                return Err(e(&format!("{path}.name"), ErrorCode::WrongType, "bone names are identifiers (letters, digits, _)"));
            }
            let head = head.ok_or_else(|| e(&format!("{path}.head"), ErrorCode::MissingField, "a bone needs a \"head\" (its pivot, [x, y, z] m)"))?;
            let parent = match parent {
                None if bones.is_empty() => None,
                None => return Err(e(&format!("{path}.parent"), ErrorCode::MissingField, "every bone after the first needs a parent (bone 0 is the root)")),
                Some(_) if bones.is_empty() => return Err(e(&format!("{path}.parent"), ErrorCode::InvalidRig, "the first bone is the root and has no parent")),
                Some(pn) => Some(bones.iter().position(|q| q.name == pn).ok_or_else(|| {
                    let known: Vec<&str> = bones.iter().map(|q| q.name.as_str()).collect();
                    e(&format!("{path}.parent"), ErrorCode::UnknownName, format!("parent '{pn}' is not an earlier bone (known: {})", known.join(", ")))
                })?),
            };
            let dup = |n: &str, bones: &[BoneDef]| -> Result<(), RecipeError> {
                if bones.iter().any(|q| q.name == n) {
                    return Err(e(&format!("{path}.name"), ErrorCode::Duplicate, format!("duplicate bone name '{n}'")));
                }
                Ok(())
            };
            dup(&name, &bones)?;
            bones.push(BoneDef { path: path.clone(), name: name.clone(), parent, head: head.clone(), tail: tail.clone(), mirror_x: false });
            if mirror {
                let Some(stem) = name.strip_suffix("_l") else {
                    return Err(e(&format!("{path}.mirror"), ErrorCode::InvalidRig, "a mirrored bone is named *_l (left, +X); its twin is *_r"));
                };
                let twin = format!("{stem}_r");
                dup(&twin, &bones)?;
                // The twin hangs from the parent's own twin when there is one.
                let twin_parent = parent.map(|pi| {
                    bones[pi].name.strip_suffix("_l").and_then(|s| bones.iter().position(|q| q.name == format!("{s}_r"))).unwrap_or(pi)
                });
                bones.push(BoneDef { path: format!("{path}.mirror"), name: twin, parent: twin_parent, head, tail, mirror_x: true });
            }
            if bones.len() > MAX_BONES {
                return Err(e(&path, ErrorCode::Limit, format!("more than {MAX_BONES} bones")).with_numbers(bones.len() as f64, MAX_BONES as f64));
            }
        }
        Ok(RigDef { blend, bones, figure: None, homo: None, body_plan: None })
    }
}

fn is_ident(s: &str) -> bool {
    let mut c = s.chars();
    c.next().is_some_and(|f| f.is_ascii_alphabetic() || f == '_') && c.all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
}

fn as_u64_exact(v: &Json) -> Option<u64> {
    let x = v.as_f64()?;
    ((0.0..=9_007_199_254_740_992.0).contains(&x) && dmath::trunc_f64(x) == x).then_some(x as u64)
}

impl Recipe {
    /// Its parts' names, in recipe order (at most `MAX_PARTS`): what a human can point at as
    /// "a part of this model" (the editor's "highlight and ask").
    pub fn part_names(&self) -> impl Iterator<Item = &str> + '_ {
        self.parts.iter().map(|p| p.name.as_str())
    }

    /// Its parts whose shape is a sweep, by name, in recipe order: the parts a path can be
    /// sketched for (the editor's path tool; `model_path` counts them the same way).
    pub fn sweep_parts(&self) -> impl Iterator<Item = &str> + '_ {
        self.parts.iter().filter(|p| matches!(&p.source, Source::Shape(n) if n.op == "sweep")).map(|p| p.name.as_str())
    }

    /// Assets this recipe includes directly (file stems, sorted, each once), whether or not a
    /// part's `when` switches them on: what its build may read from the library.
    pub fn includes(&self) -> Vec<String> {
        fn collect_plan_files(node: &Node, out: &mut Vec<String>) {
            if node.op == "body_plan" || node.op == "pilus" || node.op == "garment" {
                if let Some(Val::Str(stem)) = node.get("file") {
                    out.push(format!("{stem}.plan"));
                }
            }
            for (_, v) in &node.fields {
                collect_val_plan_files(v, out);
            }
        }
        fn collect_val_plan_files(v: &Val, out: &mut Vec<String>) {
            match v {
                Val::Obj(n) => collect_plan_files(n, out),
                Val::List(items) => items.iter().for_each(|x| collect_val_plan_files(x, out)),
                _ => {}
            }
        }
        let mut out: Vec<String> = self
            .parts
            .iter()
            .filter_map(|p| match &p.source {
                Source::Include { asset, .. } => Some(asset.clone()),
                Source::Shape(_) | Source::Generate(_) => None,
            })
            .chain(self.textures.iter().filter_map(|(_, t)| match t {
                TexSource::Library(n) => Some(n.clone()),
                TexSource::Inline(_) => None,
            }))
            .chain(self.parts.iter().filter_map(|p| match &p.source {
                Source::Generate(n) => procgen::generator_includes(n),
                _ => None,
            }).flatten())
            .collect();
        if let Some(bp) = self.rig.as_ref().and_then(|r| r.body_plan.as_ref()) {
            collect_plan_files(bp, &mut out);
        }
        for p in &self.parts {
            match &p.source {
                Source::Shape(n) | Source::Generate(n) => collect_plan_files(n, &mut out),
                Source::Include { .. } => {}
            }
        }
        out.sort();
        out.dedup();
        out
    }

    /// Checks parameter values against the declared parameters exactly as a build does
    /// (unknown names, ranges, integers), without building.
    pub fn check_values(&self, values: &[(&str, f64)]) -> Result<(), RecipeError> {
        for (k, v) in values {
            let Some(def) = self.params.iter().find(|p| p.name == *k) else {
                let names: Vec<&str> = self.params.iter().map(|p| p.name.as_str()).collect();
                return Err(e(&format!("params.{k}"), ErrorCode::UnknownName, format!("'{}' has no parameter '{k}' (has: {})", self.name, names.join(", "))));
            };
            if !v.is_finite() || *v < def.min || *v > def.max {
                return Err(e(&format!("params.{k}"), ErrorCode::OutOfRange, format!("{v} is outside {}..{}", def.min, def.max)).with_numbers(*v, def.max));
            }
            if def.integer && dmath::trunc_f64(*v) != *v {
                return Err(e(&format!("params.{k}"), ErrorCode::OutOfRange, format!("'{k}' must be an integer, got {v}")));
            }
        }
        Ok(())
    }

    /// Parses and validates `text` against `style` (materials and colours must exist).
    pub fn parse(text: &str, style: &Style) -> Result<Recipe, RecipeError> {
        let json = Json::parse(text).map_err(|er| e("", ErrorCode::Json, er.message.clone()).with_offset(er.offset))?;
        crate::error::check_duplicate_keys(&json, "")?;
        let obj = json.as_object().ok_or_else(|| type_err("", "a recipe object"))?;
        if obj.iter().any(|(k, _)| k == "texgraph") {
            return Err(e("texgraph", ErrorCode::WrongType, "this file is a texture graph, not a recipe: use it from a recipe's \"textures\" (\"textures\": {\"stone\": \"<this file's name>\"}) and a part's \"texture\""));
        }
        const TOP: &[&str] = TOP_FIELDS;
        for (k, _) in obj {
            if !TOP.contains(&k.as_str()) && !matches!(k.as_str(), "sockets" | "landmarks") {
                return Err(e(k, ErrorCode::UnknownField, format!("'{k}' is not a field of a recipe; it accepts: {}, sockets, landmarks", TOP.join(", "))));
            }
        }
        let get = |k: &str| obj.iter().find(|(n, _)| n == k).map(|(_, v)| v);
        // One line of what the model is, for whoever reuses it (the project's catalogue shows
        // it, cut to 120 characters, as the project's words: docs/design/ORIENTATION.md). Built
        // into nothing.
        if let Some(v) = get("about") {
            let line = v.as_str().ok_or_else(|| type_err("about", "a string: one line of what this model is"))?;
            let n = line.chars().count();
            if n > MAX_ABOUT_CHARS {
                return Err(e("about", ErrorCode::OutOfRange, format!("'about' is one line of at most {MAX_ABOUT_CHARS} characters (this one has {n})")).with_numbers(n as f64, MAX_ABOUT_CHARS as f64));
            }
        }
        if let Some(v) = get("recipe") {
            if v.as_f64() != Some(FORMAT_VERSION as f64) {
                return Err(e("recipe", ErrorCode::OutOfRange, format!("unsupported format version (this build reads {FORMAT_VERSION})")));
            }
        }
        let name = get("name").and_then(|v| v.as_str()).ok_or_else(|| e("name", ErrorCode::MissingField, "a recipe needs a \"name\" string"))?.to_string();
        let category = match get("category") {
            Some(v) => Some(v.as_str().ok_or_else(|| type_err("category", "a string"))?.to_string()),
            None => None,
        };
        let dna = match get("dna") {
            Some(v) => {
                let s = v.as_str().ok_or_else(|| type_err("dna", "a character DNA id string"))?;
                let bytes = s.as_bytes();
                let valid = !bytes.is_empty()
                    && bytes.len() <= 64
                    && bytes[0].is_ascii_lowercase()
                    && bytes.iter().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-'));
                if !valid {
                    return Err(e("dna", ErrorCode::OutOfRange, "dna id must be 1..=64 lowercase ASCII chars starting with a letter (a-z, 0-9, _, -)"));
                }
                Some(s.to_string())
            }
            None => None,
        };
        let seed = match get("seed") {
            Some(v) => as_u64_exact(v).ok_or_else(|| e("seed", ErrorCode::OutOfRange, "seed must be an integer 0..2^53"))?,
            None => 0,
        };
        let mut p = Parser { style, known: BTreeSet::new() };
        // Parameters.
        let mut params = Vec::new();
        if let Some(v) = get("params") {
            let o = v.as_object().ok_or_else(|| type_err("params", "an object of parameter definitions"))?;
            for (pname, def) in o {
                let path = format!("params.{pname}");
                if !is_ident(pname) || pname == "pi" {
                    return Err(e(&path, ErrorCode::WrongType, "parameter names are identifiers (letters, digits, _)"));
                }
                let d = def.as_object().ok_or_else(|| type_err(&path, "{\"default\": n, \"min\": a, \"max\": b, \"integer\": bool}"))?;
                let mut pd = ParamDef { name: pname.clone(), default: 0.0, min: f64::MIN, max: f64::MAX, integer: false };
                let mut has_default = false;
                for (k, x) in d {
                    let fp = format!("{path}.{k}");
                    let num = || x.as_f64().filter(|v| v.is_finite()).ok_or_else(|| type_err(&fp, "a number"));
                    match k.as_str() {
                        "default" => {
                            pd.default = num()?;
                            has_default = true;
                        }
                        "min" => pd.min = num()?,
                        "max" => pd.max = num()?,
                        "integer" => pd.integer = x.as_bool().ok_or_else(|| type_err(&fp, "true or false"))?,
                        "description" => {}
                        _ => return Err(e(&fp, ErrorCode::UnknownField, "a parameter accepts: default, min, max, integer, description")),
                    }
                }
                if !has_default {
                    return Err(e(&format!("{path}.default"), ErrorCode::MissingField, "parameters need a default"));
                }
                if pd.min > pd.max {
                    return Err(e(&format!("{path}.min"), ErrorCode::OutOfRange, "min is above max").with_numbers(pd.min, pd.max));
                }
                if pd.default < pd.min || pd.default > pd.max {
                    return Err(e(&format!("{path}.default"), ErrorCode::OutOfRange, "default outside min..max").with_numbers(pd.default, pd.max));
                }
                if pd.integer && dmath::trunc_f64(pd.default) != pd.default {
                    return Err(e(&format!("{path}.default"), ErrorCode::OutOfRange, format!("'{pname}' is an integer parameter; default {} is not", pd.default)));
                }
                p.known.insert(pname.clone());
                params.push(pd);
            }
        }
        // Lets, in order: each may use parameters and earlier lets.
        let mut lets = Vec::new();
        if let Some(v) = get("let") {
            let o = v.as_object().ok_or_else(|| type_err("let", "an object of name: expression"))?;
            for (lname, x) in o {
                let path = format!("let.{lname}");
                if !is_ident(lname) || lname == "pi" || p.known.contains(lname) {
                    return Err(e(&path, ErrorCode::WrongType, "let names are new identifiers (not a parameter or earlier let)"));
                }
                lets.push((lname.clone(), p.expr(&path, x)?));
                p.known.insert(lname.clone());
            }
        }
        let (mut max_triangles, mut min_triangles) = (None, None);
        if let Some(v) = get("budget") {
            let o = v.as_object().ok_or_else(|| type_err("budget", "{\"max_triangles\": n, \"min_triangles\": n}"))?;
            for (k, x) in o {
                let path = format!("budget.{k}");
                match k.as_str() {
                    "max_triangles" => max_triangles = Some(p.expr(&path, x)?),
                    "min_triangles" => min_triangles = Some(p.expr(&path, x)?),
                    _ => return Err(e(&path, ErrorCode::UnknownField, "budget accepts: max_triangles, min_triangles")),
                }
            }
        }
        let lod_ratios = match get("lods") {
            Some(v) => {
                let items = v.as_array().ok_or_else(|| type_err("lods", "a list of ratios, e.g. [0.5, 0.25]"))?;
                let mut out = Vec::new();
                let mut prev = 1.0;
                for (i, x) in items.iter().enumerate() {
                    let r = x.as_f64().ok_or_else(|| type_err(&format!("lods[{i}]"), "a number"))?;
                    if !(r > 0.0 && r < prev) {
                        return Err(e(&format!("lods[{i}]"), ErrorCode::OutOfRange, "LOD ratios must decrease, each in (0, 1)").with_numbers(r, prev));
                    }
                    prev = r;
                    out.push(r as f32);
                }
                if out.len() > 4 {
                    return Err(e("lods", ErrorCode::Limit, "at most 4 extra LODs"));
                }
                out
            }
            None => vec![0.5, 0.25],
        };
        let collider = match get("collider") {
            Some(v) => v
                .as_str()
                .and_then(ColliderKind::parse)
                .ok_or_else(|| type_err("collider", "\"none\", \"aabb\", \"capsule\" or \"convex_hull\""))?,
            None => ColliderKind::ConvexHull,
        };
        let smooth_angle = get("smooth_angle").map(|v| p.expr("smooth_angle", v)).transpose()?;
        let rig = get("rig").map(|v| p.rig(v)).transpose()?;
        let mut textures = Vec::new();
        if let Some(v) = get("textures") {
            let o = v.as_object().ok_or_else(|| type_err("textures", "{name: a texture graph object or a library texture graph's name}"))?;
            if o.len() > 16 {
                return Err(e("textures", ErrorCode::Limit, format!("{} texture graphs; at most 16", o.len())).with_numbers(o.len() as f64, 16.0));
            }
            for (k, x) in o {
                let path = format!("textures.{k}");
                if !is_ident(k) {
                    return Err(e(&path, ErrorCode::WrongType, "texture names are identifiers"));
                }
                let src = match x {
                    Json::Str(lib) => TexSource::Library(lib.clone()),
                    Json::Obj(_) => TexSource::Inline(Box::new(crate::texgraph::TexGraph::parse_json(x, style, &path)?)),
                    _ => return Err(type_err(&path, "a texture graph object or a library texture graph's name")),
                };
                textures.push((k.clone(), src));
            }
        }
        // Parts.
        let parts_json = get("parts").ok_or_else(|| e("parts", ErrorCode::MissingField, "a recipe needs \"parts\""))?;
        let items = parts_json.as_array().ok_or_else(|| type_err("parts", "a list of parts"))?;
        if items.is_empty() {
            return Err(e("parts", ErrorCode::MissingField, "a recipe needs at least one part"));
        }
        if items.len() > MAX_PARTS {
            return Err(e("parts", ErrorCode::Limit, format!("{} parts; at most {MAX_PARTS}", items.len())).with_numbers(items.len() as f64, MAX_PARTS as f64));
        }
        let mut parts: Vec<PartDef> = Vec::new();
        for (i, pj) in items.iter().enumerate() {
            let path = format!("parts[{i}]");
            let po = pj.as_object().ok_or_else(|| type_err(&path, "a part object"))?;
            const PART: &[&str] = PART_FIELDS;
            for (k, _) in po {
                if !PART.contains(&k.as_str()) && !matches!(k.as_str(), "sockets" | "landmarks") {
                    return Err(e(&format!("{path}.{k}"), ErrorCode::UnknownField, format!("'{k}' is not a field of a part; it accepts: {}, sockets, landmarks", PART.join(", "))));
                }
            }
            let pget = |k: &str| po.iter().find(|(n, _)| n == k).map(|(_, v)| v);
            let pname = pget("name").and_then(|v| v.as_str()).ok_or_else(|| e(&format!("{path}.name"), ErrorCode::MissingField, "a part needs a \"name\""))?;
            if parts.iter().any(|q| q.name == pname) {
                return Err(e(&format!("{path}.name"), ErrorCode::WrongType, format!("duplicate part name '{pname}'")));
            }
            let material = match pget("material") {
                Some(v) => {
                    let m = v.as_str().ok_or_else(|| type_err(&format!("{path}.material"), "a material preset name"))?;
                    if !style.materials.contains_key(m) {
                        let names: Vec<&str> = style.materials.keys().map(|k| k.as_str()).collect();
                        return Err(e(&format!("{path}.material"), ErrorCode::UnknownMaterial, format!("'{m}' is not a preset ({})", names.join(", "))));
                    }
                    Some(m.to_string())
                }
                None => None,
            };
            let color = pget("color").map(|v| p.color_name(&format!("{path}.color"), v)).transpose()?;
            let when = pget("when").map(|v| p.expr(&format!("{path}.when"), v)).transpose()?;
            let source = match (pget("shape"), pget("include"), pget("generate")) {
                (None, None, Some(g)) => {
                    if pget("params").is_some() {
                        return Err(e(&format!("{path}.params"), ErrorCode::UnknownField, "params belong to include parts"));
                    }
                    let node = p.op_node(&format!("{path}.generate"), g, procgen::GENERATORS, "generator")?;
                    if material.is_none() && node.op != "building" {
                        return Err(e(&format!("{path}.material"), ErrorCode::MissingField, format!("a {} part needs a material preset (scatter: the default for its shape items)", node.op)));
                    }
                    Source::Generate(node)
                }
                (Some(s), None, None) => {
                    if material.is_none() {
                        return Err(e(&format!("{path}.material"), ErrorCode::MissingField, "a shape part needs a material preset"));
                    }
                    if pget("params").is_some() {
                        return Err(e(&format!("{path}.params"), ErrorCode::UnknownField, "params belong to include parts"));
                    }
                    Source::Shape(p.op_node(&format!("{path}.shape"), s, SHAPES, "shape")?)
                }
                (None, Some(inc), None) => {
                    if material.is_some() || color.is_some() {
                        return Err(e(&format!("{path}.material"), ErrorCode::UnknownField, "include parts keep the included recipe's materials"));
                    }
                    let asset = inc.as_str().ok_or_else(|| type_err(&format!("{path}.include"), "an asset name"))?.to_string();
                    let mut ps = Vec::new();
                    if let Some(pv) = pget("params") {
                        for (k, x) in pv.as_object().ok_or_else(|| type_err(&format!("{path}.params"), "an object"))? {
                            ps.push((k.clone(), p.expr(&format!("{path}.params.{k}"), x)?));
                        }
                    }
                    Source::Include { asset, params: ps }
                }
                _ => return Err(e(&path, ErrorCode::MissingField, "a part needs exactly one of \"shape\", \"include\" or \"generate\"")),
            };
            let ops = p.ops(&format!("{path}.ops"), pget("ops"))?;
            let smooth_angle = pget("smooth_angle").map(|v| p.expr(&format!("{path}.smooth_angle"), v)).transpose()?;
            let lod_detail = pget("lod_detail").map(|v| p.expr(&format!("{path}.lod_detail"), v)).transpose()?;
            let mut bones = Vec::new();
            if let Some(bv) = pget("bones") {
                let bpath = format!("{path}.bones");
                let Some(rig) = &rig else {
                    return Err(e(&bpath, ErrorCode::MissingField, "a part's bones need a \"rig\" section in the recipe"));
                };
                let names: Vec<&Json> = match bv {
                    Json::Str(_) => vec![bv],
                    Json::Arr(items) if !items.is_empty() => items.iter().collect(),
                    _ => return Err(type_err(&bpath, "a bone name or a non-empty list of bone names")),
                };
                for (k, n) in names.iter().enumerate() {
                    let np = if matches!(bv, Json::Arr(_)) { format!("{bpath}[{k}]") } else { bpath.clone() };
                    let n = n.as_str().ok_or_else(|| type_err(&np, "a bone name"))?;
                    let deferred = rig.body_plan.is_some() && rig.bones.is_empty();
                    if deferred {
                        if !is_ident(n) {
                            return Err(e(&np, ErrorCode::WrongType, "bone names are identifiers (letters, digits, _)"));
                        }
                    } else if !rig.bones.iter().any(|b| b.name == n) {
                        let known: Vec<&str> = rig.bones.iter().map(|b| b.name.as_str()).collect();
                        return Err(e(&np, ErrorCode::UnknownName, format!("no bone '{n}' in the rig (bones: {})", known.join(", "))));
                    }
                    if bones.iter().any(|b| b == n) {
                        return Err(e(&np, ErrorCode::Duplicate, format!("bone '{n}' listed twice")));
                    }
                    bones.push(n.to_string());
                }
            }
            let blend = pget("blend").map(|v| p.expr(&format!("{path}.blend"), v)).transpose()?;
            if blend.is_some() && rig.is_none() {
                return Err(e(&format!("{path}.blend"), ErrorCode::MissingField, "blend needs a \"rig\" section in the recipe"));
            }
            let texture = match pget("texture") {
                Some(v) => {
                    let t = v.as_str().ok_or_else(|| type_err(&format!("{path}.texture"), "a texture name from the recipe's \"textures\""))?;
                    if !textures.iter().any(|(n, _)| n == t) {
                        let known: Vec<&str> = textures.iter().map(|(n, _)| n.as_str()).collect();
                        return Err(e(&format!("{path}.texture"), ErrorCode::UnknownName, format!("no texture '{t}' in the recipe's \"textures\" (has: {})", known.join(", "))));
                    }
                    if matches!(source, Source::Include { .. }) {
                        return Err(e(&format!("{path}.texture"), ErrorCode::UnknownField, "include parts keep the included recipe's textures"));
                    }
                    Some(t.to_string())
                }
                None => None,
            };
            let uv_scale = pget("uv_scale").map(|v| p.expr(&format!("{path}.uv_scale"), v)).transpose()?;
            let sockets = landmarks::parse_sockets(&p, &path, pget("sockets"), pget("landmarks"), rig.is_some())?;
            parts.push(PartDef { path, name: pname.to_string(), material, color, when, source, ops, smooth_angle, lod_detail, bones, blend, texture, uv_scale, sockets });
        }
        let finish = p.ops("finish", get("finish"))?;
        let wind = get("wind").map(wind_def).transpose()?;
        let edits = get("edits").map(|v| paint_edits(v, style)).transpose()?.unwrap_or_default();
        let sockets = landmarks::parse_sockets(&p, "", get("sockets"), get("landmarks"), rig.is_some())?;
        Ok(Recipe { name, category, dna, seed, params, lets, max_triangles, min_triangles, lod_ratios, collider, smooth_angle, parts, finish, rig, textures, wind, edits, sockets })
    }
}

// ---------------------------------------------------------------------------------------------
// Building

/// Inputs to [`build`].
#[derive(Clone, Copy, Debug)]
pub struct BuildParams<'a> {
    /// The game's palette and material presets.
    pub style: &'a Style,
    /// Parameter values (`tier` = 3); unspecified ones take their defaults.
    pub values: &'a [(&'a str, f64)],
    /// Overrides the recipe's `seed` (for variants).
    pub seed: Option<u64>,
    /// Recipes available to `include`, by name (file stem).
    pub library: Option<&'a BTreeMap<String, String>>,
    /// What writes a kind's specimen as a recipe, for a scatter item that names a `kind`
    /// ([`Specimens`]). `None`: such an item is refused.
    pub specimens: Option<&'a dyn Specimens>,
    /// Whether the active GPU adapter is discrete (`AdapterKind::Discrete`). Drives
    /// `SurfaceTier::Auto` (`true` -> `Atlas` 512², `false` -> `Parts` 256²); defaults to `false`
    /// so offline/CPU builds keep deterministic `Parts`-tier hashes unless a recipe or style
    /// explicitly requests `"surface_tier": "atlas"`.
    pub adapter_is_discrete: bool,
    /// When `true`, skips Stage 6 procedural UV-atlas, wrinkle-map, and texgraph bakes for fast
    /// Tier 0/1 geometry-only checks and `model_fit` inner loops. Defaults to `false`.
    pub geometry_only: bool,
}

impl<'a> BuildParams<'a> {
    pub fn new(style: &'a Style) -> BuildParams<'a> {
        BuildParams { style, values: &[], seed: None, library: None, specimens: None, adapter_is_discrete: false, geometry_only: false }
    }
}

/// Writes one specimen of a kind of the library of sample assets as recipe text
/// (docs/design/EXEMPLARIA.md: a kind is data, a specimen one seed of it). The modeller knows no
/// kinds: the engine hands this in, so that a scatter item `{"kind": "grey_wolf", "variants": 8}`
/// builds a different specimen at each variant's seed.
pub trait Specimens: std::fmt::Debug {
    /// The recipe text the kind `name` writes at `seed`, its roles resolved in `style`. Its
    /// errors carry the kind's own paths (the caller puts the item's path before them).
    fn specimen(&self, name: &str, seed: u64, style: &Style) -> Result<String, RecipeError>;
}

/// A built model: LOD meshes, a collider and the material presets its parts use.
#[derive(Clone, Debug, PartialEq)]
pub struct Model {
    pub name: String,
    /// `lods[0]` is full detail; later entries follow the recipe's `lods` ratios. A ratio whose
    /// mesh saves under 10% over the previous LOD is skipped, so there may be fewer entries.
    pub lods: Vec<MeshData>,
    /// Requested triangle ratio of each LOD (1.0 first).
    pub lod_ratios: Vec<f32>,
    pub collider: Collider,
    /// Every material preset `lods[0].parts` uses, resolved from the style.
    pub materials: Vec<(String, MaterialPreset)>,
    pub bounds: Bounds,
    /// Edges of the finest level that are not shared by exactly two triangles, after welding
    /// equal positions ([`MeshData::open_edge_count`]): 0 for a closed (watertight) mesh. Counted
    /// once, when the model is built, so that every answer about a model can say whether it is
    /// closed without anyone exporting it to find out.
    pub open_edges: usize,
    /// Stable hash of every LOD and the collider (same recipe + params + seed ⇒ same hash on
    /// every platform).
    pub hash: u64,
    /// Parameter values used.
    pub params: Vec<(String, f64)>,
    pub seed: u64,
    /// Triangle budget the recipe declared, if any: (min, max).
    pub budget: (Option<u32>, Option<u32>),
    /// What the build changed or gave up on (skipped LODs, a hull that fell back to a box).
    pub notes: Vec<String>,
    /// The bone tree when the recipe has a `rig`; every LOD then carries per-vertex
    /// `joints`/`weights` into it. Included recipes' rigs are not merged (their parts bind to the
    /// including part's bones).
    pub rig: Option<Rig>,
    /// Tiers 2-4 output beyond the meshes: baked texture sets, a terrain, generator stats.
    pub extras: ModelExtras,
    /// The recipe's wind term (foliage), its height resolved.
    pub wind: Option<Wind>,
}

/// What procedural tiers 2-4 add to a [`Model`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModelExtras {
    /// Baked texture sets by part material key (`preset+texture`, or `preset` for auto-baked organic micro-detail).
    pub textures: Vec<(String, std::sync::Arc<crate::texgraph::TextureSet>)>,
    /// Optional anisotropic hair/fur shading metadata keyed by base material name (only populated
    /// for materials referenced by this model's parts that declare `"hair"` in the project style).
    pub hair_styles: std::collections::BTreeMap<String, crate::style::HairStyleMeta>,
    /// Optional skin subsurface-scattering metadata keyed by base material name (only populated
    /// for materials referenced by this model's parts that declare `"skin"` in the project style).
    pub skin_styles: std::collections::BTreeMap<String, crate::style::SkinStyleMeta>,
    /// Procedural sparse per-vertex FACS blendshapes (legacy 10-channel `ALL_MORPH_NAMES`, aligned
    /// 1:1 with `lods[0]` vertices; empty for non-human/prop models).
    pub morphs: Vec<crate::morph::MorphTarget>,
    /// Full scalable 60-atomic + 13-corrective split L/R [`crate::morph::BlendshapeLibrary`]
    /// aligned 1:1 with `specula_anim::facial::blendshape` (`lods[0]` vertex indices).
    pub blendshapes: Option<crate::morph::BlendshapeLibrary>,
    /// Companion 4-zone procedural dynamic wrinkle atlases keyed by baked skin material key.
    pub wrinkle_maps: std::collections::BTreeMap<String, std::sync::Arc<crate::atlas_bake::wrinkle::WrinkleAtlas>>,
    /// Companion 6-zone split Left/Right dynamic wrinkle atlases keyed by baked skin material key.
    pub wrinkle_maps_lr: std::collections::BTreeMap<String, std::sync::Arc<crate::atlas_bake::wrinkle::WrinkleAtlasLr>>,
    /// The first terrain a `terrain` generator made (heights for physics, navigation and a terrain
    /// renderer), in the part's space before its ops.
    pub terrain: Option<std::sync::Arc<crate::terrain::Terrain>>,
    /// Where that terrain sits in the model: the rigid transform its part's ops and the
    /// recipe's `finish` moved it by (colour ops don't), or `None` when an op reshaped it
    /// (displace, bend, ...), so its heights no longer describe the mesh. Colliders and
    /// scatters built from the heights apply this transform, or refuse.
    pub terrain_transform: Option<Affine>,
    /// Per generator or boolean: its path and what it did (counts, work), bounded.
    pub stats: Vec<(String, Json)>,
    /// The shapes the recipe names round, and how coarsely each was built, measured in the
    /// finished model ([`Round`], [`crate::facet`]): those with a triangle of their own left,
    /// at most [`MAX_ROUND`] but for every shape that is the coarsest seen at some size (all of
    /// those are kept), in the order the answer is read by (up to eight of the ones not
    /// measured first, then those that are the coarsest seen at some size, then the rest).
    pub round: Vec<Round>,
    /// How many round shapes have a triangle of their own in the finished model, whatever
    /// `round` keeps, and the round shapes made past what one build records (all of them,
    /// whether or not cut away later: `round_not_recorded`).
    pub round_total: usize,
    /// How many of them were not measured, whatever `round` keeps (not counting those not
    /// recorded).
    pub round_not_measured: usize,
    /// How many round shapes were made past what one build records ([`crate::made`]'s
    /// records and slots, [`crate::facet`]'s round shapes): counted in `round_total`, and never
    /// measured.
    pub round_not_recorded: usize,
    /// What the recipe is built of ([`crate::Made`]): each shape it names with its own outlines
    /// and its own surface in the finished model, measured on the triangles that carry it
    /// ([`crate::Shape::owners`]: what its operations, a boolean and a scatter left of it), one
    /// record a path, the ones with the most surface first, at most [`crate::MAX_MADE`] and
    /// [`crate::made::MAX_RECORD_VIEWS`] outlines in all.
    pub made: Vec<crate::Made>,
    /// The surface nothing in `made` speaks for, square metres: a terrain, a building, an
    /// imported mesh, the walls cuts make (their cutters' surface), a bevel's strips, a
    /// sculpt's half spaces and its triangles not asked within
    /// [`crate::sdf::MAX_OWNER_BUILD_WORK`], and the shapes past the ones kept.
    pub made_rest_m2: f32,
    /// The work the build spent, in work units ([`crate::work`]), its textures' bakes
    /// included: at most [`crate::work::MAX_BUILD`].
    pub work: u64,
    /// Persisted rest-pose landmarks and prop attachment sockets (capped at
    /// [`MAX_MODEL_LANDMARKS`], deterministic sorted order). Recipe-declared prop `"sockets"` /
    /// `"landmarks"` are hashed into [`Model::hash`]; derived anatomy landmarks are excluded from
    /// [`Model::hash`] so existing anatomy recipes keep bit-identical hashes.
    pub landmarks: Vec<ModelLandmark>,
    /// Indices into [`Self::landmarks`] for sockets explicitly declared by the recipe's
    /// `"sockets"` / `"landmarks"` blocks (as opposed to auto-derived anatomy/bone landmarks).
    pub declared_sockets: Vec<usize>,
    /// Persisted anatomical and proportion summary for `homo_body`, `homo_head`, and `body_plan`
    /// models (`None` for regular props). Excluded from [`Model::hash`] as a derived readout.
    pub anatomy: Option<AnatomyFacts>,
    /// Plain-data secondary animation chain descriptors for hair/fur/garment chains appended to
    /// [`Model::rig`] (empty when unrigged or when no chains are attached; hashed into
    /// [`Model::hash`] when non-empty).
    pub secondary_chains: Vec<SecondaryChainMeta>,
    /// Bitmask of [`crate::shape::AnatomicalZone`] ids strictly covered inside opaque garment parts
    /// of this model (`0` when no garments mask body zones; hashed into [`Model::hash`] when non-zero).
    pub masks_zones: u32,
}

pub use crate::facet::Round;

/// Round shapes kept for one model's facts.
pub const MAX_ROUND: usize = 64;

/// The counts a round shape's builder takes (fewest, most): read by the builder and kept with
/// every round shape's record, so that what advises another count asks these and never copies
/// them.
const SIDES: (i64, i64) = (3, 256);
const SUBDIVISIONS: (i64, i64) = (0, 5);
const TORUS_SEGMENTS: (i64, i64) = (3, 512);
const TORUS_SIDES: (i64, i64) = (3, 64);
const CAPSULE_SEGMENTS: (i64, i64) = (3, 256);
const CAPSULE_RINGS: (i64, i64) = (1, 32);
const LATHE_SEGMENTS: (i64, i64) = (3, 256);
pub(crate) const SDF_LEAST_RESOLUTION: i64 = 4;

/// A round shape's count as its builder took it: its value, its range, how the shape's
/// triangles grow with it as the builder predicts them, and the builder itself, which says
/// how many triangles it makes alone at another count (asked once, at the fewest it takes,
/// or one more when it was built with that: a ring's triangles go as a line with its count).
#[derive(Clone, Copy)]
struct Counted<'a> {
    value: u32,
    range: (i64, i64),
    grows: crate::facet::Grows,
    alone: &'a dyn Fn(u32) -> usize,
}

impl Model {
    /// A bounded summary for tool responses.
    pub fn report(&self) -> Json {
        let b = self.bounds;
        let v3 = |v: [f32; 3]| Json::arr(v.iter().map(|x| Json::Num(*x as f64)));
        Json::obj([
            ("name", Json::Str(self.name.clone())),
            ("hash", Json::Str(format!("{:016x}", self.hash))),
            ("seed", Json::Num(self.seed as f64)),
            ("params", Json::obj(self.params.iter().map(|(k, v)| (k.clone(), Json::Num(*v))))),
            (
                "lods",
                Json::arr(self.lods.iter().zip(&self.lod_ratios).map(|(m, r)| {
                    Json::obj([
                        ("ratio", Json::Num(*r as f64)),
                        ("triangles", Json::Num(m.triangle_count() as f64)),
                        ("vertices", Json::Num(m.vertex_count() as f64)),
                    ])
                })),
            ),
            ("bounds", Json::obj([("min", v3(b.min)), ("max", v3(b.max))])),
            // Whether the finest level is a closed (watertight) mesh, and how many of its edges
            // are not shared by exactly two triangles when it is not.
            ("closed", Json::Bool(self.open_edges == 0)),
            ("open_edges", Json::Num(self.open_edges as f64)),
            ("materials", Json::arr(self.materials.iter().map(|(n, _)| Json::Str(n.clone())))),
            (
                "collider",
                Json::Str(
                    match &self.collider {
                        Collider::None => "none".to_string(),
                        Collider::Aabb { .. } => "aabb".to_string(),
                        Collider::Capsule { radius, .. } => format!("capsule r={radius:.3}"),
                        Collider::ConvexHull { points, .. } => format!("convex_hull {} points", points.len()),
                    },
                ),
            ),
            ("notes", Json::arr(self.notes.iter().map(|n| Json::Str(n.clone())))),
            (
                "rig",
                match &self.rig {
                    Some(r) => Json::arr(r.bones.iter().map(|b| Json::Str(b.name.clone()))),
                    None => Json::Null,
                },
            ),
            ("procgen", procgen::extras_report(&self.extras)),
        ])
    }
}

/// Builds `recipe_json` into a [`Model`]: the integration point for the engine and its tools.
///
/// ```text
/// let style = Style::parse(&std::fs::read_to_string("games/sepulcra/assets/style.json")?)?;
/// let model = build(&recipe_text, &BuildParams { values: &[("tier", 2.0)], ..BuildParams::new(&style) })?;
/// ```
pub fn build(recipe_json: &str, params: &BuildParams) -> Result<Model, RecipeError> {
    let recipe = Recipe::parse(recipe_json, params.style)?;
    build_recipe(&recipe, params)
}

/// Builds `recipe_json` into a [`Model`] using an explicit [`stage_cache::StageCache`].
pub fn build_with_cache(recipe_json: &str, params: &BuildParams, cache: &stage_cache::StageCache) -> Result<Model, RecipeError> {
    let recipe = Recipe::parse(recipe_json, params.style)?;
    build_recipe_with_cache(&recipe, params, cache)
}

/// The rig `recipe` builds with `params`, without building any geometry: the parameter values,
/// the `let`s and the bones only, so it is cheap (microseconds for a creature). The same rig as
/// [`build_recipe`]'s. `None` for a recipe without a rig.
pub fn build_rig_only(recipe: &Recipe, params: &BuildParams) -> Result<Option<Rig>, RecipeError> {
    let Some(def) = &recipe.rig else { return Ok(None) };
    let seed = params.seed.unwrap_or(recipe.seed);
    let vars = eval_vars(recipe, params.values)?;
    let (rig, _) = build_rig(recipe, def, &Ctx { vars: &vars, style: params.style, seed, tally: &Tally::default(), coarse: false, paint: std::cell::Cell::new([1.0; 4]), library: params.library, recipe_name: &recipe.name, dna: recipe.dna.as_deref(), cache: None })?;
    Ok(Some(rig))
}

/// A recipe's variables: the values given, the other parameters' defaults, then the `let`s.
fn eval_vars(recipe: &Recipe, values: &[(&str, f64)]) -> Result<BTreeMap<String, f64>, RecipeError> {
    let mut vars: BTreeMap<String, f64> = BTreeMap::new();
    recipe.check_values(values)?;
    for (k, v) in values {
        vars.insert(k.to_string(), *v);
    }
    for p in &recipe.params {
        vars.entry(p.name.clone()).or_insert(p.default);
    }
    for (name, ex) in &recipe.lets {
        let v = ex.eval(&|n| vars.get(n).copied());
        if !v.is_finite() {
            return Err(e(&format!("let.{name}"), ErrorCode::OutOfRange, "evaluated to NaN or infinity"));
        }
        vars.insert(name.clone(), v);
    }
    Ok(vars)
}

/// Builds an already parsed recipe.
///
/// A person's grid is chosen with the charges after its mesh reserved ([`procgen::Owed`]); where
/// the build's own charges then run past its work, it is tried again with every person whose grid
/// was chosen lowered (by the square of the shortfall, at least a step), the work of the try that
/// failed charged to the people's search ([`MAX_PERSON_SEARCH_WORK`]), until it builds, no person
/// can be lowered, or the search's work is spent (FABRICA.md, "The search's charge").
///
/// Named faults, held by tests as they are (review 6 of the person): a greedy search with tries
/// again, not a budget planned across the recipe's parts, it can refuse where a build fits. Only a
/// charge refused at the build's own work, or a person refused for its work, is tried again: a
/// procedural part after a person, refused at the work left, is not. A person for whom no grid
/// fits the reserve is never lowered (two people with the default levels are refused though they
/// build given (120, 48)). Lowering is not monotone ((112, 48) is refused at `lods[1]` where
/// (120, 48) builds). A person lowered here has its first level and collider byte-equal to the
/// same grid given, but not its lower levels, nor always their count: the coarse rebuild meshes
/// on half its first grid.
pub fn build_recipe(recipe: &Recipe, params: &BuildParams) -> Result<Model, RecipeError> {
    build_recipe_with_cache(recipe, params, stage_cache::shared_stage_cache())
}

/// Builds an already parsed recipe using an explicit [`stage_cache::StageCache`].
pub fn build_recipe_with_cache(recipe: &Recipe, params: &BuildParams, cache: &stage_cache::StageCache) -> Result<Model, RecipeError> {
    build_recipe_inner(recipe, params, Some(cache))
}

/// Builds an already parsed recipe completely cold (bypassing all stage caches).
pub fn build_recipe_uncached(recipe: &Recipe, params: &BuildParams) -> Result<Model, RecipeError> {
    build_recipe_inner(recipe, params, None)
}

fn build_recipe_inner(recipe: &Recipe, params: &BuildParams, cache: Option<&stage_cache::StageCache>) -> Result<Model, RecipeError> {
    let mut caps: BTreeMap<String, (u32, u32)> = BTreeMap::new();
    let (mut search, mut attempt) = (0u64, 1u32);
    loop {
        let tally = Tally::default();
        tally.search_work.set(search);
        tally.attempt.set(attempt);
        *tally.caps.borrow_mut() = caps.clone();
        let er = match build_once_with_cache(recipe, params, &tally, cache) {
            Err(er) if er.code == ErrorCode::Limit && (er.limit == Some(procgen::MAX_BUILD_WORK as f64) || tally.refused_for_work.get()) => er,
            done => return done,
        };
        let chosen = tally.chosen.take();
        let people = tally.people.take();
        search = tally.search_work.get().saturating_add(tally.work.get());
        let lowerable: Vec<&Chosen> = chosen.iter().filter(|c| c.resolution > c.lowest).collect();
        if lowerable.is_empty() || search > procgen::MAX_PERSON_SEARCH_WORK {
            if chosen.is_empty() && attempt == 1 {
                return Err(er);
            }
            // (What was tried and why it stopped, each person named with its grid and why the
            // search may not lower it: review 6 of the person, its fix 3.)
            let said: Vec<String> = people
                .iter()
                .map(|(path, res, why)| match (why.is_empty(), chosen.iter().find(|c| &c.path == path)) {
                    (true, Some(c)) if c.resolution <= c.lowest => format!("{path} at resolution {res}, its least"),
                    (true, _) => format!("{path} at resolution {res}"),
                    (false, _) => format!("{path} at resolution {res}, {why}"),
                })
                .collect();
            let (why, reason) = if search > procgen::MAX_PERSON_SEARCH_WORK {
                (format!("the people's search stops at {} work units and had spent {search} (the try in flight may pass it; no try is started past it)", procgen::MAX_PERSON_SEARCH_WORK), crate::error::Reasons::PEOPLE_SEARCH_SPENT)
            } else {
                ("none of them may be lowered by the search".to_string(), crate::error::Reasons::PEOPLE_NOT_LOWERABLE)
            };
            let message = format!("{}; tried {attempt} time(s) ({}) and {why}: fewer levels of detail (\"lods\", {} here: each costs {} work units a triangle, the first a coarse rebuild of the recipe) or a lower \"resolution\" given to a person costs less", er.message, said.join("; "), recipe.lod_ratios.len(), crate::work::SIMPLIFY_TRIANGLE);
            let reasons = er.reasons.with(reason);
            return Err(RecipeError { message, reasons, ..er });
        }
        // (By the square of what the try fell short by, a step at least: work grows about as
        // the square of the grid.)
        let ratio = match (er.measured, er.limit) {
            (Some(m), Some(l)) if m > l && l > 0.0 => l / m,
            _ => 1.0,
        };
        let step = crate::homo::RESOLUTION_STEP;
        for c in lowerable {
            let target = (f64::from(c.resolution) * ratio.sqrt()) as u32;
            let by = c.resolution.saturating_sub(target).div_ceil(step).max(1) * step;
            caps.insert(c.path.clone(), (c.resolution.saturating_sub(by).max(c.lowest), c.meshings));
        }
        attempt += 1;
    }
}

/// One try of [`build_recipe`], its work counted in `tally`.
#[cfg_attr(not(test), allow(dead_code, reason = "direct uncached entry point used by internal recipe unit tests"))]
fn build_once(recipe: &Recipe, params: &BuildParams, tally: &Tally) -> Result<Model, RecipeError> {
    build_once_with_cache(recipe, params, tally, None)
}

/// One try of [`build_recipe`], its work counted in `tally`, optionally backed by `cache`.
fn build_once_with_cache(recipe: &Recipe, params: &BuildParams, tally: &Tally, cache: Option<&stage_cache::StageCache>) -> Result<Model, RecipeError> {
    let seed = params.seed.unwrap_or(recipe.seed);
    let mut stack = vec![recipe.name.clone()];
    let per_point = if recipe.collider == ColliderKind::ConvexHull { crate::work::HULL_POINT } else { crate::work::TIER1_POINT };
    tally.after.set(After { per_point, levels: recipe.lod_ratios.len() as u64, edits: recipe.edits.len() as u64 });
    let vars_pre = eval_vars(recipe, params.values)?;
    if let Some(rig_homo) = recipe.rig.as_ref().and_then(|d| d.homo.as_ref()) {
        let pre_ctx = Ctx { vars: &vars_pre, style: params.style, seed, tally: &Tally::default(), coarse: false, paint: std::cell::Cell::new([1.0; 4]), library: params.library, recipe_name: &recipe.name, dna: recipe.dna.as_deref(), cache: None };
        check_homo_rig_consistency(recipe, rig_homo, &pre_ctx)?;
    }
    let auto_people = recipe
        .parts
        .iter()
        .filter(|p| {
            let on = p.when.as_ref().is_none_or(|w| w.eval(&|n| vars_pre.get(n).copied()) != 0.0);
            on && matches!(&p.source, Source::Shape(n) if n.op == "homo" && n.get("resolution").is_none())
        })
        .count() as u32;
    tally.people_auto.set(auto_people);
    tally.people_auto_done.set(0);
    let (mut built, part_names, vars, raw_landmarks, anatomy, pilus_chains, mut prebaked, masks_zones) = build_parts_full(recipe, params.values, seed, params, &mut stack, tally, false, cache)?;
    // (What the parts took: a coarse rebuild of them takes no more, where nothing is procedural.)
    let parts_work = tally.work.get();
    apply_paint(&recipe.edits, &mut built, params.style, tally)?;
    if params.geometry_only {
        for piece in &mut built {
            piece.pending_atlas = None;
        }
    } else {
        bake_pending_atlases(&mut built, &mut prebaked, tally, cache)?;
    }
    let mut notes = Vec::new();
    let mut rig = match &recipe.rig {
        Some(def) => Some(build_rig(recipe, def, &Ctx { vars: &vars, style: params.style, seed, tally: &Tally::default(), coarse: false, paint: std::cell::Cell::new([1.0; 4]), library: params.library, recipe_name: &recipe.name, dna: recipe.dna.as_deref(), cache: None })?),
        None => None,
    };
    let base_rig = if pilus_chains.is_empty() { None } else { rig.as_ref().map(|(r, _)| r.clone()) };
    let secondary_chains = match rig.as_mut() {
        Some((r, _)) => landmarks::extend_rig_with_chains(r, &mut built, &pilus_chains)?,
        None => Vec::new(),
    };
    let (model_landmarks, declared_landmark_indices) =
        landmarks::finalize_landmarks(raw_landmarks, rig.as_ref().map(|(r, _)| r))?;
    // A figure's rig knows how thick each bone's flesh is: its parts bind by that.
    let flesh: Vec<f32> = match recipe.rig.as_ref().and_then(|def| def.figure.as_ref()) {
        Some(figure) => {
            let ctx = Ctx { vars: &vars, style: params.style, seed, tally: &Tally::default(), coarse: false, paint: std::cell::Cell::new([1.0; 4]), library: params.library, recipe_name: &recipe.name, dna: recipe.dna.as_deref(), cache: None };
            crate::figure::flesh(&ctx.figure_body(figure)?.0)
        }
        None => Vec::new(),
    };
    let deferred_rig_bones = recipe.rig.as_ref().is_some_and(|d| d.body_plan.is_some() && d.bones.is_empty());
    let bindings: Vec<Binding> = match &rig {
        Some((r, blend)) => {
            let mut out = Vec::with_capacity(built.len());
            for b in &built {
                let mut ids = Vec::with_capacity(b.bones.len());
                for n in &b.bones {
                    match r.find(n) {
                        Some(id) => ids.push(id),
                        None if deferred_rig_bones => {
                            let known: Vec<&str> = r.bones.iter().map(|rb| rb.name.as_str()).collect();
                            return Err(e("parts", ErrorCode::UnknownName, format!("no bone '{n}' in the rig (bones: {})", known.join(", "))));
                        }
                        None => {}
                    }
                }
                out.push(Binding { bones: ids, blend: b.blend.unwrap_or(*blend), radii: flesh.clone() });
            }
            out
        }
        None => Vec::new(),
    };
    let skin = rig.as_ref().map(|(r, _)| (r, &bindings[..]));
    let body_range = {
        let mut first = None;
        let mut last = 0usize;
        let mut count = 0usize;
        for (i, b) in built.iter().enumerate() {
            if b.is_human_facs_body {
                if first.is_none() {
                    first = Some(i);
                }
                last = i + 1;
                count += 1;
            }
        }
        first.filter(|&s| count > 0 && last - s == count).map(|s| s..last)
    };
    let captured_body_lm = body_range.as_ref().and_then(|r| {
        if prebaked.facs_head_landmarks.len() == 1 && r.contains(&prebaked.facs_head_landmarks[0].0) {
            Some(prebaked.facs_head_landmarks.remove(0).1)
        } else {
            None
        }
    });
    charge(tally, "parts", built.iter().map(|b| b.shape.positions.len() as u64).sum::<u64>() * crate::work::ASSEMBLE_VERTEX)?;
    let (mut lod0, assembled, body_capture) = assemble_counted_with_body(&built.iter().map(|b| (&b.shape, b)).collect::<Vec<_>>(), skin, tally, "parts", true, body_range, captured_body_lm, Some(&part_names))?;
    let captured_head_lm = body_capture.as_ref().and_then(|(_, _, lm)| lm.as_ref());
    let attach_bindings = crate::homo::forma::caelatura::facs_morphs::sync_facial_attachment_skin_weights(
        &mut lod0,
        &model_landmarks,
        captured_head_lm,
        rig.as_ref().map(|(r, _)| r),
    );
    lod0.validate().map_err(|er| e("parts", ErrorCode::InvalidMesh, er.to_string()))?;
    if lod0.triangle_count() == 0 {
        return Err(e("parts", ErrorCode::Geometry, "the model has no triangles (every part switched off?)"));
    }
    // Budget.
    let lookup = |n: &str| vars.get(n).copied();
    let eval_budget = |ex: &Option<Expr>, path: &str| -> Result<Option<u32>, RecipeError> {
        match ex {
            None => Ok(None),
            Some(x) => {
                let v = x.eval(&lookup);
                if !(v.is_finite() && v >= 0.0) {
                    return Err(e(path, ErrorCode::OutOfRange, "budget must be a non-negative number"));
                }
                Ok(Some(v as u32))
            }
        }
    };
    let max_t = eval_budget(&recipe.max_triangles, "budget.max_triangles")?;
    let min_t = eval_budget(&recipe.min_triangles, "budget.min_triangles")?;
    let n = lod0.triangle_count();
    if let Some(m) = max_t {
        if n > m as usize {
            return Err(e("budget.max_triangles", ErrorCode::OverBudget, format!("{n} triangles, budget {m}")).with_numbers(n as f64, m as f64));
        }
    }
    if let Some(m) = min_t {
        if n < m as usize {
            return Err(e("budget.min_triangles", ErrorCode::UnderBudget, format!("{n} triangles, minimum {m}")).with_numbers(n as f64, m as f64));
        }
    }
    // LODs.
    let bounds = lod0.bounds();
    let size = bounds.size();
    let extent = size[0].max(size[1]).max(size[2]);
    let mut lods = vec![lod0];
    let mut ratios = vec![1.0f32];
    let mut coarse_used = false;
    // Booleans, sculpts and generators rebuild cleanly at lower detail (no bevels, half the SDF
    // resolution, a coarser terrain grid), where clustering would fold their cuts and recesses:
    // their first LOD is the coarse rebuild when it saves enough.
    // The coarse rebuild, made at most once (procedural rebuilds aren't cheap).
    let mut coarse = CoarseOnce::default();
    let procedural = recipe.parts.iter().any(|p| match &p.source {
        Source::Generate(_) => true,
        Source::Shape(n) => matches!(n.op.as_str(), "union" | "difference" | "intersection" | "sdf" | "figure" | "body" | "homo"),
        Source::Include { .. } => false,
    });
    for (i, &ratio) in recipe.lod_ratios.iter().enumerate() {
        let inputs: Vec<LodInput> = built.iter().map(|b| LodInput { shape: &b.shape, cell_scale: b.lod_detail }).collect();
        let prev = lods.last().map_or(0, |m| m.triangle_count());
        // An LOD that saves under 10% over the previous one is dropped: it would cost memory and
        // a switch for nothing (parts kept with lod_detail 0 can make a model irreducible).
        let saves = |m: &MeshData| m.triangle_count() > 0 && m.triangle_count() as f32 <= 0.9 * prev as f32;
        if i == 0 && procedural {
            if let Some(mesh) = coarse.get_or_init(recipe, params, seed, &built, &part_names, skin, &lods[0], tally, cache)? {
                if saves(&mesh) {
                    coarse_used = true;
                    notes.push(format!("lods[{i}] ({ratio}): {COARSE_NOTE}, {} triangles (procedural parts)", mesh.triangle_count()));
                    lods.push(mesh);
                    ratios.push(ratio);
                    continue;
                }
            }
        }
        charge(tally, &format!("lods[{i}]"), inputs.iter().map(|p| p.shape.triangle_count() as u64).sum::<u64>() * crate::work::SIMPLIFY_TRIANGLE)?;
        tally.simplified.set(tally.simplified.get() + 1);
        let simplified = match lod::simplify(&inputs, ratio, bounds.min, extent) {
            None => Err("no simplification keeps every part within tolerance"),
            Some((shapes, _cell)) => {
                let pairs: Vec<(&Shape, &BuiltPart)> = shapes.iter().zip(&built).collect();
                let mesh = assemble(&pairs, skin, tally, &format!("lods[{i}]"), false, Some(&part_names))?;
                mesh.validate().map_err(|er| e(&format!("lods[{i}]"), ErrorCode::InvalidMesh, er.to_string()))?;
                if saves(&mesh) { Ok(mesh) } else { Err("saves under 10% over the previous LOD") }
            }
        };
        let mesh = match simplified {
            Ok(mesh) => mesh,
            // Clustering can't reduce small bevelled parts (each part's cell is capped by its
            // size): try the recipe rebuilt coarse instead, once, as the far level.
            Err(why) => match if coarse_used { None } else { coarse.get_or_init(recipe, params, seed, &built, &part_names, skin, &lods[0], tally, cache)? } {
                Some(mesh) if saves(&mesh) => {
                    coarse_used = true;
                    notes.push(format!("lods[{i}] ({ratio}): {COARSE_NOTE}, {} triangles (clustering: {why})", mesh.triangle_count()));
                    mesh
                }
                _ => {
                    notes.push(format!("lods[{i}] ({ratio}) skipped: {why}"));
                    continue;
                }
            },
        };
        lods.push(mesh);
        ratios.push(ratio);
    }
    charge(tally, "collider", lods[0].positions.len() as u64 * per_point)?;
    let (collider, note) = collider::fit(recipe.collider, &lods[0].positions);
    // A cancel during the fit (it stops early) fails here.
    charge(tally, "collider", 0)?;
    notes.extend(note);
    notes.extend(tally.notes.take());
    let mut materials = Vec::new();
    for p in &lods[0].parts {
        if !materials.iter().any(|(n, _): &(String, MaterialPreset)| n == &p.material) {
            // A textured part's key is `preset+texture`.
            let preset = p.material.split('+').next().unwrap_or(&p.material);
            let mat = if let Some(custom) = params.style.materials.get(preset) {
                custom.clone()
            } else if preset == "__specula_eyes" {
                MaterialPreset {
                    kind: crate::style::MaterialKind::Standard,
                    color: [1.0, 1.0, 1.0, 1.0],
                    roughness: 0.14,
                    metallic: 0.0,
                    emissive: 0.0,
                    specular: 0.88,
                    opacity: 1.0,
                }
            } else if preset == "__specula_teeth" {
                // Wet hydrated dental enamel (crisp salivary specular catchlight, ivory vertex tint).
                MaterialPreset {
                    kind: crate::style::MaterialKind::Standard,
                    color: [1.0, 1.0, 1.0, 1.0],
                    roughness: 0.12,
                    metallic: 0.0,
                    emissive: 0.0,
                    specular: 0.78,
                    opacity: 1.0,
                }
            } else if preset == "__specula_mouth_tongue" {
                // Wet hydrated vascular pink gingiva and muscular tongue dorsum (paired with warm mucosal SSS).
                MaterialPreset {
                    kind: crate::style::MaterialKind::Standard,
                    color: [1.0, 1.0, 1.0, 1.0],
                    roughness: 0.17,
                    metallic: 0.0,
                    emissive: 0.0,
                    specular: 0.60,
                    opacity: 1.0,
                }
            } else if preset == "__specula_oral" {
                // Wet vascular oral-pharyngeal mucosa (palate, buccal vestibule, pillars, uvula, pharynx).
                MaterialPreset {
                    kind: crate::style::MaterialKind::Standard,
                    color: [1.0, 1.0, 1.0, 1.0],
                    roughness: 0.19,
                    metallic: 0.0,
                    emissive: 0.0,
                    specular: 0.55,
                    opacity: 1.0,
                }
            } else if preset == "__specula_nails" {
                // Natural translucent-sheen keratin fingernails and toenails (`TAG_NAIL`).
                MaterialPreset {
                    kind: crate::style::MaterialKind::Standard,
                    color: [1.0, 1.0, 1.0, 1.0],
                    roughness: 0.30,
                    metallic: 0.0,
                    emissive: 0.0,
                    specular: 0.38,
                    opacity: 1.0,
                }
            } else if preset == "__specula_creature_extras" {
                MaterialPreset {
                    kind: crate::style::MaterialKind::Standard,
                    color: [1.0, 1.0, 1.0, 1.0],
                    roughness: 0.22,
                    metallic: 0.0,
                    emissive: 0.0,
                    specular: 0.78,
                    opacity: 1.0,
                }
            } else {
                params.style.materials[preset].clone()
            };
            materials.push((p.material.clone(), mat));
        }
    }
    // The terrain renderer's layer textures bake with the parts' (keys `terrain+<graph>`).
    let terrain_keys: Vec<String> =
        tally.terrain.borrow().as_ref().and_then(|t| t.render.as_ref()).map(|r| r.layers.iter().filter_map(|l| l.texture.clone()).collect()).unwrap_or_default();
    let (textures, all_work) = if params.geometry_only {
        (Vec::new(), tally.work.get())
    } else {
        procgen::bake_textures(recipe, params, &lods[0], &terrain_keys, &prebaked.textures, tally.work.get(), cache)?
    };
    let mut hair_styles = BTreeMap::new();
    let mut skin_styles = BTreeMap::new();
    let has_mouth_tongue = lods[0]
        .parts
        .iter()
        .any(|p| p.material.split_once('+').map_or(p.material.as_str(), |(b, _)| b) == "__specula_mouth_tongue");
    for p in &lods[0].parts {
        let base = p.material.split_once('+').map_or(p.material.as_str(), |(b, _)| b);
        if let Some(meta) = params.style.hair_meta(base) {
            hair_styles.entry(base.to_string()).or_insert_with(|| meta.clone());
        }
        if let Some(meta) = params.style.skin_meta(base).or_else(|| {
            (!params.style.skin_opted_out(base)).then(|| prebaked.auto_skin_styles.get(base)).flatten()
        }) {
            skin_styles.entry(base.to_string()).or_insert_with(|| meta.clone());
        } else if base == "__specula_mouth_tongue" && !params.style.skin_opted_out(base) {
            skin_styles.entry(base.to_string()).or_insert_with(|| crate::style::SkinStyleMeta {
                preset: Some("realistic".into()),
                scatter_color: Some([0.95, 0.32, 0.30, 1.0]),
                scatter_strength: Some(0.62),
                dual_spec_lobe: Some(0.28),
                orm_ao: Some(false),
            });
        } else if base == "__specula_oral" && has_mouth_tongue && !params.style.skin_opted_out(base) {
            skin_styles.entry(base.to_string()).or_insert_with(|| crate::style::SkinStyleMeta {
                preset: Some("realistic".into()),
                scatter_color: Some([0.92, 0.28, 0.26, 1.0]),
                scatter_strength: Some(0.50),
                dual_spec_lobe: Some(0.24),
                orm_ao: Some(false),
            });
        }
    }
    let mut h = StableHasher::new();
    for m in &lods {
        h.write_u64(m.content_hash());
    }
    hash_collider(&mut h, &collider);
    // Models without textures hash exactly as they did before textures existed.
    for (k, t) in &textures {
        h.write_str(k);
        h.write_u64(t.hash);
    }
    // Models without hair metadata hash exactly as they did before hair metadata existed.
    if !hair_styles.is_empty() {
        h.write_u8(3);
        for (k, m) in &hair_styles {
            h.write_str(k);
            h.write_u32(m.sheen.to_bits());
            h.write_u32(m.anisotropy.to_bits());
            if let Some(p) = &m.preset {
                h.write_str(p);
            }
            for opt in [m.eumelanin, m.pheomelanin, m.cuticle_tilt_deg, m.roughness_shift, m.medulla_scatter, m.stylised_band, m.alpha_cutoff] {
                if let Some(v) = opt {
                    h.write_u8(1);
                    h.write_u32(v.to_bits());
                } else {
                    h.write_u8(0);
                }
            }
        }
    }
    // Models without skin metadata hash exactly as they did before skin metadata existed.
    if !skin_styles.is_empty() {
        h.write_u8(6);
        for (k, m) in &skin_styles {
            h.write_str(k);
            m.hash_into(&mut h);
        }
    }
    // Unrigged models hash exactly as they did before rigs existed.
    if let Some((r, _)) = &rig {
        h.write_u8(1);
        r.hash_into(&mut h);
    }
    // So do models without wind.
    let wind = recipe.wind.map(|w| Wind { amount: w.amount, height: w.height.unwrap_or_else(|| lods[0].bounds().max[1].clamp(0.03, 8.0)), painted: w.painted });
    if let Some(w) = &wind {
        h.write_u8(2);
        h.write_u32(w.amount.to_bits());
        h.write_u32(w.height.to_bits());
        h.write_u8(w.painted as u8);
    }
    // Recipe-declared sockets (tag 4) and appended secondary chains (tag 5) participate in
    // Model::hash only when non-empty; derived anatomy landmarks/facts are omitted so existing
    // recipes keep bit-identical hashes.
    landmarks::hash_declared_sockets(&mut h, &model_landmarks, &declared_landmark_indices);
    landmarks::hash_secondary_chains(&mut h, &secondary_chains);
    if masks_zones != 0 {
        h.write_u8(7);
        h.write_u32(masks_zones);
    }
    let terrain = tally.terrain.borrow().clone();
    let terrain_transform = tally.terrain_transform.get();
    let stats = tally.stats.borrow().clone();
    let mut used: Vec<(String, f64)> = recipe.params.iter().map(|p| (p.name.clone(), vars[&p.name])).collect();
    used.sort_by(|a, b| a.0.cmp(&b.0));
    // What it is built of, against the finest level's whole surface.
    let surface: f64 = (0..lods[0].triangle_count())
        .map(|t| {
            let [a, b, c] = lods[0].triangle(t);
            f64::from(math3::length(math3::cross(math3::sub(b, a), math3::sub(c, a)))) * 0.5
        })
        .sum();
    let finished: Vec<&Shape> = built.iter().map(|b| &b.shape).collect();
    // (Round shapes first: `made_of` takes the record.)
    let (round, round_total, round_not_measured, round_not_recorded) = {
        let paths: Vec<String> = tally.made.borrow().iter().map(|r| r.path.clone()).collect();
        let budget = max_t.map(|m| (u64::from(m), lods[0].triangle_count() as u64));
        let levels = recipe.lod_ratios.len() as u64;
        let vertices: u64 = built.iter().map(|b| b.shape.positions.len() as u64).sum();
        let spent = crate::facet::Spent {
            total: all_work,
            levels,
            unsimplified: levels.saturating_sub(tally.simplified.get()),
            triangles: lods[0].triangle_count() as u64,
            parts: built
                .iter()
                .zip(&assembled)
                .map(|(b, &a)| crate::facet::PartSpent { triangles: b.shape.triangle_count() as u64, vertices: b.shape.positions.len() as u64, assembled: a as u64, painted: b.uv_scale.is_none() })
                .collect(),
            strokes: recipe.edits.len() as u64,
            per_point,
            coarse: match (levels, tally.coarse.get(), tally.procedural.get()) {
                (0, _, _) => crate::facet::Coarse::Never,
                (_, 1, _) => crate::facet::Coarse::Built,
                (_, 0, false) => crate::facet::Coarse::Could { parts: parts_work, vertices },
                _ => crate::facet::Coarse::Unknown { parts: parts_work, vertices },
            },
        };
        let (round, total, not_measured) = crate::facet::finish(&tally.rounds.borrow(), &paths, &finished, &tally.totals.borrow(), budget, &spent);
        // (Round shapes past what one build records are counted with the rest, and said.)
        let dropped = tally.rounds_dropped.get();
        (round, total + dropped, not_measured, dropped)
    };
    let (made, made_rest_m2) = tally.made_of(&finished, surface as f32);
    let mut anatomy = anatomy;
    if let (Some(a), Some(dna_id)) = (anatomy.as_mut(), &recipe.dna) {
        a.dna_id = Some(dna_id.clone());
    }
    let base_rig_ref = base_rig.as_ref().or_else(|| rig.as_ref().map(|(r, _)| r));
    let full_rig_ref = rig.as_ref().map(|(r, _)| r);
    let (morphs, blendshapes) = if let Some((ref body_mesh, body_vert_offset, ref captured_lm)) = body_capture {
        let fallback_lm;
        let lm_opt = match captured_lm.as_ref() {
            Some(lm) => Some(lm),
            None => {
                fallback_lm = crate::homo::forma::caelatura::facs_morphs::extract_head_landmarks(&model_landmarks);
                fallback_lm.as_ref()
            }
        };
        if let Some(lm) = lm_opt {
            let s4a_key = stage_cache::hash_stage4a_key(body_mesh, lm, base_rig_ref);
            let stage4a = if let Some(Some((stage_cache::StagePayload::Stage4aFacs(hit), _))) =
                cache.map(|c| c.get(stage_cache::StageId::FacsBodyDeltas, s4a_key))
            {
                Some(hit)
            } else if let Some(built_4a) = crate::homo::forma::caelatura::facs_morphs::build_body_facs_rest_deltas(
                body_mesh,
                lm,
                base_rig_ref,
            ) {
                let arc = std::sync::Arc::new(built_4a);
                if let Some(c) = cache {
                    c.insert(
                        stage_cache::StageId::FacsBodyDeltas,
                        s4a_key,
                        stage_cache::StagePayload::Stage4aFacs(std::sync::Arc::clone(&arc)),
                        stage_cache::TallyReplay::default(),
                    );
                }
                Some(arc)
            } else {
                None
            };
            if let Some(s4a) = stage4a {
                let attach_verts = crate::homo::forma::caelatura::facs_morphs::collect_facial_attach_verts(&lods[0]);
                let base_bone_count = base_rig_ref.map_or(0, |r| r.bones.len());
                let s4b_key = cache.and_then(|_| {
                    stage_cache::hash_stage4b_key(
                        s4a_key,
                        body_vert_offset,
                        s4a.body_vertex_count,
                        &lods[0],
                        &attach_verts,
                        attach_bindings.as_ref(),
                        full_rig_ref,
                        base_bone_count,
                    )
                });
                if let (Some(c), Some(k)) = (cache, s4b_key) {
                    if let Some((stage_cache::StagePayload::Stage5FacsWrapped(hit), _)) =
                        c.get(stage_cache::StageId::AttachmentsAndWrap, k)
                    {
                        crate::homo::forma::caelatura::facs_morphs::compose_stage4a_with_cached_attachments(
                            &s4a,
                            body_vert_offset,
                            &hit,
                            &attach_verts,
                        )
                    } else {
                        let (m, lib) = crate::homo::forma::caelatura::facs_morphs::remap_and_wrap_facs_to_assembled(
                            &s4a,
                            body_vert_offset,
                            &lods[0],
                            lm,
                            full_rig_ref,
                            attach_bindings.as_ref(),
                        );
                        if let Some(ref lib_ref) = lib {
                            if let Some(compact) = crate::homo::forma::caelatura::facs_morphs::extract_attachment_deltas(
                                &s4a,
                                body_vert_offset,
                                &m,
                                lib_ref,
                                &attach_verts,
                            ) {
                                c.insert(
                                    stage_cache::StageId::AttachmentsAndWrap,
                                    k,
                                    stage_cache::StagePayload::Stage5FacsWrapped(std::sync::Arc::new(compact)),
                                    stage_cache::TallyReplay::default(),
                                );
                            }
                        }
                        (m, lib)
                    }
                } else {
                    crate::homo::forma::caelatura::facs_morphs::remap_and_wrap_facs_to_assembled(
                        &s4a,
                        body_vert_offset,
                        &lods[0],
                        lm,
                        full_rig_ref,
                        attach_bindings.as_ref(),
                    )
                }
            } else {
                (Vec::new(), None)
            }
        } else {
            (Vec::new(), None)
        }
    } else {
        crate::homo::forma::caelatura::facs_morphs::build_facs_morphs_and_library_for_model(
            &lods[0],
            &model_landmarks,
            full_rig_ref,
            attach_bindings.as_ref(),
        )
    };
    let wrinkle_maps = prebaked.wrinkle_maps;
    let wrinkle_maps_lr = prebaked.wrinkle_maps_lr;
    Ok(Model {
        name: recipe.name.clone(),
        bounds: lods[0].bounds(),
        open_edges: lods[0].open_edge_count(),
        lods,
        lod_ratios: ratios,
        collider,
        materials,
        hash: h.finish(),
        params: used,
        seed,
        budget: (min_t, max_t),
        notes,
        rig: rig.map(|(r, _)| r),
        extras: ModelExtras {
            textures,
            hair_styles,
            skin_styles,
            morphs,
            blendshapes,
            wrinkle_maps,
            wrinkle_maps_lr,
            terrain,
            terrain_transform,
            stats,
            round,
            round_total,
            round_not_measured,
            round_not_recorded,
            made,
            made_rest_m2,
            work: all_work,
            landmarks: model_landmarks,
            declared_sockets: declared_landmark_indices,
            anatomy,
            secondary_chains,
            masks_zones,
        },
        wind,
    })
}

/// Which bones a built part's vertices bind to, and its blend band (metres).
struct Binding {
    bones: Vec<usize>,
    blend: f32,
    /// How thick each bone's flesh is (a figure's rig): empty binds by plain distance.
    radii: Vec<f32>,
}

/// Evaluates the rig's bones, fills default tails (a bone's only child's head, else a point) and
/// moves the rig with the recipe's rigid `finish` ops (move, rotate, scale, mirror without keep),
/// so pivots are written in the same space as the parts. Returns the rig and its default blend.
fn build_rig(recipe: &Recipe, def: &RigDef, ctx: &Ctx) -> Result<(Rig, f32), RecipeError> {
    let point = |v: &Val, path: &str| -> Result<V3, RecipeError> {
        let l = ctx.list(v, path)?;
        let p = [l[0], l[1], l[2]];
        if !p.iter().all(|x| fits(*x, MAX_EXTENT_M)) {
            return Err(e(path, ErrorCode::OutOfRange, format!("bone positions must be within ±{MAX_EXTENT_M} m")));
        }
        Ok(p)
    };
    let mut ends: Vec<(V3, Option<V3>)> = Vec::with_capacity(def.bones.len());
    // (A figure's, person's or body_plan's bones have no places written in the recipe: they come from the body below.)
    for b in if def.figure.is_none() && def.homo.is_none() && def.body_plan.is_none() { &def.bones[..] } else { &[] } {
        let mut head = point(&b.head, &format!("{}.head", b.path))?;
        let mut tail = b.tail.as_ref().map(|t| point(t, &format!("{}.tail", b.path))).transpose()?;
        if b.mirror_x {
            head[0] = -head[0];
            if let Some(t) = &mut tail {
                t[0] = -t[0];
            }
        }
        ends.push((head, tail));
    }
    let bones = if let Some(figure) = &def.figure {
        // A measured body's own skeleton, in the pose its surface is made in.
        let (body, shaping) = ctx.figure_body(figure)?;
        crate::figure::bones(&body, &shaping)
    } else if let Some(homo) = &def.homo {
        // Guard against silent rig/mesh divergence when a recipe declares both `rig.homo` and
        // any enabled `homo`, `homo_body`, or `homo_head` part.
        check_homo_rig_consistency(recipe, homo, ctx)?;
        // Fast path: a person's skeleton directly from `figure::bones` (or `forma::rig_styled` for
        // stylized proportions like `"anime"`) with zero SDF or mesh work.
        let (body, shaping) = ctx.figure_body_as(homo, crate::homo::SHAPING)?;
        let include_jaw = ctx.bool(homo, "jaw", false);
        let has_expr = ctx.bool(homo, "expressions", false) || ctx.bool(homo, "expressions_full", false);
        let has_hands = ctx.bool(homo, "hands", false);
        let styled = ctx.str(homo, "style", "realistic") == "anime" || has_expr || has_hands || homo.get("overrides").is_some();
        if styled {
            let man = crate::homo::Homo::new(&body, &shaping);
            let style = ctx.homo_body_style(homo, &man)?;
            crate::homo::forma::rig_styled(&man, &style, include_jaw)
                .map_err(|er| e("rig.homo", ErrorCode::InvalidRig, er.to_string()))?
                .bones
        } else {
            let mut bones = crate::figure::bones(&body, &shaping);
            if include_jaw {
                let man = crate::homo::Homo::new(&body, &shaping);
                let lm = crate::homo::caput::HeadLandmarks::of_default(&man)
                    .map_err(|er| e("rig.homo.jaw", ErrorCode::InvalidRig, er.to_string()))?;
                let (jaw_pivot, menton) = lm
                    .jaw_bone_ends()
                    .ok_or_else(|| e("rig.homo.jaw", ErrorCode::InvalidRig, "head landmarks missing tragion_l or menton for jaw pivot"))?;
                let head_idx = bones.iter().position(|b| b.name == "head");
                bones.push(Bone {
                    name: "jaw".into(),
                    parent: head_idx,
                    head: jaw_pivot.map(|v| v as f32),
                    tail: menton.map(|v| v as f32),
                });
            }
            bones
        }
    } else if let Some(bp) = &def.body_plan {
        // Zero-mesh fast path: skeleton directly from `BodyPlanData` / `BodyPlanRigData`.
        ctx.body_plan_rig(bp)?.bones
    } else {
        def.bones
            .iter()
            .enumerate()
            .map(|(i, b)| {
                let (head, tail) = ends[i];
                let tail = tail.unwrap_or_else(|| {
                    let mut kids = def.bones.iter().enumerate().filter(|(_, c)| c.parent == Some(i));
                    match (kids.next(), kids.next()) {
                        (Some((k, _)), None) => ends[k].0,
                        _ => head,
                    }
                });
                Bone { name: b.name.clone(), parent: b.parent, head, tail }
            })
            .collect()
    };
    let mut rig = Rig { bones };
    for op in &recipe.finish {
        if let Some(t) = ctx.rig_affine(op)? {
            for b in &mut rig.bones {
                b.head = t.apply_point(b.head);
                b.tail = t.apply_point(b.tail);
            }
        }
    }
    rig.validate().map_err(|er| {
        let path = er.bone.and_then(|b| def.bones.get(b).map(|d| d.path.clone())).unwrap_or_else(|| "rig".to_string());
        e(&path, ErrorCode::InvalidRig, er.to_string())
    })?;
    let blend = match &def.blend {
        Some(x) => blend_value(ctx, x, "rig.blend")?,
        None => 0.0,
    };
    Ok((rig, blend))
}

/// Refuses recipes where `"rig": { "homo": ... }` and an enabled `"homo"` / `"homo_body"` /
/// `"homo_head"` part disagree on body, pose, style, expressions, or proportion overrides, naming
/// the exact mismatched field and part so bones and skin never silently diverge.
fn check_homo_rig_consistency(recipe: &Recipe, rig_homo: &Node, ctx: &Ctx) -> Result<(), RecipeError> {
    fn collect_homo_nodes<'a>(node: &'a Node, out: &mut Vec<&'a Node>) {
        if matches!(node.op.as_str(), "homo" | "homo_body" | "homo_head") {
            out.push(node);
        }
        for (_, v) in &node.fields {
            collect_val_homo_nodes(v, out);
        }
    }
    fn collect_val_homo_nodes<'a>(v: &'a Val, out: &mut Vec<&'a Node>) {
        match v {
            Val::Obj(n) => collect_homo_nodes(n, out),
            Val::List(items) => items.iter().for_each(|x| collect_val_homo_nodes(x, out)),
            _ => {}
        }
    }

    let mut homo_parts: Vec<&Node> = Vec::new();
    for p in &recipe.parts {
        let on = p.when.as_ref().is_none_or(|w| w.eval(&|n| ctx.vars.get(n).copied()) != 0.0);
        if !on {
            continue;
        }
        if let Source::Shape(n) = &p.source {
            collect_homo_nodes(n, &mut homo_parts);
        }
    }
    if homo_parts.is_empty() {
        return Ok(());
    }

    let (rig_body, rig_shaping) = ctx.figure_body_as(rig_homo, crate::homo::SHAPING)?;
    let rig_man = crate::homo::Homo::new(&rig_body, &rig_shaping);
    let rig_style_name = ctx.str(rig_homo, "style", "realistic");
    let rig_style = ctx.homo_body_style(rig_homo, &rig_man)?;

    let mismatch = |part_node: &Node, field: &str, rig_val: String, part_val: String| -> RecipeError {
        e(
            &part_node.path,
            ErrorCode::InvalidRig,
            format!(
                "rig.homo and {} disagree on '{field}' (rig={rig_val}, part={part_val}): keep rig.homo and op '{}' parameters identical",
                part_node.path, part_node.op
            ),
        )
    };

    for part_node in homo_parts {
        let (part_body, part_shaping) = ctx.figure_body_as(part_node, crate::homo::SHAPING)?;
        if rig_body.sex() != part_body.sex() {
            return Err(mismatch(part_node, "sex", rig_body.sex().name().into(), part_body.sex().name().into()));
        }
        if (rig_body.stature() - part_body.stature()).abs() > 1e-4 {
            return Err(mismatch(part_node, "stature", format!("{:.4}", rig_body.stature()), format!("{:.4}", part_body.stature())));
        }
        if (rig_body.weight() - part_body.weight()).abs() > 1e-3 {
            return Err(mismatch(part_node, "weight", format!("{:.2}", rig_body.weight()), format!("{:.2}", part_body.weight())));
        }
        if (rig_body.age() - part_body.age()).abs() > 1e-3 {
            return Err(mismatch(part_node, "age", format!("{:.1}", rig_body.age()), format!("{:.1}", part_body.age())));
        }
        for &(tname, _) in specula_corpus::ansur::traits() {
            let rv = rig_body.trait_value(tname).unwrap_or(0.0);
            let pv = part_body.trait_value(tname).unwrap_or(0.0);
            if (rv - pv).abs() > 1e-3 {
                return Err(mismatch(part_node, &format!("traits.{tname}"), format!("{rv:.3}"), format!("{pv:.3}")));
            }
        }
        if (rig_shaping.arms - part_shaping.arms).abs() > 1e-3 {
            return Err(mismatch(part_node, "arms", format!("{:.2}", rig_shaping.arms), format!("{:.2}", part_shaping.arms)));
        }
        if (rig_shaping.legs - part_shaping.legs).abs() > 1e-3 {
            return Err(mismatch(part_node, "legs", format!("{:.2}", rig_shaping.legs), format!("{:.2}", part_shaping.legs)));
        }
        if (rig_shaping.smooth - part_shaping.smooth).abs() > 1e-4 {
            return Err(mismatch(part_node, "smooth", format!("{:.4}", rig_shaping.smooth), format!("{:.4}", part_shaping.smooth)));
        }

        if part_node.op == "homo" {
            if rig_style_name != "realistic" {
                return Err(mismatch(part_node, "style", rig_style_name.into(), "realistic".into()));
            }
            if rig_style.expressions || rig_style.expressions_full {
                return Err(mismatch(part_node, "expressions", "true".into(), "false".into()));
            }
            if rig_style.hands {
                return Err(mismatch(part_node, "hands", "true".into(), "false".into()));
            }
            if rig_homo.get("overrides").is_some() {
                return Err(mismatch(part_node, "overrides", "set".into(), "none".into()));
            }
        }
        if part_node.op == "homo_body" || part_node.op == "homo_head" {
            let part_style_name = ctx.str(part_node, "style", "realistic");
            if rig_style_name != part_style_name {
                return Err(mismatch(part_node, "style", rig_style_name.into(), part_style_name.into()));
            }
        }
        let compare_head_overrides = |part_head: &crate::homo::caput::StyleOverrides| -> Result<(), RecipeError> {
            for (k, &rv) in &rig_style.head_style.face.numbers {
                let pv = part_head.face.numbers.get(k).copied();
                if pv.is_none_or(|v| (rv - v).abs() > 1e-4) {
                    let pv_s = pv.map_or_else(|| "default".into(), |v| format!("{v:.4}"));
                    return Err(mismatch(part_node, &format!("overrides.{k}"), format!("{rv:.4}"), pv_s));
                }
            }
            for (k, &pv) in &part_head.face.numbers {
                if !rig_style.head_style.face.numbers.contains_key(k) {
                    return Err(mismatch(part_node, &format!("overrides.{k}"), "default".into(), format!("{pv:.4}")));
                }
            }
            match (rig_style.head_style.iris_ratio, part_head.iris_ratio) {
                (None, None) => {}
                (Some(rv), Some(pv)) if (rv - pv).abs() <= 1e-4 => {}
                (rv, pv) => {
                    let fmt_opt = |o: Option<f64>| o.map_or_else(|| "default".into(), |v| format!("{v:.4}"));
                    return Err(mismatch(part_node, "overrides.iris_ratio", fmt_opt(rv), fmt_opt(pv)));
                }
            }
            Ok(())
        };
        if part_node.op == "homo_body" {
            let part_man = crate::homo::Homo::new(&part_body, &part_shaping);
            let part_style = ctx.homo_body_style(part_node, &part_man)?;
            if rig_style.expressions != part_style.expressions {
                return Err(mismatch(part_node, "expressions", rig_style.expressions.to_string(), part_style.expressions.to_string()));
            }
            if rig_style.expressions_full != part_style.expressions_full {
                return Err(mismatch(part_node, "expressions_full", rig_style.expressions_full.to_string(), part_style.expressions_full.to_string()));
            }
            if rig_style.hands != part_style.hands {
                return Err(mismatch(part_node, "hands", rig_style.hands.to_string(), part_style.hands.to_string()));
            }
            for (field, rv, pv) in [
                ("overrides.head_scale", rig_style.head_scale, part_style.head_scale),
                ("overrides.trunk_scale", rig_style.trunk_scale, part_style.trunk_scale),
                ("overrides.leg_scale", rig_style.leg_scale, part_style.leg_scale),
                ("overrides.arm_scale", rig_style.arm_scale, part_style.arm_scale),
                ("overrides.limb_slender", rig_style.limb_slender, part_style.limb_slender),
                ("overrides.torso_chest", rig_style.torso_width[0], part_style.torso_width[0]),
                ("overrides.torso_waist", rig_style.torso_width[1], part_style.torso_width[1]),
                ("overrides.torso_hips", rig_style.torso_width[2], part_style.torso_width[2]),
            ] {
                if (rv - pv).abs() > 1e-3 {
                    return Err(mismatch(part_node, field, format!("{rv:.3}"), format!("{pv:.3}")));
                }
            }
            compare_head_overrides(&part_style.head_style)?;
        }
        if part_node.op == "homo_head" {
            let part_man = crate::homo::Homo::new(&part_body, &part_shaping);
            let part_head = ctx.homo_head_style(part_node, &part_man)?;
            compare_head_overrides(&part_head)?;
        }
    }
    Ok(())
}

fn blend_value(ctx: &Ctx, x: &Expr, path: &str) -> Result<f32, RecipeError> {
    let v = ctx.eval(x, path)?;
    if !(0.0..=10.0).contains(&v) {
        return Err(e(path, ErrorCode::OutOfRange, format!("blend {v} is outside 0..10 m")).with_numbers(v, 10.0));
    }
    Ok(v as f32)
}

/// Charges `units` of the build's work ([`crate::work`]) for a stage outside the procedural
/// tiers (tier-1 ops, assembling, LOD simplification, colliders), or fails with a Limit error
/// at `path`; a cancelled build fails here too.
fn charge(tally: &Tally, path: &str, units: u64) -> Result<(), RecipeError> {
    let used = tally.work.get().saturating_add(units);
    if used > procgen::MAX_BUILD_WORK {
        return Err(e(path, ErrorCode::Limit, format!("the model needs more than {} work units (about 1.5 s) here: fewer vertices, ops, octaves or LODs", procgen::MAX_BUILD_WORK)).with_numbers(used as f64, procgen::MAX_BUILD_WORK as f64));
    }
    if crate::work::cancelled() {
        return Err(e(path, ErrorCode::Limit, crate::work::CANCELLED));
    }
    tally.work.set(used);
    Ok(())
}

/// Running totals for one build, shared by every part and include, so limits hold across the
/// whole model and are checked *before* allocating.
#[derive(Default)]
struct Tally {
    /// Triangles of every piece built so far (the current one included once generated).
    triangles: std::cell::Cell<usize>,
    includes: std::cell::Cell<usize>,
    /// What booleans, sculpts and generators did (for the report), bounded.
    stats: std::cell::RefCell<Vec<(String, Json)>>,
    /// What the build says beside its levels and collider ([`Model::notes`]), at most
    /// [`MAX_BUILD_NOTES`].
    notes: std::cell::RefCell<Vec<String>>,
    /// The first terrain built, and its transform in the model (`None`: reshaped).
    terrain: std::cell::RefCell<Option<std::sync::Arc<crate::terrain::Terrain>>>,
    terrain_transform: std::cell::Cell<Option<Affine>>,
    /// Boolean and texture work spent so far (all budgets are per build).
    work: std::cell::Cell<u64>,
    /// Work spent finding a person's grid on meshes not used, against its own limit
    /// ([`procgen::MAX_PERSON_SEARCH_WORK`]).
    search_work: std::cell::Cell<u64>,
    /// What follows the parts' meshes in this build, for a person's grid search to reserve
    /// ([`procgen::Owed`]): the collider's charge a point, the levels of detail, the paint edits
    /// (all 0 where no recipe is known).
    after: std::cell::Cell<After>,
    /// The positions and triangles of the pieces the parts made so far (an include's by its own
    /// parts), and the coarse rebuild the people among them are estimated to cost: what the parts
    /// before a person still owe after their meshes.
    made_vertices: std::cell::Cell<u64>,
    made_triangles: std::cell::Cell<u64>,
    coarse_owed: std::cell::Cell<u64>,
    /// Positions of `homo` parts built before the current one (which owe LOD0 `FieldNormals`).
    homo_vertices: std::cell::Cell<u64>,
    /// Which try of the build this is, and the grids an earlier try lowered people to (a path:
    /// the grid, and the meshings made for it so far) ([`build_recipe`]).
    attempt: std::cell::Cell<u32>,
    caps: std::cell::RefCell<BTreeMap<String, (u32, u32)>>,
    /// The people whose grid this try chose within the reserve, and whether a person was refused
    /// for its work.
    chosen: std::cell::RefCell<Vec<Chosen>>,
    refused_for_work: std::cell::Cell<bool>,
    /// Every person this try meshed (or refused): its path, its grid, and why the build may not
    /// lower it (empty where it is in `chosen`), for the build's refusal.
    people: std::cell::RefCell<Vec<(String, u32, &'static str)>>,
    /// How many enabled un-pinned `homo` parts this recipe has, and how many have been sized so far.
    people_auto: std::cell::Cell<u32>,
    people_auto_done: std::cell::Cell<u32>,
    /// Final LOD0 resolution chosen for each `homo` part path (passed into `coarse_level` so a
    /// lowered person's coarse rebuild uses half its LOD0 grid instead of half its stature grid).
    chosen_res: std::cell::RefCell<BTreeMap<String, u32>>,
    coarse_from: std::cell::RefCell<BTreeMap<String, u32>>,
    /// What the shape being built noted of how round it is, until it has a slot.
    round_notes: std::cell::RefCell<Vec<crate::facet::Note>>,
    /// The round shapes so far, each on its slot, with what has been done to them since
    /// ([`crate::facet`]), at most [`crate::facet::MAX_RECS`].
    rounds: std::cell::RefCell<Vec<crate::facet::Rec>>,
    /// Round shapes made and not recorded (past the records, slots or round shapes one build
    /// keeps): counted, and said.
    rounds_dropped: std::cell::Cell<usize>,
    /// The model's triangles at every check against the limits, in order (what a round shape's
    /// greatest count must leave room for after it was made).
    totals: std::cell::RefCell<Vec<u64>>,
    /// What the fine level is built of so far ([`crate::Made`]): each shape the recipe names,
    /// in the order built (a path and what it is).
    made: std::cell::RefCell<Vec<made::Record>>,
    /// Their outlines, in slots: a plain shape has one, a sculpt one for each primitive that
    /// adds to it. Every triangle of the fine level knows its slot ([`Shape::owners`]), and
    /// what a slot weighs is summed from its triangles in the finished model.
    slots: std::cell::RefCell<Vec<made::Slot>>,
    /// The work spent asking a sculpt's triangles which primitive made them, against its own
    /// limit ([`crate::sdf::MAX_OWNER_BUILD_WORK`]): never against the build's.
    owner_work: std::cell::Cell<u64>,
    /// The outlines of the shape being built, until it is built and its surface known.
    making: std::cell::RefCell<Option<(&'static str, made::Views)>>,
    /// How deep the build is in what a boolean takes away: nothing there is recorded.
    cutting: std::cell::Cell<u32>,
    /// Whether a boolean, a sculpt or a generator was built (here or in an include): what a
    /// coarse rebuild of it costs is not known before it is made.
    procedural: std::cell::Cell<bool>,
    /// Far levels charged a simplification.
    simplified: std::cell::Cell<u64>,
    /// The coarse rebuild: 0 not made, 1 made whole, 2 stopped part way.
    coarse: std::cell::Cell<u8>,
    /// Every person the build made, by its shape's path (tests: what pins [`persons`] to it).
    #[cfg(test)]
    homos: std::cell::RefCell<Vec<(String, crate::homo::Homo)>>,
}

/// What follows the parts' meshes in a build ([`Tally::after`]).
#[derive(Clone, Copy, Debug, Default)]
struct After {
    /// The collider's charge for each vertex of the first level as assembled.
    per_point: u64,
    /// The recipe's levels of detail, and its paint edits.
    levels: u64,
    edits: u64,
}

/// A person whose grid a try of the build chose ([`Tally::chosen`]).
#[derive(Clone, Debug)]
struct Chosen {
    path: String,
    resolution: u32,
    /// The least grid it may be lowered to, and the meshings made for it so far.
    lowest: u32,
    meshings: u32,
}

/// Most notes the parts of one build add to its model's ([`Tally::note`]).
const MAX_BUILD_NOTES: usize = 16;

impl Tally {
    /// Something the model's notes are to say (past [`MAX_BUILD_NOTES`], not kept).
    fn note(&self, text: String) {
        let mut notes = self.notes.borrow_mut();
        if notes.len() < MAX_BUILD_NOTES {
            notes.push(text);
        }
    }

    /// The shape at `path` is built as `s`: what was noted of it is kept, and every triangle of
    /// `s` is its.
    fn made_now(&self, path: &str, s: &mut Shape) {
        let notes = self.round_notes.take();
        let views = self.making.take().map(|(what, views)| (what, crate::made::views(views))).filter(|(_, v)| !v.is_empty());
        if s.tris.is_empty() || (views.is_none() && notes.is_empty()) {
            return;
        }
        let mut records = self.made.borrow_mut();
        let mut slots = self.slots.borrow_mut();
        if records.len() >= crate::made::MAX_KEPT || slots.len() >= crate::made::MAX_SLOTS {
            // (Past what one build keeps: its round shapes are counted, not measured.)
            self.rounds_dropped.set(self.rounds_dropped.get() + notes.len());
        } else {
            // (A shape whose outlines are not kept, a cutter, still has a slot for its round
            // shapes: one that speaks for nothing in what the model is built of.)
            let what = views.as_ref().map_or_else(|| notes.first().map_or("", |n| n.what), |v| v.0);
            let speaks = views.is_some();
            slots.push(made::Slot { record: records.len() as u32, views: views.map(|v| v.1).unwrap_or_default(), speaks });
            records.push(made::Record { path: path.to_string(), what });
            let slot = slots.len() as u32 - 1;
            s.own(slot);
            drop((records, slots));
            for note in notes {
                let ring = note.ring.map(|sides| crate::facet::Ring::of(s, note.what, sides, note.radius));
                self.round_on(note, slot, ring, s.triangle_count() as u64, None);
            }
        }
    }

    /// A round shape's note, on its slot: the shape had `made` triangles as built.
    fn round_on(&self, note: crate::facet::Note, slot: u32, ring: Option<crate::facet::Ring>, made: u64, estimate: Option<&'static str>) {
        if !(note.turn_deg.is_finite() && note.radius.is_finite() && note.turn_deg > 0.0 && note.radius > 0.0) {
            return;
        }
        let record = self.slots.borrow().get(slot as usize).map_or(0, |s| s.record);
        let mut recs = self.rounds.borrow_mut();
        if recs.len() < crate::facet::MAX_RECS {
            let since = self.totals.borrow().len();
            recs.push(crate::facet::Rec { note, record, slot, ring, maps: vec![crate::facet::IDENTITY], many: None, displaced: 0.0, unknown: None, made, since, tight: None, share_max: made, estimate, work: 0 });
        } else {
            self.rounds_dropped.set(self.rounds_dropped.get() + 1);
        }
    }

    /// How many distinct points the triangles of each round shape's slot have in `s`, for every
    /// slot a round shape is on, in the order of their slots (none when nothing round was
    /// built).
    fn round_points(&self, s: &Shape) -> Vec<(u32, usize)> {
        let recs = self.rounds.borrow();
        if recs.is_empty() || s.owners.len() != s.tris.len() {
            return Vec::new();
        }
        let mut slots: Vec<u32> = recs.iter().map(|r| r.slot).collect();
        slots.sort_unstable();
        slots.dedup();
        let mut pts: Vec<(u32, [u32; 3])> = Vec::new();
        for (t, &o) in s.tris.iter().zip(&s.owners) {
            if slots.binary_search(&o).is_ok() {
                for &i in t {
                    // (A point is where it is: minus zero is zero.)
                    pts.push((o, s.positions[i as usize].map(|x| (x + 0.0).to_bits())));
                }
            }
        }
        pts.sort_unstable();
        pts.dedup();
        slots.iter().map(|&slot| (slot, pts.partition_point(|p| p.0 <= slot) - pts.partition_point(|p| p.0 < slot))).collect()
    }

    /// A check against the part's limit took in the triangles of a piece (`owners`), each
    /// counted `times` (the copies an op is about to make), in `checked` triangles in all:
    /// each round shape among them is charged its share (a sculpt's count makes its whole
    /// piece, so its share is the whole piece). `estimate`: why the piece's triangles at
    /// another count can only be estimated (a boolean's result).
    fn charged(&self, owners: &[u32], times: u64, checked: usize, estimate: Option<&'static str>) {
        let mut recs = self.rounds.borrow_mut();
        if recs.is_empty() || owners.is_empty() {
            return;
        }
        let top = recs.iter().map(|r| r.slot as usize).max().unwrap_or(0);
        let mut counts = vec![0u64; top + 1];
        for &o in owners {
            if let Some(c) = counts.get_mut(o as usize) {
                *c += 1;
            }
        }
        let all = owners.len() as u64;
        for r in recs.iter_mut() {
            let own = counts[r.slot as usize];
            if own == 0 {
                continue;
            }
            let share = if r.note.grows == crate::facet::Grows::Square { all } else { own };
            r.charge(share.saturating_mul(times), checked as u64, estimate);
        }
    }

    /// An operation on a piece whose triangles are `owners` was charged `units` of work (by
    /// the piece's vertices or triangles): each round shape among them is charged the whole,
    /// which its own share of them is at most.
    fn worked(&self, owners: &[u32], units: u64) {
        let mut recs = self.rounds.borrow_mut();
        if recs.is_empty() || owners.is_empty() || units == 0 {
            return;
        }
        let here = crate::facet::slots_in(owners);
        for r in recs.iter_mut().filter(|r| here.binary_search(&r.slot).is_ok()) {
            r.work = r.work.saturating_add(units);
        }
    }

    /// An operation did `mv` to the triangles of `owners` (a shape's): the round shapes among
    /// them carry it. Nothing to do when nothing round was built.
    fn moved(&self, owners: &[u32], mv: &crate::facet::Moved) {
        let mut recs = self.rounds.borrow_mut();
        if recs.is_empty() || owners.is_empty() {
            return;
        }
        let here = crate::facet::slots_in(owners);
        for r in recs.iter_mut().filter(|r| here.binary_search(&r.slot).is_ok()) {
            r.moved(mv);
        }
    }

    /// The sculpt at `path` is built as `s`: `views` holds each of its primitives' outlines (in
    /// the tree's depth-first order; none for one that does not add to it), and `of` says which
    /// primitive made each triangle of `s` ([`crate::shape::NO_OWNER`]: none, or not asked).
    /// `rounds` holds each primitive's round note (the same order; none for one with nothing
    /// round), and `views` is empty for a cutter, which is not what the model is built of:
    /// a primitive that is round has a slot even where it adds nothing (what a difference
    /// takes away leaves walls), one that speaks for nothing.
    fn made_sculpt(&self, path: &str, what: &'static str, views: Vec<Option<made::Views>>, rounds: Vec<Option<crate::facet::Note>>, of: &[u32], s: &mut Shape) {
        // (A cutter has no outlines: it speaks for nothing in what the model is built of.)
        let speaks = !views.is_empty();
        let mut records = self.made.borrow_mut();
        let mut slots = self.slots.borrow_mut();
        if records.len() >= crate::made::MAX_KEPT || of.len() != s.tris.len() {
            // (Its round primitives are counted, not measured.)
            self.rounds_dropped.set(self.rounds_dropped.get() + rounds.iter().flatten().count());
            return;
        }
        let record = records.len() as u32;
        let mut slot_of = vec![crate::shape::NO_OWNER; views.len().max(rounds.len())];
        let mut round_slots = Vec::new();
        for (i, slot) in slot_of.iter_mut().enumerate() {
            let v = if speaks { crate::made::views(views.get(i).cloned().flatten().unwrap_or_default()) } else { Vec::new() };
            let round = rounds.get(i).cloned().flatten();
            if (!v.is_empty() || round.is_some()) && slots.len() < crate::made::MAX_SLOTS {
                *slot = slots.len() as u32;
                slots.push(made::Slot { record, views: v.clone(), speaks: !v.is_empty() });
                if let Some(r) = round {
                    round_slots.push((r, *slot));
                }
            } else if round.is_some() {
                self.rounds_dropped.set(self.rounds_dropped.get() + 1);
            }
        }
        if slot_of.iter().all(|&x| x == crate::shape::NO_OWNER) {
            s.owners.clear();
            return;
        }
        records.push(made::Record { path: path.to_string(), what });
        s.owners = of.iter().map(|&p| slot_of.get(p as usize).copied().unwrap_or(crate::shape::NO_OWNER)).collect();
        drop((records, slots));
        for (note, slot) in round_slots {
            self.round_on(note, slot, None, s.triangle_count() as u64, Some(crate::facet::SCULPT_ESTIMATE));
        }
    }

    /// Which primitive made each triangle of a sculpt's mesh `shape`, asked as a build asks
    /// it: every triangle up to [`crate::sdf::MAX_OWNER_ASKED`], every so many past it, within
    /// what is left of the build's own limit for it ([`crate::sdf::MAX_OWNER_BUILD_WORK`]),
    /// which is spent.
    pub(crate) fn ask_owners(&self, tree: &crate::sdf::SdfNode, seed: u64, shape: &Shape) -> crate::sdf::Asked {
        let left = crate::sdf::MAX_OWNER_BUILD_WORK.saturating_sub(self.owner_work.get());
        let a = crate::sdf::primitive_of_triangles(tree, seed, shape, crate::sdf::MAX_OWNER_ASKED, left);
        self.owner_work.set(self.owner_work.get().saturating_add(a.work));
        a
    }

    /// The records made from `from` on were made inside an include at `at` (`parts[1].include`)
    /// of `asset`: their paths are written as an error's there are (`parts[1].include(gem).
    /// parts[0].shape`).
    fn made_included(&self, from: usize, at: &str, asset: &str) {
        for m in self.made.borrow_mut().iter_mut().skip(from) {
            m.path = format!("{at}({asset}).{}", m.path);
        }
    }

    /// What the model is built of, measured on its finished parts (`shapes`) against its
    /// finest level's `surface` ([`crate::made::gather`]).
    fn made_of(&self, shapes: &[&Shape], surface: f32) -> (Vec<crate::Made>, f32) {
        crate::made::gather(&self.made.take(), &self.slots.take(), shapes, surface)
    }

    /// Whether a piece of `old` triangles may become `new` (the part and model limits), and the
    /// model's triangles then; nothing is recorded.
    fn would_grow(&self, path: &str, old: usize, new: usize) -> Result<usize, RecipeError> {
        if new > MAX_PART_TRIANGLES {
            return Err(e(path, ErrorCode::Limit, format!("this would make a part of {new} triangles; at most {MAX_PART_TRIANGLES}"))
                .with_numbers(new as f64, MAX_PART_TRIANGLES as f64));
        }
        let total = self.triangles.get() - old.min(self.triangles.get()) + new;
        if total > MAX_MODEL_TRIANGLES {
            return Err(e(path, ErrorCode::Limit, format!("this would make the model {total} triangles; at most {MAX_MODEL_TRIANGLES}"))
                .with_numbers(total as f64, MAX_MODEL_TRIANGLES as f64));
        }
        Ok(total)
    }

    /// A piece of `old` triangles is about to become `new`: fail before allocating if that
    /// breaks the part or model limit, else record it.
    fn grow(&self, path: &str, old: usize, new: usize) -> Result<(), RecipeError> {
        let total = self.would_grow(path, old, new)?;
        self.triangles.set(total);
        if !self.rounds.borrow().is_empty() {
            self.totals.borrow_mut().push(total as u64);
        }
        Ok(())
    }

    /// Replaces a prediction with the count actually built (never more than predicted).
    fn settle(&self, predicted: usize, actual: usize) {
        self.triangles.set(self.triangles.get() - predicted.min(self.triangles.get()) + actual);
    }

    fn include(&self, path: &str) -> Result<(), RecipeError> {
        let n = self.includes.get() + 1;
        if n > MAX_INCLUDES {
            return Err(e(path, ErrorCode::Limit, format!("more than {MAX_INCLUDES} include expansions in one build")).with_numbers(n as f64, MAX_INCLUDES as f64));
        }
        self.includes.set(n);
        Ok(())
    }
}

fn hash_collider(h: &mut StableHasher, c: &Collider) {
    let v3 = |h: &mut StableHasher, v: &V3| v.iter().for_each(|x| h.write_f32(*x));
    match c {
        Collider::None => h.write_u8(0),
        Collider::Aabb { min, max } => {
            h.write_u8(1);
            v3(h, min);
            v3(h, max);
        }
        Collider::Capsule { a, b, radius } => {
            h.write_u8(2);
            v3(h, a);
            v3(h, b);
            h.write_f32(*radius);
        }
        Collider::ConvexHull { points, indices } => {
            h.write_u8(3);
            points.iter().for_each(|p| v3(h, p));
            indices.iter().for_each(|i| h.write_u32(*i));
        }
    }
}

/// What a coarse far level is (model_build notes say when one was used).
pub const COARSE_NOTE: &str = "the recipe rebuilt coarse (no bevels, about half the segments and sides, no subdivision or displacement)";

/// The recipe rebuilt coarse ([`Ctx::coarse`]) as a far level, when it has the same parts as
/// `built` and keeps LOD 0's bounds and volume within the auto-LOD tolerances (the model's
/// bounds within [`lod::MODEL_BOUNDS_TOLERANCE`] of its size, a closed model's volume within
/// [`lod::VOLUME_TOLERANCE`]); `None` otherwise.
/// [`coarse_level`] computed on first use and kept.
#[derive(Default)]
struct CoarseOnce(Option<Option<MeshData>>);

impl CoarseOnce {
    #[allow(clippy::too_many_arguments)]
    fn get_or_init(&mut self, recipe: &Recipe, params: &BuildParams, seed: u64, built: &[BuiltPart], part_names: &[String], skin: Option<(&Rig, &[Binding])>, lod0: &MeshData, main: &Tally, cache: Option<&stage_cache::StageCache>) -> Result<Option<MeshData>, RecipeError> {
        if self.0.is_none() {
            self.0 = Some(coarse_level(recipe, params, seed, built, part_names, skin, lod0, main, cache)?);
        }
        Ok(self.0.as_ref().and_then(|m| m.clone()))
    }
}

/// `main`: the build's tally; the coarse rebuild continues its work budget and what it spends
/// is added back (its triangles are counted apart).
#[allow(clippy::too_many_arguments)]
fn coarse_level(recipe: &Recipe, params: &BuildParams, seed: u64, built: &[BuiltPart], part_names: &[String], skin: Option<(&Rig, &[Binding])>, lod0: &MeshData, main: &Tally, cache: Option<&stage_cache::StageCache>) -> Result<Option<MeshData>, RecipeError> {
    let mut stack = vec![recipe.name.clone()];
    let tally = Tally::default();
    tally.work.set(main.work.get());
    *tally.coarse_from.borrow_mut() = main.chosen_res.borrow().clone();
    let rebuilt = build_parts(recipe, params.values, seed, params, &mut stack, &tally, true, cache);
    main.work.set(tally.work.get());
    main.coarse.set(if rebuilt.is_ok() { 1 } else { 2 });
    // A cancelled build stops here rather than going on without its coarse level.
    charge(main, "lods", 0)?;
    let Ok((coarse, _)) = rebuilt else {
        return Ok(None);
    };
    charge(main, "lods", coarse.iter().map(|c| c.shape.positions.len() as u64).sum::<u64>() * crate::work::ASSEMBLE_VERTEX)?;
    if coarse.len() != built.len() {
        return Ok(None);
    }
    let pairs: Vec<(&Shape, &BuiltPart)> = coarse.iter().map(|c| &c.shape).zip(built).collect();
    let mesh = assemble(&pairs, skin, main, "lods", false, Some(part_names))?;
    if mesh.validate().is_err() {
        return Ok(None);
    }
    let (a, b) = (mesh.bounds(), lod0.bounds());
    let size = b.size();
    let tol = lod::MODEL_BOUNDS_TOLERANCE * size[0].max(size[1]).max(size[2]);
    if (0..3).any(|k| (a.min[k] - b.min[k]).abs() > tol || (a.max[k] - b.max[k]).abs() > tol) {
        return Ok(None);
    }
    let (v0, v) = (lod0.signed_volume(), mesh.signed_volume());
    if v0 > 1e-9 && !(v >= lod::VOLUME_TOLERANCE.0 * v0 && v <= lod::VOLUME_TOLERANCE.1 * v0) {
        return Ok(None);
    }
    Ok(Some(mesh))
}

/// Deferred procedural UV-atlas or `pilus` strand-card bake attached to a [`BuiltPart`].
///
/// Executed once in [`bake_pending_atlases`] AFTER all `part.ops`, `recipe.finish`, and
/// `apply_paint` edits have finished — so paint edits and tints are baked cleanly into the atlas,
/// topology-changing ops automatically invalidate stale `tri_uvs`, and `MAX_BUILD_WORK` /
/// `MAX_MODEL_GPU_BYTES` are enforced BEFORE any texel work runs.
#[derive(Clone, Debug)]
enum PendingAtlas {
    HumanSkin {
        path: String,
        part_name: String,
        base_material: String,
        skin_base: Rgba,
        lip_color: Rgba,
        style_anime: bool,
        stubble: f32,
        landmarks: Vec<crate::atlas_bake::AtlasLandmark>,
        size: u32,
        seed: u64,
    },
    HumanEyes {
        path: String,
        part_name: String,
        iris_color: Rgba,
        sclera_color: Rgba,
        iris_ratio: f32,
        size: u32,
        seed: u64,
    },
    CreatureCoat {
        path: String,
        part_name: String,
        base_material: String,
        coat_kind: crate::atlas_bake::CoatKind,
        size: u32,
        seed: u64,
    },
    PilusCards {
        path: String,
        part_name: String,
        base_material: String,
        spec: crate::pilus::CardTextureSpec,
    },
    PilusMass {
        path: String,
        part_name: String,
        base_material: String,
        spec: crate::pilus::MassTextureSpec,
    },
}

/// One built part, before meshing.
#[derive(Clone, Debug)]
struct BuiltPart {
    shape: Shape,
    material: String,
    smooth_angle: f32,
    lod_detail: f32,
    /// Bone names from the (top-level) part that produced this piece.
    bones: Vec<String>,
    blend: Option<f32>,
    /// Box-projected UVs at this many metres per repeat (textured parts).
    uv_scale: Option<f32>,
    /// Face-varying seam-clean corner UVs aligned 1:1 with `shape.tris` (anatomical UV atlases).
    tri_uvs: Option<std::sync::Arc<Vec<[[f32; 2]; 3]>>>,
    /// Per-triangle semantic anatomical loop provenance tags aligned 1:1 with `shape.tris`.
    tri_loops: Option<std::sync::Arc<Vec<Option<String>>>>,
    /// Optional deferred atlas / strand-card bake resolved after `part.ops`, `finish`, and `apply_paint`.
    pending_atlas: Option<PendingAtlas>,
    /// How its points are joined when it is meshed (a tree's wood asks for the exact weld only).
    weld: crate::shape::Weld,
    /// A body's field, where this part is one: its mesh's vertex normals are the field's.
    field: Option<FieldNormals>,
    /// A person's skin binding (`homo`), where this part is one on a rigged recipe: every LOD's
    /// vertices bind via [`crate::cutis::bind_positions`].
    homo_skin: Option<HomoSkin>,
    /// Analytical skin weights from [`crate::homo::caput`] (`homo_head`), [`crate::homo::forma`]
    /// (`homo_body`), [`crate::nervus::planum_data`] (`body_plan`), or [`crate::pilus`] (`pilus`),
    /// transferred by exact position on LOD0 and an adaptive nearest-vertex spatial grid on simplified LODs.
    analytic_skin: Option<AnalyticSkin>,
    /// Analytical per-vertex UVs & strand-flow tangents (used by `pilus`), transferred identically
    /// to [`AnalyticSkin`] and transformed across rigid part/finish ops.
    analytic_attrs: Option<AnalyticAttrs>,
    /// True for `homo_body` / `homo_head` and their generated eye/teeth sub-parts (used to isolate
    /// the Stage-4a body-only FACS sub-mesh during `lod0` assembly).
    is_human_facs_body: bool,
}

/// Inverse cofactor matrix + determinant of an [`Affine`] in `f64`, or `None` if singular.
fn invert_affine_f64(a: &Affine) -> Option<([f64; 3], [[f64; 3]; 3], f64)> {
    let col = a.cols.map(|c| c.map(f64::from));
    let cross = |u: [f64; 3], v: [f64; 3]| [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
    let dot = |u: [f64; 3], v: [f64; 3]| u[0] * v[0] + u[1] * v[1] + u[2] * v[2];
    let cof = [cross(col[1], col[2]), cross(col[2], col[0]), cross(col[0], col[1])];
    let det = dot(col[0], cof[0]);
    if det.is_nan() || det.abs() <= 1e-12 {
        return None;
    }
    Some((a.t.map(f64::from), cof, det))
}

/// A person's skin binding kept with its part (`homo`): every level's vertices bind to the 18-bone
/// human rig via [`crate::cutis::bind_positions`] on the person's field and joint widths. `to_part`
/// tracks rigid ops and recipe `finish` transforms via [`follow_field`].
#[derive(Clone, Debug)]
struct HomoSkin {
    flesh: std::sync::Arc<crate::caro::Flesh>,
    map: std::sync::Arc<Vec<usize>>,
    tree: std::sync::Arc<crate::cutis::Tree>,
    to_part: Affine,
}

impl HomoSkin {
    fn bind(&self, positions: &[V3], tally: &Tally, path: &str) -> Result<crate::cutis::BoundSkin, RecipeError> {
        charge(tally, path, crate::cutis::bind_positions_work(positions.len()))?;
        let map_err = |er: crate::cutis::CutisError| {
            let code = if matches!(er.code, "cancelled" | "work_limit") { ErrorCode::Limit } else { ErrorCode::InvalidRig };
            e(path, code, er.to_string())
        };
        if self.to_part == Affine::IDENTITY {
            return crate::cutis::bind_positions(positions, &self.flesh, &self.map, &self.tree).map_err(map_err);
        }
        let Some((t, cof, det)) = invert_affine_f64(&self.to_part) else {
            return crate::cutis::bind_positions(positions, &self.flesh, &self.map, &self.tree).map_err(map_err);
        };
        let dot = |u: [f64; 3], v: [f64; 3]| u[0] * v[0] + u[1] * v[1] + u[2] * v[2];
        let field_pos: Vec<V3> = positions
            .iter()
            .map(|y| {
                let d = [f64::from(y[0]) - t[0], f64::from(y[1]) - t[1], f64::from(y[2]) - t[2]];
                [(dot(cof[0], d) / det) as f32, (dot(cof[1], d) / det) as f32, (dot(cof[2], d) / det) as f32]
            })
            .collect();
        crate::cutis::bind_positions(&field_pos, &self.flesh, &self.map, &self.tree).map_err(map_err)
    }
}

/// Generalized analytical per-vertex skinning supporting arbitrary bone hierarchies up to
/// [`MAX_BONES`] (used by `homo_head`, `homo_body`, and species-agnostic `body_plan`).
///
/// Maps LOD0 vertices by exact canonical position and simplified QEM LOD1/LOD2 vertices via a
/// lazy scale-adaptive spatial grid, while tracking rigid part and recipe `finish` transforms
/// through `to_part`.
#[derive(Clone, Debug)]
struct AnalyticSkin {
    source_bones: std::sync::Arc<Vec<String>>,
    /// Parent index inside `source_bones` for each source bone (used to fold omitted leaf bones
    /// onto their nearest surviving non-root ancestor when a recipe uses a simplified rig).
    source_parents: std::sync::Arc<Vec<Option<usize>>>,
    positions: std::sync::Arc<Vec<V3>>,
    joints: std::sync::Arc<Vec<[u8; 4]>>,
    weights: std::sync::Arc<Vec<[u8; 4]>>,
    to_part: Affine,
    /// When `true` (e.g. `pilus` hair/fur), omitted leaf bones always fold onto their nearest
    /// surviving host ancestor even if fewer than half the leaf bones exist in `rig`.
    always_fold: bool,
}

/// Analytical per-vertex UVs and root-to-tip strand-flow tangents carried alongside a part.
#[derive(Clone, Debug)]
struct AnalyticAttrs {
    positions: std::sync::Arc<Vec<V3>>,
    uvs: std::sync::Arc<Vec<[f32; 2]>>,
    tangents: std::sync::Arc<Vec<[f32; 4]>>,
    to_part: Affine,
}

impl AnalyticAttrs {
    fn apply(&self, mesh: &mut MeshData) {
        if self.positions.is_empty() || self.positions.len() != self.uvs.len() || self.positions.len() != self.tangents.len() {
            return;
        }
        let mirror = self.to_part.determinant() < 0.0;
        let mut world_pos: Vec<V3> = Vec::with_capacity(self.positions.len());
        let mut exact: BTreeMap<[u32; 3], usize> = BTreeMap::new();
        let mut bmin = [f32::INFINITY; 3];
        let mut bmax = [f32::NEG_INFINITY; 3];
        for (i, &p) in self.positions.iter().enumerate() {
            let wp = crate::shape::canon(if self.to_part == Affine::IDENTITY { p } else { self.to_part.apply_point(p) });
            for k in 0..3 {
                bmin[k] = bmin[k].min(wp[k]);
                bmax[k] = bmax[k].max(wp[k]);
            }
            world_pos.push(wp);
            exact.entry([wp[0].to_bits(), wp[1].to_bits(), wp[2].to_bits()]).or_insert(i);
        }
        let extent = (bmax[0] - bmin[0]).max(bmax[1] - bmin[1]).max(bmax[2] - bmin[2]);
        let cell = if extent.is_finite() && extent > 0.0 { (extent / 32.0).max(0.005) } else { 0.05 };
        let inv_cell = 1.0 / cell;
        let cell_of = |p: V3| -> (i32, i32, i32) {
            (dmath::floor(p[0] * inv_cell) as i32, dmath::floor(p[1] * inv_cell) as i32, dmath::floor(p[2] * inv_cell) as i32)
        };
        let mut grid: Option<BTreeMap<(i32, i32, i32), Vec<usize>>> = None;
        let mut out_uv = Vec::with_capacity(mesh.positions.len());
        let mut out_tan = Vec::with_capacity(mesh.positions.len());
        for &p in &mesh.positions {
            let cp = crate::shape::canon(p);
            let idx = if let Some(&i) = exact.get(&[cp[0].to_bits(), cp[1].to_bits(), cp[2].to_bits()]) {
                i
            } else {
                let g = grid.get_or_insert_with(|| {
                    let mut m: BTreeMap<(i32, i32, i32), Vec<usize>> = BTreeMap::new();
                    for (i, &wp) in world_pos.iter().enumerate() {
                        m.entry(cell_of(wp)).or_default().push(i);
                    }
                    m
                });
                let (cx, cy, cz) = cell_of(cp);
                let mut best: Option<(usize, f32)> = None;
                for radius in [1i32, 2i32] {
                    for dx in -radius..=radius {
                        for dy in -radius..=radius {
                            for dz in -radius..=radius {
                                if let Some(bucket) = g.get(&(cx + dx, cy + dy, cz + dz)) {
                                    for &i in bucket {
                                        let wp = world_pos[i];
                                        let d2 = (cp[0] - wp[0]) * (cp[0] - wp[0]) + (cp[1] - wp[1]) * (cp[1] - wp[1]) + (cp[2] - wp[2]) * (cp[2] - wp[2]);
                                        if best.is_none_or(|(_, bd2)| d2 < bd2) {
                                            best = Some((i, d2));
                                        }
                                    }
                                }
                            }
                        }
                    }
                    if best.is_some() {
                        break;
                    }
                }
                match best {
                    Some((i, _)) => i,
                    None => {
                        let mut bi = 0usize;
                        let mut bd2 = f32::INFINITY;
                        for (i, &wp) in world_pos.iter().enumerate() {
                            let d2 = (cp[0] - wp[0]) * (cp[0] - wp[0]) + (cp[1] - wp[1]) * (cp[1] - wp[1]) + (cp[2] - wp[2]) * (cp[2] - wp[2]);
                            if d2 < bd2 {
                                bd2 = d2;
                                bi = i;
                            }
                        }
                        bi
                    }
                }
            };
            out_uv.push(self.uvs[idx]);
            let tg = if self.to_part == Affine::IDENTITY {
                self.tangents[idx]
            } else {
                crate::mesh::transform_tangent(&self.to_part, self.tangents[idx], mirror)
            };
            out_tan.push(tg);
        }
        mesh.uvs = out_uv;
        mesh.tangents = out_tan;
    }
}

impl AnalyticSkin {
    fn bind(&self, positions: &[V3], rig: &Rig) -> Option<crate::cutis::BoundSkin> {
        if self.positions.is_empty()
            || self.source_bones.is_empty()
            || self.source_bones.len() > MAX_BONES
            || rig.bones.len() > MAX_BONES
            || self.positions.len() != self.joints.len()
            || self.positions.len() != self.weights.len()
        {
            return None;
        }
        let mut direct: Vec<Option<usize>> = Vec::with_capacity(self.source_bones.len());
        let mut matched_non_root = 0usize;
        let mut total_non_root = 0usize;
        for (i, name) in self.source_bones.iter().enumerate() {
            let found = rig.find(name);
            if i > 0 {
                total_non_root += 1;
                if found.is_some() {
                    matched_non_root += 1;
                }
            }
            direct.push(found);
        }
        let mut used = vec![false; self.source_bones.len()];
        for (js, ws) in self.joints.iter().zip(self.weights.iter()) {
            for (&b, &w) in js.iter().zip(ws) {
                if w > 0 && (b as usize) < used.len() {
                    used[b as usize] = true;
                }
            }
        }
        let mut bone_map: Vec<u8> = Vec::with_capacity(self.source_bones.len());
        let allow_ancestor_fold =
            total_non_root > 0 && (self.always_fold || matched_non_root * 2 >= total_non_root);
        for (i, name) in self.source_bones.iter().enumerate() {
            let idx = if let Some(b) = direct[i] {
                b
            } else if !used[i] {
                // Unused source bones (e.g. `chest` on a 3-bone `homo_head` rig or `tail_base` on
                // a bird/tailless rig) carry zero vertex weights and must not reject analytic skinning.
                0
            } else if i == 0 && name == "root" && allow_ancestor_fold {
                0
            } else if name == "jaw" {
                rig.find("head")?
            } else if allow_ancestor_fold && self.source_parents.len() == self.source_bones.len() {
                let mut cur = self.source_parents[i];
                let mut hit = None;
                let mut hops = 0usize;
                while let Some(p) = cur {
                    if hops >= self.source_bones.len() {
                        break;
                    }
                    if let Some(b) = direct.get(p).copied().flatten() {
                        hit = Some(b);
                        break;
                    }
                    if p == 0 {
                        if self.always_fold {
                            hit = Some(0);
                        }
                        break;
                    }
                    cur = self.source_parents.get(p).copied().flatten();
                    hops += 1;
                }
                hit?
            } else {
                return None;
            };
            bone_map.push(idx as u8);
        }
        let fallback_bone = bone_map.get(1).copied().unwrap_or(bone_map[0]);
        let remap = |b: u8| bone_map.get(b as usize).copied().unwrap_or(fallback_bone);
        let remap_pair = |joints: [u8; 4], weights: [u8; 4]| -> ([u8; 4], [u8; 4]) {
            let mut merged: [(u8, u16); 4] = [(0, 0); 4];
            let mut n = 0usize;
            for (&b, &w) in joints.iter().zip(&weights) {
                if w == 0 {
                    continue;
                }
                let rb = remap(b);
                if let Some(slot) = merged[..n].iter_mut().find(|(mb, _)| *mb == rb) {
                    slot.1 += u16::from(w);
                } else if n < 4 {
                    merged[n] = (rb, u16::from(w));
                    n += 1;
                }
            }
            if n == 0 {
                return ([fallback_bone, 0, 0, 0], [255, 0, 0, 0]);
            }
            merged[..n].sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
            let mut oj = [0u8; 4];
            let mut ow = [0u8; 4];
            let mut sum = 0u16;
            for (k, &(b, w)) in merged[..n].iter().enumerate() {
                let q = w.min(255) as u8;
                oj[k] = b;
                ow[k] = q;
                sum += u16::from(q);
            }
            if sum != 255 {
                let diff = 255i32 - i32::from(sum);
                ow[0] = (i32::from(ow[0]) + diff).clamp(1, 255) as u8;
            }
            (oj, ow)
        };
        let mut world_pos: Vec<V3> = Vec::with_capacity(self.positions.len());
        let mut remapped: Vec<([u8; 4], [u8; 4])> = Vec::with_capacity(self.positions.len());
        let mut exact: BTreeMap<[u32; 3], ([u8; 4], [u8; 4])> = BTreeMap::new();
        let mut bmin = [f32::INFINITY; 3];
        let mut bmax = [f32::NEG_INFINITY; 3];
        for i in 0..self.positions.len() {
            let wp = crate::shape::canon(if self.to_part == Affine::IDENTITY { self.positions[i] } else { self.to_part.apply_point(self.positions[i]) });
            for k in 0..3 {
                bmin[k] = bmin[k].min(wp[k]);
                bmax[k] = bmax[k].max(wp[k]);
            }
            let pair = remap_pair(self.joints[i], self.weights[i]);
            world_pos.push(wp);
            remapped.push(pair);
            let key = [wp[0].to_bits(), wp[1].to_bits(), wp[2].to_bits()];
            exact.insert(key, pair);
        }
        // Lazy scale-adaptive uniform spatial grid for simplified QEM LOD1/LOD2 vertices that miss exact lookup.
        let extent = (bmax[0] - bmin[0]).max(bmax[1] - bmin[1]).max(bmax[2] - bmin[2]);
        let cell = if extent.is_finite() && extent > 0.0 { (extent / 32.0).max(0.005) } else { 0.05 };
        let inv_cell = 1.0 / cell;
        let cell_of = |p: V3| -> (i32, i32, i32) {
            (dmath::floor(p[0] * inv_cell) as i32, dmath::floor(p[1] * inv_cell) as i32, dmath::floor(p[2] * inv_cell) as i32)
        };
        let mut grid: Option<BTreeMap<(i32, i32, i32), Vec<usize>>> = None;
        let mut out_j = Vec::with_capacity(positions.len());
        let mut out_w = Vec::with_capacity(positions.len());
        for &p in positions {
            let cp = crate::shape::canon(p);
            let key = [cp[0].to_bits(), cp[1].to_bits(), cp[2].to_bits()];
            if let Some(&(j, w)) = exact.get(&key) {
                out_j.push(j);
                out_w.push(w);
                continue;
            }
            let g = grid.get_or_insert_with(|| {
                let mut m: BTreeMap<(i32, i32, i32), Vec<usize>> = BTreeMap::new();
                for (i, &wp) in world_pos.iter().enumerate() {
                    m.entry(cell_of(wp)).or_default().push(i);
                }
                m
            });
            let (cx, cy, cz) = cell_of(cp);
            let mut best: Option<(usize, f32)> = None;
            for radius in [1i32, 2i32] {
                for dx in -radius..=radius {
                    for dy in -radius..=radius {
                        for dz in -radius..=radius {
                            if let Some(bucket) = g.get(&(cx + dx, cy + dy, cz + dz)) {
                                for &i in bucket {
                                    let wp = world_pos[i];
                                    let d2 = (cp[0] - wp[0]) * (cp[0] - wp[0]) + (cp[1] - wp[1]) * (cp[1] - wp[1]) + (cp[2] - wp[2]) * (cp[2] - wp[2]);
                                    if best.is_none_or(|(_, bd2)| d2 < bd2) {
                                        best = Some((i, d2));
                                    }
                                }
                            }
                        }
                    }
                }
                if best.is_some() {
                    break;
                }
            }
            let best_i = match best {
                Some((i, _)) => i,
                None => {
                    let mut bi = 0usize;
                    let mut bd2 = f32::INFINITY;
                    for (i, &wp) in world_pos.iter().enumerate() {
                        let d2 = (cp[0] - wp[0]) * (cp[0] - wp[0]) + (cp[1] - wp[1]) * (cp[1] - wp[1]) + (cp[2] - wp[2]) * (cp[2] - wp[2]);
                        if d2 < bd2 {
                            bd2 = d2;
                            bi = i;
                        }
                    }
                    bi
                }
            };
            let (j, w) = remapped[best_i];
            out_j.push(j);
            out_w.push(w);
        }
        Some((out_j, out_w))
    }
}

/// A body's field kept with its part (DISTANCE_FIELDS.md 7.10): every level's vertex normals
/// are the field's slope at the vertex, not its faces'. `to_part` is the transform from the
/// field's frame to the part's, the part's operations and the recipe's `finish` as they are
/// followed ([`Ctx::terrain_transform`]); where one cannot be followed (anything but a move,
/// a turn, a scale or a mirror), the part keeps its faces' normals.
#[derive(Clone, Debug)]
struct FieldNormals {
    flesh: std::sync::Arc<crate::caro::Flesh>,
    to_part: Affine,
    all_lods: bool,
}

impl FieldNormals {
    /// The field's normals on `m`'s vertices, and its tangents (where it has any) made square
    /// to them again. Charged to `tally` before it is done ([`crate::work`]): finding the parts
    /// near every vertex first, then each vertex's six samples over its list before they are
    /// taken; past the build's work it fails as any build does, at `path`.
    fn shade(&self, m: &mut MeshData, tally: &Tally, path: &str) -> Result<(), RecipeError> {
        charge(tally, path, (m.positions.len() as u64).saturating_mul(crate::sdf::body_normal_near_cost(&self.flesh)))?;
        let Some((t, cof, det)) = invert_affine_f64(&self.to_part) else {
            return Ok(());
        };
        let a = &self.to_part;
        let dot = |u: [f64; 3], v: [f64; 3]| u[0] * v[0] + u[1] * v[1] + u[2] * v[2];
        let mut near = Vec::new();
        for (i, y) in m.positions.iter().enumerate() {
            let d = [f64::from(y[0]) - t[0], f64::from(y[1]) - t[1], f64::from(y[2]) - t[2]];
            let x = [dot(cof[0], d) / det, dot(cof[1], d) / det, dot(cof[2], d) / det];
            self.flesh.normal_near(x, &mut near);
            charge(tally, path, crate::sdf::body_normal_cost(&self.flesh, &near))?;
            if let Some(g) = self.flesh.normal_among(x, &near) {
                m.normals[i] = a.apply_normal(g);
            }
        }
        for (t, n) in m.tangents.iter_mut().zip(&m.normals) {
            let along = t[0] * n[0] + t[1] * n[1] + t[2] * n[2];
            let s = math3::normalize([t[0] - along * n[0], t[1] - along * n[1], t[2] - along * n[2]]);
            (t[0], t[1], t[2]) = (s[0], s[1], s[2]);
        }
        Ok(())
    }
}

/// Meshes every part and merges them by material. With a rig, each part's vertices are bound
/// to its bones (`skin.1[k]` belongs to `parts[k]`). A body's normals are charged to `tally`
/// ([`FieldNormals::shade`], at `path`).
fn assemble(parts: &[(&Shape, &BuiltPart)], skin: Option<(&Rig, &[Binding])>, tally: &Tally, path: &str, shade_field: bool, part_names: Option<&[String]>) -> Result<MeshData, RecipeError> {
    Ok(assemble_counted(parts, skin, tally, path, shade_field, part_names)?.0)
}

/// Generates deterministic orthonormal MikkTSpace-style tangents from `m.positions`, `m.normals`,
/// `m.uvs`, and `m.indices` so merging a part without explicit tangents alongside a tangent-carrying
/// part (such as `pilus` strand-flow hair/fur) never leaves zero vectors in `MeshData::tangents`.
fn fill_uv_tangents(m: &mut MeshData) {
    let n = m.positions.len();
    let mut acc_t = vec![[0.0f32; 3]; n];
    let mut acc_b = vec![[0.0f32; 3]; n];
    if m.uvs.len() == n {
        for tri in m.indices.as_chunks::<3>().0 {
            let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
            let e1 = math3::sub(m.positions[i1], m.positions[i0]);
            let e2 = math3::sub(m.positions[i2], m.positions[i0]);
            let du1 = m.uvs[i1][0] - m.uvs[i0][0];
            let dv1 = m.uvs[i1][1] - m.uvs[i0][1];
            let du2 = m.uvs[i2][0] - m.uvs[i0][0];
            let dv2 = m.uvs[i2][1] - m.uvs[i0][1];
            let det = du1 * dv2 - du2 * dv1;
            if det.abs() <= 1e-10 {
                continue;
            }
            // Match `specula-gpu/src/material.rs::generate_tangents`: sign-only area weighting so
            // tiny triangles (nostrils, eyelid rims) never dominate neighbouring vertices, and
            // `+1` / `-1` bitangent handedness matching `b_neg_v = cross(n, t) * sign` in `mesh_frag.spesh`.
            let s = det.signum();
            let t = [
                (e1[0] * dv2 - e2[0] * dv1) * s,
                (e1[1] * dv2 - e2[1] * dv1) * s,
                (e1[2] * dv2 - e2[2] * dv1) * s,
            ];
            let b = [
                (e2[0] * du1 - e1[0] * du2) * s,
                (e2[1] * du1 - e1[1] * du2) * s,
                (e2[2] * du1 - e1[2] * du2) * s,
            ];
            for idx in [i0, i1, i2] {
                for k in 0..3 {
                    acc_t[idx][k] += t[k];
                    acc_b[idx][k] += b[k];
                }
            }
        }
    }
    m.tangents = Vec::with_capacity(n);
    for i in 0..n {
        let nrm = m.normals[i];
        let t = acc_t[i];
        let ortho = math3::sub(t, math3::scale(nrm, math3::dot(nrm, t)));
        let dir = if math3::length(ortho) > 1e-6 {
            math3::normalize(ortho)
        } else {
            let ref_axis = if nrm[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
            math3::normalize(math3::cross(ref_axis, nrm))
        };
        let handed = if math3::dot(math3::cross(nrm, dir), acc_b[i]) > 0.0 { -1.0 } else { 1.0 };
        m.tangents.push([dir[0], dir[1], dir[2], handed]);
    }
}

/// Partitions a post-LOD closed `Shape` strictly by explicit `TAG_ORAL` and `TAG_NAIL`,
/// returning `(outer_shape, oral_shape, nail_shape)` while preserving shared boundary vertex
/// positions verbatim so `MeshData::open_edge_count() == 0` across every LOD and dark skin tones
/// or finger/toe skin texels are never misclassified.
fn partition_by_surface_tags(shape: &Shape) -> Option<(Shape, Option<Shape>, Option<Shape>)> {
    let has_oral = shape.tags.contains(&crate::shape::TAG_ORAL);
    let has_nail = shape.tags.contains(&crate::shape::TAG_NAIL);
    if !has_oral && !has_nail {
        return None;
    }
    let has_zones = shape.zones.len() == shape.tris.len();
    let mut oral_tris = Vec::new();
    let mut nail_tris = Vec::new();
    let mut outer_tris = Vec::new();
    for (ti, &t) in shape.tris.iter().enumerate() {
        let tag = shape.tags.get(ti).copied().unwrap_or(crate::shape::TAG_FACE);
        let zone = if has_zones { shape.zones[ti] } else { crate::shape::ZONE_NONE };
        if tag == crate::shape::TAG_ORAL {
            oral_tris.push((t, tag, zone));
        } else if tag == crate::shape::TAG_NAIL {
            nail_tris.push((t, tag, zone));
        } else {
            outer_tris.push((t, tag, zone));
        }
    }
    if outer_tris.is_empty() || (oral_tris.is_empty() && nail_tris.is_empty()) {
        return None;
    }
    let build_sub = |tris: &[([u32; 3], u8, u16)]| -> Shape {
        let mut remap = vec![u32::MAX; shape.positions.len()];
        let mut positions = Vec::new();
        let mut colors = Vec::new();
        let mut out_t = Vec::with_capacity(tris.len());
        let mut out_tags = Vec::with_capacity(tris.len());
        let mut out_zones = if has_zones { Vec::with_capacity(tris.len()) } else { Vec::new() };
        for &(t, tag, zone) in tris {
            let mut nt = [0u32; 3];
            for k in 0..3 {
                let oi = t[k] as usize;
                let ni = if remap[oi] == u32::MAX {
                    let idx = positions.len() as u32;
                    remap[oi] = idx;
                    positions.push(shape.positions[oi]);
                    colors.push(shape.colors[oi]);
                    idx
                } else {
                    remap[oi]
                };
                nt[k] = ni;
            }
            out_t.push(nt);
            out_tags.push(tag);
            if has_zones {
                out_zones.push(zone);
            }
        }
        Shape { positions, colors, tris: out_t, tags: out_tags, bevel_tint: shape.bevel_tint, owners: Vec::new(), zones: out_zones }
    };
    Some((
        build_sub(&outer_tris),
        (!oral_tris.is_empty()).then(|| build_sub(&oral_tris)),
        (!nail_tris.is_empty()).then(|| build_sub(&nail_tris)),
    ))
}

/// Partitions a post-LOD `build_teeth` [`Shape`] into `(enamel_shape, gingiva_tongue_shape)` by
/// explicit triangle tag (`TAG_FACE` enamel vs `TAG_ORAL` gingiva/tongue) when present, falling
/// back to vertex-color chromaticity for legacy untagged arches while preserving shared cervical
/// boundary vertex positions verbatim (`open_edge_count() == 0` across every LOD).
fn partition_teeth_enamel_vs_gingiva(shape: &Shape) -> Option<(Shape, Shape)> {
    let has_zones = shape.zones.len() == shape.tris.len();
    let has_explicit_tags =
        shape.tags.contains(&crate::shape::TAG_FACE) && shape.tags.contains(&crate::shape::TAG_ORAL);
    let is_enamel_vert = |vi: usize| -> bool {
        let c = shape.colors.get(vi).copied().unwrap_or([0.0; 4]);
        c[0] >= 0.18 && c[1] >= 0.14 && c[0] <= c[1] * 1.38
    };
    let mut enamel_tris = Vec::new();
    let mut gum_tris = Vec::new();
    for (ti, &t) in shape.tris.iter().enumerate() {
        let tag = shape.tags.get(ti).copied().unwrap_or(crate::shape::TAG_ORAL);
        let zone = if has_zones { shape.zones[ti] } else { crate::shape::ZONE_NONE };
        let is_enamel = if has_explicit_tags {
            tag == crate::shape::TAG_FACE
        } else {
            let en_votes = usize::from(is_enamel_vert(t[0] as usize))
                + usize::from(is_enamel_vert(t[1] as usize))
                + usize::from(is_enamel_vert(t[2] as usize));
            en_votes >= 2
        };
        if is_enamel {
            enamel_tris.push((t, tag, zone));
        } else {
            gum_tris.push((t, tag, zone));
        }
    }
    if enamel_tris.is_empty() || gum_tris.is_empty() {
        return None;
    }
    let build_sub = |tris: &[([u32; 3], u8, u16)]| -> Shape {
        let mut remap = vec![u32::MAX; shape.positions.len()];
        let mut positions = Vec::new();
        let mut colors = Vec::new();
        let mut out_t = Vec::with_capacity(tris.len());
        let mut out_tags = Vec::with_capacity(tris.len());
        let mut out_zones = if has_zones { Vec::with_capacity(tris.len()) } else { Vec::new() };
        for &(t, tag, zone) in tris {
            let mut nt = [0u32; 3];
            for k in 0..3 {
                let oi = t[k] as usize;
                let ni = if remap[oi] == u32::MAX {
                    let idx = positions.len() as u32;
                    remap[oi] = idx;
                    positions.push(shape.positions[oi]);
                    colors.push(shape.colors[oi]);
                    idx
                } else {
                    remap[oi]
                };
                nt[k] = ni;
            }
            out_t.push(nt);
            out_tags.push(tag);
            if has_zones {
                out_zones.push(zone);
            }
        }
        Shape { positions, colors, tris: out_t, tags: out_tags, bevel_tint: shape.bevel_tint, owners: Vec::new(), zones: out_zones }
    };
    Some((build_sub(&enamel_tris), build_sub(&gum_tris)))
}

/// Deterministically transfers face-varying atlas UVs from an unsimplified LOD0 `(lod0_shape, lod0_uvs)`
/// onto a QEM-simplified `lod_shape` by matching each corner to the nearest LOD0 vertex and picking
/// the incident LOD0 corner whose triangle centroid is closest to the LOD triangle's centroid
/// (preventing UV island seam bleeding on LOD1..LOD3).
fn transfer_tri_uvs_to_lod(lod0_shape: &Shape, lod0_uvs: &[[[f32; 2]; 3]], lod_shape: &Shape) -> Vec<[[f32; 2]; 3]> {
    if lod0_shape.positions.is_empty() || lod0_shape.tris.len() != lod0_uvs.len() {
        return vec![[[0.5, 0.5]; 3]; lod_shape.tris.len()];
    }
    let nv = lod0_shape.positions.len();
    let mut corner_uvs: Vec<Vec<(V3, [f32; 2])>> = vec![Vec::new(); nv];
    for (ti, &t) in lod0_shape.tris.iter().enumerate() {
        let (p0, p1, p2) = (
            lod0_shape.positions[t[0] as usize],
            lod0_shape.positions[t[1] as usize],
            lod0_shape.positions[t[2] as usize],
        );
        let c = [(p0[0] + p1[0] + p2[0]) / 3.0, (p0[1] + p1[1] + p2[1]) / 3.0, (p0[2] + p1[2] + p2[2]) / 3.0];
        let uvs = lod0_uvs[ti];
        for k in 0..3 {
            corner_uvs[t[k] as usize].push((c, uvs[k]));
        }
    }
    let mut bmin = [f32::INFINITY; 3];
    let mut bmax = [f32::NEG_INFINITY; 3];
    for &p in &lod0_shape.positions {
        for k in 0..3 {
            bmin[k] = bmin[k].min(p[k]);
            bmax[k] = bmax[k].max(p[k]);
        }
    }
    let extent = (bmax[0] - bmin[0]).max(bmax[1] - bmin[1]).max(bmax[2] - bmin[2]);
    let cell = if extent.is_finite() && extent > 0.0 { (extent / 32.0).max(0.005) } else { 0.05 };
    let inv_cell = 1.0 / cell;
    let cell_of = |p: V3| -> (i32, i32, i32) {
        (dmath::floor(p[0] * inv_cell) as i32, dmath::floor(p[1] * inv_cell) as i32, dmath::floor(p[2] * inv_cell) as i32)
    };
    let mut grid: BTreeMap<(i32, i32, i32), Vec<usize>> = BTreeMap::new();
    for (i, &p) in lod0_shape.positions.iter().enumerate() {
        if !corner_uvs[i].is_empty() {
            grid.entry(cell_of(p)).or_default().push(i);
        }
    }
    let nearest_vert = |p: V3| -> usize {
        let (cx, cy, cz) = cell_of(p);
        let mut best: Option<(usize, f32)> = None;
        for radius in [1i32, 2i32] {
            for dx in -radius..=radius {
                for dy in -radius..=radius {
                    for dz in -radius..=radius {
                        if let Some(bucket) = grid.get(&(cx + dx, cy + dy, cz + dz)) {
                            for &i in bucket {
                                let wp = lod0_shape.positions[i];
                                let d2 = (p[0] - wp[0]) * (p[0] - wp[0]) + (p[1] - wp[1]) * (p[1] - wp[1]) + (p[2] - wp[2]) * (p[2] - wp[2]);
                                if best.is_none_or(|(_, bd2)| d2 < bd2) {
                                    best = Some((i, d2));
                                }
                            }
                        }
                    }
                }
            }
            if best.is_some() {
                break;
            }
        }
        match best {
            Some((i, _)) => i,
            None => {
                let mut bi = 0usize;
                let mut bd2 = f32::INFINITY;
                for (i, &wp) in lod0_shape.positions.iter().enumerate() {
                    if corner_uvs[i].is_empty() {
                        continue;
                    }
                    let d2 = (p[0] - wp[0]) * (p[0] - wp[0]) + (p[1] - wp[1]) * (p[1] - wp[1]) + (p[2] - wp[2]) * (p[2] - wp[2]);
                    if d2 < bd2 {
                        bd2 = d2;
                        bi = i;
                    }
                }
                bi
            }
        }
    };
    let mut out = Vec::with_capacity(lod_shape.tris.len());
    for &t in &lod_shape.tris {
        let (p0, p1, p2) = (
            lod_shape.positions[t[0] as usize],
            lod_shape.positions[t[1] as usize],
            lod_shape.positions[t[2] as usize],
        );
        let tc = [(p0[0] + p1[0] + p2[0]) / 3.0, (p0[1] + p1[1] + p2[1]) / 3.0, (p0[2] + p1[2] + p2[2]) / 3.0];
        let mut tri_uv = [[0.5f32, 0.5]; 3];
        for (k, &vi) in t.iter().enumerate() {
            let v0 = nearest_vert(lod_shape.positions[vi as usize]);
            let opts = &corner_uvs[v0];
            if let Some(&(_, uv)) = opts.iter().min_by(|(ca, _), (cb, _)| {
                let da = (tc[0] - ca[0]) * (tc[0] - ca[0]) + (tc[1] - ca[1]) * (tc[1] - ca[1]) + (tc[2] - ca[2]) * (tc[2] - ca[2]);
                let db = (tc[0] - cb[0]) * (tc[0] - cb[0]) + (tc[1] - cb[1]) * (tc[1] - cb[1]) + (tc[2] - cb[2]) * (tc[2] - cb[2]);
                da.total_cmp(&db)
            }) {
                tri_uv[k] = uv;
            }
        }
        out.push(tri_uv);
    }
    out
}

/// [`assemble`], with each part's vertices as assembled (split where its faces turn past its
/// smooth angle and at its texture's seams).
fn assemble_counted(parts: &[(&Shape, &BuiltPart)], skin: Option<(&Rig, &[Binding])>, tally: &Tally, path: &str, shade_field: bool, part_names: Option<&[String]>) -> Result<(MeshData, Vec<usize>), RecipeError> {
    let (m, c, _) = assemble_counted_with_body(parts, skin, tally, path, shade_field, None, None, part_names)?;
    Ok((m, c))
}

type AssembledWithBody = (
    MeshData,
    Vec<usize>,
    Option<(MeshData, u32, Option<crate::homo::caput::HeadLandmarks>)>,
);

/// [`assemble_counted`], optionally capturing the body-only sub-mesh, its starting vertex
/// offset in `lod0`, and the exact 54-node [`crate::homo::caput::HeadLandmarks`] captured from
/// `BuiltBody` / `homo_head` for zero-dependence Stage-4a/4b FACS generation.
#[allow(clippy::too_many_arguments)]
fn assemble_counted_with_body(
    parts: &[(&Shape, &BuiltPart)],
    skin: Option<(&Rig, &[Binding])>,
    tally: &Tally,
    path: &str,
    shade_field: bool,
    body_range: Option<std::ops::Range<usize>>,
    body_head_landmarks: Option<crate::homo::caput::HeadLandmarks>,
    part_names: Option<&[String]>,
) -> Result<AssembledWithBody, RecipeError> {
    let any_tangents = parts.iter().any(|(_, info)| info.analytic_attrs.is_some() || info.tri_uvs.is_some());
    let mut mesh = MeshData::default();
    let mut counts = Vec::with_capacity(parts.len());
    let mut body_mesh = body_range.as_ref().map(|_| MeshData::default());
    let mut body_offset = 0u32;
    for (k, (shape, info)) in parts.iter().enumerate() {
        if body_range.as_ref().is_some_and(|r| k == r.start) {
            body_offset = mesh.positions.len() as u32;
        }
        let in_body = body_range.as_ref().is_some_and(|r| r.contains(&k));
        let part_loops: Option<&[Option<String>]> = info
            .tri_loops
            .as_deref()
            .filter(|v| v.len() == shape.tris.len())
            .map(Vec::as_slice);
        type LoopList = Vec<Option<String>>;
        let split_loops = |loops: Option<&[Option<String>]>| -> (LoopList, LoopList, LoopList) {
            match loops {
                Some(ls) => {
                    let mut outer = Vec::new();
                    let mut oral = Vec::new();
                    let mut nail = Vec::new();
                    for (ti, l) in ls.iter().enumerate() {
                        match shape.tags.get(ti).copied().unwrap_or(crate::shape::TAG_FACE) {
                            crate::shape::TAG_ORAL => oral.push(l.clone()),
                            crate::shape::TAG_NAIL => nail.push(l.clone()),
                            _ => outer.push(l.clone()),
                        }
                    }
                    (outer, oral, nail)
                }
                None => (Vec::new(), Vec::new(), Vec::new()),
            }
        };
        let attach_loops = |m: &mut MeshData, loops: Vec<Option<String>>| {
            if !loops.is_empty() && loops.len() == m.triangle_count() {
                m.tri_loops = loops;
            }
        };
        let mut sub_entries: Vec<(MeshData, Vec<u16>, bool)> = Vec::new();
        if let Some(tuvs) = info.tri_uvs.as_ref() {
            let full_uvs: Vec<[[f32; 2]; 3]>;
            let active_uvs: &[[[f32; 2]; 3]] = if shape.tris.len() == tuvs.len() {
                tuvs.as_slice()
            } else {
                full_uvs = transfer_tri_uvs_to_lod(&info.shape, tuvs, shape);
                &full_uvs
            };
            if let Some((outer_s, oral_opt, nail_opt)) = partition_by_surface_tags(shape) {
                let outer_uvs: Vec<[[f32; 2]; 3]> = shape
                    .tris
                    .iter()
                    .enumerate()
                    .filter(|(ti, _)| {
                        !matches!(
                            shape.tags.get(*ti).copied().unwrap_or(crate::shape::TAG_FACE),
                            crate::shape::TAG_ORAL | crate::shape::TAG_NAIL
                        )
                    })
                    .map(|(ti, _)| active_uvs[ti])
                    .collect();
                let (outer_loops, oral_loops, nail_loops) = split_loops(part_loops);
                let (mut m_outer, outer_zones) = outer_s.finalize_with_tri_uvs_and_zones(info.smooth_angle, &info.material, &outer_uvs, info.weld);
                attach_loops(&mut m_outer, outer_loops);
                sub_entries.push((m_outer, outer_zones, true));
                if let Some(oral_s) = oral_opt {
                    let (mut m_oral, oral_zones) = oral_s.finalize_welded_with_zones(info.smooth_angle, "__specula_oral", None, info.weld);
                    attach_loops(&mut m_oral, oral_loops);
                    sub_entries.push((m_oral, oral_zones, false));
                }
                if let Some(nail_s) = nail_opt {
                    let (mut m_nail, nail_zones) = nail_s.finalize_welded_with_zones(info.smooth_angle, "__specula_nails", None, info.weld);
                    attach_loops(&mut m_nail, nail_loops);
                    sub_entries.push((m_nail, nail_zones, false));
                }
            } else {
                let (mut m, tri_zones) = shape.finalize_with_tri_uvs_and_zones(info.smooth_angle, &info.material, active_uvs, info.weld);
                if let Some(ls) = part_loops {
                    attach_loops(&mut m, ls.to_vec());
                }
                sub_entries.push((m, tri_zones, true));
            }
        } else if info.uv_scale.is_some() {
            if let Some((outer_s, oral_opt, nail_opt)) = partition_by_surface_tags(shape) {
                let (outer_loops, oral_loops, nail_loops) = split_loops(part_loops);
                let (mut m_outer, outer_zones) = outer_s.finalize_welded_with_zones(info.smooth_angle, &info.material, info.uv_scale, info.weld);
                attach_loops(&mut m_outer, outer_loops);
                sub_entries.push((m_outer, outer_zones, true));
                if let Some(oral_s) = oral_opt {
                    let (mut m_oral, oral_zones) = oral_s.finalize_welded_with_zones(info.smooth_angle, "__specula_oral", None, info.weld);
                    attach_loops(&mut m_oral, oral_loops);
                    sub_entries.push((m_oral, oral_zones, false));
                }
                if let Some(nail_s) = nail_opt {
                    let (mut m_nail, nail_zones) = nail_s.finalize_welded_with_zones(info.smooth_angle, "__specula_nails", None, info.weld);
                    attach_loops(&mut m_nail, nail_loops);
                    sub_entries.push((m_nail, nail_zones, false));
                }
            }
        }
        if sub_entries.is_empty() && info.material == "__specula_teeth_arch" {
            if let Some((enamel_s, gum_s)) = partition_teeth_enamel_vs_gingiva(shape) {
                let (m_enamel, en_zones) = enamel_s.finalize_welded_with_zones(info.smooth_angle, "__specula_teeth", None, info.weld);
                let (m_gum, gm_zones) = gum_s.finalize_welded_with_zones(info.smooth_angle, "__specula_mouth_tongue", None, info.weld);
                sub_entries.push((m_enamel, en_zones, false));
                sub_entries.push((m_gum, gm_zones, false));
            } else {
                let (m, tri_zones) = shape.finalize_welded_with_zones(info.smooth_angle, "__specula_teeth", None, info.weld);
                sub_entries.push((m, tri_zones, false));
            }
        }
        if sub_entries.is_empty() {
            if let Some((outer_s, oral_opt, nail_opt)) = partition_by_surface_tags(shape) {
                let (outer_loops, oral_loops, nail_loops) = split_loops(part_loops);
                let (mut m_outer, outer_zones) = outer_s.finalize_welded_with_zones(info.smooth_angle, &info.material, info.uv_scale, info.weld);
                attach_loops(&mut m_outer, outer_loops);
                sub_entries.push((m_outer, outer_zones, true));
                if let Some(oral_s) = oral_opt {
                    let (mut m_oral, oral_zones) = oral_s.finalize_welded_with_zones(info.smooth_angle, "__specula_oral", None, info.weld);
                    attach_loops(&mut m_oral, oral_loops);
                    sub_entries.push((m_oral, oral_zones, false));
                }
                if let Some(nail_s) = nail_opt {
                    let (mut m_nail, nail_zones) = nail_s.finalize_welded_with_zones(info.smooth_angle, "__specula_nails", None, info.weld);
                    attach_loops(&mut m_nail, nail_loops);
                    sub_entries.push((m_nail, nail_zones, false));
                }
            } else {
                let (mut m, tri_zones) = shape.finalize_welded_with_zones(info.smooth_angle, &info.material, info.uv_scale, info.weld);
                if let Some(ls) = part_loops {
                    attach_loops(&mut m, ls.to_vec());
                }
                sub_entries.push((m, tri_zones, true));
            }
        }
        let mut part_verts = 0usize;
        for (mut m, tri_zones, allow_attrs) in sub_entries {
            if let Some(field) = &info.field {
                if shade_field || field.all_lods {
                    field.shade(&mut m, tally, path)?;
                }
            }
            if allow_attrs {
                if let Some(attrs) = &info.analytic_attrs {
                    attrs.apply(&mut m);
                } else if any_tangents {
                    fill_uv_tangents(&mut m);
                }
            } else if any_tangents {
                fill_uv_tangents(&mut m);
            }
            if let Some((rig, binds)) = skin {
                let is_human_rig = rig.bones.len() >= crate::homo::junctura::RIG.len()
                    && rig.bones.iter().zip(crate::homo::junctura::RIG.iter()).all(|(b, (n, _))| b.name == *n);
                let (j, w) = if let Some(hs) = info.homo_skin.as_ref().filter(|_| is_human_rig) {
                    hs.bind(&m.positions, tally, path)?
                } else if let Some(pair) = info.analytic_skin.as_ref().and_then(|s| s.bind(&m.positions, rig)) {
                    pair
                } else if binds[k].radii.is_empty() {
                    rig.bind(&m.positions, &binds[k].bones, binds[k].blend)
                } else {
                    rig.bind_fleshed(&m.positions, &binds[k].bones, binds[k].blend, &binds[k].radii)
                };
                m.joints = j;
                m.weights = w;
            }
            // Post-LOD anatomical zone Part partitioning: keeps 100% of vertices, normals, UVs,
            // skin weights, and triangles intact (`open_edge_count() == 0`, QEM volume intact)
            // while tagging each zone Part with `zone_bit: Option<u8>` for runtime skin masking.
            if !tri_zones.is_empty() {
                m.partition_by_zones(&tri_zones);
            }
            if let Some(pname) = part_names.and_then(|ns| ns.get(k)).filter(|s| !s.is_empty()) {
                m.set_single_part_name(pname.as_str());
            }
            part_verts += m.positions.len();
            if in_body {
                if let Some(bm) = body_mesh.as_mut() {
                    bm.merge(&m);
                }
            }
            mesh.merge(&m);
        }
        counts.push(part_verts);
    }
    mesh.group_by_material();
    let mut captured_lm = body_head_landmarks;
    let body_capture = body_mesh.map(|mut bm| {
        bm.group_by_material();
        (bm, body_offset, captured_lm.take())
    });
    Ok((mesh, counts, body_capture))
}

// (One scheme for every stream drawn by name: the core's, which a kind's numbers use too.)
pub(crate) use specula_core::hash::stream_seed;

/// Pre-baked procedural textures (skin/eye/creature UV atlases + `pilus` strand cards),
/// auto-inferred skin SSS defaults, and exact 54-node [`crate::homo::caput::HeadLandmarks`]
/// captured directly from `BuiltBody` / `homo_head` during `build_parts_full`.
#[derive(Default)]
struct PrebakedExtras {
    textures: BTreeMap<String, std::sync::Arc<crate::texgraph::TextureSet>>,
    auto_skin_styles: BTreeMap<String, crate::style::SkinStyleMeta>,
    wrinkle_maps: BTreeMap<String, std::sync::Arc<crate::atlas_bake::wrinkle::WrinkleAtlas>>,
    wrinkle_maps_lr: BTreeMap<String, std::sync::Arc<crate::atlas_bake::wrinkle::WrinkleAtlasLr>>,
    facs_head_landmarks: Vec<(usize, crate::homo::caput::HeadLandmarks)>,
}

impl PrebakedExtras {
    fn extend(&mut self, other: PrebakedExtras) {
        self.textures.extend(other.textures);
        for (k, v) in other.auto_skin_styles {
            self.auto_skin_styles.entry(k).or_insert(v);
        }
        self.wrinkle_maps.extend(other.wrinkle_maps);
        self.wrinkle_maps_lr.extend(other.wrinkle_maps_lr);
        self.facs_head_landmarks.extend(other.facs_head_landmarks);
    }
}

/// Applies a pure translation + uniform positive scale [`Affine`] to a captured
/// [`crate::homo::caput::HeadLandmarks`], returning `None` if `xf` rotates, mirrors, or shears
/// (so Stage 4a/4b falls back to `extract_head_landmarks(&model_landmarks)`).
fn try_transform_head_landmarks(
    lm: &crate::homo::caput::HeadLandmarks,
    xf: &Affine,
) -> Option<crate::homo::caput::HeadLandmarks> {
    if *xf == Affine::IDENTITY {
        return Some(lm.clone());
    }
    let c = xf.cols;
    let k = (f64::from(c[0][0]) + f64::from(c[1][1]) + f64::from(c[2][2])) / 3.0;
    if !k.is_finite() || k <= 1e-6 {
        return None;
    }
    let tol = 1e-5 * k;
    let diag_ok = (f64::from(c[0][0]) - k).abs() <= tol
        && (f64::from(c[1][1]) - k).abs() <= tol
        && (f64::from(c[2][2]) - k).abs() <= tol;
    let off_ok = f64::from(c[0][1]).abs() <= tol
        && f64::from(c[0][2]).abs() <= tol
        && f64::from(c[1][0]).abs() <= tol
        && f64::from(c[1][2]).abs() <= tol
        && f64::from(c[2][0]).abs() <= tol
        && f64::from(c[2][1]).abs() <= tol;
    if !diag_ok || !off_ok {
        return None;
    }
    let t = xf.t.map(f64::from);
    if !t.iter().all(|v| v.is_finite()) {
        return None;
    }
    let xpt = |p: [f64; 3]| [p[0] * k + t[0], p[1] * k + t[1], p[2] * k + t[2]];
    let mut out = lm.clone();
    for p in out.points.values_mut() {
        *p = xpt(*p);
    }
    out.head_origin = xpt(lm.head_origin);
    out.vertex = xpt(lm.vertex);
    out.neck_head = xpt(lm.neck_head);
    out.neck_base_half = [lm.neck_base_half[0] * k, lm.neck_base_half[1] * k];
    out.neck_mid_radius = lm.neck_mid_radius * k;
    out.neck_bottom_y = lm.neck_bottom_y * k + t[1];
    out.head_half = [lm.head_half[0] * k, lm.head_half[1] * k];
    out.eye_radius = lm.eye_radius * k;
    out.eye_opening = lm.eye_opening * k;
    out.eye_height = lm.eye_height * k;
    out.nose_root = lm.nose_root * k;
    out.ear_length = lm.ear_length * k;
    out.ear_breadth = lm.ear_breadth * k;
    out.ear_protrusion = lm.ear_protrusion * k;
    out.ear_thickness = lm.ear_thickness * k;
    out.face_scale = lm.face_scale * k;
    Some(out)
}

/// Resolves the active `(SurfaceTier, atlas_size)` for a character part (`homo_body`, `homo_head`,
/// `body_plan`), honoring explicit recipe `surface_tier`/`atlas_size` first, then `style.json`,
/// then `BuildParams::adapter_is_discrete`.
fn resolve_part_surface(
    node: &Node,
    spec: crate::knobs::SurfaceSpec,
    params: &BuildParams,
) -> (crate::knobs::SurfaceTier, u32) {
    let req_tier = if node.get("surface_tier").is_some() {
        spec.tier
    } else {
        params.style.surface_tier.unwrap_or(crate::knobs::SurfaceTier::Auto)
    };
    let req_size = spec.atlas_size.or(params.style.atlas_size);
    crate::atlas_bake::resolve_tier(req_tier, params.adapter_is_discrete, req_size)
}

/// Infers a creature's [`crate::atlas_bake::CoatKind`] from its plan name.
fn infer_coat_kind(plan_name: &str) -> crate::atlas_bake::CoatKind {
    let s = plan_name.to_ascii_lowercase();
    if ["eagle", "owl", "hawk", "crow", "raven", "bird", "chicken", "duck", "swan", "falcon", "parrot", "pigeon"]
        .iter()
        .any(|k| s.contains(k))
    {
        crate::atlas_bake::CoatKind::Feathers
    } else if ["dragon", "lizard", "croc", "alligator", "snake", "reptile", "iguana", "gecko", "wyvern", "dino", "raptor", "turtle"]
        .iter()
        .any(|k| s.contains(k))
    {
        crate::atlas_bake::CoatKind::Scales
    } else if ["spider", "beetle", "scorpion", "crab", "insect", "ant", "wasp", "mantis", "lobster"]
        .iter()
        .any(|k| s.contains(k))
    {
        crate::atlas_bake::CoatKind::Chitin
    } else if ["elephant", "rhino", "hippo", "pig", "boar", "frog", "toad", "whale", "dolphin", "shark", "fish"]
        .iter()
        .any(|k| s.contains(k))
    {
        crate::atlas_bake::CoatKind::Hide
    } else {
        crate::atlas_bake::CoatKind::Fur
    }
}

/// Picks a physically calibrated default [`crate::style::SkinStyleMeta`] (anime or Fitzpatrick I–VI
/// by sRGB skin luminance) when an atlas-backed human part's style preset omitted `"skin"`.
fn infer_skin_style_meta(skin_base: Rgba, is_anime: bool) -> crate::style::SkinStyleMeta {
    let preset = if is_anime {
        "anime"
    } else {
        let lum = 0.2126 * skin_base[0] + 0.7152 * skin_base[1] + 0.0722 * skin_base[2];
        if lum >= 0.78 {
            "fitzpatrick_1"
        } else if lum >= 0.68 {
            "fitzpatrick_2"
        } else if lum >= 0.54 {
            "fitzpatrick_3"
        } else if lum >= 0.40 {
            "fitzpatrick_4"
        } else if lum >= 0.26 {
            "fitzpatrick_5"
        } else {
            "fitzpatrick_6"
        }
    };
    crate::style::SkinStyleMeta { preset: Some(preset.to_owned()), ..Default::default() }
}

/// Content-hash cache key for a [`crate::pilus::CardTextureSpec`] bake.
fn card_spec_cache_key(spec: &crate::pilus::CardTextureSpec) -> u64 {
    let mut h = StableHasher::with_seed(0x6361_7264_5f6b_6579);
    h.write_str(spec.kind.as_str());
    for c in spec.base_color.iter().chain(&spec.tip_color) {
        h.write_f32(*c + 0.0);
    }
    h.write_u32(spec.size);
    h.write_u64(spec.seed);
    h.write_f32(spec.alpha_cutoff + 0.0);
    h.finish()
}

/// Content-hash cache key for a [`crate::pilus::MassTextureSpec`] bake.
fn mass_spec_cache_key(spec: &crate::pilus::MassTextureSpec) -> u64 {
    let mut h = StableHasher::with_seed(0x6d61_7373_5f6b_6579);
    for c in spec.base_color.iter().chain(&spec.tip_color) {
        h.write_f32(*c + 0.0);
    }
    h.write_u32(spec.size);
    h.write_u64(spec.seed);
    h.finish()
}

/// Estimates mipmapped GPU bytes for a 3-map (base + normal + ORM) RGBA8 texture set of edge `size`.
fn est_prebaked_gpu_bytes(size: u32) -> u64 {
    let base = u64::from(size).saturating_mul(u64::from(size)).saturating_mul(12);
    base.saturating_add(base / 3)
}

/// Executes every deferred [`PendingAtlas`] bake AFTER `part.ops`, `recipe.finish`, and
/// `apply_paint`, charging work against `tally` and enforcing `MAX_MODEL_GPU_BYTES` BEFORE baking,
/// and stamping unique content-hashed material keys so included recipes never collide.
fn bake_pending_atlases(
    built: &mut [BuiltPart],
    prebaked: &mut PrebakedExtras,
    tally: &Tally,
    cache: Option<&stage_cache::StageCache>,
) -> Result<(), RecipeError> {
    let bake_threads = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(1, 16);
    let mut seen_keys: std::collections::BTreeSet<u64> = std::collections::BTreeSet::new();
    let mut gpu_est = 0u64;
    let check_budget = |path: &str, cache_key: u64, size: u32, raw_work: u64, seen: &mut std::collections::BTreeSet<u64>, gpu: &mut u64| -> Result<(), RecipeError> {
        if seen.insert(cache_key) {
            *gpu = gpu.saturating_add(est_prebaked_gpu_bytes(size));
            if *gpu > crate::texgraph::MAX_MODEL_GPU_BYTES {
                return Err(e(
                    path,
                    ErrorCode::Limit,
                    format!(
                        "the model's texture sets would take {} GPU bytes; at most {} per model (fewer or smaller atlases)",
                        *gpu,
                        crate::texgraph::MAX_MODEL_GPU_BYTES
                    ),
                )
                .with_numbers(*gpu as f64, crate::texgraph::MAX_MODEL_GPU_BYTES as f64));
            }
            charge(tally, path, raw_work.saturating_mul(5))?;
        }
        Ok(())
    };
    let get_or_bake_tex = |key: u64,
                           path: &str,
                           bake: &dyn Fn() -> Result<crate::texgraph::TextureSet, String>|
     -> Result<std::sync::Arc<crate::texgraph::TextureSet>, RecipeError> {
        if let Some(c) = cache {
            if let Some((stage_cache::StagePayload::Stage6Texture(hit), _)) =
                c.get(stage_cache::StageId::ProceduralAtlases, key)
            {
                return Ok(hit);
            }
        }
        let tex = std::sync::Arc::new(bake().map_err(|msg| e(path, ErrorCode::Geometry, msg))?);
        if let Some(c) = cache {
            c.insert(
                stage_cache::StageId::ProceduralAtlases,
                key,
                stage_cache::StagePayload::Stage6Texture(std::sync::Arc::clone(&tex)),
                stage_cache::TallyReplay::default(),
            );
        }
        Ok(tex)
    };

    for piece in built.iter_mut() {
        let Some(pending) = piece.pending_atlas.take() else {
            continue;
        };
        match pending {
            PendingAtlas::HumanSkin {
                path,
                part_name,
                base_material,
                skin_base,
                lip_color,
                style_anime,
                stubble,
                landmarks,
                size,
                seed,
            } => {
                let Some(uvs) = piece.tri_uvs.as_ref().filter(|u| u.len() == piece.shape.tris.len()) else {
                    continue;
                };
                let look = crate::atlas_bake::SkinLook { landmarks: &landmarks, skin_base, lip_color, style_anime };
                let cfg = crate::atlas_bake::AtlasConfig {
                    tier: crate::knobs::SurfaceTier::Atlas,
                    size,
                    seed,
                    freckles: if style_anime { 0.0 } else { 0.14 },
                    blush: if style_anime { 0.35 } else { 0.50 },
                    pore_scale: 1.0,
                    stubble: if style_anime { 0.0 } else { stubble.clamp(0.0, 1.0) },
                    coat_kind: crate::atlas_bake::CoatKind::Fur,
                    threads: bake_threads,
                };
                let am = crate::atlas_bake::AtlasMesh::of_shape(&piece.shape, uvs);
                let key = crate::atlas_bake::atlas_key("skin", &am, Some(&look), &cfg);
                let raw_work = u64::from(size) * u64::from(size) * 60 + piece.shape.tris.len() as u64 * 8;
                check_budget(&path, key, size, raw_work, &mut seen_keys, &mut gpu_est)?;
                let tex = get_or_bake_tex(key, &path, &|| {
                    crate::atlas_bake::bake_human_skin_atlas(&am, &look, &cfg).map_err(|er| er.to_string())
                })?;
                let mat_key = format!("{base_material}+__atlas_skin_{part_name}_{:016x}", tex.hash);
                prebaked.textures.insert(mat_key.clone(), tex);
                if !style_anime {
                    let wkey = key ^ 0x7772_696e_6b6c_6500;
                    if let Some(Some((stage_cache::StagePayload::Stage6Wrinkle(w4, w6), _))) =
                        cache.map(|c| c.get(stage_cache::StageId::ProceduralAtlases, wkey))
                    {
                        prebaked.wrinkle_maps.insert(mat_key.clone(), w4);
                        prebaked.wrinkle_maps_lr.insert(mat_key.clone(), w6);
                    } else if let Ok(wm_lr) = crate::atlas_bake::wrinkle::WrinkleAtlasLr::bake(&am, &landmarks, &cfg) {
                        let w4 = std::sync::Arc::new(wm_lr.to_legacy_4zone());
                        let w6 = std::sync::Arc::new(wm_lr);
                        if let Some(c) = cache {
                            c.insert(
                                stage_cache::StageId::ProceduralAtlases,
                                wkey,
                                stage_cache::StagePayload::Stage6Wrinkle(
                                    std::sync::Arc::clone(&w4),
                                    std::sync::Arc::clone(&w6),
                                ),
                                stage_cache::TallyReplay::default(),
                            );
                        }
                        prebaked.wrinkle_maps.insert(mat_key.clone(), w4);
                        prebaked.wrinkle_maps_lr.insert(mat_key.clone(), w6);
                    }
                }
                prebaked
                    .auto_skin_styles
                    .entry(base_material)
                    .or_insert_with(|| infer_skin_style_meta(skin_base, style_anime));
                piece.material = mat_key;
            }
            PendingAtlas::HumanEyes { path, part_name, iris_color, sclera_color, iris_ratio, size, seed } => {
                let Some(_) = piece.tri_uvs.as_ref().filter(|u| u.len() == piece.shape.tris.len()) else {
                    continue;
                };
                let eye_sz = size.min(512);
                let key = crate::atlas_bake::eye_atlas_key(iris_color, sclera_color, iris_ratio, eye_sz, seed);
                let raw_work = u64::from(eye_sz) * u64::from(eye_sz) * 30;
                check_budget(&path, key, eye_sz, raw_work, &mut seen_keys, &mut gpu_est)?;
                let tex = get_or_bake_tex(key, &path, &|| {
                    crate::atlas_bake::bake_eye_atlas(iris_color, sclera_color, iris_ratio, eye_sz, seed).map_err(|er| er.to_string())
                })?;
                let mat_key = format!("__specula_eyes+__atlas_eyes_{part_name}_{:016x}", tex.hash);
                prebaked.textures.insert(mat_key.clone(), tex);
                piece.material = mat_key;
            }
            PendingAtlas::CreatureCoat { path, part_name, base_material, coat_kind, size, seed } => {
                let Some(uvs) = piece.tri_uvs.as_ref().filter(|u| u.len() == piece.shape.tris.len()) else {
                    continue;
                };
                let cfg = crate::atlas_bake::AtlasConfig {
                    tier: crate::knobs::SurfaceTier::Atlas,
                    size,
                    seed,
                    freckles: 0.0,
                    blush: 0.0,
                    pore_scale: 1.0,
                    stubble: 0.0,
                    coat_kind,
                    threads: bake_threads,
                };
                let am = crate::atlas_bake::AtlasMesh::of_shape(&piece.shape, uvs);
                let key = crate::atlas_bake::atlas_key("creature", &am, None, &cfg);
                let raw_work = u64::from(size) * u64::from(size) * 60 + piece.shape.tris.len() as u64 * 8;
                check_budget(&path, key, size, raw_work, &mut seen_keys, &mut gpu_est)?;
                let tex = get_or_bake_tex(key, &path, &|| {
                    crate::atlas_bake::bake_creature_atlas(&am, &cfg).map_err(|er| er.to_string())
                })?;
                let mat_key = format!("{base_material}+__atlas_coat_{part_name}_{:016x}", tex.hash);
                prebaked.textures.insert(mat_key.clone(), tex);
                piece.material = mat_key;
            }
            PendingAtlas::PilusCards { path, part_name, base_material, spec } => {
                let key = card_spec_cache_key(&spec);
                let sz = spec
                    .size
                    .clamp(crate::texgraph::CARD_MIN_SIZE, crate::texgraph::CARD_MAX_SIZE)
                    .next_power_of_two()
                    .min(crate::texgraph::CARD_MAX_SIZE);
                let raw_work = u64::from(sz) * u64::from(sz) * 32;
                check_budget(&path, key, sz, raw_work, &mut seen_keys, &mut gpu_est)?;
                let card_tex = get_or_bake_tex(key, &path, &|| Ok(spec.bake()))?;
                let mat_key = format!("{base_material}+__pilus_cards_{part_name}_{:016x}", card_tex.hash);
                prebaked.textures.insert(mat_key.clone(), card_tex);
                piece.material = mat_key;
            }
            PendingAtlas::PilusMass { path, part_name, base_material, spec } => {
                let key = mass_spec_cache_key(&spec);
                let sz = spec
                    .size
                    .clamp(crate::texgraph::CARD_MIN_SIZE, crate::texgraph::CARD_MAX_SIZE)
                    .next_power_of_two()
                    .min(crate::texgraph::CARD_MAX_SIZE);
                let raw_work = u64::from(sz) * u64::from(sz) * 32;
                check_budget(&path, key, sz, raw_work, &mut seen_keys, &mut gpu_est)?;
                let mass_tex = get_or_bake_tex(key, &path, &|| Ok(spec.bake()))?;
                let mat_key = format!("{base_material}+__pilus_mass_{part_name}_{:016x}", mass_tex.hash);
                prebaked.textures.insert(mat_key.clone(), mass_tex);
                piece.material = mat_key;
            }
        }
    }
    Ok(())
}

/// Resolves parameters and lets, then builds every enabled part (with includes expanded) and
/// applies `finish`.
#[allow(clippy::too_many_arguments)]
fn build_parts(
    recipe: &Recipe,
    values: &[(&str, f64)],
    seed: u64,
    params: &BuildParams,
    stack: &mut Vec<String>,
    tally: &Tally,
    coarse: bool,
    cache: Option<&stage_cache::StageCache>,
) -> Result<(Vec<BuiltPart>, BTreeMap<String, f64>), RecipeError> {
    let (out, _, vars, _, _, _, _, _) = build_parts_full(recipe, values, seed, params, stack, tally, coarse, cache)?;
    Ok((out, vars))
}

/// Resolves a `"pilus"` part's `"host": "<part_name>"` against cached sibling hosts (or derives it
/// on demand when the host part appears later in `recipe.parts`).
fn resolve_pilus_host(
    recipe: &Recipe,
    ctx: &Ctx,
    current_part: &PartDef,
    pilus_node: &Node,
    hosts: &BTreeMap<String, landmarks::PilusHost>,
) -> Result<Option<landmarks::PilusHost>, RecipeError> {
    let Some(Val::Str(host_name)) = pilus_node.get("host") else {
        return Ok(None);
    };
    if let Some(h) = hosts.get(host_name) {
        return Ok(Some(h.clone()));
    }
    let at = pilus_node.at("host");
    if host_name == &current_part.name {
        return Err(e(&at, ErrorCode::WrongType, "pilus \"host\" cannot reference itself"));
    }
    let Some(target) = recipe.parts.iter().find(|p| p.name == *host_name) else {
        let known: Vec<&str> = recipe.parts.iter().map(|p| p.name.as_str()).collect();
        return Err(e(
            &at,
            ErrorCode::UnknownName,
            format!("unknown pilus host part '{host_name}' (parts: {})", known.join(", ")),
        ));
    };
    if !ctx.part_on(target)? {
        return Err(e(&at, ErrorCode::UnknownName, format!("pilus host part '{host_name}' is switched off by \"when\"")));
    }
    let host_xf = landmarks::rigid_ops_affine(ctx, &target.ops)?;
    match &target.source {
        Source::Shape(hn) if hn.op == "homo_head" => {
            let (built_head, _) = ctx.homo_head_built(hn)?;
            let (body, shaping) = ctx.figure_body_as(hn, crate::homo::SHAPING)?;
            let man = crate::homo::Homo::new(&body, &shaping);
            let style_name = ctx.str(hn, "style", "realistic");
            let head_style = ctx.homo_head_style(hn, &man)?;
            let lm = crate::homo::caput::HeadLandmarks::of_overrides(&man, &head_style.face)
                .map_err(|er| e(&at, ErrorCode::Geometry, er.to_string()))?;
            let mut anchors = crate::pilus::HairAnchorSet::from_head_landmarks(&lm)
                .with_head_mesh(&built_head.head.positions, &built_head.head.tris);
            anchors.transform(&host_xf);
            Ok(Some(landmarks::PilusHost {
                anchors,
                is_creature: false,
                is_anime: style_name == "anime",
            }))
        }
        Source::Shape(hn) if hn.op == "homo_body" => {
            let (built, _) = ctx.homo_body_built(hn)?;
            let style_name = ctx.str(hn, "style", "realistic");
            let mut anchors = crate::pilus::HairAnchorSet::from_head_landmarks(&built.head_landmarks)
                .with_head_mesh(&built.body.positions, &built.body.tris);
            anchors.transform(&host_xf);
            Ok(Some(landmarks::PilusHost {
                anchors,
                is_creature: false,
                is_anime: style_name == "anime",
            }))
        }
        Source::Shape(hn) if hn.op == "body_plan" => {
            let plan_data = ctx.body_plan_data_resolved(hn)?;
            let built = crate::nervus::planum_data::build_body(&plan_data, Some(0))
                .map_err(|er| e(&at, ErrorCode::Geometry, er.to_string()))?;
            let mut anchors = crate::pilus::HairAnchorSet::from_body_plan(&plan_data, &built);
            anchors.transform(&host_xf);
            Ok(Some(landmarks::PilusHost {
                anchors,
                is_creature: true,
                is_anime: false,
            }))
        }
        _ => Err(e(
            &at,
            ErrorCode::WrongType,
            format!("pilus host part '{host_name}' must be a homo_body, homo_head, or body_plan part"),
        )),
    }
}

/// Cached sibling host body for `"op": "garment"` (`"host": "<part_name>"`).
#[derive(Clone)]
enum GarmentHost {
    Human(Box<crate::homo::forma::BuiltBody>),
    Creature(Box<crate::nervus::planum_data::BodyPlanData>, Box<crate::nervus::planum_data::BuiltPlanBody>),
}

/// Resolves a `"garment"` part's `"host": "<part_name>"` against cached sibling hosts (or derives
/// it on demand when the host part appears later in `recipe.parts`).
fn resolve_garment_host(
    recipe: &Recipe,
    ctx: &Ctx,
    current_part: &PartDef,
    garment_node: &Node,
    hosts: &BTreeMap<String, (GarmentHost, Affine)>,
) -> Result<Option<(GarmentHost, Affine)>, RecipeError> {
    let Some(Val::Str(host_name)) = garment_node.get("host") else {
        return Ok(None);
    };
    if let Some(h) = hosts.get(host_name) {
        return Ok(Some(h.clone()));
    }
    let at = garment_node.at("host");
    if host_name == &current_part.name {
        return Err(e(&at, ErrorCode::WrongType, "garment \"host\" cannot reference itself"));
    }
    let Some(target) = recipe.parts.iter().find(|p| p.name == *host_name) else {
        let known: Vec<&str> = recipe.parts.iter().map(|p| p.name.as_str()).collect();
        return Err(e(
            &at,
            ErrorCode::UnknownName,
            format!("unknown garment host part '{host_name}' (parts: {})", known.join(", ")),
        ));
    };
    if !ctx.part_on(target)? {
        return Err(e(&at, ErrorCode::UnknownName, format!("garment host part '{host_name}' is switched off by \"when\"")));
    }
    let host_xf = landmarks::rigid_ops_affine(ctx, &target.ops)?;
    match &target.source {
        Source::Shape(hn) if hn.op == "homo_body" => {
            let (built, _) = ctx.homo_body_built(hn)?;
            Ok(Some((GarmentHost::Human(Box::new(built)), host_xf)))
        }
        Source::Shape(hn) if hn.op == "body_plan" => {
            let plan = ctx.body_plan_data_resolved(hn)?;
            let (built, _) = ctx.body_plan_built(hn)?;
            Ok(Some((GarmentHost::Creature(Box::new(plan), Box::new(built)), host_xf)))
        }
        _ => Err(e(
            &at,
            ErrorCode::WrongType,
            format!("garment host part '{host_name}' must be a homo_body or body_plan part"),
        )),
    }
}

/// Full part builder returning built parts, evaluated variables, collected raw landmarks/sockets,
/// optional [`AnatomyFacts`], pending secondary chain descriptors, prebaked textures, and union of
/// opaque garment `masks_zones`.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn build_parts_full(
    recipe: &Recipe,
    values: &[(&str, f64)],
    seed: u64,
    params: &BuildParams,
    stack: &mut Vec<String>,
    tally: &Tally,
    coarse: bool,
    cache: Option<&stage_cache::StageCache>,
) -> Result<
    (
        Vec<BuiltPart>,
        Vec<String>,
        BTreeMap<String, f64>,
        Vec<landmarks::RawLandmark>,
        Option<AnatomyFacts>,
        Vec<landmarks::PilusChains>,
        PrebakedExtras,
        u32,
    ),
    RecipeError,
> {
    let vars = eval_vars(recipe, values)?;
    let ctx = Ctx { vars: &vars, style: params.style, seed, tally, coarse, paint: std::cell::Cell::new([1.0; 4]), library: params.library, recipe_name: &recipe.name, dna: recipe.dna.as_deref(), cache };
    let smooth_of = |x: &Expr, path: &str| -> Result<f32, RecipeError> {
        let v = ctx.eval(x, path)?;
        if !(0.0..=180.0).contains(&v) {
            return Err(e(path, ErrorCode::OutOfRange, format!("smooth_angle {v} is outside 0..180 degrees")).with_numbers(v, 180.0));
        }
        Ok(v as f32)
    };
    let default_smooth = match &recipe.smooth_angle {
        Some(x) => smooth_of(x, "smooth_angle")?,
        None => 30.0,
    };
    let mut out: Vec<BuiltPart> = Vec::new();
    let mut part_names: Vec<String> = Vec::new();
    let mut terrains: Vec<(String, std::sync::Arc<crate::terrain::Terrain>, bool)> = Vec::new();
    let mut scattered: Vec<(String, Vec<crate::math3::V2>)> = Vec::new();
    let mut hosts: BTreeMap<String, landmarks::PilusHost> = BTreeMap::new();
    let mut garment_hosts: BTreeMap<String, (GarmentHost, Affine)> = BTreeMap::new();
    let mut all_landmarks: Vec<landmarks::RawLandmark> = Vec::new();
    let mut anatomy: Option<AnatomyFacts> = None;
    let mut pilus_chains: Vec<landmarks::PilusChains> = Vec::new();
    let mut prebaked = PrebakedExtras::default();
    let mut masks_zones: u32 = 0;
    // The model's terrain is the first one made, here or in an include; its transform gathers
    // the ops of every part and `finish` it passes through on the way out.
    let had_before = tally.terrain.borrow().is_some();
    for part in &recipe.parts {
        if !ctx.part_on(part)? {
            continue;
        }
        let had = tally.terrain.borrow().is_some();
        let made_mark = tally.made.borrow().len();
        let pseed = stream_seed(seed, &part.name);
        let chain_start = pilus_chains.len();
        let facs_lm_mark = prebaked.facs_head_landmarks.len();
        let mut part_landmarks: Vec<landmarks::RawLandmark> = Vec::new();
        let mut part_anatomy: Option<AnatomyFacts> = None;
        let mut pieces: Vec<BuiltPart> = match &part.source {
            Source::Shape(node) => {
                let mut material = part.material.clone().unwrap_or_default();
                let col = match &part.color {
                    Some(c) => params.style.color(c).unwrap_or([1.0; 4]),
                    None => params.style.materials[&material].color,
                };
                ctx.paint.set(col);
                let mut analytic_skin: Option<AnalyticSkin> = None;
                let mut analytic_attrs: Option<AnalyticAttrs> = None;
                let mut extra_sub_parts: Vec<BuiltPart> = Vec::new();
                let mut default_uv_scale: Option<f32> = None;
                let mut part_tri_uvs: Option<std::sync::Arc<Vec<[[f32; 2]; 3]>>> = None;
                let mut part_tri_loops: Option<std::sync::Arc<Vec<Option<String>>>> = None;
                let mut part_pending_atlas: Option<PendingAtlas> = None;
                let skin_is_textured = part.texture.is_some() || params.style.micro_detail(&material).is_some();
                let smooth = match &part.smooth_angle {
                    Some(x) => smooth_of(x, &format!("{}.smooth_angle", part.path))?,
                    None if recipe.smooth_angle.is_none()
                        && matches!(node.op.as_str(), "homo_body" | "homo_head" | "pilus") =>
                    {
                        75.0
                    }
                    None if recipe.smooth_angle.is_none() && node.op == "body_plan" => 45.0,
                    None => default_smooth,
                };
                let mut shape = if node.op == "homo_head" {
                    let (built_head, piece) = ctx.homo_head_built(node)?;
                    let (body, shaping) = ctx.figure_body_as(node, crate::homo::SHAPING)?;
                    let man = crate::homo::Homo::new(&body, &shaping);
                    let style_name = ctx.str(node, "style", "realistic");
                    let head_style = ctx.homo_head_style(node, &man)?;
                    let lm = crate::homo::caput::HeadLandmarks::of_overrides(&man, &head_style.face)
                        .map_err(|er| e(&node.path, ErrorCode::Geometry, er.to_string()))?;
                    hosts.insert(
                        part.name.clone(),
                        landmarks::PilusHost {
                            anchors: crate::pilus::HairAnchorSet::from_head_landmarks(&lm)
                                .with_head_mesh(&built_head.head.positions, &built_head.head.tris),
                            is_creature: false,
                            is_anime: style_name == "anime",
                        },
                    );
                    if !coarse {
                        if piece != "eyes" {
                            prebaked.facs_head_landmarks.push((out.len(), lm.clone()));
                        }
                        let (lms, facts) = landmarks::emit_homo_head(&ctx, node, &body, &lm, &built_head.rig, style_name, &head_style);
                        part_landmarks.extend(lms);
                        part_anatomy = Some(facts);
                    }
                    let (resolved_tier, atlas_size) = resolve_part_surface(node, head_style.surface, params);
                    let use_atlas = !coarse && part.texture.is_none() && resolved_tier == crate::knobs::SurfaceTier::Atlas;
                    let head_bones = std::sync::Arc::new(vec!["neck".into(), "head".into(), "jaw".into()]);
                    let head_parents = std::sync::Arc::new(vec![None, Some(0), Some(1)]);
                    let style_anime = style_name == "anime";
                    let skin_base = head_style.skin_color.unwrap_or(crate::homo::caput::DEFAULT_SKIN_COLOR);
                    let lip_color = head_style.lip_color.unwrap_or(crate::homo::caput::DEFAULT_LIP_COLOR);
                    let iris_color = head_style.iris_color.unwrap_or(crate::homo::caput::DEFAULT_IRIS_COLOR);
                    let sclera_color = head_style.sclera_color.unwrap_or(crate::homo::caput::DEFAULT_SCLERA_COLOR);
                    let iris_ratio = head_style.iris_ratio.unwrap_or(if style_anime {
                        crate::knobs::DEFAULT_IRIS_RATIO_ANIME
                    } else {
                        crate::knobs::DEFAULT_IRIS_RATIO_REALISTIC
                    }) as f32;
                    let stubble = ctx.num(node, "stubble", 0.0)?.clamp(0.0, 1.0) as f32;
                    let (s, joints, weights) = if use_atlas {
                        let make_skin_pending = || PendingAtlas::HumanSkin {
                            path: node.path.clone(),
                            part_name: part.name.clone(),
                            base_material: material.clone(),
                            skin_base,
                            lip_color,
                            style_anime,
                            stubble,
                            landmarks: part_landmarks
                                .iter()
                                .map(|l| crate::atlas_bake::AtlasLandmark { name: l.name.clone(), pos: l.pos, radius_m: l.radius_m })
                                .collect(),
                            size: atlas_size,
                            seed: pseed,
                        };
                        let make_eye_pending = || PendingAtlas::HumanEyes {
                            path: node.path.clone(),
                            part_name: part.name.clone(),
                            iris_color,
                            sclera_color,
                            iris_ratio,
                            size: atlas_size.min(512),
                            seed: pseed,
                        };
                        match piece {
                            "head" => {
                                part_pending_atlas = Some(make_skin_pending());
                                part_tri_uvs = Some(std::sync::Arc::new(built_head.head_tri_uvs));
                                part_tri_loops = Some(std::sync::Arc::new(built_head.head_tri_loops));
                                (built_head.head, built_head.head_joints, built_head.head_weights)
                            }
                            "eyes" => {
                                material = "__specula_eyes".into();
                                part_pending_atlas = Some(make_eye_pending());
                                part_tri_uvs = Some(std::sync::Arc::new(built_head.eye_tri_uvs));
                                (built_head.eyes, built_head.eye_joints, built_head.eye_weights)
                            }
                            _ => {
                                let eye_shape = built_head.eyes;
                                tally.grow(&node.path, 0, eye_shape.triangle_count())?;
                                let eye_skin = if recipe.rig.is_some() {
                                    Some(AnalyticSkin {
                                        source_bones: std::sync::Arc::clone(&head_bones),
                                        source_parents: std::sync::Arc::clone(&head_parents),
                                        positions: std::sync::Arc::new(eye_shape.positions.clone()),
                                        joints: std::sync::Arc::new(built_head.eye_joints),
                                        weights: std::sync::Arc::new(built_head.eye_weights),
                                        to_part: Affine::IDENTITY,
                                        always_fold: false,
                                    })
                                } else {
                                    None
                                };
                                extra_sub_parts.push(BuiltPart {
                                    shape: eye_shape,
                                    material: "__specula_eyes".into(),
                                    smooth_angle: smooth,
                                    lod_detail: 1.0,
                                    bones: Vec::new(),
                                    blend: None,
                                    uv_scale: None,
                                    tri_uvs: Some(std::sync::Arc::new(built_head.eye_tri_uvs)),
                                    tri_loops: None,
                                    pending_atlas: Some(make_eye_pending()),
                                    weld: Default::default(),
                                    field: None,
                                    homo_skin: None,
                                    analytic_skin: eye_skin,
                                    analytic_attrs: None,
                                    is_human_facs_body: true,
                                });
                                part_pending_atlas = Some(make_skin_pending());
                                part_tri_uvs = Some(std::sync::Arc::new(built_head.head_tri_uvs));
                                part_tri_loops = Some(std::sync::Arc::new(built_head.head_tri_loops));
                                (built_head.head, built_head.head_joints, built_head.head_weights)
                            }
                        }
                    } else {
                        match piece {
                            "head" => {
                                if skin_is_textured && part.texture.is_none() {
                                    default_uv_scale = Some(0.12);
                                }
                                part_tri_loops = Some(std::sync::Arc::new(built_head.head_tri_loops));
                                (built_head.head, built_head.head_joints, built_head.head_weights)
                            }
                            "eyes" => (built_head.eyes, built_head.eye_joints, built_head.eye_weights),
                            _ if skin_is_textured => {
                                let eye_shape = built_head.eyes;
                                tally.grow(&node.path, 0, eye_shape.triangle_count())?;
                                let eye_skin = if !coarse && recipe.rig.is_some() {
                                    Some(AnalyticSkin {
                                        source_bones: std::sync::Arc::clone(&head_bones),
                                        source_parents: std::sync::Arc::clone(&head_parents),
                                        positions: std::sync::Arc::new(eye_shape.positions.clone()),
                                        joints: std::sync::Arc::new(built_head.eye_joints),
                                        weights: std::sync::Arc::new(built_head.eye_weights),
                                        to_part: Affine::IDENTITY,
                                        always_fold: false,
                                    })
                                } else {
                                    None
                                };
                                extra_sub_parts.push(BuiltPart {
                                    shape: eye_shape,
                                    material: "__specula_eyes".into(),
                                    smooth_angle: smooth,
                                    lod_detail: 1.0,
                                    bones: Vec::new(),
                                    blend: None,
                                    uv_scale: None,
                                    tri_uvs: None,
                                    tri_loops: None,
                                    pending_atlas: None,
                                    weld: Default::default(),
                                    field: None,
                                    homo_skin: None,
                                    analytic_skin: eye_skin,
                                    analytic_attrs: None,
                                    is_human_facs_body: true,
                                });
                                if part.texture.is_none() {
                                    default_uv_scale = Some(0.12);
                                }
                                part_tri_loops = Some(std::sync::Arc::new(built_head.head_tri_loops));
                                (built_head.head, built_head.head_joints, built_head.head_weights)
                            }
                            _ => {
                                let mut s = built_head.head;
                                s.merge(&built_head.eyes);
                                let mut loops = built_head.head_tri_loops;
                                loops.resize(s.tris.len(), None);
                                part_tri_loops = Some(std::sync::Arc::new(loops));
                                let mut j = built_head.head_joints;
                                j.extend_from_slice(&built_head.eye_joints);
                                let mut w = built_head.head_weights;
                                w.extend_from_slice(&built_head.eye_weights);
                                (s, j, w)
                            }
                        }
                    };
                    tally.grow(&node.path, 0, s.triangle_count())?;
                    check_extent(&s, &node.path)?;
                    if !coarse && recipe.rig.is_some() {
                        analytic_skin = Some(AnalyticSkin {
                            source_bones: head_bones,
                            source_parents: head_parents,
                            positions: std::sync::Arc::new(s.positions.clone()),
                            joints: std::sync::Arc::new(joints),
                            weights: std::sync::Arc::new(weights),
                            to_part: Affine::IDENTITY,
                            always_fold: false,
                        });
                    }
                    s
                } else if node.op == "homo_body" {
                    let (built_body, piece) = ctx.homo_body_built(node)?;
                    let style_name = ctx.str(node, "style", "realistic");
                    hosts.insert(
                        part.name.clone(),
                        landmarks::PilusHost {
                            anchors: crate::pilus::HairAnchorSet::from_head_landmarks(&built_body.head_landmarks)
                                .with_head_mesh(&built_body.body.positions, &built_body.body.tris),
                            is_creature: false,
                            is_anime: style_name == "anime",
                        },
                    );
                    if !coarse {
                        if piece != "eyes" {
                            prebaked.facs_head_landmarks.push((out.len(), built_body.head_landmarks.clone()));
                        }
                        garment_hosts.insert(
                            part.name.clone(),
                            (GarmentHost::Human(Box::new(built_body.clone())), Affine::IDENTITY),
                        );
                    }
                    let bstyle = if !coarse {
                        let (body, shaping) = ctx.figure_body_as(node, crate::homo::SHAPING)?;
                        let man = crate::homo::Homo::new(&body, &shaping);
                        let bs = ctx.homo_body_style(node, &man)?;
                        let (lms, facts) = landmarks::emit_homo_body(&ctx, node, &body, style_name, &bs, &built_body);
                        part_landmarks.extend(lms);
                        part_anatomy = Some(facts);
                        Some(bs)
                    } else {
                        None
                    };
                    let (resolved_tier, atlas_size) = bstyle
                        .as_ref()
                        .map_or((crate::knobs::SurfaceTier::Parts, 256), |bs| {
                            resolve_part_surface(node, bs.head_style.surface, params)
                        });
                    let use_atlas = !coarse && part.texture.is_none() && resolved_tier == crate::knobs::SurfaceTier::Atlas;
                    let bone_names = std::sync::Arc::new(built_body.rig.bones.iter().map(|b| b.name.clone()).collect::<Vec<_>>());
                    let bone_parents = std::sync::Arc::new(built_body.rig.bones.iter().map(|b| b.parent).collect::<Vec<_>>());
                    let (s, joints, weights) = if let (true, Some(bs)) = (use_atlas, bstyle.as_ref()) {
                        let style_anime = style_name == "anime";
                        let skin_base = bs.head_style.skin_color.unwrap_or(crate::homo::caput::DEFAULT_SKIN_COLOR);
                        let lip_color = bs.head_style.lip_color.unwrap_or(crate::homo::caput::DEFAULT_LIP_COLOR);
                        let iris_color = bs.head_style.iris_color.unwrap_or(crate::homo::caput::DEFAULT_IRIS_COLOR);
                        let sclera_color = bs.head_style.sclera_color.unwrap_or(crate::homo::caput::DEFAULT_SCLERA_COLOR);
                        let iris_ratio = bs.head_style.iris_ratio.unwrap_or(if style_anime {
                            crate::knobs::DEFAULT_IRIS_RATIO_ANIME
                        } else {
                            crate::knobs::DEFAULT_IRIS_RATIO_REALISTIC
                        }) as f32;
                        let stubble = ctx.num(node, "stubble", 0.0)?.clamp(0.0, 1.0) as f32;
                        let make_skin_pending = || PendingAtlas::HumanSkin {
                            path: node.path.clone(),
                            part_name: part.name.clone(),
                            base_material: material.clone(),
                            skin_base,
                            lip_color,
                            style_anime,
                            stubble,
                            landmarks: part_landmarks
                                .iter()
                                .map(|l| crate::atlas_bake::AtlasLandmark { name: l.name.clone(), pos: l.pos, radius_m: l.radius_m })
                                .collect(),
                            size: atlas_size,
                            seed: pseed,
                        };
                        let make_eye_pending = || PendingAtlas::HumanEyes {
                            path: node.path.clone(),
                            part_name: part.name.clone(),
                            iris_color,
                            sclera_color,
                            iris_ratio,
                            size: atlas_size.min(512),
                            seed: pseed,
                        };
                        match piece {
                            "body" => {
                                part_pending_atlas = Some(make_skin_pending());
                                part_tri_uvs = Some(std::sync::Arc::new(built_body.body_tri_uvs));
                                part_tri_loops = Some(std::sync::Arc::new(built_body.body_tri_loops));
                                (built_body.body, built_body.body_joints, built_body.body_weights)
                            }
                            "eyes" => {
                                material = "__specula_eyes".into();
                                part_pending_atlas = Some(make_eye_pending());
                                part_tri_uvs = Some(std::sync::Arc::new(built_body.eye_tri_uvs));
                                (built_body.eyes, built_body.eye_joints, built_body.eye_weights)
                            }
                            _ => {
                                let eye_shape = built_body.eyes;
                                tally.grow(&node.path, 0, eye_shape.triangle_count())?;
                                let eye_skin = if recipe.rig.is_some() {
                                    Some(AnalyticSkin {
                                        source_bones: std::sync::Arc::clone(&bone_names),
                                        source_parents: std::sync::Arc::clone(&bone_parents),
                                        positions: std::sync::Arc::new(eye_shape.positions.clone()),
                                        joints: std::sync::Arc::new(built_body.eye_joints),
                                        weights: std::sync::Arc::new(built_body.eye_weights),
                                        to_part: Affine::IDENTITY,
                                        always_fold: false,
                                    })
                                } else {
                                    None
                                };
                                extra_sub_parts.push(BuiltPart {
                                    shape: eye_shape,
                                    material: "__specula_eyes".into(),
                                    smooth_angle: smooth,
                                    lod_detail: 1.0,
                                    bones: Vec::new(),
                                    blend: None,
                                    uv_scale: None,
                                    tri_uvs: Some(std::sync::Arc::new(built_body.eye_tri_uvs)),
                                    tri_loops: None,
                                    pending_atlas: Some(make_eye_pending()),
                                    weld: Default::default(),
                                    field: None,
                                    homo_skin: None,
                                    analytic_skin: eye_skin,
                                    analytic_attrs: None,
                                    is_human_facs_body: true,
                                });
                                let head_b = bone_names.iter().position(|n| n == "head").unwrap_or(0) as u8;
                                let jaw_b = bone_names.iter().position(|n| n == "jaw").unwrap_or(head_b as usize) as u8;
                                let tongue_b = bone_names.iter().position(|n| n == "tongue").unwrap_or(jaw_b as usize) as u8;
                                let (teeth_s, teeth_j, teeth_w) =
                                    crate::homo::caput::build_teeth(&built_body.head_landmarks, head_b, jaw_b, tongue_b);
                                tally.grow(&node.path, 0, teeth_s.triangle_count())?;
                                let teeth_skin = if recipe.rig.is_some() {
                                    Some(AnalyticSkin {
                                        source_bones: std::sync::Arc::clone(&bone_names),
                                        source_parents: std::sync::Arc::clone(&bone_parents),
                                        positions: std::sync::Arc::new(teeth_s.positions.clone()),
                                        joints: std::sync::Arc::new(teeth_j),
                                        weights: std::sync::Arc::new(teeth_w),
                                        to_part: Affine::IDENTITY,
                                        always_fold: false,
                                    })
                                } else {
                                    None
                                };
                                extra_sub_parts.push(BuiltPart {
                                    shape: teeth_s,
                                    material: "__specula_teeth_arch".into(),
                                    smooth_angle: 58.0,
                                    lod_detail: 1.0,
                                    bones: Vec::new(),
                                    blend: None,
                                    uv_scale: None,
                                    tri_uvs: None,
                                    tri_loops: None,
                                    pending_atlas: None,
                                    weld: Default::default(),
                                    field: None,
                                    homo_skin: None,
                                    analytic_skin: teeth_skin,
                                    analytic_attrs: None,
                                    is_human_facs_body: true,
                                });
                                part_pending_atlas = Some(make_skin_pending());
                                part_tri_uvs = Some(std::sync::Arc::new(built_body.body_tri_uvs));
                                part_tri_loops = Some(std::sync::Arc::new(built_body.body_tri_loops));
                                (built_body.body, built_body.body_joints, built_body.body_weights)
                            }
                        }
                    } else {
                        match piece {
                            "body" => {
                                if skin_is_textured && part.texture.is_none() {
                                    default_uv_scale = Some(0.12);
                                }
                                part_tri_loops = Some(std::sync::Arc::new(built_body.body_tri_loops));
                                (built_body.body, built_body.body_joints, built_body.body_weights)
                            }
                            "eyes" => (built_body.eyes, built_body.eye_joints, built_body.eye_weights),
                            _ if skin_is_textured => {
                                // Keep closed eyeballs on a separate untextured glossy part so skin
                                // `micro_detail` / PBR textures never paint skin over eyes; the body
                                // stays one closed shell through LOD simplification and splits `TAG_ORAL`
                                // post-LOD inside `assemble_counted` (0 open edges across all LODs).
                                let eye_shape = built_body.eyes;
                                tally.grow(&node.path, 0, eye_shape.triangle_count())?;
                                let eye_skin = if !coarse && recipe.rig.is_some() {
                                    Some(AnalyticSkin {
                                        source_bones: std::sync::Arc::clone(&bone_names),
                                        source_parents: std::sync::Arc::clone(&bone_parents),
                                        positions: std::sync::Arc::new(eye_shape.positions.clone()),
                                        joints: std::sync::Arc::new(built_body.eye_joints),
                                        weights: std::sync::Arc::new(built_body.eye_weights),
                                        to_part: Affine::IDENTITY,
                                        always_fold: false,
                                    })
                                } else {
                                    None
                                };
                                extra_sub_parts.push(BuiltPart {
                                    shape: eye_shape,
                                    material: "__specula_eyes".into(),
                                    smooth_angle: smooth,
                                    lod_detail: 1.0,
                                    bones: Vec::new(),
                                    blend: None,
                                    uv_scale: None,
                                    tri_uvs: None,
                                    tri_loops: None,
                                    pending_atlas: None,
                                    weld: Default::default(),
                                    field: None,
                                    homo_skin: None,
                                    analytic_skin: eye_skin,
                                    analytic_attrs: None,
                                    is_human_facs_body: true,
                                });
                                if part.texture.is_none() {
                                    default_uv_scale = Some(0.12);
                                }
                                part_tri_loops = Some(std::sync::Arc::new(built_body.body_tri_loops));
                                (built_body.body, built_body.body_joints, built_body.body_weights)
                            }
                            _ => {
                                let mut s = built_body.body;
                                s.merge(&built_body.eyes);
                                let mut loops = built_body.body_tri_loops;
                                loops.resize(s.tris.len(), None);
                                part_tri_loops = Some(std::sync::Arc::new(loops));
                                let mut j = built_body.body_joints;
                                j.extend_from_slice(&built_body.eye_joints);
                                let mut w = built_body.body_weights;
                                w.extend_from_slice(&built_body.eye_weights);
                                (s, j, w)
                            }
                        }
                    };
                    tally.grow(&node.path, 0, s.triangle_count())?;
                    check_extent(&s, &node.path)?;
                    if !coarse && recipe.rig.is_some() {
                        analytic_skin = Some(AnalyticSkin {
                            source_bones: bone_names,
                            source_parents: bone_parents,
                            positions: std::sync::Arc::new(s.positions.clone()),
                            joints: std::sync::Arc::new(joints),
                            weights: std::sync::Arc::new(weights),
                            to_part: Affine::IDENTITY,
                            always_fold: false,
                        });
                    }
                    s
                } else if node.op == "body_plan" {
                    let (mut built_plan, piece) = ctx.body_plan_built(node)?;
                    let plan_data = ctx.body_plan_data_resolved(node)?;
                    hosts.insert(
                        part.name.clone(),
                        landmarks::PilusHost {
                            anchors: crate::pilus::HairAnchorSet::from_body_plan(&plan_data, &built_plan),
                            is_creature: true,
                            is_anime: false,
                        },
                    );
                    if !coarse {
                        garment_hosts.insert(
                            part.name.clone(),
                            (GarmentHost::Creature(Box::new(plan_data.clone()), Box::new(built_plan.clone())), Affine::IDENTITY),
                        );
                    }
                    if !coarse {
                        let (lms, facts) = landmarks::emit_body_plan(&plan_data, &mut built_plan);
                        part_landmarks.extend(lms);
                        part_anatomy = Some(facts);
                    }
                    let plan_surface = ctx.parse_surface_spec(node)?;
                    let (resolved_tier, atlas_size) = resolve_part_surface(node, plan_surface, params);
                    let use_atlas = !coarse && part.texture.is_none() && resolved_tier == crate::knobs::SurfaceTier::Atlas;
                    let bone_names = std::sync::Arc::new(built_plan.rig.bones.iter().map(|b| b.name.clone()).collect::<Vec<_>>());
                    let bone_parents = std::sync::Arc::new(built_plan.rig.bones.iter().map(|b| b.parent).collect::<Vec<_>>());
                    let (s, joints, weights) = if use_atlas {
                        let make_coat_pending = || PendingAtlas::CreatureCoat {
                            path: node.path.clone(),
                            part_name: part.name.clone(),
                            base_material: material.clone(),
                            coat_kind: infer_coat_kind(&plan_data.name),
                            size: atlas_size,
                            seed: pseed,
                        };
                        match piece {
                            "body" => {
                                part_pending_atlas = Some(make_coat_pending());
                                part_tri_uvs = Some(std::sync::Arc::new(built_plan.body_tri_uvs));
                                (built_plan.body, built_plan.body_joints, built_plan.body_weights)
                            }
                            "extras" => (built_plan.extras, built_plan.extra_joints, built_plan.extra_weights),
                            _ => {
                                if !built_plan.extras.tris.is_empty() {
                                    let extras_s = built_plan.extras;
                                    tally.grow(&node.path, 0, extras_s.triangle_count())?;
                                    let extras_skin = if recipe.rig.is_some() {
                                        Some(AnalyticSkin {
                                            source_bones: std::sync::Arc::clone(&bone_names),
                                            source_parents: std::sync::Arc::clone(&bone_parents),
                                            positions: std::sync::Arc::new(extras_s.positions.clone()),
                                            joints: std::sync::Arc::new(built_plan.extra_joints),
                                            weights: std::sync::Arc::new(built_plan.extra_weights),
                                            to_part: Affine::IDENTITY,
                                            always_fold: false,
                                        })
                                    } else {
                                        None
                                    };
                                    extra_sub_parts.push(BuiltPart {
                                        shape: extras_s,
                                        material: "__specula_creature_extras".into(),
                                        smooth_angle: smooth,
                                        lod_detail: 1.0,
                                        bones: Vec::new(),
                                        blend: None,
                                        uv_scale: None,
                                        tri_uvs: None,
                                        tri_loops: None,
                                        pending_atlas: None,
                                        weld: Default::default(),
                                        field: None,
                                        homo_skin: None,
                                        analytic_skin: extras_skin,
                                        analytic_attrs: None,
                                        is_human_facs_body: false,
                                    });
                                }
                                part_pending_atlas = Some(make_coat_pending());
                                part_tri_uvs = Some(std::sync::Arc::new(built_plan.body_tri_uvs));
                                (built_plan.body, built_plan.body_joints, built_plan.body_weights)
                            }
                        }
                    } else {
                        match piece {
                            "body" => (built_plan.body, built_plan.body_joints, built_plan.body_weights),
                            "extras" => (built_plan.extras, built_plan.extra_joints, built_plan.extra_weights),
                            _ => {
                                let mut s = built_plan.body;
                                s.merge(&built_plan.extras);
                                let mut j = built_plan.body_joints;
                                j.extend_from_slice(&built_plan.extra_joints);
                                let mut w = built_plan.body_weights;
                                w.extend_from_slice(&built_plan.extra_weights);
                                (s, j, w)
                            }
                        }
                    };
                    tally.grow(&node.path, 0, s.triangle_count())?;
                    check_extent(&s, &node.path)?;
                    if !coarse && recipe.rig.is_some() {
                        analytic_skin = Some(AnalyticSkin {
                            source_bones: bone_names,
                            source_parents: bone_parents,
                            positions: std::sync::Arc::new(s.positions.clone()),
                            joints: std::sync::Arc::new(joints),
                            weights: std::sync::Arc::new(weights),
                            to_part: Affine::IDENTITY,
                            always_fold: false,
                        });
                    }
                    s
                } else if node.op == "pilus" {
                    let resolved_host = resolve_pilus_host(recipe, &ctx, part, node, &hosts)?;
                    let (built_hair, lod) = ctx.pilus_built_with_host(node, resolved_host.as_ref())?;
                    let chains_enabled = ctx.bool(node, "chains", true);
                    let hair_style = built_hair.style;
                    let chain_bones = built_hair.chain_bones;
                    let chain_host_parents = built_hair.chain_host_parents;
                    let bone_names_arc = std::sync::Arc::new(built_hair.bone_names);
                    let bone_parents_arc = std::sync::Arc::new(built_hair.bone_parents);
                    let m_lod = &built_hair.lod_meshes[lod.min(3)];
                    let cap_part = m_lod.parts.iter().find(|p| p.material == crate::pilus::PART_CAP);
                    let cards_part = m_lod.parts.iter().find(|p| p.material == crate::pilus::PART_CARDS);
                    let use_cards = !coarse && part.texture.is_none() && built_hair.card_texture.is_some() && cards_part.is_some();
                    let mass_pending = (!coarse && part.texture.is_none()).then(|| {
                        built_hair.mass_texture.map(|spec| PendingAtlas::PilusMass {
                            path: node.path.clone(),
                            part_name: part.name.clone(),
                            base_material: material.clone(),
                            spec,
                        })
                    }).flatten();

                    let mut chain_piece_indices = vec![out.len()];
                    let (s, uvs, tangents, joints, weights) = if let (true, Some(card_spec), Some(cp)) = (use_cards, built_hair.card_texture, cards_part) {
                        let card_pending = PendingAtlas::PilusCards {
                            path: node.path.clone(),
                            part_name: part.name.clone(),
                            base_material: material.clone(),
                            spec: card_spec,
                        };
                        let (cards_s, cards_uvs, cards_tans, cards_j, cards_w) = procgen::extract_mesh_part_as_shape(m_lod, cp);
                        if let Some(cap_p) = cap_part {
                            let (cap_s, cap_uvs, cap_tans, cap_j, cap_w) = procgen::extract_mesh_part_as_shape(m_lod, cap_p);
                            tally.grow(&node.path, 0, cards_s.triangle_count())?;
                            check_extent(&cards_s, &node.path)?;
                            let cards_pos_arc = std::sync::Arc::new(cards_s.positions.clone());
                            let cards_attrs = Some(AnalyticAttrs {
                                positions: std::sync::Arc::clone(&cards_pos_arc),
                                uvs: std::sync::Arc::new(cards_uvs),
                                tangents: std::sync::Arc::new(cards_tans),
                                to_part: Affine::IDENTITY,
                            });
                            let cards_skin = if recipe.rig.is_some() {
                                Some(AnalyticSkin {
                                    source_bones: std::sync::Arc::clone(&bone_names_arc),
                                    source_parents: std::sync::Arc::clone(&bone_parents_arc),
                                    positions: cards_pos_arc,
                                    joints: std::sync::Arc::new(cards_j),
                                    weights: std::sync::Arc::new(cards_w),
                                    to_part: Affine::IDENTITY,
                                    always_fold: true,
                                })
                            } else {
                                None
                            };
                            extra_sub_parts.push(BuiltPart {
                                shape: cards_s,
                                material: material.clone(),
                                smooth_angle: smooth,
                                lod_detail: 1.0,
                                bones: Vec::new(),
                                blend: None,
                                uv_scale: None,
                                tri_uvs: None,
                                tri_loops: None,
                                pending_atlas: Some(card_pending),
                                weld: Default::default(),
                                field: None,
                                homo_skin: None,
                                analytic_skin: cards_skin,
                                analytic_attrs: cards_attrs,
                                is_human_facs_body: false,
                            });
                            chain_piece_indices.push(out.len() + 1);
                            part_pending_atlas = mass_pending;
                            (cap_s, cap_uvs, cap_tans, cap_j, cap_w)
                        } else {
                            part_pending_atlas = Some(card_pending);
                            (cards_s, cards_uvs, cards_tans, cards_j, cards_w)
                        }
                    } else if lod == 0 {
                        part_pending_atlas = mass_pending;
                        (built_hair.shape, built_hair.uvs, built_hair.tangents, built_hair.joints, built_hair.weights)
                    } else {
                        part_pending_atlas = mass_pending;
                        (procgen::mesh_to_shape(m_lod), m_lod.uvs.clone(), m_lod.tangents.clone(), m_lod.joints.clone(), m_lod.weights.clone())
                    };
                    tally.grow(&node.path, 0, s.triangle_count())?;
                    check_extent(&s, &node.path)?;
                    let pos_arc = std::sync::Arc::new(s.positions.clone());
                    if !coarse {
                        analytic_attrs = Some(AnalyticAttrs {
                            positions: std::sync::Arc::clone(&pos_arc),
                            uvs: std::sync::Arc::new(uvs),
                            tangents: std::sync::Arc::new(tangents),
                            to_part: Affine::IDENTITY,
                        });
                        if recipe.rig.is_some() {
                            analytic_skin = Some(AnalyticSkin {
                                source_bones: bone_names_arc,
                                source_parents: bone_parents_arc,
                                positions: pos_arc,
                                joints: std::sync::Arc::new(joints),
                                weights: std::sync::Arc::new(weights),
                                to_part: Affine::IDENTITY,
                                always_fold: true,
                            });
                            if chains_enabled && !chain_bones.is_empty() {
                                pilus_chains.push(landmarks::PilusChains {
                                    piece_indices: chain_piece_indices,
                                    part_name: part.name.clone(),
                                    style: hair_style,
                                    fabric: None,
                                    chain_bones,
                                    chain_host_parents,
                                    to_part: Some(Affine::IDENTITY),
                                });
                            }
                        }
                    }
                    s
                } else if node.op == "garment" {
                    let gp = ctx.garment_params(node)?;
                    let resolved = resolve_garment_host(recipe, &ctx, part, node, &garment_hosts)?;
                    let (mut built_g, host_xf) = match resolved {
                        Some((GarmentHost::Human(hb), xf)) => {
                            let gkey = cache.map(|_| stage_cache::hash_garment_key(hb.content_hash(), &gp, &node.path, coarse));
                            let g = if let (Some(c), Some(key)) = (cache, gkey) {
                                if let Some((stage_cache::StagePayload::Stage5Garment(hit), _)) =
                                    c.get(stage_cache::StageId::AttachmentsAndWrap, key)
                                {
                                    (*hit).clone()
                                } else {
                                    let bg = crate::vestis::build_human(&hb, &gp)
                                        .map_err(|er| e(&node.path, ErrorCode::Geometry, er.to_string()))?;
                                    c.insert(
                                        stage_cache::StageId::AttachmentsAndWrap,
                                        key,
                                        stage_cache::StagePayload::Stage5Garment(std::sync::Arc::new(bg.clone())),
                                        stage_cache::TallyReplay::default(),
                                    );
                                    bg
                                }
                            } else {
                                crate::vestis::build_human(&hb, &gp)
                                    .map_err(|er| e(&node.path, ErrorCode::Geometry, er.to_string()))?
                            };
                            (g, xf)
                        }
                        Some((GarmentHost::Creature(plan_d, cb), xf)) => (
                            crate::vestis::build_creature(&plan_d, &cb, &gp)
                                .map_err(|er| e(&node.path, ErrorCode::Geometry, er.to_string()))?,
                            xf,
                        ),
                        None => (ctx.garment_built_standalone(node)?, Affine::IDENTITY),
                    };
                    if host_xf != Affine::IDENTITY {
                        built_g.shape.transform(&host_xf);
                    }
                    tally.grow(&node.path, 0, built_g.shape.triangle_count())?;
                    check_extent(&built_g.shape, &node.path)?;
                    charge(tally, &node.path, (built_g.shape.triangle_count() as u64).saturating_mul(crate::work::TIER1_SUBDIVIDE))?;
                    if !coarse {
                        masks_zones |= built_g.masks_zones;
                        for glm in built_g.landmarks {
                            let mut raw_lm = landmarks::RawLandmark {
                                name: glm.name,
                                bone_candidates: glm.bone_candidates,
                                strict_bone: false,
                                bone_path: None,
                                pos: glm.pos,
                                frame: glm.frame,
                                radius_m: glm.radius_m,
                                declared: false,
                            };
                            landmarks::transform_raw(&mut raw_lm, &host_xf);
                            part_landmarks.push(raw_lm);
                        }
                        if recipe.rig.is_some() {
                            analytic_skin = Some(AnalyticSkin {
                                source_bones: std::sync::Arc::new(built_g.bone_names),
                                source_parents: std::sync::Arc::new(built_g.bone_parents),
                                positions: std::sync::Arc::new(built_g.shape.positions.clone()),
                                joints: std::sync::Arc::new(built_g.joints),
                                weights: std::sync::Arc::new(built_g.weights),
                                to_part: Affine::IDENTITY,
                                always_fold: true,
                            });
                            for ch in built_g.chains {
                                if !ch.bones.is_empty() {
                                    let host_parent = ch.host_parent;
                                    let bones = ch
                                        .bones
                                        .into_iter()
                                        .map(|mut b| {
                                            if host_xf != Affine::IDENTITY {
                                                b.head = host_xf.apply_point(b.head);
                                                b.tail = host_xf.apply_point(b.tail);
                                            }
                                            b
                                        })
                                        .collect();
                                    pilus_chains.push(landmarks::PilusChains {
                                        piece_indices: vec![out.len()],
                                        part_name: part.name.clone(),
                                        style: crate::pilus::HairStyle::Bob,
                                        fabric: Some(ch.fabric),
                                        chain_bones: bones,
                                        chain_host_parents: vec![host_parent],
                                        to_part: Some(Affine::IDENTITY),
                                    });
                                }
                            }
                        }
                    }
                    built_g.shape
                } else {
                    ctx.shape(node)?
                };
                // Booleans, sculpts, `homo_head`, `homo_body`, `body_plan`, `pilus`, and `garment` were painted as they
                // were built (their own colours kept); everything else takes the part's colour.
                if !matches!(node.op.as_str(), "union" | "difference" | "intersection" | "sdf" | "homo_head" | "homo_body" | "body_plan" | "pilus" | "garment") {
                    shape.set_color(col);
                }
                // A body's or person's field goes with its mesh, for its normals (7.10) and, on a
                // rigged person, its `cutis` skin binding (all LODs share the LOD0 `BuiltPart`).
                let (field, homo_skin) = if coarse {
                    (None, None)
                } else if node.op == "body" {
                    (Some(FieldNormals { flesh: std::sync::Arc::new(ctx.body_plan(node)?.flesh), to_part: Affine::IDENTITY, all_lods: true }), None)
                } else if node.op == "homo" {
                    let (_, homo, _, plan) = ctx.person(node)?;
                    let flesh = std::sync::Arc::new(plan.flesh);
                    let field = Some(FieldNormals { flesh: std::sync::Arc::clone(&flesh), to_part: Affine::IDENTITY, all_lods: false });
                    let homo_skin = if recipe.rig.is_some() {
                        let names: Vec<String> = plan.defs.into_iter().map(|d| d.name).collect();
                        let hf = crate::homo::Field::from_parts((*flesh).clone(), names);
                        let widths = crate::homo::junctura::widths(&homo, &hf).map_err(|er| e(&node.path, ErrorCode::InvalidRig, er.to_string()))?;
                        let tree = widths.tree().map_err(|er| e(&node.path, ErrorCode::InvalidRig, er.to_string()))?;
                        Some(HomoSkin { flesh, map: std::sync::Arc::new(widths.map), tree: std::sync::Arc::new(tree), to_part: Affine::IDENTITY })
                    } else {
                        None
                    };
                    (field, homo_skin)
                } else {
                    (None, None)
                };
                let is_human_facs_body = matches!(node.op.as_str(), "homo_body" | "homo_head");
                let mut out = vec![BuiltPart { shape, material, smooth_angle: smooth, lod_detail: 1.0, bones: Vec::new(), blend: None, uv_scale: default_uv_scale, tri_uvs: part_tri_uvs, tri_loops: part_tri_loops, pending_atlas: part_pending_atlas, weld: Default::default(), field, homo_skin, analytic_skin, analytic_attrs, is_human_facs_body }];
                out.extend(extra_sub_parts);
                out
            }
            Source::Include { asset, params: inc_params } => {
                let path = format!("{}.include", part.path);
                if stack.len() > MAX_INCLUDE_DEPTH {
                    return Err(e(&path, ErrorCode::IncludeCycle, format!("includes nest deeper than {MAX_INCLUDE_DEPTH}: {}", stack.join(" > "))));
                }
                if stack.contains(asset) {
                    return Err(e(&path, ErrorCode::IncludeCycle, format!("include cycle: {} > {asset}", stack.join(" > "))));
                }
                tally.include(&path)?;
                let text = params
                    .library
                    .and_then(|l| l.get(asset))
                    .ok_or_else(|| e(&path, ErrorCode::UnknownAsset, format!("'{asset}' is not in the recipe library")))?;
                let child = Recipe::parse(text, params.style).map_err(|er| RecipeError { path: format!("{path}({asset}).{}", er.path), ..er })?;
                let mut vals: Vec<(String, f64)> = Vec::new();
                for (k, x) in inc_params {
                    vals.push((k.clone(), ctx.eval(x, &format!("{}.params.{k}", part.path))?));
                }
                let refs: Vec<(&str, f64)> = vals.iter().map(|(k, v)| (k.as_str(), *v)).collect();
                stack.push(asset.clone());
                let res = build_parts_full(&child, &refs, pseed, params, stack, tally, coarse, cache);
                stack.pop();
                let (built, _, _, child_lms, child_anat, mut child_pilus_chains, mut child_prebaked, child_masks) = res.map_err(|er| RecipeError { path: format!("{path}({asset}).{}", er.path), ..er })?;
                if !coarse {
                    let piece_base = out.len();
                    for c in &mut child_pilus_chains {
                        for idx in &mut c.piece_indices {
                            *idx += piece_base;
                        }
                    }
                    for (idx, _) in &mut child_prebaked.facs_head_landmarks {
                        *idx += piece_base;
                    }
                    pilus_chains.extend(child_pilus_chains);
                    part_landmarks.extend(child_lms);
                    if part_anatomy.is_none() {
                        part_anatomy = child_anat;
                    }
                    prebaked.extend(child_prebaked);
                    masks_zones |= child_masks;
                }
                tally.made_included(made_mark, &path, asset);
                built
            }
            Source::Generate(node) => {
                tally.procedural.set(true);
                let smooth = match &part.smooth_angle {
                    Some(x) => smooth_of(x, &format!("{}.smooth_angle", part.path))?,
                    None => default_smooth,
                };
                let mut gen = procgen::Gen {
                    ctx: &ctx,
                    part,
                    params,
                    stack: &mut *stack,
                    tally,
                    coarse,
                    seed: pseed,
                    smooth,
                    terrains: &mut terrains,
                    scattered: &mut scattered,
                    recipe_name: &recipe.name,
                    textures: &recipe.textures,
                };
                gen.run(node)?
            }
        };
        // A part that gives its own smooth angle is shaded by it, facets and all: the faceted
        // forms of the shape library (a cut stone) are hard-edged whatever the recipe's default
        // says, and smoothed when the part asks (an include's parts have their own).
        if part.smooth_angle.is_some() && !matches!(part.source, Source::Include { .. }) {
            pieces.iter_mut().for_each(|p| p.shape.unfacet());
        }
        // Textures: the part's material key names its texture set; UVs from its scale.
        if let Some(t) = &part.texture {
            let scale = match &part.uv_scale {
                Some(x) => {
                    let v = ctx.eval(x, &format!("{}.uv_scale", part.path))?;
                    if !(0.01..=1000.0).contains(&v) {
                        return Err(e(&format!("{}.uv_scale", part.path), ErrorCode::OutOfRange, format!("uv_scale {v} is outside 0.01..1000 m per repeat")).with_numbers(v, 1000.0));
                    }
                    v as f32
                }
                None => 1.0,
            };
            // The key names the graph wherever the part ends up (an including recipe has its own
            // texture names): a library graph by its file, an inline one by its recipe.
            let key = match recipe.textures.iter().find(|(n, _)| n == t).map(|(_, s)| s) {
                Some(TexSource::Library(lib)) => format!("lib:{lib}"),
                _ => format!("{}/{t}", recipe.name),
            };
            // The texture dresses the part's own material (a building without one: its walls);
            // a generator's other roles (a building's door, glass) keep theirs.
            let dressed = part.material.clone().or_else(|| pieces.first().map(|p| p.material.clone()));
            for p in pieces.iter_mut().filter(|p| dressed.as_ref() == Some(&p.material)) {
                p.material = format!("{}+{key}", p.material);
                p.uv_scale = Some(scale);
                p.tri_uvs = None;
                p.pending_atlas = None;
            }
        }
        if let Some(d) = &part.lod_detail {
            let v = ctx.eval(d, &format!("{}.lod_detail", part.path))? as f32;
            if !(0.0..=4.0).contains(&v) {
                return Err(e(&format!("{}.lod_detail", part.path), ErrorCode::OutOfRange, "lod_detail must be 0..4 (0 = never simplify)"));
            }
            pieces.iter_mut().for_each(|p| p.lod_detail *= v);
        }
        // Bones name this recipe's rig: an include's own bindings are replaced by this part's.
        let blend = part.blend.as_ref().map(|x| blend_value(&ctx, x, &format!("{}.blend", part.path))).transpose()?;
        for p in &mut pieces {
            p.bones = part.bones.clone();
            p.blend = blend;
        }
        // (Each triangle keeps what it was made as through the part's operations: what each
        // shape weighs is measured in the finished model.)
        for piece in &mut pieces {
            for (i, op) in part.ops.iter().enumerate() {
                ctx.apply(&mut piece.shape, op, stream_seed(pseed, &format!("op{i}")))?;
            }
            follow_field(&ctx, piece, &part.ops);
        }
        if !part.ops.is_empty() {
            let part_xf = landmarks::rigid_ops_affine(&ctx, &part.ops)?;
            if let Some(host) = hosts.get_mut(&part.name) {
                host.anchors.transform(&part_xf);
            }
            if let Some((_, gxf)) = garment_hosts.get_mut(&part.name) {
                *gxf = part_xf.then_after(gxf);
            }
            transform_pending_atlas_landmarks(&mut pieces, &part_xf);
            if !coarse && prebaked.facs_head_landmarks.len() > facs_lm_mark {
                if let Some(xf) = ctx.terrain_transform(&part.ops, Some(Affine::IDENTITY)) {
                    let mut ok = true;
                    for (_, lm) in &mut prebaked.facs_head_landmarks[facs_lm_mark..] {
                        if let Some(t_lm) = try_transform_head_landmarks(lm, &xf) {
                            *lm = t_lm;
                        } else {
                            ok = false;
                            break;
                        }
                    }
                    if !ok {
                        prebaked.facs_head_landmarks.truncate(facs_lm_mark);
                    }
                } else {
                    prebaked.facs_head_landmarks.truncate(facs_lm_mark);
                }
            }
        }
        for c in &mut pilus_chains[chain_start..] {
            c.to_part = ctx.terrain_transform(&part.ops, c.to_part);
        }
        if !coarse {
            if !part.sockets.is_empty() {
                part_landmarks.extend(landmarks::eval_sockets(&ctx, &part.sockets)?);
            }
            if !part_landmarks.is_empty() {
                let part_xf = landmarks::rigid_ops_affine(&ctx, &part.ops)?;
                for lm in &mut part_landmarks {
                    landmarks::transform_raw(lm, &part_xf);
                }
                all_landmarks.extend(part_landmarks);
            }
            if let Some(a) = part_anatomy {
                let take = match &anatomy {
                    None => true,
                    Some(prev) => prev.kind == "homo_head" && a.kind == "homo_body",
                };
                if take {
                    anatomy = Some(a);
                }
            }
        }
        if !had {
            match &part.source {
                // This part's own terrain, as generated.
                Source::Generate(node) if node.op == "terrain" => {
                    if let Some((_, t, _)) = terrains.last() {
                        tally.terrain.replace(Some(std::sync::Arc::clone(t)));
                        tally.terrain_transform.set(Some(Affine::IDENTITY));
                    }
                }
                // An include's terrain, with the transform its own parts and finish gave it.
                Source::Include { .. } => {}
                // A scatter's included items are copies, not the ground.
                _ => {
                    tally.terrain.replace(None);
                    tally.terrain_transform.set(None);
                }
            }
            if tally.terrain.borrow().is_some() {
                tally.terrain_transform.set(ctx.terrain_transform(&part.ops, tally.terrain_transform.get()));
            }
        }
        // (What the parts before a person owe after their meshes: [`procgen::Owed`].)
        if !matches!(part.source, Source::Include { .. }) {
            tally.made_vertices.set(tally.made_vertices.get().saturating_add(pieces.iter().map(|p| p.shape.positions.len() as u64).sum()));
            tally.made_triangles.set(tally.made_triangles.get().saturating_add(pieces.iter().map(|p| p.shape.triangle_count() as u64).sum()));
        }
        part_names.extend(std::iter::repeat_n(part.name.clone(), pieces.len()));
        out.extend(pieces);
    }
    for (i, op) in recipe.finish.iter().enumerate() {
        for (k, piece) in out.iter_mut().enumerate() {
            ctx.apply(&mut piece.shape, op, stream_seed(seed, &format!("finish{i}/{k}")))?;
        }
    }
    for piece in &mut out {
        follow_field(&ctx, piece, &recipe.finish);
    }
    if !recipe.finish.is_empty() {
        let finish_xf = landmarks::rigid_ops_affine(&ctx, &recipe.finish)?;
        transform_pending_atlas_landmarks(&mut out, &finish_xf);
        if !coarse && !prebaked.facs_head_landmarks.is_empty() {
            if let Some(xf) = ctx.terrain_transform(&recipe.finish, Some(Affine::IDENTITY)) {
                let mut ok = true;
                for (_, lm) in &mut prebaked.facs_head_landmarks {
                    if let Some(t_lm) = try_transform_head_landmarks(lm, &xf) {
                        *lm = t_lm;
                    } else {
                        ok = false;
                        break;
                    }
                }
                if !ok {
                    prebaked.facs_head_landmarks.clear();
                }
            } else {
                prebaked.facs_head_landmarks.clear();
            }
        }
    }
    for c in &mut pilus_chains {
        c.to_part = ctx.terrain_transform(&recipe.finish, c.to_part);
    }
    if !coarse {
        if !recipe.sockets.is_empty() {
            all_landmarks.extend(landmarks::eval_sockets(&ctx, &recipe.sockets)?);
        }
        if !all_landmarks.is_empty() {
            let finish_xf = landmarks::rigid_ops_affine(&ctx, &recipe.finish)?;
            for lm in &mut all_landmarks {
                landmarks::transform_raw(lm, &finish_xf);
            }
        }
    }
    if !had_before && tally.terrain.borrow().is_some() {
        tally.terrain_transform.set(ctx.terrain_transform(&recipe.finish, tally.terrain_transform.get()));
    }
    Ok((out, part_names, vars, all_landmarks, anatomy, pilus_chains, prebaked, masks_zones))
}

/// Transforms landmark coordinates stored on any pending human-skin atlas bake by a rigid
/// `part.ops` or `recipe.finish` affine so blush/lips/eyelids follow moved/rotated/scaled parts.
fn transform_pending_atlas_landmarks(pieces: &mut [BuiltPart], xf: &Affine) {
    if *xf == Affine::IDENTITY {
        return;
    }
    let sx = math3::length(xf.cols[0]);
    let sy = math3::length(xf.cols[1]);
    let sz = math3::length(xf.cols[2]);
    let s_avg = ((sx + sy + sz) / 3.0).max(1e-6);
    for p in pieces {
        if let Some(PendingAtlas::HumanSkin { landmarks, .. }) = p.pending_atlas.as_mut() {
            for lm in landmarks {
                lm.pos = xf.apply_point(lm.pos);
                lm.radius_m *= s_avg;
            }
        }
    }
}

/// A body/person part's field, skin binding, and face-varying atlas UVs follow the rigid
/// operations `ops` made on its mesh, or are let go where an op cannot be followed (normals fall
/// back to face normals, skinning falls back to segment binding, topology-changing ops clear stale
/// `tri_uvs` & deferred atlas bakes).
fn follow_field(ctx: &Ctx, piece: &mut BuiltPart, ops: &[Node]) {
    if let Some(f) = piece.field.take() {
        piece.field = ctx.terrain_transform(ops, Some(f.to_part)).map(|to_part| FieldNormals { to_part, ..f });
    }
    if let Some(s) = piece.homo_skin.take() {
        piece.homo_skin = ctx.terrain_transform(ops, Some(s.to_part)).map(|to_part| HomoSkin { to_part, ..s });
    }
    if let Some(s) = piece.analytic_skin.take() {
        piece.analytic_skin = ctx.terrain_transform(ops, Some(s.to_part)).map(|to_part| AnalyticSkin { to_part, ..s });
    }
    if let Some(a) = piece.analytic_attrs.take() {
        piece.analytic_attrs = ctx.terrain_transform(ops, Some(a.to_part)).map(|to_part| AnalyticAttrs { to_part, ..a });
    }
    if piece.tri_uvs.as_ref().is_some_and(|u| u.len() != piece.shape.tris.len()) {
        piece.tri_uvs = None;
        if !matches!(piece.pending_atlas, Some(PendingAtlas::PilusCards { .. } | PendingAtlas::PilusMass { .. })) {
            piece.pending_atlas = None;
        }
    }
}

struct Ctx<'a> {
    vars: &'a BTreeMap<String, f64>,
    style: &'a Style,
    seed: u64,
    tally: &'a Tally,
    /// Building the coarse far level ([`COARSE_NOTE`]): no bevels, half the segments and sides,
    /// no subdivision or displacement. Values are still checked as given.
    coarse: bool,
    /// The colour a part's boolean operands and uncoloured SDF nodes start in (the part's
    /// colour), so colours they are given themselves survive.
    paint: std::cell::Cell<Rgba>,
    /// Recipes and `.plan.json` files available in the build's library.
    library: Option<&'a BTreeMap<String, String>>,
    /// The recipe's own name (used as the species/kind scope when falling back to scoped `style.json` roles).
    recipe_name: &'a str,
    /// Optional character DNA identifier on the enclosing recipe (included in transitive stage keys).
    dna: Option<&'a str>,
    /// Optional 6-stage deterministic pipeline cache.
    cache: Option<&'a stage_cache::StageCache>,
}

fn axis_index(s: &str) -> usize {
    match s {
        "x" => 0,
        "y" => 1,
        _ => 2,
    }
}

impl Ctx<'_> {
    fn eval(&self, x: &Expr, path: &str) -> Result<f64, RecipeError> {
        let v = x.eval(&|n| self.vars.get(n).copied());
        if !v.is_finite() {
            return Err(e(path, ErrorCode::OutOfRange, "evaluated to NaN or infinity"));
        }
        Ok(v)
    }

    fn val_num(&self, v: &Val, path: &str) -> Result<f64, RecipeError> {
        match v {
            Val::Num(x) => self.eval(x, path),
            _ => Err(type_err(path, "a number")),
        }
    }

    fn num(&self, n: &Node, name: &str, default: f64) -> Result<f64, RecipeError> {
        match n.get(name) {
            Some(v) => self.val_num(v, &n.at(name)),
            None => Ok(default),
        }
    }

    /// A number in `lo..=hi`. Bevels are 0 in a coarse build.
    fn ranged(&self, n: &Node, name: &str, default: f64, lo: f64, hi: f64) -> Result<f32, RecipeError> {
        let v = self.num(n, name, default)?;
        if v < lo || v > hi {
            return Err(e(&n.at(name), ErrorCode::OutOfRange, format!("\"{name}\" is {v}, outside {lo}..{hi}")).with_numbers(v, if v > hi { hi } else { lo }));
        }
        if self.coarse && matches!(name, "bevel" | "corner_bevel") && lo <= 0.0 {
            return Ok(0.0);
        }
        Ok(v as f32)
    }

    /// The shape being built is a `what` with these outlines along its own axes and their
    /// weights ([`crate::Made`]): kept once it is built, not for what a boolean takes away.
    /// (Not for the coarse far level, whose triangles then carry nothing.)
    fn made(&self, what: &'static str, views: Vec<(Vec<V2>, f32)>) {
        if self.tally.cutting.get() > 0 || self.coarse {
            return;
        }
        self.tally.making.replace(Some((what, views)));
    }

    /// The shape being built is one the recipe names round, built with `turn_deg` between its
    /// faces at `radius_m` by its number `count` (of `value`); `ring`: round its own Y axis
    /// (not for the coarse far level, which is coarse on purpose). Kept with the shape's slot
    /// once it is built, and measured in the finished model ([`crate::facet`]).
    fn round(&self, what: &'static str, count: &'static str, c: Counted, turn_deg: f32, radius_m: f32, ring: bool) {
        if !self.coarse {
            let other = if c.value > c.range.0 as u32 { c.range.0 as u32 } else { c.value + 1 };
            // (A sphere's prediction is what it makes, and a line over a form's is its bound: no
            // second count is asked of either.)
            let alone = matches!(c.grows, crate::facet::Grows::Linear { .. } | crate::facet::Grows::Square).then(|| (other, (c.alone)(other) as u64));
            self.tally.round_notes.borrow_mut().push(crate::facet::Note {
                alone,
                what,
                count,
                count_value: c.value,
                turn_deg: f64::from(turn_deg),
                radius: f64::from(radius_m),
                ring: ring.then_some(c.value),
                primitive: None,
                least: c.range.0 as u32,
                most: c.range.1 as u32,
                grows: c.grows,
                // (Checked against the limits next, by its prediction, on top of these.)
                total_before: self.tally.triangles.get() as u64,
            });
        }
    }

    /// An integer in `lo..=hi`. A coarse build halves segment and side counts (rounding up,
    /// never below `lo`), resamples nothing and subdivides nothing.
    fn int(&self, n: &Node, name: &str, default: i64, lo: i64, hi: i64) -> Result<u32, RecipeError> {
        let v = self.num(n, name, default as f64)?;
        let r = dmath::round_f64(v);
        if r < lo as f64 || r > hi as f64 {
            return Err(e(&n.at(name), ErrorCode::OutOfRange, format!("\"{name}\" is {v}, outside {lo}..{hi}")).with_numbers(v, if r > hi as f64 { hi as f64 } else { lo as f64 }));
        }
        let r = r as u32;
        if self.coarse {
            match (name, n.op.as_str()) {
                // Half, rounded up to even (arches and round sections keep their extreme points).
                ("segments" | "sides" | "rings", _) => return Ok((r.div_ceil(2).div_ceil(2) * 2).min(r).max(lo.max(0) as u32)),
                ("resample", _) | ("levels", "subdivide") => return Ok(lo.max(0) as u32),
                _ => {}
            }
        }
        Ok(r)
    }

    fn list(&self, v: &Val, path: &str) -> Result<Vec<f32>, RecipeError> {
        match v {
            Val::List(items) => items.iter().enumerate().map(|(i, x)| self.val_num(x, &format!("{path}[{i}]")).map(|f| f as f32)).collect(),
            _ => Err(type_err(path, "a list")),
        }
    }

    fn vec3(&self, n: &Node, name: &str, default: V3) -> Result<V3, RecipeError> {
        match n.get(name) {
            Some(v) => {
                let l = self.list(v, &n.at(name))?;
                Ok([l[0], l[1], l[2]])
            }
            None => Ok(default),
        }
    }

    fn vec2(&self, n: &Node, name: &str, default: V2) -> Result<V2, RecipeError> {
        match n.get(name) {
            Some(v) => {
                let l = self.list(v, &n.at(name))?;
                Ok([l[0], l[1]])
            }
            None => Ok(default),
        }
    }

    /// A list of points, each `widths.0..=widths.1` numbers, at most `max_rows` of them, every
    /// value finite and within ±[`MAX_EXTENT_M`]. Counted before evaluating anything.
    fn rows(&self, v: &Val, path: &str, widths: (usize, usize), max_rows: usize) -> Result<Vec<Vec<f32>>, RecipeError> {
        let Val::List(rows) = v else { return Err(type_err(path, "a list of points")) };
        if rows.len() > max_rows {
            return Err(e(path, ErrorCode::Limit, format!("{} points; at most {max_rows}", rows.len())).with_numbers(rows.len() as f64, max_rows as f64));
        }
        let mut out = Vec::with_capacity(rows.len());
        for (i, r) in rows.iter().enumerate() {
            let p = format!("{path}[{i}]");
            let row = self.list(r, &p)?;
            if row.len() < widths.0 || row.len() > widths.1 {
                let want = if widths.0 == widths.1 { format!("{}", widths.0) } else { format!("{} to {}", widths.0, widths.1) };
                return Err(type_err(&p, &format!("a point of {want} numbers (got {})", row.len())));
            }
            if let Some(bad) = row.iter().find(|x| !fits(**x, MAX_EXTENT_M)) {
                return Err(e(&p, ErrorCode::OutOfRange, format!("{bad} is outside ±{MAX_EXTENT_M} m")).with_numbers(*bad as f64, MAX_EXTENT_M as f64));
            }
            out.push(row);
        }
        Ok(out)
    }

    fn bool(&self, n: &Node, name: &str, default: bool) -> bool {
        match n.get(name) {
            Some(Val::Bool(b)) => *b,
            _ => default,
        }
    }

    fn str<'n>(&self, n: &'n Node, name: &str, default: &'n str) -> &'n str {
        match n.get(name) {
            Some(Val::Str(s)) => s,
            _ => default,
        }
    }

    fn color(&self, n: &Node, name: &str) -> Rgba {
        self.style.color(self.str(n, name, "#ffffff")).unwrap_or([1.0; 4])
    }

    fn positive(&self, n: &Node, name: &str, default: f64) -> Result<f32, RecipeError> {
        self.ranged(n, name, default, 1e-4, 1e4)
    }

    /// An outline as `[x, z]` points (or `[a, b]` for sweep profiles). The point count is
    /// checked before every step that multiplies it (resample, bevel) and against `later`, the
    /// factor a caller's own corner bevel will apply, so nothing large is generated or tested.
    fn outline(&self, v: &Val, path: &str, max_points: usize, later: usize) -> Result<Vec<V2>, RecipeError> {
        let too_many = |n: usize| {
            e(path, ErrorCode::Limit, format!("the outline would have {n} points; at most {max_points}")).with_numbers(n as f64, max_points as f64)
        };
        let pts = match v {
            Val::List(_) => {
                let rows = self.rows(v, path, (2, 2), max_points)?;
                rows.iter().map(|r| [r[0], r[1]]).collect::<Vec<V2>>()
            }
            Val::Obj(n) => {
                let rot = self.ranged(n, "rotate", 0.0, -3600.0, 3600.0)? as f64;
                let size2 = |name: &str| -> Result<V2, RecipeError> {
                    let s = self.vec2(n, name, [1.0, 1.0])?;
                    if !(s[0] > 0.0 && s[1] > 0.0 && s[0] <= MAX_EXTENT_M && s[1] <= MAX_EXTENT_M) {
                        return Err(e(&n.at(name), ErrorCode::OutOfRange, format!("sizes must be in (0, {MAX_EXTENT_M}] m")));
                    }
                    Ok(s)
                };
                // A field that would do nothing is refused, never ignored: `roundness` is a
                // rectangle's, and `segments` an arch's or a rounded rectangle's.
                let round = self.ranged(n, "roundness", 0.0, 0.0, 1.0)?;
                // (`segments` goes with `roundness` whatever its value, 0 too: a roundness swept
                // down to nothing must not turn into an error at its last step.)
                let rounded = n.get("rect").is_some() && n.get("roundness").is_some();
                if n.get("roundness").is_some() && n.get("rect").is_none() {
                    return Err(e(&n.at("roundness"), ErrorCode::Geometry, "\"roundness\" rounds a \"rect\" outline: this one has none"));
                }
                if n.get("segments").is_some() && n.get("arch").is_none() && !rounded {
                    return Err(e(&n.at("segments"), ErrorCode::Geometry, "\"segments\" is an \"arch\" outline's, or a \"rect\" outline's with \"roundness\": it would do nothing here"));
                }
                let mut p: Vec<V2> = if n.get("form").is_some() {
                    let bevel = if self.ranged(n, "bevel", 0.0, 0.0, 100.0)? > 0.0 { 2 } else { 1 };
                    let rs = self.int(n, "resample", 1, 1, 64)? as usize;
                    self.form_outline(n, path, max_points, bevel * rs * later)?
                } else if let Some(pv) = n.get("points") {
                    self.rows(pv, &n.at("points"), (2, 2), max_points)?.iter().map(|r| [r[0], r[1]]).collect()
                } else if n.get("rect").is_some() {
                    let s = size2("rect")?;
                    // Roundness as one number: 0 the rectangle, 1 the ellipse as wide and as
                    // deep, and between them a superellipse (flat sides, corners that tighten
                    // as the number falls), in `segments` points.
                    if round > 0.0 {
                        let points = self.int(n, "segments", 48, 8, 256)? as usize;
                        let power = 2.0 / round.max(0.05);
                        (0..points)
                            .map(|i| {
                                let (sin, cos) = dmath::sin_cos_deg(360.0 * i as f64 / points as f64);
                                let side = |c: f64, half: f32| (half as f64 * c.signum() * dmath::pow(c.abs() as f32, 2.0 / power) as f64) as f32;
                                [side(cos, 0.5 * s[0]), side(sin, 0.5 * s[1])]
                            })
                            .collect()
                    } else {
                        poly::rect(s[0], s[1])
                    }
                } else if n.get("sides").is_some() {
                    let sides = self.int(n, "sides", 6, 3, 256)?;
                    poly::regular(sides, self.positive(n, "radius", 1.0)?, 90.0 + rot)
                } else if n.get("arch").is_some() {
                    let s = size2("arch")?;
                    poly::arch(s[0], s[1], self.int(n, "segments", 6, 2, 64)?)
                } else {
                    let pts = self.int(n, "star", 5, 3, 64)?;
                    let outer = self.positive(n, "radius", 1.0)?;
                    let inner = self.positive(n, "inner", 0.5 * outer as f64)?;
                    poly::star(pts, outer, inner, 90.0 + rot)
                };
                if n.get("rotate").is_some() && (n.get("points").is_some() || n.get("rect").is_some() || n.get("arch").is_some() || n.get("form").is_some()) {
                    let (s, c) = dmath::sin_cos_deg(rot);
                    let (s, c) = (s as f32, c as f32);
                    p = p.iter().map(|q| [q[0] * c - q[1] * s, q[0] * s + q[1] * c]).collect();
                }
                let sc = self.vec2(n, "scale", [1.0, 1.0])?;
                let off = self.vec2(n, "offset", [0.0, 0.0])?;
                if sc.iter().chain(off.iter()).any(|v| !fits(*v, MAX_EXTENT_M)) {
                    return Err(e(path, ErrorCode::OutOfRange, format!("scale and offset must be within ±{MAX_EXTENT_M}")));
                }
                p = p.iter().map(|q| [q[0] * sc[0] + off[0], q[1] * sc[1] + off[1]]).collect();
                let bevel = self.ranged(n, "bevel", 0.0, 0.0, 100.0)?;
                let rs = self.int(n, "resample", 1, 1, 64)? as usize;
                let final_count = p.len() * if bevel > 0.0 { 2 } else { 1 } * rs * later;
                if final_count > max_points {
                    return Err(too_many(final_count));
                }
                if bevel > 0.0 {
                    p = poly::bevel_corners(&poly::canonical(&p), bevel);
                }
                p = poly::resample(&p, rs as u32);
                let j = self.ranged(n, "jitter", 0.0, 0.0, 100.0)?;
                if j > 0.0 {
                    p = poly::jitter(&p, j, stream_seed(self.seed, path));
                }
                p
            }
            _ => return Err(type_err(path, "an outline")),
        };
        if pts.len() * later > max_points {
            return Err(too_many(pts.len() * later));
        }
        if pts.iter().any(|q| !(q[0].abs() <= MAX_EXTENT_M && q[1].abs() <= MAX_EXTENT_M)) {
            return Err(e(path, ErrorCode::OutOfRange, format!("outline points must be within ±{MAX_EXTENT_M} m")));
        }
        let c = poly::canonical(&pts);
        if c.len() < 3 || poly::signed_area(&c).abs() < 1e-8 {
            return Err(e(path, ErrorCode::Geometry, "an outline needs at least 3 points enclosing an area"));
        }
        if !poly::is_simple(&c) {
            return Err(e(path, ErrorCode::Geometry, "the outline crosses or touches itself"));
        }
        Ok(pts)
    }

    /// Whether the build makes a part: not when its `when` is 0. The one place the rule is read:
    /// the build and [`persons`] both call it.
    fn part_on(&self, part: &PartDef) -> Result<bool, RecipeError> {
        match &part.when {
            Some(w) => Ok(self.eval(w, &format!("{}.when", part.path))? != 0.0),
            None => Ok(true),
        }
    }

    /// Builds a shape: its triangle count is predicted (an upper bound) and checked against the
    /// part and model limits before any geometry is generated.
    fn shape(&self, n: &Node) -> Result<Shape, RecipeError> {
        let geom = |r: Result<Shape, crate::shape::GeomError>| r.map_err(|g| e(&n.path, ErrorCode::Geometry, g.0));
        let (predicted, build): (usize, Box<dyn FnOnce() -> Result<Shape, RecipeError> + '_>) = match n.op.as_str() {
            "box" => {
                let size = self.vec3(n, "size", [1.0; 3])?;
                if size.iter().any(|v| !(*v > 0.0 && *v <= MAX_EXTENT_M)) {
                    return Err(e(&n.at("size"), ErrorCode::OutOfRange, format!("box sizes must be in (0, {MAX_EXTENT_M}] m")));
                }
                let bevel = self.ranged(n, "bevel", 0.0, 0.0, 100.0)?;
                self.made("box", vec![(made::rect(size[0], size[1], bevel), 1.0), (made::rect(size[0], size[2], bevel), 1.0), (made::rect(size[2], size[1], bevel), 1.0)]);
                (60, Box::new(move || geom(Shape::cuboid(size, bevel))))
            }
            "cylinder" | "cone" => {
                let radius = self.positive(n, "radius", 1.0)?;
                let top = if n.op == "cone" { 0.0 } else { self.ranged(n, "radius_top", radius as f64, 0.0, 1e4)? };
                let height = self.positive(n, "height", 1.0)?;
                let sides = self.int(n, "sides", 12, SIDES.0, SIDES.1)?;
                let grows = crate::facet::Grows::Linear { per: 8, fixed: 0 };
                let bevel = if n.op == "cone" { 0.0 } else { self.ranged(n, "bevel", 0.0, 0.0, 100.0)? };
                let alone = |k: u32| Shape::cylinder(radius, top, height, k, bevel).map_or(0, |s| s.triangle_count());
                self.round(if n.op == "cone" { "cone" } else { "cylinder" }, "sides", Counted { value: sides, range: SIDES, grows, alone: &alone }, 360.0 / sides as f32, radius.max(top), true);
                // (Its own section, and what it is from the side, which two of its three views are.)
                self.made(if n.op == "cone" { "cone" } else { "cylinder" }, vec![(made::ngon(sides, radius.max(top)), 1.0), (made::trapezoid(radius, top, height), 2.0)]);
                (grows.at(sides) as usize, Box::new(move || geom(Shape::cylinder(radius, top, height, sides, bevel))))
            }
            "sphere" => {
                let (r, sub) = (self.positive(n, "radius", 1.0)?, self.int(n, "subdivisions", 1, SUBDIVISIONS.0, SUBDIVISIONS.1)?);
                // (A twenty-sided ball's faces turn 41.8 degrees from one to the next, and each
                // subdivision halves that.)
                let grows = crate::facet::Grows::Fourfold;
                // (Its triangles are its prediction exactly: nothing to ask.)
                self.round("sphere", "subdivisions", Counted { value: sub, range: SUBDIVISIONS, grows, alone: &|k| grows.at(k) as usize }, 41.81 / (1u32 << sub) as f32, r, false);
                self.made("sphere", vec![(made::circle(r), 1.0)]);
                (grows.at(sub) as usize, Box::new(move || Ok(Shape::sphere(r, sub))))
            }
            "torus" => {
                let radius = self.positive(n, "radius", 1.0)?;
                let tube = self.positive(n, "tube", 0.1)?;
                if tube >= radius {
                    return Err(e(&n.at("tube"), ErrorCode::OutOfRange, "tube must be smaller than radius").with_numbers(tube as f64, radius as f64));
                }
                let (segs, sides) = (self.int(n, "segments", 24, TORUS_SEGMENTS.0, TORUS_SEGMENTS.1)?, self.int(n, "sides", 8, TORUS_SIDES.0, TORUS_SIDES.1)?);
                // (Round the ring, and round the tube: two rounds, each with its own radius.)
                let by_segs = crate::facet::Grows::Linear { per: 2 * u64::from(sides), fixed: 0 };
                let by_sides = crate::facet::Grows::Linear { per: 2 * u64::from(segs), fixed: 0 };
                self.round("torus", "segments", Counted { value: segs, range: TORUS_SEGMENTS, grows: by_segs, alone: &|k| Shape::torus(radius, tube, k, sides).triangle_count() }, 360.0 / segs as f32, radius + tube, true);
                self.round("torus", "sides", Counted { value: sides, range: TORUS_SIDES, grows: by_sides, alone: &|k| Shape::torus(radius, tube, segs, k).triangle_count() }, 360.0 / sides as f32, tube, false);
                self.made("torus", vec![(made::circle(radius + tube), 1.0), (made::stadium(2.0 * (radius + tube), tube), 2.0)]);
                (by_segs.at(segs) as usize, Box::new(move || Ok(Shape::torus(radius, tube, segs, sides))))
            }
            "capsule" => {
                let (r, h) = (self.positive(n, "radius", 0.5)?, self.positive(n, "height", 2.0)?);
                let (segs, rings) = (self.int(n, "segments", 12, CAPSULE_SEGMENTS.0, CAPSULE_SEGMENTS.1)?, self.int(n, "rings", 3, CAPSULE_RINGS.0, CAPSULE_RINGS.1)?);
                // (Round its axis, and over each end: a quarter turn in `rings` bands.)
                let by_segs = crate::facet::Grows::Linear { per: 2 * (2 * u64::from(rings) + 1), fixed: 0 };
                let by_rings = crate::facet::Grows::Linear { per: 4 * u64::from(segs), fixed: 2 * u64::from(segs) };
                self.round("capsule", "segments", Counted { value: segs, range: CAPSULE_SEGMENTS, grows: by_segs, alone: &|k| Shape::capsule(r, h, k, rings).triangle_count() }, 360.0 / segs as f32, r, true);
                self.round("capsule", "rings", Counted { value: rings, range: CAPSULE_RINGS, grows: by_rings, alone: &|k| Shape::capsule(r, h, segs, k).triangle_count() }, 90.0 / rings as f32, r, false);
                self.made("capsule", vec![(made::circle(r), 1.0), (made::stadium(h.max(2.0 * r), r), 2.0)]);
                (by_segs.at(segs) as usize, Box::new(move || Ok(Shape::capsule(r, h, segs, rings))))
            }
            "plane" => {
                let size = self.vec2(n, "size", [1.0, 1.0])?;
                if size.iter().any(|v| !(*v > 0.0 && *v <= MAX_EXTENT_M)) {
                    return Err(e(&n.at("size"), ErrorCode::OutOfRange, format!("plane sizes must be in (0, {MAX_EXTENT_M}] m")));
                }
                let d = self.vec2(n, "divisions", [1.0, 1.0])?;
                if d.iter().any(|v| !(*v >= 1.0 && *v <= 256.0)) {
                    return Err(e(&n.at("divisions"), ErrorCode::OutOfRange, "divisions must be 1..256"));
                }
                let div = [d[0] as u32, d[1] as u32];
                self.made("plane", vec![(made::rect(size[0], size[1], 0.0), 1.0)]);
                (2 * div[0] as usize * div[1] as usize, Box::new(move || Ok(Shape::plane(size, div))))
            }
            "extrude" => {
                let corner = self.ranged(n, "corner_bevel", 0.0, 0.0, 100.0)?;
                let outline = self.outline(n.get("outline").unwrap(), &n.at("outline"), MAX_OUTLINE_POINTS, if corner > 0.0 { 2 } else { 1 })?;
                let cap = match n.get("cap_inset") {
                    Some(_) => {
                        let c = self.vec2(n, "cap_inset", [0.0, 0.0])?;
                        if !(c[0] > 0.0 && c[0] <= 100.0 && c[1].abs() <= 100.0) {
                            return Err(e(&n.at("cap_inset"), ErrorCode::OutOfRange, "cap_inset needs an inset in (0, 100] and a depth within ±100"));
                        }
                        Some((c[0], c[1]))
                    }
                    None => None,
                };
                let height = self.positive(n, "height", 1.0)?;
                let taper = self.ranged(n, "taper", 1.0, 0.0, 100.0)?;
                let bevel = self.ranged(n, "bevel", 0.0, 0.0, 100.0)?;
                let segments = self.int(n, "segments", 1, 1, 256)?;
                let m = outline.len() * if corner > 0.0 { 2 } else { 1 };
                // (Its outline, and from either side the box it is raised to, narrowing as it tapers.)
                let half = made::half_extents(&outline);
                self.made("extrude", vec![(outline.clone(), 1.0), (made::trapezoid(half[0], half[0] * taper, height), 1.0), (made::trapezoid(half[1], half[1] * taper, height), 1.0)]);
                let rings = segments as usize + 1 + if bevel > 0.0 { 2 } else { 0 } + if cap.is_some() { 2 } else { 0 };
                (2 * m * rings, Box::new(move || geom(Shape::extrude(&outline, height, taper, bevel, corner, segments, cap))))
            }
            "loft" => {
                let corner = self.ranged(n, "corner_bevel", 0.0, 0.0, 100.0)?;
                let outline = self.outline(n.get("outline").unwrap(), &n.at("outline"), MAX_OUTLINE_POINTS, if corner > 0.0 { 2 } else { 1 })?;
                let rows = self.rows(n.get("stations").unwrap(), &n.at("stations"), (2, 4), MAX_ROWS)?;
                if rows.len() < 2 {
                    return Err(e(&n.at("stations"), ErrorCode::Geometry, "a loft needs at least 2 stations"));
                }
                if rows.iter().any(|r| r.len() == 3) {
                    return Err(type_err(&n.at("stations"), "stations of [scale, y] or [scale, y, dx, dz]"));
                }
                let mut st = Vec::with_capacity(rows.len());
                for (i, r) in rows.iter().enumerate() {
                    if !(r[0] >= 0.0 && r[0] <= 100.0) {
                        return Err(e(&format!("{}[{i}][0]", n.at("stations")), ErrorCode::OutOfRange, "station scale must be 0..100"));
                    }
                    st.push([r[0], r[1], r.get(2).copied().unwrap_or(0.0), r.get(3).copied().unwrap_or(0.0)]);
                }
                let m = outline.len() * if corner > 0.0 { 2 } else { 1 };
                // (Its outline, and from either side its stations: each as wide as the outline
                // scaled by it, and where its shift puts it, so that a loft that leans leans.)
                let half = made::half_extents(&outline);
                let mid = outline.iter().fold([f32::INFINITY, f32::NEG_INFINITY, f32::INFINITY, f32::NEG_INFINITY], |m, p| [m[0].min(p[0]), m[1].max(p[0]), m[2].min(p[1]), m[3].max(p[1])]);
                let mid = [0.5 * (mid[0] + mid[1]), 0.5 * (mid[2] + mid[3])];
                let along_x: Vec<[f32; 3]> = st.iter().map(|r| [r[0] * half[0], r[1], r[0] * mid[0] + r[2]]).collect();
                let along_z: Vec<[f32; 3]> = st.iter().map(|r| [r[0] * half[1], r[1], r[0] * mid[1] + r[3]]).collect();
                self.made("loft", vec![(outline.clone(), 1.0), (made::leaning(&along_x), 1.0), (made::leaning(&along_z), 1.0)]);
                (2 * m * (st.len() + 1), Box::new(move || geom(Shape::loft(&outline, &st, corner))))
            }
            "lathe" => {
                let rows = self.rows(n.get("profile").unwrap(), &n.at("profile"), (2, 2), MAX_ROWS)?;
                if rows.len() < 2 {
                    return Err(e(&n.at("profile"), ErrorCode::Geometry, "a lathe profile needs at least 2 points"));
                }
                if let Some(i) = rows.iter().position(|r| r[0] < 0.0) {
                    return Err(e(&format!("{}[{i}][0]", n.at("profile")), ErrorCode::OutOfRange, "lathe radius must be ≥ 0"));
                }
                let prof: Vec<V2> = rows.iter().map(|r| [r[0], r[1]]).collect();
                let segs = self.int(n, "segments", 16, LATHE_SEGMENTS.0, LATHE_SEGMENTS.1)?;
                // (Round its axis, at its widest; its profile's own corners are its maker's.)
                let grows = crate::facet::Grows::Linear { per: 2 * (prof.len() as u64 + 1), fixed: 0 };
                let caps = self.bool(n, "caps", true);
                self.round("lathe", "segments", Counted { value: segs, range: LATHE_SEGMENTS, grows, alone: &|k| Shape::lathe(&prof, k, caps).triangle_count() }, 360.0 / segs as f32, prof.iter().map(|p| p[0]).fold(0.0f32, f32::max), true);
                self.made("lathe", vec![(made::ngon(segs, prof.iter().map(|p| p[0]).fold(0.0f32, f32::max)), 1.0), (made::mirrored(&prof), 2.0)]);
                (grows.at(segs) as usize, Box::new(move || Ok(Shape::lathe(&prof, segs, caps))))
            }
            "sweep" => {
                let profile = self.outline(n.get("profile").unwrap(), &n.at("profile"), MAX_PROFILE_POINTS, 1)?;
                let rows = self.rows(n.get("path").unwrap(), &n.at("path"), (3, 3), MAX_ROWS)?;
                let closed = self.bool(n, "closed", false);
                if rows.len() < if closed { 3 } else { 2 } {
                    return Err(e(&n.at("path"), ErrorCode::Geometry, "a sweep path needs at least 2 points (3 if closed)"));
                }
                let path: Vec<V3> = rows.iter().map(|r| [r[0], r[1], r[2]]).collect();
                if path.windows(2).any(|w| math3::length(math3::sub(w[1], w[0])) < 1e-6) {
                    return Err(e(&n.at("path"), ErrorCode::Geometry, "consecutive path points must differ"));
                }
                let scales = match n.get("scales") {
                    Some(v) => self.list(v, &n.at("scales"))?,
                    None => vec![1.0, 1.0],
                };
                if scales.iter().any(|s| !(*s >= 0.0 && *s <= 100.0)) {
                    return Err(e(&n.at("scales"), ErrorCode::OutOfRange, "scales must be 0..100"));
                }
                if !(scales.len() == 2 || scales.len() == path.len()) {
                    return Err(e(&n.at("scales"), ErrorCode::WrongType, format!("scales needs 2 values (start, end) or one per path point ({})", path.len())));
                }
                let smooth = self.int(n, "smooth", 1, 1, 16)? as usize;
                let rings = if closed { path.len() * smooth } else { (path.len() - 1) * smooth + 1 };
                if rings > MAX_SWEEP_RINGS {
                    return Err(e(&n.at("smooth"), ErrorCode::Limit, format!("the sweep would have {rings} rings; at most {MAX_SWEEP_RINGS}"))
                        .with_numbers(rings as f64, MAX_SWEEP_RINGS as f64));
                }
                let up = match n.get("up") {
                    Some(_) => Some(self.vec3(n, "up", [0.0, 1.0, 0.0])?),
                    None => None,
                };
                let twist = self.ranged(n, "twist", 0.0, -36_000.0, 36_000.0)?;
                let caps = self.bool(n, "caps", true);
                let m = profile.len();
                // (Its profile, and from the side its path laid out straight, as wide along it
                // as the profile is scaled: a horn that narrows to nothing comes to a point.)
                if !closed {
                    let half = made::half_extents(&profile);
                    let wide = half[0].max(half[1]);
                    let mut along = 0.0f32;
                    let mut side: Vec<V2> = Vec::new();
                    for (i, q) in path.iter().enumerate() {
                        if i > 0 {
                            along += math3::length(math3::sub(*q, path[i - 1]));
                        }
                        let t = if path.len() > 1 { i as f32 / (path.len() - 1) as f32 } else { 0.0 };
                        let scale = if scales.len() == path.len() { scales[i] } else { scales[0] + (scales[1] - scales[0]) * t };
                        side.push([scale * wide, along]);
                    }
                    self.made("sweep", vec![(profile.clone(), 1.0), (made::mirrored(&side), 2.0)]);
                } else {
                    // (A closed one: its profile, and its loop as smoothed, from where it spreads
                    // widest: a ring's circle, a frame's square.)
                    self.made("sweep", vec![(profile.clone(), 1.0), (made::plan(&smooth_path(&path, &scales, smooth as u32, closed).0), 1.0)]);
                }
                (
                    2 * m * (rings + 1),
                    Box::new(move || {
                        let (path, scales) = smooth_path(&path, &scales, smooth as u32, closed);
                        geom(Shape::sweep(&profile, &path, &scales, twist, closed, caps, up))
                    }),
                )
            }
            "union" | "difference" | "intersection" => return self.csg_shape(n),
            "sdf" | "figure" | "body" | "homo" => return self.sdf_shape(n),
            "homo_head" => return self.homo_head_shape(n),
            "homo_body" => return self.homo_body_shape(n),
            "body_plan" => return self.body_plan_shape(n),
            "pilus" => return self.pilus_shape(n),
            "garment" => return self.garment_shape(n),
            "form" => return self.form_shape(n),
            other => return Err(e(&n.path, ErrorCode::UnknownOp, format!("unknown shape '{other}'"))),
        };
        self.tally.grow(&n.path, 0, predicted)?;
        let mut s = build()?;
        self.hold_closed(n, &s)?;
        self.tally.made_now(&n.path, &mut s);
        self.tally.settle(predicted, s.triangle_count());
        check_extent(&s, &n.path)?;
        Ok(s)
    }

    /// A terrain's transform after `ops` (rigid ones compose onto `start`; colour ops leave it
    /// where it is), or `None` when one reshapes it (or it was reshaped already).
    fn terrain_transform(&self, ops: &[Node], start: Option<Affine>) -> Option<Affine> {
        let mut t = start?;
        for n in ops {
            if procgen::COLOUR_OPS.contains(&n.op.as_str()) {
                continue;
            }
            if let Some(w) = &n.when {
                match self.eval(w, &format!("{}.when", n.path)) {
                    Ok(0.0) => continue,
                    Ok(_) => {}
                    Err(_) => return None,
                }
            }
            match self.rig_affine(n) {
                Ok(Some(a)) => t = a.then_after(&t),
                _ => return None,
            }
        }
        Some(t)
    }

    /// The rigid transform a `finish` op applies, so a rig can follow it: `move`, `rotate`,
    /// `scale` and `mirror` without `keep`. Other ops don't move bones (`None`); a mirror that
    /// keeps both halves can't be followed and is an error.
    fn rig_affine(&self, n: &Node) -> Result<Option<Affine>, RecipeError> {
        if let Some(w) = &n.when {
            if self.eval(w, &format!("{}.when", n.path))? == 0.0 {
                return Ok(None);
            }
        }
        let pivoted = |t: Affine, pivot: V3| Affine::translate(pivot).then_after(&t.then_after(&Affine::translate(math3::scale(pivot, -1.0))));
        Ok(match n.op.as_str() {
            "move" => Some(Affine::translate(self.vec3(n, "by", [0.0; 3])?)),
            "rotate" => {
                let d = self.vec3(n, "deg", [0.0; 3])?;
                let t = Affine::rotate_euler_deg([d[0] as f64, d[1] as f64, d[2] as f64]);
                Some(pivoted(t, self.vec3(n, "pivot", [0.0; 3])?))
            }
            "scale" => {
                let by = match n.get("by") {
                    Some(Val::Num(x)) => {
                        let v = self.eval(x, &n.at("by"))? as f32;
                        [v, v, v]
                    }
                    _ => self.vec3(n, "by", [1.0; 3])?,
                };
                Some(pivoted(Affine::scale(by), self.vec3(n, "pivot", [0.0; 3])?))
            }
            "mirror" if self.bool(n, "keep", true) => {
                return Err(e(&n.path, ErrorCode::WrongType, "a rigged recipe can't finish with a mirror that keeps both halves (bones can't be duplicated): mirror the parts and use mirrored bones"));
            }
            "mirror" => {
                let mut s = [1.0; 3];
                s[axis_index(self.str(n, "axis", "x"))] = -1.0;
                Some(Affine::scale(s))
            }
            _ => None,
        })
    }

    fn jitter(&self, n: &Node) -> Result<Jitter, RecipeError> {
        match n.get("jitter") {
            Some(Val::Obj(j)) => Ok(Jitter { offset: self.vec3(j, "offset", [0.0; 3])?, rotate_deg: self.vec3(j, "rotate", [0.0; 3])?, scale: self.ranged(j, "scale", 0.0, 0.0, 0.9)? }),
            _ => Ok(Jitter::default()),
        }
    }

    fn apply(&self, s: &mut Shape, n: &Node, seed: u64) -> Result<(), RecipeError> {
        if let Some(w) = &n.when {
            if self.eval(w, &format!("{}.when", n.path))? == 0.0 {
                return Ok(());
            }
        }
        let pivoted = |t: Affine, pivot: V3| Affine::translate(pivot).then_after(&t.then_after(&Affine::translate(math3::scale(pivot, -1.0))));
        let within = |name: &str, v: V3, max: f32| -> Result<V3, RecipeError> {
            if v.iter().any(|x| !fits(*x, max)) {
                return Err(e(&n.at(name), ErrorCode::OutOfRange, format!("values must be within ±{max}")).with_numbers(v.iter().fold(0.0f32, |a, x| a.max(x.abs())) as f64, max as f64));
            }
            Ok(v)
        };
        // Ops that multiply the triangle count are checked against the limits first.
        let before = s.triangle_count();
        let predicted = match n.op.as_str() {
            "array" => before * self.int(n, "count", 2, 1, 256)? as usize,
            "radial" => before * self.int(n, "count", 6, 1, 256)? as usize,
            "mirror" if self.bool(n, "keep", true) => before * 2,
            "subdivide" => before * 4usize.pow(self.int(n, "levels", 1, 0, 4)?),
            _ => before,
        };
        self.tally.grow(&n.path, before, predicted)?;
        if let Some(times) = predicted.checked_div(before) {
            self.tally.charged(&s.owners, times as u64, predicted, None);
        }
        // Charged before it runs, by the vertices it visits or the triangles it makes.
        let v = s.positions.len() as u64;
        let units = match n.op.as_str() {
            "displace" if self.coarse => 0,
            "displace" => v * (crate::work::TIER1_DISPLACE + crate::work::TIER1_OCTAVE * self.int(n, "octaves", 2, 1, 6)? as u64),
            "subdivide" => predicted as u64 * crate::work::TIER1_SUBDIVIDE,
            "array" | "radial" | "mirror" => predicted as u64 * crate::work::TIER1_COPY + v * crate::work::TIER1_POINT,
            "weld" => v * crate::work::TIER1_WELD,
            "ao" => v * crate::work::TIER1_CAVITY,
            "noise_tint" | "bands" => v * crate::work::TIER1_TINT,
            _ => v * crate::work::TIER1_POINT,
        };
        charge(self.tally, &n.path, units)?;
        self.tally.worked(&s.owners, units);
        use crate::facet::{linear, Moved};
        let mut mv: Option<Moved> = None;
        match n.op.as_str() {
            "move" => s.transform(&Affine::translate(within("by", self.vec3(n, "by", [0.0; 3])?, MAX_EXTENT_M)?)),
            "rotate" => {
                let d = within("deg", self.vec3(n, "deg", [0.0; 3])?, 36_000.0)?;
                let t = Affine::rotate_euler_deg([d[0] as f64, d[1] as f64, d[2] as f64]);
                let t = pivoted(t, within("pivot", self.vec3(n, "pivot", [0.0; 3])?, MAX_EXTENT_M)?);
                mv = Some(Moved::Linear(linear(&t)));
                s.transform(&t);
            }
            "scale" => {
                let by = match n.get("by") {
                    Some(Val::Num(x)) => {
                        let v = self.eval(x, &n.at("by"))? as f32;
                        [v, v, v]
                    }
                    _ => self.vec3(n, "by", [1.0; 3])?,
                };
                if by.iter().any(|v| !(v.abs() >= 1e-4 && v.abs() <= 1e4)) {
                    return Err(e(&n.at("by"), ErrorCode::OutOfRange, "scale factors must be 1e-4..1e4 in size"));
                }
                let t = pivoted(Affine::scale(by), within("pivot", self.vec3(n, "pivot", [0.0; 3])?, MAX_EXTENT_M)?);
                mv = Some(Moved::Linear(linear(&t)));
                s.transform(&t);
            }
            "mirror" => {
                let (axis, keep) = (axis_index(self.str(n, "axis", "x")), self.bool(n, "keep", true));
                let mut m = [1.0f32; 3];
                m[axis] = -1.0;
                let m = linear(&Affine::scale(m));
                mv = Some(if keep { Moved::Copies(vec![linear(&Affine::IDENTITY), m]) } else { Moved::Linear(m) });
                s.mirror(axis, keep);
            }
            "array" => {
                let mut rng = Rng::new(seed, 1);
                let jitter = self.jitter(n)?;
                let copies = s.array_linear(self.int(n, "count", 2, 1, 256)?, within("offset", self.vec3(n, "offset", [0.0; 3])?, MAX_EXTENT_M)?, &mut rng, &jitter);
                mv = Some(Moved::Copies(copies.iter().map(linear).collect()));
            }
            "radial" => {
                let mut rng = Rng::new(seed, 2);
                let axis = self.vec3(n, "axis", [0.0, 1.0, 0.0])?;
                if math3::length(axis).is_nan() || math3::length(axis) < 1e-6 {
                    return Err(e(&n.at("axis"), ErrorCode::OutOfRange, "axis must not be zero"));
                }
                let angle = self.ranged(n, "angle", 360.0, -3600.0, 3600.0)?;
                let jitter = self.jitter(n)?;
                let copies = s.array_radial(self.int(n, "count", 6, 1, 256)?, axis, angle as f64, &mut rng, &jitter);
                mv = Some(Moved::Copies(copies.iter().map(linear).collect()));
            }
            "subdivide" => s.subdivide(self.int(n, "levels", 1, 0, 4)?),
            "displace" => {
                let amount = self.ranged(n, "amount", 0.0, -100.0, 100.0)?;
                if self.coarse {
                    return Ok(()); // surface detail: none at the far level
                }
                let axes = within("axes", self.vec3(n, "axes", [1.0; 3])?, 10.0)?;
                mv = Some(Moved::Displaced(f64::from(amount.abs() * axes.iter().fold(0.0f32, |m, a| m.max(a.abs())))));
                s.displace(amount, self.positive(n, "scale", 0.5)?, self.int(n, "octaves", 2, 1, 6)?, seed, axes);
            }
            "taper" => {
                mv = Some(Moved::Unknown("tapered (not affine)"));
                s.taper(axis_index(self.str(n, "axis", "y")), self.ranged(n, "from", 1.0, 0.0, 100.0)?, self.ranged(n, "to", 1.0, 0.0, 100.0)?)
            }
            "twist" => {
                mv = Some(Moved::Unknown("twisted (not affine)"));
                s.twist(self.ranged(n, "deg_per_m", 0.0, -36_000.0, 36_000.0)? as f64)
            }
            "lean" => {
                let l = [self.ranged(n, "x", 0.0, -100.0, 100.0)?, self.ranged(n, "z", 0.0, -100.0, 100.0)?];
                mv = Some(Moved::Linear([[1.0, 0.0, 0.0], [f64::from(l[0]), 1.0, f64::from(l[1])], [0.0, 0.0, 1.0]]));
                s.lean(l)
            }
            "bend" => {
                mv = Some(Moved::Unknown("bent (not affine)"));
                s.bend(self.ranged(n, "deg_per_m", 0.0, -720.0, 720.0)? as f64)
            }
            "weld" => {
                // A weld that merges a round shape's own points leaves it another shape than the
                // one recorded (fewer points round it than its count): not measured. One that
                // merges only points at one place leaves it as it was.
                let eps = self.ranged(n, "eps", 1e-4, 1e-7, 1.0)?;
                let had = self.tally.round_points(s);
                s.weld(eps);
                let merged: Vec<u32> = self.tally.round_points(s).into_iter().zip(had).filter(|(now, was)| now.1 < was.1).map(|(now, _)| now.0).collect();
                if !merged.is_empty() {
                    self.tally.moved(&merged, &Moved::Unknown("welded: a weld merged points of it, so it is not what its count made"));
                }
            }
            "color" => s.set_color(self.color(n, "color")),
            "gradient" => {
                let range = self.vec2(n, "range", [0.0, 1.0])?;
                if range.iter().any(|v| !fits(*v, MAX_EXTENT_M)) {
                    return Err(e(&n.at("range"), ErrorCode::OutOfRange, format!("range must be within ±{MAX_EXTENT_M}")));
                }
                s.gradient(&Gradient {
                    axis: axis_index(self.str(n, "axis", "y")),
                    from: self.color(n, "from"),
                    to: self.color(n, "to"),
                    range,
                    absolute: self.bool(n, "absolute", false),
                    strength: self.ranged(n, "strength", 1.0, 0.0, 1.0)?,
                    keep_outside: self.bool(n, "keep_outside", false),
                });
            }
            "bands" => {
                let colors: Vec<Rgba> = match n.get("colors") {
                    Some(Val::List(items)) => items.iter().map(|v| if let Val::Str(c) = v { self.style.color(c).unwrap_or([1.0; 4]) } else { [1.0; 4] }).collect(),
                    _ => Vec::new(),
                };
                s.bands(axis_index(self.str(n, "axis", "y")), &colors, self.positive(n, "width", 1.0)?, self.ranged(n, "wobble", 0.0, 0.0, 100.0)?, seed);
            }
            "noise_tint" => s.noise_tint(self.ranged(n, "amount", 0.1, 0.0, 1.0)?, self.positive(n, "scale", 0.5)?, seed),
            "ao" => s.concavity_shade(self.ranged(n, "amount", 0.35, 0.0, 1.0)?),
            "ground_shade" => s.ground_shade(self.ranged(n, "amount", 0.3, 0.0, 1.0)?, self.positive(n, "height", 0.5)?),
            "bevel_tint" => s.bevel_tint = Some((self.color(n, "color"), self.ranged(n, "amount", 1.0, 0.0, 1.0)?)),
            other => return Err(e(&n.path, ErrorCode::UnknownOp, format!("unknown op '{other}'"))),
        }
        if let Some(mv) = mv {
            self.tally.moved(&s.owners, &mv);
        }
        self.tally.settle(predicted, s.triangle_count());
        // An op stopped part way by a cancel fails here.
        charge(self.tally, &n.path, 0)?;
        check_extent(s, &n.path)
    }
}

/// Every vertex finite and within ±[`MAX_EXTENT_M`].
/// `|v| ≤ max`, and false for NaN.
fn fits(v: f32, max: f32) -> bool {
    v.abs() <= max
}

fn check_extent(s: &Shape, path: &str) -> Result<(), RecipeError> {
    if let Some(p) = s.positions.iter().find(|p| !p.iter().all(|v| v.abs() <= MAX_EXTENT_M)) {
        let worst = p.iter().fold(0.0f32, |a, v| if v.is_finite() { a.max(v.abs()) } else { f32::INFINITY });
        return Err(e(path, ErrorCode::Limit, format!("a vertex reached {p:?}; coordinates must stay within ±{MAX_EXTENT_M} m"))
            .with_numbers(worst as f64, MAX_EXTENT_M as f64));
    }
    Ok(())
}

/// Uniform Catmull–Rom resampling: `smooth` segments per span (1 = unchanged). Scales are
/// interpolated linearly (2 values = start/end).
fn smooth_path(path: &[V3], scales: &[f32], smooth: u32, closed: bool) -> (Vec<V3>, Vec<f32>) {
    let n = path.len();
    let scale_at = |i: usize| -> f32 {
        if scales.len() == n {
            scales[i]
        } else {
            let t = if n > 1 { i as f32 / (n - 1) as f32 } else { 0.0 };
            scales[0] + (scales[1] - scales[0]) * t
        }
    };
    let base_scales: Vec<f32> = (0..n).map(scale_at).collect();
    if smooth <= 1 {
        return (path.to_vec(), base_scales);
    }
    let get = |i: isize| -> V3 {
        if closed {
            path[i.rem_euclid(n as isize) as usize]
        } else {
            path[i.clamp(0, n as isize - 1) as usize]
        }
    };
    let spans = if closed { n } else { n - 1 };
    let mut out = Vec::new();
    let mut sc = Vec::new();
    for i in 0..spans {
        let (p0, p1, p2, p3) = (get(i as isize - 1), get(i as isize), get(i as isize + 1), get(i as isize + 2));
        let (s1, s2) = (base_scales[i], base_scales[(i + 1) % n]);
        for k in 0..smooth {
            let t = k as f32 / smooth as f32;
            let (t2, t3) = (t * t, t * t * t);
            let mut p = [0.0f32; 3];
            for c in 0..3 {
                p[c] = 0.5
                    * ((2.0 * p1[c])
                        + (-p0[c] + p2[c]) * t
                        + (2.0 * p0[c] - 5.0 * p1[c] + 4.0 * p2[c] - p3[c]) * t2
                        + (-p0[c] + 3.0 * p1[c] - 3.0 * p2[c] + p3[c]) * t3);
            }
            out.push(p);
            sc.push(s1 + (s2 - s1) * t);
        }
    }
    if !closed {
        out.push(path[n - 1]);
        sc.push(base_scales[n - 1]);
    }
    (out, sc)
}

/// The flesh a `body` shape (`{"op": "body", ...}`, as [`crate::homo::Homo::recipe`] writes it)
/// builds, as a build makes it, and its bones' names in the numbering
/// [`crate::caro::PartOf::Bone`] uses (a mirrored bone's twin after it, named `_r`): what a
/// check of the field reads, with no mesh. The shape is checked as a recipe's is; it may name
/// no variables.
pub(crate) fn body_flesh(shape: &Json) -> Result<(crate::caro::Flesh, Vec<String>), RecipeError> {
    let style = Style::default();
    let vars = BTreeMap::new();
    let tally = Tally::default();
    let ctx = Ctx { vars: &vars, style: &style, seed: 0, tally: &tally, coarse: false, paint: std::cell::Cell::new([1.0; 4]), library: None, recipe_name: "", dna: None, cache: None };
    let parser = Parser { style: &style, known: BTreeSet::new() };
    let node = parser.node("shape", shape, "body", caro::BODY_FIELDS, true)?;
    let plan = ctx.body_plan(&node)?;
    Ok((plan.flesh, plan.defs.into_iter().map(|d| d.name).collect()))
}

/// A person a recipe's part makes (`{"op": "homo", ...}` as the part's own shape), resolved as a
/// build resolves it ([`persons`]).
#[derive(Clone, Debug)]
pub struct PersonPart {
    /// The part's name.
    pub part: String,
    /// The shape's path in the recipe (`parts[0].shape`).
    pub path: String,
    /// The person, at rest: its numbers as the build reads them.
    pub homo: crate::homo::Homo,
    /// What moves the person away from its own frame in the model (the part's `ops` and the
    /// shape's own placing fields, by name): empty when the body's frame is the model's.
    pub moved_by: Vec<String>,
}

/// The shape fields that place or reshape an SDF node in the model (`sdf_node!`'s shared fields
/// but its colour): a person carrying one is not in its own frame.
const PLACING: [&str; 12] = ["at", "rotate", "scale", "stretch", "mirror", "repeat", "elongate", "twist", "bend", "round", "shell", "displace"];

/// A person part the build does not make: its `when` is 0 at the values asked.
#[derive(Clone, Debug, PartialEq)]
pub struct NotBuilt {
    /// The part's name.
    pub part: String,
    /// The path of the `when` that switched it off (`parts[1].when`).
    pub when: String,
}

/// The people a recipe makes ([`persons`]).
#[derive(Clone, Debug)]
pub struct Persons {
    /// The people the build makes, in the recipe's order.
    pub people: Vec<PersonPart>,
    /// The person parts it does not make, with the `when` that says so.
    pub not_built: Vec<NotBuilt>,
    /// Whether the recipe binds a skin (`rig`).
    pub skinned: bool,
}

/// The people a recipe's parts make as their own shape, found by the build's own decisions: a part
/// whose `when` is 0 is not built ([`Ctx::part_on`], listed in `not_built`), and each person is
/// resolved by the build's own [`Ctx::person`] at the build's seed (`seed`, else the recipe's), so
/// a recipe the build refuses for a person (a `smooth` past the widest join among them) is refused
/// here with the build's error. A person inside a boolean, a generator or an include is not
/// looked for.
pub fn persons(recipe: &Recipe, values: &[(&str, f64)], seed: Option<u64>, style: &Style) -> Result<Persons, RecipeError> {
    let vars = eval_vars(recipe, values)?;
    let tally = Tally::default();
    let ctx = Ctx { vars: &vars, style, seed: seed.unwrap_or(recipe.seed), tally: &tally, coarse: false, paint: std::cell::Cell::new([1.0; 4]), library: None, recipe_name: &recipe.name, dna: recipe.dna.as_deref(), cache: None };
    let (mut people, mut not_built) = (Vec::new(), Vec::new());
    for part in &recipe.parts {
        let Source::Shape(n) = &part.source else { continue };
        if n.op != "homo" {
            continue;
        }
        if !ctx.part_on(part)? {
            not_built.push(NotBuilt { part: part.name.clone(), when: format!("{}.when", part.path) });
            continue;
        }
        let (_, homo, _, _) = ctx.person(n)?;
        let mut moved_by: Vec<String> = part.ops.iter().map(|o| format!("ops.{}", o.op)).collect();
        moved_by.extend(PLACING.iter().filter(|f| n.get(f).is_some()).map(|f| (*f).to_string()));
        people.push(PersonPart { part: part.name.clone(), path: n.path.clone(), homo, moved_by });
    }
    Ok(Persons { people, not_built, skinned: recipe.rig.is_some() })
}

mod caro;
mod form;
mod landmarks;
mod procgen;
mod schema;
pub mod stage_cache;
pub mod stage_cache_codec;
pub use landmarks::{AnatomyFacts, ModelLandmark, SecondaryChainMeta, MAX_MODEL_LANDMARKS, MAX_MODEL_SECONDARY_BONES};
pub use schema::{schema, SCHEMA_BODY_PLAN_EXAMPLE, SCHEMA_EXAMPLE, SCHEMA_FIRST_BYTES, SCHEMA_FIRST_HEADROOM, SCHEMA_OF_BYTES, SCHEMA_PERSON_EXAMPLE, SCHEMA_PILUS_EXAMPLE};
pub use procgen::{generator_names, sdf_names, MAX_BUILD_WORK, MAX_KIND_VARIANTS, MAX_PERSON_SEARCH_WORK};
pub use stage_cache::{
    attach_shared_stage_disk_store, shared_stage_cache, DiskStageCache, StageCache,
    StageCacheStats, StageId, DEFAULT_STAGE6_CACHE_BYTES, DEFAULT_STAGE_CACHE_BYTES,
    MAX_STAGE6_SINGLE_ENTRY_BYTES,
};
pub use stage_cache_codec::{StageDiskStore, MODEL_SOURCE_FINGERPRINT};

#[cfg(test)]
mod tests;
