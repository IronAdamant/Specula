#![cfg(feature = "agent")]
#![forbid(unsafe_code)]

//! Wave 5B Expanded Chaos & Adversarial Stress Suite for Sight v6 (5 categories):
//! 1. Concurrent GPU `StepJob` + `sight_frame` contention storm (0 deadlocks, 0 lost flights, 0 Vulkan errors).
//! 2. Mid-flight preemption (`SessionClosed`/`Refused`), dead `step_flight` orphan cleanup, `EnvOverride`
//!    restoration, and wholesale `world_load` `Pin5` (`world_generation`) abort.
//! 3. 16-stream / 128 MiB LRU eviction storm, `can_collaborate` vs `can_manage` tenant/scope isolation,
//!    and zero-bypass anti-handwave consensus on `EngineMeasured` pins.
//! 4. Hostile & malformed inputs across all 8 Sight v6 tools (NaN/degenerate meshes, 0-px/OOB ROIs,
//!    nadir & degenerate cameras, cap breaches, 1-LOD `lod_sweep` warning, primitive `Quad`, `0.5 mm..100 m`).
//! 5. Extreme conflicting FACS AUs, `5..50 mm` grip cylinder sweep, `35°` sloped terrain foot-plant,
//!    32-seed hair & beard deterministic fuzzing, and subprocess `SPECULA_TEST_WORKER_DELAY_MS=50` check.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{atomic::{AtomicBool, AtomicU64, Ordering}, mpsc, Arc, Barrier, Mutex};
use std::time::{Duration, Instant};

use specula::{
    authority::{Authority, WriterAuthority}, sight::Camera, sight_lab_tools::parse as parse_sight_lab,
    sight_stream::{SightStreams, StreamSnapshot, MAX_CACHED_AUDITS, MAX_STREAMS, MAX_STREAM_BYTES},
    tokens::{cli_token_new, NewTokenSpec},
};
use specula_anim::{
    facial::{solve_blendshape_weights, Au, AuState, FaceBones, SideMask},
    interact::{solve_scene, GripKind, HandSide, InteractActor, InteractionContract},
    math::Affine, secondary::WindField, Skeleton,
};
use specula_asset_ir::AssetIR;
use specula_core::{dmath, math::{Mat4, Quat, Vec3}, Json};
use specula_model::{
    homo::{forma::{build_styled, BodyStyleOverrides}, Homo, SHAPING}, math3,
    pilus::{build_hair, CurlClass, HairAnchorSet, HairParams, HairPart, HairStyle, WhorlDir},
    recipe::{build as build_recipe, BuildParams}, style::Style, ModelLandmark,
};
use specula_protocol::{Capabilities, RateLimits};
use specula_sight::{
    audit_alpha_card_host_clip, audit_annular_normal_buckling, audit_aperture_fringe_tears,
    audit_contact_graph, audit_hand_grip, audit_mesh_loop_buckling, audit_silhouette_angularity,
    audit_temporal_lod_sweep, audit_temporal_orbit, audit_translucent_fringe, evaluate_spec_sheet,
    geom::skin_positions_live, AnnularBucklingConfig, ApertureFringeConfig, CardHostClipConfig,
    ContactGraphConfig, ContactPartMesh, CylinderHandle, ExpectedContactRule, MeshLoopBucklingConfig,
    SilhouetteAngularityConfig, SpecRule, SpecRuleKind, SpecSheetV1, SpecSubjectMesh,
    TemporalFrameInput, TemporalLodConfig, TemporalOrbitConfig, TranslucentFringeConfig,
    DEFAULT_NEAR_M, GROUND_PART_NAME, MAX_GRAPH_PARTS,
};

const CHAOS_STYLE: &str = r##"{"style":"chaos","materials":{"stone":{"color":"#8a8278","roughness":0.82,"specular":0.16},"metal":{"color":"#9c8056","roughness":0.34,"metallic":0.80,"specular":0.68},"skin":{"color":"#b3907c","roughness":0.96,"specular":0.16}}}"##;
const ONE_LOD_RECIPE: &str = r##"{"recipe":1,"name":"single_lod","lods":[],"parts":[{"name":"base","material":"stone","shape":{"op":"box","size":[0.8,0.6,0.8]}},{"name":"cap","material":"metal","shape":{"op":"cylinder","radius":0.24,"height":0.7,"sides":20},"ops":[{"op":"move","by":[0,0.6,0]}]}]}"##;
const MULTI_LOD_RECIPE: &str = r##"{"recipe":1,"name":"multi_lod","lods":[0.55,0.25],"parts":[{"name":"col","material":"stone","shape":{"op":"cylinder","radius":0.35,"height":1.2,"sides":32}},{"name":"orb","material":"metal","shape":{"op":"sphere","radius":0.32,"subdivisions":3},"ops":[{"op":"move","by":[0,1.45,0]}]}]}"##;
const HUMAN_RECIPE: &str = r##"{"recipe":1,"name":"chaos_human","lods":[],"rig":{"homo":{"sex":"male","stature":1.80,"build":-0.25,"age":20,"expressions_full":true,"hands":true}},"parts":[{"name":"body","material":"skin","shape":{"op":"homo_body","sex":"male","stature":1.80,"build":-0.25,"age":20,"subdiv":0,"head_detail":true,"expressions_full":true,"hands":true,"surface_tier":"parts"}}]}"##;

fn jp(s: &str) -> Json { Json::parse(s).unwrap_or_else(|e| panic!("bad test json: {e}\n{s}")) }
fn assert_finite_json(v: &Json, ctx: &str) { let s = v.to_string(); assert!(!s.contains("NaN") && !s.contains("Infinity"), "{ctx} non-finite JSON: {s}"); }
fn strip_journal(mut env: Json) -> Json { if let Json::Obj(ref mut p) = env { p.retain(|(k, _)| k != "journal"); } env }

struct Server { child: Child, port: u16, root: PathBuf, extra_rm: Option<PathBuf>, stderr: Arc<Mutex<Vec<String>>> }
impl Drop for Server {
    fn drop(&mut self) {
        if std::thread::panicking() { if let Ok(g) = self.stderr.lock() { eprintln!("--- CHAOS STDERR ---\n{}", g.join("\n")); } }
        let _ = self.child.kill(); let _ = self.child.wait(); let _ = std::fs::remove_dir_all(&self.root);
        if let Some(p) = &self.extra_rm { let _ = std::fs::remove_file(p); let _ = std::fs::remove_file(p.with_extension("lock")); }
    }
}

fn spawn_server(tag: &str, extra: &[&str], tok: Option<PathBuf>) -> Server {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let root = std::env::temp_dir().join(format!("sp_v6c_{tag}_{}_{}", std::process::id(), SEQ.fetch_add(1, Ordering::Relaxed)));
    let _ = std::fs::remove_dir_all(&root);
    let proj = root.join("project"); std::fs::create_dir_all(proj.join("assets/recipes")).expect("mkdir");
    for (p, t) in [("style.json", CHAOS_STYLE), ("recipes/single_lod.json", ONE_LOD_RECIPE), ("recipes/multi_lod.json", MULTI_LOD_RECIPE)] { std::fs::write(proj.join("assets").join(p), t).expect("write"); }
    let at = |s: &str| root.join(s).display().to_string();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_specula"));
    cmd.args(["--headless", "--port", "0", "--tools-default", "core", "--response-format", "detailed", "--settings", &at("settings"), "--captures", &at("captures"), "--worlds", &at("worlds"), "--cache", &at("cache"), "--trace", &at("trace"), "--project"]).arg(&proj).args(extra);
    if let Some(tf) = &tok { cmd.args(["--tokens", &tf.display().to_string(), "--require-tokens"]); }
    let mut child = cmd.current_dir(&root).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().expect("spawn");
    let (stderr_buf, (tx, rx)) = (Arc::new(Mutex::new(Vec::new())), mpsc::channel::<String>());
    let (sink, err) = (stderr_buf.clone(), child.stderr.take().expect("stderr"));
    std::thread::spawn(move || { for l in BufReader::new(err).lines().map_while(Result::ok) { if let Ok(mut g) = sink.lock() { g.push(l.clone()); } let _ = tx.send(l); } });
    let deadline = Instant::now() + Duration::from_secs(90);
    let port = loop {
        if let Ok(Some(st)) = child.try_wait() { panic!("engine exited early: {st}"); }
        let rem = deadline.saturating_duration_since(Instant::now()); assert!(!rem.is_zero(), "timed out waiting for MCP port");
        if let Ok(line) = rx.recv_timeout(rem.min(Duration::from_millis(200))) {
            if let Some(p) = line.find("MCP at http://127.0.0.1:").and_then(|pos| line[pos + 24..].chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse::<u16>().ok()) { std::thread::spawn(move || for _ in rx {}); break p; }
        }
    };
    Server { child, port, root, extra_rm: tok, stderr: stderr_buf }
}

struct McpConn { port: u16, token: Option<String>, sid: Option<String>, next_id: u64, wait: Duration }
impl McpConn {
    fn connect(port: u16, token: Option<&str>, name: &str, role: &str) -> Self {
        let mut c = Self { port, token: token.map(str::to_owned), sid: None, next_id: 2, wait: Duration::from_secs(120) };
        let (st, sid, body) = c.raw_http("POST", Some(&format!(r#"{{"jsonrpc":"2.0","id":1,"method":"initialize","params":{{"protocolVersion":"2025-11-25","capabilities":{{}},"clientInfo":{{"name":"{name}","version":"0.1"}}}}}}"#))).expect("init");
        assert_eq!(st, 200, "initialize status {st}: {}", String::from_utf8_lossy(&body)); c.sid = sid;
        let _ = c.raw_http("POST", Some(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#)).expect("initialized");
        c.ok_s("agent_hello", &format!(r#"{{"name":"{name}","role":"{role}"}}"#)); c.ok_s("tools_activate", r#"{"tools":["sight_lab","trace"],"schemas":false}"#); c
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
        let mut s = self.send_req(method, body)?; let mut raw = Vec::new(); let _ = s.read_to_end(&mut raw);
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
        let deadline = Instant::now() + Duration::from_secs(120);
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

fn box_contact_mesh(name: &str, xf: Mat4) -> ContactPartMesh {
    let ((verts, indices), m) = (specula::meshes::cube(), xf.to_cols_array());
    let (c0, c1, c2) = (Vec3::new(m[0], m[1], m[2]), Vec3::new(m[4], m[5], m[6]), Vec3::new(m[8], m[9], m[10]));
    let (n0, n1, n2) = (c1.cross(c2), c2.cross(c0), c0.cross(c1));
    ContactPartMesh {
        name: name.into(), indices,
        positions: verts.iter().map(|v| { let w = xf.transform_point(Vec3::new(v.position[0], v.position[1], v.position[2])); [w.x, w.y, w.z] }).collect(),
        normals: verts.iter().map(|v| { let nf = n0 * v.normal[0] + n1 * v.normal[1] + n2 * v.normal[2]; let l = nf.length().max(1e-8); [nf.x / l, nf.y / l, nf.z / l] }).collect(),
    }
}

#[test]
fn chaos1_concurrent_gpu_step_job_and_sight_frame_contention_storm() {
    if !specula_gpu::is_available() { eprintln!("SKIPPED chaos1: Vulkan unavailable"); return; }
    let srv = spawn_server("c1", &[], None);
    let mut setup = McpConn::connect(srv.port, None, "setup", "builder");
    setup.ok_s("model_build", r#"{"recipe":"recipes/multi_lod.json"}"#);
    setup.ok_s("world_spawn", r#"{"name":"col","shape":"model","recipe":"recipes/multi_lod.json","position":[0,0,0]}"#);
    setup.ok_s("world_env", r#"{"sun_direction":[-0.4,-0.8,-0.5],"shadow":{"enabled":true}}"#);
    let (bar, port) = (Arc::new(Barrier::new(5)), srv.port);
    let hs: Vec<_> = (0..5).map(|i| {
        let b = Arc::clone(&bar);
        std::thread::spawn(move || {
            let mut c = McpConn::connect(port, None, &format!("storm_{i}"), "builder");
            b.wait();
            for r in 0..2 {
                let res = match i {
                    0 => c.ok_s("sight_frame", r#"{"width":256,"height":256,"eye":[0,1,3],"target":[0,0.8,0]}"#),
                    1 => c.ok_s("sight_aov", r#"{"preset":"lighting_sweep","width":192,"height":192,"eye":[0.4,1,3],"target":[0,0.8,0]}"#),
                    2 => c.ok_s("sight_temporal", r#"{"mode":"orbit","frames":4,"width":192,"height":192,"eye":[0,1,3],"target":[0,0.8,0]}"#),
                    3 => c.ok_s("sight_probe", r#"{"width":192,"height":192,"eye":[0,1,3],"target":[0,0.8,0],"pixels":[[96,96],[96,120]],"include_aov":true}"#),
                    _ => c.ok_s("sight_stream", &format!(r#"{{"action":"open","name":"s_{r}","refresh":true,"width":192,"height":192,"eye":[0,1,3],"target":[0,0.8,0],"channels":["pbr","geo_normals","albedo","orm"]}}"#)),
                };
                assert_finite_json(&res, &format!("c1 w{i} r{r}"));
                match i {
                    0 => assert!(res.get("camera").is_some()),
                    1 => assert!(res.get("front_key").is_some() && res.get("grazing_rim").is_some() && res.get("overhead_noon").is_some()),
                    2 => assert_eq!(res.get("frames").and_then(Json::as_u64), Some(4)),
                    3 => assert_eq!(res.get("hits").and_then(Json::as_array).map(<[Json]>::len), Some(2)),
                    _ => assert!(res.get("seq").and_then(Json::as_u64).unwrap_or(0) >= 1),
                }
            }
            c.delete();
        })
    }).collect();
    for h in hs { h.join().expect("chaos1 worker panicked"); }
    check_zero_gpu_val(&mut setup, "chaos1");
    setup.delete();
}

#[test]
fn chaos2_midflight_preemption_orphan_cleanup_env_restore_and_world_load_pin5() {
    if !specula_gpu::is_available() { eprintln!("SKIPPED chaos2: Vulkan unavailable"); return; }
    let srv = spawn_server("c2", &["--owner", "ow1", "--owner", "ow2"], None);
    let mut ctrl = McpConn::connect(srv.port, None, "ow1", "owner");
    ctrl.ok_s("model_build", r#"{"recipe":"recipes/multi_lod.json"}"#);
    ctrl.ok_s("world_spawn", r#"{"name":"col","shape":"model","recipe":"recipes/multi_lod.json","position":[0,0,0]}"#);
    let env_before = strip_journal(ctrl.ok_s("world_env", r#"{"sun_direction":[-0.3,-0.7,-0.6],"sun_intensity":1.75,"ambient_intensity":0.42,"shadow":{"enabled":false}}"#));
    ctrl.ok_s("world_save", r#"{"name":"alt","overwrite":true}"#);
    // Completed lighting_sweep leaves World::env() bit-for-bit untouched.
    assert_finite_json(&ctrl.ok_s("sight_aov", r#"{"preset":"lighting_sweep","width":192,"height":192,"eye":[0,1,3],"target":[0,0.8,0]}"#), "c2 sweep");
    assert_eq!(strip_journal(ctrl.ok_s("world_env", "{}")), env_before, "completed lighting_sweep leaked EnvOverride");
    // Preempt SightLightingSweep, SightTemporalJob, and SightLabJob mid-flight via SessionClosed.
    for (i, (tool, body)) in [
        ("sight_aov", r#"{"preset":"lighting_sweep","width":512,"height":512,"eye":[0,1,3],"target":[0,0.8,0]}"#),
        ("sight_temporal", r#"{"mode":"orbit","frames":12,"width":512,"height":512,"eye":[0,1,3],"target":[0,0.8,0]}"#),
        ("sight_clarify", r#"{"width":512,"height":512,"eye":[0,1,3],"target":[0,0.8,0],"roi":[224,224,64,64]}"#),
    ].into_iter().enumerate() {
        let mut victim = McpConn::connect(srv.port, None, &format!("preempt_{i}"), "builder");
        let sock = victim.fire_call(tool, jp(body));
        victim.delete(); drop(sock);
    }
    // Burst > MAX_STEPS_PER_OWNER (4) from one agent to exercise Ended::Refused without deadlock.
    let (bbar, mut bbase) = (Arc::new(Barrier::new(6)), McpConn::connect(srv.port, None, "burst_ag", "builder"));
    let bhs: Vec<_> = (0..6).map(|k| {
        let (bb, sid, port) = (Arc::clone(&bbar), bbase.sid.clone(), srv.port);
        std::thread::spawn(move || { let mut c = McpConn { port, token: None, sid, next_id: 20 + k as u64, wait: Duration::from_secs(120) }; bb.wait(); c.call_raw("sight_temporal", jp(r#"{"mode":"orbit","frames":8,"width":384,"height":384,"eye":[0,1,3],"target":[0,0.8,0]}"#)) })
    }).collect();
    for h in bhs { let (is_err, txt) = h.join().expect("burst").expect("http"); if is_err { assert!(txt.contains("job_busy"), "unexpected burst error: {txt}"); } }
    bbase.delete();
    // Immediate fresh GPU calls prove dead step_flight orphan cleanup & EnvOverride restoration after abort.
    ctrl.ok_s("sight_frame", r#"{"width":192,"height":192,"eye":[0,1,3],"target":[0,0.8,0]}"#);
    ctrl.ok_s("sight_aov", r#"{"preset":"lighting_sweep","width":192,"height":192,"eye":[0,1,3],"target":[0,0.8,0]}"#);
    ctrl.ok_s("sight_temporal", r#"{"mode":"orbit","frames":3,"width":192,"height":192,"eye":[0,1,3],"target":[0,0.8,0]}"#);
    assert_eq!(strip_journal(ctrl.ok_s("world_env", "{}")), env_before, "aborted lighting_sweep leaked EnvOverride");
    // Wholesale world_load mid-flight during 16-frame sight_temporal -> Pin5 (world_generation mismatch).
    let mut hit_pin5 = false;
    for attempt in 0..8 {
        let (running, bar) = (Arc::new(AtomicBool::new(true)), Arc::new(Barrier::new(2)));
        let (r2, b2, port) = (Arc::clone(&running), Arc::clone(&bar), srv.port);
        let loader = std::thread::spawn(move || {
            let mut ow2 = McpConn::connect(port, None, "ow2", "owner"); b2.wait();
            while r2.load(Ordering::Acquire) { let _ = ow2.call_raw("world_load", jp(r#"{"name":"alt","force":true}"#)); }
            ow2.delete();
        });
        bar.wait();
        let (is_err, txt) = ctrl.call_raw("sight_temporal", jp(r#"{"mode":"orbit","frames":16,"width":512,"height":512,"eye":[0,1,3],"target":[0,0.8,0]}"#)).expect("pin5 http");
        running.store(false, Ordering::Release); loader.join().expect("loader join");
        if is_err && txt.contains("world_reloaded_during_capture") {
            assert_eq!(jp(&txt).get("error").and_then(Json::as_str), Some("world_reloaded_during_capture"));
            hit_pin5 = true; break;
        }
        assert!(!is_err, "attempt {attempt}: unexpected non-Pin5 error: {txt}");
    }
    assert!(hit_pin5, "expected Pin5 world_reloaded_during_capture during mid-flight world_load");
    ctrl.ok_s("sight_frame", r#"{"width":128,"height":128,"eye":[0,1,3],"target":[0,0.8,0]}"#);
    check_zero_gpu_val(&mut ctrl, "chaos2"); ctrl.delete();
}

#[test]
fn chaos3_stream_lru_eviction_tenant_scope_and_zero_bypass_consensus() {
    // 1. Direct 128 MiB byte-budget LRU eviction check (5 x 40 MiB = 200 MiB -> strictly <= 128 MiB).
    let mut mem = SightStreams::default();
    for i in 0..5u64 {
        let snap = StreamSnapshot { seq: 0, world_revision: 1, tick: i, state_hash: i, camera_version: 1, camera: Camera::new(Vec3::new(0.0, 1.0, 3.0), Vec3::ZERO, 45.0), width: 64, height: 64, pbr_rgba: Arc::new(vec![0u8; 40 * 1024 * 1024]), draw_ids: Arc::new(Vec::new()), depth: Arc::new(Vec::new()), draw_provenances: Arc::new(Vec::new()), aovs: BTreeMap::new(), numbers: Json::Null, nodes: Json::Null };
        mem.open_or_refresh(format!("big_{i}"), "k_o".into(), "o".into(), Authority::Agent, WriterAuthority::Agent, Vec::new(), None, None, snap).expect("open big");
        assert!(mem.total_bytes() <= MAX_STREAM_BYTES && mem.len() <= MAX_STREAMS);
    }
    assert!(mem.peek_for("big_4", "k_o", "o", Authority::Agent, &[]).is_ok() && mem.peek_for("big_0", "k_o", "o", Authority::Agent, &[]).is_err());

    if !specula_gpu::is_available() { eprintln!("SKIPPED chaos3 live MCP checks: Vulkan unavailable"); return; }
    let tok_file = std::env::temp_dir().join(format!("sp_v6c3_tok_{}.json", std::process::id()));
    let _ = std::fs::remove_file(&tok_file);
    let (t_adm, t_own, t_ally, t_ally_b, t_out, t_rev) = (issue_tok(&tok_file, "adm", "reviewer", &[]), issue_tok(&tok_file, "owner_a", "agent", &["/zone_a"]), issue_tok(&tok_file, "ally", "agent", &["/zone_a"]), issue_tok(&tok_file, "ally_b", "agent", &["/zone_b"]), issue_tok(&tok_file, "outsider", "agent", &["/zone_a"]), issue_tok(&tok_file, "rev_a", "reviewer", &["/zone_a"]));
    let srv = spawn_server("c3", &[], Some(tok_file));
    let mut adm = McpConn::connect(srv.port, Some(&t_adm), "adm", "reviewer");
    for s in [r#"{"name":"zone_a","shape":"group"}"#, r#"{"name":"zone_b","shape":"group"}"#, r#"{"name":"box_a","parent":"/zone_a","shape":"cube","position":[0,0.5,0]}"#, r#"{"name":"box_b","parent":"/zone_b","shape":"cube","position":[4,0.5,0]}"#] { adm.ok_s("world_spawn", s); }
    let (mut own, mut ally, mut ally_b, mut out, mut rev) = (McpConn::connect(srv.port, Some(&t_own), "owner_a", "builder"), McpConn::connect(srv.port, Some(&t_ally), "ally", "builder"), McpConn::connect(srv.port, Some(&t_ally_b), "ally_b", "builder"), McpConn::connect(srv.port, Some(&t_out), "outsider", "builder"), McpConn::connect(srv.port, Some(&t_rev), "rev_a", "reviewer"));
    // 2. Open 20 streams (> 16) & run 18 auto_audits (> 16) -> bounded LRU + byte cap.
    for i in 0..20 { own.ok_s("sight_stream", &format!(r#"{{"action":"open","name":"st_{i:02}","refresh":true,"width":96,"height":96,"eye":[0,0.6,2.2],"target":[0,0.5,0],"channels":["pbr","geo_normals","albedo","albedo_no_alpha","orm"],"share_with":["ally","ally_b"]}}"#)); }
    let listed = own.ok_s("sight_stream", r#"{"action":"list"}"#);
    assert!(listed.get("streams").and_then(Json::as_array).expect("streams").len() <= MAX_STREAMS && listed.get("total_bytes").and_then(Json::as_u64).unwrap_or(u64::MAX) as usize <= MAX_STREAM_BYTES);
    for _ in 0..18 { own.ok_s("sight_stream", r#"{"action":"auto_audit","name":"st_19","preset":"general","auto_pin":false}"#); }
    assert!(own.ok_s("sight_stream", r#"{"action":"bundle","name":"st_19"}"#).get("audits").and_then(Json::as_array).expect("audits").len() <= MAX_CACHED_AUDITS);

    // 3. Tenant & scope isolation (can_collaborate vs can_manage + cross-stream diff).
    own.ok_s("sight_stream", r#"{"action":"open","name":"main_s","refresh":true,"width":160,"height":160,"eye":[0.2,0.6,2.1],"target":[0,0.5,0],"channels":["pbr","geo_normals","albedo","albedo_no_alpha","orm"],"share_with":["ally","ally_b"]}"#);
    own.ok_s("sight_stream", r#"{"action":"open","name":"peer_s","refresh":true,"width":160,"height":160,"eye":[0.2,0.6,2.1],"target":[0,0.5,0],"channels":["pbr","geo_normals","albedo","albedo_no_alpha","orm"],"share_with":["ally"]}"#);
    ally_b.ok_s("sight_stream", r#"{"action":"open","name":"zone_b_s","refresh":true,"width":160,"height":160,"eye":[4,0.6,2.1],"target":[4,0.5,0],"channels":["pbr","geo_normals"]}"#);
    ally.ok_s("sight_stream", r#"{"action":"sync","name":"main_s","channels":["numbers"]}"#);
    let apin_id = ally.ok_s("sight_stream", r#"{"action":"pin","name":"main_s","pixel_uv":[0.5,0.5],"defect_class":"note","note":"ally"}"#).get("pin_id").and_then(Json::as_u64).expect("pin_id");
    ally.ok_s("sight_stream", &format!(r#"{{"action":"verdict","name":"main_s","pin_id":{apin_id},"decision":"corroborate","note":"ok"}}"#));
    for ok_a in [r#"{"action":"diff","stream_a":"main_s","stream_b":"peer_s"}"#, r#"{"action":"bundle","name":"main_s"}"#, r#"{"action":"consensus","name":"main_s"}"#] { ally.ok_s("sight_stream", ok_a); }
    for deny in [r#"{"action":"open","name":"main_s","refresh":true,"width":160,"height":160}"#, r#"{"action":"close","name":"main_s"}"#, r#"{"action":"diff","stream_a":"main_s","stream_b":"zone_b_s"}"#] {
        let (e, t) = ally.call_raw("sight_stream", jp(deny)).expect("ally deny"); assert!(e && t.contains("stream_access_denied"), "ally deny: {t}");
    }
    let v_deny = format!(r#"{{"action":"verdict","name":"main_s","pin_id":{apin_id},"decision":"clarify"}}"#);
    let denied_all = [r#"{"action":"sync","name":"main_s"}"#, r#"{"action":"pin","name":"main_s","pixel_uv":[0.5,0.5]}"#, &v_deny, r#"{"action":"auto_audit","name":"main_s","preset":"general"}"#, r#"{"action":"diff","stream_a":"main_s","stream_b":"peer_s"}"#, r#"{"action":"bundle","name":"main_s"}"#, r#"{"action":"consensus","name":"main_s"}"#, r#"{"action":"open","name":"main_s","refresh":true,"width":160,"height":160}"#, r#"{"action":"close","name":"main_s"}"#];
    for actor in [&mut ally_b, &mut out] {
        for act in denied_all { let (e, t) = actor.call_raw("sight_stream", jp(act)).expect("deny"); assert!(e && t.contains("stream_access_denied"), "unauth {act}: {t}"); }
    }

    // 4. Zero-bypass anti-handwave on EngineMeasured pins + stale_seq after refresh=true.
    let sil = own.ok_s("sight_stream", r#"{"action":"auto_audit","name":"main_s","preset":"silhouette_smoothness","auto_pin":true}"#);
    let em_pins: Vec<u64> = sil.get("pins").and_then(Json::as_array).expect("pins").iter().filter_map(|p| { assert_eq!(p.get("provenance").and_then(Json::as_str), Some("engine_measured")); p.get("pin_id").and_then(Json::as_u64) }).collect();
    assert!(!em_pins.is_empty(), "sharp box must emit EngineMeasured pin: {sil}");
    let real_aud = own.ok_s("sight_stream", r#"{"action":"auto_audit","name":"main_s","preset":"general","auto_pin":false}"#).get("audit_id").and_then(Json::as_str).expect("audit_id").to_owned();
    rev.ok_s("sight_stream", &format!(r#"{{"action":"verdict","name":"main_s","pin_id":{apin_id},"decision":"resolved","note":"ok"}}"#));
    for (i, &pid) in em_pins.iter().enumerate() { ally.ok_s("sight_stream", &format!(r#"{{"action":"verdict","name":"main_s","pin_id":{pid},"decision":"{}","evidence_ref":"{real_aud}"}}"#, if i % 2 == 0 { "refute" } else { "false_positive" })); }
    let c1 = own.ok_s("sight_stream", r#"{"action":"consensus","name":"main_s"}"#);
    assert_eq!((c1.get("ready_to_approve").and_then(Json::as_bool), c1.get("overall_status").and_then(Json::as_str)), (Some(false), Some("disputed_needs_tiebreak")));
    own.ok_s("sight_frame", r#"{"width":96,"height":96,"eye":[0.2,0.6,2.1],"target":[0,0.5,0]}"#);
    for (i, &pid) in em_pins.iter().enumerate() {
        rev.ok_s("sight_stream", &format!(r#"{{"action":"verdict","name":"main_s","pin_id":{pid},"decision":"refute","evidence_ref":"{}"}}"#, if i % 2 == 0 { "audit:fake:999:x:0" } else { "record:fake:12345" }));
        rev.ok_s("sight_stream", &format!(r#"{{"action":"verdict","name":"main_s","pin_id":{pid},"decision":"refute","evidence_ref":"{}"}}"#, if i % 2 == 0 { "record:1" } else { "capture:1" }));
    }
    assert_eq!(own.ok_s("sight_stream", r#"{"action":"consensus","name":"main_s"}"#).get("ready_to_approve").and_then(Json::as_bool), Some(false), "forged and epoch-less record:1 refs must be rejected");
    for &pid in &em_pins { rev.ok_s("sight_stream", &format!(r#"{{"action":"verdict","name":"main_s","pin_id":{pid},"decision":"refute","evidence_ref":"{real_aud}"}}"#)); }
    assert_eq!(own.ok_s("sight_stream", r#"{"action":"consensus","name":"main_s"}"#).get("ready_to_approve").and_then(Json::as_bool), Some(true));
    own.ok_s("sight_stream", r#"{"action":"open","name":"main_s","refresh":true,"width":160,"height":160,"eye":[0.2,0.6,2.1],"target":[0,0.5,0],"channels":["pbr","geo_normals"]}"#);
    let c4 = own.ok_s("sight_stream", r#"{"action":"consensus","name":"main_s"}"#);
    assert!(c4.get("ready_to_approve").and_then(Json::as_bool) == Some(true) && c4.get("stale_seq_count").and_then(Json::as_u64).unwrap_or(0) >= em_pins.len() as u64);
    assert!(c4.get("pins").and_then(Json::as_array).expect("pins").iter().all(|p| p.get("status").and_then(Json::as_str) == Some("stale_seq")));
    check_zero_gpu_val(&mut adm, "chaos3");
    for c in [&mut own, &mut ally, &mut ally_b, &mut out, &mut rev, &mut adm] { c.delete(); }
}

#[test]
fn chaos4_hostile_and_malformed_inputs_across_all_sight_v6_tools() {
    // 1. Degenerate / empty / NaN meshes, buffers, caps & extreme scales (0.5 mm..100 m) across pure Sight v6 passes.
    let nan_part = ContactPartMesh { name: "nan".into(), positions: vec![[f32::NAN, 0.0, 0.0], [0.0, f32::INFINITY, 0.0], [0.0; 3]], normals: vec![[f32::NAN; 3]; 3], indices: vec![0, 1, 2, 99, 100, 101] };
    assert_finite_json(&audit_contact_graph(&[ContactPartMesh::default(), nan_part], &ContactGraphConfig { ground_y: Some(0.0), ..Default::default() }).to_json(), "cg nan");
    let many: Vec<_> = (0..(MAX_GRAPH_PARTS + 2)).map(|i| ContactPartMesh { name: format!("p{i}"), ..Default::default() }).collect();
    let cg_cap = audit_contact_graph(&many, &ContactGraphConfig::default());
    assert!(!cg_cap.passed && cg_cap.failures.iter().any(|f| f.contains("MAX_GRAPH_PARTS")));
    let screw = box_contact_mesh("screw", Mat4::from_trs(Vec3::new(0.0, 0.00025, 0.0), Quat::IDENTITY, Vec3::new(0.0005, 0.0005, 0.0005)));
    let mega = box_contact_mesh("mega", Mat4::from_trs(Vec3::new(0.0, 50.0, 0.0), Quat::IDENTITY, Vec3::new(100.0, 100.0, 100.0)));
    assert_finite_json(&audit_contact_graph(&[screw.clone(), mega.clone()], &ContactGraphConfig { ground_y: Some(0.0), ..Default::default() }).to_json(), "scales");
    let nan_gy = audit_contact_graph(std::slice::from_ref(&screw), &ContactGraphConfig { ground_y: Some(f32::NAN), ..Default::default() });
    assert!(!nan_gy.passed, "NaN ground_y must fail closed");
    assert_finite_json(&nan_gy.to_json(), "cg nan ground_y");
    let mut subj = SpecSubjectMesh { name: "s".into(), positions: screw.positions, indices: screw.indices, ..Default::default() };
    subj.part_verts.insert("screw".into(), (0..subj.positions.len()).collect()); subj.landmarks.insert("nan_lm".into(), [f32::NAN, 1.0, 0.0]);
    let sc_rep = evaluate_spec_sheet(&subj, &SpecSheetV1 { name: "h".into(), rules: vec![
        SpecRule { id: "S".into(), label: "S".into(), kind: SpecRuleKind::AxisSpanMm { target: "part:screw".into(), axis: 1, target_mm: 0.5, tol_mm: 0.05 } },
        SpecRule { id: "M".into(), label: "M".into(), kind: SpecRuleKind::DistanceMm { a: "landmark:missing".into(), b: "landmark:nan_lm".into(), target_mm: 10.0, tol_mm: 1.0 } },
    ] });
    assert_finite_json(&sc_rep.to_json(), "spec hostile"); assert!(!sc_rep.passed && sc_rep.pass_count == 1 && sc_rep.fail_count == 1);
    let mut msubj = SpecSubjectMesh { name: "m".into(), positions: mega.positions, indices: mega.indices, ..Default::default() };
    msubj.part_verts.insert("mega".into(), (0..msubj.positions.len()).collect());
    let mrep = evaluate_spec_sheet(&msubj, &SpecSheetV1 { name: "m".into(), rules: vec![SpecRule { id: "H".into(), label: "H".into(), kind: SpecRuleKind::AxisSpanMm { target: "part:mega".into(), axis: 1, target_mm: 100_000.0, tol_mm: 1.0 } }] });
    assert!(mrep.passed && (mrep.results[0].actual - 100_000.0).abs() < 1.0);
    let (bad_pts, id4, nan_d) = (vec![[f32::NAN, 0.0, 0.0], [0.0; 3], [0.0; 3], [f32::INFINITY, 1.0, 0.0]], Mat4::IDENTITY.cols, vec![f32::NAN; 16]);
    assert_finite_json(&audit_mesh_loop_buckling(&bad_pts, &[0, 1, 2, 1, 2, 3], None, Some(&[vec![0, 1, 2, 3, 99]]), None, &MeshLoopBucklingConfig::default()).to_json(), "buckling");
    assert_finite_json(&audit_mesh_loop_buckling(&bad_pts, &[0, 1, 2, 1, 2, 3, 99, 100, 101], None, None, None, &MeshLoopBucklingConfig::default()).to_json(), "buckling none+oob");
    assert_finite_json(&audit_alpha_card_host_clip(&bad_pts, &[[0.5, 0.5]; 4], &[0, 1, 2], &bad_pts, &[0, 1, 2], &CardHostClipConfig::default()).to_json(), "card clip");
    assert_finite_json(&audit_translucent_fringe(4, 4, &[0; 64], &[0; 64], &[1; 16], &nan_d, &id4, &TranslucentFringeConfig { roi: Some([99, 99, 0, 0]), ..Default::default() }).to_json(), "fringe");
    assert_finite_json(&audit_aperture_fringe_tears(0, 0, &[], &[], &[], &id4, &ApertureFringeConfig::default()).to_json(), "tears");
    assert_finite_json(&audit_annular_normal_buckling(4, 4, &[128; 64], &nan_d, &[1; 16], &AnnularBucklingConfig { center_box: Some([99, 99, 0, 0]), ..Default::default() }).to_json(), "annular");
    assert_finite_json(&audit_silhouette_angularity(4, 4, &[1; 16], &nan_d, &SilhouetteAngularityConfig { target_draw_ids: vec![1], roi: [0, 0, 0, 0], ..Default::default() }).to_json(), "sil");
    assert_finite_json(&audit_temporal_orbit(&[], &TemporalOrbitConfig::default()).to_json(), "orbit");
    let f1 = TemporalFrameInput { time_s: 0.0, width: 8, height: 8, pbr_rgba: vec![128; 256], draw_ids: vec![1; 64], depth: vec![0.5; 64], view_proj: id4, inv_view_proj: id4, near_m: DEFAULT_NEAR_M, ortho_far_m: None, lod_histogram: [1, 0, 0, 0] };
    assert!(!audit_temporal_lod_sweep(&[f1.clone(), f1], &TemporalLodConfig::default()).passed);

    // 2. Parser cap breaches (>32 spec rules, >16 targets, >8 share_with, >16 frames, 0-px ROI).
    let rules33: Vec<Json> = (0..33).map(|i| jp(&format!(r#"{{"id":"R{i}","kind":"axis_span_mm","target":"part:body","axis":"y","target_mm":100,"tol_mm":1}}"#))).collect();
    assert!(parse_sight_lab("sight_measure", &Json::obj([("mode", Json::from("spec_check")), ("target_a", Json::from("/x")), ("sheet", Json::obj([("name", Json::from("b")), ("rules", Json::Arr(rules33))]))])).unwrap().is_err());
    assert!(parse_sight_lab("sight_measure", &Json::obj([("mode", Json::from("contact_graph")), ("targets", Json::Arr((0..17).map(|i| Json::from(format!("/e{i}"))).collect()))])).unwrap().is_err());
    assert!(parse_sight_lab("sight_stream", &Json::obj([("action", Json::from("open")), ("name", Json::from("s")), ("share_with", Json::Arr((0..9).map(|i| Json::from(format!("a{i}"))).collect()))])).unwrap().is_err());
    assert!(parse_sight_lab("sight_temporal", &jp(r#"{"mode":"orbit","frames":17}"#)).unwrap().is_err());
    assert!(parse_sight_lab("sight_stream", &jp(r#"{"action":"auto_audit","name":"s","preset":"general","roi":[0,0,0,0]}"#)).unwrap().is_err());

    if !specula_gpu::is_available() { eprintln!("SKIPPED chaos4 live Vulkan checks: Vulkan unavailable"); return; }
    let srv = spawn_server("c4", &[], None);
    let mut c = McpConn::connect(srv.port, None, "hostile", "builder");
    c.ok_s("model_build", r#"{"recipe":"recipes/single_lod.json"}"#);
    for s in [r#"{"name":"quad_floor","shape":"quad","position":[0,0,0],"scale":[4,1,4]}"#, r#"{"name":"crate","shape":"cube","position":[0,0.5,0]}"#, r#"{"name":"one_lod","shape":"model","recipe":"recipes/single_lod.json","position":[0,0,0]}"#] { c.ok_s("world_spawn", s); }
    assert!(c.call_raw("sight_aov", jp(r#"{"preset":"lighting_sweep","width":128,"height":128,"eye":[1,1,1],"target":[1,1,1]}"#)).expect("deg").0);
    assert_finite_json(&c.ok_s("sight_aov", r#"{"preset":"lighting_sweep","width":128,"height":128,"eye":[0,5,0],"target":[0,0,0]}"#), "nadir sweep");
    let lod1 = c.ok_s("sight_temporal", r#"{"mode":"lod_sweep","width":128,"height":128,"eye":[0,0.8,2.6],"target":[0,0.5,0]}"#);
    assert!(lod1.get("passed").and_then(Json::as_bool) == Some(false) && lod1.get("report").and_then(|r| r.get("unique_lods_rendered")).and_then(Json::as_u64).unwrap_or(99) < 2);
    assert_eq!(c.ok_s("sight_measure", r#"{"mode":"contact_graph","targets":["/crate","/quad_floor"],"ground_y":0,"expected_contacts":[{"part_a":"/crate","part_b":"/quad_floor","min_contact_pct":50,"max_gap_mm":1.5,"max_pen_mm":0.5}]}"#).get("passed").and_then(Json::as_bool), Some(true));
    assert_eq!(c.ok_s("sight_measure", r#"{"mode":"spec_check","target_a":"/crate","tile_size":128,"sheet":{"name":"m","rules":[{"id":"X","kind":"distance_mm","a":"landmark:nope","b":"part:cube:centroid","target_mm":100,"tol_mm":5}]}}"#).get("passed").and_then(Json::as_bool), Some(false));
    c.ok_s("sight_stream", r#"{"action":"open","name":"s_oob","width":96,"height":96,"eye":[0,0.8,2.6],"target":[0,0.5,0],"channels":["pbr","geo_normals"]}"#);
    let (oob_e, oob_t) = c.call_raw("sight_stream", jp(r#"{"action":"auto_audit","name":"s_oob","preset":"general","roi":[80,80,40,40]}"#)).expect("oob");
    assert!(oob_e && oob_t.contains("roi_out_of_bounds"), "OOB ROI: {oob_t}");
    check_zero_gpu_val(&mut c, "chaos4"); c.delete();
}

#[test]
fn chaos5_extreme_craft_stress_and_slow_worker_fuzz() {
    // 1. Extreme conflicting FACS AUs (max jawOpen + mouthClose + funnel + pucker + shout + wink).
    let built = build_recipe(HUMAN_RECIPE, &BuildParams::new(&Style::parse(CHAOS_STYLE).expect("style"))).expect("build human");
    let skel = Skeleton::from_rig(built.rig.as_ref().expect("rig")).expect("skel");
    let ir = AssetIR::from_specula_model(&built, Some(&skel)).expect("AssetIR");
    let mut chaos_au = AuState::zero();
    for au in [Au::Au1, Au::Au2, Au::Au4, Au::Au6, Au::Au7, Au::Au9, Au::Au10, Au::Au12, Au::Au15, Au::Au16, Au::Au17, Au::Au18, Au::Au20, Au::Au22, Au::Au23, Au::Au24, Au::Au25, Au::Au26, Au::Au27, Au::Au45] { chaos_au.set(au, 1.0); }
    chaos_au.set_masked(Au::Au46, SideMask::Left, 1.0); chaos_au.set_masked(Au::Au46, SideMask::Right, 1.0); chaos_au.clamp_all();
    let (mut morphed, mut nrms) = (ir.clone(), ir.geometry.normals.clone());
    built.extras.blendshapes.as_ref().expect("blendshapes").eval_library_cpu(&solve_blendshape_weights(&chaos_au, [1.0, 1.0], [1.0, 1.0]).to_weight_map(1e-4), &mut morphed.geometry.positions, Some(&mut nrms));
    let (mut deltas, mut pose, mut mb, mut skin) = (Vec::new(), skel.rest_pose(), Vec::new(), Vec::new());
    FaceBones::of(&skel).solve_hybrid(&chaos_au, None, &mut deltas);
    FaceBones::apply_to_pose(&deltas, &mut pose); skel.model_space(&pose, &mut mb); skel.skin_matrices(&mb, &mut skin);
    let posed = skin_positions_live(&morphed, &skin.iter().map(Affine::to_cols_array).collect::<Vec<_>>(), Affine::IDENTITY.to_cols_array());
    assert!(posed.iter().all(|p| p.iter().all(|v| v.is_finite() && v.abs() < 5.0)) && nrms.iter().all(|n| n.iter().all(|v| v.is_finite())));

    // 2. 5..50 mm grip cylinder radii sweep on interact.rs: zero NaN joints, monotonic finite wrap.
    let ((ho, ha), tips) = (([-0.26f32, 1.05, 0.32], [0.0f32, 1.0, 0.0]), ["index_3_r", "middle_3_r", "ring_3_r"].iter().filter_map(|n| skel.find(n)).collect::<Vec<_>>());
    assert_eq!(tips.len(), 3);
    let mut prev_r = 0.0f32;
    for r in [0.005f32, 0.010, 0.0175, 0.030, 0.050] {
        let lms = [ModelLandmark { name: "prop.grip".into(), bone_idx: None, pos: [0.0; 3], frame: [[1.0, 0.0, 0.0], ha, [0.0, 0.0, 1.0]], radius_m: r }];
        let grip = [InteractionContract::Grip { hand: HandSide::Right, target_entity: 2, target_landmark: "prop.grip".into(), grip_kind: GripKind::Power, grip_shape: None, grip_radius_m: r, thumb_oppose: true, pole_hint: None }];
        let mut actors = [
            InteractActor { entity_id: 1, world_transform: Affine::IDENTITY, skeleton: Some(&skel), base_pose: Some(skel.rest_pose()), landmarks: &built.extras.landmarks, parent_socket: None, interactions: &grip, facial: None, time_s: 0.0, lip_flap: 0.0, secondary: None, wind: WindField::calm(), secondary_dt_s: 0.0 },
            InteractActor { entity_id: 2, world_transform: Affine::translate(ho), skeleton: None, base_pose: None, landmarks: &lms, parent_socket: None, interactions: &[], facial: None, time_s: 0.0, lip_flap: 0.0, secondary: None, wind: WindField::calm(), secondary_dt_s: 0.0 },
        ];
        let a = &solve_scene(&mut actors).actors[&1];
        assert!(a.grips[0].has_hand_bones && !a.grips[0].missing_target && a.model_bones.iter().all(|xf| xf.t.iter().all(|v| v.is_finite()) && xf.cols.iter().flatten().all(|v| v.is_finite())));
        let mut sk = Vec::new(); skel.skin_matrices(&a.model_bones, &mut sk);
        let gp = skin_positions_live(&ir, &sk.iter().map(Affine::to_cols_array).collect::<Vec<_>>(), Affine::IDENTITY.to_cols_array());
        assert_finite_json(&audit_hand_grip(&ir, &ir.geometry.positions, &gp, "r", Some(CylinderHandle { axis_origin: ho, axis_dir: ha, radius_m: r, half_len_m: 0.14 })).to_json(), &format!("grip r={r}"));
        let mean_r: f32 = tips.iter().map(|&bi| { let d = math3::sub(a.model_bones[bi].t, ho); math3::length(math3::sub(d, math3::scale(ha, math3::dot(d, ha)))) }).sum::<f32>() / 3.0;
        assert!(mean_r.is_finite() && mean_r + 0.002 >= prev_r, "non-monotonic wrap at r={r}: {mean_r} < {prev_r}");
        prev_r = mean_r;
    }

    // 3. 35-deg sloped terrain foot-plant in audit_contact_graph (flush 35-deg sole vs 15-deg misaligned sole).
    let (sn35, cs35) = dmath::sin_cos(35.0f32.to_radians());
    let slope_n = [sn35, cs35, 0.0];
    let flush = box_contact_mesh("foot_flush", Mat4::from_trs(Vec3::new(0.01 * sn35, 0.01 * cs35, 0.0), Quat::from_axis_angle(Vec3::Z, -35.0f32.to_radians()), Vec3::new(0.10, 0.02, 0.26)));
    let f_rep = audit_contact_graph(&[flush], &ContactGraphConfig { ground_y: Some(0.0), ground_normal: slope_n, expected_contacts: vec![ExpectedContactRule { part_a: "foot_flush".into(), part_b: GROUND_PART_NAME.into(), min_contact_pct: 80.0, max_gap_mm: 1.0, max_pen_mm: 0.5, max_support_tilt_deg: Some(1.0) }], ..Default::default() });
    assert!(f_rep.passed && f_rep.pairs[0].support_tilt_deg.unwrap_or(99.0) <= 1.0, "35-deg flush foot: {f_rep:?}");
    let mis = box_contact_mesh("foot_mis", Mat4::from_trs(Vec3::new(0.0, (0.01 * dmath::cos(15.0f32.to_radians()) + 0.05 * dmath::sin(15.0f32.to_radians())) / cs35, 0.0), Quat::from_axis_angle(Vec3::Z, -20.0f32.to_radians()), Vec3::new(0.10, 0.02, 0.26)));
    let m_rep = audit_contact_graph(&[mis], &ContactGraphConfig { ground_y: Some(0.0), ground_normal: slope_n, expected_contacts: vec![ExpectedContactRule { part_a: "foot_mis".into(), part_b: GROUND_PART_NAME.into(), min_contact_pct: 5.0, max_gap_mm: 50.0, max_pen_mm: 50.0, max_support_tilt_deg: Some(5.0) }], ..Default::default() });
    let tilt = m_rep.pairs[0].support_tilt_deg.expect("tilt");
    assert!(!m_rep.passed && (tilt - 15.0).abs() <= 1.0, "expected ~15 deg sole mismatch on 35 deg slope, got {tilt}");

    // 4. 32-seed hair & beard deterministic fuzzing (seeds 0..32).
    let body = specula_corpus::Body::with_build(specula_corpus::Sex::Male, 1.80, -0.25).expect("body");
    let bb = build_styled(&Homo::new(&body, &SHAPING), 0, &BodyStyleOverrides::default()).expect("homo_body");
    let anchors = HairAnchorSet::from_head_landmarks(&bb.head_landmarks).with_head_mesh(&bb.body.positions, &bb.body.tris);
    let mut seed0 = Vec::new();
    for seed in 0..32u64 {
        for style_k in [HairStyle::ShortCrop, HairStyle::FullBeard] {
            let mut hp = HairParams::for_style(style_k);
            hp.cards = Some(true); hp.curl_class = CurlClass::ALL[(seed as usize) % 4];
            hp.part = [HairPart::Left, HairPart::Right, HairPart::Center, HairPart::None][(seed as usize) % 4];
            hp.whorl = if seed % 2 == 0 { WhorlDir::Cw } else { WhorlDir::Ccw }; hp.seed = seed;
            let m = build_hair(&hp, &anchors).unwrap_or_else(|e| panic!("seed {seed} {style_k:?}: {e}")).lod(0).clone();
            assert!(!m.indices.is_empty() && m.positions.iter().all(|p| p.iter().all(|v| v.is_finite() && v.abs() < 4.0)) && m.normals.iter().all(|n| n.iter().all(|v| v.is_finite())));
            if seed == 0 && style_k == HairStyle::ShortCrop { seed0 = m.positions; }
        }
    }
    let mut hp0 = HairParams::for_style(HairStyle::ShortCrop);
    hp0.cards = Some(true); hp0.curl_class = CurlClass::ALL[0]; hp0.part = HairPart::Left; hp0.whorl = WhorlDir::Cw; hp0.seed = 0;
    assert_eq!(build_hair(&hp0, &anchors).expect("det").lod(0).positions, seed0, "pilus non-deterministic");

    // 5. Subprocess slow-worker check (`SPECULA_TEST_WORKER_DELAY_MS=50` via Command::env).
    let status = Command::new(std::env::current_exe().expect("current_exe")).args(["--exact", "chaos5_slow_worker_helper", "--nocapture"]).env("SPECULA_TEST_WORKER_DELAY_MS", "50").env("SPECULA_CHAOS_SLOW_CHILD", "1").status().expect("spawn slow-worker");
    assert!(status.success(), "slow-worker subprocess failed: {status}");
}

#[test]
fn chaos5_slow_worker_helper() {
    if std::env::var("SPECULA_CHAOS_SLOW_CHILD").as_deref() != Ok("1") { return; }
    assert_eq!(std::env::var("SPECULA_TEST_WORKER_DELAY_MS").as_deref(), Ok("50"));
    if !specula_gpu::is_available() { eprintln!("SKIPPED chaos5 slow-worker live server: Vulkan unavailable"); return; }
    let srv = spawn_server("c5_slow", &[], None);
    let mut c = McpConn::connect(srv.port, None, "slow_w", "builder");
    c.ok_s("world_spawn", r#"{"name":"floor","shape":"quad","position":[0,0,0],"scale":[4,1,4]}"#);
    c.ok_s("world_spawn", r#"{"name":"blk","shape":"cube","position":[0,0.5,0]}"#);
    let cg_q = r#"{"mode":"contact_graph","targets":["/blk","/floor"],"ground_y":0}"#;
    assert_eq!(c.ok_s("sight_measure", cg_q), c.ok_s("sight_measure", cg_q));
    let sc_q = r#"{"mode":"spec_check","target_a":"/blk","tile_size":128,"sheet":{"name":"s","rules":[{"id":"H","kind":"axis_span_mm","target":"part:cube","axis":"y","target_mm":1000,"tol_mm":2}]}}"#;
    assert_eq!(c.ok_s("sight_measure", sc_q).get("spec_check"), c.ok_s("sight_measure", sc_q).get("spec_check"));
    check_zero_gpu_val(&mut c, "chaos5_slow"); c.delete();
}
