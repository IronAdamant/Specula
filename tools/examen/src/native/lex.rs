//! `lex_check`: drives the `lex_*` tools end to end through MCP, ported from
//! `scripts/lex_check.py`.
//!
//! Starts a headless engine on its own port, imports Sepulcra's Lex slice, validates it, simulates
//! it (twice for determinism; with a param override; resumed from a saved session), edits it as two
//! agents (refused broken edit with suggestion, versioned patch, stale version conflict,
//! `world_undo`, claim blocking), round-trips via `lex_export`/`lex_import` and
//! `world_save`/`world_load`, verifies bounded answers (`lex_get` paging via `next_ids`, large
//! `lex_export` to file, `to: "inline"` `too_large` refusal, file reuse, `import_file` round-trip),
//! and verifies `path_not_allowed` refusals on `lex_import` and `desync_compare`.

use std::path::Path;

use specula_core::Json;

use super::mcp::{exe_path, first_text, Mcp, ProcEngine, Tally};
use super::{at, text, Cx};
use crate::run::root;

const SET: &str = "sepulcra_slice";
const EXPECTED_LEX_TOOLS: &[&str] = &[
    "lex_edit",
    "lex_export",
    "lex_get",
    "lex_import",
    "lex_list",
    "lex_live",
    "lex_schema",
    "lex_session",
    "lex_simulate",
    "lex_validate",
];

fn defended_commands() -> Vec<Json> {
    let entries: [(u64, &str, Json); 8] = [
        (
            0,
            "place",
            Json::obj([("site", Json::from("top:10,14")), ("stone", Json::from("warding_1"))]),
        ),
        (
            0,
            "place",
            Json::obj([("site", Json::from("top:8,15")), ("stone", Json::from("rune_pillar_1"))]),
        ),
        (
            600,
            "place",
            Json::obj([("site", Json::from("top:10,15")), ("stone", Json::from("brazier_1"))]),
        ),
        (
            1500,
            "place",
            Json::obj([("site", Json::from("top:10,15")), ("stone", Json::from("brazier_1"))]),
        ),
        (2100, "upgrade", Json::obj([("stone", Json::from("top:10,14"))])),
        (2400, "call_wave", Json::obj([] as [(&str, Json); 0])),
        (2700, "upgrade", Json::obj([("stone", Json::from("top:8,15"))])),
        (3300, "upgrade", Json::obj([("stone", Json::from("top:10,15"))])),
    ];
    entries
        .into_iter()
        .map(|(tick, command, args)| {
            Json::obj([
                ("tick", Json::Num(tick as f64)),
                ("command", Json::from(command)),
                ("args", args),
            ])
        })
        .collect()
}

fn build_sim_args(commands: &[Json], params: Option<Json>) -> Json {
    let mut pairs = vec![
        ("set", Json::from(SET)),
        ("seed", Json::Num(7.0)),
        ("ticks", Json::Num(20000.0)),
        ("commands", Json::arr(commands.iter().cloned())),
        (
            "expect",
            Json::arr([Json::from("res.tombstones > 0"), Json::from("waves.all_cleared")]),
        ),
        (
            "watch",
            Json::arr([Json::from("res.dust"), Json::from("count(enemy)")]),
        ),
        ("sample_every", Json::Num(600.0)),
    ];
    if let Some(p) = params {
        pairs.push(("params", p));
    }
    Json::obj(pairs)
}

fn build_bigset() -> Json {
    let notes = "z".repeat(14_000);
    let mut items = Vec::with_capacity(120);
    for i in 0..120usize {
        items.push((
            format!("d{i:03}"),
            Json::obj([
                ("kind", Json::from("param")),
                ("type", Json::from("int")),
                ("value", Json::Num(1.0)),
                ("notes", Json::from(notes.as_str())),
            ]),
        ));
    }
    Json::obj([
        ("lex", Json::Num(1.0)),
        ("name", Json::from("bigset")),
        ("tick_hz", Json::Num(30.0)),
        ("items", Json::Obj(items)),
    ])
}

fn sorted_item_keys(doc: &Json) -> Vec<String> {
    let mut keys: Vec<String> = doc
        .get("items")
        .and_then(Json::as_object)
        .map(|pairs| pairs.iter().map(|(k, _)| k.clone()).collect())
        .unwrap_or_default();
    keys.sort();
    keys
}

fn call_text(m: &mut Mcp, tool: &str, args: Json) -> Result<String, String> {
    let res = m.call(tool, args)?;
    first_text(&res)
        .map(str::to_owned)
        .ok_or_else(|| format!("{tool}: result has no text content"))
}

fn bad_import_paths(secret: &Path, filed_path: &str) -> Vec<String> {
    let missing = secret
        .parent()
        .map(|p| p.join("missing.json"))
        .unwrap_or_else(|| secret.to_path_buf());
    vec![
        secret.to_string_lossy().into_owned(),
        missing.to_string_lossy().into_owned(),
        filed_path.to_owned(),
        "../outside/secret.json".to_owned(),
        r"\\localhost\c$\x.json".to_owned(),
        r"\\?\C:\x.json".to_owned(),
        "C:x.json".to_owned(),
    ]
}

fn run_checks(m_ann: &mut Mcp, m_bob: &mut Mcp, work: &Path, t: &mut Tally<'_>) -> Result<(), String> {
    let mut lex_tools: Vec<String> = m_ann
        .tools()?
        .into_iter()
        .filter(|n| n.starts_with("lex_"))
        .collect();
    lex_tools.sort();
    let expected: Vec<String> = EXPECTED_LEX_TOOLS.iter().map(|s| (*s).to_owned()).collect();
    t.check(lex_tools == expected, format!("10 lex tools listed: {lex_tools:?}"));

    let idx = m_ann.json("lex_schema", Json::obj([] as [(&str, Json); 0]))?;
    let has_archetype = idx
        .get("kinds")
        .and_then(Json::as_array)
        .is_some_and(|kinds| kinds.iter().any(|k| text(k, "name") == Some("archetype")));
    t.check(has_archetype, "lex_schema lists the item kinds");

    let slice_path = root().join("games/sepulcra/lex/slice.lex.json");
    let slice_text =
        std::fs::read_to_string(&slice_path).map_err(|e| format!("{}: {e}", slice_path.display()))?;
    let doc = Json::parse(&slice_text).map_err(|e| format!("{}: {e}", slice_path.display()))?;
    let doc_item_count = doc.get("items").and_then(Json::as_object).map_or(0, |p| p.len());

    let imported = m_ann.json(
        "lex_import",
        Json::obj([("set", Json::from(SET)), ("document", doc.clone())]),
    )?;
    t.check(
        imported.get("valid").and_then(Json::as_bool) == Some(true)
            && imported.get("items").and_then(Json::as_u64) == Some(doc_item_count as u64),
        format!("imported the slice: {doc_item_count} items, valid"),
    );

    let v = m_ann.json("lex_validate", Json::obj([("set", Json::from(SET))]))?;
    t.check(
        v.get("valid").and_then(Json::as_bool) == Some(true)
            && v.get("errors").and_then(Json::as_u64) == Some(0),
        "lex_validate: no errors",
    );
    let has_start_dust = v
        .get("params")
        .and_then(Json::as_array)
        .is_some_and(|params| params.iter().any(|p| text(p, "id") == Some("start_dust")));
    t.check(has_start_dust, "params are listed for the balance lab");

    let commands = defended_commands();
    let sim_args = build_sim_args(&commands, None);
    let a = m_ann.json("lex_simulate", sim_args.clone())?;
    let b = m_bob.json("lex_simulate", sim_args.clone())?;
    let a_hash = a.get("hash").and_then(Json::as_str).unwrap_or("");
    let b_hash = b.get("hash").and_then(Json::as_str).unwrap_or("");
    let outcome_won = text(&a, "outcome.result") == Some("won");
    t.check(
        outcome_won,
        format!(
            "simulated to an outcome: {} at {} s",
            a.get("outcome").map_or_else(|| "null".to_owned(), Json::to_string),
            a.get("seconds").map_or_else(|| "?".to_owned(), Json::to_string),
        ),
    );
    t.check(!a_hash.is_empty() && a_hash == b_hash, format!("two agents' runs agree: hash {a_hash}"));
    t.check(a.get("expect_passed").and_then(Json::as_bool) == Some(true), "expectations hold");
    let sample_len = a.get("samples").and_then(Json::as_array).map_or(usize::MAX, <[Json]>::len);
    t.check(sample_len <= 201, format!("bounded samples: {sample_len}"));
    t.cx.say(format!(
        "   wall time {} ms for {} ticks; rejections {}",
        a.get("wall_ms").map_or_else(|| "?".to_owned(), Json::to_string),
        a.get("tick").map_or_else(|| "?".to_owned(), Json::to_string),
        at(&a, "commands.refused").map_or_else(|| "?".to_owned(), Json::to_string),
    ));

    let poor_args = build_sim_args(&commands, Some(Json::obj([("start_dust", Json::Num(0.0))])));
    let poor = m_ann.json("lex_simulate", poor_args)?;
    let poor_hash = poor.get("hash").and_then(Json::as_str).unwrap_or("");
    let a_refused = at(&a, "commands.refused").and_then(Json::as_u64).unwrap_or(0);
    let poor_refused = at(&poor, "commands.refused").and_then(Json::as_u64).unwrap_or(0);
    t.check(
        poor_hash != a_hash && poor_refused > a_refused,
        "a param override changes the run (more refusals with no starting dust)",
    );

    m_ann.json(
        "lex_simulate",
        Json::obj([
            ("set", Json::from(SET)),
            ("seed", Json::Num(7.0)),
            ("ticks", Json::Num(1500.0)),
            ("commands", Json::arr(commands.iter().cloned())),
            ("save_as", Json::from("mid")),
        ]),
    )?;
    let later_cmds: Vec<Json> = commands
        .iter()
        .filter(|c| c.get("tick").and_then(Json::as_u64).unwrap_or(0) >= 1500)
        .cloned()
        .collect();
    let cont = m_ann.json(
        "lex_simulate",
        Json::obj([
            ("set", Json::from(SET)),
            ("from", Json::from("mid")),
            ("ticks", Json::Num(18500.0)),
            ("commands", Json::arr(later_cmds)),
        ]),
    )?;
    t.check(
        cont.get("hash").and_then(Json::as_str) == Some(a_hash),
        "a saved run continued to the end matches the run in one go",
    );

    let insp = m_ann.json(
        "lex_session",
        Json::obj([
            ("action", Json::from("inspect")),
            ("name", Json::from("mid")),
            ("tag", Json::from("stone")),
        ]),
    )?;
    let stones: Vec<&str> = insp
        .get("entities")
        .and_then(Json::as_array)
        .map(|arr| arr.iter().filter_map(|e| text(e, "archetype")).collect())
        .unwrap_or_default();
    t.check(stones.len() >= 2, format!("lex_session inspects the stones: {stones:?}"));

    // Edits: a broken one is refused with the fix.
    let bad = m_ann.refused(
        "lex_edit",
        Json::obj([
            ("set", Json::from(SET)),
            (
                "ops",
                Json::arr([Json::obj([
                    ("op", Json::from("patch")),
                    ("id", Json::from("warding_1")),
                    ("set", Json::obj([("behaviours[0].range", Json::from("7"))])),
                ])]),
            ),
        ]),
    )?;
    let sugg = text(&bad, "diagnostics.0.suggestion").unwrap_or("");
    t.check(
        text(&bad, "error") == Some("invalid") && sugg.contains("7m"),
        format!("a range without a unit is refused: {sugg}"),
    );

    let got_warding = m_ann.json(
        "lex_get",
        Json::obj([("set", Json::from(SET)), ("ids", Json::arr([Json::from("warding_1")]))]),
    )?;
    let cur = at(&got_warding, "items.0")
        .ok_or_else(|| "lex_get missing items.0 for warding_1".to_owned())?;
    let cur_ver = cur
        .get("version")
        .and_then(Json::as_u64)
        .ok_or_else(|| "warding_1 missing version".to_owned())?;

    let patched = m_ann.json(
        "lex_edit",
        Json::obj([
            ("set", Json::from(SET)),
            (
                "ops",
                Json::arr([Json::obj([
                    ("op", Json::from("patch")),
                    ("id", Json::from("warding_1")),
                    ("set", Json::obj([("behaviours[0].range", Json::from("7.5m"))])),
                    ("expect_version", Json::Num(cur_ver as f64)),
                ])]),
            ),
        ]),
    )?;
    t.check(
        patched.get("valid").and_then(Json::as_bool) == Some(true)
            && at(&patched, "changes.0.version").and_then(Json::as_u64) == Some(cur_ver + 1),
        "a versioned patch applies",
    );

    let stale = m_bob.refused(
        "lex_edit",
        Json::obj([
            ("set", Json::from(SET)),
            (
                "ops",
                Json::arr([Json::obj([
                    ("op", Json::from("patch")),
                    ("id", Json::from("warding_1")),
                    ("set", Json::obj([("attributes.cost", Json::Num(55.0))])),
                    ("expect_version", Json::Num(cur_ver as f64)),
                ])]),
            ),
        ]),
    )?;
    t.check(text(&stale, "error") == Some("version_conflict"), "a stale version is refused");

    let hist = m_ann.json(
        "world_history",
        Json::obj([("path_prefix", Json::from(format!("/lex/{SET}/warding_1").as_str()))]),
    )?;
    let hist_len = hist.get("entries").and_then(Json::as_array).map_or(0, <[Json]>::len);
    t.check(hist_len >= 1, "the edit is in world_history");

    m_ann.json("world_undo", Json::obj([] as [(&str, Json); 0]))?;
    let after = m_ann.json(
        "lex_get",
        Json::obj([("set", Json::from(SET)), ("ids", Json::arr([Json::from("warding_1")]))]),
    )?;
    t.check(
        text(&after, "items.0.item.behaviours.0.range") == Some("7m"),
        "world_undo reverted the patch",
    );

    // Claims.
    m_ann.json("claim_take", Json::obj([("path", Json::from(format!("/lex/{SET}").as_str()))]))?;
    let blocked = m_bob.refused(
        "lex_edit",
        Json::obj([
            ("set", Json::from(SET)),
            (
                "ops",
                Json::arr([Json::obj([
                    ("op", Json::from("patch")),
                    ("id", Json::from("dust")),
                    ("set", Json::obj([("start", Json::Num(999.0))])),
                ])]),
            ),
        ]),
    )?;
    t.check(text(&blocked, "error") == Some("claimed"), "another agent's claim blocks the edit");
    m_ann.json("claim_release", Json::obj([("all", Json::Bool(true))]))?;

    // Text round trips.
    let exported_txt = call_text(m_ann, "lex_export", Json::obj([("set", Json::from(SET))]))?;
    let exported = Json::parse(&exported_txt).map_err(|e| format!("lex_export JSON: {e}"))?;
    let same = m_ann.json(
        "lex_import",
        Json::obj([("set", Json::from(SET)), ("document", exported)]),
    )?;
    t.check(
        same.get("changes").and_then(Json::as_array).is_some_and(<[Json]>::is_empty),
        "re-importing the export changes nothing",
    );

    m_ann.json("world_save", Json::obj([("name", Json::from("lexcheck"))]))?;
    m_ann.json(
        "world_load",
        Json::obj([("name", Json::from("lexcheck")), ("force", Json::Bool(true))]),
    )?;
    let listed = m_ann.json(
        "lex_list",
        Json::obj([("set", Json::from(SET)), ("kind", Json::from("archetype"))]),
    )?;
    let listed_len = listed.get("items").and_then(Json::as_array).map_or(0, <[Json]>::len);
    t.check(
        listed.get("total").and_then(Json::as_u64) == Some(doc_item_count as u64) && listed_len > 5,
        "the set survives world_save / world_load",
    );
    let again = m_ann.json("lex_simulate", sim_args)?;
    t.check(
        again.get("hash").and_then(Json::as_str) == Some(a_hash),
        "and simulates to the same hash",
    );

    // Bounded answers (F1; the M3 audit's worst case): a set of 120 items of ~14 KB each.
    let big = build_bigset();
    let big_keys = sorted_item_keys(&big);
    m_ann.json(
        "lex_import",
        Json::obj([
            ("set", Json::from("bigset")),
            ("document", big),
            ("allow_errors", Json::Bool(true)),
        ]),
    )?;
    let ids: Vec<String> = (0..50usize).map(|i| format!("d{i:03}")).collect();
    let got = call_text(
        m_ann,
        "lex_get",
        Json::obj([
            ("set", Json::from("bigset")),
            ("ids", Json::arr(ids.iter().map(|s| Json::from(s.as_str())))),
        ]),
    )?;
    let mut page = Json::parse(&got).map_err(|e| format!("lex_get bigset JSON: {e}"))?;
    let first_items = page.get("items").and_then(Json::as_array).map_or(0, <[Json]>::len);
    let first_next = page.get("next_ids").and_then(Json::as_array).map_or(0, <[Json]>::len);
    let omitted = page.get("omitted").and_then(Json::as_u64).unwrap_or(u64::MAX);
    t.check(
        got.len() < 80_000 && first_next > 0 && omitted == first_next as u64,
        format!(
            "lex_get answers {} bytes with {first_items} items and names the other {omitted}",
            got.len()
        ),
    );
    let mut seen: Vec<String> = page
        .get("items")
        .and_then(Json::as_array)
        .map(|arr| arr.iter().filter_map(|it| text(it, "id").map(str::to_owned)).collect())
        .unwrap_or_default();
    for _ in 0..60 {
        let next_ids: Vec<Json> = page
            .get("next_ids")
            .and_then(Json::as_array)
            .map(<[Json]>::to_vec)
            .unwrap_or_default();
        if next_ids.is_empty() {
            break;
        }
        page = m_ann.json(
            "lex_get",
            Json::obj([("set", Json::from("bigset")), ("ids", Json::Arr(next_ids))]),
        )?;
        if let Some(arr) = page.get("items").and_then(Json::as_array) {
            seen.extend(arr.iter().filter_map(|it| text(it, "id").map(str::to_owned)));
        }
    }
    t.check(seen == ids, "next_ids pages through every id asked for, in order");

    let small = call_text(m_ann, "lex_export", Json::obj([("set", Json::from(SET))]))?;
    let small_ok = Json::parse(&small)
        .ok()
        .and_then(|j| j.get("items").and_then(Json::as_object).map(|p| !p.is_empty()))
        .unwrap_or(false);
    t.check(small_ok, format!("a small set exports inline ({} bytes)", small.len()));

    let out_txt = call_text(m_ann, "lex_export", Json::obj([("set", Json::from("bigset"))]))?;
    let filed = Json::parse(&out_txt).map_err(|e| format!("lex_export bigset JSON: {e}"))?;
    let filed_path = text(&filed, "file").unwrap_or("");
    let filed_bytes = filed.get("bytes").and_then(Json::as_u64).unwrap_or(0);
    let filed_name = Path::new(filed_path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    t.check(
        out_txt.len() < 2000 && !filed_path.is_empty() && filed_bytes > 64 * 1024,
        format!("a big set ({filed_bytes} bytes) exports to a file: {filed_name}"),
    );
    let file_keys = if !filed_path.is_empty() {
        let raw = std::fs::read_to_string(filed_path)
            .map_err(|e| format!("{filed_path}: {e}"))?;
        let parsed = Json::parse(&raw).map_err(|e| format!("{filed_path}: {e}"))?;
        sorted_item_keys(&parsed)
    } else {
        Vec::new()
    };
    t.check(file_keys == big_keys, "the file holds the whole document");

    let refused_inline = m_ann.refused(
        "lex_export",
        Json::obj([("set", Json::from("bigset")), ("to", Json::from("inline"))]),
    )?;
    t.check(
        text(&refused_inline, "error") == Some("too_large"),
        "to: inline past 64 KB is refused with too_large",
    );

    let again_txt = call_text(m_ann, "lex_export", Json::obj([("set", Json::from("bigset"))]))?;
    let again_out = Json::parse(&again_txt).map_err(|e| format!("lex_export bigset 2: {e}"))?;
    t.check(
        text(&again_out, "file") == Some(filed_path) && !filed_path.is_empty(),
        "the same document again reuses its file",
    );

    let import_file = text(&filed, "import_file").unwrap_or("");
    let back = m_ann.json(
        "lex_import",
        Json::obj([
            ("set", Json::from("bigset")),
            ("file", Json::from(import_file)),
            ("allow_errors", Json::Bool(true)),
        ]),
    )?;
    t.check(
        back.get("changes").and_then(Json::as_array).is_some_and(<[Json]>::is_empty),
        "lex_import {file: import_file} of the export changes nothing",
    );

    // Only files under the engine's own folders, and nothing said about any other (review probe).
    let secret = work.join("outside").join("secret.json");
    if let Some(parent) = secret.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    let secret_doc = Json::obj([
        ("lex", Json::Num(1.0)),
        ("tick_hz", Json::Num(30.0)),
        (
            "items",
            Json::obj([(
                "password",
                Json::obj([("kind", Json::from("param")), ("value", Json::from("hunter2"))]),
            )]),
        ),
    ]);
    std::fs::write(&secret, secret_doc.to_string())
        .map_err(|e| format!("{}: {e}", secret.display()))?;
    for bad in bad_import_paths(&secret, filed_path) {
        let e = m_ann.refused(
            "lex_import",
            Json::obj([
                ("set", Json::from("probe")),
                ("file", Json::from(bad.as_str())),
                ("dry_run", Json::Bool(true)),
            ]),
        )?;
        let dump = e.to_string();
        t.check(
            text(&e, "error") == Some("path_not_allowed")
                && !dump.contains("hunter2")
                && !dump.contains("missing"),
            format!("lex_import {{file: {bad:?}}} is refused with path_not_allowed and says nothing about it"),
        );
    }
    let secret_s = secret.to_string_lossy().into_owned();
    let e = m_ann.refused(
        "desync_compare",
        Json::obj([("a", Json::from(secret_s.as_str())), ("b", Json::from("live"))]),
    )?;
    t.check(
        text(&e, "error") == Some("path_not_allowed"),
        "desync_compare refuses a trace file outside the engine's folders too",
    );
    Ok(())
}

pub fn lex_check(cx: &mut Cx) -> Result<String, String> {
    let exe = exe_path("specula", false);
    if !exe.is_file() {
        return Err(format!("{} not found (cargo build -p specula)", exe.display()));
    }
    let work = cx.out.clone();
    std::fs::create_dir_all(&work).map_err(|e| format!("{}: {e}", work.display()))?;
    let worlds_s = work.join("worlds").to_string_lossy().into_owned();
    let caps_s = work.join("captures").to_string_lossy().into_owned();
    let mut eng = ProcEngine::start(
        &exe,
        cx.port,
        &work.join("engine.log"),
        &[
            "--headless",
            "--lead",
            "ann",
            "--worlds",
            &worlds_s,
            "--captures",
            &caps_s,
        ],
        &work,
    )?;
    let mut t = Tally::new(cx);
    let res = (|| -> Result<(), String> {
        let mut ann = eng.mcp("lex-check-ann")?;
        let mut bob = eng.mcp("lex-check-bob")?;
        ann.hello("ann", "lead", None)?;
        bob.hello("bob", "builder", None)?;
        let out = run_checks(&mut ann, &mut bob, &work, &mut t);
        ann.close();
        bob.close();
        out
    })();
    let _ = eng.stop()?;
    res?;
    t.finish("lex_check: all passed".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defended_commands_match_script_schedule() {
        let cmds = defended_commands();
        assert_eq!(cmds.len(), 8);
        assert_eq!(cmds[0].get("tick").and_then(Json::as_u64), Some(0));
        assert_eq!(text(&cmds[0], "command"), Some("place"));
        assert_eq!(text(&cmds[0], "args.stone"), Some("warding_1"));
        assert_eq!(cmds[5].get("tick").and_then(Json::as_u64), Some(2400));
        assert_eq!(text(&cmds[5], "command"), Some("call_wave"));
        assert_eq!(cmds[7].get("tick").and_then(Json::as_u64), Some(3300));
        assert_eq!(text(&cmds[7], "args.stone"), Some("top:10,15"));
    }

    #[test]
    fn bigset_and_bad_paths_preserve_bounds_and_probes() {
        let big = build_bigset();
        let keys = sorted_item_keys(&big);
        assert_eq!(keys.len(), 120);
        assert_eq!(keys[0], "d000");
        assert_eq!(keys[119], "d119");
        assert_eq!(
            text(&big, "items.d000.notes").map(str::len),
            Some(14_000)
        );

        let secret = Path::new("/tmp/work/outside/secret.json");
        let bad = bad_import_paths(secret, "/tmp/export.json");
        assert_eq!(bad.len(), 7);
        assert!(bad.iter().any(|p| p == "../outside/secret.json"));
        assert!(bad.iter().any(|p| p == r"\\localhost\c$\x.json"));
        assert!(bad.iter().any(|p| p == r"\\?\C:\x.json"));
        assert!(bad.iter().any(|p| p == "C:x.json"));
    }

    #[test]
    fn sim_args_include_expected_watches_and_optional_params() {
        let cmds = defended_commands();
        let base = build_sim_args(&cmds, None);
        assert!(base.get("params").is_none());
        assert_eq!(base.get("seed").and_then(Json::as_u64), Some(7));
        assert_eq!(base.get("ticks").and_then(Json::as_u64), Some(20000));
        assert_eq!(base.get("sample_every").and_then(Json::as_u64), Some(600));

        let with_p = build_sim_args(&cmds, Some(Json::obj([("start_dust", Json::Num(0.0))])));
        assert_eq!(at(&with_p, "params.start_dust").and_then(Json::as_u64), Some(0));
    }
}
