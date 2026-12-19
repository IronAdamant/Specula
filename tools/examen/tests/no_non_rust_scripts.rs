//! Permanent Rule 16 guard: no Python, shell, or PowerShell scripts are tracked in this repository.
//!
//! All repository tooling, live checks, benchmarks, and fixture generators live in Rust under
//! `tools/examen` (and `tools/tabula`).

use std::path::Path;
use std::process::Command;

#[test]
fn no_non_rust_scripts_tracked() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let out = match Command::new("git")
        .arg("-C")
        .arg(&root)
        .args(["ls-files", "*.py", "*.sh", "*.ps1"])
        .output()
    {
        Ok(o) if o.status.success() => o.stdout,
        _ => {
            println!("skipping: git is not available here");
            return;
        }
    };
    let text = String::from_utf8_lossy(&out);
    let found: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    assert!(
        found.is_empty(),
        "AGENTS.md Rule 16 forbids tracked .py/.sh/.ps1 scripts (port to Rust in tools/examen):\n{}",
        found.join("\n")
    );
}
