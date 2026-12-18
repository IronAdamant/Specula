//! `tool_scope_check`: live check of scoped tool lists, kits, `list_changed` SSE, lead caps and
//! `tools_request` (`docs/design/TOOLS.md`), ported from `scripts/toolscope_check.py`.
//!
//! Writes `<out>/<YYYYMMDD>-toolscope.json` (`schema: "specula.toolscope/v1"`) with the measured
//! `tools/list` byte sizes and call timings.

use std::collections::BTreeSet;
use std::time::Instant;

use specula_core::Json;

use super::mcp::{exe_path, raw_post, sse_messages, url_for, Mcp, ProcEngine, Tally};
use super::{at, text, Cx};
use crate::run::root;

const CORE_TOOLS: &[&str] = &[
    "agent_hello",
    "tools_catalog",
    "tools_activate",
    "tools_deactivate",
    "tools_invoke",
    "tools_request",
];

fn listed(m: &mut Mcp) -> Result<Vec<String>, String> {
    m.tools()
}

fn list_bytes(m: &mut Mcp) -> Result<usize, String> {
    let res = m.request("tools/list", Json::obj([] as [(&str, Json); 0]))?;
    Ok(res.to_string().len())
}

fn is_core_set(names: &[String]) -> bool {
    let got: BTreeSet<&str> = names.iter().map(String::as_str).collect();
    let want: BTreeSet<&str> = CORE_TOOLS.iter().copied().collect();
    got == want
}

fn json_len(j: &Json) -> usize {
    j.to_string().len()
}

fn median(mut xs: Vec<usize>) -> usize {
    if xs.is_empty() {
        return 0;
    }
    xs.sort_unstable();
    xs[xs.len() / 2]
}

fn family_tool_count(cat: &Json) -> usize {
    cat.get("families")
        .and_then(Json::as_object)
        .map(|fams| {
            fams.iter()
                .map(|(_, f)| {
                    f.get("tools")
                        .and_then(Json::as_object)
                        .map_or(0, <[(String, Json)]>::len)
                })
                .sum()
        })
        .unwrap_or(0)
}

pub fn tool_scope_check(cx: &mut Cx) -> Result<String, String> {
    let exe = exe_path("sepulcra", false);
    if !exe.is_file() {
        return Err(format!(
            "{} not found (cargo build -p sepulcra-app)",
            exe.display()
        ));
    }
    let out = cx.out.clone();
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let port = cx.port;
    let url = url_for(port);
    let caps_s = out.join("captures").to_string_lossy().into_owned();
    let mut sizes = Vec::<(String, Json)>::new();
    let mut timing = Vec::<(String, Json)>::new();
    let mut t = Tally::new(cx);

    let mut eng = ProcEngine::start(
        &exe,
        port,
        &out.join("engine.log"),
        &["--headless", "--lead", "lead-1", "--captures", &caps_s],
        &root(),
    )?;
    {
        // ---- connect-time scopes ----
        let mut bare = Mcp::connect(&url, "toolscope-bare", true, None)?;
        let core = listed(&mut bare)?;
        t.check(
            is_core_set(&core),
            format!("a client that says nothing lists the core only ({} tools)", core.len()),
        );
        sizes.push((
            "core".to_owned(),
            Json::obj([
                ("tools", Json::Num(core.len() as f64)),
                ("bytes", Json::Num(list_bytes(&mut bare)? as f64)),
            ]),
        ));
        let core_bytes = sizes[0].1.get("bytes").and_then(Json::as_u64).unwrap_or(0) as usize;

        let mut full = Mcp::connect(&url, "toolscope-all", true, Some("all"))?;
        let everything = listed(&mut full)?;
        let all_bytes = list_bytes(&mut full)?;
        sizes.push((
            "all".to_owned(),
            Json::obj([
                ("tools", Json::Num(everything.len() as f64)),
                ("bytes", Json::Num(all_bytes as f64)),
            ]),
        ));
        t.check(
            everything.len() > 140,
            format!("?tools=all lists every tool ({})", everything.len()),
        );

        let mut mixed = Mcp::connect(
            &format!("{url}?tools=world,sight,anim_check"),
            "toolscope-mixed",
            true,
            None,
        )?;
        let mnames = listed(&mut mixed)?;
        t.check(
            mnames.iter().any(|n| n == "world_spawn")
                && mnames.iter().any(|n| n == "camera_set")
                && mnames.iter().any(|n| n == "anim_check")
                && !mnames.iter().any(|n| n == "lex_edit"),
            format!("?tools=world,sight,anim_check lists those ({})", mnames.len()),
        );

        let bad_init = raw_post(
            &format!("{url}?tools=wrld"),
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25"}}"#,
            None,
            "application/json, text/event-stream",
        )?;
        t.check(
            bad_init.session.is_none() && bad_init.body.contains("did you mean 'world'"),
            "a mistyped ?tools refuses the initialize, with a suggestion",
        );

        let mut catalog = Mcp::connect(&url, "toolscope-roles", true, Some("all"))?;
        let (_, roles) = catalog.call_json("tools_catalog", Json::obj([("roles", Json::Bool(true))]))?;
        let mut builder_bytes = 0usize;
        if let Some(role_objs) = roles.get("roles").and_then(Json::as_object) {
            for (name, _) in role_objs {
                let mut r = Mcp::connect(&format!("{url}?role={name}"), &format!("toolscope-role-{name}"), true, None)?;
                let n = listed(&mut r)?.len();
                let b = list_bytes(&mut r)?;
                r.close();
                if name == "builder" {
                    builder_bytes = b;
                }
                sizes.push((
                    format!("role {name}"),
                    Json::obj([
                        ("tools", Json::Num(n as f64)),
                        ("bytes", Json::Num(b as f64)),
                    ]),
                ));
            }
        }

        // ---- kits by job ----
        let (k_err, kits) = catalog.call_json("tools_catalog", Json::obj([("kits", Json::Bool(true))]))?;
        let kit_bytes = json_len(&kits);
        let kit_map = kits.get("kits").and_then(Json::as_object).unwrap_or(&[]);
        t.check(
            !k_err && kit_map.len() >= 20 && kits.get("families").is_none(),
            format!(
                "tools_catalog {{kits: true}} lists the kits and nothing else ({} kits, {kit_bytes} bytes)",
                kit_map.len()
            ),
        );
        sizes.push((
            "tools_catalog {kits}".to_owned(),
            Json::obj([("bytes", Json::Num(kit_bytes as f64))]),
        ));
        let mut kit_sizes = Vec::new();
        for (name, k) in kit_map {
            let mut r = Mcp::connect(
                &format!("{url}?tools=kit:{name}"),
                &format!("toolscope-kit-{name}"),
                true,
                None,
            )?;
            let names = listed(&mut r)?;
            let b = list_bytes(&mut r)?;
            r.close();
            sizes.push((
                format!("kit {name}"),
                Json::obj([
                    ("tools", Json::Num(names.len() as f64)),
                    ("bytes", Json::Num(b as f64)),
                ]),
            ));
            kit_sizes.push(b);
            let cat_bytes = k.get("list_bytes").and_then(Json::as_u64).unwrap_or(0) as usize;
            let all_present = k
                .get("tools")
                .and_then(Json::as_array)
                .is_some_and(|arr| {
                    arr.iter()
                        .filter_map(Json::as_str)
                        .filter(|t| *t != "game")
                        .all(|t| names.iter().any(|n| n == t))
                });
            if !all_present || b.abs_diff(cat_bytes) as f64 > 0.03 * b as f64 {
                t.check(
                    false,
                    format!(
                        "kit {name} lists its tools at the size the catalog says ({} tools, {b} bytes; catalog {cat_bytes})",
                        names.len()
                    ),
                );
            }
        }
        let med_kit = median(kit_sizes);
        t.check(
            med_kit * 4 < builder_bytes,
            format!("the median kit lists under a quarter of the builder role ({med_kit} against {builder_bytes} bytes)"),
        );
        sizes.push((
            "kits median".to_owned(),
            Json::obj([("bytes", Json::Num(med_kit as f64))]),
        ));

        let (o_err, one) = catalog.call_json("tools_catalog", Json::obj([("kit", Json::from("make_menu"))]))?;
        let kit = one.get("kit");
        let ui_tags: Vec<&str> = kit
            .and_then(|k| at(k, "tools.ui_check.tags"))
            .and_then(Json::as_array)
            .map(|a| a.iter().filter_map(Json::as_str).collect())
            .unwrap_or_default();
        t.check(
            !o_err
                && kit.and_then(|k| k.get("steps")).is_some()
                && kit.and_then(|k| text(k, "done")).is_some_and(|s| s.contains("ui_check"))
                && ui_tags == ["reads", "checks"]
                && kit.and_then(|k| at(k, "more.l10n_check")).is_some(),
            format!(
                "tools_catalog {{kit: make_menu}} gives its tools, tags, more, steps and done ({} bytes)",
                json_len(&one)
            ),
        );
        sizes.push((
            "tools_catalog {kit}".to_owned(),
            Json::obj([("bytes", Json::Num(json_len(&one) as f64))]),
        ));

        let mut act = Mcp::connect(&url, "toolscope-kit-activate", true, None)?;
        let (a_err, _) = act.call_json(
            "tools_activate",
            Json::obj([
                ("tools", Json::arr([Json::from("kit:translate")])),
                ("schemas", Json::Bool(false)),
            ]),
        )?;
        let act_names = listed(&mut act)?;
        t.check(
            !a_err
                && ["l10n_get", "l10n_set", "l10n_check", "ui_check"]
                    .iter()
                    .all(|n| act_names.iter().any(|x| x == n))
                && !act_names.iter().any(|x| x == "world_spawn"),
            "tools_activate {tools: [kit:translate]} lists that kit's tools",
        );

        let mut place = Mcp::connect(&url, "toolscope-kit-place", true, None)?;
        let (p_err, got) = place.call_json(
            "tools_activate",
            Json::obj([("tools", Json::arr([Json::from("kit:build_place")]))]),
        )?;
        let p_bytes = json_len(&got);
        let ws = got
            .get("tools")
            .and_then(Json::as_array)
            .and_then(|arr| arr.iter().find(|d| d.get("name").and_then(Json::as_str) == Some("world_set")));
        t.check(
            !p_err && ws.is_some_and(|w| w.to_string().contains("as world_spawn's")) && p_bytes < 30_000,
            format!("tools_activate {{kit:build_place}} answers its definitions as listed ({p_bytes} bytes)"),
        );
        sizes.push((
            "tools_activate {kit:build_place} answer".to_owned(),
            Json::obj([
                (
                    "tools",
                    Json::Num(got.get("tools").and_then(Json::as_array).map_or(0, <[Json]>::len) as f64),
                ),
                ("bytes", Json::Num(p_bytes as f64)),
            ]),
        ));
        place.close();

        let (b_err, bad) = act.call_json(
            "tools_activate",
            Json::obj([("tools", Json::arr([Json::from("kit:translat")]))]),
        )?;
        t.check(
            b_err && bad.to_string().contains("did you mean 'kit:translate'"),
            "a mistyped kit is refused with the nearest one",
        );
        let (_, checks) = catalog.call_json("tools_catalog", Json::obj([("tag", Json::from("checks"))]))?;
        t.check(
            at(&checks, "families.ui.tools.ui_check").is_some()
                && at(&checks, "families.ui.tools.ui_act").is_none()
                && at(&checks, "families.world").is_none(),
            format!(
                "tools_catalog {{tag: checks}} lists what measures work ({} tools)",
                family_tool_count(&checks)
            ),
        );
        act.close();

        // ---- shared listing for world_spawn / world_set ----
        let mut both = Mcp::connect(
            &format!("{url}?tools=world_spawn,world_set"),
            "toolscope-shared",
            true,
            None,
        )?;
        let mut alone = Mcp::connect(
            &format!("{url}?tools=world_set"),
            "toolscope-alone",
            true,
            None,
        )?;
        let find_def = |m: &mut Mcp, name: &str| -> Result<Json, String> {
            let res = m.request("tools/list", Json::obj([] as [(&str, Json); 0]))?;
            Ok(res
                .get("tools")
                .and_then(Json::as_array)
                .and_then(|arr| arr.iter().find(|d| d.get("name").and_then(Json::as_str) == Some(name)))
                .cloned()
                .unwrap_or(Json::Null))
        };
        let ws_slim = find_def(&mut both, "world_set")?;
        let ws_full = find_def(&mut alone, "world_set")?;
        let (slim_b, full_b) = (json_len(&ws_slim), json_len(&ws_full));
        t.check(
            ws_slim.to_string().contains("as world_spawn's")
                && !ws_full.to_string().contains("as world_spawn's")
                && slim_b + 6000 < full_b,
            format!("beside world_spawn, world_set lists its components by reference ({slim_b} bytes; alone {full_b})"),
        );
        sizes.push((
            "world_spawn + world_set".to_owned(),
            Json::obj([
                ("tools", Json::Num(2.0)),
                ("bytes", Json::Num(list_bytes(&mut both)?.saturating_sub(core_bytes) as f64)),
            ]),
        ));
        sizes.push((
            "world_set alone".to_owned(),
            Json::obj([
                ("tools", Json::Num(1.0)),
                ("bytes", Json::Num(full_b as f64)),
            ]),
        ));
        both.call_json("agent_hello", Json::obj([("name", Json::from("kit-builder"))]))?;
        let (me, _) = both.call_json(
            "world_spawn",
            Json::obj([
                ("name", Json::from("kit_probe")),
                ("shape", Json::from("cube")),
            ]),
        )?;
        t.check(!me, "world_spawn works through the shared listing");
        let (we, wrong) = both.call_json(
            "world_set",
            Json::obj([
                ("path", Json::from("/kit_probe")),
                ("material", Json::Num(5.0)),
            ]),
        )?;
        t.check(
            we && wrong.to_string().contains("material"),
            "world_set still refuses a component of the wrong type",
        );
        let (re, _) = both.call_json(
            "world_set",
            Json::obj([
                ("path", Json::from("/kit_probe")),
                ("position", Json::arr([1.0, 2.0, 3.0].into_iter().map(Json::Num))),
            ]),
        )?;
        t.check(!re, "world_set still takes a good change");
        both.close();
        alone.close();

        // ---- the catalog ----
        let (ce, cat) = bare.call_json("tools_catalog", Json::obj([] as [(&str, Json); 0]))?;
        let cat_bytes = json_len(&cat);
        sizes.push((
            "tools_catalog".to_owned(),
            Json::obj([("bytes", Json::Num(cat_bytes as f64))]),
        ));
        let cat_count = family_tool_count(&cat);
        t.check(
            !ce && cat_count == everything.len() && cat.get("next_cursor").is_none(),
            format!("tools_catalog: all {cat_count} tools in one page, {cat_bytes} bytes"),
        );
        let (_, nav) = bare.call_json(
            "tools_catalog",
            Json::obj([("filter", Json::from("navmesh path"))]),
        )?;
        t.check(
            at(&nav, "families.nav.tools.nav_path").is_some(),
            "a filter finds nav_path for 'navmesh path'",
        );

        // ---- activation and SSE list_changed ----
        let init = raw_post(
            &url,
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25"}}"#,
            None,
            "application/json, text/event-stream",
        )?;
        let sid = init.session.clone();
        raw_post(
            &url,
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            sid.as_deref(),
            "application/json, text/event-stream",
        )?;
        let act_sse = raw_post(
            &url,
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"tools_activate","arguments":{"tools":["sight"]}}}"#,
            sid.as_deref(),
            "application/json, text/event-stream",
        )?;
        let is_sse = act_sse
            .content_type
            .as_deref()
            .is_some_and(|c| c.starts_with("text/event-stream"));
        let msgs = if is_sse {
            sse_messages(&act_sse.body)?
        } else {
            Vec::new()
        };
        t.check(
            msgs.len() == 2
                && text(&msgs[0], "method") == Some("notifications/tools/list_changed")
                && msgs[1].get("id").and_then(Json::as_u64) == Some(2),
            format!(
                "tools_activate answers as an event stream: list_changed, then the result ({:?})",
                act_sse.content_type
            ),
        );
        if let Some(m1) = msgs.get(1) {
            let res = super::mcp::body_json(m1.get("result").unwrap_or(&Json::Null))?;
            let has_added = res
                .get("added")
                .and_then(Json::as_array)
                .is_some_and(|a| a.iter().any(|x| x.as_str() == Some("sight_frame")));
            let has_schema = res
                .get("tools")
                .and_then(Json::as_array)
                .is_some_and(|a| a.iter().any(|d| d.get("name").and_then(Json::as_str) == Some("sight_frame")));
            t.check(
                has_added && has_schema,
                "its answer names the added tools and carries their schemas",
            );
        }
        let plain = raw_post(
            &url,
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"tools_activate","arguments":{"tools":["world"]}}}"#,
            sid.as_deref(),
            "application/json",
        )?;
        let plain_id = Json::parse(&plain.body)
            .ok()
            .and_then(|j| j.get("id").and_then(Json::as_u64));
        t.check(
            plain.content_type.as_deref() == Some("application/json") && plain_id == Some(3),
            "a client that takes only JSON gets plain JSON",
        );
        let after_list = raw_post(
            &url,
            r#"{"jsonrpc":"2.0","id":4,"method":"tools/list"}"#,
            sid.as_deref(),
            "application/json, text/event-stream",
        )?;
        let after_names: Vec<String> = Json::parse(&after_list.body)
            .ok()
            .and_then(|j| at(&j, "result.tools").and_then(Json::as_array).map(<[Json]>::to_vec))
            .map(|arr| {
                arr.iter()
                    .filter_map(|x| x.get("name").and_then(Json::as_str).map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        t.check(
            after_names.iter().any(|n| n == "sight_frame")
                && after_names.iter().any(|n| n == "world_spawn"),
            format!("its tools/list shows them ({})", after_names.len()),
        );

        // ---- roles at agent_hello ----
        let mut pt = Mcp::connect(&url, "toolscope-pt", true, None)?;
        let (_, hi) = pt.call_json(
            "agent_hello",
            Json::obj([
                ("name", Json::from("pt-1")),
                ("role", Json::from("playtester")),
            ]),
        )?;
        let pt_names = listed(&mut pt)?;
        t.check(
            text(&hi, "tool_scope.from") == Some("role playtester")
                && pt_names.iter().any(|n| n == "play_state")
                && !pt_names.iter().any(|n| n == "world_spawn"),
            format!("agent_hello role playtester lists the template ({} tools)", pt_names.len()),
        );

        // ---- lead's scopes and caps ----
        let mut lead = Mcp::connect(&url, "toolscope-lead", true, None)?;
        lead.call_json(
            "agent_hello",
            Json::obj([
                ("name", Json::from("lead-1")),
                ("role", Json::from("lead")),
            ]),
        )?;
        let mut other = Mcp::connect(&url, "toolscope-other", true, None)?;
        other.call_json(
            "agent_hello",
            Json::obj([
                ("name", Json::from("other-1")),
                ("role", Json::from("builder")),
            ]),
        )?;
        let (oe, oerr) = other.call_json(
            "tools_scope",
            Json::obj([
                ("agent", Json::from("worker-1")),
                ("tools", Json::arr([Json::from("world")])),
            ]),
        )?;
        t.check(
            oe && text(&oerr, "error") == Some("lead_only"),
            "a builder can't scope others (lead_only)",
        );
        lead.call_json(
            "tools_activate",
            Json::obj([("tools", Json::arr([Json::from("tools_scope")]))]),
        )?;
        let (se, sc) = lead.call_json(
            "tools_scope",
            Json::obj([
                ("agent", Json::from("worker-1")),
                (
                    "tools",
                    Json::arr([
                        Json::from("world"),
                        Json::from("sight_frame"),
                        Json::from("playtest"),
                    ]),
                ),
                ("cap", Json::Bool(true)),
            ]),
        )?;
        t.check(
            !se && sc.get("capped").and_then(Json::as_bool) == Some(true),
            format!(
                "the lead caps worker-1 before it connects ({:?} tools, {:?} bytes)",
                sc.get("listed").and_then(Json::as_u64),
                sc.get("list_bytes").and_then(Json::as_u64)
            ),
        );
        let mut w = Mcp::connect(&url, "toolscope-worker", true, None)?;
        let (_, whi) = w.call_json(
            "agent_hello",
            Json::obj([
                ("name", Json::from("worker-1")),
                ("role", Json::from("builder")),
            ]),
        )?;
        let wnames = listed(&mut w)?;
        t.check(
            at(&whi, "tool_scope.capped").and_then(Json::as_bool) == Some(true)
                && wnames.iter().any(|n| n == "world_spawn")
                && !wnames.iter().any(|n| n == "claim_take"),
            format!("worker-1 gets the cap at agent_hello ({} tools)", wnames.len()),
        );
        let (e1, r1) = w.call_json("claim_take", Json::obj([("path", Json::from("/x"))]))?;
        t.check(e1 && text(&r1, "error") == Some("not_in_scope"), "a call beyond the cap is refused (not_in_scope)");
        let (e2, r2) = w.call_json(
            "tools_invoke",
            Json::obj([
                ("tool", Json::from("claim_take")),
                ("arguments", Json::obj([("path", Json::from("/x"))])),
            ]),
        )?;
        t.check(e2 && text(&r2, "error") == Some("not_in_scope"), "tools_invoke holds the cap too");
        let (e3, r3) = w.call_json(
            "tools_activate",
            Json::obj([("tools", Json::arr([Json::from("claim")]))]),
        )?;
        t.check(e3 && text(&r3, "error") == Some("not_in_scope"), "activation beyond the cap is refused");
        let spec = Json::obj([
            ("name", Json::from("toolscope_cap")),
            ("ticks", Json::Num(2.0)),
            (
                "steps",
                Json::arr([Json::obj([
                    ("at", Json::Num(0.0)),
                    ("call", Json::from("claim_list")),
                    ("args", Json::obj([] as [(&str, Json); 0])),
                ])]),
            ),
        ]);
        let (e4, r4) = w.call_json("playtest_run", Json::obj([("spec", spec)]))?;
        t.check(
            e4 && text(&r4, "error") == Some("not_in_scope"),
            format!("a playtest calling beyond the cap is refused ({:?})", text(&r4, "error")),
        );
        let (e5, q) = w.call_json(
            "tools_invoke",
            Json::obj([
                ("tool", Json::from("world_query")),
                ("arguments", Json::obj([("limit", Json::Num(1.0))])),
            ]),
        )?;
        t.check(!e5 && q.get("total").is_some(), "tools_invoke runs a tool within the cap");
        let (e6, req) = w.call_json(
            "tools_request",
            Json::obj([
                ("need", Json::from("claim a region of the slab")),
                ("why", Json::from("to build the east gate")),
            ]),
        )?;
        let task_id = req.get("task").and_then(Json::as_u64);
        t.check(
            !e6 && task_id.is_some() && req.to_string().contains("claim_take"),
            format!("tools_request posts task {task_id:?} with the matches"),
        );
        let (e7, dup) = w.call_json(
            "tools_request",
            Json::obj([("need", Json::from("Claim  a REGION of the slab"))]),
        )?;
        t.check(
            !e7 && dup.get("duplicate").and_then(Json::as_bool) == Some(true)
                && dup.get("task").and_then(Json::as_u64) == task_id,
            "the same request again answers the open task (duplicate)",
        );
        let (e8, big) = w.call_json(
            "tools_activate",
            Json::obj([("tools", Json::from("q,".repeat(100_000).as_str()))]),
        )?;
        t.check(
            e8 && json_len(&big) < 1024,
            format!("a huge selection is refused small ({:?})", text(&big, "error")),
        );
        let (_, board) = lead.call_json(
            "tools_invoke",
            Json::obj([
                ("tool", Json::from("task_list")),
                ("arguments", Json::obj([("tag", Json::from("tool_request"))])),
            ]),
        )?;
        let on_board = board
            .get("tasks")
            .and_then(Json::as_array)
            .is_some_and(|arr| {
                arr.iter()
                    .any(|x| text(x, "title").is_some_and(|s| s.contains("Tool request")))
            });
        t.check(on_board, "the lead finds it on the board (tag tool_request)");

        // ---- cap by kit ----
        let (ks_err, ks) = lead.call_json(
            "tools_invoke",
            Json::obj([
                ("tool", Json::from("tools_scope")),
                (
                    "arguments",
                    Json::obj([
                        ("agent", Json::from("kit-smith")),
                        ("tools", Json::arr([Json::from("kit:build_place")])),
                        ("cap", Json::Bool(true)),
                    ]),
                ),
            ]),
        )?;
        t.check(
            !ks_err && ks.get("capped").and_then(Json::as_bool) == Some(true),
            "the lead caps an agent to kit:build_place",
        );
        let mut smith = Mcp::connect(&url, "toolscope-kit-smith", true, None)?;
        smith.call_json("agent_hello", Json::obj([("name", Json::from("kit-smith"))]))?;
        let mut snames: Vec<String> = listed(&mut smith)?
            .into_iter()
            .filter(|n| !n.starts_with("tools_") && n != "agent_hello")
            .collect();
        snames.sort();
        t.check(
            snames == ["claim_take", "sight_frame", "world_query", "world_set", "world_spawn"],
            format!("it lists the kit's five tools ({snames:?})"),
        );
        let (sm_e, _) = smith.call_json(
            "world_spawn",
            Json::obj([
                ("name", Json::from("smith_cube")),
                ("shape", Json::from("cube")),
            ]),
        )?;
        let (tk_e, took) = smith.call_json("claim_take", Json::obj([("path", Json::from("/smith_cube"))]))?;
        let claim_id = took
            .get("claim")
            .or_else(|| took.get("id"))
            .and_then(Json::as_u64)
            .unwrap_or(0);
        let (_, gave) = smith.call_json(
            "tools_invoke",
            Json::obj([
                ("tool", Json::from("claim_release")),
                ("arguments", Json::obj([("claim", Json::Num(claim_id as f64))])),
            ]),
        )?;
        t.check(
            !sm_e && !tk_e && text(&gave, "error") != Some("not_in_scope"),
            "it can release the claim it took via claim_release",
        );
        let (by_e, beyond) = smith.call_json(
            "tools_invoke",
            Json::obj([
                ("tool", Json::from("lex_edit")),
                ("arguments", Json::obj([] as [(&str, Json); 0])),
            ]),
        )?;
        t.check(
            by_e && text(&beyond, "error") == Some("not_in_scope"),
            "a tool beyond its kit is refused (not_in_scope)",
        );
        smith.close();

        // ---- timing ----
        let t0 = Instant::now();
        for _ in 0..20 {
            full.request("tools/list", Json::obj([] as [(&str, Json); 0]))?;
        }
        let all_ms = (t0.elapsed().as_secs_f64() / 20.0 * 1000.0 * 100.0).round() / 100.0;
        let t1 = Instant::now();
        for _ in 0..20 {
            bare.request("tools/list", Json::obj([] as [(&str, Json); 0]))?;
        }
        let core_ms = (t1.elapsed().as_secs_f64() / 20.0 * 1000.0 * 100.0).round() / 100.0;
        let t2 = Instant::now();
        for _ in 0..50 {
            full.json("tools_catalog", Json::obj([("family", Json::from("tools"))]))?;
        }
        let cat_ms = (t2.elapsed().as_secs_f64() / 50.0 * 1000.0 * 100.0).round() / 100.0;
        timing.push(("tools_list_all_ms".to_owned(), Json::Num(all_ms)));
        timing.push(("tools_list_core_ms".to_owned(), Json::Num(core_ms)));
        timing.push(("tools_catalog_ms".to_owned(), Json::Num(cat_ms)));

        for mut m in [bare, full, mixed, catalog, pt, lead, other, w] {
            m.close();
        }
    }
    let _ = eng.stop()?;

    let stamp = crate::mensura::today().replace('-', "");
    let report_path = out.join(format!("{stamp}-toolscope.json"));
    let report = Json::obj([
        ("schema", Json::from("specula.toolscope/v1")),
        ("sizes", Json::Obj(sizes)),
        ("timing", Json::Obj(timing)),
        ("failures", Json::arr(t.fails.iter().map(|s| Json::from(s.as_str())))),
    ]);
    let _ = std::fs::write(&report_path, format!("{}\n", report.to_pretty()));
    t.cx.say(format!("wrote {}", report_path.display()));
    t.finish("scoped tool lists, kits, SSE list_changed, lead caps and tools_request verified".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_core_tool_set_in_any_order() {
        let mut set: Vec<String> = CORE_TOOLS.iter().map(|s| (*s).to_owned()).collect();
        set.reverse();
        assert!(is_core_set(&set));
        set.push("world_spawn".to_owned());
        assert!(!is_core_set(&set));
    }

    #[test]
    fn counts_tools_across_catalog_families() {
        let cat = Json::parse(
            r#"{"families":{"ui":{"tools":{"ui_check":{},"ui_act":{}}},"nav":{"tools":{"nav_path":{}}}}}"#,
        )
        .unwrap();
        assert_eq!(family_tool_count(&cat), 3);
        assert_eq!(median(vec![30, 10, 20]), 20);
        assert_eq!(median(Vec::new()), 0);
    }
}
