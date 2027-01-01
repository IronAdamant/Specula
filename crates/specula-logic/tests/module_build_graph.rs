//! Which packages' build code refuses a module build, checked with real Cargo: `cargo metadata`
//! lists a whole workspace, but only what the module's library build compiles counts. Skips
//! cleanly when Cargo isn't available.

use specula_logic::build::{cargo_program, run_cargo, BuildRequest};
use std::path::{Path, PathBuf};

fn no_cargo() -> bool {
    let missing = std::process::Command::new(cargo_program()).arg("--version").output().map_or(true, |o| !o.status.success());
    if missing {
        eprintln!("skipped: no cargo to build with");
    }
    missing
}

fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("module-build-graph").join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn write(path: PathBuf, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn package(root: &Path, name: &str, tables: &str) {
    write(root.join(name).join("Cargo.toml"), &format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2021\"\npublish = false\n\n{tables}"));
    write(root.join(name).join("src/lib.rs"), "pub fn probe() -> u32 { 1 }\n");
}

/// The repository's own example module depends on the SDK only, in a workspace where another
/// member (`specula-model`) has a build script.
#[test]
fn the_repositorys_sdk_only_module_builds() {
    if no_cargo() {
        return;
    }
    let repo = specula_logic::fix::canonical(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."));
    let mut req = BuildRequest::new(repo.join("games/ambulo"));
    req.target_dir = Some(scratch("ambulo-target"));
    let report = run_cargo(&req);
    assert!(report.ok, "{:?} {:?}", report.error, report.stderr_tail);
    assert!(report.library.is_some_and(|l| l.is_file()));
}

#[test]
fn only_build_code_the_modules_library_compiles_refuses_it() {
    if no_cargo() {
        return;
    }
    let depends = "scripted = { path = \"../scripted\" }\n";
    let cases: [(&str, String, bool); 5] = [
        ("unrelated_member", String::new(), false),
        ("dev_dependency", format!("[dev-dependencies]\n{depends}"), false),
        ("dependency", format!("[dependencies]\n{depends}"), true),
        ("transitive_dependency", "[dependencies]\nhelper = { path = \"../helper\" }\n".into(), true),
        ("build_dependency", format!("[build-dependencies]\n{depends}"), true),
    ];
    let mut failures = Vec::new();
    for (case, tables, refused) in cases {
        let root = scratch(case);
        write(root.join("Cargo.toml"), "[workspace]\nresolver = \"2\"\nmembers = [\"m\", \"helper\", \"scripted\"]\n");
        package(&root, "m", &format!("[lib]\ncrate-type = [\"cdylib\"]\n\n{tables}"));
        package(&root, "helper", &format!("[dependencies]\n{depends}"));
        package(&root, "scripted", "");
        let ran = root.join("scripted/ran");
        write(root.join("scripted/build.rs"), "fn main() { std::fs::write(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/ran\"), \"x\").unwrap(); }\n");
        let mut req = BuildRequest::new(root.join("m"));
        req.check = true;
        req.target_dir = Some(root.join("target"));
        let report = run_cargo(&req);
        let as_expected = if refused { !report.ok && report.error.as_ref().is_some_and(|e| e.0 == "build_script" && e.1.contains("scripted")) } else { report.ok };
        if !as_expected {
            failures.push(format!("{case}: ok={} error={:?} stderr={:?}", report.ok, report.error, report.stderr_tail));
        }
        if ran.exists() {
            failures.push(format!("{case}: the build script ran"));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

/// `cargo build --lib` with no `-p` builds a workspace root's `default-members`, whether or not
/// the module depends on them.
#[test]
fn a_module_cannot_make_cargo_build_a_script_through_default_members() {
    if no_cargo() {
        return;
    }
    let root = scratch("default_members");
    package(&root, "m", "[lib]\ncrate-type = [\"cdylib\"]\n\n[workspace]\nmembers = [\"scripted\"]\ndefault-members = [\"scripted\"]\n");
    package(&root.join("m"), "scripted", "");
    let ran = root.join("m/scripted/ran");
    write(root.join("m/scripted/build.rs"), "fn main() { std::fs::write(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/ran\"), \"x\").unwrap(); }\n");
    let mut req = BuildRequest::new(root.join("m"));
    req.check = true;
    req.target_dir = Some(root.join("target"));
    let report = run_cargo(&req);
    assert!(!ran.exists(), "the build script ran: {:?}", report.error);
    assert_eq!(report.error.as_ref().map(|e| e.0), Some("build_script"), "{report:?}");
}
