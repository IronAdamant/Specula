//! Vulkan frame upload, mesh buffers, and command-buffer recording for every frame pass.

use super::descriptors::Descriptors;
use super::device::{Buffer, Device};
use super::graph_vk::{TransientPool, VkFrameGraph};
use super::idbuffer_vk::{self, IdFrame};
use super::overlay_vk::{record_overlay, OverlayDraw, Textures};
use super::pipelines::FramePipelines;
use super::timing::PassTimer;
use super::vk::*;
use super::vk_extent_of;
use crate::batch::Bounds;
use crate::effects::{DecalPush, EffectsPlan, ParticlePush};
use crate::format::Extent2D;
use crate::frame_plan::{
    batch_has_hair_fringe, bone_units, flash_sizes, material_id, prepare_frame, srgb_to_linear_rgba, terrain_units,
    ColourRecord, DrawRecord, FrameData, FramePass, FrameRes, FrameScratch, Hook, MeshLookup, MeshMeta, PushConstants,
    ScenePart, SurfaceVertex, UploadSizing, INITIAL_RECORDS, PUSH_BYTES, RECORDS_OFFSET, RECORD_SIZE,
};
use crate::graph::Res;
use crate::overlay::{overlay_units, OverlayRecord};
use crate::post::{
    bloom_level_size, grading_data, grading_steps, hdr_clear, PostMode, PostPush, TonemapPush, NO_TEXTURE,
};
use crate::shadow::{depth_bias, ShadowPlan};
use crate::sprite::{BatchKind, ItemRecord, Plan2d, SpritePush, View2d, QUAD_MESH};
use crate::ssao::{orthographic_depth_scale, projection_scale};
use crate::{
    DrawStats, Environment, FrameDesc, GpuError, Material, MemoryKind, MeshId, SkinVertex, MAX_SSAO_SAMPLES,
    PASS_SCENE, PASS_SPRITES,
};
use std::collections::HashMap;
use std::ffi::c_void;
use std::mem::size_of;
use std::ptr;

pub const PUSH_STAGES: VkFlags = VK_SHADER_STAGE_VERTEX_BIT | VK_SHADER_STAGE_FRAGMENT_BIT;

const _: () = assert!(size_of::<SkinVertex>() == 8 && size_of::<SurfaceVertex>() == 16);

fn with_device_local_fallback<T>(mut create: impl FnMut(VkFlags) -> Result<T, GpuError>) -> Result<T, GpuError> {
    create(VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT).or_else(|_| create(0))
}

/// A frame's upload buffer: [`FrameData`] at offset 0, [`DrawRecord`]s at [`RECORDS_OFFSET`].
pub struct FrameUpload {
    buffer: Buffer,
    address: u64,
    sizing: UploadSizing,
}

impl FrameUpload {
    pub fn new(dev: &Device) -> Result<FrameUpload, GpuError> {
        let (buffer, address) = Self::create(dev, INITIAL_RECORDS)?;
        Ok(FrameUpload { buffer, address, sizing: UploadSizing::new(INITIAL_RECORDS) })
    }

    fn create(dev: &Device, capacity: u32) -> Result<(Buffer, u64), GpuError> {
        let buffer = with_device_local_fallback(|preferred| {
            dev.create_buffer(
                RECORDS_OFFSET + capacity as u64 * RECORD_SIZE,
                VK_BUFFER_USAGE_SHADER_DEVICE_ADDRESS_BIT,
                VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT,
                preferred,
                MemoryKind::PerFrame,
                "frame upload",
            )
        })?;
        let address = dev.buffer_address(&buffer);
        Ok((buffer, address))
    }

    pub fn reserve(&mut self, dev: &Device, records: usize) -> Result<(), GpuError> {
        let Some(capacity) = self.sizing.next(records)? else { return Ok(()) };
        let shrinking = capacity < self.sizing.capacity;
        let created = Self::create(dev, capacity).map(|b| (b, capacity)).or_else(|e| {
            let exact = records as u32;
            if shrinking {
                Err(e)
            } else if exact < capacity {
                Self::create(dev, exact).map(|b| (b, exact))
            } else {
                Err(e)
            }
        });
        match created {
            Ok(((buffer, address), capacity)) => {
                dev.destroy_buffer(&self.buffer);
                self.buffer = buffer;
                self.address = address;
                self.sizing.capacity = capacity;
                Ok(())
            }
            Err(_) if shrinking => Ok(()),
            Err(e) => Err(e),
        }
    }

    pub fn write(
        &self,
        data: &FrameData,
        records: &[DrawRecord],
        overlay: &[OverlayRecord],
        bones: &[[f32; 16]],
        items: &[ItemRecord],
    ) {
        let overlay_end = records.len() + overlay_units(overlay.len(), RECORD_SIZE as usize);
        let bones_end = overlay_end + bone_units(bones.len());
        let units = bones_end + items.len();
        assert!(units <= self.sizing.capacity as usize, "reserve() before write()");
        // SAFETY: `mapped` is coherent host memory of RECORDS_OFFSET + capacity * RECORD_SIZE
        // bytes that the GPU no longer reads; all copies stay in bounds and are plain `repr(C)`.
        unsafe {
            let base = self.buffer.mapped as *mut u8;
            ptr::copy_nonoverlapping(data as *const FrameData as *const u8, base, size_of::<FrameData>());
            ptr::copy_nonoverlapping(
                records.as_ptr() as *const u8,
                base.add(RECORDS_OFFSET as usize),
                std::mem::size_of_val(records),
            );
            ptr::copy_nonoverlapping(
                overlay.as_ptr() as *const u8,
                base.add(RECORDS_OFFSET as usize + std::mem::size_of_val(records)),
                std::mem::size_of_val(overlay),
            );
            ptr::copy_nonoverlapping(
                bones.as_ptr() as *const u8,
                base.add(RECORDS_OFFSET as usize + overlay_end * RECORD_SIZE as usize),
                std::mem::size_of_val(bones),
            );
            ptr::copy_nonoverlapping(
                items.as_ptr() as *const u8,
                base.add(RECORDS_OFFSET as usize + bones_end * RECORD_SIZE as usize),
                std::mem::size_of_val(items),
            );
        }
    }

    pub fn overlay_address(&self, records: usize) -> u64 {
        self.records_address() + (records * size_of::<DrawRecord>()) as u64
    }

    pub fn bones_address(&self, records: usize, overlay: usize) -> u64 {
        self.records_address() + ((records + overlay_units(overlay, RECORD_SIZE as usize)) as u64) * RECORD_SIZE
    }

    pub fn write_effects(&self, at: usize, plan: &EffectsPlan) {
        let (pu, mu, du) = plan.units(RECORD_SIZE as usize);
        assert!(at + pu + mu + du <= self.sizing.capacity as usize, "reserve() before write_effects()");
        let unit = RECORD_SIZE as usize;
        // SAFETY: coherent host memory within reserved capacity.
        unsafe {
            let base = (self.buffer.mapped as *mut u8).add(RECORDS_OFFSET as usize + at * unit);
            ptr::copy_nonoverlapping(
                plan.particles.as_ptr() as *const u8,
                base,
                std::mem::size_of_val(plan.particles.as_slice()),
            );
            ptr::copy_nonoverlapping(
                plan.materials.as_ptr() as *const u8,
                base.add(pu * unit),
                std::mem::size_of_val(plan.materials.as_slice()),
            );
            ptr::copy_nonoverlapping(
                plan.decals.as_ptr() as *const u8,
                base.add((pu + mu) * unit),
                std::mem::size_of_val(plan.decals.as_slice()),
            );
        }
    }

    pub fn unit_address(&self, at: usize) -> u64 {
        self.records_address() + at as u64 * RECORD_SIZE
    }

    pub fn write_units<T: Copy>(&self, at: usize, items: &[T]) {
        let bytes = std::mem::size_of_val(items);
        assert!(
            at * RECORD_SIZE as usize + bytes <= self.sizing.capacity as usize * RECORD_SIZE as usize,
            "reserve() before write_units()"
        );
        // SAFETY: coherent host memory within reserved capacity.
        unsafe {
            let base = (self.buffer.mapped as *mut u8).add(RECORDS_OFFSET as usize + at * RECORD_SIZE as usize);
            ptr::copy_nonoverlapping(items.as_ptr() as *const u8, base, bytes);
        }
    }

    pub fn write_terrains(&self, at: usize, records: &[crate::terrain::TerrainRecord]) {
        let units = terrain_units(records.len());
        assert!(at + units <= self.sizing.capacity as usize, "reserve() before write_terrains()");
        // SAFETY: coherent host memory within reserved capacity.
        unsafe {
            let base = (self.buffer.mapped as *mut u8).add(RECORDS_OFFSET as usize + at * RECORD_SIZE as usize);
            ptr::copy_nonoverlapping(records.as_ptr() as *const u8, base, std::mem::size_of_val(records));
        }
    }

    pub fn terrains_address(&self, at: usize) -> u64 {
        self.records_address() + at as u64 * RECORD_SIZE
    }

    pub fn effects_addresses(&self, at: usize, plan: &EffectsPlan) -> (u64, u64, u64) {
        let (pu, mu, _) = plan.units(RECORD_SIZE as usize);
        let base = self.records_address() + at as u64 * RECORD_SIZE;
        (base, base + pu as u64 * RECORD_SIZE, base + (pu + mu) as u64 * RECORD_SIZE)
    }

    pub fn items_address(&self, records: usize, overlay: usize, bones: usize) -> u64 {
        self.records_address()
            + (records + overlay_units(overlay, RECORD_SIZE as usize) + bone_units(bones)) as u64 * RECORD_SIZE
    }

    pub fn frame_address(&self) -> u64 {
        self.address
    }

    pub fn records_address(&self) -> u64 {
        self.address + RECORDS_OFFSET
    }

    pub fn bytes(&self) -> u64 {
        self.buffer.bytes
    }

    pub fn destroy(&self, dev: &Device) {
        dev.destroy_buffer(&self.buffer);
    }
}

/// An uploaded Vulkan mesh in one device-local buffer.
pub struct Mesh {
    pub buffer: Buffer,
    pub base: u64,
    pub pooled: Option<(u32, u64, u64)>,
    pub index_offset: u64,
    pub index_count: u32,
    pub bounds: Bounds,
    pub skin_offset: Option<u64>,
    pub surface_offset: Option<u64>,
    pub joints: u32,
}

impl MeshLookup for HashMap<u32, Mesh> {
    fn mesh_meta(&self, id: MeshId) -> Option<MeshMeta> {
        self.get(&id.0).map(|m| MeshMeta {
            bounds: m.bounds,
            index_count: m.index_count,
            joints: m.joints,
            has_skin: m.skin_offset.is_some(),
            has_uvs: m.surface_offset.is_some(),
            has_tangents: m.surface_offset.is_some(),
        })
    }
}

impl Mesh {
    /// Bind this mesh's index buffer and every vertex stream it has (bindings 0, 1, 2).
    ///
    /// # Safety
    /// `cmd` is recording and the buffer outlives the commands.
    pub unsafe fn bind(&self, dev: &Device, cmd: VkCommandBuffer) {
        let offset: VkDeviceSize = self.base;
        // SAFETY: caller guarantees `cmd` is recording and `self.buffer` outlives the commands.
        unsafe {
            (dev.fns.cmd_bind_vertex_buffers)(cmd, 0, 1, &self.buffer.handle, &offset);
            if let Some(o) = self.skin_offset {
                (dev.fns.cmd_bind_vertex_buffers)(cmd, 1, 1, &self.buffer.handle, &o);
            }
            if let Some(o) = self.surface_offset {
                (dev.fns.cmd_bind_vertex_buffers)(cmd, 2, 1, &self.buffer.handle, &o);
            }
            (dev.fns.cmd_bind_index_buffer)(cmd, self.buffer.handle, self.index_offset, VK_INDEX_TYPE_UINT32);
        }
    }
}

/// Run the backend-neutral frame planner and upload the packed records into `upload`.
pub fn prepare_vulkan_frame(
    dev: &Device,
    meshes: &HashMap<u32, Mesh>,
    textures: &Textures,
    frame: &FrameDesc,
    extent: Extent2D,
    upload: &mut FrameUpload,
    scratch: &mut FrameScratch,
) -> Result<(), GpuError> {
    let mut prepared = prepare_frame(meshes, textures, frame, extent, scratch);
    upload.reserve(dev, prepared.total_units)?;
    prepared.data.gi_draws = if prepared.gi_units > 0 { upload.unit_address(prepared.gi_at) } else { 0 };
    if prepared.gi_units == 0 {
        prepared.data.gi_params[3] = 0.0;
    }
    upload.write(&prepared.data, &scratch.records, &scratch.overlay, frame.bones, &scratch.two_d.records);
    upload.write_effects(prepared.before_effects, &scratch.effects);
    upload.write_units(prepared.gi_at, &scratch.gi_words);
    upload.write_terrains(prepared.terrains_at, &scratch.terrains);
    Ok(())
}

/// Everything recording a Vulkan frame needs besides the command buffer, its graph and the timer.
pub struct FrameContext<'a> {
    pub dev: &'a Device,
    pub pipelines: FramePipelines,
    pub descriptors: &'a Descriptors,
    pub meshes: &'a HashMap<u32, Mesh>,
    pub frame: &'a FrameDesc<'a>,
    pub scratch: &'a FrameScratch,
    pub upload: &'a FrameUpload,
    pub textures: &'a Textures,
    pub ids: Option<IdFrame>,
    pub id_occluders: &'a [VkClearRect],
    pub recorded: Option<&'a std::cell::RefCell<ColourRecord>>,
}

/// Compile (if changed) and resolve a declared frame graph, and point descriptor binding 0 at the
/// frame's shadow map.
pub fn prepare_graph(
    dev: &Device,
    descriptors: &mut Descriptors,
    pool: &mut TransientPool,
    g: &mut VkFrameGraph<FramePass>,
    res: &FrameRes,
) -> Result<(), GpuError> {
    g.prepare(dev, descriptors, pool)?;
    if let Some(map) = res.shadow {
        let view = g.image(map).array_view;
        if descriptors.shadow_view != view {
            if descriptors.shadow_view != VK_NULL_HANDLE {
                let _z = specula_core::profile::zone("gpu.shadow_rebind_wait");
                dev.wait_idle();
            }
            descriptors.write_shadow(dev, view);
        }
    }
    Ok(())
}

struct Timing<'t> {
    timer: Option<&'t mut PassTimer>,
    name: Option<&'static str>,
    pass: Option<usize>,
}

impl Timing<'_> {
    fn enter(&mut self, dev: &Device, cmd: VkCommandBuffer, name: &'static str) {
        if self.name == Some(name) {
            return;
        }
        self.end(dev, cmd);
        self.name = Some(name);
        self.pass = self.timer.as_mut().and_then(|t| t.begin_pass(dev, cmd, name));
    }

    fn end(&mut self, dev: &Device, cmd: VkCommandBuffer) {
        if let Some(t) = self.timer.as_mut() {
            t.end_pass(dev, cmd, self.pass.take());
        }
        self.name = None;
        self.pass = None;
    }
}

/// Record a whole frame: every pass of `g` in order, each after the barriers the graph computed
/// for it, then the graph's final transitions.
pub fn record_frame(
    ctx: &FrameContext,
    cmd: VkCommandBuffer,
    g: &mut VkFrameGraph<FramePass>,
    res: &FrameRes,
    timer: Option<&mut PassTimer>,
) -> DrawStats {
    let dev = ctx.dev;
    let mut timing = Timing { timer, name: None, pass: None };
    let mut shadow_stats = DrawStats::default();
    let mut stats = DrawStats::default();
    ctx.descriptors.bind(dev, cmd, ctx.pipelines.layout);
    let env = &ctx.frame.environment;
    let overlay = OverlayDraw {
        pipeline: ctx.pipelines.overlay,
        layout: ctx.pipelines.layout,
        frame: ctx.upload.frame_address(),
        quads: ctx.upload.overlay_address(ctx.scratch.records.len()),
        count: ctx.scratch.overlay.len() as u32,
    };
    let two_d = &ctx.scratch.two_d;
    let items = ctx.upload.items_address(ctx.scratch.records.len(), ctx.scratch.overlay.len(), ctx.frame.bones.len());
    let draw_2d = Draw2dContext {
        layout: ctx.pipelines.layout,
        cutout: ctx.pipelines.sprite_cutout,
        blended: ctx.pipelines.sprite_blended,
        shape: ctx.pipelines.shape,
        glyph: ctx.pipelines.glyph,
        meshes: ctx.meshes,
        push: two_d.push(ctx.upload.frame_address(), items),
        reverse_z: ctx.frame.reverse_z,
        recorded: ctx.recorded,
    };
    let mut stats_2d = DrawStats::default();
    let mut stats_fx = DrawStats::default();
    let mut stats_water = DrawStats::default();
    let fx_plan = &ctx.scratch.effects;
    let (particles, materials, decals) = ctx.upload.effects_addresses(ctx.scratch.effects_at, fx_plan);
    let effects = EffectsDraw {
        layout: ctx.pipelines.layout,
        particle: ctx.pipelines.particle,
        decal_lit: ctx.pipelines.decal_lit,
        decal_multiply: ctx.pipelines.decal_multiply,
        plan: fx_plan,
        frame: ctx.upload.frame_address(),
        particles,
        materials,
        decals,
        depth: if res.split || res.particles { g.image(res.depth).slot } else { crate::graph::NO_SLOT },
        reverse_z: ctx.frame.reverse_z,
        view: crate::sprite::view_2d(&ctx.frame.view_proj, ctx.frame.reverse_z),
    };
    let overlay_flat = OverlayDraw { pipeline: ctx.pipelines.overlay_flat, ..overlay };
    for p in 0..g.pass_count() {
        if g.is_inline(p) {
            continue;
        }
        let tag = g.tag(p);
        timing.enter(dev, cmd, tag.timing());
        g.barriers(dev, cmd, p);
        let g = &*g;
        let with_overlay = overlay.count > 0 && joined_by(g, p, FramePass::Overlay);
        let overlay =
            if matches!(tag, FramePass::Particles | FramePass::Decals | FramePass::Water) { &overlay_flat } else { &overlay };
        let mut hook = |cmd: VkCommandBuffer, at: Hook| -> bool {
            match at {
                Hook::TwoD => {
                    if two_d.batches.is_empty() {
                        return false;
                    }
                    timing.enter(dev, cmd, PASS_SPRITES);
                    record_2d(dev, cmd, &draw_2d, two_d, &mut stats_2d);
                    timing.enter(dev, cmd, PASS_SCENE);
                    true
                }
                Hook::End => {
                    if with_overlay {
                        timing.end(dev, cmd);
                        record_overlay(dev, cmd, overlay, timing.timer.as_deref_mut());
                    }
                    with_overlay
                }
            }
        };
        match tag {
            FramePass::Shadow => {
                if let Some(map) = res.shadow {
                    let mut push = draw_2d.push;
                    let quad = ctx.meshes.get(&QUAD_MESH);
                    let casters =
                        quad.filter(|_| two_d.casters > 0 && ctx.pipelines.sprite_shadow != VK_NULL_HANDLE).map(|q| {
                            push.items += two_d.drawn as u64 * size_of::<ItemRecord>() as u64;
                            SpriteCasters {
                                pipeline: ctx.pipelines.sprite_shadow,
                                quad: (q.buffer.handle, q.index_offset),
                                push,
                                count: two_d.casters,
                            }
                        });
                    record_shadow_pass(
                        dev,
                        cmd,
                        ctx.pipelines.shadow,
                        ctx.pipelines.layout,
                        ctx.meshes,
                        g,
                        p,
                        map,
                        &ctx.scratch.shadow,
                        ctx.scratch.shadow_first_record(),
                        ctx.upload,
                        ctx.upload.bones_address(ctx.scratch.records.len(), ctx.scratch.overlay.len()),
                        env.shadow.bias,
                        casters,
                        (ctx.pipelines.terrain_shadow, ctx.upload.terrains_address(ctx.scratch.terrains_at)),
                        &mut shadow_stats,
                    );
                }
            }
            FramePass::Scene => {
                let clear = srgb_to_linear_rgba(ctx.frame.clear_color);
                let clear = if res.post_hdr {
                    let c = hdr_clear(clear, env.tonemap);
                    [c[0], c[1], c[2], 0.0]
                } else {
                    clear
                };
                let part = if res.split { ScenePart::Opaque } else { ScenePart::All };
                stats = record_scene(ctx, cmd, g, p, res, clear, part, &mut hook);
            }
            FramePass::SceneBlend => {
                let more = record_scene(ctx, cmd, g, p, res, [0.0; 4], ScenePart::Blended, &mut hook);
                stats.draw_calls += more.draw_calls;
                stats.instances += more.instances;
                stats.triangles += more.triangles;
                stats.pipeline_binds += more.pipeline_binds;
            }
            FramePass::Water => {
                let color = g.color_attachment(p, res.scene, [0.0; 4]);
                let depth_slot = g.image(res.depth).slot;
                let mut end = |cmd: VkCommandBuffer| {
                    hook(cmd, Hook::End);
                };
                record_water(ctx, cmd, &color, vk_extent_of(res.extent), depth_slot, &mut stats_water, &mut end);
            }
            FramePass::Decals | FramePass::Particles => {
                let color = g.color_attachment(p, res.scene, [0.0; 4]);
                let mut end = |cmd: VkCommandBuffer| {
                    hook(cmd, Hook::End);
                };
                let ext = vk_extent_of(res.extent);
                if tag == FramePass::Decals {
                    record_decals(dev, cmd, &effects, &color, ext, &mut stats_fx, &mut end);
                } else {
                    record_particles(dev, cmd, &effects, &color, ext, &mut stats_fx, &mut end);
                }
            }
            FramePass::Ssao | FramePass::SsaoBlur(_) => record_ssao_pass(ctx, cmd, g, p, res),
            FramePass::Sprites | FramePass::Overlay => {}
            FramePass::IdBuffer | FramePass::IdCopy | FramePass::IdResolve => {
                if let Some(ids) = &ctx.ids {
                    idbuffer_vk::record(ctx, cmd, g, p, tag, ids);
                }
            }
            FramePass::FlashState | FramePass::FlashCells | FramePass::FlashCopy => record_flash(ctx, cmd, g, p, res, tag),
            _ => record_post_pass(
                dev,
                cmd,
                g,
                p,
                res,
                &ctx.pipelines,
                env,
                ctx.textures,
                ctx.upload.frame_address(),
                &mut |cmd| {
                    hook(cmd, Hook::End);
                },
            ),
        }
    }
    timing.end(dev, cmd);
    g.finish(dev, cmd);
    stats.overlay_quads = overlay.count;
    stats.shadow_cascades = shadow_stats.shadow_cascades;
    stats.shadow_draw_calls = shadow_stats.shadow_draw_calls;
    stats.shadow_instances = shadow_stats.shadow_instances;
    stats.shadow_triangles = shadow_stats.shadow_triangles;
    stats.sprites = two_d.sprites;
    stats.tile_chunks = two_d.tile_chunks;
    stats.shapes = two_d.shapes;
    stats.culled_2d = two_d.culled;
    stats.shadow_sprites = if stats.shadow_cascades > 0 { two_d.casters } else { 0 };
    stats.draw_calls_2d = stats_2d.draw_calls_2d;
    stats.triangles_2d = stats_2d.triangles_2d;
    stats.pipeline_binds += stats_2d.pipeline_binds + stats_fx.pipeline_binds;
    stats.particles = stats_fx.particles;
    stats.particle_draw_calls = stats_fx.particle_draw_calls;
    stats.decals = stats_fx.decals;
    stats.decal_draw_calls = stats_fx.decal_draw_calls;
    stats.water_draws = stats_water.water_draws;
    stats.pipeline_binds += stats_water.pipeline_binds;
    stats.draw_calls += stats_water.draw_calls;
    stats
}

fn joined_by(g: &VkFrameGraph<FramePass>, p: usize, tag: FramePass) -> bool {
    g.joined(p).any(|q| g.tag(q) == tag)
}

#[allow(clippy::too_many_arguments)]
fn record_scene(
    ctx: &FrameContext,
    cmd: VkCommandBuffer,
    g: &VkFrameGraph<FramePass>,
    p: usize,
    res: &FrameRes,
    clear: [f32; 4],
    part: ScenePart,
    hook: &mut dyn FnMut(VkCommandBuffer, Hook) -> bool,
) -> DrawStats {
    let (dev, pipelines, frame, upload) = (ctx.dev, &ctx.pipelines, ctx.frame, ctx.upload);
    let plan = &ctx.scratch.plan;
    let color_attachment = g.color_attachment(p, res.scene, clear);
    let depth_attachment = g.depth_attachment(p, res.depth, if frame.reverse_z { 0.0 } else { 1.0 }, None);
    let extent = vk_extent_of(res.extent);
    let area = VkRect2D { offset: VkOffset2D { x: 0, y: 0 }, extent };
    let rendering = VkRenderingInfo {
        s_type: ST_RENDERING_INFO,
        p_next: ptr::null(),
        flags: 0,
        render_area: area,
        layer_count: 1,
        view_mask: 0,
        color_attachment_count: 1,
        p_color_attachments: &color_attachment,
        p_depth_attachment: &depth_attachment,
        p_stencil_attachment: ptr::null(),
    };
    let viewport = VkViewport {
        x: 0.0,
        y: 0.0,
        width: extent.width as f32,
        height: extent.height as f32,
        min_depth: 0.0,
        max_depth: 1.0,
    };
    let mut stats = DrawStats {
        submitted: frame.draws.len() as u32,
        culled: plan.culled,
        unbatched_draw_calls: plan.entries.len() as u32,
        ..Default::default()
    };
    // SAFETY: `cmd` is recording; all referenced structs outlive each call; pipelines and layout
    // match; meshes are live; `upload` holds the frame data and draw records in bounds.
    unsafe {
        (dev.fns.cmd_begin_rendering)(cmd, &rendering);
        (dev.fns.cmd_set_viewport)(cmd, 0, 1, &viewport);
        (dev.fns.cmd_set_scissor)(cmd, 0, 1, &area);
        (dev.fns.cmd_set_depth_compare_op)(cmd, if frame.reverse_z { VK_COMPARE_OP_GREATER } else { VK_COMPARE_OP_LESS });
        ctx.descriptors.bind(dev, cmd, pipelines.layout);
        let mut bound = VK_NULL_HANDLE;
        let mut bound_mesh = None;
        let mut sky_pending = pipelines.sky != VK_NULL_HANDLE && part != ScenePart::Blended;
        let mut hair_fringe_pending = part != ScenePart::Opaque;
        let mut two_d_pending = part != ScenePart::Opaque;
        let mesh_compare = if frame.reverse_z { VK_COMPARE_OP_GREATER } else { VK_COMPARE_OP_LESS };
        let bones = upload.bones_address(ctx.scratch.records.len(), ctx.scratch.overlay.len());
        let terrains = upload.terrains_address(ctx.scratch.terrains_at);
        let draw_sky = |cmd: VkCommandBuffer| {
            (dev.fns.cmd_bind_pipeline)(cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, pipelines.sky);
            let push = PostPush {
                frame: upload.frame_address(),
                src: 0,
                src2: 0,
                texel: [0.0; 2],
                mode: frame.reverse_z as u32,
                pad: 0,
                params: [0.0; 4],
            };
            (dev.fns.cmd_push_constants)(
                cmd,
                pipelines.layout,
                PUSH_STAGES,
                0,
                size_of::<PostPush>() as u32,
                &push as *const PostPush as *const c_void,
            );
            (dev.fns.cmd_draw)(cmd, 3, 1, 0, 0);
        };
        let draw_hair_fringe = |cmd: VkCommandBuffer,
                                bound: &mut VkPipeline,
                                bound_mesh: &mut Option<MeshId>,
                                stats: &mut DrawStats| {
            for batch in &plan.batches {
                if !batch_has_hair_fringe(frame, plan, batch) {
                    continue;
                }
                let Some(mesh) = ctx.meshes.get(&batch.mesh.0) else { continue };
                if mesh.surface_offset.is_none() {
                    continue;
                }
                let skinned = batch.skinned && mesh.skin_offset.is_some();
                let pipeline = pipelines.hair_blended[skinned as usize];
                if pipeline == VK_NULL_HANDLE {
                    continue;
                }
                if let Some(rc) = ctx.recorded {
                    let records = &plan.entries[batch.first as usize..(batch.first + batch.count) as usize];
                    let rc = rc.borrow();
                    if !rc.skip.is_empty() && records.iter().any(|(d, _)| rc.skip.contains(d)) {
                        continue;
                    }
                }
                if pipeline != *bound {
                    (dev.fns.cmd_bind_pipeline)(cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, pipeline);
                    *bound = pipeline;
                    stats.pipeline_binds += 1;
                }
                let pc = PushConstants {
                    frame: upload.frame_address(),
                    draws: upload.records_address(),
                    material: material_id(batch.material),
                    pass: 1,
                    bones,
                };
                (dev.fns.cmd_push_constants)(
                    cmd,
                    pipelines.layout,
                    PUSH_STAGES,
                    0,
                    size_of::<PushConstants>() as u32,
                    &pc as *const PushConstants as *const c_void,
                );
                if *bound_mesh != Some(batch.mesh) {
                    mesh.bind(dev, cmd);
                    *bound_mesh = Some(batch.mesh);
                }
                (dev.fns.cmd_draw_indexed)(cmd, mesh.index_count, batch.count, 0, 0, batch.first);
                stats.draw_calls += 1;
                stats.instances += batch.count;
                stats.triangles += (mesh.index_count / 3) as u64 * batch.count as u64;
            }
        };
        if part == ScenePart::Blended {
            hair_fringe_pending = false;
            draw_hair_fringe(cmd, &mut bound, &mut bound_mesh, &mut stats);
            two_d_pending = false;
            if hook(cmd, Hook::TwoD) {
                (dev.fns.cmd_set_depth_compare_op)(cmd, mesh_compare);
                bound = VK_NULL_HANDLE;
                bound_mesh = None;
            }
        }
        for batch in &plan.batches {
            if part == ScenePart::Blended && !batch.material.blended() {
                continue;
            }
            if sky_pending && batch.material.blended() {
                draw_sky(cmd);
                (dev.fns.cmd_set_depth_compare_op)(cmd, mesh_compare);
                sky_pending = false;
                bound = pipelines.sky;
                stats.pipeline_binds += 1;
            }
            if part == ScenePart::Opaque && batch.material.blended() {
                break;
            }
            if hair_fringe_pending && batch.material.blended() {
                hair_fringe_pending = false;
                draw_hair_fringe(cmd, &mut bound, &mut bound_mesh, &mut stats);
            }
            if two_d_pending && batch.material.blended() {
                two_d_pending = false;
                if hook(cmd, Hook::TwoD) {
                    (dev.fns.cmd_set_depth_compare_op)(cmd, mesh_compare);
                    bound = VK_NULL_HANDLE;
                    bound_mesh = None;
                }
            }
            if batch.material == Material::Water {
                continue;
            }
            let Some(mesh) = ctx.meshes.get(&batch.mesh.0) else { continue };
            let skinned = batch.skinned && mesh.skin_offset.is_some();
            let textured = batch.textured && mesh.surface_offset.is_some();
            let terrain = batch.material == Material::Terrain;
            let pipeline = if terrain {
                pipelines.terrain
            } else if batch.material == Material::Hair {
                pipelines.hair[skinned as usize | (textured as usize) << 1]
            } else if batch.material.blended() {
                let cp = pipelines.custom_blended[skinned as usize | (textured as usize) << 1];
                if cp != VK_NULL_HANDLE { cp } else { pipelines.blended[skinned as usize] }
            } else {
                pipelines.opaque[skinned as usize | (textured as usize) << 1]
            };
            if pipeline == VK_NULL_HANDLE {
                continue;
            }
            if let Some(rc) = ctx.recorded {
                let records = &plan.entries[batch.first as usize..(batch.first + batch.count) as usize];
                let mut rc = rc.borrow_mut();
                if !rc.skip.is_empty() && records.iter().any(|(d, _)| rc.skip.contains(d)) {
                    continue;
                }
                rc.draws.extend(records.iter().map(|(d, _)| *d as u32));
            }
            if pipeline != bound {
                (dev.fns.cmd_bind_pipeline)(cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, pipeline);
                bound = pipeline;
                stats.pipeline_binds += 1;
            }
            let pc = PushConstants {
                frame: upload.frame_address(),
                draws: upload.records_address(),
                material: material_id(batch.material),
                pass: batch.pass,
                bones: if terrain { terrains } else { bones },
            };
            (dev.fns.cmd_push_constants)(
                cmd,
                pipelines.layout,
                PUSH_STAGES,
                0,
                size_of::<PushConstants>() as u32,
                &pc as *const PushConstants as *const c_void,
            );
            if bound_mesh != Some(batch.mesh) {
                mesh.bind(dev, cmd);
                bound_mesh = Some(batch.mesh);
            }
            (dev.fns.cmd_draw_indexed)(cmd, mesh.index_count, batch.count, 0, 0, batch.first);
            stats.draw_calls += 1;
            stats.instances += batch.count;
            stats.triangles += (mesh.index_count / 3) as u64 * batch.count as u64;
            if terrain {
                stats.terrain_patches += batch.count;
                stats.terrain_triangles += (mesh.index_count / 3) as u64 * batch.count as u64;
            }
        }
        if sky_pending {
            draw_sky(cmd);
            (dev.fns.cmd_set_depth_compare_op)(cmd, mesh_compare);
            bound = pipelines.sky;
            stats.pipeline_binds += 1;
        }
        if hair_fringe_pending {
            draw_hair_fringe(cmd, &mut bound, &mut bound_mesh, &mut stats);
        }
        if two_d_pending {
            hook(cmd, Hook::TwoD);
        }
    }
    hook(cmd, Hook::End);
    // SAFETY: ends the rendering instance begun above.
    unsafe { (dev.fns.cmd_end_rendering)(cmd) };
    stats
}

// ---------------------------------------------------------------------------------------------
// Moved per-pass Vulkan recorders (fullscreen, post, flash, shadow, ssao, 2D, effects, water)
// ---------------------------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn fullscreen<P>(
    dev: &Device,
    cmd: VkCommandBuffer,
    pipeline: VkPipeline,
    layout: VkPipelineLayout,
    color: &VkRenderingAttachmentInfo,
    extent: VkExtent2D,
    push: &P,
    extra: &mut dyn FnMut(VkCommandBuffer),
) {
    const { assert!(size_of::<P>() <= PUSH_BYTES as usize, "push constants beyond the guaranteed 128 bytes") };
    let area = VkRect2D { offset: VkOffset2D { x: 0, y: 0 }, extent };
    let rendering = VkRenderingInfo {
        s_type: ST_RENDERING_INFO,
        p_next: ptr::null(),
        flags: 0,
        render_area: area,
        layer_count: 1,
        view_mask: 0,
        color_attachment_count: 1,
        p_color_attachments: color,
        p_depth_attachment: ptr::null(),
        p_stencil_attachment: ptr::null(),
    };
    let viewport = VkViewport {
        x: 0.0,
        y: 0.0,
        width: extent.width as f32,
        height: extent.height as f32,
        min_depth: 0.0,
        max_depth: 1.0,
    };
    // SAFETY: `cmd` is recording outside a rendering instance; pipeline matches color attachment.
    unsafe {
        (dev.fns.cmd_begin_rendering)(cmd, &rendering);
        (dev.fns.cmd_bind_pipeline)(cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, pipeline);
        (dev.fns.cmd_set_viewport)(cmd, 0, 1, &viewport);
        (dev.fns.cmd_set_scissor)(cmd, 0, 1, &area);
        (dev.fns.cmd_push_constants)(cmd, layout, PUSH_STAGES, 0, size_of::<P>() as u32, push as *const P as *const c_void);
        (dev.fns.cmd_draw)(cmd, 3, 1, 0, 0);
    }
    extra(cmd);
    // SAFETY: ends the rendering instance begun above.
    unsafe { (dev.fns.cmd_end_rendering)(cmd) };
}

#[allow(clippy::too_many_arguments)]
fn record_post_pass(
    dev: &Device,
    cmd: VkCommandBuffer,
    g: &VkFrameGraph<FramePass>,
    p: usize,
    res: &FrameRes,
    pipelines: &FramePipelines,
    env: &Environment,
    textures: &Textures,
    frame_address: u64,
    extra: &mut dyn FnMut(VkCommandBuffer),
) {
    let layout = pipelines.layout;
    let push = |src: u32, src2: u32, size: Extent2D, mode: u32, params: [f32; 4]| PostPush {
        frame: frame_address,
        src,
        src2,
        texel: [1.0 / size.width as f32, 1.0 / size.height as f32],
        mode,
        pad: 0,
        params,
    };
    let extent = res.extent;
    let n = res.bloom_levels as usize;
    let slot = |r| g.image(r).slot;
    let b = &env.bloom;
    let none = &mut |_: VkCommandBuffer| {};
    match g.tag(p) {
        FramePass::BloomDown(i) => {
            let i = i as usize;
            let (threshold, knee) = (b.threshold.max(0.0), b.knee.max(0.0));
            let (src, size, first) = if i == 0 {
                (slot(res.hdr), extent, 1)
            } else {
                (slot(res.levels[i - 1]), bloom_level_size(extent, i as u32 - 1), 0)
            };
            let pc = push(src, NO_TEXTURE, size, first, [threshold, knee, 0.0, 0.0]);
            let out = g.color_attachment(p, res.levels[i], [0.0; 4]);
            fullscreen(dev, cmd, pipelines.bloom_down, layout, &out, vk_extent_of(bloom_level_size(extent, i as u32)), &pc, none);
        }
        FramePass::BloomUp(i) => {
            let i = i as usize;
            let smaller = if i == n - 1 { res.levels[i] } else { res.blurs[i] };
            let pc = push(slot(smaller), slot(res.levels[i - 1]), bloom_level_size(extent, i as u32), 0, [1.0, 0.0, 0.0, 0.0]);
            let out = g.color_attachment(p, res.blurs[i - 1], [0.0; 4]);
            fullscreen(
                dev,
                cmd,
                pipelines.bloom_up,
                layout,
                &out,
                vk_extent_of(bloom_level_size(extent, i as u32 - 1)),
                &pc,
                none,
            );
        }
        FramePass::Tonemap => {
            let (src2, bloom_intensity) = if n > 0 {
                let blur = if n > 1 { res.blurs[0] } else { res.levels[0] };
                (slot(blur), b.intensity.max(0.0) / n as f32)
            } else {
                (NO_TEXTURE, 0.0)
            };
            let mode = PostMode {
                bloom_levels: res.bloom_levels,
                fxaa: res.fxaa,
                grading: env.grading.active(),
                ssao: res.ssao.is_some(),
            };
            let (steps, lut) = grading_steps(env, textures, mode);
            let pc = TonemapPush {
                frame: frame_address,
                src: slot(res.hdr),
                src2,
                texel: [1.0 / extent.width as f32, 1.0 / extent.height as f32],
                steps,
                lut,
                ao: if res.ssao.is_some() { slot(res.ao) } else { NO_TEXTURE },
                bloom_intensity,
                pad: [0; 2],
                grade: {
                    let mut g = grading_data(&env.grading);
                    let aspect = extent.width as f32 / extent.height.max(1) as f32;
                    g[4][3] = 2.0 / (aspect * aspect + 1.0).sqrt();
                    g
                },
            };
            let target = if res.fxaa {
                res.ldr
            } else if res.custom_post {
                res.post_in
            } else {
                res.out
            };
            let out = g.color_attachment(p, target, [0.0; 4]);
            fullscreen(dev, cmd, pipelines.composite, layout, &out, vk_extent_of(extent), &pc, extra);
        }
        FramePass::Fxaa => {
            let pc = push(slot(res.ldr), NO_TEXTURE, extent, 0, [0.0; 4]);
            let target = if res.custom_post { res.post_in } else { res.out };
            let out = g.color_attachment(p, target, [0.0; 4]);
            fullscreen(dev, cmd, pipelines.fxaa, layout, &out, vk_extent_of(extent), &pc, extra);
        }
        FramePass::CustomPost => {
            let pc = push(slot(res.post_in), NO_TEXTURE, extent, 0, [0.0; 4]);
            let out = g.color_attachment(p, res.out, [0.0; 4]);
            fullscreen(dev, cmd, pipelines.custom_post, layout, &out, vk_extent_of(extent), &pc, extra);
        }
        other => debug_assert!(false, "not a post pass: {other:?}"),
    }
}

fn record_flash(
    ctx: &FrameContext,
    cmd: VkCommandBuffer,
    g: &VkFrameGraph<FramePass>,
    p: usize,
    res: &FrameRes,
    tag: FramePass,
) {
    let dev = ctx.dev;
    let layers = VkImageSubresourceLayers {
        aspect_mask: VK_IMAGE_ASPECT_COLOR_BIT,
        mip_level: 0,
        base_array_layer: 0,
        layer_count: 1,
    };
    let slot = |r| g.image(r).slot;
    let push = |src: Res, src2: u32| PostPush {
        frame: ctx.upload.frame_address(),
        src: slot(src),
        src2,
        texel: [0.0; 2],
        mode: 0,
        pad: 0,
        params: [res.extent.width as f32, res.extent.height as f32, if res.flash_reset { 1.0 } else { 0.0 }, 0.0],
    };
    let none = &mut |_: VkCommandBuffer| {};
    let (half, blocks) = flash_sizes(res.extent);
    let ext = |s: (u32, u32)| VkExtent2D { width: s.0, height: s.1 };
    match tag {
        FramePass::FlashState => {
            let out = g.color_attachment(p, res.flash_next, [0.0; 4]);
            let prev = if res.flash_reset { 0 } else { slot(res.flash_prev) };
            fullscreen(dev, cmd, ctx.pipelines.flash_state, ctx.pipelines.layout, &out, ext(half), &push(res.out, prev), none);
        }
        FramePass::FlashCells => {
            let out = g.color_attachment(p, res.flash_blocks, [0.0; 4]);
            fullscreen(
                dev,
                cmd,
                ctx.pipelines.flash_cells,
                ctx.pipelines.layout,
                &out,
                ext(blocks),
                &push(res.flash_next, 0),
                none,
            );
        }
        FramePass::FlashCopy => {
            let region = VkBufferImageCopy {
                buffer_offset: 0,
                buffer_row_length: 0,
                buffer_image_height: 0,
                image_subresource: layers,
                image_offset: VkOffset3D { x: 0, y: 0, z: 0 },
                image_extent: VkExtent3D { width: blocks.0, height: blocks.1, depth: 1 },
            };
            // SAFETY: recording; the blocks are in TRANSFER_SRC_OPTIMAL and readback holds blocks * 8 bytes.
            unsafe {
                (dev.fns.cmd_copy_image_to_buffer)(
                    cmd,
                    g.image(res.flash_blocks).image,
                    VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                    g.buffer(res.flash_readback),
                    1,
                    &region,
                )
            };
        }
        _ => {}
    }
}

fn record_ssao_pass(ctx: &FrameContext, cmd: VkCommandBuffer, g: &VkFrameGraph<FramePass>, p: usize, res: &FrameRes) {
    let Some(size) = res.ssao else { return };
    let s = &ctx.frame.environment.ssao;
    let ortho = orthographic_depth_scale(&ctx.frame.view_proj);
    let radius = if s.radius.is_finite() { s.radius.clamp(0.01, 100.0) } else { 0.75 };
    let none = &mut |_: VkCommandBuffer| {};
    let (pipeline, src, out, texel, mode, pad, params) = match g.tag(p) {
        FramePass::Ssao => {
            let intensity = if s.intensity.is_finite() { s.intensity.clamp(0.0, 10.0) } else { 1.0 };
            let samples = s.samples.clamp(1, MAX_SSAO_SAMPLES);
            let mode = samples | (ctx.frame.reverse_z as u32) << 8;
            let full = res.extent;
            let scale = projection_scale(&ctx.frame.view_proj, full.height);
            let k = full.width as f32 / size.width as f32;
            let texel = [1.0 / full.width as f32, 1.0 / full.height as f32];
            let pad = ortho.map_or(0, f32::to_bits);
            (ctx.pipelines.ssao, res.depth, res.ao_raw, texel, mode, pad, [radius, intensity, scale, k])
        }
        FramePass::SsaoBlur(axis) => {
            let (src, out) = if axis == 0 { (res.ao_raw, res.ao_across) } else { (res.ao_across, res.ao) };
            let tolerance = if ortho.is_some() { 0.25 * radius } else { 0.0 };
            let texel = [1.0 / size.width as f32, 1.0 / size.height as f32];
            (ctx.pipelines.ssao_blur, src, out, texel, axis as u32, 0, [tolerance, 0.0, 0.0, 0.0])
        }
        other => {
            debug_assert!(false, "not an SSAO pass: {other:?}");
            return;
        }
    };
    let push = PostPush { frame: ctx.upload.frame_address(), src: g.image(src).slot, src2: u32::MAX, texel, mode, pad, params };
    let color = g.color_attachment(p, out, [0.0; 4]);
    fullscreen(ctx.dev, cmd, pipeline, ctx.pipelines.layout, &color, vk_extent_of(size), &push, none);
}

#[derive(Clone, Copy)]
struct SpriteCasters {
    pipeline: VkPipeline,
    quad: (VkBuffer, VkDeviceSize),
    push: SpritePush,
    count: u32,
}

#[allow(clippy::too_many_arguments)]
fn record_shadow_pass(
    dev: &Device,
    cmd: VkCommandBuffer,
    pipeline: [VkPipeline; 5],
    layout: VkPipelineLayout,
    meshes: &HashMap<u32, Mesh>,
    g: &VkFrameGraph<FramePass>,
    p: usize,
    map: Res,
    plan: &ShadowPlan,
    first_record: u32,
    upload: &FrameUpload,
    bones: u64,
    bias: f32,
    sprites: Option<SpriteCasters>,
    terrain: (VkPipeline, u64),
    stats: &mut DrawStats,
) {
    let img = g.image(map);
    let size = img.width;
    let area = VkRect2D { offset: VkOffset2D { x: 0, y: 0 }, extent: VkExtent2D { width: size, height: size } };
    let viewport = VkViewport { x: 0.0, y: 0.0, width: size as f32, height: size as f32, min_depth: 0.0, max_depth: 1.0 };
    let (constant, slope) = depth_bias(bias);
    let count = plan.data.count.min(img.layers);
    stats.shadow_cascades = count;
    for k in 0..count {
        let depth = g.depth_attachment(p, map, 1.0, Some(k));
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
        // SAFETY: `cmd` is recording; pipelines are depth-only for SHADOW_FORMAT; meshes live; records in bounds.
        unsafe {
            (dev.fns.cmd_begin_rendering)(cmd, &rendering);
            (dev.fns.cmd_bind_pipeline)(cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, pipeline[0]);
            let mut bound_pipeline = pipeline[0];
            (dev.fns.cmd_set_viewport)(cmd, 0, 1, &viewport);
            (dev.fns.cmd_set_scissor)(cmd, 0, 1, &area);
            (dev.fns.cmd_set_depth_bias)(cmd, constant, 0.0, slope);
            let pc = PushConstants { frame: upload.frame_address(), draws: upload.records_address(), material: 0, pass: k, bones };
            (dev.fns.cmd_push_constants)(
                cmd,
                layout,
                PUSH_STAGES,
                0,
                size_of::<PushConstants>() as u32,
                &pc as *const PushConstants as *const c_void,
            );
            let mut bound = None;
            let mut pushed_terrain = false;
            for b in plan.batches.iter().filter(|b| b.cascade == k) {
                let Some(mesh) = meshes.get(&b.mesh.0) else { continue };
                let skinned = b.skinned && mesh.skin_offset.is_some();
                let masked = b.masked && mesh.surface_offset.is_some();
                let mut want = if b.terrain {
                    terrain.0
                } else if b.sway && !skinned && !masked && pipeline[4] != VK_NULL_HANDLE {
                    pipeline[4]
                } else {
                    pipeline[skinned as usize | (masked as usize) << 1]
                };
                if want == VK_NULL_HANDLE && !b.terrain {
                    want = pipeline[skinned as usize];
                }
                if want == VK_NULL_HANDLE {
                    continue;
                }
                if want != bound_pipeline {
                    (dev.fns.cmd_bind_pipeline)(cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, want);
                    bound_pipeline = want;
                }
                if b.terrain != pushed_terrain {
                    let pc = PushConstants { bones: if b.terrain { terrain.1 } else { bones }, ..pc };
                    (dev.fns.cmd_push_constants)(
                        cmd,
                        layout,
                        PUSH_STAGES,
                        0,
                        size_of::<PushConstants>() as u32,
                        &pc as *const PushConstants as *const c_void,
                    );
                    pushed_terrain = b.terrain;
                }
                if bound != Some(b.mesh) {
                    mesh.bind(dev, cmd);
                    bound = Some(b.mesh);
                }
                (dev.fns.cmd_draw_indexed)(cmd, mesh.index_count, b.count, 0, 0, first_record + b.first);
                stats.shadow_draw_calls += 1;
                stats.shadow_instances += b.count;
                stats.shadow_triangles += (mesh.index_count / 3) as u64 * b.count as u64;
            }
            if let Some(s) = sprites.filter(|s| s.count > 0) {
                (dev.fns.cmd_bind_pipeline)(cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, s.pipeline);
                let push = SpritePush { pass: k, ..s.push };
                (dev.fns.cmd_push_constants)(
                    cmd,
                    layout,
                    PUSH_STAGES,
                    0,
                    size_of::<SpritePush>() as u32,
                    &push as *const SpritePush as *const c_void,
                );
                (dev.fns.cmd_bind_index_buffer)(cmd, s.quad.0, s.quad.1, VK_INDEX_TYPE_UINT32);
                (dev.fns.cmd_draw_indexed)(cmd, 6, s.count, 0, 0, 0);
                stats.shadow_draw_calls += 1;
                stats.shadow_instances += s.count;
                stats.shadow_triangles += 2 * s.count as u64;
            }
            (dev.fns.cmd_end_rendering)(cmd);
        }
    }
}

#[derive(Clone, Copy)]
struct Draw2dContext<'a> {
    layout: VkPipelineLayout,
    cutout: VkPipeline,
    blended: VkPipeline,
    shape: VkPipeline,
    glyph: VkPipeline,
    meshes: &'a HashMap<u32, Mesh>,
    push: SpritePush,
    reverse_z: bool,
    recorded: Option<&'a std::cell::RefCell<ColourRecord>>,
}

fn record_2d(dev: &Device, cmd: VkCommandBuffer, ctx: &Draw2dContext, plan: &Plan2d, stats: &mut DrawStats) {
    if plan.batches.is_empty() {
        return;
    }
    let mut bound = VK_NULL_HANDLE;
    let mut bound_mesh = None;
    // SAFETY: `cmd` is recording inside the scene's rendering instance; pipelines and layout match.
    unsafe {
        let compare = if ctx.reverse_z { VK_COMPARE_OP_GREATER_OR_EQUAL } else { VK_COMPARE_OP_LESS_OR_EQUAL };
        for b in &plan.batches {
            let pipeline = match b.kind {
                BatchKind::Cutout => ctx.cutout,
                BatchKind::Blended => ctx.blended,
                BatchKind::Shape(_) => ctx.shape,
                BatchKind::Glyph => ctx.glyph,
            };
            if pipeline == VK_NULL_HANDLE {
                continue;
            }
            if pipeline != bound {
                (dev.fns.cmd_bind_pipeline)(cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, pipeline);
                if bound == VK_NULL_HANDLE {
                    (dev.fns.cmd_push_constants)(
                        cmd,
                        ctx.layout,
                        PUSH_STAGES,
                        0,
                        size_of::<SpritePush>() as u32,
                        &ctx.push as *const SpritePush as *const c_void,
                    );
                }
                (dev.fns.cmd_set_depth_compare_op)(cmd, compare);
                bound = pipeline;
                stats.pipeline_binds += 1;
            }
            match b.kind {
                BatchKind::Shape(mesh) => {
                    let Some(m) = ctx.meshes.get(&mesh.0) else { continue };
                    if bound_mesh != Some(mesh) {
                        let offset: VkDeviceSize = m.base;
                        (dev.fns.cmd_bind_vertex_buffers)(cmd, 0, 1, &m.buffer.handle, &offset);
                        (dev.fns.cmd_bind_index_buffer)(cmd, m.buffer.handle, m.index_offset, VK_INDEX_TYPE_UINT32);
                        bound_mesh = Some(mesh);
                    }
                    (dev.fns.cmd_draw_indexed)(cmd, m.index_count, b.count, 0, 0, b.first);
                    stats.triangles_2d += (m.index_count / 3) as u64 * b.count as u64;
                }
                _ => {
                    let Some(q) = ctx.meshes.get(&QUAD_MESH) else { continue };
                    if bound_mesh != Some(MeshId(QUAD_MESH)) {
                        (dev.fns.cmd_bind_index_buffer)(cmd, q.buffer.handle, q.index_offset, VK_INDEX_TYPE_UINT32);
                        bound_mesh = Some(MeshId(QUAD_MESH));
                    }
                    (dev.fns.cmd_draw_indexed)(cmd, 6, b.count, 0, 0, b.first);
                    stats.triangles_2d += 2 * b.count as u64;
                }
            }
            stats.draw_calls_2d += 1;
            if let Some(rc) = ctx.recorded {
                let order = plan.order.get(b.first as usize..(b.first + b.count) as usize).unwrap_or_default();
                rc.borrow_mut().draws_2d.extend_from_slice(order);
            }
        }
    }
}

struct EffectsDraw<'a> {
    layout: VkPipelineLayout,
    particle: VkPipeline,
    decal_lit: VkPipeline,
    decal_multiply: VkPipeline,
    plan: &'a EffectsPlan,
    frame: u64,
    particles: u64,
    materials: u64,
    decals: u64,
    depth: u32,
    reverse_z: bool,
    view: View2d,
}

fn begin_color_only(dev: &Device, cmd: VkCommandBuffer, color: &VkRenderingAttachmentInfo, extent: VkExtent2D) {
    let area = VkRect2D { offset: VkOffset2D { x: 0, y: 0 }, extent };
    let rendering = VkRenderingInfo {
        s_type: ST_RENDERING_INFO,
        p_next: ptr::null(),
        flags: 0,
        render_area: area,
        layer_count: 1,
        view_mask: 0,
        color_attachment_count: 1,
        p_color_attachments: color,
        p_depth_attachment: ptr::null(),
        p_stencil_attachment: ptr::null(),
    };
    let viewport = VkViewport {
        x: 0.0,
        y: 0.0,
        width: extent.width as f32,
        height: extent.height as f32,
        min_depth: 0.0,
        max_depth: 1.0,
    };
    // SAFETY: `cmd` is recording outside any rendering instance; `color` is in COLOR_ATTACHMENT_OPTIMAL.
    unsafe {
        (dev.fns.cmd_begin_rendering)(cmd, &rendering);
        (dev.fns.cmd_set_viewport)(cmd, 0, 1, &viewport);
        (dev.fns.cmd_set_scissor)(cmd, 0, 1, &area);
    }
}

fn push_struct<T>(dev: &Device, cmd: VkCommandBuffer, layout: VkPipelineLayout, value: &T) {
    // SAFETY: `cmd` is recording; layout reserves 128 bytes across both stages.
    unsafe { (dev.fns.cmd_push_constants)(cmd, layout, PUSH_STAGES, 0, size_of::<T>() as u32, value as *const T as *const c_void) };
}

fn record_particles(
    dev: &Device,
    cmd: VkCommandBuffer,
    d: &EffectsDraw,
    color: &VkRenderingAttachmentInfo,
    extent: VkExtent2D,
    stats: &mut DrawStats,
    end: &mut dyn FnMut(VkCommandBuffer),
) {
    begin_color_only(dev, cmd, color, extent);
    let count = d.plan.particles.len() as u32;
    if count > 0 && d.particle != VK_NULL_HANDLE {
        let v = &d.view;
        let w = |a: [f32; 3]| [a[0], a[1], a[2], 0.0];
        let pc = ParticlePush {
            frame: d.frame,
            particles: d.particles,
            materials: d.materials,
            depth: d.depth,
            mode: d.reverse_z as u32 | (v.ortho as u32) << 1,
            cam_pos: w(v.position),
            cam_right: w(v.right),
            cam_up: w(v.up),
            cam_forward: w(v.forward),
        };
        // SAFETY: recording inside the rendering instance begun above.
        unsafe { (dev.fns.cmd_bind_pipeline)(cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, d.particle) };
        push_struct(dev, cmd, d.layout, &pc);
        // SAFETY: as above.
        unsafe { (dev.fns.cmd_draw)(cmd, 6, count, 0, 0) };
        stats.particles = count;
        stats.particle_draw_calls = 1;
        stats.pipeline_binds += 1;
    }
    end(cmd);
    // SAFETY: ends the rendering instance begun above.
    unsafe { (dev.fns.cmd_end_rendering)(cmd) };
}

fn record_decals(
    dev: &Device,
    cmd: VkCommandBuffer,
    d: &EffectsDraw,
    color: &VkRenderingAttachmentInfo,
    extent: VkExtent2D,
    stats: &mut DrawStats,
    end: &mut dyn FnMut(VkCommandBuffer),
) {
    begin_color_only(dev, cmd, color, extent);
    let pc = DecalPush {
        frame: d.frame,
        decals: d.decals,
        depth: d.depth,
        mode: d.reverse_z as u32,
        pad: [0; 2],
        cam_pos: [d.view.position[0], d.view.position[1], d.view.position[2], 0.0],
    };
    let mut bound = VK_NULL_HANDLE;
    for &(multiply, first, count) in &d.plan.decal_batches {
        let pipeline = if multiply { d.decal_multiply } else { d.decal_lit };
        if pipeline == VK_NULL_HANDLE {
            continue;
        }
        if pipeline != bound {
            // SAFETY: recording inside the rendering instance begun above.
            unsafe { (dev.fns.cmd_bind_pipeline)(cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, pipeline) };
            push_struct(dev, cmd, d.layout, &pc);
            bound = pipeline;
            stats.pipeline_binds += 1;
        }
        // SAFETY: decal records `first .. first + count` are in the upload buffer.
        unsafe { (dev.fns.cmd_draw)(cmd, 36, count, 0, first) };
        stats.decal_draw_calls += 1;
        stats.decals += count;
    }
    end(cmd);
    // SAFETY: ends the rendering instance begun above.
    unsafe { (dev.fns.cmd_end_rendering)(cmd) };
}

fn record_water(
    ctx: &FrameContext,
    cmd: VkCommandBuffer,
    color: &VkRenderingAttachmentInfo,
    extent: VkExtent2D,
    depth_slot: u32,
    stats: &mut DrawStats,
    end: &mut dyn FnMut(VkCommandBuffer),
) {
    let dev = ctx.dev;
    begin_color_only(dev, cmd, color, extent);
    let pipeline = ctx.pipelines.water;
    // SAFETY: `cmd` is recording inside the rendering instance begun above; pipeline and meshes live.
    unsafe {
        if pipeline != VK_NULL_HANDLE {
            ctx.descriptors.bind(dev, cmd, ctx.pipelines.layout);
            (dev.fns.cmd_bind_pipeline)(cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, pipeline);
            stats.pipeline_binds += 1;
            let pc = PushConstants {
                frame: ctx.upload.frame_address(),
                draws: ctx.upload.records_address(),
                material: ctx.frame.reverse_z as u32,
                pass: depth_slot,
                bones: 0,
            };
            (dev.fns.cmd_push_constants)(
                cmd,
                ctx.pipelines.layout,
                PUSH_STAGES,
                0,
                size_of::<PushConstants>() as u32,
                &pc as *const PushConstants as *const c_void,
            );
            for batch in ctx.scratch.plan.batches.iter().filter(|b| b.material == Material::Water) {
                let Some(mesh) = ctx.meshes.get(&batch.mesh.0) else { continue };
                mesh.bind(dev, cmd);
                (dev.fns.cmd_draw_indexed)(cmd, mesh.index_count, batch.count, 0, 0, batch.first);
                stats.draw_calls += 1;
                stats.water_draws += batch.count;
            }
        }
    }
    end(cmd);
    // SAFETY: ends the rendering instance begun above.
    unsafe { (dev.fns.cmd_end_rendering)(cmd) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_local_falls_back_to_any_host_memory() {
        let mut tried = Vec::new();
        let r: Result<u32, GpuError> = with_device_local_fallback(|flags| {
            tried.push(flags);
            if flags == 0 {
                Ok(7)
            } else {
                Err(GpuError::vk("vkAllocateMemory", VK_ERROR_OUT_OF_DEVICE_MEMORY))
            }
        });
        assert_eq!((r.unwrap(), tried), (7, vec![VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT, 0]));
        let mut calls = 0;
        let ok: Result<u32, GpuError> = with_device_local_fallback(|_| {
            calls += 1;
            Ok(1)
        });
        assert_eq!((ok.unwrap(), calls), (1, 1), "no retry when the first try works");
    }
}
