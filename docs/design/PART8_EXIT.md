# Part 8's exit verification (2026-12-14)

Verification record for ROADMAP M6 Part 8, "Ship" ([SHIP.md](SHIP.md)), plus the four M5
performance follow-ups and the folded [ROADMAP.md](../ROADMAP.md) security/isolation items and
Part 9 seams (`P9-A`..`P9-D`), on local branch `m6-part8` through final code commit `d3874b3c`
(branched off `main` at `f7083dff`; **not yet merged or pushed**; two independent Adversarial Review
rounds, full `examen gate` coverage, headless soak, GPU release-check, and live checks verified).
Every number below comes directly from checked builds, test output, and saved reports.

## A. Asset packs & zero-bypass licence enforcement (`specula-pack`, `64de5dc2`)

- **Zero-dep `.spak` v1 crate (`crates/specula-pack`, 19/19 tests):** deterministic little-endian
  archives (DEFLATE/Stored auto-selection, IEEE CRC-32 on TOC and every entry, hostile-pack fuzz
  guards, Windows CNG SHA-256 `seal_pack`/`verify_seal`, delta patches with tombstones, `PackStack`
  `Base`/`Patch`/`Mod`/`Loose` layered VFS with `overrides()` & `mod_conflicts()`, SPDX table
  validator, NTFS junction / reparse-point refusal).
- **Sepulcra licence & pack proof (`games/sepulcra/licenses.json`):** covers **181 / 181**
  shippable assets (`0` missing, `0` invalid); packs **`787,614 B` raw -> `227,186 B` `.spak`**
  (**-71.2%**), byte-for-byte reproducible across runs and sealed with Windows CNG SHA-256. Removing
  even one asset entry hard-fails verification (`omitting_even_one_sepulcra_asset_hard_fails_verification`).

## B. Stripped runtimes, `specula-player`, and `specula export` (`480702fb`, `90126d19`, `d3874b3c`)

- **50 zero-dependency workspace crates** (`Cargo.lock` holds workspace packages only; `zero_dep`
  passes). Added `specula-pack`, `specula-steam`, and `specula-player` (`#![forbid(unsafe_code)]`).
- **Measured Windows x86_64 `--release` binary sizes:**

| Binary | Configuration | Size (bytes) | Size (MiB) | Delta vs full |
|---|---|---:|---:|---:|
| `sepulcra.exe` | Full (`agent`, `editor`) | 49,568,030 | 47.27 | baseline |
| `sepulcra.exe` | Stripped (`--no-default-features`) | 26,690,449 | 25.45 | **-46.2%** (-22.88 MB) |
| `sepulcra.exe` | Stripped + Steam (`--features steam`) | 26,725,148 | 25.49 | +34.7 KB vs stripped |
| `specula.exe` | Full (`agent`, `editor`) | 46,942,340 | 44.77 | baseline |
| `specula-player.exe` | Stripped (`game.json` + modules) | 24,107,747 | 22.99 | **-48.6%** vs `specula.exe` |
| `specula-player.exe` | Stripped + Steam (`--features steam`) | 24,141,973 | 23.02 | +34.2 KB vs stripped |

- **Un-gameable strip & launch proofs (`crates/specula/tests/ship_strip.rs`, 5/5 PASS unsandboxed):**
  - `cargo tree` proves both `specula-player` and `sepulcra-app --no-default-features` exclude
    `specula-protocol`, `specula-studio`, `specula-gustus`, `specula-memoria`, `specula-balance`,
    and `specula-locus`, and compile `specula-logic` without its `build` (Cargo) feature.
  - Both stripped `sepulcra.exe` and `specula-player.exe` export into isolated folders with **zero
    loose `assets/`**, boot cleanly for 30 headless ticks, and hold **0 listening TCP ports**
    verified against the OS TCP listener table (`specula_sys::net::tcp_listeners()`).
  - Hard-refuses missing/incomplete `licenses.json` (zero bypass), overlapping `--out` dirs
    (`invalid_out`), forged valid-CRC `base.spak` seals on both binaries, and tampered module `.dll`
    files before `Library::open_path`; ignores unlisted `patch_000.spak` files when `release.json`
    is present; builds exported modules strictly in the per-user operator folder (`!proj/target`).
  - `specula export --check` succeeds while writing **0 files** to disk.

## C. Optional Steamworks integration (`specula-steam`, `9c9db818`)

- **15/15 tests PASS** (`crates/specula-steam`, zero third-party crates, zero `raw-dylib`,
  `#![deny(unsafe_code)]` outside `ffi/`): runtime loads `steam_api64.dll` via
  `Library::open_beside_exe` / `open_path`, verified end-to-end against a compiled mock `cdylib`
  (`tests/mock_ffi.rs`) covering `SteamAPI_InitFlat`, `ISteamUserStats`, `ISteamRemoteStorage`
  (local-disk authoritative + cloud mirror/pull), `ISteamInput`, and full offline/missing-DLL
  degradation.

## D. Shipping basics & crash triage (`ae47e7dc`, `ea9c40e0`, `0e68df8b`)

- **Settings:** Win32 `WindowMode::{Windowed, Borderless, Fullscreen}` with work-area restore
  clamping (`specula-platform`); 14 shipping defaults wired through `specula-ludus`, `shell.rs`,
  and `user_settings.rs` (`0` `ui_check` findings at 800p and 1080p).
- **Crash reports & triage:** `specula.crash.v1` emitted for panics, caught panics, GPU device
  lost, module faults, and engine errors with strict Windows/macOS/Linux host-path scrubbing
  (`specula --lib crash::tests` 4/4 PASS) and `examen crash-triage` (`specula-examen crash::tests`
  3/3 PASS).

## E. M5 four performance follow-ups (`605fc878`)

All four open follow-ups from [ROADMAP.md](../ROADMAP.md) are closed:
1. Off-engine-thread & off-lock `Library::prepare_specs` / recipe parsing ahead of `world_spawn`,
   `world_set`, `world_batch`, and `anim_*`.
2. Off-engine-thread batch validation for `project_put_all` (returning `review_decide` and
   `gallery_apply` from `Class::Big` back to `Class::Edit`).
3. Fresh `< 2 s` mtime content-hash verification on glTF asset keys and the project store watcher,
   closing same-tick same-size edit misses.
4. Split `ProjectDisk::refresh` into caller-thread `RefreshPlan::execute` + engine-thread
   `refresh_apply`.

## F. Folded security/isolation items & Part 9 seams (`db56ee7f`, `472fc6f1`, `0e68df8b`)

- **Every module build outside the project folder:** default `logic_build`, `--run`, `--run-as-is`,
  `specula run`, and `specula export` compile modules into the per-user operator folder
  (`<local-app-data>\Specula\b` on Windows, `~/Library/Caches/Specula/builds` on macOS,
  `$XDG_CACHE_HOME/specula/builds` on Linux), ignoring any forged `<project>/.specula-cache`, with
  `.specula-used` whole-folder `Category::Modules` age-pruning in `disk.rs` (sparing active/loaded
  builds and refusing links).
- **Process-tree Job Objects (`P9-C`):** `specula_sys::job::{JobObject, JobLimits}` wired into
  `examen`, `specula-logic`, `launch_run`, and `export`.
- **Project-note `WriterAuthority`:** recorded on `ProjectFile` and surfaced as `by_authority`
  across `agent_hello` (`project_memory`), `memory_get`, `memory_list`, and `memory_why` (including
  across undo and disk reload).
- **Protocol `Authenticator` seam (`P9-B`):** `specula_protocol::{Authenticator, SessionAuth,
  AuthError, LoopbackOpen}` wired into `mcp.rs`, `authority.rs`, `tools.rs`, and `swarm.rs`, with
  caller-thread auth propagation and cross-token `resume_token` hijack rejection.

## G. Headless soak, controller/Deck pre-flight & live checks

- **Controller-only & 800p Deck-Verified (`games/sepulcra-app/tests/controller_deck.rs`, 2/2 PASS):**
  full 100% gamepad playthrough (Title -> Map 2 6-face -> `Face::Bottom`/`Face::Top` -> radial
  carve/upgrade/sell -> quick-place -> L3 wave combat -> Start pause -> Settings persistence ->
  Resume, `0` keyboard/mouse events) plus 800p `1.0x`/`1.15x` legibility & `>= 12 px` font checks
  across all 3 maps.
- **Headless soak (`examen soak --tier short --ticks 3000 --release`, `exit 0`):**
  - **9,600 ticks in 40.7 s**, `0` crashes, `0` leaks, `0` stray files:
    - `map_1`: 3,000 ticks, `save_roundtrip_exact: true` (`86efb782469493c9`), heap `25.26 -> 25.62 MB`, slope `-0.160 MB/1k ticks`.
    - `map_2`: 3,000 ticks, `save_roundtrip_exact: true` (`e60035e61ead382c`), heap `28.90 -> 29.00 MB`, slope `-0.252 MB/1k ticks`.
    - `map_3`: 3,000 ticks, `save_roundtrip_exact: true` (`dfaf21351a0751b7`), heap `31.94 -> 31.97 MB`, slope `-0.368 MB/1k ticks`.
    - `soakmod` (module project): 600 ticks / 3 rounds (`cf94bf18e64657d9`), heap `7.31 -> 7.50 MB`, slope `+0.356 MB/1k ticks`.
- **GPU release pre-flight (`examen release-check --gpu --release`, `exit 0`):**
  - Saved report & 1280x800 PNG captures (title, Map 2 HUD, gamepad-opened pause menu visually
    verified) in `gallery-full/2026-12-14-m6-part8-exit/`.
  - `perf_budget_errors: 0`, `ui_check_errors: 0` (7 screens at 800p `1.0x`/`1.15x`),
    `min_font_px_at_800p_deck: 16.67 px` (`>= 12 px`), `window.gpu_ms: 0.397 ms`,
    `frame_pacing.p95_ms: 10.639 ms` (`mean 4.167 ms`, `median 2.521 ms`), `cpu_frame_p95_ms:
    0.359 ms`, `sim_tick.p95_ms: 0.021 ms`, `heap_mb: 40.4 MB`, `validation_clean: true`.
- **Targeted live checks (`examen live --only new_project_check,launcher_check`):** **2/2 PASS**
  (`new_project_check` 140 s, `launcher_check` 86 expectations / 79 s).

## H. Adversarial Review Rounds 1 & 2 and gate-caught regression

- **Round 1 (`ea9c40e0`, 7 findings closed):**
  1. `R1-1` [HIGH]: enforced `release.json` OS SHA-256 pack seals in hosted `run_standalone` and matched relative paths in `open_pack_stack_verified_in`.
  2. `R1-2` [HIGH]: routed `specula export` module builds through per-user `export_module_target` (never `<project>/target`).
  3. `R1-3` [MEDIUM]: rejected Windows NTFS directory junctions (`FILE_ATTRIBUTE_REPARSE_POINT`) in `specula-pack`.
  4. `R1-4` [MEDIUM]: scrubbed leading-`_`/`.` Unix usernames and `engine`/`hardware` fields in `crash.rs` and `examen crash-triage`.
  5. `R1-5` [MEDIUM]: replaced `export.rs` temp empty dir with in-memory `audit_manifest_rules` and populated verified pack digests into `CrashContext`.
  6. `R1-6` [MEDIUM]: aligned `crash::REASON_ENGINE_ERROR` and `.spak`/`pack seal` keywords across engine and `examen crash-triage`.
  7. `R1-7` [LOW]: gated `WindowRect` in `specula-platform` with `#[cfg(any(windows, test))]` to clear Linux cross-compile dead-code warnings.
- **Round 2 (`0e68df8b`, 5 findings closed):**
  1. `R2-1` [HIGH]: stopped auto-mounting unlisted `patch_*.spak` files when `release.json` is present (proven with poisoned `patch_000.spak` on both `sepulcra.exe` and `specula-player.exe`).
  2. `R2-2` [HIGH]: added `check_confined_regular_file` non-link confinement checks on `release.json`, `.spak` packs, and shipped module DLLs; blocked cross-token `resume_token` identity hijacking and synced pre-hello token authority to caller threads in `swarm.rs`.
  3. `R2-3` [MEDIUM]: refused overlapping `--out` paths (`invalid_out`) and wrapped `export`'s child `cargo` in `JobObject::kill_on_close()`.
  4. `R2-4` [MEDIUM]: fixed `ui_act` gamepad Start payload (`{"steps":[{"press":"Pad.Start","device":"gamepad"}]}`) in `examen release-check` so the 800p pause screenshot captures the real gamepad-opened pause menu.
  5. `R2-5` [MEDIUM]: added regression tests for `engine_error`/`.spak` crash triage, `--check` zero-write guarantee, and all 12 workspace guard suites (`44/44` PASS).
- **Gate-caught fix (`d3874b3c`):** unified `SPRITE_SHEET_SUFFIX = ".sheet.json"` between
  `project.rs` and `sprite_bake.rs` after Lane E's feature-gating had substituted `".frames.json"`.

## I. Full workspace gate (`d3874b3c`, `rustc 1.100.0`, RTX 4090 Laptop GPU)

- **`examen gate --all --jobs 6` (`d3874b3c`):**
  - `tests`: **5,518 passed, 0 failed** (`exit 0`, 3,677 s)
  - `repeat-1..5` (16 threads): **5/5 `exit 0`**, **1,611/1,611** each (**0 flakes**)
  - `slow-workers` (30 ms delay): **`exit 0`**, **1,611/1,611**
  - `clippy` + `clippy-linux` (`-D warnings`): **`exit 0`** (plus all 6 stripped/Steam feature
    permutations verified `0` warnings)
  - `build-debug` + `build-release`: **`exit 0`**
  - `speed`: 43/44 in `--all` (1 transient cold tick-0 blip on untouched `elementa` `5.778 ms` vs
    `5.28 ms` scaled; `limit_ms` `0.146 ms`), followed immediately by **`examen gate --only speed
    --jobs 6`: `exit 0` in 1m 12s** across all **44/44** named speed tests across 12 crates (load
    factor `1.16x-1.24x`).

## J. What was NOT verified & honest limits

1. **Intel reference iGPU:** this laptop carries only an NVIDIA GeForce RTX 4090 Laptop GPU
   (`Discrete`); `examen release-check` explicitly records `reference_igpu_verified: false`. Intel
   iGPU and native Steam Deck timing remain pending a dual-GPU / Linux / Steam Deck host.
2. **Live Steamworks App ID:** `specula-steam` is verified against a compiled mock `cdylib`
   matching Valve's `steam_api_flat.h` C ABI and offline fallbacks, not yet against Valve's live
   `steam_api64.dll` with a registered App ID.
3. **Shipping settings live vs persisted:** `vsync` (Vulkan swapchain remains FIFO) and
   `resolution_scale` (internal render-target scaling) are persisted, surfaced on `UserSettings`,
   and logged via trace events rather than dynamically reconfiguring swapchain present mode or
   render-target scale yet; all other 12 shipping settings apply live.
4. **Branch status:** local branch `m6-part8` (`d3874b3c` + exit docs) is **not merged into `main`
   and not pushed** pending owner confirmation.
