use super::super::tests::{base_args, write_minimal_licenses, TempDir};
use super::super::{dylib_ext, run};
use super::*;
use crate::launch_cli::ExportArgs;
use specula_pack::{verify_seal, AssetSource, PackOrigin, PackStack};
use std::path::PathBuf;

const GAME: &str = r#"{"format": "specula.game.v1", "title": "Probe", "modules": ["modules/rules"]}"#;
const CHANGED_DATA: &str = r#"{"ok":"patched"}"#;

/// A project whose one module is already built, exported whole into `bundle`.
struct Exported {
    tmp: TempDir,
    project: PathBuf,
    bundle: PathBuf,
}

impl Exported {
    fn new(label: &str) -> Exported {
        let tmp = TempDir::new(label);
        let (project, bundle) = (tmp.0.join("project"), tmp.0.join("bundle"));
        std::fs::create_dir_all(project.join("modules/rules")).unwrap();
        std::fs::create_dir_all(project.join("target/release")).unwrap();
        write_minimal_licenses(&project);
        std::fs::write(project.join("game.json"), GAME).unwrap();
        std::fs::write(project.join("modules/rules/Cargo.toml"), "[package]\nname = \"rules\"\n").unwrap();
        std::fs::write(project.join("target/release").join(format!("rules.{}", dylib_ext())), b"the module as shipped").unwrap();
        let (code, answer) = run(&project, &base_args(Some(bundle.clone()), false));
        assert_eq!(code, 0, "base export failed: {answer}");
        Exported { tmp, project, bundle }
    }

    fn change_data(&self, text: &str) {
        std::fs::write(self.project.join("assets/data.json"), text).unwrap();
    }

    fn patch_args(&self, out: Option<PathBuf>) -> ExportArgs {
        let check = out.is_none();
        ExportArgs { patch_against: Some(self.bundle.join("base.spak")), ..base_args(out, check) }
    }

    fn patch_into(&self, out: &Path) -> Json {
        let (code, answer) = run(&self.project, &self.patch_args(Some(out.to_path_buf())));
        assert_eq!(code, 0, "patch export failed: {answer}");
        release_in(out)
    }

    fn edit_base_release(&self, edit: impl FnOnce(&mut Json)) {
        let mut release = release_in(&self.bundle);
        edit(&mut release);
        std::fs::write(self.bundle.join("release.json"), release.to_pretty()).unwrap();
    }

    /// The patch is refused with `code`, by the dry run as by the export, and nothing is written.
    fn assert_refused(&self, code: &str) {
        let out = self.tmp.0.join("refused");
        for args in [self.patch_args(None), self.patch_args(Some(out.clone()))] {
            let (exit, answer) = run(&self.project, &args);
            assert_eq!(exit, 1, "{answer}");
            assert_eq!(answer.get("error").and_then(Json::as_str), Some(code), "{answer}");
        }
        assert!(!out.exists(), "a refused patch wrote its output folder");
    }
}

fn release_in(bundle: &Path) -> Json {
    Json::parse(&std::fs::read_to_string(bundle.join("release.json")).unwrap()).unwrap()
}

fn packs(release: &Json) -> &[Json] {
    release.get("packs").and_then(Json::as_array).unwrap()
}

fn first_pack_with(release: &Json, key: &str, value: Json) -> Json {
    let mut entry = packs(release)[0].clone();
    entry.set(key, value);
    Json::Arr(vec![entry])
}

#[test]
fn a_patched_release_lists_the_base_pack_and_keeps_its_modules_and_executable() {
    let game = Exported::new("patch_compose");
    game.edit_base_release(|r| {
        r.set("game", Json::obj([("name", Json::from("Shipped name")), ("kind", Json::from("shell")), ("executable", Json::from("specula-player.exe"))]));
        r.set("engine_version", Json::from("0.0.1-base"));
        r.set("steam_app_id", Json::from(480u32));
        r.set("steam_enabled", Json::from(true));
    });
    let base = release_in(&game.bundle);
    assert_eq!(base.get("modules").and_then(Json::as_array).unwrap().len(), 1);
    game.change_data(CHANGED_DATA);

    let out = game.tmp.0.join("patch");
    let patched = game.patch_into(&out);

    for kept in ["format", "game", "engine_version", "module_abi_version", "steam_app_id", "steam_enabled", "steam_dll", "modules"] {
        assert_eq!(patched.get(kept), base.get(kept), "{kept} is the base's");
    }
    let listed = packs(&patched);
    assert_eq!(listed.len(), 2);
    assert_eq!(listed[0], packs(&base)[0], "the base pack stays as it was sealed");
    assert_eq!(listed[1].get("file").and_then(Json::as_str), Some(PATCH_FILE));
    assert_eq!(listed[1].get("delta").and_then(Json::as_bool), Some(true));
    assert_eq!(listed[1].get("modified").and_then(Json::as_u64), Some(1));
    assert_eq!(listed[1].get("unchanged").and_then(Json::as_u64), Some(1));
    if let Some(sha256) = listed[1].get("sha256").and_then(Json::as_str) {
        assert!(matches!(verify_seal(&out.join(PATCH_FILE), sha256), Ok(SealStatus::Verified(_))));
    }
}

#[test]
fn the_answer_says_what_is_carried_from_the_base() {
    let game = Exported::new("patch_answer");
    game.change_data(CHANGED_DATA);
    for args in [game.patch_args(None), game.patch_args(Some(game.tmp.0.join("patch")))] {
        let (code, answer) = run(&game.project, &args);
        assert_eq!(code, 0, "{answer}");
        let modules = answer.get("carried_from_base").and_then(|c| c.get("modules")).and_then(Json::as_array).unwrap();
        assert_eq!(modules, [Json::from(format!("modules/rules.{}", dylib_ext()))]);
    }
}

#[test]
fn a_bundle_is_patched_in_place_and_the_next_patch_takes_the_last_ones_place() {
    let game = Exported::new("patch_in_place");
    let base = release_in(&game.bundle);
    game.change_data(CHANGED_DATA);
    let first = game.patch_into(&game.bundle);
    game.change_data(r#"{"ok":"patched again"}"#);
    let second = game.patch_into(&game.bundle);

    for release in [&first, &second] {
        assert_eq!(packs(release).len(), 2);
        assert_eq!(packs(release)[0], packs(&base)[0]);
        assert_eq!(release.get("modules"), base.get("modules"));
    }
    assert_ne!(packs(&first)[1].get("toc_crc32"), packs(&second)[1].get("toc_crc32"));

    let mut stack = PackStack::new();
    stack.push(PackOrigin::Base, PackReader::open(&game.bundle.join("base.spak")).unwrap());
    stack.push(PackOrigin::Patch(1), PackReader::open(&game.bundle.join(PATCH_FILE)).unwrap());
    assert_eq!(stack.read_text("assets/data.json").unwrap(), r#"{"ok":"patched again"}"#);
    assert_eq!(stack.read_text("game.json").unwrap(), GAME, "an unchanged file is read from the base");
}

#[test]
fn a_patch_needs_the_release_of_the_bundle_it_is_made_against() {
    let game = Exported::new("patch_no_release");
    std::fs::write(game.bundle.join("release.json"), r#"{"format": "something.else"}"#).unwrap();
    game.assert_refused("invalid_base_release");
    std::fs::remove_file(game.bundle.join("release.json")).unwrap();
    game.assert_refused("invalid_base_release");
}

#[test]
fn a_delta_or_a_damaged_file_is_not_a_base() {
    let game = Exported::new("patch_bad_base");
    game.change_data(CHANGED_DATA);
    game.patch_into(&game.bundle);
    let base = game.bundle.join("base.spak");
    std::fs::copy(game.bundle.join(PATCH_FILE), &base).unwrap();
    game.assert_refused("invalid_base_pack");
    std::fs::write(&base, b"not a pack").unwrap();
    game.assert_refused("invalid_base_pack");
}

#[test]
fn a_base_pack_other_than_the_one_its_release_lists_is_refused() {
    let game = Exported::new("patch_mismatch");
    let base = release_in(&game.bundle);
    for (key, wrong) in [
        ("file", Json::from("other.spak")),
        ("toc_crc32", Json::from(1u32)),
        ("sha256", Json::Bool(false)),
        ("seal_status", Json::Null),
    ] {
        game.edit_base_release(|r| {
            r.set("packs", first_pack_with(&base, key, wrong));
        });
        game.assert_refused("base_mismatch");
    }
    if packs(&base)[0].get("sha256").and_then(Json::as_str).is_some() {
        game.edit_base_release(|r| {
            r.set("packs", first_pack_with(&base, "sha256", Json::from("0".repeat(64))));
        });
        game.assert_refused("base_mismatch");
    }
}

#[test]
fn packs_a_patch_would_unmount_are_refused() {
    let game = Exported::new("patch_unknown_pack");
    let base = release_in(&game.bundle);
    game.edit_base_release(|r| {
        let extra = Json::obj([("file", Json::from("season_two.spak"))]);
        r.set("packs", Json::Arr(vec![packs(&base)[0].clone(), extra]));
    });
    game.assert_refused("invalid_base_release");
    game.edit_base_release(|r| {
        r.set("packs", first_pack_with(&base, "delta", Json::from(true)));
    });
    game.assert_refused("invalid_base_release");
    game.edit_base_release(|r| {
        r.set("packs", Json::Arr(Vec::new()));
    });
    game.assert_refused("invalid_base_release");
}

#[test]
fn a_game_of_other_modules_or_another_kind_needs_a_full_export() {
    let game = Exported::new("patch_modules");
    std::fs::write(game.project.join("game.json"), r#"{"format": "specula.game.v1", "title": "Probe", "modules": ["modules/rules", "modules/more"]}"#).unwrap();
    game.assert_refused("modules_changed");
    std::fs::remove_file(game.project.join("game.json")).unwrap();
    game.assert_refused("base_mismatch");
}
