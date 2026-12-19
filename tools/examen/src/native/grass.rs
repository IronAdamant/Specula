//! `grass_check`: live check of Sepulcra's real grass blades on the slab, swaying, drawn and
//! counted, ported from `scripts/grass_check.py`.
//!
//! Launches Sepulcra windowed on the integrated adapter, waits for `/slab/grass` patches to build,
//! checks patch counts/origins/recipes, captures `slab`, `close` and `graveyard` views (verifying
//! `visible_px` from the ID buffer), checks wind sway and determinism between `t=10.0` and
//! `t=11.3` with a diff mask PNG, measures ABAB GPU cost (`perf_capture`, 240 frames each) against
//! `GRASS_GPU_MEAN_MS` (1.0 ms) and `GRASS_GPU_P95_MS` (1.5 ms), checks no
//! `sight.packet_inconsistent` incidents, and asserts zero validation errors at shutdown.

use std::collections::BTreeSet;
use std::path::Path;
use std::time::Duration;

use specula_core::deflate::Level;
use specula_core::{png, Json};

use super::mcp::{exe_path, remove_tree, Mcp, ProcEngine, Tally};
use super::{at, text, Cx};

const ADAPTER: &str = "integrated";
const GRASS_GPU_MEAN_MS: f64 = 1.0;
const GRASS_GPU_P95_MS: f64 = 1.5;
const CAPTURE_FRAMES: u64 = 240;

fn empty_obj() -> Json {
    Json::obj([] as [(&str, Json); 0])
}

fn num_arr(values: &[f64]) -> Json {
    Json::arr(values.iter().map(|&v| Json::Num(v)))
}

fn round_n(v: f64, places: i32) -> f64 {
    let f = 10_f64.powi(places);
    (v * f).round() / f
}

fn write_json(path: &Path, val: &Json) -> Result<(), String> {
    std::fs::write(path, val.to_pretty()).map_err(|e| format!("{}: {e}", path.display()))
}

fn read_vec3(val: Option<&Json>) -> [f64; 3] {
    val.and_then(Json::as_array)
        .filter(|a| a.len() >= 3)
        .map(|a| {
            [
                a[0].as_f64().unwrap_or(0.0),
                a[1].as_f64().unwrap_or(0.0),
                a[2].as_f64().unwrap_or(0.0),
            ]
        })
        .unwrap_or([0.0, 0.0, 0.0])
}

fn read_box(val: Option<&Json>) -> Option<[f64; 4]> {
    let a = val?.as_array()?;
    if a.len() < 4 {
        return None;
    }
    Some([
        a[0].as_f64()?,
        a[1].as_f64()?,
        a[2].as_f64()?,
        a[3].as_f64()?,
    ])
}

fn in_grass(x: f64, y: f64, boxes: &[[f64; 4]]) -> bool {
    boxes
        .iter()
        .any(|b| b[0] <= x && x < b[0] + b[2] && b[1] <= y && y < b[1] + b[3])
}

fn wind_diff_stats(
    w: u32,
    h: u32,
    p1: &[u8],
    p2: &[u8],
    p3: &[u8],
    boxes: &[[f64; 4]],
) -> Result<(u64, u64, u64, Vec<u8>), String> {
    let expected = w as usize * h as usize * 4;
    if p1.len() != expected || p2.len() != expected || p3.len() != expected {
        return Err(format!(
            "wind diff PNG size mismatch: expected {expected}, got ({}, {}, {})",
            p1.len(),
            p2.len(),
            p3.len()
        ));
    }
    let mut moved = 0u64;
    let mut outside = 0u64;
    let mut same = 0u64;
    let mut mask = vec![0u8; expected];
    let wd = w as usize;
    for px in 0..(wd * h as usize) {
        let i = px * 4;
        let max_d = (0..3)
            .map(|k| p1[i + k].abs_diff(p2[i + k]))
            .max()
            .unwrap_or(0);
        if max_d > 6 {
            moved += 1;
            let grass = in_grass((px % wd) as f64, (px / wd) as f64, boxes);
            if !grass {
                outside += 1;
            }
            let c = if grass {
                [255, 255, 255, 255]
            } else {
                [255, 40, 40, 255]
            };
            mask[i..i + 4].copy_from_slice(&c);
        } else {
            mask[i + 3] = 255;
        }
        if p1[i..i + 3] != p3[i..i + 3] {
            same += 1;
        }
    }
    Ok((moved, outside, same, mask))
}

fn collect_grass_boxes(packets: &[&Json]) -> Vec<[f64; 4]> {
    let mut boxes = Vec::new();
    for f in packets {
        if let Some(subs) = f.get("subjects").and_then(Json::as_array) {
            for sub in subs {
                if text(sub, "path").is_some_and(|p| p.starts_with("/slab/grass")) {
                    if let Some(b) = read_box(sub.get("screen_box_exact").or_else(|| sub.get("screen_box"))) {
                        boxes.push(b);
                    }
                }
            }
        }
    }
    boxes
}

fn is_truthy_recipe(val: Option<&Json>) -> bool {
    match val {
        Some(Json::Null) | None => false,
        Some(Json::Str(s)) => !s.is_empty(),
        Some(Json::Bool(b)) => *b,
        _ => true,
    }
}

fn capture_perf(m: &mut Mcp, label: &str) -> Result<Json, String> {
    let cap = m.json(
        "perf_capture",
        Json::obj([
            ("frames", Json::Num(CAPTURE_FRAMES as f64)),
            ("trace", Json::Bool(false)),
            ("label", Json::from(label)),
        ]),
    )?;
    let tris = match cap.get("triangles") {
        Some(t @ Json::Obj(_)) => t.get("mean").cloned().unwrap_or(Json::Null),
        Some(t) => t.clone(),
        None => Json::Null,
    };
    Ok(Json::obj([
        ("frames", cap.get("frames").cloned().unwrap_or(Json::Null)),
        ("gpu_mean", at(&cap, "gpu_ms.mean").cloned().unwrap_or(Json::Null)),
        ("gpu_p95", at(&cap, "gpu_ms.p95").cloned().unwrap_or(Json::Null)),
        ("scene_mean", at(&cap, "gpu_passes_ms.scene.mean").cloned().unwrap_or(Json::Null)),
        ("shadow_mean", at(&cap, "gpu_passes_ms.shadow.mean").cloned().unwrap_or(Json::Null)),
        ("triangles", tris),
    ]))
}

fn avg_key(runs: &[Json], key: &str) -> Option<f64> {
    let vals: Vec<f64> = runs
        .iter()
        .filter_map(|r| r.get(key).and_then(Json::as_f64))
        .collect();
    if vals.is_empty() {
        None
    } else {
        Some(round_n(vals.iter().sum::<f64>() / vals.len() as f64, 3))
    }
}

fn frame_view(eye: [f64; 3], target: [f64; 3], fov_y_deg: f64, time_s: f64) -> Json {
    Json::obj([
        ("width", Json::Num(1280.0)),
        ("height", Json::Num(720.0)),
        ("time_s", Json::Num(time_s)),
        ("eye", num_arr(&eye)),
        ("target", num_arr(&target)),
        ("fov_y_deg", Json::Num(fov_y_deg)),
    ])
}

pub fn grass_check(cx: &mut Cx) -> Result<String, String> {
    let exe = exe_path("sepulcra", true);
    if !exe.is_file() {
        return Err(format!("{} not found (cargo build --release -p sepulcra-app)", exe.display()));
    }
    let out = cx.out.clone();
    let caps_dir = out.join("captures");
    let trace_dir = out.join("trace");
    remove_tree(&caps_dir)?;
    remove_tree(&trace_dir)?;
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let caps_s = caps_dir.to_string_lossy().into_owned();
    let trace_s = trace_dir.to_string_lossy().into_owned();
    let args = [
        "--adapter",
        ADAPTER,
        "--size",
        "1280x720",
        "--captures",
        &caps_s,
        "--trace",
        &trace_s,
        "--",
        "--seed",
        "7",
        "--mute",
        "--title",
        "off",
        "--intro",
        "off",
    ];

    let port = cx.port;
    let mut t = Tally::new(cx);
    let mut report = Json::obj([] as [(&str, Json); 0]);
    let ve;
    {
        let mut eng = ProcEngine::start(&exe, port, &out.join("engine.log"), &args, &out)?;
        let res = (|| -> Result<(), String> {
            let mut m = eng.mcp("grass-check")?;
            m.hello("grass-check", "builder", None)?;
            let gpu_name = at(&m.json("engine_info", empty_obj())?, "gpu.name")
                .and_then(Json::as_str)
                .unwrap_or("")
                .to_owned();
            report.set("gpu", Json::from(gpu_name.as_str()));
            t.cx.say(format!("gpu: {gpu_name}"));

            let mut patches = Vec::new();
            for _ in 0..240 {
                let page = m.json(
                    "world_query",
                    Json::obj([
                        ("path_prefix", Json::from("/slab/grass")),
                        (
                            "fields",
                            Json::arr([
                                Json::from("name"),
                                Json::from("path"),
                                Json::from("model_state"),
                                Json::from("recipe"),
                                Json::from("world_position"),
                            ]),
                        ),
                        ("limit", Json::Num(200.0)),
                    ]),
                )?;
                patches = page
                    .get("items")
                    .and_then(Json::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter(|i| is_truthy_recipe(i.get("recipe")))
                            .cloned()
                            .collect()
                    })
                    .unwrap_or_default();
                if !patches.is_empty()
                    && patches
                        .iter()
                        .all(|p| text(p, "model_state") == Some("ready"))
                {
                    break;
                }
                std::thread::sleep(Duration::from_millis(500));
            }
            report.set("patches", Json::Num(patches.len() as f64));
            t.check(
                patches.len() >= 20,
                format!("the slab has grass patches ({})", patches.len()),
            );
            t.check(
                patches.iter().all(|p| text(p, "model_state") == Some("ready")),
                "every patch built",
            );
            t.check(
                patches.iter().all(|p| {
                    p.get("recipe")
                        .is_some_and(|r| r.to_string().contains("grass_patch"))
                }),
                "all from grass_patch",
            );

            let mut height_set = BTreeSet::new();
            let mut graveyard = Vec::new();
            let mut rock = Vec::new();
            for p in &patches {
                let pos = read_vec3(p.get("world_position"));
                let y = pos[1];
                height_set.insert(format!("{:.2}", round_n(y, 2)));
                if (y - 0.12).abs() < 0.01 {
                    graveyard.push(pos);
                } else if (0.44..=0.66).contains(&y) {
                    rock.push(pos);
                }
            }
            report.set("patches_graveyard", Json::Num(graveyard.len() as f64));
            report.set("patches_rock", Json::Num(rock.len() as f64));
            let hs: Vec<&str> = height_set.iter().map(String::as_str).take(8).collect();
            t.check(
                graveyard.len() + rock.len() == patches.len(),
                format!("every patch is on the graveyard or the raised rock, none on a lane (heights {hs:?})"),
            );
            t.check(
                graveyard.len() >= 4,
                format!("the graveyard has grass ({} patches)", graveyard.len()),
            );
            t.check(
                rock.len() >= 10,
                format!("the rock's edges have grass ({} patches)", rock.len()),
            );

            let at_pos = rock.first().copied().unwrap_or([0.0, 0.0, 0.0]);
            let gat_pos = graveyard.first().copied().unwrap_or([0.0, 0.0, 0.0]);
            let close_eye = [at_pos[0] + 2.2, at_pos[1] + 1.4, at_pos[2] + 2.6];
            let close_tgt = [at_pos[0], at_pos[1] + 0.25, at_pos[2]];
            type ViewSpec<'a> = (&'a str, [f64; 3], [f64; 3], f64, u64);
            let views: [ViewSpec<'_>; 3] = [
                ("slab", [0.0, 42.0, 34.0], [0.0, 0.0, 0.0], 40.0, 500),
                ("close", close_eye, close_tgt, 45.0, 5000),
                (
                    "graveyard",
                    [gat_pos[0] + 2.4, gat_pos[1] + 2.2, gat_pos[2] + 3.0],
                    [gat_pos[0], gat_pos[1] + 0.2, gat_pos[2]],
                    50.0,
                    5000,
                ),
            ];
            for (name, eye, tgt, fov, min_px) in views {
                let (png_bytes, f) = m.frame_bytes(frame_view(eye, tgt, fov, 10.0))?;
                std::fs::write(out.join(format!("{name}.png")), png_bytes)
                    .map_err(|e| format!("{name}.png: {e}"))?;
                write_json(&out.join(format!("{name}.json")), &f)?;
                let grass_subs: Vec<&Json> = f
                    .get("subjects")
                    .and_then(Json::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter(|s| text(s, "path").is_some_and(|p| p.starts_with("/slab/grass")))
                            .collect()
                    })
                    .unwrap_or_default();
                let px: u64 = grass_subs
                    .iter()
                    .map(|s| s.get("visible_px").and_then(Json::as_u64).unwrap_or(0))
                    .sum();
                report.set(format!("{name}_grass_px"), Json::Num(px as f64));
                t.check(
                    px > min_px,
                    format!(
                        "{name}: grass is drawn ({} patches in the packet, {px} visible px from the ID buffer)",
                        grass_subs.len()
                    ),
                );
            }

            // Wind sway and determinism at t=10.0 vs t=11.3 vs t=10.0.
            let (b1, w1) = m.frame_bytes(frame_view(close_eye, close_tgt, 45.0, 10.0))?;
            let (b2, w2) = m.frame_bytes(frame_view(close_eye, close_tgt, 45.0, 11.3))?;
            let (b3, _) = m.frame_bytes(frame_view(close_eye, close_tgt, 45.0, 10.0))?;
            let img1 = png::decode(&b1).map_err(|e| format!("decode w1: {e}"))?;
            let img2 = png::decode(&b2).map_err(|e| format!("decode w2: {e}"))?;
            let img3 = png::decode(&b3).map_err(|e| format!("decode w3: {e}"))?;
            let boxes = collect_grass_boxes(&[&w1, &w2]);
            let (moved, outside, same, mask) =
                wind_diff_stats(img1.width, img1.height, &img1.rgba, &img2.rgba, &img3.rgba, &boxes)?;
            std::fs::write(out.join("close_t11_3.png"), &b2)
                .map_err(|e| format!("close_t11_3.png: {e}"))?;
            let diff_png = png::encode_rgba8(img1.width, img1.height, &mask, Level::Fast);
            std::fs::write(out.join("close_wind_diff.png"), diff_png)
                .map_err(|e| format!("close_wind_diff.png: {e}"))?;
            report.set("wind_moved_px", Json::Num(moved as f64));
            report.set("wind_moved_outside_grass_px", Json::Num(outside as f64));
            t.check(
                moved > 300,
                format!("the grass sways between t=10 and t=11.3 ({moved} pixels differ; close_wind_diff.png: white inside the grass's boxes, red outside)"),
            );
            t.check(
                outside <= moved / 10,
                format!("what moved is the grass ({outside} of {moved} changed pixels lie outside its screen boxes: its shadow)"),
            );
            t.check(same == 0, format!("deterministic ({same} pixels differ at the same time)"));

            // ABAB GPU cost at the game's own camera.
            let mut on_runs = Vec::new();
            let mut off_runs = Vec::new();
            for rnd in 0..2 {
                for shown in [true, false] {
                    m.call(
                        "world_set",
                        Json::obj([("path", Json::from("/slab/grass")), ("visible", Json::Bool(shown))]),
                    )?;
                    std::thread::sleep(Duration::from_secs(1));
                    let lbl = format!("grass_{}{rnd}", if shown { "on" } else { "off" });
                    let row = capture_perf(&mut m, &lbl)?;
                    if shown {
                        on_runs.push(row);
                    } else {
                        off_runs.push(row);
                    }
                }
            }
            m.call(
                "world_set",
                Json::obj([("path", Json::from("/slab/grass")), ("visible", Json::Bool(true))]),
            )?;

            let mut cost = Json::obj([] as [(&str, Json); 0]);
            let mut parts = Vec::new();
            let mut deltas = [None; 5];
            for (idx, k) in ["gpu_mean", "gpu_p95", "scene_mean", "shadow_mean", "triangles"]
                .into_iter()
                .enumerate()
            {
                let on_v = avg_key(&on_runs, k);
                let off_v = avg_key(&off_runs, k);
                let delta = match (on_v, off_v) {
                    (Some(a), Some(b)) => Some(round_n(a - b, 3)),
                    _ => None,
                };
                deltas[idx] = delta;
                cost.set(
                    k,
                    Json::obj([
                        ("on", on_v.map_or(Json::Null, Json::Num)),
                        ("off", off_v.map_or(Json::Null, Json::Num)),
                        ("delta", delta.map_or(Json::Null, Json::Num)),
                    ]),
                );
                parts.push(format!("{k} {on_v:?} - {off_v:?} = {delta:?}"));
            }
            report.set(
                "grass_cost",
                Json::obj([
                    ("runs", Json::obj([("on", Json::Arr(on_runs)), ("off", Json::Arr(off_runs))])),
                    ("summary", cost),
                ]),
            );
            t.cx.say(format!(
                "grass GPU cost (window, game camera; with - without, ABAB means): {}",
                parts.join(", ")
            ));
            let d_mean = deltas[0];
            let d_p95 = deltas[1];
            let d_tris = deltas[4];
            t.check(
                d_mean.is_some_and(|d| d <= GRASS_GPU_MEAN_MS),
                format!("the grass adds {d_mean:?} ms to the GPU mean (at most {GRASS_GPU_MEAN_MS})"),
            );
            t.check(
                d_p95.is_some_and(|d| d <= GRASS_GPU_P95_MS),
                format!("the grass adds {d_p95:?} ms to the GPU p95 (at most {GRASS_GPU_P95_MS}; a difference of two tails on a shared GPU)"),
            );
            t.check(
                d_tris.is_some_and(|d| d > 0.0),
                format!("the grass is drawn at the game's camera (+{d_tris:?} triangles)"),
            );

            let pf = m.json("perf_frame", empty_obj())?;
            let stats = pf.get("window").unwrap_or(&pf);
            let mut pf_sum = Json::obj([] as [(&str, Json); 0]);
            for k in ["gpu_ms", "draws", "triangles", "passes"] {
                if let Some(v) = stats.get(k) {
                    pf_sum.set(k, v.clone());
                }
            }
            t.cx.say(format!("perf_frame: {}", pf_sum.to_string().chars().take(400).collect::<String>()));
            report.set("perf_frame", pf_sum);

            let inc = m.json(
                "trace_incidents",
                Json::obj([
                    ("code", Json::from("sight.packet_inconsistent")),
                    ("limit", Json::Num(10.0)),
                ]),
            )?;
            let inc_len = inc.get("incidents").and_then(Json::as_array).map_or(0, <[Json]>::len);
            t.check(
                inc_len == 0,
                format!("no sight.packet_inconsistent incident ({inc_len})"),
            );
            m.close();
            Ok(())
        })();
        let (_, log) = eng.stop()?;
        ve = ProcEngine::validation_errors(&log);
        res?;
    }
    t.check(ve == Some(0), format!("no validation messages ({ve:?})"));
    report.set(
        "failures",
        Json::arr(t.fails.iter().map(|s| Json::from(s.as_str()))),
    );
    write_json(&out.join("report.json"), &report)?;
    t.finish("grass_check: real grass on the slab, drawn, counted and swaying".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wind_diff_classifies_inside_and_outside_boxes_and_determinism() {
        let mut p1 = vec![0u8; 4 * 4 * 4];
        for px in p1.as_chunks_mut::<4>().0 {
            px[3] = 255;
        }
        let mut p2 = p1.clone();
        let p3 = p1.clone();
        // Pixel (1, 1) inside box [1, 1, 2, 2]: changes by 10 -> white mask.
        p2[5 * 4] = 10;
        // Pixel (0, 0) outside box: changes by 20 -> red mask.
        p2[0] = 20;
        let (moved, outside, same, mask) = wind_diff_stats(4, 4, &p1, &p2, &p3, &[[1.0, 1.0, 2.0, 2.0]]).unwrap();
        assert_eq!((moved, outside, same), (2, 1, 0));
        assert_eq!(&mask[20..24], &[255, 255, 255, 255]);
        assert_eq!(&mask[0..4], &[255, 40, 40, 255]);
        assert_eq!(&mask[4..8], &[0, 0, 0, 255]);
    }

    #[test]
    fn avg_key_and_truthy_recipe_match_script() {
        let runs = vec![
            Json::obj([("gpu_mean", Json::Num(0.6)), ("triangles", Json::Num(100.0))]),
            Json::obj([("gpu_mean", Json::Num(0.8)), ("triangles", Json::Null)]),
        ];
        assert_eq!(avg_key(&runs, "gpu_mean"), Some(0.7));
        assert_eq!(avg_key(&runs, "triangles"), Some(100.0));
        assert_eq!(avg_key(&runs, "missing"), None);

        assert!(!is_truthy_recipe(None));
        assert!(!is_truthy_recipe(Some(&Json::Null)));
        assert!(!is_truthy_recipe(Some(&Json::from(""))));
        assert!(is_truthy_recipe(Some(&Json::from("recipes/grass_patch.json"))));
    }

    #[test]
    fn collect_grass_boxes_prefers_exact_box_and_filters_prefix() {
        let f = Json::obj([(
            "subjects",
            Json::arr([
                Json::obj([
                    ("path", Json::from("/slab/grass/g0")),
                    ("screen_box_exact", num_arr(&[10.0, 20.0, 30.0, 40.0])),
                    ("screen_box", num_arr(&[1.0, 2.0, 3.0, 4.0])),
                ]),
                Json::obj([
                    ("path", Json::from("/slab/other")),
                    ("screen_box", num_arr(&[5.0, 5.0, 5.0, 5.0])),
                ]),
            ]),
        )]);
        let boxes = collect_grass_boxes(&[&f]);
        assert_eq!(boxes, vec![[10.0, 20.0, 30.0, 40.0]]);
    }
}
