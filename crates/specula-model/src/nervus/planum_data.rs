//! JSON codec for [`super::planum::Plan`] (PART4_EXIT Row 12) and species-agnostic
//! data-driven body generator (`BodyPlanData` -> `Skeleton` -> `Nodes` -> pure-quad mesh +
//! Catmull-Clark subdivision -> analytic skinning, PART4_EXIT Row 11).
//!
//! Nothing in this module names any species, body part, side count, or digit count: humans,
//! quadrupeds, and resized variants all run through the exact same stages driven purely by JSON.

use std::collections::BTreeMap;
use std::fmt;

use specula_core::hash::StableHasher;
use specula_core::numerus::{NotMeasured, Unit};
use specula_core::Json;

use super::planum::{self, Chain, Digit, Feature, Order, Plan, Point, Symmetry};
use super::sectio::{Skeleton, SkeletonBone};
use super::vinculum::{
    Age, Asked, Compared, Count, Extension, Kind, Licence, Node, Number, RangeKind, Ranged,
    Sample, Sexes, Size, Source, SourceRange, Statistic, Sum, Target, Twin,
};
use crate::dmath;
use crate::math3::{self, V3};
use crate::mesh::{MeshData, Part};
use crate::rig::{Bone as RigBone, Rig, MAX_BONES};
use crate::shape::{canon, quantize, Rgba, Shape, TAG_FACE};

/// Half-grid columns on the `+X` side of a generic trunk (`0` = top midline, `8` = bottom midline).
const TRUNK_COLS: usize = 9;
const TRUNK_AZ: [f64; TRUNK_COLS] = [0.0, 22.5, 45.0, 67.5, 90.0, 112.5, 135.0, 157.5, 180.0];

/// Built-in data-driven body plans embedded at compile time (`exemplaria/plans/<name>.plan.json`).
pub const BUILTIN_PLANS: &[(&str, &str)] = &[
    ("wolf", include_str!("../../../../exemplaria/plans/wolf.plan.json")),
];

/// Safety ceilings on data-driven [`BodyPlanData`] inputs (recipes are agent-written).
pub const MAX_PLAN_TRUNK_SECTIONS: usize = 256;
pub const MAX_PLAN_BRANCHES: usize = 64;
pub const MAX_PLAN_BRANCH_STATIONS: usize = 128;
pub const MAX_PLAN_SPHERES: usize = 64;
pub const MAX_PLAN_POSES: usize = 64;
pub const MAX_PLAN_MASSES: usize = 32;
/// Allowed finite scale multiplier range for `BodyPlanData::scales` (must be positive so winding
/// never flips and sizes stay bounded).
pub const MIN_PLAN_SCALE: f64 = 0.01;
pub const MAX_PLAN_SCALE: f64 = 100.0;

/// Looks up an embedded built-in plan by its normalized bare name (e.g. `"wolf"`).
pub fn builtin_plan(name: &str) -> Option<&'static str> {
    BUILTIN_PLANS.iter().find(|(n, _)| *n == name).map(|(_, text)| *text)
}

/// Validates and normalizes a plan file reference (`"plans/<name>.plan.json"`, `"<name>.plan.json"`,
/// `"<name>.plan"`, or `"<name>"`) into its bare ASCII identifier stem. Refuses absolute paths,
/// backslashes, colons, `..`, nested directories, or unsafe characters.
pub fn normalize_plan_ref(raw: &str) -> Result<String, &'static str> {
    if raw.is_empty() || raw.len() > 128 {
        return Err("plan file must be 1..=128 characters");
    }
    if raw.starts_with('/') || raw.contains('\\') || raw.contains(':') || raw.contains("..") {
        return Err("plan file must be '<name>' or 'plans/<name>.plan.json' without path traversal");
    }
    let rest = raw.strip_prefix("plans/").unwrap_or(raw);
    if rest.contains('/') {
        return Err("plan file must be '<name>', '<name>.plan.json', or 'plans/<name>.plan.json'");
    }
    let stem = rest
        .strip_suffix(".plan.json")
        .or_else(|| rest.strip_suffix(".plan"))
        .or_else(|| rest.strip_suffix(".json"))
        .unwrap_or(rest);
    if stem.is_empty()
        || stem.starts_with('.')
        || !stem.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err("plan name may contain only ASCII letters, digits, '_' and '-'");
    }
    Ok(stem.to_owned())
}

/// Structured error for JSON plan codecs and species-agnostic body builds.
#[derive(Clone, Debug, PartialEq)]
pub enum PlanDataError {
    Json(String),
    Field { path: String, why: String },
    Plan(planum::Refused),
    Skeleton(NotMeasured),
    UnknownBone { name: String },
    UnknownPose { name: String },
    InvalidPatch { branch: String, why: String },
}

impl fmt::Display for PlanDataError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PlanDataError::Json(msg) => write!(f, "plan JSON parse: {msg}"),
            PlanDataError::Field { path, why } => write!(f, "plan JSON field '{path}': {why}"),
            PlanDataError::Plan(r) => write!(f, "plan emit: {r}"),
            PlanDataError::Skeleton(e) => write!(f, "plan skeleton: {e:?}"),
            PlanDataError::UnknownBone { name } => write!(f, "plan references unknown bone '{name}'"),
            PlanDataError::UnknownPose { name } => write!(f, "plan has no pose named '{name}'"),
            PlanDataError::InvalidPatch { branch, why } => write!(f, "branch '{branch}' patch invalid: {why}"),
        }
    }
}

impl std::error::Error for PlanDataError {}

// =================================================================================================
// Part 1: Lossless bit-exact JSON codec for `nervus::planum::Plan` (Row 12)

/// Serializes a [`Plan`] to deterministic JSON (`specula_core::Json` round-trips every finite `f64`
/// bit for bit).
pub fn plan_to_json(plan: &Plan) -> Json {
    let mut pairs = vec![
        ("symmetry", symmetry_to_json(&plan.symmetry)),
        ("chains", Json::arr(plan.chains.iter().map(chain_to_json))),
        ("features", Json::arr(plan.features.iter().map(feature_to_json))),
        ("orders", Json::arr(plan.orders.iter().map(order_to_json))),
    ];
    if let Some(rows) = plan.rows {
        pairs.push(("rows", Json::Str(rows.code().to_owned())));
    }
    Json::obj(pairs)
}

/// Serializes a [`Plan`] to a compact deterministic JSON string.
pub fn plan_to_json_string(plan: &Plan) -> String {
    plan_to_json(plan).to_string()
}

/// Deserializes a [`Plan`] from JSON.
pub fn plan_from_json(j: &Json) -> Result<Plan, PlanDataError> {
    let symmetry = match j.get("symmetry") {
        Some(v) => symmetry_from_json(v, "symmetry")?,
        None => Symmetry::None,
    };
    let chains = match j.get("chains") {
        Some(v) => arr_of(v, "chains", chain_from_json)?,
        None => Vec::new(),
    };
    let features = match j.get("features") {
        Some(v) => arr_of(v, "features", feature_from_json)?,
        None => Vec::new(),
    };
    let orders = match j.get("orders") {
        Some(v) => arr_of(v, "orders", order_from_json)?,
        None => Vec::new(),
    };
    let rows = match j.get("rows") {
        None | Some(Json::Null) => None,
        Some(v) => Some(sexes_from_json(v, "rows")?),
    };
    Ok(Plan { symmetry, chains, features, orders, rows })
}

/// Parses a JSON string into a [`Plan`].
pub fn plan_from_json_str(text: &str) -> Result<Plan, PlanDataError> {
    let j = Json::parse(text).map_err(|e| PlanDataError::Json(e.to_string()))?;
    plan_from_json(&j)
}

/// Parses a JSON [`Plan`] and emits its nodes against `skel` and `base_nodes` via [`planum::emit`].
pub fn emit_from_json(text: &str, skel: &Skeleton, base_nodes: &[Node]) -> Result<Vec<Node>, PlanDataError> {
    let plan = plan_from_json_str(text)?;
    planum::emit(&plan, skel, base_nodes).map_err(PlanDataError::Plan)
}

/// Deterministic content hash over a slice of emitted [`Node`]s (every coordinate, direction,
/// parent, twin, target, and number hashed in bit-exact order).
pub fn hash_nodes(nodes: &[Node]) -> u64 {
    let mut h = StableHasher::new();
    h.write_u64(nodes.len() as u64);
    for n in nodes {
        h.write_str(&n.name);
        h.write_u8(kind_tag(n.kind));
        h.write_str(&n.bone);
        h.write_u64(n.t.to_bits());
        for v in n.offset {
            h.write_u64(v.to_bits());
        }
        for v in n.direction {
            h.write_u64(v.to_bits());
        }
        match &n.target {
            Target::Own => h.write_u8(0),
            Target::Any => h.write_u8(1),
            Target::Parts(ps) => {
                h.write_u8(2);
                h.write_u64(ps.len() as u64);
                for p in ps {
                    h.write_str(p);
                }
            }
        }
        match &n.twin {
            Twin::None => h.write_u8(0),
            Twin::Of(s) => {
                h.write_u8(1);
                h.write_str(s);
            }
        }
        match n.asked {
            Asked::Point(p) => {
                h.write_u8(0);
                for v in p {
                    h.write_u64(v.to_bits());
                }
            }
            Asked::Distance(d) => {
                h.write_u8(1);
                h.write_u64(d.to_bits());
            }
            Asked::Ray => h.write_u8(2),
        }
        h.write_u8(u8::from(n.numbers_only));
        if let Some(p) = &n.parent {
            h.write_u8(1);
            h.write_str(p);
        } else {
            h.write_u8(0);
        }
        h.write_u64(n.numbers.len() as u64);
        for num in &n.numbers {
            h.write_str(&num.name);
            h.write_u64(num.value.to_bits());
            h.write_str(num.unit.name());
        }
    }
    h.finish()
}

fn kind_tag(k: Kind) -> u8 {
    match k {
        Kind::Joint => 0,
        Kind::Station => 1,
        Kind::Place => 2,
        Kind::Landmark => 3,
        Kind::Extreme => 4,
    }
}

fn symmetry_to_json(sym: &Symmetry) -> Json {
    match sym {
        Symmetry::None => Json::obj([("kind", Json::Str("none".into()))]),
        Symmetry::Mirror { normal, sides } => Json::obj([
            ("kind", Json::Str("mirror".into())),
            ("normal", vec3_to_json(*normal)),
            ("sides", Json::arr([Json::Str(sides[0].clone()), Json::Str(sides[1].clone())])),
        ]),
        Symmetry::Turn { axis, words } => Json::obj([
            ("kind", Json::Str("turn".into())),
            ("axis", vec3_to_json(*axis)),
            ("words", Json::arr(words.iter().cloned().map(Json::Str))),
        ]),
    }
}

fn symmetry_from_json(j: &Json, path: &str) -> Result<Symmetry, PlanDataError> {
    match req_str(j, "kind", path)? {
        "none" => Ok(Symmetry::None),
        "mirror" => {
            let normal = req_vec3(j, "normal", path)?;
            let sides_v = req_str_arr(j, "sides", path)?;
            if sides_v.len() != 2 {
                return Err(err(path, "mirror.sides must have 2 strings"));
            }
            Ok(Symmetry::Mirror { normal, sides: [sides_v[0].clone(), sides_v[1].clone()] })
        }
        "turn" => Ok(Symmetry::Turn {
            axis: req_vec3(j, "axis", path)?,
            words: req_str_arr(j, "words", path)?,
        }),
        other => Err(err(path, &format!("unknown symmetry kind '{other}'"))),
    }
}

fn chain_to_json(c: &Chain) -> Json {
    Json::obj([
        ("name", Json::Str(c.name.clone())),
        ("parent", Json::Str(c.parent.clone())),
        ("target", target_to_json(&c.target)),
        ("digits", Json::arr(c.digits.iter().map(digit_to_json))),
        ("numbers", Json::arr(c.numbers.iter().map(number_to_json))),
        ("numbers_only", Json::Bool(c.numbers_only)),
        ("twinned", Json::Bool(c.twinned)),
    ])
}

fn chain_from_json(j: &Json, path: &str) -> Result<Chain, PlanDataError> {
    Ok(Chain {
        name: req_str(j, "name", path)?.to_owned(),
        parent: req_str(j, "parent", path)?.to_owned(),
        target: target_from_json(req_val(j, "target", path)?, &format!("{path}.target"))?,
        digits: arr_of(req_val(j, "digits", path)?, &format!("{path}.digits"), digit_from_json)?,
        numbers: opt_arr_of(j.get("numbers"), &format!("{path}.numbers"), number_from_json)?,
        numbers_only: opt_bool(j, "numbers_only", false),
        twinned: opt_bool(j, "twinned", false),
    })
}

fn digit_to_json(d: &Digit) -> Json {
    Json::obj([
        ("name", Json::Str(d.name.clone())),
        ("joints", Json::arr(d.joints.iter().map(point_to_json))),
    ])
}

fn digit_from_json(j: &Json, path: &str) -> Result<Digit, PlanDataError> {
    Ok(Digit {
        name: req_str(j, "name", path)?.to_owned(),
        joints: arr_of(req_val(j, "joints", path)?, &format!("{path}.joints"), point_from_json)?,
    })
}

fn feature_to_json(f: &Feature) -> Json {
    Json::obj([
        ("name", Json::Str(f.name.clone())),
        ("parent", Json::Str(f.parent.clone())),
        ("target", target_to_json(&f.target)),
        ("points", Json::arr(f.points.iter().map(point_to_json))),
        ("numbers", Json::arr(f.numbers.iter().map(number_to_json))),
        ("numbers_only", Json::Bool(f.numbers_only)),
        ("twinned", Json::Bool(f.twinned)),
    ])
}

fn feature_from_json(j: &Json, path: &str) -> Result<Feature, PlanDataError> {
    Ok(Feature {
        name: req_str(j, "name", path)?.to_owned(),
        parent: req_str(j, "parent", path)?.to_owned(),
        target: target_from_json(req_val(j, "target", path)?, &format!("{path}.target"))?,
        points: arr_of(req_val(j, "points", path)?, &format!("{path}.points"), point_from_json)?,
        numbers: opt_arr_of(j.get("numbers"), &format!("{path}.numbers"), number_from_json)?,
        numbers_only: opt_bool(j, "numbers_only", false),
        twinned: opt_bool(j, "twinned", false),
    })
}

fn point_to_json(p: &Point) -> Json {
    let mut pairs = vec![
        ("name", Json::Str(p.name.clone())),
        ("kind", Json::Str(kind_name(p.kind).into())),
        ("t", Json::Num(p.t)),
        ("offset", vec2_to_json(p.offset)),
        ("direction", vec3_to_json(p.direction)),
    ];
    if !p.numbers.is_empty() {
        pairs.push(("numbers", Json::arr(p.numbers.iter().map(number_to_json))));
    }
    Json::obj(pairs)
}

fn point_from_json(j: &Json, path: &str) -> Result<Point, PlanDataError> {
    Ok(Point {
        name: req_str(j, "name", path)?.to_owned(),
        kind: kind_from_str(req_str(j, "kind", path)?, path)?,
        t: req_f64(j, "t", path)?,
        offset: req_vec2(j, "offset", path)?,
        direction: req_vec3(j, "direction", path)?,
        numbers: opt_arr_of(j.get("numbers"), &format!("{path}.numbers"), number_from_json)?,
    })
}

fn order_to_json(o: &Order) -> Json {
    Json::obj([
        ("axis", vec3_to_json(o.axis)),
        ("names", Json::arr(o.names.iter().cloned().map(Json::Str))),
    ])
}

fn order_from_json(j: &Json, path: &str) -> Result<Order, PlanDataError> {
    Ok(Order {
        axis: req_vec3(j, "axis", path)?,
        names: req_str_arr(j, "names", path)?,
    })
}

fn kind_name(k: Kind) -> &'static str {
    match k {
        Kind::Joint => "joint",
        Kind::Station => "station",
        Kind::Place => "place",
        Kind::Landmark => "landmark",
        Kind::Extreme => "extreme",
    }
}

fn kind_from_str(s: &str, path: &str) -> Result<Kind, PlanDataError> {
    match s {
        "joint" => Ok(Kind::Joint),
        "station" => Ok(Kind::Station),
        "place" => Ok(Kind::Place),
        "landmark" => Ok(Kind::Landmark),
        "extreme" => Ok(Kind::Extreme),
        _ => Err(err(path, &format!("unknown node kind '{s}'"))),
    }
}

fn target_to_json(t: &Target) -> Json {
    match t {
        Target::Own => Json::Str("own".into()),
        Target::Any => Json::Str("any".into()),
        Target::Parts(ps) => Json::obj([("parts", Json::arr(ps.iter().cloned().map(Json::Str)))]),
    }
}

fn target_from_json(j: &Json, path: &str) -> Result<Target, PlanDataError> {
    if let Some(s) = j.as_str() {
        return match s {
            "own" => Ok(Target::Own),
            "any" => Ok(Target::Any),
            _ => Err(err(path, &format!("unknown target '{s}'"))),
        };
    }
    Ok(Target::Parts(req_str_arr(j, "parts", path)?))
}

fn unit_from_str(s: &str, path: &str) -> Result<Unit, PlanDataError> {
    match s {
        "ratio" => Ok(Unit::Ratio),
        "count" => Ok(Unit::Count),
        "m" => Ok(Unit::M),
        "m2" => Ok(Unit::M2),
        "m3" => Ok(Unit::M3),
        "kg" => Ok(Unit::Kg),
        "yr" => Ok(Unit::Year),
        "s" => Ok(Unit::Second),
        "deg" => Ok(Unit::Deg),
        "rad" => Ok(Unit::Rad),
        "px" => Ok(Unit::Pixel),
        _ => Err(err(path, &format!("unknown unit '{s}'"))),
    }
}

fn source_to_json(s: &Source) -> Json {
    match s {
        Source::Corpus(id) => Json::obj([("kind", Json::Str("corpus".into())), ("id", Json::Str(id.clone()))]),
        Source::Filed(id) => Json::obj([("kind", Json::Str("filed".into())), ("id", Json::Str(id.clone()))]),
        Source::Engine => Json::obj([("kind", Json::Str("engine".into()))]),
    }
}

fn source_from_json(j: &Json, path: &str) -> Result<Source, PlanDataError> {
    match req_str(j, "kind", path)? {
        "corpus" => Ok(Source::Corpus(req_str(j, "id", path)?.to_owned())),
        "filed" => Ok(Source::Filed(req_str(j, "id", path)?.to_owned())),
        "engine" => Ok(Source::Engine),
        other => Err(err(path, &format!("unknown source kind '{other}'"))),
    }
}

fn number_to_json(n: &Number) -> Json {
    let mut pairs = vec![
        ("name", Json::Str(n.name.clone())),
        ("value", Json::Num(n.value)),
        ("unit", Json::Str(n.unit.name().into())),
        ("source", source_to_json(&n.source)),
    ];
    if !matches!(n.range, SourceRange::NotSourced) {
        pairs.push(("range", range_to_json(&n.range)));
    }
    if let Some(s) = &n.sample {
        pairs.push(("sample", sample_to_json(s)));
    }
    if !n.compared.is_empty() {
        pairs.push(("compared", Json::arr(n.compared.iter().map(compared_to_json))));
    }
    if let Some(ext) = &n.extension {
        pairs.push((
            "extension",
            Json::obj([
                ("rows", Json::Str(ext.rows.code().into())),
                ("rule", Json::Str(ext.rule.clone())),
            ]),
        ));
    }
    Json::obj(pairs)
}

fn number_from_json(j: &Json, path: &str) -> Result<Number, PlanDataError> {
    let name = req_str(j, "name", path)?.to_owned();
    let value = req_f64(j, "value", path)?;
    let unit = unit_from_str(req_str(j, "unit", path)?, path)?;
    let source = source_from_json(req_val(j, "source", path)?, &format!("{path}.source"))?;
    let range = match j.get("range") {
        None | Some(Json::Null) => SourceRange::NotSourced,
        Some(v) => range_from_json(v, &format!("{path}.range"))?,
    };
    let sample = match j.get("sample") {
        None | Some(Json::Null) => None,
        Some(v) => Some(sample_from_json(v, &format!("{path}.sample"))?),
    };
    let compared = opt_arr_of(j.get("compared"), &format!("{path}.compared"), compared_from_json)?;
    let extension = match j.get("extension") {
        None | Some(Json::Null) => None,
        Some(v) => Some(Extension {
            rows: sexes_from_json(req_val(v, "rows", &format!("{path}.extension"))?, &format!("{path}.extension.rows"))?,
            rule: req_str(v, "rule", &format!("{path}.extension"))?.to_owned(),
        }),
    };
    Ok(Number { name, value, unit, source, range, sample, compared, extension })
}

fn range_to_json(r: &SourceRange) -> Json {
    match r {
        SourceRange::NotSourced => Json::obj([("kind", Json::Str("not_sourced".into()))]),
        SourceRange::Unresolved { item } => {
            Json::obj([("kind", Json::Str("unresolved".into())), ("item", Json::Str(item.clone()))])
        }
        SourceRange::Owed { item } => {
            Json::obj([("kind", Json::Str("owed".into())), ("item", Json::Str(item.clone()))])
        }
        SourceRange::Range(rg) => {
            let mut pairs = vec![
                ("kind", Json::Str("range".into())),
                (
                    "range_kind",
                    match &rg.kind {
                        RangeKind::Human { sample } => {
                            Json::obj([("kind", Json::Str("human".into())), ("sample", Json::Str(sample.clone()))])
                        }
                        RangeKind::Spread { points } => {
                            Json::obj([("kind", Json::Str("spread".into())), ("points", Json::Num(f64::from(*points)))])
                        }
                    },
                ),
                ("least", Json::Num(rg.least)),
                ("most", Json::Num(rg.most)),
                ("source", Json::Str(rg.source.clone())),
                ("sample", sample_to_json(&rg.sample)),
            ];
            if let Some(sum) = &rg.sum {
                pairs.push((
                    "sum",
                    Json::obj([
                        ("name", Json::Str(sum.name.clone())),
                        ("terms", Json::arr(sum.terms.iter().cloned().map(Json::Str))),
                        ("value", Json::Num(sum.value)),
                        ("unit", Json::Str(sum.unit.name().into())),
                    ]),
                ));
            }
            Json::obj(pairs)
        }
    }
}

fn range_from_json(j: &Json, path: &str) -> Result<SourceRange, PlanDataError> {
    match req_str(j, "kind", path)? {
        "not_sourced" => Ok(SourceRange::NotSourced),
        "unresolved" => Ok(SourceRange::Unresolved { item: req_str(j, "item", path)?.to_owned() }),
        "owed" => Ok(SourceRange::Owed { item: req_str(j, "item", path)?.to_owned() }),
        "range" => {
            let rk = req_val(j, "range_kind", path)?;
            let kind = match req_str(rk, "kind", &format!("{path}.range_kind"))? {
                "human" => RangeKind::Human {
                    sample: req_str(rk, "sample", &format!("{path}.range_kind"))?.to_owned(),
                },
                "spread" => RangeKind::Spread { points: req_u32(rk, "points", &format!("{path}.range_kind"))? },
                other => return Err(err(path, &format!("unknown range_kind '{other}'"))),
            };
            let sum = match j.get("sum") {
                None | Some(Json::Null) => None,
                Some(sv) => {
                    let sp = format!("{path}.sum");
                    Some(Sum {
                        name: req_str(sv, "name", &sp)?.to_owned(),
                        terms: req_str_arr(sv, "terms", &sp)?,
                        value: req_f64(sv, "value", &sp)?,
                        unit: unit_from_str(req_str(sv, "unit", &sp)?, &sp)?,
                    })
                }
            };
            Ok(SourceRange::Range(Ranged {
                kind,
                least: req_f64(j, "least", path)?,
                most: req_f64(j, "most", path)?,
                source: req_str(j, "source", path)?.to_owned(),
                sample: sample_from_json(req_val(j, "sample", path)?, &format!("{path}.sample"))?,
                sum,
            }))
        }
        other => Err(err(path, &format!("unknown range kind '{other}'"))),
    }
}

fn sample_to_json(s: &Sample) -> Json {
    let size = match s.size {
        Size::BySex { men, women } => Json::obj([
            ("kind", Json::Str("by_sex".into())),
            ("men", count_to_json(men)),
            ("women", count_to_json(women)),
        ]),
        Size::Pooled { n } => Json::obj([("kind", Json::Str("pooled".into())), ("n", Json::Num(f64::from(n)))]),
        Size::NoPeople => Json::obj([("kind", Json::Str("no_people".into()))]),
    };
    let age = match &s.age {
        Age::Years { least, most } => Json::obj([
            ("kind", Json::Str("years".into())),
            ("least", Json::Num(f64::from(*least))),
            ("most", Json::Num(f64::from(*most))),
        ]),
        Age::Said(text) => Json::obj([("kind", Json::Str("said".into())), ("text", Json::Str(text.clone()))]),
        Age::NotGiven => Json::obj([("kind", Json::Str("not_given".into()))]),
    };
    Json::obj([
        ("study", Json::Str(s.study.clone())),
        ("population", Json::Str(s.population.clone())),
        ("sex", Json::Str(s.sex.code().into())),
        ("size", size),
        ("age", age),
        ("statistic", Json::Str(s.statistic.code().into())),
        ("licence", Json::Str(s.licence.code().into())),
    ])
}

fn sample_from_json(j: &Json, path: &str) -> Result<Sample, PlanDataError> {
    let sv = req_val(j, "size", path)?;
    let sp = format!("{path}.size");
    let size = match req_str(sv, "kind", &sp)? {
        "by_sex" => Size::BySex {
            men: count_from_json(req_val(sv, "men", &sp)?, &format!("{sp}.men"))?,
            women: count_from_json(req_val(sv, "women", &sp)?, &format!("{sp}.women"))?,
        },
        "pooled" => Size::Pooled { n: req_u32(sv, "n", &sp)? },
        "no_people" => Size::NoPeople,
        other => return Err(err(&sp, &format!("unknown size kind '{other}'"))),
    };
    let av = req_val(j, "age", path)?;
    let ap = format!("{path}.age");
    let age = match req_str(av, "kind", &ap)? {
        "years" => Age::Years { least: req_u32(av, "least", &ap)?, most: req_u32(av, "most", &ap)? },
        "said" => Age::Said(req_str(av, "text", &ap)?.to_owned()),
        "not_given" => Age::NotGiven,
        other => return Err(err(&ap, &format!("unknown age kind '{other}'"))),
    };
    let statistic = match req_str(j, "statistic", path)? {
        "measured_mean" => Statistic::MeasuredMean,
        "design_value" => Statistic::DesignValue,
        "dummy_specification" => Statistic::DummySpecification,
        "clay_point" => Statistic::ClayPoint,
        other => return Err(err(path, &format!("unknown statistic '{other}'"))),
    };
    let licence = match req_str(j, "licence", path)? {
        "public_domain" => Licence::PublicDomain,
        "cc_by" => Licence::CcBy,
        "unclear_used" => Licence::UnclearUsed,
        "non_commercial" => Licence::NonCommercial,
        other => return Err(err(path, &format!("unknown licence '{other}'"))),
    };
    Ok(Sample {
        study: req_str(j, "study", path)?.to_owned(),
        population: req_str(j, "population", path)?.to_owned(),
        sex: sexes_from_json(req_val(j, "sex", path)?, &format!("{path}.sex"))?,
        size,
        age,
        statistic,
        licence,
    })
}

fn count_to_json(c: Count) -> Json {
    match c {
        Count::Of(n) => Json::Num(f64::from(n)),
        Count::NotGiven => Json::Str("not_given".into()),
        Count::Absent => Json::Str("absent".into()),
    }
}

fn count_from_json(j: &Json, path: &str) -> Result<Count, PlanDataError> {
    if let Some(n) = j.as_u64() {
        return Ok(Count::Of(n as u32));
    }
    match j.as_str() {
        Some("not_given") => Ok(Count::NotGiven),
        Some("absent") => Ok(Count::Absent),
        _ => Err(err(path, "expected integer, 'not_given', or 'absent'")),
    }
}

fn sexes_from_json(j: &Json, path: &str) -> Result<Sexes, PlanDataError> {
    match j.as_str() {
        Some("men") => Ok(Sexes::Men),
        Some("women") => Ok(Sexes::Women),
        Some("both") => Ok(Sexes::Both),
        _ => Err(err(path, "expected 'men', 'women', or 'both'")),
    }
}

fn compared_to_json(c: &Compared) -> Json {
    Json::obj([
        ("source", Json::Str(c.source.clone())),
        ("sample", sample_to_json(&c.sample)),
        ("reads", Json::Num(c.reads)),
        ("unit", Json::Str(c.unit.name().into())),
        ("note", Json::Str(c.note.clone())),
    ])
}

fn compared_from_json(j: &Json, path: &str) -> Result<Compared, PlanDataError> {
    Ok(Compared {
        source: req_str(j, "source", path)?.to_owned(),
        sample: sample_from_json(req_val(j, "sample", path)?, &format!("{path}.sample"))?,
        reads: req_f64(j, "reads", path)?,
        unit: unit_from_str(req_str(j, "unit", path)?, path)?,
        note: req_str(j, "note", path)?.to_owned(),
    })
}

// =================================================================================================
// Part 2: Species-Agnostic Data-Driven Body Pipeline (Row 11)

/// One bone in a data-driven [`BodyPlanData`] skeleton.
#[derive(Clone, Debug, PartialEq)]
pub struct BoneDef {
    pub name: String,
    pub parent: Option<String>,
    pub head: [f64; 3],
    pub tail: [f64; 3],
    pub mirror: bool,
    pub scale_group: String,
}

/// One cross-section station along a data-driven trunk tube (back `-Z` to front `+Z`).
#[derive(Clone, Debug, PartialEq)]
pub struct SectionDef {
    pub center: [f64; 3],
    pub rx: f64,
    pub ry_up: f64,
    pub ry_dn: f64,
    pub square: f64,
    pub color_top: Rgba,
    pub color_bottom: Rgba,
    pub role_top: Option<String>,
    pub role_bottom: Option<String>,
    pub weights: Vec<(String, f64)>,
    pub scale_group: String,
    /// Optional C11 dorsal spine / withers / neck crest ridge lift (`-0.5..=0.8`, default `0.0`).
    pub dorsal_crest: f64,
    /// Optional C11 ventral sternum / thoracic keel depth (`-0.5..=0.8`, default `0.0`).
    pub ventral_keel: f64,
    /// Optional C11 abdominal / flank tuck (`-0.5..=0.8`, default `0.0`).
    pub flank_tuck: f64,
    /// Optional C11 upper-lateral scapula / deltoid flare (`-0.5..=0.8`, default `0.0`).
    pub shoulder_flare: f64,
    /// Optional C11 upper-lateral gluteus / biceps femoris haunch fullness (`-0.5..=0.8`, default `0.0`).
    pub haunch_swell: f64,
    /// Optional traced Fourier polar harmonic cross-section modulation (`rho(theta)` on `0..180°`).
    pub harmonics: Option<crate::vestigium::HarmonicProfile>,
}

/// Optional openable mouth crease on the front of a trunk (splits lower columns onto `jaw_bone`).
#[derive(Clone, Debug, PartialEq)]
pub struct MouthDef {
    pub jaw_bone: String,
    pub row_start: usize,
    pub row_end: usize,
    pub split_col: usize,
    pub crease_depth: f64,
    pub oral_color: Rgba,
    pub role: Option<String>,
}

/// Where a [`BranchDef`] grafts onto the trunk or stands as a separate closed part.
#[derive(Clone, Debug, PartialEq)]
pub enum Attach {
    /// Grafted onto a `row_span x col_span` quad patch on the `+X` half-trunk (`1 <= col_start`,
    /// `col_start + col_span <= TRUNK_COLS - 2`).
    Patch { row_start: usize, col_start: usize, row_span: usize, col_span: usize },
    /// Continues seamlessly from the back (`false`) or front (`true`) end of the trunk.
    End { front: bool },
}

/// One ring along a grafted branch tube.
#[derive(Clone, Debug, PartialEq)]
pub struct BranchStation {
    pub center: [f64; 3],
    pub ru: f64,
    pub rv: f64,
    pub color: Option<Rgba>,
    pub role: Option<String>,
    pub weights: Vec<(String, f64)>,
    /// Optional asymmetric `+u` (cranial/anterior) half-radius override (defaults to `ru`).
    pub ru_front: Option<f64>,
    /// Optional asymmetric `-u` (caudal/posterior) half-radius override (defaults to `ru`).
    pub ru_back: Option<f64>,
    /// Optional local `[du, dv]` muscle-belly center offset in the station's `(cur_u, cur_v)` plane.
    pub muscle_offset: [f64; 2],
    /// Optional traced Fourier polar harmonic cross-section modulation (`rho(ang)` on `0..360°`).
    pub harmonics: Option<crate::vestigium::HarmonicProfile>,
}

/// Optional distal digit extrusions (e.g. 4 toes on a `2x3` paw patch).
#[derive(Clone, Debug, PartialEq)]
pub struct DigitsDef {
    pub length: f64,
    pub radius: f64,
    pub spread: f64,
    pub direction: [f64; 3],
    pub color: Option<Rgba>,
    pub role: Option<String>,
    pub weights: Vec<(String, f64)>,
}

/// A grafted pure-quad branch (limb, tail, ear, horn, wing, etc.) described purely in data.
#[derive(Clone, Debug, PartialEq)]
pub struct BranchDef {
    pub name: String,
    pub mirror: bool,
    pub attach: Attach,
    pub scale_group: String,
    pub default_color: Rgba,
    pub role: Option<String>,
    pub stations: Vec<BranchStation>,
    pub digits: Option<DigitsDef>,
    /// `"frame": "cranial"` on a patch branch: each station's `u` axis is the body's forward
    /// (`+Z`) laid flat on the station's plane, so `ru_front` is the cranial half-radius,
    /// `ru_back` the caudal one and `rv` the lateral one, whatever the patch's corners are. Left
    /// out (`false`), `u` points from the patch's centre to its first corner (`row_start`,
    /// `col_start`), as before.
    pub cranial_frame: bool,
}

/// A soft mass lying on a body (a shoulder blade with its muscles, an upper arm, a thigh): an
/// ellipsoid united with the surfaces it names. Each vertex of those surfaces that lies inside the
/// ellipsoid, or within its soft start of it, is pushed outward along its own radial ray (from its
/// trunk section's or branch station's centre) to where that ray leaves the ellipsoid, when that
/// is beyond the vertex; a mass met only further along the ray is not this vertex's. The push is scaled by how squarely
/// the ray meets the ellipsoid (`1 - d^2`, `d` the ray's distance from the centre in the
/// ellipsoid's own unit frame), so it falls to nothing at a grazing ray, and starts softly
/// (`blend`). A pushed vertex follows the mass's bones in the measure it moved (`follow`).
/// Masses only ever move vertices outward and never add any: the mesh's topology, closure and
/// triangle count are those of the plan without them.
#[derive(Clone, Debug, PartialEq)]
pub struct MassDef {
    pub name: String,
    pub center: [f64; 3],
    /// Direction of the long radius (any length; plan frame, before scales).
    pub axis: [f64; 3],
    /// `[along axis, across, lateral]` radii (metres at `overall = 1`): `lateral` lies along
    /// the body's `X` made square to `axis`, `across` is square to both.
    pub radii: [f64; 3],
    /// Width of the soft start, as a fraction of the smallest radius (`0.02..=1`, default `0.35`).
    pub blend: f64,
    /// How far a fully pushed vertex takes the mass's `weights` (`0..=1`, default `0.5`).
    pub follow: f64,
    /// `"trunk"` and/or names of patch branches whose stations the mass shapes.
    pub on: Vec<String>,
    pub weights: Vec<(String, f64)>,
    pub scale_group: String,
}

/// A separate closed polar-lathed sphere (e.g. eyeball with iris/pupil rings) attached to a bone.
#[derive(Clone, Debug, PartialEq)]
pub struct SpherePartDef {
    pub name: String,
    pub bone: String,
    pub center: [f64; 3],
    pub radius: f64,
    pub forward: [f64; 3],
    pub mirror: bool,
    pub scale_group: String,
    pub base_color: Rgba,
    pub iris_color: Rgba,
    pub pupil_color: Rgba,
    pub base_role: Option<String>,
    pub iris_role: Option<String>,
    pub pupil_role: Option<String>,
    pub iris_ratio: f64,
}

type BranchGroundProbe = (bool, String, Option<usize>, Vec<(D3, f64, f64)>, Option<(f64, f64, D3)>);
type ExpandedRig = (Rig, BTreeMap<String, usize>, Vec<usize>, Vec<SkeletonBone>);

/// Lightweight O(stations) geometry summary for subdiv-independent `ground_shift` parity between
/// [`build_rig_only`] / [`BodyPlanRigData::build_rig`] and [`build_body`] with zero mesh work.
#[derive(Clone, Debug, PartialEq)]
pub struct GroundProfile {
    /// `(center, ry_dn, scale_group)` for trunk sections.
    trunk: Vec<(D3, f64, String)>,
    /// `(is_end, scale_group, attach_row_mid, stations: Vec<(center, ru, rv)>, digits: Option<(len, rad, dir)>)`.
    branches: Vec<BranchGroundProbe>,
    /// Explicit ground Y from optional `"ground_y"` JSON field (recorded at `base_sy` Y scale).
    explicit_y: Option<f64>,
    /// `overall * height` at parse time so outer `scale`/`scales` overrides scale `explicit_y`.
    base_sy: f64,
}

impl Default for GroundProfile {
    fn default() -> Self {
        Self { trunk: Vec::new(), branches: Vec::new(), explicit_y: None, base_sy: 1.0 }
    }
}

fn validate_scales(scales: &BTreeMap<String, f64>) -> Result<(), PlanDataError> {
    for (k, &val) in scales {
        if !val.is_finite() || !(MIN_PLAN_SCALE..=MAX_PLAN_SCALE).contains(&val) {
            return Err(err(
                &format!("scales.{k}"),
                &format!("scale must be finite and within {MIN_PLAN_SCALE}..={MAX_PLAN_SCALE}"),
            ));
        }
    }
    Ok(())
}

fn parse_ground_y(j: &Json) -> Result<Option<f64>, PlanDataError> {
    match j.get("ground_y") {
        None | Some(Json::Null) => Ok(None),
        Some(v) => {
            let y = v
                .as_f64()
                .filter(|x| x.is_finite())
                .ok_or_else(|| err("ground_y", "expected finite number"))?;
            Ok(Some(y))
        }
    }
}

/// Lightweight rig-only slice of a [`BodyPlanData`] parsed with zero mesh/subdiv requirements.
#[derive(Clone, Debug, PartialEq)]
pub struct BodyPlanRigData {
    pub name: String,
    pub symmetry: Symmetry,
    pub scales: BTreeMap<String, f64>,
    pub bones: Vec<BoneDef>,
    pub tail_anchor: Option<[f64; 3]>,
    ground: GroundProfile,
}

impl BodyPlanRigData {
    /// Parses a [`BodyPlanRigData`] from JSON text (accepts either a full [`BodyPlanData`] or a
    /// compact rig-only `{name?, symmetry?, scales?, bones, tail_anchor?, ground_y?}` object).
    pub fn from_json_str(text: &str) -> Result<Self, PlanDataError> {
        let j = Json::parse(text).map_err(|e| PlanDataError::Json(e.to_string()))?;
        Self::from_json(&j)
    }

    /// Parses a [`BodyPlanRigData`] from a [`Json`] value.
    pub fn from_json(j: &Json) -> Result<Self, PlanDataError> {
        let name = j.get("name").and_then(Json::as_str).unwrap_or("body_plan").to_owned();
        let symmetry = match j.get("symmetry") {
            Some(v) => symmetry_from_json(v, "symmetry")?,
            None => Symmetry::Mirror { normal: [1.0, 0.0, 0.0], sides: ["_l".into(), "_r".into()] },
        };
        let mut scales = BTreeMap::new();
        if let Some(Json::Obj(pairs)) = j.get("scales") {
            for (k, v) in pairs {
                let val = v.as_f64().filter(|x| x.is_finite()).ok_or_else(|| err(&format!("scales.{k}"), "expected finite number"))?;
                scales.insert(k.clone(), val);
            }
        }
        validate_scales(&scales)?;
        let bones = arr_of(req_val(j, "bones", "root")?, "bones", bone_def_from_json)?;
        if bones.is_empty() || bones.len() > MAX_BONES {
            return Err(err("bones", &format!("bones must have 1..={MAX_BONES} entries")));
        }
        let tail_anchor = if let Some(Json::Arr(trunk)) = j.get("trunk") {
            trunk.first().and_then(|s| req_vec3(s, "center", "trunk[0]").ok())
        } else if j.get("tail_anchor").is_some() {
            Some(req_vec3(j, "tail_anchor", "root")?)
        } else {
            bones.iter().find(|b| b.scale_group == "tail").map(|b| b.head)
        };
        let explicit_y = parse_ground_y(j)?;
        let base_sy = scales.get("overall").copied().unwrap_or(1.0) * scales.get("height").copied().unwrap_or(1.0);
        let mut trunk_probes = Vec::new();
        let mut branch_probes = Vec::new();
        if explicit_y.is_none() {
            if let Some(Json::Arr(trunk)) = j.get("trunk") {
                if trunk.len() > MAX_PLAN_TRUNK_SECTIONS {
                    return Err(err("trunk", &format!("trunk has {} entries; at most {MAX_PLAN_TRUNK_SECTIONS}", trunk.len())));
                }
                for (i, sec) in trunk.iter().enumerate() {
                    let sp = format!("trunk[{i}]");
                    let center = req_vec3(sec, "center", &sp)?;
                    let ry_dn = req_f64(sec, "ry_dn", &sp)?;
                    let ventral_keel = opt_f64(sec, "ventral_keel", 0.0, &sp)?.clamp(-0.5, 0.8);
                    let flank_tuck = opt_f64(sec, "flank_tuck", 0.0, &sp)?.clamp(-0.5, 0.8);
                    let harm_dn = opt_harmonics(sec, &sp, true)?
                        .map_or(1.0, |h| h.eval_clamped(core::f64::consts::PI));
                    let eff_ry_dn = section_eff_ry_dn(ry_dn, ventral_keel, flank_tuck) * harm_dn;
                    let group = sec.get("scale_group").and_then(Json::as_str).unwrap_or("body").to_owned();
                    trunk_probes.push((center, eff_ry_dn, group));
                }
            }
            if let Some(Json::Arr(branches)) = j.get("branches") {
                if branches.len() > MAX_PLAN_BRANCHES {
                    return Err(err("branches", &format!("branches has {} entries; at most {MAX_PLAN_BRANCHES}", branches.len())));
                }
                for (i, br) in branches.iter().enumerate() {
                    let bp = format!("branches[{i}]");
                    let av = req_val(br, "attach", &bp)?;
                    let ap = format!("{bp}.attach");
                    let (is_end, attach_row) = match req_str(av, "kind", &ap)? {
                        "end" => (true, None),
                        "patch" => {
                            let rs = req_u32(av, "row_start", &ap)? as usize;
                            let rspan = req_u32(av, "row_span", &ap)? as usize;
                            (false, Some(rs + rspan / 2))
                        }
                        other => return Err(err(&ap, &format!("unknown attach kind '{other}'"))),
                    };
                    let group = br.get("scale_group").and_then(Json::as_str).unwrap_or("body").to_owned();
                    let st_val = req_val(br, "stations", &bp)?;
                    if let Json::Arr(st_arr) = st_val {
                        if st_arr.len() > MAX_PLAN_BRANCH_STATIONS {
                            return Err(err(&format!("{bp}.stations"), &format!("branch has {} stations; at most {MAX_PLAN_BRANCH_STATIONS}", st_arr.len())));
                        }
                    }
                    let stations = arr_of(st_val, &format!("{bp}.stations"), |sv, sp| {
                        let ru = req_f64(sv, "ru", sp)?;
                        let rv = req_f64(sv, "rv", sp)?;
                        let ru_f = opt_some_f64(sv, "ru_front", sp)?;
                        let ru_b = opt_some_f64(sv, "ru_back", sp)?;
                        let mo = opt_vec2(sv, "muscle_offset", [0.0, 0.0], sp)?;
                        let mo_r = (mo[0] * mo[0] + mo[1] * mo[1]).sqrt();
                        let eff_ru = ru.max(ru_f.unwrap_or(ru)).max(ru_b.unwrap_or(ru)) + mo_r;
                        let eff_rv = rv + mo_r;
                        Ok((req_vec3(sv, "center", sp)?, eff_ru, eff_rv))
                    })?;
                    let digits = match br.get("digits") {
                        None | Some(Json::Null) => None,
                        Some(dv) => {
                            let dp = format!("{bp}.digits");
                            Some((req_f64(dv, "length", &dp)?, req_f64(dv, "radius", &dp)?, req_vec3(dv, "direction", &dp)?))
                        }
                    };
                    branch_probes.push((is_end, group, attach_row, stations, digits));
                }
            }
        }
        let ground = GroundProfile { trunk: trunk_probes, branches: branch_probes, explicit_y, base_sy };
        Ok(Self { name, symmetry, scales, bones, tail_anchor, ground })
    }

    /// Extracts the [`Rig`] with zero mesh, subdivision, or node-emission work, using the exact
    /// same subdiv-independent ground shift as [`build_body`].
    pub fn build_rig(&self) -> Result<Rig, PlanDataError> {
        validate_scales(&self.scales)?;
        let ground_shift = analytical_ground_shift(&self.scales, &self.bones, self.tail_anchor, &self.ground);
        let (rig, _, _, _) = expand_rig(&self.symmetry, &self.scales, &self.bones, self.tail_anchor, ground_shift)?;
        Ok(rig)
    }
}

/// Complete species-agnostic body plan loaded from JSON.
#[derive(Clone, Debug, PartialEq)]
pub struct BodyPlanData {
    pub name: String,
    pub subdiv: u32,
    pub symmetry: Symmetry,
    pub scales: BTreeMap<String, f64>,
    pub bones: Vec<BoneDef>,
    pub trunk: Vec<SectionDef>,
    pub mouth: Option<MouthDef>,
    pub branches: Vec<BranchDef>,
    pub spheres: Vec<SpherePartDef>,
    /// Soft masses united with the trunk and named branches ([`MassDef`]).
    pub masses: Vec<MassDef>,
    pub plan: Plan,
    pub poses: BTreeMap<String, Vec<(String, [f64; 3])>>,
    pub ground_y: Option<f64>,
    /// The surface-detail tier and atlas size the recipe asked for (`surface_tier`,
    /// `atlas_size` on `body_plan`); read by the atlas baker, never by the mesh.
    pub surface: crate::knobs::SurfaceSpec,
    base_sy: f64,
}

impl BodyPlanData {
    /// Parses a [`BodyPlanData`] from JSON text.
    pub fn from_json_str(text: &str) -> Result<Self, PlanDataError> {
        let j = Json::parse(text).map_err(|e| PlanDataError::Json(e.to_string()))?;
        Self::from_json(&j)
    }

    /// Parses a [`BodyPlanData`] from a [`Json`] value.
    pub fn from_json(j: &Json) -> Result<Self, PlanDataError> {
        let name = req_str(j, "name", "root")?.to_owned();
        let subdiv = j.get("subdiv").and_then(Json::as_u64).unwrap_or(1).min(2) as u32;
        let symmetry = match j.get("symmetry") {
            Some(v) => symmetry_from_json(v, "symmetry")?,
            None => Symmetry::Mirror { normal: [1.0, 0.0, 0.0], sides: ["_l".into(), "_r".into()] },
        };
        let mut scales = BTreeMap::new();
        if let Some(Json::Obj(pairs)) = j.get("scales") {
            for (k, v) in pairs {
                let val = v.as_f64().filter(|x| x.is_finite()).ok_or_else(|| err(&format!("scales.{k}"), "expected finite number"))?;
                scales.insert(k.clone(), val);
            }
        }
        validate_scales(&scales)?;
        let bones = arr_of(req_val(j, "bones", "root")?, "bones", bone_def_from_json)?;
        let trunk = arr_of(req_val(j, "trunk", "root")?, "trunk", section_def_from_json)?;
        if trunk.len() < 3 {
            return Err(err("trunk", "need at least 3 trunk sections"));
        }
        let mouth = match j.get("mouth") {
            None | Some(Json::Null) => None,
            Some(v) => Some(mouth_def_from_json(v, "mouth")?),
        };
        let branches = opt_arr_of(j.get("branches"), "branches", branch_def_from_json)?;
        let spheres = opt_arr_of(j.get("spheres"), "spheres", sphere_def_from_json)?;
        let masses = opt_arr_of(j.get("masses"), "masses", mass_def_from_json)?;
        if masses.len() > MAX_PLAN_MASSES {
            return Err(err("masses", &format!("masses has {} entries; at most {MAX_PLAN_MASSES}", masses.len())));
        }
        for (i, ms) in masses.iter().enumerate() {
            for target in &ms.on {
                if target != "trunk" && !branches.iter().any(|b| &b.name == target && matches!(b.attach, Attach::Patch { .. })) {
                    return Err(err(&format!("masses[{i}].on"), &format!("'{target}' is neither \"trunk\" nor a patch branch's name")));
                }
            }
        }
        let plan = match j.get("plan") {
            None | Some(Json::Null) => Plan {
                symmetry: symmetry.clone(),
                chains: Vec::new(),
                features: Vec::new(),
                orders: Vec::new(),
                rows: None,
            },
            Some(v) => plan_from_json(v)?,
        };
        let mut poses = BTreeMap::new();
        if let Some(Json::Obj(pairs)) = j.get("poses") {
            for (pname, pv) in pairs {
                let rots = arr_of(pv, &format!("poses.{pname}"), |item, ip| {
                    Ok((req_str(item, "bone", ip)?.to_owned(), req_vec3(item, "deg", ip)?))
                })?;
                poses.insert(pname.clone(), rots);
            }
        }
        let ground_y = parse_ground_y(j)?;
        let base_sy = scales.get("overall").copied().unwrap_or(1.0) * scales.get("height").copied().unwrap_or(1.0);
        Ok(BodyPlanData { name, subdiv, symmetry, scales, bones, trunk, mouth, branches, spheres, masses, plan, poses, ground_y, surface: crate::knobs::SurfaceSpec::default(), base_sy })
    }

    fn ground_profile(&self) -> GroundProfile {
        if self.ground_y.is_some() {
            return GroundProfile { trunk: Vec::new(), branches: Vec::new(), explicit_y: self.ground_y, base_sy: self.base_sy };
        }
        let trunk = self
            .trunk
            .iter()
            .map(|s| {
                let harm_dn = s
                    .harmonics
                    .as_ref()
                    .map_or(1.0, |h| h.eval_clamped(core::f64::consts::PI));
                let eff = section_eff_ry_dn(s.ry_dn, s.ventral_keel.clamp(-0.5, 0.8), s.flank_tuck.clamp(-0.5, 0.8))
                    * harm_dn;
                (s.center, eff, s.scale_group.clone())
            })
            .collect();
        let branches = self
            .branches
            .iter()
            .map(|br| {
                let (is_end, attach_row) = match br.attach {
                    Attach::End { .. } => (true, None),
                    Attach::Patch { row_start, row_span, .. } => (false, Some(row_start + row_span / 2)),
                };
                let stations = br
                    .stations
                    .iter()
                    .map(|s| {
                        let mo_r = (s.muscle_offset[0] * s.muscle_offset[0] + s.muscle_offset[1] * s.muscle_offset[1]).sqrt();
                        let eff_ru = s.ru.max(s.ru_front.unwrap_or(s.ru)).max(s.ru_back.unwrap_or(s.ru)) + mo_r;
                        let eff_rv = s.rv + mo_r;
                        (s.center, eff_ru, eff_rv)
                    })
                    .collect();
                let digits = br.digits.as_ref().map(|d| (d.length, d.radius, d.direction));
                (is_end, br.scale_group.clone(), attach_row, stations, digits)
            })
            .collect();
        GroundProfile { trunk, branches, explicit_y: None, base_sy: self.base_sy }
    }

    fn scale_val(&self, key: &str) -> f64 {
        self.scales.get(key).copied().unwrap_or(1.0)
    }

    pub(crate) fn map_point(&self, p: D3, group: &str) -> D3 {
        map_point_with(&self.scales, &self.bones, self.trunk.first().map(|s| s.center), p, group)
    }

    /// Checks safety ceilings on counts and positive finite scales before building geometry.
    pub fn validate_limits(&self) -> Result<(), PlanDataError> {
        validate_scales(&self.scales)?;
        if let Some(gy) = self.ground_y {
            if !gy.is_finite() {
                return Err(err("ground_y", "expected finite number"));
            }
        }
        if self.bones.is_empty() || self.bones.len() > MAX_BONES {
            return Err(err("bones", &format!("bones must have 1..={MAX_BONES} entries")));
        }
        if self.trunk.len() < 3 || self.trunk.len() > MAX_PLAN_TRUNK_SECTIONS {
            return Err(err("trunk", &format!("trunk must have 3..={MAX_PLAN_TRUNK_SECTIONS} sections")));
        }
        if self.branches.len() > MAX_PLAN_BRANCHES {
            return Err(err("branches", &format!("branches has {} entries; at most {MAX_PLAN_BRANCHES}", self.branches.len())));
        }
        for (i, br) in self.branches.iter().enumerate() {
            if br.stations.is_empty() || br.stations.len() > MAX_PLAN_BRANCH_STATIONS {
                return Err(err(&format!("branches[{i}].stations"), &format!("branch '{}' must have 1..={MAX_PLAN_BRANCH_STATIONS} stations", br.name)));
            }
        }
        if self.spheres.len() > MAX_PLAN_SPHERES {
            return Err(err("spheres", &format!("spheres has {} entries; at most {MAX_PLAN_SPHERES}", self.spheres.len())));
        }
        if self.masses.len() > MAX_PLAN_MASSES {
            return Err(err("masses", &format!("masses has {} entries; at most {MAX_PLAN_MASSES}", self.masses.len())));
        }
        if self.poses.len() > MAX_PLAN_POSES {
            return Err(err("poses", &format!("poses has {} entries; at most {MAX_PLAN_POSES}", self.poses.len())));
        }
        Ok(())
    }

    /// Conservative upper bound on output triangles before allocating or subdividing.
    pub fn predict_triangles(&self, subdiv_override: Option<u32>, part: &str) -> usize {
        let subdiv = subdiv_override.unwrap_or(self.subdiv).min(2);
        let body_tris = if part == "extras" {
            0
        } else {
            let mut half_quads = self.trunk.len().saturating_sub(1).saturating_mul(TRUNK_COLS - 1).saturating_add(12);
            if let Some(m) = &self.mouth {
                half_quads = half_quads.saturating_add(4 * m.row_end.saturating_sub(m.row_start) + 10);
            }
            for br in &self.branches {
                let perim = match br.attach {
                    Attach::End { .. } => TRUNK_COLS - 1,
                    Attach::Patch { row_span, col_span, .. } => 2 * (row_span + col_span),
                };
                half_quads = half_quads.saturating_add(br.stations.len().saturating_mul(perim).saturating_add(perim));
                if br.digits.is_some() {
                    half_quads = half_quads.saturating_add(4 * 17);
                }
            }
            let mult = 1usize << (2 * subdiv);
            half_quads.saturating_mul(2).saturating_mul(mult).saturating_mul(2)
        };
        let extra_tris = if part == "body" {
            0
        } else {
            let mut copies = 0usize;
            for sp in &self.spheres {
                copies += if sp.mirror { 2 } else { 1 };
            }
            // Polar-lathed sphere: 16 lon x (1 + 2*6 + 1) = 224 tris per sphere.
            copies.saturating_mul(224)
        };
        body_tris.saturating_add(extra_tris)
    }

    /// Applies role/palette colour mappings to trunk sections, mouth, branches, digits, and spheres.
    ///
    /// Explicit role tags on plan items (`role_top`, `role_bottom`, `role`, `iris_role`, etc.) are
    /// resolved first via `overrides` then `style_fallback`. For untagged plans (e.g.
    /// `exemplaria/plans/wolf.plan.json`), keys in `overrides` map by semantic slot (`coat`,
    /// `underside`, `claw`, `nose`, `mouth`, `eye`, branch name/group, `<group>_tip`).
    pub fn apply_palette<F>(&mut self, overrides: &BTreeMap<String, Rgba>, style_fallback: F)
    where
        F: Fn(&str) -> Option<Rgba>,
    {
        let lookup_explicit = |role: &Option<String>| -> Option<Rgba> {
            let r = role.as_deref()?;
            overrides.get(r).copied().or_else(|| style_fallback(r))
        };
        let lookup_any = |keys: &[&str]| -> Option<Rgba> {
            for &k in keys {
                if let Some(&c) = overrides.get(k) {
                    return Some(c);
                }
            }
            None
        };

        let n_trunk = self.trunk.len();
        for (i, sec) in self.trunk.iter_mut().enumerate() {
            let is_nose = i + 1 == n_trunk && sec.scale_group == "snout";
            let same_top_bot = sec.color_top == sec.color_bottom;
            if let Some(c) = lookup_explicit(&sec.role_top) {
                sec.color_top = c;
            } else if is_nose {
                if let Some(c) = lookup_any(&["nose", "accent", "claw"]) {
                    sec.color_top = c;
                }
            } else if let Some(c) = lookup_any(&[sec.scale_group.as_str(), "coat", "body", "primary"]) {
                sec.color_top = c;
            }

            if let Some(c) = lookup_explicit(&sec.role_bottom) {
                sec.color_bottom = c;
            } else if is_nose {
                if let Some(c) = lookup_any(&["nose", "accent", "claw"]) {
                    sec.color_bottom = c;
                }
            } else if let Some(c) = lookup_any(&["underside", "belly", "secondary"]) {
                sec.color_bottom = c;
            } else if same_top_bot {
                if let Some(c) = lookup_any(&[sec.scale_group.as_str(), "coat", "body", "primary"]) {
                    sec.color_bottom = c;
                }
            }
        }

        if let Some(m) = &mut self.mouth {
            if let Some(c) = lookup_explicit(&m.role).or_else(|| lookup_any(&["mouth", "oral"])) {
                m.oral_color = c;
            }
        }

        for br in &mut self.branches {
            let stem = br.name.strip_suffix("_l").or_else(|| br.name.strip_suffix("_r")).unwrap_or(&br.name).to_owned();
            let br_color = lookup_explicit(&br.role)
                .or_else(|| lookup_any(&[br.name.as_str(), stem.as_str(), br.scale_group.as_str(), "coat", "body", "primary"]));
            if let Some(c) = br_color {
                br.default_color = c;
            }
            let tip_name = format!("{}_tip", br.name);
            let tip_stem = format!("{stem}_tip");
            let tip_group = format!("{}_tip", br.scale_group);
            let tip_color = lookup_any(&[tip_name.as_str(), tip_stem.as_str(), tip_group.as_str()]);
            let ns = br.stations.len();
            for (si, st) in br.stations.iter_mut().enumerate() {
                if let Some(c) = lookup_explicit(&st.role) {
                    st.color = Some(c);
                } else if si + 1 == ns && tip_color.is_some() {
                    st.color = tip_color;
                } else if let Some(c) = br_color {
                    st.color = Some(c);
                }
            }
            if let Some(dig) = &mut br.digits {
                if let Some(c) = lookup_explicit(&dig.role)
                    .or_else(|| lookup_any(&["claw", "paw", "hoof", "digit", "accent"]))
                    .or(br_color)
                {
                    dig.color = Some(c);
                }
            }
        }

        for sp in &mut self.spheres {
            let stem = sp.name.strip_suffix("_l").or_else(|| sp.name.strip_suffix("_r")).unwrap_or(&sp.name).to_owned();
            if let Some(c) = lookup_explicit(&sp.base_role).or_else(|| lookup_any(&["sclera", "eye_base"])) {
                sp.base_color = c;
            }
            if let Some(c) = lookup_explicit(&sp.iris_role).or_else(|| lookup_any(&[sp.name.as_str(), stem.as_str(), "eye", "iris"])) {
                sp.iris_color = c;
            }
            if let Some(c) = lookup_explicit(&sp.pupil_role).or_else(|| lookup_any(&["pupil"])) {
                sp.pupil_color = c;
            }
        }
    }
}

fn map_point_with(scales: &BTreeMap<String, f64>, bones: &[BoneDef], tail_anchor: Option<D3>, p: D3, group: &str) -> D3 {
    let scale_val = |key: &str| scales.get(key).copied().unwrap_or(1.0);
    let ov = scale_val("overall");
    let sx = ov * scale_val("width");
    let sy = ov * scale_val("height");
    let sz = ov * scale_val("length");
    let mut out = [p[0] * sx, p[1] * sy, p[2] * sz];
    match group {
        "head" | "snout" | "ear" => {
            let hs = scale_val("head_scale");
            let anchor = bones.iter().find(|b| b.name == "head").map_or([0.0, 0.75, 0.40], |b| b.head);
            let a = [anchor[0] * sx, anchor[1] * sy, anchor[2] * sz];
            let d = sub(out, a);
            let sz_extra = if group == "snout" { scale_val("snout_length") } else { 1.0 };
            let ear_s = if group == "ear" { scale_val("ear_scale") } else { 1.0 };
            out = [a[0] + d[0] * hs * ear_s, a[1] + d[1] * hs * ear_s, a[2] + d[2] * hs * sz_extra];
        }
        "tail" => {
            let ts = scale_val("tail_length");
            let anchor = tail_anchor.unwrap_or([0.0; 3]);
            let a = [anchor[0] * sx, anchor[1] * sy, anchor[2] * sz];
            let d = sub(out, a);
            out = [a[0] + d[0], a[1] + d[1] * ts, a[2] + d[2] * ts];
        }
        _ => {}
    }
    out
}

/// Subdiv-independent O(stations) ground shift shared bit-for-bit by [`build_rig_only`],
/// [`BodyPlanRigData::build_rig`], and [`build_body`]. Because Catmull-Clark lies inside the
/// convex hull of its control cage, shifting by this lower bound guarantees `min_y >= 0.0` at
/// every subdivision level while keeping rig and mesh strictly aligned.
fn analytical_ground_shift(
    scales: &BTreeMap<String, f64>,
    bones: &[BoneDef],
    tail_anchor: Option<D3>,
    profile: &GroundProfile,
) -> f64 {
    let sv = |key: &str| scales.get(key).copied().unwrap_or(1.0);
    let ov = sv("overall");
    let sy_h = ov * sv("height");
    if let Some(gy) = profile.explicit_y {
        let factor = if profile.base_sy > 1e-9 { sy_h / profile.base_sy } else { 1.0 };
        let shifted = gy * factor;
        return if shifted.is_finite() && shifted.abs() > 1e-6 { shifted } else { 0.0 };
    }
    let mut min_y = f64::INFINITY;
    for (center, ry_dn, group) in &profile.trunk {
        let c = map_point_with(scales, bones, tail_anchor, *center, group);
        let gs = if group == "head" || group == "snout" { sv("head_scale") } else { 1.0 };
        let y = c[1] - ry_dn * sy_h * gs;
        if y < min_y {
            min_y = y;
        }
    }
    for (is_end, group, attach_row, stations, digits) in &profile.branches {
        if stations.is_empty() {
            continue;
        }
        let limb_s = if group == "leg" {
            sv("limb_slender")
        } else if group == "ear" {
            sv("ear_scale")
        } else {
            1.0
        };
        if *is_end {
            for (center, _ru, rv) in stations {
                let c = map_point_with(scales, bones, tail_anchor, *center, group);
                let y = c[1] - rv * sy_h * limb_s;
                if y < min_y {
                    min_y = y;
                }
            }
        } else {
            let centers: Vec<D3> = stations
                .iter()
                .map(|(center, _, _)| map_point_with(scales, bones, tail_anchor, *center, group))
                .collect();
            let mut prev_c = attach_row
                .and_then(|r| profile.trunk.get(r))
                .map(|(tc, _, tg)| map_point_with(scales, bones, tail_anchor, *tc, tg))
                .unwrap_or(centers[0]);
            let mut last_t = [0.0, -1.0, 0.0];
            let mut last_r_eff = 0.0;
            for (si, &c) in centers.iter().enumerate() {
                let t = if si + 1 < centers.len() {
                    unit(add(unit(sub(c, prev_c)), unit(sub(centers[si + 1], c))))
                } else {
                    let d = sub(c, prev_c);
                    if norm(d) > 1e-9 { unit(d) } else { [0.0, -1.0, 0.0] }
                };
                let sin_tilt = (1.0 - t[1] * t[1]).max(0.0).sqrt();
                let ru = stations[si].1 * ov * limb_s;
                let rv = stations[si].2 * ov * limb_s;
                let r_eff = ru.max(rv) * sin_tilt;
                let y = c[1] - r_eff;
                if y < min_y {
                    min_y = y;
                }
                prev_c = c;
                last_t = t;
                last_r_eff = r_eff;
            }
            if let Some(&last_c) = centers.last() {
                if let Some((dlen, drad, ddir)) = digits {
                    let ddir_u = unit(*ddir);
                    let dl = dlen * ov * limb_s;
                    let dr = drad * ov * limb_s;
                    let cap_extra = 0.004 * ov;
                    let y_dig = last_c[1]
                        - 0.85 * last_r_eff
                        + ddir_u[1].min(0.0) * (dl * 1.14 + cap_extra)
                        - dr;
                    if y_dig < min_y {
                        min_y = y_dig;
                    }
                } else {
                    let y_cap = last_c[1] - last_r_eff + 0.006 * ov * last_t[1].min(0.0);
                    if y_cap < min_y {
                        min_y = y_cap;
                    }
                }
            }
        }
    }
    if min_y.is_finite() && min_y.abs() > 1e-6 { min_y } else { 0.0 }
}

/// Expands mirrored bones into a [`Rig`], name-to-index map, mirror-index map, and [`SkeletonBone`] list.
fn expand_rig(
    symmetry: &Symmetry,
    scales: &BTreeMap<String, f64>,
    bones: &[BoneDef],
    tail_anchor: Option<D3>,
    ground_shift: f64,
) -> Result<ExpandedRig, PlanDataError> {
    let sides = match symmetry {
        Symmetry::Mirror { sides, .. } => Some((sides[0].as_str(), sides[1].as_str())),
        _ => None,
    };
    let mut rig_bones: Vec<RigBone> = Vec::new();
    let mut bone_idx: BTreeMap<String, usize> = BTreeMap::new();
    let mut mirror_bone: Vec<usize> = Vec::new();
    let mut skel_bones: Vec<SkeletonBone> = Vec::new();

    let push_bone = |name: String,
                     parent: Option<usize>,
                     head: D3,
                     tail: D3,
                     rig_bones: &mut Vec<RigBone>,
                     bone_idx: &mut BTreeMap<String, usize>,
                     mirror_bone: &mut Vec<usize>,
                     skel_bones: &mut Vec<SkeletonBone>|
     -> Result<usize, PlanDataError> {
        if rig_bones.len() >= MAX_BONES {
            return Err(err("bones", &format!("expanded skeleton exceeds {MAX_BONES} bones")));
        }
        let id = rig_bones.len();
        bone_idx.insert(name.clone(), id);
        let dy = if id > 0 { ground_shift as f32 } else { 0.0 };
        let hf = [head[0] as f32, head[1] as f32 - dy, head[2] as f32];
        let tf = [tail[0] as f32, tail[1] as f32 - dy, tail[2] as f32];
        rig_bones.push(RigBone { name: name.clone(), parent, head: hf, tail: tf });
        mirror_bone.push(id);
        if id > 0 {
            let d = sub(tail, head);
            if norm(d) > 1e-6 {
                let side = if head[0].abs() > 1e-5 || tail[0].abs() > 1e-5 {
                    Some([if head[0] >= 0.0 { 1.0 } else { -1.0 }, 0.0, 0.0])
                } else {
                    Some([1.0, 0.0, 0.0])
                };
                let sk_parent = parent.and_then(|p| {
                    let pname = &rig_bones[p].name;
                    skel_bones.iter().position(|sb| sb.name == *pname)
                });
                skel_bones.push(SkeletonBone { name, parent: sk_parent, head: hf, tail: tf, side, stations: Vec::new() });
            }
        }
        Ok(id)
    };

    for bd in bones {
        let parent = match &bd.parent {
            None => None,
            Some(pn) => Some(*bone_idx.get(pn).ok_or_else(|| PlanDataError::UnknownBone { name: pn.clone() })?),
        };
        let head = map_point_with(scales, bones, tail_anchor, bd.head, &bd.scale_group);
        let tail = map_point_with(scales, bones, tail_anchor, bd.tail, &bd.scale_group);
        let id_l = push_bone(bd.name.clone(), parent, head, tail, &mut rig_bones, &mut bone_idx, &mut mirror_bone, &mut skel_bones)?;
        if bd.mirror {
            if let Some((l_suf, r_suf)) = sides {
                if let Some(stem) = bd.name.strip_suffix(l_suf) {
                    let r_name = format!("{stem}{r_suf}");
                    let r_parent = match &bd.parent {
                        None => None,
                        Some(pn) => {
                            let mapped = pn
                                .strip_suffix(l_suf)
                                .map(|s| format!("{s}{r_suf}"))
                                .unwrap_or_else(|| pn.clone());
                            Some(*bone_idx.get(&mapped).ok_or(PlanDataError::UnknownBone { name: mapped })?)
                        }
                    };
                    let id_r = push_bone(
                        r_name,
                        r_parent,
                        [-head[0], head[1], head[2]],
                        [-tail[0], tail[1], tail[2]],
                        &mut rig_bones,
                        &mut bone_idx,
                        &mut mirror_bone,
                        &mut skel_bones,
                    )?;
                    mirror_bone[id_l] = id_r;
                    mirror_bone[id_r] = id_l;
                }
            }
        }
    }
    let rig = Rig { bones: rig_bones };
    rig.validate().map_err(|er| PlanDataError::Field {
        path: er.bone.map_or_else(|| "bones".into(), |b| format!("bones[{b}]")),
        why: er.to_string(),
    })?;
    Ok((rig, bone_idx, mirror_bone, skel_bones))
}

/// Extracts only the [`Rig`] from `data` with zero mesh, subdivision, or node-emission work,
/// grounded identically to [`build_body`].
pub fn build_rig_only(data: &BodyPlanData) -> Result<Rig, PlanDataError> {
    validate_scales(&data.scales)?;
    let tail_anchor = data.trunk.first().map(|s| s.center);
    let ground_shift = analytical_ground_shift(&data.scales, &data.bones, tail_anchor, &data.ground_profile());
    let (rig, _, _, _) = expand_rig(&data.symmetry, &data.scales, &data.bones, tail_anchor, ground_shift)?;
    Ok(rig)
}

/// Complete built figure produced by the species-agnostic pipeline [`build_body`].
#[derive(Clone, Debug)]
pub struct BuiltPlanBody {
    pub body: Shape,
    pub extras: Shape,
    pub rig: Rig,
    pub skeleton: Skeleton,
    pub nodes: Vec<Node>,
    pub body_joints: Vec<[u8; 4]>,
    pub body_weights: Vec<[u8; 4]>,
    pub extra_joints: Vec<[u8; 4]>,
    pub extra_weights: Vec<[u8; 4]>,
    /// Per-triangle corner UVs `[uv0, uv1, uv2]` aligned 1:1 with `body.tris`.
    pub body_tri_uvs: Vec<[[f32; 2]; 3]>,
    /// Per-triangle corner UVs `[uv0, uv1, uv2]` aligned 1:1 with `extras.tris`.
    pub extra_tri_uvs: Vec<[[f32; 2]; 3]>,
    poses: BTreeMap<String, Vec<(String, [f64; 3])>>,
}

impl BuiltPlanBody {
    /// Finalizes `body` (`"skin"`) and `extras` (`"eyes"`) into a single render-ready, skinned
    /// [`MeshData`] with deterministic UVs and analytic tangents.
    pub fn finalize(&self, smooth_angle_deg: f32) -> MeshData {
        let mut mesh = finalize_skinned(
            &self.body,
            &self.body_joints,
            &self.body_weights,
            &self.body_tri_uvs,
            smooth_angle_deg,
            "skin",
        );
        let extras = finalize_skinned(
            &self.extras,
            &self.extra_joints,
            &self.extra_weights,
            &self.extra_tri_uvs,
            smooth_angle_deg,
            "eyes",
        );
        let base_v = mesh.positions.len() as u32;
        let first_i = mesh.indices.len() as u32;
        mesh.positions.extend_from_slice(&extras.positions);
        mesh.normals.extend_from_slice(&extras.normals);
        mesh.colors.extend_from_slice(&extras.colors);
        mesh.joints.extend_from_slice(&extras.joints);
        mesh.weights.extend_from_slice(&extras.weights);
        mesh.uvs.extend_from_slice(&extras.uvs);
        mesh.tangents.extend_from_slice(&extras.tangents);
        mesh.indices.extend(extras.indices.iter().map(|&i| i + base_v));
        if !extras.indices.is_empty() {
            mesh.parts.push(Part { material: "eyes".into(), first_index: first_i, index_count: extras.indices.len() as u32, zone_bit: None });
        }
        mesh
    }

    /// Poses the built body by hierarchical LBS skinning from `(bone_name, [rx, ry, rz] deg)`.
    pub fn pose(&self, rotations: &[(&str, [f64; 3])]) -> Result<BuiltPlanBody, PlanDataError> {
        let n = self.rig.bones.len();
        let mut local_deg = vec![[0.0f64; 3]; n];
        for &(name, deg) in rotations {
            let Some(idx) = self.rig.bones.iter().position(|b| b.name == name) else {
                return Err(PlanDataError::UnknownBone { name: name.to_owned() });
            };
            local_deg[idx] = deg;
        }
        let mut world = vec![math3::Affine::IDENTITY; n];
        for i in 0..n {
            let head = self.rig.bones[i].head;
            let neg_head = [-head[0], -head[1], -head[2]];
            let local_rot = math3::Affine::translate(head)
                .then_after(&math3::Affine::rotate_euler_deg(local_deg[i]))
                .then_after(&math3::Affine::translate(neg_head));
            world[i] = match self.rig.bones[i].parent {
                Some(p) => world[p].then_after(&local_rot),
                None => local_rot,
            };
        }
        let skin = |src: &[V3], joints: &[[u8; 4]], weights: &[[u8; 4]]| -> Vec<V3> {
            src.iter()
                .enumerate()
                .map(|(i, &p)| {
                    let mut acc = [0.0f32; 3];
                    for (&b, &w) in joints[i].iter().zip(&weights[i]) {
                        if w == 0 {
                            continue;
                        }
                        let wf = f32::from(w) / 255.0;
                        let q = world[b as usize].apply_point(p);
                        acc[0] += q[0] * wf;
                        acc[1] += q[1] * wf;
                        acc[2] += q[2] * wf;
                    }
                    canon(acc)
                })
                .collect()
        };
        let mut out = self.clone();
        out.body.positions = skin(&self.body.positions, &self.body_joints, &self.body_weights);
        out.extras.positions = skin(&self.extras.positions, &self.extra_joints, &self.extra_weights);
        Ok(out)
    }

    /// Poses the built body using one of the named poses declared in the JSON plan.
    pub fn pose_named(&self, name: &str) -> Result<BuiltPlanBody, PlanDataError> {
        let Some(rots) = self.poses.get(name) else {
            return Err(PlanDataError::UnknownPose { name: name.to_owned() });
        };
        let borrowed: Vec<(&str, [f64; 3])> = rots.iter().map(|(n, d)| (n.as_str(), *d)).collect();
        self.pose(&borrowed)
    }

    /// Deterministic hash over body, extras, skinning, rig, and emitted nodes.
    pub fn content_hash(&self) -> u64 {
        let mut h = StableHasher::new();
        for s in [&self.body, &self.extras] {
            h.write_u64(s.positions.len() as u64);
            for p in &s.positions {
                for v in p {
                    h.write_f32(*v + 0.0);
                }
            }
            for c in &s.colors {
                for v in c {
                    h.write_f32(*v + 0.0);
                }
            }
            h.write_u64(s.tris.len() as u64);
            for t in &s.tris {
                for &v in t {
                    h.write_u32(v);
                }
            }
        }
        for (j, w) in self.body_joints.iter().zip(&self.body_weights) {
            h.write_bytes(j);
            h.write_bytes(w);
        }
        for tri_uv in &self.body_tri_uvs {
            for uv in tri_uv {
                h.write_f32(uv[0] + 0.0);
                h.write_f32(uv[1] + 0.0);
            }
        }
        for tri_uv in &self.extra_tri_uvs {
            for uv in tri_uv {
                h.write_f32(uv[0] + 0.0);
                h.write_f32(uv[1] + 0.0);
            }
        }
        self.rig.hash_into(&mut h);
        h.write_u64(hash_nodes(&self.nodes));
        h.finish()
    }
}

/// Runs the species-agnostic data-driven pipeline (`BodyPlanData` -> `Rig` + `Skeleton` ->
/// `planum::emit` nodes -> pure-quad half-mesh + mirror + Catmull-Clark -> analytic skinning).
pub fn build_body(data: &BodyPlanData, subdiv_override: Option<u32>) -> Result<BuiltPlanBody, PlanDataError> {
    data.validate_limits()?;
    let subdiv = subdiv_override.unwrap_or(data.subdiv).min(2);

    // --- 1. Expand Rig & Skeleton from data (mirroring sided bones cleanly) ---
    let tail_anchor = data.trunk.first().map(|s| s.center);
    let ground_shift = analytical_ground_shift(&data.scales, &data.bones, tail_anchor, &data.ground_profile());
    let (rig, bone_idx, mirror_bone, skel_bones) =
        expand_rig(&data.symmetry, &data.scales, &data.bones, tail_anchor, ground_shift)?;
    let n_bones = rig.bones.len();
    let skeleton = Skeleton::new(skel_bones).map_err(PlanDataError::Skeleton)?;

    // Emit any `planum::Plan` feature nodes against the generated skeleton.
    let base_nodes: Vec<Node> = skeleton
        .bones()
        .iter()
        .flat_map(|b| {
            [
                Node {
                    name: format!("{}.head", b.name),
                    kind: Kind::Joint,
                    bone: b.name.clone(),
                    t: 0.0,
                    offset: [0.0, 0.0],
                    direction: [0.0, 0.0, 0.0],
                    target: Target::Own,
                    twin: Twin::None,
                    station: None,
                    asked: Asked::Point(b.head.map(f64::from)),
                    parent: None,
                    numbers: Vec::new(),
                    serves: Vec::new(),
                    numbers_only: false,
                },
                Node {
                    name: format!("{}.tail", b.name),
                    kind: Kind::Joint,
                    bone: b.name.clone(),
                    t: 1.0,
                    offset: [0.0, 0.0],
                    direction: [0.0, 0.0, 0.0],
                    target: Target::Own,
                    twin: Twin::None,
                    station: None,
                    asked: Asked::Point(b.tail.map(f64::from)),
                    parent: None,
                    numbers: Vec::new(),
                    serves: Vec::new(),
                    numbers_only: false,
                },
            ]
        })
        .collect();
    let emitted = planum::emit(&data.plan, &skeleton, &base_nodes).map_err(PlanDataError::Plan)?;
    let mut nodes = base_nodes;
    nodes.extend(emitted);

    let resolve_w = |pairs: &[(String, f64)]| -> Result<Vec<f64>, PlanDataError> {
        let mut w = vec![0.0f64; n_bones];
        let mut s = 0.0;
        for (bn, val) in pairs {
            let Some(&bi) = bone_idx.get(bn) else {
                return Err(PlanDataError::UnknownBone { name: bn.clone() });
            };
            if *val > 0.0 {
                w[bi] += *val;
                s += *val;
            }
        }
        if s > 1e-12 {
            for x in &mut w {
                *x /= s;
            }
        } else if n_bones > 1 {
            w[1] = 1.0;
        } else if n_bones == 1 {
            w[0] = 1.0;
        }
        Ok(w)
    };

    let placed_masses = place_masses(data, &resolve_w)?;

    // --- 2. Validate & record trunk patch holes and end-attached branches ---
    let n_rows = data.trunk.len();
    let mut skip_cell = vec![[false; TRUNK_COLS - 1]; n_rows - 1];
    let mut skip_vert = vec![[false; TRUNK_COLS]; n_rows];
    let mut has_back_end = false;
    let mut has_front_end = false;

    for br in &data.branches {
        match br.attach {
            Attach::Patch { row_start, col_start, row_span, col_span } => {
                if row_span == 0 || col_span == 0 || row_start < 1 || row_start + row_span > n_rows - 2 || col_start < 1 || col_start + col_span > TRUNK_COLS - 2 {
                    return Err(PlanDataError::InvalidPatch {
                        branch: br.name.clone(),
                        why: format!("patch r={row_start}..+{}, c={col_start}..+{} out of interior trunk bounds", row_span, col_span),
                    });
                }
                for (r, row) in skip_cell.iter_mut().enumerate().skip(row_start).take(row_span) {
                    for (c, cell) in row.iter_mut().enumerate().skip(col_start).take(col_span) {
                        if *cell {
                            return Err(PlanDataError::InvalidPatch {
                                branch: br.name.clone(),
                                why: format!("overlaps another branch at cell ({r}, {c})"),
                            });
                        }
                        *cell = true;
                    }
                }
                for row in skip_vert.iter_mut().skip(row_start + 1).take(row_span.saturating_sub(1)) {
                    for v in row.iter_mut().skip(col_start + 1).take(col_span.saturating_sub(1)) {
                        *v = true;
                    }
                }
            }
            Attach::End { front: false } => has_back_end = true,
            Attach::End { front: true } => has_front_end = true,
        }
    }

    // --- 3. Build `+X` half-trunk quad grid ---
    let mut mesh = GenQuadMesh::new(n_bones);
    let mut gid = vec![[usize::MAX; TRUNK_COLS]; n_rows];
    let ov = data.scale_val("overall");
    let sx_w = ov * data.scale_val("width");
    let sy_h = ov * data.scale_val("height");

    let jaw_bone_idx = match &data.mouth {
        Some(m) => Some(*bone_idx.get(&m.jaw_bone).ok_or_else(|| PlanDataError::UnknownBone { name: m.jaw_bone.clone() })?),
        None => None,
    };

    // Validated active separated-mouth configuration (species-agnostic: snouts, muzzles, beaks).
    let active_mouth = match (&data.mouth, jaw_bone_idx) {
        (Some(m), Some(jbi))
            if m.row_start >= 1
                && m.row_end > m.row_start
                && m.row_end < n_rows
                && m.split_col >= 2
                && m.split_col <= TRUNK_COLS - 3 =>
        {
            let open_front = !has_front_end && m.row_end == n_rows - 1;
            let split_end = if open_front { m.row_end } else { m.row_end.saturating_sub(1) };
            let any_lip_skipped = (m.row_start..=m.row_end).any(|rr| skip_vert[rr][m.split_col])
                || (m.row_start..m.row_end).any(|rr| skip_cell[rr][m.split_col] || skip_cell[rr][m.split_col - 1]);
            if split_end > m.row_start && !any_lip_skipped {
                Some((m, jbi, open_front, split_end))
            } else {
                None
            }
        }
        _ => None,
    };

    let mut jaw_only_w = vec![0.0f64; n_bones];
    if let Some((_, jbi, _, _)) = active_mouth {
        jaw_only_w[jbi] = 1.0;
    }

    // Separate lower-lip chain for split rows `(rs+1)..=split_end` (`gid[r][sc]` stores upper lip).
    let mut lower_lip = vec![usize::MAX; n_rows];

    // Precompute section radii and centers so mouth geometry has exact upper/lower clearance.
    let mut sec_meta: Vec<(D3, f64, f64, f64)> = Vec::with_capacity(n_rows);
    for (r, sec) in data.trunk.iter().enumerate() {
        let center = data.map_point(sec.center, &sec.scale_group);
        let group_s = if sec.scale_group == "head" || sec.scale_group == "snout" {
            data.scale_val("head_scale")
        } else {
            1.0
        };
        let rx = sec.rx * sx_w * group_s;
        let ry_u = sec.ry_up * sy_h * group_s;
        let ry_d = sec.ry_dn * sy_h * group_s;
        sec_meta.push((center, rx, ry_u, ry_d));
        let base_w = resolve_w(&sec.weights)?;

        let d_crest = sec.dorsal_crest.clamp(-0.5, 0.8);
        let v_keel = sec.ventral_keel.clamp(-0.5, 0.8);
        let f_tuck = sec.flank_tuck.clamp(-0.5, 0.8);
        let sh_flare = sec.shoulder_flare.clamp(-0.5, 0.8);
        let h_swell = sec.haunch_swell.clamp(-0.5, 0.8);
        let has_contours =
            d_crest != 0.0 || v_keel != 0.0 || f_tuck != 0.0 || sh_flare != 0.0 || h_swell != 0.0;

        let eval_col = |c: usize| -> (f64, f64) {
            let az = TRUNK_AZ[c];
            let (s, co) = dmath::sin_cos_deg(az);
            let p_pow = |v: f64| {
                let a = v.abs();
                if a <= 1e-12 { 0.0 } else { v.signum() * dmath::exp_f64(dmath::ln_f64(a) * 2.0 / sec.square.clamp(1.6, 4.0)) }
            };
            let mut x = if c == 0 || c == TRUNK_COLS - 1 { 0.0 } else { rx * p_pow(s) };
            let ry = if co >= 0.0 { ry_u } else { ry_d };
            let mut y = center[1] + ry * p_pow(co);
            if has_contours {
                let co_pos = co.max(0.0);
                let co_neg = (-co).max(0.0);
                if co >= 0.0 {
                    y += ry_u * d_crest * (co_pos * co_pos * co_pos);
                    y += ry_u * h_swell.max(0.0) * 0.12 * (co_pos * co_pos);
                } else {
                    let k_bump = co_neg * co_neg * co_neg.sqrt();
                    let t_bump = co_neg * co_neg.sqrt();
                    let dn_scale = (1.0 + v_keel * k_bump - 0.55 * f_tuck * t_bump).max(0.15);
                    y = center[1] + ry_d * p_pow(co) * dn_scale;
                }
                if c > 0 && c < TRUNK_COLS - 1 {
                    let sf_w = s * s * (0.45 + 0.55 * co.max(-0.2));
                    let hs_w = s * (0.55 + 0.45 * co.max(-0.25));
                    let x_mod = (1.0
                        + sh_flare * sf_w
                        + h_swell * hs_w
                        - 0.12 * d_crest.max(0.0) * (co_pos * co_pos)
                        - 0.18 * v_keel.max(0.0) * co_neg
                        - 0.22 * f_tuck * co_neg)
                        .clamp(0.35, 1.85);
                    x *= x_mod;
                }
            }
            if let Some(ref h) = sec.harmonics {
                let rho = h.eval_clamped(az.to_radians());
                x *= rho;
                y = center[1] + (y - center[1]) * rho;
            }
            (x, y)
        };

        let (_, y_top_row) = eval_col(0);
        let (_, y_bot_row) = eval_col(TRUNK_COLS - 1);
        let h_row = (y_top_row - y_bot_row).abs().max(0.004 * ov);

        for c in 0..TRUNK_COLS {
            if skip_vert[r][c] {
                continue;
            }
            let (mut x, y) = eval_col(c);
            let mut z = center[2];
            let t_col = (c as f64 / (TRUNK_COLS - 1) as f64) as f32;
            let mut col = lerp_rgba(sec.color_top, sec.color_bottom, t_col);
            let mut w = base_w.clone();

            if let Some((m, jbi, open_front, split_end)) = active_mouth {
                let rs = m.row_start;
                let re = m.row_end;
                let sc = m.split_col;
                let n_lo = (TRUNK_COLS - 1 - sc).max(1) as f64;
                let use_rear_blend = split_end >= rs + 2;
                if r + 1 == rs {
                    if c + 1 == sc {
                        blend_bone(&mut w, jbi, 0.08);
                    } else if c == sc {
                        blend_bone(&mut w, jbi, 0.15);
                    } else if c > sc {
                        let frac = (c - sc) as f64 / n_lo;
                        blend_bone(&mut w, jbi, 0.18 + 0.20 * frac);
                    }
                } else if r == rs {
                    if c + 2 == sc {
                        blend_bone(&mut w, jbi, 0.10);
                    } else if c + 1 == sc {
                        blend_bone(&mut w, jbi, 0.25);
                    } else if c == sc {
                        let z_prev = sec_meta[r - 1].0[2];
                        let jaw_z = rig.bones[jbi].head[2] as f64;
                        let z_a = z_prev + 0.15 * (z - z_prev);
                        let target_z = jaw_z.clamp(z_a.min(z), z_a.max(z));
                        z = z + (target_z - z) * 0.40;
                        x *= (1.0 - 0.35 * m.crease_depth).clamp(0.65, 1.0);
                        col = lerp_rgba(col, m.oral_color, 0.55);
                        blend_bone(&mut w, jbi, 0.43);
                    } else if c > sc {
                        let frac = (c - sc) as f64 / n_lo;
                        blend_bone(&mut w, jbi, 0.40 + 0.16 * frac);
                    }
                } else if r > rs && r <= split_end {
                    let rear_corner = use_rear_blend && r == rs + 1;
                    if c == sc {
                        let (_, y_up_prev) = eval_col(sc - 1);
                        let (_, y_dn_next) = eval_col(sc + 1);
                        let max_gap = 0.20 * (y_up_prev - y).abs().min((y - y_dn_next).abs());
                        let half_gap = (0.022 * h_row).min(max_gap).max(0.0005 * ov.max(0.25));
                        let lip_col = lerp_rgba(col, m.oral_color, 0.25);
                        // Upper lip outer vertex (`100% head` everywhere so upper cheek/lip stays rigid).
                        gid[r][c] = mesh.push_vert(GVert::new([x, y + half_gap, z], lip_col, base_w.clone(), false));
                        // Separated lower lip outer vertex (`100% jaw` across all front snout/beak rows,
                        // with uniform 86% follow on the single rear corner ring `rs + 1` so there is
                        // zero vertical weight shear across the cheek-lip edge).
                        let mut w_lo = jaw_only_w.clone();
                        if rear_corner {
                            w_lo = base_w.clone();
                            blend_bone(&mut w_lo, jbi, 0.86);
                        }
                        let x_lo = (x * 0.93).max(0.001 * ov);
                        lower_lip[r] = mesh.push_vert(GVert::new([x_lo, y - half_gap, z], lip_col, w_lo, false));
                        continue;
                    } else if c > sc {
                        if c == sc + 1 {
                            x *= 0.94;
                        }
                        if rear_corner {
                            blend_bone(&mut w, jbi, 0.86);
                        } else {
                            w = jaw_only_w.clone();
                        }
                    }
                } else if !open_front && r == re {
                    if c == sc {
                        x *= (1.0 - 0.35 * m.crease_depth).clamp(0.65, 1.0);
                        col = lerp_rgba(col, m.oral_color, 0.55);
                        blend_bone(&mut w, jbi, 0.45);
                    } else if c > sc {
                        blend_bone(&mut w, jbi, 0.75);
                    }
                }
            }
            let mut pos = [x, y, z];
            if !placed_masses.is_empty() {
                pos = mass_push(&placed_masses, None, [center[0], center[1], z], pos, &mut w);
            }
            gid[r][c] = mesh.push_vert(GVert::new(pos, col, w, c == 0 || c == TRUNK_COLS - 1));
        }
    }

    // Trunk UV coordinate helper (`+X` half: dorsal midline u=0.31 -> ventral midline u=0.62).
    let trunk_uv = |r: usize, c: usize| -> [f64; 2] {
        let u = 0.31 + 0.31 * (c as f64 / (TRUNK_COLS - 1) as f64);
        let v = r as f64 / (n_rows - 1).max(1) as f64;
        [u, v]
    };

    for r in 0..(n_rows - 1) {
        for c in 0..(TRUNK_COLS - 1) {
            if skip_cell[r][c] {
                continue;
            }
            let uv = [trunk_uv(r, c), trunk_uv(r + 1, c), trunk_uv(r + 1, c + 1), trunk_uv(r, c + 1)];
            if let Some((m, _, _, split_end)) = active_mouth {
                let rs = m.row_start;
                let sc = m.split_col;
                if r >= rs && r < split_end {
                    if c == sc {
                        let a = if r == rs { gid[r][sc] } else { lower_lip[r] };
                        let b = lower_lip[r + 1];
                        mesh.push_quad_uv([a, b, gid[r + 1][c + 1], gid[r][c + 1]], uv);
                        continue;
                    }
                } else if r > rs && r == split_end && split_end < m.row_end && c == sc && lower_lip[r] != usize::MAX {
                    let a = lower_lip[r];
                    mesh.push_quad_uv([a, gid[r + 1][sc], gid[r + 1][c + 1], gid[r][c + 1]], uv);
                    continue;
                }
            }
            mesh.push_quad_uv([gid[r][c], gid[r + 1][c], gid[r + 1][c + 1], gid[r][c + 1]], uv);
        }
    }

    // Build watertight closed inner oral pocket & split front snout/beak caps when `mouth` is active.
    let mut front_capped_by_mouth = false;
    if let Some((m, jbi, open_front, split_end)) = active_mouth {
        let rs = m.row_start;
        let sc = m.split_col;
        if split_end > rs {
            let mut u_in = vec![usize::MAX; n_rows];
            let mut u_pal = vec![usize::MAX; n_rows];
            let mut l_in = vec![usize::MAX; n_rows];
            let mut l_flr = vec![usize::MAX; n_rows];

            for r in (rs + 1)..=split_end {
                let base_w = resolve_w(&data.trunk[r].weights)?;
                let pu = mesh.verts[gid[r][sc]].pos;
                let pl = mesh.verts[lower_lip[r]].pos;
                let y_roof_max = mesh.verts[gid[r][0]].pos[1];
                let y_chin_min = mesh.verts[gid[r][TRUNK_COLS - 1]].pos[1];
                let upper_h = (y_roof_max - pu[1]).max(0.002 * ov);
                let lower_h = (pl[1] - y_chin_min).max(0.002 * ov);

                let rear_corner = split_end >= rs + 2 && r == rs + 1;
                let mut w_lo_in = jaw_only_w.clone();
                if rear_corner {
                    w_lo_in = base_w.clone();
                    blend_bone(&mut w_lo_in, jbi, 0.86);
                }

                let deep_oral = lerp_rgba(m.oral_color, [0.12, 0.045, 0.05, 1.0], 0.65);
                let tongue_oral = lerp_rgba(m.oral_color, [0.30, 0.11, 0.12, 1.0], 0.50);
                let u_in_x = (pu[0] * 0.58).max(0.001 * ov);
                let u_in_y = pu[1] + upper_h * 0.22;
                let u_pal_y = pu[1] + upper_h * 0.34;
                u_in[r] = mesh.push_vert(GVert::new([u_in_x, u_in_y, pu[2]], deep_oral, base_w.clone(), false));
                u_pal[r] = mesh.push_vert(GVert::new([0.0, u_pal_y, pu[2]], deep_oral, base_w, true));

                let l_in_x = (pl[0] * 0.58).max(0.001 * ov);
                let l_in_y = pl[1] - lower_h * 0.22;
                let l_flr_y = pl[1] - lower_h * 0.32;
                l_in[r] = mesh.push_vert(GVert::new([l_in_x, l_in_y, pl[2]], deep_oral, w_lo_in.clone(), false));
                l_flr[r] = mesh.push_vert(GVert::new([0.0, l_flr_y, pl[2]], tongue_oral, w_lo_in, true));
            }

            // Recessed posterior pharyngeal throat hinge (`57% head / 43% jaw`), scaled to snout
            // row length so throat quads stay well-proportioned without shearing on short snouts.
            let comm = gid[rs][sc];
            let p_comm = mesh.verts[comm].pos;
            let r_deep = rs.saturating_sub(2).max(1);
            let z_prev = sec_meta[rs - 1].0[2];
            let z_deep = sec_meta[r_deep].0[2].min(z_prev);
            let row_len = (sec_meta[rs + 1].0[2] - p_comm[2]).abs().max(0.008 * ov);
            let jaw_z = rig.bones[jbi].head[2] as f64;
            let z_lo_clamp = (p_comm[2] - 0.65 * row_len).max(z_deep + 0.12 * (p_comm[2] - z_deep).max(0.0));
            let z_hi_clamp = p_comm[2] - (0.22 * row_len).max(0.003 * ov);
            let z_throat = if z_lo_clamp < z_hi_clamp {
                jaw_z.clamp(z_lo_clamp, z_hi_clamp)
            } else {
                0.5 * (z_prev + p_comm[2])
            };
            let r_ref = (r_deep..=rs)
                .min_by(|&a, &b| (sec_meta[a].0[2] - z_throat).abs().total_cmp(&(sec_meta[b].0[2] - z_throat).abs()))
                .unwrap_or(rs);
            let (c_ref, rx_ref, ryu_ref, ryd_ref) = sec_meta[r_ref];
            let y_roof_rs = mesh.verts[gid[rs][0]].pos[1];
            let y_chin_rs = mesh.verts[gid[rs][TRUNK_COLS - 1]].pos[1];
            let y_mid_lips = 0.5 * (mesh.verts[u_in[rs + 1]].pos[1] + mesh.verts[l_in[rs + 1]].pos[1]);
            let y_lo_safe = (y_chin_rs + 0.22 * (p_comm[1] - y_chin_rs).max(0.001 * ov))
                .max(c_ref[1] - 0.65 * ryd_ref);
            let y_hi_safe = (y_roof_rs - 0.22 * (y_roof_rs - p_comm[1]).max(0.001 * ov))
                .min(c_ref[1] + 0.65 * ryu_ref);
            let y_hinge = if y_lo_safe <= y_hi_safe {
                (0.55 * p_comm[1] + 0.45 * y_mid_lips).clamp(y_lo_safe, y_hi_safe)
            } else {
                0.5 * (y_lo_safe + y_hi_safe)
            };
            let x_in_hinge = (p_comm[0] * 0.52)
                .min(mesh.verts[u_in[rs + 1]].pos[0] * 0.95)
                .min(0.55 * rx_ref)
                .max(0.001 * ov);
            let mut w_hinge = resolve_w(&data.trunk[rs].weights)?;
            blend_bone(&mut w_hinge, jbi, 0.43);

            let in_hinge = mesh.push_vert(GVert::new([x_in_hinge, y_hinge, z_throat], m.oral_color, w_hinge.clone(), false));
            let mid_hinge = mesh.push_vert(GVert::new([0.0, y_hinge, z_throat], m.oral_color, w_hinge, true));

            let span = (split_end - rs).max(1) as f64;
            let uv_up = |step: usize, col: usize| -> [f64; 2] {
                let u = match col {
                    0 => 0.65,
                    1 => 0.68,
                    _ => 0.71,
                };
                [u, 0.02 + 0.12 * (step as f64 / span)]
            };
            let uv_lo = |step: usize, col: usize| -> [f64; 2] {
                let u = match col {
                    0 => 0.65,
                    1 => 0.68,
                    _ => 0.71,
                };
                [u, 0.16 + 0.12 * (step as f64 / span)]
            };

            // Back throat closing quads (`r == rs`).
            mesh.push_quad_uv(
                [comm, gid[rs + 1][sc], u_in[rs + 1], in_hinge],
                [uv_up(0, 0), uv_up(1, 0), uv_up(1, 1), uv_up(0, 1)],
            );
            mesh.push_quad_uv(
                [in_hinge, u_in[rs + 1], u_pal[rs + 1], mid_hinge],
                [uv_up(0, 1), uv_up(1, 1), uv_up(1, 2), uv_up(0, 2)],
            );
            mesh.push_quad_uv(
                [lower_lip[rs + 1], comm, in_hinge, l_in[rs + 1]],
                [uv_lo(1, 0), uv_lo(0, 0), uv_lo(0, 1), uv_lo(1, 1)],
            );
            mesh.push_quad_uv(
                [l_in[rs + 1], in_hinge, mid_hinge, l_flr[rs + 1]],
                [uv_lo(1, 1), uv_lo(0, 1), uv_lo(0, 2), uv_lo(1, 2)],
            );

            // Running inner oral pocket quads along `(rs + 1)..split_end`.
            for r in (rs + 1)..split_end {
                let s0 = r - rs;
                let s1 = r + 1 - rs;
                mesh.push_quad_uv(
                    [gid[r][sc], gid[r + 1][sc], u_in[r + 1], u_in[r]],
                    [uv_up(s0, 0), uv_up(s1, 0), uv_up(s1, 1), uv_up(s0, 1)],
                );
                mesh.push_quad_uv(
                    [u_in[r], u_in[r + 1], u_pal[r + 1], u_pal[r]],
                    [uv_up(s0, 1), uv_up(s1, 1), uv_up(s1, 2), uv_up(s0, 2)],
                );
                mesh.push_quad_uv(
                    [lower_lip[r + 1], lower_lip[r], l_in[r], l_in[r + 1]],
                    [uv_lo(s1, 0), uv_lo(s0, 0), uv_lo(s0, 1), uv_lo(s1, 1)],
                );
                mesh.push_quad_uv(
                    [l_in[r + 1], l_in[r], l_flr[r], l_flr[r + 1]],
                    [uv_lo(s1, 1), uv_lo(s0, 1), uv_lo(s0, 2), uv_lo(s1, 2)],
                );
            }

            if open_front {
                // Separate front snout/beak cap for upper jaw (`100% head`) and lower jaw (`100% jaw`).
                let re = split_end;
                let mut ring_up = Vec::with_capacity(sc + 3);
                ring_up.extend_from_slice(&gid[re][..sc]);
                ring_up.push(gid[re][sc]);
                ring_up.push(u_in[re]);
                ring_up.push(u_pal[re]);

                let mut ring_lo = Vec::with_capacity(TRUNK_COLS - sc + 2);
                ring_lo.push(l_flr[re]);
                ring_lo.push(l_in[re]);
                ring_lo.push(lower_lip[re]);
                ring_lo.extend_from_slice(&gid[re][(sc + 1)..TRUNK_COLS]);

                let front_bulge = (0.010 * ov).min(0.45 * (sec_meta[re].0[2] - sec_meta[re - 1].0[2]).abs().max(0.002 * ov));
                push_split_front_cap(&mut mesh, &ring_up, front_bulge, true);
                push_split_front_cap(&mut mesh, &ring_lo, front_bulge * 0.85, false);
                front_capped_by_mouth = true;
            } else {
                // Interior mouth slit (`row_end < n_rows - 1`): close anterior end onto `gid[re][sc]`.
                let re = m.row_end;
                let front_comm = gid[re][sc];
                let p_fc = mesh.verts[front_comm].pos;
                let mut w_fc = resolve_w(&data.trunk[re].weights)?;
                blend_bone(&mut w_fc, jbi, 0.45);
                let in_fc = mesh.push_vert(GVert::new([p_fc[0] * 0.55, p_fc[1], p_fc[2]], m.oral_color, w_fc.clone(), false));
                let mid_fc = mesh.push_vert(GVert::new([0.0, p_fc[1], p_fc[2]], m.oral_color, w_fc, true));
                let s0 = split_end - rs;
                mesh.push_quad_uv(
                    [gid[split_end][sc], front_comm, in_fc, u_in[split_end]],
                    [uv_up(s0, 0), uv_up(s0, 0), uv_up(s0, 1), uv_up(s0, 1)],
                );
                mesh.push_quad_uv(
                    [u_in[split_end], in_fc, mid_fc, u_pal[split_end]],
                    [uv_up(s0, 1), uv_up(s0, 1), uv_up(s0, 2), uv_up(s0, 2)],
                );
                mesh.push_quad_uv(
                    [front_comm, lower_lip[split_end], l_in[split_end], in_fc],
                    [uv_lo(s0, 0), uv_lo(s0, 0), uv_lo(s0, 1), uv_lo(s0, 1)],
                );
                mesh.push_quad_uv(
                    [in_fc, l_in[split_end], l_flr[split_end], mid_fc],
                    [uv_lo(s0, 1), uv_lo(s0, 1), uv_lo(s0, 2), uv_lo(s0, 2)],
                );
            }
        }
    }

    // End caps (back and front, unless an `Attach::End` branch or split mouth cap closes that end).
    if !has_back_end {
        push_half_ring_cap(&mut mesh, &gid[0], -0.012 * ov, ov, false, None);
    }
    if !has_front_end && !front_capped_by_mouth {
        let mouth_cap = data.mouth.as_ref().map(|m| (m.split_col, m.oral_color));
        push_half_ring_cap(&mut mesh, &gid[n_rows - 1], 0.010 * ov, ov, true, mouth_cap);
    }

    // --- 4. Graft all data-declared branches (legs, tail, ears, wings, etc.) ---
    let n_branches = data.branches.len().max(1);
    let br_v_span = 0.66 / n_branches as f64;
    for (bi, br) in data.branches.iter().enumerate() {
        let br_v0 = 0.32 + br_v_span * bi as f64;
        let br_v1 = br_v0 + br_v_span * 0.78;
        let br_cap_v0 = br_v0 + br_v_span * 0.81;
        let br_cap_v1 = br_v0 + br_v_span * 0.96;
        let n_st = br.stations.len().max(1);
        let limb_s = if br.scale_group == "leg" {
            data.scale_val("limb_slender")
        } else if br.scale_group == "ear" {
            data.scale_val("ear_scale")
        } else {
            1.0
        };
        match br.attach {
            Attach::End { front } => {
                let mut prev = if front { gid[n_rows - 1] } else { gid[0] };
                for (si, st) in br.stations.iter().enumerate() {
                    let c_pos = data.map_point(st.center, &br.scale_group);
                    let w = resolve_w(&st.weights)?;
                    let col = st.color.unwrap_or(br.default_color);
                    let ru = st.ru * sx_w * limb_s;
                    let rv = st.rv * sy_h * limb_s;
                    let dy_off = st.muscle_offset[1] * sy_h * limb_s;
                    let mut cur = [0usize; TRUNK_COLS];
                    for (ci, &az) in TRUNK_AZ.iter().enumerate() {
                        let (s, co) = dmath::sin_cos_deg(az);
                        let x = if ci == 0 || ci == TRUNK_COLS - 1 { 0.0 } else { ru * s };
                        let y = c_pos[1] + dy_off + rv * co;
                        cur[ci] = mesh.push_vert(GVert::new([x, y, c_pos[2]], col, w.clone(), ci == 0 || ci == TRUNK_COLS - 1));
                    }
                    let v0 = br_v0 + (br_v1 - br_v0) * (si as f64 / n_st as f64);
                    let v1 = br_v0 + (br_v1 - br_v0) * ((si + 1) as f64 / n_st as f64);
                    for ci in 0..(TRUNK_COLS - 1) {
                        let u0 = 0.64 + 0.34 * (ci as f64 / (TRUNK_COLS - 1) as f64);
                        let u1 = 0.64 + 0.34 * ((ci + 1) as f64 / (TRUNK_COLS - 1) as f64);
                        if front {
                            mesh.push_quad_uv([prev[ci], cur[ci], cur[ci + 1], prev[ci + 1]], [[u0, v0], [u0, v1], [u1, v1], [u1, v0]]);
                        } else {
                            mesh.push_quad_uv([cur[ci], prev[ci], prev[ci + 1], cur[ci + 1]], [[u0, v1], [u0, v0], [u1, v0], [u1, v1]]);
                        }
                    }
                    prev = cur;
                }
                push_half_ring_cap(&mut mesh, &prev, if front { 0.008 * ov } else { -0.012 * ov }, ov, front, None);
            }
            Attach::Patch { row_start, col_start, row_span, col_span } => {
                let mut perim = Vec::with_capacity(2 * (row_span + col_span));
                for row in gid.iter().skip(row_start).take(row_span + 1) {
                    perim.push(row[col_start]);
                }
                for &id in gid[row_start + row_span].iter().skip(col_start + 1).take(col_span) {
                    perim.push(id);
                }
                for row in gid[row_start..(row_start + row_span)].iter().rev() {
                    perim.push(row[col_start + col_span]);
                }
                for &id in gid[row_start][(col_start + 1)..(col_start + col_span)].iter().rev() {
                    perim.push(id);
                }
                let p_len = perim.len();
                // Compute patch centroid and orthonormal reference frame `(e_u, e_v, e_out)` so
                // every perimeter vertex has an exact twist-free angle `ang[k]`.
                let mut q_c = [0.0; 3];
                for &v in &perim {
                    q_c = add(q_c, mesh.verts[v].pos);
                }
                q_c = scale(q_c, 1.0 / p_len as f64);
                let mut area_n = [0.0; 3];
                for k in 0..p_len {
                    let a = sub(mesh.verts[perim[k]].pos, q_c);
                    let b = sub(mesh.verts[perim[(k + 1) % p_len]].pos, q_c);
                    area_n = add(area_n, cross(a, b));
                }
                let mut e_out = unit(area_n);
                if let Some(first_st) = br.stations.first() {
                    let first_c = data.map_point(first_st.center, &br.scale_group);
                    if dot(sub(first_c, q_c), e_out) < 0.0 {
                        e_out = scale(e_out, -1.0);
                    }
                }
                let ref_u = sub(mesh.verts[perim[0]].pos, q_c);
                let cranial_u = sub([0.0, 0.0, 1.0], scale(e_out, e_out[2]));
                let mut e_u = if br.cranial_frame && norm(cranial_u) > 1e-6 {
                    unit(cranial_u)
                } else {
                    unit(sub(ref_u, scale(e_out, dot(ref_u, e_out))))
                };
                let mut e_v = unit(cross(e_out, e_u));
                if norm(e_v) < 0.5 {
                    e_u = [0.0, 0.0, 1.0];
                    e_v = unit(cross(e_out, e_u));
                }
                // A limb in the cranial frame that runs down from its patch (a leg) keeps `u`
                // toward the head and `v` lateral at every station (`limb_frame`); the patch's own
                // frame is that of the first station carried back onto the patch, so the rim and
                // the first ring meet untwisted. (The head's direction projected on the patch is
                // no guide when the patch faces back: the lion's hind patch at the back of the rump
                // gave a `u` across the body, and the ring rolled a quarter turn down to the paw.)
                let first_c = br.stations.first().map(|s| data.map_point(s.center, &br.scale_group));
                let limb_t0 = first_c.map(|c| unit(sub(c, q_c))).filter(|t| br.cranial_frame && t[1] < 0.0);
                let leg = match limb_t0.and_then(|t0| limb_frame(t0).map(|f| (t0, f))) {
                    Some((t0, (u0, v0))) => {
                        let (pu, pv) = transport_frame(t0, u0, v0, e_out);
                        e_u = pu;
                        e_v = pv;
                        true
                    }
                    None => false,
                };
                let mut angs: Vec<f64> = perim
                    .iter()
                    .map(|&v| {
                        let d = sub(mesh.verts[v].pos, q_c);
                        dmath::atan2_f64(dot(d, e_v), dot(d, e_u))
                    })
                    .collect();
                if br.cranial_frame && p_len >= 3 {
                    // A limb's rings are spaced evenly round it, in the rim's order and turned to
                    // follow the rim as closely as they can: a patch's corners crowd its rim's
                    // angles on one side, which left the rings (and the toes on the last one)
                    // uneven.
                    let tau = 2.0 * std::f64::consts::PI;
                    let wrap = |a: f64| a - tau * dmath::floor_f64((a + std::f64::consts::PI) / tau);
                    let dir = if wrap(angs[1] - angs[0]) >= 0.0 { 1.0 } else { -1.0 };
                    let step = dir * tau / p_len as f64;
                    let (mut s_sum, mut c_sum) = (0.0, 0.0);
                    for (k, &a) in angs.iter().enumerate() {
                        let off = a - step * k as f64;
                        s_sum += dmath::sin_f64(off);
                        c_sum += dmath::cos_f64(off);
                    }
                    // Snapped to a whole step, so one vertex lies straight ahead (cranial) and,
                    // with an even count, one straight behind: the elbow's and the hock's points
                    // and a paw's sole fall on a vertex, whatever the rim (a turn of at most half
                    // a step against it).
                    let fit = dmath::atan2_f64(s_sum, c_sum);
                    let a0 = step.abs() * dmath::round_f64(fit / step.abs());
                    for (k, a) in angs.iter_mut().enumerate() {
                        *a = a0 + step * k as f64;
                    }
                }

                let mut prev = perim;
                let mut prev_c = q_c;
                let mut cur_u = e_u;
                let mut cur_v = e_v;
                let mut cur_out = e_out;
                let st_centers: Vec<D3> = br.stations.iter().map(|s| data.map_point(s.center, &br.scale_group)).collect();

                for (si, st) in br.stations.iter().enumerate() {
                    let c_pos = st_centers[si];
                    let tangent = if si + 1 < st_centers.len() {
                        unit(add(unit(sub(c_pos, prev_c)), unit(sub(st_centers[si + 1], c_pos))))
                    } else {
                        unit(sub(c_pos, prev_c))
                    };
                    // Parallel-transport `(cur_u, cur_v)` onto the plane perpendicular to `tangent`
                    // so bent limbs (e.g. canine stifle/hock/paw) stay 100% twist-free!
                    let (mut nu, mut nv) = transport_frame(cur_out, cur_u, cur_v, tangent);
                    // A leg's ring keeps its frame at every station: transport alone turns the
                    // ring about the limb wherever the limb's line leaves its sagittal plane.
                    if leg {
                        if let Some((u1, v1)) = limb_frame(tangent) {
                            nu = u1;
                            nv = v1;
                        }
                    }
                    cur_out = tangent;
                    cur_u = nu;
                    cur_v = nv;

                    let w = resolve_w(&st.weights)?;
                    let col = st.color.unwrap_or(br.default_color);
                    let ru_pos = st.ru_front.unwrap_or(st.ru) * ov * limb_s;
                    let ru_neg = st.ru_back.unwrap_or(st.ru) * ov * limb_s;
                    let rv = st.rv * ov * limb_s;
                    let c_shifted = add(
                        c_pos,
                        add(scale(cur_u, st.muscle_offset[0] * ov * limb_s), scale(cur_v, st.muscle_offset[1] * ov * limb_s)),
                    );
                    let mut cur = Vec::with_capacity(p_len);
                    for &ang in &angs {
                        let (sa, ca) = (dmath::sin_f64(ang), dmath::cos_f64(ang));
                        let ru_eff = if ca >= 0.0 { ru_pos } else { ru_neg };
                        let rho = st.harmonics.as_ref().map_or(1.0, |h| h.eval_clamped(ang));
                        let mut p = add(c_shifted, add(scale(cur_u, ru_eff * rho * ca), scale(cur_v, rv * rho * sa)));
                        let mut wv = w.clone();
                        if !placed_masses.is_empty() {
                            p = mass_push(&placed_masses, Some(&br.name), c_shifted, p, &mut wv);
                        }
                        if p[0] < 0.004 * ov {
                            p[0] = 0.004 * ov;
                        }
                        cur.push(mesh.push_vert(GVert::new(p, col, wv, false)));
                    }
                    let v0 = br_v0 + (br_v1 - br_v0) * (si as f64 / n_st as f64);
                    let v1 = br_v0 + (br_v1 - br_v0) * ((si + 1) as f64 / n_st as f64);
                    for k in 0..p_len {
                        let kn = (k + 1) % p_len;
                        let u0 = 0.64 + 0.34 * (k as f64 / p_len as f64);
                        let u1 = 0.64 + 0.34 * ((k + 1) as f64 / p_len as f64);
                        mesh.push_quad_uv([prev[k], prev[kn], cur[kn], cur[k]], [[u0, v0], [u1, v0], [u1, v1], [u0, v1]]);
                    }
                    prev = cur;
                    prev_c = c_pos;
                }

                // Cap distal end (with optional extruded digits on `2x3` / `P = 10` or `2x2` / `P = 8`!).
                if let Some(dig) = &br.digits {
                    let dw = resolve_w(&dig.weights)?;
                    let dcol = dig.color.unwrap_or(br.default_color);
                    let ddir = unit(dig.direction);
                    let dlen = dig.length * ov * limb_s;
                    let drad = dig.radius * ov * limb_s;
                    // The toes stand side by side across the last ring: on a limb in the cranial
                    // frame the ladder of toe quads starts at the ring's most lateral vertex (the
                    // first toe on `+lat`); other branches keep the rim's first vertex.
                    let lat0 = unit(cross([0.0, 1.0, 0.0], ddir));
                    let s0 = if br.cranial_frame && p_len > 0 {
                        let mut best = 0;
                        for k in 1..p_len {
                            if dot(mesh.verts[prev[k]].pos, lat0) > dot(mesh.verts[prev[best]].pos, lat0) {
                                best = k;
                            }
                        }
                        best
                    } else {
                        0
                    };
                    let pv = |i: usize| prev[(s0 + i) % p_len.max(1)];
                    let toe_quads: Vec<[usize; 4]> = match p_len {
                        10 => vec![
                            [pv(9), pv(0), pv(1), pv(2)],
                            [pv(8), pv(9), pv(2), pv(3)],
                            [pv(7), pv(8), pv(3), pv(4)],
                            [pv(6), pv(7), pv(4), pv(5)],
                        ],
                        8 => vec![
                            [pv(7), pv(0), pv(1), pv(2)],
                            [pv(6), pv(7), pv(2), pv(3)],
                            [pv(5), pv(6), pv(3), pv(4)],
                        ],
                        4 => vec![[prev[0], prev[1], prev[2], prev[3]]],
                        _ => Vec::new(),
                    };
                    if toe_quads.is_empty() {
                        cap_branch_loop(&mut mesh, &prev, cur_out, 0.005 * ov, [0.65, 0.97, br_cap_v0, br_cap_v1]);
                    } else {
                        let nt = toe_quads.len();
                        let lat = unit(cross([0.0, 1.0, 0.0], ddir));
                        let up = unit(cross(ddir, lat));
                        let u_step = 0.32 / nt.max(1) as f64;
                        for (ti, q) in toe_quads.into_iter().enumerate() {
                            let s_frac = if nt > 1 { 1.0 - 2.0 * (ti as f64 / (nt - 1) as f64) } else { 0.0 };
                            let tdir = unit(add(ddir, scale(lat, s_frac * dig.spread)));
                            let tu = unit(cross(up, tdir));
                            let tv = unit(cross(tdir, tu));
                            let qc = scale(
                                add(add(mesh.verts[q[0]].pos, mesh.verts[q[1]].pos), add(mesh.verts[q[2]].pos, mesh.verts[q[3]].pos)),
                                0.25,
                            );
                            let mid_boost = 1.0 + 0.14 * (1.0 - s_frac * s_frac);
                            let rings = [
                                (add(qc, scale(tdir, dlen * 0.45 * mid_boost)), tu, tv, drad * 1.0, drad * 0.85),
                                (add(qc, scale(tdir, dlen * 0.85 * mid_boost)), tu, tv, drad * 0.86, drad * 0.72),
                                (add(qc, scale(tdir, dlen * mid_boost)), tu, tv, drad * 0.45, drad * 0.42),
                            ];
                            let du0 = 0.65 + ti as f64 * u_step;
                            let du1 = du0 + u_step * 0.88;
                            extrude_gen_quad_tube(&mut mesh, q, &rings, dcol, &dw, [du0, du1, br_cap_v0, br_cap_v1]);
                        }
                    }
                } else {
                    cap_branch_loop(&mut mesh, &prev, cur_out, 0.006 * ov, [0.65, 0.97, br_cap_v0, br_cap_v1]);
                }
            }
        }
    }

    // --- 5. Mirror across X = 0, run Catmull-Clark subdiv, ground mesh + spheres by `ground_shift` ---
    let full_cage = mesh.mirror_x(&mirror_bone);
    let mut final_mesh = full_cage.subdivide(subdiv);
    if ground_shift != 0.0 {
        for v in &mut final_mesh.verts {
            v.pos[1] -= ground_shift;
        }
    }
    // An upright limb (a branch in the cranial frame) stands on a pad pressed flat on the ground:
    // subdivision lifts a ring's lowest vertex by an amount that follows the ring's shape and the
    // frame's turn, so the plan sets its sole a little below the ground and a vertex at most
    // `0.007 * overall` below it stands on it. A vertex lower than that is left where it is, so a
    // limb that really reaches under the ground still shows (the grounding checks read it).
    if data.branches.iter().any(|b| b.cranial_frame) {
        let tol = 0.007 * ov;
        for v in &mut final_mesh.verts {
            if v.pos[1] < 0.0 && v.pos[1] > -tol {
                v.pos[1] = 0.0;
            }
        }
    }
    let (mut body, body_joints, body_weights, body_tri_uvs) = final_mesh.to_shape_and_skin();
    assign_plan_zones(&mut body, &body_joints, &body_weights, &rig);

    // --- 6. Build separate closed spheres (e.g. eyeballs) ---
    let mut extras = Shape {
        positions: Vec::new(),
        colors: Vec::new(),
        tris: Vec::new(),
        tags: Vec::new(),
        bevel_tint: None,
        owners: Vec::new(),
        zones: Vec::new(),
    };
    let mut extra_joints = Vec::new();
    let mut extra_weights = Vec::new();
    let mut extra_tri_uvs = Vec::new();
    for sp in &data.spheres {
        let Some(&bi) = bone_idx.get(&sp.bone) else {
            return Err(PlanDataError::UnknownBone { name: sp.bone.clone() });
        };
        let c_l = data.map_point(sp.center, &sp.scale_group);
        let c_l_ground = [c_l[0], c_l[1] - ground_shift, c_l[2]];
        let rad = sp.radius * ov * if sp.scale_group == "head" { data.scale_val("head_scale") } else { 1.0 };
        let fwd = unit(sp.forward);
        let tri_before = extras.tris.len();
        append_sphere_part(&mut extras, &mut extra_joints, &mut extra_weights, &mut extra_tri_uvs, c_l_ground, rad, fwd, bi as u8, sp);
        if sp.mirror && c_l[0].abs() > 1e-5 {
            let c_r = [-c_l_ground[0], c_l_ground[1], c_l_ground[2]];
            let fwd_r = unit([-fwd[0], fwd[1], fwd[2]]);
            append_sphere_part(&mut extras, &mut extra_joints, &mut extra_weights, &mut extra_tri_uvs, c_r, rad, fwd_r, mirror_bone[bi] as u8, sp);
        }
        let sp_zone = if sp.name.contains("eye") {
            crate::shape::AnatomicalZone::Eyes.id()
        } else {
            crate::shape::AnatomicalZone::of_creature_bone(&sp.bone)
                .map_or(crate::shape::AnatomicalZone::Appendage.id(), crate::shape::AnatomicalZone::id)
        };
        extras.zones.resize(extras.tris.len(), sp_zone);
        let _ = tri_before;
    }

    Ok(BuiltPlanBody {
        body,
        extras,
        rig,
        skeleton,
        nodes,
        body_joints,
        body_weights,
        extra_joints,
        extra_weights,
        body_tri_uvs,
        extra_tri_uvs,
        poses: data.poses.clone(),
    })
}

/// Populates `body.zones` (1:1 with `body.tris`) from each triangle's dominant bone weight,
/// preserving `TAG_ORAL` -> [`crate::shape::AnatomicalZone::Oral`].
fn assign_plan_zones(body: &mut Shape, joints: &[[u8; 4]], weights: &[[u8; 4]], rig: &Rig) {
    use crate::shape::{AnatomicalZone, TAG_ORAL, ZONE_NONE};
    let bone_zones: Vec<u16> = rig
        .bones
        .iter()
        .map(|b| AnatomicalZone::of_creature_bone(&b.name).map_or(ZONE_NONE, AnatomicalZone::id))
        .collect();
    let mut zones = Vec::with_capacity(body.tris.len());
    for (ti, tri) in body.tris.iter().enumerate() {
        if body.tags.get(ti).copied() == Some(TAG_ORAL) {
            zones.push(AnatomicalZone::Oral.id());
            continue;
        }
        let mut z_acc = [0u32; 32];
        for &v in tri {
            let vi = v as usize;
            if let (Some(js), Some(ws)) = (joints.get(vi), weights.get(vi)) {
                for (&b, &w) in js.iter().zip(ws) {
                    if w == 0 {
                        continue;
                    }
                    let zid = bone_zones.get(b as usize).copied().unwrap_or(ZONE_NONE);
                    if (zid as usize) < z_acc.len() {
                        z_acc[zid as usize] += u32::from(w);
                    }
                }
            }
        }
        let mut best_z = ZONE_NONE;
        let mut best_w = 0u32;
        for (zid, &w) in z_acc.iter().enumerate() {
            if w > best_w {
                best_w = w;
                best_z = zid as u16;
            }
        }
        zones.push(best_z);
    }
    body.zones = zones;
}

// =================================================================================================
// Generic N-bone QuadMesh & Catmull-Clark helpers

type D3 = [f64; 3];

#[inline]
fn add(a: D3, b: D3) -> D3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

#[inline]
fn sub(a: D3, b: D3) -> D3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
fn scale(a: D3, s: f64) -> D3 {
    [a[0] * s, a[1] * s, a[2] * s]
}

#[inline]
fn dot(a: D3, b: D3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
fn cross(a: D3, b: D3) -> D3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

#[inline]
fn norm(a: D3) -> f64 {
    dot(a, a).sqrt()
}

#[inline]
fn unit(a: D3) -> D3 {
    let l = norm(a);
    if l > 1e-12 { scale(a, 1.0 / l) } else { [0.0, 1.0, 0.0] }
}

#[inline]
fn lerp3(a: D3, b: D3, t: f64) -> D3 {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

fn lerp_rgba(a: Rgba, b: Rgba, t: f32) -> Rgba {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
        a[3] + (b[3] - a[3]) * t,
    ]
}

fn blend_bone(w: &mut [f64], target_bone: usize, alpha: f64) {
    let a = alpha.clamp(0.0, 1.0);
    for x in w.iter_mut() {
        *x *= 1.0 - a;
    }
    w[target_bone] += a;
}

/// A leg's ring frame square to `t` (the cranial frame on a limb that runs down from its
/// patch, built on the `+x` side): `v` the body's lateral axis turned inward (`-x` square to
/// `t`) and `u = v x t`, which points to the head on a limb going straight down and up on a paw
/// lying forward. `None` when `t` runs within about 17 degrees of the lateral axis.
fn limb_frame(t: D3) -> Option<(D3, D3)> {
    let lat = sub([-1.0, 0.0, 0.0], scale(t, -t[0]));
    if norm(lat) <= 0.3 {
        return None;
    }
    let v = unit(lat);
    Some((unit(cross(v, t)), v))
}

/// Parallel-transports orthonormal `(u, v)` from normal `old_n` onto normal `new_n` with zero twist.
fn transport_frame(old_n: D3, u: D3, v: D3, new_n: D3) -> (D3, D3) {
    let axis = cross(old_n, new_n);
    let sin_a = norm(axis);
    let cos_a = dot(old_n, new_n).clamp(-1.0, 1.0);
    if sin_a < 1e-8 {
        return (u, v);
    }
    let k = scale(axis, 1.0 / sin_a);
    let rot = |vec: D3| -> D3 {
        add(add(scale(vec, cos_a), scale(cross(k, vec), sin_a)), scale(k, dot(k, vec) * (1.0 - cos_a)))
    };
    let nu = unit(rot(u));
    let nv = unit(cross(new_n, nu));
    (nu, nv)
}

#[derive(Clone, Debug)]
struct GVert {
    pos: D3,
    color: Rgba,
    weights: Vec<f64>,
    on_midline: bool,
}

impl GVert {
    fn new(mut pos: D3, color: Rgba, weights: Vec<f64>, on_midline: bool) -> Self {
        if on_midline {
            pos[0] = 0.0;
        }
        GVert { pos, color, weights, on_midline }
    }

    fn avg(list: &[&GVert], n_bones: usize) -> GVert {
        let inv = 1.0 / list.len() as f64;
        let inv_f = inv as f32;
        let mut pos = [0.0; 3];
        let mut color = [0.0f32; 4];
        let mut weights = vec![0.0; n_bones];
        let mut all_mid = true;
        for v in list {
            all_mid &= v.on_midline;
            for (dst, &src) in pos.iter_mut().zip(&v.pos) {
                *dst += src * inv;
            }
            for (dst, &src) in color.iter_mut().zip(&v.color) {
                *dst += src * inv_f;
            }
            for (dst, &src) in weights.iter_mut().zip(&v.weights) {
                *dst += src * inv;
            }
        }
        if all_mid {
            pos[0] = 0.0;
        }
        GVert { pos, color, weights, on_midline: all_mid }
    }
}

#[derive(Clone, Debug)]
struct GenQuadMesh {
    n_bones: usize,
    verts: Vec<GVert>,
    quads: Vec<[usize; 4]>,
    quad_uvs: Vec<[[f64; 2]; 4]>,
}

type ShapeSkinUvs = (Shape, Vec<[u8; 4]>, Vec<[u8; 4]>, Vec<[[f32; 2]; 3]>);

impl GenQuadMesh {
    fn new(n_bones: usize) -> Self {
        Self { n_bones, verts: Vec::new(), quads: Vec::new(), quad_uvs: Vec::new() }
    }

    fn push_vert(&mut self, v: GVert) -> usize {
        let id = self.verts.len();
        self.verts.push(v);
        id
    }

    fn push_quad_uv(&mut self, q: [usize; 4], uv: [[f64; 2]; 4]) {
        self.quads.push(q);
        self.quad_uvs.push(uv);
    }

    fn mirror_x(&self, mirror_bone: &[usize]) -> GenQuadMesh {
        let mut out = self.clone();
        let mut mirror_of = vec![0usize; self.verts.len()];
        for (i, v) in self.verts.iter().enumerate() {
            if v.on_midline {
                let mut sym = vec![0.0f64; self.n_bones];
                for (b, &mb) in mirror_bone.iter().enumerate() {
                    if mb == b {
                        sym[b] = v.weights[b];
                    } else {
                        let half = 0.5 * (v.weights[b] + v.weights[mb]);
                        sym[b] = half;
                        sym[mb] = half;
                    }
                }
                out.verts[i].weights = sym;
                mirror_of[i] = i;
            } else {
                let mut mw = vec![0.0f64; self.n_bones];
                for (b, &val) in v.weights.iter().enumerate() {
                    mw[mirror_bone[b]] = val;
                }
                mirror_of[i] = out.push_vert(GVert {
                    pos: [-v.pos[0], v.pos[1], v.pos[2]],
                    color: v.color,
                    weights: mw,
                    on_midline: false,
                });
            }
        }
        let mirror_uv = |uv: [f64; 2]| -> [f64; 2] {
            // Trunk island `[0.0, 0.62]` reflects across dorsal midline `u = 0.31` so left & right
            // halves meet seamlessly down the spine/face with zero dorsal UV seam.
            // Oral islands `[0.64, 0.78]` (v < 0.30) reflect across palate midline `u = 0.71`.
            let u = if uv[0] <= 0.625 {
                (0.62 - uv[0]).clamp(0.0, 0.62)
            } else if uv[1] < 0.30 && uv[0] <= 0.79 {
                (1.42 - uv[0]).clamp(0.64, 0.78)
            } else {
                uv[0]
            };
            [u, uv[1]]
        };
        for (&[a, b, c, d], &[ua, ub, uc, ud]) in self.quads.iter().zip(&self.quad_uvs) {
            out.push_quad_uv(
                [mirror_of[a], mirror_of[d], mirror_of[c], mirror_of[b]],
                [mirror_uv(ua), mirror_uv(ud), mirror_uv(uc), mirror_uv(ub)],
            );
        }
        out
    }

    fn subdivide_once(&self) -> GenQuadMesh {
        let nv = self.verts.len();
        let nf = self.quads.len();
        let nb = self.n_bones;
        let face_pts: Vec<GVert> = self
            .quads
            .iter()
            .map(|&[a, b, c, d]| GVert::avg(&[&self.verts[a], &self.verts[b], &self.verts[c], &self.verts[d]], nb))
            .collect();
        let mut edge_faces: BTreeMap<(usize, usize), Vec<usize>> = BTreeMap::new();
        for (fi, &q) in self.quads.iter().enumerate() {
            for k in 0..4 {
                let (a, b) = (q[k], q[(k + 1) % 4]);
                edge_faces.entry((a.min(b), a.max(b))).or_default().push(fi);
            }
        }
        let mut edge_idx: BTreeMap<(usize, usize), usize> = BTreeMap::new();
        let mut edge_pts: Vec<GVert> = Vec::with_capacity(edge_faces.len());
        let mut r_pos = vec![[0.0; 3]; nv];
        let mut r_col = vec![[0.0f32; 4]; nv];
        let mut r_w = vec![vec![0.0; nb]; nv];
        let mut valence = vec![0usize; nv];
        for (&(a, b), fs) in &edge_faces {
            let va = &self.verts[a];
            let vb = &self.verts[b];
            let mid = GVert::avg(&[va, vb], nb);
            for u in [a, b] {
                valence[u] += 1;
                for (dst, &src) in r_pos[u].iter_mut().zip(&mid.pos) {
                    *dst += src;
                }
                for (dst, &src) in r_col[u].iter_mut().zip(&mid.color) {
                    *dst += src;
                }
                for (dst, &src) in r_w[u].iter_mut().zip(&mid.weights) {
                    *dst += src;
                }
            }
            let mut ep = if fs.len() == 2 {
                GVert::avg(&[va, vb, &face_pts[fs[0]], &face_pts[fs[1]]], nb)
            } else {
                mid
            };
            if va.on_midline && vb.on_midline {
                ep.pos[0] = 0.0;
                ep.on_midline = true;
            }
            edge_idx.insert((a, b), nv + nf + edge_pts.len());
            edge_pts.push(ep);
        }
        let mut q_pos = vec![[0.0; 3]; nv];
        let mut q_col = vec![[0.0f32; 4]; nv];
        let mut q_w = vec![vec![0.0; nb]; nv];
        let mut f_count = vec![0usize; nv];
        for (fi, &q) in self.quads.iter().enumerate() {
            let fp = &face_pts[fi];
            for v in q {
                f_count[v] += 1;
                for (dst, &src) in q_pos[v].iter_mut().zip(&fp.pos) {
                    *dst += src;
                }
                for (dst, &src) in q_col[v].iter_mut().zip(&fp.color) {
                    *dst += src;
                }
                for (dst, &src) in q_w[v].iter_mut().zip(&fp.weights) {
                    *dst += src;
                }
            }
        }
        let mut verts = Vec::with_capacity(nv + nf + edge_pts.len());
        for (i, v) in self.verts.iter().enumerate() {
            let n = valence[i];
            if n == 0 || f_count[i] == 0 {
                verts.push(v.clone());
                continue;
            }
            let nf_f = f_count[i] as f64;
            let n_f = n as f64;
            let mut pos = [0.0; 3];
            let mut col = [0.0f32; 4];
            let mut w = vec![0.0; nb];
            for ((dst, (&qp, &rp)), &vp) in pos.iter_mut().zip(q_pos[i].iter().zip(&r_pos[i])).zip(&v.pos) {
                *dst = (qp / nf_f + 2.0 * (rp / n_f) + (n_f - 3.0) * vp) / n_f;
            }
            for ((dst, (&qc, &rc)), &vc) in col.iter_mut().zip(q_col[i].iter().zip(&r_col[i])).zip(&v.color) {
                *dst = ((qc / f_count[i] as f32 + 2.0 * (rc / n as f32) + (n as f32 - 3.0) * vc) / n as f32).clamp(0.0, 1.0);
            }
            let mut ws = 0.0;
            for ((dst, (&qw, &rw)), &vw) in w.iter_mut().zip(q_w[i].iter().zip(&r_w[i])).zip(&v.weights) {
                let val = ((qw / nf_f + 2.0 * (rw / n_f) + (n_f - 3.0) * vw) / n_f).max(0.0);
                *dst = val;
                ws += val;
            }
            if ws > 1e-12 {
                for x in &mut w {
                    *x /= ws;
                }
            } else if nb > 1 {
                w[1] = 1.0;
            }
            if v.on_midline {
                pos[0] = 0.0;
            }
            verts.push(GVert { pos, color: col, weights: w, on_midline: v.on_midline });
        }
        verts.extend(face_pts);
        verts.extend(edge_pts);
        let mut quads = Vec::with_capacity(nf * 4);
        let mut quad_uvs = Vec::with_capacity(nf * 4);
        let mid2 = |p: [f64; 2], q: [f64; 2]| [0.5 * (p[0] + q[0]), 0.5 * (p[1] + q[1])];
        for (fi, (&[a, b, c, d], &[ua, ub, uc, ud])) in self.quads.iter().zip(&self.quad_uvs).enumerate() {
            let f = nv + fi;
            let eab = edge_idx[&(a.min(b), a.max(b))];
            let ebc = edge_idx[&(b.min(c), b.max(c))];
            let ecd = edge_idx[&(c.min(d), c.max(d))];
            let eda = edge_idx[&(d.min(a), d.max(a))];
            let uf = [0.25 * (ua[0] + ub[0] + uc[0] + ud[0]), 0.25 * (ua[1] + ub[1] + uc[1] + ud[1])];
            let uab = mid2(ua, ub);
            let ubc = mid2(ub, uc);
            let ucd = mid2(uc, ud);
            let uda = mid2(ud, ua);
            quads.push([a, eab, f, eda]);
            quad_uvs.push([ua, uab, uf, uda]);
            quads.push([eab, b, ebc, f]);
            quad_uvs.push([uab, ub, ubc, uf]);
            quads.push([f, ebc, c, ecd]);
            quad_uvs.push([uf, ubc, uc, ucd]);
            quads.push([eda, f, ecd, d]);
            quad_uvs.push([uda, uf, ucd, ud]);
        }
        GenQuadMesh { n_bones: nb, verts, quads, quad_uvs }
    }

    fn subdivide(&self, levels: u32) -> GenQuadMesh {
        let mut cur = self.clone();
        for _ in 0..levels.min(2) {
            cur = cur.subdivide_once();
        }
        cur
    }

    fn to_shape_and_skin(&self) -> ShapeSkinUvs {
        let positions: Vec<V3> = self.verts.iter().map(|v| canon([v.pos[0] as f32, v.pos[1] as f32, v.pos[2] as f32])).collect();
        let colors: Vec<Rgba> = self.verts.iter().map(|v| v.color).collect();
        let mut tris = Vec::with_capacity(self.quads.len() * 2);
        let mut tri_uvs = Vec::with_capacity(self.quads.len() * 2);
        let uv32 = |u: [f64; 2]| [u[0] as f32, u[1] as f32];
        for (&[a, b, c, d], &[ua, ub, uc, ud]) in self.quads.iter().zip(&self.quad_uvs) {
            let (pa, pb, pc, pd) = (self.verts[a].pos, self.verts[b].pos, self.verts[c].pos, self.verts[d].pos);
            let dac = dot(sub(pa, pc), sub(pa, pc));
            let dbd = dot(sub(pb, pd), sub(pb, pd));
            let split_ac = if (dac - dbd).abs() > 1e-14 {
                dac < dbd
            } else {
                let ka = (pa[0].abs() + pc[0].abs(), pa[1] + pc[1], pa[2] + pc[2]);
                let kb = (pb[0].abs() + pd[0].abs(), pb[1] + pd[1], pb[2] + pd[2]);
                ka.0.total_cmp(&kb.0).then(ka.1.total_cmp(&kb.1)).then(ka.2.total_cmp(&kb.2)).is_le()
            };
            if split_ac {
                tris.push([a as u32, b as u32, c as u32]);
                tri_uvs.push([uv32(ua), uv32(ub), uv32(uc)]);
                tris.push([a as u32, c as u32, d as u32]);
                tri_uvs.push([uv32(ua), uv32(uc), uv32(ud)]);
            } else {
                tris.push([a as u32, b as u32, d as u32]);
                tri_uvs.push([uv32(ua), uv32(ub), uv32(ud)]);
                tris.push([b as u32, c as u32, d as u32]);
                tri_uvs.push([uv32(ub), uv32(uc), uv32(ud)]);
            }
        }
        let tags = vec![TAG_FACE; tris.len()];
        let mut joints = Vec::with_capacity(self.verts.len());
        let mut weights = Vec::with_capacity(self.verts.len());
        for v in &self.verts {
            let (j, w) = quantize_weights(&v.weights);
            joints.push(j);
            weights.push(w);
        }
        (Shape { positions, colors, tris, tags, bevel_tint: None, owners: Vec::new(), zones: Vec::new() }, joints, weights, tri_uvs)
    }
}

/// Closes one half of a split mouth front ring (`ring_up` for upper snout/beak, `ring_lo` for
/// lower mandible/beak) with pure quads and zero poles.
///
/// `ring` runs from midline `ring[0]` down/around to midline `ring[len - 1]` with `len >= 4`.
/// For `is_upper == true`, `ring = [dorsal..outer_upper, u_lip, u_in, u_pal]` and the last
/// midline vertex sits on the anterior upper-lip edge (`u_lip.y`, `z + 0.55 * bulge`) so the
/// underside wraps cleanly into the palate. For `is_upper == false`,
/// `ring = [l_flr, l_in, l_lip, outer_lower..chin]` and the first midline vertex sits on the
/// anterior lower-lip edge (`l_lip.y`, `z + 0.45 * bulge`) so the top lip wraps cleanly into the
/// mouth floor.
fn push_split_front_cap(mesh: &mut GenQuadMesh, ring: &[usize], z_bulge: f64, is_upper: bool) {
    let n = ring.len();
    if n < 4 {
        return;
    }
    let v_edge = if is_upper { 1.0 } else { 0.99 };
    let u_of = |idx: usize| -> f64 { 0.31 + 0.30 * (idx as f64 / (n - 1) as f64) };
    if n == 4 {
        mesh.push_quad_uv(
            [ring[0], ring[3], ring[2], ring[1]],
            [[0.31, v_edge], [0.31, v_edge], [u_of(2), v_edge], [u_of(1), v_edge]],
        );
        return;
    }
    let nm = n - 4;
    let mut mid = Vec::with_capacity(nm);
    if is_upper {
        let top = mesh.verts[ring[0]].clone();
        let lip = mesh.verts[ring[n - 3]].clone();
        for i in 0..nm {
            let t = (i + 1) as f64 / nm as f64;
            let (p, col, w) = if i + 1 == nm {
                let p = [0.0, lip.pos[1], lip.pos[2] + z_bulge * 0.55];
                (p, lip.color, lip.weights.clone())
            } else {
                let bulge = z_bulge * dmath::sin_cos_deg(t * 150.0).0;
                let y = top.pos[1] * (1.0 - t) + lip.pos[1] * t;
                let z = top.pos[2] * (1.0 - t) + lip.pos[2] * t + bulge;
                let col = lerp_rgba(top.color, lip.color, t as f32);
                let w: Vec<f64> = top.weights.iter().zip(&lip.weights).map(|(&a, &b)| a * (1.0 - t) + b * t).collect();
                ([0.0, y, z], col, w)
            };
            mid.push(mesh.push_vert(GVert::new(p, col, w, true)));
        }
    } else {
        let lip = mesh.verts[ring[2]].clone();
        let bot = mesh.verts[ring[n - 1]].clone();
        for i in 0..nm {
            let (p, col, w) = if i == 0 {
                let p = [0.0, lip.pos[1], lip.pos[2] + z_bulge * 0.45];
                (p, lip.color, lip.weights.clone())
            } else {
                let t = i as f64 / nm as f64;
                let bulge = z_bulge * 0.75 * dmath::sin_cos_deg((1.0 - t) * 150.0).0;
                let y = lip.pos[1] * (1.0 - t) + bot.pos[1] * t;
                let z = lip.pos[2] * (1.0 - t) + bot.pos[2] * t + bulge;
                let col = lerp_rgba(lip.color, bot.color, t as f32);
                let w: Vec<f64> = lip.weights.iter().zip(&bot.weights).map(|(&a, &b)| a * (1.0 - t) + b * t).collect();
                ([0.0, y, z], col, w)
            };
            mid.push(mesh.push_vert(GVert::new(p, col, w, true)));
        }
    }

    // Emit front-facing (`+Z`) quads with edges opposite to `ring[k] -> ring[k+1]`.
    mesh.push_quad_uv(
        [ring[0], mid[0], ring[2], ring[1]],
        [[0.31, v_edge], [0.31, v_edge], [u_of(2), v_edge], [u_of(1), v_edge]],
    );
    for i in 0..(nm - 1) {
        mesh.push_quad_uv(
            [mid[i], mid[i + 1], ring[i + 3], ring[i + 2]],
            [[0.31, v_edge], [0.31, v_edge], [u_of(i + 3), v_edge], [u_of(i + 2), v_edge]],
        );
    }
    mesh.push_quad_uv(
        [mid[nm - 1], ring[n - 1], ring[n - 2], ring[n - 3]],
        [[0.31, v_edge], [0.31, v_edge], [u_of(n - 2), v_edge], [u_of(n - 3), v_edge]],
    );
}

/// Closes a `TRUNK_COLS = 9` `+X` half-ring (`0` top midline .. `8` bottom midline) with 6 pure
/// quads and 5 midline vertices (zero poles, outward CCW).
fn push_half_ring_cap(
    mesh: &mut GenQuadMesh,
    ring: &[usize; TRUNK_COLS],
    z_bulge: f64,
    ov: f64,
    front: bool,
    mouth_cap: Option<(usize, Rgba)>,
) {
    let top = mesh.verts[ring[0]].clone();
    let bot = mesh.verts[ring[TRUNK_COLS - 1]].clone();
    let mut mid = [0usize; 5];
    for (i, slot) in mid.iter_mut().enumerate() {
        let t = (i + 1) as f64 / 6.0;
        let bulge = z_bulge * dmath::sin_cos_deg(t * 180.0).0;
        let mut z = top.pos[2] * (1.0 - t) + bot.pos[2] * t + bulge;
        let mut col = lerp_rgba(top.color, bot.color, t as f32);
        let w: Vec<f64> = top.weights.iter().zip(&bot.weights).map(|(&a, &b)| a * (1.0 - t) + b * t).collect();
        if let Some((split_col, oral_c)) = mouth_cap {
            let split_idx = split_col.saturating_sub(2).min(4);
            if i == split_idx || i == split_idx.saturating_add(1).min(4) {
                z -= 0.048 * ov;
                col = oral_c;
            }
        }
        let p = [0.0, top.pos[1] * (1.0 - t) + bot.pos[1] * t, z];
        *slot = mesh.push_vert(GVert::new(p, col, w, true));
    }
    let v_end = if front { 1.0 } else { 0.0 };
    let u_c = |c: usize| 0.31 + 0.31 * (c as f64 / (TRUNK_COLS - 1) as f64);
    let back_quads = [
        ([ring[0], ring[1], ring[2], mid[0]], [[u_c(0), v_end], [u_c(1), v_end], [u_c(2), v_end], [0.31, v_end]]),
        ([mid[0], ring[2], ring[3], mid[1]], [[0.31, v_end], [u_c(2), v_end], [u_c(3), v_end], [0.31, v_end]]),
        ([mid[1], ring[3], ring[4], mid[2]], [[0.31, v_end], [u_c(3), v_end], [u_c(4), v_end], [0.31, v_end]]),
        ([mid[2], ring[4], ring[5], mid[3]], [[0.31, v_end], [u_c(4), v_end], [u_c(5), v_end], [0.31, v_end]]),
        ([mid[3], ring[5], ring[6], mid[4]], [[0.31, v_end], [u_c(5), v_end], [u_c(6), v_end], [0.31, v_end]]),
        ([mid[4], ring[6], ring[7], ring[8]], [[0.31, v_end], [u_c(6), v_end], [u_c(7), v_end], [u_c(8), v_end]]),
    ];
    for (q, uv) in back_quads {
        if front {
            mesh.push_quad_uv([q[0], q[3], q[2], q[1]], [uv[0], uv[3], uv[2], uv[1]]);
        } else {
            mesh.push_quad_uv(q, uv);
        }
    }
}

/// Closes a branch distal loop of length 4, 6, 8, or 10 with pure quads (outward CCW),
/// placing its UVs strictly inside its own branch's disjoint `[u0..u1] x [v0..v1]` atlas strip.
fn cap_branch_loop(mesh: &mut GenQuadMesh, loop_v: &[usize], out_dir: D3, bulge: f64, uv_rect: [f64; 4]) {
    let [u0, u1, v0, v1] = uv_rect;
    let um = 0.5 * (u0 + u1);
    let vm = 0.5 * (v0 + v1);
    let quad_uv = [[u0, v0], [u1, v0], [u1, v1], [u0, v1]];
    match loop_v.len() {
        4 => mesh.push_quad_uv([loop_v[0], loop_v[1], loop_v[2], loop_v[3]], quad_uv),
        6 => {
            mesh.push_quad_uv([loop_v[0], loop_v[1], loop_v[2], loop_v[3]], [[u0, v0], [um, v0], [um, v1], [u0, v1]]);
            mesh.push_quad_uv([loop_v[3], loop_v[4], loop_v[5], loop_v[0]], [[um, v0], [u1, v0], [u1, v1], [um, v1]]);
        }
        8 => {
            let refs: Vec<&GVert> = loop_v.iter().map(|&id| &mesh.verts[id]).collect();
            let mut center = GVert::avg(&refs, mesh.n_bones);
            center.pos = add(center.pos, scale(out_dir, bulge));
            center.on_midline = false;
            let cid = mesh.push_vert(center);
            mesh.push_quad_uv([loop_v[0], loop_v[1], loop_v[2], cid], [[u0, v0], [um, v0], [um, vm], [u0, vm]]);
            mesh.push_quad_uv([loop_v[2], loop_v[3], loop_v[4], cid], [[um, v0], [u1, v0], [u1, vm], [um, vm]]);
            mesh.push_quad_uv([loop_v[4], loop_v[5], loop_v[6], cid], [[um, vm], [u1, vm], [u1, v1], [um, v1]]);
            mesh.push_quad_uv([loop_v[6], loop_v[7], loop_v[0], cid], [[u0, vm], [um, vm], [um, v1], [u0, v1]]);
        }
        10 => {
            let du = (u1 - u0) * 0.25;
            mesh.push_quad_uv([loop_v[9], loop_v[0], loop_v[1], loop_v[2]], [[u0, v0], [u0 + du, v0], [u0 + du, v1], [u0, v1]]);
            mesh.push_quad_uv([loop_v[8], loop_v[9], loop_v[2], loop_v[3]], [[u0 + du, v0], [u0 + 2.0 * du, v0], [u0 + 2.0 * du, v1], [u0 + du, v1]]);
            mesh.push_quad_uv([loop_v[7], loop_v[8], loop_v[3], loop_v[4]], [[u0 + 2.0 * du, v0], [u0 + 3.0 * du, v0], [u0 + 3.0 * du, v1], [u0 + 2.0 * du, v1]]);
            mesh.push_quad_uv([loop_v[6], loop_v[7], loop_v[4], loop_v[5]], [[u0 + 3.0 * du, v0], [u1, v0], [u1, v1], [u0 + 3.0 * du, v1]]);
        }
        n if n >= 12 && n.is_multiple_of(2) => {
            let refs: Vec<&GVert> = loop_v.iter().map(|&id| &mesh.verts[id]).collect();
            let mut center = GVert::avg(&refs, mesh.n_bones);
            center.pos = add(center.pos, scale(out_dir, bulge));
            center.on_midline = false;
            let cid = mesh.push_vert(center);
            let slices = n / 2;
            let du = (u1 - u0) / slices as f64;
            for (si, k) in (0..n).step_by(2).enumerate() {
                let su0 = u0 + si as f64 * du;
                let su1 = su0 + du;
                mesh.push_quad_uv([loop_v[k], loop_v[(k + 1) % n], loop_v[(k + 2) % n], cid], [[su0, v0], [su1, v0], [su1, v1], [su0, v1]]);
            }
        }
        _ => {}
    }
}

fn extrude_gen_quad_tube(
    mesh: &mut GenQuadMesh,
    base_q: [usize; 4],
    rings: &[(D3, D3, D3, f64, f64)],
    color: Rgba,
    wgt: &[f64],
    uv_rect: [f64; 4],
) {
    let [u0, u1, v0, v1] = uv_rect;
    let total_steps = rings.len() + 2;
    let v_at = |step: usize| v0 + (v1 - v0) * (step as f64 / total_steps as f64);
    let u_at = |k: usize| u0 + (u1 - u0) * (k as f64 / 4.0);
    let qpos = base_q.map(|id| mesh.verts[id].pos);
    let q_center = scale(add(add(qpos[0], qpos[1]), add(qpos[2], qpos[3])), 0.25);
    let e01 = sub(qpos[1], qpos[0]);
    let e03 = sub(qpos[3], qpos[0]);
    let q_out = unit(cross(e01, e03));

    let mut prev = [0usize; 4];
    for (slot, &qp) in prev.iter_mut().zip(&qpos) {
        let p = add(lerp3(q_center, qp, 0.78), scale(q_out, 0.002));
        *slot = mesh.push_vert(GVert::new(p, color, wgt.to_vec(), false));
    }
    let (va, vb) = (v_at(0), v_at(1));
    for k in 0..4 {
        let kn = (k + 1) % 4;
        mesh.push_quad_uv([base_q[k], base_q[kn], prev[kn], prev[k]], [[u_at(k), va], [u_at(k + 1), va], [u_at(k + 1), vb], [u_at(k), vb]]);
    }
    // Measure each base corner's exact angle in a twist-free `(u0, v0)` basis perpendicular to
    // `q_out` so even curved outer/inner paw quads extrude with guaranteed 0-degree twist!
    let (u0_ax, v0_ax) = if let Some(&(_, u_in, _, _, _)) = rings.first() {
        let proj = sub(u_in, scale(q_out, dot(u_in, q_out)));
        let u = if norm(proj) > 1e-6 { unit(proj) } else { unit(e01) };
        let v = unit(cross(q_out, u));
        (u, v)
    } else {
        let u = unit(e01);
        (u, unit(cross(q_out, u)))
    };
    let angs: [f64; 4] = qpos.map(|qp| {
        let d = sub(qp, q_center);
        dmath::atan2_f64(dot(d, v0_ax), dot(d, u0_ax))
    });

    for (ri, &(center, u_in, v_in, hu, hv)) in rings.iter().enumerate() {
        let u = if dot(u_in, u0_ax) >= 0.0 { u_in } else { scale(u_in, -1.0) };
        let mut v = if dot(v_in, v0_ax) >= 0.0 { v_in } else { scale(v_in, -1.0) };
        if dot(cross(u, v), q_out) < 0.0 {
            v = scale(v, -1.0);
        }
        let mut cur = [0usize; 4];
        for (slot, &ang) in cur.iter_mut().zip(&angs) {
            let (sa, ca) = (dmath::sin_f64(ang), dmath::cos_f64(ang));
            let c = add(center, add(scale(u, hu * 1.32 * ca), scale(v, hv * 1.32 * sa)));
            *slot = mesh.push_vert(GVert::new(c, color, wgt.to_vec(), false));
        }
        let (sv0, sv1) = (v_at(ri + 1), v_at(ri + 2));
        for k in 0..4 {
            let kn = (k + 1) % 4;
            mesh.push_quad_uv([prev[k], prev[kn], cur[kn], cur[k]], [[u_at(k), sv0], [u_at(k + 1), sv0], [u_at(k + 1), sv1], [u_at(k), sv1]]);
        }
        prev = cur;
    }
    let (vc0, vc1) = (v_at(rings.len() + 1), v_at(total_steps));
    mesh.push_quad_uv(prev, [[u0, vc0], [u1, vc0], [u1, vc1], [u0, vc1]]);
}

#[allow(clippy::too_many_arguments)]
fn append_sphere_part(
    shape: &mut Shape,
    joints: &mut Vec<[u8; 4]>,
    weights: &mut Vec<[u8; 4]>,
    tri_uvs: &mut Vec<[[f32; 2]; 3]>,
    center: D3,
    radius: f64,
    fwd: D3,
    bone: u8,
    sp: &SpherePartDef,
) {
    let up_ref = if fwd[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
    let right = unit(cross(up_ref, fwd));
    let up = unit(cross(fwd, right));
    let n_lon = 16usize;
    let lats_deg: [f64; 9] = [0.0, 14.0, 26.0, 38.0, 56.0, 82.0, 112.0, 146.0, 180.0];
    // Real non-human vertebrates have large pigmented irises (minimal visible white sclera) framed
    // by a dark limbal ring rather than bright white cartoon eyes.
    let iris_deg = (56.0 * (sp.iris_ratio / 0.42).clamp(0.65, 1.35)).min(74.0);
    let pupil_deg = iris_deg * 0.44;
    let limbal_deg = (iris_deg + 14.0).min(96.0);
    let limbal_col = [
        sp.iris_color[0] * 0.32,
        sp.iris_color[1] * 0.30,
        sp.iris_color[2] * 0.28,
        1.0,
    ];
    let outer_sclera = if sp.base_color[0] > 0.78 && sp.base_color[1] > 0.78 && sp.base_color[2] > 0.72 {
        // Softly shadowed warm peri-orbital rim instead of stark bright-white googly sclera.
        [0.24, 0.20, 0.18, 1.0]
    } else {
        sp.base_color
    };
    let color_for = |theta: f64| -> Rgba {
        if theta <= pupil_deg {
            sp.pupil_color
        } else if theta <= iris_deg {
            sp.iris_color
        } else if theta <= limbal_deg {
            limbal_col
        } else {
            outer_sclera
        }
    };
    let push_v = |p: D3, col: Rgba, shape: &mut Shape, joints: &mut Vec<[u8; 4]>, weights: &mut Vec<[u8; 4]>| -> u32 {
        let id = shape.positions.len() as u32;
        shape.positions.push(canon([p[0] as f32, p[1] as f32, p[2] as f32]));
        shape.colors.push(col);
        joints.push([bone, 0, 0, 0]);
        weights.push([255, 0, 0, 0]);
        id
    };
    let front_pole = push_v(add(center, scale(fwd, radius)), sp.pupil_color, shape, joints, weights);
    let mut rings: Vec<Vec<u32>> = Vec::new();
    for &theta in &lats_deg[1..lats_deg.len() - 1] {
        let (st, ct) = dmath::sin_cos_deg(theta);
        let col = color_for(theta);
        let mut ring = Vec::with_capacity(n_lon);
        for j in 0..n_lon {
            let phi = 360.0 * j as f64 / n_lon as f64;
            let (sp_v, cp_v) = dmath::sin_cos_deg(phi);
            let dir = add(scale(fwd, ct), add(scale(right, st * cp_v), scale(up, st * sp_v)));
            ring.push(push_v(add(center, scale(dir, radius)), col, shape, joints, weights));
        }
        rings.push(ring);
    }
    let back_pole = push_v(add(center, scale(fwd, -radius)), sp.base_color, shape, joints, weights);
    let v_of = |lat_idx: usize| (lats_deg[lat_idx] / 180.0) as f32;
    for j in 0..n_lon {
        let jn = (j + 1) % n_lon;
        let u0 = j as f32 / n_lon as f32;
        let u1 = (j + 1) as f32 / n_lon as f32;
        shape.tris.push([front_pole, rings[0][j], rings[0][jn]]);
        tri_uvs.push([[0.5 * (u0 + u1), 0.0], [u0, v_of(1)], [u1, v_of(1)]]);
        shape.tags.push(TAG_FACE);
    }
    for r in 0..(rings.len() - 1) {
        let vr0 = v_of(r + 1);
        let vr1 = v_of(r + 2);
        for j in 0..n_lon {
            let jn = (j + 1) % n_lon;
            let u0 = j as f32 / n_lon as f32;
            let u1 = (j + 1) as f32 / n_lon as f32;
            let (a, b, c, d) = (rings[r][j], rings[r + 1][j], rings[r + 1][jn], rings[r][jn]);
            shape.tris.push([a, b, c]);
            tri_uvs.push([[u0, vr0], [u0, vr1], [u1, vr1]]);
            shape.tris.push([a, c, d]);
            tri_uvs.push([[u0, vr0], [u1, vr1], [u1, vr0]]);
            shape.tags.push(TAG_FACE);
            shape.tags.push(TAG_FACE);
        }
    }
    let last = rings.last().expect("sphere rings");
    let v_last = v_of(lats_deg.len() - 2);
    for j in 0..n_lon {
        let jn = (j + 1) % n_lon;
        let u0 = j as f32 / n_lon as f32;
        let u1 = (j + 1) as f32 / n_lon as f32;
        shape.tris.push([last[j], back_pole, last[jn]]);
        tri_uvs.push([[u0, v_last], [0.5 * (u0 + u1), 1.0], [u1, v_last]]);
        shape.tags.push(TAG_FACE);
    }
}

fn quantize_weights(raw: &[f64]) -> ([u8; 4], [u8; 4]) {
    let mut active: Vec<(u8, f64)> = raw
        .iter()
        .enumerate()
        .skip(1)
        .filter(|&(_, &w)| w > 1e-12)
        .map(|(b, &w)| (b as u8, w))
        .collect();
    if active.is_empty() {
        return ([1.min(raw.len().saturating_sub(1)) as u8, 0, 0, 0], [255, 0, 0, 0]);
    }
    active.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    active.truncate(4);
    let sum: f64 = active.iter().map(|x| x.1).sum();
    let mut slots: Vec<(u8, u32, f64)> = active
        .into_iter()
        .map(|(b, w)| {
            let x = 255.0 * (w / sum);
            let fl = dmath::floor_f64(x);
            (b, fl as u32, x - fl)
        })
        .collect();
    let given: u32 = slots.iter().map(|s| s.1).sum();
    let mut left = 255u32.saturating_sub(given);
    let mut by_rem: Vec<usize> = (0..slots.len()).collect();
    by_rem.sort_by(|&a, &b| slots[b].2.total_cmp(&slots[a].2).then(slots[a].0.cmp(&slots[b].0)));
    let mut at = 0;
    while left > 0 {
        slots[by_rem[at % by_rem.len()]].1 += 1;
        left -= 1;
        at += 1;
    }
    slots.retain(|s| s.1 > 0);
    slots.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let mut j = [0u8; 4];
    let mut u = [0u8; 4];
    for (i, (b, units, _)) in slots.into_iter().take(4).enumerate() {
        j[i] = b;
        u[i] = units.min(255) as u8;
    }
    (j, u)
}

fn finalize_skinned(
    shape: &Shape,
    joints: &[[u8; 4]],
    weights: &[[u8; 4]],
    tri_uvs: &[[[f32; 2]; 3]],
    smooth_angle_deg: f32,
    material: &str,
) -> MeshData {
    let nv = shape.positions.len();
    let face_n: Vec<V3> = shape
        .tris
        .iter()
        .map(|t| math3::tri_normal(shape.positions[t[0] as usize], shape.positions[t[1] as usize], shape.positions[t[2] as usize]))
        .collect();
    let face_u: Vec<V3> = face_n.iter().map(|n| math3::normalize(*n)).collect();
    let mut inc: Vec<Vec<usize>> = vec![Vec::new(); nv];
    for (f, t) in shape.tris.iter().enumerate() {
        for &v in t {
            inc[v as usize].push(f);
        }
    }
    let cos_t = dmath::cos((smooth_angle_deg.max(1.0) as f64 * dmath::PI / 180.0) as f32);
    let mut out = MeshData::default();
    type FinalizeVertKey = (u32, [u32; 3], [u32; 2], [u8; 4]);
    let mut ids: BTreeMap<FinalizeVertKey, u32> = BTreeMap::new();
    let mut tan_acc: Vec<[f64; 3]> = Vec::new();
    let mut bitan_acc: Vec<[f64; 3]> = Vec::new();
    for (f, t) in shape.tris.iter().enumerate() {
        let uvs_f = tri_uvs.get(f).copied().unwrap_or([[0.0, 0.0]; 3]);
        let mut tri = [0u32; 3];
        for (ci, (dst, &tv)) in tri.iter_mut().zip(t).enumerate() {
            let v = tv as usize;
            let mut n = [0.0f32; 3];
            for &g in &inc[v] {
                if math3::dot(face_u[g], face_u[f]) >= cos_t {
                    n = math3::add(n, face_n[g]);
                }
            }
            let mut n = math3::normalize(n);
            if math3::length(n) < 0.5 {
                n = face_u[f];
            }
            let uv = [uvs_f[ci][0] + 0.0, uvs_f[ci][1] + 0.0];
            let c8 = quantize(shape.colors[v]);
            let key = (v as u32, [n[0].to_bits(), n[1].to_bits(), n[2].to_bits()], [uv[0].to_bits(), uv[1].to_bits()], c8);
            *dst = *ids.entry(key).or_insert_with(|| {
                out.positions.push(shape.positions[v]);
                out.normals.push(n);
                out.colors.push(c8);
                out.joints.push(joints[v]);
                out.weights.push(weights[v]);
                out.uvs.push(uv);
                tan_acc.push([0.0; 3]);
                bitan_acc.push([0.0; 3]);
                out.positions.len() as u32 - 1
            });
        }
        // Accumulate area-weighted deterministic analytic tangent/bitangent frame per emitted vertex.
        let p0 = out.positions[tri[0] as usize].map(f64::from);
        let p1 = out.positions[tri[1] as usize].map(f64::from);
        let p2 = out.positions[tri[2] as usize].map(f64::from);
        let dp1 = sub(p1, p0);
        let dp2 = sub(p2, p0);
        let du1 = f64::from(uvs_f[1][0] - uvs_f[0][0]);
        let dv1 = f64::from(uvs_f[1][1] - uvs_f[0][1]);
        let du2 = f64::from(uvs_f[2][0] - uvs_f[0][0]);
        let dv2 = f64::from(uvs_f[2][1] - uvs_f[0][1]);
        let det = du1 * dv2 - du2 * dv1;
        if det.abs() > 1e-12 {
            let sgn = if det >= 0.0 { 1.0 } else { -1.0 };
            let t_dir = scale(sub(scale(dp1, dv2), scale(dp2, dv1)), sgn);
            let b_dir = scale(sub(scale(dp2, du1), scale(dp1, du2)), sgn);
            for &vi in &tri {
                let idx = vi as usize;
                tan_acc[idx] = add(tan_acc[idx], t_dir);
                bitan_acc[idx] = add(bitan_acc[idx], b_dir);
            }
        }
        out.indices.extend_from_slice(&tri);
    }
    out.tangents.reserve(out.positions.len());
    for i in 0..out.positions.len() {
        let n = out.normals[i].map(f64::from);
        let t = tan_acc[i];
        let ortho = sub(t, scale(n, dot(n, t)));
        let ol = norm(ortho);
        let (tx, w) = if ol > 1e-10 {
            let tu = scale(ortho, 1.0 / ol);
            let handed = if dot(cross(n, tu), bitan_acc[i]) < 0.0 { -1.0f32 } else { 1.0f32 };
            ([tu[0] as f32, tu[1] as f32, tu[2] as f32], handed)
        } else {
            let fb = math3::perpendicular(out.normals[i]);
            (fb, 1.0f32)
        };
        let tx = canon(tx);
        out.tangents.push([tx[0], tx[1], tx[2], w]);
    }
    if !out.indices.is_empty() {
        out.parts.push(Part { material: material.into(), first_index: 0, index_count: out.indices.len() as u32, zone_bit: None });
    }
    out
}

// =================================================================================================
// JSON parsing helpers for `BodyPlanData`

fn bone_def_from_json(j: &Json, path: &str) -> Result<BoneDef, PlanDataError> {
    let parent = match j.get("parent") {
        None | Some(Json::Null) => None,
        Some(v) => Some(v.as_str().ok_or_else(|| err(&format!("{path}.parent"), "expected string or null"))?.to_owned()),
    };
    Ok(BoneDef {
        name: req_str(j, "name", path)?.to_owned(),
        parent,
        head: req_vec3(j, "head", path)?,
        tail: req_vec3(j, "tail", path)?,
        mirror: opt_bool(j, "mirror", false),
        scale_group: j.get("scale_group").and_then(Json::as_str).unwrap_or("body").to_owned(),
    })
}

fn section_def_from_json(j: &Json, path: &str) -> Result<SectionDef, PlanDataError> {
    let (color_top, role_top) = opt_rgba_or_role(j, "color_top", "role_top", [0.55, 0.52, 0.48, 1.0], path)?;
    let (color_bottom, role_bottom) = opt_rgba_or_role(j, "color_bottom", "role_bottom", color_top, path)?;
    let role_bottom = role_bottom.or_else(|| if j.get("color_bottom").is_none() { role_top.clone() } else { None });
    Ok(SectionDef {
        center: req_vec3(j, "center", path)?,
        rx: req_f64(j, "rx", path)?,
        ry_up: req_f64(j, "ry_up", path)?,
        ry_dn: req_f64(j, "ry_dn", path)?,
        square: j.get("square").and_then(Json::as_f64).unwrap_or(2.2),
        color_top,
        color_bottom,
        role_top,
        role_bottom,
        weights: weights_from_json(req_val(j, "weights", path)?, &format!("{path}.weights"))?,
        scale_group: j.get("scale_group").and_then(Json::as_str).unwrap_or("body").to_owned(),
        dorsal_crest: opt_f64(j, "dorsal_crest", 0.0, path)?,
        ventral_keel: opt_f64(j, "ventral_keel", 0.0, path)?,
        flank_tuck: opt_f64(j, "flank_tuck", 0.0, path)?,
        shoulder_flare: opt_f64(j, "shoulder_flare", 0.0, path)?,
        haunch_swell: opt_f64(j, "haunch_swell", 0.0, path)?,
        harmonics: opt_harmonics(j, path, true)?,
    })
}

fn opt_harmonics(
    j: &Json,
    path: &str,
    default_symmetric: bool,
) -> Result<Option<crate::vestigium::HarmonicProfile>, PlanDataError> {
    match j.get("harmonics") {
        None | Some(Json::Null) => Ok(None),
        Some(v) => crate::vestigium::HarmonicProfile::from_json(v, default_symmetric)
            .map(Some)
            .map_err(|msg| err(&format!("{path}.harmonics"), &msg)),
    }
}

fn mouth_def_from_json(j: &Json, path: &str) -> Result<MouthDef, PlanDataError> {
    let (oral_color, role) = opt_rgba_or_role(j, "oral_color", "role", [0.24, 0.10, 0.11, 1.0], path)?;
    Ok(MouthDef {
        jaw_bone: req_str(j, "jaw_bone", path)?.to_owned(),
        row_start: req_u32(j, "row_start", path)? as usize,
        row_end: req_u32(j, "row_end", path)? as usize,
        split_col: req_u32(j, "split_col", path)? as usize,
        crease_depth: j.get("crease_depth").and_then(Json::as_f64).unwrap_or(0.18),
        oral_color,
        role,
    })
}

fn branch_def_from_json(j: &Json, path: &str) -> Result<BranchDef, PlanDataError> {
    let av = req_val(j, "attach", path)?;
    let ap = format!("{path}.attach");
    let attach = match req_str(av, "kind", &ap)? {
        "patch" => Attach::Patch {
            row_start: req_u32(av, "row_start", &ap)? as usize,
            col_start: req_u32(av, "col_start", &ap)? as usize,
            row_span: req_u32(av, "row_span", &ap)? as usize,
            col_span: req_u32(av, "col_span", &ap)? as usize,
        },
        "end" => Attach::End { front: opt_bool(av, "front", false) },
        other => return Err(err(&ap, &format!("unknown attach kind '{other}'"))),
    };
    let (default_color, role) = opt_rgba_or_role(j, "color", "role", [0.50, 0.48, 0.44, 1.0], path)?;
    let stations = arr_of(req_val(j, "stations", path)?, &format!("{path}.stations"), |sv, sp| {
        let (st_col, st_role) = opt_rgba_or_role(sv, "color", "role", default_color, sp)?;
        let color = match sv.get("color") {
            None | Some(Json::Null) => None,
            Some(Json::Str(s)) if !s.starts_with('#') => None,
            Some(_) => Some(st_col),
        };
        Ok(BranchStation {
            center: req_vec3(sv, "center", sp)?,
            ru: req_f64(sv, "ru", sp)?,
            rv: req_f64(sv, "rv", sp)?,
            color,
            role: st_role,
            weights: weights_from_json(req_val(sv, "weights", sp)?, &format!("{sp}.weights"))?,
            ru_front: opt_some_f64(sv, "ru_front", sp)?,
            ru_back: opt_some_f64(sv, "ru_back", sp)?,
            muscle_offset: opt_vec2(sv, "muscle_offset", [0.0, 0.0], sp)?,
            harmonics: opt_harmonics(sv, sp, false)?,
        })
    })?;
    let digits = match j.get("digits") {
        None | Some(Json::Null) => None,
        Some(dv) => {
            let dp = format!("{path}.digits");
            let (d_col, d_role) = opt_rgba_or_role(dv, "color", "role", default_color, &dp)?;
            let color = match dv.get("color") {
                None | Some(Json::Null) => None,
                Some(Json::Str(s)) if !s.starts_with('#') => None,
                Some(_) => Some(d_col),
            };
            Some(DigitsDef {
                length: req_f64(dv, "length", &dp)?,
                radius: req_f64(dv, "radius", &dp)?,
                spread: dv.get("spread").and_then(Json::as_f64).unwrap_or(0.16),
                direction: req_vec3(dv, "direction", &dp)?,
                color,
                role: d_role,
                weights: weights_from_json(req_val(dv, "weights", &dp)?, &format!("{dp}.weights"))?,
            })
        }
    };
    Ok(BranchDef {
        name: req_str(j, "name", path)?.to_owned(),
        mirror: opt_bool(j, "mirror", false),
        attach,
        scale_group: j.get("scale_group").and_then(Json::as_str).unwrap_or("body").to_owned(),
        default_color,
        role,
        stations,
        digits,
        cranial_frame: match j.get("frame") {
            None | Some(Json::Null) => false,
            Some(Json::Str(s)) if s == "cranial" => true,
            Some(Json::Str(s)) if s == "patch" => false,
            Some(_) => return Err(err(&format!("{path}.frame"), "expected \"cranial\" or \"patch\"")),
        },
    })
}

fn mass_def_from_json(j: &Json, path: &str) -> Result<MassDef, PlanDataError> {
    let axis = req_vec3(j, "axis", path)?;
    if norm(axis) < 1e-9 {
        return Err(err(&format!("{path}.axis"), "axis must not be zero"));
    }
    let radii = req_vec3(j, "radii", path)?;
    if radii.iter().any(|r| !(1e-6..=100.0).contains(r)) {
        return Err(err(&format!("{path}.radii"), "each radius must be within 1e-6..=100"));
    }
    let on = match req_val(j, "on", path)? {
        Json::Arr(items) if !items.is_empty() && items.len() <= MAX_PLAN_BRANCHES + 1 => items
            .iter()
            .map(|v| v.as_str().map(str::to_owned).ok_or_else(|| err(&format!("{path}.on"), "expected names")))
            .collect::<Result<Vec<_>, _>>()?,
        _ => return Err(err(&format!("{path}.on"), &format!("expected 1..={} names", MAX_PLAN_BRANCHES + 1))),
    };
    let unit_range = |key: &str, default: f64, lo: f64| -> Result<f64, PlanDataError> {
        let v = opt_f64(j, key, default, path)?;
        if (lo..=1.0).contains(&v) { Ok(v) } else { Err(err(&format!("{path}.{key}"), &format!("must be within {lo}..=1"))) }
    };
    Ok(MassDef {
        name: req_str(j, "name", path)?.to_owned(),
        center: req_vec3(j, "center", path)?,
        axis,
        radii,
        blend: unit_range("blend", 0.35, 0.02)?,
        follow: unit_range("follow", 0.5, 0.0)?,
        on,
        weights: match j.get("weights") {
            None | Some(Json::Null) => Vec::new(),
            Some(v) => weights_from_json(v, &format!("{path}.weights"))?,
        },
        scale_group: j.get("scale_group").and_then(Json::as_str).unwrap_or("body").to_owned(),
    })
}

/// A [`MassDef`] placed in the built body's frame (scales applied), with its frame and bone
/// weights resolved.
struct PlacedMass {
    c: D3,
    e: [D3; 3],
    r: [f64; 3],
    k: f64,
    follow: f64,
    w: Vec<f64>,
    on_trunk: bool,
    on_branches: Vec<String>,
}

/// Turns a mass's named bone weights into the rig's weight vector.
type ResolveWeights<'a> = dyn Fn(&[(String, f64)]) -> Result<Vec<f64>, PlanDataError> + 'a;

fn place_masses(
    data: &BodyPlanData,
    resolve_w: &ResolveWeights<'_>,
) -> Result<Vec<PlacedMass>, PlanDataError> {
    let ov = data.scale_val("overall");
    let mut out = Vec::with_capacity(data.masses.len());
    for m in &data.masses {
        let a_raw = unit(m.axis);
        let c = data.map_point(m.center, &m.scale_group);
        let tip = data.map_point(add(m.center, scale(a_raw, m.radii[0])), &m.scale_group);
        let mut e0 = unit(sub(tip, c));
        if norm(e0) < 0.5 {
            e0 = a_raw;
        }
        let x_flat = sub([1.0, 0.0, 0.0], scale(e0, e0[0]));
        let e2 = if norm(x_flat) > 1e-6 { unit(x_flat) } else { unit(cross(e0, [0.0, 0.0, 1.0])) };
        let e1 = unit(cross(e2, e0));
        let r = [m.radii[0] * ov, m.radii[1] * ov, m.radii[2] * ov];
        let w = if m.weights.is_empty() { Vec::new() } else { resolve_w(&m.weights)? };
        out.push(PlacedMass {
            c,
            e: [e0, e1, e2],
            r,
            k: m.blend * r[0].min(r[1]).min(r[2]),
            follow: m.follow,
            w,
            on_trunk: m.on.iter().any(|n| n == "trunk"),
            on_branches: m.on.iter().filter(|n| *n != "trunk").cloned().collect(),
        });
    }
    Ok(out)
}

/// Pushes `p` outward along the ray from `origin` through it to where the ray leaves each mass
/// that shapes `surface` (`None` = the trunk), blending `w` toward the mass's bones as it moves.
fn mass_push(masses: &[PlacedMass], surface: Option<&str>, origin: D3, p: D3, w: &mut [f64]) -> D3 {
    let mut out = p;
    for m in masses {
        let applies = match surface {
            None => m.on_trunk,
            Some(name) => m.on_branches.iter().any(|b| b == name),
        };
        if !applies {
            continue;
        }
        let rel = sub(out, origin);
        let r0 = norm(rel);
        if r0 < 1e-9 {
            continue;
        }
        let d = scale(rel, 1.0 / r0);
        let oc = sub(origin, m.c);
        let o_s = [dot(oc, m.e[0]) / m.r[0], dot(oc, m.e[1]) / m.r[1], dot(oc, m.e[2]) / m.r[2]];
        let d_s = [dot(d, m.e[0]) / m.r[0], dot(d, m.e[1]) / m.r[1], dot(d, m.e[2]) / m.r[2]];
        let a = dot(d_s, d_s);
        let b = dot(o_s, d_s);
        let c = dot(o_s, o_s) - 1.0;
        let disc = b * b - a * c;
        if a < 1e-18 || disc <= 0.0 {
            continue;
        }
        // `disc / a = 1 - dist^2`: 1 through the centre, 0 at a grazing ray.
        let square_on = (disc / a).min(1.0);
        let t_far = (-b + disc.sqrt()) / a;
        let t_near = (-b - disc.sqrt()) / a;
        let k = m.k.max(1e-9);
        // Only a mass the vertex is in, or within `k` of, shapes it: one further along the ray
        // belongs to another part of the body. Fades over that `k`.
        let near = (1.0 - (t_near - r0) / k).clamp(0.0, 1.0);
        if near <= 0.0 {
            continue;
        }
        let x = t_far - r0;
        let beyond = if x >= k {
            x
        } else if x <= -k {
            0.0
        } else {
            (x + k) * (x + k) / (4.0 * k)
        };
        let push = square_on * near * beyond;
        if push <= 0.0 {
            continue;
        }
        out = add(origin, scale(d, r0 + push));
        let alpha = (push / m.r[2].max(1e-9)).clamp(0.0, 1.0) * m.follow;
        if alpha > 0.0 && m.w.len() == w.len() {
            for (wi, mi) in w.iter_mut().zip(&m.w) {
                *wi = *wi * (1.0 - alpha) + mi * alpha;
            }
        }
    }
    out
}

fn sphere_def_from_json(j: &Json, path: &str) -> Result<SpherePartDef, PlanDataError> {
    let (base_color, base_role) = opt_rgba_or_role(j, "base_color", "base_role", [0.92, 0.90, 0.85, 1.0], path)?;
    let (iris_color, iris_role) = opt_rgba_or_role(j, "iris_color", "iris_role", [0.82, 0.58, 0.16, 1.0], path)?;
    let (pupil_color, pupil_role) = opt_rgba_or_role(j, "pupil_color", "pupil_role", [0.05, 0.05, 0.06, 1.0], path)?;
    Ok(SpherePartDef {
        name: req_str(j, "name", path)?.to_owned(),
        bone: req_str(j, "bone", path)?.to_owned(),
        center: req_vec3(j, "center", path)?,
        radius: req_f64(j, "radius", path)?,
        forward: req_vec3(j, "forward", path)?,
        mirror: opt_bool(j, "mirror", true),
        scale_group: j.get("scale_group").and_then(Json::as_str).unwrap_or("head").to_owned(),
        base_color,
        iris_color,
        pupil_color,
        base_role,
        iris_role,
        pupil_role,
        iris_ratio: j.get("iris_ratio").and_then(Json::as_f64).unwrap_or(0.48),
    })
}

fn weights_from_json(j: &Json, path: &str) -> Result<Vec<(String, f64)>, PlanDataError> {
    let Json::Obj(pairs) = j else {
        return Err(err(path, "expected object mapping bone_name -> weight"));
    };
    let mut out = Vec::with_capacity(pairs.len());
    for (k, v) in pairs {
        let w = v.as_f64().ok_or_else(|| err(&format!("{path}.{k}"), "expected finite weight"))?;
        out.push((k.clone(), w));
    }
    Ok(out)
}

fn err(path: &str, why: &str) -> PlanDataError {
    PlanDataError::Field { path: path.to_owned(), why: why.to_owned() }
}

fn req_val<'a>(j: &'a Json, key: &str, path: &str) -> Result<&'a Json, PlanDataError> {
    j.get(key).ok_or_else(|| err(&format!("{path}.{key}"), "missing required field"))
}

fn req_str<'a>(j: &'a Json, key: &str, path: &str) -> Result<&'a str, PlanDataError> {
    req_val(j, key, path)?
        .as_str()
        .ok_or_else(|| err(&format!("{path}.{key}"), "expected string"))
}

fn req_f64(j: &Json, key: &str, path: &str) -> Result<f64, PlanDataError> {
    let v = req_val(j, key, path)?
        .as_f64()
        .ok_or_else(|| err(&format!("{path}.{key}"), "expected number"))?;
    if !v.is_finite() {
        return Err(err(&format!("{path}.{key}"), "expected finite number"));
    }
    Ok(v)
}

fn req_u32(j: &Json, key: &str, path: &str) -> Result<u32, PlanDataError> {
    req_val(j, key, path)?
        .as_u64()
        .map(|n| n as u32)
        .ok_or_else(|| err(&format!("{path}.{key}"), "expected non-negative integer"))
}

fn opt_bool(j: &Json, key: &str, default: bool) -> bool {
    j.get(key).and_then(Json::as_bool).unwrap_or(default)
}

fn vec2_to_json(v: [f64; 2]) -> Json {
    Json::arr([Json::Num(v[0]), Json::Num(v[1])])
}

fn vec3_to_json(v: [f64; 3]) -> Json {
    Json::arr([Json::Num(v[0]), Json::Num(v[1]), Json::Num(v[2])])
}

fn req_vec2(j: &Json, key: &str, path: &str) -> Result<[f64; 2], PlanDataError> {
    let Json::Arr(items) = req_val(j, key, path)? else {
        return Err(err(&format!("{path}.{key}"), "expected [f64; 2]"));
    };
    if items.len() != 2 {
        return Err(err(&format!("{path}.{key}"), "expected 2 numbers"));
    }
    let a = items[0].as_f64().ok_or_else(|| err(&format!("{path}.{key}[0]"), "expected number"))?;
    let b = items[1].as_f64().ok_or_else(|| err(&format!("{path}.{key}[1]"), "expected number"))?;
    Ok([a, b])
}

fn req_vec3(j: &Json, key: &str, path: &str) -> Result<[f64; 3], PlanDataError> {
    let Json::Arr(items) = req_val(j, key, path)? else {
        return Err(err(&format!("{path}.{key}"), "expected [f64; 3]"));
    };
    if items.len() != 3 {
        return Err(err(&format!("{path}.{key}"), "expected 3 numbers"));
    }
    let a = items[0].as_f64().ok_or_else(|| err(&format!("{path}.{key}[0]"), "expected number"))?;
    let b = items[1].as_f64().ok_or_else(|| err(&format!("{path}.{key}[1]"), "expected number"))?;
    let c = items[2].as_f64().ok_or_else(|| err(&format!("{path}.{key}[2]"), "expected number"))?;
    Ok([a, b, c])
}

fn opt_rgba_or_role(
    j: &Json,
    color_key: &str,
    role_key: &str,
    default: Rgba,
    path: &str,
) -> Result<(Rgba, Option<String>), PlanDataError> {
    let mut role = match j.get(role_key) {
        None | Some(Json::Null) => None,
        Some(v) => Some(v.as_str().ok_or_else(|| err(&format!("{path}.{role_key}"), "expected role name string"))?.to_owned()),
    };
    let Some(val) = j.get(color_key) else {
        return Ok((default, role));
    };
    match val {
        Json::Null => Ok((default, role)),
        Json::Str(s) => {
            if s.starts_with('#') {
                let c = crate::style::parse_hex(s).ok_or_else(|| err(&format!("{path}.{color_key}"), "expected '#rrggbb' or '#rrggbbaa'"))?;
                Ok((c, role))
            } else {
                if role.is_none() {
                    role = Some(s.clone());
                }
                Ok((default, role))
            }
        }
        Json::Arr(items) => {
            if items.len() != 4 {
                return Err(err(&format!("{path}.{color_key}"), "expected 4 numbers"));
            }
            let mut out = [0.0f32; 4];
            for (i, slot) in out.iter_mut().enumerate() {
                let v = items[i].as_f64().filter(|x| x.is_finite()).ok_or_else(|| err(&format!("{path}.{color_key}[{i}]"), "expected finite number"))?;
                *slot = v as f32;
            }
            Ok((out, role))
        }
        _ => Err(err(&format!("{path}.{color_key}"), "expected [r, g, b, a], '#rrggbb', or role name")),
    }
}

fn req_str_arr(j: &Json, key: &str, path: &str) -> Result<Vec<String>, PlanDataError> {
    let Json::Arr(items) = req_val(j, key, path)? else {
        return Err(err(&format!("{path}.{key}"), "expected array of strings"));
    };
    items
        .iter()
        .enumerate()
        .map(|(i, v)| v.as_str().map(str::to_owned).ok_or_else(|| err(&format!("{path}.{key}[{i}]"), "expected string")))
        .collect()
}

fn arr_of<T, F>(j: &Json, path: &str, f: F) -> Result<Vec<T>, PlanDataError>
where
    F: Fn(&Json, &str) -> Result<T, PlanDataError>,
{
    let Json::Arr(items) = j else {
        return Err(err(path, "expected JSON array"));
    };
    items.iter().enumerate().map(|(i, v)| f(v, &format!("{path}[{i}]"))).collect()
}

fn opt_arr_of<T, F>(j: Option<&Json>, path: &str, f: F) -> Result<Vec<T>, PlanDataError>
where
    F: Fn(&Json, &str) -> Result<T, PlanDataError>,
{
    match j {
        None | Some(Json::Null) => Ok(Vec::new()),
        Some(v) => arr_of(v, path, f),
    }
}

fn section_eff_ry_dn(ry_dn: f64, ventral_keel: f64, flank_tuck: f64) -> f64 {
    let k = ventral_keel.clamp(-0.5, 0.8);
    let t = flank_tuck.clamp(-0.5, 0.8);
    (ry_dn * (1.0 + k - 0.55 * t)).max(0.15 * ry_dn)
}

fn opt_f64(j: &Json, key: &str, default: f64, path: &str) -> Result<f64, PlanDataError> {
    match j.get(key) {
        None | Some(Json::Null) => Ok(default),
        Some(v) => v
            .as_f64()
            .filter(|x| x.is_finite())
            .ok_or_else(|| err(&format!("{path}.{key}"), "expected finite number")),
    }
}

fn opt_some_f64(j: &Json, key: &str, path: &str) -> Result<Option<f64>, PlanDataError> {
    match j.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(v) => v
            .as_f64()
            .filter(|x| x.is_finite())
            .map(Some)
            .ok_or_else(|| err(&format!("{path}.{key}"), "expected finite number")),
    }
}

fn opt_vec2(j: &Json, key: &str, default: [f64; 2], path: &str) -> Result<[f64; 2], PlanDataError> {
    match j.get(key) {
        None | Some(Json::Null) => Ok(default),
        Some(_) => req_vec2(j, key, path),
    }
}

// =================================================================================================
// Part 3: Visible Creature Nodes, Proportion Calipers & Bone-Inside-Mesh Containment

/// One named, measurable 3D anatomical or anchor node on a built creature [`BodyPlanData`].
#[derive(Clone, Debug, PartialEq)]
pub struct PlanInspectNode {
    pub name: String,
    pub kind: String,
    pub pos: [f64; 3],
    pub normal: [f64; 3],
    pub bone: Option<String>,
}

/// One bone segment in the expanded creature skeleton.
#[derive(Clone, Debug, PartialEq)]
pub struct PlanBoneLink {
    pub bone: String,
    pub parent: Option<String>,
    pub head: [f64; 3],
    pub tail: [f64; 3],
    pub length_m: f64,
}

/// Deterministic 3-ray parity bone-inside-mesh containment report.
#[derive(Clone, Debug, PartialEq)]
pub struct BoneContainmentReport {
    pub bones_checked: usize,
    pub bones_inside: usize,
    pub outside_bones: Vec<String>,
}

/// Species-agnostic proportion, grounding, and jaw-deformation calipers.
#[derive(Clone, Debug, PartialEq)]
pub struct PlanCalipers {
    pub withers_height_m: f64,
    pub rump_height_m: f64,
    pub trunk_length_m: f64,
    pub chest_depth_m: f64,
    pub chest_width_m: f64,
    pub waist_depth_m: f64,
    pub waist_tuck_ratio: f64,
    pub haunch_vs_fore_ratio: f64,
    pub ground_min_y_m: f64,
    pub jaw_open_deg: Option<f64>,
    pub jaw_max_edge_stretch: Option<f64>,
    pub jaw_aperture_m: Option<f64>,
}

/// Complete machine-readable inspection readout for a built creature body plan.
#[derive(Clone, Debug, PartialEq)]
pub struct PlanInspectData {
    pub name: String,
    pub nodes: Vec<PlanInspectNode>,
    pub skeleton_links: Vec<PlanBoneLink>,
    pub calipers: PlanCalipers,
    pub containment: BoneContainmentReport,
}

impl PlanInspectData {
    /// Looks up a named node (`"trunk.withers"`, `"mouth.upper_lip"`, `"anchor.mane_collar"`, etc.).
    pub fn node(&self, name: &str) -> Option<&PlanInspectNode> {
        self.nodes.iter().find(|n| n.name == name)
    }

    /// Serializes the inspection readout to deterministic JSON.
    pub fn to_json(&self) -> Json {
        let nodes = Json::arr(self.nodes.iter().map(|n| {
            let mut pairs = vec![
                ("name", Json::Str(n.name.clone())),
                ("kind", Json::Str(n.kind.clone())),
                ("pos", vec3_to_json(n.pos)),
                ("normal", vec3_to_json(n.normal)),
            ];
            if let Some(b) = &n.bone {
                pairs.push(("bone", Json::Str(b.clone())));
            }
            Json::obj(pairs)
        }));
        let links = Json::arr(self.skeleton_links.iter().map(|l| {
            let mut pairs = vec![
                ("bone", Json::Str(l.bone.clone())),
                ("head", vec3_to_json(l.head)),
                ("tail", vec3_to_json(l.tail)),
                ("length_m", Json::Num(l.length_m)),
            ];
            if let Some(p) = &l.parent {
                pairs.push(("parent", Json::Str(p.clone())));
            }
            Json::obj(pairs)
        }));
        let mut cal = vec![
            ("withers_height_m", Json::Num(self.calipers.withers_height_m)),
            ("rump_height_m", Json::Num(self.calipers.rump_height_m)),
            ("trunk_length_m", Json::Num(self.calipers.trunk_length_m)),
            ("chest_depth_m", Json::Num(self.calipers.chest_depth_m)),
            ("chest_width_m", Json::Num(self.calipers.chest_width_m)),
            ("waist_depth_m", Json::Num(self.calipers.waist_depth_m)),
            ("waist_tuck_ratio", Json::Num(self.calipers.waist_tuck_ratio)),
            ("haunch_vs_fore_ratio", Json::Num(self.calipers.haunch_vs_fore_ratio)),
            ("ground_min_y_m", Json::Num(self.calipers.ground_min_y_m)),
        ];
        if let Some(d) = self.calipers.jaw_open_deg {
            cal.push(("jaw_open_deg", Json::Num(d)));
        }
        if let Some(s) = self.calipers.jaw_max_edge_stretch {
            cal.push(("jaw_max_edge_stretch", Json::Num(s)));
        }
        if let Some(a) = self.calipers.jaw_aperture_m {
            cal.push(("jaw_aperture_m", Json::Num(a)));
        }
        let containment = Json::obj([
            ("bones_checked", Json::Num(self.containment.bones_checked as f64)),
            ("bones_inside", Json::Num(self.containment.bones_inside as f64)),
            ("outside_bones", Json::arr(self.containment.outside_bones.iter().cloned().map(Json::Str))),
        ]);
        Json::obj([
            ("name", Json::Str(self.name.clone())),
            ("nodes", nodes),
            ("skeleton_links", links),
            ("calipers", Json::obj(cal)),
            ("containment", containment),
        ])
    }
}

/// Deterministic 3-ray parity test: returns `true` when `point` lies strictly inside the closed
/// triangle mesh `shape` (majority vote across three non-axis-aligned unit rays).
pub fn point_inside_shape(shape: &Shape, point: [f64; 3]) -> bool {
    let rays = [
        unit([0.9713, 0.1931, 0.1387]),
        unit([0.1711, 0.9621, 0.2123]),
        unit([0.1429, 0.2197, 0.9650]),
    ];
    let mut inside_votes = 0usize;
    for dir in rays {
        let mut hits = 0usize;
        for &[ia, ib, ic] in &shape.tris {
            let v0 = shape.positions[ia as usize].map(f64::from);
            let v1 = shape.positions[ib as usize].map(f64::from);
            let v2 = shape.positions[ic as usize].map(f64::from);
            let e1 = sub(v1, v0);
            let e2 = sub(v2, v0);
            let h = cross(dir, e2);
            let a = dot(e1, h);
            if a.abs() < 1e-12 {
                continue;
            }
            let f = 1.0 / a;
            let s = sub(point, v0);
            let u = f * dot(s, h);
            if !(0.0..=1.0).contains(&u) {
                continue;
            }
            let q = cross(s, e1);
            let v = f * dot(dir, q);
            if v < 0.0 || u + v > 1.0 {
                continue;
            }
            let t = f * dot(e2, q);
            if t > 1e-7 {
                hits += 1;
            }
        }
        if hits % 2 == 1 {
            inside_votes += 1;
        }
    }
    inside_votes >= 2
}

/// Builds a complete inspection readout of a creature [`BodyPlanData`] and its [`BuiltPlanBody`]:
/// named visible nodes (`bone:*`, `trunk.*`, `mouth.*`, `branch:*`, `anchor.*`), skeleton links,
/// proportion & grounding calipers, optional posed jaw edge-stretch + oral aperture metrics, and
/// deterministic ray-parity bone-inside-mesh containment verification.
pub fn plan_inspect_data(data: &BodyPlanData, built: &BuiltPlanBody, posed_jaw_deg: Option<f64>) -> PlanInspectData {
    let tail_anchor = data.trunk.first().map(|s| s.center);
    let ground_shift = analytical_ground_shift(&data.scales, &data.bones, tail_anchor, &data.ground_profile());
    let ov = data.scale_val("overall");
    let sx_w = ov * data.scale_val("width");
    let sy_h = ov * data.scale_val("height");

    let mut nodes: Vec<PlanInspectNode> = Vec::new();
    let mut skeleton_links: Vec<PlanBoneLink> = Vec::with_capacity(built.rig.bones.len());

    // 1. Skeleton links & bone nodes (`bone:<name>.head`, `bone:<name>.tail`).
    for b in &built.rig.bones {
        let head = b.head.map(f64::from);
        let tail = b.tail.map(f64::from);
        let d = sub(tail, head);
        let len = norm(d);
        let dir = if len > 1e-9 { scale(d, 1.0 / len) } else { [0.0, 1.0, 0.0] };
        let parent = b.parent.map(|pi| built.rig.bones[pi].name.clone());
        skeleton_links.push(PlanBoneLink { bone: b.name.clone(), parent, head, tail, length_m: len });
        nodes.push(PlanInspectNode {
            name: format!("bone:{}.head", b.name),
            kind: "bone".into(),
            pos: head,
            normal: dir,
            bone: Some(b.name.clone()),
        });
        nodes.push(PlanInspectNode {
            name: format!("bone:{}.tail", b.name),
            kind: "bone".into(),
            pos: tail,
            normal: dir,
            bone: Some(b.name.clone()),
        });
    }

    // 2. Trunk profile stations (`trunk.withers`, `trunk.croup`, `trunk.chest_keel`, `trunk.waist`, `trunk.front_tip`).
    struct TrunkProbe {
        center: D3,
        rx: f64,
        y_top: f64,
        y_bot: f64,
        depth: f64,
        group: String,
    }
    let probes: Vec<TrunkProbe> = data
        .trunk
        .iter()
        .map(|s| {
            let mut c = data.map_point(s.center, &s.scale_group);
            c[1] -= ground_shift;
            let gs = if s.scale_group == "head" || s.scale_group == "snout" { data.scale_val("head_scale") } else { 1.0 };
            let h_lat = s.harmonics.as_ref().map_or(1.0, |h| h.eval_clamped(core::f64::consts::FRAC_PI_2));
            let h_up = s.harmonics.as_ref().map_or(1.0, |h| h.eval_clamped(0.0));
            let h_dn = s.harmonics.as_ref().map_or(1.0, |h| h.eval_clamped(core::f64::consts::PI));
            let rx = s.rx * sx_w * gs * (1.0 + 0.5 * s.shoulder_flare.max(0.0) + 0.5 * s.haunch_swell.max(0.0)) * h_lat;
            let ry_u = s.ry_up * sy_h * gs * (1.0 + s.dorsal_crest.clamp(-0.5, 0.8) + 0.12 * s.haunch_swell.clamp(0.0, 0.8)) * h_up;
            let ry_d = section_eff_ry_dn(s.ry_dn, s.ventral_keel, s.flank_tuck) * sy_h * gs * h_dn;
            TrunkProbe { center: c, rx, y_top: c[1] + ry_u, y_bot: c[1] - ry_d, depth: ry_u + ry_d, group: s.scale_group.clone() }
        })
        .collect();

    if probes.is_empty() {
        let ground_min_y_m = built
            .body
            .positions
            .iter()
            .map(|p| f64::from(p[1]))
            .fold(f64::INFINITY, f64::min);
        let ground_min_y_m = if ground_min_y_m.is_finite() { ground_min_y_m } else { 0.0 };
        return PlanInspectData {
            name: data.name.clone(),
            nodes,
            skeleton_links,
            calipers: PlanCalipers {
                withers_height_m: 0.0,
                rump_height_m: 0.0,
                trunk_length_m: 0.0,
                chest_depth_m: 0.0,
                chest_width_m: 0.0,
                waist_depth_m: 0.0,
                waist_tuck_ratio: 1.0,
                haunch_vs_fore_ratio: 1.0,
                ground_min_y_m,
                jaw_open_deg: posed_jaw_deg,
                jaw_max_edge_stretch: None,
                jaw_aperture_m: None,
            },
            containment: BoneContainmentReport { bones_checked: 0, bones_inside: 0, outside_bones: Vec::new() },
        };
    }

    let body_indices: Vec<usize> = probes
        .iter()
        .enumerate()
        .filter(|(i, p)| {
            matches!(p.group.as_str(), "body" | "overall")
                && !data.trunk[*i]
                    .weights
                    .iter()
                    .any(|(bn, w)| matches!(bn.as_str(), "neck" | "head" | "jaw") && *w >= 0.30)
        })
        .map(|(i, _)| i)
        .collect();
    let body_span: Vec<usize> = if body_indices.len() >= 3 { body_indices } else { (0..probes.len()).collect() };
    let z_body_min = body_span.iter().map(|&i| probes[i].center[2]).fold(f64::INFINITY, f64::min);
    let z_body_max = body_span.iter().map(|&i| probes[i].center[2]).fold(f64::NEG_INFINITY, f64::max);
    let trunk_length_m = (z_body_max - z_body_min).max(1e-6);
    let z_mid_cut = z_body_min + 0.45 * trunk_length_m;
    let z_neck_cut = z_body_min + 0.86 * trunk_length_m;

    let front_body: Vec<usize> = body_span
        .iter()
        .copied()
        .filter(|&i| probes[i].center[2] >= z_mid_cut && probes[i].center[2] <= z_neck_cut)
        .collect();
    let back_body: Vec<usize> = body_span.iter().copied().filter(|&i| probes[i].center[2] <= z_mid_cut).collect();

    let withers_i = front_body
        .iter()
        .copied()
        .max_by(|&a, &b| probes[a].y_top.total_cmp(&probes[b].y_top))
        .unwrap_or(body_span[body_span.len() / 2]);
    let croup_i = back_body
        .iter()
        .copied()
        .max_by(|&a, &b| probes[a].y_top.total_cmp(&probes[b].y_top))
        .unwrap_or(body_span[0]);
    let chest_i = front_body
        .iter()
        .copied()
        .max_by(|&a, &b| probes[a].depth.total_cmp(&probes[b].depth))
        .unwrap_or(withers_i);
    let waist_candidates: Vec<usize> = body_span
        .iter()
        .copied()
        .filter(|&i| {
            let f = (probes[i].center[2] - z_body_min) / trunk_length_m;
            (0.22..=0.65).contains(&f)
        })
        .collect();
    let waist_i = waist_candidates
        .iter()
        .copied()
        .min_by(|&a, &b| probes[a].depth.total_cmp(&probes[b].depth))
        .unwrap_or(body_span[body_span.len() / 2]);

    let withers_p = &probes[withers_i];
    let croup_p = &probes[croup_i];
    let chest_p = &probes[chest_i];
    let waist_p = &probes[waist_i];

    nodes.push(PlanInspectNode {
        name: "trunk.withers".into(),
        kind: "trunk".into(),
        pos: [0.0, withers_p.y_top, withers_p.center[2]],
        normal: [0.0, 1.0, 0.0],
        bone: Some("chest".into()),
    });
    nodes.push(PlanInspectNode {
        name: "trunk.croup".into(),
        kind: "trunk".into(),
        pos: [0.0, croup_p.y_top, croup_p.center[2]],
        normal: [0.0, 1.0, 0.0],
        bone: Some("pelvis".into()),
    });
    nodes.push(PlanInspectNode {
        name: "trunk.chest_keel".into(),
        kind: "trunk".into(),
        pos: [0.0, chest_p.y_bot, chest_p.center[2]],
        normal: [0.0, -1.0, 0.0],
        bone: Some("chest".into()),
    });
    nodes.push(PlanInspectNode {
        name: "trunk.waist".into(),
        kind: "trunk".into(),
        pos: [0.0, waist_p.y_bot, waist_p.center[2]],
        normal: [0.0, -1.0, 0.0],
        bone: Some("spine".into()),
    });
    if let Some(front_p) = probes.last() {
        nodes.push(PlanInspectNode {
            name: "trunk.front_tip".into(),
            kind: "trunk".into(),
            pos: front_p.center,
            normal: [0.0, 0.0, 1.0],
            bone: Some("head".into()),
        });
    }

    // 3. Branch tips (ears, paws, hooves, talons, wings, tails, horns, etc.).
    for br in &data.branches {
        if let Some(last) = br.stations.last() {
            let mut tip = data.map_point(last.center, &br.scale_group);
            tip[1] -= ground_shift;
            let prev_c = br
                .stations
                .len()
                .checked_sub(2)
                .map(|idx| {
                    let mut p = data.map_point(br.stations[idx].center, &br.scale_group);
                    p[1] -= ground_shift;
                    p
                })
                .unwrap_or([tip[0], tip[1] + 0.01, tip[2]]);
            let nrm = unit(sub(tip, prev_c));
            let bname = last.weights.first().map(|(n, _)| n.clone());
            nodes.push(PlanInspectNode {
                name: format!("branch:{}.tip", br.name),
                kind: "branch".into(),
                pos: tip,
                normal: nrm,
                bone: bname.clone(),
            });
            if br.mirror && tip[0].abs() > 1e-5 {
                let r_name = br.name.strip_suffix("_l").map(|s| format!("{s}_r")).unwrap_or_else(|| format!("{}_r", br.name));
                let r_bone = bname.map(|bn| bn.strip_suffix("_l").map(|s| format!("{s}_r")).unwrap_or(bn));
                nodes.push(PlanInspectNode {
                    name: format!("branch:{r_name}.tip"),
                    kind: "branch".into(),
                    pos: [-tip[0], tip[1], tip[2]],
                    normal: [-nrm[0], nrm[1], nrm[2]],
                    bone: r_bone,
                });
            }
        }
    }

    // 4. Fur / mane attachment anchors derived directly from skeleton & trunk geometry (used by `pilus`).
    let find_bone = |name: &str| built.rig.bones.iter().find(|b| b.name == name);
    let neck_bone = find_bone("neck").or_else(|| find_bone("chest"));
    let head_bone = find_bone("head").or(neck_bone);
    let tail_bone = find_bone("tail_tip").or_else(|| find_bone("tail_base"));
    if let Some(nb) = neck_bone {
        let nh = nb.head.map(f64::from);
        let nt = nb.tail.map(f64::from);
        let mid_neck = lerp3(nh, nt, 0.50);
        let neck_dir = unit(sub(nt, nh));
        nodes.push(PlanInspectNode {
            name: "anchor.mane_collar".into(),
            kind: "anchor".into(),
            pos: mid_neck,
            normal: neck_dir,
            bone: Some(nb.name.clone()),
        });
        let crest_p = probes
            .iter()
            .filter(|p| p.center[2] >= nh[2].min(nt[2]) && p.center[2] <= nh[2].max(nt[2]))
            .max_by(|a, b| a.y_top.total_cmp(&b.y_top));
        let crest_pos = crest_p.map_or([0.0, mid_neck[1] + 0.06 * ov, mid_neck[2]], |p| [0.0, p.y_top, p.center[2]]);
        nodes.push(PlanInspectNode {
            name: "anchor.neck_crest".into(),
            kind: "anchor".into(),
            pos: crest_pos,
            normal: [0.0, 1.0, 0.0],
            bone: Some(nb.name.clone()),
        });
    }
    if let Some(hb) = head_bone {
        let hh = hb.head.map(f64::from);
        let ht = hb.tail.map(f64::from);
        let cheek_z = hh[2] + 0.35 * (ht[2] - hh[2]);
        let cheek_probe = probes
            .iter()
            .min_by(|a, b| (a.center[2] - cheek_z).abs().total_cmp(&(b.center[2] - cheek_z).abs()));
        let rx_c = cheek_probe.map_or(0.06 * ov, |p| p.rx);
        let cy = cheek_probe.map_or(hh[1], |p| p.center[1]);
        nodes.push(PlanInspectNode {
            name: "anchor.cheek_ruff_l".into(),
            kind: "anchor".into(),
            pos: [rx_c, cy, cheek_z],
            normal: [1.0, -0.15, -0.35],
            bone: Some(hb.name.clone()),
        });
        nodes.push(PlanInspectNode {
            name: "anchor.cheek_ruff_r".into(),
            kind: "anchor".into(),
            pos: [-rx_c, cy, cheek_z],
            normal: [-1.0, -0.15, -0.35],
            bone: Some(hb.name.clone()),
        });
    }
    nodes.push(PlanInspectNode {
        name: "anchor.dorsal_ridge".into(),
        kind: "anchor".into(),
        pos: [0.0, withers_p.y_top, withers_p.center[2]],
        normal: [0.0, 1.0, -0.2],
        bone: Some("chest".into()),
    });
    if let Some(tb) = tail_bone {
        let th = tb.head.map(f64::from);
        let tt = tb.tail.map(f64::from);
        nodes.push(PlanInspectNode {
            name: "anchor.tail_plume".into(),
            kind: "anchor".into(),
            pos: tt,
            normal: unit(sub(tt, th)),
            bone: Some(tb.name.clone()),
        });
    }

    // 5. Mouth nodes + optional jaw-open edge-stretch & oral aperture caliper.
    let mut jaw_max_edge_stretch = None;
    let mut jaw_aperture_m = None;
    if let Some(m) = &data.mouth {
        if let Some(jbi) = built.rig.bones.iter().position(|b| b.name == m.jaw_bone) {
            let jbone = &built.rig.bones[jbi];
            let hinge_p = jbone.head.map(f64::from);
            nodes.push(PlanInspectNode {
                name: "mouth.hinge".into(),
                kind: "mouth".into(),
                pos: hinge_p,
                normal: [0.0, 0.0, 1.0],
                bone: Some(m.jaw_bone.clone()),
            });

            let re = m.row_end.min(probes.len().saturating_sub(1));
            let rs = m.row_start.min(re);
            let p_re = &probes[re];
            let p_rs = &probes[rs];
            let (s_sc, co_sc) = dmath::sin_cos_deg(TRUNK_AZ[m.split_col.min(TRUNK_COLS - 1)]);
            let sec_re = &data.trunk[re];
            let gs_re = if sec_re.scale_group == "head" || sec_re.scale_group == "snout" { data.scale_val("head_scale") } else { 1.0 };
            let ry_re = if co_sc >= 0.0 { sec_re.ry_up } else { sec_re.ry_dn } * sy_h * gs_re;
            let split_y_re = p_re.center[1] + ry_re * co_sc;
            let gap = (0.022 * p_re.depth).max(0.0005 * ov.max(0.25));
            let front_u = [0.0, split_y_re + gap, p_re.center[2] + 0.005 * ov];
            let front_l_rest = [0.0, split_y_re - gap, p_re.center[2] + 0.004 * ov];
            let comm_pos = [p_rs.rx * s_sc * (1.0 - 0.35 * m.crease_depth).clamp(0.65, 1.0), p_rs.center[1], p_rs.center[2]];
            let oral_back = [0.0, p_rs.center[1], hinge_p[2].max(p_rs.center[2] - 0.04 * ov)];

            nodes.push(PlanInspectNode {
                name: "mouth.commissure_l".into(),
                kind: "mouth".into(),
                pos: comm_pos,
                normal: [1.0, 0.0, 0.0],
                bone: Some(m.jaw_bone.clone()),
            });
            nodes.push(PlanInspectNode {
                name: "mouth.commissure_r".into(),
                kind: "mouth".into(),
                pos: [-comm_pos[0], comm_pos[1], comm_pos[2]],
                normal: [-1.0, 0.0, 0.0],
                bone: Some(m.jaw_bone.clone()),
            });
            nodes.push(PlanInspectNode {
                name: "mouth.oral_back".into(),
                kind: "mouth".into(),
                pos: oral_back,
                normal: [0.0, 0.0, 1.0],
                bone: Some(m.jaw_bone.clone()),
            });

            let front_l = if let Some(deg) = posed_jaw_deg {
                let head_f = jbone.head;
                let rot = math3::Affine::translate(head_f)
                    .then_after(&math3::Affine::rotate_euler_deg([deg, 0.0, 0.0]))
                    .then_after(&math3::Affine::translate([-head_f[0], -head_f[1], -head_f[2]]));
                let q = rot.apply_point([front_l_rest[0] as f32, front_l_rest[1] as f32, front_l_rest[2] as f32]);
                q.map(f64::from)
            } else {
                front_l_rest
            };
            nodes.push(PlanInspectNode {
                name: "mouth.upper_lip".into(),
                kind: "mouth".into(),
                pos: front_u,
                normal: [0.0, -1.0, 0.0],
                bone: Some("head".into()),
            });
            nodes.push(PlanInspectNode {
                name: "mouth.lower_lip".into(),
                kind: "mouth".into(),
                pos: front_l,
                normal: [0.0, 1.0, 0.0],
                bone: Some(m.jaw_bone.clone()),
            });

            if let Some(deg) = posed_jaw_deg {
                jaw_aperture_m = Some(norm(sub(front_u, front_l)));
                if let Ok(posed) = built.pose(&[(m.jaw_bone.as_str(), [deg, 0.0, 0.0])]) {
                    let jbi_u8 = jbi as u8;
                    let has_jaw_w = |vi: usize| -> bool {
                        built.body_joints[vi]
                            .iter()
                            .zip(&built.body_weights[vi])
                            .any(|(&b, &w)| b == jbi_u8 && w > 0)
                    };
                    let mut max_stretch = 1.0f64;
                    for &[ia, ib, ic] in &built.body.tris {
                        let vs = [ia as usize, ib as usize, ic as usize];
                        for k in 0..3 {
                            let u = vs[k];
                            let v = vs[(k + 1) % 3];
                            if !has_jaw_w(u) && !has_jaw_w(v) {
                                continue;
                            }
                            let rest_len = norm(sub(
                                built.body.positions[u].map(f64::from),
                                built.body.positions[v].map(f64::from),
                            ));
                            if rest_len < 1e-6 {
                                continue;
                            }
                            let posed_len = norm(sub(
                                posed.body.positions[u].map(f64::from),
                                posed.body.positions[v].map(f64::from),
                            ));
                            let r = posed_len / rest_len;
                            if r > max_stretch {
                                max_stretch = r;
                            }
                        }
                    }
                    jaw_max_edge_stretch = Some(max_stretch);
                }
            }
        }
    }

    // 6. Include emitted `planum::Plan` landmarks that aren't duplicate bone endpoints.
    for n in &built.nodes {
        if n.name.ends_with(".head") || n.name.ends_with(".tail") {
            continue;
        }
        if let Asked::Point(p) = n.asked {
            nodes.push(PlanInspectNode {
                name: n.name.clone(),
                kind: "emitted".into(),
                pos: p,
                normal: unit(n.direction),
                bone: Some(n.bone.clone()),
            });
        }
    }

    // 7. Proportion calipers & actual mesh grounding `min_y`.
    let raw_min_y = built
        .body
        .positions
        .iter()
        .map(|p| f64::from(p[1]))
        .fold(f64::INFINITY, f64::min);
    let ground_min_y_m = if raw_min_y.is_finite() { raw_min_y } else { 0.0 };
    let chest_depth_m = chest_p.depth;
    let chest_width_m = 2.0 * chest_p.rx;
    let waist_depth_m = waist_p.depth;
    let waist_tuck_ratio = if chest_depth_m > 1e-9 { waist_depth_m / chest_depth_m } else { 1.0 };
    let fore_area = chest_p.rx * chest_p.depth;
    let haunch_area = croup_p.rx * croup_p.depth;
    let haunch_vs_fore_ratio = if fore_area > 1e-9 { haunch_area / fore_area } else { 1.0 };

    // 8. Ray-parity bone-inside-mesh containment on every non-root bone (midpoint + interior stations).
    let mut bones_checked = 0usize;
    let mut bones_inside = 0usize;
    let mut outside_bones = Vec::new();
    for (bi, b) in built.rig.bones.iter().enumerate() {
        if bi == 0 {
            continue;
        }
        bones_checked += 1;
        let h = b.head.map(f64::from);
        let t = b.tail.map(f64::from);
        let mid = lerp3(h, t, 0.50);
        let p25 = lerp3(h, t, 0.25);
        let p75 = lerp3(h, t, 0.75);
        if point_inside_shape(&built.body, mid)
            && (point_inside_shape(&built.body, p25) || point_inside_shape(&built.body, p75))
        {
            bones_inside += 1;
        } else {
            outside_bones.push(b.name.clone());
        }
    }

    PlanInspectData {
        name: data.name.clone(),
        nodes,
        skeleton_links,
        calipers: PlanCalipers {
            withers_height_m: withers_p.y_top,
            rump_height_m: croup_p.y_top,
            trunk_length_m,
            chest_depth_m,
            chest_width_m,
            waist_depth_m,
            waist_tuck_ratio,
            haunch_vs_fore_ratio,
            ground_min_y_m,
            jaw_open_deg: posed_jaw_deg,
            jaw_max_edge_stretch,
            jaw_aperture_m,
        },
        containment: BoneContainmentReport { bones_checked, bones_inside, outside_bones },
    }
}
