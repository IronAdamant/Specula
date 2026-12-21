//! Vulkan compute blendshape host (`morph_eval.spesh` / `crate::morph::morph_eval_spirv`).
//!
//! Owns the compute pipeline, immutable morph source buffers (`base_buffer`, CSR `ranges`,
//! `deltas`), per-entity morphed mesh registry, and per-slot BDA weight ring buffers.

use super::device::{buffer_barrier, Buffer, Device};
use super::stream::{self, Uploads, MAX_SLOTS};
use super::vk::*;
use crate::batch::Bounds;
use crate::morph::{
    check_morph_weights, morph_eval_spirv, MorphDeltaGpu, MorphPush, MorphRangeGpu, MorphSourceId,
    MORPH_WORKGROUP_SIZE,
};
use crate::{GpuError, IdKind, MemoryKind, MeshId, Vertex};
use std::collections::HashMap;
use std::ffi::c_void;
use std::mem::size_of;
use std::ptr;

/// Immutable GPU buffers of one uploaded morph source.
pub(crate) struct MorphSource {
    /// Complete mesh buffer (base `Vertex`es, optional skin/surface streams, indices).
    pub base_buffer: Buffer,
    pub base_address: u64,
    pub ranges_buffer: Buffer,
    pub ranges_address: u64,
    pub deltas_buffer: Buffer,
    pub deltas_address: u64,
    pub vert_count: u32,
    pub index_count: u32,
    pub joints: u32,
    pub skin_offset: Option<u64>,
    pub surface_offset: Option<u64>,
    pub index_offset: u64,
    pub total_bytes: u64,
    pub bounds: Bounds,
}

/// Metadata for a morphed `MeshId` allocated from a [`MorphSourceId`].
#[derive(Clone, Copy)]
pub(crate) struct MorphedMeshInfo {
    pub src: u32,
    pub dst_address: u64,
    pub vert_count: u32,
}

struct PendingMorph {
    src: u32,
    dst: u32,
    weights: Vec<f32>,
}

/// Vulkan compute state for GPU blendshapes.
#[derive(Default)]
pub(crate) struct MorphHost {
    shader: VkShaderModule,
    layout: VkPipelineLayout,
    pipeline: VkPipeline,
    pub sources: HashMap<u32, MorphSource>,
    pub morphed: HashMap<u32, MorphedMeshInfo>,
    pending: Vec<PendingMorph>,
    /// Per-`Uploads`-slot host-visible coherent BDA weight buffer (reused once slot fence signals).
    weight_ring: Vec<Option<(Buffer, u64)>>,
}

impl MorphHost {
    /// Lazily create the compute shader module, layout, and pipeline on first morph use.
    pub fn ensure_pipeline(&mut self, dev: &Device) -> Result<(), GpuError> {
        if self.pipeline != VK_NULL_HANDLE {
            return Ok(());
        }
        if !dev.compute_supported {
            return Err(GpuError::new("GPU blendshapes require a compute-capable Vulkan queue"));
        }
        let spv = morph_eval_spirv();
        let words: Vec<u32> = spv
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
            .collect();
        let mod_info = VkShaderModuleCreateInfo {
            s_type: ST_SHADER_MODULE_CREATE_INFO,
            p_next: ptr::null(),
            flags: 0,
            code_size: words.len() * 4,
            p_code: words.as_ptr(),
        };
        let mut shader = VK_NULL_HANDLE;
        // SAFETY: `words` is 4-byte aligned valid SPIR-V 1.6 that outlives the call.
        let r = unsafe { (dev.fns.create_shader_module)(dev.handle, &mod_info, ptr::null(), &mut shader) };
        if r != VK_SUCCESS {
            return Err(GpuError::vk("vkCreateShaderModule (morph_eval)", r));
        }

        let push = VkPushConstantRange {
            stage_flags: VK_SHADER_STAGE_COMPUTE_BIT,
            offset: 0,
            size: size_of::<MorphPush>() as u32,
        };
        let layout_info = VkPipelineLayoutCreateInfo {
            s_type: ST_PIPELINE_LAYOUT_CREATE_INFO,
            p_next: ptr::null(),
            flags: 0,
            set_layout_count: 0,
            p_set_layouts: ptr::null(),
            push_constant_range_count: 1,
            p_push_constant_ranges: &push,
        };
        let mut layout = VK_NULL_HANDLE;
        // SAFETY: valid device and create info.
        let r = unsafe { (dev.fns.create_pipeline_layout)(dev.handle, &layout_info, ptr::null(), &mut layout) };
        if r != VK_SUCCESS {
            // SAFETY: newly created shader module destroyed once on failure.
            unsafe { (dev.fns.destroy_shader_module)(dev.handle, shader, ptr::null()) };
            return Err(GpuError::vk("vkCreatePipelineLayout (morph_eval)", r));
        }

        let stage = VkPipelineShaderStageCreateInfo {
            s_type: ST_PIPELINE_SHADER_STAGE_CREATE_INFO,
            p_next: ptr::null(),
            flags: 0,
            stage: VK_SHADER_STAGE_COMPUTE_BIT,
            module: shader,
            p_name: c"main".as_ptr(),
            p_specialization_info: ptr::null(),
        };
        let pipe_info = VkComputePipelineCreateInfo {
            s_type: ST_COMPUTE_PIPELINE_CREATE_INFO,
            p_next: ptr::null(),
            flags: 0,
            stage,
            layout,
            base_pipeline_handle: VK_NULL_HANDLE,
            base_pipeline_index: -1,
        };
        let mut pipeline = VK_NULL_HANDLE;
        // SAFETY: valid device, stage and layout; `pipe_info` outlives the call.
        let r = unsafe {
            (dev.fns.create_compute_pipelines)(dev.handle, VK_NULL_HANDLE, 1, &pipe_info, ptr::null(), &mut pipeline)
        };
        if r != VK_SUCCESS {
            // SAFETY: newly created layout and shader destroyed once on failure.
            unsafe {
                (dev.fns.destroy_pipeline_layout)(dev.handle, layout, ptr::null());
                (dev.fns.destroy_shader_module)(dev.handle, shader, ptr::null());
            }
            return Err(GpuError::vk("vkCreateComputePipelines (morph_eval)", r));
        }
        self.shader = shader;
        self.layout = layout;
        self.pipeline = pipeline;
        Ok(())
    }

    /// Create a device-local buffer holding `bytes` of arbitrary `T` with BDA + storage usage.
    pub fn upload_device_storage<T: Copy>(
        dev: &Device,
        items: &[T],
        min_bytes: u64,
        what: &str,
        run_sync: impl FnOnce(&Device, Box<dyn FnOnce(&Device, VkCommandBuffer)>) -> Result<(), GpuError>,
    ) -> Result<(Buffer, u64), GpuError> {
        let data_bytes = std::mem::size_of_val(items) as u64;
        let size = data_bytes.max(min_bytes).max(16);
        let staging = dev.create_buffer(
            size,
            VK_BUFFER_USAGE_TRANSFER_SRC_BIT,
            VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT,
            0,
            MemoryKind::Staging,
            "morph staging",
        )?;
        // SAFETY: `staging.mapped` holds at least `size` bytes of coherent host memory.
        unsafe {
            ptr::write_bytes(staging.mapped as *mut u8, 0, size as usize);
            if data_bytes > 0 {
                ptr::copy_nonoverlapping(items.as_ptr() as *const u8, staging.mapped as *mut u8, data_bytes as usize);
            }
        }
        let buf = match dev.create_buffer(
            size,
            VK_BUFFER_USAGE_STORAGE_BUFFER_BIT
                | VK_BUFFER_USAGE_SHADER_DEVICE_ADDRESS_BIT
                | VK_BUFFER_USAGE_TRANSFER_DST_BIT,
            VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT,
            0,
            MemoryKind::Meshes,
            what,
        ) {
            Ok(b) => b,
            Err(e) => {
                dev.destroy_buffer(&staging);
                return Err(e);
            }
        };
        let src_h = staging.handle;
        let dst_h = buf.handle;
        let copied = run_sync(
            dev,
            Box::new(move |dev, cmd| {
                let region = VkBufferCopy { src_offset: 0, dst_offset: 0, size };
                // SAFETY: recording; both buffers are live and at least `size` bytes.
                unsafe { (dev.fns.cmd_copy_buffer)(cmd, src_h, dst_h, 1, &region) };
                dev.barrier(
                    cmd,
                    &[buffer_barrier(
                        dst_h,
                        VK_PIPELINE_STAGE_2_COPY_BIT,
                        VK_ACCESS_2_TRANSFER_WRITE_BIT,
                        VK_PIPELINE_STAGE_2_COMPUTE_SHADER_BIT,
                        VK_ACCESS_2_SHADER_STORAGE_READ_BIT,
                    )],
                    &[],
                );
            }),
        );
        dev.destroy_buffer(&staging);
        if let Err(e) = copied {
            dev.destroy_buffer(&buf);
            return Err(e);
        }
        let addr = dev.buffer_address(&buf);
        Ok((buf, addr))
    }

    /// Queue a morph compute dispatch (deduplicated per `dst` mesh until flushed).
    pub fn queue_dispatch(&mut self, src: MorphSourceId, dst: MeshId, weights: &[f32]) -> Result<(), GpuError> {
        if !self.sources.contains_key(&src.0) {
            return Err(GpuError::unknown(IdKind::MorphSource, src.0, " in dispatch_morph"));
        }
        let Some(&info) = self.morphed.get(&dst.0) else {
            return Err(GpuError::rejected(
                crate::ErrorReason::UnknownId { kind: IdKind::Mesh, id: dst.0 },
                format!("dispatch_morph: mesh {} was not allocated by alloc_morphed_mesh", dst.0),
            ));
        };
        if info.src != src.0 {
            return Err(GpuError::new(format!(
                "dispatch_morph: mesh {} belongs to morph source {}, not {}",
                dst.0, info.src, src.0
            )));
        }
        check_morph_weights(weights)?;
        if let Some(existing) = self.pending.iter_mut().find(|p| p.dst == dst.0) {
            existing.src = src.0;
            existing.weights.clear();
            existing.weights.extend_from_slice(weights);
        } else {
            self.pending.push(PendingMorph { src: src.0, dst: dst.0, weights: weights.to_vec() });
        }
        Ok(())
    }

    pub fn has_pending(&self) -> bool {
        !self.pending.is_empty()
    }

    pub fn forget_mesh(&mut self, mesh: MeshId) {
        self.morphed.remove(&mesh.0);
        self.pending.retain(|p| p.dst != mesh.0);
    }

    /// Record all queued morph dispatches into the current `Uploads` batch command buffer.
    ///
    /// Called immediately before `Uploads::flush` submits the batch, so every dispatch executes
    /// in queue order before the next frame's shadow, scene, and ID passes with zero stalls.
    pub fn record_pending(&mut self, dev: &Device, uploads: &mut Uploads) -> Result<(), GpuError> {
        if self.pending.is_empty() {
            return Ok(());
        }
        self.ensure_pipeline(dev)?;
        let (slot_idx, cmd) = uploads.recording_slot(dev)?;

        // Compute total weight buffer bytes (each dispatch padded to 16-byte / 4-float alignment).
        let mut offsets = Vec::with_capacity(self.pending.len());
        let mut total_bytes = 0u64;
        for p in &self.pending {
            offsets.push(total_bytes);
            let bytes = ((p.weights.len().max(1) * 4) as u64).div_ceil(16) * 16;
            total_bytes += bytes;
        }
        total_bytes = total_bytes.max(16);

        // Ensure `weight_ring[slot_idx]` exists and holds `total_bytes`.
        if self.weight_ring.len() < MAX_SLOTS {
            self.weight_ring.resize_with(MAX_SLOTS, || None);
        }
        let need_alloc = match &self.weight_ring[slot_idx] {
            Some((b, _)) => b.bytes < total_bytes,
            None => true,
        };
        if need_alloc {
            let cap = total_bytes.max(4096).next_power_of_two();
            let buf = dev.create_buffer(
                cap,
                VK_BUFFER_USAGE_STORAGE_BUFFER_BIT | VK_BUFFER_USAGE_SHADER_DEVICE_ADDRESS_BIT,
                VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT,
                0,
                MemoryKind::PerFrame,
                "morph weights",
            )?;
            let addr = dev.buffer_address(&buf);
            if let Some((old, _)) = self.weight_ring[slot_idx].replace((buf, addr)) {
                uploads.retire(stream::Retired::Buffer(old));
            }
        }
        let (w_buf, w_base_addr) = self.weight_ring[slot_idx].as_ref().expect("allocated above");
        for (p, &off) in self.pending.iter().zip(&offsets) {
            if !p.weights.is_empty() {
                // SAFETY: `w_buf.mapped` is coherent host memory of >= `total_bytes`, owned by
                // the recording slot whose fence has already signalled.
                unsafe {
                    ptr::copy_nonoverlapping(
                        p.weights.as_ptr() as *const u8,
                        (w_buf.mapped as *mut u8).add(off as usize),
                        std::mem::size_of_val(p.weights.as_slice()),
                    );
                }
            }
        }

        // Pre-compute barrier: make prior uploads, prior compute writes, and prior vertex reads
        // complete before compute reads/writes.
        dev.memory_barrier(
            cmd,
            VK_PIPELINE_STAGE_2_COPY_BIT
                | VK_PIPELINE_STAGE_2_VERTEX_ATTRIBUTE_INPUT_BIT
                | VK_PIPELINE_STAGE_2_COMPUTE_SHADER_BIT,
            VK_ACCESS_2_TRANSFER_WRITE_BIT | VK_ACCESS_2_SHADER_STORAGE_WRITE_BIT,
            VK_PIPELINE_STAGE_2_COMPUTE_SHADER_BIT,
            VK_ACCESS_2_SHADER_STORAGE_READ_BIT | VK_ACCESS_2_SHADER_STORAGE_WRITE_BIT,
        );

        // SAFETY: `cmd` is recording outside a rendering instance; compute pipeline and layout live.
        unsafe {
            (dev.fns.cmd_bind_pipeline)(cmd, VK_PIPELINE_BIND_POINT_COMPUTE, self.pipeline);
        }
        for (p, &off) in self.pending.iter().zip(&offsets) {
            let Some(src) = self.sources.get(&p.src) else { continue };
            let Some(&dst) = self.morphed.get(&p.dst) else { continue };
            let push = MorphPush {
                base_verts: src.base_address,
                dst_verts: dst.dst_address,
                ranges: src.ranges_address,
                deltas: src.deltas_address,
                weights: w_base_addr + off,
                vert_count: src.vert_count,
                weight_count: p.weights.len() as u32,
            };
            let groups = src.vert_count.div_ceil(MORPH_WORKGROUP_SIZE);
            // SAFETY: `cmd` is recording; `push` is 48 bytes matching layout; `groups >= 1`.
            unsafe {
                (dev.fns.cmd_push_constants)(
                    cmd,
                    self.layout,
                    VK_SHADER_STAGE_COMPUTE_BIT,
                    0,
                    size_of::<MorphPush>() as u32,
                    (&push as *const MorphPush).cast::<c_void>(),
                );
                (dev.fns.cmd_dispatch)(cmd, groups, 1, 1);
            }
        }

        // Post-compute barrier: make morphed vertex writes visible to vertex attribute input
        // (lit, shadow, ID passes), transfer readback, and subsequent compute dispatches.
        dev.memory_barrier(
            cmd,
            VK_PIPELINE_STAGE_2_COMPUTE_SHADER_BIT,
            VK_ACCESS_2_SHADER_STORAGE_WRITE_BIT,
            VK_PIPELINE_STAGE_2_VERTEX_ATTRIBUTE_INPUT_BIT
                | VK_PIPELINE_STAGE_2_COPY_BIT
                | VK_PIPELINE_STAGE_2_COMPUTE_SHADER_BIT,
            VK_ACCESS_2_VERTEX_ATTRIBUTE_READ_BIT
                | VK_ACCESS_2_TRANSFER_READ_BIT
                | VK_ACCESS_2_SHADER_STORAGE_READ_BIT
                | VK_ACCESS_2_SHADER_STORAGE_WRITE_BIT,
        );
        self.pending.clear();
        Ok(())
    }

    /// Retire a morph source's GPU buffers in queue order (after any pending dispatches finish).
    pub fn retire_source(&mut self, dev: &Device, uploads: &mut Uploads, src: MorphSourceId) {
        if self.pending.iter().any(|p| p.src == src.0) {
            let _ = self.record_pending(dev, uploads);
        }
        self.pending.retain(|p| p.src != src.0);
        if let Some(s) = self.sources.remove(&src.0) {
            uploads.retire(stream::Retired::Buffer(s.base_buffer));
            uploads.retire(stream::Retired::Buffer(s.ranges_buffer));
            uploads.retire(stream::Retired::Buffer(s.deltas_buffer));
        }
    }

    /// Read back a morphed mesh's vertex stream for verification tests.
    pub fn read_vertices(
        dev: &Device,
        buffer: VkBuffer,
        vert_count: u32,
        run_sync: impl FnOnce(&Device, Box<dyn FnOnce(&Device, VkCommandBuffer)>) -> Result<(), GpuError>,
    ) -> Result<Vec<Vertex>, GpuError> {
        let bytes = vert_count as u64 * size_of::<Vertex>() as u64;
        let readback = dev.create_buffer(
            bytes,
            VK_BUFFER_USAGE_TRANSFER_DST_BIT,
            VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT,
            VK_MEMORY_PROPERTY_HOST_CACHED_BIT,
            MemoryKind::Readback,
            "morph vertex readback",
        )?;
        let dst_h = readback.handle;
        let copied = run_sync(
            dev,
            Box::new(move |dev, cmd| {
                let region = VkBufferCopy { src_offset: 0, dst_offset: 0, size: bytes };
                // SAFETY: recording; source mesh buffer and readback buffer both hold >= `bytes`.
                unsafe { (dev.fns.cmd_copy_buffer)(cmd, buffer, dst_h, 1, &region) };
                dev.barrier(
                    cmd,
                    &[buffer_barrier(
                        dst_h,
                        VK_PIPELINE_STAGE_2_COPY_BIT,
                        VK_ACCESS_2_TRANSFER_WRITE_BIT,
                        VK_PIPELINE_STAGE_2_HOST_BIT,
                        VK_ACCESS_2_HOST_READ_BIT,
                    )],
                    &[],
                );
            }),
        );
        if let Err(e) = copied {
            dev.destroy_buffer(&readback);
            return Err(e);
        }
        let mut out = vec![Vertex::default(); vert_count as usize];
        // SAFETY: `readback.mapped` is coherent host memory of `bytes` bytes; fence completed.
        unsafe {
            ptr::copy_nonoverlapping(readback.mapped as *const u8, out.as_mut_ptr() as *mut u8, bytes as usize);
        }
        dev.destroy_buffer(&readback);
        Ok(out)
    }

    pub fn destroy(&mut self, dev: &Device) {
        self.pending.clear();
        self.morphed.clear();
        for (_, s) in self.sources.drain() {
            dev.destroy_buffer(&s.base_buffer);
            dev.destroy_buffer(&s.ranges_buffer);
            dev.destroy_buffer(&s.deltas_buffer);
        }
        for entry in self.weight_ring.drain(..).flatten() {
            dev.destroy_buffer(&entry.0);
        }
        // SAFETY: device idle; handles belong to `dev` and are destroyed once (null ignored).
        unsafe {
            (dev.fns.destroy_pipeline)(dev.handle, self.pipeline, ptr::null());
            (dev.fns.destroy_pipeline_layout)(dev.handle, self.layout, ptr::null());
            (dev.fns.destroy_shader_module)(dev.handle, self.shader, ptr::null());
        }
        self.pipeline = VK_NULL_HANDLE;
        self.layout = VK_NULL_HANDLE;
        self.shader = VK_NULL_HANDLE;
    }
}

/// Silence unused type warning if callers pass empty slices cleanly.
#[allow(dead_code)]
const _: () = assert!(size_of::<MorphRangeGpu>() == 8 && size_of::<MorphDeltaGpu>() == 32);
