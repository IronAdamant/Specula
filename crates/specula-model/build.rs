//! Emits a deterministic 64-bit source fingerprint (`SPECULA_MODEL_SRC_HASH`) over all Rust
//! sources across `specula-model/src`, `specula-corpus/src`, `specula-formae/src`, and
//! `specula-core/src` so cross-process `DiskStageCache` entries share artifacts across binaries
//! built from the same transitive source tree while invalidating on any upstream or nested edit.

use std::fs;
use std::path::{Path, PathBuf};

const SOURCE_ROOTS: &[(&str, &str)] = &[
    ("specula-model", "src"),
    ("specula-corpus", "../specula-corpus/src"),
    ("specula-formae", "../specula-formae/src"),
    ("specula-core", "../specula-core/src"),
];

fn collect_tree(dir: &Path, dirs: &mut Vec<PathBuf>, files: &mut Vec<PathBuf>) {
    dirs.push(dir.to_path_buf());
    let Ok(rd) = fs::read_dir(dir) else { return };
    let mut entries: Vec<_> = rd.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let Ok(ft) = entry.file_type() else { continue };
        if ft.is_symlink() {
            continue;
        }
        let p = entry.path();
        if ft.is_dir() {
            collect_tree(&p, dirs, files);
        } else if p.extension().and_then(|e| e.to_str()) == Some("rs") {
            files.push(p);
        }
    }
}

fn fnv1a_update(mut h: u64, bytes: &[u8]) -> u64 {
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &(crate_tag, rel_root) in SOURCE_ROOTS {
        let root = Path::new(rel_root);
        let mut dirs = Vec::new();
        let mut files = Vec::new();
        collect_tree(root, &mut dirs, &mut files);
        dirs.sort();
        files.sort();
        for dir in &dirs {
            println!("cargo:rerun-if-changed={}", dir.display());
        }
        for path in &files {
            println!("cargo:rerun-if-changed={}", path.display());
            let rel = path.strip_prefix(root).unwrap_or(path).to_string_lossy();
            h = fnv1a_update(h, crate_tag.as_bytes());
            h = fnv1a_update(h, b"/");
            h = fnv1a_update(h, rel.replace('\\', "/").as_bytes());
            h = fnv1a_update(h, &[0]);
            if let Ok(bytes) = fs::read(path) {
                h = fnv1a_update(h, &bytes);
            }
            h = fnv1a_update(h, &[0xff]);
        }
    }
    println!("cargo:rustc-env=SPECULA_MODEL_SRC_HASH={h:016x}");
}
