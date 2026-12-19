//! `nav_sepulcra_check`: navigation dogfood on Sepulcra's slab (ported from
//! `scripts/nav_sepulcra.py`).
//!
//! Builds a navmesh directly from the rock geometry Sepulcra draws (`under: "/slab"`), finds paths
//! from the three gorge spawns to the graveyard, asserts each path is complete, stays inside the
//! fissures (`.`, `j`, `G`, `S`) and remains at lane height (`|y| < 0.2`), walks a nav agent from
//! the first gorge spawn to the graveyard, captures top-down and perspective overlay views, checks
//! the game kept running and zero validation errors at shutdown.

use std::collections::BTreeSet;
use std::path::Path;
use std::time::Instant;

use specula_core::Json;

use super::mcp::{exe_path, remove_tree, Mcp, ProcEngine, Tally};
use super::{at, text, Cx};
use crate::run::root;

const BOARD_DIM: usize = 20;

fn empty_obj() -> Json {
    Json::obj([] as [(&str, Json); 0])
}

fn vec3(v: [f64; 3]) -> Json {
    Json::arr(v.into_iter().map(Json::Num))
}

fn read_vec3(v: &Json) -> Option<[f64; 3]> {
    let a = v.as_array()?;
    if a.len() < 3 {
        return None;
    }
    Some([a[0].as_f64()?, a[1].as_f64()?, a[2].as_f64()?])
}

/// Extracts the 20 x 20 top face rows from `play_map`'s plain text output.
pub fn top_face(map_text: &str) -> Vec<String> {
    let mut rows = Vec::new();
    for line in map_text.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() >= 2 && parts[0].bytes().all(|b| b.is_ascii_digit()) && rows.len() < BOARD_DIM {
            let found = parts[1..].iter().copied().find(|p| {
                p.len() == BOARD_DIM
                    && !p.bytes().all(|b| matches!(b, b'-' | b'|' | b'#' | b'B'))
            });
            if let Some(cells) = found {
                rows.push(cells.to_owned());
            }
        }
    }
    rows
}

/// Returns grid cells `(col, row)` along segment `a`..`b` sampled every 0.2 m.
pub fn cells_on(a: [f64; 3], b: [f64; 3], half: f64, cell: f64) -> Vec<(i32, i32)> {
    let dist = (a[0] - b[0]).hypot(a[2] - b[2]);
    let n = ((dist / 0.2) as usize).max(1);
    let mut out = Vec::with_capacity(n + 1);
    for i in 0..=n {
        let t = i as f64 / n as f64;
        let x = a[0] + (b[0] - a[0]) * t;
        let z = a[2] + (b[2] - a[2]) * t;
        let cc = ((x + half) / cell).floor() as i32;
        let cr = ((z + half) / cell).floor() as i32;
        out.push((cc, cr));
    }
    out
}

fn centre(c: f64, r: f64, y: f64, half: f64, cell: f64) -> [f64; 3] {
    [-half + (c + 0.5) * cell, y, -half + (r + 0.5) * cell]
}

fn is_lane_cell(ch: char) -> bool {
    matches!(ch, '.' | 'j' | 'G' | 'S')
}

fn off_lane_cells(corners: &[[f64; 3]], rows: &[String], half: f64, cell: f64) -> BTreeSet<(i32, i32, char)> {
    let mut over = BTreeSet::new();
    for pair in corners.windows(2) {
        for (cc, cr) in cells_on(pair[0], pair[1], half, cell) {
            if cc >= 0 && cc < BOARD_DIM as i32 && cr >= 0 && cr < BOARD_DIM as i32 {
                if let Some(ch) = rows[cr as usize].as_bytes().get(cc as usize).map(|&b| b as char) {
                    if !is_lane_cell(ch) {
                        over.insert((cc, cr, ch));
                    }
                }
            }
        }
    }
    over
}

fn save_shot(mcp: &mut Mcp, args: Json, out: &Path, stem: &str) -> Result<(), String> {
    let (png, packet) = mcp.frame_bytes(args)?;
    let png_path = out.join(format!("{stem}.png"));
    let json_path = out.join(format!("{stem}.json"));
    std::fs::write(&png_path, png).map_err(|e| format!("{}: {e}", png_path.display()))?;
    std::fs::write(&json_path, packet.to_pretty())
        .map_err(|e| format!("{}: {e}", json_path.display()))?;
    Ok(())
}

fn run_nav_sepulcra(mcp: &mut Mcp, tally: &mut Tally<'_>, out: &Path) -> Result<Json, String> {
    mcp.json("time_control", Json::obj([("action", Json::from("pause"))]))?;
    let map_reply = mcp.call(
        "play_map",
        Json::obj([("plain", Json::Bool(true))]),
    )?;
    let map_text = super::mcp::first_text(&map_reply)
        .ok_or_else(|| "play_map returned no text content".to_owned())?;
    let rows = top_face(map_text);
    if !tally.check(
        rows.len() == BOARD_DIM,
        format!("read the 20 x 20 top face from play_map ({} rows)", rows.len()),
    ) {
        return Err("could not parse 20x20 top face from play_map".to_owned());
    }

    let slab_q = mcp.json(
        "world_query",
        Json::obj([
            ("path_prefix", Json::from("/slab")),
            ("fields", Json::arr([Json::from("path"), Json::from("props")])),
            ("limit", Json::Num(1.0)),
        ]),
    )?;
    let slab = at(&slab_q, "items.0")
        .ok_or_else(|| format!("world_query /slab returned no items: {slab_q}"))?;
    let cell = at(slab, "props.cell_m")
        .and_then(Json::as_f64)
        .ok_or_else(|| format!("slab missing props.cell_m: {slab}"))?;
    let half = cell * 10.0;

    let mut build = mcp.json(
        "nav_build",
        Json::obj([
            ("name", Json::from("slab")),
            ("sources", Json::obj([("under", Json::from("/slab"))])),
        ]),
    )?;

    let t0 = Instant::now();
    let mut steps: u64 = 0;
    let mesh = loop {
        let info = mcp.json("nav_info", Json::obj([("mesh", Json::from("slab"))]))?;
        let found = info
            .get("navmeshes")
            .and_then(Json::as_array)
            .and_then(|arr| arr.iter().find(|n| text(n, "path") == Some("/nav/slab")))
            .cloned()
            .ok_or_else(|| format!("nav_info missing /nav/slab: {info}"))?;
        let ready = found.get("ready").and_then(Json::as_bool) == Some(true);
        let dirty = found.get("dirty_tiles").and_then(Json::as_u64).unwrap_or(1);
        if ready && dirty == 0 {
            break found;
        }
        if steps > 3000 {
            return Err(format!("the slab navmesh didn't finish: {found}"));
        }
        mcp.json(
            "time_control",
            Json::obj([("action", Json::from("step")), ("ticks", Json::Num(5.0))]),
        )?;
        steps += 5;
    };
    let build_ms = (t0.elapsed().as_secs_f64() * 10000.0).round() / 10.0;
    let polygons = mesh.get("polygons").and_then(Json::as_u64).unwrap_or(0);
    let tiles_built = mesh.get("tiles_built").and_then(Json::as_u64).unwrap_or(0);
    let tiles = build.get("tiles").cloned().unwrap_or(Json::Null);
    build.set("polygons", Json::Num(polygons as f64));
    build.set("tiles_built", Json::Num(tiles_built as f64));
    build.set("ms", Json::Num(build_ms));
    build.set("ticks", Json::Num(steps as f64));
    tally.check(
        polygons > 0,
        format!("nav_build from the slab the game draws: {polygons} polygons, {tiles_built} tiles, {build_ms} ms"),
    );

    let graveyard = centre(9.5, 9.5, 0.12, half, cell);
    let mut spawns = Vec::new();
    for (r, row) in rows.iter().enumerate() {
        for (c, b) in row.bytes().enumerate() {
            if b == b'S' {
                spawns.push((c, r));
            }
        }
    }
    if !tally.check(spawns.len() == 3, format!("three gorge spawns ({spawns:?})")) {
        return Err(format!("expected 3 gorge spawns, got {}", spawns.len()));
    }

    let mut path_summaries = Vec::new();
    for &(c, r) in &spawns {
        let p = mcp.json(
            "nav_path",
            Json::obj([
                ("mesh", Json::from("slab")),
                ("from", vec3(centre(c as f64, r as f64, 0.0, half, cell))),
                ("to", vec3(graveyard)),
            ]),
        )?;
        let corners: Vec<[f64; 3]> = p
            .get("corners")
            .and_then(Json::as_array)
            .map(|arr| arr.iter().filter_map(read_vec3).collect())
            .unwrap_or_default();
        let over = off_lane_cells(&corners, &rows, half, cell);
        let over_preview: Vec<_> = over.iter().take(6).copied().collect();
        let complete = p.get("complete").and_then(Json::as_bool) == Some(true);
        let status = text(&p, "status").unwrap_or("?");
        let length = p.get("length").and_then(Json::as_f64).unwrap_or(0.0);
        let corner_count = p.get("corner_count").and_then(Json::as_u64).unwrap_or(0);
        let ms = p.get("ms").and_then(Json::as_f64).unwrap_or(0.0);
        tally.check(
            complete,
            format!("S at top:{c},{r} -> graveyard: {status}, {length} m, {corner_count} corners, {ms} ms"),
        );
        tally.check(
            over.is_empty(),
            format!("  ... and it stays in the fissures (cells off the lanes: {over_preview:?})"),
        );
        tally.check(
            corners.iter().all(|k| k[1].abs() < 0.2),
            "  ... at lane height (no fragment tops)",
        );
        path_summaries.push(Json::obj([
            ("status", p.get("status").cloned().unwrap_or(Json::Null)),
            ("length", p.get("length").cloned().unwrap_or(Json::Null)),
            ("corner_count", p.get("corner_count").cloned().unwrap_or(Json::Null)),
            ("ms", p.get("ms").cloned().unwrap_or(Json::Null)),
        ]));
    }

    // A pilgrim walks the first gorge path.
    let (sc, sr) = spawns[0];
    mcp.json(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("cube")),
            ("name", Json::from("pilgrim")),
            ("position", vec3(centre(sc as f64, sr as f64, 0.4, half, cell))),
            ("scale", vec3([0.5, 0.8, 0.5])),
            ("color", Json::from("#40e0ff")),
            ("emissive", Json::Num(2.0)),
            (
                "props",
                Json::obj([(
                    "nav_agent",
                    Json::obj([
                        ("mesh", Json::from("slab")),
                        ("speed", Json::Num(2.5)),
                        ("goal", vec3(graveyard)),
                    ]),
                )]),
            ),
        ]),
    )?;
    let mut last_agent = Json::Null;
    for _ in 0..40 {
        mcp.json(
            "time_control",
            Json::obj([("action", Json::from("step")), ("ticks", Json::Num(15.0))]),
        )?;
        let info = mcp.json("nav_info", Json::obj([("agents", Json::Bool(true))]))?;
        if let Some(me) = info
            .get("agent_list")
            .and_then(Json::as_array)
            .and_then(|arr| arr.iter().find(|x| text(x, "path") == Some("/pilgrim")))
        {
            last_agent = me.clone();
            if text(me, "status") == Some("arrived") {
                break;
            }
        }
    }
    let agent_status = text(&last_agent, "status").unwrap_or("missing");
    let agent_pos = last_agent.get("position").map(Json::to_string).unwrap_or_default();
    tally.check(
        agent_status == "arrived",
        format!("a nav agent walked from the gorge to the graveyard ({agent_status}, at {agent_pos})"),
    );

    save_shot(
        mcp,
        Json::obj([
            ("overlays", Json::arr([Json::from("navmesh"), Json::from("paths")])),
            ("ortho", Json::obj([("height_m", Json::Num(46.0))])),
            ("eye", vec3([0.0, 60.0, 0.01])),
            ("target", vec3([0.0, 0.0, 0.0])),
            ("width", Json::Num(960.0)),
            ("height", Json::Num(960.0)),
        ]),
        out,
        "slab_top",
    )?;
    save_shot(
        mcp,
        Json::obj([
            ("overlays", Json::arr([Json::from("navmesh"), Json::from("paths")])),
            ("eye", vec3([26.0, 24.0, 34.0])),
            ("target", vec3([0.0, -2.0, 2.0])),
            ("width", Json::Num(1280.0)),
            ("height", Json::Num(720.0)),
        ]),
        out,
        "slab_perspective",
    )?;

    let state = mcp.json("play_state", empty_obj())?;
    tally.check(
        text(&state, "outcome") == Some("running"),
        "the game kept running beside it",
    );

    Ok(Json::obj([
        (
            "build",
            Json::obj([
                ("polygons", Json::Num(polygons as f64)),
                ("tiles", tiles),
                ("tiles_built", Json::Num(tiles_built as f64)),
                ("ms", Json::Num(build_ms)),
            ]),
        ),
        ("paths", Json::arr(path_summaries)),
    ]))
}

pub fn nav_sepulcra_check(cx: &mut Cx) -> Result<String, String> {
    let exe = exe_path("sepulcra", true);
    if !exe.is_file() {
        return Err(format!(
            "{} not found: cargo build -p sepulcra-app --release",
            exe.display()
        ));
    }
    let out = cx.out.clone();
    if out.exists() {
        remove_tree(&out)?;
    }
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let captures = out.join("captures").to_string_lossy().into_owned();
    let worlds = out.join("worlds").to_string_lossy().into_owned();
    let log_path = out.join("engine.log");
    let args = [
        "--adapter",
        "discrete",
        "--headless",
        "--captures",
        &captures,
        "--worlds",
        &worlds,
        "--",
        "--seed",
        "7",
        "--mute",
    ];
    let port = cx.port;
    let mut engine = ProcEngine::start(&exe, port, &log_path, &args, &root())?;
    let mut tally = Tally::new(cx);
    let summary_res = {
        let mut mcp = engine.mcp("nav-sepulcra")?;
        let r = run_nav_sepulcra(&mut mcp, &mut tally, &out);
        mcp.close();
        r
    };
    let (_, log) = engine.stop()?;
    let val_errors = ProcEngine::validation_errors(&log);
    tally.check(matches!(val_errors, None | Some(0)), "clean shutdown");

    let mut summary = summary_res?;
    summary.set(
        "failures",
        Json::arr(tally.fails.iter().map(|s| Json::from(s.as_str()))),
    );
    let sum_path = out.join("summary.json");
    std::fs::write(&sum_path, summary.to_pretty())
        .map_err(|e| format!("{}: {e}", sum_path.display()))?;
    tally.finish("nav_sepulcra: PASS".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_top_face_from_play_map_text() {
        let mut sample = String::from("legend: . lane # top\n");
        for r in 0..20 {
            if r == 19 {
                sample.push_str(&format!("{r:2} ----|----|----|----  x###S####S#####S##xx\n"));
            } else {
                sample.push_str(&format!("{r:2} ----|----|----|----  #####.##############\n"));
            }
        }
        let rows = top_face(&sample);
        assert_eq!(rows.len(), 20);
        assert_eq!(rows[0], "#####.##############");
        assert_eq!(rows[19], "x###S####S#####S##xx");
    }

    #[test]
    fn samples_cells_on_segment_and_detects_off_lane() {
        let pts = cells_on([-19.0, 0.0, -19.0], [-17.0, 0.0, -19.0], 20.0, 2.0);
        assert!(!pts.is_empty());
        assert_eq!(pts[0], (0, 0));
        assert_eq!(*pts.last().unwrap(), (1, 0));

        let mut rows = vec!["####################".to_owned(); 20];
        rows[0] = "...#################".to_owned();
        let lane_only = off_lane_cells(&[[-19.0, 0.0, -19.0], [-15.0, 0.0, -19.0]], &rows, 20.0, 2.0);
        assert!(lane_only.is_empty());
        let stray = off_lane_cells(&[[-19.0, 0.0, -19.0], [-11.0, 0.0, -19.0]], &rows, 20.0, 2.0);
        assert!(stray.contains(&(3, 0, '#')));
        assert!(stray.contains(&(4, 0, '#')));
    }

    #[test]
    fn computes_cell_centres() {
        assert_eq!(centre(0.0, 0.0, 0.4, 20.0, 2.0), [-19.0, 0.4, -19.0]);
        assert_eq!(centre(9.5, 9.5, 0.12, 20.0, 2.0), [0.0, 0.12, 0.0]);
    }
}
