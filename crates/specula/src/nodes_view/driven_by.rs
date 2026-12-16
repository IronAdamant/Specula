//! Schema-derived `driven_by` handles for `sight_nodes` (`docs/design/REALISM_SIGHT_HANDLES.md` §5).
//!
//! Derives every knob descriptor directly from the single-source registry in `specula_model::knobs`:
//! - `knobs_for_homo` (ANSUR II `stature`, dynamic-BMI `weight`, `build`, `age`, 14 `traits.*`,
//!   14/6 macro `overrides.*`, and all 36 fine `facies::Face::table()` dotted facial knobs),
//! - `PLAN_SCALE_SPECS` (creature `body_plan` `scales.*`),
//! - `pilus_knobs_for_style` (sibling `pilus` hair/fur parameters).
//!
//! Emits a deduplicated top-level `knobs: { "<id>": { path, rig_path?, param?, unit, min, max,
//! current, coupled_with? } }` and compact `driven_by: ["<id>", ...]` (`<= MAX_HANDLES = 6`) on
//! every caliper, anomaly, and (when `nodes_too`: `region`/`micro`/`detailed`) node.

use std::collections::{BTreeMap, BTreeSet};

use specula_core::Json;
use specula_model::knobs::{
    knobs_for_homo, pilus_knobs_for_style, KnobKind, Sex, DEFAULT_IRIS_RATIO_ANIME, PLAN_SCALE_SPECS,
};

use super::inspect::{detect_pilus_parts, ModernData, ModernKind};

/// Most knob ids one caliper, anomaly or node lists.
pub const MAX_HANDLES: usize = 6;

/// One resolved knob descriptor emitted in the top-level `knobs` map.
#[derive(Clone, Debug)]
struct KnobDesc {
    path: String,
    rig_path: Option<String>,
    param: Option<String>,
    unit: &'static str,
    min: f64,
    max: f64,
    current: f64,
    coupled_with: Vec<&'static str>,
}

fn r4(x: f64) -> f64 {
    (x * 10000.0).round() / 10000.0
}

impl KnobDesc {
    fn to_json_filtered(&self, present: &BTreeSet<String>) -> Json {
        let mut obj = Json::obj([
            ("path", Json::from(self.path.as_str())),
            ("unit", Json::from(self.unit)),
            ("min", Json::from(r4(self.min))),
            ("max", Json::from(r4(self.max))),
            ("current", Json::from(r4(self.current))),
        ]);
        if let Some(rp) = &self.rig_path {
            obj.set("rig_path", Json::from(rp.as_str()));
        }
        if let Some(p) = &self.param {
            obj.set("param", Json::from(p.as_str()));
        }
        let live_coupled: Vec<&str> = self
            .coupled_with
            .iter()
            .copied()
            .filter(|c| present.contains(*c))
            .collect();
        if !live_coupled.is_empty() {
            obj.set("coupled_with", Json::arr(live_coupled.into_iter().map(Json::from)));
        }
        obj
    }
}

/// Inspects a JSON field at `shape[key]` (or `shape[sub][key]`) to extract `(current_value,
/// optional_param_name)`.
fn read_field(shape: &Json, sub: Option<&str>, key: &str, params: &BTreeMap<String, f64>) -> (Option<f64>, Option<String>) {
    let container = match sub {
        Some(s) => match shape.get(s) {
            Some(v) => v,
            None => return (None, None),
        },
        None => shape,
    };
    let Some(val) = container.get(key) else {
        return (None, None);
    };
    if let Some(n) = val.as_f64() {
        return (Some(n), None);
    }
    if let Some(s) = val.as_str() {
        let pname = s.strip_prefix('$').unwrap_or(s);
        if let Some(&v) = params.get(pname) {
            return (Some(v), Some(pname.to_owned()));
        }
    }
    (None, None)
}

/// Builds the full catalog of knobs available for `data` (human, head, or creature + sibling
/// `pilus` parts).
fn build_catalog(data: &ModernData) -> BTreeMap<String, KnobDesc> {
    let mut cat = BTreeMap::new();
    let p_prefix = format!("parts[{}].shape", data.part_index);
    let shape = data
        .recipe
        .get("parts")
        .and_then(Json::as_array)
        .and_then(|a| a.get(data.part_index))
        .and_then(|p| p.get("shape"))
        .cloned()
        .unwrap_or(Json::Null);

    let has_rig_homo = data.recipe.get("rig").and_then(|r| r.get("homo")).is_some();
    let has_rig_plan = data.recipe.get("rig").and_then(|r| r.get("body_plan")).is_some();

    match data.kind {
        ModernKind::HomoBody | ModernKind::HomoHead => {
            let sex = if matches!(shape.get("sex").and_then(Json::as_str), Some("male" | "m")) {
                Sex::Male
            } else {
                Sex::Female
            };
            let op = if data.kind == ModernKind::HomoBody { "homo_body" } else { "homo_head" };
            let (cur_s, _) = read_field(&shape, None, "stature", &data.params);
            let anime = shape.get("style").and_then(Json::as_str) == Some("anime");
            let rig_p = |suffix: &str| has_rig_homo.then(|| format!("rig.homo.{suffix}"));

            let anime_style = anime.then(specula_model::homo::forma::BodyStyleOverrides::anime);
            for spec in knobs_for_homo(op, sex, cur_s) {
                if spec.kind == KnobKind::Color {
                    continue;
                }
                let (sub, key) = match spec.path.split_once('.') {
                    Some((s, k)) => (Some(s), k),
                    None => (None, spec.path.as_str()),
                };
                let (cur_v, param) = read_field(&shape, sub, key, &data.params);
                let dflt = if let Some(ref ast) = anime_style {
                    match spec.path.as_str() {
                        "overrides.head_scale" => ast.head_scale,
                        "overrides.trunk_scale" => ast.trunk_scale,
                        "overrides.leg_scale" => ast.leg_scale,
                        "overrides.arm_scale" => ast.arm_scale,
                        "overrides.limb_slender" => ast.limb_slender,
                        "overrides.torso_chest" => ast.torso_width[0],
                        "overrides.torso_waist" => ast.torso_width[1],
                        "overrides.torso_hips" => ast.torso_width[2],
                        "overrides.iris_ratio" => DEFAULT_IRIS_RATIO_ANIME,
                        _ => key
                            .strip_prefix("")
                            .and_then(|k| (sub == Some("overrides")).then(|| ast.head_style.face.numbers.get(k).copied()).flatten())
                            .unwrap_or(spec.default),
                    }
                } else {
                    spec.default
                };
                let coupled_with = if spec.path == "stature" && shape.get("weight").is_none() {
                    Vec::new()
                } else {
                    spec.coupled_with.to_vec()
                };
                cat.insert(
                    spec.path.clone(),
                    KnobDesc {
                        path: format!("{p_prefix}.{}", spec.path),
                        rig_path: rig_p(&spec.path),
                        param,
                        unit: spec.unit,
                        min: spec.min,
                        max: spec.max,
                        current: cur_v.unwrap_or(dflt),
                        coupled_with,
                    },
                );
            }
        }
        ModernKind::BodyPlan => {
            let rig_p = |suffix: &str| has_rig_plan.then(|| format!("rig.body_plan.{suffix}"));
            let (top_scale, _) = read_field(&shape, None, "scale", &data.params);
            for spec in PLAN_SCALE_SPECS {
                let Some(key) = spec.path.strip_prefix("scales.") else { continue };
                let (cur_v, p_v) = read_field(&shape, Some("scales"), key, &data.params);
                let dflt = if key == "overall" {
                    top_scale.unwrap_or(spec.default)
                } else {
                    spec.default
                };
                cat.insert(
                    spec.path.to_owned(),
                    KnobDesc {
                        path: format!("{p_prefix}.{}", spec.path),
                        rig_path: rig_p(spec.path),
                        param: p_v,
                        unit: spec.unit,
                        min: spec.min,
                        max: spec.max,
                        current: cur_v.unwrap_or(dflt),
                        coupled_with: Vec::new(),
                    },
                );
            }
        }
    }

    // Sibling `pilus` parts: derive knobs directly from `specula_model::knobs::pilus_knobs_for_style`.
    for (pidx, pname, _) in detect_pilus_parts(&data.recipe) {
        let pshape = data
            .recipe
            .get("parts")
            .and_then(Json::as_array)
            .and_then(|a| a.get(pidx))
            .and_then(|p| p.get("shape"))
            .cloned()
            .unwrap_or(Json::Null);
        let style = pshape
            .get("style")
            .and_then(Json::as_str)
            .and_then(specula_model::pilus::HairStyle::parse)
            .unwrap_or(specula_model::pilus::HairStyle::Bob);
        for spec in pilus_knobs_for_style(style) {
            if !matches!(spec.path.as_str(), "length" | "density" | "volume" | "eumelanin" | "pheomelanin") {
                continue;
            }
            let id = format!("pilus.{pname}.{}", spec.path);
            let (cur, param) = read_field(&pshape, None, &spec.path, &data.params);
            cat.insert(
                id,
                KnobDesc {
                    path: format!("parts[{pidx}].shape.{}", spec.path),
                    rig_path: None,
                    param,
                    unit: spec.unit,
                    min: spec.min,
                    max: spec.max,
                    current: cur.unwrap_or(spec.default),
                    coupled_with: spec.coupled_with.to_vec(),
                },
            );
        }
    }

    cat
}

fn filter_present(candidates: &[&str], cat: &BTreeMap<String, KnobDesc>) -> Vec<String> {
    let mut out = Vec::new();
    for &c in candidates {
        if cat.contains_key(c) && !out.iter().any(|x| x == c) {
            out.push(c.to_owned());
            if out.len() >= MAX_HANDLES {
                break;
            }
        }
    }
    out
}

fn handles_for_caliper(name: &str, kind: ModernKind, cat: &BTreeMap<String, KnobDesc>) -> Vec<String> {
    if let Some(rest) = name.strip_prefix("pilus.") {
        if let Some((pname, metric)) = rest.split_once('.') {
            let cands: Vec<String> = match metric {
                "drop" => vec![format!("pilus.{pname}.length"), format!("pilus.{pname}.volume")],
                "breadth" => vec![format!("pilus.{pname}.volume"), format!("pilus.{pname}.length")],
                _ => vec![format!("pilus.{pname}.length"), format!("pilus.{pname}.volume")],
            };
            let refs: Vec<&str> = cands.iter().map(String::as_str).collect();
            return filter_present(&refs, cat);
        }
    }
    let list: &[&str] = match kind {
        ModernKind::HomoBody | ModernKind::HomoHead => match name {
            "stature" => &["stature", "overrides.leg_scale", "overrides.trunk_scale"],
            "shoulder_breadth" => &["overrides.torso_chest", "traits.shoulders", "weight", "stature"],
            "chest_breadth" => &["overrides.torso_chest", "traits.chest", "weight"],
            "waist_breadth" => &["overrides.torso_waist", "traits.waist", "weight"],
            "hip_breadth" => &["overrides.torso_hips", "traits.hips", "weight"],
            "arm_length_l" => &["overrides.arm_scale", "traits.arms", "stature"],
            "leg_length_l" => &["overrides.leg_scale", "traits.legs", "stature"],
            "face_upper_third" | "face_middle_third" | "face_lower_third" | "face_height_sellion_menton" => &[
                "overrides.nose.length",
                "overrides.mouth.upper",
                "overrides.mouth.lower",
                "overrides.head_scale",
                "traits.head",
                "stature",
            ],
            "bizygomatic_breadth" => &["overrides.cheek.prominence", "overrides.head_scale", "traits.head", "stature"],
            "bigonial_jaw_breadth" => &["overrides.jaw.breadth", "overrides.jaw_narrow", "overrides.chin.breadth", "overrides.head_scale", "traits.head"],
            "interpupillary_breadth" => &["overrides.eye.spacing", "overrides.eye_scale", "overrides.eye.opening", "overrides.head_scale", "traits.head"],
            "mouth_breadth" => &["overrides.mouth.breadth", "overrides.head_scale", "traits.head", "stature"],
            "nose_length" => &["overrides.nose.length", "overrides.nose_scale", "overrides.head_scale", "traits.head"],
            "nose_breadth" => &["overrides.nose.breadth", "overrides.nose_scale", "overrides.head_scale", "traits.head"],
            "ear_length_l" => &["overrides.ear.length", "overrides.ear_scale", "overrides.head_scale", "traits.head"],
            _ => &["traits.head", "stature", "weight"],
        },
        ModernKind::BodyPlan => match name {
            "body_length" => &["scales.length", "scales.overall", "scales.snout_length", "scales.tail_length"],
            "withers_height" | "rump_height" => &["scales.height", "scales.overall"],
            "chest_depth" | "waist_depth" => &["scales.height", "scales.overall"],
            "chest_width" => &["scales.width", "scales.overall"],
            "jaw_aperture" => &["scales.head_scale", "scales.snout_length", "scales.overall"],
            "ground_contact_y" => &["scales.height", "scales.overall"],
            _ => &["scales.overall", "scales.height", "scales.length", "scales.width"],
        },
    };
    filter_present(list, cat)
}

fn handles_for_anomaly(code: &str, region: &str, kind: ModernKind, cat: &BTreeMap<String, KnobDesc>) -> Vec<String> {
    if code == "hair_scalp_gap" {
        let pilus_ids: Vec<String> = cat
            .keys()
            .filter(|k| k.starts_with("pilus.") && (k.ends_with(".volume") || k.ends_with(".length")))
            .take(MAX_HANDLES)
            .cloned()
            .collect();
        if !pilus_ids.is_empty() {
            return pilus_ids;
        }
    }
    let list: &[&str] = match kind {
        ModernKind::BodyPlan => match code {
            "eyeball_occluded" => &["scales.head_scale", "scales.snout_length", "scales.overall"],
            "jaw_open_stretch" => &["scales.snout_length", "scales.head_scale", "scales.overall"],
            "ground_contact" => &["scales.height", "scales.overall"],
            _ => match region {
                "head_snout" | "mouth_jaw" => &["scales.head_scale", "scales.snout_length", "scales.overall"],
                "tail" => &["scales.tail_length", "scales.overall"],
                "forelegs" | "hindlegs" => &["scales.limb_slender", "scales.height", "scales.overall"],
                _ => &["scales.overall", "scales.width", "scales.height", "scales.length"],
            },
        },
        ModernKind::HomoBody | ModernKind::HomoHead => match code {
            "eyeball_occluded" | "orbital_clearance" => &["overrides.eye_scale", "overrides.head_scale", "traits.head"],
            "lip_eyelid_gap" => &["overrides.eye_scale", "overrides.jaw_narrow", "overrides.head_scale"],
            "arm_hip_clearance" => &["overrides.torso_hips", "overrides.limb_slender", "weight"],
            "jaw_open_stretch" => &["overrides.jaw_narrow", "overrides.head_scale"],
            "ground_contact" => &["overrides.leg_scale", "stature"],
            _ => &["overrides.head_scale", "stature", "weight"],
        },
    };
    filter_present(list, cat)
}

fn handles_for_node(name: &str, bone: &str, kind: ModernKind, cat: &BTreeMap<String, KnobDesc>) -> Vec<String> {
    let lower = name.to_ascii_lowercase();
    let list: &[&str] = match kind {
        ModernKind::BodyPlan => {
            if lower.contains("snout") || lower.contains("mouth") || lower.contains("lip") {
                &["scales.snout_length", "scales.head_scale", "scales.overall"]
            } else if lower.contains("ear") {
                &["scales.ear_scale", "scales.head_scale", "scales.overall"]
            } else if lower.contains("head") || lower.contains("jaw") {
                &["scales.head_scale", "scales.overall"]
            } else if lower.contains("tail") {
                &["scales.tail_length", "scales.overall"]
            } else if lower.contains("front") || lower.contains("hind") || lower.contains("paw") || lower.contains("leg") {
                &["scales.height", "scales.limb_slender", "scales.overall"]
            } else {
                &["scales.overall", "scales.length", "scales.height", "scales.width"]
            }
        }
        ModernKind::HomoBody | ModernKind::HomoHead => {
            if lower.contains("eye") || lower.contains("brow") {
                &["overrides.eye.spacing", "overrides.eye.opening", "overrides.eye.height", "overrides.eye_scale", "overrides.brow.ridge", "overrides.head_scale"]
            } else if lower.contains("mouth") || lower.contains("lip") || lower.contains("stomion") {
                &["overrides.mouth.breadth", "overrides.mouth.upper", "overrides.mouth.lower", "overrides.head_scale", "traits.head"]
            } else if lower.contains("nose") || lower.contains("sellion") || lower.contains("subnasale") {
                &["overrides.nose.length", "overrides.nose.breadth", "overrides.nose.projection", "overrides.nose_scale", "overrides.head_scale"]
            } else if lower.contains("ear") || lower.contains("tragion") {
                &["overrides.ear.length", "overrides.ear.protrusion", "overrides.ear_scale", "overrides.head_scale", "traits.head"]
            } else if lower.contains("jaw") || lower.contains("chin") || lower.contains("menton") || lower.contains("gonion") {
                &["overrides.jaw.breadth", "overrides.chin.breadth", "overrides.jaw_narrow", "overrides.head_scale", "traits.head"]
            } else if lower.contains("cheek") {
                &["overrides.cheek.prominence", "overrides.cheek.drop", "overrides.head_scale", "traits.head"]
            } else if lower.starts_with("head.") || bone == "head" {
                &["overrides.head_scale", "traits.head", "stature"]
            } else if lower.contains("chest") || lower.contains("acromion") || bone == "chest" {
                &["overrides.torso_chest", "traits.shoulders", "weight"]
            } else if lower.contains("waist") || bone == "spine" {
                &["overrides.torso_waist", "traits.waist", "weight"]
            } else if lower.contains("hip") || lower.contains("glute") || bone == "hips" {
                &["overrides.torso_hips", "traits.hips", "weight"]
            } else if lower.contains("arm") || lower.contains("hand") || bone.contains("arm") || bone.contains("hand") {
                &["overrides.arm_scale", "overrides.limb_slender", "traits.arms"]
            } else if lower.contains("leg") || lower.contains("thigh") || lower.contains("shin") || lower.contains("foot") || bone.contains("thigh") || bone.contains("shin") || bone.contains("foot") {
                &["overrides.leg_scale", "overrides.limb_slender", "traits.legs"]
            } else {
                &["stature", "weight"]
            }
        }
    };
    filter_present(list, cat)
}

/// Adds top-level deduplicated `knobs` and per-caliper / per-anomaly / (optional) per-node
/// `driven_by` arrays (`<= MAX_HANDLES`) to `out`.
pub fn decorate(out: &mut Json, data: &ModernData, nodes_too: bool) {
    let cat = build_catalog(data);
    if cat.is_empty() {
        return;
    }
    let mut used: BTreeSet<String> = BTreeSet::new();

    if let Json::Obj(fields) = out {
        for (k, v) in fields.iter_mut() {
            match (k.as_str(), v) {
                ("calipers", Json::Arr(list)) => {
                    for item in list.iter_mut() {
                        if let Some(cname) = item.get("name").and_then(Json::as_str).map(str::to_owned) {
                            let handles = handles_for_caliper(&cname, data.kind, &cat);
                            for h in &handles {
                                used.insert(h.clone());
                            }
                            if !handles.is_empty() {
                                item.set("driven_by", Json::arr(handles.iter().map(|s| Json::from(s.as_str()))));
                            }
                        }
                    }
                }
                ("anomalies", Json::Arr(list)) => {
                    for item in list.iter_mut() {
                        let code = item.get("code").and_then(Json::as_str).unwrap_or("").to_owned();
                        let region = item.get("region").and_then(Json::as_str).unwrap_or("").to_owned();
                        let handles = handles_for_anomaly(&code, &region, data.kind, &cat);
                        for h in &handles {
                            used.insert(h.clone());
                        }
                        if !handles.is_empty() {
                            item.set("driven_by", Json::arr(handles.iter().map(|s| Json::from(s.as_str()))));
                        }
                    }
                }
                ("nodes", Json::Arr(list)) if nodes_too => {
                    for item in list.iter_mut() {
                        let name = item.get("name").and_then(Json::as_str).unwrap_or("").to_owned();
                        let bone = item.get("bone").and_then(Json::as_str).unwrap_or("").to_owned();
                        let handles = handles_for_node(&name, &bone, data.kind, &cat);
                        for h in &handles {
                            used.insert(h.clone());
                        }
                        if !handles.is_empty() {
                            item.set("driven_by", Json::arr(handles.iter().map(|s| Json::from(s.as_str()))));
                        }
                    }
                }
                _ => {}
            }
        }
    }

    if !used.is_empty() {
        // Pull in `coupled_with` partners so `knobs` is self-contained (in concise macro view,
        // expand only BMI stature/weight coupling so the overview stays well under CONCISE_BYTES;
        // region/micro/detailed zooms expand all coupled fine facial partners).
        let mut extra = Vec::new();
        for id in &used {
            if let Some(k) = cat.get(id) {
                for &c in &k.coupled_with {
                    if (nodes_too || matches!(c, "stature" | "weight")) && cat.contains_key(c) {
                        extra.push(c.to_owned());
                    }
                }
            }
        }
        used.extend(extra);
        let knobs = Json::obj(
            used.iter()
                .filter_map(|id| cat.get(id).map(|k| (id.as_str(), k.to_json_filtered(&used)))),
        );
        out.set("knobs", knobs);
    }
}
