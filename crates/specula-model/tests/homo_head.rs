//! Verification and visual captures for the bald human head & neck (`homo::caput`):
//! - Watertightness (`open_edge_count() == 0`) on head shell and eyeball spheres
//! - Zero turned faces (`inversa::by_winding`) on rest pose, jaw-open pose, female & anime morph
//! - Deterministic content hash across repeated builds
//! - All 54 emitted `facies`/`planum` landmarks within <= 2.0 mm of pure un-snapped Catmull-Clark
//!   surface (male, female, anime — zero post-subdivision vertex snapping!)
//! - Valid `[neck, head, jaw]` skin weights summing to 255 on every vertex
//! - Openable mouth verification: jaw rotation (+25° about +X) cleanly parts upper & lower lips
//! - Multi-angle PNG captures (front, 3/4, profile, jaw-open, female, anime morph) via `specula-gpu`
//!   (with deterministic software fallback if Vulkan is unavailable)

#![allow(clippy::disallowed_methods, reason = "test harness: camera projections and PNG capture helpers")]

use std::path::PathBuf;

use specula_core::deflate::Level;
use specula_core::png;
use specula_corpus::{Body, Sex};
use specula_model::homo::caput::{
    self, BuiltHead, FaceOverrides, HeadLandmarks, StyleOverrides, BONE_JAW,
};
use specula_model::homo::{Homo, SHAPING};
use specula_model::inversa::{self, Nested};
use specula_model::math3::{self, V3};
use specula_model::MeshData;

const MAX_LANDMARK_ERR_M: f64 = 0.0020; // 2.0 mm
const IMG_SIZE: u32 = 512;

fn typical_homo(sex: Sex) -> Homo {
    Homo::new(&Body::typical(sex), &SHAPING)
}

fn check_head_invariants(label: &str, lm: &HeadLandmarks, built: &BuiltHead) {
    assert_eq!(lm.points.len(), 54, "{label}: expected 54 emitted landmarks");
    // 1. Watertightness (0 open edges) on head shell and eyeball spheres.
    assert_eq!(built.head.open_edge_count(), 0, "{label}: head shell is not watertight");
    assert_eq!(built.eyes.open_edge_count(), 0, "{label}: eyeballs are not watertight");

    // 2. Zero turned faces via inversa::by_winding.
    let head_turned = inversa::by_winding(&built.head.positions, built.head.tris.as_flattened(), Nested::Hollow);
    assert!(
        head_turned.holds(),
        "{label}: head has {} turned / {} unjudged faces (judged {})",
        head_turned.count,
        head_turned.unjudged,
        head_turned.judged
    );
    let eyes_turned = inversa::by_winding(&built.eyes.positions, built.eyes.tris.as_flattened(), Nested::Hollow);
    assert!(
        eyes_turned.holds(),
        "{label}: eyes have {} turned / {} unjudged faces (judged {})",
        eyes_turned.count,
        eyes_turned.unjudged,
        eyes_turned.judged
    );

    // 3. Valid 3-bone rig and skin weights summing to 255 on every vertex.
    built.rig.validate().unwrap_or_else(|e| panic!("{label}: invalid rig: {e}"));
    assert_eq!(built.head_joints.len(), built.head.positions.len());
    assert_eq!(built.head_weights.len(), built.head.positions.len());
    for (i, w) in built.head_weights.iter().enumerate() {
        let sum: u32 = w.iter().map(|&x| u32::from(x)).sum();
        assert_eq!(sum, 255, "{label}: head vertex {i} weights {w:?} sum to {sum}");
        for (&b, &u) in built.head_joints[i].iter().zip(w) {
            assert!(u == 0 || (b as usize) < built.rig.len(), "{label}: bone {b} out of range");
        }
    }
    for (i, w) in built.eye_weights.iter().enumerate() {
        let sum: u32 = w.iter().map(|&x| u32::from(x)).sum();
        assert_eq!(sum, 255, "{label}: eye vertex {i} weights {w:?} sum to {sum}");
    }

    // 4. Finalized combined MeshData validates cleanly.
    let mesh = built.finalize(75.0);
    mesh.validate().unwrap_or_else(|e| panic!("{label}: finalize validate failed: {e}"));
    assert_eq!(mesh.parts.len(), 2, "{label}: expected skin + eyes parts");

    // 5. All 54 landmarks within <= 2.0 mm of the TRUE un-snapped Catmull-Clark surface.
    let dists = built.landmark_distances(lm);
    assert_eq!(dists.len(), 54);
    let mut worst_name = String::new();
    let mut worst_d = 0.0f64;
    let mut sum_d = 0.0f64;
    for (name, d) in &dists {
        sum_d += *d;
        if *d > worst_d {
            worst_d = *d;
            worst_name = name.clone();
        }
        assert!(
            *d <= MAX_LANDMARK_ERR_M,
            "{label}: un-snapped landmark '{name}' is {:.3} mm from surface (limit {:.1} mm)",
            d * 1000.0,
            MAX_LANDMARK_ERR_M * 1000.0
        );
    }
    let mean_mm = (sum_d / dists.len() as f64) * 1000.0;
    eprintln!(
        "{label}: head_tris={} eye_tris={} open_edges=0 turned=0 un-snapped mean={mean_mm:.3} mm worst={} ({:.3} mm)",
        built.head.tris.len(),
        built.eyes.tris.len(),
        worst_name,
        worst_d * 1000.0
    );
}

#[test]
fn male_female_and_anime_heads_meet_all_geometric_invariants() {
    // Typical male: coarse LOD (subdiv 0) and smooth base (subdiv 1).
    let male = typical_homo(Sex::Male);
    let lm_m = HeadLandmarks::of_default(&male).expect("male landmarks");
    let head_m0 = caput::build(&lm_m, 0);
    let head_m1 = caput::build(&lm_m, 1);
    check_head_invariants("male_subdiv0", &lm_m, &head_m0);
    check_head_invariants("male_subdiv1", &lm_m, &head_m1);
    assert!(head_m0.head.tris.len() >= 500 && head_m0.head.tris.len() <= 1200, "LOD0 tris: {}", head_m0.head.tris.len());
    assert!(head_m1.head.tris.len() >= 2000 && head_m1.head.tris.len() <= 4800, "LOD1 tris: {}", head_m1.head.tris.len());

    // Deterministic across 2 runs.
    let head_m1_again = caput::build(&lm_m, 1);
    assert_eq!(head_m1.content_hash(), head_m1_again.content_hash(), "head build is not deterministic");

    // Typical female (subdiv 1).
    let female = typical_homo(Sex::Female);
    let lm_f = HeadLandmarks::of_default(&female).expect("female landmarks");
    let head_f1 = caput::build(&lm_f, 1);
    check_head_invariants("female_subdiv1", &lm_f, &head_f1);

    // Stylized anime morph on exact same topology via StyleOverrides::anime().
    let anime_style = StyleOverrides::anime();
    let lm_a = HeadLandmarks::of_overrides(&female, &anime_style.face).expect("anime landmarks");
    let head_a1 = caput::build_styled(&lm_a, 1, &anime_style);
    check_head_invariants("anime_subdiv1", &lm_a, &head_a1);
    assert_eq!(head_a1.head.tris.len(), head_m1.head.tris.len(), "anime morph must share identical topology");

    // Unknown override key is cleanly refused.
    let bad = FaceOverrides::new().set("nose.bogus", 1.0);
    assert!(HeadLandmarks::of_overrides(&male, &bad).is_err());
}

#[test]
fn jaw_rotation_parts_lips_cleanly_without_bridging_or_turned_faces() {
    let male = typical_homo(Sex::Male);
    let lm = HeadLandmarks::of_default(&male).expect("male landmarks");
    let rest = caput::build(&lm, 1);
    let open = rest.pose_jaw(25.0);

    // Still watertight and 0 turned faces when jaw opens 25°.
    assert_eq!(open.head.open_edge_count(), 0);
    let turned = inversa::by_winding(&open.head.positions, open.head.tris.as_flattened(), Nested::Hollow);
    assert!(turned.holds(), "jaw-open head has {} turned / {} unjudged faces", turned.count, turned.unjudged);

    // Verify `HeadLandmarks::pt` returns `None` cleanly on unknown names instead of panicking.
    assert_eq!(lm.pt("head.unknown.landmark"), None);
    // Verify upper-lip & lower-lip vertices near stomion actually part cleanly (> 15 mm vertical gap).
    let sto = lm.pt("head.mouth.stomion").expect("stomion");
    let mut upper_min_y = f32::INFINITY;
    let mut lower_max_y = f32::NEG_INFINITY;
    for (i, &p0) in rest.head.positions.iter().enumerate() {
        let near_sto = p0[0].abs() < 0.008 && (f64::from(p0[1]) - sto[1]).abs() < 0.004 && (f64::from(p0[2]) - sto[2]).abs() < 0.006;
        if !near_sto {
            continue;
        }
        let w_jaw = rest.head_joints[i]
            .iter()
            .zip(&rest.head_weights[i])
            .filter(|&(&b, _)| b == BONE_JAW)
            .map(|(_, &w)| f32::from(w) / 255.0)
            .sum::<f32>();
        let p1 = open.head.positions[i];
        if w_jaw < 0.1 {
            upper_min_y = upper_min_y.min(p1[1]);
        } else if w_jaw > 0.9 {
            lower_max_y = lower_max_y.max(p1[1]);
        }
    }
    let gap = upper_min_y - lower_max_y;
    eprintln!("jaw_open(+25 deg): upper_min_y={upper_min_y:.4} lower_max_y={lower_max_y:.4} lip_gap={:.1} mm", gap * 1000.0);
    assert!(gap > 0.015, "expected lips to part > 15 mm at 25° jaw open, got {:.2} mm", gap * 1000.0);
}

#[test]
fn render_multi_angle_head_captures() {
    let out_dir = capture_dir();
    std::fs::create_dir_all(&out_dir).expect("create capture dir");

    let male = typical_homo(Sex::Male);
    let lm_m = HeadLandmarks::of_default(&male).expect("male landmarks");
    let head_m = caput::build(&lm_m, 1);
    let head_m_open = head_m.pose_jaw(25.0);

    let female = typical_homo(Sex::Female);
    let lm_f = HeadLandmarks::of_default(&female).expect("female landmarks");
    let head_f = caput::build(&lm_f, 1);

    let anime_style = StyleOverrides::anime();
    let lm_a = HeadLandmarks::of_overrides(&female, &anime_style.face).expect("anime landmarks");
    let head_a = caput::build_styled(&lm_a, 1, &anime_style);

    let mesh_m = head_m.finalize(75.0);
    let mesh_m_open = head_m_open.finalize(75.0);
    let mesh_f = head_f.finalize(75.0);
    let mesh_a = head_a.finalize(75.0);

    let center_of = |m: &MeshData| m.bounds().center();
    let cm = center_of(&mesh_m);
    let cf = center_of(&mesh_f);
    let ca = center_of(&mesh_a);

    let shots: [(&str, &MeshData, V3, V3, &str); 6] = [
        ("head_male_front.png", &mesh_m, [cm[0], cm[1] + 0.01, cm[2] + 0.56], cm, "Male head front view with sculpted features"),
        ("head_male_three_quarter.png", &mesh_m, [cm[0] + 0.34, cm[1] + 0.06, cm[2] + 0.45], cm, "Male head 3/4 view showing cheek nose brow ear"),
        ("head_male_profile.png", &mesh_m, [cm[0] + 0.56, cm[1] + 0.01, cm[2]], cm, "Male head left profile showing nose jaw ear occiput"),
        ("head_male_jaw_open.png", &mesh_m_open, [cm[0] + 0.28, cm[1] - 0.01, cm[2] + 0.48], cm, "Male head with jaw rotated 25 deg open"),
        ("head_female_three_quarter.png", &mesh_f, [cf[0] + 0.33, cf[1] + 0.06, cf[2] + 0.44], cf, "Female head 3/4 view from typical female corpus"),
        ("head_anime_three_quarter.png", &mesh_a, [ca[0] + 0.30, ca[1] + 0.05, ca[2] + 0.47], ca, "Stylized anime head morph on identical topology"),
    ];

    for (file, mesh, eye, target, desc) in shots {
        let rgba = render_gpu_or_software(mesh, eye, target, IMG_SIZE);
        let path = out_dir.join(file);
        let bytes = png::encode_rgba8(IMG_SIZE, IMG_SIZE, &rgba, Level::Fast);
        std::fs::write(&path, bytes).expect("write PNG");
        assert!(path.exists());
        eprintln!("Screenshot: {} | {desc}", path.display());
    }
}

fn capture_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("SPECULA_HEAD_CAPTURES") {
        return PathBuf::from(dir);
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/head-captures")
}

// =================================================================================================
// Headless rendering: tries real Vulkan via specula-gpu first, falls back to software rasterizer.

const IDENTITY: [f32; 16] = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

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

fn render_gpu_or_software(mesh: &MeshData, eye: V3, target: V3, size: u32) -> Vec<u8> {
    if let Some(rgba) = try_render_gpu(mesh, eye, target, size) {
        return rgba;
    }
    render_software(mesh, eye, target, size)
}

fn try_render_gpu(mesh: &MeshData, eye: V3, target: V3, size: u32) -> Option<Vec<u8>> {
    if !specula_gpu::is_available() {
        return None;
    }
    let mut gpu = specula_gpu::Gpu::new(&specula_gpu::GpuOptions {
        adapter: specula_gpu::AdapterPreference::HighPerformance,
        validation: specula_gpu::Validation::Off,
        ..Default::default()
    })
    .ok()?;
    let verts: Vec<specula_gpu::Vertex> = mesh
        .positions
        .iter()
        .zip(&mesh.normals)
        .zip(&mesh.colors)
        .map(|((&position, &normal), &color)| specula_gpu::Vertex { position, normal, color })
        .collect();
    let gpu_mesh = gpu.upload_mesh(&verts, &mesh.indices).ok()?;
    let rt = gpu.create_target(size, size).ok()?;
    let view = look_at_rh(eye, target, [0.0, 1.0, 0.0]);
    let proj = perspective_vk(38.0f32.to_radians(), 1.0, 0.05, 10.0);
    let view_proj = mul_mat4(&proj, &view);
    let draws = [specula_gpu::DrawItem::new(gpu_mesh, IDENTITY, [1.0, 1.0, 1.0, 1.0])];
    gpu.render(
        rt,
        &specula_gpu::FrameDesc {
            view_proj,
            clear_color: [0.16, 0.19, 0.24, 1.0],
            draws: &draws,
            reverse_z: false,
            ..Default::default()
        },
    )
    .ok()?;
    let rgba = gpu.read_rgba8(rt).ok()?;
    gpu.destroy_target(rt);
    gpu.destroy_mesh(gpu_mesh);
    Some(rgba)
}

/// Deterministic software fallback rasterizer (2x2 key+fill+rim lit) if no Vulkan GPU is available.
fn render_software(mesh: &MeshData, eye: V3, target: V3, size: u32) -> Vec<u8> {
    let view = look_at_rh(eye, target, [0.0, 1.0, 0.0]);
    let proj = perspective_vk(38.0f32.to_radians(), 1.0, 0.05, 10.0);
    let vp = mul_mat4(&proj, &view);
    let w = size as usize;
    let h = size as usize;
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
        [(x / cw * 0.5 + 0.5) * size as f32, (y / cw * 0.5 + 0.5) * size as f32, z / cw, cw]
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
                if z < 0.0 || z >= zbuf[idx] {
                    continue;
                }
                zbuf[idx] = z;
                let n = math3::normalize([
                    w0 * mesh.normals[i0][0] + w1 * mesh.normals[i1][0] + w2 * mesh.normals[i2][0],
                    w0 * mesh.normals[i0][1] + w1 * mesh.normals[i1][1] + w2 * mesh.normals[i2][1],
                    w0 * mesh.normals[i0][2] + w1 * mesh.normals[i1][2] + w2 * mesh.normals[i2][2],
                ]);
                let ndl = math3::dot(n, l_key).max(0.0);
                let fill = math3::dot(n, l_fill).max(0.0);
                let rim = (1.0 - math3::dot(n, view_dir).abs()).clamp(0.0, 1.0);
                let shade = 0.24 + 0.68 * ndl + 0.14 * fill + 0.10 * rim * rim;
                let c0 = mesh.colors[i0];
                let c1 = mesh.colors[i1];
                let c2 = mesh.colors[i2];
                let o = idx * 4;
                for ch in 0..3 {
                    let base = w0 * f32::from(c0[ch]) + w1 * f32::from(c1[ch]) + w2 * f32::from(c2[ch]);
                    fb[o + ch] = (base * shade).clamp(0.0, 255.0) as u8;
                }
                fb[o + 3] = 255;
            }
        }
    }
    fb
}
