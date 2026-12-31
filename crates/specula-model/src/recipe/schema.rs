//! A recipe's format, said from the tables the parser itself reads ([`super::SHAPES`],
//! [`super::OPS`], the outline's fields, the generators', a recipe's and a part's own), so that
//! what is said is what is accepted: an agent asks once and writes a recipe that builds, where it
//! used to learn the format one refusal at a time or from a design document.
//!
//! Two answers: with nothing named, the whole format on a line a shape and a line an operation,
//! the generators by name with what each makes, and an example that builds ([`SCHEMA_EXAMPLE`]),
//! under [`SCHEMA_FIRST_BYTES`] with [`SCHEMA_FIRST_HEADROOM`] to spare; with a shape's, an
//! operation's or a generator's name, every field it takes with what each takes, under
//! [`SCHEMA_OF_BYTES`]. A generator's fields are said only there: each generator's line of fields
//! is long, and one more generator in the first answer took it over its ceiling (the tree, 2026-12-10).

use specula_core::Json;

use super::procgen::{GENERATORS, SDF_NODES, SDF_SHARED};
use super::{Field, Kind, OPS, OUTLINE, SHAPES};

/// The most the first answer may be, as compact JSON (held by a test).
pub const SCHEMA_FIRST_BYTES: usize = 8 * 1024;

/// What the first answer keeps free under [`SCHEMA_FIRST_BYTES`] (held by a test), so that a new
/// shape, operation or generator does not take it over: detail goes under `of`, and the ceiling
/// does not move.
pub const SCHEMA_FIRST_HEADROOM: usize = 512;

/// The most one answer under `of` may be, as compact JSON (held by a test for every name).
pub const SCHEMA_OF_BYTES: usize = 8 * 1024;

/// A whole recipe that builds under any style that has a material called `metal`: a token with a
/// hole through it, standing upright on the ground. (A test builds it, so it cannot rot.)
pub const SCHEMA_EXAMPLE: &str = r#"{
  "name": "token",
  "description": "a round token with a hole through it, standing upright",
  "budget": { "max_triangles": 2000 },
  "parts": [
    {
      "name": "disc",
      "material": "metal",
      "shape": {
        "op": "difference",
        "of": [
          { "op": "cylinder", "radius": 0.15, "height": 0.04, "sides": 32 },
          { "op": "cylinder", "radius": 0.04, "height": 0.2, "sides": 16, "ops": [ { "op": "move", "by": [0, -0.08, 0] } ] }
        ]
      },
      "ops": [ { "op": "rotate", "deg": [90, 0, 0] }, { "op": "move", "by": [0, 0.15, 0] } ]
    }
  ]
}"#;

/// A sculpt that builds under any style with a material called `painted`: a heart rounded all
/// over, 0.3 wide, standing upright: two balls for the lobes and one round cone for the body
/// down to the point, joined smoothly, flattened by half. (A test builds it.)
///
/// **Why it is built so** (2026-11-24, measured with the form checks): the example before it was
/// two round cones from the lobes to the point. Where two bodies overlap side by side their
/// union has a valley, so it had a groove down its middle (crease 1.50 m of edges, a smoothing
/// wide enough to fill the groove filled the notch too); and it was flattened to 0.35, which
/// makes the rim turn with a radius of about `0.35² × 0.075` m, under one cell of a grid of 48,
/// so its rim was ragged (seam 0.32 m; unflattened at the same grid, 0). Both were the field the
/// example asked for, not the mesher: with the body one cone and the rim at least two cells
/// round (a half's flattening, a grid of 64) the crease is 0.17 m, the seam 0.04 m and no edge a
/// razor. A heart, a crescent, a star or a dart with a flat face and a soft edge is a raised
/// figure instead (`{"op": "form", "form": "heart", "raise": {"as": "pillow", ...}}`).
pub const SCHEMA_SCULPT_EXAMPLE: &str = r#"{
  "name": "soft_heart",
  "description": "rounded all over; a flat face with a soft edge is a raise: {op: form, form: heart, raise: {as: pillow, ...}}",
  "parts": [
    {
      "name": "heart",
      "material": "painted",
      "shape": {
        "op": "sdf",
        "resolution": 64,
        "tree": {
          "op": "union", "smooth": 0.03, "stretch": [1, 1, 0.5],
          "of": [
            { "op": "sphere", "radius": 0.07, "at": [-0.075, 0.205, 0] },
            { "op": "sphere", "radius": 0.07, "at": [0.075, 0.205, 0] },
            { "op": "round_cone", "from": [0, 0.16, 0], "to": [0, 0.035, 0], "radius": 0.09, "radius_to": 0.012 }
          ]
        }
      }
    }
  ]
}"#;

/// A rigged parametric human that builds under any style with a material called `painted`:
/// watertight body, bald head, 5-finger hands, 5-toe feet, eyeballs, 19-bone jaw rig, analytic
/// skinning, and QEM LODs. (A test builds it.)
pub const SCHEMA_PERSON_EXAMPLE: &str = r#"{
  "name": "person",
  "lods": [0.5, 0.25],
  "rig": { "homo": { "sex": "male", "stature": 1.76, "weight": 78, "jaw": true } },
  "parts": [
    {
      "name": "body",
      "material": "painted",
      "shape": { "op": "homo_body", "sex": "male", "stature": 1.76, "weight": 78, "style": "realistic" }
    }
  ]
}"#;

/// A rigged species-agnostic data-driven creature (`"op": "body_plan"`) that builds under any
/// style with a material called `painted`: watertight wolf from `exemplaria/plans/wolf.plan.json`,
/// 21-bone rig with zero-mesh extraction, analytic skinning, and QEM LODs. (A test builds it.)
pub const SCHEMA_BODY_PLAN_EXAMPLE: &str = r#"{
  "name": "wolf",
  "smooth_angle": 75,
  "lods": [0.5, 0.25],
  "rig": { "body_plan": { "file": "plans/wolf.plan.json" } },
  "parts": [
    {
      "name": "body",
      "material": "painted",
      "shape": { "op": "body_plan", "file": "plans/wolf.plan.json", "subdiv": 1 }
    }
  ]
}"#;

/// A landmark-anchored parametric hair part (`"op": "pilus"`) that builds under any style with a
/// material called `painted`: watertight layered locks with melanin pigment and strand-flow tangents.
pub const SCHEMA_PILUS_EXAMPLE: &str = r#"{
  "name": "hair_bob",
  "smooth_angle": 65,
  "lods": [0.5, 0.25],
  "parts": [
    {
      "name": "hair",
      "material": "painted",
      "shape": { "op": "pilus", "style": "bob", "sex": "female", "stature": 1.66, "eumelanin": 1.8, "pheomelanin": 0.25 }
    }
  ]
}"#;

/// What each of a recipe's own fields is (every name of [`TOP_FIELDS`], held by a test).
const TOP_ABOUT: &[(&str, &str)] = &[
    ("recipe", "format version, 1 (optional)"),
    ("name", "the model's name (required)"),
    ("about", "one-line summary (at most 400 chars)"),
    ("description", "a line of what it is"),
    ("category", "style category (budgets and checks)"),
    ("dna", "optional Character DNA id (assets/characters/<id>.dna.json)"),
    ("seed", "whole number for its random parts (default 0)"),
    ("params", "{name: {default, min, max}}: caller params"),
    ("let", "{name: expression}: named values worked out once"),
    ("budget", "{max_triangles, min_triangles}: build limits"),
    ("lods", "LOD ratios, e.g. [0.5, 0.25] (max 4)"),
    ("collider", "none, aabb, capsule or convex_hull (the default)"),
    ("smooth_angle", "max angle (deg) to shade smoothly (default 30; faceted solids keep facets)"),
    ("rig", "bones, figure, homo or body_plan"),
    ("parts", "parts list (required): shape, include or generator + material"),
    ("finish", "whole-model ops applied after parts"),
    ("textures", "{name: graph}: procedural textures for `texture`"),
    ("wind", "how foliage sways"),
    ("edits", "painted vertex colours (model_paint writes them)"),
];

/// What each of a part's fields is (every name of [`PART_FIELDS`], held by a test).
const PART_ABOUT: &[(&str, &str)] = &[
    ("name", "the part's name (required)"),
    ("material", "style.json material preset (required for a shape)"),
    ("color", "\"#rrggbb\" or style palette name, over material colour"),
    ("when", "expression: part is built only when non-zero"),
    ("shape", "{\"op\": NAME, ...fields} (one of shape, include, generate)"),
    ("include", "another recipe's path, built in as this part"),
    ("generate", "{\"op\": name in `generators`, ...fields}"),
    ("params", "{name: expr}: an included recipe's parameters"),
    ("ops", "ops in order: [{\"op\": NAME, ...fields}]"),
    ("smooth_angle", "as recipe's, for this part (also smooths faceted solids)"),
    ("lod_detail", "how much detail coarser LODs keep"),
    ("bones", "rig bones this part moves with"),
    ("blend", "metres over which it blends between bones"),
    ("texture", "name from recipe's `textures`"),
    ("uv_scale", "how often the texture repeats"),
    ("note", "comment for readers (not built)"),
];

/// What each operation does, in a line (every name of [`OPS`], held by a test): a name and its
/// fields do not say which way a bend bends. (Found by making a dozen props by hand,
/// 2026-11-21: a "slightly curved" shield came out flat.)
const OPS_ABOUT: &[(&str, &str)] = &[
    ("move", "moves it, in metres"),
    ("rotate", "turns it by degrees about X, then Y, then Z, about the origin or `pivot`"),
    ("scale", "scales it about the origin or `pivot`"),
    ("mirror", "mirrors it across the plane `axis` = 0, keeping both halves unless `keep` is false"),
    ("array", "repeats it `count` times, `offset` apart"),
    ("radial", "repeats it `count` times round `axis` through the origin (Y unless given), over `angle` degrees (360: evenly)"),
    ("subdivide", "splits every triangle in four, `levels` times: a bend, twist or displace moves a flat-sided shape only after it"),
    ("displace", "moves the surface along its normals by up to `amount` metres of noise, `scale` metres across"),
    ("taper", "scales the other two axes along `axis` (Y unless given): by `from` at its lowest, `to` at its highest"),
    ("twist", "turns it about Y by `deg_per_m` degrees for each metre of height"),
    ("lean", "shears it: `x` and `z` metres sideways for each metre of height"),
    ("bend", "curves an upright shape toward +X, about the Z axis, by `deg_per_m` degrees for each metre of height (subdivide first)"),
    ("weld", "merges vertices nearer than `eps`, dropping collapsed triangles"),
    ("color", "paints it one colour: a palette name of the style or \"#rrggbb\""),
    ("gradient", "shades it `from` one colour `to` another along `axis`"),
    ("bands", "stripes it in `colors`, `width` metres thick, along `axis`"),
    ("noise_tint", "mottles it by `amount`, in patches `scale` metres across"),
    ("ao", "darkens hollows and creases, by `amount`"),
    ("ground_shade", "darkens toward the ground, by `amount`, fading out by `height` metres up"),
    ("bevel_tint", "colours the bevels made on this part"),
];

/// What each generator makes, in a few words (every name of [`GENERATORS`], held by a test): the
/// first answer lists generators by these, and a generator's fields are said under `of`.
const GENERATORS_ABOUT: &[(&str, &str)] = &[
    ("building", "a building on a plan: floors, walls, windows, doors, a roof"),
    ("scatter", "items strewn over an area, apart by a least distance"),
    ("terrain", "a ground of heights from layers of noise"),
    ("tree", "a tree from its numbers: trunk, branches, root flare, leaf cards"),
];

/// What a field takes, in a word or two (a plain number says nothing).
fn takes(kind: Kind) -> String {
    match kind {
        Kind::Num => String::new(),
        Kind::Choice(list) => format!(" ({})", list.join(" | ")),
        Kind::NumOrChoice(list) => format!(" (number | {})", list.join(" | ")),
        Kind::Obj(fields) | Kind::Objs(fields) => format!(" {{{}}}", fields.iter().map(|f| f.name).collect::<Vec<_>>().join(", ")),
        other => format!(" ({})", other.word()),
    }
}

/// One line for a shape, an operation or a generator: what it needs, then what it may take.
fn line(name: &str, fields: &[Field]) -> String {
    let say = |f: &Field| format!("{}{}", f.name, takes(f.kind));
    let need: Vec<String> = fields.iter().filter(|f| f.required).map(say).collect();
    let may: Vec<String> = fields.iter().filter(|f| !f.required).map(|f| f.name.to_owned()).collect();
    let mut out = format!("{name}: {}", if need.is_empty() { "nothing required".to_owned() } else { need.join(", ") });
    if !may.is_empty() {
        out.push_str(&format!("; may take {}", may.join(", ")));
    }
    out
}

fn lines(table: &[(&str, &[Field])]) -> Json {
    Json::arr(table.iter().map(|(n, f)| Json::from(line(n, f))))
}

fn about(table: &[(&str, &str)]) -> Json {
    Json::arr(table.iter().map(|(n, a)| Json::from(format!("{n}: {a}"))))
}

/// Every field of one named thing, with what each takes.
fn one(kind: &str, name: &str, fields: &[Field]) -> Json {
    let field = |f: &Field| {
        let what = match f.kind {
            Kind::Num => "number".to_owned(),
            Kind::Choice(list) => format!("one of: {}", list.join(", ")),
            Kind::NumOrChoice(list) => format!("number or one of: {}", list.join(", ")),
            Kind::Obj(sub) | Kind::Objs(sub) => format!("{} with: {}", f.kind.word(), sub.iter().map(|s| format!("{}{}{}", s.name, takes(s.kind), if s.required { " (required)" } else { "" })).collect::<Vec<_>>().join(", ")),
            other => other.word().to_owned(),
        };
        Json::from(format!("{}{}: {what}", f.name, if f.required { " (required)" } else { "" }))
    };
    Json::obj([("kind", Json::from(kind)), ("name", Json::from(name)), ("fields", Json::arr(fields.iter().map(field)))])
}

/// A recipe's format. `of`: nothing for the whole of it in one short answer; a shape's, an
/// operation's or a generator's name (or `outline`, `part`, `recipe`) for every field of that one
/// thing. An unknown name is refused with the names there are.
pub fn schema(of: Option<&str>) -> Result<Json, String> {
    let Some(name) = of else {
        let example = Json::parse(SCHEMA_EXAMPLE).map_err(|e| format!("the example is not JSON: {e:?}"))?;
        return Ok(Json::obj([
            (
                "recipe",
                Json::from(
                    "JSON under assets/models/NAME.json; model_build builds it, studio_sheet pictures it. Metres, +Y up. \
                     Mesh shapes stand on y = 0; a named form (formae_list) lies flat on y = 0 (rotate [90,0,0] + move up half height; detail defaults to 64, give a small prop 12 to 24). \
                     Numbers accept expressions (\"2 * k\").",
                ),
            ),
            ("fields", about(TOP_ABOUT)),
            ("part", about(PART_ABOUT)),
            ("shapes", lines(SHAPES)),
            ("ops", Json::arr(OPS.iter().map(|(n, f)| Json::from(format!("{}. It {}", line(n, f), OPS_ABOUT.iter().find(|(a, _)| a == n).map_or("", |(_, what)| *what)))))),
            ("generators", about(GENERATORS_ABOUT)),
            ("example", example),
            ("more", Json::from("model_schema {\"of\": NAME} lists every field of one shape, op or generator (a generator's fields are said only there; also of: outline, part, recipe, rig, textures). Refusals from model_build name the field.")),
        ]));
    };
    let fields_about = |table: &[(&str, &str)], kind: &str| Json::obj([("kind", Json::from(kind)), ("name", Json::from(kind)), ("fields", about(table))]);
    match name {
        "recipe" => return Ok(fields_about(TOP_ABOUT, "recipe")),
        "part" => return Ok(fields_about(PART_ABOUT, "part")),
        "rig" => return Ok(rig_schema()),
        "textures" => return Ok(textures_schema()),
        "outline" => {
            // The line the first answer carried before it moved here (2026-12-11, for its headroom).
            let mut out = one("outline", "outline", OUTLINE);
            out.set("line", Json::from(format!("an outline is one object with one way of saying it, of: {}", OUTLINE.iter().map(|f| f.name).collect::<Vec<_>>().join(", "))));
            return Ok(out);
        }
        _ => {}
    }
    for (kind, table) in [("shape", SHAPES), ("op", OPS), ("generator", GENERATORS)] {
        if let Some((n, fields)) = table.iter().find(|(n, _)| *n == name) {
            let mut out = one(kind, n, fields);
            if kind == "generator" {
                // What it makes, and its line of fields: what the first answer said of it before
                // generators were listed there by name.
                out.set("makes", Json::from(GENERATORS_ABOUT.iter().find(|(a, _)| a == n).map_or("", |(_, what)| *what)));
                out.set("line", Json::from(line(n, fields)));
            }
            if name == "sdf" {
                // A sculpt's tree: its nodes by what each needs, what all of them may take, and
                // one that builds.
                let own = |fields: &'static [Field]| &fields[..fields.len().saturating_sub(SDF_SHARED)];
                let shared: Vec<&str> = SDF_NODES.first().map(|(_, f)| f[f.len().saturating_sub(SDF_SHARED)..].iter().map(|f| f.name).collect()).unwrap_or_default();
                out.set("tree", Json::from("one node, {\"op\": NAME, ...}: a primitive centred on its `at`, or a group of nodes (`of`), whose `smooth` (metres) melts its children into one surface"));
                out.set("nodes", Json::arr(SDF_NODES.iter().map(|(n, f)| Json::from(line(n, own(f))))));
                out.set("every_node_may_take", Json::from(shared.join(", ")));
                out.set("example", Json::parse(SCHEMA_SCULPT_EXAMPLE).map_err(|e| format!("the sculpt example is not JSON: {e:?}"))?);
            }
            if name == "homo_body" {
                out.set("rig", Json::from("pair with \"rig\": {\"homo\": {\"sex\": ..., \"stature\": ..., \"build\": ... (or \"weight\"), \"age\": ..., \"traits\": ..., \"jaw\": true}} (add \"expressions\": true / \"expressions_full\": true for facial bones, \"hands\": true for 15-bone/hand fingers; WARNING: pass matching build/age/traits/style/overrides on rig.homo and homo_body so skeleton joints match mesh geometry!)"));
                out.set("overrides", Json::from("14 macro shorthands (head_scale, trunk_scale, leg_scale, arm_scale, limb_slender, torso_chest, torso_waist, torso_hips, eye_scale, jaw_narrow, nose_scale, ear_scale, brow_ridge, iris_ratio) plus all 36 dotted facies keys (e.g. eye.spacing, nose.projection, mouth.breadth, jaw.breadth)"));
                out.set("surface", Json::from("surface_tier: auto | parts | atlas (default auto); atlas_size: 256 | 512 | 1024"));
                out.set("example", Json::parse(SCHEMA_PERSON_EXAMPLE).map_err(|e| format!("the person example is not JSON: {e:?}"))?);
            }
            if name == "homo_head" {
                out.set("rig", Json::from("pair with \"rig\": {\"homo\": {\"sex\": ..., \"stature\": ..., \"build\": ..., \"age\": ..., \"traits\": ..., \"jaw\": true}} for neck/head/jaw skinning (keep build, age, traits, style and overrides identical so skeleton joints match mesh geometry)"));
                out.set("overrides", Json::from("6 head macro shorthands (eye_scale, jaw_narrow, nose_scale, ear_scale, brow_ridge, iris_ratio) plus all 36 dotted facies keys; colors: skin, lip, iris, sclera"));
                out.set("surface", Json::from("surface_tier: auto | parts | atlas (default auto); atlas_size: 256 | 512 | 1024"));
            }
            if name == "body_plan" {
                out.set(
                    "rig",
                    Json::from("pair with \"rig\": {\"body_plan\": {\"file\": \"plans/<name>.plan.json\"}} (or inline \"plan\", plus matching \"scale\"/\"scales\") for zero-mesh rig extraction and analytic N-bone skinning"),
                );
                out.set(
                    "scales",
                    Json::from("overall, width, height, length, head_scale, snout_length, ear_scale, tail_length, limb_slender (0.05..=20.0); surface_tier: auto | parts | atlas; atlas_size: 256 | 512 | 1024"),
                );
                out.set(
                    "roles",
                    Json::from("map plan roles/groups (coat, underside, claw, eye, ear, tail, nose, mouth, or custom role tags) to style palette, material or role names, or #rrggbb"),
                );
                out.set(
                    "builtin_plans",
                    Json::arr(crate::nervus::planum_data::BUILTIN_PLANS.iter().map(|(n, _)| Json::from(*n))),
                );
                out.set("example", Json::parse(SCHEMA_BODY_PLAN_EXAMPLE).map_err(|e| format!("the body_plan example is not JSON: {e:?}"))?);
            }
            if name == "pilus" {
                out.set(
                    "styles",
                    Json::arr(crate::pilus::HairStyle::ALL.iter().map(|s| Json::from(s.as_str()))),
                );
                out.set(
                    "anchors",
                    Json::from("anchor to a sibling host part (\"host\": \"<part>\"), a human head with sex (+stature/weight), a creature body_plan with file/plan (+scale/scales), or standalone origin+radius"),
                );
                out.set("units_and_ranges", pilus_units_and_ranges());
                out.set("example", Json::parse(SCHEMA_PILUS_EXAMPLE).map_err(|e| format!("the pilus example is not JSON: {e:?}"))?);
            }
            if name == "garment" {
                out.set(
                    "presets",
                    Json::arr(crate::vestis::GarmentPreset::NAMES.iter().map(|s| Json::from(*s))),
                );
                out.set(
                    "hosts",
                    Json::from("reference a sibling homo_body or body_plan part with \"host\": \"<part_name>\", or pass standalone human (sex/stature/build/age/traits/style) or creature (file/plan/scale/scales) fields"),
                );
                out.set("units_and_ranges", garment_units_and_ranges());
            }
            if name == "body" {
                out.set(
                    "section",
                    Json::from(format!(
                        "a bone's section is a row of 3, 4, 6 or 7 numbers: [along (0 its head, 1 its tail; {} to {}), half breadth toward its side, half depth in front ({} to {} m)], \
                         then the half depth behind (as the front unless given), then where its middle sits off the bone toward the side and across (metres, -{o} to {o}; moving at most {s} m a metre along the bone from the station before), then its own squareness ({} to {}); \
                         the front and \"across\" are toward head-to-tail × side (a bone up +Y with its side +X has its front toward -Z)",
                        crate::caro::ALONG.0,
                        crate::caro::ALONG.1,
                        crate::caro::SIZE.0,
                        crate::caro::SIZE.1,
                        crate::caro::SQUARE.0,
                        crate::caro::SQUARE.1,
                        o = crate::caro::OFFSET,
                        s = crate::caro::OFFSET_SLOPE,
                    )),
                );
            }
            return Ok(out);
        }
    }
    let names = |table: &[(&str, &[Field])]| table.iter().map(|(n, _)| *n).collect::<Vec<_>>().join(", ");
    Err(format!("'{name}' is not a shape, an operation or a generator of a recipe. Shapes: {}. Operations: {}. Generators: {}. Also: outline, part, recipe, rig, textures.", names(SHAPES), names(OPS), names(GENERATORS)))
}

fn corpus_range_summary() -> (f64, f64, f64, f64, f64, f64, String) {
    let knobs = crate::knobs::corpus_knobs_any_sex();
    let bound = |path: &str| {
        knobs.iter().find(|k| k.path == path).map_or((0.0, 0.0), |k| (k.min, k.max))
    };
    let (s_lo, s_hi) = bound("stature");
    let (b_lo, b_hi) = bound("build");
    let (w_lo, w_hi) = bound("weight");
    let traits: Vec<&str> = specula_corpus::ansur::traits().iter().map(|(n, _)| *n).collect();
    (s_lo, s_hi, b_lo, b_hi, w_lo, w_hi, traits.join(", "))
}

fn rig_schema() -> Json {
    let (s_lo, s_hi, b_lo, b_hi, w_lo, w_hi, trait_names) = corpus_range_summary();
    let [age_lo, age_hi] = specula_corpus::body::AGES;
    let t_lim = specula_corpus::body::TRAIT_LIMIT;
    let presets = specula_corpus::BuildPreset::NAMES.join(" | ");
    let homo_fields = one("rig", "rig.homo", super::procgen::HOMO_RIG_FIELDS)
        .get("fields")
        .cloned()
        .unwrap_or(Json::Null);
    let bp_fields = one("rig", "rig.body_plan", super::procgen::BODY_PLAN_RIG_FIELDS)
        .get("fields")
        .cloned()
        .unwrap_or(Json::Null);
    Json::obj([
        ("kind", Json::from("rig")),
        ("name", Json::from("rig")),
        (
            "fields",
            Json::arr([
                Json::from("bones: explicit bone list [{name (required), parent?, head: [x, y, z] m (required), tail?: [x, y, z] m, mirror?: bool (on *_l -> *_r)}]; mutually exclusive with homo, figure, body_plan"),
                Json::from("homo: parametric human skeleton matching op: homo_body or homo_head (zero SDF work)"),
                Json::from("body_plan: species-agnostic creature skeleton from file or inline plan (zero mesh work)"),
                Json::from("figure: parametric SDF figure skeleton matching op: figure"),
                Json::from("blend: joint blend band in m (optional)"),
                Json::from("note: comment for readers (not built)"),
            ]),
        ),
        (
            "homo",
            Json::obj([
                ("fields", homo_fields),
                (
                    "units_and_ranges",
                    Json::arr([
                        Json::from("sex (required): \"female\" | \"male\""),
                        Json::from(format!("stature: m [{s_lo:.2}, {s_hi:.2}]")),
                        Json::from(format!("build: sd [{b_lo:.2}, {b_hi:.2}] or preset ({presets}) (mutually exclusive with weight)")),
                        Json::from(format!("weight: kg [{w_lo:.1}, {w_hi:.1}] (mutually exclusive with build)")),
                        Json::from(format!("age: yr [{age_lo:.1}, {age_hi:.1}]")),
                        Json::from(format!("traits: {{<trait>: sd [{:.1}, {t_lim:.1}]}} across: {trait_names}", -t_lim)),
                        Json::from("arms: deg [0.0, 60.0]; legs: deg [0.0, 45.0]; smooth: m [0.0, 0.2]"),
                        Json::from("jaw: bool (19th bone); expressions: bool (+10 facial bones); expressions_full: bool (41-bone facial rig); hands: bool (+30 finger bones)"),
                        Json::from("style: \"realistic\" | \"anime\"; overrides: {key: ratio [0.4, 2.0] | m | deg} (14 macro shorthands + 36 dotted facies keys)"),
                    ]),
                ),
                (
                    "warning",
                    Json::from("WARNING: pass matching sex, stature, build (or weight), age, traits, style, and overrides on BOTH rig.homo and homo_body (or homo_head) so skeleton joints match mesh geometry! Omitting build, age, or traits on rig.homo when homo_body sets them desynchronizes joint centers from the mesh."),
                ),
            ]),
        ),
        (
            "body_plan",
            Json::obj([
                ("fields", bp_fields),
                (
                    "units_and_ranges",
                    Json::arr([
                        Json::from("scale: ratio [0.05, 20.0] (default 1.0)"),
                        Json::from("scales: {overall, width, height, length, head_scale, snout_length, ear_scale, tail_length, limb_slender: ratio [0.05, 20.0]}"),
                    ]),
                ),
                (
                    "warning",
                    Json::from("pass matching file/plan, scale, and scales on both rig.body_plan and the body_plan part so skeleton joints match mesh geometry"),
                ),
            ]),
        ),
    ])
}

fn textures_schema() -> Json {
    Json::obj([
        ("kind", Json::from("textures")),
        ("name", Json::from("textures")),
        (
            "usage",
            Json::from("top-level \"textures\": {\"<name>\": \"<library_texgraph>\" | {\"texgraph\": 1, ...}} (1..=16 graphs, <= 32 MiB GPU total); bind on a part with \"texture\": \"<name>\" and \"uv_scale\" (repeats per m)"),
        ),
        (
            "fields",
            Json::arr([
                Json::from("texgraph: format version, 1 (optional)"),
                Json::from("name: graph identifier (optional inline)"),
                Json::from("description: one-line summary (optional)"),
                Json::from("size: px power-of-two int [16, 1024] (default 256)"),
                Json::from("seed: int [0, 9000000000000000] (default 0)"),
                Json::from("nodes (required): {node_name: {\"op\": NAME, ...}} (1..=64 acyclic DAG nodes referencing earlier nodes)"),
                Json::from("outputs (required): {base_color (required), normal?, height?, normal_strength?: ratio [0.0, 64.0] (default 2.0), roughness?: ratio [0.0, 1.0] (default 0.7), metallic?: ratio [0.0, 1.0] (default 0.0), ao?: node | {radius: px [1, 32], strength: ratio [0.0, 4.0]}, emissive?, opacity?, alpha_cutoff?: ratio [0.05, 0.95] (default 0.5)}"),
                Json::from("note: comment for readers (not built)"),
            ]),
        ),
        (
            "ops",
            Json::arr([
                Json::from("noise: kind (value | perlin | fbm | ridged | billow | worley | worley_edge, default fbm), scale: cells [1, 256] (default 4), octaves: int [1, 10] (default 4), gain: ratio [0.0, 1.0] (default 0.5), seed?: int"),
                Json::from("bricks: rows: int [1, 128] (default 8), cols: int [1, 128] (default 4), mortar: ratio [0.0, 0.4] (default 0.04), bevel: ratio [0.0, 0.5] (default 0.08), offset: ratio [0.0, 1.0] (default 0.5), jitter: ratio [0.0, 1.0] (default 0.0), seed?: int"),
                Json::from("gradient: axis (u | v | radial, default v)"),
                Json::from("constant: exactly one of value (number) or color (\"#rrggbb\" | style palette/material)"),
                Json::from("blend: a (input), b (input), mode (mix | multiply | add | subtract | screen | overlay | max | min | difference, default mix), amount: ratio [0.0, 1.0] (default 1.0), mask?: input"),
                Json::from("curve: in (input), points: 2..=32 rising [x, y] pairs with x in ratio [0.0, 1.0]"),
                Json::from("levels: in (input), in_range: [lo, hi] (default [0.0, 1.0]), out_range: [lo, hi] (default [0.0, 1.0])"),
                Json::from("invert: in (input)"),
                Json::from("warp: in (input), by (input), amount: ratio [0.0, 1.0] (default 0.05)"),
                Json::from("blur: in (input), radius: px [1, 32] (default 2)"),
                Json::from("normal: in (input), strength: ratio [0.0, 64.0] (default 4.0)"),
                Json::from("ao: in (input), radius: px [1, 32] (default 6), strength: ratio [0.0, 4.0] (default 1.0)"),
                Json::from("curvature: in (input), strength: ratio [0.0, 256.0] (default 8.0)"),
                Json::from("gradient_map: in (input), stops: 2..=16 rising [t, colour] pairs with t in ratio [0.0, 1.0]"),
            ]),
        ),
    ])
}

fn pilus_units_and_ranges() -> Json {
    let (s_lo, s_hi, _, _, w_lo, w_hi, _) = corpus_range_summary();
    let mut rows: Vec<Json> = crate::knobs::PILUS_KNOB_SPECS
        .iter()
        .map(|k| match k.kind {
            crate::knobs::KnobKind::Color => Json::from(format!("{}: srgb (\"#rrggbb\" | style palette/material/role)", k.path)),
            crate::knobs::KnobKind::Int => Json::from(format!("{}: int [{:.0}, {:.0}] (default {:.0})", k.path, k.min, k.max, k.default)),
            crate::knobs::KnobKind::Number => {
                let unit = if k.unit == "conc" { "conc (ratio)" } else { k.unit };
                Json::from(format!("{}: {unit} [{}, {}] (default {})", k.path, k.min, k.max, k.default))
            }
        })
        .collect();
    rows.extend([
        Json::from("curl: Loussouarn I..VIII curvature class (deg arc from I straight [0.0, 15.0] deg to VIII tight coil [180.0, 360.0] deg)"),
        Json::from("origin: [x, y, z] m [-10000.0, 10000.0] (standalone anchor, default [0.0, 1.62, 0.0] m)"),
        Json::from("seed: int [0, 4294967295]"),
        Json::from(format!("stature: m [{s_lo:.2}, {s_hi:.2}]; weight: kg [{w_lo:.1}, {w_hi:.1}] (standalone human host)")),
        Json::from("scale: ratio [0.05, 20.0]; scales.*: ratio [0.05, 20.0] (standalone creature host)"),
    ]);
    Json::Arr(rows)
}

fn garment_units_and_ranges() -> Json {
    let (s_lo, s_hi, b_lo, b_hi, w_lo, w_hi, _) = corpus_range_summary();
    let [age_lo, age_hi] = specula_corpus::body::AGES;
    let t_lim = specula_corpus::body::TRAIT_LIMIT;
    Json::arr([
        Json::from("ease_m: m [0.001, 0.12] (radial clearance over host skin; preset default 0.0028..0.015 m)"),
        Json::from("thickness_m: m [0.001, 0.05] (watertight shell thickness; preset default 0.0022..0.014 m)"),
        Json::from("hem: ratio [0.0, 1.0] (normalized hem length along host limb/trunk)"),
        Json::from("sleeve_len: ratio [0.0, 1.0] (normalized sleeve coverage along arm)"),
        Json::from("subdiv: int [0, 1] (standalone host subdivision, default 0)"),
        Json::from(format!("stature: m [{s_lo:.2}, {s_hi:.2}]; build: sd [{b_lo:.2}, {b_hi:.2}] or preset; weight: kg [{w_lo:.1}, {w_hi:.1}]; age: yr [{age_lo:.1}, {age_hi:.1}]; traits.*: sd [{:.1}, {t_lim:.1}] (standalone human host)", -t_lim)),
        Json::from("overrides.*: ratio [0.4, 2.0] | m | deg (macro proportion ratios plus dotted facial m and deg overrides on standalone human host)"),
        Json::from("scale: ratio [0.05, 20.0]; scales.*: ratio [0.05, 20.0] (standalone creature host)"),
    ])
}

#[cfg(test)]
mod tests {
    use super::super::{PART_FIELDS, TOP_FIELDS};
    use super::*;
    use crate::{build, BuildParams, Style};

    #[test]
    fn every_field_the_parser_reads_is_said_and_no_other() {
        fn said(table: &'static [(&'static str, &'static str)]) -> Vec<&'static str> {
            table.iter().map(|(n, _)| *n).collect()
        }
        assert_eq!(said(TOP_ABOUT), TOP_FIELDS, "a recipe's fields and what is said of them have drifted apart");
        assert_eq!(said(PART_ABOUT), PART_FIELDS, "a part's fields and what is said of them have drifted apart");
        assert_eq!(said(OPS_ABOUT), crate::recipe::op_names(), "the operations and what is said of them have drifted apart");
        assert_eq!(said(GENERATORS_ABOUT), crate::recipe::procgen::generator_names(), "the generators and what is said of them have drifted apart");
    }

    /// The first answer keeps [`SCHEMA_FIRST_HEADROOM`] free under its ceiling, so that the next
    /// shape or generator does not take it over.
    #[test]
    fn the_first_answer_keeps_its_headroom() {
        let len = schema(None).unwrap().to_string().len();
        assert!(
            len <= SCHEMA_FIRST_BYTES - SCHEMA_FIRST_HEADROOM,
            "the first answer is {len} bytes, over {} ({SCHEMA_FIRST_BYTES} less {SCHEMA_FIRST_HEADROOM} of headroom): shorten the first answer or move detail under `of`; do not raise the ceiling",
            SCHEMA_FIRST_BYTES - SCHEMA_FIRST_HEADROOM
        );
    }

    /// Every operation's line is its name, its fields, then a sentence "It ..." whose verb is the
    /// operation's own (a word ending in `s`, not the name of an operation or of a field): a
    /// description that is not a verb phrase ("It `count` copies", "It bands of ...", "It the
    /// colour ...") reads wrongly after "It" and fails here.
    #[test]
    fn every_operations_line_reads_as_a_sentence() {
        let first = schema(None).unwrap();
        let rows: Vec<&str> = first.get("ops").and_then(|v| v.as_array()).expect("no ops").iter().map(|r| r.as_str().unwrap()).collect();
        let nouns: Vec<&str> = OPS.iter().flat_map(|(n, f)| std::iter::once(*n).chain(f.iter().map(|f| f.name))).collect();
        assert_eq!(rows.len(), OPS.len());
        for ((name, fields), row) in OPS.iter().zip(&rows) {
            assert!(row.starts_with(&format!("{}. It ", line(name, fields))), "{name}: the line does not start as the frame says: {row}");
            let what = &row[line(name, fields).len() + ". It ".len()..];
            let verb = what.split(' ').next().unwrap_or("");
            assert!(
                verb.len() > 1 && verb.bytes().all(|b| b.is_ascii_lowercase()) && verb.ends_with('s') && !nouns.contains(&verb),
                "{name}: \"It {verb} ...\" does not read as a sentence: {row}"
            );
        }
    }

    /// Every answer under `of` is under [`SCHEMA_OF_BYTES`]: every shape, operation and generator,
    /// and outline, part, recipe, rig, textures.
    #[test]
    fn every_answer_under_of_is_under_its_ceiling() {
        let names = crate::recipe::shape_names().into_iter().chain(crate::recipe::op_names()).chain(crate::recipe::procgen::generator_names()).chain(["outline", "part", "recipe", "rig", "textures"]);
        for name in names {
            let len = schema(Some(name)).unwrap_or_else(|e| panic!("{name}: {e}")).to_string().len();
            assert!(len <= SCHEMA_OF_BYTES, "model_schema {{\"of\": \"{name}\"}} is {len} bytes, over {SCHEMA_OF_BYTES}");
        }
    }

    /// Every generator is named in the first answer with what it makes, and under `of` it has
    /// every field, each required one with what it takes before what it may take: the line the
    /// first answer used to carry, nothing lost.
    #[test]
    fn every_generator_is_named_first_and_its_fields_are_said_under_of() {
        let first = schema(None).unwrap();
        let rows: Vec<&str> = first.get("generators").and_then(|v| v.as_array()).expect("no generators").iter().map(|r| r.as_str().unwrap()).collect();
        let more = first.get("more").and_then(|v| v.as_str()).unwrap();
        assert!(more.contains("{\"of\": NAME}") && more.contains("generator's fields are said only there"), "the first answer does not say how to get a generator's fields: {more}");
        for (name, fields) in GENERATORS {
            assert!(rows.iter().any(|r| r.starts_with(&format!("{name}: "))), "{name} is not named in the first answer: {rows:?}");
            let of = schema(Some(name)).unwrap_or_else(|e| panic!("{name} has no answer under of: {e}"));
            assert_eq!(of.get("kind").and_then(|v| v.as_str()), Some("generator"), "{name}");
            assert!(of.get("makes").and_then(|v| v.as_str()).is_some_and(|m| !m.is_empty() && rows.contains(&format!("{name}: {m}").as_str())), "{name}: what it makes is not said, or not as the first answer says it");
            let line = of.get("line").and_then(|v| v.as_str()).unwrap_or_else(|| panic!("{name}: no line of fields under of"));
            let body = line.strip_prefix(&format!("{name}: ")).unwrap_or_else(|| panic!("{name}: {line}"));
            let (need, may) = body.split_once("; may take ").unwrap_or((body, ""));
            for f in fields.iter().filter(|f| f.required) {
                assert!(need.contains(&format!("{}{}", f.name, takes(f.kind))), "{name}: the required {} is not said with what it takes: {line}", f.name);
            }
            let optional: Vec<&str> = fields.iter().filter(|f| !f.required).map(|f| f.name).collect();
            assert_eq!(if may.is_empty() { Vec::new() } else { may.split(", ").collect::<Vec<_>>() }, optional, "{name}: what it may take: {line}");
            let said: Vec<&str> = of.get("fields").and_then(|v| v.as_array()).unwrap().iter().map(|f| f.as_str().unwrap()).collect();
            assert_eq!(said.len(), fields.len(), "{name}: {said:?}");
            for (f, s) in fields.iter().zip(&said) {
                let head = if f.required { format!("{} (required): ", f.name) } else { format!("{}: ", f.name) };
                assert!(s.starts_with(&head), "{name}: {s:?} is not {head:?}");
            }
        }
        // The tree's line as the first answer said it before generators were listed by name.
        let tree = schema(Some("tree")).unwrap();
        assert_eq!(
            tree.get("line").and_then(|v| v.as_str()),
            Some("tree: height, dbh, crown_depth, crown_radius; may take crown, orders, pipe, lean, spread, flare, flare_height, leaves, materials, colors")
        );
    }

    #[test]
    fn the_first_answer_is_whole_and_under_its_ceiling() {
        let first = schema(None).unwrap();
        let text = first.to_string();
        assert!(text.len() <= SCHEMA_FIRST_BYTES, "{} bytes of {SCHEMA_FIRST_BYTES}", text.len());
        // Every shape and operation has its line, and every generator its words, by its own name
        // (a generator's fields are under `of`: the next test).
        for (key, names) in [("shapes", crate::recipe::shape_names()), ("ops", crate::recipe::op_names()), ("generators", crate::recipe::procgen::generator_names())] {
            let rows = first.get(key).and_then(|v| v.as_array()).unwrap_or_else(|| panic!("no {key}"));
            let starts: Vec<String> = rows.iter().map(|r| r.as_str().unwrap().split(':').next().unwrap().to_owned()).collect();
            assert_eq!(starts, names, "{key}");
        }
        // What a shape needs is said before what it may take.
        assert!(text.contains("box: size ([x, y, z]); may take bevel"), "{text}");
        assert!(text.contains("rotate: deg ([x, y, z]); may take pivot. It turns it by degrees about X, then Y, then Z"), "{text}");
        // Which way a bend bends, and what it needs first; and that a form's detail is its cost.
        assert!(text.contains("bend: deg_per_m. It curves an upright shape toward +X, about the Z axis") && text.contains("subdivide first"), "{text}");
        assert!(text.contains("give a small prop 12 to 24"), "{text}");
    }

    #[test]
    fn the_example_builds_closed_and_upright() {
        let style = Style::parse(r##"{ "style": "t", "palette": { "ink": "#202020" }, "materials": { "metal": { "color": "#9aa3ad", "roughness": 0.4 } } }"##).unwrap();
        let model = build(SCHEMA_EXAMPLE, &BuildParams::new(&style)).unwrap_or_else(|e| panic!("the example does not build: {e:?}"));
        assert_eq!(model.open_edges, 0, "the example is not closed");
        let b = model.bounds;
        // Upright: 0.3 across and tall, 0.04 thick, standing on the ground.
        assert!((b.max[0] - b.min[0] - 0.3).abs() < 0.01 && (b.max[1] - b.min[1] - 0.3).abs() < 0.01 && (b.max[2] - b.min[2] - 0.04).abs() < 0.005, "{b:?}");
        assert!(b.min[1].abs() < 0.005, "it does not stand on the ground: {b:?}");
        // And it has its hole: more triangles than a plain disc of 32 sides (124).
        assert!(model.lods[0].triangle_count() > 150, "{} triangles: no hole", model.lods[0].triangle_count());
    }

    /// What is said of an operation is what it does: a bend curves an upright shape toward +X,
    /// and a twist turns it about Y.
    #[test]
    fn a_bend_and_a_twist_do_what_is_said_of_them() {
        let style = Style::parse(r##"{ "style": "t", "palette": { "ink": "#202020" }, "materials": { "metal": { "color": "#9aa3ad", "roughness": 0.4 } } }"##).unwrap();
        let post = |ops: &str| {
            let text = format!(r#"{{ "name": "post", "parts": [ {{ "name": "p", "material": "metal", "shape": {{ "op": "box", "size": [0.1, 2, 0.1] }}, "ops": [ {{ "op": "subdivide", "levels": 3 }}{ops} ] }} ] }}"#);
            build(&text, &BuildParams::new(&style)).unwrap_or_else(|e| panic!("{ops}: {e:?}")).bounds
        };
        let (straight, bent) = (post(""), post(r#", { "op": "bend", "deg_per_m": 30 }"#));
        assert!(straight.max[0] < 0.06 && bent.max[0] > 0.5 && bent.min[0] > -0.08, "a post 2 m tall bent 30 degrees a metre leans toward +X: {bent:?}");
        assert!((bent.max[2] - straight.max[2]).abs() < 1e-3 && bent.max[1] < straight.max[1], "about the Z axis: its depth is kept and its top comes down: {bent:?}");
        // A twist of a quarter turn over its height: the top's square is turned, so the post is wider than its side.
        let twisted = post(r#", { "op": "twist", "deg_per_m": 22.5 }"#);
        assert!(twisted.max[0] > straight.max[0] + 0.01 && (twisted.max[1] - straight.max[1]).abs() < 1e-4, "{twisted:?}");
    }

    #[test]
    fn a_sculpt_is_said_with_its_nodes_and_a_soft_heart_that_builds() {
        let sdf = schema(Some("sdf")).unwrap();
        let text = sdf.to_string();
        // Each node by what it needs, without the thirteen fields all of them share.
        assert!(text.contains("round_cone: from ([x, y, z]), to ([x, y, z]), radius; may take radius_to"), "{text}");
        assert!(text.contains("union: of (distance-field nodes); may take smooth"), "{text}");
        let shared = sdf.get("every_node_may_take").and_then(|v| v.as_str()).unwrap();
        assert_eq!(shared, "at, rotate, scale, stretch, mirror, repeat, elongate, twist, bend, round, shell, displace, color", "the shared fields moved: SDF_SHARED no longer counts them");
        assert!(text.len() <= SCHEMA_OF_BYTES, "{} bytes", text.len());
        // The soft heart builds, closed, 0.29 wide, 0.25 tall, 0.09 thick, standing upright.
        let style = Style::parse(r##"{ "style": "t", "palette": { "ink": "#202020" }, "materials": { "painted": { "color": "#d04060", "roughness": 0.5 } } }"##).unwrap();
        let model = build(SCHEMA_SCULPT_EXAMPLE, &BuildParams::new(&style)).unwrap_or_else(|e| panic!("the sculpt example does not build: {e:?}"));
        assert_eq!(model.open_edges, 0, "the soft heart is not closed");
        let b = model.bounds;
        let size = [b.max[0] - b.min[0], b.max[1] - b.min[1], b.max[2] - b.min[2]];
        assert!((size[0] - 0.29).abs() < 0.03 && (size[1] - 0.25).abs() < 0.04 && (size[2] - 0.09).abs() < 0.015, "{size:?}");
        assert!(b.min[1] > 0.0 && b.min[1] < 0.04, "it does not stand just over the ground: {b:?}");
    }

    #[test]
    fn one_thing_is_said_field_by_field_and_a_wrong_name_names_the_right_ones() {
        let extrude = schema(Some("extrude")).unwrap().to_string();
        assert!(extrude.contains("outline (required): outline") && extrude.contains("height (required): number") && extrude.contains("segments: whole number"), "{extrude}");
        let form = schema(Some("form")).unwrap().to_string();
        assert!(form.contains("form (required): name") && form.contains("raise: object with: as"), "{form}");
        let body = schema(Some("body")).unwrap().to_string();
        assert!(body.contains("half depth behind") && body.contains("squareness (2 to 12)") && body.contains("front toward -Z"), "{body}");
        // The outline's line is said under `of`, and the first answer names `outline` there.
        let outline = schema(Some("outline")).unwrap();
        assert!(outline.get("line").and_then(|v| v.as_str()).is_some_and(|l| l.starts_with("an outline is one object with one way of saying it, of: ")), "{outline}");
        let first = schema(None).unwrap();
        assert!(first.get("outline").is_none() && first.get("more").and_then(|v| v.as_str()).is_some_and(|m| m.contains("of: outline")), "{first}");
        assert!(schema(Some("collider")).is_err());
        let wrong = schema(Some("extrud")).unwrap_err();
        assert!(wrong.contains("extrude") && wrong.contains("rotate") && wrong.contains("scatter") && wrong.contains("rig") && wrong.contains("textures"), "{wrong}");
        for of in ["recipe", "part", "outline", "rig", "textures", "rotate", "scatter", "sdf", "homo_body", "homo_head", "body_plan", "pilus", "garment"] {
            assert!(schema(Some(of)).is_ok(), "{of}");
        }
    }

    #[test]
    fn rig_textures_pilus_and_garment_document_fields_warnings_units_and_ranges() {
        let rig = schema(Some("rig")).expect("rig schema");
        assert_eq!(rig.get("kind").and_then(Json::as_str), Some("rig"));
        let homo = rig.get("homo").expect("rig.homo");
        let homo_text = homo.to_string();
        for required_key in ["sex", "stature", "build", "age", "traits"] {
            assert!(homo_text.contains(required_key), "rig.homo missing '{required_key}': {homo_text}");
        }
        let warn = homo.get("warning").and_then(Json::as_str).expect("rig.homo warning");
        assert!(
            warn.contains("build") && warn.contains("age") && warn.contains("traits") && warn.contains("homo_body") && warn.contains("skeleton"),
            "rig.homo warning must tell agents to match build/age/traits with homo_body: {warn}"
        );
        let hb_rig = schema(Some("homo_body")).unwrap().get("rig").and_then(Json::as_str).unwrap().to_owned();
        assert!(hb_rig.contains("build") && hb_rig.contains("age") && hb_rig.contains("traits"), "{hb_rig}");

        let tex = schema(Some("textures")).expect("textures schema");
        assert_eq!(tex.get("kind").and_then(Json::as_str), Some("textures"));
        let tex_ops = tex.get("ops").and_then(Json::as_array).expect("textures ops");
        assert_eq!(tex_ops.len(), 14, "all 14 texgraph ops documented");
        let tex_text = tex.to_string();
        for needle in ["texgraph", "nodes", "outputs", "alpha_cutoff", "[16, 1024]", "[0.05, 0.95]"] {
            assert!(tex_text.contains(needle), "textures schema missing '{needle}': {tex_text}");
        }

        let pilus = schema(Some("pilus")).expect("pilus schema");
        let p_ur = pilus.get("units_and_ranges").and_then(Json::as_array).expect("pilus units_and_ranges");
        let p_text = Json::Arr(p_ur.to_vec()).to_string();
        for needle in ["length: m [0.002, 1.5]", "density: ratio [0.2, 2]", "volume: ratio [0.3, 2]", "eumelanin: conc (ratio) [0, 8]", "pheomelanin: conc (ratio) [0, 4]", "radius: m [0.03, 2]", "deg"] {
            assert!(p_text.contains(needle), "pilus units_and_ranges missing '{needle}': {p_text}");
        }

        let garment = schema(Some("garment")).expect("garment schema");
        let g_ur = garment.get("units_and_ranges").and_then(Json::as_array).expect("garment units_and_ranges");
        let g_text = Json::Arr(g_ur.to_vec()).to_string();
        for needle in ["ease_m: m [0.001, 0.12]", "thickness_m: m [0.001, 0.05]", "hem: ratio [0.0, 1.0]", "sleeve_len: ratio [0.0, 1.0]", "deg"] {
            assert!(g_text.contains(needle), "garment units_and_ranges missing '{needle}': {g_text}");
        }
    }

    #[test]
    fn a_body_plan_is_said_with_an_example_that_builds_closed_and_rigged() {
        let info = schema(Some("body_plan")).unwrap();
        assert!(info.get("example").is_some() && info.to_string().len() <= SCHEMA_OF_BYTES);
        let style = Style::parse(r##"{ "style": "t", "palette": { "ink": "#202020" }, "materials": { "painted": { "color": "#888078", "roughness": 0.7 } } }"##).unwrap();
        let model = build(SCHEMA_BODY_PLAN_EXAMPLE, &BuildParams::new(&style)).unwrap_or_else(|e| panic!("the body_plan example does not build: {e:?}"));
        assert_eq!(model.open_edges, 0, "the body_plan example is not closed");
        let rig = model.rig.as_ref().expect("the body_plan example is rigged");
        assert_eq!(rig.bones.len(), 21, "wolf has 21 bones");
        assert_eq!(model.lods.len(), 3, "LOD0 + 0.5 + 0.25");
        for (lvl, lod) in model.lods.iter().enumerate() {
            assert!(lod.is_watertight(), "LOD{lvl} watertight");
            assert_eq!(lod.weights.len(), lod.positions.len(), "LOD{lvl} skinned");
            assert!(lod.weights.iter().all(|w| w.iter().map(|&b| u16::from(b)).sum::<u16>() == 255), "LOD{lvl} weights sum to 255");
        }
    }

    #[test]
    fn a_person_is_said_with_an_example_that_builds_closed_and_rigged() {
        let info = schema(Some("homo_body")).unwrap();
        assert!(info.get("example").is_some() && info.to_string().len() <= SCHEMA_OF_BYTES);
        let style = Style::parse(r##"{ "style": "t", "palette": { "ink": "#202020" }, "materials": { "painted": { "color": "#d4a688", "roughness": 0.6 } } }"##).unwrap();
        let model = build(SCHEMA_PERSON_EXAMPLE, &BuildParams::new(&style)).unwrap_or_else(|e| panic!("the person example does not build: {e:?}"));
        assert_eq!(model.open_edges, 0, "the person example is not closed");
        let rig = model.rig.as_ref().expect("the person example is rigged");
        assert_eq!(rig.bones.len(), 19, "18 body bones + jaw");
        assert!(rig.find("jaw").is_some(), "jaw bone present");
        assert_eq!(model.lods.len(), 3, "LOD0 + 0.5 + 0.25");
        for (lvl, lod) in model.lods.iter().enumerate() {
            assert!(lod.is_watertight(), "LOD{lvl} watertight");
            assert_eq!(lod.weights.len(), lod.positions.len(), "LOD{lvl} skinned");
            assert!(lod.weights.iter().all(|w| w.iter().map(|&b| u16::from(b)).sum::<u16>() == 255), "LOD{lvl} weights sum to 255");
        }
    }
}
