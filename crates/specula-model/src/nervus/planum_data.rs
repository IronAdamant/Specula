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
                    let group = sec.get("scale_group").and_then(Json::as_str).unwrap_or("body").to_owned();
                    trunk_probes.push((center, ry_dn, group));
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
                        Ok((req_vec3(sv, "center", sp)?, req_f64(sv, "ru", sp)?, req_f64(sv, "rv", sp)?))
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
    pub plan: Plan,
    pub poses: BTreeMap<String, Vec<(String, [f64; 3])>>,
    pub ground_y: Option<f64>,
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
        Ok(BodyPlanData { name, subdiv, symmetry, scales, bones, trunk, mouth, branches, spheres, plan, poses, ground_y, base_sy })
    }

    fn ground_profile(&self) -> GroundProfile {
        if self.ground_y.is_some() {
            return GroundProfile { trunk: Vec::new(), branches: Vec::new(), explicit_y: self.ground_y, base_sy: self.base_sy };
        }
        let trunk = self.trunk.iter().map(|s| (s.center, s.ry_dn, s.scale_group.clone())).collect();
        let branches = self
            .branches
            .iter()
            .map(|br| {
                let (is_end, attach_row) = match br.attach {
                    Attach::End { .. } => (true, None),
                    Attach::Patch { row_start, row_span, .. } => (false, Some(row_start + row_span / 2)),
                };
                let stations = br.stations.iter().map(|s| (s.center, s.ru, s.rv)).collect();
                let digits = br.digits.as_ref().map(|d| (d.length, d.radius, d.direction));
                (is_end, br.scale_group.clone(), attach_row, stations, digits)
            })
            .collect();
        GroundProfile { trunk, branches, explicit_y: None, base_sy: self.base_sy }
    }

    fn scale_val(&self, key: &str) -> f64 {
        self.scales.get(key).copied().unwrap_or(1.0)
    }

    fn map_point(&self, p: D3, group: &str) -> D3 {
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
    poses: BTreeMap<String, Vec<(String, [f64; 3])>>,
}

impl BuiltPlanBody {
    /// Finalizes `body` (`"skin"`) and `extras` (`"eyes"`) into a single render-ready, skinned
    /// [`MeshData`].
    pub fn finalize(&self, smooth_angle_deg: f32) -> MeshData {
        let mut mesh = finalize_skinned(&self.body, &self.body_joints, &self.body_weights, smooth_angle_deg, "skin");
        let extras = finalize_skinned(&self.extras, &self.extra_joints, &self.extra_weights, smooth_angle_deg, "eyes");
        let base_v = mesh.positions.len() as u32;
        let first_i = mesh.indices.len() as u32;
        mesh.positions.extend_from_slice(&extras.positions);
        mesh.normals.extend_from_slice(&extras.normals);
        mesh.colors.extend_from_slice(&extras.colors);
        mesh.joints.extend_from_slice(&extras.joints);
        mesh.weights.extend_from_slice(&extras.weights);
        mesh.indices.extend(extras.indices.iter().map(|&i| i + base_v));
        if !extras.indices.is_empty() {
            mesh.parts.push(Part { material: "eyes".into(), first_index: first_i, index_count: extras.indices.len() as u32 });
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
        let base_w = resolve_w(&sec.weights)?;

        for (c, &az) in TRUNK_AZ.iter().enumerate() {
            if skip_vert[r][c] {
                continue;
            }
            let (s, co) = dmath::sin_cos_deg(az);
            let p_pow = |v: f64| {
                let a = v.abs();
                if a <= 1e-12 { 0.0 } else { v.signum() * dmath::exp_f64(dmath::ln_f64(a) * 2.0 / sec.square.clamp(1.6, 4.0)) }
            };
            let mut x = if c == 0 || c == TRUNK_COLS - 1 { 0.0 } else { rx * p_pow(s) };
            let ry = if co >= 0.0 { ry_u } else { ry_d };
            let y = center[1] + ry * p_pow(co);
            let z = center[2];
            let t_col = (c as f64 / (TRUNK_COLS - 1) as f64) as f32;
            let mut col = lerp_rgba(sec.color_top, sec.color_bottom, t_col);
            let mut w = base_w.clone();

            // Optional mouth crease + jaw bone weighting on lower snout columns.
            if let (Some(m), Some(jbi)) = (&data.mouth, jaw_bone_idx) {
                if (m.row_start..=m.row_end).contains(&r) {
                    if c == m.split_col {
                        x *= (1.0 - m.crease_depth).clamp(0.5, 1.0);
                        col = lerp_rgba(col, m.oral_color, 0.75);
                        blend_bone(&mut w, jbi, 0.45);
                    } else if c > m.split_col {
                        let ramp = if r == m.row_start { 0.55 } else { 1.0 };
                        blend_bone(&mut w, jbi, ramp);
                    }
                }
            }
            gid[r][c] = mesh.push_vert(GVert::new([x, y, z], col, w, c == 0 || c == TRUNK_COLS - 1));
        }
    }

    for r in 0..(n_rows - 1) {
        for c in 0..(TRUNK_COLS - 1) {
            if skip_cell[r][c] {
                continue;
            }
            mesh.push_quad([gid[r][c], gid[r + 1][c], gid[r + 1][c + 1], gid[r][c + 1]]);
        }
    }

    // End caps (back and front, unless an `Attach::End` branch continues that end).
    if !has_back_end {
        push_half_ring_cap(&mut mesh, &gid[0], -0.012 * ov, ov, false, None);
    }
    if !has_front_end {
        let mouth_cap = data.mouth.as_ref().map(|m| (m.split_col, m.oral_color));
        push_half_ring_cap(&mut mesh, &gid[n_rows - 1], 0.010 * ov, ov, true, mouth_cap);
    }

    // --- 4. Graft all data-declared branches (legs, tail, ears, wings, etc.) ---
    for br in &data.branches {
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
                for st in &br.stations {
                    let c_pos = data.map_point(st.center, &br.scale_group);
                    let w = resolve_w(&st.weights)?;
                    let col = st.color.unwrap_or(br.default_color);
                    let ru = st.ru * sx_w * limb_s;
                    let rv = st.rv * sy_h * limb_s;
                    let mut cur = [0usize; TRUNK_COLS];
                    for (ci, &az) in TRUNK_AZ.iter().enumerate() {
                        let (s, co) = dmath::sin_cos_deg(az);
                        let x = if ci == 0 || ci == TRUNK_COLS - 1 { 0.0 } else { ru * s };
                        let y = c_pos[1] + rv * co;
                        cur[ci] = mesh.push_vert(GVert::new([x, y, c_pos[2]], col, w.clone(), ci == 0 || ci == TRUNK_COLS - 1));
                    }
                    for ci in 0..(TRUNK_COLS - 1) {
                        if front {
                            mesh.push_quad([prev[ci], cur[ci], cur[ci + 1], prev[ci + 1]]);
                        } else {
                            mesh.push_quad([cur[ci], prev[ci], prev[ci + 1], cur[ci + 1]]);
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
                let mut e_u = unit(sub(ref_u, scale(e_out, dot(ref_u, e_out))));
                let mut e_v = unit(cross(e_out, e_u));
                if norm(e_v) < 0.5 {
                    e_u = [0.0, 0.0, 1.0];
                    e_v = unit(cross(e_out, e_u));
                }
                let angs: Vec<f64> = perim
                    .iter()
                    .map(|&v| {
                        let d = sub(mesh.verts[v].pos, q_c);
                        dmath::atan2_f64(dot(d, e_v), dot(d, e_u))
                    })
                    .collect();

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
                    let (nu, nv) = transport_frame(cur_out, cur_u, cur_v, tangent);
                    cur_out = tangent;
                    cur_u = nu;
                    cur_v = nv;

                    let w = resolve_w(&st.weights)?;
                    let col = st.color.unwrap_or(br.default_color);
                    let ru = st.ru * ov * limb_s;
                    let rv = st.rv * ov * limb_s;
                    let mut cur = Vec::with_capacity(p_len);
                    for &ang in &angs {
                        let (sa, ca) = (dmath::sin_f64(ang), dmath::cos_f64(ang));
                        let mut p = add(c_pos, add(scale(cur_u, ru * ca), scale(cur_v, rv * sa)));
                        if p[0] < 0.004 * ov {
                            p[0] = 0.004 * ov;
                        }
                        cur.push(mesh.push_vert(GVert::new(p, col, w.clone(), false)));
                    }
                    for k in 0..p_len {
                        let kn = (k + 1) % p_len;
                        mesh.push_quad([prev[k], prev[kn], cur[kn], cur[k]]);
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
                    let toe_quads: Vec<[usize; 4]> = match p_len {
                        10 => vec![
                            [prev[9], prev[0], prev[1], prev[2]],
                            [prev[8], prev[9], prev[2], prev[3]],
                            [prev[7], prev[8], prev[3], prev[4]],
                            [prev[6], prev[7], prev[4], prev[5]],
                        ],
                        8 => vec![
                            [prev[7], prev[0], prev[1], prev[2]],
                            [prev[6], prev[7], prev[2], prev[3]],
                            [prev[5], prev[6], prev[3], prev[4]],
                        ],
                        4 => vec![[prev[0], prev[1], prev[2], prev[3]]],
                        _ => Vec::new(),
                    };
                    if toe_quads.is_empty() {
                        cap_branch_loop(&mut mesh, &prev, cur_out, 0.005 * ov);
                    } else {
                        let nt = toe_quads.len();
                        let lat = unit(cross([0.0, 1.0, 0.0], ddir));
                        let up = unit(cross(ddir, lat));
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
                            extrude_gen_quad_tube(&mut mesh, q, &rings, dcol, &dw);
                        }
                    }
                } else {
                    cap_branch_loop(&mut mesh, &prev, cur_out, 0.006 * ov);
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
    let (body, body_joints, body_weights) = final_mesh.to_shape_and_skin();

    // --- 6. Build separate closed spheres (e.g. eyeballs) ---
    let mut extras = Shape {
        positions: Vec::new(),
        colors: Vec::new(),
        tris: Vec::new(),
        tags: Vec::new(),
        bevel_tint: None,
        owners: Vec::new(),
    };
    let mut extra_joints = Vec::new();
    let mut extra_weights = Vec::new();
    for sp in &data.spheres {
        let Some(&bi) = bone_idx.get(&sp.bone) else {
            return Err(PlanDataError::UnknownBone { name: sp.bone.clone() });
        };
        let c_l = data.map_point(sp.center, &sp.scale_group);
        let c_l_ground = [c_l[0], c_l[1] - ground_shift, c_l[2]];
        let rad = sp.radius * ov * if sp.scale_group == "head" { data.scale_val("head_scale") } else { 1.0 };
        let fwd = unit(sp.forward);
        append_sphere_part(&mut extras, &mut extra_joints, &mut extra_weights, c_l_ground, rad, fwd, bi as u8, sp);
        if sp.mirror && c_l[0].abs() > 1e-5 {
            let c_r = [-c_l_ground[0], c_l_ground[1], c_l_ground[2]];
            let fwd_r = unit([-fwd[0], fwd[1], fwd[2]]);
            append_sphere_part(&mut extras, &mut extra_joints, &mut extra_weights, c_r, rad, fwd_r, mirror_bone[bi] as u8, sp);
        }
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
        poses: data.poses.clone(),
    })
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
}

impl GenQuadMesh {
    fn new(n_bones: usize) -> Self {
        Self { n_bones, verts: Vec::new(), quads: Vec::new() }
    }

    fn push_vert(&mut self, v: GVert) -> usize {
        let id = self.verts.len();
        self.verts.push(v);
        id
    }

    fn push_quad(&mut self, q: [usize; 4]) {
        self.quads.push(q);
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
        for &[a, b, c, d] in &self.quads {
            out.push_quad([mirror_of[a], mirror_of[d], mirror_of[c], mirror_of[b]]);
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
        for (fi, &[a, b, c, d]) in self.quads.iter().enumerate() {
            let f = nv + fi;
            let eab = edge_idx[&(a.min(b), a.max(b))];
            let ebc = edge_idx[&(b.min(c), b.max(c))];
            let ecd = edge_idx[&(c.min(d), c.max(d))];
            let eda = edge_idx[&(d.min(a), d.max(a))];
            quads.push([a, eab, f, eda]);
            quads.push([eab, b, ebc, f]);
            quads.push([f, ebc, c, ecd]);
            quads.push([eda, f, ecd, d]);
        }
        GenQuadMesh { n_bones: nb, verts, quads }
    }

    fn subdivide(&self, levels: u32) -> GenQuadMesh {
        let mut cur = self.clone();
        for _ in 0..levels.min(2) {
            cur = cur.subdivide_once();
        }
        cur
    }

    fn to_shape_and_skin(&self) -> (Shape, Vec<[u8; 4]>, Vec<[u8; 4]>) {
        let positions: Vec<V3> = self.verts.iter().map(|v| canon([v.pos[0] as f32, v.pos[1] as f32, v.pos[2] as f32])).collect();
        let colors: Vec<Rgba> = self.verts.iter().map(|v| v.color).collect();
        let mut tris = Vec::with_capacity(self.quads.len() * 2);
        for &[a, b, c, d] in &self.quads {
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
                tris.push([a as u32, c as u32, d as u32]);
            } else {
                tris.push([a as u32, b as u32, d as u32]);
                tris.push([b as u32, c as u32, d as u32]);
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
        (Shape { positions, colors, tris, tags, bevel_tint: None, owners: Vec::new() }, joints, weights)
    }
}

/// Closes a `TRUNK_COLS = 9` `+X` half-ring (`0` top midline .. `8` bottom midline) with 6 pure
/// quads and 5 midline vertices (zero poles, outward CCW). When `mouth_cap` is set on a front cap,
/// the lower-midline vertices recess inward to form a real oral cavity behind the parted lips.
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
    let back_quads = [
        [ring[0], ring[1], ring[2], mid[0]],
        [mid[0], ring[2], ring[3], mid[1]],
        [mid[1], ring[3], ring[4], mid[2]],
        [mid[2], ring[4], ring[5], mid[3]],
        [mid[3], ring[5], ring[6], mid[4]],
        [mid[4], ring[6], ring[7], ring[8]],
    ];
    for q in back_quads {
        if front {
            mesh.push_quad([q[0], q[3], q[2], q[1]]);
        } else {
            mesh.push_quad(q);
        }
    }
}

/// Closes a branch distal loop of length 4, 6, 8, or 10 with pure quads (outward CCW).
fn cap_branch_loop(mesh: &mut GenQuadMesh, loop_v: &[usize], out_dir: D3, bulge: f64) {
    match loop_v.len() {
        4 => mesh.push_quad([loop_v[0], loop_v[1], loop_v[2], loop_v[3]]),
        6 => {
            mesh.push_quad([loop_v[0], loop_v[1], loop_v[2], loop_v[3]]);
            mesh.push_quad([loop_v[3], loop_v[4], loop_v[5], loop_v[0]]);
        }
        8 => {
            let refs: Vec<&GVert> = loop_v.iter().map(|&id| &mesh.verts[id]).collect();
            let mut center = GVert::avg(&refs, mesh.n_bones);
            center.pos = add(center.pos, scale(out_dir, bulge));
            center.on_midline = false;
            let cid = mesh.push_vert(center);
            mesh.push_quad([loop_v[0], loop_v[1], loop_v[2], cid]);
            mesh.push_quad([loop_v[2], loop_v[3], loop_v[4], cid]);
            mesh.push_quad([loop_v[4], loop_v[5], loop_v[6], cid]);
            mesh.push_quad([loop_v[6], loop_v[7], loop_v[0], cid]);
        }
        10 => {
            mesh.push_quad([loop_v[9], loop_v[0], loop_v[1], loop_v[2]]);
            mesh.push_quad([loop_v[8], loop_v[9], loop_v[2], loop_v[3]]);
            mesh.push_quad([loop_v[7], loop_v[8], loop_v[3], loop_v[4]]);
            mesh.push_quad([loop_v[6], loop_v[7], loop_v[4], loop_v[5]]);
        }
        n if n >= 12 && n.is_multiple_of(2) => {
            let refs: Vec<&GVert> = loop_v.iter().map(|&id| &mesh.verts[id]).collect();
            let mut center = GVert::avg(&refs, mesh.n_bones);
            center.pos = add(center.pos, scale(out_dir, bulge));
            center.on_midline = false;
            let cid = mesh.push_vert(center);
            for k in (0..n).step_by(2) {
                mesh.push_quad([loop_v[k], loop_v[(k + 1) % n], loop_v[(k + 2) % n], cid]);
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
) {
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
    for k in 0..4 {
        let kn = (k + 1) % 4;
        mesh.push_quad([base_q[k], base_q[kn], prev[kn], prev[k]]);
    }
    // Measure each base corner's exact angle in a twist-free `(u0, v0)` basis perpendicular to
    // `q_out` so even curved outer/inner paw quads extrude with guaranteed 0-degree twist!
    let (u0, v0) = if let Some(&(_, u_in, _, _, _)) = rings.first() {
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
        dmath::atan2_f64(dot(d, v0), dot(d, u0))
    });

    for &(center, u_in, v_in, hu, hv) in rings {
        let u = if dot(u_in, u0) >= 0.0 { u_in } else { scale(u_in, -1.0) };
        let mut v = if dot(v_in, v0) >= 0.0 { v_in } else { scale(v_in, -1.0) };
        if dot(cross(u, v), q_out) < 0.0 {
            v = scale(v, -1.0);
        }
        let mut cur = [0usize; 4];
        for (slot, &ang) in cur.iter_mut().zip(&angs) {
            let (sa, ca) = (dmath::sin_f64(ang), dmath::cos_f64(ang));
            let c = add(center, add(scale(u, hu * 1.32 * ca), scale(v, hv * 1.32 * sa)));
            *slot = mesh.push_vert(GVert::new(c, color, wgt.to_vec(), false));
        }
        for k in 0..4 {
            let kn = (k + 1) % 4;
            mesh.push_quad([prev[k], prev[kn], cur[kn], cur[k]]);
        }
        prev = cur;
    }
    mesh.push_quad(prev);
}

#[allow(clippy::too_many_arguments)]
fn append_sphere_part(
    shape: &mut Shape,
    joints: &mut Vec<[u8; 4]>,
    weights: &mut Vec<[u8; 4]>,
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
    let iris_deg = 28.0 * (sp.iris_ratio / 0.42).clamp(0.5, 1.8);
    let pupil_deg = iris_deg * 0.48;
    let color_for = |theta: f64| -> Rgba {
        if theta <= pupil_deg {
            sp.pupil_color
        } else if theta <= iris_deg {
            sp.iris_color
        } else {
            sp.base_color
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
    for j in 0..n_lon {
        let jn = (j + 1) % n_lon;
        shape.tris.push([front_pole, rings[0][j], rings[0][jn]]);
        shape.tags.push(TAG_FACE);
    }
    for r in 0..(rings.len() - 1) {
        for j in 0..n_lon {
            let jn = (j + 1) % n_lon;
            let (a, b, c, d) = (rings[r][j], rings[r + 1][j], rings[r + 1][jn], rings[r][jn]);
            shape.tris.push([a, b, c]);
            shape.tris.push([a, c, d]);
            shape.tags.push(TAG_FACE);
            shape.tags.push(TAG_FACE);
        }
    }
    let last = rings.last().expect("sphere rings");
    for j in 0..n_lon {
        let jn = (j + 1) % n_lon;
        shape.tris.push([last[j], back_pole, last[jn]]);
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

fn finalize_skinned(shape: &Shape, joints: &[[u8; 4]], weights: &[[u8; 4]], smooth_angle_deg: f32, material: &str) -> MeshData {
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
    let mut ids: BTreeMap<(u32, [u32; 3], [u8; 4]), u32> = BTreeMap::new();
    for (f, t) in shape.tris.iter().enumerate() {
        let mut tri = [0u32; 3];
        for (dst, &tv) in tri.iter_mut().zip(t) {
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
            let c8 = quantize(shape.colors[v]);
            let key = (v as u32, [n[0].to_bits(), n[1].to_bits(), n[2].to_bits()], c8);
            *dst = *ids.entry(key).or_insert_with(|| {
                out.positions.push(shape.positions[v]);
                out.normals.push(n);
                out.colors.push(c8);
                out.joints.push(joints[v]);
                out.weights.push(weights[v]);
                out.positions.len() as u32 - 1
            });
        }
        out.indices.extend_from_slice(&tri);
    }
    if !out.indices.is_empty() {
        out.parts.push(Part { material: material.into(), first_index: 0, index_count: out.indices.len() as u32 });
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
    })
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
    })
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
