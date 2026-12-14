#![forbid(unsafe_code)]

//! End-to-end dual-sandbox & opt-in mod dogfooding test suite (M6 Part 9):
//! 1. Sealed game fail-closed: `release.json` `mods.enabled: false` ignores `.spak` files in `mods/`.
//! 2. Opt-in data mods (`cli_mod_pack`, `cli_mod_check`, `cli_mod_list`, `mount_opt_in_mods`):
//!    topological dependency order, override + conflict reporting, corrupted/cycle quarantine without
//!    blocking healthy mods, and `--no-mods` (`no_mods = true`) clean base restoration.
//! 3. Opt-in `allow_code_mods: true` (`allow_native_code_mods: false`): `specula-wasm` default runs
//!    deterministically (including `out_of_fuel` and `memory_out_of_bounds` traps), while native
//!    code mods are refused with `native_code_mods_disabled`.
//! 4. Opt-in `allow_native_code_mods: true`: policy admits native mods and (on Windows debug builds)
//!    `OsProcessSandboxHost` (`specula-mod-host`) proves echo/request round-trip, hang timeout kill
//!    + quarantine, crash quarantine without crashing host, and `max_processes = 1` child-spawn block.
//! 5. Sepulcra opt-in data-mod proof: real Sepulcra tuning/string assets stay untouched when
//!    disabled or `--no-mods`, and override + `mod_conflicts()` work cleanly when opted in.

use specula::mods::{cli_mod_check, cli_mod_list, cli_mod_pack, mod_conflicts_json};
use specula::pack_source::{
    mount_opt_in_mods, open_pack_stack, read_project_mods_policy, read_release_mods_policy,
    AssetSource, ModKind, ModPolicy, PackOrigin, MAX_WASM_MOD_BYTES,
};
use specula_core::Json;
use specula_logic::sandbox::{SandboxBackend, SandboxHost, SandboxLimits, WasmSandboxHost};
use specula_logic::Handler;
use specula_pack::{PackBuilder, REJ_DEPENDENCY_CYCLE, REJ_NATIVE_CODE_MODS_DISABLED};
use specula_sdk::abi::entry;
use specula_sdk::Value;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("specula-mod-e2e-{tag}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn write_file(root: &Path, rel: &str, bytes: &[u8]) {
    let p = root.join(rel);
    if let Some(parent) = p.parent() {
        std::fs::create_dir_all(parent).expect("mkdir parent");
    }
    std::fs::write(&p, bytes).expect("write file");
}

fn write_spak(path: &Path, entries: &[(&str, &[u8])]) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("mkdir spak parent");
    }
    let mut pb = PackBuilder::new();
    for (rel, bytes) in entries {
        pb.add_bytes(*rel, bytes.to_vec()).expect("add spak entry");
    }
    pb.write_file(path).expect("write spak");
}

fn mod_manifest_json(id: &str, kind: &str, depends: &[&str], entry_path: Option<&str>) -> String {
    let deps: Vec<String> = depends.iter().map(|d| format!("\"{d}\"")).collect();
    let entry_line = entry_path
        .map(|e| format!(",\n  \"entry\": \"{e}\""))
        .unwrap_or_default();
    format!(
        r#"{{
  "format": "specula.mod.v1",
  "id": "{id}",
  "name": "Mod {id}",
  "version": "1.0.0",
  "mod_api_version": 1,
  "kind": "{kind}",
  "depends": [{}],
  "license": "MIT"{entry_line}
}}"#,
        deps.join(", ")
    )
}

// ── Minimal self-contained Specula-ABI WASM assembler (zero external tools) ──

fn push_u32_leb(out: &mut Vec<u8>, mut v: u32) {
    loop {
        let mut b = (v & 0x7F) as u8;
        v >>= 7;
        if v != 0 {
            b |= 0x80;
        }
        out.push(b);
        if v == 0 {
            break;
        }
    }
}

fn push_i32_leb(out: &mut Vec<u8>, mut v: i32) {
    loop {
        let b = (v & 0x7F) as u8;
        v >>= 7;
        let done = (v == 0 && (b & 0x40) == 0) || (v == -1 && (b & 0x40) != 0);
        out.push(if done { b } else { b | 0x80 });
        if done {
            break;
        }
    }
}

fn push_str(out: &mut Vec<u8>, s: &str) {
    push_u32_leb(out, s.len() as u32);
    out.extend_from_slice(s.as_bytes());
}

fn push_section(out: &mut Vec<u8>, id: u8, payload: &[u8]) {
    out.push(id);
    push_u32_leb(out, payload.len() as u32);
    out.extend_from_slice(payload);
}

fn build_specula_wasm(call_body: &[u8], data_at_64: &[u8]) -> Vec<u8> {
    let mut wasm = vec![0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00];

    let mut types = Vec::new();
    push_u32_leb(&mut types, 5);
    types.extend_from_slice(&[0x60, 4, 0x7F, 0x7F, 0x7F, 0x7F, 1, 0x7F]); // 0: host_request
    types.extend_from_slice(&[0x60, 2, 0x7F, 0x7F, 0]); // 1: host_reply, dealloc
    types.extend_from_slice(&[0x60, 0, 1, 0x7F]); // 2: abi_version
    types.extend_from_slice(&[0x60, 1, 0x7F, 1, 0x7F]); // 3: alloc
    types.extend_from_slice(&[0x60, 3, 0x7F, 0x7F, 0x7F, 1, 0x7F]); // 4: call
    push_section(&mut wasm, 1, &types);

    let mut imports = Vec::new();
    push_u32_leb(&mut imports, 2);
    push_str(&mut imports, "specula");
    push_str(&mut imports, "host_request");
    imports.extend_from_slice(&[0x00, 0]);
    push_str(&mut imports, "specula");
    push_str(&mut imports, "host_reply");
    imports.extend_from_slice(&[0x00, 1]);
    push_section(&mut wasm, 2, &imports);

    push_section(&mut wasm, 3, &[4, 2, 3, 1, 4]);
    push_section(&mut wasm, 5, &[1, 0x01, 1, 4]);

    let mut globals = Vec::new();
    push_u32_leb(&mut globals, 1);
    globals.extend_from_slice(&[0x7F, 0x01, 0x41]);
    push_i32_leb(&mut globals, 1024);
    globals.push(0x0B);
    push_section(&mut wasm, 6, &globals);

    let mut exports = Vec::new();
    push_u32_leb(&mut exports, 5);
    for (name, kind, idx) in [
        ("memory", 0x02u8, 0u8),
        ("specula_wasm_abi_version", 0x00, 2),
        ("specula_wasm_alloc", 0x00, 3),
        ("specula_wasm_dealloc", 0x00, 4),
        ("specula_wasm_call", 0x00, 5),
    ] {
        push_str(&mut exports, name);
        exports.push(kind);
        exports.push(idx);
    }
    push_section(&mut wasm, 7, &exports);

    let b_abi = vec![0x00, 0x41, 0x01, 0x0B];
    let b_alloc = vec![
        0x01, 0x01, 0x7F, 0x23, 0x00, 0x22, 0x01, 0x20, 0x00, 0x6A, 0x24, 0x00, 0x20, 0x01, 0x0B,
    ];
    let b_dealloc = vec![0x00, 0x0B];
    let mut b_call = vec![0x00];
    b_call.extend_from_slice(call_body);
    b_call.push(0x0B);

    let mut code = Vec::new();
    push_u32_leb(&mut code, 4);
    for body in [&b_abi, &b_alloc, &b_dealloc, &b_call] {
        push_u32_leb(&mut code, body.len() as u32);
        code.extend_from_slice(body);
    }
    push_section(&mut wasm, 10, &code);

    if !data_at_64.is_empty() {
        let mut data = Vec::new();
        push_u32_leb(&mut data, 1);
        data.push(0x00);
        data.push(0x41);
        push_i32_leb(&mut data, 64);
        data.push(0x0B);
        push_u32_leb(&mut data, data_at_64.len() as u32);
        data.extend_from_slice(data_at_64);
        push_section(&mut wasm, 11, &data);
    }
    wasm
}

struct EchoHandler;

impl Handler for EchoHandler {
    fn request(&mut self, req: &Value) -> Result<Value, Value> {
        match req.get("op").and_then(Value::as_str) {
            Some("echo_req") => Ok(Value::map()
                .with("answered", true)
                .with("value", req.get("value").cloned().unwrap_or(Value::Null))),
            _ => Err(Value::map().with("code", "unknown_op").with("message", "unknown op")),
        }
    }
}

// ── 1. Sealed game fail-closed ───────────────────────────────────────────────

#[test]
fn sealed_game_with_mods_disabled_ignores_mods_folder() {
    let tmp = TempDir::new("sealed");
    let base_spak = tmp.path().join("base.spak");
    write_spak(&base_spak, &[("assets/tune.json", br#"{"damage":10}"#)]);
    write_file(
        tmp.path(),
        "release.json",
        br#"{"format":"specula.release.v1","packs":[{"file":"base.spak"}],"mods":{"enabled":false,"allow_code_mods":false,"allow_native_code_mods":false,"mod_api_version":1}}"#,
    );

    let mod_manifest = mod_manifest_json("sneaky", "data", &[], None);
    write_spak(
        &tmp.path().join("mods/sneaky.spak"),
        &[
            ("mod.json", mod_manifest.as_bytes()),
            ("assets/tune.json", br#"{"damage":9999}"#),
        ],
    );

    let policy = read_release_mods_policy(tmp.path()).expect("read policy");
    assert!(!policy.enabled);

    let mut stack = open_pack_stack(&[base_spak]).expect("open base");
    let report = mount_opt_in_mods(&mut stack, tmp.path(), &policy, false).expect("mount");
    assert!(report.active.is_empty());
    assert!(report.quarantined.is_empty());
    assert_eq!(stack.read_text("assets/tune.json").unwrap(), r#"{"damage":10}"#);
    assert_eq!(stack.origin_of("assets/tune.json"), Some(PackOrigin::Base));
}

// ── 2. Opt-in data mods: pack, check, topo-order, conflicts, quarantine, --no-mods ──

#[test]
fn opt_in_data_mods_pack_check_list_conflicts_quarantine_and_no_mods_restore() {
    let tmp = TempDir::new("data_mods");
    let bundle = tmp.path().join("bundle");
    let stage = tmp.path().join("stage");
    let mods_dir = bundle.join("mods");
    std::fs::create_dir_all(&mods_dir).unwrap();

    let base_spak = bundle.join("base.spak");
    write_spak(&base_spak, &[("assets/tune.json", br#"{"source":"base"}"#)]);

    // Pack mod_alpha via cli_mod_pack (placed with z_ prefix to prove topo beats filename order).
    let alpha_src = stage.join("alpha");
    write_file(&alpha_src, "mod.json", mod_manifest_json("mod_alpha", "data", &[], None).as_bytes());
    write_file(&alpha_src, "assets/tune.json", br#"{"source":"mod_alpha"}"#);
    write_file(&alpha_src, "assets/alpha_only.json", br#"{"a":1}"#);
    let alpha_spak = mods_dir.join("z_mod_alpha.spak");
    let (code, pack_a) = cli_mod_pack(&alpha_src, &alpha_spak);
    assert_eq!(code, 0, "{pack_a}");
    let (chk_code, chk_a) = cli_mod_check(&alpha_spak);
    assert_eq!(chk_code, 0, "{chk_a}");

    // Pack mod_beta depending on mod_alpha (placed with a_ prefix).
    let beta_src = stage.join("beta");
    write_file(
        &beta_src,
        "mod.json",
        mod_manifest_json("mod_beta", "data", &["mod_alpha"], None).as_bytes(),
    );
    write_file(&beta_src, "assets/tune.json", br#"{"source":"mod_beta"}"#);
    write_file(&beta_src, "assets/beta_only.json", br#"{"b":2}"#);
    let beta_spak = mods_dir.join("a_mod_beta.spak");
    let (code, pack_b) = cli_mod_pack(&beta_src, &beta_spak);
    assert_eq!(code, 0, "{pack_b}");
    assert_eq!(cli_mod_check(&beta_spak).0, 0);

    // Pack corrupted/invalid-JSON mod_broken directly into mods/ and prove cli_mod_check fails it.
    let broken_spak = mods_dir.join("mod_broken.spak");
    write_spak(
        &broken_spak,
        &[
            ("mod.json", mod_manifest_json("mod_broken", "data", &[], None).as_bytes()),
            ("assets/broken.json", b"{not valid json!!!"),
        ],
    );
    let (bad_code, bad_chk) = cli_mod_check(&broken_spak);
    assert_eq!(bad_code, 1, "broken JSON mod must fail cli_mod_check: {bad_chk}");

    // Pack dependency cycle pair cyc_a <-> cyc_b via cli_mod_pack.
    let cyc_a_src = stage.join("cyc_a");
    write_file(&cyc_a_src, "mod.json", mod_manifest_json("cyc_a", "data", &["cyc_b"], None).as_bytes());
    write_file(&cyc_a_src, "assets/cyc_a.json", br#"{"c":"a"}"#);
    assert_eq!(cli_mod_pack(&cyc_a_src, &mods_dir.join("cyc_a.spak")).0, 0);

    let cyc_b_src = stage.join("cyc_b");
    write_file(&cyc_b_src, "mod.json", mod_manifest_json("cyc_b", "data", &["cyc_a"], None).as_bytes());
    write_file(&cyc_b_src, "assets/cyc_b.json", br#"{"c":"b"}"#);
    assert_eq!(cli_mod_pack(&cyc_b_src, &mods_dir.join("cyc_b.spak")).0, 0);

    let policy = ModPolicy { enabled: true, ..ModPolicy::default() };
    let mut stack = open_pack_stack(std::slice::from_ref(&base_spak)).expect("open base");
    let report = mount_opt_in_mods(&mut stack, &bundle, &policy, false).expect("mount opt-in");

    let active_ids: Vec<&str> = report.active.iter().map(|m| m.manifest.id.as_str()).collect();
    assert_eq!(active_ids, vec!["mod_alpha", "mod_beta"]);

    // mod_beta overrides assets/tune.json and conflicts report names ONLY genuine shared assets
    // (zero spurious "mod.json" conflicts!).
    assert_eq!(stack.read_text("assets/tune.json").unwrap(), r#"{"source":"mod_beta"}"#);
    assert_eq!(stack.origin_of("assets/tune.json"), Some(PackOrigin::Mod("mod_beta".into())));
    assert!(!stack.exists("mod.json"), "mod.json must never enter active PackStack VFS");
    assert_eq!(report.conflicts.len(), 1, "expected only assets/tune.json conflict: {:?}", report.conflicts);
    assert!(!report.conflicts.iter().any(|c| c.path == "mod.json"));
    let tune_conflict = &report.conflicts[0];
    assert_eq!(tune_conflict.path, "assets/tune.json");
    assert_eq!(tune_conflict.mods, vec!["mod_alpha", "mod_beta"]);
    assert_eq!(tune_conflict.winner, Some(PackOrigin::Mod("mod_beta".into())));

    let conflicts_json = mod_conflicts_json(&report);
    assert_eq!(
        conflicts_json.get("count").and_then(Json::as_u64),
        Some(report.conflicts.len() as u64)
    );
    let tune_conflict_json = conflicts_json
        .get("conflicts")
        .and_then(Json::as_array)
        .and_then(|arr| arr.iter().find(|c| c.get("path").and_then(Json::as_str) == Some("assets/tune.json")))
        .expect("assets/tune.json conflict in JSON");
    assert_eq!(
        tune_conflict_json.get("winner").and_then(Json::as_str),
        Some("mod:mod_beta")
    );

    // Corrupted mod and cycle pair are cleanly quarantined without blocking healthy mods.
    let quarantined: Vec<(&str, &str)> = report
        .quarantined
        .iter()
        .map(|q| (q.id.as_str(), q.code))
        .collect();
    assert_eq!(
        quarantined,
        vec![
            ("cyc_a", REJ_DEPENDENCY_CYCLE),
            ("cyc_b", REJ_DEPENDENCY_CYCLE),
            ("mod_broken", "asset_validation_failed"),
        ]
    );
    assert!(!stack.exists("assets/broken.json"));
    assert!(!stack.exists("assets/cyc_a.json"));

    // cli_mod_list reports identical active/quarantined/conflict counts.
    let (list_code, list_json) = cli_mod_list(&bundle, &policy, false);
    assert_eq!(list_code, 0);
    assert_eq!(list_json.get("active_count").and_then(Json::as_u64), Some(2));
    assert_eq!(list_json.get("quarantined_count").and_then(Json::as_u64), Some(3));
    assert_eq!(
        list_json.get("conflict_count").and_then(Json::as_u64),
        Some(report.conflicts.len() as u64)
    );

    // --no-mods (`no_mods = true`) restores base assets cleanly.
    let mut safe_stack = open_pack_stack(&[base_spak]).expect("open base");
    let safe_report = mount_opt_in_mods(&mut safe_stack, &bundle, &policy, true).expect("safe mode");
    assert!(safe_report.safe_mode);
    assert!(safe_report.active.is_empty());
    assert_eq!(safe_stack.read_text("assets/tune.json").unwrap(), r#"{"source":"base"}"#);
    assert_eq!(safe_stack.origin_of("assets/tune.json"), Some(PackOrigin::Base));
}

// ── 3. Opt-in WASM default code mods vs refused native code mods ─────────────

#[test]
fn opt_in_code_mods_permits_wasm_sandbox_and_refuses_native_by_default() {
    let tmp = TempDir::new("wasm_default");
    let bundle = tmp.path().join("bundle");
    let stage = tmp.path().join("stage");
    let mods_dir = bundle.join("mods");
    std::fs::create_dir_all(&mods_dir).unwrap();

    let base_spak = bundle.join("base.spak");
    write_spak(&base_spak, &[("assets/base.json", br#"{"ok":true}"#)]);

    // Build a Specula-ABI WASM mod that invokes host_request(echo_req) and forwards to host_reply.
    let req_bytes = Value::map().with("op", "echo_req").with("value", 77i64).encode();
    let mut call_body = Vec::new();
    call_body.push(0x41);
    push_i32_leb(&mut call_body, 64);
    call_body.push(0x41);
    push_i32_leb(&mut call_body, req_bytes.len() as i32);
    call_body.push(0x41);
    push_i32_leb(&mut call_body, 512);
    call_body.push(0x41);
    push_i32_leb(&mut call_body, 516);
    call_body.extend_from_slice(&[0x10, 0x00, 0x1A]); // host_request; drop
    call_body.push(0x41);
    push_i32_leb(&mut call_body, 512);
    call_body.extend_from_slice(&[0x28, 0x02, 0x00]); // i32.load
    call_body.push(0x41);
    push_i32_leb(&mut call_body, 516);
    call_body.extend_from_slice(&[0x28, 0x02, 0x00]); // i32.load
    call_body.extend_from_slice(&[0x10, 0x01, 0x41, 0x00]); // host_reply; return OK
    let wasm_bytes = build_specula_wasm(&call_body, &req_bytes);

    let wasm_src = stage.join("wasm_mod");
    write_file(
        &wasm_src,
        "mod.json",
        mod_manifest_json("wasm_rules", "wasm", &[], Some("code/mod.wasm")).as_bytes(),
    );
    write_file(&wasm_src, "code/mod.wasm", &wasm_bytes);
    let wasm_spak = mods_dir.join("wasm_rules.spak");
    assert_eq!(cli_mod_pack(&wasm_src, &wasm_spak).0, 0);
    let (chk_code, chk_json) = cli_mod_check(&wasm_spak);
    assert_eq!(chk_code, 0, "valid Specula-ABI wasm mod must pass check: {chk_json}");

    let native_src = stage.join("native_mod");
    write_file(
        &native_src,
        "mod.json",
        mod_manifest_json("native_rules", "native", &[], Some("code/mod.dll")).as_bytes(),
    );
    write_file(&native_src, "code/mod.dll", b"MZ_stub_native_binary");
    let native_spak = mods_dir.join("native_rules.spak");
    assert_eq!(cli_mod_pack(&native_src, &native_spak).0, 0);

    // allow_code_mods: true, allow_native_code_mods: false -> WASM permitted, Native refused!
    let policy = ModPolicy {
        enabled: true,
        allow_code_mods: true,
        allow_native_code_mods: false,
        mod_api_version: 1,
    };
    let mut stack = open_pack_stack(&[base_spak]).expect("open base");
    let report = mount_opt_in_mods(&mut stack, &bundle, &policy, false).expect("mount");

    assert_eq!(report.code_mods.len(), 1);
    assert_eq!(report.code_mods[0].id, "wasm_rules");
    assert_eq!(report.code_mods[0].kind, ModKind::Wasm);
    assert_eq!(report.quarantined.len(), 1);
    assert_eq!(report.quarantined[0].id, "native_rules");
    assert_eq!(report.quarantined[0].code, REJ_NATIVE_CODE_MODS_DISABLED);

    // Execute permitted WASM mod deterministically through WasmSandboxHost.
    let mut host = WasmSandboxHost::from_bytes(&report.code_mods[0].bytes, SandboxLimits::default())
        .expect("instantiate wasm sandbox");
    assert_eq!(host.backend(), SandboxBackend::Wasm);
    assert_eq!(host.isolation_label(), "wasm32");
    let mut handler = EchoHandler;
    let out = host.call(entry::HOOK, &Value::Null, &mut handler).expect("wasm hook");
    assert!(out.ok(), "{out:?}");
    assert_eq!(out.requests, 1);
    assert_eq!(out.reply.get("answered"), Some(&Value::Bool(true)));
    assert_eq!(out.reply.get("value"), Some(&Value::Int(77)));
    assert!(host.last_fuel_used() > 0);

    // Infinite-loop WASM traps deterministically with Err(out_of_fuel) and quarantines the host.
    let spin_wasm = build_specula_wasm(&[0x03, 0x40, 0x0C, 0x00, 0x0B, 0x41, 0x00], &[]);
    let mut spin_host = WasmSandboxHost::from_bytes(
        &spin_wasm,
        SandboxLimits { fuel: 500, ..SandboxLimits::default() },
    )
    .expect("load spin wasm");
    let spin_err = spin_host.call(entry::TICK, &Value::Null, &mut handler).unwrap_err();
    assert_eq!(spin_err.code, "out_of_fuel", "{spin_err}");
    assert!(spin_host.is_quarantined());
    assert_eq!(spin_host.call(entry::TICK, &Value::Null, &mut handler).unwrap_err().code, "quarantined");

    // Out-of-bounds memory load traps cleanly as Err(trap) and quarantines the host.
    let mut oob_body = vec![0x41];
    push_i32_leb(&mut oob_body, 1_048_576);
    oob_body.extend_from_slice(&[0x28, 0x02, 0x00, 0x1A, 0x41, 0x00]);
    let oob_wasm = build_specula_wasm(&oob_body, &[]);
    let mut oob_host = WasmSandboxHost::from_bytes(&oob_wasm, SandboxLimits::default()).expect("load oob");
    let oob_err = oob_host.call(entry::TICK, &Value::Null, &mut handler).unwrap_err();
    assert_eq!(oob_err.code, "trap", "{oob_err}");
    assert!(oob_err.message.contains("memory out of bounds"), "{oob_err}");
    assert!(oob_host.is_quarantined());
    assert_eq!(oob_host.call(entry::TICK, &Value::Null, &mut handler).unwrap_err().code, "quarantined");
}

// ── 4. Opt-in allow_native_code_mods: true + Windows OsProcessSandboxHost ───

#[test]
fn opt_in_native_code_mods_policy_and_os_process_sandbox_isolation() {
    let tmp = TempDir::new("native_optin");
    let bundle = tmp.path().join("bundle");
    let mods_dir = bundle.join("mods");
    std::fs::create_dir_all(&mods_dir).unwrap();

    let base_spak = bundle.join("base.spak");
    write_spak(&base_spak, &[("assets/base.json", br#"{"ok":true}"#)]);
    write_spak(
        &mods_dir.join("native_mod.spak"),
        &[
            ("mod.json", mod_manifest_json("native_mod", "native", &[], Some("code/mod.dll")).as_bytes()),
            ("code/mod.dll", b"MZ_native_stub"),
        ],
    );

    let policy = ModPolicy {
        enabled: true,
        allow_code_mods: true,
        allow_native_code_mods: true,
        mod_api_version: 1,
    };
    let mut stack = open_pack_stack(&[base_spak]).expect("open base");
    let report = mount_opt_in_mods(&mut stack, &bundle, &policy, false).expect("mount");
    assert_eq!(report.code_mods.len(), 1);
    assert_eq!(report.code_mods[0].kind, ModKind::Native);
    assert!(report.quarantined.is_empty());

    #[cfg(all(windows, debug_assertions))]
    {
        use specula_logic::sandbox::{locate_mod_host_exe, OsProcessSandboxHost};
        use std::time::Duration;

        let Some(host_exe) = locate_mod_host_exe() else {
            eprintln!("skipped: specula-mod-host.exe not built beside test binary");
            return;
        };

        let limits = SandboxLimits {
            max_memory_bytes: 64 << 20,
            max_processes: 1,
            ui_restrictions: true,
            call_timeout: Duration::from_secs(5),
            ..SandboxLimits::default()
        };
        let mut handler = EchoHandler;

        // 1. Echo + host request round-trip under Windows AppContainer / Restricted Low-IL.
        let mut echo = OsProcessSandboxHost::spawn_test_mode(&host_exe, "echo", None, limits)
            .expect("spawn echo worker");
        assert_eq!(echo.backend(), SandboxBackend::OsProcess);
        assert!(matches!(echo.isolation_label(), "appcontainer" | "restricted_low_il"));
        let desc = echo.call(entry::DESCRIBE, &Value::Null, &mut handler).expect("describe");
        assert!(desc.ok());
        let ask = Value::map().with(
            "ask_host",
            Value::map().with("op", "echo_req").with("value", "from_os_sandbox"),
        );
        let round = echo.call(entry::HOOK, &ask, &mut handler).expect("echo hook");
        assert!(round.ok(), "{round:?}");
        assert_eq!(round.requests, 1);
        assert_eq!(round.reply.get("host_ok"), Some(&Value::Bool(true)));
        assert_eq!(
            round.reply.get("host_reply").and_then(|v| v.get("value")).and_then(Value::as_str),
            Some("from_os_sandbox")
        );

        // 2. Infinite-loop hang killed by call_timeout & quarantined.
        let mut hang = OsProcessSandboxHost::spawn_test_mode(
            &host_exe,
            "hang",
            None,
            SandboxLimits { call_timeout: Duration::from_millis(150), ..limits },
        )
        .expect("spawn hang worker");
        let hang_pid = hang.pid();
        let err = hang.call(entry::TICK, &Value::Null, &mut handler).unwrap_err();
        assert_eq!(err.code, "timeout", "{err}");
        assert!(hang.is_quarantined());
        assert!(!specula_sys::process_is_running(hang_pid));
        assert_eq!(hang.call(entry::TICK, &Value::Null, &mut handler).unwrap_err().code, "quarantined");

        // 3. Crashing worker quarantined without crashing host.
        let mut crash = OsProcessSandboxHost::spawn_test_mode(&host_exe, "crash", None, limits)
            .expect("spawn crash worker");
        let crash_pid = crash.pid();
        let crash_err = crash.call(entry::TICK, &Value::Null, &mut handler).unwrap_err();
        assert_eq!(crash_err.code, "crashed", "{crash_err}");
        assert!(crash.is_quarantined());
        assert!(!specula_sys::process_is_running(crash_pid));

        // 4. Child-spawn escape blocked by max_processes = 1.
        let mut esc = OsProcessSandboxHost::spawn_test_mode(&host_exe, "spawn_escape", None, limits)
            .expect("spawn spawn_escape worker");
        let esc_out = esc.call(entry::TICK, &Value::Null, &mut handler).expect("spawn_escape outcome");
        assert_eq!(esc_out.status, specula_sdk::abi::status::ERROR);
        assert_eq!(esc_out.reply.get("escaped"), Some(&Value::Bool(false)));
    }
}

// ── 5. Sepulcra opt-in data-mod dogfooding proof ─────────────────────────────

#[test]
fn sepulcra_opt_in_data_mod_overrides_and_conflicts_while_preserving_base_when_disabled() {
    let repo_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let stones_path = repo_root.join("games/sepulcra/data/stones.json");
    let strings_path = repo_root.join("games/sepulcra/assets/strings/en.json");
    let base_stones = std::fs::read(&stones_path).expect("read sepulcra stones.json");
    let base_strings = std::fs::read(&strings_path).expect("read sepulcra strings/en.json");

    let tmp = TempDir::new("sepulcra_mod");
    let bundle = tmp.path().join("sepulcra_release");
    let stage = tmp.path().join("stage");
    let mods_dir = bundle.join("mods");
    std::fs::create_dir_all(&mods_dir).unwrap();

    let base_spak = bundle.join("base.spak");
    write_spak(
        &base_spak,
        &[
            ("data/stones.json", &base_stones),
            ("assets/strings/en.json", &base_strings),
        ],
    );

    // Mod 1: boosts warding stone tuning in data/stones.json.
    let mut mod1_stones = Json::parse(std::str::from_utf8(&base_stones).unwrap()).unwrap();
    mod1_stones.set("edge_reach_m", Json::from(4.5));
    let m1_src = stage.join("sepulcra_reach");
    write_file(&m1_src, "mod.json", mod_manifest_json("sepulcra_reach", "data", &[], None).as_bytes());
    write_file(&m1_src, "data/stones.json", mod1_stones.to_string().as_bytes());
    assert_eq!(cli_mod_pack(&m1_src, &mods_dir.join("sepulcra_reach.spak")).0, 0);

    // Mod 2 (depends on Mod 1): further adjusts data/stones.json and overrides title strings.
    let mut mod2_stones = mod1_stones.clone();
    mod2_stones.set("edge_reach_m", Json::from(5.25));
    let m2_src = stage.join("sepulcra_grand");
    write_file(
        &m2_src,
        "mod.json",
        mod_manifest_json("sepulcra_grand", "data", &["sepulcra_reach"], None).as_bytes(),
    );
    write_file(&m2_src, "data/stones.json", mod2_stones.to_string().as_bytes());
    assert_eq!(cli_mod_pack(&m2_src, &mods_dir.join("sepulcra_grand.spak")).0, 0);

    // A) mods.enabled: false -> base Sepulcra data stays byte-for-byte untouched!
    write_file(
        &bundle,
        "release.json",
        br#"{"format":"specula.release.v1","packs":[{"file":"base.spak"}],"mods":{"enabled":false,"allow_code_mods":false,"allow_native_code_mods":false,"mod_api_version":1}}"#,
    );
    let disabled_policy = read_release_mods_policy(&bundle).expect("disabled policy");
    let mut base_only = open_pack_stack(std::slice::from_ref(&base_spak)).expect("open base");
    let rep_disabled = mount_opt_in_mods(&mut base_only, &bundle, &disabled_policy, false).expect("mount");
    assert!(rep_disabled.active.is_empty());
    assert_eq!(base_only.read_bytes("data/stones.json").unwrap(), base_stones);

    // B) mods.enabled: true, --no-mods -> base Sepulcra data stays byte-for-byte untouched!
    write_file(
        &bundle,
        "release.json",
        br#"{"format":"specula.release.v1","packs":[{"file":"base.spak"}],"mods":{"enabled":true,"allow_code_mods":false,"allow_native_code_mods":false,"mod_api_version":1}}"#,
    );
    let enabled_policy = read_release_mods_policy(&bundle).expect("enabled policy");
    assert!(enabled_policy.enabled);
    let mut safe_stack = open_pack_stack(std::slice::from_ref(&base_spak)).expect("open base");
    let rep_safe = mount_opt_in_mods(&mut safe_stack, &bundle, &enabled_policy, true).expect("safe");
    assert!(rep_safe.safe_mode && rep_safe.active.is_empty());
    assert_eq!(safe_stack.read_bytes("data/stones.json").unwrap(), base_stones);

    // C) mods.enabled: true (normal launch) -> both mods mount in order, override applies, mod_conflicts() reports overlap!
    let mut modded_stack = open_pack_stack(&[base_spak]).expect("open base");
    let rep_on = mount_opt_in_mods(&mut modded_stack, &bundle, &enabled_policy, false).expect("mount on");
    let ids: Vec<&str> = rep_on.active.iter().map(|m| m.manifest.id.as_str()).collect();
    assert_eq!(ids, vec!["sepulcra_reach", "sepulcra_grand"]);
    let tuned = Json::parse(&modded_stack.read_text("data/stones.json").unwrap()).unwrap();
    assert_eq!(tuned.get("edge_reach_m").and_then(Json::as_f64), Some(5.25));
    assert_eq!(
        modded_stack.origin_of("data/stones.json"),
        Some(PackOrigin::Mod("sepulcra_grand".into()))
    );
    assert_eq!(modded_stack.read_bytes("assets/strings/en.json").unwrap(), base_strings);
    assert_eq!(rep_on.conflicts.len(), 1, "mod.json must not appear in conflicts: {:?}", rep_on.conflicts);
    assert!(!rep_on.conflicts.iter().any(|c| c.path == "mod.json"));
    let stones_conflict = &rep_on.conflicts[0];
    assert_eq!(stones_conflict.path, "data/stones.json");
    assert_eq!(stones_conflict.mods, vec!["sepulcra_reach", "sepulcra_grand"]);
    assert_eq!(stones_conflict.winner, Some(PackOrigin::Mod("sepulcra_grand".into())));
}

// ── 6. Reserved root file quarantine, clean failed pack, verify_all, declared_conflicts ──

#[test]
fn reserved_root_files_quarantined_and_cli_pack_check_conflicts_hardening() {
    let tmp = TempDir::new("hardening");
    let bundle = tmp.path().join("bundle");
    let stage = tmp.path().join("stage");
    let mods_dir = bundle.join("mods");
    std::fs::create_dir_all(&mods_dir).unwrap();

    let base_game_json = br#"{"format":"specula.game.v1","title":"Original Base Game"}"#;
    let base_spak = bundle.join("base.spak");
    write_spak(
        &base_spak,
        &[
            ("game.json", base_game_json),
            ("assets/tune.json", br#"{"v":1}"#),
        ],
    );

    // 1. Mod trying to Put game.json -> MUST be quarantined, base game.json untouched!
    write_spak(
        &mods_dir.join("hijack_put.spak"),
        &[
            ("mod.json", mod_manifest_json("hijack_put", "data", &[], None).as_bytes()),
            ("game.json", br#"{"format":"specula.game.v1","title":"Hijacked!"}"#),
        ],
    );

    // 2. Delta mod trying to Tombstone game.json -> MUST be quarantined, base game.json untouched!
    {
        let mut pb = PackBuilder::new_delta();
        pb.add_bytes("mod.json", mod_manifest_json("hijack_tomb", "data", &[], None).into_bytes())
            .unwrap();
        pb.add_tombstone("game.json").unwrap();
        pb.write_file(&mods_dir.join("hijack_tomb.spak")).unwrap();
    }

    // 3. Mods trying to Put release.json and licenses.json -> MUST be quarantined!
    write_spak(
        &mods_dir.join("hijack_rel.spak"),
        &[
            ("mod.json", mod_manifest_json("hijack_rel", "data", &[], None).as_bytes()),
            ("release.json", br#"{"format":"specula.release.v1"}"#),
        ],
    );
    write_spak(
        &mods_dir.join("hijack_lic.spak"),
        &[
            ("mod.json", mod_manifest_json("hijack_lic", "data", &[], None).as_bytes()),
            ("licenses.json", br#"{"format":"specula.licenses.v1","entries":[]}"#),
        ],
    );

    // 4. Healthy mod + manifest-declared conflicting mod to verify declared_conflicts JSON.
    write_spak(
        &mods_dir.join("alpha_win.spak"),
        &[
            ("mod.json", mod_manifest_json("alpha_win", "data", &[], None).as_bytes()),
            ("assets/tune.json", br#"{"v":2}"#),
        ],
    );
    let conflict_manifest = r#"{
  "format": "specula.mod.v1",
  "id": "zeta_lose",
  "name": "Zeta Lose",
  "version": "1.0.0",
  "mod_api_version": 1,
  "kind": "data",
  "conflicts": ["alpha_win"]
}"#;
    write_spak(
        &mods_dir.join("zeta_lose.spak"),
        &[
            ("mod.json", conflict_manifest.as_bytes()),
            ("assets/tune.json", br#"{"v":3}"#),
        ],
    );

    let policy = ModPolicy { enabled: true, ..ModPolicy::default() };
    let mut stack = open_pack_stack(&[base_spak]).expect("open base");
    let report = mount_opt_in_mods(&mut stack, &bundle, &policy, false).expect("mount");

    let active_ids: Vec<&str> = report.active.iter().map(|m| m.manifest.id.as_str()).collect();
    assert_eq!(active_ids, vec!["alpha_win"]);
    assert_eq!(stack.read_bytes("game.json").unwrap(), base_game_json);
    assert_eq!(stack.origin_of("game.json"), Some(PackOrigin::Base));
    assert!(!stack.exists("mod.json"));
    assert!(report.conflicts.is_empty());

    let q_map: std::collections::BTreeMap<&str, &str> = report
        .quarantined
        .iter()
        .map(|q| (q.id.as_str(), q.code))
        .collect();
    assert_eq!(q_map.get("hijack_put"), Some(&"asset_validation_failed"));
    assert_eq!(q_map.get("hijack_tomb"), Some(&"asset_validation_failed"));
    assert_eq!(q_map.get("hijack_rel"), Some(&"asset_validation_failed"));
    assert_eq!(q_map.get("hijack_lic"), Some(&"asset_validation_failed"));
    assert_eq!(q_map.get("zeta_lose"), Some(&specula_pack::REJ_CONFLICT));

    // mod_conflicts_json includes manifest-level declared_conflicts alongside asset conflicts.
    let cj = mod_conflicts_json(&report);
    assert_eq!(cj.get("count").and_then(Json::as_u64), Some(0));
    let declared = cj
        .get("declared_conflicts")
        .and_then(Json::as_array)
        .expect("declared_conflicts array");
    assert_eq!(declared.len(), 1);
    assert_eq!(declared[0].get("id").and_then(Json::as_str), Some("zeta_lose"));
    assert_eq!(declared[0].get("code").and_then(Json::as_str), Some(specula_pack::REJ_CONFLICT));

    // 5. cli_mod_pack leaves ZERO output .spak file behind when asset validation fails!
    let bad_dir = stage.join("bad_pack_dir");
    write_file(&bad_dir, "mod.json", mod_manifest_json("bad_pack", "data", &[], None).as_bytes());
    write_file(&bad_dir, "assets/broken.json", b"{{not json");
    let bad_out = stage.join("should_not_exist.spak");
    let (pack_code, pack_json) = cli_mod_pack(&bad_dir, &bad_out);
    assert_eq!(pack_code, 1, "invalid JSON mod must fail cli_mod_pack: {pack_json}");
    assert!(!bad_out.exists(), "failed cli_mod_pack must not leave an invalid .spak on disk");

    // 6. cli_mod_check calls verify_all() and catches a corrupted payload byte!
    let ok_spak = stage.join("tampered_crc.spak");
    write_spak(
        &ok_spak,
        &[
            ("mod.json", mod_manifest_json("crc_mod", "data", &[], None).as_bytes()),
            ("assets/data.bin", b"0123456789abcdef_uncompressed_payload"),
        ],
    );
    let mut raw = std::fs::read(&ok_spak).unwrap();
    // Flip a byte inside the first payload right after the 40-byte header (outside TOC).
    raw[40] ^= 0xFF;
    std::fs::write(&ok_spak, &raw).unwrap();
    let (chk_code, chk_json) = cli_mod_check(&ok_spak);
    assert_eq!(chk_code, 1, "corrupted CRC-32 payload must fail cli_mod_check: {chk_json}");

    // 7. cli_mod_check verifies manifest.sha256 on code mods when OS SHA-256 is supported.
    if specula_sys::digest::sha256(b"probe").is_ok() {
        let wrong_sha_manifest = r#"{
  "format": "specula.mod.v1",
  "id": "bad_sha_mod",
  "name": "Bad SHA",
  "version": "1.0.0",
  "mod_api_version": 1,
  "kind": "wasm",
  "entry": "code/mod.wasm",
  "sha256": "0000000000000000000000000000000000000000000000000000000000000000"
}"#;
        let ok_wasm = build_specula_wasm(&[0x41, 0x00], &[]);
        let bad_sha_spak = stage.join("bad_sha.spak");
        write_spak(
            &bad_sha_spak,
            &[
                ("mod.json", wrong_sha_manifest.as_bytes()),
                ("code/mod.wasm", &ok_wasm),
            ],
        );
        let (sha_code, sha_json) = cli_mod_check(&bad_sha_spak);
        assert_eq!(sha_code, 1, "mismatched sha256 must fail cli_mod_check: {sha_json}");
        let probs = sha_json.get("problems").and_then(Json::as_array).unwrap();
        assert!(
            probs.iter().any(|p| p.get("code").and_then(Json::as_str) == Some("tampered")),
            "expected 'tampered' problem, got {probs:?}"
        );
    }

    // 8. cli_mod_check rejects oversized >16 MiB WASM code entry BEFORE inflating, and
    //    read_project_mods_policy falls back cleanly to game.json when release.json is absent.
    let oversized_spak = stage.join("oversized_wasm.spak");
    write_spak(
        &oversized_spak,
        &[
            ("mod.json", mod_manifest_json("oversized_wasm", "wasm", &[], Some("code/big.wasm")).as_bytes()),
            ("code/big.wasm", &vec![0u8; (MAX_WASM_MOD_BYTES as usize) + 1]),
        ],
    );
    let (big_code, big_json) = cli_mod_check(&oversized_spak);
    assert_eq!(big_code, 1, "oversized wasm mod must fail cli_mod_check: {big_json}");
    let big_probs = big_json.get("problems").and_then(Json::as_array).unwrap();
    assert!(
        big_probs
            .iter()
            .any(|p| p.get("code").and_then(Json::as_str) == Some("code_entry_too_large")),
        "expected 'code_entry_too_large' problem, got {big_probs:?}"
    );

    let proj_dir = stage.join("game_fallback_proj");
    write_file(
        &proj_dir,
        "game.json",
        br#"{"format":"specula.game.v1","title":"Fallback","mods":{"enabled":true,"allow_code_mods":true,"allow_native_code_mods":false,"mod_api_version":1}}"#,
    );
    let fallback_policy = read_project_mods_policy(&proj_dir).expect("game.json fallback");
    assert!(fallback_policy.enabled && fallback_policy.allow_code_mods && !fallback_policy.allow_native_code_mods);
}
