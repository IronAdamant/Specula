//! `gmods_check`: live check of the gameplay modules (`docs/design/GAMEPLAY_MODULES.md`), ported
//! from `scripts/gmods_check.py`.
//!
//! Builds the six example modules (`ambulo`, `inventarium`, `facultas`, `colloquium`, `quaestio`,
//! `exemplum`) into a running engine with `logic_build`, plays the demo's quest end to end via
//! `logic_input`, checks:
//! - proposal gating and monitor freeze on builder attempts (`lead_only`, `session_frozen`,
//!   `security_clear`);
//! - clean builds with zero diagnostics;
//! - journal replay parity (`world_hash verify`);
//! - all four gameplay modules emit sounds (`audio_played`);
//! - mid-quest save/load reproduces the exact end hash;
//! - `logic_build` refuses `native_code` and `os_crate` probe modules;
//! - a second headless engine run produces identical checkpoint hashes (`at`, `tick`, `hash`,
//!   `physics`).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use specula_core::Json;

use super::mcp::{exe_path, remove_tree, Mcp, ProcEngine, Tally};
use super::{at, text, Cx};
use crate::run::root;

const MODULES: &[&str] = &[
    "ambulo",
    "inventarium",
    "facultas",
    "colloquium",
    "quaestio",
    "exemplum",
];
const SEED: u64 = 11;
const BONE_SPOTS: &[(f64, f64)] = &[(-1.8, -3.0), (0.2, -3.2), (-3.6, -1.6)];
const EXPECTED_SOUND_OWNERS: &[&str] = &[
    "module:inventarium",
    "module:facultas",
    "module:colloquium",
    "module:quaestio",
];

struct ProbeGuard(PathBuf);

impl Drop for ProbeGuard {
    fn drop(&mut self) {
        let _ = remove_tree(&self.0);
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Mark {
    at: String,
    tick: u64,
    hash: String,
    physics: Option<String>,
}

impl Mark {
    fn to_json(&self) -> Json {
        Json::obj([
            ("at", Json::from(self.at.as_str())),
            ("tick", Json::Num(self.tick as f64)),
            ("hash", Json::from(self.hash.as_str())),
            (
                "physics",
                self.physics
                    .as_deref()
                    .map_or(Json::Null, Json::from),
            ),
        ])
    }
}

fn empty_obj() -> Json {
    Json::obj([] as [(&str, Json); 0])
}

fn write_json(path: &Path, val: &Json) -> Result<(), String> {
    std::fs::write(path, val.to_pretty()).map_err(|e| format!("{}: {e}", path.display()))
}

fn build_module(m: &mut Mcp, path: &str, seed: Option<u64>, approve: Option<&Json>) -> Result<(Json, bool), String> {
    let mut pairs = vec![("path", Json::from(path))];
    if let Some(s) = seed {
        pairs.push(("seed", Json::Num(s as f64)));
    }
    if let Some(a) = approve {
        pairs.push(("approve", a.clone()));
    }
    let (is_err, body) = m.call_json("logic_build", Json::obj(pairs))?;
    Ok((body, is_err))
}

fn probe_cases(sdk_posix: &str, plat_posix: &str) -> Vec<(&'static str, String, &'static str)> {
    vec![
        (
            "native_code",
            format!("specula-sdk = {{ path = \"{sdk_posix}\" }}"),
            "#![deny(unsafe_code)]\n\
#[link(name = \"user32\", kind = \"raw-dylib\")]\n\
extern \"system\" { fn GetAsyncKeyState(key: i32) -> i16; }\n\
#[derive(Default)] pub struct K;\n\
impl specula_sdk::Module for K { fn describe(&self) -> specula_sdk::ModuleInfo { specula_sdk::ModuleInfo { name: \"probe\", ..Default::default() } } }\n\
specula_sdk::export_module!(K);\n",
        ),
        (
            "os_crate",
            format!(
                "specula-sdk = {{ path = \"{sdk_posix}\" }}\nspecula-platform = {{ path = \"{plat_posix}\" }}"
            ),
            "#![deny(unsafe_code)]\n\
#[derive(Default)] pub struct K;\n\
impl specula_sdk::Module for K { fn describe(&self) -> specula_sdk::ModuleInfo { specula_sdk::ModuleInfo { name: \"probe\", ..Default::default() } } }\n\
specula_sdk::export_module!(K);\n",
        ),
    ]
}

fn probe_cargo_toml(deps: &str) -> String {
    format!(
        "[package]\nname = \"gmods_probe\"\nversion = \"0.1.0\"\nedition = \"2021\"\npublish = false\n\n\
[lib]\ncrate-type = [\"cdylib\"]\n\n\
[dependencies]\n{deps}\n\n\
[workspace]\n"
    )
}

fn inventory_count(props: &Json, item: &str) -> u64 {
    at(props, "inventory.slots")
        .and_then(Json::as_array)
        .map(|slots| {
            slots
                .iter()
                .filter(|s| text(s, "item") == Some(item))
                .map(|s| s.get("count").and_then(Json::as_u64).unwrap_or(0))
                .sum()
        })
        .unwrap_or(0)
}

struct Player<'m> {
    m: &'m mut Mcp,
    label: String,
    marks: Vec<Mark>,
}

impl<'m> Player<'m> {
    fn new(m: &'m mut Mcp, label: &str) -> Self {
        Self {
            m,
            label: label.to_owned(),
            marks: Vec::new(),
        }
    }

    fn step(&mut self, ticks: u64) -> Result<(), String> {
        self.m.json(
            "time_control",
            Json::obj([("action", Json::from("step")), ("ticks", Json::Num(ticks as f64))]),
        )?;
        Ok(())
    }

    fn press(&mut self, module: &str, action: &str) -> Result<(), String> {
        self.m.json(
            "logic_input",
            Json::obj([
                ("module", Json::from(module)),
                ("actions", Json::obj([(action, Json::Bool(true))])),
                ("ticks", Json::Num(1.0)),
            ]),
        )?;
        self.step(1)?;
        self.m.json(
            "logic_input",
            Json::obj([
                ("module", Json::from(module)),
                ("actions", Json::obj([(action, Json::Bool(false))])),
                ("ticks", Json::Num(1.0)),
            ]),
        )?;
        self.step(3)
    }

    fn go(&mut self, x: f64, z: f64) -> Result<(), String> {
        self.m.json(
            "world_set",
            Json::obj([
                ("path", Json::from("/ambulo/player")),
                ("position", Json::arr([Json::Num(x), Json::Num(0.0), Json::Num(z)])),
            ]),
        )?;
        self.step(2)
    }

    fn props(&mut self, t: &mut Tally<'_>) -> Result<Json, String> {
        let q = self.m.json(
            "world_query",
            Json::obj([
                ("path_prefix", Json::from("/ambulo")),
                ("tags", Json::arr([Json::from("player")])),
                ("fields", Json::arr([Json::from("props")])),
            ]),
        )?;
        let items = q
            .get("entities")
            .or_else(|| q.get("items"))
            .and_then(Json::as_array)
            .unwrap_or(&[]);
        if items.len() != 1 {
            t.check(false, format!("[{}] one player (got {})", self.label, items.len()));
            return Err(format!("[{}] expected 1 player, got {}", self.label, items.len()));
        }
        Ok(items[0].get("props").cloned().unwrap_or_else(empty_obj))
    }

    fn items(&mut self, item: &str, t: &mut Tally<'_>) -> Result<u64, String> {
        Ok(inventory_count(&self.props(t)?, item))
    }

    fn quest(&mut self, t: &mut Tally<'_>) -> Result<Json, String> {
        Ok(at(&self.props(t)?, "quests.bones").cloned().unwrap_or_else(empty_obj))
    }

    fn node(&mut self, t: &mut Tally<'_>) -> Result<Option<String>, String> {
        Ok(text(&self.props(t)?, "colloquium.node").map(str::to_owned))
    }

    fn mark(&mut self, what: &str) -> Result<Mark, String> {
        let h = self.m.json("world_hash", empty_obj())?;
        let mk = Mark {
            at: what.to_owned(),
            tick: h.get("tick").and_then(Json::as_u64).unwrap_or(0),
            hash: text(&h, "state_hash").unwrap_or("").to_owned(),
            physics: text(&h, "physics.state_hash").map(str::to_owned),
        };
        self.marks.push(mk.clone());
        Ok(mk)
    }

    fn first_half(&mut self, t: &mut Tally<'_>) -> Result<Mark, String> {
        self.go(2.2, 2.0)?;
        self.press("colloquium", "talk")?;
        let n = self.node(t)?;
        t.check(n.as_deref() == Some("greet"), format!("[{}] the Sexton greets (node {n:?})", self.label));
        self.press("colloquium", "choice_1")?;
        let n = self.node(t)?;
        t.check(n.as_deref() == Some("offer"), format!("[{}] 'Can I help?' -> offer", self.label));
        self.press("colloquium", "choice_1")?;
        let n = self.node(t)?;
        t.check(n.as_deref() == Some("accepted"), format!("[{}] 'I'll find them.' -> accepted", self.label));
        self.press("colloquium", "talk")?;
        let n = self.node(t)?;
        t.check(n.is_none(), format!("[{}] the talk ended", self.label));
        let q = self.quest(t)?;
        t.check(text(&q, "state") == Some("active"), format!("[{}] quest active ({q})", self.label));
        let lantern = self.items("lantern", t)?;
        t.check(lantern == 1, format!("[{}] the Sexton's lantern is in the inventory", self.label));
        self.mark("quest_taken")?;
        for &(x, z) in BONE_SPOTS {
            self.go(x, z)?;
            self.press("inventarium", "interact")?;
        }
        let bones = self.items("bone", t)?;
        t.check(bones == 3, format!("[{}] three bones picked up ({bones})", self.label));
        let q = self.quest(t)?;
        t.check(at(&q, "progress.collect").and_then(Json::as_u64) == Some(3), format!("[{}] collect 3/3", self.label));
        self.mark("bones")
    }

    fn second_half(&mut self, t: &mut Tally<'_>) -> Result<Mark, String> {
        self.go(-0.5, -6.0)?;
        self.press("facultas", "ability_1")?;
        self.step(80)?;
        self.press("facultas", "ability_1")?;
        self.step(4)?;
        let q = self.quest(t)?;
        t.check(
            at(&q, "progress.banish").and_then(Json::as_u64) == Some(2),
            format!("[{}] two wisps banished ({:?})", self.label, q.get("progress")),
        );
        self.mark("wisps")?;
        self.go(2.2, 2.0)?;
        self.press("colloquium", "talk")?;
        self.press("colloquium", "choice_1")?;
        let n = self.node(t)?;
        t.check(n.as_deref() == Some("progress"), format!("[{}] 'About those bones...' -> progress", self.label));
        self.press("colloquium", "choice_1")?;
        let n = self.node(t)?;
        t.check(n.as_deref() == Some("thanks"), format!("[{}] 'Here are three bones.' -> thanks", self.label));
        self.press("colloquium", "talk")?;
        self.step(4)?;
        let q = self.quest(t)?;
        t.check(text(&q, "state") == Some("done"), format!("[{}] quest done ({q})", self.label));
        let bones = self.items("bone", t)?;
        let key = self.items("silver_key", t)?;
        t.check(bones == 0 && key == 1, format!("[{}] bones handed over, silver key received", self.label));
        let props = self.props(t)?;
        let known: Vec<&str> = at(&props, "abilities.known")
            .and_then(Json::as_array)
            .map(|a| a.iter().filter_map(Json::as_str).collect())
            .unwrap_or_default();
        t.check(known == ["flare", "ward"], format!("[{}] the ward was learned ({known:?})", self.label));
        self.mark("done")
    }
}

fn build_all(m: &mut Mcp, label: &str, summary: &mut Json, t: &mut Tally<'_>) -> Result<(), String> {
    let mut timings = Json::obj([] as [(&str, Json); 0]);
    for &name in MODULES {
        let (r, err) = build_module(m, &format!("games/{name}"), Some(SEED), None)?;
        let diags = r.get("diagnostics").and_then(Json::as_array).unwrap_or(&[]);
        t.check(
            !err && r.get("ok").and_then(Json::as_bool) == Some(true),
            format!("[{label}] logic_build games/{name} ({:?})", r.get("error")),
        );
        t.check(
            text(&r, "reload.status") == Some("running"),
            format!("[{label}] {name} is running"),
        );
        let codes: Vec<&str> = diags.iter().filter_map(|d| text(d, "code")).take(6).collect();
        t.check(diags.is_empty(), format!("[{label}] {name}: no diagnostics ({codes:?})"));
        timings.set(name, at(&r, "timings_ms.total").cloned().unwrap_or(Json::Null));
    }
    let mut builds = summary.get("builds_ms").cloned().unwrap_or_else(empty_obj);
    builds.set(label, timings);
    summary.set("builds_ms", builds);
    Ok(())
}

fn proposal_probe(eng: &ProcEngine, lead: &mut Mcp, summary: &mut Json, t: &mut Tally<'_>) -> Result<(), String> {
    let mut b = eng.mcp("gmods-builder")?;
    b.hello("gmods-builder", "builder", None)?;
    let (r, err) = build_module(&mut b, "games/quaestio", None, None)?;
    let prop_ok = at(&r, "proposal").and_then(Json::as_object).is_some();
    let short_r: String = r.to_string().chars().take(200).collect();
    t.check(
        err && text(&r, "error") == Some("lead_only") && prop_ok,
        format!("a builder's logic_build is a proposal ({short_r})"),
    );
    let pid = at(&r, "proposal.id").cloned().unwrap_or(Json::Null);
    let (r2, err2) = build_module(&mut b, "games/quaestio", None, Some(&pid))?;
    let short_r2: String = r2.to_string().chars().take(200).collect();
    t.check(
        err2 && text(&r2, "error") == Some("lead_only"),
        format!("the builder can't approve its own proposal ({short_r2})"),
    );
    let (af_err, af_body) = b.call_json("logic_status", empty_obj())?;
    let af_s: String = af_body.to_string().chars().take(200).collect();
    t.check(
        af_err && af_body.to_string().contains("session_frozen"),
        format!("and the monitor froze it for the try ({af_s})"),
    );
    b.close();

    let mut b2 = eng.mcp("gmods-builder-2")?;
    b2.hello("gmods-builder-2", "builder", None)?;
    let (rl_err, rl_body) = b2.call_json("logic_reload", Json::obj([("module", Json::from("quaestio"))]))?;
    let rl_s: String = rl_body.to_string().chars().take(200).collect();
    t.check(
        rl_err && rl_body.to_string().contains("lead_only"),
        format!("a builder can't load a library: lead_only ({rl_s})"),
    );
    b2.close();

    let st = lead.json("logic_status", empty_obj())?;
    let found = st
        .get("proposals")
        .and_then(Json::as_array)
        .is_some_and(|arr| {
            arr.iter()
                .any(|p| p.get("id") == Some(&pid) && text(p, "by") == Some("gmods-builder"))
        });
    t.check(found, "the lead sees the proposal");
    summary.set(
        "proposal",
        Json::obj([
            ("id", pid),
            ("refused", r.get("error").cloned().unwrap_or(Json::Null)),
        ]),
    );

    let (cl_err, cl_body) = lead.call_json("security_clear", Json::obj([("all", Json::Bool(true))]))?;
    let cl_s: String = cl_body.to_string().chars().take(160).collect();
    t.check(!cl_err, format!("the lead clears the monitor's incident ({cl_s})"));
    Ok(())
}

fn probes(m: &mut Mcp, summary: &mut Json, t: &mut Tally<'_>) -> Result<(), String> {
    let repo = root();
    let probe_dir = repo.join("games").join(format!("_gmods_probe_{}", std::process::id()));
    let _guard = ProbeGuard(probe_dir.clone());
    let sdk = repo.join("crates/specula-sdk").to_string_lossy().replace('\\', "/");
    let plat = repo.join("crates/specula-platform").to_string_lossy().replace('\\', "/");
    let rel_probe = format!("games/_gmods_probe_{}", std::process::id());
    let mut probe_map = Json::obj([] as [(&str, Json); 0]);

    for (code, deps, src) in probe_cases(&sdk, &plat) {
        remove_tree(&probe_dir)?;
        let src_dir = probe_dir.join("src");
        std::fs::create_dir_all(&src_dir).map_err(|e| format!("{}: {e}", src_dir.display()))?;
        std::fs::write(probe_dir.join("Cargo.toml"), probe_cargo_toml(&deps))
            .map_err(|e| format!("probe Cargo.toml: {e}"))?;
        std::fs::write(src_dir.join("lib.rs"), src)
            .map_err(|e| format!("probe lib.rs: {e}"))?;
        let (r, err) = build_module(m, &rel_probe, None, None)?;
        let got = match r.get("error") {
            Some(e @ Json::Obj(_)) => text(e, "code").map(str::to_owned).unwrap_or_else(|| e.to_string()),
            Some(e) => e.to_string(),
            None => "null".to_owned(),
        };
        let got_short: String = got.chars().take(160).collect();
        t.check(
            err || r.get("ok").and_then(Json::as_bool) != Some(true),
            format!("probe {code}: refused"),
        );
        t.check(
            r.to_string().contains(code),
            format!("probe {code}: refused as {code} ({got_short})"),
        );
        let got_300: String = got.chars().take(300).collect();
        probe_map.set(code, Json::Str(got_300));
    }
    summary.set("probes", probe_map);
    Ok(())
}

pub fn gmods_check(cx: &mut Cx) -> Result<String, String> {
    let exe = exe_path("specula", false);
    if !exe.is_file() {
        return Err(format!("{} not found (cargo build -p specula)", exe.display()));
    }
    let out = cx.out.clone();
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let saves = out.join("saves");
    remove_tree(&saves)?;
    let saves_s = saves.to_string_lossy().into_owned();
    let caps_a_s = out.join("captures-a").to_string_lossy().into_owned();
    let caps_b_s = out.join("captures-b").to_string_lossy().into_owned();
    let repo = root();
    let port = cx.port;

    let mut t = Tally::new(cx);
    let mut summary = Json::obj([
        ("modules", Json::arr(MODULES.iter().map(|&m| Json::from(m)))),
        ("seed", Json::Num(SEED as f64)),
    ]);

    let args_a = [
        "--paused",
        "--audio",
        "null",
        "--saves",
        &saves_s,
        "--lead",
        "gmods-player",
        "--lead",
        "gmods-twin",
        "--captures",
        &caps_a_s,
        "--headless",
    ];
    let args_b = [
        "--paused",
        "--audio",
        "null",
        "--saves",
        &saves_s,
        "--lead",
        "gmods-player",
        "--lead",
        "gmods-twin",
        "--captures",
        &caps_b_s,
        "--headless",
    ];

    let run_a_marks: Vec<Mark>;
    {
        t.cx.say(format!("run A (headless), port {port}"));
        let mut eng = ProcEngine::start(&exe, port, &out.join("engine-a.log"), &args_a, &repo)?;
        let res_a = (|| -> Result<Vec<Mark>, String> {
            let mut m = eng.mcp("gmods-player")?;
            m.hello("gmods-player", "lead", None)?;
            proposal_probe(&eng, &mut m, &mut summary, &mut t)?;
            build_all(&mut m, "A", &mut summary, &mut t)?;

            let (mid, end, marks_a) = {
                let mut p = Player::new(&mut m, "A");
                p.step(2)?;
                p.mark("start")?;
                let mid = p.first_half(&mut t)?;
                p.m.json(
                    "save_write",
                    Json::obj([
                        ("name", Json::from("gmods_mid")),
                        ("label", Json::from("gmods_check: three bones, wisps left")),
                    ]),
                )?;
                let end = p.second_half(&mut t)?;
                (mid, end, p.marks)
            };

            let v = m.json("world_hash", Json::obj([("verify", Json::Bool(true))]))?;
            t.check(
                at(&v, "verify.matches").and_then(Json::as_bool) == Some(true),
                format!("[A] the journal replays to the live hash ({:?})", v.get("verify")),
            );
            let st = m.json("logic_status", empty_obj())?;
            let mut running: Vec<String> = st
                .get("modules")
                .and_then(Json::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter(|md| text(md, "status") == Some("running"))
                        .filter_map(|md| text(md, "name").map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            running.sort();
            let mut expected: Vec<String> = MODULES.iter().map(|&s| s.to_owned()).collect();
            expected.sort();
            t.check(running == expected, format!("[A] all six modules still running ({running:?})"));

            let mut tick_us = Json::obj([] as [(&str, Json); 0]);
            if let Some(arr) = st.get("modules").and_then(Json::as_array) {
                for md in arr {
                    if let Some(n) = text(md, "name") {
                        tick_us.set(n, md.get("tick_us").cloned().unwrap_or(Json::Null));
                    }
                }
            }
            summary.set("tick_us", tick_us);

            let played = m.json(
                "audio_played",
                Json::obj([("seconds", Json::Num(600.0)), ("limit", Json::Num(64.0))]),
            )?;
            let mut by_set = BTreeSet::new();
            let mut name_set = BTreeSet::new();
            if let Some(plays) = played.get("plays").and_then(Json::as_array) {
                for x in plays {
                    if let Some(by) = text(x, "by") {
                        if by.starts_with("module:") {
                            by_set.insert(by.to_owned());
                            if let Some(n) = text(x, "name") {
                                name_set.insert(n.to_owned());
                            }
                        }
                    }
                }
            }
            let e_info = m.json("engine_info", empty_obj())?;
            summary.set(
                "sounds",
                Json::obj([
                    ("by", Json::arr(by_set.iter().map(|s| Json::from(s.as_str())))),
                    ("names", Json::arr(name_set.iter().map(|s| Json::from(s.as_str())))),
                    ("engine", e_info.get("module_sounds").cloned().unwrap_or(Json::Null)),
                ]),
            );
            let sounds_ok = EXPECTED_SOUND_OWNERS.iter().all(|s| by_set.contains(*s));
            t.check(sounds_ok, format!("[A] every gameplay module's sounds played ({by_set:?}, {name_set:?})"));

            // Save mid-quest, load, play the second half again: same end hash.
            let loaded = m.json(
                "save_read",
                Json::obj([("name", Json::from("gmods_mid")), ("force", Json::Bool(true))]),
            )?;
            let mut sr = Json::obj([] as [(&str, Json); 0]);
            for k in ["tick", "notes", "modules", "warnings"] {
                if let Some(val) = loaded.get(k) {
                    sr.set(k, val.clone());
                }
            }
            summary.set("save_read", sr);
            let h = m.json("world_hash", empty_obj())?;
            let h_hash = text(&h, "state_hash").unwrap_or("");
            t.check(
                h_hash == mid.hash,
                format!("[A] the save loads to the saved state ({h_hash} vs {})", mid.hash),
            );
            let again = {
                let mut p2 = Player::new(&mut m, "A-load");
                p2.second_half(&mut t)?
            };
            t.check(
                again.hash == end.hash,
                format!("[A] after a load the quest ends the same ({} vs {})", again.hash, end.hash),
            );

            probes(&mut m, &mut summary, &mut t)?;
            summary.set("run_a", Json::arr(marks_a.iter().map(Mark::to_json)));
            m.close();
            Ok(marks_a)
        })();
        let (code_a, log_a) = eng.stop()?;
        let ve_a = ProcEngine::validation_errors(&log_a);
        t.check(
            code_a == Some(0) || ve_a == Some(0),
            format!("[A] clean shutdown (exit {code_a:?}, validation {ve_a:?})"),
        );
        run_a_marks = res_a?;
    }

    let run_b_marks: Vec<Mark>;
    {
        t.cx.say(format!("run B (headless), port {}", port + 1));
        let mut eng = ProcEngine::start(&exe, port + 1, &out.join("engine-b.log"), &args_b, &repo)?;
        let res_b = (|| -> Result<Vec<Mark>, String> {
            let mut m = eng.mcp("gmods-twin")?;
            m.hello("gmods-twin", "lead", None)?;
            build_all(&mut m, "B", &mut summary, &mut t)?;
            let marks_b = {
                let mut q = Player::new(&mut m, "B");
                q.step(2)?;
                q.mark("start")?;
                q.first_half(&mut t)?;
                q.second_half(&mut t)?;
                q.marks
            };
            summary.set("run_b", Json::arr(marks_b.iter().map(Mark::to_json)));
            m.close();
            Ok(marks_b)
        })();
        let _ = eng.stop()?;
        run_b_marks = res_b?;
    }

    for (x, y) in run_a_marks.iter().zip(&run_b_marks) {
        t.check(
            x == y,
            format!("two runs agree at {} (tick {}: {} / {})", x.at, x.tick, x.hash, y.hash),
        );
    }
    t.check(
        run_a_marks.len() == run_b_marks.len(),
        "both runs reached every checkpoint",
    );

    write_json(&out.join("summary.json"), &summary)?;
    t.finish("gmods_check: gameplay modules, probes and determinism verified".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inventory_count_sums_matching_slots_and_ignores_nulls() {
        let props = Json::obj([(
            "inventory",
            Json::obj([(
                "slots",
                Json::arr([
                    Json::Null,
                    Json::obj([("item", Json::from("bone")), ("count", Json::Num(2.0))]),
                    Json::obj([("item", Json::from("lantern")), ("count", Json::Num(1.0))]),
                    Json::obj([("item", Json::from("bone")), ("count", Json::Num(1.0))]),
                ]),
            )]),
        )]);
        assert_eq!(inventory_count(&props, "bone"), 3);
        assert_eq!(inventory_count(&props, "lantern"), 1);
        assert_eq!(inventory_count(&props, "silver_key"), 0);
    }

    #[test]
    fn probe_cases_cover_native_code_and_os_crate() {
        let cases = probe_cases("C:/repo/crates/specula-sdk", "C:/repo/crates/specula-platform");
        assert_eq!(cases.len(), 2);
        assert_eq!(cases[0].0, "native_code");
        assert!(cases[0].2.contains("GetAsyncKeyState"));
        assert_eq!(cases[1].0, "os_crate");
        assert!(cases[1].1.contains("specula-platform"));

        let toml = probe_cargo_toml(&cases[0].1);
        assert!(toml.contains("crate-type = [\"cdylib\"]"));
        assert!(toml.contains("[workspace]"));
    }

    #[test]
    fn mark_equality_checks_tick_hash_and_physics() {
        let a = Mark {
            at: "bones".to_owned(),
            tick: 42,
            hash: "abc".to_owned(),
            physics: Some("def".to_owned()),
        };
        let b = a.clone();
        let mut c = a.clone();
        c.physics = Some("ghi".to_owned());
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert_eq!(text(&a.to_json(), "at"), Some("bones"));
    }
}
