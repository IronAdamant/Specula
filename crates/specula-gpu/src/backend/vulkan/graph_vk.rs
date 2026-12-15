//! Vulkan execution wrapper over the pure-CPU [`crate::graph::RenderGraph`]:
//! transient image pooling, per-frame handle bindings, `VkRenderingAttachmentInfo`, and
//! `vkCmdPipelineBarrier2` emission.

use super::descriptors::Descriptors;
use super::device::{Device, Image};
use super::vk::*;
use super::{vk_access_of, vk_format_of, vk_image_usage_of, vk_layout_of, vk_stages_of};
use crate::format::{ImageDesc, PixelFormat};
use crate::graph::{
    AttachmentLoadOp, AttachmentOps, BarrierSource, GraphInfo, PlannedBarrier, RenderGraph, Res, ResourceKind,
    MAX_LAYERS, NO_SLOT, SHARED_OWNER,
};
use crate::GpuError;
use std::fmt;
use std::ptr;

const VK_WHOLE_SIZE: u64 = u64::MAX;
const STALE_FRAMES: u64 = 600;

fn aspect_of(format: PixelFormat) -> VkFlags {
    if format.is_depth() {
        VK_IMAGE_ASPECT_DEPTH_BIT
    } else {
        VK_IMAGE_ASPECT_COLOR_BIT
    }
}

/// The Vulkan handles of an image bound in a frame graph.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BoundImage {
    pub image: VkImage,
    /// The whole image (`2D` for one layer).
    pub view: VkImageView,
    /// `2D_ARRAY` over every layer (transients with `array_view`).
    pub array_view: VkImageView,
    /// One `2D` view per layer, to render into.
    pub layer_views: [VkImageView; MAX_LAYERS],
    pub width: u32,
    pub height: u32,
    pub layers: u32,
    pub aspect: VkFlags,
    /// Slot in the bindless texture array ([`NO_SLOT`] if none).
    pub slot: u32,
}

#[derive(Clone, Copy, Debug, Default)]
struct Bound {
    image: BoundImage,
    buffer: VkBuffer,
    /// The transient's pool entry and its last use before this frame.
    entry: usize,
    prior: (VkFlags64, VkFlags64),
}

/// Vulkan binding and barrier-recording layer wrapping [`RenderGraph<T>`].
pub struct VkFrameGraph<T> {
    graph: RenderGraph<T>,
    bound: Vec<Bound>,
    image_barriers: Vec<VkImageMemoryBarrier2>,
    buffer_barriers: Vec<VkBufferMemoryBarrier2>,
    recorded: u32,
}

impl<T: Copy + PartialEq + fmt::Debug> VkFrameGraph<T> {
    pub fn new(owner: u32) -> VkFrameGraph<T> {
        VkFrameGraph {
            graph: RenderGraph::new(owner),
            bound: Vec::new(),
            image_barriers: Vec::new(),
            buffer_barriers: Vec::new(),
            recorded: 0,
        }
    }

    pub fn graph_mut(&mut self) -> &mut RenderGraph<T> {
        self.recorded = 0;
        &mut self.graph
    }

    /// Compile the declaration if it changed, then find or create every transient in `pool`.
    pub fn prepare(
        &mut self,
        dev: &Device,
        descriptors: &mut Descriptors,
        pool: &mut TransientPool,
    ) -> Result<(), GpuError> {
        self.recorded = 0;
        let owner_id = self.graph.owner();
        let plan = self.graph.compile()?;
        self.bound.clear();
        self.bound.resize(plan.resources().len(), Bound::default());
        for (i, r) in plan.resources().iter().enumerate() {
            let b = &mut self.bound[i];
            match r.kind {
                ResourceKind::Transient { desc, shared } => {
                    let owner = if shared { SHARED_OWNER } else { owner_id };
                    let usage = vk_image_usage_of(plan.image_usage(Res(i as u16)));
                    let e = pool.acquire(dev, descriptors, owner, r.name, desc, usage)?;
                    let entry = &pool.entries[e];
                    b.entry = e;
                    b.prior = entry.last;
                    b.image = entry.bound;
                }
                ResourceKind::Image { extent, format, .. } => {
                    b.image = BoundImage {
                        width: extent.width,
                        height: extent.height,
                        layers: 1,
                        aspect: aspect_of(format),
                        slot: NO_SLOT,
                        ..Default::default()
                    };
                }
                ResourceKind::Buffer { .. } => {}
            }
        }
        // Every transient was found or created: only now retire the images they replace.
        for (i, r) in plan.resources().iter().enumerate() {
            if let ResourceKind::Transient { .. } = r.kind {
                pool.commit(self.bound[i].entry);
            }
        }
        Ok(())
    }

    /// Make this declaration's transient images ahead of the frame that needs them, at most
    /// until `until` (at least one image a call).
    pub fn prewarm(
        &mut self,
        dev: &Device,
        descriptors: &mut Descriptors,
        pool: &mut TransientPool,
        until: std::time::Instant,
    ) -> Result<bool, GpuError> {
        let owner_id = self.graph.owner();
        let plan = self.graph.compile()?;
        let mut made = 0usize;
        for (i, r) in plan.resources().iter().enumerate() {
            let ResourceKind::Transient { desc, shared } = r.kind else { continue };
            let owner = if shared { SHARED_OWNER } else { owner_id };
            let usage = vk_image_usage_of(plan.image_usage(Res(i as u16)));
            if pool.find(owner, r.name, desc, usage).is_some() {
                continue;
            }
            if made > 0 && std::time::Instant::now() >= until {
                return Ok(false);
            }
            if pool.create(dev, descriptors, owner, r.name, desc, usage, true)?.is_none() {
                return Ok(false);
            }
            made += 1;
        }
        Ok(true)
    }

    /// Transients of this declaration the pool doesn't hold yet.
    pub fn missing_transients(&self, pool: &TransientPool) -> usize {
        if !self.graph.is_compiled_current() {
            return self
                .graph
                .declared_resources()
                .iter()
                .filter(|r| matches!(r.kind, ResourceKind::Transient { .. }))
                .count();
        }
        let Some(plan) = self.graph.compiled() else { return 0 };
        let owner_id = self.graph.owner();
        plan.resources()
            .iter()
            .enumerate()
            .filter(|(i, r)| match r.kind {
                ResourceKind::Transient { desc, shared } => {
                    let owner = if shared { SHARED_OWNER } else { owner_id };
                    let usage = vk_image_usage_of(plan.image_usage(Res(*i as u16)));
                    pool.find(owner, r.name, desc, usage).is_none()
                }
                _ => false,
            })
            .count()
    }

    pub fn bind_image(&mut self, res: Res, image: VkImage, view: VkImageView) {
        let b = &mut self.bound[res.0 as usize].image;
        b.image = image;
        b.view = view;
        b.layer_views[0] = view;
    }

    pub fn bind_image_slot(&mut self, res: Res, image: VkImage, view: VkImageView, slot: u32) {
        self.bind_image(res, image, view);
        self.bound[res.0 as usize].image.slot = slot;
    }

    pub fn bind_buffer(&mut self, res: Res, buffer: VkBuffer) {
        self.bound[res.0 as usize].buffer = buffer;
    }

    pub fn buffer(&self, res: Res) -> VkBuffer {
        self.bound[res.0 as usize].buffer
    }

    pub fn image(&self, res: Res) -> &BoundImage {
        &self.bound[res.0 as usize].image
    }

    pub fn pass_count(&self) -> usize {
        self.graph.pass_count()
    }

    pub fn tag(&self, pass: usize) -> T {
        self.graph.tag(pass)
    }

    pub fn is_inline(&self, pass: usize) -> bool {
        self.graph.is_inline(pass)
    }

    pub fn joined(&self, pass: usize) -> impl Iterator<Item = usize> + '_ {
        self.graph.joined(pass)
    }

    fn ops(&self, pass: usize, res: Res) -> AttachmentOps {
        self.graph
            .compiled()
            .map_or(AttachmentOps { load: AttachmentLoadOp::Load, store: true }, |c| c.attachment_ops(pass, res))
    }

    pub fn color_attachment(&self, pass: usize, res: Res, clear: [f32; 4]) -> VkRenderingAttachmentInfo {
        let ops = self.ops(pass, res);
        attachment(self.image(res).view, VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL, ops, VkClearValue { float32: clear })
    }

    pub fn depth_attachment(
        &self,
        pass: usize,
        res: Res,
        clear_depth: f32,
        layer: Option<u32>,
    ) -> VkRenderingAttachmentInfo {
        let ops = self.ops(pass, res);
        let img = self.image(res);
        let view = match layer {
            Some(l) => img.layer_views[(l as usize).min(MAX_LAYERS - 1)],
            None => img.view,
        };
        attachment(
            view,
            VK_IMAGE_LAYOUT_DEPTH_ATTACHMENT_OPTIMAL,
            ops,
            VkClearValue { float32: [clear_depth, 0.0, 0.0, 0.0] },
        )
    }

    /// Record the barriers `pass` needs (one `vkCmdPipelineBarrier2`, none if there are none).
    pub fn barriers(&mut self, dev: &Device, cmd: VkCommandBuffer, pass: usize) {
        let count = self.graph.compiled().map_or(0, |c| c.pass_barriers(pass).len());
        if count == 0 {
            return;
        }
        self.fill_barriers(|c| c.pass_barriers(pass));
        self.recorded += count as u32;
        dev.barrier(cmd, &self.buffer_barriers, &self.image_barriers);
    }

    /// Record the final transitions (present, readback).
    pub fn finish(&mut self, dev: &Device, cmd: VkCommandBuffer) {
        let count = self.graph.compiled().map_or(0, |c| c.final_barriers().len());
        if count == 0 {
            return;
        }
        self.fill_barriers(|c| c.final_barriers());
        self.recorded += count as u32;
        dev.barrier(cmd, &self.buffer_barriers, &self.image_barriers);
    }

    fn fill_barriers(&mut self, select: impl FnOnce(&crate::graph::CompiledGraph<T>) -> &[PlannedBarrier]) {
        self.image_barriers.clear();
        self.buffer_barriers.clear();
        let Some(plan) = self.graph.compiled() else { return };
        for b in select(plan) {
            let bound = &self.bound[b.res.0 as usize];
            let (src_stage, src_access) = match b.src {
                BarrierSource::Known { stages, access } => (vk_stages_of(stages), vk_access_of(access)),
                BarrierSource::Pool => bound.prior,
            };
            let dst_stage = vk_stages_of(b.dst_stages);
            let dst_access = vk_access_of(b.dst_access);
            if plan.resource(b.res).is_buffer() {
                self.buffer_barriers.push(VkBufferMemoryBarrier2 {
                    s_type: ST_BUFFER_MEMORY_BARRIER_2,
                    p_next: ptr::null(),
                    src_stage_mask: src_stage,
                    src_access_mask: src_access,
                    dst_stage_mask: dst_stage,
                    dst_access_mask: dst_access,
                    src_queue_family_index: VK_QUEUE_FAMILY_IGNORED,
                    dst_queue_family_index: VK_QUEUE_FAMILY_IGNORED,
                    buffer: bound.buffer,
                    offset: 0,
                    size: VK_WHOLE_SIZE,
                });
            } else {
                self.image_barriers.push(VkImageMemoryBarrier2 {
                    s_type: ST_IMAGE_MEMORY_BARRIER_2,
                    p_next: ptr::null(),
                    src_stage_mask: src_stage,
                    src_access_mask: src_access,
                    dst_stage_mask: dst_stage,
                    dst_access_mask: dst_access,
                    old_layout: vk_layout_of(b.old_layout),
                    new_layout: vk_layout_of(b.new_layout),
                    src_queue_family_index: VK_QUEUE_FAMILY_IGNORED,
                    dst_queue_family_index: VK_QUEUE_FAMILY_IGNORED,
                    image: bound.image.image,
                    subresource_range: super::device::full_range(bound.image.aspect),
                });
            }
        }
    }

    pub fn info(&self) -> &GraphInfo {
        self.graph.info()
    }

    pub fn frame_stats(&self) -> crate::GraphStats {
        self.graph.frame_stats(self.recorded)
    }
}

fn attachment(
    view: VkImageView,
    layout: VkImageLayout,
    ops: AttachmentOps,
    clear: VkClearValue,
) -> VkRenderingAttachmentInfo {
    let load_op = match ops.load {
        AttachmentLoadOp::Clear => VK_ATTACHMENT_LOAD_OP_CLEAR,
        AttachmentLoadOp::Load => VK_ATTACHMENT_LOAD_OP_LOAD,
        AttachmentLoadOp::DontCare => VK_ATTACHMENT_LOAD_OP_DONT_CARE,
    };
    let store_op = if ops.store { VK_ATTACHMENT_STORE_OP_STORE } else { VK_ATTACHMENT_STORE_OP_DONT_CARE };
    VkRenderingAttachmentInfo {
        s_type: ST_RENDERING_ATTACHMENT_INFO,
        p_next: ptr::null(),
        image_view: view,
        image_layout: layout,
        resolve_mode: VK_RESOLVE_MODE_NONE,
        resolve_image_view: VK_NULL_HANDLE,
        resolve_image_layout: VK_IMAGE_LAYOUT_UNDEFINED,
        load_op,
        store_op,
        clear_value: clear,
    }
}

// ---------------------------------------------------------------------------------------------
// Transient images
// ---------------------------------------------------------------------------------------------

struct Entry {
    owner: u32,
    name: &'static str,
    desc: ImageDesc,
    usage: VkFlags,
    image: Image,
    bound: BoundImage,
    last_used: u64,
    owner_frame: u64,
    last: (VkFlags64, VkFlags64),
    replaced: bool,
}

/// The Vulkan images every render graph owns, created on first use and reused across frames.
#[derive(Default)]
pub struct TransientPool {
    entries: Vec<Entry>,
    owners: Vec<(u32, u64)>,
    submissions: u64,
    /// Tests: fail the creation after this many more succeed.
    #[cfg(test)]
    pub fail_creates: Option<u32>,
}

impl TransientPool {
    fn owner_frames(&self, owner: u32) -> u64 {
        self.owners.iter().find(|o| o.0 == owner).map_or(0, |o| o.1)
    }

    fn acquire(
        &mut self,
        dev: &Device,
        descriptors: &mut Descriptors,
        owner: u32,
        name: &'static str,
        desc: ImageDesc,
        usage: VkFlags,
    ) -> Result<usize, GpuError> {
        match self.find(owner, name, desc, usage) {
            Some(i) => Ok(i),
            None => self
                .create(dev, descriptors, owner, name, desc, usage, false)?
                .ok_or_else(|| GpuError::new("internal: a frame's image was deferred")),
        }
    }

    fn find(&self, owner: u32, name: &'static str, desc: ImageDesc, usage: VkFlags) -> Option<usize> {
        let same_name = |e: &Entry| e.owner == owner && (ptr::eq(e.name, name) || e.name == name);
        self.entries.iter().position(|e| e.desc == desc && e.usage == usage && same_name(e))
    }

    #[allow(clippy::too_many_arguments)]
    fn create(
        &mut self,
        dev: &Device,
        descriptors: &mut Descriptors,
        owner: u32,
        name: &'static str,
        desc: ImageDesc,
        usage: VkFlags,
        defer: bool,
    ) -> Result<Option<usize>, GpuError> {
        #[cfg(test)]
        if self.fail_creates == Some(0) {
            return Err(GpuError::new("injected transient creation failure"));
        } else if let Some(n) = self.fail_creates.as_mut() {
            *n -= 1;
        }
        let _z = specula_core::profile::zone("gpu.make_image");
        let Some(entry) = create_entry(dev, descriptors, owner, name, desc, usage, defer)? else {
            return Ok(None);
        };
        self.entries.push(entry);
        Ok(Some(self.entries.len() - 1))
    }

    fn commit(&mut self, i: usize) {
        let (owner, name) = (self.entries[i].owner, self.entries[i].name);
        for (k, e) in self.entries.iter_mut().enumerate() {
            if e.owner == owner && (ptr::eq(e.name, name) || e.name == name) {
                e.replaced = k != i;
            }
        }
    }

    pub fn note_used<T: Copy + PartialEq + fmt::Debug>(&mut self, vk_graph: &VkFrameGraph<T>) -> u64 {
        self.submissions += 1;
        let frame_no = self.submissions;
        let owner_id = vk_graph.graph.owner();
        let owner_frame = match self.owners.iter_mut().find(|o| o.0 == owner_id) {
            Some(o) => {
                o.1 += 1;
                o.1
            }
            None => {
                self.owners.push((owner_id, 1));
                1
            }
        };
        if let Some(plan) = vk_graph.graph.compiled() {
            for (i, r) in plan.resources().iter().enumerate() {
                if let ResourceKind::Transient { .. } = r.kind {
                    let e = &mut self.entries[vk_graph.bound[i].entry];
                    e.last_used = frame_no;
                    e.owner_frame = owner_frame;
                    let (st, ac) = plan.last_sync(Res(i as u16));
                    e.last = (vk_stages_of(st), vk_access_of(ac));
                }
            }
        }
        frame_no
    }

    pub fn collect(&mut self, dev: &Device, descriptors: &mut Descriptors, completed: u64) {
        let mut i = 0;
        while i < self.entries.len() {
            let e = &self.entries[i];
            let stale = e.owner != SHARED_OWNER && self.owner_frames(e.owner).saturating_sub(e.owner_frame) >= STALE_FRAMES;
            if (e.replaced || stale) && e.last_used <= completed {
                let e = self.entries.swap_remove(i);
                destroy_entry(dev, descriptors, e);
            } else {
                i += 1;
            }
        }
    }

    pub fn release_owner(&mut self, dev: &Device, descriptors: &mut Descriptors, owner: u32) {
        let mut i = 0;
        while i < self.entries.len() {
            if self.entries[i].owner == owner {
                let e = self.entries.swap_remove(i);
                destroy_entry(dev, descriptors, e);
            } else {
                i += 1;
            }
        }
        self.owners.retain(|o| o.0 != owner);
    }

    #[cfg(test)]
    pub fn has_view(&self, view: VkImageView) -> bool {
        self.entries.iter().any(|e| e.bound.view == view || e.bound.array_view == view)
    }

    pub fn destroy(&mut self, dev: &Device, descriptors: &mut Descriptors) {
        for e in self.entries.drain(..) {
            destroy_entry(dev, descriptors, e);
        }
        self.owners.clear();
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.entries.len()
    }
}

fn create_entry(
    dev: &Device,
    descriptors: &mut Descriptors,
    owner: u32,
    name: &'static str,
    desc: ImageDesc,
    usage: VkFlags,
    defer: bool,
) -> Result<Option<Entry>, GpuError> {
    let vk_fmt = vk_format_of(desc.format);
    let aspect = aspect_of(desc.format);
    let bindless = desc.bindless && usage & VK_IMAGE_USAGE_SAMPLED_BIT != 0;
    let slot = if bindless { descriptors.alloc_slot()? } else { NO_SLOT };
    let viewable = VK_IMAGE_USAGE_SAMPLED_BIT
        | VK_IMAGE_USAGE_STORAGE_BIT
        | VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT
        | VK_IMAGE_USAGE_DEPTH_STENCIL_ATTACHMENT_BIT;
    let create_usage = if usage & viewable == 0 { usage | VK_IMAGE_USAGE_SAMPLED_BIT } else { usage };
    let made = if defer {
        dev.try_create_image_with(
            vk_fmt,
            desc.extent.width,
            desc.extent.height,
            1,
            desc.layers,
            create_usage,
            aspect,
            desc.memory,
            name,
        )
    } else {
        dev.create_image_with(
            vk_fmt,
            desc.extent.width,
            desc.extent.height,
            1,
            desc.layers,
            create_usage,
            aspect,
            desc.memory,
            name,
        )
        .map(Some)
    };
    let image = match made {
        Ok(Some(i)) => i,
        Ok(None) => {
            if slot != NO_SLOT {
                descriptors.free_slot(slot);
            }
            return Ok(None);
        }
        Err(e) => {
            if slot != NO_SLOT {
                descriptors.free_slot(slot);
            }
            return Err(e);
        }
    };
    let mut bound = BoundImage {
        image: image.handle,
        view: image.view,
        array_view: VK_NULL_HANDLE,
        layer_views: [VK_NULL_HANDLE; MAX_LAYERS],
        width: desc.extent.width,
        height: desc.extent.height,
        layers: desc.layers,
        aspect,
        slot,
    };
    let mut entry = Entry {
        owner,
        name,
        desc,
        usage,
        image,
        bound,
        last_used: 0,
        owner_frame: 0,
        last: (VK_PIPELINE_STAGE_2_NONE, VK_ACCESS_2_NONE),
        replaced: false,
    };
    let views = (|| {
        if desc.layers == 1 {
            bound.layer_views[0] = entry.image.view;
        } else {
            for l in 0..desc.layers {
                bound.layer_views[l as usize] =
                    dev.create_view_range(entry.image.handle, vk_fmt, aspect, VK_IMAGE_VIEW_TYPE_2D, (0, 1), (l, 1))?;
            }
        }
        if desc.array_view {
            bound.array_view = dev.create_view_range(
                entry.image.handle,
                vk_fmt,
                aspect,
                VK_IMAGE_VIEW_TYPE_2D_ARRAY,
                (0, 1),
                (0, desc.layers),
            )?;
        }
        Ok(())
    })();
    entry.bound = bound;
    if let Err(e) = views {
        destroy_entry(dev, descriptors, entry);
        return Err(e);
    }
    if slot != NO_SLOT {
        descriptors.write_texture(dev, slot, entry.image.view);
    }
    Ok(Some(entry))
}

fn destroy_entry(dev: &Device, descriptors: &mut Descriptors, e: Entry) {
    // SAFETY: views of this device's image, unused by pending work (callers check), destroyed once;
    // null handles are ignored.
    unsafe {
        if e.desc.layers > 1 {
            for &v in &e.bound.layer_views[..e.desc.layers as usize] {
                (dev.fns.destroy_image_view)(dev.handle, v, ptr::null());
            }
        }
        (dev.fns.destroy_image_view)(dev.handle, e.bound.array_view, ptr::null());
    }
    dev.destroy_image(&e.image);
    if e.bound.slot != NO_SLOT {
        descriptors.free_slot(e.bound.slot);
    }
    if e.bound.array_view != VK_NULL_HANDLE && descriptors.shadow_view == e.bound.array_view {
        descriptors.shadow_view = VK_NULL_HANDLE;
    }
}
