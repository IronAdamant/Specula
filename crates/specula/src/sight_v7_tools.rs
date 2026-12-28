//! Bounded argument parsers and MCP schema fragments for Sight v7 `sight_measure` modes
//! (`mesh_fairness`, `hand_proportions`) and preset registration constants (`S7-1..S7-6`).
//!
//! Zero new MCP tools (`definitions().len()` stays 9). Pure parsing/validation: zero GPU, zero
//! disk, zero unsafe, zero prints, zero role strings.

use specula_core::Json;
use specula_sight::FairnessMode;

use crate::sight_lab_tools::{j_enum, j_int, j_num, MeasureMode, MeasureSpec};
use crate::tools::{bool_arg, check_keys, int_arg, key_value, num_in, string_arg, vec3_arg};
use crate::world::EntityKey;

const MAX_FILTER_ITEMS: usize = 16;
const MAX_TOKEN_CHARS: usize = 128;

/// Parsed bounded request for `sight_measure mode="mesh_fairness"` (`S7-3`).
#[derive(Clone, Debug)]
pub struct MeshFairnessSpec {
    pub target_a: EntityKey,
    pub fairness_mode: FairnessMode,
    pub sharp_dihedral_deg: f32,
    pub normal_agree_deg: f32,
    pub crease_angle_deg: f32,
    pub max_p95_dihedral_deg: f32,
    pub max_sharp_edge_ratio: f32,
    pub submesh_filter: Option<Vec<String>>,
    pub loop_filter: Option<String>,
    pub audit_hair_cards: Option<bool>,
    pub card_match_tokens: Option<Vec<String>>,
    pub max_card_width_mm: f32,
    pub p95_card_width_mm: f32,
    pub max_scalp_float_mm: f32,
    pub min_cross_section_curve_deg: Option<f32>,
    pub audit_silhouette: bool,
    pub silhouette_side: String,
    pub focus_center: Option<[f32; 3]>,
    pub focus_radius_m: Option<f32>,
    pub silhouette_size: u32,
    pub max_corner_limit_deg: f32,
    pub lod: usize,
    pub time_s: Option<f32>,
}

/// Parsed bounded request for `sight_measure mode="hand_proportions"` (`S7-4`).
#[derive(Clone, Debug)]
pub struct HandProportionsSpec {
    pub target_a: EntityKey,
    pub side: String,
    pub is_gripped: bool,
    pub slices: usize,
    pub r_bound_m: f32,
    pub min_palm_thick_ratio: f32,
    pub max_palm_thick_ratio: f32,
    pub min_middle_to_palm: f32,
    pub max_middle_to_palm: f32,
    pub max_cmc_outside_mm: f32,
    pub max_cmc_protrusion_ratio: f32,
    pub min_web_gap_mm: f32,
    pub check_digit_taper: bool,
    pub lod: usize,
    pub time_s: Option<f32>,
}

/// Dispatches Sight v7 `sight_measure` modes (`mesh_fairness`, `hand_proportions`) BEFORE
/// [`crate::sight_v6_tools::parse_measure_v6`].
pub(crate) fn parse_measure_v7(args: &Json) -> Option<Result<MeasureSpec, String>> {
    let mode_s = args.get("mode").filter(|v| !v.is_null())?.as_str()?;
    Some(match mode_s {
        "mesh_fairness" => parse_mesh_fairness(args).map(|mf| MeasureSpec {
            target_a: mf.target_a.clone(), lod: mf.lod, time_s: mf.time_s,
            mode: MeasureMode::MeshFairness(Box::new(mf)),
        }),
        "hand_proportions" => parse_hand_proportions(args).map(|hp| MeasureSpec {
            target_a: hp.target_a.clone(), lod: hp.lod, time_s: hp.time_s,
            mode: MeasureMode::HandProportions(Box::new(hp)),
        }),
        _ => return None,
    })
}

/// Parses and bounds `sight_measure mode="mesh_fairness"` arguments.
pub(crate) fn parse_mesh_fairness(args: &Json) -> Result<MeshFairnessSpec, String> {
    check_keys(args, "sight_measure mesh_fairness", &[&[
        "mode", "target_a", "fairness_mode", "sharp_dihedral_deg", "normal_agree_deg",
        "crease_angle_deg", "max_p95_dihedral_deg", "max_sharp_edge_ratio", "submesh_filter",
        "loop_filter", "audit_hair_cards", "card_match_tokens", "max_card_width_mm",
        "p95_card_width_mm", "max_scalp_float_mm", "min_cross_section_curve_deg",
        "audit_silhouette", "silhouette_side", "focus_center", "focus_radius_m",
        "silhouette_size", "max_corner_limit_deg", "lod", "time_s",
    ]])?;
    let ta = args.get("target_a").filter(|v| !v.is_null()).ok_or("'target_a' is required for mesh_fairness")?;
    let fairness_mode = match string_arg(args, "fairness_mode")? {
        None | Some("organic") => FairnessMode::Organic,
        Some("hard_surface") => FairnessMode::HardSurface,
        Some(other) => return Err(format!("'fairness_mode' must be \"organic\" or \"hard_surface\", not '{}'", crate::bounds::echo(other))),
    };
    let loop_filter = match string_arg(args, "loop_filter")? {
        None => None,
        Some(s) if !s.trim().is_empty() && s.chars().count() <= MAX_TOKEN_CHARS => Some(s.to_owned()),
        Some(_) => return Err(format!("'loop_filter' must be a non-empty string (<= {MAX_TOKEN_CHARS} chars)")),
    };
    let silhouette_side = match string_arg(args, "silhouette_side")? {
        None | Some("l") | Some("left") => "l".to_owned(),
        Some("r") | Some("right") => "r".to_owned(),
        Some("both") => "both".to_owned(),
        Some(other) => return Err(format!("'silhouette_side' must be l, r, or both, not '{}'", crate::bounds::echo(other))),
    };
    let max_card_width_mm = num_in(args, "max_card_width_mm", 1.0..=100.0)?.unwrap_or(12.0);
    let p95_card_width_mm = num_in(args, "p95_card_width_mm", 1.0..=100.0)?.unwrap_or(10.5);
    if p95_card_width_mm > max_card_width_mm {
        return Err("'p95_card_width_mm' must be <= 'max_card_width_mm'".into());
    }
    Ok(MeshFairnessSpec {
        target_a: key_value(ta, "target_a")?,
        fairness_mode,
        sharp_dihedral_deg: num_in(args, "sharp_dihedral_deg", 5.0..=90.0)?.unwrap_or(26.0),
        normal_agree_deg: num_in(args, "normal_agree_deg", 1.0..=60.0)?.unwrap_or(15.0),
        crease_angle_deg: num_in(args, "crease_angle_deg", 5.0..=85.0)?.unwrap_or(30.0),
        max_p95_dihedral_deg: num_in(args, "max_p95_dihedral_deg", 1.0..=90.0)?.unwrap_or(24.0),
        max_sharp_edge_ratio: num_in(args, "max_sharp_edge_ratio", 0.0..=1.0)?.unwrap_or(0.04),
        submesh_filter: parse_string_list(args, "submesh_filter")?,
        loop_filter,
        audit_hair_cards: bool_arg(args, "audit_hair_cards")?,
        card_match_tokens: parse_string_list(args, "card_match_tokens")?,
        max_card_width_mm,
        p95_card_width_mm,
        max_scalp_float_mm: num_in(args, "max_scalp_float_mm", 0.5..=50.0)?.unwrap_or(6.0),
        min_cross_section_curve_deg: num_in(args, "min_cross_section_curve_deg", 0.0..=180.0)?,
        audit_silhouette: bool_arg(args, "audit_silhouette")?.unwrap_or(false),
        silhouette_side,
        focus_center: match vec3_arg(args, "focus_center")? {
            Some(v) if [v.x, v.y, v.z].iter().all(|c| c.is_finite() && c.abs() <= 1.0e6) => Some([v.x, v.y, v.z]),
            Some(_) => return Err("'focus_center' coordinates must be finite and within [-1e6, 1e6]".into()),
            None => None,
        },
        focus_radius_m: num_in(args, "focus_radius_m", 0.01..=10.0)?,
        silhouette_size: int_arg(args, "silhouette_size", 64, 512)?.unwrap_or(384) as u32,
        max_corner_limit_deg: num_in(args, "max_corner_limit_deg", 5.0..=90.0)?.unwrap_or(24.0),
        lod: int_arg(args, "lod", 0, 3)?.unwrap_or(0) as usize,
        time_s: num_in(args, "time_s", 0.0..=1.0e6)?,
    })
}

/// Parses and bounds `sight_measure mode="hand_proportions"` arguments.
pub(crate) fn parse_hand_proportions(args: &Json) -> Result<HandProportionsSpec, String> {
    check_keys(args, "sight_measure hand_proportions", &[&[
        "mode", "target_a", "side", "is_gripped", "slices", "r_bound_m",
        "min_palm_thick_ratio", "max_palm_thick_ratio", "min_middle_to_palm", "max_middle_to_palm",
        "max_cmc_outside_mm", "max_cmc_protrusion_ratio", "min_web_gap_mm", "check_digit_taper",
        "lod", "time_s",
    ]])?;
    let ta = args.get("target_a").filter(|v| !v.is_null()).ok_or("'target_a' is required for hand_proportions")?;
    let side = match string_arg(args, "side")? {
        None | Some("l") | Some("left") => "l".to_owned(),
        Some("r") | Some("right") => "r".to_owned(),
        Some(other) => return Err(format!("'side' must be l, r, left, or right, not '{}'", crate::bounds::echo(other))),
    };
    let min_palm_thick_ratio = num_in(args, "min_palm_thick_ratio", 0.05..=0.8)?.unwrap_or(0.27);
    let max_palm_thick_ratio = num_in(args, "max_palm_thick_ratio", 0.10..=1.0)?.unwrap_or(0.39);
    if min_palm_thick_ratio > max_palm_thick_ratio {
        return Err("'min_palm_thick_ratio' must be <= 'max_palm_thick_ratio'".into());
    }
    let min_middle_to_palm = num_in(args, "min_middle_to_palm", 0.2..=2.0)?.unwrap_or(0.74);
    let max_middle_to_palm = num_in(args, "max_middle_to_palm", 0.3..=2.5)?.unwrap_or(1.05);
    if min_middle_to_palm > max_middle_to_palm {
        return Err("'min_middle_to_palm' must be <= 'max_middle_to_palm'".into());
    }
    Ok(HandProportionsSpec {
        target_a: key_value(ta, "target_a")?,
        side,
        is_gripped: bool_arg(args, "is_gripped")?.unwrap_or(false),
        slices: int_arg(args, "slices", 3, 64)?.unwrap_or(12) as usize,
        r_bound_m: num_in(args, "r_bound_m", 0.005..=0.2)?.unwrap_or(0.022),
        min_palm_thick_ratio,
        max_palm_thick_ratio,
        min_middle_to_palm,
        max_middle_to_palm,
        max_cmc_outside_mm: num_in(args, "max_cmc_outside_mm", 0.0..=50.0)?.unwrap_or(4.0),
        max_cmc_protrusion_ratio: num_in(args, "max_cmc_protrusion_ratio", 0.05..=1.5)?.unwrap_or(0.42),
        min_web_gap_mm: num_in(args, "min_web_gap_mm", 0.0..=20.0)?.unwrap_or(1.2),
        check_digit_taper: bool_arg(args, "check_digit_taper")?.unwrap_or(true),
        lod: int_arg(args, "lod", 0, 3)?.unwrap_or(0) as usize,
        time_s: num_in(args, "time_s", 0.0..=1.0e6)?,
    })
}

fn parse_string_list(args: &Json, key: &str) -> Result<Option<Vec<String>>, String> {
    let Some(v) = args.get(key).filter(|v| !v.is_null()) else { return Ok(None) };
    let Some(arr) = v.as_array().filter(|a| !a.is_empty() && a.len() <= MAX_FILTER_ITEMS) else {
        return Err(format!("'{key}' must hold 1..={MAX_FILTER_ITEMS} non-empty strings"));
    };
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let Some(s) = item.as_str().filter(|s| !s.trim().is_empty() && s.chars().count() <= MAX_TOKEN_CHARS) else {
            return Err(format!("'{key}' entries must be non-empty strings (<= {MAX_TOKEN_CHARS} chars)"));
        };
        out.push(s.to_owned());
    }
    Ok(Some(out))
}

/// Additional MCP schema properties merged into `sight_measure`'s `ToolDef` for Sight v7 modes.
pub(crate) fn measure_v7_props() -> Vec<(&'static str, Json)> {
    let str_arr = |d: &str| Json::obj([
        ("type", Json::from("array")), ("minItems", Json::from(1)), ("maxItems", Json::from(MAX_FILTER_ITEMS)),
        ("items", Json::obj([("type", Json::from("string")), ("maxLength", Json::from(MAX_TOKEN_CHARS))])),
        ("description", Json::from(d)),
    ]);
    vec![
        ("fairness_mode", j_enum(&["organic", "hard_surface"], "Dihedral smoothness mode for mode=mesh_fairness (default organic)")),
        ("sharp_dihedral_deg", j_num(5.0, 90.0, "Sharp dihedral threshold in degrees (5..90, default 26)")),
        ("normal_agree_deg", j_num(1.0, 60.0, "Welded vertex-normal agreement threshold in degrees (1..60, default 15)")),
        ("crease_angle_deg", j_num(5.0, 85.0, "Hard-surface split-normal crease angle in degrees (5..85, default 30)")),
        ("max_p95_dihedral_deg", j_num(1.0, 90.0, "Maximum p95 dihedral angle in degrees (1..90, default 24)")),
        ("max_sharp_edge_ratio", j_num(0.0, 1.0, "Maximum fraction of sharp manifold edges (0..1, default 0.04)")),
        ("submesh_filter", str_arr("Optional submesh/material substrings for mode=mesh_fairness")),
        ("loop_filter", Json::obj([("type", Json::from("string")), ("maxLength", Json::from(MAX_TOKEN_CHARS)), ("description", Json::from("Optional semantic loop tag (e.g. face.ear) for mode=mesh_fairness"))])),
        ("audit_hair_cards", Json::obj([("type", Json::from("boolean")), ("description", Json::from("Enable __pilus_cards_ hair-card plank width & scalp float audit"))])),
        ("card_match_tokens", str_arr("Optional card submesh/material match tokens (default [\"__pilus_cards_\"])")),
        ("max_card_width_mm", j_num(1.0, 100.0, "Maximum hair-card ribbon width in mm (1..100, default 12)")),
        ("p95_card_width_mm", j_num(1.0, 100.0, "P95 hair-card ribbon width in mm (1..100, default 10.5)")),
        ("max_scalp_float_mm", j_num(0.5, 50.0, "Maximum hair-card scalp float distance in mm (0.5..50, default 6)")),
        ("min_cross_section_curve_deg", j_num(0.0, 180.0, "Optional minimum mean cross-section U-curvature angle in degrees")),
        ("audit_silhouette", Json::obj([("type", Json::from("boolean")), ("description", Json::from("Run 4-angle 3D silhouette smoothness check in mode=mesh_fairness"))])),
        ("silhouette_side", j_enum(&["l", "r", "both"], "Lateral side for auto focus box on bilateral loops (default l)")),
        ("focus_center", Json::obj([("type", Json::from("array")), ("minItems", Json::from(3)), ("maxItems", Json::from(3)), ("items", Json::obj([("type", Json::from("number"))])), ("description", Json::from("Optional 3D silhouette focus center [x, y, z] in metres"))])),
        ("focus_radius_m", j_num(0.01, 10.0, "Optional 3D silhouette focus radius in metres (0.01..10)")),
        ("silhouette_size", j_int(64, 512, "3D silhouette render size in pixels (64..512, default 384)")),
        ("max_corner_limit_deg", j_num(5.0, 90.0, "Maximum allowed silhouette corner angle in degrees (5..90, default 24)")),
        ("side", j_enum(&["l", "r", "left", "right"], "Hand side for mode=hand_proportions (default l)")),
        ("is_gripped", Json::obj([("type", Json::from("boolean")), ("description", Json::from("Whether hand is gripping an object (makes web gap info-only)"))])),
        ("min_palm_thick_ratio", j_num(0.05, 0.8, "Minimum palm_thick / palm_width ratio (default 0.27)")),
        ("max_palm_thick_ratio", j_num(0.10, 1.0, "Maximum palm_thick / palm_width ratio (default 0.39)")),
        ("min_middle_to_palm", j_num(0.2, 2.0, "Minimum middle finger / palm length ratio (default 0.74)")),
        ("max_middle_to_palm", j_num(0.3, 2.5, "Maximum middle finger / palm length ratio (default 1.05)")),
        ("max_cmc_outside_mm", j_num(0.0, 50.0, "Maximum thumb CMC overhang outside palm radial edge in mm (default 4.0)")),
        ("max_cmc_protrusion_ratio", j_num(0.05, 1.5, "Maximum thumb MCP protrusion ratio relative to palm width (default 0.42)")),
        ("min_web_gap_mm", j_num(0.0, 20.0, "Minimum rest inter-finger web gap in mm (default 1.2)")),
        ("check_digit_taper", Json::obj([("type", Json::from("boolean")), ("description", Json::from("Include all-5-digit taper checks in mode=hand_proportions (default true)"))])),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sight_lab_tools::{definitions, parse, SightLabCall};

    fn j(s: &str) -> Json { Json::parse(s).unwrap() }

    #[test]
    fn parses_mesh_fairness_and_hand_proportions_and_enforces_bounds() {
        assert_eq!(definitions().len(), 9, "Sight v7 must add zero new MCP tools");
        let ok_mf = parse("sight_measure", &j(r#"{"mode":"mesh_fairness","target_a":"/hero","fairness_mode":"organic","loop_filter":"face.ear","audit_hair_cards":true,"card_match_tokens":["__pilus_cards_hair"],"audit_silhouette":true,"silhouette_side":"l","max_card_width_mm":12.0,"p95_card_width_mm":10.5}"#)).unwrap().unwrap();
        let SightLabCall::Measure(m) = ok_mf else { panic!("expected measure") };
        let MeasureMode::MeshFairness(mf) = m.mode else { panic!("expected mesh_fairness") };
        assert_eq!((mf.fairness_mode, mf.loop_filter.as_deref(), mf.audit_silhouette), (FairnessMode::Organic, Some("face.ear"), true));

        let ok_hp = parse("sight_measure", &j(r#"{"mode":"hand_proportions","target_a":"/hero","side":"r","is_gripped":true,"slices":12,"r_bound_m":0.022}"#)).unwrap().unwrap();
        let SightLabCall::Measure(mh) = ok_hp else { panic!("expected measure") };
        let MeasureMode::HandProportions(hp) = mh.mode else { panic!("expected hand_proportions") };
        assert_eq!((hp.side.as_str(), hp.is_gripped, hp.slices), ("r", true, 12));

        // Negative arg bounds checks
        assert!(parse("sight_measure", &j(r#"{"mode":"mesh_fairness"}"#)).unwrap().is_err());
        assert!(parse("sight_measure", &j(r#"{"mode":"mesh_fairness","target_a":"/h","fairness_mode":"bogus"}"#)).unwrap().is_err());
        assert!(parse("sight_measure", &j(r#"{"mode":"mesh_fairness","target_a":"/h","max_card_width_mm":8,"p95_card_width_mm":10}"#)).unwrap().is_err());
        assert!(parse("sight_measure", &j(r#"{"mode":"mesh_fairness","target_a":"/h","sharp_dihedral_deg":2}"#)).unwrap().is_err());
        assert!(parse("sight_measure", &j(r#"{"mode":"mesh_fairness","target_a":"/h","silhouette_size":2048}"#)).unwrap().is_err());
        assert!(parse("sight_measure", &j(r#"{"mode":"hand_proportions"}"#)).unwrap().is_err());
        assert!(parse("sight_measure", &j(r#"{"mode":"hand_proportions","target_a":"/h","side":"center"}"#)).unwrap().is_err());
        assert!(parse("sight_measure", &j(r#"{"mode":"hand_proportions","target_a":"/h","min_palm_thick_ratio":0.5,"max_palm_thick_ratio":0.3}"#)).unwrap().is_err());
        assert!(parse("sight_measure", &j(r#"{"mode":"hand_proportions","target_a":"/h","r_bound_m":1.5}"#)).unwrap().is_err());
        assert!(parse("sight_aov", &j(r#"{"preset":"zebra_curvature","width":384,"height":384}"#)).unwrap().is_ok());
        for p in ["zebra_curvature", "lit_shelf", "silhouette_v7", "viseme_oo_v7", "commissure_spikes", "gingiva_chromaticity", "corneal_catchlight", "hairline_veil"] {
            assert!(parse("sight_stream", &j(&format!(r#"{{"action":"auto_audit","name":"s1","preset":"{p}","auto_pin":true}}"#))).unwrap().is_ok(), "preset={p}");
        }
    }
}
