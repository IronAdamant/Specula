//! `review_queue_check`: live check of the review queue, critiques, three-way merges and task
//! planning (`docs/design/REVIEW.md`), ported from `scripts/review_check.py`.
//!
//! Verifies the review queue end to end, including real window approval clicks on `rv_approve`
//! via `specula_platform::probe::click`, initial focus on `rv_close`, and `F9` / `owner_closed`.

use std::path::Path;
use std::time::{Duration, Instant};

use specula_core::deflate::Level;
use specula_core::png;
use specula_core::Json;
use specula_platform::probe;

use super::mcp::{exe_path, remove_tree, Mcp, ProcEngine, Tally};
use super::{at, text, Cx};
use crate::run::root;

const RECIPES: &[&str] = &[
    "recipes/rune_pillar.json",
    "recipes/brazier_cairn.json",
    "recipes/graveyard_fence.json",
    "recipes/rune_column.json",
];

const PLAN_DOC: &str = "\
# Crypt

## Crypt props

- [ ] Stage the first crypt props #builder
- [ ] Stage the second crypt props #builder
- [ ] Stage the third crypt props #builder
- [ ] Review the crypt props #reviewer (after: stage the third)
  Approve good batches, reject with a note.
";

fn save_shot_png(window: probe::Outside, path: &Path) -> bool {
    let Ok(shot) = probe::shot(window) else {
        return false;
    };
    let rgba: Vec<u8> = shot
        .bgra
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| [p[2], p[1], p[0], 255])
        .collect();
    let encoded = png::encode_rgba8(shot.width, shot.height, &rgba, Level::Fast);
    if std::fs::write(path, encoded).is_err() {
        return false;
    }
    let mut colours = Vec::new();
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

fn wait_for<T>(timeout: Duration, mut pred: impl FnMut() -> Result<Option<T>, String>) -> Result<Option<T>, String> {
    let end = Instant::now() + timeout;
    while Instant::now() < end {
        if let Some(v) = pred()? {
            return Ok(Some(v));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok(None)
}

fn stage(m: &mut Mcp, name: &str, x0: f64, recipes: &[&str], scale: f64) -> Result<(), String> {
    m.json(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("group")),
            ("name", Json::from(name)),
            ("parent", Json::from("/staging")),
            ("position", Json::arr([x0, 0.0, 0.0].into_iter().map(Json::Num))),
            ("tags", Json::arr([Json::from("staging")])),
        ]),
    )?;
    for (i, r) in recipes.iter().enumerate() {
        m.json(
            "world_spawn",
            Json::obj([
                ("shape", Json::from("model")),
                ("recipe", Json::from(*r)),
                ("name", Json::from(format!("prop_{i}").as_str())),
                ("parent", Json::from(format!("/staging/{name}").as_str())),
                ("position", Json::arr([i as f64 * 3.0, 0.0, 0.0].into_iter().map(Json::Num))),
                ("scale", Json::arr([scale, scale, scale].into_iter().map(Json::Num))),
            ]),
        )?;
    }
    Ok(())
}

fn orbit(m: &mut Mcp, target: &str, out: &Path, label: &str) -> Result<(String, String), String> {
    let o = m.json(
        "sight_orbit",
        Json::obj([
            ("target", Json::from(target)),
            ("views", Json::Num(8.0)),
            ("elevation_deg", Json::Num(22.0)),
            ("tile_width", Json::Num(320.0)),
            ("tile_height", Json::Num(240.0)),
        ]),
    )?;
    let img = text(&o, "image.path").ok_or("sight_orbit missing image.path")?.to_owned();
    let pkt = text(&o, "image.packet_path").ok_or("sight_orbit missing image.packet_path")?.to_owned();
    let _ = std::fs::copy(&img, out.join(format!("{label}.png")));
    Ok((img, pkt))
}

fn extract_merge_args(j: &Json, path: &str) -> Option<Json> {
    at(j, path).cloned()
}

pub fn review_check(cx: &mut Cx) -> Result<String, String> {
    let exe = exe_path("specula", false);
    if !exe.is_file() {
        return Err(format!("{} not found (cargo build -p specula)", exe.display()));
    }
    let out = cx.out.clone();
    let worlds = out.join("worlds");
    if worlds.exists() {
        remove_tree(&worlds)?;
    }
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let assets_s = root().join("games/sepulcra/assets").to_string_lossy().into_owned();
    let caps_s = out.join("captures").to_string_lossy().into_owned();
    let worlds_s = worlds.to_string_lossy().into_owned();
    let port = cx.port;
    let mut t = Tally::new(cx);

    let (totals, audit_seq, audit_sub) = {
        let mut eng = ProcEngine::start(
            &exe,
            port,
            &out.join("engine.log"),
            &[
                "--adapter", "integrated", "--size", "1280x800",
                "--assets", &assets_s, "--captures", &caps_s,
                "--worlds", &worlds_s, "--world", "review_check",
                "--lead", "lead", "--reviewer", "reviewer",
            ],
            &root(),
        )?;
        let res = {
            let mut lead = eng.mcp("lead")?;
            let mut b1 = eng.mcp("builder-1")?;
            let mut b2 = eng.mcp("builder-2")?;
            let mut b3 = eng.mcp("builder-3")?;
            let mut rev = eng.mcp("reviewer")?;
            let mut sk = eng.mcp("skeptic")?;
            lead.hello("lead", "lead", None)?;
            b1.hello("builder-1", "builder", None)?;
            b2.hello("builder-2", "builder", None)?;
            b3.hello("builder-3", "builder", None)?;
            rev.hello("reviewer", "reviewer", None)?;
            sk.hello("skeptic", "sight-skeptic", None)?;

            let tools = lead.tools()?;
            let required = [
                "critique_add", "critique_list", "critique_update", "merge_suggest",
                "review_decide", "review_list", "review_screen", "review_submit",
                "task_plan", "task_progress",
            ];
            t.check(
                required.iter().all(|n| tools.iter().any(|x| x == n)),
                "review, critique, merge and plan tools are listed",
            );

            let dry = lead.json(
                "task_plan",
                Json::obj([
                    ("file", Json::from("docs/ROADMAP.md")),
                    ("section", Json::from("M4: asset studio, style and review")),
                    ("dry_run", Json::Bool(true)),
                ]),
            )?;
            t.check(
                dry.get("dry_run").and_then(Json::as_bool) == Some(true)
                    && dry.get("tasks").and_then(Json::as_array).is_some_and(|a| !a.is_empty()),
                "task_plan dry-runs ROADMAP M4 section",
            );

            let plan = lead.json(
                "task_plan",
                Json::obj([
                    ("text", Json::from(PLAN_DOC)),
                    ("section", Json::from("crypt props")),
                    ("assign", Json::from("by_role")),
                ]),
            )?;
            let pid = plan.get("plan").cloned().unwrap_or(Json::Null);
            let mut assignees: Vec<String> = plan
                .get("tasks")
                .and_then(Json::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|x| text(x, "assignee").map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            assignees.sort();
            t.check(
                assignees == ["builder-1", "builder-2", "builder-3", "reviewer"],
                format!("by_role assigns builders and reviewer ({assignees:?})"),
            );
            t.check(
                at(&plan, "tasks.3.after.0").and_then(Json::as_str) == Some("3"),
                "review task waits for third staging task",
            );

            for name in ["world", "staging"] {
                lead.json("world_spawn", Json::obj([("shape", Json::from("group")), ("name", Json::from(name))]))?;
            }
            lead.json(
                "world_spawn",
                Json::obj([
                    ("shape", Json::from("group")),
                    ("name", Json::from("props")),
                    ("parent", Json::from("/world")),
                ]),
            )?;

            let mut subs = [0u64; 4];
            let mut sheet_b1 = String::new();
            for (i, (m, name)) in [(&mut b1, "b1_props"), (&mut b2, "b2_props"), (&mut b3, "b3_props")].into_iter().enumerate() {
                let ready = m.json(
                    "task_list",
                    Json::obj([("ready_for_me", Json::Bool(true)), ("tag", Json::from("role:builder"))]),
                )?;
                let tasks = ready.get("tasks").and_then(Json::as_array).unwrap_or(&[]);
                t.check(tasks.len() == 1, format!("{name}: one builder task ready"));
                let tid = tasks.first().and_then(|x| x.get("id")).and_then(Json::as_u64).unwrap_or(0);
                m.json("task_take", Json::obj([("id", Json::Num(tid as f64))]))?;
                stage(m, name, i as f64 * 40.0, &RECIPES[i..i + 2], 1.0)?;
                let claim = m.json(
                    "claim_take",
                    Json::obj([
                        ("path", Json::from(format!("/staging/{name}").as_str())),
                        ("lease_s", Json::Num(300.0)),
                    ]),
                )?;
                let (png_p, pkt_p) = orbit(m, &format!("/staging/{name}"), &out, &format!("sheet_{name}"))?;
                if i == 0 {
                    sheet_b1 = png_p.clone();
                }
                let s = m.json(
                    "review_submit",
                    Json::obj([
                        ("title", Json::from(format!("Crypt props {}", i + 1).as_str())),
                        ("kind", Json::from("asset")),
                        ("batch", Json::from("crypt_props")),
                        ("summary", Json::from("Two Sepulcra props staged at T1.")),
                        ("paths", Json::arr([Json::from(format!("/staging/{name}").as_str())])),
                        ("promote", Json::obj([("to", Json::from("/world/props"))])),
                        (
                            "captures",
                            Json::arr([Json::obj([
                                ("path", Json::from(png_p.as_str())),
                                ("kind", Json::from("contact_sheet")),
                                ("packet", Json::from(pkt_p.as_str())),
                            ])]),
                        ),
                        (
                            "checks",
                            Json::arr([
                                Json::obj([
                                    ("kind", Json::from("style")),
                                    ("name", Json::from("style.toml budgets")),
                                    ("passed", Json::Bool(true)),
                                ]),
                                Json::obj([
                                    ("kind", Json::from("taste")),
                                    ("name", Json::from("silhouette_distinct")),
                                    ("passed", Json::Bool(i != 1)),
                                    ("severity", Json::from("warning")),
                                    ("metric", Json::from("silhouette_iou")),
                                    ("value", Json::Num(if i == 1 { 0.81 } else { 0.42 })),
                                    ("limit", Json::Num(0.75)),
                                ]),
                            ]),
                        ),
                    ]),
                )?;
                subs[i] = s.get("id").and_then(Json::as_u64).unwrap_or(0);
                t.check(
                    text(&s, "status") == Some("pending") && s.get("task").and_then(Json::as_u64) == Some(tid),
                    format!("{name}: submitted pending for task {tid}"),
                );
                if name != "b3_props" {
                    let cid = claim.get("id").cloned().unwrap_or(Json::Null);
                    m.json("claim_release", Json::obj([("id", cid)]))?;
                }
            }
            stage(&mut b2, "b2_extra", 140.0, &["recipes/sky_obelisk.json"], 4.0)?;
            let (epng, epkt) = orbit(&mut b2, "/staging/b2_extra", &out, "sheet_b2_extra")?;
            let extra = b2.json(
                "review_submit",
                Json::obj([
                    ("title", Json::from("Crypt obelisk")),
                    ("kind", Json::from("asset")),
                    ("paths", Json::arr([Json::from("/staging/b2_extra")])),
                    ("promote", Json::obj([("to", Json::from("/world/props"))])),
                    (
                        "captures",
                        Json::arr([Json::obj([
                            ("path", Json::from(epng.as_str())),
                            ("kind", Json::from("contact_sheet")),
                            ("packet", Json::from(epkt.as_str())),
                        ])]),
                    ),
                    (
                        "checks",
                        Json::arr([Json::obj([
                            ("kind", Json::from("style")),
                            ("name", Json::from("scale_range")),
                            ("passed", Json::Bool(false)),
                            ("metric", Json::from("height_m")),
                            ("value", Json::Num(24.0)),
                            ("limit", Json::Num(9.0)),
                        ])]),
                    ),
                ]),
            )?;
            subs[3] = extra.get("id").and_then(Json::as_u64).unwrap_or(0);

            let (be, bad) = b1.call_json(
                "review_submit",
                Json::obj([
                    ("title", Json::from("x")),
                    ("paths", Json::arr([Json::from("/staging/b1_props")])),
                    ("captures", Json::arr([Json::from("no_such.png")])),
                ]),
            )?;
            t.check(be && text(&bad, "error") == Some("capture_missing"), "missing capture refused");
            let lst = rev.json("review_list", Json::obj([("status", Json::from("pending"))]))?;
            t.check(
                lst.get("total").and_then(Json::as_u64) == Some(4)
                    && at(&lst, "pending_batches.crypt_props").and_then(Json::as_u64) == Some(3),
                "queue holds 4 pending, 3 in crypt_props",
            );
            let (ne, nd) = b1.call_json(
                "review_decide",
                Json::obj([
                    ("ids", Json::arr([Json::Num(subs[1] as f64)])),
                    ("verdict", Json::from("approve")),
                ]),
            )?;
            t.check(ne && text(&nd, "error") == Some("not_reviewer"), "builder can't decide");

            let crit = sk.json(
                "critique_add",
                Json::obj([(
                    "items",
                    Json::arr([
                        Json::obj([
                            ("text", Json::from("The brazier's rim reads flat against the slab at gameplay distance")),
                            ("severity", Json::from("warning")),
                            ("source", Json::from("sight-skeptic")),
                            ("capture", Json::from(sheet_b1.as_str())),
                            ("metric", Json::obj([("name", Json::from("rim_contrast")), ("value", Json::Num(0.08)), ("limit", Json::Num(0.15))])),
                            ("path", Json::from("/staging/b1_props")),
                            ("submission", Json::Num(subs[0] as f64)),
                        ]),
                        Json::obj([
                            ("text", Json::from("The obelisk is 24 m tall: three times the prop range")),
                            ("severity", Json::from("error")),
                            ("source", Json::from("sight-skeptic")),
                            ("submission", Json::Num(subs[3] as f64)),
                            ("path", Json::from("/staging/b2_extra")),
                        ]),
                    ]),
                )]),
            )?;
            let c1 = at(&crit, "added.0").and_then(Json::as_u64).unwrap_or(0);
            let c2 = at(&crit, "added.1").and_then(Json::as_u64).unwrap_or(0);

            let rej = rev.json(
                "review_decide",
                Json::obj([
                    ("ids", Json::arr([Json::Num(subs[3] as f64)])),
                    ("verdict", Json::from("reject")),
                    ("note", Json::from("Far too tall for a crypt prop; keep it under 9 m.")),
                ]),
            )?;
            let rework = at(&rej, "results.0.rework_task").and_then(Json::as_u64).unwrap_or(0);
            t.check(rej.get("decided").and_then(Json::as_u64) == Some(1) && rework > 0, "rejection posted rework task");
            let rtask = b2.json("task_get", Json::obj([("id", Json::Num(rework as f64))]))?;
            t.check(
                text(&rtask, "assignee") == Some("builder-2")
                    && rtask.get("tags").and_then(Json::as_array).is_some_and(|a| a.iter().any(|x| x.as_str() == Some("rework")))
                    && text(&rtask, "detail").is_some_and(|d| d.contains("Open critiques")),
                "rework task assigned to builder-2 with open critique",
            );

            let cu = rev.json(
                "critique_update",
                Json::obj([
                    ("id", Json::Num(c1 as f64)),
                    ("action", Json::from("to_task")),
                    ("assignee", Json::from("builder-1")),
                ]),
            )?;
            let ctask = at(&cu, "results.0.task").and_then(Json::as_u64).unwrap_or(0);
            b1.json("task_take", Json::obj([("id", Json::Num(ctask as f64))]))?;
            b1.json("task_done", Json::obj([("id", Json::Num(ctask as f64)), ("summary", Json::from("rim reads once lit"))]))?;
            let cl = sk.json("critique_list", Json::obj([("status", Json::from("resolved"))]))?;
            t.check(
                cl.get("critiques").and_then(Json::as_array).is_some_and(|a| a.iter().any(|c| c.get("id").and_then(Json::as_u64) == Some(c1))),
                "critique resolved when its task finished",
            );

            // Review screen (windowed).
            let st = lead.json("review_screen", Json::obj([("action", Json::from("show")), ("id", Json::Num(subs[0] as f64))]))?;
            t.check(
                st.get("open").and_then(Json::as_bool) == Some(true)
                    && st.get("shown").and_then(Json::as_u64) == Some(subs[0]),
                "lead opened submission b1 on review screen",
            );
            std::thread::sleep(Duration::from_millis(1500));
            let frame = lead.frame(Json::obj([
                ("width", Json::Num(1280.0)),
                ("height", Json::Num(800.0)),
                ("include_ui", Json::Bool(true)),
            ]))?;
            t.check(
                at(&frame, "id_buffer.ui_occluders").and_then(Json::as_u64).unwrap_or(0) >= 1,
                "review screen occludes the scene in sight packet",
            );
            if let Some(hwnd) = probe::window_of(eng.pid()) {
                t.check(save_shot_png(hwnd, &out.join("review_screen_window.png")), "real window shows review screen");
                let tree = lead.json(
                    "ui_tree",
                    Json::obj([
                        ("screen", Json::from("review")),
                        ("only", Json::from("interactive")),
                        ("limit", Json::Num(100.0)),
                    ]),
                )?;
                let widgets = tree.get("widgets").and_then(Json::as_array).unwrap_or(&[]);
                let is_focused = |id: &str| {
                    widgets
                        .iter()
                        .find(|w| text(w, "id") == Some(id))
                        .and_then(|w| w.get("focused"))
                        .and_then(Json::as_bool)
                        == Some(true)
                };
                t.check(
                    is_focused("rv_close") && !is_focused("rv_approve"),
                    "review screen opens with focus on Close, not Approve",
                );
                // Owner clicks Approve directly on the window (posted to hwnd, never moves cursor).
                let approve_rect = widgets
                    .iter()
                    .find(|w| text(w, "id") == Some("rv_approve"))
                    .and_then(|w| w.get("rect"))
                    .and_then(Json::as_array);
                if let Some(r) = approve_rect {
                    let cx_p = (r.first().and_then(Json::as_f64).unwrap_or(0.0)
                        + r.get(2).and_then(Json::as_f64).unwrap_or(0.0) / 2.0) as i32;
                    let cy_p = (r.get(1).and_then(Json::as_f64).unwrap_or(0.0)
                        + r.get(3).and_then(Json::as_f64).unwrap_or(0.0) / 2.0) as i32;
                    probe::click(hwnd, cx_p, cy_p);
                }
                let decided_b1 = wait_for(Duration::from_secs(5), || {
                    let s = rev.json("review_list", Json::obj([("id", Json::Num(subs[0] as f64))]))?;
                    Ok((text(&s, "status") != Some("pending")).then_some(s))
                })?;
                let s1 = decided_b1.unwrap_or(Json::Null);
                t.check(
                    text(&s1, "status") == Some("approved")
                        && text(&s1, "decision.by") == Some("window:owner"),
                    "owner click approved b1 as window:owner",
                );
                t.check(
                    at(&s1, "decision.promoted.moved").is_some(),
                    "window approval promoted b1 into /world/props",
                );
                // Hasty second Enter must decide nothing new.
                probe::key(hwnd, probe::ENTER, true);
                std::thread::sleep(Duration::from_millis(50));
                probe::key(hwnd, probe::ENTER, false);
                std::thread::sleep(Duration::from_millis(800));
                let s2_st = rev.json("review_list", Json::obj([("id", Json::Num(subs[1] as f64))]))?;
                t.check(text(&s2_st, "status") == Some("pending"), "hasty second Enter decides nothing new");
                // F9 toggles the review screen closed/open; agent can't reopen after owner closes.
                probe::key(hwnd, (0x78, 0x43), true);
                std::thread::sleep(Duration::from_millis(50));
                probe::key(hwnd, (0x78, 0x43), false);
                let closed = wait_for(Duration::from_secs(5), || {
                    let s = lead.json("review_screen", Json::obj([] as [(&str, Json); 0]))?;
                    Ok((s.get("open").and_then(Json::as_bool) == Some(false)).then_some(()))
                })?;
                t.check(closed.is_some(), "F9 closes review screen");
                let (oe, oerr) = lead.call_json("review_screen", Json::obj([("action", Json::from("open"))]))?;
                t.check(oe && text(&oerr, "error") == Some("owner_closed"), "agent can't reopen after owner closed");
                probe::key(hwnd, (0x78, 0x43), true);
                std::thread::sleep(Duration::from_millis(50));
                probe::key(hwnd, (0x78, 0x43), false);
                let reopened = wait_for(Duration::from_secs(5), || {
                    let s = lead.json("review_screen", Json::obj([] as [(&str, Json); 0]))?;
                    Ok((s.get("open").and_then(Json::as_bool) == Some(true)).then_some(()))
                })?;
                t.check(reopened.is_some(), "F9 opens review screen again");
                lead.json("review_screen", Json::obj([("action", Json::from("close"))]))?;
            } else {
                rev.json(
                    "review_decide",
                    Json::obj([
                        ("ids", Json::arr([Json::Num(subs[0] as f64)])),
                        ("verdict", Json::from("approve")),
                    ]),
                )?;
            }

            // Batch approval; b3 refused while claimed.
            let br = rev.json(
                "review_decide",
                Json::obj([
                    ("batch", Json::from("crypt_props")),
                    ("verdict", Json::from("approve")),
                    ("note", Json::from("On style; welcome to the crypt")),
                ]),
            )?;
            let berrs: Vec<&str> = br
                .get("results")
                .and_then(Json::as_array)
                .map(|a| a.iter().filter_map(|x| text(x, "error")).collect())
                .unwrap_or_default();
            t.check(
                br.get("decided").and_then(Json::as_u64) == Some(1) && berrs == ["claimed"],
                "batch promoted b2 and refused claimed b3",
            );
            b3.json("claim_release", Json::obj([("all", Json::Bool(true))]))?;
            let br3 = rev.json(
                "review_decide",
                Json::obj([
                    ("ids", Json::arr([Json::Num(subs[2] as f64)])),
                    ("verdict", Json::from("approve")),
                ]),
            )?;
            t.check(br3.get("decided").and_then(Json::as_u64) == Some(1), "b3 approved after claim release");

            let props = lead.json(
                "world_query",
                Json::obj([
                    ("path_prefix", Json::from("/world/props")),
                    ("fields", Json::arr([Json::from("path")])),
                    ("limit", Json::Num(100.0)),
                ]),
            )?;
            let mut moved: Vec<String> = props
                .get("items")
                .and_then(Json::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|p| text(p, "path")?.split('/').nth(3).map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            moved.sort();
            moved.dedup();
            t.check(moved == ["b1_props", "b2_props", "b3_props"], "approved work promoted into /world/props");

            // Reject with revert.
            let since = b3.json("world_hash", Json::obj([] as [(&str, Json); 0]))?.get("journal_last_id").and_then(Json::as_u64).unwrap_or(0);
            b3.json("world_spawn", Json::obj([("shape", Json::from("cube")), ("name", Json::from("junk")), ("parent", Json::from("/staging"))]))?;
            let junk = b3.json("review_submit", Json::obj([("title", Json::from("A junk cube")), ("journal_since", Json::Num(since as f64))]))?;
            t.check(junk.get("journal_entries").and_then(Json::as_u64) == Some(1), "journal_since covers submitter's entry");
            let junk_id = junk.get("id").and_then(Json::as_u64).unwrap_or(0);
            let rj = rev.json(
                "review_decide",
                Json::obj([
                    ("ids", Json::arr([Json::Num(junk_id as f64)])),
                    ("verdict", Json::from("reject")),
                    ("note", Json::from("Not wanted in the crypt")),
                    ("revert", Json::Bool(true)),
                ]),
            )?;
            let (ge, gerr) = lead.call_json("world_query", Json::obj([("path_prefix", Json::from("/staging/junk")), ("fields", Json::arr([Json::from("path")]))]))?;
            t.check(at(&rj, "results.0.reverted").is_some() && ge && text(&gerr, "error") == Some("not_found"), "reject with revert undoes entries");
            let (je, jerr) = b3.call_json("review_submit", Json::obj([("title", Json::from("Not mine")), ("journal", Json::arr([Json::Num(since as f64)]))]))?;
            t.check(je && matches!(text(&jerr, "error"), Some("not_your_entry" | "journal_not_found")), "can't submit another agent's journal entry");

            // Rework + stale refusal + supersede.
            b2.json("task_take", Json::obj([("id", Json::Num(rework as f64))]))?;
            let ex_items = b2.json("world_query", Json::obj([("path_prefix", Json::from("/staging/b2_extra")), ("fields", Json::arr([Json::from("path"), Json::from("shape")]))]))?;
            let mut first_model = String::new();
            for item in ex_items.get("items").and_then(Json::as_array).unwrap_or(&[]) {
                if text(item, "shape") == Some("model") {
                    let p = text(item, "path").unwrap_or("").to_owned();
                    if first_model.is_empty() {
                        first_model = p.clone();
                    }
                    b2.json("world_set", Json::obj([("path", Json::from(p.as_str())), ("scale", Json::arr([1.0, 1.0, 1.0].into_iter().map(Json::Num)))]))?;
                }
            }
            let (p2, _) = orbit(&mut b2, "/staging/b2_extra", &out, "sheet_b2_extra_v2")?;
            let v2 = b2.json(
                "review_submit",
                Json::obj([
                    ("title", Json::from("Crypt obelisk (rescaled)")),
                    ("kind", Json::from("asset")),
                    ("paths", Json::arr([Json::from("/staging/b2_extra")])),
                    ("promote", Json::obj([("to", Json::from("/world/props"))])),
                    ("supersedes", Json::Num(subs[3] as f64)),
                    ("captures", Json::arr([Json::obj([("path", Json::from(p2.as_str())), ("kind", Json::from("contact_sheet"))])])),
                ]),
            )?;
            let v2_id = v2.get("id").and_then(Json::as_u64).unwrap_or(0);
            b2.json("world_set", Json::obj([("path", Json::from(first_model.as_str())), ("position", Json::arr([0.0, 0.0, 0.5].into_iter().map(Json::Num)))]))?;
            let (se, st_err) = rev.call_json("review_decide", Json::obj([("ids", Json::arr([Json::Num(v2_id as f64)])), ("verdict", Json::from("approve"))]))?;
            t.check(se && text(&st_err, "error") == Some("stale_submission"), "stale work refused");
            let v3 = b2.json(
                "review_submit",
                Json::obj([
                    ("title", Json::from("Crypt obelisk (rescaled, nudged)")),
                    ("kind", Json::from("asset")),
                    ("paths", Json::arr([Json::from("/staging/b2_extra")])),
                    ("promote", Json::obj([("to", Json::from("/world/props"))])),
                    ("supersedes", Json::Num(v2_id as f64)),
                    ("captures", Json::arr([Json::obj([("path", Json::from(p2.as_str())), ("kind", Json::from("contact_sheet"))])])),
                ]),
            )?;
            let v3_id = v3.get("id").and_then(Json::as_u64).unwrap_or(0);
            t.check(text(&rev.json("review_list", Json::obj([("id", Json::Num(v2_id as f64))]))?, "status") == Some("withdrawn"), "superseding withdrew v2");
            let r3 = rev.json("review_decide", Json::obj([("ids", Json::arr([Json::Num(v3_id as f64)])), ("verdict", Json::from("approve"))]))?;
            t.check(r3.get("decided").and_then(Json::as_u64) == Some(1), "reworked obelisk approved");
            b2.json("task_done", Json::obj([("id", Json::Num(rework as f64)), ("summary", Json::from("rescaled and approved"))]))?;

            // Three-way merges (world_set, lex_edit, merge_suggest).
            let ent = "/world/props/b1_props";
            let bv = at(&b1.json("world_query", Json::obj([("path_prefix", Json::from(ent)), ("fields", Json::arr([Json::from("path"), Json::from("version")])), ("limit", Json::Num(1.0))]))?, "items.0.version").and_then(Json::as_u64).unwrap_or(0);
            b1.json("world_set", Json::obj([("path", Json::from(ent)), ("props", Json::obj([("stats", Json::obj([("hp", Json::Num(10.0)), ("speed", Json::Num(1.0))]))])), ("expect_version", Json::Num(bv as f64))]))?;
            let v = bv + 1;
            b3.json("world_set", Json::obj([("path", Json::from(ent)), ("props", Json::obj([("stats", Json::obj([("hp", Json::Num(14.0)), ("speed", Json::Num(1.0))]))])), ("expect_version", Json::Num(v as f64))]))?;
            let (_, stale_ws) = b1.call_json("world_set", Json::obj([("path", Json::from(ent)), ("props", Json::obj([("stats", Json::obj([("hp", Json::Num(10.0)), ("speed", Json::Num(2.0))]))])), ("expect_version", Json::Num(v as f64))]))?;
            t.check(text(&stale_ws, "error") == Some("stale_version") && at(&stale_ws, "conflict.merge.clean").and_then(Json::as_bool) == Some(true), "stale world_set offers clean merge");
            if let Some(args) = extract_merge_args(&stale_ws, "conflict.merge.apply.args") {
                b1.json("world_set", args)?;
            }
            let stats = at(&b1.json("world_query", Json::obj([("path_prefix", Json::from(ent)), ("fields", Json::arr([Json::from("path"), Json::from("props")])), ("limit", Json::Num(1.0))]))?, "items.0.props.stats").cloned().unwrap_or(Json::Null);
            t.check(at(&stats, "hp").and_then(Json::as_u64) == Some(14) && at(&stats, "speed").and_then(Json::as_u64) == Some(2), "accepted world merge keeps both edits");

            lead.json("lex_edit", Json::obj([("set", Json::from("crypt_rules")), ("tick_hz", Json::Num(30.0)), ("ops", Json::arr([Json::obj([("op", Json::from("put")), ("id", Json::from("dust")), ("item", Json::obj([("kind", Json::from("resource")), ("start", Json::Num(5.0))]))])]))]))?;
            b1.json("lex_edit", Json::obj([("set", Json::from("crypt_rules")), ("ops", Json::arr([Json::obj([("op", Json::from("patch")), ("id", Json::from("dust")), ("set", Json::obj([("start", Json::Num(8.0))])), ("expect_version", Json::Num(1.0))])]))]))?;
            let (_, lx) = b2.call_json("lex_edit", Json::obj([("set", Json::from("crypt_rules")), ("ops", Json::arr([Json::obj([("op", Json::from("patch")), ("id", Json::from("dust")), ("set", Json::obj([("notes", Json::from("crypt dust"))])), ("expect_version", Json::Num(1.0))])]))]))?;
            t.check(text(&lx, "error") == Some("version_conflict") && at(&lx, "merge.clean").and_then(Json::as_bool) == Some(true), "stale lex_edit offers clean merge");
            if let Some(args) = extract_merge_args(&lx, "merge.apply.args") {
                b2.json("lex_edit", args)?;
            }
            let dust = at(&b2.json("lex_get", Json::obj([("set", Json::from("crypt_rules")), ("ids", Json::arr([Json::from("dust")]))]))?, "items.0.item").cloned().unwrap_or(Json::Null);
            t.check(at(&dust, "start").and_then(Json::as_u64) == Some(8) && text(&dust, "notes") == Some("crypt dust"), "accepted Lex merge keeps both edits");

            let recipe_txt = std::fs::read_to_string(root().join("games/sepulcra/assets/recipes/rune_pillar.json")).map_err(|e| e.to_string())?;
            let recipe = Json::parse(&recipe_txt).map_err(|e| e.to_string())?;
            let mut theirs = recipe.clone();
            let mut yours = recipe.clone();
            let next_seed = recipe.get("seed").and_then(Json::as_u64).unwrap_or(0) + 1;
            theirs.set("seed", Json::Num(next_seed as f64));
            yours.set("description", Json::from("Rune pillar, crypt variant"));
            let ms = b1.json("merge_suggest", Json::obj([("kind", Json::from("recipe")), ("base", recipe), ("theirs", theirs), ("yours", yours)]))?;
            t.check(
                ms.get("clean").and_then(Json::as_bool) == Some(true)
                    && at(&ms, "merged.seed").and_then(Json::as_u64) == Some(next_seed)
                    && text(&ms, "merged.description") == Some("Rune pillar, crypt variant"),
                "merge_suggest merges recipe cleanly",
            );

            // Complete plan.
            for m in [&mut b1, &mut b2, &mut b3] {
                let mine = m.json("task_list", Json::obj([("mine", Json::Bool(true)), ("status", Json::from("taken"))]))?;
                for tk in mine.get("tasks").and_then(Json::as_array).unwrap_or(&[]) {
                    if let Some(id) = tk.get("id").and_then(Json::as_u64) {
                        m.json("task_done", Json::obj([("id", Json::Num(id as f64)), ("summary", Json::from("staged and approved"))]))?;
                    }
                }
            }
            let rt = rev.json("task_list", Json::obj([("ready_for_me", Json::Bool(true)), ("tag", Json::from("role:reviewer"))]))?;
            let rt_tasks = rt.get("tasks").and_then(Json::as_array).unwrap_or(&[]);
            t.check(rt_tasks.len() == 1, "review task ready once staging finished");
            if let Some(id) = rt_tasks.first().and_then(|x| x.get("id")).and_then(Json::as_u64) {
                rev.json("task_take", Json::obj([("id", Json::Num(id as f64))]))?;
                rev.json("task_done", Json::obj([("id", Json::Num(id as f64)), ("summary", Json::from("approved 4, rejected 1"))]))?;
            }
            rev.json("critique_update", Json::obj([("id", Json::Num(c2 as f64)), ("action", Json::from("resolve")), ("note", Json::from("rescaled to 6 m"))]))?;
            let prog = lead.json("task_progress", Json::obj([("plan", pid), ("response_format", Json::from("detailed"))]))?;
            t.check(
                prog.get("complete").and_then(Json::as_bool) == Some(true)
                    && at(&prog, "review.approved").and_then(Json::as_u64).unwrap_or(0) >= 3
                    && at(&prog, "review.pending").and_then(Json::as_u64) == Some(0),
                "task_progress reports plan complete",
            );

            // Save queue + audit earlier-run journal seq refusal.
            let audit_seq = b1
                .json("world_spawn", Json::obj([("shape", Json::from("cube")), ("name", Json::from("audit_box")), ("position", Json::arr([40.0, 0.0, 40.0].into_iter().map(Json::Num)))]))?
                .get("journal")
                .and_then(Json::as_u64)
                .unwrap_or(0);
            let audit_sub = b1
                .json("review_submit", Json::obj([("title", Json::from("audit box")), ("kind", Json::from("changes")), ("journal", Json::arr([Json::Num(audit_seq as f64)]))]))?
                .get("id")
                .and_then(Json::as_u64)
                .unwrap_or(0);
            lead.json("world_save", Json::obj([] as [(&str, Json); 0]))?;
            let wdir = worlds.join("review_check");
            t.check(wdir.join("review.json").exists() && wdir.join("board.json").exists(), "review.json saved beside board.json");
            let totals = (
                rev.json("review_list", Json::obj([] as [(&str, Json); 0]))?.get("total").and_then(Json::as_u64).unwrap_or(0),
                rev.json("critique_list", Json::obj([] as [(&str, Json); 0]))?.get("total").and_then(Json::as_u64).unwrap_or(0),
            );
            for mut m in [lead, b1, b2, b3, rev, sk] {
                m.close();
            }
            (totals, audit_seq, audit_sub)
        };
        let (code, _) = eng.stop()?;
        t.check(code == Some(0), format!("review engine exited cleanly ({code:?})"));
        res
    };

    // Reload queue in a fresh headless engine and verify earlier-run journal refs are refused.
    let mut eng2 = ProcEngine::start(
        &exe,
        port,
        &out.join("engine_reload.log"),
        &[
            "--headless", "--worlds", &worlds_s, "--world", "review_check",
            "--captures", &caps_s, "--reviewer", "reviewer",
        ],
        &root(),
    )?;
    {
        let mut m = eng2.mcp("reader")?;
        let back = (
            m.json("review_list", Json::obj([] as [(&str, Json); 0]))?.get("total").and_then(Json::as_u64).unwrap_or(0),
            m.json("critique_list", Json::obj([] as [(&str, Json); 0]))?.get("total").and_then(Json::as_u64).unwrap_or(0),
        );
        t.check(back == totals, format!("queue and critiques restored ({back:?} == {totals:?})"));
        m.hello("bob", "builder", None)?;
        let mut made = 0u64;
        while made < 600 {
            let sp = m.json(
                "world_spawn",
                Json::obj([
                    ("shape", Json::from("cube")),
                    ("name", Json::from(format!("bob_{made}").as_str())),
                    ("position", Json::arr([(made % 30) as f64, 0.0, -5.0 - (made / 30) as f64].into_iter().map(Json::Num))),
                ]),
            )?;
            made += 1;
            if sp.get("journal").and_then(Json::as_u64).unwrap_or(0) >= audit_seq {
                break;
            }
        }
        let item = m.json("review_list", Json::obj([("id", Json::Num(audit_sub as f64))]))?;
        t.check(
            text(&item, "journal_stale").is_some_and(|s| s.contains("earlier run")),
            "review_list flags earlier-run journal refs",
        );
        let mut r = eng2.mcp("reviewer")?;
        r.hello("reviewer", "reviewer", None)?;
        let (_, rej) = r.call_json(
            "review_decide",
            Json::obj([
                ("ids", Json::arr([Json::Num(audit_sub as f64)])),
                ("verdict", Json::from("reject")),
                ("note", Json::from("audit probe")),
                ("revert", Json::Bool(true)),
            ]),
        )?;
        let codes: Vec<&str> = rej
            .get("results")
            .and_then(Json::as_array)
            .map(|a| a.iter().filter_map(|x| text(x, "error")).collect())
            .unwrap_or_default();
        t.check(codes == ["journal_from_earlier_run"], "revert of earlier run refused");
        let bobs = m
            .json("world_query", Json::obj([("created_by", Json::from("bob")), ("fields", Json::arr([Json::from("path")])), ("limit", Json::Num(10.0))]))?
            .get("total")
            .and_then(Json::as_u64);
        let boxes = m
            .json("world_query", Json::obj([("path_prefix", Json::from("/audit_box")), ("fields", Json::arr([Json::from("path")])), ("limit", Json::Num(10.0))]))?
            .get("total")
            .and_then(Json::as_u64);
        t.check(bobs == Some(made) && boxes == Some(1), "nothing undone by refused revert");
        let ok_rej = r.json(
            "review_decide",
            Json::obj([
                ("ids", Json::arr([Json::Num(audit_sub as f64)])),
                ("verdict", Json::from("reject")),
                ("note", Json::from("revert by hand")),
            ]),
        )?;
        t.check(ok_rej.get("decided").and_then(Json::as_u64) == Some(1), "reject without revert works");
        r.close();
        m.close();
    }
    let _ = eng2.stop()?;
    t.finish("review queue, critiques, three-way merges, plans and reload safety verified".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_doc_contains_expected_builder_and_reviewer_steps() {
        assert_eq!(PLAN_DOC.matches("#builder").count(), 3);
        assert_eq!(PLAN_DOC.matches("#reviewer").count(), 1);
        assert!(PLAN_DOC.contains("(after: stage the third)"));
    }
}
