# Part 10's exit verification (2026-12-15)

Verification record for ROADMAP M6 Part 10, "The shader language"
([SHADER_LANGUAGE.md](SHADER_LANGUAGE.md)), developed on `m6-part10` (`cacba1ed`) and merged into `main` alongside `m6-fast-gate` (`779e89c9`),
hardened through two independent Adversarial Review rounds (Round 1: 11 compiler/MSL/validator + 6 runtime/MCP + 7 Challenger findings closed; Round 2: 2 Reviewer Medium + 2 Challenger Critical/Medium findings closed, including `nvoglv64.dll` unreachable `BLENDED+TEXTURED` custom surface variant and background pipeline build settlement) on Windows (`rustc 1.100.0`, NVIDIA GeForce RTX 4090 Laptop GPU).

## A. Zero-dependency compiler (`crates/specula-shader`, 52nd workspace crate)

- **Crate isolation & determinism:** `#![forbid(unsafe_code)]`, zero third-party crates (`Cargo.lock` lists workspace packages only), classified under `SIMULATION` in `determinism_lints` with an identical copy of `clippy.toml` (all constant-folded float math routed through `specula_core::dmath`).
- **Compiler pipeline:** lexer, recursive-descent parser + expression parser, `#[cfg(...)]` / `use` module resolver, multi-pass order-independent type checker and IR lowering (`std430` topological layout checks, `#[flat]` validation on integer fragment inputs, non-void `discard;` enforcement, `i32::MIN` constant folding, dead-input elimination), custom shader expander (`#[shader(surface)]` / `#[shader(post)]` omitting `v_tint` location 4 and lowering variants cleanly), pure-Rust SPIR-V 1.6 (Vulkan 1.3) emitter, built-in structural validator (`spirv_val`: `SpirvSummary::execution_models`, `check_raptorlake_guards`, `check_custom_surface_guards`), and pure-Rust MSL 3.x emitter.
- **Unit tests:** **22/22 unit tests PASS** (`cargo test -p specula-shader`).

## B. 84-file GLSL -> `.spesh` port & pure-Rust `examen shaders` pipeline

- **Full port & GLSL retirement:** all **84** GLSL files (**26** shared modules + **58** entry stages) under `crates/specula-gpu/shaders/` ported to `.spesh`; all 84 GLSL sources and `crates/specula-gpu/shaders/build.sh` retired.
- **`tools/examen` pure-Rust shader pipeline (`examen shaders` / `examen shaders --check --external-val`):**
  - **58/58** entry stages validated cleanly by external `spirv-val.exe --target-env vulkan1.3`.
  - **58/58** entry stages emit MSL 3.x cleanly (`msl::emit_msl`).
  - **58/58** bit-for-bit `.spesh` -> `.spv` synchronization enforced by `crates/specula-gpu/tests/shader_sync.rs`.
  - **7/7** `std430` ABI push-constant and buffer-offset assertions PASS in `crates/specula-gpu/tests/shader_abi_tests.rs`.

## C. RTX 4090 Laptop GPU render parity & `intel_igpu_verified: false`

- **Pre-port `glslc` baseline parity (`crates/specula-gpu/tests/shader_parity.rs`):** **12/12** scenes covering all **58** shader stages passed on the NVIDIA GeForce RTX 4090 Laptop GPU with `diff_pixels=0`, `worst_ch_diff=0`, exact ID-buffer CRCs (`p10`, `p11`, `p12`), and **0** Vulkan validation errors.
- **Honest hardware limit (`intel_igpu_verified: false`):** no Intel RaptorLake iGPU hardware was present on this test machine. Pending Intel iGPU verification, automated SPIR-V structural guards (`check_raptorlake_guards` and `check_custom_surface_guards`) enforce the known RaptorLake invariants (no unreachable `v_tint` location-4 inputs on custom surface shaders and `DontUnroll` loop controls in GI loops).

## D. `specula-gpu` runtime hot-reload & `crates/specula` MCP integration

- **`specula-gpu` runtime API (`9/9` `shader_runtime` tests PASS):**
  - `AdapterInfo::vendor_name()` and `Gpu::system_info()` expose adapter telemetry (without spoofing unverified hardware).
  - Atomic runtime pipeline operations: `reload_builtin_shader`, `reset_builtin_shader`, `register_custom_shader`, `register_custom_surface`, `unregister_custom_shader`, `set_active_custom_surface`, and `set_active_custom_post` — hardened in Adversarial Review Round 2 so unreachable `BLENDED+TEXTURED` custom surface variants (`nvoglv64.dll` guard) and background pipeline builds settle deterministically without main-thread stalls or partial swaps.
- **`crates/specula` MCP & `.spak` export integration:**
  - New MCP tools: `shader_schema`, `shader_list`, `shader_check`, and `shader_reload` (gated by `Site::ShaderReloadBuiltin` Lead authority), plus enriched `engine_info`.
  - Project/export integration: `FileKind::Shader` for `assets/shaders/*.spesh`, `.spak` packing & `specula.licenses.v1` export checks, `write_shaders` toolkit, and non-blocking `MemoryLoader` + `Engine::offload` background shader compilation.

## E. Adversarial Review closure, honest limits & branch status

- **Two independent Adversarial Review rounds closed:**
  - **Round 1:** 11 compiler / MSL / validator findings + 6 runtime / MCP findings + 7 Challenger findings closed and covered by regression tests.
  - **Round 2:** 2 Reviewer Medium findings + 2 Challenger Critical/Medium findings closed (including `nvoglv64.dll` unreachable `BLENDED+TEXTURED` custom surface variant handling and background pipeline build settlement).
- **Honest limits & carryovers:**
  - `intel_igpu_verified: false`: Intel RaptorLake iGPU visual parity has not yet run on real Intel iGPU hardware (`check_raptorlake_guards` / `check_custom_surface_guards` hold structurally).
  - MSL emission (`58/58`) is verified cleanly by the compiler and tests; native Metal execution & live rendering remain scoped to Part 11 (renderer inner interface) and Part 13 (macOS).
- **Full merged workspace gate (`779e89c9`, `rustc 1.100.0`, RTX 4090 Laptop GPU):** single-shot `examen gate --all` **PASSED (`exit 0`, `70.9 min` cold rebuild)**: `tests` **5,819/5,819** (`19.9 min` parallel exec), `repeat-1..5` **5/5** (**0 flakes**), `slow-workers` **PASS**, `speed` **47/47** (`63 s`, zero relink), `clippy` + `clippy-linux` (`0` warnings), `build-debug` + `build-release` **PASS**.
- **Branch status:** Merged & full-gated on local `main` (`779e89c9`), ready to push to `origin/main`.
