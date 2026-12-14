//! Opt-in mod CLI commands (`specula mod pack|check|list`) and MCP diagnostic JSON builders
//! (`mod_list`, `mod_conflicts`) for M6 Part 9.
//!
//! Built on top of [`crate::pack_source`] and [`specula_pack`] with zero direct filesystem calls
//! here (all confined disk reads happen in `pack_source` or `specula_pack`, keeping the engine
//! thread guard and disk guard completely clean).

pub use crate::pack_source::{
    CodeModEntry, MountedMod, MountedModsReport, QuarantinedMod,
};
use specula_core::Json;
use specula_logic::sandbox::{SandboxLimits, WasmSandboxHost};
use specula_pack::{ModKind, ModPolicy, PackReader, PackStack};
use std::path::Path;

/// CLI handler for `specula mod pack DIR --out FILE`: packages a validated `specula.mod.v1`
/// directory into a deterministic `.spak` archive (validating all mod assets in memory before
/// writing `out`, so a failed validation never leaves an invalid `.spak` behind).
pub fn cli_mod_pack(dir: &Path, out: &Path) -> (i32, Json) {
    if let Err(e) = specula_pack::mods::check_mod_output_path(dir, out) {
        return (
            1,
            Json::obj([
                ("ok", Json::from(false)),
                ("error", Json::from("mod_pack_failed")),
                ("message", Json::from(e.to_string())),
            ]),
        );
    }
    let (manifest, bytes, stats) = match specula_pack::mods::build_mod_pack_bytes(dir) {
        Ok(built) => built,
        Err(e) => {
            return (
                1,
                Json::obj([
                    ("ok", Json::from(false)),
                    ("error", Json::from("mod_pack_failed")),
                    ("message", Json::from(e.to_string())),
                ]),
            );
        }
    };
    let asset_check = PackReader::from_bytes(bytes.clone())
        .map_err(|e| e.to_string())
        .and_then(|r| crate::pack_source::validate_mod_reader(&r, &manifest));
    if let Err(reason) = asset_check {
        return (
            1,
            Json::obj([
                ("ok", Json::from(false)),
                ("error", Json::from("asset_validation_failed")),
                ("message", Json::from(reason)),
                ("out", Json::from(out.to_string_lossy().as_ref())),
                ("manifest", manifest.to_json()),
            ]),
        );
    }
    if let Err(e) = specula_pack::mods::write_mod_pack_bytes(dir, out, &bytes) {
        return (
            1,
            Json::obj([
                ("ok", Json::from(false)),
                ("error", Json::from("mod_pack_failed")),
                ("message", Json::from(e.to_string())),
            ]),
        );
    }
    (
        0,
        Json::obj([
            ("ok", Json::from(true)),
            ("out", Json::from(out.to_string_lossy().as_ref())),
            ("manifest", manifest.to_json()),
            ("entries", Json::from(stats.entry_count)),
            ("raw_bytes", Json::from(stats.raw_bytes)),
            ("packed_bytes", Json::from(stats.packed_bytes)),
            ("total_bytes", Json::from(stats.total_bytes)),
            ("toc_crc32", Json::from(stats.toc_crc32)),
        ]),
    )
}

/// CLI handler for `specula mod check FILE.spak`: validates the SPAK header/TOC, `mod.json`
/// manifest, data assets (JSON + Fabula story/reputation/RPG schemas), and WASM module ABI/imports
/// without activating or mounting the mod.
pub fn cli_mod_check(spak: &Path) -> (i32, Json) {
    let manifest = match specula_pack::inspect_mod_pack(spak) {
        Ok(m) => m,
        Err(e) => {
            return (
                1,
                Json::obj([
                    ("ok", Json::from(false)),
                    ("error", Json::from("invalid_pack")),
                    ("file", Json::from(spak.to_string_lossy().as_ref())),
                    ("message", Json::from(e.to_string())),
                ]),
            );
        }
    };
    let reader = match PackReader::open(spak) {
        Ok(r) => r,
        Err(e) => {
            return (
                1,
                Json::obj([
                    ("ok", Json::from(false)),
                    ("error", Json::from("invalid_pack")),
                    ("file", Json::from(spak.to_string_lossy().as_ref())),
                    ("message", Json::from(e.to_string())),
                ]),
            );
        }
    };

    let mut problems: Vec<Json> = Vec::new();
    let mut code_entry_too_large = false;
    if manifest.kind != ModKind::Data {
        if let Some(entry_path) = manifest.entry.as_deref() {
            if let Some(toc_entry) = reader
                .entries()
                .iter()
                .find(|e| e.path == entry_path && e.op == specula_pack::EntryOp::Put)
            {
                let cap = crate::pack_source::max_code_mod_entry_bytes(manifest.kind);
                if toc_entry.raw_len > cap {
                    code_entry_too_large = true;
                    problems.push(Json::obj([
                        ("code", Json::from("code_entry_too_large")),
                        (
                            "message",
                            Json::from(format!(
                                "code entry {entry_path:?} is {} bytes; maximum allowed for {} mod is {} bytes",
                                toc_entry.raw_len,
                                manifest.kind.as_str(),
                                cap
                            )),
                        ),
                    ]));
                }
            }
        }
    }

    if !code_entry_too_large {
        if let Err(err) = reader.verify_all() {
            problems.push(Json::obj([
                ("code", Json::from(err.code())),
                ("message", Json::from(err.to_string())),
            ]));
        }
    }
    if let Err(reason) = crate::pack_source::validate_mod_reader(&reader, &manifest) {
        problems.push(Json::obj([
            ("code", Json::from("asset_validation_failed")),
            ("message", Json::from(reason)),
        ]));
    }

    if manifest.kind != ModKind::Data && !code_entry_too_large {
        if let Some(entry_path) = manifest.entry.as_deref() {
            match reader.read_bytes(entry_path) {
                Ok(bytes) => {
                    if let Some(want_sha) = manifest.sha256.as_deref() {
                        match specula_sys::digest::sha256(&bytes) {
                            Ok(raw) => {
                                let got_sha = specula_sys::digest::hex(&raw);
                                if !got_sha.eq_ignore_ascii_case(want_sha) {
                                    problems.push(Json::obj([
                                        ("code", Json::from("tampered")),
                                        (
                                            "message",
                                            Json::from(format!(
                                                "code entry {entry_path:?} SHA-256 mismatch: expected {want_sha}, got {got_sha}"
                                            )),
                                        ),
                                    ]));
                                }
                            }
                            Err(e) if e.code == "unsupported" => {}
                            Err(e) => {
                                problems.push(Json::obj([
                                    ("code", Json::from("hash_failed")),
                                    (
                                        "message",
                                        Json::from(format!("cannot hash code entry {entry_path:?}: {}", e.message)),
                                    ),
                                ]));
                            }
                        }
                    }
                    if manifest.kind == ModKind::Wasm {
                        if let Err(err) = WasmSandboxHost::from_bytes(&bytes, SandboxLimits::default()) {
                            problems.push(Json::obj([
                                ("code", Json::from(err.code)),
                                ("message", Json::from(err.message)),
                            ]));
                        }
                    }
                }
                Err(e) => {
                    problems.push(Json::obj([
                        ("code", Json::from("read_failed")),
                        ("message", Json::from(e.to_string())),
                    ]));
                }
            }
        }
    }

    let ok = problems.is_empty();
    let code = if ok { 0 } else { 1 };
    let mut body = Json::obj([
        ("ok", Json::from(ok)),
        ("file", Json::from(spak.to_string_lossy().as_ref())),
        ("manifest", manifest.to_json()),
        ("entries", Json::from(reader.entries().len())),
        ("problems", Json::Arr(problems)),
    ]);
    if !ok {
        body.set("error", Json::from("mod_check_failed"));
    }
    (code, body)
}

/// CLI handler for `specula mod list DIR`: resolves and validates `DIR/mods/` against `policy`
/// and `no_mods`, returning the deterministic active, quarantined, and conflict summary.
pub fn cli_mod_list(dir: &Path, policy: &ModPolicy, no_mods: bool) -> (i32, Json) {
    let mut stack = PackStack::new();
    match crate::pack_source::mount_opt_in_mods_metadata(&mut stack, dir, policy, no_mods) {
        Ok(report) => (0, mod_list_json(&report)),
        Err(err) => (
            1,
            Json::obj([
                ("ok", Json::from(false)),
                ("error", Json::from("mod_list_failed")),
                ("message", Json::from(err)),
            ]),
        ),
    }
}

/// Serializes a [`MountedModsReport`] into the MCP/CLI `mod_list` JSON payload.
pub fn mod_list_json(report: &MountedModsReport) -> Json {
    let active: Vec<Json> = report
        .active
        .iter()
        .map(|m| {
            Json::obj([
                ("id", Json::from(m.manifest.id.as_str())),
                ("name", Json::from(m.manifest.name.as_str())),
                ("version", Json::from(m.manifest.version.as_str())),
                ("kind", Json::from(m.manifest.kind.as_str())),
                ("file", Json::from(m.file.as_str())),
                ("asset_count", Json::from(m.asset_count)),
                ("manifest", m.manifest.to_json()),
            ])
        })
        .collect();

    let quarantined: Vec<Json> = report
        .quarantined
        .iter()
        .map(QuarantinedMod::to_json)
        .collect();

    let code_mods: Vec<Json> = report
        .code_mods
        .iter()
        .map(|c| {
            Json::obj([
                ("id", Json::from(c.id.as_str())),
                ("kind", Json::from(c.kind.as_str())),
                ("file", Json::from(c.file.as_str())),
                ("entry", Json::from(c.entry_path.as_str())),
                ("bytes", Json::from(c.bytes_len)),
                ("crc32", Json::from(c.crc32)),
                ("sha256", c.sha256.as_deref().map_or(Json::Null, Json::from)),
            ])
        })
        .collect();

    Json::obj([
        ("ok", Json::from(true)),
        ("policy", report.policy.to_json()),
        ("safe_mode", Json::from(report.safe_mode)),
        ("active_count", Json::from(active.len())),
        ("quarantined_count", Json::from(quarantined.len())),
        ("conflict_count", Json::from(report.conflicts.len())),
        ("active", Json::Arr(active)),
        ("quarantined", Json::Arr(quarantined)),
        ("code_mods", Json::Arr(code_mods)),
    ])
}

/// Serializes both asset-level overlaps and manifest-level declared conflicts from
/// [`MountedModsReport`] into the MCP `mod_conflicts` JSON payload.
pub fn mod_conflicts_json(report: &MountedModsReport) -> Json {
    let conflicts: Vec<Json> = report
        .conflicts
        .iter()
        .map(|c| {
            Json::obj([
                ("path", Json::from(c.path.as_str())),
                ("mods", Json::arr(c.mods.iter().map(|m| Json::from(m.as_str())))),
                (
                    "winner",
                    c.winner
                        .as_ref()
                        .map_or(Json::Null, |w| Json::from(w.to_string())),
                ),
            ])
        })
        .collect();
    let declared_conflicts: Vec<Json> = report
        .quarantined
        .iter()
        .filter(|q| q.code == specula_pack::REJ_CONFLICT)
        .map(QuarantinedMod::to_json)
        .collect();
    Json::obj([
        ("ok", Json::from(true)),
        ("count", Json::from(conflicts.len())),
        ("declared_count", Json::from(declared_conflicts.len())),
        ("conflicts", Json::Arr(conflicts)),
        ("declared_conflicts", Json::Arr(declared_conflicts)),
    ])
}
