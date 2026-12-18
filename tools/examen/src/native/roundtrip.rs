//! `world_roundtrip_check`: world files end to end, ported from `scripts/world_roundtrip.py`.
//!
//! Run 1 builds a nested hierarchy with `world_batch`, verifies atomic failure, versions,
//! queries, `world_save`, periodic autosave and shutdown autosave, captures a frame and lists
//! every entity page by page. Run 2 restarts on the same `--world`, confirms a rival engine is
//! refused (`world_locked`), checks `world_save` / `world_load` conflict guards, reloads `e2e`,
//! and asserts identical state hash, entity listings, sight subjects and PNG bytes.

use std::path::Path;
use std::process::Command;
use std::time::Duration;

use specula_core::Json;

use super::mcp::{exe_path, remove_tree, Mcp, ProcEngine, Tally};
use super::{at, text, Cx};
use crate::run::root;

/// Lists all entities using small pages (`limit: 4`) to exercise cursor pagination.
fn list_all(m: &mut Mcp) -> Result<(u64, Vec<Json>), String> {
    let mut items = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let mut pairs = vec![("limit", Json::Num(4.0))];
        if let Some(c) = &cursor {
            pairs.push(("cursor", Json::from(c.as_str())));
        }
        let page = m.json("world_list", Json::obj(pairs))?;
        if let Some(arr) = page.get("entities").and_then(Json::as_array) {
            items.extend_from_slice(arr);
        }
        let next = page
            .get("next_cursor")
            .and_then(Json::as_str)
            .map(str::to_owned);
        if next.is_none() {
            let total = page.get("total").and_then(Json::as_u64).unwrap_or(0);
            return Ok((total, items));
        }
        cursor = next;
    }
}

/// Builds the 13-entity test world batch ops.
pub fn build_ops() -> Json {
    let vase = [
        [0.0, 0.0],
        [0.12, 0.0],
        [0.16, 0.18],
        [0.07, 0.42],
        [0.09, 0.5],
    ];
    let mut ops = vec![
        Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("group")),
            ("path", Json::from("/slab")),
            ("position", Json::arr([0.1, 0.0, -0.2].into_iter().map(Json::Num))),
            ("rotation_deg", Json::arr([0.0, 12.5, 0.0].into_iter().map(Json::Num))),
        ]),
        Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("quad")),
            ("path", Json::from("/slab/floor")),
            ("scale", Json::arr([6.0, 1.0, 4.0].into_iter().map(Json::Num))),
            ("color", Json::from("#4a4f57")),
            ("tags", Json::arr([Json::from("ground")])),
            (
                "collider",
                Json::obj([
                    ("shape", Json::from("box")),
                    ("size", Json::arr([1.0, 0.01, 1.0].into_iter().map(Json::Num))),
                ]),
            ),
            ("body", Json::from("static")),
        ]),
        Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("group")),
            ("path", Json::from("/slab/stones")),
            ("position", Json::arr([-1.3, 0.0, 0.4].into_iter().map(Json::Num))),
        ]),
    ];
    for i in 0..4usize {
        let fi = i as f64;
        ops.push(Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("cube")),
            ("path", Json::from(format!("/slab/stones/ward_{i:02}").as_str())),
            (
                "position",
                Json::arr([fi * 0.7, 0.35 + fi / 30.0, -0.1 * fi].into_iter().map(Json::Num)),
            ),
            (
                "rotation_deg",
                Json::arr([0.0, 1.0 / 3.0 * fi * 10.0, 0.0].into_iter().map(Json::Num)),
            ),
            ("scale", Json::arr([0.3, 0.7, 0.3].into_iter().map(Json::Num))),
            (
                "color",
                Json::arr([0.31, 0.62 - fi * 0.05, 0.93].into_iter().map(Json::Num)),
            ),
            ("tags", Json::arr([Json::from("ward"), Json::from("stone")])),
            (
                "props",
                Json::obj([
                    ("hp", Json::Num((10 + i) as f64)),
                    ("rune", Json::from(format!("r{i}").as_str())),
                ]),
            ),
            ("collider", Json::obj([("shape", Json::from("box"))])),
            ("body", Json::obj([("kind", Json::from("static"))])),
        ]));
    }
    ops.extend([
        Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("group")),
            ("path", Json::from("/slab/lamp")),
            ("position", Json::arr([1.4, 0.0, 0.6].into_iter().map(Json::Num))),
        ]),
        Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("lathe")),
            ("path", Json::from("/slab/lamp/vase")),
            (
                "profile",
                Json::arr(vase.into_iter().map(|p| Json::arr([Json::Num(p[0]), Json::Num(p[1])]))),
            ),
            ("segments", Json::Num(28.0)),
            ("color", Json::from("#7a5a3a")),
            ("metallic", Json::Num(0.3)),
            ("roughness", Json::Num(0.35)),
            ("specular", Json::Num(1.2)),
        ]),
        Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("sphere")),
            ("path", Json::from("/slab/lamp/bulb")),
            ("position", Json::arr([0.0, 0.62, 0.0].into_iter().map(Json::Num))),
            ("scale", Json::Num(0.16)),
            ("color", Json::from("#ffcf7a")),
            ("emissive", Json::Num(3.0)),
            (
                "light",
                Json::obj([("intensity", Json::Num(1.6)), ("range", Json::Num(4.0))]),
            ),
        ]),
        Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("sphere")),
            ("path", Json::from("/slab/lamp/shade")),
            ("position", Json::arr([0.0, 0.62, 0.0].into_iter().map(Json::Num))),
            ("scale", Json::Num(0.3)),
            ("material", Json::from("glass")),
            ("color", Json::from("#d8e8ff")),
            ("opacity", Json::Num(0.2)),
        ]),
        Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("cube")),
            ("path", Json::from("/pawn")),
            ("position", Json::arr([2.2, 0.45, -1.1].into_iter().map(Json::Num))),
            ("scale", Json::arr([0.35, 0.9, 0.35].into_iter().map(Json::Num))),
            ("color", Json::from("#b03a2e")),
            ("tags", Json::arr([Json::from("unit")])),
            (
                "collider",
                Json::obj([
                    ("shape", Json::from("capsule")),
                    ("radius", Json::Num(0.2)),
                    ("height", Json::Num(0.9)),
                    ("layer", Json::from("units")),
                ]),
            ),
            (
                "body",
                Json::obj([("kind", Json::from("kinematic")), ("mass", Json::Num(70.0))]),
            ),
        ]),
        Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("model")),
            ("path", Json::from("/walker")),
            ("recipe", Json::from("games/sepulcra/assets/recipes/shambler.json")),
            ("position", Json::arr([-2.2, 0.0, -1.0].into_iter().map(Json::Num))),
            (
                "anim",
                Json::obj([("clip", Json::from("walk")), ("time_offset", Json::Num(0.3))]),
            ),
        ]),
        Json::obj([
            ("op", Json::from("set")),
            ("path", Json::from("/slab/stones/ward_03")),
            ("parent", Json::from("/slab")),
            ("rename", Json::from("ward_lonely")),
            ("add_tags", Json::arr([Json::from("moved")])),
        ]),
    ]);
    Json::Arr(ops)
}

fn world_files(world_dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(world_dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n != "board.json")
        .collect();
    names.sort();
    names
}

fn frame_args() -> Json {
    Json::obj([
        ("width", Json::Num(480.0)),
        ("height", Json::Num(270.0)),
        ("eye", Json::arr([6.5, 5.0, 8.0].into_iter().map(Json::Num))),
        ("target", Json::arr([0.0, 0.6, 0.0].into_iter().map(Json::Num))),
        ("time_s", Json::Num(2.5)),
    ])
}

pub fn roundtrip_check(cx: &mut Cx) -> Result<String, String> {
    let exe = exe_path("specula", false);
    if !exe.is_file() {
        return Err(format!("{} not found (cargo build -p specula)", exe.display()));
    }
    let out = cx.out.clone();
    if out.exists() {
        remove_tree(&out)?;
    }
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let port = cx.port;
    let worlds_dir = out.join("worlds");
    let worlds_s = worlds_dir.to_string_lossy().into_owned();
    let caps_s = out.join("captures").to_string_lossy().into_owned();
    let repo_root = root();
    let mut t = Tally::new(cx);

    let args = [
        "--settings",
        "off",
        "--headless",
        "--lead",
        "keeper",
        "--worlds",
        &worlds_s,
        "--world",
        "e2e",
        "--captures",
        &caps_s,
    ];

    // ---- Run 1: build, save, autosave, capture, clean shutdown ----
    let mut eng1 = ProcEngine::start(&exe, port, &out.join("engine_run1.log"), &args, &repo_root)?;
    let (info1, png1, packet1, total1, entities1) = {
        let mut m = eng1.mcp("roundtrip")?;
        let hello = m.hello("mason", "builder", None)?;
        t.check(
            text(&hello, "agent") == Some("mason") && text(&hello, "role") == Some("builder"),
            "agent_hello returns mason / builder",
        );
        let ops = build_ops();
        let ops_len = ops.as_array().map_or(0, <[Json]>::len) as u64;
        let result = m.json("world_batch", Json::obj([("ops", ops)]))?;
        t.check(
            result.get("applied").and_then(Json::as_u64) == Some(ops_len),
            format!("world_batch applied all {ops_len} ops"),
        );
        let last_op = result.get("results").and_then(Json::as_array).and_then(|a| a.last());
        t.check(
            last_op.is_some_and(|r| {
                text(r, "op") == Some("set")
                    && r.get("id").and_then(Json::as_u64) == Some(7)
                    && text(r, "path") == Some("/slab/ward_lonely")
                    && r.get("version").and_then(Json::as_u64) == Some(2)
            }),
            "world_batch reparent/rename result matches",
        );

        let err = m.refused(
            "world_batch",
            Json::obj([(
                "ops",
                Json::arr([
                    Json::obj([
                        ("op", Json::from("spawn")),
                        ("shape", Json::from("cube")),
                        ("path", Json::from("/ghost")),
                    ]),
                    Json::obj([
                        ("op", Json::from("delete")),
                        ("path", Json::from("/nowhere")),
                    ]),
                ]),
            )]),
        )?;
        t.check(
            text(&err, "error") == Some("batch_failed")
                && err.get("op_index").and_then(Json::as_u64) == Some(1)
                && text(&err, "cause.error") == Some("not_found"),
            "failed world_batch is atomic (batch_failed at op 1)",
        );
        let no_ghost = m.refused("world_delete", Json::obj([("path", Json::from("/ghost"))]))?;
        t.check(
            text(&no_ghost, "error") == Some("not_found"),
            "rolled-back /ghost does not exist",
        );

        let ward = m.json(
            "world_set",
            Json::obj([
                ("path", Json::from("/slab/stones/ward_01")),
                ("expect_version", Json::Num(1.0)),
                ("color", Json::from("#5b8fd6")),
            ]),
        )?;
        t.check(
            ward.get("version").and_then(Json::as_u64) == Some(2)
                && text(&ward, "modified_by") == Some("mason"),
            "world_set bumps version to 2 with attribution",
        );
        let stale = m.refused(
            "world_set",
            Json::obj([
                ("path", Json::from("/slab/stones/ward_01")),
                ("expect_version", Json::Num(1.0)),
                ("color", Json::from("#ff0000")),
            ]),
        )?;
        t.check(
            text(&stale, "error") == Some("stale_version")
                && text(&stale, "current.color") == Some("#5b8fd6"),
            "stale_version returns current state",
        );
        m.json(
            "world_env",
            Json::obj([
                ("sun_direction", Json::arr([0.3, 0.9, 0.4].into_iter().map(Json::Num))),
                ("ambient_intensity", Json::Num(0.3)),
                ("exposure", Json::Num(1.1)),
                ("tonemap", Json::Bool(true)),
                ("background", Json::from("#20242c")),
            ]),
        )?;
        std::thread::sleep(Duration::from_secs(1));
        let fade = m.json(
            "world_set",
            Json::obj([
                ("path", Json::from("/walker")),
                (
                    "anim",
                    Json::obj([
                        ("clip", Json::from("attack")),
                        ("crossfade", Json::Num(0.5)),
                    ]),
                ),
            ]),
        )?;
        t.check(
            at(&fade, "anim.start").and_then(Json::as_f64).unwrap_or(0.0) > 0.0
                && text(&fade, "anim.from.clip") == Some("walk"),
            "animation crossfade records world start time and source clip",
        );

        let q = m.json(
            "world_query",
            Json::obj([
                ("tags", Json::arr([Json::from("ward")])),
                (
                    "fields",
                    Json::arr([Json::from("path"), Json::from("version"), Json::from("props")]),
                ),
            ]),
        )?;
        let q_paths: Vec<&str> = q
            .get("items")
            .and_then(Json::as_array)
            .map(|a| a.iter().filter_map(|i| i.get("path").and_then(Json::as_str)).collect())
            .unwrap_or_default();
        t.check(
            q.get("total").and_then(Json::as_u64) == Some(4)
                && q_paths
                    == [
                        "/slab/stones/ward_00",
                        "/slab/stones/ward_01",
                        "/slab/stones/ward_02",
                        "/slab/ward_lonely",
                    ],
            "world_query by tag matches all four wards",
        );
        let rq = m.json(
            "world_query",
            Json::obj([(
                "region",
                Json::obj([
                    ("min", Json::arr([1.0, 0.2, -1.5].into_iter().map(Json::Num))),
                    ("max", Json::arr([3.0, 1.0, -0.8].into_iter().map(Json::Num))),
                ]),
            )]),
        )?;
        let r_paths: Vec<&str> = rq
            .get("items")
            .and_then(Json::as_array)
            .map(|a| a.iter().filter_map(|i| i.get("path").and_then(Json::as_str)).collect())
            .unwrap_or_default();
        let mut r_sorted = r_paths.clone();
        r_sorted.sort_unstable();
        t.check(
            r_paths.contains(&"/pawn")
                && !r_paths.contains(&"/slab/floor")
                && r_paths == r_sorted,
            "world_query by region is sorted and matches /pawn only",
        );

        let saved = m.json("world_save", Json::obj([] as [(&str, Json); 0]))?;
        t.check(
            text(&saved, "saved") == Some("e2e")
                && saved.get("entities").and_then(Json::as_u64) == Some(13),
            "world_save writes e2e with 13 entities",
        );

        // Periodic autosave check.
        m.json(
            "world_set",
            Json::obj([
                ("path", Json::from("/slab/stones/ward_00")),
                ("props", Json::obj([("hp", Json::Num(99.0))])),
            ]),
        )?;
        let mut unsaved = true;
        let mut last_err_none = true;
        for _ in 0..40 {
            let info = m.json("engine_info", Json::obj([] as [(&str, Json); 0]))?;
            unsaved = at(&info, "world.unsaved_changes")
                .and_then(Json::as_bool)
                .unwrap_or(true);
            last_err_none = at(&info, "world.last_autosave_error").is_some_and(Json::is_null);
            if !unsaved {
                break;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        t.check(!unsaved && last_err_none, "periodic autosave clears unsaved_changes with no error");
        let slab_files: Vec<String> = world_files(&worlds_dir.join("e2e"))
            .into_iter()
            .filter(|n| n.starts_with("slab."))
            .collect();
        t.check(
            slab_files == ["slab.2.json"],
            format!("autosave writes slab.2.json ({slab_files:?})"),
        );

        // Shutdown-autosave-only edit.
        m.json(
            "world_set",
            Json::obj([
                ("path", Json::from("/pawn")),
                ("rotation_deg", Json::arr([0.0, 33.3, 0.0].into_iter().map(Json::Num))),
            ]),
        )?;
        let info1 = m.json("engine_info", Json::obj([] as [(&str, Json); 0]))?;
        t.check(
            at(&info1, "world.unsaved_changes").and_then(Json::as_bool) == Some(true),
            "edit after autosave marks unsaved_changes",
        );
        let has_mason = info1
            .get("agents")
            .and_then(Json::as_array)
            .is_some_and(|a| {
                a.iter()
                    .any(|x| text(x, "name") == Some("mason") && text(x, "role") == Some("builder"))
            });
        t.check(has_mason, "engine_info lists mason as builder");
        let (png1, packet1) = m.frame_bytes(frame_args())?;
        let (total1, entities1) = list_all(&mut m)?;
        m.close();
        (info1, png1, packet1, total1, entities1)
    };
    let (code1, log1) = eng1.stop()?;
    let last1 = log1.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("");
    t.check(
        code1 == Some(0) && last1.contains("shut down"),
        format!("run 1 shut down cleanly (exit {code1:?})"),
    );
    let files1 = world_files(&worlds_dir.join("e2e"));
    let hash1 = text(&info1, "world.state_hash").unwrap_or("").to_owned();
    t.cx.say(format!("run 1: {total1} entities, state {hash1}, files {files1:?}"));
    t.check(
        files1 == ["slab.2.json", "world.json"],
        format!("shutdown autosave kept slab.2.json + world.json ({files1:?})"),
    );

    // ---- Run 2: restart, lock refusal, reload, byte-exact match ----
    let mut eng2 = ProcEngine::start(&exe, port, &out.join("engine_run2.log"), &args, &repo_root)?;
    let (info2, png2, png3, packet2, total2, entities2) = {
        let mut m = eng2.mcp("roundtrip")?;
        let info2 = m.json("engine_info", Json::obj([] as [(&str, Json); 0]))?;
        let rival = Command::new(&exe)
            .args([
                "--settings",
                "off",
                "--headless",
                "--port",
                &(port + 1).to_string(),
                "--worlds",
                &worlds_s,
                "--world",
                "e2e",
                "--captures",
                &caps_s,
            ])
            .output()
            .map_err(|e| format!("rival spawn: {e}"))?;
        let rival_err = String::from_utf8_lossy(&rival.stderr);
        t.check(
            !rival.status.success() && rival_err.contains("world_locked"),
            "a second engine on the same world is refused (world_locked)",
        );

        let (png2, packet2) = m.frame_bytes(frame_args())?;
        let (total2, entities2) = list_all(&mut m)?;
        m.hello("keeper", "lead", None)?;
        m.json("world_save", Json::obj([("name", Json::from("e2e_copy"))]))?;
        m.json("world_delete", Json::obj([("path", Json::from("/slab/lamp"))]))?;
        let (damaged, _) = m.frame_bytes(frame_args())?;
        t.check(damaged != png1, "deleting /slab/lamp changed the frame");

        let clash = m.refused("world_save", Json::obj([("name", Json::from("e2e"))]))?;
        t.check(
            text(&clash, "error") == Some("world_exists")
                && clash.get("entities").and_then(Json::as_u64) == Some(13),
            "world_save over existing world is refused (world_exists, 13)",
        );
        let refused = m.refused("world_load", Json::obj([("name", Json::from("e2e"))]))?;
        t.check(
            text(&refused, "error") == Some("unsaved_changes"),
            "world_load over unsaved changes is refused",
        );
        let reloaded = m.json(
            "world_load",
            Json::obj([("name", Json::from("e2e")), ("force", Json::Bool(true))]),
        )?;
        let (png3, _) = m.frame_bytes(frame_args())?;
        let hash2 = text(&info2, "world.state_hash").unwrap_or("");
        t.check(hash2 == hash1, format!("state hash matches across restart ({hash2} vs {hash1})"));
        t.check(
            text(&reloaded, "state_hash") == Some(hash1.as_str()),
            "world_load state hash matches run 1",
        );
        t.check(
            at(&info2, "world.unsaved_changes").and_then(Json::as_bool) == Some(false),
            "freshly loaded world has no unsaved changes",
        );
        t.check(
            (total2, &entities2) == (total1, &entities1),
            "entity listings match across restart",
        );
        t.check(
            packet2.get("subjects") == packet1.get("subjects"),
            "sight subjects match across restart",
        );
        t.check(
            png2 == png1 && png3 == png1,
            format!(
                "PNG bytes match across restart and reload ({} / {} / {} bytes)",
                png1.len(),
                png2.len(),
                png3.len()
            ),
        );
        m.close();
        (info2, png2, png3, packet2, total2, entities2)
    };
    let (code2, log2) = eng2.stop()?;
    let last2 = log2.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("");
    t.check(
        code2 == Some(0) && last2.contains("shut down"),
        format!("run 2 shut down cleanly (exit {code2:?})"),
    );
    let _ = std::fs::write(out.join("run1.png"), &png1);
    let _ = std::fs::write(out.join("run2.png"), &png2);
    let _ = (png3, entities2);
    t.cx.say(format!(
        "run 2: {total2} entities, state {}, {} subjects, PNG {} bytes",
        text(&info2, "world.state_hash").unwrap_or(""),
        packet2.get("subjects").and_then(Json::as_array).map_or(0, <[Json]>::len),
        png2.len()
    ));
    t.finish(format!(
        "world roundtrip IDENTICAL ({total2} entities, state {hash1}, {} PNG bytes)",
        png2.len()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_ops_constructs_expected_batch_shape() {
        let ops = build_ops();
        let arr = ops.as_array().unwrap();
        assert_eq!(arr.len(), 14);
        assert_eq!(text(&arr[0], "path"), Some("/slab"));
        assert_eq!(text(&arr[12], "shape"), Some("model"));
        assert_eq!(text(&arr[13], "rename"), Some("ward_lonely"));
    }

    #[test]
    fn world_files_hides_board_json_and_sorts() {
        let dir = std::env::temp_dir().join(format!("specula-rt-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        for f in ["world.json", "board.json", "slab.2.json"] {
            let _ = std::fs::write(dir.join(f), "{}");
        }
        assert_eq!(world_files(&dir), ["slab.2.json", "world.json"]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
