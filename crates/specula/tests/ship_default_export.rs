//! The path a person with a new project takes to a game that runs without the editor, with no flag
//! that hands the exporter something already built: `specula new`, `specula export`, then a patch that
//! changes one line of the string table, laid over the exported bundle.
//!
//! It builds `specula-player` and the project's module in release, so it is among the slow tests. The
//! player verifies its packs and modules before it meets the GPU: on a machine without Vulkan the
//! launches stop at "GPU init failed", and everything before that is still held.

use specula_core::checksum::crc32;
use specula_core::Json;
use specula_pack::{AssetSource, PackOrigin, PackReader, PackStack, SealStatus};
use std::path::{Path, PathBuf};
use std::process::Command;

#[path = "support/exported_bundle.rs"]
mod exported_bundle;
use exported_bundle::{run_standalone_and_assert_zero_tcp, specula_bin, TempDir};

const LICENSES: &str = r#"{
  "format": "specula.licenses.v1",
  "entries": [
    { "prefix": "ui/", "spdx": "MIT OR Apache-2.0", "author": "Specula contributors", "source": "scaffolded UI screen", "generated_by_engine": true },
    { "prefix": "strings/", "spdx": "MIT OR Apache-2.0", "author": "Specula contributors", "source": "scaffolded string table", "generated_by_engine": true },
    { "path": "style.json", "spdx": "MIT OR Apache-2.0", "author": "Specula contributors", "source": "scaffolded style", "generated_by_engine": true }
  ]
}"#;

const STRINGS: &str = "assets/strings/en.json";

fn specula(args: &[&str], settings: &Path) {
    let out = Command::new(specula_bin()).args(args).arg("--settings").arg(settings).output().expect("run specula");
    assert!(
        out.status.success(),
        "specula {args:?} failed:\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

fn release_in(bundle: &Path) -> Json {
    Json::parse(&std::fs::read_to_string(bundle.join("release.json")).expect("read release.json")).expect("parse release.json")
}

fn listed<'a>(release: &'a Json, key: &str) -> &'a [Json] {
    release.get(key).and_then(Json::as_array).unwrap_or_else(|| panic!("release.json has no {key}: {release}"))
}

fn text<'a>(entry: &'a Json, key: &str) -> &'a str {
    entry.get(key).and_then(Json::as_str).unwrap_or_else(|| panic!("no {key} in {entry}"))
}

fn lay_over(patch: &Path, bundle: &Path) {
    for entry in std::fs::read_dir(patch).expect("read the patch's folder") {
        let entry = entry.expect("entry");
        assert!(entry.file_type().expect("file type").is_file(), "a patch is files beside each other: {}", entry.path().display());
        std::fs::copy(entry.path(), bundle.join(entry.file_name())).expect("lay a patch file over the bundle");
    }
}

/// The packs a bundle's release lists, in its order, each holding the seal it is listed with.
fn mount_as_listed(bundle: &Path) -> PackStack {
    let release = release_in(bundle);
    let mut stack = PackStack::new();
    for (i, pack) in listed(&release, "packs").iter().enumerate() {
        let path = bundle.join(text(pack, "file"));
        if let Some(sha256) = pack.get("sha256").and_then(Json::as_str) {
            let status = specula_pack::verify_seal(&path, sha256).expect("verify the seal");
            assert!(matches!(status, SealStatus::Verified(_)), "{}: {status:?}", path.display());
        }
        let origin = if i == 0 { PackOrigin::Base } else { PackOrigin::Patch(i as u32) };
        stack.push(origin, PackReader::open(&path).expect("open a listed pack"));
    }
    stack
}

/// The one module a bundle's release lists, which is there and is the file that was listed.
fn listed_module(bundle: &Path) -> PathBuf {
    let release = release_in(bundle);
    let modules = listed(&release, "modules");
    assert_eq!(modules.len(), 1, "the scaffold has one module: {release}");
    let path = bundle.join(text(&modules[0], "file"));
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("listed module {}: {e}", path.display()));
    assert_eq!(modules[0].get("crc32").and_then(Json::as_u64), Some(u64::from(crc32(&bytes))));
    path
}

/// Plays the listed executable as far as this platform supports. The non-Windows
/// loader verifies the module bytes before returning its explicit unsupported error.
fn play(bundle: &Path, scratch: &Path) {
    let (code, stderr) = launch(bundle, scratch);
    if !cfg!(windows) && code != 0 && stderr.contains("(unsupported): loading module libraries is not implemented on this platform yet") {
        eprintln!("skipped native module execution after verification: {stderr}");
        return;
    }
    if code != 0 && stderr.contains("GPU init failed") {
        eprintln!("skipped playing {}: packs and modules were accepted, Vulkan is unavailable ({stderr})", bundle.display());
        return;
    }
    assert_eq!(code, 0, "{} did not play:\n{stderr}", bundle.display());
}

fn launch(bundle: &Path, scratch: &Path) -> (i32, String) {
    let release = release_in(bundle);
    let exe = bundle.join(text(release.get("game").expect("game"), "executable"));
    assert!(exe.is_file(), "the release names an executable that is not in the bundle: {}", exe.display());
    let folder = |name: &str| scratch.join(name).to_string_lossy().into_owned();
    let (saves, cache, crash) = (folder("saves"), folder("cache"), folder("crash"));
    run_standalone_and_assert_zero_tcp(
        &exe,
        bundle,
        &["--headless", "--ticks", "30", "--settings", "off", "--saves", &saves, "--cache", &cache, "--crash-dir", &crash],
    )
}

#[test]
fn a_new_project_exports_with_no_flags_and_a_strings_patch_keeps_its_assets_and_module() {
    let tmp = TempDir::new("def");
    let settings = tmp.path().join("settings");
    let parent = tmp.path().join("p");
    std::fs::create_dir_all(&parent).expect("mkdir p");
    specula(&["new", "probe", "--in", &parent.to_string_lossy()], &settings);
    let project = parent.join("probe");
    std::fs::write(project.join("licenses.json"), LICENSES).expect("write licenses.json");

    let bundle = tmp.path().join("bundle");
    specula(&["export", &project.to_string_lossy(), "--out", &bundle.to_string_lossy()], &settings);
    let base_release = release_in(&bundle);
    let module_as_shipped = std::fs::read(listed_module(&bundle)).expect("read the module");
    play(&bundle, tmp.path());

    let strings_path = project.join(STRINGS);
    let strings_before = std::fs::read_to_string(&strings_path).expect("read the string table");
    let strings_after = strings_before.replace("\"title.start\": \"Start\"", "\"title.start\": \"Begin\"");
    assert_ne!(strings_before, strings_after, "the scaffold's string table has no title.start to change");
    std::fs::write(&strings_path, &strings_after).expect("change one string");

    let patch = tmp.path().join("patch");
    let base_pack = bundle.join("base.spak");
    specula(
        &["export", &project.to_string_lossy(), "--out", &patch.to_string_lossy(), "--patch-against", &base_pack.to_string_lossy()],
        &settings,
    );
    let delta = PackReader::open(&patch.join("patch.spak")).expect("open patch.spak");
    let carried: Vec<&str> = delta.entries().iter().map(|e| e.path.as_str()).collect();
    assert_eq!(carried, [STRINGS], "the patch holds the changed table and nothing else");

    lay_over(&patch, &bundle);
    let patched_release = release_in(&bundle);
    assert_eq!(patched_release.get("game"), base_release.get("game"));
    assert_eq!(patched_release.get("modules"), base_release.get("modules"));
    assert_eq!(listed(&patched_release, "packs")[0], listed(&base_release, "packs")[0]);

    let stack = mount_as_listed(&bundle);
    assert_eq!(stack.read_text(STRINGS).expect("the patched table"), strings_after);
    let base = PackReader::open(&base_pack).expect("open base.spak");
    assert!(base.len() > 1, "the scaffold ships more than its string table");
    for entry in base.entries().iter().filter(|e| e.path != STRINGS) {
        assert_eq!(
            stack.read_bytes(&entry.path).expect("an unchanged file"),
            base.read_bytes(&entry.path).expect("the base's file"),
            "{} changed under a patch that does not hold it",
            entry.path
        );
    }

    let module = listed_module(&bundle);
    assert_eq!(std::fs::read(&module).expect("read the module"), module_as_shipped);
    play(&bundle, tmp.path());

    // A changed module must fail the byte check, even where loading is unsupported.
    let mut tampered = module_as_shipped.clone();
    let middle = tampered.len() / 2;
    tampered[middle] ^= 0xFF;
    std::fs::write(&module, &tampered).expect("tamper with the module");
    let (code, stderr) = launch(&bundle, tmp.path());
    assert_ne!(code, 0, "the patched game played with a tampered module");
    assert!(stderr.contains("(tampered): module CRC-32 mismatch"), "{stderr}");
}
