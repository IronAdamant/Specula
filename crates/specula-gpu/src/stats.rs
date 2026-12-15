//! Frame statistics: what the GPU layer did for a frame and what it holds, as plain data.
//!
//! Everything here is a number, a flag or an enum, so agents read budgets from data rather than
//! from log text. See [`crate::Gpu::last_frame_stats`].

/// Name of the main pass: depth clear plus every draw of the frame (and the sky).
pub const PASS_SCENE: &str = "scene";
/// The sun's shadow map: every cascade's depth-only draws.
pub const PASS_SHADOW: &str = "shadow";
/// Screen-space ambient occlusion: the occlusion from the scene's depth and its two blur passes.
pub const PASS_SSAO: &str = "ssao";
/// Bloom: bright-pass downsampling and the upsampling blur chain.
pub const PASS_BLOOM: &str = "post_bloom";
/// HDR → display: bloom added back, exposure already applied, ACES and dithering.
pub const PASS_TONEMAP: &str = "post_tonemap";
/// FXAA anti-aliasing.
pub const PASS_FXAA: &str = "post_fxaa";
/// Overlay quads. Drawn inside the last pass's rendering, so that pass's time includes it.
pub const PASS_OVERLAY: &str = "overlay";
/// Sight's ID buffer (captures that ask for it): ids of every drawn entity, and their copy to
/// host memory.
pub const PASS_ID_BUFFER: &str = "id_buffer";
/// Sprites, tile chunks and vector shapes, drawn inside the scene pass's rendering (between the
/// sky and the blended meshes); the scene's time excludes it.
pub const PASS_SPRITES: &str = "sprites";
/// Projected decals, between the opaque part of the scene and its blended part (frames with
/// decals only).
pub const PASS_DECALS: &str = "decals";
/// Particles, after the scene (frames with particles only).
pub const PASS_PARTICLES: &str = "particles";
/// Water surfaces, after the decals (frames with water only).
pub const PASS_WATER: &str = "water";
/// The flash watch: the final image's per-texel state and its 8x8 blocks, read back.
pub const PASS_FLASH: &str = "flash";
/// The flash watch's 8x8 blocks (from its state), and their copy to the host-readable buffer.
pub const PASS_FLASH_CELLS: &str = "flash_cells";
pub const PASS_FLASH_COPY: &str = "flash_copy";

/// Which entry point produced a frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FramePath {
    /// [`crate::Gpu::render`] into an offscreen target (synchronous).
    #[default]
    Offscreen,
    /// [`crate::Gpu::present`] to the window (up to two frames in flight).
    Window,
}

/// GPU time of one pass, from timestamp queries.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PassTiming {
    pub name: &'static str,
    pub gpu_ms: f64,
}

/// GPU timings of one completed frame.
#[derive(Clone, Debug, PartialEq)]
pub struct GpuTiming {
    /// The [`FrameStats::frame`] these timings belong to. For window frames this lags the frame
    /// being reported (results are read only once a frame's fence has signalled, never by
    /// stalling), so compare the two numbers.
    pub frame: u64,
    /// First pass start to last pass end.
    pub total_ms: f64,
    pub passes: Vec<PassTiming>,
}

/// CPU time spent on a frame, in milliseconds.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CpuTiming {
    /// Blocked on the GPU: waiting for a frame slot's fence and acquiring a swapchain image
    /// (vsync shows up here), or, offscreen, waiting for the synchronous render to finish.
    pub wait_ms: f64,
    /// Culling, batching, writing per-draw data and recording commands.
    pub record_ms: f64,
    /// Queue submit (plus present for window frames).
    pub submit_ms: f64,
}

/// What was drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DrawStats {
    /// Draw items in the [`crate::FrameDesc`].
    pub submitted: u32,
    /// Items skipped because their bounding sphere lies outside the view frustum.
    pub culled: u32,
    /// `vkCmdDrawIndexed` calls (instanced batches).
    pub draw_calls: u32,
    /// Instances across all draw calls. Glass counts twice (back faces, then front faces).
    pub instances: u32,
    /// Triangles across all draw calls.
    pub triangles: u64,
    /// Pipeline switches while recording.
    pub pipeline_binds: u32,
    /// Draw calls the pre-instancing renderer would have issued for the same visible items
    /// (one per item, two per glass item).
    pub unbatched_draw_calls: u32,
    /// Shadow cascades rendered (0 = shadows off or nothing visible to shadow).
    pub shadow_cascades: u32,
    /// Depth-only draw calls across all cascades.
    pub shadow_draw_calls: u32,
    /// Caster instances across all cascades (a caster spanning two cascades counts twice).
    pub shadow_instances: u32,
    /// Triangles drawn into the shadow map.
    pub shadow_triangles: u64,
    /// Overlay quads drawn (one instanced draw call, not counted in `draw_calls`).
    pub overlay_quads: u32,
    /// 2D items drawn ([`crate::FrameDesc::draws_2d`]): sprites, tile chunks, vector shapes.
    pub sprites: u32,
    pub tile_chunks: u32,
    pub shapes: u32,
    /// 2D items skipped by frustum culling.
    pub culled_2d: u32,
    /// Draw calls for the 2D items (instanced; not counted in `draw_calls`).
    pub draw_calls_2d: u32,
    /// Triangles of the 2D items (two per sprite or tile chunk).
    pub triangles_2d: u64,
    /// Sprites drawn into the shadow map (into every cascade).
    pub shadow_sprites: u32,
    /// Particles drawn ([`crate::Effects::particles`]) and their draw calls (one).
    pub particles: u32,
    pub particle_draw_calls: u32,
    /// Decals drawn and their draw calls (one per run of one mode).
    pub decals: u32,
    pub decal_draw_calls: u32,
    /// Terrain patches drawn by the camera (instances of the patch grids) and their triangles.
    pub terrain_patches: u32,
    pub terrain_triangles: u64,
    /// Water surfaces drawn (the `water` pass).
    pub water_draws: u32,
}

/// Why a pipeline cache blob given in [`crate::GpuOptions::pipeline_cache`] was not used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CacheRejection {
    /// Shorter than the 32-byte header.
    TooShort { len: usize },
    /// Not a version-one header, or its size field is inconsistent.
    BadHeader { header_size: u32, header_version: u32 },
    /// Made on another GPU vendor.
    OtherVendor { vendor_id: u32 },
    /// Made on another device of the same vendor.
    OtherDevice { device_id: u32 },
    /// Made by another driver build (`pipelineCacheUUID` differs).
    OtherDriver,
    /// The driver refused the data (`vkCreatePipelineCache` failed with it).
    Driver { vk_result: i32 },
}

/// What happened to the pipeline cache blob at start-up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PipelineCacheLoad {
    /// No blob was given; the cache started empty.
    #[default]
    NotProvided,
    /// The blob seeded the cache.
    Loaded { bytes: usize },
    /// The blob was ignored; the cache started empty.
    Rejected(CacheRejection),
}

/// Pipeline creation so far.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PipelineStats {
    /// Graphics pipelines created since start-up.
    pub created: u32,
    /// Pipelines created after [`crate::Gpu::mark_warm`]: each one is a hitch the player can see,
    /// so a non-zero value is a budget error (F3). Always 0 before `mark_warm`.
    pub created_after_warm: u32,
    /// `mark_warm` has been called.
    pub warm: bool,
    /// Total time spent in `vkCreateGraphicsPipelines` (on the engine thread).
    pub create_ms: f64,
    pub cache: PipelineCacheLoad,
    /// Pipelines created on a worker thread (skinned and textured variants asked for by the
    /// first upload with those streams): no frame waits for them, so they are not budget
    /// errors. Not counted in `created`.
    pub created_background: u32,
    /// Wall time of those background builds.
    pub background_ms: f64,
    /// A background build is running (draws needing it are skipped meanwhile).
    pub background_pending: bool,
    /// Pipelines a background build failed to create.
    pub background_failed: u32,
}

/// What a block of memory held by Specula's allocator is used for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MemoryKind {
    /// Vertex and index buffers.
    Meshes,
    /// Offscreen colour and depth images, and the window's depth image.
    RenderTargets,
    /// Host-readable copies of offscreen targets.
    Readback,
    /// Per-frame uploads: frame data and per-draw records.
    PerFrame,
    /// Transient upload buffers (freed right after use).
    Staging,
    /// The sun's shadow map.
    ShadowMaps,
    /// Intermediate images of the post chain (HDR scene, bloom levels, anti-aliasing input).
    PostTargets,
    /// Textures uploaded with `Gpu::upload_texture`.
    Textures,
    /// Baked GI probes resident for the shaders (`gi.rs`).
    Gi,
    /// The resident Slug glyph store of in-world text (`glyphs.rs`).
    Glyphs,
    /// Image heap blocks made ahead that no image uses yet (`heap.rs`): room for the next ones.
    Reserve,
}

impl MemoryKind {
    pub const ALL: [MemoryKind; 11] = [
        MemoryKind::Meshes,
        MemoryKind::RenderTargets,
        MemoryKind::Readback,
        MemoryKind::PerFrame,
        MemoryKind::Staging,
        MemoryKind::ShadowMaps,
        MemoryKind::PostTargets,
        MemoryKind::Textures,
        MemoryKind::Gi,
        MemoryKind::Glyphs,
        MemoryKind::Reserve,
    ];

    pub(crate) fn index(self) -> usize {
        self as usize
    }
}

/// Size of an ordinary image-heap block (64 MiB).
pub const IMAGE_BLOCK_BYTES: u64 = 64 << 20;

/// Staging bytes each streaming upload slot keeps mapped (8 MiB).
pub const UPLOAD_ARENA_BYTES: u64 = 8 << 20;

/// What the image heap holds and did (perf_memory `image_heap`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ImageHeapStats {
    /// Blocks now, the bytes they hold, the bytes images use in them, and those images.
    pub blocks: u32,
    pub block_bytes: u64,
    pub used_bytes: u64,
    pub images: u32,
    /// Blocks allocated ahead on the worker thread (and adopted), and growths that failed.
    pub grown_ahead: u64,
    pub grow_failures: u64,
    /// Blocks allocated on the caller's thread: an image had to be placed now and no block or
    /// growth in flight held it.
    pub sync_blocks: u64,
    /// Placements that waited for a growth already in flight (the caller's thread blocked).
    pub growth_waits: u64,
    /// Deferred placements ("not yet": a growth started for them).
    pub deferred: u64,
    /// Images that required their own allocation (made on the caller's thread).
    pub dedicated: u64,
    /// Empty blocks freed on the worker.
    pub freed_ahead: u64,
    /// Buffers whose memory was allocated ahead on the worker (offscreen readbacks, sight's ID
    /// buffers: `Device::create_buffer_ahead`).
    pub buffers_ahead: u64,
    /// A growth is in flight now.
    pub growing: bool,
}

/// What the queued streaming upload path did, for statistics (perf_frame `streaming.gpu`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UploadStats {
    /// Batches submitted so far (empty retire-only batches included).
    pub batches: u64,
    /// Meshes and textures queued so far.
    pub items: u64,
    /// Bytes copied through staging so far.
    pub bytes: u64,
    /// Batches recorded or in flight now.
    pub in_flight: u32,
    /// Times queuing had to wait for a slot (every slot in flight).
    pub slot_waits: u64,
    /// Retired resources not yet freed (a frame or batch in flight may still read them).
    pub retired_pending: u32,
    /// Resources freed after retirement so far.
    pub freed: u64,
    /// Items that did not fit a slot's arena and got their own staging buffer.
    pub dedicated_staging: u64,
    /// Mesh blocks allocated ahead on the worker thread, and such allocations that failed.
    pub mesh_blocks_grown: u64,
    pub mesh_block_grow_failures: u64,
    /// Device-local mesh blocks, the bytes they hold and the bytes meshes use in them.
    pub mesh_blocks: u32,
    pub mesh_block_bytes: u64,
    pub mesh_block_used: u64,
}

/// One memory heap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeapStats {
    pub index: u32,
    pub size: u64,
    pub device_local: bool,
    /// How much this process may use before the driver starts paging (`None` when the backend
    /// does not report a live budget).
    pub budget: Option<u64>,
    /// How much this process uses now.
    pub usage: Option<u64>,
}

/// GPU memory.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MemoryStats {
    /// Bytes our allocator holds, per kind, in [`MemoryKind::ALL`] order.
    pub by_kind: Vec<(MemoryKind, u64)>,
    /// Sum of `by_kind`.
    pub total_bytes: u64,
    /// Live memory allocations (the image heap's blocks included).
    pub allocations: u32,
    pub heaps: Vec<HeapStats>,
    /// The image heap: its blocks, and the allocations it made ahead or had to make at once.
    pub image_heap: ImageHeapStats,
}

impl MemoryStats {
    pub fn bytes(&self, kind: MemoryKind) -> u64 {
        self.by_kind.iter().find(|(k, _)| *k == kind).map_or(0, |(_, b)| *b)
    }
}

/// The frame's render graph (see [`crate::Gpu::last_graph`] for its passes and barriers).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GraphStats {
    /// Passes in the graph (inline passes included).
    pub passes: u32,
    /// Image and buffer barriers recorded for the frame (batched into one
    /// `vkCmdPipelineBarrier2` per pass at most).
    pub barriers: u32,
    /// The graph was compiled for this frame (its passes, formats or sizes changed); otherwise
    /// the previous frame's plan was reused.
    pub recompiled: bool,
    /// Compilations of this path's graph so far.
    pub compiles: u64,
}

/// Statistics for the most recent frame. Frame-specific fields describe that frame; `pipelines`
/// and `memory` are the state when the stats were taken.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FrameStats {
    /// 1 for the first frame (offscreen and window frames share the counter); 0 = none yet.
    pub frame: u64,
    pub path: FramePath,
    pub width: u32,
    pub height: u32,
    pub cpu: CpuTiming,
    /// Latest completed GPU timings; `None` before any are available or when the queue has no
    /// timestamp support (`timestamps_supported`).
    pub gpu: Option<GpuTiming>,
    pub timestamps_supported: bool,
    /// `VkResult` of the last failed timestamp read on this path (e.g. `VK_ERROR_DEVICE_LOST`
    /// = −4); `None` while reads succeed. `gpu` then keeps the last good timings.
    pub timestamp_error: Option<i32>,
    pub draws: DrawStats,
    pub graph: GraphStats,
    /// Size of the per-frame buffer holding frame data and per-draw records; it grows as needed.
    pub draw_buffer_bytes: u64,
    pub pipelines: PipelineStats,
    pub memory: MemoryStats,
    /// The last flash grid read back (window frames).
    pub flash: FlashGrid,
}

/// The flash watch's blocks of a window frame (read back a frame or two late): for every
/// 8x8 block of the final image (partial at odd edges), as RGBA16F: its mean relative luminance
/// and red value / 320 (linear light; the red value of each 2x2 block's mean colour; kept to
/// 1/255), and the share of its pixels that made a flash transition this frame (luminance, red).
/// Every pixel weighs once: none is skipped or counted twice.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FlashGrid {
    /// The window frame it shows (0: none yet).
    pub frame: u64,
    /// Blocks across and down, and the final image's size in pixels.
    pub width: u32,
    pub height: u32,
    pub extent: (u32, u32),
    /// `width × height × 4` half floats, row by row from the top.
    pub halfs: Vec<u16>,
    /// The window can't run the watch, and why (its swapchain images can't be sampled; it is
    /// larger than the readback).
    pub unsupported: Option<&'static str>,
}
