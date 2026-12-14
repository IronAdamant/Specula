//! MCP save-game tools (`save_write`, `save_read`, `save_list`, `save_delete`).
//!
//! Runtime save/load workers live in [`crate::save_runtime`] so stripped shipping builds without
//! the `agent` feature keep full player-facing Save v4 support with zero MCP tool code.

use crate::journal::Writer;
use crate::save_runtime::{inspect, owner_of, validate_save_name, Dest, Owner, INSPECTING, MAX_INSPECTS, MAX_LABEL, MAX_LIST, MAX_SCANNED};
use crate::savegame::SaveError;
use crate::tools::{bool_arg, check_keys, int_arg, string_arg};
use crate::Engine;
use specula_core::Json;
use specula_protocol::{ToolDef, ToolOutput};

pub enum SaveCall {
    Write { name: String, label: Option<String>, overwrite: bool, force: bool },
    Read { name: String, force: bool, inspect: bool },
    List { cursor: usize, limit: usize },
    Delete { name: String, force: bool },
}

impl SaveCall {
    pub fn class(&self) -> crate::schedule::Class {
        match self {
            SaveCall::List { .. } => crate::schedule::Class::Read,
            _ => crate::schedule::Class::Disk,
        }
    }
}

fn name_of(args: &Json) -> Result<String, String> {
    let name = string_arg(args, "name")?.ok_or("'name' is required: the save's name, e.g. \"slot_1\"")?;
    validate_save_name(name)?;
    Ok(name.to_owned())
}

pub fn parse(name: &str, args: &Json) -> Option<Result<SaveCall, String>> {
    let parsed = match name {
        "save_write" => (|| {
            check_keys(args, name, &[&["name", "label", "overwrite", "force"]])?;
            let label = string_arg(args, "label")?.map(str::to_owned);
            if label.as_ref().is_some_and(|l| l.chars().count() > MAX_LABEL) {
                return Err(format!("'label' is at most {MAX_LABEL} characters"));
            }
            Ok(SaveCall::Write {
                name: name_of(args)?,
                label,
                overwrite: bool_arg(args, "overwrite")?.unwrap_or(false),
                force: bool_arg(args, "force")?.unwrap_or(false),
            })
        })(),
        "save_read" => (|| {
            check_keys(args, name, &[&["name", "force", "inspect"]])?;
            Ok(SaveCall::Read { name: name_of(args)?, force: bool_arg(args, "force")?.unwrap_or(false), inspect: bool_arg(args, "inspect")?.unwrap_or(false) })
        })(),
        "save_list" => (|| {
            check_keys(args, name, &[&["cursor", "limit"]])?;
            Ok(SaveCall::List {
                cursor: int_arg(args, "cursor", 0, MAX_SCANNED as u64)?.unwrap_or(0) as usize,
                limit: int_arg(args, "limit", 1, MAX_LIST)?.unwrap_or(20) as usize,
            })
        })(),
        "save_delete" => (|| {
            check_keys(args, name, &[&["name", "force"]])?;
            Ok(SaveCall::Delete { name: name_of(args)?, force: bool_arg(args, "force")?.unwrap_or(false) })
        })(),
        _ => return None,
    };
    Some(parsed)
}

pub fn definitions() -> Vec<ToolDef> {
    let t = |ty: &str, d: &str| Json::obj([("type", Json::from(ty)), ("description", Json::from(d))]);
    let schema = |props: Vec<(&str, Json)>, required: &[&str]| {
        Json::obj([
            ("type", Json::from("object")),
            ("properties", Json::obj(props)),
            ("required", Json::arr(required.iter().map(|r| Json::from(*r)))),
        ])
    };
    let def = |name: &str, description: &str, input_schema: Json| ToolDef { name: name.into(), description: description.into(), input_schema };
    let name = || ("name", t("string", "The save's name: 1..64 of A-Z a-z 0-9 _ - (a file <saves dir>/<name>.specsave)"));
    vec![
        def(
            "save_write",
            "Save the game: the simulation's whole state at this tick (the world, the hosted game's state, game modules' \
             state stores and RNG positions, physics' hidden state: warm starts, sleep timers, contact memory) in one \
             versioned, checksummed file. save_read of it continues bit-identically: the same world_hash and subsystem \
             hashes tick for tick as this run (check with desync_trace + desync_compare). Physics is synced with the \
             world first (as the next tick would). Returns the tick, hashes, section sizes and timings. An existing save \
             is only replaced with overwrite: true (another agent's only with force: true too). At most two saves are \
             written at once (busy: call again).",
            schema(
                vec![
                    name(),
                    ("label", t("string", "A note shown by save_list (\"before wave 4\"), up to 200 characters")),
                    ("overwrite", t("boolean", "Replace an existing save of that name")),
                    ("force", t("boolean", "Replace another agent's save (lead authority only)")),
                ],
                &["name"],
            ),
        ),
        def(
            "save_read",
            "Load a save game: replaces the world, the hosted game's state, module state and physics with the save's, and \
             sets the clock to the save's tick, so the run continues exactly as the one that saved. Refused while other \
             agents hold claims (it replaces everything they are working on), when the live world has unsaved changes \
             (pass force: true to discard them), or when the save is from another game or tick rate. Returns hashes now \
             vs saved (each must match) and notes (e.g. a module that was running isn't loaded here). inspect: true only \
             reads and checks the file (header, sections, checksums) without loading.",
            schema(vec![name(), ("force", t("boolean", "Discard unsaved world changes")), ("inspect", t("boolean", "Check and describe the save without loading it"))], &["name"]),
        ),
        def(
            "save_list",
            "The save games there are, newest first: name, label, game, tick, who saved it, size, and whether the file \
             reads. Paged.",
            schema(vec![("cursor", t("integer", "next_cursor from the previous page")), ("limit", t("integer", "Page size, 1..100 (default 20)"))], &[]),
        ),
        def(
            "save_delete",
            "Delete a save game. Only the agent that wrote it may (a lead may with force: true).",
            schema(vec![name(), ("force", t("boolean", "Delete another agent's save (lead authority only)"))], &["name"]),
        ),
    ]
}

fn out(j: Json) -> ToolOutput {
    ToolOutput::text(j.to_string())
}

fn fail(e: &SaveError) -> ToolOutput {
    ToolOutput::error(e.to_json().to_pretty())
}

fn force_on_save(path: &std::path::Path, key: &str, force: bool, authority: crate::authority::Authority, what: &str) -> Result<bool, SaveError> {
    if !force || !path.exists() {
        return Ok(force);
    }
    let own = matches!(owner_of(path, key), Owner::Mine);
    crate::authority::may_force(authority, own, what).map(|()| true).map_err(|e| {
        let mut s = SaveError::new(e.code, e.message);
        s.details = e.details;
        s
    })
}

impl Engine {
    pub(crate) fn handle_save(&mut self, call: SaveCall, w: Writer, by: &str, authority: crate::authority::Authority) -> ToolOutput {
        match call {
            SaveCall::List { cursor, limit } => out(self.list_saves(cursor, limit)),
            SaveCall::Delete { name, force } => match force_on_save(&self.save_path(&name), w.session.unwrap_or(by), force, authority, "save_delete")
                .and_then(|force| self.delete_save(&name, force, w.session.unwrap_or(by)))
            {
                Ok(j) => out(j),
                Err(e) => fail(&e),
            },
            SaveCall::Write { .. } | SaveCall::Read { .. } => fail(&SaveError::new("internal", "save_write and save_read are answered in the background")),
        }
    }

    pub(crate) fn handle_save_request(&mut self, request: crate::tools::Request) {
        let crate::tools::Command::SaveGame(call) = request.command else { return };
        let by = self.swarm.agent_name(&request.session);
        let key = self.swarm.key(&request.session);
        let authority = crate::authority::authority(&self.swarm, &request.session.id);
        let reply = request.reply;
        let started = match call {
            SaveCall::Write { name, label, overwrite, force } => match force_on_save(&self.save_path(&name), &key, force && overwrite, authority, "save_write") {
                Ok(force) => self.start_save(&name, label, overwrite, force, &by, &key, Dest::Tool(reply.clone())),
                Err(e) => Err(e),
            },
            SaveCall::Read { name, inspect: true, .. } => {
                use std::sync::atomic::Ordering;
                let path = self.save_path(&name);
                let tx = reply.clone();
                if let Err(m) = validate_save_name(&name) {
                    Err(SaveError::new("invalid_argument", m))
                } else if INSPECTING.fetch_add(1, Ordering::SeqCst) >= MAX_INSPECTS {
                    INSPECTING.fetch_sub(1, Ordering::SeqCst);
                    Err(SaveError::new("busy", format!("{MAX_INSPECTS} saves are being inspected; call again in a moment")).with("retry_after_ms", 200))
                } else {
                    std::thread::Builder::new()
                        .name("specula-save-inspect".into())
                        .spawn(move || {
                            let r = inspect(&path, &name);
                            INSPECTING.fetch_sub(1, Ordering::SeqCst);
                            let _ = tx.send(match r {
                                Ok(j) => out(j),
                                Err(e) => fail(&e),
                            });
                        })
                        .map(drop)
                        .map_err(|e| {
                            INSPECTING.fetch_sub(1, Ordering::SeqCst);
                            SaveError::new("io", format!("could not start a reader: {e}"))
                        })
                }
            }
            SaveCall::Read { name, force, .. } => self.start_load(&name, force, &by, Some(key), Dest::Tool(reply.clone())),
            other => {
                let _ = reply.send(self.handle_save(other, Writer::new(&by, Some(&key)), &by, authority));
                return;
            }
        };
        if let Err(e) = started {
            let _ = reply.send(fail(&e));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_arguments_are_checked() {
        assert!(validate_save_name("slot_1").is_ok());
        assert!(validate_save_name("before-wave-4").is_ok());
        for bad in ["", "a/b", "..", "con", "x".repeat(65).as_str(), "sp ace"] {
            assert!(validate_save_name(bad).is_err(), "{bad}");
        }
        let args = Json::parse(r#"{"name": "slot_1", "label": "before wave 4"}"#).unwrap();
        assert!(matches!(parse("save_write", &args), Some(Ok(SaveCall::Write { overwrite: false, force: false, .. }))));
        let bad = Json::parse(r#"{"name": "slot_1", "lable": "x"}"#).unwrap();
        assert!(parse("save_write", &bad).unwrap().is_err());
        assert!(parse("world_spawn", &args).is_none());
        for d in definitions() {
            assert!(d.name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') && d.name.len() <= 64);
        }
    }
}
