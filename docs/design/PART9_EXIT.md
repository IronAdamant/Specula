# Part 9's exit verification (2026-12-15)

Verification record for ROADMAP M6 Part 9, "Per-agent tokens, OS TLS, mods and outside extensions"
([CLOUD_SWARMS.md](CLOUD_SWARMS.md), [MODS.md](MODS.md), [EXTENSIONS.md](EXTENSIONS.md)),
developed on `m6-part9` (branched off `main` at `1465cba9`) through final code commit `777a9470`
plus two independent Adversarial Review rounds (50 Round 1 + 28 Round 2 = **78** findings closed)
and full `examen gate` verification on Windows (`rustc 1.100.0`, NVIDIA GeForce RTX 4090 Laptop GPU).
Every number below comes directly from checked builds and recorded test output.

## A. Track A — Per-agent tokens, remote hardening & Windows SChannel OS TLS

- **OS CSPRNG & Windows SChannel OS TLS (`crates/specula-sys`, 33/33 tests PASS; zero hand-rolled crypto, `AGENTS.md` rule 12):**
  - `specula_sys::random`: runtime-loaded `bcrypt.dll` (`BCryptGenRandom`) on Windows and `/dev/urandom`
    on Unix + constant-time `constant_time_eq`.
  - `specula_sys::tls`: runtime-loaded Windows SChannel TLS 1.2/1.3 via `secur32.dll`, `crypt32.dll`,
    and `ncrypt.dll` (all loaded strictly from `System32` via `Library::open`), supporting production
    `CurrentUser\MY` SHA-256 cert thumbprint selection and an ephemeral CNG-key self-signed test
    identity cleaned up unconditionally in `Drop`. Hardened in Reviews 1 & 2 with single-pointer
    `SecHandle` shutdown, checked `SECBUFFER_DATA`/`SECBUFFER_EXTRA` bounds, `MAX_EMPTY_RECORDS = 8`,
    and `MAX_INCOMPLETE_STEPS = 16` deadline yields.
- **Protocol auth, DNS-rebinding defense & per-token caps (`crates/specula-protocol`, 66/66 tests PASS: 31 lib + 35 `mcp_http`):**
  - Extended `SessionAuth` (`Capabilities`, `RateLimits`, `allowed_tools`, `world_scopes`), strict
    `Host`/`Origin` allow-list (validating port `1..=65535`, blocking DNS rebinding), bare pre-auth
    `401` before reading bodies, per-IP and per-token connection/session caps, live role-downgrade
    refresh keyed strictly by `token_id`, `TlsServerAcceptor` integration with persistent post-handshake
    `DeadlineTcpStream` deadlines (`Head`/`Body`/`Linger`), and `KillSwitch` immediate teardown.
- **Engine tokens, capabilities, rate limits, fairness, hygiene & door (`crates/specula`, `cloud_swarm_e2e` 6/6, `remote_path_guard` 8/8 PASS):**
  - `specula::tokens`: `specula token new|list|revoke` CLI (`--tokens`, `--require-tokens`, `--bind`,
    `--tls-cert-thumbprint`, `--allowed-host`, `--remote-pause-threshold`), OS SHA-256 token digests
    (plaintext printed once), live in-memory reload with Windows sharing retry before fail-closed,
    and hard non-loopback `--bind` refusal unless **both** tokens and OS TLS are enabled (error text
    recommends Tailscale / SSH / WireGuard loopback tunnels first).
  - `specula::ratelimit` & `specula::schedule::FairQueue`: per-token call/byte/disk quotas and
    64-agent fair scheduling (`hostile_64_agent_saturation_fair_queue_prevents_starvation`).
  - `specula::remote_hygiene` & `artifact_read`: generic host-path scrubbing (`C:\...`, UNC, `/home/...`,
    `/Users/...`, `file:///` UTF-8-safe byte scan) on remote errors/responses, bounded capture-path
    confinement (`safe_path::capture_file`), and remote capture readback via `artifact_read`.
  - `specula::write_policy` & `playtest_engine`: structural `world_scopes` enforcement inside
    `write_policy::{commit, undo, check_game}` (rolling back out-of-scope edits), `save_read`
    disk/scope gating, and full capability/scope/rate-limit/worker-quota/revocation/kill-switch
    enforcement across every `playtest_run` sub-step.
  - `specula::inputguard`: `Channel::Door` + `security_kill_remote` + `--remote-pause-threshold`
    auto-pause while local human sessions stay unaffected.

## B. Track B — Dual untrusted code-mod sandboxes, opt-in mods & outside extensions

- **Zero-dep deterministic WASM sandbox (`crates/specula-wasm`, 51st workspace crate, 21/21 tests PASS):**
  - `#![forbid(unsafe_code)]`, zero third-party crates, classified in `SIMULATION` (`determinism_lints`
    4/4 PASS with byte-identical `clippy.toml`).
  - Supports WebAssembly 1.0 MVP + modern `rustc` defaults (sign-extension, nontrapping float-to-int,
    bulk-memory), canonical NaN deterministic floats (`float.rs` using integer bit math), strict
    binary validator (`MAX_INSTRUCTIONS`, `BrTable` target-count fuel/validation, declarative elem
    bounds), proportional call/branch/local fuel metering, memory/call-depth caps, `specula-sdk` host
    bridge (`#[cfg(target_arch = "wasm32")]` ABI export support in `specula-sdk`), and an end-to-end
    real `rustc --target wasm32-unknown-unknown` compiled module test.
  - `targets = ["wasm32-unknown-unknown"]` added to `rust-toolchain.toml` and `.github/workflows/ci.yml`
    for zero-setup contributor builds.
- **Unified `SandboxHost` + Windows OS native sandbox (`crates/specula-logic`, 66/66 tests PASS: 65 lib + 1 `hostile_modules`):**
  - Default code-mod policy (`allow_code_mods: true`): **`WasmSandboxHost` (`specula-wasm`)**.
  - Separate opt-in native policy (`allow_native_code_mods: true`): **`OsProcessSandboxHost`**
    launching `#![forbid(unsafe_code)]` `specula-mod-host` inside Windows AppContainer (or fail-closed
    Restricted Token + Low Integrity Level `S-1-16-4096` + `TokenMandatoryPolicy = 27 (NO_WRITE_UP)`)
    + suspended `JobObject` (`max_processes = 1`, memory cap, UI restrictions) + `suppress_crash_dialogs`
    (`SetErrorMode` preventing WER hangs) + dedicated timeout-bounded `stdin` writer thread + `TAG_BOOT`
    anti-downgrade protocol.
  - Proved against hang/timeout, `stall_stdin` 20 KiB pipe stall, stdout flood, `abort()` crash,
    OOM, tampered DLL bytes, child-spawn escape, medium-IL write escape, and parent-env secret leakage.
- **Opt-in `specula.mod.v1` data/code mods & *Sepulcra* dogfooding (`crates/specula-pack` 27/27, `crates/specula-player` 7/7, `mod_sandbox_e2e` 6/6 PASS):**
  - `specula.mod.v1` manifest validation, topological dependency resolver, override & conflict reporting,
    case-insensitive reserved-file protection (`MOD.JSON`, `assets/game.json`), pre-inflate size caps
    (16 MiB WASM / 64 MiB Native / 128 MiB cumulative), `specula mod pack|check|list`, MCP `mod_list`
    & `mod_conflicts`, `--no-mods` safe mode, and cascading quarantine pruning in `specula-player`.
  - Wired opt-in data-mod support into *Sepulcra* (`games/sepulcra-app`) while keeping default/disabled
    *Sepulcra* replays and base packs untouched.
- **Outside extensions contract (`docs/design/EXTENSIONS.md`, `docs/design/MODS.md`, `external_consumer` 5/5 PASS):**
  - Formalized compile-time Rust extension traits (`VoiceProvider`, `MusicSetProvider`, `StoryLookup`,
    `AssetSource`, `Authenticator`, `specula_sdk::Module`) and out-of-process MCP/CLI bridge contracts,
    proved by standalone `crates/specula/tests/external_consumer.rs` with zero changes to Specula's
    workspace-only `Cargo.lock`.

## C. Adversarial Review Rounds 1 & 2 and gate-caught fixes

- **Adversarial Review Round #1 (`f70514c1` — 50 findings closed across Track A & Track B):**
  - Closed 30 Track A and 20 Track B findings across SChannel handshake/renegotiation, OS sandbox
    `TokenMandatoryPolicy = 27` (`NO_WRITE_UP`) & `whoami` Low-IL verification, WER crash-dialog
    suppression, protocol pre-auth/token-switching/IP-cap hardening, `toolkits.rs` `NOT_IN_A_KIT`
    coverage, WASM validator/memory/float determinism, and `.spak` mod confinement.
- **Adversarial Review Round #2 (`e18751b7` — 28 findings closed across Track A & Track B):**
  - Track A (16): `playtest_run` full capability/scope/rate-limit/worker-quota/revocation/kill-switch
    enforcement (`R2-C1`), structural `world_scopes` rollback in `write_policy` + `save_read` gate
    (`R2-C2`), `same_identity` live role-downgrade fix (`R2-C3`), `packet_path` capture confinement
    (`R2-C4`), post-handshake SChannel empty/incomplete record & `DeadlineTcpStream` hardening (`R2-C5`),
    zero engine-thread disk I/O in `sessions()`/`is_token_active_at` (`R2-H1`), single `*mut SecHandle`
    & checked `SecBuffer` bounds (`R2-H2`), UTF-8-safe `file:///` scrubber (`R2-H3`), scope arg & cursor
    fixes (`R2-H4`, `R2-H5`), pre-body custom auth & port validation (`R2-M1`..`M4`, `R2-L1`..`L2`), and
    `clock_guard` sleep elimination.
  - Track B (12): dedicated `stdin` writer thread with deadline timeout & non-blocking `Drop`
    (`CRITICAL-1`), `TAG_BOOT` anti-downgrade (`CRITICAL-2`), single-open cascading host quarantine
    (`HIGH-1`), zero-alloc `BrTable` validation/fuel & local/call/branch proportional fuel (`HIGH-2`,
    `HIGH-3`), pre-inflate code-mod size ceilings (`HIGH-4`), protocol error & staging cleanup (`MEDIUM-1`..`4`),
    and ancestor symlink/overlap checks (`LOW-1`, `LOW-2`).
- **Gate-caught fixes (`777a9470` — 2 items closed):**
  - Fixed a real async-sync race in `crates/specula/src/project_engine.rs` where synchronous
    `project_put`/`project_remove` called `self.project.refresh(path)` twice including while an
    in-flight background `ProjectSync` worker was executing `write_entry` -> `stamp()`, occasionally
    misreading our own pending write as a stale external edit (`taste::tests::gallery_apply_and_review_decide_...`).
  - Scoped `specula_sdk::abi::status` inside the Windows debug block of `crates/specula/tests/mod_sandbox_e2e.rs`
    to clear Linux `clippy` `-D warnings`.

## D. Full workspace gate & guard verification (`777a9470`, `rustc 1.100.0`, RTX 4090 Laptop GPU)

- **Workspace footprint:** **51 zero-dependency crates** (`Cargo.lock` workspace packages only),
  84 files changed (`+32,816 / -691` lines on `m6-part9` vs `main`).
- **`examen gate --all --jobs 6` on `777a9470`:**
  - `rust`: `rustc 1.100.0 (0ef1bc386 2026-11-09)` matches `rust-toolchain.toml` pin.
  - `gpu`: `1 adapter(s): NVIDIA GeForce RTX 4090 Laptop GPU`.
  - `tests`: **5,672 passed, 0 failed** (`exit 0`, 3,637 s; +154 tests vs Part 8's 5,518).
  - `repeat-1..5` (16 threads): **5/5 `exit 0`**, **1,654/1,654** each (**0 flakes**).
  - `slow-workers` (30 ms delay): **`exit 0`**, **1,654/1,654**.
  - `clippy` + `clippy-linux` (`-D warnings`): **both `exit 0`** (plus stripped `--no-default-features`,
    `wasm32-unknown-unknown`, and Linux cross-checks verified clean).
  - `build-debug` + `build-release`: **both `exit 0`**.
  - `speed`: 46/47 in `--all` (1 transient cold tick-0 blip on untouched `elementa` right after a 53 s
    test-binary relink; alone `0.602 ms` vs `4.0 ms` budget), followed immediately by
    **`examen gate --only speed --jobs 6`: `exit 0` in 1m 28s** across all **47/47** named speed tests
    across all **12** crates (load factor `1.34x-1.58x`).
- **All 13 workspace guards + 3 doc guards PASS:**
  - `zero_dep` (1/1), `dll_owners` (1/1), `determinism_lints` (4/4), `write_policy_guard` (8/8),
    `authority_guard` (3/3), `inputguard_guard` (7/7), `engine_thread_guard` (3/3), `disk_guard` (4/4),
    `wholesale_guard` (2/2), `clock_guard` (10/10), `print_guard` (2/2), `ship_strip` (5/5, 0 TCP
    listening ports on stripped binaries), `remote_path_guard` (8/8) = **58/58 PASS**.
  - `specula-examen`: `docs_links` (3/3), `line_endings` (1/1), `private_paths` (3/3), unit tests (87/87).

## E. What was NOT verified, honest limits & Part 13 macOS / Linux carryover

1. **Part 13 macOS / Linux OS carryover (tracked in [ROADMAP.md](../ROADMAP.md#part-9-os-carryover-checklist-for-part-13-macos--linux), [CLOUD_SWARMS.md](CLOUD_SWARMS.md), [MODS.md](MODS.md)):**
   - **Transport TLS (`specula-sys::tls`):** Windows SChannel implemented; **macOS** `Network.framework`
     TLS (Keychain identity) lands in Part 13; **Linux** stays tunnel-only (`SSH`/`WireGuard`/`Tailscale`).
   - **OS CSPRNG & SHA-256 (`specula-sys::random`, `specula-sys::digest`):** macOS `SecRandomCopyBytes`
     and `CommonCrypto` `CC_SHA256`, plus Linux OS-less digest policy, land in Part 13.
   - **Native OS code-mod sandbox (`specula-sys::sandbox` / `specula-mod-host`):** Windows AppContainer /
     Restricted Token + Low-IL + `JobObject` implemented; **macOS** Seatbelt / App Sandbox + `rlimit`
     and **Linux** user/mount/net namespaces + `seccomp-bpf` + `rlimit` land in Part 13.
   - **Portable WASM sandbox (`specula-wasm`):** already compiles cleanly on Linux and `wasm32`; ARM64/x64
     bit-identical execution parity on macOS and Linux will be verified natively in Part 13.
2. **Production WAN swarm & signed `CurrentUser\MY` cert:** Automated SChannel TLS tests exercise
   an ephemeral CNG self-signed cert and loopback sockets alongside the 64-agent fair-queue/token/scope
   E2E drills (`cloud_swarm_e2e`, `mcp_http`), rather than a live multi-host WAN Claude Code swarm over
   an enterprise CA cert.
3. **Single-GPU host limit:** Intel reference iGPU remains unverified on this single-GPU RTX 4090 laptop.
4. **Branch status:** Sitting clean on local branch `m6-part9` (unmerged and unpushed; awaiting owner
   merge/push word).
