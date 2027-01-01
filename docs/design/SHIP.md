# Shipping a Specula game (M6 Part 8)

How a Specula project leaves the editor and ships as a standalone, stripped, licence-verified release
bundle with zero third-party dependencies. Covers `specula-pack`, `specula export`, stripped builds
(`specula-player` and hosted `--no-default-features` games), `specula-steam`, shipping settings,
scrubbed standalone crash reports, headless soak tests, Steam Deck pre-flight checks, and the four
Part 9 seams (`P9-A`..`P9-D`).

## 1. Asset packs (`specula-pack`, `.spak` v1) and licence gate

### Binary layout (`SPAK\0\x01\0\0`)

Every shipped project bundles its assets into a deterministic, little-endian `.spak` v1 archive
(zero timestamps, canonical UTF-8 lexicographic path order):

- **Header (40 bytes):** `magic` (`SPAK\0\x01\0\0`), `flags` (`FLAG_DELTA = 1 << 0`; unknown bits
  refused), `entry_count` (`<= 65,536`), `toc_offset`, `toc_len` (`<= 80 MiB`), `toc_crc32` (IEEE
  CRC-32 over raw TOC bytes), `reserved` (must be `0`).
- **Payload blobs:** concatenated in canonical path order. Pre-compressed formats (`.png`, `.ogg`,
  `.glb`, `.jpg`, `.jpeg`) and incompressible entries are stored verbatim (`Stored`); compressible
  entries use raw RFC 1951 DEFLATE (`specula_core::deflate`) only when strictly smaller.
- **Table of Contents (at EOF):** sorted records carrying `path`, `op` (`Put = 0`, `Tombstone = 1`),
  `compression` (`Stored = 0`, `Deflate = 1`), `offset`, `packed_len`, `raw_len` (`<= 256 MiB`),
  and `raw_crc32`.
- **Hostile-input hardening:** `PackReader::open` validates magic, flags, reserved bytes, exact
  `toc_offset + toc_len == file_len`, TOC CRC-32, strict lexicographic ordering, zero duplicates,
  canonical relative paths (no `..`, `\`, `:`, NUL, or control chars), and non-overlapping payload
  spans before serving any entry. Reads inflate with `decompress_with_limit(raw_len)` and verify
  `raw_crc32` on every entry.
- **OS SHA-256 pack seals:** `seal_pack` / `verify_seal` call `specula_sys::digest::sha256`
  (Windows CNG `bcrypt.dll`, never hand-rolled crypto, AGENTS rule 12). Platforms without an OS
  SHA-256 backend honestly return `SealStatus::UnsupportedPlatform`.
- **Symlink / NTFS junction confinement:** `walk_shippable_files` and `LooseDir` reject symlinks
  and Windows NTFS reparse points (`FILE_ATTRIBUTE_REPARSE_POINT`) at every path segment.

### Layered VFS (`AssetSource` / `PackStack`, seam `P9-A`)

`specula_pack::AssetSource` provides one read-only VFS interface for both dev loose folders
(`LooseDir`) and packed releases (`PackStack`):

- Layers mount in ascending precedence: `PackOrigin::Base` -> `PackOrigin::Patch(1..)` ->
  `PackOrigin::Mod(name)` -> `PackOrigin::Loose`.
- Higher `Put` entries replace lower layers; `Tombstone` entries hide lower layers unless a higher
  layer restores the path.
- `PackStack::overrides()` and `PackStack::mod_conflicts()` expose deterministic cross-layer
  override and multi-mod conflict diagnostics for Part 9 mod tooling.

### Zero-bypass licence enforcement (`specula.licenses.v1`)

Every exported project must carry a `licenses.json` (`format = "specula.licenses.v1"`) declaring
SPDX licence expression, non-blank `author`, non-blank `source`, `generated_by_engine`, and optional
`notice` for every shippable file (exact `path` > longest `prefix` > optional `default`).

- `verify_licenses` validates every SPDX expression against an embedded sorted SPDX identifier table
  and hard-refuses any uncovered file, blank author/source, invalid SPDX token, or duplicate matcher.
- **`specula export` has no bypass flag:** missing or incomplete licences refuse export before any
  `.spak`, binary, or output folder is written, returning structured JSON naming every offending
  path (`error: "license_refused"` / `"license_missing"`).
- Passing exports emit a deterministic `LICENSES.txt` attribution roll-up beside `base.spak`.

## 2. Stripped runtimes and `specula export` (seam `P9-D`)

### Feature-gated stripped builds

- **`specula-logic`:** `default = ["build"]`. With `--no-default-features`, Cargo invocation and
  diagnostic fixing are compiled out; only the versioned C ABI (`abi`) and `ModuleCode::open_verified`
  (CRC-32 + OS SHA-256 verification before `Library::open_path`) remain.
- **`specula`:** `default = ["agent", "editor"]`, optional `steam`. With `--no-default-features`,
  the MCP/HTTP server (`specula-protocol`), asset studio (`specula-studio`), taste direction
  (`specula-gustus`), project memory (`specula-memoria`), balance lab (`specula-balance`), placement
  solver (`specula-locus`), and editor UI are completely excluded. `run_standalone` boots directly
  from read-only `.spak` archives with **zero listening TCP ports**.
- **`specula-player` (`#![forbid(unsafe_code)]`):** slim standalone player for `game.json` + module
  projects. Reads `release.json`, verifies pack seals and module CRC-32/SHA-256 digests, boots
  `specula::shell::Shell` from `PackStack`, and runs windowed or `--headless --ticks N`.
- **Hosted games (`sepulcra-app --no-default-features`):** compile cleanly against stripped `specula`
  and load all assets exclusively from `base.spak` without loose `assets/`.

### `specula export` CLI

```text
specula export [NAME|FOLDER] --out DIR [--patch-against BASE.spak] [--steam [DLL_PATH]]
               [--check | --dry-run] [--hosted-bin PATH] [--skip-build]
```

1. Refuses `--out` equal to the project directory or overlapping `assets/` (`invalid_out`).
2. Runs the zero-bypass licence gate first (in-memory rule validation for asset-less shells).
3. Builds deterministic `base.spak` (or compact delta `patch.spak` with `--patch-against BASE.spak`,
   below) and computes its OS SHA-256 seal.
4. `--check` / `--dry-run` returns a structured JSON readiness report (`pack_preview`,
   `license_summary`, `perf_budget_summary`, and for a patch `carried_from_base`) without writing any
   files to disk.
5. Full exports write `base.spak`, `LICENSES.txt`, `release.json` (`format = "specula.release.v1"`,
   `module_abi_version`, `mod_api_version: 1`, `stripped_runtime: true`, `steam_optional: true`),
   stage the stripped executable and pre-compiled modules (built strictly in the per-user operator
   target folder via `export_module_target`, never under `<project>/target`, under a `JobObject`),
   and enforce output hygiene (refusing `.specula-cache`, `.specula-trace`, or `.rs` files).

**Where the player is built.** A project made by `specula new` is a Cargo workspace of its own that
holds its modules and the SDK, not the player. A `game.json` project's `specula-player` is built in the
nearest folder above the project that holds `crates/specula-player`, else in the checkout the engine was
built from. With neither on the machine the export is refused (`no_workspace`): pass `--hosted-bin` with
a built `specula-player`.

### Patches

`--patch-against BUNDLE/base.spak` writes `patch.spak`, `LICENSES.txt` and a whole `release.json`. Lay the
three over the base bundle (`--out` may be that bundle) and it is the patched game.

- **The release is the base's with the delta added.** It lists `base.spak` with the seal it shipped with,
  then `patch.spak`. The game's name (which names the player's settings folder), the executable, the engine
  and ABI versions, the Steam fields and the modules stay the base's. The mods policy and the licence and
  budget summaries are the project's now.
- **A patch carries assets only.** The patched game runs on the base's executable and modules, so a module's
  changed source is not in it, and `--steam`, `--hosted-bin` and `--skip-build` change nothing.
  `carried_from_base` in the answer names what was kept. A change to a module or the engine needs a full
  export.
- **Each patch is cumulative against the base** and takes the place of the one before it.
- **Refused before anything is written**, by `--check` as well:

| Code | When |
|---|---|
| `invalid_base_pack` | BASE cannot be read, or is itself a delta |
| `invalid_base_release` | No readable `release.json` of this format beside BASE, or it lists a pack the patch would unmount |
| `base_mismatch` | BASE is not the pack its release lists (name, table CRC or SHA-256), or the project is of the other kind |
| `modules_changed` | `game.json` lists other modules than the base's |

### Release seal enforcement at launch

Whenever `release.json` sits beside a standalone binary (`specula-player` or stripped hosted game):

- Both `release.json` and every referenced `.spak` / module DLL are verified as confined regular
  files (no symlinks or Windows NTFS junctions/reparse points).
- The runtime mounts **only** the packs explicitly listed in `release.json` and enforces their OS
  SHA-256 seals before booting; unlisted `patch_*.spak` files dropped beside `base.spak` are never
  auto-mounted, and malformed `release.json` fails closed.

## 3. Optional Steamworks integration (`specula-steam`)

- **Zero third-party crates, zero SDK headers, zero `raw-dylib`:** loads `steam_api64.dll` strictly
  at runtime via `specula_sys::dynlib::Library::open_beside_exe` (or `open_path` for custom/test
  layouts), binding Valve's flat C ABI (`steam_api_flat.h` accessors v013/v012/v011, v016/v014/v013,
  v006/v005/v002).
- **Offline-first facades:**
  - `Achievements`: local JSON-backed unlocks and `i32` stats, mirrored to `ISteamUserStats` when
    Steam is live.
  - `CloudSaves`: atomic local-disk writes are always authoritative; mirrors to
    `ISteamRemoteStorage` when live and enabled, degrading cleanly offline without data loss.
  - `SteamInput`: maps digital/analog actions into `specula_platform::GamepadState` and
    `specula_input::ActionState`, yielding cleanly to XInput when Steam is absent.
- Enabled optionally via `--features steam` on `specula`, `specula-player`, and `sepulcra-app`.
  Games build and run identically without Steam or `steam_api64.dll`.

## 4. Shipping basics: settings and crash triage

### Shipping settings menu

- **Win32 window modes (`specula-platform`):** `WindowMode::{Windowed, Borderless, Fullscreen}`
  with monitor work-area clamping on restore so changing display mode or monitor layout never
  strands a window off-screen.
- **14 shipping defaults (`specula-ludus` + `shell.rs` + `user_settings.rs`):** `volume` (Master),
  `music_volume`, `sfx_volume`, `voice_volume`, `window_mode`, `vsync`, `fps_cap`, `quality`,
  `resolution_scale`, `language`, `captions`, `ui_scale`, `text_size`, and
  `controller_sensitivity` — persisted atomically in the per-user settings folder (`settings.json`).
- **Live vs persisted scope (stated plainly):** `window_mode` (Win32 live), `fps_cap`, `quality`
  (GI + VFX budgets), all four audio bus volumes (`Master`/`Music`/`SFX`/`Voice`),
  `controller_sensitivity`, `ui_scale`, `text_size`, `language`, and `captions` apply live. `vsync`
  (Vulkan swapchain currently remains FIFO) and `resolution_scale` (internal render-target scaling)
  are persisted, surfaced via `UserSettings::{vsync, resolution_scale}`, and recorded in trace
  events.

### Standalone crash reports (`specula.crash.v1`) and `examen crash-triage`

- `crates/specula/src/crash.rs` builds bounded `specula.crash.v1` JSON reports (`panic`,
  `caught_panic`, `gpu_device_lost`, `module_fault`, `engine_error`) carrying build info (including
  verified `.spak` digests), hardware info, lock-free counting-allocator stats, active call digest,
  and the last 64 trace events.
- **Strict host-path scrubbing:** strips host usernames and Windows/macOS/Linux home/data/temp
  paths across messages, locations, thread names, build, engine, hardware, call, extra, and event
  fields (`<user_home>`, `<local_data>`, `<roaming_data>`).
- **Default destination:** `<per_user_settings>/crashes/` for windowed/standalone runs (overridable
  via `--crash-dir DIR`; disabled on headless `--settings off` test runs).
- **`examen crash-triage <file|dir>`:** validates `specula.crash.v1`, classifies probable subsystem
  (`gpu`, `module`, `world`, `ui`, `audio`, `pack`, `engine`), checks heap pressure and leaked host
  paths, summarizes the last 10 events, and prints structured triage JSON for agents.

## 5. Soak tests, Deck pre-flight, and Part 9 seams

- **`examen soak`** (`tools/examen/src/soak.rs`, `specula.soak.v1`): runs headless *Sepulcra*
  across Maps 1, 2, and 3 (build/upgrade/sell churn, wave combat, Save v4 bit-exact round-trip
  verification requiring non-empty `state_hash`) plus a `game.json` + module project (`soakmod`),
  applying post-warmup OLS heap-slope leak detection and verifying zero crashes or stray files.
- **`examen release-check`** (`tools/examen/src/ship.rs`, `specula.release_check.v1`): runs the
  100% gamepad `controller_deck` playthrough and 800p Deck-Verified UI legibility suite (`>= 12 px`
  font floor, `ui_check` at 1.0x and 1.15x across all 7 screens), and with `--gpu` verifies
  `perf.example.toml` budgets, windowed `frame_pacing.p95_ms <= 33.33 ms`, Vulkan validation
  cleanliness, 1280x800 PNG captures (title, Map 2 HUD, gamepad-opened pause), and candid
  discrete-vs-iGPU hardware reporting.
- **Part 9 accelerating seams landed in Part 8:**
  - `P9-A`: `PackStack` (`Base`/`Patch`/`Mod`/`Loose`), `AssetSource`, `overrides()`, `mod_conflicts()`.
  - `P9-B`: `specula_protocol::{Authenticator, SessionAuth, AuthError, LoopbackOpen}` wired into
    `specula_protocol::mcp`, `crates/specula/src/authority.rs`, and `crates/specula/src/swarm.rs`
    (with cross-token `resume_token` hijack prevention).
  - `P9-C`: `specula_sys::job::{JobObject, JobLimits}` wired into `examen`, `specula-logic`,
    `launch_run`, and `export`.
  - `P9-D`: `specula export --check` and `release.json` (`specula.release.v1`, `mod_api_version: 1`).
