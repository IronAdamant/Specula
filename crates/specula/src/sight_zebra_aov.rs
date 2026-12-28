//! Async 2-pass Class-A Zebra Stripes / Isophote / Multi-Scale Curvature [`StepJob`] for
//! `sight_aov preset="zebra_curvature"` (`S7-1`).
//!
//! Queues strictly 2 non-blocking GPU passes (`IdsDepth`, `GeoNormals`) with `ensure_form_ready`,
//! `offscreen_slot_free`, 5-tuple mutation pinning (`Pin5`, aborting with
//! `world_reloaded_during_capture` on `world_generation` change), `world_scopes` + out-of-scope
//! `DrawProvenance` scrubbing in `finish`, finite non-degenerate camera validation in `spawn`,
//! worker byte accounting, and `on_end` dead-flight cleanup. Offloads 3-panel PNG composition
//! (`H-ZEBRA | V/45 ISOPHOTE | CURVATURE KINK HEATMAP`) and metrics onto
//! [`Engine::offload_capture_made`]. Zero GPU stalls, zero `fs::*`, zero `unsafe`, zero prints.

use std::collections::VecDeque;
use std::rc::Rc;
use std::time::{Duration, Instant};

use specula_core::math::Mat4;
use specula_core::{base64, Json};
use specula_gpu::FormView;
use specula_protocol::{Content, SessionInfo, ToolOutput};
use specula_sight::passes::zebra_isophote::{render_zebra_isophote_sheet, ZebraIsophoteConfig};
use specula_sight::Projection as SightProjection;

use crate::authority::path_in_world_scopes;
use crate::capture::flight::{IdsDepthRendered, IdsDepthTile, StepFlight, StepTile};
use crate::capture::{gpu_failure, Answer, Rendered, Submitted, ViewOpts};
use crate::jobs::Reply;
use crate::sight::{Camera, Projection, NEAR, ORTHO_FAR};
use crate::sight_lab_tools::AovSpec;
use crate::sight_overlay as ov;
use crate::sight_probe::DrawProvenance;
use crate::steps::{Ended, Step, StepJob, StepStart};
use crate::workers::Held;
use crate::Engine;

type Pin5 = (u64, u64, u64, u64, u64);

#[derive(Clone, Copy)]
enum ZebraPass { IdsDepth, GeoNormals }
#[derive(Clone, Copy, PartialEq, Eq)]
enum Flying { None, View, IdsDepth }

/// Validates that `camera` has finite coordinates, `eye != target`, and finite projection bounds.
pub(crate) fn validate_zebra_camera(camera: &Camera) -> Result<(), String> {
    let fin = |v: specula_core::math::Vec3| v.x.is_finite() && v.y.is_finite() && v.z.is_finite();
    if !fin(camera.eye) || !fin(camera.target) || !camera.roll_deg.is_finite() {
        return Err("zebra_curvature requires finite camera 'eye', 'target', and 'roll_deg'".into());
    }
    let dist = (camera.eye - camera.target).length();
    if !dist.is_finite() || dist <= 1e-6 {
        return Err("zebra_curvature requires distinct finite camera 'eye' and 'target'".into());
    }
    match camera.projection {
        Projection::Perspective if !camera.fov_y_deg.is_finite() || camera.fov_y_deg <= 0.0 || camera.fov_y_deg >= 180.0 => Err("zebra_curvature requires finite 'fov_y_deg' in (0, 180)".into()),
        Projection::Ortho { height_m } if !height_m.is_finite() || height_m <= 0.0 => Err("zebra_curvature requires positive finite ortho 'height_m'".into()),
        _ => Ok(()),
    }
}

/// Scrubs out-of-scope `DrawProvenance` entries and zeroes their `draw_ids` against `world_scopes`.
pub(crate) fn scrub_scoped_provenances(scopes: &[String], provs: Vec<DrawProvenance>, draw_ids: &mut [u32]) -> Vec<DrawProvenance> {
    if scopes.is_empty() { return provs; }
    let (mut allowed, mut scrubbed) = (Vec::with_capacity(provs.len()), Vec::with_capacity(provs.len()));
    for pr in provs {
        let ok = path_in_world_scopes(scopes, &pr.entity_path);
        allowed.push(ok);
        scrubbed.push(if ok { pr } else {
            DrawProvenance { draw_index: pr.draw_index, entity_id: 0, entity_path: String::new(), part_idx: 0, part_name: String::new(), material_name: String::new(), provenance_prefix: String::new(), world_xform: Mat4::IDENTITY }
        });
    }
    for d in draw_ids.iter_mut() {
        if *d > 0 && !allowed.get((*d - 1) as usize).copied().unwrap_or(false) { *d = 0; }
    }
    scrubbed
}

fn classify_zebra_draw_ids(provs: &[DrawProvenance]) -> (Vec<u32>, Vec<u32>) {
    let (mut hair_beard, mut lashes) = (Vec::new(), Vec::new());
    for p in provs {
        if p.entity_path.is_empty() { continue; }
        let ((pn, mn), did) = ((p.part_name.to_ascii_lowercase(), p.material_name.to_ascii_lowercase()), (p.draw_index + 1) as u32);
        if pn.contains("lash") || mn.contains("lash") { lashes.push(did); }
        else if !pn.contains("skin") && !mn.contains("skin")
            && ["hair", "beard", "mustache", "brow", "pilus", "crinis", "crown", "foliage", "cards"].iter().any(|k| pn.contains(k) || mn.contains(k))
        { hair_beard.push(did); }
    }
    (hair_beard, lashes)
}

fn to_sight_projection(camera: &Camera) -> SightProjection {
    match camera.projection {
        Projection::Perspective => SightProjection::Perspective { fov_y_deg: camera.fov_y_deg, near: NEAR, far: 1000.0 },
        Projection::Ortho { height_m } => SightProjection::Ortho { half_height: height_m * 0.5, near: NEAR, far: ORTHO_FAR },
    }
}

pub(crate) struct SightZebraAov {
    camera: Camera, cam_src: Json, w: u32, h: u32, roi: Option<[u32; 4]>, include_ui: bool, lod: Option<usize>,
    time_s: f64, explicit_time: bool, session: SessionInfo, call: u64,
    queue: VecDeque<ZebraPass>, active_pass: Option<ZebraPass>, flying: Flying,
    view_slot: Rc<StepTile>, ids_slot: Rc<IdsDepthTile>, pin_tick: bool, pin: Option<Pin5>, retries: u8, residency_polls: u16,
    held: Vec<Held>, warnings: Vec<Json>, ids: Vec<u32>, depth: Vec<f32>, provs: Vec<DrawProvenance>,
    geo_normals: Vec<u8>,
}

impl SightZebraAov {
    pub(crate) fn spawn(e: &mut Engine, spec: AovSpec, session: &SessionInfo, call: u64, reply: Reply, deadline: Instant) {
        let (camera, cam_src, _) = match e.frame_camera(&spec.frame, session) { Ok(v) => v, Err(out) => { let _ = reply.send(out); return; } };
        if let Err(msg) = validate_zebra_camera(&camera) { let _ = reply.send(ToolOutput::error(msg)); return; }
        let time_s = spec.frame.time_s.map_or_else(|| e.time_s(), f64::from);
        let mut job = Self {
            camera, cam_src, w: spec.frame.width, h: spec.frame.height, roi: spec.roi, include_ui: spec.frame.include_ui,
            lod: spec.frame.lod, time_s, explicit_time: spec.frame.time_s.is_some(),
            session: session.clone(), call, queue: VecDeque::new(), active_pass: None, flying: Flying::None,
            view_slot: Rc::default(), ids_slot: Rc::default(), pin_tick: false, pin: None, retries: 0, residency_polls: 0,
            held: Vec::new(), warnings: Vec::new(), ids: Vec::new(), depth: Vec::new(), provs: Vec::new(), geo_normals: Vec::new(),
        };
        job.rebuild_passes();
        let start = StepStart { owner: e.capture_owner(session), session: session.id.clone(), call, reply, deadline, class: crate::schedule::Class::Render };
        e.step_job(start, Box::new(job));
    }

    fn rebuild_passes(&mut self) {
        self.queue.clear(); self.held.clear(); self.warnings.clear(); self.residency_polls = 0;
        self.ids.clear(); self.depth.clear(); self.provs.clear(); self.geo_normals.clear();
        self.queue.extend([ZebraPass::IdsDepth, ZebraPass::GeoNormals]);
    }

    fn ensure_form_ready(&self, e: &mut Engine) -> Result<bool, ToolOutput> {
        let v = e.gpu.pipeline_variants();
        if let Some(f) = v.failed.as_ref().filter(|f| f.form && !v.form) {
            let mut j = Json::parse(&gpu_failure("form_pipelines", &f.error, e.windowed)).unwrap_or(Json::Null);
            j.set("pipeline", Json::from(f.pipeline.as_str()));
            e.gpu.retry_failed_variants();
            return Err(ToolOutput::error(j.to_string()));
        }
        if !v.form { e.gpu.request_form_pipelines(); return Ok(false); }
        Ok(true)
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
                    return Err(ToolOutput::error(Json::obj([("error", Json::from("world_reloaded_during_capture")), ("message", Json::from("world_load replaced the world during zebra_curvature capture"))]).to_string()));
                }
                if self.retries < 1 {
                    self.retries += 1; self.pin = None;
                    if !self.explicit_time { self.time_s = e.time_s(); }
                    self.rebuild_passes();
                    return Ok(false);
                }
                Err(ToolOutput::error(Json::obj([("error", Json::from("world_mutated_during_capture")), ("message", Json::from("world or presentation state changed across passes during zebra_curvature"))]).to_string()))
            }
        }
    }

    fn submit_next(&mut self, e: &mut Engine) -> Result<bool, ToolOutput> {
        if !e.offscreen_slot_free() { return Ok(false); }
        let Some(pass) = self.queue.pop_front() else { return Ok(true) };
        match pass {
            ZebraPass::IdsDepth => {
                e.render_ids_depth_submit(self.camera, self.w, self.h, self.include_ui, self.lod, self.time_s, None, None, [0, 0, self.w, self.h], None, false, Rc::downgrade(&self.ids_slot)).map_err(ToolOutput::error)?;
                self.active_pass = Some(pass); self.flying = Flying::IdsDepth;
            }
            ZebraPass::GeoNormals => {
                let _ = e.stream_capture(&[(self.camera, self.w, self.h, self.lod)]);
                let none = ov::Spec::default();
                let opts = ViewOpts { include_ui: self.include_ui, lod: self.lod, time_s: self.time_s, overlays: &none, caption: None, ids: false, fill: None, hud: false };
                let prev = e.captures.form.replace((FormView::GeoNormals, 1.0));
                let res = e.render_view_submit(self.camera, self.w, self.h, &opts);
                e.captures.form = prev;
                self.active_pass = Some(pass);
                match res.map_err(ToolOutput::error)? {
                    Submitted::Done(r) => *self.view_slot.borrow_mut() = Some(Ok(*r)),
                    Submitted::Flying(v) => e.captures.step_flight = Some(StepFlight::View(Rc::downgrade(&self.view_slot), v)),
                }
                self.flying = Flying::View;
            }
        }
        Ok(true)
    }

    fn poll_flight(&mut self, e: &mut Engine) -> Result<bool, ToolOutput> {
        match self.flying {
            Flying::None => Ok(true),
            Flying::View => {
                let landed: Result<Rendered, String> = match self.view_slot.borrow_mut().take() {
                    Some(r) => r,
                    None => {
                        if !e.captures.step_flight.as_ref().is_some_and(|sf| sf.is_view_slot(&self.view_slot)) {
                            return Err(ToolOutput::error("zebra_curvature view pass was lost in flight"));
                        }
                        match e.gpu.settle_offscreen_within(Some(Duration::ZERO)) {
                            Ok(false) => return Ok(false),
                            Ok(true) => match e.captures.step_flight.take() { Some(StepFlight::View(_, v)) => e.render_view_land(*v), _ => unreachable!() },
                            Err(err) => { let _ = e.captures.step_flight.take(); Err(gpu_failure("render", &err, e.windowed)) }
                        }
                    }
                };
                self.flying = Flying::None; self.warnings.extend(e.validation_warnings());
                let rgba = landed.map_err(ToolOutput::error)?.rgba;
                self.hold_bytes(e, rgba.len() as u64)?;
                if matches!(self.active_pass.take(), Some(ZebraPass::GeoNormals)) { self.geo_normals = rgba; }
                Ok(true)
            }
            Flying::IdsDepth => {
                let landed: Result<IdsDepthRendered, String> = match self.ids_slot.borrow_mut().take() {
                    Some(r) => r,
                    None => {
                        if !e.captures.step_flight.as_ref().is_some_and(|sf| sf.is_ids_depth_slot(&self.ids_slot)) {
                            return Err(ToolOutput::error("zebra_curvature ids+depth pass was lost in flight"));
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
                self.flying = Flying::None; self.warnings.extend(e.validation_warnings());
                let out = landed.map_err(ToolOutput::error)?;
                self.hold_bytes(e, (out.ids.len() * 4 + out.depth.len() * 4) as u64)?;
                self.ids = out.ids; self.depth = out.depth; self.provs = out.provenances; self.active_pass = None;
                Ok(true)
            }
        }
    }

    fn hold_bytes(&mut self, e: &mut Engine, bytes: u64) -> Result<(), ToolOutput> {
        let owner = e.capture_owner(&self.session);
        if let Err(err) = e.workers.room(&owner, self.call, bytes) { return Err(crate::world_error(&err)); }
        self.held.push(e.workers.hold(bytes));
        Ok(())
    }

    fn finish(&mut self, e: &mut Engine, reply: &Reply) -> Step {
        self.held.clear();
        let (mut gpu_warnings, scopes) = (std::mem::take(&mut self.warnings), self.session.auth.world_scopes.clone());
        let (mut draw_ids, raw_provs) = (std::mem::take(&mut self.ids), std::mem::take(&mut self.provs));
        let provs = scrub_scoped_provenances(&scopes, raw_provs, &mut draw_ids);
        let (hair_beard_draw_ids, lash_draw_ids) = classify_zebra_draw_ids(&provs);
        let (depth, geo_normals) = (std::mem::take(&mut self.depth), std::mem::take(&mut self.geo_normals));
        let (camera, mut cam_src, w, h, roi) = (self.camera, self.cam_src.clone(), self.w, self.h, self.roi);
        if !scopes.is_empty() {
            if let Json::Obj(fields) = &mut cam_src {
                if let Some((_, Json::Obj(f_fields))) = fields.iter_mut().find(|(k, _)| k == "framing") {
                    if let Some((_, Json::Arr(excl))) = f_fields.iter_mut().find(|(k, _)| k == "excluded") {
                        excl.retain(|entry| entry.get("path").and_then(Json::as_str).is_some_and(|p| path_in_world_scopes(&scopes, p)));
                    }
                }
            }
        }
        let inv_cols = camera.view_proj(w, h).inverse().unwrap_or(Mat4::IDENTITY).cols;
        let cfg = ZebraIsophoteConfig {
            eye: [camera.eye.x, camera.eye.y, camera.eye.z], target: [camera.target.x, camera.target.y, camera.target.z],
            projection: to_sight_projection(&camera), roi, hair_beard_draw_ids, lash_draw_ids, ..Default::default()
        };
        let total_bytes = (geo_normals.len() + draw_ids.len() * 4 + depth.len() * 4) as u64
            + u64::from(w).saturating_mul(3).saturating_mul(u64::from(h) + 22).saturating_mul(4);
        let (png_path, to) = (e.next_capture_path(), Answer { reply: reply.clone(), call: self.call });
        e.offload_capture_made(
            &self.session, to, total_bytes,
            move || {
                let (c, mut rep) = render_zebra_isophote_sheet(w, h, &geo_normals, &depth, Some(&draw_ids), &inv_cols, &cfg, "ZEBRA / ISOPHOTE / CURVATURE");
                if rep.evaluated_px == 0 && !rep.failures.iter().any(|f| f.contains("insufficient_subject_coverage")) {
                    rep.passed = false;
                    rep.failures.push("insufficient_subject_coverage: evaluated_px == 0".into());
                }
                ((c.width, c.height, c.rgba), rep)
            },
            png_path, "sight_zebra_aov",
            move |rep, png_bytes, saved, warnings| {
                let mut out = Json::obj([
                    ("preset", Json::from("zebra_curvature")), ("tile_size", Json::arr([Json::from(w), Json::from(h)])),
                    ("passed", Json::Bool(rep.passed)), ("zebra", rep.to_json()),
                    ("failures", Json::arr(rep.failures.iter().map(|s| Json::from(s.as_str())))),
                    ("camera", camera.to_json()), ("camera_source", cam_src),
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

impl StepJob for SightZebraAov {
    fn kind(&self) -> &'static str { "sight_zebra_aov" }
    fn on_gpu(&self) -> bool { self.flying != Flying::None }

    fn step(&mut self, e: &mut Engine, reply: &Reply) -> Step {
        if self.flying != Flying::None {
            return match self.poll_flight(e) { Ok(true) => Step::More, Ok(false) => Step::Wait, Err(out) => Step::Done(out) };
        }
        match self.ensure_form_ready(e) { Ok(false) => return Step::Wait, Err(out) => return Step::Done(out), Ok(true) => {} }
        if self.pin.is_none() && !self.queue.is_empty() {
            e.capture_sync();
            let waiting = e.stream_capture(&[(self.camera, self.w, self.h, self.lod)]);
            if waiting > 0 && self.residency_polls < 120 {
                self.residency_polls += 1;
                return Step::Wait;
            }
            if waiting > 0 && self.residency_polls == 120 {
                self.residency_polls = 121;
                self.warnings.push(Json::from("streaming_residency_timeout: proceeding with partially resident LODs"));
            }
            if !e.offscreen_slot_free() { return Step::Wait; }
        }
        match self.check_or_pin(e) { Ok(false) => return Step::More, Err(out) => return Step::Done(out), Ok(true) => {} }
        if !self.queue.is_empty() {
            return match self.submit_next(e) { Ok(true) => Step::More, Ok(false) => Step::Wait, Err(out) => Step::Done(out) };
        }
        self.finish(e, reply)
    }

    fn on_end(&mut self, e: &mut Engine, _how: Ended) {
        self.held.clear(); self.queue.clear(); self.warnings.clear(); self.flying = Flying::None;
        self.view_slot = Rc::default(); self.ids_slot = Rc::default();
        e.poll_dead_step_flight();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use specula_core::math::Vec3;

    #[test]
    fn zebra_camera_and_scope_scrubbing_enforce_invariants() {
        assert!(validate_zebra_camera(&Camera::new(Vec3::ZERO, Vec3::ZERO, 40.0)).is_err());
        assert!(validate_zebra_camera(&Camera::new(Vec3::new(f32::NAN, 1.0, 2.0), Vec3::ZERO, 40.0)).is_err());
        assert!(validate_zebra_camera(&Camera::new(Vec3::new(0.0, 1.0, 2.0), Vec3::ZERO, 0.0)).is_err());
        assert!(validate_zebra_camera(&Camera::new(Vec3::new(0.0, 1.0, 2.0), Vec3::ZERO, 35.0)).is_ok());
        assert!(validate_zebra_camera(&Camera::view_2d(0.0, 0.0, 2.0)).is_ok());
        let mk = |i: usize, path: &str, mat: &str| DrawProvenance { draw_index: i, entity_id: (i + 1) as u64, entity_path: path.into(), part_idx: 0, part_name: mat.into(), material_name: mat.into(), provenance_prefix: "recipe".into(), world_xform: Mat4::IDENTITY };
        let mut ids = vec![1, 2, 0, 2];
        let scrubbed = scrub_scoped_provenances(&["/allowed".into()], vec![mk(0, "/allowed/hero", "skin"), mk(1, "/secret/boss", "hair_cards")], &mut ids);
        assert_eq!(ids, vec![1, 0, 0, 0]);
        assert!(scrubbed[1].entity_path.is_empty() && scrubbed[1].material_name.is_empty());
        assert_eq!(classify_zebra_draw_ids(&scrubbed), (Vec::new(), Vec::new()));
    }
}
