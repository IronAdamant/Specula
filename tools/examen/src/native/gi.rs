//! `gi_check`: baked global illumination live check (M4, `docs/design/GI.md`), ported from
//! `scripts/gi_check.py`.
//!
//! 1. **Bake and determinism.** Builds a yard (ground, hut with 0.2 m walls and door facing the
//!    moon, brazier at the door, closed shed). `gi_bake` runs off the frame thread; a second bake
//!    hits the store; a second engine on the other adapter with its own store and 1 thread bakes
//!    the same scene to the same hash.
//! 2. **No leaks.** `gi_check` samples the closed shed (dark) and the hut door floor (lit by
//!    bounce).
//! 3. **Staleness and the write policy.** Moving a wall marks the volume stale (`["geometry"]`),
//!    moving it back makes it fresh, changing `ambient_intensity` marks it `["environment"]`;
//!    `/gi` and `props.gi_volume` are refused (`reserved`); undoing the bake unbakes the volume
//!    and rebaking restores it from the store.
//! 4. **Sight and corner bounce.** Captures `off`, `lit`, `irradiance`, `probes` at high and low
//!    tiers, plus a `corner` volume checking brazier bounce luminance delta (`> 0.002`).
//! 5. **Sepulcra.** Launches Sepulcra windowed on the chosen adapter, builds centre layout +
//!    braziers, writes and spawns a hollow crypt variant, bakes `top` (spacing 1 m), captures
//!    before/off/lit/low/irradiance/probes, runs a real-time wave alternating `off`/`low`/`high`
//!    twice with `perf_capture`, cleans up the temporary recipe, and asserts zero validation errors.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use specula_core::Json;

use super::mcp::{exe_path, remove_tree, Mcp, ProcEngine, Tally};
use super::{at, text, Cx};
use crate::run::root;

const ADAPTER: &str = "integrated";
const WALLS: &[&str] = &["top:10,7", "top:12,10", "top:9,12", "top:7,9"];
const QUALITY_SEQ: &[&str] = &["off", "low", "high", "off", "low", "high"];

const CORNER_POINTS: &[([f64; 3], [f64; 3])] = &[
    ([11.4, 0.0, -0.4], [0.0, 1.0, 0.0]),
    ([10.4, 0.0, 0.6], [0.0, 1.0, 0.0]),
    ([10.4, 1.2, 1.0], [0.0, 0.0, -1.0]),
    ([13.0, 1.2, -1.6], [-1.0, 0.0, 0.0]),
    ([9.6, 0.0, -2.4], [0.0, 1.0, 0.0]),
];

const YARD_POINTS: &[([f64; 3], [f64; 3])] = &[
    ([-4.5, 0.0, 0.5], [0.0, 1.0, 0.0]),
    ([-5.8, 1.0, 0.5], [1.0, 0.0, 0.0]),
    ([-3.2, 1.0, 0.5], [-1.0, 0.0, 0.0]),
    ([-4.5, 2.0, 0.5], [0.0, -1.0, 0.0]),
    ([1.7, 0.0, 0.8], [0.0, 1.0, 0.0]),
    ([1.7, 0.0, 2.8], [0.0, 1.0, 0.0]),
    ([6.0, 0.0, -3.0], [0.0, 1.0, 0.0]),
];

struct RemoveOnDrop(PathBuf);

impl Drop for RemoveOnDrop {
    fn drop(&mut self) {
        if self.0.exists() {
            let _ = std::fs::remove_file(&self.0);
        }
    }
}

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

fn rel(p: &Path) -> String {
    let root_dir = std::fs::canonicalize(root()).unwrap_or_else(|_| root());
    let full = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    match full.strip_prefix(&root_dir) {
        Ok(r) => r.to_string_lossy().replace('\\', "/"),
        Err(_) => format!(
            "<out>/{}",
            p.file_name().map(|n| n.to_string_lossy()).unwrap_or_default()
        ),
    }
}

fn write_json(path: &Path, val: &Json) -> Result<(), String> {
    std::fs::write(path, val.to_pretty()).map_err(|e| format!("{}: {e}", path.display()))
}

fn points_json(pts: &[([f64; 3], [f64; 3])]) -> Json {
    Json::arr(pts.iter().map(|(p, n)| {
        Json::obj([("p", num_arr(p)), ("n", num_arr(n))])
    }))
}

fn box_op(name: &str, lo: [f64; 3], hi: [f64; 3], color: &str) -> Json {
    let c = [
        (lo[0] + hi[0]) * 0.5,
        (lo[1] + hi[1]) * 0.5,
        (lo[2] + hi[2]) * 0.5,
    ];
    let s = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
    Json::obj([
        ("op", Json::from("spawn")),
        ("shape", Json::from("cube")),
        ("name", Json::from(name)),
        ("position", num_arr(&c)),
        ("scale", num_arr(&s)),
        ("color", Json::from(color)),
    ])
}

fn corner_light(intensity: f64) -> Json {
    Json::obj([
        ("intensity", Json::Num(intensity)),
        ("range", Json::Num(3.0)),
        ("color", Json::from("#ff9a40")),
        ("offset", num_arr(&[0.0, 0.6, 0.0])),
    ])
}

fn bake_args(threads: Option<u64>) -> Json {
    let mut pairs = vec![
        ("volume", Json::from("yard")),
        ("min", num_arr(&[-9.0, 0.0, -6.0])),
        ("max", num_arr(&[7.0, 4.0, 6.0])),
        ("spacing", Json::Num(0.5)),
        ("rays", Json::Num(256.0)),
        ("bounces", Json::Num(2.0)),
    ];
    if let Some(t) = threads {
        pairs.push(("threads", Json::Num(t as f64)));
    }
    Json::obj(pairs)
}

fn corner_bake_args() -> Json {
    Json::obj([
        ("volume", Json::from("corner")),
        ("min", num_arr(&[9.0, 0.0, -3.0])),
        ("max", num_arr(&[14.0, 3.0, 2.0])),
        ("spacing", Json::Num(0.5)),
        ("rays", Json::Num(256.0)),
        ("bounces", Json::Num(2.0)),
    ])
}

fn yard_ops() -> Vec<Json> {
    vec![
        box_op("ground", [-14.0, -1.0, -14.0], [14.0, 0.0, 14.0], "#5b6470"),
        // The hut: inside x, z in [0.2, 3.2], 2.4 m high; a 1.2 m door in its south wall (z = 0).
        box_op("hut_w", [0.0, 0.0, 0.0], [0.2, 2.4, 3.4], "#8c96a3"),
        box_op("hut_e", [3.2, 0.0, 0.0], [3.4, 2.4, 3.4], "#8c96a3"),
        box_op("hut_n", [0.2, 0.0, 3.2], [3.2, 2.4, 3.4], "#8c96a3"),
        box_op("hut_s1", [0.2, 0.0, 0.0], [1.1, 2.4, 0.2], "#8c96a3"),
        box_op("hut_s2", [2.3, 0.0, 0.0], [3.2, 2.4, 0.2], "#8c96a3"),
        box_op("hut_lintel", [1.1, 2.0, 0.0], [2.3, 2.4, 0.2], "#8c96a3"),
        box_op("hut_roof", [-0.1, 2.4, -0.1], [3.5, 2.6, 3.5], "#5b6470"),
        // The shed: closed on every side (no light gets in).
        box_op("shed_w", [-6.0, 0.0, -1.0], [-5.8, 2.0, 2.0], "#8c96a3"),
        box_op("shed_e", [-3.2, 0.0, -1.0], [-3.0, 2.0, 2.0], "#8c96a3"),
        box_op("shed_n", [-5.8, 0.0, 1.8], [-3.2, 2.0, 2.0], "#8c96a3"),
        box_op("shed_s", [-5.8, 0.0, -1.0], [-3.2, 2.0, -0.8], "#8c96a3"),
        box_op("shed_roof", [-6.1, 2.0, -1.1], [-2.9, 2.2, 2.1], "#5b6470"),
        // A brazier at the hut's door: glowing bowl and fire light.
        Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("sphere")),
            ("name", Json::from("brazier")),
            ("position", num_arr(&[1.7, 0.5, -1.0])),
            ("scale", Json::Num(0.5)),
            ("color", Json::from("#ff7a1f")),
            ("emissive", Json::Num(3.0)),
            (
                "light",
                Json::obj([
                    ("intensity", Json::Num(2.2)),
                    ("range", Json::Num(4.5)),
                    ("color", Json::from("#ff9a40")),
                    ("offset", num_arr(&[0.0, 0.6, 0.0])),
                ]),
            ),
        ]),
    ]
}

fn corner_ops() -> Vec<Json> {
    vec![
        box_op("corner_n", [10.0, 0.0, 1.0], [13.2, 2.2, 1.2], "#d8cfc0"),
        box_op("corner_e", [13.0, 0.0, -2.0], [13.2, 2.2, 1.0], "#d8cfc0"),
        Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("sphere")),
            ("name", Json::from("brazier2")),
            ("position", num_arr(&[12.4, 0.4, 0.4])),
            ("scale", Json::Num(0.5)),
            ("color", Json::from("#ff7a1f")),
            ("emissive", Json::Num(3.0)),
            ("light", corner_light(2.2)),
        ]),
    ]
}

fn hollow_crypt_recipe(src: &str) -> String {
    src.replacen(
        r#""op": "building","#,
        r#""op": "building", "hollow": true,"#,
        1,
    )
    .replace(r#""max_triangles": 2500"#, r#""max_triangles": 4000"#)
    .replacen(r#""name": "crypt""#, r#""name": "crypt_hollow""#, 1)
}

fn night_env(m: &mut Mcp) -> Result<(), String> {
    m.json(
        "world_env",
        Json::obj([
            ("sun_direction", num_arr(&[-0.35, 0.55, -0.75])),
            ("sun_color", Json::from("#c9d6ff")),
            ("sun_intensity", Json::Num(0.9)),
            ("ambient_color", Json::from("#2a3448")),
            ("ambient_intensity", Json::Num(0.9)),
            ("tonemap", Json::Bool(true)),
            ("exposure", Json::Num(1.1)),
            ("background", Json::from("#0b1020")),
            ("shadow", Json::obj([("enabled", Json::Bool(true))])),
            ("bloom", Json::obj([("enabled", Json::Bool(true))])),
        ]),
    )?;
    Ok(())
}

fn find_volume<'a>(info: &'a Json, name: &str) -> Result<&'a Json, String> {
    info.get("volumes")
        .and_then(Json::as_array)
        .and_then(|arr| arr.iter().find(|v| text(v, "name") == Some(name)))
        .ok_or_else(|| format!("volume '{name}' missing from gi_info: {info}"))
}

fn wait_bake(m: &mut Mcp, timeout: Duration) -> Result<(Json, f64), String> {
    let start = Instant::now();
    loop {
        let info = m.json("gi_info", empty_obj())?;
        if info.get("job").is_none_or(|j| matches!(j, Json::Null)) {
            return Ok((info, start.elapsed().as_secs_f64()));
        }
        if start.elapsed() > timeout {
            return Err(format!("bake did not finish: {:?}", info.get("job")));
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

fn settle(m: &mut Mcp, name: &str, timeout: Duration) -> Result<String, String> {
    let start = Instant::now();
    loop {
        let info = m.json("gi_info", Json::obj([("volume", Json::from(name))]))?;
        let st = text(find_volume(&info, name)?, "status")
            .unwrap_or("")
            .to_owned();
        if st != "loading" || start.elapsed() > timeout {
            return Ok(st);
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

fn wait_pipelines(m: &mut Mcp, timeout: Duration) -> Result<f64, String> {
    let start = Instant::now();
    loop {
        let info = m.json("gi_info", empty_obj())?;
        if at(&info, "runtime.pipelines_ready").and_then(Json::as_bool) == Some(true) {
            return Ok(round_n(start.elapsed().as_secs_f64(), 2));
        }
        if start.elapsed() > timeout {
            return Err("GI pipelines never became ready".to_owned());
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

#[derive(Clone)]
struct View {
    eye: [f64; 3],
    target: [f64; 3],
    fov_y_deg: f64,
}

impl View {
    fn args(&self, gi: Option<&str>, include_ui: Option<bool>) -> Json {
        let mut pairs = vec![
            ("width", Json::Num(960.0)),
            ("height", Json::Num(540.0)),
            ("max_subjects", Json::Num(2.0)),
            ("eye", num_arr(&self.eye)),
            ("target", num_arr(&self.target)),
            ("fov_y_deg", Json::Num(self.fov_y_deg)),
        ];
        if let Some(mode) = gi {
            pairs.push(("gi", Json::from(mode)));
        }
        if let Some(ui) = include_ui {
            pairs.push(("include_ui", Json::Bool(ui)));
        }
        Json::obj(pairs)
    }
}

// Direct port of `capture()` with optional GI mode and UI flag alongside output/log sinks.
#[allow(clippy::too_many_arguments)]
fn capture(
    m: &mut Mcp,
    out: &Path,
    label: &str,
    caps: &mut Vec<Json>,
    view: &View,
    gi: Option<&str>,
    include_ui: Option<bool>,
    say: &mut Cx,
) -> Result<Json, String> {
    let (png, packet) = m.frame_bytes(view.args(gi, include_ui))?;
    let png_path = out.join(format!("{label}.png"));
    let json_path = out.join(format!("{label}.json"));
    std::fs::write(&png_path, png).map_err(|e| format!("{}: {e}", png_path.display()))?;
    write_json(&json_path, &packet)?;
    caps.push(Json::obj([
        ("label", Json::from(label)),
        ("png", Json::Str(rel(&png_path))),
        ("packet", Json::Str(rel(&json_path))),
        ("gi", packet.get("gi").cloned().unwrap_or(Json::Null)),
        ("warnings", packet.get("warnings").cloned().unwrap_or(Json::Null)),
    ]));
    let gi_s: String = packet
        .get("gi")
        .map_or_else(|| "null".to_owned(), Json::to_string)
        .chars()
        .take(160)
        .collect();
    say.say(format!("  capture {label}: gi {gi_s}"));
    Ok(packet)
}

fn str_list(val: Option<&Json>) -> Vec<String> {
    val.and_then(Json::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Json::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn luminance_list(chk: &Json) -> Vec<f64> {
    chk.get("points")
        .and_then(Json::as_array)
        .map(|arr| {
            arr.iter()
                .map(|p| p.get("luminance").and_then(Json::as_f64).unwrap_or(0.0))
                .collect()
        })
        .unwrap_or_default()
}

fn query_items(q: &Json) -> &[Json] {
    q.get("entities")
        .or_else(|| q.get("items"))
        .and_then(Json::as_array)
        .unwrap_or(&[])
}

fn history_entries(hist: &Json) -> &[Json] {
    hist.get("entries")
        .or_else(|| hist.get("items"))
        .and_then(Json::as_array)
        .unwrap_or(&[])
}

fn part_yard(exe: &Path, port: u64, out: &Path, t: &mut Tally<'_>) -> Result<Json, String> {
    let d = out.join("yard");
    std::fs::create_dir_all(&d).map_err(|e| format!("{}: {e}", d.display()))?;
    let store = d.join("cache_a");
    remove_tree(&store)?;
    let store_s = store.to_string_lossy().into_owned();
    let caps_s = d.join("captures").to_string_lossy().into_owned();
    let mut res = Json::obj([] as [(&str, Json); 0]);

    let yard_view = View {
        eye: [1.7, 2.2, -7.5],
        target: [1.7, 0.9, 1.6],
        fov_y_deg: 55.0,
    };
    let hut_view = View {
        eye: [1.7, 1.2, 0.6],
        target: [1.7, 0.8, 3.2],
        fov_y_deg: 80.0,
    };
    let corner_view = View {
        eye: [9.4, 1.9, -2.8],
        target: [12.2, 0.5, 0.5],
        fov_y_deg: 60.0,
    };

    let (yard_hash, settings_default, status, again_cached, again_hash, shed_dark, hut_lit, stale_after_move, fresh_after_back, stale_after_env, reserved_ok, after_undo, rebake_cached, after_rebake, max_bounce);
    let ve1;
    {
        let mut eng = ProcEngine::start(
            exe,
            port,
            &d.join("engine.log"),
            &[
                "--headless",
                "--adapter",
                ADAPTER,
                "--cache",
                &store_s,
                "--captures",
                &caps_s,
                "--lead",
                "gi-lead",
            ],
            &d,
        )?;
        let out_res = (|| -> Result<_, String> {
            let mut m = eng.mcp("gi-check")?;
            m.hello("gi-lead", "lead", None)?;
            night_env(&mut m)?;
            m.json("world_batch", Json::obj([("ops", Json::Arr(yard_ops()))]))?;
            let settings_default = m.json("gi_settings", empty_obj())?;
            res.set("settings_default", settings_default.clone());
            m.json("gi_settings", Json::obj([("quality", Json::from("high"))]))?;
            let mut caps = Vec::new();
            capture(&mut m, &d, "yard_before", &mut caps, &yard_view, None, None, t.cx)?;

            let started = m.json("gi_bake", bake_args(None))?;
            res.set(
                "bake_started",
                Json::obj([
                    ("status", started.get("status").cloned().unwrap_or(Json::Null)),
                    ("estimate", started.get("estimate").cloned().unwrap_or(Json::Null)),
                    ("journal", started.get("journal").cloned().unwrap_or(Json::Null)),
                ]),
            );
            let started_s: String = started.to_string().chars().take(300).collect();
            t.cx.say(format!("  bake: {started_s}"));

            let (info, wall_s) = wait_bake(&mut m, Duration::from_secs(600))?;
            res.set("bake_wall_s", Json::Num(round_n(wall_s, 2)));
            res.set("last_job", info.get("last_job").cloned().unwrap_or(Json::Null));
            let v = find_volume(&info, "yard")?;
            let status = settle(&mut m, "yard", Duration::from_secs(60))?;
            let hash = text(v, "baked.hash").unwrap_or("").to_owned();
            res.set("status", Json::from(status.as_str()));
            res.set("hash", Json::from(hash.as_str()));
            let pipe_s = wait_pipelines(&mut m, Duration::from_secs(300))?;
            res.set("pipelines_wait_s_after_bake", Json::Num(pipe_s));
            t.cx.say(format!("  baked in {wall_s:.1} s: {status} {}", v.get("baked").unwrap_or(&Json::Null)));

            // Second bake hits the store.
            let again = m.json("gi_bake", Json::obj([("volume", Json::from("yard"))]))?;
            let (again_info, _) = wait_bake(&mut m, Duration::from_secs(600))?;
            let r = at(&again_info, "last_job.result").cloned().unwrap_or(Json::Null);
            let again_cached = r.get("cached").and_then(Json::as_bool) == Some(true);
            let again_hash = text(&r, "baked.hash").unwrap_or("").to_owned();
            res.set(
                "again",
                Json::obj([
                    ("status", again.get("status").cloned().unwrap_or(Json::Null)),
                    ("cached", r.get("cached").cloned().unwrap_or(Json::Null)),
                    ("hash", Json::from(again_hash.as_str())),
                ]),
            );

            // No leaks check.
            let chk = m.json(
                "gi_check",
                Json::obj([("volume", Json::from("yard")), ("points", points_json(YARD_POINTS))]),
            )?;
            res.set("check", chk.get("volumes").cloned().unwrap_or(Json::Null));
            let lum = luminance_list(&chk);
            if lum.len() != 7 {
                return Err(format!("gi_check yard returned {} luminances, expected 7", lum.len()));
            }
            let max_shed = lum[..4].iter().copied().fold(f64::NEG_INFINITY, f64::max);
            let open_l = if lum[6] != 0.0 { lum[6] } else { 1e-6 };
            let shed_dark = max_shed < 0.05 * open_l;
            let hut_lit = lum[4] > 0.1 * open_l && lum[4] > 3.0 * max_shed;
            res.set(
                "luminance",
                Json::obj([
                    ("shed_floor", Json::Num(lum[0])),
                    ("shed_wall_w", Json::Num(lum[1])),
                    ("shed_wall_e", Json::Num(lum[2])),
                    ("shed_ceiling", Json::Num(lum[3])),
                    ("hut_door", Json::Num(lum[4])),
                    ("hut_back", Json::Num(lum[5])),
                    ("open", Json::Num(lum[6])),
                ]),
            );
            res.set("shed_dark", Json::Bool(shed_dark));
            res.set("hut_lit_by_bounce", Json::Bool(hut_lit));
            t.cx.say(format!("  luminance: {}", res.get("luminance").unwrap_or(&Json::Null)));

            // Sight captures: off, lit, irradiance, probes, hut inside, tier low.
            for g in ["off", "lit", "irradiance", "probes"] {
                capture(&mut m, &d, &format!("yard_{g}"), &mut caps, &yard_view, Some(g), None, t.cx)?;
            }
            capture(&mut m, &d, "hut_inside_off", &mut caps, &hut_view, Some("off"), None, t.cx)?;
            capture(&mut m, &d, "hut_inside_lit", &mut caps, &hut_view, None, None, t.cx)?;
            capture(&mut m, &d, "hut_inside_irradiance", &mut caps, &hut_view, Some("irradiance"), None, t.cx)?;

            let s_low = m.json("gi_settings", Json::obj([("quality", Json::from("low"))]))?;
            res.set("settings_low", s_low);
            wait_pipelines(&mut m, Duration::from_secs(300))?;
            capture(&mut m, &d, "yard_lit_low", &mut caps, &yard_view, None, None, t.cx)?;
            capture(&mut m, &d, "hut_inside_lit_low", &mut caps, &hut_view, None, None, t.cx)?;
            capture(&mut m, &d, "yard_irradiance_low", &mut caps, &yard_view, Some("irradiance"), None, t.cx)?;
            m.json("gi_settings", Json::obj([("quality", Json::from("high"))]))?;
            wait_pipelines(&mut m, Duration::from_secs(300))?;

            // Staleness: move a wall, move back, change ambient_intensity, restore.
            m.json("world_set", Json::obj([("path", Json::from("/hut_e")), ("position", num_arr(&[3.5, 1.2, 1.7]))]))?;
            let info_mv = m.json("gi_info", Json::obj([("volume", Json::from("yard"))]))?;
            let stale_after_move = str_list(find_volume(&info_mv, "yard")?.get("stale"));
            res.set("stale_after_move", Json::arr(stale_after_move.iter().map(|s| Json::from(s.as_str()))));

            m.json("world_set", Json::obj([("path", Json::from("/hut_e")), ("position", num_arr(&[3.3, 1.2, 1.7]))]))?;
            let info_bk = m.json("gi_info", Json::obj([("volume", Json::from("yard"))]))?;
            let fresh_after_back = text(find_volume(&info_bk, "yard")?, "status").unwrap_or("").to_owned();
            res.set("fresh_after_move_back", Json::from(fresh_after_back.as_str()));

            m.json("world_env", Json::obj([("ambient_intensity", Json::Num(0.8))]))?;
            let info_ev = m.json("gi_info", Json::obj([("volume", Json::from("yard"))]))?;
            let stale_after_env = str_list(find_volume(&info_ev, "yard")?.get("stale"));
            res.set("stale_after_env", Json::arr(stale_after_env.iter().map(|s| Json::from(s.as_str()))));
            m.json("world_env", Json::obj([("ambient_intensity", Json::Num(0.9))]))?;

            // Write policy: /gi and props.gi_volume are gi_bake's.
            let (e1, b1) = m.call_json(
                "world_spawn",
                Json::obj([("shape", Json::from("group")), ("name", Json::from("sneak")), ("parent", Json::from("/gi"))]),
            )?;
            let (e2, b2) = m.call_json(
                "world_set",
                Json::obj([
                    ("path", Json::from("/ground")),
                    (
                        "props",
                        Json::obj([(
                            "gi_volume",
                            Json::obj([("min", num_arr(&[0.0, 0.0, 0.0])), ("max", num_arr(&[1.0, 1.0, 1.0]))]),
                        )]),
                    ),
                ]),
            )?;
            let (e3, b3) = m.call_json("world_delete", Json::obj([("path", Json::from("/gi/yard"))]))?;
            let r1 = e1 && b1.to_string().contains("reserved");
            let r2 = e2 && b2.to_string().contains("reserved");
            let r3 = e3 && b3.to_string().contains("reserved");
            res.set(
                "reserved",
                Json::obj([
                    ("spawn_in_gi", Json::Bool(r1)),
                    ("props_elsewhere", Json::Bool(r2)),
                    ("delete_volume", Json::Bool(r3)),
                ]),
            );

            // Undo the bake result: unbaked; bake again: from the store.
            let hist = m.json("world_history", Json::obj([("path_prefix", Json::from("/gi")), ("limit", Json::Num(10.0))]))?;
            let entries = history_entries(&hist);
            res.set("history_entries", Json::Num(entries.len() as f64));
            res.set("history", Json::arr(entries.iter().cloned()));
            let mut after_undo = String::new();
            let mut rebake_cached = false;
            let mut after_rebake = String::new();
            if let Some(last) = entries.iter().max_by_key(|e| e.get("id").and_then(Json::as_i64).unwrap_or(0)) {
                let last_id = last.get("id").cloned().unwrap_or(Json::Num(0.0));
                m.json("world_undo", Json::obj([("ids", Json::arr([last_id]))]))?;
                let ui = m.json("gi_info", Json::obj([("volume", Json::from("yard"))]))?;
                after_undo = text(find_volume(&ui, "yard")?, "status").unwrap_or("").to_owned();
                res.set("after_undo", Json::from(after_undo.as_str()));
                let redo = m.json("gi_bake", Json::obj([("volume", Json::from("yard"))]))?;
                let (redo_info, _) = wait_bake(&mut m, Duration::from_secs(600))?;
                let rr = at(&redo_info, "last_job.result").cloned().unwrap_or(Json::Null);
                rebake_cached = rr.get("cached").and_then(Json::as_bool) == Some(true);
                res.set(
                    "rebake_after_undo",
                    Json::obj([
                        ("status", redo.get("status").cloned().unwrap_or(Json::Null)),
                        ("cached", rr.get("cached").cloned().unwrap_or(Json::Null)),
                    ]),
                );
                after_rebake = settle(&mut m, "yard", Duration::from_secs(60))?;
                res.set("after_rebake", Json::from(after_rebake.as_str()));
            }

            // Corner bounce: baked with brazier2, then dimmed, then restored.
            m.json("world_batch", Json::obj([("ops", Json::Arr(corner_ops()))]))?;
            m.json("gi_bake", corner_bake_args())?;
            wait_bake(&mut m, Duration::from_secs(600))?;
            let lit_pts = m.json(
                "gi_check",
                Json::obj([("volume", Json::from("corner")), ("points", points_json(CORNER_POINTS))]),
            )?;
            let lit_lum = luminance_list(&lit_pts);
            for g in ["off", "lit", "irradiance"] {
                capture(&mut m, &d, &format!("corner_{g}"), &mut caps, &corner_view, Some(g), None, t.cx)?;
            }
            m.json("gi_settings", Json::obj([("quality", Json::from("low"))]))?;
            wait_pipelines(&mut m, Duration::from_secs(300))?;
            capture(&mut m, &d, "corner_lit_low", &mut caps, &corner_view, None, None, t.cx)?;
            m.json("gi_settings", Json::obj([("quality", Json::from("high"))]))?;
            wait_pipelines(&mut m, Duration::from_secs(300))?;

            m.json(
                "world_set",
                Json::obj([
                    ("path", Json::from("/brazier2")),
                    ("light", corner_light(0.0)),
                    ("emissive", Json::Num(0.0)),
                ]),
            )?;
            m.json("gi_bake", Json::obj([("volume", Json::from("corner"))]))?;
            wait_bake(&mut m, Duration::from_secs(600))?;
            let dark_pts = m.json(
                "gi_check",
                Json::obj([("volume", Json::from("corner")), ("points", points_json(CORNER_POINTS))]),
            )?;
            let dark_lum = luminance_list(&dark_pts);

            m.json(
                "world_set",
                Json::obj([
                    ("path", Json::from("/brazier2")),
                    ("light", corner_light(2.2)),
                    ("emissive", Json::Num(3.0)),
                ]),
            )?;
            m.json("gi_bake", Json::obj([("volume", Json::from("corner"))]))?;
            wait_bake(&mut m, Duration::from_secs(600))?;

            let mut corner_rows = Vec::with_capacity(CORNER_POINTS.len());
            let mut max_bounce = f64::NEG_INFINITY;
            for (i, (pt, _)) in CORNER_POINTS.iter().enumerate() {
                let a = lit_lum.get(i).copied().unwrap_or(0.0);
                let b = dark_lum.get(i).copied().unwrap_or(0.0);
                let bounce = round_n(a - b, 4);
                if bounce > max_bounce {
                    max_bounce = bounce;
                }
                corner_rows.push(Json::obj([
                    ("p", num_arr(pt)),
                    ("with_brazier", Json::Num(a)),
                    ("without", Json::Num(b)),
                    ("bounce", Json::Num(bounce)),
                ]));
            }
            res.set("corner", Json::Arr(corner_rows));
            res.set("captures", Json::Arr(caps));
            res.set("info", m.json("gi_info", empty_obj())?);
            t.cx.say(format!("  corner bounce: {}", res.get("corner").unwrap_or(&Json::Null)));
            m.close();
            Ok((
                hash,
                settings_default,
                status,
                again_cached,
                again_hash,
                shed_dark,
                hut_lit,
                stale_after_move,
                fresh_after_back,
                stale_after_env,
                r1 && r2 && r3,
                after_undo,
                rebake_cached,
                after_rebake,
                max_bounce,
            ))
        })();
        let (_, log1) = eng.stop()?;
        ve1 = ProcEngine::validation_errors(&log1);
        res.set("validation_errors", ve1.map_or(Json::Null, |n| Json::Num(n as f64)));
        (
            yard_hash,
            settings_default,
            status,
            again_cached,
            again_hash,
            shed_dark,
            hut_lit,
            stale_after_move,
            fresh_after_back,
            stale_after_env,
            reserved_ok,
            after_undo,
            rebake_cached,
            after_rebake,
            max_bounce,
        ) = out_res?;
    }

    // Second engine: the other adapter, its own store, one thread -> identical hash.
    let other = if ADAPTER == "integrated" { "discrete" } else { "integrated" };
    let d2 = out.join("yard_other");
    std::fs::create_dir_all(&d2).map_err(|e| format!("{}: {e}", d2.display()))?;
    let store2_s = d2.join("cache_b").to_string_lossy().into_owned();
    let caps2_s = d2.join("captures").to_string_lossy().into_owned();
    let other_hash;
    let ve2;
    {
        let mut eng2 = ProcEngine::start(
            exe,
            port + 1,
            &d2.join("engine.log"),
            &[
                "--headless",
                "--adapter",
                other,
                "--cache",
                &store2_s,
                "--captures",
                &caps2_s,
                "--lead",
                "gi-lead-2",
            ],
            &d2,
        )?;
        let res2 = (|| -> Result<_, String> {
            let mut m = eng2.mcp("gi-check-2")?;
            night_env(&mut m)?;
            m.json("world_batch", Json::obj([("ops", Json::Arr(yard_ops()))]))?;
            m.hello("gi-lead-2", "lead", None)?;
            m.json("gi_bake", bake_args(Some(1)))?;
            let (info, wall_s) = wait_bake(&mut m, Duration::from_secs(600))?;
            wait_pipelines(&mut m, Duration::from_secs(300))?;
            let h = text(find_volume(&info, "yard")?, "baked.hash")
                .unwrap_or("")
                .to_owned();
            res.set(
                "other",
                Json::obj([
                    ("adapter", Json::from(other)),
                    ("hash", Json::from(h.as_str())),
                    ("wall_s", Json::Num(round_n(wall_s, 2))),
                    ("threads", Json::Num(1.0)),
                ]),
            );
            m.close();
            Ok(h)
        })();
        let (_, log2) = eng2.stop()?;
        ve2 = ProcEngine::validation_errors(&log2);
        res.set("validation_errors_other", ve2.map_or(Json::Null, |n| Json::Num(n as f64)));
        other_hash = res2?;
    }

    let same_bytes = !yard_hash.is_empty() && other_hash == yard_hash;
    res.set("same_bytes", Json::Bool(same_bytes));
    t.cx.say(format!("  same hash on {other} with one thread: {same_bytes} ({yard_hash})"));

    t.check(status == "fresh", format!("yard status is fresh ({status})"));
    t.check(same_bytes, format!("yard bake hash matches {other} 1-thread ({yard_hash} vs {other_hash})"));
    t.check(again_cached && again_hash == yard_hash, format!("yard rebake cached={again_cached} hash={again_hash}"));
    t.check(shed_dark, "yard closed shed stays dark (< 5% of open)");
    t.check(hut_lit, "yard hut door floor lit by bounce (> 10% open, > 3x shed)");
    t.check(stale_after_move == ["geometry"], format!("yard stale after wall move: {stale_after_move:?}"));
    t.check(fresh_after_back == "fresh", format!("yard fresh after moving wall back: {fresh_after_back}"));
    t.check(stale_after_env == ["environment"], format!("yard stale after ambient_intensity change: {stale_after_env:?}"));
    t.check(reserved_ok, "write policy refuses /gi spawn, props.gi_volume, /gi/yard delete with 'reserved'");
    t.check(
        after_undo == "unbaked" && rebake_cached && after_rebake == "fresh",
        format!("undo unbakes ({after_undo}), rebake hits store ({rebake_cached}) -> {after_rebake}"),
    );
    t.check(ve1 == Some(0) && ve2 == Some(0), format!("yard validation errors: {ve1:?} / {ve2:?}"));
    t.check(max_bounce > 0.002, format!("corner brazier bounce delta > 0.002 (max={max_bounce})"));
    let expected_q = text(&settings_default, "adapter_default")
        .unwrap_or(if ADAPTER == "integrated" { "low" } else { "high" });
    let got_q = text(&settings_default, "quality").unwrap_or("");
    t.check(
        got_q == expected_q,
        format!("default gi quality matches adapter default ({got_q} vs {expected_q})"),
    );

    Ok(res)
}

struct SepulcraGame<'m> {
    m: &'m mut Mcp,
    entries: Vec<Json>,
    next: usize,
}

impl<'m> SepulcraGame<'m> {
    fn new(m: &'m mut Mcp) -> Result<Self, String> {
        let centre_path = root().join("games/sepulcra/data/layouts/centre.json");
        let raw = std::fs::read_to_string(&centre_path)
            .map_err(|e| format!("{}: {e}", centre_path.display()))?;
        let doc = Json::parse(&raw).map_err(|e| format!("{}: {e}", centre_path.display()))?;
        let mut entries: Vec<Json> = WALLS
            .iter()
            .map(|w| Json::obj([("wave", Json::Num(0.0)), ("wall", Json::from(*w))]))
            .collect();
        if let Some(cmds) = doc.get("commands").and_then(Json::as_array) {
            entries.extend(cmds.iter().cloned());
        }
        Ok(Self { m, entries, next: 0 })
    }

    fn state(&mut self) -> Result<Json, String> {
        self.m.json("play_state", empty_obj())
    }

    fn drive(&mut self) -> Result<(), String> {
        let mut st = self.state()?;
        while self.next < self.entries.len() {
            let e = &self.entries[self.next];
            if st.get("wave").and_then(Json::as_u64).unwrap_or(0)
                < e.get("wave").and_then(Json::as_u64).unwrap_or(0)
            {
                return Ok(());
            }
            let args = if let Some(stone) = e.get("place") {
                Json::obj([
                    ("action", Json::from("place")),
                    ("stone", stone.clone()),
                    ("cell", e.get("at").cloned().unwrap_or(Json::Null)),
                ])
            } else if let Some(cell) = e.get("wall") {
                Json::obj([("action", Json::from("wall")), ("cell", cell.clone())])
            } else if let Some(cell) = e.get("upgrade") {
                Json::obj([("action", Json::from("upgrade")), ("cell", cell.clone())])
            } else if e.get("call_wave").is_some() {
                Json::obj([("action", Json::from("call_wave"))])
            } else {
                self.next += 1;
                continue;
            };
            let (is_err, body) = self.m.call_json("play_command", args)?;
            if is_err && body.to_string().contains("not_enough_dust") {
                return Ok(());
            }
            self.next += 1;
            st = self.state()?;
        }
        Ok(())
    }

    fn step(&mut self, mut n: u64) -> Result<(), String> {
        while n > 0 {
            let k = n.min(300);
            self.m.call(
                "time_control",
                Json::obj([("action", Json::from("step")), ("ticks", Json::Num(k as f64))]),
            )?;
            n -= k;
        }
        Ok(())
    }
}

fn read_vec3(val: Option<&Json>, fallback: [f64; 3]) -> [f64; 3] {
    val.and_then(Json::as_array)
        .filter(|a| a.len() >= 3)
        .map(|a| {
            [
                a[0].as_f64().unwrap_or(fallback[0]),
                a[1].as_f64().unwrap_or(fallback[1]),
                a[2].as_f64().unwrap_or(fallback[2]),
            ]
        })
        .unwrap_or(fallback)
}

fn part_sepulcra(game_exe: &Path, port: u64, out: &Path, t: &mut Tally<'_>) -> Result<Json, String> {
    let d = out.join("sepulcra");
    std::fs::create_dir_all(&d).map_err(|e| format!("{}: {e}", d.display()))?;
    let leftover = root().join("games/sepulcra/assets/recipes/crypt_hollow.json");
    let _cleanup = RemoveOnDrop(leftover);
    let cache_s = d.join("cache").to_string_lossy().into_owned();
    let caps_s = d.join("captures").to_string_lossy().into_owned();
    let mut res = Json::obj([] as [(&str, Json); 0]);

    let args = [
        "--adapter",
        ADAPTER,
        "--size",
        "1280x720",
        "--cache",
        &cache_s,
        "--captures",
        &caps_s,
        "--lead",
        "gi-lead",
        "--",
        "--seed",
        "7",
        "--mute",
        "--title",
        "off",
        "--intro",
        "off",
    ];
    let vol_status;
    let ve;
    {
        let mut eng = ProcEngine::start(game_exe, port, &d.join("engine.log"), &args, &d)?;
        let out_res = (|| -> Result<String, String> {
            let mut m = eng.mcp("gi-sepulcra")?;
            let mut greeted = false;
            for _ in 0..120 {
                let (er, _) = m.call_json(
                    "agent_hello",
                    Json::obj([("name", Json::from("gi-lead")), ("role", Json::from("lead"))]),
                )?;
                if !er {
                    greeted = true;
                    break;
                }
                std::thread::sleep(Duration::from_secs(1));
            }
            if !greeted {
                return Err("sepulcra: agent_hello stayed busy for 120 s".to_owned());
            }
            let e_info = m.json("engine_info", empty_obj())?;
            res.set("gpu", at(&e_info, "gpu.name").cloned().unwrap_or(Json::Null));
            m.call("time_control", Json::obj([("action", Json::from("pause"))]))?;
            m.json("play_new", Json::obj([("seed", Json::from("7"))]))?;

            let mut braziers_len;
            {
                let mut g = SepulcraGame::new(&mut m)?;
                g.drive()?;
                g.step(20)?;
                loop {
                    let st = g.state()?;
                    let bq = g.m.json(
                        "world_query",
                        Json::obj([("tags", Json::arr([Json::from("brazier")])), ("limit", Json::Num(4.0))]),
                    )?;
                    braziers_len = query_items(&bq).len();
                    let wave = st.get("wave").and_then(Json::as_u64).unwrap_or(0);
                    let outcome = text(&st, "outcome").unwrap_or("");
                    if outcome != "running" || (wave >= 3 && braziers_len > 0) || wave >= 6 {
                        break;
                    }
                    g.drive()?;
                    g.step(30)?;
                }
            }
            res.set("braziers", Json::Num(braziers_len as f64));

            let q = m.json(
                "world_query",
                Json::obj([
                    ("path_prefix", Json::from("/slab/graveyard/ground")),
                    ("fields", Json::arr([Json::from("position"), Json::from("scale")])),
                    ("limit", Json::Num(4.0)),
                ]),
            )?;
            let ground = query_items(&q).first();
            let gp = read_vec3(ground.and_then(|g| g.get("position")), [0.0, 0.0, 0.0]);
            let gs = read_vec3(ground.and_then(|g| g.get("scale")), [8.0, 0.2, 8.0]);
            let top = gp[1] + gs[1] * 0.5;
            let crypt_at = [gp[0] + gs[0] * 0.5 + 3.0, top - 0.05, gp[2]];
            res.set("crypt_at", num_arr(&crypt_at));

            let crypt_path = root().join("games/sepulcra/assets/recipes/crypt.json");
            let crypt_src = std::fs::read_to_string(&crypt_path)
                .map_err(|e| format!("{}: {e}", crypt_path.display()))?;
            let hollow = hollow_crypt_recipe(&crypt_src);
            let (ew, _) = m.call_json(
                "project_write",
                Json::obj([
                    ("path", Json::from("assets/recipes/crypt_hollow.json")),
                    ("text", Json::Str(hollow)),
                ]),
            )?;
            res.set("crypt_recipe", Json::Bool(!ew));
            let (eb, _) = m.call_json(
                "model_build",
                Json::obj([("recipe", Json::from("recipes/crypt_hollow.json"))]),
            )?;
            res.set("crypt_build", Json::Bool(!eb));
            let (es, sb) = m.call_json(
                "world_spawn",
                Json::obj([
                    ("shape", Json::from("model")),
                    ("name", Json::from("crypt")),
                    ("recipe", Json::from("recipes/crypt_hollow.json")),
                    ("position", num_arr(&crypt_at)),
                    ("rotation_deg", num_arr(&[0.0, 90.0, 0.0])),
                ]),
            )?;
            res.set("crypt_spawn", if !es { Json::from("ok") } else { sb });
            std::thread::sleep(Duration::from_secs(1));

            let views: [(&str, View); 4] = [
                (
                    "graveyard",
                    View { eye: [gp[0] - 9.0, top + 7.0, gp[2] - 11.0], target: [gp[0], top, gp[2]], fov_y_deg: 50.0 },
                ),
                (
                    "crypt_door",
                    View { eye: [crypt_at[0] - 4.5, top + 1.6, crypt_at[2] + 0.2], target: [crypt_at[0], top + 1.1, crypt_at[2]], fov_y_deg: 55.0 },
                ),
                (
                    "crypt_inside",
                    View { eye: [crypt_at[0] - 1.5, top + 1.3, crypt_at[2]], target: [crypt_at[0] + 2.0, top + 0.9, crypt_at[2]], fov_y_deg: 80.0 },
                ),
                (
                    "overview",
                    View { eye: [38.0, 27.0, 52.0], target: [0.0, -9.0, 1.0], fov_y_deg: 45.0 },
                ),
            ];
            let mut caps = Vec::new();
            for (label, v) in &views {
                capture(&mut m, &d, &format!("{label}_before"), &mut caps, v, None, Some(false), t.cx)?;
            }

            let started = m.json(
                "gi_bake",
                Json::obj([
                    ("volume", Json::from("top")),
                    ("min", num_arr(&[-22.0, top - 1.0, -22.0])),
                    ("max", num_arr(&[22.0, top + 7.0, 22.0])),
                    ("spacing", Json::Num(1.0)),
                    ("rays", Json::Num(256.0)),
                    ("bounces", Json::Num(2.0)),
                    ("sky_below", Json::Num(0.6)),
                ]),
            )?;
            res.set(
                "bake_started",
                Json::obj([
                    ("status", started.get("status").cloned().unwrap_or(Json::Null)),
                    ("estimate", started.get("estimate").cloned().unwrap_or(Json::Null)),
                ]),
            );
            let started_s: String = started.to_string().chars().take(300).collect();
            t.cx.say(format!("  sepulcra bake: {started_s}"));

            let (info, wall_s) = wait_bake(&mut m, Duration::from_secs(1200))?;
            res.set("bake_wall_s", Json::Num(round_n(wall_s, 2)));
            res.set("last_job", info.get("last_job").cloned().unwrap_or(Json::Null));
            settle(&mut m, "top", Duration::from_secs(60))?;
            let vol_info = m.json("gi_info", Json::obj([("volume", Json::from("top"))]))?;
            let vol = find_volume(&vol_info, "top")?.clone();
            let vstatus = text(&vol, "status").unwrap_or("").to_owned();
            res.set("volume", vol);
            let pipe_s = wait_pipelines(&mut m, Duration::from_secs(300))?;
            res.set("pipelines_wait_s_after_bake", Json::Num(pipe_s));
            t.cx.say(format!("  baked in {wall_s:.1} s: {vstatus}; pipelines ready {pipe_s} s after"));

            let chk = m.json("gi_check", Json::obj([("volume", Json::from("top"))]))?;
            res.set("check", chk.get("volumes").cloned().unwrap_or(Json::Null));
            res.set("settings_default", m.json("gi_settings", empty_obj())?);
            m.json("gi_settings", Json::obj([("quality", Json::from("high"))]))?;
            wait_pipelines(&mut m, Duration::from_secs(300))?;
            for (label, v) in &views {
                capture(&mut m, &d, &format!("{label}_off"), &mut caps, v, Some("off"), None, t.cx)?;
                capture(&mut m, &d, &format!("{label}_lit"), &mut caps, v, None, None, t.cx)?;
            }
            m.json("gi_settings", Json::obj([("quality", Json::from("low"))]))?;
            wait_pipelines(&mut m, Duration::from_secs(300))?;
            for label in ["graveyard", "crypt_inside", "overview"] {
                if let Some((_, v)) = views.iter().find(|(n, _)| *n == label) {
                    capture(&mut m, &d, &format!("{label}_lit_low"), &mut caps, v, None, None, t.cx)?;
                }
            }
            m.json("gi_settings", Json::obj([("quality", Json::from("high"))]))?;
            wait_pipelines(&mut m, Duration::from_secs(300))?;
            capture(&mut m, &d, "graveyard_irradiance", &mut caps, &views[0].1, Some("irradiance"), None, t.cx)?;
            capture(&mut m, &d, "crypt_inside_irradiance", &mut caps, &views[2].1, Some("irradiance"), None, t.cx)?;
            capture(&mut m, &d, "graveyard_probes", &mut caps, &views[0].1, Some("probes"), None, t.cx)?;
            res.set("captures", Json::Arr(caps));

            // Real-time wave alternating off / low / high twice.
            m.json("play_command", Json::obj([("action", Json::from("call_wave"))]))?;
            m.call("time_control", Json::obj([("action", Json::from("resume"))]))?;
            let mut perf = Json::obj([] as [(&str, Json); 0]);
            for &q in QUALITY_SEQ {
                m.json("gi_settings", Json::obj([("quality", Json::from(q))]))?;
                std::thread::sleep(Duration::from_secs(3));
                let cap = m.json("perf_capture", Json::obj([("frames", Json::Num(180.0))]))?;
                let passes = cap.get("gpu_passes_ms").cloned().unwrap_or(Json::Null);
                let row = Json::obj([
                    ("gpu_ms", cap.get("gpu_ms").cloned().unwrap_or(Json::Null)),
                    ("frame_ms", cap.get("frame_ms").cloned().unwrap_or(Json::Null)),
                    ("scene", passes.get("scene").cloned().unwrap_or(Json::Null)),
                    ("scene_blend", passes.get("scene_blend").cloned().unwrap_or(Json::Null)),
                    ("frames", cap.get("frames").cloned().unwrap_or(Json::Null)),
                ]);
                let mut rows = perf.get(q).and_then(Json::as_array).map(<[Json]>::to_vec).unwrap_or_default();
                rows.push(row);
                perf.set(q, Json::Arr(rows));
                t.cx.say(format!(
                    "  quality {q}: gpu {} scene {}",
                    cap.get("gpu_ms").unwrap_or(&Json::Null),
                    passes.get("scene").unwrap_or(&Json::Null)
                ));
            }
            m.call("time_control", Json::obj([("action", Json::from("pause"))]))?;
            res.set("perf", perf);
            let pf = m.json("perf_frame", empty_obj())?;
            res.set("perf_errors", pf.get("errors").cloned().unwrap_or(Json::Null));
            res.set("gi_info", m.json("gi_info", empty_obj())?);
            let _ = m.raw_call("world_delete", Json::obj([("path", Json::from("/crypt"))]));
            let _ = m.raw_call(
                "project_delete",
                Json::obj([("path", Json::from("assets/recipes/crypt_hollow.json"))]),
            );
            m.close();
            Ok(vstatus)
        })();
        let (_, log) = eng.stop()?;
        ve = ProcEngine::validation_errors(&log);
        res.set("validation_errors", ve.map_or(Json::Null, |n| Json::Num(n as f64)));
        vol_status = out_res?;
    }

    t.check(vol_status == "fresh", format!("sepulcra top volume status is fresh ({vol_status})"));
    t.check(ve == Some(0), format!("sepulcra validation errors: {ve:?}"));
    Ok(res)
}

pub fn gi_check(cx: &mut Cx) -> Result<String, String> {
    let exe = exe_path("specula", true);
    let game_exe = exe_path("sepulcra", true);
    if !exe.is_file() {
        return Err(format!("{} not found (cargo build --release -p specula)", exe.display()));
    }
    if !game_exe.is_file() {
        return Err(format!("{} not found (cargo build --release -p sepulcra-app)", game_exe.display()));
    }
    let out = cx.out.clone();
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let port = cx.port;
    let mut t = Tally::new(cx);
    let mut summary = Json::obj([("adapter", Json::from(ADAPTER))]);

    t.cx.say("1-4. yard: bake, determinism, leaks, staleness, write policy, sight");
    let yard = part_yard(&exe, port, &out, &mut t)?;
    summary.set("yard", yard);

    t.cx.say("5. sepulcra");
    let sep = part_sepulcra(&game_exe, port + 2, &out, &mut t)?;
    summary.set("sepulcra", sep);

    summary.set("ok", Json::Bool(t.fails.is_empty()));
    write_json(&out.join("summary.json"), &summary)?;
    t.finish("gi_check: yard and Sepulcra baked GI verified".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yard_and_corner_fixtures_match_script() {
        let yard = yard_ops();
        assert_eq!(yard.len(), 14);
        assert_eq!(text(&yard[0], "name"), Some("ground"));
        assert_eq!(text(&yard[13], "name"), Some("brazier"));
        assert_eq!(at(&yard[13], "light.range").and_then(Json::as_f64), Some(4.5));

        let corner = corner_ops();
        assert_eq!(corner.len(), 3);
        assert_eq!(text(&corner[2], "name"), Some("brazier2"));
        assert_eq!(YARD_POINTS.len(), 7);
        assert_eq!(CORNER_POINTS.len(), 5);
    }

    #[test]
    fn hollow_crypt_recipe_replaces_expected_fields_once() {
        let src = r#"{"name": "crypt", "max_triangles": 2500, "ops": [{"op": "building", "name": "crypt"}, {"op": "building", "x": 1}]}"#;
        let out = hollow_crypt_recipe(src);
        assert!(out.contains(r#""name": "crypt_hollow""#));
        assert!(out.contains(r#""max_triangles": 4000"#));
        assert_eq!(out.matches(r#""hollow": true"#).count(), 1);
        assert_eq!(out.matches(r#""name": "crypt""#).count(), 1);
    }

    #[test]
    fn box_op_computes_center_and_scale() {
        let op = box_op("hut_w", [0.0, 0.0, 0.0], [0.2, 2.4, 3.4], "#8c96a3");
        assert_eq!(at(&op, "position.0").and_then(Json::as_f64), Some(0.1));
        assert_eq!(at(&op, "position.1").and_then(Json::as_f64), Some(1.2));
        assert_eq!(at(&op, "position.2").and_then(Json::as_f64), Some(1.7));
        assert_eq!(at(&op, "scale.0").and_then(Json::as_f64), Some(0.2));
        assert_eq!(at(&op, "scale.1").and_then(Json::as_f64), Some(2.4));
        assert_eq!(at(&op, "scale.2").and_then(Json::as_f64), Some(3.4));
    }

    #[test]
    fn luminance_and_str_list_helpers_handle_missing_fields() {
        let empty = empty_obj();
        assert!(str_list(empty.get("stale")).is_empty());
        assert!(luminance_list(&empty).is_empty());
        assert_eq!(read_vec3(None, [1.0, 2.0, 3.0]), [1.0, 2.0, 3.0]);
        assert_eq!(round_n(1.23456, 2), 1.23);
    }
}
