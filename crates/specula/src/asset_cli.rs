//! Progressive-disclosure headless CLI verbs operating directly on [`specula_asset_ir::AssetIR`]:
//! - `specula audit <asset.(glb|gltf|obj|stl|usda)> [--profile universal|printable|starfield_ce2] [--md]`
//! - `specula sight <asset> --pass <turnaround|region_id|pose_strain|silhouette_diff|xray_clearance|symmetry_diff|topo_texel|socket_sweep|distance_strip> --out <dir> [--size 512] [--target <asset>]`
//! - `specula export-ir <asset> --format <glb|gltf|obj|stl_bin|stl_ascii|usda> --out <path> [--emit-manifest]`
//!
//! Runs strictly in the short command-line process before engine startup (zero GPU, zero window,
//! zero engine thread). All file writes go through `crate::disk::book()` and all console output is
//! returned as `(exit_code, Json)` for `launch_run::answer` to print.

use std::collections::BTreeMap;
use std::io::Read as _;
use std::path::{Path, PathBuf};

use specula_asset_ir::{
    validate_sidecar_path, AssetIR, AssetManifest, AuditEngine, AuditProfile, CodecLimits,
    CodecWarning, ExportOptions, FormatTolerance, ImportOptions, RoundTripDiff,
};
use specula_core::Json;
use specula_sight::{build_default_codec_registry, run_pass, PassKind};

use crate::disk::{self, Category, Need};

/// Arguments for `specula audit`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuditCliArgs {
    pub asset: PathBuf,
    pub profile: String,
    pub markdown: bool,
}

/// Arguments for `specula sight`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SightCliArgs {
    pub asset: PathBuf,
    pub pass: String,
    pub out: PathBuf,
    pub size: u32,
    pub target: Option<PathBuf>,
}

/// Arguments for `specula export-ir`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportIrCliArgs {
    pub asset: PathBuf,
    pub format: String,
    pub out: PathBuf,
    pub emit_manifest: bool,
}

fn refusal(code: &str, message: impl Into<String>) -> (i32, Json) {
    (1, Json::obj([("error", Json::from(code)), ("message", Json::from(message.into()))]))
}

/// Parses `specula audit <asset> [--profile universal|printable|starfield_ce2] [--md]`.
pub fn parse_audit_args(rest: &[String]) -> Result<AuditCliArgs, String> {
    let mut asset: Option<PathBuf> = None;
    let mut profile = "universal".to_owned();
    let mut markdown = false;
    let mut i = 0;
    while i < rest.len() {
        let w = rest[i].as_str();
        match w {
            "--md" | "--markdown" => {
                markdown = true;
                i += 1;
            }
            "--profile" => {
                let val = rest
                    .get(i + 1)
                    .filter(|v| !v.starts_with("--"))
                    .ok_or("'--profile' needs a profile name (universal, printable, or starfield_ce2)")?;
                resolve_profile(val)?;
                profile = val.clone();
                i += 2;
            }
            other if other.starts_with("--") => {
                return Err(format!(
                    "'{other}' is not a flag of 'specula audit' (takes: <asset>, --profile universal|printable|starfield_ce2, --md)"
                ));
            }
            other if asset.is_none() => {
                asset = Some(PathBuf::from(other));
                i += 1;
            }
            _ => return Err("'specula audit' takes one asset file path".to_owned()),
        }
    }
    let asset = asset.ok_or_else(|| "'specula audit' requires an asset path (<asset.(glb|gltf|obj|stl|usda)>)".to_owned())?;
    Ok(AuditCliArgs { asset, profile, markdown })
}

/// Parses `specula sight <asset> --pass <name> --out <dir> [--size 512] [--target <asset>]`.
pub fn parse_sight_args(rest: &[String]) -> Result<SightCliArgs, String> {
    let mut asset: Option<PathBuf> = None;
    let mut pass: Option<String> = None;
    let mut out: Option<PathBuf> = None;
    let mut size: u32 = 512;
    let mut target: Option<PathBuf> = None;
    let mut i = 0;
    while i < rest.len() {
        let w = rest[i].as_str();
        match w {
            "--pass" => {
                let val = rest
                    .get(i + 1)
                    .filter(|v| !v.starts_with("--"))
                    .ok_or("'--pass' needs a diagnostic pass name")?;
                if PassKind::parse(val).is_none() {
                    return Err(format!(
                        "unknown '--pass' '{val}' (expected: turnaround, region_id, pose_strain, silhouette_diff, xray_clearance, symmetry_diff, topo_texel, socket_sweep, distance_strip, diagnostic_board, curvature_zebra, loop_overlay, retopo_diff, seam_audit, lod_diff, contour_mode, surface_continuity, taper_profile)"
                    ));
                }
                pass = Some(val.to_ascii_lowercase());
                i += 2;
            }
            "--out" => {
                let val = rest
                    .get(i + 1)
                    .filter(|v| !v.starts_with("--"))
                    .ok_or("'--out' needs an output folder path")?;
                out = Some(PathBuf::from(val));
                i += 2;
            }
            "--size" => {
                let val = rest
                    .get(i + 1)
                    .filter(|v| !v.starts_with("--"))
                    .ok_or("'--size' needs a pixel size (64..=2048)")?;
                let parsed: u32 = val
                    .parse()
                    .ok()
                    .filter(|&n| (64..=2048).contains(&n))
                    .ok_or_else(|| format!("'--size' must be 64..=2048 (got '{val}')"))?;
                size = parsed;
                i += 2;
            }
            "--target" => {
                let val = rest
                    .get(i + 1)
                    .filter(|v| !v.starts_with("--"))
                    .ok_or("'--target' needs a comparison asset path")?;
                target = Some(PathBuf::from(val));
                i += 2;
            }
            other if other.starts_with("--") => {
                return Err(format!(
                    "'{other}' is not a flag of 'specula sight' (takes: <asset>, --pass NAME, --out DIR, --size N, --target ASSET)"
                ));
            }
            other if asset.is_none() => {
                asset = Some(PathBuf::from(other));
                i += 1;
            }
            _ => return Err("'specula sight' takes one asset file path".to_owned()),
        }
    }
    let asset = asset.ok_or_else(|| "'specula sight' requires an asset path".to_owned())?;
    let pass = pass.ok_or_else(|| "'specula sight' requires --pass <name>".to_owned())?;
    let out = out.ok_or_else(|| "'specula sight' requires --out <dir>".to_owned())?;
    Ok(SightCliArgs { asset, pass, out, size, target })
}

/// Parses `specula export-ir <asset> --format <glb|gltf|obj|stl_bin|stl_ascii|usda> --out <path> [--emit-manifest]`.
pub fn parse_export_ir_args(rest: &[String]) -> Result<ExportIrCliArgs, String> {
    let mut asset: Option<PathBuf> = None;
    let mut format: Option<String> = None;
    let mut out: Option<PathBuf> = None;
    let mut emit_manifest = false;
    let mut i = 0;
    while i < rest.len() {
        let w = rest[i].as_str();
        match w {
            "--emit-manifest" => {
                emit_manifest = true;
                i += 1;
            }
            "--format" => {
                let val = rest
                    .get(i + 1)
                    .filter(|v| !v.starts_with("--"))
                    .ok_or("'--format' needs one of: glb, gltf, obj, stl_bin, stl_ascii, usda")?;
                let lower = val.to_ascii_lowercase();
                if !matches!(lower.as_str(), "glb" | "gltf" | "obj" | "stl" | "stl_bin" | "stl_ascii" | "usda") {
                    return Err(format!(
                        "unknown '--format' '{val}' (expected: glb, gltf, obj, stl_bin, stl_ascii, usda)"
                    ));
                }
                format = Some(lower);
                i += 2;
            }
            "--out" => {
                let val = rest
                    .get(i + 1)
                    .filter(|v| !v.starts_with("--"))
                    .ok_or("'--out' needs an output file path")?;
                out = Some(PathBuf::from(val));
                i += 2;
            }
            other if other.starts_with("--") => {
                return Err(format!(
                    "'{other}' is not a flag of 'specula export-ir' (takes: <asset>, --format glb|gltf|obj|stl_bin|stl_ascii|usda, --out PATH, --emit-manifest)"
                ));
            }
            other if asset.is_none() => {
                asset = Some(PathBuf::from(other));
                i += 1;
            }
            _ => return Err("'specula export-ir' takes one input asset file path".to_owned()),
        }
    }
    let asset = asset.ok_or_else(|| "'specula export-ir' requires an input asset path".to_owned())?;
    let format = format.ok_or_else(|| "'specula export-ir' requires --format <glb|gltf|obj|stl_bin|stl_ascii|usda>".to_owned())?;
    let out = out.ok_or_else(|| "'specula export-ir' requires --out <path>".to_owned())?;
    Ok(ExportIrCliArgs { asset, format, out, emit_manifest })
}

/// Resolves a named CLI audit profile.
pub fn resolve_profile(name: &str) -> Result<AuditProfile, String> {
    match name.trim().to_ascii_lowercase().as_str() {
        "universal" => Ok(AuditProfile::universal()),
        "printable" | "solid_printable" => Ok(AuditProfile::solid_printable()),
        "starfield_ce2" => Ok(AuditProfile::custom("starfield_ce2")
            .max_vertices_per_submesh(65_535)
            .strict_uv_unit_square(true)),
        other => Err(format!(
            "unknown audit profile '{other}' (expected: universal, printable, or starfield_ce2)"
        )),
    }
}

/// Runs `specula audit`.
pub fn run_audit(args: &AuditCliArgs) -> (i32, Json) {
    let profile = match resolve_profile(&args.profile) {
        Ok(p) => p,
        Err(why) => return refusal("invalid_profile", why),
    };
    let (asset, warnings) = match load_asset_ir(&args.asset) {
        Ok(loaded) => loaded,
        Err(why) => return refusal("load_failed", why),
    };
    let report = AuditEngine::audit(&asset, &profile);
    let code = if report.passed { 0 } else { 1 };
    if args.markdown {
        return (code, Json::obj([("markdown", Json::from(report.to_markdown()))]));
    }
    let mut json = report.to_json();
    if !warnings.is_empty() {
        json.set("import_warnings", Json::arr(warnings.iter().map(CodecWarning::to_json)));
    }
    (code, json)
}

/// Runs `specula sight`, writing `<pass>.png` and `<pass>.json` into `--out <dir>`.
pub fn run_sight(args: &SightCliArgs) -> (i32, Json) {
    let Some(kind) = PassKind::parse(&args.pass) else {
        return refusal("invalid_pass", format!("unknown sight pass '{}'", args.pass));
    };
    let (asset, _) = match load_asset_ir(&args.asset) {
        Ok(loaded) => loaded,
        Err(why) => return refusal("load_failed", why),
    };
    let target_asset = match &args.target {
        Some(p) => match load_asset_ir(p) {
            Ok((a, _)) => Some(a),
            Err(why) => return refusal("target_load_failed", why),
        },
        None => None,
    };

    let output = run_pass(kind, &asset, args.size, target_asset.as_ref(), None);
    if let Err(e) = disk::book().make_dir(Category::Captures, &args.out, Need::Essential) {
        return refusal("mkdir_failed", format!("{}: {e}", args.out.display()));
    }
    let png_path = args.out.join(format!("{}.png", output.pass));
    let json_path = args.out.join(format!("{}.json", output.pass));
    if let Err(e) = disk::book().write(Category::Captures, "sight_png", &png_path, &output.png_bytes, Need::Essential) {
        return refusal("write_failed", format!("{}: {e}", png_path.display()));
    }
    let pretty_metrics = output.metrics.to_pretty();
    if let Err(e) = disk::book().write(
        Category::Captures,
        "sight_metrics",
        &json_path,
        pretty_metrics.as_bytes(),
        Need::Essential,
    ) {
        return refusal("write_failed", format!("{}: {e}", json_path.display()));
    }

    (
        0,
        Json::obj([
            ("ok", Json::from(true)),
            ("pass", Json::from(output.pass.as_str())),
            ("width", Json::from(output.width)),
            ("height", Json::from(output.height)),
            ("png", Json::from(png_path.to_string_lossy().as_ref())),
            ("png_bytes", Json::from(output.png_bytes.len())),
            ("metrics_json", Json::from(json_path.to_string_lossy().as_ref())),
            ("metrics", output.metrics),
        ]),
    )
}

/// Runs `specula export-ir`, converting via `AssetIR`, executing the round-trip audit gate, and
/// writing the output payload (+ sidecars + optional `specula.mod_manifest.v1` sidecar).
pub fn run_export_ir(args: &ExportIrCliArgs) -> (i32, Json) {
    let registry = match build_default_codec_registry() {
        Ok(r) => r,
        Err(e) => return refusal("registry_error", e.to_string()),
    };
    let (asset, _) = match load_asset_ir(&args.asset) {
        Ok(loaded) => loaded,
        Err(why) => return refusal("load_failed", why),
    };

    let (export_codec_id, import_codec_id) = match args.format.as_str() {
        "glb" => ("glb", "glb"),
        "gltf" => ("gltf", "gltf"),
        "obj" => ("obj", "obj"),
        "stl" | "stl_bin" => ("stl", "stl"),
        "stl_ascii" => ("stl_ascii", "stl"),
        "usda" => ("usda", "usda"),
        other => return refusal("unsupported_format", format!("unsupported export format '{other}'")),
    };

    let export_opts = ExportOptions::default();
    let artifact = match registry.export_checked(export_codec_id, &asset, &export_opts) {
        Ok(a) => a,
        Err(e) => return refusal("export_failed", e.to_string()),
    };

    // Round-trip audit gate before writing output to disk.
    let reimported = match registry.import_checked(
        import_codec_id,
        &artifact.primary_bytes,
        &artifact.sidecars,
        &ImportOptions::default(),
    ) {
        Ok(outcome) => outcome.asset,
        Err(e) => return refusal("roundtrip_import_failed", e.to_string()),
    };
    let caps = registry
        .exporter(export_codec_id)
        .map(|e| e.capabilities())
        .expect("registered exporter");
    let projected_src = project_ir_for_capabilities(&asset, &caps);
    let tol = tolerance_for_format(export_codec_id);
    let rt_diff = RoundTripDiff::compare(&projected_src, &reimported, &tol);
    let audit = AuditEngine::audit(&reimported, &AuditProfile::universal());

    if !rt_diff.passed || !audit.passed {
        return (
            1,
            Json::obj([
                ("ok", Json::from(false)),
                ("error", Json::from("roundtrip_gate_failed")),
                ("format", Json::from(args.format.as_str())),
                ("roundtrip", rt_diff.to_json()),
                ("audit", audit.to_json()),
            ]),
        );
    }

    let parent = args.out.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
    if let Err(e) = disk::book().make_dir(Category::Project, parent, Need::Essential) {
        return refusal("mkdir_failed", format!("{}: {e}", parent.display()));
    }
    if let Err(e) = disk::book().write(Category::Project, "export_ir", &args.out, &artifact.primary_bytes, Need::Essential) {
        return refusal("write_failed", format!("{}: {e}", args.out.display()));
    }

    let mut sidecar_paths = Vec::new();
    for (rel, bytes) in &artifact.sidecars {
        if let Err(e) = validate_sidecar_path(rel) {
            return refusal("invalid_sidecar", e.to_string());
        }
        let dst = parent.join(rel);
        if let Some(sp) = dst.parent() {
            if let Err(e) = disk::book().make_dir(Category::Project, sp, Need::Essential) {
                return refusal("mkdir_failed", format!("{}: {e}", sp.display()));
            }
        }
        if let Err(e) = disk::book().write(Category::Project, "export_ir_sidecar", &dst, bytes, Need::Essential) {
            return refusal("write_failed", format!("{}: {e}", dst.display()));
        }
        sidecar_paths.push(dst.to_string_lossy().into_owned());
    }

    let mut manifest_path_out: Option<String> = None;
    let mut manifest_json_out: Option<Json> = None;
    if args.emit_manifest {
        let mut export_paths = BTreeMap::new();
        export_paths.insert(
            args.format.clone(),
            args.out.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        );
        let manifest = AssetManifest::from_ir_and_audit(&asset, &audit, export_paths, BTreeMap::new());
        let stem = args.out.file_stem().and_then(|s| s.to_str()).unwrap_or("asset");
        let mpath = parent.join(format!("{stem}.manifest.json"));
        let mtext = manifest.to_json_pretty();
        if let Err(e) = disk::book().write(Category::Project, "export_ir_manifest", &mpath, mtext.as_bytes(), Need::Essential) {
            return refusal("write_failed", format!("{}: {e}", mpath.display()));
        }
        manifest_path_out = Some(mpath.to_string_lossy().into_owned());
        manifest_json_out = Some(manifest.to_json());
    }

    let mut out_json = Json::obj([
        ("ok", Json::from(true)),
        ("format", Json::from(args.format.as_str())),
        ("out", Json::from(args.out.to_string_lossy().as_ref())),
        ("bytes", Json::from(artifact.primary_bytes.len())),
        ("sidecars", Json::arr(sidecar_paths.iter().map(|s| Json::from(s.as_str())))),
        ("roundtrip", rt_diff.to_json()),
        ("audit_passed", Json::from(audit.passed)),
    ]);
    if let (Some(mp), Some(mj)) = (manifest_path_out, manifest_json_out) {
        out_json.set("manifest_path", Json::from(mp.as_str()));
        out_json.set("manifest", mj);
    }
    (0, out_json)
}

/// Loads any `.glb`, `.gltf`, `.obj`, `.stl`, or `.usda` file into a canonical [`AssetIR`], safely reading
/// adjacent `.bin` / `.mtl` sidecars within `CodecLimits::default()`.
pub fn load_asset_ir(path: &Path) -> Result<(AssetIR, Vec<CodecWarning>), String> {
    let limits = CodecLimits::default();
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .ok_or_else(|| format!("{}: asset path must have an extension (.glb, .gltf, .obj, .stl, or .usda)", path.display()))?;

    let format_id = match ext.as_str() {
        "glb" => "glb",
        "gltf" => "gltf",
        "obj" => "obj",
        "stl" => "stl",
        "usda" => "usda",
        other => return Err(format!("{}: unsupported asset extension '.{other}' (expected .glb, .gltf, .obj, .stl, or .usda)", path.display())),
    };

    let primary = read_bounded(path, limits.max_input_bytes)?;
    let sidecars = collect_sidecars(path, format_id, &primary, &limits)?;
    let registry = build_default_codec_registry().map_err(|e| e.to_string())?;
    let outcome = registry
        .import_checked(format_id, &primary, &sidecars, &ImportOptions::default())
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let mut asset = outcome.asset;
    if asset.id.is_empty() || asset.id == "asset" || asset.id == "gltf_asset" {
        if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
            asset.id = stem.to_owned();
        }
    }
    Ok((asset, outcome.warnings))
}

pub(crate) fn read_bounded(path: &Path, max_bytes: u64) -> Result<Vec<u8>, String> {
    let f = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut buf = Vec::new();
    f.take(max_bytes.saturating_add(1))
        .read_to_end(&mut buf)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    if (buf.len() as u64) > max_bytes {
        return Err(format!("{}: file exceeds max input size {max_bytes} bytes", path.display()));
    }
    Ok(buf)
}

fn collect_sidecars(
    path: &Path,
    format_id: &str,
    primary: &[u8],
    limits: &CodecLimits,
) -> Result<BTreeMap<String, Vec<u8>>, String> {
    let mut map = BTreeMap::new();
    let Some(parent) = path.parent() else { return Ok(map) };
    let mut refs: Vec<String> = Vec::new();
    if format_id == "obj" {
        if let Ok(text) = std::str::from_utf8(primary) {
            for line in text.lines() {
                let t = line.trim();
                if let Some(rest) = t.strip_prefix("mtllib ") {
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
        if validate_sidecar_path(&rel).is_err() {
            continue;
        }
        let full = parent.join(&rel);
        if full.is_file() {
            let bytes = read_bounded(&full, limits.max_input_bytes)?;
            map.insert(rel, bytes);
        }
    }
    Ok(map)
}

pub(crate) fn project_ir_for_capabilities(
    src: &AssetIR,
    caps: &specula_asset_ir::FormatCapabilities,
) -> AssetIR {
    let mut copy = src.clone();
    if !caps.supports_skinning {
        copy.geometry.skin = None;
        copy.skeleton = None;
    }
    if !caps.supports_sockets {
        copy.sockets.clear();
    }
    if caps.max_uv_channels == 0 {
        copy.geometry.uv_channels.clear();
    }
    copy
}

pub(crate) fn tolerance_for_format(codec_id: &str) -> FormatTolerance {
    match codec_id {
        "glb" | "gltf" | "usda" => FormatTolerance::strict(),
        "obj" => FormatTolerance {
            max_vertex_count_delta: usize::MAX,
            max_triangle_count_delta: 0,
            max_aabb_drift_m: 1e-3,
            max_position_drift_m: 1e-3,
            max_normal_angle_deg: 2.0,
            max_uv_drift: 1e-3,
            max_socket_pos_drift_mm: 1e6,
            max_socket_rot_drift_deg: 360.0,
            max_skin_weight_sum_drift: 2.0,
            require_exact_submesh_count: false,
            require_exact_socket_names: false,
        },
        _ => FormatTolerance {
            max_vertex_count_delta: usize::MAX,
            max_triangle_count_delta: 0,
            max_aabb_drift_m: 1e-3,
            max_position_drift_m: 1e-3,
            max_normal_angle_deg: 180.0,
            max_uv_drift: 1.0,
            max_socket_pos_drift_mm: 1e6,
            max_socket_rot_drift_deg: 360.0,
            max_skin_weight_sum_drift: 2.0,
            require_exact_submesh_count: false,
            require_exact_socket_names: false,
        },
    }
}
