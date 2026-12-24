//! Vulkan 1.3 [`RenderBackend`] implementation.
//!
//! Every `Vk*` / `VK_*` type, dynamic loader binding, pipeline cache, descriptor table, image heap,
//! streaming arena, swapchain, and command-buffer recorder in `specula-gpu` lives exclusively under
//! this module tree.

mod descriptors;
mod device;
mod gi_vk;
mod glyphs_vk;
mod gpu;
mod graph_vk;
mod heap;
mod idbuffer_vk;
mod instance;
mod loader;
mod morph_vk;
mod overlay_vk;
mod pipelines;
mod record;
mod stream;
mod swapchain;
mod timing;
mod vk;

use crate::backend::RenderBackend;
use crate::format::{
    BackendKind, BufferUsageFlags, Extent2D, ImageLayout, ImageUsageFlags, PixelFormat, ShaderTarget, SyncAccess,
    SyncStages,
};
use crate::frame_plan::{BackgroundFault, ContentHint, PipelineVariants, Readbacks};
use crate::{
    AdapterInfo, CpuTiming, CustomShaderKind, Environment, FlashGrid, FrameDesc, FramePath, FrameStats, GiQuality,
    GpuError, GpuOptions, GraphInfo, IdCounts, IdImage, MemoryStats, MeshId, MeshStreams, MorphDeltaInput,
    MorphSourceId, Reflection, TargetId, TextureFormat, TextureId, TextureSampler, UploadStats, Validation,
    ValidationMessage, Vertex,
};
use std::collections::BTreeMap;
use std::ffi::c_void;
use std::time::{Duration, Instant};

impl GpuError {
    /// `what` failed with Vulkan `result`.
    pub(super) fn vk(what: &str, result: i32) -> GpuError {
        GpuError::from_code(format!("{what} failed: {}", vk::result_name(result)), result)
    }
}

pub(crate) fn is_available() -> bool {
    instance::Instance::new(Validation::Off, false).is_ok()
}

pub(crate) fn enumerate_adapters() -> Result<Vec<AdapterInfo>, GpuError> {
    let inst = instance::Instance::new(Validation::Off, false)?;
    let devices = inst.physical_devices()?;
    Ok(devices.iter().enumerate().map(|(i, &pd)| inst.adapter_info(i, pd)).collect())
}

// ---------------------------------------------------------------------------------------------
// Backend-neutral ↔ Vulkan format / synchronization conversions
// ---------------------------------------------------------------------------------------------

pub(super) const fn vk_format_of(format: PixelFormat) -> vk::VkFormat {
    match format {
        PixelFormat::Rgba8Srgb => vk::VK_FORMAT_R8G8B8A8_SRGB,
        PixelFormat::Rgba8Unorm => vk::VK_FORMAT_R8G8B8A8_UNORM,
        PixelFormat::Bgra8Srgb => vk::VK_FORMAT_B8G8R8A8_SRGB,
        PixelFormat::Bgra8Unorm => vk::VK_FORMAT_B8G8R8A8_UNORM,
        PixelFormat::R8Unorm => vk::VK_FORMAT_R8_UNORM,
        PixelFormat::R16Float => vk::VK_FORMAT_R16_SFLOAT,
        PixelFormat::Rg16Float => vk::VK_FORMAT_R16G16_SFLOAT,
        PixelFormat::Rgba16Float => vk::VK_FORMAT_R16G16B16A16_SFLOAT,
        PixelFormat::R32Uint => vk::VK_FORMAT_R32_UINT,
        PixelFormat::D16Unorm => vk::VK_FORMAT_D16_UNORM,
        PixelFormat::D32Float => vk::VK_FORMAT_D32_SFLOAT,
        PixelFormat::Other(code) => code,
    }
}

pub(super) const fn pixel_format_of(format: vk::VkFormat) -> PixelFormat {
    PixelFormat::from_code(format)
}

pub(super) const fn vk_extent_of(extent: Extent2D) -> vk::VkExtent2D {
    vk::VkExtent2D { width: extent.width, height: extent.height }
}

pub(super) const fn extent_of(extent: vk::VkExtent2D) -> Extent2D {
    Extent2D { width: extent.width, height: extent.height }
}

pub(super) const fn vk_stages_of(stages: SyncStages) -> vk::VkFlags64 {
    let mut out = 0u64;
    if stages.contains(SyncStages::VERTEX_INPUT) {
        out |= vk::VK_PIPELINE_STAGE_2_VERTEX_ATTRIBUTE_INPUT_BIT;
    }
    if stages.contains(SyncStages::FRAGMENT_SHADER) {
        out |= vk::VK_PIPELINE_STAGE_2_FRAGMENT_SHADER_BIT;
    }
    if stages.contains(SyncStages::EARLY_DEPTH) {
        out |= vk::VK_PIPELINE_STAGE_2_EARLY_FRAGMENT_TESTS_BIT;
    }
    if stages.contains(SyncStages::LATE_DEPTH) {
        out |= vk::VK_PIPELINE_STAGE_2_LATE_FRAGMENT_TESTS_BIT;
    }
    if stages.contains(SyncStages::COLOR_ATTACHMENT) {
        out |= vk::VK_PIPELINE_STAGE_2_COLOR_ATTACHMENT_OUTPUT_BIT;
    }
    if stages.contains(SyncStages::COMPUTE_SHADER) {
        out |= vk::VK_PIPELINE_STAGE_2_COMPUTE_SHADER_BIT;
    }
    if stages.contains(SyncStages::BOTTOM_OF_PIPE) {
        out |= vk::VK_PIPELINE_STAGE_2_BOTTOM_OF_PIPE_BIT;
    }
    if stages.contains(SyncStages::HOST) {
        out |= vk::VK_PIPELINE_STAGE_2_HOST_BIT;
    }
    if stages.contains(SyncStages::ALL_COMMANDS) {
        out |= vk::VK_PIPELINE_STAGE_2_ALL_COMMANDS_BIT;
    }
    if stages.contains(SyncStages::TRANSFER) {
        out |= vk::VK_PIPELINE_STAGE_2_COPY_BIT;
    }
    out
}

pub(super) const fn vk_access_of(access: SyncAccess) -> vk::VkFlags64 {
    let mut out = 0u64;
    if access.intersection(SyncAccess::COLOR_READ).bits() != 0 {
        out |= vk::VK_ACCESS_2_COLOR_ATTACHMENT_READ_BIT;
    }
    if access.intersection(SyncAccess::COLOR_WRITE).bits() != 0 {
        out |= vk::VK_ACCESS_2_COLOR_ATTACHMENT_WRITE_BIT;
    }
    if access.intersection(SyncAccess::DEPTH_READ).bits() != 0 {
        out |= vk::VK_ACCESS_2_DEPTH_STENCIL_ATTACHMENT_READ_BIT;
    }
    if access.intersection(SyncAccess::DEPTH_WRITE).bits() != 0 {
        out |= vk::VK_ACCESS_2_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT;
    }
    if access.intersection(SyncAccess::TRANSFER_READ).bits() != 0 {
        out |= vk::VK_ACCESS_2_TRANSFER_READ_BIT;
    }
    if access.intersection(SyncAccess::TRANSFER_WRITE).bits() != 0 {
        out |= vk::VK_ACCESS_2_TRANSFER_WRITE_BIT;
    }
    if access.intersection(SyncAccess::HOST_READ).bits() != 0 {
        out |= vk::VK_ACCESS_2_HOST_READ_BIT;
    }
    if access.intersection(SyncAccess::SAMPLED_READ).bits() != 0 {
        out |= vk::VK_ACCESS_2_SHADER_SAMPLED_READ_BIT;
    }
    if access.intersection(SyncAccess::STORAGE_READ).bits() != 0 {
        out |= vk::VK_ACCESS_2_SHADER_STORAGE_READ_BIT;
    }
    if access.intersection(SyncAccess::STORAGE_WRITE).bits() != 0 {
        out |= vk::VK_ACCESS_2_SHADER_STORAGE_WRITE_BIT;
    }
    out
}

pub(super) const fn vk_layout_of(layout: ImageLayout) -> vk::VkImageLayout {
    match layout {
        ImageLayout::Undefined => vk::VK_IMAGE_LAYOUT_UNDEFINED,
        ImageLayout::General => vk::VK_IMAGE_LAYOUT_GENERAL,
        ImageLayout::ColorAttachment => vk::VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
        ImageLayout::DepthAttachment => vk::VK_IMAGE_LAYOUT_DEPTH_ATTACHMENT_OPTIMAL,
        ImageLayout::ShaderReadOnly => vk::VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
        ImageLayout::TransferSrc => vk::VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
        ImageLayout::TransferDst => vk::VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
        ImageLayout::Present => vk::VK_IMAGE_LAYOUT_PRESENT_SRC_KHR,
    }
}

pub(super) const fn vk_image_usage_of(usage: ImageUsageFlags) -> vk::VkFlags {
    let mut out = 0u32;
    if usage.contains(ImageUsageFlags::TRANSFER_SRC) {
        out |= vk::VK_IMAGE_USAGE_TRANSFER_SRC_BIT;
    }
    if usage.contains(ImageUsageFlags::TRANSFER_DST) {
        out |= vk::VK_IMAGE_USAGE_TRANSFER_DST_BIT;
    }
    if usage.contains(ImageUsageFlags::SAMPLED) {
        out |= vk::VK_IMAGE_USAGE_SAMPLED_BIT;
    }
    if usage.contains(ImageUsageFlags::STORAGE) {
        out |= vk::VK_IMAGE_USAGE_STORAGE_BIT;
    }
    if usage.contains(ImageUsageFlags::COLOR_ATTACHMENT) {
        out |= vk::VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT;
    }
    if usage.contains(ImageUsageFlags::DEPTH_ATTACHMENT) {
        out |= vk::VK_IMAGE_USAGE_DEPTH_STENCIL_ATTACHMENT_BIT;
    }
    out
}

#[allow(dead_code)]
pub(super) const fn vk_buffer_usage_of(usage: BufferUsageFlags) -> vk::VkFlags {
    let mut out = 0u32;
    if usage.bits() & BufferUsageFlags::TRANSFER_SRC.bits() != 0 {
        out |= vk::VK_BUFFER_USAGE_TRANSFER_SRC_BIT;
    }
    if usage.bits() & BufferUsageFlags::TRANSFER_DST.bits() != 0 {
        out |= vk::VK_BUFFER_USAGE_TRANSFER_DST_BIT;
    }
    if usage.bits() & BufferUsageFlags::STORAGE.bits() != 0 {
        out |= vk::VK_BUFFER_USAGE_STORAGE_BUFFER_BIT;
    }
    out
}

/// Vulkan 1.3 backend wrapper around [`gpu::GpuInner`].
pub(crate) struct VulkanBackend {
    inner: gpu::GpuInner,
}

impl VulkanBackend {
    pub(crate) fn new(options: &GpuOptions) -> Result<Self, GpuError> {
        Ok(VulkanBackend { inner: gpu::GpuInner::new(options)? })
    }
}

impl RenderBackend for VulkanBackend {
    fn backend_kind(&self) -> BackendKind {
        BackendKind::Vulkan
    }

    fn shader_target(&self) -> ShaderTarget {
        ShaderTarget::Spirv16
    }

    fn adapter(&self) -> &AdapterInfo {
        self.inner.adapter()
    }

    fn memory_stats(&self) -> MemoryStats {
        self.inner.memory_stats()
    }

    fn validation_enabled(&self) -> bool {
        self.inner.validation_enabled()
    }

    fn take_validation_messages(&mut self) -> Vec<ValidationMessage> {
        self.inner.take_validation_messages()
    }

    fn close(self: Box<Self>) -> Vec<ValidationMessage> {
        self.inner.close()
    }

    fn upload_mesh(&mut self, vertices: &[Vertex], indices: &[u32], streams: &MeshStreams) -> Result<MeshId, GpuError> {
        self.inner.upload_mesh(vertices, indices, streams)
    }

    fn destroy_mesh(&mut self, mesh: MeshId) {
        self.inner.destroy_mesh(mesh)
    }

    fn upload_morph_source(
        &mut self,
        base: &[Vertex],
        indices: &[u32],
        streams: &MeshStreams<'_>,
        deltas_per_vert: &[&[MorphDeltaInput]],
    ) -> Result<MorphSourceId, GpuError> {
        self.inner.upload_morph_source(base, indices, streams, deltas_per_vert)
    }

    fn alloc_morphed_mesh(&mut self, src: MorphSourceId) -> Result<MeshId, GpuError> {
        self.inner.alloc_morphed_mesh(src)
    }

    fn dispatch_morph(&mut self, src: MorphSourceId, dst: MeshId, weights: &[f32]) -> Result<(), GpuError> {
        self.inner.dispatch_morph(src, dst, weights)
    }

    fn retire_morph_source(&mut self, src: MorphSourceId) {
        self.inner.retire_morph_source(src)
    }

    fn read_morphed_vertices(&mut self, mesh: MeshId) -> Result<Vec<Vertex>, GpuError> {
        self.inner.read_morphed_vertices(mesh)
    }

    fn queue_mesh(&mut self, vertices: &[Vertex], indices: &[u32], streams: &MeshStreams) -> Result<MeshId, GpuError> {
        self.inner.queue_mesh(vertices, indices, streams)
    }

    fn queue_texture_levels(
        &mut self,
        width: u32,
        height: u32,
        format: TextureFormat,
        levels: &[&[u8]],
        sampler: TextureSampler,
    ) -> Result<TextureId, GpuError> {
        self.inner.queue_texture_levels(width, height, format, levels, sampler)
    }

    fn queue_texture(
        &mut self,
        width: u32,
        height: u32,
        format: TextureFormat,
        pixels: &[u8],
    ) -> Result<TextureId, GpuError> {
        self.inner.queue_texture(width, height, format, pixels)
    }

    fn retire_mesh(&mut self, mesh: MeshId) {
        self.inner.retire_mesh(mesh)
    }

    fn retire_texture(&mut self, texture: TextureId) {
        self.inner.retire_texture(texture)
    }

    fn flush_uploads(&mut self) -> Result<(), GpuError> {
        self.inner.flush_uploads()
    }

    fn upload_stats(&self) -> UploadStats {
        self.inner.upload_stats()
    }

    fn mesh_space(&self) -> (u64, u64, u64) {
        self.inner.mesh_space()
    }

    fn grow_mesh_space(&mut self) -> Result<(), GpuError> {
        self.inner.grow_mesh_space()
    }

    fn mesh_fits(&mut self, bytes: u64) -> bool {
        self.inner.mesh_fits(bytes)
    }

    fn mesh_growing(&self) -> bool {
        self.inner.mesh_growing()
    }

    fn upload_slot_free(&self) -> bool {
        self.inner.upload_slot_free()
    }

    fn create_target(&mut self, width: u32, height: u32) -> Result<TargetId, GpuError> {
        self.inner.create_target(width, height)
    }

    fn prewarm_target(
        &mut self,
        target: TargetId,
        env: &Environment,
        ids: bool,
        content: Option<ContentHint>,
        until: Instant,
    ) -> Result<bool, GpuError> {
        self.inner.prewarm_target(target, env, ids, content, until)
    }

    fn target_images_missing(&self, target: TargetId) -> usize {
        self.inner.target_images_missing(target)
    }

    fn destroy_target(&mut self, target: TargetId) {
        self.inner.destroy_target(target)
    }

    fn render(&mut self, target: TargetId, frame: &FrameDesc) -> Result<(), GpuError> {
        self.inner.render(target, frame)
    }

    fn render_async(
        &mut self,
        target: TargetId,
        frame: &FrameDesc,
        ids: Option<(&[u32], &[[u32; 4]])>,
    ) -> Result<(), GpuError> {
        self.inner.render_async(target, frame, ids)
    }

    fn render_async_timings(&mut self, target: TargetId, frame: &FrameDesc) -> Result<(), GpuError> {
        self.inner.render_async_timings(target, frame)
    }

    fn render_async_with_ids_depth(
        &mut self,
        target: TargetId,
        frame: &FrameDesc,
        ids: &[u32],
        copy_color: bool,
    ) -> Result<(), GpuError> {
        self.inner.render_async_with_ids_depth(target, frame, ids, copy_color)
    }

    fn land_ids_depth(
        &mut self,
        target: TargetId,
        roi: [u32; 4],
        sparse: Option<&[[u32; 2]]>,
        copy_color: bool,
    ) -> Result<crate::LandedIdsDepth, GpuError> {
        self.inner.land_ids_depth(target, roi, sparse, copy_color)
    }

    fn readbacks(&self) -> Readbacks {
        self.inner.readbacks()
    }

    fn offscreen_pending(&self) -> bool {
        self.inner.offscreen_pending()
    }

    fn offscreen_pending_target(&self) -> Option<TargetId> {
        self.inner.offscreen_pending_target()
    }

    fn settle_offscreen(&mut self, wait: bool) -> Result<bool, GpuError> {
        self.inner.settle_offscreen(wait)
    }

    fn settle_offscreen_within(&mut self, limit: Option<Duration>) -> Result<bool, GpuError> {
        self.inner.settle_offscreen_within(limit)
    }

    fn inject_offscreen_fault(&mut self) {
        self.inner.inject_offscreen_fault()
    }

    fn upload_texture(
        &mut self,
        width: u32,
        height: u32,
        format: TextureFormat,
        pixels: &[u8],
    ) -> Result<TextureId, GpuError> {
        self.inner.upload_texture(width, height, format, pixels)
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
        self.inner.update_texture(texture, x, y, width, height, pixels)
    }

    fn upload_texture_levels(
        &mut self,
        width: u32,
        height: u32,
        format: TextureFormat,
        levels: &[&[u8]],
        sampler: TextureSampler,
    ) -> Result<TextureId, GpuError> {
        self.inner.upload_texture_levels(width, height, format, levels, sampler)
    }

    fn destroy_texture(&mut self, texture: TextureId) {
        self.inner.destroy_texture(texture)
    }

    fn has_texture(&self, texture: TextureId) -> bool {
        self.inner.has_texture(texture)
    }

    fn read_landed(&mut self, target: TargetId) -> Result<Option<(Vec<u8>, IdImage)>, GpuError> {
        self.inner.read_landed(target)
    }

    fn read_rgba8(&mut self, target: TargetId) -> Result<Vec<u8>, GpuError> {
        self.inner.read_rgba8(target)
    }

    fn render_with_ids(
        &mut self,
        target: TargetId,
        frame: &FrameDesc,
        ids: &[u32],
        occluders: &[[u32; 4]],
    ) -> Result<(), GpuError> {
        self.inner.render_with_ids(target, frame, ids, occluders)
    }

    fn render_with_ids_depth(
        &mut self,
        target: TargetId,
        frame: &FrameDesc,
        ids: &[u32],
    ) -> Result<(), GpuError> {
        self.inner.render_with_ids_depth(target, frame, ids)
    }

    fn read_ids(&mut self, target: TargetId) -> Result<IdImage, GpuError> {
        self.inner.read_ids(target)
    }

    fn read_ids_rect(&mut self, target: TargetId, rect: [u32; 4]) -> Result<IdImage, GpuError> {
        self.inner.read_ids_rect(target, rect)
    }

    fn read_ids_roi(
        &self,
        target: TargetId,
        x: u32,
        y: u32,
        width: u32,
        height: u32,
    ) -> Result<Vec<u32>, GpuError> {
        self.inner.read_ids_roi(target, x, y, width, height)
    }

    fn read_depth_rect(
        &self,
        target: TargetId,
        x: u32,
        y: u32,
        width: u32,
        height: u32,
    ) -> Result<Vec<f32>, GpuError> {
        self.inner.read_depth_rect(target, x, y, width, height)
    }

    fn id_coverage(&self, target: TargetId, max_id: u32) -> Result<IdCounts, GpuError> {
        self.inner.id_coverage(target, max_id)
    }

    fn last_colour_draws(&self) -> (Vec<u32>, Vec<u32>) {
        self.inner.last_colour_draws()
    }

    fn debug_skip_colour_draws(&mut self, draws: &[usize]) {
        self.inner.debug_skip_colour_draws(draws)
    }

    fn ids_count_blended(&self) -> bool {
        self.inner.ids_count_blended()
    }

    fn set_ids_count_blended(&mut self, on: bool) {
        self.inner.set_ids_count_blended(on)
    }

    fn attach_window(
        &mut self,
        hinstance: *mut c_void,
        hwnd: *mut c_void,
        width: u32,
        height: u32,
    ) -> Result<(), GpuError> {
        self.inner.attach_window(hinstance, hwnd, width, height)
    }

    fn resize_window(&mut self, width: u32, height: u32) -> Result<(), GpuError> {
        self.inner.resize_window(width, height)
    }

    fn present(&mut self, frame: &FrameDesc) -> Result<(), GpuError> {
        self.inner.present(frame)
    }

    fn last_frame_stats(&self, path: Option<FramePath>) -> FrameStats {
        self.inner.last_frame_stats(path)
    }

    fn last_graph(&self) -> Option<GraphInfo> {
        self.inner.last_graph()
    }

    fn last_window_timing(&self) -> (u64, CpuTiming) {
        self.inner.last_window_timing()
    }

    fn flash_grid(&self) -> &FlashGrid {
        self.inner.flash_grid()
    }

    fn mark_warm(&mut self) {
        self.inner.mark_warm()
    }

    fn prepare_variants(&mut self, skinned: bool, textured: bool) -> Result<(), GpuError> {
        self.inner.prepare_variants(skinned, textured)
    }

    fn request_gi_variants(&mut self, quality: GiQuality) {
        self.inner.request_gi_variants(quality)
    }

    fn gi_stats(&self) -> (u64, u64) {
        self.inner.gi_stats()
    }

    fn glyph_stats(&self) -> (u64, u64, u64, Option<&str>) {
        self.inner.glyph_stats()
    }

    fn preload_glyphs(&mut self, store: u64, words: &[u32], reserve: usize, max_new: usize) {
        self.inner.preload_glyphs(store, words, reserve, max_new)
    }

    fn gi_drawn(&self) -> bool {
        self.inner.gi_drawn()
    }

    fn gi_view_stretch(&self) -> Option<(f32, f32)> {
        self.inner.gi_view_stretch()
    }

    fn gi_cache_stats(&self) -> (usize, usize, usize) {
        self.inner.gi_cache_stats()
    }

    fn gi_failure(&self) -> Option<&str> {
        self.inner.gi_failure()
    }

    fn pipeline_variants(&mut self) -> PipelineVariants {
        self.inner.pipeline_variants()
    }

    fn wait_for_pipelines(&mut self) -> PipelineVariants {
        self.inner.wait_for_pipelines()
    }

    fn request_terrain_pipelines(&mut self) {
        self.inner.request_terrain_pipelines()
    }

    fn request_form_pipelines(&mut self) {
        self.inner.request_form_pipelines()
    }

    fn prepare_form_pipelines(&mut self) -> Result<(), GpuError> {
        self.inner.prepare_form_pipelines()
    }

    fn prepare_terrain_pipelines(&mut self) -> Result<(), GpuError> {
        self.inner.prepare_terrain_pipelines()
    }

    fn retry_failed_variants(&mut self) -> bool {
        self.inner.retry_failed_variants()
    }

    fn inject_background_fault(&mut self, fault: BackgroundFault) {
        self.inner.inject_background_fault(fault)
    }

    fn pipeline_cache_data(&self) -> Result<Vec<u8>, GpuError> {
        self.inner.pipeline_cache_data()
    }

    fn builtin_shader_overrides(&self) -> BTreeMap<String, usize> {
        self.inner.builtin_shader_overrides()
    }

    fn reload_builtin_shader(&mut self, name: &str, spv: &[u8]) -> Result<(), GpuError> {
        self.inner.reload_builtin_shader(name, spv)
    }

    fn reset_builtin_shader(&mut self, name: &str) -> Result<(), GpuError> {
        self.inner.reset_builtin_shader(name)
    }

    fn register_custom_shader(
        &mut self,
        name: &str,
        kind: CustomShaderKind,
        spv: &[u8],
        reflection: &Reflection,
    ) -> Result<(), GpuError> {
        self.inner.register_custom_shader(name, kind, spv, reflection)
    }

    fn register_custom_surface(
        &mut self,
        name: &str,
        untextured_spv: &[u8],
        untextured_refl: &Reflection,
        textured_spv: &[u8],
        textured_refl: &Reflection,
    ) -> Result<(), GpuError> {
        self.inner.register_custom_surface(name, untextured_spv, untextured_refl, textured_spv, textured_refl)
    }

    fn unregister_custom_shader(&mut self, name: &str) {
        self.inner.unregister_custom_shader(name)
    }

    fn custom_shaders(&self) -> Vec<(String, CustomShaderKind)> {
        self.inner.custom_shaders()
    }

    fn set_active_custom_surface(&mut self, name: Option<&str>) -> Result<(), GpuError> {
        self.inner.set_active_custom_surface(name)
    }

    fn set_active_custom_post(&mut self, name: Option<&str>) -> Result<(), GpuError> {
        self.inner.set_active_custom_post(name)
    }
}
