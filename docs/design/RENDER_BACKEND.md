# Design: `specula-gpu` Inner Render Backend (`RenderBackend`)

Status: **authoritative design spec for M6 Part 11** ([ROADMAP.md](../ROADMAP.md), Platform track & M6 Part 11; [SHADER_LANGUAGE.md](SHADER_LANGUAGE.md); [MACOS.md](MACOS.md); [PART11_11B_HANDOFF.md](PART11_11B_HANDOFF.md)).

## 1. Goals & Hard Constraints

1. **Zero third-party crates, Rust only (`AGENTS.md` Rules 1 & 16):** All refactoring stays inside `crates/specula-gpu` and `crates/specula-shader` using Rust `std` and workspace crates only. No MoltenVK, no wgpu, no external build scripts.
2. **Unchanged public `Gpu` facade:** Downstream crates (`crates/specula`, `crates/specula-player`, `games/*`) continue to speak only to `specula_gpu::Gpu` and its public value types in [crates/specula-gpu/src/lib.rs](../../crates/specula-gpu/src/lib.rs). Only additive extensions required by Part 11b (the built-in hair/fur material path and dynamic `SystemInfo` fields) extend the public surface, with zero breaking changes.
3. **One shared CPU frame pipeline across all backends:** Validation (`check_frame`), culling, instancing/batch sorting (`batch.rs`), `FrameData` / `DrawRecord` packing (`frame_plan.rs`), and the bounded `RenderGraph` IR & hazard validator (`graph.rs`) compile and run identically on Vulkan (Windows/Linux), Metal (Part 13 Apple Silicon), and the cross-OS `null` contract backend.
4. **Zero pixel or performance regression on Vulkan:** On RTX 4090 Laptop GPU, all existing `specula-gpu` tests, `shader_parity` (12/12 scenes, `diff_pixels = 0`, exact `p10`/`p11`/`p12` ID CRCs), `shader_runtime` (9/9), `shader_sync`, and `0` Vulkan validation messages must hold. Existing `Material::Lit` pipelines remain bit-for-bit untouched in shader output and runtime hot-path cost.
5. **Cross-OS contract verification with no physical GPU:** `backend/null` compiles on Windows, Linux, and macOS and exercises the full `Gpu -> FramePlan -> RenderGraph -> RenderBackend` contract inside `cargo test --workspace` on headless CI.
6. **Honest hardware accounting:** No Intel iGPU is present on the development laptop; `intel_igpu_verified: false` is recorded honestly while structural SPIR-V guards (`check_raptorlake_guards`, `check_custom_surface_guards`) enforce every known Intel RaptorLake driver invariant.

## 2. Module Split inside `crates/specula-gpu/src/`

Today `crates/specula-gpu/src/` is `27,828` LOC across 31 `.rs` files (`4,567` LOC already 0% Vulkan, `6,472` LOC thin Vulkan glue, `16,789` LOC Vulkan-specific). Part 11 partitions the crate into three strict layers:

| Layer | Modules | Responsibility | Vulkan types allowed? |
|---|---|---|---|
| **Public facade & value types** | `lib.rs`, `stats.rs`, `atlas.rs`, `batch.rs`, `material.rs`, `terrain.rs`, `tilemap.rs`, `vector.rs`, `water.rs`, `ssao.rs`, `shadow.rs`, `post.rs`, `gi.rs`, `effects.rs`, `sprite.rs`, `glyphs.rs`, `overlay.rs` (data types), `idbuffer.rs` (data types `IdImage`/`IdCounts`/`IdCoverage`), `shader_abi_tests.rs` | Public API, GPU-independent math/packing/mip/tangent helpers, `Gpu` wrapper delegating to `Box<dyn RenderBackend>`. | **No** (`Vk*` forbidden). |
| **Shared CPU renderer core** | `format.rs`, `graph.rs`, `frame_plan.rs`, `backend/mod.rs` | Backend-neutral `PixelFormat`, `Extent2D`, `SyncAccess`, `ShaderTarget`, pure-CPU `RenderGraph` IR + hazard validator + barrier planner, `FrameData` / `DrawRecord` / `FrameShape` / `FrameScratch` / `check_frame` / `prepare_frame` / `declare_frame`, and the `RenderBackend` trait. | **No** (`Vk*` forbidden). |
| **Concrete backends** | `backend/vulkan/` (`vk.rs`, `loader.rs`, `instance.rs`, `device.rs`, `descriptors.rs`, `heap.rs`, `stream.rs`, `swapchain.rs`, `timing.rs`, `idbuffer_vk.rs`, `overlay_vk.rs`, `graph_vk.rs`, `pipelines.rs`, `record.rs`, `mod.rs`), `backend/null.rs`, and (Part 13) `backend/metal/` | Hardware execution, descriptor/argument-buffer binding, pipeline compilation, transient image pools, swapchain/surface present, async readback. | `backend/vulkan/` only. |

**Compile-time enforcement:** A workspace/crate check ensures no file outside `backend/vulkan/` references `crate::backend::vulkan` or any `Vk*` / `VK_*` identifier (except the top-level backend selector in `lib.rs` / `backend/mod.rs`).

## 3. Backend-Neutral Core Types (`format.rs`)

All shared modules replace raw Vulkan enums (`VkFormat`, `VkExtent2D`, `VkPipelineStageFlags2`) with explicit backend-neutral types:

- **`PixelFormat`:** `R8Unorm`, `Rgba8Unorm`, `Rgba8Srgb`, `Bgra8Srgb`, `Rgba16Float`, `R16Float`, `R32Uint`, `D32Float`.
  - Helper queries: `is_depth()`, `is_srgb()`, `bytes_per_pixel()`, `supports_blending()`.
- **`Extent2D`:** `{ width: u32, height: u32 }`.
- **`BackendKind`:** `Vulkan`, `Metal`, `Null` — supplies `SystemInfo::gpu_backend` (`"vulkan"`, `"metal"`, `"null"`).
- **`ShaderTarget`:** `Spirv16`, `Msl30`, `Null` — supplies `SystemInfo::shader_target` (`"spirv-1.6"`, `"msl-3.0"`, `"null"`).
- **`SyncStage`:** `TopOfPipe`, `ColorAttachment`, `EarlyLateDepth`, `FragmentShader`, `ComputeShader`, `Transfer`, `Host`, `BottomOfPipe`.
- **`ImageUsageFlags`:** bitflags derived automatically by `RenderGraph` from declared `Access` uses (`COLOR_ATTACHMENT`, `DEPTH_ATTACHMENT`, `SAMPLED`, `STORAGE`, `TRANSFER_SRC`, `TRANSFER_DST`).
- **`ImageDesc`:** `{ format: PixelFormat, extent: Extent2D, layers: u32, memory: MemoryKind, usage: ImageUsageFlags }`.
- **`Prior` & `Final`:** backend-neutral external lifecycle declarations (replacing `VkPipelineStageFlags2` inside `Prior::Discard { after }` with `SyncStage`).

`SystemInfo::gpu_backend` and `SystemInfo::shader_target` are populated dynamically from `RenderBackend::backend_kind()` and `RenderBackend::shader_target()` — never hardcoded strings in `lib.rs`.

## 4. Pure-CPU `RenderGraph` IR & Hazard Validator (`graph.rs`)

`RenderGraph<Tag>` becomes 100% pure CPU and backend-agnostic while preserving every existing contract and constant:

- **Bounds (unchanged):** `MAX_GRAPH_PASSES = 64`, `MAX_GRAPH_RESOURCES = 64`, `MAX_GRAPH_USES = 256`, `MAX_LAYERS = 8`, `SHARED_OWNER = 0`, `NO_SLOT = u32::MAX`.
- **Public types (unchanged):** `Res`, `Load` (`Clear`, `DontCare`, `Keep`), `Access` (`Color(Load)`, `Depth(Load)`, `DepthRead`, `Sampled`, `StorageRead`, `StorageWrite`, `TransferSrc`, `TransferDst`), `GraphError`, `GraphInfo`, `GraphPass`, `GraphResource`, `GraphUse`, `GraphBarrier`.
- **Compilation output (`CompiledGraph<Tag>`):**
  - Validates all hazard rules identically to today: reading unwritten resources, unread writes, mismatched attachment extents in a pass, duplicate resource use in one pass, incompatible access for format/kind, inline pass requiring a barrier, and unwritten presented/read-back outputs.
  - Derives per-resource `ImageUsageFlags`, per-attachment `store: bool` (false when nothing reads later — preserving tile-GPU `DONT_CARE` elision on both mobile/iGPU Vulkan and Apple Silicon Metal TBDR), and per-pass `PlannedBarrier` records (`resource`, `src_access`, `dst_access`, `discard_old_contents: bool`, `before_pass: usize`).
  - Zero-allocation warm frame reuse: `begin()` resets declaration cursors while keeping `Vec` capacities; identical consecutive declarations skip recompilation (`recompiled = false`).
- **Backend translation:**
  - `backend/vulkan/graph_vk.rs` maps `CompiledGraph` + `TransientPoolVk` into `vkCmdPipelineBarrier2` calls and `VkRenderingAttachmentInfo` structs.
  - `backend/null.rs` walks `CompiledGraph`, verifies every transient allocation/binding/order invariant, and records a deterministic `NullFrameTrace` (`passes`, `barriers`, `transients`, `draws`, `instances`, `triangles`) for contract tests.
  - Part 13 `backend/metal/` maps `CompiledGraph` directly onto `MTLRenderPassDescriptor` (`loadAction`/`storeAction`) + `MTLFence` / `MTLHeap` transient aliasing.

## 5. Pure-CPU Frame Planner (`frame_plan.rs`)

Extracted from `render.rs` (~1,500 LOC) with zero Vulkan references:

- **GPU ABI structs (`#[repr(C)]`, verified by `shader_abi_tests.rs` against `specula-shader` `std430` reflection):**
  - `FrameData` (camera, lighting, shadows, fog, sky, form view, wind, GI, effects pointers).
  - `DrawRecord` (`model`, `color`, `color2`, `params`, `ext[4]`).
  - `GpuPointLight`, `SurfaceVertex`, `EXT_ALPHA_MASK`, `EXT_EMISSIVE_COLOR`, `EXT_WIND`, `EXT_WIND_PAINTED`, and Part 11b's `EXT_HAIR` / hair optical parameters (see §7).
- **Planning functions:**
  - `check_frame` (validates draw mesh/texture/skin/terrain/effect limits against `MeshMeta` and `TextureMeta` tables, never touching Vulkan handles).
  - `prepare_frame` (frustum culling, opaque sort + instancing merge, far-to-near blended sort, 2D sprite/tile/vector batching, shadow cascade fitting, `FrameData` & `DrawRecord` emission into reused `FrameScratch`).
  - `FrameShape` & `declare_frame` (declares the exact `RenderGraph<FramePass>` pass topology for offscreen, window, form view, HDR/bloom/FXAA/SSAO, water, decals, particles, overlay, and ID passes).
- **Resource metadata tables:** Shared `MeshMeta` (vertex/index counts, bounding sphere, stream flags: `has_uvs`, `has_skin`, `has_tangents`) and `TextureMeta` (`extent`, `format`, `mip_levels`) let `check_frame` and `prepare_frame` run identically on Vulkan, Null, and Metal.

## 6. `RenderBackend` Trait Contract (`backend/mod.rs`)

`Gpu` holds `inner: Box<dyn RenderBackend>` (constructed via `Gpu::new` selecting Vulkan on supported platforms, or `Gpu::new_null` for deterministic cross-OS contract tests). All methods are synchronous on the caller thread except explicit background worker hooks matching existing `Gpu` guarantees (no frame ever compiles a pipeline on the engine thread).

```rust
pub(crate) trait RenderBackend: Send {
    // Identity & diagnostics
    fn backend_kind(&self) -> BackendKind;
    fn shader_target(&self) -> ShaderTarget;
    fn adapter(&self) -> &AdapterInfo;
    fn memory_stats(&self) -> MemoryStats;
    fn validation_enabled(&self) -> bool;
    fn take_validation_messages(&mut self) -> Vec<ValidationMessage>;

    // Meshes, textures, glyphs & streaming
    fn upload_mesh(&mut self, vertices: &[Vertex], indices: &[u32], streams: MeshStreams<'_>) -> Result<MeshId, GpuError>;
    fn destroy_mesh(&mut self, mesh: MeshId);
    fn queue_mesh(&mut self, vertices: &[Vertex], indices: &[u32], streams: MeshStreams<'_>) -> Result<MeshId, GpuError>;
    fn queue_texture(&mut self, width: u32, height: u32, format: TextureFormat, pixels: &[u8]) -> Result<TextureId, GpuError>;
    fn retire_mesh(&mut self, mesh: MeshId);
    fn retire_texture(&mut self, texture: TextureId);
    fn flush_uploads(&mut self) -> Result<(), GpuError>;
    fn upload_stats(&self) -> UploadStats;
    fn mesh_space(&self) -> (u64, u64, u64);
    fn grow_mesh_space(&mut self) -> Result<(), GpuError>;
    fn mesh_fits(&mut self, bytes: u64) -> bool;
    fn mesh_growing(&self) -> bool;
    fn upload_slot_free(&self) -> bool;
    fn upload_texture(&mut self, width: u32, height: u32, format: TextureFormat, pixels: &[u8]) -> Result<TextureId, GpuError>;
    fn update_texture(&mut self, texture: TextureId, x: u32, y: u32, width: u32, height: u32, pixels: &[u8]) -> Result<(), GpuError>;
    fn upload_material_texture(&mut self, width: u32, height: u32, format: TextureFormat, pixels: &[u8], sampler: TextureSampler, alpha_cutoff: Option<f32>) -> Result<TextureId, GpuError>;
    fn upload_texture_levels(&mut self, width: u32, height: u32, format: TextureFormat, levels: &[&[u8]], sampler: TextureSampler) -> Result<TextureId, GpuError>;
    fn destroy_texture(&mut self, texture: TextureId);
    fn has_texture(&self, texture: TextureId) -> bool;
    fn glyph_stats(&self) -> (u64, u64, u64, Option<&str>);
    fn preload_glyphs(&mut self, store: u64, words: &[u32], reserve: usize, max_new: usize);

    // Offscreen targets, async readback & ID coverage
    fn create_target(&mut self, width: u32, height: u32) -> Result<TargetId, GpuError>;
    fn prewarm_target(&mut self, target: TargetId, env: &Environment, ids: bool, content: Option<ContentHint>, until: std::time::Instant) -> Result<bool, GpuError>;
    fn target_images_missing(&self, target: TargetId) -> usize;
    fn destroy_target(&mut self, target: TargetId);
    fn render(&mut self, target: TargetId, frame: &FrameDesc) -> Result<(), GpuError>;
    fn render_async(&mut self, target: TargetId, frame: &FrameDesc, ids: Option<(&[u32], &[[u32; 4]])>) -> Result<(), GpuError>;
    fn render_async_timings(&mut self, target: TargetId, frame: &FrameDesc) -> Result<(), GpuError>;
    fn readbacks(&self) -> Readbacks;
    fn offscreen_pending(&self) -> bool;
    fn offscreen_pending_target(&self) -> Option<TargetId>;
    fn settle_offscreen_within(&mut self, limit: Option<std::time::Duration>) -> Result<bool, GpuError>;
    fn inject_offscreen_fault(&mut self);
    fn read_landed(&mut self, target: TargetId) -> Result<Option<(Vec<u8>, IdImage)>, GpuError>;
    fn read_rgba8(&mut self, target: TargetId) -> Result<Vec<u8>, GpuError>;
    fn render_with_ids(&mut self, target: TargetId, frame: &FrameDesc, ids: &[u32], occluders: &[[u32; 4]]) -> Result<(), GpuError>;
    fn read_ids(&mut self, target: TargetId) -> Result<IdImage, GpuError>;
    fn read_ids_rect(&mut self, target: TargetId, rect: [u32; 4]) -> Result<IdImage, GpuError>;
    fn id_coverage(&self, target: TargetId, max_id: u32) -> Result<IdCounts, GpuError>;
    fn last_colour_draws(&self) -> (Vec<u32>, Vec<u32>);
    fn debug_skip_colour_draws(&mut self, draws: &[usize]);
    fn ids_count_blended(&self) -> bool;
    fn set_ids_count_blended(&mut self, on: bool);

    // Window surface & presentation
    fn attach_window(&mut self, window_handle: *mut c_void, width: u32, height: u32) -> Result<(), GpuError>;
    fn resize_window(&mut self, width: u32, height: u32) -> Result<(), GpuError>;
    fn present(&mut self, frame: &FrameDesc) -> Result<(), GpuError>;

    // Telemetry, pipeline variants & shader hot-reload
    fn last_frame_stats(&self, path: Option<FramePath>) -> FrameStats;
    fn last_graph(&self) -> Option<GraphInfo>;
    fn last_window_timing(&self) -> (u64, CpuTiming);
    fn flash_grid(&self) -> &FlashGrid;
    fn mark_warm(&mut self);
    fn prepare_variants(&mut self, skinned: bool, textured: bool) -> Result<(), GpuError>;
    fn request_gi_variants(&mut self, quality: GiQuality);
    fn gi_stats(&self) -> (u64, u64);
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
    fn builtin_shader_overrides(&self) -> std::collections::BTreeMap<String, usize>;
    fn reload_builtin_shader(&mut self, name: &str, spv: &[u8]) -> Result<(), GpuError>;
    fn reset_builtin_shader(&mut self, name: &str) -> Result<(), GpuError>;
    fn register_custom_shader(&mut self, name: &str, kind: CustomShaderKind, spv: &[u8]) -> Result<(), GpuError>;
    fn register_custom_surface(&mut self, name: &str, plain_spv: &[u8], tex_spv: &[u8]) -> Result<(), GpuError>;
    fn unregister_custom_shader(&mut self, name: &str);
    fn custom_shaders(&self) -> Vec<(String, CustomShaderKind)>;
    fn set_active_custom_surface(&mut self, name: Option<&str>) -> Result<(), GpuError>;
    fn set_active_custom_post(&mut self, name: Option<&str>) -> Result<(), GpuError>;
}
```

*(Note: `attach_window` takes `*mut c_void` — Win32 `HWND` on Windows, `CAMetalLayer*` on macOS, X11/Wayland surface handle on Linux — preserving `Gpu::attach_window`'s exact signature.)*

## 7. Built-In `.spesh` Anisotropic Hair & Fur Shader Path (Part 11b Integration)

To keep existing `Material::Lit` pipelines bit-for-bit untouched in both shader output and iGPU frame cost (zero extra branching in `mesh.frag.spesh` or `mesh_tex.frag.spesh`), hair and fur cards/ribbons/volumes use a dedicated built-in material variant `Material::Hair` (with `MaterialExt::Hair(HairStyle)` carrying strand optics):

- **Optical model (grounded in [B6b-hair-fur-physics-supplement.md](../research/library/B6b-hair-fur-physics-supplement.md) §3):**
  - **Refractive index:** `η = 1.55` (Marschner 2003 / Stamm 1977).
  - **Cuticle scale tilt shift:** `α_R = -6°` (within Marschner Table 1 `-10°..-5°`), shifting the primary white specular highlight `R` toward the root along the strand tangent `T` (encoded in mesh `v_tangent.xyz`, strand flow from root to tip) and secondary melanin-tinted lobe `TRT` toward the tip (`α_TRT = -1.5 * α_R = +9°`).
  - **Longitudinal roughness:** `β_R` mapped from `Surface::roughness` (`5°..15°`), with `β_TRT = 2 * β_R` and `β_TT = 0.5 * β_R` for soft forward transmission/backscatter rim sheen.
  - **Melanin absorption (`B6b` §3.2 Chiang 2016 / pbrt-v4):** `σ_a = c_e * (0.419, 0.697, 1.37) + c_p * (0.187, 0.400, 1.05)`, evaluated via `exp(-σ_a * path)` for physically grounded black, brown, auburn, blonde, silver, and dyed hair plus animal fur coats (with `medulla_scatter` parameter grounded in Yan 2015 Table 2 for animal fur softness).
  - **Crisp strand silhouettes:** Alpha-tested / interleaved gradient dithered strand cards (with `preserve_alpha_coverage` on mips) cutting cleanly in the scene pass, shadow pass, and ID buffer pass — avoiding expensive order-dependent hair sorting on integrated GPUs.
  - **Stylised / anime ramp support:** Optional `stylised_band` parameter in `HairStyle` tightens the shifted specular ribbon into a clean cel-shaded halo band on anime characters using the exact same shader and tangent flow.
- **Shader stages added to `crates/specula-gpu/shaders/` (compiled via `examen shaders` to SPIR-V 1.6 + MSL 3.x):**
  - `hair_frag.spesh` (shared module, Marschner/Chiang dual-lobe Kajiya-Kay-fast evaluation + shadows + fog + GI + HDR/tonemap).
  - `hair.frag.spesh` (untextured / vertex-colored hair & fur volumes — reads `v_tint`).
  - `hair_tex.frag.spesh` (textured strand cards — **omits `v_tint`** cleanly via dead-input elimination, passing `check_raptorlake_guards`!).
  - Reuses existing `mesh.vert.spesh` / `mesh_skin.vert.spesh` / `mesh_tex.vert.spesh` / `mesh_skin_tex.vert.spesh` and `mesh_form.frag.spesh` / `mesh_tex_form.frag.spesh` (so `clay`, `normals`, `curvature`, `stripes`, shadows, and ID buffers work automatically on hair!).
- **LOD2+ fallback:** Hair recipes collapse cards/ribbons cleanly across LOD levels and optionally switch distant LOD2+ hair caps to `Material::Lit` so crowds stay strictly inside iGPU budgets.

## 8. Part 13 Metal / MSL 3.x Mapping Contract

Part 11 locks the exact mapping so Part 13 (Apple Silicon Metal backend) drops in as `crates/specula-gpu/src/backend/metal/` without modifying `lib.rs`, `graph.rs`, `frame_plan.rs`, or any `.spesh` shader:

| Concept | Vulkan (`backend/vulkan/`) | Metal (Part 13 `backend/metal/`) |
|---|---|---|
| **Clip space & depth** | Y-down, depth `0..1` reversed-Z (`GREATER`, clear `0.0`). | MSL vertex entry flips `out.position.y = -out.position.y` ([SHADER_LANGUAGE.md](SHADER_LANGUAGE.md) §4.2); depth `0..1` reversed-Z (`MTLCompareFunctionGreater`, clear `0.0`). |
| **Push constants + BDA** | `vkCmdPushConstants` + 64-bit `PhysicalStorageBuffer` addresses (`std430`). | `setVertexBytes`/`setFragmentBytes` at `[[buffer(0)]]` carrying 64-bit `MTLBuffer.gpuAddress` pointers (`std430` exact parity via `shader_abi_tests.rs`). |
| **Global descriptors** | Descriptor set 0: binding 0 `shadow_map`, binding 1 bindless `[sampler2d]`. | Argument buffer at `[[buffer(1)]]` (`SpeculaDescriptors`: `id(0)` shadow depth2d_array, `id(1)` shadow sampler, `id(2..4098)` textures, `id(4098..8194)` samplers) + `useResource` residency. |
| **Specialization** | `VkSpecializationInfo` constant ID 0 (`FEATURES`). | `MTLFunctionConstantValues` index 0 (`FEATURES`). |
| **RenderGraph barriers** | `vkCmdPipelineBarrier2` + dynamic rendering load/store ops. | `MTLRenderPassDescriptor` (`MTLLoadAction`/`MTLStoreAction`) + `MTLFence` across non-attachment transitions; `MTLHeap` aliasing for transients. |
| **Shader compilation** | Committed `.spv` bytes (or `specula_shader::compile_spirv` on hot-reload). | `specula_shader::compile_msl` -> `MTLDevice::newLibraryWithSource` cached in `MTLBinaryArchive`. |
| **Window present** | `VkSwapchainKHR` (`B8G8R8A8_SRGB`). | `CAMetalLayer` (`MTLPixelFormatBGRA8Unorm_sRGB`), nextDrawable -> presentDrawable. |
| **Async readback** | Host-visible readback buffer + fence poll. | `MTLStorageModeShared` buffer + `MTLCommandBuffer::addCompletedHandler` / status poll. |

## 9. Cross-OS `backend/null` Contract Test Backend (`backend/null.rs`)

- Compiled on **all platforms** (Windows, Linux, macOS) with zero OS or driver FFI.
- Exposed via `Gpu::new_null(options)` (feature/test API in `specula-gpu`) and exercised by dedicated contract tests in `crates/specula-gpu/tests/null_backend.rs`:
  1. Executes the real shared `check_frame`, `prepare_frame`, `declare_frame`, and `RenderGraph::compile` pipeline for every scene topology (plain lit, skinned, textured, `Material::Hair`, shadows, SSAO, bloom, FXAA, water, decals, particles, form views, ID buffer, window present).
  2. Verifies `RenderGraph` rejects every hazard (unwritten read, mismatched extent, invalid inline pass, duplicate access) with exact `GraphError` codes.
  3. Verifies mesh/texture upload, streaming `queue_*`/`retire_*`/`flush_uploads`, target creation/prewarm/destruction, async readback lifecycle (`render_async` -> `settle_offscreen` -> `read_rgba8`), and fault injection (`inject_offscreen_fault`, `inject_background_fault`).
  4. Verifies dynamic `SystemInfo` (`gpu_backend == "null"`, `shader_target == "null"`) and custom shader registration/active-switch/unregister/rollback semantics.
  5. Runs in `cargo test --workspace` on headless Linux CI and Windows without requiring any GPU driver.

## 10. Verification & Exit Bar (`PART11_EXIT.md`)

1. Clean module boundary: zero `Vk*` identifiers outside `crates/specula-gpu/src/backend/vulkan/` (enforced by unit test).
2. `backend/null` contract test suite passes on Windows AND Linux `clippy --target x86_64-unknown-linux-gnu` clean.
3. Vulkan regression bar on RTX 4090: all `specula-gpu` tests pass, `shader_parity` passes `12/12` scenes with `diff_pixels = 0` and exact ID CRCs, `shader_runtime` passes `9/9`, `0` Vulkan validation messages, and zero regression on `bench` / `perf_frame`.
4. Built-in `.spesh` hair/fur shader compiles cleanly via `examen shaders` to SPIR-V 1.6 (`spirv-val --target-env vulkan1.3` clean) AND MSL 3.x, passes `shader_sync` bit-for-bit, passes `check_raptorlake_guards` (`v_tint` absent in `hair_tex.frag.spv`), and renders cleanly in Vulkan visual captures inspected cold by `sight-skeptic`.
5. Two independent Adversarial Review rounds closed and full `cargo run -p specula-examen -- gate --all` green.
