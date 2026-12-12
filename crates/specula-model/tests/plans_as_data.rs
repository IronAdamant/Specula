#![forbid(unsafe_code)]
#![allow(clippy::disallowed_methods, reason = "test harness: camera projections and software rasterizer")]

use std::path::PathBuf;

use specula_core::deflate::Level;
use specula_core::png;
use specula_core::Json;
use specula_corpus::{Body, Sex};
use specula_model::homo::forma::{self, BodyStyleOverrides};
use specula_model::homo::{self, plan_data, Homo};
use specula_model::inversa;
use specula_model::math3::{self, V3};
use specula_model::mesh::MeshData;
use specula_model::nervus::planum;
use specula_model::nervus::planum_data::{self, BodyPlanData, BuiltPlanBody};
use specula_model::nervus::sectio::Skeleton;
use specula_model::nervus::vinculum;
use specula_model::shape::Shape;

fn signed_volume(shape: &Shape) -> f64 {
    let mut v = 0.0f64;
    for &[a, b, c] in &shape.tris {
        let pa = shape.positions[a as usize].map(f64::from);
        let pb = shape.positions[b as usize].map(f64::from);
        let pc = shape.positions[c as usize].map(f64::from);
        let cx = pb[1] * pc[2] - pb[2] * pc[1];
        let cy = pb[2] * pc[0] - pb[0] * pc[2];
        let cz = pb[0] * pc[1] - pb[1] * pc[0];
        v += pa[0] * cx + pa[1] * cy + pa[2] * cz;
    }
    v / 6.0
}

fn wolf_plan_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../exemplaria/plans/wolf.plan.json")
}

/// Builds a second distinct quadruped (slender red fox) from `wolf.plan.json` by changing ONLY
/// numbers (scales + fur palette) in the JSON — zero Rust code changes!
fn red_fox_from_wolf_json(wolf_text: &str) -> BodyPlanData {
    let mut j = Json::parse(wolf_text).expect("parse wolf JSON");
    j.set("name", Json::Str("red_fox".into()));
    if let Some(scales) = j.get("scales").cloned() {
        let mut s = scales;
        s.set("overall", Json::Num(0.76));
        s.set("length", Json::Num(1.06));
        s.set("height", Json::Num(0.88));
        s.set("width", Json::Num(0.82));
        s.set("head_scale", Json::Num(0.95));
        s.set("snout_length", Json::Num(1.26));
        s.set("ear_scale", Json::Num(1.30));
        s.set("tail_length", Json::Num(1.26));
        s.set("limb_slender", Json::Num(0.78));
        j.set("scales", s);
    }
    let mut fox = BodyPlanData::from_json(&j).expect("fox BodyPlanData");
    // Recolour purely via data numbers: russet red back, white belly/chest/tail tip, dark socks/ears.
    let russet = [0.76, 0.34, 0.14, 1.0];
    let cream = [0.92, 0.89, 0.84, 1.0];
    let dark = [0.16, 0.14, 0.14, 1.0];
    let n_t = fox.trunk.len();
    for (i, sec) in fox.trunk.iter_mut().enumerate() {
        if i + 1 == n_t {
            sec.color_top = dark;
            sec.color_bottom = dark;
        } else {
            sec.color_top = russet;
            sec.color_bottom = cream;
        }
    }
    for br in &mut fox.branches {
        match br.name.as_str() {
            "tail" => {
                br.default_color = russet;
                let ns = br.stations.len();
                for (i, st) in br.stations.iter_mut().enumerate() {
                    st.color = Some(if i + 2 >= ns { cream } else { russet });
                }
            }
            "ear_l" => {
                br.default_color = dark;
                for (i, st) in br.stations.iter_mut().enumerate() {
                    st.color = Some(if i == 0 { russet } else { dark });
                }
            }
            _ => {
                br.default_color = dark;
                for (i, st) in br.stations.iter_mut().enumerate() {
                    st.color = Some(if i <= 1 { russet } else { dark });
                }
                if let Some(dig) = &mut br.digits {
                    dig.color = Some(dark);
                }
            }
        }
    }
    fox
}

// =================================================================================================
// Row 12: Human Plan as Data = Byte-for-Byte Identical

#[test]
fn row12_human_plan_as_data_is_byte_for_byte_identical() {
    let cases = [
        ("typical_male", Sex::Male, BodyStyleOverrides::default()),
        ("typical_female", Sex::Female, BodyStyleOverrides::default()),
        ("anime_morph", Sex::Female, BodyStyleOverrides::anime()),
    ];

    for (label, sex, style) in cases {
        let body = Body::typical(sex);
        let man = Homo::new(&body, &homo::SHAPING);

        // 1. Hand-written Rust path
        let rust_full_plan = homo::plan_for(&man).expect("rust full plan");
        let skel = Skeleton::of_body(&man.recipe(homo::RESOLUTION)).expect("skel");
        let (base_nodes, _) = vinculum::homo_nodes(&man, &skel);
        let rust_full_nodes = planum::emit(&rust_full_plan, &skel, &base_nodes).expect("rust full emit");
        let rust_built = forma::build_styled(&man, 1, &style).expect("rust forma build");
        let rust_mesh = rust_built.finalize(75.0);

        // 2. JSON Plans-as-Data path (serialize -> parse -> emit -> build)
        let json_text = plan_data::human_plan_to_json(&man, 1, &style).expect("serialize human plan");
        let from_data = plan_data::build_human_from_plan_json(&json_text).expect("build human from JSON");
        let data_mesh = from_data.built.finalize(75.0);

        // Exact lossless round-trip of the full human plan (face + hands + feet + numbers + samples + ranges).
        assert_eq!(from_data.full_plan, rust_full_plan, "{label}: full_plan JSON round-trip mismatch");

        // Exact byte-for-byte parity of emitted nodes (`planum::emit`) and node hash!
        assert_eq!(from_data.emitted_full_nodes, rust_full_nodes, "{label}: emitted nodes differ");
        assert_eq!(
            planum_data::hash_nodes(&from_data.emitted_full_nodes),
            planum_data::hash_nodes(&rust_full_nodes),
            "{label}: emitted node hash differs"
        );

        // Exact byte-for-byte parity of `BuiltBody` and finalized `MeshData`!
        assert_eq!(from_data.built.content_hash(), rust_built.content_hash(), "{label}: BuiltBody hash differs");
        assert_eq!(from_data.built.body.positions, rust_built.body.positions, "{label}: body positions differ");
        assert_eq!(from_data.built.body.tris, rust_built.body.tris, "{label}: body tris differ");
        assert_eq!(from_data.built.body.colors, rust_built.body.colors, "{label}: body colors differ");
        assert_eq!(from_data.built.body_joints, rust_built.body_joints, "{label}: body joints differ");
        assert_eq!(from_data.built.body_weights, rust_built.body_weights, "{label}: body weights differ");
        assert_eq!(from_data.built.eyes.positions, rust_built.eyes.positions, "{label}: eyes positions differ");
        assert_eq!(from_data.built.rig, rust_built.rig, "{label}: rig differs");

        assert_eq!(data_mesh.positions, rust_mesh.positions, "{label}: MeshData positions differ");
        assert_eq!(data_mesh.normals, rust_mesh.normals, "{label}: MeshData normals differ");
        assert_eq!(data_mesh.indices, rust_mesh.indices, "{label}: MeshData indices differ");
        assert_eq!(data_mesh.colors, rust_mesh.colors, "{label}: MeshData colors differ");
        assert_eq!(data_mesh.joints, rust_mesh.joints, "{label}: MeshData joints differ");
        assert_eq!(data_mesh.weights, rust_mesh.weights, "{label}: MeshData weights differ");

        eprintln!(
            "[Row 12 {label}] json={} B, full_nodes={}, body_tris={}, hash={:#018x} (BYTE-FOR-BYTE IDENTICAL)",
            json_text.len(),
            from_data.emitted_full_nodes.len(),
            from_data.built.body.tris.len(),
            from_data.built.content_hash()
        );
    }
}

// =================================================================================================
// Row 11: Quadruped Wolf (& Red Fox Variant) Purely as JSON Data — Zero Code Changes

fn assert_plan_body_invariants(label: &str, built: &BuiltPlanBody) {
    assert_eq!(built.body.open_edge_count(), 0, "{label}: body has open edges");
    assert_eq!(built.extras.open_edge_count(), 0, "{label}: extras have open edges");

    let bw = inversa::by_winding(&built.body.positions, built.body.tris.as_flattened(), inversa::Nested::Hollow);
    assert!(bw.holds(), "{label}: body has {} turned, {} unjudged faces", bw.count, bw.unjudged);

    if !built.extras.tris.is_empty() {
        let ew = inversa::by_winding(&built.extras.positions, built.extras.tris.as_flattened(), inversa::Nested::Hollow);
        assert!(ew.holds(), "{label}: extras have {} turned, {} unjudged faces", ew.count, ew.unjudged);
    }

    let vol = signed_volume(&built.body);
    assert!(vol > 0.005 && vol < 0.20, "{label}: unexpected signed volume {vol:.4} m^3");

    built.rig.validate().expect("rig validates");
    let nb = built.rig.bones.len();
    assert_eq!(built.body_joints.len(), built.body.positions.len());
    assert_eq!(built.body_weights.len(), built.body.positions.len());
    for (i, (j, w)) in built.body_joints.iter().zip(&built.body_weights).enumerate() {
        let sum: u32 = w.iter().map(|&x| u32::from(x)).sum();
        assert_eq!(sum, 255, "{label}: vert {i} weights {w:?} sum to {sum} != 255");
        for (&b, &wt) in j.iter().zip(w) {
            if wt > 0 {
                assert!(b > 0 && (b as usize) < nb, "{label}: vert {i} invalid bone {b}");
            }
        }
    }

    let mesh = built.finalize(75.0);
    mesh.validate().expect("finalized MeshData validates");
    let b = mesh.bounds();
    assert!(b.min[1] >= -1e-4, "{label}: grounded mesh penetrates below y=0 (min_y={})", b.min[1]);
    eprintln!(
        "[{label}] bones={nb}, nodes={}, body_tris={}, extras_tris={}, vol={vol:.4} m^3, size=[{:.2}, {:.2}, {:.2}] m, hash={:#018x}",
        built.nodes.len(),
        built.body.tris.len(),
        built.extras.tris.len(),
        b.max[0] - b.min[0],
        b.max[1] - b.min[1],
        b.max[2] - b.min[2],
        built.content_hash()
    );
}

#[test]
fn row11_quadruped_wolf_and_fox_from_json_data_only() {
    let wolf_text = std::fs::read_to_string(wolf_plan_path()).expect("read exemplaria/plans/wolf.plan.json");
    let wolf_data = BodyPlanData::from_json_str(&wolf_text).expect("parse wolf BodyPlanData");

    // Coarse LOD (subdiv=0) & Smooth base (subdiv=1) + determinism check.
    let w0 = planum_data::build_body(&wolf_data, Some(0)).expect("wolf subdiv 0");
    let w1 = planum_data::build_body(&wolf_data, Some(1)).expect("wolf subdiv 1");
    let w1_b = planum_data::build_body(&wolf_data, Some(1)).expect("wolf subdiv 1 repeat");
    assert_eq!(w1.content_hash(), w1_b.content_hash(), "wolf build must be deterministic");

    assert_plan_body_invariants("wolf_subdiv0", &w0);
    assert_plan_body_invariants("wolf_subdiv1", &w1);
    assert_eq!(w1.rig.bones.len(), 21, "wolf has 21 quadruped bones");
    // Verify `planum::emit` emitted mirrored canine features (`eye_l`/`eye_r`, `ear_l`/`ear_r`, `snout`).
    for expected in ["head.snout.nose_tip", "head.eye_l.pupil", "head.eye_r.pupil", "head.ear_l.tip", "head.ear_r.tip"] {
        assert!(w1.nodes.iter().any(|n| n.name == expected), "missing emitted node '{expected}'");
    }

    // Second distinct quadruped (red fox) built by changing ONLY numbers in JSON (zero code changes!).
    let fox_data = red_fox_from_wolf_json(&wolf_text);
    let fox1 = planum_data::build_body(&fox_data, Some(1)).expect("fox subdiv 1");
    assert_plan_body_invariants("red_fox_subdiv1", &fox1);
    assert_eq!(fox1.body.tris.len(), w1.body.tris.len(), "fox & wolf share exact topology");
    assert_ne!(fox1.content_hash(), w1.content_hash(), "fox & wolf have distinct hashes");

    // Verify all data-declared bent poses on BOTH wolf and fox: 0 open edges, 0 turned faces, volume preserved!
    for (who, built) in [("wolf", &w1), ("red_fox", &fox1)] {
        let rest_vol = signed_volume(&built.body);
        for pname in ["walk_stride", "jaw_open", "trot"] {
            let posed = built.pose_named(pname).expect("pose_named");
            assert_eq!(posed.body.open_edge_count(), 0, "{who}/{pname}: open edges");
            let bw = inversa::by_winding(&posed.body.positions, posed.body.tris.as_flattened(), inversa::Nested::Hollow);
            assert!(bw.holds(), "{who}/{pname}: {} turned, {} unjudged faces", bw.count, bw.unjudged);
            let ratio = signed_volume(&posed.body) / rest_vol;
            eprintln!("[pose {who}/{pname}] turned=0, vol_ratio={ratio:.4}");
            assert!((0.92..=1.08).contains(&ratio), "{who}/{pname}: volume ratio {ratio:.4} outside 0.92..=1.08");
        }
    }
}

/// Verifies `exemplaria/plans/wolf.plan.json` limb bone lengths and inter-bone ratios against
/// `docs/research/library/C1-mammal-proportions.md` §1.13(a) (Samuels, Meachen & Sakai 2013 CC0
/// *Canis lupus*: H 212.12, R 210.94, MC3 89.29, F 229.54, T 233.71, MT3 98.57 mm) and §1.2
/// (Gatta et al. 2016 Table 3: H 193.5, R 187.6, F 208.5, T 211.0 mm) within <= 2%.
#[test]
fn row11_wolf_plan_bones_match_c1_1_13_proportions() {
    let wolf_text = std::fs::read_to_string(wolf_plan_path()).expect("read exemplaria/plans/wolf.plan.json");
    let wolf_data = BodyPlanData::from_json_str(&wolf_text).expect("parse wolf BodyPlanData");
    let built = planum_data::build_body(&wolf_data, Some(1)).expect("build wolf");

    let bone_len = |name: &str| -> f64 {
        let b = built.rig.bones.iter().find(|b| b.name == name).unwrap_or_else(|| panic!("missing bone '{name}'"));
        let dx = f64::from(b.tail[0] - b.head[0]);
        let dy = f64::from(b.tail[1] - b.head[1]);
        let dz = f64::from(b.tail[2] - b.head[2]);
        (dx * dx + dy * dy + dz * dz).sqrt()
    };

    // Samuels, Meachen & Sakai 2013 (C1 §1.13a, Verified CC0, metres).
    const C1_HUMERUS: f64 = 0.212_12;
    const C1_RADIUS: f64 = 0.210_94;
    const C1_MC3: f64 = 0.089_29;
    const C1_FEMUR: f64 = 0.229_54;
    const C1_TIBIA: f64 = 0.233_71;
    const C1_MT3: f64 = 0.098_57;

    // Gatta et al. 2016 Table 3 (C1 §1.2, Apennine Canis lupus italicus, inter-bone ratios).
    const GATTA_F_OVER_H: f64 = 208.5 / 193.5;
    const GATTA_T_OVER_H: f64 = 211.0 / 193.5;
    const GATTA_T_OVER_F: f64 = 211.0 / 208.5;

    let assert_rel = |label: &str, got: f64, want: f64, tol: f64| {
        let err = (got - want).abs() / want;
        assert!(
            err <= tol,
            "{label}: got {got:.5}, expected {want:.5} (rel err {:.2}% > {:.2}%)",
            err * 100.0,
            tol * 100.0
        );
    };

    for side in ["l", "r"] {
        let h = bone_len(&format!("front_upper_{side}"));
        let r = bone_len(&format!("front_lower_{side}"));
        let fp = bone_len(&format!("front_paw_{side}"));
        let f = bone_len(&format!("hind_upper_{side}"));
        let t = bone_len(&format!("hind_lower_{side}"));
        let hp = bone_len(&format!("hind_paw_{side}"));

        // All 6 limb bones (humerus, radius, MC3, femur, tibia, MT3) match Samuels 2013 C1 §1.13a within <= 1%.
        assert_rel(&format!("humerus_{side}"), h, C1_HUMERUS, 0.01);
        assert_rel(&format!("radius_{side}"), r, C1_RADIUS, 0.01);
        assert_rel(&format!("metacarpal_{side}"), fp, C1_MC3, 0.01);
        assert_rel(&format!("femur_{side}"), f, C1_FEMUR, 0.01);
        assert_rel(&format!("tibia_{side}"), t, C1_TIBIA, 0.01);
        assert_rel(&format!("metatarsal_{side}"), hp, C1_MT3, 0.01);

        // Inter-bone ratios match C1 §1.13a (and Gatta §1.2) within <= 2%.
        assert_rel(&format!("R/H_{side} vs C1 1.13"), r / h, C1_RADIUS / C1_HUMERUS, 0.01);
        assert_rel(&format!("F/H_{side} vs C1 1.13"), f / h, C1_FEMUR / C1_HUMERUS, 0.01);
        assert_rel(&format!("T/H_{side} vs C1 1.13"), t / h, C1_TIBIA / C1_HUMERUS, 0.01);
        assert_rel(&format!("T/F_{side} vs C1 1.13"), t / f, C1_TIBIA / C1_FEMUR, 0.01);
        assert_rel(&format!("MT3/MC3_{side} vs C1 1.13"), hp / fp, C1_MT3 / C1_MC3, 0.01);
        assert_rel(&format!("F/H_{side} vs Gatta 1.2"), f / h, GATTA_F_OVER_H, 0.02);
        assert_rel(&format!("T/H_{side} vs Gatta 1.2"), t / h, GATTA_T_OVER_H, 0.02);
        assert_rel(&format!("T/F_{side} vs Gatta 1.2"), t / f, GATTA_T_OVER_F, 0.02);
    }

    // Grounded wolf standing withers (over chest z in [0.05, 0.25]) lies inside Canis lupus adult band.
    let mesh = built.finalize(75.0);
    let withers_y = mesh
        .positions
        .iter()
        .filter(|p| p[2] >= 0.05 && p[2] <= 0.25)
        .map(|p| f64::from(p[1]))
        .fold(0.0f64, f64::max);
    assert!(
        (0.62..=0.74).contains(&withers_y),
        "wolf standing withers {withers_y:.4} m outside adult Canis lupus 0.62..=0.74 m band"
    );
}

#[test]
fn row11_render_quadruped_visual_captures() {
    let out_dir = capture_dir();
    std::fs::create_dir_all(&out_dir).expect("create plan capture dir");

    let wolf_text = std::fs::read_to_string(wolf_plan_path()).expect("read wolf.plan.json");
    let wolf_data = BodyPlanData::from_json_str(&wolf_text).expect("parse wolf");
    let fox_data = red_fox_from_wolf_json(&wolf_text);

    let wolf = planum_data::build_body(&wolf_data, Some(1)).expect("build wolf");
    let wolf_walk = wolf.pose_named("walk_stride").expect("wolf walk");
    let wolf_jaw = wolf.pose_named("jaw_open").expect("wolf jaw");
    let wolf_trot = wolf.pose_named("trot").expect("wolf trot");
    let fox = planum_data::build_body(&fox_data, Some(1)).expect("build fox");

    let mesh_w = wolf.finalize(75.0);
    let mesh_walk = wolf_walk.finalize(75.0);
    let mesh_jaw = wolf_jaw.finalize(75.0);
    let mesh_trot = wolf_trot.finalize(75.0);
    let mesh_fox = fox.finalize(75.0);

    let mut renderer = Renderer::new();
    let pw = 420u32;
    let ph = 380u32;

    let write_sheet = |name: &str, panels: &[Vec<u8>], desc: &str| {
        let sheet = stitch_horizontal(panels, pw, ph);
        let path = out_dir.join(name);
        let bytes = png::encode_rgba8(pw * panels.len() as u32, ph, &sheet, Level::Fast);
        std::fs::write(&path, bytes).expect("write PNG");
        assert!(path.exists());
        eprintln!("Screenshot: {} | {desc}", path.display());
    };

    let render_turnaround = |r: &mut Renderer, mesh: &MeshData, ortho: bool| -> Vec<Vec<u8>> {
        let b = mesh.bounds();
        let c = b.center();
        let span = (b.max[2] - b.min[2]).max(b.max[1] - b.min[1]).max(0.8);
        let d = span * 1.55;
        let cams = [
            ([c[0] + d * 0.72, c[1] + span * 0.22, c[2] + d * 0.68], c), // 3/4 front-left
            ([c[0] + d, c[1] + span * 0.06, c[2]], c),                   // left profile
            ([c[0], c[1] + span * 0.12, c[2] + d], c),                   // front
            ([c[0] - d * 0.68, c[1] + span * 0.20, c[2] - d * 0.72], c), // 3/4 rear
        ];
        cams.iter()
            .map(|&(eye, tgt)| r.render(mesh, eye, tgt, pw, ph, ortho, span * 0.56))
            .collect()
    };

    let p_wolf = render_turnaround(&mut renderer, &mesh_w, false);
    write_sheet("wolf_turnaround.png", &p_wolf, "Data-driven wolf 3/4 profile front and rear");

    let cw = mesh_w.bounds().center();
    let sw = (mesh_w.bounds().max[2] - mesh_w.bounds().min[2]).max(1.0);
    let dw = sw * 1.55;
    let head_t = wolf.rig.bones.iter().find(|b| b.name == "head").expect("head").head;
    let p_poses = vec![
        renderer.render(&mesh_walk, [cw[0] + dw * 0.76, cw[1] + sw * 0.16, cw[2] + dw * 0.64], cw, pw, ph, false, sw * 0.56),
        renderer.render(&mesh_trot, [cw[0] + dw * 0.92, cw[1] + sw * 0.10, cw[2] + dw * 0.34], cw, pw, ph, false, sw * 0.56),
        renderer.render(
            &mesh_jaw,
            [head_t[0] + 0.56, head_t[1] + 0.14, head_t[2] + 0.58],
            [head_t[0], head_t[1] + 0.04, head_t[2] + 0.12],
            pw,
            ph,
            false,
            0.30,
        ),
        renderer.render(
            &mesh_fox,
            [mesh_fox.bounds().center()[0] + dw * 0.58, mesh_fox.bounds().center()[1] + sw * 0.16, mesh_fox.bounds().center()[2] + dw * 0.54],
            mesh_fox.bounds().center(),
            pw,
            ph,
            false,
            sw * 0.48,
        ),
    ];
    write_sheet("wolf_poses_and_fox.png", &p_poses, "Wolf walk trot jaw-open closeup and red fox morph");

    let p_ortho = render_turnaround(&mut renderer, &mesh_w, true);
    write_sheet("wolf_ortho_spritesheet.png", &p_ortho, "Data-driven wolf 2D orthographic sprite sheet");
}

fn capture_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("SPECULA_PLAN_CAPTURES") {
        return PathBuf::from(dir);
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/plan-captures")
}

fn stitch_horizontal(panels: &[Vec<u8>], pw: u32, ph: u32) -> Vec<u8> {
    let n = panels.len();
    let total_w = pw as usize * n;
    let h = ph as usize;
    let mut out = vec![0u8; total_w * h * 4];
    for (pi, panel) in panels.iter().enumerate() {
        for y in 0..h {
            let src = y * pw as usize * 4;
            let dst = (y * total_w + pi * pw as usize) * 4;
            out[dst..dst + pw as usize * 4].copy_from_slice(&panel[src..src + pw as usize * 4]);
        }
    }
    out
}

// =================================================================================================
// Shared GPU-first renderer with deterministic software fallback.

const IDENTITY: [f32; 16] = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

struct Renderer {
    gpu: Option<specula_gpu::Gpu>,
}

impl Renderer {
    fn new() -> Self {
        let gpu = if specula_gpu::is_available() {
            specula_gpu::Gpu::new(&specula_gpu::GpuOptions {
                adapter: specula_gpu::AdapterPreference::HighPerformance,
                validation: specula_gpu::Validation::Off,
                ..Default::default()
            })
            .ok()
        } else {
            None
        };
        Self { gpu }
    }

    #[allow(clippy::too_many_arguments)]
    fn render(&mut self, mesh: &MeshData, eye: V3, target: V3, w: u32, h: u32, ortho: bool, ortho_half_h: f32) -> Vec<u8> {
        let aspect = w as f32 / h as f32;
        let view = look_at_rh(eye, target, [0.0, 1.0, 0.0]);
        let proj = if ortho {
            ortho_vk(ortho_half_h * aspect, ortho_half_h, 0.05, 12.0)
        } else {
            perspective_vk(36.0f32.to_radians(), aspect, 0.05, 12.0)
        };
        let vp = mul_mat4(&proj, &view);

        if let Some(gpu) = self.gpu.as_mut() {
            let verts: Vec<specula_gpu::Vertex> = mesh
                .positions
                .iter()
                .zip(&mesh.normals)
                .zip(&mesh.colors)
                .map(|((&position, &normal), &color)| specula_gpu::Vertex { position, normal, color })
                .collect();
            if let (Ok(gm), Ok(rt)) = (gpu.upload_mesh(&verts, &mesh.indices), gpu.create_target(w, h)) {
                let draws = [specula_gpu::DrawItem::new(gm, IDENTITY, [1.0, 1.0, 1.0, 1.0])];
                let ok = gpu.render(
                    rt,
                    &specula_gpu::FrameDesc {
                        view_proj: vp,
                        clear_color: [0.16, 0.19, 0.24, 1.0],
                        draws: &draws,
                        reverse_z: false,
                        ..Default::default()
                    },
                );
                let px = ok.ok().and_then(|()| gpu.read_rgba8(rt).ok());
                gpu.destroy_target(rt);
                gpu.destroy_mesh(gm);
                if let Some(rgba) = px {
                    return rgba;
                }
            }
        }
        render_software(mesh, eye, target, &vp, w, h)
    }
}

fn mul_mat4(a: &[f32; 16], b: &[f32; 16]) -> [f32; 16] {
    let mut o = [0.0f32; 16];
    for c in 0..4 {
        for r in 0..4 {
            o[c * 4 + r] = (0..4).map(|k| a[k * 4 + r] * b[c * 4 + k]).sum();
        }
    }
    o
}

fn look_at_rh(eye: V3, target: V3, up: V3) -> [f32; 16] {
    let f = math3::normalize(math3::sub(target, eye));
    let s = math3::normalize(math3::cross(f, up));
    let u = math3::cross(s, f);
    [
        s[0], u[0], -f[0], 0.0,
        s[1], u[1], -f[1], 0.0,
        s[2], u[2], -f[2], 0.0,
        -math3::dot(s, eye), -math3::dot(u, eye), math3::dot(f, eye), 1.0,
    ]
}

fn perspective_vk(fov_y: f32, aspect: f32, near: f32, far: f32) -> [f32; 16] {
    let f = 1.0 / (fov_y * 0.5).tan();
    [
        f / aspect, 0.0, 0.0, 0.0,
        0.0, -f, 0.0, 0.0,
        0.0, 0.0, far / (near - far), -1.0,
        0.0, 0.0, near * far / (near - far), 0.0,
    ]
}

fn ortho_vk(half_w: f32, half_h: f32, near: f32, far: f32) -> [f32; 16] {
    [
        1.0 / half_w, 0.0, 0.0, 0.0,
        0.0, -1.0 / half_h, 0.0, 0.0,
        0.0, 0.0, 1.0 / (near - far), 0.0,
        0.0, 0.0, near / (near - far), 1.0,
    ]
}

fn render_software(mesh: &MeshData, eye: V3, target: V3, vp: &[f32; 16], w_u: u32, h_u: u32) -> Vec<u8> {
    let w = w_u as usize;
    let h = h_u as usize;
    let mut fb = vec![0u8; w * h * 4];
    for p in fb.as_chunks_mut::<4>().0 {
        p.copy_from_slice(&[41, 48, 61, 255]);
    }
    let mut zbuf = vec![f32::INFINITY; w * h];
    let project = |p: V3| -> [f32; 4] {
        let x = vp[0] * p[0] + vp[4] * p[1] + vp[8] * p[2] + vp[12];
        let y = vp[1] * p[0] + vp[5] * p[1] + vp[9] * p[2] + vp[13];
        let z = vp[2] * p[0] + vp[6] * p[1] + vp[10] * p[2] + vp[14];
        let cw = vp[3] * p[0] + vp[7] * p[1] + vp[11] * p[2] + vp[15];
        [(x / cw * 0.5 + 0.5) * w_u as f32, (y / cw * 0.5 + 0.5) * h_u as f32, z / cw, cw]
    };
    let l_key = math3::normalize([0.45, 0.72, 0.52]);
    let l_fill = math3::normalize([-0.6, 0.2, 0.4]);
    let view_dir = math3::normalize(math3::sub(eye, target));

    for tri in mesh.indices.as_chunks::<3>().0 {
        let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
        let (s0, s1, s2) = (project(mesh.positions[i0]), project(mesh.positions[i1]), project(mesh.positions[i2]));
        if s0[3] <= 0.0 || s1[3] <= 0.0 || s2[3] <= 0.0 {
            continue;
        }
        let area = (s1[0] - s0[0]) * (s2[1] - s0[1]) - (s1[1] - s0[1]) * (s2[0] - s0[0]);
        if area.abs() < 1e-4 {
            continue;
        }
        let min_x = s0[0].min(s1[0]).min(s2[0]).floor().max(0.0) as usize;
        let max_x = s0[0].max(s1[0]).max(s2[0]).ceil().min((w - 1) as f32) as usize;
        let min_y = s0[1].min(s1[1]).min(s2[1]).floor().max(0.0) as usize;
        let max_y = s0[1].max(s1[1]).max(s2[1]).ceil().min((h - 1) as f32) as usize;
        let inv_a = 1.0 / area;
        for py in min_y..=max_y {
            for px in min_x..=max_x {
                let (x, y) = (px as f32 + 0.5, py as f32 + 0.5);
                let w0 = ((s1[0] - x) * (s2[1] - y) - (s1[1] - y) * (s2[0] - x)) * inv_a;
                let w1 = ((s2[0] - x) * (s0[1] - y) - (s2[1] - y) * (s0[0] - x)) * inv_a;
                let w2 = 1.0 - w0 - w1;
                if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                    continue;
                }
                let z = w0 * s0[2] + w1 * s1[2] + w2 * s2[2];
                let idx = py * w + px;
                if z < zbuf[idx] && (0.0..=1.0).contains(&z) {
                    zbuf[idx] = z;
                    let n = math3::normalize([
                        w0 * mesh.normals[i0][0] + w1 * mesh.normals[i1][0] + w2 * mesh.normals[i2][0],
                        w0 * mesh.normals[i0][1] + w1 * mesh.normals[i1][1] + w2 * mesh.normals[i2][1],
                        w0 * mesh.normals[i0][2] + w1 * mesh.normals[i1][2] + w2 * mesh.normals[i2][2],
                    ]);
                    let mut c = [0.0f32; 3];
                    for k in 0..3 {
                        c[k] = (w0 * f32::from(mesh.colors[i0][k])
                            + w1 * f32::from(mesh.colors[i1][k])
                            + w2 * f32::from(mesh.colors[i2][k]))
                            / 255.0;
                    }
                    let diff_k = math3::dot(n, l_key).max(0.0);
                    let diff_f = math3::dot(n, l_fill).max(0.0);
                    let rim = (1.0 - math3::dot(n, view_dir).abs()).powi(2) * 0.16;
                    let lit = 0.24 + 0.68 * diff_k + 0.22 * diff_f + rim;
                    let off = idx * 4;
                    fb[off] = (c[0] * lit).clamp(0.0, 1.0).mul_add(255.0, 0.5) as u8;
                    fb[off + 1] = (c[1] * lit).clamp(0.0, 1.0).mul_add(255.0, 0.5) as u8;
                    fb[off + 2] = (c[2] * lit).clamp(0.0, 1.0).mul_add(255.0, 0.5) as u8;
                    fb[off + 3] = 255;
                }
            }
        }
    }
    fb
}
