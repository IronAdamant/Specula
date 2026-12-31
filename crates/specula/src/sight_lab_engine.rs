//! Engine-thread entry point for Sight v4/v5 deep-inspection tools (`sight_lab` family) and
//! shared GPU submit/provenance/pose helpers used by [`crate::sight_lab_job`] and
//! [`crate::sight_lab_stream`].
//!
//! Zero `fs::*`, zero `png::encode`, zero `book().write`, zero `read_rgba8`, zero `thread::spawn`,
//! zero prints, zero synchronous `prepare_form_pipelines()`, and zero role string literals.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Weak;
use std::sync::Arc;

use specula_anim::math::Affine;
use specula_core::math::Mat4;
use specula_core::Json;
use specula_gpu::{FormView, FrameDesc};
use specula_protocol::{SessionInfo, ToolOutput};

use crate::authority::path_in_world_scopes;
use crate::capture::flight::{IdsDepthTile, StepFlight};
use crate::capture::{gpu_failure, Answer};
use crate::models::Built;
use crate::sight::{self, Camera, Projection};
use crate::sight_aov::{audit_aov_bundle, compose_aov_strip, AovBundleInput};
use crate::sight_ascii::{render_scalar_max_pool, CLARIFY_GRID};
use crate::sight_clarify::{analyze_clarify, ClarifyInputs};
use crate::sight_compact::{shape_sight_output, ResolvedSightOutput};
use crate::sight_lab_job::SightLabJob;
use crate::sight_lab_tools::{MeasureMode, MeasureTargetB, SightLabCall};
use crate::sight_measure::extract_posed_positions_and_normals;
use crate::sight_probe::{
    local_gradient_3x3, resolve_probe_pixel_bvh, DrawProvenance, PartMeshBvh, ProbeAovSample,
    ProbePartMesh, ProbePixelInput, MAX_PROBE_RETURNED_HITS,
};
use crate::tools::{Command, Request};
use crate::workers::{JobKind, Offload};
use crate::{world_error, Engine};

/// Owned per-entity mesh + pose payload handed to a worker thread for CPU ray-triangle hit / posing.
pub(crate) struct PosedEntityPayload {
    pub built: Arc<Built>,
    pub lod: usize,
    pub world_xform: Mat4,
    pub bones: Option<Vec<[f32; 16]>>,
    pub morph_weights: Option<Vec<f32>>,
    pub path: String,
}

pub(crate) type PosedMeshEntry = (Vec<[f32; 3]>, Vec<[f32; 3]>, Arc<Built>, usize);

impl Engine {
    /// Entry point for all 8 Sight v4/v5 (`sight_lab`) commands.
    pub(crate) fn handle_sight_lab(&mut self, request: Request) {
        let Request { command, session, reply, call, deadline, .. } = request;
        let Command::SightLab(boxed) = command else { unreachable!("only sight_lab calls come here") };
        let lab = *boxed;
        let scopes = &session.auth.world_scopes;
        if !scopes.is_empty() {
            let check = match &lab {
                SightLabCall::SeamCone(s) => self.check_entity_key_scope(scopes, &s.key, "sight_seam_cone"),
                SightLabCall::Contour(s) => self.check_entity_key_scope(scopes, &s.key, "sight_contour"),
                SightLabCall::LodDiff(s) => self.check_entity_key_scope(scopes, &s.key, "sight_lod_diff"),
                SightLabCall::Measure(s) => self.check_entity_key_scope(scopes, &s.target_a, "sight_measure").and_then(|()| match &s.mode {
                    MeasureMode::BetweenTargets { target_b: MeasureTargetB::Entity(k) } => self.check_entity_key_scope(scopes, k, "sight_measure"),
                    MeasureMode::ContactGraph(cg) => {
                        for k in &cg.targets {
                            self.check_entity_key_scope(scopes, k, "sight_measure")?;
                        }
                        Ok(())
                    }
                    MeasureMode::MeshFairness(mf) => self.check_entity_key_scope(scopes, &mf.target_a, "sight_measure"),
                    MeasureMode::HandProportions(hp) => self.check_entity_key_scope(scopes, &hp.target_a, "sight_measure"),
                    MeasureMode::ModelFit(mf) => self.check_entity_key_scope(scopes, &mf.target_a, "sight_measure"),
                    _ => Ok(()),
                }),
                SightLabCall::Temporal(s) => match &s.target {
                    Some(k) => self.check_entity_key_scope(scopes, k, "sight_temporal"),
                    None => Ok(()),
                }.and_then(|()| match s.camera_focus.as_ref().and_then(|c| c.entity.as_ref()) {
                    Some(k) => self.check_entity_key_scope(scopes, k, "sight_temporal"),
                    None => Ok(()),
                }),
                SightLabCall::Aov(s) => match s.camera_focus.as_ref().and_then(|c| c.entity.as_ref()) {
                    Some(k) => self.check_entity_key_scope(scopes, k, "sight_aov"),
                    None => Ok(()),
                },
                SightLabCall::Probe(s) => match s.camera_focus.as_ref().and_then(|c| c.entity.as_ref()) {
                    Some(k) => self.check_entity_key_scope(scopes, k, "sight_probe"),
                    None => Ok(()),
                },
                SightLabCall::Clarify(s) => match s.camera_focus.as_ref().and_then(|c| c.entity.as_ref()) {
                    Some(k) => self.check_entity_key_scope(scopes, k, "sight_clarify"),
                    None => Ok(()),
                },
                SightLabCall::Stream(crate::sight_lab_tools::StreamCall::Open { camera_focus, .. }, _) => {
                    match camera_focus.as_ref().and_then(|c| c.entity.as_ref()) {
                        Some(k) => self.check_entity_key_scope(scopes, k, "sight_stream"),
                        None => Ok(()),
                    }
                }
                _ => Ok(()),
            };
            if let Err(e) = check { let _ = reply.send(world_error(&e)); return; }
        }
        self.before_capture();
        self.capture_sync();
        match lab {
            SightLabCall::Probe(s) => SightLabJob::spawn_probe(self, s, &session, call, reply, deadline),
            SightLabCall::Aov(s) if s.preset.as_deref() == Some("lighting_sweep") => {
                crate::sight_lighting_sweep::SightLightingSweep::spawn(self, s, &session, call, reply, deadline);
            }
            SightLabCall::Aov(s) if s.preset.as_deref() == Some("zebra_curvature") => {
                crate::sight_zebra_aov::SightZebraAov::spawn(self, s, &session, call, reply, deadline);
            }
            SightLabCall::Aov(s) => SightLabJob::spawn_aov(self, s, &session, call, reply, deadline),
            SightLabCall::Clarify(s) => SightLabJob::spawn_clarify(self, s, &session, call, reply, deadline),
            SightLabCall::Measure(s) => self.handle_sight_measure(s, &session, Answer { reply, call }),
            SightLabCall::SeamCone(s) => self.handle_sight_seam_cone(s, &session, Answer { reply, call }),
            SightLabCall::Contour(s) => self.handle_sight_contour(s, &session, Answer { reply, call }),
            SightLabCall::LodDiff(s) => self.handle_sight_lod_diff(s, &session, Answer { reply, call }),
            SightLabCall::Stream(s, out) => self.handle_sight_stream(s, out, &session, Answer { reply, call }, deadline),
            SightLabCall::Temporal(s) => crate::sight_temporal_job::SightTemporalJob::spawn(self, s, &session, call, reply, deadline),
        }
    }

    /// Submits an asynchronous draw-indexed IDs + reversed-Z depth pass (with optional piggybacked
    /// PBR colour readback when `copy_color == true`) onto [`CaptureQueue::step_flight`].
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn render_ids_depth_submit(
        &mut self,
        camera: Camera,
        w: u32,
        h: u32,
        include_ui: bool,
        lod: Option<usize>,
        time_s: f64,
        vp_override: Option<Mat4>,
        lod_h: Option<u32>,
        roi: [u32; 4],
        sparse: Option<Vec<[u32; 2]>>,
        copy_color: bool,
        slot: Weak<IdsDepthTile>,
    ) -> Result<(), String> {
        let target = self.offscreen_target(w, h)?;
        let eff_h = lod_h.unwrap_or(h);
        let streaming_waiting = self.stream_capture(&[(camera, w, eff_h, lod)]);
        let view_proj = vp_override.unwrap_or_else(|| camera.view_proj(w, h));
        let (mut draws, mut owners, mut draws_2d, mut owners_2d, mut lights) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let (lod_stats, _) = self.build_draws(camera, eff_h, include_ui, lod, false, time_s, &mut draws, Some(&mut owners));
        let mut provenances = self.build_draw_provenances(&owners, camera, eff_h, lod);
        self.build_draws_2d(&view_proj, include_ui, time_s as f32, &mut draws_2d, Some(&mut owners_2d));
        self.append_2d_provenances(&owners_2d, draws.len(), &mut provenances);
        let draw_ids: Vec<u32> = (1..=(draws.len() + draws_2d.len()) as u32).collect();
        self.gi.update(&self.world, camera.eye, true);
        let gi_snapshot = self.gi.snapshot();
        let gi_volumes = gi_snapshot.volumes();
        sight::lights(&self.world, include_ui, &mut lights);
        let fx_view = crate::vfx::View::of(&camera, w, h);
        self.build_effects(&fx_view, time_s, include_ui, &mut lights, false);
        let fx = self.vfx.take_frame();
        let bones = self.models.take_bones();
        let terrains = std::mem::take(&mut self.terrain.frame);
        let text = self.two_d.text.snapshot();
        let mut frame = FrameDesc {
            bones: &bones,
            draws_2d: &draws_2d,
            effects: fx.effects(),
            gi: gi_snapshot.frame(&gi_volumes, crate::gi::CaptureView::Lit),
            terrains: &terrains,
            text: text.frame(),
            ..sight::frame(&self.world, &view_proj, &draws, &lights, time_s as f32)
        };
        self.luts.apply(&mut self.gpu, self.world.env(), &mut frame, true);
        if let Some(env_ov) = self.captures.env_override.as_ref() {
            crate::capture::flight::apply_env_override_to_frame(env_ov, &mut frame);
        }
        let res = self.gpu.render_async_with_ids_depth(target, &frame, &draw_ids, copy_color)
            .map_err(|e| gpu_failure("render_async_with_ids_depth", &e, self.windowed));
        self.models.put_bones(bones);
        self.vfx.put_frame(fx);
        self.terrain.frame = terrains;
        res?;
        self.captures.step_flight = Some(StepFlight::IdsDepth {
            slot, target, roi, sparse, copy_color, provenances, width: w, height: h, lod_stats, streaming_waiting,
        });
        Ok(())
    }

    pub(crate) fn effective_lod_for(&self, e: &crate::world::Entity, camera: Camera, h: u32, fixed_lod: Option<usize>) -> usize {
        let base = self.models.lod_of(e, camera.eye, camera.fov_y_deg, h, fixed_lod).map_or(0, |(v, _, _)| v);
        match e.resolved_model().and_then(|r| self.models.by_handle.get(r.handle as usize).copied().flatten()).and_then(|id| self.models.uploaded.get(&id)) {
            Some(gm) => base.max(gm.resident_from).min(gm.lods.len().saturating_sub(1)),
            None => base,
        }
    }

    fn build_draw_provenances(&self, owners: &[u64], camera: Camera, h: u32, fixed_lod: Option<usize>) -> Vec<DrawProvenance> {
        let mut cursor: BTreeMap<u64, usize> = BTreeMap::new();
        owners.iter().enumerate().map(|(draw_index, &eid)| {
            let slot = cursor.entry(eid).or_insert(0);
            let local_idx = *slot;
            *slot += 1;
            let Some(e) = self.world.get(eid) else {
                return DrawProvenance { draw_index, entity_id: eid, entity_path: String::new(), part_idx: local_idx, part_name: format!("draw_{draw_index}"), material_name: "unknown".into(), provenance_prefix: String::new(), world_xform: Mat4::IDENTITY };
            };
            let entity_path = self.world.path_of(eid);
            let world_xform = self.models.interaction_world(eid, e.skin_host).unwrap_or_else(|| e.model());
            let (mut part_idx, mut part_name, mut material_name, mut provenance_prefix) = (
                local_idx, e.shape.name().to_owned(), format!("{:?}", e.look.material).to_ascii_lowercase(), format!("shape::{}", e.shape.name()),
            );
            if let Some(mref) = e.model.as_ref() {
                let l = mref.recipe.to_ascii_lowercase();
                provenance_prefix = if [".glb", ".gltf", ".obj", ".stl", ".usda"].iter().any(|x| l.ends_with(x)) { "import".into() }
                    else if self.terrain.covers(eid) { "terrain::surface".into() } else { "recipe".into() };
                if let Some(gm) = e.resolved_model().and_then(|r| self.models.by_handle.get(r.handle as usize).copied().flatten()).and_then(|id| self.models.uploaded.get(&id)) {
                    let lvl = self.effective_lod_for(e, camera, h, fixed_lod);
                    let hidden = self.models.effective_hidden_zones_for(e, gm);
                    let vis: Vec<_> = gm.lods.get(lvl).map_or(&[][..], Vec::as_slice).iter().filter(|p| p.zone_bit.is_none_or(|zb| zb >= 32 || (hidden & (1u32 << zb)) == 0)).collect();
                    if let Some(pd) = vis.get(local_idx) {
                        part_idx = pd.model_part_idx;
                        part_name = pd.part_name.to_string();
                        material_name = pd.material_name.to_string();
                    }
                }
            }
            DrawProvenance { draw_index, entity_id: eid, entity_path, part_idx, part_name, material_name, provenance_prefix, world_xform }
        }).collect()
    }

    fn append_2d_provenances(&self, owners_2d: &[u64], base_index: usize, out: &mut Vec<DrawProvenance>) {
        for (i, &eid) in owners_2d.iter().enumerate() {
            let draw_index = base_index + i;
            let Some(e) = self.world.get(eid) else {
                out.push(DrawProvenance { draw_index, entity_id: eid, entity_path: String::new(), part_idx: 0, part_name: format!("draw2d_{i}"), material_name: "2d".into(), provenance_prefix: "shape::2d".into(), world_xform: Mat4::IDENTITY });
                continue;
            };
            let kind = e.shape.name();
            out.push(DrawProvenance {
                draw_index, entity_id: eid, entity_path: self.world.path_of(eid), part_idx: 0,
                part_name: kind.to_owned(), material_name: kind.to_owned(), provenance_prefix: format!("shape::{kind}"), world_xform: e.model(),
            });
        }
    }

    /// Extracts an entity's `Arc<Built>`, posed bone palette, and active morph weights for worker offload.
    pub(crate) fn extract_entity_payload(&self, eid: u64, lod: usize, time_s: f64) -> Result<PosedEntityPayload, String> {
        let e = self.world.get(eid).ok_or_else(|| format!("entity #{eid} not found"))?;
        let r = e.resolved_model().ok_or_else(|| format!("entity '{}' has no built model", self.world.path_of(eid)))?;
        let built = self.library.lock().built(r.handle).cloned().ok_or_else(|| format!("model for '{}' is not built yet", self.world.path_of(eid)))?;
        let world_xform = self.models.interaction_world(eid, e.skin_host).unwrap_or_else(|| e.model());
        let bones = self.models.bone_transforms(e, time_s).map(|(_, _, skin)| skin.iter().map(Affine::to_cols_array).collect());
        let morph_weights = self.models.morph_weights_for(e, time_s);
        Ok(PosedEntityPayload { lod: lod.min(built.model.lods.len().saturating_sub(1)), built, world_xform, bones, morph_weights, path: self.world.path_of(eid) })
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn finish_sight_aov(
        &mut self, session: &SessionInfo, to: Answer, camera: Camera, cam_src: Json, w: u32, h: u32,
        channels: Vec<String>, preset: Option<String>, rendered: Vec<(String, Vec<u8>)>,
        mut gpu_warnings: Vec<Json>, resolved: ResolvedSightOutput,
    ) {
        let total_bytes: u64 = rendered.iter().map(|(_, b)| b.len() as u64).sum();
        let png_path = self.next_capture_path();
        self.offload_capture_made(
            session, to, total_bytes,
            move || {
                let find = |k: &str| rendered.iter().find(|(n, _)| n == k).map(|(_, b)| b.as_slice());
                let rep = audit_aov_bundle(&AovBundleInput {
                    width: w, height: h, pbr: find("pbr"), geo_clay: find("geo_clay"), clay: find("clay"),
                    geo_normals: find("geo_normals"), normals: find("normals"), albedo: find("albedo"),
                    albedo_no_alpha: find("albedo_no_alpha"), orm: find("orm"), diffuse_sss: find("diffuse_sss"),
                    specular: find("specular"), mask_ids: None,
                }, preset.as_deref());
                let tiles: Vec<(&str, &[u8])> = rendered.iter().map(|(k, b)| (k.as_str(), b.as_slice())).collect();
                (compose_aov_strip(&tiles, w, h), rep)
            },
            png_path, "sight_aov",
            move |report, png_bytes, saved, warnings| {
                let mut out = Json::obj([
                    ("channels", Json::arr(channels.iter().map(|c| Json::from(c.as_str())))),
                    ("tile_size", Json::arr([Json::from(w), Json::from(h)])),
                    ("camera", camera.to_json()), ("camera_source", cam_src), ("audit", report.to_json()),
                    ("image", Json::obj([("path", saved.as_ref().map_or(Json::Null, |p| Json::from(p.display().to_string())))])),
                ]);
                gpu_warnings.extend(warnings);
                if !gpu_warnings.is_empty() { out.set("warnings", Json::Arr(gpu_warnings)); }
                shape_sight_output("sight_aov", out, Some(png_bytes), saved.as_deref(), resolved)
            },
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn finish_sight_probe(
        &mut self, session: &SessionInfo, to: Answer, camera: Camera, cam_src: Json, w: u32, h: u32,
        fixed_lod: Option<usize>, time_s: f64, pixels: Vec<[u32; 2]>, roi: [u32; 4], is_roi: bool, sparse: bool,
        pbr_rgba: Vec<u8>, roi_ids: Vec<u32>, roi_depth: Vec<f32>, provs: Vec<DrawProvenance>,
        albedo_rgba: Option<Vec<u8>>, orm_rgba: Option<Vec<u8>>, gpu_warnings: Vec<Json>,
    ) {
        let query_pixels: Vec<[u32; 2]> = if !pixels.is_empty() { pixels } else {
            (0..roi[3]).flat_map(|dy| (0..roi[2]).map(move |dx| [roi[0] + dx, roi[1] + dy])).collect()
        };
        let scopes = session.auth.world_scopes.clone();
        let allowed_prov: Vec<Option<DrawProvenance>> = provs.into_iter().map(|pr| path_in_world_scopes(&scopes, &pr.entity_path).then_some(pr)).collect();
        let mut hit_eids = BTreeSet::new();
        for (qi, &[px, py]) in query_pixels.iter().enumerate() {
            let ridx = if sparse { qi } else { ((py - roi[1]) * roi[2] + (px - roi[0])) as usize };
            let did = roi_ids.get(ridx).copied().unwrap_or(0);
            if let Some(pr) = (did > 0).then(|| allowed_prov.get((did - 1) as usize).and_then(Option::as_ref)).flatten() { hit_eids.insert(pr.entity_id); }
        }
        let mut meshes: BTreeMap<u64, PosedEntityPayload> = BTreeMap::new();
        for eid in hit_eids {
            let lod = self.world.get(eid).map_or(0, |ent| self.effective_lod_for(ent, camera, h, fixed_lod));
            if let Ok(payload) = self.extract_entity_payload(eid, lod, time_s) { meshes.insert(eid, payload); }
        }
        let inv_vp = camera.view_proj(w, h).inverse().unwrap_or(Mat4::IDENTITY);
        let bytes = (pbr_rgba.len() + roi_ids.len() * 4 + roi_depth.len() * 4) as u64;
        let (r_ok, r_ref, r_err) = (to.reply.clone(), to.reply.clone(), to.reply);
        let job = Offload::agent(JobKind::CaptureEncode, self.capture_owner(session), &session.id, to.call).class(crate::schedule::Class::Render).bytes(bytes);
        let work = move |_: &crate::workers::Cancel| {
            let posed: BTreeMap<u64, PosedMeshEntry> = meshes.into_iter().map(|(eid, p)| {
                let (pos, nrm) = extract_posed_positions_and_normals(&p.built, p.lod, p.bones.as_deref(), p.morph_weights.as_deref());
                (eid, (pos, nrm, p.built, p.lod))
            }).collect();
            let use_bvh = query_pixels.len() > 1;
            let mut bvhs: BTreeMap<(u64, usize), PartMeshBvh> = BTreeMap::new();
            let total_pixels = query_pixels.len();
            let (mut hit_count, mut returned, mut truncated) = (0usize, Vec::new(), false);
            for (qi, &[px, py]) in query_pixels.iter().enumerate() {
                let ridx = if sparse { qi } else { ((py - roi[1]) * roi[2] + (px - roi[0])) as usize };
                let (raw_id, d) = (roi_ids.get(ridx).copied().unwrap_or(0), roi_depth.get(ridx).copied().unwrap_or(0.0));
                let prov = (raw_id > 0).then(|| allowed_prov.get((raw_id - 1) as usize).and_then(Option::as_ref)).flatten();
                let draw_id = if prov.is_some() { raw_id } else { 0 };
                let is_hit = draw_id != 0;
                if is_hit { hit_count += 1; }
                if is_roi && (!is_hit || returned.len() >= MAX_PROBE_RETURNED_HITS) {
                    if is_hit { truncated = true; }
                    continue;
                }
                let po = ((py * w + px) * 4) as usize;
                let p_in = ProbePixelInput { px, py, draw_id, depth: if is_hit { d } else { 0.0 }, lit_rgba: [pbr_rgba[po], pbr_rgba[po + 1], pbr_rgba[po + 2], pbr_rgba[po + 3]], local_grad_3x3: local_gradient_3x3(&pbr_rgba, w, h, px, py) };
                let aov = (albedo_rgba.is_some() || orm_rgba.is_some()).then(|| ProbeAovSample {
                    albedo_srgb: albedo_rgba.as_ref().map(|b| [b[po], b[po + 1], b[po + 2]]),
                    orm: orm_rgba.as_ref().map(|b| [f32::from(b[po]) / 255.0, f32::from(b[po + 1]) / 255.0, f32::from(b[po + 2]) / 255.0]),
                });
                let entry = prov.and_then(|pr| posed.get(&pr.entity_id));
                let bvh_ref = if use_bvh {
                    if let (Some(pr), Some((pos, _, built, lod))) = (prov, entry) {
                        built.model.lods.get(*lod).map(|md| {
                            let idx_slice = part_indices_slice(md, pr.part_idx).0;
                            bvhs.entry((pr.entity_id, pr.part_idx)).or_insert_with(|| PartMeshBvh::build(pos, idx_slice, &pr.world_xform)) as &PartMeshBvh
                        })
                    } else { None }
                } else { None };
                returned.push(resolve_with_mesh(&p_in, w, h, &inv_vp, prov, entry, bvh_ref, aov).to_json());
            }
            let mut out = Json::obj([
                ("width", Json::from(w)), ("height", Json::from(h)), ("camera", camera.to_json()), ("camera_source", cam_src),
                ("total_pixels", Json::from(total_pixels)), ("hit_count", Json::from(hit_count)), ("truncated", Json::Bool(truncated)),
                ("hits", Json::Arr(returned)),
            ]);
            if !gpu_warnings.is_empty() { out.set("warnings", Json::Arr(gpu_warnings)); }
            let _ = r_ok.send(ToolOutput::text(out.to_string()));
        };
        if let Err(err) = self.offload(job, work, move |_, r| { if let Err(f) = r { let _ = r_err.send(f.to_output(JobKind::CaptureEncode)); } }) { r_ref.refuse(&err); }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn finish_sight_clarify(
        &mut self, session: &SessionInfo, to: Answer, camera: Camera, cam_src: Json, roi: [u32; 4], deg: f32,
        mut views: BTreeMap<String, Vec<u8>>, center_ids: Vec<u32>, center_depth: Vec<f32>,
        cone_ids: Vec<Vec<u32>>, cone_depths: Vec<Vec<f32>>, gpu_warnings: Vec<Json>,
    ) {
        let (is_ortho, [_, _, rw, rh]) = (matches!(camera.projection, Projection::Ortho { .. }), roi);
        let take = |m: &mut BTreeMap<String, Vec<u8>>, k: &str| m.remove(k).unwrap_or_default();
        let (lit_1x, lit_no_sh, geo_clay, clay, clay_no_alpha, albedo, orm, lit_2x) = (
            take(&mut views, "lit_1x"), take(&mut views, "lit_no_sh"), take(&mut views, "geo_clay"),
            take(&mut views, "clay"), take(&mut views, "clay_no_alpha"), take(&mut views, "albedo"),
            take(&mut views, "orm"), take(&mut views, "lit_2x"),
        );
        let (r_ok, r_ref, r_err) = (to.reply.clone(), to.reply.clone(), to.reply);
        let job = Offload::agent(JobKind::CaptureEncode, self.capture_owner(session), &session.id, to.call).class(crate::schedule::Class::Render).bytes((lit_1x.len() * 7 + lit_2x.len()) as u64);
        let work = move |_: &crate::workers::Cancel| {
            let c_ids: Vec<&[u32]> = cone_ids.iter().map(Vec::as_slice).collect();
            let c_dep: Vec<&[f32]> = cone_depths.iter().map(Vec::as_slice).collect();
            let rep = analyze_clarify(&ClarifyInputs { roi_w: rw, roi_h: rh, is_ortho, lit_1x: &lit_1x, lit_no_shadows_1x: &lit_no_sh, geo_clay_1x: &geo_clay, clay_1x: &clay, clay_no_alpha_1x: Some(&clay_no_alpha), albedo_1x: &albedo, orm_1x: &orm, lit_2x_ssaa: &lit_2x, center_ids: &center_ids, center_depth: &center_depth, cone_ids: &c_ids, cone_depths: &c_dep });
            let diff_ascii = render_scalar_max_pool(&rep.diff_field, rw, rh, CLARIFY_GRID.0, CLARIFY_GRID.1, 0.0, 1.0, "clarify_diff");
            let mut out = Json::obj([("roi", Json::arr(roi.map(Json::from))), ("cone_deg", Json::from(deg)), ("camera", camera.to_json()), ("camera_source", cam_src), ("clarify", rep.to_json()), ("diff_ascii", diff_ascii.to_json())]);
            if !gpu_warnings.is_empty() { out.set("warnings", Json::Arr(gpu_warnings)); }
            let _ = r_ok.send(ToolOutput::text(out.to_string()));
        };
        if let Err(err) = self.offload(job, work, move |_, r| { if let Err(f) = r { let _ = r_err.send(f.to_output(JobKind::CaptureEncode)); } }) { r_ref.refuse(&err); }
    }
}

pub(crate) fn part_indices_slice(md: &specula_model::MeshData, part_idx: usize) -> (&[u32], usize) {
    match md.parts.get(part_idx) {
        Some(pt) => { let s = (pt.first_index as usize).min(md.indices.len()); (&md.indices[s..s.saturating_add(pt.index_count as usize).min(md.indices.len())], s / 3) }
        None => (md.indices.as_slice(), 0),
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn resolve_with_mesh(
    p_in: &ProbePixelInput, w: u32, h: u32, inv_vp: &Mat4, prov: Option<&DrawProvenance>,
    entry: Option<&PosedMeshEntry>, bvh: Option<&PartMeshBvh>, aov: Option<ProbeAovSample>,
) -> crate::sight_probe::ProbeHit {
    let Some((positions, normals, built, lod)) = entry else {
        return resolve_probe_pixel_bvh(p_in, w, h, inv_vp, prov, None, None, aov);
    };
    let Some(md) = built.model.lods.get(*lod) else {
        return resolve_probe_pixel_bvh(p_in, w, h, inv_vp, prov, None, None, aov);
    };
    let (idx_slice, tri_off) = prov.map_or((md.indices.as_slice(), 0), |pr| part_indices_slice(md, pr.part_idx));
    let (mut loop_names, mut tri_loops) = (Vec::new(), Vec::new());
    let has_loops = !md.tri_loops.is_empty();
    if has_loops {
        let mut map: BTreeMap<&str, u32> = BTreeMap::new();
        let start = tri_off.min(md.tri_loops.len());
        let end = start.saturating_add(idx_slice.len() / 3).min(md.tri_loops.len());
        for opt in &md.tri_loops[start..end] {
            tri_loops.push(match opt.as_deref() {
                Some(name) => *map.entry(name).or_insert_with(|| { let id = loop_names.len() as u32; loop_names.push(name.to_owned()); id }),
                None => u32::MAX,
            });
        }
    }
    let pm = ProbePartMesh { positions, normals, uvs: &md.uvs, indices: idx_slice, tri_loops: has_loops.then_some(tri_loops.as_slice()), loop_names: has_loops.then_some(loop_names.as_slice()) };
    resolve_probe_pixel_bvh(p_in, w, h, inv_vp, prov, Some(&pm), bvh, aov)
}

/// Maps an AOV channel name to `(FormView, curvature_scale, skip_alpha_draws)`.
pub(crate) fn aov_channel_form(ch: &str) -> Option<(FormView, f32, bool)> {
    match ch {
        "geo_clay" => Some((FormView::GeoClay, 1.0, false)),
        "clay" => Some((FormView::Clay, 1.0, false)),
        "geo_normals" => Some((FormView::GeoNormals, 1.0, false)),
        "normals" => Some((FormView::Normals, 1.0, false)),
        "albedo" => Some((FormView::Albedo, 1.0, false)),
        "albedo_no_alpha" => Some((FormView::Albedo, 1.0, true)),
        "orm" => Some((FormView::Orm, 1.0, false)),
        "diffuse_sss" => Some((FormView::DiffuseSss, 1.0, false)),
        "specular" => Some((FormView::Specular, 1.0, false)),
        _ => None,
    }
}
