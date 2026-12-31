#![cfg(feature = "agent")]
#![forbid(unsafe_code)]

//! Wave 5 Universal Cross-Domain Proof Suite for Sight v7 (`S7-1..S7-6`).
//! Proves Sight v7 generalizes beyond humans across 4 domains with BOTH positive controls AND
//! injected-defect negative controls: Hard-Surface Vehicle, Foliage/Architecture Cards & Spec v7,
//! Full-Stack Human D1..D8, and Live + Pure-CPU Negative Controls for all Sight v7 sensors.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{atomic::{AtomicU64, Ordering}, mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use specula::launch_client::Client;
use specula_core::math::{Mat4, Vec3, Vec4};
use specula_core::{dmath, png, Json};
use specula_model::math3;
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
use specula_sight::{Projection, EXEMPT_CREASE_LOOPS};

static GPU_LOCK: Mutex<()> = Mutex::new(());
static SRV_SEQ: AtomicU64 = AtomicU64::new(0);

const STYLE_V7: &str = r##"{"style":"v7_universal","materials":{
  "rover_hull":{"color":"#7b8fa3","roughness":0.52,"metallic":0.22,"specular":0.44},
  "rover_panel":{"color":"#56697c","roughness":0.46,"metallic":0.35,"specular":0.52},
  "column_shaft":{"color":"#8e877c","roughness":0.82,"specular":0.16},
  "arch_crown":{"color":"#9c9488","roughness":0.80,"specular":0.18},
  "column_plinth":{"color":"#7d766b","roughness":0.84,"specular":0.14},
  "cornice_back":{"color":"#827b70","roughness":0.84,"specular":0.14},
  "cornice_ledge":{"color":"#978f82","roughness":0.80,"specular":0.16},
  "leaf_card":{"color":"#3d7632","roughness":0.72,"specular":0.14},
  "skin_warrior":{"color":"#b3907c","roughness":0.98,"specular":0.16,"micro_detail":{"preset":"skin","size":64,"seed":29},"skin":{"preset":"fitzpatrick_3","scatter_strength":0.45,"dual_spec_lobe":0.10}},
  "hair_dark":{"color":"#211610","roughness":0.72,"specular":0.14,"hair":{"sheen":0.16,"anisotropy":0.74,"eumelanin":0.55,"pheomelanin":0.08}},
  "beard_dark":{"color":"#231711","roughness":0.76,"specular":0.12,"hair":{"sheen":0.14,"anisotropy":0.70,"eumelanin":0.50,"pheomelanin":0.10}}
}}"##;

const ROVER_SMOOTH_RECIPE: &str = r##"{"recipe":1,"name":"v7_rover_smooth","smooth_angle":28,"lods":[],"parts":[{"name":"hull","material":"rover_hull","shape":{"op":"sphere","radius":0.52,"subdivisions":3},"ops":[{"op":"scale","by":[1.12,0.88,1.20]}]},{"name":"panel_core","material":"rover_panel","shape":{"op":"box","size":[0.34,0.18,0.40],"bevel":0.02},"ops":[{"op":"move","by":[0.0,0.36,0.0]}]}]}"##;
const ROVER_FACETED_RECIPE: &str = r##"{"recipe":1,"name":"v7_rover_faceted","smooth_angle":85,"lods":[],"parts":[{"name":"hull","material":"rover_hull","shape":{"op":"cylinder","radius":0.50,"radius_top":0.32,"height":0.80,"sides":6},"ops":[{"op":"rotate","deg":[10,20,0]}]}]}"##;
const ARCH_POS_RECIPE: &str = r##"{"recipe":1,"name":"v7_arch_pos","smooth_angle":28,"lods":[],"parts":[{"name":"shaft","material":"column_shaft","shape":{"op":"cylinder","radius":0.16,"height":1.20,"sides":32}},{"name":"crown","material":"arch_crown","shape":{"op":"sphere","radius":0.24,"subdivisions":3},"ops":[{"op":"scale","by":[1.30,0.80,0.95]},{"op":"move","by":[0.0,1.15,0.0]}]},{"name":"plinth","material":"column_plinth","shape":{"op":"box","size":[0.34,0.16,0.04]},"ops":[{"op":"move","by":[0.0,1.04,0.14]}]},{"name":"c_back","material":"cornice_back","shape":{"op":"plane","size":[0.32,0.04],"divisions":[4,1]},"ops":[{"op":"move","by":[0.0,1.16,0.142]}]},{"name":"c_top","material":"cornice_ledge","shape":{"op":"plane","size":[0.32,0.03],"divisions":[4,1]},"ops":[{"op":"move","by":[0.0,1.16,0.177]}]},{"name":"c_front","material":"cornice_ledge","shape":{"op":"plane","size":[0.32,0.04],"divisions":[4,1]},"ops":[{"op":"rotate","deg":[90,0,0]},{"op":"move","by":[0.0,1.14,0.192]}]},{"name":"foliage_card","material":"leaf_card","shape":{"op":"plane","size":[0.008,0.14],"divisions":[2,6]},"ops":[{"op":"rotate","deg":[90,0,0]},{"op":"move","by":[0.0,0.65,0.162]}]}]}"##;
const ARCH_BAD_CARD_RECIPE: &str = r##"{"recipe":1,"name":"v7_arch_bad_card","smooth_angle":28,"lods":[],"parts":[{"name":"shaft","material":"column_shaft","shape":{"op":"cylinder","radius":0.16,"height":1.20,"sides":32}},{"name":"plank_card","material":"leaf_card","shape":{"op":"plane","size":[0.024,0.14],"divisions":[2,6]},"ops":[{"op":"rotate","deg":[90,0,0]},{"op":"move","by":[0.0,0.65,0.175]}]}]}"##;
const SPIRE_FACETED_RECIPE: &str = r##"{"recipe":1,"name":"v7_spire_faceted","smooth_angle":85,"lods":[],"parts":[{"name":"spire","material":"column_shaft","shape":{"op":"cone","radius":0.42,"height":1.10,"sides":5}}]}"##;
const HOMO_V7_RECIPE: &str = r##"{"recipe":1,"name":"v7_homo_full","lods":[],"rig":{"homo":{"sex":"male","stature":1.80,"build":-0.25,"age":20,"traits":{"shoulders":0.58,"chest":1.10,"waist":-1.35,"hips":-0.75,"biceps":1.15,"neck":0.85,"thighs":0.65,"calves":0.85},"overrides":{"torso_waist":0.91,"torso_hips":0.92,"eye.spacing":0.064,"eye.opening":0.0288,"eye.height":0.0104,"eye.tilt":3.5,"nose.length":0.054,"nose.projection":0.0160,"nose.breadth":0.035,"nose.root":0.014,"mouth.breadth":0.052,"mouth.red_upper":0.0095,"mouth.red_lower":0.0120,"mouth.upper_protrusion":0.0067,"mouth.lower_protrusion":0.0030,"mouth.sulcus_depth":0.0052,"jaw.breadth":0.114,"brow.ridge":0.009,"brow.length":0.0442,"cheek.prominence":0.013,"ear.length":0.0642,"ear.tilt":15.0,"ear.protrusion":0.018,"iris_ratio":0.475},"expressions_full":true,"hands":true}},"parts":[{"name":"body","material":"skin_warrior","shape":{"op":"homo_body","sex":"male","stature":1.80,"build":-0.25,"age":20,"traits":{"shoulders":0.58,"chest":1.10,"waist":-1.35,"hips":-0.75,"biceps":1.15,"neck":0.85,"thighs":0.65,"calves":0.85},"overrides":{"torso_waist":0.91,"torso_hips":0.92,"eye.spacing":0.064,"eye.opening":0.0288,"eye.height":0.0104,"eye.tilt":3.5,"nose.length":0.054,"nose.projection":0.0160,"nose.breadth":0.035,"nose.root":0.014,"mouth.breadth":0.052,"mouth.red_upper":0.0095,"mouth.red_lower":0.0120,"mouth.upper_protrusion":0.0067,"mouth.lower_protrusion":0.0030,"mouth.sulcus_depth":0.0052,"jaw.breadth":0.114,"brow.ridge":0.009,"brow.length":0.0442,"cheek.prominence":0.013,"ear.length":0.0642,"ear.tilt":15.0,"ear.protrusion":0.018,"iris_ratio":0.475},"subdiv":1,"head_detail":true,"muscle":0.85,"stubble":0.72,"expressions_full":true,"hands":true,"colors":{"skin":"#b3907c","lip":"#916658","iris":"#3c2616"},"surface_tier":"atlas","atlas_size":512}},{"name":"hair","material":"hair_dark","shape":{"op":"pilus","host":"body","style":"short_crop","cards":true,"length":0.055,"curl":"II","density":1.35,"volume":1.05,"eumelanin":2.45,"pheomelanin":0.12,"lod":0,"seed":41}},{"name":"beard","material":"beard_dark","shape":{"op":"pilus","host":"body","style":"full_beard","cards":true,"length":0.044,"curl":"III","density":1.35,"volume":1.02,"eumelanin":2.35,"pheomelanin":0.13,"lod":0,"seed":43}},{"name":"brows","material":"hair_dark","shape":{"op":"pilus","host":"body","style":"brows","cards":true,"density":1.35,"volume":0.92,"eumelanin":2.15,"lod":0,"seed":47}},{"name":"lashes","material":"hair_dark","shape":{"op":"pilus","host":"body","style":"lashes","eumelanin":3.4,"lod":0,"seed":53}}]}"##;
const HOMO_NEG_RECIPE: &str = r##"{"recipe":1,"name":"v7_homo_neg","lods":[],"rig":{"homo":{"sex":"male","stature":1.80,"build":-0.25,"age":20,"expressions_full":true,"hands":false}},"parts":[{"name":"body","material":"skin_warrior","shape":{"op":"homo_body","sex":"male","stature":1.80,"build":-0.25,"age":20,"subdiv":1,"head_detail":true,"expressions_full":true,"hands":false,"surface_tier":"atlas","atlas_size":256}}]}"##;
const STUDIO_ENV: &str = r##"{"sun_direction":[-0.64,0.56,0.52],"sun_color":"#fff0da","sun_intensity":1.82,"ambient_color":"#9ab0cc","ambient_intensity":0.28,"background":"#242933","exposure":0.95,"tonemap":true,"fxaa":true,"shadow":{"enabled":true}}"##;
const SHOUT_AUS: &str = r#"{"au17":0.55,"au23":0.0,"au24":0.0,"au10":1.0,"au16":1.0,"au20":0.95,"au25":1.0,"au26":0.75,"au27":1.0}"#;
const VISEME_OO_AUS: &str = r#"{"au18":0.45,"au22":0.85,"au25":0.35,"au26":0.55}"#;

struct Server { child: Child, port: u16, root: PathBuf, stderr: Arc<Mutex<Vec<String>>> }
impl Drop for Server {
    fn drop(&mut self) {
        if std::thread::panicking() { if let Ok(g) = self.stderr.lock() { eprintln!("--- V7 STDERR ---\n{}", g.join("\n")); } }
        let _ = self.child.kill(); let _ = self.child.wait(); let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn spawn_server(tag: &str, recipes: &[(&str, &str)]) -> Server {
    let root = std::env::temp_dir().join(format!("specula_v7_{tag}_{}_{}", std::process::id(), SRV_SEQ.fetch_add(1, Ordering::Relaxed)));
    let _ = std::fs::remove_dir_all(&root);
    let proj = root.join("project");
    std::fs::create_dir_all(proj.join("assets/recipes")).expect("mkdir recipes");
    std::fs::write(proj.join("assets/style.json"), STYLE_V7).expect("write style");
    for &(name, src) in recipes { std::fs::write(proj.join(format!("assets/recipes/{name}")), src).expect("write recipe"); }
    let at = |n: &str| root.join(n).display().to_string();
    let mut child = Command::new(env!("CARGO_BIN_EXE_specula"))
        .args(["--headless", "--port", "0", "--tools-default", "core", "--response-format", "detailed", "--reviewer", "sk1", "--settings", &at("settings"), "--captures", &at("captures"), "--worlds", &at("worlds"), "--cache", &at("cache"), "--trace", &at("trace"), "--project"])
        .arg(&proj).current_dir(&root).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().expect("spawn specula");
    let (stderr, (tx, rx)) = (Arc::new(Mutex::new(Vec::new())), mpsc::channel::<String>());
    let (sink, err) = (stderr.clone(), child.stderr.take().expect("stderr"));
    let mut srv = Server { child, port: 0, root, stderr };
    std::thread::spawn(move || { for line in BufReader::new(err).lines().map_while(Result::ok) { if let Ok(mut g) = sink.lock() { g.push(line.clone()); } let _ = tx.send(line); } });
    let deadline = Instant::now() + Duration::from_secs(90);
    srv.port = loop {
        if let Ok(Some(st)) = srv.child.try_wait() { panic!("engine exited early: {st}"); }
        let rem = deadline.saturating_duration_since(Instant::now());
        assert!(!rem.is_zero(), "timed out waiting for MCP port");
        if let Ok(line) = rx.recv_timeout(rem.min(Duration::from_millis(200))) {
            if let Some(p) = line.find("MCP at http://127.0.0.1:").and_then(|pos| line[pos + 24..].chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse::<u16>().ok()) {
                std::thread::spawn(move || for _ in rx {});
                break p;
            }
        }
    };
    srv
}

fn j(s: &str) -> Json { Json::parse(s).expect("valid static JSON") }
fn v3(p: [f64; 3]) -> Json { Json::arr(p.map(Json::from)) }

fn call_ok(c: &mut Client, tool: &str, args: Json) -> Json {
    let deadline = Instant::now() + Duration::from_secs(360);
    loop {
        let r = c.call(tool, args.clone()).unwrap_or_else(|e| panic!("{tool}: {e:?}"));
        let parsed = Json::parse(&r.text).unwrap_or_else(|e| panic!("{tool} parse: {e}\n{}", r.text));
        if r.is_error && parsed.get("error").and_then(Json::as_str) == Some("still_building") && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(200));
            continue;
        }
        assert!(!r.is_error, "{tool} error: {}", r.text);
        return parsed;
    }
}

fn call_err(c: &mut Client, tool: &str, args: Json) -> String {
    let r = c.call(tool, args).unwrap_or_else(|e| panic!("{tool} transport: {e:?}"));
    assert!(r.is_error, "{tool} expected error, got ok: {}", r.text);
    r.text
}

fn connect_agent(port: u16, name: &str) -> Client {
    let mut c = Client::new(port, false, Duration::from_secs(360));
    c.connect(name).expect("connect");
    call_ok(&mut c, "agent_hello", Json::obj([("name", Json::from(name)), ("role", Json::from("builder"))]));
    call_ok(&mut c, "tools_activate", j(r#"{"tools":["sight_lab","anim","engine","trace"],"schemas":false}"#));
    call_ok(&mut c, "time_control", j(r#"{"action":"pause"}"#));
    c
}

fn world_state_hash(c: &mut Client) -> String {
    call_ok(c, "engine_info", j(r#"{"response_format":"detailed"}"#)).get("world").and_then(|w| w.get("state_hash")).and_then(Json::as_str).expect("state_hash").to_owned()
}

fn assert_zero_gpu_validation(c: &mut Client) {
    let val = call_ok(c, "trace_incidents", j(r#"{"code":"gpu.validation"}"#));
    assert_eq!(val.get("matched").and_then(Json::as_u64), Some(0), "Vulkan validation errors: {val}");
}

fn decode_saved_png(resp: &Json, label: &str) -> png::Image {
    let path = resp.get("image").and_then(|i| i.get("path")).and_then(Json::as_str).unwrap_or_else(|| panic!("{label}: missing image.path in {resp}"));
    assert!(Path::new(path).is_file(), "{label}: PNG not found at {path}");
    let img = png::decode(&std::fs::read(path).expect("read png")).unwrap_or_else(|e| panic!("{label}: decode PNG {path}: {e:?}"));
    assert!(img.width > 0 && img.height > 0 && !img.rgba.is_empty(), "{label}: empty PNG");
    img
}

#[allow(clippy::too_many_arguments)]
fn open_stream(c: &mut Client, name: &str, size: [u32; 2], eye: [f64; 3], tgt: [f64; 3], fov: f64, chs: &[&str]) -> Json {
    call_ok(c, "sight_stream", Json::obj([
        ("action", Json::from("open")), ("name", Json::from(name)), ("refresh", Json::Bool(true)),
        ("width", Json::from(size[0])), ("height", Json::from(size[1])), ("fov_y_deg", Json::from(fov)),
        ("eye", v3(eye)), ("target", v3(tgt)), ("time_s", Json::from(0.0)),
        ("channels", Json::arr(chs.iter().map(|&s| Json::from(s)))),
    ]))
}

fn auto_audit(c: &mut Client, name: &str, preset: &str, auto_pin: bool) -> Json {
    call_ok(c, "sight_stream", Json::obj([("action", Json::from("auto_audit")), ("name", Json::from(name)), ("preset", Json::from(preset)), ("auto_pin", Json::Bool(auto_pin))]))
}

fn set_expr(c: &mut Client, path: &str, preset: &str, aus: &str) {
    call_ok(c, "anim_expression", Json::obj([("path", Json::from(path)), ("preset", Json::from(preset)), ("intensity", Json::from(1.0)), ("asymmetry", Json::from(0.0)), ("micro_life", Json::Bool(false)), ("blend_s", Json::from(0.0)), ("au_overrides", j(aus))]));
}

fn anchor_v3(res: &Json, key: &str) -> [f64; 3] {
    let a = res.get(key).and_then(Json::as_array).expect("anchor array");
    [a[0].as_f64().unwrap(), a[1].as_f64().unwrap(), a[2].as_f64().unwrap()]
}

#[test]
fn domain1_vehicle_hard_surface_fairness_zebra_lit_shelf() {
    if !specula_gpu::is_available() { eprintln!("SKIPPED domain1: no Vulkan GPU"); return; }
    let _g = GPU_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let srv = spawn_server("d1_veh", &[("rover_smooth.json", ROVER_SMOOTH_RECIPE), ("rover_faceted.json", ROVER_FACETED_RECIPE)]);
    let mut c = connect_agent(srv.port, "v7_d1");
    call_ok(&mut c, "world_env", j(STUDIO_ENV));
    for r in ["recipes/rover_smooth.json", "recipes/rover_faceted.json"] { call_ok(&mut c, "model_build", Json::obj([("recipe", Json::from(r))])); }
    call_ok(&mut c, "world_spawn", j(r#"{"name":"rover_ok","shape":"model","recipe":"recipes/rover_smooth.json","position":[0,0,0]}"#));
    call_ok(&mut c, "world_spawn", j(r#"{"name":"rover_bad","shape":"model","recipe":"recipes/rover_faceted.json","position":[12,0,0]}"#));

    let mf = call_ok(&mut c, "sight_measure", j(r#"{"mode":"mesh_fairness","target_a":"/rover_ok","fairness_mode":"hard_surface","audit_hair_cards":false,"audit_silhouette":true,"silhouette_side":"both","time_s":0.0}"#));
    assert_eq!(mf.get("passed").and_then(Json::as_bool), Some(true), "smooth rover mesh_fairness: {mf}");
    assert!(mf.get("dihedral_fairness").and_then(|d| d.get("manifold_edge_count")).and_then(Json::as_u64).unwrap_or(0) > 0);
    assert_eq!(mf.get("multi_angle_silhouette").and_then(|s| s.get("passed")).and_then(Json::as_bool), Some(true), "sil: {mf}");
    assert!(mf.get("multi_angle_silhouette").and_then(|s| s.get("views")).and_then(Json::as_array).is_some_and(|v| !v.is_empty() && v.iter().all(|x| x.get("evaluated_vertices").and_then(Json::as_u64).unwrap_or(0) > 0)));

    let za = call_ok(&mut c, "sight_aov", j(r#"{"preset":"zebra_curvature","width":256,"height":256,"eye":[0.0,0.55,2.25],"target":[0.0,0.46,0.0],"fov_y_deg":36,"time_s":0.0}"#));
    assert_eq!(za.get("passed").and_then(Json::as_bool), Some(true), "rover zebra_curvature: {za}");
    assert!(za.get("zebra").and_then(|z| z.get("evaluated_px")).and_then(Json::as_u64).unwrap_or(0) >= 64);
    let zimg = decode_saved_png(&za, "rover_zebra");
    assert_eq!((zimg.width, zimg.height), (256 * 3, 256 + 22));

    let h0 = world_state_hash(&mut c);
    let sw = call_ok(&mut c, "sight_aov", j(r#"{"preset":"lighting_sweep","width":192,"height":192,"eye":[0.0,0.55,2.25],"target":[0.0,0.46,0.0],"fov_y_deg":36,"time_s":0.0}"#));
    assert_eq!(sw.get("passed").and_then(Json::as_bool), Some(true), "rover lighting_sweep passed: {sw}");
    assert_eq!(sw.get("lit_shelf_passed").and_then(Json::as_bool), Some(true), "rover lighting_sweep: {sw}");
    assert_eq!(world_state_hash(&mut c), h0, "lighting_sweep mutated world_state_hash");

    open_stream(&mut c, "d1_ok", [256, 256], [0.0, 0.55, 2.25], [0.0, 0.46, 0.0], 36.0, &["pbr", "geo_normals"]);
    for p in ["zebra_curvature", "lit_shelf", "silhouette_v7"] {
        let audit_res = auto_audit(&mut c, "d1_ok", p, false);
        assert_eq!(audit_res.get("passed").and_then(Json::as_bool), Some(true), "d1 stream {p}: {audit_res}");
    }
    call_ok(&mut c, "sight_stream", j(r#"{"action":"close","name":"d1_ok"}"#));

    let mf_bad = call_ok(&mut c, "sight_measure", j(r#"{"mode":"mesh_fairness","target_a":"/rover_bad","fairness_mode":"organic","audit_hair_cards":false,"audit_silhouette":true,"silhouette_side":"both","time_s":0.0}"#));
    assert_eq!(mf_bad.get("passed").and_then(Json::as_bool), Some(false), "faceted hull must fail: {mf_bad}");
    assert!(mf_bad.get("dihedral_fairness").and_then(|d| d.get("manifold_edge_count")).and_then(Json::as_u64).unwrap_or(0) > 0);
    assert_eq!(mf_bad.get("dihedral_fairness").and_then(|d| d.get("passed")).and_then(Json::as_bool), Some(false), "faceted dihedral must fail: {mf_bad}");
    assert!(!mf_bad.get("failures").and_then(Json::as_array).is_none_or(<[Json]>::is_empty));
    open_stream(&mut c, "d1_bad", [256, 256], [12.0, 0.85, 2.20], [12.0, 0.40, 0.0], 36.0, &["pbr", "geo_normals"]);
    let sil_bad = auto_audit(&mut c, "d1_bad", "silhouette_v7", true);
    assert_eq!(sil_bad.get("passed").and_then(Json::as_bool), Some(false), "faceted sil_v7 must fail: {sil_bad}");
    assert!(!sil_bad.get("failures").and_then(Json::as_array).is_none_or(<[Json]>::is_empty));
    assert!(sil_bad.get("auto_pins_added").and_then(Json::as_u64).unwrap_or(0) >= 1);
    call_ok(&mut c, "sight_stream", j(r#"{"action":"close","name":"d1_bad"}"#));
    assert_zero_gpu_validation(&mut c);
    c.close();
}

#[test]
fn domain2_foliage_arch_cards_silhouette_and_spec_v7() {
    if !specula_gpu::is_available() { eprintln!("SKIPPED domain2: no Vulkan GPU"); return; }
    let _g = GPU_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let srv = spawn_server("d2_arch", &[("arch_pos.json", ARCH_POS_RECIPE), ("arch_bad.json", ARCH_BAD_CARD_RECIPE), ("spire.json", SPIRE_FACETED_RECIPE)]);
    let mut c = connect_agent(srv.port, "v7_d2");
    call_ok(&mut c, "world_env", j(STUDIO_ENV));
    for r in ["recipes/arch_pos.json", "recipes/arch_bad.json", "recipes/spire.json"] { call_ok(&mut c, "model_build", Json::obj([("recipe", Json::from(r))])); }
    call_ok(&mut c, "world_spawn", j(r#"{"name":"arch_ok","shape":"model","recipe":"recipes/arch_pos.json","position":[0,0,0]}"#));
    call_ok(&mut c, "world_spawn", j(r#"{"name":"arch_bad","shape":"model","recipe":"recipes/arch_bad.json","position":[10,0,0]}"#));
    call_ok(&mut c, "world_spawn", j(r#"{"name":"spire_bad","shape":"model","recipe":"recipes/spire.json","position":[20,0,0]}"#));

    let mf_ok = call_ok(&mut c, "sight_measure", j(r#"{"mode":"mesh_fairness","target_a":"/arch_ok","fairness_mode":"hard_surface","audit_hair_cards":true,"card_match_tokens":["leaf_card"],"max_card_width_mm":10.0,"p95_card_width_mm":10.0,"max_scalp_float_mm":4.0,"time_s":0.0}"#));
    assert_eq!(mf_ok.get("passed").and_then(Json::as_bool), Some(true), "arch+foliage card must pass: {mf_ok}");
    assert!(mf_ok.get("hair_card_planks").and_then(|h| h.get("card_count")).and_then(Json::as_u64).unwrap_or(0) >= 1);

    let spec_ok = call_ok(&mut c, "sight_measure", j(r#"{"mode":"spec_check","target_a":"/arch_ok","tile_size":192,"time_s":0.0,"sheet":{"name":"arch_v7_spec","rules":[{"id":"ARC","kind":"arc_gap_profile_mm","a":"part:cornice_ledge","b":"part:column_plinth","border_with":"part:cornice_back","samples":16,"max_p95_mm":4.0,"max_worst_mm":5.0},{"id":"THK","kind":"margin_thickness_mm","a":"part:cornice_ledge","border_with":"part:cornice_back","min_mm":25.0,"max_mm":35.0},{"id":"DLT","kind":"signed_axis_delta_mm","a":"part:arch_crown:max_y","b":"part:column_shaft:centroid","axis":"y","min_mm":880.0,"max_mm":990.0},{"id":"RAT","kind":"span_ratio","num":"part:arch_crown","num_axis":"x","den":"part:column_shaft","den_axis":"y","min_ratio":0.46,"max_ratio":0.58}]}}"#));
    assert_eq!(spec_ok.get("passed").and_then(Json::as_bool), Some(true), "arch v7 spec_check: {spec_ok}");
    let bp = decode_saved_png(&spec_ok, "arch_v7_bp");
    assert_eq!((bp.width, bp.height), (192 * 3, 192 + 22));

    let mf_bad = call_ok(&mut c, "sight_measure", j(r#"{"mode":"mesh_fairness","target_a":"/arch_bad","fairness_mode":"hard_surface","audit_hair_cards":true,"card_match_tokens":["leaf_card"],"max_card_width_mm":10.0,"p95_card_width_mm":10.0,"max_scalp_float_mm":4.0,"time_s":0.0}"#));
    assert_eq!(mf_bad.get("passed").and_then(Json::as_bool), Some(false), "24mm/15mm bad card must fail: {mf_bad}");
    assert!(mf_bad.get("hair_card_planks").and_then(|h| h.get("card_count")).and_then(Json::as_u64).unwrap_or(0) >= 1);
    assert_eq!(mf_bad.get("hair_card_planks").and_then(|h| h.get("passed")).and_then(Json::as_bool), Some(false));

    open_stream(&mut c, "d2_spire", [256, 256], [20.0, 0.72, 2.50], [20.0, 0.48, 0.0], 36.0, &["pbr", "geo_normals"]);
    let spire_sil = auto_audit(&mut c, "d2_spire", "silhouette_v7", true);
    assert_eq!(spire_sil.get("passed").and_then(Json::as_bool), Some(false), "5-sided spire must fail: {spire_sil}");
    assert!(spire_sil.get("auto_pins_added").and_then(Json::as_u64).unwrap_or(0) >= 1);
    call_ok(&mut c, "sight_stream", j(r#"{"action":"close","name":"d2_spire"}"#));

    let spec_bad = call_ok(&mut c, "sight_measure", j(r#"{"mode":"spec_check","target_a":"/arch_ok","tile_size":128,"time_s":0.0,"sheet":{"name":"arch_v7_fail","rules":[{"id":"DLT_BAD","kind":"signed_axis_delta_mm","a":"part:arch_crown:max_y","b":"part:column_shaft:centroid","axis":"y","min_mm":100.0,"max_mm":300.0},{"id":"RAT_BAD","kind":"span_ratio","num":"part:arch_crown","num_axis":"x","den":"part:column_shaft","den_axis":"y","min_ratio":0.80,"max_ratio":1.20}]}}"#));
    assert_eq!(spec_bad.get("passed").and_then(Json::as_bool), Some(false), "violated spec must fail: {spec_bad}");
    assert_eq!(spec_bad.get("spec_check").and_then(|s| s.get("fail_count")).and_then(Json::as_u64), Some(2), "both bad rules must fail: {spec_bad}");
    assert_zero_gpu_validation(&mut c);
    c.close();
}

#[test]
fn domain3_human_v7_full_stack_d1_to_d8_positive() {
    if !specula_gpu::is_available() { eprintln!("SKIPPED domain3: no Vulkan GPU"); return; }
    let _g = GPU_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let srv = spawn_server("d3_homo", &[("homo_v7.json", HOMO_V7_RECIPE)]);
    let mut c = connect_agent(srv.port, "v7_d3");
    call_ok(&mut c, "world_env", j(STUDIO_ENV));
    call_ok(&mut c, "model_build", j(r#"{"recipe":"recipes/homo_v7.json"}"#));
    call_ok(&mut c, "world_spawn", j(r#"{"name":"hero","shape":"model","recipe":"recipes/homo_v7.json","position":[0,0,0]}"#));

    let ear_mf = call_ok(&mut c, "sight_measure", j(r#"{"mode":"mesh_fairness","target_a":"/hero","fairness_mode":"organic","loop_filter":"face.ear","audit_hair_cards":false,"audit_silhouette":true,"silhouette_side":"l","max_corner_limit_deg":24.0,"time_s":0.0}"#));
    assert_eq!(ear_mf.get("passed").and_then(Json::as_bool), Some(true), "D1 ear fairness: {ear_mf}");
    assert!(ear_mf.get("dihedral_fairness").and_then(|d| d.get("manifold_edge_count")).and_then(Json::as_u64).unwrap_or(0) > 0);
    let hair_mf = call_ok(&mut c, "sight_measure", j(r#"{"mode":"mesh_fairness","target_a":"/hero","fairness_mode":"organic","audit_hair_cards":true,"volumetric_hair":true,"card_match_tokens":["__pilus_cards_hair"],"max_card_width_mm":12.0,"p95_card_width_mm":10.5,"max_scalp_float_mm":6.0,"time_s":0.0}"#));
    assert_eq!(hair_mf.get("hair_card_planks").and_then(|h| h.get("passed")).and_then(Json::as_bool), Some(true), "D8 hair cards: {hair_mf}");
    assert!(hair_mf.get("hair_card_planks").and_then(|h| h.get("card_count")).and_then(Json::as_u64).unwrap_or(0) >= 1);

    let exempt_json = Json::arr(EXEMPT_CREASE_LOOPS.iter().map(|&s| Json::from(s)));
    let mut back_z_req = j(r#"{"preset":"zebra_curvature","width":384,"height":384,"eye":[0.0,1.46,-0.82],"target":[0.0,1.40,0.0],"fov_y_deg":38,"roi":[48,96,288,240],"time_s":0.0}"#);
    back_z_req.set("exempt_crease_loops", exempt_json.clone());
    let back_z = call_ok(&mut c, "sight_aov", back_z_req);
    assert_eq!(back_z.get("passed").and_then(Json::as_bool), Some(true), "D2 back zebra: {back_z}");
    assert!(back_z.get("zebra").and_then(|z| z.get("evaluated_px")).and_then(Json::as_u64).unwrap_or(0) >= 64);
    let mut back_sw_req = j(r#"{"preset":"lighting_sweep","width":384,"height":384,"eye":[0.0,1.46,-0.82],"target":[0.0,1.40,0.0],"fov_y_deg":38,"roi":[48,96,288,240],"time_s":0.0}"#);
    back_sw_req.set("exempt_crease_loops", exempt_json);
    let back_sw = call_ok(&mut c, "sight_aov", back_sw_req);
    assert_eq!(back_sw.get("passed").and_then(Json::as_bool), Some(true), "D2 back lighting_sweep: {back_sw}");
    assert_eq!(back_sw.get("front_key").and_then(|x| x.get("lit_shelf")).and_then(|x| x.get("passed")).and_then(Json::as_bool), Some(true), "D2 back front_key lit_shelf: {back_sw}");
    assert_eq!(back_sw.get("overhead_noon").and_then(|x| x.get("lit_shelf")).and_then(|x| x.get("passed")).and_then(Json::as_bool), Some(true), "D2 back overhead_noon lit_shelf: {back_sw}");

    for side in ["l", "r"] {
        let hp = call_ok(&mut c, "sight_measure", Json::obj([("mode", Json::from("hand_proportions")), ("target_a", Json::from("/hero")), ("side", Json::from(side)), ("is_gripped", Json::Bool(false)), ("time_s", Json::from(0.0))]));
        assert_eq!(hp.get("passed").and_then(Json::as_bool), Some(true), "D4 hand {side}: {hp}");
        let hr = hp.get("hand_proportions").expect("hand_proportions");
        assert_eq!(hr.get("digits").and_then(Json::as_array).map(<[Json]>::len), Some(5));
        assert_eq!(hr.get("length_cascade_ok").and_then(Json::as_bool), Some(true));
    }

    let spec = call_ok(&mut c, "sight_measure", j(r#"{"mode":"spec_check","target_a":"/hero","tile_size":192,"time_s":0.0,"sheet":{"name":"d3_eyelid_orbit","rules":[{"id":"LID_UP_ARC","kind":"arc_gap_profile_mm","a":"loop:face.eyelid_upper","b":"part:__specula_eyes","border_with":"loop:face.eye_socket","samples":32,"max_p95_mm":0.85,"max_worst_mm":1.35},{"id":"LID_LO_ARC","kind":"arc_gap_profile_mm","a":"loop:face.eyelid_lower","b":"part:__specula_eyes","border_with":"loop:face.eye_socket","samples":32,"max_p95_mm":0.85,"max_worst_mm":1.35},{"id":"LID_UP_THICK","kind":"margin_thickness_mm","a":"loop:face.eyelid_upper","border_with":"loop:face.eye_socket","min_mm":1.6,"max_mm":2.8},{"id":"LID_LO_THICK","kind":"margin_thickness_mm","a":"loop:face.eyelid_lower","border_with":"loop:face.eye_socket","min_mm":1.6,"max_mm":2.8},{"id":"ORBIT_DEPTH","kind":"signed_axis_delta_mm","a":"loop:face.brow_ridge:max_z","b":"landmark:head.eye_l.pupil","axis":"z","min_mm":9.0,"max_mm":24.0},{"id":"BROW_LID_R","kind":"span_ratio","num":"loop:face.brow_ridge","den":"loop:face.eyelid_upper","axis":"y","min_ratio":0.80,"max_ratio":3.55},{"id":"FACE_REF","kind":"distance_mm","a":"landmark:head.face.glabella","b":"landmark:head.mouth.stomion","target_mm":90.0,"tol_mm":45.0}]}}"#));
    assert_eq!(spec.get("passed").and_then(Json::as_bool), Some(true), "D3 spec_check: {spec}");
    let spec_res = spec.get("spec_check").and_then(|s| s.get("results")).and_then(Json::as_array).expect("spec results");
    let eye_l = anchor_v3(&spec_res[4], "anchor_b");
    let fref = spec_res.last().expect("FACE_REF");
    let (glab, stom) = (anchor_v3(fref, "anchor_a"), anchor_v3(fref, "anchor_b"));

    open_stream(&mut c, "d3_eye", [384, 384], [eye_l[0] + 0.008, eye_l[1] + 0.002, eye_l[2] + 0.16], eye_l, 22.0, &["pbr", "geo_normals", "normals", "albedo", "orm", "specular"]);
    let catch = auto_audit(&mut c, "d3_eye", "corneal_catchlight", true);
    assert_eq!(catch.get("passed").and_then(Json::as_bool), Some(true), "D3 corneal_catchlight: {catch}");
    call_ok(&mut c, "sight_stream", j(r#"{"action":"close","name":"d3_eye"}"#));

    let hl_tgt = [glab[0], glab[1] + 0.032, glab[2]];
    open_stream(&mut c, "d3_hl", [384, 384], [hl_tgt[0] + 0.03, hl_tgt[1] + 0.02, hl_tgt[2] + 0.34], hl_tgt, 24.0, &["pbr", "albedo", "albedo_no_alpha", "orm"]);
    let veil = auto_audit(&mut c, "d3_hl", "hairline_veil", true);
    assert_eq!(veil.get("passed").and_then(Json::as_bool), Some(true), "D8 hairline_veil: {veil}");
    call_ok(&mut c, "sight_stream", j(r#"{"action":"close","name":"d3_hl"}"#));

    set_expr(&mut c, "/hero", "neutral", VISEME_OO_AUS);
    open_stream(&mut c, "d3_oo", [384, 384], [0.0, 1.675, 0.65], [0.0, 1.645, 0.04], 24.0, &["pbr", "geo_normals", "albedo"]);
    let oo = auto_audit(&mut c, "d3_oo", "viseme_oo_v7", true);
    assert_eq!(oo.get("passed").and_then(Json::as_bool), Some(true), "D5 viseme_oo_v7: {oo}");
    assert!(oo.get("metrics").and_then(|m| m.get("aperture_circularity")).and_then(|c| c.get("area_px")).and_then(Json::as_f64).unwrap_or(0.0) >= 16.0);
    assert_eq!(oo.get("metrics").and_then(|m| m.get("live_viseme_oo_teeth_px")).and_then(Json::as_u64), Some(0));
    call_ok(&mut c, "sight_stream", j(r#"{"action":"close","name":"d3_oo"}"#));

    set_expr(&mut c, "/hero", "angry", SHOUT_AUS);
    open_stream(&mut c, "d3_shout", [384, 384], [stom[0] + 0.015, stom[1] - 0.005, stom[2] + 0.24], stom, 22.0, &["pbr", "albedo", "albedo_no_alpha", "geo_normals"]);
    let sp = auto_audit(&mut c, "d3_shout", "commissure_spikes", true);
    assert_eq!(sp.get("passed").and_then(Json::as_bool), Some(true), "D6 commissure_spikes: {sp}");
    assert_eq!(sp.get("metrics").and_then(|m| m.get("commissure_spike_px")).and_then(Json::as_u64), Some(0));
    let gg = auto_audit(&mut c, "d3_shout", "gingiva_chromaticity", true);
    assert_eq!(gg.get("passed").and_then(Json::as_bool), Some(true), "D7 gingiva_chromaticity: {gg}");
    assert!(gg.get("metrics").and_then(|m| m.get("gingiva_px")).and_then(Json::as_u64).unwrap_or(0) >= 12);
    call_ok(&mut c, "sight_stream", j(r#"{"action":"close","name":"d3_shout"}"#));
    assert_zero_gpu_validation(&mut c);
    c.close();
}

fn enc_n(n: [f32; 3]) -> [u8; 4] {
    let u = math3::normalize(n);
    [dmath::round((u[0] * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0) as u8, dmath::round((u[1] * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0) as u8, dmath::round((u[2] * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0) as u8, 255]
}
fn put4(buf: &mut [u8], w: u32, x: u32, y: u32, col: [u8; 4]) { let o = ((y * w + x) * 4) as usize; buf[o..o + 4].copy_from_slice(&col); }
fn proj_d(vp: &Mat4, p: [f32; 3]) -> f32 { let h = vp.mul_vec4(Vec4::new(p[0], p[1], p[2], 1.0)); h.z / h.w }

fn run_cpu_negative_controls() {
    // 1. audit_zebra_isophote: 18 deg synthetic crease -> passed == false.
    let (w, h) = (128u32, 128u32);
    let vp_o = Mat4::orthographic_vk_reverse_z(-0.24, 0.24, -0.24, 0.24, 0.05, 100.0) * Mat4::look_at_rh(Vec3::new(0.0, 0.0, 1.0), Vec3::ZERO, Vec3::Y);
    let (inv_o, slope) = (vp_o.inverse().expect("inv_o"), dmath::sin(9.0f32.to_radians()) / dmath::cos(9.0f32.to_radians()));
    let (mut zn, mut zd, mut zid) = (vec![0u8; (w * h * 4) as usize], vec![0.0f32; (w * h) as usize], vec![0u32; (w * h) as usize]);
    for py in 0..h { for px in 0..w {
        let p0 = inv_o.mul_vec4(Vec4::new(((px as f32 + 0.5) / w as f32) * 2.0 - 1.0, ((py as f32 + 0.5) / h as f32) * 2.0 - 1.0, 1.0, 1.0));
        let (x, y) = (p0.x / p0.w, p0.y / p0.w);
        if x.abs() > 0.20 || y.abs() > 0.20 { continue; }
        let i = (py * w + px) as usize;
        zd[i] = proj_d(&vp_o, [x, y, -y.abs() * slope]); zid[i] = 1;
        put4(&mut zn, w, px, py, enc_n([0.0, if y >= 0.0 { slope } else { -slope }, 1.0]));
    } }
    let zcfg = ZebraIsophoteConfig { eye: [0.0, 0.0, 1.0], target: [0.0; 3], projection: Projection::Ortho { half_height: 0.24, near: 0.05, far: 100.0 }, ..Default::default() };
    let zrep = audit_zebra_isophote(w, h, &zn, &zd, Some(&zid), &inv_o.cols, &zcfg);
    assert!(!zrep.passed && zrep.max_kink_deg > zcfg.max_kink_deg_limit, "18 deg crease: {zrep:?}");

    // 2. audit_lit_shadow_shelf: correlated luma + normal shelf -> passed == false.
    let (sw, sh, sun) = (160u32, 160u32, math3::normalize([0.08, 0.96, 0.26]));
    let inv_s = (Mat4::perspective_vk_reverse_z(35.0f32.to_radians(), 1.0, 0.05) * Mat4::look_at_rh(Vec3::new(0.0, 0.0, 1.5), Vec3::ZERO, Vec3::Y)).inverse().expect("inv_s").cols;
    let (mut spbr, mut sgeo, mut sdep, mut sdid) = (vec![0u8; (sw * sh * 4) as usize], vec![0u8; (sw * sh * 4) as usize], vec![0.0f32; (sw * sh) as usize], vec![0u32; (sw * sh) as usize]);
    for py in 10..(sh - 10) { for px in 10..(sw - 10) {
        let s = 0.5 + 0.5 * ((py as f32 - 80.0) / 3.0).clamp(-1.0, 1.0);
        let n = math3::normalize([0.0, 0.72 * (1.0 - s) + 0.05 * s, 0.69 * (1.0 - s) + 0.998 * s]);
        let g = dmath::round((0.14 + 0.78 * math3::dot(n, sun).max(0.0)).clamp(0.0, 1.0) * 255.0) as u8;
        put4(&mut spbr, sw, px, py, [g, g, g, 255]); put4(&mut sgeo, sw, px, py, enc_n(n));
        sdep[(py * sw + px) as usize] = 0.25; sdid[(py * sw + px) as usize] = 1;
    } }
    assert!(!audit_lit_shadow_shelf(sw, sh, &spbr, &sgeo, &sdep, &sdid, &inv_s, &LitShelfConfig { sun_dir: sun, ..Default::default() }).passed);

    // 3. audit_commissure_white_spikes: white corner teeth px -> passed == false.
    let (mut crgba, mut cdid, cdep) = (vec![120u8; 100 * 60 * 4], vec![1u32; 100 * 60], vec![0.5f32; 100 * 60]);
    for py in 15..45u32 { for px in 15..85u32 { if ((px as f32 - 50.0) / 34.0).powi(2) + ((py as f32 - 30.0) / 14.0).powi(2) <= 1.0 { cdid[(py * 100 + px) as usize] = 2; put4(&mut crgba, 100, px, py, [12, 8, 10, 255]); } } }
    for py in 28..32u32 { for px in 19..24u32 { cdid[(py * 100 + px) as usize] = 3; put4(&mut crgba, 100, px, py, [220, 215, 210, 255]); } }
    assert!(!audit_commissure_white_spikes(100, 60, &crgba, &cdid, &cdep, &CommissureSpikeConfig { oral_ids: vec![2], teeth_ids: vec![3], mouth_tongue_ids: vec![4], skin_ids: vec![1], ..Default::default() }).passed);

    // 4. audit_gingival_chromaticity: grey non-pink gums -> passed == false.
    let vp_g = Mat4::perspective_vk_reverse_z(24.0f32.to_radians(), 1.0, 0.02) * Mat4::look_at_rh(Vec3::new(0.0, 0.0, 0.25), Vec3::ZERO, Vec3::Y);
    let (inv_g, dt, dg, dd) = (vp_g.inverse().expect("inv_g").cols, proj_d(&vp_g, [0.0; 3]), proj_d(&vp_g, [0.0, 0.0, -0.0012]), proj_d(&vp_g, [0.0, 0.0, -0.0085]));
    let (mut grgba, mut gdid, mut gdep) = (vec![15u8; 128 * 128 * 4], vec![2u32; 128 * 128], vec![dd; 128 * 128]);
    for px in 40..88u32 {
        for py in (46..54).chain(74..82) { gdid[(py * 128 + px) as usize] = 3; gdep[(py * 128 + px) as usize] = dt; put4(&mut grgba, 128, px, py, [225, 220, 210, 255]); }
        for py in (43..46).chain(82..85) { gdid[(py * 128 + px) as usize] = 4; gdep[(py * 128 + px) as usize] = dg; put4(&mut grgba, 128, px, py, [70, 68, 70, 255]); }
    }
    assert!(!audit_gingival_chromaticity(128, 128, &grgba, &gdid, &gdep, &inv_g, &GingivaChromaticityConfig { teeth_ids: vec![3], mouth_tongue_ids: vec![4], ..Default::default() }).passed);

    // 5. audit_corneal_catchlight: flat matte pupil/iris -> passed == false.
    let (mut epbr, mut ealb, espec, mut edid, edep) = (vec![40u8; 96 * 96 * 4], vec![40u8; 96 * 96 * 4], vec![22u8; 96 * 96 * 4], vec![1u32; 96 * 96], vec![0.5f32; 96 * 96]);
    for py in 24..72u32 { for px in 12..84u32 {
        let (dx, dy) = (px as f32 - 48.0, py as f32 - 48.0);
        if (dx / 34.0).powi(2) + (dy / 20.0).powi(2) > 1.0 { continue; }
        edid[(py * 96 + px) as usize] = 5;
        let r = (dx * dx + dy * dy).sqrt();
        if r <= 6.5 { put4(&mut ealb, 96, px, py, [10, 10, 12, 255]); put4(&mut epbr, 96, px, py, [14, 14, 16, 255]); }
        else if r <= 15.0 { put4(&mut ealb, 96, px, py, [70, 110, 160, 255]); put4(&mut epbr, 96, px, py, [42, 66, 96, 255]); }
        else { put4(&mut ealb, 96, px, py, [225, 222, 218, 255]); put4(&mut epbr, 96, px, py, [230, 226, 222, 255]); }
    } }
    assert!(!audit_corneal_catchlight(96, 96, &epbr, &ealb, Some(&espec), &edid, &edep, &CornealCatchlightConfig { eye_ids: vec![5], ..Default::default() }).passed);

    // 6. audit_hairline_alpha_veil: darkened translucent forehead veil -> passed == false.
    let (mut halb, mut hnoa, mut hdid, hdep) = (vec![0u8; 64 * 64 * 4], vec![0u8; 64 * 64 * 4], vec![1u32; 64 * 64], vec![0.5f32; 64 * 64]);
    for py in 0..64u32 { for px in 8..56u32 {
        if py < 22 { hdid[(py * 64 + px) as usize] = 7; put4(&mut halb, 64, px, py, [40, 30, 24, 255]); put4(&mut hnoa, 64, px, py, [40, 30, 24, 255]); }
        else { put4(&mut hnoa, 64, px, py, [220, 184, 162, 255]); put4(&mut halb, 64, px, py, if (27..42).contains(&py) { [162, 134, 118, 255] } else { [220, 184, 162, 255] }); }
    } }
    assert!(!audit_hairline_alpha_veil(64, 64, &halb, &hnoa, &hdid, &hdep, &HairlineAlphaVeilConfig { skin_ids: vec![1], scalp_hair_ids: vec![7], ..Default::default() }).passed);

    // 7. audit_hand_proportions: deformed stubby middle finger & thick palm -> passed == false.
    let (mut pos, mut sj, mut sw, mut names, mut heads, mut tails) = (Vec::new(), Vec::new(), Vec::new(), vec!["hand_l".to_owned()], vec![[0.0; 3]], vec![[0.0, 0.116, 0.0]]);
    for yi in 0..=4 { let y = 0.02 + 0.08 * yi as f32 / 4.0; for &(x, z) in &[(-0.044, -0.025), (0.044, -0.025), (0.044, 0.025), (-0.044, 0.025)] { pos.push([x, y, z]); sj.push([0, 0, 0, 0]); sw.push([1.0, 0.0, 0.0, 0.0]); } }
    for (dn, x, lens) in [("thumb", 0.055, [0.040, 0.030, 0.020]), ("index", 0.030, [0.038, 0.024, 0.018]), ("middle", 0.010, [0.032, 0.020, 0.016]), ("ring", -0.010, [0.038, 0.024, 0.018]), ("pinky", -0.030, [0.030, 0.018, 0.014])] {
        let mut y = if dn == "thumb" { 0.025 } else { 0.116 };
        for (k, &l) in lens.iter().enumerate() { names.push(format!("{dn}_{}_l", k + 1)); heads.push([x, y, 0.0]); y += l; tails.push([x, y, 0.0]); }
    }
    let hrep = audit_hand_proportions(&HandProportionsInput { label: "stubby", positions: &pos, indices: &[], skin_joints: &sj, skin_weights: &sw, bone_names: &names, bone_heads: &heads, bone_tails: &tails }, &HandProportionsConfig { side: "l".into(), check_digit_taper: false, ..Default::default() });
    assert!(!hrep.passed && hrep.palm_thick_to_width > 0.45 && hrep.middle_to_palm_ratio < 0.72, "deformed hand: {hrep:?}");

    // 8. audit_aperture_circularity: horizontal slit opening -> passed == false.
    let (mut adid, adep) = (vec![1u32; 96 * 96], vec![0.5f32; 96 * 96]);
    for py in 44..52u32 { for px in 16..80u32 { adid[(py * 96 + px) as usize] = 2; } }
    let arep = audit_aperture_circularity(96, 96, &adid, &adep, &ApertureCircularityConfig { cavity_draw_ids: vec![2], ..Default::default() });
    assert!(!arep.passed && arep.area_px >= 16.0 && arep.circularity < 0.70, "slit aperture must fail: {arep:?}");

    // 9. spec_check_arc: wide arc gap fails + 90-deg rotated margin_thickness_mm is orientation-invariant.
    let mut r_subj = SpecSubjectMesh {
        name: "rot_margin".into(),
        positions: vec![
            // Rim strip along Y facing +X (rotated 90 deg from +Z) with 2.5 mm thick shelf turning along +X.
            [0.0, 0.0, -0.02], [0.0, 0.0, 0.02],
            [0.0025, 0.0, -0.02], [0.0025, 0.0, 0.02],
            [0.0025, 0.010, -0.02], [0.0025, 0.010, 0.02],
            // Back socket sheet sharing border verts 0,1 and extending -X.
            [-0.006, 0.0, -0.02], [-0.006, 0.0, 0.02],
            // Distant target part (12 mm away) to trigger ArcGapProfileMm failure.
            [0.0145, 0.0, -0.02], [0.0145, 0.0, 0.02], [0.0145, 0.010, 0.0],
        ],
        indices: vec![
            0, 2, 3, 0, 3, 1,
            2, 4, 5, 2, 5, 3,
            6, 0, 1, 6, 1, 7,
            8, 9, 10,
        ],
        part_verts: BTreeMap::from([
            ("rim".into(), vec![0, 1, 2, 3, 4, 5]),
            ("sock".into(), vec![0, 1, 6, 7]),
            ("tgt".into(), vec![8, 9, 10]),
        ]),
        ..Default::default()
    };
    r_subj.landmarks.insert("dummy".into(), [0.0; 3]);
    let rot_rep = evaluate_spec_sheet(&r_subj, &SpecSheetV1 {
        name: "rot_arc_test".into(),
        rules: vec![
            SpecRule { id: "ROT_THK".into(), label: "Rotated 2.5mm margin".into(), kind: SpecRuleKind::MarginThicknessMm { a: "part:rim".into(), border_with: "part:sock".into(), min_mm: 2.0, max_mm: 3.0 } },
            SpecRule { id: "WIDE_GAP".into(), label: "14.5mm gap must fail".into(), kind: SpecRuleKind::ArcGapProfileMm { a: "part:rim".into(), b: "part:tgt".into(), border_with: Some("part:sock".into()), samples: 8, max_p95_mm: 2.0, max_worst_mm: 3.0 } },
        ],
    });
    assert!(rot_rep.results[0].passed, "90-deg rotated MarginThicknessMm must pass: {:?}", rot_rep.results[0]);
    assert!(!rot_rep.results[1].passed, "14.5mm ArcGapProfileMm must fail: {:?}", rot_rep.results[1]);
}

#[test]
fn domain4_injected_defects_negative_controls_all_v7_sensors() {
    run_cpu_negative_controls();
    if !specula_gpu::is_available() { eprintln!("SKIPPED domain4 live MCP: no Vulkan GPU"); return; }
    let _g = GPU_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let srv = spawn_server("d4_neg", &[("homo_neg.json", HOMO_NEG_RECIPE)]);
    let mut c = connect_agent(srv.port, "v7_d4");
    call_ok(&mut c, "world_env", j(STUDIO_ENV));
    call_ok(&mut c, "model_build", j(r#"{"recipe":"recipes/homo_neg.json"}"#));
    call_ok(&mut c, "world_spawn", j(r#"{"name":"hero_neg","shape":"model","recipe":"recipes/homo_neg.json","position":[0,0,0]}"#));
    call_ok(&mut c, "world_spawn", j(r#"{"name":"plain_cube","shape":"cube","position":[6,0.5,0]}"#));

    let lm = call_ok(&mut c, "sight_measure", j(r#"{"mode":"spec_check","target_a":"/hero_neg","tile_size":128,"time_s":0.0,"sheet":{"name":"lm","rules":[{"id":"S","kind":"distance_mm","a":"landmark:head.face.glabella","b":"landmark:head.mouth.stomion","target_mm":90.0,"tol_mm":45.0}]}}"#));
    let stom = anchor_v3(&lm.get("spec_check").and_then(|s| s.get("results")).and_then(Json::as_array).unwrap()[0], "anchor_b");
    set_expr(&mut c, "/hero_neg", "angry", SHOUT_AUS);
    let m_eye = [stom[0] + 0.015, stom[1] - 0.005, stom[2] + 0.24];
    open_stream(&mut c, "d4_shout_oo", [384, 384], m_eye, stom, 22.0, &["pbr", "geo_normals", "albedo"]);
    let oo_fail = auto_audit(&mut c, "d4_shout_oo", "viseme_oo_v7", true);
    assert_eq!(oo_fail.get("passed").and_then(Json::as_bool), Some(false), "viseme_oo_v7 on SHOUT must fail: {oo_fail}");
    assert!(oo_fail.get("metrics").and_then(|m| m.get("live_viseme_oo_teeth_px")).and_then(Json::as_u64).unwrap_or(0) > 0, "expected teeth_px > 0 on SHOUT: {oo_fail}");
    assert!(oo_fail.get("auto_pins_added").and_then(Json::as_u64).unwrap_or(0) >= 1);
    call_ok(&mut c, "sight_stream", j(r#"{"action":"close","name":"d4_shout_oo"}"#));

    open_stream(&mut c, "d4_pbr_only", [192, 192], m_eye, stom, 22.0, &["pbr"]);
    for preset in ["zebra_curvature", "lit_shelf", "viseme_oo_v7", "corneal_catchlight", "hairline_veil"] {
        let err_txt = call_err(&mut c, "sight_stream", Json::obj([("action", Json::from("auto_audit")), ("name", Json::from("d4_pbr_only")), ("preset", Json::from(preset))]));
        assert_eq!(j(&err_txt).get("error").and_then(Json::as_str), Some("missing_channel"), "{preset}: {err_txt}");
    }
    call_ok(&mut c, "sight_stream", j(r#"{"action":"close","name":"d4_pbr_only"}"#));
    assert!(!call_err(&mut c, "sight_measure", j(r#"{"mode":"hand_proportions","target_a":"/plain_cube","side":"l"}"#)).is_empty());
    assert_zero_gpu_validation(&mut c);
    c.close();
}
