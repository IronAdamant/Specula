//! `l10n_check`: live check of localisation on Sepulcra (`docs/design/LOCALISATION.md`), ported
//! from `scripts/l10n_check.py`.
//!
//! Covers two engines:
//! 1. **Flow.** On a scratch copy of `games/sepulcra/assets` with `de.json` removed: translator
//!    creates `de`, lead posts `l10n_tasks`, translator claims the table, five refusals hold
//!    (`placeholders`, `unknown_key`, `invalid_value`, `claimed`, `invalid_argument`), bulk writes
//!    all German strings (200 per call) and asserts byte-for-byte parity with the committed
//!    `de.json`, verifies `not_reviewer` refusals (`l10n_set` and `project_patch`), reviewer
//!    reviews 5 keys, source change marks `hud.carve` stale, reviewing stale is refused,
//!    re-translating clears stale, `world_undo` reverts it, `l10n_check` finds zero table/hardcoded
//!    errors, full `ui_pass` holds in `en`, `de`, and `qps-ploc` at start and busy states across
//!    all displays/scales, Language button switches to `de` showing `"Deutsch"`, and `ui_frame`
//!    captures are recorded.
//! 2. **Review R2 probes (`--strict-budget`).** HUD shows zero raw `@key` texts, plain agent
//!    cannot relabel a reviewed table (`not_reviewer`), unparseable table is refused even with
//!    `allow_errors`, and pseudo-locale checks over a ~3,700+ key table cause zero `engine.stall`
//!    incidents.

use std::path::Path;
use std::time::Duration;

use specula_core::Json;

use super::mcp::{copy_tree, exe_path, remove_tree, Mcp, ProcEngine, Tally};
use super::{at, text, Cx};
use crate::run::root;

const ADAPTER: &str = "integrated";
const DE_PATH: &str = "assets/strings/de.json";
const UI_SCALES: &[f64] = &[0.8, 0.9, 1.0, 1.15, 1.3, 1.5];
const TARGETS: &[&str] = &["deck", "1080p", "4k", "16:10", "ultrawide"];
const GROUPS: &[&[&str]] = &[
    &["hud"],
    &["hud", "radial"],
    &["hud", "pause"],
    &["hud", "pause", "settings"],
    &["hud", "pause", "controls"],
    &["hud", "pause", "saves"],
    &["hud", "pause", "confirm"],
    &["hud", "victory"],
    &["hud", "defeat"],
    &["title"],
];
const UI_RULES: &[&str] = &[
    "legibility",
    "contrast",
    "non_text_contrast",
    "overlap",
    "offscreen",
    "overflow",
    "text_overflow",
    "missing_glyph",
    "touch_target",
    "focus_reachability",
    "focus_scope",
    "gamepad_access",
    "unbound",
    "unknown_texture",
    "untranslated",
    "missing_key",
    "hardcoded",
];

fn ascii_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c.is_ascii() {
            out.push(c);
        } else {
            let code = c as u32;
            if code <= 0xFFFF {
                out.push_str(&format!("\\u{code:04x}"));
            } else {
                out.push_str(&format!("\\U{code:08x}"));
            }
        }
    }
    out
}

fn short_ascii(v: &Json, limit: usize) -> String {
    let s: String = v.to_string().chars().take(limit).collect();
    ascii_escape(&s)
}

fn expect_error(
    m: &mut Mcp,
    tool: &str,
    args: Json,
    code: &str,
    label: &str,
    t: &mut Tally<'_>,
) -> Result<Json, String> {
    let (is_err, j) = m.call_json(tool, args)?;
    let got = text(&j, "error");
    if !is_err || got != Some(code) {
        let kind = if is_err {
            format!("error {}", got.unwrap_or("none"))
        } else {
            "success".to_owned()
        };
        t.check(
            false,
            ascii_escape(&format!("{label}: expected {code}, got {kind}: {}", short_ascii(&j, 300))),
        );
    } else {
        t.check(true, ascii_escape(&format!("{label}: {code}")));
    }
    Ok(j)
}

fn act(m: &mut Mcp, mut args: Json, t: &mut Tally<'_>) -> Result<(bool, Json), String> {
    let mut last = Json::Null;
    for _ in 0..50 {
        let (is_err, j) = m.call_json("ui_act", args.clone())?;
        last = j.clone();
        let rest = j.get("rest").cloned();
        let has_rest = rest
            .as_ref()
            .is_some_and(|r| !r.is_null() && r.as_array().is_none_or(|a| !a.is_empty()));
        if is_err || !has_rest {
            return Ok((is_err, j));
        }
        if let Some(r) = rest {
            args.set("steps", r);
        }
    }
    t.check(false, format!("ui_act never finished: {}", short_ascii(&last, 300)));
    Ok((true, last))
}

fn entries_of(table: &Json) -> Vec<(String, Json)> {
    let Some(pairs) = table.get("strings").and_then(Json::as_object) else {
        return Vec::new();
    };
    pairs
        .iter()
        .map(|(k, v)| {
            let cleaned = match v {
                Json::Obj(fields) => Json::Obj(
                    fields
                        .iter()
                        .filter(|(fk, _)| fk != "status" && fk != "src")
                        .cloned()
                        .collect(),
                ),
                other => other.clone(),
            };
            (k.clone(), cleaned)
        })
        .collect()
}

fn write_all(
    m: &mut Mcp,
    locale: &str,
    entries: &[(String, Json)],
    create_name: Option<&str>,
    t: &mut Tally<'_>,
) -> Result<Option<Json>, String> {
    let mut last = None;
    for (idx, chunk) in entries.chunks(200).enumerate() {
        let start = idx * 200;
        let obj = Json::Obj(chunk.to_vec());
        let mut pairs = vec![("locale", Json::from(locale)), ("entries", obj)];
        if idx == 0 {
            if let Some(name) = create_name {
                pairs.push(("create", Json::obj([("name", Json::from(name))])));
            }
        }
        let (is_err, j) = m.call_json("l10n_set", Json::obj(pairs))?;
        if is_err {
            t.check(
                false,
                format!(
                    "l10n_set {locale} [{start}..{}]: {}",
                    start + chunk.len(),
                    short_ascii(&j, 400)
                ),
            );
            return Ok(None);
        }
        last = Some(j);
    }
    Ok(last)
}

fn json_groups() -> Json {
    Json::arr(GROUPS.iter().map(|g| Json::arr(g.iter().map(|&s| Json::from(s)))))
}

fn json_targets() -> Json {
    Json::arr(TARGETS.iter().map(|&s| Json::from(s)))
}

fn scale_split() -> (Vec<f64>, Vec<f64>) {
    let larger = UI_SCALES.iter().copied().filter(|&s| s >= 1.0).collect();
    let smaller = UI_SCALES.iter().copied().filter(|&s| s < 1.0).collect();
    (larger, smaller)
}

fn ui_pass(m: &mut Mcp, label: &str, locales: &[&str], t: &mut Tally<'_>) -> Result<Json, String> {
    let (larger, smaller) = scale_split();
    let rules_all: Vec<&str> = UI_RULES.to_vec();
    let rules_no_leg: Vec<&str> = UI_RULES
        .iter()
        .copied()
        .filter(|&r| r != "legibility")
        .collect();
    type GroupTotal = (String, u64, u64, Vec<(String, u64, u64)>);
    let mut totals: Vec<GroupTotal> = Vec::new();

    for (scales, rules) in [(&larger, &rules_all), (&smaller, &rules_no_leg)] {
        let args = Json::obj([
            ("locales", Json::arr(locales.iter().map(|&s| Json::from(s)))),
            ("groups", json_groups()),
            ("targets", json_targets()),
            ("scales", Json::arr(scales.iter().map(|&s| Json::Num(s)))),
            ("rules", Json::arr(rules.iter().map(|&s| Json::from(s)))),
            ("max_findings", Json::Num(40.0)),
        ]);
        let (is_err, j) = m.call_json("l10n_check", args)?;
        if is_err {
            t.check(false, format!("{label} l10n_check: {}", short_ascii(&j, 500)));
            continue;
        }
        if let Some(locs) = at(&j, "ui.locales").and_then(Json::as_array) {
            for loc in locs {
                let name = text(loc, "locale").unwrap_or("?").to_owned();
                let errs = loc.get("errors").and_then(Json::as_u64).unwrap_or(0);
                let warns = loc.get("warnings").and_then(Json::as_u64).unwrap_or(0);
                let slot = match totals.iter().position(|(n, _, _, _)| n == &name) {
                    Some(i) => &mut totals[i],
                    None => {
                        totals.push((name.clone(), 0, 0, Vec::new()));
                        let last = totals.len() - 1;
                        &mut totals[last]
                    }
                };
                slot.1 += errs;
                slot.2 += warns;
                if let Some(by_rule) = loc.get("by_rule").and_then(Json::as_object) {
                    for (rule, counts) in by_rule {
                        let re = counts.get("errors").and_then(Json::as_u64).unwrap_or(0);
                        let rw = counts.get("warnings").and_then(Json::as_u64).unwrap_or(0);
                        if let Some(rs) = slot.3.iter_mut().find(|(rn, _, _)| rn == rule) {
                            rs.1 += re;
                            rs.2 += rw;
                        } else {
                            slot.3.push((rule.clone(), re, rw));
                        }
                    }
                }
                if let Some(findings) = loc.get("findings").and_then(Json::as_array) {
                    for f in findings {
                        if text(f, "severity") == Some("error") {
                            t.check(
                                false,
                                ascii_escape(&format!(
                                    "{label} {name} [{}] {} {} {}:{} {}",
                                    text(f, "rule").unwrap_or("?"),
                                    text(f, "group").unwrap_or("?"),
                                    text(f, "target").unwrap_or("?"),
                                    text(f, "screen").unwrap_or("?"),
                                    text(f, "widget").unwrap_or("?"),
                                    text(f, "message").unwrap_or(""),
                                )),
                            );
                        }
                    }
                }
            }
        }
        if at(&j, "tables.errors").and_then(Json::as_u64).unwrap_or(0) > 0 {
            if let Some(findings) = at(&j, "tables.findings").and_then(Json::as_array) {
                for f in findings {
                    if text(f, "severity") == Some("error") {
                        t.check(
                            false,
                            ascii_escape(&format!(
                                "{label} tables [{}] {} {} {}",
                                text(f, "rule").unwrap_or("?"),
                                text(f, "locale").unwrap_or("?"),
                                text(f, "key").unwrap_or("?"),
                                text(f, "message").unwrap_or(""),
                            )),
                        );
                    }
                }
            }
        }
    }

    let mut summary_pairs = Vec::new();
    for (loc, errs, warns, by_rule) in totals {
        let by_rule_json = Json::Obj(
            by_rule
                .into_iter()
                .map(|(r, re, rw)| {
                    (
                        r,
                        Json::obj([("errors", Json::Num(re as f64)), ("warnings", Json::Num(rw as f64))]),
                    )
                })
                .collect(),
        );
        t.cx.say(format!(
            "{label}: {loc}: {errs} errors, {warns} warnings over {} groups x {} displays x {} scales; {by_rule_json}",
            GROUPS.len(),
            TARGETS.len(),
            UI_SCALES.len()
        ));
        summary_pairs.push((
            loc,
            Json::obj([
                ("errors", Json::Num(errs as f64)),
                ("warnings", Json::Num(warns as f64)),
                ("by_rule", by_rule_json),
            ]),
        ));
    }
    Ok(Json::Obj(summary_pairs))
}

fn capture(m: &mut Mcp, name: &str, caps: &mut Vec<Json>, t: &mut Tally<'_>) -> Result<(), String> {
    let (is_err, j) = m.call_json(
        "ui_frame",
        Json::obj([(
            "display",
            Json::obj([("size", Json::arr([Json::Num(1280.0), Json::Num(800.0)]))]),
        )]),
    )?;
    if is_err {
        t.check(false, format!("ui_frame {name}: {}", short_ascii(&j, 300)));
        return Ok(());
    }
    let path = text(&j, "image.path").unwrap_or("");
    let pkt = text(&j, "image.packet_path").unwrap_or("");
    caps.push(Json::obj([
        ("label", Json::from(name)),
        ("path", if path.is_empty() { Json::Null } else { Json::from(path) }),
        ("packet", if pkt.is_empty() { Json::Null } else { Json::from(pkt) }),
    ]));
    t.cx.say(format!("  capture {name}: {path}"));
    Ok(())
}

fn collect_texts(node: &Json, out: &mut Vec<String>) {
    match node {
        Json::Obj(pairs) => {
            for (k, v) in pairs {
                if k == "text" {
                    if let Some(s) = v.as_str() {
                        out.push(s.to_owned());
                    }
                }
                collect_texts(v, out);
            }
        }
        Json::Arr(items) => {
            for item in items {
                collect_texts(item, out);
            }
        }
        _ => {}
    }
}

fn flow(
    exe: &Path,
    port: u64,
    out: &Path,
    assets_src: &Path,
    de_src: &Path,
    t: &mut Tally<'_>,
) -> Result<Vec<(String, Json)>, String> {
    let work = out.join("work");
    if work.exists() {
        remove_tree(&work)?;
    }
    let assets = work.join("assets");
    copy_tree(assets_src, &assets)?;
    let committed =
        std::fs::read_to_string(de_src).map_err(|e| format!("{}: {e}", de_src.display()))?;
    let committed_json =
        Json::parse(&committed).map_err(|e| format!("{}: {e}", de_src.display()))?;
    let de_entries = entries_of(&committed_json);
    let _ = std::fs::remove_file(assets.join("strings").join("de.json"));

    let assets_s = assets.to_string_lossy().into_owned();
    let caps_s = out.join("captures").to_string_lossy().into_owned();
    let worlds_s = work.join("worlds").to_string_lossy().into_owned();
    let saves_s = work.join("saves").to_string_lossy().into_owned();
    let mut eng = ProcEngine::start(
        exe,
        port,
        &out.join("engine.log"),
        &[
            "--headless",
            "--adapter",
            ADAPTER,
            "--assets",
            &assets_s,
            "--captures",
            &caps_s,
            "--worlds",
            &worlds_s,
            "--saves",
            &saves_s,
            "--lead",
            "director",
            "--reviewer",
            "rev",
            "--",
            "--seed",
            "7",
            "--mute",
            "--intro",
            "off",
        ],
        &work,
    )?;

    let mut summary = Vec::new();
    let res = (|| -> Result<(), String> {
        let mut lead = eng.mcp("director")?;
        let mut tr = eng.mcp("translator")?;
        let mut rev = eng.mcp("rev")?;
        let mut other = eng.mcp("other")?;
        lead.hello("director", "lead", None)?;
        tr.hello("translator", "translator", None)?;
        rev.hello("rev", "reviewer", None)?;
        other.hello("other", "builder", None)?;
        lead.json("time_control", Json::obj([("action", Json::from("pause"))]))?;

        let o = lead.json("l10n_get", Json::obj([] as [(&str, Json); 0]))?;
        let locs: Vec<&str> = o
            .get("tables")
            .and_then(Json::as_array)
            .map(|a| a.iter().filter_map(|x| text(x, "locale")).collect())
            .unwrap_or_default();
        let en_keys = at(&o, "tables.0.keys").and_then(Json::as_u64).unwrap_or(0);
        t.check(
            locs == ["en"] && text(&o, "source") == Some("en") && text(&o, "game_locale") == Some("en"),
            format!("one source table en ({en_keys} keys), the game shows en"),
        );

        let (first_key, first_val) = de_entries
            .first()
            .cloned()
            .ok_or_else(|| "committed de.json has no strings".to_owned())?;
        let (ce, cj) = tr.call_json(
            "l10n_set",
            Json::obj([
                ("locale", Json::from("de")),
                ("create", Json::obj([("name", Json::from("Deutsch"))])),
                ("entries", Json::Obj(vec![(first_key.clone(), first_val.clone())])),
            ]),
        )?;
        if ce {
            t.check(false, format!("create de: {}", short_ascii(&cj, 300)));
        }

        let (pe, plan) = lead.call_json(
            "l10n_tasks",
            Json::obj([("locales", Json::arr([Json::from("de")]))]),
        )?;
        t.check(!pe, format!("l10n_tasks posted a plan: {}", short_ascii(&plan, 160)));

        let tasks = lead.json("task_list", Json::obj([] as [(&str, Json); 0]))?;
        let titles: Vec<&str> = tasks
            .get("tasks")
            .and_then(Json::as_array)
            .map(|a| a.iter().filter_map(|tk| text(tk, "title")).collect())
            .unwrap_or_default();
        let has_translate = titles.iter().any(|s| s.starts_with("Translate") && s.contains("(de)"));
        let has_review = titles.iter().any(|s| s.starts_with("Review") && s.contains("(de)"));
        t.check(
            has_translate && has_review,
            ascii_escape(&format!("the board has translate/review tasks: {titles:?}")),
        );

        let claim = tr.json(
            "claim_take",
            Json::obj([
                ("path", Json::from(format!("/project/{DE_PATH}").as_str())),
                ("lease_s", Json::Num(600.0)),
            ]),
        )?;
        let claim_id = text(&claim, "id").unwrap_or("").to_owned();

        // Five refusals before the bulk write.
        expect_error(
            &mut tr,
            "l10n_set",
            Json::obj([
                ("locale", Json::from("de")),
                ("entries", Json::obj([("hud.wave_waves", Json::from("Welle {welle}/{waves}"))])),
            ]),
            "placeholders",
            "a placeholder that isn't the source's",
            t,
        )?;
        expect_error(
            &mut tr,
            "l10n_set",
            Json::obj([
                ("locale", Json::from("de")),
                ("entries", Json::obj([("hud.no_such", Json::from("x"))])),
            ]),
            "unknown_key",
            "a key the source lacks",
            t,
        )?;
        expect_error(
            &mut tr,
            "l10n_set",
            Json::obj([
                ("locale", Json::from("de")),
                (
                    "entries",
                    Json::obj([(
                        "hud.menu",
                        Json::obj([("text", Json::from("Menü")), ("status", Json::from("reviewed"))]),
                    )]),
                ),
            ]),
            "invalid_value",
            "status given by the caller",
            t,
        )?;
        expect_error(
            &mut other,
            "l10n_set",
            Json::obj([
                ("locale", Json::from("de")),
                ("entries", Json::obj([("hud.menu", Json::from("Menü"))])),
            ]),
            "claimed",
            "another agent writing the claimed table",
            t,
        )?;
        expect_error(
            &mut tr,
            "l10n_set",
            Json::obj([
                ("locale", Json::from("de")),
                ("entries", Json::Obj(vec![(first_key.clone(), first_val)])),
                ("review", Json::arr([Json::from(first_key.as_str())])),
            ]),
            "invalid_argument",
            "one key written and reviewed in one call",
            t,
        )?;

        // Write every string and compare byte-for-byte with committed de.json.
        write_all(&mut tr, "de", &de_entries, None, t)?;
        let made_path = assets.join("strings").join("de.json");
        let made =
            std::fs::read_to_string(&made_path).map_err(|e| format!("{}: {e}", made_path.display()))?;
        t.check(
            made.replace("\r\n", "\n") == committed.replace("\r\n", "\n"),
            "the table the tools made is the committed de.json, byte for byte",
        );

        let missing = tr.json(
            "l10n_get",
            Json::obj([
                ("locale", Json::from("de")),
                ("status", Json::from("missing")),
                ("limit", Json::Num(5.0)),
            ]),
        )?;
        let missing_total = missing.get("total").and_then(Json::as_u64).unwrap_or(u64::MAX);
        t.check(missing_total == 0, format!("no German string missing ({missing_total})"));

        // Reviews: translator may not; reviewer may.
        expect_error(
            &mut tr,
            "l10n_set",
            Json::obj([
                ("locale", Json::from("de")),
                ("review", Json::arr([Json::from("hud.menu")])),
            ]),
            "not_reviewer",
            "a translator reviewing (l10n_set)",
            t,
        )?;
        expect_error(
            &mut tr,
            "project_patch",
            Json::obj([
                ("path", Json::from(DE_PATH)),
                (
                    "ops",
                    Json::arr([Json::obj([
                        ("find", Json::from("\"hud.menu\": {\"text\": \"Menü\", \"src\": \"")),
                        (
                            "replace",
                            Json::from("\"hud.menu\": {\"text\": \"Menü\", \"status\": \"reviewed\", \"src\": \""),
                        ),
                    ])]),
                ),
            ]),
            "not_reviewer",
            "a translator reviewing (project_patch)",
            t,
        )?;
        tr.json("claim_release", Json::obj([("id", Json::from(claim_id.as_str()))]))?;

        let reviewed = [
            "hud.menu",
            "hud.wave_waves",
            "pause.resume",
            "settings.language",
            "language.name",
        ];
        let (re, rj) = rev.call_json(
            "l10n_set",
            Json::obj([
                ("locale", Json::from("de")),
                ("review", Json::arr(reviewed.iter().map(|&s| Json::from(s)))),
            ]),
        )?;
        if re {
            t.check(false, format!("the reviewer's review: {}", short_ascii(&rj, 300)));
        }
        let g = rev.json(
            "l10n_get",
            Json::obj([("locale", Json::from("de")), ("status", Json::from("reviewed"))]),
        )?;
        let rev_total = g.get("total").and_then(Json::as_u64).unwrap_or(0);
        t.check(
            rev_total == reviewed.len() as u64,
            format!("{rev_total} strings reviewed by the reviewer"),
        );

        // Source change marks translation stale; stale cannot be reviewed; re-translating clears it.
        lead.json(
            "l10n_set",
            Json::obj([
                ("locale", Json::from("en")),
                ("entries", Json::obj([("hud.carve", Json::from("Carve stone"))])),
            ]),
        )?;
        let stale = lead.json(
            "l10n_get",
            Json::obj([("locale", Json::from("de")), ("status", Json::from("stale"))]),
        )?;
        let stale_keys: Vec<&str> = stale
            .get("entries")
            .and_then(Json::as_array)
            .map(|a| a.iter().filter_map(|e| text(e, "key")).collect())
            .unwrap_or_default();
        t.check(stale_keys == ["hud.carve"], "hud.carve is stale after the source changed");
        expect_error(
            &mut rev,
            "l10n_set",
            Json::obj([
                ("locale", Json::from("de")),
                ("review", Json::arr([Json::from("hud.carve")])),
            ]),
            "stale",
            "reviewing a stale string",
            t,
        )?;
        let chk_stale = lead.json("l10n_check", Json::obj([("ui", Json::Bool(false))]))?;
        let names_stale = at(&chk_stale, "tables.findings")
            .and_then(Json::as_array)
            .is_some_and(|arr| {
                arr.iter()
                    .any(|f| text(f, "rule") == Some("stale") && text(f, "key") == Some("hud.carve"))
            });
        t.check(names_stale, "l10n_check names the stale string");
        tr.json(
            "l10n_set",
            Json::obj([
                ("locale", Json::from("de")),
                ("entries", Json::obj([("hud.carve", Json::from("Stein meißeln"))])),
            ]),
        )?;
        let still_stale = lead
            .json(
                "l10n_get",
                Json::obj([("locale", Json::from("de")), ("status", Json::from("stale"))]),
            )?
            .get("total")
            .and_then(Json::as_u64)
            .unwrap_or(u64::MAX);
        t.check(still_stale == 0, "translating again clears stale");

        // Undo takes the translation back.
        let (ue, uj) = tr.call_json("world_undo", Json::obj([("count", Json::Num(1.0))]))?;
        let back_j = tr.json(
            "l10n_get",
            Json::obj([
                ("locale", Json::from("de")),
                ("keys", Json::arr([Json::from("hud.carve")])),
            ]),
        )?;
        let back = text(&back_j, "entries.0.text").unwrap_or("");
        let want_val = de_entries
            .iter()
            .find(|(k, _)| k == "hud.carve")
            .map(|(_, v)| v.clone())
            .unwrap_or(Json::Null);
        let want = want_val
            .as_str()
            .or_else(|| text(&want_val, "text"))
            .unwrap_or("");
        t.check(
            !ue && back == want,
            ascii_escape(&format!(
                "world_undo took the translation back to {back:?} (expected {want:?}; err={ue} {})",
                short_ascii(&uj, 160)
            )),
        );

        // Restore source and German for the UI pass.
        lead.json(
            "l10n_set",
            Json::obj([
                ("locale", Json::from("en")),
                ("entries", Json::obj([("hud.carve", Json::from("Carve"))])),
            ]),
        )?;
        tr.json(
            "l10n_set",
            Json::obj([
                ("locale", Json::from("de")),
                ("entries", Json::Obj(vec![("hud.carve".to_owned(), want_val)])),
            ]),
        )?;

        // Tables check.
        let c = lead.json(
            "l10n_check",
            Json::obj([("ui", Json::Bool(false)), ("max_findings", Json::Num(60.0))]),
        )?;
        summary.push(("tables".to_owned(), at(&c, "tables.by_rule").cloned().unwrap_or(Json::Null)));
        summary.push(("locales".to_owned(), c.get("locales").cloned().unwrap_or(Json::Null)));
        if let Some(findings) = at(&c, "tables.findings").and_then(Json::as_array) {
            for f in findings {
                if text(f, "severity") == Some("error") {
                    t.check(
                        false,
                        ascii_escape(&format!(
                            "tables [{}] {} {} {}",
                            text(f, "rule").unwrap_or("?"),
                            text(f, "locale").unwrap_or("?"),
                            text(f, "key").unwrap_or("?"),
                            text(f, "message").unwrap_or(""),
                        )),
                    );
                }
            }
        }
        let hardcoded = at(&c, "tables.by_rule.hardcoded").is_some_and(|v| match v {
            Json::Num(n) => *n > 0.0,
            Json::Obj(p) => !p.is_empty(),
            Json::Arr(a) => !a.is_empty(),
            Json::Bool(b) => *b,
            _ => false,
        });
        t.check(!hardcoded, "screens do not hardcode words");

        // UI pass: start state, then busy state.
        let ui_start = ui_pass(&mut lead, "start", &["en", "de", "qps-ploc"], t)?;
        summary.push(("ui_start".to_owned(), ui_start));

        for (tool, args) in [
            (
                "play_command",
                Json::obj([
                    ("action", Json::from("place")),
                    ("stone", Json::from("warding")),
                    ("cell", Json::from("top:12,9")),
                ]),
            ),
            ("play_ui", Json::obj([("press", Json::from("build_pillar"))])),
            ("play_ui", Json::obj([("press", Json::from("pause_button"))])),
            ("play_ui", Json::obj([("select", Json::from("top:12,9"))])),
        ] {
            let (be, bj) = lead.call_json(tool, args.clone())?;
            if be {
                t.check(
                    false,
                    format!("busy state: {tool} {}: {}", short_ascii(&args, 120), short_ascii(&bj, 300)),
                );
            }
        }
        let ui_busy = ui_pass(&mut lead, "busy", &["en", "de", "qps-ploc"], t)?;
        summary.push(("ui_busy".to_owned(), ui_busy));
        let _ = lead.call_json("play_ui", Json::obj([("press", Json::from("deselect"))]));
        let _ = lead.call_json("play_ui", Json::obj([("press", Json::from("resume_button"))]));

        // Captures and Language button switch.
        let mut caps = Vec::new();
        act(
            &mut lead,
            Json::obj([(
                "steps",
                Json::arr([
                    Json::obj([("press", Json::from("pause"))]),
                    Json::obj([("press", Json::from("back"))]),
                ]),
            )]),
            t,
        )?;
        capture(&mut lead, "en_hud", &mut caps, t)?;
        act(
            &mut lead,
            Json::obj([("steps", Json::arr([Json::obj([("press", Json::from("pause"))])]))]),
            t,
        )?;
        capture(&mut lead, "en_pause", &mut caps, t)?;
        act(
            &mut lead,
            Json::obj([("steps", Json::arr([Json::obj([("activate", Json::from("settings"))])]))]),
            t,
        )?;
        capture(&mut lead, "en_settings", &mut caps, t)?;
        act(
            &mut lead,
            Json::obj([("steps", Json::arr([Json::obj([("activate", Json::from("language"))])]))]),
            t,
        )?;

        let g_de = lead.json("l10n_get", Json::obj([] as [(&str, Json); 0]))?;
        t.check(
            text(&g_de, "game_locale") == Some("de"),
            format!("the settings' Language button switched the game to {:?}", text(&g_de, "game_locale")),
        );
        let tree = lead.json("ui_tree", Json::obj([("screen", Json::from("settings"))]))?;
        let lang_ok = tree
            .get("widgets")
            .and_then(Json::as_array)
            .is_some_and(|ws| {
                ws.iter().any(|w| {
                    text(w, "text_key") == Some("settings.language")
                        && text(w, "text").is_some_and(|s| s.contains("Deutsch"))
                })
            });
        t.check(lang_ok, "the settings show Deutsch");

        act(
            &mut lead,
            Json::obj([("steps", Json::arr([Json::obj([("focus", Json::from("ui_scale"))])]))]),
            t,
        )?;
        capture(&mut lead, "de_settings", &mut caps, t)?;
        act(
            &mut lead,
            Json::obj([(
                "steps",
                Json::arr([
                    Json::obj([("press", Json::from("back"))]),
                    Json::obj([("focus", Json::from("resume"))]),
                ]),
            )]),
            t,
        )?;
        capture(&mut lead, "de_pause", &mut caps, t)?;
        act(
            &mut lead,
            Json::obj([("steps", Json::arr([Json::obj([("press", Json::from("back"))])]))]),
            t,
        )?;
        capture(&mut lead, "de_hud", &mut caps, t)?;
        act(
            &mut lead,
            Json::obj([(
                "steps",
                Json::arr([
                    Json::obj([("press", Json::from("pause"))]),
                    Json::obj([("activate", Json::from("settings"))]),
                    Json::obj([("activate", Json::from("language"))]),
                    Json::obj([("press", Json::from("back"))]),
                    Json::obj([("press", Json::from("back"))]),
                ]),
            )]),
            t,
        )?;
        let g_after = lead.json("l10n_get", Json::obj([] as [(&str, Json); 0]))?;
        summary.push(("captures".to_owned(), Json::Arr(caps)));
        summary.push((
            "game_locale_after".to_owned(),
            g_after.get("game_locale").cloned().unwrap_or(Json::Null),
        ));

        lead.close();
        tr.close();
        rev.close();
        other.close();
        Ok(())
    })();
    let (code, _) = eng.stop()?;
    t.check(matches!(code, Some(0) | None), format!("flow engine exited cleanly ({code:?})"));
    res?;
    Ok(summary)
}

fn attacks(
    exe: &Path,
    port: u64,
    out: &Path,
    assets_src: &Path,
    t: &mut Tally<'_>,
) -> Result<Json, String> {
    let work = out.join("work-attacks");
    if work.exists() {
        remove_tree(&work)?;
    }
    let assets = work.join("assets");
    copy_tree(assets_src, &assets)?;
    let _ = std::fs::remove_file(assets.join("strings").join("de.json"));

    let assets_s = assets.to_string_lossy().into_owned();
    let caps_s = work.join("captures").to_string_lossy().into_owned();
    let worlds_s = work.join("worlds").to_string_lossy().into_owned();
    let saves_s = work.join("saves").to_string_lossy().into_owned();
    let mut eng = ProcEngine::start(
        exe,
        port,
        &out.join("engine-attacks.log"),
        &[
            "--headless",
            "--adapter",
            ADAPTER,
            "--strict-budget",
            "--assets",
            &assets_s,
            "--captures",
            &caps_s,
            "--worlds",
            &worlds_s,
            "--saves",
            &saves_s,
            "--lead",
            "director",
            "--reviewer",
            "rev",
            "--",
            "--seed",
            "7",
            "--mute",
            "--intro",
            "off",
        ],
        &work,
    )?;

    let mut attack_summary = Json::Null;
    let res = (|| -> Result<(), String> {
        let mut lead = eng.mcp("director")?;
        let mut rev = eng.mcp("rev")?;
        let mut plain = eng.mcp("plain")?;
        lead.hello("director", "lead", None)?;
        rev.hello("rev", "reviewer", None)?;
        plain.hello("plain", "translator", None)?;
        lead.json("time_control", Json::obj([("action", Json::from("pause"))]))?;

        // Probe 1: HUD shows words, never raw @keys.
        let tree = lead.json(
            "ui_tree",
            Json::obj([("surface", Json::from("game")), ("screen", Json::from("hud"))]),
        )?;
        let mut texts = Vec::new();
        collect_texts(&tree, &mut texts);
        let raw_keys: Vec<&String> = texts.iter().filter(|s| s.contains('@')).collect();
        t.check(
            !texts.is_empty() && raw_keys.is_empty(),
            ascii_escape(&format!(
                "none of the HUD's {} texts shows a raw @key (raw: {:?})",
                texts.len(),
                &raw_keys[..raw_keys.len().min(4)]
            )),
        );

        // Probe 2: plain agent cannot relabel a reviewed table.
        let (se, sj) = plain.call_json(
            "l10n_set",
            Json::obj([
                ("locale", Json::from("de")),
                ("create", Json::obj([("name", Json::from("Deutsch"))])),
                (
                    "entries",
                    Json::obj([
                        ("hud.menu", Json::from("Menue")),
                        ("pause.resume", Json::from("Weiter")),
                    ]),
                ),
            ]),
        )?;
        if se {
            t.check(false, format!("translator starts de table: {}", short_ascii(&sj, 300)));
        }
        let (re, rj) = rev.call_json(
            "l10n_set",
            Json::obj([
                ("locale", Json::from("de")),
                ("review", Json::arr([Json::from("hud.menu"), Json::from("pause.resume")])),
            ]),
        )?;
        if re {
            t.check(false, format!("reviewer reviews two strings: {}", short_ascii(&rj, 300)));
        }
        expect_error(
            &mut plain,
            "project_patch",
            Json::obj([
                ("path", Json::from(DE_PATH)),
                (
                    "ops",
                    Json::arr([Json::obj([
                        ("find", Json::from("\"locale\": \"de\"")),
                        ("replace", Json::from("\"locale\": \"fr\"")),
                    ])]),
                ),
            ]),
            "not_reviewer",
            "a plain agent relabels the reviewed German table as French",
            t,
        )?;
        let o = lead.json("l10n_get", Json::obj([] as [(&str, Json); 0]))?;
        let mut locs: Vec<&str> = o
            .get("tables")
            .and_then(Json::as_array)
            .map(|a| a.iter().filter_map(|x| text(x, "locale")).collect())
            .unwrap_or_default();
        locs.sort();
        t.check(locs == ["de", "en"], format!("the table is still German ({locs:?})"));

        // Probe 3: unparseable table refused even with allow_errors.
        let de_file = assets.join("strings").join("de.json");
        let de_raw =
            std::fs::read_to_string(&de_file).map_err(|e| format!("{}: {e}", de_file.display()))?;
        let broken = de_raw.replacen("\"format\"", "\"bogus\": 1,\n  \"format\"", 1);
        let (be, bj) = plain.call_json(
            "project_write",
            Json::obj([
                ("path", Json::from(DE_PATH)),
                ("text", Json::from(broken.as_str())),
                ("allow_errors", Json::Bool(true)),
            ]),
        )?;
        t.check(
            be,
            format!(
                "a string table that doesn't parse is refused even with allow_errors ({})",
                text(&bj, "error").unwrap_or("?")
            ),
        );
        let (ge, gj) = plain.call_json(
            "l10n_set",
            Json::obj([
                ("locale", Json::from("de")),
                ("entries", Json::obj([("pause.restart_run", Json::from("Lauf neu starten"))])),
            ]),
        )?;
        t.check(
            !ge,
            format!(
                "the translator goes on working (reviews intact){}",
                if ge { format!(": {}", short_ascii(&gj, 200)) } else { String::new() }
            ),
        );

        // Probe 4: pseudo-locale over a ~3,700+ key table never stalls the engine thread.
        let en_file = assets.join("strings").join("en.json");
        let en_raw =
            std::fs::read_to_string(&en_file).map_err(|e| format!("{}: {e}", en_file.display()))?;
        let mut en = Json::parse(&en_raw).map_err(|e| format!("{}: {e}", en_file.display()))?;
        let key_count = fill_big_en_table(&mut en, 3700);
        let (we, wj) = lead.call_json(
            "project_write",
            Json::obj([
                ("path", Json::from("assets/strings/en.json")),
                ("text", Json::from(en.to_pretty().as_str())),
            ]),
        )?;
        if we {
            t.check(
                false,
                format!("lead writes {key_count}-key source table: {}", short_ascii(&wj, 300)),
            );
        }
        std::thread::sleep(Duration::from_secs(3));
        lead.json(
            "time_control",
            Json::obj([("action", Json::from("step")), ("ticks", Json::Num(1.0))]),
        )?;
        std::thread::sleep(Duration::from_secs(1));

        let base_pairs = [
            ("surface", Json::from("game")),
            ("screens", Json::arr([Json::from("hud")])),
            (
                "targets",
                Json::arr([Json::from("deck"), Json::from("1080p"), Json::from("4k")]),
            ),
            ("rules", Json::arr([Json::from("text_overflow")])),
        ];
        let mut pseudo_args = base_pairs.to_vec();
        pseudo_args.push(("pseudo", Json::Bool(true)));
        let mut qps_args = base_pairs.to_vec();
        qps_args.push(("locale", Json::from("qps-ploc")));
        for (lbl, args) in [
            ("ui_check", Json::obj(base_pairs.clone())),
            ("ui_check {pseudo}", Json::obj(pseudo_args)),
            ("ui_check {locale: qps-ploc}", Json::obj(qps_args)),
        ] {
            let (ue, uj) = lead.call_json("ui_check", args)?;
            if ue {
                t.check(false, format!("{lbl} over big table: {}", short_ascii(&uj, 300)));
            }
        }
        let (le, lj) = lead.call_json(
            "l10n_check",
            Json::obj([
                ("locales", Json::arr([Json::from("qps-ploc")])),
                (
                    "targets",
                    Json::arr([Json::from("deck"), Json::from("1080p"), Json::from("4k")]),
                ),
                ("groups", Json::arr([Json::arr([Json::from("hud")])])),
                ("rules", Json::arr([Json::from("text_overflow")])),
            ]),
        )?;
        if le {
            t.check(false, format!("l10n_check qps-ploc over big table: {}", short_ascii(&lj, 300)));
        }
        act(
            &mut lead,
            Json::obj([(
                "steps",
                Json::arr([
                    Json::obj([("press", Json::from("pause"))]),
                    Json::obj([("activate", Json::from("settings"))]),
                    Json::obj([("activate", Json::from("language"))]),
                    Json::obj([("activate", Json::from("language"))]),
                    Json::obj([("press", Json::from("back"))]),
                    Json::obj([("press", Json::from("back"))]),
                ]),
            )]),
            t,
        )?;
        std::thread::sleep(Duration::from_millis(500));
        let (ste, st) = lead.call_json(
            "trace_incidents",
            Json::obj([("code", Json::from("engine.stall"))]),
        )?;
        let stalls = st
            .get("incidents")
            .or_else(|| st.get("items"))
            .and_then(Json::as_array)
            .map_or(0, <[Json]>::len);
        attack_summary = Json::obj([
            ("keys", Json::Num(key_count as f64)),
            ("stalls", Json::Num(stalls as f64)),
        ]);
        t.check(
            !ste && stalls == 0,
            format!(
                "no engine-thread stall with a {key_count}-key table (ui_check plain, pseudo, qps-ploc, l10n_check, Language button)"
            ),
        );

        lead.close();
        rev.close();
        plain.close();
        Ok(())
    })();
    let (code, _) = eng.stop()?;
    t.check(
        matches!(code, Some(0) | None),
        format!("the strict-budget engine exited cleanly ({code:?})"),
    );
    res?;
    Ok(attack_summary)
}

fn fill_big_en_table(en: &mut Json, count: usize) -> usize {
    if let Some(Json::Obj(pairs)) = en.get("strings").cloned() {
        let mut expanded = pairs;
        for i in 0..count {
            expanded.push((
                format!("filler.k{i}"),
                Json::Str(format!(
                    "The quick brown fox {{a}} jumps over the lazy dog {{b:.1}} while the wraiths rise from the graveyard {{c:pct}} and dust gathers on the slab {{d}} n{i}"
                )),
            ));
        }
        let total = expanded.len();
        en.set("strings", Json::Obj(expanded));
        return total;
    }
    0
}

pub fn l10n_check(cx: &mut Cx) -> Result<String, String> {
    let exe = exe_path("sepulcra", true);
    if !exe.is_file() {
        return Err(format!(
            "{} not found: cargo build --release -p sepulcra-app",
            exe.display()
        ));
    }
    let assets_src = root().join("games/sepulcra/assets");
    let de_src = assets_src.join("strings/de.json");
    if !de_src.is_file() {
        return Err(format!(
            "{} is missing: run `examen live --only localisation_check` after creating the fixture",
            de_src.display()
        ));
    }
    let out = cx.out.clone();
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let port = cx.port;
    let mut t = Tally::new(cx);

    let mut summary_pairs = flow(&exe, port, &out, &assets_src, &de_src, &mut t)?;
    let attack_summary = attacks(&exe, port + 1, &out, &assets_src, &mut t)?;
    summary_pairs.push(("attacks".to_owned(), attack_summary));
    summary_pairs.push((
        "failures".to_owned(),
        Json::arr(t.fails.iter().map(|f| Json::from(f.as_str()))),
    ));
    let summary_path = out.join("summary.json");
    std::fs::write(&summary_path, Json::Obj(summary_pairs).to_pretty())
        .map_err(|e| format!("{}: {e}", summary_path.display()))?;
    t.finish(format!("l10n_check complete (summary: {})", summary_path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_of_strips_status_and_src_metadata() {
        let table = Json::parse(
            r#"{"strings":{
              "hud.menu":"Menu",
              "hud.carve":{"text":"Meisseln","status":"reviewed","src":"abc123","notes":"keep"}
            }}"#,
        )
        .unwrap();
        let entries = entries_of(&table);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0], ("hud.menu".to_owned(), Json::from("Menu")));
        assert_eq!(entries[1].0, "hud.carve");
        assert!(entries[1].1.get("status").is_none());
        assert!(entries[1].1.get("src").is_none());
        assert_eq!(text(&entries[1].1, "text"), Some("Meisseln"));
        assert_eq!(text(&entries[1].1, "notes"), Some("keep"));
    }

    #[test]
    fn ascii_escape_and_scale_split_behave_as_expected() {
        assert_eq!(ascii_escape("Menü"), "Men\\u00fc");
        assert_eq!(ascii_escape("ok"), "ok");
        let (larger, smaller) = scale_split();
        assert_eq!(larger, vec![1.0, 1.15, 1.3, 1.5]);
        assert_eq!(smaller, vec![0.8, 0.9]);
    }

    #[test]
    fn collect_texts_and_fill_big_en_table_walk_nested_json() {
        let tree = Json::parse(
            r#"{"widgets":[{"text":"Play"},{"child":[{"text":"@raw.key"}]}]}"#,
        )
        .unwrap();
        let mut texts = Vec::new();
        collect_texts(&tree, &mut texts);
        assert_eq!(texts, vec!["Play", "@raw.key"]);

        let mut en = Json::parse(r#"{"strings":{"a":"A"}}"#).unwrap();
        let total = fill_big_en_table(&mut en, 3);
        assert_eq!(total, 4);
        assert!(text(&en, "strings.filler.k2").is_none());
        assert!(
            en.get("strings")
                .and_then(|s| s.get("filler.k2"))
                .and_then(Json::as_str)
                .is_some_and(|s| s.ends_with(" n2"))
        );
    }
}
