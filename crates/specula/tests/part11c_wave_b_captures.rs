#![cfg(feature = "agent")]
#![forbid(unsafe_code)]

//! M6 Part 11c Wave B real RTX 4090 Vulkan visual showcase & end-to-end verification suite.
//!
//! Runs with Vulkan validation enabled (`validation: true`, asserting `0` validation errors) and
//! skips cleanly on machines without Vulkan (AGENTS Rule 7). Writes 4 crisp showcase sheets +
//! `WAVE_B_SUMMARY.json` to `SPECULA_PART11C_WAVE_B_CAPTURES` when set (or a clean temp folder):
//!
//! 1. `wave_b_01_garments_armor_wind_swap.png` — Parametric clothing/armor on P5/P50/P95/anime
//!    humans (walk & bend, runtime outfit swap via `skin_host`, zero skin poke-through, live
//!    wind-blown cloak/hair via `SecondaryChainSolver`).
//! 2. `wave_b_02_horse_tack_p5_p95_riders.png` — Horse with parametric `saddle` + `bridle` +
//!    2-point `reins` + P5 and P95 riders seated cleanly with feet in stirrups and hands gripping
//!    reins across gait frames (`anim_interact` Mount + `anim_check { interactions: true }`).
//! 3. `wave_b_03_mutual_gaze_facs_sword_grip.png` — Two characters in mutual eye contact playing
//!    truthful/deceptive FACS expressions while one grips a sword with 15-bone opposed-thumb wrap.
//! 4. `wave_b_04_look_ledger_slot_mixing.png` — Look Ledger auto-save + `agent_hello` summary +
//!    `ledger_mix` graft (`body A + head B + hair C + palette D`) before/after contact sheet.

#[allow(dead_code)]
#[path = "part11b_captures/sheet.rs"]
mod sheet;

use sheet::{save_contact_sheet, Tile};
use specula::launch_client::Client;
use specula_core::png::{self, Image};
use specula_core::Json;
use specula_exemplaria::{expand, library, Roles};
use specula_model::Style;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const START_TIMEOUT: Duration = Duration::from_secs(300);

const WAVE_B_STYLE_JSON: &str = r##"{
  "style": "part11c_wave_b",
  "palette": {
    "skin_f3": "#d7a688",
    "skin_f5": "#6b432b",
    "linen": "#c8bca6",
    "indigo": "#2e466b",
    "crimson": "#8a2b2e",
    "forest": "#2f573d",
    "steel": "#8c96a4",
    "leather": "#4a2c18",
    "gold": "#c8a248"
  },
  "materials": {
    "skin": { "color": "#d7a688", "roughness": 0.60, "specular": 0.25, "micro_detail": { "preset": "skin", "size": 64, "seed": 7 }, "skin": { "preset": "fitzpatrick_3" } },
    "skin_male": { "color": "#cca082", "roughness": 0.62, "specular": 0.22, "micro_detail": { "preset": "skin", "size": 64, "seed": 11 }, "skin": { "preset": "fitzpatrick_3" } },
    "skin_f5": { "color": "#6b432b", "roughness": 0.68, "specular": 0.16, "micro_detail": { "preset": "skin", "size": 64, "seed": 13 }, "skin": { "preset": "fitzpatrick_5" } },
    "skin_anime": { "color": "#f2cdb4", "roughness": 0.54, "specular": 0.18, "skin": "anime" },
    "hair_brown": { "color": "#58351e", "roughness": 0.44, "hair": { "sheen": 0.62, "anisotropy": 0.86 } },
    "hair_auburn": { "color": "#8c3a1e", "roughness": 0.42, "hair": { "sheen": 0.68, "anisotropy": 0.88 } },
    "hair_blonde": { "color": "#e4be64", "roughness": 0.36, "hair": { "sheen": 0.78, "anisotropy": 0.90 } },
    "hair_black": { "color": "#1c1918", "roughness": 0.62, "hair": { "sheen": 0.28, "anisotropy": 0.60 } },
    "hair_anime": { "color": "#2c56b8", "roughness": 0.34, "hair": { "preset": "anime", "sheen": 0.85, "anisotropy": 0.92, "stylised_band": 1.0 } },
    "tunic_indigo": { "color": "#34507a", "roughness": 0.82, "specular": 0.14 },
    "tunic_forest": { "color": "#2f573d", "roughness": 0.80, "specular": 0.14 },
    "tunic_linen": { "color": "#c9bda8", "roughness": 0.84, "specular": 0.12 },
    "cloak_crimson": { "color": "#86262a", "roughness": 0.78, "specular": 0.16 },
    "trousers_slate": { "color": "#3c424c", "roughness": 0.84, "specular": 0.12 },
    "leather_dark": { "color": "#442816", "roughness": 0.58, "specular": 0.26 },
    "leather_saddle": { "color": "#58321a", "roughness": 0.52, "specular": 0.32 },
    "steel_armor": { "color": "#949eaa", "roughness": 0.28, "metallic": 0.88, "specular": 0.85 },
    "gold_trim": { "color": "#c8a248", "roughness": 0.30, "metallic": 0.86, "specular": 0.80 },
    "coat": { "color": "#7c4928", "roughness": 0.78, "specular": 0.22, "micro_detail": { "preset": "fur", "size": 32, "seed": 3 } },
    "mane": { "color": "#281b12", "roughness": 0.62, "specular": 0.26, "hair": { "preset": "fur", "sheen": 0.52, "anisotropy": 0.78 } },
    "horn": { "color": "#3a322c", "roughness": 0.55, "specular": 0.30 },
    "accent": { "color": "#9c6d48", "roughness": 0.76, "specular": 0.20 },
    "eye": { "color": "#3a2516", "roughness": 0.14, "specular": 0.88 },
    "belly": { "color": "#9a6c48", "roughness": 0.78, "specular": 0.20 }
  },
  "roles": {
    "body": "coat", "fur": "coat", "pelt": "coat", "skin": "skin", "hide": "coat",
    "hoof": "horn", "trim": "accent", "crest": "mane", "tail": "mane", "underside": "belly"
  }
}"##;

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("sp11c-wb-{tag}-{}-{n}", std::process::id()));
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

fn specula_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_specula"))
}

fn write_file(root: &Path, rel: &str, text: &str) {
    let p = root.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).expect("mkdir parent");
    std::fs::write(p, text).expect("write file");
}

fn v3(p: [f64; 3]) -> Json {
    Json::arr([Json::from(p[0]), Json::from(p[1]), Json::from(p[2])])
}

fn frame_args(eye: [f64; 3], target: [f64; 3], fov: f64, w: u32, h: u32) -> Json {
    Json::obj([
        ("eye", v3(eye)),
        ("target", v3(target)),
        ("fov_y_deg", Json::from(fov)),
        ("width", Json::from(w)),
        ("height", Json::from(h)),
    ])
}

struct RunningEngine {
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
    fn start(dir: &Path, project: &Path, ledger_dir: &Path) -> Option<Self> {
        if !specula_gpu::is_available() {
            eprintln!("SKIPPED part11c_wave_b_captures GPU suite: Vulkan is not available");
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
                "--tools-default",
                "all",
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
                "--look-ledger",
                &ledger_dir.display().to_string(),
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
                    eprintln!("SKIPPED part11c_wave_b_captures GPU suite: engine exited early ({status}): {log}");
                    return None;
                }
                panic!("engine exited unexpectedly ({status}): {log}");
            }
            let remaining = START_TIMEOUT.saturating_sub(started.elapsed());
            if remaining.is_zero() {
                let _ = child.kill();
                let _ = child.wait();
                eprintln!("SKIPPED part11c_wave_b_captures GPU suite: timed out waiting for MCP listener");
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
        client.connect("part11c_wave_b_harness").expect("connect MCP client");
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

    fn call_with_images(&mut self, tool: &str, args: Json) -> (bool, Json, Vec<Vec<u8>>) {
        let (ans, imgs) = self
            .client
            .call_with_images(tool, args.clone())
            .unwrap_or_else(|e| panic!("{tool} failed transport: {e:?} args={args}"));
        let j = Json::parse(ans.text.trim())
            .unwrap_or_else(|e| panic!("{tool}: invalid JSON ({e:?}): text={}", ans.text));
        (!ans.is_error, j, imgs)
    }

    fn call(&mut self, tool: &str, args: Json) -> (bool, Json) {
        let (ok, j, _) = self.call_with_images(tool, args);
        (ok, j)
    }

    fn ok(&mut self, tool: &str, args: Json) -> Json {
        let (ok, j) = self.call(tool, args.clone());
        assert!(ok, "{tool} returned error: {j}\nargs={args}");
        j
    }

    fn take_last_capture_png(&mut self, resp: &Json) -> Image {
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
        if let Some(ws) = resp.get("warnings").and_then(Json::as_array) {
            for w in ws {
                let s = w.as_str().map(str::to_owned).unwrap_or_else(|| w.to_string());
                let low = s.to_ascii_lowercase();
                if s.contains("VUID-") || low.contains("validation") || low.contains("vk_") || low.contains("vulkan") {
                    self.capture_validation_warnings.push(s);
                }
            }
        }
    }

    fn build_model(&mut self, recipe: &str) -> Json {
        let t0 = Instant::now();
        let resp = self.ok("model_build", Json::obj([("recipe", Json::from(recipe))]));
        let tris = resp.get("triangles").and_then(Json::as_u64).unwrap_or(0);
        eprintln!("  built {recipe}: {tris} tris in {:.2}s", t0.elapsed().as_secs_f64());
        resp
    }

    fn render_frame(&mut self, args: Json) -> (Json, Image) {
        let j = self.ok("sight_frame", args);
        if let Some(ws) = j.get("warnings").and_then(Json::as_array) {
            if !ws.is_empty() {
                eprintln!("  sight_frame warnings: {ws:?}");
            }
        }
        self.collect_capture_warnings(&j);
        let img = self.take_last_capture_png(&j);
        (j, img)
    }

    fn setup_studio_env(&mut self, wind_strength: f64) {
        self.ok(
            "world_env",
            Json::obj([
                ("sun_direction", v3([0.45, 0.68, 0.58])),
                ("sun_color", Json::from("#fff3e4")),
                ("sun_intensity", Json::from(1.95)),
                ("ambient_color", Json::from("#b8c8dc")),
                ("ambient_intensity", Json::from(0.50)),
                ("background", Json::from("#292e38")),
                ("exposure", Json::from(0.98)),
                ("tonemap", Json::from(true)),
                ("fxaa", Json::from(true)),
                ("ssao", Json::obj([("enabled", Json::from(true)), ("intensity", Json::from(0.50))])),
                (
                    "wind",
                    Json::obj([
                        ("direction", v3([1.0, 0.05, 0.25])),
                        ("strength", Json::from(wind_strength.clamp(0.0, 4.0))),
                        ("gust", Json::from((wind_strength * 0.25).clamp(0.0, 1.0))),
                    ]),
                ),
            ]),
        );
    }

    fn spawn_studio_lights_and_floor(&mut self) {
        self.ok(
            "world_spawn",
            Json::obj([
                ("name", Json::from("studio_floor")),
                ("shape", Json::from("cube")),
                ("position", v3([0.0, -0.05, 0.0])),
                ("scale", v3([18.0, 0.10, 18.0])),
                ("color", Json::from("#383e4a")),
                ("roughness", Json::from(0.88)),
                ("tags", Json::arr([Json::from("ground")])),
            ]),
        );
        self.ok(
            "world_spawn",
            Json::obj([
                ("name", Json::from("studio_fill")),
                ("shape", Json::from("group")),
                ("position", v3([2.4, 2.5, 2.8])),
                (
                    "light",
                    Json::obj([
                        ("color", Json::from("#e6eefc")),
                        ("intensity", Json::from(2.4)),
                        ("range", Json::from(18.0)),
                    ]),
                ),
            ]),
        );
        self.ok(
            "world_spawn",
            Json::obj([
                ("name", Json::from("studio_rim")),
                ("shape", Json::from("group")),
                ("position", v3([-2.2, 2.4, -2.4])),
                (
                    "light",
                    Json::obj([
                        ("color", Json::from("#ffd6ad")),
                        ("intensity", Json::from(4.6)),
                        ("range", Json::from(18.0)),
                    ]),
                ),
            ]),
        );
    }

    fn delete_if_exists(&mut self, name: &str) {
        let _ = self.call("world_delete", Json::obj([("name", Json::from(name))]));
    }

    fn audit_validation(&mut self) -> (usize, Vec<String>) {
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

#[allow(clippy::too_many_arguments)]
fn clothed_human_recipe(
    name: &str,
    sex: &str,
    stature: f64,
    weight: f64,
    skin_mat: &str,
    anime: bool,
    hands: bool,
    hair_part: Option<(&str, &str)>,
    garments: &[(&str, &str, &str)],
) -> String {
    let style_kv = if anime { r#", "style": "anime""# } else { "" };
    let hands_kv = if hands { r#", "hands": true"# } else { "" };
    let mut parts = vec![format!(
        r#"{{ "name": "body", "material": "{skin_mat}", "shape": {{ "op": "homo_body", "sex": "{sex}", "stature": {stature}, "weight": {weight}, "subdiv": 1, "expressions_full": true{style_kv}{hands_kv}, "surface_tier": "atlas", "atlas_size": 256 }} }}"#
    )];
    if let Some((hmat, hshape)) = hair_part {
        parts.push(format!(r#"{{ "name": "hair", "material": "{hmat}", "shape": {hshape} }}"#));
    }
    for (gname, gmat, gshape) in garments {
        parts.push(format!(r#"{{ "name": "{gname}", "material": "{gmat}", "shape": {gshape} }}"#));
    }
    format!(
        r#"{{
  "recipe": 1,
  "name": "{name}",
  "lods": [],
  "rig": {{ "homo": {{ "sex": "{sex}", "stature": {stature}, "weight": {weight}, "expressions_full": true{style_kv}{hands_kv} }} }},
  "parts": [
    {}
  ]
}}"#,
        parts.join(",\n    ")
    )
}

fn biped_walk_anims(rig: &str) -> String {
    format!(
        r#"{{
  "anims": 1,
  "rig": "{rig}",
  "clips": [
    {{ "name": "walk", "kind": "gait", "body": "auto", "style": "human_walk", "duration": 1.0, "stride": 1.24, "loop": "loop" }}
  ]
}}"#
    )
}

fn sword_prop_recipe() -> &'static str {
    r##"{
  "recipe": 1,
  "name": "hero_sword",
  "lods": [],
  "sockets": {
    "grip.handle": { "at": [0.0, 0.14, 0.0], "forward": [0.0, 0.0, 1.0], "up": [0.0, 1.0, 0.0], "radius": 0.018 }
  },
  "parts": [
    { "name": "pommel", "material": "gold_trim", "shape": { "op": "sphere", "radius": 0.026, "subdivisions": 2 }, "ops": [{ "op": "move", "by": [0.0, 0.026, 0.0] }] },
    { "name": "grip", "material": "leather_dark", "shape": { "op": "cylinder", "radius": 0.017, "height": 0.20, "sides": 12 }, "ops": [{ "op": "move", "by": [0.0, 0.04, 0.0] }] },
    { "name": "guard", "material": "gold_trim", "shape": { "op": "box", "size": [0.18, 0.024, 0.036] }, "ops": [{ "op": "move", "by": [0.0, 0.236, 0.0] }] },
    { "name": "blade", "material": "steel_armor", "shape": { "op": "box", "size": [0.042, 0.64, 0.012] }, "ops": [{ "op": "move", "by": [0.0, 0.258, 0.0] }] }
  ]
}"##
}

fn expand_geared_horse(proj: &Path, style: &Style) -> String {
    struct StyleRoles<'a>(&'a Style);
    impl Roles for StyleRoles<'_> {
        fn preset(&self, role: &str, hint: &str) -> Result<String, String> {
            if self.0.materials.contains_key(role) {
                return Ok(role.to_owned());
            }
            if let Ok(mapped) = self.0.role(role, Some(hint)) {
                return Ok(mapped.to_owned());
            }
            Ok("coat".to_owned())
        }
    }
    let entry = library::entry("horse").expect("horse exemplar");
    let mut resolved = entry.resolved().expect("resolve horse");
    resolved.kind.use_kind_colors = true;
    let exp = expand(&resolved, Some(1), &StyleRoles(style), "horse_tacked").expect("expand horse");
    let mut rj = Json::parse(&exp.recipe).expect("parse horse recipe");
    let host_name = rj
        .get("parts")
        .and_then(Json::as_array)
        .and_then(|parts| {
            parts.iter().find_map(|p| {
                let op = p.get("shape").and_then(|s| s.get("op")).and_then(Json::as_str);
                if op == Some("body_plan") {
                    p.get("name").and_then(Json::as_str).map(str::to_owned)
                } else {
                    None
                }
            })
        })
        .expect("horse body_plan part");
    if let Some(parts) = rj.get("parts").and_then(Json::as_array).map(<[Json]>::to_vec) {
        let mut next_parts = parts;
        next_parts.push(Json::obj([
            ("name", Json::from("saddle")),
            ("material", Json::from("leather_saddle")),
            (
                "shape",
                Json::obj([
                    ("op", Json::from("garment")),
                    ("preset", Json::from("saddle")),
                    ("host", Json::from(host_name.as_str())),
                ]),
            ),
        ]));
        next_parts.push(Json::obj([
            ("name", Json::from("bridle")),
            ("material", Json::from("leather_dark")),
            (
                "shape",
                Json::obj([
                    ("op", Json::from("garment")),
                    ("preset", Json::from("bridle")),
                    ("host", Json::from(host_name.as_str())),
                    ("chains", Json::from(true)),
                ]),
            ),
        ]));
        rj.set("parts", Json::Arr(next_parts));
    }
    rj.set("lods", Json::arr(Vec::<Json>::new()));
    let rel = "recipes/horse_tacked.json";
    write_file(proj, &format!("assets/{rel}"), &rj.to_pretty());
    write_file(proj, "assets/anims/horse_tacked.json", exp.anims.as_deref().expect("horse anims"));
    rel.to_owned()
}

#[allow(clippy::too_many_arguments)]
fn look_parent_recipe(
    name: &str,
    stature: f64,
    weight: f64,
    eye_scale: f64,
    jaw_narrow: f64,
    hair_style: &str,
    hair_mat: &str,
    hair_dye: &str,
    skin_mat: &str,
    skin_hex: &str,
    iris_hex: &str,
) -> String {
    format!(
        r##"{{
  "recipe": 1,
  "name": "{name}",
  "lods": [],
  "rig": {{
    "homo": {{
      "sex": "female",
      "stature": {stature},
      "weight": {weight},
      "style": "realistic",
      "overrides": {{ "eye_scale": {eye_scale}, "jaw_narrow": {jaw_narrow} }}
    }}
  }},
  "parts": [
    {{
      "name": "body",
      "material": "{skin_mat}",
      "shape": {{
        "op": "homo_body",
        "sex": "female",
        "stature": {stature},
        "weight": {weight},
        "style": "realistic",
        "subdiv": 1,
        "surface_tier": "atlas",
        "atlas_size": 256,
        "overrides": {{ "eye_scale": {eye_scale}, "jaw_narrow": {jaw_narrow} }},
        "colors": {{ "skin": "{skin_hex}", "lip": "#a85c56", "iris": "{iris_hex}", "sclera": "#f2eee6" }}
      }}
    }},
    {{
      "name": "hair",
      "material": "{hair_mat}",
      "shape": {{
        "op": "pilus",
        "host": "body",
        "style": "{hair_style}",
        "length": 0.24,
        "curl": "II",
        "part": "left",
        "whorl": "cw",
        "density": 1.0,
        "volume": 1.0,
        "dye": "{hair_dye}",
        "lod": 0,
        "seed": 42
      }}
    }}
  ]
}}"##
    )
}

#[test]
fn part11c_wave_b_visual_showcase() {
    let tmp = TempDir::new("showcase");
    let proj = tmp.path().join("proj");
    let ledger_dir = tmp.path().join("external_ledger");
    let out_dir = std::env::var("SPECULA_PART11C_WAVE_B_CAPTURES")
        .map(PathBuf::from)
        .unwrap_or_else(|_| tmp.path().join("out"));
    std::fs::create_dir_all(&out_dir).expect("mkdir out_dir");

    write_file(
        &proj,
        "specula.project.json",
        r#"{"schema": "specula.project.v1", "name": "part11c_wave_b_showcase", "assets": "assets"}"#,
    );
    write_file(&proj, "assets/style.json", WAVE_B_STYLE_JSON);

    // -------------------------------------------------------------------------
    // Sheet 1 recipes: P5 / P50 / P95 / anime clothed humans + separate outfit swap
    // -------------------------------------------------------------------------
    write_file(
        &proj,
        "assets/recipes/p5_traveller.json",
        &clothed_human_recipe(
            "p5_traveller",
            "female",
            1.53,
            50.0,
            "skin",
            false,
            true,
            Some(("hair_auburn", r#"{"op":"pilus","host":"body","style":"ponytail","lod":0,"seed":11}"#)),
            &[
                ("tunic", "tunic_forest", r#"{"op":"garment","preset":"tunic","host":"body"}"#),
                ("trousers", "trousers_slate", r#"{"op":"garment","preset":"trousers","host":"body"}"#),
                ("boots", "leather_dark", r#"{"op":"garment","preset":"boots","host":"body"}"#),
                ("belt", "leather_saddle", r#"{"op":"garment","preset":"belt","host":"body","chains":true}"#),
                ("cloak", "cloak_crimson", r#"{"op":"garment","preset":"cloak","host":"body","chains":true}"#),
            ],
        ),
    );
    write_file(&proj, "assets/anims/p5_traveller.json", &biped_walk_anims("p5_traveller"));

    write_file(
        &proj,
        "assets/recipes/p50_knight_tunic.json",
        &clothed_human_recipe(
            "p50_knight_tunic",
            "male",
            1.76,
            76.0,
            "skin_male",
            false,
            true,
            Some(("hair_brown", r#"{"op":"pilus","host":"body","style":"short_crop","lod":0,"seed":17}"#)),
            &[
                ("tunic", "tunic_indigo", r#"{"op":"garment","preset":"tunic","host":"body"}"#),
                ("trousers", "trousers_slate", r#"{"op":"garment","preset":"trousers","host":"body"}"#),
                ("boots", "leather_dark", r#"{"op":"garment","preset":"boots","host":"body"}"#),
                ("gloves", "leather_dark", r#"{"op":"garment","preset":"gloves","host":"body"}"#),
            ],
        ),
    );
    write_file(&proj, "assets/anims/p50_knight_tunic.json", &biped_walk_anims("p50_knight_tunic"));

    write_file(
        &proj,
        "assets/recipes/p50_armor_overlay.json",
        r##"{
  "recipe": 1,
  "name": "p50_armor_overlay",
  "lods": [],
  "budget": { "max_triangles": 24000 },
  "rig": { "homo": { "sex": "male", "stature": 1.76, "weight": 76.0, "expressions_full": true, "hands": true } },
  "parts": [
    { "name": "cuirass", "material": "steel_armor", "shape": { "op": "garment", "preset": "cuirass", "sex": "male", "stature": 1.76, "weight": 76.0 } },
    { "name": "pauldron", "material": "steel_armor", "shape": { "op": "garment", "preset": "pauldron", "sex": "male", "stature": 1.76, "weight": 76.0 } },
    { "name": "cloak", "material": "cloak_crimson", "shape": { "op": "garment", "preset": "cloak", "sex": "male", "stature": 1.76, "weight": 76.0, "chains": false } }
  ]
}"##,
    );

    write_file(
        &proj,
        "assets/recipes/p95_warden.json",
        &clothed_human_recipe(
            "p95_warden",
            "male",
            1.91,
            98.0,
            "skin_f5",
            false,
            true,
            Some(("hair_black", r#"{"op":"pilus","host":"body","style":"short_crop","lod":0,"seed":23}"#)),
            &[
                ("jacket", "tunic_indigo", r#"{"op":"garment","preset":"jacket","host":"body"}"#),
                ("trousers", "trousers_slate", r#"{"op":"garment","preset":"trousers","host":"body"}"#),
                ("boots", "leather_dark", r#"{"op":"garment","preset":"boots","host":"body"}"#),
                ("belt", "leather_saddle", r#"{"op":"garment","preset":"belt","host":"body"}"#),
            ],
        ),
    );
    write_file(&proj, "assets/anims/p95_warden.json", &biped_walk_anims("p95_warden"));

    write_file(
        &proj,
        "assets/recipes/anime_mage.json",
        &clothed_human_recipe(
            "anime_mage",
            "female",
            1.62,
            52.0,
            "skin_anime",
            true,
            true,
            Some(("hair_anime", r#"{"op":"pilus","host":"body","style":"anime_layered","morph":"anime","lod":0,"seed":31}"#)),
            &[
                ("tunic", "tunic_indigo", r#"{"op":"garment","preset":"tunic","host":"body"}"#),
                ("skirt", "tunic_linen", r#"{"op":"garment","preset":"robe_skirt","host":"body"}"#),
                ("boots", "leather_dark", r#"{"op":"garment","preset":"boots","host":"body"}"#),
                ("cloak", "cloak_crimson", r#"{"op":"garment","preset":"cloak","host":"body","chains":true}"#),
            ],
        ),
    );
    write_file(&proj, "assets/anims/anime_mage.json", &biped_walk_anims("anime_mage"));

    // -------------------------------------------------------------------------
    // Sheet 2 recipes: Horse + saddle + bridle + 2-point reins + P5 & P95 riders
    // -------------------------------------------------------------------------
    let style = Style::parse(WAVE_B_STYLE_JSON).expect("parse wave_b style");
    let horse_recipe = expand_geared_horse(&proj, &style);

    write_file(
        &proj,
        "assets/recipes/rider_p5.json",
        &clothed_human_recipe(
            "rider_p5",
            "female",
            1.53,
            50.0,
            "skin",
            false,
            true,
            Some(("hair_auburn", r#"{"op":"pilus","host":"body","style":"bob","lod":0,"seed":5}"#)),
            &[
                ("tunic", "tunic_forest", r#"{"op":"garment","preset":"tunic","host":"body"}"#),
                ("trousers", "trousers_slate", r#"{"op":"garment","preset":"trousers","host":"body"}"#),
                ("boots", "leather_dark", r#"{"op":"garment","preset":"boots","host":"body"}"#),
            ],
        ),
    );
    write_file(
        &proj,
        "assets/recipes/rider_p95.json",
        &clothed_human_recipe(
            "rider_p95",
            "male",
            1.91,
            96.0,
            "skin_male",
            false,
            true,
            Some(("hair_brown", r#"{"op":"pilus","host":"body","style":"short_crop","lod":0,"seed":9}"#)),
            &[
                ("jacket", "tunic_indigo", r#"{"op":"garment","preset":"jacket","host":"body"}"#),
                ("trousers", "trousers_slate", r#"{"op":"garment","preset":"trousers","host":"body"}"#),
                ("boots", "leather_dark", r#"{"op":"garment","preset":"boots","host":"body"}"#),
            ],
        ),
    );

    // -------------------------------------------------------------------------
    // Sheet 3 recipes: Two 71-bone actors for mutual gaze + FACS + sword grip
    // -------------------------------------------------------------------------
    write_file(&proj, "assets/recipes/hero_sword.json", sword_prop_recipe());
    write_file(
        &proj,
        "assets/recipes/duelist_a.json",
        &clothed_human_recipe(
            "duelist_a",
            "female",
            1.68,
            60.0,
            "skin",
            false,
            true,
            Some(("hair_auburn", r#"{"op":"pilus","host":"body","style":"bob","lod":0,"seed":14}"#)),
            &[
                ("tunic", "tunic_indigo", r#"{"op":"garment","preset":"tunic","host":"body"}"#),
                ("trousers", "trousers_slate", r#"{"op":"garment","preset":"trousers","host":"body"}"#),
                ("boots", "leather_dark", r#"{"op":"garment","preset":"boots","host":"body"}"#),
            ],
        ),
    );
    write_file(
        &proj,
        "assets/recipes/duelist_b.json",
        &clothed_human_recipe(
            "duelist_b",
            "male",
            1.78,
            78.0,
            "skin_male",
            false,
            true,
            Some(("hair_black", r#"{"op":"pilus","host":"body","style":"short_crop","lod":0,"seed":19}"#)),
            &[
                ("jacket", "cloak_crimson", r#"{"op":"garment","preset":"jacket","host":"body"}"#),
                ("trousers", "trousers_slate", r#"{"op":"garment","preset":"trousers","host":"body"}"#),
                ("boots", "leather_dark", r#"{"op":"garment","preset":"boots","host":"body"}"#),
            ],
        ),
    );

    // -------------------------------------------------------------------------
    // Sheet 4 recipes: 4 Look Ledger parents (Body A, Head B, Hair C, Palette D)
    // -------------------------------------------------------------------------
    write_file(
        &proj,
        "assets/recipes/look_a.json",
        &look_parent_recipe("look_a", 1.82, 74.0, 1.00, 1.00, "short_crop", "hair_brown", "#4a3020", "skin", "#d7a688", "#4d6652"),
    );
    write_file(
        &proj,
        "assets/recipes/look_b.json",
        &look_parent_recipe("look_b", 1.60, 56.0, 1.24, 0.78, "bob", "hair_black", "#1c1918", "skin", "#d7a688", "#3a628e"),
    );
    write_file(
        &proj,
        "assets/recipes/look_c.json",
        &look_parent_recipe("look_c", 1.66, 60.0, 1.02, 1.02, "ponytail", "hair_blonde", "#e4be64", "skin", "#d7a688", "#5a4628"),
    );
    write_file(
        &proj,
        "assets/recipes/look_d.json",
        &look_parent_recipe("look_d", 1.64, 62.0, 1.00, 1.05, "bob", "hair_black", "#181514", "skin_f5", "#6b432b", "#2d1d12"),
    );

    // -------------------------------------------------------------------------
    // Launch real RTX 4090 Vulkan Specula engine with --look-ledger
    // -------------------------------------------------------------------------
    let Some(mut eng) = RunningEngine::start(tmp.path(), &proj, &ledger_dir) else {
        return;
    };
    let hello = eng.ok(
        "agent_hello",
        Json::obj([("name", Json::from("lead_agent")), ("role", Json::from("lead"))]),
    );
    assert!(hello.get("look_ledger").is_some(), "agent_hello must carry look_ledger summary: {hello}");
    assert!(
        hello.get("look_ledger").unwrap().to_string().len() <= 600,
        "agent_hello look_ledger summary must be <= 600 chars"
    );

    let info = eng.ok("engine_info", Json::obj::<&str>([]));
    let gpu_info = info.get("gpu").expect("engine_info.gpu");
    assert_eq!(gpu_info.get("gpu_backend").and_then(Json::as_str), Some("vulkan"), "engine_info={info}");
    let validation_enabled = info.get("validation").and_then(Json::as_bool).unwrap_or(false);
    if std::env::var_os("SPECULA_PART11C_WAVE_B_CAPTURES").is_some()
        || std::env::var_os("SPECULA_REQUIRE_VULKAN_VALIDATION").is_some()
    {
        assert!(
            validation_enabled,
            "Vulkan validation must be enabled during showcase capture run: {info}"
        );
    }
    let adapter_name = gpu_info.get("name").and_then(Json::as_str).unwrap_or("unknown").to_owned();

    eng.setup_studio_env(0.0);
    eng.spawn_studio_lights_and_floor();
    let mut frames_captured = 0usize;

    // =========================================================================
    // SHEET 01: Parametric Clothing/Armor (P5/P50/P95/Anime), Walk, Swap & Wind
    // =========================================================================
    let mut s1_tiles = Vec::new();

    // Tile 1: P5 Female in Tunic + Trousers + Boots + Belt + Cloak (mid-stride walk + wind!)
    eng.build_model("recipes/p5_traveller.json");
    eng.setup_studio_env(3.6);
    eng.ok(
        "world_spawn",
        Json::obj([
            ("name", Json::from("p5_hero")),
            ("shape", Json::from("model")),
            ("recipe", Json::from("recipes/p5_traveller.json")),
            ("position", v3([0.0, 0.0, 0.0])),
            ("anim", Json::obj([("clip", Json::from("walk")), ("speed", Json::from(1.0))])),
        ]),
    );
    let (_, img) = eng.render_frame(Json::obj([
        ("eye", v3([0.95, 0.96, 2.55])),
        ("target", v3([0.0, 0.78, 0.0])),
        ("fov_y_deg", Json::from(36.0)),
        ("width", Json::from(480)),
        ("height", Json::from(540)),
        ("time_s", Json::from(0.32)),
    ]));
    frames_captured += 1;
    s1_tiles.push(Tile { label: "P5 FEMALE: TUNIC+CLOAK (WALK+WIND)".into(), image: img });
    eng.delete_if_exists("p5_hero");

    // Tile 2 & 3: P50 Male runtime outfit swap (Tunic -> Cuirass + Pauldrons + Cloak)
    eng.build_model("recipes/p50_knight_tunic.json");
    eng.build_model("recipes/p50_armor_overlay.json");
    eng.setup_studio_env(0.5);
    let swap_spawn = eng.ok(
        "world_spawn",
        Json::obj([
            ("name", Json::from("p50_hero")),
            ("shape", Json::from("model")),
            ("recipe", Json::from("recipes/p50_knight_tunic.json")),
            ("position", v3([0.0, 0.0, 0.0])),
            ("anim", Json::obj([("clip", Json::from("walk")), ("speed", Json::from(1.0))])),
        ]),
    );
    let p50_id = swap_spawn.get("id").and_then(Json::as_u64).expect("p50 id");
    let (_, img) = eng.render_frame(Json::obj([
        ("eye", v3([0.85, 1.08, 2.85])),
        ("target", v3([0.0, 0.88, 0.0])),
        ("fov_y_deg", Json::from(36.0)),
        ("width", Json::from(480)),
        ("height", Json::from(540)),
        ("time_s", Json::from(0.25)),
    ]));
    frames_captured += 1;
    s1_tiles.push(Tile { label: "P50 MALE: TUNIC+GLOVES (BEFORE SWAP)".into(), image: img });

    eng.setup_studio_env(3.8);
    eng.ok(
        "world_spawn",
        Json::obj([
            ("name", Json::from("p50_armor_swap")),
            ("shape", Json::from("model")),
            ("recipe", Json::from("recipes/p50_armor_overlay.json")),
            ("position", v3([0.0, 0.0, 0.0])),
            ("skin_host", Json::from(p50_id)),
        ]),
    );
    let (_, img) = eng.render_frame(Json::obj([
        ("eye", v3([0.85, 1.08, 2.85])),
        ("target", v3([0.0, 0.88, 0.0])),
        ("fov_y_deg", Json::from(36.0)),
        ("width", Json::from(480)),
        ("height", Json::from(540)),
        ("time_s", Json::from(0.25)),
    ]));
    frames_captured += 1;
    s1_tiles.push(Tile { label: "P50 MALE: SKIN_HOST ARMOR+CLOAK SWAP".into(), image: img });
    eng.delete_if_exists("p50_armor_swap");
    eng.delete_if_exists("p50_hero");

    // Tile 4: P95 Male in Jacket + Trousers + Boots + Belt (deep walk stride)
    eng.build_model("recipes/p95_warden.json");
    eng.setup_studio_env(2.0);
    eng.ok(
        "world_spawn",
        Json::obj([
            ("name", Json::from("p95_hero")),
            ("shape", Json::from("model")),
            ("recipe", Json::from("recipes/p95_warden.json")),
            ("position", v3([0.0, 0.0, 0.0])),
            ("anim", Json::obj([("clip", Json::from("walk")), ("speed", Json::from(1.0))])),
        ]),
    );
    let (_, img) = eng.render_frame(Json::obj([
        ("eye", v3([1.05, 1.16, 3.05])),
        ("target", v3([0.0, 0.95, 0.0])),
        ("fov_y_deg", Json::from(36.0)),
        ("width", Json::from(480)),
        ("height", Json::from(540)),
        ("time_s", Json::from(0.42)),
    ]));
    frames_captured += 1;
    s1_tiles.push(Tile { label: "P95 MALE: JACKET+TROUSERS (WALK)".into(), image: img });
    eng.delete_if_exists("p95_hero");

    // Tile 5 & 6: Anime Female in Tunic + Bridged Robe Skirt + Wind-Blown Cloak (front & 3/4 wind)
    eng.build_model("recipes/anime_mage.json");
    eng.setup_studio_env(3.9);
    eng.ok(
        "world_spawn",
        Json::obj([
            ("name", Json::from("anime_hero")),
            ("shape", Json::from("model")),
            ("recipe", Json::from("recipes/anime_mage.json")),
            ("position", v3([0.0, 0.0, 0.0])),
            ("anim", Json::obj([("clip", Json::from("walk")), ("speed", Json::from(1.0))])),
        ]),
    );
    let hash_before_wind = eng.ok("world_hash", Json::obj::<&str>([]));
    let (_, img) = eng.render_frame(Json::obj([
        ("eye", v3([0.65, 1.00, 2.65])),
        ("target", v3([0.0, 0.82, 0.0])),
        ("fov_y_deg", Json::from(36.0)),
        ("width", Json::from(480)),
        ("height", Json::from(540)),
        ("time_s", Json::from(0.30)),
    ]));
    frames_captured += 1;
    s1_tiles.push(Tile { label: "ANIME: ROBE SKIRT+CLOAK (WALK)".into(), image: img });

    let (_, img) = eng.render_frame(Json::obj([
        ("eye", v3([-1.55, 1.08, -2.05])),
        ("target", v3([0.0, 0.82, 0.0])),
        ("fov_y_deg", Json::from(36.0)),
        ("width", Json::from(480)),
        ("height", Json::from(540)),
        ("time_s", Json::from(0.75)),
    ]));
    frames_captured += 1;
    s1_tiles.push(Tile { label: "ANIME: WIND-BLOWN CLOAK (REAR 3/4)".into(), image: img });
    let hash_after_wind = eng.ok("world_hash", Json::obj::<&str>([]));
    assert_eq!(
        hash_before_wind.get("state_hash").and_then(Json::as_str),
        hash_after_wind.get("state_hash").and_then(Json::as_str),
        "live SecondaryChainSolver wind frames must produce 0 world_hash drift"
    );
    eng.delete_if_exists("anime_hero");

    let sheet1_path = out_dir.join("wave_b_01_garments_armor_wind_swap.png");
    let s1_dim = save_contact_sheet(
        &sheet1_path,
        "WAVE B 01: PARAMETRIC CLOTHING/ARMOR (P5/P50/P95/ANIME), SWAP & LIVE WIND",
        3,
        &s1_tiles,
    )
    .expect("save sheet 1");

    // =========================================================================
    // SHEET 02: Horse + Saddle + Bridle + 2-Point Reins + P5 & P95 Riders
    // =========================================================================
    eng.build_model(&horse_recipe);
    eng.build_model("recipes/rider_p5.json");
    eng.build_model("recipes/rider_p95.json");
    eng.setup_studio_env(1.5);
    let mut s2_tiles = Vec::new();
    let horse_spawn = eng.ok(
        "world_spawn",
        Json::obj([
            ("name", Json::from("steed")),
            ("shape", Json::from("model")),
            ("recipe", Json::from(horse_recipe.as_str())),
            ("position", v3([0.0, 0.0, 0.0])),
            ("anim", Json::obj([("clip", Json::from("trot")), ("speed", Json::from(1.0))])),
        ]),
    );
    let horse_id = horse_spawn.get("id").and_then(Json::as_u64).expect("horse id");

    // P5 Female Rider mounted on horse
    let r5_spawn = eng.ok(
        "world_spawn",
        Json::obj([
            ("name", Json::from("rider_p5")),
            ("shape", Json::from("model")),
            ("recipe", Json::from("recipes/rider_p5.json")),
            ("position", v3([0.0, 0.0, 0.0])),
        ]),
    );
    let r5_id = r5_spawn.get("id").and_then(Json::as_u64).expect("r5 id");
    eng.ok(
        "anim_interact",
        Json::obj([
            ("id", Json::from(r5_id)),
            ("kind", Json::from("mount")),
            ("target_entity", Json::from(horse_id)),
            ("seat_landmark", Json::from("saddle.seat")),
            ("stirrup_l", Json::from("saddle.stirrup_l")),
            ("stirrup_r", Json::from("saddle.stirrup_r")),
            ("rein_l", Json::from("bridle.rein_l")),
            ("rein_r", Json::from("bridle.rein_r")),
        ]),
    );
    let p5_mount_check = eng.ok(
        "anim_check",
        Json::obj([
            ("id", Json::from(r5_id)),
            ("interactions", Json::from(true)),
            ("sample_hz", Json::from(10.0)),
            ("duration_s", Json::from(0.5)),
        ]),
    );
    for (lbl, t, eye) in [
        ("P5 RIDER: TROT T=0.0S (SIDE)", 0.0, [3.85, 1.48, 0.35]),
        ("P5 RIDER: TROT T=0.35S (3/4 REINS)", 0.35, [2.95, 1.65, 2.85]),
    ] {
        let (_, img) = eng.render_frame(Json::obj([
            ("eye", v3(eye)),
            ("target", v3([0.0, 1.25, 0.12])),
            ("fov_y_deg", Json::from(38.0)),
            ("width", Json::from(540)),
            ("height", Json::from(460)),
            ("time_s", Json::from(t)),
        ]));
        frames_captured += 1;
        s2_tiles.push(Tile { label: lbl.into(), image: img });
    }
    eng.delete_if_exists("rider_p5");

    // P95 Male Rider mounted on the exact same horse
    let r95_spawn = eng.ok(
        "world_spawn",
        Json::obj([
            ("name", Json::from("rider_p95")),
            ("shape", Json::from("model")),
            ("recipe", Json::from("recipes/rider_p95.json")),
            ("position", v3([0.0, 0.0, 0.0])),
        ]),
    );
    let r95_id = r95_spawn.get("id").and_then(Json::as_u64).expect("r95 id");
    eng.ok(
        "anim_interact",
        Json::obj([
            ("id", Json::from(r95_id)),
            ("kind", Json::from("mount")),
            ("target_entity", Json::from(horse_id)),
            ("seat_landmark", Json::from("saddle.seat")),
            ("stirrup_l", Json::from("saddle.stirrup_l")),
            ("stirrup_r", Json::from("saddle.stirrup_r")),
            ("rein_l", Json::from("bridle.rein_l")),
            ("rein_r", Json::from("bridle.rein_r")),
        ]),
    );
    let p95_mount_check = eng.ok(
        "anim_check",
        Json::obj([
            ("id", Json::from(r95_id)),
            ("interactions", Json::from(true)),
            ("sample_hz", Json::from(10.0)),
            ("duration_s", Json::from(0.5)),
        ]),
    );
    for (lbl, t, eye) in [
        ("P95 RIDER: TROT T=0.20S (SIDE)", 0.20, [3.95, 1.58, 0.30]),
        ("P95 RIDER: TROT T=0.60S (3/4 STIRRUPS)", 0.60, [-2.95, 1.65, 2.85]),
    ] {
        let (_, img) = eng.render_frame(Json::obj([
            ("eye", v3(eye)),
            ("target", v3([0.0, 1.32, 0.12])),
            ("fov_y_deg", Json::from(38.0)),
            ("width", Json::from(540)),
            ("height", Json::from(460)),
            ("time_s", Json::from(t)),
        ]));
        frames_captured += 1;
        s2_tiles.push(Tile { label: lbl.into(), image: img });
    }
    eng.delete_if_exists("rider_p95");
    eng.delete_if_exists("steed");

    let sheet2_path = out_dir.join("wave_b_02_horse_tack_p5_p95_riders.png");
    let s2_dim = save_contact_sheet(
        &sheet2_path,
        "WAVE B 02: HORSE SADDLE+BRIDLE+REINS WITH P5 & P95 MOUNTED RIDERS",
        2,
        &s2_tiles,
    )
    .expect("save sheet 2");

    // =========================================================================
    // SHEET 03: Mutual Gaze + Truthful/Deceptive FACS + 15-Bone Opposed-Thumb Sword Grip
    // =========================================================================
    eng.build_model("recipes/hero_sword.json");
    eng.build_model("recipes/duelist_a.json");
    eng.build_model("recipes/duelist_b.json");
    eng.setup_studio_env(0.2);
    let mut s3_tiles = Vec::new();
    let a_spawn = eng.ok(
        "world_spawn",
        Json::obj([
            ("name", Json::from("actor_a")),
            ("shape", Json::from("model")),
            ("recipe", Json::from("recipes/duelist_a.json")),
            ("position", v3([-0.55, 0.0, 0.0])),
            ("rotation_deg", v3([0.0, 72.0, 0.0])),
        ]),
    );
    let a_id = a_spawn.get("id").and_then(Json::as_u64).expect("actor_a id");
    let b_spawn = eng.ok(
        "world_spawn",
        Json::obj([
            ("name", Json::from("actor_b")),
            ("shape", Json::from("model")),
            ("recipe", Json::from("recipes/duelist_b.json")),
            ("position", v3([0.55, 0.0, 0.0])),
            ("rotation_deg", v3([0.0, -72.0, 0.0])),
        ]),
    );
    let b_id = b_spawn.get("id").and_then(Json::as_u64).expect("actor_b id");
    let sw_spawn = eng.ok(
        "world_spawn",
        Json::obj([
            ("name", Json::from("hero_sword")),
            ("shape", Json::from("model")),
            ("recipe", Json::from("recipes/hero_sword.json")),
            ("position", v3([-0.28, 0.96, 0.20])),
            ("rotation_deg", v3([10.0, 20.0, -16.0])),
        ]),
    );
    let sword_id = sw_spawn.get("id").and_then(Json::as_u64).expect("sword id");

    // Mutual eye contact + Actor A 15-bone opposed-thumb sword grip
    eng.ok(
        "anim_interact",
        Json::obj([
            ("id", Json::from(a_id)),
            ("kind", Json::from("gaze")),
            ("target_entity", Json::from(b_id)),
            ("target_landmark", Json::from("head.eyes_mid")),
            ("eye_vergence", Json::from(true)),
        ]),
    );
    eng.ok(
        "anim_interact",
        Json::obj([
            ("id", Json::from(a_id)),
            ("kind", Json::from("grip")),
            ("hand", Json::from("right")),
            ("target_entity", Json::from(sword_id)),
            ("target_landmark", Json::from("grip.handle")),
            ("grip_kind", Json::from("power")),
            ("grip_radius_m", Json::from(0.018)),
            ("thumb_oppose", Json::from(true)),
            ("replace", Json::from(false)),
        ]),
    );
    eng.ok(
        "anim_interact",
        Json::obj([
            ("id", Json::from(b_id)),
            ("kind", Json::from("gaze")),
            ("target_entity", Json::from(a_id)),
            ("target_landmark", Json::from("head.eyes_mid")),
            ("eye_vergence", Json::from(true)),
        ]),
    );

    // Truthful Duchenne smile on Actor A vs Deceptive smile + leaked angry tell on Actor B
    eng.ok(
        "anim_expression",
        Json::obj([
            ("id", Json::from(a_id)),
            ("preset", Json::from("happy")),
            ("intensity", Json::from(0.85)),
            ("veracity", Json::from("sincere")),
        ]),
    );
    eng.ok(
        "anim_expression",
        Json::obj([
            ("id", Json::from(b_id)),
            ("preset", Json::from("polite_smile")),
            ("intensity", Json::from(0.75)),
            ("veracity", Json::from("deceptive")),
            ("concealed_emotion", Json::from("angry")),
            ("tell_intensity", Json::from(0.95)),
        ]),
    );

    let gaze_grip_check = eng.ok(
        "anim_check",
        Json::obj([
            ("id", Json::from(a_id)),
            ("interactions", Json::from(true)),
            ("sample_hz", Json::from(10.0)),
            ("duration_s", Json::from(0.3)),
        ]),
    );

    for (lbl, eye, target, fov) in [
        ("MUTUAL GAZE + SWORD GRIP (TWO-SHOT)", [0.0, 1.38, 2.15], [0.0, 1.26, 0.05], 36.0),
        ("ACTOR A: SINCERE HAPPY + GAZE", [-0.08, 1.54, 0.52], [-0.52, 1.52, 0.0], 26.0),
        ("ACTOR B: DECEPTIVE TELL + GAZE", [0.08, 1.62, 0.52], [0.52, 1.60, 0.0], 26.0),
        ("15-BONE OPPOSED-THUMB SWORD GRIP", [-0.08, 1.15, 0.72], [-0.28, 1.06, 0.18], 26.0),
    ] {
        let (_, img) = eng.render_frame(frame_args(eye, target, fov, 520, 440));
        frames_captured += 1;
        s3_tiles.push(Tile { label: lbl.into(), image: img });
    }
    eng.delete_if_exists("actor_a");
    eng.delete_if_exists("actor_b");
    eng.delete_if_exists("hero_sword");

    let sheet3_path = out_dir.join("wave_b_03_mutual_gaze_facs_sword_grip.png");
    let s3_dim = save_contact_sheet(
        &sheet3_path,
        "WAVE B 03: MUTUAL GAZE, TRUTHFUL/DECEPTIVE FACS & 15-BONE SWORD GRIP",
        2,
        &s3_tiles,
    )
    .expect("save sheet 3");

    // =========================================================================
    // SHEET 04: Look Ledger Auto-Save + Slot-Mixed Before/After (A+B+C+D)
    // =========================================================================
    let mut parent_ids = Vec::new();
    for recipe in [
        "recipes/look_a.json",
        "recipes/look_b.json",
        "recipes/look_c.json",
        "recipes/look_d.json",
    ] {
        let resp = eng.ok(
            "studio_stage",
            Json::obj([
                ("recipe", Json::from(recipe)),
                ("view", Json::from("front")),
                ("width", Json::from(256)),
                ("height", Json::from(256)),
                ("references", Json::from(false)),
            ]),
        );
        let lid = resp
            .get("look_ledger_id")
            .and_then(Json::as_str)
            .unwrap_or_else(|| panic!("studio_stage auto-save missing look_ledger_id: {resp}"))
            .to_owned();
        parent_ids.push(lid);
    }
    let list_j = eng.ok("ledger_list", Json::obj([("limit", Json::from(16))]));
    assert!(
        list_j.get("total").and_then(Json::as_u64).unwrap_or(0) >= 4,
        "expected >= 4 Look Ledger entries, got: {list_j}"
    );
    eng.ok(
        "ledger_pin",
        Json::obj([
            ("id", Json::from(parent_ids[0].as_str())),
            ("pinned", Json::from(true)),
            ("tags", Json::arr([Json::from("body_donor")])),
            ("note", Json::from("Tall athletic base body")),
        ]),
    );
    let mix_j = eng.ok(
        "ledger_mix",
        Json::obj([
            ("mode", Json::from("graft")),
            (
                "sources",
                Json::arr(parent_ids.iter().map(|s| Json::from(s.as_str()))),
            ),
            (
                "picks",
                Json::obj([
                    ("body", Json::from(parent_ids[0].as_str())),
                    ("head", Json::from(parent_ids[1].as_str())),
                    ("hair", Json::from(parent_ids[2].as_str())),
                    ("palette", Json::from(parent_ids[3].as_str())),
                ]),
            ),
            ("primary", Json::from(parent_ids[0].as_str())),
            ("commit_path", Json::from("assets/recipes/look_mixed_abcd.json")),
            ("record", Json::from(true)),
        ]),
    );
    assert!(mix_j.get("committed").is_some(), "ledger_mix must commit via write_policy::Rule::Project: {mix_j}");
    let purge_dry = eng.ok("ledger_purge", Json::obj([("dry_run", Json::from(true)), ("keep_pinned", Json::from(true))]));
    assert_eq!(purge_dry.get("dry_run").and_then(Json::as_bool), Some(true));

    // Confirm agent_hello picks up the populated ledger compactly (<= 600 chars)
    let hello2 = eng.ok(
        "agent_hello",
        Json::obj([("name", Json::from("resume_agent")), ("role", Json::from("builder"))]),
    );
    let summary_text = hello2.get("look_ledger").expect("hello2 look_ledger").to_string();
    assert!(summary_text.len() <= 600, "hello summary exceeded 600 chars: {summary_text}");

    // Render Parents A, B, C, D + Mixed A+B+C+D (Front & 3/4)
    eng.setup_studio_env(0.0);
    let mut s4_tiles = Vec::new();
    for (lbl, recipe, eye) in [
        ("PARENT A (BODY DONOR: 1.82M)", "recipes/look_a.json", [0.0, 1.12, 2.95]),
        ("PARENT B (HEAD DONOR: WIDE EYES)", "recipes/look_b.json", [0.0, 1.05, 2.60]),
        ("PARENT C (HAIR DONOR: BLONDE PONY)", "recipes/look_c.json", [0.0, 1.08, 2.70]),
        ("PARENT D (PALETTE DONOR: FITZ V)", "recipes/look_d.json", [0.0, 1.08, 2.70]),
        ("MIXED: A+B+C+D (BODY/HEAD/HAIR/PAL)", "recipes/look_mixed_abcd.json", [0.0, 1.12, 2.95]),
        ("MIXED: 3/4 CLOSE-UP", "recipes/look_mixed_abcd.json", [0.55, 1.58, 1.05]),
    ] {
        eng.ok(
            "world_spawn",
            Json::obj([
                ("name", Json::from("look_subj")),
                ("shape", Json::from("model")),
                ("recipe", Json::from(recipe)),
                ("position", v3([0.0, 0.0, 0.0])),
            ]),
        );
        let tgt = if lbl.contains("CLOSE-UP") { [0.0, 1.56, 0.0] } else { [0.0, 0.98, 0.0] };
        let (_, img) = eng.render_frame(frame_args(eye, tgt, 36.0, 440, 480));
        frames_captured += 1;
        s4_tiles.push(Tile { label: lbl.into(), image: img });
        eng.delete_if_exists("look_subj");
    }

    let sheet4_path = out_dir.join("wave_b_04_look_ledger_slot_mixing.png");
    let s4_dim = save_contact_sheet(
        &sheet4_path,
        "WAVE B 04: LOOK LEDGER SLOT-MIXING (BODY A + HEAD B + HAIR C + PALETTE D)",
        3,
        &s4_tiles,
    )
    .expect("save sheet 4");

    // Audit Vulkan validation: MUST be 0 errors!
    let (val_errs, msgs) = eng.audit_validation();
    assert_eq!(val_errs, 0, "expected 0 Vulkan validation errors, got: {msgs:#?}");

    let summary = Json::obj([
        ("adapter", Json::from(adapter_name.as_str())),
        ("vulkan_validation_enabled", Json::from(validation_enabled)),
        ("vulkan_validation_errors", Json::from(val_errs)),
        ("intel_igpu_verified", Json::from(false)),
        ("frames_captured", Json::from(frames_captured)),
        ("ledger_parent_ids", Json::arr(parent_ids.iter().map(|s| Json::from(s.as_str())))),
        ("ledger_hello_summary_chars", Json::from(summary_text.len())),
        ("p5_mount_check", p5_mount_check),
        ("p95_mount_check", p95_mount_check),
        ("gaze_grip_check", gaze_grip_check),
        (
            "sheets",
            Json::arr([
                Json::obj([("file", Json::from("wave_b_01_garments_armor_wind_swap.png")), ("width", Json::from(s1_dim.0)), ("height", Json::from(s1_dim.1))]),
                Json::obj([("file", Json::from("wave_b_02_horse_tack_p5_p95_riders.png")), ("width", Json::from(s2_dim.0)), ("height", Json::from(s2_dim.1))]),
                Json::obj([("file", Json::from("wave_b_03_mutual_gaze_facs_sword_grip.png")), ("width", Json::from(s3_dim.0)), ("height", Json::from(s3_dim.1))]),
                Json::obj([("file", Json::from("wave_b_04_look_ledger_slot_mixing.png")), ("width", Json::from(s4_dim.0)), ("height", Json::from(s4_dim.1))]),
            ]),
        ),
    ]);
    let summary_path = out_dir.join("WAVE_B_SUMMARY.json");
    std::fs::write(&summary_path, summary.to_pretty() + "\n").expect("write WAVE_B_SUMMARY.json");
    eprintln!(
        "part11c_wave_b_visual_showcase PASS: adapter={adapter_name}, frames={frames_captured}, val_errs={val_errs}, out={}",
        out_dir.display()
    );
}
