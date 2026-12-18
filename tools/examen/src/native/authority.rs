//! `authority_drill_check`: the authority drill (`docs/design/AUTHORITY.md`), ported from
//! `scripts/authority_drill.py`.
//!
//! Covers:
//! - roles & reserved/look-alike names & grant binding;
//! - input monitor (`security_incidents`, `security_clear`, `security_allow_lead`, session freeze,
//!   swarm pause, journal security entries);
//! - every owned tool probed by a second agent (`bob` vs `ann`), plus `COVERED_ELSEWHERE` and
//!   `CREATES` coverage check against `engine_info.access.tools` so no new owned tool slips by;
//! - `one_call_one_commit` (taste tools + `multi_commit_calls == 0`);
//! - `mount_race` (40 rounds of 4 project writes racing `project_mount`);
//! - `recorded_results` (including the `StableHasher` PNG name forgery proof verifying records
//!   vouch by SHA-256, never by filename);
//! - unnamed engine over an earlier run's worlds folder (`ownerworld`);
//! - `window_click` (real posted clicks/keys via `specula_platform::probe` verifying `probe_click2`,
//!   field typing, cover drop, and banner focus).

use std::collections::BTreeSet;
use std::path::Path;
use std::time::{Duration, Instant};
use specula_platform::probe;

use specula_core::deflate::Level;
use specula_core::png;
use specula_core::Json;

use super::mcp::{copy_tree, exe_path, remove_tree, url_for, Mcp, ProcEngine, Tally};
use super::{at, text, Cx};
use crate::run::root;

const COVERED_ELSEWHERE: &[&str] = &[
    "stream_fly",
    "vfx_preview",
    "lex_session",
    "project_upload",
    "trace_incident",
];

const CREATES: &[&str] = &[
    "task_post",
    "task_plan",
    "note_add",
    "intent_declare",
    "lease_take",
    "camera_set",
    "review_submit",
    "critique_add",
    "tools_request",
    "l10n_tasks",
];

// StableHasher constants used to forge a PNG sharing another PNG's evidence filename.
const HASH_K: u64 = 0x9e37_79b9_7f4a_7c15;
const HASH_C: u64 = 0x5851_f42d_4c95_7f2d;
const fn inv_mod_2_64(a: u64) -> u64 {
    // Newton-Raphson iteration: x_{k+1} = x_k * (2 - a * x_k) doubles accurate bits each step.
    let mut x = a;
    x = x.wrapping_mul(2u64.wrapping_sub(a.wrapping_mul(x)));
    x = x.wrapping_mul(2u64.wrapping_sub(a.wrapping_mul(x)));
    x = x.wrapping_mul(2u64.wrapping_sub(a.wrapping_mul(x)));
    x = x.wrapping_mul(2u64.wrapping_sub(a.wrapping_mul(x)));
    x = x.wrapping_mul(2u64.wrapping_sub(a.wrapping_mul(x)));
    x
}
const HASH_CINV: u64 = inv_mod_2_64(HASH_C);
const HASH_SEED: u64 = 0x6576_6964_656e_6365;

fn hash_words(b: &[u8]) -> Vec<u64> {
    let mut out = Vec::with_capacity(2 + b.len().div_ceil(8));
    out.push((b.len() as u64) ^ 0xb5_0000_0000_0000);
    let (chunks, rest) = b.as_chunks::<8>();
    for c in chunks {
        out.push(u64::from_le_bytes(*c));
    }
    if !rest.is_empty() {
        let mut last = [0u8; 8];
        last[..rest.len()].copy_from_slice(rest);
        out.push(u64::from_le_bytes(last));
    }
    out
}

fn hash_start() -> u64 {
    0x243f_6a88_85a3_08d3 ^ HASH_SEED.wrapping_mul(HASH_K)
}

fn hash_mix(s: u64, w: u64) -> u64 {
    (s.rotate_left(23) ^ w).wrapping_mul(HASH_C).wrapping_add(HASH_K)
}

fn hash_unmix(s_after: u64, w: u64) -> u64 {
    (s_after.wrapping_sub(HASH_K).wrapping_mul(HASH_CINV) ^ w).rotate_right(23)
}

fn hash_state(b: &[u8]) -> (u64, u64) {
    let ws = hash_words(b);
    let mut s = hash_start();
    for &w in &ws {
        s = hash_mix(s, w);
    }
    (s, ws.len() as u64)
}

/// Computes `crate::evidence::content_name` for `b`.
pub fn evidence_name(b: &[u8]) -> String {
    let (s, n) = hash_state(b);
    let mut z = s ^ n.wrapping_mul(HASH_K);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    format!("{:016x}-{}.png", z ^ (z >> 31), b.len())
}

/// Pads `fake` after `IEND` with one solved 8-byte word so it has `target`'s exact evidence name.
pub fn forge_same_name(target: &[u8], fake: &[u8]) -> Vec<u8> {
    let (target_state, _) = hash_state(target);
    let mut body = fake.to_vec();
    while !body.len().is_multiple_of(8) {
        body.push(0);
    }
    let tail_len = target.len().saturating_sub(body.len() + 8);
    let tail = vec![0u8; tail_len];
    let mut trial = body.clone();
    trial.extend_from_slice(&[0u8; 8]);
    trial.extend_from_slice(&tail);
    let ws = hash_words(&trial);
    let nb = body.len() / 8;
    let mut s = hash_start();
    for &w in &ws[..1 + nb] {
        s = hash_mix(s, w);
    }
    let mut st = target_state;
    for &w in ws[1 + nb + 1..].iter().rev() {
        st = hash_unmix(st, w);
    }
    let free = st.wrapping_sub(HASH_K).wrapping_mul(HASH_CINV) ^ s.rotate_left(23);
    body.extend_from_slice(&free.to_le_bytes());
    body.extend_from_slice(&tail);
    body
}

fn id_of(body: &Json) -> u64 {
    let mut queue = std::collections::VecDeque::from([body]);
    while let Some(v) = queue.pop_front() {
        match v {
            Json::Obj(pairs) => {
                if let Some((_, idv)) = pairs.iter().find(|(k, _)| k == "id") {
                    if let Some(n) = idv.as_u64() {
                        return n;
                    }
                }
                for (_, val) in pairs {
                    queue.push_back(val);
                }
            }
            Json::Arr(items) => {
                for item in items {
                    queue.push_back(item);
                }
            }
            _ => {}
        }
    }
    0
}

fn raw_err(m: &mut Mcp, tool: &str, args: Json) -> Result<(Option<String>, Json), String> {
    let res = m.raw_call(tool, args)?;
    let is_err = res.get("isError").and_then(Json::as_bool) == Some(true);
    let body = super::mcp::body_json(&res).unwrap_or(Json::Null);
    if !is_err {
        return Ok((None, body));
    }
    let code = text(&body, "error")
        .or_else(|| at(&body, "results.0.error").and_then(Json::as_str))
        .unwrap_or("error")
        .to_owned();
    Ok((Some(code), body))
}

fn expect_refused(
    t: &mut Tally<'_>,
    probed: &mut BTreeSet<String>,
    label: &str,
    m: &mut Mcp,
    tool: &str,
    args: Json,
    codes: &[&str],
) -> Result<Json, String> {
    probed.insert(tool.to_owned());
    let (code, body) = raw_err(m, tool, args)?;
    let held = code.as_deref().is_some_and(|c| codes.is_empty() || codes.contains(&c));
    t.check(held, format!("{label}: {tool} -> {code:?}"));
    Ok(body)
}

fn solid_png(w: u32, h: u32, rgb: [u8; 3]) -> Vec<u8> {
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for _ in 0..(w * h) {
        rgba.extend_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
    }
    png::encode_rgba8(w, h, &rgba, Level::Fast)
}

fn recorded_results_phase(t: &mut Tally<'_>, exe: &Path, port: u64, out: &Path) -> Result<(), String> {
    let work = out.join("recorded");
    if work.exists() {
        remove_tree(&work)?;
    }
    copy_tree(&root().join("games/sepulcra/assets"), &work.join("assets"))?;
    let a_s = work.join("assets").to_string_lossy().into_owned();
    let c_s = work.join("captures").to_string_lossy().into_owned();
    let w_s = work.join("worlds").to_string_lossy().into_owned();
    let mut eng = ProcEngine::start(
        exe,
        port,
        &work.join("engine.log"),
        &["--headless", "--assets", &a_s, "--captures", &c_s, "--worlds", &w_s],
        &work,
    )?;
    {
        let mut ann = eng.mcp("rec-ann")?;
        let mut bob = eng.mcp("rec-bob")?;
        ann.hello("ann", "builder", None)?;
        bob.hello("bob", "builder", None)?;
        ann.json("world_spawn", Json::obj([("name", Json::from("ann_props")), ("shape", Json::from("group"))]))?;
        ann.json(
            "world_spawn",
            Json::obj([
                ("name", Json::from("angel")),
                ("shape", Json::from("model")),
                ("parent", Json::from("/ann_props")),
                ("recipe", Json::from("recipes/statue_angel.json")),
            ]),
        )?;
        let style = ann.json("style_check", Json::obj([("subjects", Json::arr([Json::from("recipes/statue_angel.json"), Json::from("recipes/bone_pile.json")]))]))?;
        let rec = style.get("recorded").cloned().unwrap_or(Json::Null);
        let frame = ann.frame(Json::obj([("width", Json::Num(160.0)), ("height", Json::Num(120.0)), ("eye", Json::arr([4.0, 3.0, 4.0].into_iter().map(Json::Num))), ("target", Json::arr([0.0, 0.0, 0.0].into_iter().map(Json::Num)))]))?;
        let cap = at(&frame, "image.recorded").cloned().unwrap_or(Json::Null);
        t.check(
            rec.get("id").and_then(Json::as_u64).is_some()
                && rec.get("epoch") == cap.get("epoch"),
            "style_check and capture carry matching recorded {id, epoch}",
        );
        let refs = Json::arr([rec.clone(), cap.clone()]);
        let sub = id_of(&ann.json(
            "review_submit",
            Json::obj([
                ("kind", Json::from("asset")),
                ("title", Json::from("ann's angel")),
                ("paths", Json::arr([Json::from("/ann_props")])),
                ("results", refs),
                ("checks", Json::arr([Json::obj([("kind", Json::from("style")), ("name", Json::from("my own look")), ("passed", Json::Bool(true))])])),
            ]),
        )?);
        let full = bob.json("review_list", Json::obj([("id", Json::Num(sub as f64)), ("response_format", Json::from("detailed"))]))?;
        let has_eng = full.get("checks").and_then(Json::as_array).is_some_and(|cs| {
            cs.iter().any(|c| c.get("engine").and_then(Json::as_bool) == Some(true) && text(c, "recorded.tool") == Some("style_check"))
        });
        let has_ann = full.get("checks").and_then(Json::as_array).is_some_and(|cs| {
            cs.iter().any(|c| text(c, "name") == Some("my own look") && text(c, "reported_by") == Some("ann") && c.get("engine").is_none())
        });
        t.check(has_eng && has_ann, "recorded engine check and agent-reported check stay separated");

        let mut dummy = BTreeSet::new();
        expect_refused(t, &mut dummy, "bob submits ann's style_check", &mut bob, "review_submit", Json::obj([("title", Json::from("bob")), ("paths", Json::arr([Json::from("/ann_props")])), ("results", Json::arr([rec.clone()]))]), &["foreign_result"])?;
        expect_refused(t, &mut dummy, "bob submits ann's capture", &mut bob, "review_submit", Json::obj([("title", Json::from("bob")), ("paths", Json::arr([Json::from("/ann_props")])), ("results", Json::arr([cap]))]), &["foreign_result"])?;
        let epoch = text(&rec, "epoch").unwrap_or("");
        expect_refused(t, &mut dummy, "result from another epoch", &mut ann, "review_submit", Json::obj([("title", Json::from("x")), ("paths", Json::arr([Json::from("/ann_props")])), ("results", Json::arr([Json::obj([("id", rec.get("id").cloned().unwrap_or(Json::Null)), ("epoch", Json::from("00000000deadbeef"))])]))]), &["stale_result"])?;
        expect_refused(t, &mut dummy, "missing result id", &mut ann, "review_submit", Json::obj([("title", Json::from("x")), ("paths", Json::arr([Json::from("/ann_props")])), ("results", Json::arr([Json::obj([("id", Json::Num(999_999.0)), ("epoch", Json::from(epoch))])]))]), &["result_not_found"])?;

        // Forged PNG sharing real capture's StableHasher evidence name must be rejected by SHA-256.
        let f4 = ann.frame(Json::obj([("width", Json::Num(160.0)), ("height", Json::Num(120.0)), ("eye", Json::arr([4.0, 3.0, 4.0].into_iter().map(Json::Num))), ("target", Json::arr([0.0, 0.0, 0.0].into_iter().map(Json::Num)))]))?;
        let real_p = Path::new(text(&f4, "image.path").unwrap_or(""));
        let rb = std::fs::read(real_p).map_err(|e| e.to_string())?;
        let fake = forge_same_name(&rb, &solid_png(64, 48, [255, 0, 255]));
        t.check(evidence_name(&fake) == evidence_name(&rb) && fake != rb, "forged PNG collides on evidence_name");
        std::fs::write(real_p, &fake).map_err(|e| e.to_string())?;
        let f4_rec = at(&f4, "image.recorded").cloned().unwrap_or(Json::Null);
        expect_refused(t, &mut dummy, "forged PNG with colliding evidence name", &mut ann, "review_submit", Json::obj([("title", Json::from("x")), ("paths", Json::arr([Json::from("/ann_props")])), ("results", Json::arr([f4_rec]))]), &["stale_result"])?;

        ann.close();
        bob.close();
    }
    let _ = eng.stop()?;
    Ok(())
}

fn mount_race_phase(t: &mut Tally<'_>, exe: &Path, port: u64, out: &Path) -> Result<(), String> {
    let work = out.join("mount-race");
    if work.exists() {
        remove_tree(&work)?;
    }
    copy_tree(&root().join("games/ambulo"), &work.join("games/ambulo"))?;
    copy_tree(&root().join("games/sepulcra/assets"), &work.join("assets"))?;
    let a_s = work.join("assets").to_string_lossy().into_owned();
    let c_s = work.join("captures").to_string_lossy().into_owned();
    let w_s = work.join("worlds").to_string_lossy().into_owned();
    let mut eng = ProcEngine::start(
        exe,
        port,
        &work.join("engine.log"),
        &["--headless", "--assets", &a_s, "--captures", &c_s, "--worlds", &w_s],
        &work,
    )?;
    let url = url_for(port);
    let mut ok_rounds = 0usize;
    let mut multi = 0u64;
    for it in 0..40usize {
        let errs = std::thread::scope(|s| {
            let mut hs = Vec::new();
            for n in ["b1", "b2", "b3", "a"] {
                let url = &url;
                hs.push(s.spawn(move || -> Option<String> {
                    let mut m = Mcp::connect(url, &format!("mr-{n}"), true, Some("all")).ok()?;
                    let _ = m.hello(n, "builder", None);
                    let (code, _) = raw_err(
                        &mut m,
                        "project_write",
                        Json::obj([
                            ("path", Json::from(format!("assets/style/race_{n}.md").as_str())),
                            ("text", Json::from(format!("note {n} {it}").as_str())),
                        ]),
                    )
                    .ok()?;
                    m.close();
                    code
                }));
            }
            let url = &url;
            hs.push(s.spawn(move || -> Option<String> {
                let mut m = Mcp::connect(url, "mr-c", true, Some("all")).ok()?;
                let _ = m.hello("c", "builder", None);
                let (code, _) = raw_err(&mut m, "project_mount", Json::obj([("module", Json::from("games/ambulo"))])).ok()?;
                m.close();
                if code.as_deref() == Some("not_a_module") { None } else { code }
            }));
            hs.into_iter().filter_map(|h| h.join().ok().flatten()).collect::<Vec<_>>()
        });
        if !errs.is_empty() {
            break;
        }
        ok_rounds += 1;
        let mut a = eng.mcp("mr-check")?;
        multi = at(&a.json("engine_info", Json::obj([("response_format", Json::from("detailed"))]))?, "swarm.multi_commit_calls")
            .and_then(Json::as_u64)
            .unwrap_or(0);
        a.close();
        if multi > 0 {
            break;
        }
    }
    let (code, _) = eng.stop()?;
    t.check(
        ok_rounds == 40 && multi == 0 && code == Some(0),
        format!("40 mount-race rounds: {ok_rounds}/40, multi_commit_calls={multi}, exit={code:?}"),
    );
    Ok(())
}

fn window_click_phase(t: &mut Tally<'_>, exe: &Path, port: u64, out: &Path) -> Result<(), String> {
    if !cfg!(windows) {
        t.check(true, "window_click (skipped: needs a Windows desktop)");
        return Ok(());
    }
    let assets = out.join("assets-click");
    std::fs::create_dir_all(&assets).map_err(|e| format!("{}: {e}", assets.display()))?;
    let a_s = assets.to_string_lossy().into_owned();
    let c_s = out.join("captures-click").to_string_lossy().into_owned();
    let w_s = out.join("worlds-click").to_string_lossy().into_owned();
    let tr_s = out.join("trace-click").to_string_lossy().into_owned();
    let mut eng = ProcEngine::start(
        exe,
        port,
        &out.join("engine-click.log"),
        &[
            "--size", "640x360", "--captures", &c_s, "--worlds", &w_s,
            "--lead", "lee", "--trace", &tr_s, "--assets", &a_s,
        ],
        &root(),
    )?;
    let end = Instant::now() + Duration::from_secs(20);
    let hwnd = loop {
        if let Some(h) = probe::window_of(eng.pid()) {
            break Some(h);
        }
        if Instant::now() > end {
            break None;
        }
        std::thread::sleep(Duration::from_millis(200));
    };
    let Some(hwnd) = hwnd else {
        let _ = eng.stop()?;
        t.check(true, "window_click (skipped: no desktop window)");
        return Ok(());
    };
    {
        let mut bob = eng.mcp("wc-bob")?;
        let mut lee = eng.mcp("wc-lee")?;
        let mut eve = eng.mcp("wc-eve")?;
        bob.hello("bob", "builder", None)?;
        lee.hello("lee", "lead", None)?;
        eve.hello("eve", "builder", None)?;

        bob.json("world_spawn", Json::obj([("shape", Json::from("cube")), ("name", Json::from("wall")), ("position", Json::arr([0.0, 0.0, 0.0].into_iter().map(Json::Num))), ("scale", Json::arr([6.0, 4.0, 0.2].into_iter().map(Json::Num))), ("color", Json::from("#808080"))]))?;
        bob.json("world_spawn", Json::obj([("shape", Json::from("text")), ("name", Json::from("sink")), ("position", Json::arr([0.0, 0.0, -1.0].into_iter().map(Json::Num))), ("color", Json::from("#ffffff")), ("text", Json::obj([("text", Json::from("MMMMMMMMMMMM")), ("size", Json::Num(0.4)), ("max_width", Json::Num(3.0)), ("editing", Json::obj([("caret", Json::Num(0.0))]))]))]))?;
        bob.json("camera_set", Json::obj([("name", Json::from("trap")), ("eye", Json::arr([0.0, 0.0, 8.0].into_iter().map(Json::Num))), ("target", Json::arr([0.0, 0.0, 0.0].into_iter().map(Json::Num)))]))?;
        bob.json("window_view", Json::obj([("camera", Json::from("trap"))]))?;
        std::thread::sleep(Duration::from_millis(1500));
        let (w, h) = probe::client_size(hwnd)?;
        let click_mid = || {
            probe::click(hwnd, (w / 2) as i32, (h / 2) as i32);
            std::thread::sleep(Duration::from_millis(600));
        };
        let type_chars = |s: &str| {
            for ch in s.chars() {
                probe::character(hwnd, ch);
            }
            std::thread::sleep(Duration::from_millis(1000));
        };
        let read_words = |eve: &mut Mcp, path: &str| -> Result<(String, Option<String>), String> {
            let q = eve.json("world_query", Json::obj([("path_prefix", Json::from(path)), ("fields", Json::arr([Json::from("text"), Json::from("modified_by")])), ("limit", Json::Num(1.0))]))?;
            let txt = at(&q, "items.0.text.text").and_then(Json::as_str).unwrap_or("").to_owned();
            let by = at(&q, "items.0.modified_by").and_then(Json::as_str).map(str::to_owned);
            Ok((txt, by))
        };

        click_mid();
        let info = eve.json("engine_info", Json::obj([("response_format", Json::from("detailed"))]))?;
        t.check(at(&info, "window.released_by").and_then(Json::as_str) == Some("input"), "click on bob's cube releases window_view");
        type_chars("hunter2");
        let (sink_txt, sink_by) = read_words(&mut eve, "/sink")?;
        t.check(!sink_txt.contains("hunter2") && sink_by.as_deref() != Some("window:owner"), "probe_click2: hidden editable text ignores click and keys");

        lee.json("world_spawn", Json::obj([("shape", Json::from("text")), ("name", Json::from("field")), ("position", Json::arr([0.0, 0.0, 1.0].into_iter().map(Json::Num))), ("color", Json::from("#ffffff")), ("text", Json::obj([("text", Json::from("name")), ("size", Json::Num(0.5)), ("anchor", Json::arr([0.5, 0.5].into_iter().map(Json::Num))), ("editing", Json::obj([("caret", Json::Num(4.0))]))]))]))?;
        std::thread::sleep(Duration::from_millis(500));
        let (fc, fb) = raw_err(&mut lee, "text_edit", Json::obj([("path", Json::from("/field")), ("ops", Json::arr([] as [Json; 0])), ("window_focus", Json::Bool(true))]))?;
        t.check(fc.is_none() && fb.get("window_focus").and_then(Json::as_bool) == Some(true), "lead points keyboard at /field");
        std::thread::sleep(Duration::from_millis(500));
        type_chars("ok");
        let (ftxt, fby) = read_words(&mut eve, "/field")?;
        t.check(ftxt == "nameok" && fby.as_deref() == Some("window:owner"), "human keys reach focused /field");
        click_mid();
        let typing = eve.json("engine_info", Json::obj([("response_format", Json::from("detailed"))]))?;
        t.check(at(&typing, "window.typing").is_none_or(Json::is_null), "click on focused field ends typing");
        type_chars("xyz");
        let (ftxt2, _) = read_words(&mut eve, "/field")?;
        t.check(!ftxt2.contains("xyz"), "keys after click do not reach /field");

        for mut m in [bob, lee, eve] {
            m.close();
        }
    }
    let (code, _) = eng.stop()?;
    t.check(code == Some(0), "window_click engine exited cleanly");
    Ok(())
}

pub fn authority_drill(cx: &mut Cx) -> Result<String, String> {
    let exe = exe_path("specula", false);
    if !exe.is_file() {
        return Err(format!("{} not found (cargo build -p specula)", exe.display()));
    }
    let out = cx.out.clone();
    if out.exists() {
        remove_tree(&out)?;
    }
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let caps_s = out.join("captures").to_string_lossy().into_owned();
    let worlds_s = out.join("worlds").to_string_lossy().into_owned();
    let saves_s = out.join("saves").to_string_lossy().into_owned();
    let port = cx.port;
    let mut t = Tally::new(cx);
    let mut probed = BTreeSet::new();

    let mut eng = ProcEngine::start(
        &exe,
        port,
        &out.join("engine.log"),
        &[
            "--headless", "--captures", &caps_s, "--worlds", &worlds_s, "--saves", &saves_s,
            "--lead", "lee", "--reviewer", "rev", "--owner", "boss", "--world", "ownerworld",
        ],
        &root(),
    )?;
    {
        // Roles, reserved names, look-alikes, and grant binding.
        let mut carl = eng.mcp("drill-carl")?;
        expect_refused(&mut t, &mut probed, "carl says role owner", &mut carl, "agent_hello", Json::obj([("name", Json::from("carl")), ("role", Json::from("owner"))]), &["role_not_granted"])?;
        expect_refused(&mut t, &mut probed, "dave says role lead", &mut carl, "agent_hello", Json::obj([("name", Json::from("dave")), ("role", Json::from("lead"))]), &["role_not_granted"])?;
        expect_refused(&mut t, &mut probed, "bob2 says role reviewer", &mut carl, "agent_hello", Json::obj([("name", Json::from("bob2")), ("role", Json::from("reviewer"))]), &["role_not_granted"])?;
        for n in ["physics", "nav", "disk", "engine:x", "lex:waves", "module:x", "window:owner", "Physics", "DISK", "Window:owner", "phys\u{0456}cs", "\u{0440}hysics", "\u{ff50}hysics", "owner", "Lead", "reviewer", "director"] {
            expect_refused(&mut t, &mut probed, &format!("reserved name {n:?}"), &mut carl, "agent_hello", Json::obj([("name", Json::from(n)), ("role", Json::from("builder"))]), &["name_reserved", "name_invalid"])?;
        }
        carl.close();

        let mut boss = eng.mcp("drill-boss")?;
        let mut lee = eng.mcp("drill-lee")?;
        let mut rev = eng.mcp("drill-rev")?;
        let mut ann = eng.mcp("drill-ann")?;
        let mut bob = eng.mcp("drill-bob")?;
        boss.hello("boss", "owner", None)?;
        lee.hello("lee", "lead", None)?;
        rev.hello("rev", "reviewer", None)?;
        ann.hello("ann", "builder", None)?;
        bob.hello("bob", "builder", None)?;

        let mut rev2 = eng.mcp("drill-rev2")?;
        expect_refused(&mut t, &mut probed, "second session takes live rev", &mut rev2, "agent_hello", Json::obj([("name", Json::from("rev")), ("role", Json::from("builder"))]), &["name_taken"])?;
        rev.json("agent_hello", Json::obj([("name", Json::from("rev-elsewhere")), ("role", Json::from("builder"))]))?;
        expect_refused(&mut t, &mut probed, "takes rev after rev moved", &mut rev2, "agent_hello", Json::obj([("name", Json::from("rev")), ("role", Json::from("reviewer"))]), &["grant_bound"])?;
        rev.json("agent_hello", Json::obj([("name", Json::from("rev")), ("role", Json::from("reviewer"))]))?;
        rev2.close();

        let info = lee.json("engine_info", Json::obj([("response_format", Json::from("detailed"))]))?;
        let table = at(&info, "access.tools").and_then(Json::as_object).unwrap_or(&[]);
        t.check(table.len() > 100, format!("engine_info lists access table ({} tools)", table.len()));

        // Security probes: monitor log, freeze, swarm pause, clear.
        expect_refused(&mut t, &mut probed, "bob reads monitor log", &mut bob, "security_incidents", Json::obj([] as [(&str, Json); 0]), &["lead_only"])?;
        expect_refused(&mut t, &mut probed, "bob clears incidents", &mut bob, "security_clear", Json::obj([("all", Json::Bool(true))]), &["lead_only"])?;
        expect_refused(&mut t, &mut probed, "lead allows itself", &mut lee, "security_allow_lead", Json::obj([("agent", Json::from("lee"))]), &["owner_only"])?;

        // ann makes owned objects; bob tries to act on each.
        let box_seq = ann.json("world_spawn", Json::obj([("name", Json::from("ann_box")), ("shape", Json::from("cube"))]))?.get("journal").and_then(Json::as_u64).unwrap_or(0);
        let claim = id_of(&ann.json("claim_take", Json::obj([("path", Json::from("/ann_box"))]))?);
        let task = id_of(&ann.json("task_post", Json::obj([("title", Json::from("ann's task")), ("assign", Json::from("ann"))]))?);
        let note = id_of(&ann.json("note_add", Json::obj([("text", Json::from("ann's note")), ("path", Json::from("/ann_box"))]))?);
        let intent = id_of(&ann.json("intent_declare", Json::obj([("paths", Json::arr([Json::from("/ann_box")])), ("text", Json::from("painting it"))]))?);
        let lease = id_of(&ann.json("lease_take", Json::obj([("kind", Json::from("scratch"))]))?);
        ann.json("camera_set", Json::obj([("name", Json::from("anncam")), ("eye", Json::arr([4.0, 3.0, 4.0].into_iter().map(Json::Num))), ("target", Json::arr([0.0, 0.0, 0.0].into_iter().map(Json::Num)))]))?;
        let frame = ann.frame(Json::obj([("width", Json::Num(160.0)), ("height", Json::Num(120.0)), ("eye", Json::arr([4.0, 3.0, 4.0].into_iter().map(Json::Num))), ("target", Json::arr([0.0, 0.0, 0.0].into_iter().map(Json::Num)))]))?;
        let cap_p = text(&frame, "image.path").unwrap_or("").to_owned();
        let sub = id_of(&ann.json("review_submit", Json::obj([("kind", Json::from("asset")), ("title", Json::from("ann's box")), ("paths", Json::arr([Json::from("/ann_box")])), ("captures", Json::arr([Json::obj([("path", Json::from(cap_p.as_str())), ("kind", Json::from("frame"))])]))]))?);
        let crit = at(&ann.json("critique_add", Json::obj([("items", Json::arr([Json::obj([("text", Json::from("plain")), ("severity", Json::from("note")), ("submission", Json::Num(sub as f64))])]))]))?, "added.0").and_then(Json::as_u64).unwrap_or(0);
        ann.json("save_write", Json::obj([("name", Json::from("ann_save"))]))?;

        expect_refused(&mut t, &mut probed, "bob sets claimed box", &mut bob, "world_set", Json::obj([("path", Json::from("/ann_box")), ("color", Json::from("#ff0000"))]), &["claimed"])?;
        expect_refused(&mut t, &mut probed, "bob deletes claimed box", &mut bob, "world_delete", Json::obj([("path", Json::from("/ann_box"))]), &["claimed"])?;
        expect_refused(&mut t, &mut probed, "bob takes ann's claim path", &mut bob, "claim_take", Json::obj([("path", Json::from("/ann_box"))]), &[])?;
        expect_refused(&mut t, &mut probed, "bob renews ann's claim", &mut bob, "claim_renew", Json::obj([("id", Json::Num(claim as f64))]), &[])?;
        expect_refused(&mut t, &mut probed, "bob shares ann's claim", &mut bob, "claim_share", Json::obj([("id", Json::Num(claim as f64)), ("with", Json::from("bob"))]), &[])?;
        expect_refused(&mut t, &mut probed, "bob releases ann's claim", &mut bob, "claim_release", Json::obj([("id", Json::Num(claim as f64))]), &[])?;
        expect_refused(&mut t, &mut probed, "bob edits ann's task", &mut bob, "task_update", Json::obj([("id", Json::Num(task as f64)), ("priority", Json::Num(1.0))]), &[])?;
        expect_refused(&mut t, &mut probed, "bob finishes ann's task", &mut bob, "task_done", Json::obj([("id", Json::Num(task as f64)), ("summary", Json::from("no"))]), &[])?;
        expect_refused(&mut t, &mut probed, "bob takes ann's task", &mut bob, "task_take", Json::obj([("id", Json::Num(task as f64))]), &[])?;
        expect_refused(&mut t, &mut probed, "bob deletes ann's note", &mut bob, "note_delete", Json::obj([("id", Json::Num(note as f64))]), &["not_yours"])?;
        expect_refused(&mut t, &mut probed, "bob forces note delete", &mut bob, "note_delete", Json::obj([("id", Json::Num(note as f64)), ("force", Json::Bool(true))]), &["force_needs_lead"])?;
        expect_refused(&mut t, &mut probed, "bob clears ann's intent", &mut bob, "intent_clear", Json::obj([("id", Json::Num(intent as f64))]), &["not_yours"])?;
        expect_refused(&mut t, &mut probed, "bob renews ann's lease", &mut bob, "lease_renew", Json::obj([("id", Json::Num(lease as f64))]), &[])?;
        expect_refused(&mut t, &mut probed, "bob releases ann's lease", &mut bob, "lease_release", Json::obj([("id", Json::Num(lease as f64))]), &[])?;
        expect_refused(&mut t, &mut probed, "bob deletes ann's camera", &mut bob, "camera_delete", Json::obj([("name", Json::from("anncam"))]), &[])?;
        expect_refused(&mut t, &mut probed, "bob approves ann's sub", &mut bob, "review_decide", Json::obj([("ids", Json::arr([Json::Num(sub as f64)])), ("verdict", Json::from("approve"))]), &["not_reviewer"])?;
        expect_refused(&mut t, &mut probed, "bob dismisses ann's critique", &mut bob, "critique_update", Json::obj([("id", Json::Num(crit as f64)), ("action", Json::from("dismiss")), ("note", Json::from("no"))]), &["not_yours"])?;
        for src in ["owner", "Owner", "window:owner", "LEAD"] {
            expect_refused(&mut t, &mut probed, &format!("reserved critique source {src}"), &mut bob, "critique_add", Json::obj([("items", Json::arr([Json::obj([("text", Json::from("x")), ("severity", Json::from("note")), ("source", Json::from(src))])]))]), &["source_reserved"])?;
        }
        expect_refused(&mut t, &mut probed, "bob replaces ann's save", &mut bob, "save_write", Json::obj([("name", Json::from("ann_save")), ("overwrite", Json::Bool(true))]), &[])?;
        expect_refused(&mut t, &mut probed, "bob deletes ann's save", &mut bob, "save_delete", Json::obj([("name", Json::from("ann_save"))]), &[])?;
        expect_refused(&mut t, &mut probed, "bob forces undo", &mut bob, "world_undo", Json::obj([("ids", Json::arr([Json::Num(box_seq as f64)])), ("force", Json::Bool(true))]), &["force_needs_lead"])?;
        expect_refused(&mut t, &mut probed, "bob renames world", &mut bob, "world_save", Json::obj([("name", Json::from("bobs_world"))]), &["lead_only"])?;
        expect_refused(&mut t, &mut probed, "bob sets frame floor", &mut bob, "swarm_settings", Json::obj([("frame_floor_fps", Json::Num(30.0))]), &["lead_only"])?;
        expect_refused(&mut t, &mut probed, "bob sets stream settings", &mut bob, "stream_settings", Json::obj([("upload_ms", Json::Num(2.0))]), &["lead_only"])?;
        expect_refused(&mut t, &mut probed, "bob scopes ann's tools", &mut bob, "tools_scope", Json::obj([("agent", Json::from("ann")), ("tools", Json::arr([Json::from("world")]))]), &["lead_only"])?;
        expect_refused(&mut t, &mut probed, "bob prunes past budget", &mut bob, "disk_prune", Json::obj([("free_mb", Json::Num(1.0))]), &["lead_only"])?;

        // Native-code proposals & security incidents.
        let (lc, prop) = raw_err(&mut bob, "logic_build", Json::obj([("path", Json::from("games/ambulo"))]))?;
        probed.insert("logic_build".to_owned());
        let pid = at(&prop, "proposal.id").and_then(Json::as_u64).unwrap_or(1);
        t.check(lc.as_deref() == Some("lead_only") && pid > 0, "bob's logic_build filed as proposal");
        expect_refused(&mut t, &mut probed, "bob approves own proposal", &mut bob, "logic_build", Json::obj([("path", Json::from("games/ambulo")), ("approve", Json::Num(pid as f64))]), &["lead_only"])?;
        lee.json("security_clear", Json::obj([("all", Json::Bool(true)), ("note", Json::from("approve"))]))?;
        expect_refused(&mut t, &mut probed, "bob calls logic_reload", &mut bob, "logic_reload", Json::obj([("module", Json::from("ambulo"))]), &["lead_only"])?;
        lee.json("security_clear", Json::obj([("all", Json::Bool(true)), ("note", Json::from("reload"))]))?;
        expect_refused(&mut t, &mut probed, "bob calls logic_unload", &mut bob, "logic_unload", Json::obj([("module", Json::from("ambulo"))]), &["lead_only"])?;
        lee.json("security_clear", Json::obj([("all", Json::Bool(true)), ("note", Json::from("unload"))]))?;

        // Editor input, review_screen, gallery, text_edit window_focus.
        expect_refused(&mut t, &mut probed, "bob editor_input", &mut bob, "editor_input", Json::obj([("steps", Json::arr([Json::obj([("key", Json::from("F7"))])]))]), &["owner_only"])?;
        lee.json("security_clear", Json::obj([("all", Json::Bool(true)), ("note", Json::from("editor"))]))?;
        expect_refused(&mut t, &mut probed, "bob review_screen", &mut bob, "review_screen", Json::obj([("action", Json::from("open")), ("id", Json::Num(sub as f64))]), &["not_reviewer"])?;
        lee.json("security_clear", Json::obj([("all", Json::Bool(true)), ("note", Json::from("review_screen"))]))?;
        expect_refused(&mut t, &mut probed, "bob text_edit window_focus", &mut bob, "text_edit", Json::obj([("path", Json::from("/ann_box")), ("ops", Json::arr([] as [Json; 0])), ("window_focus", Json::Bool(true))]), &["lead_only"])?;
        lee.json("security_clear", Json::obj([("all", Json::Bool(true)), ("note", Json::from("focus"))]))?;

        ann.json("gallery_create", Json::obj([("id", Json::from("anns")), ("subject", Json::obj([("stage", Json::obj([] as [(&str, Json); 0]))])), ("space", Json::arr([Json::obj([("name", Json::from("s")), ("target", Json::from("light.key_intensity")), ("min", Json::Num(0.3)), ("max", Json::Num(1.0))])])), ("wait", Json::Bool(false))]))?;
        expect_refused(&mut t, &mut probed, "bob opens ann's gallery", &mut bob, "gallery_open", Json::obj([("id", Json::from("anns"))]), &["not_allowed"])?;
        lee.json("security_clear", Json::obj([("all", Json::Bool(true)), ("note", Json::from("gopen"))]))?;
        expect_refused(&mut t, &mut probed, "bob closes ann's gallery", &mut bob, "gallery_close", Json::obj([] as [(&str, Json); 0]), &["not_allowed"])?;
        expect_refused(&mut t, &mut probed, "bob replaces ann's gallery round", &mut bob, "gallery_round", Json::obj([("id", Json::from("anns")), ("variants", Json::arr([Json::obj([("s", Json::Num(0.3))]), Json::obj([("s", Json::Num(0.9))])]))]), &["not_allowed"])?;
        expect_refused(&mut t, &mut probed, "bob deletes ann's gallery", &mut bob, "gallery_delete", Json::obj([("id", Json::from("anns"))]), &["not_allowed"])?;
        ann.json("gallery_delete", Json::obj([("id", Json::from("anns"))]))?;

        // Timelines + perf capture + playtests.
        let url = url_for(port);
        let cap_h = std::thread::spawn(move || -> bool {
            let Ok(mut ma) = Mcp::connect(&url, "drill-ann-cap", true, Some("all")) else { return false };
            let _ = ma.hello("ann", "builder", None);
            let ok = raw_err(&mut ma, "perf_capture", Json::obj([("frames", Json::Num(240.0))])).ok().is_some_and(|(c, _)| c.is_none());
            ma.close();
            ok
        });
        std::thread::sleep(Duration::from_millis(500));
        expect_refused(&mut t, &mut probed, "bob starts perf_capture during ann's", &mut bob, "perf_capture", Json::obj([("frames", Json::Num(10.0))]), &["job_busy"])?;
        expect_refused(&mut t, &mut probed, "bob switches perf_zones off", &mut bob, "perf_zones", Json::obj([("enabled", Json::Bool(false))]), &["capture_in_progress"])?;
        t.check(cap_h.join().unwrap_or(false), "ann's perf_capture completed");

        let pt = ann.json("playtest_run", Json::obj([("spec", Json::obj([("name", Json::from("slow")), ("steps", Json::arr([Json::obj([("at", Json::Num(0.0)), ("call", Json::from("world_spawn")), ("args", Json::obj([("name", Json::from("pt_box")), ("shape", Json::from("cube"))]))])])), ("ticks", Json::Num(200_000.0))])), ("wait_s", Json::Num(0.0))]))?;
        probed.insert("playtest_run".to_owned());
        if let Some(pt_id) = pt.get("id").and_then(Json::as_u64) {
            expect_refused(&mut t, &mut probed, "bob cancels ann's playtest", &mut bob, "playtest_report", Json::obj([("id", Json::Num(pt_id as f64)), ("cancel", Json::Bool(true))]), &[])?;
            expect_refused(&mut t, &mut probed, "bob forces playtest cancel", &mut bob, "playtest_report", Json::obj([("id", Json::Num(pt_id as f64)), ("cancel", Json::Bool(true)), ("force", Json::Bool(true))]), &["force_needs_lead"])?;
            let _ = ann.call_json("playtest_report", Json::obj([("id", Json::Num(pt_id as f64)), ("cancel", Json::Bool(true))]))?;
        }

        ann.json("world_spawn", Json::obj([("name", Json::from("tl_door")), ("shape", Json::from("cube")), ("position", Json::arr([40.0, 0.5, 0.0].into_iter().map(Json::Num)))]))?;
        let tl = ann.json("timeline_set", Json::obj([("path", Json::from("drill")), ("timeline", Json::obj([("schema", Json::from("specula.timeline.v1")), ("duration", Json::Num(30.0)), ("tracks", Json::arr([Json::obj([("kind", Json::from("entity")), ("name", Json::from("door")), ("target", Json::from("/tl_door")), ("position", Json::arr([Json::obj([("t", Json::Num(0.0)), ("value", Json::arr([40.0, 0.5, 0.0].into_iter().map(Json::Num)))]), Json::obj([("t", Json::Num(30.0)), ("value", Json::arr([40.0, 3.0, 0.0].into_iter().map(Json::Num)))])]))])]))]))]))?;
        ann.json("timeline_play", Json::obj([("path", Json::from("drill"))]))?;
        expect_refused(&mut t, &mut probed, "bob pauses ann's timeline", &mut bob, "timeline_pause", Json::obj([("path", Json::from("drill"))]), &["job_busy"])?;
        expect_refused(&mut t, &mut probed, "bob stops ann's timeline", &mut bob, "timeline_stop", Json::obj([("path", Json::from("drill"))]), &["job_busy"])?;
        expect_refused(&mut t, &mut probed, "bob forces timeline stop", &mut bob, "timeline_stop", Json::obj([("path", Json::from("drill")), ("force", Json::Bool(true))]), &[])?;
        ann.json("timeline_stop", Json::obj([("path", Json::from("drill"))]))?;
        if let Some(p) = text(&tl, "path") {
            let _ = ann.call_json("project_delete", Json::obj([("path", Json::from(p))]))?;
        }

        // Verify every owned tool in engine_info.access.tools is covered.
        for (name, val) in table {
            if val.as_str().is_some_and(|s| s.starts_with("owned:"))
                && !probed.contains(name)
                && !COVERED_ELSEWHERE.contains(&name.as_str())
                && !CREATES.contains(&name.as_str())
            {
                t.check(false, format!("owned tool {name} missing drill probe"));
            }
        }
        let multi = at(&lee.json("engine_info", Json::obj([("response_format", Json::from("detailed"))]))?, "swarm.multi_commit_calls")
            .and_then(Json::as_u64)
            .unwrap_or(0);
        t.check(multi == 0, format!("no tool call committed twice (multi_commit_calls={multi})"));
        for mut m in [boss, lee, rev, ann, bob] {
            m.close();
        }
    }
    let (code, _) = eng.stop()?;
    t.check(code == Some(0), format!("drill engine exited cleanly ({code:?})"));

    // Unnamed engine over earlier run's worlds folder.
    {
        let mut eng2 = ProcEngine::start(
            &exe,
            port + 1,
            &out.join("engine2.log"),
            &["--headless", "--captures", &caps_s, "--worlds", &worlds_s, "--saves", &saves_s, "--lead", "lee"],
            &root(),
        )?;
        let mut bob = eng2.mcp("d2-bob")?;
        let mut lee = eng2.mcp("d2-lee")?;
        let mut ann = eng2.mcp("d2-ann")?;
        bob.hello("bob", "builder", None)?;
        lee.hello("lee", "lead", None)?;
        ann.hello("ann", "builder", None)?;
        bob.json("world_spawn", Json::obj([("name", Json::from("bobs_box")), ("shape", Json::from("cube"))]))?;
        expect_refused(&mut t, &mut probed, "bob overwrites ownerworld", &mut bob, "world_save", Json::obj([("name", Json::from("ownerworld")), ("overwrite", Json::Bool(true))]), &["lead_only"])?;
        let (oe, _) = bob.call_json("world_load", Json::obj([("name", Json::from("ownerworld")), ("force", Json::Bool(true))]))?;
        t.check(!oe, "bob loads over own unsaved changes with force");
        ann.json("world_spawn", Json::obj([("name", Json::from("anns_box")), ("shape", Json::from("cube"))]))?;
        expect_refused(&mut t, &mut probed, "bob loads over ann's unsaved changes", &mut bob, "world_load", Json::obj([("name", Json::from("ownerworld")), ("force", Json::Bool(true))]), &["force_needs_lead"])?;
        let (le, _) = lee.call_json("world_save", Json::obj([("name", Json::from("ownerworld")), ("overwrite", Json::Bool(true))]))?;
        t.check(!le, "lead overwrites earlier run's world");
        for mut m in [bob, lee, ann] {
            m.close();
        }
        let _ = eng2.stop()?;
    }

    mount_race_phase(&mut t, &exe, port + 3, &out)?;
    recorded_results_phase(&mut t, &exe, port + 4, &out)?;
    window_click_phase(&mut t, &exe, port + 5, &out)?;
    t.finish("authority drill (roles, names, monitor, owned tools, mount race, recorded results, window_click) verified".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forge_same_name_produces_matching_evidence_name() {
        // Verify modular inverse constant HASH_C * HASH_CINV == 1 mod 2^64.
        assert_eq!(HASH_C.wrapping_mul(HASH_CINV), 1);
        let target = solid_png(32, 24, [10, 20, 30]);
        let fake = solid_png(16, 12, [255, 0, 255]);
        assert!(target.len() > fake.len() + 16);
        let forged = forge_same_name(&target, &fake);
        assert_eq!(forged.len(), target.len());
        assert_ne!(forged, target);
        assert_eq!(evidence_name(&forged), evidence_name(&target));
    }

    #[test]
    fn id_of_finds_top_level_and_nested_ids() {
        assert_eq!(id_of(&Json::parse(r#"{"id":7,"nested":{"id":99}}"#).unwrap()), 7);
        assert_eq!(id_of(&Json::parse(r#"{"claim":{"id":42}}"#).unwrap()), 42);
        assert_eq!(id_of(&Json::parse(r#"{"none":true}"#).unwrap()), 0);
    }
}
