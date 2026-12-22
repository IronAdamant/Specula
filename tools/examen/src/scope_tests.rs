use std::collections::BTreeSet;

use super::*;
use crate::changed::READ_BY_TESTS;
use crate::run::root;

#[test]
fn every_read_by_tests_entry_has_a_scope_rule() {
    for &entry in READ_BY_TESTS {
        assert!(
            READ_BY_TESTS_RULES.iter().any(|r| r.prefix_or_path == entry),
            "changed::READ_BY_TESTS entry {entry:?} is missing a rule in scope::READ_BY_TESTS_RULES"
        );
    }
}

#[test]
fn gallery_only_change_scopes_to_gallery_test_and_skips_clippy_and_gpu() {
    let r = root();
    let ch = Change::of(
        "origin/main",
        vec![
            "docs/gallery/README.md".into(),
            "docs/gallery/2026-12-22-phase10/01-shot.jpg".into(),
            "docs/gallery/2026-12-22-phase10/entry.json".into(),
        ],
    );
    assert_eq!(ch.tier, Tier::Tests);
    let scope = Scope::compute("change", &ch, &r);
    match scope {
        Scope::Targeted { packages, run_docs_guards, run_gallery_check, run_clippy, needs_gpu, .. } => {
            assert!(run_docs_guards);
            assert!(run_gallery_check);
            assert!(!run_clippy, "pure gallery JPEG commit must not run clippy");
            assert!(!needs_gpu, "gallery test needs no GPU probe");
            assert_eq!(packages.len(), 1);
            let Some(TargetKind::Selective { tests, lib, all_tests, .. }) = packages.get("specula") else {
                panic!("expected selective specula gallery test, got {packages:?}");
            };
            assert!(!lib && !all_tests);
            assert_eq!(tests, &BTreeSet::from(["gallery".to_owned()]));
        }
        Scope::Workspace => panic!("gallery-only commit should scope tightly, not Workspace"),
    }
}

#[test]
fn single_integration_test_scopes_to_that_test_only() {
    let r = root();
    let ch = Change::of("origin/main", vec!["crates/specula/tests/superhuman_sight_zones.rs".into()]);
    assert_eq!(ch.tier, Tier::Tests);
    let Scope::Targeted { packages, run_clippy, needs_gpu, .. } = Scope::compute("change", &ch, &r) else {
        panic!("expected targeted scope");
    };
    assert!(run_clippy && needs_gpu);
    let Some(TargetKind::Selective { tests, .. }) = packages.get("specula") else {
        panic!("expected selective test target");
    };
    assert_eq!(tests, &BTreeSet::from(["superhuman_sight_zones".to_owned()]));
}

#[test]
fn engine_reverse_dep_closure_is_sound_and_skips_unrelated_crates() {
    let r = root();
    let ch_sight = Change::of("origin/main", vec!["crates/specula-sight/src/lib.rs".into()]);
    assert_eq!(ch_sight.tier, Tier::Engine);
    let Scope::Targeted { packages, total_workspace_packages, run_clippy, .. } = Scope::compute("change", &ch_sight, &r) else {
        panic!("specula-sight edit should scope via reverse-dep closure");
    };
    assert!(run_clippy);
    assert!(total_workspace_packages >= 50);
    assert!(packages.contains_key("specula-sight"));
    assert!(packages.contains_key("specula"));
    assert!(!packages.contains_key("specula-model"), "specula-model does not depend on specula-sight");
    assert!(!packages.contains_key("specula-audio"), "specula-audio does not depend on specula-sight");

    let ch_model = Change::of("origin/main", vec!["crates/specula-model/src/pilus/massa.rs".into()]);
    let Scope::Targeted { packages: mp, .. } = Scope::compute("change", &ch_model, &r) else {
        panic!("specula-model edit should scope via reverse-dep closure");
    };
    assert!(mp.contains_key("specula-model"));
    assert!(mp.contains_key("specula-anim"));
    assert!(mp.contains_key("specula-sight"));
    assert!(mp.contains_key("specula"));
    assert!(mp.contains_key("specula-tabula"));
    assert!(!mp.contains_key("specula-audio"));
    assert!(!mp.contains_key("specula-wasm"));
}

#[test]
fn root_manifests_games_and_sizers_always_fail_closed_to_workspace() {
    let r = root();
    for p in [
        "Cargo.toml",
        "Cargo.lock",
        "rust-toolchain.toml",
        ".github/workflows/ci.yml",
        "tools/examen/src/changed.rs",
        "tools/examen/src/scope.rs",
        "games/sepulcra/src/lib.rs",
        "crates/specula-model/Cargo.toml",
        "crates/specula-physics/clippy.toml",
        "evals/leverage/settings.json",
        "unknown/file.dat",
    ] {
        let ch = Change::of("origin/main", vec![p.into()]);
        assert_eq!(Scope::compute("change", &ch, &r), Scope::Workspace, "{p} must fail closed to Workspace");
    }
    // `--all` and `--tier` always run the full workspace.
    let ch = Change::of("origin/main", vec!["docs/gallery/README.md".into()]);
    assert_eq!(Scope::compute("all", &ch, &r), Scope::Workspace);
    assert_eq!(Scope::compute("tier", &ch, &r), Scope::Workspace);
}
