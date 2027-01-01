//! `specula export` CLI implementation (M6 Part 8 / P9-D): bundles a Specula project into a
//! stripped, standalone, licence-verified release folder (`base.spak` or delta `patch.spak`,
//! `LICENSES.txt`, `release.json`, stripped executable, and pre-compiled verified modules).
//!
//! Runs strictly in the short command-line process (`launch_run`), never on the engine thread.
//!
//! **Hard licence enforcement (zero bypass):** every shippable asset must be covered by a valid
//! `specula.licenses.v1` entry in `licenses.json`. Missing or invalid licences hard-refuse export
//! before any `.spak` archive or bundle output is written.

use crate::disk::{self, Category, Need};
use crate::launch_cli::ExportArgs;
use crate::perf::PerfConfig;
use specula_core::checksum::crc32;
use specula_core::Json;
use specula_logic::build::{BuildRequest, BuildService};
use specula_ludus::{GameFile, ModsPolicy};
use specula_pack::{
    audit_manifest_rules, diff_to_delta_bytes, render_notices, seal_bytes, verify_licenses,
    walk_shippable_files, DeltaStats, EntryOp, LicenseAudit, LicenseManifest, PackBuilder,
    PackError, PackStats, SealStatus,
};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

mod patch_release;
mod player_workspace;

use patch_release::{PatchBase, PatchedFields, PATCH_FILE};

/// Versioned schema identifier written into `release.json`.
pub const RELEASE_FORMAT: &str = "specula.release.v1";
/// Modding API contract version stamped into `release.json` (Part 9 ready).
pub const MOD_API_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ProjectKind {
    Shell,
    Hosted,
}

impl ProjectKind {
    fn as_str(self) -> &'static str {
        match self {
            ProjectKind::Shell => "shell",
            ProjectKind::Hosted => "hosted",
        }
    }
}

struct ProjectPlan {
    kind: ProjectKind,
    name: String,
    project_dir: PathBuf,
    assets_dir: Option<PathBuf>,
    game_file: Option<GameFile>,
    licenses_path: PathBuf,
}

struct BuiltPack {
    file_name: String,
    bytes: Vec<u8>,
    stats: PackStats,
    delta: Option<DeltaStats>,
    seal_status: &'static str,
    sha256: Option<String>,
}

struct StagedModule {
    name: String,
    rel_file: String,
    bytes: u64,
    crc32: u32,
    sha256: Option<String>,
    abi_version: u32,
}

fn refusal(code: &str, message: impl Into<String>) -> (i32, Json) {
    (1, Json::obj([("error", Json::from(code)), ("message", Json::from(message.into()))]))
}

fn license_refusal(audit: &LicenseAudit) -> (i32, Json) {
    let mut offending: Vec<String> = audit.missing.clone();
    for issue in &audit.invalid {
        if !offending.contains(&issue.subject) {
            offending.push(issue.subject.clone());
        }
    }
    offending.sort();
    let invalid_json: Vec<Json> = audit
        .invalid
        .iter()
        .map(|i| {
            Json::obj([
                ("subject", Json::from(i.subject.as_str())),
                ("kind", Json::from(i.kind.code())),
                ("message", Json::from(i.message.as_str())),
            ])
        })
        .collect();
    let msg = format!(
        "export refused: {} unlicensed asset(s) and {} invalid licence record(s) (zero bypass)",
        audit.missing.len(),
        audit.invalid.len()
    );
    (
        1,
        Json::obj([
            ("error", Json::from("license_refused")),
            ("message", Json::from(msg)),
            ("total_files", Json::from(audit.total_files)),
            ("covered_files", Json::from(audit.covered.len())),
            ("offending_paths", Json::arr(offending.iter().map(|s| Json::from(s.as_str())))),
            ("missing", Json::arr(audit.missing.iter().map(|s| Json::from(s.as_str())))),
            ("invalid", Json::Arr(invalid_json)),
        ]),
    )
}

fn inspect_project(project_dir: &Path) -> Result<ProjectPlan, (i32, Json)> {
    if !project_dir.is_dir() {
        return Err(refusal("missing_project", format!("{} is not a directory", project_dir.display())));
    }
    let game_json_path = project_dir.join(specula_ludus::game::FILE);
    let assets_candidate = project_dir.join("assets");
    let has_assets = assets_candidate.is_dir();

    let (kind, name, game_file) = if game_json_path.is_file() {
        let text = std::fs::read_to_string(&game_json_path)
            .map_err(|e| refusal("io", format!("cannot read {}: {e}", game_json_path.display())))?;
        let parsed = GameFile::parse(&text)
            .map_err(|e| refusal("invalid_game_file", format!("{}: {e}", game_json_path.display())))?;
        let fallback = project_dir
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("specula_game")
            .to_owned();
        let name = if parsed.title.trim().is_empty() { fallback } else { parsed.title.clone() };
        (ProjectKind::Shell, name, Some(parsed))
    } else if has_assets {
        let name = project_dir
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("specula_game")
            .to_owned();
        (ProjectKind::Hosted, name, None)
    } else {
        return Err(refusal(
            "not_a_project",
            format!(
                "{} has neither {} nor an assets/ folder",
                project_dir.display(),
                specula_ludus::game::FILE
            ),
        ));
    };

    let licenses_root = project_dir.join("licenses.json");
    let licenses_assets = assets_candidate.join("licenses.json");
    let licenses_path = if licenses_root.is_file() {
        licenses_root
    } else if licenses_assets.is_file() {
        licenses_assets
    } else {
        let (_, mut err) = refusal(
            "license_missing",
            "missing licenses.json: every exported project must provide a specula.licenses.v1 manifest (no bypass flag exists)",
        );
        err.set("expected_path", Json::from(licenses_root.to_string_lossy().as_ref()));
        return Err((1, err));
    };

    Ok(ProjectPlan {
        kind,
        name,
        project_dir: project_dir.to_path_buf(),
        assets_dir: has_assets.then_some(assets_candidate),
        game_file,
        licenses_path,
    })
}

fn verify_project_licenses(plan: &ProjectPlan) -> Result<(LicenseManifest, LicenseAudit), (i32, Json)> {
    let manifest = LicenseManifest::load(&plan.licenses_path).map_err(|e| {
        refusal(
            "license_invalid",
            format!("{}: {e}", plan.licenses_path.display()),
        )
    })?;

    if let Some(assets_dir) = &plan.assets_dir {
        match verify_licenses(assets_dir, &manifest) {
            Ok(audit) => Ok((manifest, audit)),
            Err(PackError::LicenseAuditFailed(audit)) => Err(license_refusal(&audit)),
            Err(e) => Err(refusal("license_error", e.to_string())),
        }
    } else {
        // Shell project with game.json only (no assets/ folder): validate every manifest rule in memory.
        let audit = audit_manifest_rules(&manifest);
        if audit.is_clean() {
            Ok((manifest, audit))
        } else {
            Err(license_refusal(&audit))
        }
    }
}

fn build_shell_asset_map(plan: &ProjectPlan) -> Result<BTreeMap<String, Vec<u8>>, (i32, Json)> {
    let mut map = BTreeMap::new();
    let game_path = plan.project_dir.join(specula_ludus::game::FILE);
    let game_bytes = std::fs::read(&game_path)
        .map_err(|e| refusal("io", format!("cannot read {}: {e}", game_path.display())))?;
    map.insert(specula_ludus::game::FILE.to_owned(), game_bytes);
    if let Some(assets_dir) = &plan.assets_dir {
        let files = walk_shippable_files(assets_dir)
            .map_err(|e| refusal("pack_error", format!("failed walking {}: {e}", assets_dir.display())))?;
        for (rel, disk_path) in files {
            let data = std::fs::read(&disk_path)
                .map_err(|e| refusal("io", format!("cannot read {}: {e}", disk_path.display())))?;
            map.insert(format!("assets/{rel}"), data);
        }
    }
    Ok(map)
}

fn build_pack(plan: &ProjectPlan, patch_base: Option<&PatchBase>) -> Result<BuiltPack, (i32, Json)> {
    let (file_name, bytes, stats, delta) = match (plan.kind, patch_base) {
        (ProjectKind::Hosted, None) => {
            let assets_dir = plan.assets_dir.as_ref().ok_or_else(|| refusal("missing_assets", "hosted project has no assets/ folder"))?;
            let mut builder = PackBuilder::new();
            builder.add_dir(assets_dir).map_err(|e| refusal("pack_error", e.to_string()))?;
            let (bytes, stats) = builder.build_bytes().map_err(|e| refusal("pack_error", e.to_string()))?;
            ("base.spak".to_owned(), bytes, stats, None)
        }
        (ProjectKind::Hosted, Some(base)) => {
            let assets_dir = plan.assets_dir.as_ref().ok_or_else(|| refusal("missing_assets", "hosted project has no assets/ folder"))?;
            let (bytes, dstats) = diff_to_delta_bytes(&base.reader, assets_dir)
                .map_err(|e| refusal("pack_error", e.to_string()))?;
            (PATCH_FILE.to_owned(), bytes, dstats.pack, Some(dstats))
        }
        (ProjectKind::Shell, None) => {
            let map = build_shell_asset_map(plan)?;
            let mut builder = PackBuilder::new();
            for (rel, data) in map {
                builder.add_bytes(rel, data).map_err(|e| refusal("pack_error", e.to_string()))?;
            }
            let (bytes, stats) = builder.build_bytes().map_err(|e| refusal("pack_error", e.to_string()))?;
            ("base.spak".to_owned(), bytes, stats, None)
        }
        (ProjectKind::Shell, Some(base)) => {
            let base = &base.reader;
            let map = build_shell_asset_map(plan)?;
            let mut builder = PackBuilder::new_delta();
            let mut added = 0u32;
            let mut modified = 0u32;
            let mut deleted = 0u32;
            let mut unchanged = 0u32;
            for (rel, data) in &map {
                let raw_crc = crc32(data);
                let raw_len = data.len() as u64;
                match base.entry(rel) {
                    Some(prev) if prev.op == EntryOp::Put && prev.raw_len == raw_len && prev.raw_crc32 == raw_crc => {
                        unchanged += 1;
                    }
                    Some(prev) if prev.op == EntryOp::Put => {
                        modified += 1;
                        builder.add_bytes(rel.clone(), data.clone()).map_err(|e| refusal("pack_error", e.to_string()))?;
                    }
                    _ => {
                        added += 1;
                        builder.add_bytes(rel.clone(), data.clone()).map_err(|e| refusal("pack_error", e.to_string()))?;
                    }
                }
            }
            for entry in base.entries() {
                if entry.op == EntryOp::Put && !map.contains_key(&entry.path) {
                    deleted += 1;
                    builder.add_tombstone(entry.path.clone()).map_err(|e| refusal("pack_error", e.to_string()))?;
                }
            }
            let (bytes, stats) = builder.build_bytes().map_err(|e| refusal("pack_error", e.to_string()))?;
            let dstats = DeltaStats { added, modified, deleted, unchanged, pack: stats };
            (PATCH_FILE.to_owned(), bytes, stats, Some(dstats))
        }
    };

    let (seal_status, sha256) = match seal_bytes(&bytes).map_err(|e| refusal("seal_failed", e.to_string()))? {
        SealStatus::Verified(seal) => ("verified", Some(seal.sha256_hex)),
        SealStatus::UnsupportedPlatform => ("unsealed_platform", None),
        SealStatus::Mismatch { expected, actual } => {
            return Err(refusal("seal_failed", format!("fresh pack seal mismatch: expected {expected}, got {actual}")));
        }
    };

    Ok(BuiltPack { file_name, bytes, stats, delta, seal_status, sha256 })
}

fn workspace_root_from(start: &Path) -> Option<PathBuf> {
    let mut cur = Some(start);
    while let Some(d) = cur {
        let cargo_toml = d.join("Cargo.toml");
        if std::fs::read_to_string(&cargo_toml).is_ok_and(|t| t.contains("[workspace]")) {
            return Some(d.to_path_buf());
        }
        cur = d.parent();
    }
    let manifest_workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    if manifest_workspace.join("Cargo.toml").is_file() {
        return Some(manifest_workspace);
    }
    None
}

fn infer_hosted_package(project_dir: &Path) -> Option<String> {
    if let Some(name) = project_dir.file_name().and_then(|n| n.to_str()) {
        if let Some(parent) = project_dir.parent() {
            let app_manifest = parent.join(format!("{name}-app")).join("Cargo.toml");
            if let Ok(text) = std::fs::read_to_string(&app_manifest) {
                if let Some(pkg) = cargo_package_name(&text) {
                    return Some(pkg);
                }
            }
        }
    }
    let manifest = project_dir.join("Cargo.toml");
    let text = std::fs::read_to_string(&manifest).ok()?;
    cargo_package_name(&text)
}

fn cargo_package_name(toml_text: &str) -> Option<String> {
    let mut in_pkg = false;
    for line in toml_text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_pkg = trimmed == "[package]";
            continue;
        }
        if in_pkg {
            if let Some(rest) = trimmed.strip_prefix("name") {
                let rest = rest.trim_start();
                if let Some(val) = rest.strip_prefix('=') {
                    let val = val.trim().trim_matches('"').trim_matches('\'');
                    if !val.is_empty() {
                        return Some(val.to_owned());
                    }
                }
            }
        }
    }
    None
}

fn build_cargo_binary(workspace: &Path, package: &str, no_default_features: bool, steam: bool) -> Result<PathBuf, (i32, Json)> {
    let mut cmd = Command::new("cargo");
    cmd.current_dir(workspace)
        .args(["build", "--release", "--message-format=json", "-p", package])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    if no_default_features {
        cmd.arg("--no-default-features");
    }
    if steam {
        cmd.args(["--features", "steam"]);
    }
    specula_sys::job::prepare_command(&mut cmd);
    let child = cmd
        .spawn()
        .map_err(|e| refusal("cargo_failed", format!("cannot run cargo for {package}: {e}")))?;
    let _job = specula_sys::job::JobObject::new(specula_sys::job::JobLimits::kill_on_close())
        .ok()
        .inspect(|j| {
            let _ = j.assign_child(&child);
        });
    let out = child
        .wait_with_output()
        .map_err(|e| refusal("cargo_failed", format!("cannot wait on cargo for {package}: {e}")))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let tail: String = stderr.lines().rev().take(20).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n");
        return Err(refusal(
            "cargo_failed",
            format!("cargo build --release -p {package} failed:\n{tail}"),
        ));
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    let mut executable: Option<PathBuf> = None;
    for line in stdout.lines() {
        let Ok(msg) = Json::parse(line) else { continue };
        if msg.get("reason").and_then(Json::as_str) != Some("compiler-artifact") {
            continue;
        }
        if let Some(exe) = msg.get("executable").and_then(Json::as_str) {
            let p = PathBuf::from(exe);
            if p.is_file() {
                executable = Some(p);
            }
        }
    }
    executable.ok_or_else(|| refusal("cargo_failed", format!("cargo built {package} but produced no binary executable")))
}

fn exe_suffix() -> &'static str {
    if cfg!(windows) { ".exe" } else { "" }
}

fn dylib_ext() -> &'static str {
    if cfg!(windows) {
        "dll"
    } else if cfg!(target_os = "macos") {
        "dylib"
    } else {
        "so"
    }
}

fn stage_binary(plan: &ProjectPlan, args: &ExportArgs, out_dir: &Path) -> Result<Option<String>, (i32, Json)> {
    let src_bin = if let Some(hosted) = &args.hosted_bin {
        if !hosted.is_file() {
            return Err(refusal("missing_binary", format!("--hosted-bin {} is not a file", hosted.display())));
        }
        Some(hosted.clone())
    } else if args.skip_build {
        if plan.kind == ProjectKind::Shell {
            let beside = std::env::current_exe()
                .ok()
                .and_then(|e| e.parent().map(|d| d.join(format!("specula-player{}", exe_suffix()))))
                .filter(|p| p.is_file());
            beside
        } else {
            None
        }
    } else {
        match plan.kind {
            ProjectKind::Shell => {
                let ws = player_workspace::player_workspace(&plan.project_dir, player_workspace::engine_checkout()).ok_or_else(|| {
                    refusal(
                        "no_workspace",
                        "cannot locate a Cargo workspace that holds crates/specula-player to build the stripped runtime (pass --hosted-bin PATH to a built specula-player, or --skip-build)",
                    )
                })?;
                Some(build_cargo_binary(&ws, player_workspace::PLAYER_PACKAGE, false, args.steam)?)
            }
            ProjectKind::Hosted => {
                let ws = workspace_root_from(&plan.project_dir)
                    .ok_or_else(|| refusal("no_workspace", "cannot locate Cargo workspace to build stripped runtime (pass --hosted-bin PATH or --skip-build)"))?;
                let pkg = infer_hosted_package(&plan.project_dir)
                    .ok_or_else(|| refusal("no_package", "cannot infer hosted Cargo package name (pass --hosted-bin PATH)"))?;
                Some(build_cargo_binary(&ws, &pkg, true, args.steam)?)
            }
        }
    };

    let Some(src) = src_bin else {
        return Ok(None);
    };
    let file_name = if plan.kind == ProjectKind::Shell {
        format!("specula-player{}", exe_suffix())
    } else {
        src.file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| refusal("invalid_binary", format!("invalid binary file name: {}", src.display())))?
            .to_owned()
    };
    let dst = out_dir.join(&file_name);
    disk::book()
        .copy(Category::Project, "export", &src, &dst, Need::Essential)
        .map_err(|e| refusal("io", format!("cannot copy {} to {}: {e}", src.display(), dst.display())))?;
    Ok(Some(file_name))
}

fn find_prebuilt_module(mod_dir: &Path, project_dir: &Path) -> Option<PathBuf> {
    let manifest = std::fs::read_to_string(mod_dir.join("Cargo.toml")).ok()?;
    let pkg = cargo_package_name(&manifest)?;
    let stem = pkg.replace('-', "_");
    let ext = dylib_ext();
    let names = if cfg!(windows) {
        vec![format!("{stem}.{ext}")]
    } else {
        vec![format!("lib{stem}.{ext}"), format!("{stem}.{ext}")]
    };
    let mut dirs = vec![mod_dir.join("target/release"), project_dir.join("target/release")];
    if let Some(ws) = workspace_root_from(mod_dir) {
        dirs.push(ws.join("target/release"));
        dirs.push(ws.join("target/debug"));
    }
    dirs.push(mod_dir.join("target/debug"));
    dirs.push(project_dir.join("target/debug"));
    for d in dirs {
        for name in &names {
            let cand = d.join(name);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

fn stage_modules(plan: &ProjectPlan, args: &ExportArgs, out_dir: &Path) -> Result<Vec<StagedModule>, (i32, Json)> {
    let Some(game) = &plan.game_file else {
        return Ok(Vec::new());
    };
    if game.modules.is_empty() {
        return Ok(Vec::new());
    }
    let modules_out = out_dir.join("modules");
    disk::book()
        .make_dir(Category::Project, &modules_out, Need::Essential)
        .map_err(|e| refusal("io", format!("cannot create {}: {e}", modules_out.display())))?;

    let build_svc = BuildService::default();
    let mut staged = Vec::with_capacity(game.modules.len());
    for rel in &game.modules {
        let mod_dir = plan.project_dir.join(rel);
        if !mod_dir.join("Cargo.toml").is_file() {
            return Err(refusal(
                "missing_module",
                format!("game.json lists module {rel:?}, but {} does not exist", mod_dir.join("Cargo.toml").display()),
            ));
        }

        let (mod_name, lib_path) = if args.skip_build {
            let lib = find_prebuilt_module(&mod_dir, &plan.project_dir).ok_or_else(|| {
                refusal(
                    "missing_prebuilt_module",
                    format!("--skip-build set, but no pre-built library was found for module {rel:?}"),
                )
            })?;
            let name = std::fs::read_to_string(mod_dir.join("Cargo.toml"))
                .ok()
                .and_then(|t| cargo_package_name(&t))
                .unwrap_or_else(|| rel.rsplit('/').next().unwrap_or(rel).to_owned());
            (name, lib)
        } else {
            let mut roots = vec![plan.project_dir.clone()];
            if let Some(ws) = workspace_root_from(&mod_dir) {
                if !roots.contains(&ws) {
                    roots.push(ws);
                }
            }
            // Always build modules outside the project folder in the per-user operator build cache
            // (ROADMAP: every module build outside the project's folder; ignores forged target/ artifacts).
            let target_dir = crate::logic::tools::export_module_target(&mod_dir);
            let req = BuildRequest {
                dir: mod_dir.clone(),
                release: true,
                check: false,
                fix: false,
                timeout: Duration::from_secs(600),
                roots,
                target_dir: Some(target_dir),
            };
            let report = build_svc.build(req);
            if !report.ok {
                let why = report
                    .error
                    .as_ref()
                    .map(|(c, m)| format!("{c}: {m}"))
                    .unwrap_or_else(|| format!("module build failed ({} error(s))", report.errors()));
                return Err(refusal("module_build_failed", format!("module {rel:?}: {why}")));
            }
            let lib = report.library.clone().ok_or_else(|| {
                refusal("module_build_failed", format!("module {rel:?} built without producing a cdylib"))
            })?;
            let name = report
                .package
                .clone()
                .unwrap_or_else(|| rel.rsplit('/').next().unwrap_or(rel).to_owned());
            (name, lib)
        };

        let file_name = lib_path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| refusal("invalid_module_path", format!("invalid module filename: {}", lib_path.display())))?
            .to_owned();
        let dst = modules_out.join(&file_name);
        disk::book()
            .copy(Category::Project, "export", &lib_path, &dst, Need::Essential)
            .map_err(|e| refusal("io", format!("cannot copy module {} to {}: {e}", lib_path.display(), dst.display())))?;

        let bytes = std::fs::read(&dst)
            .map_err(|e| refusal("io", format!("cannot read staged module {}: {e}", dst.display())))?;
        let sum = crc32(&bytes);
        let sha256 = match specula_sys::digest::sha256(&bytes) {
            Ok(raw) => Some(specula_sys::digest::hex(&raw)),
            Err(e) if e.code == "unsupported" => None,
            Err(e) => return Err(refusal("digest_failed", format!("cannot hash module {file_name}: {e}"))),
        };
        staged.push(StagedModule {
            name: mod_name,
            rel_file: format!("modules/{file_name}"),
            bytes: bytes.len() as u64,
            crc32: sum,
            sha256,
            abi_version: crate::logic::ABI_VERSION,
        });
    }
    Ok(staged)
}

fn validate_output_dir(plan: &ProjectPlan, out_dir: &Path) -> Result<(), (i32, Json)> {
    let canon_proj = crate::disk::canonical(&plan.project_dir);
    let canon_out = crate::disk::canonical(out_dir);
    if canon_out == canon_proj || canon_proj.starts_with(&canon_out) {
        return Err(refusal(
            "invalid_out",
            format!(
                "--out {} must not be the project directory itself or an ancestor of it",
                out_dir.display()
            ),
        ));
    }
    if let Some(assets_dir) = &plan.assets_dir {
        let canon_assets = crate::disk::canonical(assets_dir);
        if canon_out.starts_with(&canon_assets) || canon_assets.starts_with(&canon_out) {
            return Err(refusal(
                "invalid_out",
                format!(
                    "--out {} must not overlap the project's assets/ directory",
                    out_dir.display()
                ),
            ));
        }
    }
    Ok(())
}

fn check_output_hygiene(root: &Path) -> Result<(), (i32, Json)> {
    let mut violations = Vec::new();
    walk_hygiene(root, root, &mut violations)?;
    if violations.is_empty() {
        Ok(())
    } else {
        violations.sort();
        let (_, mut err) = refusal(
            "hygiene_failed",
            format!("export output contains {} forbidden file(s)/folder(s)", violations.len()),
        );
        err.set("violations", Json::arr(violations.iter().map(|v| Json::from(v.as_str()))));
        Err((1, err))
    }
}

fn walk_hygiene(root: &Path, dir: &Path, violations: &mut Vec<String>) -> Result<(), (i32, Json)> {
    let rd = std::fs::read_dir(dir)
        .map_err(|e| refusal("io", format!("cannot inspect export dir {}: {e}", dir.display())))?;
    for entry in rd {
        let entry = entry.map_err(|e| refusal("io", format!("cannot read entry in {}: {e}", dir.display())))?;
        let path = entry.path();
        let rel = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        let name = entry.file_name().to_string_lossy().into_owned();
        if name == ".specula-cache" || name == ".specula-trace" {
            violations.push(rel);
            continue;
        }
        let meta = std::fs::symlink_metadata(&path)
            .map_err(|e| refusal("io", format!("cannot stat {}: {e}", path.display())))?;
        if meta.is_dir() {
            walk_hygiene(root, &path, violations)?;
        } else if path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("rs")) {
            violations.push(rel);
        }
    }
    Ok(())
}

fn license_summary_json(audit: &LicenseAudit) -> Json {
    let mut by_spdx: BTreeMap<&str, u64> = BTreeMap::new();
    let mut generated = 0u64;
    let mut authored = 0u64;
    for item in &audit.covered {
        *by_spdx.entry(item.info.spdx.as_str()).or_default() += 1;
        if item.info.generated_by_engine {
            generated += 1;
        } else {
            authored += 1;
        }
    }
    Json::obj([
        ("total_files", Json::from(audit.total_files)),
        ("verified_files", Json::from(audit.covered.len())),
        ("generated_by_engine", Json::from(generated)),
        ("authored", Json::from(authored)),
        ("by_spdx", Json::obj(by_spdx.into_iter().map(|(k, v)| (k, Json::from(v))))),
    ])
}

fn perf_budget_summary_json(project_dir: &Path) -> Json {
    let cfg = PerfConfig::load(None, project_dir).unwrap_or_default();
    Json::obj([
        ("source", cfg.source.as_ref().map_or(Json::from("engine_defaults"), |p| Json::from(p.file_name().and_then(|n| n.to_str()).unwrap_or("perf.toml")))),
        ("integrated", cfg.budgets("integrated").to_json()),
        ("discrete", cfg.budgets("discrete").to_json()),
    ])
}

/// Runs `specula export` on `project_dir` according to `args`. Returns `(exit_code, json_answer)`.
pub fn run(project_dir: &Path, args: &ExportArgs) -> (i32, Json) {
    let plan = match inspect_project(project_dir) {
        Ok(p) => p,
        Err(e) => return e,
    };

    // Hard licence gate FIRST — zero bypass flag, runs before any output folder or pack is created.
    let (manifest, audit) = match verify_project_licenses(&plan) {
        Ok(pair) => pair,
        Err(e) => return e,
    };

    if let Some(steam_dll) = &args.steam_dll {
        if !steam_dll.is_file() {
            return refusal("missing_steam_dll", format!("--steam DLL not found: {}", steam_dll.display()));
        }
    }

    let patch_base = match args.patch_against.as_deref().map(|base| PatchBase::open(&plan, base)).transpose() {
        Ok(base) => base,
        Err(e) => return e,
    };
    let built_pack = match build_pack(&plan, patch_base.as_ref()) {
        Ok(p) => p,
        Err(e) => return e,
    };

    let lic_summary = license_summary_json(&audit);
    let perf_summary = perf_budget_summary_json(&plan.project_dir);
    let mods_policy = plan.game_file.as_ref().map_or_else(ModsPolicy::default, |g| g.mods);
    let mods_json = mods_policy.to_json();

    if args.check {
        let mut out = Json::obj([
            ("ok", Json::from(true)),
            ("dry_run", Json::from(true)),
            ("game", Json::obj([("name", Json::from(plan.name.as_str())), ("kind", Json::from(plan.kind.as_str()))])),
            ("mod_api_version", Json::from(mods_policy.mod_api_version)),
            ("mods", mods_json),
            ("stripped_runtime", Json::from(true)),
            ("steam_optional", Json::from(true)),
            ("steam_enabled", Json::from(patch_base.as_ref().map_or(args.steam, PatchBase::steam_enabled))),
            (
                "pack_preview",
                Json::obj([
                    ("file", Json::from(built_pack.file_name.as_str())),
                    ("bytes", Json::from(built_pack.bytes.len() as u64)),
                    ("entries", Json::from(built_pack.stats.entry_count)),
                    ("raw_bytes", Json::from(built_pack.stats.raw_bytes)),
                    ("delta", Json::from(built_pack.delta.is_some())),
                    ("toc_crc32", Json::from(built_pack.stats.toc_crc32)),
                    ("seal_status", Json::from(built_pack.seal_status)),
                    ("sha256", built_pack.sha256.as_deref().map_or(Json::Null, Json::from)),
                ]),
            ),
            ("license_summary", lic_summary),
            ("perf_budget_summary", perf_summary),
        ]);
        if let Some(d) = built_pack.delta {
            out.set(
                "delta_stats",
                Json::obj([
                    ("added", Json::from(d.added)),
                    ("modified", Json::from(d.modified)),
                    ("deleted", Json::from(d.deleted)),
                    ("unchanged", Json::from(d.unchanged)),
                ]),
            );
        }
        if let Some(base) = &patch_base {
            out.set("carried_from_base", base.carried());
        }
        return (0, out);
    }

    let Some(out_dir) = &args.out else {
        return refusal("usage", "'specula export' needs --out DIR (or --check / --dry-run)");
    };
    if let Err(e) = validate_output_dir(&plan, out_dir) {
        return e;
    }
    if let Err(e) = disk::book().make_dir(Category::Project, out_dir, Need::Essential) {
        return refusal("io", format!("cannot create output folder {}: {e}", out_dir.display()));
    }

    // Write .spak archive.
    let pack_path = out_dir.join(&built_pack.file_name);
    if let Err(e) = disk::book().write(Category::Project, "export", &pack_path, &built_pack.bytes, Need::Essential) {
        return refusal("io", format!("cannot write {}: {e}", pack_path.display()));
    }

    // Write LICENSES.txt attribution notices.
    let notices = render_notices(&manifest, &audit);
    let notices_path = out_dir.join("LICENSES.txt");
    if let Err(e) = disk::book().write(Category::Project, "export", &notices_path, notices.as_bytes(), Need::Essential) {
        return refusal("io", format!("cannot write {}: {e}", notices_path.display()));
    }

    // Full exports stage the stripped runtime executable, verified modules, and optional Steam DLL.
    let mut staged_bin: Option<String> = None;
    let mut staged_modules: Vec<StagedModule> = Vec::new();
    let mut staged_steam_dll: Option<String> = None;
    if patch_base.is_none() {
        staged_bin = match stage_binary(&plan, args, out_dir) {
            Ok(b) => b,
            Err(e) => return e,
        };
        staged_modules = match stage_modules(&plan, args, out_dir) {
            Ok(m) => m,
            Err(e) => return e,
        };
        if let Some(steam_dll) = &args.steam_dll {
            let name = steam_dll
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("steam_api64.dll")
                .to_owned();
            let dst = out_dir.join(&name);
            if let Err(e) = disk::book().copy(Category::Project, "export", steam_dll, &dst, Need::Essential) {
                return refusal("io", format!("cannot copy Steam DLL {} to {}: {e}", steam_dll.display(), dst.display()));
            }
            staged_steam_dll = Some(name);
        }
    }

    let mut pack_entry = Json::obj([
        ("file", Json::from(built_pack.file_name.as_str())),
        ("bytes", Json::from(built_pack.bytes.len() as u64)),
        ("raw_bytes", Json::from(built_pack.stats.raw_bytes)),
        ("entries", Json::from(built_pack.stats.entry_count)),
        ("delta", Json::from(built_pack.delta.is_some())),
        ("toc_crc32", Json::from(built_pack.stats.toc_crc32)),
        ("seal_status", Json::from(built_pack.seal_status)),
        ("sha256", built_pack.sha256.as_deref().map_or(Json::Null, Json::from)),
    ]);
    if let Some(d) = built_pack.delta {
        pack_entry.set("added", Json::from(d.added));
        pack_entry.set("modified", Json::from(d.modified));
        pack_entry.set("deleted", Json::from(d.deleted));
        pack_entry.set("unchanged", Json::from(d.unchanged));
    }

    let modules_json: Vec<Json> = staged_modules
        .iter()
        .map(|m| {
            Json::obj([
                ("name", Json::from(m.name.as_str())),
                ("file", Json::from(m.rel_file.as_str())),
                ("bytes", Json::from(m.bytes)),
                ("crc32", Json::from(m.crc32)),
                ("sha256", m.sha256.as_deref().map_or(Json::Null, Json::from)),
                ("abi_version", Json::from(m.abi_version)),
            ])
        })
        .collect();

    let release_json = match &patch_base {
        Some(base) => base.compose_release(PatchedFields {
            patch_entry: pack_entry,
            mods: mods_json,
            mod_api_version: mods_policy.mod_api_version,
            license_summary: lic_summary,
            perf_budget_summary: perf_summary,
        }),
        None => Json::obj([
            ("format", Json::from(RELEASE_FORMAT)),
            (
                "game",
                Json::obj([
                    ("name", Json::from(plan.name.as_str())),
                    ("kind", Json::from(plan.kind.as_str())),
                    ("executable", staged_bin.as_deref().map_or(Json::Null, Json::from)),
                ]),
            ),
            ("engine_version", Json::from(env!("CARGO_PKG_VERSION"))),
            ("module_abi_version", Json::from(crate::logic::ABI_VERSION)),
            ("mod_api_version", Json::from(mods_policy.mod_api_version)),
            ("mods", mods_json),
            ("stripped_runtime", Json::from(true)),
            ("steam_optional", Json::from(true)),
            ("steam_enabled", Json::from(args.steam)),
            ("steam_dll", staged_steam_dll.as_deref().map_or(Json::Null, Json::from)),
            ("packs", Json::Arr(vec![pack_entry])),
            ("modules", Json::Arr(modules_json)),
            ("license_summary", lic_summary),
            ("perf_budget_summary", perf_summary),
        ]),
    };

    let release_path = out_dir.join("release.json");
    let release_text = format!("{}\n", release_json.to_pretty());
    if let Err(e) = disk::book().write(Category::Project, "export", &release_path, release_text.as_bytes(), Need::Essential) {
        return refusal("io", format!("cannot write {}: {e}", release_path.display()));
    }

    // Hygiene check: refuse if any .specula-cache, .specula-trace, or .rs file ended up in --out.
    if let Err(e) = check_output_hygiene(out_dir) {
        return e;
    }

    let mut answer = Json::obj([
        ("ok", Json::from(true)),
        ("out", Json::from(out_dir.to_string_lossy().as_ref())),
        ("release", release_json),
    ]);
    if let Some(base) = &patch_base {
        answer.set("carried_from_base", base.carried());
    }
    (0, answer)
}

#[cfg(test)]
mod tests {
    use super::*;
    use specula_pack::{ModKind, ModPolicy};
    use std::sync::atomic::{AtomicU64, Ordering};

    static SEQ: AtomicU64 = AtomicU64::new(0);

    pub(super) struct TempDir(pub(super) PathBuf);

    impl TempDir {
        pub(super) fn new(label: &str) -> TempDir {
            let n = SEQ.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!(
                "specula_export_mods_{label}_{}_{}",
                std::process::id(),
                n
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("create temp dir");
            TempDir(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    pub(super) fn base_args(out: Option<PathBuf>, check: bool) -> ExportArgs {
        ExportArgs {
            which: None,
            out,
            patch_against: None,
            steam: false,
            steam_dll: None,
            check,
            hosted_bin: None,
            skip_build: true,
        }
    }

    pub(super) fn write_minimal_licenses(project_dir: &Path) {
        let licenses = r#"{
  "format": "specula.licenses.v1",
  "entries": [
    { "path": "data.json", "spdx": "MIT", "author": "Specula Tests", "source": "unit test", "generated_by_engine": true }
  ]
}"#;
        std::fs::write(project_dir.join("licenses.json"), licenses).unwrap();
        let assets = project_dir.join("assets");
        std::fs::create_dir_all(&assets).unwrap();
        std::fs::write(assets.join("data.json"), r#"{"ok":true}"#).unwrap();
    }

    #[test]
    fn export_propagates_default_disabled_mods_policy_for_hosted_project() {
        let tmp = TempDir::new("hosted_default");
        let proj = tmp.0.join("hosted_game");
        let out = tmp.0.join("out");
        std::fs::create_dir_all(&proj).unwrap();
        write_minimal_licenses(&proj);

        let (code, answer) = run(&proj, &base_args(Some(out.clone()), false));
        assert_eq!(code, 0, "export failed: {answer}");

        let rel = Json::parse(&std::fs::read_to_string(out.join("release.json")).unwrap()).unwrap();
        assert_eq!(rel.get("mod_api_version").and_then(Json::as_u64), Some(1));
        let policy = ModPolicy::from_json(rel.get("mods").expect("release.json must carry mods policy")).unwrap();
        assert_eq!(policy, ModPolicy::default());
        assert!(!policy.permits(ModKind::Data));
    }

    #[test]
    fn export_propagates_game_file_mods_policy_into_release_json_and_check() {
        let tmp = TempDir::new("shell_opt_in");
        let proj = tmp.0.join("shell_game");
        let out = tmp.0.join("out");
        std::fs::create_dir_all(&proj).unwrap();
        write_minimal_licenses(&proj);
        std::fs::write(
            proj.join("game.json"),
            r#"{
  "format": "specula.game.v1",
  "title": "Moddable Test",
  "mods": {
    "enabled": true,
    "allow_code_mods": true,
    "allow_native_code_mods": false,
    "mod_api_version": 1
  }
}"#,
        )
        .unwrap();

        let (check_code, check_ans) = run(&proj, &base_args(None, true));
        assert_eq!(check_code, 0, "check failed: {check_ans}");
        let check_policy = ModPolicy::from_json(check_ans.get("mods").expect("check must carry mods policy")).unwrap();
        assert_eq!(
            check_policy,
            ModPolicy {
                enabled: true,
                allow_code_mods: true,
                allow_native_code_mods: false,
                mod_api_version: 1,
            }
        );

        let (code, answer) = run(&proj, &base_args(Some(out.clone()), false));
        assert_eq!(code, 0, "export failed: {answer}");

        let rel = Json::parse(&std::fs::read_to_string(out.join("release.json")).unwrap()).unwrap();
        assert_eq!(rel.get("mod_api_version").and_then(Json::as_u64), Some(1));
        let policy = ModPolicy::from_json(rel.get("mods").expect("release.json must carry mods policy")).unwrap();
        assert_eq!(policy, check_policy);
        assert!(policy.permits(ModKind::Data));
        assert!(policy.permits(ModKind::Wasm));
        assert!(!policy.permits(ModKind::Native));
    }

    #[test]
    fn export_propagates_disabled_policy_when_omitted_and_refuses_misconfigured_game_file() {
        let tmp = TempDir::new("shell_omitted_and_bad");
        let proj = tmp.0.join("omitted");
        let out = tmp.0.join("out");
        std::fs::create_dir_all(&proj).unwrap();
        write_minimal_licenses(&proj);
        std::fs::write(proj.join("game.json"), r#"{"format": "specula.game.v1", "title": "Default"}"#).unwrap();

        let (code, answer) = run(&proj, &base_args(Some(out.clone()), false));
        assert_eq!(code, 0, "export failed: {answer}");
        let rel = Json::parse(&std::fs::read_to_string(out.join("release.json")).unwrap()).unwrap();
        let policy = ModPolicy::from_json(rel.get("mods").unwrap()).unwrap();
        assert_eq!(policy, ModPolicy::default());

        // Misconfigured mods policy in game.json is refused cleanly at export time.
        let bad_proj = tmp.0.join("bad");
        std::fs::create_dir_all(&bad_proj).unwrap();
        write_minimal_licenses(&bad_proj);
        std::fs::write(
            bad_proj.join("game.json"),
            r#"{"format": "specula.game.v1", "mods": {"enabled": true, "allow_code_mods": false, "allow_native_code_mods": true}}"#,
        )
        .unwrap();
        let (bad_code, bad_ans) = run(&bad_proj, &base_args(None, true));
        assert_eq!(bad_code, 1);
        assert_eq!(bad_ans.get("error").and_then(Json::as_str), Some("invalid_game_file"));

        // Custom mod_api_version in game.json propagates to top-level release.json and --check.
        let v2_proj = tmp.0.join("v2");
        let v2_out = tmp.0.join("v2_out");
        std::fs::create_dir_all(&v2_proj).unwrap();
        write_minimal_licenses(&v2_proj);
        std::fs::write(
            v2_proj.join("game.json"),
            r#"{"format": "specula.game.v1", "title": "V2", "mods": {"enabled": true, "mod_api_version": 2}}"#,
        )
        .unwrap();
        let (chk_code, chk_ans) = run(&v2_proj, &base_args(None, true));
        assert_eq!(chk_code, 0, "v2 check failed: {chk_ans}");
        assert_eq!(chk_ans.get("mod_api_version").and_then(Json::as_u64), Some(2));
        let (exp_code, exp_ans) = run(&v2_proj, &base_args(Some(v2_out.clone()), false));
        assert_eq!(exp_code, 0, "v2 export failed: {exp_ans}");
        let v2_rel = Json::parse(&std::fs::read_to_string(v2_out.join("release.json")).unwrap()).unwrap();
        assert_eq!(v2_rel.get("mod_api_version").and_then(Json::as_u64), Some(2));
    }
}
