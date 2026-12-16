//! Schema-derived `driven_by` handles for `sight_nodes` (`docs/design/REALISM_SIGHT_HANDLES.md` §5).
//!
//! Derives knob descriptors mechanically from:
//! - `specula_corpus::ansur::{statures, mass_indices, traits}` (including dynamic BMI weight
//!   `[min, max]` for the active `stature` and `coupled_with: ["weight"]`),
//! - `specula_model::nervus::inspect::{HOMO_MACRO_OVERRIDES, FACE_DOTTED_KEYS, face_key_range}`
//!   backed by `facies::Face::of` / `Face::check`,
//! - `BodyPlanData` `scale_group` scales (`overall`, `width`, `height`, `length`, `head_scale`,
//!   `snout_length`, `ear_scale`, `tail_length`, `limb_slender`),
//! - `pilus::HairParams` (`length`, `density`, `volume`, `eumelanin`, `pheomelanin`).
//!
//! Emits a deduplicated top-level `knobs: { "<id>": { path, rig_path?, param?, unit, min, max,
//! current, coupled_with? } }` and compact `driven_by: ["<id>", ...]` (`<= MAX_HANDLES = 6`) on
//! every caliper, anomaly, and (when `nodes_too`: `region`/`micro`/`detailed`) node.
//!
//! Structured cleanly so the coordinator can wire directly to `specula_model::knobs` at Wave A
//! integration.

use std::collections::{BTreeMap, BTreeSet};

use specula_core::Json;
use specula_model::nervus::inspect::{corpus_knob_bounds, HOMO_MACRO_OVERRIDES};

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
    fn to_json(&self) -> Json {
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
        if !self.coupled_with.is_empty() {
            obj.set("coupled_with", Json::arr(self.coupled_with.iter().map(|s| Json::from(*s))));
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
            let female = !matches!(shape.get("sex").and_then(Json::as_str), Some("male" | "m"));
            let (cur_s, p_s) = read_field(&shape, None, "stature", &data.params);
            let (cur_w, p_w) = read_field(&shape, None, "weight", &data.params);
            let cb = corpus_knob_bounds(female, cur_s, cur_w);

            let rig_p = |suffix: &str| has_rig_homo.then(|| format!("rig.homo.{suffix}"));

            cat.insert(
                "stature".into(),
                KnobDesc {
                    path: format!("{p_prefix}.stature"),
                    rig_path: rig_p("stature"),
                    param: p_s,
                    unit: "m",
                    min: cb.stature_min_m,
                    max: cb.stature_max_m,
                    current: cb.stature_cur_m,
                    coupled_with: if shape.get("weight").is_some() { vec!["weight"] } else { Vec::new() },
                },
            );
            cat.insert(
                "weight".into(),
                KnobDesc {
                    path: format!("{p_prefix}.weight"),
                    rig_path: rig_p("weight"),
                    param: p_w,
                    unit: "kg",
                    min: cb.weight_min_kg,
                    max: cb.weight_max_kg,
                    current: cb.weight_cur_kg,
                    coupled_with: vec!["stature"],
                },
            );
            let (cur_age, p_age) = read_field(&shape, None, "age", &data.params);
            cat.insert(
                "age".into(),
                KnobDesc {
                    path: format!("{p_prefix}.age"),
                    rig_path: rig_p("age"),
                    param: p_age,
                    unit: "yr",
                    min: 18.0,
                    max: 65.0,
                    current: cur_age.unwrap_or(30.0),
                    coupled_with: Vec::new(),
                },
            );

            // All 14 ANSUR II corpus traits mechanically from `specula_corpus::ansur::traits()`.
            for tname in cb.trait_names {
                let id = format!("traits.{tname}");
                let (cur_t, p_t) = read_field(&shape, Some("traits"), tname, &data.params);
                cat.insert(
                    id,
                    KnobDesc {
                        path: format!("{p_prefix}.traits.{tname}"),
                        rig_path: rig_p(&format!("traits.{tname}")),
                        param: p_t,
                        unit: "sd",
                        min: -3.0,
                        max: 3.0,
                        current: cur_t.unwrap_or(0.0),
                        coupled_with: Vec::new(),
                    },
                );
            }

            // 14 macro overrides from `HOMO_MACRO_OVERRIDES` (supported on homo_body).
            if data.kind == ModernKind::HomoBody {
                let anime = shape.get("style").and_then(Json::as_str) == Some("anime");
                for &(name, lo, hi) in &HOMO_MACRO_OVERRIDES {
                    let id = format!("overrides.{name}");
                    let (cur_o, p_o) = read_field(&shape, Some("overrides"), name, &data.params);
                    let dflt = match name {
                        "iris_ratio" => if anime { 0.50 } else { 0.41 },
                        _ => 1.0,
                    };
                    cat.insert(
                        id,
                        KnobDesc {
                            path: format!("{p_prefix}.overrides.{name}"),
                            rig_path: rig_p(&format!("overrides.{name}")),
                            param: p_o,
                            unit: "ratio",
                            min: lo,
                            max: hi,
                            current: cur_o.unwrap_or(dflt),
                            coupled_with: Vec::new(),
                        },
                    );
                }
            }

            // Fine facial dotted keys derived from `facies::Face::of` + `face_key_range`.
            for (key, lo, hi, dflt) in cb.face_keys {
                let id = format!("overrides.{key}");
                let (cur_f, p_f) = read_field(&shape, Some("overrides"), key, &data.params);
                cat.insert(
                    id,
                    KnobDesc {
                        path: format!("{p_prefix}.overrides.{key}"),
                        rig_path: rig_p(&format!("overrides.{key}")),
                        param: p_f,
                        unit: "m",
                        min: lo,
                        max: hi,
                        current: cur_f.unwrap_or(dflt),
                        coupled_with: Vec::new(),
                    },
                );
            }
        }
        ModernKind::BodyPlan => {
            let rig_p = |suffix: &str| has_rig_plan.then(|| format!("rig.body_plan.{suffix}"));
            let plan_scales: &[(&str, f64, f64)] = &[
                ("overall", 0.2, 5.0),
                ("width", 0.4, 2.5),
                ("height", 0.4, 2.5),
                ("length", 0.4, 2.5),
                ("head_scale", 0.4, 2.5),
                ("snout_length", 0.4, 2.5),
                ("ear_scale", 0.4, 2.5),
                ("tail_length", 0.4, 2.5),
                ("limb_slender", 0.4, 2.5),
            ];
            for &(key, lo, hi) in plan_scales {
                let id = format!("scales.{key}");
                let (cur_v, p_v) = read_field(&shape, Some("scales"), key, &data.params);
                cat.insert(
                    id,
                    KnobDesc {
                        path: format!("{p_prefix}.scales.{key}"),
                        rig_path: rig_p(&format!("scales.{key}")),
                        param: p_v,
                        unit: "ratio",
                        min: lo,
                        max: hi,
                        current: cur_v.unwrap_or(1.0),
                        coupled_with: Vec::new(),
                    },
                );
            }
        }
    }

    // Sibling `pilus` parts: derive knobs from `HairParams` ranges (`procgen.rs` `pilus_built`).
    for (pidx, pname, _) in detect_pilus_parts(&data.recipe) {
        let pshape = data
            .recipe
            .get("parts")
            .and_then(Json::as_array)
            .and_then(|a| a.get(pidx))
            .and_then(|p| p.get("shape"))
            .cloned()
            .unwrap_or(Json::Null);
        let style_dflt = pshape
            .get("style")
            .and_then(Json::as_str)
            .and_then(specula_model::pilus::HairStyle::parse)
            .map(specula_model::pilus::HairParams::for_style);
        let specs: [(&str, &str, f64, f64, f64); 5] = [
            ("length", "m", 0.002, 1.50, style_dflt.as_ref().map_or(0.20, |p| p.length_m)),
            ("density", "ratio", 0.2, 2.0, style_dflt.as_ref().map_or(1.0, |p| p.density)),
            ("volume", "ratio", 0.3, 2.0, style_dflt.as_ref().map_or(1.0, |p| p.volume)),
            ("eumelanin", "ratio", 0.0, 8.0, style_dflt.as_ref().map_or(1.6, |p| p.eumelanin)),
            ("pheomelanin", "ratio", 0.0, 4.0, style_dflt.as_ref().map_or(0.25, |p| p.pheomelanin)),
        ];
        for (field, unit, lo, hi, dflt) in specs {
            let id = format!("pilus.{pname}.{field}");
            let (cur, param) = read_field(&pshape, None, field, &data.params);
            cat.insert(
                id,
                KnobDesc {
                    path: format!("parts[{pidx}].shape.{field}"),
                    rig_path: None,
                    param,
                    unit,
                    min: lo,
                    max: hi,
                    current: cur.unwrap_or(dflt),
                    coupled_with: Vec::new(),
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
        ModernKind::HomoBody => match name {
            "stature" => &["stature", "overrides.leg_scale", "overrides.trunk_scale"],
            "shoulder_breadth" => &["overrides.torso_chest", "traits.shoulders", "weight", "stature"],
            "chest_breadth" => &["overrides.torso_chest", "traits.chest", "weight"],
            "waist_breadth" => &["overrides.torso_waist", "traits.waist", "weight"],
            "hip_breadth" => &["overrides.torso_hips", "traits.hips", "weight"],
            "arm_length_l" => &["overrides.arm_scale", "traits.arms", "stature"],
            "leg_length_l" => &["overrides.leg_scale", "traits.legs", "stature"],
            "face_upper_third" | "face_middle_third" | "face_lower_third" | "face_height_sellion_menton" => {
                &["overrides.head_scale", "traits.head", "stature"]
            }
            "bizygomatic_breadth" => &["overrides.head_scale", "traits.head", "stature"],
            "bigonial_jaw_breadth" => &["overrides.jaw_narrow", "overrides.head_scale", "traits.head"],
            "interpupillary_breadth" => &["overrides.eye_scale", "overrides.head_scale", "traits.head"],
            "mouth_breadth" => &["overrides.head_scale", "traits.head", "stature"],
            "nose_length" | "nose_breadth" => &["overrides.nose_scale", "overrides.head_scale", "traits.head"],
            "ear_length_l" => &["overrides.ear_scale", "overrides.head_scale", "traits.head"],
            _ => &["stature", "weight"],
        },
        ModernKind::HomoHead => match name {
            "face_upper_third" | "face_middle_third" | "face_lower_third" | "face_height_sellion_menton" | "bizygomatic_breadth" => {
                &["traits.head", "stature"]
            }
            "bigonial_jaw_breadth" => &["traits.head", "stature"],
            "interpupillary_breadth" => &["traits.head", "stature"],
            "mouth_breadth" | "nose_length" | "nose_breadth" | "ear_length_l" => &["traits.head", "stature"],
            _ => &["traits.head", "stature"],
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
        ModernKind::HomoBody => {
            if lower.contains("eye") || lower.contains("brow") {
                &["overrides.eye_scale", "overrides.head_scale", "traits.head"]
            } else if lower.contains("nose") || lower.contains("sellion") || lower.contains("subnasale") {
                &["overrides.nose_scale", "overrides.head_scale", "traits.head"]
            } else if lower.contains("ear") || lower.contains("tragion") {
                &["overrides.ear_scale", "overrides.head_scale", "traits.head"]
            } else if lower.contains("jaw") || lower.contains("chin") || lower.contains("menton") || lower.contains("gonion") {
                &["overrides.jaw_narrow", "overrides.head_scale", "traits.head"]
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
        ModernKind::HomoHead => &["traits.head", "stature"],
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
        // Also pull in any `coupled_with` partner so `knobs` is self-contained.
        let mut extra = Vec::new();
        for id in &used {
            if let Some(k) = cat.get(id) {
                for &c in &k.coupled_with {
                    if cat.contains_key(c) {
                        extra.push(c.to_owned());
                    }
                }
            }
        }
        used.extend(extra);
        let knobs = Json::obj(
            used.iter()
                .filter_map(|id| cat.get(id).map(|k| (id.as_str(), k.to_json()))),
        );
        out.set("knobs", knobs);
    }
}
