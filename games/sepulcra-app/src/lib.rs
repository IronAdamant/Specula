//! *Sepulcra* in the Specula engine: the deterministic simulation (`sepulcra`) hosted in-process,
//! drawn into the shared world, played with mouse and keyboard, and fully playable by agents over
//! MCP (`play_*` tools).
//!
//! ```text
//! cargo run -p sepulcra-app --release -- --port 7486 -- --seed 7     # window + MCP
//! cargo run -p sepulcra-app --release -- --headless --port 7486
//! ```
//!
//! The game's own arguments go after `--`: `--seed N` (the simulation's seed, else
//! `SEPULCRA_SEED`, else 1) and `--mute` (no audio device). Assets (recipes, anim sets, sounds,
//! screens) come from `--assets DIR`, else `assets/` next to the executable, else the source
//! tree's `games/sepulcra/assets`.
//!
//! **Opt-in data mods (M6 Part 9):** disabled by default (`mods.enabled: false` in `release.json`),
//! keeping default Sepulcra replays, `world_hash`, saves, and live checks 100% bit-for-bit
//! unchanged. When a release bundle explicitly opts in (`release.json` sets `"mods": {"enabled":
//! true}`), validated data-only `.spak` mods in `mods/` are layered on top of `base.spak` unless
//! suppressed with `--no-mods`.
//!
//! Modules: [`game`] (the [`specula::game::Game`] host), [`scene`] (state → world), [`slab`]
//! (the level geometry and picking), [`looks`] (which recipe and clip draws each thing),
//! [`controls`] (all input), [`hud`] (the `specula-ui` HUD on the GPU overlay), [`audio`] (sound),
//! [`tools`] (agents).

#![forbid(unsafe_code)]
#![cfg_attr(not(feature = "agent"), allow(dead_code))]

pub mod audio;
pub mod controls;
pub mod cutscene;
mod ents;
pub mod epitaphs;
pub mod game;
pub mod hud;
pub mod l10n;
pub mod lexmode;
pub mod looks;
pub mod props;
pub mod scene;
pub mod settings;
pub mod slab;
pub mod grass;
#[cfg(feature = "agent")]
pub mod tools;

pub use game::SepulcraGame;

use sepulcra::Content;
use specula::pack_source::{self, ModPolicy, MountedModsReport};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

/// Mounted opt-in data-mod asset source, verified pack digests, and diagnostic report.
pub type SepulcraModMount = (
    Arc<dyn specula_pack::AssetSource>,
    BTreeMap<String, String>,
    MountedModsReport,
);

/// Strips `--no-mods` before `--` / `--game-args`, preserving all other flags in order.
#[cfg_attr(feature = "agent", allow(dead_code))]
fn split_no_mods_arg(argv: impl Iterator<Item = String>) -> (bool, Vec<String>) {
    let mut no_mods = false;
    let mut rest = Vec::new();
    let mut after_sep = false;
    for arg in argv {
        if after_sep {
            rest.push(arg);
            continue;
        }
        if arg == "--" || arg == "--game-args" {
            after_sep = true;
            rest.push(arg);
            continue;
        }
        if arg == "--no-mods" {
            no_mods = true;
        } else {
            rest.push(arg);
        }
    }
    (no_mods, rest)
}

/// Mounts Sepulcra's sealed packs plus opt-in **data-only** `.spak` mods from `bundle_dir/mods/`
/// strictly when `bundle_dir/release.json` sets `"mods": {"enabled": true}` and `!no_mods`.
///
/// Returns `Ok(None)` whenever mods are disabled (the default for standard Sepulcra runs) or
/// `--no-mods` is passed, leaving default Sepulcra behavior 100% unchanged.
pub fn mount_sepulcra_opt_in_mods(
    bundle_dir: &Path,
    no_mods: bool,
) -> Result<Option<SepulcraModMount>, String> {
    if no_mods {
        return Ok(None);
    }
    let policy = pack_source::read_release_mods_policy(bundle_dir)?;
    if !policy.enabled {
        return Ok(None);
    }

    let (mut stack, digests) = match pack_source::read_release_seals(bundle_dir)? {
        Some(seals) => {
            if seals.is_empty() {
                return Err(format!(
                    "{}: release.json lists no .spak packs",
                    bundle_dir.join("release.json").display()
                ));
            }
            let mut paths = Vec::with_capacity(seals.len());
            for (file, _) in &seals {
                paths.push(pack_source::check_confined_regular_file(
                    bundle_dir,
                    file,
                    "release.packs",
                )?);
            }
            pack_source::open_pack_stack_verified_in(Some(bundle_dir), &paths, &seals)?
        }
        None => {
            let discovered = pack_source::discover_pack_paths(bundle_dir);
            if discovered.is_empty() {
                return Ok(None);
            }
            pack_source::open_pack_stack_verified_in(Some(bundle_dir), &discovered, &[])?
        }
    };

    // Sepulcra is a hosted Rust game: only data-layer mods are permitted here.
    let data_only_policy = ModPolicy {
        enabled: true,
        allow_code_mods: false,
        allow_native_code_mods: false,
        mod_api_version: policy.mod_api_version,
    };
    let report = pack_source::mount_opt_in_mods(&mut stack, bundle_dir, &data_only_policy, false)?;
    Ok(Some((
        Arc::new(stack) as Arc<dyn specula_pack::AssetSource>,
        digests,
        report,
    )))
}

/// Runs the game in the engine with the engine's command-line flags. The seed is `--seed` (after
/// `--`), else `SEPULCRA_SEED`, else 1.
pub fn run() -> Result<(), String> {
    let seed = match std::env::var("SEPULCRA_SEED") {
        Ok(s) => s.trim().parse::<u64>().map_err(|_| format!("SEPULCRA_SEED must be a u64, got {s:?}"))?,
        Err(_) => 1,
    };
    let game = Box::new(SepulcraGame::new(Arc::new(Content::builtin()), seed));

    #[cfg(feature = "agent")]
    {
        specula::run_game(game)
    }

    #[cfg(not(feature = "agent"))]
    {
        let (no_mods, rest) = split_no_mods_arg(std::env::args().skip(1));
        let mut opts = specula::parse_standalone_args(rest.into_iter())?;
        if opts.asset_source.is_none() && opts.packs.is_empty() {
            if let Some(dir) = std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(Path::to_path_buf))
            {
                if let Some((source, digests, report)) = mount_sepulcra_opt_in_mods(&dir, no_mods)? {
                    for m in &report.active {
                        specula_core::trace_event!(
                            &specula::trace_sink::ENGINE,
                            Info,
                            "sepulcra.mod_mounted",
                            id = m.manifest.id.as_str(),
                            file = m.file.as_str()
                        );
                    }
                    for q in &report.quarantined {
                        specula_core::trace_event!(
                            &specula::trace_sink::ENGINE,
                            Warn,
                            "sepulcra.mod_quarantined",
                            id = q.id.as_str(),
                            code = q.code,
                            error = q.message.as_str()
                        );
                    }
                    opts.asset_source = Some(source);
                    opts.pack_digests.extend(digests);
                }
            }
        }
        specula::run_standalone(game, opts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use specula_pack::PackBuilder;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    static SEQ: AtomicU64 = AtomicU64::new(0);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> TempDir {
            let n = SEQ.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!("sep_mods_{tag}_{}_{n}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("mkdir temp");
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

    fn write_spak(path: &Path, entries: &[(&str, &[u8])]) {
        let mut pb = PackBuilder::new();
        for (rel, bytes) in entries {
            pb.add_bytes(*rel, bytes.to_vec()).expect("add entry");
        }
        pb.write_file(path).expect("write spak");
    }

    #[test]
    fn split_no_mods_arg_preserves_game_args_after_separator() {
        let (no_mods, rest) = split_no_mods_arg(
            ["--headless", "--no-mods", "--ticks", "10", "--", "--no-mods", "--seed", "7"]
                .into_iter()
                .map(String::from),
        );
        assert!(no_mods);
        assert_eq!(rest, ["--headless", "--ticks", "10", "--", "--no-mods", "--seed", "7"]);
    }

    #[test]
    fn sepulcra_opt_in_data_mods_stay_off_by_default_and_override_when_enabled() {
        let tmp = TempDir::new("optin");
        write_spak(
            &tmp.path().join("base.spak"),
            &[("assets/strings/en.json", br#"{"title":"Sepulcra"}"#)],
        );
        let mods_dir = tmp.path().join("mods");
        std::fs::create_dir_all(&mods_dir).unwrap();
        let data_manifest = r#"{
            "format": "specula.mod.v1",
            "id": "winter_strings",
            "name": "Winter Strings",
            "version": "1.0.0",
            "mod_api_version": 1,
            "kind": "data"
        }"#;
        write_spak(
            &mods_dir.join("winter.spak"),
            &[
                ("mod.json", data_manifest.as_bytes()),
                ("assets/strings/en.json", br#"{"title":"Sepulcra: Winter"}"#),
            ],
        );
        let code_manifest = r#"{
            "format": "specula.mod.v1",
            "id": "unwanted_code",
            "name": "Code Mod",
            "version": "1.0.0",
            "mod_api_version": 1,
            "kind": "wasm",
            "entry": "code/m.wasm"
        }"#;
        write_spak(
            &mods_dir.join("code.spak"),
            &[
                ("mod.json", code_manifest.as_bytes()),
                ("code/m.wasm", b"\x00asm\x01\x00\x00\x00"),
            ],
        );

        // 1. Default release.json without mods enabled -> returns None (zero mods mounted).
        std::fs::write(
            tmp.path().join("release.json"),
            r#"{"format":"specula.release.v1","packs":[{"file":"base.spak","sha256":null}]}"#,
        )
        .unwrap();
        assert!(mount_sepulcra_opt_in_mods(tmp.path(), false).unwrap().is_none());

        // 2. Opt-in release.json with mods.enabled = true, but --no-mods -> returns None.
        std::fs::write(
            tmp.path().join("release.json"),
            r#"{"format":"specula.release.v1","mods":{"enabled":true,"allow_code_mods":true,"allow_native_code_mods":false,"mod_api_version":1},"packs":[{"file":"base.spak","sha256":null}]}"#,
        )
        .unwrap();
        assert!(mount_sepulcra_opt_in_mods(tmp.path(), true).unwrap().is_none());

        // 3. Opt-in enabled without --no-mods -> mounts data mod, quarantines code mod.
        let (source, _digests, report) = mount_sepulcra_opt_in_mods(tmp.path(), false)
            .unwrap()
            .expect("opt-in mount");
        assert_eq!(report.active.len(), 1);
        assert_eq!(report.active[0].manifest.id, "winter_strings");
        assert_eq!(report.quarantined.len(), 1);
        assert_eq!(report.quarantined[0].id, "unwanted_code");
        assert_eq!(
            report.quarantined[0].code,
            specula_pack::REJ_CODE_MODS_DISABLED
        );
        assert_eq!(
            source.read_text("assets/strings/en.json").unwrap(),
            r#"{"title":"Sepulcra: Winter"}"#
        );
    }
}
