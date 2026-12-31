//! Engine-thread handlers for Sight v4/v5 3D calipers & taper (`sight_measure`), offline/posed
//! asset-IR diagnostics (`sight_seam_cone`, `sight_contour`, `sight_lod_diff`), and collaborative
//! multi-stream inspection (`sight_stream`, including `action="auto_audit"`).
//!
//! Zero `fs::*`, zero `png::encode`, zero `book().write`, zero `read_rgba8`, zero `thread::spawn`,
//! zero prints, and zero role string literals. Heavy CPU computation and PNG writes run on
//! workers via [`Engine::offload`] / [`Engine::offload_capture_made`]; multi-pass GPU captures run
//! asynchronously via [`crate::sight_lab_job::SightLabJob`].

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Instant;

use specula_asset_ir::AssetIR;
use specula_core::math::{project_to_screen, Mat4, Vec3};
use specula_core::Json;
use specula_protocol::{SessionInfo, ToolOutput};
use specula_sight::{audit_contour_mode, audit_lod_chain, render_seam_cone_sheet, SeamConeOptions};

use crate::authority::{path_in_world_scopes, trusted, Authority, WriterAuthority};
use crate::capture::Answer;
use crate::journal::Writer;
use crate::sight::Camera;
use crate::sight_aov::compose_aov_strip;
use crate::sight_ascii::{render_id_grid, render_scalar_max_pool, DEFAULT_GRID, HIRES_GRID};
use crate::sight_compact::{shape_sight_output, ResolvedSightOutput, SightOutputOpts};
use crate::sight_lab_engine::aov_channel_form;
use crate::sight_lab_job::SightLabJob;
use crate::sight_lab_tools::{ContourSpec, LodDiffSpec, MeasureMode, MeasureSpec, MeasureTargetB, SeamConeSpec, StreamCall};
use crate::sight_measure::{extract_posed_mesh, measure_mesh_to_heightfield, measure_meshes};
use crate::sight_probe::{unproject_reversed_z, DrawProvenance};
use crate::sight_stream::{draw_provenances_bytes, PinProvenance, StreamPin, StreamSnapshot, StreamVerdict, MAX_STREAM_BYTES};
use crate::sight_taper_engine::{evaluate_axis_taper, evaluate_chain_taper, TaperSkeletonPayload};
use crate::sight_vulkan_gate::{run_stream_auto_audit, AutoAuditRequest, MAX_AUTO_PINS};
use crate::sight_zebra_aov::{collect_exempt_crease_payloads, rasterize_exempt_crease_mask};
use crate::steps::Step;
use crate::workers::{JobKind, Offload};
use crate::{world_error, Engine};

impl Engine {
    pub(crate) fn handle_sight_measure(&mut self, spec: MeasureSpec, session: &SessionInfo, to: Answer) {
        match spec.mode {
            MeasureMode::ContactGraph(cg) => return self.handle_sight_contact_graph(*cg, session, to),
            MeasureMode::SpecCheck(sc) => return self.handle_sight_spec_check(*sc, session, to),
            MeasureMode::MeshFairness(mf) => return self.handle_sight_mesh_fairness(*mf, session, to),
            MeasureMode::HandProportions(hp) => return self.handle_sight_hand_proportions(*hp, session, to),
            MeasureMode::ModelFit(mf) => return self.handle_sight_model_fit(*mf, session, to),
            _ => {}
        }
        let resolved = self.resolve_sight_output(spec.output, session);
        let time_s = spec.time_s.map_or_else(|| self.time_s(), f64::from);
        let id_a = match self.world.resolve(&spec.target_a) { Ok(id) => id, Err(e) => { let _ = to.reply.send(world_error(&e)); return; } };
        let mesh_a = match self.extract_entity_payload(id_a, spec.lod, time_s) { Ok(p) => p, Err(e) => { let _ = to.reply.send(ToolOutput::error(e)); return; } };
        let (reply, refused) = (to.reply.clone(), to.reply.clone());
        let job = Offload::agent(JobKind::CaptureEncode, self.capture_owner(session), &session.id, to.call).class(crate::schedule::Class::Render);
        match spec.mode {
            MeasureMode::BetweenTargets { target_b: MeasureTargetB::Terrain } => {
                let scopes = &session.auth.world_scopes;
                let found = {
                    let lib = self.library.lock();
                    self.world.entities().find_map(|e| { let p = self.world.path_of(e.id); path_in_world_scopes(scopes, &p).then(|| crate::terrain::terrain_of(e, &lib).map(|(_, t, m)| (p, t, m))).flatten() })
                };
                let Some((t_path, terrain, t_mat)) = found else { let _ = to.reply.send(ToolOutput::error("no heightfield terrain entity exists in the world")); return; };
                let t_inv = t_mat.inverse().unwrap_or(Mat4::IDENTITY);
                let work = move |_: &crate::workers::Cancel| {
                    let mm = extract_posed_mesh(&mesh_a.built, mesh_a.lod, mesh_a.world_xform, mesh_a.bones.as_deref(), mesh_a.morph_weights.as_deref(), mesh_a.path);
                    let rep = measure_mesh_to_heightfield(&mm, &t_path, |wx, wz| { let lp = t_inv.transform_point(Vec3::new(wx, 0.0, wz)); Some(t_mat.transform_point(Vec3::new(lp.x, terrain.height_at(lp.x, lp.z)?, lp.z)).y) });
                    let _ = reply.send(shape_sight_output("sight_measure", rep.to_json(), None, None, resolved));
                };
                if let Err(e) = self.offload(job, work, move |_, r| { if let Err(f) = r { let _ = to.reply.send(f.to_output(JobKind::CaptureEncode)); } }) { refused.refuse(&e); }
            }
            MeasureMode::BetweenTargets { target_b: MeasureTargetB::Entity(key_b) } => {
                let id_b = match self.world.resolve(&key_b) { Ok(id) => id, Err(e) => { let _ = to.reply.send(world_error(&e)); return; } };
                let mesh_b = match self.extract_entity_payload(id_b, spec.lod, time_s) { Ok(p) => p, Err(e) => { let _ = to.reply.send(ToolOutput::error(e)); return; } };
                let work = move |_: &crate::workers::Cancel| {
                    let ma = extract_posed_mesh(&mesh_a.built, mesh_a.lod, mesh_a.world_xform, mesh_a.bones.as_deref(), mesh_a.morph_weights.as_deref(), mesh_a.path);
                    let mb = extract_posed_mesh(&mesh_b.built, mesh_b.lod, mesh_b.world_xform, mesh_b.bones.as_deref(), mesh_b.morph_weights.as_deref(), mesh_b.path);
                    let _ = reply.send(shape_sight_output("sight_measure", measure_meshes(&ma, &mb).to_json(), None, None, resolved));
                };
                if let Err(e) = self.offload(job, work, move |_, r| { if let Err(f) = r { let _ = to.reply.send(f.to_output(JobKind::CaptureEncode)); } }) { refused.refuse(&e); }
            }
            MeasureMode::AxisTaper { axis_segments, slices, r_bound_m } => {
                let work = move |_: &crate::workers::Cancel| {
                    let out = evaluate_axis_taper(&mesh_a, &axis_segments, slices, r_bound_m)
                        .map_or_else(ToolOutput::error, |j| shape_sight_output("sight_measure", j, None, None, resolved));
                    let _ = reply.send(out);
                };
                if let Err(e) = self.offload(job, work, move |_, r| { if let Err(f) = r { let _ = to.reply.send(f.to_output(JobKind::CaptureEncode)); } }) { refused.refuse(&e); }
            }
            MeasureMode::ChainTaper { chain_bones, slices, r_bound_m } => {
                let skel_payload = self.extract_taper_skeleton(id_a, &mesh_a, time_s);
                let work = move |_: &crate::workers::Cancel| {
                    let out = evaluate_chain_taper(&mesh_a, skel_payload.as_ref(), &chain_bones, slices, r_bound_m)
                        .map_or_else(ToolOutput::error, |j| shape_sight_output("sight_measure", j, None, None, resolved));
                    let _ = reply.send(out);
                };
                if let Err(e) = self.offload(job, work, move |_, r| { if let Err(f) = r { let _ = to.reply.send(f.to_output(JobKind::CaptureEncode)); } }) { refused.refuse(&e); }
            }
            MeasureMode::ContactGraph(_) | MeasureMode::SpecCheck(_) | MeasureMode::MeshFairness(_) | MeasureMode::HandProportions(_) | MeasureMode::ModelFit(_) => unreachable!("handled above"),
        }
    }

    pub(crate) fn extract_taper_skeleton(&self, eid: u64, payload: &crate::sight_lab_engine::PosedEntityPayload, time_s: f64) -> Option<TaperSkeletonPayload> {
        let skel = payload.built.anims.as_ref().map(|a| a.skeleton.clone())
            .or_else(|| payload.built.model.rig.as_ref().and_then(|r| specula_anim::Skeleton::from_rig(r).ok()))?;
        let xform_pt = |p: [f32; 3], skin: Option<&[f32; 16]>| -> [f32; 3] {
            let lp = skin.map_or(p, |m| [m[0] * p[0] + m[4] * p[1] + m[8] * p[2] + m[12], m[1] * p[0] + m[5] * p[1] + m[9] * p[2] + m[13], m[2] * p[0] + m[6] * p[1] + m[10] * p[2] + m[14]]);
            let w = payload.world_xform.transform_point(Vec3::new(lp[0], lp[1], lp[2]));
            [w.x, w.y, w.z]
        };
        let bone_world_tails: Vec<[f32; 3]> = skel.tails.iter().enumerate().map(|(i, &t)| xform_pt(t, payload.bones.as_deref().and_then(|b| b.get(i)))).collect();
        if let Some(posed) = self.world.get(eid).and_then(|e| self.models.bone_positions(e, time_s)) {
            let (names, pts): (Vec<String>, Vec<[f32; 3]>) = posed.into_iter().map(|(n, p)| (n, [p.x, p.y, p.z])).unzip();
            if names.len() == bone_world_tails.len() && names.len() == skel.parents.len() {
                return Some(TaperSkeletonPayload { bone_names: names, bone_world_positions: pts, bone_world_tails, parents: skel.parents });
            }
        }
        let pts = skel.heads.iter().enumerate().map(|(i, &h)| xform_pt(h, payload.bones.as_deref().and_then(|b| b.get(i)))).collect();
        Some(TaperSkeletonPayload { bone_names: skel.names, bone_world_positions: pts, bone_world_tails, parents: skel.parents })
    }

    pub(crate) fn handle_sight_seam_cone(&mut self, spec: SeamConeSpec, session: &SessionInfo, to: Answer) {
        let resolved = self.resolve_sight_output(spec.output, session);
        let time_s = spec.time_s.map_or_else(|| self.time_s(), f64::from);
        let eid = match self.world.resolve(&spec.key) { Ok(id) => id, Err(e) => { let _ = to.reply.send(world_error(&e)); return; } };
        let payload = match self.extract_entity_payload(eid, 0, time_s) { Ok(p) => p, Err(e) => { let _ = to.reply.send(ToolOutput::error(e)); return; } };
        let png_path = self.next_capture_path();
        self.offload_capture_made(
            session, to, u64::from(spec.tile_size) * u64::from(spec.tile_size) * 36,
            move || match AssetIR::from_specula_model(&payload.built.model, payload.built.anims.as_ref().map(|a| &a.skeleton)) {
                Ok(ir) => {
                    let posed = extract_posed_mesh(&payload.built, 0, Mat4::IDENTITY, payload.bones.as_deref(), payload.morph_weights.as_deref(), payload.path.clone());
                    let pos = if posed.positions.len() == ir.geometry.positions.len() { posed.positions } else { ir.geometry.positions.clone() };
                    let opts = SeamConeOptions { tile_size: spec.tile_size, min_px_per_mm: spec.min_px_per_mm, zone_box: spec.zone_box, seam_normal: spec.seam_normal, seam_tangent: spec.seam_tangent, title: payload.path.clone(), ..Default::default() };
                    let (c, rep) = render_seam_cone_sheet(&ir, &pos, &spec.expectation, &opts);
                    ((c.width, c.height, c.rgba), Ok((payload.path, rep.to_json())))
                }
                Err(err) => ((1, 1, vec![0, 0, 0, 255]), Err(format!("AssetIR conversion failed: {err}"))),
            },
            png_path, "sight_seam_cone",
            move |res, png_bytes, saved, warnings| res.map_or_else(ToolOutput::error, |(entity, report)| image_report_output("sight_seam_cone", "seam_cone", &entity, report, png_bytes, saved, warnings, resolved)),
        );
    }

    pub(crate) fn handle_sight_contour(&mut self, spec: ContourSpec, session: &SessionInfo, to: Answer) {
        let (resolved, time_s) = (self.resolve_sight_output(spec.output, session), spec.time_s.map_or_else(|| self.time_s(), f64::from));
        let eid = match self.world.resolve(&spec.key) { Ok(id) => id, Err(e) => { let _ = to.reply.send(world_error(&e)); return; } };
        let payload = match self.extract_entity_payload(eid, 0, time_s) { Ok(p) => p, Err(e) => { let _ = to.reply.send(ToolOutput::error(e)); return; } };
        let png_path = self.next_capture_path();
        self.offload_capture_made(
            session, to, u64::from(spec.size) * u64::from(spec.size) * 4,
            move || match AssetIR::from_specula_model(&payload.built.model, payload.built.anims.as_ref().map(|a| &a.skeleton)) {
                Ok(ir) => {
                    let posed = extract_posed_mesh(&payload.built, 0, Mat4::IDENTITY, payload.bones.as_deref(), payload.morph_weights.as_deref(), payload.path.clone());
                    let pos = if posed.positions.len() == ir.geometry.positions.len() { posed.positions } else { ir.geometry.positions.clone() };
                    let (c, rep) = audit_contour_mode(&ir, &pos, spec.mode, spec.size);
                    ((c.width, c.height, c.rgba), Ok((payload.path, rep.to_json())))
                }
                Err(err) => ((1, 1, vec![0, 0, 0, 255]), Err(format!("AssetIR conversion failed: {err}"))),
            },
            png_path, "sight_contour",
            move |res, png_bytes, saved, warnings| res.map_or_else(ToolOutput::error, |(entity, report)| image_report_output("sight_contour", "contour", &entity, report, png_bytes, saved, warnings, resolved)),
        );
    }

    pub(crate) fn handle_sight_lod_diff(&mut self, spec: LodDiffSpec, session: &SessionInfo, to: Answer) {
        let resolved = self.resolve_sight_output(spec.output, session);
        let eid = match self.world.resolve(&spec.key) { Ok(id) => id, Err(e) => { let _ = to.reply.send(world_error(&e)); return; } };
        let payload = match self.extract_entity_payload(eid, 0, self.time_s()) { Ok(p) => p, Err(e) => { let _ = to.reply.send(ToolOutput::error(e)); return; } };
        let png_path = self.next_capture_path();
        self.offload_capture_made(
            session, to, u64::from(spec.size) * u64::from(spec.size) * 4,
            move || {
                let (skel, mut irs) = (payload.built.anims.as_ref().map(|a| &a.skeleton), Vec::new());
                for (idx, lod_mesh) in payload.built.model.lods.iter().enumerate() {
                    let mut single = payload.built.model.clone();
                    single.lods = vec![lod_mesh.clone()];
                    match AssetIR::from_specula_model(&single, skel) {
                        Ok(ir) => irs.push((format!("LOD{idx}"), ir)),
                        Err(err) => return ((1, 1, vec![0, 0, 0, 255]), Err(format!("LOD{idx} AssetIR failed: {err}"))),
                    }
                }
                let refs: Vec<(&str, &AssetIR)> = irs.iter().map(|(l, a)| (l.as_str(), a)).collect();
                let (c, rep) = audit_lod_chain(&refs, spec.size);
                ((c.width, c.height, c.rgba), Ok((payload.path, rep.to_json())))
            },
            png_path, "sight_lod_diff",
            move |res, png_bytes, saved, warnings| res.map_or_else(ToolOutput::error, |(entity, report)| image_report_output("sight_lod_diff", "lod_diff", &entity, report, png_bytes, saved, warnings, resolved)),
        );
    }

    pub(crate) fn handle_sight_stream(&mut self, call_op: StreamCall, output: SightOutputOpts, session: &SessionInfo, to: Answer, deadline: Instant) {
        let resolved = self.resolve_sight_output(output, session);
        let (by, key) = (self.swarm.agent_name(session), self.swarm.key(session));
        let caller_auth = trusted(&self.swarm, &session.id);
        let auth = WriterAuthority::of_writer(&self.swarm, Writer::new(&by, Some(&key)));
        let scopes = &session.auth.world_scopes;
        match call_op {
            StreamCall::List => {
                let out = Json::obj([("streams", Json::Arr(self.sight_streams.list_for(&key, &by, caller_auth, scopes))), ("total_bytes", Json::from(self.sight_streams.total_bytes()))]);
                let _ = to.reply.send(ToolOutput::text(out.to_string()));
            }
            StreamCall::Close { name } => {
                match self.sight_streams.close_for(&name, &key, caller_auth, scopes) {
                    Ok(closed) => { let _ = to.reply.send(ToolOutput::text(Json::obj([("name", Json::from(name.as_str())), ("closed", Json::Bool(closed))]).to_string())); }
                    Err(code) => { let _ = to.reply.send(stream_err(code, &name)); }
                }
            }
            StreamCall::Diff(spec) => self.handle_sight_stream_diff(*spec, session, to),
            StreamCall::Bundle { name } => self.handle_sight_stream_bundle(name, resolved, session, to),
            StreamCall::Consensus { name, quorum } => self.handle_sight_stream_consensus(name, quorum, resolved, session, to),
            StreamCall::Pin { name, pixel_uv, world_pos, provenance_handle, defect_class, note } => {
                let resolved_pos = match world_pos {
                    Some(p) => p,
                    None => match self.sight_streams.peek_for(&name, &key, &by, caller_auth, scopes) {
                        Ok(s) => {
                            let (w, h) = (s.snapshot.width, s.snapshot.height);
                            let (px, py) = (((pixel_uv[0] * w as f32) as u32).min(w.saturating_sub(1)), ((pixel_uv[1] * h as f32) as u32).min(h.saturating_sub(1)));
                            let idx = (py * w + px) as usize;
                            if s.snapshot.draw_ids.get(idx).copied().unwrap_or(0) != 0 {
                                let depth = s.snapshot.depth.get(idx).copied().unwrap_or(0.0);
                                let inv_vp = s.snapshot.camera.view_proj(w, h).inverse().unwrap_or(Mat4::IDENTITY);
                                unproject_reversed_z(px, py, w, h, depth, &inv_vp).map_or([0.0; 3], |p| [p.x, p.y, p.z])
                            } else { [0.0; 3] }
                        }
                        Err(code) => { let _ = to.reply.send(stream_err(code, &name)); return; }
                    },
                };
                let pin = StreamPin { pin_id: 0, snapshot_seq: 0, by: by.clone(), by_authority: auth, provenance: PinProvenance::AgentReported, pixel_uv, world_pos: resolved_pos, provenance_handle, defect_class, note };
                match self.sight_streams.add_pin_for(&name, pin, &key, &by, caller_auth, scopes) {
                    Ok(pid) => { let _ = to.reply.send(ToolOutput::text(self.sight_streams.peek_for(&name, &key, &by, caller_auth, scopes).ok().and_then(|s| s.pin(pid)).map(StreamPin::to_json).unwrap_or(Json::Null).to_string())); }
                    Err(code) => { let _ = to.reply.send(stream_err(code, &name)); }
                }
            }
            StreamCall::Verdict { name, pin_id, decision, agent_reported, note, evidence_ref } => {
                let verdict = StreamVerdict { verdict_id: 0, pin_id, snapshot_seq: 0, by: by.clone(), by_authority: auth, decision, agent_reported, note, evidence_ref };
                match self.sight_streams.add_verdict_for(&name, verdict, &key, &by, caller_auth, scopes) {
                    Ok(vid) => { let _ = to.reply.send(ToolOutput::text(self.sight_streams.peek_for(&name, &key, &by, caller_auth, scopes).ok().and_then(|s| s.verdicts.iter().find(|v| v.verdict_id == vid)).map(StreamVerdict::to_json).unwrap_or(Json::Null).to_string())); }
                    Err(code) => { let _ = to.reply.send(stream_err(code, &name)); }
                }
            }
            StreamCall::AutoAudit { name, preset, roi, forbidden_angle_band_deg, auto_pin, exempt_crease_loops, require_coherent_cluster } => {
                let snap = match self.sight_streams.get_for(&name, &key, &by, caller_auth, scopes) {
                    Ok(s) => s.snapshot.clone(),
                    Err(code) => { let _ = to.reply.send(stream_err(code, &name)); return; }
                };
                if let Some([x, y, rw, rh]) = roi {
                    if x.saturating_add(rw) > snap.width || y.saturating_add(rh) > snap.height {
                        let err = Json::obj([("error", Json::from("roi_out_of_bounds")), ("stream", Json::from(crate::bounds::echo(&name))), ("roi", Json::arr([x, y, rw, rh].map(Json::from))), ("width", Json::from(snap.width)), ("height", Json::from(snap.height)), ("message", Json::from(format!("roi [{x}, {y}, {rw}, {rh}] exceeds stream bounds {}x{}", snap.width, snap.height)))]);
                        let _ = to.reply.send(ToolOutput::error(err.to_string()));
                        return;
                    }
                }
                let audited_seq = snap.seq;
                let snap_time = snap.numbers.get("time_s").and_then(Json::as_f64).unwrap_or_else(|| self.time_s());
                let exempt_payloads = collect_exempt_crease_payloads(self, &snap.draw_provenances, None, snap_time, &exempt_crease_loops);
                let mut req = AutoAuditRequest { preset, roi, forbidden_angle_band_deg, auto_pin, exempt_mask: None, require_coherent_cluster };
                let (refused, reply) = (to.reply.clone(), to.reply);
                let job = Offload::agent(JobKind::CaptureEncode, self.capture_owner(session), &session.id, to.call).class(crate::schedule::Class::Render);
                let scopes_owned = scopes.clone();
                let work = move |_: &crate::workers::Cancel| {
                    if !exempt_payloads.is_empty() {
                        let dil = if req.preset == "lit_shelf" { 4 } else { 3 };
                        req.exempt_mask = rasterize_exempt_crease_mask(&exempt_payloads, &snap.draw_provenances, &snap.camera, snap.width, snap.height, &snap.depth, &snap.draw_ids, &exempt_crease_loops, dil);
                    }
                    run_stream_auto_audit(&snap, &req)
                };
                let then = move |engine: &mut Engine, res: Result<crate::sight_vulkan_gate::AutoAuditResult, crate::workers::Failed>| {
                    let res = match res {
                        Ok(r) => r,
                        Err(f) => { let _ = reply.send(f.to_output(JobKind::CaptureEncode)); return; }
                    };
                    if let Some(ch) = res.missing_channel {
                        let err = Json::obj([("error", Json::from("missing_channel")), ("stream", Json::from(crate::bounds::echo(&name))), ("preset", Json::from(res.preset.as_str())), ("channel", Json::from(ch.as_str())), ("message", Json::from(format!("stream '{}' lacks required channel '{ch}' for preset '{}'; reopen with channels including '{ch}'", crate::bounds::echo(&name), res.preset)))]);
                        let _ = reply.send(ToolOutput::error(err.to_string()));
                        return;
                    }
                    let mut defect_classes: Vec<String> = Vec::new();
                    for cand in &res.candidate_pins {
                        if !defect_classes.contains(&cand.defect_class) { defect_classes.push(cand.defect_class.clone()); }
                    }
                    let audit_id = engine.sight_streams.record_audit_for(
                        &name, audited_seq, res.preset.clone(), res.passed, res.metrics.clone(),
                        res.failures.clone(), defect_classes, &key, &by, caller_auth, &scopes_owned,
                    ).ok();
                    let (mut added_pins, mut pins_skipped) = (Vec::new(), None::<&'static str>);
                    if auto_pin && !res.candidate_pins.is_empty() {
                        match engine.sight_streams.peek_for(&name, &key, &by, caller_auth, &scopes_owned) {
                            Ok(s) if s.snapshot.seq == audited_seq => {
                                for cand in res.candidate_pins.into_iter().take(MAX_AUTO_PINS) {
                                    let pin = StreamPin { pin_id: 0, snapshot_seq: audited_seq, by: by.clone(), by_authority: auth, provenance: PinProvenance::EngineMeasured, pixel_uv: cand.pixel_uv, world_pos: cand.world_pos, provenance_handle: cand.provenance_handle, defect_class: cand.defect_class, note: cand.note };
                                    match engine.sight_streams.add_pin_for(&name, pin, &key, &by, caller_auth, &scopes_owned) {
                                        Ok(pid) => if let Some(pj) = engine.sight_streams.peek_for(&name, &key, &by, caller_auth, &scopes_owned).ok().and_then(|st| st.pin(pid)).map(StreamPin::to_json) { added_pins.push(pj); },
                                        Err(code) => { pins_skipped = Some(code); break; }
                                    }
                                }
                            }
                            Ok(_) => pins_skipped = Some("snapshot_seq_changed"),
                            Err(code) => pins_skipped = Some(code),
                        }
                    }
                    let mut out = Json::obj([("stream", Json::from(name.as_str())), ("seq", Json::from(audited_seq)), ("preset", Json::from(res.preset.as_str())), ("passed", Json::Bool(res.passed)), ("metrics", res.metrics), ("failures", Json::arr(res.failures.iter().map(|s| Json::from(s.as_str())))), ("auto_pins_added", Json::from(added_pins.len())), ("pins", Json::Arr(added_pins))]);
                    if let Some(aid) = audit_id { out.set("audit_id", Json::from(aid.as_str())); }
                    if let Some(reason) = pins_skipped { out.set("pins_skipped", Json::from(reason)); }
                    let _ = reply.send(shape_sight_output("sight_stream", out, None, None, resolved));
                };
                if let Err(e) = self.offload(job, work, then) { refused.refuse(&e); }
            }
            StreamCall::Open { name, frame, channels, refresh, share_with, camera_focus } => {
                if !refresh {
                    if let Some(sw) = share_with.as_ref() {
                        match self.sight_streams.peek_manage_for(&name, &key, caller_auth, scopes) {
                            Ok(_) => {
                                let res = match self.sight_streams.update_share_with_for(&name, sw.clone(), &key, caller_auth, scopes) {
                                    Ok(mut summary) => { summary.set("reused", Json::Bool(true)); shape_sight_output("sight_stream", summary, None, None, resolved) }
                                    Err(err) => if err == "stream_access_denied" { stream_err("stream_access_denied", &name) } else { ToolOutput::error(err) },
                                };
                                let _ = to.reply.send(res); return;
                            }
                            Err("stream_access_denied") => { let _ = to.reply.send(stream_err("stream_access_denied", &name)); return; }
                            Err(_) => {}
                        }
                    } else {
                        match self.sight_streams.get_for(&name, &key, &by, caller_auth, scopes) {
                            Ok(existing) => { let mut s = existing.summary_json(); s.set("reused", Json::Bool(true)); let _ = to.reply.send(shape_sight_output("sight_stream", s, None, None, resolved)); return; }
                            Err("stream_access_denied") => { let _ = to.reply.send(stream_err("stream_access_denied", &name)); return; }
                            Err(_) => {}
                        }
                    }
                } else if self.sight_streams.peek_manage_for(&name, &key, caller_auth, scopes).err() == Some("stream_access_denied") {
                    let _ = to.reply.send(stream_err("stream_access_denied", &name)); return;
                }
                let aov_count = channels.iter().filter(|c| c.as_str() != "pbr" && aov_channel_form(c).is_some()).count() as u64;
                let prov_est = (self.world.len() as u64).saturating_mul((std::mem::size_of::<DrawProvenance>() + 64) as u64);
                let est_bytes = u64::from(frame.width).saturating_mul(u64::from(frame.height)).saturating_mul(4).saturating_mul(3 + aov_count).saturating_add(prov_est);
                if est_bytes > MAX_STREAM_BYTES as u64 { let _ = to.reply.send(stream_err("stream_memory_limit", &name)); return; }
                SightLabJob::spawn_stream_open(self, name, &frame, camera_focus.as_ref(), channels, key, by, caller_auth, auth, share_with, resolved, session, to.call, to.reply, deadline);
            }
            StreamCall::Sync { name, channels, hires, heatmap_source } => {
                let cur_rev = self.world.revision();
                for ch in &channels {
                    let k = match ch.as_str() { "pbr" => "pbr", "aov" => "aov", "nodes" => "nodes", "numbers" => "numbers", "ascii" | "heatmap" => if heatmap_source == "ids" { "draw_ids" } else { "depth" }, _ => continue };
                    if let Err(code) = self.sight_streams.check_channel_ready_for(&name, k, cur_rev, &key, &by, caller_auth, scopes) { let _ = to.reply.send(stream_err(code, &name)); return; }
                }
                let s = match self.sight_streams.get_for(&name, &key, &by, caller_auth, scopes) {
                    Ok(s) => s,
                    Err(code) => { let _ = to.reply.send(stream_err(code, &name)); return; }
                };
                let (w, h, pbr_arc, ids_arc, depth_arc) = (s.snapshot.width, s.snapshot.height, Arc::clone(&s.snapshot.pbr_rgba), Arc::clone(&s.snapshot.draw_ids), Arc::clone(&s.snapshot.depth));
                let aov_tiles: Vec<(String, Arc<Vec<u8>>)> = s.snapshot.aovs.iter().map(|(k, v)| (k.clone(), Arc::clone(v))).collect();
                let (aov_names, nodes, numbers, summary) = (s.snapshot.aovs.keys().cloned().collect::<Vec<_>>(), s.snapshot.nodes.clone(), s.snapshot.numbers.clone(), s.summary_json());
                let (pins, verdicts) = (s.pins.iter().map(StreamPin::to_json).collect::<Vec<_>>(), s.verdicts.iter().map(StreamVerdict::to_json).collect::<Vec<_>>());
                let (cols, rows) = if hires { HIRES_GRID } else { DEFAULT_GRID };
                let want_pbr = channels.iter().any(|c| c == "pbr");
                let want_aov = channels.iter().any(|c| c == "aov") && !aov_tiles.is_empty();
                if want_aov {
                    let png_path = self.next_capture_path();
                    let est = (aov_tiles.len() as u64 + u64::from(want_pbr)) * u64::from(w) * u64::from(h) * 4;
                    self.offload_capture_made(
                        session, to, est,
                        move || {
                            let mut tiles: Vec<(&str, &[u8])> = Vec::with_capacity(aov_tiles.len() + 1);
                            if want_pbr { tiles.push(("pbr", pbr_arc.as_slice())); }
                            for (k, b) in &aov_tiles { tiles.push((k.as_str(), b.as_slice())); }
                            let img = compose_aov_strip(&tiles, w, h);
                            let json = build_sync_json(summary, &channels, &heatmap_source, cols, rows, w, h, &ids_arc, &depth_arc, &aov_names, nodes, numbers, pins, verdicts);
                            (img, json)
                        },
                        png_path, "sight_stream_sync",
                        move |mut out, png_bytes, saved, warnings| {
                            out.set("image", Json::obj([("path", saved.as_ref().map_or(Json::Null, |p| Json::from(p.display().to_string())))]));
                            if !warnings.is_empty() { out.set("warnings", Json::Arr(warnings)); }
                            shape_sight_output("sight_stream", out, Some(png_bytes), saved.as_deref(), resolved)
                        },
                    );
                } else if want_pbr {
                    let png_path = self.next_capture_path();
                    self.offload_capture(session, to, (w, h, (*pbr_arc).clone()), png_path, "sight_stream_sync", move |png_bytes, saved, warnings| {
                        let mut out = build_sync_json(summary, &channels, &heatmap_source, cols, rows, w, h, &ids_arc, &depth_arc, &aov_names, nodes, numbers, pins, verdicts);
                        out.set("image", Json::obj([("path", saved.as_ref().map_or(Json::Null, |p| Json::from(p.display().to_string())))]));
                        if !warnings.is_empty() { out.set("warnings", Json::Arr(warnings)); }
                        shape_sight_output("sight_stream", out, Some(png_bytes), saved.as_deref(), resolved)
                    });
                } else {
                    let (reply, refused) = (to.reply.clone(), to.reply.clone());
                    let job = Offload::agent(JobKind::CaptureEncode, self.capture_owner(session), &session.id, to.call).class(crate::schedule::Class::Render);
                    let work = move |_: &crate::workers::Cancel| {
                        let out = build_sync_json(summary, &channels, &heatmap_source, cols, rows, w, h, &ids_arc, &depth_arc, &aov_names, nodes, numbers, pins, verdicts);
                        let _ = reply.send(shape_sight_output("sight_stream", out, None, None, resolved));
                    };
                    if let Err(e) = self.offload(job, work, move |_, r| { if let Err(f) = r { let _ = to.reply.send(f.to_output(JobKind::CaptureEncode)); } }) { refused.refuse(&e); }
                }
            }
        }
    }

    /// Finalizes an async `sight_stream action="open"` step job on the engine thread: filters
    /// `draw_provenances` & `draw_ids` against `world_scopes`, stores the locked [`StreamSnapshot`],
    /// and offloads PBR PNG encoding.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn finish_sight_stream_open(
        &mut self, session: &SessionInfo, to: Answer, name: &str, owner_key: &str, opened_by: &str,
        caller_auth: Authority, by_authority: WriterAuthority, share_with: Option<Vec<String>>,
        camera_ref: Option<String>, camera: Camera, cam_src: Json, w: u32, h: u32, time_s: f64,
        pbr: Vec<u8>, mut draw_ids: Vec<u32>, depth: Vec<f32>, raw_provs: Vec<DrawProvenance>,
        aovs: BTreeMap<String, Arc<Vec<u8>>>, mut gpu_warnings: Vec<Json>, resolved: ResolvedSightOutput,
    ) -> Step {
        let scopes = &session.auth.world_scopes;
        let existing_scopes = match self.sight_streams.peek_manage_for(name, owner_key, caller_auth, scopes) {
            Ok(existing) => Some(existing.world_scopes.clone()),
            Err("stream_access_denied") => return Step::Done(stream_err("stream_access_denied", name)),
            Err(_) => None,
        };
        let eff_scopes: Vec<String> = match existing_scopes.as_deref() {
            Some(es) if !es.is_empty() => es.to_vec(),
            _ => scopes.clone(),
        };
        let path_ok = |p: &str| path_in_world_scopes(scopes, p) && path_in_world_scopes(&eff_scopes, p);
        let mut filtered_provs = Vec::with_capacity(raw_provs.len());
        let mut allowed_mask = Vec::with_capacity(raw_provs.len());
        for pr in raw_provs {
            let ok = path_ok(&pr.entity_path);
            allowed_mask.push(ok);
            filtered_provs.push(if ok { pr } else {
                DrawProvenance { draw_index: pr.draw_index, entity_id: 0, entity_path: String::new(), part_idx: 0, part_name: String::new(), material_name: String::new(), provenance_prefix: String::new(), world_xform: Mat4::IDENTITY }
            });
        }
        for did in &mut draw_ids {
            if *did > 0 && !allowed_mask.get((*did - 1) as usize).copied().unwrap_or(false) { *did = 0; }
        }
        let prov_bytes = draw_provenances_bytes(&filtered_provs);
        let aov_bytes: usize = aovs.iter().map(|(k, v)| k.len() + v.len()).sum();
        if pbr.len() + draw_ids.len() * 4 + depth.len() * 4 + prov_bytes + aov_bytes > MAX_STREAM_BYTES {
            return Step::Done(stream_err("stream_memory_limit", name));
        }
        let nodes = self.project_stream_nodes(camera, w, h, time_s, &depth, &eff_scopes);
        let (world_rev, tick, state_hash) = (self.world.revision(), self.clock.tick(), self.state_hash());
        let entity_count = if scopes.is_empty() && eff_scopes.is_empty() { self.world.len() } else { self.world.entities().filter(|ent| path_ok(&self.world.path_of(ent.id))).count() };
        let cam_ver = cam_src.get("camera_version").and_then(Json::as_u64).unwrap_or(0);
        let sun_dir = self.captures.env_override.as_ref().and_then(|ov| ov.sun_direction).unwrap_or(self.world.env().light.sun_direction);
        let numbers = Json::obj([("world_revision", Json::from(world_rev)), ("tick", Json::from(tick)), ("time_s", Json::from(time_s)), ("state_hash", Json::from(format!("{state_hash:016x}"))), ("entities", Json::from(entity_count)), ("sun_direction", Json::arr(sun_dir.map(Json::from))), ("camera", camera.to_json()), ("camera_source", cam_src)]);
        let snap = StreamSnapshot { seq: 0, world_revision: world_rev, tick, state_hash, camera_version: cam_ver, camera, width: w, height: h, pbr_rgba: Arc::new(pbr.clone()), draw_ids: Arc::new(draw_ids), depth: Arc::new(depth), draw_provenances: Arc::new(filtered_provs), aovs, numbers, nodes };
        if let Err(err) = self.sight_streams.open_or_refresh(name.to_owned(), owner_key.to_owned(), opened_by.to_owned(), caller_auth, by_authority, scopes.clone(), share_with, camera_ref, snap) {
            return Step::Done(if err == "stream_access_denied" { stream_err("stream_access_denied", name) } else { ToolOutput::error(err) });
        }
        let summary = self.sight_streams.peek_for(name, owner_key, opened_by, caller_auth, scopes).expect("inserted").summary_json();
        let png_path = self.next_capture_path();
        self.offload_capture(session, to, (w, h, pbr), png_path, "sight_stream", move |png_bytes, saved, warnings| {
            let mut out = summary;
            out.set("image", Json::obj([("path", saved.as_ref().map_or(Json::Null, |p| Json::from(p.display().to_string())))]));
            gpu_warnings.extend(warnings);
            if !gpu_warnings.is_empty() { out.set("warnings", Json::Arr(gpu_warnings)); }
            shape_sight_output("sight_stream", out, Some(png_bytes), saved.as_deref(), resolved)
        });
        Step::Handed
    }

    /// Projects rigged joints/nodes into screen space and tests occlusion against reversed-Z `depth`,
    /// filtered strictly against `scopes` (`world_scopes`).
    pub(crate) fn project_stream_nodes(&self, camera: Camera, w: u32, h: u32, time_s: f64, depth: &[f32], scopes: &[String]) -> Json {
        let vp = camera.view_proj(w, h);
        let mut nodes = Vec::new();
        for e in self.world.entities() {
            if nodes.len() >= 128 { break; }
            if !e.shown() || e.model.is_none() { continue; }
            let path = self.world.path_of(e.id);
            if !path_in_world_scopes(scopes, &path) { continue; }
            let Some(bones) = self.models.bone_positions(e, time_s) else { continue };
            for (bname, wp) in bones {
                if nodes.len() >= 128 { break; }
                let Some((sx, sy, sz)) = project_to_screen(&vp, wp, w, h) else { continue };
                let (px, py) = (sx as i32, sy as i32);
                if px < 0 || py < 0 || px >= w as i32 || py >= h as i32 { continue; }
                let d_buf = depth.get((py as u32 * w + px as u32) as usize).copied().unwrap_or(0.0);
                nodes.push(Json::obj([("entity", Json::from(path.as_str())), ("node", Json::from(bname.as_str())), ("screen", Json::arr([Json::from((f64::from(sx) * 10.0).round() / 10.0), Json::from((f64::from(sy) * 10.0).round() / 10.0)])), ("depth", Json::from((f64::from(sz) * 1e5).round() / 1e5)), ("visible", Json::Bool(sz + 0.002 >= d_buf))]));
            }
        }
        Json::Arr(nodes)
    }
}

#[allow(clippy::too_many_arguments)]
fn build_sync_json(summary: Json, channels: &[String], heatmap_source: &str, cols: u32, rows: u32, w: u32, h: u32, ids: &[u32], depth: &[f32], aov_names: &[String], nodes: Json, numbers: Json, pins: Vec<Json>, verdicts: Vec<Json>) -> Json {
    let (mut out, wu) = (Json::obj([("stream", summary), ("pins", Json::Arr(pins)), ("verdicts", Json::Arr(verdicts))]), w as usize);
    for ch in channels {
        match ch.as_str() {
            "ascii" | "heatmap" => {
                let grid = match heatmap_source {
                    "ids" => render_id_grid(ids, Some(depth), w, h, cols, rows),
                    "diff" => {
                        let grad: Vec<f32> = depth.iter().enumerate().map(|(i, &d)| if wu > 0 && (i % wu) + 1 < wu { (d - depth.get(i + 1).copied().unwrap_or(d)).abs().clamp(0.0, 1.0) } else { 0.0 }).collect();
                        render_scalar_max_pool(&grad, w, h, cols, rows, 0.0, 0.25, "depth_diff")
                    }
                    _ => render_scalar_max_pool(depth, w, h, cols, rows, 0.0, 1.0, "reversed_z_depth"),
                };
                out.set(ch.as_str(), grid.to_json());
            }
            "aov" => { out.set("aov_channels", Json::arr(aov_names.iter().map(|s| Json::from(s.as_str())))); }
            "nodes" => { out.set("nodes", nodes.clone()); }
            "numbers" => { out.set("numbers", numbers.clone()); }
            _ => {}
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn image_report_output(tool: &str, key: &str, entity: &str, report: Json, png_bytes: Vec<u8>, saved: Option<std::path::PathBuf>, warnings: Vec<Json>, resolved: ResolvedSightOutput) -> ToolOutput {
    let mut out = Json::obj([("entity", Json::from(entity)), (key, report), ("image", Json::obj([("path", saved.as_ref().map_or(Json::Null, |p| Json::from(p.display().to_string())))]))]);
    if !warnings.is_empty() { out.set("warnings", Json::Arr(warnings)); }
    shape_sight_output(tool, out, Some(png_bytes), saved.as_deref(), resolved)
}

pub(crate) fn stream_err(code: &'static str, name: &str) -> ToolOutput {
    let msg = match code {
        "snapshot_superseded" => "world changed since stream snapshot; call sight_stream action=open refresh=true or sync only cached channels",
        "stream_not_found" => "no open sight stream with that name (sight_stream action=list shows open streams)",
        "stream_access_denied" => "stream belongs to another agent or world_scope (requires stream creator, shared collaborator for reads/annotations, or elevated authority within matching world_scopes)",
        "stream_memory_limit" => "stream payload exceeds MAX_STREAM_BYTES budget; reduce resolution or channel count",
        "pin_not_found" => "no pin with that pin_id exists on this stream",
        "max_pins_reached" => "stream reached maximum pin limit",
        "max_verdicts_reached" => "stream reached maximum verdict limit",
        _ => "sight_stream request failed",
    };
    ToolOutput::error(Json::obj([("error", Json::from(code)), ("stream", Json::from(crate::bounds::echo(name))), ("message", Json::from(msg))]).to_string())
}
