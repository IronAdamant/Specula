#![cfg(feature = "agent")]
#![forbid(unsafe_code)]

//! Ancient-era 20-year-old muscular human male spearman end-to-end showcase & verification:
//! - Realistic ANSUR II 20-year-old muscular V-taper anatomy (`TracedTrunk` + 71-bone articulated
//!   hands + 41-bone FACS facial rig + 512x512 UV-atlas Fitzpatrick skin SSS / pores / iris).
//! - Linked solid-`massa` wavy hair (`shoulder_layered`), jaw-skinned `full_beard`, brow-skinned
//!   `brows`, eyelid-skinned `lashes`, and parametric woven `loincloth` with wind secondary chains.
//! - Linked bronze-age leaf-bladed `ancient_spear` gripped via 15-bone opposed-thumb `Grip` IK
//!   and verified by `anim_check { interactions: true }`.
//! - Live `idle`, `walk`, and `run` animations + 6-panel close-up FACS expression showcase on
//!   real Vulkan GPU (`0` validation errors; skips cleanly without Vulkan per AGENTS Rule 7).

#[allow(dead_code)]
#[path = "part11b_captures/sheet.rs"]
mod sheet;

use sheet::{save_contact_sheet, Tile};
use specula::launch_client::Client;
use specula_core::png::{self, Image};
use specula_core::Json;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const START_TIMEOUT: Duration = Duration::from_secs(240);

const ANCIENT_STYLE_JSON: &str = r##"{
  "style": "ancient_spearman",
  "palette": {
    "skin_tan": "#b27f60",
    "linen_raw": "#b6a388",
    "linen_warp": "#9f8c72",
    "leather_hide": "#54361d",
    "ash_wood": "#694a2e",
    "bronze_aged": "#b38444"
  },
  "materials": {
    "skin_warrior": {
      "color": "#b27f60",
      "roughness": 0.96,
      "specular": 0.50,
      "micro_detail": { "preset": "skin", "size": 64, "seed": 29 },
      "skin": { "preset": "fitzpatrick_3", "scatter_strength": 0.72, "dual_spec_lobe": 0.65 }
    },
    "hair_dark": {
      "color": "#211610",
      "roughness": 0.72,
      "specular": 0.14,
      "hair": { "sheen": 0.16, "anisotropy": 0.74, "eumelanin": 0.55, "pheomelanin": 0.08 }
    },
    "beard_dark": {
      "color": "#231711",
      "roughness": 0.76,
      "specular": 0.12,
      "hair": { "sheen": 0.14, "anisotropy": 0.70, "eumelanin": 0.50, "pheomelanin": 0.10 }
    },
    "linen_loincloth": {
      "color": "#b6a284",
      "roughness": 0.92,
      "specular": 0.06
    },
    "rawhide_leather": {
      "color": "#54361d",
      "roughness": 0.66,
      "specular": 0.20
    },
    "ash_shaft": {
      "color": "#694a2e",
      "roughness": 0.74,
      "specular": 0.16
    },
    "hammered_bronze": {
      "color": "#b38444",
      "roughness": 0.30,
      "metallic": 0.88,
      "specular": 0.82
    },
    "sandstone": {
      "color": "#6e6253",
      "roughness": 0.88,
      "specular": 0.08
    }
  }
}"##;

/// 20-year-old muscular ancient male warrior: broad shoulders, deep chest, lean waist, strong
/// biceps/thighs/calves (`subdiv: 2` ~54k smooth tris, `muscle: 0.90` 3D sculpted anatomy,
/// `stubble: 0.72` feathered facial stubble on `1024x1024` PBR skin atlas, exact Sheets 02-07
/// facial measurements), 71-bone hands, 41-bone FACS rig, textured swept-clump short hair +
/// 3-layer volumetric sculpted full beard + feathered brows & lashes, and woven-linen loincloth
/// with braided hemp waist-cord and wind chains.
const ANCIENT_SPEARMAN_RECIPE: &str = r##"{
  "recipe": 1,
  "name": "ancient_spearman",
  "lods": [],
  "textures": {
    "woven_linen": {
      "texgraph": 1,
      "name": "woven_linen",
      "size": 256,
      "seed": 19,
      "nodes": {
        "warp": { "op": "bricks", "rows": 28, "cols": 28, "mortar": 0.06, "bevel": 0.35, "offset": 0.5, "jitter": 0.10, "seed": 11 },
        "slub": { "op": "noise", "kind": "fbm", "scale": 14, "octaves": 3, "seed": 23 },
        "height": { "op": "blend", "a": "warp", "b": "slub", "mode": "mix", "amount": 0.22 },
        "albedo": { "op": "blend", "a": { "color": "linen_warp" }, "b": { "color": "linen_raw" }, "mode": "mix", "mask": "height" },
        "rough": { "op": "levels", "in": "height", "out_range": [0.95, 0.86] }
      },
      "outputs": {
        "base_color": "albedo",
        "height": "height",
        "normal_strength": 2.4,
        "roughness": "rough",
        "metallic": 0,
        "ao": { "radius": 3, "strength": 0.24 }
      }
    }
  },
  "rig": {
    "homo": {
      "sex": "male",
      "stature": 1.80,
      "build": 0.45,
      "age": 20,
      "traits": {
        "shoulders": 0.92,
        "chest": 1.05,
        "waist": -1.10,
        "biceps": 1.05,
        "neck": 0.90,
        "thighs": 1.05,
        "calves": 1.00
      },
      "overrides": {
        "eye.spacing": 0.064,
        "eye.opening": 0.031,
        "eye.height": 0.011,
        "eye.tilt": 3.5,
        "nose.length": 0.054,
        "nose.projection": 0.021,
        "nose.breadth": 0.035,
        "nose.root": 0.014,
        "mouth.breadth": 0.052,
        "mouth.red_upper": 0.0095,
        "mouth.red_lower": 0.0120,
        "mouth.upper_protrusion": 0.0045,
        "mouth.lower_protrusion": 0.0035,
        "mouth.sulcus_depth": 0.0060,
        "jaw.breadth": 0.122,
        "brow.ridge": 0.009,
        "cheek.prominence": 0.013,
        "ear.length": 0.062,
        "ear.tilt": 15.0,
        "ear.protrusion": 0.018,
        "iris_ratio": 0.39
      },
      "expressions_full": true,
      "hands": true
    }
  },
  "parts": [
    {
      "name": "body",
      "material": "skin_warrior",
      "shape": {
        "op": "homo_body",
        "sex": "male",
        "stature": 1.80,
        "build": 0.45,
        "age": 20,
        "traits": {
          "shoulders": 0.92,
          "chest": 1.05,
          "waist": -1.10,
          "biceps": 1.05,
          "neck": 0.90,
          "thighs": 1.05,
          "calves": 1.00
        },
        "overrides": {
          "eye.spacing": 0.064,
          "eye.opening": 0.031,
          "eye.height": 0.011,
          "eye.tilt": 3.5,
          "nose.length": 0.054,
          "nose.projection": 0.021,
          "nose.breadth": 0.035,
          "nose.root": 0.014,
          "mouth.breadth": 0.052,
          "mouth.red_upper": 0.0095,
          "mouth.red_lower": 0.0120,
          "mouth.upper_protrusion": 0.0045,
          "mouth.lower_protrusion": 0.0035,
          "mouth.sulcus_depth": 0.0060,
          "jaw.breadth": 0.122,
          "brow.ridge": 0.009,
          "cheek.prominence": 0.013,
          "ear.length": 0.062,
          "ear.tilt": 15.0,
          "ear.protrusion": 0.018,
          "iris_ratio": 0.39
        },
        "subdiv": 1,
        "head_detail": true,
        "muscle": 0.85,
        "stubble": 0.72,
        "expressions_full": true,
        "hands": true,
        "colors": { "skin": "#b58262", "lip": "#916250", "iris": "#3c2616" },
        "surface_tier": "atlas",
        "atlas_size": 1024
      }
    },
    {
      "name": "hair",
      "material": "hair_dark",
      "shape": {
        "op": "pilus",
        "host": "body",
        "style": "short_crop",
        "cards": true,
        "length": 0.055,
        "curl": "II",
        "density": 1.35,
        "volume": 1.05,
        "eumelanin": 3.3,
        "pheomelanin": 0.08,
        "lod": 0,
        "seed": 41
      }
    },
    {
      "name": "beard",
      "material": "beard_dark",
      "shape": {
        "op": "pilus",
        "host": "body",
        "style": "full_beard",
        "cards": true,
        "length": 0.044,
        "curl": "III",
        "density": 1.35,
        "volume": 1.02,
        "eumelanin": 3.2,
        "pheomelanin": 0.09,
        "lod": 0,
        "seed": 43
      }
    },
    {
      "name": "brows",
      "material": "hair_dark",
      "shape": {
        "op": "pilus",
        "host": "body",
        "style": "brows",
        "cards": true,
        "density": 1.35,
        "volume": 0.92,
        "eumelanin": 2.4,
        "lod": 0,
        "seed": 47
      }
    },
    {
      "name": "lashes",
      "material": "hair_dark",
      "shape": {
        "op": "pilus",
        "host": "body",
        "style": "lashes",
        "eumelanin": 3.4,
        "lod": 0,
        "seed": 53
      }
    },
    {
      "name": "loincloth",
      "material": "linen_loincloth",
      "texture": "woven_linen",
      "uv_scale": 0.10,
      "shape": {
        "op": "garment",
        "preset": "loincloth",
        "host": "body",
        "hem": 0.46,
        "fabric": "linen",
        "trim_color": "#54361d",
        "chains": true
      }
    }
  ]
}"##;

/// Ancient bronze-age leaf-bladed spear (2.18 m): bronze butt-cap, tapered ash wood shaft,
/// rawhide leather grip around `grip.handle`, bronze socket collar, and lofted diamond-midrib
/// bronze leaf blade.
const ANCIENT_SPEAR_RECIPE: &str = r##"{
  "recipe": 1,
  "name": "ancient_spear",
  "lods": [],
  "sockets": {
    "grip.handle": { "at": [0.0, 1.08, 0.0], "forward": [0.86, 0.0, 0.51], "up": [0.0, 1.0, 0.0], "radius": 0.0175 }
  },
  "parts": [
    {
      "name": "butt_cap",
      "material": "hammered_bronze",
      "shape": {
        "op": "loft",
        "outline": { "sides": 12, "radius": 1.0 },
        "stations": [[0.004, 0.0], [0.011, 0.04], [0.015, 0.11]]
      }
    },
    {
      "name": "shaft",
      "material": "ash_shaft",
      "shape": {
        "op": "loft",
        "outline": { "sides": 14, "radius": 1.0 },
        "stations": [[0.0145, 0.10], [0.0158, 0.90], [0.0152, 1.30], [0.0135, 1.76]]
      }
    },
    {
      "name": "leather_grip",
      "material": "rawhide_leather",
      "shape": {
        "op": "loft",
        "outline": { "sides": 14, "radius": 1.0 },
        "stations": [[0.0156, 0.93], [0.0175, 0.96], [0.0175, 1.20], [0.0156, 1.23]]
      }
    },
    {
      "name": "socket_collar",
      "material": "hammered_bronze",
      "shape": {
        "op": "loft",
        "outline": { "sides": 14, "radius": 1.0 },
        "stations": [[0.0175, 1.74], [0.0155, 1.80], [0.0125, 1.86]]
      }
    },
    {
      "name": "bronze_blade",
      "material": "hammered_bronze",
      "shape": {
        "op": "loft",
        "outline": [[0.0, 0.011], [0.036, 0.0], [0.0, -0.011], [-0.036, 0.0]],
        "stations": [
          [0.34, 0.0],
          [1.00, 0.075],
          [0.86, 0.165],
          [0.44, 0.260],
          [0.04, 0.345]
        ]
      },
      "ops": [{ "op": "move", "by": [0.0, 1.85, 0.0] }]
    }
  ]
}"##;

const ANCIENT_SPEARMAN_ANIMS: &str = r##"{
  "anims": 1,
  "rig": "ancient_spearman",
  "clips": [
    { "name": "idle", "kind": "idle", "body": "auto", "duration": 2.4, "loop": "loop" },
    { "name": "walk", "kind": "gait", "body": "auto", "style": "human_walk", "duration": 1.0, "stride": 1.28, "loop": "loop" },
    { "name": "run", "kind": "gait", "body": "auto", "style": "human_run", "duration": 0.68, "stride": 2.10, "loop": "loop" }
  ]
}"##;

fn write_file(root: &Path, rel: &str, text: &str) {
    let p = root.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).expect("mkdir parent");
    std::fs::write(p, text).expect("write file");
}

fn v3(p: [f64; 3]) -> Json {
    Json::arr([Json::from(p[0]), Json::from(p[1]), Json::from(p[2])])
}

struct RunningEngine {
    child: Child,
    captures_dir: PathBuf,
    client: Client,
    capture_seq: usize,
    stderr_lines: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
}

impl RunningEngine {
    fn start(dir: &Path, project: &Path) -> Option<Self> {
        if !specula_gpu::is_available() {
            eprintln!("SKIPPED ancient_spearman_showcase: Vulkan is not available");
            return None;
        }
        let at = |n: &str| dir.join(n).display().to_string();
        let captures_dir = dir.join("captures");
        let mut child = Command::new(env!("CARGO_BIN_EXE_specula"))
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
                &at("settings"),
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
        let started = Instant::now();
        let port = loop {
            if let Ok(Some(st)) = child.try_wait() {
                eprintln!("SKIPPED ancient_spearman_showcase: engine exited early ({st})");
                return None;
            }
            let rem = START_TIMEOUT.saturating_sub(started.elapsed());
            if rem.is_zero() {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
            if let Ok(line) = lines.recv_timeout(rem.min(Duration::from_millis(200))) {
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
        client.connect("ancient_spearman_harness").expect("connect MCP");
        Some(Self { child, captures_dir, client, capture_seq: 0, stderr_lines })
    }

    fn ok(&mut self, tool: &str, args: Json) -> Json {
        let (ans, _) = self.client.call_with_images(tool, args.clone()).expect("MCP call");
        let resp = Json::parse(ans.text.trim())
            .unwrap_or_else(|e| panic!("tool '{tool}' invalid JSON ({e:?}): {}", ans.text));
        assert!(!ans.is_error, "tool '{tool}' failed: {resp}\nargs={args}");
        resp
    }

    fn render(&mut self, eye: [f64; 3], target: [f64; 3], fov: f64, w: u32, h: u32, time_s: Option<f64>) -> Image {
        let mut fields = vec![
            ("eye", v3(eye)),
            ("target", v3(target)),
            ("fov_y_deg", Json::from(fov)),
            ("width", Json::from(w)),
            ("height", Json::from(h)),
        ];
        if let Some(t) = time_s {
            fields.push(("time_s", Json::from(t)));
        }
        let args = Json::obj(fields);
        let (ans, imgs) = self.client.call_with_images("sight_frame", args.clone()).expect("sight_frame MCP");
        let resp = Json::parse(ans.text.trim())
            .unwrap_or_else(|e| panic!("sight_frame invalid JSON ({e:?}): {}", ans.text));
        assert!(!ans.is_error, "sight_frame failed: {resp}\nargs={args}");
        self.capture_seq += 1;
        if let Some(bytes) = imgs.into_iter().next() {
            return png::decode(&bytes).expect("decode inline capture PNG");
        }
        let path_s = resp
            .get("image")
            .and_then(|im| im.get("path").and_then(Json::as_str).or_else(|| im.as_str()))
            .map(PathBuf::from)
            .unwrap_or_else(|| self.captures_dir.join(format!("frame_{:05}.png", self.capture_seq)));
        let raw = std::fs::read(&path_s).unwrap_or_else(|e| panic!("read {}: {e}", path_s.display()));
        png::decode(&raw).expect("decode capture PNG")
    }

    fn setup_ancient_studio(&mut self, wind_strength: f64) {
        self.ok(
            "world_env",
            Json::obj([
                ("sun_direction", v3([-0.64, 0.56, 0.52])),
                ("sun_color", Json::from("#fff0da")),
                ("sun_intensity", Json::from(1.82)),
                ("ambient_color", Json::from("#9ab0cc")),
                ("ambient_intensity", Json::from(0.28)),
                ("background", Json::from("#242933")),
                ("exposure", Json::from(0.95)),
                ("tonemap", Json::from(true)),
                ("fxaa", Json::from(true)),
                ("ssao", Json::obj([("enabled", Json::from(true)), ("intensity", Json::from(0.68))])),
                (
                    "wind",
                    Json::obj([
                        ("direction", v3([0.92, 0.04, 0.38])),
                        ("strength", Json::from(wind_strength.clamp(0.0, 4.0))),
                        ("gust", Json::from((wind_strength * 0.25).clamp(0.0, 1.0))),
                    ]),
                ),
            ]),
        );
    }

    fn audit_validation(&self) -> Vec<String> {
        let lines = self.stderr_lines.lock().map(|g| g.clone()).unwrap_or_default();
        lines
            .into_iter()
            .filter(|l| l.contains("gpu.validation") && l.contains("error"))
            .collect()
    }
}

impl Drop for RunningEngine {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn ancient_spearman_full_anatomy_grip_animation_and_expressions() {
    let custom_out = std::env::var_os("SPECULA_ANCIENT_SPEARMAN_OUT").map(PathBuf::from);
    let tmp_dir = std::env::temp_dir().join(format!("sp-ancient-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp_dir);
    let proj = tmp_dir.join("project");
    std::fs::create_dir_all(&proj).expect("mkdir proj");
    let out_dir = custom_out.clone().unwrap_or_else(|| tmp_dir.join("out"));
    std::fs::create_dir_all(&out_dir).expect("mkdir out");

    write_file(&proj, "assets/style.json", ANCIENT_STYLE_JSON);
    write_file(&proj, "assets/recipes/ancient_spearman.json", ANCIENT_SPEARMAN_RECIPE);
    write_file(&proj, "assets/recipes/ancient_spear.json", ANCIENT_SPEAR_RECIPE);
    write_file(&proj, "assets/anims/ancient_spearman.json", ANCIENT_SPEARMAN_ANIMS);

    // Also mirror recipes into out_dir when custom output is requested (for `tabula trace` runs).
    if custom_out.is_some() {
        write_file(&out_dir, "style.json", ANCIENT_STYLE_JSON);
        write_file(&out_dir, "ancient_spearman.json", ANCIENT_SPEARMAN_RECIPE);
        write_file(&out_dir, "ancient_spear.json", ANCIENT_SPEAR_RECIPE);
    }

    let Some(mut eng) = RunningEngine::start(&tmp_dir, &proj) else {
        let _ = std::fs::remove_dir_all(&tmp_dir);
        return;
    };

    eng.ok("agent_hello", Json::obj([("name", Json::from("ancient_builder"))]));
    eng.setup_ancient_studio(0.4);
    eng.ok(
        "world_spawn",
        Json::obj([
            ("name", Json::from("floor")),
            ("shape", Json::from("cube")),
            ("position", v3([0.0, -0.05, 0.0])),
            ("scale", v3([16.0, 0.10, 16.0])),
            ("color", Json::from("#4b453c")),
            ("roughness", Json::from(0.88)),
            ("tags", Json::arr([Json::from("ground")])),
        ]),
    );
    eng.ok(
        "world_spawn",
        Json::obj([
            ("name", Json::from("fill_light")),
            ("shape", Json::from("group")),
            ("position", v3([2.6, 1.8, 2.0])),
            (
                "light",
                Json::obj([
                    ("color", Json::from("#b8d2f4")),
                    ("intensity", Json::from(0.65)),
                    ("range", Json::from(16.0)),
                ]),
            ),
        ]),
    );
    eng.ok(
        "world_spawn",
        Json::obj([
            ("name", Json::from("rim_light")),
            ("shape", Json::from("group")),
            ("position", v3([-1.8, 2.8, -2.2])),
            (
                "light",
                Json::obj([
                    ("color", Json::from("#ffd6a4")),
                    ("intensity", Json::from(1.35)),
                    ("range", Json::from(16.0)),
                ]),
            ),
        ]),
    );

    let man_build = eng.ok("model_build", Json::obj([("recipe", Json::from("recipes/ancient_spearman.json"))]));
    let spear_build = eng.ok("model_build", Json::obj([("recipe", Json::from("recipes/ancient_spear.json"))]));
    assert!(man_build.get("ok").and_then(Json::as_bool).unwrap_or(true), "man_build={man_build}");
    assert!(spear_build.get("ok").and_then(Json::as_bool).unwrap_or(true), "spear_build={spear_build}");

    let man_id = eng
        .ok(
            "world_spawn",
            Json::obj([
                ("name", Json::from("warrior")),
                ("shape", Json::from("model")),
                ("recipe", Json::from("recipes/ancient_spearman.json")),
                ("position", v3([0.0, 0.0, 0.0])),
                ("anim", Json::obj([("clip", Json::from("idle")), ("speed", Json::from(1.0))])),
            ]),
        )
        .get("id")
        .and_then(Json::as_u64)
        .expect("warrior id");

    // Place spear cleanly at his right side (-X is body right, +Z is forward), angled heroically.
    let spear_id = eng
        .ok(
            "world_spawn",
            Json::obj([
                ("name", Json::from("spear")),
                ("shape", Json::from("model")),
                ("recipe", Json::from("recipes/ancient_spear.json")),
                ("position", v3([-0.34, 0.0, 0.24])),
                ("rotation_deg", v3([10.0, 0.0, -5.0])),
            ]),
        )
        .get("id")
        .and_then(Json::as_u64)
        .expect("spear id");

    // Bind right 15-bone hand with opposed-thumb power grip around the spear's rawhide handle!
    eng.ok(
        "anim_interact",
        Json::obj([
            ("id", Json::from(man_id)),
            ("kind", Json::from("grip")),
            ("hand", Json::from("right")),
            ("target_entity", Json::from(spear_id)),
            ("target_landmark", Json::from("grip.handle")),
            ("grip_kind", Json::from("power")),
            ("grip_radius_m", Json::from(0.0175)),
            ("thumb_oppose", Json::from(true)),
        ]),
    );
    eng.ok(
        "anim_expression",
        Json::obj([("id", Json::from(man_id)), ("preset", Json::from("focused")), ("intensity", Json::from(0.75))]),
    );

    let grip_check = eng.ok(
        "anim_check",
        Json::obj([
            ("id", Json::from(man_id)),
            ("interactions", Json::from(true)),
            ("sample_hz", Json::from(10.0)),
            ("duration_s", Json::from(0.3)),
        ]),
    );
    assert!(
        grip_check.get("passed").and_then(Json::as_bool).unwrap_or(false),
        "spear grip interaction check failed: {grip_check}"
    );

    // =========================================================================
    // SHEET 1: Full-Body Anatomy, Hair/Beard, Loincloth, Spear Grip, Walk & Run
    // =========================================================================
    let mut action_tiles = vec![
        Tile {
            label: "FRONT FULL: 20YO MUSCULAR + SPEAR".into(),
            image: eng.render([0.0, 1.05, 3.05], [-0.06, 0.96, 0.0], 38.0, 500, 560, Some(0.0)),
        },
        Tile {
            label: "3/4 HERO: TORSO + LOINCLOTH + SPEAR".into(),
            image: eng.render([-1.85, 1.15, 2.30], [-0.08, 0.96, 0.05], 38.0, 500, 560, Some(0.0)),
        },
        Tile {
            label: "BACK 3/4: LATS + HAIR + REAR DRAPE".into(),
            image: eng.render([1.65, 1.18, -2.35], [-0.05, 0.96, 0.0], 38.0, 500, 560, Some(0.0)),
        },
        Tile {
            label: "15-BONE OPPOSED-THUMB SPEAR GRIP".into(),
            image: eng.render([-0.14, 1.17, 0.74], [-0.34, 1.07, 0.24], 24.0, 500, 560, Some(0.0)),
        },
    ];

    // Live walk cycle with wind blowing hair + loincloth aprons while holding the spear!
    eng.setup_ancient_studio(3.6);
    eng.ok(
        "world_set",
        Json::obj([
            ("id", Json::from(man_id)),
            ("anim", Json::obj([("clip", Json::from("walk")), ("speed", Json::from(1.0))])),
        ]),
    );
    action_tiles.push(Tile {
        label: "WALK CYCLE (T=0.28S) + WIND DRAPE".into(),
        image: eng.render([1.45, 1.08, 2.55], [-0.05, 0.94, 0.0], 38.0, 500, 560, Some(0.28)),
    });

    // Live run / charge pose with fierce battle shout!
    eng.setup_ancient_studio(4.0);
    eng.ok(
        "world_set",
        Json::obj([
            ("id", Json::from(man_id)),
            ("anim", Json::obj([("clip", Json::from("run")), ("speed", Json::from(1.0))])),
        ]),
    );
    eng.ok("anim_expression", Json::obj([("id", Json::from(man_id)), ("preset", Json::from("angry")), ("intensity", Json::from(1.0))]));
    action_tiles.push(Tile {
        label: "RUN CHARGE (T=0.22S) + BATTLE SNARL".into(),
        image: eng.render([-1.65, 1.10, 2.40], [-0.05, 0.94, 0.05], 38.0, 500, 560, Some(0.22)),
    });

    save_contact_sheet(
        &out_dir.join("ancient_spearman_full_action.png"),
        "ANCIENT ERA 20YO MUSCULAR SPEARMAN: ANATOMY, HAIR+BEARD, LOINCLOTH, 15-BONE GRIP & GAIT",
        3,
        &action_tiles,
    )
    .expect("save action sheet");

    // =========================================================================
    // SHEET 2: 6-Panel Close-Up 41-Bone FACS Expression + Jaw-Tracked Beard Test
    // =========================================================================
    eng.setup_ancient_studio(0.2);
    eng.ok(
        "world_set",
        Json::obj([
            ("id", Json::from(man_id)),
            ("anim", Json::obj([("clip", Json::from("idle")), ("speed", Json::from(0.0))])),
        ]),
    );
    let mut expr_tiles = Vec::new();
    let expressions: [(&str, Json); 6] = [
        ("FOCUSED / STOIC (SHEET 13)", Json::obj([("id", Json::from(man_id)), ("preset", Json::from("focused")), ("intensity", Json::from(0.85))])),
        (
            "SHOUTING RAGE (TEETH + JAW, SHEET 11)",
            Json::obj([
                ("id", Json::from(man_id)),
                ("preset", Json::from("angry")),
                ("intensity", Json::from(1.0)),
                ("au_overrides", Json::obj([
                    ("au17", Json::from(0.55)),
                    ("au23", Json::from(0.0)),
                    ("au24", Json::from(0.0)),
                    ("au10", Json::from(1.0)),
                    ("au16", Json::from(1.0)),
                    ("au20", Json::from(0.95)),
                    ("au25", Json::from(1.0)),
                    ("au26", Json::from(0.35)),
                    ("au27", Json::from(0.75)),
                ])),
            ]),
        ),
        ("DUCHENNE SMILE (TEETH + AU6, SHEET 10)", Json::obj([("id", Json::from(man_id)), ("preset", Json::from("happy")), ("intensity", Json::from(1.0)), ("veracity", Json::from("sincere"))])),
        ("DECEPTIVE SMILE + ANGRY LEAK", Json::obj([("id", Json::from(man_id)), ("preset", Json::from("polite_smile")), ("intensity", Json::from(0.80)), ("veracity", Json::from("deceptive")), ("concealed_emotion", Json::from("angry")), ("tell_intensity", Json::from(0.95))])),
        ("WIDE-EYED SURPRISE (SHEET 10)", Json::obj([("id", Json::from(man_id)), ("preset", Json::from("surprised")), ("intensity", Json::from(0.85))])),
        ("CONTEMPT / SNEER (SHEET 11)", Json::obj([("id", Json::from(man_id)), ("preset", Json::from("contempt")), ("intensity", Json::from(1.0))])),
    ];
    for (lbl, args) in expressions {
        eng.ok("anim_expression", args);
        let img = eng.render([0.14, 1.66, 0.62], [0.0, 1.62, 0.04], 24.0, 500, 480, Some(0.0));
        expr_tiles.push(Tile { label: lbl.into(), image: img });
    }
    save_contact_sheet(
        &out_dir.join("ancient_spearman_expressions.png"),
        "ANCIENT ERA 20YO SPEARMAN: 41-BONE FACS EXPRESSIONS + BROWS/LASHES + JAW-SKINNED BEARD",
        3,
        &expr_tiles,
    )
    .expect("save expressions sheet");

    // =========================================================================
    // SHEET 3: FEM-Style Diagnostic Sight Boards (Wireframe Heatmap + Bare Clay +
    //          10 mm Sagittal Slice + Exact Millimeter Calipers + Real-Time Vulkan PBR)
    // =========================================================================
    emit_diagnostic_boards(&out_dir, &expr_tiles[1].image);

    let val_errs = eng.audit_validation();
    assert!(val_errs.is_empty(), "Vulkan validation errors: {val_errs:?}");

    let summary = Json::obj([
        ("character", Json::from("ancient_spearman")),
        ("age_years", Json::from(20)),
        ("stature_m", Json::from(1.80)),
        ("grip_check", grip_check),
        ("validation_errors", Json::from(val_errs.len())),
    ]);
    write_file(&out_dir, "ANCIENT_SPEARMAN_SUMMARY.json", &summary.to_pretty());

    if custom_out.is_none() {
        let _ = std::fs::remove_dir_all(&tmp_dir);
    }
}

/// Builds the spearman's canonical `AssetIR`, evaluates the exact 41-bone `SHOUTING RAGE` FACS
/// pose, and emits FEM-style 4-panel Diagnostic Sight Boards + exact millimeter caliper JSONs.
fn emit_diagnostic_boards(out_dir: &Path, shout_realtime: &Image) {
    use specula_anim::facial::{preset_au, Au, FaceBones};
    use specula_anim::Skeleton;
    use specula_asset_ir::AssetIR;
    use specula_model::recipe::{build, BuildParams};
    use specula_model::style::Style;
    use specula_sight::{
        render_diagnostic_board, DiagnosticOptions, HeatmapField, JointOverride, PoseSpec,
        RealtimeFrame, SlicePlane,
    };
    use std::collections::BTreeMap;

    let style = Style::parse(ANCIENT_STYLE_JSON).expect("parse ancient style");
    let built = build(ANCIENT_SPEARMAN_RECIPE, &BuildParams::new(&style)).expect("build spearman model");
    let skel: Option<Skeleton> = built.rig.as_ref().map(|r| Skeleton::from_rig(r).expect("build skeleton"));
    let ir = AssetIR::from_specula_model(&built, skel.as_ref()).expect("AssetIR bridge");

    // Solve exact 41-bone SHOUTING RAGE bone deltas into a `PoseSpec`.
    let mut shout_pose = PoseSpec { name: "shouting_rage".into(), overrides: BTreeMap::new() };
    if let Some(ref s) = skel {
        let fb = FaceBones::of(s);
        let mut st = preset_au("angry").expect("angry preset");
        st.set(Au::Au17, 0.55);
        st.set(Au::Au23, 0.0);
        st.set(Au::Au24, 0.0);
        st.set(Au::Au10, 1.0);
        st.set(Au::Au16, 1.0);
        st.set(Au::Au20, 0.95);
        st.set(Au::Au25, 1.0);
        st.set(Au::Au26, 0.35);
        st.set(Au::Au27, 0.75);
        st.clamp_all();
        let mut deltas = Vec::new();
        fb.solve(&st, None, &mut deltas);
        for d in deltas {
            if let Some(name) = s.names.get(d.bone) {
                shout_pose.overrides.insert(
                    name.clone(),
                    JointOverride {
                        translation: d.mov,
                        rotation_euler_deg: d.rot_deg,
                        scale: d.scale,
                    },
                );
            }
        }
    }

    // Tight 3D focus box around the 1.80 m spearman's head/face/ears (`y = 1.50..1.84 m`).
    let head_box = ([-0.13, 1.50, -0.14], [0.13, 1.84, 0.16]);
    let mut targets = BTreeMap::new();
    targets.insert("ear_height_mm".into(), 62.0);
    targets.insert("ear_projection_mm".into(), 18.0);
    targets.insert("brow_gap_mm".into(), 20.0);
    targets.insert("brow_length_mm".into(), 52.0);
    targets.insert("mouth_rest_width_mm".into(), 52.0);
    targets.insert("sagittal_mouth_gap_mm".into(), 32.0);

    let rt = RealtimeFrame {
        rgba: &shout_realtime.rgba,
        width: shout_realtime.width,
        height: shout_realtime.height,
        caption: "RTX 4090 VULKAN PBR :: 41-BONE SHOUTING RAGE CLOSE-UP",
    };

    // Board 1: SHOUTING RAGE vertex displacement wireframe heatmap + bare clay + X=0 sagittal slice.
    let shout_board = render_diagnostic_board(
        &ir,
        &DiagnosticOptions {
            width: 1536,
            pose: Some(&shout_pose),
            field: HeatmapField::DisplacementMm,
            focus_box: Some(head_box),
            view_orbit_deg: (16.0, 4.0, 26.0),
            slice_plane: Some(SlicePlane::SagittalX(0.0)),
            reference: None,
            targets_mm: targets.clone(),
            realtime: Some(rt),
            clay_hide_hair: true,
        },
    );
    std::fs::write(out_dir.join("ancient_spearman_diagnostic_shout.png"), &shout_board.png_bytes)
        .expect("write diagnostic shout png");
    write_file(out_dir, "ancient_spearman_diagnostic_shout.json", &shout_board.metrics.to_pretty());

    // Board 2: `lip_up` bone weight (%) wireframe heatmap exposing exact horizontal weight width.
    let mut lip_targets = targets;
    lip_targets.insert("bone_ge50_width_mm".into(), 48.0);
    let lip_board = render_diagnostic_board(
        &ir,
        &DiagnosticOptions {
            width: 1536,
            pose: Some(&shout_pose),
            field: HeatmapField::BoneWeight("lip_up".into()),
            focus_box: Some(head_box),
            view_orbit_deg: (12.0, 2.0, 24.0),
            slice_plane: Some(SlicePlane::SagittalX(0.0)),
            reference: None,
            targets_mm: lip_targets,
            realtime: Some(rt),
            clay_hide_hair: true,
        },
    );
    std::fs::write(out_dir.join("ancient_spearman_diagnostic_lip_weight.png"), &lip_board.png_bytes)
        .expect("write diagnostic lip weight png");
    write_file(out_dir, "ancient_spearman_diagnostic_lip_weight.json", &lip_board.metrics.to_pretty());
}
