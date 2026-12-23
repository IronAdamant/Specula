//! Vulkan recording and resource management for Sight's ID buffer (`crate::idbuffer`).

use super::device::{buffer_barrier, Buffer, Device, PendingBuffer};
use super::graph_vk::VkFrameGraph;
use super::pipelines::{PipelineKey, Pipelines};
use super::record::{FrameContext, PUSH_STAGES};
use super::vk::*;
use super::extent_of;
use crate::batch::Plan;
use crate::frame_plan::FramePass;
use crate::idbuffer::{
    bucket_for, coverage_covered, faces_for, record_ids, Covers, IdCounts, IdImage, IdParams2d, IdPass, IdPush, IdRes,
    BYTES_PER_PIXEL, FACES_ALL, FACES_COVER_GLASS, FACES_FOLIAGE, MAX_EPOCH, MAX_SEQ, SEEN_SLOTS, SEEN_WORDS,
    STATS_STRIDE,
};
use crate::{GpuError, MemoryKind};
use std::ffi::c_void;
use std::mem::size_of;
use std::ptr;

/// `VK_PIPELINE_STAGE_2_ALL_TRANSFER_BIT` (copies and fills).
const ALL_TRANSFER: VkFlags64 = 0x1000;
/// `VK_WHOLE_SIZE`.
const VK_WHOLE_SIZE: u64 = u64::MAX;

/// What recording the ID passes needs beyond the frame's context.
#[derive(Clone, Copy, Debug)]
pub struct IdFrame {
    pub opaque: [VkPipeline; 4],
    pub insert: [VkPipeline; 2],
    pub raster: [VkPipeline; 4],
    pub resolve: VkPipeline,
    pub terrain: [VkPipeline; 2],
    pub water: bool,
    pub sprite: [VkPipeline; 3],
    pub shape: [VkPipeline; 2],
    pub params_2d: u64,
    pub layout: VkPipelineLayout,
    pub ids_address: u64,
    pub stats: VkBuffer,
    pub stats_address: u64,
    pub stats_bytes: u64,
    pub stats_host: VkBuffer,
    pub seen: VkBuffer,
    pub seen_address: u64,
    pub seen_clear: bool,
    pub epoch: u32,
    pub res: IdRes,
    pub readback: VkBuffer,
    pub depth_readback: VkBuffer,
    pub extent: VkExtent2D,
    pub seq_at: u32,
    pub cover: u32,
    pub cover_host: VkBuffer,
}

fn fragment_to_fragment(buffer: VkBuffer) -> VkBufferMemoryBarrier2 {
    buffer_barrier(
        buffer,
        VK_PIPELINE_STAGE_2_FRAGMENT_SHADER_BIT,
        VK_ACCESS_2_SHADER_STORAGE_WRITE_BIT,
        VK_PIPELINE_STAGE_2_FRAGMENT_SHADER_BIT,
        VK_ACCESS_2_SHADER_STORAGE_READ_BIT | VK_ACCESS_2_SHADER_STORAGE_WRITE_BIT,
    )
}

/// Records ID pass `p` (the graph recorded its barriers; the storage buffers' are recorded here).
pub fn record(
    ctx: &FrameContext,
    cmd: VkCommandBuffer,
    g: &VkFrameGraph<FramePass>,
    p: usize,
    tag: FramePass,
    f: &IdFrame,
) {
    let dev = ctx.dev;
    match tag {
        FramePass::IdBuffer => {
            if f.stats != VK_NULL_HANDLE {
                // SAFETY: recording, outside any rendering instance; the stats buffer holds
                // stats_bytes (a multiple of 4), the slots are filled whole, and nothing pending
                // uses either (offscreen renders are synchronous).
                unsafe {
                    (dev.fns.cmd_fill_buffer)(cmd, f.stats, 0, f.stats_bytes, 0);
                    if f.seen_clear {
                        (dev.fns.cmd_fill_buffer)(cmd, f.seen, 0, VK_WHOLE_SIZE, 0);
                    }
                }
                let clear_to_atomics = |buffer| {
                    buffer_barrier(
                        buffer,
                        ALL_TRANSFER,
                        VK_ACCESS_2_TRANSFER_WRITE_BIT,
                        VK_PIPELINE_STAGE_2_FRAGMENT_SHADER_BIT,
                        VK_ACCESS_2_SHADER_STORAGE_READ_BIT | VK_ACCESS_2_SHADER_STORAGE_WRITE_BIT,
                    )
                };
                if f.seen_clear {
                    dev.barrier(cmd, &[clear_to_atomics(f.stats), clear_to_atomics(f.seen)], &[]);
                } else {
                    dev.barrier(cmd, &[clear_to_atomics(f.stats)], &[]);
                }
            }
            record_id_buffer(ctx, cmd, g, p, f);
        }
        FramePass::IdResolve => {
            if f.resolve != VK_NULL_HANDLE {
                dev.barrier(cmd, &[fragment_to_fragment(f.stats), fragment_to_fragment(f.seen)], &[]);
                record_id_resolve(ctx, cmd, g, p, f);
            }
        }
        FramePass::IdCopy => {
            let region = VkBufferImageCopy {
                buffer_offset: 0,
                buffer_row_length: 0,
                buffer_image_height: 0,
                image_subresource: VkImageSubresourceLayers {
                    aspect_mask: VK_IMAGE_ASPECT_COLOR_BIT,
                    mip_level: 0,
                    base_array_layer: 0,
                    layer_count: 1,
                },
                image_offset: VkOffset3D { x: 0, y: 0, z: 0 },
                image_extent: VkExtent3D { width: f.extent.width, height: f.extent.height, depth: 1 },
            };
            let image = g.image(f.res.ids).image;
            // SAFETY: recording; the graph moved the ids image to TRANSFER_SRC_OPTIMAL; the copy
            // region (the capture's size) lies inside the bucket-sized image, and the readback
            // buffer holds width × height × 4 bytes.
            unsafe {
                (dev.fns.cmd_copy_image_to_buffer)(
                    cmd,
                    image,
                    VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                    f.readback,
                    1,
                    &region,
                )
            };
            if f.depth_readback != VK_NULL_HANDLE {
                let depth_region = VkBufferImageCopy {
                    buffer_offset: 0,
                    buffer_row_length: 0,
                    buffer_image_height: 0,
                    image_subresource: VkImageSubresourceLayers {
                        aspect_mask: VK_IMAGE_ASPECT_DEPTH_BIT,
                        mip_level: 0,
                        base_array_layer: 0,
                        layer_count: 1,
                    },
                    image_offset: VkOffset3D { x: 0, y: 0, z: 0 },
                    image_extent: VkExtent3D { width: f.extent.width, height: f.extent.height, depth: 1 },
                };
                let depth_image = g.image(f.res.depth).image;
                // SAFETY: recording; the graph moved `ids_depth` to TRANSFER_SRC_OPTIMAL with
                // DEPTH_BIT aspect; the copy region lies inside the bucket-sized D32_SFLOAT depth
                // image and `depth_readback` holds width × height × 4 bytes.
                unsafe {
                    (dev.fns.cmd_copy_image_to_buffer)(
                        cmd,
                        depth_image,
                        VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                        f.depth_readback,
                        1,
                        &depth_region,
                    )
                };
            }
            if f.stats != VK_NULL_HANDLE {
                let atomics_to_copy = buffer_barrier(
                    f.stats,
                    VK_PIPELINE_STAGE_2_FRAGMENT_SHADER_BIT,
                    VK_ACCESS_2_SHADER_STORAGE_WRITE_BIT,
                    VK_PIPELINE_STAGE_2_COPY_BIT,
                    VK_ACCESS_2_TRANSFER_READ_BIT,
                );
                dev.barrier(cmd, &[atomics_to_copy], &[]);
                let copy = VkBufferCopy { src_offset: 0, dst_offset: 0, size: f.stats_bytes };
                // SAFETY: recording; both buffers hold stats_bytes.
                unsafe { (dev.fns.cmd_copy_buffer)(cmd, f.stats, f.stats_host, 1, &copy) };
                let copy_to_host = buffer_barrier(
                    f.stats_host,
                    VK_PIPELINE_STAGE_2_COPY_BIT,
                    VK_ACCESS_2_TRANSFER_WRITE_BIT,
                    VK_PIPELINE_STAGE_2_HOST_BIT,
                    VK_ACCESS_2_HOST_READ_BIT,
                );
                dev.barrier(cmd, &[copy_to_host], &[]);
            }
            if f.cover != 0 && f.cover_host != VK_NULL_HANDLE && f.seen != VK_NULL_HANDLE {
                let pixels = f.extent.width as u64 * f.extent.height as u64;
                let covers_to_copy = buffer_barrier(
                    f.seen,
                    VK_PIPELINE_STAGE_2_FRAGMENT_SHADER_BIT,
                    VK_ACCESS_2_SHADER_STORAGE_WRITE_BIT,
                    VK_PIPELINE_STAGE_2_COPY_BIT,
                    VK_ACCESS_2_TRANSFER_READ_BIT,
                );
                dev.barrier(cmd, &[covers_to_copy], &[]);
                let copy = VkBufferCopy { src_offset: pixels * SEEN_SLOTS * 4, dst_offset: 0, size: pixels * 4 };
                // SAFETY: recording; the sets buffer holds SEEN_WORDS words per pixel of at least
                // this capture, the host copy at least `pixels` words.
                unsafe { (dev.fns.cmd_copy_buffer)(cmd, f.seen, f.cover_host, 1, &copy) };
                let copy_to_host = buffer_barrier(
                    f.cover_host,
                    VK_PIPELINE_STAGE_2_COPY_BIT,
                    VK_ACCESS_2_TRANSFER_WRITE_BIT,
                    VK_PIPELINE_STAGE_2_HOST_BIT,
                    VK_ACCESS_2_HOST_READ_BIT,
                );
                dev.barrier(cmd, &[copy_to_host], &[]);
            }
        }
        _ => unreachable!("not an ID pass"),
    }
}

fn push_for(ctx: &FrameContext, f: &IdFrame) -> IdPush {
    IdPush {
        frame: ctx.upload.frame_address(),
        draws: ctx.upload.records_address(),
        ids: f.ids_address,
        stats: f.stats_address,
        seen: f.seen_address,
        faces: FACES_ALL,
        width: f.extent.width,
        epoch: f.epoch,
        height: f.extent.height,
        bones: ctx.upload.bones_address(ctx.scratch.records.len(), ctx.scratch.overlay.len()),
        seq_at: f.seq_at,
        cover: f.cover,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Opaque,
    Insert,
    Raster,
}

impl Step {
    fn pipeline(self, f: &IdFrame, skinned: bool, textured: bool, terrain: bool) -> VkPipeline {
        let streams = skinned as usize | (textured as usize) << 1;
        if terrain {
            return match self {
                Step::Opaque => f.terrain[0],
                Step::Insert => VK_NULL_HANDLE,
                Step::Raster => f.terrain[1],
            };
        }
        match self {
            Step::Opaque => f.opaque[streams],
            Step::Insert => f.insert[skinned as usize],
            Step::Raster => f.raster[streams],
        }
    }

    fn wants(self, blended: bool) -> bool {
        match self {
            Step::Opaque => !blended,
            Step::Insert => blended,
            Step::Raster => true,
        }
    }
}

/// # Safety
/// `cmd` is recording inside a rendering instance, with the descriptor set bound for `f.layout`;
/// every ID pipeline uses `f.layout`; mesh buffers are live (`check_frame`); the frame upload holds
/// one record per plan entry (and bone palettes) and the ids buffer one id per record.
unsafe fn draw_batches(ctx: &FrameContext, cmd: VkCommandBuffer, f: &IdFrame, step: Step, compare: i32) {
    let dev = ctx.dev;
    let mut push = push_for(ctx, f);
    let mut pushed = None;
    let mut bound = VK_NULL_HANDLE;
    let mut bound_mesh = None;
    let twice = |b: &&crate::batch::Batch| b.material == crate::Material::Glass && b.pass == 0;
    for batch in ctx.scratch.plan.batches.iter().filter(|b| step.wants(b.material.blended()) && !twice(b)) {
        let Some(mesh) = ctx.meshes.get(&batch.mesh.0) else { continue };
        let skinned = batch.skinned && mesh.skin_offset.is_some();
        let textured = batch.textured && mesh.surface_offset.is_some();
        let terrain = batch.material == crate::Material::Terrain;
        if batch.material == crate::Material::Water && !f.water {
            continue;
        }
        let pipeline = step.pipeline(f, skinned, textured, terrain);
        if pipeline == VK_NULL_HANDLE {
            continue;
        }
        push.faces = if step == Step::Opaque { FACES_ALL } else { faces_for(batch.material) };
        if batch.material == crate::Material::Lit && !terrain {
            push.faces |= FACES_FOLIAGE;
        }
        if step == Step::Insert && batch.material == crate::Material::Glass {
            push.faces |= FACES_COVER_GLASS;
        }
        let bones = if terrain { ctx.upload.terrains_address(ctx.scratch.terrains_at) } else { push_for(ctx, f).bones };
        if push.bones != bones {
            push.bones = bones;
            pushed = None;
        }
        // SAFETY: as the caller promises; every referenced struct outlives its call.
        unsafe {
            if pipeline != bound {
                (dev.fns.cmd_bind_pipeline)(cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, pipeline);
                if step != Step::Raster {
                    (dev.fns.cmd_set_depth_compare_op)(cmd, compare);
                }
                bound = pipeline;
            }
            if pushed != Some(push.faces) {
                (dev.fns.cmd_push_constants)(
                    cmd,
                    f.layout,
                    PUSH_STAGES,
                    0,
                    size_of::<IdPush>() as u32,
                    &push as *const IdPush as *const c_void,
                );
                pushed = Some(push.faces);
            }
            if bound_mesh != Some(batch.mesh) {
                mesh.bind(dev, cmd);
                bound_mesh = Some(batch.mesh);
            }
            (dev.fns.cmd_draw_indexed)(cmd, mesh.index_count, batch.count, 0, 0, batch.first);
        }
    }
}

/// # Safety
/// `cmd` is recording inside the `id_buffer` rendering instance, the descriptor set bound for
/// `f.layout`; the 2D plan's records are in the frame upload; shape meshes are live (`check_2d`).
unsafe fn draw_2d(ctx: &FrameContext, cmd: VkCommandBuffer, f: &IdFrame, step: Step) {
    use crate::sprite::{BatchKind, QUAD_MESH};
    let plan = &ctx.scratch.two_d;
    if plan.batches.is_empty() || f.params_2d == 0 {
        return;
    }
    let dev = ctx.dev;
    let items = ctx.upload.items_address(ctx.scratch.records.len(), ctx.scratch.overlay.len(), ctx.frame.bones.len());
    let mut push = plan.push(ctx.upload.frame_address(), items);
    push.pad = [f.params_2d as u32, (f.params_2d >> 32) as u32];
    let compare = if ctx.frame.reverse_z { VK_COMPARE_OP_GREATER_OR_EQUAL } else { VK_COMPARE_OP_LESS_OR_EQUAL };
    let mut bound = VK_NULL_HANDLE;
    let mut bound_compare = None;
    let mut bound_mesh = None;
    for b in &plan.batches {
        let pipeline = match (step, b.kind) {
            (Step::Opaque, BatchKind::Cutout) => f.sprite[0],
            (Step::Insert, BatchKind::Cutout) if f.cover != 0 => f.sprite[1],
            (Step::Insert, BatchKind::Blended | BatchKind::Glyph) => f.sprite[1],
            (Step::Insert, BatchKind::Shape(_)) => f.shape[0],
            (Step::Raster, BatchKind::Shape(_)) => f.shape[1],
            (Step::Raster, _) => f.sprite[2],
            _ => VK_NULL_HANDLE,
        };
        if pipeline == VK_NULL_HANDLE {
            continue;
        }
        // SAFETY: as the caller promises; every referenced struct outlives its call.
        unsafe {
            if pipeline != bound {
                (dev.fns.cmd_bind_pipeline)(cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, pipeline);
                if bound == VK_NULL_HANDLE {
                    (dev.fns.cmd_push_constants)(
                        cmd,
                        f.layout,
                        PUSH_STAGES,
                        0,
                        size_of::<crate::sprite::SpritePush>() as u32,
                        &push as *const crate::sprite::SpritePush as *const c_void,
                    );
                }
                bound = pipeline;
                bound_compare = None;
            }
            let want = if step == Step::Insert && b.kind == BatchKind::Cutout { VK_COMPARE_OP_EQUAL } else { compare };
            if step != Step::Raster && bound_compare != Some(want) {
                (dev.fns.cmd_set_depth_compare_op)(cmd, want);
                bound_compare = Some(want);
            }
            match b.kind {
                BatchKind::Shape(mesh) => {
                    let Some(m) = ctx.meshes.get(&mesh.0) else { continue };
                    if bound_mesh != Some(mesh.0) {
                        let offset: VkDeviceSize = m.base;
                        (dev.fns.cmd_bind_vertex_buffers)(cmd, 0, 1, &m.buffer.handle, &offset);
                        (dev.fns.cmd_bind_index_buffer)(cmd, m.buffer.handle, m.index_offset, VK_INDEX_TYPE_UINT32);
                        bound_mesh = Some(mesh.0);
                    }
                    (dev.fns.cmd_draw_indexed)(cmd, m.index_count, b.count, 0, 0, b.first);
                }
                _ => {
                    let Some(q) = ctx.meshes.get(&QUAD_MESH) else { continue };
                    if bound_mesh != Some(QUAD_MESH) {
                        (dev.fns.cmd_bind_index_buffer)(cmd, q.buffer.handle, q.index_offset, VK_INDEX_TYPE_UINT32);
                        bound_mesh = Some(QUAD_MESH);
                    }
                    (dev.fns.cmd_draw_indexed)(cmd, 6, b.count, 0, 0, b.first);
                }
            }
        }
    }
}

fn record_id_buffer(ctx: &FrameContext, cmd: VkCommandBuffer, g: &VkFrameGraph<FramePass>, p: usize, f: &IdFrame) {
    let (dev, frame) = (ctx.dev, ctx.frame);
    let color = g.color_attachment(p, f.res.ids, [0.0; 4]);
    let depth = g.depth_attachment(p, f.res.depth, if frame.reverse_z { 0.0 } else { 1.0 }, None);
    let area = VkRect2D { offset: VkOffset2D { x: 0, y: 0 }, extent: f.extent };
    let rendering = VkRenderingInfo {
        s_type: ST_RENDERING_INFO,
        p_next: ptr::null(),
        flags: 0,
        render_area: area,
        layer_count: 1,
        view_mask: 0,
        color_attachment_count: 1,
        p_color_attachments: &color,
        p_depth_attachment: &depth,
        p_stencil_attachment: ptr::null(),
    };
    let viewport = VkViewport {
        x: 0.0,
        y: 0.0,
        width: f.extent.width as f32,
        height: f.extent.height as f32,
        min_depth: 0.0,
        max_depth: 1.0,
    };
    let compare = if frame.reverse_z { VK_COMPARE_OP_GREATER } else { VK_COMPARE_OP_LESS };
    // SAFETY: `cmd` is recording; every referenced struct outlives its call; the descriptor set
    // is compatible with `f.layout`; occluder rectangles lie inside the render area.
    unsafe {
        (dev.fns.cmd_begin_rendering)(cmd, &rendering);
        (dev.fns.cmd_set_viewport)(cmd, 0, 1, &viewport);
        (dev.fns.cmd_set_scissor)(cmd, 0, 1, &area);
        ctx.descriptors.bind(dev, cmd, f.layout);
        if !ctx.id_occluders.is_empty() {
            let near = VkClearAttachment {
                aspect_mask: VK_IMAGE_ASPECT_DEPTH_BIT,
                color_attachment: 0,
                clear_value: VkClearValue { float32: [if frame.reverse_z { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0] },
            };
            (dev.fns.cmd_clear_attachments)(cmd, 1, &near, ctx.id_occluders.len() as u32, ctx.id_occluders.as_ptr());
        }
        for step in [Step::Opaque, Step::Insert, Step::Raster] {
            draw_batches(ctx, cmd, f, step, compare);
            draw_2d(ctx, cmd, f, step);
        }
        (dev.fns.cmd_end_rendering)(cmd);
    }
}

fn record_id_resolve(ctx: &FrameContext, cmd: VkCommandBuffer, g: &VkFrameGraph<FramePass>, p: usize, f: &IdFrame) {
    let (dev, frame) = (ctx.dev, ctx.frame);
    let depth = g.depth_attachment(p, f.res.depth, if frame.reverse_z { 0.0 } else { 1.0 }, None);
    let area = VkRect2D { offset: VkOffset2D { x: 0, y: 0 }, extent: f.extent };
    let rendering = VkRenderingInfo {
        s_type: ST_RENDERING_INFO,
        p_next: ptr::null(),
        flags: 0,
        render_area: area,
        layer_count: 1,
        view_mask: 0,
        color_attachment_count: 0,
        p_color_attachments: ptr::null(),
        p_depth_attachment: &depth,
        p_stencil_attachment: ptr::null(),
    };
    let viewport = VkViewport {
        x: 0.0,
        y: 0.0,
        width: f.extent.width as f32,
        height: f.extent.height as f32,
        min_depth: 0.0,
        max_depth: 1.0,
    };
    let push = push_for(ctx, f);
    // SAFETY: `cmd` is recording; every referenced struct outlives its call; the pipeline uses
    // `f.layout` and renders depth-only; its full-screen triangle covers the render area.
    unsafe {
        (dev.fns.cmd_begin_rendering)(cmd, &rendering);
        (dev.fns.cmd_set_viewport)(cmd, 0, 1, &viewport);
        (dev.fns.cmd_set_scissor)(cmd, 0, 1, &area);
        (dev.fns.cmd_bind_pipeline)(cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, f.resolve);
        (dev.fns.cmd_push_constants)(
            cmd,
            f.layout,
            PUSH_STAGES,
            0,
            size_of::<IdPush>() as u32,
            &push as *const IdPush as *const c_void,
        );
        (dev.fns.cmd_draw)(cmd, 3, 1, 0, 0);
        (dev.fns.cmd_end_rendering)(cmd);
    }
}

#[derive(Clone, Copy)]
enum Memory {
    Upload,
    Device,
    Readback,
    Shared,
}

struct Grown {
    buffer: Buffer,
    address: u64,
    size: u64,
}

impl Grown {
    fn ensure<'a>(
        slot: &'a mut Option<Grown>,
        dev: &Device,
        bytes: u64,
        usage: VkFlags,
        memory: Memory,
        what: &str,
    ) -> Result<&'a Grown, GpuError> {
        if slot.as_ref().is_none_or(|g| g.size < bytes) {
            let want = match memory {
                Memory::Shared => bytes,
                _ => bytes.max(slot.as_ref().map_or(1024, |g| g.size * 2)),
            };
            let host = VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT;
            let buffer = match memory {
                Memory::Upload => dev
                    .create_buffer(want, usage, host, VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT, MemoryKind::PerFrame, what)
                    .or_else(|_| dev.create_buffer(want, usage, host, 0, MemoryKind::PerFrame, what))?,
                Memory::Device => {
                    dev.create_buffer(want, usage, VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT, 0, MemoryKind::PerFrame, what)?
                }
                Memory::Readback => {
                    dev.create_buffer(want, usage, host, VK_MEMORY_PROPERTY_HOST_CACHED_BIT, MemoryKind::Readback, what)?
                }
                Memory::Shared => dev.create_buffer(
                    want,
                    usage,
                    VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT,
                    0,
                    MemoryKind::RenderTargets,
                    what,
                )?,
            };
            let address =
                if usage & VK_BUFFER_USAGE_SHADER_DEVICE_ADDRESS_BIT != 0 { dev.buffer_address(&buffer) } else { 0 };
            if let Some(old) = slot.replace(Grown { buffer, address, size: want }) {
                dev.destroy_buffer(&old.buffer);
            }
        }
        Ok(slot.as_ref().expect("just made"))
    }

    fn adopt(slot: &mut Option<Grown>, ahead: &mut Option<Grown>, dev: &Device, bytes: u64) {
        if slot.as_ref().is_some_and(|g| g.size >= bytes) || ahead.as_ref().is_none_or(|g| g.size < bytes) {
            return;
        }
        if let Some(old) = std::mem::replace(slot, ahead.take()) {
            dev.destroy_buffer(&old.buffer);
        }
    }
}

enum Ahead {
    Pending(PendingBuffer),
    Ready(Grown),
}

impl Ahead {
    fn size(&self) -> u64 {
        match self {
            Ahead::Pending(p) => p.size,
            Ahead::Ready(g) => g.size,
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn make_ahead(
    slot: &Option<Grown>,
    ahead: &mut Option<Ahead>,
    dev: &Device,
    need: u64,
    want: u64,
    usage: VkFlags,
    memory: Memory,
    what: &str,
) -> Result<bool, GpuError> {
    if slot.as_ref().is_some_and(|g| g.size >= need) {
        return Ok(true);
    }
    if ahead.as_ref().is_some_and(|a| a.size() < need) {
        match ahead.take() {
            Some(Ahead::Pending(p)) => dev.abandon_buffer(p),
            Some(Ahead::Ready(g)) => dev.destroy_buffer(&g.buffer),
            None => {}
        }
    }
    if ahead.is_none() {
        let host = VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT;
        let (required, preferred, kind) = match memory {
            Memory::Upload => (host, VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT, MemoryKind::PerFrame),
            Memory::Device => (VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT, 0, MemoryKind::PerFrame),
            Memory::Readback => (host, VK_MEMORY_PROPERTY_HOST_CACHED_BIT, MemoryKind::Readback),
            Memory::Shared => (VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT, 0, MemoryKind::RenderTargets),
        };
        *ahead = Some(Ahead::Pending(dev.create_buffer_ahead(want, usage, required, preferred, kind, what)?));
    }
    match ahead.take() {
        Some(Ahead::Pending(p)) => match dev.finish_buffer(p, false)? {
            Ok(buffer) => {
                let address = if usage & VK_BUFFER_USAGE_SHADER_DEVICE_ADDRESS_BIT != 0 {
                    dev.buffer_address(&buffer)
                } else {
                    0
                };
                *ahead = Some(Ahead::Ready(Grown { buffer, address, size: want }));
            }
            Err(p) => *ahead = Some(Ahead::Pending(p)),
        },
        other => *ahead = other,
    }
    Ok(matches!(ahead, Some(Ahead::Ready(_))))
}

fn take_ready(ahead: &mut Option<Ahead>) -> Option<Grown> {
    match ahead.take() {
        Some(Ahead::Ready(g)) => Some(g),
        other => {
            *ahead = other;
            None
        }
    }
}

/// Every Vulkan ID buffer resource of a `GpuInner`.
#[derive(Default)]
pub struct IdResources {
    upload: Option<Grown>,
    params_2d: Option<Grown>,
    scratch: Vec<u32>,
    readback: Option<Grown>,
    depth_readback: Option<Grown>,
    stats: Option<Grown>,
    stats_host: Option<Grown>,
    seen: Option<Grown>,
    epoch: u32,
    seen_dirty: bool,
    pub bucket: (u32, u32),
    pub blended_disabled: bool,
    pending: Option<Last>,
    last: Option<Last>,
    occluders: Vec<VkClearRect>,
    readback_ahead: Option<Ahead>,
    seen_ahead: Option<Ahead>,
    cover_host: Option<Grown>,
    seqs: Vec<u32>,
}

#[derive(Clone, Debug)]
struct Last {
    target: u32,
    extent: VkExtent2D,
    max_id: u32,
    blended_counted: bool,
    has_blended: Vec<bool>,
    has_depth: bool,
    cleared: bool,
    cover: Option<(Vec<u32>, u32)>,
}

impl IdResources {
    #[allow(clippy::too_many_arguments)]
    pub fn frame(
        &mut self,
        dev: &Device,
        pipelines: &mut Pipelines,
        plans: (&Plan, &crate::sprite::Plan2d),
        frame: &crate::FrameDesc,
        draw_ids: &[u32],
        res: IdRes,
        target: u32,
        extent: VkExtent2D,
        graph: &mut VkFrameGraph<FramePass>,
    ) -> Result<IdFrame, GpuError> {
        let (plan, plan_2d) = plans;
        let draws = frame.draws;
        record_ids(plan, draw_ids, &mut self.scratch);
        let ids_2d_at = self.scratch.len();
        let ids_2d = &draw_ids[draws.len().min(draw_ids.len())..];
        self.scratch.extend(plan_2d.order.iter().map(|&i| ids_2d.get(i as usize).copied().unwrap_or(0)));
        let total = self.scratch.len();
        let max_id = draw_ids.iter().copied().max().unwrap_or(0);
        let seqs = &mut self.seqs;
        seqs.clear();
        seqs.resize(total, 0);
        for (r, s) in seqs[ids_2d_at..].iter_mut().enumerate() {
            *s = (r as u32 + 1).min(MAX_SEQ);
        }
        let mut next = (total - ids_2d_at) as u32 + 1;
        for water in [false, true] {
            for b in plan
                .batches
                .iter()
                .filter(|b| b.material.blended() && (b.material == crate::Material::Water) == water)
            {
                for r in b.first as usize..(b.first + b.count) as usize {
                    if let Some(s) = seqs.get_mut(r) {
                        *s = next.min(MAX_SEQ);
                        next = next.saturating_add(1);
                    }
                }
            }
        }
        let mut last = vec![0u32; max_id as usize];
        for (&id, &s) in self.scratch.iter().zip(seqs.iter()) {
            if id != 0 && id <= max_id {
                let l = &mut last[(id - 1) as usize];
                *l = (*l).max(s);
            }
        }
        self.scratch.extend_from_slice(seqs);
        self.scratch.extend_from_slice(&last);
        let addr = VK_BUFFER_USAGE_SHADER_DEVICE_ADDRESS_BIT;
        let upload = Grown::ensure(
            &mut self.upload,
            dev,
            (self.scratch.len().max(1) * 4) as u64,
            addr,
            Memory::Upload,
            "id upload",
        )?;
        // SAFETY: `mapped` is coherent host memory of at least `scratch.len()` u32s that the GPU
        // no longer reads (offscreen renders wait for completion).
        unsafe { ptr::copy_nonoverlapping(self.scratch.as_ptr(), upload.buffer.mapped as *mut u32, self.scratch.len()) };
        let ids_address = upload.address;
        let ids_2d_address = upload.address + ids_2d_at as u64 * 4;
        let pixels = extent.width as u64 * extent.height as u64;
        let mut spare = take_ready(&mut self.readback_ahead);
        Grown::adopt(&mut self.readback, &mut spare, dev, pixels * BYTES_PER_PIXEL);
        if let Some(g) = spare {
            self.readback_ahead = Some(Ahead::Ready(g));
        }
        let readback = Grown::ensure(
            &mut self.readback,
            dev,
            pixels * BYTES_PER_PIXEL,
            VK_BUFFER_USAGE_TRANSFER_DST_BIT,
            Memory::Readback,
            "id readback",
        )?;
        let readback = readback.buffer.handle;
        graph.bind_buffer(res.readback, readback);
        let depth_readback = match res.depth_readback {
            Some(depth_res) => {
                let db = Grown::ensure(
                    &mut self.depth_readback,
                    dev,
                    pixels * BYTES_PER_PIXEL,
                    VK_BUFFER_USAGE_TRANSFER_DST_BIT,
                    Memory::Readback,
                    "id depth readback",
                )?;
                let h = db.buffer.handle;
                graph.bind_buffer(depth_res, h);
                h
            }
            None => VK_NULL_HANDLE,
        };
        let mut has_blended = vec![false; max_id as usize];
        for (d, &id) in draws.iter().zip(draw_ids) {
            if id != 0 && d.material.blended() {
                has_blended[(id - 1) as usize] = true;
            }
        }
        for (d, &id) in frame.draws_2d.iter().zip(ids_2d) {
            let blended = match d {
                crate::Draw2d::Sprite(s) => s.blend == crate::SpriteBlend::Blended,
                crate::Draw2d::Tiles(t) => t.blend == crate::SpriteBlend::Blended,
                crate::Draw2d::Shape(_) | crate::Draw2d::Text(_) => true,
            };
            if id != 0 && blended {
                has_blended[(id - 1) as usize] = true;
            }
        }
        let count_blended = dev.fragment_atomics && !self.blended_disabled;
        let (mut stats, mut stats_address, mut stats_host, mut stats_bytes) = (VK_NULL_HANDLE, 0, VK_NULL_HANDLE, 0);
        let (mut seen, mut seen_address, mut seen_clear) = (VK_NULL_HANDLE, 0, false);
        let (mut insert, mut raster, mut resolve) = ([VK_NULL_HANDLE; 2], [VK_NULL_HANDLE; 4], VK_NULL_HANDLE);
        let ready = pipelines.variants;
        let variant = |pass: IdPass, skinned: bool, textured: bool| {
            let have = (!skinned || ready.skinned) && (!textured || ready.textured);
            have.then(|| pipelines.built(PipelineKey::Ids { pass, skinned, textured })).flatten().unwrap_or(VK_NULL_HANDLE)
        };
        let streams = |pass: IdPass| [(false, false), (true, false), (false, true), (true, true)].map(|(s, t)| variant(pass, s, t));
        if count_blended {
            stats_bytes = (max_id.max(1) as usize * STATS_STRIDE * 4) as u64;
            let usage = addr | VK_BUFFER_USAGE_TRANSFER_SRC_BIT | VK_BUFFER_USAGE_TRANSFER_DST_BIT | VK_BUFFER_USAGE_STORAGE_BUFFER_BIT;
            let s = Grown::ensure(&mut self.stats, dev, stats_bytes, usage, Memory::Device, "id stats")?;
            (stats, stats_address) = (s.buffer.handle, s.address);
            if has_blended.iter().any(|b| *b) {
                let bucket_bytes = (self.bucket.0 as u64 * self.bucket.1 as u64).max(pixels) * SEEN_WORDS * 4;
                let usage = addr | VK_BUFFER_USAGE_TRANSFER_SRC_BIT | VK_BUFFER_USAGE_TRANSFER_DST_BIT | VK_BUFFER_USAGE_STORAGE_BUFFER_BIT;
                let before = self.seen.as_ref().map(|g| g.buffer.handle);
                let mut spare = take_ready(&mut self.seen_ahead);
                Grown::adopt(&mut self.seen, &mut spare, dev, bucket_bytes);
                if let Some(g) = spare {
                    self.seen_ahead = Some(Ahead::Ready(g));
                }
                let s = Grown::ensure(&mut self.seen, dev, bucket_bytes, usage, Memory::Shared, "id sets")?;
                (seen, seen_address) = (s.buffer.handle, s.address);
                if before != Some(seen) {
                    self.seen_dirty = true;
                }
                seen_clear = self.next_epoch();
                insert = [variant(IdPass::Insert, false, false), variant(IdPass::Insert, true, false)];
                resolve = variant(IdPass::Resolve, false, false);
            }
            stats_host = Grown::ensure(
                &mut self.stats_host,
                dev,
                stats_bytes,
                VK_BUFFER_USAGE_TRANSFER_DST_BIT,
                Memory::Readback,
                "id stats readback",
            )?
            .buffer
            .handle;
            raster = streams(IdPass::Raster);
        }
        let cover = u32::from(seen != VK_NULL_HANDLE);
        let mut cover_host = VK_NULL_HANDLE;
        if cover != 0 {
            cover_host = Grown::ensure(
                &mut self.cover_host,
                dev,
                pixels * 4,
                VK_BUFFER_USAGE_TRANSFER_DST_BIT,
                Memory::Readback,
                "id covers readback",
            )?
            .buffer
            .handle;
        }
        let built = |pass: IdPass, shape: bool| pipelines.built(PipelineKey::Ids2d { pass, shape }).unwrap_or(VK_NULL_HANDLE);
        let mut sprite = [built(IdPass::Opaque, false), VK_NULL_HANDLE, VK_NULL_HANDLE];
        let mut shape = [VK_NULL_HANDLE; 2];
        if count_blended {
            if insert[0] != VK_NULL_HANDLE {
                (sprite[1], shape[0]) = (built(IdPass::Insert, false), built(IdPass::Insert, true));
            }
            (sprite[2], shape[1]) = (built(IdPass::Raster, false), built(IdPass::Raster, true));
        }
        let mut params_address = 0;
        if !plan_2d.batches.is_empty() {
            let p = Grown::ensure(&mut self.params_2d, dev, size_of::<IdParams2d>() as u64, addr, Memory::Upload, "id 2d params")?;
            let params = IdParams2d {
                ids: ids_2d_address,
                stats: stats_address,
                seen: seen_address,
                width: extent.width,
                epoch: self.epoch,
                height: extent.height,
                seq_at: total as u32,
                cover,
                pad: 0,
            };
            // SAFETY: `mapped` is coherent host memory of at least one IdParams2d; 8-byte aligned.
            unsafe { ptr::write(p.buffer.mapped as *mut IdParams2d, params) };
            params_address = p.address;
        }
        self.pending = Some(Last {
            target,
            extent,
            max_id,
            blended_counted: count_blended,
            has_blended,
            has_depth: depth_readback != VK_NULL_HANDLE,
            cleared: seen_clear,
            cover: (cover != 0).then_some((last, self.epoch)),
        });
        let terrain_ids = |raster: bool| {
            if ready.terrain {
                pipelines.built(PipelineKey::IdsTerrain { raster }).unwrap_or(VK_NULL_HANDLE)
            } else {
                VK_NULL_HANDLE
            }
        };
        let terrain = [terrain_ids(false), if count_blended { terrain_ids(true) } else { VK_NULL_HANDLE }];
        Ok(IdFrame {
            terrain,
            water: ready.terrain,
            opaque: streams(IdPass::Opaque),
            insert,
            raster,
            resolve,
            sprite,
            shape,
            params_2d: params_address,
            layout: pipelines.layout,
            ids_address,
            stats,
            stats_address,
            stats_bytes,
            stats_host,
            seen,
            seen_address,
            seen_clear,
            epoch: self.epoch,
            res,
            readback,
            depth_readback,
            extent,
            seq_at: total as u32,
            cover,
            cover_host,
        })
    }

    pub fn set_occluders(&mut self, rects: &[[u32; 4]], extent: VkExtent2D) {
        self.occluders.clear();
        self.occluders.extend(rects.iter().filter_map(|&r| clamp_rect(r, extent)));
    }

    pub fn occluders(&self) -> &[VkClearRect] {
        &self.occluders
    }

    fn next_epoch(&mut self) -> bool {
        self.epoch += 1;
        if self.epoch > MAX_EPOCH {
            self.seen_dirty = true;
        }
        if self.seen_dirty {
            self.epoch = 1;
        }
        self.seen_dirty
    }

    pub fn starting(&mut self, target: u32, ids: bool) {
        self.pending = None;
        if ids || self.last.as_ref().is_some_and(|l| l.target == target) {
            self.last = None;
        }
    }

    pub fn finished(&mut self) {
        if let Some(p) = self.pending.take() {
            if p.cleared {
                self.seen_dirty = false;
            }
            self.last = Some(p);
        }
    }

    pub fn forget(&mut self, target: u32) {
        if self.last.as_ref().is_some_and(|l| l.target == target) {
            self.last = None;
        }
    }

    fn check(&self, target: u32, what: &str) -> Result<&Last, GpuError> {
        match &self.last {
            Some(l) if l.target == target => Ok(l),
            _ => Err(GpuError::new(format!("{what}: target {target}'s last render had no ID buffer (use render_with_ids)"))),
        }
    }

    fn opaque_ids(&self, extent: VkExtent2D) -> &[u32] {
        let n = extent.width as usize * extent.height as usize;
        let buffer = &self.readback.as_ref().expect("an ID render made it").buffer;
        // SAFETY: the readback is persistently mapped coherent memory of at least n u32s,
        // 4-byte aligned, written by the finished render.
        unsafe { std::slice::from_raw_parts(buffer.mapped as *const u32, n) }
    }

    fn depth_values(&self, extent: VkExtent2D) -> &[f32] {
        let n = extent.width as usize * extent.height as usize;
        let buffer = &self.depth_readback.as_ref().expect("a depth ID render made it").buffer;
        // SAFETY: the depth readback is persistently mapped coherent memory of at least n f32s,
        // 4-byte aligned, written by the finished render.
        unsafe { std::slice::from_raw_parts(buffer.mapped as *const f32, n) }
    }

    pub fn ids_roi(&self, target: u32, x: u32, y: u32, width: u32, height: u32) -> Result<Vec<u32>, GpuError> {
        let extent = self.check(target, "read_ids_roi")?.extent;
        check_roi("read_ids_roi", extent, x, y, width, height)?;
        if width == 0 || height == 0 {
            return Ok(Vec::new());
        }
        let w = extent.width as usize;
        let all = self.opaque_ids(extent);
        let mut out = Vec::with_capacity(width as usize * height as usize);
        for row_y in y..y + height {
            let start = row_y as usize * w + x as usize;
            out.extend_from_slice(&all[start..start + width as usize]);
        }
        Ok(out)
    }

    pub fn depth_rect(&self, target: u32, x: u32, y: u32, width: u32, height: u32) -> Result<Vec<f32>, GpuError> {
        let last = self.check(target, "read_depth_rect")?;
        if !last.has_depth {
            return Err(GpuError::new(format!(
                "read_depth_rect: target {target}'s last ID render had no depth copy (use render_with_ids_depth)"
            )));
        }
        let extent = last.extent;
        check_roi("read_depth_rect", extent, x, y, width, height)?;
        if width == 0 || height == 0 {
            return Ok(Vec::new());
        }
        let w = extent.width as usize;
        let all = self.depth_values(extent);
        let mut out = Vec::with_capacity(width as usize * height as usize);
        for row_y in y..y + height {
            let start = row_y as usize * w + x as usize;
            out.extend_from_slice(&all[start..start + width as usize]);
        }
        Ok(out)
    }

    pub fn image_rect(&self, target: u32, rect: [u32; 4]) -> Result<IdImage, GpuError> {
        let extent = self.check(target, "read_ids_rect")?.extent;
        let (w, h) = (extent.width, extent.height);
        let (x0, y0) = (rect[0].min(w), rect[1].min(h));
        let (x1, y1) = (rect[2].clamp(x0, w), rect[3].clamp(y0, h));
        let all = self.opaque_ids(extent);
        let mut ids = Vec::with_capacity(((x1 - x0) * (y1 - y0)) as usize);
        for y in y0..y1 {
            let row = (y * w) as usize;
            ids.extend_from_slice(&all[row + x0 as usize..row + x1 as usize]);
        }
        Ok(IdImage { width: x1 - x0, height: y1 - y0, ids })
    }

    pub fn image(&self, target: u32) -> Result<IdImage, GpuError> {
        let extent = self.check(target, "read_ids")?.extent;
        Ok(IdImage { width: extent.width, height: extent.height, ids: self.opaque_ids(extent).to_vec() })
    }

    pub fn counts(&self, target: u32, max_id: u32) -> Result<IdCounts, GpuError> {
        let last = self.check(target, "id_coverage")?;
        let covers = match (&last.cover, &self.cover_host) {
            (Some((last_seq, epoch)), Some(host)) => {
                let n = last.extent.width as usize * last.extent.height as usize;
                // SAFETY: coherent mapped memory of at least n u32s written by the finished render.
                let c = unsafe { std::slice::from_raw_parts(host.buffer.mapped as *const u32, n) };
                Some(Covers { covers: c, last_seq, epoch: *epoch })
            }
            _ => None,
        };
        let mut per_id = coverage_covered(self.opaque_ids(last.extent), last.extent.width, max_id, covers.as_ref());
        let rendered_max = last.max_id;
        if let (Some(host), true) = (&self.stats_host, last.blended_counted && rendered_max > 0) {
            let n = rendered_max.min(max_id) as usize;
            let len = rendered_max as usize * STATS_STRIDE;
            // SAFETY: coherent mapped memory holding at least rendered_max × STATS_STRIDE u32s.
            let stats = unsafe { std::slice::from_raw_parts(host.buffer.mapped as *const u32, len) };
            for (c, s) in per_id.iter_mut().zip(stats.as_chunks::<STATS_STRIDE>().0).take(n) {
                c.add_blended(s);
            }
        }
        if !last.blended_counted {
            for (c, &blended) in per_id.iter_mut().zip(last.has_blended.iter().chain(std::iter::repeat(&false))) {
                c.rasterized = None;
                c.counted = !blended;
            }
        }
        Ok(IdCounts { per_id, blended_counted: last.blended_counted })
    }

    pub fn destroy(&mut self, dev: &Device) {
        for g in [
            self.upload.take(),
            self.params_2d.take(),
            self.readback.take(),
            self.depth_readback.take(),
            self.stats.take(),
            self.stats_host.take(),
            self.seen.take(),
            self.cover_host.take(),
        ]
        .into_iter()
        .flatten()
        {
            dev.destroy_buffer(&g.buffer);
        }
        for a in [self.readback_ahead.take(), self.seen_ahead.take()].into_iter().flatten() {
            match a {
                Ahead::Pending(p) => dev.abandon_buffer(p),
                Ahead::Ready(g) => dev.destroy_buffer(&g.buffer),
            }
        }
    }

    pub fn prewarm(&mut self, dev: &Device, extent: VkExtent2D, blended: bool) -> Result<bool, GpuError> {
        let pixels = extent.width as u64 * extent.height as u64;
        let need = pixels * BYTES_PER_PIXEL;
        let want = need.max(self.readback.as_ref().map_or(1024, |g| g.size * 2));
        let readback = make_ahead(
            &self.readback,
            &mut self.readback_ahead,
            dev,
            need,
            want,
            VK_BUFFER_USAGE_TRANSFER_DST_BIT,
            Memory::Readback,
            "id readback",
        )?;
        let mut seen = true;
        if blended && dev.fragment_atomics && !self.blended_disabled {
            let bucket = bucket_for(extent_of(extent), self.bucket);
            let bytes = (bucket.0 as u64 * bucket.1 as u64).max(pixels) * SEEN_WORDS * 4;
            let usage = VK_BUFFER_USAGE_SHADER_DEVICE_ADDRESS_BIT
                | VK_BUFFER_USAGE_TRANSFER_SRC_BIT
                | VK_BUFFER_USAGE_TRANSFER_DST_BIT
                | VK_BUFFER_USAGE_STORAGE_BUFFER_BIT;
            seen = make_ahead(&self.seen, &mut self.seen_ahead, dev, bytes, bytes, usage, Memory::Shared, "id sets")?;
        }
        Ok(readback && seen)
    }
}

fn check_roi(what: &str, extent: VkExtent2D, x: u32, y: u32, width: u32, height: u32) -> Result<(), GpuError> {
    if x as u64 + width as u64 > extent.width as u64 || y as u64 + height as u64 > extent.height as u64 {
        return Err(GpuError::rejected(
            crate::ErrorReason::RegionOutside {
                x,
                y,
                width,
                height,
                texture_width: extent.width,
                texture_height: extent.height,
            },
            format!("{what}: region {width}x{height} at ({x}, {y}) leaves the {}x{} target", extent.width, extent.height),
        ));
    }
    Ok(())
}

fn clamp_rect(r: [u32; 4], extent: VkExtent2D) -> Option<VkClearRect> {
    let (x0, y0) = (r[0].min(extent.width), r[1].min(extent.height));
    let (x1, y1) = (r[0].saturating_add(r[2]).min(extent.width), r[1].saturating_add(r[3]).min(extent.height));
    (x1 > x0 && y1 > y0).then(|| VkClearRect {
        rect: VkRect2D {
            offset: VkOffset2D { x: x0 as i32, y: y0 as i32 },
            extent: VkExtent2D { width: x1 - x0, height: y1 - y0 },
        },
        base_array_layer: 0,
        layer_count: 1,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DrawItem, FrameDesc, Gpu, GpuOptions, Material, Validation, Vertex};

    fn cube() -> (Vec<Vertex>, Vec<u32>) {
        let mut v = Vec::new();
        let mut idx = Vec::new();
        for axis in 0..3 {
            for sign in [-0.5f32, 0.5] {
                let base = v.len() as u32;
                let (u, w) = ((axis + 1) % 3, (axis + 2) % 3);
                for (a, b) in [(-0.5f32, -0.5f32), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)] {
                    let mut p = [0.0; 3];
                    p[axis] = sign;
                    p[u] = a;
                    p[w] = b;
                    let mut n = [0.0; 3];
                    n[axis] = sign * 2.0;
                    v.push(Vertex::new(p, n));
                }
                if sign > 0.0 {
                    idx.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
                } else {
                    idx.extend([base, base + 2, base + 1, base, base + 3, base + 2]);
                }
            }
        }
        (v, idx)
    }

    fn back_quad() -> Vec<Vertex> {
        [[-0.5, -0.5, 0.0], [0.5, -0.5, 0.0], [0.5, 0.5, 0.0], [-0.5, 0.5, 0.0]]
            .map(|p| Vertex::new(p, [0.0, 0.0, -1.0]))
            .to_vec()
    }

    #[test]
    fn slot_epochs_clear_only_when_needed() {
        let last = |cleared| Last {
            target: 1,
            extent: VkExtent2D { width: 1, height: 1 },
            max_id: 0,
            blended_counted: true,
            has_blended: Vec::new(),
            has_depth: false,
            cleared,
            cover: None,
        };
        let mut r = IdResources { seen_dirty: true, ..Default::default() };
        assert!(r.next_epoch(), "new memory is cleared");
        r.pending = None;
        assert!(r.next_epoch(), "still to clear after a failed render");
        r.pending = Some(last(true));
        r.finished();
        assert_eq!(r.epoch, 1);
        for e in 2..=MAX_EPOCH {
            assert!(!r.next_epoch());
            r.pending = Some(last(false));
            r.finished();
            assert_eq!(r.epoch, e);
        }
        assert!(r.next_epoch(), "wrapping clears");
        assert_eq!(r.epoch, 1);
        assert_eq!(MAX_EPOCH, 4095);
    }

    fn trs(t: [f32; 3], s: [f32; 3]) -> [f32; 16] {
        [s[0], 0.0, 0.0, 0.0, 0.0, s[1], 0.0, 0.0, 0.0, 0.0, s[2], 0.0, t[0], t[1], t[2], 1.0]
    }

    fn glass(mesh: crate::MeshId, t: [f32; 3], s: [f32; 3]) -> DrawItem {
        DrawItem { material: Material::Glass, ..DrawItem::new(mesh, trs(t, s), [0.8, 0.9, 1.0, 0.2]) }
    }

    #[test]
    fn ids_count_visible_pixels_with_occlusion() {
        if !crate::is_available() {
            eprintln!("ids_count_visible_pixels_with_occlusion: SKIPPED — Vulkan is not available");
            return;
        }
        for a in crate::enumerate_adapters().unwrap() {
            let options = GpuOptions {
                validation: Validation::On,
                adapter: crate::AdapterPreference::Index(a.index),
                ..Default::default()
            };
            let mut gpu = match Gpu::new(&options) {
                Ok(g) => g,
                Err(e) => {
                    eprintln!("ids_count_visible_pixels_with_occlusion: SKIPPED on adapter {} — {e}", a.index);
                    continue;
                }
            };
            let (v, i) = cube();
            let mesh = gpu.upload_mesh(&v, &i).unwrap();
            let (w, h) = (320u32, 240u32);
            let target = gpu.create_target(w, h).unwrap();
            let f = 1.0 / 20f32.to_radians().tan();
            let aspect = w as f32 / h as f32;
            let vp = [f / aspect, 0.0, 0.0, 0.0, 0.0, -f, 0.0, 0.0, 0.0, 0.0, 0.0, -1.0, 0.0, 0.0, 0.05, 10.0];
            let project = |p: [f32; 3]| {
                let cw = 10.0 - p[2];
                (((f / aspect * p[0]) / cw + 1.0) * 0.5 * w as f32, ((-f * p[1]) / cw + 1.0) * 0.5 * h as f32)
            };
            let area = |a: [f32; 3], b: [f32; 3]| {
                let (p, q) = (project(a), project(b));
                (q.0 - p.0).abs() * (q.1 - p.1).abs()
            };
            let mut draws = vec![
                DrawItem::new(mesh, trs([0.0, 0.0, 0.0], [4.0, 3.0, 0.2]), [0.5, 0.5, 0.5, 1.0]),
                DrawItem::new(mesh, trs([0.0, 0.0, -3.0], [1.0, 1.0, 1.0]), [1.0, 0.0, 0.0, 1.0]),
                DrawItem::new(mesh, trs([2.0 * 12.5 / 9.9, 0.0, -3.0], [1.0, 1.0, 1.0]), [0.0, 1.0, 0.0, 1.0]),
                glass(mesh, [-1.0, 0.0, 2.0], [1.0, 1.0, 0.1]),
                glass(mesh, [-1.0, 0.0, 1.0], [0.5, 0.5, 0.1]),
                DrawItem::new(mesh, trs([-3.0, 2.2, 0.5], [0.6, 0.6, 0.6]), [1.0, 0.0, 0.0, 1.0]),
                DrawItem::new(mesh, trs([-3.0, 2.2, 0.5], [0.6, 0.6, 0.6]), [0.0, 0.0, 1.0, 1.0]),
                DrawItem::new(mesh, trs([3.5, 2.5, -500.0], [0.001, 0.001, 0.001]), [1.0; 4]),
            ];
            for k in 0..20 {
                draws.push(DrawItem::new(
                    mesh,
                    trs([-3.8 + k as f32 * 0.4, -2.2, 0.0], [0.25, 0.25, 0.25]),
                    [1.0, 0.7, 0.0, 1.0],
                ));
            }
            let ids: Vec<u32> = (1..=draws.len() as u32).collect();
            let frame = FrameDesc { view_proj: vp, draws: &draws, reverse_z: true, ..Default::default() };
            gpu.render(target, &frame).unwrap();
            let plain = gpu.read_rgba8(target).unwrap();
            assert!(gpu.read_ids(target).is_err(), "a plain render has no ID buffer");
            let wrong = gpu.render_with_ids(target, &frame, &[1, 2]).unwrap_err();
            assert!(matches!(wrong.reason, Some(crate::ErrorReason::DataLength { given: 2, expected: 28 })), "{wrong}");
            gpu.render_with_ids(target, &frame, &ids).unwrap();
            assert!(gpu.read_rgba8(target).unwrap() == plain, "adapter {}: the ID passes change the image", a.index);
            let img = gpu.read_ids(target).unwrap();
            assert_eq!((img.width, img.height, img.ids.len()), (w, h, (w * h) as usize));
            let counts = gpu.id_coverage(target, 28).unwrap();
            let c = &counts.per_id;
            let opaque = img.coverage(28);
            for (k, (all, op)) in c.iter().zip(&opaque).enumerate() {
                assert_eq!(all.opaque_pixels, op.opaque_pixels, "adapter {}: id {}", a.index, k + 1);
            }
            let atomics = counts.blended_counted;
            assert_eq!(c[1].pixels, 0, "adapter {}: the cube behind the wall shows {:?}", a.index, c[1]);
            if atomics {
                assert_eq!(c[1].rasterized, Some(true));
            }
            let side = 1.0 / (12.5 * 20f32.to_radians().tan()) * 0.5 * h as f32;
            let ratio = c[2].pixels as f32 / (side * side);
            assert!((0.4..0.6).contains(&ratio), "adapter {}: half hidden shows {ratio} of its area", a.index);
            let wall = c[0];
            let (x0, y0) = project([-2.0, 1.5, 0.1]);
            let (x1, y1) = project([2.0, -1.5, 0.1]);
            for (got, want) in [(wall.min[0], x0), (wall.min[1], y0), (wall.max[0] + 1, x1), (wall.max[1] + 1, y1)] {
                assert!((got as f32 - want).abs() <= 1.0, "adapter {}: wall extent {got} vs projected {want}", a.index);
            }
            let wall_area = area([-2.0, 1.5, 0.1], [2.0, -1.5, 0.1]);
            assert!(
                (wall.pixels as f32 - wall_area).abs() / wall_area < 0.02,
                "adapter {}: wall {} px of {wall_area}",
                a.index,
                wall.pixels
            );
            if atomics {
                for (k, front_area) in [
                    (3, area([-1.5, 0.5, 2.05], [-0.5, -0.5, 2.05])),
                    (4, area([-1.25, 0.25, 1.05], [-0.75, -0.25, 1.05])),
                ] {
                    let r = c[k].blended_pixels as f32 / front_area;
                    assert!(
                        (0.95..1.05).contains(&r),
                        "adapter {}: glass {} counts {} px of {front_area}",
                        a.index,
                        k + 1,
                        c[k].blended_pixels
                    );
                }
                assert!(
                    c[7].rasterized == Some(false) && c[7].pixels == 0,
                    "adapter {}: the tiny cube: {:?}",
                    a.index,
                    c[7]
                );
            } else {
                assert_eq!(c[3].pixels + c[4].pixels, 0, "without atomics blended draws go uncounted");
            }
            let (red, blue) = (c[5], c[6]);
            let fight = area([-3.3, 2.5, 0.8], [-2.7, 1.9, 0.8]);
            assert!(
                (red.pixels + blue.pixels) as f32 >= 0.95 * fight,
                "adapter {}: {red:?} {blue:?} vs {fight}",
                a.index
            );
            for (pi, &id) in img.ids.iter().enumerate() {
                if id == 6 || id == 7 {
                    let px = &plain[pi * 4..pi * 4 + 3];
                    let shows_red = px[0] > px[2];
                    assert_eq!(shows_red, id == 6, "adapter {}: pixel {pi} id {id} colour {px:?}", a.index);
                }
            }
            for k in 0..20 {
                let cv = c[8 + k];
                let x = -3.8 + k as f32 * 0.4;
                let (mut bx0, mut by0, mut bx1, mut by1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
                for corner in 0..8 {
                    let s = |bit: usize| if corner & bit == 0 { -0.125 } else { 0.125 };
                    let (px, py) = project([x + s(1), -2.2 + s(2), s(4)]);
                    (bx0, by0, bx1, by1) = (bx0.min(px), by0.min(py), bx1.max(px), by1.max(py));
                }
                assert!(cv.pixels > 20, "adapter {}: cube {k}: {cv:?}", a.index);
                assert!(
                    (cv.min[0] as f32) >= bx0 - 1.0 && (cv.max[0] as f32) <= bx1 + 1.0,
                    "adapter {}: cube {k} x {cv:?} vs {bx0}..{bx1}",
                    a.index
                );
                assert!(
                    (cv.min[1] as f32) >= by0 - 1.0 && (cv.max[1] as f32) <= by1 + 1.0,
                    "adapter {}: cube {k} y {cv:?} vs {by0}..{by1}",
                    a.index
                );
            }
            if atomics {
                gpu.set_ids_count_blended(false);
                gpu.render_with_ids(target, &frame, &ids).unwrap();
                let off = gpu.id_coverage(target, 28).unwrap();
                assert!(!off.blended_counted);
                for (k, (o, on)) in off.per_id.iter().zip(c).enumerate() {
                    let blended = draws[k].material.blended();
                    assert_eq!(o.counted, !blended, "adapter {}: id {}", a.index, k + 1);
                    assert_eq!(
                        (o.opaque_pixels, o.blended_pixels, o.rasterized),
                        (on.opaque_pixels, 0, None),
                        "adapter {}: id {}",
                        a.index,
                        k + 1
                    );
                }
                gpu.set_ids_count_blended(true);
                gpu.render_with_ids(target, &frame, &ids).unwrap();
                assert_eq!(&gpu.id_coverage(target, 28).unwrap().per_id, c, "back on: the same counts");
            }
            if atomics {
                let back_quad = gpu.upload_mesh(&back_quad(), &[0, 1, 2, 0, 2, 3]).unwrap();
                let quads = [
                    DrawItem {
                        material: Material::BlobShadow,
                        ..DrawItem::new(back_quad, trs([-1.5, 0.0, 0.0], [2.0, 2.0, 1.0]), [0.0, 0.0, 0.0, 0.6])
                    },
                    glass(back_quad, [1.5, 0.0, 0.0], [2.0, 2.0, 1.0]),
                    DrawItem::new(mesh, trs([0.0, 0.0, -2.0], [8.0, 6.0, 0.2]), [0.4, 0.4, 0.4, 1.0]),
                ];
                let frame2 = FrameDesc { view_proj: vp, draws: &quads, reverse_z: true, ..Default::default() };
                gpu.render_with_ids(target, &frame2, &[1, 2, 3]).unwrap();
                let c2 = gpu.id_coverage(target, 3).unwrap().per_id;
                let quad_area = area([-1.0, 1.0, 0.0], [1.0, -1.0, 0.0]);
                for (k, what) in [(0, "blob shadow from below"), (1, "open glass from behind")] {
                    let r = c2[k].blended_pixels as f32 / quad_area;
                    assert!(
                        (0.95..1.05).contains(&r),
                        "adapter {}: {what}: {} px of {quad_area}",
                        a.index,
                        c2[k].blended_pixels
                    );
                    assert_eq!(c2[k].rasterized, Some(true));
                }
                let lamp = [
                    DrawItem {
                        material: Material::LavaLamp,
                        ..DrawItem::new(mesh, trs([0.0, 0.0, 10.0], [3.0, 3.0, 3.0]), [1.0, 0.3, 0.0, 1.0])
                    },
                    DrawItem::new(mesh, trs([0.0, 0.0, 0.0], [4.0, 3.0, 0.2]), [0.5, 0.5, 0.5, 1.0]),
                ];
                let frame3 = FrameDesc { view_proj: vp, draws: &lamp, reverse_z: true, ..Default::default() };
                gpu.render_with_ids(target, &frame3, &[1, 2]).unwrap();
                let c3 = gpu.id_coverage(target, 2).unwrap().per_id;
                assert_eq!(c3[0].blended_pixels, u64::from(w * h), "adapter {}: inside the lamp: {:?}", a.index, c3[0]);
                assert_eq!(c3[0].rasterized, Some(true));
                assert!(c3[1].opaque_pixels > 0, "the lamp hides nothing");
                let case = [
                    glass(mesh, [0.0, 0.0, 10.0], [3.0, 3.0, 3.0]),
                    DrawItem::new(mesh, trs([0.0, 0.0, 0.0], [4.0, 3.0, 0.2]), [0.5; 4]),
                ];
                let frame4 = FrameDesc { view_proj: vp, draws: &case, reverse_z: true, ..Default::default() };
                gpu.render_with_ids(target, &frame4, &[1, 2]).unwrap();
                let c4 = gpu.id_coverage(target, 2).unwrap().per_id;
                assert_eq!(c4[0].blended_pixels, u64::from(w * h), "adapter {}: inside a glass box: {:?}", a.index, c4[0]);
                gpu.destroy_mesh(back_quad);
            }
            let other = gpu.create_target(64, 64).unwrap();
            gpu.render_with_ids(other, &frame, &ids).unwrap();
            assert!(gpu.id_coverage(target, 28).is_err(), "the shared readback now holds the other target's ids");
            gpu.destroy_target(other);
            gpu.destroy_target(target);
            gpu.destroy_mesh(mesh);
            let errors: Vec<_> =
                gpu.take_validation_messages().into_iter().filter(|m| m.severity >= crate::Severity::Warning).collect();
            assert!(errors.is_empty(), "adapter {}: {errors:#?}", a.index);
        }
    }

    #[test]
    fn occluder_rects_clamp_to_the_capture() {
        let e = VkExtent2D { width: 100, height: 50 };
        let r = |x, y, w, h| VkRect2D { offset: VkOffset2D { x, y }, extent: VkExtent2D { width: w, height: h } };
        let mut res = IdResources::default();
        res.set_occluders(
            &[[10, 10, 20, 5], [90, 40, 30, 30], [100, 0, 5, 5], [5, 5, 0, 9], [u32::MAX, 1, u32::MAX, 1]],
            e,
        );
        let kept: Vec<_> = res.occluders().iter().map(|c| (c.rect, c.base_array_layer, c.layer_count)).collect();
        assert_eq!(kept, [(r(10, 10, 20, 5), 0, 1), (r(90, 40, 10, 10), 0, 1)], "clamped; empty and off-image ones dropped");
    }

    #[test]
    fn occluders_hide_what_is_under_them() {
        if !crate::is_available() {
            eprintln!("occluders_hide_what_is_under_them: SKIPPED — Vulkan is not available");
            return;
        }
        for a in crate::enumerate_adapters().unwrap() {
            let options = GpuOptions {
                validation: Validation::On,
                adapter: crate::AdapterPreference::Index(a.index),
                ..Default::default()
            };
            let mut gpu = match Gpu::new(&options) {
                Ok(g) => g,
                Err(e) => {
                    eprintln!("occluders_hide_what_is_under_them: SKIPPED on adapter {} — {e}", a.index);
                    continue;
                }
            };
            let (v, i) = cube();
            let mesh = gpu.upload_mesh(&v, &i).unwrap();
            let (w, h) = (320u32, 240u32);
            let target = gpu.create_target(w, h).unwrap();
            let f = 1.0 / 20f32.to_radians().tan();
            let vp = [f / (w as f32 / h as f32), 0.0, 0.0, 0.0, 0.0, -f, 0.0, 0.0, 0.0, 0.0, 0.0, -1.0, 0.0, 0.0, 0.05, 10.0];
            let draws = [
                DrawItem::new(mesh, trs([0.0, 0.0, 0.0], [4.0, 3.0, 0.2]), [0.5, 0.5, 0.5, 1.0]),
                glass(mesh, [-1.0, 0.0, 2.0], [1.0, 1.0, 0.1]),
                DrawItem::new(mesh, trs([1.2, 0.0, 1.0], [0.8, 0.8, 0.8]), [0.0, 1.0, 0.0, 1.0]),
            ];
            let frame = FrameDesc { view_proj: vp, draws: &draws, reverse_z: true, ..Default::default() };
            gpu.render_with_ids(target, &frame, &[1, 2, 3]).unwrap();
            let plain = gpu.read_rgba8(target).unwrap();
            let before_img = gpu.read_ids(target).unwrap();
            let before = gpu.id_coverage(target, 3).unwrap();
            gpu.render_with_ids_occluded(target, &frame, &[1, 2, 3], &[]).unwrap();
            assert_eq!(gpu.id_coverage(target, 3).unwrap(), before, "adapter {}: no occluders, the same counts", a.index);
            let (glass_c, cube_c) = (before.per_id[1], before.per_id[2]);
            assert!(cube_c.pixels > 100, "adapter {}: the cube shows: {cube_c:?}", a.index);
            let glass_box = if before.blended_counted {
                [
                    glass_c.min[0] - 2,
                    glass_c.min[1] - 2,
                    glass_c.max[0] - glass_c.min[0] + 5,
                    glass_c.max[1] - glass_c.min[1] + 5,
                ]
            } else {
                [60, 60, 80, 120]
            };
            let mid = (cube_c.min[0] + cube_c.max[0]) / 2;
            let half = [cube_c.min[0], 0, mid - cube_c.min[0], h];
            let corner = [w - 10, h - 10, 40, 40];
            let rects = [glass_box, half, corner];
            gpu.render_with_ids_occluded(target, &frame, &[1, 2, 3], &rects).unwrap();
            assert!(gpu.read_rgba8(target).unwrap() == plain, "adapter {}: occluders change the image", a.index);
            let img = gpu.read_ids(target).unwrap();
            let after = gpu.id_coverage(target, 3).unwrap();
            let inside = |p: usize| {
                let (x, y) = ((p as u32) % w, (p as u32) / w);
                rects.iter().any(|r| x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3])
            };
            for (p, (&now, &was)) in img.ids.iter().zip(&before_img.ids).enumerate() {
                assert_eq!(now, if inside(p) { 0 } else { was }, "adapter {}: pixel {p}", a.index);
            }
            let wall_left = before_img.ids.iter().enumerate().filter(|&(p, &id)| id == 1 && !inside(p)).count() as u64;
            assert_eq!(
                after.per_id[0].opaque_pixels, wall_left,
                "adapter {}: the wall keeps its uncovered pixels",
                a.index
            );
            let c = after.per_id[2];
            assert!(
                c.pixels > 0 && c.pixels < cube_c.pixels * 2 / 3,
                "adapter {}: half the cube: {c:?} of {cube_c:?}",
                a.index
            );
            assert_eq!(c.min[0], mid, "adapter {}: its box starts right of the panel", a.index);
            let g = after.per_id[1];
            if after.blended_counted {
                assert_eq!((g.pixels, g.rasterized), (0, Some(true)), "adapter {}: the covered pane: {g:?}", a.index);
                assert_eq!(c.rasterized, Some(true));
            } else {
                assert!(!g.counted);
            }
            let many = vec![[0, 0, 1, 1]; crate::MAX_ID_OCCLUDERS + 1];
            let e = gpu.render_with_ids_occluded(target, &frame, &[1, 2, 3], &many).unwrap_err();
            assert_eq!(e.limit.map(|l| l.what), Some(crate::Limit::IdOccluders), "{e}");
            gpu.destroy_target(target);
            gpu.destroy_mesh(mesh);
            let errors: Vec<_> =
                gpu.take_validation_messages().into_iter().filter(|m| m.severity >= crate::Severity::Warning).collect();
            assert!(errors.is_empty(), "adapter {}: {errors:#?}", a.index);
        }
    }
}
