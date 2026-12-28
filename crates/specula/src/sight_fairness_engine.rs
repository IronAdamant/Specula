//! Worker-offloaded 3D mesh fairness, hair-card plank, multi-angle silhouette, and single-pass
//! pose-invariant 5-digit hand proportions evaluators for `sight_measure` (`S7-3`, `S7-4`).
//!
//! Reuses [`crate::sight_taper_engine::prepare_taper_context`] so `hand_proportions` poses
//! vertices ONCE for all 5 digits + palm hull + web gap. Zero GPU calls, zero disk I/O, zero
//! `unsafe`, zero prints.

use specula_asset_ir::{AssetIR, HandleKind};
use specula_core::Json;
use specula_protocol::{SessionInfo, ToolOutput};
use specula_sight::{
    audit_dihedral_fairness, audit_hair_card_planks, audit_hand_proportions,
    audit_multi_angle_silhouette_3d, DihedralFairnessConfig, HairCardPlankConfig,
    HandProportionsConfig, HandProportionsInput, MultiAngleSilhouetteConfig,
};

use crate::capture::Answer;
use crate::sight_lab_engine::PosedEntityPayload;
use crate::sight_taper_engine::{prepare_taper_context, TaperSkeletonPayload};
use crate::sight_v7_tools::{HandProportionsSpec, MeshFairnessSpec};
use crate::workers::{JobKind, Offload};
use crate::{world_error, Engine};

impl Engine {
    /// Handles `sight_measure mode="mesh_fairness"`: extracts posed model payload and offloads
    /// per-submesh 3D dihedral smoothness, optional hair-card plank audit, and optional 4-angle
    /// 3D silhouette audit onto [`Engine::offload`].
    pub(crate) fn handle_sight_mesh_fairness(&mut self, spec: MeshFairnessSpec, session: &SessionInfo, to: Answer) {
        let time_s = spec.time_s.map_or_else(|| self.time_s(), f64::from);
        let eid = match self.world.resolve(&spec.target_a) {
            Ok(id) => id,
            Err(e) => { let _ = to.reply.send(world_error(&e)); return; }
        };
        let payload = match self.extract_entity_payload(eid, spec.lod, time_s) {
            Ok(p) => p,
            Err(err) => { let _ = to.reply.send(ToolOutput::error(err)); return; }
        };
        let (reply, refused) = (to.reply.clone(), to.reply.clone());
        let sil_bytes = if spec.audit_silhouette { u64::from(spec.silhouette_size).saturating_mul(u64::from(spec.silhouette_size)).saturating_mul(4 * 4) } else { 0 };
        let mesh_bytes = payload.built.model.lods.get(payload.lod).or_else(|| payload.built.model.lods.first())
            .map_or(0u64, |m| (m.positions.len() * 64 + m.indices.len() * 8) as u64);
        let job = Offload::agent(JobKind::CaptureEncode, self.capture_owner(session), &session.id, to.call)
            .bytes(mesh_bytes.saturating_add(sil_bytes).max(65_536))
            .class(crate::schedule::Class::Render);
        let work = move |_: &crate::workers::Cancel| {
            let out = evaluate_mesh_fairness(&payload, &spec)
                .map_or_else(ToolOutput::error, |j| ToolOutput::text(j.to_string()));
            let _ = reply.send(out);
        };
        if let Err(e) = self.offload(job, work, move |_, r| {
            if let Err(f) = r { let _ = to.reply.send(f.to_output(JobKind::CaptureEncode)); }
        }) {
            refused.refuse(&e);
        }
    }

    /// Handles `sight_measure mode="hand_proportions"`: extracts posed model payload + skeleton
    /// and offloads single-pass all-5-digit proportions, palm ratio, and web-gap evaluation onto
    /// [`Engine::offload`].
    pub(crate) fn handle_sight_hand_proportions(&mut self, spec: HandProportionsSpec, session: &SessionInfo, to: Answer) {
        let time_s = spec.time_s.map_or_else(|| self.time_s(), f64::from);
        let eid = match self.world.resolve(&spec.target_a) {
            Ok(id) => id,
            Err(e) => { let _ = to.reply.send(world_error(&e)); return; }
        };
        let payload = match self.extract_entity_payload(eid, spec.lod, time_s) {
            Ok(p) => p,
            Err(err) => { let _ = to.reply.send(ToolOutput::error(err)); return; }
        };
        let skel = self.extract_taper_skeleton(eid, &payload, time_s);
        let (reply, refused) = (to.reply.clone(), to.reply.clone());
        let mesh_bytes = payload.built.model.lods.get(payload.lod).or_else(|| payload.built.model.lods.first())
            .map_or(0u64, |m| (m.positions.len() * 56 + m.indices.len() * 4) as u64);
        let job = Offload::agent(JobKind::CaptureEncode, self.capture_owner(session), &session.id, to.call)
            .bytes(mesh_bytes.max(65_536))
            .class(crate::schedule::Class::Render);
        let work = move |_: &crate::workers::Cancel| {
            let out = evaluate_hand_proportions(&payload, skel.as_ref(), &spec)
                .map_or_else(ToolOutput::error, |j| ToolOutput::text(j.to_string()));
            let _ = reply.send(out);
        };
        if let Err(e) = self.offload(job, work, move |_, r| {
            if let Err(f) = r { let _ = to.reply.send(f.to_output(JobKind::CaptureEncode)); }
        }) {
            refused.refuse(&e);
        }
    }
}

/// Pure worker-side evaluator for `sight_measure mode="mesh_fairness"`.
pub(crate) fn evaluate_mesh_fairness(payload: &PosedEntityPayload, spec: &MeshFairnessSpec) -> Result<Json, String> {
    let ctx = prepare_taper_context(payload)?;
    let skel = payload.built.anims.as_ref().map(|a| &a.skeleton);
    let ir = if payload.lod == 0 {
        AssetIR::from_specula_model(&payload.built.model, skel)
    } else if let Some(lod_mesh) = payload.built.model.lods.get(payload.lod) {
        let mut single = payload.built.model.clone();
        single.lods = vec![lod_mesh.clone()];
        AssetIR::from_specula_model(&single, skel)
    } else {
        AssetIR::from_specula_model(&payload.built.model, skel)
    }.map_err(|e| format!("AssetIR conversion failed for '{}': {e}", payload.path))?;

    let dcfg = DihedralFairnessConfig {
        mode: spec.fairness_mode,
        sharp_dihedral_deg: spec.sharp_dihedral_deg,
        normal_agree_deg: spec.normal_agree_deg,
        crease_angle_deg: spec.crease_angle_deg,
        max_p95_dihedral_deg: spec.max_p95_dihedral_deg,
        max_sharp_edge_ratio: spec.max_sharp_edge_ratio,
        submesh_filter: spec.submesh_filter.clone(),
        loop_filter: spec.loop_filter.clone(),
    };
    let dih_rep = audit_dihedral_fairness(&ir, &ctx.world_pos, Some(&ctx.world_normals), &dcfg);
    let mut failures = dih_rep.failures.clone();
    let mut passed = dih_rep.passed;

    let run_cards = spec.audit_hair_cards
        .unwrap_or_else(|| spec.loop_filter.is_none() && spec.submesh_filter.is_none());
    let hair_rep = run_cards.then(|| {
        let mut hcfg = HairCardPlankConfig {
            max_card_width_mm_limit: spec.max_card_width_mm,
            p95_card_width_mm_limit: spec.p95_card_width_mm,
            max_scalp_float_mm_limit: spec.max_scalp_float_mm,
            min_cross_section_curve_deg: spec.min_cross_section_curve_deg,
            ..Default::default()
        };
        if let Some(toks) = &spec.card_match_tokens { hcfg.card_match_tokens = toks.clone(); }
        let r = audit_hair_card_planks(&ir, &ctx.world_pos, &hcfg);
        passed &= r.passed;
        failures.extend(r.failures.iter().map(|f| format!("hair_cards: {f}")));
        r
    });

    let sil_rep = spec.audit_silhouette.then(|| {
        let (center, radius) = match (spec.focus_center, spec.focus_radius_m) {
            (Some(c), Some(r)) => (c, r),
            (opt_c, opt_r) => {
                let (auto_c, auto_r) = compute_focus_sphere(
                    &ir, &ctx.world_pos, spec.loop_filter.as_deref(), &spec.silhouette_side,
                );
                (opt_c.unwrap_or(auto_c), opt_r.unwrap_or(auto_r))
            }
        };
        let scfg = MultiAngleSilhouetteConfig {
            size: spec.silhouette_size,
            max_corner_limit_deg: spec.max_corner_limit_deg,
            loop_filter: spec.loop_filter.clone(),
            ..Default::default()
        };
        let r = audit_multi_angle_silhouette_3d(&ir, &ctx.world_pos, center, radius, &scfg);
        passed &= r.passed;
        failures.extend(r.failures.iter().map(|f| format!("silhouette: {f}")));
        r
    });

    let mut out = Json::obj([
        ("entity", Json::from(payload.path.as_str())),
        ("mode", Json::from("mesh_fairness")),
        ("passed", Json::Bool(passed)),
        ("dihedral_fairness", dih_rep.to_json()),
        ("failures", Json::arr(failures.iter().map(|s| Json::from(s.as_str())))),
    ]);
    if let Some(h) = hair_rep { out.set("hair_card_planks", h.to_json()); }
    if let Some(s) = sil_rep { out.set("multi_angle_silhouette", s.to_json()); }
    Ok(out)
}

/// Pure worker-side single-pass evaluator for `sight_measure mode="hand_proportions"`.
pub(crate) fn evaluate_hand_proportions(
    payload: &PosedEntityPayload,
    skeleton: Option<&TaperSkeletonPayload>,
    spec: &HandProportionsSpec,
) -> Result<Json, String> {
    let ctx = prepare_taper_context(payload)?;
    if ctx.skin_joints.len() != ctx.world_pos.len() || ctx.skin_weights.len() != ctx.world_pos.len() {
        return Err(format!("entity '{}' has no skinning weights for hand_proportions", payload.path));
    }
    let skel = skeleton.ok_or_else(|| format!("entity '{}' has no skeleton for hand_proportions", payload.path))?;
    if skel.bone_names.len() != skel.bone_world_positions.len() {
        return Err(format!("entity '{}' skeleton bone_names/positions length mismatch", payload.path));
    }
    let tails: &[[f32; 3]] = if skel.bone_world_tails.len() == skel.bone_names.len() {
        &skel.bone_world_tails
    } else {
        &[]
    };
    let inp = HandProportionsInput {
        label: &payload.path,
        positions: &ctx.world_pos,
        indices: ctx.indices,
        skin_joints: &ctx.skin_joints,
        skin_weights: &ctx.skin_weights,
        bone_names: &skel.bone_names,
        bone_heads: &skel.bone_world_positions,
        bone_tails: tails,
    };
    let cfg = HandProportionsConfig {
        side: spec.side.clone(),
        is_gripped: spec.is_gripped,
        slice_count: spec.slices,
        r_bound_m: spec.r_bound_m,
        min_palm_thick_ratio: spec.min_palm_thick_ratio,
        max_palm_thick_ratio: spec.max_palm_thick_ratio,
        min_middle_to_palm: spec.min_middle_to_palm,
        max_middle_to_palm: spec.max_middle_to_palm,
        max_cmc_outside_mm: spec.max_cmc_outside_mm,
        max_cmc_protrusion_ratio: spec.max_cmc_protrusion_ratio,
        min_web_gap_mm: spec.min_web_gap_mm,
        check_digit_taper: spec.check_digit_taper,
    };
    let report = audit_hand_proportions(&inp, &cfg);
    Ok(Json::obj([
        ("entity", Json::from(payload.path.as_str())),
        ("mode", Json::from("hand_proportions")),
        ("passed", Json::Bool(report.passed)),
        ("hand_proportions", report.to_json()),
    ]))
}

fn compute_focus_sphere(ir: &AssetIR, pos: &[[f32; 3]], loop_filter: Option<&str>, side: &str) -> ([f32; 3], f32) {
    let tris = ir.geometry.indices.as_chunks::<3>().0;
    let mut loop_pts = Vec::new();
    if let (Some(lf), Some(prov)) = (loop_filter, ir.provenance.as_ref()) {
        let needle = lf.strip_prefix("loop::").or_else(|| lf.strip_prefix("loop:")).unwrap_or(lf).to_ascii_lowercase();
        for e in &prov.entries {
            let HandleKind::DrivenBy(s) = &e.handle else { continue };
            if !s.strip_prefix("loop::").is_some_and(|n| n.to_ascii_lowercase() == needle) { continue; }
            for &(s0, e0) in &e.triangle_ranges {
                let lo = (s0 as usize).min(tris.len());
                let hi = (e0 as usize).clamp(lo, tris.len());
                for tri in &tris[lo..hi] {
                    for &vi in tri {
                        if let Some(&p) = pos.get(vi as usize).filter(|p| p.iter().all(|c| c.is_finite())) {
                            loop_pts.push(p);
                        }
                    }
                }
            }
        }
    }
    let mid_x = if loop_pts.is_empty() {
        0.0
    } else {
        let (mut lo_x, mut hi_x) = (f32::INFINITY, f32::NEG_INFINITY);
        for p in &loop_pts { lo_x = lo_x.min(p[0]); hi_x = hi_x.max(p[0]); }
        0.5 * (lo_x + hi_x)
    };
    let mut pts: Vec<[f32; 3]> = loop_pts.into_iter().filter(|p| match side {
        "l" => p[0] > mid_x + 0.005,
        "r" => p[0] < mid_x - 0.005,
        _ => true,
    }).collect();
    if pts.is_empty() {
        pts.extend(pos.iter().copied().filter(|p| p.iter().all(|c| c.is_finite())));
    }
    if pts.is_empty() { return ([0.0; 3], 0.1); }
    let (mut lo, mut hi) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
    for &p in &pts {
        for k in 0..3 { lo[k] = lo[k].min(p[k]); hi[k] = hi[k].max(p[k]); }
    }
    let ctr = [0.5 * (lo[0] + hi[0]), 0.5 * (lo[1] + hi[1]), 0.5 * (lo[2] + hi[2])];
    let rad = (0..3).map(|k| 0.5 * (hi[k] - lo[k])).fold(0.0f32, |a, b| a + b * b).sqrt().max(0.025);
    (ctr, rad)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::EntityKey;
    use specula_core::math::Mat4;
    use std::collections::BTreeMap;
    use std::sync::Arc;

    #[test]
    fn mesh_fairness_evaluates_clean_sphere_model() {
        let style = specula_model::Style::parse(crate::models::MINIMAL_STYLE_HINT).unwrap();
        let model = specula_model::build(
            r#"{"recipe":1,"name":"orb","parts":[{"name":"body","material":"matte","shape":{"op":"sphere","radius":0.2,"subdivisions":3}}]}"#,
            &specula_model::BuildParams::new(&style),
        ).unwrap();
        let built = Arc::new(crate::models::Built {
            id: 1, model, content: 0, build_ms: 0.0, style: std::path::PathBuf::new(), anims: None,
            anim_note: None, textures: Vec::new(), materials: BTreeMap::new(), warnings: Vec::new(),
        });
        let payload = PosedEntityPayload {
            built, lod: 0, world_xform: Mat4::IDENTITY, bones: None, morph_weights: None, path: "/orb".into(),
        };
        let spec = MeshFairnessSpec {
            target_a: EntityKey::Path("/orb".into()), fairness_mode: specula_sight::FairnessMode::Organic,
            sharp_dihedral_deg: 26.0, normal_agree_deg: 15.0, crease_angle_deg: 30.0, max_p95_dihedral_deg: 24.0,
            max_sharp_edge_ratio: 0.04, submesh_filter: None, loop_filter: None, audit_hair_cards: Some(false),
            card_match_tokens: None, max_card_width_mm: 12.0, p95_card_width_mm: 10.5, max_scalp_float_mm: 6.0,
            min_cross_section_curve_deg: None, audit_silhouette: true, silhouette_side: "both".into(),
            focus_center: None, focus_radius_m: None, silhouette_size: 128, max_corner_limit_deg: 24.0,
            lod: 0, time_s: None,
        };
        let res = evaluate_mesh_fairness(&payload, &spec).expect("fairness");
        assert_eq!(res.get("passed").and_then(Json::as_bool), Some(true), "res={res}");
        assert!(res.get("multi_angle_silhouette").and_then(|s| s.get("passed")).and_then(Json::as_bool) == Some(true));
    }

    #[test]
    fn compute_focus_sphere_splits_translated_bilateral_loop_around_loop_mid_x() {
        let style = specula_model::Style::parse(crate::models::MINIMAL_STYLE_HINT).unwrap();
        let model = specula_model::build(
            r#"{"recipe":1,"name":"orb","parts":[{"name":"body","material":"matte","shape":{"op":"box","size":[0.1,0.1,0.1]}}]}"#,
            &specula_model::BuildParams::new(&style),
        ).unwrap();
        let mut ir = AssetIR::from_specula_model(&model, None).unwrap();
        ir.geometry.indices = vec![0, 1, 2, 3, 4, 5];
        let pos = vec![
            [3.08, 1.66, 0.0], [3.12, 1.66, 0.0], [3.10, 1.70, 0.0],
            [2.88, 1.66, 0.0], [2.92, 1.66, 0.0], [2.90, 1.70, 0.0],
        ];
        ir.provenance = Some(specula_asset_ir::ProvenanceTableIR {
            entries: vec![specula_asset_ir::ProvenanceEntry {
                handle: HandleKind::DrivenBy("loop::face.ear".into()),
                triangle_ranges: vec![(0, 2)], vertex_ranges: vec![(0, 6)],
                triangle_count: 2, vertex_count: 6,
            }],
        });
        let (cl, rl) = compute_focus_sphere(&ir, &pos, Some("face.ear"), "l");
        let (cr, rr) = compute_focus_sphere(&ir, &pos, Some("face.ear"), "r");
        let (cb, _) = compute_focus_sphere(&ir, &pos, Some("face.ear"), "both");
        assert!((cl[0] - 3.10).abs() < 1e-4 && rl < 0.05, "left ear sphere wrong: ctr={cl:?} r={rl}");
        assert!((cr[0] - 2.90).abs() < 1e-4 && rr < 0.05, "right ear sphere wrong: ctr={cr:?} r={rr}");
        assert!((cb[0] - 3.00).abs() < 1e-4, "both ears center wrong: ctr={cb:?}");
    }
}
