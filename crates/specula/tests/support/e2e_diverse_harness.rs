//! Shared CPU + Live-Vulkan test harness utilities for `e2e_diverse_models.rs`:
//! - Headless Vulkan MCP server lifecycle, PNG capture & zero-validation assertions
//! - Deterministic CPU FACS expression posing, grip IK solving, and posed `HandProportionsInput`
//! - Pixel-aligned software ID/depth rasterizer matching `Camera::view_proj`
//! - 3-axis SO(3) + translation + uniform-scale mesh transformer for mathematical invariance checks

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{atomic::{AtomicU64, Ordering}, mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use specula::launch_client::Client;
use specula::sight::Camera;
use specula_anim::facial::{preset_au, solve_blendshape_weights, Au, AuState, FaceBones};
use specula_anim::interact::{solve_scene, GripKind, HandSide, InteractActor, InteractionContract};
use specula_anim::math::{compose, qaxis, qmul, qrot, Affine};
use specula_anim::secondary::WindField;
use specula_anim::Skeleton;
use specula_asset_ir::{AssetIR, SkinWeightsIR};
use specula_core::math::{Vec3, Vec4};
use specula_core::{dmath, png, Json};
use specula_model::{build_with_cache, math3, BuildParams, Model, ModelLandmark, StageCache, Style};
use specula_sight::geom::skin_positions_live;
use specula_sight::passes::semantic_optical::{classify_part, SemanticClass};
use specula_sight::{
    audit_hand_proportions, audit_specular_craft_multi, ContactPartMesh, HandProportionsConfig,
    HandProportionsInput, HandProportionsReport, SpecularCraftConfig, SpecularCraftFrame,
    SpecularCraftReport,
};

pub static GPU_LOCK: Mutex<()> = Mutex::new(());
static SRV_SEQ: AtomicU64 = AtomicU64::new(0);

pub struct Server {
    child: Child,
    pub port: u16,
    root: PathBuf,
    stderr: Arc<Mutex<Vec<String>>>,
}

impl Drop for Server {
    fn drop(&mut self) {
        if std::thread::panicking() {
            if let Ok(g) = self.stderr.lock() {
                eprintln!("--- E2E DIVERSE STDERR ---\n{}", g.join("\n"));
            }
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

pub fn spawn_server(tag: &str, style_json: &str, recipes: &[(&str, &str)]) -> Server {
    let root = std::env::temp_dir().join(format!(
        "specula_e2e_div_{tag}_{}_{}",
        std::process::id(),
        SRV_SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&root);
    let proj = root.join("project");
    std::fs::create_dir_all(proj.join("assets/recipes")).expect("mkdir recipes");
    std::fs::write(proj.join("assets/style.json"), style_json).expect("write style");
    for &(name, src) in recipes {
        std::fs::write(proj.join(format!("assets/recipes/{name}")), src).expect("write recipe");
    }
    let at = |n: &str| root.join(n).display().to_string();
    let mut child = Command::new(env!("CARGO_BIN_EXE_specula"))
        .args([
            "--headless", "--port", "0", "--tools-default", "core", "--response-format",
            "detailed", "--reviewer", "sk1", "--settings", &at("settings"), "--captures",
            &at("captures"), "--worlds", &at("worlds"), "--cache", &at("cache"), "--trace",
            &at("trace"), "--project",
        ])
        .arg(&proj)
        .current_dir(&root)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn specula");
    let (stderr, (tx, rx)) = (Arc::new(Mutex::new(Vec::new())), mpsc::channel::<String>());
    let (sink, err) = (stderr.clone(), child.stderr.take().expect("stderr"));
    let mut srv = Server { child, port: 0, root, stderr };
    std::thread::spawn(move || {
        for line in BufReader::new(err).lines().map_while(Result::ok) {
            if let Ok(mut g) = sink.lock() { g.push(line.clone()); }
            let _ = tx.send(line);
        }
    });
    let deadline = Instant::now() + Duration::from_secs(90);
    srv.port = loop {
        if let Ok(Some(st)) = srv.child.try_wait() {
            panic!("engine exited early: {st}");
        }
        let rem = deadline.saturating_duration_since(Instant::now());
        assert!(!rem.is_zero(), "timed out waiting for MCP port");
        if let Ok(line) = rx.recv_timeout(rem.min(Duration::from_millis(200))) {
            if let Some(p) = line.find("MCP at http://127.0.0.1:").and_then(|pos| {
                line[pos + 24..].chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse::<u16>().ok()
            }) {
                std::thread::spawn(move || for _ in rx {});
                break p;
            }
        }
    };
    srv
}

pub fn j(s: &str) -> Json { Json::parse(s).expect("valid static JSON") }
pub fn v3(p: [f64; 3]) -> Json { Json::arr(p.map(Json::from)) }

pub fn call_ok(c: &mut Client, tool: &str, args: Json) -> Json {
    let deadline = Instant::now() + Duration::from_secs(240);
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

pub fn connect_agent(port: u16, name: &str) -> Client {
    let mut c = Client::new(port, false, Duration::from_secs(240));
    c.connect(name).expect("connect");
    call_ok(&mut c, "agent_hello", Json::obj([("name", Json::from(name)), ("role", Json::from("builder"))]));
    call_ok(&mut c, "tools_activate", j(r#"{"tools":["anim","trace"],"schemas":false}"#));
    call_ok(&mut c, "time_control", j(r#"{"action":"pause"}"#));
    c
}

pub fn capture_image(c: &mut Client, eye: [f64; 3], tgt: [f64; 3], fov: f64, w: u32, h: u32, form: Option<&str>) -> png::Image {
    let mut fs = vec![
        ("eye", v3(eye)), ("target", v3(tgt)), ("fov_y_deg", Json::from(fov)),
        ("width", Json::from(w)), ("height", Json::from(h)), ("time_s", Json::from(0.0)),
    ];
    if let Some(f) = form { fs.push(("form", Json::from(f))); }
    let (ans, imgs) = c.call_with_images("sight_frame", Json::obj(fs)).expect("sight_frame");
    assert!(!ans.is_error, "sight_frame({form:?}): {}", ans.text);
    let raw = imgs.into_iter().next().unwrap_or_else(|| {
        let resp = Json::parse(&ans.text).expect("resp");
        std::fs::read(
            resp.get("image")
                .and_then(|im| im.get("path").and_then(Json::as_str).or_else(|| im.as_str()))
                .expect("image path"),
        )
        .expect("read png")
    });
    png::decode(&raw).expect("decode png")
}

pub fn capture_rgba(c: &mut Client, eye: [f64; 3], tgt: [f64; 3], fov: f64, w: u32, h: u32, form: Option<&str>) -> Vec<u8> {
    capture_image(c, eye, tgt, fov, w, h, form).rgba
}

pub fn gpu_validation_count(c: &mut Client) -> u64 {
    call_ok(c, "trace_incidents", j(r#"{"code":"gpu.validation"}"#))
        .get("matched").and_then(Json::as_u64).unwrap_or(99)
}

pub fn out_dir() -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/e2e_diverse_models");
    std::fs::create_dir_all(&dir).expect("mkdir target/e2e_diverse_models");
    dir
}

pub fn build_with_fresh_cache_bench(recipe: &str, style: &Style) -> (Model, Skeleton, AssetIR, u64, u64, f64, f64, usize, u64) {
    let cache = StageCache::with_defaults();
    let params = BuildParams::new(style);
    let t0 = Instant::now();
    let cold = build_with_cache(recipe, &params, &cache).expect("cold build");
    let cold_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let t1 = Instant::now();
    let warm = build_with_cache(recipe, &params, &cache).expect("warm build");
    let warm_ms = t1.elapsed().as_secs_f64() * 1000.0;
    let stats = cache.stats();
    let total_hits: u64 = stats.hits.iter().sum();
    let warm_hash = warm.hash;
    let skel = Skeleton::from_rig(warm.rig.as_ref().expect("rig")).expect("skel");
    let ir = AssetIR::from_specula_model(&warm, Some(&skel)).expect("ir");
    (warm, skel, ir, cold.hash, cold.hash ^ warm_hash, cold_ms, warm_ms, stats.bytes_used, total_hits)
}

pub fn eval_and_skin(
    ir: &AssetIR,
    lib: Option<&specula_model::morph::BlendshapeLibrary>,
    skel: &Skeleton,
    wmap: &BTreeMap<String, f32>,
    model_bones: &[Affine],
) -> Vec<[f32; 3]> {
    let mut morphed = ir.clone();
    if let Some(bs) = lib {
        let mut nrms = ir.geometry.normals.clone();
        bs.eval_library_cpu(wmap, &mut morphed.geometry.positions, Some(&mut nrms));
        morphed.geometry.normals = nrms;
    }
    let mut skin = Vec::with_capacity(skel.len());
    skel.skin_matrices(model_bones, &mut skin);
    skin_positions_live(
        &morphed,
        &skin.iter().map(Affine::to_cols_array).collect::<Vec<_>>(),
        Affine::IDENTITY.to_cols_array(),
    )
}

pub fn pose_fury(
    ir: &AssetIR,
    lib: Option<&specula_model::morph::BlendshapeLibrary>,
    skel: &Skeleton,
    overrides: &[(Au, f32)],
) -> (Vec<[f32; 3]>, Vec<Affine>) {
    let mut st = preset_au("angry").expect("angry");
    for &(au, v) in overrides { st.set(au, v); }
    st.clamp_all();
    let (mut deltas, mut pose, mut mb) = (Vec::new(), skel.rest_pose(), Vec::with_capacity(skel.len()));
    FaceBones::of(skel).solve_hybrid(&st, None, &mut deltas);
    FaceBones::apply_to_pose(&deltas, &mut pose);
    skel.model_space(&pose, &mut mb);
    let pos = eval_and_skin(ir, lib, skel, &solve_blendshape_weights(&st, [0.0; 2], [0.0; 2]).to_weight_map(1e-4), &mb);
    (pos, mb)
}

pub fn pose_grip_r(
    ir: &AssetIR,
    lib: Option<&specula_model::morph::BlendshapeLibrary>,
    skel: &Skeleton,
    landmarks: &[ModelLandmark],
    radius_m: f32,
    target_pos: [f32; 3],
) -> (Vec<[f32; 3]>, Vec<Affine>) {
    let prop_lms = [ModelLandmark {
        name: "prop.grip".into(), bone_idx: None, pos: [0.0; 3],
        frame: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], radius_m,
    }];
    let grip = [InteractionContract::Grip {
        hand: HandSide::Right, target_entity: 2, target_landmark: "prop.grip".into(),
        grip_kind: GripKind::Power, grip_shape: None, grip_radius_m: radius_m, thumb_oppose: true, pole_hint: None,
    }];
    let mut actors = [
        InteractActor {
            entity_id: 1, world_transform: Affine::IDENTITY, skeleton: Some(skel),
            base_pose: Some(skel.rest_pose()), landmarks, parent_socket: None, interactions: &grip,
            facial: None, time_s: 0.0, lip_flap: 0.0, secondary: None, wind: WindField::calm(), secondary_dt_s: 0.0,
        },
        InteractActor {
            entity_id: 2, world_transform: Affine::translate(target_pos), skeleton: None,
            base_pose: None, landmarks: &prop_lms, parent_socket: None, interactions: &[],
            facial: None, time_s: 0.0, lip_flap: 0.0, secondary: None, wind: WindField::calm(), secondary_dt_s: 0.0,
        },
    ];
    let actor = &solve_scene(&mut actors).actors[&1];
    assert!(actor.grips[0].has_hand_bones && !actor.grips[0].missing_target, "grip solve failed");
    let pos = eval_and_skin(ir, lib, skel, &solve_blendshape_weights(&AuState::zero(), [0.0, 1.0], [0.0, 1.0]).to_weight_map(1e-4), &actor.model_bones);
    (pos, actor.model_bones.clone())
}

pub fn eval_hand_proportions_posed(
    label: &str,
    ir: &AssetIR,
    posed_pos: &[[f32; 3]],
    skel: &Skeleton,
    model_bones: &[Affine],
    side: &str,
    is_gripped: bool,
) -> HandProportionsReport {
    let (joints, weights) = match ir.geometry.skin.as_ref().expect("skin") {
        SkinWeightsIR::Four { joints, weights } => (joints.clone(), weights.clone()),
        SkinWeightsIR::Eight { joints, weights } => (
            joints.iter().map(|j| [j[0], j[1], j[2], j[3]]).collect(),
            weights.iter().map(|w| [w[0], w[1], w[2], w[3]]).collect(),
        ),
    };
    let mut heads = Vec::with_capacity(skel.len());
    let mut tails = Vec::with_capacity(skel.len());
    for i in 0..skel.len() {
        let skin_i = compose(&model_bones[i], &skel.inverse_bind[i]);
        heads.push(skin_i.apply_point(skel.heads[i]));
        tails.push(skin_i.apply_point(skel.tails[i]));
    }
    let inp = HandProportionsInput {
        label, positions: posed_pos, indices: &ir.geometry.indices,
        skin_joints: &joints, skin_weights: &weights,
        bone_names: &skel.names, bone_heads: &heads, bone_tails: &tails,
    };
    audit_hand_proportions(&inp, &HandProportionsConfig { side: side.into(), is_gripped, ..Default::default() })
}

pub type RasterMasks = (Vec<u32>, Vec<f32>, [[f32; 4]; 4], BTreeMap<u32, SemanticClass>);

pub fn rasterize_masks(
    ir: &AssetIR,
    pos: &[[f32; 3]],
    eye: [f64; 3],
    tgt: [f64; 3],
    fov: f64,
    w: u32,
    h: u32,
) -> RasterMasks {
    let vp = Camera::new(
        Vec3::new(eye[0] as f32, eye[1] as f32, eye[2] as f32),
        Vec3::new(tgt[0] as f32, tgt[1] as f32, tgt[2] as f32),
        fov as f32,
    )
    .view_proj(w, h);
    let (inv, wu, hu, n) = (vp.inverse().expect("inv").cols, w as usize, h as usize, (w * h) as usize);
    let (mut dids, mut depth, mut cls_map, tris) = (vec![0u32; n], vec![0.0f32; n], BTreeMap::new(), ir.geometry.indices.as_chunks::<3>().0);
    let proj = |p: [f32; 3]| -> Option<[f32; 3]> {
        let h4 = vp.mul_vec4(Vec4::new(p[0], p[1], p[2], 1.0));
        if !h4.w.is_finite() || h4.w <= 1e-4 { return None; }
        let (x, y, z) = (h4.x / h4.w, h4.y / h4.w, h4.z / h4.w);
        (z > 0.0 && z <= 1.0).then_some([(x * 0.5 + 0.5) * w as f32, (y * 0.5 + 0.5) * h as f32, z])
    };
    for (si, sm) in ir.geometry.submeshes.iter().enumerate() {
        let did = (si + 1) as u32;
        let cls = classify_part(&sm.name, ir.materials.get(sm.material_index).map_or("", |m| m.name.as_str()));
        cls_map.insert(did, cls);
        let (s, e) = (((sm.first_index as usize) / 3).min(tris.len()), (((sm.first_index + sm.index_count) as usize) / 3).min(tris.len()));
        for &t in &tris[s..e] {
            let (Some(a), Some(b), Some(c)) = (proj(pos[t[0] as usize]), proj(pos[t[1] as usize]), proj(pos[t[2] as usize])) else { continue };
            let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
            if if cls.is_alpha_hair() { area.abs() < 1e-5 } else { area > -1e-5 } { continue; }
            let inv_a = 1.0 / area;
            let (x0, x1) = (a[0].min(b[0]).min(c[0]).floor().max(0.0) as usize, a[0].max(b[0]).max(c[0]).ceil().min(wu as f32 - 1.0) as usize);
            let (y0, y1) = (a[1].min(b[1]).min(c[1]).floor().max(0.0) as usize, a[1].max(b[1]).max(c[1]).ceil().min(hu as f32 - 1.0) as usize);
            for py in y0..=y1 {
                let fy = py as f32 + 0.5;
                for px in x0..=x1 {
                    let fx = px as f32 + 0.5;
                    let w0 = ((b[0] - fx) * (c[1] - fy) - (b[1] - fy) * (c[0] - fx)) * inv_a;
                    let w1 = ((c[0] - fx) * (a[1] - fy) - (c[1] - fy) * (a[0] - fx)) * inv_a;
                    let w2 = 1.0 - w0 - w1;
                    if w0 >= -1e-4 && w1 >= -1e-4 && w2 >= -1e-4 {
                        let z = w0 * a[2] + w1 * b[2] + w2 * c[2];
                        let gi = py * wu + px;
                        if z > depth[gi] { depth[gi] = z; dids[gi] = did; }
                    }
                }
            }
        }
    }
    (dids, depth, inv, cls_map)
}

pub fn extract_contact_parts(ir: &AssetIR, pos: &[[f32; 3]], nrms: &[[f32; 3]]) -> Vec<ContactPartMesh> {
    let mut grouped: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (si, sm) in ir.geometry.submeshes.iter().enumerate() {
        grouped.entry(sm.name.clone()).or_default().push(si);
    }
    let mut out = Vec::new();
    for (name, sms) in grouped {
        let (mut remap, mut p_out, mut n_out, mut i_out) = (BTreeMap::<u32, u32>::new(), Vec::new(), Vec::new(), Vec::new());
        for si in sms {
            let sm = &ir.geometry.submeshes[si];
            let s = (sm.first_index as usize).min(ir.geometry.indices.len());
            let slice = &ir.geometry.indices[s..s.saturating_add(sm.index_count as usize).min(ir.geometry.indices.len())];
            if slice.len() < 3 { continue; }
            for &vi in slice {
                let Some(&p) = pos.get(vi as usize) else { continue };
                let ni = *remap.entry(vi).or_insert_with(|| {
                    let id = p_out.len() as u32;
                    p_out.push(p);
                    if let Some(&n) = nrms.get(vi as usize) { n_out.push(n); }
                    id
                });
                i_out.push(ni);
            }
        }
        if i_out.len() >= 3 {
            out.push(ContactPartMesh { name, positions: p_out, normals: n_out, indices: i_out });
        }
    }
    out
}

pub fn transform_se3_scale(
    pos: &[[f32; 3]],
    nrms: &[[f32; 3]],
    euler_deg: [f32; 3],
    translate: [f32; 3],
    scale: f32,
) -> (Vec<[f32; 3]>, Vec<[f32; 3]>, [f32; 4]) {
    let q = qmul(qmul(qaxis([0.0, 0.0, 1.0], euler_deg[2]), qaxis([0.0, 1.0, 0.0], euler_deg[1])), qaxis([1.0, 0.0, 0.0], euler_deg[0]));
    let tp: Vec<[f32; 3]> = pos.iter().map(|&p| math3::add(math3::scale(qrot(q, p), scale), translate)).collect();
    let tn: Vec<[f32; 3]> = nrms.iter().map(|&n| math3::normalize(qrot(q, n))).collect();
    (tp, tn, q)
}

pub fn rn32(v: f32) -> f64 { (dmath::round_f64(f64::from(v) * 1000.0)) / 1000.0 }
pub fn rn64(v: f64) -> f64 { (dmath::round_f64(v * 1000.0)) / 1000.0 }

#[allow(clippy::too_many_arguments)]
pub fn run_vk_specular_multi(
    c: &mut Client,
    ir: &AssetIR,
    pos: &[[f32; 3]],
    x_off: f64,
    eye_local: [f64; 3],
    tgt_local: [f64; 3],
    fov: f64,
    w: u32,
    h: u32,
    key_env: &str,
    graz_env: &str,
    cfg: &SpecularCraftConfig,
) -> SpecularCraftReport {
    let (dids, depth, inv, cls) = rasterize_masks(ir, pos, eye_local, tgt_local, fov, w, h);
    let ew = [x_off + eye_local[0], eye_local[1], eye_local[2]];
    let tw = [x_off + tgt_local[0], tgt_local[1], tgt_local[2]];
    call_ok(c, "world_env", j(key_env));
    let (k_nrm, k_orm, k_spc) = (
        capture_rgba(c, ew, tw, fov, w, h, Some("normals")),
        capture_rgba(c, ew, tw, fov, w, h, Some("orm")),
        capture_rgba(c, ew, tw, fov, w, h, Some("specular")),
    );
    call_ok(c, "world_env", j(graz_env));
    let (g_nrm, g_orm, g_spc) = (
        capture_rgba(c, ew, tw, fov, w, h, Some("normals")),
        capture_rgba(c, ew, tw, fov, w, h, Some("orm")),
        capture_rgba(c, ew, tw, fov, w, h, Some("specular")),
    );
    audit_specular_craft_multi(
        &[
            SpecularCraftFrame { label: "key", width: w, height: h, specular_rgba: &k_spc, orm_rgba: &k_orm, normals_rgba: &k_nrm, depth: &depth, draw_ids: &dids, inv_view_proj: inv },
            SpecularCraftFrame { label: "grazing", width: w, height: h, specular_rgba: &g_spc, orm_rgba: &g_orm, normals_rgba: &g_nrm, depth: &depth, draw_ids: &dids, inv_view_proj: inv },
        ],
        &cls,
        cfg,
    )
}
