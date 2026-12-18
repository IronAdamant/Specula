//! Integration tests for headless progressive-disclosure CLI verbs:
//! `specula audit`, `specula sight`, and `specula export-ir`.

#![cfg(feature = "agent")]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use specula_asset_ir::{
    AssetIR, ColliderIR, ExportOptions, GeometryIR, MaterialSlotIR, SocketIR, SubmeshIR,
    SweepEnvelope,
};
use specula_core::{png, Json};
use specula_sight::build_default_codec_registry;

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("sp-asset-cli-{tag}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir temp");
        TempDir(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn specula_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_specula"))
}

fn sample_box_glb(dir: &Path, name: &str) -> PathBuf {
    let faces: [([[f32; 3]; 4], [f32; 3]); 6] = [
        ([[-0.4, 0.0, 0.3], [0.4, 0.0, 0.3], [0.4, 0.8, 0.3], [-0.4, 0.8, 0.3]], [0.0, 0.0, 1.0]),
        ([[0.4, 0.0, -0.3], [-0.4, 0.0, -0.3], [-0.4, 0.8, -0.3], [0.4, 0.8, -0.3]], [0.0, 0.0, -1.0]),
        ([[0.4, 0.0, 0.3], [0.4, 0.0, -0.3], [0.4, 0.8, -0.3], [0.4, 0.8, 0.3]], [1.0, 0.0, 0.0]),
        ([[-0.4, 0.0, -0.3], [-0.4, 0.0, 0.3], [-0.4, 0.8, 0.3], [-0.4, 0.8, -0.3]], [-1.0, 0.0, 0.0]),
        ([[-0.4, 0.8, 0.3], [0.4, 0.8, 0.3], [0.4, 0.8, -0.3], [-0.4, 0.8, -0.3]], [0.0, 1.0, 0.0]),
        ([[-0.4, 0.0, -0.3], [0.4, 0.0, -0.3], [0.4, 0.0, 0.3], [-0.4, 0.0, 0.3]], [0.0, -1.0, 0.0]),
    ];
    let mut g = GeometryIR::default();
    let mut uvs = Vec::new();
    for (fi, (q, n)) in faces.iter().enumerate() {
        let base = g.positions.len() as u32;
        let col = (fi % 3) as f32 / 3.0;
        let row = (fi / 3) as f32 / 2.0;
        let fuv = [
            [col + 0.02, row + 0.02],
            [col + 0.30, row + 0.02],
            [col + 0.30, row + 0.44],
            [col + 0.02, row + 0.44],
        ];
        for k in 0..4 {
            g.positions.push(q[k]);
            g.normals.push(*n);
            uvs.push(fuv[k]);
        }
        g.indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    g.uv_channels.push(uvs);
    g.submeshes.push(SubmeshIR {
        name: "hull".to_owned(),
        material_index: 0,
        first_index: 0,
        index_count: g.indices.len() as u32,
        zone_bit: None,
    });
    let mut asset = AssetIR::new(name);
    asset.geometry = g;
    asset.materials.push(MaterialSlotIR { name: "steel".to_owned(), ..MaterialSlotIR::default() });
    asset.colliders.push(ColliderIR::Aabb { min: [-0.4, 0.0, -0.3], max: [0.4, 0.8, 0.3] });
    asset.sockets.push(SocketIR {
        name: "AP_Top".to_owned(),
        parent_joint: None,
        position: [0.0, 0.85, 0.0],
        rotation: [0.0, 0.0, 0.0, 1.0],
        scale: [1.0; 3],
        radius_m: 0.02,
        sweep_envelope: Some(SweepEnvelope {
            pitch_deg: [-15.0, 15.0],
            yaw_deg: [-30.0, 30.0],
            fold_deg: [0.0, 0.0],
            swept_radius_m: 0.12,
        }),
        tags: BTreeMap::new(),
    });
    let reg = build_default_codec_registry().unwrap();
    let art = reg.export_checked("glb", &asset, &ExportOptions::default()).unwrap();
    let path = dir.join(format!("{name}.glb"));
    std::fs::write(&path, &art.primary_bytes).unwrap();
    path
}

#[test]
fn cli_audit_json_and_markdown_and_profiles() {
    let tmp = TempDir::new("audit");
    let glb = sample_box_glb(tmp.path(), "hull_box");

    // 1. Compact JSON summary (universal).
    let out = Command::new(specula_bin())
        .arg("audit")
        .arg(&glb)
        .output()
        .expect("run specula audit");
    assert!(out.status.success(), "audit failed: {}", String::from_utf8_lossy(&out.stderr));
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(!stdout.contains("\"positions\""), "audit must not dump vertex arrays");
    let j = Json::parse(stdout.trim()).expect("valid audit json");
    assert_eq!(j.get("schema").and_then(Json::as_str), Some("specula.asset_audit.v1"));
    assert_eq!(j.get("passed").and_then(Json::as_bool), Some(true));
    assert_eq!(j.get("profile").and_then(Json::as_str), Some("universal"));

    // 2. Printable Markdown summary.
    let md_out = Command::new(specula_bin())
        .arg("audit")
        .arg(&glb)
        .args(["--profile", "printable", "--md"])
        .output()
        .expect("run specula audit --md");
    assert!(md_out.status.success(), "audit --md failed");
    let md = String::from_utf8_lossy(&md_out.stdout);
    assert!(md.contains("# Asset Audit:") && md.contains("solid_printable"), "md:\n{md}");

    // 3. Starfield CE2 profile.
    let ce2_out = Command::new(specula_bin())
        .arg("audit")
        .arg(&glb)
        .args(["--profile", "starfield_ce2"])
        .output()
        .expect("run specula audit starfield_ce2");
    assert!(ce2_out.status.success(), "audit starfield_ce2 failed");
    let j_ce2 = Json::parse(String::from_utf8_lossy(&ce2_out.stdout).trim()).unwrap();
    assert_eq!(j_ce2.get("profile").and_then(Json::as_str), Some("starfield_ce2"));
    assert_eq!(j_ce2.get("passed").and_then(Json::as_bool), Some(true));
}

#[test]
fn cli_sight_writes_deterministic_png_and_metrics() {
    let tmp = TempDir::new("sight");
    let glb = sample_box_glb(tmp.path(), "sight_box");
    let out_dir = tmp.path().join("renders");

    for pass in ["turnaround", "region_id", "xray_clearance", "socket_sweep", "distance_strip"] {
        let res = Command::new(specula_bin())
            .arg("sight")
            .arg(&glb)
            .args(["--pass", pass, "--out"])
            .arg(&out_dir)
            .args(["--size", "192"])
            .output()
            .expect("run specula sight");
        assert!(
            res.status.success(),
            "sight {pass} failed:\nstdout={}\nstderr={}",
            String::from_utf8_lossy(&res.stdout),
            String::from_utf8_lossy(&res.stderr)
        );
        let j = Json::parse(String::from_utf8_lossy(&res.stdout).trim()).expect("sight json");
        assert_eq!(j.get("ok").and_then(Json::as_bool), Some(true));
        assert_eq!(j.get("pass").and_then(Json::as_str), Some(pass));

        let png_path = out_dir.join(format!("{pass}.png"));
        let json_path = out_dir.join(format!("{pass}.json"));
        let png_bytes = std::fs::read(&png_path).expect("read png");
        let decoded = png::decode(&png_bytes).expect("decode png");
        assert!(decoded.width >= 64 && decoded.height >= 64);
        let metrics_text = std::fs::read_to_string(&json_path).expect("read metrics json");
        let mj = Json::parse(&metrics_text).expect("valid metrics json");
        assert_eq!(mj.get("pass").and_then(Json::as_str), Some(pass));
    }
}

#[test]
fn cli_export_ir_converts_runs_roundtrip_gate_and_emits_manifest() {
    let tmp = TempDir::new("export-ir");
    let glb = sample_box_glb(tmp.path(), "conv_box");

    // 1. GLB -> OBJ + manifest sidecar.
    let obj_out = tmp.path().join("converted").join("conv_box.obj");
    let res = Command::new(specula_bin())
        .arg("export-ir")
        .arg(&glb)
        .args(["--format", "obj", "--out"])
        .arg(&obj_out)
        .arg("--emit-manifest")
        .output()
        .expect("run specula export-ir obj");
    assert!(
        res.status.success(),
        "export-ir obj failed:\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&res.stdout),
        String::from_utf8_lossy(&res.stderr)
    );
    let j = Json::parse(String::from_utf8_lossy(&res.stdout).trim()).unwrap();
    assert_eq!(j.get("ok").and_then(Json::as_bool), Some(true));
    assert_eq!(j.get("roundtrip").and_then(|r| r.get("passed")).and_then(Json::as_bool), Some(true));
    assert!(obj_out.is_file(), "obj file written");
    let manifest_path = tmp.path().join("converted").join("conv_box.manifest.json");
    assert!(manifest_path.is_file(), "manifest sidecar written");
    let mj = Json::parse(&std::fs::read_to_string(&manifest_path).unwrap()).unwrap();
    assert_eq!(mj.get("schema").and_then(Json::as_str), Some("specula.mod_manifest.v1"));

    // 2. OBJ -> STL binary and STL ASCII and GLTF.
    for (fmt, file) in [("stl_bin", "out_bin.stl"), ("stl_ascii", "out_ascii.stl"), ("gltf", "out.gltf")] {
        let dst = tmp.path().join("converted").join(file);
        let r = Command::new(specula_bin())
            .arg("export-ir")
            .arg(&obj_out)
            .args(["--format", fmt, "--out"])
            .arg(&dst)
            .output()
            .expect("run export-ir");
        assert!(
            r.status.success(),
            "export-ir {fmt} failed:\n{}",
            String::from_utf8_lossy(&r.stdout)
        );
        assert!(dst.is_file(), "{file} written");
    }

    // 3. Invalid flag / missing asset returns exit code 1 with structured JSON error.
    let bad = Command::new(specula_bin())
        .args(["sight", "missing.glb", "--pass", "bogus", "--out", "out"])
        .output()
        .expect("run bad sight");
    assert_eq!(bad.status.code(), Some(1));
    let bj = Json::parse(String::from_utf8_lossy(&bad.stdout).trim()).unwrap();
    assert_eq!(bj.get("error").and_then(Json::as_str), Some("usage"));
}

#[test]
fn cli_usda_roundtrip_export_audit_and_sight() {
    let tmp = TempDir::new("usda-roundtrip");
    let glb = sample_box_glb(tmp.path(), "usd_box");
    let usda_out = tmp.path().join("converted").join("usd_box.usda");
    let manifest_out = tmp.path().join("converted").join("usd_box.manifest.json");

    // 1. Export GLB -> USDA with manifest and strict round-trip gate.
    let exp = Command::new(specula_bin())
        .arg("export-ir")
        .arg(&glb)
        .args(["--format", "usda", "--out"])
        .arg(&usda_out)
        .arg("--emit-manifest")
        .output()
        .expect("run specula export-ir usda");
    assert!(
        exp.status.success(),
        "export-ir usda failed:\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&exp.stdout),
        String::from_utf8_lossy(&exp.stderr)
    );
    let ej = Json::parse(String::from_utf8_lossy(&exp.stdout).trim()).expect("export json");
    assert_eq!(ej.get("ok").and_then(Json::as_bool), Some(true));
    assert_eq!(ej.get("format").and_then(Json::as_str), Some("usda"));
    assert_eq!(ej.get("roundtrip").and_then(|r| r.get("passed")).and_then(Json::as_bool), Some(true));
    assert!(usda_out.is_file(), "usda file written");
    assert!(manifest_out.is_file(), "manifest sidecar written");
    let usda_text = std::fs::read_to_string(&usda_out).expect("read usda");
    assert!(usda_text.starts_with("#usda 1.0\n"), "unexpected header");

    // 2. Audit the exported .usda directly.
    let aud = Command::new(specula_bin())
        .arg("audit")
        .arg(&usda_out)
        .args(["--profile", "printable"])
        .output()
        .expect("run specula audit usda");
    assert!(
        aud.status.success(),
        "audit usda failed:\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&aud.stdout),
        String::from_utf8_lossy(&aud.stderr)
    );
    let aj = Json::parse(String::from_utf8_lossy(&aud.stdout).trim()).expect("audit json");
    assert_eq!(aj.get("passed").and_then(Json::as_bool), Some(true));

    // 3. Sight turnaround render on the exported .usda.
    let sight_dir = tmp.path().join("renders");
    let sight = Command::new(specula_bin())
        .arg("sight")
        .arg(&usda_out)
        .args(["--pass", "turnaround", "--out"])
        .arg(&sight_dir)
        .args(["--size", "128"])
        .output()
        .expect("run specula sight usda");
    assert!(
        sight.status.success(),
        "sight usda failed:\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&sight.stdout),
        String::from_utf8_lossy(&sight.stderr)
    );
    let sj = Json::parse(String::from_utf8_lossy(&sight.stdout).trim()).expect("sight json");
    assert_eq!(sj.get("ok").and_then(Json::as_bool), Some(true));
    assert_eq!(sj.get("pass").and_then(Json::as_str), Some("turnaround"));
    let png_bytes = std::fs::read(sight_dir.join("turnaround.png")).expect("read turnaround.png");
    let decoded = png::decode(&png_bytes).expect("decode turnaround.png");
    assert!(decoded.width >= 64 && decoded.height >= 64);
}
