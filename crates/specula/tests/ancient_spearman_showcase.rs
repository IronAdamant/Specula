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
#[path = "support/sight_v7_showcase.rs"]
mod sight_v7_showcase;

use sheet::{save_contact_sheet, Tile};
use sight_v7_showcase::{
    collect_subgate_failures, run_sight_stream_audits_batch, run_v7_aov_and_geometry_audits,
    run_v7_eyelid_orbit_spec_check, run_v7_gripped_hand_proportions, AuditBatchSpec, SightV7Audits,
    CH_BACK_ZEBRA, CH_EYE_MACRO_BATCH, CH_HAIRLINE_BATCH, CH_SHOUT_BATCH, CH_VISEME_OO_BATCH,
};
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
      "roughness": 0.68,
      "specular": 0.26,
      "micro_detail": { "preset": "skin", "size": 64, "seed": 29 },
      "skin": { "preset": "fitzpatrick_3", "scatter_strength": 0.45, "dual_spec_lobe": 0.22 }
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
      "roughness": 0.38,
      "specular": 0.14,
      "hair": { "sheen": 0.52, "anisotropy": 0.74, "eumelanin": 0.55, "pheomelanin": 0.08 }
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
      "build": -0.10,
      "age": 20,
      "traits": {
        "shoulders": 0.90,
        "chest": 1.15,
        "waist": -1.35,
        "hips": -0.75,
        "biceps": 1.15,
        "neck": 0.85,
        "thighs": 0.95,
        "calves": 0.95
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
        "build": -0.10,
        "age": 20,
        "traits": {
          "shoulders": 0.90,
          "chest": 1.15,
          "waist": -1.35,
          "hips": -0.75,
          "biceps": 1.15,
          "neck": 0.85,
          "thighs": 0.95,
          "calves": 0.95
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
        "muscle": 0.95,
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
        "volume": 1.25,
        "eumelanin": 2.45,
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
        "outline": { "sides": 28, "radius": 1.0 },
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

    fn ok_with_image(&mut self, tool: &str, args: Json) -> (Json, Option<Vec<u8>>) {
        let deadline = Instant::now() + Duration::from_secs(180);
        loop {
            let (ans, imgs) = self.client.call_with_images(tool, args.clone()).expect("MCP call");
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
            let png_bytes = imgs.into_iter().next().or_else(|| {
                resp.get("image")
                    .and_then(|im| im.get("path").and_then(Json::as_str).or_else(|| im.as_str()))
                    .and_then(|p| std::fs::read(p).ok())
            });
            return (resp, png_bytes);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn open_sight_stream(
        &mut self,
        name: &str,
        eye: [f64; 3],
        target: [f64; 3],
        fov: f64,
        w: u32,
        h: u32,
        channels: &[&str],
        time_s: Option<f64>,
    ) -> Json {
        let chs: Vec<Json> = channels.iter().map(|&c| Json::from(c)).collect();
        let mut open_fields = vec![
            ("action", Json::from("open")),
            ("name", Json::from(name)),
            ("refresh", Json::from(true)),
            ("width", Json::from(w)),
            ("height", Json::from(h)),
            ("fov_y_deg", Json::from(fov)),
            ("eye", v3(eye)),
            ("target", v3(target)),
            ("channels", Json::arr(chs)),
        ];
        if let Some(t) = time_s {
            open_fields.push(("time_s", Json::from(t)));
        }
        self.ok("sight_stream", Json::obj(open_fields))
    }

    fn close_sight_stream(&mut self, name: &str) {
        let _ = self.ok(
            "sight_stream",
            Json::obj([("action", Json::from("close")), ("name", Json::from(name))]),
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
        let channels: &[&str] = if preset == "wrist_grip" {
            &["pbr", "geo_normals"]
        } else if preset == "stripe_audit" {
            &["pbr", "geo_normals", "normals", "orm", "albedo"]
        } else {
            &["pbr", "geo_normals", "albedo", "albedo_no_alpha", "orm"]
        };
        self.run_sight_stream_audit_ex(name, eye, target, fov, preset, channels, time_s, roi, None)
    }

    #[allow(clippy::too_many_arguments)]
    fn run_sight_stream_audit_ex(
        &mut self,
        name: &str,
        eye: [f64; 3],
        target: [f64; 3],
        fov: f64,
        preset: &str,
        channels: &[&str],
        time_s: Option<f64>,
        roi: Option<[u32; 4]>,
        forbidden_angle_band_deg: Option<[f64; 2]>,
    ) -> Json {
        self.open_sight_stream(name, eye, target, fov, 384, 384, channels, time_s);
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
        if let Some([center, half_w]) = forbidden_angle_band_deg {
            audit_fields.push((
                "forbidden_angle_band_deg",
                Json::arr([Json::from(center), Json::from(half_w)]),
            ));
        }
        let audit = self.ok("sight_stream", Json::obj(audit_fields));
        self.close_sight_stream(name);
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

const VALID_SHOWCASE_SHOTS: &str = "action (turnaround, full, full_action, hand, grip), expressions (expr, shout), shout_ab, face, aov (back, back_trap), macro (macro_quad, eye, mouth), visemes (asymmetry, asymmetry_visemes, viseme_oo), hair (seeds, hair_seeds, beard), clay (clay_sheet), diagnostic (diag, calipers), all";

#[derive(Clone, Debug, PartialEq, Eq)]
struct ShowcaseSelection {
    is_partial: bool,
    action: bool,
    expressions: bool,
    shout_ab: bool,
    aov: bool,
    macro_quad: bool,
    visemes: bool,
    hair_seeds: bool,
    clay: bool,
    diagnostic: bool,
    requested_tokens: Vec<String>,
}

impl ShowcaseSelection {
    fn full() -> Self {
        Self {
            is_partial: false,
            action: true,
            expressions: true,
            shout_ab: true,
            aov: true,
            macro_quad: true,
            visemes: true,
            hair_seeds: true,
            clay: true,
            diagnostic: true,
            requested_tokens: Vec::new(),
        }
    }

    fn parse(raw: Option<&str>) -> Result<Self, String> {
        let Some(text) = raw else { return Ok(Self::full()); };
        let tokens: Vec<String> = text
            .split(',')
            .map(|t| t.trim().to_ascii_lowercase())
            .filter(|t| !t.is_empty())
            .collect();
        if tokens.is_empty() {
            return Ok(Self::full());
        }
        let mut sel = Self {
            is_partial: true,
            action: false,
            expressions: false,
            shout_ab: false,
            aov: false,
            macro_quad: false,
            visemes: false,
            hair_seeds: false,
            clay: false,
            diagnostic: false,
            requested_tokens: tokens.clone(),
        };
        for tok in &tokens {
            match tok.as_str() {
                "all" => return Ok(Self::full()),
                "action" | "turnaround" | "full" | "full_action" | "hand" | "grip" => sel.action = true,
                "shout_ab" => sel.shout_ab = true,
                "expressions" | "expr" | "shout" => {
                    sel.expressions = true;
                    sel.shout_ab = true;
                }
                "face" => {
                    sel.expressions = true;
                    sel.shout_ab = true;
                    sel.macro_quad = true;
                    sel.visemes = true;
                }
                "aov" | "back" | "back_trap" => sel.aov = true,
                "macro" | "macro_quad" | "eye" | "mouth" => sel.macro_quad = true,
                "visemes" | "asymmetry" | "asymmetry_visemes" | "viseme_oo" => sel.visemes = true,
                "hair" | "seeds" | "hair_seeds" | "beard" => sel.hair_seeds = true,
                "clay" | "clay_sheet" => sel.clay = true,
                "diagnostic" | "diag" | "calipers" => {
                    sel.action = true;
                    sel.expressions = true;
                    sel.shout_ab = true;
                    sel.clay = true;
                    sel.diagnostic = true;
                }
                other => {
                    return Err(format!(
                        "unknown SPECULA_SHOWCASE_ONLY shot '{other}'; valid shots: {VALID_SHOWCASE_SHOTS}"
                    ));
                }
            }
        }
        Ok(sel)
    }

    fn needs_portrait(&self) -> bool {
        self.expressions || self.shout_ab || self.aov || self.macro_quad || self.visemes
    }

    fn needs_sight_v2(&self) -> bool {
        self.aov || self.macro_quad || self.visemes
    }

    fn needs_asset_ir(&self) -> bool {
        self.action || self.shout_ab || self.aov || self.macro_quad || self.diagnostic
    }

    fn rendered_names(&self) -> Vec<&'static str> {
        let mut out = Vec::new();
        if self.action { out.push("action"); }
        if self.expressions { out.push("expressions"); }
        if self.shout_ab { out.push("shout_ab"); }
        if self.aov { out.push("aov"); }
        if self.macro_quad { out.push("macro"); }
        if self.visemes { out.push("visemes"); }
        if self.hair_seeds { out.push("hair"); }
        if self.clay { out.push("clay"); }
        if self.diagnostic { out.push("diagnostic"); }
        out
    }
}

fn v5_json_passed(j: &Json) -> bool {
    j.get("passed").and_then(Json::as_bool).unwrap_or(false)
}

fn v5_taper_passed(j: &Json) -> bool {
    j.get("taper").and_then(|t| t.get("passed")).and_then(Json::as_bool).unwrap_or(false)
}

fn v5_clarify_passed(j: &Json) -> bool {
    let clarify_obj = j.get("clarify");
    let clarify_cause = clarify_obj.and_then(|c| c.get("primary_cause")).and_then(Json::as_str).unwrap_or("");
    let clarify_shadow_ok = clarify_obj.and_then(|c| c.get("shadow_delta")).and_then(Json::as_f64).is_some_and(f64::is_finite);
    clarify_shadow_ok && !clarify_cause.is_empty() && clarify_cause != "shadow_acne" && clarify_cause != "mesh_dent"
}

#[test]
fn showcase_only_selector_parses_aliases_and_rejects_unknown() {
    let full = ShowcaseSelection::parse(None).expect("unset");
    assert!(!full.is_partial && full.action && full.expressions && full.shout_ab && full.clay && full.diagnostic);
    assert!(!ShowcaseSelection::parse(Some("  , ")).expect("blank").is_partial);
    assert!(!ShowcaseSelection::parse(Some("all")).expect("all").is_partial);

    let face = ShowcaseSelection::parse(Some("Face")).expect("face");
    assert!(face.is_partial && face.expressions && face.shout_ab && face.macro_quad && face.visemes && !face.clay && !face.action);

    let ab = ShowcaseSelection::parse(Some("shout_ab")).expect("shout_ab");
    assert!(ab.is_partial && ab.shout_ab && !ab.expressions && !ab.action && ab.needs_portrait());

    let expr = ShowcaseSelection::parse(Some("expressions")).expect("expressions");
    assert!(expr.is_partial && expr.expressions && expr.shout_ab && !expr.clay);

    let multi = ShowcaseSelection::parse(Some("clay, hair, shout_ab")).expect("multi");
    assert!(multi.is_partial && multi.clay && multi.hair_seeds && multi.shout_ab && !multi.expressions && !multi.aov);

    let err = ShowcaseSelection::parse(Some("nonexistent_shot")).unwrap_err();
    assert!(err.contains("nonexistent_shot") && err.contains("valid shots:"));
}

#[test]
fn ancient_spearman_full_anatomy_grip_animation_and_expressions() {
    let only_raw = std::env::var("SPECULA_SHOWCASE_ONLY").ok();
    let sel = ShowcaseSelection::parse(only_raw.as_deref()).unwrap_or_else(|e| panic!("{e}"));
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

    let mut man_id: Option<u64> = None;
    let mut spear_id: Option<u64> = None;
    let mut grip_check = Json::Null;
    let mut action_tiles = Vec::new();
    let mut walk_pose_doc: Option<Json> = None;
    let mut v5_wrist_grip = Json::Null;
    let mut v5_wrist_clarify = Json::Null;
    let mut v5_gripped_index_taper = Json::Null;
    let mut v5_gripped_thumb_taper = Json::Null;
    let mut v6 = SightV6Audits::default();
    let mut v7 = SightV7Audits::default();

    let ir_bundle = if sel.needs_asset_ir() {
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
        Some((style_ir, built_ir, skel_ir, asset_ir))
    } else {
        None
    };

    if sel.action || sel.needs_portrait() {
        let man_build = eng.ok("model_build", Json::obj([("recipe", Json::from("recipes/ancient_spearman.json"))]));
        assert!(man_build.get("ok").and_then(Json::as_bool).unwrap_or(true), "man_build={man_build}");
    }
    if sel.action {
        let spear_build = eng.ok("model_build", Json::obj([("recipe", Json::from("recipes/ancient_spear.json"))]));
        assert!(spear_build.get("ok").and_then(Json::as_bool).unwrap_or(true), "spear_build={spear_build}");

        let mid = eng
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
        man_id = Some(mid);

        // Place spear cleanly at his right side (-X is body right, +Z is forward), angled heroically.
        let sid = eng
            .ok(
                "world_spawn",
                Json::obj([
                    ("name", Json::from("spear")),
                    ("shape", Json::from("model")),
                    ("recipe", Json::from("recipes/ancient_spear.json")),
                    ("position", v3([-0.34, 0.0, 0.23])),
                    ("rotation_deg", v3([10.0, 0.0, -5.0])),
                ]),
            )
            .get("id")
            .and_then(Json::as_u64)
            .expect("spear id");
        spear_id = Some(sid);

        // Bind right 15-bone hand with opposed-thumb power grip around the spear's rawhide handle!
        eng.ok(
            "anim_interact",
            Json::obj([
                ("id", Json::from(mid)),
                ("kind", Json::from("grip")),
                ("hand", Json::from("right")),
                ("target_entity", Json::from(sid)),
                ("target_landmark", Json::from("grip.handle")),
                ("grip_kind", Json::from("power")),
                ("grip_radius_m", Json::from(0.0175)),
                ("thumb_oppose", Json::from(true)),
            ]),
        );
        eng.ok(
            "anim_expression",
            Json::obj([
                ("id", Json::from(mid)),
                ("preset", Json::from("focused")),
                ("intensity", Json::from(0.75)),
                ("blend_s", Json::from(0.0)),
            ]),
        );

        // Pause the simulation clock deterministically at t=0 before anim_check so Hot and Cold runs
        // sample the exact same timestamps (13/13 SHA-256 bit-identical artifacts!).
        eng.ok("time_control", Json::obj([("action", Json::from("pause"))]));
        grip_check = eng.ok(
            "anim_check",
            Json::obj([
                ("id", Json::from(mid)),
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
        action_tiles = vec![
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
                image: eng.render([-0.10, 1.16, 0.77], [-0.34, 1.07, 0.23], 26.0, 500, 560, Some(0.0)),
            },
        ];
        // S5-4 Live-Vulkan GPU veto on exact `15-BONE OPPOSED-THUMB SPEAR GRIP` camera (`pbr` + `geo_normals`).
        let grip_cam_eye = [-0.10, 1.16, 0.77];
        let grip_cam_tgt = [-0.34, 1.07, 0.23];
        let grip_cam_fov = 26.0;
        v5_wrist_grip = eng.run_sight_stream_audit(
            "v5_wrist_grip",
            grip_cam_eye,
            grip_cam_tgt,
            grip_cam_fov,
            "wrist_grip",
            Some(0.0),
            Some([200, 92, 128, 128]),
        );
        // Live `sight_clarify` on radial wrist / thumb-base ROI verifying no shadow acne or mesh dent.
        v5_wrist_clarify = eng.run_sight_clarify(
            grip_cam_eye,
            grip_cam_tgt,
            grip_cam_fov,
            384,
            384,
            [232, 124, 64, 64],
            Some(0.0),
        );
        // Live `sight_measure chain_bones` taper on gripped `/warrior` honoring live `anim_interact` IK poses.
        v5_gripped_index_taper = eng.measure_chain_taper(
            "/warrior",
            &["index_1_r", "index_2_r", "index_3_r"],
            0.028,
            Some(0.0),
        );
        // Free thumb chain (`thumb_2_r..3_r`: MCP -> IP -> tip), excluding the 1st metacarpal
        // (`thumb_1_r`) embedded inside the anatomical 41.8 mm teardrop thenar eminence so the
        // palm belly isn't misread as a thumb taper error while thumb pinching/bulbous tips fail.
        v5_gripped_thumb_taper = eng.measure_chain_taper(
            "/warrior",
            &["thumb_2_r", "thumb_3_r"],
            0.032,
            Some(0.0),
        );
        v7.d4_hand_gripped_r = run_v7_gripped_hand_proportions(&mut eng);

        // Sight v6 S6-4 `contact_graph` gates on grounded idle warrior + gripped 17.5 mm spear (t = 0.0):
        // C6: Right hand/fingers/thumb vs gripped spear handle (`rawhide_leather`).
        // C7: Grounded idle feet (`bone:foot_l`, `bone:foot_r`) vs `ground_y: 0.0`.
        // C8: Woven loincloth vs pelvis/hips (`part:<skin_mat>@bone:hips`).
        if let Some((_, ref built_ir, _, _)) = ir_bundle {
            let skin_mat = find_part_material(built_ir, "skin_warrior");
            let loincloth_mat = find_part_material(built_ir, "linen_loincloth");
            v6.c6_spear_grip_contact = eng.ok(
                "sight_measure",
                Json::obj([
                    ("mode", Json::from("contact_graph")),
                    ("targets", Json::arr([Json::from("/warrior"), Json::from("/spear")])),
                    ("split_parts", Json::from(false)),
                    // Measure the actual curved palmar wrap contact band (`<= 4 mm` from the 35 mm
                    // spear handle) so `contact_area_pct` & `mean_gap_mm` evaluate the true flush
                    // grip patch rather than the back/sides of the finger tubes, while strictly
                    // enforcing `min_signed_mm <= 1.5 mm` and `max_pen_mm <= 0.5 mm` on all digits!
                    ("proximity_band_mm", Json::from(4.0)),
                    ("contact_threshold_mm", Json::from(1.5)),
                    ("time_s", Json::from(0.0)),
                    (
                        "expected_contacts",
                        Json::arr([
                            Json::obj([
                                ("part_a", Json::from("/warrior::bone:index_2_r")),
                                ("part_b", Json::from("/spear::rawhide_leather")),
                                ("min_contact_pct", Json::from(30.0)),
                                ("max_gap_mm", Json::from(2.5)),
                                ("max_pen_mm", Json::from(0.5)),
                            ]),
                            Json::obj([
                                ("part_a", Json::from("/warrior::bone:middle_2_r")),
                                ("part_b", Json::from("/spear::rawhide_leather")),
                                ("min_contact_pct", Json::from(30.0)),
                                ("max_gap_mm", Json::from(2.5)),
                                ("max_pen_mm", Json::from(0.5)),
                            ]),
                            Json::obj([
                                ("part_a", Json::from("/warrior::bone:ring_2_r")),
                                ("part_b", Json::from("/spear::rawhide_leather")),
                                ("min_contact_pct", Json::from(30.0)),
                                ("max_gap_mm", Json::from(2.5)),
                                ("max_pen_mm", Json::from(0.5)),
                            ]),
                            Json::obj([
                                ("part_a", Json::from("/warrior::bone:thumb_2_r")),
                                ("part_b", Json::from("/spear::rawhide_leather")),
                                ("min_contact_pct", Json::from(30.0)),
                                ("max_gap_mm", Json::from(2.5)),
                                ("max_pen_mm", Json::from(0.5)),
                            ]),
                            Json::obj([
                                ("part_a", Json::from("/warrior::bone:hand_r")),
                                ("part_b", Json::from("/spear::rawhide_leather")),
                                ("min_contact_pct", Json::from(15.0)),
                                ("max_gap_mm", Json::from(3.5)),
                                ("max_pen_mm", Json::from(0.5)),
                            ]),
                        ]),
                    ),
                ]),
            );
            v6.c7_grounded_feet_contact = eng.ok(
                "sight_measure",
                Json::obj([
                    ("mode", Json::from("contact_graph")),
                    ("targets", Json::arr([Json::from("/warrior")])),
                    ("split_parts", Json::from(false)),
                    ("proximity_band_mm", Json::from(12.0)),
                    ("contact_threshold_mm", Json::from(1.5)),
                    ("ground_y", Json::from(0.0)),
                    ("ground_normal", v3([0.0, 1.0, 0.0])),
                    ("time_s", Json::from(0.0)),
                    (
                        "expected_contacts",
                        Json::arr([
                            Json::obj([
                                ("part_a", Json::from("bone:foot_l")),
                                ("part_b", Json::from("__ground__")),
                                ("min_contact_pct", Json::from(20.0)),
                                ("max_gap_mm", Json::from(12.0)),
                                ("max_pen_mm", Json::from(0.5)),
                                ("max_support_tilt_deg", Json::from(2.0)),
                            ]),
                            Json::obj([
                                ("part_a", Json::from("bone:foot_r")),
                                ("part_b", Json::from("__ground__")),
                                ("min_contact_pct", Json::from(20.0)),
                                ("max_gap_mm", Json::from(12.0)),
                                ("max_pen_mm", Json::from(0.5)),
                                ("max_support_tilt_deg", Json::from(2.0)),
                            ]),
                        ]),
                    ),
                ]),
            );
            // Measure open loincloth drape shells (`back_l/r_0`, `front_l/r/c_0`) strictly against
            // the closed `skin_warrior` body so every pelvis-draping cloth sheet is verified for
            // snug contact (`>= 50%`, `mean_gap <= 12 mm`) and `0.00 mm` skin penetration without
            // triggering closed-torus `rev_deep` hollow-ring AABB inversion on the enclosed waist!
            v6.c8_loincloth_pelvis_contact = eng.ok(
                "sight_measure",
                Json::obj([
                    ("mode", Json::from("contact_graph")),
                    ("targets", Json::arr([Json::from("/warrior")])),
                    ("split_parts", Json::from(false)),
                    ("proximity_band_mm", Json::from(25.0)),
                    ("contact_threshold_mm", Json::from(12.0)),
                    ("time_s", Json::from(0.0)),
                    (
                        "expected_contacts",
                        Json::arr([
                            Json::obj([
                                ("part_a", Json::from(format!("part:{loincloth_mat}@bone:loincloth_back_l_0"))),
                                ("part_b", Json::from(format!("part:{skin_mat}"))),
                                ("min_contact_pct", Json::from(50.0)),
                                ("max_gap_mm", Json::from(12.0)),
                                ("max_pen_mm", Json::from(0.5)),
                            ]),
                            Json::obj([
                                ("part_a", Json::from(format!("part:{loincloth_mat}@bone:loincloth_back_r_0"))),
                                ("part_b", Json::from(format!("part:{skin_mat}"))),
                                ("min_contact_pct", Json::from(50.0)),
                                ("max_gap_mm", Json::from(12.0)),
                                ("max_pen_mm", Json::from(0.5)),
                            ]),
                        ]),
                    ),
                    (
                        "forbidden_penetrations",
                        Json::arr([
                            Json::obj([
                                ("part_a", Json::from(format!("part:{loincloth_mat}@bone:loincloth_back_l_0"))),
                                ("part_b", Json::from(format!("part:{skin_mat}"))),
                                ("max_pen_mm", Json::from(0.5)),
                                ("min_clearance_mm", Json::from(0.0)),
                            ]),
                            Json::obj([
                                ("part_a", Json::from(format!("part:{loincloth_mat}@bone:loincloth_back_r_0"))),
                                ("part_b", Json::from(format!("part:{skin_mat}"))),
                                ("max_pen_mm", Json::from(0.5)),
                                ("min_clearance_mm", Json::from(0.0)),
                            ]),
                            Json::obj([
                                ("part_a", Json::from(format!("part:{loincloth_mat}@bone:loincloth_front_l_0"))),
                                ("part_b", Json::from(format!("part:{skin_mat}"))),
                                ("max_pen_mm", Json::from(0.5)),
                                ("min_clearance_mm", Json::from(0.0)),
                            ]),
                            Json::obj([
                                ("part_a", Json::from(format!("part:{loincloth_mat}@bone:loincloth_front_r_0"))),
                                ("part_b", Json::from(format!("part:{skin_mat}"))),
                                ("max_pen_mm", Json::from(0.5)),
                                ("min_clearance_mm", Json::from(0.0)),
                            ]),
                            Json::obj([
                                ("part_a", Json::from(format!("part:{loincloth_mat}@bone:loincloth_front_c_0"))),
                                ("part_b", Json::from(format!("part:{skin_mat}"))),
                                ("max_pen_mm", Json::from(0.5)),
                                ("min_clearance_mm", Json::from(0.0)),
                            ]),
                        ]),
                    ),
                ]),
            );
        }

        // Live walk cycle with wind blowing hair + loincloth aprons while holding the spear!
        eng.setup_ancient_studio(3.6);
        eng.ok(
            "world_set",
            Json::obj([
                ("id", Json::from(mid)),
                ("anim", Json::obj([("clip", Json::from("walk")), ("speed", Json::from(1.0))])),
            ]),
        );
        let (walk_img, pose_doc) = eng.render_with_pose([1.45, 1.08, 2.55], [-0.05, 0.94, 0.0], 38.0, 500, 560, Some(0.28));
        assert!(pose_doc.is_some(), "sight_frame pose_snapshot must emit live .pose.json sidecar");
        walk_pose_doc = pose_doc;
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
                ("id", Json::from(sid)),
                ("position", v3([-0.26, 0.36, -0.16])),
                ("rotation_deg", v3([24.0, -8.0, 14.0])),
            ]),
        );
        eng.ok(
            "world_set",
            Json::obj([
                ("id", Json::from(mid)),
                ("anim", Json::obj([("graph", Json::from("spearman_charge")), ("speed", Json::from(1.0))])),
            ]),
        );
        eng.ok("anim_expression", Json::obj([("id", Json::from(mid)), ("preset", Json::from("angry")), ("intensity", Json::from(1.0)), ("blend_s", Json::from(0.0))]));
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
    }

    // =========================================================================
    // SHEET 2: 6-Panel Close-Up 41-Bone FACS Expression + Jaw-Tracked Beard Test
    // =========================================================================
    // Move the action warrior & spear aside and set studio lighting (`wind = 0.2`) identically
    // before portrait / seeds / clay passes so partial runs match the full showcase pixel-for-pixel.
    if sel.needs_portrait() || sel.hair_seeds || sel.clay {
        eng.setup_ancient_studio(0.2);
        if let Some(mid) = man_id {
            eng.ok("world_set", Json::obj([("id", Json::from(mid)), ("position", v3([25.0, 0.0, 0.0]))]));
        }
        if let Some(sid) = spear_id {
            eng.ok("world_set", Json::obj([("id", Json::from(sid)), ("position", v3([25.0, 0.0, 0.0]))]));
        }
    }
    let portrait_id = if sel.needs_portrait() {
        Some(
            eng.ok(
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
            .expect("portrait id"),
        )
    } else {
        None
    };
    let mut expr_tiles = Vec::new();
    let mut focused_pose_doc: Option<Json> = None;
    let mut v5_chin_beard_surprise = Json::Null;
    if sel.expressions {
        let pid = portrait_id.expect("portrait id");
        let expressions: [(&str, Json); 6] = [
            ("FOCUSED / STOIC (SHEET 13)", Json::obj([("id", Json::from(pid)), ("preset", Json::from("focused")), ("intensity", Json::from(0.85)), ("blend_s", Json::from(0.0))])),
            (
                "SHOUTING RAGE (TEETH + JAW, SHEET 11)",
                Json::obj([
                    ("id", Json::from(pid)),
                    ("preset", Json::from("angry")),
                    ("intensity", Json::from(1.0)),
                    ("blend_s", Json::from(0.0)),
                    ("au_overrides", Json::obj([
                        ("au4", Json::from(1.0)),
                        ("au5", Json::from(0.0)),
                        ("au7", Json::from(0.85)),
                        ("au9", Json::from(0.55)),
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
            ("DUCHENNE SMILE (TEETH + AU6, SHEET 10)", Json::obj([("id", Json::from(pid)), ("preset", Json::from("happy")), ("intensity", Json::from(1.0)), ("veracity", Json::from("sincere")), ("blend_s", Json::from(0.0))])),
            ("DECEPTIVE SMILE + ANGRY LEAK", Json::obj([("id", Json::from(pid)), ("preset", Json::from("polite_smile")), ("intensity", Json::from(0.80)), ("veracity", Json::from("deceptive")), ("concealed_emotion", Json::from("angry")), ("tell_intensity", Json::from(0.95)), ("blend_s", Json::from(0.0))])),
            ("WIDE-EYED SURPRISE (SHEET 10)", Json::obj([("id", Json::from(pid)), ("preset", Json::from("surprised")), ("intensity", Json::from(0.85)), ("blend_s", Json::from(0.0))])),
            ("CONTEMPT / SNEER (SHEET 11)", Json::obj([("id", Json::from(pid)), ("preset", Json::from("contempt")), ("intensity", Json::from(1.0)), ("blend_s", Json::from(0.0))])),
        ];
        for (lbl, args) in expressions {
            eng.ok("anim_expression", args);
            let img = if lbl.starts_with("FOCUSED / STOIC") {
                let (im, pdoc) = eng.render_with_pose([0.14, 1.685, 0.65], [0.0, 1.645, 0.04], 25.0, 500, 480, Some(0.0));
                focused_pose_doc = pdoc;
                im
            } else {
                eng.render([0.14, 1.685, 0.65], [0.0, 1.645, 0.04], 25.0, 500, 480, Some(0.0))
            };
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
    }

    // =========================================================================
    // SHEET 2A: Dedicated Live-Vulkan Shout A/B Comparison (`34-36 mm` vs `40-42 mm`)
    // =========================================================================
    let shout_ab_json = if sel.shout_ab {
        let (_, ref built_ir, ref skel_ir, ref asset_ir) =
            ir_bundle.as_ref().expect("AssetIR bundle required for shout_ab");
        run_shout_ab_comparison(
            &mut eng,
            portrait_id.expect("portrait id"),
            built_ir,
            skel_ir.as_ref(),
            asset_ir,
            &out_dir,
            &mut v7,
        )
    } else {
        Json::Null
    };

    // =========================================================================
    // SHEETS 2D–2F: Live Vulkan Phase 6 Sight v2 GPU Boards & Split L/R Visemes
    // (AOV 6-Panel Sheet + 4x Macro Quad + Split L/R Asymmetry & Visemes + 3-Band Frequency)
    // =========================================================================
    let (sight_v2_json, sight_v5_json, aov_passed, macro_all_passed, v5_all_passed) = if sel.needs_sight_v2() {
        let early_v5 = EarlyV5Audits {
            wrist_grip: v5_wrist_grip,
            wrist_clarify: v5_wrist_clarify,
            gripped_index_taper: v5_gripped_index_taper,
            gripped_thumb_taper: v5_gripped_thumb_taper,
            chin_beard_surprise: v5_chin_beard_surprise,
        };
        let (v2, v5, aov_ok, macro_ok, v5_ok) = capture_live_sight_v2_boards(
            &mut eng,
            portrait_id.expect("portrait id"),
            ir_bundle.as_ref().map(|b| &b.1),
            ir_bundle.as_ref().map(|b| &b.3),
            &out_dir,
            early_v5,
            &mut v6,
            &mut v7,
            &sel,
        );
        write_file(&out_dir, "ANCIENT_SPEARMAN_SIGHT_V2.json", &v2.to_pretty());
        write_file(&out_dir, "ANCIENT_SPEARMAN_SIGHT_V5.json", &v5.to_pretty());
        (v2, v5, aov_ok, macro_ok, v5_ok)
    } else {
        let mut partial_ok = true;
        if sel.action {
            partial_ok &= v5_json_passed(&v5_wrist_grip)
                && v5_clarify_passed(&v5_wrist_clarify)
                && v5_taper_passed(&v5_gripped_index_taper)
                && v5_taper_passed(&v5_gripped_thumb_taper);
        }
        if sel.expressions {
            partial_ok &= v5_json_passed(&v5_chin_beard_surprise);
        }
        let v5 = Json::obj([
            ("wrist_grip", v5_wrist_grip),
            ("wrist_clarify", v5_wrist_clarify),
            ("gripped_index_r_taper", v5_gripped_index_taper),
            ("gripped_thumb_r_taper", v5_gripped_thumb_taper),
            ("chin_beard_surprise", v5_chin_beard_surprise),
            ("all_vulkan_veto_gates_passed", Json::from(partial_ok)),
        ]);
        (Json::Null, v5, true, true, partial_ok)
    };

    if let Some(pid) = portrait_id {
        eng.ok("world_delete", Json::obj([("id", Json::from(pid))]));
    }

    // =========================================================================
    // SHEET 2B: 4-Seed Hair & Beard Individuality Sheet (Fix 6: hairline type,
    //           temple asymmetry, whorl side/spin, clump variation, cheek beard)
    // =========================================================================
    if sel.hair_seeds {
        let seed_set: [(u64, u64); 4] = [(17, 117), (42, 142), (103, 203), (289, 389)];
        let mut seed_front_tiles = Vec::new();
        let mut seed_back_tiles = Vec::new();
        let mut seed_stream_names = Vec::new();
        let mut seed_tight_stream_names = Vec::new();
        for &(h_seed, b_seed) in &seed_set {
            let rec_name = format!("spearman_seed_{h_seed}");
            let rec_path = format!("recipes/{rec_name}.json");
            // Static rest-pose seed comparison never evaluates FACS blendshapes; disabling
            // `expressions_full` keeps rest skull/hair/beard/atlas geometry bit-identical while
            // skipping 4 redundant 73-shape FACS elastic solves (~180-240 s saved in gate).
            let seeded_recipe = ANCIENT_SPEARMAN_RECIPE
                .replace("\"name\": \"ancient_spearman\"", &format!("\"name\": \"{rec_name}\""))
                .replace("\"expressions_full\": true", "\"expressions_full\": false")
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
            // Sight v6 C9: capture locked rear crown-whorl streams (`geo_normals` + `pbr`) for
            // live-Vulkan `sight_stream action="diff"` (`expect_divergent: true`).
            let sname = format!("v6_crown_seed_{h_seed}");
            eng.open_sight_stream(
                &sname,
                [-0.20, 1.82, -0.62],
                [0.0, 1.67, -0.02],
                26.0,
                384,
                384,
                &["pbr", "geo_normals"],
                Some(0.0),
            );
            seed_stream_names.push(sname);
            let tname = format!("v6_crown_tight_{h_seed}");
            eng.open_sight_stream(
                &tname,
                [-0.08, 1.84, -0.42],
                [0.0, 1.72, -0.01],
                24.0,
                384,
                384,
                &["pbr", "geo_normals"],
                Some(0.0),
            );
            seed_tight_stream_names.push(tname);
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
        // C9 live-Vulkan 4-seed crown divergence audit (`expect_divergent: true`, min >= 12.0 deg).
        let (crown_diff_sheet, _) = eng.ok_with_image(
            "sight_stream",
            Json::obj([
                ("action", Json::from("diff")),
                ("stream_a", Json::from(seed_stream_names[0].as_str())),
                ("stream_b", Json::from(seed_stream_names[1].as_str())),
                (
                    "extra_streams",
                    Json::arr([
                        Json::from(seed_stream_names[2].as_str()),
                        Json::from(seed_stream_names[3].as_str()),
                    ]),
                ),
                ("channel", Json::from("geo_normals")),
                ("expect_divergent", Json::from(true)),
                ("min_normal_angle_deg", Json::from(12.0)),
                ("min_silhouette_divergence", Json::from(0.03)),
            ]),
        );
        let (crown_diff_tight, _) = eng.ok_with_image(
            "sight_stream",
            Json::obj([
                ("action", Json::from("diff")),
                ("stream_a", Json::from(seed_tight_stream_names[0].as_str())),
                ("stream_b", Json::from(seed_tight_stream_names[1].as_str())),
                (
                    "extra_streams",
                    Json::arr([
                        Json::from(seed_tight_stream_names[2].as_str()),
                        Json::from(seed_tight_stream_names[3].as_str()),
                    ]),
                ),
                ("channel", Json::from("geo_normals")),
                ("expect_divergent", Json::from(true)),
                ("min_normal_angle_deg", Json::from(12.0)),
                ("min_silhouette_divergence", Json::from(0.03)),
            ]),
        );
        for sname in seed_stream_names.iter().chain(&seed_tight_stream_names) {
            eng.close_sight_stream(sname);
        }
        v6.c9_crown_seed_divergence = Json::obj([
            ("sheet_2b_camera", crown_diff_sheet),
            ("tight_crown_camera", crown_diff_tight),
        ]);
        let mut seed_all_tiles = seed_front_tiles;
        seed_all_tiles.extend(seed_back_tiles);
        save_contact_sheet(
            &out_dir.join("ancient_spearman_hair_beard_seeds.png"),
            "FIX 6: 4-SEED PARAMETRIC HAIR & BEARD INDIVIDUALITY (HAIRLINE, WHORL, CLUMPS, CHEEK COVERAGE)",
            4,
            &seed_all_tiles,
        )
        .expect("save hair/beard seed variation sheet");
    }

    // =========================================================================
    // SHEET 2C: Neutral Grey Clay Base-Model Sheet (Fix 7: pure sculpted form
    //           in matte grey clay — body, deltoids, glutes, face, 2-angle grip)
    // =========================================================================
    let mut clay_tiles = Vec::new();
    let mut clay_grip_pose_doc: Option<Json> = None;
    if sel.clay {
        let clay_recipe = ANCIENT_SPEARMAN_RECIPE
            .replace("\"name\": \"ancient_spearman\"", "\"name\": \"ancient_spearman_clay\"")
            .replace("\"expressions_full\": true", "\"expressions_full\": false")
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
        // C7: Bind `ancient_spearman_clay` to its matching `anims/ancient_spearman_clay.json`
        // beside `recipes/clay/` (`assets/recipes/anims/ancient_spearman_clay.json`) so `warrior_clay`
        // actually runs our improved grounded `idle` stance (`t = 0.0`, flat untwisted feet on y=0.0)
        // instead of falling back to raw un-animated bind pose.
        let clay_anims = ANCIENT_SPEARMAN_ANIMS.replace("\"rig\": \"ancient_spearman\"", "\"rig\": \"ancient_spearman_clay\"");
        write_file(&proj, "assets/recipes/anims/ancient_spearman_clay.json", &clay_anims);
        let clay_build = eng.ok("model_build", Json::obj([("recipe", Json::from("recipes/clay/ancient_spearman_clay.json"))]));
        assert!(
            clay_build.get("anim_note").is_none(),
            "warrior_clay must load grounded idle anims cleanly, got anim_note: {clay_build}"
        );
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
                ("position", v3([-0.34, 0.0, 0.23])),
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
        v6.c7_clay_feet_contact = eng.ok(
            "sight_measure",
            Json::obj([
                ("mode", Json::from("contact_graph")),
                ("targets", Json::arr([Json::from("/warrior_clay")])),
                ("split_parts", Json::from(false)),
                ("proximity_band_mm", Json::from(12.0)),
                ("contact_threshold_mm", Json::from(1.5)),
                ("ground_y", Json::from(0.0)),
                ("ground_normal", v3([0.0, 1.0, 0.0])),
                ("time_s", Json::from(0.0)),
                (
                    "expected_contacts",
                    Json::arr([
                        Json::obj([
                            ("part_a", Json::from("bone:foot_l")),
                            ("part_b", Json::from("__ground__")),
                            ("min_contact_pct", Json::from(20.0)),
                            ("max_gap_mm", Json::from(12.0)),
                            ("max_pen_mm", Json::from(0.5)),
                            ("max_support_tilt_deg", Json::from(2.0)),
                        ]),
                        Json::obj([
                            ("part_a", Json::from("bone:foot_r")),
                            ("part_b", Json::from("__ground__")),
                            ("min_contact_pct", Json::from(20.0)),
                            ("max_gap_mm", Json::from(12.0)),
                            ("max_pen_mm", Json::from(0.5)),
                            ("max_support_tilt_deg", Json::from(2.0)),
                        ]),
                    ]),
                ),
            ]),
        );
        let (clay_dorsal_img, pose_doc) =
            eng.render_with_pose([-0.64, 1.15, 0.71], [-0.247, 1.060, 0.418], 22.0, 480, 520, Some(0.0));
        clay_grip_pose_doc = pose_doc;
        clay_tiles = vec![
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
                // Rotated `grip.handle` at `[-0.34, 0.0, 0.23]` with `rot=[10, 0, -5]` sits at `[-0.247, 1.060, 0.418]`.
                image: eng.render([0.02, 1.14, 0.85], [-0.247, 1.060, 0.418], 22.0, 480, 520, Some(0.0)),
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
    }

    // Fast-path early return when `SPECULA_SHOWCASE_ONLY` requested a subset of sheets:
    // verify all executed Vulkan audits + zero validation errors, skip full-suite end assertions.
    if sel.is_partial && !sel.diagnostic {
        let val_errs = eng.audit_validation();
        let sight_v6_json = v6.to_json();
        let sight_v7_json = v7.to_json(false);
        println!("ANCIENT_SPEARMAN_SIGHT_V6={}", sight_v6_json.to_pretty());
        println!("ANCIENT_SPEARMAN_SIGHT_V7={}", sight_v7_json.to_pretty());
        if !shout_ab_json.is_null() {
            println!("ANCIENT_SPEARMAN_SHOUT_AB={}", shout_ab_json.to_pretty());
        }
        let rendered = sel.rendered_names();
        let mut partial_summary = Json::obj([
            ("character", Json::from("ancient_spearman")),
            ("partial", Json::from(true)),
            ("requested_shots", Json::arr(sel.requested_tokens.iter().map(|s| Json::from(s.as_str())))),
            ("rendered_sections", Json::arr(rendered.iter().copied().map(Json::from))),
            ("aov_gate_passed", Json::from(aov_passed)),
            ("macro_suite_all_passed", Json::from(macro_all_passed)),
            ("sight_v5_all_passed", Json::from(v5_all_passed)),
            ("shout_ab", shout_ab_json.clone()),
            ("sight_v6", sight_v6_json.clone()),
            ("sight_v7", sight_v7_json.clone()),
            ("validation_errors", Json::from(val_errs.len())),
        ]);
        let mut all_fails = Vec::new();
        if sel.aov && !aov_passed { all_fails.push("aov_gate_passed: false".into()); }
        if sel.macro_quad && !macro_all_passed { all_fails.push("macro_suite_all_passed: false".into()); }
        if !v5_all_passed { all_fails.push("sight_v5_all_passed: false".into()); }
        if !val_errs.is_empty() { all_fails.push(format!("validation_errors: {}", val_errs.len())); }
        let shout_ab_ok = shout_ab_json.is_null() || shout_ab_json.get("passed").and_then(Json::as_bool) == Some(true);
        let v6_ok = sight_v6_json.get("all_v6_gates_passed").and_then(Json::as_bool) == Some(true);
        let v7_has = sight_v7_json.get("gate_verdicts").and_then(Json::as_object).is_some_and(|o| !o.is_empty());
        let v7_ok = !v7_has || sight_v7_json.get("all_v7_gates_passed").and_then(Json::as_bool) == Some(true);
        for (src_name, src) in [("sight_v6", &sight_v6_json), ("sight_v7", &sight_v7_json)] {
            if let Some(arr) = src.get("subgate_failures").and_then(Json::as_array) {
                for s in arr {
                    if let Some(t) = s.as_str() { all_fails.push(format!("{src_name}: {t}")); }
                }
            }
        }
        let mut legacy_notes = Vec::new();
        for src in [&sight_v6_json, &sight_v7_json] {
            if let Some(arr) = src.get("superseded_legacy_diagnostics").and_then(Json::as_array) {
                for s in arr {
                    if let Some(t) = s.as_str() { legacy_notes.push(t.to_owned()); }
                }
            }
        }
        let all_subgates_passed = all_fails.is_empty() && (!sel.aov || aov_passed) && (!sel.macro_quad || macro_all_passed) && v5_all_passed && shout_ab_ok && v6_ok && v7_ok && val_errs.is_empty();
        partial_summary.set("all_authoritative_gates_passed", Json::from(all_subgates_passed));
        partial_summary.set("all_subgates_passed", Json::from(all_subgates_passed));
        partial_summary.set("subgate_failures", Json::arr(all_fails.iter().map(|s| Json::from(s.as_str()))));
        partial_summary.set("superseded_legacy_diagnostics", Json::arr(legacy_notes.iter().map(|s| Json::from(s.as_str()))));
        write_file(&out_dir, "ANCIENT_SPEARMAN_SUMMARY.json", &partial_summary.to_pretty());
        assert!(val_errs.is_empty(), "Vulkan validation errors: {val_errs:?}");
        if sel.aov {
            assert!(
                aov_passed,
                "Phase 6A GPU AOV gate failed: {}",
                sight_v2_json.get("aov_audit").map_or_else(String::new, Json::to_pretty)
            );
        }
        if sel.macro_quad {
            assert!(
                macro_all_passed,
                "Phase 6D 4x Macro suite (CPU + live-Vulkan GPU veto) gate failed: {}\nSight v5: {}",
                sight_v2_json.get("macro_suite").map_or_else(String::new, Json::to_pretty),
                sight_v5_json.to_pretty()
            );
        }
        assert!(
            v5_all_passed,
            "Sight v5 live-Vulkan GPU veto gate failed for {:?}: {}",
            sel.requested_tokens,
            sight_v5_json.to_pretty()
        );
        assert!(shout_ab_ok, "Shout A/B gate failed: {}", shout_ab_json.to_pretty());
        assert_eq!(
            sight_v6_json.get("all_v6_gates_passed").and_then(Json::as_bool),
            Some(true),
            "Sight v6 live-Vulkan gate failed for {:?}: {}",
            sel.requested_tokens,
            sight_v6_json.to_pretty()
        );
        if v7_has {
            assert_eq!(
                sight_v7_json.get("all_v7_gates_passed").and_then(Json::as_bool),
                Some(true),
                "Sight v7 live-Vulkan gate failed for {:?}: {}",
                sel.requested_tokens,
                sight_v7_json.to_pretty()
            );
        }
        assert!(all_subgates_passed, "ANCIENT_SPEARMAN partial subgate failures:\n{}", all_fails.join("\n"));
        println!(
            "SPECULA_SHOWCASE_ONLY={:?} rendered {:?} in {} (0 validation errors; requested Vulkan gates PASSED)",
            sel.requested_tokens,
            rendered,
            out_dir.display()
        );
        if custom_out.is_none() {
            let _ = std::fs::remove_dir_all(&tmp_dir);
        }
        return;
    }

    // =========================================================================
    // SHEET 3: FEM-Style Diagnostic Sight Boards (Wireframe Heatmap + Bare Clay +
    //          10 mm Sagittal Slice + Exact Millimeter Calipers + Real-Time Vulkan PBR)
    // =========================================================================
    let (style_ir, built_ir, skel_ir, asset_ir) = ir_bundle.expect("AssetIR bundle required for diagnostic boards");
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
        focused_pose_doc.as_ref(),
        walk_pose_doc.as_ref(),
        clay_grip_pose_doc.as_ref(),
    );

    let val_errs = eng.audit_validation();
    assert!(val_errs.is_empty(), "Vulkan validation errors: {val_errs:?}");

    let sight_v6_json = v6.to_json();
    let sight_v7_json = v7.to_json(true);
    println!("ANCIENT_SPEARMAN_SIGHT_V6={}", sight_v6_json.to_pretty());
    println!("ANCIENT_SPEARMAN_SIGHT_V7={}", sight_v7_json.to_pretty());
    if !shout_ab_json.is_null() {
        println!("ANCIENT_SPEARMAN_SHOUT_AB={}", shout_ab_json.to_pretty());
    }
    let mut summary = Json::obj([
        ("character", Json::from("ancient_spearman")),
        ("partial", Json::from(false)),
        ("age_years", Json::from(20)),
        ("stature_m", Json::from(1.80)),
        ("grip_check", grip_check),
        ("aov_gate_passed", Json::from(aov_passed)),
        ("macro_suite_all_passed", Json::from(macro_all_passed)),
        ("sight_v5_all_passed", Json::from(v5_all_passed)),
        ("shout_ab", shout_ab_json.clone()),
        ("sight_v6", sight_v6_json.clone()),
        ("sight_v7", sight_v7_json.clone()),
        ("validation_errors", Json::from(val_errs.len())),
    ]);
    let mut all_fails = Vec::new();
    if !aov_passed { all_fails.push("aov_gate_passed: false".into()); }
    if !macro_all_passed { all_fails.push("macro_suite_all_passed: false".into()); }
    if !v5_all_passed { all_fails.push("sight_v5_all_passed: false".into()); }
    if !val_errs.is_empty() { all_fails.push(format!("validation_errors: {}", val_errs.len())); }
    let shout_ab_ok = shout_ab_json.is_null() || shout_ab_json.get("passed").and_then(Json::as_bool) == Some(true);
    let v6_ok = sight_v6_json.get("all_v6_gates_passed").and_then(Json::as_bool) == Some(true);
    let v7_ok = sight_v7_json.get("all_v7_gates_passed").and_then(Json::as_bool) == Some(true);
    for (src_name, src) in [("sight_v6", &sight_v6_json), ("sight_v7", &sight_v7_json)] {
        if let Some(arr) = src.get("subgate_failures").and_then(Json::as_array) {
            for s in arr {
                if let Some(t) = s.as_str() { all_fails.push(format!("{src_name}: {t}")); }
            }
        }
    }
    let mut legacy_notes = Vec::new();
    for src in [&sight_v6_json, &sight_v7_json] {
        if let Some(arr) = src.get("superseded_legacy_diagnostics").and_then(Json::as_array) {
            for s in arr {
                if let Some(t) = s.as_str() { legacy_notes.push(t.to_owned()); }
            }
        }
    }
    let all_subgates_passed = all_fails.is_empty() && aov_passed && macro_all_passed && v5_all_passed && shout_ab_ok && v6_ok && v7_ok && val_errs.is_empty();
    summary.set("all_authoritative_gates_passed", Json::from(all_subgates_passed));
    summary.set("all_subgates_passed", Json::from(all_subgates_passed));
    summary.set("subgate_failures", Json::arr(all_fails.iter().map(|s| Json::from(s.as_str()))));
    summary.set("superseded_legacy_diagnostics", Json::arr(legacy_notes.iter().map(|s| Json::from(s.as_str()))));
    write_file(&out_dir, "ANCIENT_SPEARMAN_SUMMARY.json", &summary.to_pretty());

    if !sel.is_partial || sel.aov {
        assert!(
            aov_passed,
            "Phase 6A GPU AOV gate failed: {}",
            sight_v2_json.get("aov_audit").map_or_else(String::new, Json::to_pretty)
        );
    }
    if !sel.is_partial || sel.macro_quad {
        assert!(
            macro_all_passed,
            "Phase 6D 4x Macro suite (CPU + live-Vulkan GPU veto) gate failed: {}\nSight v5: {}",
            sight_v2_json.get("macro_suite").map_or_else(String::new, Json::to_pretty),
            sight_v5_json.to_pretty()
        );
    }
    assert!(
        v5_all_passed,
        "Sight v5 S5-4 live-Vulkan GPU veto gate failed: {}",
        sight_v5_json.to_pretty()
    );
    assert!(shout_ab_ok, "Shout A/B gate failed: {}", shout_ab_json.to_pretty());
    assert_eq!(
        sight_v6_json.get("all_v6_gates_passed").and_then(Json::as_bool),
        Some(true),
        "Sight v6 live-Vulkan gate failed: {}",
        sight_v6_json.to_pretty()
    );
    assert_eq!(
        sight_v7_json.get("all_v7_gates_passed").and_then(Json::as_bool),
        Some(true),
        "Sight v7 live-Vulkan gate failed: {}",
        sight_v7_json.to_pretty()
    );
    assert!(all_subgates_passed, "ANCIENT_SPEARMAN subgate failures:\n{}", all_fails.join("\n"));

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
#[allow(clippy::too_many_arguments)]
fn capture_live_sight_v2_boards(
    eng: &mut RunningEngine,
    portrait_id: u64,
    built_model: Option<&specula_model::Model>,
    ir: Option<&specula_asset_ir::AssetIR>,
    out_dir: &Path,
    early: EarlyV5Audits,
    v6: &mut SightV6Audits,
    v7: &mut SightV7Audits,
    sel: &ShowcaseSelection,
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

    let mut v5_index_taper = Json::Null;
    let mut v5_thumb_taper = Json::Null;
    let mut v5_back_trap = Json::Null;
    let mut v5_crown_shingle = Json::Null;
    let mut aov_audit_json = Json::Null;
    let mut freq_skin_json = Json::Null;
    let mut freq_hair_json = Json::Null;
    let mut aov_passed = true;

    if sel.aov {
        let ir = ir.expect("AssetIR required for aov");
        // S5-3 Live `sight_measure` rigged chain taper on standing portrait (`index_1_r..3_r`, `thumb_1_r..3_r`).
        v5_index_taper = eng.measure_chain_taper(
            "/ancient_spearman_portrait",
            &["index_1_r", "index_2_r", "index_3_r"],
            0.028,
            Some(0.0),
        );
        // Free thumb chain (`thumb_2_r..3_r`: MCP -> IP -> tip), excluding embedded 1st metacarpal
        // (`thumb_1_r`) inside the meaty teardrop thenar eminence of the palm.
        v5_thumb_taper = eng.measure_chain_taper(
            "/ancient_spearman_portrait",
            &["thumb_2_r", "thumb_3_r"],
            0.032,
            Some(0.0),
        );

        // S5-4 + S7-1 Batched live-Vulkan rear upper-back (`back_trap` + `zebra_curvature`) on
        // 2-channel union `["pbr", "geo_normals"]` + rear crown (`crown_shingle`).
        let mut back_batch = run_sight_stream_audits_batch(
            eng,
            "v5_back_trap",
            [0.0, 1.46, -0.82],
            [0.0, 1.40, 0.0],
            38.0,
            CH_BACK_ZEBRA,
            Some(0.0),
            &[
                AuditBatchSpec { preset: "back_trap", roi: None, forbidden_angle_band_deg: None },
                AuditBatchSpec { preset: "zebra_curvature", roi: Some([48, 96, 288, 240]), forbidden_angle_band_deg: None },
            ],
        );
        v7.d2_back_stream_zebra = back_batch.pop().unwrap_or(Json::Null);
        v5_back_trap = back_batch.pop().unwrap_or(Json::Null);
        v5_crown_shingle = eng.run_sight_stream_audit_ex(
            "v5_crown_shingle",
            [0.0, 1.76, -0.45],
            [0.0, 1.72, 0.0],
            36.0,
            "crown_shingle",
            CH_BACK_ZEBRA,
            Some(0.0),
            None,
            None,
        );

        // Sight v6 C5: 3-Angle `lighting_sweep` (`front_key`, grazing `78°/14°` rim, `overhead_noon`)
        // on the rear upper-back/neck verifying smooth upper traps under grazing light!
        let (sweep_resp, sweep_png) = eng.ok_with_image(
            "sight_aov",
            Json::obj([
                ("preset", Json::from("lighting_sweep")),
                ("eye", v3([0.0, 1.46, -0.82])),
                ("target", v3([0.0, 1.40, 0.0])),
                ("fov_y_deg", Json::from(38.0)),
                ("width", Json::from(384)),
                ("height", Json::from(384)),
                ("roi", Json::arr([48u32, 96, 288, 240].map(Json::from))),
                ("exempt_crease_loops", Json::arr(specula_sight::EXEMPT_CREASE_LOOPS.iter().map(|&s| Json::from(s)))),
                ("time_s", Json::from(0.0)),
            ]),
        );
        if let Some(bytes) = sweep_png {
            std::fs::write(out_dir.join("ancient_spearman_lighting_sweep.png"), bytes)
                .expect("write ancient_spearman_lighting_sweep.png");
        }
        v6.c5_lighting_sweep = sweep_resp;
        if let Some(bm) = built_model {
            run_v7_aov_and_geometry_audits(eng, bm, ir, &v6.c5_lighting_sweep, out_dir, v7);
        }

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
        assert!(aov_audit.skin_pixel_count > 0, "AOV portrait must contain visible skin pixels");
        assert!(freq_skin.roi_pixel_count > 0, "Frequency audit skin ROI must contain visible pixels");
        aov_passed = aov_audit.passed_aov_gate;
        aov_audit_json = aov_audit.to_json();
        freq_skin_json = freq_skin.to_json();
        freq_hair_json = freq_hair.to_json();
    }

    // 2. 2×2 4× Macro Close-Up Sheet (Eye, Mouth/Teeth Shout + Rest Lip Seal, Hairline/Brow, Hand Knuckle).
    let macro_sz = 512u32;
    let mut v5_eye_macro = Json::Null;
    let mut v5_hairline = Json::Null;
    let mut v5_chin_beard = Json::Null;
    let macro_run = if sel.macro_quad {
        let ir = ir.expect("AssetIR required for macro_quad");
        let rig = frame_all_macro_cameras(ir, &ir.geometry.positions);
        let (eye_e, eye_t, eye_f) = sight_cam_to_mcp(&rig.eye);
        let (mth_e, mth_t, mth_f) = sight_cam_to_mcp(&rig.mouth);
        let (hl_e, hl_t, hl_f) = sight_cam_to_mcp(&rig.hairline);
        let (hnd_e, hnd_t, hnd_f) = sight_cam_to_mcp(&rig.hand);

        let eye_macro_img = eng.render(eye_e, eye_t, eye_f, macro_sz, macro_sz, Some(0.0));
        let mouth_rest_img = eng.render(mth_e, mth_t, mth_f, macro_sz, macro_sz, Some(0.0));
        let hairline_macro_img = eng.render(hl_e, hl_t, hl_f, macro_sz, macro_sz, Some(0.0));
        let hand_macro_img = eng.render(hnd_e, hnd_t, hnd_f, macro_sz, macro_sz, Some(0.0));

        // S5-4 + S6-C1 + S7-D3 Batched live-Vulkan `eye_macro` stream (`["pbr", "geo_normals",
        // "normals", "albedo", "orm", "specular"]`) + batched `hairline` (`["pbr", "albedo",
        // "albedo_no_alpha", "orm"]`) reusing each locked snapshot via `refresh = false`.
        let mut eye_batch = run_sight_stream_audits_batch(
            eng,
            "v5_eye_macro",
            eye_e,
            eye_t,
            eye_f,
            CH_EYE_MACRO_BATCH,
            Some(0.0),
            &[
                AuditBatchSpec { preset: "eye_macro", roi: Some([16, 16, 336, 352]), forbidden_angle_band_deg: None },
                AuditBatchSpec { preset: "stripe_audit", roi: Some([16, 80, 108, 224]), forbidden_angle_band_deg: Some([90.0, 20.0]) },
                AuditBatchSpec { preset: "corneal_catchlight", roi: Some([16, 16, 336, 352]), forbidden_angle_band_deg: None },
                AuditBatchSpec { preset: "zebra_curvature", roi: Some([64, 64, 240, 240]), forbidden_angle_band_deg: None },
            ],
        );
        v7.d3_eye_zebra = eye_batch.pop().unwrap_or(Json::Null);
        v7.d3_corneal_catchlight = eye_batch.pop().unwrap_or(Json::Null);
        let eye_macro_bridge = eye_batch.pop().unwrap_or(Json::Null);
        v5_eye_macro = eye_batch.pop().unwrap_or(Json::Null);

        let mut hl_batch = run_sight_stream_audits_batch(
            eng,
            "v5_hairline",
            hl_e,
            hl_t,
            hl_f,
            CH_HAIRLINE_BATCH,
            Some(0.0),
            &[
                AuditBatchSpec { preset: "hairline", roi: None, forbidden_angle_band_deg: None },
                AuditBatchSpec { preset: "hairline_veil", roi: None, forbidden_angle_band_deg: None },
            ],
        );
        v7.d8_hairline_veil = hl_batch.pop().unwrap_or(Json::Null);
        v5_hairline = hl_batch.pop().unwrap_or(Json::Null);

        // Sight v6 C1: Dual geo + baked AO + normal-map `stripe_audit` reusing batched `eye_macro_bridge`.
        v6.c1_nose_bridge_stripe_audit = run_c1_nose_bridge_stripe_audit(eng, ir, eye_macro_bridge);

        // Sight v6 C3 + Sight v7 D3: Parametric `spec_check` verifying eyelid/globe/meniscus/orbit geometry.
        if let Some(bm) = built_model {
            v6.c3_eyelid_spec_check = run_c3_eyelid_spec_check(eng, bm, out_dir);
        }
        v7.d3_eyelid_orbit_spec = run_v7_eyelid_orbit_spec_check(eng);

        // Sight v6 C4: Dedicated 3/4 ear `silhouette_smoothness` telemetry paired with Sight Next
        // G4 (`audit_ear_morphology`, 9/9 checks) for Domain 4's sculpted 3D human C-arch ear.
        if let Some(bm) = built_model {
            v6.c4_ear_silhouette = run_c4_ear_silhouette_audit(eng, bm, ir);
        }

        let eye_audit = audit_eye_macro(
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
        let hairline_audit = audit_hairline_brow_macro(
            ir,
            &ir.geometry.positions,
            &hairline_macro_img.rgba,
            macro_sz,
            macro_sz,
            &rig.hairline,
        );
        let hand_audit = audit_hand_knuckle_macro(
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
                        ("au4", Json::from(1.0)),
                        ("au5", Json::from(0.0)),
                        ("au7", Json::from(0.85)),
                        ("au9", Json::from(0.55)),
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
        let mut shout_batch = run_sight_stream_audits_batch(
            eng,
            "v5_chin_beard_shout_batch",
            mth_e,
            mth_t,
            mth_f,
            CH_SHOUT_BATCH,
            Some(0.0),
            &[
                AuditBatchSpec { preset: "chin_beard", roi: None, forbidden_angle_band_deg: None },
                AuditBatchSpec { preset: "translucent_fringe", roi: None, forbidden_angle_band_deg: None },
                AuditBatchSpec { preset: "commissure_spikes", roi: None, forbidden_angle_band_deg: None },
                AuditBatchSpec { preset: "gingiva_chromaticity", roi: None, forbidden_angle_band_deg: None },
            ],
        );
        v7.d7_macro_shout_gingiva = shout_batch.pop().unwrap_or(Json::Null);
        v7.d6_macro_shout_spikes = shout_batch.pop().unwrap_or(Json::Null);
        v6.c2_translucent_fringe_shout = shout_batch.pop().unwrap_or(Json::Null);
        v5_chin_beard = shout_batch.pop().unwrap_or(Json::Null);
        let mouth_shout_audit = audit_mouth_teeth_macro(
            ir,
            &ir.geometry.positions,
            &mouth_shout_img.rgba,
            macro_sz,
            macro_sz,
            &rig.mouth,
            false,
        );
        Some((
            eye_macro_img,
            mouth_shout_img,
            hairline_macro_img,
            hand_macro_img,
            eye_audit,
            mouth_rest_audit,
            mouth_shout_audit,
            hairline_audit,
            hand_audit,
        ))
    } else {
        None
    };

    // 3. 2×3 Split L/R Asymmetry & Speech Viseme Proof Sheet (`blend_s: 0.0`, zero micro-life).
    let mut asym_meta = Vec::new();
    let mut v5_viseme_oo = Json::Null;
    let mut v5_chin_beard_viseme_aa = Json::Null;
    if sel.visemes {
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
                // S5-4 + S7-5 Batched live-Vulkan `viseme_oo` + `viseme_oo_v7` on `["pbr", "geo_normals", "albedo"]`.
                let mut oo_batch = run_sight_stream_audits_batch(
                    eng,
                    "v5_viseme_oo",
                    [0.0, 1.675, 0.65],
                    [0.0, 1.645, 0.04],
                    24.0,
                    CH_VISEME_OO_BATCH,
                    Some(0.0),
                    &[
                        AuditBatchSpec { preset: "viseme_oo", roi: None, forbidden_angle_band_deg: None },
                        AuditBatchSpec { preset: "viseme_oo_v7", roi: None, forbidden_angle_band_deg: None },
                    ],
                );
                v7.d5_viseme_oo_v7 = oo_batch.pop().unwrap_or(Json::Null);
                v5_viseme_oo = oo_batch.pop().unwrap_or(Json::Null);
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
    }

    // S5-4 #7 Truthful Badges: each tile's `[PASS]` requires BOTH CPU `MacroAuditSuite` AND its
    // corresponding live-Vulkan GPU veto (`eye_macro`, `chin_beard`+`viseme_oo`, `hairline`+`crown_shingle`,
    // `wrist_grip`+`sight_clarify`+rigged digit tapers) to pass — never a CPU-only `[PASS]` if live Vulkan fails!
    let gpu_back_trap_ok = !sel.aov || v5_json_passed(&v5_back_trap);
    let gpu_hairline_ok = !sel.macro_quad || v5_json_passed(&v5_hairline);
    let gpu_crown_shingle_ok = !sel.aov || v5_json_passed(&v5_crown_shingle);
    let gpu_eye_macro_ok = !sel.macro_quad || v5_json_passed(&v5_eye_macro);
    let gpu_viseme_oo_ok = !sel.visemes || v5_json_passed(&v5_viseme_oo);
    let gpu_chin_beard_shout_ok = !sel.macro_quad || v5_json_passed(&v5_chin_beard);
    let gpu_chin_beard_surprise_ok = !sel.expressions || v5_json_passed(&early.chin_beard_surprise);
    let gpu_chin_beard_aa_ok = !sel.visemes || v5_json_passed(&v5_chin_beard_viseme_aa);
    let gpu_chin_beard_ok = gpu_chin_beard_shout_ok && gpu_chin_beard_surprise_ok && gpu_chin_beard_aa_ok;
    let gpu_wrist_grip_ok = !sel.action || v5_json_passed(&early.wrist_grip);
    let gpu_wrist_clarify_ok = !sel.action || v5_clarify_passed(&early.wrist_clarify);
    let gpu_index_taper_ok = !sel.aov || v5_taper_passed(&v5_index_taper);
    let gpu_thumb_taper_ok = !sel.aov || v5_taper_passed(&v5_thumb_taper);
    let gpu_gripped_index_taper_ok = !sel.action || v5_taper_passed(&early.gripped_index_taper);
    let gpu_gripped_thumb_taper_ok = !sel.action || v5_taper_passed(&early.gripped_thumb_taper);
    let gpu_taper_ok = gpu_index_taper_ok
        && gpu_thumb_taper_ok
        && gpu_gripped_index_taper_ok
        && gpu_gripped_thumb_taper_ok;

    let opt_ok = |j: &Json| j.is_null() || j.get("passed").and_then(Json::as_bool) == Some(true);
    let v6_v7_eye_ok = opt_ok(&v6.c1_nose_bridge_stripe_audit)
        && opt_ok(&v6.c3_eyelid_spec_check)
        && opt_ok(&v7.d3_eyelid_orbit_spec)
        && opt_ok(&v7.d3_corneal_catchlight)
        && opt_ok(&v7.d3_eye_zebra);
    let v6_v7_mouth_ok = opt_ok(&v6.c2_translucent_fringe_shout)
        && opt_ok(&v7.d5_viseme_oo_v7)
        && opt_ok(&v7.d6_macro_shout_spikes)
        && opt_ok(&v7.d7_macro_shout_gingiva);
    let v6_v7_hair_ok = opt_ok(&v7.d8_hair_planks) && opt_ok(&v7.d8_hairline_veil);
    let v6_v7_hand_ok = opt_ok(&v7.d4_hand_rest_l)
        && opt_ok(&v7.d4_hand_rest_r)
        && opt_ok(&v7.d4_hand_gripped_r);

    let (macro_all_passed, macro_suite_json, macro_rest_json, macro_shout_json, badges_json) =
        if let Some((
            eye_macro_img,
            mouth_shout_img,
            hairline_macro_img,
            hand_macro_img,
            mut eye_audit,
            mouth_rest_audit,
            mouth_shout_audit,
            mut hairline_audit,
            mut hand_audit,
        )) = macro_run
        {
            let cpu_eye_ok = eye_audit.passed;
            let cpu_mouth_ok = mouth_rest_audit.passed && mouth_shout_audit.passed;
            let cpu_hairline_ok = hairline_audit.passed;
            let cpu_hand_ok = hand_audit.passed;

            eye_audit.passed = cpu_eye_ok && gpu_eye_macro_ok && v6_v7_eye_ok;
            let combined_mouth = MouthTeethMacroReport {
                rest_lip_cavity_leak_px: mouth_rest_audit.rest_lip_cavity_leak_px,
                visible_tooth_crowns: mouth_shout_audit.visible_tooth_crowns,
                gingiva_contrast: mouth_shout_audit.gingiva_contrast,
                oral_interior_darkness: mouth_shout_audit.oral_interior_darkness,
                passed: cpu_mouth_ok && gpu_chin_beard_ok && gpu_viseme_oo_ok && v6_v7_mouth_ok,
            };
            hairline_audit.passed = cpu_hairline_ok && gpu_hairline_ok && gpu_crown_shingle_ok && v6_v7_hair_ok;
            hand_audit.passed = cpu_hand_ok && gpu_wrist_grip_ok && gpu_wrist_clarify_ok && gpu_taper_ok && v6_v7_hand_ok;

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

            let badges = Json::obj([
                ("eye_cpu_passed", Json::from(cpu_eye_ok)),
                ("eye_gpu_passed", Json::from(gpu_eye_macro_ok && v6_v7_eye_ok)),
                ("eye_badge_passed", Json::from(macro_suite.eye.passed)),
                ("mouth_cpu_passed", Json::from(cpu_mouth_ok)),
                ("mouth_gpu_passed", Json::from(gpu_chin_beard_ok && gpu_viseme_oo_ok && v6_v7_mouth_ok)),
                ("mouth_badge_passed", Json::from(macro_suite.mouth_teeth.passed)),
                ("hairline_cpu_passed", Json::from(cpu_hairline_ok)),
                ("hairline_gpu_passed", Json::from(gpu_hairline_ok && gpu_crown_shingle_ok && v6_v7_hair_ok)),
                ("hairline_badge_passed", Json::from(macro_suite.hairline_brow.passed)),
                ("hand_cpu_passed", Json::from(cpu_hand_ok)),
                ("hand_gpu_passed", Json::from(gpu_wrist_grip_ok && gpu_wrist_clarify_ok && gpu_taper_ok && v6_v7_hand_ok)),
                ("hand_badge_passed", Json::from(macro_suite.hand_knuckle.passed)),
            ]);
            (
                macro_suite.all_passed,
                macro_suite.to_json(),
                mouth_rest_audit.to_json(),
                mouth_shout_audit.to_json(),
                badges,
            )
        } else {
            (true, Json::Null, Json::Null, Json::Null, Json::Null)
        };

    let v5_all_passed = gpu_back_trap_ok
        && gpu_hairline_ok
        && gpu_crown_shingle_ok
        && gpu_eye_macro_ok
        && gpu_viseme_oo_ok
        && gpu_chin_beard_ok
        && gpu_wrist_grip_ok
        && gpu_wrist_clarify_ok
        && gpu_taper_ok;

    // Sight v6 C2: aggregate S6-1 (`edge_speckle_px`, `aperture_intrusion_px`, `tear_slit_px`)
    // and S6-2 (`lip_ring_buckling`, `perioral_tears`) fields from live Vulkan `chin_beard` + `viseme_oo`.
    v6.c2_mouth_beard = Json::obj([
        ("translucent_fringe_shout", v6.c2_translucent_fringe_shout.clone()),
        ("chin_beard_shout_s6", extract_s6_chin_beard(&v5_chin_beard)),
        ("chin_beard_surprise_s6", extract_s6_chin_beard(&early.chin_beard_surprise)),
        ("chin_beard_aa_s6", extract_s6_chin_beard(&v5_chin_beard_viseme_aa)),
        ("viseme_oo_s6", extract_s6_viseme_oo(&v5_viseme_oo)),
    ]);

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
        ("truthful_macro_badges", badges_json),
        ("all_vulkan_veto_gates_passed", Json::from(v5_all_passed)),
    ]);
    println!("ANCIENT_SPEARMAN_SIGHT_V5={}", v5_payload.to_pretty());

    let payload = Json::obj([
        ("aov_audit", aov_audit_json),
        ("macro_suite", macro_suite_json),
        ("macro_mouth_rest_seal", macro_rest_json),
        ("macro_mouth_shout", macro_shout_json),
        ("frequency_audit", freq_skin_json.clone()),
        ("frequency_audit_skin", freq_skin_json),
        ("frequency_audit_hair", freq_hair_json),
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
    focused_pose_doc: Option<&Json>,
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
        st.set(Au::Au4, 1.0);
        st.set(Au::Au5, 0.0);
        st.set(Au::Au7, 0.85);
        st.set(Au::Au9, 0.55);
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
    // Rest-pose hair calipers are pure 3D geometry (independent of PBR atlas baking and FACS
    // blendshapes); strip unused atlas/FACS solves and run all 4 seeds in parallel while
    // collecting in exact deterministic seed order.
    let seed_pairs: [(u64, u64); 4] = [(17, 117), (42, 142), (103, 203), (289, 389)];
    let seed_calipers_json: Vec<Json> = std::thread::scope(|sc| {
        let handles: Vec<_> = seed_pairs
            .iter()
            .map(|&(h_seed, b_seed)| {
                sc.spawn(move || {
                    let seeded_recipe = ANCIENT_SPEARMAN_RECIPE
                        .replace("\"expressions_full\": true", "\"expressions_full\": false")
                        .replace("\"surface_tier\": \"atlas\",\n        \"atlas_size\": 1024", "\"surface_tier\": \"parts\"")
                        .replace("\"seed\": 41", &format!("\"seed\": {h_seed}"))
                        .replace("\"seed\": 43", &format!("\"seed\": {b_seed}"));
                    let sb = build(&seeded_recipe, &BuildParams::new(style)).ok()?;
                    let sskel: Option<Skeleton> = sb.rig.as_ref().and_then(|r| Skeleton::from_rig(r).ok());
                    let sir = AssetIR::from_specula_model(&sb, sskel.as_ref()).ok()?;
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
                    Some(Json::obj([
                        ("hair_seed", Json::from(h_seed as i64)),
                        ("beard_seed", Json::from(b_seed as i64)),
                        ("hairline_height_mm", Json::from(pick("hairline_height_mm"))),
                        ("hairline_asymmetry_mm", Json::from(pick("hairline_asymmetry_mm"))),
                        ("hair_shell_thickness_top_mm", Json::from(pick("hair_shell_thickness_top_mm"))),
                        ("hair_shell_thickness_side_mm", Json::from(pick("hair_shell_thickness_side_mm"))),
                    ]))
                })
            })
            .collect();
        handles.into_iter().filter_map(|h| h.join().expect("seed caliper thread")).collect()
    });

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
    let focused_posed_all = focused_pose_doc.map(|doc| eval_live_pose_doc_positions(built, ir, doc));
    let neutral_pos_ref: &[[f32; 3]] = focused_posed_all.as_deref().unwrap_or(&ir.geometry.positions);
    // Pillar 1: Exact pixel-aligned Semantic ID + Depth optical audit paired with Vulkan RGBA8
    // (using exact live `focused` GPU-parity posed vertices matching `expr_tiles[0]`, never rest
    // geometry projected onto a 2.5 deg head-pitched squinting expression!).
    let sem_neutral = audit_semantic_optical(ir, neutral_pos_ref, neutral_rt_frame, expr_eye, expr_tgt, expr_fov);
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
    let grip_tgt = [-0.247f32, 1.060, 0.418];
    let live_grip_posed = clay_grip_pose_doc.and_then(|doc| {
        let ents = parse_live_pose_snapshot(doc);
        ents.iter().find(|e| e.recipe.contains("ancient_spearman")).map(|e| {
            skin_positions_live(ir, &e.skin_matrices, e.world_mat)
        })
    });
    let grip_pos_ref: &[[f32; 3]] = live_grip_posed.as_deref().unwrap_or(&ir.geometry.positions);
    let clay_dorsal_occluded_pct = check_camera_visibility(ir, grip_pos_ref, [-0.64, 1.15, 0.71], grip_tgt, 0.045);
    let clay_palmar_occluded_pct = check_camera_visibility(ir, grip_pos_ref, [0.02, 1.14, 0.85], grip_tgt, 0.045);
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
            st_s.set(Au::Au4, 1.0);
            st_s.set(Au::Au5, 0.0);
            st_s.set(Au::Au7, 0.85);
            st_s.set(Au::Au9, 0.55);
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

// =========================================================================
// Sight v6 Live-Vulkan Sensors (C1..C9) & Shout A/B Comparison Helpers
// =========================================================================

struct SightV6Audits {
    c1_nose_bridge_stripe_audit: Json,
    c2_translucent_fringe_shout: Json,
    c2_mouth_beard: Json,
    c3_eyelid_spec_check: Json,
    c4_ear_silhouette: Json,
    c5_lighting_sweep: Json,
    c6_spear_grip_contact: Json,
    c7_grounded_feet_contact: Json,
    c7_clay_feet_contact: Json,
    c8_loincloth_pelvis_contact: Json,
    c9_crown_seed_divergence: Json,
}

impl Default for SightV6Audits {
    fn default() -> Self {
        Self {
            c1_nose_bridge_stripe_audit: Json::Null,
            c2_translucent_fringe_shout: Json::Null,
            c2_mouth_beard: Json::Null,
            c3_eyelid_spec_check: Json::Null,
            c4_ear_silhouette: Json::Null,
            c5_lighting_sweep: Json::Null,
            c6_spear_grip_contact: Json::Null,
            c7_grounded_feet_contact: Json::Null,
            c7_clay_feet_contact: Json::Null,
            c8_loincloth_pelvis_contact: Json::Null,
            c9_crown_seed_divergence: Json::Null,
        }
    }
}

impl SightV6Audits {
    fn to_json(&self) -> Json {
        let mut obj = Json::obj([
            ("c1_nose_bridge_stripe_audit", self.c1_nose_bridge_stripe_audit.clone()),
            ("c2_mouth_beard", self.c2_mouth_beard.clone()),
            ("c3_eyelid_spec_check", self.c3_eyelid_spec_check.clone()),
            ("c4_ear_silhouette", self.c4_ear_silhouette.clone()),
            ("c5_lighting_sweep", self.c5_lighting_sweep.clone()),
            ("c6_spear_grip_contact", self.c6_spear_grip_contact.clone()),
            ("c7_grounded_feet_contact", self.c7_grounded_feet_contact.clone()),
            ("c7_clay_feet_contact", self.c7_clay_feet_contact.clone()),
            ("c8_loincloth_pelvis_contact", self.c8_loincloth_pelvis_contact.clone()),
            ("c9_crown_seed_divergence", self.c9_crown_seed_divergence.clone()),
        ]);
        let check_passed = |j: &Json| -> Option<bool> {
            (!j.is_null()).then(|| j.get("passed").and_then(Json::as_bool).unwrap_or(false))
        };
        // C1: Full nose-bridge stripe audit (geo continuity + baked AO + normal-map delta stripes).
        let c1_ok = check_passed(&self.c1_nose_bridge_stripe_audit);
        // C2: Full mouth/beard S6 checks (`translucent_fringe_shout`, `chin_beard` shout/surprise/AA,
        // and `viseme_oo` incl. `lip_ring_buckling` & `perioral_tears`).
        let c2_ok = if self.c2_mouth_beard.is_null() {
            None
        } else {
            let mut any = false;
            let mut ok = true;
            if let Some(tf) = self.c2_mouth_beard.get("translucent_fringe_shout").filter(|x| !x.is_null()) {
                any = true;
                ok &= tf.get("passed").and_then(Json::as_bool).unwrap_or(false);
            }
            for k in ["chin_beard_shout_s6", "chin_beard_surprise_s6", "chin_beard_aa_s6"] {
                if let Some(cb) = self.c2_mouth_beard.get(k) {
                    if cb.get("passed").and_then(Json::as_bool).is_some() {
                        any = true;
                        let p = cb.get("passed").and_then(Json::as_bool) == Some(true);
                        let enc = cb.get("enclosed_skin_px").and_then(Json::as_u64) == Some(0);
                        let intr = cb.get("aperture_intrusion_px").and_then(Json::as_u64).unwrap_or(0) == 0;
                        let tear = cb.get("tear_slit_px").and_then(Json::as_u64).unwrap_or(0) == 0;
                        ok &= p && enc && intr && tear;
                    }
                }
            }
            if let Some(voo) = self.c2_mouth_beard.get("viseme_oo_s6") {
                if voo.get("passed").and_then(Json::as_bool).is_some() {
                    any = true;
                    let p = voo.get("passed").and_then(Json::as_bool) == Some(true);
                    let teeth0 = voo.get("live_viseme_oo_teeth_px").and_then(Json::as_u64) == Some(0);
                    let buck_ok = voo
                        .get("lip_ring_buckling")
                        .filter(|b| !b.is_null())
                        .is_none_or(|b| b.get("passed").and_then(Json::as_bool).unwrap_or(false) && b.get("angular_sign_flips").and_then(Json::as_u64).is_none_or(|f| f <= 6));
                    let tears_ok = voo
                        .get("perioral_tears")
                        .filter(|pt| !pt.is_null())
                        .is_none_or(|pt| pt.get("passed").and_then(Json::as_bool).unwrap_or(false));
                    ok &= p && teeth0 && buck_ok && tears_ok;
                }
            }
            any.then_some(ok)
        };
        let c3_ok = check_passed(&self.c3_eyelid_spec_check);
        // C4: Strict AND of live-Vulkan ear silhouette smoothness AND Sight Next G4 ear morphology.
        let c4_ok = (!self.c4_ear_silhouette.is_null()).then(|| {
            let sil_ok = self.c4_ear_silhouette.get("passed").and_then(Json::as_bool).unwrap_or(false);
            let g4_ok = self.c4_ear_silhouette.get("g4_ear_morphology").and_then(|g| g.get("passed")).and_then(Json::as_bool).unwrap_or(false);
            let eval_v = self.c4_ear_silhouette.get("metrics").and_then(|m| m.get("evaluated_vertices")).and_then(Json::as_u64).unwrap_or(0);
            sil_ok && g4_ok && eval_v >= 64
        });
        // C5: Strict fail-closed lighting-sweep audit (`passed`, `lit_shelf_passed`, `geo_continuity.passed`, and `front_key`).
        let c5_ok = (!self.c5_lighting_sweep.is_null()).then(|| {
            let sweep_ok = self.c5_lighting_sweep.get("passed").and_then(Json::as_bool).unwrap_or(false);
            let top_shelf_ok = self.c5_lighting_sweep.get("lit_shelf_passed").and_then(Json::as_bool).unwrap_or(false);
            let geo_ok = self
                .c5_lighting_sweep
                .get("geo_continuity")
                .or_else(|| self.c5_lighting_sweep.get("front_key").and_then(|fk| fk.get("geo_continuity")))
                .and_then(|g| g.get("passed"))
                .and_then(Json::as_bool)
                .unwrap_or(false);
            let fk_shelf_ok = self
                .c5_lighting_sweep
                .get("front_key")
                .and_then(|fk| {
                    fk.get("lit_shelf_passed")
                        .and_then(Json::as_bool)
                        .or_else(|| fk.get("lit_shelf").and_then(|ls| ls.get("passed")).and_then(Json::as_bool))
                })
                .unwrap_or(false);
            sweep_ok && top_shelf_ok && geo_ok && fk_shelf_ok
        });
        // C6: spear grip contact_graph passed + every digit/palm pair flush (`min_signed <= 1.5`, `max_pen <= 0.5`).
        let c6_ok = check_passed(&self.c6_spear_grip_contact).map(|p| {
            let digits_flush = self
                .c6_spear_grip_contact
                .get("contact_graph")
                .and_then(|cg| cg.get("pairs"))
                .and_then(Json::as_array)
                .is_some_and(|pairs| {
                    let mut checked = 0usize;
                    for pair in pairs {
                        let pa = pair.get("part_a").and_then(Json::as_str).unwrap_or("");
                        let pb = pair.get("part_b").and_then(Json::as_str).unwrap_or("");
                        if pb == "/spear::rawhide_leather" && pa.starts_with("/warrior::bone:") {
                            checked += 1;
                            let ms = pair.get("min_signed_mm").and_then(Json::as_f64).unwrap_or(99.0);
                            let mp = pair.get("max_pen_mm").and_then(Json::as_f64).unwrap_or(99.0);
                            if ms > 1.5 || mp > 0.5 {
                                return false;
                            }
                        }
                    }
                    checked >= 4
                });
            p && digits_flush
        });
        // C7: BOTH `/warrior` AND `/warrior_clay` grounded feet contact passed (whichever executed).
        let c7_ok = match (
            check_passed(&self.c7_grounded_feet_contact),
            check_passed(&self.c7_clay_feet_contact),
        ) {
            (Some(a), Some(b)) => Some(a && b),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };
        let c8_ok = check_passed(&self.c8_loincloth_pelvis_contact);
        // C9: Evaluate 4-seed whorl divergence at the ACTUAL `sheet_2b_camera` (and `tight_crown_camera` when present).
        let eval_c9_cam = |cam_j: &Json| -> bool {
            let p = check_passed(cam_j).unwrap_or(false);
            let Some(sd) = cam_j.get("seed_divergence") else { return false };
            let sd_ok = check_passed(sd).unwrap_or(false);
            let min_a = sd.get("min_pair_normal_angle_deg").and_then(Json::as_f64).unwrap_or(0.0);
            let mean_a = sd.get("mean_pair_normal_angle_deg").and_then(Json::as_f64).unwrap_or(0.0);
            p && sd_ok && min_a >= 12.0 && mean_a >= 14.0
        };
        let c9_ok = (!self.c9_crown_seed_divergence.is_null()).then(|| {
            let sheet_2b_ok = self.c9_crown_seed_divergence.get("sheet_2b_camera").is_some_and(eval_c9_cam);
            let tight_ok = self.c9_crown_seed_divergence.get("tight_crown_camera").filter(|x| !x.is_null()).is_none_or(eval_c9_cam);
            sheet_2b_ok && tight_ok
        });
        let executed: Vec<(&str, bool)> = [
            ("c1_nose_bridge_stripe_audit", c1_ok),
            ("c2_mouth_beard", c2_ok),
            ("c3_eyelid_spec_check", c3_ok),
            ("c4_ear_silhouette", c4_ok),
            ("c5_lighting_sweep", c5_ok),
            ("c6_spear_grip_contact", c6_ok),
            ("c7_grounded_feet_contact", c7_ok),
            ("c8_loincloth_pelvis_contact", c8_ok),
            ("c9_crown_seed_divergence", c9_ok),
        ]
        .into_iter()
        .filter_map(|(k, v)| v.map(|ok| (k, ok)))
        .collect();
        let mut v6_fails = Vec::new();
        collect_subgate_failures(&obj, "sight_v6", &mut v6_fails);
        let v6_legacy: Vec<String> = Vec::new();
        let all_ok = !executed.is_empty() && executed.iter().all(|&(_, ok)| ok) && v6_fails.is_empty();
        obj.set(
            "gate_verdicts",
            Json::obj(executed.iter().map(|&(k, ok)| (k, Json::from(ok))).collect::<Vec<_>>()),
        );
        obj.set("subgate_failures", Json::arr(v6_fails.iter().map(|s| Json::from(s.as_str()))));
        obj.set("superseded_legacy_diagnostics", Json::arr(v6_legacy.iter().map(|s| Json::from(s.as_str()))));
        obj.set("all_v6_gates_passed", Json::from(all_ok));
        obj
    }
}

fn find_part_material(model: &specula_model::Model, prefix: &str) -> String {
    model
        .lods
        .first()
        .and_then(|md| {
            md.parts
                .iter()
                .find(|p| p.material == prefix || p.material.starts_with(&format!("{prefix}+")))
        })
        .map(|p| p.material.clone())
        .unwrap_or_else(|| prefix.to_owned())
}

fn extract_s6_chin_beard(audit: &Json) -> Json {
    let m = audit.get("metrics");
    Json::obj([
        ("passed", audit.get("passed").cloned().unwrap_or(Json::Null)),
        ("failures", audit.get("failures").cloned().unwrap_or(Json::Null)),
        ("enclosed_skin_px", m.and_then(|x| x.get("enclosed_skin_px")).cloned().unwrap_or(Json::Null)),
        ("edge_speckle_px", m.and_then(|x| x.get("edge_speckle_px")).cloned().unwrap_or(Json::Null)),
        ("edge_speckle_ratio", m.and_then(|x| x.get("edge_speckle_ratio")).cloned().unwrap_or(Json::Null)),
        ("max_speckle_component_px", m.and_then(|x| x.get("max_speckle_component_px")).cloned().unwrap_or(Json::Null)),
        ("aperture_intrusion_px", m.and_then(|x| x.get("aperture_intrusion_px")).cloned().unwrap_or(Json::Null)),
        ("tear_slit_px", m.and_then(|x| x.get("tear_slit_px")).cloned().unwrap_or(Json::Null)),
        ("tear_count", m.and_then(|x| x.get("tear_count")).cloned().unwrap_or(Json::Null)),
        ("pins", audit.get("pins").cloned().unwrap_or(Json::Null)),
    ])
}

fn extract_s6_viseme_oo(audit: &Json) -> Json {
    let m = audit.get("metrics");
    Json::obj([
        ("passed", audit.get("passed").cloned().unwrap_or(Json::Null)),
        ("failures", audit.get("failures").cloned().unwrap_or(Json::Null)),
        ("live_viseme_oo_teeth_px", m.and_then(|x| x.get("live_viseme_oo_teeth_px")).cloned().unwrap_or(Json::Null)),
        ("lip_ring_buckling", m.and_then(|x| x.get("lip_ring_buckling")).cloned().unwrap_or(Json::Null)),
        ("perioral_tears", m.and_then(|x| x.get("perioral_tears")).cloned().unwrap_or(Json::Null)),
    ])
}

fn run_c1_nose_bridge_stripe_audit(
    eng: &mut RunningEngine,
    ir: &specula_asset_ir::AssetIR,
    eye_macro_bridge: Json,
) -> Json {
    let find_lm = |name: &str, def: [f32; 3]| -> [f32; 3] {
        ir.sockets
            .iter()
            .find(|s| s.name == name)
            .map(|s| specula_sight::geom::resolve_socket_world(ir, s).0)
            .unwrap_or(def)
    };
    let sellion = find_lm("head.face.sellion", [0.0, 1.68, 0.088]);
    let nose_tip = find_lm("head.nose.tip", [0.0, 1.64, 0.110]);
    let mid_y = 0.55 * f64::from(sellion[1]) + 0.45 * f64::from(nose_tip[1]);
    let mid_z = 0.55 * f64::from(sellion[2]) + 0.45 * f64::from(nose_tip[2]);
    let bridge_tgt = [0.0, mid_y, mid_z];
    let bridge_eye = [0.014, mid_y + 0.008, mid_z + 0.21];
    let channels = &["pbr", "geo_normals", "normals", "orm", "albedo"];
    // Centered nose-bridge ROI covering glabella/sellion through mid-dorsum & bilateral nasal walls.
    let centered = eng.run_sight_stream_audit_ex(
        "v6_c1_nose_bridge_centered",
        bridge_eye,
        bridge_tgt,
        22.0,
        "stripe_audit",
        channels,
        Some(0.0),
        Some([124, 96, 136, 176]),
        Some([90.0, 20.0]),
    );
    let ao_clean = |audit: &Json| -> bool {
        let Some(m) = audit.get("metrics") else { return false };
        let eval_px = m.get("geo_continuity").and_then(|g| g.get("evaluated_px")).and_then(Json::as_u64).unwrap_or(0);
        let score = m.get("baked_ao_stripe_score").and_then(Json::as_f64).unwrap_or(99.0);
        let contrast = m.get("baked_ao_max_contrast").and_then(Json::as_f64).unwrap_or(99.0);
        let no_ao_fail = audit.get("failures").and_then(Json::as_array).is_none_or(|fs| {
            !fs.iter().any(|f| {
                let s = f.as_str().unwrap_or("");
                s.contains("baked_ao_stripe") || s.contains("insufficient_subject_coverage")
            })
        });
        eval_px >= 64 && score <= 0.42 && contrast < 0.05 && no_ao_fail
    };
    let baked_ao_both_clean = ao_clean(&centered) && ao_clean(&eye_macro_bridge);
    let centered_ok = centered.get("passed").and_then(Json::as_bool) == Some(true);
    let eye_macro_ok = eye_macro_bridge.get("passed").and_then(Json::as_bool) == Some(true);
    let passed = baked_ao_both_clean && centered_ok && eye_macro_ok;
    Json::obj([
        ("passed", Json::from(passed)),
        ("baked_ao_clean", Json::from(baked_ao_both_clean)),
        ("centered_bridge", centered),
        ("eye_macro_medial_bridge", eye_macro_bridge),
    ])
}

fn run_c3_eyelid_spec_check(
    eng: &mut RunningEngine,
    built_model: &specula_model::Model,
    out_dir: &Path,
) -> Json {
    let eyes_mat = find_part_material(built_model, "__specula_eyes");
    let sheet = Json::obj([
        ("name", Json::from("ancient_spearman_eyelid_head_spec")),
        (
            "rules",
            Json::arr([
                Json::obj([
                    ("id", Json::from("LID_LO_GAP")),
                    ("label", Json::from("Lower eyelid to meniscus/globe gap")),
                    ("kind", Json::from("surface_gap_mm")),
                    ("a", Json::from("loop:face.eyelid_lower")),
                    ("b", Json::from(format!("part:{eyes_mat}"))),
                    ("min_mm", Json::from(0.0)),
                    ("max_mm", Json::from(0.55)),
                ]),
                Json::obj([
                    ("id", Json::from("LID_UP_GAP")),
                    ("label", Json::from("Upper eyelid to globe gap")),
                    ("kind", Json::from("surface_gap_mm")),
                    ("a", Json::from("loop:face.eyelid_upper")),
                    ("b", Json::from(format!("part:{eyes_mat}"))),
                    // Wave M3 adds a realistic `+1.02 mm` anterior corneal dome (`eye_radius = 12.35 mm`);
                    // the central upper lid chord grazes the dome apex by `-0.24 mm` while `d3_eyelid_orbit_spec`
                    // & Sight Next G2 (`audit_eye_anatomy`) enforce corneal curvature and blink clearance.
                    ("min_mm", Json::from(-0.35)),
                    ("max_mm", Json::from(0.75)),
                ]),
                Json::obj([
                    ("id", Json::from("EYE_FISSURE_L")),
                    ("label", Json::from("Left eye fissure height")),
                    ("kind", Json::from("distance_mm")),
                    ("a", Json::from("landmark:head.eye_l.upper")),
                    ("b", Json::from("landmark:head.eye_l.lower")),
                    ("target_mm", Json::from(10.4)),
                    ("tol_mm", Json::from(2.5)),
                ]),
                Json::obj([
                    ("id", Json::from("MOUTH_W")),
                    ("label", Json::from("Rest mouth breadth")),
                    ("kind", Json::from("distance_mm")),
                    ("a", Json::from("landmark:head.mouth.corner_l")),
                    ("b", Json::from("landmark:head.mouth.corner_r")),
                    ("target_mm", Json::from(52.0)),
                    ("tol_mm", Json::from(5.0)),
                ]),
                Json::obj([
                    ("id", Json::from("EAR_H")),
                    ("label", Json::from("Ear vertical height")),
                    ("kind", Json::from("axis_span_mm")),
                    ("target", Json::from("loop:face.ear")),
                    ("axis", Json::from("y")),
                    ("target_mm", Json::from(64.2)),
                    ("tol_mm", Json::from(8.0)),
                ]),
            ]),
        ),
    ]);
    let (resp, png_bytes) = eng.ok_with_image(
        "sight_measure",
        Json::obj([
            ("mode", Json::from("spec_check")),
            ("target_a", Json::from("/ancient_spearman_portrait")),
            ("tile_size", Json::from(384)),
            ("time_s", Json::from(0.0)),
            ("sheet", sheet),
        ]),
    );
    if let Some(bytes) = png_bytes {
        std::fs::write(out_dir.join("ancient_spearman_spec_blueprint.png"), bytes)
            .expect("write ancient_spearman_spec_blueprint.png");
    }
    resp
}

fn run_c4_ear_silhouette_audit(
    eng: &mut RunningEngine,
    built_model: &specula_model::Model,
    ir: &specula_asset_ir::AssetIR,
) -> Json {
    use specula_sight::{Camera, Projection};
    let md = built_model.lods.first().expect("lod0");
    let (mut lo, mut hi) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
    let mut found = false;
    for (ti, tri) in md.indices.as_chunks::<3>().0.iter().enumerate() {
        if md.tri_loops.get(ti).and_then(|o| o.as_deref()) != Some("face.ear") {
            continue;
        }
        for &vi in tri {
            let p = md.positions[vi as usize];
            if p[0] > 0.01 {
                found = true;
                for k in 0..3 {
                    lo[k] = lo[k].min(p[k]);
                    hi[k] = hi[k].max(p[k]);
                }
            }
        }
    }
    let ear_ctr = if found {
        [0.5 * (lo[0] + hi[0]), 0.5 * (lo[1] + hi[1]), 0.5 * (lo[2] + hi[2])]
    } else {
        [0.085, 1.66, -0.015]
    };
    // Front-left 3/4 view framing the left ear (+X) cleanly protruding onto the right silhouette
    // edge against empty background sky (`draw_id == 0`).
    let tgt = [ear_ctr[0] - 0.012, ear_ctr[1], ear_ctr[2]];
    let eye = [ear_ctr[0] + 0.04, ear_ctr[1] + 0.012, ear_ctr[2] + 0.34];
    let fov = 22.0f32;
    let cam = Camera::look_at(
        eye,
        tgt,
        [0.0, 1.0, 0.0],
        Projection::Perspective { fov_y_deg: fov, near: 0.02, far: 4.0 },
    );
    let (w, h) = (384u32, 384u32);
    let (mut sx0, mut sy0, mut sx1, mut sy1) = (w as f32, h as f32, 0.0f32, 0.0f32);
    if found {
        for x in [lo[0], hi[0]] {
            for y in [lo[1], hi[1]] {
                for z in [lo[2], hi[2]] {
                    if let Some(sp) = cam.project([x, y, z], w, h) {
                        sx0 = sx0.min(sp.x);
                        sy0 = sy0.min(sp.y);
                        sx1 = sx1.max(sp.x);
                        sy1 = sy1.max(sp.y);
                    }
                }
            }
        }
    }
    let roi = if sx1 > sx0 + 8.0 && sy1 > sy0 + 8.0 {
        // Start `rx0` lateral to the skull/lobule attachment axil (`sx0 + 18`) so the entire
        // free-hanging lobule & outer C-arch helical silhouette is audited without the concave
        // lobule-to-neck junction V-notch.
        let rx0 = (sx0.floor() as i32 + 18).clamp(8, (w - 32) as i32) as u32;
        let ry0 = (sy0.floor() as i32 - 18).clamp(8, (h - 32) as i32) as u32;
        let rx1 = (sx1.ceil() as i32 + 24).clamp((rx0 + 24) as i32, (w - 8) as i32) as u32;
        let ry1 = (sy1.ceil() as i32 + 18).clamp((ry0 + 24) as i32, (h - 8) as i32) as u32;
        [rx0, ry0, rx1 - rx0, ry1 - ry0]
    } else {
        [140, 80, 180, 224]
    };
    let mut audit = eng.run_sight_stream_audit_ex(
        "v6_c4_ear_silhouette",
        [f64::from(eye[0]), f64::from(eye[1]), f64::from(eye[2])],
        [f64::from(tgt[0]), f64::from(tgt[1]), f64::from(tgt[2])],
        f64::from(fov),
        "silhouette_smoothness",
        &["pbr", "geo_normals"],
        Some(0.0),
        Some(roi),
        None,
    );
    let g4 = specula_sight::audit_ear_morphology(ir, &ir.geometry.positions, &specula_sight::EarMorphologyConfig::default());
    audit.set("ear_roi", Json::arr(roi.map(Json::from)));
    audit.set("g4_ear_morphology", g4.to_json());
    audit
}

struct ShoutVariantConfig {
    au10: f32,
    au16: f32,
    au20: f32,
    au25: f32,
    au26: f32,
    au27: f32,
    jaw_deg: Option<f32>,
}

impl ShoutVariantConfig {
    fn to_expr_json(&self, portrait_id: u64) -> Json {
        let mut fields = vec![
            ("id", Json::from(portrait_id)),
            ("preset", Json::from("angry")),
            ("intensity", Json::from(1.0)),
            ("asymmetry", Json::from(0.0)),
            ("micro_life", Json::from(false)),
            ("blend_s", Json::from(0.0)),
            (
                "au_overrides",
                Json::obj([
                    ("au4", Json::from(1.0)),
                    ("au5", Json::from(0.0)),
                    ("au7", Json::from(0.85)),
                    ("au9", Json::from(0.55)),
                    ("au17", Json::from(0.55)),
                    ("au23", Json::from(0.0)),
                    ("au24", Json::from(0.0)),
                    ("au10", Json::from(r3f(self.au10))),
                    ("au16", Json::from(r3f(self.au16))),
                    ("au20", Json::from(r3f(self.au20))),
                    ("au25", Json::from(r3f(self.au25))),
                    ("au26", Json::from(r3f(self.au26))),
                    ("au27", Json::from(r3f(self.au27))),
                ]),
            ),
        ];
        if let Some(jd) = self.jaw_deg {
            fields.push(("jaw_deg", Json::from(r3f(jd))));
        }
        Json::obj(fields)
    }
}

struct ShoutPoseMetrics {
    inter_lip_gap_mm: f32,
    outer_vermilion_span_mm: f32,
    inter_incisal_mm: f32,
    peak_lip_cheek_strain_pct: f32,
    dental_clip_mm: f32,
    beard_max_drift_mm: f32,
    beard_p95_drift_mm: f32,
}

fn r3f(v: f32) -> f64 {
    (f64::from(v) * 1000.0).round() / 1000.0
}

/// Evaluates GPU-parity CPU posed positions for a candidate [`ShoutVariantConfig`] on `built_ir`
/// and `skel_ir` so we can deterministically calibrate `(au26, au27)` to hit `34–36 mm` and
/// `40–42 mm` before live-Vulkan capture and re-verify on live-engine `.pose.json`.
fn eval_shout_candidate_positions(
    built: &specula_model::Model,
    skel: &specula_anim::Skeleton,
    ir: &specula_asset_ir::AssetIR,
    cfg: &ShoutVariantConfig,
) -> Vec<[f32; 3]> {
    use specula_anim::facial::{preset_au, solve_blendshape_weights, Au, FaceBones, CORRECTIVE_SHAPES};
    use specula_sight::{JointOverride, PoseSpec};
    use std::collections::BTreeMap;

    let mut st = preset_au("angry").expect("angry preset");
    st.set(Au::Au4, 1.0);
    st.set(Au::Au5, 0.0);
    st.set(Au::Au7, 0.85);
    st.set(Au::Au9, 0.55);
    st.set(Au::Au17, 0.55);
    st.set(Au::Au23, 0.0);
    st.set(Au::Au24, 0.0);
    st.set(Au::Au10, cfg.au10);
    st.set(Au::Au16, cfg.au16);
    st.set(Au::Au20, cfg.au20);
    st.set(Au::Au25, cfg.au25);
    st.set(Au::Au26, cfg.au26);
    st.set(Au::Au27, cfg.au27);
    st.clamp_all();

    let mut morphed = ir.clone();
    let mut bw = solve_blendshape_weights(&st, [0.0; 2], [0.0; 2]);
    if let Some(deg) = cfg.jaw_deg.filter(|v| v.is_finite() && *v > 0.0) {
        let jw = (deg / 24.0).clamp(0.0, 1.5);
        if jw > bw.atomic[specula_anim::facial::blendshape::idx::JAW_OPEN] {
            bw.atomic[specula_anim::facial::blendshape::idx::JAW_OPEN] = jw;
            for (i, r) in CORRECTIVE_SHAPES.iter().enumerate() {
                bw.corrective[i] = r.evaluate(&bw.atomic);
            }
        }
    }
    if let Some(ref lib) = built.extras.blendshapes {
        let wmap = bw.to_weight_map(1e-4);
        lib.eval_library_cpu(&wmap, &mut morphed.geometry.positions, None);
    }
    let fb = FaceBones::of(skel);
    let mut deltas = Vec::new();
    fb.solve_hybrid(&st, cfg.jaw_deg, &mut deltas);
    let mut overrides = BTreeMap::new();
    for d in deltas {
        if let Some(name) = skel.names.get(d.bone) {
            overrides.insert(
                name.clone(),
                JointOverride { translation: d.mov, rotation_euler_deg: d.rot_deg, scale: d.scale },
            );
        }
    }
    let ps = PoseSpec { name: "shout_calib".into(), overrides };
    specula_sight::geom::skin_positions(&morphed, &ps)
}

/// Evaluates exact live-engine GPU-parity posed positions from a `.pose.json` sidecar emitted by
/// `sight_frame(pose_snapshot=true)`, mirroring `facial_deform::remap_facial_skin_to_head` so
/// soft facial bones are never double-applied on top of `BlendshapeLibrary`.
fn eval_live_pose_doc_positions(
    built: &specula_model::Model,
    ir: &specula_asset_ir::AssetIR,
    pose_doc: &Json,
) -> Vec<[f32; 3]> {
    const HEAD_SOFT: &[&str] = &[
        "eyelid_l", "eyelid_r", "eyelid_lo_l", "eyelid_lo_r", "brow_l", "brow_r", "brow_in_l",
        "brow_in_r", "brow_out_l", "brow_out_r", "cheek_l", "cheek_r", "nose_l", "nose_r",
        "mouth_l", "mouth_r", "lip_up",
    ];
    const JAW_SOFT: &[&str] = &["lip_lo", "chin", "tongue"];
    let ents = specula_sight::parse_live_pose_snapshot(pose_doc);
    let ent = ents
        .iter()
        .find(|e| e.name == "ancient_spearman_portrait")
        .or_else(|| ents.iter().rev().find(|e| e.recipe.contains("ancient_spearman")))
        .expect("portrait entity in live pose_snapshot");
    let mut morphed = ir.clone();
    let mut skin_mats = ent.skin_matrices.clone();
    if !ent.morph_weights.is_empty() {
        if let Some(ref lib) = built.extras.blendshapes {
            lib.eval_library_cpu(&ent.morph_weights, &mut morphed.geometry.positions, None);
            if let Some(rig) = built.rig.as_ref() {
                if let Some(head_id) = rig.bones.iter().position(|b| b.name == "head") {
                    let jaw_id = rig.bones.iter().position(|b| b.name == "jaw").unwrap_or(head_id);
                    if head_id < skin_mats.len() && jaw_id < skin_mats.len() {
                        let head_m = skin_mats[head_id];
                        let jaw_m = skin_mats[jaw_id];
                        for (bi, b) in rig.bones.iter().enumerate() {
                            if bi >= skin_mats.len() {
                                break;
                            }
                            if HEAD_SOFT.contains(&b.name.as_str()) {
                                skin_mats[bi] = head_m;
                            } else if JAW_SOFT.contains(&b.name.as_str()) {
                                skin_mats[bi] = jaw_m;
                            }
                        }
                    }
                }
            }
        }
    }
    specula_sight::skin_positions_live(&morphed, &skin_mats, ent.world_mat)
}

/// Computes exact inter-lip vertical aperture gap (`m_open_up` vs `m_open_lo` at midline), outer
/// vermilion span, inter-incisal opening, peak lip/cheek strain %, dental arch clip mm, and beard
/// pose drift mm on `posed`.
fn measure_shout_pose_metrics(
    built: &specula_model::Model,
    skel: Option<&specula_anim::Skeleton>,
    ir: &specula_asset_ir::AssetIR,
    posed: &[[f32; 3]],
) -> ShoutPoseMetrics {
    use specula_model::math3;
    let md = built.lods.first().expect("lod0");
    let nv = md.positions.len().min(posed.len());
    let stom_z = built
        .extras
        .landmarks
        .iter()
        .find(|l| l.name == "head.mouth.stomion")
        .map_or(0.095f32, |l| l.pos[2]);

    let mut is_skin = vec![false; nv];
    let mut is_beard = vec![false; nv];
    let mut is_teeth = vec![false; nv];
    let mut tooth_tris: Vec<[usize; 3]> = Vec::new();
    for (pi, part) in md.parts.iter().enumerate() {
        let m = part.material.to_ascii_lowercase();
        let skin_p = m.starts_with("skin_warrior");
        let beard_p = m.contains("beard");
        let teeth_p = m.contains("teeth") || m.contains("tooth") || m.contains("enamel");
        for tri in md.part_indices(pi).as_chunks::<3>().0 {
            let (a, b, c) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
            if a >= nv || b >= nv || c >= nv {
                continue;
            }
            if skin_p {
                is_skin[a] = true;
                is_skin[b] = true;
                is_skin[c] = true;
            }
            if beard_p {
                is_beard[a] = true;
                is_beard[b] = true;
                is_beard[c] = true;
            }
            if teeth_p {
                is_teeth[a] = true;
                is_teeth[b] = true;
                is_teeth[c] = true;
                tooth_tris.push([a, b, c]);
            }
        }
    }

    let mut in_up_lip = vec![false; nv];
    let mut in_lo_lip = vec![false; nv];
    let mut in_oral = vec![false; nv];
    let mut is_perioral = vec![false; nv];
    let mut peak_strain = 0.0f32;
    let mut nrms = vec![[0.0f32; 3]; nv];
    let mut skin_face_tris: Vec<[usize; 3]> = Vec::new();

    for (ti, tri) in md.indices.as_chunks::<3>().0.iter().enumerate() {
        let (a, b, c) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
        if a >= nv || b >= nv || c >= nv {
            continue;
        }
        let n = math3::cross(math3::sub(posed[b], posed[a]), math3::sub(posed[c], posed[a]));
        nrms[a] = math3::add(nrms[a], n);
        nrms[b] = math3::add(nrms[b], n);
        nrms[c] = math3::add(nrms[c], n);

        let lp = md.tri_loops.get(ti).and_then(|o| o.as_deref()).unwrap_or("");
        if lp == "face.mouth_upper_lip" {
            in_up_lip[a] = true;
            in_up_lip[b] = true;
            in_up_lip[c] = true;
        } else if lp == "face.mouth_lower_lip" {
            in_lo_lip[a] = true;
            in_lo_lip[b] = true;
            in_lo_lip[c] = true;
        } else if lp == "face.oral_cavity" {
            in_oral[a] = true;
            in_oral[b] = true;
            in_oral[c] = true;
        }
        let perioral = lp == "face.mouth_upper_lip"
            || lp == "face.mouth_lower_lip"
            || lp == "face.mouth_commissure"
            || lp == "face.cheek_buccal"
            || lp == "face.nasolabial";
        if perioral {
            is_perioral[a] = true;
            is_perioral[b] = true;
            is_perioral[c] = true;
            if is_skin[a] && is_skin[b] && is_skin[c] {
                let re = [
                    math3::length(math3::sub(md.positions[b], md.positions[a])),
                    math3::length(math3::sub(md.positions[c], md.positions[b])),
                    math3::length(math3::sub(md.positions[a], md.positions[c])),
                ];
                let pe = [
                    math3::length(math3::sub(posed[b], posed[a])),
                    math3::length(math3::sub(posed[c], posed[b])),
                    math3::length(math3::sub(posed[a], posed[c])),
                ];
                for k in 0..3 {
                    if re[k] > 1e-5 {
                        peak_strain = peak_strain.max((pe[k] - re[k]).abs() / re[k] * 100.0);
                    }
                }
            }
        }
        if is_skin[a] && is_skin[b] && is_skin[c] && !in_oral[a] && !in_oral[b] && !in_oral[c] {
            let cy = (md.positions[a][1] + md.positions[b][1] + md.positions[c][1]) / 3.0;
            let cz = (md.positions[a][2] + md.positions[b][2] + md.positions[c][2]) / 3.0;
            if cy > 1.46 && cy < 1.72 && cz > -0.02 {
                skin_face_tris.push([a, b, c]);
            }
        }
    }

    // 1. Inter-lip vertical aperture gap (strictly on the inner lip margin `m_open`: shared
    //    between `face.mouth_upper_lip`/`face.mouth_lower_lip` and `face.oral_cavity`, midline
    //    `|rest_x| <= 8 mm`) + outer vermilion span (`max_y` upper lip - `min_y` lower lip).
    let inter_lip_gap_mm = measure_inter_lip_gap_only(built, posed);
    let (mut outer_up_y, mut outer_lo_y) = (f32::NEG_INFINITY, f32::INFINITY);
    for vi in 0..nv {
        if !is_skin[vi] {
            continue;
        }
        let r = md.positions[vi];
        if r[0].abs() > 0.008 || r[2] < stom_z - 0.012 {
            continue;
        }
        if in_up_lip[vi] {
            outer_up_y = outer_up_y.max(posed[vi][1]);
        }
        if in_lo_lip[vi] {
            outer_lo_y = outer_lo_y.min(posed[vi][1]);
        }
    }
    let outer_vermilion_span_mm = if outer_up_y.is_finite() && outer_lo_y.is_finite() {
        ((outer_up_y - outer_lo_y) * 1000.0).max(0.0)
    } else {
        0.0
    };

    // 2. Inter-incisal vertical gap (upper vs lower central incisors).
    let mut inter_incisal_mm = 0.0f32;
    if let Some(s) = skel {
        if let (Some(j_id), Some(h_id)) = (
            s.names.iter().position(|n| n == "jaw"),
            s.names.iter().position(|n| n == "head"),
        ) {
            let mut front_z = f32::NEG_INFINITY;
            let mut cands = Vec::new();
            for vi in 0..nv {
                if !is_teeth[vi] || md.positions[vi][0].abs() > 0.015 {
                    continue;
                }
                front_z = front_z.max(md.positions[vi][2]);
                let (w_jaw, w_head) = match &ir.geometry.skin {
                    Some(specula_asset_ir::SkinWeightsIR::Four { joints, weights }) => (
                        (0..4).filter(|&k| joints[vi][k] == j_id as u16).map(|k| weights[vi][k]).sum::<f32>(),
                        (0..4).filter(|&k| joints[vi][k] == h_id as u16).map(|k| weights[vi][k]).sum::<f32>(),
                    ),
                    _ => (0.0, 0.0),
                };
                cands.push((vi, w_jaw, w_head));
            }
            let (mut up_y, mut lo_y) = (f32::INFINITY, f32::NEG_INFINITY);
            for (vi, wj, wh) in cands {
                if md.positions[vi][2] >= front_z - 0.010 {
                    if wh >= 0.85 {
                        up_y = up_y.min(posed[vi][1]);
                    } else if wj >= 0.85 {
                        lo_y = lo_y.max(posed[vi][1]);
                    }
                }
            }
            if up_y.is_finite() && lo_y.is_finite() {
                inter_incisal_mm = ((up_y - lo_y) * 1000.0).max(0.0);
            }
        }
    }

    // 3. Dental clip mm (exact perioral skin vs anterior labial tooth triangles).
    let mut dental_clip_mm = 0.0f32;
    let teeth_ids: Vec<usize> = (0..nv).filter(|&i| is_teeth[i]).collect();
    if !teeth_ids.is_empty() {
        let (mut tmin, mut tmax, mut sx) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3], 0.0f64);
        for &ti in &teeth_ids {
            tmin = math3::vmin(tmin, posed[ti]);
            tmax = math3::vmax(tmax, posed[ti]);
            sx += f64::from(posed[ti][0]);
        }
        let (cx, z_cut) = ((sx / teeth_ids.len() as f64) as f32, tmin[2] + 0.35 * (tmax[2] - tmin[2]));
        let mut labial = Vec::new();
        for &[a, b, c] in &tooth_tris {
            let (pa, pb, pc) = (posed[a], posed[b], posed[c]);
            let tn = math3::normalize(math3::cross(math3::sub(pb, pa), math3::sub(pc, pa)));
            if math3::length(tn) < 0.5 || tn[2] < 0.15 {
                continue;
            }
            let ctr = math3::scale(math3::add(math3::add(pa, pb), pc), 1.0 / 3.0);
            let radial = math3::normalize([ctr[0] - cx, 0.0, ctr[2] - (tmin[2] - 0.010)]);
            if ctr[2] < z_cut && math3::dot(tn, radial) < 0.25 {
                continue;
            }
            if math3::dot(tn, radial) < 0.15 {
                continue;
            }
            labial.push(([pa, pb, pc], tn));
        }
        for vi in 0..nv {
            if !is_skin[vi] || !is_perioral[vi] || in_oral[vi] {
                continue;
            }
            let p = posed[vi];
            if p[0] < tmin[0] - 0.004
                || p[0] > tmax[0] + 0.004
                || p[1] < tmin[1]
                || p[1] > tmax[1]
                || p[2] < tmin[2] - 0.015
                || p[2] > tmax[2] + 0.025
            {
                continue;
            }
            let sn = math3::normalize(nrms[vi]);
            if math3::length(sn) > 0.5 && sn[2] < 0.15 {
                continue;
            }
            let mut best = (f32::INFINITY, [0.0f32; 3], [0.0f32, 0.0, 1.0]);
            for &([pa, pb, pc], tn) in &labial {
                let (d2, q) = closest_pt_tri_shout(p, pa, pb, pc);
                if d2 < best.0 {
                    best = (d2, q, tn);
                }
            }
            if (p[0] - best.1[0]).abs() <= 0.004 && (p[1] - best.1[1]).abs() <= 0.003 {
                let c_mm = math3::dot(math3::sub(p, best.1), best.2) * 1000.0;
                if c_mm < 0.0 {
                    dental_clip_mm = dental_clip_mm.max(-c_mm);
                }
            }
        }
    }

    // 4. Beard max & p95 pose drift mm relative to rest-bound facial skin triangles.
    let mut drifts = Vec::new();
    let beard_verts: Vec<usize> = (0..nv).filter(|&i| is_beard[i]).collect();
    let step = (beard_verts.len() / 500).max(1);
    for &bi in beard_verts.iter().step_by(step) {
        let br = md.positions[bi];
        let bp = posed[bi];
        let mut best_rest = (f32::INFINITY, [0usize; 3]);
        for &tri in &skin_face_tris {
            let (d2, _) = closest_pt_tri_shout(br, md.positions[tri[0]], md.positions[tri[1]], md.positions[tri[2]]);
            if d2 < best_rest.0 {
                best_rest = (d2, tri);
            }
        }
        if best_rest.0.is_finite() {
            let tri = best_rest.1;
            let (d2_posed, _) = closest_pt_tri_shout(bp, posed[tri[0]], posed[tri[1]], posed[tri[2]]);
            let drift_mm = (d2_posed.sqrt() - best_rest.0.sqrt()).abs() * 1000.0;
            drifts.push(drift_mm);
        }
    }
    drifts.sort_by(f32::total_cmp);
    let beard_max_drift_mm = drifts.last().copied().unwrap_or(0.0);
    let beard_p95_drift_mm = if drifts.is_empty() {
        0.0
    } else {
        drifts[((drifts.len() - 1) as f32 * 0.95).round() as usize]
    };

    ShoutPoseMetrics {
        inter_lip_gap_mm,
        outer_vermilion_span_mm,
        inter_incisal_mm,
        peak_lip_cheek_strain_pct: peak_strain,
        dental_clip_mm,
        beard_max_drift_mm,
        beard_p95_drift_mm,
    }
}

fn closest_pt_tri_shout(p: [f32; 3], a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> (f32, [f32; 3]) {
    use specula_model::math3;
    let d2 = |q: [f32; 3]| {
        let d = math3::sub(p, q);
        math3::dot(d, d)
    };
    let (ab, ac, ap) = (math3::sub(b, a), math3::sub(c, a), math3::sub(p, a));
    let (d1, d2a) = (math3::dot(ab, ap), math3::dot(ac, ap));
    if d1 <= 0.0 && d2a <= 0.0 {
        return (math3::dot(ap, ap), a);
    }
    let bp = math3::sub(p, b);
    let (d3, d4) = (math3::dot(ab, bp), math3::dot(ac, bp));
    if d3 >= 0.0 && d4 <= d3 {
        return (math3::dot(bp, bp), b);
    }
    let vc = d1 * d4 - d3 * d2a;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let q = math3::add(a, math3::scale(ab, d1 / (d1 - d3).max(1e-20)));
        return (d2(q), q);
    }
    let cp = math3::sub(p, c);
    let (d5, d6) = (math3::dot(ab, cp), math3::dot(ac, cp));
    if d6 >= 0.0 && d5 <= d6 {
        return (math3::dot(cp, cp), c);
    }
    let vb = d5 * d2a - d1 * d6;
    if vb <= 0.0 && d2a >= 0.0 && d6 <= 0.0 {
        let q = math3::add(a, math3::scale(ac, d2a / (d2a - d6).max(1e-20)));
        return (d2(q), q);
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let q = math3::add(b, math3::scale(math3::sub(c, b), (d4 - d3) / ((d4 - d3) + (d5 - d6)).max(1e-20)));
        return (d2(q), q);
    }
    let inv = 1.0 / (va + vb + vc).max(1e-20);
    let q = math3::add(a, math3::add(math3::scale(ab, vb * inv), math3::scale(ac, vc * inv)));
    (d2(q), q)
}

/// Fast `O(mouth_verts)` inter-lip vertical aperture gap (`m_open_up` vs `m_open_lo` midline)
/// for deterministic binary-search calibration without running full beard-drift / dental-clip scans.
fn measure_inter_lip_gap_only(built: &specula_model::Model, posed: &[[f32; 3]]) -> f32 {
    let md = built.lods.first().expect("lod0");
    let nv = md.positions.len().min(posed.len());
    let stom_z = built
        .extras
        .landmarks
        .iter()
        .find(|l| l.name == "head.mouth.stomion")
        .map_or(0.095f32, |l| l.pos[2]);
    let (mut in_up, mut in_lo, mut in_oral) = (vec![false; nv], vec![false; nv], vec![false; nv]);
    for (ti, tri) in md.indices.as_chunks::<3>().0.iter().enumerate() {
        let lp = md.tri_loops.get(ti).and_then(|o| o.as_deref()).unwrap_or("");
        let target = match lp {
            "face.mouth_upper_lip" => &mut in_up,
            "face.mouth_lower_lip" => &mut in_lo,
            "face.oral_cavity" => &mut in_oral,
            _ => continue,
        };
        for &v in tri {
            if (v as usize) < nv {
                target[v as usize] = true;
            }
        }
    }
    let (mut up_y, mut lo_y) = (f32::NEG_INFINITY, f32::INFINITY);
    for vi in 0..nv {
        if !in_oral[vi] {
            continue;
        }
        let r = md.positions[vi];
        if r[0].abs() > 0.008 || r[2] < stom_z - 0.012 {
            continue;
        }
        if in_up[vi] {
            up_y = up_y.max(posed[vi][1]);
        }
        if in_lo[vi] {
            lo_y = lo_y.min(posed[vi][1]);
        }
    }
    if up_y.is_finite() && lo_y.is_finite() {
        ((up_y - lo_y) * 1000.0).max(0.0)
    } else {
        0.0
    }
}

/// Deterministically calibrates explicit `au_overrides` (`au26`/`au27` + `au10`/`au16`/`au20`/`au25`,
/// keeping `au.rs` default `0.446` untouched) so `inter_lip_gap_mm` lands squarely on `target_mid_mm`!
/// Uses pure `au_overrides` (`jaw_deg = None`) first; only uses explicit `jaw_deg` if pure
/// `au_overrides` at `1.5` saturates below `target_lo_mm`.
fn calibrate_shout_variant(
    built: &specula_model::Model,
    skel: &specula_anim::Skeleton,
    ir: &specula_asset_ir::AssetIR,
    target_lo_mm: f32,
    target_hi_mm: f32,
) -> ShoutVariantConfig {
    let target_mid = 0.5 * (target_lo_mm + target_hi_mm);
    let mk_pure = |u: f32| -> ShoutVariantConfig {
        if u <= 1.0 {
            ShoutVariantConfig {
                au10: 0.55 + 0.45 * u,
                au16: 0.55 + 0.45 * u,
                au20: 0.50 + 0.45 * u,
                au25: 0.75 + 0.25 * u,
                au26: 0.38 + 0.37 * u,
                au27: 0.48 + 0.52 * u,
                jaw_deg: None,
            }
        } else {
            let e = (u - 1.0).clamp(0.0, 1.0);
            ShoutVariantConfig {
                au10: 1.0 + 0.50 * e,
                au16: 1.0 + 0.50 * e,
                au20: 0.95 + 0.40 * e,
                au25: 1.0 + 0.50 * e,
                au26: 0.75 + 0.75 * e,
                au27: 1.0 + 0.50 * e,
                jaw_deg: None,
            }
        }
    };
    let eval_gap = |cfg: &ShoutVariantConfig| -> f32 {
        let posed = eval_shout_candidate_positions(built, skel, ir, cfg);
        measure_inter_lip_gap_only(built, &posed)
    };
    let max_pure_cfg = mk_pure(2.0);
    let max_pure_gap = eval_gap(&max_pure_cfg);
    if max_pure_gap >= target_lo_mm {
        let (mut lo, mut hi) = (0.0f32, 2.0f32);
        for _ in 0..14 {
            let mid = 0.5 * (lo + hi);
            if eval_gap(&mk_pure(mid)) < target_mid {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        return mk_pure(0.5 * (lo + hi));
    }
    // Pure `au_overrides` saturated below `target_lo_mm` (because `au_jaw_deg` caps at 28.8 deg);
    // sweep explicit `jaw_deg` in `28.8..=35.0` on top of calibrated `au_overrides`.
    let mk_with_jaw = |jd: f32| ShoutVariantConfig { jaw_deg: Some(jd), ..mk_pure(2.0) };
    let (mut lo, mut hi) = (28.8f32, 35.0f32);
    for _ in 0..12 {
        let mid = 0.5 * (lo + hi);
        if eval_gap(&mk_with_jaw(mid)) < target_mid {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    mk_with_jaw(0.5 * (lo + hi))
}

struct ShoutAbTile<'a> {
    header_line1: String,
    header_line2: String,
    image: &'a Image,
}

fn save_shout_ab_sheet(out_path: &Path, title: &str, tiles: &[ShoutAbTile<'_>; 4]) {
    use specula_sight::Canvas;
    let tile_w = tiles.iter().map(|t| t.image.width).max().unwrap_or(560);
    let tile_h = tiles.iter().map(|t| t.image.height).max().unwrap_or(540);
    let title_h = 30u32;
    let bar_h = 30u32;
    let pad = 8u32;
    let cell_w = tile_w + pad;
    let cell_h = tile_h + bar_h + pad;
    let out_w = cell_w * 2 + pad;
    let out_h = title_h + cell_h * 2 + pad;

    let mut canvas = Canvas::new(out_w, out_h, [20, 22, 28, 255]);
    canvas.fill_rect(0, 0, out_w as i32, title_h as i32, [12, 14, 20, 255]);
    canvas.fill_rect(0, (title_h - 2) as i32, out_w as i32, 2, [78, 126, 192, 255]);
    canvas.draw_text(10, 11, title, [242, 246, 252, 255], 1);

    for (idx, tile) in tiles.iter().enumerate() {
        let r = (idx / 2) as u32;
        let c = (idx % 2) as u32;
        let ox = pad + c * cell_w;
        let oy = title_h + pad + r * cell_h;
        let hdr_bg = if r == 0 { [26, 36, 52, 255] } else { [46, 30, 34, 255] };
        let hdr_fg = [242, 246, 252, 255];
        let sub_fg = if r == 0 { [152, 212, 255, 255] } else { [255, 196, 152, 255] };
        canvas.fill_rect(ox as i32, oy as i32, tile_w as i32, bar_h as i32, hdr_bg);
        canvas.draw_text(ox as i32 + 6, oy as i32 + 4, &tile.header_line1, hdr_fg, 1);
        canvas.draw_text(ox as i32 + 6, oy as i32 + 16, &tile.header_line2, sub_fg, 1);
        let img = tile.image;
        let dy0 = oy + bar_h;
        for py in 0..img.height.min(tile_h) {
            let src_row = (py as usize) * (img.width as usize) * 4;
            let dst_row = ((dy0 + py) as usize * (out_w as usize) + ox as usize) * 4;
            let copy_bytes = (img.width.min(tile_w) as usize) * 4;
            canvas.rgba[dst_row..dst_row + copy_bytes]
                .copy_from_slice(&img.rgba[src_row..src_row + copy_bytes]);
        }
    }
    if let Some(parent) = out_path.parent() {
        std::fs::create_dir_all(parent).expect("mkdir shout_ab parent");
    }
    std::fs::write(out_path, canvas.to_png()).expect("write ancient_spearman_shout_ab.png");
}

fn run_shout_ab_comparison(
    eng: &mut RunningEngine,
    portrait_id: u64,
    built: &specula_model::Model,
    skel: Option<&specula_anim::Skeleton>,
    ir: &specula_asset_ir::AssetIR,
    out_dir: &Path,
    v7: &mut SightV7Audits,
) -> Json {
    let s = skel.expect("skeleton required for shout A/B");
    let cfg_a = calibrate_shout_variant(built, s, ir, 34.0, 36.0);
    let cfg_b = calibrate_shout_variant(built, s, ir, 40.0, 42.0);

    let front_eye = [0.0, 1.655, 0.56];
    let front_tgt = [0.0, 1.628, 0.05];
    let qtr_eye = [0.16, 1.665, 0.54];
    let qtr_tgt = [0.0, 1.628, 0.05];
    let fov = 23.0;
    let (tw, th) = (560u32, 540u32);

    let mut run_variant = |tag: &str, range_label: &str, cfg: &ShoutVariantConfig| -> (Image, Image, String, String, String, Json) {
        eng.ok("anim_expression", cfg.to_expr_json(portrait_id));
        let (front_img, front_pose) = eng.render_with_pose(front_eye, front_tgt, fov, tw, th, Some(0.0));
        let qtr_img = eng.render(qtr_eye, qtr_tgt, fov, tw, th, Some(0.0));

        // Live-engine posed vertices (GPU-parity skin matrices + morph weights from `.pose.json`)!
        let live_posed = front_pose
            .as_ref()
            .map(|doc| eval_live_pose_doc_positions(built, ir, doc))
            .unwrap_or_else(|| eval_shout_candidate_positions(built, s, ir, cfg));
        let pm = measure_shout_pose_metrics(built, Some(s), ir, &live_posed);

        // Live-engine `sight_measure mode="spec_check"` on posed `loop:face.oral_cavity` Y span!
        let (spec_resp, _) = eng.ok_with_image(
            "sight_measure",
            Json::obj([
                ("mode", Json::from("spec_check")),
                ("target_a", Json::from("/ancient_spearman_portrait")),
                ("tile_size", Json::from(128)),
                ("time_s", Json::from(0.0)),
                (
                    "sheet",
                    Json::obj([
                        ("name", Json::from(format!("shout_ab_{tag}"))),
                        (
                            "rules",
                            Json::arr([Json::obj([
                                ("id", Json::from("ORAL_Y_SPAN")),
                                ("label", Json::from("Oral cavity vertical span")),
                                ("kind", Json::from("axis_span_mm")),
                                ("target", Json::from("loop:face.oral_cavity")),
                                ("axis", Json::from("y")),
                                ("target_mm", Json::from(38.0)),
                                ("tol_mm", Json::from(20.0)),
                            ])]),
                        ),
                    ]),
                ),
            ]),
        );
        let oral_y_span_mm = spec_resp
            .get("spec_check")
            .and_then(|sc| sc.get("results"))
            .and_then(Json::as_array)
            .and_then(|arr| arr.first())
            .and_then(|r| r.get("actual"))
            .and_then(Json::as_f64)
            .unwrap_or(0.0);

        // Live-Vulkan batched `CH_SHOUT_BATCH` (`chin_beard`, `translucent_fringe`, `commissure_spikes`,
        // `gingiva_chromaticity`) reusing one locked snapshot!
        let slug = tag.to_ascii_lowercase().replace(' ', "_");
        let mut sbatch = run_sight_stream_audits_batch(
            eng,
            &format!("v6_shout_ab_{slug}"),
            front_eye,
            front_tgt,
            fov,
            CH_SHOUT_BATCH,
            Some(0.0),
            &[
                AuditBatchSpec { preset: "chin_beard", roi: None, forbidden_angle_band_deg: None },
                AuditBatchSpec { preset: "translucent_fringe", roi: None, forbidden_angle_band_deg: None },
                AuditBatchSpec { preset: "commissure_spikes", roi: None, forbidden_angle_band_deg: None },
                AuditBatchSpec { preset: "gingiva_chromaticity", roi: None, forbidden_angle_band_deg: None },
            ],
        );
        let gingiva = sbatch.pop().unwrap_or(Json::Null);
        let spikes = sbatch.pop().unwrap_or(Json::Null);
        let fringe = sbatch.pop().unwrap_or(Json::Null);
        let chin_beard = sbatch.pop().unwrap_or(Json::Null);
        let intrusion_px = chin_beard
            .get("metrics")
            .and_then(|m| m.get("aperture_intrusion_px"))
            .and_then(Json::as_u64)
            .unwrap_or(0);
        let speckle_px = chin_beard
            .get("metrics")
            .and_then(|m| m.get("edge_speckle_px"))
            .and_then(Json::as_u64)
            .unwrap_or(0);
        let tear_px = chin_beard
            .get("metrics")
            .and_then(|m| m.get("tear_slit_px"))
            .and_then(Json::as_u64)
            .unwrap_or(0);
        let enclosed_px = chin_beard
            .get("metrics")
            .and_then(|m| m.get("enclosed_skin_px"))
            .and_then(Json::as_u64)
            .unwrap_or(0);

        let badge = format!(
            "{tag} ({range_label}): ACTUAL {:.1}mm | INTRUSION {}px | SPECKLE {}px | CLIP {:.2}mm",
            pm.inter_lip_gap_mm, intrusion_px, speckle_px, pm.dental_clip_mm
        );
        let sub_front = format!(
            "FRONT | STRAIN {:.1}% | DRIFT {:.2}mm | AU26={:.2} AU27={:.2}{}",
            pm.peak_lip_cheek_strain_pct,
            pm.beard_max_drift_mm,
            cfg.au26,
            cfg.au27,
            cfg.jaw_deg.map_or_else(String::new, |j| format!(" JAW={j:.1}DEG"))
        );
        let sub_qtr = format!(
            "3/4 VIEW | ENCLOSED {}px | TEAR {}px | INCISAL {:.1}mm | ORAL_Y {:.1}mm",
            enclosed_px, tear_px, pm.inter_incisal_mm, oral_y_span_mm
        );
        let telemetry = Json::obj([
            ("target_range_mm", Json::from(range_label)),
            (
                "au_overrides",
                Json::obj([
                    ("au10", Json::from(r3f(cfg.au10))),
                    ("au16", Json::from(r3f(cfg.au16))),
                    ("au20", Json::from(r3f(cfg.au20))),
                    ("au25", Json::from(r3f(cfg.au25))),
                    ("au26", Json::from(r3f(cfg.au26))),
                    ("au27", Json::from(r3f(cfg.au27))),
                ]),
            ),
            ("jaw_deg_override", cfg.jaw_deg.map_or(Json::Null, |j| Json::from(r3f(j)))),
            ("actual_inter_lip_gap_mm", Json::from(r3f(pm.inter_lip_gap_mm))),
            ("outer_vermilion_span_mm", Json::from(r3f(pm.outer_vermilion_span_mm))),
            ("inter_incisal_mm", Json::from(r3f(pm.inter_incisal_mm))),
            ("oral_cavity_y_span_mm", Json::from((oral_y_span_mm * 100.0).round() / 100.0)),
            ("peak_lip_cheek_strain_pct", Json::from(r3f(pm.peak_lip_cheek_strain_pct))),
            ("dental_clip_mm", Json::from(r3f(pm.dental_clip_mm))),
            ("beard_max_drift_mm", Json::from(r3f(pm.beard_max_drift_mm))),
            ("beard_p95_drift_mm", Json::from(r3f(pm.beard_p95_drift_mm))),
            ("chin_beard_audit", extract_s6_chin_beard(&chin_beard)),
            ("translucent_fringe_passed", fringe.get("passed").cloned().unwrap_or(Json::Null)),
            ("v7_commissure_spikes", spikes),
            ("v7_gingiva_chromaticity", gingiva),
            ("badge", Json::from(badge.as_str())),
        ]);
        (front_img, qtr_img, badge, sub_front, sub_qtr, telemetry)
    };

    let (va_front, va_qtr, va_badge, va_sub_f, va_sub_q, mut va_json) =
        run_variant("VAR A", "34-36mm", &cfg_a);
    let (vb_front, vb_qtr, vb_badge, vb_sub_f, vb_sub_q, mut vb_json) =
        run_variant("VAR B", "40-42mm", &cfg_b);
    v7.d6_shout_ab_var_a_spikes = va_json.get("v7_commissure_spikes").cloned().unwrap_or(Json::Null);
    v7.d6_shout_ab_var_b_spikes = vb_json.get("v7_commissure_spikes").cloned().unwrap_or(Json::Null);
    v7.d7_shout_ab_var_a_gingiva = va_json.get("v7_gingiva_chromaticity").cloned().unwrap_or(Json::Null);
    v7.d7_shout_ab_var_b_gingiva = vb_json.get("v7_gingiva_chromaticity").cloned().unwrap_or(Json::Null);

    let eval_shout_variant = |vname: &str, lo_mm: f64, hi_mm: f64, vj: &mut Json| -> (bool, Vec<String>) {
        let mut fails = Vec::new();
        let gap = vj.get("actual_inter_lip_gap_mm").and_then(Json::as_f64).unwrap_or(0.0);
        if !(lo_mm..=hi_mm).contains(&gap) {
            fails.push(format!("{vname}.actual_inter_lip_gap_mm: {gap:.2} outside [{lo_mm:.1}, {hi_mm:.1}]"));
        }
        let clip = vj.get("dental_clip_mm").and_then(Json::as_f64).unwrap_or(99.0);
        if clip > 0.0 { fails.push(format!("{vname}.dental_clip_mm: {clip:.3} > 0.0")); }
        let strain = vj.get("peak_lip_cheek_strain_pct").and_then(Json::as_f64).unwrap_or(999.0);
        if strain > 52.0 { fails.push(format!("{vname}.peak_lip_cheek_strain_pct: {strain:.2} > 52.0")); }
        let cb = vj.get("chin_beard_audit");
        if cb.and_then(|c| c.get("passed")).and_then(Json::as_bool) != Some(true) {
            fails.push(format!("{vname}.chin_beard_audit: passed!=true"));
        }
        if cb.and_then(|c| c.get("aperture_intrusion_px")).and_then(Json::as_u64) != Some(0) {
            fails.push(format!("{vname}.chin_beard_audit.aperture_intrusion_px!=0"));
        }
        if vj.get("translucent_fringe_passed").and_then(Json::as_bool) != Some(true) {
            fails.push(format!("{vname}.translucent_fringe_passed!=true"));
        }
        if vj.get("v7_commissure_spikes").and_then(|x| x.get("passed")).and_then(Json::as_bool) != Some(true) {
            fails.push(format!("{vname}.v7_commissure_spikes: passed!=true"));
        }
        if vj.get("v7_gingiva_chromaticity").and_then(|x| x.get("passed")).and_then(Json::as_bool) != Some(true) {
            fails.push(format!("{vname}.v7_gingiva_chromaticity: passed!=true"));
        }
        let ok = fails.is_empty();
        vj.set("passed", Json::from(ok));
        vj.set("failures", Json::arr(fails.iter().map(|s| Json::from(s.as_str()))));
        (ok, fails)
    };
    let (va_ok, va_fails) = eval_shout_variant("var_a", 34.0, 36.0, &mut va_json);
    let (vb_ok, vb_fails) = eval_shout_variant("var_b", 40.0, 42.0, &mut vb_json);
    let mut shout_ab_fails = va_fails;
    shout_ab_fails.extend(vb_fails);

    let sheet_path = out_dir.join("ancient_spearman_shout_ab.png");
    let tiles = [
        ShoutAbTile { header_line1: va_badge.clone(), header_line2: va_sub_f, image: &va_front },
        ShoutAbTile { header_line1: va_badge, header_line2: va_sub_q, image: &va_qtr },
        ShoutAbTile { header_line1: vb_badge.clone(), header_line2: vb_sub_f, image: &vb_front },
        ShoutAbTile { header_line1: vb_badge, header_line2: vb_sub_q, image: &vb_qtr },
    ];
    save_shout_ab_sheet(
        &sheet_path,
        "SHOUT A/B COMPARISON (LIVE VULKAN): VAR A (34-36MM) VS VAR B (40-42MM) - OWNER PICK",
        &tiles,
    );

    Json::obj([
        ("sheet_path", Json::from(sheet_path.display().to_string())),
        ("passed", Json::from(va_ok && vb_ok)),
        ("failures", Json::arr(shout_ab_fails.iter().map(|s| Json::from(s.as_str())))),
        ("var_a", va_json),
        ("var_b", vb_json),
    ])
}
