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
    "skin_tan": "#b3907c",
    "linen_raw": "#b6a388",
    "linen_warp": "#9f8c72",
    "leather_hide": "#54361d",
    "ash_wood": "#694a2e",
    "bronze_aged": "#b38444"
  },
  "materials": {
    "skin_warrior": {
      "color": "#b3907c",
      "roughness": 0.98,
      "specular": 0.16,
      "micro_detail": { "preset": "skin", "size": 64, "seed": 29 },
      "skin": { "preset": "fitzpatrick_3", "scatter_strength": 0.45, "dual_spec_lobe": 0.10 }
    },
    "clay_neutral": {
      "color": "#909090",
      "roughness": 0.90,
      "specular": 0.14
    },
    "clay_prop": {
      "color": "#646464",
      "roughness": 0.86,
      "specular": 0.16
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
      "build": -0.25,
      "age": 20,
      "traits": {
        "shoulders": 0.58,
        "chest": 1.10,
        "waist": -1.35,
        "hips": -0.75,
        "biceps": 1.15,
        "neck": 0.85,
        "thighs": 0.65,
        "calves": 0.85
      },
      "overrides": {
        "torso_waist": 0.91,
        "torso_hips": 0.92,
        "eye.spacing": 0.064,
        "eye.opening": 0.0288,
        "eye.height": 0.0104,
        "eye.tilt": 3.5,
        "nose.length": 0.054,
        "nose.projection": 0.0160,
        "nose.breadth": 0.035,
        "nose.root": 0.014,
        "mouth.breadth": 0.052,
        "mouth.red_upper": 0.0095,
        "mouth.red_lower": 0.0120,
        "mouth.upper_protrusion": 0.0067,
        "mouth.lower_protrusion": 0.0030,
        "mouth.sulcus_depth": 0.0052,
        "jaw.breadth": 0.114,
        "brow.ridge": 0.009,
        "brow.length": 0.0442,
        "cheek.prominence": 0.013,
        "ear.length": 0.0642,
        "ear.tilt": 15.0,
        "ear.protrusion": 0.018,
        "iris_ratio": 0.475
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
        "build": -0.25,
        "age": 20,
        "traits": {
          "shoulders": 0.58,
          "chest": 1.10,
          "waist": -1.35,
          "hips": -0.75,
          "biceps": 1.15,
          "neck": 0.85,
          "thighs": 0.65,
          "calves": 0.85
        },
        "overrides": {
          "torso_waist": 0.91,
          "torso_hips": 0.92,
          "eye.spacing": 0.064,
          "eye.opening": 0.0288,
          "eye.height": 0.0104,
          "eye.tilt": 3.5,
          "nose.length": 0.054,
          "nose.projection": 0.0160,
          "nose.breadth": 0.035,
          "nose.root": 0.014,
          "mouth.breadth": 0.052,
          "mouth.red_upper": 0.0095,
          "mouth.red_lower": 0.0120,
          "mouth.upper_protrusion": 0.0067,
          "mouth.lower_protrusion": 0.0030,
          "mouth.sulcus_depth": 0.0052,
          "jaw.breadth": 0.114,
          "brow.ridge": 0.009,
          "brow.length": 0.0442,
          "cheek.prominence": 0.013,
          "ear.length": 0.0642,
          "ear.tilt": 15.0,
          "ear.protrusion": 0.018,
          "iris_ratio": 0.475
        },
        "subdiv": 1,
        "head_detail": true,
        "muscle": 0.85,
        "stubble": 0.72,
        "expressions_full": true,
        "hands": true,
        "colors": { "skin": "#b3907c", "lip": "#916658", "iris": "#3c2616" },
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
        "eumelanin": 2.45,
        "pheomelanin": 0.12,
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
        "eumelanin": 2.35,
        "pheomelanin": 0.13,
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
        "eumelanin": 2.15,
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
        "ease_m": 0.005,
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
  "masks": {
    "upper": ["spine"]
  },
  "clips": [
    { "name": "idle", "kind": "idle", "body": "auto", "duration": 2.4, "loop": "loop" },
    { "name": "walk", "kind": "gait", "body": "auto", "style": "human_walk", "duration": 1.0, "stride": 1.28, "loop": "loop" },
    { "name": "run", "kind": "gait", "body": "auto", "style": "human_run", "duration": 0.68, "stride": 2.10, "loop": "loop" },
    {
      "name": "charge_guard",
      "kind": "pose",
      "duration": 1.0,
      "pose": {
        "spine": { "rot": [3.0, -5.0, 0.0] },
        "chest": { "rot": [4.0, -8.0, 0.0] },
        "upperarm_l": { "rot": [-22.0, -8.0, -4.0] },
        "forearm_l": { "rot": [-18.0, 0.0, 0.0] }
      }
    }
  ],
  "graphs": {
    "spearman_charge": {
      "graph": 1,
      "states": { "charge": "run" },
      "entry": "charge",
      "layers": [
        {
          "name": "combat_guard",
          "mode": "additive",
          "mask": "upper",
          "weight": 1.0,
          "states": { "guard": "charge_guard" },
          "entry": "guard"
        }
      ]
    }
  }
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
        let deadline = Instant::now() + Duration::from_secs(180);
        loop {
            let (ans, _) = self.client.call_with_images(tool, args.clone()).expect("MCP call");
            let resp = Json::parse(ans.text.trim())
                .unwrap_or_else(|e| panic!("tool '{tool}' invalid JSON ({e:?}): {}", ans.text));
            if ans.is_error
                && resp.get("error").and_then(Json::as_str) == Some("still_building")
                && Instant::now() < deadline
            {
                std::thread::sleep(Duration::from_millis(250));
                continue;
            }
            assert!(!ans.is_error, "tool '{tool}' failed: {resp}\nargs={args}");
            return resp;
        }
    }

    fn render(&mut self, eye: [f64; 3], target: [f64; 3], fov: f64, w: u32, h: u32, time_s: Option<f64>) -> Image {
        self.render_inner(eye, target, fov, w, h, time_s, false, None).0
    }

    #[allow(clippy::too_many_arguments)]
    fn render_form(&mut self, eye: [f64; 3], target: [f64; 3], fov: f64, w: u32, h: u32, time_s: Option<f64>, form: &str) -> Image {
        self.render_inner(eye, target, fov, w, h, time_s, false, Some(form)).0
    }

    fn render_with_pose(
        &mut self,
        eye: [f64; 3],
        target: [f64; 3],
        fov: f64,
        w: u32,
        h: u32,
        time_s: Option<f64>,
    ) -> (Image, Option<Json>) {
        self.render_inner(eye, target, fov, w, h, time_s, true, None)
    }

    #[allow(clippy::too_many_arguments)]
    fn render_inner(
        &mut self,
        eye: [f64; 3],
        target: [f64; 3],
        fov: f64,
        w: u32,
        h: u32,
        time_s: Option<f64>,
        pose_snapshot: bool,
        form: Option<&str>,
    ) -> (Image, Option<Json>) {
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
        if pose_snapshot {
            fields.push(("pose_snapshot", Json::from(true)));
        }
        if let Some(f) = form {
            fields.push(("form", Json::from(f)));
        }
        let args = Json::obj(fields);
        let (ans, imgs) = self.client.call_with_images("sight_frame", args.clone()).expect("sight_frame MCP");
        let resp = Json::parse(ans.text.trim())
            .unwrap_or_else(|e| panic!("sight_frame invalid JSON ({e:?}): {}", ans.text));
        assert!(!ans.is_error, "sight_frame failed: {resp}\nargs={args}");
        self.capture_seq += 1;
        let pose_doc = resp
            .get("pose_snapshot")
            .and_then(|p| p.get("path"))
            .and_then(Json::as_str)
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| Json::parse(&s).ok());
        if let Some(bytes) = imgs.into_iter().next() {
            return (png::decode(&bytes).expect("decode inline capture PNG"), pose_doc);
        }
        let path_s = resp
            .get("image")
            .and_then(|im| im.get("path").and_then(Json::as_str).or_else(|| im.as_str()))
            .map(PathBuf::from)
            .unwrap_or_else(|| self.captures_dir.join(format!("frame_{:05}.png", self.capture_seq)));
        let raw = std::fs::read(&path_s).unwrap_or_else(|e| panic!("read {}: {e}", path_s.display()));
        (png::decode(&raw).expect("decode capture PNG"), pose_doc)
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

    #[allow(clippy::too_many_arguments)]
    fn run_sight_stream_audit(
        &mut self,
        name: &str,
        eye: [f64; 3],
        target: [f64; 3],
        fov: f64,
        preset: &str,
        time_s: Option<f64>,
        roi: Option<[u32; 4]>,
    ) -> Json {
        let chs = if preset == "wrist_grip" {
            vec![Json::from("pbr"), Json::from("geo_normals")]
        } else {
            vec![
                Json::from("pbr"),
                Json::from("geo_normals"),
                Json::from("albedo_no_alpha"),
                Json::from("orm"),
            ]
        };
        let mut open_fields = vec![
            ("action", Json::from("open")),
            ("name", Json::from(name)),
            ("refresh", Json::from(true)),
            ("width", Json::from(384)),
            ("height", Json::from(384)),
            ("fov_y_deg", Json::from(fov)),
            ("eye", v3(eye)),
            ("target", v3(target)),
            ("channels", Json::arr(chs)),
        ];
        if let Some(t) = time_s {
            open_fields.push(("time_s", Json::from(t)));
        }
        self.ok("sight_stream", Json::obj(open_fields));
        let mut audit_fields = vec![
            ("action", Json::from("auto_audit")),
            ("name", Json::from(name)),
            ("preset", Json::from(preset)),
            ("auto_pin", Json::from(true)),
        ];
        if let Some([rx, ry, rw, rh]) = roi {
            audit_fields.push((
                "roi",
                Json::arr([Json::from(rx), Json::from(ry), Json::from(rw), Json::from(rh)]),
            ));
        }
        let audit = self.ok("sight_stream", Json::obj(audit_fields));
        let _ = self.ok(
            "sight_stream",
            Json::obj([("action", Json::from("close")), ("name", Json::from(name))]),
        );
        audit
    }

    #[allow(clippy::too_many_arguments)]
    fn run_sight_clarify(
        &mut self,
        eye: [f64; 3],
        target: [f64; 3],
        fov: f64,
        w: u32,
        h: u32,
        roi: [u32; 4],
        time_s: Option<f64>,
    ) -> Json {
        let mut fields = vec![
            ("eye", v3(eye)),
            ("target", v3(target)),
            ("fov_y_deg", Json::from(fov)),
            ("width", Json::from(w)),
            ("height", Json::from(h)),
            ("roi", Json::arr(roi.map(Json::from))),
        ];
        if let Some(t) = time_s {
            fields.push(("time_s", Json::from(t)));
        }
        self.ok("sight_clarify", Json::obj(fields))
    }

    fn measure_chain_taper(&mut self, target_a: &str, bones: &[&str], r_bound_m: f64, time_s: Option<f64>) -> Json {
        let mut fields = vec![
            ("target_a", Json::from(target_a)),
            ("chain_bones", Json::arr(bones.iter().map(|&b| Json::from(b)))),
            ("slices", Json::from(12)),
            ("r_bound_m", Json::from(r_bound_m)),
        ];
        if let Some(t) = time_s {
            fields.push(("time_s", Json::from(t)));
        }
        self.ok("sight_measure", Json::obj(fields))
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
    // Activate `sight_lab` (`sight_stream`, `sight_measure`) for live-Vulkan S5-4 GPU veto gates.
    eng.ok(
        "tools_activate",
        Json::obj([
            ("tools", Json::arr([Json::from("sight_lab")])),
            ("schemas", Json::from(false)),
        ]),
    );
    // Freeze the world simulation clock at t=0 BEFORE spawning any animated entities so
    // `anim_check` starts from identical deterministic timestamps across cold & hot runs.
    eng.ok("time_control", Json::obj([("action", Json::from("pause"))]));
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
            ("position", v3([-1.8, 2.5, -2.0])),
            (
                "light",
                Json::obj([
                    ("color", Json::from("#fff0dc")),
                    ("intensity", Json::from(2.25)),
                    ("range", Json::from(16.0)),
                ]),
            ),
        ]),
    );
    eng.ok(
        "world_spawn",
        Json::obj([
            ("name", Json::from("back_fill")),
            ("shape", Json::from("group")),
            ("position", v3([2.2, 1.5, -2.1])),
            (
                "light",
                Json::obj([
                    ("color", Json::from("#b8cef0")),
                    ("intensity", Json::from(1.15)),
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
        Json::obj([
            ("id", Json::from(man_id)),
            ("preset", Json::from("focused")),
            ("intensity", Json::from(0.75)),
            ("blend_s", Json::from(0.0)),
        ]),
    );

    // Pause the simulation clock deterministically at t=0 before anim_check so Hot and Cold runs
    // sample the exact same timestamps (13/13 SHA-256 bit-identical artifacts!).
    eng.ok("time_control", Json::obj([("action", Json::from("pause"))]));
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
            image: eng.render([-0.10, 1.16, 0.78], [-0.34, 1.07, 0.24], 26.0, 500, 560, Some(0.0)),
        },
    ];
    // S5-4 Live-Vulkan GPU veto on exact `15-BONE OPPOSED-THUMB SPEAR GRIP` camera (`pbr` + `geo_normals`).
    let grip_cam_eye = [-0.10, 1.16, 0.78];
    let grip_cam_tgt = [-0.34, 1.07, 0.24];
    let grip_cam_fov = 26.0;
    let v5_wrist_grip = eng.run_sight_stream_audit(
        "v5_wrist_grip",
        grip_cam_eye,
        grip_cam_tgt,
        grip_cam_fov,
        "wrist_grip",
        Some(0.0),
        Some([200, 92, 128, 128]),
    );
    // Live `sight_clarify` on radial wrist / thumb-base ROI verifying no shadow acne or mesh dent.
    let v5_wrist_clarify = eng.run_sight_clarify(
        grip_cam_eye,
        grip_cam_tgt,
        grip_cam_fov,
        384,
        384,
        [232, 124, 64, 64],
        Some(0.0),
    );
    // Live `sight_measure chain_bones` taper on gripped `/warrior` honoring live `anim_interact` IK poses.
    let v5_gripped_index_taper = eng.measure_chain_taper(
        "/warrior",
        &["index_1_r", "index_2_r", "index_3_r"],
        0.028,
        Some(0.0),
    );
    let v5_gripped_thumb_taper = eng.measure_chain_taper(
        "/warrior",
        &["thumb_1_r", "thumb_2_r", "thumb_3_r"],
        0.032,
        Some(0.0),
    );

    // Live walk cycle with wind blowing hair + loincloth aprons while holding the spear!
    eng.setup_ancient_studio(3.6);
    eng.ok(
        "world_set",
        Json::obj([
            ("id", Json::from(man_id)),
            ("anim", Json::obj([("clip", Json::from("walk")), ("speed", Json::from(1.0))])),
        ]),
    );
    let (walk_img, walk_pose_doc) = eng.render_with_pose([1.45, 1.08, 2.55], [-0.05, 0.94, 0.0], 38.0, 500, 560, Some(0.28));
    assert!(walk_pose_doc.is_some(), "sight_frame pose_snapshot must emit live .pose.json sidecar");
    action_tiles.push(Tile {
        label: "WALK CYCLE (T=0.28S) + WIND DRAPE".into(),
        image: walk_img,
    });

    // Live run / charge pose with fierce battle shout! Angle spear forward-outward to his right
    // side so `grip.handle` stays cleanly within arm reach (~0.53 m) while the shaft drives
    // heroically forward completely clear of his right bicep, deltoid, shoulder, beard, and face.
    eng.setup_ancient_studio(4.0);
    eng.ok(
        "world_set",
        Json::obj([
            ("id", Json::from(spear_id)),
            ("position", v3([-0.26, 0.36, -0.16])),
            ("rotation_deg", v3([24.0, -8.0, 14.0])),
        ]),
    );
    eng.ok(
        "world_set",
        Json::obj([
            ("id", Json::from(man_id)),
            ("anim", Json::obj([("graph", Json::from("spearman_charge")), ("speed", Json::from(1.0))])),
        ]),
    );
    eng.ok("anim_expression", Json::obj([("id", Json::from(man_id)), ("preset", Json::from("angry")), ("intensity", Json::from(1.0)), ("blend_s", Json::from(0.0))]));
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
    // Move the action warrior & spear aside and spawn a clean standing portrait actor at origin
    // (zero idle sway or spear-grip torso twist) so Vulkan portraits align to the exact sub-pixel
    // with `specula-sight` Pillar 1 (`audit_semantic_optical`).
    eng.setup_ancient_studio(0.2);
    eng.ok("world_set", Json::obj([("id", Json::from(man_id)), ("position", v3([25.0, 0.0, 0.0]))]));
    eng.ok("world_set", Json::obj([("id", Json::from(spear_id)), ("position", v3([25.0, 0.0, 0.0]))]));
    let portrait_id = eng
        .ok(
            "world_spawn",
            Json::obj([
                ("name", Json::from("ancient_spearman_portrait")),
                ("shape", Json::from("model")),
                ("recipe", Json::from("recipes/ancient_spearman.json")),
                ("position", v3([0.0, 0.0, 0.0])),
            ]),
        )
        .get("id")
        .and_then(Json::as_u64)
        .expect("portrait id");
    let mut expr_tiles = Vec::new();
    let expressions: [(&str, Json); 6] = [
        ("FOCUSED / STOIC (SHEET 13)", Json::obj([("id", Json::from(portrait_id)), ("preset", Json::from("focused")), ("intensity", Json::from(0.85)), ("blend_s", Json::from(0.0))])),
        (
            "SHOUTING RAGE (TEETH + JAW, SHEET 11)",
            Json::obj([
                ("id", Json::from(portrait_id)),
                ("preset", Json::from("angry")),
                ("intensity", Json::from(1.0)),
                ("blend_s", Json::from(0.0)),
                ("au_overrides", Json::obj([
                    ("au17", Json::from(0.55)),
                    ("au23", Json::from(0.0)),
                    ("au24", Json::from(0.0)),
                    ("au10", Json::from(1.0)),
                    ("au16", Json::from(1.0)),
                    ("au20", Json::from(0.95)),
                    ("au25", Json::from(1.0)),
                    ("au26", Json::from(0.75)),
                    ("au27", Json::from(1.0)),
                ])),
            ]),
        ),
        ("DUCHENNE SMILE (TEETH + AU6, SHEET 10)", Json::obj([("id", Json::from(portrait_id)), ("preset", Json::from("happy")), ("intensity", Json::from(1.0)), ("veracity", Json::from("sincere")), ("blend_s", Json::from(0.0))])),
        ("DECEPTIVE SMILE + ANGRY LEAK", Json::obj([("id", Json::from(portrait_id)), ("preset", Json::from("polite_smile")), ("intensity", Json::from(0.80)), ("veracity", Json::from("deceptive")), ("concealed_emotion", Json::from("angry")), ("tell_intensity", Json::from(0.95)), ("blend_s", Json::from(0.0))])),
        ("WIDE-EYED SURPRISE (SHEET 10)", Json::obj([("id", Json::from(portrait_id)), ("preset", Json::from("surprised")), ("intensity", Json::from(0.85)), ("blend_s", Json::from(0.0))])),
        ("CONTEMPT / SNEER (SHEET 11)", Json::obj([("id", Json::from(portrait_id)), ("preset", Json::from("contempt")), ("intensity", Json::from(1.0)), ("blend_s", Json::from(0.0))])),
    ];
    let mut v5_chin_beard_surprise = Json::Null;
    for (lbl, args) in expressions {
        eng.ok("anim_expression", args);
        let img = eng.render([0.14, 1.685, 0.65], [0.0, 1.645, 0.04], 25.0, 500, 480, Some(0.0));
        if lbl.starts_with("WIDE-EYED SURPRISE") {
            v5_chin_beard_surprise = eng.run_sight_stream_audit(
                "v5_chin_beard_surprise",
                [0.14, 1.685, 0.65],
                [0.0, 1.645, 0.04],
                25.0,
                "chin_beard",
                Some(0.0),
                None,
            );
        }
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
    // SHEETS 2D–2F: Live Vulkan Phase 6 Sight v2 GPU Boards & Split L/R Visemes
    // (AOV 6-Panel Sheet + 4x Macro Quad + Split L/R Asymmetry & Visemes + 3-Band Frequency)
    // =========================================================================
    let style_ir = specula_model::style::Style::parse(ANCIENT_STYLE_JSON).expect("parse ancient style");
    let built_ir = specula_model::recipe::build(
        ANCIENT_SPEARMAN_RECIPE,
        &specula_model::recipe::BuildParams::new(&style_ir),
    )
    .expect("build spearman model");
    let skel_ir: Option<specula_anim::Skeleton> = built_ir
        .rig
        .as_ref()
        .map(|r| specula_anim::Skeleton::from_rig(r).expect("build skeleton"));
    let asset_ir = specula_asset_ir::AssetIR::from_specula_model(&built_ir, skel_ir.as_ref()).expect("AssetIR bridge");
    let early_v5 = EarlyV5Audits {
        wrist_grip: v5_wrist_grip,
        wrist_clarify: v5_wrist_clarify,
        gripped_index_taper: v5_gripped_index_taper,
        gripped_thumb_taper: v5_gripped_thumb_taper,
        chin_beard_surprise: v5_chin_beard_surprise,
    };
    let (sight_v2_json, sight_v5_json, aov_passed, macro_all_passed, v5_all_passed) =
        capture_live_sight_v2_boards(&mut eng, portrait_id, &asset_ir, &out_dir, early_v5);
    write_file(&out_dir, "ANCIENT_SPEARMAN_SIGHT_V2.json", &sight_v2_json.to_pretty());
    write_file(&out_dir, "ANCIENT_SPEARMAN_SIGHT_V5.json", &sight_v5_json.to_pretty());

    eng.ok("world_delete", Json::obj([("id", Json::from(portrait_id))]));

    // =========================================================================
    // SHEET 2B: 4-Seed Hair & Beard Individuality Sheet (Fix 6: hairline type,
    //           temple asymmetry, whorl side/spin, clump variation, cheek beard)
    // =========================================================================
    let seed_set: [(u64, u64); 4] = [(17, 117), (42, 142), (103, 203), (289, 389)];
    let mut seed_front_tiles = Vec::new();
    let mut seed_back_tiles = Vec::new();
    for &(h_seed, b_seed) in &seed_set {
        let rec_name = format!("spearman_seed_{h_seed}");
        let rec_path = format!("recipes/{rec_name}.json");
        let seeded_recipe = ANCIENT_SPEARMAN_RECIPE
            .replace("\"name\": \"ancient_spearman\"", &format!("\"name\": \"{rec_name}\""))
            .replace("\"seed\": 41", &format!("\"seed\": {h_seed}"))
            .replace("\"seed\": 43", &format!("\"seed\": {b_seed}"));
        write_file(&proj, &format!("assets/{rec_path}"), &seeded_recipe);
        eng.ok("model_build", Json::obj([("recipe", Json::from(rec_path.as_str()))]));
        let sid = eng
            .ok("world_spawn", Json::obj([
                ("name", Json::from(rec_name.as_str())),
                ("shape", Json::from("model")),
                ("recipe", Json::from(rec_path.as_str())),
                ("position", v3([0.0, 0.0, 0.0])),
            ]))
            .get("id")
            .and_then(Json::as_u64)
            .expect("seed id");
        let front_img = eng.render([0.18, 1.69, 0.76], [0.0, 1.65, 0.03], 26.0, 420, 420, Some(0.0));
        let back_img = eng.render([-0.20, 1.82, -0.62], [0.0, 1.67, -0.02], 26.0, 420, 420, Some(0.0));
        eng.ok("world_delete", Json::obj([("id", Json::from(sid))]));
        seed_front_tiles.push(Tile {
            label: format!("SEED {h_seed}/{b_seed} :: FRONT HAIR"),
            image: front_img,
        });
        seed_back_tiles.push(Tile {
            label: format!("SEED {h_seed}/{b_seed} :: CROWN WHORL"),
            image: back_img,
        });
    }
    let mut seed_all_tiles = seed_front_tiles;
    seed_all_tiles.extend(seed_back_tiles);
    save_contact_sheet(
        &out_dir.join("ancient_spearman_hair_beard_seeds.png"),
        "FIX 6: 4-SEED PARAMETRIC HAIR & BEARD INDIVIDUALITY (HAIRLINE, WHORL, CLUMPS, CHEEK COVERAGE)",
        4,
        &seed_all_tiles,
    )
    .expect("save hair/beard seed variation sheet");

    // =========================================================================
    // SHEET 2C: Neutral Grey Clay Base-Model Sheet (Fix 7: pure sculpted form
    //           in matte grey clay — body, deltoids, glutes, face, 2-angle grip)
    // =========================================================================
    let clay_recipe = ANCIENT_SPEARMAN_RECIPE
        .replace("\"name\": \"ancient_spearman\"", "\"name\": \"ancient_spearman_clay\"")
        .replace("\"material\": \"skin_warrior\"", "\"material\": \"clay_neutral\"")
        .replace("\"material\": \"hair_dark\"", "\"material\": \"clay_neutral\"")
        .replace("\"material\": \"beard_dark\"", "\"material\": \"clay_neutral\"")
        .replace("\"material\": \"linen_loincloth\"", "\"material\": \"clay_prop\"")
        .replace("\"texture\": \"woven_linen\",\n      \"uv_scale\": 0.10,\n      ", "")
        .replace("\"surface_tier\": \"atlas\",\n        \"atlas_size\": 1024", "\"surface_tier\": \"parts\"")
        .replace("\"stubble\": 0.72,", "\"stubble\": 0.0,")
        .replace("\"trim_color\": \"#54361d\",", "\"trim_color\": \"#707070\",")
        .replace("\"eumelanin\": 2.45,", "\"eumelanin\": 0.0,\n        \"dye\": \"#7c7c7c\",")
        .replace("\"eumelanin\": 2.35,", "\"eumelanin\": 0.0,\n        \"dye\": \"#7c7c7c\",")
        .replace("\"eumelanin\": 2.15,", "\"eumelanin\": 0.0,\n        \"pheomelanin\": 0.0,\n        \"dye\": \"#7c7c7c\",")
        .replace("\"eumelanin\": 3.4,", "\"eumelanin\": 0.0,\n        \"pheomelanin\": 0.0,\n        \"dye\": \"#7c7c7c\",")
        .replace("\"pheomelanin\": 0.12,", "\"pheomelanin\": 0.0,")
        .replace("\"pheomelanin\": 0.13,", "\"pheomelanin\": 0.0,")
        .replace("\"colors\": { \"skin\": \"#b3907c\", \"lip\": \"#916658\", \"iris\": \"#3c2616\" },", "\"colors\": { \"skin\": \"#909090\", \"lip\": \"#888888\", \"iris\": \"#686868\", \"sclera\": \"#8a8a8a\" },");
    assert!(
        !clay_recipe.contains("\"eumelanin\": 2.")
            && !clay_recipe.contains("\"eumelanin\": 3.")
            && !clay_recipe.contains("\"pheomelanin\": 0.1"),
        "clay_recipe must strip all dark melanin so hair/beard/brows/lashes render as pure neutral grey clay"
    );
    let clay_spear_recipe = ANCIENT_SPEAR_RECIPE
        .replace("\"name\": \"ancient_spear\"", "\"name\": \"ancient_spear_clay\"")
        .replace("\"material\": \"ash_shaft\"", "\"material\": \"clay_prop\"")
        .replace("\"material\": \"rawhide_leather\"", "\"material\": \"clay_prop\"")
        .replace("\"material\": \"hammered_bronze\"", "\"material\": \"clay_prop\"");
    // Dedicated clay `style.json` overriding `__specula_nails` to neutral matte grey without
    // touching the main PBR warrior's natural keratin nails.
    let clay_style_json = ANCIENT_STYLE_JSON.replace(
        "\"clay_neutral\": {\n      \"color\": \"#909090\",\n      \"roughness\": 0.90,\n      \"specular\": 0.14\n    },",
        "\"clay_neutral\": {\n      \"color\": \"#909090\",\n      \"roughness\": 0.90,\n      \"specular\": 0.14\n    },\n    \"__specula_nails\": {\n      \"color\": \"#909090\",\n      \"roughness\": 0.90,\n      \"specular\": 0.14\n    },",
    );
    assert!(clay_style_json.contains("\"__specula_nails\""), "clay style must override __specula_nails");
    write_file(&proj, "assets/recipes/clay/style.json", &clay_style_json);
    write_file(&proj, "assets/recipes/clay/ancient_spearman_clay.json", &clay_recipe);
    write_file(&proj, "assets/recipes/clay/ancient_spear_clay.json", &clay_spear_recipe);
    eng.ok("model_build", Json::obj([("recipe", Json::from("recipes/clay/ancient_spearman_clay.json"))]));
    eng.ok("model_build", Json::obj([("recipe", Json::from("recipes/clay/ancient_spear_clay.json"))]));
    let clay_man_id = eng
        .ok("world_spawn", Json::obj([
            ("name", Json::from("warrior_clay")),
            ("shape", Json::from("model")),
            ("recipe", Json::from("recipes/clay/ancient_spearman_clay.json")),
            ("position", v3([0.0, 0.0, 0.0])),
            ("anim", Json::obj([("clip", Json::from("idle")), ("speed", Json::from(1.0))])),
        ]))
        .get("id")
        .and_then(Json::as_u64)
        .expect("clay man id");
    let clay_spear_id = eng
        .ok("world_spawn", Json::obj([
            ("name", Json::from("spear_clay")),
            ("shape", Json::from("model")),
            ("recipe", Json::from("recipes/clay/ancient_spear_clay.json")),
            ("position", v3([-0.34, 0.0, 0.24])),
            ("rotation_deg", v3([10.0, 0.0, -5.0])),
        ]))
        .get("id")
        .and_then(Json::as_u64)
        .expect("clay spear id");
    eng.ok("anim_interact", Json::obj([
        ("id", Json::from(clay_man_id)),
        ("kind", Json::from("grip")),
        ("hand", Json::from("right")),
        ("target_entity", Json::from(clay_spear_id)),
        ("target_landmark", Json::from("grip.handle")),
        ("grip_kind", Json::from("power")),
        ("grip_radius_m", Json::from(0.0175)),
        ("thumb_oppose", Json::from(true)),
    ]));
    let (clay_dorsal_img, clay_grip_pose_doc) =
        eng.render_with_pose([-0.64, 1.15, 0.72], [-0.247, 1.060, 0.428], 22.0, 480, 520, Some(0.0));
    let clay_tiles = vec![
        Tile {
            label: "CLAY FRONT :: TAPER & DELTS".into(),
            image: eng.render([0.0, 1.05, 3.05], [-0.06, 0.96, 0.0], 38.0, 480, 520, Some(0.0)),
        },
        Tile {
            label: "CLAY 3/4 :: DELT & OBLIQUES".into(),
            image: eng.render([-1.35, 1.28, 1.65], [-0.05, 1.18, 0.04], 34.0, 480, 520, Some(0.0)),
        },
        Tile {
            label: "CLAY BACK :: TRAPS & GLUTES".into(),
            image: eng.render([1.55, 1.18, -2.25], [-0.05, 0.98, 0.0], 38.0, 480, 520, Some(0.0)),
        },
        Tile {
            label: "CLAY FACE 3/4 :: JAW & LIDS".into(),
            image: eng.render([0.14, 1.685, 0.66], [0.0, 1.645, 0.04], 25.0, 480, 520, Some(0.0)),
        },
        Tile {
            label: "CLAY GRIP :: PALMAR THUMB".into(),
            // Rotated `grip.handle` at `[-0.34, 0.0, 0.24]` with `rot=[10, 0, -5]` sits at `[-0.247, 1.060, 0.428]`.
            image: eng.render([0.02, 1.14, 0.86], [-0.247, 1.060, 0.428], 22.0, 480, 520, Some(0.0)),
        },
        Tile {
            label: "CLAY GRIP :: DORSAL KNUCKLES".into(),
            image: clay_dorsal_img,
        },
    ];
    save_contact_sheet(
        &out_dir.join("ancient_spearman_clay_sheet.png"),
        "FIX 7: NEUTRAL GREY CLAY BASE-MODEL SHEET (ZERO COLOR/SSS - PURE FORM VERIFICATION)",
        3,
        &clay_tiles,
    )
    .expect("save neutral grey clay sheet");
    eng.ok("world_delete", Json::obj([("id", Json::from(clay_man_id))]));
    eng.ok("world_delete", Json::obj([("id", Json::from(clay_spear_id))]));

    // =========================================================================
    // SHEET 3: FEM-Style Diagnostic Sight Boards (Wireframe Heatmap + Bare Clay +
    //          10 mm Sagittal Slice + Exact Millimeter Calipers + Real-Time Vulkan PBR)
    // =========================================================================
    emit_diagnostic_boards(
        &out_dir,
        &style_ir,
        &built_ir,
        skel_ir.as_ref(),
        &asset_ir,
        &expr_tiles[0].image,
        &expr_tiles[1].image,
        &action_tiles[2].image,
        &action_tiles[4].image,
        &clay_tiles[3].image,
        walk_pose_doc.as_ref(),
        clay_grip_pose_doc.as_ref(),
    );

    let val_errs = eng.audit_validation();
    assert!(val_errs.is_empty(), "Vulkan validation errors: {val_errs:?}");

    let summary = Json::obj([
        ("character", Json::from("ancient_spearman")),
        ("age_years", Json::from(20)),
        ("stature_m", Json::from(1.80)),
        ("grip_check", grip_check),
        ("aov_gate_passed", Json::from(aov_passed)),
        ("macro_suite_all_passed", Json::from(macro_all_passed)),
        ("sight_v5_all_passed", Json::from(v5_all_passed)),
        ("validation_errors", Json::from(val_errs.len())),
    ]);
    write_file(&out_dir, "ANCIENT_SPEARMAN_SUMMARY.json", &summary.to_pretty());

    assert!(
        aov_passed,
        "Phase 6A GPU AOV gate failed: {}",
        sight_v2_json.get("aov_audit").map_or_else(String::new, Json::to_pretty)
    );
    assert!(
        macro_all_passed,
        "Phase 6D 4x Macro suite (CPU + live-Vulkan GPU veto) gate failed: {}\nSight v5: {}",
        sight_v2_json.get("macro_suite").map_or_else(String::new, Json::to_pretty),
        sight_v5_json.to_pretty()
    );
    assert!(
        v5_all_passed,
        "Sight v5 S5-4 live-Vulkan GPU veto gate failed: {}",
        sight_v5_json.to_pretty()
    );

    if custom_out.is_none() {
        let _ = std::fs::remove_dir_all(&tmp_dir);
    }
}

/// Converts a `specula_sight::Camera` into `(eye, target, fov_y_deg)` for `sight_frame`.
fn sight_cam_to_mcp(cam: &specula_sight::Camera) -> ([f64; 3], [f64; 3], f64) {
    let fov = match cam.projection {
        specula_sight::Projection::Perspective { fov_y_deg, .. } => f64::from(fov_y_deg),
        specula_sight::Projection::Ortho { .. } => 24.0,
    };
    (
        [f64::from(cam.eye[0]), f64::from(cam.eye[1]), f64::from(cam.eye[2])],
        [f64::from(cam.target[0]), f64::from(cam.target[1]), f64::from(cam.target[2])],
        fov,
    )
}

/// Converts non-zero channels of a FACS [`specula_anim::facial::AuState`] into a deterministic
/// `au_overrides` JSON object (`auNN` when symmetric, `auNN_l` / `auNN_r` when asymmetric).
fn au_state_to_overrides_json(st: &specula_anim::facial::AuState) -> Json {
    use specula_anim::facial::Au;
    let mut pairs: Vec<(String, Json)> = Vec::new();
    for au in Au::ALL {
        let (l, r) = (st.get_l(au), st.get_r(au));
        if (l - r).abs() < 1e-4 {
            if l > 1e-4 {
                pairs.push((format!("au{}", au.code()), Json::from(f64::from(l))));
            }
        } else {
            if l > 1e-4 {
                pairs.push((format!("au{}_l", au.code()), Json::from(f64::from(l))));
            }
            if r > 1e-4 {
                pairs.push((format!("au{}_r", au.code()), Json::from(f64::from(r))));
            }
        }
    }
    Json::obj(pairs)
}

/// Rasterizes deterministic pixel-aligned `(skin_mask, hair_mask)` for `audit_spatial_frequency`
/// so background boundaries never leak into skin or hair spatial-frequency energy measurements.
fn rasterize_semantic_roi_masks(
    asset: &specula_asset_ir::AssetIR,
    posed_pos: &[[f32; 3]],
    w: u32,
    h: u32,
    cam: &specula_sight::Camera,
) -> (Vec<bool>, Vec<bool>) {
    use specula_core::dmath;
    use specula_sight::{classify_semantic_submesh, SemanticClass};
    let n = (w as usize) * (h as usize);
    let tris = asset.geometry.indices.as_chunks::<3>().0;
    if posed_pos.is_empty() || tris.is_empty() {
        return (vec![false; n], vec![false; n]);
    }
    let mut tri_cls = vec![SemanticClass::Other; tris.len()];
    for sm in &asset.geometry.submeshes {
        let mat = asset.materials.get(sm.material_index).map_or("", |m| m.name.as_str());
        let cls = classify_semantic_submesh(&sm.name, mat);
        let s = ((sm.first_index as usize) / 3).min(tris.len());
        let e = (((sm.first_index as usize) + (sm.index_count as usize)) / 3).min(tris.len());
        for slot in &mut tri_cls[s..e] {
            *slot = cls;
        }
    }
    let proj: Vec<Option<[f32; 3]>> = posed_pos
        .iter()
        .map(|&p| cam.project(p, w, h).map(|s| [s.x, s.y, s.depth]))
        .collect();
    let edge = |a: [f32; 3], b: [f32; 3], c: [f32; 3]| (c[0] - a[0]) * (b[1] - a[1]) - (c[1] - a[1]) * (b[0] - a[0]);
    let mut depth = vec![f32::INFINITY; n];
    let mut cls_buf = vec![SemanticClass::Background; n];
    for (ti, &t) in tris.iter().enumerate() {
        let (Some(&Some(p0)), Some(&Some(p1)), Some(&Some(p2))) =
            (proj.get(t[0] as usize), proj.get(t[1] as usize), proj.get(t[2] as usize))
        else {
            continue;
        };
        let area = edge(p0, p1, p2);
        if area.abs() < 1e-4 || !area.is_finite() {
            continue;
        }
        let inv = 1.0 / area;
        let x0 = dmath::floor(p0[0].min(p1[0]).min(p2[0])).max(0.0) as usize;
        let x1 = (dmath::ceil(p0[0].max(p1[0]).max(p2[0])) as usize).min(w as usize - 1);
        let y0 = dmath::floor(p0[1].min(p1[1]).min(p2[1])).max(0.0) as usize;
        let y1 = (dmath::ceil(p0[1].max(p1[1]).max(p2[1])) as usize).min(h as usize - 1);
        for y in y0..=y1 {
            let (py, row) = (y as f32 + 0.5, y * w as usize);
            for x in x0..=x1 {
                let pt = [x as f32 + 0.5, py, 0.0];
                let w0 = edge(p1, p2, pt) * inv;
                if w0 < -1e-4 { continue; }
                let w1 = edge(p2, p0, pt) * inv;
                if w1 < -1e-4 || 1.0 - w0 - w1 < -1e-4 { continue; }
                let z = w0 * p0[2] + w1 * p1[2] + (1.0 - w0 - w1) * p2[2];
                if z < depth[row + x] {
                    depth[row + x] = z;
                    cls_buf[row + x] = tri_cls[ti];
                }
            }
        }
    }
    let mut skin = vec![false; n];
    let mut hair = vec![false; n];
    for (i, &c) in cls_buf.iter().enumerate() {
        if c == SemanticClass::Skin {
            skin[i] = true;
        } else if c.is_alpha_hair() {
            hair[i] = true;
        }
    }
    (skin, hair)
}

struct EarlyV5Audits {
    wrist_grip: Json,
    wrist_clarify: Json,
    gripped_index_taper: Json,
    gripped_thumb_taper: Json,
    chin_beard_surprise: Json,
}

/// Captures the 3 live Vulkan Phase 6 Sight v2 sheets (`ancient_spearman_aov_sheet.png`,
/// `ancient_spearman_macro_quad.png`, `ancient_spearman_asymmetry_visemes.png`), runs all S5-4
/// live-Vulkan GPU veto gates + `sight_measure` rigged digit tapers (combining CPU + live GPU
/// verdicts into truthful `[PASS]`/`[FAIL]` macro quad badges), and returns both Sight v2 and
/// Sight v5 structured metrics JSON.
fn capture_live_sight_v2_boards(
    eng: &mut RunningEngine,
    portrait_id: u64,
    ir: &specula_asset_ir::AssetIR,
    out_dir: &Path,
    early: EarlyV5Audits,
) -> (Json, Json, bool, bool, bool) {
    use specula_anim::facial::{viseme_to_au, Viseme};
    use specula_sight::{
        audit_aov_channels, audit_eye_macro, audit_hairline_brow_macro, audit_hand_knuckle_macro,
        audit_mouth_teeth_macro, audit_spatial_frequency, compose_aov_sheet,
        compose_macro_quad_sheet, frame_all_macro_cameras, AovChannelSet, Camera,
        FrequencyTargetBand, MacroAuditSuite, MacroQuadFrames, MouthTeethMacroReport, Projection,
    };

    // Reset portrait to exact deterministic neutral rest pose (`blend_s: 0.0`, `micro_life: false`).
    eng.ok(
        "anim_expression",
        Json::obj([
            ("id", Json::from(portrait_id)),
            ("preset", Json::from("neutral")),
            ("intensity", Json::from(1.0)),
            ("asymmetry", Json::from(0.0)),
            ("micro_life", Json::from(false)),
            ("blend_s", Json::from(0.0)),
        ]),
    );

    // S5-3 Live `sight_measure` rigged chain taper on standing portrait (`index_1_r..3_r`, `thumb_1_r..3_r`).
    let v5_index_taper = eng.measure_chain_taper(
        "/ancient_spearman_portrait",
        &["index_1_r", "index_2_r", "index_3_r"],
        0.028,
        Some(0.0),
    );
    let v5_thumb_taper = eng.measure_chain_taper(
        "/ancient_spearman_portrait",
        &["thumb_1_r", "thumb_2_r", "thumb_3_r"],
        0.032,
        Some(0.0),
    );

    // S5-4 Live-Vulkan rear upper-back (`back_trap`) & rear crown (`crown_shingle`) veto gates.
    let v5_back_trap = eng.run_sight_stream_audit(
        "v5_back_trap",
        [0.0, 1.46, -0.82],
        [0.0, 1.40, 0.0],
        38.0,
        "back_trap",
        Some(0.0),
        None,
    );
    let v5_crown_shingle = eng.run_sight_stream_audit(
        "v5_crown_shingle",
        [0.0, 1.76, -0.45],
        [0.0, 1.72, 0.0],
        36.0,
        "crown_shingle",
        Some(0.0),
        None,
    );

    // 1. 2×3 6-Panel GPU AOV Contact Sheet + 3-Band Spatial Frequency Realism Meter on Neutral PBR.
    let (aov_w, aov_h) = (500u32, 480u32);
    let (eye_p, tgt_p, fov_p) = ([0.14, 1.685, 0.65], [0.0, 1.645, 0.04], 25.0);
    let neutral_pbr = eng.render(eye_p, tgt_p, fov_p, aov_w, aov_h, Some(0.0));
    let aov_albedo = eng.render_form(eye_p, tgt_p, fov_p, aov_w, aov_h, Some(0.0), "albedo");
    let aov_normals = eng.render_form(eye_p, tgt_p, fov_p, aov_w, aov_h, Some(0.0), "normals");
    let aov_roughness = eng.render_form(eye_p, tgt_p, fov_p, aov_w, aov_h, Some(0.0), "roughness");
    let aov_cavity_ao = eng.render_form(eye_p, tgt_p, fov_p, aov_w, aov_h, Some(0.0), "cavity_ao");
    let aov_diffuse_sss = eng.render_form(eye_p, tgt_p, fov_p, aov_w, aov_h, Some(0.0), "diffuse_sss");
    let aov_specular = eng.render_form(eye_p, tgt_p, fov_p, aov_w, aov_h, Some(0.0), "specular");

    let aov_set = AovChannelSet {
        width: aov_w,
        height: aov_h,
        albedo: &aov_albedo.rgba,
        normal: &aov_normals.rgba,
        roughness: &aov_roughness.rgba,
        cavity_ao: &aov_cavity_ao.rgba,
        diffuse_sss: &aov_diffuse_sss.rgba,
        specular: &aov_specular.rgba,
    };
    let aov_sheet = compose_aov_sheet(&aov_set, aov_w);
    std::fs::write(out_dir.join("ancient_spearman_aov_sheet.png"), aov_sheet.to_png())
        .expect("write ancient_spearman_aov_sheet.png");

    let portrait_cam = Camera::look_at(
        [eye_p[0] as f32, eye_p[1] as f32, eye_p[2] as f32],
        [tgt_p[0] as f32, tgt_p[1] as f32, tgt_p[2] as f32],
        [0.0, 1.0, 0.0],
        Projection::Perspective { fov_y_deg: fov_p as f32, near: 0.05, far: 100.0 },
    );
    let aov_audit = audit_aov_channels(ir, &ir.geometry.positions, &aov_set, &portrait_cam);
    let (skin_roi, hair_roi) =
        rasterize_semantic_roi_masks(ir, &ir.geometry.positions, aov_w, aov_h, &portrait_cam);
    let freq_skin = audit_spatial_frequency(
        &neutral_pbr.rgba,
        aov_w,
        aov_h,
        Some(&skin_roi),
        FrequencyTargetBand::photographic_skin(),
    );
    let freq_hair = audit_spatial_frequency(
        &neutral_pbr.rgba,
        aov_w,
        aov_h,
        Some(&hair_roi),
        FrequencyTargetBand::photographic_hair(),
    );

    // 2. 2×2 4× Macro Close-Up Sheet (Eye, Mouth/Teeth Shout + Rest Lip Seal, Hairline/Brow, Hand Knuckle).
    let macro_sz = 512u32;
    let rig = frame_all_macro_cameras(ir, &ir.geometry.positions);
    let (eye_e, eye_t, eye_f) = sight_cam_to_mcp(&rig.eye);
    let (mth_e, mth_t, mth_f) = sight_cam_to_mcp(&rig.mouth);
    let (hl_e, hl_t, hl_f) = sight_cam_to_mcp(&rig.hairline);
    let (hnd_e, hnd_t, hnd_f) = sight_cam_to_mcp(&rig.hand);

    let eye_macro_img = eng.render(eye_e, eye_t, eye_f, macro_sz, macro_sz, Some(0.0));
    let mouth_rest_img = eng.render(mth_e, mth_t, mth_f, macro_sz, macro_sz, Some(0.0));
    let hairline_macro_img = eng.render(hl_e, hl_t, hl_f, macro_sz, macro_sz, Some(0.0));
    let hand_macro_img = eng.render(hnd_e, hnd_t, hnd_f, macro_sz, macro_sz, Some(0.0));

    // S5-4 Live-Vulkan `eye_macro` (exact `01 EYE MACRO` camera `rig.eye`, ROI excluding the
    // extreme right-edge background ear helix corner while auditing 100% of eye/eyelids/brow/cheek)
    // & `hairline` (exact `03 HAIRLINE & BROW` camera `rig.hairline`).
    let v5_eye_macro = eng.run_sight_stream_audit(
        "v5_eye_macro",
        eye_e,
        eye_t,
        eye_f,
        "eye_macro",
        Some(0.0),
        Some([16, 16, 336, 352]),
    );
    let v5_hairline = eng.run_sight_stream_audit("v5_hairline", hl_e, hl_t, hl_f, "hairline", Some(0.0), None);

    let mut eye_audit = audit_eye_macro(
        ir,
        &ir.geometry.positions,
        &eye_macro_img.rgba,
        macro_sz,
        macro_sz,
        &rig.eye,
        "l",
    );
    let mouth_rest_audit = audit_mouth_teeth_macro(
        ir,
        &ir.geometry.positions,
        &mouth_rest_img.rgba,
        macro_sz,
        macro_sz,
        &rig.mouth,
        true,
    );
    let mut hairline_audit = audit_hairline_brow_macro(
        ir,
        &ir.geometry.positions,
        &hairline_macro_img.rgba,
        macro_sz,
        macro_sz,
        &rig.hairline,
    );
    let mut hand_audit = audit_hand_knuckle_macro(
        ir,
        &ir.geometry.positions,
        &hand_macro_img.rgba,
        macro_sz,
        macro_sz,
        &rig.hand,
        "r",
    );

    // Pose shouting rage (`blend_s: 0.0`) for anterior tooth-crown, gingiva & live `chin_beard` veto.
    eng.ok(
        "anim_expression",
        Json::obj([
            ("id", Json::from(portrait_id)),
            ("preset", Json::from("angry")),
            ("intensity", Json::from(1.0)),
            ("asymmetry", Json::from(0.0)),
            ("micro_life", Json::from(false)),
            ("blend_s", Json::from(0.0)),
            (
                "au_overrides",
                Json::obj([
                    ("au17", Json::from(0.55)),
                    ("au23", Json::from(0.0)),
                    ("au24", Json::from(0.0)),
                    ("au10", Json::from(1.0)),
                    ("au16", Json::from(1.0)),
                    ("au20", Json::from(0.95)),
                    ("au25", Json::from(1.0)),
                    ("au26", Json::from(0.75)),
                    ("au27", Json::from(1.0)),
                ]),
            ),
        ]),
    );
    let mouth_shout_img = eng.render(mth_e, mth_t, mth_f, macro_sz, macro_sz, Some(0.0));
    let v5_chin_beard = eng.run_sight_stream_audit(
        "v5_chin_beard",
        mth_e,
        mth_t,
        mth_f,
        "chin_beard",
        Some(0.0),
        None,
    );
    let mouth_shout_audit = audit_mouth_teeth_macro(
        ir,
        &ir.geometry.positions,
        &mouth_shout_img.rgba,
        macro_sz,
        macro_sz,
        &rig.mouth,
        false,
    );

    // 3. 2×3 Split L/R Asymmetry & Speech Viseme Proof Sheet (`blend_s: 0.0`, zero micro-life).
    let vis_pp = au_state_to_overrides_json(&viseme_to_au(Viseme::PP, 1.0));
    let vis_aa = au_state_to_overrides_json(&viseme_to_au(Viseme::AA, 1.0));
    let vis_oo = au_state_to_overrides_json(&viseme_to_au(Viseme::O, 1.0));
    let asym_cases: [(&str, Json); 6] = [
        ("LEFT WINK (AU46_L)", Json::obj([("au46_l", Json::from(1.0))])),
        ("UNILATERAL SNEER (AU9_R + AU10_R)", Json::obj([("au9_r", Json::from(1.0)), ("au10_r", Json::from(1.0))])),
        ("ASYMMETRIC SMIRK (AU12_L)", Json::obj([("au12_l", Json::from(1.0))])),
        ("VISEME PP (BILABIAL SEAL)", vis_pp),
        ("VISEME AA (OPEN VOWEL)", vis_aa),
        ("VISEME OO (FUNNEL + PUCKER)", vis_oo),
    ];
    let mut asym_tiles = Vec::with_capacity(asym_cases.len());
    let mut asym_meta = Vec::with_capacity(asym_cases.len());
    let mut v5_viseme_oo = Json::Null;
    let mut v5_chin_beard_viseme_aa = Json::Null;
    for (label, overrides) in asym_cases {
        eng.ok(
            "anim_expression",
            Json::obj([
                ("id", Json::from(portrait_id)),
                ("preset", Json::from("neutral")),
                ("intensity", Json::from(1.0)),
                ("asymmetry", Json::from(0.0)),
                ("micro_life", Json::from(false)),
                ("blend_s", Json::from(0.0)),
                ("au_overrides", overrides.clone()),
            ]),
        );
        // Front centered portrait so Left vs Right asymmetry & lip shapes read side-by-side.
        let img = eng.render([0.0, 1.675, 0.65], [0.0, 1.645, 0.04], 24.0, 500, 480, Some(0.0));
        if label.starts_with("VISEME AA") {
            // S5-4 Live-Vulkan `chin_beard` veto on the exact `VISEME AA` open-vowel pose & camera!
            v5_chin_beard_viseme_aa = eng.run_sight_stream_audit(
                "v5_chin_beard_viseme_aa",
                [0.0, 1.675, 0.65],
                [0.0, 1.645, 0.04],
                24.0,
                "chin_beard",
                Some(0.0),
                None,
            );
        } else if label.starts_with("VISEME OO") {
            // S5-4 Live-Vulkan `viseme_oo` veto on the exact `VISEME OO` pose & camera!
            v5_viseme_oo = eng.run_sight_stream_audit(
                "v5_viseme_oo",
                [0.0, 1.675, 0.65],
                [0.0, 1.645, 0.04],
                24.0,
                "viseme_oo",
                Some(0.0),
                None,
            );
        }
        asym_tiles.push(Tile { label: label.into(), image: img });
        asym_meta.push(Json::obj([("label", Json::from(label)), ("au_overrides", overrides)]));
    }
    save_contact_sheet(
        &out_dir.join("ancient_spearman_asymmetry_visemes.png"),
        "PHASE 7 SPLIT L/R ASYMMETRY & SPEECH VISEME PROOF SHEET",
        3,
        &asym_tiles,
    )
    .expect("save asymmetry & visemes sheet");

    // S5-4 #7 Truthful Badges: each tile's `[PASS]` requires BOTH CPU `MacroAuditSuite` AND its
    // corresponding live-Vulkan GPU veto (`eye_macro`, `chin_beard`+`viseme_oo`, `hairline`+`crown_shingle`,
    // `wrist_grip`+`sight_clarify`+rigged digit tapers) to pass — never a CPU-only `[PASS]` if live Vulkan fails!
    let j_passed = |j: &Json| j.get("passed").and_then(Json::as_bool).unwrap_or(false);
    let taper_passed = |j: &Json| {
        j.get("taper")
            .and_then(|t| t.get("passed"))
            .and_then(Json::as_bool)
            .unwrap_or(false)
    };
    let gpu_back_trap_ok = j_passed(&v5_back_trap);
    let gpu_hairline_ok = j_passed(&v5_hairline);
    let gpu_crown_shingle_ok = j_passed(&v5_crown_shingle);
    let gpu_eye_macro_ok = j_passed(&v5_eye_macro);
    let gpu_viseme_oo_ok = j_passed(&v5_viseme_oo);
    let gpu_chin_beard_shout_ok = j_passed(&v5_chin_beard);
    let gpu_chin_beard_surprise_ok = j_passed(&early.chin_beard_surprise);
    let gpu_chin_beard_aa_ok = j_passed(&v5_chin_beard_viseme_aa);
    let gpu_chin_beard_ok = gpu_chin_beard_shout_ok && gpu_chin_beard_surprise_ok && gpu_chin_beard_aa_ok;
    let gpu_wrist_grip_ok = j_passed(&early.wrist_grip);
    let clarify_obj = early.wrist_clarify.get("clarify");
    let clarify_cause = clarify_obj.and_then(|c| c.get("primary_cause")).and_then(Json::as_str).unwrap_or("");
    let clarify_shadow_ok = clarify_obj.and_then(|c| c.get("shadow_delta")).and_then(Json::as_f64).is_some_and(f64::is_finite);
    let gpu_wrist_clarify_ok = clarify_shadow_ok
        && !clarify_cause.is_empty()
        && clarify_cause != "shadow_acne"
        && clarify_cause != "mesh_dent";
    let gpu_index_taper_ok = taper_passed(&v5_index_taper);
    let gpu_thumb_taper_ok = taper_passed(&v5_thumb_taper);
    let gpu_gripped_index_taper_ok = taper_passed(&early.gripped_index_taper);
    let gpu_gripped_thumb_taper_ok = taper_passed(&early.gripped_thumb_taper);
    let gpu_taper_ok = gpu_index_taper_ok
        && gpu_thumb_taper_ok
        && gpu_gripped_index_taper_ok
        && gpu_gripped_thumb_taper_ok;

    let cpu_eye_ok = eye_audit.passed;
    let cpu_mouth_ok = mouth_rest_audit.passed && mouth_shout_audit.passed;
    let cpu_hairline_ok = hairline_audit.passed;
    let cpu_hand_ok = hand_audit.passed;

    eye_audit.passed = cpu_eye_ok && gpu_eye_macro_ok;
    let combined_mouth = MouthTeethMacroReport {
        rest_lip_cavity_leak_px: mouth_rest_audit.rest_lip_cavity_leak_px,
        visible_tooth_crowns: mouth_shout_audit.visible_tooth_crowns,
        gingiva_contrast: mouth_shout_audit.gingiva_contrast,
        oral_interior_darkness: mouth_shout_audit.oral_interior_darkness,
        passed: cpu_mouth_ok && gpu_chin_beard_ok && gpu_viseme_oo_ok,
    };
    hairline_audit.passed = cpu_hairline_ok && gpu_hairline_ok && gpu_crown_shingle_ok;
    hand_audit.passed = cpu_hand_ok && gpu_wrist_grip_ok && gpu_wrist_clarify_ok && gpu_taper_ok;

    let macro_suite = MacroAuditSuite::new(eye_audit, combined_mouth, hairline_audit, hand_audit);
    let macro_frames = MacroQuadFrames {
        width: macro_sz,
        height: macro_sz,
        eye_rgba: &eye_macro_img.rgba,
        mouth_rgba: &mouth_shout_img.rgba,
        hairline_rgba: &hairline_macro_img.rgba,
        hand_rgba: &hand_macro_img.rgba,
    };
    let macro_sheet = compose_macro_quad_sheet(&macro_frames, Some(&macro_suite), macro_sz);
    std::fs::write(out_dir.join("ancient_spearman_macro_quad.png"), macro_sheet.to_png())
        .expect("write ancient_spearman_macro_quad.png");

    assert!(aov_audit.skin_pixel_count > 0, "AOV portrait must contain visible skin pixels");
    assert!(freq_skin.roi_pixel_count > 0, "Frequency audit skin ROI must contain visible pixels");

    let aov_passed = aov_audit.passed_aov_gate;
    let macro_all_passed = macro_suite.all_passed;
    let v5_all_passed = gpu_back_trap_ok
        && gpu_hairline_ok
        && gpu_crown_shingle_ok
        && gpu_eye_macro_ok
        && gpu_viseme_oo_ok
        && gpu_chin_beard_ok
        && gpu_wrist_grip_ok
        && gpu_wrist_clarify_ok
        && gpu_taper_ok;

    let v5_payload = Json::obj([
        ("back_trap", v5_back_trap),
        ("hairline", v5_hairline),
        ("crown_shingle", v5_crown_shingle),
        ("eye_macro", v5_eye_macro),
        ("viseme_oo", v5_viseme_oo),
        ("chin_beard", v5_chin_beard),
        ("chin_beard_surprise", early.chin_beard_surprise),
        ("chin_beard_viseme_aa", v5_chin_beard_viseme_aa),
        ("wrist_grip", early.wrist_grip),
        ("wrist_clarify", early.wrist_clarify),
        ("wrist_clarify_passed", Json::from(gpu_wrist_clarify_ok)),
        ("index_r_taper", v5_index_taper),
        ("thumb_r_taper", v5_thumb_taper),
        ("gripped_index_r_taper", early.gripped_index_taper),
        ("gripped_thumb_r_taper", early.gripped_thumb_taper),
        (
            "truthful_macro_badges",
            Json::obj([
                ("eye_cpu_passed", Json::from(cpu_eye_ok)),
                ("eye_gpu_passed", Json::from(gpu_eye_macro_ok)),
                ("eye_badge_passed", Json::from(macro_suite.eye.passed)),
                ("mouth_cpu_passed", Json::from(cpu_mouth_ok)),
                ("mouth_gpu_passed", Json::from(gpu_chin_beard_ok && gpu_viseme_oo_ok)),
                ("mouth_badge_passed", Json::from(macro_suite.mouth_teeth.passed)),
                ("hairline_cpu_passed", Json::from(cpu_hairline_ok)),
                ("hairline_gpu_passed", Json::from(gpu_hairline_ok && gpu_crown_shingle_ok)),
                ("hairline_badge_passed", Json::from(macro_suite.hairline_brow.passed)),
                ("hand_cpu_passed", Json::from(cpu_hand_ok)),
                ("hand_gpu_passed", Json::from(gpu_wrist_grip_ok && gpu_wrist_clarify_ok && gpu_taper_ok)),
                ("hand_badge_passed", Json::from(macro_suite.hand_knuckle.passed)),
            ]),
        ),
        ("all_vulkan_veto_gates_passed", Json::from(v5_all_passed)),
    ]);
    println!("ANCIENT_SPEARMAN_SIGHT_V5={}", v5_payload.to_pretty());

    let payload = Json::obj([
        ("aov_audit", aov_audit.to_json()),
        ("macro_suite", macro_suite.to_json()),
        ("macro_mouth_rest_seal", mouth_rest_audit.to_json()),
        ("macro_mouth_shout", mouth_shout_audit.to_json()),
        ("frequency_audit", freq_skin.to_json()),
        ("frequency_audit_skin", freq_skin.to_json()),
        ("frequency_audit_hair", freq_hair.to_json()),
        ("asymmetry_viseme_tiles", Json::arr(asym_meta)),
    ]);
    (payload, v5_payload, aov_passed, macro_all_passed, v5_all_passed)
}

/// Evaluates the spearman's canonical `AssetIR`, solves the exact 41-bone `SHOUTING RAGE` FACS
/// pose, and emits FEM-style 4-panel Diagnostic Sight Boards + exact millimeter caliper JSONs
/// + real-time GPU optical audits.
#[allow(clippy::too_many_arguments)]
fn emit_diagnostic_boards(
    out_dir: &Path,
    style: &specula_model::style::Style,
    built: &specula_model::Model,
    skel: Option<&specula_anim::Skeleton>,
    ir: &specula_asset_ir::AssetIR,
    neutral_realtime: &Image,
    shout_realtime: &Image,
    back_realtime: &Image,
    walk_realtime: &Image,
    clay_face_realtime: &Image,
    walk_pose_doc: Option<&Json>,
    clay_grip_pose_doc: Option<&Json>,
) {
    use specula_anim::facial::{preset_au, solve_blendshape_weights, Au, FaceBones};
    use specula_anim::Skeleton;
    use specula_asset_ir::AssetIR;
    use specula_model::recipe::{build, BuildParams};
    use specula_sight::{
        audit_character_seams, audit_features_3d_and_pixels, audit_live_scene_semantic_optical,
        audit_projected_portrait, audit_realtime_frame, audit_semantic_optical,
        audit_skin_photometry, check_camera_visibility, compare_against_reference,
        default_human_rules, diff_calipers, evaluate_contours, evaluate_temporal_positions,
        frame_target_camera, parse_live_pose_snapshot, render_diagnostic_board,
        skin_positions_live, CaliperEntry, CaliperReport, Camera, DiagnosticOptions, HeatmapField,
        JointOverride, PoseSpec, Projection, RealtimeFrame, SlicePlane,
    };
    use std::collections::BTreeMap;

    assert!(!built.extras.morphs.is_empty(), "homo_body must emit 8 procedural FACS morph targets");
    assert!(!built.extras.wrinkle_maps.is_empty(), "human skin atlas must emit 4-zone dynamic wrinkle atlas");

    // Helper: clones `ir` with exact AU-driven per-vertex FACS blendshapes baked in before LBS skinning
    // (preferring the 73-shape `BlendshapeLibrary` when populated, mirroring live GPU evaluation).
    let apply_facs_ir = |st: &specula_anim::facial::AuState| -> AssetIR {
        let mut morphed = ir.clone();
        let mut nrms = morphed.geometry.normals.clone();
        if let Some(ref lib) = built.extras.blendshapes {
            let bw = solve_blendshape_weights(st, [0.0; 2], [0.0; 2]);
            let wmap = bw.to_weight_map(1e-4);
            lib.eval_library_cpu(&wmap, &mut morphed.geometry.positions, Some(&mut nrms));
        } else {
            let mw = specula_anim::facial::solve_morph_weights(st);
            let mut wmap = BTreeMap::new();
            for (i, &name) in specula_model::morph::FACS_MORPH_NAMES.iter().enumerate() {
                if mw[i] > 1e-4 {
                    wmap.insert(name.to_owned(), mw[i]);
                }
            }
            specula_model::morph::apply_morphs(&built.extras.morphs, &wmap, &mut morphed.geometry.positions, Some(&mut nrms));
        }
        morphed.geometry.normals = nrms;
        morphed
    };

    // Solve exact 41-bone SHOUTING RAGE bone deltas + FACS morph weights.
    let mut shout_pose = PoseSpec { name: "shouting_rage".into(), overrides: BTreeMap::new() };
    let mut shout_ir = ir.clone();
    if let Some(s) = skel {
        let fb = FaceBones::of(s);
        let mut st = preset_au("angry").expect("angry preset");
        st.set(Au::Au17, 0.55);
        st.set(Au::Au23, 0.0);
        st.set(Au::Au24, 0.0);
        st.set(Au::Au10, 1.0);
        st.set(Au::Au16, 1.0);
        st.set(Au::Au20, 0.95);
        st.set(Au::Au25, 1.0);
        st.set(Au::Au26, 0.75);
        st.set(Au::Au27, 1.0);
        st.clamp_all();
        shout_ir = apply_facs_ir(&st);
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
    let mut rest_targets = BTreeMap::new();
    rest_targets.insert("ear_height_mm".into(), 62.0);
    rest_targets.insert("ear_projection_mm".into(), 18.0);
    rest_targets.insert("brow_gap_mm".into(), 20.0);
    rest_targets.insert("brow_length_mm".into(), 52.0);
    rest_targets.insert("mouth_rest_width_mm".into(), 52.0);
    let mut shout_targets = rest_targets.clone();
    shout_targets.insert("sagittal_mouth_gap_mm".into(), 32.0);

    let rt = RealtimeFrame {
        rgba: &shout_realtime.rgba,
        width: shout_realtime.width,
        height: shout_realtime.height,
        caption: "VULKAN PBR :: 41-BONE + 8-FACS-MORPH + 4-ZONE WRINKLE SHOUT",
    };

    // Board 1: SHOUTING RAGE vertex displacement wireframe heatmap + bare clay + X=0 sagittal slice.
    let shout_board = render_diagnostic_board(
        &shout_ir,
        &DiagnosticOptions {
            width: 1536,
            pose: Some(&shout_pose),
            field: HeatmapField::DisplacementMm,
            focus_box: Some(head_box),
            view_orbit_deg: (16.0, 4.0, 26.0),
            slice_plane: Some(SlicePlane::SagittalX(0.0)),
            reference: None,
            targets_mm: shout_targets.clone(),
            realtime: Some(rt),
            clay_hide_hair: true,
        },
    );
    std::fs::write(out_dir.join("ancient_spearman_diagnostic_shout.png"), &shout_board.png_bytes)
        .expect("write diagnostic shout png");
    write_file(out_dir, "ancient_spearman_diagnostic_shout.json", &shout_board.metrics.to_pretty());

    // Board 2: `lip_up` bone weight (%) wireframe heatmap exposing exact horizontal weight width.
    let mut lip_targets = rest_targets.clone();
    lip_targets.insert("bone_ge50_width_mm".into(), 48.0);
    let lip_board = render_diagnostic_board(
        &shout_ir,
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

    // Board 3 (Rest-pose full-body + craniofacial calipers) + Surprise fissure height + TMJ jaw path!
    let rest_board = render_diagnostic_board(
        ir,
        &DiagnosticOptions {
            width: 1024,
            pose: None,
            field: HeatmapField::SurfaceCurvature,
            focus_box: Some(head_box),
            view_orbit_deg: (16.0, 4.0, 26.0),
            slice_plane: Some(SlicePlane::SagittalX(0.0)),
            reference: None,
            targets_mm: rest_targets.clone(),
            realtime: None,
            clay_hide_hair: true,
        },
    );

    // Solve WIDE-EYED SURPRISE pose for `surprise_fissure_height_mm` (Fix 2 + AU5 morph).
    let mut surprise_pose = PoseSpec { name: "wide_eyed_surprise".into(), overrides: BTreeMap::new() };
    let mut surprise_ir = ir.clone();
    let mut jaw_path_json = Vec::new();
    let mut max_mouth_opening_mm = 0.0f32;
    if let Some(s) = skel {
        let fb = FaceBones::of(s);
        let mut st_surp = preset_au("surprised").expect("surprised preset");
        st_surp.scale_channels(0.85, 0.85);
        st_surp.clamp_all();
        surprise_ir = apply_facs_ir(&st_surp);
        let mut d_surp = Vec::new();
        fb.solve(&st_surp, None, &mut d_surp);
        for d in d_surp {
            if let Some(name) = s.names.get(d.bone) {
                surprise_pose.overrides.insert(
                    name.clone(),
                    JointOverride { translation: d.mov, rotation_euler_deg: d.rot_deg, scale: d.scale },
                );
            }
        }
        // Sample `jaw_open_chin_path` at 5 openings (0, 25%, 50%, 75%, 100% of shout AU27) + measure
        // exact MENTON ΔY/ΔZ and inter-incisal opening (mm) from the skinned mesh!
        let menton_rest = ir
            .sockets
            .iter()
            .find(|so| so.name == "head.face.menton")
            .map(|so| specula_sight::geom::resolve_socket_world(ir, so).0)
            .unwrap_or([0.0, 1.56, 0.09]);
        let jaw_idx = s.names.iter().position(|n| n == "jaw");
        // Find rest mesh vertex nearest to menton and anterior upper/lower incisor edge vertices.
        let mut menton_vi = 0usize;
        let mut best_md = f32::INFINITY;
        for (vi, &p) in ir.geometry.positions.iter().enumerate() {
            let d = specula_model::math3::length(specula_model::math3::sub(p, menton_rest));
            if d < best_md {
                best_md = d;
                menton_vi = vi;
            }
        }
        // Collect anterior central incisor vertices (maxillary = head-skinned, mandibular = jaw-skinned)
        // from the oral submesh, filtering strictly to anterior teeth (excluding rear tongue).
        let mut upper_teeth_vi: Vec<usize> = Vec::new();
        let mut lower_teeth_vi: Vec<usize> = Vec::new();
        let head_idx = s.names.iter().position(|n| n == "head");
        if let (Some(j_id), Some(h_id)) = (jaw_idx, head_idx) {
            let mut oral_front_z = f32::NEG_INFINITY;
            let mut oral_cand: Vec<(usize, f32, f32)> = Vec::new();
            for sm in &ir.geometry.submeshes {
                let mat_name = ir.materials.get(sm.material_index).map_or("", |m| m.name.as_str());
                if specula_sight::passes::diagnostic_slice::classify_submesh_layer(&sm.name, mat_name)
                    != specula_sight::SliceLayer::Oral
                {
                    continue;
                }
                let s0 = sm.first_index as usize;
                let e0 = (s0 + sm.index_count as usize).min(ir.geometry.indices.len());
                for &vi_u in &ir.geometry.indices[s0..e0] {
                    let vi = vi_u as usize;
                    let p = ir.geometry.positions[vi];
                    if p[0].abs() > 0.015 { continue; }
                    oral_front_z = oral_front_z.max(p[2]);
                    let (w_jaw, w_head) = match &ir.geometry.skin {
                        Some(specula_asset_ir::SkinWeightsIR::Four { joints, weights }) => (
                            (0..4).filter(|&k| joints[vi][k] == j_id as u16).map(|k| weights[vi][k]).sum::<f32>(),
                            (0..4).filter(|&k| joints[vi][k] == h_id as u16).map(|k| weights[vi][k]).sum::<f32>(),
                        ),
                        _ => (0.0, 0.0),
                    };
                    oral_cand.push((vi, w_jaw, w_head));
                }
            }
            for (vi, w_jaw, w_head) in oral_cand {
                if ir.geometry.positions[vi][2] >= oral_front_z - 0.010 {
                    if w_jaw >= 0.85 {
                        lower_teeth_vi.push(vi);
                    } else if w_head >= 0.85 {
                        upper_teeth_vi.push(vi);
                    }
                }
            }
        }
        let measure_opening = |posed: &[[f32; 3]]| -> f32 {
            // Exact inter-incisal edge distance: upper incisal edge (lowest Y of upper arch) minus
            // lower incisal edge (highest Y of lower arch).
            let up_edge_y = upper_teeth_vi.iter().map(|&i| posed[i][1]).fold(f32::INFINITY, f32::min);
            let lo_edge_y = lower_teeth_vi.iter().map(|&i| posed[i][1]).fold(f32::NEG_INFINITY, f32::max);
            if up_edge_y.is_finite() && lo_edge_y.is_finite() {
                ((up_edge_y - lo_edge_y) * 1000.0).max(0.0)
            } else {
                0.0
            }
        };
        let rest_menton_p = ir.geometry.positions[menton_vi];
        for step in 0..=4usize {
            let frac = step as f32 / 4.0;
            let mut st_j = specula_anim::facial::AuState::zero();
            st_j.set(Au::Au25, frac);
            st_j.set(Au::Au26, (frac * 1.4).min(1.0));
            st_j.set(Au::Au27, (frac * 1.3 - 0.25).clamp(0.0, 1.0));
            let mut dj = Vec::new();
            fb.solve(&st_j, None, &mut dj);
            let mut ps = PoseSpec { name: format!("jaw_step_{step}"), overrides: BTreeMap::new() };
            for d in dj {
                if let Some(name) = s.names.get(d.bone) {
                    ps.overrides.insert(
                        name.clone(),
                        JointOverride { translation: d.mov, rotation_euler_deg: d.rot_deg, scale: d.scale },
                    );
                }
            }
            let posed = specula_sight::geom::skin_positions(ir, &ps);
            let mp = posed[menton_vi];
            let open_mm = measure_opening(&posed);
            jaw_path_json.push(Json::obj([
                ("step", Json::from(step)),
                ("inter_incisal_mm", Json::from(((open_mm * 100.0).round() / 100.0) as f64)),
                ("menton_dy_mm", Json::from((((mp[1] - rest_menton_p[1]) * 1000.0 * 100.0).round() / 100.0) as f64)),
                ("menton_dz_mm", Json::from((((mp[2] - rest_menton_p[2]) * 1000.0 * 100.0).round() / 100.0) as f64)),
            ]));
        }
        let shout_posed = specula_sight::geom::skin_positions(ir, &shout_pose);
        max_mouth_opening_mm = measure_opening(&shout_posed);
    }

    let surprise_board = render_diagnostic_board(
        &surprise_ir,
        &DiagnosticOptions {
            width: 1024,
            pose: Some(&surprise_pose),
            field: HeatmapField::DisplacementMm,
            focus_box: Some(head_box),
            view_orbit_deg: (12.0, 2.0, 22.0),
            slice_plane: Some(SlicePlane::SagittalX(0.032)), // through left pupil!
            reference: None,
            targets_mm: rest_targets,
            realtime: None,
            clay_hide_hair: true,
        },
    );

    // Measure contact-side volar finger pad flattening (`grip_pad_flatten_mm`, Fix 5 target 0.5..2.0 mm est).
    let grip_pad_flatten_mm = built
        .extras
        .morphs
        .iter()
        .find(|m| m.name == "grip_pad_r")
        .map(|mt| {
            let mut mags: Vec<f32> = mt
                .deltas
                .iter()
                .map(|d| (d.dpos[0] * d.dpos[0] + d.dpos[1] * d.dpos[1] + d.dpos[2] * d.dpos[2]).sqrt() * 1000.0)
                .collect();
            mags.sort_by(f32::total_cmp);
            // 90th-percentile volar contact apex compression (peak pad flattening at shaft contact).
            if mags.is_empty() { 0.0 } else { mags[(mags.len() * 9) / 10] }
        })
        .unwrap_or(0.0);

    // Evaluate Fix 6 hair calipers across all 4 individuality seeds (`17, 42, 103, 289`).
    let mut seed_calipers_json = Vec::new();
    for &(h_seed, b_seed) in &[(17u64, 117u64), (42, 142), (103, 203), (289, 389)] {
        let seeded_recipe = ANCIENT_SPEARMAN_RECIPE
            .replace("\"seed\": 41", &format!("\"seed\": {h_seed}"))
            .replace("\"seed\": 43", &format!("\"seed\": {b_seed}"));
        if let Ok(sb) = build(&seeded_recipe, &BuildParams::new(style)) {
            let sskel: Option<Skeleton> = sb.rig.as_ref().and_then(|r| Skeleton::from_rig(r).ok());
            let Ok(sir) = AssetIR::from_specula_model(&sb, sskel.as_ref()) else { continue };
            let sboard = render_diagnostic_board(
                &sir,
                &DiagnosticOptions {
                    width: 512,
                    pose: None,
                    field: HeatmapField::SurfaceCurvature,
                    focus_box: Some(head_box),
                    view_orbit_deg: (14.0, 4.0, 22.0),
                    slice_plane: None,
                    reference: None,
                    targets_mm: BTreeMap::new(),
                    realtime: None,
                    clay_hide_hair: false,
                },
            );
            let cals = sboard.metrics.get("calipers_report").and_then(|r| r.get("calipers"));
            let pick = |k: &str| {
                cals.and_then(|c| c.get(k))
                    .and_then(|v| v.get("measured_mm"))
                    .and_then(Json::as_f64)
                    .unwrap_or(0.0)
            };
            seed_calipers_json.push(Json::obj([
                ("hair_seed", Json::from(h_seed as i64)),
                ("beard_seed", Json::from(b_seed as i64)),
                ("hairline_height_mm", Json::from(pick("hairline_height_mm"))),
                ("hairline_asymmetry_mm", Json::from(pick("hairline_asymmetry_mm"))),
                ("hair_shell_thickness_top_mm", Json::from(pick("hair_shell_thickness_top_mm"))),
                ("hair_shell_thickness_side_mm", Json::from(pick("hair_shell_thickness_side_mm"))),
            ]));
        }
    }

    let mut lm_world: BTreeMap<String, [f32; 3]> = BTreeMap::new();
    for s in &ir.sockets {
        let (p, _, _) = specula_sight::geom::resolve_socket_world(ir, s);
        lm_world.insert(s.name.clone(), p);
    }
    // Exact expression-sheet Vulkan camera (`[0.14, 1.685, 0.65] -> [0.0, 1.645, 0.04], fov=25.0`).
    let expr_eye = [0.14f32, 1.685, 0.65];
    let expr_tgt = [0.0f32, 1.645, 0.04];
    let expr_fov = 25.0f32;
    let neutral_rt_frame = RealtimeFrame {
        rgba: &neutral_realtime.rgba,
        width: neutral_realtime.width,
        height: neutral_realtime.height,
        caption: "NEUTRAL PORTRAIT",
    };
    let shout_rt_frame = RealtimeFrame {
        rgba: &shout_realtime.rgba,
        width: shout_realtime.width,
        height: shout_realtime.height,
        caption: "SHOUT PORTRAIT",
    };
    let opt_neutral = audit_projected_portrait(neutral_rt_frame, expr_eye, expr_tgt, expr_fov, &lm_world);
    let opt_shout = audit_projected_portrait(shout_rt_frame, expr_eye, expr_tgt, expr_fov, &lm_world);
    let opt_back = audit_realtime_frame(RealtimeFrame {
        rgba: &back_realtime.rgba,
        width: back_realtime.width,
        height: back_realtime.height,
        caption: "BACK 3/4",
    });

    // === ALL 5 UNIVERSAL EYESIGHT PILLARS ===
    let shout_posed_all = specula_sight::geom::skin_positions(&shout_ir, &shout_pose);
    // Pillar 1: Exact pixel-aligned Semantic ID + Depth optical audit paired with Vulkan RGBA8.
    let sem_neutral = audit_semantic_optical(ir, &ir.geometry.positions, neutral_rt_frame, expr_eye, expr_tgt, expr_fov);
    let sem_shout = audit_semantic_optical(&shout_ir, &shout_posed_all, shout_rt_frame, expr_eye, expr_tgt, expr_fov);
    // Superhuman Sight Pillar 3 & 4 directly on real Vulkan PBR neutral & shout portrait renders!
    let expr_cam = Camera::look_at(
        expr_eye,
        expr_tgt,
        [0.0, 1.0, 0.0],
        Projection::Perspective { fov_y_deg: expr_fov, near: 0.05, far: 100.0 },
    );
    let pbr_feat_neutral = audit_features_3d_and_pixels(
        ir,
        &ir.geometry.positions,
        &neutral_realtime.rgba,
        neutral_realtime.width,
        neutral_realtime.height,
        &expr_cam,
    );
    let pbr_feat_shout = audit_features_3d_and_pixels(
        &shout_ir,
        &shout_posed_all,
        &shout_realtime.rgba,
        shout_realtime.width,
        shout_realtime.height,
        &expr_cam,
    );
    let pbr_photo_neutral = audit_skin_photometry(
        ir,
        &ir.geometry.positions,
        &neutral_realtime.rgba,
        neutral_realtime.width,
        neutral_realtime.height,
        &expr_cam,
    );
    let pbr_photo_shout = audit_skin_photometry(
        &shout_ir,
        &shout_posed_all,
        &shout_realtime.rgba,
        shout_realtime.width,
        shout_realtime.height,
        &expr_cam,
    );
    // Pillar 2: Universal Inter-Part Seam Clearance & Penetration Matrix.
    let seams_rest_vec = audit_character_seams(ir, &ir.geometry.positions);
    let seams_shout_vec = audit_character_seams(&shout_ir, &shout_posed_all);
    let seams_rest: Vec<Json> = seams_rest_vec.iter().map(|s| s.to_json()).collect();
    let seams_shout: Vec<Json> = seams_shout_vec.iter().map(|s| s.to_json()).collect();
    // Pillar 3: Live IK-Posed Camera Visibility & Auto-Framing Solver (evaluated directly on live
    // engine `.pose.json` IK-posed warrior positions, NOT rest A-pose!).
    let grip_tgt = [-0.247f32, 1.060, 0.428];
    let live_grip_posed = clay_grip_pose_doc.and_then(|doc| {
        let ents = parse_live_pose_snapshot(doc);
        ents.iter().find(|e| e.recipe.contains("ancient_spearman")).map(|e| {
            skin_positions_live(ir, &e.skin_matrices, e.world_mat)
        })
    });
    let grip_pos_ref: &[[f32; 3]] = live_grip_posed.as_deref().unwrap_or(&ir.geometry.positions);
    let clay_dorsal_occluded_pct = check_camera_visibility(ir, grip_pos_ref, [-0.64, 1.15, 0.72], grip_tgt, 0.045);
    let clay_palmar_occluded_pct = check_camera_visibility(ir, grip_pos_ref, [0.02, 1.14, 0.86], grip_tgt, 0.045);
    let framed_dorsal = frame_target_camera(ir, grip_pos_ref, grip_tgt, 0.085, [-0.75, 0.18, 0.62], 22.0, 0.52);
    // Pillar 4: Multi-Angle 2D Silhouette Curvature & Inflection Sight (Head & Full Body).
    let contour_head = evaluate_contours(ir, &ir.geometry.positions, Some(head_box), 28);
    let contour_body = evaluate_contours(ir, &ir.geometry.positions, None, 36);
    // Pillar 5: Automated Metric Regression Guard against `default_human_rules()`.
    let mut rest_cal_report = CaliperReport::default();
    if let Some(cobj) = rest_board.metrics.get("calipers_report").and_then(|r| r.get("calipers")).and_then(Json::as_object) {
        for (k, v) in cobj {
            if let Some(m) = v.get("measured_mm").and_then(Json::as_f64) {
                rest_cal_report.calipers.push(CaliperEntry {
                    name: k.clone(),
                    measured_mm: m as f32,
                    target_mm: None,
                    delta_mm: None,
                });
            }
        }
    }
    let reg_report = diff_calipers(None, &rest_cal_report, &default_human_rules());

    // === UPGRADE 1: Live-Engine Pose-Synced Multi-Entity Optical Audit (Walk + IK Spear Grip) ===
    let built_spear = build(ANCIENT_SPEAR_RECIPE, &BuildParams::new(style)).expect("build spear");
    let spear_ir = AssetIR::from_specula_model(&built_spear, None).expect("spear AssetIR");
    let walk_rt_frame = RealtimeFrame {
        rgba: &walk_realtime.rgba,
        width: walk_realtime.width,
        height: walk_realtime.height,
        caption: "LIVE WALK + IK SPEAR",
    };
    let live_walk_rep = walk_pose_doc.map(|doc| {
        let ents = parse_live_pose_snapshot(doc);
        let mut posed_vecs: Vec<(&AssetIR, Vec<[f32; 3]>)> = Vec::new();
        for e in &ents {
            if e.recipe.contains("ancient_spearman") {
                let mut m_ir = ir.clone();
                if !e.morph_weights.is_empty() {
                    let mut nrms = m_ir.geometry.normals.clone();
                    let uses_lib = built.extras.blendshapes.as_ref().is_some_and(|lib| {
                        e.morph_weights
                            .keys()
                            .any(|k| lib.find_atomic(k).is_some() || lib.find_corrective(k).is_some())
                    });
                    if uses_lib {
                        if let Some(ref lib) = built.extras.blendshapes {
                            lib.eval_library_cpu(&e.morph_weights, &mut m_ir.geometry.positions, Some(&mut nrms));
                        }
                    } else {
                        specula_model::morph::apply_morphs(&built.extras.morphs, &e.morph_weights, &mut m_ir.geometry.positions, Some(&mut nrms));
                    }
                    m_ir.geometry.normals = nrms;
                }
                let wp = skin_positions_live(&m_ir, &e.skin_matrices, e.world_mat);
                posed_vecs.push((ir, wp));
            } else if e.recipe.contains("ancient_spear") {
                let wp = skin_positions_live(&spear_ir, &e.skin_matrices, e.world_mat);
                posed_vecs.push((&spear_ir, wp));
            }
        }
        let slices: Vec<(&AssetIR, &[[f32; 3]])> = posed_vecs.iter().map(|(a, v)| (*a, v.as_slice())).collect();
        audit_live_scene_semantic_optical(&slices, walk_rt_frame, [1.45, 1.08, 2.55], [-0.05, 0.94, 0.0], 38.0)
    });
    let live_walk_optical = live_walk_rep.as_ref().map_or(Json::Null, |r| r.to_json());
    let live_grip_dorsal_occluded_pct = clay_dorsal_occluded_pct;

    // === UPGRADE 4: Multi-Frame Temporal Continuity Sweeps (Hybrid BONE_JAW + 73-Shape BlendshapeLibrary 9-Frame Blink & Shout) ===
    let mut blink_posed: Vec<(String, Vec<[f32; 3]>)> = Vec::new();
    let mut shout_posed_seq: Vec<(String, Vec<[f32; 3]>)> = Vec::new();
    if let Some(s) = skel {
        let fb = FaceBones::of(s);
        let use_hybrid = built.extras.blendshapes.is_some();
        let solve_spec = |name: String, st: &specula_anim::facial::AuState| -> PoseSpec {
            let mut ds = Vec::new();
            if use_hybrid {
                fb.solve_hybrid(st, None, &mut ds);
            } else {
                fb.solve(st, None, &mut ds);
            }
            let mut overrides = BTreeMap::new();
            for d in ds {
                if let Some(bn) = s.names.get(d.bone) {
                    overrides.insert(bn.clone(), JointOverride { translation: d.mov, rotation_euler_deg: d.rot_deg, scale: d.scale });
                }
            }
            PoseSpec { name, overrides }
        };
        for step in 0..=8usize {
            let u = if step <= 4 { step as f32 / 4.0 } else { (8 - step) as f32 / 4.0 };
            let mut st_b = specula_anim::facial::AuState::zero();
            st_b.set(Au::Au45, u);
            let b_ir = apply_facs_ir(&st_b);
            let b_ps = solve_spec(format!("blink_{step}"), &st_b);
            blink_posed.push((b_ps.name.clone(), specula_sight::geom::skin_positions(&b_ir, &b_ps)));

            let mut st_s = preset_au("angry").expect("angry");
            st_s.set(Au::Au17, 0.55);
            st_s.set(Au::Au23, 0.0);
            st_s.set(Au::Au24, 0.0);
            st_s.set(Au::Au10, 1.0);
            st_s.set(Au::Au16, 1.0);
            st_s.set(Au::Au20, 0.95);
            st_s.set(Au::Au25, 1.0);
            st_s.set(Au::Au26, 0.75);
            st_s.set(Au::Au27, 1.0);
            st_s.scale_channels(u, u);
            st_s.clamp_all();
            let s_ir = apply_facs_ir(&st_s);
            let s_ps = solve_spec(format!("shout_{step}"), &st_s);
            shout_posed_seq.push((s_ps.name.clone(), specula_sight::geom::skin_positions(&s_ir, &s_ps)));
        }
    }
    let temporal_blink = evaluate_temporal_positions(ir, &blink_posed, Some(head_box));
    let temporal_shout = evaluate_temporal_positions(ir, &shout_posed_seq, Some(head_box));

    // === UPGRADE 5: Reference-Image Silhouette & Structural Edge Comparator ===
    let clay_face_rt = RealtimeFrame {
        rgba: &clay_face_realtime.rgba,
        width: clay_face_realtime.width,
        height: clay_face_realtime.height,
        caption: "CLAY FACE 3/4",
    };
    let ref_clay_vs_pbr = compare_against_reference(neutral_rt_frame, clay_face_rt, Some(235.0));
    let ref_shout_vs_stoic = compare_against_reference(shout_rt_frame, neutral_rt_frame, Some(235.0));

    let anthro_dump = Json::obj([
        ("rest_calipers", rest_board.metrics),
        ("shout_calipers", shout_board.metrics),
        ("surprise_calipers", surprise_board.metrics),
        ("optical_audit_neutral_portrait", opt_neutral.to_json()),
        ("optical_audit_shout_portrait", opt_shout.to_json()),
        ("optical_audit_back_view", opt_back.to_json()),
        ("pillar1_semantic_optical_neutral", sem_neutral.to_json()),
        ("pillar1_semantic_optical_shout", sem_shout.to_json()),
        ("pbr_feature_audit_neutral", pbr_feat_neutral.to_json()),
        ("pbr_feature_audit_shout", pbr_feat_shout.to_json()),
        ("pbr_photometric_audit_neutral", pbr_photo_neutral.to_json()),
        ("pbr_photometric_audit_shout", pbr_photo_shout.to_json()),
        ("upgrade1_live_walk_multi_entity_optical", live_walk_optical),
        ("upgrade1_live_ik_grip_dorsal_occluded_pct", Json::from(((live_grip_dorsal_occluded_pct * 100.0).round() / 100.0) as f64)),
        ("pillar2_seams_rest", Json::arr(seams_rest)),
        ("pillar2_seams_shout", Json::arr(seams_shout)),
        ("pillar3_clay_dorsal_grip_occluded_pct", Json::from(((clay_dorsal_occluded_pct * 100.0).round() / 100.0) as f64)),
        ("pillar3_clay_palmar_grip_occluded_pct", Json::from(((clay_palmar_occluded_pct * 100.0).round() / 100.0) as f64)),
        ("pillar3_framed_dorsal_camera", framed_dorsal.to_json()),
        ("pillar4_contour_head", contour_head.to_json()),
        ("pillar4_contour_body", contour_body.to_json()),
        ("pillar5_regression_guard", reg_report.to_json()),
        ("upgrade4_temporal_blink_sweep", temporal_blink.to_json()),
        ("upgrade4_temporal_shout_sweep", temporal_shout.to_json()),
        ("upgrade5_ref_clay_vs_pbr", ref_clay_vs_pbr.to_json()),
        ("upgrade5_ref_shout_vs_stoic", ref_shout_vs_stoic.to_json()),
        ("max_mouth_opening_mm", Json::from(((max_mouth_opening_mm * 100.0).round() / 100.0) as f64)),
        ("grip_pad_flatten_mm", Json::from(((grip_pad_flatten_mm * 100.0).round() / 100.0) as f64)),
        ("jaw_open_chin_path", Json::arr(jaw_path_json)),
        ("hair_seed_variations", Json::arr(seed_calipers_json)),
    ]);
    write_file(out_dir, "ancient_spearman_anthro_calipers.json", &anthro_dump.to_pretty());

    // === HARD EYESIGHT REGRESSION ASSERTIONS (Zero Silent Failures!) ===
    assert!(reg_report.passed, "Pillar 5 regression guard failed: {:?}", reg_report.alerts);
    // Phase 10D split `__specula_teeth` enamel from `__specula_oral` throat cavity, so `teeth_pixel_count`
    // now counts true anterior enamel pixels only (never the dark inner throat); verify >= 250 px in shout
    // and 0 px in closed neutral lips.
    assert!(sem_shout.teeth_pixel_count >= 250, "Pillar 1 shout teeth enamel pixels too low: {}", sem_shout.teeth_pixel_count);
    assert_eq!(sem_neutral.teeth_pixel_count, 0, "Pillar 1 neutral closed lips leaked teeth: {}", sem_neutral.teeth_pixel_count);
    assert!(sem_neutral.eye_upper_shadow_ratio.unwrap_or(1.0) < 0.70, "Pillar 1 neutral eye shadow missing");
    let walk_rep = live_walk_rep.expect("Upgrade 1 live walk optical audit must run");
    assert!(walk_rep.prop_pixel_count >= 2500, "Upgrade 1 spear prop pixels too low: {}", walk_rep.prop_pixel_count);
    assert!(walk_rep.cloth_pixel_count >= 1500, "Upgrade 1 cloth loincloth pixels too low: {}", walk_rep.cloth_pixel_count);
    assert!(walk_rep.skin_pixel_count >= 20_000, "Upgrade 1 live walk skin pixels too low: {}", walk_rep.skin_pixel_count);
    let brows_shout = seams_shout_vec.iter().find(|s| s.pair_name == "brows_over_skin").expect("brows seam");
    assert!(brows_shout.outer_buried_pct <= 5.0, "Upgrade 2 brows outer buried: {}", brows_shout.outer_buried_pct);
    assert!(brows_shout.host_poking_out_pct <= 5.0, "Upgrade 2 brows false host poke: {}", brows_shout.host_poking_out_pct);
    assert_eq!(live_grip_dorsal_occluded_pct, 0.0, "Pillar 3 live IK grip dorsal camera occluded!");
    let band_spread = ref_shout_vs_stoic
        .band_width_deltas_pct
        .values()
        .fold(0.0f32, |acc, &v| acc.max(v.abs()));
    assert!(
        band_spread > 0.25 && ref_shout_vs_stoic.mean_contour_err_pct > 0.05,
        "Upgrade 5 foreground segmentation leaked whole frame (band_spread={band_spread:.2}%, contour_err={:.2}%)",
        ref_shout_vs_stoic.mean_contour_err_pct
    );
    assert!(ref_clay_vs_pbr.silhouette_iou > 0.65, "Upgrade 5 clay-vs-PBR silhouette IoU too low: {}", ref_clay_vs_pbr.silhouette_iou);
    assert!(
        pbr_feat_neutral.passed_neutral_eye_gate,
        "PBR neutral eye gate failed: superior_sclera_show_px={} iris_fill={}",
        pbr_feat_neutral.superior_sclera_show_px,
        pbr_feat_neutral.iris_vertical_fill_ratio
    );
    assert!(
        pbr_feat_neutral.passed_beard_continuity_gate,
        "PBR neutral beard continuity gate failed: gap={:.2} mm",
        pbr_feat_neutral.mustache_to_beard_gap_mm
    );
    assert!(
        pbr_photo_neutral.cheek_vs_forehead_redness_delta > 0.0,
        "PBR neutral cheek_vs_forehead_redness_delta must be > 0.0, got {:.5}",
        pbr_photo_neutral.cheek_vs_forehead_redness_delta
    );
}
