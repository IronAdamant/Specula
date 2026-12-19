//! `map1_check`: Map 1's 33 props in a fresh Sepulcra (M5, ported from
//! `scripts/map1_check.py`).
//!
//! Launches a fresh release `sepulcra` windowed on the integrated GPU with `--rules lex`:
//! 1. Verifies `games/sepulcra/data/slab_01.json` (33 props on `#` fragments only, blocked share
//!    `<= 1/6`, every cliff lane rim keeps `>= 3` free cells within reach, and no layout or Lex
//!    target policy builds on a blocked cell). Compares against M4's approved world when present.
//! 2. Confirms all 33 props stand at their data places with matching `blocks_build`, and all 33
//!    have `visible_px > 0` in the frame record (two overviews + close-ups for any unmeasured).
//! 3. Runs `style_check` (with variants and exact), checks allowed categories, submits a review
//!    referencing the engine's records, and verifies `review_list` marks every prop checked and
//!    the overview recorded.
//! 4. Confirms placing a stone on `statue_angel` (`top:8,2`) is refused (`prop_blocks`, Lex agrees,
//!    message ends with `"a grave angel stands here"`), and placing on `bone_pile` (`top:2,15`)
//!    succeeds while hiding the bones until sold.
//! 5. Plays a full game with `layouts/centre.json`, captures and measures `busy_wave` and
//!    `boss_wave` (600 frames each against `perf.example.toml`'s frame-level budgets), records and
//!    replays `recordings/map1.json` with Lex parity, checks all 33 props are still drawn at the
//!    end, writes `summary.json`, and checks zero validation errors at shutdown.
//!
//! Note: per AGENTS.md rule 16 (no new PowerShell), `GpuUsers` PowerShell GPU-counter sampling
//! from `scripts/m3_exit.py` is omitted and recorded as `{}` in `summary.json`; process counts
//! use `tasklist` directly on Windows and return empty/0 elsewhere.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use specula_core::Json;

use super::mcp::{exe_path, remove_tree, Mcp, ProcEngine, Tally};
use super::{at, text, Cx};
use crate::run::root;

const PROPS_ROOT: &str = "/props/graveyard";
const DEFAULT_SEED: u64 = 7;
const DEFAULT_FRAMES: u64 = 600;
const M3_GPU_P95: &[(&str, f64)] = &[("busy_wave", 5.6), ("boss_wave", 5.9)];
const M4_GPU_P95: &[(&str, f64)] = &[("busy_wave", 7.1), ("boss_wave", 8.4)];
const ALLOWED_CATEGORIES: &[&str] = &["prop", "graveyard", "building", "ruin", "set", "terrain"];
const FRAME_METRICS: &[&str] = &[
    "gpu_ms",
    "frame_pacing_p95_ms",
    "draw_calls",
    "triangles",
    "gpu_memory_mb",
    "pipelines_after_warm",
    "zone.frame/draw_list",
];
#[cfg(windows)]
const DESKTOP_APPS: &[&str] = &[
    "discord", "brave", "chrome", "msedge", "firefox", "obsidian", "steam", "steamwebhelper",
    "spotify", "ms-teams", "teams", "slack", "zoom", "obs64", "vlc",
];

#[derive(Clone, Debug)]
struct PropSpec {
    name: String,
    recipe: String,
    at: [f64; 2],
    yaw: f64,
    blocks_build: bool,
    cells: Vec<(i32, i32)>,
}

struct LayoutRun<'a> {
    mcp: &'a mut Mcp,
    entries: Vec<Json>,
    next: usize,
    applied: usize,
    skipped: Vec<(usize, String)>,
    captures: Vec<Json>,
}

fn empty_obj() -> Json {
    Json::obj([] as [(&str, Json); 0])
}

fn vec3(v: [f64; 3]) -> Json {
    Json::arr(v.into_iter().map(Json::Num))
}

fn num_f64(j: &Json, path: &str) -> Option<f64> {
    at(j, path).and_then(Json::as_f64)
}

fn num_u64(j: &Json, path: &str) -> Option<u64> {
    at(j, path).and_then(Json::as_u64)
}

fn is_frame_metric(metric: &str) -> bool {
    FRAME_METRICS.contains(&metric)
}

fn baseline_p95(table: &[(&str, f64)], label: &str) -> Option<f64> {
    table.iter().find(|(k, _)| *k == label).map(|(_, v)| *v)
}

fn parse_cell_ref(r: &str) -> Option<(i32, i32)> {
    let coords = r.split(':').nth(1)?;
    let (c, row) = coords.split_once(',')?;
    Some((c.trim().parse().ok()?, row.trim().parse().ok()?))
}

fn game_eye(yaw_deg: f64, pitch_deg: f64, dist: f64, target: [f64; 3]) -> [f64; 3] {
    let y = yaw_deg.to_radians();
    let p = pitch_deg.to_radians();
    [
        target[0] + dist * y.sin() * p.cos(),
        target[1] + dist * p.sin(),
        target[2] + dist * y.cos() * p.cos(),
    ]
}

fn to_play_command_args(entry: &Json) -> Result<Json, String> {
    if let Some(stone) = text(entry, "place") {
        let cell = text(entry, "at").ok_or_else(|| format!("place missing at: {entry}"))?;
        return Ok(Json::obj([
            ("action", Json::from("place")),
            ("stone", Json::from(stone)),
            ("cell", Json::from(cell)),
        ]));
    }
    if entry.get("call_wave").is_some() {
        return Ok(Json::obj([("action", Json::from("call_wave"))]));
    }
    for action in ["upgrade", "sell", "wall", "unwall"] {
        if let Some(cell) = text(entry, action) {
            return Ok(Json::obj([
                ("action", Json::from(action)),
                ("cell", Json::from(cell)),
            ]));
        }
    }
    Err(format!("unknown layout entry: {entry}"))
}

impl<'a> LayoutRun<'a> {
    fn new(mcp: &'a mut Mcp, layout_path: &Path) -> Result<Self, String> {
        let raw = std::fs::read_to_string(layout_path)
            .map_err(|e| format!("{}: {e}", layout_path.display()))?;
        let doc = Json::parse(&raw).map_err(|e| format!("{}: {e}", layout_path.display()))?;
        let entries = doc
            .get("commands")
            .and_then(Json::as_array)
            .map(<[Json]>::to_vec)
            .ok_or_else(|| format!("layout missing commands: {}", layout_path.display()))?;
        Ok(Self {
            mcp,
            entries,
            next: 0,
            applied: 0,
            skipped: Vec::new(),
            captures: Vec::new(),
        })
    }

    fn state(&mut self) -> Result<Json, String> {
        self.mcp.json("play_state", empty_obj())
    }

    fn drive(&mut self) -> Result<(), String> {
        let mut st = self.state()?;
        while self.next < self.entries.len() {
            let e = &self.entries[self.next];
            if let Some(w) = e.get("wave").and_then(Json::as_u64) {
                if st.get("wave").and_then(Json::as_u64).unwrap_or(0) < w {
                    return Ok(());
                }
            }
            if let Some(t) = e.get("tick").and_then(Json::as_u64) {
                if st.get("tick").and_then(Json::as_u64).unwrap_or(0) < t {
                    return Ok(());
                }
            }
            let args = to_play_command_args(e)?;
            let (is_err, body) = self.mcp.call_json("play_command", args)?;
            if is_err {
                let code = text(&body, "code").unwrap_or("unknown").to_owned();
                if code == "not_enough_dust" {
                    return Ok(());
                }
                self.skipped.push((self.next, code));
            } else {
                self.applied += 1;
            }
            self.next += 1;
            st = self.state()?;
        }
        Ok(())
    }

    fn step(&mut self, ticks: u64) -> Result<(), String> {
        let mut left = ticks;
        while left > 0 {
            let n = left.min(500);
            self.mcp.json(
                "time_control",
                Json::obj([("action", Json::from("step")), ("ticks", Json::Num(n as f64))]),
            )?;
            left -= n;
        }
        Ok(())
    }

    fn capture(&mut self, label: &str, eye: [f64; 3], target: [f64; 3]) -> Result<(), String> {
        let pkt = self.mcp.frame(Json::obj([
            ("width", Json::Num(1280.0)),
            ("height", Json::Num(720.0)),
            ("eye", vec3(eye)),
            ("target", vec3(target)),
            ("fov_y_deg", Json::Num(45.0)),
            ("max_subjects", Json::Num(12.0)),
        ]))?;
        let st = self.state()?;
        self.captures.push(Json::obj([
            ("label", Json::from(label)),
            ("png", Json::from(text(&pkt, "image.path").unwrap_or(""))),
            ("packet", Json::from(text(&pkt, "image.packet_path").unwrap_or(""))),
            ("tick", st.get("tick").cloned().unwrap_or(Json::Null)),
            ("wave", st.get("wave").cloned().unwrap_or(Json::Null)),
            ("enemies", st.get("enemies").cloned().unwrap_or(Json::Null)),
            ("dust", st.get("dust").cloned().unwrap_or(Json::Null)),
            ("tombstones", st.get("tombstones").cloned().unwrap_or(Json::Null)),
            ("subjects_on_screen", pkt.get("subjects_on_screen").cloned().unwrap_or(Json::Null)),
            ("warnings", pkt.get("warnings").cloned().unwrap_or(Json::Null)),
        ]));
        Ok(())
    }
}

fn free_cells_by_cliff_lanes(
    slab: &Json,
    top: &[&str],
    blocked: &BTreeSet<(i32, i32)>,
) -> BTreeMap<String, usize> {
    let mut rim = BTreeMap::new();
    let Some(cliffs) = slab.get("cliffs").and_then(Json::as_object) else {
        return rim;
    };
    for (face, val) in cliffs {
        let Some(first_row) = val
            .as_array()
            .and_then(|a| a.first())
            .and_then(Json::as_str)
        else {
            continue;
        };
        for (col, ch) in first_row.bytes().enumerate() {
            if ch != b'|' {
                continue;
            }
            let c_i = col as i32;
            let mut near = Vec::new();
            match face.as_str() {
                "north" => {
                    for c in (c_i - 2)..=(c_i + 2) {
                        for r in [0, 1] {
                            near.push((c, r));
                        }
                    }
                }
                "east" => {
                    for c in [18, 19] {
                        for r in (c_i - 2)..=(c_i + 2) {
                            near.push((c, r));
                        }
                    }
                }
                _ => {
                    for c in [0, 1] {
                        for r in (c_i - 2)..=(c_i + 2) {
                            near.push((c, r));
                        }
                    }
                }
            }
            let free = near
                .into_iter()
                .filter(|&(c, r)| {
                    (0..20).contains(&c)
                        && (0..20).contains(&r)
                        && top
                            .get(r as usize)
                            .and_then(|row| row.as_bytes().get(c as usize))
                            == Some(&b'#')
                        && !blocked.contains(&(c, r))
                })
                .count();
            rim.insert(format!("{face}:{col}"), free);
        }
    }
    rim
}

fn data_checks(slab: &Json, repo: &Path, tally: &mut Tally<'_>, report: &mut Json) -> Result<Vec<PropSpec>, String> {
    tally.cx.say("the map data:");
    let top: Vec<&str> = slab
        .get("top")
        .and_then(Json::as_array)
        .map(|a| a.iter().filter_map(Json::as_str).collect())
        .unwrap_or_default();
    let props_json = slab
        .get("props")
        .and_then(Json::as_array)
        .ok_or_else(|| "slab_01.json missing props array".to_owned())?;
    let mut props = Vec::with_capacity(props_json.len());
    for p in props_json {
        let name = text(p, "name").ok_or("prop missing name")?.to_owned();
        let recipe = text(p, "recipe").unwrap_or(&name).to_owned();
        let ax = num_f64(p, "at.0").ok_or("prop missing at.0")?;
        let az = num_f64(p, "at.1").ok_or("prop missing at.1")?;
        let yaw = num_f64(p, "yaw").unwrap_or(0.0);
        let blocks_build = p.get("blocks_build").and_then(Json::as_bool).unwrap_or(false);
        let cells = p
            .get("cells")
            .and_then(Json::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Json::as_str)
                    .filter_map(parse_cell_ref)
                    .collect()
            })
            .unwrap_or_default();
        props.push(PropSpec {
            name,
            recipe,
            at: [ax, az],
            yaw,
            blocks_build,
            cells,
        });
    }
    tally.check(
        props.len() == 33,
        format!("33 props in the map data ({})", props.len()),
    );
    let mut on_lanes = Vec::new();
    let mut blocked = BTreeSet::new();
    for p in &props {
        for &(c, r) in &p.cells {
            if top
                .get(r as usize)
                .and_then(|row| row.as_bytes().get(c as usize))
                != Some(&b'#')
            {
                on_lanes.push((p.name.clone(), (c, r)));
            }
            if p.blocks_build {
                blocked.insert((c, r));
            }
        }
    }
    tally.check(
        on_lanes.is_empty(),
        format!(
            "every prop stands on top-face fragments only, so no wave path changes ({})",
            if on_lanes.is_empty() {
                "none on a lane".to_owned()
            } else {
                format!("{:?}", &on_lanes[..on_lanes.len().min(3)])
            }
        ),
    );
    let buildable = top
        .iter()
        .map(|row| row.bytes().filter(|&b| b == b'#').count())
        .sum::<usize>();
    let ledges = slab
        .get("cliffs")
        .and_then(Json::as_object)
        .map(|obj| {
            obj.iter()
                .filter_map(|(_, v)| v.as_array())
                .flatten()
                .filter_map(Json::as_str)
                .map(|row| row.bytes().filter(|&b| b == b'#').count())
                .sum::<usize>()
        })
        .unwrap_or(0);
    report.set(
        "board",
        Json::obj([
            ("top_fragments", Json::Num(buildable as f64)),
            ("cliff_ledges", Json::Num(ledges as f64)),
            ("blocked_by_props", Json::Num(blocked.len() as f64)),
            ("buildable_after", Json::Num((buildable + ledges - blocked.len()) as f64)),
        ]),
    );
    tally.check(
        blocked.len() <= buildable / 6,
        format!(
            "big props block {} of {buildable} top-face fragments (at most a sixth)",
            blocked.len()
        ),
    );
    let rim = free_cells_by_cliff_lanes(slab, &top, &blocked);
    report.set(
        "free_cells_by_cliff_lanes",
        Json::obj(rim.iter().map(|(k, &v)| (k.as_str(), Json::Num(v as f64)))),
    );
    tally.check(
        rim.values().all(|&n| n >= 3),
        format!("every cliff lane keeps 3+ free cells within reach of its rim ({rim:?})"),
    );

    let mut used = BTreeSet::new();
    let layouts_dir = repo.join("games").join("sepulcra").join("data").join("layouts");
    if let Ok(rd) = std::fs::read_dir(&layouts_dir) {
        for entry in rd.flatten() {
            let p = entry.path();
            if p.extension().and_then(|s| s.to_str()) != Some("json") {
                continue;
            }
            if let Ok(raw) = std::fs::read_to_string(&p) {
                if let Ok(doc) = Json::parse(&raw) {
                    if let Some(cmds) = doc.get("commands").and_then(Json::as_array) {
                        for e in cmds {
                            if e.get("place").is_some() {
                                if let Some(s) = text(e, "at") {
                                    used.insert(s.to_owned());
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    let lex_dir = repo.join("games").join("sepulcra").join("lex");
    if let Ok(rd) = std::fs::read_dir(&lex_dir) {
        for entry in rd.flatten() {
            let p = entry.path();
            let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
            if !name.ends_with(".targets.json") {
                continue;
            }
            if let Ok(raw) = std::fs::read_to_string(&p) {
                if let Ok(doc) = Json::parse(&raw) {
                    let policies: Vec<&Json> = match doc.get("policies").and_then(Json::as_array) {
                        Some(arr) => arr.iter().collect(),
                        None => doc.get("policy").into_iter().collect(),
                    };
                    for pol in policies {
                        if let Some(steps) = pol.get("steps").and_then(Json::as_array) {
                            for s in steps {
                                if let Some(site) = at(s, "args.site").and_then(Json::as_str) {
                                    used.insert(site.to_owned());
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    let hit: Vec<String> = used
        .into_iter()
        .filter(|u| parse_cell_ref(u).is_some_and(|c| blocked.contains(&c)))
        .collect();
    tally.check(
        hit.is_empty(),
        format!(
            "no build order (layouts, the balance lab's play styles) builds on a big prop ({})",
            if hit.is_empty() {
                "none".to_owned()
            } else {
                format!("{hit:?}")
            }
        ),
    );
    report.set(
        "blocks_build",
        Json::obj(props.iter().map(|p| (p.name.as_str(), Json::Bool(p.blocks_build)))),
    );
    Ok(props)
}

fn find_approved_places(repo: &Path) -> Option<BTreeMap<String, (f64, f64, f64)>> {
    let mut candidates = vec![repo.join("target").join("m4-exit-approved")];
    for anc in repo.ancestors().skip(1).take(3) {
        candidates.push(anc.join("target").join("m4-exit-approved"));
    }
    let dir = candidates
        .into_iter()
        .map(|p| p.join("worlds").join("m4_exit"))
        .find(|p| p.is_dir())?;
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
            name.starts_with("props.") && name.ends_with(".json")
        })
        .collect();
    files.sort();
    let f = files.into_iter().next()?;
    let doc = Json::parse(&std::fs::read_to_string(f).ok()?).ok()?;
    let mut out = BTreeMap::new();
    let prefix = format!("{PROPS_ROOT}/");
    for e in doc.get("entities").and_then(Json::as_array)? {
        if let Some(p) = text(e, "path") {
            if let Some(name) = p.strip_prefix(&prefix) {
                let x = num_f64(e, "position.0").unwrap_or(0.0);
                let z = num_f64(e, "position.2").unwrap_or(0.0);
                let yaw = num_f64(e, "rotation_deg.1").unwrap_or(0.0);
                out.insert(name.to_owned(), (x, z, yaw));
            }
        }
    }
    Some(out)
}

fn find_subject(packet_path: &Path, target_path: &str) -> Option<Json> {
    let doc = Json::parse(&std::fs::read_to_string(packet_path).ok()?).ok()?;
    doc.get("subjects")
        .and_then(Json::as_array)?
        .iter()
        .find(|s| text(s, "path") == Some(target_path))
        .cloned()
}

fn copy_capture(pkt: &Json, out: &Path, stem: &str) -> Result<(PathBuf, PathBuf), String> {
    let src_png = text(pkt, "image.path").ok_or_else(|| format!("{stem}: missing image.path"))?;
    let src_pkt =
        text(pkt, "image.packet_path").ok_or_else(|| format!("{stem}: missing image.packet_path"))?;
    let dst_png = out.join(format!("{stem}.png"));
    let dst_pkt = out.join(format!("{stem}.json"));
    std::fs::copy(src_png, &dst_png).map_err(|e| format!("{src_png} -> {}: {e}", dst_png.display()))?;
    std::fs::copy(src_pkt, &dst_pkt).map_err(|e| format!("{src_pkt} -> {}: {e}", dst_pkt.display()))?;
    Ok((dst_png, dst_pkt))
}

fn props_drawn(
    mcp: &mut Mcp,
    out: &Path,
    label: &str,
    props: &[PropSpec],
) -> Result<(BTreeMap<String, u64>, Vec<Json>), String> {
    let mut seen: BTreeMap<String, u64> = BTreeMap::new();
    let mut frames = Vec::new();
    let prefix = format!("{PROPS_ROOT}/");
    for yaw in [35.0_f64, 215.0] {
        let f = mcp.frame(Json::obj([
            ("eye", vec3(game_eye(yaw, 42.0, 56.0, [0.0, 0.0, 0.0]))),
            ("target", vec3([0.0, 0.0, 0.0])),
            ("fov_y_deg", Json::Num(45.0)),
            ("width", Json::Num(1280.0)),
            ("height", Json::Num(720.0)),
            ("max_subjects", Json::Num(64.0)),
            ("response_format", Json::from("detailed")),
        ]))?;
        let name = format!("{label}_overview_yaw{}", yaw as i32);
        let (_, dst_pkt) = copy_capture(&f, out, &name)?;
        frames.push(Json::obj([
            ("name", Json::from(name)),
            ("recorded", at(&f, "image.recorded").cloned().unwrap_or(Json::Null)),
        ]));
        let pkt_doc = Json::parse(&std::fs::read_to_string(&dst_pkt).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        if let Some(subs) = pkt_doc.get("subjects").and_then(Json::as_array) {
            for s in subs {
                if let Some(short_name) = text(s, "path").and_then(|p| p.strip_prefix(&prefix)) {
                    let px = s.get("visible_px").and_then(Json::as_u64).unwrap_or(0);
                    let entry = seen.entry(short_name.to_owned()).or_insert(0);
                    *entry = (*entry).max(px);
                }
            }
        }
    }
    for p in props {
        if seen.get(&p.name).copied().unwrap_or(0) > 0 {
            continue;
        }
        let g = mcp.frame(Json::obj([
            ("eye", vec3([p.at[0] + 1.5, 7.0, p.at[1] + 8.0])),
            ("target", vec3([p.at[0], 0.8, p.at[1]])),
            ("fov_y_deg", Json::Num(50.0)),
            ("width", Json::Num(640.0)),
            ("height", Json::Num(360.0)),
            ("max_subjects", Json::Num(24.0)),
            ("response_format", Json::from("detailed")),
        ]))?;
        let (_, dst_pkt) = copy_capture(&g, out, &format!("{label}_close_{}", p.name))?;
        let full = format!("{PROPS_ROOT}/{}", p.name);
        if let Some(s) = find_subject(&dst_pkt, &full) {
            seen.insert(
                p.name.clone(),
                s.get("visible_px").and_then(Json::as_u64).unwrap_or(0),
            );
        }
    }
    Ok((seen, frames))
}

#[cfg(windows)]
fn count_image(image: &str, exclude_pid: Option<u32>) -> usize {
    let filter = format!("IMAGENAME eq {image}");
    let Ok(out) = std::process::Command::new("tasklist")
        .args(["/FI", &filter, "/FO", "CSV", "/NH"])
        .output()
    else {
        return 0;
    };
    let needle = exclude_pid.map(|p| format!("\"{p}\""));
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter(|l| l.starts_with('"') && needle.as_deref().is_none_or(|n| !l.contains(n)))
        .count()
}

#[cfg(windows)]
fn other_engines(own_pid: u32) -> usize {
    count_image("specula.exe", Some(own_pid)) + count_image("sepulcra.exe", Some(own_pid))
}

#[cfg(not(windows))]
fn other_engines(_own_pid: u32) -> usize {
    0
}

#[cfg(windows)]
fn compilers_running() -> usize {
    count_image("cargo.exe", None) + count_image("rustc.exe", None)
}

#[cfg(not(windows))]
fn compilers_running() -> usize {
    0
}

#[cfg(windows)]
fn desktop_apps() -> Json {
    let Ok(out) = std::process::Command::new("tasklist")
        .args(["/FO", "CSV", "/NH"])
        .output()
    else {
        return empty_obj();
    };
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        let img = line
            .split(',')
            .next()
            .unwrap_or("")
            .trim_matches('"')
            .to_ascii_lowercase();
        if let Some(stem) = img.strip_suffix(".exe") {
            if DESKTOP_APPS.contains(&stem) {
                *counts.entry(stem.to_owned()).or_insert(0) += 1;
            }
        }
    }
    Json::obj(counts.into_iter().map(|(k, v)| (k, Json::Num(v as f64))))
}

#[cfg(not(windows))]
fn desktop_apps() -> Json {
    empty_obj()
}

fn measure_wave(
    mcp: &mut Mcp,
    engine_pid: u32,
    label: &str,
    frames: u64,
    st: &Json,
    say: &mut Cx,
) -> Result<(bool, Json), String> {
    mcp.json("time_control", Json::obj([("action", Json::from("resume"))]))?;
    std::thread::sleep(Duration::from_secs(1));
    let cap = mcp.json(
        "perf_capture",
        Json::obj([
            ("frames", Json::Num(frames as f64)),
            ("trace", Json::Bool(false)),
            ("label", Json::from(format!("m3exit_{label}"))),
        ]),
    )?;
    mcp.json("time_control", Json::obj([("action", Json::from("pause"))]))?;
    let errors = cap
        .get("budget_errors")
        .and_then(Json::as_array)
        .unwrap_or(&[]);
    let mut required = Vec::new();
    let mut notes = Vec::new();
    for e in errors {
        if is_frame_metric(text(e, "metric").unwrap_or("")) {
            required.push(e.clone());
        } else {
            notes.push(e.clone());
        }
    }
    let got_frames = cap.get("frames").and_then(Json::as_u64).unwrap_or(0);
    let passed = got_frames >= frames / 2 && required.is_empty();
    let other = other_engines(engine_pid);
    let comps = compilers_running();
    let apps = desktop_apps();
    say.say(format!(
        "  {label} (wave {}, {} enemies): {got_frames} frames, frame p95 {:?} ms, GPU mean {:?} p95 {:?} ms, scene mean {:?} p95 {:?} ms; other engines {other}, compilers {comps}",
        num_u64(st, "wave").unwrap_or(0),
        num_u64(st, "enemies").unwrap_or(0),
        num_f64(&cap, "frame_ms.p95"),
        num_f64(&cap, "gpu_ms.mean"),
        num_f64(&cap, "gpu_ms.p95"),
        num_f64(&cap, "gpu_passes_ms.scene.mean"),
        num_f64(&cap, "gpu_passes_ms.scene.p95"),
    ));
    let result = Json::obj([
        ("label", Json::from(label)),
        ("wave", st.get("wave").cloned().unwrap_or(Json::Null)),
        ("enemies", st.get("enemies").cloned().unwrap_or(Json::Null)),
        ("frames", cap.get("frames").cloned().unwrap_or(Json::Null)),
        ("adapter_kind", cap.get("adapter").cloned().unwrap_or(Json::Null)),
        ("frame_ms", cap.get("frame_ms").cloned().unwrap_or(Json::Null)),
        ("gpu_ms", cap.get("gpu_ms").cloned().unwrap_or(Json::Null)),
        ("gpu_passes_ms", cap.get("gpu_passes_ms").cloned().unwrap_or(Json::Null)),
        ("draw_calls", cap.get("draw_calls").cloned().unwrap_or(Json::Null)),
        ("triangles", cap.get("triangles").cloned().unwrap_or(Json::Null)),
        ("budgets_checked_on", cap.get("budgets_checked_on").cloned().unwrap_or(Json::Null)),
        ("budget_misses", Json::arr(required)),
        ("notes", Json::arr(notes)),
        ("other_engines_running", Json::Num(other as f64)),
        ("compilers_running", Json::Num(comps as f64)),
        ("desktop_apps", apps),
        ("gpu_3d_percent_mean_max", empty_obj()),
        ("passed", Json::Bool(passed)),
    ]);
    Ok((passed, result))
}

fn wait_agent_hello(mcp: &mut Mcp) -> Result<(), String> {
    for _ in 0..120 {
        let (is_err, _) = mcp.call_json(
            "agent_hello",
            Json::obj([
                ("name", Json::from("mapper")),
                ("role", Json::from("builder")),
            ]),
        )?;
        if !is_err {
            return Ok(());
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    Err("agent_hello stayed in error for 120 tries while loading models".to_owned())
}

pub fn map1_check(cx: &mut Cx) -> Result<String, String> {
    let exe = exe_path("sepulcra", true);
    if !exe.is_file() {
        return Err(format!(
            "{} not found: cargo build -p sepulcra-app --release",
            exe.display()
        ));
    }
    let repo = root();
    let out = cx.out.clone();
    if out.exists() {
        remove_tree(&out)?;
    }
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let mut report = Json::obj([
        ("adapter", Json::from("integrated")),
        ("seed", Json::Num(DEFAULT_SEED as f64)),
    ]);
    let slab_path = repo.join("games").join("sepulcra").join("data").join("slab_01.json");
    let slab = Json::parse(&std::fs::read_to_string(&slab_path).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    let mut tally = Tally::new(cx);
    let props = data_checks(&slab, &repo, &mut tally, &mut report)?;
    let want: BTreeMap<String, &PropSpec> = props.iter().map(|p| (p.name.clone(), p)).collect();

    if let Some(approved) = find_approved_places(&repo) {
        let moved: Vec<String> = approved
            .iter()
            .filter_map(|(n, &(x, z, _))| {
                let p = want.get(n)?;
                ((p.at[0] - x).abs() > 1e-3 || (p.at[1] - z).abs() > 1e-3).then(|| n.clone())
            })
            .collect();
        report.set(
            "moved_from_approved",
            Json::arr(moved.iter().map(|s| Json::from(s.as_str()))),
        );
        let same_keys = approved.len() == want.len() && approved.keys().all(|k| want.contains_key(k));
        tally.check(
            same_keys && moved == ["fence_iron_corner"],
            format!("the map data holds the 33 approved props, 32 at their approved places (moved: {moved:?})"),
        );
    } else {
        report.set(
            "moved_from_approved",
            Json::from("the approved world isn't on this machine: not compared"),
        );
    }

    let perf_toml = repo.join("perf.example.toml").to_string_lossy().into_owned();
    let captures = out.join("captures").to_string_lossy().into_owned();
    let worlds = out.join("worlds").to_string_lossy().into_owned();
    let saves = out.join("saves").to_string_lossy().into_owned();
    let trace = out.join("trace").to_string_lossy().into_owned();
    let seed_s = DEFAULT_SEED.to_string();
    let args = [
        "--adapter", "integrated", "--size", "1280x720", "--perf", &perf_toml,
        "--captures", &captures, "--worlds", &worlds, "--saves", &saves, "--trace", &trace,
        "--", "--seed", &seed_s, "--mute", "--rules", "lex", "--title", "off", "--intro", "off",
    ];
    let port = tally.cx.port;
    let mut engine = ProcEngine::start(&exe, port, &out.join("engine.log"), &args, &out)?;
    let engine_pid = engine.pid();
    let mut measured: Vec<(bool, Json)> = Vec::new();
    let mut layout_applied = 0usize;
    let mut layout_skipped: Vec<(usize, String)> = Vec::new();
    let mut replay_info = empty_obj();
    let mut end_info = empty_obj();

    let body_res: Result<(), String> = (|| {
        let mut mcp = engine.mcp("map1-check")?;
        wait_agent_hello(&mut mcp)?;
        let gpu_name = text(&mcp.json("engine_info", empty_obj())?, "gpu.name")
            .unwrap_or("?")
            .to_owned();
        report.set("gpu", Json::from(gpu_name));
        mcp.json("time_control", Json::obj([("action", Json::from("pause"))]))?;

        // Props in fresh game.
        tally.cx.say("the props in a fresh game:");
        let q = mcp.json(
            "world_query",
            Json::obj([
                ("path_prefix", Json::from(PROPS_ROOT)),
                ("fields", Json::arr(["path", "position", "rotation_deg", "props", "visible", "modified_by"].into_iter().map(Json::from))),
                ("limit", Json::Num(100.0)),
            ]),
        )?;
        let prefix = format!("{PROPS_ROOT}/");
        let mut ents = BTreeMap::new();
        for e in q.get("items").and_then(Json::as_array).unwrap_or(&[]) {
            if let Some(short_name) = text(e, "path").and_then(|p| p.strip_prefix(&prefix)) {
                ents.insert(short_name.to_owned(), e);
            }
        }
        let mut bad = Vec::new();
        for (n, p) in &want {
            let Some(e) = ents.get(n) else {
                bad.push(format!("{n}:missing"));
                continue;
            };
            let px = num_f64(e, "position.0").unwrap_or(f64::NAN);
            let py = num_f64(e, "position.1").unwrap_or(f64::NAN);
            let pz = num_f64(e, "position.2").unwrap_or(f64::NAN);
            let yaw = num_f64(e, "rotation_deg.1").unwrap_or(f64::NAN);
            if (px - p.at[0]).abs() > 1e-3 || (pz - p.at[1]).abs() > 1e-3 || !(0.0..=0.8).contains(&py) || (yaw - p.yaw).abs() > 1e-3 {
                bad.push(format!("{n}:pos"));
            }
            if at(e, "props.blocks_build").and_then(Json::as_bool) != Some(p.blocks_build) {
                bad.push(format!("{n}:blocks_build"));
            }
        }
        tally.check(
            ents.len() == 33 && bad.is_empty(),
            format!("all 33 props stand at their data places with their blocks_build ({bad:?})"),
        );
        let (seen_start, frames) = props_drawn(&mut mcp, &out, "start", &props)?;
        report.set("drawn_start", Json::obj(seen_start.iter().map(|(k, &v)| (k.as_str(), Json::Num(v as f64)))));
        let drawn_count = want.keys().filter(|n| seen_start.get(*n).copied().unwrap_or(0) > 0).count();
        tally.check(
            drawn_count == want.len(),
            format!("all 33 props are drawn in the game's view, from the frame record ({drawn_count}/33)"),
        );

        // Style check & review submission.
        tally.cx.say("style_check under the confirmed categories, recorded by the engine:");
        let subjects_json = Json::arr(props.iter().map(|p| Json::from(format!("recipes/{}.json", p.recipe))));
        let style = mcp.json(
            "style_check",
            Json::obj([("subjects", subjects_json.clone()), ("response_format", Json::from("detailed"))]),
        )?;
        let s_passed = style.get("passed").and_then(Json::as_bool) == Some(true);
        let s_failed = style.get("failed").and_then(Json::as_u64).unwrap_or(1);
        let s_count = style.get("subjects").and_then(Json::as_u64).unwrap_or(0);
        tally.check(
            s_passed && s_failed == 0 && s_count >= 33,
            format!("style_check passes on every prop and its variants ({s_failed} failed of {s_count} subjects)"),
        );
        let cats: BTreeSet<String> = style
            .get("results")
            .and_then(Json::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|r| at(r, "facts.category").and_then(Json::as_str).map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        tally.check(
            cats.iter().all(|c| ALLOWED_CATEGORIES.contains(&c.as_str())),
            format!("categories used: {cats:?}"),
        );
        let exact = mcp.json(
            "style_check",
            Json::obj([("subjects", subjects_json), ("variants", Json::Bool(false))]),
        )?;
        let rec_ev = exact.get("recorded").cloned().unwrap_or_else(empty_obj);
        let cap_ev = frames.first().and_then(|f| f.get("recorded")).cloned().unwrap_or_else(empty_obj);
        let (sub_err, sub_body) = mcp.call_json(
            "review_submit",
            Json::obj([
                ("kind", Json::from("asset")),
                ("title", Json::from("Map 1's 33 props (blocks_build as data)")),
                ("paths", Json::arr([Json::from(PROPS_ROOT)])),
                ("results", Json::arr([rec_ev, cap_ev])),
                ("summary", Json::from("The approved M4 props in the shipped map data; style_check and the overview are the engine's records.")),
            ]),
        )?;
        tally.check(
            !sub_err && num_u64(&sub_body, "checks.engine.recorded") == Some(1),
            format!("review_submit references the engine's records ({sub_body})"),
        );
        if !sub_err {
            let full = mcp.json(
                "review_list",
                Json::obj([
                    ("id", sub_body.get("id").cloned().unwrap_or(Json::Null)),
                    ("response_format", Json::from("detailed")),
                ]),
            )?;
            let gap: Vec<&Json> = full
                .get("checks")
                .and_then(Json::as_array)
                .map(|a| a.iter().filter(|c| text(c, "name") == Some("models_engine_checked")).collect())
                .unwrap_or_default();
            let caps_rec = full
                .get("captures")
                .and_then(Json::as_array)
                .map(|a| a.iter().filter(|c| c.get("recorded").is_some_and(|v| !v.is_null() && v.as_bool() != Some(false))).count())
                .unwrap_or(0);
            tally.check(
                gap.len() == 1 && gap[0].get("passed").and_then(Json::as_bool) == Some(true) && caps_rec == 1,
                "the recorded check judged every prop model, and the overview is marked recorded",
            );
        }
        report.set("review", sub_body);

        // Building on props.
        tally.cx.say("building on props:");
        let (ref_err, err_body) = mcp.call_json(
            "play_command",
            Json::obj([
                ("action", Json::from("place")),
                ("stone", Json::from("warding")),
                ("cell", Json::from("top:8,2")),
            ]),
        )?;
        report.set("refused", err_body.clone());
        tally.check(
            ref_err
                && text(&err_body, "code") == Some("prop_blocks")
                && text(&err_body, "prop") == Some("statue_angel")
                && text(&err_body, "lex.code") == Some("prop_blocks"),
            format!("a stone on the grave angel is refused by both rule sets: {:?}", err_body.get("code")),
        );
        tally.check(
            text(&err_body, "message").unwrap_or("").ends_with("a grave angel stands here"),
            format!("the refusal's words: {:?}", err_body.get("message")),
        );

        let bone_at = want.get("bone_pile").ok_or("missing bone_pile")?.at;
        let eye = [bone_at[0] + 3.0, 5.5, bone_at[1] + 6.0];
        let target = [bone_at[0], 0.6, bone_at[1]];
        let before = mcp.frame(Json::obj([
            ("eye", vec3(eye)), ("target", vec3(target)), ("fov_y_deg", Json::Num(45.0)),
            ("width", Json::Num(960.0)), ("height", Json::Num(540.0)), ("max_subjects", Json::Num(24.0)),
            ("response_format", Json::from("detailed")),
        ]))?;
        let (_, before_pkt) = copy_capture(&before, &out, "dressing_before")?;
        let (place_err, place_body) = mcp.call_json(
            "play_command",
            Json::obj([
                ("action", Json::from("place")),
                ("stone", Json::from("warding")),
                ("cell", Json::from("top:2,15")),
            ]),
        )?;
        tally.check(!place_err, format!("a stone on the pile of bones (dressing) is taken ({place_body})"));
        let vis = mcp.json(
            "world_query",
            Json::obj([
                ("path_prefix", Json::from(format!("{PROPS_ROOT}/bone_pile"))),
                ("fields", Json::arr([Json::from("path"), Json::from("visible")])),
                ("limit", Json::Num(2.0)),
            ]),
        )?;
        let after = mcp.frame(Json::obj([
            ("eye", vec3(eye)), ("target", vec3(target)), ("fov_y_deg", Json::Num(45.0)),
            ("width", Json::Num(960.0)), ("height", Json::Num(540.0)), ("max_subjects", Json::Num(24.0)),
            ("response_format", Json::from("detailed")),
        ]))?;
        let (_, after_pkt) = copy_capture(&after, &out, "dressing_hidden")?;
        let bones_before = find_subject(&before_pkt, &format!("{PROPS_ROOT}/bone_pile"));
        let bones_after = find_subject(&after_pkt, &format!("{PROPS_ROOT}/bone_pile"));
        let stone_after = find_subject(&after_pkt, "/units/stones/top:2,15");
        let bb_px = bones_before.as_ref().and_then(|s| s.get("visible_px")).and_then(Json::as_u64).unwrap_or(0);
        let ba_px = bones_after.as_ref().and_then(|s| s.get("visible_px")).and_then(Json::as_u64).unwrap_or(0);
        let sa_px = stone_after.as_ref().and_then(|s| s.get("visible_px")).and_then(Json::as_u64).unwrap_or(0);
        tally.check(bb_px > 0, format!("the bones are drawn before ({bb_px} px)"));
        tally.check(
            at(&vis, "items.0.visible").and_then(Json::as_bool) == Some(false) && ba_px == 0,
            format!("under the stone the bones are hidden, not drawn ({ba_px} px)"),
        );
        tally.check(sa_px > 0, format!("the stone is drawn there ({sa_px} px)"));
        mcp.call_json(
            "play_command",
            Json::obj([("action", Json::from("sell")), ("cell", Json::from("top:2,15"))]),
        )?;
        let vis_back = mcp.json(
            "world_query",
            Json::obj([
                ("path_prefix", Json::from(format!("{PROPS_ROOT}/bone_pile"))),
                ("fields", Json::arr([Json::from("path"), Json::from("visible")])),
                ("limit", Json::Num(2.0)),
            ]),
        )?;
        tally.check(
            at(&vis_back, "items.0.visible").and_then(Json::as_bool) == Some(true),
            "sold: the bones show again",
        );

        // Full game playthrough.
        tally.cx.say("a whole game with the props:");
        mcp.json("play_new", Json::obj([("seed", Json::Num(DEFAULT_SEED as f64))]))?;
        let layout_path = repo.join("games").join("sepulcra").join("data").join("layouts").join("centre.json");
        let mut run = LayoutRun::new(&mut mcp, &layout_path)?;
        run.capture("build_phase", [38.0, 27.0, 52.0], [0.0, -9.0, 1.0])?;
        let (mut busy, mut boss) = (false, false);
        loop {
            let st = run.state()?;
            if text(&st, "outcome") != Some("running") {
                break;
            }
            run.drive()?;
            let st = run.state()?;
            let wave = num_u64(&st, "wave").unwrap_or(0);
            let enemies = num_u64(&st, "enemies").unwrap_or(0);
            if !busy && wave >= 6 && enemies >= 18 {
                measured.push(measure_wave(run.mcp, engine_pid, "busy_wave", DEFAULT_FRAMES, &st, tally.cx)?);
                run.capture("busy_wave", [38.0, 27.0, 52.0], [0.0, -9.0, 1.0])?;
                run.capture("busy_wave_north", game_eye(215.0, 42.0, 56.0, [0.0, 0.0, 0.0]), [0.0, 0.0, -8.0])?;
                busy = true;
                continue;
            }
            if !boss && wave == 10 && enemies >= 1 {
                measured.push(measure_wave(run.mcp, engine_pid, "boss_wave", DEFAULT_FRAMES, &st, tally.cx)?);
                run.capture("boss_wave", [38.0, 27.0, 52.0], [0.0, -9.0, 1.0])?;
                boss = true;
                continue;
            }
            run.step(30)?;
        }
        let st = run.state()?;
        layout_applied = run.applied;
        layout_skipped = run.skipped.clone();
        report.set("captures", Json::arr(run.captures.clone()));
        end_info = Json::obj([
            ("outcome", st.get("outcome").cloned().unwrap_or(Json::Null)),
            ("tick", st.get("tick").cloned().unwrap_or(Json::Null)),
            ("wave", st.get("wave").cloned().unwrap_or(Json::Null)),
            ("tombstones", st.get("tombstones").cloned().unwrap_or(Json::Null)),
            ("state_hash", st.get("state_hash").cloned().unwrap_or(Json::Null)),
        ]);
        let rec = mcp.json(
            "play_record",
            Json::obj([("path", Json::from("recordings/map1.json")), ("overwrite", Json::Bool(true))]),
        )?;
        let rep = mcp.json("play_replay", Json::obj([("path", Json::from("recordings/map1.json"))]))?;
        replay_info = Json::obj([
            ("status", rep.get("status").cloned().unwrap_or(Json::Null)),
            ("lex_parity", at(&st, "rules.parity").cloned().unwrap_or(Json::Null)),
            ("lex_hash_recorded", at(&rec, "lex.end_hash").cloned().unwrap_or(Json::Null)),
            ("lex_hash_replayed", at(&rep, "lex.end_hash").cloned().unwrap_or(Json::Null)),
        ]);
        let (seen_end, _) = props_drawn(&mut mcp, &out, "end", &props)?;
        report.set("drawn_end", Json::obj(seen_end.iter().map(|(k, &v)| (k.as_str(), Json::Num(v as f64)))));
        let end_count = want.keys().filter(|n| seen_end.get(*n).copied().unwrap_or(0) > 0).count();
        tally.check(
            end_count == want.len(),
            format!("all 33 props are still drawn at the game's end ({end_count}/33)"),
        );
        mcp.close();
        Ok(())
    })();

    let (_, log) = engine.stop()?;
    body_res?;
    let val_errors = ProcEngine::validation_errors(&log);
    report.set("end", end_info.clone());
    report.set("replay", replay_info.clone());
    report.set("validation_errors", val_errors.map_or(Json::Null, |n| Json::Num(n as f64)));
    report.set("measured", Json::arr(measured.iter().map(|(_, m)| m.clone())));

    tally.check(
        text(&end_info, "outcome") == Some("won"),
        format!(
            "the game is won with the props ({:?} at wave {:?}, {:?} tombstones)",
            end_info.get("outcome"), end_info.get("wave"), end_info.get("tombstones")
        ),
    );
    tally.check(
        layout_skipped.is_empty(),
        format!("the build order applied in full ({layout_applied} applied, skipped {layout_skipped:?})"),
    );
    let rec_hash = text(&replay_info, "lex_hash_recorded");
    let rep_hash = text(&replay_info, "lex_hash_replayed");
    tally.check(
        text(&replay_info, "status") == Some("verified")
            && text(&replay_info, "lex_parity") == Some("ok")
            && rec_hash.is_some()
            && rec_hash == rep_hash,
        format!("the recording replays verified with the Rust rules and the Lex rules agree ({replay_info})"),
    );
    tally.check(
        val_errors == Some(0),
        format!("validation errors at shutdown: {val_errors:?}"),
    );
    tally.check(
        measured.len() == 2 && measured.iter().all(|(ok, _)| *ok),
        "the busy and boss waves hold the frame budgets",
    );
    for (_, m) in &measured {
        let lbl = text(m, "label").unwrap_or("?");
        tally.cx.say(format!(
            "  {lbl}: GPU p95 {:?} ms (M3 {:?}, M4 {:?}), frame p95 {:?} ms",
            num_f64(m, "gpu_ms.p95"),
            baseline_p95(M3_GPU_P95, lbl),
            baseline_p95(M4_GPU_P95, lbl),
            num_f64(m, "frame_ms.p95"),
        ));
    }
    report.set("fails", Json::arr(tally.fails.iter().map(|s| Json::from(s.as_str()))));
    let sum_path = out.join("summary.json");
    std::fs::write(&sum_path, report.to_pretty())
        .map_err(|e| format!("{}: {e}", sum_path.display()))?;
    tally.finish("map1_check: all checks passed".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cell_refs_and_layout_commands() {
        assert_eq!(parse_cell_ref("top:8,12"), Some((8, 12)));
        assert_eq!(parse_cell_ref("north:4,5"), Some((4, 5)));
        assert_eq!(parse_cell_ref("bad"), None);

        let place = Json::parse(r#"{"wave":2,"place":"warding","at":"top:8,12"}"#).unwrap();
        let args = to_play_command_args(&place).unwrap();
        assert_eq!(text(&args, "action"), Some("place"));
        assert_eq!(text(&args, "stone"), Some("warding"));
        assert_eq!(text(&args, "cell"), Some("top:8,12"));

        let up = Json::parse(r#"{"wave":4,"upgrade":"top:7,7"}"#).unwrap();
        assert_eq!(text(&to_play_command_args(&up).unwrap(), "action"), Some("upgrade"));
        assert_eq!(text(&to_play_command_args(&Json::parse(r#"{"call_wave":true}"#).unwrap()).unwrap(), "action"), Some("call_wave"));
    }

    #[test]
    fn computes_game_eye_and_frame_metric_classification() {
        let eye = game_eye(0.0, 0.0, 10.0, [1.0, 2.0, 3.0]);
        assert!((eye[0] - 1.0).abs() < 1e-9);
        assert!((eye[1] - 2.0).abs() < 1e-9);
        assert!((eye[2] - 13.0).abs() < 1e-9);
        assert!(is_frame_metric("gpu_ms"));
        assert!(is_frame_metric("zone.frame/draw_list"));
        assert!(!is_frame_metric("gpu_pass.shadow"));
    }

    #[test]
    fn counts_free_cells_near_cliff_rims() {
        let top = vec!["####################"; 20];
        let slab = Json::obj([(
            "cliffs",
            Json::obj([
                ("north", Json::arr([Json::from("----|---------------")])),
                ("east", Json::arr([Json::from("-----|--------------")])),
            ]),
        )]);
        let mut blocked = BTreeSet::new();
        blocked.insert((4, 0));
        blocked.insert((19, 5));
        let rim = free_cells_by_cliff_lanes(&slab, &top, &blocked);
        assert_eq!(rim.get("north:4"), Some(&9));
        assert_eq!(rim.get("east:5"), Some(&9));
    }

    #[test]
    fn real_slab_data_has_33_valid_props() {
        let slab_path = root().join("games").join("sepulcra").join("data").join("slab_01.json");
        if !slab_path.is_file() {
            return;
        }
        let slab = Json::parse(&std::fs::read_to_string(&slab_path).unwrap()).unwrap();
        let props = slab.get("props").and_then(Json::as_array).unwrap();
        assert_eq!(props.len(), 33);
        let top: Vec<&str> = slab.get("top").and_then(Json::as_array).unwrap().iter().filter_map(Json::as_str).collect();
        let blocked: BTreeSet<(i32, i32)> = props
            .iter()
            .filter(|p| p.get("blocks_build").and_then(Json::as_bool) == Some(true))
            .filter_map(|p| p.get("cells").and_then(Json::as_array))
            .flatten()
            .filter_map(Json::as_str)
            .filter_map(parse_cell_ref)
            .collect();
        let rim = free_cells_by_cliff_lanes(&slab, &top, &blocked);
        assert!(!rim.is_empty());
        assert!(rim.values().all(|&n| n >= 3));
    }
}
