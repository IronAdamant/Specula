//! The nerve's calibration (docs/design/NERVUS.md, "The calibration set"): every instrument in
//! the workspace is listed in `specula_model::nervus::REGISTRY` with cases whose true value is
//! known in closed form, and every claimed bound holds on every case. A new measure is added with
//! its cases or not at all: an instrument declared anywhere (`Instrument::new`) and not listed
//! fails here, and so does a listed one with no case.
//!
//! The table of what each instrument claims and the worst it came to is written to the file
//! named by `SPECULA_CALIBRATION_TABLE`, when it is set.

use specula_core::numerus::Readings;
use specula_model::nervus::REGISTRY;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn every_listed_instrument_holds_its_calibration() {
    let mut failures = Vec::new();
    let mut table = String::from("instrument | claim | cases | worst error / (bound + allowance) | worst error / bound where the allowance is 0 | largest bound claimed\n");
    let mut names = BTreeSet::new();
    let mut each = String::from("
instrument | case | error | bound | allowance
");
    for entry in &REGISTRY {
        let name = entry.instrument.name();
        assert!(names.insert(name), "{name} is listed twice");
        let cases = (entry.cases)();
        if cases.is_empty() {
            failures.push(format!("{name}: no calibration case"));
            continue;
        }
        let (mut worst, mut tight, mut widest) = (0.0f64, 0.0f64, 0.0f64);
        for case in &cases {
            match case.check(entry.instrument) {
                Ok(c) => {
                    worst = worst.max(c.used());
                    if c.allowance == 0.0 && c.bound > 0.0 {
                        tight = tight.max(c.error / c.bound);
                    }
                    widest = widest.max(c.bound);
                    each += &format!("{name} | {} | {:.3e} | {:.3e} | {:.3e}
", case.name, c.error, c.bound, c.allowance);
                }
                Err(why) => failures.push(why),
            }
        }
        table += &format!("{name} | {} | {} | {worst:.3e} | {tight:.3e} | {widest:.3e}\n", entry.instrument.claim(), cases.len());
    }
    if let Ok(path) = std::env::var("SPECULA_CALIBRATION_TABLE") {
        std::fs::write(path, table + &each).expect("the table is written");
    }
    assert!(failures.is_empty(), "{} calibration failures:\n{}", failures.len(), failures.join("\n"));
}

/// Every `Instrument::new("name"` in the workspace's Rust sources, by file, but the record's own
/// module (whose tests declare instruments to test the record with).
fn declared() -> BTreeSet<(String, String)> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        let mut entries: Vec<_> = entries.flatten().map(|e| e.path()).collect();
        entries.sort();
        for p in entries {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if p.is_dir() {
                if name != "target" && !name.starts_with('.') {
                    walk(&p, out);
                }
            } else if name.ends_with(".rs") {
                out.push(p);
            }
        }
    }
    let root = workspace();
    let mut files = Vec::new();
    for top in ["crates", "games", "tools"] {
        walk(&root.join(top), &mut files);
    }
    assert!(files.len() > 100, "the workspace's sources were not found from {}", root.display());
    let mut out = BTreeSet::new();
    let marker = "Instrument::new(";
    for f in files {
        let rel = f.strip_prefix(&root).unwrap_or(&f).to_string_lossy().replace('\\', "/");
        if rel == "crates/specula-core/src/numerus.rs" || rel == "crates/specula-model/tests/calibratio.rs" {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&f) else { continue };
        let mut rest = text.as_str();
        while let Some(at) = rest.find(marker) {
            rest = &rest[at + marker.len()..];
            let trimmed = rest.trim_start();
            let name = trimmed.strip_prefix('"').and_then(|s| s.split('"').next()).unwrap_or("<not a literal>");
            out.insert((name.to_owned(), rel.clone()));
        }
    }
    out
}

#[test]
fn every_instrument_in_the_workspace_is_listed() {
    let listed: BTreeSet<&str> = REGISTRY.iter().map(|e| e.instrument.name()).collect();
    let declared = declared();
    let missing: Vec<String> = declared.iter().filter(|(n, _)| !listed.contains(n.as_str())).map(|(n, f)| format!("{n} ({f})")).collect();
    assert!(missing.is_empty(), "instruments declared but not in the registry (specula_model::nervus::REGISTRY), so never calibrated: {missing:?}");
    let found: BTreeSet<&str> = declared.iter().map(|(n, _)| n.as_str()).collect();
    for n in &listed {
        assert!(found.contains(n), "{n} is listed but its declaration was not found: the scan above is broken");
    }
}

/// The same input gives the same record, byte for byte: every case's reading, printed twice.
#[test]
fn the_same_input_gives_the_same_bytes() {
    let print = || {
        let mut all = Readings::new();
        for entry in &REGISTRY {
            for case in (entry.cases)() {
                all.push(format!("{}: {}", entry.instrument.name(), case.name), case.reading);
            }
        }
        all.to_json().to_string()
    };
    let (a, b) = (print(), print());
    assert!(a.len() > 1000);
    assert_eq!(a, b);
}
