# Design: Specula Shader Language (`.spesh`)

Status: **authoritative design spec for M6 Part 10** ([ROADMAP.md](../ROADMAP.md), Platform track & M6 Part 10; [MACOS.md](MACOS.md)).

## 1. Goals & Hard Constraints

1. **Zero dependencies, Rust only (`AGENTS.md` Rules 1 & 16):** `crates/specula-shader` (`#![forbid(unsafe_code)]`, `SIMULATION` deterministic with `clippy.toml`) compiles `.spesh` sources to SPIR-V 1.6 (Vulkan 1.3) and MSL 3.x (Apple Silicon Metal) with zero external crates and zero dev-time `glslc` / shell scripts.
2. **Rust-native syntax:** `.spesh` is a small, strictly typed, Rust-syntax shader language (`fn`, `let`, `let mut`, `struct`, `const`, `use`, `#[cfg(...)]`, `&mut`, `for i in a..b`, `if`/`else` expressions, explicit numeric casts) so AI agents and Rust developers author and debug shaders from structured diagnostics (`file`, `line`, `col`, `code`, `message`, `hint`; Rule 5).
3. **One verified IR, multiple backends:** Front end → typed structured IR → IR passes (constant folding, spec-constant pruning, dead-input elimination) → SPIR-V 1.6 + MSL 3.x (future console backends plug into the same IR).
4. **Pure-Rust build & shipping model:** `examen shaders` compiles all 58 engine stages under `crates/specula-gpu/shaders/` into committed `.spv` binaries (zero startup shader-compile cost in `specula-player` and tests) while a workspace guard test proves committed `.spv` bytes match freshly compiling the `.spesh` sources bit-for-bit. `specula-gpu` also embeds `specula-shader` for in-process hot-reload.
5. **Hardware awareness & known-driver safety:** `specula-gpu` reports the active system (`os`, `arch`, `gpu_backend`, `shader_target`, adapter `name`, `vendor_id`/`vendor_name`, `device_id`, `kind`, `api_version`) through `Gpu::system_info()`, `engine_info`, and `shader_list`. Automated SPIR-V structural guards enforce the Intel RaptorLake iGPU workarounds (`v_tint` never declared/read in blended/textured pipelines; `DontUnroll` preserved on GI loops; non-coherent ID reads).

## 2. `.spesh` Language Grammar & Semantics

### 2.1 Types
- **Scalars:** `bool`, `i32`, `u32`, `f32` (no `double`, no implicit int↔float or signed↔unsigned coercion).
- **Vectors:** `bvec2`, `bvec3`, `bvec4`, `ivec2`, `ivec3`, `ivec4`, `uvec2`, `uvec3`, `uvec4`, `vec2`, `vec3`, `vec4`.
- **Matrices (column-major):** `mat2`, `mat3`, `mat4`.
- **Composites:** `struct Name { field: Type, ... }`, fixed arrays `[T; N]`, unsized trailing buffer arrays `[T]`.
- **Buffer Device Address pointers:** `#[buffer(readonly, align = 4|8|16)] struct Name { ... }` (read-only) and `#[buffer(align = 4|8|16)] struct Name { ... }` (read-write). Values of buffer types are 64-bit GPU pointers passed in push constants, structs, or function parameters, castable via `Name::from_uvec2(v)` and `ptr_to_uvec2(p)`.
- **Descriptors (global set 0):** `sampler2d_array_shadow` (`binding = 0`) and `[sampler2d]` (`binding = 1`, bindless array indexed with `nonuniform(idx)`).

### 2.2 Attributes & Declarations
- **Imports:** `use module::{ItemA, ItemB};` or `use module::*;` (resolved from shader root; cycle-detected; deterministic order).
- **Compile-time feature flags:** `feature FLAG;` in entry files (or passed via `CompileOptions::features: BTreeSet<String>`), tested by `#[cfg(FLAG)]`, `#[cfg(not(FLAG))]`, `#[cfg(all(...))]`, `#[cfg(any(...))]` on items, struct fields, statements, and block arms.
- **Constants & specialization constants:**
  - `const NAME: T = expr;` (compile-time constant; if referencing a `#[spec(id)]` constant, lowered to `OpSpecConstantOp` in SPIR-V and `constant` expression in MSL).
  - `#[spec(0)] const FEATURES: u32 = 0u;`
- **Push constants:** `#[push] struct Push { ... }` (single block per stage, `std430` layout, accessed via `pc.field`).
- **Stage I/O:**
  - `#[in(N)] name: T;` (optional `#[flat]`)
  - `#[out(N)] name: T;` (optional `#[flat]`)
- **Bindings:**
  - `#[binding(0, 0)] uniform shadow_map: sampler2d_array_shadow;`
  - `#[binding(0, 1)] uniform textures: [sampler2d];`
- **Entry points:**
  - `#[stage(vertex)] fn main() { ... }`
  - `#[stage(fragment)] fn main() { ... }`
  - `#[stage(fragment, early_depth)] fn main() { ... }`
- **Custom project shaders (safe high-level ABI):**
  - `#[shader(surface)] fn surface(ctx: SurfaceInput) -> SurfaceOutput { ... }` — expanded by `specula-shader` into a full engine-compatible fragment stage that preserves `Frame`/`Draws`/shadows/fog/GI/HDR/tonemapping while letting game authors/agents customize albedo, opacity, emissive, roughness, metallic, and alpha discard safely.
  - `#[shader(post)] fn post(ctx: PostInput) -> vec4 { ... }` — expanded into a full engine-compatible fullscreen post-process fragment stage sampling the scene/depth slots safely.

### 2.3 Statements, Expressions & Builtins
- **Variables:** `let x = expr;`, `let x: T = expr;`, `let mut x: T = expr;`, assignments `=`, `+=`, `-=`, `*=`, `/=`, `&=`, `|=`, `^=`, `<<=`, `>>=`.
- **Control flow:** `if`/`else if`/`else` (both statement and expression), `for i in lo..hi` (with optional `#[unroll]` / `#[dont_unroll]`), `while cond { ... }`, `loop { ... }`, `break;`, `continue;`, `return [expr];`, `discard;`.
- **Functions:** `fn name(a: T, b: &mut U) -> R { ... }` (value params + `&mut` in-out/out params; non-recursive, validated statically).
- **Swizzles & indexing:** `.x/.y/.z/.w`, `.r/.g/.b/.a` (1..4 components, read and non-duplicate write), `a[i]`, matrix column `m[col]`, element `m[col].y`.
- **Explicit casts & constructors:** `f32(x)`, `i32(x)`, `u32(x)`, `bool(x)` (also `x as f32` etc.), `vec2/3/4(...)`, `ivec2/3/4(...)`, `uvec2/3/4(...)`, `bvec2/3/4(...)`, `mat2/3/4(...)`, `[e0, e1, ...]`.
- **Stage builtins:** `vertex_index() -> i32`, `instance_index() -> i32`, `set_position(v: vec4)`, `frag_coord() -> vec4`.
- **Math & vector builtins:** `abs`, `sign`, `floor`, `ceil`, `round`, `trunc`, `fract`, `min`, `max`, `clamp`, `mix`, `step`, `smoothstep`, `sqrt`, `inversesqrt`, `exp`, `exp2`, `log`, `log2`, `pow`, `sin`, `cos`, `tan`, `asin`, `acos`, `atan`, `atan2`, `length`, `distance`, `dot`, `cross`, `normalize`, `reflect`, `refract`, `transpose`, `less_than`, `less_than_equal`, `greater_than`, `greater_than_equal`, `equal`, `not_equal`, `all`, `any`, `not`, `select`.
- **Derivatives:** `dfdx(v)`, `dfdy(v)`, `fwidth(v)`.
- **Bit/packing:** `bitcast_f32(u)`, `bitcast_u32(f)`, `bitcast_vec4(uvec4)`, `unpack_half2x16(u)`.
- **Texture ops:** `sample(tex, uv)`, `sample_lod(tex, uv, lod)`, `sample_grad(tex, uv, gx, gy)`, `sample_shadow(shadow_map, vec4(uv, layer, ref_z))`, `gather(tex, uv, comp)`, `texel_fetch(tex, ivec2, lod)`, `texture_size(tex, lod)` (plus `nonuniform(idx)` on bindless `textures[...]`).
- **Atomics (storage buffer `u32` elements):** `atomic_add(&mut dst, val) -> u32`, `atomic_max(&mut dst, val) -> u32`, `atomic_cas(&mut dst, expected, desired) -> u32`.

## 3. Memory Layout (`std430`)

Every `#[buffer]` and `#[push]` struct uses exact Vulkan `std430` layout (shared across Vulkan SPIR-V and Metal 3):
- `i32`/`u32`/`f32`: size 4, align 4
- `vec2`/`ivec2`/`uvec2`: size 8, align 8
- `vec3`/`ivec3`/`uvec3`: size 12, align 16
- `vec4`/`ivec4`/`uvec4`: size 16, align 16
- `mat2`: size 16, align 8, stride 8 (2 × `vec2`)
- `mat3`: size 48, align 16, stride 16 (3 × `vec3`)
- `mat4`: size 64, align 16, stride 16 (4 × `vec4`)
- Buffer pointer (`#[buffer]`): size 8, align 8
- Array `[T; N]` / `[T]`: element stride `align_up(size(T), align(T))`, align `align(T)`
- Struct: fields aligned to member align, total size `align_up(end, max_align)`

Reflection emits exact byte sizes and member offsets so `specula-gpu` unit tests assert ABI parity with Rust `FrameData`, `DrawRecord`, `PushConstants`, `SpritePush`, `TerrainPush`, `WaterPush`, `IdsPush`, etc.

## 4. Backend Lowering Contracts

### 4.1 SPIR-V 1.6 (Vulkan 1.3)
- Header: magic `0x07230203`, version `1.6` (`0x00010600`).
- Memory model: `PhysicalStorageBuffer64 GLSL450` (when buffer pointers are used) or `Logical GLSL450`.
- Minimal required capabilities: `Shader`, plus `PhysicalStorageBufferAddresses`, `RuntimeDescriptorArray`, `ShaderNonUniform`, `SampledImageArrayNonUniformIndexing` only when used.
- Every `PhysicalStorageBuffer` `OpLoad`/`OpStore` carries `Aligned <align>`.
- Type interner separates buffer-layout types (with `Block`/`Offset`/`ArrayStride`/`ColMajor`/`MatrixStride`) from plain `Function`-scope types.
- Structured control flow: every `if` emits `OpSelectionMerge`; every loop emits `OpLoopMerge` with `None`/`Unroll`/`DontUnroll` and a dedicated continue block; every `Function` `OpVariable` sits at the start of the function entry block.
- Dead-input elimination omits unreferenced `#[in(N)]` variables from `OpVariable` and `OpEntryPoint` (guaranteeing `mesh_tex.frag` / `mesh_tex_form.frag` never declare or read `v_tint`).
- Built-in structural SPIR-V validator (`specula_shader::spirv_validate`) runs in zero-dep Rust on every compile; tests also run Khronos `spirv-val --target-env vulkan1.3` when present.

### 4.2 MSL 3.x (Apple Silicon Metal — Part 11 & Part 13 Contract)
- Emits deterministic Metal 3.x source (`#include <metal_stdlib>\nusing namespace metal;`) from the same IR.
- **Clip-space Y flip:** Vertex entry flips `out.position.y = -out.position.y` (Vulkan Y-down → Metal Y-up; reversed-Z `0..1` preserved identically, [MACOS.md](MACOS.md#L87-L89)).
- **Push constants & BDA:** `struct Push { const device Frame* frame; ... };` passed at `[[buffer(0)]]`; `uvec2` ↔ pointer casts use `ulong` bit packing + `reinterpret_cast`.
- **Bindless descriptors (argument buffer at `[[buffer(1)]]`):**
  ```metal
  struct SpeculaDescriptors {
      depth2d_array<float> shadow_map [[id(0)]];
      sampler shadow_sampler [[id(1)]];
      array<texture2d<float>, 4096> textures [[id(2)]];
      array<sampler, 4096> samplers [[id(4098)]];
  };
  ```
- **Specialization:** `constant uint FEATURES [[function_constant(0)]];` and derived `constant bool` expressions.
- **Stage attributes & ops:** `[[early_fragment_tests]]`, `[[flat]]`, `discard_fragment()`, `dfdx`/`dfdy`/`fwidth`, relaxed `atomic_fetch_add_explicit`/`atomic_fetch_max_explicit`/`atomic_compare_exchange_weak_explicit`.

## 5. Engine Integration, Hot-Reload & Agent MCP Tools

- **`specula-gpu`:**
  - `AdapterInfo::vendor_name()` and `Gpu::system_info()` expose OS, CPU arch, GPU backend (`vulkan`/`metal`), shader target (`spirv-1.6`/`msl-3.0`), adapter name/vendor/device/kind/API version.
  - Runtime shader module override & pipeline invalidation (`Gpu::reload_builtin_shader(name, spv)`, `Gpu::reset_builtin_shader(name)`, `Gpu::register_custom_shader(...)`) with atomic rollback on Vulkan validation/creation error and zero leaked `VkShaderModule`/`VkPipeline` handles (`vkDeviceWaitIdle` + clean destroy).
- **`specula` MCP tools** (family `shaders`, bounded schemas/outputs, `Engine::offload` compilation, `trace_event!`, registered in `authority.rs`, `toolscope.rs`, `toolkits.rs`):
  - `shader_schema` (Read): concise `.spesh` grammar, builtins, custom surface/post ABI, and ready-to-paste examples under byte ceiling.
  - `shader_list` (Read): active system/GPU info + all 58 built-in stages (with override status) + project custom shaders under `assets/shaders/`.
  - `shader_check` (Read, offloaded): parse, type-check, compile `.spesh` (inline source or project path) to SPIR-V + MSL, validate SPIR-V, return structured diagnostics + reflection JSON (inputs/outputs/push size/spec constants/instructions/MSL preview).
  - `shader_reload` (World/Lead write, offloaded compile → engine swap): compile and atomically hot-reload a project custom shader (`assets/shaders/*.spesh`) or dev-mode built-in stage override, keeping last good module intact on any error.
- **`.spak` packaging:** `assets/shaders/*.spesh` files are first-class project assets included in `specula export` / `licenses.json` checks.

## 6. Verification & Exit Bar (`PART10_EXIT.md`)

1. All 58 engine stages ported from GLSL → `.spesh`; `examen shaders` compiles all 58 to `.spv` + validates 58/58 against `spirv-val --target-env vulkan1.3` AND emits 58/58 MSL 3.x cleanly.
2. Workspace bit-for-bit sync test proves committed `.spv` files match compiling `.spesh` sources from scratch.
3. Pixel-level parity proved against the pre-port `glslc` baseline across `specula-gpu` render tests, ID-buffer tests, and *Sepulcra* captures on RTX 4090 Laptop GPU (`intel_igpu_verified: false` recorded honestly, with automated SPIR-V structural guards enforcing Intel RaptorLake `v_tint` & GI `DontUnroll` invariants).
4. Old GLSL sources (84 files) and `crates/specula-gpu/shaders/build.sh` retired cleanly.
5. Agent MCP tools (`shader_schema`, `shader_list`, `shader_check`, `shader_reload`) verified end-to-end (including custom surface/post shaders, bad-shader rollback, authority checks, bounds, and zero engine-thread blocking).
6. Two independent adversarial review rounds with all findings closed.
