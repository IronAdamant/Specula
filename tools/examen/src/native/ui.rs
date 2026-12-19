//! `ui_check`: live check of the UI sight tools on Sepulcra (`docs/design/UI.md`), ported from
//! `scripts/ui_check.py`.
//!
//! Covers every screen set at Deck/1080p/4K and every UI-scale setting (start and busy states),
//! pseudo-locale report, gamepad walks through `ui_act` with `ui_frame` vs `ui_tree` outline
//! parity (plus 1280x720 at OS 175%), engine-thread budget checks, all R1 review probes (session
//! display isolation, capture focus, OS 175% scale steps, claim handling mid-wave, `ui_act` cap
//! mid-wave, review screen blocking, strict-budget stall check), and the windowed owner-only
//! display override probe.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::{Duration, Instant};

use specula_core::Json;

use super::mcp::{exe_path, url_for, Mcp, ProcEngine, Tally};
use super::{at, text, Cx};

const ADAPTER: &str = "integrated";
const DISPLAYS: &[(&str, [f64; 2])] = &[("deck", [1280.0, 800.0]), ("1080p", [1920.0, 1080.0]), ("4k", [3840.0, 2160.0])];
const SCALES: &[f64] = &[1.0, 1.5];
const UI_SCALES: &[f64] = &[0.8, 0.9, 1.0, 1.15, 1.3, 1.5];
const ALL_SETS: &[&[&str]] = &[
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
const SETTING_TARGETS: &[&str] = &["deck", "1080p", "4k", "16:10", "ultrawide"];
const RULES: &[&str] = &[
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
];
const KNOWN_STALLS: &[(&str, f64)] = &[("sight_frame", 80.0), ("ui_frame", 80.0)];

fn empty_obj() -> Json {
    Json::obj([] as [(&str, Json); 0])
}

fn jstrs(items: &[&str]) -> Json {
    Json::arr(items.iter().map(|s| Json::from(*s)))
}

fn jnums(items: &[f64]) -> Json {
    Json::arr(items.iter().map(|n| Json::Num(*n)))
}

fn known_stall_limit(key: &str) -> Option<f64> {
    KNOWN_STALLS.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}

fn remove_key(obj: &mut Json, key: &str) {
    if let Json::Obj(pairs) = obj {
        pairs.retain(|(k, _)| k != key);
    }
}

fn is_truthy(v: Option<&Json>) -> bool {
    match v {
        None | Some(Json::Null) | Some(Json::Bool(false)) => false,
        Some(Json::Bool(true)) => true,
        Some(Json::Num(n)) => *n != 0.0,
        Some(Json::Str(s)) => !s.is_empty(),
        Some(Json::Arr(a)) => !a.is_empty(),
        Some(Json::Obj(o)) => !o.is_empty(),
    }
}

fn act_loop(t: &mut Tally<'_>, m: &mut Mcp, mut args: Json) -> Result<(bool, Json), String> {
    let mut last_err = false;
    let mut last = Json::Null;
    for _ in 0..50 {
        let (is_err, j) = m.call_json("ui_act", args.clone())?;
        let rest = j.get("rest").cloned();
        last_err = is_err;
        last = j;
        if is_err || !is_truthy(rest.as_ref()) {
            return Ok((is_err, last));
        }
        if let Some(r) = rest {
            args.set("steps", r);
        }
        remove_key(&mut args, "display");
    }
    t.check(false, format!("ui_act never finished: {}", super::short(&last)));
    Ok((last_err, last))
}

fn record_findings(t: &mut Tally<'_>, prefix: &str, screens: &[&str], j: &Json) -> usize {
    let joined = screens.join("+");
    let mut quoted = 0usize;
    if let Some(findings) = j.get("findings").and_then(Json::as_array) {
        for f in findings {
            if text(f, "severity") == Some("error") {
                quoted += 1;
                t.check(
                    false,
                    format!(
                        "{prefix} ui_check {joined}: [{}] {} {}:{} {}",
                        text(f, "rule").unwrap_or("?"),
                        f.get("target").map(Json::to_string).unwrap_or_default(),
                        text(f, "screen").unwrap_or("?"),
                        text(f, "widget").unwrap_or("?"),
                        text(f, "message").unwrap_or(""),
                    ),
                );
            }
        }
    }
    quoted
}

fn check_outlines_against_tree(outlines: &[Json], tree_widgets: &[Json]) -> usize {
    let mut by_id: BTreeMap<(&str, &str), [f64; 4]> = BTreeMap::new();
    for w in tree_widgets {
        if w.get("clipped").and_then(Json::as_bool) == Some(true) {
            continue;
        }
        if let (Some(screen), Some(id), Some(rect)) = (text(w, "screen"), text(w, "id"), w.get("rect").and_then(Json::as_array)) {
            if rect.len() == 4 {
                if let (Some(a), Some(b), Some(c), Some(d)) = (rect[0].as_f64(), rect[1].as_f64(), rect[2].as_f64(), rect[3].as_f64()) {
                    by_id.insert((screen, id), [a, b, c, d]);
                }
            }
        }
    }
    let mut mismatched = 0usize;
    for o in outlines {
        if text(o, "surface") != Some("game") {
            continue;
        }
        if let (Some(screen), Some(id), Some(rect)) = (text(o, "screen"), text(o, "id"), o.get("rect").and_then(Json::as_array)) {
            if let Some(want) = by_id.get(&(screen, id)) {
                if rect.len() == 4 && (0..4).any(|i| rect[i].as_f64().is_none_or(|v| (v - want[i]).abs() > 1.0)) {
                    mismatched += 1;
                }
            }
        }
    }
    mismatched
}

pub fn check_scale_progression(seen: &[(f64, f64)]) -> (bool, bool) {
    let mut by: Vec<(f64, f64)> = seen.to_vec();
    by.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.total_cmp(&b.1)));
    by.dedup_by(|a, b| a.0.to_bits() == b.0.to_bits() && a.1.to_bits() == b.1.to_bits());
    let room = 720.0 / 480.0;
    let monotone = by.windows(2).all(|w| w[1].1 > w[0].1 + 1e-4 || (w[0].1 - room).abs() < 1e-3);
    let mut pick: BTreeMap<String, u64> = BTreeMap::new();
    for (u, v) in seen {
        pick.insert(format!("{u:.2}"), v.to_bits());
    }
    let keys = ["0.80", "1.00", "1.50"];
    let distinct: BTreeSet<u64> = keys.iter().filter_map(|k| pick.get(*k).copied()).collect();
    (monotone, distinct.len() == 3)
}

struct Walker<'a, 'c> {
    m: &'a mut Mcp,
    t: &'a mut Tally<'c>,
    name: &'a str,
    captures: Vec<Json>,
    checks: Vec<Json>,
    acts: usize,
}

impl<'a, 'c> Walker<'a, 'c> {
    fn new(m: &'a mut Mcp, t: &'a mut Tally<'c>, name: &'a str) -> Self {
        Self { m, t, name, captures: Vec::new(), checks: Vec::new(), acts: 0 }
    }

    fn act(&mut self, steps: Json, expect_top: Option<&str>, label: &str) -> Result<Json, String> {
        let (is_err, j) = act_loop(self.t, self.m, Json::obj([("steps", steps)]))?;
        self.acts += 1;
        if is_err {
            self.t.check(false, format!("{} {label}: ui_act failed: {}", self.name, super::short(&j)));
            return Ok(j);
        }
        let top = at(&j, "screens.0").and_then(Json::as_str);
        if let Some(want) = expect_top {
            if top != Some(want) {
                self.t.check(false, format!("{} {label}: expected '{want}' on top, have {:?} (steps {:?})", self.name, j.get("screens"), j.get("steps")));
            }
        }
        Ok(j)
    }

    fn check(&mut self, screens: &[&str], target: &Json, label: &str) -> Result<Json, String> {
        let j = self.m.json(
            "ui_check",
            Json::obj([
                ("screens", jstrs(screens)),
                ("targets", Json::arr([target.clone()])),
                ("scales", jnums(SCALES)),
                ("max_findings", Json::Num(20.0)),
            ]),
        )?;
        let errors = j.get("errors").and_then(Json::as_u64).unwrap_or(0);
        let warnings = j.get("warnings").and_then(Json::as_u64).unwrap_or(0);
        self.checks.push(Json::obj([
            ("screens", jstrs(screens)),
            ("target", target.clone()),
            ("errors", Json::Num(errors as f64)),
            ("warnings", Json::Num(warnings as f64)),
            ("ms", j.get("ms").cloned().unwrap_or(Json::Null)),
        ]));
        if errors > 0 {
            let prefix = format!("{} {label}", self.name);
            record_findings(self.t, &prefix, screens, &j);
        }
        Ok(j)
    }

    fn frame(&mut self, label: &str) -> Result<Json, String> {
        let j = self.m.json("ui_frame", empty_obj())?;
        let outlines = at(&j, "overlays.ui.outlines").and_then(Json::as_array).map(<[Json]>::to_vec).unwrap_or_default();
        let tree = self.m.json("ui_tree", Json::obj([("only", Json::from("interactive")), ("limit", Json::Num(200.0))]))?;
        let widgets = tree.get("widgets").and_then(Json::as_array).map(<[Json]>::to_vec).unwrap_or_default();
        let mismatched = check_outlines_against_tree(&outlines, &widgets);
        if mismatched > 0 {
            self.t.check(false, format!("{} {label}: {mismatched} outlines differ from ui_tree's rects", self.name));
        }
        if outlines.is_empty() {
            self.t.check(false, format!("{} {label}: ui_frame drew no outlines", self.name));
        }
        self.captures.push(Json::obj([
            ("label", Json::from(format!("{}_{label}", self.name).as_str())),
            ("path", at(&j, "image.path").cloned().unwrap_or(Json::Null)),
            ("packet", at(&j, "image.packet_path").cloned().unwrap_or(Json::Null)),
            ("size", Json::arr([at(&j, "image.width").cloned().unwrap_or(Json::Null), at(&j, "image.height").cloned().unwrap_or(Json::Null)])),
            ("outlines", Json::Num(outlines.len() as f64)),
            ("surfaces", at(&j, "overlays.ui.surfaces").cloned().unwrap_or(Json::Null)),
        ]));
        Ok(j)
    }
}

fn set_scale(w: &mut Walker<'_, '_>, want: f64) -> Result<(), String> {
    w.act(Json::parse(r#"[{"press":"pause"}]"#).expect("valid JSON"), Some("pause"), "open pause")?;
    w.act(Json::parse(r#"[{"activate":"settings"}]"#).expect("valid JSON"), Some("settings"), "open settings")?;
    let mut reached = false;
    for _ in 0..UI_SCALES.len() {
        let st = w.m.json("ui_tree", Json::obj([("screen", Json::from("hud")), ("limit", Json::Num(1.0))]))?;
        if (st.get("ui_scale").and_then(Json::as_f64).unwrap_or(0.0) - want).abs() < 1e-3 {
            reached = true;
            break;
        }
        w.act(Json::parse(r#"[{"activate":"ui_scale"}]"#).expect("valid JSON"), Some("settings"), "cycle ui scale")?;
    }
    if !reached {
        w.t.check(false, format!("{}: the UI scale never reached {want}", w.name));
    }
    w.act(Json::parse(r#"[{"press":"back"}]"#).expect("valid JSON"), Some("pause"), "settings back")?;
    w.act(Json::parse(r#"[{"press":"back"}]"#).expect("valid JSON"), Some("hud"), "resume")?;
    Ok(())
}

fn walk(w: &mut Walker<'_, '_>, target: &Json) -> Result<(), String> {
    w.act(Json::parse(r#"[{"wait":2}]"#).expect("valid JSON"), Some("hud"), "start")?;
    w.check(&["hud"], target, "hud")?;
    w.frame("hud")?;
    let j = w.act(Json::parse(r#"[{"press":"build_menu"}]"#).expect("valid JSON"), Some("radial"), "open radial")?;
    if at(&j, "screens.0").and_then(Json::as_str) == Some("radial") {
        w.check(&["hud", "radial"], target, "radial")?;
        w.frame("radial")?;
        for item in ["warding", "pillar", "brazier", "obelisk", "wall"] {
            let jj = w.act(Json::arr([Json::obj([("focus", Json::from(item))])]), None, &format!("radial focus {item}"))?;
            if text(&jj, "focused") != Some(item) {
                w.t.check(false, format!("{}: radial focus landed on {:?}, not {item}", w.name, text(&jj, "focused")));
            }
        }
        w.act(Json::parse(r#"[{"press":"back"}]"#).expect("valid JSON"), Some("hud"), "close radial")?;
    }
    w.act(Json::parse(r#"[{"press":"pause"}]"#).expect("valid JSON"), Some("pause"), "open pause")?;
    w.check(&["hud", "pause"], target, "pause")?;
    w.frame("pause")?;
    for sub in ["settings", "controls", "saves"] {
        w.act(Json::arr([Json::obj([("activate", Json::from(sub))])]), Some(sub), &format!("open {sub}"))?;
        w.check(&["hud", "pause", sub], target, sub)?;
        w.frame(sub)?;
        let tree = w.m.json("ui_tree", Json::obj([("screen", Json::from(sub)), ("only", Json::from("interactive")), ("limit", Json::Num(200.0))]))?;
        let widgets = tree.get("widgets").and_then(Json::as_array).map(<[Json]>::to_vec).unwrap_or_default();
        for b in widgets {
            let id = text(&b, "id");
            let enabled = b.get("enabled").and_then(Json::as_bool) == Some(true);
            if let (Some(id), true) = (id, enabled) {
                if !id.is_empty() {
                    let jj = w.act(Json::arr([Json::obj([("focus", Json::from(id))])]), None, &format!("{sub} focus {id}"))?;
                    if text(&jj, "focused") != Some(id) {
                        w.t.check(false, format!("{}: focus on {sub}:{id} landed on {:?}", w.name, text(&jj, "focused")));
                    }
                }
            }
        }
        w.act(Json::parse(r#"[{"press":"back"}]"#).expect("valid JSON"), Some("pause"), &format!("close {sub}"))?;
    }
    w.act(Json::parse(r#"[{"activate":"restart"}]"#).expect("valid JSON"), Some("confirm"), "open confirm")?;
    w.check(&["hud", "pause", "confirm"], target, "confirm")?;
    w.frame("confirm")?;
    w.act(Json::parse(r#"[{"focus":"confirm_yes"},{"focus":"confirm_no"},{"press":"accept"}]"#).expect("valid JSON"), Some("pause"), "confirm no")?;
    w.act(Json::parse(r#"[{"activate":"pause_speed"}]"#).expect("valid JSON"), Some("pause"), "speed")?;
    w.act(Json::parse(r#"[{"press":"back"}]"#).expect("valid JSON"), Some("hud"), "resume")?;
    for screens in [&["hud", "victory"][..], &["hud", "defeat"][..], &["title"][..]] {
        w.check(screens, target, screens[screens.len() - 1])?;
    }
    Ok(())
}

fn check_every_setting(m: &mut Mcp, t: &mut Tally<'_>, label: &str) -> Result<Json, String> {
    let smaller: Vec<f64> = UI_SCALES.iter().copied().filter(|&s| s < 1.0).collect();
    let larger: Vec<f64> = UI_SCALES.iter().copied().filter(|&s| s >= 1.0).collect();
    let no_legibility: Vec<&str> = RULES.iter().copied().filter(|&r| r != "legibility").collect();
    let passes: Vec<(&[f64], &[&str])> = vec![(&larger[..3], RULES), (&larger[3..], RULES), (&smaller, &no_legibility)];
    let mut small_legibility = 0u64;
    for screens in ALL_SETS {
        let mut errors = 0u64;
        let mut warnings = 0u64;
        for (scales, rules) in &passes {
            if scales.is_empty() {
                continue;
            }
            let j = m.json(
                "ui_check",
                Json::obj([
                    ("screens", jstrs(screens)),
                    ("targets", jstrs(SETTING_TARGETS)),
                    ("scales", jnums(scales)),
                    ("rules", jstrs(rules)),
                    ("max_findings", Json::Num(50.0)),
                ]),
            )?;
            let e = j.get("errors").and_then(Json::as_u64).unwrap_or(0);
            errors += e;
            warnings += j.get("warnings").and_then(Json::as_u64).unwrap_or(0);
            let quoted = record_findings(t, label, screens, &j) as u64;
            if e > quoted {
                t.check(false, format!("{label} ui_check {} at {scales:?}: {e} errors, more than it quoted ({quoted})", screens.join("+")));
            }
        }
        if !smaller.is_empty() {
            let j = m.json(
                "ui_check",
                Json::obj([
                    ("screens", jstrs(screens)),
                    ("targets", jstrs(SETTING_TARGETS)),
                    ("scales", jnums(&smaller)),
                    ("rules", jstrs(&["legibility"])),
                    ("max_findings", Json::Num(1.0)),
                ]),
            )?;
            small_legibility += j.get("errors").and_then(Json::as_u64).unwrap_or(0);
        }
        t.check(errors == 0, format!("ui_check {label} {} every setting on {} displays: {errors} errors, {warnings} warnings", screens.join("+"), SETTING_TARGETS.len()));
    }
    Ok(Json::obj([("label", Json::from(label)), ("legibility_errors_under_1x", Json::Num(small_legibility as f64))]))
}

fn probes(t: &mut Tally<'_>, exe: &Path, port: u64, out: &Path) -> Result<Json, String> {
    let mut res = empty_obj();
    let caps_s = out.join("probe-captures").to_string_lossy().into_owned();
    let saves_s = out.join("probe-saves").to_string_lossy().into_owned();
    let args = ["--headless", "--adapter", ADAPTER, "--owner", "boss", "--reviewer", "rev", "--strict-budget", "--captures", &caps_s, "--saves", &saves_s, "--", "--seed", "7", "--mute", "--title", "off"];
    let mut eng = ProcEngine::start(exe, port, &out.join("engine-probes.log"), &args, out)?;
    let mut all_stalls_known = true;
    {
        let mut boss = Mcp::connect(&url_for(port), "boss", true, Some("all"))?;
        let mut alice = Mcp::connect(&url_for(port), "alice", true, Some("all"))?;
        let mut mal = Mcp::connect(&url_for(port), "mallory", true, Some("all"))?;
        let mut rev = Mcp::connect(&url_for(port), "rev", true, Some("all"))?;
        boss.hello("boss", "owner", None)?;
        alice.hello("alice", "builder", None)?;
        mal.hello("mallory", "builder", None)?;
        rev.hello("rev", "reviewer", None)?;
        let _ = alice.call_json("time_control", Json::obj([("action", Json::from("pause"))]))?;

        // Finding 1: per-session display isolation.
        let (e, r) = mal.call_json("ui_act", Json::parse(r#"{"display":{"safe_area":[320,512,320,512],"os_scale":5,"size":[1024,768]},"steps":[]}"#).expect("valid JSON"))?;
        let (_, tr) = alice.call_json("ui_tree", Json::obj([("limit", Json::Num(1.0)), ("fresh", Json::Bool(true))]))?;
        let d = tr.get("display").cloned().unwrap_or(Json::Null);
        let d_size: Vec<u64> = d.get("size").and_then(Json::as_array).map(|a| a.iter().filter_map(Json::as_u64).collect()).unwrap_or_default();
        t.check(!e && d_size == [1280, 800] && d.get("os_scale").is_none_or(Json::is_null) && !is_truthy(d.get("set_by")), format!("probe display: mallory's display isolated from alice ({d})"));
        res.set("display_per_session", Json::obj([("mallory", r.get("display").cloned().unwrap_or(Json::Null)), ("alice", d)]));
        let _ = mal.call_json("ui_act", Json::parse(r#"{"display":{"safe_area":[0,0,0,0],"os_scale":null,"size":[1280,800]},"steps":[]}"#).expect("valid JSON"))?;

        // Finding 2: ui_frame outlines the player's focus.
        let (_, j) = act_loop(t, &mut alice, Json::parse(r#"{"steps":[{"press":"pause"},{"focus":"controls"}]}"#).expect("valid JSON"))?;
        let (_, f) = alice.call_json("ui_frame", empty_obj())?;
        let focused: Vec<String> = at(&f, "overlays.ui.outlines")
            .and_then(Json::as_array)
            .map(|a| a.iter().filter(|o| o.get("focused").and_then(Json::as_bool) == Some(true)).filter_map(|o| text(o, "id").map(str::to_owned)).collect())
            .unwrap_or_default();
        t.check(text(&j, "focused") == Some("controls") && focused == ["controls"], format!("probe focus: ui_act focused {:?}, ui_frame outlines {focused:?}", text(&j, "focused")));
        act_loop(t, &mut alice, Json::parse(r#"{"steps":[{"press":"back"}]}"#).expect("valid JSON"))?;

        // Finding 6: every UI-scale setting is a size on 1280x720 at OS 175%.
        let _ = alice.call_json("ui_act", Json::parse(r#"{"display":{"size":[1280,720],"os_scale":1.75},"steps":[]}"#).expect("valid JSON"))?;
        act_loop(t, &mut alice, Json::parse(r#"{"steps":[{"press":"pause"},{"activate":"settings"}]}"#).expect("valid JSON"))?;
        let mut seen = Vec::new();
        for _ in 0..UI_SCALES.len() {
            let (_, tr) = alice.call_json("ui_tree", Json::obj([("screen", Json::from("hud")), ("limit", Json::Num(1.0)), ("fresh", Json::Bool(true))]))?;
            if let (Some(u), Some(v)) = (tr.get("ui_scale").and_then(Json::as_f64), at(&tr, "view.scale").and_then(Json::as_f64)) {
                seen.push((u, v));
            }
            act_loop(t, &mut alice, Json::parse(r#"{"steps":[{"activate":"ui_scale"}]}"#).expect("valid JSON"))?;
        }
        act_loop(t, &mut alice, Json::parse(r#"{"steps":[{"press":"back"},{"press":"back"}]}"#).expect("valid JSON"))?;
        let (mono, distinct3) = check_scale_progression(&seen);
        t.check(mono, format!("probe ui scale: monotone up to window room on 175% window ({seen:?})"));
        t.check(distinct3, format!("probe ui scale: 0.8, 1.0 and 1.5 differ on 175% window ({seen:?})"));
        let _ = alice.call_json("ui_act", Json::parse(r#"{"display":{"size":[1280,800],"os_scale":null},"steps":[]}"#).expect("valid JSON"))?;

        // Findings 4 & 5: claims during a busy wave and ui_act cap mid-wave.
        let _ = alice.call_json("time_control", Json::obj([("action", Json::from("resume"))]))?;
        let _ = alice.call_json("play_control", Json::obj([("speed", Json::Num(4.0))]))?;
        for _ in 0..3 {
            let _ = alice.call_json("play_command", Json::obj([("action", Json::from("call_wave"))]))?;
            std::thread::sleep(Duration::from_secs(3));
        }
        let (_, st) = alice.call_json("play_state", empty_obj())?;
        res.set("wave", Json::obj([("tick", st.get("tick").cloned().unwrap_or(Json::Null)), ("wave", st.get("wave").cloned().unwrap_or(Json::Null)), ("enemies", st.get("enemies").cloned().unwrap_or(Json::Null))]));
        let (ce, c) = alice.call_json("claim_take", Json::parse(r#"{"region":{"min":[-500,-500,-500],"max":[500,500,500]}}"#).expect("valid JSON"))?;
        t.check(!ce, format!("probe claims: alice's claim: {}", super::short(&c)));
        let mut wait_errs = 0usize;
        for _ in 0..3 {
            let (we, _) = mal.call_json("ui_act", Json::parse(r#"{"steps":[{"wait":5}]}"#).expect("valid JSON"))?;
            if we {
                wait_errs += 1;
            }
        }
        t.check(wait_errs == 0, format!("probe claims: mallory's waits allowed under alice's claim ({wait_errs} refused)"));
        let (e1, r1) = mal.call_json("ui_act", Json::parse(r#"{"steps":[{"press":"pause"}]}"#).expect("valid JSON"))?;
        let (e2, r2) = mal.call_json("play_control", Json::obj([("paused", Json::Bool(true))]))?;
        t.check(e1 == e2, format!("probe claims: pause by ui_act ({e1}, {:?}) matches play_control ({e2}, {:?})", text(&r1, "error"), text(&r2, "error")));
        if !e2 {
            let _ = mal.call_json("play_control", Json::obj([("paused", Json::Bool(false))]))?;
        }
        let _ = alice.call_json("claim_release", Json::obj([("all", Json::Bool(true))]))?;
        if !e1 {
            act_loop(t, &mut mal, Json::parse(r#"{"steps":[{"press":"back"}]}"#).expect("valid JSON"))?;
        }
        let mut big_runs = Vec::new();
        let mut max_ms = 0.0f64;
        for _ in 0..4 {
            let t0 = Instant::now();
            let (be, br) = mal.call_json("ui_act", Json::parse(r#"{"steps":[{"wait":120},{"wait":40}],"settle":0}"#).expect("valid JSON"))?;
            let wall_ms = (t0.elapsed().as_secs_f64() * 10000.0).round() / 10.0;
            let ms = br.get("ms").and_then(Json::as_f64).unwrap_or(0.0);
            if ms > max_ms {
                max_ms = ms;
            }
            if be {
                t.check(false, format!("probe budget: ui_act failed mid-wave: {}", super::short(&br)));
            }
            big_runs.push(Json::obj([
                ("ms", br.get("ms").cloned().unwrap_or(Json::Null)),
                ("frames", br.get("frames").cloned().unwrap_or(Json::Null)),
                ("stopped", br.get("stopped").cloned().unwrap_or(Json::Null)),
                ("frames_left", br.get("frames_left").cloned().unwrap_or(Json::Null)),
                ("wall_ms", Json::Num(wall_ms)),
            ]));
        }
        t.check(max_ms <= 25.0, format!("probe budget: ui_act at its cap mid-wave max {max_ms:.2} ms <= 25 ms"));
        res.set("ui_act_cap_mid_wave", Json::Arr(big_runs));

        // Finding 3: review screen open blocks game outlines.
        let _ = rev.call_json("review_screen", Json::obj([("action", Json::from("open"))]))?;
        let (ge, gr) = alice.call_json("ui_act", Json::parse(r#"{"surface":"game","steps":[{"press":"pause"}]}"#).expect("valid JSON"))?;
        t.check(ge && gr.to_string().contains("engine_screen_open"), format!("probe review: game ui_act under review screen refused ({})", super::short(&gr)));
        let (_, f) = alice.call_json("ui_frame", empty_obj())?;
        let game_outlines: Vec<&Json> = at(&f, "overlays.ui.outlines")
            .and_then(Json::as_array)
            .map(|a| a.iter().filter(|o| text(o, "surface") == Some("game")).collect())
            .unwrap_or_default();
        let game_open = game_outlines.iter().filter(|o| o.get("blocked").and_then(Json::as_bool) != Some(true)).count();
        let game_focused = game_outlines.iter().filter(|o| o.get("focused").and_then(Json::as_bool) == Some(true)).count();
        t.check(!game_outlines.is_empty() && game_open == 0 && game_focused == 0, format!("probe review: game outlines blocked ({} total, {game_open} open, {game_focused} focused)", game_outlines.len()));
        let (me, mr) = mal.call_json("ui_act", Json::parse(r#"{"surface":"review","device":"keyboard","steps":[{"press":"Key.F9"}]}"#).expect("valid JSON"))?;
        t.check(me && mr.to_string().contains("owner_only"), "probe review: non-owner cannot drive review screen");
        let (be, br) = boss.call_json("ui_act", Json::parse(r#"{"surface":"review","device":"keyboard","steps":[{"press":"Key.F9"}]}"#).expect("valid JSON"))?;
        t.check(!be, format!("probe review: owner closed review screen ({})", super::short(&br)));

        std::thread::sleep(Duration::from_millis(1500));
        let (_, inc) = boss.call_json("trace_incidents", Json::obj([("code", Json::from("engine.stall"))]))?;
        let stalls = inc.get("incidents").and_then(Json::as_array).map(<[Json]>::to_vec).unwrap_or_default();
        let mut new_stalls = Vec::new();
        let mut stall_entries = Vec::new();
        for x in stalls {
            let key = text(&x, "key").unwrap_or("");
            if key == "replay_check" {
                stall_entries.push(Json::obj([("key", Json::from("replay_check")), ("summary", x.get("summary").cloned().unwrap_or(Json::Null)), ("known", Json::Bool(true))]));
                continue;
            }
            let id = x.get("id").cloned().unwrap_or(Json::Null);
            let (_, detail) = boss.call_json("trace_incident", Json::obj([("id", id)]))?;
            let peak = detail.get("peak_ms").and_then(Json::as_f64);
            let most = known_stall_limit(key);
            let known = matches!((most, peak), (Some(lim), Some(p)) if p <= lim);
            if !known {
                all_stalls_known = false;
                new_stalls.push(text(&x, "summary").unwrap_or(key).to_owned());
            }
            stall_entries.push(Json::obj([
                ("key", Json::from(key)),
                ("summary", x.get("summary").cloned().unwrap_or(Json::Null)),
                ("count", x.get("count").cloned().unwrap_or(Json::Null)),
                ("peak_ms", peak.map_or(Json::Null, Json::Num)),
                ("known", Json::Bool(known)),
            ]));
        }
        t.check(new_stalls.is_empty(), format!("probe budget: no unexpected engine-thread stalls ({new_stalls:?})"));
        res.set("stalls", Json::Arr(stall_entries));
        boss.close();
        alice.close();
        mal.close();
        rev.close();
    }
    let (exit_code, _) = eng.stop()?;
    res.set("exit_code", exit_code.map_or(Json::Null, |c| Json::Num(f64::from(c))));
    t.check(matches!(exit_code, Some(0) | None) || all_stalls_known, format!("probes: strict-budget engine exited {exit_code:?}"));
    Ok(res)
}

fn windowed_probe(t: &mut Tally<'_>, exe: &Path, port: u64, out: &Path) -> Result<Json, String> {
    let caps_s = out.join("window-captures").to_string_lossy().into_owned();
    let args = ["--adapter", ADAPTER, "--size", "1280x720", "--owner", "boss", "--captures", &caps_s, "--", "--seed", "7", "--mute", "--title", "off"];
    let mut eng = ProcEngine::start(exe, port, &out.join("engine-window-probe.log"), &args, out)?;
    let mut res = empty_obj();
    {
        let mut mal = Mcp::connect(&url_for(port), "mallory", true, Some("all"))?;
        let mut boss = Mcp::connect(&url_for(port), "boss", true, Some("all"))?;
        mal.hello("mallory", "builder", None)?;
        boss.hello("boss", "owner", None)?;
        std::thread::sleep(Duration::from_secs(3));
        let (_, before) = mal.call_json("ui_tree", Json::obj([("limit", Json::Num(1.0))]))?;
        let (e, r) = mal.call_json("ui_act", Json::parse(r#"{"display":{"safe_area":[288,512,288,512],"os_scale":0.5},"steps":[]}"#).expect("valid JSON"))?;
        std::thread::sleep(Duration::from_secs(1));
        let (_, after) = mal.call_json("ui_tree", Json::obj([("limit", Json::Num(1.0))]))?;
        let refused = e && r.to_string().contains("owner_only");
        t.check(refused && before.get("view") == after.get("view"), "window probe: non-owner display override refused and view unchanged");
        res.set("non_owner", Json::obj([("refused", Json::Bool(refused)), ("view_before", before.get("view").cloned().unwrap_or(Json::Null)), ("view_after", after.get("view").cloned().unwrap_or(Json::Null))]));
        let (oe, or) = boss.call_json("ui_act", Json::parse(r#"{"display":{"safe_area":[24,0,24,0]},"steps":[]}"#).expect("valid JSON"))?;
        t.check(!oe && at(&or, "display.set_by").and_then(Json::as_str) == Some("boss"), format!("window probe: owner override attributed to boss ({})", super::short(&or)));
        res.set("owner", or.get("display").cloned().unwrap_or(Json::Null));
        let (fe, fr) = mal.call_json("ui_frame", Json::parse(r#"{"display":{"os_scale":1.0,"safe_area":[0,0,0,0]}}"#).expect("valid JSON"))?;
        t.check(!fe, format!("window probe: ui_frame with its own display succeeded ({})", super::short(&fr)));
        res.set("capture_display", at(&fr, "image.path").cloned().unwrap_or(Json::Null));
        let (_, tr) = mal.call_json("ui_tree", Json::obj([("limit", Json::Num(1.0))]))?;
        let safe: Vec<u64> = at(&tr, "display.safe_area").and_then(Json::as_array).map(|a| a.iter().filter_map(Json::as_u64).collect()).unwrap_or_default();
        t.check(safe == [24, 0, 24, 0], format!("window probe: capture display did not persist ({safe:?})"));
        mal.close();
        boss.close();
    }
    let (_, log) = eng.stop()?;
    let ve = ProcEngine::validation_errors(&log);
    res.set("validation_errors", ve.map_or(Json::Null, |n| Json::Num(n as f64)));
    t.check(ve == Some(0), format!("window probe: {ve:?} validation errors"));
    Ok(res)
}

pub fn ui_check(cx: &mut Cx) -> Result<String, String> {
    let exe = exe_path("sepulcra", true);
    if !exe.is_file() {
        return Err(format!("{} not found: cargo build --release -p sepulcra-app", exe.display()));
    }
    let out = cx.out.clone();
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let port = cx.port;
    let caps_s = out.join("captures").to_string_lossy().into_owned();
    let mut t = Tally::new(cx);
    let mut summary = empty_obj();
    let mut walks = Vec::new();
    let main_val_errs;

    {
        let args = ["--headless", "--adapter", ADAPTER, "--captures", &caps_s, "--", "--seed", "7", "--mute", "--title", "off"];
        let mut eng = ProcEngine::start(&exe, port, &out.join("engine.log"), &args, &out)?;
        {
            let mut mcp = eng.mcp("ui-playtester")?;
            mcp.hello("ui-playtester", "playtester", None)?;
            mcp.call("time_control", Json::obj([("action", Json::from("pause"))]))?;
            let display_names: Vec<&str> = DISPLAYS.iter().map(|(n, _)| *n).collect();
            for screens in ALL_SETS {
                let j = mcp.json(
                    "ui_check",
                    Json::obj([
                        ("screens", jstrs(screens)),
                        ("targets", jstrs(&display_names)),
                        ("scales", jnums(SCALES)),
                        ("max_findings", Json::Num(50.0)),
                    ]),
                )?;
                let errs = j.get("errors").and_then(Json::as_u64).unwrap_or(0);
                let warns = j.get("warnings").and_then(Json::as_u64).unwrap_or(0);
                if errs > 0 {
                    record_findings(&mut t, "start", screens, &j);
                } else {
                    t.check(true, format!("ui_check {} 0 errors, {warns} warnings ({:?} ms)", screens.join("+"), j.get("ms")));
                }
            }
            let s_start = check_every_setting(&mut mcp, &mut t, "start")?;
            let busy_calls = [
                ("play_command", r#"{"action":"place","stone":"warding","cell":"top:12,9"}"#),
                ("play_ui", r#"{"press":"build_pillar"}"#),
                ("play_ui", r#"{"press":"pause_button"}"#),
                ("play_ui", r#"{"select":"top:12,9"}"#),
            ];
            for (tool, raw_args) in busy_calls {
                let (err, j) = mcp.call_json(tool, Json::parse(raw_args).expect("valid JSON"))?;
                if err {
                    t.check(false, format!("busy state: {tool} {raw_args}: {}", super::short(&j)));
                }
            }
            let s_busy = check_every_setting(&mut mcp, &mut t, "busy")?;
            summary.set("settings", Json::arr([s_start, s_busy]));
            let _ = mcp.call_json("play_ui", Json::obj([("press", Json::from("deselect"))]))?;
            let _ = mcp.call_json("play_ui", Json::obj([("press", Json::from("resume_button"))]))?;

            let p = mcp.json(
                "ui_check",
                Json::obj([
                    ("screens", jstrs(&["hud", "pause"])),
                    ("targets", jstrs(&["deck"])),
                    ("pseudo", Json::Bool(true)),
                    ("max_findings", Json::Num(10.0)),
                ]),
            )?;
            summary.set(
                "pseudo",
                Json::obj([
                    ("errors", p.get("errors").cloned().unwrap_or(Json::Null)),
                    ("warnings", p.get("warnings").cloned().unwrap_or(Json::Null)),
                    ("by_rule", p.get("by_rule").cloned().unwrap_or(Json::Null)),
                ]),
            );
            t.cx.say(format!("pseudo-locale hud+pause at deck: {:?} errors, {:?} warnings {:?}", p.get("errors"), p.get("warnings"), p.get("by_rule")));

            for (name, size) in DISPLAYS {
                mcp.json("ui_act", Json::obj([("display", Json::obj([("size", jnums(size))])), ("steps", Json::arr([] as [Json; 0]))]))?;
                for &scale in SCALES {
                    let wname = format!("{name}@{scale}");
                    let mut w = Walker::new(&mut mcp, &mut t, &wname);
                    if (scale - 1.0).abs() > 1e-6 {
                        set_scale(&mut w, scale)?;
                    }
                    walk(&mut w, &Json::from(*name))?;
                    if (scale - 1.0).abs() > 1e-6 {
                        set_scale(&mut w, 1.0)?;
                    }
                    walks.push(Json::obj([
                        ("name", Json::from(wname.as_str())),
                        ("acts", Json::Num(w.acts as f64)),
                        ("checks", Json::Arr(w.checks)),
                        ("captures", Json::Arr(w.captures)),
                    ]));
                }
            }
            let laptop = Json::parse(r#"{"name":"window_1280x720_os175","size":[1280,720],"os_scale":1.75}"#).expect("valid JSON");
            mcp.json("ui_act", Json::parse(r#"{"display":{"size":[1280,720],"os_scale":1.75},"steps":[]}"#).expect("valid JSON"))?;
            let mut w = Walker::new(&mut mcp, &mut t, "laptop175");
            walk(&mut w, &laptop)?;
            walks.push(Json::obj([
                ("name", Json::from("laptop175")),
                ("acts", Json::Num(w.acts as f64)),
                ("checks", Json::Arr(w.checks)),
                ("captures", Json::Arr(w.captures)),
            ]));
            mcp.json("ui_act", Json::parse(r#"{"display":{"os_scale":null},"steps":[]}"#).expect("valid JSON"))?;

            mcp.json("ui_act", Json::parse(r#"{"display":{"size":[1280,800]},"steps":[]}"#).expect("valid JSON"))?;
            let big_act = mcp.json("ui_act", Json::parse(r#"{"steps":[{"wait":120},{"wait":40}],"settle":0}"#).expect("valid JSON"))?;
            let big_check = mcp.json("ui_check", Json::parse(r#"{"screens":["hud","pause","saves"],"targets":["deck","1080p","4k","ultrawide"],"scales":[1,1.25,1.5,2],"max_findings":1}"#).expect("valid JSON"))?;
            let act_ms = big_act.get("ms").and_then(Json::as_f64).unwrap_or(0.0);
            let check_ms = big_check.get("ms").and_then(Json::as_f64).unwrap_or(0.0);
            let per_layout = check_ms / 16.0;
            t.check(act_ms <= 30.0, format!("ui_act at its limit took {act_ms} ms on the engine thread (budget 30)"));
            t.check(per_layout <= 10.0, format!("ui_check slice took {per_layout:.1} ms (limit 10)"));
            summary.set("budget", Json::obj([("ui_act_160_frames_ms", Json::Num(act_ms)), ("ui_check_16_layouts_ms", Json::Num(check_ms)), ("ui_check_per_layout_ms", Json::Num(per_layout))]));

            let (re, rr) = mcp.call_json("ui_act", Json::parse(r#"{"surface":"review","steps":[{"press":"accept"}]}"#).expect("valid JSON"))?;
            t.check(re && rr.to_string().contains("owner_only"), "ui_act on the review screen by a non-owner refused with owner_only");
            mcp.close();
        }
        let (_, log) = eng.stop()?;
        main_val_errs = ProcEngine::validation_errors(&log);
    }

    summary.set("walks", Json::Arr(walks));
    summary.set("validation_errors", main_val_errs.map_or(Json::Null, |n| Json::Num(n as f64)));
    t.cx.say(format!("main ui_check validation errors: {main_val_errs:?}"));
    let pr = probes(&mut t, &exe, port + 2, &out)?;
    summary.set("probes", pr);
    let wp = windowed_probe(&mut t, &exe, port + 3, &out)?;
    summary.set("window_probe", wp);
    summary.set("failures", Json::arr(t.fails.iter().map(|s| Json::from(s.as_str()))));
    std::fs::write(out.join("summary.json"), summary.to_pretty()).map_err(|e| format!("summary.json: {e}"))?;
    t.finish("Sepulcra UI checks, gamepad walks, outlines, review probes and owner display override verified".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outline_checker_matches_game_rects_within_one_pixel() {
        let tree = vec![
            Json::parse(r#"{"screen":"pause","id":"controls","rect":[10,20,100,40],"clipped":false}"#).unwrap(),
            Json::parse(r#"{"screen":"pause","id":"hidden","rect":[0,0,50,20],"clipped":true}"#).unwrap(),
        ];
        let good = vec![
            Json::parse(r#"{"surface":"game","screen":"pause","id":"controls","rect":[10.5,19.5,100.0,40.5]}"#).unwrap(),
            Json::parse(r#"{"surface":"game","screen":"pause","id":"hidden","rect":[99,99,99,99]}"#).unwrap(),
            Json::parse(r#"{"surface":"review","screen":"pause","id":"controls","rect":[0,0,0,0]}"#).unwrap(),
        ];
        assert_eq!(check_outlines_against_tree(&good, &tree), 0);
        let bad = vec![Json::parse(r#"{"surface":"game","screen":"pause","id":"controls","rect":[15,20,100,40]}"#).unwrap()];
        assert_eq!(check_outlines_against_tree(&bad, &tree), 1);
    }

    #[test]
    fn scale_progression_enforces_monotonicity_and_three_distinct_anchors() {
        let ok = vec![(0.8, 1.0), (1.0, 1.15), (1.15, 1.3), (1.3, 1.5), (1.5, 1.5)];
        assert_eq!(check_scale_progression(&ok), (true, true));
        let flat = vec![(0.8, 1.0), (1.0, 1.0), (1.5, 1.0)];
        assert_eq!(check_scale_progression(&flat), (false, false));
    }
}
