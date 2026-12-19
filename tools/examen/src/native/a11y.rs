//! `a11y_check`: accessibility and Sepulcra's shell end to end (`docs/design/ACCESSIBILITY.md`),
//! ported from `scripts/a11y_check.py`.
//!
//! Runs three Sepulcra engines:
//! 1. **Engine A (windowed, named settings folder, null audio):** title hold, plain 100% display
//!    scale, saved settings & deuteranopia colour separation, rebinding refusals and `Key.G` bind,
//!    full `ui_check` matrix (5 visions x 5 text sizes x 4 screen sets x 4 targets x 3 scales),
//!    Steam Deck handheld profile and 175% laptop limited/disabled options, intro cutscene with
//!    `timeline:` audio cue, captions and subtitle screen, `perf_capture`, and gamepad pause.
//! 2. **Engine B (windowed, same settings folder):** confirms saved settings and binding return,
//!    writes two back-to-back volume updates (`0.25` then `0.75`), activates Quit via
//!    `specula_platform::probe` pointer messages, waits up to 20 s for clean exit, verifies zero
//!    validation errors, and checks `volume == 0.75` reached `settings.json`.
//! 3. **Engine C (headless, no `--settings`):** confirms settings store is `off` and no title shows.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use specula_core::Json;
use specula_platform::probe;

use super::mcp::{exe_path, remove_tree, server_up, url_for, Mcp, ProcEngine, Tally};
use super::{at, text, Cx};
use crate::run::stop_tree;

const ADAPTER: &str = "integrated";
const VISIONS: &[&str] = &[
    "standard",
    "deuteranopia",
    "protanopia",
    "tritanopia",
    "high_contrast",
];
const TEXT_SIZES: &[f64] = &[0.9, 1.0, 1.15, 1.3, 1.5];
const SCALES: &[f64] = &[0.8, 1.0, 1.5];
const SETS: &[&[&str]] = &[
    &["hud"],
    &["access"],
    &["title"],
    &["hud", "pause", "settings"],
];

fn laptop_target() -> Json {
    Json::obj([
        ("name", Json::from("laptop_1280x720_os175")),
        ("size", Json::arr([Json::Num(1280.0), Json::Num(720.0)])),
        ("os_scale", Json::Num(1.75)),
    ])
}

fn targets_json() -> Json {
    Json::arr([
        Json::from("deck"),
        Json::from("1080p"),
        Json::from("4k"),
        laptop_target(),
    ])
}

fn wait_for<T>(
    timeout: Duration,
    every: Duration,
    mut pred: impl FnMut() -> Result<Option<T>, String>,
) -> Result<Option<T>, String> {
    let end = Instant::now() + timeout;
    while Instant::now() < end {
        if let Some(v) = pred()? {
            return Ok(Some(v));
        }
        std::thread::sleep(every);
    }
    Ok(None)
}

fn act(m: &mut Mcp, mut args: Json) -> Result<Json, String> {
    let mut last = Json::obj([] as [(&str, Json); 0]);
    for _ in 0..50 {
        let (is_err, j) = m.call_json("ui_act", args.clone())?;
        last = j.clone();
        let rest = j.get("rest").cloned();
        let has_rest = rest
            .as_ref()
            .is_some_and(|r| !r.is_null() && r.as_array().is_none_or(|a| !a.is_empty()));
        if is_err || !has_rest {
            return Ok(j);
        }
        if let Some(r) = rest {
            args.set("steps", r);
        }
    }
    Ok(last)
}

fn top_screen(m: &mut Mcp) -> Result<(Option<String>, Json), String> {
    let tree = m.json(
        "ui_tree",
        Json::obj([("limit", Json::Num(1.0)), ("fresh", Json::Bool(true))]),
    )?;
    let top = tree
        .get("screens")
        .and_then(Json::as_array)
        .and_then(|screens| {
            screens
                .iter()
                .filter(|s| s.get("visible").and_then(Json::as_bool).unwrap_or(true))
                .filter_map(|s| text(s, "name").map(str::to_owned))
                .next_back()
        });
    Ok((top, tree))
}

fn screens_of(m: &mut Mcp) -> Result<Json, String> {
    m.json(
        "ui_tree",
        Json::obj([("limit", Json::Num(200.0)), ("fresh", Json::Bool(true))]),
    )
}

fn widget<'a>(tree: &'a Json, wid: &str) -> Option<&'a Json> {
    tree.get("widgets")
        .and_then(Json::as_array)?
        .iter()
        .find(|w| text(w, "id") == Some(wid))
}

fn play_settings(m: &mut Mcp, args: Json) -> Result<Json, String> {
    m.json("play_settings", args)
}

fn shot(m: &mut Mcp, out: &Path, name: &str) -> Result<PathBuf, String> {
    let info = m.json("engine_info", Json::obj([] as [(&str, Json); 0]))?;
    let mut pairs = vec![
        ("width", Json::Num(1280.0)),
        ("height", Json::Num(800.0)),
        ("include_ui", Json::Bool(true)),
    ];
    if let Some(cam) = at(&info, "window.camera") {
        if let (Some(eye), Some(target)) = (cam.get("eye"), cam.get("target")) {
            pairs.push(("eye", eye.clone()));
            pairs.push(("target", target.clone()));
            let fov = cam.get("fov_y_deg").and_then(Json::as_f64).unwrap_or(45.0);
            pairs.push(("fov_y_deg", Json::Num(fov)));
        }
    }
    let frame = m.json("sight_frame", Json::obj(pairs))?;
    let dest = out.join(format!("{name}.png"));
    if let Some(src) = text(&frame, "image.path") {
        std::fs::copy(src, &dest).map_err(|e| format!("{src} -> {}: {e}", dest.display()))?;
        let tree = screens_of(m)?;
        let mut pkt = Vec::new();
        for k in ["camera", "ui", "frame"] {
            if let Some(v) = frame.get(k) {
                pkt.push((k.to_owned(), v.clone()));
            }
        }
        let mut tree_pkt = Vec::new();
        for k in ["view", "display", "ui_scale", "screens", "widgets"] {
            if let Some(v) = tree.get(k) {
                tree_pkt.push((k.to_owned(), v.clone()));
            }
        }
        pkt.push(("ui_tree".to_owned(), Json::Obj(tree_pkt)));
        let json_path = out.join(format!("{name}.json"));
        std::fs::write(&json_path, Json::Obj(pkt).to_pretty())
            .map_err(|e| format!("{}: {e}", json_path.display()))?;
    }
    Ok(dest)
}

fn should_skip_legibility(finding: &Json, text_size: f64) -> bool {
    let target = text(finding, "target").unwrap_or("");
    let smaller = target.contains("@0.8x") || text_size < 1.0;
    text(finding, "rule") == Some("legibility") && smaller
}

fn ui_check_everything(m: &mut Mcp, t: &mut Tally<'_>) -> Result<Json, String> {
    let mut errors = Vec::new();
    let mut runs = 0u64;
    let targets = targets_json();
    let scales = Json::arr(SCALES.iter().map(|&s| Json::Num(s)));
    for &vision in VISIONS {
        for &ts in TEXT_SIZES {
            play_settings(
                m,
                Json::obj([(
                    "set",
                    Json::obj([
                        ("vision", Json::from(vision)),
                        ("text_size", Json::Num(ts)),
                    ]),
                )]),
            )?;
            for screens in SETS {
                let j = m.json(
                    "ui_check",
                    Json::obj([
                        ("screens", Json::arr(screens.iter().map(|&s| Json::from(s)))),
                        ("targets", targets.clone()),
                        ("scales", scales.clone()),
                        ("max_findings", Json::Num(50.0)),
                    ]),
                )?;
                runs += 1;
                if let Some(findings) = j.get("findings").and_then(Json::as_array) {
                    for f in findings {
                        if text(f, "severity") != Some("error") || should_skip_legibility(f, ts) {
                            continue;
                        }
                        errors.push(format!(
                            "{vision} text {ts} {}: [{}] {} {}:{} {}",
                            screens.join("+"),
                            text(f, "rule").unwrap_or("?"),
                            text(f, "target").unwrap_or("?"),
                            text(f, "screen").unwrap_or("?"),
                            text(f, "widget").unwrap_or("?"),
                            text(f, "message").unwrap_or(""),
                        ));
                    }
                }
            }
        }
    }
    t.check(
        errors.is_empty(),
        format!(
            "ui_check holds at every colour theme x text size x display x interface size ({runs} runs, {} errors)",
            errors.len()
        ),
    );
    for e in errors.iter().take(10) {
        t.cx.say(format!("     {e}"));
    }
    Ok(Json::obj([
        ("runs", Json::Num(runs as f64)),
        ("errors", Json::Num(errors.len() as f64)),
        (
            "first",
            Json::arr(errors.iter().take(20).map(|s| Json::from(s.as_str()))),
        ),
    ]))
}

fn post_client_click(window: probe::Outside, x: i32, y: i32) {
    let _ = probe::pointer_move(window, x, y, false);
    std::thread::sleep(Duration::from_millis(150));
    let _ = probe::pointer_button(window, x, y, true);
    std::thread::sleep(Duration::from_millis(150));
    let _ = probe::pointer_button(window, x, y, false);
}

fn limited_options(s: &Json) -> Vec<&Json> {
    at(s, "ui_scale.options")
        .and_then(Json::as_array)
        .map(|arr| {
            arr.iter()
                .filter(|o| {
                    o.get("limited").is_some_and(|v| match v {
                        Json::Null | Json::Bool(false) => false,
                        Json::Str(st) => !st.is_empty(),
                        _ => true,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Local child wrapper for Engine B so we can wait directly for self-exit after clicking Quit
/// (since `ProcEngine` does not currently expose `wait_exit(timeout)`).
struct OwnedEngine {
    child: Child,
    port: u64,
    log_path: PathBuf,
    stopped: bool,
}

impl OwnedEngine {
    fn start(exe: &Path, port: u64, log_path: &Path, args: &[&str], cwd: &Path) -> Result<Self, String> {
        if server_up(port) {
            return Err(format!("port {port} is already in use"));
        }
        let log_file = std::fs::File::create(log_path)
            .map_err(|e| format!("{}: {e}", log_path.display()))?;
        let mut cmd = Command::new(exe);
        cmd.args(["--port", &port.to_string(), "--no-activate"])
            .args(args)
            .current_dir(cwd)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(log_file);
        #[cfg(windows)]
        {
            std::os::windows::process::CommandExt::creation_flags(
                &mut cmd,
                specula_sys::interrupt::NEW_GROUP,
            );
        }
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("failed to spawn {}: {e}", exe.display()))?;
        let began = Instant::now();
        while !server_up(port) {
            if let Ok(Some(status)) = child.try_wait() {
                let text = std::fs::read_to_string(log_path).unwrap_or_default();
                return Err(format!("engine B exited early ({status}): {text}"));
            }
            if began.elapsed() > Duration::from_secs(60) {
                stop_tree(&mut child);
                return Err(format!("engine B never came up on port {port}"));
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        Ok(OwnedEngine {
            child,
            port,
            log_path: log_path.to_path_buf(),
            stopped: false,
        })
    }

    fn pid(&self) -> u32 {
        self.child.id()
    }

    fn mcp(&self, name: &str) -> Result<Mcp, String> {
        Mcp::connect(&url_for(self.port), name, true, Some("all"))
    }

    fn wait_exit(&mut self, timeout: Duration) -> Option<i32> {
        let end = Instant::now() + timeout;
        loop {
            match self.child.try_wait() {
                Ok(Some(status)) => {
                    self.stopped = true;
                    return status.code();
                }
                Ok(None) if Instant::now() < end => {
                    std::thread::sleep(Duration::from_millis(50));
                }
                _ => return None,
            }
        }
    }

    fn stop_and_read_log(&mut self) -> String {
        if !self.stopped && matches!(self.child.try_wait(), Ok(None)) {
            let _ = specula_sys::interrupt::ask(self.child.id());
            if self.wait_exit(Duration::from_secs(30)).is_none() {
                stop_tree(&mut self.child);
                self.stopped = true;
            }
        }
        std::fs::read_to_string(&self.log_path).unwrap_or_default()
    }
}

impl Drop for OwnedEngine {
    fn drop(&mut self) {
        if !self.stopped {
            let _ = self.stop_and_read_log();
        }
    }
}

fn flags(out: &Path, settings_dir: &Path, n: usize) -> Vec<String> {
    vec![
        "--adapter".to_owned(),
        ADAPTER.to_owned(),
        "--size".to_owned(),
        "1280x800".to_owned(),
        "--owner".to_owned(),
        "a11y".to_owned(),
        "--audio".to_owned(),
        "null".to_owned(),
        "--settings".to_owned(),
        settings_dir.to_string_lossy().into_owned(),
        "--captures".to_owned(),
        out.join(format!("captures{n}")).to_string_lossy().into_owned(),
        "--worlds".to_owned(),
        out.join(format!("worlds{n}")).to_string_lossy().into_owned(),
        "--saves".to_owned(),
        out.join("saves").to_string_lossy().into_owned(),
        "--".to_owned(),
        "--seed".to_owned(),
        "7".to_owned(),
    ]
}

fn engine_a(
    exe: &Path,
    port: u64,
    out: &Path,
    settings_dir: &Path,
    t: &mut Tally<'_>,
    summary: &mut Vec<(String, Json)>,
) -> Result<(), String> {
    let f = flags(out, settings_dir, 0);
    let f_refs: Vec<&str> = f.iter().map(String::as_str).collect();
    let mut eng = ProcEngine::start(exe, port, &out.join("engine_a.log"), &f_refs, out)?;
    let res = (|| -> Result<(), String> {
        let mut m = eng.mcp("a11y")?;
        m.hello("a11y", "owner", None)?;

        // 1. The title.
        let st = wait_for(Duration::from_secs(30), Duration::from_millis(200), || {
            let s = m.json("play_state", Json::obj([] as [(&str, Json); 0]))?;
            Ok((at(&s, "shell.title").and_then(Json::as_bool) == Some(true)).then_some(s))
        })?;
        t.check(st.is_some(), "the game opens on the title screen");
        let tick0 = m
            .json("play_state", Json::obj([] as [(&str, Json); 0]))?
            .get("tick")
            .and_then(Json::as_u64);
        std::thread::sleep(Duration::from_millis(1500));
        let tick1 = m
            .json("play_state", Json::obj([] as [(&str, Json); 0]))?
            .get("tick")
            .and_then(Json::as_u64);
        t.check(tick0.is_some() && tick0 == tick1, "the title holds the run (the tick stays)");

        act(
            &mut m,
            Json::obj([
                (
                    "display",
                    Json::obj([
                        ("diagonal_in", Json::Null),
                        ("touch", Json::Bool(false)),
                        ("os_scale", Json::Num(1.0)),
                    ]),
                ),
                ("steps", Json::arr([] as [Json; 0])),
            ]),
        )?;
        let plain_scale = match wait_for(Duration::from_secs(5), Duration::from_millis(200), || {
            let v = at(&screens_of(&mut m)?, "view.scale")
                .and_then(Json::as_f64)
                .unwrap_or(0.0);
            Ok(((v - 1.0).abs() < 1e-3).then_some(v))
        })? {
            Some(v) => v,
            None => at(&screens_of(&mut m)?, "view.scale")
                .and_then(Json::as_f64)
                .unwrap_or(0.0),
        };
        summary.push(("plain_display_scale".to_owned(), Json::Num(plain_scale)));
        t.check(
            (plain_scale - 1.0).abs() < 1e-3,
            format!("a plain 100% display lays the interface out at x1 ({plain_scale})"),
        );
        let (top, _) = top_screen(&mut m)?;
        t.check(top.as_deref() == Some("title"), format!("the title is the top screen ({top:?})"));
        shot(&mut m, out, "title")?;

        // 2. Saved settings and a colour theme.
        let s = play_settings(
            &mut m,
            Json::obj([(
                "set",
                Json::obj([
                    ("vision", Json::from("deuteranopia")),
                    ("text_size", Json::Num(1.15)),
                    ("captions", Json::Bool(true)),
                    ("subtitle_size", Json::from("large")),
                ]),
            )]),
        )?;
        t.check(
            at(&s, "saving.agents_save").and_then(Json::as_bool) == Some(true)
                && text(&s, "saving.store") == Some("folder"),
            format!("the named folder saves agents' changes too: {:?}", s.get("saving")),
        );
        t.check(
            at(&s, "colours.pairs_apart").and_then(Json::as_bool) == Some(true),
            format!(
                "the deuteranopia theme keeps the dead, magic and warnings apart: {:?}",
                s.get("colours")
            ),
        );
        let settings_file = settings_dir.join("settings.json");
        let saved = wait_for(Duration::from_secs(10), Duration::from_millis(200), || {
            let Ok(raw) = std::fs::read_to_string(&settings_file) else {
                return Ok(None);
            };
            if !raw.contains("deuteranopia") {
                return Ok(None);
            }
            Ok(Json::parse(&raw).ok())
        })?;
        t.check(
            saved.as_ref().is_some_and(|j| {
                j.get("text_size").and_then(Json::as_f64) == Some(1.15)
                    && j.get("captions").and_then(Json::as_bool) == Some(true)
            }),
            "the settings file holds them",
        );
        for screens in [&["hud"][..], &["access"][..]] {
            let j = m.json(
                "ui_check",
                Json::obj([
                    ("screens", Json::arr(screens.iter().map(|&sc| Json::from(sc)))),
                    (
                        "targets",
                        Json::arr([Json::from("deck"), Json::from("1080p"), Json::from("4k")]),
                    ),
                    ("scales", Json::arr([Json::Num(1.0), Json::Num(1.5)])),
                    ("max_findings", Json::Num(20.0)),
                ]),
            )?;
            let errs = j.get("errors").and_then(Json::as_u64).unwrap_or(u64::MAX);
            t.check(
                errs == 0,
                format!("the deuteranopia theme passes ui_check on {} ({errs} errors)", screens.join("+")),
            );
        }

        // 3. Rebinding.
        m.json("play_ui", Json::obj([("press", Json::from("title_controls"))]))?;
        let (top, _) = top_screen(&mut m)?;
        t.check(top.as_deref() == Some("controls"), format!("the title opens the controls ({top:?})"));
        m.json("play_ui", Json::obj([("press", Json::from("bind_kbm[0]"))]))?;
        let s = play_settings(&mut m, Json::obj([] as [(&str, Json); 0]))?;
        t.check(
            s.get("rebinding").and_then(Json::as_bool) == Some(false)
                && s.get("refused_agent_presses").and_then(Json::as_u64).unwrap_or(0) >= 1,
            "an agent's press can't make the game listen for the player's next key",
        );
        let s = play_settings(
            &mut m,
            Json::obj([(
                "bind",
                Json::arr([Json::obj([
                    ("action", Json::from("call_wave")),
                    ("device", Json::from("kbm")),
                    ("input", Json::from("Key.G")),
                ])]),
            )]),
        )?;
        let bindings_s = at(&s, "live.bindings").map_or_else(String::new, Json::to_string);
        t.check(bindings_s.contains("Key.G"), "play_settings binds call_wave to G by name");
        let e = m.refused(
            "play_settings",
            Json::obj([(
                "bind",
                Json::arr([Json::obj([
                    ("action", Json::from("orbit")),
                    ("device", Json::from("kbm")),
                    ("input", Json::from("Key.H")),
                ])]),
            )]),
        )?;
        t.check(
            text(&e, "error") == Some("not_rebindable"),
            format!("an axis isn't rebound by name: {e}"),
        );
        m.json("play_ui", Json::obj([("press", Json::from("controls_back"))]))?;
        t.check(top_screen(&mut m)?.0.as_deref() == Some("title"), "back to the title");

        // 4. ui_check matrix.
        let matrix = ui_check_everything(&mut m, t)?;
        summary.push(("ui_check".to_owned(), matrix));
        play_settings(
            &mut m,
            Json::obj([(
                "set",
                Json::obj([
                    ("vision", Json::from("deuteranopia")),
                    ("text_size", Json::Num(1.15)),
                ]),
            )]),
        )?;

        // 5. Handheld profile and limited sizes.
        act(
            &mut m,
            Json::obj([
                (
                    "display",
                    Json::obj([
                        ("diagonal_in", Json::Num(7.0)),
                        ("touch", Json::Bool(true)),
                        ("os_scale", Json::Num(1.0)),
                    ]),
                ),
                ("steps", Json::arr([] as [Json; 0])),
            ]),
        )?;
        let s = match wait_for(Duration::from_secs(5), Duration::from_millis(200), || {
            let x = play_settings(&mut m, Json::obj([] as [(&str, Json); 0]))?;
            let hh = text(&x, "handheld").is_some_and(|v| !v.is_empty());
            let user = at(&x, "ui_scale.user").and_then(Json::as_f64).unwrap_or(1.0);
            Ok((hh && user > 1.01).then_some(x))
        })? {
            Some(x) => x,
            None => play_settings(&mut m, Json::obj([] as [(&str, Json); 0]))?,
        };
        t.check(
            text(&s, "handheld") == Some("Steam Deck"),
            format!("a 7-inch 1280x800 panel is a Steam Deck ({:?})", text(&s, "handheld")),
        );
        let user_scale = at(&s, "ui_scale.user").and_then(Json::as_f64).unwrap_or(0.0);
        t.check(
            (user_scale - 1.15).abs() < 1e-3
                && at(&s, "ui_scale.auto").and_then(Json::as_bool) == Some(true),
            format!("its Auto size is 1.15: {user_scale}"),
        );
        let deck_scale = at(&screens_of(&mut m)?, "view.scale")
            .and_then(Json::as_f64)
            .unwrap_or(0.0);
        summary.push(("handheld_scale".to_owned(), Json::Num(deck_scale)));
        t.check(
            deck_scale >= plain_scale * 1.14,
            format!(
                "the interface is at least 14% larger than on a plain display of the same size ({plain_scale} -> {deck_scale})"
            ),
        );
        shot(&mut m, out, "handheld_deck_title")?;

        act(
            &mut m,
            Json::obj([
                (
                    "display",
                    Json::obj([
                        ("diagonal_in", Json::Null),
                        ("touch", Json::Bool(false)),
                        ("os_scale", Json::Num(1.75)),
                    ]),
                ),
                (
                    "steps",
                    Json::arr([
                        Json::obj([("activate", Json::from("title_settings"))]),
                        Json::obj([("activate", Json::from("accessibility"))]),
                    ]),
                ),
            ]),
        )?;
        let s = match wait_for(Duration::from_secs(5), Duration::from_millis(200), || {
            let x = play_settings(&mut m, Json::obj([] as [(&str, Json); 0]))?;
            Ok((!limited_options(&x).is_empty()).then_some(x))
        })? {
            Some(x) => x,
            None => play_settings(&mut m, Json::obj([] as [(&str, Json); 0]))?,
        };
        let limited = limited_options(&s);
        let limited_ok = !limited.is_empty()
            && limited
                .iter()
                .all(|o| text(o, "limited") == Some("limited_by_window"));
        t.check(
            limited_ok,
            format!("on a 175% display the largest sizes are limited by the window: {limited:?}"),
        );
        let tree = screens_of(&mut m)?;
        let greyed = (0..6)
            .filter_map(|i| widget(&tree, &format!("ui_opt_{i}")))
            .filter(|w| w.get("enabled").and_then(Json::as_bool) == Some(false))
            .count();
        t.check(
            greyed == limited.len() && !limited.is_empty(),
            format!("and greyed out on the accessibility screen ({greyed} disabled)"),
        );
        let uf = m.json("ui_frame", Json::obj([] as [(&str, Json); 0]))?;
        if let Some(src) = text(&uf, "image.path") {
            let _ = std::fs::copy(src, out.join("access_limited_ui_frame.png"));
        }
        shot(&mut m, out, "access_limited")?;
        summary.push((
            "limited".to_owned(),
            Json::arr(limited.into_iter().cloned()),
        ));
        act(
            &mut m,
            Json::obj([
                ("display", Json::obj([("os_scale", Json::Null)])),
                (
                    "steps",
                    Json::arr([
                        Json::obj([("press", Json::from("back"))]),
                        Json::obj([("press", Json::from("back"))]),
                    ]),
                ),
            ]),
        )?;
        t.check(top_screen(&mut m)?.0.as_deref() == Some("title"), "back to the title");

        // 6. Intro, subtitles and captions.
        m.json("play_ui", Json::obj([("press", Json::from("start"))]))?;
        let playing = wait_for(Duration::from_secs(10), Duration::from_millis(200), || {
            let s = m.json("play_state", Json::obj([] as [(&str, Json); 0]))?;
            Ok(text(&s, "cutscene.playing").map(str::to_owned))
        })?;
        t.check(
            playing.as_deref() == Some("assets/timelines/intro.json"),
            format!("New run plays the intro ({playing:?})"),
        );
        let cap = wait_for(Duration::from_secs(6), Duration::from_millis(100), || {
            let s = play_settings(&mut m, Json::obj([] as [(&str, Json); 0]))?;
            Ok((s.get("captioned").and_then(Json::as_u64).unwrap_or(0) >= 1).then_some(true))
        })?;
        t.check(cap.is_some(), "the intro's cue is captioned (from the audio log)");
        let played = m.json(
            "audio_played",
            Json::obj([("seconds", Json::Num(30.0)), ("limit", Json::Num(50.0))]),
        )?;
        let by_timeline: Vec<(String, String)> = played
            .get("plays")
            .and_then(Json::as_array)
            .map(|arr| {
                arr.iter()
                    .filter(|p| text(p, "by").is_some_and(|b| b.starts_with("timeline:")))
                    .map(|p| {
                        (
                            text(p, "name").unwrap_or("").to_owned(),
                            text(p, "by").unwrap_or("").to_owned(),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        t.check(
            by_timeline.iter().any(|(n, _)| n == "brazier_whoosh"),
            format!("the cue played on the engine's audio as timeline:<path> ({by_timeline:?})"),
        );

        let texts = wait_for(Duration::from_secs(12), Duration::from_millis(250), || {
            let tree = screens_of(&mut m)?;
            let found: Vec<String> = tree
                .get("widgets")
                .and_then(Json::as_array)
                .map(|ws| {
                    ws.iter()
                        .filter(|w| text(w, "screen") == Some("subtitles"))
                        .filter_map(|w| text(w, "text").filter(|s| !s.is_empty()).map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            Ok(found.iter().any(|x| x.contains("dead rise")).then_some(found))
        })?;
        t.check(
            texts.is_some(),
            format!("the Warden's line is drawn by the subtitles screen ({texts:?})"),
        );
        if texts.is_some() {
            shot(&mut m, out, "intro_subtitles")?;
            let perf = m.json(
                "perf_capture",
                Json::obj([
                    ("frames", Json::Num(90.0)),
                    ("trace", Json::Bool(false)),
                    ("label", Json::from("a11y_intro_subtitles")),
                ]),
            )?;
            let mut p_pairs = Vec::new();
            for k in ["frames", "adapter", "frame_ms", "gpu_ms"] {
                p_pairs.push((k.to_owned(), perf.get(k).cloned().unwrap_or(Json::Null)));
            }
            summary.push(("perf_intro_subtitles".to_owned(), Json::Obj(p_pairs)));
        }
        let ended = wait_for(Duration::from_secs(20), Duration::from_millis(200), || {
            let s = m.json("play_state", Json::obj([] as [(&str, Json); 0]))?;
            Ok(at(&s, "cutscene.last_ended")
                .filter(|v| !v.is_null() && v.as_str().is_none_or(|st| !st.is_empty()))
                .cloned())
        })?;
        t.check(ended.is_some(), format!("the intro ends ({ended:?})"));

        let info = m.json(
            "engine_info",
            Json::obj([("response_format", Json::from("detailed"))]),
        )?;
        let settings_ok = text(&info, "settings.store") == Some("folder")
            && at(&info, "settings.written").and_then(Json::as_u64).unwrap_or(0) >= 1
            && at(&info, "settings.failed").is_none();
        t.check(
            settings_ok,
            format!(
                "engine_info shows the settings store and its writes ({})",
                info.get("settings")
                    .map_or_else(|| "null".to_owned(), Json::to_string)
                    .chars()
                    .take(120)
                    .collect::<String>()
            ),
        );
        t.check(
            at(&info, "timeline_audio.played")
                .and_then(Json::as_u64)
                .unwrap_or(0)
                >= 1,
            format!(
                "and the timeline's cue sounds ({})",
                info.get("timeline_audio")
                    .map_or_else(|| "null".to_owned(), Json::to_string)
            ),
        );

        // 7. Gamepad pause.
        let j = act(
            &mut m,
            Json::obj([
                ("device", Json::from("gamepad")),
                ("steps", Json::arr([Json::obj([("press", Json::from("pause"))])])),
            ]),
        )?;
        summary.push((
            "gamepad_pause_answer".to_owned(),
            j.get("screens").cloned().unwrap_or(Json::Null),
        ));
        let paused = m
            .json("play_state", Json::obj([] as [(&str, Json); 0]))?
            .get("paused")
            .and_then(Json::as_bool);
        t.check(
            text(&j, "screens.0") == Some("pause") && paused == Some(true),
            format!(
                "Start opens the pause menu and pauses ({:?}; steps {})",
                j.get("screens"),
                j.get("steps")
                    .map_or_else(|| "null".to_owned(), Json::to_string)
                    .chars()
                    .take(300)
                    .collect::<String>()
            ),
        );
        shot(&mut m, out, "pause_deuteranopia")?;
        let j = act(
            &mut m,
            Json::obj([
                ("device", Json::from("gamepad")),
                ("steps", Json::arr([Json::obj([("press", Json::from("pause"))])])),
            ]),
        )?;
        let paused2 = m
            .json("play_state", Json::obj([] as [(&str, Json); 0]))?
            .get("paused")
            .and_then(Json::as_bool);
        t.check(
            text(&j, "screens.0") == Some("hud") && paused2 == Some(false),
            format!("Start again closes it and resumes ({:?})", j.get("screens")),
        );
        shot(&mut m, out, "hud_deuteranopia")?;
        m.close();
        Ok(())
    })();
    let (_, log) = eng.stop()?;
    let errs = ProcEngine::validation_errors(&log);
    t.check(errs == Some(0), format!("engine A shut down with {errs:?} validation errors"));
    res
}

fn engine_b(
    exe: &Path,
    port: u64,
    out: &Path,
    settings_dir: &Path,
    t: &mut Tally<'_>,
) -> Result<(), String> {
    let f = flags(out, settings_dir, 1);
    let f_refs: Vec<&str> = f.iter().map(String::as_str).collect();
    let mut eng = OwnedEngine::start(exe, port, &out.join("engine_b.log"), &f_refs, out)?;
    let res = (|| -> Result<(), String> {
        let mut m = eng.mcp("a11y")?;
        m.hello("a11y", "owner", None)?;
        let s = play_settings(&mut m, Json::obj([] as [(&str, Json); 0]))?;
        let live = s.get("live").cloned().unwrap_or(Json::Null);
        t.check(
            text(&live, "vision") == Some("deuteranopia")
                && live.get("text_size").and_then(Json::as_f64) == Some(1.15)
                && live.get("captions").and_then(Json::as_bool) == Some(true),
            format!(
                "the settings came back after a restart: {:?}, {:?}",
                text(&live, "vision"),
                live.get("text_size")
            ),
        );
        let bindings_s = live.get("bindings").map_or_else(String::new, Json::to_string);
        t.check(bindings_s.contains("Key.G"), "and the binding");

        let _ = wait_for(Duration::from_secs(20), Duration::from_millis(200), || {
            let ps = m.json("play_state", Json::obj([] as [(&str, Json); 0]))?;
            Ok((at(&ps, "shell.title").and_then(Json::as_bool) == Some(true)).then_some(true))
        })?;
        let tree = screens_of(&mut m)?;
        let q = widget(&tree, "quit_game");
        let hwnd = probe::window_of(eng.pid());
        if t.check(q.is_some() && hwnd.is_some(), "the title's Quit and the game's window") {
            if let (Some(qw), Some(win)) = (q, hwnd) {
                play_settings(
                    &mut m,
                    Json::obj([("set", Json::obj([("volume", Json::Num(0.25))]))]),
                )?;
                play_settings(
                    &mut m,
                    Json::obj([("set", Json::obj([("volume", Json::Num(0.75))]))]),
                )?;
                let r = qw.get("rect").and_then(Json::as_array);
                let cx = r
                    .and_then(|a| Some(a.first()?.as_f64()? + a.get(2)?.as_f64()? / 2.0))
                    .unwrap_or(0.0) as i32;
                let cy = r
                    .and_then(|a| Some(a.get(1)?.as_f64()? + a.get(3)?.as_f64()? / 2.0))
                    .unwrap_or(0.0) as i32;
                post_client_click(win, cx, cy);
                let code = eng.wait_exit(Duration::from_secs(20));
                t.check(
                    code.is_some(),
                    format!("Quit, clicked with the window's own input, stops the engine (exit {code:?})"),
                );
            }
        }
        m.close();
        Ok(())
    })();
    let log = eng.stop_and_read_log();
    let errs = ProcEngine::validation_errors(&log);
    t.check(errs == Some(0), format!("engine B shut down with {errs:?} validation errors"));
    let last_raw = std::fs::read_to_string(settings_dir.join("settings.json")).unwrap_or_default();
    let last = Json::parse(&last_raw).unwrap_or(Json::Null);
    let vol = last.get("volume").and_then(Json::as_f64);
    t.check(
        vol == Some(0.75),
        format!("the change made just before Quit is in the file (volume {vol:?})"),
    );
    res
}

fn engine_c(exe: &Path, port: u64, out: &Path, t: &mut Tally<'_>) -> Result<(), String> {
    let caps2 = out.join("captures2").to_string_lossy().into_owned();
    let mut eng = ProcEngine::start(
        exe,
        port,
        &out.join("engine_c.log"),
        &[
            "--headless",
            "--captures",
            &caps2,
            "--",
            "--seed",
            "7",
            "--mute",
        ],
        out,
    )?;
    let res = (|| -> Result<(), String> {
        let mut m = eng.mcp("a11y")?;
        m.hello("a11y", "builder", None)?;
        let s = play_settings(&mut m, Json::obj([] as [(&str, Json); 0]))?;
        t.check(
            text(&s, "saving.store") == Some("off"),
            format!("a headless engine reads and writes no settings: {:?}", s.get("saving")),
        );
        let ps = m.json("play_state", Json::obj([] as [(&str, Json); 0]))?;
        t.check(
            at(&ps, "shell.title").and_then(Json::as_bool) == Some(false),
            "and shows no title",
        );
        m.close();
        Ok(())
    })();
    let _ = eng.stop()?;
    res
}

pub fn a11y_check(cx: &mut Cx) -> Result<String, String> {
    let exe = exe_path("sepulcra", true);
    if !exe.is_file() {
        return Err(format!(
            "{} not found: cargo build --release -p sepulcra-app",
            exe.display()
        ));
    }
    let out = cx.out.clone();
    if out.exists() {
        let _ = remove_tree(&out);
    }
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let settings_dir = out.join("settings");
    let port = cx.port;
    let mut t = Tally::new(cx);
    let mut summary = vec![("adapter".to_owned(), Json::from(ADAPTER))];

    engine_a(&exe, port, &out, &settings_dir, &mut t, &mut summary)?;
    engine_b(&exe, port + 1, &out, &settings_dir, &mut t)?;
    engine_c(&exe, port + 2, &out, &mut t)?;

    summary.push((
        "failures".to_owned(),
        Json::arr(t.fails.iter().map(|f| Json::from(f.as_str()))),
    ));
    let summary_path = out.join("summary.json");
    std::fs::write(&summary_path, Json::Obj(summary).to_pretty())
        .map_err(|e| format!("{}: {e}", summary_path.display()))?;
    t.finish(format!(
        "a11y_check complete; captures and summary in {}",
        out.display()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legibility_exemption_matches_smaller_scale_and_text_size() {
        let small_target = Json::obj([
            ("rule", Json::from("legibility")),
            ("target", Json::from("deck@0.8x")),
        ]);
        assert!(should_skip_legibility(&small_target, 1.0));

        let normal_target = Json::obj([
            ("rule", Json::from("legibility")),
            ("target", Json::from("deck@1.0x")),
        ]);
        assert!(!should_skip_legibility(&normal_target, 1.0));
        assert!(should_skip_legibility(&normal_target, 0.9));

        let contrast = Json::obj([
            ("rule", Json::from("contrast")),
            ("target", Json::from("deck@0.8x")),
        ]);
        assert!(!should_skip_legibility(&contrast, 0.9));
    }

    #[test]
    fn limited_options_and_widget_lookup_filter_properly() {
        let settings = Json::parse(
            r#"{"ui_scale":{"options":[
              {"value":1.0,"limited":null},
              {"value":1.3,"limited":false},
              {"value":1.5,"limited":"limited_by_window"}
            ]}}"#,
        )
        .unwrap();
        let lim = limited_options(&settings);
        assert_eq!(lim.len(), 1);
        assert_eq!(text(lim[0], "limited"), Some("limited_by_window"));

        let tree = Json::parse(
            r#"{"widgets":[{"id":"ui_opt_0","enabled":true},{"id":"quit_game","rect":[10,20,100,40]}]}"#,
        )
        .unwrap();
        assert_eq!(
            at(widget(&tree, "quit_game").unwrap(), "rect.2").and_then(Json::as_u64),
            Some(100)
        );
        assert!(widget(&tree, "missing").is_none());
    }

    #[test]
    fn laptop_target_and_matrix_counts_match_script() {
        assert_eq!(VISIONS.len() * TEXT_SIZES.len() * SETS.len(), 100);
        let t = targets_json();
        assert_eq!(t.as_array().map(<[Json]>::len), Some(4));
        assert_eq!(text(&t, "3.name"), Some("laptop_1280x720_os175"));
        assert_eq!(at(&t, "3.os_scale").and_then(Json::as_f64), Some(1.75));
    }
}
