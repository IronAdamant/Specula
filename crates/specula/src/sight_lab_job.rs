//! Truly non-blocking [`Engine::step_job`] multi-pass capture driver for `sight_aov`,
//! `sight_clarify`, `sight_probe`, and `sight_stream action="open"` (`S5-5`).
//!
//! Zero synchronous `prepare_form_pipelines()`, zero `read_rgba8`/`fs::`/`png::encode`/`thread::spawn`,
//! preemption-safe [`StepFlight`] landing, transient `captures.*` restoration on every submit,
//! 5-tuple cross-pass mutation pinning (including `presentation_epoch`), and deterministic cleanup.

use std::collections::{BTreeMap, VecDeque};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use specula_core::math::Mat4;
use specula_core::Json;
use specula_gpu::FormView;
use specula_protocol::{SessionInfo, ToolOutput};

use crate::authority::{Authority, WriterAuthority};
use crate::capture::flight::{IdsDepthRendered, IdsDepthTile, StepFlight, StepTile};
use crate::capture::{gpu_failure, Answer, Rendered, Submitted, ViewOpts};
use crate::jobs::Reply;
use crate::light_tools::{Feature, Without};
use crate::sight::Camera;
use crate::sight_clarify::{cone_offset_camera_around, cropped_subfrustum_view_proj, MAX_CLARIFY_ROI};
use crate::sight_compact::{CameraFocusSpec, ResolvedSightOutput};
use crate::sight_lab_engine::aov_channel_form;
use crate::sight_lab_tools::{AovSpec, ClarifySpec, ProbeSpec, MAX_PROBE_ROI_AREA};
use crate::sight_overlay as ov;
use crate::sight_probe::{unproject_reversed_z, DrawProvenance};
use crate::steps::{Ended, Step, StepJob, StepStart};
use crate::workers::Held;
use crate::Engine;

/// 5-tuple pinned at pass 0: `(world_generation, world_revision, paused_tick, state_hash, presentation_epoch)`.
/// When the clock is paused, `clock.tick()` is pinned so an explicit `sim_step` invalidates the capture;
/// when running freely, `SightLabJob` already pins `self.time_s` across all passes while any actual
/// physics/module/agent world mutation bumps `world_revision`, `state_hash`, or `presentation_epoch`.
type Pin5 = (u64, u64, u64, u64, u64);

fn snapshot_pin5(e: &mut Engine, pin_tick: bool) -> Pin5 {
    let tick = if pin_tick { e.clock.tick() } else { 0 };
    (e.world_generation, e.world.revision(), tick, e.state_hash(), e.models.presentation_epoch())
}

#[derive(Clone)]
enum PassSpec {
    View {
        tag: String, camera: Camera, w: u32, h: u32, form: Option<(FormView, f32)>,
        light: Option<Without>, vp_override: Option<Mat4>, lod_h: Option<u32>, skip_alpha: bool,
    },
    IdsDepth {
        tag: String, camera: Camera, w: u32, h: u32, vp_override: Option<Mat4>,
        lod_h: Option<u32>, roi: [u32; 4], sparse: Option<Vec<[u32; 2]>>, copy_color: bool,
    },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Flying { None, View, IdsDepth }

enum JobMode {
    Aov { channels: Vec<String>, preset: Option<String>, rendered: Vec<(String, Vec<u8>)>, resolved: ResolvedSightOutput },
    Probe {
        pixels: Vec<[u32; 2]>, roi: [u32; 4], is_roi: bool, sparse: bool, include_aov: bool,
        pbr: Vec<u8>, ids: Vec<u32>, depth: Vec<f32>, provs: Vec<DrawProvenance>,
        albedo: Option<Vec<u8>>, orm: Option<Vec<u8>>,
    },
    Clarify {
        roi: [u32; 4], cone_deg: f32, cones_queued: bool, views: BTreeMap<String, Vec<u8>>,
        center_ids: Vec<u32>, center_depth: Vec<f32>, cone_ids: Vec<Vec<u32>>, cone_depths: Vec<Vec<f32>>,
    },
    StreamOpen {
        name: String, owner_key: String, opened_by: String, caller_auth: Authority,
        by_authority: WriterAuthority, share_with: Option<Vec<String>>, camera_ref: Option<String>,
        channels: Vec<String>, pbr: Vec<u8>, ids: Vec<u32>, depth: Vec<f32>,
        provs: Vec<DrawProvenance>, aovs: BTreeMap<String, Arc<Vec<u8>>>,
        resolved: ResolvedSightOutput,
    },
}

pub(crate) struct SightLabJob {
    kind: &'static str,
    camera: Camera,
    cam_src: Json,
    w: u32,
    h: u32,
    include_ui: bool,
    lod: Option<usize>,
    time_s: f64,
    explicit_time: bool,
    needs_form: bool,
    session: SessionInfo,
    call: u64,
    queue: VecDeque<PassSpec>,
    active_tag: String,
    flying: Flying,
    view_slot: Rc<StepTile>,
    ids_slot: Rc<IdsDepthTile>,
    pin_tick: bool,
    pin: Option<Pin5>,
    retries: u8,
    held: Vec<Held>,
    warnings: Vec<Json>,
    mode: JobMode,
}

impl SightLabJob {
    pub(crate) fn spawn_aov(e: &mut Engine, spec: AovSpec, session: &SessionInfo, call: u64, reply: Reply, deadline: Instant) {
        let resolved = e.resolve_sight_output(spec.output, session);
        let (camera, cam_src, _) = match e.resolve_sight_camera(&spec.frame, spec.camera_focus.as_ref(), session) { Ok(v) => v, Err(out) => { let _ = reply.send(out); return; } };
        let (w, h, time_s) = (spec.frame.width, spec.frame.height, spec.frame.time_s.map_or_else(|| e.time_s(), f64::from));
        let needs_form = spec.channels.iter().any(|c| aov_channel_form(c).is_some());
        let mut job = Self::base("sight_aov", camera, cam_src, w, h, spec.frame.include_ui, spec.frame.lod, time_s, spec.frame.time_s.is_some(), needs_form, session, call, JobMode::Aov {
            channels: spec.channels, preset: spec.preset, rendered: Vec::new(), resolved,
        });
        job.rebuild_passes();
        Self::start(e, job, session, call, reply, deadline);
    }

    pub(crate) fn spawn_probe(e: &mut Engine, spec: ProbeSpec, session: &SessionInfo, call: u64, reply: Reply, deadline: Instant) {
        let (camera, cam_src, _) = match e.resolve_sight_camera(&spec.frame, spec.camera_focus.as_ref(), session) { Ok(v) => v, Err(out) => { let _ = reply.send(out); return; } };
        let (w, h, time_s) = (spec.frame.width, spec.frame.height, spec.frame.time_s.map_or_else(|| e.time_s(), f64::from));
        let is_roi = spec.roi.is_some();
        let roi = spec.roi.unwrap_or_else(|| {
            let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0u32, 0u32);
            for &[px, py] in &spec.pixels { x0 = x0.min(px); y0 = y0.min(py); x1 = x1.max(px + 1); y1 = y1.max(py + 1); }
            [x0, y0, (x1 - x0).max(1), (y1 - y0).max(1)]
        });
        let sparse = !is_roi && u64::from(roi[2]).saturating_mul(u64::from(roi[3])) > MAX_PROBE_ROI_AREA;
        let mut job = Self::base("sight_probe", camera, cam_src, w, h, spec.frame.include_ui, spec.frame.lod, time_s, spec.frame.time_s.is_some(), spec.include_aov, session, call, JobMode::Probe {
            pixels: spec.pixels, roi, is_roi, sparse, include_aov: spec.include_aov,
            pbr: Vec::new(), ids: Vec::new(), depth: Vec::new(), provs: Vec::new(), albedo: None, orm: None,
        });
        job.rebuild_passes();
        Self::start(e, job, session, call, reply, deadline);
    }

    pub(crate) fn spawn_clarify(e: &mut Engine, spec: ClarifySpec, session: &SessionInfo, call: u64, reply: Reply, deadline: Instant) {
        let (camera, cam_src, _) = match e.resolve_sight_camera(&spec.frame, spec.camera_focus.as_ref(), session) { Ok(v) => v, Err(out) => { let _ = reply.send(out); return; } };
        let (w, h, time_s) = (spec.frame.width, spec.frame.height, spec.frame.time_s.map_or_else(|| e.time_s(), f64::from));
        let roi = spec.roi.unwrap_or_else(|| { let (rw, rh) = (MAX_CLARIFY_ROI.min(w), MAX_CLARIFY_ROI.min(h)); [(w - rw) / 2, (h - rh) / 2, rw, rh] });
        let mut job = Self::base("sight_clarify", camera, cam_src, w, h, spec.frame.include_ui, spec.frame.lod, time_s, spec.frame.time_s.is_some(), true, session, call, JobMode::Clarify {
            roi, cone_deg: spec.cone_deg, cones_queued: false, views: BTreeMap::new(),
            center_ids: Vec::new(), center_depth: Vec::new(), cone_ids: Vec::new(), cone_depths: Vec::new(),
        });
        job.rebuild_passes();
        Self::start(e, job, session, call, reply, deadline);
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn spawn_stream_open(
        e: &mut Engine, name: String, frame: &crate::tools::FrameSpec, focus: Option<&CameraFocusSpec>,
        channels: Vec<String>, owner_key: String, opened_by: String, caller_auth: Authority,
        by_authority: WriterAuthority, share_with: Option<Vec<String>>, resolved: ResolvedSightOutput,
        session: &SessionInfo, call: u64, reply: Reply, deadline: Instant,
    ) {
        let (camera, cam_src, _) = match e.resolve_sight_camera(frame, focus, session) { Ok(v) => v, Err(out) => { let _ = reply.send(out); return; } };
        let (w, h, time_s) = (frame.width, frame.height, frame.time_s.map_or_else(|| e.time_s(), f64::from));
        let needs_form = channels.iter().any(|c| c != "pbr" && aov_channel_form(c).is_some());
        let mut job = Self::base("sight_stream_open", camera, cam_src, w, h, frame.include_ui, frame.lod, time_s, frame.time_s.is_some(), needs_form, session, call, JobMode::StreamOpen {
            name, owner_key, opened_by, caller_auth, by_authority, share_with,
            camera_ref: frame.camera.as_ref().map(|c| c.name.clone()), channels,
            pbr: Vec::new(), ids: Vec::new(), depth: Vec::new(), provs: Vec::new(), aovs: BTreeMap::new(),
            resolved,
        });
        job.rebuild_passes();
        Self::start(e, job, session, call, reply, deadline);
    }

    fn start(e: &mut Engine, job: Self, session: &SessionInfo, call: u64, reply: Reply, deadline: Instant) {
        let start = StepStart { owner: e.capture_owner(session), session: session.id.clone(), call, reply, deadline, class: crate::schedule::Class::Render };
        e.step_job(start, Box::new(job));
    }

    #[allow(clippy::too_many_arguments)]
    fn base(
        kind: &'static str, camera: Camera, cam_src: Json, w: u32, h: u32,
        include_ui: bool, lod: Option<usize>, time_s: f64, explicit_time: bool, needs_form: bool,
        session: &SessionInfo, call: u64, mode: JobMode,
    ) -> Self {
        Self {
            kind, camera, cam_src, w, h, include_ui, lod, time_s, explicit_time, needs_form,
            session: session.clone(), call, queue: VecDeque::new(), active_tag: String::new(),
            flying: Flying::None, view_slot: Rc::default(), ids_slot: Rc::default(),
            pin_tick: false, pin: None, retries: 0, held: Vec::new(), warnings: Vec::new(), mode,
        }
    }

    fn rebuild_passes(&mut self) {
        self.queue.clear();
        self.held.clear();
        self.warnings.clear();
        let (cam, w, h) = (self.camera, self.w, self.h);
        match &mut self.mode {
            JobMode::Aov { channels, rendered, .. } => {
                rendered.clear();
                for ch in channels.iter() {
                    let (form, skip_alpha) = aov_channel_form(ch).map_or((None, false), |(fv, sc, sa)| (Some((fv, sc)), sa));
                    self.queue.push_back(PassSpec::View { tag: ch.clone(), camera: cam, w, h, form, light: None, vp_override: None, lod_h: None, skip_alpha });
                }
            }
            JobMode::Probe { pixels, roi, sparse, include_aov, pbr, ids, depth, provs, albedo, orm, .. } => {
                pbr.clear(); ids.clear(); depth.clear(); provs.clear(); *albedo = None; *orm = None;
                self.queue.push_back(PassSpec::IdsDepth {
                    tag: "ids_pbr".into(), camera: cam, w, h, vp_override: None, lod_h: None,
                    roi: *roi, sparse: sparse.then(|| pixels.clone()), copy_color: true,
                });
                if *include_aov {
                    self.queue.push_back(PassSpec::View { tag: "albedo".into(), camera: cam, w, h, form: Some((FormView::Albedo, 1.0)), light: None, vp_override: None, lod_h: None, skip_alpha: false });
                    self.queue.push_back(PassSpec::View { tag: "orm".into(), camera: cam, w, h, form: Some((FormView::Orm, 1.0)), light: None, vp_override: None, lod_h: None, skip_alpha: false });
                }
            }
            JobMode::Clarify { roi, cones_queued, views, center_ids, center_depth, cone_ids, cone_depths, .. } => {
                *cones_queued = false; views.clear(); center_ids.clear(); center_depth.clear(); cone_ids.clear(); cone_depths.clear();
                let [_, _, rw, rh] = *roi;
                let sub_vp = cropped_subfrustum_view_proj(&cam.view_proj(w, h), w, h, *roi);
                let add_v = |q: &mut VecDeque<PassSpec>, tag: &str, ww: u32, hh: u32, form: Option<(FormView, f32)>, light: Option<Without>, sa: bool| {
                    q.push_back(PassSpec::View { tag: tag.into(), camera: cam, w: ww, h: hh, form, light, vp_override: Some(sub_vp), lod_h: Some(h), skip_alpha: sa });
                };
                add_v(&mut self.queue, "lit_1x", rw, rh, None, None, false);
                add_v(&mut self.queue, "lit_no_sh", rw, rh, None, Some(Without::only(Feature::Shadows)), false);
                add_v(&mut self.queue, "geo_clay", rw, rh, Some((FormView::GeoClay, 1.0)), None, false);
                add_v(&mut self.queue, "clay", rw, rh, Some((FormView::Clay, 1.0)), None, false);
                add_v(&mut self.queue, "clay_no_alpha", rw, rh, Some((FormView::Clay, 1.0)), None, true);
                add_v(&mut self.queue, "albedo", rw, rh, Some((FormView::Albedo, 1.0)), None, false);
                add_v(&mut self.queue, "orm", rw, rh, Some((FormView::Orm, 1.0)), None, false);
                add_v(&mut self.queue, "lit_2x", rw * 2, rh * 2, None, None, false);
                self.queue.push_back(PassSpec::IdsDepth {
                    tag: "center_ids".into(), camera: cam, w: rw, h: rh, vp_override: Some(sub_vp), lod_h: Some(h),
                    roi: [0, 0, rw, rh], sparse: None, copy_color: false,
                });
            }
            JobMode::StreamOpen { channels, pbr, ids, depth, provs, aovs, .. } => {
                pbr.clear(); ids.clear(); depth.clear(); provs.clear(); aovs.clear();
                self.queue.push_back(PassSpec::IdsDepth {
                    tag: "ids_pbr".into(), camera: cam, w, h, vp_override: None, lod_h: None,
                    roi: [0, 0, w, h], sparse: None, copy_color: true,
                });
                for ch in channels.iter() {
                    if let Some((fv, sc, sa)) = (ch != "pbr").then(|| aov_channel_form(ch)).flatten() {
                        self.queue.push_back(PassSpec::View { tag: ch.clone(), camera: cam, w, h, form: Some((fv, sc)), light: None, vp_override: None, lod_h: None, skip_alpha: sa });
                    }
                }
            }
        }
    }

    fn ensure_form_ready(&self, e: &mut Engine) -> Result<bool, ToolOutput> {
        if !self.needs_form { return Ok(true); }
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

    fn check_or_pin(&mut self, e: &mut Engine) -> Result<bool, ToolOutput> {
        match self.pin {
            None => {
                self.pin_tick = e.clock.paused();
                self.pin = Some(snapshot_pin5(e, self.pin_tick));
                Ok(true)
            }
            Some(p) if p == snapshot_pin5(e, self.pin_tick) => Ok(true),
            Some(_) if self.retries < 1 => {
                self.retries += 1;
                self.pin = None;
                if !self.explicit_time { self.time_s = e.time_s(); }
                self.rebuild_passes();
                Ok(false)
            }
            Some(_) => Err(ToolOutput::error(Json::obj([
                ("error", Json::from("world_mutated_during_capture")),
                ("message", Json::from("world or presentation state changed across passes during capture")),
            ]).to_string())),
        }
    }

    fn submit_next(&mut self, e: &mut Engine) -> Result<bool, ToolOutput> {
        if !e.offscreen_slot_free() {
            return Ok(false);
        }
        let Some(pass) = self.queue.pop_front() else { return Ok(true) };
        match pass {
            PassSpec::View { tag, camera, w, h, form, light, vp_override, lod_h, skip_alpha } => {
                let _ = e.stream_capture(&[(camera, w, lod_h.unwrap_or(h), self.lod)]);
                let prev = (
                    std::mem::replace(&mut e.captures.form, form),
                    std::mem::replace(&mut e.captures.light, light),
                    std::mem::replace(&mut e.captures.view_proj_override, vp_override),
                    std::mem::replace(&mut e.captures.lod_viewport_h, lod_h),
                    std::mem::replace(&mut e.captures.skip_alpha_draws, skip_alpha),
                );
                let none = ov::Spec::default();
                let opts = ViewOpts { include_ui: self.include_ui, lod: self.lod, time_s: self.time_s, overlays: &none, caption: None, ids: false, fill: None, hud: false };
                let res = e.render_view_submit(camera, w, h, &opts);
                (e.captures.form, e.captures.light, e.captures.view_proj_override, e.captures.lod_viewport_h, e.captures.skip_alpha_draws) = prev;
                self.active_tag = tag;
                match res.map_err(ToolOutput::error)? {
                    Submitted::Done(r) => *self.view_slot.borrow_mut() = Some(Ok(*r)),
                    Submitted::Flying(v) => e.captures.step_flight = Some(StepFlight::View(Rc::downgrade(&self.view_slot), v)),
                }
                self.flying = Flying::View;
            }
            PassSpec::IdsDepth { tag, camera, w, h, vp_override, lod_h, roi, sparse, copy_color } => {
                e.render_ids_depth_submit(camera, w, h, self.include_ui, self.lod, self.time_s, vp_override, lod_h, roi, sparse, copy_color, Rc::downgrade(&self.ids_slot)).map_err(ToolOutput::error)?;
                self.active_tag = tag;
                self.flying = Flying::IdsDepth;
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
                            return Err(ToolOutput::error("sight_lab view pass was lost in flight"));
                        }
                        match e.gpu.settle_offscreen_within(Some(Duration::ZERO)) {
                            Ok(false) => return Ok(false),
                            Ok(true) => match e.captures.step_flight.take() {
                                Some(StepFlight::View(_, v)) => e.render_view_land(*v),
                                _ => unreachable!("checked above"),
                            },
                            Err(err) => { let _ = e.captures.step_flight.take(); Err(gpu_failure("render", &err, e.windowed)) }
                        }
                    }
                };
                self.flying = Flying::None;
                self.warnings.extend(e.validation_warnings());
                self.absorb_view(e, landed.map_err(ToolOutput::error)?.rgba)?;
                Ok(true)
            }
            Flying::IdsDepth => {
                let landed: Result<IdsDepthRendered, String> = match self.ids_slot.borrow_mut().take() {
                    Some(r) => r,
                    None => {
                        if !e.captures.step_flight.as_ref().is_some_and(|sf| sf.is_ids_depth_slot(&self.ids_slot)) {
                            return Err(ToolOutput::error("sight_lab ids+depth pass was lost in flight"));
                        }
                        match e.gpu.settle_offscreen_within(Some(Duration::ZERO)) {
                            Ok(false) => return Ok(false),
                            Ok(true) => match e.captures.step_flight.take() {
                                Some(StepFlight::IdsDepth { target, roi, sparse, copy_color, provenances, width, height, lod_stats, streaming_waiting, .. }) => {
                                    e.gpu.land_ids_depth(target, roi, sparse.as_deref(), copy_color)
                                        .map(|(ids, depth, color)| IdsDepthRendered { ids, depth, color, provenances, width, height, lod_stats, streaming_waiting })
                                        .map_err(|err| gpu_failure("land_ids_depth", &err, e.windowed))
                                }
                                _ => unreachable!("checked above"),
                            },
                            Err(err) => { let _ = e.captures.step_flight.take(); Err(gpu_failure("render", &err, e.windowed)) }
                        }
                    }
                };
                self.flying = Flying::None;
                self.warnings.extend(e.validation_warnings());
                self.absorb_ids(e, landed.map_err(ToolOutput::error)?)?;
                Ok(true)
            }
        }
    }

    fn absorb_view(&mut self, e: &mut Engine, rgba: Vec<u8>) -> Result<(), ToolOutput> {
        let bytes = rgba.len() as u64;
        let owner = e.capture_owner(&self.session);
        if let Err(err) = e.workers.room(&owner, self.call, bytes) { return Err(crate::world_error(&err)); }
        self.held.push(e.workers.hold(bytes));
        let tag = std::mem::take(&mut self.active_tag);
        match &mut self.mode {
            JobMode::Aov { rendered, .. } => rendered.push((tag, rgba)),
            JobMode::Probe { albedo, orm, .. } => if tag == "albedo" { *albedo = Some(rgba); } else { *orm = Some(rgba); },
            JobMode::Clarify { views, .. } => { views.insert(tag, rgba); }
            JobMode::StreamOpen { aovs, .. } => { aovs.insert(tag, Arc::new(rgba)); }
        }
        Ok(())
    }

    fn absorb_ids(&mut self, e: &mut Engine, out: IdsDepthRendered) -> Result<(), ToolOutput> {
        if out.width == 0 || out.height == 0 { return Ok(()); }
        let bytes = (out.ids.len() * 4 + out.depth.len() * 4 + out.color.as_ref().map_or(0, Vec::len)) as u64;
        let owner = e.capture_owner(&self.session);
        if let Err(err) = e.workers.room(&owner, self.call, bytes) { return Err(crate::world_error(&err)); }
        self.held.push(e.workers.hold(bytes));
        let tag = std::mem::take(&mut self.active_tag);
        match &mut self.mode {
            JobMode::Probe { pbr, ids, depth, provs, .. } | JobMode::StreamOpen { pbr, ids, depth, provs, .. } => {
                *pbr = out.color.unwrap_or_default(); *ids = out.ids; *depth = out.depth; *provs = out.provenances;
            }
            JobMode::Clarify { roi, cone_deg, cones_queued, center_ids, center_depth, cone_ids, cone_depths, .. } => {
                if tag == "center_ids" {
                    *center_ids = out.ids; *center_depth = out.depth;
                    if !*cones_queued {
                        *cones_queued = true;
                        let [rx, ry, rw, rh] = *roi;
                        let cd = center_depth.get(((rh / 2) * rw + (rw / 2)) as usize).copied().unwrap_or(0.0);
                        let pivot = self.camera.view_proj(self.w, self.h).inverse()
                            .and_then(|inv| unproject_reversed_z(rx + rw / 2, ry + rh / 2, self.w, self.h, cd, &inv))
                            .unwrap_or(self.camera.target);
                        let deg = *cone_deg;
                        for (idx, (pitch, yaw)) in [(deg, 0.0), (-deg, 0.0), (0.0, deg), (0.0, -deg)].into_iter().enumerate() {
                            let ccam = cone_offset_camera_around(&self.camera, pivot, pitch, yaw);
                            let cvp = cropped_subfrustum_view_proj(&ccam.view_proj(self.w, self.h), self.w, self.h, *roi);
                            self.queue.push_back(PassSpec::IdsDepth {
                                tag: format!("cone_{idx}"), camera: ccam, w: rw, h: rh, vp_override: Some(cvp), lod_h: Some(self.h),
                                roi: [0, 0, rw, rh], sparse: None, copy_color: false,
                            });
                        }
                    }
                } else {
                    cone_ids.push(out.ids); cone_depths.push(out.depth);
                }
            }
            JobMode::Aov { .. } => {}
        }
        Ok(())
    }

    fn finish(&mut self, e: &mut Engine, reply: &Reply) -> Step {
        self.held.clear();
        let gpu_warnings = std::mem::take(&mut self.warnings);
        let to = Answer { reply: reply.clone(), call: self.call };
        let (camera, cam_src, w, h) = (self.camera, self.cam_src.clone(), self.w, self.h);
        match &mut self.mode {
            JobMode::Aov { channels, preset, rendered, resolved } => {
                e.finish_sight_aov(&self.session, to, camera, cam_src, w, h, channels.clone(), preset.clone(), std::mem::take(rendered), gpu_warnings, *resolved);
                Step::Handed
            }
            JobMode::Probe { pixels, roi, is_roi, sparse, pbr, ids, depth, provs, albedo, orm, .. } => {
                e.finish_sight_probe(&self.session, to, camera, cam_src, w, h, self.lod, self.time_s, std::mem::take(pixels), *roi, *is_roi, *sparse, std::mem::take(pbr), std::mem::take(ids), std::mem::take(depth), std::mem::take(provs), albedo.take(), orm.take(), gpu_warnings);
                Step::Handed
            }
            JobMode::Clarify { roi, cone_deg, views, center_ids, center_depth, cone_ids, cone_depths, .. } => {
                e.finish_sight_clarify(&self.session, to, camera, cam_src, *roi, *cone_deg, std::mem::take(views), std::mem::take(center_ids), std::mem::take(center_depth), std::mem::take(cone_ids), std::mem::take(cone_depths), gpu_warnings);
                Step::Handed
            }
            JobMode::StreamOpen { name, owner_key, opened_by, caller_auth, by_authority, share_with, camera_ref, pbr, ids, depth, provs, aovs, resolved, .. } => {
                e.finish_sight_stream_open(&self.session, to, name, owner_key, opened_by, *caller_auth, *by_authority, share_with.take(), camera_ref.clone(), camera, cam_src, w, h, self.time_s, std::mem::take(pbr), std::mem::take(ids), std::mem::take(depth), std::mem::take(provs), std::mem::take(aovs), gpu_warnings, *resolved)
            }
        }
    }
}

impl StepJob for SightLabJob {
    fn kind(&self) -> &'static str { self.kind }
    fn on_gpu(&self) -> bool { self.flying != Flying::None }

    fn step(&mut self, e: &mut Engine, reply: &Reply) -> Step {
        if self.flying != Flying::None {
            return match self.poll_flight(e) { Ok(true) => Step::More, Ok(false) => Step::Wait, Err(out) => Step::Done(out) };
        }
        match self.ensure_form_ready(e) { Ok(false) => return Step::Wait, Err(out) => return Step::Done(out), Ok(true) => {} }
        if self.pin.is_none() && !self.queue.is_empty() && !e.offscreen_slot_free() {
            return Step::Wait;
        }
        match self.check_or_pin(e) { Ok(false) => return Step::More, Err(out) => return Step::Done(out), Ok(true) => {} }
        if !self.queue.is_empty() {
            return match self.submit_next(e) {
                Ok(true) => Step::More,
                Ok(false) => Step::Wait,
                Err(out) => Step::Done(out),
            };
        }
        self.finish(e, reply)
    }

    fn on_end(&mut self, e: &mut Engine, _how: Ended) {
        self.held.clear();
        self.queue.clear();
        self.warnings.clear();
        self.flying = Flying::None;
        // Replace both `Rc` slots immediately so any in-flight `StepFlight` holding a `Weak`
        // becomes `is_dead() == true` right away, then poll non-blockingly to clear it if settled.
        self.view_slot = Rc::default();
        self.ids_slot = Rc::default();
        e.poll_dead_step_flight();
    }
}
