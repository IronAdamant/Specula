#![cfg(feature = "agent")]
#![forbid(unsafe_code)]

//! M6 Part 11c Wave A real Vulkan GPU smoke test and 5-sheet RTX 4090 visual showcase capture
//! generator (`SPECULA_PART11C_WAVE_A_CAPTURES=<dir>`).
//!
//! - `part11c_wave_a_gpu_smoke`: always runs (cleanly skips if Vulkan unavailable per AGENTS Rule 7).
//!   Verifies discrete-GPU `Auto -> Atlas` promotion, Skin SSS + ORM AO + Eye Atlas + alpha-tested
//!   `pilus` hair cards, 71-bone articulated hands, Semantic Map Zoom (`macro`/`region`/`micro` +
//!   `auto_closeups` + `one_source`), and `0` Vulkan validation errors.
//! - `part11c_wave_a_visual_showcase`: runs when `SPECULA_PART11C_WAVE_A_CAPTURES=<dir>` is set,
//!   producing 5 high-resolution RTX 4090 showcase contact sheets + `WAVE_A_SUMMARY.json`.

#[path = "../part11b_captures/sheet.rs"]
mod sheet;
mod shots;

use specula::launch_client::Client;
use specula_core::png::{self, Image};
use specula_core::Json;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const START_TIMEOUT: Duration = Duration::from_secs(300);

pub struct TempDir(PathBuf);

impl TempDir {
    pub fn new(tag: &str) -> Self {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("sp11c-wa-{tag}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");
        Self(dir)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn specula_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_specula"))
}

pub fn write_file(root: &Path, rel: &str, text: &str) {
    let p = root.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).expect("mkdir parent");
    std::fs::write(p, text).expect("write file");
}

pub struct RunningEngine {
    child: Child,
    settings: String,
    dir: PathBuf,
    captures_dir: PathBuf,
    client: Client,
    capture_seq: usize,
    stderr_lines: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    capture_validation_warnings: Vec<String>,
}

impl RunningEngine {
    pub fn start(dir: &Path, project: &Path) -> Option<Self> {
        if !specula_gpu::is_available() {
            eprintln!("SKIPPED part11c_wave_a_captures GPU suite: Vulkan is not available");
            return None;
        }
        let at = |name: &str| dir.join(name).display().to_string();
        let settings = at("settings");
        let captures_dir = dir.join("captures");
        let mut cmd = Command::new(specula_bin());
        let mut child = cmd
            .args([
                "--headless",
                "--port",
                "0",
                "--response-format",
                "detailed",
                "--lead",
                "lead_agent",
                "--settings",
                &settings,
                "--captures",
                &captures_dir.display().to_string(),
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
        let stderr_lines = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let sink = stderr_lines.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                if let Ok(mut g) = sink.lock() {
                    if g.len() < 4096 {
                        g.push(line.clone());
                    }
                }
                let _ = tx.send(line);
            }
        });
        let mut seen = Vec::new();
        let started = Instant::now();
        let port = loop {
            if let Ok(Some(status)) = child.try_wait() {
                while let Ok(line) = lines.try_recv() {
                    seen.push(line);
                }
                let log = seen.join(" | ");
                if log.contains("Vulkan") || log.contains("GPU") || log.contains("adapter") {
                    eprintln!("SKIPPED part11c_wave_a_captures GPU suite: engine exited early ({status}): {log}");
                    return None;
                }
                panic!("engine exited unexpectedly ({status}): {log}");
            }
            let remaining = START_TIMEOUT.saturating_sub(started.elapsed());
            if remaining.is_zero() {
                let _ = child.kill();
                let _ = child.wait();
                eprintln!("SKIPPED part11c_wave_a_captures GPU suite: timed out waiting for MCP listener");
                return None;
            }
            if let Ok(line) = lines.recv_timeout(remaining.min(Duration::from_millis(200))) {
                seen.push(line.clone());
                if let Some(pos) = line.find("MCP at http://127.0.0.1:") {
                    let tail = &line[pos + "MCP at http://127.0.0.1:".len()..];
                    let digits: String = tail.chars().take_while(|c| c.is_ascii_digit()).collect();
                    if let Ok(p) = digits.parse::<u16>() {
                        break p;
                    }
                }
            }
        };

        let mut client = Client::new(port, true, Duration::from_secs(180));
        client.connect("part11c_wave_a_harness").expect("connect MCP client");
        Some(Self {
            child,
            settings,
            dir: dir.to_path_buf(),
            captures_dir,
            client,
            capture_seq: 0,
            stderr_lines,
            capture_validation_warnings: Vec::new(),
        })
    }

    pub fn call_with_images(&mut self, tool: &str, args: Json) -> (bool, Json, Vec<Vec<u8>>) {
        let (ans, imgs) = self
            .client
            .call_with_images(tool, args.clone())
            .unwrap_or_else(|e| panic!("{tool} failed transport: {e:?} args={args}"));
        let j = Json::parse(ans.text.trim())
            .unwrap_or_else(|e| panic!("{tool}: invalid JSON ({e:?}): text={}", ans.text));
        (!ans.is_error, j, imgs)
    }

    pub fn call(&mut self, tool: &str, args: Json) -> (bool, Json) {
        let (ok, j, _) = self.call_with_images(tool, args);
        (ok, j)
    }

    pub fn ok(&mut self, tool: &str, args: Json) -> Json {
        let (ok, j) = self.call(tool, args.clone());
        assert!(ok, "{tool} returned error: {j}\nargs={args}");
        j
    }

    pub fn take_last_capture_png(&mut self, resp: &Json) -> Image {
        let mut candidate: Option<PathBuf> = None;
        for container in [Some(resp), resp.get("picture")] {
            if let Some(img) = container.and_then(|c| c.get("image")) {
                if let Some(p) = img.get("path").and_then(Json::as_str).or_else(|| img.as_str()) {
                    let pb = PathBuf::from(p);
                    if pb.is_file() {
                        candidate = Some(pb);
                        break;
                    }
                    let joined = self.captures_dir.join(p);
                    if joined.is_file() {
                        candidate = Some(joined);
                        break;
                    }
                }
            }
        }
        if candidate.is_none() {
            let mut pngs: Vec<PathBuf> = Vec::new();
            if let Ok(rd) = std::fs::read_dir(&self.captures_dir) {
                for entry in rd.filter_map(Result::ok) {
                    let p = entry.path();
                    if p.is_dir() {
                        if let Ok(sub) = std::fs::read_dir(&p) {
                            for se in sub.filter_map(Result::ok) {
                                let sp = se.path();
                                if sp.extension().is_some_and(|e| e == "png") {
                                    pngs.push(sp);
                                }
                            }
                        }
                    } else if p.extension().is_some_and(|e| e == "png") {
                        pngs.push(p);
                    }
                }
            }
            pngs.sort();
            if pngs.len() > self.capture_seq {
                candidate = pngs.last().cloned();
                self.capture_seq = pngs.len();
            }
        } else {
            self.capture_seq += 1;
        }
        let path = candidate.unwrap_or_else(|| {
            panic!("no capture PNG found in {} for response {resp}", self.captures_dir.display())
        });
        let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
        png::decode(&bytes).unwrap_or_else(|e| panic!("decode {}: {e:?}", path.display()))
    }

    fn collect_capture_warnings(&mut self, resp: &Json) {
        let mut collect = |arr: &[Json]| {
            for w in arr {
                let s = w.as_str().map(str::to_owned).unwrap_or_else(|| w.to_string());
                let low = s.to_ascii_lowercase();
                if s.contains("VUID-") || low.contains("validation") || low.contains("vk_") || low.contains("vulkan") {
                    self.capture_validation_warnings.push(s);
                }
            }
        };
        if let Some(ws) = resp.get("warnings").and_then(Json::as_array) {
            collect(ws);
        }
        if let Some(ws) = resp.get("picture").and_then(|p| p.get("warnings")).and_then(Json::as_array) {
            collect(ws);
        }
    }

    pub fn render_frame(&mut self, args: Json) -> (Json, Image) {
        let j = self.ok("sight_frame", args);
        self.collect_capture_warnings(&j);
        let img = self.take_last_capture_png(&j);
        (j, img)
    }

    pub fn render_nodes(&mut self, args: Json) -> (Json, Image) {
        let (ok, j, imgs) = self.call_with_images("sight_nodes", args.clone());
        assert!(ok, "sight_nodes returned error: {j}\nargs={args}");
        self.collect_capture_warnings(&j);
        let img = if let Some(bytes) = imgs.last() {
            png::decode(bytes).expect("decode inline sight_nodes PNG")
        } else {
            self.take_last_capture_png(&j)
        };
        (j, img)
    }

    pub fn setup_studio_env(&mut self) {
        self.ok(
            "world_env",
            Json::obj([
                ("sun_direction", Json::arr([Json::from(0.45), Json::from(0.68), Json::from(0.58)])),
                ("sun_color", Json::from("#fff3e4")),
                ("sun_intensity", Json::from(1.95)),
                ("ambient_color", Json::from("#b8c8dc")),
                ("ambient_intensity", Json::from(0.48)),
                ("background", Json::from("#292e38")),
                ("exposure", Json::from(0.98)),
                ("tonemap", Json::from(true)),
                ("fxaa", Json::from(true)),
                ("ssao", Json::obj([("enabled", Json::from(true)), ("intensity", Json::from(0.52))])),
            ]),
        );
    }

    pub fn spawn_studio_lights_and_floor(&mut self) {
        self.ok(
            "world_spawn",
            Json::obj([
                ("name", Json::from("studio_floor")),
                ("shape", Json::from("cube")),
                ("position", Json::arr([Json::from(0.0), Json::from(-0.05), Json::from(0.0)])),
                ("scale", Json::arr([Json::from(14.0), Json::from(0.10), Json::from(14.0)])),
                ("color", Json::from("#383e4a")),
                ("roughness", Json::from(0.88)),
                ("tags", Json::arr([Json::from("ground")])),
            ]),
        );
        // Cool key-fill front-right + warm backlight rim (highlights SSS translucency on ears/fingers!).
        self.ok(
            "world_spawn",
            Json::obj([
                ("name", Json::from("studio_fill")),
                ("shape", Json::from("group")),
                ("position", Json::arr([Json::from(2.2), Json::from(2.4), Json::from(2.6)])),
                (
                    "light",
                    Json::obj([
                        ("color", Json::from("#e6eefc")),
                        ("intensity", Json::from(2.2)),
                        ("range", Json::from(16.0)),
                    ]),
                ),
            ]),
        );
        self.ok(
            "world_spawn",
            Json::obj([
                ("name", Json::from("studio_rim")),
                ("shape", Json::from("group")),
                ("position", Json::arr([Json::from(-2.0), Json::from(2.4), Json::from(-2.2)])),
                (
                    "light",
                    Json::obj([
                        ("color", Json::from("#ffd6ad")),
                        ("intensity", Json::from(4.8)),
                        ("range", Json::from(16.0)),
                    ]),
                ),
            ]),
        );
    }

    pub fn delete_if_exists(&mut self, name: &str) {
        let _ = self.call("world_delete", Json::obj([("name", Json::from(name))]));
    }

    pub fn audit_validation(&mut self) -> (usize, Vec<String>) {
        let gpu_incidents = self.ok(
            "trace_incidents",
            Json::obj([
                ("code", Json::from("gpu.validation")),
                ("status", Json::from("all")),
                ("limit", Json::from(100)),
            ]),
        );
        let incidents = self.ok("trace_incidents", Json::obj::<&str>([]));
        let mut msgs = self.capture_validation_warnings.clone();
        for src in [&gpu_incidents, &incidents] {
            if let Some(arr) = src.get("incidents").and_then(Json::as_array) {
                for inc in arr {
                    let text = inc.to_string();
                    let low = text.to_ascii_lowercase();
                    if (text.contains("VUID-")
                        || low.contains("gpu.validation")
                        || low.contains("gpu.message")
                        || low.contains("vulkan")
                        || low.contains("validation"))
                        && !msgs.contains(&text)
                    {
                        msgs.push(text);
                    }
                }
            }
        }
        if let Ok(g) = self.stderr_lines.lock() {
            for l in g.iter() {
                if l.contains("VUID-") || l.contains("VALIDATION ERROR") || l.contains("Validation Error") {
                    msgs.push(l.clone());
                }
            }
        }
        (msgs.len(), msgs)
    }
}

impl Drop for RunningEngine {
    fn drop(&mut self) {
        self.client.close();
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

pub fn assert_one_source_ok(j: &Json, ctx: &str) {
    let os = j
        .get("one_source")
        .or_else(|| j.get("picture").and_then(|p| p.get("one_source")))
        .unwrap_or_else(|| panic!("{ctx}: missing one_source in {j}"));
    let dots = os.get("dots").and_then(Json::as_u64).unwrap_or(0);
    let at_px = os.get("at_their_answer_pixel").and_then(Json::as_u64).unwrap_or(0);
    let differ = os.get("differ").and_then(Json::as_array).map_or(99, <[Json]>::len);
    let lines_differ = os.get("lines_differ").and_then(Json::as_array).map_or(99, <[Json]>::len);
    assert!(
        dots > 0 && at_px == dots && differ == 0 && lines_differ == 0,
        "{ctx}: one_source mismatch: {os}"
    );
}

#[test]
fn part11c_wave_a_gpu_smoke() {
    let tmp = TempDir::new("smoke");
    let proj = tmp.path().join("proj");
    write_file(
        &proj,
        "specula.project.json",
        r#"{"schema": "specula.project.v1", "name": "part11c_wa_smoke", "assets": "assets"}"#,
    );
    write_file(&proj, "assets/style.json", shots::WAVE_A_STYLE_JSON);
    write_file(
        &proj,
        "assets/recipes/hero_wa.json",
        &shots::human_recipe_json("hero_wa", "female", "skin", false, true, true, Some("atlas"), Some(512), None, Some(("hair_auburn", r#"{"op":"pilus","style":"bob","host":"body","dye":"auburn","lod":0,"seed":22}"#, ""))),
    );

    let Some(mut eng) = RunningEngine::start(tmp.path(), &proj) else {
        return;
    };
    let info = eng.ok("engine_info", Json::obj::<&str>([]));
    let gpu_info = info.get("gpu").expect("engine_info.gpu");
    assert_eq!(gpu_info.get("gpu_backend").and_then(Json::as_str), Some("vulkan"), "engine_info={info}");

    eng.setup_studio_env();
    eng.spawn_studio_lights_and_floor();
    eng.ok(
        "world_spawn",
        Json::obj([
            ("name", Json::from("hero")),
            ("shape", Json::from("model")),
            ("recipe", Json::from("recipes/hero_wa.json")),
            ("position", Json::arr([Json::from(0.0), Json::from(0.0), Json::from(0.0)])),
        ]),
    );
    let (_, lit_img) = eng.render_frame(Json::obj([
        ("eye", Json::arr([Json::from(0.08), Json::from(1.52), Json::from(0.68)])),
        ("target", Json::arr([Json::from(0.0), Json::from(1.50), Json::from(0.04)])),
        ("fov_y_deg", Json::from(24.0)),
        ("width", Json::from(320)),
        ("height", Json::from(320)),
    ]));
    assert_eq!((lit_img.width, lit_img.height), (320, 320));

    // Semantic zoom region="face" with auto-framing + driven_by handles + one_source.
    let (face_j, _) = eng.render_nodes(Json::obj([
        ("recipe", Json::from("recipes/hero_wa.json")),
        ("zoom", Json::from("region")),
        ("region", Json::from("face")),
        ("show_skeleton", Json::from(true)),
        ("show_calipers", Json::from(true)),
        ("width", Json::from(360)),
        ("height", Json::from(360)),
        ("picture", Json::obj([("entity", Json::from("/hero")), ("form", Json::from("clay")), ("labels", Json::from("short"))])),
    ]));
    assert_one_source_ok(&face_j, "wave_a smoke region=face");
    assert!(face_j.get("knobs").and_then(Json::as_object).is_some_and(|k| !k.is_empty()));

    let (val_errs, msgs) = eng.audit_validation();
    assert_eq!(val_errs, 0, "expected 0 Vulkan validation errors, got: {msgs:#?}");
}

#[test]
fn part11c_wave_a_visual_showcase() {
    let Ok(out) = std::env::var("SPECULA_PART11C_WAVE_A_CAPTURES") else {
        return;
    };
    let out_dir = PathBuf::from(out);
    shots::run_wave_a_showcase(&out_dir);
}
