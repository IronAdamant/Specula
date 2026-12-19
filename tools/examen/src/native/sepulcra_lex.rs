//! `sepulcra_lex_check`: rebuilds Sepulcra's rules in Lex through `lex_*` tools alone and
//! verifies deterministic simulation parity and live execution (ported from
//! `scripts/sepulcra_lex_tools.py`).
//!
//! Starts headless `sepulcra`, verifies `lex_schema`, imports `slab_01.lex.json`, edits
//! `sepulcra.lex.json` item-by-item (keeping archetype `next` chains in one edit), validates zero
//! errors/warnings and all 5 native hooks with reasons, checks `lex_export` matches both source
//! documents canonically, simulates every case in `lex/proof.json`, verifies rule edit moves the
//! hash, `world_undo` restores it, notes edits leave the hash unchanged, then runs `lex_live`
//! tick-by-tick with mid-game capture, journal replay parity, `save_write` section/subsystem
//! presence, and clean stop.

use std::collections::BTreeSet;
use std::path::Path;

use specula_core::Json;

use super::mcp::{exe_path, first_text, remove_tree, Mcp, ProcEngine, Tally};
use super::{at, text, Cx};
use crate::run::root;

const SET: &str = "sepulcra";
const EXPECTED_HOOKS: &[&str] = &[
    "sepulcra.air",
    "sepulcra.ground",
    "sepulcra.prop_clear",
    "sepulcra.spot",
    "sepulcra.wall_clear",
];

fn empty_obj() -> Json {
    Json::obj([] as [(&str, Json); 0])
}

/// Recursively serializes JSON with object keys sorted lexicographically (like Python
/// `json.dumps(v, sort_keys=True)`).
pub fn canon_json(v: &Json) -> String {
    match v {
        Json::Obj(pairs) => {
            let mut sorted: Vec<&(String, Json)> = pairs.iter().collect();
            sorted.sort_by(|a, b| a.0.cmp(&b.0));
            let inner: Vec<String> = sorted
                .into_iter()
                .map(|(k, val)| format!("{}:{}", Json::from(k.as_str()), canon_json(val)))
                .collect();
            format!("{{{}}}", inner.join(","))
        }
        Json::Arr(items) => {
            let inner: Vec<String> = items.iter().map(canon_json).collect();
            format!("[{}]", inner.join(","))
        }
        other => other.to_string(),
    }
}

/// Groups rule items into edits that each validate: archetype tier chains (`next`) together.
pub fn item_batches(items: &[(String, Json)]) -> Vec<Vec<String>> {
    let mut chains = Vec::new();
    let mut done: BTreeSet<String> = BTreeSet::new();
    for (iid, item) in items {
        if done.contains(iid) {
            continue;
        }
        let mut group = vec![iid.clone()];
        if item.get("kind").and_then(Json::as_str) == Some("archetype") {
            let mut nxt = item
                .get("next")
                .and_then(Json::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            while let Some(cur_next) = nxt {
                if group.contains(&cur_next) {
                    break;
                }
                group.push(cur_next.clone());
                nxt = items
                    .iter()
                    .find(|(k, _)| k == &cur_next)
                    .and_then(|(_, v)| v.get("next"))
                    .and_then(Json::as_str)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned);
            }
        }
        for g in &group {
            done.insert(g.clone());
        }
        chains.push(group);
    }
    chains
}

/// Returns sorted keys whose canonical JSON differs between `want` and `got`.
pub fn diff_item_keys(want: &[(String, Json)], got: &[(String, Json)]) -> Vec<String> {
    let mut keys: BTreeSet<String> = BTreeSet::new();
    for (k, _) in want {
        keys.insert(k.clone());
    }
    for (k, _) in got {
        keys.insert(k.clone());
    }
    let mut differ = Vec::new();
    for k in keys {
        let w = want.iter().find(|(id, _)| id == &k).map(|(_, v)| canon_json(v));
        let g = got.iter().find(|(id, _)| id == &k).map(|(_, v)| canon_json(v));
        if w != g {
            differ.push(k);
        }
    }
    differ
}

fn read_json_file(path: &Path) -> Result<Json, String> {
    let raw = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    Json::parse(&raw).map_err(|e| format!("{}: {e}", path.display()))
}

fn parse_seed_u64(v: &Json) -> Result<u64, String> {
    if let Some(n) = v.as_u64() {
        Ok(n)
    } else if let Some(s) = v.as_str() {
        s.parse::<u64>()
            .map_err(|_| format!("invalid seed string: {s}"))
    } else {
        Err(format!("invalid seed value: {v}"))
    }
}

fn step_to(mcp: &mut Mcp, live_tick: &mut u64, target: u64) -> Result<(), String> {
    while *live_tick < target {
        let n = (target - *live_tick).min(500);
        mcp.call(
            "time_control",
            Json::obj([("action", Json::from("step")), ("ticks", Json::Num(n as f64))]),
        )?;
        let st = mcp.json(
            "lex_live",
            Json::obj([("action", Json::from("status")), ("set", Json::from(SET))]),
        )?;
        *live_tick = at(&st, "runs.0.tick")
            .and_then(Json::as_u64)
            .ok_or_else(|| format!("lex_live status missing runs.0.tick: {st}"))?;
    }
    Ok(())
}

fn run_lex_checks(mcp: &mut Mcp, tally: &mut Tally<'_>) -> Result<Json, String> {
    let lex_dir = root().join("games").join("sepulcra").join("lex");
    let slab = read_json_file(&lex_dir.join("slab_01.lex.json"))?;
    let rules = read_json_file(&lex_dir.join("sepulcra.lex.json"))?;
    let proof_doc = read_json_file(&lex_dir.join("proof.json"))?;
    let proof = proof_doc
        .get("cases")
        .and_then(Json::as_array)
        .ok_or_else(|| "proof.json missing cases array".to_owned())?;

    let mut summary_pairs: Vec<(&str, Json)> = Vec::new();
    mcp.hello("lex-rebuilder", "builder", None)?;

    let mut lex_tools: Vec<String> = mcp
        .tools()?
        .into_iter()
        .filter(|t| t.starts_with("lex_"))
        .collect();
    lex_tools.sort();
    tally.check(
        lex_tools.iter().any(|t| t == "lex_live") && lex_tools.iter().any(|t| t == "lex_edit"),
        format!("lex tools: {lex_tools:?}"),
    );

    let schema = mcp.json("lex_schema", empty_obj())?;
    let kinds: Vec<&str> = schema
        .get("kinds")
        .and_then(Json::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|k| k.get("name").and_then(Json::as_str))
                .collect()
        })
        .unwrap_or_default();
    tally.check(
        kinds.contains(&"data") && kinds.contains(&"native"),
        format!(
            "lex_schema lists the item kinds ({}), data and native among them",
            kinds.len()
        ),
    );

    let behaviours = mcp.json("lex_schema", Json::obj([("topic", Json::from("behaviours"))]))?;
    let native_has_on = behaviours
        .as_array()
        .and_then(|arr| arr.iter().find(|b| text(b, "name") == Some("native")))
        .and_then(|n| n.get("fields"))
        .and_then(Json::as_array)
        .is_some_and(|fields| fields.iter().any(|f| text(f, "name") == Some("on")));
    tally.check(native_has_on, "the native behaviour has its 'on' action lists");

    // 1. The slab.
    let slab_items = slab
        .get("items")
        .and_then(Json::as_object)
        .ok_or_else(|| "slab_01.lex.json missing items object".to_owned())?;
    let imp = mcp.json(
        "lex_import",
        Json::obj([("set", Json::from(SET)), ("document", slab.clone())]),
    )?;
    let imp_items = imp.get("items").and_then(Json::as_u64).unwrap_or(0);
    if !tally.check(
        imp.get("valid").and_then(Json::as_bool) == Some(true)
            && imp_items == slab_items.len() as u64,
        format!("imported the slab: {imp_items} items"),
    ) {
        return Err(format!("lex_import failed: {imp}"));
    }

    // 2. The rules, item by item (tier chains together).
    let rules_items = rules
        .get("items")
        .and_then(Json::as_object)
        .ok_or_else(|| "sepulcra.lex.json missing items object".to_owned())?;
    let rules_name = rules.get("name").cloned().unwrap_or(Json::Null);
    let tick_hz = rules.get("tick_hz").cloned().unwrap_or(Json::Null);
    let mut left: Vec<usize> = Vec::new();
    for group in item_batches(rules_items) {
        let mut ops = Vec::with_capacity(group.len());
        for id in &group {
            let item = rules_items
                .iter()
                .find(|(k, _)| k == id)
                .map(|(_, v)| v.clone())
                .ok_or_else(|| format!("missing item {id} in sepulcra.lex.json"))?;
            ops.push(Json::obj([
                ("op", Json::from("put")),
                ("id", Json::from(id.as_str())),
                ("item", item),
                ("expect_version", Json::Num(0.0)),
            ]));
        }
        let res = mcp.raw_call(
            "lex_edit",
            Json::obj([
                ("set", Json::from(SET)),
                ("ops", Json::arr(ops)),
                ("name", rules_name.clone()),
                ("tick_hz", tick_hz.clone()),
                ("allow_errors", Json::Bool(true)),
            ]),
        )?;
        let is_err = res.get("isError").and_then(Json::as_bool) == Some(true);
        let body_txt = first_text(&res).unwrap_or("");
        if is_err {
            let head: String = body_txt.chars().take(2000).collect();
            tally.cx.say(head);
        }
        if !tally.check(!is_err, format!("lex_edit put {}", group.join(", "))) {
            return Err(format!("lex_edit failed for {}", group.join(", ")));
        }
        let body = Json::parse(body_txt).map_err(|e| format!("lex_edit bad JSON: {e}"))?;
        let errs = body
            .get("errors")
            .and_then(Json::as_array)
            .map_or(0, <[Json]>::len);
        left.push(errs);
    }
    let edits = left.len();
    tally
        .cx
        .say(format!("   errors left after each of the {edits} edits: {left:?}"));
    tally.check(left.last() == Some(&0), "the last edit leaves no errors");
    summary_pairs.push(("edits", Json::from(edits)));
    summary_pairs.push((
        "errors_left",
        Json::arr(left.iter().map(|n| Json::from(*n))),
    ));

    // 3. Validate and export.
    let v = mcp.json("lex_validate", Json::obj([("set", Json::from(SET))]))?;
    let v_errors = v.get("errors").and_then(Json::as_u64).unwrap_or(1);
    let v_warnings = v.get("warnings").and_then(Json::as_u64).unwrap_or(0);
    tally.check(
        v.get("valid").and_then(Json::as_bool) == Some(true) && v_errors == 0 && v_warnings == 0,
        format!("lex_validate: valid, {v_errors} errors, {v_warnings} warnings"),
    );
    let natives = v
        .get("natives")
        .and_then(Json::as_array)
        .map(<[Json]>::to_vec)
        .unwrap_or_default();
    let mut hooks: Vec<&str> = natives
        .iter()
        .filter_map(|n| text(n, "hook"))
        .collect();
    hooks.sort_unstable();
    let all_have_reason = natives
        .iter()
        .all(|n| text(n, "reason").is_some_and(|r| !r.is_empty()));
    tally.check(
        hooks == EXPECTED_HOOKS && all_have_reason,
        format!("5 natives, each with its reason: {hooks:?}"),
    );

    let export_res = mcp.call("lex_export", Json::obj([("set", Json::from(SET))]))?;
    let export_txt = first_text(&export_res)
        .ok_or_else(|| "lex_export returned no text content".to_owned())?;
    let mut exported =
        Json::parse(export_txt).map_err(|e| format!("lex_export bad JSON: {e}"))?;
    if exported.get("items").and_then(Json::as_u64).is_some() {
        if let Some(file) = text(&exported, "file") {
            exported = read_json_file(Path::new(file))?;
        }
    }
    let mut want: Vec<(String, Json)> = slab_items.to_vec();
    for (k, val) in rules_items {
        if let Some(slot) = want.iter_mut().find(|(ek, _)| ek == k) {
            slot.1 = val.clone();
        } else {
            want.push((k.clone(), val.clone()));
        }
    }
    let got = exported
        .get("items")
        .and_then(Json::as_object)
        .ok_or_else(|| "lex_export missing items object".to_owned())?;
    let differ = diff_item_keys(&want, got);
    let differ_preview: Vec<&str> = differ.iter().take(8).map(String::as_str).collect();
    tally.check(
        differ.is_empty(),
        format!(
            "the export is the two documents' {} items exactly (items that differ: {differ_preview:?})",
            want.len()
        ),
    );

    // 4. Whole games.
    let mut sims = Vec::new();
    for case in proof {
        let seed = case.get("seed").cloned().unwrap_or(Json::Null);
        let ticks = case.get("ticks").and_then(Json::as_u64).unwrap_or(0);
        let commands = case.get("commands").cloned().unwrap_or(Json::arr([]));
        let r = mcp.json(
            "lex_simulate",
            Json::obj([
                ("set", Json::from(SET)),
                ("seed", seed.clone()),
                ("ticks", Json::Num((ticks + 100) as f64)),
                ("commands", commands),
            ]),
        )?;
        let got_tick = r.get("tick").and_then(Json::as_u64);
        let got_outcome = at(&r, "outcome.result").and_then(Json::as_str);
        let got_hash = r.get("hash").and_then(Json::as_str);
        let got_rules_hash = r.get("rules_hash").and_then(Json::as_str);
        let ok = r.get("complete").and_then(Json::as_bool) == Some(true)
            && got_tick == Some(ticks)
            && got_outcome == text(case, "outcome")
            && got_hash == text(case, "hash")
            && got_rules_hash == text(case, "rules_hash");
        let layout = text(case, "layout").unwrap_or("?");
        tally.check(
            ok,
            format!(
                "{layout} seed {seed}: {got_outcome:?} at tick {got_tick:?}, hash {got_hash:?} ({} ms; {} commands)",
                r.get("wall_ms").and_then(Json::as_f64).unwrap_or(0.0),
                at(&r, "commands.applied").and_then(Json::as_u64).unwrap_or(0)
            ),
        );
        sims.push(Json::obj([
            ("layout", Json::from(layout)),
            ("seed", seed),
            ("tick", r.get("tick").cloned().unwrap_or(Json::Null)),
            (
                "outcome",
                got_outcome.map_or(Json::Null, Json::from),
            ),
            ("hash", r.get("hash").cloned().unwrap_or(Json::Null)),
            ("wall_ms", r.get("wall_ms").cloned().unwrap_or(Json::Null)),
            (
                "native_calls",
                r.get("native_calls").cloned().unwrap_or(Json::Null),
            ),
        ]));
    }
    summary_pairs.push(("simulations", Json::arr(sims)));

    // 5. Edits move the hash; undo brings it back; notes don't count.
    let centre = &proof[0];
    let c_seed = centre.get("seed").cloned().unwrap_or(Json::Null);
    let c_ticks = centre.get("ticks").and_then(Json::as_u64).unwrap_or(0);
    let c_cmds = centre.get("commands").cloned().unwrap_or(Json::arr([]));
    let c_hash = text(centre, "hash").unwrap_or("");
    let c_rules_hash = text(centre, "rules_hash").unwrap_or("");
    let c_outcome = text(centre, "outcome");
    let sim_centre = |mcp: &mut Mcp| {
        mcp.json(
            "lex_simulate",
            Json::obj([
                ("set", Json::from(SET)),
                ("seed", c_seed.clone()),
                ("ticks", Json::Num((c_ticks + 100) as f64)),
                ("commands", c_cmds.clone()),
            ]),
        )
    };
    let get_warding = |mcp: &mut Mcp| {
        mcp.json(
            "lex_get",
            Json::obj([
                ("set", Json::from(SET)),
                ("ids", Json::arr([Json::from("warding_1")])),
            ]),
        )
    };
    let cur_w = get_warding(mcp)?;
    let w_ver = at(&cur_w, "items.0.version")
        .cloned()
        .ok_or_else(|| format!("lex_get warding_1 missing version: {cur_w}"))?;
    mcp.json(
        "lex_edit",
        Json::obj([
            ("set", Json::from(SET)),
            (
                "ops",
                Json::arr([Json::obj([
                    ("op", Json::from("patch")),
                    ("id", Json::from("warding_1")),
                    ("set", Json::obj([("attributes.damage", Json::from("11pt"))])),
                    ("expect_version", w_ver),
                ])]),
            ),
        ]),
    )?;
    let changed = sim_centre(mcp)?;
    tally.check(
        text(&changed, "hash") != Some(c_hash) && text(&changed, "rules_hash") != Some(c_rules_hash),
        format!(
            "warding damage 11: another game (hash {:?}, {:?} at {:?})",
            text(&changed, "hash"),
            at(&changed, "outcome.result").and_then(Json::as_str),
            changed.get("tick").and_then(Json::as_u64)
        ),
    );
    mcp.json("world_undo", empty_obj())?;
    let back = sim_centre(mcp)?;
    tally.check(
        text(&back, "hash") == Some(c_hash),
        "world_undo: the rule and the hash are back",
    );
    let cur_w2 = get_warding(mcp)?;
    let w_ver2 = at(&cur_w2, "items.0.version")
        .cloned()
        .ok_or_else(|| format!("lex_get warding_1 missing version: {cur_w2}"))?;
    mcp.json(
        "lex_edit",
        Json::obj([
            ("set", Json::from(SET)),
            (
                "ops",
                Json::arr([Json::obj([
                    ("op", Json::from("patch")),
                    ("id", Json::from("warding_1")),
                    (
                        "set",
                        Json::obj([("notes", Json::from("Edited through lex_edit."))]),
                    ),
                    ("expect_version", w_ver2),
                ])]),
            ),
        ]),
    )?;
    let noted = sim_centre(mcp)?;
    tally.check(
        text(&noted, "hash") == Some(c_hash),
        "a notes edit leaves the rules (and the game) alone",
    );

    // 6. Live.
    mcp.call("time_control", Json::obj([("action", Json::from("pause"))]))?;
    let present = Json::arr([
        Json::obj([
            ("tags", Json::arr([Json::from("enemy"), Json::from("flying")])),
            (
                "spawn",
                Json::obj([
                    ("shape", Json::from("sphere")),
                    ("color", Json::arr([Json::Num(0.55), Json::Num(0.85), Json::Num(0.95)])),
                    ("scale", Json::arr([Json::Num(0.6), Json::Num(0.6), Json::Num(0.6)])),
                ]),
            ),
        ]),
        Json::obj([
            ("tags", Json::arr([Json::from("enemy")])),
            (
                "spawn",
                Json::obj([
                    ("shape", Json::from("sphere")),
                    ("color", Json::arr([Json::Num(0.75), Json::Num(0.8), Json::Num(0.6)])),
                    ("scale", Json::arr([Json::Num(0.7), Json::Num(0.9), Json::Num(0.7)])),
                ]),
            ),
        ]),
        Json::obj([
            ("tags", Json::arr([Json::from("stone")])),
            (
                "spawn",
                Json::obj([
                    ("shape", Json::from("cube")),
                    ("color", Json::arr([Json::Num(0.5), Json::Num(0.5), Json::Num(0.55)])),
                    ("scale", Json::arr([Json::Num(1.2), Json::Num(2.0), Json::Num(1.2)])),
                ]),
            ),
        ]),
        Json::obj([
            ("tags", Json::arr([Json::from("wall")])),
            (
                "spawn",
                Json::obj([
                    ("shape", Json::from("cube")),
                    ("color", Json::arr([Json::Num(0.4), Json::Num(0.38), Json::Num(0.35)])),
                    ("scale", Json::arr([Json::Num(1.8), Json::Num(0.8), Json::Num(1.8)])),
                ]),
            ),
        ]),
        Json::obj([
            ("tags", Json::arr([Json::from("projectile")])),
            (
                "spawn",
                Json::obj([
                    ("shape", Json::from("sphere")),
                    ("color", Json::arr([Json::Num(1.0), Json::Num(0.7), Json::Num(0.3)])),
                    ("scale", Json::arr([Json::Num(0.25), Json::Num(0.25), Json::Num(0.25)])),
                ]),
            ),
        ]),
    ]);
    let st_start = mcp.json(
        "lex_live",
        Json::obj([
            ("action", Json::from("start")),
            ("set", Json::from(SET)),
            ("seed", c_seed),
            ("present", present),
        ]),
    )?;
    tally.check(
        st_start.get("started").and_then(Json::as_bool) == Some(true)
            && st_start.get("tick").and_then(Json::as_u64) == Some(0),
        format!(
            "lex_live started '{SET}' at Lex tick 0 ({} Hz)",
            st_start.get("tick_hz").and_then(Json::as_f64).unwrap_or(0.0)
        ),
    );
    let mut live_tick = 0u64;
    let mut shot: Option<u64> = None;
    let cmds_arr = c_cmds.as_array().map(<[Json]>::to_vec).unwrap_or_default();
    for c in &cmds_arr {
        let target_t = c.get("tick").and_then(Json::as_u64).unwrap_or(0);
        step_to(mcp, &mut live_tick, target_t)?;
        let cmd_name = c.get("command").cloned().unwrap_or(Json::Null);
        let cmd_args = c.get("args").cloned().unwrap_or(empty_obj());
        let r = mcp.json(
            "lex_live",
            Json::obj([
                ("action", Json::from("command")),
                ("set", Json::from(SET)),
                ("command", cmd_name.clone()),
                ("args", cmd_args.clone()),
            ]),
        )?;
        tally.check(
            r.get("accepted").and_then(Json::as_bool) == Some(true)
                && r.get("tick").and_then(Json::as_u64) == Some(target_t),
            format!("live {cmd_name} {cmd_args} at tick {:?}", r.get("tick").and_then(Json::as_u64)),
        );
        if shot.is_none() && target_t > 9000 {
            let world = mcp.json(
                "world_list",
                Json::obj([
                    ("path_prefix", Json::from(format!("/lex_live/{SET}"))),
                    ("limit", Json::Num(200.0)),
                ]),
            )?;
            let count = world
                .get("total")
                .and_then(Json::as_u64)
                .or_else(|| {
                    world
                        .get("entities")
                        .or_else(|| world.get("items"))
                        .and_then(Json::as_array)
                        .map(|a| a.len() as u64)
                })
                .unwrap_or(0);
            shot = Some(count);
            let packet = mcp.frame(Json::obj([
                ("width", Json::Num(960.0)),
                ("height", Json::Num(540.0)),
                ("eye", Json::arr([Json::Num(30.0), Json::Num(32.0), Json::Num(38.0)])),
                ("target", Json::arr([Json::Num(0.0), Json::Num(-4.0), Json::Num(0.0)])),
                ("fov_y_deg", Json::Num(50.0)),
                ("max_subjects", Json::Num(8.0)),
            ]))?;
            let mut cap_pairs = Vec::new();
            for k in ["image", "packet", "path"] {
                if let Some(val) = packet.get(k) {
                    cap_pairs.push((k, val.clone()));
                }
            }
            let cap_obj = Json::obj(cap_pairs);
            tally
                .cx
                .say(format!("   capture of the live run at tick {target_t}: {cap_obj}"));
            summary_pairs.push(("capture", cap_obj));
        }
    }
    step_to(mcp, &mut live_tick, c_ticks)?;
    let st_wrap = mcp.json(
        "lex_live",
        Json::obj([("action", Json::from("status")), ("set", Json::from(SET))]),
    )?;
    let st_end = at(&st_wrap, "runs.0")
        .cloned()
        .ok_or_else(|| format!("lex_live status missing runs.0: {st_wrap}"))?;
    let end_outcome = at(&st_end, "outcome.result").and_then(Json::as_str);
    let end_tick = st_end.get("tick").and_then(Json::as_u64);
    let end_hash = text(&st_end, "hash");
    tally.check(
        end_outcome == c_outcome && end_tick == Some(c_ticks) && end_hash == Some(c_hash),
        format!("the live run ends like the headless one: {end_outcome:?} at tick {end_tick:?}, hash {end_hash:?}"),
    );
    tally.check(
        shot.is_some_and(|n| n > 5),
        format!("mid-game the live run had {shot:?} world entities under /lex_live/{SET}"),
    );

    let journal = mcp.json(
        "lex_live",
        Json::obj([
            ("action", Json::from("journal")),
            ("set", Json::from(SET)),
            ("limit", Json::Num(5000.0)),
        ]),
    )?;
    let j_cmds: Vec<Json> = journal
        .get("commands")
        .and_then(Json::as_array)
        .map(|arr| {
            arr.iter()
                .map(|c| {
                    Json::obj([
                        ("tick", c.get("tick").cloned().unwrap_or(Json::Null)),
                        ("command", c.get("command").cloned().unwrap_or(Json::Null)),
                        ("args", c.get("args").cloned().unwrap_or(empty_obj())),
                    ])
                })
                .collect()
        })
        .unwrap_or_default();
    let j_cmd_count = j_cmds.len();
    let j_seed = parse_seed_u64(
        journal
            .get("seed")
            .ok_or_else(|| "journal missing seed".to_owned())?,
    )?;
    let j_tick = journal.get("tick").and_then(Json::as_u64).unwrap_or(0);
    let j_hash = text(&journal, "hash").unwrap_or("");
    let again = mcp.json(
        "lex_simulate",
        Json::obj([
            ("set", Json::from(SET)),
            ("seed", Json::Num(j_seed as f64)),
            ("ticks", Json::Num(j_tick as f64)),
            ("commands", Json::arr(j_cmds)),
        ]),
    )?;
    tally.check(
        text(&again, "hash") == Some(j_hash) && j_hash == c_hash,
        "the live journal replays headless (lex_simulate) to the same hash",
    );

    let save_res = mcp.raw_call("save_write", Json::obj([("name", Json::from("lex_tools_check"))]))?;
    let save_err = save_res.get("isError").and_then(Json::as_bool) == Some(true);
    let save_body = Json::parse(first_text(&save_res).unwrap_or("{}"))
        .unwrap_or_else(|_| empty_obj());
    let has_sec = save_body
        .get("sections")
        .and_then(|s| s.get("lex_live"))
        .is_some();
    let has_sub = save_body
        .get("subsystems")
        .and_then(|s| s.get("lex_live"))
        .is_some();
    tally.check(
        !save_err && has_sec && has_sub,
        format!(
            "save_write while the run is live saves it too ({})",
            save_body.get("sections").unwrap_or(&save_body)
        ),
    );

    let stopped = mcp.json(
        "lex_live",
        Json::obj([("action", Json::from("stop")), ("set", Json::from(SET))]),
    )?;
    tally.check(
        stopped.get("stopped").and_then(Json::as_bool) == Some(true),
        "stopped; its world entities are gone",
    );
    summary_pairs.push((
        "live",
        Json::obj([
            ("tick", st_end.get("tick").cloned().unwrap_or(Json::Null)),
            ("outcome", st_end.get("outcome").cloned().unwrap_or(Json::Null)),
            ("hash", st_end.get("hash").cloned().unwrap_or(Json::Null)),
            ("entities_mid_game", shot.map_or(Json::Null, Json::from)),
            ("commands", Json::from(j_cmd_count)),
        ]),
    ));
    Ok(Json::obj(summary_pairs))
}

pub fn sepulcra_lex_check(cx: &mut Cx) -> Result<String, String> {
    let exe = exe_path("sepulcra", true);
    if !exe.is_file() {
        return Err(format!(
            "{} not found: cargo build -p sepulcra-app --release",
            exe.display()
        ));
    }
    let out = cx.out.clone();
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let worlds = out.join("worlds");
    if worlds.exists() {
        remove_tree(&worlds)?;
    }
    std::fs::create_dir_all(&worlds).map_err(|e| format!("{}: {e}", worlds.display()))?;
    let saves = worlds.join("saves");
    let captures = out.join("captures");
    let worlds_s = worlds.to_string_lossy().into_owned();
    let saves_s = saves.to_string_lossy().into_owned();
    let captures_s = captures.to_string_lossy().into_owned();
    let log_path = out.join("engine.log");
    let args = [
        "--headless",
        "--worlds",
        &worlds_s,
        "--saves",
        &saves_s,
        "--captures",
        &captures_s,
        "--",
        "--mute",
    ];
    let mut engine = ProcEngine::start(&exe, cx.port, &log_path, &args, &out)?;
    let mut tally = Tally::new(cx);
    let summary_res = {
        let mut mcp = engine.mcp("sepulcra-lex-tools")?;
        let r = run_lex_checks(&mut mcp, &mut tally);
        mcp.close();
        r
    };
    let (_, log) = engine.stop()?;
    let val_errors = ProcEngine::validation_errors(&log);
    tally.check(matches!(val_errors, None | Some(0)), format!("clean shutdown ({val_errors:?})"));
    let summary = summary_res?;
    let sum_path = out.join("summary.json");
    std::fs::write(&sum_path, summary.to_pretty())
        .map_err(|e| format!("{}: {e}", sum_path.display()))?;
    tally.finish("sepulcra_lex_tools: all passed".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_json_sorts_nested_keys() {
        let a = Json::parse(r#"{"z":1,"a":{"d":4,"b":2},"m":[3,{"y":1,"x":2}]}"#).unwrap();
        assert_eq!(
            canon_json(&a),
            r#"{"a":{"b":2,"d":4},"m":[3,{"x":2,"y":1}],"z":1}"#
        );
    }

    #[test]
    fn groups_archetype_next_chains_together() {
        let items = vec![
            ("a1".to_owned(), Json::obj([("kind", Json::from("archetype")), ("next", Json::from("a2"))])),
            ("solo".to_owned(), Json::obj([("kind", Json::from("data"))])),
            ("a2".to_owned(), Json::obj([("kind", Json::from("archetype")), ("next", Json::from("a3"))])),
            ("a3".to_owned(), Json::obj([("kind", Json::from("archetype"))])),
        ];
        let batches = item_batches(&items);
        assert_eq!(batches, vec![vec!["a1", "a2", "a3"], vec!["solo"]]);
    }

    #[test]
    fn detects_diff_item_keys_ignoring_key_order() {
        let want = vec![
            ("same".to_owned(), Json::parse(r#"{"b":1,"a":2}"#).unwrap()),
            ("diff".to_owned(), Json::parse(r#"{"v":1}"#).unwrap()),
            ("only_want".to_owned(), Json::Null),
        ];
        let got = vec![
            ("same".to_owned(), Json::parse(r#"{"a":2,"b":1}"#).unwrap()),
            ("diff".to_owned(), Json::parse(r#"{"v":2}"#).unwrap()),
            ("only_got".to_owned(), Json::Null),
        ];
        assert_eq!(diff_item_keys(&want, &got), vec!["diff", "only_got", "only_want"]);
    }

    #[test]
    fn parses_numeric_and_string_seeds() {
        assert_eq!(parse_seed_u64(&Json::Num(7.0)), Ok(7));
        assert_eq!(parse_seed_u64(&Json::from("42")), Ok(42));
        assert!(parse_seed_u64(&Json::from("abc")).is_err());
    }
}
