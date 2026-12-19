//! `nav_check`: navigation, AI and Locus live check, ported from `scripts/nav_check.py`.
//!
//! Builds a 24 m x 24 m courtyard with a divider wall and 2.4 m doorway over MCP, places furniture
//! by relations (`world_place`), builds and incrementally edits a navmesh, runs a patrolling and
//! chasing guard (`ai_set`) plus an 8-agent crowd, exercises off-mesh jump links, water areas and
//! fitted model colliders, verifies save/load stepping and journal replay, captures overlays, and
//! asserts two runs end in identical world, physics and nav state hashes.

use std::path::Path;
use std::time::{Duration, Instant};

use specula_core::Json;

use super::mcp::{exe_path, remove_tree, Mcp, ProcEngine, Tally};
use super::{at, short, text, Cx};
use crate::run::root;

const WAYPOINTS: [[f64; 3]; 4] = [
    [-9.0, 0.0, -9.0],
    [-3.0, 0.0, -9.0],
    [-3.0, 0.0, 9.0],
    [-9.0, 0.0, 9.0],
];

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

fn flag(j: &Json, path: &str) -> Option<bool> {
    at(j, path).and_then(Json::as_bool)
}

fn dist_xz(a: [f64; 3], b: [f64; 3]) -> f64 {
    (a[0] - b[0]).hypot(a[2] - b[2])
}

fn angle_diff_deg(a: f64, b: f64) -> f64 {
    (a - b + 180.0).rem_euclid(360.0) - 180.0
}

fn read_vec3(j: &Json) -> Option<[f64; 3]> {
    let a = j.as_array()?;
    if a.len() < 3 {
        return None;
    }
    Some([a[0].as_f64()?, a[1].as_f64()?, a[2].as_f64()?])
}

fn read_corners(j: &Json) -> Vec<[f64; 3]> {
    j.get("corners")
        .and_then(Json::as_array)
        .map(|arr| arr.iter().filter_map(read_vec3).collect())
        .unwrap_or_default()
}

fn crossings_at_x0(corners: &[[f64; 3]]) -> Vec<f64> {
    corners
        .windows(2)
        .filter_map(|w| {
            let (a, b) = (w[0], w[1]);
            if (a[0] < 0.0) != (b[0] < 0.0) {
                Some(a[2] + (b[2] - a[2]) * (0.0 - a[0]) / (b[0] - a[0]))
            } else {
                None
            }
        })
        .collect()
}

fn top_view(overlays: &[&str]) -> Json {
    Json::obj([
        ("overlays", Json::arr(overlays.iter().map(|&s| Json::from(s)))),
        ("ortho", Json::obj([("height_m", Json::Num(27.0))])),
        ("eye", vec3([0.0, 40.0, 0.01])),
        ("target", vec3([0.0, 0.0, 0.0])),
        ("width", Json::Num(960.0)),
        ("height", Json::Num(960.0)),
    ])
}

fn persp_view(overlays: &[&str]) -> Json {
    Json::obj([
        ("overlays", Json::arr(overlays.iter().map(|&s| Json::from(s)))),
        ("eye", vec3([-16.0, 16.0, 18.0])),
        ("target", vec3([0.0, 0.0, 0.0])),
        ("width", Json::Num(1280.0)),
        ("height", Json::Num(720.0)),
    ])
}

pub fn guard_mind() -> Json {
    Json::parse(
        r#"{"label":"guard","root":{"selector":[
          {"sequence":[
            {"if":"sees","target":"/thief","range":9,"fov_deg":150},
            {"set":"alert","value":true},
            {"do":"chase","target":"/thief","within":1.2,"give_up":30}
          ],"label":"pursue"},
          {"do":"patrol","points":"/patrol","label":"patrol"}
        ]}}"#,
    )
    .expect("valid GUARD_MIND JSON")
}

pub fn courtyard_ops() -> Json {
    let box_col = || Json::obj([("shape", Json::from("box"))]);
    let mut ops = vec![
        Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("cube")),
            ("name", Json::from("floor")),
            ("position", vec3([0.0, -0.5, 0.0])),
            ("scale", vec3([24.0, 1.0, 24.0])),
            ("color", Json::from("#4a4f57")),
            ("collider", box_col()),
        ]),
        wall_op("wall_north", [0.0, 1.25, -12.2], [24.8, 2.5, 0.4]),
        wall_op("wall_south", [0.0, 1.25, 12.2], [24.8, 2.5, 0.4]),
        wall_op("wall_west", [-12.2, 1.25, 0.0], [0.4, 2.5, 24.0]),
        wall_op("wall_east", [12.2, 1.25, 0.0], [0.4, 2.5, 24.0]),
        // Divider at x = 0 with a doorway from z = -1.2 to 1.2.
        wall_op("divider_north", [0.0, 1.25, -6.6], [0.4, 2.5, 10.8]),
        wall_op("divider_south", [0.0, 1.25, 6.6], [0.4, 2.5, 10.8]),
        Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("group")),
            ("name", Json::from("patrol")),
        ]),
    ];
    for (i, p) in WAYPOINTS.iter().enumerate() {
        ops.push(Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("group")),
            ("parent", Json::from("/patrol")),
            ("name", Json::from(format!("wp{i}").as_str())),
            ("position", vec3(*p)),
        ]));
    }
    Json::arr(ops)
}

fn wall_op(name: &str, pos: [f64; 3], scale: [f64; 3]) -> Json {
    Json::obj([
        ("op", Json::from("spawn")),
        ("shape", Json::from("cube")),
        ("name", Json::from(name)),
        ("position", vec3(pos)),
        ("scale", vec3(scale)),
        ("collider", Json::obj([("shape", Json::from("box"))])),
        ("color", Json::from("#8c8f96")),
    ])
}

fn save_frame(m: &mut Mcp, out: &Path, name: &str, args: Json) -> Result<Json, String> {
    let (png_bytes, data) = m.frame_bytes(args)?;
    let png_path = out.join(format!("{name}.png"));
    let json_path = out.join(format!("{name}.json"));
    std::fs::write(&png_path, png_bytes).map_err(|e| format!("{}: {e}", png_path.display()))?;
    std::fs::write(&json_path, data.to_string())
        .map_err(|e| format!("{}: {e}", json_path.display()))?;
    Ok(data)
}

fn write_json(path: &Path, val: &Json) -> Result<(), String> {
    std::fs::write(path, val.to_string()).map_err(|e| format!("{}: {e}", path.display()))
}

fn entity_pos(m: &mut Mcp, path: &str) -> Result<[f64; 3], String> {
    let q = m.json(
        "world_query",
        Json::obj([
            ("path_prefix", Json::from(path)),
            ("fields", Json::arr([Json::from("path"), Json::from("position")])),
            ("limit", Json::Num(1.0)),
        ]),
    )?;
    at(&q, "items.0.position")
        .and_then(read_vec3)
        .ok_or_else(|| format!("entity {path} missing position: {}", short(&q)))
}

struct BuildStats {
    raw: Json,
    polygons: u64,
    tiles_built: u64,
    offmesh_links_found: u64,
    ticks: u64,
    ms: f64,
}

fn build_all(m: &mut Mcp, args: Json) -> Result<BuildStats, String> {
    let b = m.json("nav_build", args)?;
    let path = text(&b, "path")
        .ok_or_else(|| format!("nav_build missing path: {}", short(&b)))?
        .to_owned();
    let t0 = Instant::now();
    let mut ticks = 0u64;
    let mesh = loop {
        let info = m.json("nav_info", Json::obj([("mesh", Json::from(path.as_str()))]))?;
        let found = info
            .get("navmeshes")
            .and_then(Json::as_array)
            .and_then(|arr| arr.iter().find(|n| text(n, "path") == Some(path.as_str())))
            .cloned()
            .ok_or_else(|| format!("{path} missing from nav_info: {}", short(&info)))?;
        let ready = flag(&found, "ready") == Some(true);
        let dirty = num_u64(&found, "dirty_tiles").unwrap_or(1);
        let rebuilding = found.get("building_new_settings").is_some();
        if ready && dirty == 0 && !rebuilding {
            break found;
        }
        m.json(
            "time_control",
            Json::obj([("action", Json::from("step")), ("ticks", Json::Num(5.0))]),
        )?;
        ticks += 5;
        if ticks > 5000 {
            return Err(format!("{path} didn't finish building: {}", short(&found)));
        }
    };
    let ms = (t0.elapsed().as_secs_f64() * 1_000_000.0).round() / 1_000.0;
    Ok(BuildStats {
        raw: b,
        polygons: num_u64(&mesh, "polygons").unwrap_or(0),
        tiles_built: num_u64(&mesh, "tiles_built").unwrap_or(0),
        offmesh_links_found: num_u64(&mesh, "offmesh_links_found").unwrap_or(0),
        ticks,
        ms,
    })
}

fn place(t: &mut Tally<'_>, m: &mut Mcp, label: &str, args: Json) -> Result<Option<Json>, String> {
    let (is_err, data) = m.call_json("world_place", args)?;
    if is_err {
        let body = short(&data);
        t.check(false, format!("{label}: world_place answered {body}"));
        return Ok(None);
    }
    Ok(Some(data))
}

fn locus(t: &mut Tally<'_>, m: &mut Mcp) -> Result<(), String> {
    t.cx.say("Locus");
    let east = Json::obj([
        ("min", vec3([0.2, 0.0, -12.0])),
        ("max", vec3([12.0, 3.0, 12.0])),
    ]);
    let tbl = place(
        t,
        m,
        "table",
        Json::obj([
            (
                "spawn",
                Json::obj([
                    ("shape", Json::from("cube")),
                    ("name", Json::from("table")),
                    ("scale", vec3([2.0, 0.8, 1.0])),
                    ("color", Json::from("#8a6a48")),
                    ("collider", Json::obj([("shape", Json::from("box"))])),
                ]),
            ),
            (
                "relations",
                Json::arr([
                    Json::obj([
                        ("rel", Json::from("against")),
                        ("target", Json::from("/wall_north")),
                        ("side", Json::from("south")),
                    ]),
                    Json::obj([("rel", Json::from("inside")), ("region", east)]),
                    Json::obj([
                        ("rel", Json::from("near")),
                        ("target", vec3([6.0, 0.0, -11.0])),
                        ("max", Json::Num(0.5)),
                        ("soft", Json::Bool(true)),
                    ]),
                ]),
            ),
        ]),
    )?;
    let table_pos = tbl
        .as_ref()
        .and_then(|v| at(v, "placements.0.position"))
        .and_then(read_vec3);
    if let Some(ref tv) = tbl {
        let p = at(tv, "placements.0.position").and_then(read_vec3).unwrap_or([0.0; 3]);
        let yaw = num_f64(tv, "placements.0.yaw_deg").unwrap_or(999.0);
        t.check(
            flag(tv, "satisfied") == Some(true),
            "table: against the north wall, inside the east room",
        );
        t.check(
            (p[2] - (-12.0 + 0.5)).abs() < 0.02,
            format!("table: its back on the wall's face (z {}, want -11.5)", p[2]),
        );
        t.check(
            (p[1] - 0.4).abs() < 0.01,
            format!("table: rests on the floor (y {}, want 0.4)", p[1]),
        );
        t.check(
            yaw.abs() < 0.5,
            format!("table: faces away from the wall (yaw {yaw})"),
        );
    }

    let cr = place(
        t,
        m,
        "crate",
        Json::obj([
            (
                "spawn",
                Json::obj([
                    ("shape", Json::from("cube")),
                    ("name", Json::from("crate")),
                    ("scale", vec3([0.4, 0.4, 0.4])),
                    ("color", Json::from("#b08040")),
                    ("collider", Json::obj([("shape", Json::from("box"))])),
                ]),
            ),
            (
                "relations",
                Json::arr([Json::obj([
                    ("rel", Json::from("on")),
                    ("target", Json::from("/table")),
                ])]),
            ),
        ]),
    )?;
    if let Some(ref cv) = cr {
        let p = at(cv, "placements.0.position").and_then(read_vec3).unwrap_or([0.0; 3]);
        let rests = text(cv, "placements.0.rests_on.path");
        t.check(
            flag(cv, "satisfied") == Some(true) && rests == Some("/table"),
            "crate: on the table",
        );
        t.check(
            (p[1] - 1.0).abs() < 0.01,
            format!("crate: on the table's top (y {}, want 1.0)", p[1]),
        );
    }

    let pl = place(
        t,
        m,
        "pillars",
        Json::obj([
            (
                "spawn",
                Json::obj([
                    ("shape", Json::from("cube")),
                    ("name", Json::from("pillar")),
                    ("scale", vec3([0.4, 2.0, 0.4])),
                    ("color", Json::from("#a0a4ac")),
                    ("collider", Json::obj([("shape", Json::from("box"))])),
                    ("tags", Json::arr([Json::from("pillar")])),
                ]),
            ),
            ("count", Json::Num(4.0)),
            (
                "relations",
                Json::arr([
                    Json::obj([
                        ("rel", Json::from("along")),
                        ("target", Json::from("/divider_south")),
                        ("offset", Json::Num(1.5)),
                        ("side", Json::from("east")),
                    ]),
                    Json::obj([("rel", Json::from("spacing")), ("min", Json::Num(1.5))]),
                ]),
            ),
        ]),
    )?;
    let pillar_positions: Vec<[f64; 3]> = pl
        .as_ref()
        .and_then(|v| v.get("placements"))
        .and_then(Json::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|item| item.get("position").and_then(read_vec3))
                .collect()
        })
        .unwrap_or_default();
    if let Some(ref pv) = pl {
        t.check(
            flag(pv, "satisfied") == Some(true) && pillar_positions.len() == 4,
            "pillars: 4 along the divider, 1.5 m east of it, spaced",
        );
        let xs: Vec<f64> = pillar_positions
            .iter()
            .map(|p| (p[0] * 1000.0).round() / 1000.0)
            .collect();
        t.check(
            pillar_positions.iter().all(|p| (p[0] - 1.5).abs() < 0.02),
            format!("pillars: on the line x = 1.5 ({xs:?})"),
        );
        let mut zs: Vec<f64> = pillar_positions.iter().map(|p| p[2]).collect();
        zs.sort_by(f64::total_cmp);
        let zs_round: Vec<f64> = zs.iter().map(|z| (z * 100.0).round() / 100.0).collect();
        t.check(
            zs.windows(2).all(|w| w[1] - w[0] >= 1.9),
            format!("pillars: at least 1.5 m apart ({zs_round:?})"),
        );
        t.check(
            zs.iter().all(|&z| z > 1.2 && z < 12.0),
            "pillars: within the wall's length",
        );
    }

    let lamp = place(
        t,
        m,
        "lamp",
        Json::obj([
            (
                "spawn",
                Json::obj([
                    ("shape", Json::from("sphere")),
                    ("name", Json::from("lamp")),
                    ("scale", vec3([0.3, 0.3, 0.3])),
                    ("color", Json::from("#f0d060")),
                    ("emissive", Json::Num(2.0)),
                ]),
            ),
            (
                "relations",
                Json::arr([Json::obj([
                    ("rel", Json::from("between")),
                    ("a", Json::from("/pillar_1")),
                    ("b", Json::from("/pillar_2")),
                    ("t", Json::Num(0.5)),
                ])]),
            ),
        ]),
    )?;
    if let (Some(ref lv), true) = (lamp, pillar_positions.len() >= 2) {
        let a = pillar_positions[0];
        let b = pillar_positions[1];
        let mid = [(a[0] + b[0]) * 0.5, 0.0, (a[2] + b[2]) * 0.5];
        let p = at(lv, "placements.0.position").and_then(read_vec3).unwrap_or([0.0; 3]);
        t.check(
            dist_xz(p, mid) < 0.01 && (p[1] - 0.15).abs() < 0.01,
            format!("lamp: midway between two pillars, on the floor ({p:?})"),
        );
    }

    let bench = place(
        t,
        m,
        "bench",
        Json::obj([
            (
                "spawn",
                Json::obj([
                    ("shape", Json::from("cube")),
                    ("name", Json::from("bench")),
                    ("scale", vec3([1.2, 0.45, 0.4])),
                    ("color", Json::from("#6a5038")),
                    ("collider", Json::obj([("shape", Json::from("box"))])),
                ]),
            ),
            (
                "relations",
                Json::arr([
                    Json::obj([
                        ("rel", Json::from("near")),
                        ("target", Json::from("/table")),
                        ("min", Json::Num(0.4)),
                        ("max", Json::Num(1.2)),
                    ]),
                    Json::obj([
                        ("rel", Json::from("facing")),
                        ("target", Json::from("/table")),
                    ]),
                    Json::obj([
                        ("rel", Json::from("avoid")),
                        ("tag", Json::from("pillar")),
                        ("distance", Json::Num(1.0)),
                    ]),
                ]),
            ),
        ]),
    )?;
    if let Some(ref bv) = bench {
        let p = at(bv, "placements.0.position").and_then(read_vec3).unwrap_or([0.0; 3]);
        let yaw = num_f64(bv, "placements.0.yaw_deg").unwrap_or(999.0);
        t.check(
            flag(bv, "satisfied") == Some(true),
            "bench: near the table, facing it, clear of the pillars",
        );
        let tp = table_pos.unwrap_or([6.0, 0.0, -11.5]);
        let want = (tp[0] - p[0]).atan2(tp[2] - p[2]).to_degrees();
        let diff = angle_diff_deg(yaw, want).abs();
        t.check(
            diff < 1.0,
            format!("bench: its front (+Z) turned toward the table ({yaw} vs {want:.1})"),
        );
    }

    // Ten barrels don't fit 1 m apart along 4 m: refused, with hints and an alternative.
    let barrels = Json::obj([
        ("shape", Json::from("cube")),
        ("name", Json::from("barrel")),
        ("scale", vec3([0.6, 0.9, 0.6])),
        ("color", Json::from("#704828")),
        ("collider", Json::obj([("shape", Json::from("box"))])),
    ]);
    let rels = Json::arr([
        Json::obj([
            ("rel", Json::from("along")),
            ("from", vec3([5.0, 0.0, 9.0])),
            ("to", vec3([9.0, 0.0, 9.0])),
        ]),
        Json::obj([("rel", Json::from("spacing")), ("min", Json::Num(1.0))]),
    ]);
    let before = num_u64(&m.json("world_hash", empty_obj())?, "journal_last_id");
    let (err, refused) = m.call_json(
        "world_place",
        Json::obj([
            ("spawn", barrels.clone()),
            ("count", Json::Num(10.0)),
            ("relations", rels.clone()),
        ]),
    )?;
    t.check(
        err && text(&refused, "error") == Some("unsatisfied"),
        format!(
            "barrels: 10 at 1 m on 4 m refused ({})",
            text(&refused, "error").unwrap_or("?")
        ),
    );
    let hints: Vec<&str> = refused
        .get("hints")
        .and_then(Json::as_array)
        .map(|a| a.iter().filter_map(Json::as_str).collect())
        .unwrap_or_default();
    t.check(
        hints.iter().any(|h| h.contains("of 10 fit")),
        format!("barrels: a hint says how many fit ({hints:?})"),
    );
    t.check(
        num_u64(&m.json("world_hash", empty_obj())?, "journal_last_id") == before,
        "barrels: nothing was written",
    );
    let alt = place(
        t,
        m,
        "barrels alternative",
        Json::obj([
            ("spawn", barrels),
            ("count", Json::Num(3.0)),
            ("relations", rels),
        ]),
    )?;
    t.check(
        alt.as_ref().is_some_and(|v| flag(v, "satisfied") == Some(true)),
        "barrels: three fit",
    );

    // A crate asked into the table's middle: the nearest free spot comes back.
    let tc = table_pos.unwrap_or([6.0, 0.4, -11.5]);
    let (err, blocked) = m.call_json(
        "world_place",
        Json::obj([
            (
                "spawn",
                Json::obj([
                    ("shape", Json::from("cube")),
                    ("name", Json::from("box2")),
                    ("scale", vec3([0.5, 0.5, 0.5])),
                    ("collider", Json::obj([("shape", Json::from("box"))])),
                ]),
            ),
            (
                "relations",
                Json::arr([Json::obj([
                    ("rel", Json::from("between")),
                    ("a", vec3([tc[0], 0.0, tc[2]])),
                    ("b", vec3([tc[0], 0.0, tc[2]])),
                    ("t", Json::Num(0.5)),
                ])]),
            ),
        ]),
    )?;
    let bp = at(&blocked, "placements.0");
    t.check(
        err && text(&blocked, "error") == Some("unsatisfied")
            && bp.is_none_or(|p| p.get("blocked_by").is_none()),
        "box2: a spot inside the table is refused; the alternative is collision-free",
    );
    let off = bp
        .and_then(|p| num_f64(p, "relations.0.off"))
        .unwrap_or(0.0);
    t.check(
        off > 0.4 && off < 2.0,
        format!("box2: the alternative is near the asked spot ({off} m off)"),
    );

    // A dry run writes nothing; undo takes a placement back.
    let before = num_u64(&m.json("world_hash", empty_obj())?, "journal_last_id");
    let dry = place(
        t,
        m,
        "dry run",
        Json::obj([
            (
                "spawn",
                Json::obj([("shape", Json::from("cube")), ("name", Json::from("ghost"))]),
            ),
            (
                "relations",
                Json::arr([Json::obj([
                    ("rel", Json::from("near")),
                    ("target", Json::from("/bench")),
                    ("max", Json::Num(2.0)),
                ])]),
            ),
            ("dry_run", Json::Bool(true)),
        ]),
    )?;
    t.check(
        dry.as_ref().is_some_and(|v| flag(v, "dry_run") == Some(true))
            && num_u64(&m.json("world_hash", empty_obj())?, "journal_last_id") == before,
        "dry run: solved, nothing written",
    );
    let undo = m.json("world_undo", empty_obj())?;
    let (q_err, q_val) = m.call_json(
        "world_query",
        Json::obj([
            ("path_prefix", Json::from("/barrel_3")),
            ("limit", Json::Num(1.0)),
        ]),
    )?;
    let gone = q_err && q_val.to_string().contains("not_found");
    t.check(
        num_u64(&undo, "changes").unwrap_or(0) >= 1 && gone,
        "undo: the last placement (the barrels) is taken back",
    );
    let history = m.json("world_history", Json::obj([("limit", Json::Num(20.0))]))?;
    let has_batch = history
        .get("entries")
        .and_then(Json::as_array)
        .is_some_and(|arr| arr.iter().any(|e| text(e, "kind") == Some("batch")));
    t.check(has_batch, "placements are journaled as batches");
    Ok(())
}

fn features(t: &mut Tally<'_>, m: &mut Mcp, out: &Path) -> Result<Json, String> {
    t.cx.say("Links, areas, model colliders");
    let ops = Json::arr([
        Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("cube")),
            ("name", Json::from("plat_w")),
            ("position", vec3([294.0, -0.5, 0.0])),
            ("scale", vec3([8.0, 1.0, 12.0])),
            ("color", Json::from("#8a8f98")),
            ("collider", Json::obj([("shape", Json::from("box"))])),
        ]),
        Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("cube")),
            ("name", Json::from("plat_e")),
            ("position", vec3([306.0, -0.5, 0.0])),
            ("scale", vec3([8.0, 1.0, 12.0])),
            ("color", Json::from("#8a8f98")),
            ("collider", Json::obj([("shape", Json::from("box"))])),
        ]),
        Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("cube")),
            ("name", Json::from("pool")),
            ("position", vec3([293.0, 0.01, 0.0])),
            ("scale", vec3([6.0, 0.02, 3.0])),
            ("color", Json::from("#2a5a9a")),
        ]),
        Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("group")),
            ("name", Json::from("pool_area")),
            ("position", vec3([293.0, 0.0, 0.0])),
            ("scale", vec3([6.0, 1.0, 3.0])),
            (
                "props",
                Json::obj([(
                    "nav_area",
                    Json::obj([("area", Json::from("water")), ("volume", Json::Bool(true))]),
                )]),
            ),
        ]),
        Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("model")),
            ("name", Json::from("tomb")),
            ("recipe", Json::from("recipes/tombstone.json")),
            ("position", vec3([306.0, 0.0, 2.0])),
        ]),
    ]);
    m.json("world_batch", Json::obj([("ops", ops)]))?;
    let links = Json::arr([Json::obj([
        ("from", vec3([297.6, 0.0, 0.0])),
        ("to", vec3([302.4, 0.0, 0.0])),
        ("kind", Json::from("jump")),
    ])]);
    let areas = Json::arr([Json::obj([
        ("name", Json::from("water")),
        ("cost", Json::Num(5.0)),
        ("flags", Json::arr([Json::from("wet")])),
    ])]);
    let b = build_all(
        m,
        Json::obj([
            ("name", Json::from("gap")),
            (
                "bounds",
                Json::obj([
                    ("min", vec3([288.0, -1.0, -7.0])),
                    ("max", vec3([312.0, 4.0, 7.0])),
                ]),
            ),
            ("links", links),
            ("areas", areas),
        ]),
    )?;
    t.check(
        b.offmesh_links_found == 1,
        format!(
            "nav_build with a jump link: found on the navmesh ({} of 1)",
            b.offmesh_links_found
        ),
    );
    let p = m.json(
        "nav_path",
        Json::obj([
            ("mesh", Json::from("gap")),
            ("from", vec3([292.0, 0.0, -4.0])),
            ("to", vec3([308.0, 0.0, 4.0])),
        ]),
    )?;
    let offmesh_kinds: Vec<&str> = p
        .get("offmesh")
        .and_then(Json::as_array)
        .map(|arr| arr.iter().filter_map(|o| text(o, "kind")).collect())
        .unwrap_or_default();
    t.check(
        flag(&p, "complete") == Some(true) && offmesh_kinds == ["jump"],
        format!(
            "nav_path across the gap: {}, over {offmesh_kinds:?}",
            text(&p, "status").unwrap_or("?")
        ),
    );
    let dry = m.json(
        "nav_path",
        Json::obj([
            ("mesh", Json::from("gap")),
            ("avoid_areas", Json::arr([Json::from("water")])),
            ("from", vec3([293.0, 0.0, -4.5])),
            ("to", vec3([293.0, 0.0, 4.5])),
        ]),
    )?;
    let dry_corners = read_corners(&dry);
    let dry_ok = flag(&dry, "complete") == Some(true)
        && dry_corners
            .iter()
            .all(|c| !(c[0] > 290.0 && c[0] < 295.9 && c[2].abs() < 1.5))
        && dry_corners.iter().any(|c| c[0] > 295.9);
    t.check(
        dry_ok,
        format!(
            "avoid_areas water: the path goes round the pool ({} m, {} corners)",
            num_f64(&dry, "length").unwrap_or(0.0),
            num_u64(&dry, "corner_count").unwrap_or(0)
        ),
    );

    // An agent jumps the gap.
    m.json(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("cube")),
            ("name", Json::from("jumper")),
            ("position", vec3([292.0, 0.5, -3.0])),
            ("scale", vec3([0.5, 1.0, 0.5])),
            ("color", Json::from("#e0c040")),
            (
                "props",
                Json::obj([(
                    "nav_agent",
                    Json::obj([
                        ("mesh", Json::from("gap")),
                        ("speed", Json::Num(3.0)),
                        ("goal", vec3([308.0, 0.0, -3.0])),
                    ]),
                )]),
            ),
        ]),
    )?;
    let mut high = 0.0f64;
    for _ in 0..20 {
        m.json(
            "time_control",
            Json::obj([("action", Json::from("step")), ("ticks", Json::Num(15.0))]),
        )?;
        high = high.max(entity_pos(m, "/jumper")?[1]);
    }
    let j = entity_pos(m, "/jumper")?;
    t.check(
        dist_xz(j, [308.0, 0.0, -3.0]) < 0.6 && high > 0.8,
        format!("an agent jumped the gap in an arc (highest {high:.2} m) and arrived at {j:?}"),
    );

    // A model gets a fitted collider and carves the navmesh.
    for _ in 0..100 {
        let q = m.json(
            "world_query",
            Json::obj([
                ("path_prefix", Json::from("/tomb")),
                (
                    "fields",
                    Json::arr([Json::from("path"), Json::from("model_state")]),
                ),
                ("limit", Json::Num(1.0)),
            ]),
        )?;
        if text(&q, "items.0.model_state") == Some("ready") {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let before_pt = m.json(
        "nav_point",
        Json::obj([("mesh", Json::from("gap")), ("at", vec3([306.0, 0.0, 2.0]))]),
    )?;
    let c = m.json(
        "model_collider",
        Json::obj([
            ("path", Json::from("/tomb")),
            ("kind", Json::from("auto")),
            ("moving", Json::Bool(true)),
        ]),
    )?;
    let pts = num_u64(&c, "points").unwrap_or(0);
    t.check(
        text(&c, "shape") == Some("hull") && (4..=16).contains(&pts),
        format!("model_collider: a hull of {pts} points for a moving body"),
    );
    // F1: a mesh collider is answered with a summary, not its triangles.
    let (err_mesh, raw) = m.call_json(
        "model_collider",
        Json::obj([
            ("path", Json::from("/tomb")),
            ("kind", Json::from("mesh")),
            ("moving", Json::Bool(false)),
        ]),
    )?;
    let size = raw.to_string().len();
    let tris = num_u64(&raw, "triangles").unwrap_or(0);
    t.check(
        !err_mesh && tris > 0 && size < 2048,
        format!("model_collider kind mesh answers in {size} bytes ({tris} triangles)"),
    );
    let c = m.json("model_collider", Json::obj([("path", Json::from("/tomb"))]))?;
    m.json(
        "time_control",
        Json::obj([("action", Json::from("step")), ("ticks", Json::Num(10.0))]),
    )?;
    let after_pt = m.json(
        "nav_point",
        Json::obj([("mesh", Json::from("gap")), ("at", vec3([306.0, 0.0, 2.0]))]),
    )?;
    t.check(
        flag(&before_pt, "on_navmesh") == Some(true) && flag(&after_pt, "on_navmesh") == Some(false),
        format!(
            "the fitted collider ({}, {:?} points) carves the navmesh under the tombstone",
            text(&c, "shape").unwrap_or("?"),
            num_u64(&c, "points")
        ),
    );

    // Captures: link arc, water area colour, carved tombstone, query paths.
    m.json(
        "nav_path",
        Json::obj([
            ("mesh", Json::from("gap")),
            ("from", vec3([292.0, 0.0, -4.0])),
            ("to", vec3([308.0, 0.0, 4.0])),
        ]),
    )?;
    m.json(
        "nav_path",
        Json::obj([
            ("mesh", Json::from("gap")),
            ("avoid_areas", Json::arr([Json::from("water")])),
            ("from", vec3([293.0, 0.0, -4.5])),
            ("to", vec3([293.0, 0.0, 4.5])),
        ]),
    )?;
    let shot = save_frame(
        m,
        out,
        "features_top",
        Json::obj([
            ("overlays", Json::arr([Json::from("navmesh"), Json::from("paths")])),
            ("ortho", Json::obj([("height_m", Json::Num(16.0))])),
            ("eye", vec3([300.0, 30.0, 0.01])),
            ("target", vec3([300.0, 0.0, 0.0])),
            ("width", Json::Num(1200.0)),
            ("height", Json::Num(800.0)),
        ]),
    )?;
    save_frame(
        m,
        out,
        "features_link",
        Json::obj([
            ("overlays", Json::arr([Json::from("navmesh")])),
            ("eye", vec3([297.0, 5.0, -8.0])),
            ("target", vec3([300.0, 0.6, 0.0])),
            ("width", Json::Num(1200.0)),
            ("height", Json::Num(800.0)),
        ]),
    )?;
    save_frame(
        m,
        out,
        "features_tomb",
        Json::obj([
            ("overlays", Json::arr([Json::from("navmesh"), Json::from("paths")])),
            ("eye", vec3([303.0, 5.0, 7.0])),
            ("target", vec3([306.0, 0.0, 2.0])),
            ("width", Json::Num(1200.0)),
            ("height", Json::Num(800.0)),
        ]),
    )?;
    let nm = at(&shot, "overlays.navmesh.navmeshes")
        .and_then(Json::as_array)
        .and_then(|arr| arr.iter().find(|n| text(n, "path") == Some("/nav/gap")));
    let link_ok = nm.is_some_and(|n| {
        let links_arr = n.get("offmesh_links").and_then(Json::as_array);
        let areas_arr: Vec<&str> = n
            .get("areas")
            .and_then(Json::as_array)
            .map(|a| a.iter().filter_map(|x| text(x, "name")).collect())
            .unwrap_or_default();
        links_arr.is_some_and(|l| l.len() == 1 && flag(&l[0], "found") == Some(true))
            && areas_arr == ["water"]
    });
    t.check(link_ok, "the features capture lists the link (found) and the water area");

    Ok(Json::obj([
        ("link_path_m", Json::Num(num_f64(&p, "length").unwrap_or(0.0))),
        ("dry_path_m", Json::Num(num_f64(&dry, "length").unwrap_or(0.0))),
        ("jump_high_m", Json::Num((high * 1000.0).round() / 1000.0)),
        ("tomb_hull_points", c.get("points").cloned().unwrap_or(Json::Null)),
    ]))
}

struct RunOut {
    world_hash: String,
    physics_hash: String,
    nav_hash: String,
    summary: Json,
}

fn run_once(t: &mut Tally<'_>, m: &mut Mcp, out: &Path, label: &str) -> Result<RunOut, String> {
    t.cx.say(format!("[{label}]"));
    m.hello("nav-check", "lead", None)?;
    m.json("time_control", Json::obj([("action", Json::from("pause"))]))?;
    m.json("world_batch", Json::obj([("ops", courtyard_ops())]))?;
    m.json(
        "world_env",
        Json::obj([
            ("sun_direction", vec3([-0.4, -1.0, -0.3])),
            ("ambient_intensity", Json::Num(0.6)),
        ]),
    )?;
    locus(t, m)?;

    // The guard: a physics character; the navmesh matches it.
    m.json(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("group")),
            ("name", Json::from("guard")),
            ("position", vec3([-9.0, 0.92, -9.0])),
            (
                "collider",
                Json::obj([
                    ("shape", Json::from("capsule")),
                    ("radius", Json::Num(0.3)),
                    ("height", Json::Num(1.8)),
                ]),
            ),
            (
                "body",
                Json::obj([
                    ("kind", Json::from("kinematic")),
                    ("character", Json::Bool(true)),
                ]),
            ),
        ]),
    )?;
    m.json(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("cube")),
            ("name", Json::from("guard_body")),
            ("parent", Json::from("/guard")),
            ("scale", vec3([0.55, 1.8, 0.4])),
            ("color", Json::from("#3070d0")),
        ]),
    )?;
    m.json(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("cube")),
            ("name", Json::from("guard_visor")),
            ("parent", Json::from("/guard")),
            ("position", vec3([0.0, 0.6, 0.22])),
            ("scale", vec3([0.4, 0.15, 0.1])),
            ("color", Json::from("#ffffff")),
            ("emissive", Json::Num(1.5)),
        ]),
    )?;
    m.json(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("cube")),
            ("name", Json::from("thief")),
            ("position", vec3([9.0, 0.5, 9.0])),
            ("scale", vec3([0.45, 1.0, 0.45])),
            ("color", Json::from("#d04040")),
        ]),
    )?;

    t.cx.say("Navmesh");
    let build = build_all(m, Json::obj([("like", Json::from("/guard"))]))?;
    let tiles_x = num_u64(&build.raw, "tiles.0").unwrap_or(0);
    let tiles_y = num_u64(&build.raw, "tiles.1").unwrap_or(0);
    t.check(
        build.polygons > 0 && build.tiles_built == tiles_x * tiles_y,
        format!(
            "nav_build: {} polygons over {} tiles, built over {} ticks",
            build.polygons, build.tiles_built, build.ticks
        ),
    );
    let ar = num_f64(&build.raw, "settings.agent_radius").unwrap_or(-1.0);
    let ah = num_f64(&build.raw, "settings.agent_height").unwrap_or(-1.0);
    let ms_step = num_f64(&build.raw, "settings.max_step").unwrap_or(-1.0);
    t.check(
        (ar - 0.3).abs() < 1e-4 && (ah - 1.8).abs() < 1e-4 && (ms_step - 0.3).abs() < 1e-4,
        "nav_build like the guard: radius 0.3, height 1.8, step 0.3 (its capsule and controller)",
    );
    let again = m.json("nav_build", Json::obj([("like", Json::from("/guard"))]))?;
    t.check(
        flag(&again, "unchanged") == Some(true)
            && again.get("journal").is_none_or(Json::is_null),
        "nav_build with the same settings again changes nothing (no journal entry, no build work)",
    );

    // Hostile settings are refused, never a crash or a silent narrowing.
    for (key, val) in [("cell_size", 0.0), ("tile_cells", 200.0)] {
        let (err, out_j) = m.call_json(
            "nav_build",
            Json::obj([("name", Json::from("hostile")), (key, Json::Num(val))]),
        )?;
        let code = text(&out_j, "error");
        t.check(
            err && matches!(code, Some("invalid_value" | "budget")),
            format!("nav_build {{{key}: {val}}} is refused ({})", code.unwrap_or("?")),
        );
    }
    let (empty_err, _) = m.call_json(
        "world_place",
        Json::obj([
            (
                "spawn",
                Json::obj([("shape", Json::from("cube")), ("name", Json::from("ghost"))]),
            ),
            ("count", Json::Num(4.0)),
            ("dry_run", Json::Bool(true)),
            (
                "relations",
                Json::arr([
                    Json::obj([
                        ("rel", Json::from("inside")),
                        (
                            "region",
                            Json::obj([
                                ("min", vec3([-10.0, -1.0, -10.0])),
                                ("max", vec3([10.0, 3.0, 10.0])),
                            ]),
                        ),
                    ]),
                    Json::obj([
                        ("rel", Json::from("avoid")),
                        ("tag", Json::from("no_such_tag")),
                        ("distance", Json::Num(1.0)),
                    ]),
                ]),
            ),
        ]),
    )?;
    t.check(!empty_err, "world_place avoid {tag} with an empty tag set still places");

    // Timing: 50 queries (before the ones the overlay should show).
    let t0 = Instant::now();
    let mut qms = Vec::with_capacity(50);
    for i in 0..50usize {
        let fi = i as f64;
        let q = m.json(
            "nav_path",
            Json::obj([
                ("from", vec3([-10.0 + (0.3 * fi) % 8.0, 0.0, -10.0 + fi * 0.4])),
                ("to", vec3([10.0 - fi * 0.2, 0.0, 10.0 - fi * 0.3])),
            ]),
        )?;
        qms.push(num_f64(&q, "ms").unwrap_or(0.0));
    }
    let wall_per_call = t0.elapsed().as_secs_f64() * 1000.0 / 50.0;

    let p = m.json(
        "nav_path",
        Json::obj([
            ("from", vec3([-8.0, 0.0, -4.0])),
            ("to", vec3([8.0, 0.0, 4.0])),
        ]),
    )?;
    t.check(
        flag(&p, "complete") == Some(true),
        format!(
            "nav_path west room -> east room: complete ({})",
            text(&p, "status").unwrap_or("?")
        ),
    );
    let corners = read_corners(&p);
    let crossings = crossings_at_x0(&corners);
    t.check(
        crossings.len() == 1 && crossings[0].abs() < 0.9,
        format!("nav_path crosses the divider in the doorway (at z {crossings:?}; corners {corners:?})"),
    );
    let straight = (-8.0_f64 - 8.0).hypot(-4.0 - 4.0);
    let plen = num_f64(&p, "length").unwrap_or(0.0);
    t.check(
        plen > straight && plen < straight * 1.6,
        format!("nav_path length {plen} m (straight line {straight:.2})"),
    );
    let unreachable = m.json(
        "nav_path",
        Json::obj([
            ("from", vec3([-8.0, 0.0, -4.0])),
            ("to", vec3([0.0, 2.5, -6.6])),
        ]),
    )?;
    let uc = read_corners(&unreachable);
    let last_dist = uc.last().map_or(99.0, |c| dist_xz(*c, [0.0, 0.0, -6.6]));
    t.check(
        flag(&unreachable, "complete") == Some(false) && last_dist < 1.0,
        format!(
            "a goal on top of the divider (too narrow to stand on): {}, ends beside it",
            text(&unreachable, "status").unwrap_or("?")
        ),
    );

    // An edit: a crate in the doorway rebuilds only the tiles it touches, and paths change.
    let info0 = m.json("nav_info", empty_obj())?;
    let rebuilt0 = num_u64(&info0, "navmeshes.0.rebuilt_tiles").unwrap_or(0);
    m.json(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("cube")),
            ("name", Json::from("blocker")),
            ("position", vec3([0.0, 1.0, 0.0])),
            ("scale", vec3([0.6, 2.0, 2.6])),
            ("color", Json::from("#c03030")),
            ("collider", Json::obj([("shape", Json::from("box"))])),
        ]),
    )?;
    m.json(
        "time_control",
        Json::obj([("action", Json::from("step")), ("ticks", Json::Num(8.0))]),
    )?;
    let info1 = m.json("nav_info", empty_obj())?;
    let rebuilt1 = num_u64(&info1, "navmeshes.0.rebuilt_tiles").unwrap_or(0);
    let dirty1 = num_u64(&info1, "navmeshes.0.dirty_tiles").unwrap_or(1);
    let total_tiles = num_u64(&info1, "navmeshes.0.tiles.0").unwrap_or(0)
        * num_u64(&info1, "navmeshes.0.tiles.1").unwrap_or(0);
    let touched = rebuilt1.saturating_sub(rebuilt0);
    t.check(
        touched > 0 && touched < total_tiles && dirty1 == 0,
        format!("the blocker rebuilt {touched} of {total_tiles} tiles (dirty left: {dirty1})"),
    );
    let blocked = m.json(
        "nav_path",
        Json::obj([
            ("from", vec3([-8.0, 0.0, -4.0])),
            ("to", vec3([8.0, 0.0, 4.0])),
        ]),
    )?;
    t.check(
        flag(&blocked, "complete") == Some(false),
        format!(
            "with the doorway blocked the east room is unreachable ({})",
            text(&blocked, "status").unwrap_or("?")
        ),
    );
    m.json("world_delete", Json::obj([("path", Json::from("/blocker"))]))?;
    m.json(
        "time_control",
        Json::obj([("action", Json::from("step")), ("ticks", Json::Num(3.0))]),
    )?;
    let restored = m.json(
        "nav_path",
        Json::obj([
            ("from", vec3([-8.0, 0.0, -4.0])),
            ("to", vec3([8.0, 0.0, 4.0])),
        ]),
    )?;
    t.check(
        flag(&restored, "complete") == Some(true)
            && (num_f64(&restored, "length").unwrap_or(0.0) - plen).abs() < 1e-3,
        "removing it restores the same path",
    );

    // A beacon placed on the navmesh, reachable from the guard's room.
    let beacon = place(
        t,
        m,
        "beacon",
        Json::obj([
            (
                "spawn",
                Json::obj([
                    ("shape", Json::from("sphere")),
                    ("name", Json::from("beacon")),
                    ("scale", vec3([0.3, 0.3, 0.3])),
                    ("color", Json::from("#40e0ff")),
                    ("emissive", Json::Num(3.0)),
                ]),
            ),
            (
                "relations",
                Json::arr([
                    Json::obj([
                        ("rel", Json::from("inside")),
                        (
                            "region",
                            Json::obj([
                                ("min", vec3([2.0, 0.0, -6.0])),
                                ("max", vec3([11.0, 2.0, 6.0])),
                            ]),
                        ),
                    ]),
                    Json::obj([
                        ("rel", Json::from("on_navmesh")),
                        ("reachable_from", vec3([-9.0, 0.0, -9.0])),
                    ]),
                    Json::obj([
                        ("rel", Json::from("avoid")),
                        ("tag", Json::from("pillar")),
                        ("distance", Json::Num(1.5)),
                    ]),
                ]),
            ),
        ]),
    )?;
    t.check(
        beacon.as_ref().is_some_and(|v| flag(v, "satisfied") == Some(true)),
        "beacon: on the navmesh, reachable from the west room",
    );

    // Review regression: an unreachable spot (table top) is refused quickly.
    let t0 = Instant::now();
    let (u_err, unreach) = m.call_json(
        "world_place",
        Json::obj([
            (
                "spawn",
                Json::obj([
                    ("shape", Json::from("sphere")),
                    ("name", Json::from("orb")),
                    ("scale", vec3([0.2, 0.2, 0.2])),
                ]),
            ),
            ("count", Json::Num(4.0)),
            (
                "relations",
                Json::arr([
                    Json::obj([
                        ("rel", Json::from("on")),
                        ("target", Json::from("/table")),
                    ]),
                    Json::obj([
                        ("rel", Json::from("on_navmesh")),
                        ("reachable_from", vec3([-9.0, 0.0, -9.0])),
                    ]),
                ]),
            ),
        ]),
    )?;
    let took = t0.elapsed().as_secs_f64();
    let u_code = text(&unreach, "error");
    t.check(
        u_err && matches!(u_code, Some("unsatisfied" | "no_free_spot")) && took < 5.0,
        format!(
            "orbs on the table top, reachable from the west room: refused in {took:.2} s ({})",
            u_code.unwrap_or("?")
        ),
    );

    // AI: the guard patrols, the thief walks.
    t.cx.say("AI");
    let (bad_err, bad) = m.call_json(
        "ai_set",
        Json::obj([
            ("path", Json::from("/guard")),
            (
                "def",
                Json::obj([(
                    "root",
                    Json::obj([
                        ("do", Json::from("chace")),
                        ("target", Json::from("/thief")),
                    ]),
                )]),
            ),
        ]),
    )?;
    t.check(
        bad_err
            && text(&bad, "error") == Some("invalid_definition")
            && bad.to_string().contains("chase"),
        "ai_set refuses a typo with a diagnostic and a hint",
    );
    let chk = m.json("ai_check", Json::obj([("def", guard_mind())]))?;
    t.check(flag(&chk, "valid") == Some(true), "ai_check: the guard's mind is valid");
    m.json(
        "nav_agent",
        Json::obj([("path", Json::from("/guard")), ("speed", Json::Num(3.0))]),
    )?;
    m.json(
        "ai_set",
        Json::obj([("path", Json::from("/guard")), ("def", guard_mind())]),
    )?;
    m.json(
        "nav_agent",
        Json::obj([
            ("path", Json::from("/thief")),
            ("speed", Json::Num(1.4)),
            ("goal", vec3([9.0, 0.0, -9.0])),
        ]),
    )?;
    let mut seen = [false; 4];
    let mut track = Vec::with_capacity(40);
    for _ in 0..40 {
        m.json(
            "time_control",
            Json::obj([("action", Json::from("step")), ("ticks", Json::Num(15.0))]),
        )?;
        let g = entity_pos(m, "/guard")?;
        track.push(g);
        for (i, w) in WAYPOINTS.iter().enumerate() {
            if dist_xz(g, *w) < 0.8 {
                seen[i] = true;
            }
        }
    }
    let reached: Vec<usize> = seen
        .iter()
        .enumerate()
        .filter_map(|(i, &hit)| hit.then_some(i))
        .collect();
    t.check(
        reached.len() >= 3,
        format!("the guard patrolled: reached waypoints {reached:?}"),
    );
    t.check(
        track.iter().all(|g| g[0] < -0.2),
        "the guard stayed in its room while patrolling",
    );
    let st = m.json("ai_status", Json::obj([("path", Json::from("/guard"))]))?;
    let running: Vec<&str> = st
        .get("running")
        .and_then(Json::as_array)
        .map(|arr| arr.iter().filter_map(|r| text(r, "node")).collect())
        .unwrap_or_default();
    t.check(
        running.contains(&"patrol"),
        format!("ai_status: running {running:?}"),
    );
    let mid = save_frame(m, out, &format!("{label}_patrol_top"), top_view(&["navmesh", "paths"]))?;

    // The thief walks into the west room: the guard sees it and chases.
    m.json(
        "nav_agent",
        Json::obj([
            ("path", Json::from("/thief")),
            ("goal", vec3([-6.0, 0.0, 2.0])),
        ]),
    )?;
    let mut caught: Option<(usize, f64)> = None;
    for step in 0..60usize {
        m.json(
            "time_control",
            Json::obj([("action", Json::from("step")), ("ticks", Json::Num(10.0))]),
        )?;
        let g = entity_pos(m, "/guard")?;
        let th = entity_pos(m, "/thief")?;
        let d = dist_xz(g, th);
        if d <= 1.6 {
            caught = Some((step, d));
            break;
        }
    }
    let st = m.json("ai_status", Json::obj([("path", Json::from("/guard"))]))?;
    let trace = st
        .get("trace")
        .map(Json::to_string)
        .unwrap_or_else(|| "[]".to_owned());
    t.check(
        caught.is_some(),
        format!("the guard caught up with the thief ({caught:?})"),
    );
    t.check(
        trace.contains("do chase"),
        "ai_status's trace shows the chase starting",
    );
    t.check(
        flag(&st, "blackboard.alert") == Some(true),
        "the mind set alert on its blackboard",
    );
    save_frame(m, out, &format!("{label}_chase"), persp_view(&["navmesh", "paths"]))?;

    // Crowd crossing the east room both ways.
    t.cx.say("Crowd");
    let mut ops = vec![Json::obj([
        ("op", Json::from("spawn")),
        ("shape", Json::from("group")),
        ("name", Json::from("crowd")),
    ])];
    for i in 0..8usize {
        let z = -5.0 + (i / 2) as f64 * 2.4;
        let (x0, x1) = if i % 2 == 0 {
            (2.5, 10.5)
        } else {
            (10.5, 2.5)
        };
        ops.push(Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("cube")),
            ("parent", Json::from("/crowd")),
            ("name", Json::from(format!("walker{i}").as_str())),
            ("position", vec3([x0, 0.5, z])),
            ("scale", vec3([0.4, 1.0, 0.4])),
            ("color", Json::from("#e0a030")),
            (
                "props",
                Json::obj([(
                    "nav_agent",
                    Json::obj([("speed", Json::Num(2.0)), ("goal", vec3([x1, 0.0, z]))]),
                )]),
            ),
        ]));
    }
    m.json("world_batch", Json::obj([("ops", Json::arr(ops))]))?;
    let mut closest = 99.0f64;
    for _ in 0..30 {
        m.json(
            "time_control",
            Json::obj([("action", Json::from("step")), ("ticks", Json::Num(10.0))]),
        )?;
        let ws = m.json(
            "world_query",
            Json::obj([
                ("path_prefix", Json::from("/crowd")),
                ("fields", Json::arr([Json::from("path"), Json::from("position")])),
                ("limit", Json::Num(20.0)),
            ]),
        )?;
        let pts: Vec<[f64; 3]> = ws
            .get("items")
            .and_then(Json::as_array)
            .map(|arr| {
                arr.iter()
                    .filter(|w| text(w, "path") != Some("/crowd"))
                    .filter_map(|w| w.get("position").and_then(read_vec3))
                    .collect()
            })
            .unwrap_or_default();
        for i in 0..pts.len() {
            for j in (i + 1)..pts.len() {
                closest = closest.min(dist_xz(pts[i], pts[j]));
            }
        }
    }
    let agents_info = m.json(
        "nav_info",
        Json::obj([("agents", Json::Bool(true)), ("limit", Json::Num(64.0))]),
    )?;
    let walker_statuses: Vec<&str> = agents_info
        .get("agent_list")
        .and_then(Json::as_array)
        .map(|arr| {
            arr.iter()
                .filter(|a| text(a, "path").is_some_and(|p| p.starts_with("/crowd/")))
                .filter_map(|a| text(a, "status"))
                .collect()
        })
        .unwrap_or_default();
    let arrived = walker_statuses.iter().filter(|&&s| s == "arrived").count();
    t.check(
        arrived == 8,
        format!("crowd: {arrived} of 8 walkers arrived ({walker_statuses:?})"),
    );
    t.check(
        closest > 0.45,
        format!("crowd: walkers kept apart (closest {closest:.2} m; two radii 0.6)"),
    );

    let top = save_frame(m, out, &format!("{label}_top"), top_view(&["navmesh", "paths"]))?;
    let drawn_polys: u64 = at(&top, "overlays.navmesh.navmeshes")
        .and_then(Json::as_array)
        .map(|arr| arr.iter().filter_map(|n| num_u64(n, "drawn")).sum())
        .unwrap_or(0);
    let omitted = num_u64(&top, "overlays.navmesh.omitted_polygons").unwrap_or(1);
    t.check(
        drawn_polys > 0 && omitted == 0,
        format!("the top capture draws the navmesh ({drawn_polys} polygons)"),
    );
    let top_agents = at(&top, "overlays.paths.agents")
        .and_then(Json::as_array)
        .map_or(0, <[Json]>::len);
    t.check(
        top_agents >= 9,
        format!("the top capture draws the agents' paths ({top_agents} agents)"),
    );
    let mid_agents = at(&mid, "overlays.paths.agents")
        .and_then(Json::as_array)
        .map_or(0, <[Json]>::len);
    t.check(
        mid_agents >= 2,
        "the patrol capture draws the guard and the thief",
    );

    // Review regression: deleting a navmesh between ticks never takes the engine down.
    m.json("nav_build", Json::obj([("name", Json::from("temp"))]))?;
    let (err_del, refused) = m.call_json(
        "world_delete",
        Json::obj([("path", Json::from("/nav/temp"))]),
    )?;
    t.check(
        err_del && text(&refused, "error") == Some("reserved"),
        "world_delete on /nav is refused (reserved)",
    );
    m.json(
        "nav_build",
        Json::obj([("name", Json::from("temp")), ("remove", Json::Bool(true))]),
    )?;
    let _ = m.call_json(
        "nav_path",
        Json::obj([
            ("mesh", Json::from("temp")),
            ("from", vec3([-8.0, 0.0, -4.0])),
            ("to", vec3([8.0, 0.0, 4.0])),
        ]),
    )?;
    m.json(
        "time_control",
        Json::obj([("action", Json::from("step")), ("ticks", Json::Num(1.0))]),
    )?;
    let (err2, gone2) = m.call_json(
        "nav_path",
        Json::obj([
            ("mesh", Json::from("temp")),
            ("from", vec3([-8.0, 0.0, -4.0])),
            ("to", vec3([8.0, 0.0, 4.0])),
        ]),
    )?;
    let (info_err, _) = m.call_json("engine_info", empty_obj())?;
    t.check(
        !info_err && err2 && gone2.to_string().contains("no_navmesh"),
        "a deleted navmesh: queries answer from the last tick, then 'no_navmesh'; the engine lives",
    );

    let feats = features(t, m, out)?;

    // Save/load holds the clock while navmeshes rebuild; step waits or reports loading.
    m.json(
        "world_save",
        Json::obj([("name", Json::from("navload")), ("overwrite", Json::Bool(true))]),
    )?;
    let t_before =
        num_u64(&m.json("time_control", Json::obj([("action", Json::from("info"))]))?, "tick")
            .unwrap_or(0);
    m.json(
        "world_load",
        Json::obj([("name", Json::from("navload")), ("force", Json::Bool(true))]),
    )?;
    let (err_step, stepped) = m.call_json(
        "time_control",
        Json::obj([("action", Json::from("step")), ("ticks", Json::Num(3.0))]),
    )?;
    let stepped_ok = (!err_step && num_u64(&stepped, "tick") == Some(t_before + 3))
        || (err_step && text(&stepped, "error") == Some("loading"));
    t.check(
        stepped_ok,
        format!(
            "time_control step right after world_load: {} (from tick {t_before})",
            if !err_step {
                num_u64(&stepped, "tick").map_or_else(|| "?".to_owned(), |v| v.to_string())
            } else {
                text(&stepped, "error").unwrap_or("?").to_owned()
            }
        ),
    );
    t.check(
        flag(&m.json("nav_info", empty_obj())?, "loading") != Some(true),
        "the load finished",
    );

    // Determinism and journal.
    let hashes = m.json(
        "world_hash",
        Json::obj([("recent", Json::Num(1.0)), ("verify", Json::Bool(true))]),
    )?;
    t.check(
        flag(&hashes, "verify.matches") == Some(true),
        "the journal replays the world exactly (nav writes included)",
    );
    t.check(hashes.get("nav").is_some(), "world_hash reports the nav state hash");
    let info = m.json("nav_info", empty_obj())?;
    let perf = m.json("perf_frame", empty_obj())?;
    t.check(
        perf.get("nav").is_some_and(|v| !v.is_null()),
        "perf_frame has a nav section",
    );
    write_json(&out.join(format!("{label}_info.json")), &info)?;

    let world_hash = text(&hashes, "state_hash").unwrap_or("").to_owned();
    let physics_hash = text(&hashes, "physics.state_hash").unwrap_or("").to_owned();
    let nav_hash = text(&hashes, "nav.state_hash").unwrap_or("").to_owned();
    let path_ms_mean = qms.iter().sum::<f64>() / qms.len() as f64;
    let path_ms_max = qms.iter().copied().fold(0.0f64, f64::max);
    let summary = Json::obj([
        ("world_hash", Json::from(world_hash.as_str())),
        ("physics_hash", Json::from(physics_hash.as_str())),
        ("nav_hash", Json::from(nav_hash.as_str())),
        ("build_ms", Json::Num(build.ms)),
        ("polygons", Json::Num(build.polygons as f64)),
        (
            "tiles",
            build.raw.get("tiles").cloned().unwrap_or(Json::Null),
        ),
        ("path_ms_mean", Json::Num(path_ms_mean)),
        ("path_ms_max", Json::Num(path_ms_max)),
        ("path_call_ms", Json::Num(wall_per_call)),
        ("rebuild_tiles_for_blocker", Json::Num(touched as f64)),
        ("nav_tick_ms", info.get("tick_ms").cloned().unwrap_or(Json::Null)),
        ("features", feats),
    ]);
    Ok(RunOut {
        world_hash,
        physics_hash,
        nav_hash,
        summary,
    })
}

pub fn nav_check(cx: &mut Cx) -> Result<String, String> {
    let exe = exe_path("specula", false);
    if !exe.is_file() {
        return Err(format!("{} not found (cargo build -p specula)", exe.display()));
    }
    let out = cx.out.clone();
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    for i in 0..2usize {
        let wdir = out.join(format!("worlds{i}"));
        if wdir.exists() {
            remove_tree(&wdir)?;
        }
    }
    let caps_s = out.join("captures").to_string_lossy().into_owned();
    let assets_s = root()
        .join("games")
        .join("sepulcra")
        .join("assets")
        .to_string_lossy()
        .into_owned();
    let port = cx.port;
    let mut t = Tally::new(cx);
    let mut runs = Vec::with_capacity(2);
    for i in 0..2usize {
        let worlds_s = out.join(format!("worlds{i}")).to_string_lossy().into_owned();
        let label = format!("run{i}");
        let args = [
            "--adapter",
            "discrete",
            "--lead",
            "nav-check",
            "--captures",
            &caps_s,
            "--worlds",
            &worlds_s,
            "--assets",
            &assets_s,
            "--headless",
        ];
        let mut eng = ProcEngine::start(
            &exe,
            port + i as u64,
            &out.join(format!("engine{i}.log")),
            &args,
            &out,
        )?;
        let res = {
            let mut m = eng.mcp("nav-check")?;
            let r = run_once(&mut t, &mut m, &out, &label);
            m.close();
            r
        }?;
        let (_, log) = eng.stop()?;
        let errs = ProcEngine::validation_errors(&log);
        t.check(
            matches!(errs, Some(0) | None),
            format!("{label}: clean shutdown ({errs:?} validation errors)"),
        );
        runs.push(res);
    }
    let same = runs[0].world_hash == runs[1].world_hash
        && runs[0].physics_hash == runs[1].physics_hash
        && runs[0].nav_hash == runs[1].nav_hash;
    t.check(
        same,
        format!(
            "two runs end in the same world, physics and nav hashes ({} / {} / {})",
            runs[0].world_hash, runs[0].physics_hash, runs[0].nav_hash
        ),
    );
    let summary = Json::obj([
        (
            "runs",
            Json::arr(runs.iter().map(|r| r.summary.clone())),
        ),
        (
            "failures",
            Json::arr(t.fails.iter().map(|f| Json::from(f.as_str()))),
        ),
    ]);
    write_json(&out.join("summary.json"), &summary)?;
    t.finish("courtyard Locus, navmesh, AI, crowd, links/areas/colliders and determinism verified".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn angle_diff_wraps_shortest_way() {
        assert!((angle_diff_deg(1.0, 359.0) - 2.0).abs() < 1e-9);
        assert!((angle_diff_deg(359.0, 1.0) + 2.0).abs() < 1e-9);
        assert!((angle_diff_deg(90.0, -90.0).abs() - 180.0).abs() < 1e-9);
        assert!((angle_diff_deg(45.0, 45.0)).abs() < 1e-9);
    }

    #[test]
    fn crossings_interpolate_z_at_x_zero() {
        let pts = [[-4.0, 0.0, -2.0], [4.0, 0.0, 2.0], [8.0, 0.0, 6.0]];
        let xs = crossings_at_x0(&pts);
        assert_eq!(xs.len(), 1);
        assert!(xs[0].abs() < 1e-9);
        assert!(crossings_at_x0(&[[1.0, 0.0, 0.0], [5.0, 0.0, 2.0]]).is_empty());
    }

    #[test]
    fn courtyard_ops_and_guard_mind_are_well_formed() {
        let ops = courtyard_ops();
        let arr = ops.as_array().expect("ops array");
        assert_eq!(arr.len(), 8 + WAYPOINTS.len());
        assert_eq!(text(&arr[0], "name"), Some("floor"));
        assert_eq!(text(&arr[7], "name"), Some("patrol"));
        let mind = guard_mind();
        assert_eq!(text(&mind, "label"), Some("guard"));
        assert_eq!(text(&mind, "root.selector.0.label"), Some("pursue"));
        assert_eq!(text(&mind, "root.selector.1.label"), Some("patrol"));
        assert!((dist_xz([0.0, 99.0, 0.0], [3.0, -5.0, 4.0]) - 5.0).abs() < 1e-9);
    }
}
