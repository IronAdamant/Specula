//! Human plan as JSON data (PART4_EXIT Row 12): serializes a person's full `nervus::planum::Plan`
//! (face, hands, feet, symmetry, orders, numbers, samples, ranges) together with body/style
//! parameters into deterministic JSON, reloads it through [`crate::nervus::planum_data`], emits
//! nodes via [`crate::nervus::planum::emit`], and builds [`super::forma::BuiltBody`] from the
//! JSON-emitted landmarks — proving **byte-for-byte identical** output to the hand-written plan.

use std::fmt;

use specula_core::numerus::NotMeasured;
use specula_core::Json;
use specula_corpus::{Body, Sex};

use super::caput::{CaputError, FaceOverrides, HeadLandmarks, StyleOverrides};
use super::facies;
use super::forma::{self, BodyStyleOverrides, BuiltBody, FormaError};
use super::{Homo, PlanRefused};
use crate::nervus::planum::{self, Plan};
use crate::nervus::planum_data::{self, PlanDataError};
use crate::nervus::sectio::Skeleton;
use crate::nervus::vinculum::{self, Node};
use crate::shape::Rgba;

/// Errors when serializing or building a human figure from JSON plan data.
#[derive(Clone, Debug, PartialEq)]
pub enum HumanPlanError {
    PlanRefused(PlanRefused),
    Face(facies::Refused),
    Caput(CaputError),
    Forma(FormaError),
    PlanData(PlanDataError),
    PlanEmit(planum::Refused),
    Skeleton(NotMeasured),
    Corpus(String),
}

impl fmt::Display for HumanPlanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HumanPlanError::PlanRefused(e) => write!(f, "human plan: {e}"),
            HumanPlanError::Face(e) => write!(f, "human face: {e}"),
            HumanPlanError::Caput(e) => write!(f, "human caput: {e}"),
            HumanPlanError::Forma(e) => write!(f, "human forma: {e}"),
            HumanPlanError::PlanData(e) => write!(f, "human plan JSON: {e}"),
            HumanPlanError::PlanEmit(e) => write!(f, "human plan emit: {e}"),
            HumanPlanError::Skeleton(e) => write!(f, "human skeleton: {e:?}"),
            HumanPlanError::Corpus(msg) => write!(f, "human corpus: {msg}"),
        }
    }
}

impl std::error::Error for HumanPlanError {}

/// Result of building a human figure from serialized JSON plan data.
#[derive(Clone, Debug)]
pub struct HumanFromData {
    /// Full body `planum::Plan` (face + hands + feet) deserialized from JSON.
    pub full_plan: Plan,
    /// Face `planum::Plan` (with style face overrides applied) deserialized from JSON.
    pub face_plan: Plan,
    /// Nodes emitted directly from `full_plan` via `planum::emit`.
    pub emitted_full_nodes: Vec<Node>,
    /// Nodes emitted directly from `face_plan` via `planum::emit`.
    pub emitted_face_nodes: Vec<Node>,
    /// Complete watertight rigged & skinned human body built from the JSON-emitted landmarks.
    pub built: BuiltBody,
}

/// Serializes the complete human plan (`homo::plan_for` + `facies::plan_with` + body & style
/// numbers) into deterministic JSON text.
pub fn human_plan_to_json(man: &Homo, subdiv: u32, style: &BodyStyleOverrides) -> Result<String, HumanPlanError> {
    let full_plan = super::plan_for(man).map_err(HumanPlanError::PlanRefused)?;
    let base_face = facies::Face::of(man).map_err(HumanPlanError::Face)?;
    let face = style.head_style.face.apply(&base_face).map_err(HumanPlanError::Caput)?;
    let face_plan = facies::plan_with(man, &face).map_err(HumanPlanError::Face)?;

    let body = man.body();
    let sex_str = match body.sex() {
        Sex::Male => "male",
        Sex::Female => "female",
    };
    let mut traits_pairs = Vec::new();
    for &(tname, _) in specula_corpus::ansur::traits() {
        if let Some(v) = body.trait_value(tname) {
            if v != 0.0 {
                traits_pairs.push((tname.to_owned(), Json::Num(v)));
            }
        }
    }
    let root = Json::obj([
        ("kind", Json::Str("human_plan".into())),
        ("subdiv", Json::Num(f64::from(subdiv))),
        (
            "body",
            Json::obj([
                ("sex", Json::Str(sex_str.into())),
                ("stature", Json::Num(body.stature())),
                ("weight", Json::Num(body.weight())),
                ("traits", Json::Obj(traits_pairs)),
            ]),
        ),
        ("style", body_style_to_json(style)),
        ("full_plan", planum_data::plan_to_json(&full_plan)),
        ("face_plan", planum_data::plan_to_json(&face_plan)),
    ]);
    Ok(root.to_string())
}

/// Parses a JSON human plan produced by [`human_plan_to_json`], emits all `planum` nodes from the
/// deserialized `Plan` data, and builds the complete [`BuiltBody`] from those JSON-emitted nodes.
pub fn build_human_from_plan_json(text: &str) -> Result<HumanFromData, HumanPlanError> {
    let root = Json::parse(text).map_err(|e| HumanPlanError::PlanData(PlanDataError::Json(e.to_string())))?;
    let subdiv = root.get("subdiv").and_then(Json::as_u64).unwrap_or(1) as u32;

    let body_j = root
        .get("body")
        .ok_or_else(|| HumanPlanError::PlanData(PlanDataError::Field { path: "body".into(), why: "missing".into() }))?;
    let sex = match body_j.get("sex").and_then(Json::as_str) {
        Some("male") => Sex::Male,
        Some("female") => Sex::Female,
        _ => {
            return Err(HumanPlanError::PlanData(PlanDataError::Field {
                path: "body.sex".into(),
                why: "expected 'male' or 'female'".into(),
            }))
        }
    };
    let stature = body_j
        .get("stature")
        .and_then(Json::as_f64)
        .ok_or_else(|| HumanPlanError::PlanData(PlanDataError::Field { path: "body.stature".into(), why: "expected number".into() }))?;
    let weight = body_j
        .get("weight")
        .and_then(Json::as_f64)
        .ok_or_else(|| HumanPlanError::PlanData(PlanDataError::Field { path: "body.weight".into(), why: "expected number".into() }))?;
    let mut body = Body::new(sex, stature, weight).map_err(|e| HumanPlanError::Corpus(format!("{e:?}")))?;
    if let Some(Json::Obj(tpairs)) = body_j.get("traits") {
        if !tpairs.is_empty() {
            let owned: Vec<(String, f64)> = tpairs
                .iter()
                .filter_map(|(k, v)| v.as_f64().map(|val| (k.clone(), val)))
                .collect();
            let refs: Vec<(&str, f64)> = owned.iter().map(|(k, v)| (k.as_str(), *v)).collect();
            body = body.with_traits(&refs).map_err(|e| HumanPlanError::Corpus(format!("{e:?}")))?;
        }
    }
    let man = Homo::new(&body, &super::SHAPING);

    let style = match root.get("style") {
        Some(sj) => body_style_from_json(sj).map_err(HumanPlanError::PlanData)?,
        None => BodyStyleOverrides::default(),
    };
    let full_plan_j = root
        .get("full_plan")
        .ok_or_else(|| HumanPlanError::PlanData(PlanDataError::Field { path: "full_plan".into(), why: "missing".into() }))?;
    let face_plan_j = root
        .get("face_plan")
        .ok_or_else(|| HumanPlanError::PlanData(PlanDataError::Field { path: "face_plan".into(), why: "missing".into() }))?;
    let full_plan = planum_data::plan_from_json(full_plan_j).map_err(HumanPlanError::PlanData)?;
    let face_plan = planum_data::plan_from_json(face_plan_j).map_err(HumanPlanError::PlanData)?;

    // Emit nodes directly from the JSON-loaded `planum::Plan`s!
    let skel = Skeleton::of_body(&man.recipe(super::RESOLUTION)).map_err(HumanPlanError::Skeleton)?;
    let (base_nodes, _) = vinculum::homo_nodes(&man, &skel);
    let emitted_full_nodes = planum::emit(&full_plan, &skel, &base_nodes).map_err(HumanPlanError::PlanEmit)?;
    let emitted_face_nodes = planum::emit(&face_plan, &skel, &base_nodes).map_err(HumanPlanError::PlanEmit)?;

    // Feed the JSON-loaded face plan straight into `HeadLandmarks::from_plan` -> `forma::build_with_landmarks`.
    let base_face = facies::Face::of(&man).map_err(HumanPlanError::Face)?;
    let face = style.head_style.face.apply(&base_face).map_err(HumanPlanError::Caput)?;
    let raw_lm = HeadLandmarks::from_plan(&man, &face, &face_plan).map_err(HumanPlanError::Caput)?;
    let built = forma::build_with_landmarks(&man, raw_lm, subdiv, &style).map_err(HumanPlanError::Forma)?;

    Ok(HumanFromData { full_plan, face_plan, emitted_full_nodes, emitted_face_nodes, built })
}

fn body_style_to_json(s: &BodyStyleOverrides) -> Json {
    let mut face_pairs = Vec::new();
    for (k, &v) in &s.head_style.face.numbers {
        face_pairs.push((k.clone(), Json::Num(v)));
    }
    let opt_col = |c: Option<Rgba>| match c {
        Some(v) => Json::arr(v.into_iter().map(|x| Json::Num(f64::from(x)))),
        None => Json::Null,
    };
    let mut fields = vec![
        ("head_scale", Json::Num(s.head_scale)),
        ("trunk_scale", Json::Num(s.trunk_scale)),
        ("leg_scale", Json::Num(s.leg_scale)),
        ("arm_scale", Json::Num(s.arm_scale)),
        ("limb_slender", Json::Num(s.limb_slender)),
        ("torso_width", Json::arr(s.torso_width.into_iter().map(Json::Num))),
        (
            "head_style",
            Json::obj([
                ("face", Json::Obj(face_pairs)),
                ("skin_color", opt_col(s.head_style.skin_color)),
                ("lip_color", opt_col(s.head_style.lip_color)),
                ("sclera_color", opt_col(s.head_style.sclera_color)),
                ("iris_color", opt_col(s.head_style.iris_color)),
                (
                    "iris_ratio",
                    match s.head_style.iris_ratio {
                        Some(v) => Json::Num(v),
                        None => Json::Null,
                    },
                ),
            ]),
        ),
    ];
    if s.expressions {
        fields.push(("expressions", Json::Bool(true)));
    }
    if s.expressions_full {
        fields.push(("expressions_full", Json::Bool(true)));
    }
    Json::obj(fields)
}

fn body_style_from_json(j: &Json) -> Result<BodyStyleOverrides, PlanDataError> {
    let mut s = BodyStyleOverrides::default();
    if let Some(v) = j.get("head_scale").and_then(Json::as_f64) {
        s.head_scale = v;
    }
    if let Some(v) = j.get("trunk_scale").and_then(Json::as_f64) {
        s.trunk_scale = v;
    }
    if let Some(v) = j.get("leg_scale").and_then(Json::as_f64) {
        s.leg_scale = v;
    }
    if let Some(v) = j.get("arm_scale").and_then(Json::as_f64) {
        s.arm_scale = v;
    }
    if let Some(v) = j.get("limb_slender").and_then(Json::as_f64) {
        s.limb_slender = v;
    }
    if let Some(v) = j.get("expressions").and_then(Json::as_bool) {
        s.expressions = v;
    }
    if let Some(v) = j.get("expressions_full").and_then(Json::as_bool) {
        s.expressions_full = v;
        if v {
            s.expressions = true;
        }
    }
    if let Some(Json::Arr(tw)) = j.get("torso_width") {
        if tw.len() == 3 {
            for (dst, item) in s.torso_width.iter_mut().zip(tw) {
                if let Some(v) = item.as_f64() {
                    *dst = v;
                }
            }
        }
    }
    if let Some(hs) = j.get("head_style") {
        let mut face = FaceOverrides::new();
        if let Some(Json::Obj(fp)) = hs.get("face") {
            for (k, v) in fp {
                if let Some(val) = v.as_f64() {
                    face.numbers.insert(k.clone(), val);
                }
            }
        }
        let read_rgba = |key: &str| -> Option<Rgba> {
            let Json::Arr(a) = hs.get(key)? else { return None };
            if a.len() != 4 {
                return None;
            }
            Some([
                a[0].as_f64()? as f32,
                a[1].as_f64()? as f32,
                a[2].as_f64()? as f32,
                a[3].as_f64()? as f32,
            ])
        };
        s.head_style = StyleOverrides {
            face,
            skin_color: read_rgba("skin_color"),
            lip_color: read_rgba("lip_color"),
            sclera_color: read_rgba("sclera_color"),
            iris_color: read_rgba("iris_color"),
            iris_ratio: hs.get("iris_ratio").and_then(Json::as_f64),
            ..StyleOverrides::default()
        };
    }
    Ok(s)
}
