# Design: Mods (`specula.mod.v1`, Layered VFS, and Dual Code-Mod Sandboxes)

Status: M6 Part 9 specification and implementation (`crates/specula-pack/src/{mods.rs, vfs.rs}`, `crates/specula-wasm/`, `crates/specula-sys/src/sandbox.rs`, `crates/specula-logic/src/{sandbox.rs, bin/specula_mod_host.rs}`, `crates/specula-ludus/src/game.rs`, `crates/specula/src/{pack_source.rs, mods.rs, export.rs}`, `crates/specula-player/src/main.rs`).
Related documents: [ROADMAP.md](../ROADMAP.md), [SHIP.md](SHIP.md), [MODULES.md](MODULES.md), [EXTENSIONS.md](EXTENSIONS.md), [SECURITY.md](SECURITY.md), [DETERMINISM.md](DETERMINISM.md), [AGENTS.md](../../AGENTS.md).

## 1. Core Principles

1. **Opt-in per game, disabled by default.** Whether a shipped game accepts mods — and whether it permits sandboxed code mods or OS-isolated native code mods — is exclusively the game developer's choice in `game.json`, propagated into `release.json` at export time.
2. **Untrusted by default.** Every mod archive (`.spak`), manifest (`mod.json`), load-order file (`mods.json`), and code-mod payload is validated from scratch before activation. A malformed, incompatible, conflicting, or crashing mod is quarantined cleanly and never breaks base-game startup.
3. **Zero third-party dependencies.** All mod packaging, manifest validation, deterministic resolution, layered VFS overrides, and WebAssembly sandboxing live in std-only workspace crates (see [AGENTS.md](../../AGENTS.md) rule 1).
4. **Deterministic load order and replay (F2).** Active mod order and conflict resolution depend solely on validated manifests, `mods.json`, and `ModPolicy` — never on filesystem directory-listing order or wall-clock timestamps.
5. **Data mods first; dual sandboxes for code mods.** Asset/data mods need zero executable code. When a game opts into code mods (`allow_code_mods: true`), the default sandbox is the portable, deterministic `specula-wasm` interpreter. Native code mods require a second, explicit opt-in (`allow_native_code_mods: true`) and execute strictly inside an OS-isolated out-of-process worker (`specula-mod-host`).

## 2. Opt-In Policy (`game.json` and `release.json`)

Every game declares its modding policy in `game.json` (`specula_ludus::ModsPolicy`) under the optional `"mods"` object. Omitting `"mods"` keeps every flag disabled and preserves 100% compatibility with existing game files.

```json
{
  "format": "specula.game.v1",
  "title": "Hold the Gate",
  "mods": {
    "enabled": true,
    "allow_code_mods": true,
    "allow_native_code_mods": false,
    "mod_api_version": 1
  }
}
```

### Policy fields and defaults

| Field | Type | Default | Meaning |
|---|---|---|---|
| `enabled` | `bool` | `false` | Master switch for mod discovery and mounting. When `false`, every mod is rejected (`mods_disabled`). |
| `allow_code_mods` | `bool` | `false` | Permits `kind: "wasm"` code mods inside the `specula-wasm` interpreter. |
| `allow_native_code_mods` | `bool` | `false` | Separate explicit opt-in permitting `kind: "native"` code mods inside the OS-sandboxed `specula-mod-host` worker. |
| `mod_api_version` | `u32` (`>= 1`) | `1` | Modding API contract version required from every active mod. |

### Author-time validation (`specula-ludus`) and runtime enforcement (`specula-pack`)

- `GameFile::from_json` and `specula_pack::ModPolicy::from_json` both reject unknown keys inside `"mods"` and refuse inconsistent flag hierarchies at validation/load time (`specula-ludus`: `code = "bad_mods_policy"`; `specula-pack`: `PackError::InvalidEntry`):
  - `allow_code_mods: true` while `enabled: false` is refused (`at = "mods.allow_code_mods"`).
  - `allow_native_code_mods: true` while `enabled: false` or `allow_code_mods: false` is refused (`at = "mods.allow_native_code_mods"`).
- `specula export` propagates `GameFile::mods` (or `ModsPolicy::default()` for hosted projects without `game.json`) into `release.json` as `"mods": { ... }` alongside the top-level `"mod_api_version"` stamped from `mods.mod_api_version`.
- At runtime, `specula_pack::ModPolicy::permits(ModKind)` enforces the full hierarchy defensively:

| `enabled` | `allow_code_mods` | `allow_native_code_mods` | `Data` | `Wasm` | `Native` |
|---|---|---|---|---|---|
| `false` | any | any | refused | refused | refused |
| `true` | `false` | any | allowed | refused | refused |
| `true` | `true` | `false` | allowed | allowed | refused |
| `true` | `true` | `true` | allowed | allowed | allowed |

## 3. Mod Manifest Schema (`specula.mod.v1`, `mod.json`)

Every mod archive is a standard deterministic SPAK v1 `.spak` file (see [SHIP.md](SHIP.md)) containing a root `mod.json` entry (`MOD_MANIFEST_PATH = "mod.json"`).

### Hard bounds

| Constant | Value | Enforcement |
|---|---|---|
| `MOD_MANIFEST_FORMAT` | `"specula.mod.v1"` | Exact match required. |
| `MOD_API_VERSION` | `1` | Checked against policy `mod_api_version`. |
| `MAX_MODS` | `128` | Hard cap on active mods per session. |
| `MAX_MOD_MANIFEST_BYTES` | `64 KiB` (`65_536`) | Checked on disk metadata and SPAK TOC `raw_len` before reading/inflating. |
| `MAX_MOD_DEPENDS` | `32` | Hard cap on `depends` list length. |
| `MAX_MOD_CONFLICTS` | `32` | Hard cap on `conflicts` list length. |

### Fields

Unknown keys are rejected strictly by name.

| Field | Required | Rules |
|---|---|---|
| `format` | yes | Must equal `"specula.mod.v1"`. |
| `id` | yes | `[a-z0-9][a-z0-9_-]{0,47}` (1..=48 ASCII bytes, starting with lowercase letter or digit). |
| `name` | yes | Non-blank UTF-8 string, 1..=128 chars, no control characters. |
| `version` | yes | Non-blank UTF-8 string, 1..=32 chars, no control characters (e.g. SemVer `"1.0.0"`). |
| `mod_api_version` | yes | Whole integer `>= 1`. Parsed for any `>= 1` so newer mods fail cleanly with `api_mismatch` during resolution. |
| `kind` | yes | `"data"`, `"wasm"`, or `"native"`. |
| `depends` | no (default `[]`) | At most 32 unique valid mod IDs; self-dependency is forbidden; cannot overlap `conflicts`. |
| `conflicts` | no (default `[]`) | At most 32 unique valid mod IDs; self-conflict is forbidden; cannot overlap `depends`. |
| `entry` | conditional | Canonical relative asset path (`validate_asset_path`). Must be absent/`null` for `"data"`, required and ending in `.wasm` for `"wasm"`, required for `"native"`. |
| `author` | no | Non-blank UTF-8 string, 1..=128 chars, no control characters. |
| `license` | no | Valid SPDX expression (1..=256 chars) verified via `specula_pack::validate_spdx_expression`. |
| `description` | no | Non-blank UTF-8 string, 1..=512 chars (newlines allowed, other control chars forbidden). |
| `sha256` | no | 64 ASCII hex characters (normalized to lowercase). |

### Examples

Data mod (`mod.json`):

```json
{
  "format": "specula.mod.v1",
  "id": "winter_palette",
  "name": "Winter Palette",
  "version": "1.0.0",
  "mod_api_version": 1,
  "kind": "data",
  "depends": [],
  "conflicts": ["desert_palette"],
  "author": "Community Author",
  "license": "CC-BY-4.0",
  "description": "Overrides biome themes and prop recipes with frost variants."
}
```

WASM code mod (`mod.json`):

```json
{
  "format": "specula.mod.v1",
  "id": "endless_waves",
  "name": "Endless Waves",
  "version": "0.4.0",
  "mod_api_version": 1,
  "kind": "wasm",
  "depends": ["winter_palette"],
  "conflicts": [],
  "entry": "code/endless_waves.wasm",
  "author": "Community Author",
  "license": "MIT OR Apache-2.0"
}
```

## 4. Load-Order Configuration (`specula.mods_order.v1`, `mods.json`)

Operators and players control mod enablement and tie-break priority with an optional `mods.json` file alongside the mods directory:

```json
{
  "format": "specula.mods_order.v1",
  "enabled": ["winter_palette", "endless_waves"],
  "priority": ["winter_palette", "endless_waves"]
}
```

- `format`: must equal `"specula.mods_order.v1"`. Unknown keys are rejected.
- `enabled`: optional array of up to `MAX_MODS` unique valid mod IDs. When omitted or `null`, every discovered mod is eligible. When present (including `[]`), only listed IDs are eligible; unlisted mods are rejected with `disabled_by_config`.
- `priority`: optional array of up to `MAX_MODS` unique valid mod IDs. Earlier index means **higher priority** (smaller rank `(priority_index, id)`): used both to pick the winner in explicit `conflicts` and to break ties in topological sort. Unlisted IDs rank after all listed IDs (`usize::MAX`) and sort by ASCII lexicographic `id`.

## 5. Deterministic Load-Order Resolution (`resolve_load_order`)

`specula_pack::resolve_load_order(manifests, order, policy) -> ModPlan` produces `{ active, rejected }` and is strictly invariant under any permutation of `manifests`:

1. **Duplicate ID quarantine (`duplicate_id`)**: If two or more manifests declare the same `id`, **all** copies of that `id` are quarantined so directory-listing order never silently chooses a winner.
2. **Structural re-validation (`invalid_manifest`)**: Every unique manifest is checked against `ModManifest::validate()`.
3. **Policy, config, and version filtering**:
   - `!policy.enabled` rejects every candidate with `mods_disabled`.
   - `order.enabled == Some(list)` rejects unlisted candidates with `disabled_by_config`.
   - `!policy.permits(kind)` rejects WASM/Native when `!allow_code_mods` (`code_mods_disabled`) or Native when `!allow_native_code_mods` (`native_code_mods_disabled`).
   - `mod_api_version != policy.mod_api_version` rejects with `api_mismatch`.
   - Candidates exceeding `MAX_MODS` are truncated deterministically by `(priority_rank, id)`.
4. **Pre-conflict dependency & cycle pruning**:
   - Iterative fixpoint removes any mod whose dependency is missing or rejected (`missing_dependency`, cascading).
   - Kahn's algorithm detects dependency cycles. Strictly downstream dependents of a cycle are rejected with `missing_dependency`; true cycle participants are quarantined with `dependency_cycle`. Independent acyclic mods survive untouched.
   - Running this step before conflict resolution guarantees a broken or cyclic mod never displaces a healthy conflicting mod.
5. **Bidirectional explicit conflict resolution (`conflict`)**:
   - An undirected conflict edge `{A, B}` exists whenever `A.conflicts` contains `B` **or** `B.conflicts` contains `A`.
   - Surviving candidates are visited in strict ascending `(priority_rank, id)` order. If a candidate conflicts with any already-accepted mod, the lower-priority candidate is rejected with `conflict` (naming the winning mod ID); otherwise it is accepted.
6. **Post-conflict cascading dependency pruning**:
   - Any mod depending on a mod rejected in step 5 is rejected with `missing_dependency`.
7. **Final topological sort (Kahn's algorithm)**:
   - Uses a `BTreeSet<(usize, String)>` ready queue keyed by `(priority_rank, id)` so every dependency appears strictly before all of its dependents and independent mods order deterministically by `priority` index then ASCII `id`.
   - `ModPlan::rejected` is sorted deterministically by `(id, code)`.

### Rejection code table

| `ModRejection::code` | Trigger |
|---|---|
| `mods_disabled` | `policy.enabled == false`. |
| `disabled_by_config` | `mods.json` specifies `enabled: [...]` and omits this mod's `id`. |
| `code_mods_disabled` | `kind` is `wasm` or `native` while `policy.allow_code_mods == false`. |
| `native_code_mods_disabled` | `kind` is `native` while `allow_code_mods == true` and `allow_native_code_mods == false`. |
| `api_mismatch` | `manifest.mod_api_version != policy.mod_api_version`. |
| `duplicate_id` | Two or more manifests declare the same `id` (all copies quarantined). |
| `invalid_manifest` | Manifest fails structural validation or exceeds `MAX_MODS`. |
| `missing_dependency` | Required dependency is absent or was rejected/quarantined (cascading). |
| `dependency_cycle` | Mod participates in a dependency cycle. |
| `conflict` | Bidirectional `conflicts` edge against a higher-priority active mod. |

## 6. VFS Layering (`PackOrigin::Mod`) and `mod_conflicts()`

Active mods mount on top of the shipped release packs inside `specula_pack::PackStack` (seam `P9-A` from [SHIP.md](SHIP.md)):

```
Base (base.spak)
  -> Patch(1), Patch(2), ... (official sealed patches)
  -> Mod(active[0].id)
  -> Mod(active[1].id)
  -> ...
  -> Mod(active[k-1].id)   (highest VFS precedence)
```

- Every dependency precedes its dependents in `active`, so a dependent mod naturally overrides assets provided by its base mod.
- Root `mod.json` manifests inside `PackOrigin::Mod(_)` layers are skipped case-insensitively by `PackStack::push`, `history_of()`, `overrides()`, and `mod_conflicts()`, so mod manifests never enter the game's visible VFS asset table, shadow each other, or emit spurious conflicts.
- A mod pack may include SPAK `Tombstone` entries (`FLAG_DELTA`) to hide lower-layer assets cleanly, and a higher mod layer may restore a tombstoned path with a `Put`. Reserved engine/release files (`game.json`, `release.json`, `licenses.json`, `mods.json`, with or without an `assets/` prefix, case-insensitively) as well as non-canonical `MOD.JSON` or tombstoned `mod.json` entries may never be overridden or tombstoned by any mod (`validate_mod_reader` rejects both `Put` and `Tombstone` entries targeting them).
- **Hard conflicts vs soft asset overlaps**:
  - `ModManifest::conflicts` declares hard mutual exclusion enforced before mounting (`resolve_load_order`, `code = "conflict"`).
  - `PackStack::mod_conflicts()` reports soft asset-path overlaps across active `PackOrigin::Mod(_)` layers (every canonical asset path touched by 2+ active mods, excluding `mod.json`, listing participating mod IDs in ascending mount order and the final winning `PackOrigin`). `PackStack::overrides()` reports every cross-layer replacement, tombstone, and restoration across `Base`, `Patch`, and `Mod`.

## 7. Pre-Activation Validation, Quarantine, and `--no-mods` Safe Mode

Before any mod archive is mounted or executed:

1. **Filesystem confinement**: `pack_mod_dir`, `inspect_mod_pack`, and `pack_source` check `symlink_metadata` and reject symlinks and Windows NTFS reparse points / directory junctions on the source directory, `mod.json`, every walked file, `mods/`, and every `.spak` archive. `pack_mod_dir` also refuses to write the output `.spak` inside its own source directory, and `specula mod pack` validates all mod assets in memory before writing the output file so failed builds leave no invalid `.spak` behind.
2. **Archive integrity**: `PackReader::open` validates the 40-byte SPAK v1 header, TOC bounds, TOC CRC-32, canonical paths, strict lexicographic order, entry count cap, and payload non-overlap. `specula mod check` additionally runs `PackReader::verify_all()` (verifying every entry's inflate bounds and CRC-32) and verifies `manifest.sha256` on code mods when OS SHA-256 is supported.
3. **Bounded manifest, asset, & code-mod validation**: `inspect_mod_pack` enforces `raw_len <= MAX_MOD_MANIFEST_BYTES` before inflating `mod.json`, validates the parsed `ModManifest`, and confirms `entry` exists as a `Put` entry inside the archive whenever `kind != ModKind::Data`. `validate_mod_reader` rejects any `Put` or `Tombstone` targeting reserved engine/release files (`game.json`, `release.json`, `licenses.json`, `mods.json`, with or without `assets/`, case-insensitively), non-canonical `MOD.JSON`, or tombstoned `mod.json`, and enforces per-JSON-entry (`4 MiB`) and cumulative (`64 MiB`) uncompressed byte caps before inflating or parsing JSON/Fabula assets (matched case-insensitively). Before inflating any code-mod binary, `pack_source` and `specula mod check` enforce TOC `raw_len` ceilings (`MAX_WASM_MOD_BYTES = 16 MiB`, `MAX_NATIVE_MOD_BYTES = 64 MiB`, `MAX_TOTAL_CODE_MOD_BYTES = 128 MiB` cumulative). On platforms where `specula_sys::digest::sha256` returns `unsupported` (non-Windows until Part 13), `CodeModEntry.sha256` is reported as `None` (never echoing an unverified `manifest.sha256` as verified; SPAK CRC-32 is still enforced).
4. **Atomic pre-mount quarantine**: Any `.spak` that fails inspection, resolution, asset validation, or runtime code-mod activation (`DESCRIBE` / `START` in `specula-player`) is recorded in `quarantined` (cascading to its dependents) and **never** has its data layers mounted onto the live `PackStack` or ticked. Base-game launch proceeds cleanly without crashing.
5. **`--no-mods` safe mode**: Passing `--no-mods` to `specula` or `specula-player` bypasses all mod discovery, mounting, and code-mod hosts for deterministic troubleshooting and crash recovery.

## 8. CLI and MCP Tool Surface

### CLI commands

| Command | Behavior |
|---|---|
| `specula mod pack DIR --out FILE.spak` | Validates `DIR/mod.json` (and `entry` when `kind != data`), rejects symlinks/reparse points, builds and validates mod assets in memory (`validate_mod_reader`) before writing `FILE.spak`, and prints structured JSON with manifest + `PackStats` (leaving no output file on failure). |
| `specula mod check FILE.spak` | Runs `inspect_mod_pack`, `PackReader::verify_all()` (CRC-32 on every entry), `validate_mod_reader`, `manifest.sha256` verification (when OS SHA-256 is supported), and `WasmSandboxHost` ABI/import validation for WASM mods, returning structured JSON diagnostics without activating anything. |
| `specula mod list [DIR] [--no-mods]` (also `--dir DIR`) | Resolves and validates `DIR/mods/` against `release.json`'s `ModPolicy` (falling back to `game.json` when `release.json` is absent, or `ModPolicy::default()` when neither exists) and `--no-mods`, returning structured JSON with `{ policy, safe_mode, active, quarantined, code_mods }` and counts. |

### MCP tools (dev/editor server)

| Tool | Access | Behavior |
|---|---|---|
| `mod_list` | read-only | Returns the active `ModPolicy`, `safe_mode`, active mods in exact mount order (`id`, `name`, `version`, `kind`, `file`, `asset_count`, `manifest`), `code_mods`, and `quarantined` mods with machine-readable `code` and `message`. |
| `mod_conflicts` | read-only | Returns both asset-level `PackStack::mod_conflicts()` under `"conflicts"` (`path`, `mods` in mount order, `winner`, excluding `mod.json`) and manifest-level declared-conflict rejections (`code = "conflict"`) under `"declared_conflicts"`. |

## 9. Dual Code-Mod Sandboxes (`SandboxHost`)

Untrusted code mods never execute in-process as raw `LoadLibrary` DLLs (trusted owner/lead game modules remain governed by [MODULES.md](MODULES.md) and [AUTHORITY.md](AUTHORITY.md)). Code mods run behind the unified `specula_logic::sandbox::SandboxHost` execution boundary ([EXTENSIONS.md](EXTENSIONS.md)) speaking the same canonical `specula-sdk` `Value` request/reply ABI (`describe`, `start`, `tick`, `hook`, `stop`):

### Tier 1 (Default): `specula-wasm` deterministic WASM interpreter (`allow_code_mods: true`)

- **Target**: `wasm32` binaries stored at `manifest.entry` (`*.wasm`) inside the mod `.spak`.
- **Isolation (`isolation_label() == "wasm32"`)**: Zero-dependency `#![forbid(unsafe_code)]` Rust interpreter; linear memory is bounds-checked and capped (`max_memory_pages`); the only host imports exposed to the guest are `specula::host_request` and `specula::host_reply` — zero filesystem, zero sockets, zero syscalls, zero threads, zero wall clock, zero host memory pointers. Re-entrant guest allocations (`specula_wasm_alloc`) run under `NoHost` so they cannot recurse into host imports.
- **Determinism & metering**: Bit-exact canonical IEEE-754 floats, `fpenv::check_and_restore()` guard around every call, deterministic fuel metering per instruction and per host import (`64 + ceil(len / 64)`), `start` function fuel capped at `default_fuel.min(DEFAULT_START_FUEL)`, hard request count cap (`10_000`), and `256 KiB` request/reply byte cap. Any VM trap (`OutOfFuel`, `MemoryOutOfBounds`, `Unreachable`, `too_many_requests`, `request_too_large`, etc.) immediately returns `Err(SandboxError)` and permanently quarantines the `WasmSandboxHost`.
- **Portability**: Runs identically across Windows, macOS, Linux, and future mobile targets (F6).

### Tier 2 (Explicit opt-in): `specula-mod-host` OS-sandboxed native worker (`allow_native_code_mods: true`)

- **Target**: Pre-compiled native shared library stored at `manifest.entry` inside the mod `.spak`, verified by CRC-32 + OS SHA-256, staged under an unpredictable CSPRNG filename (`<id>-<pid>-<seq>-<128-bit OS random hex>.dll`, symlink/reparse refused) inside a unique per-run staging directory, loaded only inside a dedicated child worker process (`specula-mod-host`), and removed cleanly on drop.
- **Windows containment (Part 9)**:
  - Launches `specula-mod-host` suspended inside a Windows **AppContainer** (`isolation_label() == "appcontainer"`) when supported and the release folder grants `ALL APPLICATION PACKAGES` read/execute ACLs, or falls back to **Restricted Token (`DISABLE_MAX_PRIVILEGE`) + Low Integrity Level (`S-1-16-4096`)** (`isolation_label() == "restricted_low_il"`) unless `SandboxLimits::require_appcontainer` is `true`. `specula-mod-host` emits `TAG_BOOT` at the very top of `main()` before parsing args or touching any untrusted DLL; fallback to `RestrictedLowIl` is permitted **only** when the process fails before `TAG_BOOT` (OS loader ACL rejection) — never after `TAG_BOOT`, preventing an untrusted `DllMain` from forcing a self-downgrade.
  - Attaches the suspended worker to a `specula_sys::job::JobObject` (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`, active process limit = `1` to block child spawning, committed memory ceiling, `JobObjectBasicUIRestrictions`) before resuming the main thread.
  - Communicates strictly over anonymous length-prefixed binary stdin/stdout pipes (`MAX_FRAME_BYTES = MAX_REPLY_BYTES + 64`, carrying full `256 KiB` `Value` payloads plus framing headers) with dedicated background reader and writer threads so both reads and `> 4 KiB` stdin writes honor `call_timeout` strictly without deadlocking; host enforces `10_000`-request cap, authoritative request accounting, reply decode validation, and frame size caps, terminating the entire JobObject and quarantining the host on any violation, timeout, or crash.
- **Honest `AppContainer` vs `RestrictedLowIl` security comparison**:

| Isolation tier (`isolation_label()`) | Write-up / host file writes | Child process spawn (`max_processes = 1`) | Memory OOM & UI/clipboard hijack | Outbound network | Ambient reads of user/world-readable files |
|---|---|---|---|---|---|
| `wasm32` (`specula-wasm`, **default**) | **Blocked** (zero syscalls) | **Blocked** (zero syscalls) | **Blocked** (memory/fuel caps, no UI) | **Blocked** (zero sockets) | **Blocked** (zero filesystem) |
| `appcontainer` (Windows zero-capability AppContainer + JobObject) | **Blocked** | **Blocked** | **Blocked** | **Blocked** (no network capabilities) | **Blocked** (except explicit `ALL APPLICATION PACKAGES` ACLs) |
| `restricted_low_il` (Windows Restricted Token + Low-IL + JobObject fallback) | **Blocked** (MIC `NO_WRITE_UP` blocks Medium/High IL writes) | **Blocked** (JobObject limit = 1) | **Blocked** (JobObject memory + UI restrictions) | **NOT blocked** | **NOT blocked** |

  Because `restricted_low_il` does **not** block outbound network connections or ambient reads, `specula-wasm` (`allow_native_code_mods: false`) is the default sandbox for all untrusted code mods. Operators who opt into native code mods and require network/read isolation must set `SandboxLimits::require_appcontainer = true` on a release folder with `ALL APPLICATION PACKAGES` read/execute permissions.
- **Crash isolation**: A segfault, abort, hang, request-cap overflow, or OOM inside a native code mod terminates only the worker JobObject, marks the `OsProcessSandboxHost` permanently quarantined, and keeps the engine/player running.

### `specula-player` startup lifecycle note

In Part 9, `specula-player` discovers, resolves, validates, and activates permitted code mods (`DESCRIBE` + `START`) inside their sandboxes **before** mounting any mod `.spak` data layers onto the live `PackStack`, guaranteeing that a failing or trapping code mod (and any mod depending on it) is quarantined cleanly and leaves zero data overrides in the running game. Per-tick live world-host loop wiring of active sandboxed code mods into `specula::shell::Shell` is tracked as the next step.

### Trust boundary summary

| Mechanism | Policy gate | Execution boundary | Ambient OS access |
|---|---|---|---|
| Trusted game module (`game.json` `modules`) | Operator `--owner`/`--lead` or signed release | In-process `cdylib` ([MODULES.md](MODULES.md)) | Full process rights (trusted code) |
| Data mod (`kind: "data"`) | `mods.enabled: true` | Read-only `PackStack` VFS layer (reserved root files blocked) | None (data only) |
| WASM code mod (`kind: "wasm"`) | `mods.enabled && allow_code_mods` | In-process `specula-wasm` interpreter (`wasm32`) | None (zero syscalls; `Cx` imports only, fuel-metered) |
| Native code mod (`kind: "native"`) | `mods.enabled && allow_code_mods && allow_native_code_mods` | Out-of-process `specula-mod-host` (`appcontainer` or `restricted_low_il`) | `appcontainer`: zero-capability AppContainer + JobObject; `restricted_low_il`: blocks write-up/child-spawn/OOM/UI-hijack only (does NOT block network or ambient reads) |

## 10. Part 13 macOS / Linux Carryover Table

Every crate compiles cleanly on non-Windows (`#[cfg(windows)]` with structured `unsupported` errors elsewhere, per [AGENTS.md](../../AGENTS.md) rule 4). The table below tracks exact platform coverage across Part 9 and Part 13 ([MACOS.md](MACOS.md), [LINUX.md](LINUX.md)):

| Capability | Windows (Part 9) | macOS (Part 13) | Linux (Part 13 / Linux track) |
|---|---|---|---|
| `specula.mod.v1` / `mods.json` / `resolve_load_order` | Full (pure Rust) | Full (pure Rust, today) | Full (pure Rust, today) |
| `PackStack` `PackOrigin::Mod` + `mod_conflicts()` | Full (pure Rust) | Full (pure Rust, today) | Full (pure Rust, today) |
| `pack_mod_dir` / `inspect_mod_pack` symlink & reparse guards | Symlink + NTFS reparse point | Symlink (POSIX `symlink_metadata`, today) | Symlink (POSIX `symlink_metadata`, today) |
| `specula-wasm` code-mod sandbox | Full (zero-dep Rust interpreter) | Full (same pure Rust interpreter) | Full (same pure Rust interpreter) |
| OS SHA-256 pack seals & code-mod digests (`specula_sys::digest`) | Windows CNG `bcrypt.dll` | Carryover: CommonCrypto / Security.framework (`UnsupportedPlatform` / `CodeModEntry.sha256 = None` today) | Carryover: OS/kernel crypto policy (`UnsupportedPlatform` / `CodeModEntry.sha256 = None` today) |
| `specula-mod-host` OS sandbox (`allow_native_code_mods`) | AppContainer / Restricted Token + Low-IL + `JobObject` | Carryover: macOS Seatbelt / App Sandbox profile + `setrlimit` (`unsupported` today) | Carryover: user/mount/net/PID namespaces + `seccomp-bpf` + `setrlimit` (`unsupported` today) |
| Native dynamic loader (`specula_sys::dynlib`) | `LoadLibraryExW` (`LOAD_LIBRARY_SEARCH_SYSTEM32` / `open_path`) | Carryover: `dlopen` (`RTLD_LOCAL \| RTLD_NOW`) | Carryover: `dlopen` (`RTLD_LOCAL \| RTLD_NOW`) |
