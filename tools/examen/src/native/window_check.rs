//! Window-path regression check for the Specula engine (Windows, needs a GPU and a desktop).
//!
//! Ported from `scripts/window_check.py`. For every Vulkan adapter: start `specula` windowed with
//! `--settings off --no-activate`, build the 404-entity scene over MCP (including 400 studs, every
//! fifth glass, so per-frame GPU upload buffers must grow while another frame is in flight),
//! capture the real client window via `specula_platform::probe::shot` and encode it with
//! `specula_core::png`, collect validation messages through `sight_frame`, wait while presenting,
//! capture again, shut the engine down cleanly via `ProcEngine::stop`, and require exit code 0 with
//! zero validation errors.
//!
//! Limitation: `specula_platform::probe` intentionally exposes only read-only window queries,
//! client captures, and posted key/pointer/focus messages (guarded by
//! `crates/specula/tests/script_settings_guard.rs`). OS-level resize, minimize/restore, and
//! close-button messages are therefore not driven from here without extending `probe`. The size
//! sequence verifier and optional `--effects` / `--gpu-av` helpers are kept intact and tested.

use std::path::Path;
use std::time::Duration;

use specula_core::deflate::Level;
use specula_core::{png, Json};
#[cfg(windows)]
use specula_platform::probe;

use super::mcp::{exe_path, server_up, Mcp};
#[cfg(windows)]
use super::mcp::ProcEngine;
use super::Cx;

/// Notices GPU-assisted validation itself raises at start-up (it adjusts features and settings).
const GPU_AV_NOTICES: &[&str] = &["VALIDATION-SETTINGS", "WARNING-Setting-Limit-Adjusted"];

/// Maximum adapter index scanned in default mode (matches `range(16)` in `window_check.py`).
const MAX_ADAPTERS: u32 = 16;

/// Number of small studs in the 20 x 20 grid (every fifth one is glass).
const STUD_COUNT: usize = 400;

/// Pixel sampling stride matching `window_check.py`'s `4 * 97` byte stride.
const BLANK_SAMPLE_STRIDE: usize = 97;

/// Converts top-down BGRA pixels into tightly packed opaque RGBA8.
fn bgra_to_rgba(bgra: &[u8]) -> Vec<u8> {
    let mut rgba = Vec::with_capacity(bgra.len());
    for p in bgra.as_chunks::<4>().0 {
        rgba.extend_from_slice(&[p[2], p[1], p[0], 255]);
    }
    rgba
}

/// True when more than 2 distinct RGB triples appear at stride 97 pixels.
fn shot_is_not_blank(bgra: &[u8]) -> bool {
    let mut seen: Vec<[u8; 3]> = Vec::new();
    for p in bgra.as_chunks::<4>().0.iter().step_by(BLANK_SAMPLE_STRIDE) {
        let rgb = [p[0], p[1], p[2]];
        if !seen.contains(&rgb) {
            seen.push(rgb);
            if seen.len() > 2 {
                return true;
            }
        }
    }
    false
}

/// Encodes a top-down BGRA frame as an RGBA8 PNG file and returns whether it is non-blank.
fn write_shot_png(width: u32, height: u32, bgra: &[u8], path: &Path) -> Result<bool, String> {
    let rgba = bgra_to_rgba(bgra);
    let encoded = png::encode_rgba8(width, height, &rgba, Level::Fast);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    std::fs::write(path, encoded).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(shot_is_not_blank(bgra))
}

/// Filters out expected notices emitted by GPU-assisted validation itself.
fn filter_gpu_av_warnings(warnings: Vec<Json>, gpu_av: bool) -> Vec<Json> {
    if !gpu_av {
        return warnings;
    }
    warnings
        .into_iter()
        .filter(|w| {
            let s = w.to_string();
            !GPU_AV_NOTICES.iter().any(|n| s.contains(n))
        })
        .collect()
}

/// Checks whether an engine startup log indicates the requested adapter index does not exist.
fn adapter_out_of_range(log_text: &str) -> bool {
    log_text.contains("out of range")
}

/// Checks the full resize -> minimize -> restore client size sequence.
#[cfg_attr(not(test), allow(dead_code))]
fn check_size_sequence(sizes: &[(u32, u32)]) -> Result<(), String> {
    if sizes.len() < 4 {
        return Err(format!("expected 4 client sizes, got {sizes:?}"));
    }
    if sizes[2] != (0, 0) || sizes[3] != sizes[1] {
        return Err(format!("unexpected size sequence {sizes:?}"));
    }
    Ok(())
}

/// Checks clean exit code and the final shutdown log line (`shut down (0 validation errors)`).
fn check_clean_shutdown(exit_code: Option<i32>, log_text: &str) -> Result<(), String> {
    let last = log_text.trim().lines().last().unwrap_or("");
    if exit_code != Some(0) || !last.contains("shut down (0 validation errors)") {
        return Err(format!("shutdown: exit code {exit_code:?}, log: {last}"));
    }
    Ok(())
}

/// Computes position and look arguments for stud `i` in the 20 x 20 grid.
fn stud_spawn_args(i: usize) -> Json {
    let x = ((i % 20) as f64) * 0.3 - 2.85;
    let z = ((i / 20) as f64) * 0.3 - 2.85;
    let name = format!("stud_{i}");
    let mut pairs = vec![
        ("shape", Json::from("cube")),
        ("name", Json::from(name.as_str())),
        ("position", Json::arr([Json::from(x), Json::from(0.06), Json::from(z)])),
        ("scale", Json::from(0.12)),
    ];
    if i.is_multiple_of(5) {
        pairs.push(("material", Json::from("glass")));
        pairs.push(("opacity", Json::from(0.3)));
        pairs.push(("color", Json::from("#9fd8ff")));
    } else {
        pairs.push(("color", Json::from("#c8b070")));
    }
    Json::obj(pairs)
}

/// Arguments for `world_env` when `--effects` is enabled.
fn effects_env_args() -> Json {
    Json::obj([
        ("tonemap", Json::from(true)),
        ("shadow", Json::obj([("enabled", Json::from(true))])),
        ("ssao", Json::obj([("enabled", Json::from(true))])),
        ("bloom", Json::obj([("enabled", Json::from(true))])),
        ("fxaa", Json::from(true)),
        (
            "grading",
            Json::obj([
                ("enabled", Json::from(true)),
                ("vibrance", Json::from(-0.5)),
                ("lift", Json::arr([Json::from(-0.01), Json::from(0.0), Json::from(0.01)])),
                ("vignette", Json::from(0.3)),
                ("grain", Json::from(0.2)),
            ]),
        ),
    ])
}

/// Populates the 404-entity regression scene (ground, tower, orb, crate, and 400 studs).
fn build_scene(mcp: &mut Mcp, effects: bool) -> Result<(), String> {
    mcp.call(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("quad")),
            ("name", Json::from("ground")),
            ("scale", Json::arr([Json::from(8.0), Json::from(1.0), Json::from(8.0)])),
            ("color", Json::from("#3a5f3a")),
        ]),
    )?;
    mcp.call(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("cube")),
            ("name", Json::from("tower")),
            ("position", Json::arr([Json::from(0.0), Json::from(0.75), Json::from(0.0)])),
            ("scale", Json::arr([Json::from(1.2), Json::from(1.5), Json::from(1.2)])),
            ("color", Json::from("#8a8f99")),
        ]),
    )?;
    mcp.call(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("sphere")),
            ("name", Json::from("orb")),
            ("position", Json::arr([Json::from(0.0), Json::from(2.0), Json::from(0.0)])),
            ("scale", Json::from(0.8)),
            ("color", Json::from("#ffb02e")),
        ]),
    )?;
    mcp.call(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("cube")),
            ("name", Json::from("crate")),
            ("position", Json::arr([Json::from(2.2), Json::from(0.3), Json::from(1.2)])),
            ("rotation_deg", Json::arr([Json::from(0.0), Json::from(30.0), Json::from(0.0)])),
            ("scale", Json::from(0.6)),
            ("color", Json::from("#a0522d")),
        ]),
    )?;
    for i in 0..STUD_COUNT {
        mcp.call("world_spawn", stud_spawn_args(i))?;
    }
    if effects {
        mcp.call("world_env", effects_env_args())?;
    }
    Ok(())
}

/// Captures `sight_frame` at 640x360 and returns its validation warnings list.
fn frame_warnings(mcp: &mut Mcp) -> Result<Vec<Json>, String> {
    let packet = mcp.frame(Json::obj([
        ("width", Json::from(640)),
        ("height", Json::from(360)),
    ]))?;
    Ok(packet
        .get("warnings")
        .and_then(Json::as_array)
        .map(<[Json]>::to_vec)
        .unwrap_or_default())
}

#[cfg(windows)]
fn check_adapter(
    cx: &mut Cx,
    exe: &Path,
    adapter: u32,
    out: &Path,
    port: u64,
    gpu_av: bool,
    effects: bool,
) -> Result<Option<bool>, String> {
    let log_path = out.join(format!("engine_adapter{adapter}.log"));
    let adapter_str = adapter.to_string();
    let captures = out.join("captures").to_string_lossy().into_owned();
    let args = [
        "--settings",
        "off",
        "--no-activate",
        "--adapter",
        &adapter_str,
        "--size",
        "960x540",
        "--captures",
        &captures,
    ];
    let mut eng = match ProcEngine::start(exe, port, &log_path, &args, out) {
        Ok(e) => e,
        Err(err) => {
            let text = std::fs::read_to_string(&log_path).unwrap_or_default();
            if adapter_out_of_range(&text) {
                return Ok(None);
            }
            cx.say(format!("adapter {adapter}: engine exited early: {err}"));
            return Ok(Some(false));
        }
    };

    let mut problems: Vec<String> = Vec::new();
    let mut mcp = eng.mcp("window-check")?;
    let info = mcp.json("engine_info", Json::obj([] as [(&str, Json); 0]))?;
    let gpu_name = info
        .get("gpu")
        .and_then(|g| g.get("name"))
        .and_then(Json::as_str)
        .unwrap_or("?");
    let validation = info.get("validation").and_then(Json::as_bool) == Some(true);
    cx.say(format!(
        "adapter {adapter}: {gpu_name} (validation {})",
        if validation { "on" } else { "OFF" }
    ));
    if !validation {
        problems.push(
            "validation layer not active: install the Vulkan SDK for a meaningful check".to_owned(),
        );
    }

    build_scene(&mut mcp, effects)?;
    let mut warnings = frame_warnings(&mut mcp)?;

    std::thread::sleep(Duration::from_secs(1));
    let mut hwnd = None;
    for _ in 0..50 {
        hwnd = probe::window_of(eng.pid());
        if hwnd.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let Some(hwnd) = hwnd else {
        cx.say(format!("adapter {adapter}: engine window not found"));
        drop(mcp);
        let _ = eng.stop();
        return Ok(Some(false));
    };

    let shot0_path = out.join(format!("window_adapter{adapter}_initial.png"));
    let shot1_path = out.join(format!("window_adapter{adapter}_after.png"));

    let shot0 = probe::shot(hwnd)?;
    if !write_shot_png(shot0.width, shot0.height, &shot0.bgra, &shot0_path)? {
        problems.push(format!("initial window capture is blank: {}", shot0_path.display()));
    }
    let size0 = probe::client_size(hwnd)?;

    // Wait while the window keeps presenting, then capture again. OS-level resize, minimize, and
    // restore are not exposed by `specula_platform::probe` (and `script_settings_guard.rs` locks
    // its import list), so we record the limitation explicitly rather than bypassing probe.
    std::thread::sleep(Duration::from_secs(1));
    let shot1 = probe::shot(hwnd)?;
    if !write_shot_png(shot1.width, shot1.height, &shot1.bgra, &shot1_path)? {
        problems.push(format!("second window capture is blank: {}", shot1_path.display()));
    }
    let size1 = probe::client_size(hwnd)?;
    cx.say(format!(
        "  client sizes: {}x{} -> {}x{} (note: resize/minimize/restore not driven; probe omits those OS calls)",
        size0.0, size0.1, size1.0, size1.1
    ));
    if size0.0 == 0 || size0.1 == 0 || size1 != size0 {
        problems.push(format!("unexpected client size sequence: {size0:?} -> {size1:?}"));
    }

    warnings.extend(frame_warnings(&mut mcp)?);
    let warnings = filter_gpu_av_warnings(warnings, gpu_av);
    if !warnings.is_empty() {
        let shown: Vec<String> = warnings.iter().map(Json::to_string).collect();
        problems.push(format!("validation warnings: {}", shown.join("; ")));
    }

    drop(mcp);
    let (exit_code, shutdown_log) = eng.stop()?;
    if let Err(e) = check_clean_shutdown(exit_code, &shutdown_log) {
        problems.push(e);
    }

    cx.say(format!(
        "  screenshots: {}, {}",
        shot0_path.file_name().unwrap_or_default().to_string_lossy(),
        shot1_path.file_name().unwrap_or_default().to_string_lossy()
    ));
    for p in &problems {
        cx.say(format!("  PROBLEM: {p}"));
    }
    cx.say(if problems.is_empty() {
        "  CLEAN".to_owned()
    } else {
        "  NOT CLEAN".to_owned()
    });
    Ok(Some(problems.is_empty()))
}

/// Runs the window-path regression check across all available Vulkan adapters.
#[cfg(windows)]
pub fn window_check(cx: &mut Cx) -> Result<String, String> {
    let exe = exe_path("specula", false);
    if !exe.is_file() {
        return Err(format!(
            "window_check: {} not found (cargo build -p specula)",
            exe.display()
        ));
    }
    if server_up(cx.port) {
        return Err(format!(
            "window_check: something is already serving on port {}; stop it or pick another",
            cx.port
        ));
    }
    let out = cx.out.clone();
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;

    let mut clean_count = 0usize;
    let mut total = 0usize;
    let mut failed: Vec<u32> = Vec::new();
    for adapter in 0..MAX_ADAPTERS {
        match check_adapter(cx, &exe, adapter, &out, cx.port, false, false)? {
            None => break,
            Some(true) => {
                total += 1;
                clean_count += 1;
            }
            Some(false) => {
                total += 1;
                failed.push(adapter);
            }
        }
    }
    if total == 0 {
        return Err("window_check: no adapters checked".to_owned());
    }
    let summary = format!(
        "{clean_count}/{total} adapters clean; screenshots in {}",
        out.display()
    );
    if failed.is_empty() {
        Ok(summary)
    } else {
        Err(format!("{summary}; failed adapters: {failed:?}"))
    }
}

/// On non-Windows platforms, `window_check` reports that it is Windows-only.
#[cfg(not(windows))]
pub fn window_check(_cx: &mut Cx) -> Result<String, String> {
    let _ = (
        exe_path,
        server_up,
        build_scene,
        frame_warnings,
        write_shot_png,
        filter_gpu_av_warnings,
        adapter_out_of_range,
        check_clean_shutdown,
        MAX_ADAPTERS,
        Duration::from_secs,
    );
    Err("window_check: Windows only".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_bgra_to_opaque_rgba_and_round_trips_png() {
        let (w, h) = (4u32, 3u32);
        let mut bgra = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for x in 0..w {
                let b = (x * 40) as u8;
                let g = (y * 60) as u8;
                let r = ((x + y) * 30) as u8;
                bgra.extend_from_slice(&[b, g, r, 0]);
            }
        }
        let rgba = bgra_to_rgba(&bgra);
        assert_eq!(&rgba[0..4], &[0, 0, 0, 255]);
        assert_eq!(&rgba[4..8], &[30, 0, 40, 255]);

        let encoded = png::encode_rgba8(w, h, &rgba, Level::Fast);
        let decoded = png::decode(&encoded).unwrap();
        assert_eq!((decoded.width, decoded.height), (w, h));
        assert_eq!(decoded.rgba, rgba);
    }

    #[test]
    fn detects_blank_and_non_blank_frames_at_stride_97() {
        let solid = vec![10u8; 4 * 400];
        assert!(!shot_is_not_blank(&solid));

        let mut two = vec![10u8; 4 * 400];
        two[97 * 4] = 200;
        assert!(!shot_is_not_blank(&two));

        let mut three = two;
        three[194 * 4 + 1] = 250;
        assert!(shot_is_not_blank(&three));
    }

    #[test]
    fn filters_gpu_av_notices_only_when_enabled() {
        let ws = vec![
            Json::from("VALIDATION-SETTINGS: adjusted"),
            Json::from("WARNING-Setting-Limit-Adjusted: foo"),
            Json::from("VUID-real-error"),
        ];
        assert_eq!(filter_gpu_av_warnings(ws.clone(), false).len(), 3);
        let kept = filter_gpu_av_warnings(ws, true);
        assert_eq!(kept, vec![Json::from("VUID-real-error")]);
    }

    #[test]
    fn checks_adapter_out_of_range_and_clean_shutdown() {
        assert!(adapter_out_of_range("error: adapter 2 out of range"));
        assert!(!adapter_out_of_range("GPU init failed"));

        assert!(check_clean_shutdown(Some(0), "init\nshut down (0 validation errors)\n").is_ok());
        assert!(check_clean_shutdown(Some(1), "shut down (0 validation errors)").is_err());
        assert!(check_clean_shutdown(Some(0), "shut down (2 validation errors)").is_err());
        assert!(check_clean_shutdown(None, "crashed").is_err());
    }

    #[test]
    fn checks_size_sequence_rule() {
        assert!(check_size_sequence(&[(960, 540), (1224, 721), (0, 0), (1224, 721)]).is_ok());
        assert!(check_size_sequence(&[(960, 540), (1224, 721), (10, 10), (1224, 721)]).is_err());
        assert!(check_size_sequence(&[(960, 540), (1224, 721), (0, 0), (960, 540)]).is_err());
        assert!(check_size_sequence(&[(960, 540), (1224, 721)]).is_err());
    }

    #[test]
    fn builds_stud_grid_with_every_fifth_glass() {
        let s0 = stud_spawn_args(0);
        assert_eq!(s0.get("name").and_then(Json::as_str), Some("stud_0"));
        assert_eq!(s0.get("material").and_then(Json::as_str), Some("glass"));
        assert_eq!(s0.get("opacity").and_then(Json::as_f64), Some(0.3));
        assert_eq!(s0.get("color").and_then(Json::as_str), Some("#9fd8ff"));

        let s1 = stud_spawn_args(1);
        assert!(s1.get("material").is_none());
        assert_eq!(s1.get("color").and_then(Json::as_str), Some("#c8b070"));

        let s399 = stud_spawn_args(399);
        let pos = s399.get("position").and_then(Json::as_array).unwrap();
        assert!((pos[0].as_f64().unwrap() - 2.85).abs() < 1e-9);
        assert!((pos[1].as_f64().unwrap() - 0.06).abs() < 1e-9);
        assert!((pos[2].as_f64().unwrap() - 2.85).abs() < 1e-9);
    }

    #[test]
    fn builds_effects_env_args() {
        let e = effects_env_args();
        assert_eq!(e.get("tonemap").and_then(Json::as_bool), Some(true));
        assert_eq!(e.get("fxaa").and_then(Json::as_bool), Some(true));
        assert_eq!(
            e.get("shadow").and_then(|v| v.get("enabled")).and_then(Json::as_bool),
            Some(true)
        );
        assert_eq!(
            e.get("grading").and_then(|v| v.get("vignette")).and_then(Json::as_f64),
            Some(0.3)
        );
    }
}
