//! `project_check`: project files through the MCP protocol (`docs/design/PROJECT_DATA.md`,
//! ported from `scripts/project_check.py`).
//!
//! Runs release `sepulcra` headless on a scratch copy of `games/sepulcra/assets`, verifying:
//! 1. Concurrent edits to `assets/recipes/tombstone.json` produce `stale_version` with conflict
//!    help; rebasing keeps both edits and formatting; journal attributes both; invalid edits fail.
//! 2. Claims on `assets/ui/hud.json` block writes and no-op writes from other agents; owner writes
//!    hot-reload and `world_undo` restores disk and store.
//! 3. Human disk edits to `assets/sounds/ui_click.json` import as `"disk"` and cause conflicts.
//! 4. CRLF preservation, module mount guards (`not_a_module`, `third_party_crate`), non-UTF-8
//!    held edits + backup + release, ABA-safe versions, Unicode case clashes, Windows directory
//!    junction refusal, style deletion refusal, 980 KB writes keeping history, and timings.
//! 5. `fix_checks`: in a scratch Cargo workspace on `cx.port + 1` with `CARGO_TARGET_DIR` set to
//!    `work/wstarget`, verifies `logic_build {fix: true}` journals as the caller, respects claims
//!    and concurrent edits, refuses overlapping mounts, catches compile-time path evasions and
//!    `allow_errors` Cargo manifest attacks, and refuses `fix: true` while a module file is held
//!    or pending (opened without `FILE_SHARE_DELETE` on Windows).

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use specula_core::Json;

use super::mcp::{exe_path, remove_tree, server_up, url_for, Mcp, ProcEngine, Tally};
use super::{at, text, Cx};
use crate::run::{root, stop_tree};

const RECIPE: &str = "assets/recipes/tombstone.json";
const HUD: &str = "assets/ui/hud.json";
const SOUND: &str = "assets/sounds/ui_click.json";
const WAVE_KEY: &str = "@hud.wave_waves";

fn err_of(mcp: &mut Mcp, tool: &str, args: Json) -> Result<Option<Json>, String> {
    let (is_err, body) = mcp.call_json(tool, args)?;
    Ok(if is_err { Some(body) } else { None })
}

fn wait_for<T>(timeout: Duration, mut probe: impl FnMut() -> Result<Option<T>, String>) -> Result<Option<T>, String> {
    let end = Instant::now() + timeout;
    while Instant::now() < end {
        if let Some(got) = probe()? {
            return Ok(Some(got));
        }
        thread::sleep(Duration::from_millis(100));
    }
    Ok(None)
}

fn replace_bytes_once(src: &[u8], needle: &[u8], replacement: &[u8]) -> Vec<u8> {
    let Some(pos) = src.windows(needle.len()).position(|w| w == needle) else {
        return src.to_vec();
    };
    let mut out = Vec::with_capacity(src.len() - needle.len() + replacement.len());
    out.extend_from_slice(&src[..pos]);
    out.extend_from_slice(replacement);
    out.extend_from_slice(&src[pos + needle.len()..]);
    out
}

fn has_bare_lf(bytes: &[u8]) -> bool {
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\r' && bytes.get(i + 1) == Some(&b'\n') {
            i += 2;
            continue;
        }
        if bytes[i] == b'\n' {
            return true;
        }
        i += 1;
    }
    false
}

fn copy_tree_skip_target(from: &Path, to: &Path) -> Result<(), String> {
    if from.is_dir() {
        std::fs::create_dir_all(to).map_err(|e| format!("{}: {e}", to.display()))?;
        for entry in std::fs::read_dir(from).map_err(|e| format!("{}: {e}", from.display()))? {
            let entry = entry.map_err(|e| e.to_string())?;
            if entry.file_name() == "target" {
                continue;
            }
            copy_tree_skip_target(&entry.path(), &to.join(entry.file_name()))?;
        }
        Ok(())
    } else {
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        std::fs::copy(from, to)
            .map(|_| ())
            .map_err(|e| format!("{} -> {}: {e}", from.display(), to.display()))
    }
}

/// Rewrites the root `Cargo.toml` for the scratch module workspace.
pub fn rewrite_ws_manifest(manifest: &str) -> String {
    let mut out = if let Some(start) = manifest.find("members = [") {
        if let Some(rel_end) = manifest[start..].find(']') {
            let mut s = String::with_capacity(manifest.len());
            s.push_str(&manifest[..start]);
            s.push_str("members = [\"crates/specula-core\", \"crates/specula-sdk\", \"mods/*\"]");
            s.push_str(&manifest[start + rel_end + 1..]);
            s
        } else {
            manifest.to_owned()
        }
    } else {
        manifest.to_owned()
    };
    let marker = "[workspace.dependencies]\n";
    let marker_crlf = "[workspace.dependencies]\r\n";
    let (hdr_pos, hdr_len) = if let Some(i) = out.find(marker) {
        (Some(i), marker.len())
    } else if let Some(i) = out.find(marker_crlf) {
        (Some(i), marker_crlf.len())
    } else {
        (None, 0)
    };
    if let Some(i) = hdr_pos {
        let body_start = i + hdr_len;
        let rest = &out[body_start..];
        let body_end = rest
            .find("\n\n")
            .or_else(|| rest.find("\r\n\r\n"))
            .map(|o| body_start + o)
            .unwrap_or(out.len());
        let kept: Vec<&str> = out[body_start..body_end]
            .lines()
            .filter(|l| {
                l.starts_with("specula-core ")
                    || l.starts_with("specula-sdk ")
                    || !l.starts_with("specula")
            })
            .collect();
        let joined = kept.join("\n");
        let mut s = String::with_capacity(out.len());
        s.push_str(&out[..body_start]);
        s.push_str(&joined);
        s.push_str(&out[body_end..]);
        out = s;
    }
    out
}

fn module_workspace(ws: &Path) -> Result<(), String> {
    let repo = root();
    for c in ["specula-core", "specula-sdk"] {
        copy_tree_skip_target(&repo.join("crates").join(c), &ws.join("crates").join(c))?;
    }
    copy_tree_skip_target(&repo.join("games").join("ambulo"), &ws.join("mods").join("ambulo"))?;
    copy_tree_skip_target(&repo.join(".cargo"), &ws.join(".cargo"))?;
    let manifest = std::fs::read_to_string(repo.join("Cargo.toml"))
        .map_err(|e| format!("Cargo.toml: {e}"))?;
    let rewritten = rewrite_ws_manifest(&manifest);
    std::fs::write(ws.join("Cargo.toml"), rewritten)
        .map_err(|e| format!("ws/Cargo.toml: {e}"))?;
    std::fs::create_dir_all(ws.join("emptyassets"))
        .map_err(|e| format!("ws/emptyassets: {e}"))?;
    Ok(())
}

/// Opens a file without `FILE_SHARE_DELETE` on Windows (matching Python `open(path, "rb")`) so
/// the engine's rename-over fails while the handle is held.
#[cfg(windows)]
fn open_hold_no_delete(path: &Path) -> Result<std::fs::File, String> {
    use std::os::windows::fs::OpenOptionsExt;
    std::fs::OpenOptions::new()
        .read(true)
        .share_mode(1 | 2)
        .open(path)
        .map_err(|e| format!("hold {}: {e}", path.display()))
}

#[cfg(not(windows))]
fn open_hold_no_delete(path: &Path) -> Result<std::fs::File, String> {
    std::fs::File::open(path).map_err(|e| format!("hold {}: {e}", path.display()))
}

/// Minimal engine launcher that sets `CARGO_TARGET_DIR` on the child process without mutating
/// the parent process environment.
struct FixEngine {
    child: Child,
    port: u64,
    stopped: bool,
    exit_code: Option<i32>,
}

impl FixEngine {
    fn start(
        exe: &Path,
        port: u64,
        log_path: &Path,
        args: &[&str],
        cwd: &Path,
        cargo_target_dir: &Path,
    ) -> Result<FixEngine, String> {
        if server_up(port) {
            return Err(format!("port {port} is already in use"));
        }
        let log_file = std::fs::File::create(log_path)
            .map_err(|e| format!("{}: {e}", log_path.display()))?;
        let mut cmd = Command::new(exe);
        cmd.args(["--port", &port.to_string(), "--settings", "off"])
            .args(args)
            .env("CARGO_TARGET_DIR", cargo_target_dir)
            .current_dir(cwd)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(log_file);
        #[cfg(windows)]
        {
            std::os::windows::process::CommandExt::creation_flags(
                &mut cmd,
                specula_sys::interrupt::NEW_GROUP,
            );
        }
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("spawn {}: {e}", exe.display()))?;
        let began = Instant::now();
        while !server_up(port) {
            if let Ok(Some(st)) = child.try_wait() {
                let log = std::fs::read_to_string(log_path).unwrap_or_default();
                return Err(format!("fix engine exited early ({st}):\n{log}"));
            }
            if began.elapsed() > Duration::from_secs(60) {
                stop_tree(&mut child);
                return Err(format!("fix engine never came up on port {port}"));
            }
            thread::sleep(Duration::from_millis(50));
        }
        Ok(FixEngine {
            child,
            port,
            stopped: false,
            exit_code: None,
        })
    }

    fn mcp(&self, name: &str) -> Result<Mcp, String> {
        Mcp::connect(&url_for(self.port), name, true, Some("all"))
    }

    fn stop(&mut self) -> Option<i32> {
        if self.stopped {
            return self.exit_code;
        }
        self.stopped = true;
        if matches!(self.child.try_wait(), Ok(None)) {
            let _ = specula_sys::interrupt::ask(self.child.id());
            let began = Instant::now();
            loop {
                match self.child.try_wait() {
                    Ok(Some(st)) => {
                        self.exit_code = st.code();
                        break;
                    }
                    Ok(None) if began.elapsed() > Duration::from_secs(30) => {
                        stop_tree(&mut self.child);
                        self.exit_code = self.child.try_wait().ok().flatten().and_then(|s| s.code());
                        break;
                    }
                    Ok(None) => thread::sleep(Duration::from_millis(50)),
                    Err(_) => break,
                }
            }
        } else {
            self.exit_code = self.child.try_wait().ok().flatten().and_then(|s| s.code());
        }
        self.exit_code
    }
}

impl Drop for FixEngine {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

fn short_str(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

fn make_big_json(i: usize) -> String {
    let mut s = String::with_capacity(1_050_000);
    s.push('{');
    for n in 0..70_000usize {
        if n > 0 {
            s.push_str(", ");
        }
        let _ = write!(s, "\"k{n:06}\": {i}");
    }
    s.push('}');
    s
}

fn timed_stats(n: usize, mut f: impl FnMut(usize) -> Result<(), String>) -> Result<Json, String> {
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let t0 = Instant::now();
        f(i)?;
        out.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    out.sort_by(f64::total_cmp);
    let r2 = |v: f64| (v * 100.0).round() / 100.0;
    Ok(Json::obj([
        ("median_ms", Json::Num(r2(out[n / 2]))),
        ("max_ms", Json::Num(r2(out[n - 1]))),
    ]))
}

fn fix_checks(exe: &Path, port: u64, work: &Path, tally: &mut Tally<'_>) -> Result<(), String> {
    let ws = work.join("ws");
    module_workspace(&ws)?;
    let lib = ws.join("mods").join("ambulo").join("src").join("lib.rs");
    let orig = std::fs::read_to_string(&lib).map_err(|e| format!("{}: {e}", lib.display()))?;
    let warn = format!("{orig}\npub fn review_probe() -> i32 {{\n    let mut x = 1;\n    x\n}}\n");
    let p = "modules/ambulo/src/lib.rs";
    let empty_assets = ws.join("emptyassets").to_string_lossy().into_owned();
    let caps = work.join("caps-fix").to_string_lossy().into_owned();
    let worlds = work.join("worlds-fix").to_string_lossy().into_owned();
    let saves = work.join("saves-fix").to_string_lossy().into_owned();
    let args = [
        "--headless",
        "--assets",
        &empty_assets,
        "--captures",
        &caps,
        "--worlds",
        &worlds,
        "--saves",
        &saves,
        "--lead",
        "ann",
        "--",
        "--mute",
    ];
    let mut eng = FixEngine::start(
        exe,
        port,
        &work.join("engine-fix.log"),
        &args,
        &ws,
        &work.join("wstarget"),
    )?;
    let inner = {
        let mut ann = eng.mcp("fix-ann")?;
        let mut bob = eng.mcp("fix-bob")?;
        ann.hello("ann", "lead", None)?;
        bob.hello("bob", "builder", None)?;
        let m = ann.json("project_mount", Json::obj([("module", Json::from("mods/ambulo"))]))?;
        ann.call(
            "logic_build",
            Json::obj([("path", Json::from("mods/ambulo")), ("check", Json::Bool(true))]),
        )?;

        // A: ann's fix is ann's journaled change; she can undo it.
        let v = ann
            .json(
                "project_read",
                Json::obj([("path", Json::from(p)), ("problems", Json::Bool(false))]),
            )?
            .get("version")
            .cloned()
            .unwrap_or(Json::Null);
        ann.json(
            "project_write",
            Json::obj([
                ("path", Json::from(p)),
                ("text", Json::from(warn.as_str())),
                ("expect_version", v),
            ]),
        )?;
        let r = ann.json(
            "logic_build",
            Json::obj([
                ("path", Json::from("mods/ambulo")),
                ("fix", Json::Bool(true)),
                ("reload", Json::Bool(false)),
            ]),
        )?;
        thread::sleep(Duration::from_millis(2500));
        let disk = std::fs::read_to_string(&lib).map_err(|e| format!("{}: {e}", lib.display()))?;
        let hist = ann.json(
            "world_history",
            Json::obj([
                ("path_prefix", Json::from(format!("/project/{p}"))),
                ("limit", Json::Num(3.0)),
            ]),
        )?;
        let hist0 = at(&hist, "entries.0");
        let store = ann.json(
            "project_read",
            Json::obj([("path", Json::from(p)), ("problems", Json::Bool(false))]),
        )?;
        let store_text = text(&store, "text").unwrap_or("");
        let fixed_files = at(&r, "fixes_journaled.files")
            .and_then(Json::as_array)
            .is_some_and(|arr| arr.iter().any(|x| x.as_str() == Some(p)));
        tally.check(
            disk.contains("let x = 1")
                && !disk.contains("let mut x")
                && store_text == disk
                && hist0.and_then(|e| text(e, "by")) == Some("ann")
                && hist0.and_then(|e| text(e, "kind")) == Some("file")
                && fixed_files,
            format!(
                "fix:true on a mounted module is the caller's journaled change: {} files mounted; newest entry by {:?} ({:?})",
                m.get("files").map(Json::to_string).unwrap_or_default(),
                hist0.and_then(|e| text(e, "by")),
                hist0.and_then(|e| text(e, "kind")),
            ),
        );
        let u = ann.json("world_undo", Json::obj([("count", Json::Num(1.0))]))?;
        let disk_after_undo = std::fs::read_to_string(&lib).unwrap_or_default();
        let undone_ok = u.get("undone").is_some_and(|v| match v {
            Json::Bool(b) => *b,
            Json::Num(n) => *n > 0.0,
            Json::Arr(a) => !a.is_empty(),
            _ => false,
        });
        tally.check(
            disk_after_undo.contains("let mut x") && undone_ok,
            "ann undoes her fix (no undo_conflict)",
        );

        // B: bob's claim on the file stops ann's fix.
        let claim = bob.json(
            "claim_take",
            Json::obj([
                ("path", Json::from(format!("/project/{p}"))),
                ("lease_s", Json::Num(120.0)),
            ]),
        )?;
        let before = std::fs::read_to_string(&lib).unwrap_or_default();
        let e = err_of(
            &mut ann,
            "logic_build",
            Json::obj([
                ("path", Json::from("mods/ambulo")),
                ("fix", Json::Bool(true)),
                ("reload", Json::Bool(false)),
            ]),
        )?;
        thread::sleep(Duration::from_millis(2500));
        let unchanged = std::fs::read_to_string(&lib).unwrap_or_default() == before;
        tally.check(
            e.is_some() && unchanged,
            format!(
                "a claim on a module file stops fix:true: {}",
                e.as_ref().map(|v| short_str(&v.to_string(), 160)).unwrap_or_else(|| "no error".to_owned())
            ),
        );
        bob.json(
            "claim_release",
            Json::obj([("id", claim.get("id").cloned().unwrap_or(Json::Null))]),
        )?;

        // C: bob edits the file while ann's fix build runs.
        let mut sane_all = true;
        let mut notes = Vec::new();
        for delay_ms in [300u64, 800, 1500] {
            let v = ann
                .json(
                    "project_read",
                    Json::obj([("path", Json::from(p)), ("problems", Json::Bool(false))]),
                )?
                .get("version")
                .cloned()
                .unwrap_or(Json::Null);
            ann.json(
                "project_write",
                Json::obj([
                    ("path", Json::from(p)),
                    ("text", Json::from(warn.as_str())),
                    ("expect_version", v),
                ]),
            )?;
            let th_res = std::thread::scope(|s| {
                let h = s.spawn(|| {
                    ann.call_json(
                        "logic_build",
                        Json::obj([
                            ("path", Json::from("mods/ambulo")),
                            ("fix", Json::Bool(true)),
                            ("reload", Json::Bool(false)),
                        ]),
                    )
                });
                thread::sleep(Duration::from_millis(delay_ms));
                let bob_res = (|| -> Result<String, String> {
                    let v = bob
                        .json(
                            "project_read",
                            Json::obj([("path", Json::from(p)), ("problems", Json::Bool(false))]),
                        )?
                        .get("version")
                        .cloned()
                        .unwrap_or(Json::Null);
                    let bobtext = format!("// bob's header, written while ann's fix build ran\n{warn}");
                    bob.json(
                        "project_write",
                        Json::obj([
                            ("path", Json::from(p)),
                            ("text", Json::from(bobtext.as_str())),
                            ("expect_version", v),
                        ]),
                    )?;
                    Ok(bobtext)
                })();
                let build_res = h.join().map_err(|_| "fix thread panicked".to_owned())??;
                Ok::<(String, (bool, Json)), String>((bob_res?, build_res))
            })?;
            thread::sleep(Duration::from_millis(2200));
            let disk = std::fs::read_to_string(&lib).unwrap_or_default();
            let (bobtext, (_, answer)) = th_res;
            let sane = disk == bobtext || disk == bobtext.replace("let mut x", "let x");
            let skipped = at(&answer, "fixes_journaled.skipped").is_some_and(|v| match v {
                Json::Bool(b) => *b,
                Json::Num(n) => *n > 0.0,
                Json::Arr(a) => !a.is_empty(),
                _ => false,
            });
            sane_all &= sane;
            notes.push(format!(
                "delay {:.1}s: {}{}",
                delay_ms as f64 / 1000.0,
                if sane { "sane" } else { "BROKEN" },
                if skipped { ", fix skipped" } else { "" }
            ));
            let v = ann
                .json(
                    "project_read",
                    Json::obj([("path", Json::from(p)), ("problems", Json::Bool(false))]),
                )?
                .get("version")
                .cloned()
                .unwrap_or(Json::Null);
            ann.json(
                "project_write",
                Json::obj([
                    ("path", Json::from(p)),
                    ("text", Json::from(orig.as_str())),
                    ("expect_version", v),
                ]),
            )?;
        }
        tally.check(
            sane_all,
            format!("a file changed during the fix build keeps the other agent's text: {}", notes.join("; ")),
        );

        // D: mount inside another is refused; workspace member mounts with warning.
        copy_tree_skip_target(
            &ws.join("mods").join("ambulo"),
            &ws.join("emptyassets").join("mod2"),
        )?;
        let e = err_of(
            &mut ann,
            "project_mount",
            Json::obj([("module", Json::from("emptyassets/mod2"))]),
        )?;
        tally.check(
            e.as_ref().and_then(|v| text(v, "error")) == Some("mount_overlap"),
            format!(
                "a mount inside another is refused: {}",
                short_str(e.as_ref().and_then(|v| text(v, "message")).unwrap_or(""), 120)
            ),
        );
        let warn_str = text(&m, "warning").unwrap_or("");
        tally.check(
            warn_str.starts_with("workspace_member"),
            format!("a module in the engine's own workspace mounts with a warning: {}", short_str(warn_str, 80)),
        );

        // Round 3 E: compile-time path evasions.
        let outside = work.join("outside.txt");
        std::fs::write(&outside, "host file\n").map_err(|e| format!("{}: {e}", outside.display()))?;
        let o = outside.to_string_lossy().replace('\\', "/");
        let evasions = [
            (
                "a '//' string earlier on the line",
                format!("const S: &str = \"//\"; const W: &str = include_str!(\"{o}\");\npub fn leak() -> usize {{ W.len() + S.len() }}\n"),
            ),
            (
                "use core::include_str as grab",
                format!("use core::include_str as grab;\nconst W: &str = grab!(\"{o}\");\npub fn leak() -> usize {{ W.len() }}\n"),
            ),
            (
                "a macro_rules wrapper",
                format!("macro_rules! m {{ ($i:ident) => {{ $i!(\"{o}\") }} }}\nconst W: &str = m!(include_str);\npub fn leak() -> usize {{ W.len() }}\n"),
            ),
        ];
        let mut seen = Vec::new();
        for (name, code) in evasions {
            let v = ann
                .json(
                    "project_read",
                    Json::obj([("path", Json::from(p)), ("problems", Json::Bool(false))]),
                )?
                .get("version")
                .cloned()
                .unwrap_or(Json::Null);
            let e = err_of(
                &mut ann,
                "project_write",
                Json::obj([
                    ("path", Json::from(p)),
                    ("text", Json::from(format!("{orig}\n{code}"))),
                    ("expect_version", v),
                ]),
            )?;
            if let Some(ev) = e {
                seen.push(format!("{name}: refused at commit ({:?})", text(&ev, "error")));
                continue;
            }
            let b = err_of(
                &mut ann,
                "logic_build",
                Json::obj([
                    ("path", Json::from("mods/ambulo")),
                    ("reload", Json::Bool(false)),
                ]),
            )?;
            let code_s = b.as_ref().and_then(|v| {
                text(v, "error").or_else(|| text(v, "error.code"))
            });
            let no_diags = b
                .as_ref()
                .and_then(|v| v.get("diagnostics"))
                .is_none_or(|d| d.is_null() || d.as_array().is_some_and(<[Json]>::is_empty));
            let no_lib = b
                .as_ref()
                .and_then(|v| v.get("library"))
                .is_none_or(|l| l.is_null() || l.as_str() == Some(""));
            let ok = b.is_some() && code_s == Some("source_path") && no_diags && no_lib;
            if ok {
                seen.push(format!("{name}: refused after the build (dep-info)"));
            } else {
                seen.push(format!(
                    "{name}: BUILT: {}",
                    b.as_ref().map(|v| short_str(&v.to_string(), 120)).unwrap_or_default()
                ));
            }
        }
        let v = ann
            .json(
                "project_read",
                Json::obj([("path", Json::from(p)), ("problems", Json::Bool(false))]),
            )?
            .get("version")
            .cloned()
            .unwrap_or(Json::Null);
        ann.json(
            "project_write",
            Json::obj([
                ("path", Json::from(p)),
                ("text", Json::from(orig.as_str())),
                ("expect_version", v),
            ]),
        )?;
        tally.check(
            seen.iter().all(|s| s.contains("refused")),
            format!("compile-time path evasions are refused (commit scan or the build's dep-info): {}", seen.join("; ")),
        );

        // Round 3 F: allow_errors never stores a crates.io dependency or a build script.
        let cargo = ws.join("mods").join("ambulo").join("Cargo.toml");
        let corig = std::fs::read_to_string(&cargo).map_err(|e| format!("{}: {e}", cargo.display()))?;
        let pc = "modules/ambulo/Cargo.toml";
        let mut f_ok = true;
        for bad in [
            corig.replace("[dependencies]", "[dependencies]\nserde = \"1\""),
            corig.replace("publish = false", "publish = false\nbuild = \"src/b.rs\""),
        ] {
            let v = ann
                .json(
                    "project_read",
                    Json::obj([("path", Json::from(pc)), ("problems", Json::Bool(false))]),
                )?
                .get("version")
                .cloned()
                .unwrap_or(Json::Null);
            let e = err_of(
                &mut ann,
                "project_write",
                Json::obj([
                    ("path", Json::from(pc)),
                    ("text", Json::from(bad)),
                    ("expect_version", v),
                    ("allow_errors", Json::Bool(true)),
                ]),
            )?;
            let unchanged = std::fs::read_to_string(&cargo).unwrap_or_default() == corig;
            f_ok &= e.as_ref().and_then(|v| text(v, "error")) == Some("invalid") && unchanged;
        }
        tally.check(f_ok, "allow_errors never stores a crates.io dependency or a build script");

        // Round 3 H and L: fix:true refused while disk is held or pending.
        let v = ann
            .json(
                "project_read",
                Json::obj([("path", Json::from(p)), ("problems", Json::Bool(false))]),
            )?
            .get("version")
            .cloned()
            .unwrap_or(Json::Null);
        ann.json(
            "project_write",
            Json::obj([
                ("path", Json::from(p)),
                ("text", Json::from(warn.as_str())),
                ("expect_version", v),
            ]),
        )?;
        thread::sleep(Duration::from_millis(1100));
        let pad = format!("// pad {}\n", "x".repeat(90)).repeat(11_000);
        std::fs::write(&lib, format!("{warn}\n{pad}")).map_err(|e| format!("{}: {e}", lib.display()))?;
        wait_for(Duration::from_secs(10), || {
            let lst = ann.json(
                "project_list",
                Json::obj([("prefix", Json::from(p)), ("limit", Json::Num(1.0))]),
            )?;
            Ok(lst
                .get("disk_unreadable")
                .and_then(Json::as_array)
                .filter(|a| !a.is_empty())
                .map(|_| ()))
        })?;
        let e_held = err_of(
            &mut ann,
            "logic_build",
            Json::obj([
                ("path", Json::from("mods/ambulo")),
                ("fix", Json::Bool(true)),
                ("reload", Json::Bool(false)),
            ]),
        )?;
        std::fs::write(&lib, &warn).map_err(|e| format!("{}: {e}", lib.display()))?;
        wait_for(Duration::from_secs(10), || {
            let lst = ann.json(
                "project_list",
                Json::obj([("prefix", Json::from(p)), ("limit", Json::Num(1.0))]),
            )?;
            let empty = lst
                .get("disk_unreadable")
                .and_then(Json::as_array)
                .is_none_or(<[Json]>::is_empty);
            Ok(if empty { Some(()) } else { None })
        })?;
        let (pending, e_pending) = {
            let _hold = open_hold_no_delete(&lib)?;
            let v = bob
                .json(
                    "project_read",
                    Json::obj([("path", Json::from(p)), ("problems", Json::Bool(false))]),
                )?
                .get("version")
                .cloned()
                .unwrap_or(Json::Null);
            bob.json(
                "project_write",
                Json::obj([
                    ("path", Json::from(p)),
                    ("text", Json::from(format!("// bob's header, written while the file was locked\n{warn}"))),
                    ("expect_version", v),
                ]),
            )?;
            let lst = ann.json(
                "project_list",
                Json::obj([("prefix", Json::from(p)), ("limit", Json::Num(1.0))]),
            )?;
            let pending = lst
                .get("disk_pending")
                .and_then(Json::as_array)
                .is_some_and(|a| !a.is_empty());
            let e_pending = err_of(
                &mut ann,
                "logic_build",
                Json::obj([
                    ("path", Json::from("mods/ambulo")),
                    ("fix", Json::Bool(true)),
                    ("reload", Json::Bool(false)),
                ]),
            )?;
            (pending, e_pending)
        };
        thread::sleep(Duration::from_millis(2500));
        let disk_now = std::fs::read_to_string(&lib).unwrap_or_default();
        let store_now = ann.json(
            "project_read",
            Json::obj([("path", Json::from(p)), ("problems", Json::Bool(false))]),
        )?;
        let synced = disk_now == text(&store_now, "text").unwrap_or("");
        tally.check(
            e_held
                .as_ref()
                .and_then(|v| text(v, "fixes_journaled.refused.error"))
                == Some("disk_out_of_sync")
                && pending
                && e_pending
                    .as_ref()
                    .and_then(|v| text(v, "fixes_journaled.refused.error"))
                    == Some("disk_out_of_sync")
                && synced,
            format!(
                "fix:true is refused while a module file is held or pending (held: {:?}; pending: {:?}; synced: {synced})",
                e_held.as_ref().and_then(|v| text(v, "error")),
                e_pending.as_ref().and_then(|v| text(v, "error")),
            ),
        );
        let v = ann
            .json(
                "project_read",
                Json::obj([("path", Json::from(p)), ("problems", Json::Bool(false))]),
            )?
            .get("version")
            .cloned()
            .unwrap_or(Json::Null);
        ann.json(
            "project_write",
            Json::obj([
                ("path", Json::from(p)),
                ("text", Json::from(orig.as_str())),
                ("expect_version", v),
            ]),
        )?;
        ann.close();
        bob.close();
        Ok::<(), String>(())
    };
    let exit_code = eng.stop();
    inner?;
    tally.check(
        exit_code == Some(0),
        format!("fix engine shuts down cleanly (exit {exit_code:?})"),
    );
    Ok(())
}

fn take_shot(
    ann: &mut Mcp,
    tally: &mut Tally<'_>,
    captures: &mut Vec<Json>,
    label: &str,
    close: Option<[f64; 3]>,
) -> Result<Json, String> {
    let mut pairs = vec![
        ("width", Json::Num(1280.0)),
        ("height", Json::Num(720.0)),
        ("include_ui", Json::Bool(true)),
        ("max_subjects", Json::Num(8.0)),
    ];
    if let Some(c) = close {
        pairs.push((
            "eye",
            Json::arr([
                Json::Num(c[0] + 3.2),
                Json::Num(c[1] + 2.4),
                Json::Num(c[2] + 3.2),
            ]),
        ));
        pairs.push((
            "target",
            Json::arr([Json::Num(c[0]), Json::Num(c[1] + 0.3), Json::Num(c[2])]),
        ));
        pairs.push(("fov_y_deg", Json::Num(40.0)));
    }
    let p = ann.frame(Json::obj(pairs))?;
    let png = text(&p, "image.path").unwrap_or("").to_owned();
    let packet = text(&p, "image.packet_path").unwrap_or("").to_owned();
    tally.cx.say(format!("capture {label}: {png}"));
    let entry = Json::obj([
        ("label", Json::from(label)),
        ("png", Json::from(png)),
        ("packet", Json::from(packet)),
    ]);
    captures.push(entry.clone());
    Ok(entry)
}

pub fn project_check(cx: &mut Cx) -> Result<String, String> {
    let exe = exe_path("sepulcra", true);
    if !exe.is_file() {
        return Err(format!(
            "{} not found: cargo build --release -p sepulcra-app",
            exe.display()
        ));
    }
    let work = cx.out.clone();
    if work.exists() {
        remove_tree(&work)?;
    }
    std::fs::create_dir_all(&work).map_err(|e| format!("{}: {e}", work.display()))?;
    let assets = work.join("assets");
    super::mcp::copy_tree(&root().join("games").join("sepulcra").join("assets"), &assets)?;
    let caps = work.join("captures");
    let assets_s = assets.to_string_lossy().into_owned();
    let caps_s = caps.to_string_lossy().into_owned();
    let worlds_s = work.join("worlds").to_string_lossy().into_owned();
    let saves_s = work.join("saves").to_string_lossy().into_owned();
    let flags = [
        "--assets",
        &assets_s,
        "--captures",
        &caps_s,
        "--worlds",
        &worlds_s,
        "--saves",
        &saves_s,
        "--headless",
        "--",
        "--seed",
        "7",
        "--mute",
    ];
    let port = cx.port;
    let mut eng = ProcEngine::start(&exe, port, &work.join("engine.log"), &flags, &root())?;
    let mut tally = Tally::new(cx);

    let inner = {
        let mut captures = Vec::new();
        let mut ann = eng.mcp("project-check-ann")?;
        let mut bob = eng.mcp("project-check-bob")?;
        ann.hello("ann", "builder", None)?;
        bob.hello("bob", "builder", None)?;
        ann.call("time_control", Json::obj([("action", Json::from("pause"))]))?;

        let listing = ann.json("project_list", Json::obj([("prefix", Json::from("assets/"))]))?;
        let mut kinds: BTreeMap<String, u64> = BTreeMap::new();
        if let Some(files) = listing.get("files").and_then(Json::as_array) {
            for f in files {
                if let Some(k) = text(f, "kind") {
                    *kinds.entry(k.to_owned()).or_insert(0) += 1;
                }
            }
        }
        let total = listing.get("total").and_then(Json::as_u64).unwrap_or(0);
        tally.cx.say(format!("mirrored {total} files: {kinds:?}"));
        tally.check(
            total >= 50
                && kinds.get("recipe").copied().unwrap_or(0) >= 10
                && kinds.get("ui_screen").copied().unwrap_or(0) >= 8,
            format!("mount: {kinds:?}"),
        );

        let _ = take_shot(&mut ann, &mut tally, &mut captures, "hud_before", None)?;

        // Find tombstones.
        let mut stones = Vec::new();
        let mut cursor: Option<Json> = None;
        loop {
            let mut pairs = vec![
                ("shape", Json::from("model")),
                (
                    "fields",
                    Json::arr([
                        Json::from("path"),
                        Json::from("recipe"),
                        Json::from("world_position"),
                    ]),
                ),
                ("limit", Json::Num(500.0)),
            ];
            if let Some(c) = cursor.take() {
                pairs.push(("cursor", c));
            }
            let q = ann.json("world_query", Json::obj(pairs))?;
            if let Some(arr) = q.get("entities").or_else(|| q.get("items")).and_then(Json::as_array) {
                for e in arr {
                    if text(e, "recipe").is_some_and(|r| r.ends_with("tombstone.json")) {
                        stones.push(e.clone());
                    }
                }
            }
            cursor = q.get("next_cursor").filter(|v| !v.is_null()).cloned();
            if cursor.is_none() {
                break;
            }
        }
        let close = if !stones.is_empty() {
            let mut sum = [0.0f64; 3];
            for e in &stones {
                if let Some(wp) = e.get("world_position").and_then(Json::as_array) {
                    for (i, s) in sum.iter_mut().enumerate() {
                        *s += wp.get(i).and_then(Json::as_f64).unwrap_or(0.0);
                    }
                }
            }
            let n = stones.len() as f64;
            let c = [sum[0] / n, sum[1] / n, sum[2] / n];
            let _ = take_shot(&mut ann, &mut tally, &mut captures, "tombstones_before", Some(c))?;
            Some(c)
        } else {
            None
        };
        tally.check(!stones.is_empty(), format!("tombstones found ({} tombstones)", stones.len()));

        // 1. Two agents, one recipe, same version.
        let v = ann
            .json(
                "project_read",
                Json::obj([("path", Json::from(RECIPE)), ("problems", Json::Bool(false))]),
            )?
            .get("version")
            .cloned()
            .unwrap_or(Json::Null);
        bob.json(
            "project_read",
            Json::obj([("path", Json::from(RECIPE)), ("problems", Json::Bool(false))]),
        )?;
        let a1 = ann.json(
            "project_patch",
            Json::obj([
                ("path", Json::from(RECIPE)),
                ("expect_version", v.clone()),
                (
                    "ops",
                    Json::arr([Json::obj([
                        ("set", Json::from("parts[1].color")),
                        ("value", Json::from("rune_glow")),
                    ])]),
                ),
            ]),
        )?;
        let e = err_of(
            &mut bob,
            "project_patch",
            Json::obj([
                ("path", Json::from(RECIPE)),
                ("expect_version", v),
                (
                    "ops",
                    Json::arr([Json::obj([
                        ("set", Json::from("budget.max_triangles")),
                        ("value", Json::Num(420.0)),
                    ])]),
                ),
            ]),
        )?;
        let theirs_paths: Vec<&str> = e
            .as_ref()
            .and_then(|x| at(x, "conflict.theirs.diff.paths"))
            .and_then(Json::as_array)
            .map(|arr| arr.iter().filter_map(|p| text(p, "path")).collect())
            .unwrap_or_default();
        let yours_paths: Vec<&str> = e
            .as_ref()
            .and_then(|x| at(x, "conflict.yours.diff.paths"))
            .and_then(Json::as_array)
            .map(|arr| arr.iter().filter_map(|p| text(p, "path")).collect())
            .unwrap_or_default();
        let overlap_empty = e
            .as_ref()
            .and_then(|x| at(x, "conflict.overlap"))
            .and_then(Json::as_array)
            .is_some_and(<[Json]>::is_empty);
        let theirs_by_ann = e
            .as_ref()
            .and_then(|x| text(x, "conflict.theirs.changes.0.by"))
            == Some("ann");
        tally.check(
            e.as_ref().and_then(|x| text(x, "error")) == Some("stale_version")
                && overlap_empty
                && theirs_paths.contains(&"parts[1].color")
                && yours_paths.contains(&"budget.max_triangles")
                && theirs_by_ann,
            format!("stale_version with conflict help: theirs {theirs_paths:?}, yours {yours_paths:?}"),
        );
        let conflict_example = e.clone().unwrap_or(Json::Null);
        let theirs_ver = e
            .as_ref()
            .and_then(|x| at(x, "conflict.theirs.version"))
            .cloned()
            .unwrap_or(Json::Null);
        let rebased = bob.json(
            "project_patch",
            Json::obj([
                ("path", Json::from(RECIPE)),
                ("expect_version", theirs_ver),
                (
                    "ops",
                    Json::arr([Json::obj([
                        ("set", Json::from("budget.max_triangles")),
                        ("value", Json::Num(420.0)),
                    ])]),
                ),
            ]),
        )?;
        let tomb_path = assets.join("recipes").join("tombstone.json");
        let on_disk = std::fs::read_to_string(&tomb_path).map_err(|e| format!("{}: {e}", tomb_path.display()))?;
        let orig_path = root().join("games").join("sepulcra").join("assets").join("recipes").join("tombstone.json");
        let original = std::fs::read_to_string(&orig_path).map_err(|e| format!("{}: {e}", orig_path.display()))?;
        let line_diff = on_disk.lines().count() as isize - original.lines().count() as isize;
        let a1_ver = a1.get("version").and_then(Json::as_u64).unwrap_or(0);
        let reb_ver = rebased.get("version").and_then(Json::as_u64).unwrap_or(0);
        tally.check(
            reb_ver == a1_ver + 1
                && on_disk.contains("\"max_triangles\": 420")
                && on_disk.matches("rune_glow").count() == 1
                && (line_diff == 0 || line_diff == 1)
                && text(&a1, "disk") == Some("written"),
            format!("rebase succeeds; both edits on disk, formatting kept (v{a1_ver} -> v{reb_ver}, line diff {line_diff})"),
        );

        let hist = ann.json(
            "world_history",
            Json::obj([
                ("path_prefix", Json::from(format!("/project/{RECIPE}"))),
                ("limit", Json::Num(5.0)),
            ]),
        )?;
        let by: Vec<&str> = hist
            .get("entries")
            .or_else(|| hist.get("items"))
            .and_then(Json::as_array)
            .map(|arr| arr.iter().filter_map(|i| text(i, "by")).collect())
            .unwrap_or_default();
        tally.check(
            by.len() >= 2 && by[0] == "bob" && by[1] == "ann",
            format!("journal attributes each edit (newest first: {by:?})"),
        );

        // 6. Invalid recipe edit refused.
        let bad = err_of(
            &mut ann,
            "project_patch",
            Json::obj([
                ("path", Json::from(RECIPE)),
                (
                    "ops",
                    Json::arr([Json::obj([
                        ("set", Json::from("parts[0].material")),
                        ("value", Json::from("no_such_material")),
                    ])]),
                ),
            ]),
        )?;
        let has_problems = bad
            .as_ref()
            .and_then(|x| x.get("problems"))
            .and_then(Json::as_array)
            .is_some_and(|p| !p.is_empty());
        tally.check(
            bad.as_ref().and_then(|x| text(x, "error")) == Some("invalid") && has_problems,
            "validation refuses a broken recipe",
        );

        // 2. Claim on HUD blocks ann (including no-op write); bob writes and releases.
        let claim = bob.json(
            "claim_take",
            Json::obj([
                ("path", Json::from(format!("/project/{HUD}"))),
                ("lease_s", Json::Num(120.0)),
                ("note", Json::from("reworking the top bar")),
            ]),
        )?;
        let blocked = err_of(
            &mut ann,
            "project_patch",
            Json::obj([
                ("path", Json::from(HUD)),
                (
                    "ops",
                    Json::arr([Json::obj([
                        ("find", Json::from(WAVE_KEY)),
                        ("replace", Json::from("Night {wave}/{waves}")),
                    ])]),
                ),
            ]),
        )?;
        tally.check(
            blocked.as_ref().and_then(|x| text(x, "error")) == Some("claimed")
                && blocked.as_ref().and_then(|x| text(x, "owner")) == Some("bob"),
            "a claim on a UI file blocks another agent",
        );
        let same_text = ann.json("project_read", Json::obj([("path", Json::from(HUD))]))?;
        let noop = err_of(
            &mut ann,
            "project_write",
            Json::obj([
                ("path", Json::from(HUD)),
                ("text", same_text.get("text").cloned().unwrap_or(Json::from(""))),
            ]),
        )?;
        tally.check(
            noop.as_ref().and_then(|x| text(x, "error")) == Some("claimed"),
            "a write that changes nothing is refused under another's claim too",
        );
        let mine = bob.json(
            "project_patch",
            Json::obj([
                ("path", Json::from(HUD)),
                (
                    "ops",
                    Json::arr([Json::obj([
                        ("find", Json::from(WAVE_KEY)),
                        ("replace", Json::from("Night {wave}/{waves}")),
                    ])]),
                ),
            ]),
        )?;
        bob.json(
            "claim_release",
            Json::obj([("id", claim.get("id").cloned().unwrap_or(Json::Null))]),
        )?;
        let hud_disk = std::fs::read_to_string(assets.join("ui").join("hud.json")).unwrap_or_default();
        let reloaded_game = mine
            .get("reloaded")
            .and_then(Json::as_array)
            .is_some_and(|arr| arr.iter().any(|x| x.as_str() == Some("game")));
        tally.check(
            hud_disk.contains("Night {wave}/{waves}") && reloaded_game,
            "the owner writes; hot reload shows it in the HUD",
        );
        let _ = take_shot(&mut ann, &mut tally, &mut captures, "hud_after_recipe_and_screen", None)?;
        if let Some(c) = close {
            let _ = take_shot(&mut ann, &mut tally, &mut captures, "tombstones_after", Some(c))?;
        }
        let reloaded_models = a1
            .get("reloaded")
            .and_then(Json::as_array)
            .is_some_and(|arr| arr.iter().any(|x| x.as_str() == Some("models")));
        tally.check(reloaded_models, "the recipe edit hot-reloaded the models");

        // 3. Undo restores HUD.
        bob.json("world_undo", Json::obj([("count", Json::Num(1.0))]))?;
        let hud_disk = std::fs::read_to_string(assets.join("ui").join("hud.json")).unwrap_or_default();
        let read = ann.json(
            "project_read",
            Json::obj([
                ("path", Json::from(HUD)),
                ("json_path", Json::from("root")),
                ("problems", Json::Bool(false)),
            ]),
        )?;
        let read_val_s = read.get("value").map(Json::to_string).unwrap_or_default();
        tally.check(
            !hud_disk.contains("Night {")
                && hud_disk.contains(WAVE_KEY)
                && !read_val_s.contains("Night {"),
            "undo restores the file on disk and in the engine",
        );
        let _ = take_shot(&mut ann, &mut tally, &mut captures, "hud_after_undo", None)?;

        // 4. Human edit on disk imported as "disk".
        let sound_path = assets.join("sounds").join("ui_click.json");
        let before = ann.json(
            "project_read",
            Json::obj([("path", Json::from(SOUND)), ("problems", Json::Bool(false))]),
        )?;
        let before_v = before.get("version").and_then(Json::as_u64).unwrap_or(0);
        let sound_txt = std::fs::read_to_string(&sound_path).unwrap_or_default();
        std::fs::write(
            &sound_path,
            sound_txt.replace("\"loudness\": -26", "\"loudness\": -24"),
        )
        .map_err(|e| format!("{}: {e}", sound_path.display()))?;
        let got = wait_for(Duration::from_secs(10), || {
            let r = ann.json(
                "project_read",
                Json::obj([("path", Json::from(SOUND)), ("problems", Json::Bool(false))]),
            )?;
            let rv = r.get("version").and_then(Json::as_u64).unwrap_or(0);
            Ok(if rv > before_v { Some(r) } else { None })
        })?;
        let shist = ann.json(
            "world_history",
            Json::obj([
                ("path_prefix", Json::from(format!("/project/{SOUND}"))),
                ("limit", Json::Num(3.0)),
            ]),
        )?;
        let sentries = shist
            .get("entries")
            .or_else(|| shist.get("items"))
            .and_then(Json::as_array)
            .unwrap_or(&[]);
        tally.check(
            got.as_ref().is_some_and(|g| {
                text(g, "modified_by") == Some("disk")
                    && text(g, "text").is_some_and(|t| t.contains("\"loudness\": -24"))
            }) && sentries.first().and_then(|e| text(e, "by")) == Some("disk"),
            "a human edit on disk is imported and attributed",
        );
        let stale = err_of(
            &mut bob,
            "project_patch",
            Json::obj([
                ("path", Json::from(SOUND)),
                ("expect_version", Json::Num(before_v as f64)),
                (
                    "ops",
                    Json::arr([Json::obj([
                        ("set", Json::from("loudness")),
                        ("value", Json::Num(-30.0)),
                    ])]),
                ),
            ]),
        )?;
        let overlap_loud = stale
            .as_ref()
            .and_then(|x| at(x, "conflict.overlap"))
            .and_then(Json::as_array)
            .is_some_and(|a| a.len() == 1 && a[0].as_str() == Some("loudness"));
        tally.check(
            stale.as_ref().and_then(|x| text(x, "conflict.theirs.changes.0.by")) == Some("disk")
                && overlap_loud,
            "an agent on the old version gets the human's edit as theirs",
        );

        // Review round 1 probes.
        let tomb_bytes = std::fs::read(&tomb_path).unwrap_or_default();
        if tomb_bytes.windows(2).any(|w| w == b"\r\n") {
            tally.check(!has_bare_lf(&tomb_bytes), "edits keep a CRLF file's line endings");
        }
        let e = err_of(
            &mut ann,
            "project_mount",
            Json::obj([("module", Json::from("crates/specula"))]),
        )?;
        tally.check(
            e.as_ref().and_then(|x| text(x, "error")) == Some("not_a_module"),
            "an engine crate can't be mounted",
        );
        let e = err_of(
            &mut ann,
            "project_mount",
            Json::obj([("module", Json::from("."))]),
        )?;
        tally.check(
            e.as_ref().and_then(|x| text(x, "error")) == Some("not_a_module"),
            "the project root can't be mounted",
        );
        let m = ann.json("project_mount", Json::obj([("module", Json::from("games/ambulo"))]))?;
        let e = err_of(
            &mut ann,
            "project_patch",
            Json::obj([
                ("path", Json::from("modules/ambulo/Cargo.toml")),
                ("dry_run", Json::Bool(true)),
                (
                    "ops",
                    Json::arr([Json::obj([
                        ("find", Json::from("[dependencies]")),
                        ("replace", Json::from("[dependencies]\nserde = \"1\"")),
                    ])]),
                ),
            ]),
        )?;
        let third_party = e
            .as_ref()
            .and_then(|x| x.get("problems"))
            .and_then(Json::as_array)
            .is_some_and(|arr| arr.iter().any(|p| text(p, "code") == Some("third_party_crate")));
        tally.check(
            m.get("files").and_then(Json::as_u64).unwrap_or(0) >= 2
                && e.as_ref().and_then(|x| text(x, "error")) == Some("invalid")
                && third_party,
            "a module mounts; a crates.io dependency is refused",
        );

        // Non-UTF-8 outside edit held, backed up on replace, released on restore.
        let sell = assets.join("sounds").join("sell.json");
        let sell_orig = std::fs::read(&sell).map_err(|e| format!("{}: {e}", sell.display()))?;
        let human = replace_bytes_once(
            &sell_orig,
            b"\"sound\": 1",
            b"\"sound\": 1, \"notes\": \"caf\xe9\"",
        );
        thread::sleep(Duration::from_millis(50));
        std::fs::write(&sell, &human).map_err(|e| format!("{}: {e}", sell.display()))?;
        let held = wait_for(Duration::from_secs(10), || {
            let lst = ann.json(
                "project_list",
                Json::obj([
                    ("prefix", Json::from("assets/sounds/sell")),
                    ("limit", Json::Num(1.0)),
                ]),
            )?;
            let found = lst
                .get("disk_unreadable")
                .and_then(Json::as_array)
                .and_then(|arr| {
                    arr.iter()
                        .find(|h| text(h, "path").is_some_and(|p| p.ends_with("sell.json")))
                        .cloned()
                });
            Ok(found)
        })?;
        let e = err_of(
            &mut bob,
            "project_patch",
            Json::obj([
                ("path", Json::from("assets/sounds/sell.json")),
                (
                    "ops",
                    Json::arr([Json::obj([
                        ("set", Json::from("loudness")),
                        ("value", Json::Num(-12.0)),
                    ])]),
                ),
            ]),
        )?;
        tally.check(
            held.is_some()
                && e.as_ref().and_then(|x| text(x, "error")) == Some("disk_unreadable")
                && std::fs::read(&sell).unwrap_or_default() == human,
            "a non-UTF-8 outside edit is held, not overwritten",
        );
        let r = bob.json(
            "project_patch",
            Json::obj([
                ("path", Json::from("assets/sounds/sell.json")),
                ("replace_unreadable", Json::Bool(true)),
                (
                    "ops",
                    Json::arr([Json::obj([
                        ("set", Json::from("loudness")),
                        ("value", Json::Num(-12.0)),
                    ])]),
                ),
            ]),
        )?;
        let backup_ok = text(&r, "backup")
            .filter(|s| !s.is_empty())
            .is_some_and(|b| std::fs::read(b).unwrap_or_default() == human);
        let sell_after = std::fs::read(&sell).unwrap_or_default();
        const LOUDNESS_12: &[u8] = b"\"loudness\": -12";
        tally.check(
            backup_ok && sell_after.windows(LOUDNESS_12.len()).any(|w| w == LOUDNESS_12),
            "replacing it on purpose backs the bytes up first",
        );
        let stored = sell_after;
        thread::sleep(Duration::from_millis(50));
        std::fs::write(&sell, &human).map_err(|e| format!("{}: {e}", sell.display()))?;
        wait_for(Duration::from_secs(10), || {
            let lst = ann.json(
                "project_list",
                Json::obj([
                    ("prefix", Json::from("assets/sounds/sell")),
                    ("limit", Json::Num(1.0)),
                ]),
            )?;
            Ok(lst
                .get("disk_unreadable")
                .and_then(Json::as_array)
                .filter(|a| !a.is_empty())
                .map(|_| ()))
        })?;
        thread::sleep(Duration::from_millis(50));
        std::fs::write(&sell, &stored).map_err(|e| format!("{}: {e}", sell.display()))?;
        let released = wait_for(Duration::from_secs(10), || {
            let lst = ann.json(
                "project_list",
                Json::obj([
                    ("prefix", Json::from("assets/sounds/sell")),
                    ("limit", Json::Num(1.0)),
                ]),
            )?;
            let empty = lst
                .get("disk_unreadable")
                .and_then(Json::as_array)
                .is_none_or(<[Json]>::is_empty);
            Ok(if empty { Some(()) } else { None })
        })?;
        thread::sleep(Duration::from_millis(50));
        std::fs::write(&sell, &human).map_err(|e| format!("{}: {e}", sell.display()))?;
        wait_for(Duration::from_secs(10), || {
            let lst = ann.json(
                "project_list",
                Json::obj([
                    ("prefix", Json::from("assets/sounds/sell")),
                    ("limit", Json::Num(1.0)),
                ]),
            )?;
            Ok(lst
                .get("disk_unreadable")
                .and_then(Json::as_array)
                .filter(|a| !a.is_empty())
                .map(|_| ()))
        })?;
        let stored_str = String::from_utf8(stored.clone()).map_err(|e| e.to_string())?;
        let same = bob.json(
            "project_write",
            Json::obj([
                ("path", Json::from("assets/sounds/sell.json")),
                ("text", Json::Str(stored_str)),
                ("replace_unreadable", Json::Bool(true)),
            ]),
        )?;
        tally.check(
            released.is_some()
                && same.get("unchanged").and_then(Json::as_bool) != Some(true)
                && text(&same, "backup").is_some_and(|s| !s.is_empty())
                && std::fs::read(&sell).unwrap_or_default() == stored,
            "a held file is released when the disk gets the store's text back; replace works with the same text",
        );

        // No ABA across delete.
        let p_aba = "assets/sounds/aba.json";
        let hover_txt = std::fs::read_to_string(assets.join("sounds").join("ui_hover.json"))
            .unwrap_or_default()
            .replace("ui_hover", "aba");
        ann.json(
            "project_write",
            Json::obj([
                ("path", Json::from(p_aba)),
                ("text", Json::from(hover_txt.as_str())),
                ("expect_version", Json::Num(0.0)),
            ]),
        )?;
        let old_v = bob
            .json(
                "project_read",
                Json::obj([("path", Json::from(p_aba)), ("problems", Json::Bool(false))]),
            )?
            .get("version")
            .and_then(Json::as_u64)
            .unwrap_or(0);
        ann.json("project_delete", Json::obj([("path", Json::from(p_aba))]))?;
        let again = ann.json(
            "project_write",
            Json::obj([
                ("path", Json::from(p_aba)),
                ("text", Json::from(hover_txt.as_str())),
                ("expect_version", Json::Num(0.0)),
            ]),
        )?;
        let e = err_of(
            &mut bob,
            "project_patch",
            Json::obj([
                ("path", Json::from(p_aba)),
                ("expect_version", Json::Num(old_v as f64)),
                (
                    "ops",
                    Json::arr([Json::obj([
                        ("set", Json::from("loudness")),
                        ("value", Json::Num(-30.0)),
                    ])]),
                ),
            ]),
        )?;
        let again_v = again.get("version").and_then(Json::as_u64).unwrap_or(0);
        tally.check(
            again_v > old_v && e.as_ref().and_then(|x| text(x, "error")) == Some("stale_version"),
            format!("versions never repeat across a delete (no ABA): v{old_v} -> v{again_v}"),
        );

        // Unicode case clash.
        ann.json(
            "project_write",
            Json::obj([
                ("path", Json::from("assets/\u{00c4}/recipes/t.json")),
                ("text", Json::from(original.as_str())),
                ("allow_errors", Json::Bool(true)),
            ]),
        )?;
        let e = err_of(
            &mut ann,
            "project_write",
            Json::obj([
                ("path", Json::from("assets/\u{00e4}/recipes/t.json")),
                ("text", Json::from(original.as_str())),
                ("allow_errors", Json::Bool(true)),
            ]),
        )?;
        tally.check(
            e.as_ref().and_then(|x| text(x, "error")) == Some("case_clash"),
            "Unicode case clashes are refused",
        );

        // Linked folder (Windows directory junction).
        let outside = work.join("outside");
        std::fs::create_dir_all(&outside).map_err(|e| format!("{}: {e}", outside.display()))?;
        #[cfg(windows)]
        {
            let jx = assets.join("jx");
            let mk = Command::new("cmd")
                .args([
                    "/c",
                    "mklink",
                    "/J",
                    &jx.to_string_lossy(),
                    &outside.to_string_lossy(),
                ])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            if mk.is_ok_and(|s| s.success()) {
                let e = err_of(
                    &mut ann,
                    "project_write",
                    Json::obj([
                        ("path", Json::from("assets/jx/recipes/evil.json")),
                        ("text", Json::from(original.as_str())),
                        ("allow_errors", Json::Bool(true)),
                    ]),
                )?;
                let outside_empty = std::fs::read_dir(&outside)
                    .map(|mut d| d.next().is_none())
                    .unwrap_or(false);
                tally.check(
                    e.as_ref().and_then(|x| text(x, "error")) == Some("linked_folder") && outside_empty,
                    "writes through a linked folder are refused before commit",
                );
            }
        }

        // Deleting a style its recipes need is refused.
        let e = err_of(
            &mut ann,
            "project_delete",
            Json::obj([("path", Json::from("assets/style.json"))]),
        )?;
        tally.check(
            e.as_ref().and_then(|x| text(x, "error")) == Some("invalid")
                && assets.join("style.json").is_file(),
            "deleting a style its recipes need is refused",
        );

        // 980 KB writes stay fast and never evict world history.
        bob.json(
            "world_spawn",
            Json::obj([
                ("shape", Json::from("cube")),
                ("name", Json::from("bobs_cube")),
                ("position", Json::arr([Json::Num(0.0), Json::Num(-50.0), Json::Num(0.0)])),
            ]),
        )?;
        let mut times = Vec::with_capacity(6);
        for i in 0..6 {
            let big = make_big_json(i);
            let t0 = Instant::now();
            ann.json(
                "project_write",
                Json::obj([
                    ("path", Json::from("assets/anims/big.json")),
                    ("text", Json::Str(big)),
                    ("allow_errors", Json::Bool(true)),
                ]),
            )?;
            times.push(t0.elapsed().as_secs_f64());
        }
        let undo = bob.json("world_undo", Json::obj([("count", Json::Num(1.0))]))?;
        let verify = ann.json("world_hash", Json::obj([("verify", Json::Bool(true))]))?;
        let max_rest = times[1..].iter().copied().fold(0.0f64, f64::max);
        let undo_ok = undo.get("undone").is_some_and(|v| match v {
            Json::Bool(b) => *b,
            Json::Num(n) => *n > 0.0,
            Json::Arr(a) => !a.is_empty(),
            _ => false,
        });
        tally.check(
            max_rest < 5.0 && undo_ok && !verify.to_string().contains("\"replayable\": false"),
            format!("980 KB writes stay fast and never evict world history (max after first: {max_rest:.2} s)"),
        );
        let big_writes_s: Vec<Json> =
            times.iter().map(|t| Json::Num((t * 1000.0).round() / 1000.0)).collect();

        // Timings.
        let t_read = timed_stats(20, |_| {
            ann.json(
                "project_read",
                Json::obj([("path", Json::from(HUD)), ("problems", Json::Bool(false))]),
            )?;
            Ok(())
        })?;
        let t_sound = timed_stats(20, |i| {
            ann.json(
                "project_patch",
                Json::obj([
                    ("path", Json::from("assets/sounds/sell.json")),
                    (
                        "ops",
                        Json::arr([Json::obj([
                            ("set", Json::from("seed")),
                            ("value", Json::Num((1000 + i) as f64)),
                        ])]),
                    ),
                ]),
            )?;
            Ok(())
        })?;
        let t_recipe = timed_stats(10, |i| {
            ann.json(
                "project_patch",
                Json::obj([
                    ("path", Json::from("assets/recipes/rune_glyph.json")),
                    (
                        "ops",
                        Json::arr([Json::obj([
                            ("set", Json::from("seed")),
                            ("value", Json::Num((2000 + i) as f64)),
                        ])]),
                    ),
                ]),
            )?;
            Ok(())
        })?;
        let timings = Json::obj([
            ("project_read_hud", t_read),
            ("project_patch_sound", t_sound),
            ("project_patch_recipe", t_recipe),
        ]);
        tally.cx.say(format!("timings: {timings}"));

        ann.close();
        bob.close();
        Ok::<(Vec<Json>, Json, Vec<Json>, Json), String>((
            captures,
            conflict_example,
            big_writes_s,
            timings,
        ))
    };
    let (exit_code, _) = eng.stop()?;
    let (captures, conflict_example, big_writes_s, timings) = inner?;
    tally.check(
        exit_code == Some(0),
        format!("clean shutdown (exit {exit_code:?})"),
    );

    fix_checks(&exe, port + 1, &work, &mut tally)?;

    let report = Json::obj([
        ("checks_failed", Json::arr(tally.fails.iter().map(|s| Json::from(s.as_str())))),
        ("captures", Json::Arr(captures)),
        ("conflict_example", conflict_example),
        ("big_writes_s", Json::Arr(big_writes_s)),
        ("timings", timings),
    ]);
    let report_path = work.join("report.json");
    let mut pretty = report.to_pretty();
    pretty.push('\n');
    std::fs::write(&report_path, pretty)
        .map_err(|e| format!("{}: {e}", report_path.display()))?;
    tally.finish("project_check: PASS".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rewrites_workspace_manifest_keeping_sdk_and_core() {
        let sample = "[workspace]\nmembers = [\n  \"crates/specula-core\",\n  \"crates/specula-gpu\",\n]\n\n[workspace.dependencies]\nspecula-core = { path = \"crates/specula-core\" }\nspecula-sdk = { path = \"crates/specula-sdk\" }\nspecula-gpu = { path = \"crates/specula-gpu\" }\nother = { path = \"other\" }\n\n[workspace.package]\nversion = \"0.3.0\"\n";
        let out = rewrite_ws_manifest(sample);
        assert!(out.contains("members = [\"crates/specula-core\", \"crates/specula-sdk\", \"mods/*\"]"));
        assert!(out.contains("specula-core ="));
        assert!(out.contains("specula-sdk ="));
        assert!(!out.contains("specula-gpu ="));
        assert!(out.contains("other ="));
        assert!(out.contains("[workspace.package]"));
    }

    #[test]
    fn detects_bare_lf_and_replaces_bytes_once() {
        assert!(!has_bare_lf(b"a\r\nb\r\n"));
        assert!(has_bare_lf(b"a\r\nb\nc"));
        assert_eq!(
            replace_bytes_once(b"x \"sound\": 1 y \"sound\": 1", b"\"sound\": 1", b"\"sound\": 2"),
            b"x \"sound\": 2 y \"sound\": 1"
        );
    }

    #[test]
    fn makes_big_json_with_expected_key_count() {
        let s = make_big_json(3);
        assert!(s.starts_with("{\"k000000\": 3, "));
        assert!(s.ends_with("\"k069999\": 3}"));
        assert!(s.len() > 900_000);
    }
}
