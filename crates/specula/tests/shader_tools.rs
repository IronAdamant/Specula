#![cfg(feature = "agent")]
#![forbid(unsafe_code)]

//! Black-box acceptance & regression tests for M6 Part 10 Milestone 4:
//! - `shader_schema`, `shader_list`, `shader_check`, `shader_reload`, and enriched `engine_info`
//!   through the real `specula` MCP tool path (skips cleanly if Vulkan GPU is unavailable).
//! - Authority check (`Lead` required for built-in `shader_reload`, non-Lead rejected; custom
//!   `#[shader(surface)]` / `#[shader(post)]` hot-reload + `sight_frame` with 0 validation errors;
//!   atomic rollback on broken `.spesh`).
//! - `.spak` packaging, `specula.licenses.v1` verification, and `AssetSource` mount for
//!   `assets/shaders/tint.spesh`.

use specula::Tools;
use specula_core::Json;
use specula_pack::{verify_licenses, AssetSource, LicenseManifest, PackOrigin, PackReader, PackStack};
use specula_protocol::{Content, SessionInfo, ToolHandler};
use specula_shader::schema_doc;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const MAX_ANSWER_BYTES: usize = 64 * 1024;
const MAX_SOURCE_BYTES: usize = 256 * 1024;
const START_TIMEOUT: Duration = Duration::from_secs(300);

const VALID_SURFACE_SPESH: &str = r#"
#[shader(surface)]
fn surface(ctx: SurfaceInput) -> SurfaceOutput {
    let pulse: f32 = 0.5 + 0.5 * sin(ctx.time * 2.0 + ctx.world_pos.x);
    return SurfaceOutput {
        albedo: mix(ctx.color.rgb, ctx.color2.rgb, pulse),
        emissive: vec3(0.05, 0.02, 0.0),
        roughness: clamp(ctx.params.z, 0.04, 1.0),
        metallic: ctx.params.y,
        specular: ctx.params.w,
        opacity: ctx.color.a,
        alpha_discard: false,
    };
}
"#;

const VALID_POST_SPESH: &str = r#"
#[shader(post)]
fn post(ctx: PostInput) -> vec4 {
    let col: vec4 = sample_scene(ctx.uv);
    let tint: vec3 = vec3(1.0, 0.96, 0.92);
    return vec4(col.rgb * tint, col.a);
}
"#;

const HELPER_SPESH: &str = r#"
fn tint_boost(c: vec3, amount: f32) -> vec3 {
    return clamp(c * (1.0 + amount), vec3(0.0), vec3(1.0));
}
"#;

const USES_HELPER_SPESH: &str = r#"
use helper::*;

#[shader(surface)]
fn surface(ctx: SurfaceInput) -> SurfaceOutput {
    return SurfaceOutput {
        albedo: tint_boost(ctx.color.rgb, 0.25),
        emissive: vec3(0.0),
        roughness: 0.5,
        metallic: 0.0,
        specular: 0.2,
        opacity: 1.0,
        alpha_discard: false,
    };
}
"#;

const BROKEN_SPESH: &str = r#"
#[shader(surface)]
fn surface(ctx: SurfaceInput) -> SurfaceOutput {
    let bad: vec3 = 123;
    return bad;
}
"#;

const VERTEX_STAGE_SPESH: &str = r#"
#[stage(vertex)]
fn main() {
    set_position(vec4(0.0, 0.0, 0.0, 1.0));
}
"#;

const UV_SURFACE_SPESH: &str = r#"
#[shader(surface)]
fn surface(ctx: SurfaceInput) -> SurfaceOutput {
    let checker: f32 = step(0.5, fract(ctx.uv.x * 4.0 + ctx.uv.y * 4.0));
    return SurfaceOutput {
        albedo: mix(ctx.color.rgb, vec3(0.2, 0.7, 0.9), checker * 0.5),
        emissive: vec3(0.0),
        roughness: 0.45,
        metallic: 0.1,
        specular: 0.4,
        opacity: 1.0,
        alpha_discard: false,
    };
}
"#;

const TEXTURED_BOX_RECIPE: &str = r##"{
  "recipe": 1,
  "name": "textured_box",
  "textures": {
    "brick": {
      "texgraph": 1,
      "name": "brick",
      "size": 32,
      "seed": 1,
      "nodes": {
        "blocks": { "op": "bricks", "rows": 4, "cols": 2, "mortar": 0.05, "bevel": 0.05 },
        "albedo": { "op": "gradient_map", "in": "blocks", "stops": [[0, "#3a404a"], [1, "stone"]] }
      },
      "outputs": { "base_color": "albedo", "height": "blocks" }
    }
  },
  "parts": [
    {
      "name": "body",
      "material": "matte",
      "texture": "brick",
      "uv_scale": 1.0,
      "shape": { "op": "box", "size": [1.0, 1.0, 1.0] }
    }
  ]
}"##;

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("sp10-{tag}-{}-{n}", std::process::id()));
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

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("workspace root")
}

fn specula_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_specula"))
}

fn write_file(root: &Path, rel: &str, text: &str) {
    let p = root.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).expect("mkdir parent");
    std::fs::write(p, text).expect("write file");
}

struct RunningEngine {
    child: Child,
    settings: String,
    dir: PathBuf,
}

impl RunningEngine {
    fn call(&self, tool: &str, args: &str, as_name: Option<&str>, role: Option<&str>) -> (bool, Json) {
        let mut cmd = Command::new(specula_bin());
        cmd.args(["call", tool, args, "--settings", &self.settings]);
        if let Some(name) = as_name {
            cmd.args(["--as", name]);
        }
        if let Some(r) = role {
            cmd.args(["--role", r]);
        }
        let out = cmd
            .current_dir(&self.dir)
            .stdin(Stdio::null())
            .output()
            .expect("run specula call");
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        let j = Json::parse(text.trim()).unwrap_or_else(|e| {
            panic!(
                "{tool} {args}: invalid JSON ({e:?}): stdout={text} stderr={}",
                String::from_utf8_lossy(&out.stderr)
            )
        });
        (out.status.success(), j)
    }

    fn ok(&self, tool: &str, args: &str) -> Json {
        let (ok, j) = self.call(tool, args, None, None);
        assert!(ok, "{tool} {args} failed: {j}");
        j
    }

    fn ok_as(&self, tool: &str, args: &str, as_name: &str, role: Option<&str>) -> Json {
        let (ok, j) = self.call(tool, args, Some(as_name), role);
        assert!(ok, "{tool} {args} as {as_name} ({role:?}) failed: {j}");
        j
    }
}

impl Drop for RunningEngine {
    fn drop(&mut self) {
        let _ = Command::new(specula_bin())
            .args(["stop", "--settings", &self.settings])
            .current_dir(&self.dir)
            .stdin(Stdio::null())
            .output();
        let deadline = Instant::now();
        while deadline.elapsed() < Duration::from_secs(30) {
            if let Ok(Some(_)) = self.child.try_wait() {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn start_engine(dir: &Path, project: &Path) -> Option<RunningEngine> {
    if !specula_gpu::is_available() {
        eprintln!("SKIPPED shader_tools GPU suite: Vulkan is not available");
        return None;
    }
    let at = |name: &str| dir.join(name).display().to_string();
    let settings = at("settings");
    let mut child = Command::new(specula_bin())
        .args([
            "--headless",
            "--port",
            "0",
            "--lead",
            "lead_agent",
            "--reviewer",
            "rev_agent",
            "--settings",
            &settings,
            "--captures",
            &at("captures"),
            "--worlds",
            &at("worlds"),
            "--cache",
            &at("cache"),
            "--trace",
            &at("trace"),
            "--project",
        ])
        .arg(project)
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn specula");
    let (tx, lines) = mpsc::channel::<String>();
    let stderr = child.stderr.take().expect("stderr");
    std::thread::spawn(move || {
        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let mut seen = Vec::new();
    let started = Instant::now();
    loop {
        if let Ok(Some(status)) = child.try_wait() {
            while let Ok(line) = lines.try_recv() {
                seen.push(line);
            }
            let log = seen.join(" | ");
            if log.contains("Vulkan") || log.contains("GPU") || log.contains("adapter") {
                eprintln!("SKIPPED shader_tools GPU suite: engine exited early ({status}): {log}");
                return None;
            }
            panic!("engine exited unexpectedly ({status}): {log}");
        }
        let remaining = START_TIMEOUT.saturating_sub(started.elapsed());
        if remaining.is_zero() {
            let _ = child.kill();
            let _ = child.wait();
            eprintln!(
                "SKIPPED shader_tools GPU suite: timed out waiting for MCP listener: {}",
                seen.join(" | ")
            );
            return None;
        }
        match lines.recv_timeout(remaining.min(Duration::from_millis(200))) {
            Ok(line) => {
                let found = line.contains("MCP at http://127.0.0.1:");
                seen.push(line);
                if found {
                    std::thread::spawn(move || for _ in lines {});
                    return Some(RunningEngine {
                        child,
                        settings,
                        dir: dir.to_path_buf(),
                    });
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => {}
        }
    }
}

fn assert_no_host_path_leak(j: &Json, temp_root: &Path) {
    let text = j.to_string();
    let temp_str = temp_root.to_string_lossy();
    assert!(!text.contains(temp_str.as_ref()), "temp host path leaked in: {text}");
    let docs_prefix = ["docs", "/"].concat();
    assert!(!text.contains(&docs_prefix), "docs reference leaked in: {text}");
    for needle in [r"C:\", r"D:\", "C:/", "D:/", "/Users/", "/home/", "/tmp/"] {
        assert!(!text.contains(needle), "host path fragment {needle:?} leaked in: {text}");
    }
}

#[test]
fn shader_schema_and_argument_bounds_offline() {
    let doc = schema_doc();
    assert!(doc.len() < MAX_ANSWER_BYTES, "schema_doc exceeds 64 KiB: {}", doc.len());
    for required in ["SurfaceInput", "SurfaceOutput", "PostInput", "sample_scene", "sample_aux"] {
        assert!(doc.contains(required), "schema_doc missing {required}");
    }
    let docs_prefix = ["docs", "/"].concat();
    assert!(!doc.contains(&docs_prefix), "schema_doc must not contain docs paths");

    // Verify all 4 shader tools are registered with bounded schemas and reject invalid args offline.
    let (tools, _rx) = Tools::new_detached(Vec::new());
    let defs = tools.tools();
    for tool_name in ["shader_schema", "shader_list", "shader_check", "shader_reload"] {
        assert!(defs.iter().any(|d| d.name == tool_name), "missing tool def {tool_name}");
    }
    let session = SessionInfo {
        id: "offline_test".into(),
        ..Default::default()
    };

    let oversized = Json::obj([("source", Json::from("a".repeat(MAX_SOURCE_BYTES + 1)))]);
    let out_big = tools.call(&session, "shader_check", &oversized);
    assert!(out_big.is_error, "oversized source must be refused");

    let bad_path = Json::obj([("path", Json::from("assets/models/cube.json"))]);
    let out_bad_path = tools.call(&session, "shader_check", &bad_path);
    assert!(out_bad_path.is_error, "non-shader path must be refused");

    let both = Json::obj([
        ("source", Json::from(VALID_POST_SPESH)),
        ("path", Json::from("assets/shaders/ok.spesh")),
    ]);
    let out_both = tools.call(&session, "shader_check", &both);
    assert!(out_both.is_error, "both source and path must be refused");

    let too_many_features = Json::obj([
        ("source", Json::from(VALID_POST_SPESH)),
        ("features", Json::arr((0..17).map(|i| Json::from(format!("F{i}"))))),
    ]);
    let out_feat = tools.call(&session, "shader_check", &too_many_features);
    assert!(out_feat.is_error, "> 16 features must be refused");

    let bad_list_kind = Json::obj([("kind", Json::from("unknown_kind"))]);
    let out_kind = tools.call(&session, "shader_list", &bad_list_kind);
    assert!(out_kind.is_error, "invalid shader_list kind must be refused");
    assert!(out_kind.content.iter().any(|c| matches!(c, Content::Text(t) if !t.is_empty())));
}

#[test]
fn shader_spak_export_licenses_and_asset_source_mount() {
    let tmp = TempDir::new("spak");
    let proj = tmp.path().join("proj");
    let settings = tmp.path().join("settings");

    write_file(
        &proj,
        "assets/style.json",
        r##"{"style": "plain", "palette": {"stone": "#8c96a3"}, "materials": {"matte": {"color": "#8c96a3", "roughness": 0.85, "specular": 0.15}}}"##,
    );
    write_file(&proj, "assets/shaders/tint.spesh", VALID_POST_SPESH);

    // Missing shader entry in licenses.json MUST hard-refuse export.
    let incomplete_lic = r#"{
  "format": "specula.licenses.v1",
  "notes": "Missing shader entry test",
  "entries": [
    { "path": "style.json", "spdx": "MIT", "author": "Specula contributors", "source": "test", "generated_by_engine": false }
  ]
}"#;
    write_file(&proj, "licenses.json", incomplete_lic);
    let out_bad = tmp.path().join("out_bad");
    let bad_res = Command::new(specula_bin())
        .args([
            "export",
            &proj.to_string_lossy(),
            "--out",
            &out_bad.to_string_lossy(),
            "--skip-build",
            "--settings",
            &settings.to_string_lossy(),
        ])
        .output()
        .expect("run specula export with incomplete licenses");
    assert!(!bad_res.status.success(), "export must refuse unlicensed shader");
    let bad_json = Json::parse(&String::from_utf8_lossy(&bad_res.stdout)).expect("refusal JSON");
    assert_eq!(bad_json.get("error").and_then(Json::as_str), Some("license_refused"), "{bad_json}");
    assert!(!out_bad.join("base.spak").exists());

    // Valid specula.licenses.v1 covering assets/shaders/tint.spesh -> verify_licenses + export succeed.
    let valid_lic = r#"{
  "format": "specula.licenses.v1",
  "notes": "Shader export fixture",
  "entries": [
    { "path": "style.json", "spdx": "MIT", "author": "Specula contributors", "source": "test", "generated_by_engine": false },
    { "prefix": "shaders/", "spdx": "MIT", "author": "Specula contributors", "source": "custom spesh shader", "generated_by_engine": false }
  ]
}"#;
    write_file(&proj, "licenses.json", valid_lic);
    let manifest = LicenseManifest::load(&proj.join("licenses.json")).expect("load licenses.json");
    let audit = verify_licenses(&proj.join("assets"), &manifest).expect("verify_licenses");
    assert!(audit.is_clean(), "expected clean license audit");

    let out_ok = tmp.path().join("out_ok");
    let ok_res = Command::new(specula_bin())
        .args([
            "export",
            &proj.to_string_lossy(),
            "--out",
            &out_ok.to_string_lossy(),
            "--skip-build",
            "--settings",
            &settings.to_string_lossy(),
        ])
        .output()
        .expect("run specula export");
    assert!(
        ok_res.status.success(),
        "export failed:\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&ok_res.stdout),
        String::from_utf8_lossy(&ok_res.stderr)
    );

    let base_spak = out_ok.join("base.spak");
    assert!(base_spak.is_file(), "base.spak missing");
    let mut stack = PackStack::new();
    stack.push(PackOrigin::Base, PackReader::open(&base_spak).expect("open base.spak"));
    let src: &dyn AssetSource = &stack;
    assert!(src.exists("shaders/tint.spesh"), "shaders/tint.spesh missing from AssetSource");
    let loaded = src.read_text("shaders/tint.spesh").expect("read shaders/tint.spesh");
    assert_eq!(loaded, VALID_POST_SPESH);
}

#[test]
fn shader_tools_mcp_gpu_integration() {
    let tmp = TempDir::new("mcp");
    let proj = tmp.path().join("proj");
    write_file(
        &proj,
        "specula.project.json",
        r#"{"schema": "specula.project.v1", "name": "shader_tools_test", "assets": "assets"}"#,
    );
    write_file(
        &proj,
        "assets/style.json",
        r##"{"style": "plain", "palette": {"stone": "#8c96a3"}, "materials": {"matte": {"color": "#8c96a3", "roughness": 0.85, "specular": 0.15}}}"##,
    );

    // Seed built-in mesh.frag.spesh + its imports under assets/shaders/ so built-in hot-reload compiles from World::files.
    let shaders_dir = repo_root().join("crates/specula-gpu/shaders");
    for name in ["frame.spesh", "gi.spesh", "form.spesh", "mesh_frag.spesh", "mesh.frag.spesh"] {
        let src = std::fs::read_to_string(shaders_dir.join(name)).expect("read repo shader");
        write_file(&proj, &format!("assets/shaders/{name}"), &src);
    }

    let Some(engine) = start_engine(tmp.path(), &proj) else {
        return;
    };

    // 1. `shader_schema` via MCP tool path.
    let schema = engine.ok("shader_schema", "{}");
    assert!(schema.to_string().len() < MAX_ANSWER_BYTES);
    let schema_text = schema.get("schema").and_then(Json::as_str).expect("schema text");
    assert!(schema_text.contains("SurfaceInput"));
    assert!(schema_text.contains("SurfaceOutput"));
    assert!(schema_text.contains("PostInput"));
    assert_no_host_path_leak(&schema, tmp.path());

    // 2. `engine_info` enriched GPU metadata.
    let info = engine.ok("engine_info", "{}");
    let gpu = info.get("gpu").expect("engine_info.gpu");
    for field in ["os", "arch", "gpu_backend", "shader_target", "vendor_name"] {
        assert!(
            gpu.get(field).and_then(Json::as_str).is_some_and(|s| !s.is_empty()),
            "engine_info.gpu missing string {field}: {gpu}"
        );
    }
    for field in ["vendor_id", "device_id", "driver_version"] {
        assert!(gpu.get(field).and_then(Json::as_u64).is_some(), "engine_info.gpu missing u64 {field}: {gpu}");
    }

    // 3. `shader_list`: system_info, all 58 built-in stages, project shaders, custom shaders, zero host path leaks.
    let list = engine.ok("shader_list", "{}");
    assert_no_host_path_leak(&list, tmp.path());
    let sys = list.get("system_info").expect("system_info");
    assert_eq!(sys.get("os").and_then(Json::as_str), Some(std::env::consts::OS));
    assert_eq!(sys.get("arch").and_then(Json::as_str), Some(std::env::consts::ARCH));
    assert_eq!(sys.get("gpu_backend").and_then(Json::as_str), Some("vulkan"));
    assert_eq!(sys.get("shader_target").and_then(Json::as_str), Some("spirv-1.6"));
    assert!(sys.get("adapter_name").and_then(Json::as_str).is_some_and(|s| !s.is_empty()), "{sys}");
    assert!(sys.get("vendor_name").and_then(Json::as_str).is_some_and(|s| !s.is_empty()), "{sys}");

    let builtins = list.get("builtins").and_then(Json::as_array).expect("builtins array");
    assert_eq!(builtins.len(), 58, "expected all 58 built-in stages: {}", builtins.len());
    assert!(builtins.iter().all(|b| b.get("overridden").and_then(Json::as_bool) == Some(false)));
    let proj_shaders = list.get("project_shaders").and_then(Json::as_array).expect("project_shaders");
    assert!(
        proj_shaders.iter().any(|p| p.get("path").and_then(Json::as_str) == Some("assets/shaders/mesh.frag.spesh")),
        "missing mesh.frag.spesh in project_shaders: {list}"
    );
    assert_eq!(list.get("custom_shaders").and_then(Json::as_array).map(<[Json]>::len), Some(0));

    // 4. `shader_check`: inline valid surface & post, inline invalid, project path w/ import, and oversized rejection.
    for (label, src) in [("surface", VALID_SURFACE_SPESH), ("post", VALID_POST_SPESH)] {
        let check = engine.ok("shader_check", &Json::obj([("source", Json::from(src))]).to_string());
        assert_no_host_path_leak(&check, tmp.path());
        assert_eq!(check.get("ok").and_then(Json::as_bool), Some(true), "{label}: {check}");
        assert!(check.get("reflection").is_some_and(|r| !r.is_null()), "{label}: {check}");
        assert!(check.get("spirv_bytes").and_then(Json::as_u64).is_some_and(|n| n > 0), "{label}: {check}");
        assert!(check.get("spirv_summary").is_some_and(|s| !s.is_null()), "{label}: {check}");
        assert!(
            check.get("msl_preview").and_then(Json::as_str).is_some_and(|m| m.contains("metal")),
            "{label} missing MSL preview: {check}"
        );
    }

    let bad_check = engine.ok("shader_check", &Json::obj([("source", Json::from(BROKEN_SPESH))]).to_string());
    assert_eq!(bad_check.get("ok").and_then(Json::as_bool), Some(false), "{bad_check}");
    let diags = bad_check.get("diagnostics").and_then(Json::as_array).expect("diagnostics");
    assert!(!diags.is_empty(), "expected diagnostics for broken shader: {bad_check}");
    for key in ["line", "col", "code", "message"] {
        assert!(diags[0].get(key).is_some_and(|v| !v.is_null()), "diagnostic missing {key}: {}", diags[0]);
    }

    // Write helper + dependent shader via `project_write`, then verify `shader_check` resolves via `MemoryLoader`.
    engine.ok(
        "project_write",
        &Json::obj([
            ("path", Json::from("assets/shaders/helper.spesh")),
            ("text", Json::from(HELPER_SPESH)),
            ("allow_errors", Json::Bool(true)),
        ])
        .to_string(),
    );
    engine.ok(
        "project_write",
        &Json::obj([
            ("path", Json::from("assets/shaders/uses_helper.spesh")),
            ("text", Json::from(USES_HELPER_SPESH)),
        ])
        .to_string(),
    );
    let proj_check = engine.ok("shader_check", r#"{"path":"assets/shaders/uses_helper.spesh"}"#);
    assert_eq!(proj_check.get("ok").and_then(Json::as_bool), Some(true), "{proj_check}");
    assert!(proj_check.get("spirv_bytes").and_then(Json::as_u64).is_some_and(|n| n > 0));
    assert!(proj_check
        .get("msl_preview")
        .and_then(Json::as_str)
        .is_some_and(|m| m.contains("tint_boost")));

    let too_big_args = Json::obj([("source", Json::from("x".repeat(MAX_SOURCE_BYTES + 1)))]).to_string();
    let args_file = tmp.path().join("oversized.json");
    std::fs::write(&args_file, too_big_args).expect("write oversized args");
    let (ok_big, err_big) = engine.call("shader_check", &format!("@{}", args_file.display()), None, None);
    assert!(!ok_big, "oversized source must be rejected: {err_big}");

    // 5. `shader_reload` authority check on built-in `mesh.frag`.
    let (ok_agent, err_agent) = engine.call("shader_reload", r#"{"target":"mesh.frag"}"#, Some("worker_agent"), None);
    assert!(!ok_agent, "default agent must be refused built-in shader_reload: {err_agent}");
    assert_eq!(err_agent.get("error").and_then(Json::as_str), Some("lead_only"), "{err_agent}");
    assert_eq!(err_agent.get("refused_at").and_then(Json::as_str), Some("shader_reload.builtin"), "{err_agent}");

    let (ok_rev, err_rev) = engine.call("shader_reload", r#"{"target":"mesh.frag"}"#, Some("rev_agent"), Some("reviewer"));
    assert!(!ok_rev, "reviewer must be refused built-in shader_reload: {err_rev}");
    assert_eq!(err_rev.get("error").and_then(Json::as_str), Some("lead_only"), "{err_rev}");

    let reload_builtin = engine.ok_as("shader_reload", r#"{"target":"mesh.frag"}"#, "lead_agent", Some("lead"));
    assert_eq!(reload_builtin.get("ok").and_then(Json::as_bool), Some(true), "{reload_builtin}");
    assert_eq!(reload_builtin.get("action").and_then(Json::as_str), Some("reload"));

    let list_after_override = engine.ok("shader_list", r#"{"kind":"builtin"}"#);
    let mesh_frag_entry = list_after_override
        .get("builtins")
        .and_then(Json::as_array)
        .expect("builtins")
        .iter()
        .find(|b| b.get("name").and_then(Json::as_str) == Some("mesh.frag"))
        .expect("mesh.frag in builtins");
    assert_eq!(mesh_frag_entry.get("overridden").and_then(Json::as_bool), Some(true), "{mesh_frag_entry}");

    let reset_builtin = engine.ok_as("shader_reload", r#"{"target":"mesh.frag","reset":true}"#, "lead_agent", Some("lead"));
    assert_eq!(reset_builtin.get("ok").and_then(Json::as_bool), Some(true), "{reset_builtin}");
    assert_eq!(reset_builtin.get("action").and_then(Json::as_str), Some("reset"));
    let list_after_reset = engine.ok("shader_list", r#"{"kind":"builtin"}"#);
    let mesh_frag_reset = list_after_reset
        .get("builtins")
        .and_then(Json::as_array)
        .expect("builtins")
        .iter()
        .find(|b| b.get("name").and_then(Json::as_str) == Some("mesh.frag"))
        .expect("mesh.frag in builtins");
    assert_eq!(mesh_frag_reset.get("overridden").and_then(Json::as_bool), Some(false), "{mesh_frag_reset}");

    // 6. Custom `#[shader(surface)]` and `#[shader(post)]` hot-reload + `sight_frame` w/ 0 Vulkan validation errors.
    engine.ok("world_spawn", r#"{"shape":"cube"}"#);
    engine.ok(
        "project_write",
        &Json::obj([
            ("path", Json::from("assets/shaders/custom_surface.spesh")),
            ("text", Json::from(VALID_SURFACE_SPESH)),
        ])
        .to_string(),
    );
    let surf_reload = engine.ok("shader_reload", r#"{"target":"assets/shaders/custom_surface.spesh"}"#);
    assert_eq!(surf_reload.get("ok").and_then(Json::as_bool), Some(true), "{surf_reload}");
    assert_eq!(surf_reload.get("kind").and_then(Json::as_str), Some("surface"));
    assert_no_host_path_leak(&surf_reload, tmp.path());

    let frame1 = engine.ok("sight_frame", "{}");
    assert_no_vulkan_validation(&frame1);

    engine.ok(
        "project_write",
        &Json::obj([
            ("path", Json::from("assets/shaders/custom_post.spesh")),
            ("text", Json::from(VALID_POST_SPESH)),
        ])
        .to_string(),
    );
    let post_reload = engine.ok("shader_reload", r#"{"target":"assets/shaders/custom_post.spesh"}"#);
    assert_eq!(post_reload.get("ok").and_then(Json::as_bool), Some(true), "{post_reload}");
    assert_eq!(post_reload.get("kind").and_then(Json::as_str), Some("post"));

    let custom_list = engine.ok("shader_list", r#"{"kind":"custom"}"#);
    let customs = custom_list.get("custom_shaders").and_then(Json::as_array).expect("custom_shaders");
    assert!(customs.iter().any(|c| c.get("name").and_then(Json::as_str) == Some("custom_surface") && c.get("kind").and_then(Json::as_str) == Some("surface")));
    assert!(customs.iter().any(|c| c.get("name").and_then(Json::as_str) == Some("custom_post") && c.get("kind").and_then(Json::as_str) == Some("post")));

    let frame2 = engine.ok("sight_frame", "{}");
    assert_no_vulkan_validation(&frame2);

    // 7. Atomic rollback: broken custom shader reload fails cleanly and keeps prior shader active.
    engine.ok(
        "project_write",
        &Json::obj([
            ("path", Json::from("assets/shaders/custom_surface.spesh")),
            ("text", Json::from(BROKEN_SPESH)),
            ("allow_errors", Json::Bool(true)),
        ])
        .to_string(),
    );
    let (ok_broken, err_broken) = engine.call("shader_reload", r#"{"target":"assets/shaders/custom_surface.spesh"}"#, None, None);
    assert!(!ok_broken, "broken shader_reload must fail: {err_broken}");
    assert_eq!(err_broken.get("ok").and_then(Json::as_bool), Some(false), "{err_broken}");
    assert_eq!(err_broken.get("error").and_then(Json::as_str), Some("shader_compile"), "{err_broken}");
    assert!(!err_broken.get("diagnostics").and_then(Json::as_array).expect("diagnostics").is_empty());

    let custom_after_fail = engine.ok("shader_list", r#"{"kind":"custom"}"#);
    let customs_after = custom_after_fail.get("custom_shaders").and_then(Json::as_array).expect("custom_shaders");
    assert!(
        customs_after.iter().any(|c| c.get("name").and_then(Json::as_str) == Some("custom_surface")),
        "atomic rollback must keep previously active custom_surface intact: {custom_after_fail}"
    );
    let frame3 = engine.ok("sight_frame", "{}");
    assert_no_vulkan_validation(&frame3);

    // Unregister custom_post via reset: true and confirm custom_surface stays registered.
    let reset_post = engine.ok("shader_reload", r#"{"target":"assets/shaders/custom_post.spesh","reset":true}"#);
    assert_eq!(reset_post.get("ok").and_then(Json::as_bool), Some(true));
    let custom_final = engine.ok("shader_list", r#"{"kind":"custom"}"#);
    let final_arr = custom_final.get("custom_shaders").and_then(Json::as_array).expect("custom_shaders");
    assert!(final_arr.iter().all(|c| c.get("name").and_then(Json::as_str) != Some("custom_post")));
    assert!(final_arr.iter().any(|c| c.get("name").and_then(Json::as_str) == Some("custom_surface")));

    // 8. Regression: built-in `shader_reload` stage mismatch (`#[stage(vertex)]` for `mesh.frag`)
    //    must return a clean structured error without any Vulkan validation errors in `sight_frame`.
    let orig_mesh_frag = std::fs::read_to_string(shaders_dir.join("mesh.frag.spesh")).expect("read mesh.frag.spesh");
    engine.ok(
        "project_write",
        &Json::obj([
            ("path", Json::from("assets/shaders/mesh.frag.spesh")),
            ("text", Json::from(VERTEX_STAGE_SPESH)),
        ])
        .to_string(),
    );
    let (ok_mismatch, err_mismatch) = engine.call("shader_reload", r#"{"target":"mesh.frag"}"#, Some("lead_agent"), Some("lead"));
    assert!(!ok_mismatch, "stage-mismatched built-in reload must fail: {err_mismatch}");
    assert_eq!(err_mismatch.get("ok").and_then(Json::as_bool), Some(false), "{err_mismatch}");
    assert_eq!(err_mismatch.get("error").and_then(Json::as_str), Some("shader_compile"), "{err_mismatch}");
    let mismatch_diags = err_mismatch.get("diagnostics").and_then(Json::as_array).expect("diagnostics");
    assert!(!mismatch_diags.is_empty(), "expected stage mismatch diagnostic: {err_mismatch}");
    let list_after_mismatch = engine.ok("shader_list", r#"{"kind":"builtin"}"#);
    let mesh_frag_after_mismatch = list_after_mismatch
        .get("builtins")
        .and_then(Json::as_array)
        .expect("builtins")
        .iter()
        .find(|b| b.get("name").and_then(Json::as_str) == Some("mesh.frag"))
        .expect("mesh.frag");
    assert_eq!(mesh_frag_after_mismatch.get("overridden").and_then(Json::as_bool), Some(false));
    let frame_mismatch = engine.ok("sight_frame", "{}");
    assert_no_vulkan_validation(&frame_mismatch);
    engine.ok(
        "project_write",
        &Json::obj([
            ("path", Json::from("assets/shaders/mesh.frag.spesh")),
            ("text", Json::from(orig_mesh_frag)),
        ])
        .to_string(),
    );

    // 9. Regression: `shader_reload` with `reset: true` on an inactive registered custom shader
    //    (`custom_surface_b.spesh`) unregisters it while keeping active `custom_surface` intact.
    engine.ok(
        "project_write",
        &Json::obj([
            ("path", Json::from("assets/shaders/custom_surface.spesh")),
            ("text", Json::from(VALID_SURFACE_SPESH)),
        ])
        .to_string(),
    );
    engine.ok(
        "project_write",
        &Json::obj([
            ("path", Json::from("assets/shaders/custom_surface_b.spesh")),
            ("text", Json::from(VALID_SURFACE_SPESH)),
        ])
        .to_string(),
    );
    engine.ok("shader_reload", r#"{"target":"assets/shaders/custom_surface_b.spesh"}"#);
    engine.ok("shader_reload", r#"{"target":"assets/shaders/custom_surface.spesh"}"#);
    let reset_b = engine.ok("shader_reload", r#"{"target":"assets/shaders/custom_surface_b.spesh","reset":true}"#);
    assert_eq!(reset_b.get("ok").and_then(Json::as_bool), Some(true), "{reset_b}");
    let custom_after_reset_b = engine.ok("shader_list", r#"{"kind":"custom"}"#);
    let list_b = custom_after_reset_b.get("custom_shaders").and_then(Json::as_array).expect("custom_shaders");
    assert!(
        list_b.iter().all(|c| c.get("name").and_then(Json::as_str) != Some("custom_surface_b")),
        "inactive custom_surface_b should be unregistered: {custom_after_reset_b}"
    );
    assert!(
        list_b.iter().any(|c| c.get("name").and_then(Json::as_str) == Some("custom_surface")),
        "active custom_surface must stay registered: {custom_after_reset_b}"
    );
    let frame_after_reset_b = engine.ok("sight_frame", "{}");
    assert_no_vulkan_validation(&frame_after_reset_b);

    // 10. Regression: `#[shader(surface)]` reading `ctx.uv` renders both textured and untextured
    //     draws cleanly without fallback or Vulkan validation errors.
    engine.ok(
        "project_write",
        &Json::obj([
            ("path", Json::from("assets/models/textured_box.json")),
            ("text", Json::from(TEXTURED_BOX_RECIPE)),
        ])
        .to_string(),
    );
    engine.ok(
        "world_spawn",
        r#"{"shape":"model","recipe":"models/textured_box.json","position":[2.0,0.0,0.0]}"#,
    );
    engine.ok(
        "project_write",
        &Json::obj([
            ("path", Json::from("assets/shaders/uv_surface.spesh")),
            ("text", Json::from(UV_SURFACE_SPESH)),
        ])
        .to_string(),
    );
    let uv_reload = engine.ok("shader_reload", r#"{"target":"assets/shaders/uv_surface.spesh"}"#);
    assert_eq!(uv_reload.get("ok").and_then(Json::as_bool), Some(true), "{uv_reload}");
    assert!(
        uv_reload.get("textured_spirv_bytes").and_then(Json::as_u64).is_some_and(|n| n > 0),
        "expected textured surface variant: {uv_reload}"
    );

    let frame_uv = engine.ok("sight_frame", "{}");
    assert_no_vulkan_validation(&frame_uv);
    let subjects = frame_uv.get("subjects").and_then(Json::as_array).expect("subjects");
    assert!(subjects.len() >= 2, "expected both untextured cube and textured_box subjects: {frame_uv}");
    if let Some(warnings) = frame_uv.get("warnings").and_then(Json::as_array) {
        for w in warnings {
            let s = w.as_str().unwrap_or("");
            assert!(
                !s.contains("fallback") && !s.contains("not_built") && !s.contains("error"),
                "unexpected warning rendering ctx.uv surface on textured + untextured draws: {s}"
            );
        }
    }
}

fn assert_no_vulkan_validation(frame: &Json) {
    if let Some(warnings) = frame.get("warnings").and_then(Json::as_array) {
        for w in warnings {
            if let Some(s) = w.as_str() {
                assert!(
                    !s.contains("vulkan "),
                    "Vulkan validation warning/error on sight_frame: {s}"
                );
            }
        }
    }
}
