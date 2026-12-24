//! Caller-thread MCP tools operating directly on [`specula_asset_ir::AssetIR`]:
//! - `asset_audit`: bounded multi-category audit (`universal` | `printable` | `starfield_ce2`, JSON or Markdown)
//! - `asset_sight`: pure-CPU `specula-sight` diagnostic render + metrics under captures
//! - `asset_export_ir`: verified format conversion with round-trip gate into `assets/models/exports/`
//!
//! All three run strictly on the calling agent's protocol thread (`CallerThread::Asset`), never on
//! the engine thread. Every argument is bounded in schema and code, every answer has a byte
//! ceiling, every read/write is confined inside the project's assets/exports/captures roots with
//! symlink/reparse rejection, all direct writes go through `crate::disk::book()`, and no host
//! filesystem paths are returned.

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use specula_asset_ir::{
    validate_sidecar_path, AssetIR, AssetManifest, AuditEngine, AuditProfile, CodecLimits,
    CodecWarning, ExportOptions, ImportOptions, RoundTripDiff,
};
use specula_core::{checksum, Json};
use specula_protocol::{SessionInfo, ToolDef, ToolOutput};
use specula_sight::{build_default_codec_registry, run_pass, PassKind};

use crate::asset_cli::{project_ir_for_capabilities, read_bounded, resolve_profile, tolerance_for_format};
use crate::blobs::MAX_BLOB_BYTES;
use crate::disk::{self, Category, Need};
use crate::tools::{argument_error, bool_arg, check_keys, int_arg, string_arg, Tools};

/// Maximum length of any relative path argument (`path`, `target`, `source`, `out`).
pub const MAX_PATH_CHARS: usize = 256;
/// Minimum and maximum square render resolution accepted by `asset_sight`.
pub const MIN_SIGHT_SIZE: u64 = 64;
pub const MAX_SIGHT_SIZE: u64 = 1024;
pub const DEFAULT_SIGHT_SIZE: u32 = 512;
/// Answer size ceilings (AGENTS Rule 15).
pub const MAX_FINDINGS_LISTED: usize = 64;
pub const MAX_WARNINGS_LISTED: usize = 16;
pub const MAX_AUDIT_JSON_BYTES: usize = 32 * 1024;
pub const MAX_AUDIT_MD_BYTES: usize = 16 * 1024;
pub const MAX_METRICS_BYTES: usize = 24 * 1024;
/// Canonical project exports folder (`project::kind_for` excludes it from recipes).
pub const EXPORTS_PREFIX: &str = "assets/models/exports";
/// Subfolder under the captures root for `asset_sight` outputs.
pub const SIGHT_CAPTURE_SUBDIR: &str = "asset_sight";
/// Maximum size of a procedural `.json` recipe or style file loaded by `asset_sight`.
pub const MAX_RECIPE_BYTES: u64 = 1 << 20;
/// Maximum number of transitive sibling `"include"` recipes resolved for a `.json` recipe in `asset_sight`.
const MAX_RECIPE_INCLUDES: usize = 32;
/// Supported diagnostic passes for `asset_sight` (all 18 [`PassKind`] variants).
const SIGHT_PASSES: [&str; 18] = [
    "turnaround",
    "region_id",
    "pose_strain",
    "silhouette_diff",
    "xray_clearance",
    "symmetry_diff",
    "topo_texel",
    "socket_sweep",
    "distance_strip",
    "diagnostic_board",
    "curvature_zebra",
    "loop_overlay",
    "retopo_diff",
    "seam_audit",
    "lod_diff",
    "contour_mode",
    "surface_continuity",
    "taper_profile",
];
/// Supported export formats for `asset_export_ir`.
const EXPORT_FORMATS: [&str; 6] = ["glb", "gltf", "obj", "stl_bin", "stl_ascii", "usda"];

fn err_out(code: &'static str, message: impl Into<String>) -> ToolOutput {
    ToolOutput::error(Json::obj([("error", Json::from(code)), ("message", Json::from(message.into()))]).to_string())
}

fn json_err(code: &'static str, message: impl Into<String>) -> ToolOutput {
    err_out(code, message)
}

/// Dispatches `asset_audit`, `asset_sight`, and `asset_export_ir` on the caller thread.
pub fn call(tools: &Tools, session: &SessionInfo, name: &str, args: &Json) -> ToolOutput {
    let result = match name {
        "asset_audit" => run_audit(tools, args),
        "asset_sight" => run_sight(tools, session, args),
        "asset_export_ir" => run_export_ir(tools, session, args),
        other => Err(format!("unknown asset tool '{other}'")),
    };
    result.unwrap_or_else(|m| ToolOutput::error(argument_error(&m).to_string()))
}

fn assets_root(tools: &Tools) -> PathBuf {
    tools.procgen.assets.clone()
}

fn captures_root(tools: &Tools) -> PathBuf {
    tools
        .captures_run_dir_or_default()
        .unwrap_or_else(|| tools.procgen.captures.clone())
}

/// Returns `true` if `seg` is a Windows reserved DOS device name (with or without extension)
/// or ends with a trailing `.` or space (silently stripped by Win32 path normalization).
fn is_windows_reserved_or_trailing(seg: &str) -> bool {
    if seg.ends_with('.') || seg.ends_with(' ') {
        return true;
    }
    let stem = seg.split('.').next().unwrap_or(seg);
    let lower = stem.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "con" | "prn" | "aux" | "nul"
            | "com1" | "com2" | "com3" | "com4" | "com5" | "com6" | "com7" | "com8" | "com9"
            | "lpt1" | "lpt2" | "lpt3" | "lpt4" | "lpt5" | "lpt6" | "lpt7" | "lpt8" | "lpt9"
    )
}

/// Lexically validates a relative `/`-separated path before any filesystem lookup.
fn validate_rel_path(raw: &str, field: &str) -> Result<String, ToolOutput> {
    if raw.is_empty() || raw.chars().count() > MAX_PATH_CHARS {
        return Err(json_err(
            "invalid_argument",
            format!("'{field}' must be a non-empty relative path (at most {MAX_PATH_CHARS} chars)"),
        ));
    }
    if raw.contains('\0')
        || raw.contains('\\')
        || raw.contains(':')
        || raw.starts_with('/')
        || raw.ends_with('/')
        || raw.contains("//")
    {
        return Err(json_err(
            "path_not_allowed",
            format!("'{field}' must be a safe '/'-separated relative path without absolute, drive, UNC, or backslash syntax"),
        ));
    }
    let p = Path::new(raw);
    if p.is_absolute()
        || p.has_root()
        || !p.components().all(|c| matches!(c, Component::Normal(_)))
        || raw.split('/').any(|seg| seg.is_empty() || seg == "." || seg == "..")
    {
        return Err(json_err(
            "path_not_allowed",
            format!("'{field}' must stay inside the root with no '..' or '.' segments"),
        ));
    }
    if raw.split('/').any(is_windows_reserved_or_trailing) {
        return Err(json_err(
            "path_not_allowed",
            format!("'{field}' contains a Windows reserved device name or trailing '.'/' ' segment"),
        ));
    }
    Ok(raw.to_owned())
}

/// Resolves a relative asset input path inside `root` (also allowing a leading `assets/` prefix
/// when `root` itself is the project's `assets/` folder), rejecting symlinks/reparse points and
/// escapes without leaking host paths.
fn resolve_input_asset(root: &Path, raw: &str, field: &str, allow_json: bool) -> Result<(PathBuf, PathBuf, String), ToolOutput> {
    let rel_clean = validate_rel_path(raw, field)?;
    let ext = Path::new(&rel_clean)
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    let allowed = matches!(ext.as_str(), "glb" | "gltf" | "obj" | "stl" | "usda") || (allow_json && ext == "json");
    if !allowed {
        let expected = if allow_json {
            ".glb, .gltf, .obj, .stl, .usda, or .json"
        } else {
            ".glb, .gltf, .obj, .stl, or .usda"
        };
        return Err(json_err(
            "unsupported_format",
            format!("'{field}' extension '.{ext}' is unsupported (expected {expected})"),
        ));
    }
    let canon_root = root
        .canonicalize()
        .map_err(|_| json_err("root_unavailable", format!("assets root is unavailable for '{field}'")))?;

    let mut candidates = vec![rel_clean.clone()];
    if let Some(stripped) = rel_clean.strip_prefix("assets/") {
        if !stripped.is_empty() {
            candidates.push(stripped.to_owned());
        }
    }
    for cand in candidates {
        let rel_path = Path::new(&cand);
        if !crate::safe_path::no_links_below(&canon_root, rel_path) {
            return Err(json_err(
                "path_not_allowed",
                format!("'{field}' traverses a link or reparse point"),
            ));
        }
        let full = canon_root.join(rel_path);
        let Ok(meta) = std::fs::symlink_metadata(&full) else { continue };
        if !meta.is_file() {
            continue;
        }
        let real = full
            .canonicalize()
            .map_err(|_| json_err("path_not_allowed", format!("'{field}' could not be resolved safely")))?;
        if !real.starts_with(&canon_root) {
            return Err(json_err("path_not_allowed", format!("'{field}' escapes the assets root")));
        }
        return Ok((canon_root, real, cand));
    }
    Err(json_err(
        "not_found",
        format!("'{field}' '{}' was not found inside the assets root", crate::bounds::echo(&rel_clean)),
    ))
}

/// Loads an asset from `real` while confining every `.obj`/`.gltf` sidecar read strictly inside
/// `canon_root` (no links, no escapes, bounded reads, zero host-path errors).
fn load_asset_ir_confined(canon_root: &Path, real: &Path, display_rel: &str) -> Result<(AssetIR, Vec<CodecWarning>), String> {
    let limits = CodecLimits::default();
    let ext = real
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    let format_id = match ext.as_str() {
        "glb" => "glb",
        "gltf" => "gltf",
        "obj" => "obj",
        "stl" => "stl",
        "usda" => "usda",
        other => return Err(format!("{display_rel}: unsupported extension '.{other}'")),
    };
    let primary = read_bounded(real, limits.max_input_bytes)
        .map_err(|_| format!("{display_rel}: failed reading asset within {} bytes", limits.max_input_bytes))?;
    let sidecars = collect_sidecars_confined(canon_root, real, format_id, &primary, &limits, display_rel)?;
    let registry = build_default_codec_registry().map_err(|e| e.to_string())?;
    let outcome = registry
        .import_checked(format_id, &primary, &sidecars, &ImportOptions::default())
        .map_err(|e| format!("{display_rel}: {e}"))?;
    let mut asset = outcome.asset;
    if asset.id.is_empty() || asset.id == "asset" || asset.id == "gltf_asset" {
        if let Some(stem) = Path::new(display_rel).file_stem().and_then(|s| s.to_str()) {
            asset.id = stem.to_owned();
        }
    }
    Ok((asset, outcome.warnings))
}

fn collect_sidecars_confined(
    canon_root: &Path,
    real: &Path,
    format_id: &str,
    primary: &[u8],
    limits: &CodecLimits,
    display_rel: &str,
) -> Result<BTreeMap<String, Vec<u8>>, String> {
    let mut map = BTreeMap::new();
    let Some(parent) = real.parent() else { return Ok(map) };
    let mut refs: Vec<String> = Vec::new();
    if format_id == "obj" {
        if let Ok(text) = std::str::from_utf8(primary) {
            for line in text.lines() {
                if let Some(rest) = line.trim().strip_prefix("mtllib ") {
                    let name = rest.trim();
                    if !name.is_empty() {
                        refs.push(name.replace('\\', "/"));
                    }
                }
            }
        }
    } else if format_id == "gltf" {
        if let Ok(text) = std::str::from_utf8(primary) {
            if let Ok(doc) = Json::parse(text) {
                for key in ["buffers", "images"] {
                    if let Some(arr) = doc.get(key).and_then(Json::as_array) {
                        for item in arr {
                            if let Some(uri) = item.get("uri").and_then(Json::as_str) {
                                if !uri.starts_with("data:") {
                                    refs.push(uri.replace('\\', "/"));
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    for rel in refs.into_iter().take(limits.max_sidecars) {
        if validate_sidecar_path(&rel).is_err() || validate_rel_path(&rel, "sidecar").is_err() {
            continue;
        }
        let candidate = parent.join(&rel);
        let Ok(rel_from_root) = candidate.strip_prefix(canon_root) else { continue };
        if !crate::safe_path::no_links_below(canon_root, rel_from_root) {
            continue;
        }
        let Ok(sc_real) = candidate.canonicalize() else { continue };
        if !sc_real.starts_with(canon_root) {
            continue;
        }
        let Ok(meta) = std::fs::symlink_metadata(&sc_real) else { continue };
        if !meta.is_file() {
            continue;
        }
        let bytes = read_bounded(&sc_real, limits.max_input_bytes)
            .map_err(|_| format!("{display_rel}: failed reading sidecar '{rel}'"))?;
        map.insert(rel, bytes);
    }
    Ok(map)
}

/// Validates an output path for `asset_export_ir`, confining it strictly under `assets/models/exports/`.
fn resolve_export_output(raw: &str, format: &str) -> Result<(String, String), ToolOutput> {
    let clean = validate_rel_path(raw, "out")?;
    let sub = clean
        .strip_prefix("assets/models/exports/")
        .or_else(|| clean.strip_prefix("models/exports/"))
        .or_else(|| clean.strip_prefix("exports/"))
        .ok_or_else(|| {
            json_err(
                "path_not_allowed",
                format!("'out' must be inside '{EXPORTS_PREFIX}/' (e.g. '{EXPORTS_PREFIX}/item.usda')"),
            )
        })?;
    if sub.is_empty() {
        return Err(json_err("invalid_argument", "'out' must name a file inside exports/"));
    }
    let project_path = format!("{EXPORTS_PREFIX}/{sub}");
    crate::project::check_path(&project_path)
        .map_err(|e| json_err("invalid_argument", e.message))?;
    let expected_ext = match format {
        "glb" => "glb",
        "gltf" => "gltf",
        "obj" => "obj",
        "stl_bin" | "stl_ascii" => "stl",
        "usda" => "usda",
        _ => return Err(json_err("unsupported_format", format!("unsupported export format '{format}'"))),
    };
    let actual_ext = Path::new(&project_path)
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    if actual_ext != expected_ext {
        return Err(json_err(
            "invalid_argument",
            format!("'out' extension '.{actual_ext}' does not match format '{format}' (expected '.{expected_ext}')"),
        ));
    }
    let rel_under_assets = format!("models/exports/{sub}");
    Ok((project_path, rel_under_assets))
}

fn sanitize_stem(raw: &str) -> String {
    let stem = Path::new(raw).file_stem().and_then(|s| s.to_str()).unwrap_or("asset");
    let clean: String = stem
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '_' | '-') { c } else { '_' })
        .take(48)
        .collect();
    if clean.is_empty() { "asset".to_owned() } else { clean }
}

fn truncate_utf8(s: &str, max_bytes: usize) -> (String, bool) {
    if s.len() <= max_bytes {
        return (s.to_owned(), false);
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    (s[..end].to_owned(), true)
}

fn cap_audit_json(mut json: Json, warnings: &[CodecWarning]) -> Json {
    if let Some(arr) = json.get("findings").and_then(Json::as_array).map(<[Json]>::to_vec) {
        if arr.len() > MAX_FINDINGS_LISTED {
            json.set("findings_total", Json::from(arr.len()));
            json.set("findings_truncated", Json::Bool(true));
            json.set("findings", Json::arr(arr.into_iter().take(MAX_FINDINGS_LISTED)));
        }
    }
    if !warnings.is_empty() {
        let shown = warnings.len().min(MAX_WARNINGS_LISTED);
        json.set("import_warnings", Json::arr(warnings.iter().take(shown).map(CodecWarning::to_json)));
        if warnings.len() > shown {
            json.set("import_warnings_total", Json::from(warnings.len()));
            json.set("import_warnings_truncated", Json::Bool(true));
        }
    }
    if json.to_string().len() > MAX_AUDIT_JSON_BYTES {
        let mut slim = Json::obj([
            ("schema", json.get("schema").cloned().unwrap_or(Json::Null)),
            ("asset_id", json.get("asset_id").cloned().unwrap_or(Json::Null)),
            ("profile", json.get("profile").cloned().unwrap_or(Json::Null)),
            ("passed", json.get("passed").cloned().unwrap_or(Json::Null)),
            ("truncated", Json::Bool(true)),
        ]);
        if let Some(summary) = json.get("summary") {
            slim.set("summary", summary.clone());
        }
        return slim;
    }
    json
}

/// Collects `"include"` string references inside a parsed recipe JSON tree.
fn collect_recipe_include_names(node: &Json, out: &mut Vec<String>) {
    match node {
        Json::Obj(pairs) => {
            for (k, v) in pairs {
                if k == "include" {
                    if let Some(name) = v.as_str() {
                        if !name.is_empty() && out.len() < MAX_RECIPE_INCLUDES {
                            out.push(name.to_owned());
                        }
                    }
                } else {
                    collect_recipe_include_names(v, out);
                }
            }
        }
        Json::Arr(items) => {
            for item in items {
                collect_recipe_include_names(item, out);
            }
        }
        _ => {}
    }
}

/// Resolves the [`specula_model::Style`] for a `.json` recipe inside `canon_root`, reading
/// `--style` or walking ancestors for `style.json` via [`read_bounded`] (falling back to
/// [`crate::models::MINIMAL_STYLE_HINT`] if no `style.json` exists).
fn load_recipe_style_confined(tools: &Tools, canon_root: &Path, real: &Path) -> Result<specula_model::Style, String> {
    if let Some(style_path) = tools.procgen.style.as_deref() {
        let bytes = read_bounded(style_path, MAX_RECIPE_BYTES)
            .map_err(|_| "configured style file could not be read within size limit".to_owned())?;
        let text = String::from_utf8(bytes).map_err(|_| "configured style file is not valid UTF-8".to_owned())?;
        return specula_model::Style::parse(&text).map_err(|e| format!("style parse failed: {e}"));
    }
    let mut cur = real.parent();
    while let Some(dir) = cur {
        if !dir.starts_with(canon_root) {
            break;
        }
        let cand = dir.join(crate::models::STYLE_FILE);
        if let Ok(rel) = cand.strip_prefix(canon_root) {
            if crate::safe_path::no_links_below(canon_root, rel) {
                if let Ok(bytes) = read_bounded(&cand, MAX_RECIPE_BYTES) {
                    let text = String::from_utf8(bytes)
                        .map_err(|_| format!("{} is not valid UTF-8", crate::models::STYLE_FILE))?;
                    return specula_model::Style::parse(&text)
                        .map_err(|e| format!("{} parse failed: {e}", crate::models::STYLE_FILE));
                }
            }
        }
        if dir == canon_root {
            break;
        }
        cur = dir.parent();
    }
    specula_model::Style::parse(crate::models::MINIMAL_STYLE_HINT)
        .map_err(|e| format!("fallback style parse failed: {e}"))
}

/// Builds a confined `.json` procedural recipe via `specula_model::build` and converts it to
/// [`AssetIR`] for `asset_sight` (reusing `read_bounded` with zero extra filesystem syscalls).
fn load_recipe_ir_confined(
    tools: &Tools,
    canon_root: &Path,
    real: &Path,
    display_rel: &str,
) -> Result<(AssetIR, Vec<CodecWarning>), String> {
    let bytes = read_bounded(real, MAX_RECIPE_BYTES)
        .map_err(|_| format!("{display_rel}: failed reading recipe within {MAX_RECIPE_BYTES} bytes"))?;
    let recipe_text = String::from_utf8(bytes)
        .map_err(|_| format!("{display_rel}: recipe file is not valid UTF-8"))?;
    let style = load_recipe_style_confined(tools, canon_root, real)?;

    // Resolve any sibling `"include"` references in the recipe's own folder (bounded & confined).
    let mut library: BTreeMap<String, String> = BTreeMap::new();
    if let Some(parent) = real.parent() {
        let mut queue = Vec::new();
        if let Ok(doc) = Json::parse(&recipe_text) {
            collect_recipe_include_names(&doc, &mut queue);
        }
        let mut idx = 0;
        while idx < queue.len() && library.len() < MAX_RECIPE_INCLUDES {
            let inc = queue[idx].clone();
            idx += 1;
            if library.contains_key(&inc)
                || inc.contains('/')
                || inc.contains('\\')
                || validate_rel_path(&format!("{inc}.json"), "include").is_err()
            {
                continue;
            }
            let cand = parent.join(format!("{inc}.json"));
            let Ok(rel) = cand.strip_prefix(canon_root) else { continue };
            if !crate::safe_path::no_links_below(canon_root, rel) {
                continue;
            }
            let Ok(inc_bytes) = read_bounded(&cand, MAX_RECIPE_BYTES) else { continue };
            let Ok(inc_text) = String::from_utf8(inc_bytes) else { continue };
            if let Ok(inc_doc) = Json::parse(&inc_text) {
                collect_recipe_include_names(&inc_doc, &mut queue);
            }
            library.insert(inc, inc_text);
        }
    }

    let mut params = specula_model::BuildParams::new(&style);
    if !library.is_empty() {
        params.library = Some(&library);
    }
    let model = specula_model::build(&recipe_text, &params)
        .map_err(|e| format!("{display_rel}: recipe build failed: {e}"))?;
    let mut asset = AssetIR::from_specula_model(&model, None)
        .map_err(|e| format!("{display_rel}: AssetIR conversion failed: {e}"))?;
    if asset.id.is_empty() || asset.id == "asset" {
        if let Some(stem) = Path::new(display_rel).file_stem().and_then(|s| s.to_str()) {
            asset.id = stem.to_owned();
        }
    }
    Ok((asset, Vec::new()))
}

/// Loads either an interchange asset or a `.json` procedural recipe for `asset_sight`.
fn load_sight_asset_confined(
    tools: &Tools,
    canon_root: &Path,
    real: &Path,
    display_rel: &str,
) -> Result<(AssetIR, Vec<CodecWarning>), String> {
    let ext = real
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    if ext == "json" {
        return load_recipe_ir_confined(tools, canon_root, real, display_rel);
    }
    load_asset_ir_confined(canon_root, real, display_rel)
}

fn run_audit(tools: &Tools, args: &Json) -> Result<ToolOutput, String> {
    check_keys(args, "asset_audit", &[&["path", "profile", "format"]])?;
    let raw_path = string_arg(args, "path")?.ok_or("'path' is required (relative asset path inside assets root)")?;
    let profile_name = string_arg(args, "profile")?.unwrap_or("universal");
    let format = string_arg(args, "format")?.unwrap_or("json");
    if !matches!(format, "json" | "markdown") {
        return Err(format!("'format' must be 'json' or 'markdown' (got '{format}')"));
    }
    let profile: AuditProfile = resolve_profile(profile_name)?;
    let (canon_root, real, display_rel) = match resolve_input_asset(&assets_root(tools), raw_path, "path", false) {
        Ok(v) => v,
        Err(out) => return Ok(out),
    };
    let (asset, warnings) = match load_asset_ir_confined(&canon_root, &real, &display_rel) {
        Ok(v) => v,
        Err(why) => return Ok(json_err("load_failed", why)),
    };
    let report = AuditEngine::audit(&asset, &profile);
    if format == "markdown" {
        let (mut md, cut) = truncate_utf8(&report.to_markdown(), MAX_AUDIT_MD_BYTES);
        if cut {
            md.push_str("\n... (truncated)\n");
        }
        return Ok(ToolOutput::text(
            Json::obj([
                ("passed", Json::Bool(report.passed)),
                ("profile", Json::from(profile.name.as_str())),
                ("markdown", Json::from(md)),
                ("truncated", Json::Bool(cut)),
            ])
            .to_string(),
        ));
    }
    Ok(ToolOutput::text(cap_audit_json(report.to_json(), &warnings).to_string()))
}

fn run_sight(tools: &Tools, session: &SessionInfo, args: &Json) -> Result<ToolOutput, String> {
    check_keys(args, "asset_sight", &[&["path", "pass", "size", "target"]])?;
    let raw_path = string_arg(args, "path")?.ok_or("'path' is required (relative asset path inside assets root)")?;
    let pass_name = string_arg(args, "pass")?.unwrap_or("turnaround");
    let Some(kind) = PassKind::parse(pass_name) else {
        return Err(format!("'pass' must be one of: {}", SIGHT_PASSES.join(", ")));
    };
    let size = int_arg(args, "size", MIN_SIGHT_SIZE, MAX_SIGHT_SIZE)?.unwrap_or(u64::from(DEFAULT_SIGHT_SIZE)) as u32;
    let raw_target = string_arg(args, "target")?;

    let root = assets_root(tools);
    let (canon_root, real, display_rel) = match resolve_input_asset(&root, raw_path, "path", true) {
        Ok(v) => v,
        Err(out) => return Ok(out),
    };
    let (asset, _) = match load_sight_asset_confined(tools, &canon_root, &real, &display_rel) {
        Ok(v) => v,
        Err(why) => return Ok(json_err("load_failed", why)),
    };
    let target_asset = match raw_target {
        Some(t) => {
            let (t_root, t_real, t_rel) = match resolve_input_asset(&root, t, "target", true) {
                Ok(v) => v,
                Err(out) => return Ok(out),
            };
            match load_sight_asset_confined(tools, &t_root, &t_real, &t_rel) {
                Ok((a, _)) => Some(a),
                Err(why) => return Ok(json_err("target_load_failed", why)),
            }
        }
        None => None,
    };

    let output = run_pass(kind, &asset, size, target_asset.as_ref(), None);
    let crc = checksum::crc32(&output.png_bytes);
    let stem = sanitize_stem(&display_rel);
    let png_name = format!("{stem}_{}_{crc:08x}.png", output.pass);
    let json_name = format!("{stem}_{}_{crc:08x}.json", output.pass);
    let rel_png = format!("{SIGHT_CAPTURE_SUBDIR}/{png_name}");
    let rel_json = format!("{SIGHT_CAPTURE_SUBDIR}/{json_name}");

    let out_dir = captures_root(tools).join(SIGHT_CAPTURE_SUBDIR);
    if let Err(e) = disk::book().make_dir(Category::Captures, &out_dir, Need::Agent) {
        return Ok(json_err("mkdir_failed", format!("could not prepare captures folder: {}", e.code)));
    }
    let png_path = out_dir.join(&png_name);
    let json_path = out_dir.join(&json_name);
    let metrics_text = output.metrics.to_pretty();
    let total_disk_bytes = (output.png_bytes.len() as u64).saturating_add(metrics_text.len() as u64);
    if let Err(err_out) = tools.charge_disk_bytes(session, total_disk_bytes) {
        return Ok(err_out);
    }
    if let Err(e) = disk::book().write(Category::Captures, "asset_sight_png", &png_path, &output.png_bytes, Need::Agent) {
        return Ok(json_err("write_failed", format!("could not write PNG capture: {}", e.code)));
    }
    if let Err(e) = disk::book().write(Category::Captures, "asset_sight_metrics", &json_path, metrics_text.as_bytes(), Need::Agent) {
        return Ok(json_err("write_failed", format!("could not write metrics JSON: {}", e.code)));
    }

    let metrics_inline = if output.metrics.to_string().len() <= MAX_METRICS_BYTES {
        output.metrics
    } else {
        Json::obj([("truncated", Json::Bool(true)), ("pass", Json::from(output.pass.as_str()))])
    };
    let mut reply = Json::obj([
        ("ok", Json::Bool(true)),
        ("pass", Json::from(output.pass.as_str())),
        ("width", Json::from(output.width)),
        ("height", Json::from(output.height)),
        ("png", Json::from(rel_png.as_str())),
        ("png_bytes", Json::from(output.png_bytes.len())),
        ("metrics_json", Json::from(rel_json.as_str())),
        ("metrics", metrics_inline),
    ]);
    if session.auth.remote {
        let owner = crate::tools::artifact_owner_key(session);
        let mut reg_bytes = 0u64;
        let png_len = output.png_bytes.len() as u64;
        if let Ok(h) = tools.artifacts().put_for(&owner, "image/png", format!("asset_sight.{}", output.pass), output.png_bytes) {
            reg_bytes = reg_bytes.saturating_add(png_len);
            reply.set("artifact_handle", Json::from(h));
        }
        let metrics_bytes = metrics_text.into_bytes();
        let metrics_len = metrics_bytes.len() as u64;
        if let Ok(h) = tools.artifacts().put_for(&owner, "application/json", format!("asset_sight.{}.metrics", output.pass), metrics_bytes) {
            reg_bytes = reg_bytes.saturating_add(metrics_len);
            reply.set("metrics_artifact_handle", Json::from(h));
        }
        tools.record_disk_bytes(session, reg_bytes);
    }
    Ok(ToolOutput::text(reply.to_string()))
}

/// Attempts to commit an export batch through `ProjectCall::CommitFiles` on concurrent changes.
const EXPORT_COMMIT_ATTEMPTS: usize = 4;

fn rollback_detached_writes(canon_root: &Path, written: &[(PathBuf, Option<Vec<u8>>)]) {
    for (dst, prev) in written.iter().rev() {
        match prev {
            Some(bytes) => {
                let _ = disk::book().write_synced(Category::Project, "asset_export_ir_rollback", dst, bytes, Need::Essential);
            }
            None => {
                let _ = disk::remove_file_inside(canon_root, dst);
            }
        }
    }
}

/// Renames generated `.bin` (glTF) and `.mtl` (OBJ) sidecars to match `out_stem` and updates
/// primary-file references (`buffers[i].uri` / `mtllib <name>`) in place so multiple exported
/// variants from the same source asset never collide on `<asset.id>.bin` or `<asset.id>.mtl`.
fn remap_export_sidecars(
    format: &str,
    out_stem: &str,
    artifact: &mut specula_asset_ir::ExportArtifact,
) -> Result<(), String> {
    if out_stem.is_empty() || artifact.sidecars.is_empty() {
        return Ok(());
    }
    match format {
        "gltf" => {
            let old_bin = artifact
                .sidecars
                .keys()
                .find(|k| k.to_ascii_lowercase().ends_with(".bin"))
                .cloned();
            let Some(old_name) = old_bin else { return Ok(()) };
            let new_name = format!("{out_stem}.bin");
            if old_name == new_name {
                return Ok(());
            }
            let text = std::str::from_utf8(&artifact.primary_bytes)
                .map_err(|e| format!("exported glTF is not UTF-8: {e}"))?;
            let mut doc = Json::parse(text)
                .map_err(|e| format!("exported glTF JSON failed to parse: {e}"))?;
            if let Json::Obj(ref mut root_pairs) = doc {
                if let Some((_, Json::Arr(ref mut buffers))) = root_pairs.iter_mut().find(|(k, _)| k == "buffers") {
                    for buf in buffers.iter_mut() {
                        if buf.get("uri").and_then(Json::as_str) == Some(old_name.as_str()) {
                            buf.set("uri", Json::from(new_name.as_str()));
                        }
                    }
                }
            }
            artifact.primary_bytes = doc.to_pretty().into_bytes();
            if let Some(bytes) = artifact.sidecars.remove(&old_name) {
                artifact.sidecars.insert(new_name, bytes);
            }
        }
        "obj" => {
            let old_mtl = artifact
                .sidecars
                .keys()
                .find(|k| k.to_ascii_lowercase().ends_with(".mtl"))
                .cloned();
            let Some(old_name) = old_mtl else { return Ok(()) };
            let new_name = format!("{out_stem}.mtl");
            if old_name == new_name {
                return Ok(());
            }
            let text = std::str::from_utf8(&artifact.primary_bytes)
                .map_err(|e| format!("exported OBJ is not UTF-8: {e}"))?;
            let needle = format!("mtllib {old_name}");
            let replacement = format!("mtllib {new_name}");
            let mut updated = String::with_capacity(text.len() + new_name.len());
            for line in text.split_inclusive('\n') {
                let trimmed = line.trim_end_matches(['\r', '\n']);
                if trimmed == needle {
                    updated.push_str(&replacement);
                    updated.push_str(&line[trimmed.len()..]);
                } else {
                    updated.push_str(line);
                }
            }
            artifact.primary_bytes = updated.into_bytes();
            if let Some(bytes) = artifact.sidecars.remove(&old_name) {
                artifact.sidecars.insert(new_name, bytes);
            }
        }
        _ => {}
    }
    Ok(())
}

fn run_export_ir(tools: &Tools, session: &SessionInfo, args: &Json) -> Result<ToolOutput, String> {
    check_keys(args, "asset_export_ir", &[&["source", "format", "out", "emit_manifest"]])?;
    let raw_source = string_arg(args, "source")?.ok_or("'source' is required (relative asset path inside assets root)")?;
    let format = string_arg(args, "format")?.ok_or("'format' is required (glb, gltf, obj, stl_bin, stl_ascii, or usda)")?.to_ascii_lowercase();
    if !EXPORT_FORMATS.contains(&format.as_str()) {
        return Err(format!("'format' must be one of: {}", EXPORT_FORMATS.join(", ")));
    }
    let raw_out = string_arg(args, "out")?.ok_or("'out' is required (relative output path inside exports/)")?;
    let emit_manifest = bool_arg(args, "emit_manifest")?.unwrap_or(false);

    let (project_out, rel_out_under_assets) = match resolve_export_output(raw_out, &format) {
        Ok(v) => v,
        Err(out) => return Ok(out),
    };
    let root = assets_root(tools);
    let (canon_root, src_real, src_rel) = match resolve_input_asset(&root, raw_source, "source", false) {
        Ok(v) => v,
        Err(out) => return Ok(out),
    };
    let (asset, _) = match load_asset_ir_confined(&canon_root, &src_real, &src_rel) {
        Ok(v) => v,
        Err(why) => return Ok(json_err("load_failed", why)),
    };

    let (export_codec_id, import_codec_id) = match format.as_str() {
        "glb" => ("glb", "glb"),
        "gltf" => ("gltf", "gltf"),
        "obj" => ("obj", "obj"),
        "stl_bin" => ("stl", "stl"),
        "stl_ascii" => ("stl_ascii", "stl"),
        "usda" => ("usda", "usda"),
        other => return Err(format!("unsupported export format '{other}'")),
    };
    let registry = match build_default_codec_registry() {
        Ok(r) => r,
        Err(e) => return Ok(json_err("registry_error", e.to_string())),
    };
    let mut artifact = match registry.export_checked(export_codec_id, &asset, &ExportOptions::default()) {
        Ok(a) => a,
        Err(e) => return Ok(json_err("export_failed", e.to_string())),
    };
    let out_stem = Path::new(&project_out).file_stem().and_then(|s| s.to_str()).unwrap_or("asset");
    if let Err(why) = remap_export_sidecars(&format, out_stem, &mut artifact) {
        return Ok(json_err("export_failed", why));
    }
    let total_bytes: u64 = (artifact.primary_bytes.len() as u64)
        .saturating_add(artifact.sidecars.values().map(|b| b.len() as u64).sum::<u64>());
    if total_bytes > MAX_BLOB_BYTES {
        return Ok(json_err(
            "too_large",
            format!("exported output ({total_bytes} bytes including sidecars) exceeds {MAX_BLOB_BYTES} bytes"),
        ));
    }

    // Round-trip audit gate before touching disk.
    let reimported = match registry.import_checked(
        import_codec_id,
        &artifact.primary_bytes,
        &artifact.sidecars,
        &ImportOptions::default(),
    ) {
        Ok(outcome) => outcome.asset,
        Err(e) => return Ok(json_err("roundtrip_import_failed", e.to_string())),
    };
    let Some(exporter) = registry.exporter(export_codec_id) else {
        return Ok(json_err("registry_error", format!("missing exporter '{export_codec_id}'")));
    };
    let caps = exporter.capabilities();
    let projected = project_ir_for_capabilities(&asset, &caps);
    let rt_diff = RoundTripDiff::compare(&projected, &reimported, &tolerance_for_format(export_codec_id));
    let audit = AuditEngine::audit(&reimported, &AuditProfile::universal());
    if !rt_diff.passed || !audit.passed {
        return Ok(ToolOutput::error(
            Json::obj([
                ("ok", Json::Bool(false)),
                ("error", Json::from("roundtrip_gate_failed")),
                ("format", Json::from(format.as_str())),
                ("roundtrip", rt_diff.to_json()),
                ("audit", cap_audit_json(audit.to_json(), &[])),
            ])
            .to_string(),
        ));
    }

    // Enforce project claims before writing primary, sidecars, or manifest.
    let parent_rel = Path::new(&rel_out_under_assets).parent().unwrap_or_else(|| Path::new(""));
    let parent_project = Path::new(&project_out).parent().unwrap_or_else(|| Path::new(""));
    let mut sidecar_rels = Vec::new();
    for rel in artifact.sidecars.keys() {
        if let Err(e) = validate_sidecar_path(rel) {
            return Ok(json_err("invalid_sidecar", e.to_string()));
        }
        if let Err(out) = validate_rel_path(rel, "sidecar") {
            return Ok(out);
        }
        let sc_project = format!("{}/{}", parent_project.to_string_lossy().replace('\\', "/"), rel);
        crate::project::check_path(&sc_project).map_err(|e| e.message)?;
        sidecar_rels.push((rel.clone(), sc_project));
    }
    let manifest_rel = if emit_manifest {
        let mp = format!("{}/{out_stem}.{format}.manifest.json", parent_project.to_string_lossy().replace('\\', "/"));
        crate::project::check_path(&mp).map_err(|e| e.message)?;
        Some(mp)
    } else {
        None
    };

    // Enforce disk quota before committing primary/sidecars/manifest.
    let manifest_payload = manifest_rel.as_ref().map(|mp| {
        let mut export_paths = BTreeMap::new();
        let file_name = Path::new(&project_out).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        export_paths.insert(format.clone(), file_name);
        let manifest = AssetManifest::from_ir_and_audit(&asset, &audit, export_paths, BTreeMap::new());
        let mtext = manifest.to_json_pretty();
        (mp.clone(), manifest, mtext)
    });
    let quota_bytes = total_bytes.saturating_add(manifest_payload.as_ref().map_or(0, |(_, _, t)| t.len() as u64));
    if let Err(err_out) = tools.charge_disk_bytes(session, quota_bytes) {
        return Ok(err_out);
    }

    let mut out_json = Json::obj([
        ("ok", Json::Bool(true)),
        ("format", Json::from(format.as_str())),
        ("out", Json::from(project_out.as_str())),
        ("bytes", Json::from(artifact.primary_bytes.len())),
        ("roundtrip", rt_diff.to_json()),
        ("audit_passed", Json::Bool(audit.passed)),
    ]);

    // On a live engine (`tools.content` present), commit ALL export outputs (primary `.glb`/`.gltf`/
    // `.obj`/`.stl`/`.usda`, every sidecar `.bin`/`.mtl`/`.png`, and optional `.manifest.json`) in
    // ONE atomic `ProjectCall::CommitFiles` transaction under `write_policy::Rule::Project`:
    // claim-checked without TOCTOU, journaled, undoable in one step, and synced on a worker.
    // Because `asset_export_ir` already ran full multi-file round-trip + audit validation above,
    // `.gltf` + `.bin` sidecars commit cleanly together without single-file URI rejection.
    if let Some(store) = tools.content.as_ref().map(Arc::clone) {
        let mut staged: Vec<(String, Arc<str>)> = Vec::with_capacity(1 + sidecar_rels.len() + usize::from(manifest_payload.is_some()));
        let put_blob = |bytes: &[u8]| -> Result<Arc<str>, ToolOutput> {
            let id = store.put(bytes).map_err(|e| ToolOutput::error(e.to_json().to_string()))?;
            Ok(Arc::from(crate::blobs::pointer(id, bytes.len() as u64)))
        };
        let primary_ptr = match put_blob(&artifact.primary_bytes) {
            Ok(p) => p,
            Err(out) => return Ok(out),
        };
        staged.push((project_out.clone(), primary_ptr));
        for (rel, sc_project) in &sidecar_rels {
            let ptr = match put_blob(&artifact.sidecars[rel]) {
                Ok(p) => p,
                Err(out) => return Ok(out),
            };
            staged.push((sc_project.clone(), ptr));
        }
        if let Some((mp, _, mtext)) = &manifest_payload {
            let ptr = match put_blob(mtext.as_bytes()) {
                Ok(p) => p,
                Err(out) => return Ok(out),
            };
            staged.push((mp.clone(), ptr));
        }

        for _ in 0..EXPORT_COMMIT_ATTEMPTS {
            let mut files: Vec<crate::project_tools::FileWrite> = Vec::with_capacity(staged.len());
            for (path, ptr) in &staged {
                let snap = match crate::project_tools::snapshot(tools, session, path, None, false) {
                    Ok(s) => s,
                    Err(out) => return Ok(out),
                };
                if let Some(claim_err) = snap.claimed {
                    return Ok(ToolOutput::error(claim_err.to_json().to_string()));
                }
                let Some(kind) = snap.kind.filter(|k| k.is_binary()) else {
                    return Ok(json_err(
                        "not_mirrored",
                        format!("{path} is not a mirrored export artifact in the project store"),
                    ));
                };
                let base = (
                    snap.current.as_ref().map_or(0, |f| f.version),
                    snap.current.as_ref().map_or(0, |f| f.hash),
                );
                files.push((path.clone(), base, (kind, Arc::clone(ptr))));
            }
            let (tx, rx) = std::sync::mpsc::channel();
            let sent = tools.send(
                session,
                crate::tools::Command::Project(crate::project_tools::ProjectCall::CommitFiles { files, reply: tx }),
            );
            if sent.is_error {
                return Ok(sent);
            }
            match rx.recv_timeout(crate::project_tools::DEFERRED_WAIT) {
                Ok(crate::project_tools::Committed::Changed) => continue,
                Ok(crate::project_tools::Committed::Refused(e)) => {
                    return Ok(ToolOutput::error(e.to_json().to_string()));
                }
                Ok(crate::project_tools::Committed::Done(committed)) => {
                    if let Some(ver) = committed
                        .get("files")
                        .and_then(Json::as_array)
                        .and_then(|arr| {
                            arr.iter().find(|f| f.get("path").and_then(Json::as_str) == Some(project_out.as_str()))
                        })
                        .and_then(|f| f.get("version"))
                    {
                        out_json.set("version", ver.clone());
                    }
                    if let Some(jseq) = committed.get("journal") {
                        out_json.set("journal", jseq.clone());
                    }
                    out_json.set(
                        "sidecars",
                        Json::arr(sidecar_rels.iter().map(|(_, sc)| Json::from(sc.as_str()))),
                    );
                    if let Some((mp, manifest, _)) = manifest_payload {
                        out_json.set("manifest_path", Json::from(mp.as_str()));
                        out_json.set("manifest", manifest.to_json());
                    }
                    return Ok(ToolOutput::text(out_json.to_string()));
                }
                Err(_) => {
                    return Ok(json_err("no_answer", "the engine did not confirm the export commit"));
                }
            }
        }
        return Ok(json_err(
            "busy",
            format!("others kept changing {project_out} while exporting ({EXPORT_COMMIT_ATTEMPTS} tries); claim_take /project/{project_out} first"),
        ));
    }

    // Detached fallback (no `ContentStore` attached, e.g. offline test harness): validate all output
    // paths up front and roll back every written file if any step fails.
    let mut plan: Vec<(PathBuf, &str, &[u8])> = Vec::with_capacity(1 + sidecar_rels.len() + usize::from(manifest_payload.is_some()));
    plan.push((PathBuf::from(&rel_out_under_assets), "asset_export_ir", &artifact.primary_bytes));
    for (rel, _) in &sidecar_rels {
        plan.push((parent_rel.join(rel), "asset_export_ir_sidecar", &artifact.sidecars[rel]));
    }
    if let Some((mp, _, mtext)) = &manifest_payload {
        let m_rel = parent_rel.join(Path::new(mp).file_name().unwrap_or_default());
        plan.push((m_rel, "asset_export_ir_manifest", mtext.as_bytes()));
    }
    for (rel_under_assets, _, _) in &plan {
        if !crate::safe_path::no_links_below(&canon_root, rel_under_assets) {
            return Ok(json_err("path_not_allowed", "export output traverses a link or reparse point"));
        }
    }
    let mut written: Vec<(PathBuf, Option<Vec<u8>>)> = Vec::with_capacity(plan.len());
    for (rel_under_assets, label, bytes) in plan {
        let dst = canon_root.join(&rel_under_assets);
        if let Some(parent) = dst.parent() {
            if let Err(e) = disk::book().make_dir(Category::Project, parent, Need::Agent) {
                rollback_detached_writes(&canon_root, &written);
                return Ok(json_err("mkdir_failed", format!("could not create export folder: {}", e.code)));
            }
        }
        let prev = std::fs::read(&dst).ok();
        if let Err(e) = disk::book().write_synced(Category::Project, label, &dst, bytes, Need::Agent) {
            rollback_detached_writes(&canon_root, &written);
            return Ok(json_err("write_failed", format!("could not write export file: {}", e.code)));
        }
        written.push((dst, prev));
    }
    out_json.set(
        "sidecars",
        Json::arr(sidecar_rels.iter().map(|(_, sc)| Json::from(sc.as_str()))),
    );
    if let Some((mp, manifest, _)) = manifest_payload {
        out_json.set("manifest_path", Json::from(mp.as_str()));
        out_json.set("manifest", manifest.to_json());
    }
    Ok(ToolOutput::text(out_json.to_string()))
}

/// MCP tool definitions for `asset_audit`, `asset_sight`, and `asset_export_ir`.
pub fn definitions() -> Vec<ToolDef> {
    let str_bound = |d: &str| Json::obj([("type", Json::from("string")), ("maxLength", Json::from(MAX_PATH_CHARS)), ("description", Json::from(d))]);
    let enum_str = |vals: &[&str], d: &str| {
        Json::obj([
            ("type", Json::from("string")),
            ("maxLength", Json::from(32)),
            ("enum", Json::arr(vals.iter().map(|s| Json::from(*s)))),
            ("description", Json::from(d)),
        ])
    };
    vec![
        ToolDef {
            name: "asset_audit".into(),
            description: "Audit a .glb, .gltf, .obj, .stl or .usda asset file inside the project assets root against a profile (universal, printable, starfield_ce2). Returns a bounded JSON summary or Markdown report.".into(),
            input_schema: Json::obj([
                ("type", Json::from("object")),
                (
                    "properties",
                    Json::obj([
                        ("path", str_bound("Relative path to an asset inside the assets root (e.g. models/crate.glb)")),
                        ("profile", enum_str(&["universal", "printable", "starfield_ce2"], "Audit profile (default universal)")),
                        ("format", enum_str(&["json", "markdown"], "Output format (default json)")),
                    ]),
                ),
                ("required", Json::arr([Json::from("path")])),
            ]),
        },
        ToolDef {
            name: "asset_sight".into(),
            description: "Run any of the 18 pure-CPU specula-sight diagnostic render passes on a .glb, .gltf, .obj, .stl, .usda, or procedural .json recipe inside the assets root. Writes PNG and metrics JSON under captures and returns safe relative handles plus bounded metrics.".into(),
            input_schema: Json::obj([
                ("type", Json::from("object")),
                (
                    "properties",
                    Json::obj([
                        ("path", str_bound("Relative path to an asset or procedural .json recipe inside the assets root")),
                        ("pass", enum_str(&SIGHT_PASSES, "Diagnostic pass (18 passes, default turnaround)")),
                        (
                            "size",
                            Json::obj([
                                ("type", Json::from("integer")),
                                ("minimum", Json::from(MIN_SIGHT_SIZE)),
                                ("maximum", Json::from(MAX_SIGHT_SIZE)),
                                ("description", Json::from("Square image size in pixels (64..=1024, default 512)")),
                            ]),
                        ),
                        ("target", str_bound("Optional relative comparison asset or .json recipe path (for silhouette_diff, retopo_diff, lod_diff, diagnostic_board)")),
                    ]),
                ),
                ("required", Json::arr([Json::from("path")])),
            ]),
        },
        ToolDef {
            name: "asset_export_ir".into(),
            description: "Convert a .glb, .gltf, .obj, .stl or .usda asset via AssetIR to glb, gltf, obj, stl_bin, stl_ascii or usda inside assets/models/exports/. Runs a round-trip AuditEngine and RoundTripDiff gate before writing.".into(),
            input_schema: Json::obj([
                ("type", Json::from("object")),
                (
                    "properties",
                    Json::obj([
                        ("source", str_bound("Relative path to the input asset inside the assets root")),
                        ("format", enum_str(&EXPORT_FORMATS, "Target export format")),
                        ("out", str_bound("Relative output path inside assets/models/exports/ matching the chosen format")),
                        ("emit_manifest", Json::obj([("type", Json::from("boolean")), ("description", Json::from("Write a companion <stem>.<format>.manifest.json sidecar (default false)"))])),
                    ]),
                ),
                ("required", Json::arr([Json::from("source"), Json::from("format"), Json::from("out")])),
            ]),
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use specula_asset_ir::{ColliderIR, GeometryIR, MaterialSlotIR, SocketIR, SubmeshIR, SweepEnvelope};
    use std::sync::atomic::{AtomicU64, Ordering};

    struct TempRoot(PathBuf);

    impl TempRoot {
        fn new(tag: &str) -> Self {
            static SEQ: AtomicU64 = AtomicU64::new(0);
            let n = SEQ.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!("sp-asset-tools-{tag}-{}-{n}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join("assets/models")).unwrap();
            std::fs::create_dir_all(dir.join("captures")).unwrap();
            TempRoot(dir)
        }

        fn tools(&self) -> Tools {
            let (tools, _rx) = Tools::new_detached(Vec::new());
            tools
                .with_procgen(crate::procgen_tools::Context {
                    assets: self.0.join("assets"),
                    style: None,
                    captures: self.0.join("captures"),
                })
                .with_captures_dir(self.0.join("captures"))
                .with_project_root(self.0.clone())
        }
    }

    impl Drop for TempRoot {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn write_sample_box(dir: &Path, rel: &str, format: &str) {
        let faces: [([[f32; 3]; 4], [f32; 3]); 6] = [
            ([[-0.4, 0.0, 0.3], [0.4, 0.0, 0.3], [0.4, 0.8, 0.3], [-0.4, 0.8, 0.3]], [0.0, 0.0, 1.0]),
            ([[0.4, 0.0, -0.3], [-0.4, 0.0, -0.3], [-0.4, 0.8, -0.3], [0.4, 0.8, -0.3]], [0.0, 0.0, -1.0]),
            ([[0.4, 0.0, 0.3], [0.4, 0.0, -0.3], [0.4, 0.8, -0.3], [0.4, 0.8, 0.3]], [1.0, 0.0, 0.0]),
            ([[-0.4, 0.0, -0.3], [-0.4, 0.0, 0.3], [-0.4, 0.8, 0.3], [-0.4, 0.8, -0.3]], [-1.0, 0.0, 0.0]),
            ([[-0.4, 0.8, 0.3], [0.4, 0.8, 0.3], [0.4, 0.8, -0.3], [-0.4, 0.8, -0.3]], [0.0, 1.0, 0.0]),
            ([[-0.4, 0.0, -0.3], [0.4, 0.0, -0.3], [0.4, 0.0, 0.3], [-0.4, 0.0, 0.3]], [0.0, -1.0, 0.0]),
        ];
        let mut g = GeometryIR::default();
        let mut uvs = Vec::new();
        for (fi, (q, n)) in faces.iter().enumerate() {
            let base = g.positions.len() as u32;
            let (col, row) = ((fi % 3) as f32 / 3.0, (fi / 3) as f32 / 2.0);
            let fuv = [[col + 0.02, row + 0.02], [col + 0.30, row + 0.02], [col + 0.30, row + 0.44], [col + 0.02, row + 0.44]];
            for k in 0..4 {
                g.positions.push(q[k]);
                g.normals.push(*n);
                uvs.push(fuv[k]);
            }
            g.indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }
        g.uv_channels.push(uvs);
        g.submeshes.push(SubmeshIR { name: "hull".into(), material_index: 0, first_index: 0, index_count: g.indices.len() as u32, zone_bit: None });
        let mut asset = AssetIR::new("box");
        asset.geometry = g;
        asset.materials.push(MaterialSlotIR { name: "steel".into(), ..MaterialSlotIR::default() });
        asset.colliders.push(ColliderIR::Aabb { min: [-0.4, 0.0, -0.3], max: [0.4, 0.8, 0.3] });
        asset.sockets.push(SocketIR {
            name: "AP_Top".into(),
            parent_joint: None,
            position: [0.0, 0.85, 0.0],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0; 3],
            radius_m: 0.02,
            sweep_envelope: Some(SweepEnvelope { pitch_deg: [-15.0, 15.0], yaw_deg: [-30.0, 30.0], fold_deg: [0.0, 0.0], swept_radius_m: 0.12 }),
            tags: BTreeMap::new(),
        });
        let reg = build_default_codec_registry().unwrap();
        let art = reg.export_checked(format, &asset, &ExportOptions::default()).unwrap();
        let dst = dir.join(rel);
        std::fs::create_dir_all(dst.parent().unwrap()).unwrap();
        std::fs::write(&dst, &art.primary_bytes).unwrap();
    }

    fn text_json(out: &ToolOutput) -> Json {
        let s = out.content.iter().find_map(|c| match c {
            specula_protocol::Content::Text(t) => Some(t.as_str()),
            _ => None,
        }).unwrap();
        Json::parse(s).unwrap()
    }

    #[test]
    fn rejects_traversal_absolute_unc_and_out_of_bounds_args() {
        let tmp = TempRoot::new("bounds");
        let tools = tmp.tools();
        let session = SessionInfo { id: "s1".into(), ..Default::default() };

        for bad in [
            "../secret.glb",
            "models/../../secret.glb",
            "/etc/secret.glb",
            "C:/secret.glb",
            "C:\\secret.glb",
            "\\\\host\\share\\a.glb",
            "models\\crate.glb",
            "models/a.glb:stream",
            "models/con.glb",
            "models/NUL.obj",
            "models/aux/box.glb",
            "models/com1.usda",
            "models/lpt9.stl",
            "models/trailing./box.glb",
            "models/box.glb ",
            "",
        ] {
            let out = call(&tools, &session, "asset_audit", &Json::obj([("path", Json::from(bad))]));
            assert!(out.is_error, "expected refusal for {bad:?}");
        }

        // asset_sight is NOT ReadOnly, IS a capture tool, IS a disk write tool, and enforces disk_quota_mb.
        assert!(!crate::inputguard::is_read("asset_sight"));
        assert!(crate::ratelimit::is_capture_tool("asset_sight"));
        assert!(crate::ratelimit::is_disk_write_tool("asset_sight"));
        assert!(crate::ratelimit::is_disk_write_tool("asset_export_ir"));
        assert!(crate::ratelimit::is_disk_write_tool("exemplar_take"));

        // asset_export_ir rejects paths outside exports/ and extension mismatches.
        let outside = call(
            &tools,
            &session,
            "asset_export_ir",
            &Json::obj([
                ("source", Json::from("models/box.glb")),
                ("format", Json::from("usda")),
                ("out", Json::from("assets/models/box.usda")),
            ]),
        );
        assert!(outside.is_error && text_json(&outside).get("error").and_then(Json::as_str) == Some("path_not_allowed"));

        let mismatch = call(
            &tools,
            &session,
            "asset_export_ir",
            &Json::obj([
                ("source", Json::from("models/box.glb")),
                ("format", Json::from("usda")),
                ("out", Json::from("assets/models/exports/box.obj")),
            ]),
        );
        assert!(mismatch.is_error && text_json(&mismatch).get("error").and_then(Json::as_str) == Some("invalid_argument"));

        // asset_sight rejects out-of-range sizes and unknown passes.
        let small = call(&tools, &session, "asset_sight", &Json::obj([("path", Json::from("models/box.glb")), ("size", Json::from(32))]));
        assert!(small.is_error);
        let huge = call(&tools, &session, "asset_sight", &Json::obj([("path", Json::from("models/box.glb")), ("size", Json::from(2048))]));
        assert!(huge.is_error);
        let bad_pass = call(&tools, &session, "asset_sight", &Json::obj([("path", Json::from("models/box.glb")), ("pass", Json::from("nope"))]));
        assert!(bad_pass.is_error);

        // Oversized path refused.
        let long = format!("models/{}.glb", "a".repeat(MAX_PATH_CHARS));
        let over = call(&tools, &session, "asset_audit", &Json::obj([("path", Json::from(long))]));
        assert!(over.is_error);
    }

    #[test]
    fn audit_sight_and_export_ir_end_to_end_glb_obj_usda() {
        let tmp = TempRoot::new("e2e");
        write_sample_box(&tmp.0, "assets/models/box.glb", "glb");
        write_sample_box(&tmp.0, "assets/models/box.obj", "obj");
        write_sample_box(&tmp.0, "assets/models/box.usda", "usda");
        let tools = tmp.tools();
        let mut session = SessionInfo { id: "s2".into(), ..Default::default() };
        session.auth.remote = true;
        session.auth.token_id = Some("tok-e2e".into());

        // 1. Audit across GLB, OBJ, and USDA (JSON + Markdown).
        for rel in ["models/box.glb", "models/box.obj", "models/box.usda"] {
            let out = call(&tools, &session, "asset_audit", &Json::obj([("path", Json::from(rel)), ("profile", Json::from("universal"))]));
            assert!(!out.is_error, "audit {rel}: {}", text_json(&out));
            let j = text_json(&out);
            assert_eq!(j.get("passed").and_then(Json::as_bool), Some(true));
        }
        let md_out = call(
            &tools,
            &session,
            "asset_audit",
            &Json::obj([("path", Json::from("models/box.usda")), ("profile", Json::from("printable")), ("format", Json::from("markdown"))]),
        );
        assert!(!md_out.is_error);
        assert!(text_json(&md_out).get("markdown").and_then(Json::as_str).unwrap().contains("# Asset Audit:"));

        // 2. Sight on USDA writes PNG + metrics under captures without leaking host paths.
        let sight_out = call(
            &tools,
            &session,
            "asset_sight",
            &Json::obj([("path", Json::from("models/box.usda")), ("pass", Json::from("turnaround")), ("size", Json::from(128))]),
        );
        assert!(!sight_out.is_error, "sight failed: {}", text_json(&sight_out));
        let sj = text_json(&sight_out);
        let png_rel = sj.get("png").and_then(Json::as_str).unwrap();
        let json_rel = sj.get("metrics_json").and_then(Json::as_str).unwrap();
        assert!(png_rel.starts_with("asset_sight/") && json_rel.starts_with("asset_sight/"));
        assert!(!sj.to_string().contains(&tmp.0.display().to_string()), "host path leaked in {sj}");
        assert!(tmp.0.join("captures").join(png_rel).is_file());
        assert!(tmp.0.join("captures").join(json_rel).is_file());
        assert!(sj.get("artifact_handle").and_then(Json::as_str).is_some_and(|h| h.starts_with("art_")));
        assert!(sj.get("metrics_artifact_handle").and_then(Json::as_str).is_some_and(|h| h.starts_with("art_")));

        // 3. Export GLB -> USDA with manifest, then re-audit the exported USDA.
        let exp_out = call(
            &tools,
            &session,
            "asset_export_ir",
            &Json::obj([
                ("source", Json::from("models/box.glb")),
                ("format", Json::from("usda")),
                ("out", Json::from("assets/models/exports/roundtrip.usda")),
                ("emit_manifest", Json::Bool(true)),
            ]),
        );
        assert!(!exp_out.is_error, "export_ir failed: {}", text_json(&exp_out));
        let ej = text_json(&exp_out);
        assert_eq!(ej.get("ok").and_then(Json::as_bool), Some(true));
        assert_eq!(ej.get("out").and_then(Json::as_str), Some("assets/models/exports/roundtrip.usda"));
        assert!(tmp.0.join("assets/models/exports/roundtrip.usda").is_file());
        assert!(tmp.0.join("assets/models/exports/roundtrip.usda.manifest.json").is_file());
        assert!(!ej.to_string().contains(&tmp.0.display().to_string()), "host path leaked in {ej}");

        let re_audit = call(&tools, &session, "asset_audit", &Json::obj([("path", Json::from("models/exports/roundtrip.usda"))]));
        assert!(!re_audit.is_error);
        assert_eq!(text_json(&re_audit).get("passed").and_then(Json::as_bool), Some(true));
    }

    #[test]
    fn asset_sight_requires_disk_capability() {
        let mut session = SessionInfo { id: "s_nodisk".into(), ..Default::default() };
        session.auth.capabilities.disk = false;
        let args = Json::obj([("path", Json::from("models/box.glb"))]);
        assert!(
            crate::tools::check_token_capability(&session, "asset_sight", &args).is_err(),
            "asset_sight must be refused when capabilities.disk == false"
        );
        session.auth.capabilities.disk = true;
        assert!(
            crate::tools::check_token_capability(&session, "asset_sight", &args).is_ok(),
            "asset_sight must be allowed when capabilities.disk == true"
        );
    }

    #[test]
    fn export_ir_live_content_store_commits_all_formats_under_write_policy_and_claims() {
        use crate::blobs::ContentStore;
        use crate::claims::{ClaimSpec, Scope, DEFAULT_LEASE};
        use crate::journal::Writer;
        use crate::project::{Mount, MountKind, ProjectFile};
        use crate::project_tools::{Committed, ProjectCall, Snap};
        use crate::swarm::Swarm;
        use crate::tools::Command;
        use crate::world::{Recording, World};
        use std::sync::mpsc;
        use std::thread;

        let tmp = TempRoot::new("live-policy");
        write_sample_box(&tmp.0, "assets/models/box.glb", "glb");
        let store = Arc::new(ContentStore::open(&tmp.0.join("blobs")).expect("open content store"));
        let assets_dir = tmp.0.join("assets");
        let (tx, rx) = mpsc::channel::<crate::tools::Request>();
        let store_bg = Arc::clone(&store);
        let assets_bg = assets_dir.clone();

        // Spawn a real write_policy + Claims + Journal project thread backing `ProjectCall`.
        let handle = thread::spawn(move || {
            let mut world = World::default();
            world.set_recording(Recording::Full);
            let mut swarm = Swarm::default();
            let bob_sess = SessionInfo { id: "bob-sess".into(), ..Default::default() };
            let _ = swarm.hello(&bob_sess, "bob".into(), "builder".into(), None, &[]);
            let ann_sess = SessionInfo { id: "ann-sess".into(), ..Default::default() };
            let _ = swarm.hello(&ann_sess, "ann".into(), "builder".into(), None, &[]);
            // Bob claims one sidecar and one manifest path to prove atomic write_policy refusal.
            swarm
                .take_claim(
                    &world,
                    &bob_sess,
                    ClaimSpec {
                        scope: Scope::path("/project/assets/models/exports/claimed_sidecar.bin").unwrap(),
                        lease: DEFAULT_LEASE,
                        note: "bob owns sidecar".into(),
                    },
                )
                .unwrap();
            swarm
                .take_claim(
                    &world,
                    &bob_sess,
                    ClaimSpec {
                        scope: Scope::path("/project/assets/models/exports/claimed_manifest.usda.manifest.json").unwrap(),
                        lease: DEFAULT_LEASE,
                        note: "bob owns manifest".into(),
                    },
                )
                .unwrap();

            let mount = Mount { name: "assets".into(), root: assets_bg.clone(), kind: MountKind::Assets };
            let mut tick = 1u64;
            while let Ok(req) = rx.recv() {
                let by = swarm.agent_name(&req.session);
                let skey = swarm.key(&req.session);
                let writer = Writer::new(&by, Some(&skey));
                match req.command {
                    Command::Project(ProjectCall::RefreshPlan { reply, .. }) => {
                        let _ = reply.send(crate::project::RefreshPlan::default());
                    }
                    Command::Project(ProjectCall::Snapshot { path, reply, .. }) => {
                        let rel = path.strip_prefix("assets/").unwrap_or(&path);
                        let kind = crate::project::kind_for(MountKind::Assets, rel);
                        let current = world.files().get(&path).cloned();
                        let jpath = crate::project::journal_path(&path);
                        let probe = [crate::world::Change::File {
                            path: jpath,
                            before: None,
                            after: None,
                            import: false,
                            kept: true,
                        }];
                        let claimed = swarm.claims.check(&world, &probe, writer, std::time::Instant::now()).err();
                        let _ = reply.send(Snap { kind, current, claimed, ..Snap::default() });
                    }
                    Command::Project(ProjectCall::CommitFiles { files, reply }) => {
                        let mut puts: Vec<(String, ProjectFile)> = Vec::with_capacity(files.len());
                        let mut failed = None;
                        for (path, base, (kind, text)) in files {
                            let cur = world.files().get(&path);
                            if (cur.map_or(0, |f| f.version), cur.map_or(0, |f| f.hash)) != base {
                                failed = Some(Committed::Changed);
                                break;
                            }
                            let ver = world.file_version_floor(&path) + 1;
                            puts.push((path, ProjectFile::new(kind, text, ver, Arc::from(by.as_str()))));
                        }
                        if let Some(c) = failed {
                            let _ = reply.send(c);
                        } else {
                            let paths: Vec<String> = puts.iter().map(|(p, _)| p.clone()).collect();
                            match swarm.commit_project(&mut world, tick, writer, |w| {
                                for (p, f) in puts {
                                    w.put_file_raw(&p, Some(f), false);
                                }
                                Ok(())
                            }) {
                                Err(e) => {
                                    let _ = reply.send(Committed::Refused(e));
                                }
                                Ok(((), seq)) => {
                                    tick += 1;
                                    // Sync committed content-store blobs to disk under the assets mount.
                                    let mut file_rows = Vec::new();
                                    for p in &paths {
                                        let f = world.files().get(p).expect("committed file");
                                        let (bid, _) = crate::blobs::parse_pointer(&f.text).expect("binary pointer");
                                        let raw = store_bg.get(bid).expect("blob present");
                                        let rel = p.strip_prefix("assets/").unwrap();
                                        let dst = mount.root.join(rel);
                                        std::fs::create_dir_all(dst.parent().unwrap()).unwrap();
                                        std::fs::write(&dst, &raw).unwrap();
                                        file_rows.push(Json::obj([
                                            ("path", Json::from(p.as_str())),
                                            ("version", Json::from(f.version)),
                                            ("bytes", Json::from(raw.len())),
                                        ]));
                                    }
                                    let _ = reply.send(Committed::Done(Json::obj([
                                        ("files", Json::arr(file_rows)),
                                        ("journal", Json::from(seq)),
                                    ])));
                                }
                            }
                        }
                    }
                    _ => {}
                }
                let _ = req.reply.send(ToolOutput::text("{}"));
            }
            (world, swarm)
        });

        let tools = Tools::new(tx, Vec::new())
            .with_content(Arc::clone(&store))
            .with_procgen(crate::procgen_tools::Context {
                assets: assets_dir.clone(),
                style: None,
                captures: tmp.0.join("captures"),
            })
            .with_captures_dir(tmp.0.join("captures"))
            .with_project_root(tmp.0.clone());
        let ann = SessionInfo { id: "ann-sess".into(), ..Default::default() };

        // 1. Live ContentStore export succeeds for glb, gltf (with .bin sidecar!), obj (with .mtl sidecar!),
        //    and usda — ALL with emit_manifest: true, journaled in one CommitFiles entry each!
        for (format, out_path, expect_sidecar) in [
            ("glb", "assets/models/exports/live_box.glb", false),
            ("gltf", "assets/models/exports/live_box.gltf", true),
            ("obj", "assets/models/exports/live_box.obj", true),
            ("usda", "assets/models/exports/live_box.usda", false),
        ] {
            let res = call(
                &tools,
                &ann,
                "asset_export_ir",
                &Json::obj([
                    ("source", Json::from("models/box.glb")),
                    ("format", Json::from(format)),
                    ("out", Json::from(out_path)),
                    ("emit_manifest", Json::Bool(true)),
                ]),
            );
            assert!(!res.is_error, "live export {format} failed: {}", text_json(&res));
            let j = text_json(&res);
            assert_eq!(j.get("ok").and_then(Json::as_bool), Some(true));
            assert!(j.get("journal").and_then(Json::as_u64).is_some(), "export {format} must be journaled: {j}");
            assert!(j.get("version").and_then(Json::as_u64) == Some(1), "export {format} must be versioned: {j}");
            let rel_primary = out_path.strip_prefix("assets/").unwrap();
            assert!(assets_dir.join(rel_primary).is_file(), "primary missing for {format}");
            let sidecars = j.get("sidecars").and_then(Json::as_array).unwrap();
            if expect_sidecar {
                assert!(!sidecars.is_empty(), "{format} must emit sidecar");
                for sc in sidecars {
                    let sc_rel = sc.as_str().unwrap().strip_prefix("assets/").unwrap();
                    assert!(assets_dir.join(sc_rel).is_file(), "sidecar {sc_rel} missing for {format}");
                }
            }
            let mp = j.get("manifest_path").and_then(Json::as_str).unwrap();
            assert!(assets_dir.join(mp.strip_prefix("assets/").unwrap()).is_file(), "manifest missing for {format}");
        }

        // 2. Claim on a sidecar (.bin) or per-format manifest refuses the ENTIRE export atomically (zero files written).
        let claimed_gltf = call(
            &tools,
            &ann,
            "asset_export_ir",
            &Json::obj([
                ("source", Json::from("models/box.glb")),
                ("format", Json::from("gltf")),
                ("out", Json::from("assets/models/exports/claimed_sidecar.gltf")),
                ("emit_manifest", Json::Bool(true)),
            ]),
        );
        assert!(claimed_gltf.is_error, "claimed sidecar (.bin) must refuse entire glTF export");
        assert_eq!(text_json(&claimed_gltf).get("error").and_then(Json::as_str), Some("claimed"));
        assert!(!assets_dir.join("models/exports/claimed_sidecar.gltf").exists(), "primary must NOT be written when sidecar is claimed");
        assert!(!assets_dir.join("models/exports/claimed_sidecar.bin").exists());
        assert!(!assets_dir.join("models/exports/claimed_sidecar.gltf.manifest.json").exists());

        let claimed_manifest = call(
            &tools,
            &ann,
            "asset_export_ir",
            &Json::obj([
                ("source", Json::from("models/box.glb")),
                ("format", Json::from("usda")),
                ("out", Json::from("assets/models/exports/claimed_manifest.usda")),
                ("emit_manifest", Json::Bool(true)),
            ]),
        );
        assert!(claimed_manifest.is_error, "claimed manifest must refuse entire export");
        assert_eq!(text_json(&claimed_manifest).get("error").and_then(Json::as_str), Some("claimed"));
        assert!(!assets_dir.join("models/exports/claimed_manifest.usda").exists(), "primary must NOT be written when manifest is claimed");
        assert!(!assets_dir.join("models/exports/claimed_manifest.usda.manifest.json").exists());

        // 2b. Verify sidecars match output stem (live_box.bin / live_box.mtl, NOT box.bin / box.mtl),
        //     and per-format manifests all coexist without clobbering across glb/gltf/obj/usda!
        let gltf_text = std::fs::read_to_string(assets_dir.join("models/exports/live_box.gltf")).unwrap();
        let gltf_doc = Json::parse(&gltf_text).unwrap();
        assert_eq!(
            gltf_doc.get("buffers").and_then(Json::as_array).and_then(|a| a.first()).and_then(|b| b.get("uri")).and_then(Json::as_str),
            Some("live_box.bin"),
            "glTF buffer URI must match output stem 'live_box.bin'"
        );
        assert!(assets_dir.join("models/exports/live_box.bin").is_file());
        assert!(!assets_dir.join("models/exports/box.bin").exists(), "must not emit colliding asset.id sidecar 'box.bin'");

        let obj_text = std::fs::read_to_string(assets_dir.join("models/exports/live_box.obj")).unwrap();
        assert!(obj_text.lines().any(|l| l == "mtllib live_box.mtl"), "OBJ must reference 'mtllib live_box.mtl': {obj_text}");
        assert!(assets_dir.join("models/exports/live_box.mtl").is_file());
        assert!(!assets_dir.join("models/exports/box.mtl").exists(), "must not emit colliding asset.id sidecar 'box.mtl'");

        for fmt in ["glb", "gltf", "obj", "usda"] {
            let mpath = assets_dir.join(format!("models/exports/live_box.{fmt}.manifest.json"));
            assert!(mpath.is_file(), "per-format manifest missing: {}", mpath.display());
            let mdoc = Json::parse(&std::fs::read_to_string(&mpath).unwrap()).unwrap();
            assert!(
                mdoc.get("export_paths").and_then(|ep| ep.get(fmt)).is_some(),
                "manifest for {fmt} must record its own export_paths entry: {mdoc}"
            );
        }

        // Exporting a second glTF variant from the same source must emit its own stem-matched .bin without collision.
        let var_b = call(
            &tools,
            &ann,
            "asset_export_ir",
            &Json::obj([
                ("source", Json::from("models/box.glb")),
                ("format", Json::from("gltf")),
                ("out", Json::from("assets/models/exports/live_box_v2.gltf")),
                ("emit_manifest", Json::Bool(true)),
            ]),
        );
        assert!(!var_b.is_error, "second variant export failed: {}", text_json(&var_b));
        assert!(assets_dir.join("models/exports/live_box_v2.bin").is_file());
        assert!(assets_dir.join("models/exports/live_box.bin").is_file());

        drop(tools);
        let (world, _swarm) = handle.join().unwrap();
        assert!(world.files().contains_key("assets/models/exports/live_box.gltf"));
        assert!(world.files().contains_key("assets/models/exports/live_box.bin"));
        assert!(world.files().contains_key("assets/models/exports/live_box.obj"));
        assert!(world.files().contains_key("assets/models/exports/live_box.mtl"));
        assert!(world.files().contains_key("assets/models/exports/live_box.usda"));
        assert!(world.files().contains_key("assets/models/exports/live_box.glb.manifest.json"));
        assert!(world.files().contains_key("assets/models/exports/live_box.gltf.manifest.json"));
        assert!(world.files().contains_key("assets/models/exports/live_box.obj.manifest.json"));
        assert!(world.files().contains_key("assets/models/exports/live_box.usda.manifest.json"));
        assert!(!world.files().contains_key("assets/models/exports/claimed_manifest.usda"));
        assert!(!world.files().contains_key("assets/models/exports/claimed_sidecar.gltf"));

        // 3. Pass 5 #2 & #5: `project_read` on exported `.gltf` (with external `.bin` sidecar)
        //    succeeds with `info` and ZERO `problems`, and direct `project_upload` into
        //    `FileKind::Export` is refused cleanly (`export_read_only`).
        let gltf_file = world.files().get("assets/models/exports/live_box.gltf").expect("live_box.gltf");
        assert_eq!(gltf_file.kind, crate::project::FileKind::Export);
        let (tx2, rx2) = std::sync::mpsc::channel::<crate::tools::Request>();
        let store_for_read = Arc::clone(&store);
        let tools2 = Tools::new(tx2, Vec::new()).with_content(store_for_read);
        let gltf_snap = crate::project_tools::Snap {
            kind: Some(gltf_file.kind),
            current: Some(gltf_file.clone()),
            ..crate::project_tools::Snap::default()
        };
        let read_out = crate::project_binary::read(
            &tools2,
            "assets/models/exports/live_box.gltf",
            &gltf_snap,
            None,
            &Json::obj::<&str>([]),
        )
        .unwrap();
        assert!(!read_out.is_error, "project_read on exported .gltf must succeed: {}", text_json(&read_out));
        let rj = text_json(&read_out);
        assert!(rj.get("problems").is_none(), "exported .gltf must report zero problems: {rj}");
        assert_eq!(
            rj.get("info").and_then(|i| i.get("gltf_version")).and_then(Json::as_str),
            Some("2.0"),
            "exported .gltf info must report gltf_version: {rj}"
        );

        let upload_handle = std::thread::spawn(move || {
            for req in rx2 {
                match req.command {
                    crate::tools::Command::Project(crate::project_tools::ProjectCall::Owner { reply }) => {
                        let _ = reply.send("ann".to_owned());
                    }
                    crate::tools::Command::Project(crate::project_tools::ProjectCall::RefreshPlan { reply, .. }) => {
                        let _ = reply.send(crate::project::RefreshPlan::default());
                    }
                    crate::tools::Command::Project(crate::project_tools::ProjectCall::Snapshot { path, reply, .. }) => {
                        let kind = crate::project::kind_for(
                            crate::project::MountKind::Assets,
                            path.strip_prefix("assets/").unwrap_or(&path),
                        );
                        let _ = reply.send(crate::project_tools::Snap { kind, ..crate::project_tools::Snap::default() });
                    }
                    _ => {}
                }
                let _ = req.reply.send(ToolOutput::text("{}"));
            }
        });
        let direct_up = crate::project_binary::upload_tool(
            &tools2,
            &ann,
            &Json::obj([
                ("path", Json::from("assets/models/exports/evil.bin")),
                ("data", Json::from(specula_core::base64::encode(b"arbitrary"))),
            ]),
        )
        .unwrap();
        assert!(direct_up.is_error, "direct project_upload into FileKind::Export must be refused");
        assert_eq!(
            text_json(&direct_up).get("error").and_then(Json::as_str),
            Some("export_read_only"),
            "expected export_read_only: {}",
            text_json(&direct_up)
        );
        drop(tools2);
        upload_handle.join().unwrap();
    }

    #[test]
    fn sight_passes_match_all_eighteen_pass_kinds() {
        assert_eq!(SIGHT_PASSES.len(), PassKind::ALL.len());
        for (name, kind) in SIGHT_PASSES.iter().zip(PassKind::ALL.iter()) {
            assert_eq!(*name, kind.as_str());
            assert_eq!(PassKind::parse(name), Some(*kind));
        }
        let defs = definitions();
        let sight_def = defs.iter().find(|d| d.name == "asset_sight").expect("asset_sight def");
        let enum_vals = sight_def
            .input_schema
            .get("properties")
            .and_then(|p| p.get("pass"))
            .and_then(|p| p.get("enum"))
            .and_then(Json::as_array)
            .expect("pass enum");
        assert_eq!(enum_vals.len(), 18);
    }

    #[test]
    fn asset_sight_supports_json_recipes_and_new_passes() {
        let tmp = TempRoot::new("json-recipe");
        std::fs::create_dir_all(tmp.0.join("assets/recipes")).unwrap();
        std::fs::write(tmp.0.join("assets/style.json"), crate::models::MINIMAL_STYLE_HINT).unwrap();
        let recipe = r#"{
            "recipe": 1,
            "name": "pillar_test",
            "parts": [
                { "name": "body", "material": "matte", "shape": { "op": "cylinder", "radius": 0.25, "height": 1.2, "sides": 16 } }
            ]
        }"#;
        std::fs::write(tmp.0.join("assets/recipes/pillar.json"), recipe).unwrap();

        let tools = tmp.tools();
        let session = SessionInfo { id: "s-json".into(), ..Default::default() };

        // asset_audit still rejects .json recipes cleanly.
        let audit_json = call(&tools, &session, "asset_audit", &Json::obj([("path", Json::from("recipes/pillar.json"))]));
        assert!(audit_json.is_error);
        assert_eq!(text_json(&audit_json).get("error").and_then(Json::as_str), Some("unsupported_format"));

        // asset_sight renders .json recipes across newly exposed passes.
        for pass in ["curvature_zebra", "contour_mode", "seam_audit", "loop_overlay", "lod_diff", "surface_continuity", "taper_profile"] {
            let out = call(
                &tools,
                &session,
                "asset_sight",
                &Json::obj([
                    ("path", Json::from("recipes/pillar.json")),
                    ("pass", Json::from(pass)),
                    ("size", Json::from(96)),
                ]),
            );
            assert!(!out.is_error, "asset_sight {pass} on .json failed: {}", text_json(&out));
            let j = text_json(&out);
            assert_eq!(j.get("ok").and_then(Json::as_bool), Some(true));
            assert_eq!(j.get("pass").and_then(Json::as_str), Some(pass));
            let png_rel = j.get("png").and_then(Json::as_str).unwrap();
            assert!(tmp.0.join("captures").join(png_rel).is_file());
            assert!(!j.to_string().contains(&tmp.0.display().to_string()), "host path leaked");
        }

        // target can also be a .json recipe (retopo_diff / silhouette_diff).
        let diff_out = call(
            &tools,
            &session,
            "asset_sight",
            &Json::obj([
                ("path", Json::from("recipes/pillar.json")),
                ("target", Json::from("recipes/pillar.json")),
                ("pass", Json::from("retopo_diff")),
                ("size", Json::from(96)),
            ]),
        );
        assert!(!diff_out.is_error, "retopo_diff on .json failed: {}", text_json(&diff_out));
    }
}
