# Part 11's exit verification (2026-12-16)

Verification record for ROADMAP M6 Part 11, "The renderer's inner interface"
([RENDER_BACKEND.md](RENDER_BACKEND.md)), developed on `m6-part11-11b` (merged commit sequence ending at `854f52d1`), hardened through two independent Adversarial Review rounds on Windows (`rustc 1.100.0`, NVIDIA GeForce RTX 4090 Laptop GPU, Vulkan validation layers enabled with `0` errors).

## A. `RenderBackend` trait, `backend/vulkan/` split & shared CPU render planner

- **Single public facade preserved (`crates/specula-gpu/src/lib.rs`):** downstream crates (`specula`, `specula-player`, games, tooling) continue to speak only to `specula_gpu::Gpu`; zero downstream Vulkan types or imports were added.
- **Inner backend boundary (`crates/specula-gpu/src/backend/`):**
  - `backend/mod.rs`: defines the internal `RenderBackend` trait covering adapter/system telemetry, mesh/texture upload & streaming retirement, offscreen target & async readback, ID-buffer coverage, swapchain attach/resize/present, built-in and custom `.spesh` pipeline hot-reload (`ShaderTarget::Spirv` / `ShaderTarget::Msl`), and frame execution.
  - `backend/vulkan/`: encapsulates all Vulkan 1.3 FFI, device/instance/swapchain, descriptor sets, heap/staging/streaming buffers, `idbuffer_vk`, pipeline cache, timestamp queries, command recording, and `vkCmdPipelineBarrier2` emission.
  - `backend/null.rs`: cross-OS recording/contract test backend (`NullBackend`) compiled on Windows, Linux, and macOS with zero GPU hardware required.
- **Shared backend-agnostic modules (`crates/specula-gpu/src/`):**
  - `format.rs`: backend-neutral `PixelFormat`, `Extent2D`, `ImageUsage`, `SyncAccess`, `GpuBackendKind`, and `ShaderTarget`.
  - `graph.rs`: pure-CPU `RenderGraph` IR and hazard validator (`MAX_GRAPH_PASSES = 64`, `MAX_GRAPH_RESOURCES = 64`, `MAX_GRAPH_USES = 256`, zero-allocation warm-frame reuse) shared across Vulkan, `NullBackend`, and Part 13 Metal.
  - `frame_plan.rs`: backend-neutral `FrameData`, `DrawRecord`, `HairDrawRecord`, `FrameScratch`, `FrameShape`, `ContentHint`, `check_frame`, `prepare_frame`, and `declare_frame`.
- **Dynamic backend telemetry:** `SystemInfo::gpu_backend` and `SystemInfo::shader_target` are queried dynamically from the active `RenderBackend` and surfaced through `engine_info.gpu` (verified live in `part11_11b_end_to_end_gpu_smoke`: `"vulkan"` / `"spirv-1.6"`).

## B. Boundary enforcement, `NullBackend` contract & 60/60 shaders

- **Zero Vulkan leakage guard (`boundary_tests::no_vulkan_identifiers_outside_vulkan_backend`):** parses every non-`backend/vulkan/` source file under `crates/specula-gpu/src/` (stripping comments and string literals, hardened in Adversarial Review Round 1) and rejects any `Vk*` / `vk*` identifier outside the Vulkan backend.
- **Cross-OS `NullBackend` contract tests:** verifies `RenderGraph` compilation, draw-record counts, material/variant routing (including `Material::Hair`, `Material::Glass`, `Material::Water` without double-counting or terrain-gate mismatch, fixed in Round 2), and frame lifecycle on CI machines without a GPU (`specula-gpu --lib` **157/157 PASS**, `0` failed, `1` ignored).
- **`.spesh` -> SPIR-V 1.6 + MSL 3.x pipeline (`60/60` entry stages):**
  - Added 2 built-in anisotropic hair/fur fragment stages (`hair_frag.spesh` -> `hair.frag.spv` and `hair_tex.frag.spv`) compiled through `specula-shader`.
  - `cargo run -p specula-examen -- shaders --check --external-val`: **`60/60` PASS** (`external-val 60/60` via `spirv-val.exe --target-env vulkan1.3`, `msl-check on` `60/60` MSL 3.x emission, `0` drift).
  - `shader_abi_tests`: **`8/8` PASS** including `hair_shaders_match_spesh_std430_abi`.
  - `specula-gpu` GPU parity & runtime suites (`shader_parity` 12/12, `shader_runtime` 9/9, `shader_sync`) hold with `0` Vulkan validation errors.

## C. Adversarial Review closure (2 rounds) & honest limits

- **Round 1 (`009d2a6b` Reviewer + `f4e7e0f6` Challenger):** hardened `no_vulkan_identifiers_outside_vulkan_backend` to strip comments/literals and scan every non-Vulkan module; wired streamed `Material::Hair` routing through shared `models::apply_hair_material` in `streaming.rs`; added fast-math/NaN `pow` guards in `hair_frag.spesh` and aligned `pilus.rs` tangents to MikkTSpace `+U`; verified live Vulkan validation in `part11b_captures`.
- **Round 2 (`0742f7ce` Reviewer + `447dc8ef` Challenger):** fixed `NullBackend` `Material::Glass` double-count and removed the `!self.variants.terrain` gate on `Material::Water`; enforced explicit `code: "gpu.validation"` trace-incident query and `validation_enabled` assertion in `part11b_captures`.
- **Honest limits & Part 13 carryover:**
  - **`intel_igpu_verified: false`:** no Intel RaptorLake iGPU hardware was present on this RTX 4090 test machine; structural RaptorLake shader guards (`check_raptorlake_guards` / `check_custom_surface_guards`) pass across all 60 stages pending a real Intel iGPU run.
  - **Part 13 Metal backend:** `RenderBackend`, pure-CPU `RenderGraph` IR, `NullBackend` contract tests, and `60/60` MSL 3.x emission are locked in [RENDER_BACKEND.md](RENDER_BACKEND.md); live `backend/metal/` execution arrives on Apple Silicon in M6 Part 13.
- **Full workspace gate & live checks (`26368226`, `rustc 1.100.0`, RTX 4090 Laptop GPU):** single-shot `examen gate --all` **PASSED (`exit 0`, `1h 5m 36s`)**: `tests` **5,874/5,874** (`271` binaries, `0` failed), `repeat-1..5` **5/5** (`0` flakes), `slow-workers` **PASS**, `speed` **48/48** across all 12 crates (`58 s`), `clippy` + `clippy-linux` (`0` warnings), `build-debug` + `build-release` **PASS**; `examen live --only anim_check.py,model_gallery.py,sprite_check,toolscope_check.py,form_sheet_check` **5/5 PASS**.
