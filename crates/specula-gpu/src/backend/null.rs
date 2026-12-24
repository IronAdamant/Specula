//! Cross-OS pure-CPU null render backend (`Gpu::new_null`).
//!
//! Compiles on Windows, Linux, and macOS with zero OS or graphics-driver FFI (`unsafe`-free).
//! Every frame executes the real CPU pipeline — `check_frame`, frustum culling and instancing,
//! shadow planning, `prepare_frame`, `declare_frame`, and `RenderGraph::compile` hazard
//! validation — and records a structured [`NullFrameTrace`] for contract tests.

use crate::backend::RenderBackend;
use crate::format::{
    BackendKind, Extent2D, Final, ImageDesc, PixelFormat, Prior, ShaderTarget, SyncStage, DEVICE_LOST_CODE,
};
use crate::frame_plan::{
    builtin_shader_names, check_frame, check_ids, declare_frame, prepare_frame, validate_builtin_shader_spv,
    validate_custom_shader_reflection, validate_mesh_streams, BackgroundFault, ColourRecord, ContentHint, FrameGraph,
    FrameScratch, FrameShape, MeshMeta, PipelineVariants, Readbacks, TextureMeta, VariantFailure, Variants, LDR_FORMAT,
};
use crate::graph::{GraphInfo, ResourceKind};
use crate::idbuffer::{IdCounts, IdImage};
use crate::overlay::check_pixels;
use crate::post::PostMode;
use crate::shadow::shadow_desc;
use crate::morph::{
    check_morph_weights, eval_morph_cpu, expand_bounds, pack_morph_csr, MorphDeltaGpu, MorphDeltaInput, MorphRangeGpu,
    MorphSourceId,
};
use crate::{
    AdapterInfo, AdapterKind, CpuTiming, CustomShaderKind, DrawStats, Environment, ErrorReason, FlashGrid, FrameDesc,
    FramePath, FrameStats, GiQuality, GiView, GpuError, GpuOptions, IdKind, Limit, Material, MemoryKind, MemoryStats,
    MeshId, MeshStreams, PipelineCacheLoad, PipelineStats, Reflection, TargetId, TextureFormat, TextureId,
    TextureSampler, TextFrame, UploadStats, Validation, ValidationMessage, Vertex,
};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::c_void;
use std::time::{Duration, Instant};

const NULL_MAX_IMAGE_DIM: u32 = 16_384;
const NULL_MAX_TEXTURE_SLOTS: u32 = 4096;
const NULL_MESH_BLOCK_BYTES: u64 = 32 << 20;

/// Structured trace of the most recent frame executed by [`NullBackend`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NullFrameTrace {
    /// Ordered pass names compiled by the render graph.
    pub passes: Vec<&'static str>,
    /// Number of synchronization barriers emitted by the render graph.
    pub barriers: usize,
    /// Number of transient images declared by the render graph.
    pub transients: usize,
    /// Scene draw calls (batches) recorded.
    pub draws: u32,
    /// Visible scene instances recorded.
    pub instances: u32,
    /// Scene triangles submitted.
    pub triangles: u64,
    /// Scene draws rejected by frustum culling.
    pub culled: u32,
    /// Active shadow cascades compiled for the frame.
    pub shadow_cascades: u32,
    /// Visible `Material::Hair` instances recorded.
    pub hair_draws: u32,
    /// Whether the render graph recompiled its topology on this frame.
    pub recompiled: bool,
}

fn shared_mesh(mesh: MeshId) -> bool {
    mesh.0 == crate::sprite::QUAD_MESH || mesh == crate::terrain::GRID_MESH || mesh == crate::terrain::QUARTER_MESH
}

struct NullTarget {
    extent: Extent2D,
    graph: FrameGraph,
    warm_transients: HashSet<(String, ImageDesc)>,
    rendered: bool,
    copied: bool,
    pixels: Vec<u8>,
}

struct NullPending {
    target: u32,
    copied: bool,
    has_ids: bool,
}

struct NullWindow {
    extent: Extent2D,
    graph: FrameGraph,
}

#[derive(Default)]
struct NullIdState {
    target: Option<u32>,
    extent: Extent2D,
    pixels: Vec<u32>,
    depth: Vec<f32>,
    blended_disabled: bool,
    bucket: (u32, u32),
    has_ids: bool,
    has_depth: bool,
}

struct NullMorphSource {
    base: Vec<Vertex>,
    ranges: Vec<MorphRangeGpu>,
    deltas: Vec<MorphDeltaGpu>,
    meta: MeshMeta,
    total_bytes: u64,
}

pub(crate) struct NullBackend {
    adapter: AdapterInfo,
    validation: bool,
    meshes: HashMap<u32, MeshMeta>,
    mesh_bytes: HashMap<u32, u64>,
    morph_sources: HashMap<u32, NullMorphSource>,
    morphed_meshes: HashMap<u32, (u32, Vec<Vertex>)>,
    textures: HashMap<u32, TextureMeta>,
    texture_bytes: HashMap<u32, u64>,
    free_slots: Vec<u32>,
    next_slot: u32,
    targets: HashMap<u32, NullTarget>,
    next_id: u32,
    window: Option<NullWindow>,
    pending: Option<NullPending>,
    offscreen_fault: bool,
    readbacks: Readbacks,
    ids: NullIdState,
    scratch: FrameScratch,
    colour_record: ColourRecord,
    frame_no: u64,
    last_offscreen: FrameStats,
    last_window: FrameStats,
    last_graph: Option<GraphInfo>,
    last_trace: Option<NullFrameTrace>,
    hint_offscreen: Option<ContentHint>,
    hint_window: Option<ContentHint>,
    upload_stats: UploadStats,
    queued_bytes: u64,
    queued_pending: bool,
    queued_retirements: u64,
    mesh_block_total: u64,
    mesh_block_used: u64,
    gi_key: u64,
    gi_bytes: u64,
    gi_rebuilds: u64,
    gi_failure: Option<(u64, String)>,
    glyph_store: u64,
    glyph_words: usize,
    glyph_bytes: u64,
    glyph_copied: u64,
    glyph_rebuilds: u64,
    glyph_failure: Option<(u64, String)>,
    variants: Variants,
    failed_variants: Option<VariantFailure>,
    fault: Option<BackgroundFault>,
    warm: bool,
    pipelines_created: u32,
    created_after_warm: u32,
    builtin_overrides: BTreeMap<String, Vec<u8>>,
    custom_shaders: BTreeMap<String, CustomShaderKind>,
    active_custom_surface: Option<String>,
    active_custom_post: Option<String>,
}

impl NullBackend {
    pub(crate) fn new(options: &GpuOptions) -> Result<Self, GpuError> {
        let mut backend = NullBackend {
            adapter: AdapterInfo {
                index: 0,
                name: "Specula Null Backend".to_string(),
                vendor_id: 0,
                device_id: 0,
                kind: AdapterKind::Virtual,
                api_version: (1, 0, 0),
                driver_version: 1,
            },
            validation: options.validation != Validation::Off,
            meshes: HashMap::new(),
            mesh_bytes: HashMap::new(),
            morph_sources: HashMap::new(),
            morphed_meshes: HashMap::new(),
            textures: HashMap::new(),
            texture_bytes: HashMap::new(),
            free_slots: Vec::new(),
            next_slot: 0,
            targets: HashMap::new(),
            next_id: 1,
            window: None,
            pending: None,
            offscreen_fault: false,
            readbacks: Readbacks::default(),
            ids: NullIdState::default(),
            scratch: FrameScratch::default(),
            colour_record: ColourRecord::default(),
            frame_no: 0,
            last_offscreen: FrameStats::default(),
            last_window: FrameStats::default(),
            last_graph: None,
            last_trace: None,
            hint_offscreen: None,
            hint_window: None,
            upload_stats: UploadStats::default(),
            queued_bytes: 0,
            queued_pending: false,
            queued_retirements: 0,
            mesh_block_total: NULL_MESH_BLOCK_BYTES,
            mesh_block_used: 0,
            gi_key: 0,
            gi_bytes: 0,
            gi_rebuilds: 0,
            gi_failure: None,
            glyph_store: 0,
            glyph_words: 0,
            glyph_bytes: 0,
            glyph_copied: 0,
            glyph_rebuilds: 0,
            glyph_failure: None,
            variants: Variants::default(),
            failed_variants: None,
            fault: None,
            warm: false,
            pipelines_created: 1,
            created_after_warm: 0,
            builtin_overrides: BTreeMap::new(),
            custom_shaders: BTreeMap::new(),
            active_custom_surface: None,
            active_custom_post: None,
        };
        // Pre-register the shared meshes every Gpu holds for its whole life.
        let quad = validate_mesh_streams(&[Vertex::default(); 4], &[0, 1, 2, 0, 2, 3], &MeshStreams::default())?;
        backend.meshes.insert(
            crate::sprite::QUAD_MESH,
            MeshMeta {
                bounds: quad.bounds,
                index_count: 6,
                joints: 0,
                has_skin: false,
                has_uvs: false,
                has_tangents: false,
            },
        );
        for (id, n) in [(crate::terrain::GRID_MESH, crate::terrain::GRID), (crate::terrain::QUARTER_MESH, crate::terrain::GRID / 2)] {
            let (v, i) = crate::terrain::grid_mesh(n);
            let grid = validate_mesh_streams(&v, &i, &MeshStreams::default())?;
            backend.meshes.insert(
                id.0,
                MeshMeta {
                    bounds: grid.bounds,
                    index_count: i.len() as u32,
                    joints: 0,
                    has_skin: false,
                    has_uvs: false,
                    has_tangents: false,
                },
            );
        }
        Ok(backend)
    }

    fn next_id(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id = if self.next_id >= crate::terrain::QUARTER_MESH.0 - 1 { 1 } else { self.next_id + 1 };
        id
    }

    fn alloc_slot(&mut self) -> Result<u32, GpuError> {
        if let Some(slot) = self.free_slots.pop() {
            return Ok(slot);
        }
        if self.next_slot >= NULL_MAX_TEXTURE_SLOTS {
            return Err(GpuError::limit(
                Limit::Textures,
                self.next_slot as u64 + 1,
                NULL_MAX_TEXTURE_SLOTS as u64,
            ));
        }
        let slot = self.next_slot;
        self.next_slot += 1;
        Ok(slot)
    }

    fn free_slot(&mut self, slot: u32) {
        self.free_slots.push(slot);
    }

    fn check_texture_levels(
        &self,
        width: u32,
        height: u32,
        format: TextureFormat,
        levels: &[&[u8]],
    ) -> Result<u64, GpuError> {
        let Some(&base) = levels.first() else {
            return Err(GpuError::new("upload_texture_levels: no levels given"));
        };
        check_pixels("upload_texture_levels", width, height, format, base)?;
        if width > NULL_MAX_IMAGE_DIM || height > NULL_MAX_IMAGE_DIM {
            return Err(GpuError::rejected(
                ErrorReason::TooLarge { width, height, max: NULL_MAX_IMAGE_DIM },
                format!("upload_texture_levels: size {width}x{height} exceeds {NULL_MAX_IMAGE_DIM} in a dimension"),
            ));
        }
        let full = crate::mip_count(width, height) as usize;
        if levels.len() > full {
            return Err(GpuError::new(format!(
                "upload_texture_levels: {} levels given; a {width}x{height} image has {full}",
                levels.len()
            )));
        }
        let mut total = 0u64;
        for (i, level) in levels.iter().enumerate() {
            let (w, h) = ((width >> i).max(1), (height >> i).max(1));
            check_pixels(&format!("upload_texture_levels (level {i})"), w, h, format, level)?;
            total = (total + level.len() as u64).div_ceil(4) * 4;
        }
        Ok(total)
    }

    fn register_mesh(&mut self, vertices: &[Vertex], indices: &[u32], streams: &MeshStreams, queued: bool) -> Result<MeshId, GpuError> {
        let validated = validate_mesh_streams(vertices, indices, streams)?;
        if validated.skin.is_some() {
            self.apply_variant_request(Variants { skinned: true, ..Variants::default() });
        }
        if validated.surface.is_some() {
            self.apply_variant_request(Variants { textured: true, ..Variants::default() });
        }
        let id = self.next_id();
        self.meshes.insert(
            id,
            MeshMeta {
                bounds: validated.bounds,
                index_count: indices.len() as u32,
                joints: validated.joints,
                has_skin: validated.skin.is_some(),
                has_uvs: validated.surface.is_some(),
                has_tangents: validated.surface.is_some(),
            },
        );
        self.mesh_bytes.insert(id, validated.total_bytes);
        if queued {
            self.mesh_block_used = self.mesh_block_used.saturating_add(validated.total_bytes);
            if self.mesh_block_used > self.mesh_block_total {
                self.mesh_block_total = self.mesh_block_used.div_ceil(NULL_MESH_BLOCK_BYTES) * NULL_MESH_BLOCK_BYTES;
            }
            self.queued_bytes = self.queued_bytes.saturating_add(validated.total_bytes);
            self.queued_pending = true;
        }
        Ok(MeshId(id))
    }

    fn register_texture(
        &mut self,
        width: u32,
        height: u32,
        format: TextureFormat,
        levels: &[&[u8]],
        queued: bool,
    ) -> Result<TextureId, GpuError> {
        let total = self.check_texture_levels(width, height, format, levels)?;
        let slot = self.alloc_slot()?;
        let id = self.next_id();
        self.textures.insert(
            id,
            TextureMeta {
                slot,
                extent: Extent2D { width, height },
                format,
                mip_levels: levels.len() as u32,
            },
        );
        self.texture_bytes.insert(id, total);
        if queued {
            self.queued_bytes = self.queued_bytes.saturating_add(total);
            self.queued_pending = true;
        }
        Ok(TextureId(id))
    }

    fn apply_variant_request(&mut self, want: Variants) {
        if let Some(fault) = self.fault.take() {
            let reason = match fault {
                BackgroundFault::Error => "injected background fault (error)",
                BackgroundFault::Panic => "injected background fault (panic)",
                BackgroundFault::FormError => "injected background fault (form error)",
            };
            let prev = self.failed_variants.take().unwrap_or(VariantFailure {
                skinned: false,
                textured: false,
                gi: false,
                gi_pixel: false,
                terrain: false,
                form: false,
                pipeline: String::new(),
                error: GpuError::new(reason),
            });
            self.failed_variants = Some(VariantFailure {
                skinned: prev.skinned || want.skinned,
                textured: prev.textured || want.textured,
                gi: prev.gi || want.gi,
                gi_pixel: prev.gi_pixel || want.gi_pixel,
                terrain: prev.terrain || want.terrain,
                form: prev.form || want.form,
                pipeline: "null_variant".to_string(),
                error: GpuError::new(reason),
            });
            return;
        }
        let added = (!self.variants.skinned && want.skinned)
            || (!self.variants.textured && want.textured)
            || (!self.variants.gi && want.gi)
            || (!self.variants.gi_pixel && want.gi_pixel)
            || (!self.variants.terrain && want.terrain)
            || (!self.variants.form && want.form);
        self.variants.skinned |= want.skinned;
        self.variants.textured |= want.textured;
        self.variants.gi |= want.gi;
        self.variants.gi_pixel |= want.gi_pixel;
        self.variants.terrain |= want.terrain;
        self.variants.form |= want.form;
        if added {
            self.pipelines_created += 1;
            if self.warm {
                self.created_after_warm += 1;
            }
        }
        if let Some(mut f) = self.failed_variants.take() {
            if self.variants.skinned {
                f.skinned = false;
            }
            if self.variants.textured {
                f.textured = false;
            }
            if self.variants.gi {
                f.gi = false;
            }
            if self.variants.gi_pixel {
                f.gi_pixel = false;
            }
            if self.variants.terrain {
                f.terrain = false;
            }
            if self.variants.form {
                f.form = false;
            }
            self.failed_variants =
                (f.skinned || f.textured || f.gi || f.gi_pixel || f.terrain || f.form).then_some(f);
        }
    }

    fn bind_gi(&mut self, frame: &FrameDesc, offscreen: bool) {
        if !frame.gi.active() {
            if !offscreen {
                self.gi_key = 0;
                self.gi_bytes = 0;
            }
            self.scratch.gi = crate::gi::GiBinding::default();
            return;
        }
        let per_pixel = frame.gi.quality.per_pixel();
        if offscreen {
            self.variants.gi |= !per_pixel;
            self.variants.gi_pixel |= per_pixel;
        } else {
            self.apply_variant_request(Variants {
                gi: !per_pixel,
                gi_pixel: per_pixel,
                ..Variants::default()
            });
        }
        if self.gi_failure.as_ref().is_some_and(|(k, _)| *k == frame.gi.key) {
            self.scratch.gi = crate::gi::GiBinding::default();
            return;
        }
        if self.gi_key != frame.gi.key {
            match crate::gi::words(&frame.gi) {
                Ok(words) => {
                    self.gi_key = frame.gi.key;
                    self.gi_bytes = (words.len() * 4) as u64;
                    self.gi_rebuilds += 1;
                    self.gi_failure = None;
                }
                Err(e) => {
                    self.gi_failure = Some((frame.gi.key, e.to_string()));
                    self.scratch.gi = crate::gi::GiBinding::default();
                    return;
                }
            }
        }
        let ready = if per_pixel { self.variants.gi_pixel } else { self.variants.gi };
        if ready {
            let (view_scale, view_lo) = if frame.gi.view == GiView::Irradiance {
                crate::gi::irradiance_view(crate::gi::irradiance_range(frame.gi.volumes))
            } else {
                (1.0, 0.0)
            };
            self.scratch.gi = crate::gi::GiBinding {
                address: 0x1000,
                volumes: frame.gi.volumes.len() as u32,
                visibility: true,
                view: frame.gi.view,
                quality: frame.gi.quality,
                view_scale,
                view_lo,
            };
        } else {
            self.scratch.gi = crate::gi::GiBinding::default();
        }
    }

    fn bind_glyphs(&mut self, frame: &FrameDesc) {
        let text = &frame.text;
        if text.words.is_empty() {
            self.scratch.glyph_store = (0, 0);
            return;
        }
        if let Err(e) = crate::glyphs::check(text) {
            self.glyph_failure = Some((text.store, e.to_string()));
            self.scratch.glyph_store = (0, 0);
            return;
        }
        self.glyph_failure = None;
        if self.glyph_store != text.store || text.words.len() > self.glyph_words {
            let delta = if self.glyph_store == text.store {
                text.words.len().saturating_sub(self.glyph_words)
            } else {
                self.glyph_rebuilds += 1;
                text.words.len()
            };
            self.glyph_store = text.store;
            self.glyph_words = text.words.len();
            self.glyph_bytes = (self.glyph_words * 4) as u64;
            self.glyph_copied = self.glyph_copied.saturating_add(delta as u64);
        }
        self.scratch.glyph_store = (0x2000, self.glyph_words as u32);
    }

    fn compute_draw_stats(&self, frame: &FrameDesc) -> (DrawStats, u32) {
        let mut draw_calls = 0u32;
        let mut instances = 0u32;
        let mut triangles = 0u64;
        let mut unbatched_draw_calls = 0u32;
        let mut hair_draws = 0u32;
        let mut terrain_patches = 0u32;
        let mut terrain_triangles = 0u64;
        let mut water_draws = 0u32;
        for batch in &self.scratch.plan.batches {
            if batch.material == Material::Terrain && !self.variants.terrain {
                continue;
            }
            if batch.skinned && !self.variants.skinned {
                continue;
            }
            if batch.textured && !self.variants.textured {
                continue;
            }
            if let Some(meta) = self.meshes.get(&batch.mesh.0) {
                let tris = (meta.index_count as u64 / 3) * (batch.count as u64);
                draw_calls += 1;
                instances += batch.count;
                unbatched_draw_calls += batch.count;
                triangles += tris;
                match batch.material {
                    Material::Hair => hair_draws += batch.count,
                    Material::Terrain => {
                        terrain_patches += batch.count;
                        terrain_triangles += tris;
                    }
                    Material::Water => water_draws += batch.count,
                    _ => {}
                }
            }
        }
        let mut shadow_draw_calls = 0u32;
        let mut shadow_instances = 0u32;
        let mut shadow_triangles = 0u64;
        for batch in &self.scratch.shadow.batches {
            if let Some(meta) = self.meshes.get(&batch.mesh.0) {
                shadow_draw_calls += 1;
                shadow_instances += batch.count;
                shadow_triangles += (meta.index_count as u64 / 3) * (batch.count as u64);
            }
        }
        let stats = DrawStats {
            submitted: frame.draws.len() as u32,
            culled: self.scratch.plan.culled,
            draw_calls,
            instances,
            triangles,
            pipeline_binds: draw_calls,
            unbatched_draw_calls,
            shadow_cascades: self.scratch.shadow.data.count,
            shadow_draw_calls,
            shadow_instances,
            shadow_triangles,
            overlay_quads: frame.overlay.len() as u32,
            sprites: self.scratch.two_d.sprites,
            tile_chunks: self.scratch.two_d.tile_chunks,
            shapes: self.scratch.two_d.shapes,
            culled_2d: self.scratch.two_d.culled,
            draw_calls_2d: self.scratch.two_d.batches.len() as u32,
            triangles_2d: (self.scratch.two_d.drawn as u64) * 2,
            shadow_sprites: self.scratch.two_d.casters,
            particles: frame.effects.particles.len() as u32,
            particle_draw_calls: u32::from(!frame.effects.particles.is_empty()),
            decals: self.scratch.effects.decals.len() as u32,
            decal_draw_calls: u32::from(!self.scratch.effects.decals.is_empty()),
            terrain_patches,
            terrain_triangles,
            water_draws,
        };
        (stats, hair_draws)
    }

    fn build_trace(
        graph: &FrameGraph,
        draw_stats: &DrawStats,
        shadow_cascades: u32,
        hair_draws: u32,
    ) -> NullFrameTrace {
        let info = graph.info();
        let barriers = info.barrier_count();
        let passes = info.passes.iter().map(|p| p.name).collect();
        let transients = graph.compiled().map_or(0, |c| {
            c.resources()
                .iter()
                .filter(|r| matches!(r.kind, ResourceKind::Transient { .. }))
                .count()
        });
        NullFrameTrace {
            passes,
            barriers,
            transients,
            draws: draw_stats.draw_calls,
            instances: draw_stats.instances,
            triangles: draw_stats.triangles,
            culled: draw_stats.culled,
            shadow_cascades,
            hair_draws,
            recompiled: graph.frame_stats(barriers as u32).recompiled,
        }
    }

    fn render_frame(
        &mut self,
        target: TargetId,
        frame: &FrameDesc,
        ids: Option<crate::idbuffer::IdCapture<'_>>,
        wait: bool,
        copy: bool,
    ) -> Result<(), GpuError> {
        let copy = copy && !wait;
        self.settle_offscreen(true)?;
        check_frame(&self.meshes, &self.textures, frame)?;
        self.flush_uploads()?;
        if !self.targets.contains_key(&target.0) {
            return Err(GpuError::unknown(IdKind::Target, target.0, ""));
        }
        self.bind_gi(frame, true);
        self.bind_glyphs(frame);
        let extent = self.targets.get(&target.0).expect("checked").extent;

        let prepared = prepare_frame(&self.meshes, &self.textures, frame, extent, &mut self.scratch);
        if ids.is_some() {
            self.hint_offscreen = Some(ContentHint::of(frame, &self.scratch));
        }

        let env = &frame.environment;
        let want_shadow = env.shadow.enabled && (frame.form == crate::FormView::World || frame.form.is_lit_aov());
        let shadow = (want_shadow && self.scratch.shadow.data.count > 0).then(|| shadow_desc(&env.shadow));
        let mode = PostMode::of(env).fit(extent);
        let shape = FrameShape {
            out_name: "target",
            format: LDR_FORMAT,
            extent,
            prior: Prior::Discard { after: SyncStage::Transfer },
            fin: Final::TransferSrc,
            mode,
            shadow,
            overlay: !frame.overlay.is_empty(),
            two_d: !frame.draws_2d.is_empty(),
            ssao: crate::ssao::ssao_extent(env, extent),
            particles: !frame.effects.particles.is_empty(),
            decals: !self.scratch.effects.decals.is_empty(),
            water: self.scratch.plan.batches.iter().any(|b| b.material == Material::Water),
            blended: crate::frame_plan::has_scene_blended(frame, &self.scratch.plan),
            flash: false,
            flash_reset: false,
            custom_post: self.active_custom_post.is_some(),
        };

        let (draw_stats, hair_draws) = self.compute_draw_stats(frame);

        let t = self.targets.get_mut(&target.0).expect("checked");
        let _res = declare_frame(&mut t.graph, &shape);
        if let Some(cap) = ids {
            self.ids.bucket = crate::idbuffer::bucket_for(extent, self.ids.bucket);
            crate::idbuffer::declare(&mut t.graph, extent, self.ids.bucket, cap.depth);
        }
        t.graph.compile()?;

        // Record realized transients so target_images_missing reports 0 after render.
        t.warm_transients.clear();
        if let Some(compiled) = t.graph.compiled() {
            for res in compiled.resources() {
                if let ResourceKind::Transient { desc, .. } = res.kind {
                    t.warm_transients.insert((res.name.to_string(), desc));
                }
            }
        }

        // Fill deterministic RGBA8 output from clear_color (plus draw marker on pixel 0 if drawn).
        let clear = [
            (frame.clear_color[0].clamp(0.0, 1.0) * 255.0).round() as u8,
            (frame.clear_color[1].clamp(0.0, 1.0) * 255.0).round() as u8,
            (frame.clear_color[2].clamp(0.0, 1.0) * 255.0).round() as u8,
            (frame.clear_color[3].clamp(0.0, 1.0) * 255.0).round() as u8,
        ];
        let pixel_count = extent.width as usize * extent.height as usize;
        t.pixels.resize(pixel_count * 4, 0);
        for px in t.pixels.as_chunks_mut::<4>().0 {
            px.copy_from_slice(&clear);
        }
        if draw_stats.draw_calls > 0 && !t.pixels.is_empty() {
            if let Some(&(idx, _)) = self.scratch.plan.entries.first() {
                let c = frame.draws[idx].color;
                t.pixels[0] = (c[0].clamp(0.0, 1.0) * 255.0).round() as u8;
                t.pixels[1] = (c[1].clamp(0.0, 1.0) * 255.0).round() as u8;
                t.pixels[2] = (c[2].clamp(0.0, 1.0) * 255.0).round() as u8;
                t.pixels[3] = (c[3].clamp(0.0, 1.0) * 255.0).round() as u8;
            }
        }

        // Record colour draws & synthetic ID buffer when requested.
        if let Some(cap) = ids {
            let (draw_ids, occluders, want_depth) = (cap.ids, cap.occluders, cap.depth);
            self.colour_record.draws.clear();
            self.colour_record.draws_2d.clear();
            for batch in &self.scratch.plan.batches {
                let start = batch.first as usize;
                let end = start + batch.count as usize;
                let skipped = self.scratch.plan.entries[start..end]
                    .iter()
                    .any(|(i, _)| self.colour_record.skip.contains(i));
                if skipped {
                    continue;
                }
                for &(i, _) in &self.scratch.plan.entries[start..end] {
                    self.colour_record.draws.push(i as u32);
                }
            }
            for &i in &self.scratch.two_d.order {
                self.colour_record.draws_2d.push(i);
            }
            self.ids.target = Some(target.0);
            self.ids.extent = extent;
            self.ids.has_ids = true;
            self.ids.has_depth = want_depth;
            self.ids.pixels.clear();
            self.ids.pixels.resize(pixel_count, 0);
            if want_depth {
                let clear_z = if frame.reverse_z { 0.0 } else { 1.0 };
                self.ids.depth.clear();
                self.ids.depth.resize(pixel_count, clear_z);
            }
            let first_opaque_id = self
                .scratch
                .plan
                .entries
                .iter()
                .filter(|&&(i, _)| !frame.draws[i].material.blended())
                .map(|&(i, _)| draw_ids.get(i).copied().unwrap_or(0))
                .find(|&id| id != 0);
            if let Some(id) = first_opaque_id {
                let cx = extent.width / 2;
                let cy = extent.height / 2;
                let occluded = occluders.iter().any(|&[x, y, w, h]| {
                    w > 0 && h > 0 && cx >= x && cx < x.saturating_add(w) && cy >= y && cy < y.saturating_add(h)
                });
                if !occluded {
                    let idx = (cy * extent.width + cx) as usize;
                    self.ids.pixels[idx] = id;
                    if want_depth {
                        self.ids.depth[idx] = 0.5;
                    }
                }
            }
        } else {
            self.ids.target = None;
            self.ids.has_ids = false;
            self.ids.has_depth = false;
        }

        let frame_no = self.frame_no + 1;
        self.frame_no = frame_no;
        t.rendered = true;
        t.copied = false;
        if !wait {
            self.pending = Some(NullPending { target: target.0, copied: copy, has_ids: ids.is_some() });
            if copy {
                self.readbacks.gpu_copies += 1;
            }
        }

        let barriers = t.graph.info().barrier_count() as u32;
        let graph_stats = t.graph.frame_stats(barriers);
        self.last_graph = Some(t.graph.info().clone());
        self.last_trace = Some(Self::build_trace(
            &t.graph,
            &draw_stats,
            self.scratch.shadow.data.count,
            hair_draws,
        ));
        self.last_offscreen = FrameStats {
            frame: frame_no,
            path: FramePath::Offscreen,
            width: extent.width,
            height: extent.height,
            timestamps_supported: false,
            timestamp_error: None,
            gpu: None,
            cpu: CpuTiming::default(),
            draws: draw_stats,
            pipelines: self.pipeline_stats(),
            memory: self.memory_stats(),
            graph: graph_stats,
            draw_buffer_bytes: (prepared.total_units as u64) * crate::frame_plan::RECORD_SIZE,
            flash: FlashGrid::default(),
        };
        Ok(())
    }

    fn pipeline_stats(&self) -> PipelineStats {
        PipelineStats {
            created: self.pipelines_created,
            created_after_warm: self.created_after_warm,
            warm: self.warm,
            create_ms: 0.0,
            cache: PipelineCacheLoad::NotProvided,
            created_background: 0,
            background_ms: 0.0,
            background_pending: false,
            background_failed: u32::from(self.failed_variants.is_some()),
        }
    }
}

impl RenderBackend for NullBackend {
    fn backend_kind(&self) -> BackendKind {
        BackendKind::Null
    }

    fn shader_target(&self) -> ShaderTarget {
        ShaderTarget::Null
    }

    fn adapter(&self) -> &AdapterInfo {
        &self.adapter
    }

    fn memory_stats(&self) -> MemoryStats {
        let mesh_bytes: u64 = self.mesh_bytes.values().sum();
        let tex_bytes: u64 = self.texture_bytes.values().sum();
        let target_bytes: u64 = self
            .targets
            .values()
            .map(|t| t.extent.width as u64 * t.extent.height as u64 * 4)
            .sum();
        MemoryStats {
            allocations: (self.mesh_bytes.len() + self.texture_bytes.len() + self.targets.len()) as u32,
            by_kind: vec![
                (MemoryKind::Meshes, mesh_bytes),
                (MemoryKind::Textures, tex_bytes),
                (MemoryKind::RenderTargets, target_bytes),
            ],
            total_bytes: mesh_bytes + tex_bytes + target_bytes,
            ..MemoryStats::default()
        }
    }

    fn validation_enabled(&self) -> bool {
        self.validation
    }

    fn take_validation_messages(&mut self) -> Vec<ValidationMessage> {
        Vec::new()
    }

    fn close(self: Box<Self>) -> Vec<ValidationMessage> {
        Vec::new()
    }

    fn upload_mesh(&mut self, vertices: &[Vertex], indices: &[u32], streams: &MeshStreams) -> Result<MeshId, GpuError> {
        self.register_mesh(vertices, indices, streams, false)
    }

    fn destroy_mesh(&mut self, mesh: MeshId) {
        if shared_mesh(mesh) {
            return;
        }
        self.morphed_meshes.remove(&mesh.0);
        self.meshes.remove(&mesh.0);
        if let Some(bytes) = self.mesh_bytes.remove(&mesh.0) {
            self.mesh_block_used = self.mesh_block_used.saturating_sub(bytes);
        }
    }

    fn upload_morph_source(
        &mut self,
        base: &[Vertex],
        indices: &[u32],
        streams: &MeshStreams<'_>,
        deltas_per_vert: &[&[MorphDeltaInput]],
    ) -> Result<MorphSourceId, GpuError> {
        let validated = validate_mesh_streams(base, indices, streams)?;
        let csr = pack_morph_csr(base.len(), deltas_per_vert)?;
        if validated.skin.is_some() {
            self.apply_variant_request(Variants { skinned: true, ..Variants::default() });
        }
        if validated.surface.is_some() {
            self.apply_variant_request(Variants { textured: true, ..Variants::default() });
        }
        let meta = MeshMeta {
            bounds: expand_bounds(validated.bounds, csr.max_displacement),
            index_count: indices.len() as u32,
            joints: validated.joints,
            has_skin: validated.skin.is_some(),
            has_uvs: validated.surface.is_some(),
            has_tangents: validated.surface.is_some(),
        };
        let id = self.next_id();
        self.morph_sources.insert(
            id,
            NullMorphSource {
                base: base.to_vec(),
                ranges: csr.ranges,
                deltas: csr.deltas,
                meta,
                total_bytes: validated.total_bytes,
            },
        );
        Ok(MorphSourceId(id))
    }

    fn alloc_morphed_mesh(&mut self, src: MorphSourceId) -> Result<MeshId, GpuError> {
        let Some(s) = self.morph_sources.get(&src.0) else {
            return Err(GpuError::unknown(IdKind::MorphSource, src.0, " in alloc_morphed_mesh"));
        };
        let (meta, total_bytes, base) = (s.meta, s.total_bytes, s.base.clone());
        let id = self.next_id();
        self.meshes.insert(id, meta);
        self.mesh_bytes.insert(id, total_bytes);
        self.morphed_meshes.insert(id, (src.0, base));
        Ok(MeshId(id))
    }

    fn dispatch_morph(&mut self, src: MorphSourceId, dst: MeshId, weights: &[f32]) -> Result<(), GpuError> {
        let Some(s) = self.morph_sources.get(&src.0) else {
            return Err(GpuError::unknown(IdKind::MorphSource, src.0, " in dispatch_morph"));
        };
        let Some((owner, _)) = self.morphed_meshes.get(&dst.0) else {
            return Err(GpuError::unknown(IdKind::Mesh, dst.0, " in dispatch_morph"));
        };
        if *owner != src.0 {
            return Err(GpuError::new(format!(
                "dispatch_morph: mesh {} belongs to morph source {}, not {}",
                dst.0, owner, src.0
            )));
        }
        check_morph_weights(weights)?;
        let out = eval_morph_cpu(&s.base, &s.ranges, &s.deltas, weights);
        if let Some((_, verts)) = self.morphed_meshes.get_mut(&dst.0) {
            *verts = out;
        }
        Ok(())
    }

    fn retire_morph_source(&mut self, src: MorphSourceId) {
        if self.morph_sources.remove(&src.0).is_some() {
            self.queued_retirements += 1;
        }
    }

    fn read_morphed_vertices(&mut self, mesh: MeshId) -> Result<Vec<Vertex>, GpuError> {
        self.morphed_meshes
            .get(&mesh.0)
            .map(|(_, v)| v.clone())
            .ok_or_else(|| GpuError::unknown(IdKind::Mesh, mesh.0, " in read_morphed_vertices"))
    }

    fn queue_mesh(&mut self, vertices: &[Vertex], indices: &[u32], streams: &MeshStreams) -> Result<MeshId, GpuError> {
        self.register_mesh(vertices, indices, streams, true)
    }

    fn queue_texture_levels(
        &mut self,
        width: u32,
        height: u32,
        format: TextureFormat,
        levels: &[&[u8]],
        _sampler: TextureSampler,
    ) -> Result<TextureId, GpuError> {
        self.register_texture(width, height, format, levels, true)
    }

    fn queue_texture(
        &mut self,
        width: u32,
        height: u32,
        format: TextureFormat,
        pixels: &[u8],
    ) -> Result<TextureId, GpuError> {
        self.register_texture(width, height, format, &[pixels], true)
    }

    fn retire_mesh(&mut self, mesh: MeshId) {
        if shared_mesh(mesh) {
            return;
        }
        self.morphed_meshes.remove(&mesh.0);
        if self.meshes.remove(&mesh.0).is_some() {
            if let Some(bytes) = self.mesh_bytes.remove(&mesh.0) {
                self.mesh_block_used = self.mesh_block_used.saturating_sub(bytes);
            }
            self.queued_retirements += 1;
        }
    }

    fn retire_texture(&mut self, texture: TextureId) {
        if let Some(meta) = self.textures.remove(&texture.0) {
            self.texture_bytes.remove(&texture.0);
            self.free_slot(meta.slot);
            self.queued_retirements += 1;
        }
    }

    fn flush_uploads(&mut self) -> Result<(), GpuError> {
        if self.queued_pending || self.queued_retirements > 0 {
            if self.queued_pending {
                self.upload_stats.batches += 1;
                self.upload_stats.bytes = self.upload_stats.bytes.saturating_add(self.queued_bytes);
                self.queued_bytes = 0;
                self.queued_pending = false;
            }
            if self.queued_retirements > 0 {
                self.upload_stats.freed = self.upload_stats.freed.saturating_add(self.queued_retirements);
                self.queued_retirements = 0;
            }
        }
        Ok(())
    }

    fn upload_stats(&self) -> UploadStats {
        self.upload_stats
    }

    fn mesh_space(&self) -> (u64, u64, u64) {
        (
            self.mesh_block_total.saturating_sub(self.mesh_block_used),
            self.mesh_block_total,
            NULL_MESH_BLOCK_BYTES,
        )
    }

    fn grow_mesh_space(&mut self) -> Result<(), GpuError> {
        self.mesh_block_total = self.mesh_block_total.saturating_add(NULL_MESH_BLOCK_BYTES);
        Ok(())
    }

    fn mesh_fits(&mut self, bytes: u64) -> bool {
        self.mesh_block_total.saturating_sub(self.mesh_block_used) >= bytes
    }

    fn mesh_growing(&self) -> bool {
        false
    }

    fn upload_slot_free(&self) -> bool {
        true
    }

    fn create_target(&mut self, width: u32, height: u32) -> Result<TargetId, GpuError> {
        if width == 0 || height == 0 || width > NULL_MAX_IMAGE_DIM || height > NULL_MAX_IMAGE_DIM {
            return Err(GpuError::new(format!(
                "create_target: size {width}x{height} must be 1..={NULL_MAX_IMAGE_DIM} in each dimension"
            )));
        }
        let id = self.next_id();
        self.targets.insert(
            id,
            NullTarget {
                extent: Extent2D { width, height },
                graph: FrameGraph::new(id),
                warm_transients: HashSet::new(),
                rendered: false,
                copied: false,
                pixels: Vec::new(),
            },
        );
        Ok(TargetId(id))
    }

    fn prewarm_target(
        &mut self,
        target: TargetId,
        env: &Environment,
        ids: bool,
        content: Option<ContentHint>,
        _until: Instant,
    ) -> Result<bool, GpuError> {
        let hint = content
            .or(self.hint_offscreen)
            .or(self.hint_window)
            .unwrap_or(ContentHint { shadow_casters: true, ..ContentHint::default() });
        let custom_post = self.active_custom_post.is_some();
        let Some(t) = self.targets.get_mut(&target.0) else {
            return Err(GpuError::unknown(IdKind::Target, target.0, ""));
        };
        let extent = t.extent;
        let shape = FrameShape {
            out_name: "target",
            format: LDR_FORMAT,
            extent,
            prior: Prior::Discard { after: SyncStage::Transfer },
            fin: Final::TransferSrc,
            mode: PostMode::of(env).fit(extent),
            shadow: (env.shadow.enabled && hint.shadow_casters).then(|| shadow_desc(&env.shadow)),
            overlay: hint.overlay,
            two_d: hint.two_d,
            ssao: crate::ssao::ssao_extent(env, extent),
            particles: hint.particles,
            decals: hint.decals,
            water: hint.water,
            blended: hint.blended,
            flash: false,
            flash_reset: false,
            custom_post,
        };
        declare_frame(&mut t.graph, &shape);
        if ids {
            crate::idbuffer::declare(&mut t.graph, extent, crate::idbuffer::bucket_for(extent, self.ids.bucket), false);
        }
        t.graph.compile()?;
        if let Some(compiled) = t.graph.compiled() {
            for res in compiled.resources() {
                if let ResourceKind::Transient { desc, .. } = res.kind {
                    t.warm_transients.insert((res.name.to_string(), desc));
                }
            }
        }
        Ok(true)
    }

    fn target_images_missing(&self, target: TargetId) -> usize {
        let Some(t) = self.targets.get(&target.0) else {
            return 0;
        };
        let Some(compiled) = t.graph.compiled() else {
            return 0;
        };
        compiled
            .resources()
            .iter()
            .filter_map(|r| match r.kind {
                ResourceKind::Transient { desc, .. } => Some((r.name, desc)),
                _ => None,
            })
            .filter(|&(name, desc)| !t.warm_transients.contains(&(name.to_string(), desc)))
            .count()
    }

    fn destroy_target(&mut self, target: TargetId) {
        if self.pending.as_ref().is_some_and(|p| p.target == target.0) {
            let _ = self.settle_offscreen(true);
        }
        self.targets.remove(&target.0);
        if self.ids.target == Some(target.0) {
            self.ids.target = None;
            self.ids.has_ids = false;
            self.ids.has_depth = false;
        }
    }

    fn render(&mut self, target: TargetId, frame: &FrameDesc) -> Result<(), GpuError> {
        self.render_frame(target, frame, None, true, false)
    }

    fn render_async(
        &mut self,
        target: TargetId,
        frame: &FrameDesc,
        ids: Option<(&[u32], &[[u32; 4]])>,
    ) -> Result<(), GpuError> {
        if let Some((ids, occluders)) = ids {
            check_ids(frame, ids, occluders)?;
        }
        let cap = ids.map(|(ids, occluders)| crate::idbuffer::IdCapture { ids, occluders, depth: false });
        self.render_frame(target, frame, cap, false, true)
    }

    fn render_async_timings(&mut self, target: TargetId, frame: &FrameDesc) -> Result<(), GpuError> {
        self.render_frame(target, frame, None, false, false)
    }

    fn render_async_with_ids_depth(
        &mut self,
        target: TargetId,
        frame: &FrameDesc,
        ids: &[u32],
        copy_color: bool,
    ) -> Result<(), GpuError> {
        check_ids(frame, ids, &[])?;
        let cap = crate::idbuffer::IdCapture { ids, occluders: &[], depth: true };
        self.render_frame(target, frame, Some(cap), false, copy_color)
    }

    fn land_ids_depth(
        &mut self,
        target: TargetId,
        roi: [u32; 4],
        sparse: Option<&[[u32; 2]]>,
        copy_color: bool,
    ) -> Result<crate::LandedIdsDepth, GpuError> {
        if self.pending.is_some() {
            return Err(GpuError::new(
                "land_ids_depth: an asynchronous render is still in flight (settle_offscreen first)",
            ));
        }
        {
            let t = self
                .targets
                .get(&target.0)
                .ok_or_else(|| GpuError::unknown(IdKind::Target, target.0, ""))?;
            if copy_color && (!t.rendered || !t.copied) {
                return Err(GpuError::new(format!(
                    "land_ids_depth: target {}'s last render did not copy colour in its submission (pass copy_color=true)",
                    target.0
                )));
            }
        }
        let (ids, depth) = if let Some(pts) = sparse {
            let (mut ids_out, mut dep_out) = (Vec::with_capacity(pts.len()), Vec::with_capacity(pts.len()));
            for &[px, py] in pts {
                let iv = self.read_ids_roi(target, px, py, 1, 1)?;
                let dv = self.read_depth_rect(target, px, py, 1, 1)?;
                ids_out.push(iv.first().copied().unwrap_or(0));
                dep_out.push(dv.first().copied().unwrap_or(0.0));
            }
            (ids_out, dep_out)
        } else {
            let [rx, ry, rw, rh] = roi;
            (self.read_ids_roi(target, rx, ry, rw, rh)?, self.read_depth_rect(target, rx, ry, rw, rh)?)
        };
        let color = if copy_color {
            let pixels = self.targets.get(&target.0).expect("checked").pixels.clone();
            self.readbacks.host_reads += 1;
            Some(pixels)
        } else {
            None
        };
        Ok((ids, depth, color))
    }

    fn readbacks(&self) -> Readbacks {
        self.readbacks
    }

    fn offscreen_pending(&self) -> bool {
        self.pending.is_some()
    }

    fn offscreen_pending_target(&self) -> Option<TargetId> {
        self.pending.as_ref().map(|p| TargetId(p.target))
    }

    fn settle_offscreen(&mut self, wait: bool) -> Result<bool, GpuError> {
        self.settle_offscreen_within(if wait { None } else { Some(Duration::ZERO) })
    }

    fn settle_offscreen_within(&mut self, _limit: Option<Duration>) -> Result<bool, GpuError> {
        let Some(p) = self.pending.take() else {
            return Ok(true);
        };
        if std::mem::take(&mut self.offscreen_fault) {
            return Err(GpuError::from_code(
                "null offscreen render failed: injected device lost",
                DEVICE_LOST_CODE,
            ));
        }
        if let Some(t) = self.targets.get_mut(&p.target) {
            t.copied = p.copied;
        }
        if !p.has_ids && self.ids.target == Some(p.target) {
            self.ids.has_ids = false;
        }
        Ok(true)
    }

    fn inject_offscreen_fault(&mut self) {
        self.offscreen_fault = true;
    }

    fn upload_texture(
        &mut self,
        width: u32,
        height: u32,
        format: TextureFormat,
        pixels: &[u8],
    ) -> Result<TextureId, GpuError> {
        self.register_texture(width, height, format, &[pixels], false)
    }

    fn update_texture(
        &mut self,
        texture: TextureId,
        x: u32,
        y: u32,
        width: u32,
        height: u32,
        pixels: &[u8],
    ) -> Result<(), GpuError> {
        let t = self
            .textures
            .get(&texture.0)
            .copied()
            .ok_or_else(|| GpuError::unknown(IdKind::Texture, texture.0, ""))?;
        if t.mip_levels > 1 {
            return Err(GpuError::new(format!(
                "update_texture: texture {} has {} mip levels (a material texture); upload it again instead",
                texture.0, t.mip_levels
            )));
        }
        check_pixels("update_texture", width, height, t.format, pixels)?;
        if x as u64 + width as u64 > t.extent.width as u64 || y as u64 + height as u64 > t.extent.height as u64 {
            return Err(GpuError::rejected(
                ErrorReason::RegionOutside {
                    x,
                    y,
                    width,
                    height,
                    texture_width: t.extent.width,
                    texture_height: t.extent.height,
                },
                format!(
                    "update_texture: region {width}x{height} at ({x}, {y}) leaves the {}x{} texture",
                    t.extent.width, t.extent.height
                ),
            ));
        }
        self.queued_bytes = self.queued_bytes.saturating_add(pixels.len() as u64);
        self.queued_pending = true;
        Ok(())
    }

    fn upload_texture_levels(
        &mut self,
        width: u32,
        height: u32,
        format: TextureFormat,
        levels: &[&[u8]],
        _sampler: TextureSampler,
    ) -> Result<TextureId, GpuError> {
        self.register_texture(width, height, format, levels, false)
    }

    fn destroy_texture(&mut self, texture: TextureId) {
        if let Some(meta) = self.textures.remove(&texture.0) {
            self.texture_bytes.remove(&texture.0);
            self.free_slot(meta.slot);
        }
    }

    fn has_texture(&self, texture: TextureId) -> bool {
        self.textures.contains_key(&texture.0)
    }

    fn read_landed(&mut self, target: TargetId) -> Result<Option<(Vec<u8>, IdImage)>, GpuError> {
        if self.pending.is_some() {
            return Ok(None);
        }
        let t = self
            .targets
            .get(&target.0)
            .ok_or_else(|| GpuError::unknown(IdKind::Target, target.0, ""))?;
        if !t.rendered || !t.copied {
            return Err(GpuError::new(format!(
                "read_landed: target {}'s last render was not copied back in its submission (render_async with the copy)",
                target.0
            )));
        }
        if self.ids.target != Some(target.0) || !self.ids.has_ids {
            return Err(GpuError::new(format!(
                "read_ids: target {} was not the last ID render",
                target.0
            )));
        }
        let pixels = t.pixels.clone();
        let id_img = IdImage {
            width: self.ids.extent.width,
            height: self.ids.extent.height,
            ids: self.ids.pixels.clone(),
        };
        self.readbacks.host_reads += 1;
        Ok(Some((pixels, id_img)))
    }

    fn read_rgba8(&mut self, target: TargetId) -> Result<Vec<u8>, GpuError> {
        if self.pending.as_ref().is_some_and(|p| p.target == target.0) {
            self.settle_offscreen(true)?;
        }
        let t = self
            .targets
            .get(&target.0)
            .ok_or_else(|| GpuError::unknown(IdKind::Target, target.0, ""))?;
        if !t.rendered {
            return Err(GpuError::new(format!(
                "read_rgba8: target {} has not been rendered yet",
                target.0
            )));
        }
        if !t.copied {
            self.readbacks.gpu_copies += 1;
        }
        self.readbacks.host_reads += 1;
        Ok(t.pixels.clone())
    }

    fn render_with_ids(
        &mut self,
        target: TargetId,
        frame: &FrameDesc,
        ids: &[u32],
        occluders: &[[u32; 4]],
    ) -> Result<(), GpuError> {
        check_ids(frame, ids, occluders)?;
        let cap = crate::idbuffer::IdCapture { ids, occluders, depth: false };
        self.render_frame(target, frame, Some(cap), true, false)
    }

    fn render_with_ids_depth(
        &mut self,
        target: TargetId,
        frame: &FrameDesc,
        ids: &[u32],
    ) -> Result<(), GpuError> {
        check_ids(frame, ids, &[])?;
        let cap = crate::idbuffer::IdCapture { ids, occluders: &[], depth: true };
        self.render_frame(target, frame, Some(cap), true, false)
    }

    fn read_ids(&mut self, target: TargetId) -> Result<IdImage, GpuError> {
        self.settle_offscreen(true)?;
        self.targets
            .get(&target.0)
            .ok_or_else(|| GpuError::unknown(IdKind::Target, target.0, ""))?;
        if self.ids.target != Some(target.0) || !self.ids.has_ids {
            return Err(GpuError::new(format!(
                "read_ids: target {} was not the last ID render",
                target.0
            )));
        }
        Ok(IdImage {
            width: self.ids.extent.width,
            height: self.ids.extent.height,
            ids: self.ids.pixels.clone(),
        })
    }

    fn read_ids_rect(&mut self, target: TargetId, rect: [u32; 4]) -> Result<IdImage, GpuError> {
        let full = self.read_ids(target)?;
        let x0 = rect[0].min(full.width);
        let y0 = rect[1].min(full.height);
        let x1 = rect[2].min(full.width).max(x0);
        let y1 = rect[3].min(full.height).max(y0);
        let rw = x1 - x0;
        let rh = y1 - y0;
        let mut out = Vec::with_capacity((rw * rh) as usize);
        for y in y0..y1 {
            let row = (y * full.width) as usize;
            out.extend_from_slice(&full.ids[row + x0 as usize..row + x1 as usize]);
        }
        Ok(IdImage { width: rw, height: rh, ids: out })
    }

    fn read_ids_roi(
        &self,
        target: TargetId,
        x: u32,
        y: u32,
        width: u32,
        height: u32,
    ) -> Result<Vec<u32>, GpuError> {
        self.targets
            .get(&target.0)
            .ok_or_else(|| GpuError::unknown(IdKind::Target, target.0, ""))?;
        if self.pending.is_some() {
            return Err(GpuError::new(
                "read_ids_roi: an asynchronous render is still in flight (settle_offscreen first)",
            ));
        }
        if self.ids.target != Some(target.0) || !self.ids.has_ids {
            return Err(GpuError::new(format!(
                "read_ids_roi: target {} was not the last ID render",
                target.0
            )));
        }
        let e = self.ids.extent;
        if x as u64 + width as u64 > e.width as u64 || y as u64 + height as u64 > e.height as u64 {
            return Err(GpuError::rejected(
                ErrorReason::RegionOutside { x, y, width, height, texture_width: e.width, texture_height: e.height },
                format!("read_ids_roi: region {width}x{height} at ({x}, {y}) leaves the {}x{} target", e.width, e.height),
            ));
        }
        if width == 0 || height == 0 {
            return Ok(Vec::new());
        }
        let mut out = Vec::with_capacity(width as usize * height as usize);
        for row_y in y..y + height {
            let start = row_y as usize * e.width as usize + x as usize;
            out.extend_from_slice(&self.ids.pixels[start..start + width as usize]);
        }
        Ok(out)
    }

    fn read_depth_rect(
        &self,
        target: TargetId,
        x: u32,
        y: u32,
        width: u32,
        height: u32,
    ) -> Result<Vec<f32>, GpuError> {
        self.targets
            .get(&target.0)
            .ok_or_else(|| GpuError::unknown(IdKind::Target, target.0, ""))?;
        if self.pending.is_some() {
            return Err(GpuError::new(
                "read_depth_rect: an asynchronous render is still in flight (settle_offscreen first)",
            ));
        }
        if self.ids.target != Some(target.0) || !self.ids.has_depth {
            return Err(GpuError::new(format!(
                "read_depth_rect: target {}'s last ID render had no depth copy (use render_with_ids_depth)",
                target.0
            )));
        }
        let e = self.ids.extent;
        if x as u64 + width as u64 > e.width as u64 || y as u64 + height as u64 > e.height as u64 {
            return Err(GpuError::rejected(
                ErrorReason::RegionOutside { x, y, width, height, texture_width: e.width, texture_height: e.height },
                format!("read_depth_rect: region {width}x{height} at ({x}, {y}) leaves the {}x{} target", e.width, e.height),
            ));
        }
        if width == 0 || height == 0 {
            return Ok(Vec::new());
        }
        let mut out = Vec::with_capacity(width as usize * height as usize);
        for row_y in y..y + height {
            let start = row_y as usize * e.width as usize + x as usize;
            out.extend_from_slice(&self.ids.depth[start..start + width as usize]);
        }
        Ok(out)
    }

    fn id_coverage(&self, target: TargetId, max_id: u32) -> Result<IdCounts, GpuError> {
        self.targets
            .get(&target.0)
            .ok_or_else(|| GpuError::unknown(IdKind::Target, target.0, ""))?;
        if self.pending.is_some() {
            return Err(GpuError::new(
                "id_coverage: an asynchronous render is still in flight (settle_offscreen first)",
            ));
        }
        if self.ids.target != Some(target.0) || !self.ids.has_ids {
            return Err(GpuError::new(format!(
                "id_coverage: target {} was not the last ID render",
                target.0
            )));
        }
        let mut per_id = crate::idbuffer::coverage(&self.ids.pixels, self.ids.extent.width, max_id);
        for c in &mut per_id {
            if c.opaque_pixels > 0 {
                c.rasterized = Some(true);
            }
        }
        Ok(IdCounts {
            per_id,
            blended_counted: !self.ids.blended_disabled,
        })
    }

    fn last_colour_draws(&self) -> (Vec<u32>, Vec<u32>) {
        (self.colour_record.draws.clone(), self.colour_record.draws_2d.clone())
    }

    fn debug_skip_colour_draws(&mut self, draws: &[usize]) {
        self.colour_record.skip = draws.to_vec();
    }

    fn ids_count_blended(&self) -> bool {
        !self.ids.blended_disabled
    }

    fn set_ids_count_blended(&mut self, on: bool) {
        self.ids.blended_disabled = !on;
    }

    fn attach_window(
        &mut self,
        _hinstance: *mut c_void,
        _hwnd: *mut c_void,
        width: u32,
        height: u32,
    ) -> Result<(), GpuError> {
        self.window = Some(NullWindow {
            extent: Extent2D { width, height },
            graph: FrameGraph::new(u32::MAX),
        });
        Ok(())
    }

    fn resize_window(&mut self, width: u32, height: u32) -> Result<(), GpuError> {
        let w = self
            .window
            .as_mut()
            .ok_or_else(|| GpuError::new("resize_window: no window attached"))?;
        w.extent = Extent2D { width, height };
        Ok(())
    }

    fn present(&mut self, frame: &FrameDesc) -> Result<(), GpuError> {
        let Some(extent) = self.window.as_ref().map(|w| w.extent) else {
            return Err(GpuError::new("present: no window attached"));
        };
        check_frame(&self.meshes, &self.textures, frame)?;
        if extent.width == 0 || extent.height == 0 {
            return Ok(());
        }
        self.flush_uploads()?;
        self.bind_gi(frame, false);
        self.bind_glyphs(frame);
        let prepared = prepare_frame(&self.meshes, &self.textures, frame, extent, &mut self.scratch);
        let env = &frame.environment;
        let want_shadow = env.shadow.enabled && (frame.form == crate::FormView::World || frame.form.is_lit_aov());
        let shadow = (want_shadow && self.scratch.shadow.data.count > 0).then(|| shadow_desc(&env.shadow));
        let mode = PostMode::of(env).fit(extent);
        let (st, cl) = crate::frame_plan::flash_sizes(extent);
        let flash = st.0 > 0 && st.1 > 0 && cl.0 > 0 && cl.1 > 0;
        let shape = FrameShape {
            out_name: "swapchain",
            format: PixelFormat::Bgra8Srgb,
            extent,
            prior: Prior::Discard { after: SyncStage::ColorAttachment },
            fin: Final::Present,
            mode,
            shadow,
            overlay: !frame.overlay.is_empty(),
            two_d: !frame.draws_2d.is_empty(),
            ssao: crate::ssao::ssao_extent(env, extent),
            particles: !frame.effects.particles.is_empty(),
            decals: !self.scratch.effects.decals.is_empty(),
            water: self.scratch.plan.batches.iter().any(|b| b.material == Material::Water),
            blended: crate::frame_plan::has_scene_blended(frame, &self.scratch.plan),
            flash,
            flash_reset: flash && self.last_window.frame == 0,
            custom_post: self.active_custom_post.is_some(),
        };
        let (draw_stats, hair_draws) = self.compute_draw_stats(frame);
        let w = self.window.as_mut().expect("checked");
        let _res = declare_frame(&mut w.graph, &shape);
        w.graph.compile()?;

        let frame_no = self.frame_no + 1;
        self.frame_no = frame_no;
        let barriers = w.graph.info().barrier_count() as u32;
        let graph_stats = w.graph.frame_stats(barriers);
        self.last_graph = Some(w.graph.info().clone());
        self.last_trace = Some(Self::build_trace(
            &w.graph,
            &draw_stats,
            self.scratch.shadow.data.count,
            hair_draws,
        ));
        self.hint_window = Some(ContentHint::of(frame, &self.scratch));
        self.last_window = FrameStats {
            frame: frame_no,
            path: FramePath::Window,
            width: extent.width,
            height: extent.height,
            timestamps_supported: false,
            timestamp_error: None,
            gpu: None,
            cpu: CpuTiming::default(),
            draws: draw_stats,
            pipelines: self.pipeline_stats(),
            memory: self.memory_stats(),
            graph: graph_stats,
            draw_buffer_bytes: (prepared.total_units as u64) * crate::frame_plan::RECORD_SIZE,
            flash: FlashGrid::default(),
        };
        Ok(())
    }

    fn last_frame_stats(&self, path: Option<FramePath>) -> FrameStats {
        let latest = match path {
            Some(FramePath::Offscreen) => &self.last_offscreen,
            Some(FramePath::Window) => &self.last_window,
            None if self.last_window.frame > self.last_offscreen.frame => &self.last_window,
            None => &self.last_offscreen,
        };
        let mut stats = latest.clone();
        stats.pipelines = self.pipeline_stats();
        stats.memory = self.memory_stats();
        stats
    }

    fn last_graph(&self) -> Option<GraphInfo> {
        self.last_graph.clone()
    }

    fn last_window_timing(&self) -> (u64, CpuTiming) {
        (self.last_window.frame, self.last_window.cpu)
    }

    fn flash_grid(&self) -> &FlashGrid {
        &self.last_window.flash
    }

    fn mark_warm(&mut self) {
        self.warm = true;
    }

    fn prepare_variants(&mut self, skinned: bool, textured: bool) -> Result<(), GpuError> {
        self.variants.skinned |= skinned;
        self.variants.textured |= textured;
        Ok(())
    }

    fn request_gi_variants(&mut self, quality: GiQuality) {
        let per_pixel = quality.per_pixel();
        self.apply_variant_request(Variants {
            gi: !per_pixel,
            gi_pixel: per_pixel,
            ..Variants::default()
        });
    }

    fn gi_stats(&self) -> (u64, u64) {
        (self.gi_bytes, self.gi_rebuilds)
    }

    fn glyph_stats(&self) -> (u64, u64, u64, Option<&str>) {
        (
            self.glyph_bytes,
            self.glyph_copied,
            self.glyph_rebuilds,
            self.glyph_failure.as_ref().map(|(_, e)| e.as_str()),
        )
    }

    fn preload_glyphs(&mut self, store: u64, words: &[u32], _reserve: usize, max_new: usize) {
        let have = if self.glyph_store == store { self.glyph_words } else { 0 };
        let end = words.len().min(have.saturating_add(max_new));
        if end <= have {
            return;
        }
        let slice = &words[..end];
        let text = TextFrame { store, words: slice, glyphs: &[] };
        if let Err(e) = crate::glyphs::check(&text) {
            self.glyph_failure = Some((store, e.to_string()));
            return;
        }
        self.glyph_failure = None;
        let delta = if self.glyph_store == store {
            end - have
        } else {
            self.glyph_rebuilds += 1;
            end
        };
        self.glyph_store = store;
        self.glyph_words = end;
        self.glyph_bytes = (end * 4) as u64;
        self.glyph_copied = self.glyph_copied.saturating_add(delta as u64);
    }

    fn gi_drawn(&self) -> bool {
        self.scratch.gi.active()
    }

    fn gi_view_stretch(&self) -> Option<(f32, f32)> {
        let b = &self.scratch.gi;
        (b.active() && b.view == GiView::Irradiance).then_some((b.view_scale, b.view_lo))
    }

    fn gi_cache_stats(&self) -> (usize, usize, usize) {
        let c = &self.scratch.gi_cache;
        (c.len(), c.bytes(), c.made)
    }

    fn gi_failure(&self) -> Option<&str> {
        self.gi_failure.as_ref().map(|(_, e)| e.as_str())
    }

    fn pipeline_variants(&mut self) -> PipelineVariants {
        PipelineVariants {
            skinned: self.variants.skinned,
            textured: self.variants.textured,
            gi: self.variants.gi,
            gi_pixel: self.variants.gi_pixel,
            terrain: self.variants.terrain,
            form: self.variants.form,
            failed: self.failed_variants.clone(),
        }
    }

    fn wait_for_pipelines(&mut self) -> PipelineVariants {
        self.pipeline_variants()
    }

    fn request_terrain_pipelines(&mut self) {
        if !self.variants.terrain {
            self.apply_variant_request(Variants { terrain: true, ..Variants::default() });
        }
    }

    fn request_form_pipelines(&mut self) {
        if !self.variants.form && !self.failed_variants.as_ref().is_some_and(|f| f.form) {
            self.apply_variant_request(Variants { form: true, ..Variants::default() });
        }
    }

    fn prepare_form_pipelines(&mut self) -> Result<(), GpuError> {
        self.variants.form = true;
        Ok(())
    }

    fn prepare_terrain_pipelines(&mut self) -> Result<(), GpuError> {
        self.variants.terrain = true;
        Ok(())
    }

    fn retry_failed_variants(&mut self) -> bool {
        let Some(f) = self.failed_variants.take() else {
            return false;
        };
        self.apply_variant_request(Variants {
            skinned: f.skinned,
            textured: f.textured,
            gi: f.gi,
            gi_pixel: f.gi_pixel,
            terrain: f.terrain,
            form: f.form,
        });
        true
    }

    fn inject_background_fault(&mut self, fault: BackgroundFault) {
        self.fault = Some(fault);
    }

    fn pipeline_cache_data(&self) -> Result<Vec<u8>, GpuError> {
        Ok(Vec::new())
    }

    fn builtin_shader_overrides(&self) -> BTreeMap<String, usize> {
        self.builtin_overrides
            .iter()
            .map(|(k, v)| (k.clone(), v.len()))
            .collect()
    }

    fn reload_builtin_shader(&mut self, name: &str, spv: &[u8]) -> Result<(), GpuError> {
        validate_builtin_shader_spv(name, spv)?;
        self.builtin_overrides.insert(name.to_string(), spv.to_vec());
        Ok(())
    }

    fn reset_builtin_shader(&mut self, name: &str) -> Result<(), GpuError> {
        if !builtin_shader_names().contains(&name) {
            return Err(GpuError::new(format!("unknown built-in shader: {name}")));
        }
        self.builtin_overrides.remove(name);
        Ok(())
    }

    fn register_custom_shader(
        &mut self,
        name: &str,
        kind: CustomShaderKind,
        spv: &[u8],
        reflection: &Reflection,
    ) -> Result<(), GpuError> {
        validate_custom_shader_reflection(kind, name, spv, reflection)?;
        self.custom_shaders.insert(name.to_string(), kind);
        Ok(())
    }

    fn register_custom_surface(
        &mut self,
        name: &str,
        untextured_spv: &[u8],
        untextured_refl: &Reflection,
        textured_spv: &[u8],
        textured_refl: &Reflection,
    ) -> Result<(), GpuError> {
        validate_custom_shader_reflection(CustomShaderKind::Surface, name, untextured_spv, untextured_refl)?;
        validate_custom_shader_reflection(CustomShaderKind::Surface, name, textured_spv, textured_refl)?;
        self.custom_shaders.insert(name.to_string(), CustomShaderKind::Surface);
        Ok(())
    }

    fn unregister_custom_shader(&mut self, name: &str) {
        self.custom_shaders.remove(name);
        if self.active_custom_surface.as_deref() == Some(name) {
            self.active_custom_surface = None;
        }
        if self.active_custom_post.as_deref() == Some(name) {
            self.active_custom_post = None;
        }
    }

    fn custom_shaders(&self) -> Vec<(String, CustomShaderKind)> {
        self.custom_shaders.iter().map(|(k, &v)| (k.clone(), v)).collect()
    }

    fn set_active_custom_surface(&mut self, name: Option<&str>) -> Result<(), GpuError> {
        match name {
            None => {
                self.active_custom_surface = None;
                Ok(())
            }
            Some(n) => match self.custom_shaders.get(n) {
                Some(&CustomShaderKind::Surface) => {
                    self.active_custom_surface = Some(n.to_string());
                    Ok(())
                }
                Some(_) => Err(GpuError::new(format!("custom shader '{n}' is not a surface shader"))),
                None => Err(GpuError::new(format!("custom surface shader '{n}' is not registered"))),
            },
        }
    }

    fn set_active_custom_post(&mut self, name: Option<&str>) -> Result<(), GpuError> {
        match name {
            None => {
                self.active_custom_post = None;
                Ok(())
            }
            Some(n) => match self.custom_shaders.get(n) {
                Some(&CustomShaderKind::Post) => {
                    self.active_custom_post = Some(n.to_string());
                    Ok(())
                }
                Some(_) => Err(GpuError::new(format!("custom shader '{n}' is not a post shader"))),
                None => Err(GpuError::new(format!("custom post shader '{n}' is not registered"))),
            },
        }
    }

    fn last_null_trace(&self) -> Option<NullFrameTrace> {
        self.last_trace.clone()
    }
}
