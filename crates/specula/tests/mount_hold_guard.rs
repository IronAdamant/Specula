//! What a mount holds (docs/design/WORKERS.md, "What a mount holds"; review 6 of the catalogue
//! lane, finding 1). While a mount reads the disk and lands, the store is not yet the project's:
//! every path that reads or writes it is held until the landing, refused as retryable, reads the
//! disk again, or is shown not to touch the live store. Two halves hold that:
//!
//! - every tool command is classified in `project_engine::store_use` with no catch-all arm, so a
//!   new `Command` does not compile until it is decided (checked here: no `_ =>` in it, and
//!   `waits_for_store` is that table's `Held`);
//! - every place in the engine's non-test code that reaches the store's own accessors (the
//!   patterns below) is listed here, file by file, with its count and its class. A new place, or
//!   a count that grew, fails until it is classified; a count that shrank asks for the lower one;
//! - the store's field is private to `World`, and its uses in `world.rs` are counted
//!   ([`STORE_FIELD_USES`]), so a new `World` method that reads `self.files` fails until it is
//!   decided (review 7 of the catalogue lane, finding 5).
//!
//! **What it does not see.** It counts the text of call sites, file by file; it does not follow
//! calls. A new function inside a file classified `Own` (or any listed file) that reaches the
//! store through an existing reader there (`project_list`, say), and is called from a command
//! `store_use` does not hold, raises no count. Such a path is caught only by reading:
//! `store_use`'s table, and the class written beside each file below, are where to check it.
//!
//! The lexer is the engine thread guard's (comments and literals blanked, test items skipped).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The store's accessors and its writers' entry points (matched with whitespace removed).
const PATTERNS: &[&str] = &[".files()", ".files_revision()", ".put_file(", ".put_file_raw(", "::put_file_raw(", "take_files(", "lend_files(", "adopt_files(", "return_files(", "files_snapshot(", ".undo(", ".undo_with_authority(", ".project_put(", ".project_put_all(", ".project_remove(", "project_call("];

/// How a place meets the store while a mount reads and lands.
#[allow(dead_code)]
enum Class {
    /// Reached only from a command `store_use` holds (or a project call held in `project_deferred`).
    Held(&'static str),
    /// Refused `mount_landing`, retryable, while a mount runs.
    Refused(&'static str),
    /// The world is replaced: a mount spanning it reads the disk again.
    ReadAgain(&'static str),
    /// The store's own machinery: the world, the write policy, the journal, the mount, the sync
    /// and the landing themselves.
    Own(&'static str),
    /// A world that is not the live one (a replay, a copy), or a store that is not the project's.
    NotLive(&'static str),
    /// Kept until the mount has landed.
    Kept(&'static str),
    /// A read whose result reaches no answer and no world (a budget, a figure).
    Figure(&'static str),
    /// Read only after the start's files are in the store (docs/design/WORKERS.md, "The start
    /// mount lands before tick 1").
    AfterStart(&'static str),
}
use Class::*;

struct Place {
    file: &'static str,
    counts: &'static [(&'static str, usize)],
    class: Class,
}

const PLACES: &[Place] = &[
    Place { file: "anim_tools.rs", counts: &[(".files()", 1)], class: Held("motion_rules reads style.toml from World::files; reached from anim_check and ragdoll_info(checks: true), both held by store_use") },
    Place { file: "asset_scan.rs", counts: &[(".files()", 1)], class: Own("assets_written: the texts a store write just made reach the model library; called after a held call's or the landing's write") },
    Place { file: "disk_tools.rs", counts: &[(".files()", 1), (".files_revision()", 1)], class: Figure("disk_pump: the store's size for the disk budget and what it must never prune; a smaller store during a mount only delays a prune") },
    Place { file: "effectus.rs", counts: &[(".files()", 3), (".files_revision()", 2)], class: AfterStart("Effects::current (vfx::Library::sync, write_policy::publish_effects) caches by files_revision and re-reads once a mount lands; effects_for (vfx::write_rules) runs only inside write_policy commits, which are held/refused while a mount lands") },
    Place { file: "elementa.rs", counts: &[(".files()", 4)], class: AfterStart("follow_file (2: 1243, 1247): inside a tick, and from the release's step 3, after the import; restore (1: 2010): from finish_load, which an agent's save_read reaches only after the release (it waits at the gate), and a hosted game's Load is finished by poll_saves when its read returns; info_json (1: 2056): elementa_info is a call, which waits at the gate and is held by store_use for later mounts; no module mount writes or displaces elements.json") },
    Place { file: "game.rs", counts: &[(".files()", 1)], class: NotLive("GameWorld::files (deprecated): the files are lent out while the game's calls run, so it is empty; a game reads its assets from disk") },
    Place { file: "journal.rs", counts: &[(".files()", 1), (".put_file_raw(", 1), (".undo_with_authority(", 1)], class: Held("undo of a file entry: reached from world_undo and review_decide, both held") },
    Place { file: "lex_live.rs", counts: &[(".undo(", 1)], class: NotLive("a live Lex run's own simulation undo, not the journal") },
    Place { file: "lib.rs", counts: &[(".files()", 1), (".files_revision()", 3), (".undo(", 1), ("project_call(", 1)], class: Held("the dispatch: the revision around a call decides its sync; world_undo is held; Command::Project goes to project_call only after store_hold; sync_audio_project mirrors presentation-only audio/story/music-set files into AudioService keyed by files_revision (re-syncing automatically once a mount lands, never reaching world state or tool answers)") },
    Place { file: "logic/tools.rs", counts: &[("project_call(", 3)], class: Held("logic_build's fixes send Command::Project from the caller's thread: held as any project call") },
    Place { file: "project_engine.rs", counts: &[(".files()", 38), (".files_revision()", 6), ("project_call(", 2), (".put_file(", 4)], class: Own("the project calls (held by store_hold or project_deferred), the engine thread's writes (refused mount_landing), batch base checks and pre-validated commits, the mount, its landing and the sync themselves") },
    Place { file: "review_engine.rs", counts: &[(".undo(", 1)], class: Held("review_decide's revert: Command::Review(Decide) is held") },
    Place { file: "sprite_bake/job.rs", counts: &[("project_call(", 1)], class: Held("its commit, through project_call on the engine thread: held in project_deferred") },
    Place { file: "swarm_engine.rs", counts: &[(".files()", 1)], class: Held("task_post's rail check: task_post with a rail is held") },
    Place { file: "taste.rs", counts: &[(".files()", 15), (".files_revision()", 1), (".project_put(", 4), (".project_put_all(", 6), (".project_remove(", 1)], class: Held("the taste tools (including taste_offload_ledger_pick's recipe read) and review_decide prep are held; their writes through project_put* / project_commit_batch are refused mount_landing besides") },
    Place { file: "timeline.rs", counts: &[(".files()", 2)], class: Kept("timeline_load: an agent's timeline tools are calls and are held by store_use; a hosted game's requests made while the start reads are kept and served by the release, before tick 1") },
    Place { file: "timeline_tools.rs", counts: &[(".files()", 2)], class: Held("the timeline tools are held") },
    Place { file: "world.rs", counts: &[("adopt_files(", 1), ("files_snapshot(", 1), ("lend_files(", 1), (".put_file_raw(", 2), ("return_files(", 1), ("take_files(", 1)], class: Own("the world's own store: its accessors, apply and rollback of journal entries") },
    Place { file: "write_policy.rs", counts: &[(".files_revision()", 5), (".undo_with_authority(", 1), ("adopt_files(", 4), ("files_snapshot(", 1), ("lend_files(", 1), ("::put_file_raw(", 1), ("return_files(", 1), ("take_files(", 1)], class: Own("the write policy: every write to the store goes through it; a replacement hands the store to the next world (read again); load_pack_files installs read-only .spak text files once at start-up before any mount or agent exists") },
];

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<_> = std::fs::read_dir(dir).expect("src is readable").map(|e| e.expect("entry").path()).collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|e| e == "rs") {
            out.push(p);
        }
    }
}

/// `text` as code only: comments, string and character literals' contents blanked (newlines
/// kept, so lines still line up). Handles `//` and nested `/* */` comments, strings over several
/// lines with escapes, raw strings (`r#"..."#`), byte strings and char literals (`'{'`, `'"'`),
/// telling them from lifetimes (`'a`).
fn code_only(text: &str) -> Vec<String> {
    let c: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < c.len() {
        let ch = c[i];
        let next = c.get(i + 1).copied();
        if ch == '/' && next == Some('/') {
            while i < c.len() && c[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if ch == '/' && next == Some('*') {
            let mut depth = 0;
            while i < c.len() {
                if c[i] == '/' && c.get(i + 1) == Some(&'*') {
                    depth += 1;
                    i += 2;
                } else if c[i] == '*' && c.get(i + 1) == Some(&'/') {
                    depth -= 1;
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    if c[i] == '\n' {
                        out.push('\n');
                    }
                    i += 1;
                }
            }
            continue;
        }
        // Raw strings: r"..", r#".."#, br#".."#.
        let raw_at = if ch == 'r' { Some(i + 1) } else if ch == 'b' && next == Some('r') { Some(i + 2) } else { None };
        let ident_before = i > 0 && (c[i - 1].is_alphanumeric() || c[i - 1] == '_');
        if let (Some(mut j), false) = (raw_at, ident_before) {
            let mut hashes = 0;
            while c.get(j) == Some(&'#') {
                hashes += 1;
                j += 1;
            }
            if c.get(j) == Some(&'"') {
                out.push('"');
                j += 1;
                loop {
                    if j >= c.len() {
                        break;
                    }
                    if c[j] == '"' && (0..hashes).all(|h| c.get(j + 1 + h) == Some(&'#')) {
                        j += 1 + hashes;
                        break;
                    }
                    if c[j] == '\n' {
                        out.push('\n');
                    }
                    j += 1;
                }
                out.push('"');
                i = j;
                continue;
            }
        }
        if ch == '"' {
            out.push('"');
            i += 1;
            while i < c.len() {
                if c[i] == '\\' {
                    i += 2;
                    continue;
                }
                if c[i] == '"' {
                    i += 1;
                    break;
                }
                if c[i] == '\n' {
                    out.push('\n');
                }
                i += 1;
            }
            out.push('"');
            continue;
        }
        if ch == '\'' {
            // A char literal: 'x', '\n', '\u{..}', '\''. Otherwise a lifetime: keep the quote.
            let close = if next == Some('\\') {
                (i + 2..(i + 12).min(c.len())).find(|&k| c[k] == '\'')
            } else if c.get(i + 2) == Some(&'\'') {
                Some(i + 2)
            } else {
                None
            };
            if let Some(k) = close {
                out.push_str("' '");
                i = k + 1;
                continue;
            }
        }
        out.push(ch);
        i += 1;
    }
    out.split('\n').map(str::to_owned).collect()
}

/// How many lines the item starting at `code[at]` spans: to its `;` or `,` when it has no
/// body (a declaration, a field, a statement), else to the `}` closing its first `{`.
fn item_len(code: &[String], at: usize) -> usize {
    let (mut depth, mut parens) = (0i64, 0i64);
    let mut opened = false;
    for (k, l) in code[at..].iter().enumerate() {
        for ch in l.chars() {
            match ch {
                '{' => {
                    depth += 1;
                    opened = true;
                }
                '}' => depth -= 1,
                '(' | '[' => parens += 1,
                ')' | ']' => parens -= 1,
                _ => {}
            }
        }
        let t = l.trim_end();
        if (opened && depth <= 0) || (!opened && parens <= 0 && (t.ends_with(';') || t.ends_with(','))) {
            return k + 1;
        }
    }
    code.len() - at
}

/// The non-test code of each file: `(relative path, [(line number, code)])`, each line without
/// comments or literals' contents. Test-only items (`#[cfg(test)]` on a module, a function, a
/// field, a statement: the whole item, by brace depth) and `tests.rs` files are left out.
fn engine_code(root: &Path) -> Vec<(String, Vec<(usize, String)>)> {
    let root = root.to_path_buf();
    let mut files = Vec::new();
    rust_files(&root, &mut files);
    let rel = |f: &Path| f.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/");
    let texts: Vec<(String, String)> = files.iter().map(|f| (rel(f), std::fs::read_to_string(f).unwrap())).collect();
    let tests = test_only_files(&texts);
    texts.iter().filter(|(r, _)| !tests.iter().any(|t| r == t || r.starts_with(&format!("{}/", t.trim_end_matches(".rs"))))).map(|(r, t)| (r.clone(), non_test_code(t))).collect()
}

/// The files only tests compile: those a `#[cfg(test)] mod name;` declares (review round 3:
/// files were skipped by name, so a `sneaky_tests.rs` compiled into the engine went unscanned,
/// and a test module in a file not named `tests.rs` was scanned).
fn test_only_files(texts: &[(String, String)]) -> Vec<String> {
    let mut out = Vec::new();
    for (rel, text) in texts {
        let code = code_only(&text.replace("\r\n", "\n"));
        // The folder a file's `mod x;` declarations live in.
        let (dir, file) = rel.rsplit_once('/').map_or(("", rel.as_str()), |(d, f)| (d, f));
        let own = if matches!(file, "lib.rs" | "main.rs" | "mod.rs") { dir.to_owned() } else { format!("{}{}", if dir.is_empty() { String::new() } else { format!("{dir}/") }, file.trim_end_matches(".rs")) };
        for (i, line) in code.iter().enumerate() {
            let t = line.trim();
            let decl = match t.strip_prefix("#[cfg(test)]") {
                Some(rest) if !rest.trim().is_empty() => rest.trim().to_owned(),
                Some(_) => code.get(i + 1).map(|n| n.trim().to_owned()).unwrap_or_default(),
                None => continue,
            };
            let decl = decl.strip_prefix("pub(crate) ").or_else(|| decl.strip_prefix("pub ")).unwrap_or(&decl).to_owned();
            if let Some(name) = decl.strip_prefix("mod ").and_then(|n| n.strip_suffix(';')) {
                let base = if own.is_empty() { name.trim().to_owned() } else { format!("{own}/{}", name.trim()) };
                out.push(format!("{base}.rs"));
                out.push(format!("{base}/mod.rs"));
            }
        }
    }
    out
}

/// One file's non-test code lines, numbered from 1 (see [`engine_code`]).
fn non_test_code(text: &str) -> Vec<(usize, String)> {
    let code = code_only(&text.replace("\r\n", "\n"));
    let mut kept = Vec::new();
    let mut i = 0;
    while i < code.len() {
        let t = code[i].trim_start();
        if let Some(rest) = t.strip_prefix("#[cfg(test)]") {
            if !rest.trim().is_empty() {
                // The item on the same line: skip from here (the attribute ends where it starts).
                i += item_len(&code, i);
                continue;
            }
            // A test-only item: skip it (and any further attributes on it) whole.
            let mut at = i + 1;
            while at < code.len() && code[at].trim_start().starts_with("#[") {
                at += 1;
            }
            i = if at < code.len() { at + item_len(&code, at) } else { at };
            continue;
        }
        if !code[i].trim().is_empty() {
            kept.push((i + 1, code[i].clone()));
        }
        i += 1;
    }
    kept
}


/// One file's code with all whitespace removed, joined across lines, and where each line starts
/// in it (so a match spanning lines, `std::fs::\n write(`, is still seen and reported).
fn squeezed(lines: &[(usize, String)]) -> (String, Vec<(usize, usize)>) {
    let mut text = String::new();
    let mut starts = Vec::with_capacity(lines.len());
    for (n, l) in lines {
        starts.push((text.len(), *n));
        text.extend(l.chars().filter(|c| !c.is_whitespace()));
    }
    (text, starts)
}


fn counts() -> BTreeMap<(String, &'static str), usize> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut out = BTreeMap::new();
    for (file, lines) in engine_code(&root) {
        let (text, _) = squeezed(&lines);
        for p in PATTERNS {
            let n = text.matches(p).count();
            if n > 0 {
                out.insert((file.clone(), *p), n);
            }
        }
    }
    out
}

#[test]
fn every_path_to_the_store_is_classified() {
    let found = counts();
    let mut wrong = Vec::new();
    for ((file, p), n) in &found {
        let listed = PLACES.iter().find(|pl| pl.file == file).and_then(|pl| pl.counts.iter().find(|(q, _)| q == p)).map(|(_, c)| *c);
        match listed {
            None => wrong.push(format!("{file}: {n} x `{p}` is not classified: decide how it meets a mount (held, refused, read again, ...) and list it")),
            Some(c) if c < *n => wrong.push(format!("{file}: `{p}` {n} times, listed {c}: classify the new place")),
            Some(c) if c > *n => wrong.push(format!("{file}: `{p}` {n} times, listed {c}: lower the count")),
            Some(_) => {}
        }
    }
    for pl in PLACES {
        for (p, c) in pl.counts {
            if !found.contains_key(&(pl.file.to_owned(), *p)) {
                wrong.push(format!("{}: `{p}` listed {c} times, found none: remove it", pl.file));
            }
        }
        let why = match pl.class {
            Held(w) | Refused(w) | ReadAgain(w) | Own(w) | NotLive(w) | Kept(w) | Figure(w) | AfterStart(w) => w,
        };
        assert!(!why.trim().is_empty(), "{}: say why", pl.file);
    }
    assert!(wrong.is_empty(), "paths to the project's store not classified for a mount:\n{}", wrong.join("\n"));
}

/// `store_use` names every command (no catch-all), and `waits_for_store` is its `Held`.
#[test]
fn every_command_is_classified_without_a_catch_all() {
    let text = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/project_engine.rs")).unwrap().replace("\r\n", "\n");
    let code = code_only(&text).join("\n");
    let at = code.find("pub(crate) fn store_use(").expect("store_use is in project_engine.rs");
    let body = &code[at..at + code[at..].find("\n}\n").expect("its end")];
    let squeezed: String = body.chars().filter(|c| !c.is_whitespace()).collect();
    assert!(!squeezed.contains("_=>"), "store_use has a catch-all arm: name every command");
    assert!(squeezed.contains("C::Spawn(_)") && squeezed.contains("C::Security(_)"), "store_use names the commands one by one");
    let waits = &code[code.find("pub(crate) fn waits_for_store(").expect("waits_for_store")..];
    let waits: String = waits[..waits.find("\n}\n").unwrap()].chars().filter(|c| !c.is_whitespace()).collect();
    assert!(waits.ends_with("store_use(command)==StoreUse::Held"), "waits_for_store is store_use's Held: {waits}");
}

/// The uses of the store's field (`self.files`) in `world.rs`'s non-test code, all in its
/// accessors: `files` 1, `put_file_raw` 2, `file_version_floor` 1, `take_files` and
/// `adopt_files` 2, `lend_files` and `return_files` 2, `files_snapshot` 1.
const STORE_FIELD_USES: usize = 9;

/// **No new `World` method reads the store unseen** (review 7, finding 5): a method that reads
/// `self.files` is a new path to the store that the call-site counts above cannot see.
#[test]
fn the_store_field_is_read_only_by_its_accessors() {
    let text = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/world.rs")).unwrap();
    let (code, _) = squeezed(&non_test_code(&text));
    let uses = code.match_indices("self.files").filter(|(at, m)| !code[at + m.len()..].starts_with(|c: char| c.is_alphanumeric() || c == '_')).count();
    assert_eq!(uses, STORE_FIELD_USES, "world.rs uses `self.files` {uses} times, listed {STORE_FIELD_USES}: a new use is a new path to the store; decide how it meets a mount (held, refused, read again) and list it here and in PLACES, or lower the count");
}

#[test]
fn the_scanner_sees_a_store_write_and_skips_tests() {
    let text = "fn a() {\n    // e.world.files()\n    let s = \"put_file(\";\n    wd . put_file (p, f, false);\n}\n#[cfg(test)]\nmod tests {\n    fn t() { w.files().len(); }\n}\n";
    let (s, _) = squeezed(&non_test_code(text));
    assert_eq!(s.matches("put_file(").count(), 1);
    assert_eq!(s.matches(".files()").count(), 0);
}
