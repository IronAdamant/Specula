#![cfg(feature = "agent")]
#![forbid(unsafe_code)]

//! Wave 3 cross-domain Sight v5 autonomous proof suite:
//! - Domain 1: hard-surface vehicle fender continuity + painted trim pre-seam overspray band.
//! - Domain 2: procedural tree branch taper monotonicity + sloped terrain tile-seam ridge.
//! - Domain 3: live Vulkan Spearman Sight v5 (`S5-1..S5-6`) + M5-7 crowd LOD tiering.

use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use specula::launch_client::Client;
use specula_anim::facial::{viseme_to_au, Au, AuState, Viseme, ATOMIC_SHAPES, CORRECTIVE_SHAPES};
use specula_anim::math::{qaxis, qnorm};
use specula_anim::rbf::BodyPsdRbfBank;
use specula_core::math::{Mat4, Vec3, Vec4};
use specula_core::{dmath, Json};
use specula_sight::passes::boundary_contrast::{audit_pre_seam_boundary, BoundaryContrastConfig};
use specula_sight::passes::surface_continuity::{audit_surface_continuity, SurfaceContinuityConfig};
use specula_sight::passes::taper_profile::{analyze_polyline_taper, TaperBounds};

const STYLE_JSON: &str = r##"{"style":"ancient_spearman","materials":{
  "skin_warrior":{"color":"#b3907c","roughness":0.98,"specular":0.16,"micro_detail":{"preset":"skin","size":64,"seed":29},"skin":{"preset":"fitzpatrick_3","scatter_strength":0.45,"dual_spec_lobe":0.10}},
  "hair_dark":{"color":"#211610","roughness":0.72,"specular":0.14,"hair":{"sheen":0.16,"anisotropy":0.74,"eumelanin":0.55,"pheomelanin":0.08}},
  "beard_dark":{"color":"#231711","roughness":0.76,"specular":0.12,"hair":{"sheen":0.14,"anisotropy":0.70,"eumelanin":0.50,"pheomelanin":0.10}}
}}"##;

const SPEARMAN_RECIPE: &str = r##"{"recipe":1,"name":"ancient_spearman","lods":[],
  "rig":{"homo":{"sex":"male","stature":1.80,"build":-0.25,"age":20,
    "traits":{"shoulders":0.58,"chest":1.10,"waist":-1.35,"hips":-0.75,"biceps":1.15,"neck":0.85,"thighs":0.65,"calves":0.85},
    "overrides":{"torso_waist":0.91,"torso_hips":0.92,"eye.spacing":0.064,"eye.opening":0.0288,"eye.height":0.0104,"eye.tilt":3.5,"nose.length":0.054,"nose.projection":0.0160,"nose.breadth":0.035,"nose.root":0.014,"mouth.breadth":0.052,"mouth.red_upper":0.0095,"mouth.red_lower":0.0120,"mouth.upper_protrusion":0.0067,"mouth.lower_protrusion":0.0030,"mouth.sulcus_depth":0.0052,"jaw.breadth":0.114,"brow.ridge":0.009,"brow.length":0.0442,"cheek.prominence":0.013,"ear.length":0.0642,"ear.tilt":15.0,"ear.protrusion":0.018,"iris_ratio":0.475},
    "expressions_full":true,"hands":true}},
  "parts":[
    {"name":"body","material":"skin_warrior","shape":{"op":"homo_body","sex":"male","stature":1.80,"build":-0.25,"age":20,
      "traits":{"shoulders":0.58,"chest":1.10,"waist":-1.35,"hips":-0.75,"biceps":1.15,"neck":0.85,"thighs":0.65,"calves":0.85},
      "overrides":{"torso_waist":0.91,"torso_hips":0.92,"eye.spacing":0.064,"eye.opening":0.0288,"eye.height":0.0104,"eye.tilt":3.5,"nose.length":0.054,"nose.projection":0.0160,"nose.breadth":0.035,"nose.root":0.014,"mouth.breadth":0.052,"mouth.red_upper":0.0095,"mouth.red_lower":0.0120,"mouth.upper_protrusion":0.0067,"mouth.lower_protrusion":0.0030,"mouth.sulcus_depth":0.0052,"jaw.breadth":0.114,"brow.ridge":0.009,"brow.length":0.0442,"cheek.prominence":0.013,"ear.length":0.0642,"ear.tilt":15.0,"ear.protrusion":0.018,"iris_ratio":0.475},
      "subdiv":1,"head_detail":true,"muscle":0.85,"stubble":0.72,"expressions_full":true,"hands":true,
      "colors":{"skin":"#b3907c","lip":"#916658","iris":"#3c2616"},"surface_tier":"atlas","atlas_size":1024}},
    {"name":"hair","material":"hair_dark","shape":{"op":"pilus","host":"body","style":"short_crop","cards":true,"length":0.055,"curl":"II","density":1.35,"volume":1.05,"eumelanin":2.45,"pheomelanin":0.12,"lod":0,"seed":41}},
    {"name":"beard","material":"beard_dark","shape":{"op":"pilus","host":"body","style":"full_beard","cards":true,"length":0.044,"curl":"III","density":1.35,"volume":1.02,"eumelanin":2.35,"pheomelanin":0.14,"lod":0,"seed":43}}
  ]}"##;

const CROWD_NPC_RECIPE: &str = r##"{"recipe":1,"name":"crowd_npc","lods":[0.55,0.25,0.12],"collider":"none","rig":{"homo":{"sex":"male","stature":1.80,"expressions_full":true}},"parts":[{"name":"body","material":"skin_warrior","shape":{"op":"homo_body","sex":"male","stature":1.80,"subdiv":0,"expressions_full":true,"surface_tier":"parts"}}]}"##;

const TAPER_ROD_RECIPE: &str = r##"{"recipe":1,"name":"taper_rod","lods":[],"parts":[{"name":"rod","material":"skin_warrior","shape":{"op":"loft","outline":{"sides":16,"radius":1.0},"stations":[[0.055,0.0],[0.044,0.40],[0.032,0.80]]}}]}"##;

fn v3(p: [f64; 3]) -> Json { Json::arr(p.map(Json::from)) }

fn au_state_to_overrides_json(st: &AuState) -> Json {
    let mut pairs = Vec::new();
    for au in Au::ALL {
        let (l, r) = (st.get_l(au), st.get_r(au));
        if (l - r).abs() < 1e-4 {
            if l > 1e-4 { pairs.push((format!("au{}", au.code()), Json::from(f64::from(l)))); }
        } else {
            if l > 1e-4 { pairs.push((format!("au{}_l", au.code()), Json::from(f64::from(l)))); }
            if r > 1e-4 { pairs.push((format!("au{}_r", au.code()), Json::from(f64::from(r)))); }
        }
    }
    Json::obj(pairs)
}

fn revz_camera(w: u32, h: u32, eye_z: f32, fov_deg: f32, near: f32) -> (Mat4, Mat4) {
    let view = Mat4::look_at_rh(Vec3::new(0.0, 0.0, eye_z), Vec3::ZERO, Vec3::Y);
    let proj = Mat4::perspective_vk_reverse_z(fov_deg.to_radians(), w as f32 / h as f32, near);
    let vp = proj * view;
    (vp, vp.inverse().expect("invertible vp"))
}

fn ray_plane_xy(inv: &Mat4, px: u32, py: u32, w: u32, h: u32) -> (f32, f32) {
    let unproj = |z: f32| {
        let nx = ((px as f32 + 0.5) / w as f32) * 2.0 - 1.0;
        let ny = ((py as f32 + 0.5) / h as f32) * 2.0 - 1.0;
        let p = inv.mul_vec4(Vec4::new(nx, ny, z, 1.0));
        [p.x / p.w, p.y / p.w, p.z / p.w]
    };
    let (a, b) = (unproj(1.0), unproj(0.5));
    let t = -a[2] / (b[2] - a[2]);
    (a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t)
}

fn encode_nrm(n: [f32; 3]) -> [u8; 4] {
    let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-8);
    let q = |v: f32| dmath::round(((v / len) * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0) as u8;
    [q(n[0]), q(n[1]), q(n[2]), 255]
}

type HeightfieldBuffers = (Vec<u8>, Vec<u8>, Vec<f32>, Vec<u32>, [[f32; 4]; 4]);

fn render_heightfield(
    w: u32, h: u32, eye_z: f32, fov_deg: f32, near: f32,
    sample: impl Fn(f32, f32) -> Option<(f32, [f32; 3], [u8; 4], u32)>,
) -> HeightfieldBuffers {
    let (vp, inv) = revz_camera(w, h, eye_z, fov_deg, near);
    let n = (w as usize) * (h as usize);
    let (mut nrms, mut alb, mut dep, mut dids) = (vec![0u8; n * 4], vec![0u8; n * 4], vec![0.0f32; n], vec![0u32; n]);
    for py in 0..h {
        for px in 0..w {
            let (x, y) = ray_plane_xy(&inv, px, py, w, h);
            if let Some((z, nrm, rgba, did)) = sample(x, y) {
                let idx = py as usize * w as usize + px as usize;
                let hp = vp.mul_vec4(Vec4::new(x, y, z, 1.0));
                dep[idx] = hp.z / hp.w;
                dids[idx] = did;
                nrms[idx * 4..idx * 4 + 4].copy_from_slice(&encode_nrm(nrm));
                alb[idx * 4..idx * 4 + 4].copy_from_slice(&rgba);
            }
        }
    }
    (nrms, alb, dep, dids, inv.cols)
}

fn build_curved_branch(
    axis: &[[f32; 3]], rings: usize, sides: usize, radius_fn: impl Fn(f32) -> f32,
) -> (Vec<[f32; 3]>, Vec<u32>) {
    let mut cum = vec![0.0f32];
    for i in 1..axis.len() {
        let d = [axis[i][0] - axis[i - 1][0], axis[i][1] - axis[i - 1][1], axis[i][2] - axis[i - 1][2]];
        cum.push(cum[i - 1] + (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt());
    }
    let total = *cum.last().unwrap();
    let (mut pos, mut idx) = (Vec::with_capacity((rings + 1) * sides), Vec::new());
    for r in 0..=rings {
        let t = r as f32 / rings as f32;
        let target = t * total;
        let mut s = 0usize;
        while s + 2 < axis.len() && cum[s + 1] < target { s += 1; }
        let u = ((target - cum[s]) / (cum[s + 1] - cum[s]).max(1e-8)).clamp(0.0, 1.0);
        let c = [0, 1, 2].map(|k| axis[s][k] + (axis[s + 1][k] - axis[s][k]) * u);
        let d = Vec3::new(axis[s + 1][0] - axis[s][0], axis[s + 1][1] - axis[s][1], axis[s + 1][2] - axis[s][2]).normalize();
        let ref_v = if d.x.abs() < 0.9 { Vec3::X } else { Vec3::Z };
        let u_ax = d.cross(ref_v).normalize();
        let v_ax = d.cross(u_ax).normalize();
        let rad = radius_fn(t);
        for k in 0..sides {
            let (sn, cs) = dmath::sin_cos((k as f32 / sides as f32) * std::f32::consts::TAU);
            let p = Vec3::new(c[0], c[1], c[2]) + u_ax * (rad * cs) + v_ax * (rad * sn);
            pos.push([p.x, p.y, p.z]);
        }
    }
    for r in 0..rings {
        for k in 0..sides {
            let (k1, a, b) = ((k + 1) % sides, (r * sides + k) as u32, (r * sides + (k + 1) % sides) as u32);
            let (c, d) = (((r + 1) * sides + k1) as u32, ((r + 1) * sides + k) as u32);
            idx.extend_from_slice(&[a, b, c, a, c, d]);
        }
    }
    (pos, idx)
}

#[test]
fn domain1_vehicle_surface_continuity_and_painted_seam() {
    let (w, h, r) = (128u32, 128u32, 0.28f32);
    let fender = |dent_amp_m: f32| {
        render_heightfield(w, h, 1.0, 35.0, 0.05, |x, y| {
            if x.abs() > 0.20 || y.abs() > 0.20 { return None; }
            let z_cyl = (r * r - x * x).max(1e-4).sqrt();
            let sigma = 0.0042f32;
            let u = y / sigma;
            let g = dmath::exp(-0.5 * u * u);
            let z = z_cyl - 0.10 * y * y + dent_amp_m * g;
            let dz_dx = -x / z_cyl;
            let dz_dy = -0.20 * y + dent_amp_m * (-u / sigma) * g;
            Some((z, [-dz_dx, -dz_dy, 1.0], [198, 46, 40, 255], 1))
        })
    };
    let (n_ok, _, d_ok, id_ok, inv_ok) = fender(0.0);
    let clean = audit_surface_continuity(w, h, &n_ok, &d_ok, Some(&id_ok), &inv_ok, &SurfaceContinuityConfig::default());
    assert!(clean.passed && clean.evaluated_px > 2000, "clean fender must pass: {:?}", clean.failures);

    let (n_bad, _, d_bad, id_bad, inv_bad) = fender(-0.0015);
    let dent = audit_surface_continuity(w, h, &n_bad, &d_bad, Some(&id_bad), &inv_bad, &SurfaceContinuityConfig::default());
    assert!(!dent.passed, "1.5mm fender dent must FAIL: max={}", dent.max_ridge_jump);
    assert!(!dent.hotspots.is_empty(), "fender dent must report hotspots");
    assert!(!dent.ascii_heatmap.trim().is_empty(), "fender dent must emit ASCII heatmap");

    let trim = |overspray_mm: f32| {
        let (seam_y, band_m) = (0.015f32, overspray_mm * 0.001);
        render_heightfield(w, h, 0.22, 30.0, 0.02, |x, y| {
            if x.abs() > 0.09 || y.abs() > 0.09 { return None; }
            if y >= seam_y {
                Some((0.0, [0.0, 0.0, 1.0], [42, 44, 48, 255], 2))
            } else {
                let dark = if band_m > 0.0 && (seam_y - y) < band_m { 0.62 } else { 1.0 };
                let c = |v: f32| dmath::round(v * dark * 255.0) as u8;
                Some((0.0, [0.0, 0.0, 1.0], [c(0.78), c(0.62), c(0.54), 255], 1))
            }
        })
    };
    let (_, a_ok, dp_ok, i_ok, iv_ok) = trim(0.0);
    let trim_ok = audit_pre_seam_boundary(w, h, &a_ok, &dp_ok, &i_ok, &iv_ok, &[1], &[2], &BoundaryContrastConfig::default());
    assert!(trim_ok.passed && trim_ok.boundary_samples > 20, "clean trim seam must pass: {:?}", trim_ok.failures);

    let (_, a_ov, dp_ov, i_ov, iv_ov) = trim(6.0);
    let trim_bad = audit_pre_seam_boundary(w, h, &a_ov, &dp_ov, &i_ov, &iv_ov, &[1], &[2], &BoundaryContrastConfig::default());
    assert!(!trim_bad.passed && trim_bad.pre_seam_band_mm > 3.5, "6mm overspray band must FAIL: mm={}", trim_bad.pre_seam_band_mm);
}

#[test]
fn domain2_tree_branch_taper_and_terrain_seam_ridge() {
    let branch_axis = [[0.0, 0.0, 0.0], [0.04, 0.35, 0.02], [0.10, 0.70, 0.05]];
    let (p_ok, i_ok) = build_curved_branch(&branch_axis, 24, 20, |t| 0.065 * (1.0 - 0.36 * t));
    let clean = analyze_polyline_taper("tree_branch", &p_ok, &i_ok, &branch_axis, 14, 0.12, &TaperBounds::default());
    assert!(clean.passed, "clean tapering branch must pass: {:?}", clean.failures);
    assert!(clean.proximal_width_mm > clean.mid_width_mm && clean.mid_width_mm > clean.distal_width_mm);
    assert_eq!(clean.monotonicity_violations, 0);

    let (p_mut, i_mut) = build_curved_branch(&branch_axis, 24, 20, |t| {
        if t < 0.68 { 0.045 } else { 0.045 + 0.015 * dmath::sin(((t - 0.68) / 0.32) * std::f32::consts::PI) }
    });
    let mutant = analyze_polyline_taper("mutant_branch", &p_mut, &i_mut, &branch_axis, 14, 0.12, &TaperBounds::default());
    assert!(!mutant.passed, "bulbous mutant branch must FAIL");

    let (w, h, slope) = (112u32, 112u32, dmath::tan(55.0f32.to_radians()));
    let terrain = |seam_amp_m: f32| {
        render_heightfield(w, h, 1.0, 35.0, 0.05, |x, y| {
            if x.abs() > 0.16 || y.abs() > 0.16 { return None; }
            let sigma = 0.0042f32;
            let u = x / sigma;
            let g = dmath::exp(-0.5 * u * u);
            let z = 0.35 * x * slope + 0.012 * dmath::sin(5.0 * y) + seam_amp_m * g;
            let dz_dx = 0.35 * slope + seam_amp_m * (-u / sigma) * g;
            let dz_dy = 0.060 * dmath::cos(5.0 * y);
            Some((z, [-dz_dx, -dz_dy, 1.0], [110, 128, 92, 255], 1))
        })
    };
    let (tn_ok, _, td_ok, ti_ok, tiv_ok) = terrain(0.0);
    let smooth = audit_surface_continuity(w, h, &tn_ok, &td_ok, Some(&ti_ok), &tiv_ok, &SurfaceContinuityConfig::default());
    assert!(smooth.passed && smooth.evaluated_px > 1200, "smooth sloped terrain must pass: {:?}", smooth.failures);

    let (tn_bad, _, td_bad, ti_bad, tiv_bad) = terrain(0.0018);
    let ridge = audit_surface_continuity(w, h, &tn_bad, &td_bad, Some(&ti_bad), &tiv_bad, &SurfaceContinuityConfig::default());
    assert!(!ridge.passed && !ridge.hotspots.is_empty(), "terrain tile-seam ridge must FAIL");
}

struct Server { child: Child, port: u16, root: PathBuf, stderr: std::sync::Arc<std::sync::Mutex<Vec<String>>> }
impl Drop for Server {
    fn drop(&mut self) {
        if std::thread::panicking() {
            if let Ok(g) = self.stderr.lock() { eprintln!("--- ENGINE STDERR ---\n{}", g.join("\n")); }
        }
        let _ = self.child.kill(); let _ = self.child.wait(); let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn spawn_server(tag: &str) -> Server {
    let root = std::env::temp_dir().join(format!("specula_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let proj = root.join("project");
    std::fs::create_dir_all(proj.join("assets/recipes")).expect("mkdir");
    std::fs::write(proj.join("assets/style.json"), STYLE_JSON).expect("write style");
    std::fs::write(proj.join("assets/recipes/spearman.json"), SPEARMAN_RECIPE).expect("write recipe");
    std::fs::write(proj.join("assets/recipes/crowd_npc.json"), CROWD_NPC_RECIPE).expect("write crowd recipe");
    std::fs::write(proj.join("assets/recipes/taper_rod.json"), TAPER_ROD_RECIPE).expect("write rod recipe");
    let at = |n: &str| root.join(n).display().to_string();
    let mut child = Command::new(env!("CARGO_BIN_EXE_specula"))
        .args([
            "--headless", "--port", "0", "--tools-default", "core", "--response-format", "detailed", "--reviewer", "sk1",
            "--settings", &at("settings"), "--captures", &at("captures"), "--worlds", &at("worlds"),
            "--cache", &at("cache"), "--trace", &at("trace"), "--project",
        ])
        .arg(&proj).current_dir(&root).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped())
        .spawn().expect("spawn");
    let stderr_buf = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let (tx, rx) = mpsc::channel::<String>();
    let (sink, err) = (stderr_buf.clone(), child.stderr.take().expect("stderr"));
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
    Server { child, port, root, stderr: stderr_buf }
}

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

fn open_stream(c: &mut Client, name: &str, size: [u32; 2], eye: [f64; 3], tgt: [f64; 3], fov: f64, chs: &[&str]) {
    call_ok(c, "sight_stream", Json::obj([
        ("action", Json::from("open")), ("name", Json::from(name)), ("refresh", Json::Bool(true)),
        ("width", Json::from(size[0])), ("height", Json::from(size[1])), ("fov_y_deg", Json::from(fov)),
        ("eye", Json::arr(eye.map(Json::from))), ("target", Json::arr(tgt.map(Json::from))),
        ("channels", Json::arr(chs.iter().map(|&s| Json::from(s)))),
    ]));
}

fn audit_and_close(c: &mut Client, name: &str, eye: [f64; 3], tgt: [f64; 3], fov: f64, preset: &str, roi: Option<[u32; 4]>) -> Json {
    let chs: &[&str] = if preset == "wrist_grip" { &["pbr", "geo_normals"] } else { &["pbr", "geo_normals", "albedo_no_alpha", "orm"] };
    open_stream(c, name, [384, 384], eye, tgt, fov, chs);
    let mut fields = vec![
        ("action", Json::from("auto_audit")), ("name", Json::from(name)),
        ("preset", Json::from(preset)), ("auto_pin", Json::Bool(true)),
    ];
    if let Some(r) = roi { fields.push(("roi", Json::arr(r.map(Json::from)))); }
    if preset == "back_trap" {
        let mut loops: Vec<Json> = specula_sight::EXEMPT_CREASE_LOOPS.iter().map(|&s| Json::from(s)).collect();
        loops.push(Json::from("face.neck"));
        fields.push(("exempt_crease_loops", Json::arr(loops)));
    } else if preset == "eye_macro" {
        fields.push(("exempt_crease_loops", Json::arr([Json::from("face.eyelid_crease")])));
    }
    let res = call_ok(c, "sight_stream", Json::obj(fields));
    let _ = call_ok(c, "sight_stream", Json::obj([("action", Json::from("close")), ("name", Json::from(name))]));
    res
}

#[test]
fn domain3_live_vulkan_spearman_sight_v5_and_crowd_lod() {
    // M5-7 66/13 = 79 blendshape + Quaternion-RBF contract check (runs on all hosts).
    assert_eq!(ATOMIC_SHAPES.len(), 66);
    assert_eq!(CORRECTIVE_SHAPES.len(), 13);
    let rbf = BodyPsdRbfBank::standard();
    let rest_w = rbf.evaluate_body_6(None, None, None, None, None, None);
    assert!(rest_w.iter().all(|&w| w == 0.0));
    let raise_q = qnorm(qaxis([0.0, 0.0, 1.0], 75.0));
    let raised = rbf.evaluate_body_6(None, None, Some(raise_q), None, None, None);
    assert!(raised[2] > 0.90, "shoulderRaisePadL RBF expected >0.90, got {}", raised[2]);

    if !specula_gpu::is_available() {
        eprintln!("skipping domain3 live Vulkan proof: no Vulkan GPU available");
        return;
    }

    let srv = spawn_server("v5_proof");
    let mut c = Client::new(srv.port, false, Duration::from_secs(180));
    c.connect("sight_v5_proof").expect("connect");
    call_ok(&mut c, "agent_hello", Json::obj([("name", Json::from("sk1")), ("role", Json::from("sight_skeptic"))]));
    call_ok(&mut c, "tools_activate", Json::obj([("tools", Json::arr([Json::from("trace")])), ("schemas", Json::Bool(false))]));
    call_ok(&mut c, "world_env", Json::obj([("sun_direction", v3([-0.4, -0.8, -0.5])), ("shadow", Json::obj([("enabled", Json::Bool(true))]))]));
    call_ok(&mut c, "model_build", Json::obj([("recipe", Json::from("recipes/spearman.json"))]));
    call_ok(&mut c, "model_build", Json::obj([("recipe", Json::from("recipes/taper_rod.json"))]));
    let hero_id = call_ok(&mut c, "world_spawn", Json::obj([
        ("name", Json::from("hero")), ("shape", Json::from("model")),
        ("recipe", Json::from("recipes/spearman.json")), ("position", v3([0.0, 0.0, 0.0])),
    ])).get("id").and_then(Json::as_u64).expect("hero id");
    call_ok(&mut c, "world_spawn", Json::obj([
        ("name", Json::from("taper_rod")), ("shape", Json::from("model")),
        ("recipe", Json::from("recipes/taper_rod.json")), ("position", v3([2.5, 0.0, 0.0])),
    ]));

    // 1. S5-3 chain_bones taper (index & free thumb MCP..tip, excluding embedded 1st metacarpal
    // inside the teardrop thenar eminence) AND unrigged axis_segments taper must PASS cleanly.
    let mut gate_failures = Vec::new();
    for (bones, r_b) in [(&["index_1_r", "index_2_r", "index_3_r"][..], 0.028), (&["thumb_2_r", "thumb_3_r"][..], 0.032)] {
        let m = call_ok(&mut c, "sight_measure", Json::obj([
            ("target_a", Json::from("/hero")), ("chain_bones", Json::arr(bones.iter().map(|&b| Json::from(b)))),
            ("slices", Json::from(12)), ("r_bound_m", Json::from(r_b)),
        ]));
        if m.get("taper").and_then(|t| t.get("passed")).and_then(Json::as_bool) != Some(true) {
            gate_failures.push(format!("chain {bones:?}: {m}"));
        }
    }
    let axis_m = call_ok(&mut c, "sight_measure", Json::obj([
        ("target_a", Json::from("/taper_rod")),
        ("axis_segments", Json::arr([v3([2.5, 0.05, 0.0]), v3([2.5, 0.40, 0.0]), v3([2.5, 0.75, 0.0])])),
        ("slices", Json::from(12)), ("r_bound_m", Json::from(0.09)),
    ]));
    assert_eq!(axis_m.get("taper").and_then(|t| t.get("passed")).and_then(Json::as_bool), Some(true), "axis_segments failed: {axis_m}");
    assert_eq!(axis_m.get("taper").and_then(|t| t.get("monotonicity_violations")).and_then(Json::as_u64), Some(0));

    // 2. Structured missing_channel error + live sight_clarify shadow ablation proof.
    open_stream(&mut c, "pbr_only", [64, 64], [0.0, 1.72, 0.42], [0.0, 1.70, 0.04], 34.0, &["pbr"]);
    let miss = c.call("sight_stream", Json::obj([
        ("action", Json::from("auto_audit")), ("name", Json::from("pbr_only")), ("preset", Json::from("hairline")),
    ])).expect("missing_channel call");
    assert!(miss.is_error, "expected missing_channel error, got: {}", miss.text);
    let mp = Json::parse(&miss.text).expect("parse missing_channel");
    assert_eq!(mp.get("error").and_then(Json::as_str), Some("missing_channel"));
    assert_eq!(mp.get("channel").and_then(Json::as_str), Some("albedo_no_alpha"));
    let _ = call_ok(&mut c, "sight_stream", Json::obj([("action", Json::from("close")), ("name", Json::from("pbr_only"))]));

    let clar = call_ok(&mut c, "sight_clarify", Json::obj([
        ("eye", v3([0.14, 1.685, 0.65])), ("target", v3([0.0, 1.645, 0.04])),
        ("fov_y_deg", Json::from(25.0)), ("width", Json::from(256)), ("height", Json::from(256)),
        ("roi", Json::arr([96, 96, 64, 64].map(Json::from))),
    ]));
    let cl = clar.get("clarify").expect("clarify report");
    assert!(cl.get("shadow_delta").and_then(Json::as_f64).is_some_and(f64::is_finite), "missing shadow_delta: {cl}");
    assert!(cl.get("primary_cause").and_then(Json::as_str).is_some_and(|s| !s.is_empty()), "missing primary_cause: {cl}");
    assert_eq!(clar.get("diff_ascii").and_then(|d| d.get("cols")).and_then(Json::as_u64), Some(16));

    // 3. Live-Vulkan S5-4/S5-6 auto_audit gates across all 8 presets with non-zero coverage checks.
    let cov_u64 = |j: &Json, path: &[&str]| -> u64 {
        let mut cur = j;
        for k in path { cur = match cur.get(k) { Some(v) => v, None => return 0 }; }
        cur.as_u64().unwrap_or(0)
    };
    for (name, eye, tgt, fov, preset, roi, cov_path) in [
        ("gen", [2.5, 0.45, 0.72], [2.5, 0.45, 0.0], 34.0, "general", Some([168, 112, 48, 160]), &["metrics", "evaluated_px"][..]),
        ("back", [0.0, 1.46, -0.82], [0.0, 1.40, 0.0], 38.0, "back_trap", None, &["metrics", "evaluated_px"][..]),
        ("hair", [0.0, 1.72, 0.42], [0.0, 1.70, 0.04], 34.0, "hairline", None, &["metrics", "boundary_samples"][..]),
        ("crown", [0.0, 1.76, -0.45], [0.0, 1.72, 0.0], 36.0, "crown_shingle", None, &["metrics", "hair_px"][..]),
        ("eye", [0.032, 1.675, 0.36], [0.032, 1.675, 0.08], 22.0, "eye_macro", Some([24, 24, 300, 336]), &["metrics", "evaluated_px"][..]),
        ("wrist", [-0.56, 0.99, 0.28], [-0.56, 0.97, 0.02], 26.0, "wrist_grip", Some([96, 96, 192, 192]), &["metrics", "evaluated_px"][..]),
    ] {
        let r = audit_and_close(&mut c, name, eye, tgt, fov, preset, roi);
        assert!(cov_u64(&r, cov_path) > 0, "{preset} had zero coverage at {cov_path:?}: {r}");
        if r.get("passed").and_then(Json::as_bool) != Some(true) || r.get("auto_pins_added").and_then(Json::as_u64) != Some(0) {
            gate_failures.push(format!("{preset}: {r}"));
        }
    }

    // VISEME OO live GPU-blendshape audit (canonical `viseme_to_au(Viseme::O, 1.0)` — zero drift).
    let vis_oo = au_state_to_overrides_json(&viseme_to_au(Viseme::O, 1.0));
    call_ok(&mut c, "anim_expression", Json::obj([
        ("id", Json::from(hero_id)), ("preset", Json::from("neutral")), ("intensity", Json::from(1.0)),
        ("asymmetry", Json::from(0.0)), ("micro_life", Json::from(false)), ("blend_s", Json::from(0.0)),
        ("au_overrides", vis_oo),
    ]));
    let voo = audit_and_close(&mut c, "voo", [0.0, 1.675, 0.65], [0.0, 1.645, 0.04], 24.0, "viseme_oo", None);
    assert!(cov_u64(&voo, &["metrics", "oral_aperture_px"]) > 0, "viseme_oo oral_aperture_px == 0: {voo}");
    assert!(cov_u64(&voo, &["metrics", "cheek_continuity", "evaluated_px"]) > 0, "viseme_oo cheek evaluated_px == 0: {voo}");
    if voo.get("passed").and_then(Json::as_bool) != Some(true) || voo.get("auto_pins_added").and_then(Json::as_u64) != Some(0) {
        gate_failures.push(format!("viseme_oo: {voo}"));
    }

    // SHOUTING RAGE: chin_beard must PASS cleanly, foreign agent auto_audit MUST be denied, and
    // viseme_oo negative control on open shout teeth MUST fail with an EngineMeasured spatial pin.
    call_ok(&mut c, "anim_expression", Json::obj([
        ("id", Json::from(hero_id)), ("preset", Json::from("angry")), ("intensity", Json::from(1.0)),
        ("asymmetry", Json::from(0.0)), ("micro_life", Json::from(false)), ("blend_s", Json::from(0.0)),
        ("au_overrides", Json::obj([
            ("au17", Json::from(0.55)), ("au23", Json::from(0.0)), ("au24", Json::from(0.0)),
            ("au10", Json::from(1.0)), ("au16", Json::from(1.0)), ("au20", Json::from(0.95)),
            ("au25", Json::from(1.0)), ("au26", Json::from(0.75)), ("au27", Json::from(1.0)),
        ])),
    ]));
    open_stream(&mut c, "shout", [384, 384], [0.14, 1.685, 0.65], [0.0, 1.645, 0.04], 25.0, &["pbr", "geo_normals", "albedo_no_alpha", "orm"]);
    let mut b2 = Client::new(srv.port, false, Duration::from_secs(90));
    b2.connect("foreign_builder").expect("b2 connect");
    call_ok(&mut b2, "agent_hello", Json::obj([("name", Json::from("b2")), ("role", Json::from("builder"))]));
    call_ok(&mut b2, "tools_activate", Json::obj([("tools", Json::arr([Json::from("sight_lab")])), ("schemas", Json::Bool(false))]));
    let b2_audit = b2.call("sight_stream", Json::obj([
        ("action", Json::from("auto_audit")), ("name", Json::from("shout")), ("preset", Json::from("chin_beard")),
    ])).expect("b2 auto_audit");
    assert!(b2_audit.is_error && b2_audit.text.contains("stream_access_denied"), "foreign auto_audit must be denied: {}", b2_audit.text);
    b2.close();

    let beard = call_ok(&mut c, "sight_stream", Json::obj([
        ("action", Json::from("auto_audit")), ("name", Json::from("shout")),
        ("preset", Json::from("chin_beard")), ("auto_pin", Json::Bool(true)),
    ]));
    assert!(cov_u64(&beard, &["metrics", "beard_px"]) > 0, "chin_beard beard_px == 0: {beard}");
    if beard.get("passed").and_then(Json::as_bool) != Some(true) || beard.get("auto_pins_added").and_then(Json::as_u64) != Some(0) {
        gate_failures.push(format!("chin_beard: {beard}"));
    }
    let neg = call_ok(&mut c, "sight_stream", Json::obj([
        ("action", Json::from("auto_audit")), ("name", Json::from("shout")),
        ("preset", Json::from("viseme_oo")), ("auto_pin", Json::Bool(true)),
    ]));
    assert_eq!(neg.get("passed").and_then(Json::as_bool), Some(false), "shout teeth negative control must fail: {neg}");
    assert!(neg.get("auto_pins_added").and_then(Json::as_u64).unwrap_or(0) >= 1, "must add EngineMeasured pin: {neg}");
    let pin0 = neg.get("pins").and_then(Json::as_array).and_then(|a| a.first()).expect("pin0");
    assert_eq!(pin0.get("provenance").and_then(Json::as_str), Some("engine_measured"));
    let _ = call_ok(&mut c, "sight_stream", Json::obj([("action", Json::from("close")), ("name", Json::from("shout"))]));

    // 4. Live Vulkan M5-7 crowd LOD tiering + zero Vulkan validation incidents check.
    call_ok(&mut c, "model_build", Json::obj([("recipe", Json::from("recipes/crowd_npc.json"))]));
    let npc_id = call_ok(&mut c, "world_spawn", Json::obj([
        ("name", Json::from("distant_npc")), ("shape", Json::from("model")),
        ("recipe", Json::from("recipes/crowd_npc.json")),
        ("position", Json::arr([Json::from(2.5), Json::from(0.0), Json::from(-35.0)])),
    ])).get("id").and_then(Json::as_u64).expect("npc id");
    call_ok(&mut c, "anim_expression", Json::obj([
        ("id", Json::from(npc_id)), ("preset", Json::from("angry")), ("intensity", Json::from(1.0)),
        ("asymmetry", Json::from(0.0)), ("micro_life", Json::from(false)), ("blend_s", Json::from(0.0)),
    ]));
    open_stream(&mut c, "crowd", [256, 256], [0.0, 1.4, 2.2], [0.0, 1.4, 0.0], 50.0, &["pbr", "geo_normals"]);
    let info = call_ok(&mut c, "engine_info", Json::obj([("response_format", Json::from("detailed"))]));
    let hist = info.get("models").and_then(|m| m.get("last_capture")).and_then(|c| c.get("lod_histogram")).and_then(Json::as_array).expect("lod_histogram");
    let lod0 = hist.first().and_then(Json::as_u64).unwrap_or(0);
    let lod23 = hist.get(2).and_then(Json::as_u64).unwrap_or(0) + hist.get(3).and_then(Json::as_u64).unwrap_or(0);
    if lod0 < 1 || lod23 < 1 {
        gate_failures.push(format!("crowd_lod: expected hero LOD0 and distant_npc LOD2/3, got histogram {hist:?}"));
    }
    let _ = call_ok(&mut c, "sight_stream", Json::obj([("action", Json::from("close")), ("name", Json::from("crowd"))]));
    let gpu_val = call_ok(&mut c, "trace_incidents", Json::obj([("code", Json::from("gpu.validation"))]));
    assert_eq!(gpu_val.get("matched").and_then(Json::as_u64), Some(0), "Vulkan validation errors detected: {gpu_val}");
    c.close();
    assert!(gate_failures.is_empty(), "live Vulkan Sight v5 gate failures:\n{}", gate_failures.join("\n"));
}
