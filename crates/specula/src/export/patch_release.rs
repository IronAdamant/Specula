//! What a patch export says about the bundle it is made against.
//!
//! The player mounts only the packs, and loads only the modules, that `release.json` lists. A patch
//! laid over its base bundle replaces that file, so the patch's `release.json` is the base's with the
//! delta added: the base pack, its modules and its executable stay listed as they were sealed.

use super::{refusal, ProjectKind, ProjectPlan, RELEASE_FORMAT};
use crate::safe_path::read_bounded;
use specula_core::Json;
use specula_ludus::GameFile;
use specula_pack::{verify_and_open, PackReader, SealStatus};
use std::path::Path;

/// The delta pack's file name in a bundle. Every patch is cumulative against the base, so a newer
/// one takes the older one's place.
pub(super) const PATCH_FILE: &str = "patch.spak";

const MAX_RELEASE_BYTES: usize = 1024 * 1024;

type Refused = (i32, Json);

/// The bundle a patch is made against: its base pack, and the release that lists it.
pub(super) struct PatchBase {
    pub(super) reader: PackReader,
    release: Json,
    base_entry: Json,
}

/// What the patched project says anew. Everything else in the release is the base's.
pub(super) struct PatchedFields {
    pub(super) patch_entry: Json,
    pub(super) mods: Json,
    pub(super) mod_api_version: u32,
    pub(super) license_summary: Json,
    pub(super) perf_budget_summary: Json,
}

impl PatchBase {
    /// Opens `base_path` and the `release.json` beside it, and refuses a bundle the patch could not
    /// be laid over.
    pub(super) fn open(plan: &ProjectPlan, base_path: &Path) -> Result<PatchBase, Refused> {
        let shown = base_path.display();
        let reader = PackReader::open(base_path).map_err(|e| refusal("invalid_base_pack", format!("{shown}: {e}")))?;
        if reader.is_delta() {
            return Err(refusal("invalid_base_pack", format!("{shown} is a delta pack: a patch is made against the full base.spak")));
        }
        let release = read_base_release(base_path)?;
        let base_entry = base_pack_entry(&release)?.clone();
        let reader = checked_reader(base_path, reader, &base_entry)?;
        check_same_game(plan, &reader, &release)?;
        Ok(PatchBase { reader, release, base_entry })
    }

    /// The release of the base bundle with the patch laid over it.
    pub(super) fn compose_release(&self, fields: PatchedFields) -> Json {
        let mut release = self.release.clone();
        release.set("mod_api_version", Json::from(fields.mod_api_version));
        release.set("mods", fields.mods);
        release.set("packs", Json::Arr(vec![self.base_entry.clone(), fields.patch_entry]));
        release.set("license_summary", fields.license_summary);
        release.set("perf_budget_summary", fields.perf_budget_summary);
        release
    }

    /// What the patched game keeps running from the base, for the command's answer: a patch carries
    /// assets, so a module's changed source is not in it.
    pub(super) fn carried(&self) -> Json {
        let game = self.release.get("game");
        let modules = self.release.get("modules").and_then(Json::as_array).unwrap_or_default();
        Json::obj([
            ("executable", game.and_then(|g| g.get("executable")).cloned().unwrap_or(Json::Null)),
            ("modules", Json::arr(modules.iter().filter_map(|m| m.get("file")).cloned())),
            ("engine_version", self.release.get("engine_version").cloned().unwrap_or(Json::Null)),
            ("steam_enabled", Json::from(self.steam_enabled())),
        ])
    }

    pub(super) fn steam_enabled(&self) -> bool {
        self.release.get("steam_enabled").and_then(Json::as_bool).unwrap_or(false)
    }
}

fn read_base_release(base_path: &Path) -> Result<Json, Refused> {
    let path = base_path.with_file_name("release.json");
    let refuse = |why: String| {
        refusal(
            "invalid_base_release",
            format!("{}: {why} (a patch is made against the base.spak inside its exported bundle, whose release.json lists the modules and the executable the patch keeps)", path.display()),
        )
    };
    let text = read_bounded(&path, MAX_RELEASE_BYTES, "the base bundle's release.json").map_err(|e| refuse(e.message))?;
    let release = Json::parse(&text).map_err(|e| refuse(e.to_string()))?;
    if release.get("format").and_then(Json::as_str) != Some(RELEASE_FORMAT) {
        return Err(refuse(format!("its format is not {RELEASE_FORMAT}")));
    }
    Ok(release)
}

/// The release's base pack. A pack this export does not know is refused: leaving it out of the
/// patched release would unmount it.
fn base_pack_entry(release: &Json) -> Result<&Json, Refused> {
    let packs = release.get("packs").and_then(Json::as_array).unwrap_or_default();
    let Some((base, rest)) = packs.split_first() else {
        return Err(refusal("invalid_base_release", "the base bundle's release.json lists no packs"));
    };
    if base.get("delta").and_then(Json::as_bool) == Some(true) {
        return Err(refusal(
            "invalid_base_release",
            "the base bundle's release.json lists a delta first, so it is not a whole game: export the base again without --patch-against",
        ));
    }
    if let Some(unknown) = rest.iter().find(|p| p.get("file").and_then(Json::as_str) != Some(PATCH_FILE)) {
        return Err(refusal(
            "invalid_base_release",
            format!("the base bundle's release.json lists a pack this export did not make ({}), and a patch would unmount it", unknown.get("file").unwrap_or(&Json::Null)),
        ));
    }
    Ok(base)
}

fn checked_reader(base_path: &Path, preflight: PackReader, entry: &Json) -> Result<PackReader, Refused> {
    let shown = base_path.display();
    let mismatch = |why: String| refusal("base_mismatch", format!("{shown} is not the base pack its release.json lists: {why}"));
    let listed_file = entry.get("file").and_then(Json::as_str).unwrap_or_default();
    let given_file = base_path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    if !listed_file.eq_ignore_ascii_case(given_file) {
        return Err(mismatch(format!("the release lists {listed_file:?}")));
    }
    // Diff exactly the bytes covered by the seal. The preflight file handle is not
    // a snapshot and may no longer designate the bytes that verification read.
    let reader = match (entry.get("seal_status").and_then(Json::as_str), entry.get("sha256")) {
        (Some("unsealed_platform"), Some(Json::Null)) => preflight,
        (Some("verified"), Some(Json::Str(sha256))) => {
            match verify_and_open(base_path, sha256).map_err(|e| mismatch(e.to_string()))? {
                (SealStatus::Verified(_), Some(verified)) if !verified.is_delta() => verified,
                (SealStatus::Mismatch { expected, actual }, _) => {
                    return Err(mismatch(format!("SHA-256 is {actual}, listed as {expected}")));
                }
                _ => return Err(mismatch("the full base pack could not be verified on this platform".into())),
            }
        }
        _ => return Err(mismatch("inconsistent seal_status and sha256".into())),
    };
    let listed_toc = entry.get("toc_crc32").and_then(Json::as_u64);
    let actual_toc = reader.header().toc_crc32;
    if listed_toc != Some(u64::from(actual_toc)) {
        return Err(mismatch(format!("toc_crc32 is {actual_toc}, listed as {listed_toc:?}")));
    }
    Ok(reader)
}

fn check_same_game(plan: &ProjectPlan, reader: &PackReader, release: &Json) -> Result<(), Refused> {
    let kind = release.get("game").and_then(|g| g.get("kind")).and_then(Json::as_str).unwrap_or_default();
    if kind != plan.kind.as_str() {
        return Err(refusal("base_mismatch", format!("the base bundle is a {kind:?} game and this project is a {:?} one", plan.kind.as_str())));
    }
    let (ProjectKind::Shell, Some(current)) = (plan.kind, &plan.game_file) else {
        return Ok(());
    };
    let text = reader.read_text(specula_ludus::game::FILE).map_err(|e| refusal("invalid_base_pack", e.to_string()))?;
    let base = GameFile::parse(&text).map_err(|e| refusal("invalid_base_pack", format!("its {}: {e}", specula_ludus::game::FILE)))?;
    if base.modules != current.modules {
        return Err(refusal(
            "modules_changed",
            format!(
                "the base bundle's game is made of modules {:?} and this project of {:?}: a patch carries assets only, so export the whole game again without --patch-against",
                base.modules, current.modules
            ),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests;
