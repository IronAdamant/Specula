//! Un-gameable strip, standalone runtime, `.spak` VFS, licence-gate, and `specula export` proofs
//! (M6 Part 8 / P9-D).
//!
//! 1. `cargo tree` proves `specula-player` and `sepulcra-app --no-default-features` exclude ALL
//!    agent/editor/protocol crates (`specula-protocol`, `specula-studio`, `specula-gustus`,
//!    `specula-memoria`, `specula-balance`, `specula-locus`) and compile `specula-logic` without
//!    its `build` (Cargo) feature.
//! 2. Both stripped crates also type-check cleanly with `--features steam`.
//! 3. `specula export` hard-refuses export on missing or incomplete `licenses.json` (zero bypass).
//! 4. `specula export --patch-against BASE.spak` produces a compact delta `patch.spak` that layers
//!    cleanly over `base.spak` in `PackStack`.
//! 5. Exporting Sepulcra (`games/sepulcra` + `games/sepulcra/licenses.json`) into an isolated temp
//!    folder with ZERO loose `assets/` or source tree runs stripped `sepulcra --headless --ticks 30`
//!    with clean exit and **0 listening TCP ports** (skipping only the GPU launch if Vulkan is
//!    unavailable, AGENTS rule 7).
//! 6. Exporting a `game.json` + compiled module project via `specula export` into an isolated temp
//!    folder with ZERO loose `assets/` runs `specula-player --headless --ticks 30` with clean exit
//!    and **0 listening TCP ports**, and strictly refuses tampered module `.dll`s and tampered
//!    sealed `.spak` archives BEFORE loading them!

use specula_core::Json;
use specula_pack::{AssetSource, PackOrigin, PackReader, PackStack, SealStatus};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

const FORBIDDEN_STRIPPED_CRATES: [&str; 6] = [
    "specula-protocol",
    "specula-studio",
    "specula-gustus",
    "specula-memoria",
    "specula-balance",
    "specula-locus",
];

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("workspace root")
}

fn specula_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_specula"))
}

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> TempDir {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        // Keep paths short on Windows so module linker command lines stay well under limits.
        let dir = std::env::temp_dir().join(format!("sp8-{tag}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");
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

fn copy_dir_recursive(src: &Path, dst: &Path) {
    std::fs::create_dir_all(dst).expect("mkdir dst");
    for entry in std::fs::read_dir(src).expect("read src dir") {
        let entry = entry.expect("dir entry");
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if entry.file_type().expect("file type").is_dir() {
            copy_dir_recursive(&from, &to);
        } else {
            std::fs::copy(&from, &to).expect("copy file");
        }
    }
}

fn assert_hygiene_clean(root: &Path) {
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).expect("read output dir") {
            let entry = entry.expect("entry");
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            assert_ne!(name, ".specula-cache", "forbidden cache dir in export: {}", path.display());
            assert_ne!(name, ".specula-trace", "forbidden trace dir in export: {}", path.display());
            assert_ne!(name, "assets", "loose assets/ dir must not exist in export: {}", path.display());
            if entry.file_type().expect("ft").is_dir() {
                stack.push(path);
            } else {
                let is_rs = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("rs"));
                assert!(!is_rs, "forbidden .rs source file in export: {}", path.display());
            }
        }
    }
}

fn cargo_build_bin(workspace: &Path, args: &[&str]) -> PathBuf {
    let out = Command::new("cargo")
        .current_dir(workspace)
        .args(args)
        .arg("--message-format=json")
        .output()
        .expect("spawn cargo build");
    assert!(
        out.status.success(),
        "cargo {:?} failed:\n{}",
        args,
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let mut exe = None;
    for line in stdout.lines() {
        let Ok(j) = Json::parse(line) else { continue };
        if j.get("reason").and_then(Json::as_str) == Some("compiler-artifact") {
            if let Some(p) = j.get("executable").and_then(Json::as_str) {
                let pb = PathBuf::from(p);
                if pb.is_file() {
                    exe = Some(pb);
                }
            }
        }
    }
    exe.unwrap_or_else(|| panic!("cargo {:?} produced no executable artifact", args))
}

/// Spawns a standalone executable, monitors OS TCP listeners while it runs to guarantee 0 bound
/// listening TCP ports, and returns `(exit_code, stderr_text)`.
fn run_standalone_and_assert_zero_tcp(exe: &Path, cwd: &Path, args: &[&str]) -> (i32, String) {
    let mut child = Command::new(exe)
        .current_dir(cwd)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap_or_else(|e| panic!("failed to spawn {}: {e}", exe.display()));
    let pid = child.id();
    let started = Instant::now();
    let mut observed_ports: Vec<u16> = Vec::new();

    let status = loop {
        if let Ok(listeners) = specula_sys::net::tcp_listeners() {
            for (port, owner_pid) in listeners {
                if owner_pid == pid && !observed_ports.contains(&port) {
                    observed_ports.push(port);
                }
            }
        }
        if let Some(st) = child.try_wait().expect("try_wait child") {
            break st;
        }
        assert!(
            started.elapsed() < specula_core::HANG_BOUND,
            "standalone binary {} hung past HANG_BOUND",
            exe.display()
        );
        std::thread::sleep(Duration::from_millis(15));
    };

    let output = child.wait_with_output().expect("wait_with_output");
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(
        observed_ports.is_empty(),
        "stripped binary {} MUST bind 0 TCP ports, but bound ports {:?}",
        exe.display(),
        observed_ports
    );
    (status.code().unwrap_or(-1), stderr)
}

#[test]
fn cargo_tree_proves_stripped_binaries_exclude_agent_and_editor_crates() {
    let root = repo_root();

    for (label, args) in [
        ("specula-player", vec!["tree", "-p", "specula-player", "-e", "normal", "-f", "{p} {f}"]),
        (
            "sepulcra-app --no-default-features",
            vec!["tree", "-p", "sepulcra-app", "--no-default-features", "-e", "normal", "-f", "{p} {f}"],
        ),
    ] {
        let out = Command::new("cargo")
            .current_dir(&root)
            .args(&args)
            .output()
            .expect("run cargo tree");
        assert!(
            out.status.success(),
            "cargo tree for {label} failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let tree = String::from_utf8_lossy(&out.stdout);
        for forbidden in FORBIDDEN_STRIPPED_CRATES {
            assert!(
                !tree.contains(forbidden),
                "{label} dependency tree MUST NOT contain {forbidden}:\n{tree}"
            );
        }
        for line in tree.lines() {
            if line.contains("specula-logic v") {
                assert!(
                    !line.contains("build"),
                    "{label} MUST compile specula-logic without 'build' feature (zero Cargo): {line}"
                );
            }
            if line.contains("specula v") {
                assert!(
                    !line.contains("agent") && !line.contains("editor"),
                    "{label} MUST compile specula without 'agent'/'editor' features: {line}"
                );
            }
        }
    }

    // Verify both stripped crates also compile cleanly with optional `--features steam`.
    for (label, args) in [
        ("specula-player --features steam", vec!["check", "-p", "specula-player", "--features", "steam"]),
        (
            "sepulcra-app --no-default-features --features steam",
            vec!["check", "-p", "sepulcra-app", "--no-default-features", "--features", "steam"],
        ),
    ] {
        let out = Command::new("cargo")
            .current_dir(&root)
            .args(&args)
            .output()
            .expect("run cargo check steam");
        assert!(
            out.status.success(),
            "cargo check for {label} failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

#[test]
fn export_hard_refuses_unlicensed_or_missing_license_manifest() {
    let root = repo_root();
    let tmp = TempDir::new("lic");
    let proj = tmp.path().join("sepulcra_copy");
    let settings = tmp.path().join("settings");
    copy_dir_recursive(&root.join("games/sepulcra/assets"), &proj.join("assets"));

    // 1. Remove 1 entry (captions.json) from licenses.json -> MUST hard-refuse and write NO base.spak.
    let orig_lic = std::fs::read_to_string(root.join("games/sepulcra/licenses.json")).expect("read licenses.json");
    let stripped_lic: String = orig_lic
        .lines()
        .filter(|l| !l.contains("\"captions.json\""))
        .collect::<Vec<_>>()
        .join("\n");
    std::fs::write(proj.join("licenses.json"), stripped_lic).expect("write broken licenses.json");

    let out_bad = tmp.path().join("out_bad");
    let res = Command::new(specula_bin())
        .args([
            "export",
            &proj.to_string_lossy(),
            "--out",
            &out_bad.to_string_lossy(),
            "--skip-build",
            "--settings",
            &settings.to_string_lossy(),
        ])
        .output()
        .expect("run specula export");
    assert!(!res.status.success(), "export MUST refuse missing asset licence");
    let json = Json::parse(&String::from_utf8_lossy(&res.stdout)).expect("structured JSON refusal");
    assert_eq!(json.get("error").and_then(Json::as_str), Some("license_refused"), "{json}");
    let offending = json
        .get("offending_paths")
        .and_then(Json::as_array)
        .expect("offending_paths array");
    assert!(
        offending.iter().any(|v| v.as_str() == Some("captions.json")),
        "offending_paths must name captions.json: {json}"
    );
    assert!(!out_bad.join("base.spak").exists(), "base.spak MUST NOT be written on licence refusal");

    // 2. Remove licenses.json completely -> MUST hard-refuse with license_missing.
    std::fs::remove_file(proj.join("licenses.json")).expect("remove licenses.json");
    let out_missing = tmp.path().join("out_missing");
    let res2 = Command::new(specula_bin())
        .args([
            "export",
            &proj.to_string_lossy(),
            "--out",
            &out_missing.to_string_lossy(),
            "--skip-build",
            "--settings",
            &settings.to_string_lossy(),
        ])
        .output()
        .expect("run specula export without licenses.json");
    assert!(!res2.status.success(), "export MUST refuse missing licenses.json");
    let json2 = Json::parse(&String::from_utf8_lossy(&res2.stdout)).expect("structured JSON refusal");
    assert_eq!(json2.get("error").and_then(Json::as_str), Some("license_missing"), "{json2}");
    assert!(!out_missing.join("base.spak").exists());

    // 3. Adversarial R2-3 proof: restore valid licenses.json, verify `--check` writes 0 files,
    //    and verify `--out` equal to project dir or inside `assets/` is refused with `invalid_out`.
    std::fs::write(proj.join("licenses.json"), orig_lic).expect("restore licenses.json");
    let dry_out = tmp.path().join("should_not_exist");
    let res_check = Command::new(specula_bin())
        .args([
            "export",
            &proj.to_string_lossy(),
            "--out",
            &dry_out.to_string_lossy(),
            "--check",
            "--settings",
            &settings.to_string_lossy(),
        ])
        .output()
        .expect("run specula export --check");
    assert!(res_check.status.success(), "export --check failed: {}", String::from_utf8_lossy(&res_check.stdout));
    assert!(!dry_out.exists(), "export --check must not create --out directory");
    assert!(!proj.join("base.spak").exists());

    for bad_out in [proj.clone(), proj.join("assets").join("nested_out")] {
        let res_overlap = Command::new(specula_bin())
            .args([
                "export",
                &proj.to_string_lossy(),
                "--out",
                &bad_out.to_string_lossy(),
                "--skip-build",
                "--settings",
                &settings.to_string_lossy(),
            ])
            .output()
            .expect("run specula export with overlapping --out");
        assert!(!res_overlap.status.success(), "export MUST refuse overlapping --out {}", bad_out.display());
        let j = Json::parse(&String::from_utf8_lossy(&res_overlap.stdout)).expect("invalid_out JSON");
        assert_eq!(j.get("error").and_then(Json::as_str), Some("invalid_out"), "{j}");
    }
    assert!(!proj.join("base.spak").exists(), "overlapping --out must never write base.spak into project");
}

#[test]
fn export_delta_patch_against_base_pack() {
    let root = repo_root();
    let tmp = TempDir::new("delta");
    let proj = tmp.path().join("sepulcra_copy");
    let settings = tmp.path().join("settings");
    copy_dir_recursive(&root.join("games/sepulcra/assets"), &proj.join("assets"));
    std::fs::copy(root.join("games/sepulcra/licenses.json"), proj.join("licenses.json")).expect("copy licenses.json");

    let base_out = tmp.path().join("base_out");
    let res_base = Command::new(specula_bin())
        .args([
            "export",
            &proj.to_string_lossy(),
            "--out",
            &base_out.to_string_lossy(),
            "--skip-build",
            "--settings",
            &settings.to_string_lossy(),
        ])
        .output()
        .expect("run base export");
    assert!(
        res_base.status.success(),
        "base export failed:\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&res_base.stdout),
        String::from_utf8_lossy(&res_base.stderr)
    );
    let base_spak = base_out.join("base.spak");
    let base_len = std::fs::metadata(&base_spak).expect("base.spak").len();

    // Mutate captions.json and add one new licenced file.
    let updated_captions = "{\n  \"format\": \"specula.captions.v1\",\n  \"bolt_fire\": \"Delta bolt fire\"\n}\n";
    std::fs::write(proj.join("assets/captions.json"), updated_captions).expect("update captions.json");
    std::fs::write(proj.join("assets/delta_note.txt"), "patched v2\n").expect("add delta_note.txt");
    let mut lic = std::fs::read_to_string(proj.join("licenses.json")).expect("read licenses.json");
    let add_entry = ",\n    { \"path\": \"delta_note.txt\", \"spdx\": \"MIT\", \"author\": \"Specula contributors\", \"source\": \"delta test\", \"generated_by_engine\": false }\n  ]";
    let pos = lic.rfind(']').expect("closing bracket in licenses.json");
    lic.replace_range(pos..pos + 1, add_entry);
    std::fs::write(proj.join("licenses.json"), lic).expect("update licenses.json");

    let patch_out = tmp.path().join("patch_out");
    let res_patch = Command::new(specula_bin())
        .args([
            "export",
            &proj.to_string_lossy(),
            "--out",
            &patch_out.to_string_lossy(),
            "--patch-against",
            &base_spak.to_string_lossy(),
            "--skip-build",
            "--settings",
            &settings.to_string_lossy(),
        ])
        .output()
        .expect("run delta export");
    assert!(
        res_patch.status.success(),
        "delta export failed:\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&res_patch.stdout),
        String::from_utf8_lossy(&res_patch.stderr)
    );
    let patch_spak = patch_out.join("patch.spak");
    let patch_len = std::fs::metadata(&patch_spak).expect("patch.spak").len();
    assert!(
        patch_len < base_len / 2,
        "delta patch.spak ({patch_len} B) must be much smaller than base.spak ({base_len} B)"
    );

    let rel_json = Json::parse(&std::fs::read_to_string(patch_out.join("release.json")).expect("read release.json"))
        .expect("parse release.json");
    let p0 = &rel_json.get("packs").and_then(Json::as_array).expect("packs")[0];
    assert_eq!(p0.get("delta").and_then(Json::as_bool), Some(true));
    assert_eq!(p0.get("modified").and_then(Json::as_u64), Some(1));
    assert_eq!(p0.get("added").and_then(Json::as_u64), Some(1));
    assert_eq!(p0.get("deleted").and_then(Json::as_u64), Some(0));

    // Mount base + patch in PackStack and verify layered resolution.
    let mut stack = PackStack::new();
    stack.push(PackOrigin::Base, PackReader::open(&base_spak).expect("open base"));
    stack.push(PackOrigin::Patch(1), PackReader::open(&patch_spak).expect("open patch"));
    assert_eq!(stack.read_text("captions.json").expect("read patched captions"), updated_captions);
    assert_eq!(stack.read_text("delta_note.txt").expect("read added file"), "patched v2\n");
    assert!(stack.exists("ui/hud.json"), "unchanged base assets stay visible");
}

#[test]
fn export_and_launch_sepulcra_standalone_zero_loose_assets_and_zero_tcp_ports() {
    let root = repo_root();
    let sepulcra_exe = cargo_build_bin(
        &root,
        &["build", "-p", "sepulcra-app", "--no-default-features", "--bin", "sepulcra"],
    );

    let tmp = TempDir::new("sep");
    let out = tmp.path().join("bundle");
    let settings = tmp.path().join("settings");
    let res = Command::new(specula_bin())
        .args([
            "export",
            &root.join("games/sepulcra").to_string_lossy(),
            "--out",
            &out.to_string_lossy(),
            "--hosted-bin",
            &sepulcra_exe.to_string_lossy(),
            "--settings",
            &settings.to_string_lossy(),
        ])
        .output()
        .expect("run specula export for Sepulcra");
    assert!(
        res.status.success(),
        "Sepulcra export failed:\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&res.stdout),
        String::from_utf8_lossy(&res.stderr)
    );

    assert_hygiene_clean(&out);
    assert!(out.join("base.spak").is_file());
    assert!(out.join("LICENSES.txt").is_file());
    assert!(out.join("release.json").is_file());

    let notices = std::fs::read_to_string(out.join("LICENSES.txt")).expect("read LICENSES.txt");
    assert!(notices.contains("MIT OR Apache-2.0"), "LICENSES.txt must include SPDX");

    let rel = Json::parse(&std::fs::read_to_string(out.join("release.json")).expect("read release.json"))
        .expect("parse release.json");
    assert_eq!(rel.get("format").and_then(Json::as_str), Some("specula.release.v1"));
    assert_eq!(rel.get("stripped_runtime").and_then(Json::as_bool), Some(true));
    assert_eq!(rel.get("steam_optional").and_then(Json::as_bool), Some(true));
    assert_eq!(rel.get("mod_api_version").and_then(Json::as_u64), Some(1));
    assert_eq!(
        rel.get("module_abi_version").and_then(Json::as_u64),
        Some(u64::from(specula::logic::ABI_VERSION))
    );

    // Verify pack contents and OS SHA-256 seal on Windows.
    let pack = PackReader::open(&out.join("base.spak")).expect("open base.spak");
    assert!(pack.entries().len() >= 180, "expected Sepulcra assets, got {}", pack.entries().len());
    let pack_json = &rel.get("packs").and_then(Json::as_array).expect("packs")[0];
    if let Some(sha) = pack_json.get("sha256").and_then(Json::as_str) {
        let verified = specula_pack::verify_seal(&out.join("base.spak"), sha).expect("verify_seal");
        assert!(matches!(verified, SealStatus::Verified(_) | SealStatus::UnsupportedPlatform));
    }

    // Launch the exported stripped Sepulcra binary from the isolated bundle folder (ZERO loose assets!).
    let staged_exe = out.join(sepulcra_exe.file_name().expect("exe name"));
    assert!(staged_exe.is_file(), "staged sepulcra binary missing");

    // Adversarial R1-1 proof: replacing base.spak beside stripped sepulcra.exe with a brand-new
    // forged valid-CRC-32 pack MUST be hard-refused via release.json OS SHA-256 seal verification.
    if pack_json.get("sha256").and_then(Json::as_str).is_some() {
        let pack_path = out.join("base.spak");
        let orig_pack = std::fs::read(&pack_path).expect("read original base.spak");
        let mut forged = specula_pack::PackBuilder::new();
        forged.add_bytes("forged.txt", b"valid crc forged pack".to_vec()).expect("add forged");
        let (forged_bytes, _) = forged.build_bytes().expect("build forged pack");
        std::fs::write(&pack_path, &forged_bytes).expect("write forged base.spak");
        let (bad_code, bad_stderr) = run_standalone_and_assert_zero_tcp(
            &staged_exe,
            &out,
            &["--headless", "--ticks", "5", "--settings", "off"],
        );
        assert_ne!(bad_code, 0, "stripped sepulcra.exe MUST refuse forged valid-CRC base.spak");
        assert!(
            bad_stderr.contains("seal mismatch"),
            "expected pack seal mismatch error on sepulcra.exe, got:\n{bad_stderr}"
        );
        std::fs::write(&pack_path, &orig_pack).expect("restore valid base.spak");
    }

    // Adversarial R2-1 proof: dropping an unlisted, unsealed `patch_000.spak` beside a valid
    // `release.json` + `base.spak` MUST be ignored (never auto-mounted to poison sealed assets).
    let poison_sep = out.join("patch_000.spak");
    {
        let mut pb = specula_pack::PackBuilder::new_delta();
        pb.add_bytes("ui/hud.json", b"NOT VALID JSON {{{".to_vec()).expect("add poison hud");
        pb.add_bytes("ui/title.json", b"NOT VALID JSON {{{".to_vec()).expect("add poison title");
        let (bytes, _) = pb.build_bytes().expect("build poison patch");
        std::fs::write(&poison_sep, &bytes).expect("write unlisted patch_000.spak");
    }

    let saves = tmp.path().join("saves");
    let cache = tmp.path().join("cache");
    let crash = tmp.path().join("crash");
    let (code, stderr) = run_standalone_and_assert_zero_tcp(
        &staged_exe,
        &out,
        &[
            "--headless",
            "--ticks",
            "30",
            "--settings",
            "off",
            "--saves",
            &saves.to_string_lossy(),
            "--cache",
            &cache.to_string_lossy(),
            "--crash-dir",
            &crash.to_string_lossy(),
        ],
    );
    let _ = std::fs::remove_file(&poison_sep);
    if code != 0 && stderr.contains("GPU init failed") {
        eprintln!("skipped Sepulcra headless launch: Vulkan GPU unavailable ({stderr})");
        return;
    }
    assert_eq!(code, 0, "exported stripped Sepulcra failed (exit {code}):\n{stderr}");
}

#[test]
fn export_and_launch_shell_project_with_module_and_refuse_tampered_module() {
    let root = repo_root();
    let player_exe = cargo_build_bin(&root, &["build", "-p", "specula-player", "--bin", "specula-player"]);

    let tmp = TempDir::new("mod");
    let settings = tmp.path().join("settings");
    let projects_parent = tmp.path().join("p");
    std::fs::create_dir_all(&projects_parent).expect("mkdir p");

    // Create a complete minimal `game.json` + module project using `specula new`.
    let new_res = Command::new(specula_bin())
        .args([
            "new",
            "probe",
            "--in",
            &projects_parent.to_string_lossy(),
            "--settings",
            &settings.to_string_lossy(),
        ])
        .output()
        .expect("run specula new");
    assert!(
        new_res.status.success(),
        "specula new failed:\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&new_res.stdout),
        String::from_utf8_lossy(&new_res.stderr)
    );
    let proj_dir = projects_parent.join("probe");

    // Provide a valid specula.licenses.v1 covering all scaffolded assets.
    let licenses = r#"{
  "format": "specula.licenses.v1",
  "notes": "Minimal game.json + module test fixture",
  "entries": [
    { "prefix": "ui/", "spdx": "MIT OR Apache-2.0", "author": "Specula contributors", "source": "scaffolded UI screen", "generated_by_engine": true },
    { "prefix": "strings/", "spdx": "MIT OR Apache-2.0", "author": "Specula contributors", "source": "scaffolded string table", "generated_by_engine": true },
    { "path": "style.json", "spdx": "MIT OR Apache-2.0", "author": "Specula contributors", "source": "scaffolded style", "generated_by_engine": true }
  ]
}"#;
    std::fs::write(proj_dir.join("licenses.json"), licenses).expect("write licenses.json");

    let out = tmp.path().join("bundle");
    let exp_res = Command::new(specula_bin())
        .args([
            "export",
            &proj_dir.to_string_lossy(),
            "--out",
            &out.to_string_lossy(),
            "--hosted-bin",
            &player_exe.to_string_lossy(),
            "--settings",
            &settings.to_string_lossy(),
        ])
        .output()
        .expect("run specula export on shell project");
    assert!(
        exp_res.status.success(),
        "shell export failed:\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&exp_res.stdout),
        String::from_utf8_lossy(&exp_res.stderr)
    );
    // Adversarial R1-2 proof: module build during `specula export` MUST happen in the per-user
    // operator build folder, NEVER inside `<project>/target` or `<project>/modules/.../target`.
    assert!(
        !proj_dir.join("target").exists() && !proj_dir.join("modules/probe/target").exists(),
        "specula export must build modules outside the project folder"
    );

    assert_hygiene_clean(&out);
    let rel = Json::parse(&std::fs::read_to_string(out.join("release.json")).expect("read release.json"))
        .expect("parse release.json");
    assert_eq!(rel.get("format").and_then(Json::as_str), Some("specula.release.v1"));
    assert_eq!(rel.get("stripped_runtime").and_then(Json::as_bool), Some(true));
    let mods = rel.get("modules").and_then(Json::as_array).expect("modules array");
    assert_eq!(mods.len(), 1, "expected 1 compiled module in release.json: {rel}");
    let mod_rel_file = mods[0].get("file").and_then(Json::as_str).expect("module file");
    let mod_disk_path = out.join(mod_rel_file);
    assert!(mod_disk_path.is_file(), "staged module missing: {}", mod_disk_path.display());

    let staged_player = out.join(player_exe.file_name().expect("player exe name"));
    assert!(staged_player.is_file(), "staged specula-player missing");

    // 1. Tampered module refusal (runs BEFORE GPU init, so ALWAYS verified even without Vulkan!).
    let orig_mod_bytes = std::fs::read(&mod_disk_path).expect("read module bytes");
    let mut tampered = orig_mod_bytes.clone();
    let flip_idx = tampered.len() / 2;
    tampered[flip_idx] ^= 0xFF;
    std::fs::write(&mod_disk_path, &tampered).expect("write tampered module");
    let (bad_code, bad_stderr) = run_standalone_and_assert_zero_tcp(
        &staged_player,
        &out,
        &["--headless", "--ticks", "5", "--settings", "off"],
    );
    assert_ne!(bad_code, 0, "specula-player MUST refuse tampered module DLL");
    assert!(
        bad_stderr.contains("failed verification") || bad_stderr.contains("CRC-32") || bad_stderr.contains("SHA-256"),
        "expected module verification failure message, got:\n{bad_stderr}"
    );
    std::fs::write(&mod_disk_path, &orig_mod_bytes).expect("restore valid module");

    // 2. Tampered .spak seal refusal on Windows (where OS SHA-256 seal is populated).
    let pack_json = &rel.get("packs").and_then(Json::as_array).expect("packs")[0];
    if pack_json.get("sha256").and_then(Json::as_str).is_some() {
        let pack_path = out.join("base.spak");
        let orig_pack = std::fs::read(&pack_path).expect("read base.spak");
        let mut bad_pack = orig_pack.clone();
        let last = bad_pack.len() - 1;
        bad_pack[last] ^= 0x01;
        std::fs::write(&pack_path, &bad_pack).expect("write tampered base.spak");
        let (seal_code, seal_stderr) = run_standalone_and_assert_zero_tcp(
            &staged_player,
            &out,
            &["--headless", "--ticks", "5", "--settings", "off"],
        );
        assert_ne!(seal_code, 0, "specula-player MUST refuse tampered base.spak seal");
        assert!(
            seal_stderr.contains("seal mismatch"),
            "expected pack seal mismatch error, got:\n{seal_stderr}"
        );
        std::fs::write(&pack_path, &orig_pack).expect("restore valid base.spak");
    }

    // 3. Adversarial R2-1 proof: dropping an unlisted `patch_000.spak` poisoning `game.json`
    //    beside `release.json` + `base.spak` MUST be ignored by `specula-player` (otherwise
    //    `Shell::open_from_source` would immediately fail parsing the poisoned `game.json`!).
    let poison_player = out.join("patch_000.spak");
    {
        let mut pb = specula_pack::PackBuilder::new_delta();
        pb.add_bytes("game.json", b"POISONED UNSEALED PATCH {{{".to_vec()).expect("add poison game.json");
        let (bytes, _) = pb.build_bytes().expect("build poison patch");
        std::fs::write(&poison_player, &bytes).expect("write unlisted patch_000.spak");
    }

    // 4. Clean headless launch of exported `specula-player` with ZERO loose assets & ZERO TCP ports!
    let saves = tmp.path().join("saves");
    let cache = tmp.path().join("cache");
    let crash = tmp.path().join("crash");
    let (code, stderr) = run_standalone_and_assert_zero_tcp(
        &staged_player,
        &out,
        &[
            "--headless",
            "--ticks",
            "30",
            "--settings",
            "off",
            "--saves",
            &saves.to_string_lossy(),
            "--cache",
            &cache.to_string_lossy(),
            "--crash-dir",
            &crash.to_string_lossy(),
        ],
    );
    let _ = std::fs::remove_file(&poison_player);
    if code != 0 && stderr.contains("GPU init failed") {
        eprintln!("skipped specula-player headless launch: Vulkan GPU unavailable ({stderr})");
        return;
    }
    assert_eq!(code, 0, "exported specula-player failed (exit {code}):\n{stderr}");
}
