# Handoff: read this first

Notes from Claude (Fable 5.2 since 2026-11-12) to whoever picks up Specula next, most likely a new
Claude conversation with no memory of the earlier ones. This page is **current state and what's
next** only. Last updated **2026-12-15**.

**The full record is [HANDOFF_HISTORY.md](HANDOFF_HISTORY.md)**, in two parts: this page as it
stood on 2026-11-21 (the owner's words by date, how M3 to M5 ran, the measured baselines), and its
current-state sections as they stood on 2026-12-09 (every lane, review round, merge and gate of
M6 part 4 from 2026-11-21 on, and the comparison against a plain build); what this page drops
since then is added at its end, by date. It is not loaded into a
session; open the part you need, by date. Older history is in [CHANGELOG.md](CHANGELOG.md). The
page is cut when it grows, because it is read in full at the start of every session: at 228 KB on
2026-11-21 and at 151 KB on 2026-12-09. **Keep it under about 60 KB: when a new day's state is
written, the day before goes to the history file, word for word.**

## Right now (2026-12-15: M6 Part 10 + Fast Gate merged and full-gated on `main` at `779e89c9`)

### 2026-12-15 — M6 Part 10 & Fast Gate handback (merged on `main`, awaiting push to `origin/main`)

**What changed & why (`m6-part10` `cacba1ed` + `m6-fast-gate` `962ae2da` + thermal cap `779e89c9`; [docs/design/SHADER_LANGUAGE.md](docs/design/SHADER_LANGUAGE.md), [docs/design/PART10_EXIT.md](docs/design/PART10_EXIT.md)):**
All M6 Part 10 deliverables, two independent Adversarial Review rounds (Round 1: 11 compiler/MSL/validator + 6 runtime/MCP + 7 Challenger findings closed; Round 2: 2 Reviewer Medium + 2 Challenger Critical/Medium findings closed, including `nvoglv64.dll` unreachable `BLENDED+TEXTURED` custom surface variant and background pipeline build settlement), and the fast-gate build/test optimizations are merged and full-gated across **52 zero-dependency workspace crates**:
- **`crates/specula-shader` (Crate #52):** `#![forbid(unsafe_code)]`, zero third-party deps, `SIMULATION` deterministic with identical `clippy.toml` (`specula_core::dmath` for folded float math), **22/22** unit tests PASS. Full compiler pipeline: lexer, parser, `#[cfg(...)]`/`use` module resolver, order-independent `std430` type-checker/IR lowering (`#[flat]`, non-void `discard;`, `i32::MIN`, dead-input elimination), `#[shader(surface)]` / `#[shader(post)]` expander (omitting `v_tint` location 4), pure-Rust SPIR-V 1.6 (Vulkan 1.3) + MSL 3.x emitters, and built-in validator (`SpirvSummary::execution_models`, `check_raptorlake_guards`, `check_custom_surface_guards`).
- **84-file GLSL -> `.spesh` port & `examen shaders`:** ported all **84** GLSL files (**26** shared modules + **58** entry stages) to `.spesh`, retired all 84 GLSL files and `crates/specula-gpu/shaders/build.sh`, and implemented pure-Rust `examen shaders` (`58/58` `spirv-val.exe --target-env vulkan1.3`, `58/58` MSL 3.x emission, `58/58` bit-for-bit `.spesh` -> `.spv` sync in `shader_sync.rs`, `7/7` `std430` ABI checks in `shader_abi_tests.rs`).
- **`specula-gpu` runtime & `crates/specula` MCP integration:** `AdapterInfo::vendor_name()`, `Gpu::system_info()`, atomic `reload_builtin_shader` / `reset_builtin_shader` / `register_custom_shader` / `register_custom_surface` / `unregister_custom_shader` / `set_active_custom_surface` / `set_active_custom_post` (**9/9** `shader_runtime` tests PASS), plus MCP tools (`shader_schema`, `shader_list`, `shader_check`, `shader_reload` under `Site::ShaderReloadBuiltin`), enriched `engine_info`, `FileKind::Shader` (`assets/shaders/*.spesh`), `.spak`/`specula.licenses.v1` export checks, `write_shaders` toolkit, and `MemoryLoader` + `Engine::offload`.
- **Fast gate (`m6-fast-gate` `962ae2da` + `779e89c9`):** `[profile.dev] debug = 0` (`target/debug` `219.1 GB -> 43.5 GB`, **`-80.1%`**), `opt-level = 2` for 8 hot crates, `[profile.release] codegen-units = 16` + `[profile.dist]` (`codegen-units = 1`), zero-dep parallel binary scheduler in `tools/examen/src/parallel.rs` (compile once, longest-job-first via `timings.json`, 16-thread thermal/RAM pool cap, single GPU slot, zero-relink binary reuse across `repeat`/`slow`/`speed`), MinGW `emutls` spinlock guards & BVH `Mesh::face_turned_in()` in `specula-formae` (`946 s -> 160 s`), and sharded sweeps in `specula-formae`, `specula-model`, `specula-exemplaria`, and `specula`.

**What was verified & honest limits:**
- **Full workspace gate on merged `main` (`779e89c9`, `rustc 1.100.0`, RTX 4090 Laptop GPU):** single-shot `examen gate --all` **PASSED (`exit 0`, `70.9 min` cold rebuild vs `139 min` cold / `96 min` warm before; `~41–44 min` projected warm):** `tests` **5,819/5,819** (`19.9 min` parallel exec vs `49.3 min` serial before), `repeat-1..5` **5/5** (`11.6 min`, **0 flakes**), `slow-workers` **PASS** (`257 s`), `speed` **47/47** across all **12** crates in **`63 s`** (zero relink, vs `5.2 min` before), `clippy` + `clippy-linux` (`0` warnings, plus stripped `--no-default-features` clean), `build-debug` (`197 s`) + `build-release` (`399 s` vs `10.7 min` before).
- **RTX 4090 Laptop GPU parity (`shader_parity.rs`):** **12/12** scenes covering all **58** shader stages passed vs pre-port `glslc` baseline with `diff_pixels=0`, `worst_ch_diff=0`, exact ID-buffer CRCs (`p10`, `p11`, `p12`), and **0** Vulkan validation errors.
- **`intel_igpu_verified: false`:** no Intel RaptorLake iGPU hardware was present on this machine; `check_raptorlake_guards` / `check_custom_surface_guards` enforce structural `v_tint` and GI `DontUnroll` invariants pending real Intel iGPU run.
- **Next:** push `main` to `origin/main` at owner's go-ahead, then proceed to **M6 Part 11** (`specula-gpu` inner interface) and **Part 11b** / **Part 13** (Metal renderer).

### 2026-12-15 — M6 Part 9 handback (merged & pushed to `origin/main`)

**What changed & why (developed on `m6-part9` off `1465cba9`, final code commit `777a9470` + exit docs, merged & pushed to `origin/main`):**
All M6 Part 9 deliverables ([docs/design/CLOUD_SWARMS.md](docs/design/CLOUD_SWARMS.md), [docs/design/MODS.md](docs/design/MODS.md), [docs/design/EXTENSIONS.md](docs/design/EXTENSIONS.md), [docs/design/PART9_EXIT.md](docs/design/PART9_EXIT.md)), two independent Adversarial Review rounds (**50** Round 1 + **28** Round 2 = **78** findings closed), and 2 gate-caught fixes are implemented and verified across **51 zero-dependency workspace crates** (`84` files, `+32,816 / -691` LOC):
- **Track A — Per-agent tokens, remote hardening & Windows SChannel OS TLS (`cffe5909`, `253e86a7`, `b647200c`, `f70514c1`, `e18751b7`):** OS CSPRNG (`specula_sys::random`, `bcrypt.dll` / `/dev/urandom`), Windows SChannel TLS 1.2/1.3 (`specula_sys::tls` via `secur32`/`crypt32`/`ncrypt`, `33/33` `specula-sys` tests), protocol `SessionAuth` (`Capabilities`, `RateLimits`, `world_scopes`, strict `Host`/`Origin`, bare pre-auth `401`, live `token_id` role downgrade, `DeadlineTcpStream` post-handshake deadlines, `KillSwitch`; `66/66` `specula-protocol` tests), `specula token new|list|revoke` & non-loopback `--bind` hard-gated on both tokens + TLS (recommending Tailscale/SSH/WireGuard tunnels first), per-token quotas (`ratelimit`), 64-agent `FairQueue`, generic host-path scrubbing + `artifact_read` (`remote_hygiene`, `remote_path_guard` `8/8`), structural `world_scopes` rollback in `write_policy` + full `playtest_run` enforcement, and `Channel::Door` + `security_kill_remote` (`cloud_swarm_e2e` `6/6`).
- **Track B — Dual code-mod sandboxes, opt-in mods & outside extensions (`cffe5909`, `253e86a7`, `b647200c`, `f70514c1`, `e18751b7`):** new 51st crate **`specula-wasm`** (`#![forbid(unsafe_code)]`, `SIMULATION` deterministic, zero-dep WASM 1.0 + sign-ext + trunc-sat + bulk-memory + canonical-NaN floats + proportional fuel + real `rustc --target wasm32-unknown-unknown` E2E test, `21/21`; `wasm32-unknown-unknown` pinned in `rust-toolchain.toml` + CI) as **default** code-mod sandbox (`allow_code_mods: true`); opt-in Windows OS sandbox (`allow_native_code_mods: true`) via `OsProcessSandboxHost` + `#![forbid(unsafe_code)]` `specula-mod-host` (AppContainer / Restricted Token + Low-IL `S-1-16-4096` + `TokenMandatoryPolicy=NO_WRITE_UP` + `JobObject` + WER crash-dialog suppression + deadline `stdin` writer thread + `TAG_BOOT` anti-downgrade; `66/66` `specula-logic` tests); `specula.mod.v1` manifests/resolver/packer (`specula-pack` `27/27`, `specula mod pack|check|list`, `mod_list`/`mod_conflicts`, `--no-mods`, cascading quarantine in `specula-player` `7/7`, *Sepulcra* opt-in data-mod support, `mod_sandbox_e2e` `6/6`); formalized outside-extensions contract (`external_consumer` `5/5`, zero `Cargo.lock` changes).
- **Gate-caught fixes (`777a9470`):** fixed an async-sync race in `project_engine.rs` (`project_put`/`project_remove` skipping `refresh` while `ProjectSync` is in flight + no double refresh) and scoped `status` import in `mod_sandbox_e2e.rs` for Linux `clippy`.

**What was verified & how:**
- **Full workspace gate (`777a9470`, `rustc 1.100.0`, RTX 4090 Laptop GPU):** `examen gate --all --jobs 6` passed `tests` **5,672/5,672** (`exit 0`, `+154` tests vs Part 8), `repeat-1..5` **5/5** (`1,654/1,654`, **0 flakes**), `slow-workers` **1,654/1,654**, `clippy` + `clippy-linux` (`0` warnings, plus stripped `--no-default-features` & `wasm32-unknown-unknown` clean), `build-debug` + `build-release`; immediate `examen gate --only speed --jobs 6` **PASSED (`exit 0`, 1m 28s)** across **47/47** named speed tests across all **12** crates (`1.34×–1.58×`, clearing 1 transient post-relink tick-0 blip on untouched `elementa`).
- **Guards:** all 13 workspace guard suites **58/58 PASS** (including `ship_strip` `5/5` with `0` TCP ports, `remote_path_guard` `8/8`, `clock_guard` `10/10`, `zero_dep` `1/1`, `dll_owners` `1/1`, `determinism_lints` `4/4`) plus `specula-examen` doc guards **7/7** & unit tests **87/87**.

**What was NOT verified, Part 13 macOS/Linux carryover & next step:**
- **Part 13 OS carryover** (tracked in [docs/ROADMAP.md](docs/ROADMAP.md#part-9-os-carryover-checklist-for-part-13-macos--linux)): macOS `Network.framework` TLS, `SecRandomCopyBytes`/`CommonCrypto` SHA-256, macOS Seatbelt & Linux namespaces/`seccomp-bpf` native-mod sandboxes, Linux tunnel-only enforcement, and native ARM64/Linux `specula-wasm` parity.
- **Honest limits:** automated SChannel TLS tests use an ephemeral CNG self-signed cert on loopback rather than a live WAN multi-host Claude swarm; Intel reference iGPU still unrun on this RTX 4090 laptop.
- **Next:** merged & pushed to `origin/main`; proceed to **M6 Part 10** (the shader language).

### 2026-12-14 — M6 Part 8 handback (merged & pushed to `origin/main` at `1465cba9`)

**What changed & why (developed on `m6-part8` off `f7083dff`, final code commit `d3874b3c` + exit docs, merged & pushed to `origin/main`):**
All M6 Part 8 deliverables ([docs/design/SHIP.md](docs/design/SHIP.md), [docs/design/PART8_EXIT.md](docs/design/PART8_EXIT.md)), all four M5 performance follow-ups, the folded [docs/ROADMAP.md](docs/ROADMAP.md) module-build isolation + Job Objects + note `WriterAuthority` items, four Part-9-accelerating seams (`P9-A`..`P9-D`), and two independent Adversarial Review rounds (`7` Round 1 + `5` Round 2 findings + 1 gate-caught regression) are implemented and verified across **50 zero-dependency workspace crates**:
- **Asset packs & zero-bypass licence gate (`64de5dc2` — `crates/specula-pack`, 19/19 tests):** deterministic `.spak` v1 archives (DEFLATE/Stored, IEEE CRC-32, Windows CNG SHA-256 seals, delta patches + tombstones, NTFS reparse-point refusal), `PackStack` (`Base`/`Patch`/`Mod`/`Loose`) & `AssetSource` VFS (`P9-A`), `specula.licenses.v1` SPDX validator + `LICENSES.txt`, and `games/sepulcra/licenses.json` (181/181 assets, `787,614 B -> 227,186 B`, `-71.2%`).
- **Stripped runtimes & `specula export` (`480702fb`, `90126d19`, `ea9c40e0`, `0e68df8b`, `d3874b3c`):** feature-gated `specula-logic` (`default = ["build"]`), `specula` (`default = ["agent", "editor"]`, `steam`), `sepulcra-app`, and new `#![forbid(unsafe_code)]` `crates/specula-player`. Release sizes: `sepulcra.exe` `47.27 -> 25.45 MiB` (**`-46.2%`**, `+34.7 KB` w/ Steam); `specula-player.exe` `22.99 MiB` vs `44.77 MiB` full `specula.exe` (**`-48.6%`**, `+34.2 KB` w/ Steam). `specula export` CLI enforces zero-bypass licences, `--check` zero-write dry runs, `--patch-against` delta packs, `--out` overlap refusal, output hygiene, per-user module builds, `release.json` (`specula.release.v1`, `mod_api_version: 1`, `P9-D`), non-link confinement, and strict `release.json` seal verification (unlisted `patch_*.spak` never auto-mounted); `ship_strip` 5/5 PASS unsandboxed with **0 listening TCP ports** verified via OS TCP table.
- **Optional Steamworks (`9c9db818` — `crates/specula-steam`, 15/15 tests):** zero-dep runtime-loaded `steam_api64.dll` via `Library::open_beside_exe` (zero `raw-dylib`), offline-first `Achievements`, `CloudSaves`, and `SteamInput`, proved against a real compiled mock `cdylib` (`tests/mock_ffi.rs`).
- **Shipping basics, soak & Deck pre-flight (`ae47e7dc`, `de64297a`, `4ab8bb9d`, `a14c1bd3`, `0e68df8b`):** Win32 `WindowMode::{Windowed, Borderless, Fullscreen}`, 14 shipping settings in `specula-ludus`/`shell.rs`/`user_settings.rs` (`0` `ui_check` errors at 800p/1080p; 12 live + `vsync`/`resolution_scale` persisted), scrubbed `specula.crash.v1` + `examen crash-triage`, 100% gamepad `controller_deck` (2/2), `examen soak` (`9,600` ticks across Maps 1–3 + `soakmod`, `save_roundtrip_exact: true`, `0` leaks), and `examen release-check --gpu --release` (`0` perf budget errors, `0` UI errors, `16.67 px` min font at 800p, `0.397 ms` window GPU, `10.64 ms` p95 pacing, 3 visually verified 800p PNG captures in `gallery-full/2026-12-14-m6-part8-exit/`).
- **M5 four perf follow-ups & folded security items (`605fc878`, `db56ee7f`, `472fc6f1`, `0e68df8b`):** closed all 4 M5 perf items (`Library::prepare_specs`, off-thread `project_put_all`, fresh `< 2 s` content hashes, split `ProjectDisk::refresh`); moved every module build outside the project folder into the per-user operator folder with `.specula-used` whole-folder `Category::Modules` age-pruning; wired `specula_sys::job::JobObject` (`P9-C`), note `WriterAuthority` (`by_authority`), and `specula_protocol::auth::Authenticator` (`P9-B`, with cross-token `resume_token` hijack block).

**What was verified & how:**
- **Full workspace gate (`d3874b3c`, `rustc 1.100.0`, RTX 4090 Laptop GPU):** `examen gate --all --jobs 6` passed `tests` **5,518/5,518** (`exit 0`), `repeat-1..5` **5/5** (`1,611/1,611`, **0 flakes**), `slow-workers` **1,611/1,611**, `clippy` + `clippy-linux` (`0` warnings, plus all 6 stripped/Steam clippy permutations `0` warnings), `build-debug` + `build-release`; immediate `examen gate --only speed --jobs 6` **PASSED (`exit 0`, 1m 12s)** across **44/44** speed tests (`1.16×–1.24×`, clearing 1 transient cold tick-0 blip on untouched `elementa`).
- **Soak, release-check, guards & live checks:** `examen soak --tier short --ticks 3000 --release` **PASS** (`9,600` ticks in `40.7 s`, `0` leaks); `examen release-check --gpu --release` **PASS** (`0` budget/UI errors); `ship_strip` **5/5** unsandboxed (`0` TCP ports); all 12 guard suites **44/44**; `examen live --only new_project_check,launcher_check` **2/2 PASS**.

**What was NOT verified, named limits & next step:**
- **Honest limits:** Intel reference iGPU not present on this RTX 4090 laptop (`reference_igpu_verified: false`); `specula-steam` tested against mock `cdylib` rather than a live Steamworks App ID; `vsync` (FIFO) and `resolution_scale` are persisted/surfaced rather than dynamically reconfiguring swapchain/render-target scale yet.
- **Next:** proceed to **M6 Part 9** (per-agent tokens & mods/outside extensions, directly on top of `P9-A`..`P9-D`).

*(The superseded 2026-12-14 Part 7 handback was rotated verbatim to [HANDOFF_HISTORY.md](HANDOFF_HISTORY.md) on 2026-12-15; the 2026-12-13 Part 6/5 handbacks, 2026-12-11 paused-lane state, and 2026-12-12 Part 4 handback were rotated there earlier.)*

## How agents are run (kept from 2026-11-24 to 2026-12-09)

The rules every agent follows are Relatum notes, cited in a brief by id and never pasted:
`m6/part4/lanes-2026-11-24/rules` and `m6/part4/economy`. The roles are agent definitions in
`.claude/agents/`, each with its model and effort: `lane-builder`, `lane-finisher`,
`lane-reviewer`, `sight-skeptic`, `perf-auditor`. What the lead keeps to:

- **Text first.** A derivation is written into its design document and reviewed as text; a coder
  works from the reviewed text. A text placed on paper first was coded to a thousandth of a
  millimetre; code from loose text was not.
- **One build item for one coder.** Every slice that paired a derivation with code, or a merge
  with a build, overran. A finisher with an exact list does the pins, the texts and the batch.
- **A lane merges only on "merge" from a model that wrote none of it**, and a reviewer's seeded
  faults count for more than its reading (seeds that passed every test: five of five, seven of
  nine). A fix round checked only from exit codes is said to be so, here, until it is reviewed.
- **The lead reruns a batch a builder did not, and reads exit codes.** After a merge of two lanes,
  the touched crates' tests run before the gate. When `homo/facies.rs` changes, the batch runs
  the ignored grid test (`cargo test -p specula-model --test homo_bodies -- --ignored
  the_face_emits_over_review_4s_grid`). A new engine tool goes in a kit (`toolkits.rs`).
- **One builder in a worktree at a time**, a reviewer included. Look at `git status` there before
  the next agent starts: an agent that stopped mid-work leaves the tree changed.
- **Limits are kept from outside the agent.** No brief states a count of tokens used or left.
  The lead sizes a job to end at well under half an agent's context, watches the counts in the
  notifications, and sends a hand-back order (commit what passes, set aside the rest as a commit
  marked "WIP, not passing:", write the handoff note, report) when an agent passes the lead's
  mark. An agent "waiting on its own work" for forty minutes is stuck: look at its scratch
  folder and message it.
- **A report is in the agent's last message as well as its file:** the harness can refuse a
  subagent's write, and two agents stopped with no report at all.
- **Pictures go to a model that did not take them, with the form as numbers beside them.** A
  picture alone misreported a fact four times in one day; against a reference, numbers found
  10 of 12 faults and pictures 5 to 7.
- **Before saying nothing is running, list the machine's processes.** `taskkill /PID` did not end
  a headless engine; `specula stop --settings DIR` did. Subagents have left waiting loops and
  file followers alive for days.
- **Since 2026-12-11** (the lead's, told to the owner with the assessment; the agents'
  definitions and the Relatum rules are still to be brought in line): at most four lanes open,
  and none opened because a worktree is free; a range reaches what a game reaches and refuses
  beyond, by name; the full rounds are for mathematics, determinism and safety, lighter ones for
  tables and tool pages, and a reviewer may say "merge with named limits", a limit being only
  behaviour past what a game reaches, never an untested path inside it (the owner: "Go ahead
  with your suggestion"; on ranges: "You decide"); a picture at the
  first build of anything visible, read by a sight-skeptic; the full gate every three merges;
  agent runs per merge reported each wave; an agent starts a long run in the background and ends
  its turn, with no wait loops (a reviewer made 35, and the owner saw them).

## Where M6 stands

ROADMAP M6 has the fourteen parts and their order; nothing in it may be cut and no date presses.

- **Parts 1 and 3: done** (pushed with the first five passes at the first hour). Verifying faster (the gate and the live checks' runner in
  Rust, the sizing, the pin); the engine paying from the first hour (a project gets its SDK, a
  game is a file, `specula new`, `run`, `check`, memory). Six measured passes took the cost of
  building through the engine from 6.8, 4.0 and 2.2 times a plain build (small, medium, change)
  to 1.61, 1.22 and 1.47 (LEVERAGE.md).
- **Part 2** (a script is ported to Rust before it is changed, never edited): 81 scripts are
  left in `scripts/`.
- **Part 4, form within an agent's reach: done 2026-12-12, review-hardened 2026-12-13**
  ([docs/design/PART4_EXIT.md](docs/design/PART4_EXIT.md), 18/18 rows verified): body tables
  (`specula-corpus`, [docs/design/CORPUS.md](docs/design/CORPUS.md)), form views & checks
  ([docs/design/FORM.md](docs/design/FORM.md)), light report ([docs/design/LIGHT.md](docs/design/LIGHT.md)),
  SDF proofs ([docs/design/DISTANCE_FIELDS.md](docs/design/DISTANCE_FIELDS.md)), shape library
  (`specula-formae`, [docs/design/FORMAE.md](docs/design/FORMAE.md)), effects library + active WCAG 2.3.1
  Flash Governor + Heskestad `-1.02*D` (`specula-effectus`), parametric human (`caput`, `forma` A13 §3
  chest & O(valence) `subdiv2_pos_at`, 0-ix rest & Male 44/44 strict / Female 42/44 strict (+167.72°
  hip fold, 0 self-ix/flips) functional-ROM `bend`, linear-metre QEM
  `lod.rs`, `homo_body` across all 4,476 corpus bodies & 24 measurements incl. `Homo::forma_marks()` +
  `MeshCrotch`/`MeshArmSpan`), and species-agnostic plans-as-data (`body_plan`, byte-for-byte human
  parity, Samuels 2013 `wolf.plan.json` & `red_fox`).
- **Part 5, the libraries for any game: pushed to `origin/main` at `841b5c05`, review-hardened 2026-12-13 on `m6-part6`**
  ([docs/design/PART5_EXIT.md](docs/design/PART5_EXIT.md), [docs/design/EXEMPLARIA.md](docs/design/EXEMPLARIA.md)):
  17 plans, **78** seeded kinds (**315** pinned hash rows, adding `tiger`/`leopard`/`pig`/`rat`),
  measured primary-skeleton anatomy tests, H10 human motion `<= 1.14 SD`, non-spoofable engine-derived
  `Clip::off_ground`, C2 non-cursorial/elephant stride laws, Witton `223.7 N/m²` winged ceiling, derived
  Beaufort & `preset:open_sea`, `meadow_grass <= 6` tris + E3 blades, `§11.1`/`§11.2`/`§11.4`/`§11.6`
  closures, and all 5 Bucket A cold-agent UX upgrades closed.
- **Part 6, game systems (the rest): merged into `main` at `5534806e`**
  ([docs/design/GAME_SYSTEMS.md](docs/design/GAME_SYSTEMS.md), [docs/design/PART6_EXIT.md](docs/design/PART6_EXIT.md)):
  `specula-fabula` (storyline trees + 4,096-state behavioral solver, 1-hop rational spillover reputation,
  overflow-checked RPG progression & derived-stat AST, BCP 47 voice packs, `StoryLookup`), `specula-audio`
  zero-dep babble synth (`-20.00 LUFS`) + 29-bone lip-flap envelope + `VoiceProvider`/`MusicSetProvider`
  extension traits + BS.1770 `MusicSet` auditor + `fantasy_acoustic`/`synth_scifi` starter sets, engine
  MCP tools (`story_check`, honest `voice_status`, `music_set_check`, `music_set_play`, `audio_preview`
  babble), `specula-ludus` + `shell.rs` Caption Bar/toggle & Voice/Music Directors, and optional
  `specula-sdk`-only modules `games/{fama,gradus,fabula}` + additive `colloquium`/`quaestio` seams +
  7-module multi-ending RPG proof (47 workspace crates total).
- **Part 7, Sepulcra's maps 2 and 3: merged into `main` at `f7083dff`**
  ([docs/design/SEPULCRA_MAPS.md](docs/design/SEPULCRA_MAPS.md), [docs/design/PART7_EXIT.md](docs/design/PART7_EXIT.md)):
  6-face cube (`Face::Bottom`, rim links, `-84°..+86°` orbit + slab AABB clamp, 6-face `Faces` HUD &
  occluded screen-edge threat arrows), `BiomeTheme`/`MapCatalog`, closed 2026-11-24 elemental rulings
  (`3.0 m` `Tumidus`; `roots_burn` + `Sylva` `ward_roots` & Save v4), 1,000-seed sweeps (Map 2 `91.2%`;
  Map 3 `92.6%` vs `47.9%` `no_sylva`), 29 Frost/Volcanic recipes & 9 rigged mobs (`85` studio assets,
  `14` rigged GLBs), active Effectus Flash Governor, 8 elemental SFX + 3 calibrated `music_set` packs,
  `campaign.story.json` babble narrator, and full 521-key `en`/`de` localisation.
- **Part 8, ship + M5 follow-ups + folded security & Part 9 seams: done 2026-12-14 on `main` (`1465cba9`)**
  ([docs/design/SHIP.md](docs/design/SHIP.md), [docs/design/PART8_EXIT.md](docs/design/PART8_EXIT.md)):
  **50 zero-dep crates** (`specula-pack` `.spak` v1 + `PackStack`/`AssetSource` + zero-bypass `licenses.json`
  & Sepulcra 181/181 assets `-71.2%`; feature-gated stripped `specula` + `specula-player` `22.99 MiB` +
  stripped `sepulcra` `25.45 MiB`, `0` TCP ports + `specula export` CLI + `release.json` seal enforcement;
  optional runtime-loaded `specula-steam` `15/15`; 14 shipping settings + Win32 `WindowMode` + scrubbed
  `specula.crash.v1` + `examen crash-triage`; `examen soak` `9,600` ticks / `0` leaks + `examen release-check`
  800p Deck pre-flight; all 4 M5 perf follow-ups; per-user module build isolation + `.specula-used` pruning +
  `JobObject` + note `WriterAuthority` + `Authenticator` seam `P9-A`..`P9-D`).
- **Part 9, per-agent tokens, OS TLS, mods and outside extensions: done 2026-12-15 on Windows (`main`)**
  ([docs/design/CLOUD_SWARMS.md](docs/design/CLOUD_SWARMS.md), [docs/design/MODS.md](docs/design/MODS.md),
  [docs/design/EXTENSIONS.md](docs/design/EXTENSIONS.md), [docs/design/PART9_EXIT.md](docs/design/PART9_EXIT.md)):
  **51 zero-dep crates** (OS CSPRNG + Windows SChannel TLS 1.2/1.3, per-agent bearer tokens + hard
  non-loopback bind gate, `Capabilities`/`RateLimits`/`world_scopes`/`FairQueue`/remote path scrubbing/`artifact_read`,
  `Channel::Door` + `security_kill_remote`, zero-dep `#![forbid(unsafe_code)]` deterministic `specula-wasm`
  default code-mod sandbox + opt-in Windows AppContainer/Restricted-Low-IL `specula-mod-host` OS sandbox,
  `specula.mod.v1` opt-in mods + `--no-mods` + *Sepulcra* opt-in data-mod support, formalized outside-extensions
  contract + `external_consumer` proof; macOS/Linux OS surfaces carried to Part 13).
- **Part 10, the shader language: done 2026-12-15 on `m6-part10` (not merged/pushed to `main`)**
  ([docs/design/SHADER_LANGUAGE.md](docs/design/SHADER_LANGUAGE.md), [docs/design/PART10_EXIT.md](docs/design/PART10_EXIT.md)):
  **52 zero-dep crates** (`crates/specula-shader`, `#![forbid(unsafe_code)]`, `SIMULATION`, 22/22 unit tests), all
  **84** GLSL files (**26** shared + **58** entry stages) ported to `.spesh` with GLSL + `build.sh` retired,
  `examen shaders` (`58/58` `spirv-val.exe --target-env vulkan1.3`, `58/58` MSL 3.x, `58/58` `.spv` sync, `7/7`
  `std430` ABI), RTX 4090 render parity **12/12** scenes (`diff_pixels=0`, `worst_ch_diff=0`, exact `p10`/`p11`/`p12`
  CRCs, 0 Vulkan validation errors), `9/9` `shader_runtime` hot-reload/custom-shader API, `crates/specula` MCP tools
  + `.spak` export, and 2 Adversarial Review rounds closed; **`intel_igpu_verified: false`** (guards hold
  structurally; Metal execution waits for Parts 11 & 13).
- **The research behind parts 4, 5 and 11b** is in
  [docs/research/library/](docs/research/library/README.md) (including Part 11b supplements `B6b`,
  `B13` and `C11`), with a second checker's report on each file; a number is still checked against its
  source as it is typed in. The reference pictures are in a public repository of their own,
  [specula-imagines](https://github.com/IronAdamant/specula-imagines); Specula links to it and
  never depends on it.

## The owner's standing decisions (their words are in the history file, by date)

- **Scope and time:** no deadline, nothing cut ("I need this done right, not rushed"). M6 is the
  proto-1.0, released under a 0.x number for **Windows and macOS** together; Linux follows. The
  shader language comes before macOS; the Mac is last, Apple Silicon only, and is the work of a
  separate instance on the Mac. The crates and the announcement go with the first release; an
  adversarial review comes before any marketing.
- **Rust only, zero dependencies** (AGENTS rules 1 and 16). No new Python, shell or PowerShell.
- **Who builds:** the lead (Fable) leads, monitors and does what needs its class of model;
  subagents, as many as the work needs (2026-11-24), are Opus or Sonnet with a fitting effort
  and never Fable, used leanly (2026-11-27). How many run at once is the owner's word, given
  with each resume ("How agents are run" above).
- **A failure nobody can explain is investigated before the work goes on** (by a fresh agent, or
  by hand when none is allowed). When a number does not move after a fix, read the runs
  request by request. Verify use, not only correctness: do a job cold by hand before paying to
  measure it.
- **Permissions:** a permission refused to Claude is surfaced to the owner and never worked
  around. A subagent that was refused something and asks the lead to do it is refused. Removals
  of old data happen with the owner at the machine.
- **Recordings:** live runs worth showing are recorded, of the engine's window only, failures
  kept; nothing is published before the release discussion. Every asset's making is captured as
  it first comes out, looked at in the engine, mended, and captured again with its numbers.
- **Reference pictures:** whoever places a delivery looks at every picture first. No unclothed
  picture of anyone under 18 or who cannot be shown to be an adult; unclothed adults are kept
  apart; Muybridge's plates are held against his 1887 catalogue of models. Deleting a
  repository is the owner's to run.
- **The libraries** (part 5 and on): models, terrain, assets, water, grass, people with faces and
  hair, all by code, as base templates an agent starts from by name. The shape library must be
  found cheaply by an agent and its forms become sculpt primitives; a project's own recipes get
  a catalogue; the engine tells an agent where everything is, unasked.
- **The order a person or a creature is made in** (2026-11-28; [docs/design/FABRICA.md](docs/design/FABRICA.md)):
  numbers, then the skeleton (which is the rig), then one base surface round it, then detail sculpted on
  at named places, then one mesh; a resize is a change of numbers. The `body` stage is built with a
  person as its first test, and the figure's mends are made there. Noted and not designed: a plan as
  data ("procedurally generated generator"), drawn out of three plans written by hand first.
- **For M6 (owner's 2026-11-16 direction; Parts 6–9 implemented on Windows, Parts 10–14 still pending):** a storyline tree, reputation, an RPG set-up, captions,
  quests, music, all optional data; speech only as the project really has it; Sepulcra ships
  with its three maps, and its balance stays risky; remote agents get no native code, window
  input or module source unless a token names them; light is vendor-neutral, never dependent on
  ray-tracing hardware.
- **Kept for the release discussion:** the raw recordings of 2026-11-12. The eval numbers are
  public as they are.

## On this machine

- `D:/Coding Projects/Specula`: the main checkout (`main` at `5534806e`, active local
  branch `m6-part7` unpushed; earlier Part 4 lanes used `m6-first-hour` / `m6-una`). Claude Code
  is opened here, so the agents' definitions and the instruction files it loads are this checkout's.
- `C:/sf-una`: the working line's worktree (`m6-una`): commits, merges and the gate happen here.
- Since 2026-12-10: thirteen old `target` folders on C: were removed at the owner's word (C:
  342 GB free then), so new lanes are on C: again and build into
  `C:/tg/<lane>`. The day's worktrees are named under "Right now". `C:/sf-una/target` alone is
  149 GB; removing it is the owner's to say. On 2026-12-11, at the owner's word, the four lanes'
  build folders on D: were removed (`D:/tg/elem`, `mach`, `arbor`, `f5`: D: went from 70 to 208 GB
  free; C: 309 GB free): those lanes rebuild at their next run, into `C:/tg/<lane>`. The owner is
  considering a drive of its own for this work, perhaps external.
- `C:/sl-homo` (`m6-homo`): the person's lane, level with the working line. The unmerged lanes'
  worktrees are listed under "Right now".
- Merged and removable when the owner is at the machine: `C:/sf-formae` (`m6-formae`),
  `C:/sl-nerv2`, `C:/sl-nerv3`, `C:/sl-trace`, and nine `worktree-agent-*` branches (43 more
  such branches are not merged and have not been looked at).
  `C:/sf-base`: the engine without the library (the comparison's `none` arm). `C:/sp-audit`: the
  audit worktree of M5.
- `C:/lv/`: scratch, not tracked. `C:/lv/lanes/<lane>/<n>/` holds each agent's handoff and logs,
  `C:/lv/lanes/rev-<lane>/<n>/` each review, `C:/lv/pics/<n>/` the pictures and their checks,
  `C:/lv/lanes/QUEUE.md` the lead's queue of 2026-11-28 (stale). `C:/lev-props*`: the
  comparison's runs.
- Working files that are not tracked: `.swarmwork/m6/part4/` (briefs, review reports,
  `blind/FINDINGS.md`, `STUMBLES.md`, `FIXES.md`). Pictures: `gallery-full/part4/`.
  Since 2026-11-27 `.swarmnotes/` holds Relatum notes only (the owner's notes tool lints every
  file in it): the lanes' rules and decisions (`m6/part4/lanes-2026-11-24/`), the token rule
  (`m6/part4/economy`) and M5's handoff notes. Everything else that used to sit there (briefs,
  review reports, the comparison runs' folders) is in `.swarmwork/`, at the same paths.
- **A build can fail here for memory, with words about something else** ("crate `specula`
  required to be available in rlib format", missing methods, internal compiler errors). The
  cause is one line: "The paging file is too small" (os error 1455; the page file is 4.7 GB).
  `CARGO_BUILD_JOBS=6`, or fewer programs open, and it builds.
- The comparison's harness takes ports 7681 to 7699 (7680 is held by a Windows service).

## Where things are

- **How work runs:** as **lanes**: one subagent per crate/area in a git worktree, each attacked by a
  `lane-reviewer` before merge (`.claude/agents/`), and visual claims checked by `sight-skeptic`
  ("How agents are run" above). Check `git log` and the roadmap ticks for where things stand.
- **The owner's agent tools** are one MCP server, `mem-harness` (AGENTS.md, "Agent tools"): its
  brief at the start of a session gives the Libellus board (what is waiting), the open questions
  and the Relatum rules. The board's project "Next, in order (HANDOFF 2026-12-09)" mirrors the
  order above; this page is the record, the board the working list.
- **Lessons:** reviews keep finding real bugs (determinism leaks, unbounded work, device loss, stale caches), so
  keep the rounds; after round 3-4 the integrator verifies narrow final fixes. Measure with the game running, not
  only static worlds (the first draw cache was slower in play). Several sessions share the GPU and ports 7460-7499;
  stop engines by PID only. Usage limits interrupt lanes: resume each with SendMessage.
- **Game docs:** [DESIGN.md](games/sepulcra/DESIGN.md) (sim rules, numbers), [STYLE.md](games/sepulcra/STYLE.md)
  (Claude's style bible draft), in-game test plan [TESTPLAN.md](games/sepulcra/TESTPLAN.md). Capture:
  `docs/fidelity/sepulcra_slice_hud.png`. How the game was chosen: [docs/GAME_SELECTION.md](docs/GAME_SELECTION.md).
- **Measuring:** `python scripts/perf_baseline.py` (see [perf/README.md](perf/README.md)); the `perf_frame` tool
  in a running engine; `cargo run --release -p specula-gpu --example bench`; Sepulcra's headless sweep
  (`cargo run -p sepulcra --example headless --release -- --layout all --sweep 1000`); `scripts/swarm_drill.py`
  for agent throughput.
- **Scripts keep their hands off the machine's human** (owner, 2026-11-13: "I can see the agent moving my
  cursor around while I'm reading"). A script never moves the mouse pointer, presses keys or buttons for the
  person, or takes the keyboard from the window they are in: it posts messages to the engine's own window
  and uses the protocol; a pointer over the engine's window is handled by moving that window
  (`specula_mcp.clear_of_pointer`); script-started engines open with `--no-activate`.
  `crates/specula/tests/script_settings_guard.rs` holds it.
- **Recordings show the engine's window only.** `scripts/window_recorder.py` records one window as an
  animated PNG (it asks Windows for that window's contents, so the desktop and other programs can't be in the
  picture); `python scripts/eddraw_check.py --record` uses it. Never record the screen.
- **Visual history (owner, 2026-10-18, "for historical review"):** [docs/gallery](docs/gallery/README.md). After
  every live run (tests, playtests, assets, animation, physics, navigation), add 2-6 representative captures with
  `python scripts/gallery.py add ...` (`gallery.py subjects` lists the subjects; `dupes` and `drop` keep it lean). Thumbnails
  are tracked; full-size originals go to the main checkout's gitignored `gallery-full/`.
- **The plan with checkboxes:** [docs/ROADMAP.md](docs/ROADMAP.md).
- **Decisions and architecture:** [docs/ENGINE_PLAN.md](docs/ENGINE_PLAN.md).
- **Hard rules:** [AGENTS.md](AGENTS.md).
- **Open owner decisions:** the one list is [below](#open-owner-decisions).
- **Design research:** [docs/design/](docs/design/) (determinism, physics, animation, procedural modelling, UI).
- **Engine survey:** [docs/research/ENGINE_SURVEY.md](docs/research/ENGINE_SURVEY.md) compares Unreal, Unity and
  Godot with Specula, lists the gaps (now in the roadmap, marked ➕), covers Unreal's stutter problems, and explains
  where Specula can actually win.
- **Rust at scale:** [docs/research/RUST_AT_SCALE.md](docs/research/RUST_AT_SCALE.md) covers how compile times,
  unsafe code and the language's strictness become strengths (Rust track in the roadmap). Measured on 2026-10-13:
  clean build 8.2 s, incremental 1.2–2 s.

## The vision, in the owner's words

> "AI agents are meant to work through this engine, building multiple parts of a world/game in the real time."
>
> "I'd like to enable myself, as well as smaller studios to compete with entire larger companies via AI agent swarms."
>
> "The swarm track is the primary. This is meant to allow games to be iterated rapidly via AI agent swarms."
>
> "For devs that just want AI agents such as yourself and your swarm to complete entire game... This is it."
>
> "I'd like it to make it easier to make games that are actually optimised to run on lower platforms, as too many games
> are made through Unreal Engine and it's caused a lot of efficiency issues."
>
> "The reason you're working on this project is because unlike earlier generations, you have taste baked in and that's
> valuable to this project."
>
> "Figure out how we can bring this engine to full production stage as soon as possible."
>
> "What they got were tacked on, and I think this will be difficult, even with AI agents to convert it from original
> human tools that have a lot of issues in them, so getting there a-fresh from the slate is the key here. And Rust is
> fundamentally as efficient as C++ and safer even for games to be made that way."
>
> "Nothing is left out. I accept how long it will take it to push to live production."

Specula is a **zero-dependency, agent-native game engine and editor in Rust**. Agents are the primary users, and the
human editor is built on the same protocol they use. The owner (GitHub **IronAdamant**) is building an original game on
it with Claude, starting now.

In practice that means six **foundations** that apply to every change from M1 onwards (details in ROADMAP.md):
- **F1 Swarm-first.** The swarm track is the primary track.
- **F2 Determinism.**
- **F3 Low-end performance.** The Intel iGPU is the reference device.
- **F4 Physics and animation designed in** from the start.
- **F5 Humans optional, never locked out.** Devs can click, point, draw and drag in a Rust editor UI if they want to,
  but agents must be able to build the whole game without it.
- **F6 Portable by design.** Mobile comes after v1.0 (the owner isn't familiar with it yet), but nothing may assume a
  desktop, x86 or a keyboard, so the port stays cheap.

## What works today

- **Run it:** `cargo run -p specula` opens a window and serves MCP at `http://127.0.0.1:7471/mcp`; Claude Code opened
  in this folder connects through `.mcp.json`. With no argument the window shows the **start screen** (the
  projects worked on, the last one first); from a shell, `specula projects`, `open --last`, `new NAME`, `list`,
  `tools`, `call TOOL '{json}'` and `stop` do the same and find a running engine
  ([docs/design/LAUNCH.md](docs/design/LAUNCH.md)). Sepulcra: `cargo run -p sepulcra-app --release -- --port 7486 --
  --seed 7` (see its TESTPLAN.md).
- **Flags:** `--port N`, `--headless`, `--adapter discrete|integrated|<index>`, `--size WxH`, `--captures DIR`,
  `--worlds DIR`, `--world NAME` (autosaves to `worlds/NAME/`), `--cache DIR`, `--assets DIR`, `--style FILE`,
  `--perf FILE`, `--settings DIR|off` (a hosted game's player settings: per user with a window, none headless;
  scripts pass `off`), `--paused` (start with the clock stopped, for replays), `--response-format concise|detailed`,
  `--tools-default core|all` (agents list 6 core tools unless they ask; `.mcp.json` and the scripts ask for all),
  `--owner NAME` / `--lead NAME` / `--reviewer NAME` (operator grants: roles are never self-declared),
  `--trace DIR`, `--trace-file on|off`, `--strict-budget` (an engine-thread stall fails the run), `--terrain on|off`,
  `--no-activate` (the window opens behind the others without taking the keyboard from the window you are in:
  the scripts pass it), `--project DIR` (the engine starts in that folder, as a project), `--run` (a project's
  modules are loaded at start, as an owner or a granted lead last built them; `--run-as-is`: whatever is on
  disk now), `--script FILE` (a headless run by a script, then the engine ends: `specula run` writes the file
  and reads the answer), `--launcher` (the start screen, as with no argument), and `-- GAME ARGS` for a hosted game. Agent
  names are plain ASCII.
- **Answers are concise by default** on the heavy tools; pass `response_format: "detailed"` (per call, or once in
  `agent_hello`) for everything. Repo scripts use `scripts/specula_mcp.py` or `specula_mcp.detailed()`.
- **Tools:** `specula tools` from a shell, or `tools_catalog` in a running engine, lists them by family with
  a line each; every tool's schema is in `tools/list`. (The list by family that stood here is in the
  history file.)
- **Rendering:** Vulkan render graph, PBR-lite and stylised materials, directional and point lights, shadow maps,
  post (tone mapping, FXAA, LUTs), sky, glass, instancing, culling, LODs, GPU skinning, 2D sprites, tilemaps and
  vector shapes, a UI overlay. Reversed Z.
- **Simulation:** fixed-tick clock, seeded RNG streams, deterministic maths (`dmath`), ordered containers, a
  journal-replay test that reproduces `world_hash` in CI.
- **Game-side crates:** `specula-anim` (A1-A3: clips, graphs, IK, motion generators and checks), `specula-audio`
  (WASAPI, procedural 3D audio, Ogg/Vorbis, streamed music), `specula-input` (keyboard, mouse, XInput gamepads),
  `specula-text` (fonts, GPU text, editing), `specula-ui`, `specula-lingua` (string tables, plural rules),
  `specula-tempus` (timelines and camera rails), `specula-model` (procedural modelling), `specula-gltf` (import
  and export).
- **Size:** about 396k lines of Rust (2026-11-14): 370k in 27 engine crates and 26k in 8 game crates (Sepulcra's
  rules and app, the Ambulo example module and five gameplay modules); 3,049 tests in the gate (2026-11-16). **Zero
  third-party crates.** The Rust toolchain's own linker; Vulkan, XInput and AVRT are loaded at runtime.

**What it can't do yet:**
- **Pay for itself at small sizes.** A medium game (menus, settings, two languages, waves) built through the
  engine costs about a quarter more tokens than the same game built without it by the same model, with the
  same checks passed; a change to an existing game about a half more; a one-screen game about three fifths
  more (1.22, 1.47 and 1.61 times, measured 2026-11-17 after six passes at the first hour; the measurement
  before, the first without a fault of the builders' shell that had flattered the engine, was 1.28, 1.25
  and 1.85, and the plain builds alone move by a sixth between two measurements; it was 4.0, 2.2 and 6.8
  the day before). What is left is the first meeting: the guide and the sample read before a line is written, which
  these sizes do not pay back ([docs/design/LEVERAGE.md](docs/design/LEVERAGE.md)). M6's work, still.
- **Polish human form & bind live lip-flap to scene rigs.** M6 Parts 4–6 delivered parametric human
  bodies (`specula-corpus` + `homo_body` / `homo_head`), 78 seeded library kinds (`specula-exemplaria`),
  and optional story/reputation/RPG/voice/music-set systems (`specula-fabula` + `games/{fabula,fama,gradus}`
  + `specula-audio` babble/music sets on local `m6-part6`). What remains: Part 11b silhouette/realism
  polish and direct entity-speaker rig binding driving Part 5's 29-bone facial rig (`jaw`/`mouth_*`)
  from `AudioService::sample_lip_flap` (currently exposed in `audio_levels` and `shell.rs` `caption.lip_flap`).
- **Give a module-built game full accessibility & world-reading shell screens.** A project with a game
  file has screens, strings by language, saved settings, a title, pause, an outcome, a score, and a
  persistent `captions` toggle + Caption Bar without an executable of its own (the project shell). Not
  yet: key rebinding screens, colour-vision themes, and conditions that read the world (a condition
  reads what the modules keep, the settings and the run).
- Sepulcra uses physics only for its shamblers' ragdoll deaths (gameplay is still rules, not physics). It runs on its
  Rust rules by default (`--rules lex` plays it from Lex). Modules can't load off Windows yet (no `dlopen`), and a
  module stuck in a loop that makes no requests can't be preempted.
- **Windows only** at runtime: other platforms compile but report "unsupported" (Vulkan loading isn't implemented
  off Windows yet). CI has no GPU, so rendering is checked by hand with `scripts/window_check.py`.
- **Localhost only:** no per-agent auth tokens yet, so the server must never bind beyond loopback.
- **The window's own auto camera** (no camera set) still fits every object, so one far-away object shrinks it; `sight_frame` leaves outliers out and names them.

## How the owner likes to work

- **Subagents:** they asked for subagents on milestone builds, with **adversarial review before advancing** a
  milestone. They want nothing left open.
- **Pushing:** push only when asked. They usually say "push please".
- **Honesty:** they value directness and corrections. When they believed Bevy was "the first editor that works with
  Rust", a gentle correction was welcome: Bevy is code-first, and Fyrox and Godot-rs exist.
- **Their own builds:** they asked for things built by us rather than borrowed ("full control"), for example their own
  linker. The agreed compromise: the toolchain linker plus raw-dylib already removes third parties, so the custom
  linker is parked as a long-term option.
- **Naming:** Latin-style names.
- **Test steps:** in-game test plans as `- [ ]` checklists (they use Obsidian).
- **Other work:** Fallout 4 mods in `D:\Coding Projects\AgentCreationKit`. A peer Claude session there once committed
  work by mistake, so check `git log` before committing.

## On the development laptop: what never to do

These held all through M5 and were written down nowhere in the repository until 2026-11-16.

- **Push only when the owner asks**, and only what that go-ahead named. A plain push of `main`; never a
  forced one.
- **Never run `rustup update` or change the default toolchain.** It is the owner's (1.99.1 when this was
  written). The repository's `rust-toolchain.toml` pins its own version (1.100.0), which rustup installs
  beside the default and uses in this checkout only.
- **Never delete** `target/m4-exit-approved/` and `target/m3-exit/` (the exit evidence the owner
  approved), `gallery-full/` (the gallery's full-size originals, and the raw recordings of 2026-11-12
  the owner has yet to decide on), or `.specula-cache/`. A `cargo clean` in the main checkout takes the
  first two with it: build into another folder with `CARGO_TARGET_DIR` instead of cleaning.
- **Nothing private in a tracked file or a commit message:** the owner's Windows user name, e-mail
  address, home folder paths and where their diary is kept. The repository is public.
  `tools/examen/tests/private_paths.rs` holds part of this; read a commit before it is pushed. No
  session or share links (AGENTS rule 11).
- **Hands off the person at the machine:** never move their pointer, press keys for them, take the
  keyboard's focus, raise a window over theirs or touch their clipboard. Never record or capture the
  screen: the engine's own window only.
- **An engine you start for a probe** gets `--settings DIR` or `--settings off`, and with a window
  `--no-activate`. Never start the executable with no arguments in a probe: that is the start screen,
  with the person's own list of projects, and that list never goes into a tool's answer, a capture or a
  trace.
- **Loopback only.** Never bind `0.0.0.0`, even to try a port.
- **Stop engines by their process id** (or `specula stop --settings DIR`), never by name: other sessions
  run engines too, on ports 7460 to 7499 and 7471. Take a range of your own (the live checks start at
  7720).
- **A probe that writes into assets works on a copy** of them in a scratch folder.
- **Leave the owner's other repositories alone** (their seven agent tools and the rest beside this
  folder): read them, never change them.
- **Never a bare `git stash`:** the stash is shared by every worktree and session. Set work aside with a
  commit on a branch.

## Gotchas that cost time

- **The gate's speed step failed for the machine's load** (four gates, 2026-11-23 to 28, none for the code:
  one test read 220 ms quiet and 1,254 ms beside ten builds). It now scales the budgets by a reference
  workload's time against this checkout's best (`<target>/gate/speed-reference.txt`). Its line says the
  factor. Past 8 it fails as too loaded. Deleting that file makes the next run the new best.
- **`RUSTFLAGS`:** an environment `RUSTFLAGS` *replaces* the config's flags. Use
  `RUSTFLAGS="-Dwarnings -C link-self-contained=yes"`.
- **One crate per DLL:** on windows-gnu, two crates importing the same DLL via raw-dylib → the second one's imports
  silently vanish.
- **Linker on PATH:** the LLVM-MinGW gcc first on PATH lacks libgcc (the bundled linker avoids it). In Git Bash, `link`
  is coreutils, not MSVC.
- **Shaders:** compile with `--target-env=vulkan1.3`, or you'll chase phantom shader mismatches. The SDK is at
  `C:\VulkanSDK\1.4.363.0`, and `VULKAN_SDK` isn't in the shell environment.
- **Python:** `-I` ignores `PYTHONIOENCODING`, so keep script output ASCII. Scripts that launch the engine must set its
  working directory or pass `--captures`.
- **Live check:** CI has no GPU. After GPU or window changes, run `python scripts/window_check.py` and **open the PNGs**.
- **MCP tool names:** no dots, because Claude Code rejects them.
- **Disk:** drive D: is nearly full; lane worktrees each grew 8-15 GB of `target/`. Build into C: with
  `CARGO_TARGET_DIR` (lanes use one folder each), and delete a merged worktree's `target/`.
- **An executable keeps the folder it was built from.** A game finds its assets there. A target folder moved
  to another worktree still holds the old worktree's executables until they are built again: M5's final audit
  ran 17 checks into failures on such a build (no recipes, no timelines, no grass) before it built its own.
  The live checks' runner (`examen live`) builds first; do the same before any live check in a new worktree.
- **Two style files, two jobs.** `style.json` is what models are built under (materials and palette for
  recipes): the nearest one from a recipe's folder up to the assets root, or the file `--style` names. A
  recipe's `model_build` is refused until there is one, and a new project has none yet (ROADMAP M6).
  `style.toml` is the studio's measurable rules (budgets, scale, palette distance, naming, motion
  thresholds) that `style_check`, `studio_check` and the galleries read. Sepulcra has both in
  `games/sepulcra/assets/`. Writing one where the other is wanted gives an error about a file that
  looks present.
- **A file's time says less than it seems.** It moves in steps of the clock (1 to 16 ms on Linux and
  Windows, a second on some file systems), and a copy carries the copying's time on Linux and its
  source's on Windows. A cache or a test that tells two writes apart by time alone works on one system
  and fails now and then on the other. The model library waits until a time is two seconds old before it
  compares with it; tests give files their times (`models::tests::set_time`) and hold the clock still
  (`NOW`) where "fresh" and "old" matter.
- **On Windows a module's build folder can be too deep to link.** rustc hands the linker a long list of
  arguments in a file inside the build (`<cache>/modules/<name>-<hash>/debug/build/<package>/<hash>/out/
  rustcXXXXXX/linker-arguments`), and the Rust toolchain's linker opens a path of at most 259 characters. One
  past that it reads none of its arguments and fails with words about something else (`liblto_plugin.dll not
  found`). For a module named `ambulo` that is a project folder deeper than about 150 characters: rare for a
  person's project, common for an agent's scratch folder. The engine names it (`logic_build` answers
  `build_path_too_long` with the file, its length and the limit); `--cache DIR` in a shorter folder, or a
  shallower project, builds. M5's last audit met it as one failed check out of 70, in an output folder
  one character deeper than the audit before it; the runner (`examen live`) refuses an `--out` that deep
  before it starts. Give an audit a short folder.
- **A newer Rust is a change, so the version is pinned** (`rust-toolchain.toml`, 1.100.0 since 2026-11-16;
  AGENTS rule 16). Why: the push that ended M5 passed the gate here on 1.99.1 and failed CI on 1.100.0,
  released six days before: its Cargo lays the target folder out differently (`build/<package>/<hash>/out/`
  where `deps/` was), the module build service looked for a module's dep-info in the old place, and every
  module build was refused. The engine reads both layouts now. CI used to install whatever stable was
  newest; it now installs the pinned version, and a weekly job tries the newest and blocks nothing.
- **The declared minimum Rust changes what clippy asks for.** Clippy leaves out a suggestion that needs a
  newer Rust than `rust-version` declares. Moving that from 1.85 to the pinned 1.100.0 switched two lints
  on at 153 places (`is_multiple_of`; `as_chunks` for `chunks_exact` with a constant size), in code nobody
  had touched: 134 fixed by `cargo clippy --fix`, 21 by hand. Expect the same at every move of the pin.
- **Text files are LF in every checkout** (`.gitattributes`, held by `crates/specula/tests/line_endings.rs`).
  Before it, a file written on this machine kept its LF until git next touched it and was CRLF in every fresh
  checkout: a guard that matched a line with its `\n` passed the gate in the lane's tree and failed in a
  fresh one. A checkout made before 2026-11-15 keeps its CRLF files until git rewrites them; tests must pass
  with either. A script that edits a tracked source and puts it back handles bytes: Python writes text as
  CRLF here, and `trace_check.py` handed `games/ambulo/src/lib.rs` back changed while its own comparison,
  made as text, passed. The runner now fails a check that leaves the checkout changed (git's status
  after each one).
- **Python on Windows reads text in the system's code page.** Every script names `encoding="utf-8"`, for
  files and for processes read as text (`script_settings_guard.rs` holds it).
- **Python's connect with a timeout, on Windows, often takes 10 to 26 ms** (a connect takes 0.1 ms). Through
  `urllib.request.urlopen(req, timeout=...)`, a connection a call, about one call in seven waited, and a
  check that timed a call read it as the engine's. Scripts reach an engine through `specula_mcp`'s `urlopen`,
  `connect` and `Connection`, which set the timeout after the connect (the same guard). When a call looks
  slow from a script, read the engine's own record of it first (`trace_call`): it said 0.1 ms.
- **Firewall:** never bind `0.0.0.0`, even to test a port: Windows asks about every new binary that listens beyond
  loopback (leases read the OS listener table instead).

## Open owner decisions

This is the **one list** of decisions waiting for the owner (other docs link here instead of keeping their own;
`tools/examen/tests/docs_links.rs` checks it isn't duplicated). Remove an item once it's decided and record the
answer where it applies. What was decided is recorded by date in [HANDOFF_HISTORY.md](HANDOFF_HISTORY.md).
Not decisions of this kind, and also with the owner: the seven items of
[docs/M5_CHECKLIST.md](docs/M5_CHECKLIST.md) that keep a part for them (none has failed), the raw
recordings of 2026-11-12 (kept, for the release discussion), an Apple Developer account (theirs to talk
through with the instance on the Mac), and a Steamworks app ID (later).

**None open right now.** The two 2026-11-24 elemental Sepulcra items (`Tumidus` blast radius locked
at `3.0 m`; burning Wave-5 roots + `Sylva` `ward_roots`) were decided 2026-12-13 and recorded in
[games/sepulcra/DESIGN.md](games/sepulcra/DESIGN.md) ("What the owner decided (2026-12-13, M6 Part 7)")
and [docs/design/SEPULCRA_MAPS.md](docs/design/SEPULCRA_MAPS.md).

## Claude's opinions and thoughts

**What is strong** and **what worries me** (written in October 2026 and still held: zero-dep suits
agents, sight from data, scope, coordination, content, competition, tokens) are in the history file, at its end.

**How M4 ran** (2026-10-28 to 2026-10-30) and **how M5 ran** (2026-11-06 to 2026-11-15, with what
to keep for M6) are in the history file, at its end.

**Recommendations for the next session** (October and November 2026) are in the history file, at
its end; the order of work is "Next, in order" above.
