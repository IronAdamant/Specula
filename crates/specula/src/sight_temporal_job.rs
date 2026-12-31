//! Async live-Vulkan temporal stability, motion continuity, and LOD sweep auditor (`S6-7`):
//! `sight_temporal` (`mode = "orbit" | "motion" | "lod_sweep"`).
//!
//! Runs multi-frame async `IdsDepth(copy_color: true)` passes via [`StepJob`] with
//! `offscreen_slot_free()` serialization, 5-tuple mutation pinning, `world_scopes` filtering on
//! `draw_provenances`/`draw_ids`/posed entities, clean `on_end` slot cleanup, and worker-offloaded
//! evaluation + labeled filmstrip PNG writing via [`Engine::offload_capture_made`].
//! Zero `World` mutation, zero `stream_tick(None)`, zero engine-thread disk/PNG work, zero prints.

use std::collections::{BTreeSet, VecDeque};
use std::rc::Rc;
use std::time::{Duration, Instant};

use specula_core::math::{Mat4, Vec3};
use specula_core::{base64, Json};
use specula_protocol::{Content, SessionInfo, ToolOutput};
use specula_sight::raster::Canvas;
use specula_sight::{
    audit_temporal_lod_sweep, audit_temporal_motion, audit_temporal_orbit, TemporalFrameInput,
    TemporalLodConfig, TemporalMotionConfig, TemporalOrbitConfig, DEFAULT_NEAR_M, ORTHO_FAR_M,
};

use crate::authority::path_in_world_scopes;
use crate::capture::flight::{IdsDepthRendered, IdsDepthTile, StepFlight};
use crate::capture::{gpu_failure, Answer};
use crate::jobs::Reply;
use crate::sight::{Camera, Projection};
use crate::sight_lab_engine::PosedEntityPayload;
use crate::sight_measure::extract_posed_positions_and_normals;
use crate::sight_v6_tools::{TemporalMode, TemporalSpec};
use crate::steps::{Ended, Step, StepJob, StepStart};
use crate::workers::Held;
use crate::Engine;

const MAX_RESIDENCY_POLLS: u8 = 64;
type Pin5 = (u64, u64, u64, u64, u64);

#[derive(Clone)]
struct TemporalPass { camera: Camera, time_s: f64, lod: Option<usize>, badge: String }

pub(crate) struct SightTemporalJob {
    mode: TemporalMode, base_camera: Camera, cam_src: Json, w: u32, h: u32,
    include_ui: bool, base_lod: Option<usize>, base_time_s: f64, explicit_time: bool,
    frames_req: u32, orbit_deg: f32, duration_s: f32, target_eid: Option<u64>,
    session: SessionInfo, call: u64, queue: VecDeque<TemporalPass>, active: Option<TemporalPass>,
    flying: bool, ids_slot: Rc<IdsDepthTile>, residency_polls: u8, residency_epoch_bumped: bool,
    pin_tick: bool, pin: Option<Pin5>, retries: u8, held: Vec<Held>, warnings: Vec<Json>,
    captured: Vec<(TemporalFrameInput, String)>, posed_payloads: Vec<PosedEntityPayload>,
}

impl SightTemporalJob {
    pub(crate) fn spawn(e: &mut Engine, spec: TemporalSpec, session: &SessionInfo, call: u64, reply: Reply, deadline: Instant) {
        let (base_camera, cam_src, _) = match e.resolve_sight_camera(&spec.frame, spec.camera_focus.as_ref(), session) {
            Ok(v) => v, Err(out) => { let _ = reply.send(out); return; }
        };
        let base_time_s = spec.frame.time_s.map_or_else(|| e.time_s(), f64::from);
        let target_eid = if let Some(ref k) = spec.target {
            match e.world.resolve(k) {
                Ok(eid) => {
                    if let Err(err) = e.extract_entity_payload(eid, spec.frame.lod.unwrap_or(0), base_time_s) {
                        let _ = reply.send(ToolOutput::error(err));
                        return;
                    }
                    Some(eid)
                }
                Err(err) => { let _ = reply.send(crate::world_error(&err)); return; }
            }
        } else { None };
        let mut job = Self {
            mode: spec.mode, base_camera, cam_src, w: spec.frame.width, h: spec.frame.height,
            include_ui: spec.frame.include_ui, base_lod: spec.frame.lod, base_time_s,
            explicit_time: spec.frame.time_s.is_some(), frames_req: spec.frames, orbit_deg: spec.orbit_deg,
            duration_s: spec.duration_s, target_eid, session: session.clone(), call,
            queue: VecDeque::new(), active: None, flying: false, ids_slot: Rc::default(),
            residency_polls: 0, residency_epoch_bumped: false, pin_tick: false, pin: None, retries: 0,
            held: Vec::new(), warnings: Vec::new(), captured: Vec::new(), posed_payloads: Vec::new(),
        };
        job.rebuild_passes(e);
        let start = StepStart { owner: e.capture_owner(session), session: session.id.clone(), call, reply, deadline, class: crate::schedule::Class::Render };
        e.step_job(start, Box::new(job));
    }

    fn rebuild_passes(&mut self, e: &Engine) {
        self.queue.clear(); self.held.clear(); self.warnings.clear();
        self.captured.clear(); self.posed_payloads.clear();
        self.residency_polls = 0; self.residency_epoch_bumped = false;
        let n = self.frames_req.clamp(2, 16);
        match self.mode {
            TemporalMode::Orbit => for k in 0..n {
                let deg = self.orbit_deg * ((k as f32) / ((n - 1) as f32) - 0.5);
                self.queue.push_back(TemporalPass { camera: orbit_camera_azimuth(self.base_camera, deg), time_s: self.base_time_s, lod: self.base_lod, badge: format!("F{k} {deg:+.1}DEG") });
            },
            TemporalMode::Motion => for k in 0..n {
                let t = self.base_time_s + f64::from(self.duration_s) * (k as f64) / ((n - 1) as f64);
                self.queue.push_back(TemporalPass { camera: self.base_camera, time_s: t, lod: self.base_lod, badge: format!("F{k} T={t:.2}S") });
            },
            TemporalMode::LodSweep => {
                let sweep = max_visible_in_scope_lods(e, &self.session.auth.world_scopes).max(2).min(n as usize).min(4);
                for lvl in 0..sweep {
                    self.queue.push_back(TemporalPass { camera: self.base_camera, time_s: self.base_time_s, lod: Some(lvl), badge: format!("LOD {lvl}") });
                }
            }
        }
    }

    fn snapshot_pin(&self, e: &mut Engine) -> Pin5 {
        (e.world_generation, e.world.revision(), if self.pin_tick { e.clock.tick() } else { 0 }, e.state_hash(), e.models.presentation_epoch())
    }

    fn check_or_pin(&mut self, e: &mut Engine) -> Result<bool, ToolOutput> {
        match self.pin {
            None => { self.pin_tick = e.clock.paused(); self.pin = Some(self.snapshot_pin(e)); Ok(true) }
            Some(p) => {
                let cur = self.snapshot_pin(e);
                if cur == p { return Ok(true); }
                if cur.0 != p.0 {
                    return Err(ToolOutput::error(Json::obj([("error", Json::from("world_reloaded_during_capture")), ("message", Json::from("world_load replaced the world during sight_temporal capture"))]).to_string()));
                }
                if self.retries < 1 {
                    self.retries += 1; self.pin = None;
                    if !self.explicit_time { self.base_time_s = e.time_s(); }
                    self.rebuild_passes(e);
                    return Ok(false);
                }
                Err(ToolOutput::error(Json::obj([("error", Json::from("world_mutated_during_capture")), ("message", Json::from("world or presentation state changed across passes during sight_temporal"))]).to_string()))
            }
        }
    }

    fn poll_lod_residency(&mut self, e: &mut Engine) -> Result<bool, ToolOutput> {
        if self.mode != TemporalMode::LodSweep { return Ok(true); }
        let Some(pass) = self.queue.front().cloned() else { return Ok(true) };
        let epoch_before = e.models.presentation_epoch();
        e.capture_sync();
        let raw_waiting = e.stream_capture(&[(pass.camera, self.w, self.h, pass.lod)]);
        let waiting = in_scope_streaming_waiting(e, &self.session.auth.world_scopes, pass.camera, self.h, pass.lod, raw_waiting);
        let epoch_after = e.models.presentation_epoch();
        if epoch_after != epoch_before && (self.residency_polls > 0 || self.pin.is_none_or(|p| p.4 == epoch_before)) {
            self.residency_epoch_bumped = true;
        }
        if waiting > 0 {
            if self.residency_polls >= MAX_RESIDENCY_POLLS {
                return Err(ToolOutput::error(Json::obj([
                    ("error", Json::from("lod_residency_timeout")),
                    ("pass", Json::from(pass.badge.as_str())),
                    ("waiting", Json::from(waiting)),
                    ("message", Json::from(format!("{} still had {waiting} model(s) waiting on streaming residency after {MAX_RESIDENCY_POLLS} polls", pass.badge))),
                ]).to_string()));
            }
            self.residency_polls += 1;
            return Ok(false);
        }
        if (self.residency_polls > 0 || self.residency_epoch_bumped) && self.pin.is_some() {
            let cur = self.snapshot_pin(e);
            if let Some(ref mut p) = self.pin {
                if (cur.0, cur.1, cur.2, cur.3) == (p.0, p.1, p.2, p.3) { p.4 = cur.4; }
            }
        }
        self.residency_polls = 0;
        self.residency_epoch_bumped = false;
        Ok(true)
    }

    fn submit_next(&mut self, e: &mut Engine) -> Result<bool, ToolOutput> {
        if !e.offscreen_slot_free() { return Ok(false); }
        let Some(pass) = self.queue.pop_front() else { return Ok(true) };
        if self.mode == TemporalMode::Motion {
            if let Some(eid) = self.target_eid {
                self.posed_payloads.push(e.extract_entity_payload(eid, pass.lod.unwrap_or(0), pass.time_s).map_err(ToolOutput::error)?);
            }
        }
        e.render_ids_depth_submit(pass.camera, self.w, self.h, self.include_ui, pass.lod, pass.time_s, None, None, [0, 0, self.w, self.h], None, true, Rc::downgrade(&self.ids_slot)).map_err(ToolOutput::error)?;
        self.active = Some(pass); self.flying = true;
        Ok(true)
    }

    fn poll_flight(&mut self, e: &mut Engine) -> Result<bool, ToolOutput> {
        if !self.flying { return Ok(true); }
        let landed: Result<IdsDepthRendered, String> = match self.ids_slot.borrow_mut().take() {
            Some(r) => r,
            None => {
                if !e.captures.step_flight.as_ref().is_some_and(|sf| sf.is_ids_depth_slot(&self.ids_slot)) {
                    return Err(ToolOutput::error("sight_temporal ids+depth pass was lost in flight"));
                }
                match e.gpu.settle_offscreen_within(Some(Duration::ZERO)) {
                    Ok(false) => return Ok(false),
                    Ok(true) => match e.captures.step_flight.take() {
                        Some(StepFlight::IdsDepth { target, roi, sparse, copy_color, provenances, width, height, lod_stats, streaming_waiting, .. }) => {
                            e.gpu.land_ids_depth(target, roi, sparse.as_deref(), copy_color)
                                .map(|(ids, depth, color)| IdsDepthRendered { ids, depth, color, provenances, width, height, lod_stats, streaming_waiting })
                                .map_err(|err| gpu_failure("land_ids_depth", &err, e.windowed))
                        }
                        _ => unreachable!(),
                    },
                    Err(err) => { let _ = e.captures.step_flight.take(); Err(gpu_failure("render", &err, e.windowed)) }
                }
            }
        };
        self.flying = false;
        self.warnings.extend(e.validation_warnings());
        let mut out = landed.map_err(ToolOutput::error)?;
        let pass = self.active.take().ok_or_else(|| ToolOutput::error("sight_temporal missing active pass"))?;
        let scopes = &self.session.auth.world_scopes;
        let waiting = in_scope_streaming_waiting(e, scopes, pass.camera, self.h, pass.lod, out.streaming_waiting);
        if waiting > 0 {
            self.warnings.push(Json::from(format!("{}: {} model(s) still waiting on streaming residency", pass.badge, waiting)));
        }
        let lod_histogram = if scopes.is_empty() {
            out.lod_stats.histogram
        } else {
            let allowed: Vec<bool> = out.provenances.iter().map(|p| path_in_world_scopes(scopes, &p.entity_path)).collect();
            for d in &mut out.ids { if *d > 0 && !allowed.get((*d - 1) as usize).copied().unwrap_or(false) { *d = 0; } }
            let (mut hist, mut seen) = ([0u32; 4], BTreeSet::new());
            for (p, &ok) in out.provenances.iter().zip(&allowed) {
                if !ok || p.entity_id == 0 || !seen.insert(p.entity_id) { continue; }
                if let Some(ent) = e.world.get(p.entity_id).filter(|ent| ent.model.is_some()) {
                    let lvl = e.effective_lod_for(ent, pass.camera, self.h, pass.lod).min(3);
                    hist[lvl] = hist[lvl].saturating_add(1);
                }
            }
            hist
        };
        let pbr_rgba = out.color.unwrap_or_default();
        let bytes = (pbr_rgba.len() + out.ids.len() * 4 + out.depth.len() * 4) as u64;
        let owner = e.capture_owner(&self.session);
        if let Err(err) = e.workers.room(&owner, self.call, bytes) { return Err(crate::world_error(&err)); }
        self.held.push(e.workers.hold(bytes));
        let vp = pass.camera.view_proj(out.width, out.height);
        let inv_vp = vp.inverse().unwrap_or(Mat4::IDENTITY);
        let ortho_far_m = matches!(pass.camera.projection, Projection::Ortho { .. }).then_some(ORTHO_FAR_M);
        self.captured.push((TemporalFrameInput {
            time_s: pass.time_s, width: out.width, height: out.height, pbr_rgba, draw_ids: out.ids, depth: out.depth,
            view_proj: vp.cols, inv_view_proj: inv_vp.cols, near_m: DEFAULT_NEAR_M, ortho_far_m, lod_histogram,
        }, pass.badge));
        Ok(true)
    }

    fn finish(&mut self, e: &mut Engine, reply: &Reply) -> Step {
        self.held.clear();
        let (mode, camera, cam_src, w, h) = (self.mode, self.base_camera, self.cam_src.clone(), self.w, self.h);
        let (captured, posed, mut gpu_warnings) = (std::mem::take(&mut self.captured), std::mem::take(&mut self.posed_payloads), std::mem::take(&mut self.warnings));
        let frame_count = captured.len();
        let total_bytes: u64 = captured.iter().map(|(f, _)| (f.pbr_rgba.len() + f.draw_ids.len() * 4 + f.depth.len() * 4) as u64).sum();
        let (png_path, to) = (e.next_capture_path(), Answer { reply: reply.clone(), call: self.call });

        e.offload_capture_made(
            &self.session, to, total_bytes,
            move || {
                let frames: Vec<TemporalFrameInput> = captured.iter().map(|(f, _)| f.clone()).collect();
                let (report_json, passed) = match mode {
                    TemporalMode::Orbit => { let r = audit_temporal_orbit(&frames, &TemporalOrbitConfig::default()); (r.to_json(), r.passed) }
                    TemporalMode::Motion => {
                        let posed_pts: Option<Vec<Vec<[f32; 3]>>> = (!posed.is_empty()).then(|| posed.iter().map(|p| {
                            let (local, _) = extract_posed_positions_and_normals(&p.built, p.lod, p.bones.as_deref(), p.morph_weights.as_deref());
                            local.into_iter().map(|pt| { let wp = p.world_xform.transform_point(Vec3::new(pt[0], pt[1], pt[2])); [wp.x, wp.y, wp.z] }).collect()
                        }).collect());
                        let r = audit_temporal_motion(&frames, posed_pts.as_deref(), &TemporalMotionConfig::default());
                        (r.to_json(), r.passed)
                    }
                    TemporalMode::LodSweep => { let r = audit_temporal_lod_sweep(&frames, &TemporalLodConfig::default()); (r.to_json(), r.passed) }
                };
                (compose_temporal_filmstrip(&captured, w, h), (report_json, passed))
            },
            png_path, "sight_temporal",
            move |(report, passed), png_bytes, saved, warnings| {
                let mut out = Json::obj([
                    ("mode", Json::from(mode.as_str())), ("frames", Json::from(frame_count)),
                    ("tile_size", Json::arr([Json::from(w), Json::from(h)])), ("camera", camera.to_json()),
                    ("camera_source", cam_src), ("passed", Json::Bool(passed)), ("report", report),
                    ("image", Json::obj([("path", saved.map_or(Json::Null, |p| Json::from(p.display().to_string())))])),
                ]);
                gpu_warnings.extend(warnings);
                if !gpu_warnings.is_empty() { out.set("warnings", Json::Arr(gpu_warnings)); }
                ToolOutput { content: vec![Content::Image { mime_type: "image/png".into(), data_base64: base64::encode(&png_bytes) }, Content::Text(out.to_string())], is_error: false }
            },
        );
        Step::Handed
    }
}

impl StepJob for SightTemporalJob {
    fn kind(&self) -> &'static str { "sight_temporal" }
    fn on_gpu(&self) -> bool { self.flying }

    fn step(&mut self, e: &mut Engine, reply: &Reply) -> Step {
        if self.flying {
            return match self.poll_flight(e) { Ok(true) => Step::More, Ok(false) => Step::Wait, Err(out) => Step::Done(out) };
        }
        match self.poll_lod_residency(e) { Ok(false) => return Step::Wait, Err(out) => return Step::Done(out), Ok(true) => {} }
        if self.pin.is_none() && !self.queue.is_empty() && !e.offscreen_slot_free() { return Step::Wait; }
        match self.check_or_pin(e) { Ok(false) => return Step::More, Err(out) => return Step::Done(out), Ok(true) => {} }
        if !self.queue.is_empty() {
            return match self.submit_next(e) { Ok(true) => Step::More, Ok(false) => Step::Wait, Err(out) => Step::Done(out) };
        }
        self.finish(e, reply)
    }

    fn on_end(&mut self, e: &mut Engine, _how: Ended) {
        self.held.clear(); self.queue.clear(); self.warnings.clear(); self.flying = false;
        self.ids_slot = Rc::default();
        e.poll_dead_step_flight();
    }
}

fn orbit_camera_azimuth(base: Camera, deg: f32) -> Camera {
    let off = base.eye - base.target;
    if !off.x.is_finite() || !off.y.is_finite() || !off.z.is_finite() { return base; }
    let (s, c) = deg.to_radians().sin_cos();
    Camera { eye: base.target + Vec3::new(off.x * c + off.z * s, off.y, -off.x * s + off.z * c), ..base }
}

fn in_scope_streaming_waiting(e: &Engine, scopes: &[String], camera: Camera, h: u32, lod: Option<usize>, global_waiting: usize) -> usize {
    if global_waiting == 0 || scopes.is_empty() { return global_waiting; }
    let mut count = 0usize;
    for ent in e.world.entities() {
        if !ent.shown() || ent.model.is_none() || !path_in_world_scopes(scopes, &e.world.path_of(ent.id)) { continue; }
        let Some(bid) = ent.resolved_model().and_then(|r| e.models.by_handle.get(r.handle as usize).copied().flatten()) else { continue; };
        if e.models.failed.contains_key(&bid) { continue; }
        let wanted = e.models.lod_of(ent, camera.eye, camera.fov_y_deg, h, lod).map_or(0, |(v, _, _)| v);
        if e.models.uploaded.get(&bid).is_none_or(|gm| gm.resident_from > wanted) { count += 1; }
    }
    count.min(global_waiting)
}

fn max_visible_in_scope_lods(e: &Engine, scopes: &[String]) -> usize {
    let lib = e.library.lock();
    let mut max_lods = 1usize;
    for ent in e.world.entities() {
        if !ent.shown() || ent.model.is_none() || !path_in_world_scopes(scopes, &e.world.path_of(ent.id)) { continue; }
        if let Some(built) = ent.resolved_model().and_then(|r| lib.built(r.handle)) {
            max_lods = max_lods.max(built.model.lods.len());
        }
    }
    max_lods.clamp(1, 4)
}

fn compose_temporal_filmstrip(captured: &[(TemporalFrameInput, String)], w: u32, h: u32) -> (u32, u32, Vec<u8>) {
    if captured.is_empty() || w == 0 || h == 0 { return (1, 1, vec![16, 18, 24, 255]); }
    let picks: Vec<usize> = if captured.len() <= 3 { (0..captured.len()).collect() } else { vec![0, captured.len() / 2, captured.len() - 1] };
    let (pad, row_bytes) = (2u32, (w as usize).saturating_mul(4));
    let out_w = w.saturating_mul(picks.len() as u32).saturating_add(pad.saturating_mul(picks.len().saturating_sub(1) as u32));
    let mut canvas = Canvas::new(out_w, h, [16, 18, 24, 255]);
    for (slot, &idx) in picks.iter().enumerate() {
        let (ref frame, ref badge) = captured[idx];
        let ox = (slot as u32) * (w + pad);
        if frame.pbr_rgba.len() >= row_bytes.saturating_mul(h as usize) {
            for y in 0..h as usize {
                let dst = (y * out_w as usize + ox as usize) * 4;
                canvas.rgba[dst..dst + row_bytes].copy_from_slice(&frame.pbr_rgba[y * row_bytes..(y + 1) * row_bytes]);
            }
        }
        canvas.draw_label_badge(ox as i32 + 4, 4, badge, [242, 245, 252, 255], [10, 12, 18, 220]);
    }
    (canvas.width, canvas.height, canvas.rgba)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orbit_camera_preserves_radius_and_height() {
        let base = Camera::new(Vec3::new(0.0, 1.5, 3.0), Vec3::new(0.0, 1.5, 0.0), 45.0);
        let rot = orbit_camera_azimuth(base, 90.0);
        assert!((rot.eye.x - 3.0).abs() < 1e-4 && (rot.eye.y - 1.5).abs() < 1e-4 && rot.eye.z.abs() < 1e-4);
        assert!(((rot.eye - rot.target).length() - 3.0).abs() < 1e-4);
    }
}
