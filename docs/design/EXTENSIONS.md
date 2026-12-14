# Design: Outside Extensions and Stability Contracts

Status: M6 Part 9 specification (`docs/design/EXTENSIONS.md`).
Related documents: [ROADMAP.md](../ROADMAP.md), [AGENTS.md](../../AGENTS.md), [MODS.md](MODS.md), [MODULES.md](MODULES.md), [SHIP.md](SHIP.md), [GAME_SYSTEMS.md](GAME_SYSTEMS.md), [AUDIO.md](AUDIO.md), [SECURITY.md](SECURITY.md), [TOOLS.md](TOOLS.md), [WRITE_POLICY.md](WRITE_POLICY.md).

## 1. The Zero-Dependency Boundary

Specula's repository enforces an unconditional zero-third-party-dependency rule ([AGENTS.md](../../AGENTS.md) rule 1, checked in CI by `crates/specula/tests/zero_dep.rs`): `Cargo.lock` lists workspace crates only — not even third-party dev-dependencies.

Third-party crates, commercial middleware, studio-specific backends, and external tools belong **on the developer's side, never in Specula**:

- A studio building a hosted game on top of Specula's library crates can depend on any third-party crate in its own workspace (for example a neural TTS SDK, a custom OAuth/OIDC verifier, a cloud asset store, or an external physics/analytics bridge) and plug an implementation into Specula's compile-time Rust extension traits.
- A studio or tool author working in Python, TypeScript, C#, Go, or shell scripts integrates out of process through Specula's **MCP Streamable HTTP** server (`specula-protocol`) or **CLI asset/mod pipelines** (`specula export`, `specula mod`, `specula run`, `specula check`).
- **Validation is never delegated to the extension.** Specula treats every plugged-in trait implementation, external tool output, and third-party artifact with the same untrusted boundary discipline it applies to agents ([SECURITY.md](SECURITY.md)): canonical relative paths, hard byte/count ceilings, UTF-8 / JSON / SPDX / CRC-32 verification, structured machine-readable error codes, and deterministic fallback or quarantine on failure.

## 2. Stability Contract Rules

All compile-time extension traits below follow one shared stability policy within a major contract version:

1. **Additive evolution.** New methods added to a trait carry a sensible default implementation; new configuration or request fields are optional with documented defaults. Removing/renaming a trait method or changing an existing required signature is a breaking change that increments the relevant API/ABI version (`ABI_VERSION`, `MOD_API_VERSION`, or schema format string).
2. **Explicit thread safety.** Traits invoked across worker or HTTP connection threads require `Send + Sync` (documented per trait below). Single-threaded simulation lookup traits omit `Sync` only when confined to the simulation tick.
3. **Structured errors, never panics.** Extension methods return typed `Result` values carrying machine-readable codes and paths. Implementations must not panic across engine or FFI boundaries; panics in modules/code mods unwind into structured failures and disable/quarantine the offending unit.
4. **Determinism tier honesty (F2).** Each trait is explicitly classified as **Simulation** (must be bit-for-bit deterministic across platforms and replays; no wall-clock time, OS randomness, or hash-randomized iteration) or **Presentation / Infrastructure** (may perform I/O, OS calls, or external network/audio work without ever mutating authoritative simulation state directly).
5. **No secret leakage.** Security-boundary extensions (`Authenticator`) must never echo raw bearer tokens, private keys, or credentials into error messages, trace events, or `SessionAuth::token_id`.

## 3. Compile-Time Rust Extension Traits

### Summary Matrix

| Trait | Crate & Source | Bounds | Determinism Tier | Built-In Implementations |
|---|---|---|---|---|
| `AudioAssets` | `specula_audio::AudioAssets` (`crates/specula-audio/src/providers.rs`) | `Send + Sync` | Presentation | `MemoryAssets`, `DirAssets` |
| `VoiceProvider` | `specula_audio::VoiceProvider` (`crates/specula-audio/src/providers.rs`) | `Send + Sync` | Presentation | `VoicePackProvider`, `BabbleProvider`, `SilentCaptionProvider`, `ChainedVoiceProvider` |
| `MusicSetProvider` | `specula_audio::MusicSetProvider` (`crates/specula-audio/src/providers.rs`) | `Send + Sync` | Presentation | `PatternMusicProvider`, `VorbisPackProvider`, `ChainedMusicSetProvider` |
| `StoryLookup` | `specula_fabula::StoryLookup` (`crates/specula-fabula/src/story.rs`) | none | **Simulation** | Abstract solver state, module/world adapters |
| `AssetSource` | `specula_pack::AssetSource` (`crates/specula-pack/src/vfs.rs`) | `Send + Sync` | Infrastructure (deterministic reads) | `LooseDir`, `PackStack` |
| `Authenticator` | `specula_protocol::Authenticator` (`crates/specula-protocol/src/auth.rs`) | `Send + Sync` | Infrastructure (security boundary) | `LoopbackOpen`, Part 9 token authenticator |
| `Module` | `specula_sdk::Module` (`crates/specula-sdk/src/module.rs`) | `Default + 'static` | **Simulation** | `games/ambulo`, `inventarium`, `facultas`, `colloquium`, `quaestio`, `fama`, `gradus`, `fabula` |
| `SandboxHost` | `specula_logic::sandbox::SandboxHost` (`crates/specula-logic/src/sandbox.rs`) | `Send` | **Simulation** (via `Cx` ABI) | `InProcessSandbox`, `WasmSandboxHost` (default), `OsProcessSandboxHost` (opt-in) |

### 3.1 `specula_audio::AudioAssets`

```rust
pub trait AudioAssets: Send + Sync {
    fn load_bytes(&self, rel_path: &str) -> Result<Option<Vec<u8>>>;
}
```

- **Contract:** Read-only loader mapping a safe relative asset path to raw bytes (`Ok(None)` when absent). Allows a downstream game to back audio providers with `PackStack`, encrypted/custom studio containers, or memory caches.
- **Engine validation:** Built-in audio providers validate paths (`is_safe_rel_path` — no `..`, leading `/`, `\`, or disallowed extensions) and enforce hard caps (`MAX_BINARY_ASSET_BYTES`, `MAX_JSON_ASSET_BYTES`) on returned buffers before decoding WAV/Ogg/JSON.

### 3.2 `specula_audio::VoiceProvider`

```rust
pub trait VoiceProvider: Send + Sync {
    fn name(&self) -> &str;
    fn resolve(&self, req: &VoiceRequest) -> Result<Option<VoiceClip>>;
}
```

- **Contract:** Resolves a `VoiceRequest` (speaker, line ID, localized caption text, BCP 47 locale, speaking manner, sample rate, optional babble profile) into a `VoiceClip` (decoded PCM + 29-bone `LipFlapEnvelope` + gain). Returning `Ok(None)` cleanly signals captions-only or fall-through to the next provider in `ChainedVoiceProvider`.
- **Use case:** Studios plug external TTS engines, platform speech APIs, or proprietary voice banks at any position in `ChainedVoiceProvider` while keeping Specula's captions-first accessibility guarantee intact ([GAME_SYSTEMS.md](GAME_SYSTEMS.md), [AUDIO.md](AUDIO.md)).
- **Determinism:** Presentation-only; voice audio and lip-flap envelopes never feed back into simulation ticks.

### 3.3 `specula_audio::MusicSetProvider`

```rust
pub trait MusicSetProvider: Send + Sync {
    fn name(&self) -> &str;
    fn open_cue(&self, cue: &MusicCue) -> Result<Box<dyn StreamSource>>;
}
```

- **Contract:** Opens a declarative `MusicCue` as a streaming `Box<dyn StreamSource>` (`Send`) compatible with `Audio::play_stream` and `Audio::crossfade`.
- **Use case:** Studios plug adaptive middleware, custom trackers, or additional codecs on their side via `ChainedMusicSetProvider`, while keeping BS.1770 loudness auditing and data-driven cue selection in `MusicSet`.
- **Determinism:** Presentation-only; stream decoding runs off the simulation tick.

### 3.4 `specula_fabula::StoryLookup`

```rust
pub trait StoryLookup {
    fn flag(&self, name: &str) -> bool;
    fn var(&self, name: &str) -> Option<i32>;
    fn beat_visited(&self, beat: &str) -> bool;
    fn quest_state(&self, quest: &str) -> Option<&str>;
    fn item_count(&self, item: &str) -> u64;
    fn reputation(&self, target: &str) -> Option<i32>;
    fn reputation_tier(&self, target: &str) -> Option<&str>;
    fn rpg_level(&self) -> Option<i32>;
    fn rpg_stat(&self, stat: &str) -> Option<i32>;
    fn has_perk(&self, perk: &str) -> bool;
}
```

- **Contract:** Decouples `specula-fabula` story guard evaluation (`Cond`) from any concrete `World`, ECS, or `specula-sdk` state layout.
- **Determinism (Simulation):** Must be pure, side-effect-free, and deterministic across platforms so live choice availability matches the 4,096-state behavioral solver and deterministic replays ([GAME_SYSTEMS.md](GAME_SYSTEMS.md)).

### 3.5 `specula_pack::AssetSource`

```rust
pub trait AssetSource: Send + Sync {
    fn read_bytes(&self, path: &str) -> Result<Vec<u8>, PackError>;
    fn read_text(&self, path: &str) -> Result<String, PackError>; // default impl
    fn exists(&self, path: &str) -> bool;
    fn list_prefix(&self, prefix: &str) -> Result<Vec<String>, PackError>;
    fn origin_of(&self, path: &str) -> Option<PackOrigin>;
}
```

- **Contract:** Unified read-only virtual filesystem used by loose dev projects (`LooseDir`) and packed/modded releases (`PackStack`).
- **Validation invariants:** Every implementation MUST validate paths with `validate_asset_path` / `validate_prefix` (canonical forward-slash UTF-8 relative paths, no traversal segments, no drive/stream colons), reject symlinks/reparse points when reading from disk, return sorted canonical paths from `list_prefix`, and report accurate `PackOrigin` provenance (`Base`, `Patch(n)`, `Mod(id)`, `Loose`).

### 3.6 `specula_protocol::Authenticator`

```rust
pub trait Authenticator: Send + Sync {
    fn authenticate(&self, authorization: Option<&str>) -> Result<SessionAuth, AuthError>;
}
```

- **Contract:** Verifies every incoming MCP HTTP request from its `Authorization` header and returns verified `SessionAuth { token_id, granted_role, bound_name }` or a structured `AuthError` (HTTP `401`/`403`).
- **Security invariants:**
  - `SessionAuth` is populated exclusively by the `Authenticator` — never from JSON-RPC parameters or client-declared roles.
  - Implementations must use OS cryptography (`bcrypt.dll`, Security.framework, etc.) or constant-time verification and **never hand-roll crypto** ([AGENTS.md](../../AGENTS.md) rule 12).
  - Raw tokens must never appear in `AuthError::message`, `SessionAuth::token_id`, logs, or traces.
  - Cross-token `resume_token` reuse is rejected by the engine's swarm session layer ([SHIP.md](SHIP.md), seam `P9-B`).
- **Use case:** Default `LoopbackOpen` keeps local loopback ergonomic; Part 9 adds per-agent bearer tokens; enterprise deployments can plug mTLS/JWT/OIDC/corporate identity providers on their side without modifying `specula-protocol` or `authority.rs` ([CLOUD_SWARMS.md](CLOUD_SWARMS.md)).

### 3.7 `specula_sdk::Module`

```rust
pub trait Module: Default + 'static {
    fn describe(&self) -> ModuleInfo;
    fn start(&self, cx: &mut Cx) -> Result<(), SdkError>;
    fn tick(&self, cx: &mut Cx) -> Result<(), SdkError>;
    fn hook(&self, cx: &mut Cx, name: &str, args: &Value) -> Result<Value, SdkError>;
    fn stop(&self, cx: &mut Cx, reason: StopReason) -> Result<(), SdkError>;
}
```

- **Contract:** Stateless, hot-reloadable deterministic gameplay module exported through `export_module!` over `ABI_VERSION = 1` (`ModuleApi` / `HostApi`), or linked statically via `ModuleCode::of::<M>()`.
- **Invariants:**
  - Every call receives a fresh `Self::default()`; all persistent state lives in `World`, `Cx::state`, and `Cx::random_*` ([MODULES.md](MODULES.md)).
  - Compiled with `panic = "unwind"` (enforced at compile time by `specula-sdk`); panics never cross the C ABI.
  - Bounded work: max 10,000 host requests/call, max 256 KiB reply, max 256 events/call; failed calls roll back `World`, state, RNG, and events atomically.
  - Floating-point rounding mode is guarded around every call (`DETERMINISM.md`).

### 3.8 `specula_logic::sandbox::SandboxHost` (Part 9 Code-Mod Execution Boundary)

Part 9 defines a uniform `SandboxHost` boundary separating the engine's mod host from the concrete sandbox backend executing trusted modules (`InProcessSandbox`) or untrusted `ModKind::Wasm` / `ModKind::Native` code mods ([MODS.md](MODS.md)):

```rust
pub trait SandboxHost: Send {
    fn backend(&self) -> SandboxBackend;
    fn isolation_label(&self) -> &'static str;
    fn call(&mut self, entry: u32, input: &Value, handler: &mut dyn Handler) -> Result<CallOutcome, SandboxError>;
    fn is_quarantined(&self) -> bool;
}
```

- **Contract:**
  - Speaks the exact same canonical `specula-sdk` `Value` wire encoding and `Handler` callback interface as `ModuleCode::call` (`DESCRIBE 1`, `START 2`, `TICK 3`, `HOOK 4`, `STOP 5`), returning `CallOutcome { status, reply, requests, fp_changed, fp_before }`.
  - `backend()` reports `SandboxBackend::{InProcess, Wasm, OsProcess}`; `isolation_label()` reports the concrete active isolation tier (`"in_process"`, `"wasm32"`, `"appcontainer"`, `"restricted_low_il"`, or `"unsupported"`).
  - Enforces hard deterministic budgets per call: fuel/instruction ceiling (`WasmSandboxHost`, including host-import byte-metered fuel), memory limit, request count cap (`<= 10_000`), and message byte cap (`<= 256 KiB` value payload).
  - Converts every guest VM trap (`OutOfFuel`, `MemoryOutOfBounds`, `Unreachable`, `too_many_requests`, `request_too_large`), IPC timeout, protocol error, or worker crash into `Err(SandboxError)` and marks `is_quarantined() == true` so subsequent calls are refused immediately without crashing or corrupting engine state.
  - Built-in Part 9 backends: `InProcessSandbox` (trusted first-party/sealed modules), `WasmSandboxHost` (`specula-wasm`, default for `allow_code_mods: true`), and `OsProcessSandboxHost` (Windows `specula-mod-host` AppContainer or Restricted Token + Low-IL + `JobObject` worker, opt-in for `allow_native_code_mods: true`). Downstream platforms or studios can supply alternative `SandboxHost` backends behind `Box<dyn SandboxHost>` without changing `World` or `ModPolicy`.

## 4. Out-of-Process External Bridges

Most external tooling should **not** link Specula's Rust crates at all. Specula provides two first-class out-of-process integration surfaces that work in any programming language and survive engine upgrades with zero recompilation:

### 4.1 MCP Streamable HTTP Tools (`specula-protocol`)

- **Transport:** JSON-RPC 2.0 over HTTP/1.1 Streamable HTTP (`POST /mcp`, loopback by default; remote binds require per-agent auth tokens and OS TLS per [AGENTS.md](../../AGENTS.md) rule 12).
- **Discovery & bounds:** Every tool exposes a JSON Schema with explicit argument limits and response ceilings ([TOOLS.md](TOOLS.md)). External orchestrators, IDE extensions, automated QA harnesses, and multi-vendor AI agents interact strictly through these documented tools (`world_*`, `model_*`, `project_*`, `playtest_*`, `logic_*`, `mod_*`, `security_*`).
- **Governance:** Every call passes through `Authenticator`, operator authority grants (`--owner`, `--lead`, `--reviewer`), path claims/leases, single-commit-per-call `write_policy` ([WRITE_POLICY.md](WRITE_POLICY.md)), and the input-integrity monitor ([SECURITY.md](SECURITY.md)). Blocking work runs off the engine thread (`Engine::offload` / `Engine::step_job`).

### 4.2 CLI External Asset Pipeline & `.spak` Validators

External DCC tools, audio pipelines, compilers, and CI systems produce plain files and invoke Specula's CLI commands as strict validators and packers:

| Stage | External tool outputs | Specula CLI gate | What Specula validates |
|---|---|---|---|
| Authoring & asset import | `.glb`, `.png`, `.ogg`, `.wav`, JSON/TOML recipes, `licenses.json` | `specula export --check` | Zero-bypass `specula.licenses.v1` coverage, SPDX expressions, `game.json` schema + `mods` policy, path confinement, pack dry-run preview. |
| Release packaging | Project tree + `licenses.json` | `specula export --out <dir>` | Deterministic `.spak` build, CRC-32 + OS SHA-256 seal, `LICENSES.txt`, `release.json` with `mods` policy, output hygiene (no `.rs`/cache/trace). |
| Mod authoring & packaging | Mod staging directory (`mod.json` + assets / `.wasm` / native lib) | `specula mod pack <dir> --out <mod.spak>` | `specula.mod.v1` schema, SPDX license expression, canonical `entry` presence, symlink/reparse refusal, deterministic `.spak` archive. |
| Mod CI verification | Pre-built `.spak` mod archives + `mods.json` | `specula mod check` / `specula mod list` | Full archive CRC-32 verification, `mod.json` bounds & schema, deterministic `resolve_load_order` against target `ModPolicy`, conflict/cycle quarantine report. |
| Automated headless verification | Input scripts & `game.json` | `specula run` / `specula check` | Deterministic tick-by-tick simulation replay with structured JSON stdout and exit codes. |

Every CLI command emits machine-readable JSON on stdout and a deterministic exit code, so external build systems never scrape human prose.

## 5. Choosing the Right Extension Mechanism

| Goal | Recommended Mechanism | Why |
|---|---|---|
| Override assets, recipes, strings, UI, biomes, music sets | **Data mod** (`kind: "data"`, [MODS.md](MODS.md)) | Zero code execution, deterministic VFS layer, safe on every platform. |
| Add community gameplay rules/mutators to a moddable game | **WASM code mod** (`kind: "wasm"`, `specula-wasm`) | Portable, fuel-metered, deterministic, zero ambient OS access. |
| High-throughput native mod where developer explicitly opts in | **Native code mod** (`kind: "native"`, `specula-mod-host`) | Out-of-process OS sandbox with crash isolation; explicit developer opt-in required. |
| First-party game logic inside a project | **Game module** (`specula_sdk::Module`, [MODULES.md](MODULES.md)) | Hot-reloadable, owner/lead-reviewed, statically linkable on restricted platforms. |
| Plug third-party Rust crates (TTS, OAuth, custom store/audio) | **Compile-time Rust extension traits** (Section 3) | Keeps third-party crates strictly on the developer's side; Specula stays zero-dep. |
| External editors, DCC exporters, CI pipelines, agent swarms | **MCP Streamable HTTP or CLI pipeline** (Section 4) | Language-agnostic, process-isolated, validated at the engine boundary. |
