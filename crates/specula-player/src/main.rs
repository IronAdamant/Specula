//! `specula-player`: stripped standalone runtime executable for exported Specula `game.json`
//! projects with pre-compiled gameplay modules and opt-in sandboxed mods.
//!
//! - Zero MCP server, zero HTTP/TCP listeners, zero agent/editor crates, zero Cargo invocations.
//! - Reads `release.json` (`format = "specula.release.v1"`) beside the executable (or in `--dir`),
//!   verifies `.spak` seals and every shipped module's CRC-32 + OS SHA-256 digest before loading
//!   it via `open_path`, mounts `base.spak` + sorted `patch_*.spak`, optionally mounts opt-in
//!   `.spak` mods from `mods/` when `release.json` enables them (suppressed by `--no-mods`),
//!   activates permitted WASM/native code mods inside [`specula_logic::sandbox`], boots
//!   `specula::shell::Shell` exclusively from the read-only `.spak` archive, and runs windowed or
//!   `--headless --ticks N`.

#![forbid(unsafe_code)]

use specula::logic::{ModuleCode, ABI_VERSION};
use specula::pack_source::{self, MountedModsReport, QuarantinedMod};
use specula::shell::Shell;
use specula_core::Json;
use specula_logic::abi::entry;
use specula_logic::sandbox::{OsProcessSandboxHost, SandboxHost, SandboxLimits, WasmSandboxHost};
use specula_logic::{Handler, Value};
use specula_pack::{AssetSource, ModKind, ModPolicy};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Counts heap use for runtime memory diagnostics.
#[global_allocator]
static ALLOC: specula_core::alloc::Counting<std::alloc::System> =
    specula_core::alloc::Counting::new(std::alloc::System);

const RELEASE_FORMAT: &str = "specula.release.v1";
const RELEASE_FILE: &str = "release.json";
const MAX_RELEASE_BYTES: u64 = 1024 * 1024;
const MAX_PACKS: usize = 64;
const MAX_MODULES: usize = 32;

#[derive(Clone, Debug, PartialEq, Eq)]
struct ReleasePack {
    file: String,
    sha256: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ReleaseModule {
    name: String,
    file: String,
    crc32: u32,
    sha256: Option<String>,
    abi_version: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ReleaseManifest {
    game_name: String,
    steam_app_id: Option<u32>,
    mods: ModPolicy,
    packs: Vec<ReleasePack>,
    modules: Vec<ReleaseModule>,
}

fn validate_relative_file(path: &str, label: &str) -> Result<PathBuf, String> {
    if path.is_empty() || path.len() > 260 {
        return Err(format!("{label}: invalid relative path length"));
    }
    if path.starts_with('/') || path.starts_with('\\') || path.contains(':') || path.contains('\0') {
        return Err(format!("{label}: path {path:?} must be relative without drive prefixes"));
    }
    let mut out = PathBuf::new();
    for seg in path.split(['/', '\\']) {
        if seg.is_empty() || seg == "." || seg == ".." {
            return Err(format!("{label}: path {path:?} contains invalid segment {seg:?}"));
        }
        out.push(seg);
    }
    Ok(out)
}

fn parse_release_manifest(text: &str) -> Result<ReleaseManifest, String> {
    let root = Json::parse(text).map_err(|e| format!("{RELEASE_FILE}: invalid JSON: {e}"))?;
    let format = root
        .get("format")
        .and_then(Json::as_str)
        .ok_or_else(|| format!("{RELEASE_FILE}: missing string field \"format\""))?;
    if format != RELEASE_FORMAT {
        return Err(format!("{RELEASE_FILE}: unsupported format {format:?}, expected {RELEASE_FORMAT:?}"));
    }

    let game_name = match root.get("game") {
        Some(Json::Str(s)) if !s.trim().is_empty() => s.clone(),
        Some(obj) => obj
            .get("name")
            .and_then(Json::as_str)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("specula-player")
            .to_owned(),
        None => "specula-player".to_owned(),
    };

    let steam_app_id = match root.get("steam_app_id") {
        None | Some(Json::Null) => None,
        Some(v) => Some(
            v.as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .ok_or_else(|| format!("{RELEASE_FILE}: \"steam_app_id\" must be a u32 or null"))?,
        ),
    };

    let mods = match root.get("mods") {
        None | Some(Json::Null) => ModPolicy::default(),
        Some(v) => {
            let policy = ModPolicy::from_json(v)
                .map_err(|e| format!("{RELEASE_FILE}: invalid \"mods\" policy: {e}"))?;
            if policy.allow_native_code_mods && !policy.allow_code_mods {
                return Err(format!(
                    "{RELEASE_FILE}: \"mods.allow_native_code_mods\" cannot be true while \"mods.allow_code_mods\" is false"
                ));
            }
            policy
        }
    };

    let mut packs = Vec::new();
    if let Some(arr) = root.get("packs") {
        let items = arr
            .as_array()
            .ok_or_else(|| format!("{RELEASE_FILE}: \"packs\" must be an array"))?;
        if items.len() > MAX_PACKS {
            return Err(format!("{RELEASE_FILE}: too many packs ({}, max {MAX_PACKS})", items.len()));
        }
        for (idx, item) in items.iter().enumerate() {
            let file = item
                .get("file")
                .and_then(Json::as_str)
                .ok_or_else(|| format!("{RELEASE_FILE}: packs[{idx}] missing string \"file\""))?;
            let _ = validate_relative_file(file, &format!("packs[{idx}].file"))?;
            let sha256 = match item.get("sha256") {
                None | Some(Json::Null) => None,
                Some(v) => {
                    let s = v
                        .as_str()
                        .ok_or_else(|| format!("{RELEASE_FILE}: packs[{idx}].sha256 must be a string or null"))?;
                    Some(s.to_owned())
                }
            };
            packs.push(ReleasePack { file: file.to_owned(), sha256 });
        }
    }

    let mut modules = Vec::new();
    if let Some(arr) = root.get("modules") {
        let items = arr
            .as_array()
            .ok_or_else(|| format!("{RELEASE_FILE}: \"modules\" must be an array"))?;
        if items.len() > MAX_MODULES {
            return Err(format!("{RELEASE_FILE}: too many modules ({}, max {MAX_MODULES})", items.len()));
        }
        for (idx, item) in items.iter().enumerate() {
            let name = item
                .get("name")
                .and_then(Json::as_str)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| format!("{RELEASE_FILE}: modules[{idx}] missing string \"name\""))?
                .to_owned();
            let file = item
                .get("file")
                .and_then(Json::as_str)
                .ok_or_else(|| format!("{RELEASE_FILE}: modules[{idx}] missing string \"file\""))?
                .to_owned();
            let _ = validate_relative_file(&file, &format!("modules[{idx}].file"))?;
            let crc32 = item
                .get("crc32")
                .and_then(Json::as_u64)
                .and_then(|v| u32::try_from(v).ok())
                .ok_or_else(|| format!("{RELEASE_FILE}: modules[{idx}] missing u32 \"crc32\""))?;
            let sha256 = match item.get("sha256") {
                None | Some(Json::Null) => None,
                Some(v) => Some(
                    v.as_str()
                        .ok_or_else(|| format!("{RELEASE_FILE}: modules[{idx}].sha256 must be a string or null"))?
                        .to_owned(),
                ),
            };
            let abi_version = item
                .get("abi_version")
                .and_then(Json::as_u64)
                .and_then(|v| u32::try_from(v).ok())
                .unwrap_or(ABI_VERSION);
            modules.push(ReleaseModule { name, file, crc32, sha256, abi_version });
        }
    }

    Ok(ReleaseManifest { game_name, steam_app_id, mods, packs, modules })
}

fn split_player_args(argv: impl Iterator<Item = String>) -> Result<(Option<PathBuf>, bool, Vec<String>), String> {
    let mut dir = None;
    let mut no_mods = false;
    let mut rest = Vec::new();
    let mut it = argv;
    let mut after_sep = false;
    while let Some(arg) = it.next() {
        if after_sep {
            rest.push(arg);
            continue;
        }
        if arg == "--" || arg == "--game-args" {
            after_sep = true;
            rest.push(arg);
            continue;
        }
        if arg == "--dir" {
            let val = it.next().ok_or_else(|| "--dir needs a directory path".to_owned())?;
            dir = Some(PathBuf::from(val));
        } else if arg == "--no-mods" {
            no_mods = true;
        } else {
            rest.push(arg);
        }
    }
    Ok((dir, no_mods, rest))
}

fn read_release_if_present(dir: &Path) -> Result<Option<ReleaseManifest>, String> {
    let path = dir.join(RELEASE_FILE);
    match std::fs::symlink_metadata(&path) {
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("cannot read {}: {e}", path.display())),
    }
    let confined = pack_source::check_confined_regular_file(dir, RELEASE_FILE, RELEASE_FILE)?;
    let meta = std::fs::symlink_metadata(&confined)
        .map_err(|e| format!("cannot stat {}: {e}", confined.display()))?;
    if meta.len() > MAX_RELEASE_BYTES {
        return Err(format!("{} is {} bytes (limit {MAX_RELEASE_BYTES})", confined.display(), meta.len()));
    }
    let text = std::fs::read_to_string(&confined).map_err(|e| format!("cannot read {}: {e}", confined.display()))?;
    parse_release_manifest(&text).map(Some)
}

fn verify_and_load_modules(bundle_dir: &Path, modules: &[ReleaseModule]) -> Result<Vec<(ModuleCode, PathBuf)>, String> {
    let mut loaded = Vec::with_capacity(modules.len());
    for m in modules {
        if m.abi_version != ABI_VERSION {
            return Err(format!(
                "module {:?} targets ABI v{} but this player requires ABI v{}",
                m.name, m.abi_version, ABI_VERSION
            ));
        }
        let full = pack_source::check_confined_regular_file(bundle_dir, &m.file, &format!("module {}", m.name))?;
        let code = ModuleCode::open_verified(&full, m.crc32, m.sha256.as_deref())
            .map_err(|e| format!("module {:?} failed verification ({}): {e}", m.name, full.display()))?;
        loaded.push((code, full));
    }
    Ok(loaded)
}

#[derive(Default)]
struct ModStartupHandler {
    state: BTreeMap<String, Value>,
    rng_step: u32,
}

impl Handler for ModStartupHandler {
    fn request(&mut self, req: &Value) -> Result<Value, Value> {
        match req.get("op").and_then(Value::as_str).unwrap_or("") {
            "state_get" => {
                let k = req.get("key").and_then(Value::as_str).unwrap_or("");
                Ok(self.state.get(k).cloned().unwrap_or(Value::Null))
            }
            "state_set" => {
                let k = req.get("key").and_then(Value::as_str).unwrap_or("").to_owned();
                let v = req.get("value").cloned().unwrap_or(Value::Null);
                if v.is_null() {
                    self.state.remove(&k);
                } else if self.state.len() < 1024 {
                    self.state.insert(k, v);
                }
                Ok(Value::Null)
            }
            "log" => Ok(Value::Null),
            "rng" => {
                self.rng_step = self.rng_step.wrapping_add(1);
                let out = self.rng_step.wrapping_mul(2_654_435_761);
                Ok(Value::Int(i64::from(out)))
            }
            other => Err(Value::map()
                .with("code", "unsupported")
                .with("message", format!("request op {other:?} is unavailable during code-mod startup"))),
        }
    }
}

/// Instantiates permitted sandboxed code mods (`WasmSandboxHost` by default, `OsProcessSandboxHost`
/// when `allow_native_code_mods` is opted in), runs `DESCRIBE` + `START`, and quarantines any
/// failing mod cleanly without crashing the player.
fn activate_sandboxed_code_mods(
    report: &mut MountedModsReport,
    policy: &ModPolicy,
    staging_dir: &Path,
) -> Vec<Box<dyn SandboxHost>> {
    let mut active_hosts: Vec<Box<dyn SandboxHost>> = Vec::new();
    if !policy.allow_code_mods || report.code_mods.is_empty() {
        return active_hosts;
    }

    let limits = SandboxLimits::default();
    let start_input = Value::map()
        .with("tick", 0i64)
        .with("tick_hz", 60i64)
        .with("seed", 1i64)
        .with("reloaded", false)
        .with("generation", 1i64);

    for entry in &report.code_mods {
        if !policy.permits(entry.kind) {
            let code = match entry.kind {
                ModKind::Native => specula_pack::REJ_NATIVE_CODE_MODS_DISABLED,
                _ => specula_pack::REJ_CODE_MODS_DISABLED,
            };
            report.quarantined.push(QuarantinedMod {
                id: entry.id.clone(),
                file: entry.file.clone(),
                code,
                message: format!("policy does not permit {:?} code mod", entry.kind),
            });
            continue;
        }

        let mut host: Box<dyn SandboxHost> = match entry.kind {
            ModKind::Wasm => match WasmSandboxHost::from_bytes(&entry.bytes, limits) {
                Ok(h) => Box::new(h),
                Err(e) => {
                    specula_core::trace_event!(
                        &specula::trace_sink::ENGINE,
                        Warn,
                        "player.code_mod_quarantined",
                        id = entry.id.as_str(),
                        kind = "wasm",
                        code = e.code,
                        error = e.message.as_str()
                    );
                    report.quarantined.push(QuarantinedMod {
                        id: entry.id.clone(),
                        file: entry.file.clone(),
                        code: "wasm_init_failed",
                        message: e.to_string(),
                    });
                    continue;
                }
            },
            ModKind::Native => match OsProcessSandboxHost::spawn_from_bytes(
                &entry.id,
                &entry.bytes,
                entry.sha256.as_deref(),
                staging_dir,
                limits,
            ) {
                Ok(h) => Box::new(h),
                Err(e) => {
                    specula_core::trace_event!(
                        &specula::trace_sink::ENGINE,
                        Warn,
                        "player.code_mod_quarantined",
                        id = entry.id.as_str(),
                        kind = "native",
                        code = e.code,
                        error = e.message.as_str()
                    );
                    report.quarantined.push(QuarantinedMod {
                        id: entry.id.clone(),
                        file: entry.file.clone(),
                        code: "native_init_failed",
                        message: e.to_string(),
                    });
                    continue;
                }
            },
            ModKind::Data => continue,
        };

        let mut handler = ModStartupHandler::default();
        match host.call(entry::DESCRIBE, &Value::Null, &mut handler) {
            Ok(out) if out.ok() => {}
            Ok(out) => {
                let msg = out
                    .reply
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("code mod DESCRIBE failed")
                    .to_owned();
                specula_core::trace_event!(
                    &specula::trace_sink::ENGINE,
                    Warn,
                    "player.code_mod_quarantined",
                    id = entry.id.as_str(),
                    phase = "describe",
                    error = msg.as_str()
                );
                report.quarantined.push(QuarantinedMod {
                    id: entry.id.clone(),
                    file: entry.file.clone(),
                    code: "describe_failed",
                    message: msg,
                });
                continue;
            }
            Err(e) => {
                specula_core::trace_event!(
                    &specula::trace_sink::ENGINE,
                    Warn,
                    "player.code_mod_quarantined",
                    id = entry.id.as_str(),
                    phase = "describe",
                    code = e.code,
                    error = e.message.as_str()
                );
                report.quarantined.push(QuarantinedMod {
                    id: entry.id.clone(),
                    file: entry.file.clone(),
                    code: "describe_failed",
                    message: e.to_string(),
                });
                continue;
            }
        }

        match host.call(entry::START, &start_input, &mut handler) {
            Ok(out) if out.ok() => {}
            Ok(out) => {
                let msg = out
                    .reply
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("code mod START failed")
                    .to_owned();
                specula_core::trace_event!(
                    &specula::trace_sink::ENGINE,
                    Warn,
                    "player.code_mod_quarantined",
                    id = entry.id.as_str(),
                    phase = "start",
                    error = msg.as_str()
                );
                report.quarantined.push(QuarantinedMod {
                    id: entry.id.clone(),
                    file: entry.file.clone(),
                    code: "start_failed",
                    message: msg,
                });
                continue;
            }
            Err(e) => {
                specula_core::trace_event!(
                    &specula::trace_sink::ENGINE,
                    Warn,
                    "player.code_mod_quarantined",
                    id = entry.id.as_str(),
                    phase = "start",
                    code = e.code,
                    error = e.message.as_str()
                );
                report.quarantined.push(QuarantinedMod {
                    id: entry.id.clone(),
                    file: entry.file.clone(),
                    code: "start_failed",
                    message: e.to_string(),
                });
                continue;
            }
        }

        specula_core::trace_event!(
            &specula::trace_sink::ENGINE,
            Info,
            "player.code_mod_started",
            id = entry.id.as_str(),
            backend = host.backend().as_str(),
            isolation = host.isolation_label()
        );
        active_hosts.push(host);
    }

    active_hosts
}

fn run_player() -> Result<(), String> {
    let (explicit_dir, no_mods, rest) = split_player_args(std::env::args().skip(1))?;
    let mut opts = specula::parse_standalone_args(rest.into_iter())?;

    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .ok_or_else(|| "cannot determine executable directory".to_owned())?;
    let bundle_dir = explicit_dir
        .or_else(|| opts.packs.first().and_then(|p| p.parent().filter(|d| !d.as_os_str().is_empty()).map(Path::to_path_buf)))
        .unwrap_or(exe_dir);

    let manifest = read_release_if_present(&bundle_dir)?;

    let mut pack_paths: Vec<PathBuf> = Vec::new();
    let mut expected_seals: Vec<(String, Option<String>)> = Vec::new();
    if !opts.packs.is_empty() {
        pack_paths = opts.packs.clone();
    } else if let Some(ref rel) = manifest {
        // When `release.json` is present, mount ONLY the packs explicitly declared (and sealed)
        // in it; unlisted `patch_*.spak` files dropped beside the executable are never auto-mounted.
        for p in &rel.packs {
            let full = pack_source::check_confined_regular_file(&bundle_dir, &p.file, "release.packs")?;
            pack_paths.push(full);
            expected_seals.push((p.file.clone(), p.sha256.clone()));
        }
    } else {
        pack_paths = pack_source::discover_pack_paths(&bundle_dir);
    }

    if pack_paths.is_empty() {
        return Err(format!(
            "no base.spak archive found in {} (export the project with `specula export` or pass --pack FILE)",
            bundle_dir.display()
        ));
    }

    let (mut stack, pack_digests) =
        pack_source::open_pack_stack_verified_in(Some(&bundle_dir), &pack_paths, &expected_seals)?;

    let mods_policy = manifest
        .as_ref()
        .map_or_else(ModPolicy::default, |rel| rel.mods);
    let mut mods_report =
        pack_source::mount_opt_in_mods(&mut stack, &bundle_dir, &mods_policy, no_mods)?;
    for m in &mods_report.active {
        specula_core::trace_event!(
            &specula::trace_sink::ENGINE,
            Info,
            "player.mod_mounted",
            id = m.manifest.id.as_str(),
            kind = m.manifest.kind.as_str(),
            file = m.file.as_str()
        );
    }
    for q in &mods_report.quarantined {
        specula_core::trace_event!(
            &specula::trace_sink::ENGINE,
            Warn,
            "player.mod_quarantined",
            id = q.id.as_str(),
            code = q.code,
            file = q.file.as_str(),
            error = q.message.as_str()
        );
    }
    for c in &mods_report.conflicts {
        specula_core::trace_event!(
            &specula::trace_sink::ENGINE,
            Info,
            "player.mod_conflict",
            path = c.path.as_str(),
            mods = c.mods.join(",")
        );
    }

    let staging_dir = opts
        .cache
        .clone()
        .unwrap_or_else(|| std::env::temp_dir().join("specula-player-mods"))
        .join("staged-mods");
    let _active_code_mods = activate_sandboxed_code_mods(&mut mods_report, &mods_policy, &staging_dir);

    let source: Arc<dyn AssetSource> = Arc::new(stack);

    let (game_name, preloaded_modules, steam_app_id) = match &manifest {
        Some(rel) => {
            let mods = verify_and_load_modules(&bundle_dir, &rel.modules)?;
            (rel.game_name.clone(), mods, rel.steam_app_id)
        }
        None => ("specula-player".to_owned(), Vec::new(), None),
    };

    let shell = Shell::open_from_source(&game_name, source.as_ref())
        .map_err(|e| format!("cannot start game {game_name:?} from pack: {e}"))?;

    opts.asset_source = Some(source);
    opts.preloaded_modules = preloaded_modules;
    opts.steam_app_id = steam_app_id;
    opts.pack_digests = pack_digests;

    specula::run_standalone(Box::new(shell), opts)
}

fn main() -> Result<(), String> {
    if let Err(err) = run_player() {
        specula_core::trace_event!(&specula::trace_sink::ENGINE, Error, "player.failed", error = err.as_str());
        return Err(err);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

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

    fn push_str(out: &mut Vec<u8>, s: &str) {
        push_u32_leb(out, s.len() as u32);
        out.extend_from_slice(s.as_bytes());
    }

    fn push_section(out: &mut Vec<u8>, id: u8, payload: &[u8]) {
        out.push(id);
        push_u32_leb(out, payload.len() as u32);
        out.extend_from_slice(payload);
    }

    /// Minimal Specula-ABI `.wasm` module: returns OK (0) for every entry, or traps if `trap` is true.
    fn minimal_wasm_mod(trap: bool) -> Vec<u8> {
        let mut wasm = vec![0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00];
        let mut types = Vec::new();
        push_u32_leb(&mut types, 4);
        types.extend_from_slice(&[0x60, 0, 1, 0x7F]); // ()->i32
        types.extend_from_slice(&[0x60, 1, 0x7F, 1, 0x7F]); // (i32)->i32
        types.extend_from_slice(&[0x60, 2, 0x7F, 0x7F, 0]); // (i32,i32)->()
        types.extend_from_slice(&[0x60, 3, 0x7F, 0x7F, 0x7F, 1, 0x7F]); // (i32,i32,i32)->i32
        push_section(&mut wasm, 1, &types);
        push_section(&mut wasm, 3, &[4, 0, 1, 2, 3]);
        push_section(&mut wasm, 5, &[1, 0x01, 1, 2]);
        let mut exports = Vec::new();
        push_u32_leb(&mut exports, 5);
        push_str(&mut exports, "memory");
        exports.extend_from_slice(&[0x02, 0]);
        push_str(&mut exports, "specula_wasm_abi_version");
        exports.extend_from_slice(&[0x00, 0]);
        push_str(&mut exports, "specula_wasm_alloc");
        exports.extend_from_slice(&[0x00, 1]);
        push_str(&mut exports, "specula_wasm_dealloc");
        exports.extend_from_slice(&[0x00, 2]);
        push_str(&mut exports, "specula_wasm_call");
        exports.extend_from_slice(&[0x00, 3]);
        push_section(&mut wasm, 7, &exports);

        let b_abi = vec![0x00, 0x41, 0x01, 0x0B];
        let b_alloc = vec![0x00, 0x41, 0x80, 0x08, 0x0B]; // returns 1024
        let b_dealloc = vec![0x00, 0x0B];
        let b_call = if trap {
            vec![0x00, 0x00, 0x0B] // unreachable
        } else {
            vec![0x00, 0x41, 0x00, 0x0B] // return status::OK
        };
        let mut code = Vec::new();
        push_u32_leb(&mut code, 4);
        for b in [&b_abi, &b_alloc, &b_dealloc, &b_call] {
            push_u32_leb(&mut code, b.len() as u32);
            code.extend_from_slice(b);
        }
        push_section(&mut wasm, 10, &code);
        wasm
    }

    #[test]
    fn parses_release_manifest_v1() {
        let text = r#"{
            "format": "specula.release.v1",
            "game": { "name": "ambulo_demo", "kind": "shell" },
            "engine_version": "0.3.0",
            "module_abi_version": 1,
            "mod_api_version": 1,
            "mods": { "enabled": true, "allow_code_mods": true, "allow_native_code_mods": false, "mod_api_version": 1 },
            "stripped_runtime": true,
            "steam_optional": true,
            "steam_app_id": 480,
            "packs": [
                { "file": "base.spak", "sha256": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef" }
            ],
            "modules": [
                { "name": "ambulo", "file": "modules/ambulo.dll", "crc32": 305419896, "sha256": null, "abi_version": 1 }
            ]
        }"#;
        let m = parse_release_manifest(text).expect("valid release.json");
        assert_eq!(m.game_name, "ambulo_demo");
        assert_eq!(m.steam_app_id, Some(480));
        assert!(m.mods.enabled && m.mods.allow_code_mods && !m.mods.allow_native_code_mods);
        assert_eq!(m.packs.len(), 1);
        assert_eq!(m.packs[0].file, "base.spak");
        assert_eq!(m.modules.len(), 1);
        assert_eq!(m.modules[0].name, "ambulo");
        assert_eq!(m.modules[0].crc32, 305419896);
    }

    #[test]
    fn release_manifest_defaults_mods_disabled_and_refuses_inconsistent_native_flag() {
        let bare = r#"{ "format": "specula.release.v1", "game": { "name": "x" }, "packs": [], "modules": [] }"#;
        let m = parse_release_manifest(bare).expect("valid bare release.json");
        assert_eq!(m.mods, ModPolicy::default());

        let bad = r#"{
            "format": "specula.release.v1",
            "game": { "name": "x" },
            "mods": { "enabled": true, "allow_code_mods": false, "allow_native_code_mods": true },
            "packs": [],
            "modules": []
        }"#;
        assert!(parse_release_manifest(bad).is_err());
    }

    #[test]
    fn rejects_traversal_paths_in_release_manifest() {
        let bad_mod = r#"{
            "format": "specula.release.v1",
            "game": { "name": "x" },
            "packs": [],
            "modules": [{ "name": "evil", "file": "../evil.dll", "crc32": 1 }]
        }"#;
        assert!(parse_release_manifest(bad_mod).is_err());

        let bad_pack = r#"{
            "format": "specula.release.v1",
            "game": { "name": "x" },
            "packs": [{ "file": "C:\\base.spak" }],
            "modules": []
        }"#;
        assert!(parse_release_manifest(bad_pack).is_err());
    }

    #[test]
    fn splits_dir_and_no_mods_flags_before_game_args_separator() {
        let (dir, no_mods, rest) = split_player_args(
            ["--dir", "out/bundle", "--no-mods", "--headless", "--ticks", "10", "--", "--dir", "ignored", "--no-mods"]
                .into_iter()
                .map(String::from),
        )
        .unwrap();
        assert_eq!(dir, Some(PathBuf::from("out/bundle")));
        assert!(no_mods);
        assert_eq!(rest, ["--headless", "--ticks", "10", "--", "--dir", "ignored", "--no-mods"]);
    }

    #[test]
    fn activates_healthy_wasm_code_mod_and_quarantines_faulting_mod_without_crashing() {
        let policy = ModPolicy {
            enabled: true,
            allow_code_mods: true,
            allow_native_code_mods: false,
            mod_api_version: 1,
        };
        let good_bytes = minimal_wasm_mod(false);
        let bad_bytes = minimal_wasm_mod(true);
        let mut report = MountedModsReport::empty(policy, false);
        report.code_mods.push(pack_source::CodeModEntry {
            id: "good_wasm".to_owned(),
            kind: ModKind::Wasm,
            file: "good.spak".to_owned(),
            entry_path: "code/good.wasm".to_owned(),
            crc32: specula_core::checksum::crc32(&good_bytes),
            bytes: good_bytes,
            sha256: None,
        });
        report.code_mods.push(pack_source::CodeModEntry {
            id: "trap_wasm".to_owned(),
            kind: ModKind::Wasm,
            file: "trap.spak".to_owned(),
            entry_path: "code/trap.wasm".to_owned(),
            crc32: specula_core::checksum::crc32(&bad_bytes),
            bytes: bad_bytes,
            sha256: None,
        });
        report.code_mods.push(pack_source::CodeModEntry {
            id: "corrupt_wasm".to_owned(),
            kind: ModKind::Wasm,
            file: "corrupt.spak".to_owned(),
            entry_path: "code/corrupt.wasm".to_owned(),
            crc32: 0,
            bytes: b"not wasm".to_vec(),
            sha256: None,
        });

        let staging = std::env::temp_dir().join("specula-player-test-stage");
        let hosts = activate_sandboxed_code_mods(&mut report, &policy, &staging);
        assert_eq!(hosts.len(), 1);
        assert_eq!(hosts[0].isolation_label(), "wasm32");
        let q_codes: Vec<(&str, &str)> = report
            .quarantined
            .iter()
            .map(|q| (q.id.as_str(), q.code))
            .collect();
        assert_eq!(
            q_codes,
            vec![
                ("trap_wasm", "describe_failed"),
                ("corrupt_wasm", "wasm_init_failed"),
            ]
        );
    }
}
