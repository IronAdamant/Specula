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
use specula_pack::{AssetSource, ModKind, ModPolicy, PackOrigin, PackStack};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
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
        Some(v) => ModPolicy::from_json(v)
            .map_err(|e| format!("{RELEASE_FILE}: invalid \"mods\" policy: {e}"))?,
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

static PLAYER_STAGE_SEQ: AtomicU64 = AtomicU64::new(0);

fn is_reparse_or_symlink(meta: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return true;
        }
    }
    meta.file_type().is_symlink()
}

struct StagingDirGuard {
    dir: PathBuf,
}

impl StagingDirGuard {
    fn create(cache_root: Option<&Path>) -> Result<StagingDirGuard, String> {
        let base = match cache_root {
            Some(c) => c.join("staged-mods"),
            None => std::env::temp_dir(),
        };
        if let Ok(meta) = std::fs::symlink_metadata(&base) {
            if is_reparse_or_symlink(&meta) || !meta.is_dir() {
                return Err(format!(
                    "staging base {} must be a real directory (not a symlink or reparse point)",
                    base.display()
                ));
            }
        } else {
            std::fs::create_dir_all(&base)
                .map_err(|e| format!("cannot create staging base {}: {e}", base.display()))?;
        }
        let seq = PLAYER_STAGE_SEQ.fetch_add(1, Ordering::Relaxed);
        let rand_bytes = match specula_sys::random::bytes::<16>() {
            Ok(b) => b,
            Err(e) if e.code == "unsupported" => {
                let mut out = [0u8; 16];
                out[..4].copy_from_slice(&std::process::id().to_le_bytes());
                out[4..12].copy_from_slice(&seq.to_le_bytes());
                out
            }
            Err(e) => return Err(format!("OS CSPRNG unavailable for mod staging: {}", e.message)),
        };
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let mut hex = String::with_capacity(32);
        for b in rand_bytes {
            hex.push(HEX[(b >> 4) as usize] as char);
            hex.push(HEX[(b & 0x0f) as usize] as char);
        }
        let dir = base.join(format!("specula-player-mods-{}-{seq}-{hex}", std::process::id()));
        // `create_dir` fails atomically if the path already exists (never overwrites or follows a pre-planted link).
        std::fs::create_dir(&dir)
            .map_err(|e| format!("cannot create unique mod staging directory {}: {e}", dir.display()))?;
        Ok(StagingDirGuard { dir })
    }

    fn path(&self) -> &Path {
        &self.dir
    }
}

impl Drop for StagingDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn find_failed_dependency(
    id: &str,
    depends_by_id: &BTreeMap<String, Vec<String>>,
    failed_ids: &BTreeSet<String>,
) -> Option<String> {
    let mut stack: Vec<&str> = depends_by_id
        .get(id)
        .map(|deps| deps.iter().map(String::as_str).collect())
        .unwrap_or_default();
    let mut visited: BTreeSet<&str> = BTreeSet::new();
    while let Some(dep) = stack.pop() {
        if !visited.insert(dep) {
            continue;
        }
        if failed_ids.contains(dep) {
            return Some(dep.to_owned());
        }
        if let Some(next) = depends_by_id.get(dep) {
            for parent in next {
                stack.push(parent.as_str());
            }
        }
    }
    None
}

type ActiveCodeHosts = Vec<(String, Box<dyn SandboxHost>)>;

/// Instantiates permitted sandboxed code mods (`WasmSandboxHost` by default, `OsProcessSandboxHost`
/// when `allow_native_code_mods` is opted in), runs `DESCRIBE` + `START`, and quarantines any
/// failing mod (cascading immediately to dependent code mods before spawning them) cleanly without
/// crashing the player.
///
/// Returns `(started_hosts, failed_mod_ids)` keyed by mod ID so callers can prune hosts after
/// cascading checks and guarantee quarantined code mods never mount data layers onto the live VFS.
fn activate_sandboxed_code_mods(
    report: &mut MountedModsReport,
    policy: &ModPolicy,
    staging_dir: &Path,
) -> (ActiveCodeHosts, BTreeSet<String>) {
    let mut active_hosts: ActiveCodeHosts = Vec::new();
    let mut failed_ids: BTreeSet<String> = BTreeSet::new();
    if !policy.allow_code_mods || report.code_mods.is_empty() {
        return (active_hosts, failed_ids);
    }

    let depends_by_id: BTreeMap<String, Vec<String>> = report
        .active
        .iter()
        .map(|m| (m.manifest.id.clone(), m.manifest.depends.clone()))
        .collect();

    let limits = SandboxLimits::default();
    let start_input = Value::map()
        .with("tick", 0i64)
        .with("tick_hz", 60i64)
        .with("seed", 1i64)
        .with("reloaded", false)
        .with("generation", 1i64);

    for entry in &report.code_mods {
        if let Some(dep) = find_failed_dependency(&entry.id, &depends_by_id, &failed_ids) {
            failed_ids.insert(entry.id.clone());
            report.quarantined.push(QuarantinedMod {
                id: entry.id.clone(),
                file: entry.file.clone(),
                code: specula_pack::REJ_MISSING_DEPENDENCY,
                message: format!("dependency {dep:?} was quarantined during code-mod activation"),
            });
            continue;
        }
        if !policy.permits(entry.kind) {
            let code = match entry.kind {
                ModKind::Native => specula_pack::REJ_NATIVE_CODE_MODS_DISABLED,
                _ => specula_pack::REJ_CODE_MODS_DISABLED,
            };
            failed_ids.insert(entry.id.clone());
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
                    failed_ids.insert(entry.id.clone());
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
                    failed_ids.insert(entry.id.clone());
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
                failed_ids.insert(entry.id.clone());
                report.quarantined.push(QuarantinedMod {
                    id: entry.id.clone(),
                    file: entry.file.clone(),
                    code: "describe_failed",
                    message: msg,
                });
                continue;
            }
            Err(e) => {
                failed_ids.insert(entry.id.clone());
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
                failed_ids.insert(entry.id.clone());
                report.quarantined.push(QuarantinedMod {
                    id: entry.id.clone(),
                    file: entry.file.clone(),
                    code: "start_failed",
                    message: msg,
                });
                continue;
            }
            Err(e) => {
                failed_ids.insert(entry.id.clone());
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
        active_hosts.push((entry.id.clone(), host));
    }

    (active_hosts, failed_ids)
}

/// Validates and activates opt-in code mods BEFORE pushing already-opened, already-validated mod
/// `.spak` readers onto `stack` (zero second disk open), guaranteeing that a quarantined code mod
/// (and any mod depending on it) leaves ZERO live [`SandboxHost`] instances and ZERO data assets
/// mounted in the live VFS stack.
fn mount_and_activate_mods(
    stack: &mut PackStack,
    bundle_dir: &Path,
    policy: &ModPolicy,
    no_mods: bool,
    staging_dir: &Path,
) -> Result<(MountedModsReport, ActiveCodeHosts), String> {
    let (mut report, prepared) = pack_source::prepare_opt_in_mods(bundle_dir, policy, no_mods)?;
    if prepared.is_empty() {
        return Ok((report, Vec::new()));
    }

    let (mut active_hosts, mut failed_ids) =
        activate_sandboxed_code_mods(&mut report, policy, staging_dir);

    let mut surviving = Vec::with_capacity(prepared.len());
    for item in prepared {
        let m = item.mounted;
        if failed_ids.contains(&m.manifest.id) {
            continue;
        }
        if let Some(dep) = m.manifest.depends.iter().find(|d| failed_ids.contains(d.as_str())) {
            failed_ids.insert(m.manifest.id.clone());
            report.quarantined.push(QuarantinedMod {
                id: m.manifest.id,
                file: m.file,
                code: specula_pack::REJ_MISSING_DEPENDENCY,
                message: format!("dependency {dep:?} was quarantined during code-mod activation"),
            });
            continue;
        }
        stack.push(PackOrigin::Mod(m.manifest.id.clone()), item.reader);
        surviving.push(m);
    }

    active_hosts.retain(|(id, _)| !failed_ids.contains(id));
    report.active = surviving;
    report.code_mods.retain(|c| !failed_ids.contains(&c.id));
    report.quarantined.sort_by(|a, b| {
        a.id.cmp(&b.id)
            .then_with(|| a.code.cmp(b.code))
            .then_with(|| a.file.cmp(&b.file))
    });
    report.conflicts = stack.mod_conflicts();
    Ok((report, active_hosts))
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
    // Keep `_staging_guard` alive longer than `_active_code_mods` (Rust drops locals in reverse
    // order) so native workers exit and clean up staged DLLs before the unique temp dir is removed.
    let staging_guard = if !no_mods && mods_policy.allow_code_mods {
        Some(StagingDirGuard::create(opts.cache.as_deref())?)
    } else {
        None
    };
    let staging_fallback = std::env::temp_dir();
    let staging_dir = staging_guard
        .as_ref()
        .map_or(staging_fallback.as_path(), StagingDirGuard::path);
    let (mods_report, _active_code_mods) =
        mount_and_activate_mods(&mut stack, &bundle_dir, &mods_policy, no_mods, staging_dir)?;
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

    /// Minimal Specula-ABI `.wasm` module: returns OK (0) for every entry, traps unconditionally
    /// when `trap_entry == Some(u32::MAX)`, or traps specifically on `entry == e` when
    /// `trap_entry == Some(e)`.
    fn minimal_wasm_mod_with_trap(trap_entry: Option<u32>) -> Vec<u8> {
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
        let b_call = match trap_entry {
            None => vec![0x00, 0x41, 0x00, 0x0B], // return status::OK
            Some(u32::MAX) => vec![0x00, 0x00, 0x0B], // unreachable
            Some(e) => {
                // local.get 0; i32.const e; i32.eq; if () unreachable; end; i32.const 0; end
                let mut body = vec![0x00, 0x20, 0x00, 0x41];
                push_u32_leb(&mut body, e); // small non-negative entry id fits signed LEB too
                body.extend_from_slice(&[0x46, 0x04, 0x40, 0x00, 0x0B, 0x41, 0x00, 0x0B]);
                body
            }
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

    /// Minimal Specula-ABI `.wasm` module: returns OK (0) for every entry, or traps if `trap` is true.
    fn minimal_wasm_mod(trap: bool) -> Vec<u8> {
        minimal_wasm_mod_with_trap(if trap { Some(u32::MAX) } else { None })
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

        let bad_code_off = r#"{
            "format": "specula.release.v1",
            "game": { "name": "x" },
            "mods": { "enabled": false, "allow_code_mods": true, "allow_native_code_mods": false },
            "packs": [],
            "modules": []
        }"#;
        assert!(parse_release_manifest(bad_code_off).is_err());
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
            bytes_len: good_bytes.len(),
            bytes: good_bytes,
            sha256: None,
        });
        report.code_mods.push(pack_source::CodeModEntry {
            id: "trap_wasm".to_owned(),
            kind: ModKind::Wasm,
            file: "trap.spak".to_owned(),
            entry_path: "code/trap.wasm".to_owned(),
            crc32: specula_core::checksum::crc32(&bad_bytes),
            bytes_len: bad_bytes.len(),
            bytes: bad_bytes,
            sha256: None,
        });
        report.code_mods.push(pack_source::CodeModEntry {
            id: "corrupt_wasm".to_owned(),
            kind: ModKind::Wasm,
            file: "corrupt.spak".to_owned(),
            entry_path: "code/corrupt.wasm".to_owned(),
            crc32: 0,
            bytes_len: 8,
            bytes: b"not wasm".to_vec(),
            sha256: None,
        });

        let staging = StagingDirGuard::create(None).expect("create unique staging dir");
        let (hosts, failed_ids) = activate_sandboxed_code_mods(&mut report, &policy, staging.path());
        assert_eq!(hosts.len(), 1);
        assert_eq!(hosts[0].0, "good_wasm");
        assert_eq!(hosts[0].1.isolation_label(), "wasm32");
        assert!(failed_ids.contains("trap_wasm"));
        assert!(failed_ids.contains("corrupt_wasm"));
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

    #[test]
    fn quarantined_code_mod_leaves_zero_data_assets_mounted_in_stack() {
        use specula_pack::PackBuilder;

        let staging = StagingDirGuard::create(None).expect("staging");
        let bundle = staging.path().join("bundle");
        let mods_dir = bundle.join("mods");
        std::fs::create_dir_all(&mods_dir).unwrap();

        let write_spak = |path: &Path, entries: &[(&str, &[u8])]| {
            let mut pb = PackBuilder::new();
            for (rel, bytes) in entries {
                pb.add_bytes(*rel, bytes.to_vec()).unwrap();
            }
            pb.write_file(path).unwrap();
        };

        let base_spak = bundle.join("base.spak");
        write_spak(&base_spak, &[("assets/strings/en.json", br#"{"title":"Base"}"#)]);

        // Failing WASM code mod that also ships data overrides -> MUST leave ZERO assets in stack!
        let bad_manifest = r#"{"format":"specula.mod.v1","id":"bad_code","name":"Bad Code","version":"1.0","mod_api_version":1,"kind":"wasm","entry":"code/bad.wasm"}"#;
        let bad_wasm = minimal_wasm_mod(true);
        write_spak(
            &mods_dir.join("bad_code.spak"),
            &[
                ("mod.json", bad_manifest.as_bytes()),
                ("code/bad.wasm", &bad_wasm),
                ("assets/strings/en.json", br#"{"title":"HijackedByFailedMod"}"#),
                ("assets/bad_only.json", br#"{"bad":true}"#),
            ],
        );

        // Data mod depending on bad_code -> cascades to missing_dependency and mounts ZERO assets!
        let dep_manifest = r#"{"format":"specula.mod.v1","id":"dep_on_bad","name":"Dep","version":"1.0","mod_api_version":1,"kind":"data","depends":["bad_code"]}"#;
        write_spak(
            &mods_dir.join("dep_on_bad.spak"),
            &[
                ("mod.json", dep_manifest.as_bytes()),
                ("assets/dep_only.json", br#"{"dep":true}"#),
            ],
        );

        // Healthy WASM code mod -> activates AND mounts its data asset cleanly!
        let good_manifest = r#"{"format":"specula.mod.v1","id":"good_code","name":"Good Code","version":"1.0","mod_api_version":1,"kind":"wasm","entry":"code/good.wasm"}"#;
        let good_wasm = minimal_wasm_mod(false);
        write_spak(
            &mods_dir.join("good_code.spak"),
            &[
                ("mod.json", good_manifest.as_bytes()),
                ("code/good.wasm", &good_wasm),
                ("assets/good_only.json", br#"{"good":true}"#),
            ],
        );

        let policy = ModPolicy {
            enabled: true,
            allow_code_mods: true,
            allow_native_code_mods: false,
            mod_api_version: 1,
        };
        let mut stack = pack_source::open_pack_stack(&[base_spak]).expect("open base");
        let (report, hosts) = mount_and_activate_mods(&mut stack, &bundle, &policy, false, staging.path())
            .expect("mount and activate");

        assert_eq!(hosts.len(), 1);
        let active_ids: Vec<&str> = report.active.iter().map(|m| m.manifest.id.as_str()).collect();
        assert_eq!(active_ids, vec!["good_code"]);
        assert_eq!(
            stack.read_text("assets/strings/en.json").unwrap(),
            r#"{"title":"Base"}"#,
            "quarantined code mod must not override base assets"
        );
        assert_eq!(stack.origin_of("assets/strings/en.json"), Some(PackOrigin::Base));
        assert!(!stack.exists("assets/bad_only.json"));
        assert!(!stack.exists("assets/dep_only.json"));
        assert!(stack.exists("assets/good_only.json"));
        assert_eq!(
            stack.origin_of("assets/good_only.json"),
            Some(PackOrigin::Mod("good_code".to_owned()))
        );
        let q_codes: Vec<(&str, &str)> = report
            .quarantined
            .iter()
            .map(|q| (q.id.as_str(), q.code))
            .collect();
        assert_eq!(
            q_codes,
            vec![
                ("bad_code", "describe_failed"),
                ("dep_on_bad", specula_pack::REJ_MISSING_DEPENDENCY),
            ]
        );
    }

    #[test]
    fn failed_code_mod_start_cascades_to_dependent_code_mod_without_leaking_host() {
        use specula_pack::PackBuilder;

        let staging = StagingDirGuard::create(None).expect("staging");
        let bundle = staging.path().join("bundle");
        let mods_dir = bundle.join("mods");
        std::fs::create_dir_all(&mods_dir).unwrap();

        let write_spak = |path: &Path, entries: &[(&str, &[u8])]| {
            let mut pb = PackBuilder::new();
            for (rel, bytes) in entries {
                pb.add_bytes(*rel, bytes.to_vec()).unwrap();
            }
            pb.write_file(path).unwrap();
        };

        let base_spak = bundle.join("base.spak");
        write_spak(&base_spak, &[("assets/strings/en.json", br#"{"title":"Base"}"#)]);

        // Code mod A succeeds DESCRIBE, traps on START -> must quarantine as start_failed.
        let mod_a_manifest = r#"{"format":"specula.mod.v1","id":"mod_a","name":"Mod A","version":"1.0","mod_api_version":1,"kind":"wasm","entry":"code/a.wasm"}"#;
        let mod_a_wasm = minimal_wasm_mod_with_trap(Some(entry::START));
        write_spak(
            &mods_dir.join("mod_a.spak"),
            &[
                ("mod.json", mod_a_manifest.as_bytes()),
                ("code/a.wasm", &mod_a_wasm),
                ("assets/a_data.json", br#"{"from":"a"}"#),
            ],
        );

        // Code mod B is healthy WASM depending directly on mod_a -> MUST NOT survive in active_hosts or stack!
        let mod_b_manifest = r#"{"format":"specula.mod.v1","id":"mod_b","name":"Mod B","version":"1.0","mod_api_version":1,"kind":"wasm","depends":["mod_a"],"entry":"code/b.wasm"}"#;
        let mod_b_wasm = minimal_wasm_mod(false);
        write_spak(
            &mods_dir.join("mod_b.spak"),
            &[
                ("mod.json", mod_b_manifest.as_bytes()),
                ("code/b.wasm", &mod_b_wasm),
                ("assets/b_data.json", br#"{"from":"b"}"#),
            ],
        );

        // Intermediate data mod depending on mod_a, and code mod C depending on that data mod ->
        // transitive cascade MUST also keep mod_c out of active_hosts and stack!
        let mid_manifest = r#"{"format":"specula.mod.v1","id":"mid_data","name":"Mid","version":"1.0","mod_api_version":1,"kind":"data","depends":["mod_a"]}"#;
        write_spak(
            &mods_dir.join("mid_data.spak"),
            &[
                ("mod.json", mid_manifest.as_bytes()),
                ("assets/mid_data.json", br#"{"from":"mid"}"#),
            ],
        );
        let mod_c_manifest = r#"{"format":"specula.mod.v1","id":"mod_c","name":"Mod C","version":"1.0","mod_api_version":1,"kind":"wasm","depends":["mid_data"],"entry":"code/c.wasm"}"#;
        write_spak(
            &mods_dir.join("mod_c.spak"),
            &[
                ("mod.json", mod_c_manifest.as_bytes()),
                ("code/c.wasm", &mod_b_wasm),
                ("assets/c_data.json", br#"{"from":"c"}"#),
            ],
        );

        let policy = ModPolicy {
            enabled: true,
            allow_code_mods: true,
            allow_native_code_mods: false,
            mod_api_version: 1,
        };
        let mut stack = pack_source::open_pack_stack(&[base_spak]).expect("open base");
        let (report, hosts) = mount_and_activate_mods(&mut stack, &bundle, &policy, false, staging.path())
            .expect("mount and activate");

        assert!(
            hosts.is_empty(),
            "dependent code mods B/C must NEVER leak a live SandboxHost: {:?}",
            hosts.iter().map(|(id, _)| id).collect::<Vec<_>>()
        );
        assert!(report.active.is_empty());
        assert!(report.code_mods.is_empty());
        assert!(!stack.exists("assets/a_data.json"));
        assert!(!stack.exists("assets/b_data.json"));
        assert!(!stack.exists("assets/mid_data.json"));
        assert!(!stack.exists("assets/c_data.json"));
        let q_codes: Vec<(&str, &str)> = report
            .quarantined
            .iter()
            .map(|q| (q.id.as_str(), q.code))
            .collect();
        assert_eq!(
            q_codes,
            vec![
                ("mid_data", specula_pack::REJ_MISSING_DEPENDENCY),
                ("mod_a", "start_failed"),
                ("mod_b", specula_pack::REJ_MISSING_DEPENDENCY),
                ("mod_c", specula_pack::REJ_MISSING_DEPENDENCY),
            ]
        );
    }
}
