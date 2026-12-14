//! `specula-player`: stripped standalone runtime executable for exported Specula `game.json`
//! projects with pre-compiled gameplay modules.
//!
//! - Zero MCP server, zero HTTP/TCP listeners, zero agent/editor crates, zero Cargo invocations.
//! - Reads `release.json` (`format = "specula.release.v1"`) beside the executable (or in `--dir`),
//!   verifies `.spak` seals and every shipped module's CRC-32 + OS SHA-256 digest before loading
//!   it via `open_path`, mounts `base.spak` + sorted `patch_*.spak`, boots `specula::shell::Shell`
//!   exclusively from the read-only `.spak` archive, and runs windowed or `--headless --ticks N`.

#![forbid(unsafe_code)]

use specula::logic::{ModuleCode, ABI_VERSION};
use specula::shell::Shell;
use specula::pack_source;
use specula_core::Json;
use specula_pack::AssetSource;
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

    Ok(ReleaseManifest { game_name, steam_app_id, packs, modules })
}

fn split_dir_arg(argv: impl Iterator<Item = String>) -> Result<(Option<PathBuf>, Vec<String>), String> {
    let mut dir = None;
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
        } else {
            rest.push(arg);
        }
    }
    Ok((dir, rest))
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

fn run_player() -> Result<(), String> {
    let (explicit_dir, rest) = split_dir_arg(std::env::args().skip(1))?;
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

    let (stack, pack_digests) =
        pack_source::open_pack_stack_verified_in(Some(&bundle_dir), &pack_paths, &expected_seals)?;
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

    #[test]
    fn parses_release_manifest_v1() {
        let text = r#"{
            "format": "specula.release.v1",
            "game": { "name": "ambulo_demo", "kind": "shell" },
            "engine_version": "0.3.0",
            "module_abi_version": 1,
            "mod_api_version": 1,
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
        assert_eq!(m.packs.len(), 1);
        assert_eq!(m.packs[0].file, "base.spak");
        assert_eq!(m.modules.len(), 1);
        assert_eq!(m.modules[0].name, "ambulo");
        assert_eq!(m.modules[0].crc32, 305419896);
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
    fn splits_dir_flag_before_game_args_separator() {
        let (dir, rest) = split_dir_arg(
            ["--dir", "out/bundle", "--headless", "--ticks", "10", "--", "--dir", "ignored"]
                .into_iter()
                .map(String::from),
        )
        .unwrap();
        assert_eq!(dir, Some(PathBuf::from("out/bundle")));
        assert_eq!(rest, ["--headless", "--ticks", "10", "--", "--dir", "ignored"]);
    }
}
