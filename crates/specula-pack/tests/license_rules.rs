//! Integration tests for `specula.licenses.v1` manifest parsing, resolution, and enforcement.

use specula_pack::{
    render_notices, verify_licenses, LicenseIssueKind, LicenseManifest, PackError,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_TMP: AtomicU64 = AtomicU64::new(1);

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> TempDir {
        let id = NEXT_TMP.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "specula_lic_{label}_{}_{id}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("mkdir temp");
        TempDir(dir)
    }

    fn write(&self, rel: &str, bytes: &[u8]) {
        let p = self.0.join(rel);
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent).expect("mkdir parent");
        }
        fs::write(p, bytes).expect("write fixture");
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn prefix_precedence_default_inheritance_and_boundary_safety() {
    let dir = TempDir::new("precedence");
    dir.write("ui/hud.json", b"{}");
    dir.write("ui/sub/special.json", b"{}");
    dir.write("ui_extra/other.json", b"{}");
    dir.write("fonts/custom.ttf", b"TTF");
    dir.write(".DS_Store", b"hidden");
    dir.write(".specula-cache/cached.bin", b"cache");
    dir.write("Thumbs.db", b"win");
    dir.write("ui/backup.tmp", b"tmp");

    let text = r#"{
      "format": "specula.licenses.v1",
      "default": {
        "spdx": "MIT OR Apache-2.0",
        "author": "Studio Default",
        "source": "in-repo",
        "generated_by_engine": false
      },
      "entries": [
        { "prefix": "ui", "spdx": "CC-BY-4.0", "author": "UI Team", "source": "ui-kit", "generated_by_engine": false },
        { "prefix": "ui/sub/", "spdx": "CC0-1.0", "author": "Sub Team", "source": "sub-kit", "generated_by_engine": true },
        { "path": "ui/sub/special.json", "spdx": "LicenseRef-Studio-Custom-1.0", "author": "Lead", "source": "bespoke", "generated_by_engine": false, "notice": "Custom notice line." },
        { "path": "fonts/custom.ttf", "spdx": "OFL-1.1", "author": "Font Foundry", "source": "https://example.invalid/font", "generated_by_engine": false }
      ]
    }"#;

    let manifest = LicenseManifest::parse(text).expect("parse manifest");
    let audit = verify_licenses(dir.path(), &manifest).expect("verify clean");
    assert_eq!(audit.total_files, 4, "hidden/cache files must be skipped");
    assert!(audit.is_clean());

    let by_path = |p: &str| {
        audit
            .covered
            .iter()
            .find(|c| c.path == p)
            .expect("covered")
            .info
            .clone()
    };
    assert_eq!(by_path("ui/hud.json").spdx, "CC-BY-4.0");
    assert_eq!(by_path("ui/sub/special.json").spdx, "LicenseRef-Studio-Custom-1.0");
    // Prefix "ui" must NOT match sibling directory "ui_extra/other.json": falls back to default!
    assert_eq!(by_path("ui_extra/other.json").author, "Studio Default");
    assert_eq!(by_path("fonts/custom.ttf").spdx, "OFL-1.1");

    let notices = render_notices(&manifest, &audit);
    assert!(notices.contains("Custom notice line."));
    assert!(notices.contains("LicenseRef-Studio-Custom-1.0"));
    assert!(notices.contains("OFL-1.1"));
}

#[test]
fn hard_refuses_blank_author_blank_source_bad_spdx_and_duplicates() {
    let dir = TempDir::new("invalid_meta");
    dir.write("a.json", b"{}");
    dir.write("b.json", b"{}");

    let bad_manifest = r#"{
      "format": "specula.licenses.v1",
      "entries": [
        { "path": "a.json", "spdx": "NotARealSpdxId", "author": "   ", "source": "", "generated_by_engine": false },
        { "path": "a.json", "spdx": "MIT", "author": "Dup", "source": "dup", "generated_by_engine": false }
      ]
    }"#;

    let manifest = LicenseManifest::parse(bad_manifest).expect("structurally valid JSON");
    let err = verify_licenses(dir.path(), &manifest).expect_err("must hard-refuse");
    assert_eq!(err.code(), "license_audit_failed");
    let audit = err.license_audit().expect("LicenseAudit");

    assert_eq!(audit.missing, vec!["b.json"]);
    let kinds: Vec<LicenseIssueKind> = audit.invalid.iter().map(|i| i.kind).collect();
    assert!(kinds.contains(&LicenseIssueKind::BlankAuthor), "{kinds:?}");
    assert!(kinds.contains(&LicenseIssueKind::BlankSource), "{kinds:?}");
    assert!(kinds.contains(&LicenseIssueKind::InvalidSpdx), "{kinds:?}");
    assert!(kinds.contains(&LicenseIssueKind::DuplicateMatcher), "{kinds:?}");
}

#[test]
fn rejects_malformed_manifest_schemas() {
    for (label, json) in [
        ("wrong_format", r#"{"format":"other.v1","entries":[]}"#),
        ("missing_entries", r#"{"format":"specula.licenses.v1"}"#),
        (
            "both_path_and_prefix",
            r#"{"format":"specula.licenses.v1","entries":[{"path":"a.json","prefix":"a/","spdx":"MIT","author":"x","source":"y","generated_by_engine":false}]}"#,
        ),
        (
            "neither_path_nor_prefix",
            r#"{"format":"specula.licenses.v1","entries":[{"spdx":"MIT","author":"x","source":"y","generated_by_engine":false}]}"#,
        ),
    ] {
        let err = LicenseManifest::parse(json).expect_err(label);
        assert_eq!(err.code(), "invalid_license_manifest", "{label}: {err}");
    }

    let traversal = r#"{"format":"specula.licenses.v1","entries":[{"path":"../escape.json","spdx":"MIT","author":"x","source":"y","generated_by_engine":false}]}"#;
    let err = LicenseManifest::parse(traversal).expect_err("traversal in manifest");
    assert!(matches!(err, PackError::InvalidPath { .. }));
}

#[test]
fn detects_duplicate_prefix_rules_differing_only_by_trailing_slash() {
    let dir = TempDir::new("dup_prefix_slash");
    dir.write("assets/hero.json", b"{}");

    let dup_manifest = r#"{
      "format": "specula.licenses.v1",
      "entries": [
        { "prefix": "assets", "spdx": "MIT", "author": "A", "source": "a", "generated_by_engine": false },
        { "prefix": "assets/", "spdx": "Apache-2.0", "author": "B", "source": "b", "generated_by_engine": false }
      ]
    }"#;
    let manifest = LicenseManifest::parse(dup_manifest).expect("valid JSON");
    let err = verify_licenses(dir.path(), &manifest).expect_err("duplicate prefix must fail");
    let audit = err.license_audit().expect("audit");
    assert!(
        audit.invalid.iter().any(|i| i.kind == LicenseIssueKind::DuplicateMatcher),
        "expected DuplicateMatcher for 'assets' vs 'assets/', got {:?}",
        audit.invalid
    );
}
