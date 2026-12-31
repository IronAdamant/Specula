//! Async 3-angle multi-light stress sweep [`StepJob`] for `sight_aov preset="lighting_sweep"` (`S6-6`).
//!
//! Computes 3 camera-basis sun directions pointing **towards** the light (`front_key`, `grazing_rim`,
//! `overhead_noon`), runs 5 non-blocking GPU passes (`IdsDepth`, `GeoNormals`, and 3 transient
//! `EnvOverride` PBR passes via [`Engine::render_view_submit_with_env`]) with `offscreen_slot_free()`
//! serialization and 5-tuple mutation pinning, then offloads 3×1 labeled sheet composition and
//! per-light contrast/shadow/ridge metrics onto [`Engine::offload_capture_made`].
//! Zero `World` mutation, zero synchronous GPU stalls, zero `fs::*`/`png::encode` on engine thread.

use std::collections::VecDeque;
use std::rc::Rc;
use std::time::{Duration, Instant};

use specula_core::math::{Mat4, Vec3};
use specula_core::Json;
use specula_gpu::FormView;
use specula_protocol::{SessionInfo, ToolOutput};
use specula_sight::passes::lit_shelf::{audit_lit_shadow_shelf, LitShelfConfig};
use specula_sight::passes::semantic_optical::{apply_pass2_fringe_exclusion, classify_part};
use specula_sight::passes::surface_continuity::{audit_surface_continuity, SurfaceContinuityConfig};
use specula_sight::raster::Canvas;

use crate::authority::path_in_world_scopes;
use crate::capture::flight::{EnvOverride, IdsDepthRendered, IdsDepthTile, StepFlight, StepTile};
use crate::capture::{gpu_failure, Answer, Rendered, Submitted, ViewOpts};
use crate::jobs::Reply;
use crate::sight::Camera;
use crate::sight_compact::{shape_sight_output, ResolvedSightOutput};
use crate::sight_lab_tools::AovSpec;
use crate::sight_overlay as ov;
use crate::sight_probe::DrawProvenance;
use crate::sight_zebra_aov::{classify_zebra_draw_ids, collect_exempt_crease_payloads, rasterize_exempt_crease_mask};
use crate::steps::{Ended, Step, StepJob, StepStart};
use crate::workers::Held;
use crate::Engine;

type Pin5 = (u64, u64, u64, u64, u64);
const MAX_GRAZING_RIDGE_RATIO: f32 = 2.8;
const MIN_GRAZING_RIDGE_GRAD: f32 = 0.06;
const MAX_OVERHEAD_SHELF_RATIO: f32 = 3.2;
const MIN_OVERHEAD_SHELF_GRAD: f32 = 0.065;

/// Descriptor for one lighting sweep pass in camera basis.
#[derive(Clone, Debug)]
pub(crate) struct SweepLightConfig {
    pub name: &'static str, pub label: &'static str, pub az_deg: f32, pub el_deg: f32,
    pub sun_dir: [f32; 3], pub cam_right: [f32; 3], pub cam_up: [f32; 3], pub cam_back: [f32; 3],
    pub env: EnvOverride,
}

/// Computes the 3 camera-basis stress sun vectors (pointing **towards** the sun, matching
/// `specula_gpu::Environment::sun_direction`), guarding `eye == target`, top-down/nadir, and `roll_deg`.
pub(crate) fn compute_sweep_lights(camera: &Camera) -> Result<[SweepLightConfig; 3], String> {
    let diff = camera.eye - camera.target;
    let dist = diff.length();
    if !dist.is_finite() || dist <= 1e-6 { return Err("lighting_sweep requires distinct finite camera 'eye' and 'target'".into()); }
    let back = diff * (1.0 / dist);
    let up_ref = if back.dot(Vec3::Y).abs() > 0.999 { Vec3::new(0.0, 0.0, -1.0) } else { Vec3::Y };
    let right0 = up_ref.cross(back).normalize();
    let up0 = back.cross(right0).normalize();
    let (right, up) = if camera.roll_deg.is_finite() && camera.roll_deg != 0.0 {
        let (s, c) = camera.roll_deg.to_radians().sin_cos(); (right0 * c - up0 * s, up0 * c + right0 * s)
    } else { (right0, up0) };
    let mk = |name, label, az_deg: f32, el_deg: f32, sun_i, amb_i| {
        let ((s_az, c_az), (s_el, c_el)) = (az_deg.to_radians().sin_cos(), el_deg.to_radians().sin_cos());
        let u = ((back * c_az + right * s_az) * c_el + up * s_el).normalize();
        let sun_dir = [u.x, u.y, u.z];
        SweepLightConfig {
            name, label, az_deg, el_deg, sun_dir,
            cam_right: [right.x, right.y, right.z], cam_up: [up.x, up.y, up.z], cam_back: [back.x, back.y, back.z],
            env: EnvOverride { sun_direction: Some(sun_dir), sun_color: None, sun_intensity: Some(sun_i), ambient_intensity: Some(amb_i), force_shadows: Some(true), drop_point_lights: true, drop_gi: true },
        }
    };
    Ok([mk("front_key", "FRONT KEY +28/32", 28.0, 32.0, 2.8, 0.25), mk("grazing_rim", "GRAZING RIM +78/14", 78.0, 14.0, 3.2, 0.12), mk("overhead_noon", "OVERHEAD NOON +10/78", 10.0, 78.0, 3.0, 0.18)])
}

#[derive(Clone, Copy)]
enum SweepPass { IdsDepth, GeoNormals, Lit(usize) }
#[derive(Clone, Copy, PartialEq, Eq)]
enum Flying { None, View, IdsDepth }

pub(crate) struct SightLightingSweep {
    camera: Camera, cam_src: Json, w: u32, h: u32, roi: Option<[u32; 4]>, exempt_crease_loops: Vec<String>, include_ui: bool, lod: Option<usize>,
    time_s: f64, explicit_time: bool, lights: [SweepLightConfig; 3], session: SessionInfo, call: u64,
    queue: VecDeque<SweepPass>, active_pass: Option<SweepPass>, flying: Flying,
    view_slot: Rc<StepTile>, ids_slot: Rc<IdsDepthTile>, pin_tick: bool, pin: Option<Pin5>, retries: u8, residency_polls: u16,
    held: Vec<Held>, warnings: Vec<Json>, ids: Vec<u32>, depth: Vec<f32>, provs: Vec<DrawProvenance>,
    geo_normals: Vec<u8>, lit_tiles: [Vec<u8>; 3], resolved: ResolvedSightOutput,
}

impl SightLightingSweep {
    pub(crate) fn spawn(e: &mut Engine, spec: AovSpec, session: &SessionInfo, call: u64, reply: Reply, deadline: Instant) {
        let resolved = e.resolve_sight_output(spec.output, session);
        let (camera, cam_src, _) = match e.resolve_sight_camera(&spec.frame, spec.camera_focus.as_ref(), session) { Ok(v) => v, Err(out) => { let _ = reply.send(out); return; } };
        let lights = match compute_sweep_lights(&camera) { Ok(l) => l, Err(msg) => { let _ = reply.send(ToolOutput::error(msg)); return; } };
        let time_s = spec.frame.time_s.map_or_else(|| e.time_s(), f64::from);
        let mut job = Self {
            camera, cam_src, w: spec.frame.width, h: spec.frame.height, roi: spec.roi, exempt_crease_loops: spec.exempt_crease_loops, include_ui: spec.frame.include_ui,
            lod: spec.frame.lod, time_s, explicit_time: spec.frame.time_s.is_some(), lights,
            session: session.clone(), call, queue: VecDeque::new(), active_pass: None, flying: Flying::None,
            view_slot: Rc::default(), ids_slot: Rc::default(), pin_tick: false, pin: None, retries: 0, residency_polls: 0,
            held: Vec::new(), warnings: Vec::new(), ids: Vec::new(), depth: Vec::new(), provs: Vec::new(),
            geo_normals: Vec::new(), lit_tiles: [Vec::new(), Vec::new(), Vec::new()], resolved,
        };
        job.rebuild_passes();
        let start = StepStart { owner: e.capture_owner(session), session: session.id.clone(), call, reply, deadline, class: crate::schedule::Class::Render };
        e.step_job(start, Box::new(job));
    }

    fn rebuild_passes(&mut self) {
        self.queue.clear(); self.held.clear(); self.warnings.clear(); self.residency_polls = 0;
        self.ids.clear(); self.depth.clear(); self.provs.clear(); self.geo_normals.clear();
        for t in &mut self.lit_tiles { t.clear(); }
        self.queue.extend([SweepPass::IdsDepth, SweepPass::GeoNormals, SweepPass::Lit(0), SweepPass::Lit(1), SweepPass::Lit(2)]);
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
                    return Err(ToolOutput::error(Json::obj([("error", Json::from("world_reloaded_during_capture")), ("message", Json::from("world_load replaced the world during lighting_sweep capture"))]).to_string()));
                }
                if self.retries < 1 {
                    self.retries += 1; self.pin = None;
                    if !self.explicit_time { self.time_s = e.time_s(); }
                    self.rebuild_passes();
                    return Ok(false);
                }
                Err(ToolOutput::error(Json::obj([("error", Json::from("world_mutated_during_capture")), ("message", Json::from("world or presentation state changed across passes during lighting_sweep"))]).to_string()))
            }
        }
    }

    fn submit_next(&mut self, e: &mut Engine) -> Result<bool, ToolOutput> {
        if !e.offscreen_slot_free() { return Ok(false); }
        let Some(pass) = self.queue.pop_front() else { return Ok(true) };
        let none = ov::Spec::default();
        let opts = ViewOpts { include_ui: self.include_ui, lod: self.lod, time_s: self.time_s, overlays: &none, caption: None, ids: false, fill: None, hud: false };
        match pass {
            SweepPass::IdsDepth => {
                e.render_ids_depth_submit(self.camera, self.w, self.h, self.include_ui, self.lod, self.time_s, None, None, [0, 0, self.w, self.h], None, false, Rc::downgrade(&self.ids_slot)).map_err(ToolOutput::error)?;
                self.active_pass = Some(pass); self.flying = Flying::IdsDepth;
            }
            SweepPass::GeoNormals => {
                let _ = e.stream_capture(&[(self.camera, self.w, self.h, self.lod)]);
                let prev = e.captures.form.replace((FormView::GeoNormals, 1.0));
                let res = e.render_view_submit(self.camera, self.w, self.h, &opts);
                e.captures.form = prev;
                self.land_submitted(e, pass, res)?;
            }
            SweepPass::Lit(idx) => {
                let _ = e.stream_capture(&[(self.camera, self.w, self.h, self.lod)]);
                let res = e.render_view_submit_with_env(self.camera, self.w, self.h, &opts, Some(self.lights[idx].env.clone()));
                self.land_submitted(e, pass, res)?;
            }
        }
        Ok(true)
    }

    fn land_submitted(&mut self, e: &mut Engine, pass: SweepPass, res: Result<Submitted, String>) -> Result<(), ToolOutput> {
        self.active_pass = Some(pass);
        match res.map_err(ToolOutput::error)? {
            Submitted::Done(r) => *self.view_slot.borrow_mut() = Some(Ok(*r)),
            Submitted::Flying(v) => e.captures.step_flight = Some(StepFlight::View(Rc::downgrade(&self.view_slot), v)),
        }
        self.flying = Flying::View;
        Ok(())
    }

    fn poll_flight(&mut self, e: &mut Engine) -> Result<bool, ToolOutput> {
        match self.flying {
            Flying::None => Ok(true),
            Flying::View => {
                let landed: Result<Rendered, String> = match self.view_slot.borrow_mut().take() {
                    Some(r) => r,
                    None => {
                        if !e.captures.step_flight.as_ref().is_some_and(|sf| sf.is_view_slot(&self.view_slot)) {
                            return Err(ToolOutput::error("lighting_sweep view pass was lost in flight"));
                        }
                        match e.gpu.settle_offscreen_within(Some(Duration::ZERO)) {
                            Ok(false) => return Ok(false),
                            Ok(true) => match e.captures.step_flight.take() { Some(StepFlight::View(_, v)) => e.render_view_land(*v), _ => unreachable!() },
                            Err(err) => { let _ = e.captures.step_flight.take(); Err(gpu_failure("render", &err, e.windowed)) }
                        }
                    }
                };
                self.flying = Flying::None;
                self.warnings.extend(e.validation_warnings());
                let rgba = landed.map_err(ToolOutput::error)?.rgba;
                self.hold_bytes(e, rgba.len() as u64)?;
                match self.active_pass.take() {
                    Some(SweepPass::GeoNormals) => self.geo_normals = rgba,
                    Some(SweepPass::Lit(i)) => self.lit_tiles[i] = rgba,
                    _ => {}
                }
                Ok(true)
            }
            Flying::IdsDepth => {
                let landed: Result<IdsDepthRendered, String> = match self.ids_slot.borrow_mut().take() {
                    Some(r) => r,
                    None => {
                        if !e.captures.step_flight.as_ref().is_some_and(|sf| sf.is_ids_depth_slot(&self.ids_slot)) {
                            return Err(ToolOutput::error("lighting_sweep ids+depth pass was lost in flight"));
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
                self.flying = Flying::None;
                self.warnings.extend(e.validation_warnings());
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
        let (mut draw_ids, provs) = (std::mem::take(&mut self.ids), std::mem::take(&mut self.provs));
        if !scopes.is_empty() {
            let allowed: Vec<bool> = provs.iter().map(|p| path_in_world_scopes(&scopes, &p.entity_path)).collect();
            for d in &mut draw_ids { if *d > 0 && !allowed.get((*d - 1) as usize).copied().unwrap_or(false) { *d = 0; } }
        }
        let (depth, geo_normals, tiles) = (std::mem::take(&mut self.depth), std::mem::take(&mut self.geo_normals), std::mem::take(&mut self.lit_tiles));
        let (camera, mut cam_src, w, h, roi, lights) = (self.camera, self.cam_src.clone(), self.w, self.h, self.roi, self.lights.clone());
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
        let (hair_beard_ids, lash_ids) = classify_zebra_draw_ids(&provs);
        let skin_ids: Vec<u32> = provs.iter()
            .filter(|p| !p.entity_path.is_empty() && classify_part(&p.part_name, &p.material_name).is_skin())
            .map(|p| (p.draw_index + 1) as u32)
            .collect();
        let exempt_loops = self.exempt_crease_loops.clone();
        let exempt_payloads = collect_exempt_crease_payloads(e, &provs, self.lod, self.time_s, &exempt_loops);
        let total_bytes: u64 = tiles.iter().map(|t| t.len() as u64).sum::<u64>()
            + geo_normals.len() as u64
            + (depth.len() * 4 + draw_ids.len() * 4) as u64
            + u64::from(w.saturating_mul(3).saturating_add(4)).saturating_mul(u64::from(h)).saturating_mul(4);
        let (png_path, to, resolved) = (e.next_capture_path(), Answer { reply: reply.clone(), call: self.call }, self.resolved);
        e.offload_capture_made(
            &self.session, to, total_bytes,
            move || {
                let exempt_mask = rasterize_exempt_crease_mask(&exempt_payloads, &provs, &camera, w, h, &depth, &draw_ids, &exempt_loops, 4);
                let mut eval_ids = apply_pass2_fringe_exclusion(w, h, &draw_ids, &hair_beard_ids, 6, &lash_ids, 4)
                    .unwrap_or_else(|| draw_ids.clone());
                if !skin_ids.is_empty() {
                    let (wu, hu) = (w as usize, h as usize);
                    let (rx0, ry0, rx1, ry1) = match roi {
                        Some([x, y, rw, rh]) => ((x as usize).min(wu), (y as usize).min(hu), (x as usize).saturating_add(rw as usize).min(wu), (y as usize).saturating_add(rh as usize).min(hu)),
                        None => (0, 0, wu, hu),
                    };
                    let (mut fg_px, mut sk_px) = (0u64, 0u64);
                    for py in ry0..ry1 {
                        for px in rx0..rx1 {
                            let d = eval_ids[py * wu + px];
                            if d != 0 { fg_px += 1; if skin_ids.contains(&d) { sk_px += 1; } }
                        }
                    }
                    if fg_px > 0 && sk_px.saturating_mul(2) >= fg_px {
                        for d in &mut eval_ids {
                            if *d != 0 && !skin_ids.contains(d) { *d = 0; }
                        }
                    }
                }
                (compose_sweep_sheet(&tiles, &lights, w, h), evaluate_sweep_matrix(w, h, roi, &tiles, &geo_normals, &depth, &eval_ids, &inv_cols, &lights, exempt_mask.as_deref()))
            },
            png_path, "sight_lighting_sweep",
            move |mut report, png_bytes, saved, warnings| {
                report.set("preset", Json::from("lighting_sweep"));
                report.set("tile_size", Json::arr([Json::from(w), Json::from(h)]));
                report.set("camera", camera.to_json());
                report.set("camera_source", cam_src);
                report.set("image", Json::obj([("path", saved.as_ref().map_or(Json::Null, |p| Json::from(p.display().to_string())))]));
                gpu_warnings.extend(warnings);
                if !gpu_warnings.is_empty() { report.set("warnings", Json::Arr(gpu_warnings)); }
                shape_sight_output("sight_lighting_sweep", report, Some(png_bytes), saved.as_deref(), resolved)
            },
        );
        Step::Handed
    }
}

impl StepJob for SightLightingSweep {
    fn kind(&self) -> &'static str { "sight_lighting_sweep" }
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

fn compose_sweep_sheet(tiles: &[Vec<u8>; 3], lights: &[SweepLightConfig; 3], w: u32, h: u32) -> (u32, u32, Vec<u8>) {
    let (pad, row_bytes) = (2u32, (w as usize).saturating_mul(4));
    let out_w = w.saturating_mul(3).saturating_add(pad * 2);
    let mut canvas = Canvas::new(out_w, h, [18, 18, 22, 255]);
    for (idx, tile) in tiles.iter().enumerate() {
        let ox = (idx as u32) * (w + pad);
        if tile.len() >= row_bytes.saturating_mul(h as usize) {
            for y in 0..h as usize {
                let dst = (y * out_w as usize + ox as usize) * 4;
                canvas.rgba[dst..dst + row_bytes].copy_from_slice(&tile[y * row_bytes..(y + 1) * row_bytes]);
            }
        }
        canvas.draw_label_badge(ox as i32 + 4, 4, lights[idx].label, [242, 245, 252, 255], [10, 12, 18, 220]);
    }
    (canvas.width, canvas.height, canvas.rgba)
}

#[allow(clippy::too_many_arguments)]
fn evaluate_sweep_matrix(
    w: u32, h: u32, roi: Option<[u32; 4]>, tiles: &[Vec<u8>; 3], geo_normals: &[u8], depth: &[f32], draw_ids: &[u32],
    inv_cols: &[[f32; 4]; 4], lights: &[SweepLightConfig; 3], exempt_mask: Option<&[bool]>,
) -> Json {
    let masked_ids: Option<Vec<u32>> = exempt_mask.map(|ex| draw_ids.iter().enumerate().map(|(i, &d)| if ex.get(i).copied().unwrap_or(false) { 0 } else { d }).collect());
    let geo_rep = audit_surface_continuity(w, h, geo_normals, depth, Some(masked_ids.as_deref().unwrap_or(draw_ids)), inv_cols, &SurfaceContinuityConfig { roi, ..Default::default() });
    let (mut entries, mut means, mut contrasts, mut grads, mut shelves, mut failures, mut all_exposed) =
        (Vec::with_capacity(3), [0.0f32; 3], [0.0f32; 3], [0.0f32; 3], [0.0f32; 3], Vec::new(), true);
    if !geo_rep.passed { failures.extend(geo_rep.failures.iter().map(|f| format!("geo_continuity: {f}"))); }
    let (mut shelf_all_ok, mut shelf_max_c, mut shelf_fails) = (true, 0.0f32, Vec::new());
    for (i, (tile, cfg)) in tiles.iter().zip(lights).enumerate() {
        let m = measure_lit_tile(w, h, roi, tile, depth, draw_ids);
        let ls = audit_lit_shadow_shelf(w, h, tile, geo_normals, depth, draw_ids, inv_cols, &LitShelfConfig {
            sun_dir: cfg.sun_dir, camera_right: cfg.cam_right, camera_up: cfg.cam_up, camera_back: Some(cfg.cam_back), roi,
            exempt_mask: exempt_mask.map(<[bool]>::to_vec), ..Default::default()
        });
        shelf_all_ok &= ls.passed; shelf_max_c = shelf_max_c.max(ls.max_geo_shelf_contrast);
        if !ls.passed { shelf_fails.extend(ls.failures.iter().map(|f| format!("{}: {f}", cfg.name))); }
        means[i] = m.luma_mean; contrasts[i] = m.contrast; grads[i] = m.ridge_grad_p95; shelves[i] = m.shelf_grad_p95;
        if m.fg_px == 0 || m.luma_mean < 0.008 || m.clipped_pct > 45.0 {
            all_exposed = false;
            failures.push(format!("{}: exposure_out_of_range (fg_px={} luma_mean={:.4} clipped_pct={:.1})", cfg.name, m.fg_px, m.luma_mean, m.clipped_pct));
        }
        entries.push((cfg.name, Json::obj([
            ("label", Json::from(cfg.label)), ("az_deg", Json::from(cfg.az_deg)), ("el_deg", Json::from(cfg.el_deg)),
            ("sun_direction", Json::arr(cfg.sun_dir.map(|v| Json::from(r4(v))))), ("foreground_px", Json::from(m.fg_px)),
            ("luma_mean", Json::from(r4(m.luma_mean))), ("luma_p05", Json::from(r4(m.luma_p05))), ("luma_p95", Json::from(r4(m.luma_p95))),
            ("contrast_p95_p05", Json::from(r4(m.contrast))), ("shadow_coverage_pct", Json::from(r3(m.shadow_pct))),
            ("clipped_highlight_pct", Json::from(r3(m.clipped_pct))), ("lit_ridge_grad_p95", Json::from(r4(m.ridge_grad_p95))),
            ("lit_shelf_grad_p95", Json::from(r4(m.shelf_grad_p95))), ("lit_shelf", ls.to_json()),
        ])));
    }
    let min_m = means.iter().copied().fold(f32::INFINITY, f32::min);
    let max_m = means.iter().copied().fold(0.0f32, f32::max);
    let grazing_ratio = grads[1] / grads[0].max(0.015);
    let overhead_shelf_ratio = shelves[2] / shelves[0].max(0.015);
    let mut lit_ridge_clean = true;
    if grads[1] >= MIN_GRAZING_RIDGE_GRAD && grazing_ratio > MAX_GRAZING_RIDGE_RATIO {
        lit_ridge_clean = false;
        failures.push(format!("grazing_rim_ridge_amplification: ratio={grazing_ratio:.2} > {MAX_GRAZING_RIDGE_RATIO:.2} (grad_p95={:.4} vs front={:.4})", grads[1], grads[0]));
    }
    if shelves[2] >= MIN_OVERHEAD_SHELF_GRAD && overhead_shelf_ratio > MAX_OVERHEAD_SHELF_RATIO {
        lit_ridge_clean = false;
        failures.push(format!("overhead_noon_shelf_amplification: ratio={overhead_shelf_ratio:.2} > {MAX_OVERHEAD_SHELF_RATIO:.2} (shelf_p95={:.4} vs front={:.4})", shelves[2], shelves[0]));
    }
    if !shelf_all_ok { failures.extend(shelf_fails.iter().map(|f| format!("lit_shelf: {f}"))); }
    let consistency = Json::obj([
        ("max_luma_mean_delta", Json::from(r4((max_m - min_m).max(0.0)))),
        ("min_contrast", Json::from(r4(contrasts.iter().copied().fold(f32::INFINITY, f32::min)))),
        ("max_contrast", Json::from(r4(contrasts.iter().copied().fold(0.0f32, f32::max)))),
        ("grazing_to_front_ridge_ratio", Json::from(r3(grazing_ratio))),
        ("overhead_to_front_shelf_ratio", Json::from(r3(overhead_shelf_ratio))),
        ("all_lights_exposed", Json::Bool(all_exposed)),
        ("lit_ridge_clean", Json::Bool(lit_ridge_clean)),
    ]);
    let mut out = Json::obj(entries);
    out.set("geo_continuity", geo_rep.to_json());
    out.set("lit_shelf_passed", Json::Bool(shelf_all_ok));
    out.set("lit_shelf_max_contrast", Json::from(r4(shelf_max_c)));
    out.set("lit_shelf_failures", Json::arr(shelf_fails.iter().map(|s| Json::from(s.as_str()))));
    out.set("cross_light_consistency", consistency);
    out.set("failures", Json::arr(failures.iter().map(|s| Json::from(s.as_str()))));
    out.set("passed", Json::Bool(failures.is_empty()));
    out
}

#[derive(Default)]
struct TileStats { fg_px: u64, luma_mean: f32, luma_p05: f32, luma_p95: f32, contrast: f32, shadow_pct: f32, clipped_pct: f32, ridge_grad_p95: f32, shelf_grad_p95: f32 }

fn measure_lit_tile(w: u32, h: u32, roi: Option<[u32; 4]>, rgba: &[u8], depth: &[f32], draw_ids: &[u32]) -> TileStats {
    let ((wu, hu), n) = ((w as usize, h as usize), (w as usize).saturating_mul(h as usize));
    if n == 0 || rgba.len() < n * 4 || depth.len() < n || draw_ids.len() < n { return TileStats::default(); }
    let (rx0, ry0, rx1, ry1) = match roi {
        Some([x, y, rw, rh]) => {
            let x0 = (x as usize).min(wu);
            let y0 = (y as usize).min(hu);
            (x0, y0, x0.saturating_add(rw as usize).min(wu), y0.saturating_add(rh as usize).min(hu))
        }
        None => (0, 0, wu, hu),
    };
    if rx0 >= rx1 || ry0 >= ry1 { return TileStats::default(); }
    let luma_at = |i: usize| (0.2126 * f32::from(rgba[i * 4]) + 0.7152 * f32::from(rgba[i * 4 + 1]) + 0.0722 * f32::from(rgba[i * 4 + 2])) / 255.0;
    let (mut lumas, mut grads, mut shelves, mut sum, mut shadow, mut clipped) = (Vec::new(), Vec::new(), Vec::new(), 0.0f64, 0u64, 0u64);
    for y in ry0..ry1 {
        for x in rx0..rx1 {
            let i = y * wu + x;
            let (did, d) = (draw_ids[i], depth[i]);
            if did == 0 || !d.is_finite() || d <= 1e-6 { continue; }
            let l = luma_at(i);
            lumas.push(l); sum += f64::from(l);
            if l < 0.08 { shadow += 1; }
            if l > 0.95 { clipped += 1; }
            if x > 0 && x + 1 < wu && y > 0 && y + 1 < hu && [i - 1, i + 1, i - wu, i + wu].iter().all(|&ni| draw_ids[ni] == did && depth[ni].is_finite() && (depth[ni] - d).abs() <= 0.04 * d.max(1e-4)) {
                let (gx, gy) = (0.5 * (luma_at(i + 1) - luma_at(i - 1)), 0.5 * (luma_at(i + wu) - luma_at(i - wu)));
                grads.push((gx * gx + gy * gy).sqrt());
                shelves.push(gy.abs());
            }
        }
    }
    let fg = lumas.len() as u64;
    if fg == 0 { return TileStats::default(); }
    lumas.sort_by(f32::total_cmp); grads.sort_by(f32::total_cmp); shelves.sort_by(f32::total_cmp);
    let pct = |s: &[f32], q: f32| if s.is_empty() { 0.0 } else { s[((s.len() - 1) as f32 * q).round() as usize] };
    let (p05, p95) = (pct(&lumas, 0.05), pct(&lumas, 0.95));
    TileStats { fg_px: fg, luma_mean: (sum / fg as f64) as f32, luma_p05: p05, luma_p95: p95, contrast: (p95 - p05).max(0.0), shadow_pct: (shadow as f64 * 100.0 / fg as f64) as f32, clipped_pct: (clipped as f64 * 100.0 / fg as f64) as f32, ridge_grad_p95: pct(&grads, 0.95), shelf_grad_p95: pct(&shelves, 0.95) }
}

fn r3(v: f32) -> f64 { (f64::from(v) * 1e3).round() / 1e3 }
fn r4(v: f32) -> f64 { (f64::from(v) * 1e4).round() / 1e4 }

#[cfg(test)]
mod tests {
    use super::*;
    fn dmath_round_u8(v: f32) -> u8 { v.round().clamp(0.0, 255.0) as u8 }

    #[test]
    fn sweep_lights_guard_degenerate_and_nadir_and_point_towards_sun() {
        assert!(compute_sweep_lights(&Camera::new(Vec3::ZERO, Vec3::ZERO, 50.0)).is_err());
        let lights = compute_sweep_lights(&Camera::new(Vec3::new(0.0, 1.5, 3.0), Vec3::new(0.0, 1.5, 0.0), 45.0)).unwrap();
        for l in &lights {
            let d = Vec3::new(l.sun_dir[0], l.sun_dir[1], l.sun_dir[2]);
            assert!((d.length() - 1.0).abs() < 1e-4 && l.env.drop_point_lights && l.env.drop_gi);
        }
        assert!(lights[0].sun_dir[2] > 0.6 && lights[0].sun_dir[0] > 0.3 && lights[0].sun_dir[1] > 0.4);
        assert!(lights[1].sun_dir[0] > 0.85 && lights[1].sun_dir[2] > 0.0 && lights[2].sun_dir[1] > 0.95);
        for l in &compute_sweep_lights(&Camera::new(Vec3::new(0.0, 5.0, 0.0), Vec3::ZERO, 45.0).rolled(30.0)).unwrap() {
            let len = (l.sun_dir[0].powi(2) + l.sun_dir[1].powi(2) + l.sun_dir[2].powi(2)).sqrt();
            assert!((len - 1.0).abs() < 1e-4 && l.sun_dir.iter().all(|c| c.is_finite()));
        }
    }

    #[test]
    fn sweep_matrix_gates_grazing_ridge_and_overhead_shelf_even_with_flat_geo() {
        let ((w, h), n) = ((32u32, 32u32), 32 * 32);
        let lights = compute_sweep_lights(&Camera::new(Vec3::new(0.0, 1.5, 3.0), Vec3::new(0.0, 1.5, 0.0), 45.0)).unwrap();
        let (geo, depth, ids) = ([128u8, 128, 255, 255].repeat(n), vec![0.25f32; n], vec![1u32; n]);
        let clean = [140u8, 140, 140, 255].repeat(n);
        let ok = evaluate_sweep_matrix(w, h, None, &[clean.clone(), clean.clone(), clean.clone()], &geo, &depth, &ids, &Mat4::IDENTITY.cols, &lights, None);
        assert_eq!(ok.get("passed").and_then(Json::as_bool), Some(true));
        let mut ridge = clean.clone();
        for y in 2..30 { for x in [8u32, 16, 24] { for dx in 0..2 { let o = ((y * w + x + dx) * 4) as usize; ridge[o..o + 3].copy_from_slice(&[220, 220, 220]); } } }
        let bad_g = evaluate_sweep_matrix(w, h, None, &[clean.clone(), ridge, clean.clone()], &geo, &depth, &ids, &Mat4::IDENTITY.cols, &lights, None);
        assert_eq!(bad_g.get("passed").and_then(Json::as_bool), Some(false));
        assert!(bad_g.get("failures").and_then(Json::as_array).is_some_and(|a| a.iter().any(|f| f.as_str().is_some_and(|s| s.contains("grazing_rim_ridge_amplification")))));
        let mut shelf = clean.clone();
        for y in [8u32, 16, 24] { for x in 2..30 { let o = ((y * w + x) * 4) as usize; shelf[o..o + 3].copy_from_slice(&[35, 35, 35]); } }
        let bad_o = evaluate_sweep_matrix(w, h, None, &[clean.clone(), clean, shelf], &geo, &depth, &ids, &Mat4::IDENTITY.cols, &lights, None);
        assert_eq!(bad_o.get("passed").and_then(Json::as_bool), Some(false));
        assert!(bad_o.get("failures").and_then(Json::as_array).is_some_and(|a| a.iter().any(|f| f.as_str().is_some_and(|s| s.contains("overhead_noon_shelf_amplification")))));
    }

    #[test]
    fn sweep_matrix_reports_lit_shelf_and_geo_continuity_failures_in_top_level_passed() {
        let ((w, h), n) = ((96u32, 96u32), 96 * 96);
        let lights = compute_sweep_lights(&Camera::new(Vec3::new(0.0, 1.5, 3.0), Vec3::new(0.0, 1.5, 0.0), 45.0)).unwrap();
        let (depth, ids, mut geo, mut lit) = (vec![0.25f32; n], vec![1u32; n], vec![0u8; n * 4], vec![0u8; n * 4]);
        for y in 0..h {
            let t = ((y as f32 - 44.0) / 8.0).clamp(0.0, 1.0);
            let ny = dmath_round_u8(152.0 * (1.0 - t) + 36.0 * t);
            let nz = dmath_round_u8(246.0 * (1.0 - t) + 188.0 * t);
            let lv = dmath_round_u8(204.0 * (1.0 - t) + 28.0 * t);
            let (n_px, c_px) = ([128, ny, nz, 255], [lv, lv, lv, 255]);
            for x in 0..w { let o = ((y * w + x) * 4) as usize; geo[o..o + 4].copy_from_slice(&n_px); lit[o..o + 4].copy_from_slice(&c_px); }
        }
        let rep = evaluate_sweep_matrix(w, h, None, &[lit.clone(), lit.clone(), lit], &geo, &depth, &ids, &Mat4::IDENTITY.cols, &lights, None);
        assert_eq!(rep.get("lit_shelf_passed").and_then(Json::as_bool), Some(false), "lit_shelf_passed must fail on geometric shadow shelf: {rep}");
        assert_eq!(rep.get("passed").and_then(Json::as_bool), Some(false), "top-level passed must fail when lit_shelf_passed==false: {rep}");
        assert!(rep.get("failures").and_then(Json::as_array).is_some_and(|a| a.iter().any(|f| f.as_str().is_some_and(|s| s.starts_with("lit_shelf:")))));

        // Seeded geo_continuity ridge jump with uniform clean lit tiles must ALSO fail top-level passed!
        let clean_lit = [148u8, 148, 148, 255].repeat(n);
        let mut ridge_geo = Vec::with_capacity(n * 4);
        for y in 0..h {
            let step = if y >= 48 { 156u8 } else { 100u8 };
            let ny = if (46..=50).contains(&y) { (128 + (y as i32 - 48) * 14) as u8 } else { step };
            for _ in 0..w { ridge_geo.extend_from_slice(&[128, ny, 245, 255]); }
        }
        let bad_geo = evaluate_sweep_matrix(w, h, None, &[clean_lit.clone(), clean_lit.clone(), clean_lit], &ridge_geo, &depth, &ids, &Mat4::IDENTITY.cols, &lights, None);
        assert_eq!(bad_geo.get("geo_continuity").and_then(|g| g.get("passed")).and_then(Json::as_bool), Some(false));
        assert_eq!(bad_geo.get("passed").and_then(Json::as_bool), Some(false), "top-level passed must fail when geo_continuity.passed==false: {bad_geo}");
        assert!(bad_geo.get("failures").and_then(Json::as_array).is_some_and(|a| a.iter().any(|f| f.as_str().is_some_and(|s| s.starts_with("geo_continuity:")))));
    }
}
