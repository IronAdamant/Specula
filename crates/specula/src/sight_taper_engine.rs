//! Worker-offloaded cross-section taper evaluator for `sight_measure` (`S5-3`).
//!
//! Evaluates rigged bone chains (`chain_bones` via skin-weight isolation `>= 0.35`) and unrigged
//! polylines (`axis_segments` via local capsule isolation `r_bound_m`) on a worker thread via
//! `specula_sight::passes::taper_profile`, keeping `sight_measure.rs` lean.
//! Pure CPU/math: zero GPU calls, zero disk I/O, zero unsafe code, zero prints.

use std::collections::BTreeMap;

use specula_core::math::Vec3;
use specula_core::Json;
use specula_sight::passes::taper_profile::{
    analyze_polyline_taper, analyze_rigged_chain_taper, TaperBounds, TaperProfileReport,
};

use crate::sight_lab_engine::PosedEntityPayload;
use crate::sight_measure::extract_posed_positions_and_normals;

/// Posed skeleton metadata handed alongside [`PosedEntityPayload`] for rigged-chain taper queries.
pub(crate) struct TaperSkeletonPayload {
    pub bone_names: Vec<String>,
    pub bone_world_positions: Vec<[f32; 3]>,
    pub bone_world_tails: Vec<[f32; 3]>,
    pub parents: Vec<Option<u16>>,
}

/// Evaluates `axis_segments` (unrigged polyline taper) on a posed entity payload in world space.
pub(crate) fn evaluate_axis_taper(
    payload: &PosedEntityPayload,
    axis_segments: &[[f32; 3]],
    slices: usize,
    r_bound_m: f32,
) -> Result<Json, String> {
    let md = payload
        .built
        .model
        .lods
        .get(payload.lod)
        .or_else(|| payload.built.model.lods.first())
        .ok_or_else(|| format!("entity '{}' has no mesh LODs", payload.path))?;
    let (local_pos, _) = extract_posed_positions_and_normals(
        &payload.built,
        payload.lod,
        payload.bones.as_deref(),
        payload.morph_weights.as_deref(),
    );
    let world_pos = transform_positions(&local_pos, &payload.world_xform);
    let bounds = TaperBounds::default();
    let label = format!("{}::axis", payload.path);
    let report = analyze_polyline_taper(
        &label,
        &world_pos,
        &md.indices,
        axis_segments,
        slices,
        r_bound_m,
        &bounds,
    );
    Ok(taper_json(&payload.path, "axis_taper", &report))
}

/// Evaluates `chain_bones` (skin-weight-isolated rigged chain taper) on a posed entity payload.
pub(crate) fn evaluate_chain_taper(
    payload: &PosedEntityPayload,
    skeleton: Option<&TaperSkeletonPayload>,
    chain_bones: &[String],
    slices: usize,
    r_bound_m: f32,
) -> Result<Json, String> {
    let md = payload
        .built
        .model
        .lods
        .get(payload.lod)
        .or_else(|| payload.built.model.lods.first())
        .ok_or_else(|| format!("entity '{}' has no mesh LODs", payload.path))?;
    if md.joints.len() != md.positions.len() || md.weights.len() != md.positions.len() {
        return Err(format!("entity '{}' has no skinning weights for chain_bones taper", payload.path));
    }
    let skel = skeleton.ok_or_else(|| format!("entity '{}' has no skeleton for chain_bones taper", payload.path))?;
    let name_to_idx: BTreeMap<&str, usize> = skel.bone_names.iter().enumerate().map(|(i, n)| (n.as_str(), i)).collect();
    let mut chain_ids: Vec<u16> = Vec::with_capacity(chain_bones.len());
    let mut axis_pts: Vec<[f32; 3]> = Vec::with_capacity(chain_bones.len() + 1);
    let mut missing = Vec::new();
    for b in chain_bones {
        match name_to_idx.get(b.as_str()).copied() {
            Some(idx) if idx < skel.bone_world_positions.len() && idx <= u16::MAX as usize => {
                chain_ids.push(idx as u16);
                axis_pts.push(skel.bone_world_positions[idx]);
            }
            _ => missing.push(b.as_str()),
        }
    }
    if !missing.is_empty() {
        return Err(format!("entity '{}' missing chain bone(s): {}", payload.path, missing.join(", ")));
    }
    // Append the terminal bone's tail so the polyline extends through the distal segment (e.g. DIP -> fingertip)
    // instead of stopping at the last joint head!
    if let Some(&last_id) = chain_ids.last() {
        let last_idx = usize::from(last_id);
        if let Some(&tail) = skel.bone_world_tails.get(last_idx) {
            let head = axis_pts.last().copied().unwrap_or(tail);
            let d2 = (tail[0] - head[0]).powi(2) + (tail[1] - head[1]).powi(2) + (tail[2] - head[2]).powi(2);
            if d2 > 1e-8 {
                axis_pts.push(tail);
            }
        }
        if axis_pts.len() == 1 {
            if let Some(child_idx) = skel.parents.iter().position(|p| *p == Some(last_id)) {
                if child_idx < skel.bone_world_positions.len() {
                    axis_pts.push(skel.bone_world_positions[child_idx]);
                }
            }
        }
    }
    if axis_pts.len() < 2 {
        return Err("chain_bones requires at least 2 bones (or a bone with a child) to define a taper axis".into());
    }

    let (local_pos, _) = extract_posed_positions_and_normals(
        &payload.built,
        payload.lod,
        payload.bones.as_deref(),
        payload.morph_weights.as_deref(),
    );
    let world_pos = transform_positions(&local_pos, &payload.world_xform);
    let skin_joints: Vec<[u16; 4]> = md.joints.iter().map(|j| [u16::from(j[0]), u16::from(j[1]), u16::from(j[2]), u16::from(j[3])]).collect();
    let skin_weights: Vec<[f32; 4]> = md.weights.iter().map(|w| {
        let sum = u32::from(w[0]) + u32::from(w[1]) + u32::from(w[2]) + u32::from(w[3]);
        if sum == 0 { [0.0; 4] } else {
            let inv = 1.0 / sum as f32;
            [f32::from(w[0]) * inv, f32::from(w[1]) * inv, f32::from(w[2]) * inv, f32::from(w[3]) * inv]
        }
    }).collect();

    let is_thumb = chain_bones.iter().any(|b| b.to_ascii_lowercase().contains("thumb"));
    let mut bounds = TaperBounds::default();
    if is_thumb {
        bounds.min_taper_ratio = 1.15;
        bounds.max_taper_ratio = 1.65;
    }
    let label = format!("{}::{}", payload.path, chain_bones.join(">"));
    let report = analyze_rigged_chain_taper(
        &label,
        &world_pos,
        &md.indices,
        &skin_joints,
        &skin_weights,
        &chain_ids,
        &axis_pts,
        slices,
        r_bound_m,
        &bounds,
    );
    Ok(taper_json(&payload.path, "chain_taper", &report))
}

fn transform_positions(local: &[[f32; 3]], xform: &specula_core::math::Mat4) -> Vec<[f32; 3]> {
    local.iter().map(|&p| {
        let w = xform.transform_point(Vec3::new(p[0], p[1], p[2]));
        [w.x, w.y, w.z]
    }).collect()
}

fn taper_json(entity: &str, mode: &str, report: &TaperProfileReport) -> Json {
    Json::obj([
        ("entity", Json::from(entity)),
        ("mode", Json::from(mode)),
        ("taper", report.to_json()),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use specula_core::math::Mat4;
    use std::sync::Arc;

    fn tapered_tube_model(r0: f32, r1: f32, h: f32) -> crate::models::Built {
        let style = specula_model::Style::parse(crate::models::MINIMAL_STYLE_HINT).unwrap();
        let mut model = specula_model::build(
            r#"{"recipe":1,"name":"tube","parts":[{"name":"c","material":"matte","shape":{"op":"box","size":[0.1,0.1,0.1]}}]}"#,
            &specula_model::BuildParams::new(&style),
        ).unwrap();
        let (rings, segs) = (10usize, 12usize);
        let (mut pos, mut nrm, mut idx, mut joints, mut weights) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for ri in 0..=rings {
            let t = ri as f32 / rings as f32;
            let r = r0 + (r1 - r0) * t;
            let y = t * h;
            let j = if t < 0.5 { [0u8, 1, 0, 0] } else { [1u8, 0, 0, 0] };
            let w = [255u8, 0, 0, 0];
            for si in 0..segs {
                let a = std::f32::consts::TAU * (si as f32 / segs as f32);
                pos.push([r * a.cos(), y, r * a.sin()]);
                nrm.push([a.cos(), 0.0, a.sin()]);
                joints.push(j);
                weights.push(w);
            }
        }
        for ri in 0..rings {
            for si in 0..segs {
                let a = (ri * segs + si) as u32;
                let b = (ri * segs + (si + 1) % segs) as u32;
                let c = ((ri + 1) * segs + (si + 1) % segs) as u32;
                let d = ((ri + 1) * segs + si) as u32;
                idx.extend_from_slice(&[a, b, c, a, c, d]);
            }
        }
        let lod = &mut model.lods[0];
        lod.positions = pos;
        lod.normals = nrm;
        lod.indices = idx;
        lod.joints = joints;
        lod.weights = weights;
        crate::models::Built {
            id: 1, model, content: 0, build_ms: 0.0, style: std::path::PathBuf::new(), anims: None, anim_note: None,
            textures: Vec::new(), materials: BTreeMap::new(), warnings: Vec::new(),
        }
    }

    #[test]
    fn axis_and_chain_taper_evaluate_clean_tapering_tube() {
        let built = Arc::new(tapered_tube_model(0.014, 0.010, 0.08));
        let payload = PosedEntityPayload {
            built, lod: 0, world_xform: Mat4::IDENTITY, bones: None, morph_weights: None, path: "/hand".into(),
        };
        let axis_res = evaluate_axis_taper(&payload, &[[0.0, 0.0, 0.0], [0.0, 0.08, 0.0]], 8, 0.03).expect("axis");
        assert_eq!(axis_res.get("mode").and_then(Json::as_str), Some("axis_taper"));
        let ratio = axis_res.get("taper").and_then(|t| t.get("proximal_to_distal_taper_ratio")).and_then(Json::as_f64).unwrap();
        assert!(ratio > 1.2 && ratio < 1.5, "got ratio {ratio}");

        let skel = TaperSkeletonPayload {
            bone_names: vec!["index_1".into(), "index_2".into()],
            bone_world_positions: vec![[0.0, 0.0, 0.0], [0.0, 0.04, 0.0]],
            bone_world_tails: vec![[0.0, 0.04, 0.0], [0.0, 0.08, 0.0]],
            parents: vec![None, Some(0)],
        };
        let chain_res = evaluate_chain_taper(&payload, Some(&skel), &["index_1".into(), "index_2".into()], 8, 0.03).expect("chain");
        assert_eq!(chain_res.get("mode").and_then(Json::as_str), Some("chain_taper"));
        assert_eq!(chain_res.get("taper").and_then(|t| t.get("passed")).and_then(Json::as_bool), Some(true));
    }
}
