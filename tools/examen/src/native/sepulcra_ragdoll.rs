//! `sepulcra_ragdoll_check`: films a shambler's ragdoll death in a live game of Sepulcra (ported
//! from `scripts/sepulcra_ragdoll.py`).
//!
//! Launches release `sepulcra` windowed on the discrete GPU, plays the `centre` layout until the
//! first ragdoll appears (`physics_joints {ragdolls: true}`), captures a filmstrip around the
//! body at ticks `[0, 3, 6, 12, 18, 30, 45, 60]`, reads `ragdoll_info` at tick 60, records
//! `summary.json`, and fails when no ragdoll appears, a motion check fails, or validation errors
//! occur at shutdown.

use specula_core::Json;

use super::mcp::{exe_path, first_text, Mcp, ProcEngine, Tally};
use super::{at, text, Cx};
use crate::run::root;

const LAYOUT_REL: &str = "games/sepulcra/data/layouts/centre.json";
const FILM: &[u64] = &[0, 3, 6, 12, 18, 30, 45, 60];
const INFO_AT: u64 = 60;
const SEED: &str = "7";

fn empty_obj() -> Json {
    Json::obj([] as [(&str, Json); 0])
}

fn vec3(v: [f64; 3]) -> Json {
    Json::arr(v.into_iter().map(Json::Num))
}

fn to_play_args(entry: &Json) -> Result<Json, String> {
    if let Some(stone) = entry.get("place").and_then(Json::as_str) {
        let cell = entry
            .get("at")
            .and_then(Json::as_str)
            .ok_or_else(|| format!("place entry missing at: {entry}"))?;
        return Ok(Json::obj([
            ("action", Json::from("place")),
            ("stone", Json::from(stone)),
            ("cell", Json::from(cell)),
        ]));
    }
    for action in ["upgrade", "sell", "wall", "unwall"] {
        if let Some(cell) = entry.get(action).and_then(Json::as_str) {
            return Ok(Json::obj([
                ("action", Json::from(action)),
                ("cell", Json::from(cell)),
            ]));
        }
    }
    if entry.get("call_wave").is_some() {
        return Ok(Json::obj([("action", Json::from("call_wave"))]));
    }
    Err(format!("unknown layout entry: {entry}"))
}

fn extract_trunk_pos(start: &Json) -> Option<[f64; 3]> {
    let parts = start.get("parts")?.as_array()?;
    let trunk = parts.iter().find(|p| {
        matches!(
            text(p, "bone"),
            Some("hips") | Some("spine") | Some("chest")
        )
    })?;
    let pos = trunk.get("position")?.as_array()?;
    if pos.len() < 3 {
        return None;
    }
    Some([pos[0].as_f64()?, pos[1].as_f64()?, pos[2].as_f64()?])
}

fn ragdoll_camera(trunk: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    let target = [trunk[0], (trunk[1] - 0.6).max(0.0), trunk[2]];
    let eye = [trunk[0] + 4.5, trunk[1] + 2.5, trunk[2] + 4.5];
    (eye, target)
}

fn record_motion_checks(info: &Json, tally: &mut Tally<'_>) -> bool {
    let checks = info.get("checks");
    if let Some(list) = checks.and_then(|c| c.get("checks")).and_then(Json::as_array) {
        for c in list {
            let passed = c.get("passed").and_then(Json::as_bool) == Some(true);
            let name = text(c, "check").unwrap_or("?");
            let value = c.get("value").map(Json::to_string).unwrap_or_default();
            let unit = text(c, "unit").unwrap_or("");
            let limit = c.get("limit").map(Json::to_string).unwrap_or_default();
            let bone = text(c, "bone").unwrap_or("");
            tally.check(
                passed,
                format!("{name}: {value} {unit} (limit {limit}, {bone})"),
            );
        }
    }
    checks
        .and_then(|c| c.get("passed"))
        .and_then(Json::as_bool)
        == Some(true)
}

struct RagdollRun<'a> {
    mcp: &'a mut Mcp,
    entries: Vec<Json>,
    next: usize,
}

impl<'a> RagdollRun<'a> {
    fn new(mcp: &'a mut Mcp) -> Result<Self, String> {
        let layout_path = root().join(LAYOUT_REL);
        let raw = std::fs::read_to_string(&layout_path)
            .map_err(|e| format!("{}: {e}", layout_path.display()))?;
        let layout = Json::parse(&raw).map_err(|e| format!("{}: {e}", layout_path.display()))?;
        let entries = layout
            .get("commands")
            .and_then(Json::as_array)
            .map(<[Json]>::to_vec)
            .ok_or_else(|| "centre.json missing commands array".to_owned())?;
        Ok(Self {
            mcp,
            entries,
            next: 0,
        })
    }

    fn state(&mut self) -> Result<Json, String> {
        self.mcp.json("play_state", empty_obj())
    }

    fn drive(&mut self) -> Result<(), String> {
        let mut st = self.state()?;
        while self.next < self.entries.len() {
            let e = &self.entries[self.next];
            if let Some(w) = e.get("wave").and_then(Json::as_u64) {
                if st.get("wave").and_then(Json::as_u64).unwrap_or(0) < w {
                    return Ok(());
                }
            }
            if let Some(t) = e.get("tick").and_then(Json::as_u64) {
                if st.get("tick").and_then(Json::as_u64).unwrap_or(0) < t {
                    return Ok(());
                }
            }
            let args = to_play_args(e)?;
            let res = self.mcp.raw_call("play_command", args)?;
            if res.get("isError").and_then(Json::as_bool) == Some(true) {
                let err_txt = first_text(&res).unwrap_or("{}");
                let err = Json::parse(err_txt).unwrap_or_else(|_| empty_obj());
                if err.get("code").and_then(Json::as_str) == Some("not_enough_dust") {
                    return Ok(());
                }
            }
            self.next += 1;
            st = self.state()?;
        }
        Ok(())
    }

    fn step(&mut self, ticks: u64) -> Result<(), String> {
        let mut left = ticks;
        while left > 0 {
            let n = left.min(500);
            self.mcp.call(
                "time_control",
                Json::obj([("action", Json::from("step")), ("ticks", Json::Num(n as f64))]),
            )?;
            left -= n;
        }
        Ok(())
    }
}

pub fn sepulcra_ragdoll_check(cx: &mut Cx) -> Result<String, String> {
    if cx.port == 7471 {
        return Err("use another port than 7471 (reserved for your working engine)".to_owned());
    }
    let exe = exe_path("sepulcra", true);
    if !exe.is_file() {
        return Err(format!(
            "{} not found: cargo build -p sepulcra-app --release",
            exe.display()
        ));
    }
    let out = cx.out.clone();
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let captures_s = out.join("captures").to_string_lossy().into_owned();
    let log_path = out.join("engine.log");
    let args = [
        "--adapter",
        "discrete",
        "--captures",
        &captures_s,
        "--size",
        "1280x720",
        "--",
        "--seed",
        SEED,
        "--mute",
    ];
    let mut engine = ProcEngine::start(&exe, cx.port, &log_path, &args, &out)?;
    let mut tally = Tally::new(cx);

    let summary_res = (|| -> Result<Json, String> {
        let mut mcp = engine.mcp("ragdoll-dogfood")?;
        let mut run = RagdollRun::new(&mut mcp)?;
        run.mcp
            .call("time_control", Json::obj([("action", Json::from("pause"))]))?;
        run.mcp
            .json("play_new", Json::obj([("seed", Json::from(SEED))]))?;

        let mut found: Option<Json> = None;
        while found.is_none() {
            run.drive()?;
            run.step(5)?;
            if text(&run.state()?, "outcome") != Some("running") {
                break;
            }
            let joints_doc = run.mcp.json(
                "physics_joints",
                Json::obj([("ragdolls", Json::Bool(true)), ("limit", Json::Num(1.0))]),
            )?;
            if let Some(first) = joints_doc
                .get("joints")
                .and_then(Json::as_array)
                .and_then(|arr| arr.first())
                .and_then(|j| j.get("ragdoll"))
            {
                found = Some(first.clone());
            }
        }
        let ragdoll = found.ok_or_else(|| {
            tally.check(false, "a ragdoll death occurred during the run");
            "sepulcra_ragdoll: the run ended without a ragdoll death".to_owned()
        })?;
        let st = run.state()?;
        tally.cx.say(format!(
            "ragdoll: {:?} at tick {:?} (wave {:?})",
            text(&ragdoll, "path"),
            st.get("tick").and_then(Json::as_u64),
            st.get("wave").and_then(Json::as_u64)
        ));
        let rid = ragdoll
            .get("id")
            .cloned()
            .ok_or_else(|| format!("ragdoll missing id: {ragdoll}"))?;
        let start = run
            .mcp
            .json("ragdoll_info", Json::obj([("id", rid.clone())]))?;
        tally.cx.say(format!(
            "  {} parts, {} joints, mode {:?}, cosmetic {:?}",
            start
                .get("parts")
                .and_then(Json::as_array)
                .map_or(0, <[Json]>::len),
            start
                .get("joints")
                .and_then(Json::as_array)
                .map_or(0, <[Json]>::len),
            text(&start, "mode"),
            start.get("cosmetic")
        ));
        let trunk = extract_trunk_pos(&start)
            .ok_or_else(|| format!("ragdoll_info missing trunk part position: {start}"))?;
        let (eye, target) = ragdoll_camera(trunk);

        let mut frames = Vec::new();
        let mut info: Option<Json> = None;
        let mut done = 0u64;
        for &at_tick in FILM {
            run.step(at_tick - done)?;
            done = at_tick;
            let p = run.mcp.frame(Json::obj([
                ("width", Json::Num(960.0)),
                ("height", Json::Num(540.0)),
                ("eye", vec3(eye)),
                ("target", vec3(target)),
                ("fov_y_deg", Json::Num(40.0)),
                ("max_subjects", Json::Num(8.0)),
            ]))?;
            let png = at(&p, "image.path").cloned().unwrap_or(Json::Null);
            let pkt = at(&p, "image.packet_path").cloned().unwrap_or(Json::Null);
            let warnings = p
                .get("warnings")
                .cloned()
                .unwrap_or_else(|| Json::arr([]));
            tally.cx.say(format!("  frame +{at_tick} ticks -> {png}"));
            frames.push(Json::obj([
                ("after_ticks", Json::from(at_tick)),
                ("png", png),
                ("packet", pkt),
                ("warnings", warnings),
            ]));
            if at_tick == INFO_AT {
                info = Some(
                    run.mcp
                        .json("ragdoll_info", Json::obj([("id", rid.clone())]))?,
                );
            }
        }
        let info_doc = info.ok_or_else(|| "ragdoll_info was not captured at INFO_AT".to_owned())?;
        let summary = Json::obj([
            ("ragdoll", ragdoll),
            ("tick", st.get("tick").cloned().unwrap_or(Json::Null)),
            ("frames", Json::arr(frames)),
            ("start", start),
            ("info", info_doc.clone()),
        ]);
        let passed = record_motion_checks(&info_doc, &mut tally);
        tally.check(passed, "sepulcra_ragdoll overall motion checks passed");
        run.mcp.close();
        Ok(summary)
    })();

    let (_, log) = engine.stop()?;
    let val_errors = ProcEngine::validation_errors(&log);
    tally.check(
        matches!(val_errors, None | Some(0)),
        format!("clean shutdown ({val_errors:?})"),
    );

    let summary = summary_res?;
    let sum_path = out.join("summary.json");
    std::fs::write(&sum_path, summary.to_pretty())
        .map_err(|e| format!("{}: {e}", sum_path.display()))?;
    tally.finish("sepulcra_ragdoll: PASS".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_trunk_part_and_computes_camera() {
        let start = Json::parse(
            r#"{"parts":[{"bone":"foot","position":[0,0,0]},{"bone":"hips","position":[2.0,0.4,-1.0]}]}"#,
        )
        .unwrap();
        let trunk = extract_trunk_pos(&start).unwrap();
        assert_eq!(trunk, [2.0, 0.4, -1.0]);
        let (eye, target) = ragdoll_camera(trunk);
        assert_eq!(target, [2.0, 0.0, -1.0]);
        assert_eq!(eye, [6.5, 2.9, 3.5]);
    }

    #[test]
    fn parses_play_layout_entry_actions() {
        let p = to_play_args(&Json::parse(r#"{"place":"warding","at":"top:5,5"}"#).unwrap()).unwrap();
        assert_eq!(text(&p, "action"), Some("place"));
        assert_eq!(text(&p, "stone"), Some("warding"));
        let u = to_play_args(&Json::parse(r#"{"upgrade":"top:5,5"}"#).unwrap()).unwrap();
        assert_eq!(text(&u, "action"), Some("upgrade"));
        assert!(to_play_args(&Json::parse(r#"{"other":1}"#).unwrap()).is_err());
    }

    #[test]
    fn filmstrip_ends_at_info_at_tick() {
        assert_eq!(FILM.last().copied(), Some(INFO_AT));
        assert!(FILM.windows(2).all(|w| w[0] < w[1]));
    }
}
