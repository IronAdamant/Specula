//! `editor_check`: the human editor end to end in the real window (`docs/design/EDITOR.md`),
//! ported from `scripts/editor_check.py`.
//!
//! Also holds the shared `pub(super)` helpers reused by `eddraw.rs` and `edswarm.rs` (`Editor`,
//! `call`, `raw`, `wait_for`, `wait_hello`, `find_window`, `park_cursor`, `os_key`, `os_click`,
//! `screen_centre`, `patch_colour`, `orange`, `orange_pixels`, `is_frame_metric`, `other_engines`,
//! `perf_toml`, `cpu_frame_metrics`, etc.).
//!
//! All window interaction uses `specula_platform::probe` (hands-off posted window messages and
//! `PrintWindow` only): nothing moves the global cursor, repositions windows, takes foreground
//! focus, or injects global OS input.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use specula_core::deflate::Level;
use specula_core::png;
use specula_core::Json;
use specula_platform::probe::{self, Shot};

use super::mcp::{exe_path, first_text, remove_tree, Mcp, ProcEngine, Tally};
use super::{at, text, Cx};
use crate::run::root;

/// Virtual key + scan code pairs for `specula_platform::probe::key`.
pub(super) const VK_TAB: (u32, u32) = (0x09, 0x0F);
pub(super) const VK_DELETE: (u32, u32) = (0x2E, 0x53);
pub(super) const VK_F7: (u32, u32) = (0x76, 0x41);
pub(super) const VK_F9: (u32, u32) = (0x78, 0x43);

/// Frame-level performance budget metrics required by `m2_exit.is_frame_metric`.
pub(super) const FRAME_METRICS: &[&str] = &[
    "gpu_ms",
    "frame_pacing_p95_ms",
    "draw_calls",
    "triangles",
    "gpu_memory_mb",
    "pipelines_after_warm",
    "zone.frame/draw_list",
];

pub(super) fn is_frame_metric(metric: &str) -> bool {
    FRAME_METRICS.contains(&metric)
}

pub(super) fn perf_toml() -> PathBuf {
    root().join("perf.example.toml")
}

pub(super) fn empty_obj() -> Json {
    Json::obj([] as [(&str, Json); 0])
}

pub(super) fn short_str(s: &str, max_chars: usize) -> String {
    s.chars().take(max_chars).collect()
}

pub(super) fn json_f64(v: Option<&Json>) -> Option<f64> {
    v.and_then(Json::as_f64)
}

pub(super) fn json_pt2(v: Option<&Json>) -> Option<[f64; 2]> {
    let a = v.and_then(Json::as_array)?;
    Some([a.first()?.as_f64()?, a.get(1)?.as_f64()?])
}

pub(super) fn json_pt3(v: Option<&Json>) -> Option<[f64; 3]> {
    let a = v.and_then(Json::as_array)?;
    Some([a.first()?.as_f64()?, a.get(1)?.as_f64()?, a.get(2)?.as_f64()?])
}

pub(super) fn json_rect(v: Option<&Json>) -> Option<[f64; 4]> {
    let a = v.and_then(Json::as_array)?;
    Some([
        a.first()?.as_f64()?,
        a.get(1)?.as_f64()?,
        a.get(2)?.as_f64()?,
        a.get(3)?.as_f64()?,
    ])
}

pub(super) fn rect_centre(r: [f64; 4]) -> [f64; 2] {
    [r[0] + r[2] / 2.0, r[1] + r[3] / 2.0]
}

pub(super) fn pt2_json(p: [f64; 2]) -> Json {
    Json::arr([Json::Num(p[0]), Json::Num(p[1])])
}

pub(super) fn pt3_json(p: [f64; 3]) -> Json {
    Json::arr([Json::Num(p[0]), Json::Num(p[1]), Json::Num(p[2])])
}

/// Counts other running `specula`/`sepulcra` processes (mirrors `m2_exit.other_engines`).
#[cfg(windows)]
pub(super) fn other_engines(own_pid: u32) -> usize {
    let pid_pat = format!("\"{own_pid}\"");
    let mut n = 0usize;
    for image in ["specula.exe", "sepulcra.exe"] {
        let filter = format!("IMAGENAME eq {image}");
        let Ok(out) = std::process::Command::new("tasklist")
            .args(["/FI", &filter, "/FO", "CSV", "/NH"])
            .output()
        else {
            continue;
        };
        let text = String::from_utf8_lossy(&out.stdout);
        n += text
            .lines()
            .filter(|line| line.starts_with('"') && !line.contains(&pid_pat))
            .count();
    }
    n
}

#[cfg(not(windows))]
pub(super) fn other_engines(_own_pid: u32) -> usize {
    0
}

/// Calls a tool and returns its parsed JSON body (failing on `isError`).
pub(super) fn call(mcp: &mut Mcp, tool: &str, args: Json) -> Result<Json, String> {
    mcp.json(tool, args)
}

/// Calls a tool without failing on `isError`, returning `(error_text_or_none, parsed_json)`.
pub(super) fn raw(
    mcp: &mut Mcp,
    tool: &str,
    args: Json,
) -> Result<(Option<String>, Json), String> {
    let result = mcp.raw_call(tool, args)?;
    let is_err = result.get("isError").and_then(Json::as_bool) == Some(true);
    let txt = first_text(&result).unwrap_or("").to_owned();
    let parsed =
        Json::parse(&txt).unwrap_or_else(|_| Json::obj([("text", Json::from(txt.as_str()))]));
    Ok((is_err.then_some(txt), parsed))
}

/// Polls `pred` until it returns `Ok(Some(v))` or `timeout` elapses, then makes one final call.
pub(super) fn wait_for<T>(
    timeout: Duration,
    step: Duration,
    mut pred: impl FnMut() -> Result<Option<T>, String>,
) -> Result<Option<T>, String> {
    let end = Instant::now() + timeout;
    while Instant::now() < end {
        if let Some(v) = pred()? {
            return Ok(Some(v));
        }
        std::thread::sleep(step);
    }
    pred()
}

/// Retries `agent_hello` up to 120 times (1 s apart) while the game loads its models.
pub(super) fn wait_hello(mcp: &mut Mcp, name: &str, role: &str) -> Result<(), String> {
    let mut last_err = None;
    for _ in 0..120 {
        let (err, _) = raw(
            mcp,
            "agent_hello",
            Json::obj([("name", Json::from(name)), ("role", Json::from(role))]),
        )?;
        if err.is_none() {
            return Ok(());
        }
        last_err = err;
        std::thread::sleep(Duration::from_secs(1));
    }
    Err(format!(
        "agent_hello {name} never succeeded: {}",
        last_err.unwrap_or_default()
    ))
}

pub(super) fn find_window(pid: u32) -> Option<probe::Outside> {
    probe::window_of(pid)
}

/// Intentional hands-off boundary: Python's `park_cursor` called `specula_mcp.clear_of_pointer`
/// (`SetWindowPos`) to slide the engine window away from the human's pointer. Under
/// `specula_platform::probe`, we never move the global cursor or reposition windows; all clicks
/// and drags go strictly as posted window messages to `hwnd`.
pub(super) fn park_cursor(_hwnd: probe::Outside) {}

/// Posts a key press and release to `hwnd` via `specula_platform::probe::key`.
pub(super) fn os_key(hwnd: probe::Outside, key: (u32, u32)) {
    let _ = probe::key(hwnd, key, true);
    std::thread::sleep(Duration::from_millis(60));
    let _ = probe::key(hwnd, key, false);
    std::thread::sleep(Duration::from_millis(100));
}

/// Posts a mouse move, left button press, and left button release to `hwnd` (never moves cursor).
pub(super) fn os_click(hwnd: probe::Outside, x: f64, y: f64) {
    let (xi, yi) = (x as i32, y as i32);
    let _ = probe::pointer_move(hwnd, xi, yi, false);
    std::thread::sleep(Duration::from_millis(50));
    let _ = probe::pointer_button(hwnd, xi, yi, true);
    std::thread::sleep(Duration::from_millis(80));
    let _ = probe::pointer_button(hwnd, xi, yi, false);
    std::thread::sleep(Duration::from_millis(150));
}

/// True when more than 2 distinct RGB triples appear at stride 97 pixels (matches `editor_check.py`).
pub(super) fn shot_not_blank(shot: &Shot) -> bool {
    let mut colours: Vec<[u8; 3]> = Vec::new();
    for p in shot.bgra.as_chunks::<4>().0.iter().step_by(97) {
        let c = [p[0], p[1], p[2]];
        if !colours.contains(&c) {
            colours.push(c);
            if colours.len() > 2 {
                return true;
            }
        }
    }
    false
}

/// Captures `hwnd`'s client area via `PrintWindow` and writes an RGBA8 PNG to `path`.
pub(super) fn save_shot_png(hwnd: probe::Outside, path: &Path) -> Result<(Shot, bool), String> {
    let shot = probe::shot(hwnd)?;
    let rgba: Vec<u8> = shot
        .bgra
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| [p[2], p[1], p[0], 255])
        .collect();
    let encoded = png::encode_rgba8(shot.width, shot.height, &rgba, Level::Fast);
    std::fs::write(path, encoded).map_err(|e| format!("{}: {e}", path.display()))?;
    let ok = shot_not_blank(&shot);
    Ok((shot, ok))
}

/// Mean RGB of `shot` in a `(2r + 1)^2` patch centred at pixel `p`.
pub(super) fn patch_colour(shot: &Shot, p: [f64; 2], r: i32) -> [i32; 3] {
    let (w, h) = (shot.width as i32, shot.height as i32);
    let (px, py) = (p[0] as i32, p[1] as i32);
    let mut acc = [0i64; 3];
    let mut n = 0i64;
    for y in (py - r)..=(py + r) {
        for x in (px - r)..=(px + r) {
            if x >= 0 && x < w && y >= 0 && y < h {
                let i = ((y as usize) * (w as usize) + (x as usize)) * 4;
                if let Some(bgra) = shot.bgra.get(i..i + 4) {
                    acc[0] += i64::from(bgra[2]);
                    acc[1] += i64::from(bgra[1]);
                    acc[2] += i64::from(bgra[0]);
                    n += 1;
                }
            }
        }
    }
    let denom = n.max(1) as f64;
    [
        (acc[0] as f64 / denom).round() as i32,
        (acc[1] as f64 / denom).round() as i32,
        (acc[2] as f64 / denom).round() as i32,
    ]
}

/// `crate_a`'s colour (`#c8783c`), lit or shaded: green/red and blue/green ratios exclude gizmo.
pub(super) fn orange(c: [i32; 3]) -> bool {
    let r = c[0] as f64;
    let g = c[1].max(1) as f64;
    let b = c[2] as f64;
    r > 60.0 && (0.40..=0.72).contains(&(g / r)) && (0.35..=0.80).contains(&(b / g))
}

/// Counts `crate_a`-coloured pixels within `r` of pixel `p`.
pub(super) fn orange_pixels(shot: &Shot, p: [f64; 2], r: i32) -> usize {
    let (w, h) = (shot.width as i32, shot.height as i32);
    let (px, py) = (p[0] as i32, p[1] as i32);
    let mut n = 0usize;
    for y in (py - r)..=(py + r) {
        for x in (px - r)..=(px + r) {
            if x >= 0 && x < w && y >= 0 && y < h {
                let i = ((y as usize) * (w as usize) + (x as usize)) * 4;
                if let Some(bgra) = shot.bgra.get(i..i + 4) {
                    if orange([i32::from(bgra[2]), i32::from(bgra[1]), i32::from(bgra[0])]) {
                        n += 1;
                    }
                }
            }
        }
    }
    n
}

/// Projects `path` through the editor camera using `sight_query`, returning its screen centre.
pub(super) fn screen_centre(
    builder: &mut Mcp,
    path: &str,
    cam: &Json,
    size: [f64; 2],
) -> Result<(Option<[f64; 2]>, Json), String> {
    let fov = json_f64(cam.get("fov_y_deg")).unwrap_or(50.0);
    let q = call(
        builder,
        "sight_query",
        Json::obj([
            ("path", Json::from(path)),
            ("eye", cam.get("eye").cloned().unwrap_or(Json::Null)),
            ("target", cam.get("target").cloned().unwrap_or(Json::Null)),
            ("fov_y_deg", Json::Num(fov)),
            ("width", Json::Num(size[0])),
            ("height", Json::Num(size[1])),
        ]),
    )?;
    let centre = json_rect(q.get("screen")).map(rect_centre);
    Ok((centre, q))
}

fn history_by(mcp: &mut Mcp, path: &str) -> Result<Vec<Json>, String> {
    let h = call(
        mcp,
        "world_history",
        Json::obj([("path_prefix", Json::from(path)), ("limit", Json::Num(50.0))]),
    )?;
    Ok(h.get("entries")
        .and_then(Json::as_array)
        .map(<[Json]>::to_vec)
        .unwrap_or_default())
}

pub(super) fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

pub(super) fn p95(xs: &mut [f64]) -> Option<f64> {
    if xs.is_empty() {
        return None;
    }
    xs.sort_by(|a, b| a.total_cmp(b));
    let idx = (0.95 * (xs.len() - 1) as f64) as usize;
    Some(round3(xs[idx]))
}

#[derive(Clone, Debug, Default)]
pub(super) struct CpuMeasured {
    pub(super) cpu_frame_p95_ms: Option<f64>,
    pub(super) cpu_frame_max_ms: Option<f64>,
    pub(super) allocations_p95: Option<f64>,
}

/// Finds the latest `captures/*/perf-capture-*-<label>.json` and reads CPU frame & alloc stats.
pub(super) fn cpu_frame_metrics(captures_dir: &Path, label: &str) -> CpuMeasured {
    let suffix = format!("-{label}.json");
    let mut files = Vec::new();
    if let Ok(dirs) = std::fs::read_dir(captures_dir) {
        for dir in dirs.flatten() {
            if let Ok(entries) = std::fs::read_dir(dir.path()) {
                for entry in entries.flatten() {
                    let name = entry.file_name();
                    let name = name.to_string_lossy();
                    if name.starts_with("perf-capture-") && name.ends_with(&suffix) {
                        files.push(entry.path());
                    }
                }
            }
        }
    }
    files.sort();
    let Some(last) = files.last() else {
        return CpuMeasured::default();
    };
    let Ok(raw_text) = std::fs::read_to_string(last) else {
        return CpuMeasured::default();
    };
    let Ok(doc) = Json::parse(&raw_text) else {
        return CpuMeasured::default();
    };
    parse_cpu_metrics(&doc)
}

pub(super) fn parse_cpu_metrics(doc: &Json) -> CpuMeasured {
    let mut cpu = Vec::new();
    let mut allocs = Vec::new();
    if let Some(frames) = doc.get("frames").and_then(Json::as_array) {
        for frame in frames {
            let mut frame_ms = None;
            let mut present_ms = 0.0;
            if let Some(main_zones) = at(frame, "zones.main").and_then(Json::as_array) {
                for z in main_zones {
                    if let Some(arr) = z.as_array() {
                        match arr.first().and_then(Json::as_str) {
                            Some("frame") => frame_ms = arr.get(2).and_then(Json::as_f64),
                            Some("frame/present") => {
                                present_ms = arr.get(2).and_then(Json::as_f64).unwrap_or(0.0);
                            }
                            _ => {}
                        }
                    }
                }
            }
            if let Some(f) = frame_ms {
                cpu.push(f - present_ms);
            }
            allocs.push(
                at(frame, "memory.allocations")
                    .and_then(Json::as_f64)
                    .unwrap_or(0.0),
            );
        }
    }
    let max_cpu = cpu.iter().copied().reduce(f64::max).map(round3);
    CpuMeasured {
        cpu_frame_p95_ms: p95(&mut cpu),
        cpu_frame_max_ms: max_cpu,
        allocations_p95: p95(&mut allocs),
    }
}

/// Shared editor driver used by `editor_check`, `eddraw_check`, and `edswarm_check`.
pub(super) struct Editor<'a> {
    pub(super) owner: &'a mut Mcp,
    pub(super) hwnd: probe::Outside,
    pub(super) out: PathBuf,
    pub(super) shots: Vec<String>,
    pub(super) last_shot: Option<Shot>,
}

impl<'a> Editor<'a> {
    pub(super) fn new(owner: &'a mut Mcp, hwnd: probe::Outside, out: PathBuf) -> Self {
        Editor {
            owner,
            hwnd,
            out,
            shots: Vec::new(),
            last_shot: None,
        }
    }

    pub(super) fn state(&mut self, detailed: bool) -> Result<Json, String> {
        call(
            self.owner,
            "editor_state",
            Json::obj([("detailed", Json::Bool(detailed))]),
        )
    }

    pub(super) fn settled(&mut self, timeout: Duration) -> Result<Json, String> {
        let got = wait_for(timeout, Duration::from_millis(100), || {
            let s = self.state(false)?;
            let pick = at(&s, "busy.pick").and_then(Json::as_bool).unwrap_or(false);
            let edits = at(&s, "busy.edits").and_then(Json::as_bool).unwrap_or(false);
            let frames = at(&s, "busy.input_frames")
                .and_then(Json::as_u64)
                .unwrap_or(0);
            if !pick && !edits && frames == 0 {
                Ok(Some(s))
            } else {
                Ok(None)
            }
        })?;
        match got {
            Some(s) => Ok(s),
            None => self.state(false),
        }
    }

    pub(super) fn input(&mut self, steps: Vec<Json>) -> Result<Json, String> {
        park_cursor(self.hwnd);
        let (err, _) = raw(
            self.owner,
            "editor_input",
            Json::obj([("steps", Json::arr(steps))]),
        )?;
        if let Some(e) = err {
            return Err(format!("editor_input: {e}"));
        }
        self.settled(Duration::from_secs(10))
    }

    pub(super) fn widget(&mut self, name: &str) -> Result<Option<[f64; 4]>, String> {
        let s = self.state(true)?;
        Ok(json_rect(at(&s, "widgets").and_then(|w| w.get(name))))
    }

    pub(super) fn press_widget(
        &mut self,
        t: &mut Tally<'_>,
        name: &str,
    ) -> Result<Option<Json>, String> {
        let Some(r) = self.widget(name)? else {
            t.check(false, format!("the editor shows widget {name}"));
            return Ok(None);
        };
        Ok(Some(self.input(vec![Json::obj([(
            "click",
            pt2_json(rect_centre(r)),
        )])])?))
    }

    pub(super) fn shot(&mut self, t: &mut Tally<'_>, name: &str) -> Result<PathBuf, String> {
        let p = self
            .out
            .join(format!("window_{:02}_{name}.png", self.shots.len()));
        std::thread::sleep(Duration::from_millis(250));
        let (shot, ok) = save_shot_png(self.hwnd, &p)?;
        let (sw, sh) = (shot.width, shot.height);
        self.last_shot = Some(shot);
        let fname = p
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.shots.push(p.to_string_lossy().into_owned());
        t.check(ok, format!("screenshot {fname} is not blank"));
        let st = self.state(false)?;
        if let Some(win) = json_pt2(st.get("window")) {
            let matches = (sw as f64 - win[0]).abs() < 0.5 && (sh as f64 - win[1]).abs() < 0.5;
            if !matches {
                t.check(
                    false,
                    format!(
                        "the window kept its size ({win:?} in editor_state, {sw}x{sh} on screen): the display scale changed mid-run; rerun"
                    ),
                );
            }
        }
        Ok(p)
    }
}

fn snap_diff(v: f64, step: f64) -> f64 {
    (v / step - (v / step).round()).abs()
}

fn metric_errors(cap: &Json, name: &str) -> Vec<Json> {
    cap.get("budget_errors")
        .and_then(Json::as_array)
        .map(|arr| {
            arr.iter()
                .filter(|e| text(e, "metric") == Some(name))
                .cloned()
                .collect()
        })
        .unwrap_or_default()
}

fn find_outliner_row(ed: &mut Editor<'_>, path: &str) -> Result<Option<u64>, String> {
    wait_for(Duration::from_secs(5), Duration::from_millis(100), || {
        let s = ed.state(false)?;
        let row = at(&s, "outliner.rows")
            .and_then(Json::as_array)
            .and_then(|rows| {
                rows.iter()
                    .find(|r| text(r, "path") == Some(path))
                    .and_then(|r| r.get("row").and_then(Json::as_u64))
            });
        Ok(row)
    })
}

fn query_item(builder: &mut Mcp, path_prefix: &str, fields: &[&str]) -> Result<Json, String> {
    let q = call(
        builder,
        "world_query",
        Json::obj([
            ("path_prefix", Json::from(path_prefix)),
            (
                "fields",
                Json::arr(fields.iter().map(|f| Json::from(*f))),
            ),
        ]),
    )?;
    at(&q, "items.0")
        .cloned()
        .ok_or_else(|| format!("world_query {path_prefix} returned no items: {q}"))
}

fn big_world_check(
    t: &mut Tally<'_>,
    out: &Path,
    port: u64,
    big: usize,
) -> Result<Json, String> {
    let exe = exe_path("specula", true);
    if !exe.is_file() {
        t.check(
            false,
            format!(
                "{} exists for the big-world check (cargo build -p specula --release)",
                exe.display()
            ),
        );
        return Ok(empty_obj());
    }
    let bout = out.join("big");
    std::fs::create_dir_all(&bout).map_err(|e| format!("{}: {e}", bout.display()))?;
    let perf_s = perf_toml().to_string_lossy().into_owned();
    let caps_dir = bout.join("captures");
    let caps_s = caps_dir.to_string_lossy().into_owned();
    let worlds_s = bout.join("worlds").to_string_lossy().into_owned();
    let mut eng = ProcEngine::start(
        &exe,
        port,
        &bout.join("engine.log"),
        &[
            "--adapter",
            "integrated",
            "--size",
            "1280x800",
            "--perf",
            &perf_s,
            "--captures",
            &caps_s,
            "--worlds",
            &worlds_s,
            "--owner",
            "owner-proxy",
        ],
        &bout,
    )?;
    let mut res_pairs = vec![("entities", Json::Num(big as f64))];
    {
        let mut own = eng.mcp("owner")?;
        let mut other = eng.mcp("measure")?;
        call(
            &mut own,
            "agent_hello",
            Json::obj([
                ("name", Json::from("owner-proxy")),
                ("role", Json::from("owner")),
            ]),
        )?;
        call(
            &mut other,
            "agent_hello",
            Json::obj([
                ("name", Json::from("measure")),
                ("role", Json::from("builder")),
            ]),
        )?;
        let hwnd = wait_for(Duration::from_secs(30), Duration::from_millis(100), || {
            Ok(find_window(eng.pid()))
        })?;
        let Some(hwnd) = hwnd else {
            t.check(false, "big world: the engine's window is up");
            own.close();
            other.close();
            let _ = eng.stop()?;
            return Ok(Json::obj(res_pairs));
        };
        park_cursor(hwnd);
        let groups = (big / 10_000).max(1);
        let per = big / groups;
        let t0 = Instant::now();
        for g in 0..groups {
            call(
                &mut own,
                "world_spawn",
                Json::obj([
                    ("name", Json::from(format!("g{g}").as_str())),
                    ("shape", Json::from("group")),
                ]),
            )?;
            let parent = format!("/g{g}");
            let mut b = 0usize;
            while b < per {
                let n = 1000.min(per - b);
                let ops: Vec<Json> = (0..n)
                    .map(|i| {
                        Json::obj([
                            ("op", Json::from("spawn")),
                            ("name", Json::from(format!("e{g}_{:05}", b + i).as_str())),
                            ("shape", Json::from("group")),
                            ("parent", Json::from(parent.as_str())),
                        ])
                    })
                    .collect();
                call(&mut own, "world_batch", Json::obj([("ops", Json::arr(ops))]))?;
                b += 1000;
            }
        }
        let spawn_s = (t0.elapsed().as_secs_f64() * 10.0).round() / 10.0;
        res_pairs.push(("spawn_s", Json::Num(spawn_s)));
        t.cx.say(format!(
            "  big world: {} entities spawned in {spawn_s} s",
            groups * per
        ));
        call(
            &mut own,
            "time_control",
            Json::obj([("action", Json::from("pause"))]),
        )?;
        let mut ed = Editor::new(&mut own, hwnd, bout.clone());
        ed.input(vec![
            Json::obj([("key", Json::from("F7"))]),
            Json::obj([("wait", Json::Num(10.0))]),
        ])?;
        std::thread::sleep(Duration::from_secs(1));
        let idle = call(
            &mut other,
            "perf_capture",
            Json::obj([
                ("frames", Json::Num(90.0)),
                ("trace", Json::Bool(false)),
                ("label", Json::from("big_open_idle")),
            ]),
        )?;
        let box_rect = ed.widget("ol_search")?;
        if t.check(box_rect.is_some(), "the outliner's search box shows") {
            let r = box_rect.unwrap_or([0.0; 4]);
            ed.input(vec![Json::obj([("click", pt2_json(rect_centre(r)))])])?;
            let th = std::thread::spawn(move || {
                let c = call(
                    &mut other,
                    "perf_capture",
                    Json::obj([
                        ("frames", Json::Num(120.0)),
                        ("trace", Json::Bool(false)),
                        ("label", Json::from("big_searching")),
                    ]),
                );
                (other, c)
            });
            let mut rounds = 0usize;
            while !th.is_finished() && rounds < 20 {
                let _ = raw(
                    ed.owner,
                    "editor_input",
                    Json::obj([(
                        "steps",
                        Json::arr([
                            Json::obj([("text", Json::from("zq"))]),
                            Json::obj([("wait", Json::Num(12.0))]),
                            Json::obj([("key", Json::from("Backspace"))]),
                            Json::obj([("key", Json::from("Backspace"))]),
                        ]),
                    )]),
                );
                rounds += 1;
            }
            let (mut other_back, cap_res) =
                th.join().map_err(|_| "big_searching thread panicked")?;
            let cap = cap_res?;
            let st = ed.state(false)?;
            let scanned = at(&st, "outliner.entities")
                .and_then(Json::as_u64)
                .unwrap_or(0) as usize;
            for (label, key, c) in [
                ("open, idle", "big_open_idle", &idle),
                ("searching", "big_searching", &cap),
            ] {
                let m = cpu_frame_metrics(&caps_dir, key);
                let errs: Vec<&str> = c
                    .get("budget_errors")
                    .and_then(Json::as_array)
                    .map(|a| a.iter().filter_map(|e| text(e, "metric")).collect())
                    .unwrap_or_default();
                t.cx.say(format!(
                    "  big world, editor {label}: {:?} frames, cpu_p95={:?} cpu_max={:?} alloc_p95={:?}, budget errors {errs:?}",
                    c.get("frames").and_then(Json::as_u64),
                    m.cpu_frame_p95_ms,
                    m.cpu_frame_max_ms,
                    m.allocations_p95,
                ));
                res_pairs.push((
                    key,
                    Json::obj([
                        ("frames", c.get("frames").cloned().unwrap_or(Json::Null)),
                        ("frame_ms", c.get("frame_ms").cloned().unwrap_or(Json::Null)),
                        (
                            "measured",
                            Json::obj([
                                (
                                    "cpu_frame_p95_ms",
                                    m.cpu_frame_p95_ms.map(Json::Num).unwrap_or(Json::Null),
                                ),
                                (
                                    "cpu_frame_max_ms",
                                    m.cpu_frame_max_ms.map(Json::Num).unwrap_or(Json::Null),
                                ),
                                (
                                    "allocations_p95",
                                    m.allocations_p95.map(Json::Num).unwrap_or(Json::Null),
                                ),
                            ]),
                        ),
                        (
                            "budget_errors",
                            c.get("budget_errors").cloned().unwrap_or(Json::Null),
                        ),
                    ]),
                ));
            }
            let cap_frames = cap.get("frames").and_then(Json::as_u64).unwrap_or(0);
            t.check(
                cap_frames >= 60 && scanned >= groups * per,
                format!("a search ran over all {scanned} entities while {cap_frames} frames were measured"),
            );
            let cpu_errs = metric_errors(&cap, "cpu_frame_p95_ms");
            t.check(
                cpu_errs.is_empty(),
                format!("searching {big} entities keeps the CPU-frame budget ({cpu_errs:?})"),
            );
            let alloc_errs = metric_errors(&cap, "allocations_per_frame_p95");
            t.check(
                alloc_errs.is_empty(),
                format!("... and the allocation budget ({alloc_errs:?})"),
            );
            other_back.close();
        } else {
            other.close();
        }
        own.close();
    }
    let (_, log) = eng.stop()?;
    let val_errs = ProcEngine::validation_errors(&log);
    res_pairs.push((
        "validation_errors",
        val_errs.map(|n| Json::Num(n as f64)).unwrap_or(Json::Null),
    ));
    t.check(
        val_errs == Some(0),
        format!("big world: validation errors at shutdown: {val_errs:?}"),
    );
    Ok(Json::obj(res_pairs))
}

fn run_main_window(
    t: &mut Tally<'_>,
    eng: &ProcEngine,
    out: &Path,
    frames: usize,
) -> Result<(Vec<String>, Json), String> {
    let mut owner = eng.mcp("owner")?;
    let mut builder = eng.mcp("builder")?;
    let mut claimer = eng.mcp("claimer")?;
    wait_hello(&mut owner, "owner-proxy", "owner")?;
    wait_hello(&mut builder, "builder-1", "builder")?;
    wait_hello(&mut claimer, "claimer", "builder")?;

    let info = call(&mut owner, "engine_info", empty_obj())?;
    let gpu = text(&info, "gpu.name").unwrap_or("").to_owned();
    t.cx.say(format!("GPU: {gpu}"));
    let mut report_pairs: Vec<(&str, Json)> = vec![
        ("adapter", Json::from("integrated")),
        ("gpu", Json::from(gpu.as_str())),
    ];

    let hwnd = wait_for(Duration::from_secs(30), Duration::from_millis(100), || {
        Ok(find_window(eng.pid()))
    })?;
    let Some(hwnd) = hwnd else {
        t.check(false, "the engine's window is up");
        return Ok((Vec::new(), Json::obj(report_pairs)));
    };
    park_cursor(hwnd);
    call(
        &mut owner,
        "time_control",
        Json::obj([("action", Json::from("pause"))]),
    )?;

    // -- two crates in front of the game's camera, one claimed by another agent --
    let init_cam = at(&info, "window.camera").cloned();
    let target = init_cam
        .as_ref()
        .and_then(|c| json_pt3(c.get("target")))
        .unwrap_or([0.0, 0.0, 0.0]);
    call(
        &mut builder,
        "world_spawn",
        Json::obj([
            ("name", Json::from("editor_test")),
            ("shape", Json::from("group")),
            ("position", pt3_json([target[0], target[1] + 1.2, target[2]])),
        ]),
    )?;
    let a_ = call(
        &mut builder,
        "world_spawn",
        Json::obj([
            ("name", Json::from("crate_a")),
            ("parent", Json::from("/editor_test")),
            ("shape", Json::from("cube")),
            ("position", pt3_json([-2.0, 0.0, 0.0])),
            ("color", Json::from("#c8783c")),
        ]),
    )?;
    let b_ = call(
        &mut builder,
        "world_spawn",
        Json::obj([
            ("name", Json::from("crate_b")),
            ("parent", Json::from("/editor_test")),
            ("shape", Json::from("cube")),
            ("position", pt3_json([2.0, 0.0, 0.0])),
            ("color", Json::from("#3c78c8")),
        ]),
    )?;
    let ida = a_.get("id").and_then(Json::as_u64).unwrap_or(0);
    let idb = b_.get("id").and_then(Json::as_u64).unwrap_or(0);

    if let Some(cam) = init_cam.as_ref().filter(|c| matches!(c, Json::Obj(_))) {
        let fov = json_f64(cam.get("fov_y_deg")).unwrap_or(50.0);
        let mut seen = vec![0u64, 0u64];
        for up in [4.0, 6.0, 9.0, 13.0, 18.0] {
            call(
                &mut builder,
                "world_set",
                Json::obj([
                    ("path", Json::from("/editor_test")),
                    ("position", pt3_json([target[0], target[1] + up, target[2]])),
                ]),
            )?;
            seen.clear();
            for p in ["/editor_test/crate_a", "/editor_test/crate_b"] {
                let q = call(
                    &mut builder,
                    "sight_query",
                    Json::obj([
                        ("path", Json::from(p)),
                        ("eye", cam.get("eye").cloned().unwrap_or(Json::Null)),
                        ("target", cam.get("target").cloned().unwrap_or(Json::Null)),
                        ("fov_y_deg", Json::Num(fov)),
                        ("width", Json::Num(1280.0)),
                        ("height", Json::Num(800.0)),
                    ]),
                )?;
                seen.push(q.get("visible_px").and_then(Json::as_u64).unwrap_or(0));
            }
            if seen.iter().copied().min().unwrap_or(0) >= 80 {
                report_pairs.push(("crates_raised_m", Json::Num(up)));
                break;
            }
        }
        t.check(
            seen.iter().copied().min().unwrap_or(0) >= 80,
            format!("both crates are visible in the game's view ({seen:?} px)"),
        );
    }
    call(
        &mut claimer,
        "claim_take",
        Json::obj([
            ("path", Json::from("/editor_test/crate_b")),
            ("lease_s", Json::Num(600.0)),
            ("note", Json::from("painting it")),
        ]),
    )?;

    // -- open the editor with the human's key (the OS path) --
    os_key(hwnd, VK_F7);
    let opened = wait_for(Duration::from_secs(10), Duration::from_millis(100), || {
        let s = call(&mut owner, "editor_state", empty_obj())?;
        Ok((s.get("open").and_then(Json::as_bool) == Some(true)).then_some(s))
    })?;
    if !t.check(opened.is_some(), "F7 in the window opens the editor") {
        return Ok((Vec::new(), Json::obj(report_pairs)));
    }
    let mut ed = Editor::new(&mut owner, hwnd, out.to_path_buf());
    let ps = call(ed.owner, "play_state", empty_obj())?;
    t.check(
        ps.get("paused").and_then(Json::as_bool) == Some(true),
        format!(
            "the game pauses while the editor holds the window (paused={:?})",
            ps.get("paused")
        ),
    );
    let st = ed.settled(Duration::from_secs(10))?;
    let size = json_pt2(st.get("window")).unwrap_or([1280.0, 800.0]);
    let cam = st.get("camera").cloned().unwrap_or(Json::Null);
    let (ca, qa) = screen_centre(&mut builder, "/editor_test/crate_a", &cam, size)?;
    let (cb, qb) = screen_centre(&mut builder, "/editor_test/crate_b", &cam, size)?;
    if !t.check(
        ca.is_some() && cb.is_some(),
        format!(
            "both crates are on screen in the editor's view (centres {ca:?} and {cb:?}; {:?} and {:?} px visible through its camera)",
            qa.get("visible_px"),
            qb.get("visible_px")
        ),
    ) {
        return Ok((ed.shots, Json::obj(report_pairs)));
    }
    let ca = ca.unwrap_or([0.0, 0.0]);
    let cb = cb.unwrap_or([0.0, 0.0]);
    let vp = json_rect(st.get("viewport")).unwrap_or([0.0; 4]);
    let inside = |p: [f64; 2]| p[0] >= vp[0] && p[0] < vp[0] + vp[2] && p[1] >= vp[1] && p[1] < vp[1] + vp[3];
    t.check(
        inside(ca) && inside(cb),
        format!("the crates are in the viewport between the panels ({ca:?}, {cb:?}, viewport {vp:?})"),
    );
    ed.shot(t, "editor_open")?;
    let before_px = ed
        .last_shot
        .as_ref()
        .map(|s| patch_colour(s, ca, 4))
        .unwrap_or([0; 3]);
    t.check(
        orange(before_px),
        format!("crate_a draws at its spot before anything is selected (mean colour {before_px:?})"),
    );

    // -- click select: the OS path, then editor_input --
    park_cursor(hwnd);
    os_click(hwnd, cb[0], cb[1]);
    let s = wait_for(Duration::from_secs(10), Duration::from_millis(100), || {
        let s = ed.settled(Duration::from_secs(10))?;
        let has_sel = s
            .get("selection")
            .and_then(Json::as_array)
            .is_some_and(|a| !a.is_empty());
        Ok(has_sel.then_some(s))
    })?
    .unwrap_or_else(empty_obj);
    let sel: Vec<u64> = s
        .get("selection")
        .and_then(Json::as_array)
        .map(|a| a.iter().filter_map(|x| x.get("id").and_then(Json::as_u64)).collect())
        .unwrap_or_default();
    t.check(
        sel == [idb],
        format!("a click in the window selects crate_b from the ID buffer (selection {sel:?})"),
    );
    let s = ed.input(vec![Json::obj([("click", pt2_json(ca))])])?;
    let sel: Vec<u64> = s
        .get("selection")
        .and_then(Json::as_array)
        .map(|a| a.iter().filter_map(|x| x.get("id").and_then(Json::as_u64)).collect())
        .unwrap_or_default();
    t.check(
        sel == [ida],
        format!("editor_input's click selects crate_a (selection {sel:?})"),
    );
    let insp = s.get("inspector").cloned().unwrap_or_else(empty_obj);
    t.check(
        insp.get("id").and_then(Json::as_u64) == Some(ida)
            && text(&insp, "created_by") == Some("builder-1"),
        format!(
            "the inspector shows crate_a, made by builder-1 ({:?}, {:?})",
            text(&insp, "path"),
            text(&insp, "created_by")
        ),
    );
    let rows = at(&s, "outliner.rows")
        .and_then(Json::as_array)
        .map(<[Json]>::to_vec)
        .unwrap_or_default();
    t.check(
        rows.iter().any(|r| r.get("id").and_then(Json::as_u64) == Some(ida)),
        "the outliner reveals the selected crate",
    );
    let claimed_rows: Vec<&Json> = rows
        .iter()
        .filter(|r| r.get("id").and_then(Json::as_u64) == Some(idb))
        .collect();
    t.check(
        !claimed_rows.is_empty() && text(claimed_rows[0], "claimed_by") == Some("claimer"),
        format!("the outliner shows crate_b claimed by claimer ({claimed_rows:?})"),
    );
    ed.shot(t, "selected_crate_a")?;

    // -- translate drag with snapping; the world is unchanged until the release --
    let before = query_item(&mut builder, "/editor_test/crate_a", &["position", "version"])?;
    let before_pos = json_pt3(before.get("position")).unwrap_or([0.0; 3]);
    let last_hist = call(
        &mut builder,
        "world_history",
        Json::obj([("limit", Json::Num(1.0))]),
    )?;
    let last_seq = last_hist.get("entries").cloned().unwrap_or_else(|| Json::arr([]));
    let hx = json_pt2(at(&s, "gizmo.handles.axis_x"));
    let o = json_pt2(at(&s, "gizmo.origin"));
    if !t.check(
        hx.is_some() && o.is_some(),
        format!("the translate gizmo shows its X handle ({:?})", s.get("gizmo")),
    ) {
        return Ok((ed.shots, Json::obj(report_pairs)));
    }
    let hx = hx.unwrap_or([0.0; 2]);
    let o = o.unwrap_or([0.0; 2]);
    let dx = hx[0] - o[0];
    let dy = hx[1] - o[1];
    let norm = (dx * dx + dy * dy).sqrt().max(1.0);
    let to = [hx[0] + dx / norm * 140.0, hx[1] + dy / norm * 140.0];
    let mid_pt = [(hx[0] + to[0]) / 2.0, (hx[1] + to[1]) / 2.0];
    let (err, _) = raw(
        ed.owner,
        "editor_input",
        Json::obj([(
            "steps",
            Json::arr([
                Json::obj([("press", pt2_json(hx))]),
                Json::obj([("move", pt2_json(mid_pt))]),
                Json::obj([("move", pt2_json(to))]),
                Json::obj([("wait", Json::Num(3.0))]),
            ]),
        )]),
    )?;
    t.check(err.is_none(), format!("a drag starts on the X handle ({err:?})"));
    let mid = ed.state(false)?;
    t.check(
        mid.get("dragging").and_then(Json::as_bool) == Some(true),
        "the drag is in progress",
    );
    let during = query_item(&mut builder, "/editor_test/crate_a", &["position", "version"])?;
    t.check(
        during == before,
        format!("while dragging, the world is unchanged (preview only): {before} -> {during}"),
    );
    let now_hist = call(
        &mut builder,
        "world_history",
        Json::obj([("limit", Json::Num(1.0))]),
    )?;
    let now_seq = now_hist.get("entries").cloned().unwrap_or_else(|| Json::arr([]));
    t.check(now_seq == last_seq, "while dragging, nothing was journaled");
    ed.shot(t, "dragging_preview")?;
    let during_px = ed
        .last_shot
        .as_ref()
        .map(|s| patch_colour(s, ca, 4))
        .unwrap_or([0; 3]);
    t.check(
        !orange(during_px),
        format!(
            "while dragging, the window draws crate_a moved away from its spot: the preview patches the draws (mean colour there {during_px:?})"
        ),
    );
    let moved_to = json_pt2(at(&mid, "gizmo.origin"));
    let seen_orange = match (ed.last_shot.as_ref(), moved_to) {
        (Some(sh), Some(pt)) => orange_pixels(sh, pt, 10),
        _ => 0,
    };
    t.check(
        seen_orange >= 60,
        format!("... and draws it where the drag has it, under the gizmo ({seen_orange} crate-coloured pixels at {moved_to:?})"),
    );
    ed.input(vec![Json::obj([("release", pt2_json(to))])])?;
    let after = query_item(&mut builder, "/editor_test/crate_a", &["position", "version"])?;
    let after_pos = json_pt3(after.get("position")).unwrap_or([0.0; 3]);
    let moved = after_pos[0] - before_pos[0];
    let grp = query_item(&mut builder, "/editor_test", &["position"])?;
    let grp_pos = json_pt3(grp.get("position")).unwrap_or([0.0; 3]);
    let world_x = grp_pos[0] + after_pos[0];
    t.check(
        moved > 0.2,
        format!("the drag moved crate_a along +X ({before_pos:?} -> {after_pos:?})"),
    );
    t.check(
        snap_diff(world_x, 0.25) < 1e-3,
        format!("snapping put it on a 0.25 m grid line (world x {world_x:.4})"),
    );
    t.check(
        after_pos[1] == before_pos[1] && after_pos[2] == before_pos[2],
        "only X changed",
    );
    let hist = history_by(&mut builder, "/editor_test/crate_a")?;
    let last = hist.first().cloned().unwrap_or_else(empty_obj);
    let last_kind = text(&last, "kind");
    t.check(
        text(&last, "by") == Some("window:owner")
            && matches!(last_kind, Some("batch") | Some("set")),
        format!(
            "the move is one journal entry by window:owner ({})",
            short_str(&last.to_string(), 200)
        ),
    );
    report_pairs.push((
        "move",
        Json::obj([
            ("before", before.clone()),
            ("after", after.clone()),
            (
                "journal",
                last.get("id")
                    .or_else(|| last.get("seq"))
                    .cloned()
                    .unwrap_or(Json::Null),
            ),
        ]),
    ));
    ed.shot(t, "moved")?;

    // -- rotate and scale, snapped --
    ed.input(vec![
        Json::obj([("key", Json::from("E"))]),
        Json::obj([("wait", Json::Num(2.0))]),
    ])?;
    let gs = ed.state(false)?;
    let hy = json_pt2(at(&gs, "gizmo.handles.ring_y"));
    let go = json_pt2(at(&gs, "gizmo.origin"));
    if t.check(hy.is_some() && go.is_some(), "the rotate gizmo shows its Y ring") {
        let hy = hy.unwrap_or([0.0; 2]);
        ed.input(vec![
            Json::obj([
                ("drag", pt2_json(hy)),
                ("to", pt2_json([hy[0] + 70.0, hy[1] + 25.0])),
                ("frames", Json::Num(8.0)),
            ]),
            Json::obj([("wait", Json::Num(2.0))]),
        ])?;
        let r = json_pt3(
            query_item(&mut builder, "/editor_test/crate_a", &["rotation_deg"])?.get("rotation_deg"),
        )
        .unwrap_or([0.0; 3]);
        t.check(
            r.iter().any(|v| v.abs() > 1.0) && r.iter().all(|v| snap_diff(*v, 15.0) < 1e-3),
            format!("a ring drag turns it by 15 degree steps ({r:?})"),
        );
        ed.shot(t, "rotated")?;
    }
    ed.input(vec![
        Json::obj([("key", Json::from("R"))]),
        Json::obj([("wait", Json::Num(2.0))]),
    ])?;
    let gs = ed.state(false)?;
    let hx = json_pt2(at(&gs, "gizmo.handles.axis_x"));
    let go = json_pt2(at(&gs, "gizmo.origin"));
    if t.check(hx.is_some() && go.is_some(), "the scale gizmo shows its X handle") {
        let hx = hx.unwrap_or([0.0; 2]);
        let go = go.unwrap_or([0.0; 2]);
        let d = [hx[0] - go[0], hx[1] - go[1]];
        ed.input(vec![
            Json::obj([
                ("drag", pt2_json(hx)),
                ("to", pt2_json([hx[0] + d[0] * 0.8, hx[1] + d[1] * 0.8])),
                ("frames", Json::Num(8.0)),
            ]),
            Json::obj([("wait", Json::Num(2.0))]),
        ])?;
        let sc = json_pt3(
            query_item(&mut builder, "/editor_test/crate_a", &["scale"])?.get("scale"),
        )
        .unwrap_or([0.0; 3]);
        t.check(
            sc[0] > 1.2 && snap_diff(sc[0], 0.1) < 1e-3 && sc[1] == 1.0 && sc[2] == 1.0,
            format!("an axis drag scales X by 0.1 steps ({sc:?})"),
        );
    }
    ed.input(vec![
        Json::obj([("key", Json::from("W"))]),
        Json::obj([("wait", Json::Num(2.0))]),
    ])?;

    // -- the inspector: type a value --
    let s = ed.press_widget(t, "f_py")?.unwrap_or_else(empty_obj);
    t.check(
        at(&s, "typing.field").and_then(Json::as_str) == Some("py"),
        format!("clicking the Y field starts typing it ({:?})", s.get("typing")),
    );
    let s = ed.input(vec![
        Json::obj([("text", Json::from("7"))]),
        Json::obj([("wait", Json::Num(1.0))]),
    ])?;
    let own_t = s.get("typing").cloned().unwrap_or_else(empty_obj);
    let b_state = call(&mut builder, "editor_state", empty_obj())?;
    let b_t = b_state.get("typing").cloned().unwrap_or_else(empty_obj);
    t.check(
        own_t.get("text").is_some_and(|v| !v.is_null())
            && b_t.get("text").is_none()
            && b_t.get("redacted").and_then(Json::as_bool) == Some(true)
            && b_t.get("chars").is_none(),
        format!(
            "the owner's editor_state shows the field being typed; another agent's has only its length ({own_t} / {b_t})"
        ),
    );
    ed.input(vec![
        Json::obj([("key", Json::from("Backspace"))]),
        Json::obj([("wait", Json::Num(1.0))]),
    ])?;
    ed.input(vec![
        Json::obj([("text", Json::from("1.5"))]),
        Json::obj([("key", Json::from("Enter"))]),
        Json::obj([("wait", Json::Num(2.0))]),
    ])?;
    let y = json_pt3(query_item(&mut builder, "/editor_test/crate_a", &["position"])?.get("position"))
        .unwrap_or([0.0; 3])[1];
    t.check(
        (y - 1.5).abs() < 1e-6,
        format!("typing 1.5 and Enter sets position Y ({y})"),
    );
    let hist = history_by(&mut builder, "/editor_test/crate_a")?;
    t.check(
        hist.first().and_then(|e| text(e, "by")) == Some("window:owner"),
        "the inspector edit is journaled as window:owner",
    );
    ed.shot(t, "inspector_edit")?;

    // -- undo and redo --
    ed.input(vec![
        Json::obj([("key", Json::from("Ctrl+Z"))]),
        Json::obj([("wait", Json::Num(2.0))]),
    ])?;
    let y2 = json_pt3(query_item(&mut builder, "/editor_test/crate_a", &["position"])?.get("position"))
        .unwrap_or([0.0; 3])[1];
    t.check(
        (y2 - before_pos[1]).abs() < 1e-6,
        format!("Ctrl+Z undoes it (Y {y} -> {y2})"),
    );
    let hist = history_by(&mut builder, "/editor_test/crate_a")?;
    let top_h = hist.first().cloned().unwrap_or_else(empty_obj);
    t.check(
        text(&top_h, "by") == Some("window:owner") && text(&top_h, "kind") == Some("undo"),
        format!(
            "the undo is a world_undo entry by window:owner ({})",
            short_str(&top_h.to_string(), 160)
        ),
    );
    ed.input(vec![
        Json::obj([("key", Json::from("Ctrl+Y"))]),
        Json::obj([("wait", Json::Num(2.0))]),
    ])?;
    let y3 = json_pt3(query_item(&mut builder, "/editor_test/crate_a", &["position"])?.get("position"))
        .unwrap_or([0.0; 3])[1];
    t.check((y3 - 1.5).abs() < 1e-6, format!("Ctrl+Y redoes it ({y3})"));

    // -- one editor_input call, one commit (AGENTS rule 14) --
    let n_before = history_by(&mut builder, "/editor_test/crate_a")?.len();
    let s = ed.input(vec![
        Json::obj([("key", Json::from("Ctrl+Z"))]),
        Json::obj([("key", Json::from("Ctrl+Y"))]),
        Json::obj([("wait", Json::Num(2.0))]),
    ])?;
    let n_after = history_by(&mut builder, "/editor_test/crate_a")?.len();
    let st_text = text(&s, "status.text").unwrap_or("");
    t.check(
        n_after == n_before + 1 && st_text.contains("one edit"),
        format!(
            "two edits in one editor_input call: the first is made, the second refused ({} new entries; {st_text})",
            n_after as isize - n_before as isize
        ),
    );
    ed.input(vec![
        Json::obj([("key", Json::from("Ctrl+Y"))]),
        Json::obj([("wait", Json::Num(2.0))]),
    ])?;
    let y4 = json_pt3(query_item(&mut builder, "/editor_test/crate_a", &["position"])?.get("position"))
        .unwrap_or([0.0; 3])[1];
    t.check(
        (y4 - 1.5).abs() < 1e-6,
        format!("... and the redo goes through in a call of its own ({y4})"),
    );

    // -- probe 5: an edit an agent drove is journaled with the agent (via) and its call --
    let h5 = call(
        &mut builder,
        "world_history",
        Json::obj([
            ("path_prefix", Json::from("/editor_test/crate_a")),
            ("limit", Json::Num(1.0)),
            ("response_format", Json::from("detailed")),
        ]),
    )?;
    let e5 = at(&h5, "entries.0").cloned().unwrap_or_else(empty_obj);
    t.check(
        text(&e5, "by") == Some("window:owner") && text(&e5, "via") == Some("owner-proxy"),
        format!(
            "an editor_input edit is the human's, via the agent that drove it ({})",
            short_str(&e5.to_string(), 200)
        ),
    );
    let e5_call = e5.get("call").and_then(Json::as_u64).unwrap_or(0);
    let tc = if e5_call > 0 {
        call(
            ed.owner,
            "trace_call",
            Json::obj([("call", Json::Num(e5_call as f64))]),
        )?
    } else {
        empty_obj()
    };
    let tool = text(&tc, "call.tool");
    let e5_id = e5.get("id");
    let in_journal = e5_id.is_some()
        && tc
            .get("journal")
            .and_then(Json::as_array)
            .is_some_and(|a| a.iter().any(|x| Some(x) == e5_id));
    t.check(
        tool == Some("editor_input") && in_journal,
        format!(
            "... and its call is the editor_input call, which lists the entry (call {e5_call}: {tool:?}, journal {:?})",
            tc.get("journal")
        ),
    );

    // -- probe 6: an agent's change while the human types refuses the human's value --
    let s = ed.press_widget(t, "f_px")?.unwrap_or_else(empty_obj);
    t.check(
        at(&s, "typing.field").and_then(Json::as_str) == Some("px"),
        format!("clicking the X field starts typing it ({:?})", s.get("typing")),
    );
    ed.input(vec![Json::obj([("text", Json::from("3"))])])?;
    let cur = json_pt3(query_item(&mut builder, "/editor_test/crate_a", &["position"])?.get("position"))
        .unwrap_or([0.0; 3]);
    let theirs = [round3(cur[0] + 0.5), cur[1], cur[2]];
    call(
        &mut builder,
        "world_set",
        Json::obj([
            ("path", Json::from("/editor_test/crate_a")),
            ("position", pt3_json(theirs)),
        ]),
    )?;
    let s = ed.input(vec![
        Json::obj([("key", Json::from("Enter"))]),
        Json::obj([("wait", Json::Num(3.0))]),
    ])?;
    let st_text = text(&s, "status.text").unwrap_or("");
    t.check(
        at(&s, "last_edit.answer.error").and_then(Json::as_str) == Some("stale_version")
            && st_text.contains("builder-1"),
        format!(
            "Enter after an agent's change is refused stale_version, naming who changed it ({})",
            short_str(st_text, 200)
        ),
    );
    let now_x = json_pt3(query_item(&mut builder, "/editor_test/crate_a", &["position"])?.get("position"))
        .unwrap_or([0.0; 3])[0];
    t.check(
        (now_x - theirs[0]).abs() < 1e-6,
        format!("... and the agent's value stays ({now_x}, theirs {})", theirs[0]),
    );

    // -- review R3 of m5-text: typing a text's words in the inspector's Text field --
    call(
        &mut builder,
        "world_spawn",
        Json::obj([
            ("name", Json::from("epitaph")),
            ("parent", Json::from("/editor_test")),
            ("shape", Json::from("text")),
            ("position", pt3_json([3.0, 0.0, -3.0])),
            ("visible", Json::Bool(false)),
            (
                "text",
                Json::obj([("text", Json::from("Here lies")), ("size", Json::Num(0.3))]),
            ),
        ]),
    )?;
    let row = find_outliner_row(&mut ed, "/editor_test/epitaph")?;
    let box_rect = match row {
        Some(r) => ed.widget(&format!("ol_row[{r}]"))?,
        None => None,
    };
    if t.check(
        box_rect.is_some(),
        format!("the epitaph shows in the outliner (row {row:?})"),
    ) {
        let r = box_rect.unwrap_or([0.0; 4]);
        ed.input(vec![Json::obj([("click", pt2_json(rect_centre(r)))])])?;
        let s = ed.press_widget(t, "in_text")?.unwrap_or_else(empty_obj);
        let typing = s.get("typing").cloned().unwrap_or_else(empty_obj);
        t.check(
            text(&typing, "field") == Some("text"),
            format!("clicking the inspector's Text field starts typing the text's words ({typing})"),
        );
        let mut steps = vec![Json::obj([("key", Json::from("Backspace"))]); 4];
        steps.push(Json::obj([("text", Json::from("rests"))]));
        steps.push(Json::obj([("key", Json::from("Enter"))]));
        steps.push(Json::obj([("wait", Json::Num(2.0))]));
        ed.input(steps)?;
        let q = query_item(&mut builder, "/editor_test/epitaph", &["text"])?;
        let words = at(&q, "text.text").and_then(Json::as_str);
        t.check(
            words == Some("Here rests"),
            format!("Backspace, typing and Enter set the text's words ({words:?})"),
        );
        let hist = history_by(&mut builder, "/editor_test/epitaph")?;
        t.check(
            hist.first().and_then(|e| text(e, "by")) == Some("window:owner"),
            "the text edit is journaled as window:owner",
        );
    }

    // -- review R4 of m5-text: >512 chars never cut, unchanged Enter writes nothing --
    let mut long = "epitaph ".repeat(187);
    long.push_str("abcd");
    call(
        &mut builder,
        "world_spawn",
        Json::obj([
            ("name", Json::from("long_epitaph")),
            ("parent", Json::from("/editor_test")),
            ("shape", Json::from("text")),
            ("position", pt3_json([3.0, 0.0, -4.0])),
            ("visible", Json::Bool(false)),
            (
                "text",
                Json::obj([("text", Json::from(long.as_str())), ("size", Json::Num(0.3))]),
            ),
        ]),
    )?;
    let row = find_outliner_row(&mut ed, "/editor_test/long_epitaph")?;
    let box_rect = match row {
        Some(r) => ed.widget(&format!("ol_row[{r}]"))?,
        None => None,
    };
    if t.check(
        box_rect.is_some(),
        format!("the 1,500-character epitaph shows in the outliner (row {row:?})"),
    ) {
        let r = box_rect.unwrap_or([0.0; 4]);
        ed.input(vec![Json::obj([("click", pt2_json(rect_centre(r)))])])?;
        let n0 = history_by(&mut builder, "/editor_test/long_epitaph")?.len();
        let s = ed.press_widget(t, "in_text")?.unwrap_or_else(empty_obj);
        let typed_len = at(&s, "typing.text")
            .and_then(Json::as_str)
            .map(str::len)
            .unwrap_or(0);
        t.check(
            typed_len == 1500,
            format!("the Text field starts with all 1,500 characters ({typed_len})"),
        );
        ed.input(vec![
            Json::obj([("key", Json::from("Enter"))]),
            Json::obj([("wait", Json::Num(2.0))]),
        ])?;
        let q = query_item(&mut builder, "/editor_test/long_epitaph", &["text"])?;
        let words = at(&q, "text.text").and_then(Json::as_str).unwrap_or("");
        let n1 = history_by(&mut builder, "/editor_test/long_epitaph")?.len();
        t.check(
            words == long && n1 == n0,
            format!(
                "Enter with nothing changed writes nothing ({} characters, {} new entries)",
                words.len(),
                n1 as isize - n0 as isize
            ),
        );
        ed.press_widget(t, "in_text")?;
        ed.input(vec![
            Json::obj([("text", Json::from("!"))]),
            Json::obj([("key", Json::from("Enter"))]),
            Json::obj([("wait", Json::Num(2.0))]),
        ])?;
        let q = query_item(&mut builder, "/editor_test/long_epitaph", &["text"])?;
        let words = at(&q, "text.text").and_then(Json::as_str).unwrap_or("");
        let mut expected = long.clone();
        expected.push('!');
        t.check(
            words == expected,
            format!("a key typed at its end keeps the whole text ({} characters)", words.len()),
        );
    }

    // -- probe 4: an agent undoes the human's top entry; Ctrl+Z sets it aside and goes on --
    call(
        &mut builder,
        "world_spawn",
        Json::obj([
            ("name", Json::from("crate_c")),
            ("parent", Json::from("/editor_test")),
            ("shape", Json::from("cube")),
            ("position", pt3_json([0.0, 0.0, -3.0])),
            ("visible", Json::Bool(false)),
        ]),
    )?;
    let row = find_outliner_row(&mut ed, "/editor_test/crate_c")?;
    let box_rect = match row {
        Some(r) => ed.widget(&format!("ol_row[{r}]"))?,
        None => None,
    };
    if t.check(
        box_rect.is_some(),
        format!("crate_c shows in the outliner (row {row:?})"),
    ) {
        let r = box_rect.unwrap_or([0.0; 4]);
        ed.input(vec![Json::obj([("click", pt2_json(rect_centre(r)))])])?;
    }
    ed.press_widget(t, "f_pz")?;
    let z0 = json_pt3(query_item(&mut builder, "/editor_test/crate_c", &["position"])?.get("position"))
        .unwrap_or([0.0; 3])[2];
    let z_target = format!("{}", round3(z0 + 0.5));
    ed.input(vec![
        Json::obj([("text", Json::from(z_target.as_str()))]),
        Json::obj([("key", Json::from("Enter"))]),
        Json::obj([("wait", Json::Num(2.0))]),
    ])?;
    let z1 = json_pt3(query_item(&mut builder, "/editor_test/crate_c", &["position"])?.get("position"))
        .unwrap_or([0.0; 3])[2];
    t.check(
        (z1 - (z0 + 0.5)).abs() < 1e-6,
        format!("the human moves crate_c in the inspector (z {z0} -> {z1})"),
    );
    ed.input(vec![
        Json::obj([("key", Json::from("Escape"))]),
        Json::obj([("wait", Json::Num(1.0))]),
    ])?;
    let st = ed.settled(Duration::from_secs(10))?;
    let cam2 = st.get("camera").cloned().unwrap_or(Json::Null);
    let win2 = json_pt2(st.get("window")).unwrap_or(size);
    let (ca2, _) = screen_centre(&mut builder, "/editor_test/crate_a", &cam2, win2)?;
    ed.input(vec![Json::obj([("click", pt2_json(ca2.unwrap_or(ca)))])])?;
    ed.press_widget(t, "f_py")?;
    let s = ed.input(vec![
        Json::obj([("text", Json::from("2"))]),
        Json::obj([("key", Json::from("Enter"))]),
        Json::obj([("wait", Json::Num(2.0))]),
    ])?;
    let top = s
        .get("undo")
        .and_then(Json::as_array)
        .and_then(|a| a.first())
        .cloned();
    let (uerr, _) = raw(
        ed.owner,
        "world_undo",
        Json::obj([
            (
                "ids",
                Json::arr(top.clone().into_iter().collect::<Vec<_>>()),
            ),
            ("force", Json::Bool(true)),
        ]),
    )?;
    t.check(
        top.is_some() && uerr.is_none(),
        format!(
            "the owner's agent undoes the human's top entry {top:?} ({})",
            short_str(uerr.as_deref().unwrap_or(""), 120)
        ),
    );
    let s = ed.input(vec![
        Json::obj([("key", Json::from("Ctrl+Z"))]),
        Json::obj([("wait", Json::Num(2.0))]),
    ])?;
    let st_text = text(&s, "status.text").unwrap_or("");
    let still_in_undo = top
        .as_ref()
        .is_some_and(|id| {
            s.get("undo")
                .and_then(Json::as_array)
                .is_some_and(|a| a.contains(id))
        });
    t.check(
        st_text.contains("set aside") && !still_in_undo,
        format!(
            "Ctrl+Z on it is refused for good and set aside ({})",
            short_str(st_text, 160)
        ),
    );
    let s = ed.input(vec![
        Json::obj([("key", Json::from("Ctrl+Z"))]),
        Json::obj([("wait", Json::Num(2.0))]),
    ])?;
    let z2 = json_pt3(query_item(&mut builder, "/editor_test/crate_c", &["position"])?.get("position"))
        .unwrap_or([0.0; 3])[2];
    let st_text = text(&s, "status.text").unwrap_or("");
    t.check(
        (z2 - z0).abs() < 1e-6 && st_text.contains("Undid"),
        format!(
            "... and the next Ctrl+Z undoes the human's earlier edit on crate_c (z {z0} restored: {z2}; {})",
            short_str(st_text, 120)
        ),
    );

    // -- simulated input is the editor's alone: it never reaches the review screen --
    ed.input(vec![
        Json::obj([("key", Json::from("F9"))]),
        Json::obj([("wait", Json::Num(3.0))]),
    ])?;
    let rv = call(
        ed.owner,
        "review_screen",
        Json::obj([("action", Json::from("status"))]),
    )?;
    t.check(
        rv.get("open").and_then(Json::as_bool) != Some(true),
        format!(
            "editor_input's F9 doesn't open the review screen ({:?})",
            rv.get("open")
        ),
    );

    // -- editor_input under the review screen: refused at once, structured --
    let (rv_err, _) = raw(
        ed.owner,
        "review_screen",
        Json::obj([("action", Json::from("open"))]),
    )?;
    let rv_opened = wait_for(Duration::from_secs(10), Duration::from_millis(100), || {
        let r = call(
            ed.owner,
            "review_screen",
            Json::obj([("action", Json::from("status"))]),
        )?;
        Ok((r.get("open").and_then(Json::as_bool) == Some(true)).then_some(true))
    })? == Some(true);
    if t.check(
        rv_err.is_none() && rv_opened,
        format!(
            "the review screen opens over the editor ({})",
            short_str(rv_err.as_deref().unwrap_or(""), 120)
        ),
    ) {
        let t0 = Instant::now();
        let (err, j) = raw(
            ed.owner,
            "editor_input",
            Json::obj([("steps", Json::arr([Json::obj([("key", Json::from("W"))])]))]),
        )?;
        let took = t0.elapsed().as_secs_f64();
        t.check(
            err.is_some()
                && text(&j, "error") == Some("window_held")
                && text(&j, "held_by").unwrap_or("").contains("review")
                && j.get("retry").and_then(Json::as_bool) == Some(true)
                && took < 5.0,
            format!(
                "editor_input while the review screen holds the window: window_held at once ({took:.1} s; {})",
                short_str(&j.to_string(), 200)
            ),
        );
        call(
            ed.owner,
            "review_screen",
            Json::obj([("action", Json::from("close"))]),
        )?;
        let _ = wait_for(Duration::from_secs(10), Duration::from_millis(100), || {
            let r = call(
                ed.owner,
                "review_screen",
                Json::obj([("action", Json::from("status"))]),
            )?;
            Ok((r.get("open").and_then(Json::as_bool) != Some(true)).then_some(true))
        })?;
    }

    // -- an agent's window_view doesn't take the window from the open editor --
    let before_cam = ed.state(false)?.get("camera").cloned();
    let (err, _) = raw(
        &mut builder,
        "window_view",
        Json::obj([
            ("eye", pt3_json([90.0, 90.0, 90.0])),
            ("target", pt3_json([0.0, 0.0, 0.0])),
        ]),
    )?;
    t.check(
        err.as_deref().is_some_and(|e| e.contains("editor_open")),
        format!(
            "window_view says the editor holds the window ({})",
            short_str(err.as_deref().unwrap_or(""), 100)
        ),
    );
    std::thread::sleep(Duration::from_millis(500));
    let info2 = call(ed.owner, "engine_info", empty_obj())?;
    let win_cam = at(&info2, "window.camera");
    t.check(
        matches!(win_cam, Some(Json::Obj(_)))
            && before_cam.is_some()
            && win_cam.and_then(|c| c.get("eye")) == before_cam.as_ref().and_then(|c| c.get("eye")),
        format!(
            "the window keeps the editor's camera when an agent calls window_view ({win_cam:?}, editor {before_cam:?})"
        ),
    );

    // -- agents see the human's edits --
    let ch = call(
        &mut builder,
        "world_changes",
        Json::obj([
            ("since", Json::Num(0.0)),
            ("limit", Json::Num(200.0)),
            ("path_prefix", Json::from("/editor_test")),
        ]),
    )?;
    let mut by: Vec<String> = ch
        .get("changes")
        .and_then(Json::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|c| text(c, "by").map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    by.sort();
    by.dedup();
    t.check(
        by.iter().any(|s| s == "window:owner"),
        format!("world_changes shows window:owner's edits to the agents ({by:?})"),
    );

    // -- a claim refuses the human --
    ed.input(vec![
        Json::obj([("click", pt2_json(cb))]),
        Json::obj([("wait", Json::Num(2.0))]),
    ])?;
    let s = ed.settled(Duration::from_secs(10))?;
    let sel: Vec<u64> = s
        .get("selection")
        .and_then(Json::as_array)
        .map(|a| a.iter().filter_map(|x| x.get("id").and_then(Json::as_u64)).collect())
        .unwrap_or_default();
    t.check(sel == [idb], format!("crate_b selected ({sel:?})"));
    let claim_str = at(&s, "inspector.claim").and_then(Json::as_str).unwrap_or("");
    t.check(
        claim_str.contains("claimer"),
        format!("the inspector says crate_b is claimed by claimer ({claim_str:?})"),
    );
    let b_before = query_item(&mut builder, "/editor_test/crate_b", &["position", "version"])?;
    if let Some(hx) = json_pt2(at(&s, "gizmo.handles.axis_x")) {
        let s = ed.input(vec![
            Json::obj([
                ("drag", pt2_json(hx)),
                ("to", pt2_json([hx[0] + 120.0, hx[1]])),
                ("frames", Json::Num(6.0)),
            ]),
            Json::obj([("wait", Json::Num(2.0))]),
        ])?;
        let st_text = text(&s, "status.text").unwrap_or("");
        let good = at(&s, "status.good").and_then(Json::as_bool).unwrap_or(false);
        t.check(
            !good && st_text.contains("claimer"),
            format!("a drag on claimed crate_b is refused, naming the claim's holder ({st_text})"),
        );
    }
    ed.shot(t, "claim_refused_drag")?;
    ed.press_widget(t, "f_px")?;
    let s = ed.input(vec![
        Json::obj([("text", Json::from("9"))]),
        Json::obj([("key", Json::from("Enter"))]),
        Json::obj([("wait", Json::Num(3.0))]),
    ])?;
    let st_text = text(&s, "status.text").unwrap_or("");
    let good = at(&s, "status.good").and_then(Json::as_bool).unwrap_or(false);
    t.check(
        !good && st_text.contains("claimer") && st_text.contains("claim"),
        format!("an inspector edit of crate_b is refused by the write policy, naming claimer ({st_text})"),
    );
    let last_edit = s.get("last_edit").cloned().unwrap_or_else(empty_obj);
    t.check(
        last_edit.get("ok").and_then(Json::as_bool) == Some(false)
            && at(&last_edit, "answer.error").and_then(Json::as_str) == Some("claimed"),
        format!(
            "the refusal is the protocol's own 'claimed' ({})",
            short_str(&last_edit.to_string(), 200)
        ),
    );
    let b_after = query_item(&mut builder, "/editor_test/crate_b", &["position", "version"])?;
    t.check(b_after == b_before, "crate_b is unchanged");
    ed.shot(t, "claim_refused_inspector")?;

    // -- box select --
    ed.input(vec![
        Json::obj([("key", Json::from("Escape"))]),
        Json::obj([("wait", Json::Num(2.0))]),
    ])?;
    let st = ed.settled(Duration::from_secs(10))?;
    let cam_b = st.get("camera").cloned().unwrap_or(Json::Null);
    let (ca_b, _) = screen_centre(&mut builder, "/editor_test/crate_a", &cam_b, size)?;
    let (cb_b, _) = screen_centre(&mut builder, "/editor_test/crate_b", &cam_b, size)?;
    if let (Some(ca_b), Some(cb_b)) = (ca_b, cb_b) {
        let x0 = ca_b[0].min(cb_b[0]) - 22.0;
        let x1 = ca_b[0].max(cb_b[0]) + 22.0;
        let y0 = ca_b[1].min(cb_b[1]) - 22.0;
        let y1 = ca_b[1].max(cb_b[1]) + 22.0;
        ed.input(vec![
            Json::obj([
                ("drag", pt2_json([x0, y0])),
                ("to", pt2_json([x1, y1])),
                ("frames", Json::Num(6.0)),
            ]),
            Json::obj([("wait", Json::Num(4.0))]),
        ])?;
        let s = ed.settled(Duration::from_secs(10))?;
        let sel: Vec<u64> = s
            .get("selection")
            .and_then(Json::as_array)
            .map(|a| a.iter().filter_map(|x| x.get("id").and_then(Json::as_u64)).collect())
            .unwrap_or_default();
        let mut paths: Vec<String> = s
            .get("selection")
            .and_then(Json::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|x| text(x, "path").map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        paths.sort();
        t.check(
            sel.contains(&ida) && sel.contains(&idb),
            format!("a box over both crates selects both ({paths:?})"),
        );
        let big: Vec<&String> = paths
            .iter()
            .filter(|p| {
                p.as_str() == "/slab"
                    || p.as_str() == "/slab/graveyard/ground"
                    || (p.matches('/').count() == 1 && p.as_str() != "/editor_test")
            })
            .collect();
        let selected_n = s.get("selected").and_then(Json::as_u64).unwrap_or(0);
        t.check(
            big.is_empty() && selected_n <= 24,
            format!(
                "... and not the slab or the graveyard ground it overlaps; at most 24 entities, each mostly inside the box by the engine's rule ({selected_n} selected: {paths:?})"
            ),
        );
        ed.shot(t, "box_select")?;
    }

    // -- authority: only the owner drives the editor --
    let (err, _) = raw(
        &mut builder,
        "editor_input",
        Json::obj([("steps", Json::arr([Json::obj([("key", Json::from("Escape"))])]))]),
    )?;
    t.check(
        err.as_deref().is_some_and(|e| e.contains("owner_only")),
        format!(
            "a builder's editor_input is refused as owner_only ({})",
            short_str(err.as_deref().unwrap_or(""), 120)
        ),
    );
    let (ferr, _) = raw(
        &mut builder,
        "world_query",
        Json::obj([("limit", Json::Num(1.0))]),
    )?;
    t.check(
        ferr.as_deref().is_some_and(|e| e.contains("session_frozen")),
        format!(
            "... a security incident: the builder's session is frozen ({})",
            short_str(ferr.as_deref().unwrap_or(""), 80)
        ),
    );
    call(
        ed.owner,
        "security_clear",
        Json::obj([
            ("all", Json::Bool(true)),
            ("note", Json::from("editor_check's builder probe")),
        ]),
    )?;
    let (ferr, _) = raw(
        &mut builder,
        "world_query",
        Json::obj([("limit", Json::Num(1.0))]),
    )?;
    t.check(
        ferr.is_none(),
        format!(
            "... and works again once the owner clears it ({})",
            short_str(ferr.as_deref().unwrap_or(""), 80)
        ),
    );

    // -- frame time with the editor open, on this GPU --
    call(
        ed.owner,
        "time_control",
        Json::obj([("action", Json::from("resume"))]),
    )?;
    std::thread::sleep(Duration::from_secs(1));
    let cap = call(
        ed.owner,
        "perf_capture",
        Json::obj([
            ("frames", Json::Num(frames as f64)),
            ("trace", Json::Bool(false)),
            ("label", Json::from("editor_open")),
        ]),
    )?;
    call(
        ed.owner,
        "time_control",
        Json::obj([("action", Json::from("pause"))]),
    )?;
    let errors = cap
        .get("budget_errors")
        .and_then(Json::as_array)
        .map(<[Json]>::to_vec)
        .unwrap_or_default();
    let frame_misses: Vec<Json> = errors
        .iter()
        .filter(|e| text(e, "metric").is_some_and(is_frame_metric))
        .cloned()
        .collect();
    let notes: Vec<Json> = errors
        .iter()
        .filter(|e| !text(e, "metric").is_some_and(is_frame_metric))
        .cloned()
        .collect();
    let open_others = other_engines(eng.pid());
    report_pairs.push((
        "perf",
        Json::obj([
            ("frames", cap.get("frames").cloned().unwrap_or(Json::Null)),
            ("frame_ms", cap.get("frame_ms").cloned().unwrap_or(Json::Null)),
            ("gpu_ms", cap.get("gpu_ms").cloned().unwrap_or(Json::Null)),
            ("budget_misses", Json::arr(frame_misses.clone())),
            ("notes", Json::arr(notes)),
            ("other_engines_running", Json::Num(open_others as f64)),
        ]),
    ));
    t.cx.say(format!(
        "  editor open: {:?} frames, frame p95 {:?} ms, GPU mean {:?} p95 {:?} ms",
        cap.get("frames").and_then(Json::as_u64),
        at(&cap, "frame_ms.p95").and_then(Json::as_f64),
        at(&cap, "gpu_ms.mean").and_then(Json::as_f64),
        at(&cap, "gpu_ms.p95").and_then(Json::as_f64),
    ));
    let cap_frames = cap.get("frames").and_then(Json::as_u64).unwrap_or(0) as usize;
    t.check(
        cap_frames >= frames / 2 && frame_misses.is_empty(),
        format!("frame time stays in budget with the editor open ({frame_misses:?})"),
    );

    // -- close: the game gets the window back --
    os_key(hwnd, VK_F7);
    let closed = wait_for(Duration::from_secs(10), Duration::from_millis(100), || {
        let s = call(ed.owner, "editor_state", empty_obj())?;
        Ok((s.get("open").and_then(Json::as_bool) != Some(true)).then_some(s))
    })?;
    t.check(closed.is_some(), "F7 closes the editor");
    call(
        ed.owner,
        "time_control",
        Json::obj([("action", Json::from("resume"))]),
    )?;
    std::thread::sleep(Duration::from_secs(1));
    let cap2 = call(
        ed.owner,
        "perf_capture",
        Json::obj([
            ("frames", Json::Num(frames as f64)),
            ("trace", Json::Bool(false)),
            ("label", Json::from("editor_closed")),
        ]),
    )?;
    call(
        ed.owner,
        "time_control",
        Json::obj([("action", Json::from("pause"))]),
    )?;
    let closed_others = other_engines(eng.pid());
    report_pairs.push((
        "perf_closed",
        Json::obj([
            ("frames", cap2.get("frames").cloned().unwrap_or(Json::Null)),
            ("frame_ms", cap2.get("frame_ms").cloned().unwrap_or(Json::Null)),
            ("gpu_ms", cap2.get("gpu_ms").cloned().unwrap_or(Json::Null)),
            ("other_engines_running", Json::Num(closed_others as f64)),
        ]),
    ));
    t.cx.say(format!(
        "  editor closed: {:?} frames, frame p95 {:?} ms, GPU mean {:?} p95 {:?} ms; other engines running: {open_others} / {closed_others}",
        cap2.get("frames").and_then(Json::as_u64),
        at(&cap2, "frame_ms.p95").and_then(Json::as_f64),
        at(&cap2, "gpu_ms.mean").and_then(Json::as_f64),
        at(&cap2, "gpu_ms.p95").and_then(Json::as_f64),
    ));

    // -- probe 1: a drag that spans an agent's world_load is cancelled and writes nothing --
    ed.input(vec![
        Json::obj([("key", Json::from("F7"))]),
        Json::obj([("wait", Json::Num(5.0))]),
    ])?;
    ed.input(vec![
        Json::obj([("key", Json::from("Escape"))]),
        Json::obj([("wait", Json::Num(2.0))]),
    ])?;
    let _ = raw(
        &mut claimer,
        "claim_release",
        Json::obj([("all", Json::Bool(true))]),
    )?;
    call(
        ed.owner,
        "world_save",
        Json::obj([("name", Json::from("editor_check"))]),
    )?;
    let st = ed.settled(Duration::from_secs(10))?;
    let cam_l = st.get("camera").cloned().unwrap_or(Json::Null);
    let win_l = json_pt2(st.get("window")).unwrap_or(size);
    let (ca_l, _) = screen_centre(&mut builder, "/editor_test/crate_a", &cam_l, win_l)?;
    if t.check(
        ca_l.is_some(),
        format!("crate_a is on screen for the load probe ({ca_l:?})"),
    ) {
        let s = ed.input(vec![Json::obj([("click", pt2_json(ca_l.unwrap_or(ca)))])])?;
        let hx = json_pt2(at(&s, "gizmo.handles.axis_x"));
        if t.check(hx.is_some(), "crate_a's gizmo shows") {
            let hx = hx.unwrap_or([0.0; 2]);
            let before_load =
                query_item(&mut builder, "/editor_test/crate_a", &["position", "version"])?;
            let (err, _) = raw(
                ed.owner,
                "editor_input",
                Json::obj([(
                    "steps",
                    Json::arr([
                        Json::obj([("press", pt2_json(hx))]),
                        Json::obj([("move", pt2_json([hx[0] + 40.0, hx[1]]))]),
                        Json::obj([("move", pt2_json([hx[0] + 120.0, hx[1]]))]),
                        Json::obj([("wait", Json::Num(3.0))]),
                    ]),
                )]),
            )?;
            let dragging_now = ed.state(false)?.get("dragging").and_then(Json::as_bool);
            t.check(
                err.is_none() && dragging_now == Some(true),
                format!("a drag is in progress ({err:?})"),
            );
            let h0 = call(
                &mut builder,
                "world_history",
                Json::obj([("limit", Json::Num(1.0))]),
            )?;
            let seq0 = at(&h0, "entries.0.id").and_then(Json::as_u64);
            let (mark_err, _) = raw(
                &mut builder,
                "sight_compare",
                Json::obj([
                    ("action", Json::from("mark")),
                    ("name", Json::from("before_load")),
                    ("width", Json::Num(320.0)),
                    ("height", Json::Num(200.0)),
                ]),
            )?;
            let (err, _) = raw(
                ed.owner,
                "world_load",
                Json::obj([
                    ("name", Json::from("editor_check")),
                    ("force", Json::Bool(true)),
                ]),
            )?;
            t.check(
                err.is_none(),
                format!(
                    "an agent loads a world mid-drag ({})",
                    short_str(err.as_deref().unwrap_or(""), 160)
                ),
            );
            let s = ed.state(false)?;
            let undo_empty = s
                .get("undo")
                .and_then(Json::as_array)
                .is_none_or(<[Json]>::is_empty);
            t.check(
                s.get("dragging").and_then(Json::as_bool) == Some(false)
                    && s.get("selected").and_then(Json::as_u64) == Some(0)
                    && undo_empty,
                format!(
                    "the load cancels the drag and clears the selection and undo history (dragging {:?}, selected {:?}, undo {:?})",
                    s.get("dragging"),
                    s.get("selected"),
                    s.get("undo")
                ),
            );
            ed.input(vec![
                Json::obj([("release", pt2_json([hx[0] + 120.0, hx[1]]))]),
                Json::obj([("wait", Json::Num(3.0))]),
            ])?;
            let after_load =
                query_item(&mut builder, "/editor_test/crate_a", &["position", "version"])?;
            let h_after = call(
                &mut builder,
                "world_history",
                Json::obj([("limit", Json::Num(5.0))]),
            )?;
            let by_human: Vec<Json> = h_after
                .get("entries")
                .and_then(Json::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter(|h| {
                            text(h, "by") == Some("window:owner")
                                && match seq0 {
                                    None => true,
                                    Some(s0) => h.get("id").and_then(Json::as_u64).unwrap_or(0) > s0,
                                }
                        })
                        .cloned()
                        .collect()
                })
                .unwrap_or_default();
            let (d_err, diff) = raw(
                &mut builder,
                "sight_compare",
                Json::obj([
                    ("action", Json::from("diff")),
                    ("name", Json::from("before_load")),
                ]),
            )?;
            let warn = diff
                .get("warnings")
                .cloned()
                .unwrap_or_else(|| Json::arr([]))
                .to_string();
            let why = mark_err.as_deref().or(d_err.as_deref()).unwrap_or(&warn);
            t.check(
                mark_err.is_none() && d_err.is_none() && warn.contains("world was replaced"),
                format!(
                    "a sight_compare diff across the load matches no subjects by id, and says so ({})",
                    short_str(why, 200)
                ),
            );
            t.check(
                by_human.is_empty() && after_load.get("position") == before_load.get("position"),
                format!(
                    "the release writes nothing (window:owner entries since: {by_human:?}; crate_a {:?} -> {:?})",
                    before_load.get("position"),
                    after_load.get("position")
                ),
            );
        }
    }

    // -- probe 9 (review R2): human's Delete during agent's editor_input wait frames --
    ed.input(vec![
        Json::obj([("key", Json::from("Escape"))]),
        Json::obj([("wait", Json::Num(2.0))]),
    ])?;
    let st = ed.settled(Duration::from_secs(10))?;
    let cam9 = st.get("camera").cloned().unwrap_or(Json::Null);
    let (ca9, _) = screen_centre(&mut builder, "/editor_test/crate_a", &cam9, size)?;
    let shots = ed.shots;
    if t.check(ca9.is_some(), "crate_a is on screen for probe 9") {
        let mut ed9 = Editor::new(&mut owner, hwnd, out.to_path_buf());
        let s = ed9.input(vec![
            Json::obj([("click", pt2_json(ca9.unwrap_or(ca)))]),
            Json::obj([("wait", Json::Num(3.0))]),
        ])?;
        let sel: Vec<String> = s
            .get("selection")
            .and_then(Json::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|x| text(x, "path").map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        if t.check(
            sel == ["/editor_test/crate_a"],
            format!("crate_a selected for probe 9 ({sel:?})"),
        ) {
            let waiter = std::thread::spawn(move || {
                let r = raw(
                    &mut owner,
                    "editor_input",
                    Json::obj([(
                        "steps",
                        Json::arr([
                            Json::obj([("wait", Json::Num(90.0))]),
                            Json::obj([("wait", Json::Num(90.0))]),
                        ]),
                    )]),
                );
                (owner, r)
            });
            std::thread::sleep(Duration::from_secs(1));
            os_key(hwnd, VK_DELETE);
            let (mut owner_back, r9) =
                waiter.join().map_err(|_| "probe 9 waiter thread panicked")?;
            let (err9, _) = r9?;
            t.check(
                err9.is_none(),
                format!(
                    "the agent's wait frames ran ({})",
                    short_str(err9.as_deref().unwrap_or(""), 120)
                ),
            );
            let mut ed_after = Editor::new(&mut owner_back, hwnd, out.to_path_buf());
            ed_after.settled(Duration::from_secs(10))?;
            let (q_err, q) = raw(
                &mut builder,
                "world_query",
                Json::obj([("path_prefix", Json::from("/editor_test/crate_a"))]),
            )?;
            let gone = q_err.is_some() && text(&q, "error") == Some("not_found");
            let h9 = call(
                &mut builder,
                "world_history",
                Json::obj([
                    ("path_prefix", Json::from("/editor_test/crate_a")),
                    ("limit", Json::Num(1.0)),
                    ("response_format", Json::from("detailed")),
                ]),
            )?;
            let e9 = at(&h9, "entries.0").cloned().unwrap_or_else(empty_obj);
            let e9_call = e9.get("call").and_then(Json::as_u64).unwrap_or(0);
            let tc = if e9_call > 0 {
                call(
                    ed_after.owner,
                    "trace_call",
                    Json::obj([("call", Json::Num(e9_call as f64))]),
                )?
            } else {
                empty_obj()
            };
            let tool = text(&tc, "call.tool");
            let kind = text(&e9, "kind");
            let has_via = e9.get("via").is_some_and(|v| !v.is_null() && v.as_str() != Some(""));
            t.check(
                gone && text(&e9, "by") == Some("window:owner")
                    && matches!(kind, Some("batch") | Some("delete"))
                    && !has_via
                    && tool != Some("editor_input"),
                format!(
                    "the human's Delete during an agent's wait frames is the human's alone: no via, not the agent's call ({}; call tool {tool:?})",
                    short_str(&e9.to_string(), 200)
                ),
            );
            owner_back.close();
        } else {
            owner.close();
        }
    } else {
        owner.close();
    }
    builder.close();
    claimer.close();
    Ok((shots, Json::obj(report_pairs)))
}

pub fn editor_check(cx: &mut Cx) -> Result<String, String> {
    if !cfg!(windows) {
        return Ok("skip: the editor check drives the real window (Windows only for now)".to_owned());
    }
    let exe = exe_path("sepulcra", true);
    if !exe.is_file() {
        return Err(format!(
            "{} not found: cargo build -p sepulcra-app --release",
            exe.display()
        ));
    }
    let out = cx.out.clone();
    if out.exists() {
        let _ = remove_tree(&out);
    }
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let perf_s = perf_toml().to_string_lossy().into_owned();
    let caps_s = out.join("captures").to_string_lossy().into_owned();
    let worlds_s = out.join("worlds").to_string_lossy().into_owned();
    let saves_s = out.join("saves").to_string_lossy().into_owned();
    let port = cx.port;
    let mut t = Tally::new(cx);

    let mut eng = ProcEngine::start(
        &exe,
        port,
        &out.join("engine.log"),
        &[
            "--adapter",
            "integrated",
            "--size",
            "1280x800",
            "--perf",
            &perf_s,
            "--captures",
            &caps_s,
            "--worlds",
            &worlds_s,
            "--saves",
            &saves_s,
            "--owner",
            "owner-proxy",
            "--",
            "--seed",
            "7",
            "--mute",
            "--intro",
            "off",
            "--title",
            "off",
        ],
        &out,
    )?;
    let (shots, report_json) = run_main_window(&mut t, &eng, &out, 300)?;
    let (_, log) = eng.stop()?;
    let errors = ProcEngine::validation_errors(&log);
    t.check(
        errors == Some(0),
        format!("validation errors at shutdown: {errors:?}"),
    );
    let big = big_world_check(&mut t, &out, port + 1, 100_000)?;
    let mut summary_pairs: Vec<(String, Json)> = match report_json {
        Json::Obj(p) => p,
        _ => Vec::new(),
    };
    summary_pairs.push((
        "shots".to_owned(),
        Json::arr(shots.into_iter().map(Json::from)),
    ));
    summary_pairs.push((
        "validation_errors".to_owned(),
        errors.map(|n| Json::Num(n as f64)).unwrap_or(Json::Null),
    ));
    summary_pairs.push(("big".to_owned(), big));
    summary_pairs.push((
        "fails".to_owned(),
        Json::arr(t.fails.iter().map(|s| Json::from(s.as_str()))),
    ));
    let summary = Json::Obj(summary_pairs);
    let _ = std::fs::write(out.join("summary.json"), summary.to_pretty());
    t.finish(format!(
        "editor check finished; screenshots and summary in {}",
        out.display()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_shot(w: u32, h: u32, fill_rgb: [u8; 3]) -> Shot {
        let mut bgra = Vec::with_capacity((w * h * 4) as usize);
        for _ in 0..(w * h) {
            bgra.extend_from_slice(&[fill_rgb[2], fill_rgb[1], fill_rgb[0], 255]);
        }
        Shot {
            width: w,
            height: h,
            bgra,
        }
    }

    #[test]
    fn orange_matches_crate_a_and_rejects_gizmo_colours() {
        assert!(orange([0xC8, 0x78, 0x3C]));
        assert!(orange([0x82, 0x4C, 0x2D]));
        assert!(orange([0x63, 0x37, 0x22]));
        assert!(!orange([0x3C, 0x78, 0xC8])); // crate_b blue
        assert!(!orange([0xFF, 0x00, 0x00])); // red X axis
        assert!(!orange([0x00, 0xFF, 0xFF])); // cyan
        assert!(!orange([0xFF, 0xEE, 0x00])); // yellow
        assert!(!orange([40, 24, 12])); // too dark
    }

    #[test]
    fn patch_colour_and_orange_pixels_handle_edges() {
        let mut shot = make_shot(10, 10, [0xC8, 0x78, 0x3C]);
        // Set corner (0,0) to blue.
        shot.bgra[0] = 0xC8;
        shot.bgra[1] = 0x78;
        shot.bgra[2] = 0x3C;
        assert_eq!(orange_pixels(&shot, [5.0, 5.0], 2), 25);
        assert_eq!(orange_pixels(&shot, [0.0, 0.0], 1), 3);
        let mean = patch_colour(&shot, [5.0, 5.0], 1);
        assert_eq!(mean, [0xC8, 0x78, 0x3C]);
        assert!(!shot_not_blank(&make_shot(20, 20, [10, 20, 30])));
        let mut varied = make_shot(300, 1, [10, 20, 30]);
        varied.bgra[97 * 4] = 90;
        varied.bgra[194 * 4] = 180;
        assert!(shot_not_blank(&varied));
    }

    #[test]
    fn frame_metric_filter_and_snap_math() {
        assert!(is_frame_metric("gpu_ms"));
        assert!(is_frame_metric("frame_pacing_p95_ms"));
        assert!(is_frame_metric("zone.frame/draw_list"));
        assert!(!is_frame_metric("cpu_frame_p95_ms"));
        assert!(!is_frame_metric("allocations_per_frame_p95"));
        assert!(snap_diff(1.25, 0.25) < 1e-9);
        assert!(snap_diff(45.0, 15.0) < 1e-9);
        assert!(snap_diff(1.3, 0.1) < 1e-9);
        assert!(snap_diff(1.37, 0.25) > 0.4);
    }

    #[test]
    fn cpu_metrics_and_p95_match_python_formula() {
        let mut xs = vec![10.0, 2.0, 5.0, 8.0, 1.0];
        assert_eq!(p95(&mut xs), Some(8.0));
        assert_eq!(p95(&mut []), None);
        let doc = Json::parse(
            r#"{
                "frames": [
                    {"zones": {"main": [["frame", 0, 6.0], ["frame/present", 0, 2.0]]}, "memory": {"allocations": 12}},
                    {"zones": {"main": [["frame", 0, 9.5], ["frame/present", 0, 1.5]]}, "memory": {"allocations": 20}},
                    {"zones": {"main": [["frame", 0, 4.0]]}, "memory": {"allocations": 5}}
                ]
            }"#,
        )
        .unwrap();
        let m = parse_cpu_metrics(&doc);
        assert_eq!(m.cpu_frame_max_ms, Some(8.0));
        assert_eq!(m.cpu_frame_p95_ms, Some(4.0));
        assert_eq!(m.allocations_p95, Some(12.0));
    }

    #[test]
    fn rect_centre_and_json_helpers_work() {
        assert_eq!(rect_centre([10.0, 20.0, 100.0, 40.0]), [60.0, 40.0]);
        let j = Json::parse("[1, 2, 3, 4]").unwrap();
        assert_eq!(json_rect(Some(&j)), Some([1.0, 2.0, 3.0, 4.0]));
        assert_eq!(json_pt2(Some(&j)), Some([1.0, 2.0]));
        assert_eq!(json_pt3(Some(&j)), Some([1.0, 2.0, 3.0]));
    }
}
