//! Recipe glue for procedural tiers 2-4: boolean and SDF shapes, the building, scatter and
//! terrain generators, and texture graphs. Parsing reuses the recipe schema machinery (strict
//! fields, expressions, paths); building converts to the pure modules ([`crate::csg`],
//! [`crate::sdf`], [`crate::building`], [`crate::scatter`], [`crate::terrain`],
//! [`crate::texgraph`]) and charges everything to the build's tally.

use std::sync::Arc;

use super::*;
use crate::building::{self, BuildingSpec, Role, RoofKind};
use crate::csg::{self, Bevel, CsgErrorKind, CsgOp, CsgTree};
use crate::scatter::{self, ScatterSpec};
use crate::sdf;
use crate::terrain::{self, Terrain, TerrainSpec};
use crate::texgraph::{self, TexGraph, TextureSet};

mod arbor;

/// Most operands of one boolean, items of one scatter, variants of one item.
pub(super) const MAX_OPERANDS: usize = 64;
const MAX_ITEMS: usize = 16;
const MAX_VARIANTS: u32 = 8;
/// Variants of one item that names a kind (`"kind"`): a crowd of specimens, each its own
/// recipe. Each is built once as a template, so the build's work budget bounds them as any
/// variant is bounded; a kind's specimen is a few dozen parts.
pub const MAX_KIND_VARIANTS: u32 = 32;
/// Stats entries one build keeps.
const MAX_STATS: usize = 64;
/// Work units ([`crate::work`], ≈ ns: boolean classifications, SDF evaluations, terrain
/// visits, scatter candidates, texture bakes) one model build may spend on all its booleans,
/// sculpts, generators and textures together, includes too.
pub const MAX_BUILD_WORK: u64 = crate::work::MAX_BUILD;
/// Work units one build may spend, besides [`MAX_BUILD_WORK`], finding the grid of a person
/// whose first grid needs more than the build may spend (`homo`; review 3 of the person): the
/// first try, the mesh whose work is counted, and a try that confirms the estimate, when they are
/// not the mesh used, and the whole work of a try of the build that ran past its work
/// ([`super::build_recipe`]). Three times the build's, so that the first try (up to the build's
/// work) and a confirming try (up to it again) both fit with the counted mesh. Every unit is
/// counted and said (the shape's stat, `search_work`); it stops the search, and is not a bound on
/// what one build spends (review 6 of the person, its fix 4). The probes are capped by what is
/// left of it, but a person's first mesh, made on its first grid at up to the build's work `M`
/// before the search, is charged in full where it is not the one used; the loop starts no try
/// once this is passed, and a try's own work is at most `M`. So one `model_build` spends at most
/// `(4 + P) · M` in all, `P` the people of its last try: **five times a build's work for one
/// person**, six for two (with what a refused meshing counts past its cap, a few thousand units).
/// Measured: the median man and the tallest heaviest woman with the default levels, refused after
/// two tries, 3.58 times (5,370,191,758 work units, the last try's own included). The tallest heaviest
/// woman alone spends about 1.3 times besides.
pub const MAX_PERSON_SEARCH_WORK: u64 = 3 * MAX_BUILD_WORK;

/// How a person's meshing work falls to its coarse rebuild's grid: as the grid's ratio to this
/// power. The engine's own estimate (measured between 48 and 128: the 1.8th to the 2.2nd power;
/// the least is taken). It is the safe side only where the grid is above the coarse rebuild's:
/// where a person is lowered under it (a grid under half its first, as the tallest heaviest woman
/// on 48 to 56 against a coarse grid of 59 to 64), `(r_c/r)^1.8` is under `(r_c/r)^2.2` and
/// under-estimates; the build catches it ([`super::build_recipe`]) at the cost of a try (review 6
/// of the person, its fix 5).
const COARSE_WORK_POWER: f64 = 1.8;

/// A mesh's counts: its work, positions and triangles.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Counts {
    pub work: u64,
    pub vertices: u64,
    pub triangles: u64,
}

/// What the build charges after a person's mesh, as its grid search knows it (FABRICA.md, "The
/// search's charge"; review 5 of the person, its points 1 and 4), in the order charged:
/// - the paint edits, [`crate::work::PAINT_VERTEX`] a position for each (known);
/// - `parts`, [`crate::work::ASSEMBLE_VERTEX`] a position (known);
/// - with levels of detail, the coarse rebuild: the recipe again with this shape whole on half
///   its first grid, then that mesh's positions at `ASSEMBLE_VERTEX` (counted, where a try of the
///   search was that mesh; else the engine's estimate, the work by [`COARSE_WORK_POWER`] and the
///   positions and triangles by the square of the grids' ratio);
/// - each level simplified, [`crate::work::SIMPLIFY_TRIANGLE`] a triangle of the first level
///   (known): every level, less the first where the coarse rebuild is predicted to save (its
///   triangles at most 0.8 of the mesh's: the build takes it under 0.9);
/// - the collider, its charge for each vertex of the first level as assembled, which splits a
///   position where its faces turn past the part's smooth angle and at texture seams: not known
///   when the grid is chosen, and bounded by three times the triangles (each assembled vertex is
///   one corner of a triangle at least; proved, the finalizing makes no other).
///
/// The same for the parts built before it, from their positions and triangles, and the coarse
/// rebuild the people among them were estimated to cost. Not reserved: a part's or the recipe's
/// operations after the mesh, later parts, other parts' coarse rebuild, textures. The build
/// verifies them only where their charge is refused at the build's own work (a charge's limit) or
/// a person is refused for its work: a procedural part after a person (a sculpt, a boolean, a
/// scatter, terrain) is refused at the work the build had left, and that is not tried again
/// with the person lowered, though a lower grid may fit (review 6 of the person, its fix 2:
/// `a_procedural_part_after_a_person_is_refused_though_a_build_fits`).
#[derive(Clone, Copy, Debug)]
pub(super) struct Owed {
    after: super::After,
    vertices: u64,
    triangles: u64,
    coarse: u64,
    coarse_res: u32,
    /// Positions of earlier `homo` parts (only `homo` parts owe `FieldNormals::shade`).
    homo_vertices: u64,
    /// Estimated analytical `FieldNormals::shade` work per vertex on a `homo` part (LOD0 only).
    normal_per_vertex: u64,
}

/// [`Owed::after`] for one mesh: what grows with its grid, what does not, its coarse rebuild,
/// and how many levels are simplified.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Following {
    pub grows: u64,
    pub fixed: u64,
    pub coarse: u64,
    pub simplified: u64,
}

impl Following {
    pub(super) fn total(&self) -> u64 {
        self.grows.saturating_add(self.fixed)
    }

    /// What it is, in words, for a refusal.
    pub(super) fn said(&self, owed: Owed) -> String {
        format!("{} work units: assembling and the collider's points, {} level(s) of detail simplified, a coarse rebuild of about {}, and about {} owed by the parts before it", self.total(), self.simplified, self.coarse, owed.before())
    }
}

impl Owed {
    pub(super) fn of(tally: &super::Tally, coarse_res: u32, normal_per_vertex: u64) -> Owed {
        Owed {
            after: tally.after.get(),
            vertices: tally.made_vertices.get(),
            triangles: tally.made_triangles.get(),
            coarse: tally.coarse_owed.get(),
            coarse_res,
            homo_vertices: tally.homo_vertices.get(),
            normal_per_vertex,
        }
    }

    /// What each position is charged after its mesh, and each triangle (the collider's bound).
    fn per_vertex(&self) -> u64 {
        crate::work::ASSEMBLE_VERTEX.saturating_add(self.after.edits.saturating_mul(crate::work::PAINT_VERTEX))
    }

    fn per_triangle(&self, simplified: u64) -> u64 {
        (3 * self.after.per_point).saturating_add(simplified.saturating_mul(crate::work::SIMPLIFY_TRIANGLE))
    }

    /// What the parts before it owe after their meshes (every level simplified).
    pub(super) fn before(&self) -> u64 {
        let charged = self
            .vertices
            .saturating_mul(self.per_vertex())
            .saturating_add(self.homo_vertices.saturating_mul(self.normal_per_vertex))
            .saturating_add(self.triangles.saturating_mul(self.per_triangle(self.after.levels)));
        charged.saturating_add(if self.after.levels > 0 { self.coarse } else { 0 })
    }

    /// The charges after a mesh of counts `c` on the grid `at`, `seen` the coarse rebuild's own
    /// mesh where a try counted it.
    pub(super) fn after(&self, at: u32, c: Counts, seen: Option<Counts>) -> Following {
        let levels = self.after.levels;
        let target_coarse = self.coarse_res.min((at / 2).max(4));
        let coarse_mesh = (levels > 0).then(|| {
            seen.filter(|_| target_coarse == self.coarse_res).unwrap_or_else(|| {
                let q = f64::from(target_coarse) / f64::from(at.max(1));
                let by = |x: u64, p: f64| (x as f64 * dmath::exp_f64(p * dmath::ln_f64(q))) as u64;
                Counts { work: by(c.work, COARSE_WORK_POWER), vertices: by(c.vertices, 2.0), triangles: by(c.triangles, 2.0) }
            })
        });
        let coarse = coarse_mesh.map_or(0, |k| k.work.saturating_add(k.vertices.saturating_mul(crate::work::ASSEMBLE_VERTEX)));
        let simplified = match coarse_mesh {
            None => 0,
            Some(k) if k.triangles.saturating_mul(5) <= c.triangles.saturating_mul(4) => levels - 1,
            Some(_) => levels,
        };
        let grows = c
            .vertices
            .saturating_mul(self.per_vertex().saturating_add(self.normal_per_vertex))
            .saturating_add(c.triangles.saturating_mul(self.per_triangle(simplified)));
        let before = self
            .vertices
            .saturating_mul(self.per_vertex())
            .saturating_add(self.homo_vertices.saturating_mul(self.normal_per_vertex))
            .saturating_add(self.triangles.saturating_mul(self.per_triangle(simplified)));
        let fixed = before.saturating_add(coarse).saturating_add(if levels > 0 { self.coarse } else { 0 });
        Following { grows, fixed, coarse, simplified }
    }
}
/// Ops that only colour a shape (a terrain stays where its heights say).
pub(super) const COLOUR_OPS: &[&str] = &["color", "gradient", "bands", "noise_tint", "ao", "ground_shade", "bevel_tint"];

// ---------------------------------------------------------------------------------------------
// Schema

pub(super) const CSG_FIELDS: &[Field] = &[r("of", Operands), o("bevel", Num), o("bevel_segments", Int)];
pub(super) const SDF_FIELDS: &[Field] = &[r("tree", Sdf), o("resolution", Int), o("bounds", Rows)];
/// A human figure from a measured body ([`crate::figure`]): its sex, its stature (metres), its
/// build (0 is the usual weight for the stature) or its weight (kilograms), its age (years),
/// its traits by name (standard deviations), and how far its arms and legs are held out.
pub(super) const FIGURE_FIELDS: &[Field] = &[
    r("sex", Choice(&["female", "male"])),
    o("part", Choice(&crate::figure::Part::NAMES)),
    o("stature", Num),
    o("build", NumOrChoice(&specula_corpus::BuildPreset::NAMES)),
    o("weight", Num),
    o("age", Num),
    o("traits", Ranges),
    o("arms", Num),
    o("legs", Num),
    o("smooth", Num),
    o("resolution", Int),
];
/// A person from a measured body ([`crate::homo`]): the figure's fields but its part, grown as
/// one `body` round the body's own skeleton.
pub(super) const HOMO_FIELDS: &[Field] = &[
    r("sex", Choice(&["female", "male"])),
    o("stature", Num),
    o("build", NumOrChoice(&specula_corpus::BuildPreset::NAMES)),
    o("weight", Num),
    o("age", Num),
    o("traits", Ranges),
    o("arms", Num),
    o("legs", Num),
    o("smooth", Num),
    o("resolution", Int),
];
/// A person's rig (`"rig": { "homo": { ... } }`): [`HOMO_FIELDS`] plus optional `"jaw": true`
/// (19th bone), `"expressions": true` (+10 facial expression bones = 29 bones), `"style"` and
/// `"overrides"` matching `"op": "homo_body"`.
pub(super) const HOMO_RIG_FIELDS: &[Field] = &[
    r("sex", Choice(&["female", "male"])),
    o("stature", Num),
    o("build", NumOrChoice(&specula_corpus::BuildPreset::NAMES)),
    o("weight", Num),
    o("age", Num),
    o("traits", Ranges),
    o("arms", Num),
    o("legs", Num),
    o("smooth", Num),
    o("resolution", Int),
    o("jaw", Bool),
    o("expressions", Bool),
    o("expressions_full", Bool),
    o("hands", Bool),
    o("style", Choice(&["realistic", "anime"])),
    o("overrides", NumMap),
];
/// A sculpted parametric human head (`"op": "homo_head"`, [`crate::homo::caput`]): closed quad
/// mesh driven by the 54 face landmarks with eyes and openable mouth.
pub(super) const HOMO_HEAD_FIELDS: &[Field] = &[
    r("sex", Choice(&["female", "male"])),
    o("stature", Num),
    o("build", NumOrChoice(&specula_corpus::BuildPreset::NAMES)),
    o("weight", Num),
    o("age", Num),
    o("traits", Ranges),
    o("style", Choice(&["realistic", "anime"])),
    o("subdiv", Int),
    o("part", Choice(&["whole", "head", "eyes"])),
    o("overrides", NumMap),
    o("colors", ColorMap),
    o("surface_tier", Choice(&["auto", "parts", "atlas"])),
    o("atlas_size", Int),
    o("stubble", Num),
];
/// Complete watertight parametric human body (`"op": "homo_body"`, [`crate::homo::forma`]):
/// welded bald head, 5-finger hands, 5-toe feet, and eyeballs with analytic 19- or 29-bone skinning.
pub(super) const HOMO_BODY_FIELDS: &[Field] = &[
    r("sex", Choice(&["female", "male"])),
    o("stature", Num),
    o("build", NumOrChoice(&specula_corpus::BuildPreset::NAMES)),
    o("weight", Num),
    o("age", Num),
    o("traits", Ranges),
    o("style", Choice(&["realistic", "anime"])),
    o("subdiv", Int),
    o("part", Choice(&["whole", "body", "eyes"])),
    o("expressions", Bool),
    o("expressions_full", Bool),
    o("hands", Bool),
    o("muscle", Num),
    o("head_detail", Bool),
    o("stubble", Num),
    o("overrides", NumMap),
    o("colors", ColorMap),
    o("surface_tier", Choice(&["auto", "parts", "atlas"])),
    o("atlas_size", Int),
];
/// Species-agnostic data-driven body (`"op": "body_plan"`, [`crate::nervus::planum_data`]):
/// watertight Catmull-Clark quad mesh with preserved vertex colours and analytic N-bone skinning,
/// driven by an inline `"plan"` object or safe `"file"` (`"plans/<name>.plan.json"`).
pub(super) const BODY_PLAN_FIELDS: &[Field] = &[
    o("plan", BodyPlan),
    o("file", PlanFile),
    o("subdiv", Int),
    o("part", Choice(&["whole", "body", "extras"])),
    o("scale", Num),
    o("scales", NumMap),
    o("palette", ColorMap),
    o("roles", ColorMap),
    o("surface_tier", Choice(&["auto", "parts", "atlas"])),
    o("atlas_size", Int),
];
/// Data-driven body rig (`"rig": { "body_plan": { ... } }`): extracts the skeleton with zero
/// mesh or subdivision work.
pub(super) const BODY_PLAN_RIG_FIELDS: &[Field] = &[
    o("plan", BodyPlanRig),
    o("file", PlanFile),
    o("scale", Num),
    o("scales", NumMap),
];
/// Landmark-anchored parametric hair & fur (`"op": "pilus"`, [`crate::pilus`]): watertight closed
/// lock ribbons + scalp cap with root-to-tip strand-flow tangents, melanin colour, and LOD0..3.
pub(super) const PILUS_FIELDS: &[Field] = &[
    r("style", Name),
    o("length", Num),
    o("curl", Choice(&["I", "II", "III", "IV", "V", "VI", "VII", "VIII"])),
    o("part", Choice(&["center", "left", "right", "none"])),
    o("whorl", Choice(&["cw", "ccw"])),
    o("density", Num),
    o("volume", Num),
    o("eumelanin", Num),
    o("pheomelanin", Num),
    o("dye", Color),
    o("morph", Choice(&["realistic", "anime", "stylised"])),
    o("lod", Int),
    o("seed", Int),
    o("sex", Choice(&["female", "male"])),
    o("stature", Num),
    o("weight", Num),
    o("plan", BodyPlan),
    o("file", PlanFile),
    o("scale", Num),
    o("scales", NumMap),
    o("origin", Vec3),
    o("radius", Num),
    o("host", Name),
    o("chains", Bool),
    o("cards", Bool),
];
/// Math-driven parametric clothing, armor, equestrian tack & utility gear (`"op": "garment"`,
/// [`crate::vestis`]): watertight thickened shells fitted to a sibling `"host"` (`homo_body` or
/// `body_plan`) or standalone host parameters, with exact LBS weight transfer and interior zone masks.
pub(super) const GARMENT_FIELDS: &[Field] = &[
    r("preset", Name),
    o("host", Name),
    o("ease_m", Num),
    o("thickness_m", Num),
    o("hem", Num),
    o("sleeve_len", Num),
    o("collar", Choice(&crate::vestis::CollarStyle::NAMES)),
    o("fabric", Choice(&crate::vestis::FabricPreset::NAMES)),
    o("side", Choice(&crate::vestis::SideMode::NAMES)),
    o("chains", Bool),
    o("color", Color),
    o("trim_color", Color),
    o("sex", Choice(&["female", "male"])),
    o("stature", Num),
    o("build", NumOrChoice(&specula_corpus::BuildPreset::NAMES)),
    o("weight", Num),
    o("age", Num),
    o("traits", Ranges),
    o("style", Choice(&["realistic", "anime"])),
    o("subdiv", Int),
    o("hands", Bool),
    o("overrides", NumMap),
    o("plan", BodyPlan),
    o("file", PlanFile),
    o("scale", Num),
    o("scales", NumMap),
];

const REPEAT: &[Field] = &[r("count", Vec3), r("spacing", Vec3)];
const DISPLACE: &[Field] = &[r("amount", Num), o("scale", Num), o("octaves", Int)];
const MIRROR: &[&str] = &["x", "y", "z", "xy", "xz", "yz", "xyz"];

macro_rules! sdf_node {
    ($($f:expr),*) => {
        &[$($f,)* o("at", Vec3), o("rotate", Vec3), o("scale", Num), o("stretch", Vec3), o("mirror", Choice(MIRROR)), o("repeat", Obj(REPEAT)), o("elongate", Vec3),
          o("twist", Num), o("bend", Num), o("round", Num), o("shell", Num), o("displace", Obj(DISPLACE)), o("color", Color)]
    };
}

/// What every SDF node may take beside its own fields ([`sdf_node!`] appends them, in this order).
pub(super) const SDF_SHARED: usize = 13;

/// SDF nodes: primitives (centred on `at`) and groups.
pub(super) const SDF_NODES: &[(&str, &[Field])] = &[
    ("sphere", sdf_node!(r("radius", Num))),
    ("box", sdf_node!(r("size", Vec3), o("corner", Num), o("roundness", Num))),
    ("cylinder", sdf_node!(r("radius", Num), r("height", Num), o("radius_top", Num), o("corner", Num), o("roundness", Num))),
    ("cone", sdf_node!(r("radius", Num), r("height", Num))),
    ("capsule", sdf_node!(r("radius", Num), r("height", Num))),
    ("torus", sdf_node!(r("radius", Num), r("tube", Num))),
    ("ellipsoid", sdf_node!(r("radii", Vec3))),
    ("round_cone", sdf_node!(r("from", Vec3), r("to", Vec3), r("radius", Num), o("radius_to", Num))),
    ("chain", sdf_node!(r("points", Rows), o("smooth", Num))),
    ("column", sdf_node!(r("from", Vec3), r("to", Vec3), o("side", Vec3), r("sections", Rows), o("square", Num))),
    ("halfspace", sdf_node!(o("normal", Vec3), o("offset", Num))),
    ("body", sdf_node!(r("bones", Objs(super::caro::BONE)), o("smooth", Num), o("blend", Num), o("fine", Objs(super::caro::FINE)))),
    ("union", sdf_node!(r("of", Sdfs), o("smooth", Num))),
    ("difference", sdf_node!(r("of", Sdfs), o("smooth", Num))),
    ("intersection", sdf_node!(r("of", Sdfs), o("smooth", Num))),
];

const WINDOWS: &[Field] = &[
    r("width", Num),
    r("height", Num),
    o("sill", Num),
    o("spacing", Num),
    o("margin", Num),
    o("depth", Num),
    o("arch", Bool),
    o("trim", Num),
    o("glass", Bool),
    o("floors", Vec2),
];
const DOOR: &[Field] = &[r("side", Int), o("at", Num), o("width", Num), o("height", Num), o("arch", Bool)];
const ROOF: &[Field] = &[r("kind", Choice(&["none", "flat", "gable", "hip", "shed", "pyramid"])), o("pitch", Num), o("overhang", Num), o("thickness", Num), o("parapet", Num)];
const ROLES: &[Field] = &[o("walls", Material), o("roof", Material), o("trim", Material), o("door", Material), o("glass", Material)];
const BUILDING: &[Field] = &[
    r("plan", Outline),
    o("floors", Int),
    o("floor_height", Num),
    o("wall", Num),
    o("hollow", Bool),
    o("plinth", Vec2),
    o("band", Vec2),
    o("cornice", Vec2),
    o("windows", Obj(WINDOWS)),
    o("doors", Objs(DOOR)),
    o("roof", Obj(ROOF)),
    o("ruin", Num),
    o("bevel", Num),
    o("materials", Obj(ROLES)),
];

const LAYER: &[Field] = &[o("kind", Choice(&["fbm", "ridged", "billow"])), r("scale", Num), o("octaves", Int), r("amplitude", Num)];
const PAD: &[Field] = &[r("at", Vec2), r("radius", Num), r("height", Num), o("blend", Num)];
const EROSION: &[Field] = &[r("droplets", Int), o("strength", Num), o("steps", Int)];
const THERMAL: &[Field] = &[r("iterations", Int), o("talus", Num)];
const SPLAT: &[Field] = &[
    r("name", Name),
    r("color", Color),
    o("slope", Vec2),
    o("height", Vec2),
    o("soft", Num),
    o("noise", Num),
    o("noise_scale", Num),
    // The terrain renderer's layer material (`"render": "terrain"`).
    o("texture", Name),
    o("uv_scale", Num),
    o("roughness", Num),
    o("specular", Num),
    o("triplanar", Num),
    o("normal_strength", Num),
];
const EDIT: &[Field] = &[r("op", Choice(&["raise", "lower", "flatten", "smooth", "paint"])), r("at", Vec2), r("radius", Num), o("amount", Num), o("height", Num), o("layer", Int)];
const SHAPER: &[Field] = &[
    r("kind", Choice(&["river_carve", "dune", "volcanic_cone", "cliff_strata"])),
    o("width", Num),
    o("depth", Num),
    o("drop", Num),
    o("concavity", Num),
    o("wavelength", Num),
    o("amplitude", Num),
    o("valley_width", Num),
    o("bank_power", Num),
    o("height", Num),
    o("windward", Num),
    o("slipface", Num),
    o("azimuth", Num),
    o("crescent", Num),
    o("flank", Num),
    o("crater_radius", Num),
    o("crater_depth", Num),
    o("center", Vec2),
    o("cliff", Num),
    o("strata", Int),
    o("ledge", Num),
    o("talus", Num),
];
const TERRAIN: &[Field] = &[
    r("size", Vec2),
    r("samples", Vec2),
    o("base", Num),
    o("layers", Objs(LAYER)),
    o("warp", Num),
    o("island", Num),
    o("terrace", Vec2),
    o("pads", Objs(PAD)),
    o("erosion", Obj(EROSION)),
    o("thermal", Obj(THERMAL)),
    o("splat", Objs(SPLAT)),
    o("depth", Num),
    o("mesh_step", Int),
    // The terrain renderer (docs/design/TERRAIN.md): drawn as a CDLOD heightfield, tiles, edits.
    o("render", Choice(&["mesh", "terrain"])),
    o("offset", Vec2),
    o("edge_lock", Int),
    o("edits", Objs(EDIT)),
    o("shaper", Obj(SHAPER)),
    o("skirt", Num),
    o("grain", Num),
];

const MASK: &[Field] = &[r("scale", Num), r("threshold", Num), o("octaves", Int)];
const SPLAT_RULE: &[Field] = &[r("layer", Int), r("least", Num)];
const CLEAR_OF: &[Field] = &[r("part", Name), r("radius", Num)];
const ITEM: &[Field] = &[o("shape", ShapeOps), o("include", Name), o("kind", Name), o("params", Ranges), o("material", Material), o("color", Color), o("weight", Num), o("variants", Int)];
const SCATTER: &[Field] = &[
    r("area", Outline),
    r("min_distance", Num),
    r("items", Objs(ITEM)),
    o("count", Int),
    o("attempts", Int),
    o("on", Name),
    o("slope", Vec2),
    o("height", Vec2),
    o("mask", Obj(MASK)),
    o("splat", Obj(SPLAT_RULE)),
    o("avoid", Rows),
    o("clear_of", Obj(CLEAR_OF)),
    o("scale", Vec2),
    o("yaw", Vec2),
    o("tilt", Num),
    o("align", Num),
    o("sink", Num),
];

/// Part generators (a part's `generate`).
pub(super) const GENERATORS: &[(&str, &[Field])] = &[("building", BUILDING), ("scatter", SCATTER), ("terrain", TERRAIN), ("tree", arbor::TREE)];

/// Names of the generators (for docs and tools).
pub fn generator_names() -> Vec<&'static str> {
    GENERATORS.iter().map(|(n, _)| *n).collect()
}

/// Names of the SDF nodes.
pub fn sdf_names() -> Vec<&'static str> {
    SDF_NODES.iter().map(|(n, _)| *n).collect()
}

/// The includes a generator may build (a scatter's include items).
pub(super) fn generator_includes(n: &Node) -> Option<Vec<String>> {
    let Some(Val::List(items)) = n.get("items") else { return None };
    Some(
        items
            .iter()
            .filter_map(|i| match i {
                Val::Obj(item) => match (item.get("include"), item.get("kind")) {
                    (Some(Val::Str(s)), _) => Some(s.clone()),
                    (_, Some(Val::Str(k))) => Some(format!("{k}.kind")),
                    _ => None,
                },
                _ => None,
            })
            .collect(),
    )
}

impl Parser<'_> {
    /// One shape node with optional `ops`: the ops are kept in the node as an `ops` list.
    fn shape_with_ops(&self, path: &str, v: &Json) -> Result<Node, RecipeError> {
        let Json::Obj(pairs) = v else { return Err(type_err(path, "a shape object with an \"op\"")) };
        let ops_json = pairs.iter().find(|(k, _)| k == "ops").map(|(_, v)| v);
        let rest = Json::Obj(pairs.iter().filter(|(k, _)| k != "ops").cloned().collect());
        let mut node = self.op_node(path, &rest, SHAPES, "shape")?;
        let ops = self.ops(&format!("{path}.ops"), ops_json)?;
        node.fields.push(("ops".into(), Val::List(ops.into_iter().map(Val::Obj).collect())));
        Ok(node)
    }

    pub(super) fn procgen_value(&self, path: &str, kind: Kind, v: &Json) -> Result<Val, RecipeError> {
        let last = path.rsplit('.').next().unwrap_or(path);
        Ok(match kind {
            Operands => {
                let items = self.list(path, v, "a list of operand shapes")?;
                if items.is_empty() || items.len() > MAX_OPERANDS {
                    return Err(e(path, ErrorCode::Limit, format!("a boolean needs 1..{MAX_OPERANDS} operands (got {})", items.len())).with_numbers(items.len() as f64, MAX_OPERANDS as f64));
                }
                Val::List(items.iter().enumerate().map(|(i, x)| self.shape_with_ops(&format!("{path}[{i}]"), x).map(Val::Obj)).collect::<Result<_, _>>()?)
            }
            ShapeOps => Val::Obj(self.shape_with_ops(path, v)?),
            Sdf => Val::Obj(self.op_node(path, v, SDF_NODES, "sdf node")?),
            Sdfs => {
                let items = self.list(path, v, "a list of sdf nodes")?;
                if items.is_empty() || items.len() > sdf::MAX_NODES {
                    return Err(e(path, ErrorCode::Limit, format!("a group needs 1..{} nodes", sdf::MAX_NODES)));
                }
                Val::List(items.iter().enumerate().map(|(i, x)| self.op_node(&format!("{path}[{i}]"), x, SDF_NODES, "sdf node").map(Val::Obj)).collect::<Result<_, _>>()?)
            }
            Obj(schema) => Val::Obj(self.node(path, v, last, schema, false)?),
            Objs(schema) => {
                let items = self.list(path, v, "a list of objects")?;
                // A terrain's strokes have a cap of their own (`terrain::MAX_EDITS`, which
                // `terrain_edit` documents): this list's general cap stopped a terrain at 64
                // strokes, an eighth of it. Found by the editor's sculpt brush, five drags in.
                let most = if last == "edits" { terrain::MAX_EDITS } else { 64 };
                if items.len() > most {
                    return Err(e(path, ErrorCode::Limit, format!("{} entries; at most {most}", items.len())).with_numbers(items.len() as f64, most as f64));
                }
                Val::List(items.iter().enumerate().map(|(i, x)| self.node(&format!("{path}[{i}]"), x, last, schema, false).map(Val::Obj)).collect::<Result<_, _>>()?)
            }
            Material => {
                let m = v.as_str().ok_or_else(|| type_err(path, "a material preset name"))?;
                if !self.style.materials.contains_key(m) {
                    let names: Vec<&str> = self.style.materials.keys().map(|k| k.as_str()).collect();
                    return Err(e(path, ErrorCode::UnknownMaterial, format!("'{m}' is not a preset ({})", names.join(", "))));
                }
                Val::Str(m.to_string())
            }
            Choice(opts) => match v.as_str() {
                Some(s) if opts.contains(&s) => Val::Str(s.to_string()),
                _ => return Err(type_err(path, &format!("one of {}", opts.join(", ")))),
            },
            NumOrChoice(opts) => match v.as_str() {
                Some(s) if opts.contains(&s) => Val::Str(s.to_string()),
                _ => Val::Num(self.expr(path, v)?),
            },
            Name => match v.as_str() {
                Some(s) if is_ident(s) => Val::Str(s.to_string()),
                _ => return Err(type_err(path, "a name (letters, digits, _)")),
            },
            Ranges => {
                let o = v.as_object().ok_or_else(|| type_err(path, "{name: value or [min, max]}"))?;
                let mut node = Node { path: path.to_string(), op: "params".into(), when: None, fields: Vec::new() };
                for (k, x) in o {
                    let fp = format!("{path}.{k}");
                    let val = match x {
                        Json::Arr(_) => self.value(&fp, Vec2, x)?,
                        _ => Val::Num(self.expr(&fp, x)?),
                    };
                    node.fields.push((k.clone(), val));
                }
                Val::Obj(node)
            }
            BodyPlan => {
                let data = crate::nervus::planum_data::BodyPlanData::from_json(v)
                    .map_err(|er| e(path, ErrorCode::WrongType, er.to_string()))?;
                data.validate_limits().map_err(|er| e(path, ErrorCode::Limit, er.to_string()))?;
                crate::nervus::planum_data::build_rig_only(&data)
                    .map_err(|er| e(path, ErrorCode::InvalidRig, er.to_string()))?;
                Val::BodyPlan(Box::new(data))
            }
            BodyPlanRig => {
                let data = crate::nervus::planum_data::BodyPlanRigData::from_json(v)
                    .map_err(|er| e(path, ErrorCode::WrongType, er.to_string()))?;
                data.build_rig().map_err(|er| e(path, ErrorCode::InvalidRig, er.to_string()))?;
                Val::BodyPlanRig(Box::new(data))
            }
            PlanFile => {
                let raw = v.as_str().ok_or_else(|| type_err(path, "a plan path like \"plans/wolf.plan.json\""))?;
                let stem = crate::nervus::planum_data::normalize_plan_ref(raw)
                    .map_err(|why| e(path, ErrorCode::WrongType, why))?;
                Val::Str(stem)
            }
            NumMap => {
                let o = v.as_object().ok_or_else(|| type_err(path, "an object mapping names to numbers"))?;
                if o.len() > 64 {
                    return Err(e(path, ErrorCode::Limit, format!("{} entries; at most 64", o.len())).with_numbers(o.len() as f64, 64.0));
                }
                let mut node = Node { path: path.to_string(), op: "scales".into(), when: None, fields: Vec::new() };
                let allow_dotted = last == "overrides";
                for (k, x) in o {
                    let fp = format!("{path}.{k}");
                    let ok_key = if allow_dotted { is_dotted_ident(k) } else { is_ident(k) };
                    if !ok_key {
                        let expect = if allow_dotted {
                            "an identifier or dotted knob name (e.g. eye.spacing)"
                        } else {
                            "an identifier (letters, digits, _)"
                        };
                        return Err(type_err(&fp, expect));
                    }
                    node.fields.push((k.clone(), Val::Num(self.expr(&fp, x)?)));
                }
                Val::Obj(node)
            }
            ColorMap => {
                let o = v.as_object().ok_or_else(|| type_err(path, "an object mapping role names to colours"))?;
                if o.len() > 64 {
                    return Err(e(path, ErrorCode::Limit, format!("{} entries; at most 64", o.len())).with_numbers(o.len() as f64, 64.0));
                }
                let mut node = Node { path: path.to_string(), op: "colors".into(), when: None, fields: Vec::new() };
                for (k, x) in o {
                    let fp = format!("{path}.{k}");
                    if !is_ident(k) {
                        return Err(type_err(&fp, "a role or part name (letters, digits, _)"));
                    }
                    let s = x.as_str().ok_or_else(|| type_err(&fp, "a colour string (\"#rrggbb\", palette, material or role name)"))?;
                    if resolve_style_color(self.style, s).is_none() {
                        let mut names: Vec<&str> = self.style.palette.keys().map(String::as_str).collect();
                        names.extend(self.style.materials.keys().map(String::as_str));
                        names.extend(self.style.roles.keys().map(String::as_str));
                        return Err(e(&fp, ErrorCode::UnknownColor, format!("'{s}' is not #rrggbb or a palette/material/role name ({})", names.join(", "))));
                    }
                    node.fields.push((k.clone(), Val::Str(s.to_string())));
                }
                Val::Obj(node)
            }
            _ => unreachable!("tier 1 kinds are parsed by value()"),
        })
    }

    pub(super) fn check_body_plan(&self, node: &Node) -> Result<(), RecipeError> {
        match (node.get("plan").is_some(), node.get("file").is_some()) {
            (true, false) | (false, true) => {}
            (false, false) => {
                return Err(e(&node.path, ErrorCode::MissingField, "body_plan needs either \"plan\" (inline BodyPlanData) or \"file\" (\"plans/<name>.plan.json\")"));
            }
            (true, true) => {
                return Err(e(&node.at("file"), ErrorCode::WrongType, "body_plan takes either \"plan\" or \"file\", not both"));
            }
        }
        check_plan_scales_static(node)?;
        check_surface_static(node)?;
        Ok(())
    }

    pub(super) fn check_pilus(&self, node: &Node) -> Result<(), RecipeError> {
        let Some(Val::Str(style_name)) = node.get("style") else {
            return Err(e(&node.at("style"), ErrorCode::MissingField, "pilus needs a \"style\" name"));
        };
        if crate::pilus::HairStyle::parse(style_name).is_none() {
            let known: Vec<&str> = crate::pilus::HairStyle::ALL.iter().map(|s| s.as_str()).collect();
            return Err(e(
                &node.at("style"),
                ErrorCode::UnknownName,
                format!("unknown pilus style '{style_name}' (known: {})", known.join(", ")),
            ));
        }
        if node.get("plan").is_some() && node.get("file").is_some() {
            return Err(e(&node.at("file"), ErrorCode::WrongType, "pilus takes either \"plan\" or \"file\", not both"));
        }
        for spec in crate::knobs::PILUS_KNOB_SPECS {
            if spec.kind == crate::knobs::KnobKind::Color {
                continue;
            }
            if let Some(val) = node.get(spec.path).and_then(const_num) {
                crate::knobs::check("pilus", spec.path, val).map_err(|er| knob_err(&node.at(spec.path), er))?;
            }
        }
        check_plan_scales_static(node)?;
        Ok(())
    }

    pub(super) fn check_garment(&self, node: &Node) -> Result<(), RecipeError> {
        let Some(Val::Str(preset_name)) = node.get("preset") else {
            return Err(e(&node.at("preset"), ErrorCode::MissingField, "garment needs a \"preset\" name"));
        };
        if crate::vestis::GarmentPreset::parse(preset_name).is_none() {
            return Err(e(
                &node.at("preset"),
                ErrorCode::UnknownName,
                format!("unknown garment preset '{preset_name}' (known: {})", crate::vestis::GarmentPreset::NAMES.join(", ")),
            ));
        }
        if node.get("plan").is_some() && node.get("file").is_some() {
            return Err(e(&node.at("file"), ErrorCode::WrongType, "garment takes either \"plan\" or \"file\", not both"));
        }
        check_plan_scales_static(node)?;
        Ok(())
    }
}

fn is_dotted_ident(s: &str) -> bool {
    !s.is_empty() && s.split('.').all(is_ident)
}

fn const_num(v: &Val) -> Option<f64> {
    let Val::Num(expr) = v else { return None };
    let mut vars = Vec::new();
    expr.vars(&mut vars);
    if !vars.is_empty() {
        return None;
    }
    Some(expr.eval(&|_| None))
}

fn knob_err(path: &str, er: crate::knobs::KnobError) -> RecipeError {
    use crate::knobs::KnobErrorCode as C;
    match er.code {
        C::UnknownKnob => e(path, ErrorCode::UnknownField, er.message),
        C::InvalidChoice => e(path, ErrorCode::WrongType, er.message),
        C::OutOfRange => {
            let limit = if er.value > er.max { er.max } else { er.min };
            e(path, ErrorCode::OutOfRange, er.message).with_numbers(er.value, limit)
        }
        C::NotFinite => e(path, ErrorCode::OutOfRange, er.message),
        C::UnknownOp => e(path, ErrorCode::UnknownName, er.message),
    }
}

fn check_plan_scales_static(node: &Node) -> Result<(), RecipeError> {
    if let Some(Val::Obj(sc)) = node.get("scales") {
        for (k, v) in &sc.fields {
            let kp = format!("scales.{k}");
            if crate::knobs::find("body_plan", &kp).is_none() {
                let known: Vec<&str> = crate::knobs::PLAN_SCALE_SPECS
                    .iter()
                    .filter_map(|s| s.path.strip_prefix("scales."))
                    .collect();
                return Err(e(&sc.at(k), ErrorCode::UnknownField, format!("unknown body_plan scale '{k}' ({})", known.join(", "))));
            }
            if let Some(val) = const_num(v) {
                crate::knobs::check("body_plan", &kp, val).map_err(|er| knob_err(&sc.at(k), er))?;
            }
        }
    }
    if let Some(val) = node.get("scale").and_then(const_num) {
        crate::knobs::check("body_plan", "scale", val).map_err(|er| knob_err(&node.at("scale"), er))?;
    }
    Ok(())
}

fn check_surface_static(node: &Node) -> Result<(), RecipeError> {
    let tier = match node.get("surface_tier") {
        Some(Val::Str(s)) => Some(s.as_str()),
        _ => None,
    };
    let size = match node.get("atlas_size").and_then(const_num) {
        Some(v) => Some(exact_atlas_size(&node.at("atlas_size"), v)?),
        None => None,
    };
    crate::knobs::surface_spec_from(tier, size).map_err(|er| knob_err(&node.at(&er.path), er))?;
    Ok(())
}

fn exact_atlas_size(path: &str, v: f64) -> Result<i64, RecipeError> {
    let min = f64::from(crate::knobs::ATLAS_SIZES[0]);
    let max = f64::from(crate::knobs::ATLAS_SIZES[crate::knobs::ATLAS_SIZES.len() - 1]);
    if !v.is_finite() || dmath::trunc_f64(v) != v || v < f64::from(i32::MIN) || v > f64::from(i32::MAX) {
        let limit = if v > max { max } else { min };
        return Err(e(path, ErrorCode::OutOfRange, format!("atlas_size {v} must be a whole number in 256, 512, 1024")).with_numbers(v, limit));
    }
    Ok(v as i64)
}

/// Resolves `#rrggbb[aa]`, a palette name, a material preset name, or a style role name (`style.roles`).
pub(super) fn resolve_style_color(style: &Style, s: &str) -> Option<Rgba> {
    style.color(s).or_else(|| {
        style.roles.get(s).and_then(|preset| style.materials.get(preset).map(|m| m.color))
    })
}

/// Converts a finalized [`MeshData`] back into a [`Shape`] preserving positions, sRGB colors, and triangles.
pub(super) fn mesh_to_shape(m: &MeshData) -> Shape {
    let colors = m
        .colors
        .iter()
        .map(|&c| [f32::from(c[0]) / 255.0, f32::from(c[1]) / 255.0, f32::from(c[2]) / 255.0, f32::from(c[3]) / 255.0])
        .collect();
    let tris: Vec<[u32; 3]> = m.indices.as_chunks::<3>().0.to_vec();
    let tags = vec![crate::shape::TAG_FACE; tris.len()];
    Shape { positions: m.positions.clone(), colors, tris, tags, bevel_tint: None, owners: Vec::new(), zones: Vec::new() }
}

/// Extracts one [`crate::mesh::Part`] slice of a [`MeshData`] into a compact watertight [`Shape`]
/// alongside vertex-aligned `(uvs, tangents, joints, weights)` (used to split `pilus` `PART_CAP`
/// and `PART_CARDS` cleanly without losing strand attributes or skinning).
#[allow(clippy::type_complexity)]
pub(super) fn extract_mesh_part_as_shape(
    m: &MeshData,
    part: &crate::mesh::Part,
) -> (Shape, Vec<[f32; 2]>, Vec<[f32; 4]>, Vec<[u8; 4]>, Vec<[u8; 4]>) {
    let start = part.first_index as usize;
    let end = (start + part.index_count as usize).min(m.indices.len());
    let slice = &m.indices[start..end];
    let mut remap = vec![u32::MAX; m.positions.len()];
    let mut positions = Vec::new();
    let mut colors = Vec::new();
    let mut uvs = Vec::new();
    let mut tangents = Vec::new();
    let mut joints = Vec::new();
    let mut weights = Vec::new();
    let mut tris = Vec::with_capacity(slice.len() / 3);
    for tri in slice.as_chunks::<3>().0 {
        let mut nt = [0u32; 3];
        for (k, &vi) in tri.iter().enumerate() {
            let oi = vi as usize;
            let ni = if remap[oi] == u32::MAX {
                let idx = positions.len() as u32;
                remap[oi] = idx;
                positions.push(m.positions[oi]);
                let c = m.colors.get(oi).copied().unwrap_or([255, 255, 255, 255]);
                colors.push([f32::from(c[0]) / 255.0, f32::from(c[1]) / 255.0, f32::from(c[2]) / 255.0, f32::from(c[3]) / 255.0]);
                uvs.push(m.uvs.get(oi).copied().unwrap_or([0.0, 0.0]));
                tangents.push(m.tangents.get(oi).copied().unwrap_or([1.0, 0.0, 0.0, 1.0]));
                joints.push(m.joints.get(oi).copied().unwrap_or([0; 4]));
                weights.push(m.weights.get(oi).copied().unwrap_or([255, 0, 0, 0]));
                idx
            } else {
                remap[oi]
            };
            nt[k] = ni;
        }
        tris.push(nt);
    }
    let tags = vec![crate::shape::TAG_FACE; tris.len()];
    (
        Shape { positions, colors, tris, tags, bevel_tint: None, owners: Vec::new(), zones: Vec::new() },
        uvs,
        tangents,
        joints,
        weights,
    )
}

// ---------------------------------------------------------------------------------------------
// Building helpers

fn csg_err(path: &str, er: csg::CsgError) -> RecipeError {
    let code = match er.kind {
        CsgErrorKind::Geometry => ErrorCode::Geometry,
        CsgErrorKind::Limit => ErrorCode::Limit,
        CsgErrorKind::InvalidMesh => ErrorCode::InvalidMesh,
    };
    let mut out = e(path, code, er.message);
    out.measured = er.measured;
    out.limit = er.limit;
    out
}

impl Ctx<'_> {
    fn sub<'n>(&self, n: &'n Node, name: &str) -> Option<&'n Node> {
        match n.get(name) {
            Some(Val::Obj(x)) => Some(x),
            _ => None,
        }
    }

    fn subs<'n>(&self, n: &'n Node, name: &str) -> Vec<&'n Node> {
        match n.get(name) {
            Some(Val::List(items)) => items.iter().filter_map(|v| if let Val::Obj(x) = v { Some(x) } else { None }).collect(),
            _ => Vec::new(),
        }
    }

    fn enabled(&self, n: &Node) -> Result<bool, RecipeError> {
        match &n.when {
            Some(w) => Ok(self.eval(w, &format!("{}.when", n.path))? != 0.0),
            None => Ok(true),
        }
    }

    /// What is left of the build's procedural work, capped at `cap`; a Limit error when none is.
    fn work_left(&self, path: &str, cap: u64) -> Result<u64, RecipeError> {
        let used = self.tally.work.get();
        let left = MAX_BUILD_WORK.saturating_sub(used);
        if left == 0 {
            return Err(e(path, ErrorCode::Limit, format!("the model's booleans, sculpts and generators used all {MAX_BUILD_WORK} work units (about 1.5 s); simplify them or split the model")).with_numbers(used as f64, MAX_BUILD_WORK as f64));
        }
        Ok(left.min(cap))
    }

    fn spend(&self, work: u64) {
        self.tally.work.set(self.tally.work.get().saturating_add(work));
    }

    pub(super) fn stat(&self, path: &str, j: Json) {
        let mut s = self.tally.stats.borrow_mut();
        if s.len() < MAX_STATS {
            s.push((path.to_string(), j));
        }
    }

    /// A shape node with its own `ops` applied (its triangles keep what they were made as).
    fn shape_and_ops(&self, n: &Node, seed: u64) -> Result<Shape, RecipeError> {
        let mut s = self.shape(n)?;
        if !matches!(n.op.as_str(), "union" | "difference" | "intersection" | "sdf" | "homo_head" | "homo_body" | "body_plan") {
            s.set_color(self.paint.get());
        }
        if let Some(Val::List(ops)) = n.get("ops") {
            for (i, op) in ops.iter().enumerate() {
                if let Val::Obj(op) = op {
                    self.apply(&mut s, op, stream_seed(seed, &format!("op{i}")))?;
                }
            }
        }
        Ok(s)
    }

    fn csg_kind(op: &str) -> Option<CsgOp> {
        match op {
            "union" => Some(CsgOp::Union),
            "difference" => Some(CsgOp::Difference),
            "intersection" => Some(CsgOp::Intersection),
            _ => None,
        }
    }

    /// The tree of a boolean node; nested booleans without ops or bevel stay in the same exact
    /// evaluation. Returns the tree and the triangles its leaves hold.
    fn csg_tree(&self, n: &Node, depth: usize) -> Result<(CsgTree, usize), RecipeError> {
        if depth > csg::MAX_DEPTH {
            return Err(e(&n.path, ErrorCode::Limit, format!("booleans nest deeper than {}", csg::MAX_DEPTH)));
        }
        let op = Self::csg_kind(&n.op).expect("a boolean");
        let Some(Val::List(items)) = n.get("of") else { return Err(e(&n.at("of"), ErrorCode::MissingField, "a boolean needs \"of\"")) };
        let mut kids = Vec::new();
        let mut tris = 0;
        for (i, item) in items.iter().enumerate() {
            let Val::Obj(k) = item else { continue };
            if !self.enabled(k)? {
                if i == 0 && op == CsgOp::Difference {
                    return Err(e(&format!("{}.when", k.path), ErrorCode::Geometry, "the first operand of a difference (what is cut) can't be switched off"));
                }
                continue;
            }
            let plain = matches!(k.get("ops"), Some(Val::List(l)) if l.is_empty()) && k.get("bevel").is_none();
            // (What a difference takes away is not what the thing is made of: nothing built
            // for its second operand and after is recorded as that.)
            let cutter = op == CsgOp::Difference && i > 0;
            if cutter {
                self.tally.cutting.set(self.tally.cutting.get() + 1);
            }
            let built = if Self::csg_kind(&k.op).is_some() && plain {
                self.csg_tree(k, depth + 1)
            } else {
                self.shape_and_ops(k, stream_seed(self.seed, &k.path)).map(|s| {
                    let n2 = s.triangle_count();
                    (CsgTree::Leaf(s), n2)
                })
            };
            if cutter {
                self.tally.cutting.set(self.tally.cutting.get() - 1);
            }
            let (t, n2) = built?;
            kids.push(t);
            tris += n2;
        }
        if kids.is_empty() {
            return Err(e(&n.at("of"), ErrorCode::Geometry, "every operand is switched off"));
        }
        Ok((CsgTree::Op(op, kids), tris))
    }

    pub(super) fn csg_shape(&self, n: &Node) -> Result<Shape, RecipeError> {
        let (tree, leaf_tris) = self.csg_tree(n, 0)?;
        let width = self.ranged(n, "bevel", 0.0, 0.0, 100.0)?;
        let segments = self.int(n, "bevel_segments", 1, 1, csg::MAX_ROUND_SEGMENTS as i64)?;
        let bevel = (width > 0.0).then_some(Bevel { width, segments });
        let mut budget = csg::Budget { max_work: self.work_left(&n.path, csg::MAX_WORK)?, ..csg::Budget::default() };
        // (Each face of the result is a piece of one operand's face, and keeps what that was
        // made as: a cut's wall is its cutter's, and a bevel's strips are its tubes', which no
        // record speaks for.)
        let res = csg::evaluate_bevelled(&tree, bevel.as_ref(), &mut budget);
        self.spend(budget.work);
        let (shape, st, bs) = res.map_err(|er| csg_err(&n.path, er))?;
        // The leaves were counted as they were built: the result replaces them.
        self.tally.grow(&n.path, leaf_tris, shape.triangle_count())?;
        self.tally.charged(&shape.owners, 1, shape.triangle_count(), Some(crate::facet::BOOLEAN_ESTIMATE));
        // (Its own work goes with its operands' triangles: the round shapes in it are charged
        // it whole, and their most is estimated.)
        self.tally.procedural.set(true);
        self.tally.worked(&shape.owners, budget.work);
        let mut j = vec![
            ("op", Json::from(n.op.as_str())),
            ("input_triangles", Json::from(st.input_triangles)),
            ("triangles", Json::from(shape.triangle_count())),
            ("work", Json::from(st.work)),
            ("grid_step_mm", Json::Num(dmath::round_f64(st.step * 1e6) / 1e3)),
        ];
        // Detail the grid couldn't hold, and slivers dropped from the result.
        if st.dropped_triangles > 0 {
            j.push(("dropped_triangles", Json::from(st.dropped_triangles)));
        }
        if st.slivers > 0 {
            j.push(("slivers_dropped", Json::from(st.slivers)));
        }
        if bevel.is_some() {
            j.push(("bevelled_runs", Json::from(bs.convex + bs.concave)));
            if bs.skipped > 0 {
                j.push(("bevel_skipped", Json::from(bs.skipped)));
            }
            if let Some(f) = bs.failed {
                j.push(("bevel_failed", Json::from(f)));
            }
        }
        self.stat(&n.path, Json::obj(j));
        check_extent(&shape, &n.path)?;
        Ok(shape)
    }

    /// An SDF node, numbers evaluated.
    fn sdf_node(&self, n: &Node, depth: usize) -> Result<sdf::SdfNode, RecipeError> {
        if depth > 16 {
            return Err(e(&n.path, ErrorCode::Limit, "sdf nodes nest deeper than 16"));
        }
        let pos = |name: &str, d: f64| self.ranged(n, name, d, 1e-4, crate::recipe::MAX_EXTENT_M as f64);
        let size3 = |name: &str| -> Result<V3, RecipeError> {
            let v = self.vec3(n, name, [1.0; 3])?;
            if !v.iter().all(|x| *x > 0.0 && *x <= MAX_EXTENT_M) {
                return Err(e(&n.at(name), ErrorCode::OutOfRange, format!("sizes must be in (0, {MAX_EXTENT_M}] m")));
            }
            Ok(v)
        };
        let kind = match n.op.as_str() {
            "sphere" => sdf::Kind::Prim(sdf::Prim::Sphere { radius: pos("radius", 1.0)? }),
            "box" => {
                let s = size3("size")?;
                let half = s.map(|v| v * 0.5);
                let corner = self.ranged(n, "corner", 0.0, 0.0, half[0].min(half[1]).min(half[2]) as f64)?;
                match self.roundness(n, corner)? {
                    Some(power) => sdf::Kind::Prim(sdf::Prim::Rounded { half, power, disc: false }),
                    None => sdf::Kind::Prim(sdf::Prim::Box { half, round: corner }),
                }
            }
            "cylinder" | "cone" => {
                let radius = pos("radius", 0.5)?;
                let half_height = pos("height", 1.0)? * 0.5;
                let radius_top = if n.op == "cone" { 0.0 } else { self.ranged(n, "radius_top", radius as f64, 0.0, 1e4)? };
                let round = if n.op == "cone" { 0.0 } else { self.ranged(n, "corner", 0.0, 0.0, radius.min(half_height) as f64)? };
                match if n.op == "cone" { None } else { self.roundness(n, round)? } {
                    Some(_) if radius_top != radius => return Err(e(&n.at("roundness"), ErrorCode::Geometry, "a cylinder rounded by \"roundness\" has one radius: leave \"radius_top\" out")),
                    Some(power) => sdf::Kind::Prim(sdf::Prim::Rounded { half: [radius, half_height, radius], power, disc: true }),
                    None => sdf::Kind::Prim(sdf::Prim::Cylinder { radius, radius_top, half_height, round }),
                }
            }
            "capsule" => {
                let radius = pos("radius", 0.3)?;
                let h = pos("height", 1.0)?;
                sdf::Kind::Prim(sdf::Prim::Capsule { radius, half_height: (h * 0.5 - radius).max(0.0) })
            }
            "torus" => {
                let radius = pos("radius", 1.0)?;
                let tube = pos("tube", 0.2)?;
                sdf::Kind::Prim(sdf::Prim::Torus { radius, tube })
            }
            "ellipsoid" => sdf::Kind::Prim(sdf::Prim::Ellipsoid { radii: size3("radii")? }),
            // A whole skeleton's flesh as one node ([`crate::caro`]; its fields are the shape `body`'s).
            "body" => sdf::Kind::Prim(sdf::Prim::Body(crate::caro::Carnis::new(self.body_plan(n)?.flesh))),
            "round_cone" => {
                let (a, b) = (self.vec3(n, "from", [0.0; 3])?, self.vec3(n, "to", [0.0, 1.0, 0.0])?);
                for (name, p) in [("from", a), ("to", b)] {
                    if p.iter().any(|v| !fits(*v, MAX_EXTENT_M)) {
                        return Err(e(&n.at(name), ErrorCode::OutOfRange, format!("positions must be within ±{MAX_EXTENT_M} m")));
                    }
                }
                let ra = pos("radius", 0.1)?;
                sdf::Kind::Prim(sdf::Prim::RoundCone { a, b, ra, rb: pos("radius_to", ra as f64)? })
            }
            // Sections along a line, each [how far along, half breadth, half depth], eased
            // from one to the next: a trunk, a limb with its swell, a neck.
            "column" => {
                let (a, b) = (self.vec3(n, "from", [0.0; 3])?, self.vec3(n, "to", [0.0, 1.0, 0.0])?);
                for (name, p) in [("from", a), ("to", b)] {
                    if p.iter().any(|v| !fits(*v, MAX_EXTENT_M)) {
                        return Err(e(&n.at(name), ErrorCode::OutOfRange, format!("positions must be within ±{MAX_EXTENT_M} m")));
                    }
                }
                if math3::length(math3::sub(b, a)) < 1e-4 {
                    return Err(e(&n.at("to"), ErrorCode::Geometry, "a column's two ends are in one place"));
                }
                let Some(given) = n.get("sections") else { return Err(e(&n.at("sections"), ErrorCode::MissingField, "a column needs \"sections\": rows of [how far along (0 to 1), half breadth, half depth]")) };
                let rows = self.rows(given, &n.at("sections"), (3, 3), sdf::MAX_SECTIONS)?;
                if rows.is_empty() {
                    return Err(e(&n.at("sections"), ErrorCode::Geometry, "a column needs one section at the least"));
                }
                let mut sections = [[0.0f32; 3]; sdf::MAX_SECTIONS];
                for (i, row) in rows.iter().enumerate() {
                    let rising = i == 0 || row[0] > rows[i - 1][0];
                    if !(row[0] >= 0.0 && row[0] <= 1.0 && rising && row[1] >= 1e-4 && row[2] >= 1e-4) {
                        return Err(e(&format!("{}[{i}]", n.at("sections")), ErrorCode::OutOfRange, "a section is [how far along, half breadth, half depth]: along from 0 to 1 and further than the section before, the two halves from 0.0001 m"));
                    }
                    sections[i] = [row[0], row[1], row[2]];
                }
                // How square its sections are: 2 an ellipse, up to 8 (nearly a box).
                let square = self.ranged(n, "square", 2.0, 2.0, 8.0)?;
                sdf::Kind::Prim(sdf::Prim::Column { a, b, side: self.vec3(n, "side", [1.0, 0.0, 0.0])?, sections, count: rows.len() as u8, square })
            }
            // A line of points, each with a radius: a round cone between every two neighbours,
            // joined (smoothly, by `smooth`). A limb, a tail, a branch or a horn in a few rows.
            "chain" => {
                let Some(points) = n.get("points") else { return Err(e(&n.at("points"), ErrorCode::MissingField, "a chain needs \"points\": rows of [x, y, z, radius]")) };
                let rows = self.rows(points, &n.at("points"), (4, 4), sdf::MAX_CHAIN)?;
                if rows.len() < 2 {
                    return Err(e(&n.at("points"), ErrorCode::Geometry, "a chain needs two points at the least, each [x, y, z, radius]"));
                }
                for (i, row) in rows.iter().enumerate() {
                    if row[..3].iter().any(|v| !fits(*v, MAX_EXTENT_M)) || !(row[3] >= 1e-4 && row[3] <= MAX_EXTENT_M) {
                        return Err(e(&format!("{}[{i}]", n.at("points")), ErrorCode::OutOfRange, format!("a point is [x, y, z, radius]: positions within ±{MAX_EXTENT_M} m, the radius from 0.0001 m")));
                    }
                }
                let kids = rows
                    .windows(2)
                    .map(|w| sdf::SdfNode { kind: sdf::Kind::Prim(sdf::Prim::RoundCone { a: [w[0][0], w[0][1], w[0][2]], b: [w[1][0], w[1][1], w[1][2]], ra: w[0][3], rb: w[1][3] }), m: sdf::Modifiers::default() })
                    .collect();
                sdf::Kind::Group { op: sdf::Combine::Near, kids, smooth: self.ranged(n, "smooth", 0.0, 0.0, 100.0)? }
            }
            "halfspace" => {
                let nrm = math3::normalize(self.vec3(n, "normal", [0.0, 1.0, 0.0])?);
                if math3::length(nrm) < 0.5 {
                    return Err(e(&n.at("normal"), ErrorCode::OutOfRange, "the normal must not be zero"));
                }
                sdf::Kind::Prim(sdf::Prim::HalfSpace { normal: nrm, offset: self.ranged(n, "offset", 0.0, -1e4, 1e4)? })
            }
            g @ ("union" | "difference" | "intersection") => {
                let op = match g {
                    "union" => sdf::Combine::Union,
                    "difference" => sdf::Combine::Difference,
                    _ => sdf::Combine::Intersection,
                };
                let mut kids = Vec::new();
                for (i, k) in self.subs(n, "of").into_iter().enumerate() {
                    if !self.enabled(k)? {
                        if i == 0 && op == sdf::Combine::Difference {
                            return Err(e(&format!("{}.when", k.path), ErrorCode::Geometry, "the first child of a difference can't be switched off"));
                        }
                        continue;
                    }
                    kids.push(self.sdf_node(k, depth + 1)?);
                }
                if kids.is_empty() {
                    return Err(e(&n.at("of"), ErrorCode::Geometry, "every child is switched off"));
                }
                sdf::Kind::Group { op, kids, smooth: self.ranged(n, "smooth", 0.0, 0.0, 100.0)? }
            }
            other => return Err(e(&n.path, ErrorCode::UnknownOp, format!("unknown sdf node '{other}'"))),
        };
        let mut m = sdf::Modifiers::default();
        let mirror = self.str(n, "mirror", "");
        m.mirror = [mirror.contains('x'), mirror.contains('y'), mirror.contains('z')];
        m.at = self.vec3(n, "at", [0.0; 3])?;
        if m.at.iter().any(|v| !fits(*v, MAX_EXTENT_M)) {
            return Err(e(&n.at("at"), ErrorCode::OutOfRange, format!("positions must be within ±{MAX_EXTENT_M} m")));
        }
        m.rotate = self.vec3(n, "rotate", [0.0; 3])?;
        if m.rotate.iter().any(|v| !fits(*v, 36_000.0)) {
            return Err(e(&n.at("rotate"), ErrorCode::OutOfRange, "rotations must be within ±36000 degrees"));
        }
        m.scale = self.ranged(n, "scale", 1.0, 1e-3, 1e3)?;
        m.stretch = self.vec3(n, "stretch", [1.0; 3])?;
        if m.stretch.iter().any(|v| !(*v >= 0.05 && *v <= 20.0)) {
            return Err(e(&n.at("stretch"), ErrorCode::OutOfRange, "stretch is a scale for each axis, each from 0.05 to 20"));
        }
        if let Some(rp) = self.sub(n, "repeat") {
            let c = self.vec3(rp, "count", [1.0; 3])?;
            let sp = self.vec3(rp, "spacing", [1.0; 3])?;
            if c.iter().any(|v| !(*v >= 1.0 && *v <= sdf::MAX_REPEAT as f32 && dmath::fract(*v) == 0.0)) || c[0] * c[1] * c[2] > sdf::MAX_REPEAT as f32 {
                return Err(e(&rp.at("count"), ErrorCode::Limit, format!("repeat counts are whole numbers >= 1 with at most {} copies in all", sdf::MAX_REPEAT)));
            }
            if sp.iter().any(|v| !(*v >= 0.0 && *v <= MAX_EXTENT_M)) {
                return Err(e(&rp.at("spacing"), ErrorCode::OutOfRange, "spacing must be 0..10000 m"));
            }
            m.repeat = Some((c.map(|v| v as u32), sp));
        }
        m.elongate = self.vec3(n, "elongate", [0.0; 3])?;
        if m.elongate.iter().any(|v| !(*v >= 0.0 && *v <= MAX_EXTENT_M)) {
            return Err(e(&n.at("elongate"), ErrorCode::OutOfRange, "elongate half lengths must be 0..10000 m"));
        }
        m.twist = self.ranged(n, "twist", 0.0, -3600.0, 3600.0)?;
        m.bend = self.ranged(n, "bend", 0.0, -720.0, 720.0)?;
        m.round = self.ranged(n, "round", 0.0, 0.0, 100.0)?;
        m.shell = self.ranged(n, "shell", 0.0, 0.0, 100.0)?;
        if let Some(d) = self.sub(n, "displace") {
            let amount = self.ranged(d, "amount", 0.0, -100.0, 100.0)?;
            if !self.coarse {
                m.displace = Some((amount, self.positive(d, "scale", 0.5)?, self.int(d, "octaves", 3, 1, 6)?));
            }
        }
        if n.get("color").is_some() {
            m.color = Some(self.color(n, "color"));
        }
        Ok(sdf::SdfNode { kind, m })
    }

    /// The body a `figure` asks for, and how it is shaped. What a body refuses (a stature
    /// nobody measured had, traits that fold it) is the recipe's error, in the body's words.
    fn figure_tree(&self, n: &Node) -> Result<sdf::SdfNode, RecipeError> {
        let (body, shaping) = self.figure_body(n)?;
        let part = crate::figure::Part::parse(self.str(n, "part", "whole")).unwrap_or(crate::figure::Part::Whole);
        Ok(crate::figure::tree(&body, &shaping, part))
    }

    /// A box's or a cylinder's roundness as one number (`roundness`, 0 to 1; not the modifier
    /// `round`, which swells any node by a radius in metres): `None` for the hard
    /// shape (0, or not given), else the power of its rounded form, 2 over the roundness (1 is
    /// the ellipsoid of its sizes, 0.5 a power of 4; under 0.05 is taken as 0.05, a power of
    /// 40: nearly the hard shape). `corner` (a radius in metres) is the other way to round an
    /// edge, and the two are not given together.
    fn roundness(&self, n: &Node, corner: f32) -> Result<Option<f32>, RecipeError> {
        let round = self.ranged(n, "roundness", 0.0, 0.0, 1.0)?;
        if round <= 0.0 {
            return Ok(None);
        }
        if corner > 0.0 {
            return Err(e(&n.at("roundness"), ErrorCode::Geometry, "\"roundness\" (0 to 1) and \"corner\" (metres) are two ways to round a shape: give one"));
        }
        Ok(Some(2.0 / round.max(0.05)))
    }

    /// The body and the shaping a `figure`'s fields ask for (a shape's, or a rig's).
    pub(super) fn figure_body(&self, n: &Node) -> Result<(specula_corpus::Body, crate::figure::Shaping), RecipeError> {
        self.figure_body_as(n, crate::figure::Shaping::default())
    }

    /// A person (`{"op": "homo", ...}`) as the build makes it, and its refusals at the shape's
    /// path: its body's numbers, the person, and that person made into a `body` shape, read as a
    /// recipe reads one (so every check of a body's is made on it). The one place a person is
    /// resolved: the build and [`super::persons`] both call it.
    pub(super) fn person(&self, n: &Node) -> Result<(specula_corpus::Body, crate::homo::Homo, sdf::SdfNode, super::caro::BodyPlan), RecipeError> {
        let (person, shaping) = self.figure_body_as(n, crate::homo::SHAPING)?;
        let homo = crate::homo::Homo::new(&person, &shaping);
        let json = homo.recipe(crate::homo::resolution_for(&person));
        let parser = super::Parser { style: self.style, known: std::collections::BTreeSet::new() };
        let grown = parser.node(&n.path, &json, "body", super::caro::BODY_FIELDS, true)?;
        let (tree, plan) = self.body_tree(&grown)?;
        // One rule with one exemption (FABRICA.md, "The pelvis and the thighs, derived",
        // point 4): a join `k` is taken where the thighs' field `f` at the crotch is at least
        // `φ k` (`φ = 1.3 − √0.9`), which promises the legs part within `0.3 k` under it; no
        // width at or under the shape's own 0.02 is refused (exempt: 0.02 promises the
        // measures, held on the field at the body's own parting; a narrower width a recipe
        // asks is not checked here either), so the same `f/k` may be taken at 0.02 and
        // refused at a wider width. Past the body's widest `f/φ` the legs part lower than
        // that promise, and past `4f` not at all: refused, saying which, with the widest.
        let asked = f64::from(shaping.smooth);
        if asked > f64::from(crate::homo::SHAPING.smooth) {
            let names: Vec<String> = plan.defs.iter().map(|d| d.name.clone()).collect();
            if let Some(widest) = homo.widest_join_on(&plan.flesh, &names) {
                let most = widest.max(f64::from(crate::homo::SHAPING.smooth));
                if asked > most {
                    let f = widest * crate::homo::THIGH_FIELD_FLOOR;
                    let what = match crate::homo::parting(f, asked) {
                        Some(depth) => format!("parts this body's legs {:.1} mm under the crotch, more than the 0.3 of its width ({:.1} mm) the shape promises", depth * 1e3, 0.3 * asked * 1e3),
                        None => "fuses this body's legs under the crotch (its thighs' field there is at most a quarter of the width)".to_string(),
                    };
                    return Err(e(&n.at("smooth"), ErrorCode::OutOfRange, format!("a join {asked} m wide {what}: it takes at most {:.4} m (its thighs' field there over 1.3 - sqrt 0.9; FABRICA.md, \"The pelvis and the thighs, derived\")", dmath::floor_f64(most * 1e4) / 1e4)).with_numbers(asked, most));
                }
            }
        }
        Ok((person, homo, tree, plan))
    }

    /// The body and the shaping a figure's or a person's fields ask for, `standard` the shaping
    /// where they say nothing.
    pub(super) fn figure_body_as(&self, n: &Node, standard: crate::figure::Shaping) -> Result<(specula_corpus::Body, crate::figure::Shaping), RecipeError> {
        use specula_corpus::{Body, Sex};
        // A refusal names the field it is about, with what was given and the limit it broke.
        let refused = |er: specula_corpus::BodyError| {
            use specula_corpus::BodyError as B;
            let (field, numbers) = match &er {
                B::Stature { given, least, most } => ("stature", Some((*given, if given < least { *least } else { *most }))),
                // (A build is in standard errors and the refusal's numbers are kilograms: they go
                // with a weight only.)
                B::Weight { given, least, most } if n.get("weight").is_some() => ("weight", Some((*given, if given < least { *least } else { *most }))),
                B::Weight { .. } => ("build", None),
                B::Age { given, least, most } => ("age", Some((*given, if given < least { *least } else { *most }))),
                B::Trait { given, least, most, .. } => ("traits", Some((*given, if given < least { *least } else { *most }))),
                B::UnknownTrait { .. } | B::Folded { .. } | B::NotPositive { .. } => ("traits", None),
                B::NotANumber { .. } => ("", None),
            };
            let at = if field.is_empty() { n.path.clone() } else { n.at(field) };
            let refusal = e(&at, ErrorCode::OutOfRange, format!("{}: {er}", er.code()));
            match numbers {
                Some((given, limit)) => refusal.with_numbers(given, limit),
                None => refusal,
            }
        };
        let sex = Sex::parse(self.str(n, "sex", "female")).unwrap_or(Sex::Female);
        let typical = Body::typical(sex);
        // (A recipe's numbers are single precision: the tallest stature the rows cover, written
        // as a recipe writes it, comes back a hair over itself and was refused as outside them.
        // A stature within a hundredth of a millimetre of a limit is that limit.)
        let [shortest, tallest] = specula_corpus::ansur::statures(sex).map(|mm| mm / 1000.0);
        let stature = self.ranged(n, "stature", typical.stature(), 0.3, 3.0)? as f64;
        let stature = [shortest, tallest].into_iter().find(|limit| (stature - limit).abs() < 1e-5).unwrap_or(stature);
        let mut body = if n.get("weight").is_some() {
            if n.get("build").is_some() {
                return Err(e(&n.at("build"), ErrorCode::Geometry, "a figure has a build or a weight, not both"));
            }
            // (As for the stature: a weight within a tenth of a gram of a limit is that limit.)
            let weight = self.ranged(n, "weight", typical.weight(), 1.0, 1000.0)? as f64;
            let weight = Body::weights(sex, stature).into_iter().find(|limit| (weight - limit).abs() < 1e-4).unwrap_or(weight);
            Body::new(sex, stature, weight)
        } else if let Some(Val::Str(preset_name)) = n.get("build") {
            let preset = specula_corpus::BuildPreset::parse(preset_name)
                .ok_or_else(|| e(&n.at("build"), ErrorCode::OutOfRange, format!("unknown build preset '{preset_name}'")))?;
            Body::with_preset(sex, stature, preset)
        } else {
            // Owner ruling (2026-12-17): default human figures use the leaner ANSUR II build
            // (`DEFAULT_HUMAN_BUILD = -1.2` SD), while the ANSUR II mean soldier remains
            // selectable via `"build": "soldier"` or `"build": 0.0`.
            Body::with_build(sex, stature, self.ranged(n, "build", specula_corpus::DEFAULT_HUMAN_BUILD, -20.0, 20.0)? as f64)
        }
        .map_err(refused)?;
        if n.get("age").is_some() {
            body = body.with_age(self.ranged(n, "age", 30.0, 0.0, 200.0)? as f64).map_err(refused)?;
        }
        if let Some(Val::Obj(traits)) = n.get("traits") {
            let mut set = Vec::new();
            for (name, _) in &traits.fields {
                set.push((name.as_str(), self.ranged(traits, name, 0.0, -100.0, 100.0)? as f64));
            }
            body = body.with_traits(&set).map_err(|er| {
                use specula_corpus::BodyError as B;
                let refusal = |at: &str| e(at, ErrorCode::OutOfRange, format!("{}: {er}", er.code()));
                match &er {
                    B::Trait { name, given, least, most } => refusal(&traits.at(name)).with_numbers(*given, if given < least { *least } else { *most }),
                    B::UnknownTrait { name } => refusal(&traits.at(name)),
                    _ => refusal(&traits.path),
                }
            })?;
        }
        let shaping = crate::figure::Shaping {
            // (Past 60 degrees a hand's cut is no longer its room's top: not built, and refused.)
            arms: self.ranged(n, "arms", standard.arms, 0.0, 60.0)? as f64,
            legs: self.ranged(n, "legs", standard.legs, 0.0, 45.0)? as f64,
            smooth: self.ranged(n, "smooth", standard.smooth as f64, 0.0, 0.2)?,
        };
        Ok((body, shaping))
    }

    /// Builds a parametric human head (`"op": "homo_head"`) via [`crate::homo::caput`], returning
    /// the [`crate::homo::caput::BuiltHead`] and the requested piece (`"whole"`, `"head"`, `"eyes"`).
    pub(super) fn homo_head_built(&self, n: &Node) -> Result<(crate::homo::caput::BuiltHead, &'static str), RecipeError> {
        let (body, shaping) = self.figure_body_as(n, crate::homo::SHAPING)?;
        if !self.coarse {
            if let Some(text) = crate::homo::limits_note(&body) {
                self.tally.note(format!("{}: {text}", n.path));
            }
        }
        let man = crate::homo::Homo::new(&body, &shaping);
        let style_name = self.str(n, "style", "realistic");
        let style = self.homo_head_style(n, &man)?;
        if !self.coarse {
            let mut out_ov = self.homo_head_out_of_bounds_notes(n, style_name);
            if style_name != "realistic" && !out_ov.iter().any(|s| s.starts_with("style=")) {
                out_ov.insert(0, format!("style={style_name}"));
            }
            if !out_ov.is_empty() {
                self.tally.note(format!(
                    "{}: homo_head overrides ({}) push facial proportions outside measured ANSUR II human bounds",
                    n.path,
                    out_ov.join(", ")
                ));
            }
        }
        let mut subdiv = self.int(n, "subdiv", 1, 0, 2)?;
        if self.coarse {
            subdiv = subdiv.saturating_sub(1);
        }
        let part = match self.str(n, "part", "whole") {
            "head" => "head",
            "eyes" => "eyes",
            _ => "whole",
        };
        let predicted = crate::homo::caput::predict_triangles(subdiv, part);
        self.tally.would_grow(&n.path, 0, predicted)?;
        // `caput::build_styled` always subdivides the head cage even when `part == "eyes"`,
        // so charge work upfront for the full build before emitting landmarks or subdividing.
        charge(self.tally, &n.path, crate::homo::caput::predict_work(subdiv))?;
        let lm = crate::homo::caput::HeadLandmarks::of_overrides(&man, &style.face)
            .map_err(|er| e(&n.path, ErrorCode::Geometry, er.to_string()))?;
        let built = crate::homo::caput::build_styled(&lm, subdiv, &style);
        Ok((built, part))
    }

    /// Assembles the requested piece of a `"homo_head"` node into a [`Shape`] and accounts for its
    /// triangles and extent in the build tally.
    pub(super) fn homo_head_shape(&self, n: &Node) -> Result<Shape, RecipeError> {
        let (built, part) = self.homo_head_built(n)?;
        let shape = match part {
            "head" => built.head,
            "eyes" => built.eyes,
            _ => {
                let mut s = built.head;
                s.merge(&built.eyes);
                s
            }
        };
        self.tally.grow(&n.path, 0, shape.triangle_count())?;
        check_extent(&shape, &n.path)?;
        Ok(shape)
    }

    pub(super) fn parse_surface_spec(&self, n: &Node) -> Result<crate::knobs::SurfaceSpec, RecipeError> {
        let tier = match n.get("surface_tier") {
            Some(Val::Str(s)) => Some(s.as_str()),
            _ => None,
        };
        let size = if n.get("atlas_size").is_some() {
            let v = self.num(n, "atlas_size", 0.0)?;
            Some(exact_atlas_size(&n.at("atlas_size"), v)?)
        } else {
            None
        };
        crate::knobs::surface_spec_from(tier, size).map_err(|er| knob_err(&n.at(&er.path), er))
    }

    fn parse_homo_colors(
        &self,
        op: &str,
        n: &Node,
        head_style: &mut crate::homo::caput::StyleOverrides,
    ) -> Result<(), RecipeError> {
        if let Some(Val::Obj(cmap)) = n.get("colors") {
            for (k, v) in &cmap.fields {
                if let Val::Str(c) = v {
                    let Some(rgba) = resolve_style_color(self.style, c) else {
                        return Err(e(&cmap.at(k), ErrorCode::UnknownColor, format!("unknown color '{c}' for {op} colors.{k}")));
                    };
                    if crate::knobs::find(op, &format!("colors.{k}")).is_none() {
                        return Err(e(&cmap.at(k), ErrorCode::UnknownField, format!("unknown {op} color '{k}' (skin, lip, iris, sclera)")));
                    }
                    match k.as_str() {
                        "skin" => head_style.skin_color = Some(rgba),
                        "lip" => head_style.lip_color = Some(rgba),
                        "iris" => head_style.iris_color = Some(rgba),
                        "sclera" => head_style.sclera_color = Some(rgba),
                        _ => unreachable!("HOMO_COLOR_SPECS only defines skin, lip, iris, sclera"),
                    }
                }
            }
        }
        Ok(())
    }

    fn apply_face_overrides(
        &self,
        n: &Node,
        man: &crate::homo::Homo,
        head_style: &mut crate::homo::caput::StyleOverrides,
        macros: [Option<f64>; 5],
        explicit: &BTreeMap<String, f64>,
    ) -> Result<(), RecipeError> {
        let [eye_scale, jaw_narrow, nose_scale, ear_scale, brow_ridge] = macros;
        let has_macros = eye_scale.is_some() || jaw_narrow.is_some() || nose_scale.is_some() || ear_scale.is_some() || brow_ridge.is_some();
        if !has_macros && explicit.is_empty() {
            return Ok(());
        }
        let base0 = crate::homo::facies::Face::of(man)
            .map_err(|er| e(&n.path, ErrorCode::Geometry, er.to_string()))?;
        if has_macros {
            let base = head_style
                .face
                .apply(&base0)
                .map_err(|er| e(&n.path, ErrorCode::Geometry, er.to_string()))?;
            let face = &mut head_style.face.numbers;
            if let Some(es) = eye_scale {
                let r = (base.eye_radius * es).clamp(0.0085, 0.026);
                let spacing = (base.eye_spacing * (1.0 + 0.35 * (es - 1.0))).clamp(0.048, 0.088);
                let max_open = (spacing - 0.014).min(2.45 * r).min(0.056);
                let opening = (base.eye_opening * (0.55 + 0.45 * es)).clamp(0.016, max_open);
                let height = (base.eye_height * (0.35 + 0.65 * es)).clamp(0.004, (1.75 * r).min(0.036));
                face.insert("eye.radius".into(), r);
                face.insert("eye.spacing".into(), spacing);
                face.insert("eye.opening".into(), opening);
                face.insert("eye.height".into(), height);
            }
            if let Some(jn) = jaw_narrow {
                face.insert("jaw.breadth".into(), (base.jaw_breadth * jn).clamp(0.081, 0.158));
                face.insert("chin.breadth".into(), (base.chin_breadth * jn).clamp(0.012, 0.058));
            }
            if let Some(ns) = nose_scale {
                face.insert("nose.projection".into(), (base.nose_projection * ns).clamp(0.004, 0.038));
                face.insert("nose.breadth".into(), (base.nose_breadth * ns).clamp(0.012, 0.058));
            }
            if let Some(ea) = ear_scale {
                face.insert("ear.length".into(), (base.ear_length * ea).clamp(0.032, 0.088));
                face.insert("ear.protrusion".into(), (base.ear_protrusion * ea).clamp(0.006, 0.038));
            }
            if let Some(br) = brow_ridge {
                face.insert("brow.ridge".into(), (base.brow_ridge * br).clamp(0.0, 0.024));
            }
        }
        for (k, &v) in explicit {
            head_style.face.numbers.insert(k.clone(), v);
        }
        head_style
            .face
            .apply(&base0)
            .map_err(|er| e(&n.path, ErrorCode::Geometry, er.to_string()))?;
        Ok(())
    }

    fn homo_head_out_of_bounds_notes(&self, n: &Node, style_name: &str) -> Vec<String> {
        let mut out_ov = Vec::new();
        if style_name != "realistic" {
            out_ov.push(format!("style={style_name}"));
        }
        let iris_default = if style_name == "anime" {
            crate::knobs::DEFAULT_IRIS_RATIO_ANIME
        } else {
            crate::knobs::DEFAULT_IRIS_RATIO_REALISTIC
        };
        if let Some(Val::Obj(ov)) = n.get("overrides") {
            for &(k, lo, hi) in &[
                ("eye_scale", 0.85f64, 1.15f64),
                ("jaw_narrow", 0.85, 1.15),
                ("nose_scale", 0.85, 1.15),
                ("ear_scale", 0.85, 1.15),
                ("brow_ridge", 0.70, 1.30),
                ("iris_ratio", 0.35, 0.55),
            ] {
                if ov.get(k).is_some() {
                    let def = if k == "iris_ratio" { iris_default } else { 1.0 };
                    if let Ok(vf) = self.num(ov, k, def) {
                        if !(lo..=hi).contains(&vf) {
                            out_ov.push(format!("{k}={vf:.2}"));
                        }
                    }
                }
            }
        }
        out_ov
    }

    /// Resolves `style`, `overrides` (6 head macro shorthands + all 36 `facies` dotted facial
    /// keys), `colors` (`skin`, `lip`, `iris`, `sclera`), and `surface_tier`/`atlas_size` for
    /// `"op": "homo_head"`.
    pub(super) fn homo_head_style(
        &self,
        n: &Node,
        man: &crate::homo::Homo,
    ) -> Result<crate::homo::caput::StyleOverrides, RecipeError> {
        let style_name = self.str(n, "style", "realistic");
        let mut head_style = if style_name == "anime" {
            crate::homo::caput::StyleOverrides::anime()
        } else {
            crate::homo::caput::StyleOverrides::default()
        };
        let iris_default = if style_name == "anime" {
            crate::knobs::DEFAULT_IRIS_RATIO_ANIME
        } else {
            crate::knobs::DEFAULT_IRIS_RATIO_REALISTIC
        };

        if let Some(Val::Obj(ov)) = n.get("overrides") {
            let mut macros: [Option<f64>; 5] = [None; 5];
            let mut explicit: BTreeMap<String, f64> = BTreeMap::new();
            for (k, _) in &ov.fields {
                let kp = format!("overrides.{k}");
                let val = self.num(ov, k, if k == "iris_ratio" { iris_default } else { 1.0 })?;
                let v = crate::knobs::check("homo_head", &kp, val).map_err(|er| knob_err(&ov.at(k), er))?;
                match k.as_str() {
                    "eye_scale" => macros[0] = Some(v),
                    "jaw_narrow" => macros[1] = Some(v),
                    "nose_scale" => macros[2] = Some(v),
                    "ear_scale" => macros[3] = Some(v),
                    "brow_ridge" => macros[4] = Some(v),
                    "iris_ratio" => head_style.iris_ratio = Some(v),
                    _ => {
                        explicit.insert(k.clone(), v);
                    }
                }
            }
            self.apply_face_overrides(n, man, &mut head_style, macros, &explicit)?;
        }

        self.parse_homo_colors("homo_head", n, &mut head_style)?;
        head_style.surface = self.parse_surface_spec(n)?;
        Ok(head_style)
    }

    /// Resolves `style`, `expressions`, `hands`, `overrides` (14 macro shorthands + all 36
    /// `facies` dotted facial keys), optional `colors`, and `surface_tier`/`atlas_size` for both
    /// `"op": "homo_body"` and `"rig": { "homo": ... }` so rig and mesh stay bit-aligned.
    pub(super) fn homo_body_style(
        &self,
        n: &Node,
        man: &crate::homo::Homo,
    ) -> Result<crate::homo::forma::BodyStyleOverrides, RecipeError> {
        let op = if n.op == "homo_body" { "homo_body" } else { "rig.homo" };
        let style_name = self.str(n, "style", "realistic");
        let mut style = if style_name == "anime" {
            crate::homo::forma::BodyStyleOverrides::anime()
        } else {
            crate::homo::forma::BodyStyleOverrides::default()
        };
        style.expressions_full = self.bool(n, "expressions_full", false);
        style.expressions = self.bool(n, "expressions", false) || style.expressions_full;
        style.hands = self.bool(n, "hands", false);
        if op == "homo_body" {
            style.muscle = self.num(n, "muscle", 0.0)?.clamp(0.0, 1.0);
            style.head_detail = self.bool(n, "head_detail", false);
        }
        let iris_default = if style_name == "anime" {
            crate::knobs::DEFAULT_IRIS_RATIO_ANIME
        } else {
            crate::knobs::DEFAULT_IRIS_RATIO_REALISTIC
        };

        if let Some(Val::Obj(ov)) = n.get("overrides") {
            let mut macros: [Option<f64>; 5] = [None; 5];
            let mut explicit: BTreeMap<String, f64> = BTreeMap::new();
            for (k, _) in &ov.fields {
                let kp = format!("overrides.{k}");
                let val = self.num(ov, k, if k == "iris_ratio" { iris_default } else { 1.0 })?;
                let v = crate::knobs::check(op, &kp, val).map_err(|er| knob_err(&ov.at(k), er))?;
                match k.as_str() {
                    "head_scale" => style.head_scale = v,
                    "trunk_scale" => style.trunk_scale = v,
                    "leg_scale" => style.leg_scale = v,
                    "arm_scale" => style.arm_scale = v,
                    "limb_slender" => style.limb_slender = v,
                    "torso_chest" => style.torso_width[0] = v,
                    "torso_waist" => style.torso_width[1] = v,
                    "torso_hips" => style.torso_width[2] = v,
                    "eye_scale" => macros[0] = Some(v),
                    "jaw_narrow" => macros[1] = Some(v),
                    "nose_scale" => macros[2] = Some(v),
                    "ear_scale" => macros[3] = Some(v),
                    "brow_ridge" => macros[4] = Some(v),
                    "iris_ratio" => style.head_style.iris_ratio = Some(v),
                    _ => {
                        explicit.insert(k.clone(), v);
                    }
                }
            }
            self.apply_face_overrides(n, man, &mut style.head_style, macros, &explicit)?;
        }

        self.parse_homo_colors(op, n, &mut style.head_style)?;
        style.head_style.surface = self.parse_surface_spec(n)?;
        Ok(style)
    }

    /// Builds a complete watertight parametric human body (`"op": "homo_body"`) via
    /// [`crate::homo::forma`], returning the [`crate::homo::forma::BuiltBody`] and the requested
    /// piece (`"whole"`, `"body"`, `"eyes"`).
    pub(super) fn homo_body_built(&self, n: &Node) -> Result<(crate::homo::forma::BuiltBody, &'static str), RecipeError> {
        let (body, shaping) = self.figure_body_as(n, crate::homo::SHAPING)?;
        let man = crate::homo::Homo::new(&body, &shaping);
        let style_name = self.str(n, "style", "realistic");
        let style = self.homo_body_style(n, &man)?;
        let mut subdiv = self.int(n, "subdiv", 1, 0, 2)?;
        if self.coarse {
            subdiv = subdiv.saturating_sub(1);
        }
        let part = match self.str(n, "part", "whole") {
            "body" => "body",
            "eyes" => "eyes",
            _ => "whole",
        };
        let s3_key = self.cache.map(|_| {
            let mut h = StableHasher::with_seed(0x7374_6167_6533_6862);
            h.write_u64(crate::homo::forma::stage3_body_key(&man, subdiv, &style));
            h.write_str(part);
            h.write_bool(self.coarse);
            h.write_str(&n.path);
            h.write_str(style_name);
            h.write_str(self.dna.unwrap_or(""));
            let caps = self.tally.caps.borrow();
            h.write_u64(caps.len() as u64);
            for (k, &(r, m)) in caps.iter() {
                h.write_str(k);
                h.write_u32(r);
                h.write_u32(m);
            }
            h.finish()
        });
        if let (Some(cache), Some(key)) = (self.cache, s3_key) {
            if let Some((super::stage_cache::StagePayload::Stage3Body(hit), replay)) =
                cache.get(super::stage_cache::StageId::RigSkinWeights, key)
            {
                replay.replay_into(self.tally)?;
                return Ok(((*hit).clone(), part));
            }
        }
        let mut notes = Vec::new();
        if !self.coarse {
            if let Some(text) = crate::homo::limits_note(&body) {
                notes.push(format!("{}: {text}", n.path));
            }
            let mut out_ov: Vec<String> = Vec::new();
            if style_name != "realistic" {
                out_ov.push(format!("style={style_name}"));
            }
            for (label, val) in [
                ("head_scale", style.head_scale),
                ("trunk_scale", style.trunk_scale),
                ("leg_scale", style.leg_scale),
                ("arm_scale", style.arm_scale),
                ("limb_slender", style.limb_slender),
                ("torso_chest", style.torso_width[0]),
                ("torso_waist", style.torso_width[1]),
                ("torso_hips", style.torso_width[2]),
            ] {
                if !(0.85..=1.15).contains(&val) {
                    out_ov.push(format!("{label}={val:.2}"));
                }
            }
            for note in self.homo_head_out_of_bounds_notes(n, style_name) {
                if !note.starts_with("style=") {
                    out_ov.push(note);
                }
            }
            if !out_ov.is_empty() {
                notes.push(format!(
                    "{}: homo_body overrides ({}) push proportions outside measured ANSUR II human bounds",
                    n.path,
                    out_ov.join(", ")
                ));
            }
            for note in &notes {
                self.tally.note(note.clone());
            }
        }
        let predicted = crate::homo::forma::predict_triangles(subdiv, part);
        self.tally.would_grow(&n.path, 0, predicted)?;
        let work_spent = crate::homo::forma::predict_work(subdiv);
        // `forma::build_styled` always subdivides the full body cage even when `part == "eyes"`,
        // so charge predicted work upfront before building (matching `body_plan_built`).
        charge(self.tally, &n.path, work_spent)?;
        let built = crate::homo::forma::build_styled_cached(&man, subdiv, &style, self.cache)
            .map_err(|er| e(&n.path, ErrorCode::Geometry, er.to_string()))?;
        let tris = match part {
            "body" => built.body.triangle_count(),
            "eyes" => built.eyes.triangle_count(),
            _ => built.body.triangle_count() + built.eyes.triangle_count(),
        };
        let stat_json = Json::obj([
            ("op", Json::from("homo_body")),
            ("style", Json::from(style_name)),
            ("subdiv", Json::from(subdiv)),
            ("part", Json::from(part)),
            ("bones", Json::from(built.rig.bones.len())),
            ("triangles", Json::from(tris)),
        ]);
        self.stat(&n.path, stat_json.clone());
        if let (Some(cache), Some(key)) = (self.cache, s3_key) {
            let replay = super::stage_cache::TallyReplay {
                work_spent,
                work_path: n.path.clone(),
                predicted_triangles: predicted,
                notes,
                stats: vec![(n.path.clone(), stat_json)],
                made_counts: 0,
                round_used: 0,
            };
            cache.insert(
                super::stage_cache::StageId::RigSkinWeights,
                key,
                super::stage_cache::StagePayload::Stage3Body(Arc::new(built.clone())),
                replay,
            );
        }
        Ok((built, part))
    }

    /// Assembles the requested piece of a `"homo_body"` node into a [`Shape`] and accounts for its
    /// triangles and extent in the build tally.
    pub(super) fn homo_body_shape(&self, n: &Node) -> Result<Shape, RecipeError> {
        let (built, part) = self.homo_body_built(n)?;
        let shape = match part {
            "body" => built.body,
            "eyes" => built.eyes,
            _ => {
                let mut s = built.body;
                s.merge(&built.eyes);
                s
            }
        };
        self.tally.grow(&n.path, 0, shape.triangle_count())?;
        check_extent(&shape, &n.path)?;
        Ok(shape)
    }

    fn load_plan_text(&self, stem: &str, path: &str) -> Result<&str, RecipeError> {
        if let Some(lib) = self.library {
            for key in [format!("{stem}.plan"), format!("plans/{stem}.plan.json"), format!("{stem}.plan.json"), stem.to_owned()] {
                if let Some(text) = lib.get(&key) {
                    return Ok(text.as_str());
                }
            }
        }
        if let Some(text) = crate::nervus::planum_data::builtin_plan(stem) {
            return Ok(text);
        }
        let builtins: Vec<&str> = crate::nervus::planum_data::BUILTIN_PLANS.iter().map(|(n, _)| *n).collect();
        Err(e(path, ErrorCode::UnknownAsset, format!("plan '{stem}' is not in the recipe library or built-in plans ({})", builtins.join(", "))))
    }

    fn apply_plan_scales(&self, n: &Node, scales: &mut BTreeMap<String, f64>) -> Result<(), RecipeError> {
        if let Some(Val::Obj(sc)) = n.get("scales") {
            for (k, _) in &sc.fields {
                let val = self.num(sc, k, 1.0)?;
                let v = crate::knobs::check("body_plan", &format!("scales.{k}"), val)
                    .map_err(|er| knob_err(&sc.at(k), er))?;
                scales.insert(k.clone(), v);
            }
        }
        if n.get("scale").is_some() {
            let val = self.num(n, "scale", 1.0)?;
            let s = crate::knobs::check("body_plan", "scale", val)
                .map_err(|er| knob_err(&n.at("scale"), er))?;
            let entry = scales.entry("overall".to_owned()).or_insert(1.0);
            let combined = *entry * s;
            let lo = crate::nervus::planum_data::MIN_PLAN_SCALE;
            let hi = crate::nervus::planum_data::MAX_PLAN_SCALE;
            if !combined.is_finite() || !(lo..=hi).contains(&combined) {
                return Err(e(&n.at("scale"), ErrorCode::OutOfRange, format!("combined overall scale {combined} is outside {lo}..={hi}")));
            }
            *entry = combined;
        }
        Ok(())
    }

    /// Extracts only the skeleton for `"rig": { "body_plan": { ... } }` with zero mesh/subdiv work.
    pub(super) fn body_plan_rig(&self, n: &Node) -> Result<Rig, RecipeError> {
        let mut data = match (n.get("plan"), n.get("file")) {
            (Some(Val::BodyPlanRig(d)), _) => (**d).clone(),
            (_, Some(Val::Str(stem))) => {
                let text = self.load_plan_text(stem, &n.at("file"))?;
                crate::nervus::planum_data::BodyPlanRigData::from_json_str(text)
                    .map_err(|er| e(&n.at("file"), ErrorCode::InvalidRig, er.to_string()))?
            }
            _ => return Err(e(&n.path, ErrorCode::MissingField, "rig.body_plan needs either \"plan\" or \"file\"")),
        };
        self.apply_plan_scales(n, &mut data.scales)?;
        data.build_rig().map_err(|er| e(&n.path, ErrorCode::InvalidRig, er.to_string()))
    }

    /// Builds a species-agnostic data-driven body (`"op": "body_plan"`) via
    /// [`crate::nervus::planum_data`], returning the [`crate::nervus::planum_data::BuiltPlanBody`]
    /// and the requested piece (`"whole"`, `"body"`, `"extras"`).
    pub(super) fn body_plan_built(&self, n: &Node) -> Result<(crate::nervus::planum_data::BuiltPlanBody, &'static str), RecipeError> {
        let mut data = match (n.get("plan"), n.get("file")) {
            (Some(Val::BodyPlan(d)), _) => (**d).clone(),
            (_, Some(Val::Str(stem))) => {
                let text = self.load_plan_text(stem, &n.at("file"))?;
                crate::nervus::planum_data::BodyPlanData::from_json_str(text)
                    .map_err(|er| e(&n.at("file"), ErrorCode::WrongType, er.to_string()))?
            }
            _ => return Err(e(&n.path, ErrorCode::MissingField, "body_plan needs either \"plan\" or \"file\"")),
        };
        data.validate_limits().map_err(|er| e(&n.path, ErrorCode::Limit, er.to_string()))?;
        self.apply_plan_scales(n, &mut data.scales)?;
        data.surface = self.parse_surface_spec(n)?;
        let mut overrides: BTreeMap<String, Rgba> = BTreeMap::new();
        for key in ["roles", "palette"] {
            if let Some(Val::Obj(cmap)) = n.get(key) {
                for (k, v) in &cmap.fields {
                    if let Val::Str(c) = v {
                        if let Some(rgba) = resolve_style_color(self.style, c) {
                            overrides.insert(k.clone(), rgba);
                        }
                    }
                }
            }
        }
        let plan_name = data.name.clone();
        data.apply_palette(&overrides, |role| {
            self.style
                .scoped_color(self.recipe_name, role)
                .or_else(|| self.style.color_for(&plan_name, role))
        });
        let mut subdiv = self.int(n, "subdiv", i64::from(data.subdiv), 0, 2)?;
        if self.coarse {
            subdiv = subdiv.saturating_sub(1);
        }
        let part = match self.str(n, "part", "whole") {
            "body" => "body",
            "extras" => "extras",
            _ => "whole",
        };
        let predicted = data.predict_triangles(Some(subdiv), part);
        self.tally.would_grow(&n.path, 0, predicted)?;
        // `build_body` always subdivides the body cage even when `part == "extras"`, so charge
        // work for the full build to prevent bypassing `MAX_BUILD_WORK`.
        let work_tris = data.predict_triangles(Some(subdiv), "whole");
        charge(self.tally, &n.path, (work_tris as u64).saturating_mul(crate::work::TIER1_SUBDIVIDE))?;
        let built = crate::nervus::planum_data::build_body(&data, Some(subdiv))
            .map_err(|er| e(&n.path, ErrorCode::Geometry, er.to_string()))?;
        let tris = match part {
            "body" => built.body.triangle_count(),
            "extras" => built.extras.triangle_count(),
            _ => built.body.triangle_count() + built.extras.triangle_count(),
        };
        self.stat(
            &n.path,
            Json::obj([
                ("op", Json::from("body_plan")),
                ("plan", Json::from(data.name.as_str())),
                ("subdiv", Json::from(subdiv)),
                ("part", Json::from(part)),
                ("bones", Json::from(built.rig.bones.len())),
                ("triangles", Json::from(tris)),
            ]),
        );
        Ok((built, part))
    }

    /// Assembles the requested piece of a `"body_plan"` node into a [`Shape`] and accounts for its
    /// triangles and extent in the build tally.
    pub(super) fn body_plan_shape(&self, n: &Node) -> Result<Shape, RecipeError> {
        let (built, part) = self.body_plan_built(n)?;
        let shape = match part {
            "body" => built.body,
            "extras" => built.extras,
            _ => {
                let mut s = built.body;
                s.merge(&built.extras);
                s
            }
        };
        self.tally.grow(&n.path, 0, shape.triangle_count())?;
        check_extent(&shape, &n.path)?;
        Ok(shape)
    }

    /// Resolves a `"body_plan"` node's [`crate::nervus::planum_data::BodyPlanData`] with scales
    /// applied, for landmark extraction and `pilus` sibling `"host"` anchoring.
    pub(super) fn body_plan_data_resolved(
        &self,
        n: &Node,
    ) -> Result<crate::nervus::planum_data::BodyPlanData, RecipeError> {
        let mut data = match (n.get("plan"), n.get("file")) {
            (Some(Val::BodyPlan(d)), _) => (**d).clone(),
            (_, Some(Val::Str(stem))) => {
                let text = self.load_plan_text(stem, &n.at("file"))?;
                crate::nervus::planum_data::BodyPlanData::from_json_str(text)
                    .map_err(|er| e(&n.at("file"), ErrorCode::WrongType, er.to_string()))?
            }
            _ => return Err(e(&n.path, ErrorCode::MissingField, "body_plan needs either \"plan\" or \"file\"")),
        };
        data.validate_limits().map_err(|er| e(&n.path, ErrorCode::Limit, er.to_string()))?;
        self.apply_plan_scales(n, &mut data.scales)?;
        Ok(data)
    }

    /// Builds a landmark-anchored parametric hair or fur asset (`"op": "pilus"`) via
    /// [`crate::pilus`], enforcing triangle and build-work budgets before allocation.
    pub(super) fn pilus_built(&self, n: &Node) -> Result<(crate::pilus::BuiltHair, usize), RecipeError> {
        self.pilus_built_with_host(n, None)
    }

    /// Builds a `"pilus"` node, inheriting exact morphed anchors from `host` when `"host"` is set.
    pub(super) fn pilus_built_with_host(
        &self,
        n: &Node,
        host: Option<&super::landmarks::PilusHost>,
    ) -> Result<(crate::pilus::BuiltHair, usize), RecipeError> {
        use crate::pilus::{self, CurlClass, HairAnchorSet, HairMorph, HairParams, HairPart, HairStyle, WhorlDir};

        let style_str = self.str(n, "style", "");
        let style = HairStyle::parse(style_str).ok_or_else(|| {
            let known: Vec<&str> = HairStyle::ALL.iter().map(|s| s.as_str()).collect();
            e(&n.at("style"), ErrorCode::UnknownName, format!("unknown pilus style '{style_str}' (known: {})", known.join(", ")))
        })?;

        let mut params = HairParams::for_style(style);
        if n.get("length").is_some() {
            params.length_m = f64::from(self.ranged(n, "length", params.length_m, 0.002, 1.50)?);
        }
        if let Some(Val::Str(c)) = n.get("curl") {
            if let Some(cc) = CurlClass::parse(c) {
                params.curl_class = cc;
            }
        }
        if let Some(Val::Str(p)) = n.get("part") {
            if let Some(hp) = HairPart::parse(p) {
                params.part = hp;
            }
        }
        if let Some(Val::Str(w)) = n.get("whorl") {
            if let Some(wd) = WhorlDir::parse(w) {
                params.whorl = wd;
            }
        }
        if n.get("density").is_some() {
            params.density = f64::from(self.ranged(n, "density", params.density, 0.2, 2.0)?);
        }
        if n.get("volume").is_some() {
            params.volume = f64::from(self.ranged(n, "volume", params.volume, 0.3, 2.0)?);
        }
        if n.get("eumelanin").is_some() {
            params.eumelanin = f64::from(self.ranged(n, "eumelanin", params.eumelanin, 0.0, 8.0)?);
        }
        if n.get("pheomelanin").is_some() {
            params.pheomelanin = f64::from(self.ranged(n, "pheomelanin", params.pheomelanin, 0.0, 4.0)?);
        }
        if let Some(Val::Str(c)) = n.get("dye") {
            if let Some(rgba) = resolve_style_color(self.style, c) {
                params.dye_tint = Some([rgba[0], rgba[1], rgba[2]]);
            }
        }
        if let Some(Val::Str(m)) = n.get("morph") {
            if let Some(hm) = HairMorph::parse(m) {
                params.morph = hm;
            }
        }
        if n.get("cards").is_some() {
            params.cards = Some(self.bool(n, "cards", true));
        }
        params.seed = if n.get("seed").is_some() {
            u64::from(self.int(n, "seed", 0, 0, i64::from(u32::MAX))?)
        } else {
            self.seed
        };

        let mut lod = self.int(n, "lod", 0, 0, 3)? as usize;
        if self.coarse {
            lod = (lod + 1).min(3);
        }

        // Resolve landmark anchors: sibling `host` part, explicit creature plan/file, human corpus, or standalone bounds.
        let anchors = if n.get("host").is_some() {
            if n.get("plan").is_some() || n.get("file").is_some() || n.get("sex").is_some() {
                return Err(e(
                    &n.at("host"),
                    ErrorCode::WrongType,
                    "pilus \"host\" cannot be combined with \"sex\", \"plan\", or \"file\"",
                ));
            }
            let Some(h) = host else {
                return Err(e(
                    &n.at("host"),
                    ErrorCode::UnknownName,
                    "pilus \"host\" is only valid on a top-level pilus part naming a sibling homo_body, homo_head, or body_plan part",
                ));
            };
            if style.is_creature() && !h.is_creature {
                return Err(e(
                    &n.at("host"),
                    ErrorCode::WrongType,
                    format!("creature pilus style '{style_str}' requires a body_plan host, not a human host"),
                ));
            }
            if !style.is_creature() && h.is_creature {
                return Err(e(
                    &n.at("host"),
                    ErrorCode::WrongType,
                    format!("human pilus style '{style_str}' requires a homo_body or homo_head host, not a body_plan host"),
                ));
            }
            if h.is_anime && n.get("morph").is_none() {
                params.morph = HairMorph::Anime;
            }
            h.anchors.clone()
        } else {
            // Charge conservative triangle + work budget upfront before constructing geometry.
            // (Done below for all paths after morph resolution.)
            if n.get("plan").is_some() || n.get("file").is_some() {
                let mut data = match (n.get("plan"), n.get("file")) {
                    (Some(Val::BodyPlan(d)), _) => (**d).clone(),
                    (_, Some(Val::Str(stem))) => {
                        let text = self.load_plan_text(stem, &n.at("file"))?;
                        crate::nervus::planum_data::BodyPlanData::from_json_str(text)
                            .map_err(|er| e(&n.at("file"), ErrorCode::WrongType, er.to_string()))?
                    }
                    _ => unreachable!(),
                };
                data.validate_limits().map_err(|er| e(&n.path, ErrorCode::Limit, er.to_string()))?;
                self.apply_plan_scales(n, &mut data.scales)?;
                let plan_work = data.predict_triangles(Some(0), "whole") as u64;
                charge(self.tally, &n.path, plan_work.saturating_mul(crate::work::TIER1_SUBDIVIDE))?;
                let built_plan = crate::nervus::planum_data::build_body(&data, Some(0))
                    .map_err(|er| e(&n.path, ErrorCode::Geometry, er.to_string()))?;
                HairAnchorSet::from_body_plan(&data, &built_plan)
            } else if n.get("sex").is_some() {
                let (body, _) = self.figure_body_as(n, crate::homo::SHAPING)?;
                let man = crate::homo::Homo::new(&body, &crate::homo::SHAPING);
                let lm = crate::homo::caput::HeadLandmarks::of_default(&man)
                    .map_err(|er| e(&n.path, ErrorCode::Geometry, er.to_string()))?;
                HairAnchorSet::from_head_landmarks(&lm)
            } else {
                let origin = self.vec3(n, "origin", [0.0, 1.62, 0.0])?;
                let radius = f64::from(self.ranged(n, "radius", if style.is_creature() { 0.14 } else { 0.088 }, 0.03, 2.0)?);
                HairAnchorSet::from_bounds(origin.map(f64::from), radius, style.is_creature())
            }
        };

        // Charge conservative triangle + work budget upfront before constructing geometry.
        let predicted = pilus::predict_triangles(&params, lod);
        let work_spent = (pilus::predict_triangles(&params, 0) as u64).saturating_mul(crate::work::TIER1_SUBDIVIDE);
        let pkey = self.cache.map(|_| super::stage_cache::hash_pilus_key(&params, &anchors, lod, &n.path, self.coarse));
        if let (Some(cache), Some(key)) = (self.cache, pkey) {
            if let Some((super::stage_cache::StagePayload::Stage5Pilus(hit), replay)) =
                cache.get(super::stage_cache::StageId::AttachmentsAndWrap, key)
            {
                replay.replay_into(self.tally)?;
                return Ok(((*hit).clone(), lod));
            }
        }
        self.tally.would_grow(&n.path, 0, predicted)?;
        charge(self.tally, &n.path, work_spent)?;

        let built = pilus::build_hair(&params, &anchors).map_err(|er| e(&n.path, ErrorCode::Geometry, er.to_string()))?;
        let lod_tris = built.lod(lod).triangle_count();
        let stat_json = Json::obj([
            ("op", Json::from("pilus")),
            ("style", Json::from(style.as_str())),
            ("lod", Json::from(lod as u64)),
            ("triangles", Json::from(lod_tris)),
            ("chain_bones", Json::from(built.chain_bones.len())),
        ]);
        self.stat(&n.path, stat_json.clone());
        if let (Some(cache), Some(key)) = (self.cache, pkey) {
            let replay = super::stage_cache::TallyReplay {
                work_spent,
                work_path: n.path.clone(),
                predicted_triangles: predicted,
                notes: Vec::new(),
                stats: vec![(n.path.clone(), stat_json)],
                made_counts: 0,
                round_used: 0,
            };
            cache.insert(
                super::stage_cache::StageId::AttachmentsAndWrap,
                key,
                super::stage_cache::StagePayload::Stage5Pilus(Arc::new(built.clone())),
                replay,
            );
        }
        Ok((built, lod))
    }

    /// Assembles a `"pilus"` node into a [`Shape`] and accounts for its triangles and extent.
    pub(super) fn pilus_shape(&self, n: &Node) -> Result<Shape, RecipeError> {
        let (built, lod) = self.pilus_built(n)?;
        let shape = if lod == 0 {
            built.shape
        } else {
            mesh_to_shape(built.lod(lod))
        };
        self.tally.grow(&n.path, 0, shape.triangle_count())?;
        check_extent(&shape, &n.path)?;
        Ok(shape)
    }

    /// Evaluates a `"garment"` node's parametric tailoring options into [`crate::vestis::GarmentParams`].
    pub(super) fn garment_params(&self, n: &Node) -> Result<crate::vestis::GarmentParams, RecipeError> {
        use crate::vestis::{CollarStyle, FabricPreset, GarmentParams, GarmentPreset, SideMode};
        let preset_name = self.str(n, "preset", "");
        let preset = GarmentPreset::parse(preset_name).ok_or_else(|| {
            e(
                &n.at("preset"),
                ErrorCode::UnknownName,
                format!("unknown garment preset '{preset_name}' (known: {})", GarmentPreset::NAMES.join(", ")),
            )
        })?;
        let mut gp = GarmentParams::new(preset);
        gp.color = self.paint.get();
        if let Some(Val::Str(c)) = n.get("color") {
            gp.color = self.style.color(c).ok_or_else(|| e(&n.at("color"), ErrorCode::UnknownName, format!("unknown colour '{c}'")))?;
        }
        if let Some(Val::Str(c)) = n.get("trim_color") {
            let tc = self.style.color(c).ok_or_else(|| e(&n.at("trim_color"), ErrorCode::UnknownName, format!("unknown colour '{c}'")))?;
            gp.trim_color = Some(tc);
        }
        if n.get("ease_m").is_some() {
            let v = self.num(n, "ease_m", f64::from(preset.default_ease_m()))?;
            if !(0.001..=0.12).contains(&v) {
                return Err(e(&n.at("ease_m"), ErrorCode::OutOfRange, "ease_m must be 0.001..=0.12 m").with_numbers(v, 0.12));
            }
            gp.ease_m = Some(v as f32);
        }
        if n.get("thickness_m").is_some() {
            let v = self.num(n, "thickness_m", f64::from(preset.default_thickness_m()))?;
            if !(0.001..=0.05).contains(&v) {
                return Err(e(&n.at("thickness_m"), ErrorCode::OutOfRange, "thickness_m must be 0.001..=0.05 m").with_numbers(v, 0.05));
            }
            gp.thickness_m = Some(v as f32);
        }
        if n.get("hem").is_some() {
            let v = self.num(n, "hem", f64::from(preset.default_hem()))?;
            if !(0.0..=1.0).contains(&v) {
                return Err(e(&n.at("hem"), ErrorCode::OutOfRange, "hem must be 0..=1").with_numbers(v, 1.0));
            }
            gp.hem = Some(v as f32);
        }
        if n.get("sleeve_len").is_some() {
            let v = self.num(n, "sleeve_len", f64::from(preset.default_sleeve_len()))?;
            if !(0.0..=1.0).contains(&v) {
                return Err(e(&n.at("sleeve_len"), ErrorCode::OutOfRange, "sleeve_len must be 0..=1").with_numbers(v, 1.0));
            }
            gp.sleeve_len = Some(v as f32);
        }
        if let Some(Val::Str(c)) = n.get("collar") {
            gp.collar = CollarStyle::parse(c).ok_or_else(|| e(&n.at("collar"), ErrorCode::UnknownName, format!("unknown collar '{c}'")))?;
        }
        if let Some(Val::Str(f)) = n.get("fabric") {
            gp.fabric = Some(FabricPreset::parse(f).ok_or_else(|| e(&n.at("fabric"), ErrorCode::UnknownName, format!("unknown fabric '{f}'")))?);
        }
        if let Some(Val::Str(s)) = n.get("side") {
            gp.side = SideMode::parse(s).ok_or_else(|| e(&n.at("side"), ErrorCode::UnknownName, format!("unknown side '{s}'")))?;
        }
        gp.chains = self.bool(n, "chains", true);
        Ok(gp)
    }

    /// Builds a standalone `"garment"` node (when not anchored to a sibling `"host"` part) and
    /// returns the complete [`crate::vestis::BuiltGarment`].
    pub(super) fn garment_built_standalone(&self, n: &Node) -> Result<crate::vestis::BuiltGarment, RecipeError> {
        let gp = self.garment_params(n)?;
        let built = if gp.preset.is_creature() {
            let plan = if n.get("plan").is_some() || n.get("file").is_some() {
                self.body_plan_data_resolved(n)?
            } else {
                let raw = crate::nervus::planum_data::builtin_plan("wolf")
                    .ok_or_else(|| e(&n.path, ErrorCode::MissingField, "creature garment needs a \"host\", \"file\", or \"plan\""))?;
                crate::nervus::planum_data::BodyPlanData::from_json_str(raw)
                    .map_err(|er| e(&n.path, ErrorCode::Geometry, er.to_string()))?
            };
            let subdiv = self.int(n, "subdiv", 0, 0, 1)?;
            let host = crate::nervus::planum_data::build_body(&plan, Some(subdiv))
                .map_err(|er| e(&n.path, ErrorCode::Geometry, er.to_string()))?;
            crate::vestis::build_creature(&plan, &host, &gp)
                .map_err(|er| e(&n.path, ErrorCode::Geometry, er.to_string()))?
        } else {
            let (body, shaping) = self.figure_body_as(n, crate::homo::SHAPING)?;
            let man = crate::homo::Homo::new(&body, &shaping);
            let style = self.homo_body_style(n, &man)?;
            let subdiv = self.int(n, "subdiv", 0, 0, 1)?;
            let host = crate::homo::forma::build_styled(&man, subdiv, &style)
                .map_err(|er| e(&n.path, ErrorCode::Geometry, er.to_string()))?;
            crate::vestis::build_human(&host, &gp)
                .map_err(|er| e(&n.path, ErrorCode::Geometry, er.to_string()))?
        };
        charge(self.tally, &n.path, (built.shape.triangle_count() as u64).saturating_mul(crate::work::TIER1_SUBDIVIDE))?;
        Ok(built)
    }

    /// Assembles a standalone `"garment"` node into a [`Shape`] (for nested/boolean use).
    pub(super) fn garment_shape(&self, n: &Node) -> Result<Shape, RecipeError> {
        let built = self.garment_built_standalone(n)?;
        self.tally.grow(&n.path, 0, built.shape.triangle_count())?;
        check_extent(&built.shape, &n.path)?;
        Ok(built.shape)
    }

    pub(super) fn sdf_shape(&self, n: &Node) -> Result<Shape, RecipeError> {
        let figure = n.op == "figure";
        let mut body = None;
        let mut person_resolution = None;
        let tree = if figure {
            self.figure_tree(n)?
        } else if n.op == "body" {
            let (tree, plan) = self.body_tree(n)?;
            body = Some(plan);
            tree
        } else if n.op == "homo" {
            let (person, homo, tree, plan) = self.person(n)?;
            // (Outside the range its measures are held over, the answer says so, and which are
            // known to be off: review 3 of the person.)
            if let Some(text) = crate::homo::limits_note(&person) {
                self.tally.note(format!("{}: {text}", n.path));
            }
            person_resolution = Some(i64::from(crate::homo::resolution_for(&person)));
            #[cfg(test)]
            self.tally.homos.borrow_mut().push((n.path.clone(), homo));
            #[cfg(not(test))]
            let _ = homo;
            body = Some(plan);
            tree
        } else {
            let Some(Val::Obj(root)) = n.get("tree") else { return Err(e(&n.at("tree"), ErrorCode::MissingField, "an sdf needs a \"tree\"")) };
            self.sdf_node(root, 0)?
        };
        // A figure's part is meshed as finely as it needs: a finger is a third of a trunk's cell.
        let usual = match crate::figure::Part::parse(self.str(n, "part", if figure { "whole" } else { "" })) {
            Some(part) if figure => part.resolution() as i64,
            _ if person_resolution.is_some() => person_resolution.unwrap_or(super::caro::RESOLUTION),
            _ if body.is_some() => super::caro::RESOLUTION,
            _ => 48,
        };
        let mut res = self.int(n, "resolution", usual, SDF_LEAST_RESOLUTION, sdf::MAX_RESOLUTION as i64)?;
        // (The grid the build's coarse rebuild meshes this shape on: half the chosen LOD0 grid
        // when lowered, or half the stature grid otherwise.)
        let coarse_res = (res / 2).max(4);
        if self.coarse {
            let base = self.tally.coarse_from.borrow().get(&n.path).copied().unwrap_or(res);
            res = (base / 2).max(4);
        }
        let bounds = match n.get("bounds") {
            Some(v) => {
                let rows = self.rows(v, &n.at("bounds"), (3, 3), 2)?;
                if rows.len() != 2 || (0..3).any(|k| rows[1][k] <= rows[0][k]) {
                    return Err(e(&n.at("bounds"), ErrorCode::OutOfRange, "bounds are [[min x, y, z], [max x, y, z]] with max above min"));
                }
                Some(([rows[0][0], rows[0][1], rows[0][2]], [rows[1][0], rows[1][1], rows[1][2]]))
            }
            None => None,
        };
        let room = MAX_MODEL_TRIANGLES.saturating_sub(self.tally.triangles.get()).min(MAX_PART_TRIANGLES);
        let max_work = self.work_left(&n.path, sdf::MAX_WORK)?;
        // A person's grid is chosen by what its body costs, not by its stature alone (review 2 of
        // the person: the tallest heaviest woman, and the median man with the widest join, need
        // more work at the stature's grid than a build may spend). Refused for work, the grid is
        // found from counted work, never from time (review 3 of the person): one mesh on the grid
        // about half as fine (on the steps of [`crate::homo::RESOLUTION_STEP`] down from the
        // first, none under [`crate::homo::LEAST_RESOLUTION`]; the least step if that one too
        // needs more), whose whole work is counted; from it the finest step whose work, grown as
        // the square of the resolution, fits (a person's work is in the samples near its surface:
        // measured, it grows as the 1.8th to 2.2nd power between 48 and 128, so the square is
        // the estimate and one try confirms it); and that step meshed once. If it needs more
        // after all, the half grid's mesh is the one. A resolution the recipe gave is refused
        // from the count, with the step it says fits, meshed no more. Every try but the mesh used
        // is charged to the build's search ([`MAX_PERSON_SEARCH_WORK`]); the mesh used is
        // charged to the build's work as any.
        // The charges after the mesh are reserved with it (FABRICA.md, "The search's charge"):
        // what is known when the grid is chosen, a proved bound where only that is known, the
        // engine's estimate for the coarse rebuild; the build verifies them and, where they were
        // more, tries again on a lower grid ([`super::build_recipe`]).
        let given = n.get("resolution").is_some();
        let person = person_resolution.is_some() && !self.coarse;
        let first = res;
        let least = crate::homo::LEAST_RESOLUTION.min(res);
        let normal_per_vertex = if person {
            // `FieldNormals::shade` runs on LOD0 `homo` vertices (~13.5k work units/position on average).
            13_500
        } else {
            0
        };
        let owed = Owed::of(self.tally, coarse_res, normal_per_vertex);
        // When a recipe contains several un-pinned `homo` parts, divide the remaining build work
        // and triangle room fairly across the remaining people and start at the share-scaled grid
        // step, so multi-person recipes build cleanly at default LODs without one person starving
        // the next. A single-person recipe (`rem_people == 1`) uses the full `max_work` and `room`
        // unchanged.
        let mut rem_people = 1u32;
        if person && !given {
            let done = self.tally.people_auto_done.get();
            rem_people = self.tally.people_auto.get().saturating_sub(done).max(1);
            self.tally.people_auto_done.set(done.saturating_add(1));
        }
        let (budget_work, budget_room) = if rem_people > 1 {
            let owed_before = owed.before();
            let net_left = max_work.saturating_sub(owed_before);
            (owed_before.saturating_add(net_left / u64::from(rem_people)), (room / rem_people as usize).max(1))
        } else {
            (max_work, room)
        };
        let opts_at = |resolution, max_work| sdf::MeshOptions { resolution, bounds, seed: stream_seed(self.seed, &n.path), max_triangles: budget_room, max_work, color: self.paint.get() };
        // (An earlier try of this build that ran past its work lowered this person's grid: it
        // starts there, its meshings counted on.)
        let mut tries_before = 0u32;
        if person && !given {
            if let Some(&(cap, made)) = self.tally.caps.borrow().get(&n.path) {
                res = res.min(cap);
                tries_before = made;
            } else if rem_people > 1 {
                let step = crate::homo::RESOLUTION_STEP;
                let lowest = res - (res - least) / step * step;
                let scaled = (f64::from(res) / f64::from(rem_people).sqrt()) as u32;
                if scaled < res {
                    res = res.saturating_sub((res - scaled).div_ceil(step) * step).max(lowest);
                }
            }
        }
        let (mut tries, mut fits_at, mut estimated) = (1u32, None, false);
        let mut meshed = sdf::mesh(&tree, &opts_at(res, budget_work));
        // What the build charges after a mesh (review 4 of the person, its point 9; review 5,
        // its points 1, 4 and 5): a mesh is used only if its work and those charges fit what is
        // left ([`Owed`]). The coarse rebuild meshes this shape whole on `coarse_res`: where a try
        // here was that mesh, its counts are the rebuild's own.
        let coarse_seen: std::cell::Cell<Option<Counts>> = std::cell::Cell::new(None);
        let counts = |r: &Result<(Shape, sdf::SdfStats), sdf::SdfError>| r.as_ref().ok().map(|(s, st)| Counts { work: st.work, vertices: s.positions.len() as u64, triangles: s.triangle_count() as u64 });
        let note_coarse = |at: u32, r: &Result<(Shape, sdf::SdfStats), sdf::SdfError>| {
            if at == coarse_res {
                if let Some(c) = counts(r) {
                    coarse_seen.set(Some(c));
                }
            }
        };
        let after = |at: u32, r: &Result<(Shape, sdf::SdfStats), sdf::SdfError>| counts(r).map(|c| owed.after(at, c, coarse_seen.get()));
        let short = |at: u32, r: &Result<(Shape, sdf::SdfStats), sdf::SdfError>| matches!((r, after(at, r)), (Ok((_, st)), Some(a)) if st.work.saturating_add(a.total()) > budget_work);
        // (Whether a lower grid was found to fit by the reserve: where none was, the mesh is used
        // as it is and the build's own charges say what it needs.)
        let mut none_fits = false;
        // (Whether the search's own work ran out before a grid was found within the reserve.)
        let mut search_out = false;
        if person {
            note_coarse(res, &meshed);
        }
        if person && res > least {
            let over = |r: &Result<(Shape, sdf::SdfStats), sdf::SdfError>, cap: u64| matches!(r, Err(er) if er.limit && er.max == Some(cap as f64));
            let spent = |r: &Result<(Shape, sdf::SdfStats), sdf::SdfError>, cap: u64| match r {
                Ok((_, st)) => st.work,
                Err(er) => er.measured.map_or(cap, |w| w as u64),
            };
            let search = &self.tally.search_work;
            let charge = |w: u64| search.set(search.get().saturating_add(w));
            let search_left = || MAX_PERSON_SEARCH_WORK.saturating_sub(search.get());
            let step = crate::homo::RESOLUTION_STEP;
            // (The step at or under `x` on the grid `res - k * step`, and never under the least.)
            let lowest = res - (res - least) / step * step;
            let down = |x: u32| if x >= res { res } else { res.saturating_sub((res - x).div_ceil(step) * step).max(lowest) };
            // (A first mesh refused for its triangles is lowered as one refused for its work:
            // a coarser grid has fewer.)
            let crowded = |r: &Result<(Shape, sdf::SdfStats), sdf::SdfError>| matches!(r, Err(er) if er.limit && er.max == Some(budget_room as f64));
            if over(&meshed, budget_work) || short(res, &meshed) || crowded(&meshed) {
                // (A mesh that fits its own work and not the charges after it is charged to the
                // search when another is used, and to the build when it is.)
                let first_kept = meshed.is_ok();
                if !first_kept {
                    charge(spent(&meshed, budget_work));
                }
                let mut probe = down(res / 2);
                let mut counted = None;
                loop {
                    let cap = budget_work.min(search_left());
                    if cap == 0 {
                        search_out = true;
                        break;
                    }
                    let tried = sdf::mesh(&tree, &opts_at(probe, cap));
                    tries += 1;
                    note_coarse(probe, &tried);
                    if !over(&tried, cap) && !short(probe, &tried) {
                        counted = Some((probe, tried, cap));
                        break;
                    }
                    search_out |= over(&tried, cap) && cap < budget_work;
                    charge(spent(&tried, cap));
                    if probe == lowest {
                        break;
                    }
                    probe = lowest;
                }
                match counted {
                    // (Refused for something other than work there: that is the answer.)
                    Some((_, tried @ Err(_), cap)) => {
                        charge(spent(&tried, cap));
                        if !given {
                            if first_kept {
                                charge(spent(&meshed, budget_work));
                            }
                            meshed = tried;
                        }
                    }
                    Some((probe, tried, cap)) => {
                        let w0 = spent(&tried, cap).max(1);
                        let c0 = counts(&tried).unwrap_or_default();
                        let c1 = if first_kept { counts(&meshed) } else { None };
                        let span = dmath::ln_f64(f64::from(res) / f64::from(probe));
                        let power = |a: u64, b: u64| if a > 0 && b > a && span > 0.0 { dmath::ln_f64(b as f64 / a as f64) / span } else { 2.0 };
                        let grow = |x: u64, y: Option<u64>, at: u32| {
                            let p = y.map_or(2.0, |y| power(x, y));
                            (x as f64 * dmath::exp_f64(p * dmath::ln_f64(f64::from(at) / f64::from(probe)))) as u64
                        };
                        let mut est = probe;
                        let mut at = down(res - 1);
                        while at > probe {
                            let c = Counts { work: grow(c0.work, c1.map(|c| c.work), at), vertices: grow(c0.vertices, c1.map(|c| c.vertices), at), triangles: grow(c0.triangles, c1.map(|c| c.triangles), at) };
                            if c.work.saturating_add(owed.after(at, c, coarse_seen.get()).total()) <= budget_work && c.triangles <= budget_room as u64 {
                                est = at;
                                break;
                            }
                            at = down(at - 1);
                        }
                        if given {
                            charge(w0);
                            fits_at = Some(est);
                            estimated = est > probe;
                            // (A given grid whose mesh fits its work and not the charges after it
                            // is refused here, with the grid that fits.)
                            if first_kept {
                                let following = after(res, &meshed).unwrap_or_default();
                                let total = spent(&meshed, budget_work).saturating_add(following.total());
                                meshed = Err(sdf::SdfError { limit: true, message: format!("its mesh and the charges after it ({}) need more than the {budget_work} work units left", following.said(owed)), measured: Some(total as f64), max: Some(budget_work as f64) });
                            }
                        } else {
                            let mut used = (probe, tried);
                            let cap_confirm = budget_work.min(search_left().saturating_sub(w0));
                            if est > probe && cap_confirm > 0 {
                                let confirm = sdf::mesh(&tree, &opts_at(est, cap_confirm));
                                tries += 1;
                                note_coarse(est, &confirm);
                                if confirm.is_ok() && !short(est, &confirm) {
                                    charge(w0);
                                    used = (est, confirm);
                                } else {
                                    charge(spent(&confirm, cap_confirm));
                                }
                            }
                            if first_kept {
                                charge(spent(&meshed, budget_work));
                            }
                            res = used.0;
                            meshed = used.1;
                        }
                    }
                    None => none_fits = true,
                }
            }
        }
        // What the coarse rebuild of a person is estimated to cost, owed by it to the parts after
        // it; and a person whose grid was chosen here within the reserve is one the build may
        // lower if its own charges say the reserve was short.
        // (Every person of the try, with its grid and why the build may not lower it, for the
        // build's refusal: review 6 of the person, its fix 3.)
        let mut why_kept = if given {
            "its resolution given"
        } else if none_fits && search_out {
            "the search's work ran out before a grid fitted its reserve"
        } else if none_fits {
            "no grid down to the least fitted the search's reserve"
        } else {
            "its mesh not within the reserve"
        };
        if let (true, Some(c)) = (person, counts(&meshed)) {
            self.tally.coarse_owed.set(self.tally.coarse_owed.get().saturating_add(owed.after(res, c, coarse_seen.get()).coarse));
            self.tally.homo_vertices.set(self.tally.homo_vertices.get().saturating_add(c.vertices));
            if !given && !none_fits && !short(res, &meshed) {
                let step = crate::homo::RESOLUTION_STEP;
                self.tally.chosen.borrow_mut().push(Chosen { path: n.path.clone(), resolution: res, lowest: res - (res - least) / step * step, meshings: tries_before + tries });
                why_kept = "";
            }
        }
        if person {
            self.tally.people.borrow_mut().push((n.path.clone(), res, why_kept));
            self.tally.chosen_res.borrow_mut().insert(n.path.clone(), res);
        }
        let (mut shape, st) = meshed.map_err(|er| {
            let mut message = if body.is_some() { format!("the body: {}", er.message) } else { er.message };
            let mut reasons = crate::error::Reasons::NONE;
            if person_resolution.is_some() && er.limit && er.max == Some(budget_work as f64) {
                self.tally.refused_for_work.set(true);
                // (Where no grid fitted the reserve, that is the reserve's reading, an estimate of
                // what the build charges after the mesh, and not a finding that no build fits:
                // review 6 of the person, its fix 1.)
                message += &match fits_at {
                    Some(r) if estimated => format!("; resolution {r} should fit (on steps of {} down from this one), estimated from the work counted on a coarser grid, which grows about as the square of the resolution", crate::homo::RESOLUTION_STEP),
                    Some(r) => format!("; resolution {r} fits (on steps of {} down from this one)", crate::homo::RESOLUTION_STEP),
                    None if search_out => format!("; the people's search ran out of work before a resolution down to {} was found to fit its reserve", crate::homo::LEAST_RESOLUTION),
                    None => format!("; no resolution down to {} fits the search's reserve (its estimate of what the build charges after the mesh, which can be more than the build charges: it does not show that no build fits)", crate::homo::LEAST_RESOLUTION),
                };
                reasons = reasons.with(match fits_at {
                    Some(_) => crate::error::Reasons::PERSON_WORK,
                    None if search_out => crate::error::Reasons::PERSON_SEARCH_SPENT,
                    None => crate::error::Reasons::PERSON_RESERVE,
                });
                message += &format!("; it had {max_work} of the build's {MAX_BUILD_WORK} work units ({} spent by the parts before it, which owe about {} more after their meshes)", MAX_BUILD_WORK.saturating_sub(max_work), owed.before());
            }
            let mut out = e(&n.path, if er.limit { ErrorCode::Limit } else { ErrorCode::Geometry }, message);
            out.measured = er.measured;
            out.limit = er.max;
            out.reasons = reasons;
            out
        })?;
        self.spend(st.work);
        self.tally.procedural.set(true);
        self.tally.grow(&n.path, 0, shape.triangle_count())?;
        // What it is built of: its primitives' own outlines (a figure's are a body's limbs and
        // trunk, read the same way), each weighed by the surface its triangles have in the
        // finished model. Which primitive made each triangle is asked within a limit of its own
        // for the whole build, never the build's: what is past it is no record's.
        // A sculpt is round where its tree is: its surface is cut into cells, and round each
        // primitive's tightest curve a cell turns the surface by the cell over the radius. Each
        // primitive with something round speaks for its own triangles (a cutter's, and a
        // primitive a difference takes away, for the walls they leave).
        let what = if figure { "figure" } else if body.is_some() { "body" } else { "sdf" };
        // (Its mesh was checked against the room left when it was made: the model's triangles
        // before it are what is counted now less its own.)
        let total_before = (self.tally.triangles.get().saturating_sub(shape.triangle_count())) as u64;
        let rounds: Vec<Option<crate::facet::Note>> = sdf::round_radii(&tree)
            .into_iter()
            .enumerate()
            .map(|(i, r)| {
                r.map(|radius| crate::facet::Note {
                    what,
                    count: "resolution",
                    count_value: res,
                    turn_deg: 2.0 * dmath::asin_f64((f64::from(st.cell) / (2.0 * f64::from(radius))).min(1.0)).to_degrees(),
                    radius: f64::from(radius),
                    ring: None,
                    primitive: Some(i),
                    least: SDF_LEAST_RESOLUTION as u32,
                    most: sdf::MAX_RESOLUTION,
                    grows: crate::facet::Grows::Square,
                    alone: None,
                    total_before,
                })
            })
            .collect();
        let mut asked = None;
        let cutting = self.tally.cutting.get() > 0;
        if !self.coarse && (!cutting || rounds.iter().any(Option::is_some)) {
            let a = self.tally.ask_owners(&tree, stream_seed(self.seed, &n.path), &shape);
            let views = if cutting { Vec::new() } else { crate::made::of_sculpt(&tree) };
            self.tally.made_sculpt(&n.path, what, views, rounds, &a.of, &mut shape);
            // (Its own meshing goes with its resolution: its round primitives are charged it.)
            self.tally.worked(&shape.owners, st.work);
            asked = Some((a.asked, a.work, a.of.iter().filter(|&&o| o == crate::shape::NO_OWNER).count()));
        }
        let mut j = vec![
            ("op", Json::from(n.op.as_str())),
            ("resolution", Json::from(res)),
            ("grid", Json::arr(st.dims.map(Json::from))),
            ("cell_m", Json::Num(dmath::round_f64(st.cell as f64 * 1e4) / 1e4)),
            ("samples_evaluated", Json::from(st.samples_evaluated)),
            ("blocks_skipped", Json::from(st.blocks_skipped)),
            ("work", Json::from(st.work)),
            ("triangles", Json::from(shape.triangle_count())),
        ];
        // (A person: how many meshings found its grid, the grid first tried where it was
        // lowered, and the work the build's search for grids has spent: review 3 of the person.)
        if person_resolution.is_some() {
            j.push(("meshings", Json::from(tries_before + tries)));
            if res != first {
                j.push(("resolution_from", Json::from(first)));
            }
            j.push(("search_work", Json::from(self.tally.search_work.get())));
            // (The build was tried again on a lower grid after its own charges ran past its work.)
            if self.tally.attempt.get() > 1 {
                j.push(("builds", Json::from(self.tally.attempt.get())));
            }
        }
        // (Which primitive made its triangles: how many were asked, at what work of the
        // build's own limit for it, and how many were left unanswered, no record's.)
        if let Some((count, work, unanswered)) = asked {
            j.push(("owners_asked", Json::from(count)));
            j.push(("owners_work", Json::from(work)));
            j.push(("owners_unanswered", Json::from(unanswered)));
        }
        // Where a part is thinner than a cell ([`sdf::SdfStats::thin_cells`]): said with where,
        // and in the model's notes. The mesh is a surface there, and a coarse one.
        if let Some((lo, hi)) = st.thin_at {
            let at = |v: [f32; 3]| Json::arr(v.map(|x| Json::Num(dmath::round_f64(f64::from(x) * 1e4) / 1e4)));
            j.push(("thin_cells", Json::from(st.thin_cells)));
            j.push(("thin_at", Json::arr([at(lo), at(hi)])));
            if !self.coarse {
                self.tally.note(format!(
                    "{}: {} cells between {:?} and {:?} (in the sculpt's own frame, before any operation on it or its part) hold something thinner than a cell ({:.4} m): each of its sides has vertices of its own, so the mesh is a closed surface there, but it is drawn by the cells' vertices alone (no finer than a cell); raise \"resolution\" or thicken it",
                    n.path, st.thin_cells, lo, hi, st.cell
                ));
            }
        }
        // (None, by construction: said if a fault ever made one.)
        if st.tangled_edges > 0 {
            j.push(("tangled_edges", Json::from(st.tangled_edges)));
            self.tally.note(format!("{}: {} edges of the sculpt's mesh are shared by other than two triangles: a fault of the mesher, not of the recipe", n.path, st.tangled_edges));
        }
        // A body's named places, kept through its meshing (in the shape's own frame, before
        // any operation on its part), and how it was joined.
        if let Some(plan) = &body {
            j.push(("bones", Json::from(plan.bones.len())));
            j.push(("parts", Json::from(plan.flesh.parts())));
            j.push(("seams", Json::from(plan.flesh.seams())));
            j.push(("anchors", Json::arr(super::caro::body_anchors(plan).iter().map(super::caro::anchor_json))));
        }
        self.stat(&n.path, Json::obj(j));
        check_extent(&shape, &n.path)?;
        Ok(shape)
    }
}

// ---------------------------------------------------------------------------------------------
// Generators

/// A generator part being built.
pub(super) struct Gen<'c, 'p> {
    pub ctx: &'c Ctx<'c>,
    pub part: &'c PartDef,
    pub params: &'c BuildParams<'p>,
    pub stack: &'c mut Vec<String>,
    pub tally: &'c Tally,
    pub coarse: bool,
    pub seed: u64,
    pub smooth: f32,
    /// Terrains built so far: part name, terrain, and whether the part's ops reshape it.
    pub terrains: &'c mut Vec<(String, Arc<Terrain>, bool)>,
    /// Scatters placed so far: part name and each placement's x, z (for a later `clear_of`).
    pub scattered: &'c mut Vec<(String, Vec<V2>)>,
    /// The recipe's name and texture graphs (terrain layers name them).
    pub recipe_name: &'c str,
    pub textures: &'c [(String, TexSource)],
}

impl Gen<'_, '_> {
    fn material_color(&self, material: &str) -> Rgba {
        self.params.style.materials.get(material).map_or([1.0; 4], |m| m.color)
    }

    fn piece(&self, mut shape: Shape, material: &str, colour: Option<Rgba>) -> BuiltPart {
        if let Some(c) = colour {
            shape.set_color(c);
        }
        BuiltPart { shape, material: material.to_string(), smooth_angle: self.smooth, lod_detail: 1.0, bones: Vec::new(), blend: None, uv_scale: None, tri_uvs: None, tri_loops: None, pending_atlas: None, weld: Default::default(), field: None, homo_skin: None, analytic_skin: None, analytic_attrs: None, is_human_facs_body: false }
    }

    pub(super) fn run(&mut self, n: &Node) -> Result<Vec<BuiltPart>, RecipeError> {
        match n.op.as_str() {
            "building" => self.building(n),
            "terrain" => self.terrain(n),
            "scatter" => self.scatter(n),
            "tree" => self.tree(n),
            other => Err(e(&n.path, ErrorCode::UnknownOp, format!("unknown generator '{other}'"))),
        }
    }

    fn building(&mut self, n: &Node) -> Result<Vec<BuiltPart>, RecipeError> {
        let c = self.ctx;
        let plan = c.outline(n.get("plan").expect("required"), &n.at("plan"), building::MAX_PLAN_POINTS, 1)?;
        let opt_pair = |name: &str| -> Result<Option<(f32, f32)>, RecipeError> {
            match n.get(name) {
                None => Ok(None),
                Some(_) => {
                    let v = c.vec2(n, name, [0.0, 0.0])?;
                    if !(v[0] > 0.0 && v[0] <= 10.0 && v[1].abs() <= 5.0) {
                        return Err(e(&n.at(name), ErrorCode::OutOfRange, format!("{name} is [height 0..10 m, how far it stands out ±5 m]")));
                    }
                    Ok(Some((v[0], v[1])))
                }
            }
        };
        let floors = c.int(n, "floors", 1, 1, building::MAX_FLOORS as i64)?;
        let floor_height = c.ranged(n, "floor_height", 3.0, 1.0, 20.0)?;
        let windows = match c.sub(n, "windows") {
            Some(w) if c.enabled(w)? => {
                let fl = c.vec2(w, "floors", [0.0, (floors - 1) as f32])?;
                let width = c.ranged(w, "width", 1.0, 0.1, 20.0)?;
                Some(building::Windows {
                    width,
                    height: c.ranged(w, "height", 1.4, 0.1, 20.0)?,
                    sill: c.ranged(w, "sill", 0.9, 0.0, 20.0)?,
                    spacing: c.ranged(w, "spacing", (width * 2.4) as f64, 0.1, 100.0)?,
                    margin: c.ranged(w, "margin", 0.6, 0.0, 50.0)?,
                    depth: c.ranged(w, "depth", 0.25, 0.01, 3.0)?,
                    arch: c.bool(w, "arch", false),
                    trim: c.ranged(w, "trim", 0.0, 0.0, 1.0)?,
                    glass: c.bool(w, "glass", false),
                    floors: (fl[0].max(0.0) as u32, fl[1].max(0.0) as u32),
                })
            }
            _ => None,
        };
        let mut doors = Vec::new();
        for d in c.subs(n, "doors") {
            if !c.enabled(d)? {
                continue;
            }
            doors.push(building::Door {
                side: c.int(d, "side", 0, 0, 63)? as usize,
                at: c.ranged(d, "at", 0.5, 0.0, 1.0)?,
                width: c.ranged(d, "width", 1.1, 0.2, 20.0)?,
                height: c.ranged(d, "height", 2.2, 0.5, 20.0)?,
                arch: c.bool(d, "arch", false),
            });
        }
        let roof = match c.sub(n, "roof") {
            Some(r) => building::Roof {
                kind: match c.str(r, "kind", "flat") {
                    "none" => RoofKind::None,
                    "gable" => RoofKind::Gable,
                    "hip" => RoofKind::Hip,
                    "shed" => RoofKind::Shed,
                    "pyramid" => RoofKind::Pyramid,
                    _ => RoofKind::Flat,
                },
                pitch_deg: c.ranged(r, "pitch", 35.0, 0.0, 75.0)?,
                overhang: c.ranged(r, "overhang", 0.3, 0.0, 3.0)?,
                thickness: c.ranged(r, "thickness", 0.2, 0.0, 5.0)?,
                parapet: c.ranged(r, "parapet", 0.0, 0.0, 5.0)?,
            },
            None => building::Roof { kind: RoofKind::Flat, pitch_deg: 0.0, overhang: 0.0, thickness: 0.2, parapet: 0.0 },
        };
        let spec = BuildingSpec {
            plan,
            floors,
            floor_height,
            wall: c.ranged(n, "wall", 0.4, 0.05, 3.0)?,
            hollow: c.bool(n, "hollow", false),
            plinth: opt_pair("plinth")?,
            band: opt_pair("band")?,
            cornice: opt_pair("cornice")?,
            windows,
            doors,
            roof,
            ruin: c.ranged(n, "ruin", 0.0, 0.0, 1.0)?,
            bevel: c.ranged(n, "bevel", 0.0, 0.0, 1.0)?,
            seed: self.seed,
        };
        let mut budget = csg::Budget { max_work: c.work_left(&n.path, csg::MAX_WORK)?, ..csg::Budget::default() };
        let built = spec.build(&mut budget);
        c.spend(budget.work);
        let (pieces, st) = built.map_err(|er| {
            let mut out = e(&n.at(er.field), if er.limit { ErrorCode::Limit } else { ErrorCode::Geometry }, er.message);
            out.measured = er.measured;
            out.limit = er.max;
            out
        })?;
        let roles = c.sub(n, "materials");
        let base = self.part.material.clone();
        let mat_of = |role: Role| -> Result<String, RecipeError> {
            if let Some(Val::Str(m)) = roles.and_then(|r| r.get(role.name())) {
                return Ok(m.clone());
            }
            base.clone().or_else(|| match roles.and_then(|r| r.get("walls")) {
                Some(Val::Str(m)) => Some(m.clone()),
                _ => None,
            }).ok_or_else(|| e(&n.at("materials"), ErrorCode::MissingField, format!("no material for the building's {} (give the part a material or materials.{})", role.name(), role.name())))
        };
        // One piece per role (the role's shapes merged).
        let mut by_role: std::collections::BTreeMap<Role, Shape> = std::collections::BTreeMap::new();
        for (role, s) in pieces {
            by_role.entry(role).or_default().merge(&s);
        }
        let mut out = Vec::new();
        for (role, s) in by_role {
            self.tally.grow(&n.path, 0, s.triangle_count())?;
            let m = mat_of(role)?;
            let colour = match (role, &self.part.color) {
                (Role::Walls, Some(col)) => self.params.style.color(col),
                _ => Some(self.material_color(&m)),
            };
            out.push(self.piece(s, &m, colour));
        }
        let tris: usize = out.iter().map(|p| p.shape.triangle_count()).sum();
        c.stat(&n.path, Json::obj([("op", Json::from("building")), ("windows", Json::from(st.windows)), ("doors", Json::from(st.doors)), ("work", Json::from(st.csg_work)), ("triangles", Json::from(tris))]));
        Ok(out)
    }

    fn terrain(&mut self, n: &Node) -> Result<Vec<BuiltPart>, RecipeError> {
        let c = self.ctx;
        let size = c.vec2(n, "size", [10.0, 10.0])?;
        let samples = c.vec2(n, "samples", [33.0, 33.0])?;
        if samples.iter().any(|s| !(*s >= 2.0 && *s <= terrain::MAX_SIDE as f32 && dmath::fract(*s) == 0.0)) {
            return Err(e(&n.at("samples"), ErrorCode::Limit, format!("samples per side are whole numbers 2..{}", terrain::MAX_SIDE)).with_numbers(samples[0].max(samples[1]) as f64, terrain::MAX_SIDE as f64));
        }
        let mut layers = Vec::new();
        for l in c.subs(n, "layers") {
            layers.push(terrain::NoiseLayer {
                kind: match c.str(l, "kind", "fbm") {
                    "ridged" => terrain::NoiseKind::Ridged,
                    "billow" => terrain::NoiseKind::Billow,
                    _ => terrain::NoiseKind::Fbm,
                },
                scale: c.ranged(l, "scale", 10.0, 0.01, 1e4)?,
                octaves: c.int(l, "octaves", 4, 1, 10)?,
                amplitude: c.ranged(l, "amplitude", 1.0, -1e4, 1e4)?,
            });
        }
        let mut pads = Vec::new();
        for p in c.subs(n, "pads") {
            pads.push(terrain::Pad { at: c.vec2(p, "at", [0.0, 0.0])?, radius: c.ranged(p, "radius", 1.0, 0.0, 1e4)?, height: c.ranged(p, "height", 0.0, -1e4, 1e4)?, blend: c.ranged(p, "blend", 1.0, 0.0, 1e4)? });
        }
        let hydraulic = match c.sub(n, "erosion") {
            Some(h) => Some(terrain::Hydraulic { droplets: c.int(h, "droplets", 10_000, 0, terrain::MAX_DROPLETS as i64)?, strength: c.ranged(h, "strength", 0.5, 0.0, 1.0)?, steps: c.int(h, "steps", 32, 1, 256)? }),
            _ => None,
        };
        let thermal = match c.sub(n, "thermal") {
            Some(t) => Some(terrain::Thermal { iterations: c.int(t, "iterations", 10, 0, terrain::MAX_THERMAL as i64)?, talus_deg: c.ranged(t, "talus", 35.0, 1.0, 89.0)? }),
            _ => None,
        };
        let mut splat = Vec::new();
        for sp in c.subs(n, "splat") {
            splat.push(terrain::SplatLayer {
                name: c.str(sp, "name", "layer").to_string(),
                color: c.color(sp, "color"),
                slope: c.vec2(sp, "slope", [0.0, 90.0])?,
                height: c.vec2(sp, "height", [-1e4, 1e4])?,
                soft: c.ranged(sp, "soft", 2.0, 0.0, 1e4)?,
                noise: c.ranged(sp, "noise", 0.0, 0.0, 1.0)?,
                noise_scale: c.ranged(sp, "noise_scale", 5.0, 0.01, 1e4)?,
            });
        }
        let terrace = c.vec2(n, "terrace", [0.0, 0.0])?;
        let edit_nodes = c.subs(n, "edits");
        if edit_nodes.len() > terrain::MAX_EDITS {
            return Err(e(&n.at("edits"), ErrorCode::Limit, format!("{} strokes; at most {}", edit_nodes.len(), terrain::MAX_EDITS)).with_numbers(edit_nodes.len() as f64, terrain::MAX_EDITS as f64));
        }
        let mut edits = Vec::with_capacity(edit_nodes.len());
        for ed in &edit_nodes {
            let op = terrain::EditOp::parse(c.str(ed, "op", "raise")).unwrap_or(terrain::EditOp::Raise);
            edits.push(terrain::Edit {
                op,
                at: c.vec2(ed, "at", [0.0, 0.0])?,
                radius: c.ranged(ed, "radius", 1.0, 0.01, 1e4)?,
                amount: c.ranged(ed, "amount", if matches!(op, terrain::EditOp::Raise | terrain::EditOp::Lower) { 0.5 } else { 1.0 }, -1e3, 1e3)?,
                height: c.ranged(ed, "height", 0.0, -1e4, 1e4)?,
                layer: c.int(ed, "layer", 0, 0, terrain::MAX_SPLAT as i64 - 1)?,
            });
        }
        let shaper = match c.sub(n, "shaper") {
            Some(sh) => Some(match c.str(sh, "kind", "dune") {
                "river_carve" => terrain::LandformShaper::RiverCarve {
                    width: c.ranged(sh, "width", 6.0, 0.2, 1e3)?,
                    depth: c.ranged(sh, "depth", 6.0, 0.1, 1e3)?,
                    drop: c.ranged(sh, "drop", 5.0, 0.0, 1e3)?,
                    concavity: c.ranged(sh, "concavity", 0.45, 0.0, 4.0)?,
                    wavelength: c.ranged(sh, "wavelength", 50.0, 1.0, 1e4)?,
                    amplitude: c.ranged(sh, "amplitude", 8.0, 0.0, 1e3)?,
                    valley_width: c.ranged(sh, "valley_width", 16.0, 0.5, 1e3)?,
                    bank_power: c.ranged(sh, "bank_power", 1.5, 0.5, 4.0)?,
                },
                "volcanic_cone" => terrain::LandformShaper::VolcanicCone {
                    height: c.ranged(sh, "height", 20.0, 0.5, 5e3)?,
                    flank_deg: c.ranged(sh, "flank", 30.0, 10.0, 45.0)?,
                    crater_radius: c.ranged(sh, "crater_radius", 6.0, 0.2, 1e3)?,
                    crater_depth: c.ranged(sh, "crater_depth", 4.0, 0.0, 1e3)?,
                    center: c.vec2(sh, "center", [0.0, 0.0])?,
                },
                "cliff_strata" => terrain::LandformShaper::CliffStrata {
                    height: c.ranged(sh, "height", 16.0, 0.5, 5e3)?,
                    cliff_deg: c.ranged(sh, "cliff", 72.0, 40.0, 88.0)?,
                    strata_count: c.int(sh, "strata", 5, 1, 16)?,
                    ledge_width: c.ranged(sh, "ledge", 1.5, 0.0, 100.0)?,
                    talus_deg: c.ranged(sh, "talus", 36.0, 15.0, 50.0)?,
                    azimuth_deg: c.ranged(sh, "azimuth", 0.0, -360.0, 360.0)?,
                },
                _ => terrain::LandformShaper::Dune {
                    height: c.ranged(sh, "height", 8.0, 0.2, 500.0)?,
                    windward_deg: c.ranged(sh, "windward", 12.0, 2.0, 30.0)?,
                    slipface_deg: c.ranged(sh, "slipface", 33.0, 15.0, 45.0)?,
                    azimuth_deg: c.ranged(sh, "azimuth", 0.0, -360.0, 360.0)?,
                    crescent: c.ranged(sh, "crescent", 0.0, -1e3, 1e3)?,
                },
            }),
            None => None,
        };
        let spec = TerrainSpec {
            size,
            samples: [samples[0] as u32, samples[1] as u32],
            base: c.ranged(n, "base", 0.0, -1e4, 1e4)?,
            seed: self.seed,
            layers,
            warp: c.ranged(n, "warp", 0.0, 0.0, 1e4)?,
            island: c.ranged(n, "island", 0.0, 0.0, 1.0)?,
            terrace: (terrace[0].max(0.0), terrace[1].clamp(0.0, 1.0)),
            pads,
            hydraulic,
            thermal,
            splat,
            offset: c.vec2(n, "offset", [0.0, 0.0])?,
            edge_lock: c.int(n, "edge_lock", 0, 0, terrain::MAX_EDGE_LOCK as i64)?,
            edits,
            shaper,
        };
        let mut t = spec.build(c.work_left(&n.path, terrain::MAX_WORK)?).map_err(|er| {
            let mut out = e(&n.at(er.field), if er.limit { ErrorCode::Limit } else { ErrorCode::OutOfRange }, er.message);
            out.measured = er.measured;
            out.limit = er.max;
            out
        })?;
        c.spend(t.work);
        let render = c.str(n, "render", "mesh") == "terrain";
        if render {
            // Each layer's material; a texture names one of the recipe's graphs (baked with the
            // build under the key `terrain+<graph>`).
            let mut layers = Vec::new();
            for (k, sp) in c.subs(n, "splat").iter().enumerate() {
                let texture = match sp.get("texture") {
                    Some(Val::Str(name)) => {
                        let key = match self.textures.iter().find(|(tn, _)| tn == name).map(|(_, s)| s) {
                            Some(TexSource::Library(lib)) => format!("lib:{lib}"),
                            Some(TexSource::Inline(_)) => format!("{}/{name}", self.recipe_name),
                            None => {
                                let known: Vec<&str> = self.textures.iter().map(|(tn, _)| tn.as_str()).collect();
                                return Err(e(&format!("{}.splat[{k}].texture", n.path), ErrorCode::UnknownName, format!("no texture '{name}' in the recipe's \"textures\" (has: {})", known.join(", "))));
                            }
                        };
                        Some(format!("terrain+{key}"))
                    }
                    _ => None,
                };
                layers.push(terrain::RenderLayer {
                    texture,
                    uv_scale: c.ranged(sp, "uv_scale", 4.0, 0.01, 1000.0)?,
                    roughness: c.ranged(sp, "roughness", 0.9, 0.0, 1.0)?,
                    specular: c.ranged(sp, "specular", 0.05, 0.0, 1.0)?,
                    triplanar_deg: c.ranged(sp, "triplanar", 35.0, 0.0, 90.0)?,
                    normal_strength: c.ranged(sp, "normal_strength", 1.0, 0.0, 4.0)?,
                });
            }
            if layers.is_empty() {
                layers.push(terrain::RenderLayer::default());
            }
            t.render = Some(terrain::TerrainRender { layers, skirt: c.ranged(n, "skirt", 0.5, 0.0, 100.0)?, grain: c.ranged(n, "grain", 0.35, 0.0, 1.0)? });
        }
        // Drawn by the terrain renderer, the mesh is only its stand-in (before the textures
        // land, the asset studio, HLOD): every 4th sample unless the recipe says otherwise.
        let mut step = c.int(n, "mesh_step", if render { 4 } else { 1 }, 1, 64)? as usize;
        if self.coarse {
            step *= 2;
        }
        let depth = c.ranged(n, "depth", 0.0, 0.0, 1e4)?;
        let cols = t.columns.div_ceil(step) + 1;
        let rows = t.rows.div_ceil(step) + 1;
        self.tally.grow(&n.path, 0, 2 * cols * rows + if depth > 0.0 { 10 * (cols + rows) } else { 0 })?;
        let mesh = t.mesh(step, depth);
        self.tally.settle(2 * cols * rows + if depth > 0.0 { 10 * (cols + rows) } else { 0 }, mesh.triangle_count());
        let colour = if t.splat_names.is_empty() { Some(self.part.color.as_deref().and_then(|cn| self.params.style.color(cn)).unwrap_or_else(|| self.material_color(self.part.material.as_deref().unwrap_or("")))) } else { None };
        c.stat(
            &n.path,
            Json::obj([
                ("op", Json::from("terrain")),
                ("samples", Json::arr([Json::from(t.columns), Json::from(t.rows)])),
                ("cell_m", Json::arr(t.cell.map(|v| Json::Num(v as f64)))),
                ("height_range", Json::arr([Json::Num(t.heights.iter().fold(f32::MAX, |m, h| m.min(*h)) as f64), Json::Num(t.heights.iter().fold(f32::MIN, |m, h| m.max(*h)) as f64)])),
                ("splat", Json::arr(t.splat_names.iter().map(|s| Json::from(s.as_str())))),
                ("work", Json::from(t.work)),
                ("triangles", Json::from(mesh.triangle_count())),
            ]),
        );
        let material = self.part.material.clone().unwrap_or_default();
        let piece = self.piece(mesh, &material, colour);
        // Ops that only colour leave the terrain where scatters and colliders sample it.
        let moved = self.part.ops.iter().any(|o| !COLOUR_OPS.contains(&o.op.as_str()));
        self.terrains.push((self.part.name.clone(), Arc::new(t), moved));
        Ok(vec![piece])
    }

    fn scatter(&mut self, n: &Node) -> Result<Vec<BuiltPart>, RecipeError> {
        let c = self.ctx;
        let area = scatter::Area::Polygon(c.outline(n.get("area").expect("required"), &n.at("area"), 1024, 1)?);
        let pair = |name: &str| -> Result<Option<V2>, RecipeError> { if n.get(name).is_some() { Ok(Some(c.vec2(n, name, [0.0, 0.0])?)) } else { Ok(None) } };
        let items = c.subs(n, "items");
        if items.is_empty() || items.len() > MAX_ITEMS {
            return Err(e(&n.at("items"), ErrorCode::Limit, format!("a scatter needs 1..{MAX_ITEMS} items")).with_numbers(items.len() as f64, MAX_ITEMS as f64));
        }
        let mut weights = Vec::new();
        for it in &items {
            if [it.get("shape"), it.get("include"), it.get("kind")].iter().filter(|x| x.is_some()).count() != 1 {
                return Err(e(&it.path, ErrorCode::MissingField, "an item needs exactly one of \"shape\", \"include\" or \"kind\" (a kind of the library of sample assets: each variant another specimen)"));
            }
            if it.get("kind").is_some() && it.get("params").is_some() {
                return Err(e(&it.at("params"), ErrorCode::UnknownField, "a kind item takes no \"params\": each variant's seed draws the kind's numbers (change them in the kind's file)"));
            }
            weights.push(c.ranged(it, "weight", 1.0, 0.0, 1e4)?);
        }
        let mut avoid: Vec<[f32; 3]> = match n.get("avoid") {
            Some(v) => c.rows(v, &n.at("avoid"), (3, 3), scatter::MAX_AVOID)?.into_iter().map(|r| [r[0], r[1], r[2]]).collect(),
            None => Vec::new(),
        };
        // Keep clear of an earlier scatter's placements (rocks between the graves, not on them).
        if let Some(cl) = c.sub(n, "clear_of") {
            let Some(Val::Str(name)) = cl.get("part") else { unreachable!("required") };
            let radius = c.ranged(cl, "radius", 0.5, 0.0, 100.0)?;
            let (_, at) = self.scattered.iter().find(|(p, _)| p == name).ok_or_else(|| {
                e(&cl.at("part"), ErrorCode::UnknownName, format!("no earlier scatter part named '{name}' (scatters: {})", self.scattered.iter().map(|(p, _)| p.as_str()).collect::<Vec<_>>().join(", ")))
            })?;
            let total = avoid.len() + at.len();
            if total > scatter::MAX_AVOID {
                return Err(e(&cl.path, ErrorCode::Limit, format!("{total} avoid circles with '{name}''s placements; at most {}", scatter::MAX_AVOID)).with_numbers(total as f64, scatter::MAX_AVOID as f64));
            }
            avoid.extend(at.iter().map(|q| [q[0], q[1], radius]));
        }
        let spec = ScatterSpec {
            area,
            offset: [0.0, 0.0],
            min_distance: c.ranged(n, "min_distance", 1.0, 0.01, 1e4)?,
            max_count: c.int(n, "count", 256, 0, scatter::MAX_POINTS as i64)?,
            seed: self.seed,
            attempts: c.int(n, "attempts", 30, 1, scatter::MAX_ATTEMPTS as i64)?,
            slope: pair("slope")?,
            height: pair("height")?,
            mask: match c.sub(n, "mask") {
                Some(m) => Some(scatter::Mask { scale: c.ranged(m, "scale", 5.0, 0.01, 1e4)?, threshold: c.ranged(m, "threshold", 0.5, 0.0, 1.0)?, octaves: c.int(m, "octaves", 3, 1, 8)? }),
                None => None,
            },
            splat: match c.sub(n, "splat") {
                Some(s) => Some((c.int(s, "layer", 0, 0, 3)? as usize, c.ranged(s, "least", 0.5, 0.0, 1.0)?)),
                None => None,
            },
            avoid,
            weights,
            scale: c.vec2(n, "scale", [1.0, 1.0])?,
            yaw: c.vec2(n, "yaw", [0.0, 360.0])?,
            tilt: c.ranged(n, "tilt", 0.0, 0.0, 90.0)?,
            align: c.ranged(n, "align", 0.0, 0.0, 1.0)?,
            sink: c.ranged(n, "sink", 0.0, -100.0, 100.0)?,
        };
        let ground: Option<Arc<Terrain>> = match n.get("on") {
            Some(Val::Str(name)) => {
                let (_, t, moved) = self
                    .terrains
                    .iter()
                    .find(|(p, _, _)| p == name)
                    .ok_or_else(|| e(&n.at("on"), ErrorCode::UnknownName, format!("no earlier terrain part named '{name}' (terrains: {})", self.terrains.iter().map(|(p, _, _)| p.as_str()).collect::<Vec<_>>().join(", "))))?;
                if *moved {
                    return Err(e(&n.at("on"), ErrorCode::Geometry, format!("terrain part '{name}' has ops that move or reshape it: scatter samples the generator's own heights, so put the ops on a part that includes both, or use colour ops only")));
                }
                Some(Arc::clone(t))
            }
            _ => None,
        };
        let ground_fn = |x: f32, z: f32| -> Option<scatter::Ground> {
            match &ground {
                None => scatter::flat(x, z),
                Some(t) => Some(scatter::Ground { height: t.height_at(x, z)?, normal: t.normal_at(x, z)?, splat: t.splat_at(x, z) }),
            }
        };
        let (places, st) = scatter::scatter(&spec, &ground_fn, c.work_left(&n.path, scatter::MAX_WORK)?).map_err(|er| e(&n.at(er.field), if er.limit { ErrorCode::Limit } else { ErrorCode::OutOfRange }, er.message))?;
        c.spend(st.work);
        self.scattered.push((self.part.name.clone(), places.iter().map(|p| [p.position[0], p.position[2]]).collect()));
        // Each item's variants, built once. (Their copies keep what each triangle was made as:
        // an item is recorded by what was placed of it.)
        let mut built: Vec<Vec<Vec<BuiltPart>>> = Vec::new();
        for (ii, it) in items.iter().enumerate() {
            let most = if it.get("kind").is_some() { MAX_KIND_VARIANTS } else { MAX_VARIANTS };
            let variants = c.int(it, "variants", 1, 1, most as i64)?;
            let mut vs = Vec::new();
            for v in 0..variants {
                let vseed = stream_seed(self.seed, &format!("item{ii}/variant{v}"));
                let pieces = if let Some(Val::Obj(sn)) = it.get("shape") {
                    let material = match it.get("material") {
                        Some(Val::Str(m)) => m.clone(),
                        _ => self.part.material.clone().unwrap_or_default(),
                    };
                    let colour = if it.get("color").is_some() { c.color(it, "color") } else { self.material_color(&material) };
                    c.paint.set(colour);
                    let s = c.shape_and_ops(sn, vseed)?;
                    vec![self.piece(s, &material, None)]
                } else if let Some(Val::Str(kind)) = it.get("kind") {
                    // One specimen of the kind at this variant's seed, written as a recipe by the
                    // engine and built as an included recipe is.
                    let path = it.at("kind");
                    let asset = format!("{kind}.kind");
                    let specimens = self.params.specimens.ok_or_else(|| e(&path, ErrorCode::UnknownAsset, format!("'{kind}' is a kind of the library of sample assets: only the engine builds kinds (this build was given none)")))?;
                    // (A recipe's seed is at most 2^53: the variant's seed folded into it.)
                    let kseed = vseed & ((1u64 << 53) - 1);
                    let text = specimens.specimen(kind, kseed, self.params.style).map_err(|er| RecipeError { path: format!("{path}({asset}).{}", er.path), ..er })?;
                    build_included(&asset, &text, &[], kseed, self.params, self.stack, self.tally, self.coarse, &path, self.ctx.cache)?
                } else {
                    let Some(Val::Str(asset)) = it.get("include") else { unreachable!("checked") };
                    let mut vals: Vec<(String, f64)> = Vec::new();
                    if let Some(Val::Obj(ps)) = it.get("params") {
                        let mut rng = specula_core::rng::Rng::new(vseed, 77);
                        for (k, val) in &ps.fields {
                            let x = match val {
                                Val::List(_) => {
                                    let r = c.list(val, &ps.at(k))?;
                                    let t = rng.f32() as f64;
                                    r[0] as f64 + (r[1] as f64 - r[0] as f64) * t
                                }
                                other => c.val_num(other, &ps.at(k))?,
                            };
                            vals.push((k.clone(), x));
                        }
                    }
                    let path = it.at("include");
                    build_include(asset, &vals, vseed, self.params, self.stack, self.tally, self.coarse, &path, self.ctx.cache)?
                };
                // Counted as copies below: take the template out of the tally.
                let t: usize = pieces.iter().map(|p| p.shape.triangle_count()).sum();
                self.tally.settle(t, 0);
                vs.push(pieces);
            }
            built.push(vs);
        }
        let copies: usize = places.iter().map(|p| { let vs = &built[p.item as usize]; vs[(p.variant % vs.len() as u64) as usize].iter().map(|q| q.shape.triangle_count()).sum::<usize>() }).sum();
        self.tally.grow(&n.path, 0, copies)?;
        // (Each item's variant is in the copies as often as it was placed.)
        for (i, vs) in built.iter().enumerate() {
            for (v, pieces) in vs.iter().enumerate() {
                let times = places.iter().filter(|p| p.item as usize == i && (p.variant % vs.len() as u64) as usize == v).count() as u64;
                let owners: Vec<u32> = pieces.iter().flat_map(|q| q.shape.owners.iter().copied()).collect();
                self.tally.charged(&owners, times, copies, None);
            }
        }
        // Copies merged by material.
        let mut by_mat: Vec<BuiltPart> = Vec::new();
        // (Each item's variant's places, for the round shapes in it: each place a copy.)
        let mut placed: Vec<Vec<Vec<crate::facet::M3>>> = built.iter().map(|vs| vec![Vec::new(); vs.len()]).collect();
        for p in &places {
            let vs = &built[p.item as usize];
            let t = p.transform();
            let v = (p.variant % vs.len() as u64) as usize;
            let l = crate::facet::linear(&t);
            if !placed[p.item as usize][v].contains(&l) {
                placed[p.item as usize][v].push(l);
            }
            for q in &vs[v] {
                let mut s = q.shape.clone();
                s.transform(&t);
                match by_mat.iter_mut().find(|b| b.material == q.material && b.smooth_angle == q.smooth_angle && b.weld == q.weld) {
                    Some(b) => b.shape.merge(&s),
                    None => by_mat.push(BuiltPart { shape: s, tri_uvs: None, tri_loops: None, pending_atlas: None, field: None, homo_skin: None, analytic_skin: None, analytic_attrs: None, ..q.clone() }),
                }
            }
        }
        for (vs, maps) in built.iter().zip(placed) {
            for (pieces, maps) in vs.iter().zip(maps) {
                let owners: Vec<u32> = pieces.iter().flat_map(|q| q.shape.owners.iter().copied()).collect();
                self.tally.moved(&owners, &crate::facet::Moved::Copies(maps));
            }
        }
        if by_mat.is_empty() {
            return Err(e(&n.path, ErrorCode::Geometry, format!("the scatter placed nothing ({} sampled; rejected: outside {}, slope {}, height {}, mask {}, splat {}, avoid {})", st.sampled, st.rejected[0], st.rejected[1], st.rejected[2], st.rejected[3], st.rejected[4], st.rejected[5])));
        }
        for b in &by_mat {
            check_extent(&b.shape, &n.path)?;
        }
        c.stat(
            &n.path,
            Json::obj([
                ("op", Json::from("scatter")),
                ("placed", Json::from(st.placed)),
                ("sampled", Json::from(st.sampled)),
                ("rejected", Json::obj([("outside", st.rejected[0]), ("slope", st.rejected[1]), ("height", st.rejected[2]), ("mask", st.rejected[3]), ("splat", st.rejected[4]), ("avoid", st.rejected[5])].map(|(k, v)| (k, Json::from(v))))),
                ("triangles", Json::from(copies)),
            ]),
        );
        Ok(by_mat)
    }
}

/// Builds an included recipe's parts (as an include part does).
#[allow(clippy::too_many_arguments)]
fn build_include(asset: &str, vals: &[(String, f64)], seed: u64, params: &BuildParams, stack: &mut Vec<String>, tally: &Tally, coarse: bool, path: &str, cache: Option<&super::stage_cache::StageCache>) -> Result<Vec<BuiltPart>, RecipeError> {
    let text = params.library.and_then(|l| l.get(asset)).ok_or_else(|| e(path, ErrorCode::UnknownAsset, format!("'{asset}' is not in the recipe library")))?;
    build_included(asset, text, vals, seed, params, stack, tally, coarse, path, cache)
}

/// Builds the parts of a recipe's `text` included as `asset` (a library recipe, or a kind's
/// specimen written for this item).
#[allow(clippy::too_many_arguments)]
fn build_included(asset: &str, text: &str, vals: &[(String, f64)], seed: u64, params: &BuildParams, stack: &mut Vec<String>, tally: &Tally, coarse: bool, path: &str, cache: Option<&super::stage_cache::StageCache>) -> Result<Vec<BuiltPart>, RecipeError> {
    if stack.len() > MAX_INCLUDE_DEPTH {
        return Err(e(path, ErrorCode::IncludeCycle, format!("includes nest deeper than {MAX_INCLUDE_DEPTH}: {}", stack.join(" > "))));
    }
    if stack.iter().any(|s| s == asset) {
        return Err(e(path, ErrorCode::IncludeCycle, format!("include cycle: {} > {asset}", stack.join(" > "))));
    }
    tally.include(path)?;
    let child = Recipe::parse(text, params.style).map_err(|er| RecipeError { path: format!("{path}({asset}).{}", er.path), ..er })?;
    let refs: Vec<(&str, f64)> = vals.iter().map(|(k, v)| (k.as_str(), *v)).collect();
    stack.push(asset.to_string());
    let mark = tally.made.borrow().len();
    let res = build_parts(&child, &refs, seed, params, stack, tally, coarse, cache);
    stack.pop();
    let built = res.map_err(|er| RecipeError { path: format!("{path}({asset}).{}", er.path), ..er })?.0;
    tally.made_included(mark, path, asset);
    Ok(built)
}

// ---------------------------------------------------------------------------------------------
// Textures

/// Texture sets by material key.
pub(super) type Baked = Vec<(String, Arc<TextureSet>)>;

/// Bakes the texture set of every textured material key LOD 0 uses (`preset+texture`), each
/// texture once.
/// `spent`: the build's work so far; the bakes get what is left of [`MAX_BUILD_WORK`], and all
/// the sets together at most [`texgraph::MAX_MODEL_GPU_BYTES`]. With the sets, the build's
/// work with the bakes'. (A bake's work is its graph's: what LOD 0 is made of does not change it.)
pub(super) fn bake_textures(
    recipe: &Recipe,
    params: &BuildParams,
    lod0: &MeshData,
    extra: &[String],
    prebaked: &BTreeMap<String, Arc<TextureSet>>,
    spent: u64,
    cache: Option<&super::stage_cache::StageCache>,
) -> Result<(Baked, u64), RecipeError> {
    let mut baked: std::collections::BTreeMap<String, Arc<TextureSet>> = std::collections::BTreeMap::new();
    let mut out = Vec::new();
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(1, 4);
    let mut work = spent;
    let mut gpu = 0u64;
    let mut counted_hashes: std::collections::BTreeSet<u64> = std::collections::BTreeSet::new();
    // The parts' material keys, then `extra` keys (the terrain renderer's layers: `terrain+<graph>`).
    for key in lod0.parts.iter().map(|p| &p.material).chain(extra) {
        if out.iter().any(|(k, _): &(String, Arc<TextureSet>)| k == key) {
            continue;
        }
        if let Some(set) = prebaked.get(key) {
            if counted_hashes.insert(set.hash) {
                gpu += set.gpu_bytes();
                if gpu > texgraph::MAX_MODEL_GPU_BYTES {
                    return Err(e("parts", ErrorCode::Limit, format!("the model's texture sets would take {gpu} GPU bytes; at most {} per model (fewer or smaller textures)", texgraph::MAX_MODEL_GPU_BYTES)).with_numbers(gpu as f64, texgraph::MAX_MODEL_GPU_BYTES as f64));
                }
                if work > MAX_BUILD_WORK {
                    return Err(e("parts", ErrorCode::Limit, format!("with its textures the model needs {work} work units; at most {MAX_BUILD_WORK} (lower atlas/texture sizes)")).with_numbers(work as f64, MAX_BUILD_WORK as f64));
                }
            }
            out.push((key.clone(), Arc::clone(set)));
            continue;
        }
        let (cache_key, path_graph): (String, Option<(String, TexGraph)>) = if let Some((_, tex)) = key.split_once('+') {
            if baked.contains_key(tex) {
                (tex.to_string(), None)
            } else {
                // `lib:<file>`: a library graph; `<recipe>/<name>`: an inline graph of that recipe.
                let pg = if let Some(lib) = tex.strip_prefix("lib:") {
                    let path = recipe.textures.iter().find(|(_, s)| matches!(s, TexSource::Library(l) if l == lib)).map_or_else(|| format!("textures({lib})"), |(n, _)| format!("textures.{n}"));
                    let text = params.library.and_then(|l| l.get(lib)).ok_or_else(|| e(&path, ErrorCode::UnknownAsset, format!("texture graph '{lib}' is not in the recipe library")))?;
                    let json = Json::parse(text).map_err(|er| e(&path, ErrorCode::Json, format!("{lib}: {}", er.message)).with_offset(er.offset))?;
                    let g = TexGraph::parse_json(&json, params.style, &format!("{path}({lib})"))?;
                    (path, g)
                } else {
                    let (owner, name) = tex.split_once('/').unwrap_or(("", tex));
                    let path = format!("textures.{name}");
                    match recipe.textures.iter().find(|(n, _)| n == name).map(|(_, s)| s) {
                        Some(TexSource::Inline(g)) if owner == recipe.name => (path, (**g).clone()),
                        _ => return Err(e(&path, ErrorCode::UnknownName, format!("texture '{name}' is inline in the included recipe '{owner}': included recipes' inline graphs aren't baked; make it a library texture graph file"))),
                    }
                };
                (tex.to_string(), Some(pg))
            }
        } else if let Some(g) = params.style.micro_detail_graph(key) {
            let ck = format!("micro:{key}");
            if baked.contains_key(&ck) {
                (ck, None)
            } else {
                (ck, Some((format!("style.materials.{key}.micro_detail"), g)))
            }
        } else {
            continue;
        };
        let set = match (baked.get(&cache_key), path_graph) {
            (Some(s), _) => Arc::clone(s),
            (None, Some((path, graph))) => {
                gpu += graph.gpu_bytes();
                if gpu > texgraph::MAX_MODEL_GPU_BYTES {
                    return Err(e(&path, ErrorCode::Limit, format!("the model's texture sets would take {gpu} GPU bytes; at most {} per model (fewer or smaller textures)", texgraph::MAX_MODEL_GPU_BYTES)).with_numbers(gpu as f64, texgraph::MAX_MODEL_GPU_BYTES as f64));
                }
                work = work.saturating_add(graph.cost().saturating_mul(crate::work::TEXTURE_OP));
                if work > MAX_BUILD_WORK {
                    return Err(e(&path, ErrorCode::Limit, format!("with its textures the model needs {work} work units; at most {MAX_BUILD_WORK} (lower texture sizes, octaves, blur or ao radius)")).with_numbers(work as f64, MAX_BUILD_WORK as f64));
                }
                let gkey = graph.content_hash();
                let s = if let Some(Some((super::stage_cache::StagePayload::Stage6Texture(hit), _))) =
                    cache.map(|c| c.get(super::stage_cache::StageId::ProceduralAtlases, gkey))
                {
                    hit
                } else {
                    let baked_tex = Arc::new(texgraph::bake(&graph, threads).map_err(|er| RecipeError { path: format!("{path}.{}", er.path), ..er })?);
                    if let Some(c) = cache {
                        c.insert(
                            super::stage_cache::StageId::ProceduralAtlases,
                            gkey,
                            super::stage_cache::StagePayload::Stage6Texture(Arc::clone(&baked_tex)),
                            super::stage_cache::TallyReplay::default(),
                        );
                    }
                    baked_tex
                };
                baked.insert(cache_key, Arc::clone(&s));
                s
            }
            (None, None) => continue,
        };
        out.push((key.clone(), set));
    }
    Ok((out, work))
}

/// A bounded summary of the extras for reports.
pub(super) fn extras_report(x: &ModelExtras) -> Json {
    if x.textures.is_empty()
        && x.terrain.is_none()
        && x.stats.is_empty()
        && x.landmarks.is_empty()
        && x.anatomy.is_none()
        && x.secondary_chains.is_empty()
    {
        return Json::Null;
    }
    let mut pairs = Vec::new();
    if !x.textures.is_empty() {
        pairs.push((
            "textures",
            Json::arr(x.textures.iter().map(|(k, t)| {
                Json::obj([
                    ("material", Json::from(k.as_str())),
                    ("size", Json::from(t.size)),
                    ("gpu_bytes", Json::from(t.gpu_bytes())),
                    ("normal_map", Json::from(t.normal.is_some())),
                    ("hash", Json::from(format!("{:016x}", t.hash))),
                ])
            })),
        ));
        pairs.push(("texture_bytes", Json::from(x.textures.iter().map(|(_, t)| t.gpu_bytes()).sum::<u64>())));
    }
    if let Some(t) = &x.terrain {
        // Where the part's ops put it (null: an op reshaped it; colliders and scatters refuse).
        let placed = x.terrain_transform.map_or(Json::Null, |a| {
            let v3 = |v: [f32; 3]| Json::arr(v.map(|c| Json::Num(c as f64)));
            Json::obj([("move", v3(a.t)), ("axes", Json::arr(a.cols.map(v3)))])
        });
        pairs.push((
            "terrain",
            Json::obj([
                ("columns", Json::from(t.columns)),
                ("rows", Json::from(t.rows)),
                ("cell", Json::arr(t.cell.map(|v| Json::Num(v as f64)))),
                ("splat", Json::arr(t.splat_names.iter().map(|s| Json::from(s.as_str())))),
                ("transform", placed),
            ]),
        ));
    }
    if !x.stats.is_empty() {
        pairs.push(("steps", Json::arr(x.stats.iter().map(|(p, j)| Json::obj([("path", Json::from(p.as_str())), ("did", j.clone())])))));
    }
    if !x.landmarks.is_empty() {
        pairs.push(("landmarks", Json::from(x.landmarks.len())));
    }
    if let Some(a) = &x.anatomy {
        pairs.push(("anatomy", Json::from(a.kind.as_str())));
    }
    if !x.secondary_chains.is_empty() {
        let total_bones: usize = x.secondary_chains.iter().map(|c| c.bones.len()).sum();
        pairs.push(("secondary_chains", Json::from(x.secondary_chains.len())));
        pairs.push(("secondary_chain_bones", Json::from(total_bones)));
    }
    Json::obj(pairs)
}
