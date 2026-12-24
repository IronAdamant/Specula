//! Internal render hardware interface ([`RenderBackend`]) and backend selection.
//!
//! Public callers talk only to [`crate::Gpu`], which holds a `Box<dyn RenderBackend>`.
//! All Vulkan FFI and driver types live exclusively under `backend/vulkan/`; the cross-OS
//! contract test backend lives in `backend/null.rs`.

pub mod null;
mod vulkan;

use crate::format::{BackendKind, ShaderTarget};
use crate::frame_plan::{BackgroundFault, ContentHint, PipelineVariants, Readbacks};
use crate::{
    AdapterInfo, CpuTiming, CustomShaderKind, Environment, FlashGrid, FrameDesc, FramePath, FrameStats, GiQuality,
    GpuError, GpuOptions, GraphInfo, IdCounts, IdImage, MemoryStats, MeshId, MeshStreams, MorphDeltaInput,
    MorphSourceId, Reflection, TargetId, TextureFormat, TextureId, TextureSampler, UploadStats, ValidationMessage,
    Vertex,
};
use std::collections::BTreeMap;
use std::ffi::c_void;
use std::time::{Duration, Instant};

/// Internal backend contract implemented by `VulkanBackend`, `NullBackend`, and (in a later
/// milestone) `MetalBackend`.
///
/// Not `Send`: [`crate::Gpu`] is single-threaded (`PhantomData<*mut c_void>`), matching
/// Vulkan/Metal command submission ownership.
#[allow(clippy::too_many_arguments)]
pub(crate) trait RenderBackend {
    fn backend_kind(&self) -> BackendKind;
    fn shader_target(&self) -> ShaderTarget;
    fn adapter(&self) -> &AdapterInfo;
    fn memory_stats(&self) -> MemoryStats;
    fn validation_enabled(&self) -> bool;
    fn take_validation_messages(&mut self) -> Vec<ValidationMessage>;
    fn close(self: Box<Self>) -> Vec<ValidationMessage>;

    // Meshes
    fn upload_mesh(&mut self, vertices: &[Vertex], indices: &[u32], streams: &MeshStreams) -> Result<MeshId, GpuError>;
    fn destroy_mesh(&mut self, mesh: MeshId);

    // GPU blendshapes
    fn upload_morph_source(
        &mut self,
        base: &[Vertex],
        indices: &[u32],
        streams: &MeshStreams<'_>,
        deltas_per_vert: &[&[MorphDeltaInput]],
    ) -> Result<MorphSourceId, GpuError>;
    fn alloc_morphed_mesh(&mut self, src: MorphSourceId) -> Result<MeshId, GpuError>;
    fn dispatch_morph(&mut self, src: MorphSourceId, dst: MeshId, weights: &[f32]) -> Result<(), GpuError>;
    fn retire_morph_source(&mut self, src: MorphSourceId);
    fn read_morphed_vertices(&mut self, mesh: MeshId) -> Result<Vec<Vertex>, GpuError>;

    // Streaming uploads & deferred retirements
    fn queue_mesh(&mut self, vertices: &[Vertex], indices: &[u32], streams: &MeshStreams) -> Result<MeshId, GpuError>;
    fn queue_texture_levels(
        &mut self,
        width: u32,
        height: u32,
        format: TextureFormat,
        levels: &[&[u8]],
        sampler: TextureSampler,
    ) -> Result<TextureId, GpuError>;
    fn queue_texture(
        &mut self,
        width: u32,
        height: u32,
        format: TextureFormat,
        pixels: &[u8],
    ) -> Result<TextureId, GpuError>;
    fn retire_mesh(&mut self, mesh: MeshId);
    fn retire_texture(&mut self, texture: TextureId);
    fn flush_uploads(&mut self) -> Result<(), GpuError>;
    fn upload_stats(&self) -> UploadStats;
    fn mesh_space(&self) -> (u64, u64, u64);
    fn grow_mesh_space(&mut self) -> Result<(), GpuError>;
    fn mesh_fits(&mut self, bytes: u64) -> bool;
    fn mesh_growing(&self) -> bool;
    fn upload_slot_free(&self) -> bool;

    // Offscreen targets & rendering
    fn create_target(&mut self, width: u32, height: u32) -> Result<TargetId, GpuError>;
    fn prewarm_target(
        &mut self,
        target: TargetId,
        env: &Environment,
        ids: bool,
        content: Option<ContentHint>,
        until: Instant,
    ) -> Result<bool, GpuError>;
    fn target_images_missing(&self, target: TargetId) -> usize;
    fn destroy_target(&mut self, target: TargetId);

    fn render(&mut self, target: TargetId, frame: &FrameDesc) -> Result<(), GpuError>;
    fn render_async(
        &mut self,
        target: TargetId,
        frame: &FrameDesc,
        ids: Option<(&[u32], &[[u32; 4]])>,
    ) -> Result<(), GpuError>;
    fn render_async_timings(&mut self, target: TargetId, frame: &FrameDesc) -> Result<(), GpuError>;
    fn render_async_with_ids_depth(
        &mut self,
        target: TargetId,
        frame: &FrameDesc,
        ids: &[u32],
        copy_color: bool,
    ) -> Result<(), GpuError>;
    fn land_ids_depth(
        &mut self,
        target: TargetId,
        roi: [u32; 4],
        sparse: Option<&[[u32; 2]]>,
        copy_color: bool,
    ) -> Result<crate::LandedIdsDepth, GpuError>;
    fn readbacks(&self) -> Readbacks;
    fn offscreen_pending(&self) -> bool;
    fn offscreen_pending_target(&self) -> Option<TargetId>;
    fn settle_offscreen(&mut self, wait: bool) -> Result<bool, GpuError>;
    fn settle_offscreen_within(&mut self, limit: Option<Duration>) -> Result<bool, GpuError>;
    fn inject_offscreen_fault(&mut self);

    // Textures
    fn upload_texture(
        &mut self,
        width: u32,
        height: u32,
        format: TextureFormat,
        pixels: &[u8],
    ) -> Result<TextureId, GpuError>;
    fn update_texture(
        &mut self,
        texture: TextureId,
        x: u32,
        y: u32,
        width: u32,
        height: u32,
        pixels: &[u8],
    ) -> Result<(), GpuError>;
    fn upload_texture_levels(
        &mut self,
        width: u32,
        height: u32,
        format: TextureFormat,
        levels: &[&[u8]],
        sampler: TextureSampler,
    ) -> Result<TextureId, GpuError>;
    fn destroy_texture(&mut self, texture: TextureId);
    fn has_texture(&self, texture: TextureId) -> bool;

    // Readback & ID buffer
    fn read_landed(&mut self, target: TargetId) -> Result<Option<(Vec<u8>, IdImage)>, GpuError>;
    fn read_rgba8(&mut self, target: TargetId) -> Result<Vec<u8>, GpuError>;
    fn render_with_ids(
        &mut self,
        target: TargetId,
        frame: &FrameDesc,
        ids: &[u32],
        occluders: &[[u32; 4]],
    ) -> Result<(), GpuError>;
    fn render_with_ids_depth(
        &mut self,
        target: TargetId,
        frame: &FrameDesc,
        ids: &[u32],
    ) -> Result<(), GpuError>;
    fn read_ids(&mut self, target: TargetId) -> Result<IdImage, GpuError>;
    fn read_ids_rect(&mut self, target: TargetId, rect: [u32; 4]) -> Result<IdImage, GpuError>;
    fn read_ids_roi(
        &self,
        target: TargetId,
        x: u32,
        y: u32,
        width: u32,
        height: u32,
    ) -> Result<Vec<u32>, GpuError>;
    fn read_depth_rect(
        &self,
        target: TargetId,
        x: u32,
        y: u32,
        width: u32,
        height: u32,
    ) -> Result<Vec<f32>, GpuError>;
    fn id_coverage(&self, target: TargetId, max_id: u32) -> Result<IdCounts, GpuError>;
    fn last_colour_draws(&self) -> (Vec<u32>, Vec<u32>);
    fn debug_skip_colour_draws(&mut self, draws: &[usize]);
    fn ids_count_blended(&self) -> bool;
    fn set_ids_count_blended(&mut self, on: bool);

    // Window presentation
    fn attach_window(
        &mut self,
        hinstance: *mut c_void,
        hwnd: *mut c_void,
        width: u32,
        height: u32,
    ) -> Result<(), GpuError>;
    fn resize_window(&mut self, width: u32, height: u32) -> Result<(), GpuError>;
    fn present(&mut self, frame: &FrameDesc) -> Result<(), GpuError>;

    // Telemetry & render graph inspection
    fn last_frame_stats(&self, path: Option<FramePath>) -> FrameStats;
    fn last_graph(&self) -> Option<GraphInfo>;
    fn last_window_timing(&self) -> (u64, CpuTiming);
    fn flash_grid(&self) -> &FlashGrid;

    // Pipelines, GI, glyphs & shader hot-reload
    fn mark_warm(&mut self);
    fn prepare_variants(&mut self, skinned: bool, textured: bool) -> Result<(), GpuError>;
    fn request_gi_variants(&mut self, quality: GiQuality);
    fn gi_stats(&self) -> (u64, u64);
    fn glyph_stats(&self) -> (u64, u64, u64, Option<&str>);
    fn preload_glyphs(&mut self, store: u64, words: &[u32], reserve: usize, max_new: usize);
    fn gi_drawn(&self) -> bool;
    fn gi_view_stretch(&self) -> Option<(f32, f32)>;
    fn gi_cache_stats(&self) -> (usize, usize, usize);
    fn gi_failure(&self) -> Option<&str>;
    fn pipeline_variants(&mut self) -> PipelineVariants;
    fn wait_for_pipelines(&mut self) -> PipelineVariants;
    fn request_terrain_pipelines(&mut self);
    fn request_form_pipelines(&mut self);
    fn prepare_form_pipelines(&mut self) -> Result<(), GpuError>;
    fn prepare_terrain_pipelines(&mut self) -> Result<(), GpuError>;
    fn retry_failed_variants(&mut self) -> bool;
    fn inject_background_fault(&mut self, fault: BackgroundFault);
    fn pipeline_cache_data(&self) -> Result<Vec<u8>, GpuError>;

    fn builtin_shader_overrides(&self) -> BTreeMap<String, usize>;
    fn reload_builtin_shader(&mut self, name: &str, spv: &[u8]) -> Result<(), GpuError>;
    fn reset_builtin_shader(&mut self, name: &str) -> Result<(), GpuError>;
    fn register_custom_shader(
        &mut self,
        name: &str,
        kind: CustomShaderKind,
        spv: &[u8],
        reflection: &Reflection,
    ) -> Result<(), GpuError>;
    fn register_custom_surface(
        &mut self,
        name: &str,
        untextured_spv: &[u8],
        untextured_refl: &Reflection,
        textured_spv: &[u8],
        textured_refl: &Reflection,
    ) -> Result<(), GpuError>;
    fn unregister_custom_shader(&mut self, name: &str);
    fn custom_shaders(&self) -> Vec<(String, CustomShaderKind)>;
    fn set_active_custom_surface(&mut self, name: Option<&str>) -> Result<(), GpuError>;
    fn set_active_custom_post(&mut self, name: Option<&str>) -> Result<(), GpuError>;

    /// Last frame trace produced by the null backend (`None` on hardware backends).
    fn last_null_trace(&self) -> Option<null::NullFrameTrace> {
        None
    }
}

pub(crate) fn new_vulkan(options: &GpuOptions) -> Result<Box<dyn RenderBackend>, GpuError> {
    Ok(Box::new(vulkan::VulkanBackend::new(options)?))
}

pub(crate) fn new_null(options: &GpuOptions) -> Result<Box<dyn RenderBackend>, GpuError> {
    Ok(Box::new(null::NullBackend::new(options)?))
}

pub(crate) fn is_vulkan_available() -> bool {
    vulkan::is_available()
}

pub(crate) fn enumerate_vulkan_adapters() -> Result<Vec<AdapterInfo>, GpuError> {
    vulkan::enumerate_adapters()
}
