#![cfg(feature = "agent")]
#![forbid(unsafe_code)]

//! Wave 5 Chaos & Adversarial Stress Suite for Sight v7 (`S7-1..S7-6`, 5 categories):
//! 1. Concurrent Sight v7 GPU (`zebra_curvature`, `lighting_sweep`, `sight_stream`) & worker
//!    (`mesh_fairness`, `hand_proportions`) contention storm behind `Barrier::new(5)`.
//! 2. Mid-flight `DELETE` session preemption on `zebra_curvature`, 6x same-session burst
//!    `job_busy` refusal, and flake-free concurrent `world_load force=true` resilience.
//! 3. `--require-tokens` tenant scope isolation on `mesh_fairness`, `hand_proportions`, and
//!    `zebra_curvature` provenance scrubbing + `silhouette_v7` `EngineMeasured` pin consensus.
//! 4. Hostile NaN/Inf/empty/OOB inputs across ALL Sight v7 CPU passes, v7 `SpecRuleKind` variants,
//!    argument parsers, and live degenerate/nadir cameras.
//! 5. Deterministic repeatability & `SPECULA_TEST_WORKER_DELAY_MS=50` slow-worker subprocess gate.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{atomic::{AtomicBool, AtomicU64, Ordering}, mpsc, Arc, Barrier, Mutex};
use std::time::{Duration, Instant};

use specula::{sight_lab_tools::parse as parse_sight_lab, tokens::{cli_token_new, NewTokenSpec}};
use specula_asset_ir::AssetIR;
use specula_core::{math::Mat4, Json};
use specula_protocol::{Capabilities, RateLimits};
use specula_sight::passes::dihedral_fairness::{
    audit_dihedral_fairness, audit_hair_card_planks, audit_multi_angle_silhouette_3d,
    audit_silhouette_views, DihedralFairnessConfig, HairCardPlankConfig,
    MultiAngleSilhouetteConfig, SilhouetteViewInput,
};
use specula_sight::passes::hand_proportions::{
    audit_hand_proportions, HandProportionsConfig, HandProportionsInput,
};
use specula_sight::passes::lit_shelf::{audit_lit_shadow_shelf, LitShelfConfig};
use specula_sight::passes::mouth_optical_v7::{
    audit_aperture_circularity, audit_commissure_white_spikes, audit_corneal_catchlight,
    audit_gingival_chromaticity, audit_hairline_alpha_veil, ApertureCircularityConfig,
    CommissureSpikeConfig, CornealCatchlightConfig, GingivaChromaticityConfig,
    HairlineAlphaVeilConfig,
};
use specula_sight::passes::spec_check::{
    evaluate_spec_sheet, SpecRule, SpecRuleKind, SpecSheetV1, SpecSubjectMesh,
};
use specula_sight::passes::zebra_isophote::{audit_zebra_isophote, ZebraIsophoteConfig};

static GPU_LOCK: Mutex<()> = Mutex::new(());

const CHAOS_STYLE: &str = r##"{"style":"v7_chaos","materials":{"metal":{"color":"#8898a8","roughness":0.45,"metallic":0.25,"specular":0.48},"skin":{"color":"#b3907c","roughness":0.96,"specular":0.16}}}"##;
const ORB_RECIPE: &str = r##"{"recipe":1,"name":"v7_orb","lods":[],"parts":[{"name":"orb","material":"metal","shape":{"op":"sphere","radius":0.45,"subdivisions":3}}]}"##;
const FACET_RECIPE: &str = r##"{"recipe":1,"name":"v7_facet","smooth_angle":85,"lods":[],"parts":[{"name":"hull","material":"metal","shape":{"op":"cylinder","radius":0.48,"radius_top":0.30,"height":0.76,"sides":6},"ops":[{"op":"rotate","deg":[10,20,0]}]}]}"##;
const HUMAN_RECIPE: &str = r##"{"recipe":1,"name":"v7_chaos_human","lods":[],"rig":{"homo":{"sex":"male","stature":1.80,"build":-0.25,"age":20,"expressions_full":true,"hands":true}},"parts":[{"name":"body","material":"skin","shape":{"op":"homo_body","sex":"male","stature":1.80,"build":-0.25,"age":20,"subdiv":0,"head_detail":true,"expressions_full":true,"hands":true,"surface_tier":"parts"}}]}"##;

fn jp(s: &str) -> Json { Json::parse(s).unwrap_or_else(|e| panic!("bad test json: {e}\n{s}")) }
fn assert_finite_json(v: &Json, ctx: &str) {
    match v {
        Json::Num(n) => assert!(n.is_finite(), "{ctx} non-finite JSON number: {n}"),
        Json::Str(s) => assert!(!s.contains("NaN") && !s.contains("Infinity"), "{ctx} non-finite JSON string: {s}"),
        Json::Arr(items) => { for item in items { assert_finite_json(item, ctx); } }
        Json::Obj(fields) => { for (_, val) in fields { assert_finite_json(val, ctx); } }
        Json::Null | Json::Bool(_) => {}
    }
}

struct TempFileGuard(PathBuf);
impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
        let _ = std::fs::remove_file(self.0.with_extension("lock"));
    }
}

struct Server { child: Child, port: u16, root: PathBuf, stderr: Arc<Mutex<Vec<String>>> }
impl Drop for Server {
    fn drop(&mut self) {
        if std::thread::panicking() { if let Ok(g) = self.stderr.lock() { eprintln!("--- V7 CHAOS STDERR ---\n{}", g.join("\n")); } }
        let _ = self.child.kill(); let _ = self.child.wait(); let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn spawn_server(tag: &str, extra: &[&str], tok: Option<&Path>) -> Server {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let root = std::env::temp_dir().join(format!("sp_v7c_{tag}_{}_{}", std::process::id(), SEQ.fetch_add(1, Ordering::Relaxed)));
    let _ = std::fs::remove_dir_all(&root);
    let proj = root.join("project"); std::fs::create_dir_all(proj.join("assets/recipes")).expect("mkdir");
    for (p, t) in [("style.json", CHAOS_STYLE), ("recipes/orb.json", ORB_RECIPE), ("recipes/facet.json", FACET_RECIPE), ("recipes/human.json", HUMAN_RECIPE)] {
        std::fs::write(proj.join("assets").join(p), t).expect("write");
    }
    let at = |s: &str| root.join(s).display().to_string();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_specula"));
    cmd.args(["--headless", "--port", "0", "--tools-default", "core", "--response-format", "detailed", "--settings", &at("settings"), "--captures", &at("captures"), "--worlds", &at("worlds"), "--cache", &at("cache"), "--trace", &at("trace"), "--project"]).arg(&proj).args(extra);
    if let Some(tf) = tok { cmd.args(["--tokens", &tf.display().to_string(), "--require-tokens"]); }
    let mut child = cmd.current_dir(&root).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().expect("spawn");
    let (stderr_buf, (tx, rx)) = (Arc::new(Mutex::new(Vec::new())), mpsc::channel::<String>());
    let (sink, err) = (stderr_buf.clone(), child.stderr.take().expect("stderr"));
    // Construct RAII guard BEFORE waiting for the port so early exit/timeout always kills child & deletes root.
    let mut srv = Server { child, port: 0, root, stderr: stderr_buf };
    std::thread::spawn(move || { for l in BufReader::new(err).lines().map_while(Result::ok) { if let Ok(mut g) = sink.lock() { g.push(l.clone()); } let _ = tx.send(l); } });
    let deadline = Instant::now() + Duration::from_secs(90);
    srv.port = loop {
        if let Ok(Some(st)) = srv.child.try_wait() { panic!("engine exited early: {st}"); }
        let rem = deadline.saturating_duration_since(Instant::now()); assert!(!rem.is_zero(), "timed out waiting for MCP port");
        if let Ok(line) = rx.recv_timeout(rem.min(Duration::from_millis(200))) {
            if let Some(p) = line.find("MCP at http://127.0.0.1:").and_then(|pos| line[pos + 24..].chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse::<u16>().ok()) { std::thread::spawn(move || for _ in rx {}); break p; }
        }
    };
    srv
}

struct McpConn { port: u16, token: Option<String>, sid: Option<String>, next_id: u64, wait: Duration }
impl McpConn {
    fn connect(port: u16, token: Option<&str>, name: &str, role: &str) -> Self {
        let mut c = Self { port, token: token.map(str::to_owned), sid: None, next_id: 2, wait: Duration::from_secs(120) };
        let (st, sid, body) = c.raw_http("POST", Some(&format!(r#"{{"jsonrpc":"2.0","id":1,"method":"initialize","params":{{"protocolVersion":"2025-11-25","capabilities":{{}},"clientInfo":{{"name":"{name}","version":"0.1"}}}}}}"#))).expect("init");
        assert_eq!(st, 200, "initialize status {st}: {}", String::from_utf8_lossy(&body)); c.sid = sid;
        let _ = c.raw_http("POST", Some(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#)).expect("initialized");
        c.ok_s("agent_hello", &format!(r#"{{"name":"{name}","role":"{role}"}}"#));
        c.ok_s("tools_activate", r#"{"tools":["sight_lab","engine","trace"],"schemas":false}"#); c
    }

    fn send_req(&self, method: &str, body: Option<&str>) -> Result<TcpStream, String> {
        let mut s = TcpStream::connect_timeout(&SocketAddr::from(([127, 0, 0, 1], self.port)), Duration::from_secs(10)).map_err(|e| e.to_string())?;
        let _ = s.set_read_timeout(Some(self.wait)); let _ = s.set_write_timeout(Some(self.wait));
        let mut head = format!("{method} /mcp HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nAccept: application/json\r\nConnection: close\r\n", self.port);
        if let Some(tok) = &self.token { head.push_str(&format!("Authorization: Bearer {tok}\r\n")); }
        if let Some(sid) = &self.sid { head.push_str(&format!("Mcp-Session-Id: {sid}\r\n")); }
        let b = body.unwrap_or("");
        if method == "POST" { head.push_str(&format!("Content-Type: application/json\r\nContent-Length: {}\r\n", b.len())); }
        head.push_str("\r\n"); s.write_all(head.as_bytes()).and_then(|()| s.write_all(b.as_bytes())).and_then(|()| s.flush()).map_err(|e| e.to_string())?; Ok(s)
    }

    fn raw_http(&self, method: &str, body: Option<&str>) -> Result<(u16, Option<String>, Vec<u8>), String> {
        let mut s = self.send_req(method, body)?;
        let mut raw = Vec::new();
        if let Err(e) = s.read_to_end(&mut raw) {
            if raw.is_empty() { return Err(format!("read_to_end: {e}")); }
        }
        let hend = raw.windows(4).position(|w| w == b"\r\n\r\n").ok_or("no http headers")?;
        let mut lines = std::str::from_utf8(&raw[..hend]).map_err(|e| e.to_string())?.split("\r\n");
        let status = lines.next().unwrap_or("").split(' ').nth(1).and_then(|x| x.parse().ok()).ok_or("bad status")?;
        let (mut sid, mut clen) = (None, None);
        for l in lines { if let Some((k, v)) = l.split_once(':') { if k.eq_ignore_ascii_case("mcp-session-id") { sid = Some(v.trim().to_owned()); } else if k.eq_ignore_ascii_case("content-length") { clen = v.trim().parse::<usize>().ok(); } } }
        let body_slice = &raw[hend + 4..];
        Ok((status, sid, clen.filter(|&n| n <= body_slice.len()).map_or(body_slice, |n| &body_slice[..n]).to_vec()))
    }

    fn rpc_body(&mut self, tool: &str, args: Json) -> String {
        let id = self.next_id; self.next_id += 1;
        Json::obj([("jsonrpc", Json::from("2.0")), ("id", Json::from(id)), ("method", Json::from("tools/call")), ("params", Json::obj([("name", Json::from(tool)), ("arguments", args)]))]).to_string()
    }

    fn call_raw(&mut self, tool: &str, args: Json) -> Result<(bool, String), String> {
        let body_s = self.rpc_body(tool, args); let (st, _, body) = self.raw_http("POST", Some(&body_s))?;
        if st != 200 { return Err(format!("http {st}: {}", String::from_utf8_lossy(&body))); }
        let msg = Json::parse(std::str::from_utf8(&body).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        if let Some(err) = msg.get("error") { return Err(err.to_string()); }
        let res = msg.get("result").ok_or("no result")?;
        let text = res.get("content").and_then(Json::as_array).and_then(|a| a.iter().find(|c| c.get("type").and_then(Json::as_str) == Some("text"))).and_then(|c| c.get("text")).and_then(Json::as_str).unwrap_or("").to_owned();
        Ok((res.get("isError").and_then(Json::as_bool).unwrap_or(false), text))
    }

    fn ok(&mut self, tool: &str, args: Json) -> Json {
        let deadline = Instant::now() + Duration::from_secs(300);
        loop {
            let (is_err, txt) = self.call_raw(tool, args.clone()).unwrap_or_else(|e| panic!("{tool}: {e}"));
            let parsed = Json::parse(&txt).unwrap_or_else(|e| panic!("{tool} parse: {e}\n{txt}"));
            if is_err && parsed.get("error").and_then(Json::as_str) == Some("still_building") && Instant::now() < deadline { std::thread::sleep(Duration::from_millis(100)); continue; }
            assert!(!is_err, "{tool} failed: {txt}"); return parsed;
        }
    }
    fn ok_s(&mut self, tool: &str, s: &str) -> Json { self.ok(tool, jp(s)) }
    fn fire_call(&mut self, tool: &str, args: Json) -> TcpStream { let b = self.rpc_body(tool, args); self.send_req("POST", Some(&b)).expect("fire") }
    fn delete(&mut self) { if self.sid.is_some() { let _ = self.raw_http("DELETE", None); self.sid = None; } }
}

fn check_zero_gpu_val(c: &mut McpConn, ctx: &str) { assert_eq!(c.ok_s("trace_incidents", r#"{"code":"gpu.validation"}"#).get("matched").and_then(Json::as_u64), Some(0), "{ctx}: Vulkan validation error"); }

fn issue_tok(file: &Path, name: &str, role: &str, scopes: &[&str]) -> String {
    let spec = NewTokenSpec {
        name: name.into(), role: role.into(), tools: None, capabilities: Capabilities { native: false, window: false, source: false, disk: true },
        world_scopes: scopes.iter().map(|&s| s.to_owned()).collect(), expires_days: 1, max_sessions: 4,
        rate: RateLimits { calls_per_sec: 500, max_in_flight: 16, bytes_per_min: 128 * 1024 * 1024, captures_per_min: 500, write_ops_per_min: 500, disk_quota_mb: 512 },
    };
    cli_token_new(file, &spec).expect("issue tok").get("token").and_then(Json::as_str).expect("raw tok").to_owned()
}

#[test]
fn chaos1_concurrent_v7_gpu_and_worker_contention_storm() {
    if !specula_gpu::is_available() { eprintln!("SKIPPED chaos1: Vulkan unavailable"); return; }
    let _g = GPU_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let srv = spawn_server("c1", &[], None);
    let mut setup = McpConn::connect(srv.port, None, "setup", "builder");
    setup.ok_s("time_control", r#"{"action":"pause"}"#);
    setup.ok_s("world_env", r#"{"sun_direction":[-0.64,0.56,0.52],"shadow":{"enabled":true}}"#);
    setup.ok_s("model_build", r#"{"recipe":"recipes/human.json"}"#);
    setup.ok_s("world_spawn", r#"{"name":"hero","shape":"model","recipe":"recipes/human.json","position":[0,0,0]}"#);
    let (bar, port) = (Arc::new(Barrier::new(5)), srv.port);
    let hs: Vec<_> = (0..5).map(|i| {
        let b = Arc::clone(&bar);
        std::thread::spawn(move || {
            let mut c = McpConn::connect(port, None, &format!("v7_storm_{i}"), "builder");
            b.wait();
            for r in 0..2 {
                match i {
                    0 => { let res = c.ok_s("sight_aov", r#"{"preset":"zebra_curvature","width":192,"height":192,"eye":[0,1.45,-0.95],"target":[0,1.40,0],"fov_y_deg":38,"time_s":0.0}"#); assert_finite_json(&res, "c1 zebra"); assert!(res.get("zebra").is_some()); }
                    1 => { let res = c.ok_s("sight_aov", r#"{"preset":"lighting_sweep","width":192,"height":192,"eye":[0,1.45,1.15],"target":[0,1.35,0],"fov_y_deg":38,"time_s":0.0}"#); assert_finite_json(&res, "c1 sweep"); assert!(res.get("lit_shelf_passed").is_some()); }
                    2 => { let res = c.ok_s("sight_measure", r#"{"mode":"mesh_fairness","target_a":"/hero","fairness_mode":"organic","audit_hair_cards":false,"audit_silhouette":true,"silhouette_size":128,"time_s":0.0}"#); assert_finite_json(&res, "c1 mf"); assert!(res.get("dihedral_fairness").is_some()); }
                    3 => { let res = c.ok_s("sight_measure", r#"{"mode":"hand_proportions","target_a":"/hero","side":"l","is_gripped":false,"time_s":0.0}"#); assert_finite_json(&res, "c1 hp"); assert!(res.get("hand_proportions").is_some()); }
                    _ => {
                        let sn = format!("v7_st_{r}");
                        c.ok_s("sight_stream", &format!(r#"{{"action":"open","name":"{sn}","refresh":true,"width":192,"height":192,"eye":[0,1.45,-0.95],"target":[0,1.40,0],"fov_y_deg":38,"channels":["pbr","geo_normals"],"time_s":0.0}}"#));
                        for p in ["zebra_curvature", "lit_shelf", "silhouette_v7"] { assert_finite_json(&c.ok_s("sight_stream", &format!(r#"{{"action":"auto_audit","name":"{sn}","preset":"{p}","auto_pin":false}}"#)), p); }
                        c.ok_s("sight_stream", &format!(r#"{{"action":"close","name":"{sn}"}}"#));
                    }
                }
            }
            c.delete();
        })
    }).collect();
    for h in hs { h.join().expect("chaos1 worker panicked"); }
    check_zero_gpu_val(&mut setup, "chaos1"); setup.delete();
}

#[test]
fn chaos2_zebra_aov_preemption_burst_refusal_and_reload_resilience() {
    if !specula_gpu::is_available() { eprintln!("SKIPPED chaos2: Vulkan unavailable"); return; }
    let _g = GPU_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let srv = spawn_server("c2", &["--owner", "ow1", "--owner", "ow2"], None);
    let mut ctrl = McpConn::connect(srv.port, None, "ow1", "owner");
    ctrl.ok_s("model_build", r#"{"recipe":"recipes/orb.json"}"#);
    ctrl.ok_s("world_spawn", r#"{"name":"orb","shape":"model","recipe":"recipes/orb.json","position":[0,0,0]}"#);
    ctrl.ok_s("world_save", r#"{"name":"alt","overwrite":true}"#);

    // 1. Mid-flight DELETE session preemption on zebra_curvature + immediate fresh recovery.
    for i in 0..3 {
        let mut victim = McpConn::connect(srv.port, None, &format!("preempt_z_{i}"), "builder");
        let sock = victim.fire_call("sight_aov", jp(r#"{"preset":"zebra_curvature","width":512,"height":512,"eye":[0,0.5,2.2],"target":[0,0.45,0]}"#));
        victim.delete(); drop(sock);
    }
    assert_finite_json(&ctrl.ok_s("sight_aov", r#"{"preset":"zebra_curvature","width":192,"height":192,"eye":[0,0.5,2.2],"target":[0,0.45,0]}"#), "c2 recovery");

    // 2. Burst 6 concurrent zebra_curvature calls on one session -> >=1 succeeds and any error must be job_busy.
    let (bbar, mut bbase) = (Arc::new(Barrier::new(6)), McpConn::connect(srv.port, None, "burst_z", "builder"));
    let bhs: Vec<_> = (0..6).map(|k| {
        let (bb, sid, port) = (Arc::clone(&bbar), bbase.sid.clone(), srv.port);
        std::thread::spawn(move || { let mut c = McpConn { port, token: None, sid, next_id: 20 + k as u64, wait: Duration::from_secs(120) }; bb.wait(); c.call_raw("sight_aov", jp(r#"{"preset":"zebra_curvature","width":384,"height":384,"eye":[0,0.5,2.2],"target":[0,0.45,0]}"#)) })
    }).collect();
    let mut burst_ok = 0usize;
    for h in bhs {
        let (is_err, txt) = h.join().expect("burst join").expect("burst http");
        if is_err { assert!(txt.contains("job_busy"), "unexpected burst error: {txt}"); } else { assert_finite_json(&jp(&txt), "c2 burst ok"); burst_ok += 1; }
    }
    assert!(burst_ok >= 1, "burst must succeed at least once");
    bbase.delete();

    // 3. Concurrent world_load force=true while zebra_curvature runs (100% flake-free, no deadlockable barrier).
    let (running, started) = (Arc::new(AtomicBool::new(true)), Arc::new(AtomicBool::new(false)));
    let (r2, s2, port) = (Arc::clone(&running), Arc::clone(&started), srv.port);
    let loader = std::thread::spawn(move || {
        let mut ow2 = McpConn::connect(port, None, "ow2", "owner");
        s2.store(true, Ordering::Release);
        let mut ok_reloads = 0usize;
        while r2.load(Ordering::Acquire) {
            if let Ok((false, _)) = ow2.call_raw("world_load", jp(r#"{"name":"alt","force":true}"#)) { ok_reloads += 1; }
        }
        ow2.delete();
        ok_reloads
    });
    let wait_dl = Instant::now() + Duration::from_secs(30);
    while !started.load(Ordering::Acquire) {
        if Instant::now() >= wait_dl { running.store(false, Ordering::Release); break; }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(started.load(Ordering::Acquire), "loader thread did not start");
    for _ in 0..4 {
        let (is_err, txt) = ctrl.call_raw("sight_aov", jp(r#"{"preset":"zebra_curvature","width":384,"height":384,"eye":[0,0.5,2.2],"target":[0,0.45,0]}"#)).expect("reload http");
        let parsed = jp(&txt); assert_finite_json(&parsed, "c2 reload");
        if is_err { assert_eq!(parsed.get("error").and_then(Json::as_str), Some("world_reloaded_during_capture"), "unexpected reload err: {txt}"); }
    }
    running.store(false, Ordering::Release);
    let ok_reloads = loader.join().expect("loader join");
    assert!(ok_reloads >= 1, "expected >= 1 successful concurrent world_load");
    assert_finite_json(&ctrl.ok_s("sight_aov", r#"{"preset":"zebra_curvature","width":192,"height":192,"eye":[0,0.5,2.2],"target":[0,0.45,0]}"#), "c2 post-reload");
    check_zero_gpu_val(&mut ctrl, "chaos2"); ctrl.delete();
}

#[test]
fn chaos3_v7_tenant_scope_isolation_and_engine_measured_consensus() {
    if !specula_gpu::is_available() { eprintln!("SKIPPED chaos3: Vulkan unavailable"); return; }
    let _g = GPU_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let tok_guard = TempFileGuard(std::env::temp_dir().join(format!("sp_v7c3_tok_{}.json", std::process::id())));
    let tok_file = &tok_guard.0;
    let _ = std::fs::remove_file(tok_file);
    let (t_adm, t_own, t_ally, t_rev) = (issue_tok(tok_file, "adm", "reviewer", &[]), issue_tok(tok_file, "own_a", "agent", &["/zone_a"]), issue_tok(tok_file, "ally_a", "agent", &["/zone_a"]), issue_tok(tok_file, "rev_a", "reviewer", &["/zone_a"]));
    let srv = spawn_server("c3", &[], Some(tok_file));
    let mut adm = McpConn::connect(srv.port, Some(&t_adm), "adm", "reviewer");
    adm.ok_s("model_build", r#"{"recipe":"recipes/facet.json"}"#); adm.ok_s("model_build", r#"{"recipe":"recipes/human.json"}"#);
    for s in [r#"{"name":"zone_a","shape":"group"}"#, r#"{"name":"zone_b","shape":"group"}"#, r#"{"name":"hull_a","parent":"/zone_a","shape":"model","recipe":"recipes/facet.json","position":[0,0,0]}"#, r#"{"name":"human_b","parent":"/zone_b","shape":"model","recipe":"recipes/human.json","position":[10,0,0]}"#] { adm.ok_s("world_spawn", s); }
    let (mut own, mut ally, mut rev) = (McpConn::connect(srv.port, Some(&t_own), "own_a", "builder"), McpConn::connect(srv.port, Some(&t_ally), "ally_a", "builder"), McpConn::connect(srv.port, Some(&t_rev), "rev_a", "reviewer"));

    let (mf_err, mf_txt) = own.call_raw("sight_measure", jp(r#"{"mode":"mesh_fairness","target_a":"/zone_b/human_b"}"#)).expect("mf deny");
    assert!(mf_err && (mf_txt.contains("scope") || mf_txt.contains("forbidden") || mf_txt.contains("outside")), "mf scope deny: {mf_txt}");
    let (hp_err, hp_txt) = own.call_raw("sight_measure", jp(r#"{"mode":"hand_proportions","target_a":"/zone_b/human_b","side":"l"}"#)).expect("hp deny");
    assert!(hp_err && (hp_txt.contains("scope") || hp_txt.contains("forbidden") || hp_txt.contains("outside")), "hp scope deny: {hp_txt}");
    assert_finite_json(&own.ok_s("sight_measure", r#"{"mode":"mesh_fairness","target_a":"/zone_a/hull_a","fairness_mode":"organic","audit_hair_cards":false}"#), "own zone_a positive");

    let z_adm = adm.ok_s("sight_aov", r#"{"preset":"zebra_curvature","width":192,"height":192,"eye":[10,1.3,1.6],"target":[10,1.25,0],"fov_y_deg":38}"#);
    assert!(z_adm.get("zebra").and_then(|z| z.get("evaluated_px")).and_then(Json::as_u64).unwrap_or(0) >= 64, "adm zone_b: {z_adm}");
    let z_for = own.ok_s("sight_aov", r#"{"preset":"zebra_curvature","width":192,"height":192,"eye":[10,1.3,1.6],"target":[10,1.25,0],"fov_y_deg":38}"#);
    assert_eq!(z_for.get("zebra").and_then(|z| z.get("evaluated_px")).and_then(Json::as_u64), Some(0), "foreign zone_b must scrub: {z_for}");
    assert_eq!(z_for.get("passed").and_then(Json::as_bool), Some(false), "scrubbed 0-px zebra_curvature must fail closed: {z_for}");

    own.ok_s("sight_stream", r#"{"action":"open","name":"za_sil","refresh":true,"width":192,"height":192,"eye":[0,0.85,2.2],"target":[0,0.40,0],"fov_y_deg":36,"channels":["pbr","geo_normals"],"share_with":["ally_a"]}"#);
    let sil = own.ok_s("sight_stream", r#"{"action":"auto_audit","name":"za_sil","preset":"silhouette_v7","auto_pin":true}"#);
    assert_eq!(sil.get("passed").and_then(Json::as_bool), Some(false), "faceted hull_a must fail: {sil}");
    let audit_id = sil.get("audit_id").and_then(Json::as_str).expect("audit_id").to_owned();
    assert!(audit_id.starts_with("audit:za_sil:"));
    let em_pins: Vec<u64> = sil.get("pins").and_then(Json::as_array).expect("pins").iter().filter_map(|p| { assert_eq!(p.get("provenance").and_then(Json::as_str), Some("engine_measured")); p.get("pin_id").and_then(Json::as_u64) }).collect();
    assert!(!em_pins.is_empty(), "must add >= 1 EngineMeasured pin: {sil}");

    for &pid in &em_pins { ally.ok_s("sight_stream", &format!(r#"{{"action":"verdict","name":"za_sil","pin_id":{pid},"decision":"refute","evidence_ref":"{audit_id}"}}"#)); }
    assert_eq!(own.ok_s("sight_stream", r#"{"action":"consensus","name":"za_sil"}"#).get("ready_to_approve").and_then(Json::as_bool), Some(false), "agent refute must not clear EngineMeasured");
    for &pid in &em_pins { rev.ok_s("sight_stream", &format!(r#"{{"action":"verdict","name":"za_sil","pin_id":{pid},"decision":"refute","evidence_ref":"audit:forged:99:x:0"}}"#)); }
    assert_eq!(own.ok_s("sight_stream", r#"{"action":"consensus","name":"za_sil"}"#).get("ready_to_approve").and_then(Json::as_bool), Some(false), "forged ref must fail");
    for &pid in &em_pins { rev.ok_s("sight_stream", &format!(r#"{{"action":"verdict","name":"za_sil","pin_id":{pid},"decision":"refute","evidence_ref":"{audit_id}"}}"#)); }
    assert_eq!(own.ok_s("sight_stream", r#"{"action":"consensus","name":"za_sil"}"#).get("ready_to_approve").and_then(Json::as_bool), Some(true), "reviewer + real audit ref must resolve");
    check_zero_gpu_val(&mut adm, "chaos3");
    for c in [&mut own, &mut ally, &mut rev, &mut adm] { c.delete(); }
}

#[test]
fn chaos4_hostile_malformed_inputs_all_v7_passes_and_parsers() {
    let (id4, rgba4, dep4, did4) = (Mat4::IDENTITY.cols, vec![128u8; 64], vec![f32::NAN; 16], vec![1u32; 16]);
    let chk = |lbl: &str, ok: bool, js: Json| { assert!(!ok, "{lbl} must fail closed"); assert_finite_json(&js, lbl); };
    let r = audit_zebra_isophote(0, 0, &[], &[], None, &id4, &ZebraIsophoteConfig::default()); chk("zebra_empty", r.passed, r.to_json());
    let r = audit_zebra_isophote(4, 4, &rgba4, &dep4, Some(&did4), &id4, &ZebraIsophoteConfig { roi: Some([99, 99, 0, 0]), ..Default::default() }); chk("zebra_oob_default", r.passed, r.to_json());
    let r = audit_zebra_isophote(4, 4, &rgba4, &dep4, Some(&did4), &id4, &ZebraIsophoteConfig::default()); chk("zebra_nan_depth_default", r.passed, r.to_json());
    let r = audit_zebra_isophote(4, 4, &rgba4, &dep4, Some(&did4), &id4, &ZebraIsophoteConfig { max_kink_deg_limit: f32::NAN, roi: Some([99, 99, 0, 0]), ..Default::default() }); chk("zebra_nan", r.passed, r.to_json());
    let r = audit_lit_shadow_shelf(0, 0, &[], &[], &[], &[], &id4, &LitShelfConfig::default()); chk("shelf_empty", r.passed, r.to_json());
    let r = audit_lit_shadow_shelf(4, 4, &rgba4, &rgba4, &dep4, &did4, &id4, &LitShelfConfig { roi: Some([99, 99, 0, 0]), ..Default::default() }); chk("shelf_oob_default", r.passed, r.to_json());
    let r = audit_lit_shadow_shelf(4, 4, &rgba4, &rgba4, &dep4, &did4, &id4, &LitShelfConfig::default()); chk("shelf_nan_depth_default", r.passed, r.to_json());
    let r = audit_lit_shadow_shelf(4, 4, &rgba4, &rgba4, &dep4, &did4, &id4, &LitShelfConfig { sun_dir: [f32::NAN, 1.0, 0.0], ..Default::default() }); chk("shelf_nan", r.passed, r.to_json());
    let r = audit_aperture_circularity(0, 0, &[], &[], &ApertureCircularityConfig::default()); chk("circ_empty_default", r.passed, r.to_json());
    let r = audit_aperture_circularity(0, 0, &[], &[], &ApertureCircularityConfig { min_circularity: f32::NAN, ..Default::default() }); chk("circ_nan", r.passed, r.to_json());
    let r = audit_commissure_white_spikes(4, 4, &rgba4, &did4, &dep4, &CommissureSpikeConfig::default()); chk("spike_default", r.passed, r.to_json());
    let r = audit_commissure_white_spikes(4, 4, &rgba4, &did4, &dep4, &CommissureSpikeConfig { teeth_corner_luma: f32::NAN, ..Default::default() }); chk("spike_nan", r.passed, r.to_json());
    let r = audit_gingival_chromaticity(4, 4, &rgba4, &did4, &dep4, &id4, &GingivaChromaticityConfig::default()); chk("ging_default", r.passed, r.to_json());
    let r = audit_gingival_chromaticity(4, 4, &rgba4, &did4, &dep4, &id4, &GingivaChromaticityConfig { min_r_minus_g: f32::NAN, ..Default::default() }); chk("ging_nan", r.passed, r.to_json());
    let r = audit_corneal_catchlight(4, 4, &rgba4, &rgba4, Some(&rgba4[..4]), &did4, &dep4, &CornealCatchlightConfig::default()); chk("catch_trunc_spec", r.passed, r.to_json());
    let r = audit_corneal_catchlight(4, 4, &rgba4, &rgba4, Some(&rgba4), &did4, &dep4, &CornealCatchlightConfig { min_specular_peak: f32::NAN, ..Default::default() }); chk("catch_nan", r.passed, r.to_json());
    let r = audit_hairline_alpha_veil(4, 4, &rgba4, &rgba4, &did4, &dep4, &HairlineAlphaVeilConfig::default()); chk("veil_default", r.passed, r.to_json());
    let r = audit_hairline_alpha_veil(4, 4, &rgba4, &rgba4, &did4, &dep4, &HairlineAlphaVeilConfig { max_median_veil_delta: f32::NAN, ..Default::default() }); chk("veil_nan", r.passed, r.to_json());

    let mut bad_ir = AssetIR::new("nan");
    bad_ir.geometry.positions = vec![[f32::NAN, 0.0, 0.0], [0.0, f32::INFINITY, 0.0], [0.0; 3]];
    bad_ir.geometry.indices = vec![0, 1, 2];
    let r = audit_dihedral_fairness(&bad_ir, &bad_ir.geometry.positions, None, &DihedralFairnessConfig::default()); chk("dih_bad_mesh_default", r.passed, r.to_json());
    let r = audit_dihedral_fairness(&bad_ir, &bad_ir.geometry.positions, None, &DihedralFairnessConfig { sharp_dihedral_deg: f32::NAN, ..Default::default() }); chk("dih_nan", r.passed, r.to_json());
    let r = audit_hair_card_planks(&bad_ir, &bad_ir.geometry.positions, &HairCardPlankConfig::default()); chk("hcp_bad_mesh_default", r.passed, r.to_json());
    let r = audit_hair_card_planks(&bad_ir, &bad_ir.geometry.positions, &HairCardPlankConfig { max_card_width_mm_limit: f32::NAN, ..Default::default() }); chk("hcp_nan", r.passed, r.to_json());
    let r = audit_multi_angle_silhouette_3d(&bad_ir, &bad_ir.geometry.positions, [f32::NAN, 0.0, 0.0], 0.5, &MultiAngleSilhouetteConfig::default()); chk("sil3d_nan_focus", r.passed, r.to_json());
    let r = audit_silhouette_views(&[SilhouetteViewInput { label: "v", width: 0, height: 0, draw_ids: &[], depth: &[], target_draw_ids: &[1], roi: None }], &MultiAngleSilhouetteConfig::default()); chk("sil_empty_default", r.passed, r.to_json());
    let r = audit_silhouette_views(&[SilhouetteViewInput { label: "v", width: 0, height: 0, draw_ids: &[], depth: &[], target_draw_ids: &[1], roi: None }], &MultiAngleSilhouetteConfig { max_corner_limit_deg: f32::NAN, ..Default::default() }); chk("sil_nan", r.passed, r.to_json());
    let r = audit_hand_proportions(&HandProportionsInput { label: "e", positions: &[], indices: &[], skin_joints: &[], skin_weights: &[], bone_names: &[], bone_heads: &[], bone_tails: &[] }, &HandProportionsConfig::default()); chk("hp_empty_default", r.passed, r.to_json());
    let r = audit_hand_proportions(&HandProportionsInput { label: "e", positions: &[], indices: &[], skin_joints: &[], skin_weights: &[], bone_names: &[], bone_heads: &[], bone_tails: &[] }, &HandProportionsConfig { r_bound_m: f32::NAN, ..Default::default() }); chk("hp_nan", r.passed, r.to_json());

    let mut subj = SpecSubjectMesh { name: "h".into(), positions: vec![[f32::NAN, 0.0, 0.0], [f32::INFINITY, 1.0, 0.0]], indices: vec![0, 1, 0], part_verts: BTreeMap::from([("p".into(), vec![0, 1])]), ..Default::default() };
    subj.landmarks.insert("nan_lm".into(), [f32::NAN, 0.0, 0.0]);
    let srep = evaluate_spec_sheet(&subj, &SpecSheetV1 { name: "v7_bad".into(), rules: vec![
        SpecRule { id: "A".into(), label: "A".into(), kind: SpecRuleKind::ArcGapProfileMm { a: "part:p".into(), b: "part:missing".into(), border_with: None, samples: 8, max_p95_mm: f32::NAN, max_worst_mm: 1.0 } },
        SpecRule { id: "M".into(), label: "M".into(), kind: SpecRuleKind::MarginThicknessMm { a: "part:p".into(), border_with: "part:missing".into(), min_mm: f32::NAN, max_mm: 2.0 } },
        SpecRule { id: "D".into(), label: "D".into(), kind: SpecRuleKind::SignedAxisDeltaMm { a: "landmark:nan_lm".into(), b: "landmark:missing".into(), axis: 9, min_mm: f32::NEG_INFINITY, max_mm: f32::INFINITY } },
        SpecRule { id: "R".into(), label: "R".into(), kind: SpecRuleKind::SpanRatio { num: "part:p".into(), num_axis: 0, den: "part:p".into(), den_axis: 1, min_ratio: f32::NAN, max_ratio: 1.0 } },
    ] });
    assert!(!srep.passed && srep.fail_count == 4); assert_finite_json(&srep.to_json(), "v7_spec_nan");

    for (tool, body) in [
        ("sight_measure", r#"{"mode":"mesh_fairness"}"#),
        ("sight_measure", r#"{"mode":"mesh_fairness","target_a":"/x","fairness_mode":"bogus"}"#),
        ("sight_measure", r#"{"mode":"mesh_fairness","target_a":"/x","max_card_width_mm":8,"p95_card_width_mm":10}"#),
        ("sight_measure", r#"{"mode":"mesh_fairness","target_a":"/x","silhouette_size":2048}"#),
        ("sight_measure", r#"{"mode":"hand_proportions","target_a":"/x","side":"center"}"#),
        ("sight_measure", r#"{"mode":"hand_proportions","target_a":"/x","min_palm_thick_ratio":0.5,"max_palm_thick_ratio":0.3}"#),
        ("sight_measure", r#"{"mode":"hand_proportions","target_a":"/x","r_bound_m":1.5}"#),
        ("sight_aov", r#"{"preset":"zebra_curvature","width":256,"height":256,"roi":[200,0,100,100]}"#),
        ("sight_aov", r#"{"preset":"bogus_v7","width":192,"height":192}"#),
        ("sight_stream", r#"{"action":"auto_audit","name":"s","preset":"bogus_v7"}"#),
        ("sight_stream", r#"{"action":"auto_audit","name":"s","preset":"zebra_curvature","roi":[0,0,0,0]}"#),
    ] { assert!(parse_sight_lab(tool, &jp(body)).expect("known tool").is_err(), "{tool} {body} must reject"); }

    if !specula_gpu::is_available() { eprintln!("SKIPPED chaos4 live Vulkan: unavailable"); return; }
    let _g = GPU_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let srv = spawn_server("c4", &[], None);
    let mut c = McpConn::connect(srv.port, None, "hostile_v7", "builder");
    c.ok_s("model_build", r#"{"recipe":"recipes/orb.json"}"#);
    c.ok_s("world_spawn", r#"{"name":"orb","shape":"model","recipe":"recipes/orb.json","position":[0,0,0]}"#);
    assert!(c.call_raw("sight_aov", jp(r#"{"preset":"zebra_curvature","width":128,"height":128,"eye":[1,1,1],"target":[1,1,1]}"#)).expect("deg").0);
    assert_finite_json(&c.ok_s("sight_aov", r#"{"preset":"zebra_curvature","width":128,"height":128,"eye":[0,5,0],"target":[0,0,0]}"#), "nadir zebra");
    assert_finite_json(&c.ok_s("sight_aov", r#"{"preset":"lighting_sweep","width":128,"height":128,"eye":[0,5,0],"target":[0,0,0]}"#), "nadir sweep");
    check_zero_gpu_val(&mut c, "chaos4"); c.delete();
}

#[test]
fn chaos5_v7_determinism_and_slow_worker_delay_50ms() {
    let _g = GPU_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let status = Command::new(std::env::current_exe().expect("current_exe"))
        .args(["--exact", "chaos5_v7_slow_worker_helper", "--nocapture"])
        .env("SPECULA_TEST_WORKER_DELAY_MS", "50").env("SPECULA_V7_CHAOS_SLOW_CHILD", "1")
        .status().expect("spawn slow-worker child");
    assert!(status.success(), "slow-worker v7 child failed: {status}");
}

#[test]
fn chaos5_v7_slow_worker_helper() {
    if std::env::var("SPECULA_V7_CHAOS_SLOW_CHILD").as_deref() != Ok("1") { return; }
    assert_eq!(std::env::var("SPECULA_TEST_WORKER_DELAY_MS").as_deref(), Ok("50"));
    if !specula_gpu::is_available() { eprintln!("SKIPPED chaos5 slow-worker live server: Vulkan unavailable"); return; }
    let srv = spawn_server("c5_v7_slow", &[], None);
    let mut c = McpConn::connect(srv.port, None, "slow_v7", "builder");
    c.ok_s("time_control", r#"{"action":"pause"}"#);
    c.ok_s("world_env", r#"{"sun_direction":[-0.64,0.56,0.52],"shadow":{"enabled":true}}"#);
    c.ok_s("model_build", r#"{"recipe":"recipes/human.json"}"#);
    c.ok_s("world_spawn", r#"{"name":"hero","shape":"model","recipe":"recipes/human.json","position":[0,0,0]}"#);

    let mf_q = r#"{"mode":"mesh_fairness","target_a":"/hero","fairness_mode":"organic","audit_hair_cards":false,"audit_silhouette":true,"silhouette_size":128,"time_s":0.0}"#;
    let (mf1, mf2) = (c.ok_s("sight_measure", mf_q), c.ok_s("sight_measure", mf_q));
    assert_finite_json(&mf1, "c5 mf"); assert_eq!(mf1, mf2, "mesh_fairness non-deterministic");

    let hp_q = r#"{"mode":"hand_proportions","target_a":"/hero","side":"l","is_gripped":false,"time_s":0.0}"#;
    let (hp1, hp2) = (c.ok_s("sight_measure", hp_q), c.ok_s("sight_measure", hp_q));
    assert_finite_json(&hp1, "c5 hp"); assert_eq!(hp1, hp2, "hand_proportions non-deterministic");

    let sc_q = r#"{"mode":"spec_check","target_a":"/hero","tile_size":128,"time_s":0.0,"sheet":{"name":"v7_det","rules":[{"id":"ARC","kind":"arc_gap_profile_mm","a":"loop:face.eyelid_upper","b":"part:__specula_eyes","border_with":"loop:face.eye_socket","samples":16,"max_p95_mm":2.0,"max_worst_mm":4.0},{"id":"THK","kind":"margin_thickness_mm","a":"loop:face.eyelid_upper","border_with":"loop:face.eye_socket","min_mm":0.5,"max_mm":5.0},{"id":"DLT","kind":"signed_axis_delta_mm","a":"loop:face.brow_ridge:max_z","b":"landmark:head.eye_l.pupil","axis":"z","min_mm":2.0,"max_mm":30.0},{"id":"RAT","kind":"span_ratio","num":"loop:face.brow_ridge","den":"loop:face.eyelid_upper","axis":"y","min_ratio":0.3,"max_ratio":5.0}]}}"#;
    let (sc1, sc2) = (c.ok_s("sight_measure", sc_q), c.ok_s("sight_measure", sc_q));
    assert_finite_json(&sc1, "c5 spec"); assert_eq!(sc1.get("spec_check"), sc2.get("spec_check"), "spec_check v7 non-deterministic");

    let zb_q = r#"{"preset":"zebra_curvature","width":192,"height":192,"eye":[0,1.45,-0.95],"target":[0,1.40,0],"fov_y_deg":38,"time_s":0.0}"#;
    let (zb1, zb2) = (c.ok_s("sight_aov", zb_q), c.ok_s("sight_aov", zb_q));
    assert_finite_json(&zb1, "c5 zebra"); assert_eq!(zb1.get("zebra"), zb2.get("zebra"), "zebra_curvature non-deterministic");
    assert_eq!(zb1.get("passed"), zb2.get("passed"));
    assert!(zb1.get("zebra").and_then(|z| z.get("evaluated_px")).and_then(Json::as_u64).unwrap_or(0) >= 64);

    check_zero_gpu_val(&mut c, "chaos5_v7_slow"); c.delete();
}
