//! Which Cargo workspace `specula export` builds the stripped player in.
//!
//! A project made by `specula new` is a workspace of its own that holds its modules and the SDK,
//! and never the player, so the workspace nearest to a project is not where the player is built.

use super::cargo_package_name;
use crate::safe_path::read_bounded;
use std::path::{Path, PathBuf};

/// The stripped runtime's Cargo package.
pub(super) const PLAYER_PACKAGE: &str = "specula-player";

const MAX_MANIFEST_BYTES: usize = 256 * 1024;

/// The checkout this engine was built from, when it is still on this machine.
pub(super) fn engine_checkout() -> Option<&'static Path> {
    Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2)
}

/// The workspace to build the player in: the nearest folder above the project that holds it
/// (a project kept inside an engine checkout), else `engine_checkout`.
pub(super) fn player_workspace(project_dir: &Path, engine_checkout: Option<&Path>) -> Option<PathBuf> {
    project_dir.ancestors().chain(engine_checkout).find(|dir| holds_player(dir)).map(Path::to_path_buf)
}

fn holds_player(workspace: &Path) -> bool {
    let manifest = workspace.join("crates").join(PLAYER_PACKAGE).join("Cargo.toml");
    read_bounded(&manifest, MAX_MANIFEST_BYTES, "the player's Cargo.toml").is_ok_and(|text| cargo_package_name(&text).as_deref() == Some(PLAYER_PACKAGE))
}

#[cfg(test)]
mod tests {
    use super::super::tests::TempDir;
    use super::*;

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn checkout_with_player(root: &Path) {
        write(&root.join("Cargo.toml"), "[workspace]\nmembers = [\"crates/*\"]\n");
        write(&root.join("crates/specula-player/Cargo.toml"), "[package]\nname = \"specula-player\"\n");
    }

    fn scaffolded_project(root: &Path) {
        write(&root.join("Cargo.toml"), "[workspace]\nmembers = [\"crates/specula-sdk\", \"modules/*\"]\n");
        write(&root.join("crates/specula-sdk/Cargo.toml"), "[package]\nname = \"specula-sdk\"\n");
    }

    #[test]
    fn a_project_with_its_own_workspace_builds_the_player_in_the_engines_checkout() {
        let tmp = TempDir::new("player_ws_own");
        let (engine, project) = (tmp.0.join("engine"), tmp.0.join("project"));
        checkout_with_player(&engine);
        scaffolded_project(&project);
        assert_eq!(player_workspace(&project, Some(&engine)), Some(engine));
    }

    #[test]
    fn a_project_inside_a_checkout_uses_that_checkout_past_its_own_workspace() {
        let tmp = TempDir::new("player_ws_inside");
        let (engine, checkout) = (tmp.0.join("engine"), tmp.0.join("checkout"));
        checkout_with_player(&engine);
        checkout_with_player(&checkout);
        let project = checkout.join("games/probe");
        scaffolded_project(&project);
        assert_eq!(player_workspace(&project, Some(&engine)), Some(checkout));
    }

    #[test]
    fn no_workspace_is_named_when_none_holds_the_player() {
        let tmp = TempDir::new("player_ws_none");
        let (engine, project) = (tmp.0.join("engine"), tmp.0.join("project"));
        scaffolded_project(&project);
        write(&engine.join("crates/specula-player/Cargo.toml"), "[package]\nname = \"something-else\"\n");
        assert_eq!(player_workspace(&project, Some(&engine)), None);
        assert_eq!(player_workspace(&project, None), None);
    }

    #[test]
    fn this_engines_checkout_holds_the_player() {
        let root = engine_checkout().expect("the crate is two folders below its workspace");
        assert!(holds_player(root), "{} does not hold {PLAYER_PACKAGE}", root.display());
    }
}
