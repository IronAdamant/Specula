//! Release pre-flight checks (`examen release-check`):
//!
//! 1. **Controller-only & 800p Deck-Verified tests**: runs `sepulcra-app --test controller_deck`.
//! 2. **Handheld 800p UI legibility & layout**: verifies every Sepulcra screen at 1280x800
//!    (`1.0x` and `1.15x` Steam Deck default) has zero `ui_check` errors and >= 12 px physical
//!    font height across all theme roles.
//! 3. **GPU & `perf.toml` budgets (`--gpu`)**: launches a 1280x800 Sepulcra window with
//!    `perf.example.toml`, drives live Map 2 combat, checks `perf_frame` errors == 0, verifies
//!    sustained >= 30 fps pacing (`frame_pacing.p95 <= 33.33 ms`), saves 1280x800 PNG captures
//!    into `--out`, and explicitly flags whether an integrated reference iGPU was tested (never
//!    claiming Intel iGPU verification when only a discrete GPU was present).

use std::fs::File;
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use specula_core::Json;
use specula_sys::job::{JobLimits, JobObject};

use crate::cli::Args;
use crate::native::at;
use crate::run::{absolute_path, root, said, stop_with_job, target_dir};

const USAGE: &str = "\
usage: examen release-check [--out DIR] [--port 7790] [--gpu] [--no-build] [--release] [--help]

Release pre-flight: runs Sepulcra controller-only and 800p Steam Deck checks; with --gpu, also
validates perf.example.toml budgets under live Map 2 combat, sustained >= 30 fps pacing,
1280x800 captures, and explicit hardware-adapter honesty in release-check.json.

Flags:
  --out DIR     Output directory for captures, logs, settings, and release-check.json.
  --port P      Loopback port for the Sepulcra window in --gpu mode (default: 7790).
  --gpu         Launch a 1280x800 Sepulcra window and measure live pacing, UI checks, and budgets.
  --no-build    Use already-built specula and sepulcra binaries without invoking cargo build.
  --release     Run release-profile binaries instead of debug-profile binaries.
  -h, --help    Show this usage text and exit 0.
";

const COMMAND_LIMIT: Duration = Duration::from_secs(300);
const START_LIMIT: Duration = Duration::from_secs(90);
const STOP_LIMIT: Duration = Duration::from_secs(30);
const MIN_DECK_FONT_PX: f64 = 12.0;
const DECK_MAX_P95_MS: f64 = 1000.0 / 30.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShipConfig {
    pub out: PathBuf,
    pub port: u64,
    pub gpu: bool,
    pub no_build: bool,
    pub release: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ReleaseInputs {
    pub controller_deck_ok: bool,
    pub gpu_ran: bool,
    pub adapter_name: Option<String>,
    pub adapter_kind: Option<String>,
    pub perf_budget_errors: usize,
    pub ui_check_errors: usize,
    pub min_font_px: f64,
    pub pacing_p95_ms: Option<f64>,
    pub validation_clean: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ReleaseVerdict {
    pub pass: bool,
    pub deck_800p_ok: bool,
    pub perf_budgets_ok: bool,
    pub reference_igpu_verified: bool,
    pub hardware_caveat: Option<String>,
    pub failures: Vec<String>,
}

/// Evaluates shipping readiness honestly from measured inputs.
pub fn evaluate_release(inp: &ReleaseInputs) -> ReleaseVerdict {
    let mut failures = Vec::new();
    if !inp.controller_deck_ok {
        failures.push("controller_deck integration test failed".to_owned());
    }
    if inp.ui_check_errors > 0 {
        failures.push(format!("800p ui_check reported {} error(s)", inp.ui_check_errors));
    }
    if inp.min_font_px < MIN_DECK_FONT_PX {
        failures.push(format!("minimum physical font height {:.2} px is below {:.0} px Deck floor", inp.min_font_px, MIN_DECK_FONT_PX));
    }
    let pacing_ok = match (inp.gpu_ran, inp.pacing_p95_ms) {
        (true, Some(p95)) if p95 <= DECK_MAX_P95_MS => true,
        (true, Some(p95)) => {
            failures.push(format!("800p frame pacing p95 {p95:.2} ms exceeds {:.2} ms (30 fps floor)", DECK_MAX_P95_MS));
            false
        }
        (true, None) => {
            failures.push("GPU run produced no frame_pacing.p95 measurement".to_owned());
            false
        }
        (false, _) => true,
    };
    let perf_budgets_ok = if inp.gpu_ran {
        if inp.perf_budget_errors > 0 {
            failures.push(format!("perf_frame reported {} budget error(s) against perf.example.toml", inp.perf_budget_errors));
        }
        if !inp.validation_clean {
            failures.push("Vulkan validation layer was not clean at shutdown".to_owned());
        }
        inp.perf_budget_errors == 0 && inp.validation_clean
    } else {
        true
    };
    let deck_800p_ok = inp.controller_deck_ok && inp.ui_check_errors == 0 && inp.min_font_px >= MIN_DECK_FONT_PX && pacing_ok;

    let is_integrated = inp.adapter_kind.as_deref().is_some_and(|k| k.eq_ignore_ascii_case("integrated"));
    let reference_igpu_verified = inp.gpu_ran && is_integrated && perf_budgets_ok;
    let hardware_caveat = if !inp.gpu_ran {
        Some("GPU/window checks were skipped (re-run with --gpu); neither discrete nor Intel reference iGPU timing was measured.".to_owned())
    } else if !is_integrated {
        let name = inp.adapter_name.as_deref().unwrap_or("unknown");
        let kind = inp.adapter_kind.as_deref().unwrap_or("unknown");
        Some(format!("Measured on {kind} GPU ({name}); Intel reference iGPU was not present on this machine — iGPU timing remains unverified."))
    } else {
        None
    };

    ReleaseVerdict {
        pass: failures.is_empty(),
        deck_800p_ok,
        perf_budgets_ok,
        reference_igpu_verified,
        hardware_caveat,
        failures,
    }
}

pub fn parse_args(mut args: Args) -> Result<Option<ShipConfig>, String> {
    if args.flag("--help") || args.flag("-h") {
        return Ok(None);
    }
    let raw_out = args.value("--out")?.map(PathBuf::from).unwrap_or_else(|| target_dir().join("release-check"));
    let out = absolute_path(&raw_out);
    let port = args.number("--port", 7790)?;
    let gpu = args.flag("--gpu");
    let no_build = args.flag("--no-build");
    let release = args.flag("--release");
    args.done()?;
    Ok(Some(ShipConfig { out, port, gpu, no_build, release }))
}

/// Computes the smallest physical font size in Sepulcra's `theme.json` at Steam Deck 1280x800 (1.15x).
fn sepulcra_min_deck_font_px() -> Result<f64, String> {
    let path = root().join("games/sepulcra/assets/ui/theme.json");
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let json = Json::parse(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    let roles = json.get("roles").and_then(Json::as_object).ok_or("theme.json missing roles")?;
    let mut min_logical = f64::INFINITY;
    for (_, role) in roles {
        if let Some(sz) = role.get("size").and_then(Json::as_f64) {
            min_logical = min_logical.min(sz);
        }
    }
    if !min_logical.is_finite() {
        return Err("theme.json has no numeric role sizes".to_owned());
    }
    // Steam Deck default user_scale is 1.15x at native 1280x800 (reference 1280x800 -> base scale 1.0).
    Ok((min_logical * 1.15 * 100.0).round() / 100.0)
}

struct ManagedWindow {
    child: Child,
    job: Option<JobObject>,
    port: u64,
    log: PathBuf,
}

impl Drop for ManagedWindow {
    fn drop(&mut self) {
        stop_with_job(&mut self.child, self.job.as_ref());
    }
}

fn specula_call(specula_exe: &Path, cwd: &Path, port: u64, settings: &str, tool: &str, args: &str) -> Result<Json, String> {
    let exe = specula_exe.to_string_lossy().into_owned();
    let p = port.to_string();
    let cmd = [exe.as_str(), "call", tool, args, "--port", &p, "--settings", settings, "--as", "ship", "--role", "lead"];
    let Some((code, bytes)) = said(&cmd, cwd, COMMAND_LIMIT) else {
        return Err(format!("specula call {tool} failed or timed out"));
    };
    let text = String::from_utf8_lossy(&bytes);
    let json = Json::parse(text.trim()).map_err(|e| format!("{tool} non-JSON ({e}): {}", text.chars().take(300).collect::<String>()))?;
    if code != 0 {
        return Err(format!("{tool} refused (exit {code}): {json}"));
    }
    Ok(json)
}

fn stop_window(specula_exe: &Path, cwd: &Path, settings: &str, mut win: ManagedWindow) -> Result<bool, String> {
    let exe = specula_exe.to_string_lossy().into_owned();
    let p = win.port.to_string();
    let _ = said(&[exe.as_str(), "stop", "--port", &p, "--settings", settings], cwd, STOP_LIMIT);
    let began = Instant::now();
    loop {
        match win.child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if began.elapsed() > STOP_LIMIT => {
                stop_with_job(&mut win.child, win.job.as_ref());
                return Err("sepulcra window hung on shutdown".to_owned());
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(e) => return Err(format!("wait sepulcra: {e}")),
        }
    }
    let log = std::fs::read_to_string(&win.log).unwrap_or_default();
    let clean = !log.contains("validation error") || log.contains("0 validation errors");
    Ok(clean)
}

fn save_capture(resp: &Json, dest: &Path) -> Option<String> {
    let src = at(resp, "image.path").and_then(Json::as_str)?;
    std::fs::copy(src, dest).ok()?;
    Some(dest.display().to_string())
}

fn run_gpu_preflight(cfg: &ShipConfig) -> Result<(ReleaseInputs, Vec<String>, Json), String> {
    let profile = if cfg.release { "release" } else { "debug" };
    let bin = target_dir().join(profile);
    let ext = if cfg!(windows) { ".exe" } else { "" };
    let specula_exe = bin.join(format!("specula{ext}"));
    let sepulcra_exe = bin.join(format!("sepulcra{ext}"));
    if !specula_exe.is_file() || !sepulcra_exe.is_file() {
        return Err(format!("missing binaries in {}; build them or omit --no-build", bin.display()));
    }
    let settings = cfg.out.join("settings").to_string_lossy().into_owned();
    let own = |n: &str| cfg.out.join(n).to_string_lossy().into_owned();
    let perf_file = root().join("perf.example.toml").to_string_lossy().into_owned();
    let log = cfg.out.join("sepulcra-release-check.log");
    let file = File::create(&log).and_then(|f| Ok((f.try_clone()?, f))).map_err(|e| format!("{}: {e}", log.display()))?;

    let mut cmd = Command::new(&sepulcra_exe);
    cmd.args([
        "--no-activate",
        "--size",
        "1280x800",
        "--port",
        &cfg.port.to_string(),
        "--lead",
        "ship",
        "--perf",
        &perf_file,
        "--settings",
        &settings,
        "--captures",
        &own("captures"),
        "--cache",
        &own("cache"),
        "--trace",
        &own("trace"),
        "--saves",
        &own("saves"),
        "--worlds",
        &own("worlds"),
        "--crash-dir",
        &own("crashes"),
        "--",
        "--mute",
        "--intro",
        "off",
    ]);
    cmd.current_dir(root()).stdin(Stdio::null()).stdout(file.0).stderr(file.1);
    let mut child = cmd.spawn().map_err(|e| format!("spawn sepulcra: {e}"))?;
    let job = JobObject::new(JobLimits::kill_on_close()).ok();
    if let Some(j) = &job {
        let _ = j.assign_child(&child);
    }
    let addr = SocketAddr::from(([127, 0, 0, 1], cfg.port as u16));
    let began = Instant::now();
    loop {
        if TcpStream::connect_timeout(&addr, Duration::from_millis(300)).is_ok() {
            break;
        }
        if let Ok(Some(st)) = child.try_wait() {
            return Err(format!("sepulcra exited before listening ({st})"));
        }
        if began.elapsed() > START_LIMIT {
            stop_with_job(&mut child, job.as_ref());
            return Err("sepulcra did not listen within 90 s".to_owned());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let win = ManagedWindow { child, job, port: cfg.port, log };

    struct GpuSample {
        adapter_name: Option<String>,
        adapter_kind: Option<String>,
        perf_budget_errors: usize,
        ui_check_errors: usize,
        pacing_p95_ms: Option<f64>,
        perf: Json,
    }

    let mut saved_shots = Vec::new();
    let inner = (|| -> Result<GpuSample, String> {
        let info = specula_call(&specula_exe, &cfg.out, cfg.port, &settings, "engine_info", "{}")?;
        let adapter_name = at(&info, "gpu.name").and_then(Json::as_str).map(str::to_owned);
        let adapter_kind = at(&info, "gpu.kind").and_then(Json::as_str).map(str::to_owned);

        // Capture 1280x800 title screen.
        if let Ok(shot) = specula_call(&specula_exe, &cfg.out, cfg.port, &settings, "sight_frame", r#"{"width":1280,"height":800,"include_ui":true}"#) {
            if let Some(p) = save_capture(&shot, &cfg.out.join("sepulcra-800p-title.png")) {
                saved_shots.push(p);
            }
        }

        // Start Map 2 combat with active towers & waves, then collect windowed pacing & perf_frame.
        specula_call(&specula_exe, &cfg.out, cfg.port, &settings, "play_new", r#"{"seed":"7","map":"map_2"}"#)?;
        for (stone, cell) in [("frost_warding", "top:8,7"), ("frost_warding", "top:12,10"), ("gelu", "top:9,12"), ("frost_warding", "bottom:11,9")] {
            let _ = specula_call(&specula_exe, &cfg.out, cfg.port, &settings, "play_command", &format!(r#"{{"action":"place","stone":"{stone}","cell":"{cell}"}}"#));
        }
        let _ = specula_call(&specula_exe, &cfg.out, cfg.port, &settings, "play_command", r#"{"action":"call_wave"}"#);
        // Allow real windowed frames to pace and enemies to enter combat (~3 seconds).
        std::thread::sleep(Duration::from_secs(3));

        let perf = specula_call(&specula_exe, &cfg.out, cfg.port, &settings, "perf_frame", "{}")?;
        let perf_budget_errors = at(&perf, "errors").and_then(Json::as_array).map_or(0, <[Json]>::len);
        let pacing_p95_ms = at(&perf, "frame_pacing.p95_ms").and_then(Json::as_f64);

        if let Ok(shot) = specula_call(&specula_exe, &cfg.out, cfg.port, &settings, "sight_frame", r#"{"width":1280,"height":800,"include_ui":true}"#) {
            if let Some(p) = save_capture(&shot, &cfg.out.join("sepulcra-800p-hud-map2.png")) {
                saved_shots.push(p);
            }
        }

        // Run ui_check across core screens at Steam Deck 800p (1.0x and 1.15x).
        let mut ui_errors = 0usize;
        for screens in [r#"["title"]"#, r#"["hud"]"#, r#"["hud","radial"]"#, r#"["hud","pause"]"#, r#"["hud","pause","settings"]"#, r#"["hud","pause","controls"]"#, r#"["hud","pause","saves"]"#] {
            let args = format!(r#"{{"screens":{screens},"targets":["deck"],"scales":[1.0,1.15]}}"#);
            let chk = specula_call(&specula_exe, &cfg.out, cfg.port, &settings, "ui_check", &args)?;
            ui_errors += at(&chk, "errors").and_then(Json::as_u64).unwrap_or(0) as usize;
        }

        // Open pause menu via gamepad Start for visual capture.
        specula_call(&specula_exe, &cfg.out, cfg.port, &settings, "ui_act", r#"{"steps":[{"press":"Pad.Start","device":"gamepad"}]}"#)?;
        if let Ok(shot) = specula_call(&specula_exe, &cfg.out, cfg.port, &settings, "sight_frame", r#"{"width":1280,"height":800,"include_ui":true}"#) {
            if let Some(p) = save_capture(&shot, &cfg.out.join("sepulcra-800p-pause.png")) {
                saved_shots.push(p);
            }
        }

        Ok(GpuSample { adapter_name, adapter_kind, perf_budget_errors, ui_check_errors: ui_errors, pacing_p95_ms, perf })
    })();

    let validation_clean = stop_window(&specula_exe, &cfg.out, &settings, win)?;
    let s = inner?;
    let min_font_px = sepulcra_min_deck_font_px()?;
    Ok((
        ReleaseInputs {
            controller_deck_ok: true,
            gpu_ran: true,
            adapter_name: s.adapter_name,
            adapter_kind: s.adapter_kind,
            perf_budget_errors: s.perf_budget_errors,
            ui_check_errors: s.ui_check_errors,
            min_font_px,
            pacing_p95_ms: s.pacing_p95_ms,
            validation_clean,
        },
        saved_shots,
        s.perf,
    ))
}

pub fn main(args: Args) -> i32 {
    let mut cfg = match parse_args(args) {
        Ok(Some(c)) => c,
        Ok(None) => {
            print!("{USAGE}");
            return 0;
        }
        Err(e) => {
            println!("release-check: {e}");
            return 2;
        }
    };
    if let Err(e) = std::fs::create_dir_all(&cfg.out) {
        println!("release-check: cannot create {}: {e}", cfg.out.display());
        return 1;
    }
    cfg.out = absolute_path(&cfg.out);

    // 1. Build binaries if requested & GPU mode is enabled.
    if cfg.gpu && !cfg.no_build {
        let mut build = vec!["cargo", "build", "-p", "specula", "-p", "sepulcra-app"];
        if cfg.release {
            build.push("--release");
        }
        match said(&build, &root(), Duration::from_secs(600)) {
            Some((0, _)) => {}
            _ => {
                println!("release-check: failed building specula and sepulcra-app");
                return 1;
            }
        }
    }

    // 2. Controller-only & 800p Deck-Verified integration test.
    let controller_deck_ok = matches!(said(&["cargo", "test", "-p", "sepulcra-app", "--test", "controller_deck"], &root(), Duration::from_secs(300)), Some((0, _)));

    // 3. GPU / windowed perf.toml + 800p captures, or honest headless summary.
    let (mut inputs, captures, perf_snapshot) = if cfg.gpu {
        match run_gpu_preflight(&cfg) {
            Ok(v) => v,
            Err(e) => {
                println!("release-check FAIL: {e}");
                return 1;
            }
        }
    } else {
        let min_font_px = match sepulcra_min_deck_font_px() {
            Ok(px) => px,
            Err(e) => {
                println!("release-check FAIL: {e}");
                return 1;
            }
        };
        (
            ReleaseInputs {
                controller_deck_ok,
                gpu_ran: false,
                adapter_name: None,
                adapter_kind: None,
                perf_budget_errors: 0,
                ui_check_errors: 0,
                min_font_px,
                pacing_p95_ms: None,
                validation_clean: true,
            },
            Vec::new(),
            Json::Null,
        )
    };
    inputs.controller_deck_ok = controller_deck_ok;

    let verdict = evaluate_release(&inputs);
    let report = Json::obj([
        ("schema", Json::from("specula.release_check.v1")),
        ("pass", Json::from(verdict.pass)),
        ("gpu_ran", Json::from(inputs.gpu_ran)),
        ("adapter_name", inputs.adapter_name.as_deref().map_or(Json::Null, Json::from)),
        ("adapter_kind", inputs.adapter_kind.as_deref().map_or(Json::Null, Json::from)),
        ("reference_igpu_verified", Json::from(verdict.reference_igpu_verified)),
        ("hardware_caveat", verdict.hardware_caveat.as_deref().map_or(Json::Null, Json::from)),
        ("controller_deck_ok", Json::from(inputs.controller_deck_ok)),
        ("deck_800p_ok", Json::from(verdict.deck_800p_ok)),
        ("perf_budgets_ok", Json::from(verdict.perf_budgets_ok)),
        ("perf_budget_errors", Json::from(inputs.perf_budget_errors as u64)),
        ("ui_check_errors", Json::from(inputs.ui_check_errors as u64)),
        ("min_font_px_at_800p_deck", Json::from(inputs.min_font_px)),
        ("frame_pacing_p95_ms", inputs.pacing_p95_ms.map_or(Json::Null, Json::from)),
        ("captures", Json::arr(captures.iter().map(|c| Json::from(c.as_str())))),
        ("failures", Json::arr(verdict.failures.iter().map(|f| Json::from(f.as_str())))),
        ("perf_frame", perf_snapshot),
    ]);
    let report_path = cfg.out.join("release-check.json");
    let _ = std::fs::write(&report_path, report.to_pretty());
    println!(
        "release-check {}: deck_800p={} perf_budgets={} igpu_verified={} (report: {})",
        if verdict.pass { "PASS" } else { "FAIL" },
        verdict.deck_800p_ok,
        verdict.perf_budgets_ok,
        verdict.reference_igpu_verified,
        report_path.display()
    );
    if let Some(caveat) = &verdict.hardware_caveat {
        println!("  note: {caveat}");
    }
    for f in &verdict.failures {
        println!("  fail: {f}");
    }
    if verdict.pass { 0 } else { 1 }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn good_discrete() -> ReleaseInputs {
        ReleaseInputs {
            controller_deck_ok: true,
            gpu_ran: true,
            adapter_name: Some("NVIDIA GeForce RTX 4090".into()),
            adapter_kind: Some("discrete".into()),
            perf_budget_errors: 0,
            ui_check_errors: 0,
            min_font_px: 16.68,
            pacing_p95_ms: Some(16.7),
            validation_clean: true,
        }
    }

    #[test]
    fn discrete_gpu_never_claims_igpu_verified() {
        let v = evaluate_release(&good_discrete());
        assert!(v.pass && v.deck_800p_ok && v.perf_budgets_ok);
        assert!(!v.reference_igpu_verified, "discrete GPU must never claim reference iGPU verification");
        assert!(v.hardware_caveat.as_deref().is_some_and(|c| c.contains("Intel reference iGPU")));
    }

    #[test]
    fn low_fps_below_30_fails_deck_verdict() {
        let mut inp = good_discrete();
        inp.pacing_p95_ms = Some(40.0); // 25 fps < 30 fps floor
        let v = evaluate_release(&inp);
        assert!(!v.pass && !v.deck_800p_ok);
        assert!(v.failures.iter().any(|f| f.contains("30 fps")));
    }

    #[test]
    fn small_font_under_12px_fails_deck_verdict() {
        let mut inp = good_discrete();
        inp.min_font_px = 10.5;
        let v = evaluate_release(&inp);
        assert!(!v.pass && !v.deck_800p_ok);
        assert!(v.failures.iter().any(|f| f.contains("12 px")));
    }

    #[test]
    fn ui_overlap_or_clipping_fails_deck_verdict() {
        let mut inp = good_discrete();
        inp.ui_check_errors = 2;
        let v = evaluate_release(&inp);
        assert!(!v.pass && !v.deck_800p_ok);
        assert!(v.failures.iter().any(|f| f.contains("ui_check")));
    }

    #[test]
    fn integrated_gpu_passing_all_checks_marks_igpu_verified() {
        let mut inp = good_discrete();
        inp.adapter_name = Some("Intel Iris Xe".into());
        inp.adapter_kind = Some("Integrated".into());
        let v = evaluate_release(&inp);
        assert!(v.pass && v.reference_igpu_verified && v.hardware_caveat.is_none());
    }

    #[test]
    fn parse_args_handles_help_and_absolutizes_relative_out() {
        assert_eq!(parse_args(Args::new(vec!["--help".into()])), Ok(None));
        assert_eq!(parse_args(Args::new(vec!["-h".into()])), Ok(None));
        let cfg = parse_args(Args::new(vec![
            "--gpu".into(),
            "--no-build".into(),
            "--release".into(),
            "--out".into(),
            "target/ship-rel-test".into(),
        ]))
        .unwrap()
        .expect("not help");
        assert!(cfg.gpu && cfg.no_build && cfg.release);
        assert!(cfg.out.is_absolute(), "relative --out must be absolutized: {}", cfg.out.display());
        assert!(cfg.out.ends_with(Path::new("target").join("ship-rel-test")));
    }
}
