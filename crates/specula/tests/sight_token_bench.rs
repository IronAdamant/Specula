#![cfg(feature = "agent")]
#![forbid(unsafe_code)]

//! Sight Next Phase S1 — Cold MCP Asset-Craft Token Benchmark (`<= 280` code LOC).
//!
//! Measures schema bytes/tokens, text/JSON response bytes/tokens, inline vision images + 512px
//! VLM tile tokens, tool calls, and wall-clock ms across 3 fixed tasks (Human Hero, Creature,
//! Hard-Surface Prop), comparing legacy `"full" + include_image: true + sight_lab + strip_3x1`
//! against Sight Next `"compact" + include_image: false + kit:inspect_asset + 512x512 diff`.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{atomic::{AtomicU64, Ordering}, mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use specula::launch_client::Client;
use specula::sight_compact::{
    shape_sight_output, SightOutputOpts, SightResponseMode, COMPACT_MAX_BYTES, TRIAGE_MAX_BYTES,
};
use specula::sight_lab_tools::definitions as sight_lab_defs;
use specula_core::{png, Json};

static SRV_SEQ: AtomicU64 = AtomicU64::new(0);

const BENCH_STYLE: &str = r##"{"style":"token_bench","materials":{
  "skin":{"color":"#b3907c","roughness":0.82,"specular":0.20},
  "hide":{"color":"#5c6b4e","roughness":0.76,"specular":0.18},
  "steel":{"color":"#7d8c9c","roughness":0.42,"metallic":0.45,"specular":0.55},
  "bronze":{"color":"#9c7848","roughness":0.38,"metallic":0.75,"specular":0.68}
}}"##;

const HUMAN_RECIPE: &str = r##"{"recipe":1,"name":"bench_hero","lods":[],"rig":{"homo":{"sex":"male","stature":1.80,"build":-0.2,"age":22,"expressions_full":false,"hands":true}},"parts":[{"name":"body","material":"skin","shape":{"op":"homo_body","sex":"male","stature":1.80,"build":-0.2,"age":22,"subdiv":0,"head_detail":true,"expressions_full":false,"hands":true,"surface_tier":"parts"}}]}"##;

const CREATURE_RECIPE: &str = r##"{"recipe":1,"name":"bench_creature","lods":[],"parts":[{"name":"torso","material":"hide","shape":{"op":"sphere","radius":0.36,"subdivisions":3},"ops":[{"op":"scale","by":[0.85,0.72,1.45]},{"op":"move","by":[0.0,0.52,0.0]}]},{"name":"head","material":"hide","shape":{"op":"sphere","radius":0.18,"subdivisions":3},"ops":[{"op":"move","by":[0.0,0.68,0.58]}]},{"name":"leg_fl","material":"hide","shape":{"op":"cylinder","radius":0.065,"height":0.48,"sides":16},"ops":[{"op":"move","by":[0.18,0.0,0.28]}]},{"name":"leg_fr","material":"hide","shape":{"op":"cylinder","radius":0.065,"height":0.48,"sides":16},"ops":[{"op":"move","by":[-0.18,0.0,0.28]}]}]}"##;

const PROP_RECIPE: &str = r##"{"recipe":1,"name":"bench_prop","lods":[0.55,0.25],"smooth_angle":28,"parts":[{"name":"base","material":"steel","shape":{"op":"box","size":[0.64,0.26,0.64],"bevel":0.02},"ops":[{"op":"move","by":[0.0,0.13,0.0]}]},{"name":"core","material":"bronze","shape":{"op":"cylinder","radius":0.20,"height":0.56,"sides":24},"ops":[{"op":"move","by":[0.0,0.26,0.0]}]}]}"##;

#[derive(Default, Clone, Debug)]
struct Metrics {
    schema_bytes: usize,
    text_bytes: usize,
    inline_images: usize,
    vlm_tiles: usize,
    tool_calls: usize,
    wall_ms: u128,
}

impl Metrics {
    fn schema_tokens(&self) -> usize { self.schema_bytes / 4 }
    fn text_tokens(&self) -> usize { self.text_bytes / 4 }
    fn vision_tokens(&self) -> usize { self.inline_images * 85 + self.vlm_tiles * 170 }
    fn total_tokens(&self) -> usize { self.schema_tokens() + self.text_tokens() + self.vision_tokens() }
    fn add(&mut self, o: &Self) {
        self.schema_bytes += o.schema_bytes;
        self.text_bytes += o.text_bytes;
        self.inline_images += o.inline_images;
        self.vlm_tiles += o.vlm_tiles;
        self.tool_calls += o.tool_calls;
        self.wall_ms += o.wall_ms;
    }
}

struct Server { child: Child, port: u16, root: PathBuf, stderr: Arc<Mutex<Vec<String>>> }
impl Drop for Server {
    fn drop(&mut self) {
        if std::thread::panicking() { if let Ok(g) = self.stderr.lock() { eprintln!("--- BENCH STDERR ---\n{}", g.join("\n")); } }
        let _ = self.child.kill(); let _ = self.child.wait(); let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn spawn_server(tag: &str) -> Server {
    let root = std::env::temp_dir().join(format!("sp_tok_{tag}_{}_{}", std::process::id(), SRV_SEQ.fetch_add(1, Ordering::Relaxed)));
    let _ = std::fs::remove_dir_all(&root);
    let proj = root.join("project");
    std::fs::create_dir_all(proj.join("assets/recipes")).expect("mkdir");
    for (p, s) in [("style.json", BENCH_STYLE), ("recipes/hero.json", HUMAN_RECIPE), ("recipes/creature.json", CREATURE_RECIPE), ("recipes/prop.json", PROP_RECIPE)] {
        std::fs::write(proj.join("assets").join(p), s).expect("write");
    }
    let at = |s: &str| root.join(s).display().to_string();
    let mut child = Command::new(env!("CARGO_BIN_EXE_specula"))
        .args(["--headless", "--port", "0", "--tools-default", "core", "--settings", &at("settings"), "--captures", &at("captures"), "--worlds", &at("worlds"), "--cache", &at("cache"), "--trace", &at("trace"), "--project"])
        .arg(&proj).current_dir(&root).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().expect("spawn");
    let (stderr, (tx, rx)) = (Arc::new(Mutex::new(Vec::new())), mpsc::channel::<String>());
    let (sink, err) = (stderr.clone(), child.stderr.take().expect("stderr"));
    let mut srv = Server { child, port: 0, root, stderr };
    std::thread::spawn(move || { for l in BufReader::new(err).lines().map_while(Result::ok) { if let Ok(mut g) = sink.lock() { g.push(l.clone()); } let _ = tx.send(l); } });
    let deadline = Instant::now() + Duration::from_secs(90);
    srv.port = loop {
        if let Ok(Some(st)) = srv.child.try_wait() { panic!("engine exited early: {st}"); }
        let rem = deadline.saturating_duration_since(Instant::now());
        assert!(!rem.is_zero(), "timed out waiting for MCP port");
        if let Ok(line) = rx.recv_timeout(rem.min(Duration::from_millis(200))) {
            if let Some(p) = line.find("MCP at http://127.0.0.1:").and_then(|pos| line[pos + 24..].chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse::<u16>().ok()) {
                std::thread::spawn(move || for _ in rx {}); break p;
            }
        }
    };
    srv
}

fn j(s: &str) -> Json { Json::parse(s).expect("valid static json") }

fn call_rec(c: &mut Client, tool: &str, args: Json, schema_per_turn: usize, m: &mut Metrics) -> Json {
    let deadline = Instant::now() + Duration::from_secs(180);
    loop {
        let t0 = Instant::now();
        let (ans, imgs) = c.call_with_images(tool, args.clone()).unwrap_or_else(|e| panic!("{tool}: {e:?}"));
        let dt = t0.elapsed().as_millis();
        let parsed = Json::parse(&ans.text).unwrap_or_else(|e| panic!("{tool} parse: {e}\n{}", ans.text));
        if ans.is_error && parsed.get("error").and_then(Json::as_str) == Some("still_building") && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(100));
            continue;
        }
        assert!(!ans.is_error, "{tool} failed: {}", ans.text);
        m.tool_calls += 1;
        m.schema_bytes += schema_per_turn;
        m.text_bytes += ans.text.len();
        m.inline_images += imgs.len();
        for bytes in &imgs {
            let im = png::decode(bytes).expect("decode inline png");
            m.vlm_tiles += (im.width.div_ceil(512) * im.height.div_ceil(512)) as usize;
        }
        m.wall_ms += dt;
        return parsed;
    }
}

fn list_schema_bytes(c: &mut Client) -> usize {
    Json::obj([("tools", Json::Arr(c.tools().expect("tools/list")))]).to_string().len()
}

fn run_task(port: u16, task: &str, legacy: bool) -> Metrics {
    let mut m = Metrics::default();
    let mut c = Client::new(port, false, Duration::from_secs(180));
    let name = format!("{}_{}", if legacy { "leg" } else { "next" }, task);
    c.connect(&name).expect("connect");
    let s0 = list_schema_bytes(&mut c);
    if legacy {
        call_rec(&mut c, "agent_hello", Json::obj([("name", Json::from(name.as_str())), ("role", Json::from("art_director"))]), s0, &mut m);
        let s1 = list_schema_bytes(&mut c);
        call_rec(&mut c, "tools_catalog", j(r#"{"family":"sight_lab"}"#), s1, &mut m);
        call_rec(&mut c, "tools_activate", j(r#"{"tools":["sight_lab"],"schemas":true}"#), s1, &mut m);
    } else {
        call_rec(&mut c, "agent_hello", Json::obj([("name", Json::from(name.as_str())), ("tools", Json::arr([Json::from("kit:inspect_asset")]))]), s0, &mut m);
    }
    let s_turn = list_schema_bytes(&mut c);
    let mode_kv = |mut obj: Json| -> Json {
        if legacy { obj.set("response_mode", Json::from("full")); obj.set("include_image", Json::Bool(true)); }
        obj
    };
    let (sa, sb, eye, tgt) = match task {
        "human_hero" => ("h_a", "h_b", [0.0, 1.55, 0.95], [0.0, 1.48, 0.0]),
        "creature" => ("c_a", "c_b", [1.6, 0.95, 1.4], [0.0, 0.48, 0.1]),
        _ => ("p_a", "p_b", [1.2, 0.72, 1.25], [0.0, 0.40, 0.0]),
    };
    let check_compact = |resp: &Json, lbl: &str| {
        if !legacy {
            let n = resp.to_string().len();
            assert!(n <= COMPACT_MAX_BYTES, "{lbl} compact exceeded 1.2 KB: {n} B ({resp})");
        }
    };
    match task {
        "human_hero" => {
            check_compact(&call_rec(&mut c, "sight_measure", mode_kv(j(r#"{"mode":"mesh_fairness","target_a":"/hero","opts":{"fairness_mode":"organic","audit_hair_cards":false,"audit_silhouette":true,"silhouette_size":128}}"#)), s_turn, &mut m), "hero_mf");
            check_compact(&call_rec(&mut c, "sight_measure", mode_kv(j(r#"{"mode":"hand_proportions","target_a":"/hero","opts":{"side":"l","is_gripped":false}}"#)), s_turn, &mut m), "hero_hp");
            let sp = call_rec(&mut c, "sight_measure", mode_kv(j(r#"{"mode":"spec_check","target_a":"/hero","opts":{"tile_size":192,"sheet":{"name":"h","rules":[{"id":"H","kind":"axis_span_mm","target":"part:body","axis":"y","target_mm":1800,"tol_mm":60}]}}}"#)), s_turn, &mut m);
            check_compact(&sp, "hero_spec");
            let zb = call_rec(&mut c, "sight_aov", mode_kv(j(r#"{"preset":"zebra_curvature","width":256,"height":256,"opts":{"camera_focus":{"entity":"/hero","azimuth_deg":10,"elevation_deg":5,"fill":0.72}}}"#)), s_turn, &mut m);
            check_compact(&zb, "hero_zebra");
            if !legacy { assert!(Path::new(zb.get("image_path").and_then(Json::as_str).expect("zebra image_path")).is_file()); }
        }
        "creature" => {
            check_compact(&call_rec(&mut c, "sight_measure", mode_kv(j(r#"{"mode":"mesh_fairness","target_a":"/creature","opts":{"fairness_mode":"organic","audit_hair_cards":false,"audit_silhouette":true,"silhouette_size":128}}"#)), s_turn, &mut m), "cre_mf");
            check_compact(&call_rec(&mut c, "sight_measure", mode_kv(j(r#"{"mode":"contact_graph","opts":{"targets":["/creature","/floor"],"ground_y":0.0}}"#)), s_turn, &mut m), "cre_cg");
            check_compact(&call_rec(&mut c, "sight_contour", mode_kv(j(r#"{"path":"/creature","mode":"organic","size":256}"#)), s_turn, &mut m), "cre_ctr");
            check_compact(&call_rec(&mut c, "sight_aov", mode_kv(j(r#"{"width":256,"height":256,"eye":[1.6,0.95,1.4],"target":[0,0.48,0.1],"channels":["pbr","geo_normals","orm"]}"#)), s_turn, &mut m), "cre_aov");
        }
        _ => {
            check_compact(&call_rec(&mut c, "sight_measure", mode_kv(j(r#"{"mode":"mesh_fairness","target_a":"/prop","opts":{"fairness_mode":"hard_surface","audit_hair_cards":false}}"#)), s_turn, &mut m), "prop_mf");
            check_compact(&call_rec(&mut c, "sight_contour", mode_kv(j(r#"{"path":"/prop","mode":"hard_surface","size":256}"#)), s_turn, &mut m), "prop_ctr");
            check_compact(&call_rec(&mut c, "sight_lod_diff", mode_kv(j(r#"{"path":"/prop","size":256}"#)), s_turn, &mut m), "prop_lod");
            check_compact(&call_rec(&mut c, "sight_aov", mode_kv(j(r#"{"preset":"lighting_sweep","width":192,"height":192,"eye":[1.2,0.72,1.25],"target":[0,0.4,0]}"#)), s_turn, &mut m), "prop_sweep");
        }
    }
    let open = |sname: &str, ex: f64| mode_kv(Json::obj([
        ("action", Json::from("open")), ("name", Json::from(sname)), ("width", Json::from(256)), ("height", Json::from(256)),
        ("eye", Json::arr([Json::from(eye[0] + ex), Json::from(eye[1]), Json::from(eye[2])])),
        ("target", Json::arr(tgt.map(Json::from))),
        ("channels", Json::arr(["pbr", "geo_normals", "orm"].map(Json::from))),
        ("opts", Json::obj([("refresh", Json::Bool(true))])),
    ]));
    call_rec(&mut c, "sight_stream", open(sa, 0.0), s_turn, &mut m);
    call_rec(&mut c, "sight_stream", open(sb, 0.06), s_turn, &mut m);
    check_compact(&call_rec(&mut c, "sight_stream", mode_kv(Json::obj([("action", Json::from("auto_audit")), ("name", Json::from(sb)), ("preset", Json::from("general"))])), s_turn, &mut m), "auto_audit");
    let diff_args = if legacy {
        Json::obj([("action", Json::from("diff")), ("stream_a", Json::from(sa)), ("stream_b", Json::from(sb)), ("layout", Json::from("strip_3x1")), ("only_changed_metrics", Json::Bool(false)), ("response_mode", Json::from("full")), ("include_image", Json::Bool(true))])
    } else {
        Json::obj([("action", Json::from("diff")), ("opts", Json::obj([("stream_a", Json::from(sa)), ("stream_b", Json::from(sb)), ("layout", Json::from("grid_2x2")), ("tile_size", Json::from(256)), ("only_changed_metrics", Json::Bool(true))]))])
    };
    let diff = call_rec(&mut c, "sight_stream", diff_args, s_turn, &mut m);
    check_compact(&diff, "diff");
    if !legacy {
        let p = diff.get("image_path").and_then(Json::as_str).expect("diff image_path");
        let im = png::decode(&std::fs::read(p).expect("read 512x512 diff")).expect("decode diff");
        assert_eq!((im.width, im.height), (512, 512), "Sight Next diff PNG must be exact 512x512 (1 VLM tile)");
        assert_eq!(m.inline_images, 0, "compact default must emit 0 inline images");
    }
    call_rec(&mut c, "sight_stream", Json::obj([("action", Json::from("close")), ("name", Json::from(sa))]), s_turn, &mut m);
    call_rec(&mut c, "sight_stream", Json::obj([("action", Json::from("close")), ("name", Json::from(sb))]), s_turn, &mut m);
    c.close();
    m
}

#[test]
fn schema_slimming_and_compact_budget_contracts() {
    let defs = sight_lab_defs();
    assert_eq!(defs.len(), 9);
    let mut total_props = 0usize;
    let mut schema_bytes = 0usize;
    for d in &defs {
        let props = d.input_schema.get("properties").and_then(Json::as_object).expect("props");
        assert!(props.len() <= 14, "{} has {} top-level props (> 14)", d.name, props.len());
        total_props += props.len();
        schema_bytes += d.input_schema.to_string().len();
    }
    assert!(total_props <= 90, "total top-level props across 9 sight_lab tools dropped sharply (got {total_props}, was 170+)");
    let big = Json::obj([("entity", Json::from("/hero")), ("passed", Json::Bool(false)), ("failures", Json::arr((0..12).map(|i| Json::from(format!("failure_{i}_verbose_msg")))))]);
    let tri = shape_sight_output("sight_measure", big.clone(), None, None, SightOutputOpts { response_mode: Some(SightResponseMode::Triage), include_image: None }.resolve(false));
    let cmp = shape_sight_output("sight_measure", big, None, None, SightOutputOpts::default().resolve(false));
    assert!(tri.content.len() == 1 && cmp.content.len() == 1);
    if let specula_protocol::Content::Text(ref t) = tri.content[0] { assert!(t.len() <= TRIAGE_MAX_BYTES); }
    if let specula_protocol::Content::Text(ref t) = cmp.content[0] { assert!(t.len() <= COMPACT_MAX_BYTES); }
    println!("SCHEMA_SLIM: 9 sight_lab tools total_top_props={total_props} schema_bytes={schema_bytes}");
}

#[test]
fn cold_mcp_asset_craft_token_benchmark_3_tasks() {
    if !specula_gpu::is_available() { eprintln!("SKIPPED cold_mcp_asset_craft_token_benchmark_3_tasks: Vulkan unavailable"); return; }
    let srv = spawn_server("bench3");
    let mut setup = Client::new(srv.port, true, Duration::from_secs(180));
    setup.connect("bench_setup").expect("setup");
    setup.call("agent_hello", j(r#"{"name":"setup","role":"lead"}"#)).expect("hello");
    setup.call("time_control", j(r#"{"action":"pause"}"#)).expect("pause");
    setup.call("world_env", j(r#"{"sun_direction":[-0.5,0.7,0.5],"shadow":{"enabled":true}}"#)).expect("env");
    for r in ["recipes/hero.json", "recipes/creature.json", "recipes/prop.json"] {
        assert!(!setup.call("model_build", Json::obj([("recipe", Json::from(r))])).expect("build").is_error);
    }
    for s in [
        r##"{"name":"floor","shape":"quad","position":[0,0,0],"scale":[12,1,12],"color":"#50555c"}"##,
        r#"{"name":"hero","shape":"model","recipe":"recipes/hero.json","position":[0,0,0]}"#,
        r#"{"name":"creature","shape":"model","recipe":"recipes/creature.json","position":[0,0,0]}"#,
        r#"{"name":"prop","shape":"model","recipe":"recipes/prop.json","position":[0,0,0]}"#,
    ] { assert!(!setup.call("world_spawn", j(s)).expect("spawn").is_error); }

    let (mut base_tot, mut next_tot) = (Metrics::default(), Metrics::default());
    for (task, visible) in [("human_hero", "/hero"), ("creature", "/creature"), ("hard_surface_prop", "/prop")] {
        for p in ["/hero", "/creature", "/prop"] {
            let _ = setup.call("world_set", Json::obj([("path", Json::from(p)), ("visible", Json::Bool(p == visible))]));
        }
        let b = run_task(srv.port, task, true);
        let n = run_task(srv.port, task, false);
        let red = 100.0 * (1.0 - n.total_tokens() as f64 / b.total_tokens().max(1) as f64);
        println!("TASK {:18} | BASE tok={:6} (sch={} txt={} vis={} img={} tiles={} calls={} {}ms) | NEXT tok={:5} (sch={} txt={} vis={} img={} tiles={} calls={} {}ms) | CUT={:.1}%",
            task, b.total_tokens(), b.schema_tokens(), b.text_tokens(), b.vision_tokens(), b.inline_images, b.vlm_tiles, b.tool_calls, b.wall_ms,
            n.total_tokens(), n.schema_tokens(), n.text_tokens(), n.vision_tokens(), n.inline_images, n.vlm_tiles, n.tool_calls, n.wall_ms, red);
        base_tot.add(&b);
        next_tot.add(&n);
    }
    let combined_cut = 100.0 * (1.0 - next_tot.total_tokens() as f64 / base_tot.total_tokens().max(1) as f64);
    println!("COMBINED 3-TASK       | BASE tok={:6} (sch={} txt={} vis={} img={} tiles={} calls={} {}ms) | NEXT tok={:5} (sch={} txt={} vis={} img={} tiles={} calls={} {}ms) | NET_CUT={:.1}%",
        base_tot.total_tokens(), base_tot.schema_tokens(), base_tot.text_tokens(), base_tot.vision_tokens(), base_tot.inline_images, base_tot.vlm_tiles, base_tot.tool_calls, base_tot.wall_ms,
        next_tot.total_tokens(), next_tot.schema_tokens(), next_tot.text_tokens(), next_tot.vision_tokens(), next_tot.inline_images, next_tot.vlm_tiles, next_tot.tool_calls, next_tot.wall_ms, combined_cut);
    assert!(combined_cut >= 65.0, "expected >= 65% combined token reduction, got {combined_cut:.1}%");
    setup.close();
}
