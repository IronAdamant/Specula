//! `determinism_guard_check`: live check of determinism guards (`docs/design/DETERMINISM.md`),
//! ported from `scripts/determinism_check.py`.
//!
//! Uses RAII guards so `games/ambulo/src/lib.rs` is always restored byte-for-byte and the
//! temporary replay file under `playtests/` is always removed.

use std::path::PathBuf;

use specula_core::Json;

use super::mcp::{exe_path, ProcEngine, RestoreFile, Tally};
use super::{at, text, Cx};
use crate::run::root;

const REPLAY_NAME: &str = "determinism_check.json";
const PROBE: &[u8] =
    b"\n// determinism_check.py probe (removed again by the check)\nfn probe(x: f32) -> f32 {\n    x.sin()\n}\n";
const LOG_OLD: &[u8] =
    b"started (load {loads}, reloaded: {})\", env!(\"CARGO_PKG_VERSION\"), cx.reloaded()))";
const LOG_NEW: &[u8] =
    b"started (load {loads}, reloaded: {}, probe {})\", env!(\"CARGO_PKG_VERSION\"), cx.reloaded(), probe(loads as f32)))";

/// Replaces the first occurrence of `needle` in `haystack` with `replacement`.
pub fn replace_bytes_once(haystack: &[u8], needle: &[u8], replacement: &[u8]) -> Option<Vec<u8>> {
    let pos = haystack.windows(needle.len()).position(|w| w == needle)?;
    let mut out = Vec::with_capacity(haystack.len() - needle.len() + replacement.len());
    out.extend_from_slice(&haystack[..pos]);
    out.extend_from_slice(replacement);
    out.extend_from_slice(&haystack[pos + needle.len()..]);
    Some(out)
}

/// Removes a temporary file when dropped.
struct RemoveOnDrop(PathBuf);

impl Drop for RemoveOnDrop {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn module_entries(m: &mut super::mcp::Mcp) -> Result<Vec<Json>, String> {
    let h = m.json(
        "world_history",
        Json::obj([
            ("kinds", Json::arr([Json::from("module")])),
            ("limit", Json::Num(20.0)),
        ]),
    )?;
    Ok(h.get("entries")
        .and_then(Json::as_array)
        .map(|arr| {
            arr.iter()
                .filter(|e| text(e, "kind") == Some("module"))
                .cloned()
                .collect()
        })
        .unwrap_or_default())
}

pub fn determinism_check(cx: &mut Cx) -> Result<String, String> {
    let exe = exe_path("specula", false);
    if !exe.is_file() {
        return Err(format!("{} not found (cargo build -p specula)", exe.display()));
    }
    let out = cx.out.clone();
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let repo_root = root();
    let src_guard = RestoreFile::snapshot(repo_root.join("games/ambulo/src/lib.rs"))?;
    let replay_path = repo_root.join("playtests").join(REPLAY_NAME);
    let _replay_guard = RemoveOnDrop(replay_path.clone());
    let caps1 = out.join("captures").to_string_lossy().into_owned();
    let caps2 = out.join("captures2").to_string_lossy().into_owned();
    let port = cx.port;
    let mut t = Tally::new(cx);

    let mut eng = ProcEngine::start(
        &exe,
        port,
        &out.join("engine.log"),
        &[
            "--headless",
            "--paused",
            "--captures",
            &caps1,
            "--lead",
            "determinism-check",
        ],
        &repo_root,
    )?;
    {
        let mut mcp = eng.mcp("determinism-check")?;
        mcp.hello("determinism-check", "lead", None)?;
        let info = mcp.json("engine_info", Json::obj([] as [(&str, Json); 0]))?;
        t.check(
            at(&info, "determinism.fp_env.checked").and_then(Json::as_bool) == Some(true)
                && at(&info, "determinism.fp_env.restored").and_then(Json::as_u64) == Some(0),
            format!(
                "FP guard checks {:?} and found nothing to restore",
                at(&info, "determinism.fp_env.register").and_then(Json::as_str)
            ),
        );
        mcp.json("time_control", Json::obj([("action", Json::from("pause"))]))?;

        let (_, r) = mcp.call_json("logic_build", Json::obj([("path", Json::from("games/ambulo"))]))?;
        t.check(r.get("ok").and_then(Json::as_bool) == Some(true), "ambulo built and loaded");
        t.check(
            r.get("determinism_warnings").and_then(Json::as_u64) == Some(0),
            "ambulo has zero determinism warnings",
        );
        let status = mcp.json("logic_status", Json::obj([("module", Json::from("ambulo"))]))?;
        let build1 = at(&status, "modules.0.build_hash")
            .and_then(Json::as_str)
            .unwrap_or("")
            .to_owned();
        let entries = module_entries(&mut mcp)?;
        t.check(
            entries.len() == 1 && text(&entries[0], "module.event") == Some("load"),
            "load is journaled (kind module)",
        );
        t.check(
            text(&entries[0], "module.build_hash") == Some(build1.as_str()),
            "journaled load matches logic_status build hash",
        );

        let spec = Json::obj([
            ("name", Json::from("determinism_check")),
            (
                "steps",
                Json::arr([Json::obj([
                    ("at", Json::Num(0.0)),
                    ("call", Json::from("logic_input")),
                    (
                        "args",
                        Json::obj([
                            ("module", Json::from("ambulo")),
                            ("actions", Json::obj([("move", Json::arr([Json::Num(1.0), Json::Num(0.0)]))])),
                            ("ticks", Json::Num(30.0)),
                        ]),
                    ),
                ])]),
            ),
            ("ticks", Json::Num(60.0)),
        ]);
        let rec = mcp.json(
            "playtest_run",
            Json::obj([
                ("spec", spec),
                ("record", Json::from(REPLAY_NAME)),
                ("overwrite", Json::Bool(true)),
                ("wait_s", Json::Num(20.0)),
            ]),
        )?;
        t.check(text(&rec, "status") == Some("passed"), "recorded playtest passed");
        let rec_doc = Json::parse(&std::fs::read_to_string(&replay_path).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        t.check(
            at(&rec_doc, "modules.0.module").and_then(Json::as_str) == Some("ambulo")
                && at(&rec_doc, "modules.0.build_hash").and_then(Json::as_str) == Some(build1.as_str()),
            "replay file records ambulo build hash",
        );

        // Fresh second engine verifies the replay.
        let mut fresh = ProcEngine::start(
            &exe,
            port + 1,
            &out.join("engine2.log"),
            &[
                "--headless",
                "--paused",
                "--captures",
                &caps2,
                "--lead",
                "determinism-check-2",
            ],
            &repo_root,
        )?;
        {
            let mut m2 = fresh.mcp("determinism-check-2")?;
            m2.hello("determinism-check-2", "lead", None)?;
            let (_, r2) = m2.call_json("logic_build", Json::obj([("path", Json::from("games/ambulo"))]))?;
            t.check(r2.get("ok").and_then(Json::as_bool) == Some(true), "second engine built ambulo");
            let s2 = m2.json("logic_status", Json::obj([("module", Json::from("ambulo"))]))?;
            t.check(
                at(&s2, "modules.0.build_hash").and_then(Json::as_str) == Some(build1.as_str()),
                "second engine produced identical build hash",
            );
            let (err2, again) = m2.call_json(
                "playtest_run",
                Json::obj([
                    ("replay", Json::from(format!("playtests/{REPLAY_NAME}").as_str())),
                    ("wait_s", Json::Num(20.0)),
                ]),
            )?;
            t.check(
                !err2 && at(&again, "replay.verified").and_then(Json::as_bool) == Some(true),
                "replay verifies on fresh second engine",
            );
            m2.close();
        }
        let _ = fresh.stop()?;

        // Inject platform math (`x.sin()`), verify warning + mismatch refusal + override.
        let orig = src_guard.original();
        let mut mutated = replace_bytes_once(orig, LOG_OLD, LOG_NEW)
            .ok_or("ambulo's start log line not found")?;
        mutated.extend_from_slice(PROBE);
        src_guard.write(&mutated)?;
        let (_, r) = mcp.call_json("logic_build", Json::obj([("path", Json::from("games/ambulo"))]))?;
        t.check(r.get("ok").and_then(Json::as_bool) == Some(true), "mutated ambulo rebuilt and reloaded");
        let hits: Vec<&Json> = r
            .get("diagnostics")
            .and_then(Json::as_array)
            .map(|arr| {
                arr.iter()
                    .filter(|d| text(d, "code") == Some("determinism::platform_math"))
                    .collect()
            })
            .unwrap_or_default();
        t.check(
            r.get("determinism_warnings").and_then(Json::as_u64) == Some(1) && hits.len() == 1,
            "logic_build reports determinism::platform_math",
        );
        if let Some(h) = hits.first() {
            t.check(
                text(h, "file") == Some("src/lib.rs") && text(h, "level") == Some("warning"),
                "warning points to src/lib.rs",
            );
        }
        let s_new = mcp.json("logic_status", Json::obj([("module", Json::from("ambulo"))]))?;
        let build2 = at(&s_new, "modules.0.build_hash")
            .and_then(Json::as_str)
            .unwrap_or("")
            .to_owned();
        t.check(build2 != build1, "edited module produced a new build hash");
        let entries2 = module_entries(&mut mcp)?;
        t.check(
            text(&entries2[0], "module.event") == Some("reload")
                && text(&entries2[0], "module.previous_build") == Some(build1.as_str()),
            "reload journaled with previous_build",
        );
        let (re, refused) = mcp.call_json(
            "playtest_run",
            Json::obj([
                ("replay", Json::from(format!("playtests/{REPLAY_NAME}").as_str())),
                ("wait_s", Json::Num(20.0)),
            ]),
        )?;
        t.check(
            re && text(&refused, "error") == Some("module_build_mismatch")
                && at(&refused, "modules.0.module").and_then(Json::as_str) == Some("ambulo")
                && at(&refused, "modules.0.recorded").and_then(Json::as_str) == Some(build1.as_str()),
            "old replay refused with module_build_mismatch",
        );
        let forced = mcp.json(
            "playtest_run",
            Json::obj([
                ("replay", Json::from(format!("playtests/{REPLAY_NAME}").as_str())),
                ("allow_module_mismatch", Json::Bool(true)),
                ("wait_s", Json::Num(20.0)),
            ]),
        )?;
        t.check(
            forced.get("module_builds_differ").and_then(Json::as_array).is_some_and(|a| a.len() == 1),
            "allow_module_mismatch runs and reports mismatch",
        );

        mcp.json("time_control", Json::obj([("action", Json::from("step")), ("ticks", Json::Num(5.0))]))?;
        let trace = mcp.json("desync_trace", Json::obj([] as [(&str, Json); 0]))?;
        let tpath = text(&trace, "file").ok_or("desync_trace missing file")?;
        let tdoc = Json::parse(&std::fs::read_to_string(tpath).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        let evs: Vec<&str> = at(&tdoc, "modules.events")
            .and_then(Json::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|e| e.as_array()?.get(2)?.as_str())
                    .collect()
            })
            .unwrap_or_default();
        t.check(evs == ["load", "reload"], "desync trace carries module load+reload history");
        let verify = mcp.json("world_hash", Json::obj([("verify", Json::Bool(true))]))?;
        let matches = at(&verify, "verify.matches")
            .or_else(|| verify.get("matches"))
            .and_then(Json::as_bool);
        t.check(matches == Some(true), "world_hash verify still matches");

        // Restore source and confirm identical hash.
        src_guard.write(orig)?;
        let (_, r3) = mcp.call_json("logic_build", Json::obj([("path", Json::from("games/ambulo"))]))?;
        t.check(r3.get("ok").and_then(Json::as_bool) == Some(true), "restored ambulo rebuilt");
        let s3 = mcp.json("logic_status", Json::obj([("module", Json::from("ambulo"))]))?;
        t.check(
            at(&s3, "modules.0.build_hash").and_then(Json::as_str) == Some(build1.as_str()),
            "restored source yields identical build hash",
        );
        let (e3, ok_again) = mcp.call_json(
            "playtest_run",
            Json::obj([
                ("replay", Json::from(format!("playtests/{REPLAY_NAME}").as_str())),
                ("wait_s", Json::Num(20.0)),
            ]),
        )?;
        t.check(
            !e3 && ok_again.get("module_builds_differ").is_none(),
            "replay accepted again after restoring original source",
        );
        let info_end = mcp.json("engine_info", Json::obj([] as [(&str, Json); 0]))?;
        t.check(
            at(&info_end, "determinism.fp_env.restored").and_then(Json::as_u64) == Some(0)
                && at(&info_end, "determinism.fp_env_modules.restored").and_then(Json::as_u64) == Some(0),
            "no floating-point environment drift in whole run",
        );
        mcp.close();
    }
    let _ = eng.stop()?;
    t.finish("determinism guards, module build hash, lint warning, mismatch refusal and FP env verified".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replaces_first_byte_match_preserving_rest() {
        let out = replace_bytes_once(b"ab cd ab", b"ab", b"XYZ").unwrap();
        assert_eq!(out, b"XYZ cd ab");
        assert!(replace_bytes_once(b"hello", b"missing", b"x").is_none());
    }
}
