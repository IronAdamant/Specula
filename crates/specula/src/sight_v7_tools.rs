//! Bounded argument parsers for Sight v7 `sight_measure` modes (`mesh_fairness`,
//! `hand_proportions`).
//!
//! Accepts both Sight Next nested `"opts": { ... }` payloads (merged by `sight_lab_tools::parse`)
//! and legacy flat top-level keys seamlessly. Pure parsing/validation: zero GPU, zero disk, zero
//! unsafe, zero prints, zero role strings.

use specula_core::Json;
use specula_sight::FairnessMode;

use crate::sight_compact::{parse_output_opts, SightOutputOpts};
use crate::sight_lab_tools::{MeasureMode, MeasureSpec};
use crate::tools::{bool_arg, check_keys, int_arg, key_value, num_in, string_arg, vec3_arg};
use crate::world::EntityKey;

const MAX_FILTER_ITEMS: usize = 16;
const MAX_TOKEN_CHARS: usize = 128;
const OUTPUT_KEYS: &[&str] = &["response_mode", "include_image"];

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
    pub exempt_crease_loops: Vec<String>,
    pub audit_hair_cards: Option<bool>,
    pub volumetric_hair: bool,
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
    pub output: SightOutputOpts,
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
    pub output: SightOutputOpts,
}

/// Dispatches Sight v7 `sight_measure` modes (`mesh_fairness`, `hand_proportions`) BEFORE
/// [`crate::sight_v6_tools::parse_measure_v6`].
pub(crate) fn parse_measure_v7(args: &Json) -> Option<Result<MeasureSpec, String>> {
    let mode_s = args.get("mode").filter(|v| !v.is_null())?.as_str()?;
    Some(match mode_s {
        "mesh_fairness" => parse_mesh_fairness(args).map(|mf| MeasureSpec {
            target_a: mf.target_a.clone(), lod: mf.lod, time_s: mf.time_s, output: mf.output,
            mode: MeasureMode::MeshFairness(Box::new(mf)),
        }),
        "hand_proportions" => parse_hand_proportions(args).map(|hp| MeasureSpec {
            target_a: hp.target_a.clone(), lod: hp.lod, time_s: hp.time_s, output: hp.output,
            mode: MeasureMode::HandProportions(Box::new(hp)),
        }),
        _ => return None,
    })
}

/// Parses and bounds `sight_measure mode="mesh_fairness"` arguments.
pub(crate) fn parse_mesh_fairness(args: &Json) -> Result<MeshFairnessSpec, String> {
    check_keys(args, "sight_measure mesh_fairness", &[OUTPUT_KEYS, &[
        "mode", "target_a", "fairness_mode", "sharp_dihedral_deg", "normal_agree_deg",
        "crease_angle_deg", "max_p95_dihedral_deg", "max_sharp_edge_ratio", "submesh_filter",
        "loop_filter", "exempt_crease_loops", "audit_hair_cards", "volumetric_hair", "card_match_tokens", "max_card_width_mm",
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
        exempt_crease_loops: parse_string_list(args, "exempt_crease_loops")?.unwrap_or_default(),
        audit_hair_cards: bool_arg(args, "audit_hair_cards")?,
        volumetric_hair: bool_arg(args, "volumetric_hair")?.unwrap_or(false),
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
        output: parse_output_opts(args)?,
    })
}

/// Parses and bounds `sight_measure mode="hand_proportions"` arguments.
pub(crate) fn parse_hand_proportions(args: &Json) -> Result<HandProportionsSpec, String> {
    check_keys(args, "sight_measure hand_proportions", &[OUTPUT_KEYS, &[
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
        output: parse_output_opts(args)?,
    })
}

pub(crate) fn parse_string_list(args: &Json, key: &str) -> Result<Option<Vec<String>>, String> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sight_lab_tools::{definitions, parse, SightLabCall};

    fn j(s: &str) -> Json { Json::parse(s).unwrap() }

    #[test]
    fn parses_mesh_fairness_and_hand_proportions_legacy_and_opts_bounds() {
        assert_eq!(definitions().len(), 9, "Sight Next must keep 9 sight_lab MCP tools");
        let ok_mf = parse("sight_measure", &j(r#"{"mode":"mesh_fairness","target_a":"/hero","opts":{"fairness_mode":"organic","loop_filter":"face.ear","exempt_crease_loops":["body.ear_concha_rim"],"audit_hair_cards":true,"volumetric_hair":true,"card_match_tokens":["__pilus_cards_hair"],"audit_silhouette":true,"silhouette_side":"l","max_card_width_mm":12.0,"p95_card_width_mm":10.5}}"#)).unwrap().unwrap();
        let SightLabCall::Measure(m) = ok_mf else { panic!("expected measure") };
        let MeasureMode::MeshFairness(mf) = m.mode else { panic!("expected mesh_fairness") };
        assert_eq!((mf.fairness_mode, mf.loop_filter.as_deref(), mf.audit_silhouette, mf.volumetric_hair, mf.exempt_crease_loops.len()), (FairnessMode::Organic, Some("face.ear"), true, true, 1));

        let ok_hp = parse("sight_measure", &j(r#"{"mode":"hand_proportions","target_a":"/hero","side":"r","is_gripped":true,"slices":12,"r_bound_m":0.022}"#)).unwrap().unwrap();
        let SightLabCall::Measure(mh) = ok_hp else { panic!("expected measure") };
        let MeasureMode::HandProportions(hp) = mh.mode else { panic!("expected hand_proportions") };
        assert_eq!((hp.side.as_str(), hp.is_gripped, hp.slices), ("r", true, 12));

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
