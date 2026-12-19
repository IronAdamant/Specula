//! Runs every native live check, one after the other, and says which passed: the final audit of a
//! milestone (AGENTS.md, "Live checks": CI has no GPU and no desktop, so these are run by hand).
//!
//! ```text
//! cargo run -p specula-examen -- live [--out DIR] [--port 7720] [--only NAME,NAME] [--skip NAME,NAME] [--list] [--plan] [--no-build]
//! ```
//!
//! All live checks are pure Rust in `tools/examen/src/native/`. Each check starts its own engines;
//! this runner gives each its own ports and output folder, keeps its log, and reports exit codes.
//! A check is run once: one that fails here is a finding, never retried into passing.
//!
//! It builds the engine and the game first, debug and release, in this checkout: an executable
//! keeps the folder it was built from (a game finds its assets there).
//!
//! On Windows `--out` has a depth limit, said before anything is started: the checks build
//! modules in projects of their own below it, rustc hands a module's linker its arguments in a
//! file deep in that build, and the toolchain's linker opens a path of at most 259 characters.
//!
//! A check leaves the checkout as it found it: after each one this runner asks git what differs
//! from the last commit, and a check that left something new there (a changed file, a file git
//! does not ignore, a further change to a file that was already changed) fails, with the paths.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use specula_core::Json;

use crate::cli::Args;
use crate::run::{absolute_path, root, said, target_dir};
use crate::testlog::Exit;

const USAGE: &str = "\
usage: examen live [--out DIR] [--port 7720] [--only NAME,NAME] [--skip NAME,NAME]
                   [--list] [--plan] [--no-build] [--help]

Runs every native live check, one after the other, each on its own ports, writing per-check
logs and report.json into --out.

Flags:
  --out DIR          Output directory for logs, check scratch data, and report.json.
  --port P           Base loopback port; each check reserves 8 ports (default: 7720).
  --only NAME,NAME   Run only the named check(s); unknown names fail immediately.
  --skip NAME,NAME   Skip the named check(s).
  --list             Print the selected check names and exit 0.
  --plan             Print the port assignments and check names without running them.
  --no-build         Use already-built binaries without invoking cargo build.
  -h, --help         Show this usage text and exit 0.
";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiveConfig {
    pub out: PathBuf,
    pub port: u64,
    pub only: Vec<String>,
    pub skip: Vec<String>,
    pub list: bool,
    pub show_plan: bool,
    pub no_build: bool,
}

pub fn parse_args(mut args: Args) -> Result<Option<LiveConfig>, String> {
    if args.flag("--help") || args.flag("-h") {
        return Ok(None);
    }
    let raw_out = args.value("--out")?.map_or_else(|| target_dir().join("live-checks"), PathBuf::from);
    let out = absolute_path(&raw_out);
    let port = args.number("--port", 7720)?;
    let (only, skip) = (args.list("--only")?, args.list("--skip")?);
    let (list, show_plan, no_build) = (args.flag("--list"), args.flag("--plan"), args.flag("--no-build"));
    args.done()?;
    Ok(Some(LiveConfig { out, port, only, skip, list, show_plan, no_build }))
}

/// Validates `--only` names against `all` (rejecting unknown names/typos) and applies `--skip`.
fn select_checks(all: &[String], only: &[String], skip: &[String]) -> Result<Vec<String>, String> {
    let unknown: Vec<&str> = only
        .iter()
        .filter(|name| !all.iter().any(|known| known == *name))
        .map(String::as_str)
        .collect();
    if !unknown.is_empty() {
        return Err(format!(
            "unknown check name(s) in --only: {} (run `examen live --list` to see valid names)",
            unknown.join(", ")
        ));
    }
    let chosen = |n: &String, list: &[String]| list.iter().any(|x| x == n);
    Ok(all
        .iter()
        .filter(|n| (only.is_empty() || chosen(n, only)) && !chosen(n, skip))
        .cloned()
        .collect())
}

/// What is built before anything runs (debug and release of the first; the example is a
/// check's own engine, `model_stress`).
const BUILDS: &[&[&str]] = &[
    &["cargo", "build", "-p", "specula", "-p", "sepulcra-app"],
    &["cargo", "build", "-p", "specula", "-p", "sepulcra-app", "--release"],
    &["cargo", "build", "-p", "specula", "--example", "model_stress"],
];
/// Ports a check owns, from its first.
const SPAN: u64 = 8;

/// The deepest file a check makes below `--out`: the one rustc hands a module's linker its
/// arguments in, in project_check's project (the names' lengths are what matter; the layout is
/// Cargo's since Rust 1.100, the deeper of the two). While `specula_logic::build::resolve_target_dir`
/// automatically redirects deep module builds into a short deterministic temp root on Windows,
/// keeping `--out` itself below this threshold ensures source/cache paths under `--out` stay well
/// inside Windows `MAX_PATH` as well.
const DEEPEST_BELOW_OUT: &str = r"\project_check\20261115-132118\ws\.specula-cache\modules\ambulo-8c5d3caf\debug\build\ambulo\0123456789abcdef\out\rustcXXXXXX\linker-arguments";
/// What the Rust toolchain's linker opens on Windows (`specula_logic::build::LINKER_PATH_MAX`).
const LINKER_PATH_MAX: usize = 259;

/// By how many UTF-16 code units `out` is too deep for the checks' module builds (0: it is not),
/// matching Windows `MAX_PATH` and `specula_logic::build::link_arguments_chars`.
fn too_deep(out: &str, windows: bool) -> usize {
    if windows {
        (out.encode_utf16().count() + DEEPEST_BELOW_OUT.encode_utf16().count()).saturating_sub(LINKER_PATH_MAX)
    } else {
        0
    }
}

/// One planned run of a native live check.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Planned {
    name: String,
    port: u64,
}

impl Planned {
    fn log_name(&self) -> String {
        format!("{}.txt", self.name)
    }
}

/// The line of a tree's state that stands for the content of its changes.
const CHANGES: &str = "changes to tracked files: ";

/// What git says differs from the last commit in this checkout: a line a path (every file of a
/// folder git does not track, not the folder alone), and one line for the changes themselves,
/// so that a second change to a file is a difference too. `None` when git cannot say (no git,
/// or not a checkout).
fn tree_state(root: &Path) -> Option<BTreeSet<String>> {
    let limit = Duration::from_secs(300);
    let (0, status) = said(&["git", "status", "--porcelain", "-uall"], root, limit)? else { return None };
    let (0, diff) = said(&["git", "diff", "HEAD"], root, limit)? else { return None };
    let mut state: BTreeSet<String> = String::from_utf8_lossy(&status).lines().filter(|l| !l.trim().is_empty()).map(str::to_owned).collect();
    state.insert(format!("{CHANGES}{:016x}", specula_core::hash::hash_bytes(&diff)));
    Some(state)
}

/// What a check left in the checkout: the lines of `after` that `before` did not have. A file
/// changed for the first time is named by its own line; the line for the changes is kept only
/// when no path says it (a file that was already changed, changed again).
fn left_behind(before: Option<&BTreeSet<String>>, after: Option<&BTreeSet<String>>) -> Vec<String> {
    let (Some(before), Some(after)) = (before, after) else { return Vec::new() };
    let new: Vec<&String> = after.difference(before).collect();
    let paths: Vec<String> = new.iter().filter(|x| !x.starts_with(CHANGES)).map(|x| (*x).clone()).collect();
    if !paths.is_empty() {
        paths
    } else if !new.is_empty() {
        vec!["a file that was already changed was changed again (git diff HEAD)".to_owned()]
    } else {
        Vec::new()
    }
}

/// Every native check name, in canonical execution order.
fn everything() -> Vec<String> {
    crate::native::CHECKS.iter().map(|c| c.name.to_owned()).collect()
}

/// The plan: every chosen check on the ports of its place in the full list, so that a run of a
/// subset uses the same ports as a full run.
fn plan(all: &[String], names: &[String], first_port: u64) -> Vec<Planned> {
    names
        .iter()
        .map(|name| {
            let place = all.iter().position(|n| n == name).expect("a chosen check is one of the checks") as u64;
            Planned { name: name.clone(), port: first_port + SPAN * place }
        })
        .collect()
}

/// The runner. Returns the process's exit code: 0 when every check that ran passed.
pub fn main(args: Args) -> i32 {
    let cfg = match parse_args(args) {
        Ok(Some(c)) => c,
        Ok(None) => {
            print!("{USAGE}");
            return 0;
        }
        Err(e) => {
            println!("{e}");
            return 2;
        }
    };
    let LiveConfig { out, port, only, skip, list, show_plan, no_build } = cfg;
    let root = root();
    let all = everything();
    let names = match select_checks(&all, &only, &skip) {
        Ok(n) => n,
        Err(e) => {
            println!("{e}");
            return 2;
        }
    };
    if list {
        println!("{}", names.join("\n"));
        return 0;
    }
    let out = absolute_path(&out);
    let over = too_deep(&out.to_string_lossy(), cfg!(windows));
    if over > 0 {
        println!(
            "--out is {over} character(s) too deep ({}: {}). The checks build modules in projects below it, and the linker's argument file of the deepest would be past the {LINKER_PATH_MAX} characters the Rust toolchain's linker opens on Windows. Name a shorter folder (one near the drive's root will do). Nothing was run.",
            out.to_string_lossy().chars().count(),
            out.display()
        );
        return 2;
    }
    let plan = plan(&all, &names, port);
    if show_plan {
        for run in &plan {
            println!("{} {}", run.port, run.name);
        }
        return 0;
    }
    if let Err(e) = std::fs::create_dir_all(&out) {
        println!("cannot make {}: {e}", out.display());
        return 2;
    }
    if !no_build {
        for cmd in BUILDS {
            println!("building: {}", cmd.join(" "));
            let built = Command::new(cmd[0]).args(&cmd[1..]).current_dir(&root).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).output();
            if !built.as_ref().is_ok_and(|b| b.status.success()) {
                let said = built.map_or_else(|e| e.to_string(), |b| String::from_utf8_lossy(&b.stderr).into_owned());
                let tail: String = said.chars().rev().take(2000).collect::<Vec<_>>().into_iter().rev().collect();
                println!("{tail}");
                println!("the build failed: nothing was checked");
                return 2;
            }
        }
    }
    let mut results = Vec::new();
    let mut failed = Vec::new();
    let mut tree = tree_state(&root);
    if tree.is_none() {
        println!("git does not answer here: what a check leaves in the checkout is not looked at");
    }
    for run_ in &plan {
        let label = run_.name.clone();
        let log = out.join(run_.log_name());
        let check = crate::native::find(&run_.name).expect("planned check exists");
        let started = std::time::Instant::now();
        let (passed, _) = crate::native::run(check, &out.join(&run_.name), run_.port, &log);
        let text = std::fs::read(&log).map(|bytes| String::from_utf8_lossy(&bytes).into_owned()).unwrap_or_default();
        let ran = crate::run::Ran { exit: Exit::Code(i32::from(!passed)), log: text, seconds: started.elapsed().as_secs_f64() };
        let mut last: String = ran.log.lines().rfind(|l| !l.trim().is_empty()).unwrap_or("").chars().take(140).collect();
        let now = tree_state(&root);
        let left = left_behind(tree.as_ref(), now.as_ref());
        if now.is_some() {
            tree = now;
        }
        if !left.is_empty() {
            last = format!("left in the checkout: {}", left.join(", ").chars().take(110).collect::<String>());
        }
        let passed = ran.exit.ok() && left.is_empty();
        let exit = match ran.exit {
            Exit::Code(c) => c.to_string(),
            Exit::TimedOut => "timeout".to_owned(),
        };
        println!("{} {label:44} exit {exit:8} {:6.0} s  {last}", if passed { "ok  " } else { "FAIL" }, ran.seconds);
        if !passed {
            let left_said = if left.is_empty() { String::new() } else { format!("; left in the checkout: {}", left.join(", ")) };
            failed.push((label.clone(), format!("FAILED: {label} (exit {exit}; {}){left_said}", log.display())));
        }
        results.push(Json::obj([
            ("check", Json::Str(label)),
            ("exit", match ran.exit {
                Exit::Code(c) => Json::Num(f64::from(c)),
                Exit::TimedOut => Json::Str("timeout".to_owned()),
            }),
            ("seconds", Json::Num(ran.seconds.round())),
            ("ports", Json::arr([Json::Num(run_.port as f64), Json::Num((run_.port + SPAN - 1) as f64)])),
            ("log", Json::Str(log.to_string_lossy().into_owned())),
            ("last", Json::Str(last)),
            ("left", Json::arr(left.into_iter().map(Json::Str))),
        ]));
    }
    let total = results.len();
    let report = Json::obj([("results", Json::Arr(results)), ("failed", Json::arr(failed.iter().map(|(label, _)| Json::Str(label.clone()))))]);
    let report_path = out.join("report.json");
    if let Err(e) = std::fs::write(&report_path, report.to_pretty()) {
        println!("the report could not be written: {e}");
        return 2;
    }
    println!("\n{} of {total} passed; report: {}", total - failed.len(), report_path.display());
    for (_, line) in &failed {
        println!("{line}");
    }
    i32::from(!failed.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(lines: &[&str]) -> BTreeSet<String> {
        lines.iter().map(|l| (*l).to_owned()).collect()
    }

    #[test]
    fn an_output_folder_too_deep_for_a_modules_link_is_refused() {
        assert_eq!(DEEPEST_BELOW_OUT.encode_utf16().count(), 141);
        assert_eq!(too_deep(&"x".repeat(118), true), 0, "the audits that passed");
        assert_eq!(too_deep(&"x".repeat(119), true), 1, "the audit whose project_check failed at its link");
        // Non-BMP characters occupy 2 UTF-16 code units on Windows.
        assert_eq!(too_deep(&format!("{}\u{1F600}", "x".repeat(117)), true), 1, "UTF-16 surrogate pair counts as 2");
        assert_eq!(too_deep(&"x".repeat(400), false), 0, "no such limit off Windows");
    }

    #[test]
    fn what_a_check_left_behind_is_named() {
        let a = set(&[" M x.rs", "changes to tracked files: aaaa"]);
        assert!(left_behind(Some(&a), Some(&a.clone())).is_empty(), "nothing new");
        let b = set(&[" M x.rs", " M y.rs", "changes to tracked files: bbbb"]);
        assert_eq!(left_behind(Some(&a), Some(&b)), [" M y.rs"], "a file changed for the first time is named");
        let (c, d) = (set(&["changes to tracked files: 0"]), set(&["?? new/file.txt", "changes to tracked files: 0"]));
        assert_eq!(left_behind(Some(&c), Some(&d)), ["?? new/file.txt"], "a file git does not track");
        let again = set(&[" M x.rs", "changes to tracked files: bbbb"]);
        assert_eq!(left_behind(Some(&a), Some(&again)), ["a file that was already changed was changed again (git diff HEAD)"]);
        assert!(left_behind(None, Some(&a)).is_empty() && left_behind(Some(&a), None).is_empty(), "git gave no answer");
        if let Some(state) = tree_state(&root()) {
            assert_eq!(state.iter().filter(|l| l.starts_with(CHANGES)).count(), 1, "{state:?}");
        }
    }

    #[test]
    fn every_check_is_native_rust_with_unique_ports() {
        let all = everything();
        assert!(!all.is_empty());
        assert_eq!(all, crate::native::CHECKS.iter().map(|c| c.name.to_owned()).collect::<Vec<_>>());
        let p = plan(&all, &all, 7720);
        assert_eq!(p.len(), all.len());
        let mut ports: Vec<u64> = p.iter().map(|r| r.port).collect();
        ports.dedup();
        assert_eq!(ports.len(), all.len());
        assert!(ports.windows(2).all(|w| w[1] == w[0] + SPAN), "{ports:?}");
        let one = &all[all.len() / 2];
        let alone = plan(&all, std::slice::from_ref(one), 7720);
        assert_eq!(alone, p.iter().filter(|r| r.name == *one).cloned().collect::<Vec<_>>());
    }

    #[test]
    fn parse_args_supports_help_and_absolutizes_out() {
        assert_eq!(parse_args(Args::new(vec!["--help".into()])), Ok(None));
        assert_eq!(parse_args(Args::new(vec!["-h".into()])), Ok(None));
        let cfg = parse_args(Args::new(vec![
            "--out".into(),
            "target/live-rel-test".into(),
            "--only".into(),
            "save_roundtrip_check".into(),
            "--no-build".into(),
        ]))
        .unwrap()
        .expect("not help");
        assert!(cfg.out.is_absolute(), "relative --out must be absolutized: {}", cfg.out.display());
        assert!(cfg.out.ends_with(Path::new("target").join("live-rel-test")));
        assert_eq!(cfg.only, vec!["save_roundtrip_check"]);
        assert!(cfg.no_build);
    }

    #[test]
    fn select_checks_rejects_unknown_only_names() {
        let all = everything();
        let valid = all[0].clone();
        assert_eq!(select_checks(&all, std::slice::from_ref(&valid), &[]).unwrap(), vec![valid.clone()]);

        let err = select_checks(&all, &["no_such_check_typo".to_owned()], &[]).unwrap_err();
        assert!(err.contains("no_such_check_typo"), "{err}");
        assert!(err.contains("--only"), "{err}");

        let mixed_err = select_checks(&all, &[valid, "bad_one".to_owned()], &[]).unwrap_err();
        assert!(mixed_err.contains("bad_one"), "{mixed_err}");
    }
}
