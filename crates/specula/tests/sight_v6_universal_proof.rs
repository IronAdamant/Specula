#![cfg(feature = "agent")]
#![forbid(unsafe_code)]

//! Wave 5A Universal Cross-Domain Proof Suite for Sight v6 (`S6-1..S6-8`).
//! Proves all 8 Sight v6 capabilities end-to-end through the real `Engine` MCP dispatch
//! across 4 distinct domains: Vehicle/Tech, Foliage on 20 deg Slope, Mineral/Architecture, and Homo.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use specula::launch_client::Client;
use specula_core::{png, Json};

static GPU_LOCK: Mutex<()> = Mutex::new(());

const STYLE_JSON: &str = r##"{"style":"v6_universal","materials":{
  "rover_hull":{"color":"#4b647d","roughness":0.42,"metallic":0.35,"specular":0.55},
  "rover_tire":{"color":"#23262b","roughness":0.86,"specular":0.16},
  "rover_sensor":{"color":"#c9863a","roughness":0.32,"metallic":0.62,"specular":0.68},
  "tree_bark":{"color":"#4e3928","roughness":0.88,"specular":0.10},
  "foliage_leaf":{"color":"#356f2c","roughness":0.72,"specular":0.14},
  "cut_stone":{"color":"#7f7a72","roughness":0.82,"specular":0.16},
  "crystal_mineral":{"color":"#4ca8c4","roughness":0.24,"metallic":0.12,"specular":0.78},
  "skin_warrior":{"color":"#b3907c","roughness":0.98,"specular":0.16,"micro_detail":{"preset":"skin","size":64,"seed":29},"skin":{"preset":"fitzpatrick_3","scatter_strength":0.45,"dual_spec_lobe":0.10}}
}}"##;

const ROVER_RECIPE: &str = r##"{"recipe":1,"name":"v6_rover","lods":[0.55,0.25],"parts":[
  {"name":"hull","material":"rover_hull","shape":{"op":"box","size":[0.96,0.36,1.40],"bevel":0.04},"ops":[{"op":"move","by":[0,0.22,0]}]},
  {"name":"turret","material":"rover_sensor","shape":{"op":"sphere","radius":0.22,"subdivisions":3},"ops":[{"op":"move","by":[0,0.58,0.18]}]},
  {"name":"dish","material":"rover_sensor","shape":{"op":"cylinder","radius":0.18,"radius_top":0.12,"height":0.14,"sides":24,"bevel":0.01},"ops":[{"op":"move","by":[0,0.58,-0.38]}]},
  {"name":"tread_fl","material":"rover_tire","shape":{"op":"box","size":[0.20,0.24,0.44]},"ops":[{"op":"move","by":[-0.48,0.0,0.48]}]},
  {"name":"tread_fr","material":"rover_tire","shape":{"op":"box","size":[0.20,0.24,0.44]},"ops":[{"op":"move","by":[0.48,0.0,0.48]}]},
  {"name":"tread_rl","material":"rover_tire","shape":{"op":"box","size":[0.20,0.24,0.44]},"ops":[{"op":"move","by":[-0.48,0.0,-0.48]}]},
  {"name":"tread_rr","material":"rover_tire","shape":{"op":"box","size":[0.20,0.24,0.44]},"ops":[{"op":"move","by":[0.48,0.0,-0.48]}]}
]}"##;

const TREE_RECIPE: &str = r##"{"recipe":1,"name":"v6_tree","lods":[0.55],"wind":{"amount":0.05,"height":2.4},"textures":{"leaf_card":{"texgraph":1,"name":"leaf_card","size":64,"seed":7,"nodes":{"blob":{"op":"noise","kind":"fbm","scale":4,"octaves":2,"seed":7},"mask":{"op":"levels","in":"blob","in_range":[0.20,0.42],"out_range":[0.0,1.0]}},"outputs":{"base_color":{"color":"#356f2c"},"opacity":"mask","alpha_cutoff":0.5,"roughness":0.72,"metallic":0}}},"parts":[
  {"name":"canopy","material":"foliage_leaf","texture":"leaf_card","uv_scale":0.45,"generate":{"op":"tree","height":2.6,"dbh":0.22,"crown_depth":1.5,"crown_radius":0.95,"crown":"ellipsoid","lean":0.0,"spread":0.15,"flare":0.18,"flare_height":0.35,"orders":[{"count":8,"angle":52,"length":0.9,"aim":75,"pull":0.2},{"count":24,"angle":42,"length":0.55,"aim":80,"pull":0.15}],"leaves":{"cards":180,"size":0.34},"materials":{"bark":"tree_bark","leaf":"foliage_leaf"}}}
]}"##;

const ARCH_RECIPE: &str = r##"{"recipe":1,"name":"v6_arch_mineral","lods":[],"textures":{"stone_tex":{"texgraph":1,"name":"stone_tex","size":128,"seed":11,"nodes":{"n":{"op":"noise","kind":"fbm","scale":6,"octaves":3,"seed":11},"c":{"op":"blend","a":{"color":"#6a655e"},"b":{"color":"#928c82"},"mode":"mix","mask":"n"},"r":{"op":"levels","in":"n","out_range":[0.62,0.88]}},"outputs":{"base_color":"c","height":"n","normal_strength":1.2,"roughness":"r","metallic":0,"ao":{"radius":2,"strength":0.18}}}},"parts":[
  {"name":"pillar_l","material":"cut_stone","texture":"stone_tex","shape":{"op":"box","size":[0.34,1.35,0.34]},"ops":[{"op":"move","by":[-0.58,0.0,0.0]}]},
  {"name":"pillar_r","material":"cut_stone","texture":"stone_tex","shape":{"op":"box","size":[0.34,1.35,0.34]},"ops":[{"op":"move","by":[0.58,0.0,0.0]}]},
  {"name":"lintel","material":"cut_stone","texture":"stone_tex","shape":{"op":"box","size":[1.56,0.28,0.38]},"ops":[{"op":"move","by":[0.0,1.35,0.0]}]},
  {"name":"crystal_main","material":"crystal_mineral","shape":{"op":"cylinder","radius":0.22,"radius_top":0.02,"height":1.05,"sides":6},"ops":[{"op":"move","by":[0.0,0.0,0.05]}]},
  {"name":"crystal_shard","material":"crystal_mineral","shape":{"op":"cone","radius":0.15,"height":0.72,"sides":5},"ops":[{"op":"rotate","deg":[0,0,-22]},{"op":"move","by":[0.20,0.0,0.08]}]}
]}"##;

const HOMO_RECIPE: &str = r##"{"recipe":1,"name":"v6_homo","lods":[],
  "rig":{"homo":{"sex":"male","stature":1.80,"build":-0.15,"age":24,"expressions_full":true,"hands":true}},
  "parts":[{"name":"body","material":"skin_warrior","shape":{"op":"homo_body","sex":"male","stature":1.80,"build":-0.15,"age":24,"subdiv":1,"head_detail":true,"muscle":0.6,"expressions_full":true,"hands":true,"colors":{"skin":"#b3907c","lip":"#916658","iris":"#3c2616"},"surface_tier":"atlas","atlas_size":512}}]
}"##;

struct Server { child: Child, port: u16, root: PathBuf, stderr: Arc<Mutex<Vec<String>>> }

impl Drop for Server {
    fn drop(&mut self) {
        if std::thread::panicking() {
            if let Ok(g) = self.stderr.lock() { eprintln!("--- ENGINE STDERR ---\n{}", g.join("\n")); }
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn spawn_server(tag: &str, recipes: &[(&str, &str)]) -> Server {
    let root = std::env::temp_dir().join(format!("specula_v6_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let proj = root.join("project");
    std::fs::create_dir_all(proj.join("assets/recipes")).expect("mkdir recipes");
    std::fs::write(proj.join("assets/style.json"), STYLE_JSON).expect("write style");
    for &(name, src) in recipes { std::fs::write(proj.join(format!("assets/recipes/{name}")), src).expect("write recipe"); }
    let at = |n: &str| root.join(n).display().to_string();
    let mut child = Command::new(env!("CARGO_BIN_EXE_specula"))
        .args([
            "--headless", "--port", "0", "--tools-default", "core", "--response-format", "detailed", "--reviewer", "sk1",
            "--settings", &at("settings"), "--captures", &at("captures"), "--worlds", &at("worlds"),
            "--cache", &at("cache"), "--trace", &at("trace"), "--project",
        ])
        .arg(&proj).current_dir(&root).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped())
        .spawn().expect("spawn specula");
    let stderr = Arc::new(Mutex::new(Vec::new()));
    let (tx, rx) = mpsc::channel::<String>();
    let (sink, err) = (stderr.clone(), child.stderr.take().expect("stderr"));
    std::thread::spawn(move || {
        for line in BufReader::new(err).lines().map_while(Result::ok) {
            if let Ok(mut g) = sink.lock() { g.push(line.clone()); }
            let _ = tx.send(line);
        }
    });
    let deadline = Instant::now() + Duration::from_secs(90);
    let port = loop {
        if let Ok(Some(st)) = child.try_wait() { panic!("engine exited early: {st}"); }
        let rem = deadline.saturating_duration_since(Instant::now());
        assert!(!rem.is_zero(), "timed out waiting for MCP port");
        if let Ok(line) = rx.recv_timeout(rem.min(Duration::from_millis(200))) {
            if let Some(pos) = line.find("MCP at http://127.0.0.1:") {
                if let Ok(p) = line[pos + 24..].chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse::<u16>() {
                    std::thread::spawn(move || for _ in rx {});
                    break p;
                }
            }
        }
    };
    Server { child, port, root, stderr }
}

fn j(s: &str) -> Json { Json::parse(s).expect("valid static JSON") }
fn v3(p: [f64; 3]) -> Json { Json::arr(p.map(Json::from)) }

fn call_ok(c: &mut Client, tool: &str, args: Json) -> Json {
    let deadline = Instant::now() + Duration::from_secs(180);
    loop {
        let r = c.call(tool, args.clone()).unwrap_or_else(|e| panic!("{tool}: {e:?}"));
        let parsed = Json::parse(&r.text).unwrap_or_else(|e| panic!("{tool} parse: {e}\n{}", r.text));
        if r.is_error
            && parsed.get("error").and_then(Json::as_str) == Some("still_building")
            && Instant::now() < deadline
        {
            std::thread::sleep(Duration::from_millis(250));
            continue;
        }
        assert!(!r.is_error, "{tool} error: {}", r.text);
        return parsed;
    }
}

fn connect_agent(port: u16, name: &str, role: &str, activate: &[&str]) -> Client {
    let mut c = Client::new(port, false, Duration::from_secs(180));
    c.connect(name).expect("connect");
    call_ok(&mut c, "agent_hello", Json::obj([("name", Json::from(name)), ("role", Json::from(role))]));
    if !activate.is_empty() {
        call_ok(&mut c, "tools_activate", Json::obj([("tools", Json::arr(activate.iter().map(|&t| Json::from(t)))), ("schemas", Json::Bool(false))]));
    }
    c
}

fn world_state_hash(c: &mut Client) -> String {
    call_ok(c, "engine_info", j(r#"{"response_format":"detailed"}"#))
        .get("world").and_then(|w| w.get("state_hash")).and_then(Json::as_str).expect("state_hash").to_owned()
}

fn assert_zero_gpu_validation(c: &mut Client) {
    let val = call_ok(c, "trace_incidents", j(r#"{"code":"gpu.validation"}"#));
    assert_eq!(val.get("matched").and_then(Json::as_u64), Some(0), "Vulkan validation errors: {val}");
}

fn decode_saved_png(resp: &Json, label: &str) -> png::Image {
    let path = resp.get("image").and_then(|i| i.get("path")).and_then(Json::as_str)
        .unwrap_or_else(|| panic!("{label}: missing image.path in {resp}"));
    assert!(Path::new(path).is_file(), "{label}: PNG not found at {path}");
    let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{label}: read {path}: {e}"));
    let img = png::decode(&bytes).unwrap_or_else(|e| panic!("{label}: decode PNG {path}: {e:?}"));
    assert!(img.width > 0 && img.height > 0 && !img.rgba.is_empty(), "{label}: empty PNG");
    img
}

#[allow(clippy::too_many_arguments)]
fn open_stream(c: &mut Client, name: &str, size: [u32; 2], eye: [f64; 3], tgt: [f64; 3], fov: f64, chs: &[&str], share_with: &[&str]) -> Json {
    let mut fields = vec![
        ("action", Json::from("open")), ("name", Json::from(name)), ("refresh", Json::Bool(true)),
        ("width", Json::from(size[0])), ("height", Json::from(size[1])), ("fov_y_deg", Json::from(fov)),
        ("eye", v3(eye)), ("target", v3(tgt)), ("channels", Json::arr(chs.iter().map(|&s| Json::from(s)))),
    ];
    if !share_with.is_empty() { fields.push(("share_with", Json::arr(share_with.iter().map(|&s| Json::from(s))))); }
    call_ok(c, "sight_stream", Json::obj(fields))
}

#[test]
fn domain1_vehicle_tech_contact_spec_lighting_temporal_lod() {
    if !specula_gpu::is_available() { eprintln!("SKIPPED domain1: no Vulkan GPU"); return; }
    let _guard = GPU_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let srv = spawn_server("d1_rover", &[("rover.json", ROVER_RECIPE)]);
    let mut c = connect_agent(srv.port, "sk1", "sight_skeptic", &["trace"]);

    call_ok(&mut c, "world_env", j(r#"{"sun_direction":[-0.4,-0.8,-0.5],"shadow":{"enabled":true}}"#));
    let built = call_ok(&mut c, "model_build", j(r#"{"recipe":"recipes/rover.json"}"#));
    let lod_count = built.get("lods").and_then(Json::as_array).map_or(0, |a| a.len());
    assert!(lod_count >= 2, "rover must build >= 2 LODs, got {lod_count}: {built}");
    call_ok(&mut c, "world_spawn", j(r##"{"name":"floor","shape":"quad","position":[0,0,0],"scale":[8,1,8],"color":"#555a60"}"##));
    call_ok(&mut c, "world_spawn", j(r#"{"name":"rover","shape":"model","recipe":"recipes/rover.json","position":[0,0,0]}"#));

    // S6-4: contact_graph between rover treads, primitive Shape::Quad floor, and ground_y=0.
    let cg_req = j(r#"{"mode":"contact_graph","targets":["/rover","/floor"],"ground_y":0.0,"expected_contacts":[
        {"part_a":"rover_tire","part_b":"/floor","min_contact_pct":90.0,"max_gap_mm":1.0,"max_pen_mm":0.5},
        {"part_a":"rover_tire","part_b":"__ground__","min_contact_pct":90.0,"max_gap_mm":1.0,"max_pen_mm":0.5,"max_support_tilt_deg":2.0}
    ]}"#);
    let cg_ok = call_ok(&mut c, "sight_measure", cg_req.clone());
    assert_eq!(cg_ok.get("passed").and_then(Json::as_bool), Some(true), "seated rover failed: {cg_ok}");
    let g_pair = cg_ok.get("contact_graph").and_then(|g| g.get("pairs")).and_then(Json::as_array).unwrap().iter()
        .find(|p| p.get("part_a").and_then(Json::as_str) == Some("rover_tire") && p.get("part_b").and_then(Json::as_str) == Some("__ground__")).expect("ground pair");
    let tilt = g_pair.get("support_tilt_deg").and_then(Json::as_f64).expect("support_tilt_deg");
    assert!(tilt <= 2.0, "rover support_tilt_deg={tilt} > 2.0");

    call_ok(&mut c, "world_set", j(r#"{"name":"rover","position":[0,0.04,0]}"#));
    let cg_hover = call_ok(&mut c, "sight_measure", cg_req);
    assert_eq!(cg_hover.get("passed").and_then(Json::as_bool), Some(false), "lifted rover must fail: {cg_hover}");
    let h_pins = cg_hover.get("contact_graph").and_then(|g| g.get("pins")).and_then(Json::as_array).expect("pins");
    assert!(h_pins.iter().any(|p| p.get("defect_class").and_then(Json::as_str) == Some("contact_hover")), "need contact_hover pin: {cg_hover}");
    call_ok(&mut c, "world_set", j(r#"{"name":"rover","position":[0,0,0]}"#));

    // S6-5: spec_check wheelbase, track width, height, hull clearance + 3-view blueprint PNG.
    let spec = call_ok(&mut c, "sight_measure", j(r#"{"mode":"spec_check","target_a":"/rover","tile_size":256,"sheet":{"name":"rover_v1","rules":[
        {"id":"WB","kind":"axis_span_mm","target":"part:rover_tire","axis":"z","target_mm":1400.0,"tol_mm":15.0},
        {"id":"TRK","kind":"axis_span_mm","target":"part:rover_tire","axis":"x","target_mm":1160.0,"tol_mm":15.0},
        {"id":"HT","kind":"axis_span_mm","target":"part:body","axis":"y","target_mm":1020.0,"tol_mm":20.0},
        {"id":"CLR","kind":"surface_gap_mm","a":"part:rover_hull","b":"point:0,0,0","min_mm":200.0,"max_mm":240.0}
    ]}}"#));
    assert_eq!(spec.get("passed").and_then(Json::as_bool), Some(true), "rover spec_check failed: {spec}");
    let bp = decode_saved_png(&spec, "rover_blueprint");
    assert_eq!((bp.width, bp.height), (256 * 3, 256 + 22));

    // S6-6: lighting_sweep (3 camera-basis lights, all exposed, honest lit ridge check, 3x1 PNG, zero World env mutation).
    let hash_pre = world_state_hash(&mut c);
    let sweep = call_ok(&mut c, "sight_aov", j(r#"{"preset":"lighting_sweep","width":192,"height":192,"eye":[2.1,1.25,2.3],"target":[0,0.45,0],"fov_y_deg":38}"#));
    let cons = sweep.get("cross_light_consistency").expect("cross_light_consistency");
    assert_eq!(cons.get("all_lights_exposed").and_then(Json::as_bool), Some(true), "sweep exposed: {sweep}");
    assert_eq!(cons.get("lit_ridge_clean").and_then(Json::as_bool), Some(true), "clean rover lit ridges must pass: {sweep}");
    assert_eq!(sweep.get("passed").and_then(Json::as_bool), Some(true), "clean rover lighting_sweep must pass: {sweep}");
    assert!(sweep.get("failures").and_then(Json::as_array).is_some_and(|a| a.is_empty()), "sweep must have empty failures: {sweep}");
    for k in ["front_key", "grazing_rim", "overhead_noon"] {
        assert!(sweep.get(k).and_then(|l| l.get("foreground_px")).and_then(Json::as_u64).unwrap_or(0) > 100, "{k} empty: {sweep}");
        assert!(sweep.get(k).and_then(|l| l.get("lit_shelf_grad_p95")).and_then(Json::as_f64).is_some(), "{k} missing lit_shelf_grad_p95: {sweep}");
    }
    let sw_img = decode_saved_png(&sweep, "rover_lighting_sweep");
    assert_eq!((sw_img.width, sw_img.height), (192 * 3 + 4, 192));
    assert_eq!(world_state_hash(&mut c), hash_pre, "lighting_sweep must not mutate World env");

    // S6-7: sight_temporal orbit AND multi-LOD lod_sweep (unique_lods_rendered >= 2).
    let orb = call_ok(&mut c, "sight_temporal", j(r#"{"mode":"orbit","frames":4,"orbit_deg":18,"width":192,"height":192,"eye":[2.1,1.25,2.3],"target":[0,0.45,0],"fov_y_deg":38}"#));
    assert_eq!(orb.get("passed").and_then(Json::as_bool), Some(true), "rover orbit failed: {orb}");
    let orb_rep = orb.get("report").expect("orbit report");
    assert!(orb_rep.get("matched_samples").and_then(Json::as_u64).unwrap_or(0) > 500);
    decode_saved_png(&orb, "rover_orbit");

    let lod = call_ok(&mut c, "sight_temporal", j(r#"{"mode":"lod_sweep","frames":4,"width":192,"height":192,"eye":[2.1,1.25,2.3],"target":[0,0.45,0],"fov_y_deg":38}"#));
    let lod_rep = lod.get("report").expect("lod_sweep report");
    let unique_lods = lod_rep.get("unique_lods_rendered").and_then(Json::as_u64).unwrap_or(0);
    assert!(unique_lods >= 2, "lod_sweep must render >= 2 real LODs, got {unique_lods}: {lod}");
    assert_eq!(lod.get("passed").and_then(Json::as_bool), Some(true), "rover lod_sweep failed: {lod}");
    decode_saved_png(&lod, "rover_lod_sweep");

    println!("DOMAIN1 rover: lods={lod_count} unique_lods={unique_lods} tilt={tilt:.2}deg contact_pct={:?} spec=4/4 orbit_matched={} lod_iou_drop={:?}",
        g_pair.get("contact_area_pct"), orb_rep.get("matched_samples").and_then(Json::as_u64).unwrap_or(0), lod_rep.get("max_silhouette_iou_drop"));
    assert_zero_gpu_validation(&mut c);
    c.close();
}

#[test]
fn domain2_foliage_tree_sloped_fringe_contact_motion() {
    if !specula_gpu::is_available() { eprintln!("SKIPPED domain2: no Vulkan GPU"); return; }
    let _guard = GPU_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let srv = spawn_server("d2_tree", &[("tree.json", TREE_RECIPE)]);
    let mut c = connect_agent(srv.port, "sk1", "sight_skeptic", &["trace"]);

    let slope_rad = 20.0f64.to_radians();
    let slope_n = [-slope_rad.sin(), slope_rad.cos(), 0.0];
    call_ok(&mut c, "world_env", j(r#"{"sun_direction":[-0.35,-0.82,-0.45],"shadow":{"enabled":true},"wind":{"direction":[1,0,0],"strength":0.8,"frequency":0.8}}"#));
    call_ok(&mut c, "model_build", j(r#"{"recipe":"recipes/tree.json"}"#));
    call_ok(&mut c, "world_spawn", j(r##"{"name":"slope","shape":"quad","position":[0,0,0],"rotation_deg":[0,0,20],"scale":[8,1,8],"color":"#5a5244"}"##));
    call_ok(&mut c, "world_spawn", j(r#"{"name":"tree","shape":"model","recipe":"recipes/tree.json","position":[0,0,0],"rotation_deg":[0,0,20]}"#));

    // S6-1: translucent_fringe auto_audit on alpha-cutout foliage canopy.
    open_stream(&mut c, "tree_canopy", [256, 256], [0.0, 1.85, 3.6], [-0.55, 1.55, 0.0], 42.0, &["pbr", "albedo", "albedo_no_alpha"], &[]);
    let fringe = call_ok(&mut c, "sight_stream", j(r#"{"action":"auto_audit","name":"tree_canopy","preset":"translucent_fringe","auto_pin":true}"#));
    let fm = fringe.get("metrics").expect("fringe metrics");
    let tgt_px = fm.get("target_px").and_then(Json::as_u64).unwrap_or(0);
    assert!(tgt_px > 200, "foliage canopy target_px too small: {fringe}");
    assert!(!fm.get("target_draw_ids").and_then(Json::as_array).is_none_or(|a| a.is_empty()));
    assert!(!fm.get("host_draw_ids").and_then(Json::as_array).is_none_or(|a| a.is_empty()));
    assert!(fm.get("ascii_heatmap").and_then(Json::as_str).is_some_and(|s| !s.is_empty()));
    call_ok(&mut c, "sight_stream", j(r#"{"action":"close","name":"tree_canopy"}"#));

    // S6-4: contact_graph on 20 deg sloped terrain (aligned trunk passes, upright trunk fails support_tilt).
    let mut slope_cg = j(r#"{"mode":"contact_graph","targets":["/tree","/slope"],"ground_y":0.0,"expected_contacts":[
        {"part_a":"tree_bark","part_b":"__ground__","min_contact_pct":50.0,"max_gap_mm":3.0,"max_pen_mm":1.0,"max_support_tilt_deg":2.5}
    ]}"#);
    slope_cg.set("ground_normal", v3(slope_n));
    let aligned = call_ok(&mut c, "sight_measure", slope_cg.clone());
    assert_eq!(aligned.get("passed").and_then(Json::as_bool), Some(true), "aligned trunk must pass: {aligned}");
    call_ok(&mut c, "world_set", j(r#"{"name":"tree","rotation_deg":[0,0,0]}"#));
    let tilted = call_ok(&mut c, "sight_measure", slope_cg);
    assert_eq!(tilted.get("passed").and_then(Json::as_bool), Some(false), "tilted trunk must fail support_tilt: {tilted}");
    let t_pins = tilted.get("contact_graph").and_then(|g| g.get("pins")).and_then(Json::as_array).expect("pins");
    assert!(t_pins.iter().any(|p| p.get("defect_class").and_then(Json::as_str) == Some("support_tilt")), "expected support_tilt pin: {tilted}");
    call_ok(&mut c, "world_set", j(r#"{"name":"tree","rotation_deg":[0,0,20]}"#));

    // S6-7: sight_temporal mode="motion" stepping time_s 0.0..0.6 s with zero World mutation.
    let hash_pre = world_state_hash(&mut c);
    let mot = call_ok(&mut c, "sight_temporal", j(r#"{"mode":"motion","target_entity":"/tree","frames":4,"time_s":0.0,"duration_s":0.6,"width":192,"height":192,"eye":[0,1.7,4.2],"target":[-0.45,1.35,0],"fov_y_deg":42}"#));
    assert_eq!(mot.get("passed").and_then(Json::as_bool), Some(true), "tree motion failed: {mot}");
    let mrep = mot.get("report").expect("motion report");
    assert_eq!(mrep.get("teleport_count").and_then(Json::as_u64), Some(0));
    decode_saved_png(&mot, "tree_motion");
    assert_eq!(world_state_hash(&mut c), hash_pre, "sight_temporal motion must not mutate World");

    println!("DOMAIN2 tree_20deg: fringe_target_px={tgt_px} speckle={:?} aligned_pass=true tilted_pin=support_tilt motion_static_samples={:?}",
        fm.get("edge_speckle_px"), mrep.get("static_sample_count"));
    assert_zero_gpu_validation(&mut c);
    c.close();
}

#[test]
fn domain3_mineral_archway_silhouette_stripe_consensus_diff() {
    if !specula_gpu::is_available() { eprintln!("SKIPPED domain3: no Vulkan GPU"); return; }
    let _guard = GPU_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let srv = spawn_server("d3_arch", &[("arch.json", ARCH_RECIPE)]);
    let mut b1 = connect_agent(srv.port, "b1", "builder", &["sight_lab", "trace"]);
    let mut ally = connect_agent(srv.port, "ally", "builder", &["sight_lab"]);
    let mut rev = connect_agent(srv.port, "sk1", "reviewer", &["sight_lab"]);

    call_ok(&mut b1, "world_env", j(r#"{"sun_direction":[-0.3,-0.8,-0.5],"shadow":{"enabled":true}}"#));
    call_ok(&mut b1, "model_build", j(r#"{"recipe":"recipes/arch.json"}"#));
    call_ok(&mut b1, "world_spawn", j(r#"{"name":"arch","shape":"model","recipe":"recipes/arch.json","position":[0,0,0]}"#));

    open_stream(&mut b1, "arch_s1", [256, 256], [0.0, 0.95, 3.1], [0.0, 0.85, 0.0], 42.0, &["pbr", "geo_normals", "normals", "orm", "albedo"], &["ally"]);

    // S6-8 collaborator access + S6-2 silhouette_smoothness + S6-6 stripe_audit.
    assert!(call_ok(&mut ally, "sight_stream", j(r#"{"action":"sync","name":"arch_s1","channels":["ascii","numbers"]}"#)).get("ascii").is_some());
    let ag_pin_id = call_ok(&mut ally, "sight_stream", j(r#"{"action":"pin","name":"arch_s1","pixel_uv":[0.5,0.5],"defect_class":"chamfer_note","note":"check crystal crown"}"#))
        .get("pin_id").and_then(Json::as_u64).expect("agent pin_id");

    let sil = call_ok(&mut ally, "sight_stream", j(r#"{"action":"auto_audit","name":"arch_s1","preset":"silhouette_smoothness","auto_pin":true}"#));
    assert_eq!(sil.get("passed").and_then(Json::as_bool), Some(false), "faceted mineral must trigger sharp corners: {sil}");
    assert!(sil.get("metrics").and_then(|m| m.get("sharp_vertex_count")).and_then(Json::as_u64).unwrap_or(0) >= 1);
    let sil_audit_id = sil.get("audit_id").and_then(Json::as_str).expect("sil audit_id").to_owned();
    assert!(sil_audit_id.starts_with("audit:arch_s1:"));
    let em_pins: Vec<u64> = sil.get("pins").and_then(Json::as_array).expect("sil pins").iter().filter_map(|p| p.get("pin_id").and_then(Json::as_u64)).collect();
    assert!(!em_pins.is_empty(), "must add >= 1 EngineMeasured pin: {sil}");

    let stripe = call_ok(&mut ally, "sight_stream", j(r#"{"action":"auto_audit","name":"arch_s1","preset":"stripe_audit","auto_pin":false}"#));
    let sm = stripe.get("metrics").expect("stripe metrics");
    assert!(sm.get("geo_continuity").and_then(|g| g.get("evaluated_px")).and_then(Json::as_u64).unwrap_or(0) >= 64);
    assert_eq!(sm.get("normal_map_delta_checked").and_then(Json::as_bool), Some(true));

    // S6-8 anti-handwave: plain Agent refute CANNOT clear EngineMeasured pin; Reviewer + real audit:... ref CAN.
    let verdict_req = |pid: u64, dec: &str, ev: Option<&str>, note: &str| {
        let mut f = vec![("action", Json::from("verdict")), ("name", Json::from("arch_s1")), ("pin_id", Json::from(pid)), ("decision", Json::from(dec)), ("note", Json::from(note))];
        if let Some(r) = ev { f.push(("evidence_ref", Json::from(r))); }
        Json::obj(f)
    };
    for &pid in &em_pins { call_ok(&mut ally, "sight_stream", verdict_req(pid, "false_positive", Some(&sil_audit_id), "agent handwave")); }
    let bundle = call_ok(&mut ally, "sight_stream", j(r#"{"action":"bundle","name":"arch_s1"}"#));
    assert!(bundle.get("summary").and_then(|s| s.get("engine_measured_pins")).and_then(Json::as_u64).unwrap_or(0) >= 1);
    let cons_agent = call_ok(&mut ally, "sight_stream", j(r#"{"action":"consensus","name":"arch_s1"}"#));
    assert_eq!(cons_agent.get("ready_to_approve").and_then(Json::as_bool), Some(false), "agent handwave must fail: {cons_agent}");
    let p0 = cons_agent.get("pins").and_then(Json::as_array).unwrap().iter().find(|p| p.get("pin_id").and_then(Json::as_u64) == Some(em_pins[0])).expect("em pin");
    assert_eq!(p0.get("status").and_then(Json::as_str), Some("disputed_needs_tiebreak"));

    call_ok(&mut rev, "sight_stream", verdict_req(em_pins[0], "false_positive", Some("audit:forged:99:fake:0"), "forged ref"));
    assert_eq!(call_ok(&mut rev, "sight_stream", j(r#"{"action":"consensus","name":"arch_s1"}"#)).get("ready_to_approve").and_then(Json::as_bool), Some(false));
    for &pid in &em_pins { call_ok(&mut rev, "sight_stream", verdict_req(pid, "false_positive", Some(&sil_audit_id), "intentional faceted crystal")); }
    call_ok(&mut rev, "sight_stream", verdict_req(ag_pin_id, "resolved", None, "confirmed chamfer"));
    let cons_ok = call_ok(&mut rev, "sight_stream", j(r#"{"action":"consensus","name":"arch_s1"}"#));
    assert_eq!(cons_ok.get("ready_to_approve").and_then(Json::as_bool), Some(true), "verified reviewer must resolve: {cons_ok}");

    // S6-3: sight_stream action="diff" with 3 variants, metric delta rules, expect_divergent=true + 3x1 PNG.
    call_ok(&mut b1, "world_set", j(r#"{"name":"arch","rotation_deg":[0,36,0],"scale":[1.12,0.92,1.05]}"#));
    open_stream(&mut b1, "arch_s2", [256, 256], [0.0, 0.95, 3.1], [0.0, 0.85, 0.0], 42.0, &["pbr", "geo_normals", "orm"], &["ally"]);
    call_ok(&mut b1, "world_set", j(r#"{"name":"arch","rotation_deg":[0,-34,7],"scale":[0.92,1.08,0.96]}"#));
    open_stream(&mut b1, "arch_s3", [256, 256], [0.0, 0.95, 3.1], [0.0, 0.85, 0.0], 42.0, &["pbr", "geo_normals", "orm"], &["ally"]);

    let diff = call_ok(&mut ally, "sight_stream", j(r#"{"action":"diff","stream_a":"arch_s1","stream_b":"arch_s2","extra_streams":["arch_s3"],"channel":"pbr","gain":6.0,"expect_divergent":true,"min_normal_angle_deg":5.0,"min_silhouette_divergence":0.01,"rules":[{"path":"numbers.world_revision","polarity":"higher_is_better","tolerance":0.0}]}"#));
    assert_eq!(diff.get("passed").and_then(Json::as_bool), Some(true), "arch multi-seed diff failed: {diff}");
    assert!(!diff.get("metric_diff").and_then(|m| m.get("improvements")).and_then(Json::as_array).is_none_or(|a| a.is_empty()));
    assert!(diff.get("visual_diff").and_then(|v| v.get("changed_px_ratio")).and_then(Json::as_f64).unwrap_or(0.0) > 0.01);
    assert_eq!(diff.get("seed_divergence").and_then(|s| s.get("pair_count")).and_then(Json::as_u64), Some(3));
    let diff_img = decode_saved_png(&diff, "arch_diff_strip");
    assert_eq!((diff_img.width, diff_img.height), (256 * 3, 256));

    println!("DOMAIN3 arch_mineral: sil_max_corner={:?} em_pins={} consensus_resolved=true diff_pairs=3 mean_ang={:?} changed_px_ratio={:?}",
        sil.get("metrics").and_then(|m| m.get("max_corner_deg")), em_pins.len(),
        diff.get("seed_divergence").and_then(|s| s.get("mean_pair_normal_angle_deg")),
        diff.get("visual_diff").and_then(|v| v.get("changed_px_ratio")));
    assert_zero_gpu_validation(&mut b1);
    rev.close(); ally.close(); b1.close();
}

#[test]
fn domain4_human_base_model_all_s6_sanity() {
    if !specula_gpu::is_available() { eprintln!("SKIPPED domain4: no Vulkan GPU"); return; }
    let _guard = GPU_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let srv = spawn_server("d4_homo", &[("homo.json", HOMO_RECIPE)]);
    let mut c = connect_agent(srv.port, "sk1", "sight_skeptic", &["trace"]);

    call_ok(&mut c, "world_env", j(r#"{"sun_direction":[-0.3,-0.75,-0.6],"shadow":{"enabled":true}}"#));
    call_ok(&mut c, "model_build", j(r#"{"recipe":"recipes/homo.json"}"#));
    call_ok(&mut c, "world_spawn", j(r#"{"name":"hero","shape":"model","recipe":"recipes/homo.json","position":[0,0,0]}"#));

    // S6-2 + S6-6: loop_buckling, silhouette_smoothness, and stripe_audit on Homo head.
    open_stream(&mut c, "homo_head", [320, 320], [0.06, 1.67, 0.58], [0.0, 1.64, 0.02], 28.0, &["pbr", "geo_normals", "normals", "orm", "albedo"], &[]);
    let lb = call_ok(&mut c, "sight_stream", j(r#"{"action":"auto_audit","name":"homo_head","preset":"loop_buckling","roi":[130,140,60,44]}"#));
    let sil = call_ok(&mut c, "sight_stream", j(r#"{"action":"auto_audit","name":"homo_head","preset":"silhouette_smoothness"}"#));
    let strp = call_ok(&mut c, "sight_stream", j(r#"{"action":"auto_audit","name":"homo_head","preset":"stripe_audit","roi":[124,72,72,32]}"#));
    let lb_m = lb.get("metrics").expect("lb metrics");
    assert_eq!(lb_m.get("valid_bins").and_then(Json::as_u64), Some(72), "loop_buckling full 72-bin coverage: {lb}");
    assert_eq!(lb_m.get("dft_valid").and_then(Json::as_bool), Some(true), "loop_buckling dft_valid: {lb}");
    assert!(lb_m.get("hf_harmonic_ratio").and_then(Json::as_f64).unwrap_or(1.0) < 0.30, "base Homo head hf_harmonic_ratio: {lb}");
    assert!(sil.get("metrics").and_then(|m| m.get("evaluated_vertices")).and_then(Json::as_u64).unwrap_or(0) >= 20, "silhouette insufficient coverage: {sil}");
    assert_eq!(strp.get("passed").and_then(Json::as_bool), Some(true), "base Homo forehead stripe_audit must pass: {strp}");
    assert!(strp.get("metrics").and_then(|m| m.get("geo_continuity")).and_then(|g| g.get("evaluated_px")).and_then(Json::as_u64).unwrap_or(0) >= 64, "stripe zero coverage: {strp}");
    assert_eq!(strp.get("metrics").and_then(|m| m.get("normal_map_delta_checked")).and_then(Json::as_bool), Some(true));
    call_ok(&mut c, "sight_stream", j(r#"{"action":"close","name":"homo_head"}"#));

    // S6-5: spec_check exercising landmark:, bone:, part:<p>@bone:<b>, and loop: endpoints.
    let spec = call_ok(&mut c, "sight_measure", j(r#"{"mode":"spec_check","target_a":"/hero","tile_size":256,"sheet":{"name":"homo_v6_sanity","rules":[
        {"id":"IPD","kind":"distance_mm","a":"landmark:head.eye_l.pupil","b":"landmark:head.eye_r.pupil","target_mm":64.0,"tol_mm":12.0},
        {"id":"SPINE","kind":"distance_mm","a":"bone:hips","b":"bone:head","target_mm":680.0,"tol_mm":200.0},
        {"id":"HEAD_H","kind":"axis_span_mm","target":"part:body@bone:head","axis":"y","target_mm":230.0,"tol_mm":90.0},
        {"id":"LIP_W","kind":"axis_span_mm","target":"loop:face.mouth_upper_lip","axis":"x","target_mm":52.0,"tol_mm":25.0}
    ]}}"#));
    assert_eq!(spec.get("passed").and_then(Json::as_bool), Some(true), "homo spec_check failed: {spec}");
    let bp = decode_saved_png(&spec, "homo_blueprint");
    assert_eq!((bp.width, bp.height), (256 * 3, 256 + 22));

    // S6-4: contact_graph grounding check on Homo feet against analytic ground_y=0 (split_parts=false: no redundant /hero self-collision!).
    let cg = call_ok(&mut c, "sight_measure", j(r#"{"mode":"contact_graph","target_a":"/hero","split_parts":false,"ground_y":0.0,"expected_contacts":[
        {"part_a":"bone:foot_l","part_b":"__ground__","min_contact_pct":40.0,"max_gap_mm":12.0,"max_pen_mm":0.5,"max_support_tilt_deg":2.0},
        {"part_a":"bone:foot_r","part_b":"__ground__","min_contact_pct":40.0,"max_gap_mm":12.0,"max_pen_mm":0.5,"max_support_tilt_deg":2.0}
    ]}"#));
    assert_eq!(cg.get("passed").and_then(Json::as_bool), Some(true), "homo foot contact_graph failed: {cg}");
    assert_eq!(cg.get("part_count").and_then(Json::as_u64), Some(2), "explicit bone: selectors with split_parts=false must not emit redundant /hero whole mesh: {cg}");
    assert!(cg.get("contact_graph").and_then(|g| g.get("pairs")).and_then(Json::as_array).is_some_and(|ps| ps.iter().all(|p| p.get("status").and_then(Json::as_str) != Some("penetration"))), "no spurious self-penetrations: {cg}");
    assert!(cg.get("pair_count").and_then(Json::as_u64).unwrap_or(0) >= 2);

    println!("DOMAIN4 homo: lb_bins={:?} sil_verts={:?} stripe_pass={:?} ao_score={:?} spec=4/4 contact_pairs={:?}",
        lb.get("metrics").and_then(|m| m.get("valid_bins")), sil.get("metrics").and_then(|m| m.get("evaluated_vertices")),
        strp.get("passed"), strp.get("metrics").and_then(|m| m.get("baked_ao_stripe_score")), cg.get("pair_count"));
    assert_zero_gpu_validation(&mut c);
    c.close();
}
