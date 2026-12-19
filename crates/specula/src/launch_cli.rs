//! The command line's words (docs/design/LAUNCH.md): what `specula projects`, `specula open`,
//! `specula list`, `specula tools` and `specula call` mean, read from the arguments. An argument
//! list that starts with a flag (or is empty) is the engine's own, as before.
//!
//! Reading only: this module decides what was asked and says what is wrong with it; the engine's
//! start-up code (`launch_run`) does it.

use specula_core::Json;
use std::path::PathBuf;

/// The longest tool name, and the largest arguments, a `call` takes from the command line.
pub const MAX_TOOL_CHARS: usize = 64;
pub const MAX_ARGS_BYTES: usize = 1024 * 1024;
pub const MAX_ROLE_CHARS: usize = 32;

/// Which project a word means.
#[derive(Clone, Debug, PartialEq)]
pub enum Which {
    /// The one last worked on (the first of the list).
    Last,
    /// By name, or by its folder.
    Word(String),
}

/// Which running engine a command speaks to.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    /// The only one running (several: the command says which there are).
    Any,
    Port(u16),
    /// The one that has this project open (by name or folder).
    Project(String),
}

/// What `specula run` was asked.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RunArgs {
    /// The project's name or folder (`None`: the folder the command is run in).
    pub which: Option<String>,
    pub ticks: Option<u64>,
    pub seed: Option<u64>,
    pub inputs: Vec<(u64, String)>,
    pub frame: Option<PathBuf>,
    pub size: Option<(u32, u32)>,
    /// After the script, steps are read from standard input (`--follow`).
    pub follow: bool,
    /// Ticks on the way at which the state is printed too (`--at 90,180,270`).
    pub at: Vec<u64>,
    /// The report's lines that are printed (`--keys ball,score`); empty: all.
    pub keys: Vec<String>,
    /// Names the command reads beside `keys` (a check's expectations): [`crate::script_run::Spec::also`].
    pub also: Vec<String>,
    /// Numbers the rules read with `Cx::param` (`--set grip=0.3`); one of them may have several
    /// values (`--set grip=0.2,0.4,0.6`): the run is played once for each.
    pub set: Vec<(String, Vec<f64>)>,
    /// `specula tune`: the parameter whose value is looked for, and the range (`--vary grip=0.1..1`).
    pub vary: Option<(String, f64, f64)>,
    /// `specula tune` and `specula find`: what must hold (`--until "screen==won"`).
    pub until: Option<crate::script_run::Until>,
    /// `specula tune`: most runs; `specula find`: most stretches tried.
    pub tries: Option<u64>,
    /// `specula find`: the inputs it may give (`--words left,right,up,down,none`).
    pub words: Vec<String>,
    /// `specula find`: the report's line that rises as the game goes well (`--rise score`).
    pub rise: Option<String>,
    /// `specula find`: how many ticks an input is held before the next is chosen (`--step 15`).
    pub step: Option<u64>,
    /// `specula find`: the report's lines that tell one situation from another (`--cells ball`).
    pub cells: Vec<String>,
    /// `specula find`: what the game is never to be in on the way (`--never "lives<3"`).
    pub never: Option<crate::script_run::Until>,
    /// `specula find`: the seconds the search takes at most (`--seconds 90`).
    pub seconds: Option<u64>,
    /// Every sound of the game written as a WAV file into this folder (`--sounds DIR`).
    pub sounds: Option<PathBuf>,
}

/// What `specula check` was asked.
#[derive(Clone, Debug, PartialEq)]
pub struct CheckArgs {
    /// The project's name or folder (`None`: the folder the command is run in).
    pub which: Option<String>,
    /// The checks file (`None`: the project's `checks/runs.json`).
    pub file: Option<PathBuf>,
    /// Only the check of this name.
    pub only: Option<String>,
}

/// What `specula export` was asked (M6 Part 8 / P9-D).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ExportArgs {
    /// Project name or folder (`None`: current working directory).
    pub which: Option<String>,
    /// Output bundle directory (`--out DIR`). Optional when `--check` / `--dry-run` is set.
    pub out: Option<PathBuf>,
    /// Base `.spak` archive to produce a delta `patch.spak` against (`--patch-against BASE.spak`).
    pub patch_against: Option<PathBuf>,
    /// Enable optional Steam support (`--steam [DLL_PATH]`).
    pub steam: bool,
    /// Optional Steamworks DLL (`steam_api64.dll`) to copy beside the exported executable.
    pub steam_dll: Option<PathBuf>,
    /// Validate licences & assets without writing output (`--check` or `--dry-run`).
    pub check: bool,
    /// Pre-built stripped executable to stage instead of invoking Cargo (`--hosted-bin PATH`).
    pub hosted_bin: Option<PathBuf>,
    /// Skip invoking Cargo to build the runtime/modules (`--skip-build`).
    pub skip_build: bool,
}

/// Subcommands of `specula token new | list | revoke` (docs/design/CLOUD_SWARMS.md).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TokenCmd {
    New { file: PathBuf, spec: crate::tokens::NewTokenSpec },
    List { file: PathBuf },
    Revoke { file: PathBuf, id: String },
}

/// Subcommands of `specula mod pack | check | list` (docs/design/MODS.md).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModCmd {
    Pack { dir: PathBuf, out: PathBuf },
    Check { spak: PathBuf },
    List { dir: Option<PathBuf>, no_mods: bool },
}

/// One command.
#[derive(Clone, Debug, PartialEq)]
pub enum Cli {
    /// The projects worked on, most recent first.
    Projects,
    /// The engines running on this machine.
    List,
    /// Asks a running engine to stop (it shuts down cleanly, as on Ctrl+C).
    Stop { target: Target },
    /// Makes a project folder and lists it.
    /// `bare`: only the folder, its assets folder and its marker (what a new project was before
    /// it built and played: docs/design/FIRST_HOUR.md, slice 7).
    New { name: String, parent: Option<PathBuf>, bare: bool },
    /// Opens a project in an engine (or finds the engine that has it open). `front`: its
    /// window opens in front and takes the keyboard (a person asked to see it); else behind
    /// the other windows, taking nothing from whoever is using the machine.
    Open { which: Which, front: bool, engine_args: Vec<String> },
    /// Takes a project off the list (its folder is not touched).
    Forget { which: String },
    /// Writes this engine's SDK into a project (`which`: its name or folder; `None`: the
    /// folder the command is run in), so that its modules build against the engine that runs
    /// them (docs/design/FIRST_HOUR.md).
    Sdk { which: Option<String> },
    /// Bundles a project into a stripped standalone release folder with `.spak` archives,
    /// `LICENSES.txt`, and `release.json` (hard licence enforcement, zero bypass).
    Export(ExportArgs),
    /// Per-agent bearer token management (`specula token new | list | revoke`).
    Token(TokenCmd),
    /// Opt-in mod packaging and diagnostics (`specula mod pack | check | list`).
    Mod(ModCmd),
    /// Headless multi-category AssetIR audit (`specula audit <asset> [--profile ...] [--md]`).
    Audit(crate::asset_cli::AuditCliArgs),
    /// Headless CPU diagnostic sight pass (`specula sight <asset> --pass <name> --out <dir>`).
    Sight(crate::asset_cli::SightCliArgs),
    /// Headless AssetIR format converter with round-trip gate (`specula export-ir ...`).
    ExportIr(crate::asset_cli::ExportIrCliArgs),
    /// Plays a project's game with no window, by a script of inputs, and prints how it stands
    /// (docs/design/FIRST_HOUR.md, "A headless run").
    Run(RunArgs),
    /// `specula tune`: the value of a parameter at which a condition begins to hold.
    Tune(RunArgs),
    /// `specula find`: a script of inputs that reaches a condition.
    Find(RunArgs),
    Check(CheckArgs),
    /// The tools a running engine lists.
    Tools { target: Target, filter: Option<String> },
    /// Calls one tool of a running engine.
    Call { target: Target, tool: String, args: CallArgs, as_name: Option<String>, role: Option<String> },
    Help,
}

/// A call's arguments: given on the command line, or in a file the command reads (`@FILE`).
#[derive(Clone, Debug, PartialEq)]
pub enum CallArgs {
    Given(Json),
    File(PathBuf),
}

/// A call's arguments from their text: one JSON object, at most [`MAX_ARGS_BYTES`].
pub fn call_args(text: &str) -> Result<Json, String> {
    if text.len() > MAX_ARGS_BYTES {
        return Err(format!("the arguments are {} bytes; at most {MAX_ARGS_BYTES}", text.len()));
    }
    let hint = "pass one object, quoted for your shell, like '{\"limit\": 5}', or put it in a file: specula call TOOL @args.json";
    let j = Json::parse(text).map_err(|e| format!("the arguments are not JSON ({e}): {hint}"))?;
    if !matches!(j, Json::Obj(_)) {
        return Err("the arguments must be one JSON object, like '{\"limit\": 5}'".to_owned());
    }
    Ok(j)
}

pub const HELP: &str = "\
specula                          the start screen: your projects, most recent first
specula projects                 the projects worked on (JSON), most recent first
specula open --last              open the project last worked on (or find the engine that has it open)
specula open NAME|FOLDER [--front] [-- engine flags]
                                 (its window opens behind the others; --front: in front)
specula play NAME|FOLDER|--last [--as-is] [-- engine flags]
                                 open a project to play it: its window in front, and the
                                 modules its game file names built and loaded as their owner
                                 or a granted lead last built them on this machine (--run).
                                 --as-is: whatever is on disk now, whoever wrote it
                                 (--run-as-is): say it only for code that is yours to run. A
                                 module is native code with your user's rights
specula run [NAME|FOLDER] --ticks N [--inputs T:WORD,T:WORD,... | --inputs @FILE] [--seed N]
            [--settings FOLDER] [--frame FILE.png [--size WxH]] [--follow]
            [--at T,T,...] [--keys NAME,NAME,...]
                                 play a project's game with no window, from its start, and
                                 print how it stands as one JSON object (the game file's
                                 \"report\", or everything). Its modules are built first, as
                                 they are on disk (as play --as-is: your code to run). An
                                 input is a word at a tick: up down left right enter escape,
                                 an action of a module (held until the next input; an axis
                                 with its value: throttle=0.5, move=1/0), words joined by +
                                 (held together), or none. A source (Key.Enter) presses the
                                 interface only. --seed: 1 when left out (a run is the same
                                 run every time). --settings: where this run's player
                                 settings are read and kept (none: kept nowhere). A module
                                 whose call failed is an error (which, at which tick), never
                                 a state, and what the modules logged is said beside it.
                                 --follow: after the script (--ticks may be left out), the
                                 state is printed and steps are read from standard input, a
                                 line each: TICKS, or TICKS WORD (10 up+shoot: the input,
                                 then ten ticks); the state is printed after each, and the
                                 run ends with the input: a player that reads the state and
                                 answers it plays a whole game in one run. --at 90,180,270:
                                 the state is printed at each of those ticks, a line each, in
                                 one run (--ticks may be left out: the run ends at the last;
                                 given further, the last state is one line more). --keys: only
                                 those lines of the report. A run ends after 30 minutes at
                                 most
                                 --sounds DIR: every sound of the game (assets/sounds/*.json)
                                 is also written as a WAV file there, NAME.wav.
                                 --set NAME=NUMBER: a number the rules read with cx.param
                                 (theirs unless given); NAME=N,N,N plays the run once for
                                 each value, a line each
specula tune [NAME|FOLDER] --ticks N --vary NAME=LOW..HIGH --until \"LINE OP VALUE\" [--tries N]
            [--inputs ...] [--seed N] [--set NAME=NUMBER] [--keys NAME,...]
                                 find the value of a number the rules read (cx.param) at which
                                 a condition over the report's lines begins to hold at the
                                 run's end (score>=30, ball.x>1, screen==won; several joined
                                 by &&): the range is halved, each try a whole run printed as
                                 a line, and the last line says where it holds and where not.
                                 The condition must hold at one end of the range and not at
                                 the other
specula find [NAME|FOLDER] --ticks N --until \"LINE OP VALUE\" --words W,W,... [--rise LINE]
            [--cells LINE,...] [--never \"LINE OP VALUE\"] [--step N] [--tries N] [--seconds N]
            [--inputs ...] [--seed N] [--set NAME=NUMBER]
                                 find a script of inputs that reaches a condition, for a
                                 check that says there is one: after --inputs (how the game
                                 is entered: 0:enter) the engine tries the --words, each
                                 held --step ticks (15), going back to situations it has
                                 reached and on from them, at most --ticks long. --rise: the
                                 line that grows as the game goes well (score). --cells: the
                                 lines that say where the game is (score,ball). --never: what
                                 must not happen on the way (lives<3). It ends after
                                 --seconds (90) with the best it came to. It answers
                                 {found, inputs, ticks, state}: the script is played again
                                 from the start before it is answered, and specula run with
                                 those --inputs and --ticks gives that state
specula check [NAME|FOLDER] [--only NAME] [--file FILE]
                                 play every run the project's checks/runs.json lists, each as
                                 `run` plays one (ticks, inputs, seed, a settings folder by
                                 name that checks share, a frame), and hold each state
                                 against the check's \"expect\": a line a check, ok or what
                                 differs with the state, then a line that counts them. Exit
                                 code 1 when one did not hold. A check with no \"expect\"
                                 prints its state: many runs read in one command. A check's
                                 settings are the folder it names (the command's own, gone
                                 with it) or none, never --settings' (which only says where
                                 the list of projects is); its frame is a PNG below the
                                 project's checks folder. --only: that check alone
specula new NAME [--in FOLDER] [--bare]
                                 make a project that builds and plays (a game file, screens,
                                 words, a module, the SDK, notes) and list it; --bare: only
                                 the folder, its assets folder and its marker
specula forget NAME|FOLDER       take a project off the list (its folder stays)
specula sdk [NAME|FOLDER]        write this engine's SDK into a project (no word: the folder
                                 you are in), so its modules build against this engine
specula export [NAME|FOLDER] --out DIR [--patch-against BASE.spak] [--steam [DLL_PATH]]
               [--check | --dry-run] [--hosted-bin PATH] [--skip-build]
                                 bundle a project into a stripped standalone release folder
                                 (base.spak or delta patch.spak, LICENSES.txt, release.json,
                                 stripped runtime and verified modules; hard-refuses export on
                                 any missing or invalid licence with zero bypass)
specula list                     the engines running on this machine (JSON)
specula stop [--port N | --project NAME]
                                 ask a running engine to stop (it saves and shuts down cleanly)
specula tools [FILTER] [--port N | --project NAME]
                                 (no FILTER: every tool's name, by family; a tool's name:
                                 what it does and the arguments it takes; a word: the
                                 tools that match, and what each does)
specula call TOOL ['{json}' | @FILE] [--port N | --project NAME] [--as NAME [--role ROLE]]
                                 (@FILE: the arguments, one JSON object, read from that file;
                                 --role: the role NAME says, such as lead when the engine was
                                 started with --lead NAME)
specula token new --tokens FILE --name NAME [--role agent|reviewer|lead|owner]
                  [--tools FAM,...] [--cap native|window|source|disk]...
                  [--world-scope PREFIX]... [--expires-days N] [--rate-calls N]
                  [--max-in-flight N] [--rate-bytes N] [--rate-captures N]
                  [--rate-writes N] [--disk-quota-mb N] [--max-sessions N]
                                 issue a new bearer token (prints raw secret once, stores SHA-256 hash only)
specula token list --tokens FILE
                                 list tokens in FILE without exposing secrets or hashes
specula token revoke --tokens FILE --id ID
                                 revoke token ID atomically in FILE
specula mod pack DIR --out FILE.spak
                                 package a validated specula.mod.v1 folder into a deterministic .spak archive
specula mod check FILE.spak
                                 validate a mod archive's manifest, data assets and WASM sandbox ABI
specula mod list [DIR] [--no-mods]
                                 list active, quarantined and conflicting opt-in mods under DIR/mods/
specula audit ASSET [--profile universal|printable|starfield_ce2] [--md]
                                 headless AssetIR audit returning compact JSON or Markdown
specula sight ASSET --pass turnaround|region_id|pose_strain|silhouette_diff|xray_clearance|symmetry_diff|topo_texel|socket_sweep|distance_strip
              --out DIR [--size 512] [--target ASSET]
                                 headless CPU diagnostic render writing deterministic PNG + metrics JSON
specula export-ir ASSET --format glb|gltf|obj|stl_bin|stl_ascii|usda --out PATH [--emit-manifest]
                                 convert via AssetIR, run round-trip audit gate, write output + optional manifest
specula --help                   the engine's own flags (--style FILE: path to style.json palette file; style.toml holds studio rules)";

/// Rejects passing a `.toml` studio rules file to `--style FILE`, which expects a `style.json`
/// palette/materials file.
pub(crate) fn validate_style_flag(path: &std::path::Path) -> Result<(), String> {
    if path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("toml")) {
        return Err(format!(
            "'--style' expects a style.json palette file, not a .toml file ('{}'); style.toml holds studio rules and is auto-discovered beside recipes (pass --style path/to/style.json or omit --style)",
            path.display()
        ));
    }
    Ok(())
}

fn validate_engine_style_args(engine_args: &[String]) -> Result<(), String> {
    for (idx, flag) in engine_args.iter().enumerate() {
        if flag == "--style" {
            if let Some(val) = engine_args.get(idx + 1) {
                validate_style_flag(std::path::Path::new(val))?;
            }
        }
    }
    Ok(())
}

const WORDS: [&str; 19] = ["projects", "open", "play", "run", "check", "new", "forget", "sdk", "export", "token", "mod", "audit", "sight", "export-ir", "list", "stop", "tools", "call", "help"];

/// The flags a command takes after its own words: `--port N`, `--project NAME`, `--as NAME`,
/// `--in FOLDER`, `--last`. Returns what is left (the command's own words, in order).
struct Flags {
    front: bool,
    port: Option<u16>,
    project: Option<String>,
    as_name: Option<String>,
    role: Option<String>,
    parent: Option<PathBuf>,
    last: bool,
    bare: bool,
    with_sdk: bool,
    as_is: bool,
    rest: Vec<String>,
}

fn flags(words: &[String], allowed: &[&str]) -> Result<Flags, String> {
    let mut f = Flags { front: false, port: None, project: None, as_name: None, role: None, parent: None, last: false, bare: false, with_sdk: false, as_is: false, rest: Vec::new() };
    let mut i = 0;
    while i < words.len() {
        let w = words[i].as_str();
        if !w.starts_with("--") {
            f.rest.push(w.to_owned());
            i += 1;
            continue;
        }
        if !allowed.contains(&w) {
            return Err(format!("'{w}' is not a flag of this command (it takes: {})", if allowed.is_empty() { "none".to_owned() } else { allowed.join(", ") }));
        }
        if w == "--as-is" {
            f.as_is = true;
            i += 1;
            continue;
        }
        if w == "--bare" {
            f.bare = true;
            i += 1;
            continue;
        }
        if w == "--with-sdk" {
            f.with_sdk = true;
            i += 1;
            continue;
        }
        if w == "--last" || w == "--front" {
            if w == "--last" {
                f.last = true;
            } else {
                f.front = true;
            }
            i += 1;
            continue;
        }
        let value = words.get(i + 1).filter(|v| !v.starts_with("--")).ok_or_else(|| format!("'{w}' needs a value"))?.clone();
        match w {
            "--port" => f.port = Some(value.parse::<u16>().ok().filter(|p| *p != 0).ok_or_else(|| format!("'--port' is a port number, 1..65535 (got '{value}')"))?),
            "--project" => f.project = Some(value),
            "--as" => {
                // (An agent's name, as agent_hello takes it: plain ASCII, short.)
                if value.is_empty() || value.len() > 64 || !value.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.')) {
                    return Err(format!("'--as' is an agent's name: 1..64 of A-Z a-z 0-9 _ - . (got '{value}')"));
                }
                f.as_name = Some(value);
            }
            "--role" => {
                // (A role, as agent_hello takes it: a short word.)
                if value.is_empty() || value.len() > MAX_ROLE_CHARS || !value.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')) {
                    return Err(format!("'--role' is a role's word, like lead or builder: 1..{MAX_ROLE_CHARS} of A-Z a-z 0-9 _ - (got '{value}')"));
                }
                f.role = Some(value);
            }
            "--in" => f.parent = Some(PathBuf::from(value)),
            _ => unreachable!("allowed lists only these"),
        }
        i += 2;
    }
    if f.port.is_some() && f.project.is_some() {
        return Err("give '--port' or '--project', not both".to_owned());
    }
    Ok(f)
}

fn target(f: &Flags) -> Target {
    match (&f.port, &f.project) {
        (Some(p), _) => Target::Port(*p),
        (None, Some(n)) => Target::Project(n.clone()),
        (None, None) => Target::Any,
    }
}

/// Takes a command's `--settings FOLDER` out of its arguments (anywhere before a `--`): the
/// per-user folder the command reads the project list and the running engines from, as the
/// engine's own `--settings` names where it keeps them. `off` is the engine's word for "keep
/// nothing": a command has nothing to read then, so it is refused here.
pub fn take_settings(args: &[String]) -> Result<(Vec<String>, Option<PathBuf>), String> {
    let end = args.iter().position(|a| a == "--").unwrap_or(args.len());
    let Some(at) = args[..end].iter().position(|a| a == "--settings") else { return Ok((args.to_vec(), None)) };
    let value = args[..end].get(at + 1).filter(|v| !v.starts_with("--")).ok_or("'--settings' needs a folder")?;
    if value == "off" {
        return Err("'--settings off' keeps no project list and no running engines' files, so a command has nothing to read: give the folder, or leave the flag out".to_owned());
    }
    let mut rest = args.to_vec();
    rest.drain(at..at + 2);
    Ok((rest, Some(PathBuf::from(value))))
}

/// Reads the arguments after the executable's name. `Ok(None)`: they are the engine's own (no
/// arguments, or the first is a flag). An unknown first word is an error that lists the words.
pub fn parse(args: &[String]) -> Result<Option<Cli>, String> {
    let Some(first) = args.first() else { return Ok(None) };
    if first.starts_with('-') {
        return Ok(None);
    }
    let rest = &args[1..];
    let exactly = |f: &Flags, n: usize, what: &str| if f.rest.len() == n { Ok(()) } else { Err(format!("'specula {first}' takes {what} (got {} word(s))", f.rest.len())) };
    let cli = match first.as_str() {
        "projects" => {
            exactly(&flags(rest, &[])?, 0, "no words")?;
            Cli::Projects
        }
        "list" => {
            exactly(&flags(rest, &[])?, 0, "no words")?;
            Cli::List
        }
        "help" => Cli::Help,
        "stop" => {
            let f = flags(rest, &["--port", "--project"])?;
            exactly(&f, 0, "no words: --port N or --project NAME says which engine")?;
            Cli::Stop { target: target(&f) }
        }
        "new" => {
            let f = flags(rest, &["--in", "--bare", "--with-sdk"])?;
            exactly(&f, 1, "one word: the new project's name")?;
            if f.bare && f.with_sdk {
                return Err("give '--bare' or '--with-sdk', not both (a new project includes the SDK by default; use 'specula sdk FOLDER' on a bare project)".to_owned());
            }
            if !crate::launch_list::valid_name(&f.rest[0]) {
                return Err(format!("'{}' is not a project name: 1..{} characters, none of / \\ : * ? \" < > |", f.rest[0], crate::launch_list::MAX_NAME_CHARS));
            }
            Cli::New { name: f.rest[0].clone(), parent: f.parent, bare: f.bare }
        }
        "forget" => {
            let f = flags(rest, &[])?;
            exactly(&f, 1, "one word: the project's name or folder")?;
            Cli::Forget { which: f.rest[0].clone() }
        }
        // A headless run of a project's game by a script of inputs (docs/design/FIRST_HOUR.md).
        command @ ("run" | "tune" | "find") => {
            let mut run = RunArgs::default();
            let mut i = 0;
            while i < rest.len() {
                let w = rest[i].as_str();
                if !w.starts_with("--") {
                    if run.which.replace(w.to_owned()).is_some() {
                        return Err("'specula run' takes one project: its name or its folder (none: the folder you are in)".to_owned());
                    }
                    i += 1;
                    continue;
                }
                if w == "--follow" {
                    run.follow = true;
                    i += 1;
                    continue;
                }
                const TAKES: [&str; 18] = ["--ticks", "--seed", "--inputs", "--frame", "--size", "--at", "--keys", "--set", "--vary", "--until", "--tries", "--words", "--rise", "--step", "--cells", "--never", "--seconds", "--sounds"];
                if !TAKES.contains(&w) {
                    return Err(format!("'{w}' is not a flag of this command (it takes: {}, --follow, --settings)", TAKES.join(", ")));
                }
                let value = rest.get(i + 1).ok_or_else(|| format!("'{w}' needs a value"))?.as_str();
                match w {
                    "--ticks" => run.ticks = Some(value.parse::<u64>().ok().filter(|t| *t <= crate::script_run::MAX_TICKS).ok_or_else(|| format!("'--ticks' is a whole number up to {} (got '{value}')", crate::script_run::MAX_TICKS))?),
                    "--seed" => run.seed = Some(value.parse::<u64>().ok().filter(|s| *s <= crate::script_run::MAX_SEED).ok_or_else(|| format!("'--seed' is a whole number up to {} (got '{value}')", crate::script_run::MAX_SEED))?),
                    "--inputs" => {
                        // (`@FILE`: the script in a file, an input a line or with commas.)
                        let text = match value.strip_prefix('@') {
                            Some(file) => std::fs::read_to_string(file).map_err(|e| format!("'--inputs @{file}': {e}"))?,
                            None => value.to_owned(),
                        };
                        run.inputs = crate::script_run::parse_inputs(&text).map_err(|e| format!("'--inputs': {e}"))?;
                    }
                    "--frame" => run.frame = Some(PathBuf::from(value)),
                    "--at" => {
                        run.at = value.split(',').map(|t| t.trim().parse::<u64>().ok()).collect::<Option<Vec<u64>>>().ok_or_else(|| format!("'--at' is ticks with commas: 90,180,270 (got '{value}')"))?;
                        crate::script_run::check_at(&run.at).map_err(|e| format!("'--at': {e}"))?;
                    }
                    "--set" => {
                        let (name, values) = value.split_once('=').ok_or_else(|| format!("'--set' is NAME=NUMBER, or NAME=N,N,N for a run each (got '{value}')"))?;
                        let values = values.split(',').map(|v| v.trim().parse::<f64>().ok().filter(|v| v.is_finite())).collect::<Option<Vec<f64>>>().filter(|v| !v.is_empty() && v.len() <= crate::script_run::MAX_SWEEP).ok_or_else(|| format!("'--set {name}': 1 to {} numbers with commas (got '{values}')", crate::script_run::MAX_SWEEP))?;
                        run.set.push((name.trim().to_owned(), values));
                    }
                    "--vary" => {
                        let parsed = value.split_once('=').and_then(|(name, range)| {
                            let (lo, hi) = range.split_once("..")?;
                            Some((name.trim().to_owned(), lo.trim().parse::<f64>().ok().filter(|v| v.is_finite())?, hi.trim().parse::<f64>().ok().filter(|v| v.is_finite())?))
                        });
                        run.vary = Some(parsed.filter(|(_, lo, hi)| lo < hi).ok_or_else(|| format!("'--vary' is NAME=LOW..HIGH (grip=0.1..1), the low below the high (got '{value}')"))?);
                    }
                    "--until" => run.until = Some(crate::script_run::Until::parse(value).map_err(|e| format!("'--until': {e}"))?),
                    "--tries" => run.tries = Some(value.parse::<u64>().ok().filter(|t| (1..=crate::script_run::MAX_TRIES).contains(t)).ok_or_else(|| format!("'--tries' is a whole number from 1 to {} (got '{value}')", crate::script_run::MAX_TRIES))?),
                    "--words" => {
                        run.words = value.split(',').map(|w| w.trim().to_owned()).collect();
                        crate::script_run::check_inputs(&run.words.iter().map(|w| (0, w.clone())).collect::<Vec<_>>()).map_err(|e| format!("'--words': {e}"))?;
                    }
                    "--rise" => run.rise = Some(value.to_owned()),
                    "--seconds" => run.seconds = Some(value.parse::<u64>().ok().filter(|s| (1..=crate::script_run::MAX_FIND_SECONDS).contains(s)).ok_or_else(|| format!("'--seconds' is a whole number from 1 to {} (got '{value}')", crate::script_run::MAX_FIND_SECONDS))?),
                    "--sounds" => run.sounds = Some(PathBuf::from(value)),
                    "--never" => run.never = Some(crate::script_run::Until::parse(value).map_err(|e| format!("'--never': {e}"))?),
                    "--step" => run.step = Some(value.parse::<u64>().ok().filter(|s| (1..=3600).contains(s)).ok_or_else(|| format!("'--step' is a number of ticks from 1 to 3600 (got '{value}')"))?),
                    "--cells" => {
                        run.cells = value.split(',').map(|k| k.trim().to_owned()).collect();
                        crate::script_run::check_keys(&run.cells).map_err(|e| format!("'--cells': {e}"))?;
                    }
                    "--keys" => {
                        run.keys = value.split(',').map(|k| k.trim().to_owned()).collect();
                        crate::script_run::check_keys(&run.keys).map_err(|e| format!("'--keys': {e}"))?;
                    }
                    _ => {
                        let side = |s: &str| s.parse::<u32>().ok().filter(|n| crate::script_run::FRAME_SIDE.contains(n));
                        run.size = Some(value.split_once(['x', 'X']).and_then(|(w, h)| Some((side(w)?, side(h)?))).ok_or_else(|| format!("'--size' is WIDTHxHEIGHT, each 64 to 2048 (got '{value}')"))?);
                    }
                }
                i += 2;
            }
            // (A run that names ticks on the way plays to the last of them, unless told further.)
            if run.follow && !run.at.is_empty() {
                return Err("'--at' and '--follow' are two ways to read a run on its way: give one".to_owned());
            }
            if let (None, Some(last)) = (run.ticks, run.at.last()) {
                run.ticks = Some(*last);
            }
            if let (Some(ticks), Some(last)) = (run.ticks, run.at.last()) {
                if *last > ticks {
                    return Err(format!("'--at': tick {last} is after the run's last tick ({ticks})"));
                }
            }
            // (A followed run's ticks are its steps': the script before them may be none.)
            if run.follow && run.ticks.is_none() {
                run.ticks = Some(run.inputs.last().map_or(0, |(at, _)| *at));
            }
            if run.ticks.is_none() {
                return Err(match command {
                    "find" => "'specula find' needs --ticks N: the most ticks a script it finds may be long".to_owned(),
                    "tune" => "'specula tune' needs --ticks N: how many ticks each run it tries plays".to_owned(),
                    _ => "'specula run' needs --ticks N: how many ticks to play (0: only the start), or --at T,T,...: the ticks to print the state at, or --follow: steps read from standard input".to_owned(),
                });
            }
            if let Some(ticks) = run.ticks {
                crate::script_run::check_span(&run.inputs, ticks).map_err(|e| format!("'--inputs': {e}"))?;
            }
            if run.size.is_some() && run.frame.is_none() {
                return Err("'--size' is a frame's: give --frame FILE.png with it".to_owned());
            }
            // The parameters as one run takes them, and what each command asks beyond a run.
            let first: Vec<(String, f64)> = run.set.iter().map(|(name, values)| (name.clone(), values[0])).chain(run.vary.iter().map(|(name, lo, _)| (name.clone(), *lo))).collect();
            crate::script_run::check_set(&first).map_err(|e| format!("'--set': {e}"))?;
            if run.set.iter().filter(|(_, values)| values.len() > 1).count() > 1 {
                return Err("'--set': one parameter may have several values (a run each); the others have one".to_owned());
            }
            let swept = run.set.iter().any(|(_, values)| values.len() > 1);
            let only = |given: bool, flag: &str, of: &str| if given { Err(format!("'{flag}' belongs to 'specula {of}'")) } else { Ok(()) };
            let finds = !run.words.is_empty() || run.rise.is_some() || run.step.is_some() || !run.cells.is_empty() || run.never.is_some() || run.seconds.is_some();
            if command != "run" && run.sounds.is_some() {
                return Err("'--sounds' belongs to 'specula run'".to_owned());
            }
            match command {
                "run" => {
                    only(run.vary.is_some(), "--vary", "tune")?;
                    only(run.until.is_some() || run.tries.is_some(), "--until and --tries", "tune' and 'specula find")?;
                    only(finds, "--words, --rise, --step and --cells", "find")?;
                    if swept && (run.follow || run.frame.is_some()) {
                        return Err("a run for each value of '--set' takes no --follow and no --frame: a run of one value does".to_owned());
                    }
                    Cli::Run(run)
                }
                "tune" => {
                    only(finds, "--words, --rise, --step and --cells", "find")?;
                    if run.vary.is_none() || run.until.is_none() {
                        return Err("'specula tune' needs --vary NAME=LOW..HIGH (a number the rules read with cx.param, and the range to look in) and --until \"LINE OP VALUE\" (what must hold at the run's end)".to_owned());
                    }
                    if swept || run.follow || run.frame.is_some() || !run.at.is_empty() {
                        return Err("'specula tune' plays a whole run for each value it tries: it takes no --at, --follow or --frame, and one value for each --set".to_owned());
                    }
                    Cli::Tune(run)
                }
                _ => {
                    only(run.vary.is_some(), "--vary", "tune")?;
                    if run.until.is_none() || run.words.is_empty() {
                        return Err("'specula find' needs --until \"LINE OP VALUE\" (what the script must reach) and --words W,W,... (the inputs it may give: right,left,up,down,none)".to_owned());
                    }
                    if swept || run.follow || !run.at.is_empty() {
                        return Err("'specula find' takes no --at and no --follow, and one value for each --set".to_owned());
                    }
                    Cli::Find(run)
                }
            }
        }
        // A project's own checks: runs of its game and what each must print.
        "check" => {
            let mut check = CheckArgs { which: None, file: None, only: None };
            let mut i = 0;
            while i < rest.len() {
                let w = rest[i].as_str();
                if !w.starts_with("--") {
                    if check.which.replace(w.to_owned()).is_some() {
                        return Err("'specula check' takes one project: its name or its folder (none: the folder you are in)".to_owned());
                    }
                    i += 1;
                    continue;
                }
                let value = match w {
                    "--only" | "--file" => rest.get(i + 1).ok_or_else(|| format!("'{w}' needs a value"))?.clone(),
                    _ => return Err(format!("'{w}' is not a flag of this command (it takes: --only NAME, --file FILE, --settings FOLDER)")),
                };
                match w {
                    "--only" => check.only = Some(value),
                    _ => check.file = Some(PathBuf::from(value)),
                }
                i += 2;
            }
            Cli::Check(check)
        }
        "sdk" => {
            let f = flags(rest, &[])?;
            if f.rest.len() > 1 {
                return Err("'specula sdk' takes at most one word: the project's name or folder (none: the folder you are in)".to_owned());
            }
            Cli::Sdk { which: f.rest.first().cloned() }
        }
        "export" => {
            let mut exp = ExportArgs::default();
            let mut i = 0;
            while i < rest.len() {
                let w = rest[i].as_str();
                if let Some(dll) = w.strip_prefix("--steam=") {
                    if dll.is_empty() {
                        return Err("'--steam=' needs a DLL path".to_owned());
                    }
                    exp.steam = true;
                    exp.steam_dll = Some(PathBuf::from(dll));
                    i += 1;
                    continue;
                }
                if !w.starts_with("--") {
                    if exp.which.replace(w.to_owned()).is_some() {
                        return Err("'specula export' takes at most one project: its name or folder (none: the folder you are in)".to_owned());
                    }
                    i += 1;
                    continue;
                }
                match w {
                    "--check" | "--dry-run" => {
                        exp.check = true;
                        i += 1;
                    }
                    "--skip-build" => {
                        exp.skip_build = true;
                        i += 1;
                    }
                    "--steam" => {
                        exp.steam = true;
                        if let Some(next) = rest.get(i + 1).filter(|v| !v.starts_with("--")) {
                            let lower = next.to_ascii_lowercase();
                            let looks_like_dll = lower.ends_with(".dll") || lower.ends_with(".so") || lower.ends_with(".dylib") || lower.contains("steam_api");
                            if exp.which.is_some() || looks_like_dll {
                                exp.steam_dll = Some(PathBuf::from(next));
                                i += 2;
                                continue;
                            }
                        }
                        i += 1;
                    }
                    "--out" | "--patch-against" | "--hosted-bin" => {
                        let val = rest.get(i + 1).filter(|v| !v.starts_with("--")).ok_or_else(|| format!("'{w}' needs a path"))?;
                        match w {
                            "--out" => exp.out = Some(PathBuf::from(val)),
                            "--patch-against" => exp.patch_against = Some(PathBuf::from(val)),
                            _ => exp.hosted_bin = Some(PathBuf::from(val)),
                        }
                        i += 2;
                    }
                    _ => {
                        return Err(format!("'{w}' is not a flag of 'specula export' (takes: --out DIR, --patch-against BASE.spak, --steam [DLL_PATH], --check, --dry-run, --hosted-bin PATH, --skip-build, --settings FOLDER)"));
                    }
                }
            }
            if exp.out.is_none() && !exp.check {
                return Err("'specula export' needs --out DIR (or --check / --dry-run to validate without writing)".to_owned());
            }
            Cli::Export(exp)
        }
        "token" => Cli::Token(parse_token_cmd(rest)?),
        "mod" => Cli::Mod(parse_mod_cmd(rest)?),
        "audit" => Cli::Audit(crate::asset_cli::parse_audit_args(rest)?),
        "sight" => Cli::Sight(crate::asset_cli::parse_sight_args(rest)?),
        "export-ir" => Cli::ExportIr(crate::asset_cli::parse_export_ir_args(rest)?),
        "open" => {
            // Everything after `--` is the engine's (`specula open crypt -- --headless`).
            let split = rest.iter().position(|w| w == "--").unwrap_or(rest.len());
            let engine_args: Vec<String> = rest.get(split + 1..).unwrap_or(&[]).to_vec();
            if let Some(bad) = engine_args.iter().find(|a| matches!(a.as_str(), "--project" | "--settings")) {
                return Err(format!("'{bad}' is set by 'specula open' itself: leave it out"));
            }
            validate_engine_style_args(&engine_args)?;
            let f = flags(&rest[..split], &["--last", "--front"])?;
            let which = match (f.last, f.rest.len()) {
                (true, 0) => Which::Last,
                (false, 1) => Which::Word(f.rest[0].clone()),
                (false, 0) => return Err("'specula open' needs a project: its name, its folder, or --last (the one last worked on; 'specula projects' lists them)".to_owned()),
                _ => return Err("'specula open' takes one project: a name or a folder, or --last".to_owned()),
            };
            Cli::Open { which, front: f.front, engine_args }
        }
        // `open`, in front, with the project's code run: the operator's word that the modules
        // its game file names are theirs to run (docs/design/MODULES.md).
        "play" => {
            let split = rest.iter().position(|w| w == "--").unwrap_or(rest.len());
            let mut engine_args: Vec<String> = rest.get(split + 1..).unwrap_or(&[]).to_vec();
            if let Some(bad) = engine_args.iter().find(|a| matches!(a.as_str(), "--project" | "--settings")) {
                return Err(format!("'{bad}' is set by 'specula play' itself: leave it out"));
            }
            validate_engine_style_args(&engine_args)?;
            let f = flags(&rest[..split], &["--last", "--as-is"])?;
            let which = match (f.last, f.rest.len()) {
                (true, 0) => Which::Last,
                (false, 1) => Which::Word(f.rest[0].clone()),
                (false, 0) => return Err("'specula play' needs a project: its name, its folder, or --last (the one last worked on; 'specula projects' lists them)".to_owned()),
                _ => return Err("'specula play' takes one project: a name or a folder, or --last".to_owned()),
            };
            // `--as-is`: what is on disk now, whoever built it last; otherwise only what an owner
            // or a granted lead last built on this machine (crate::approved).
            let flag = if f.as_is { "--run-as-is" } else { "--run" };
            if !engine_args.iter().any(|a| a == "--run" || a == "--run-as-is") {
                engine_args.push(flag.to_owned());
            }
            Cli::Open { which, front: true, engine_args }
        }
        "tools" => {
            let f = flags(rest, &["--port", "--project"])?;
            if f.rest.len() > 1 {
                return Err("'specula tools' takes at most one word: a filter".to_owned());
            }
            Cli::Tools { target: target(&f), filter: f.rest.first().cloned() }
        }
        "call" => {
            let f = flags(rest, &["--port", "--project", "--as", "--role"])?;
            if f.role.is_some() && f.as_name.is_none() {
                return Err("'--role' says the role of a named agent: give its name too (--as NAME --role lead)".to_owned());
            }
            let Some(tool) = f.rest.first() else { return Err("'specula call' needs a tool's name ('specula tools' lists them)".to_owned()) };
            if tool.is_empty() || tool.len() > MAX_TOOL_CHARS || !tool.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-') {
                return Err(format!("'{tool}' is not a tool's name (A-Z a-z 0-9 _ -, at most {MAX_TOOL_CHARS})"));
            }
            // (`--as` says agent_hello for the command, with `--role` in it: calling agent_hello
            // itself under `--as` dropped both without a word. Review R1 of m5-leverage.)
            if tool == "agent_hello" && f.as_name.is_some() {
                return Err("'--as NAME' says agent_hello for you (with --role ROLE in it): call another tool with it, or call agent_hello without --as and give 'name' and 'role' in its arguments".to_owned());
            }
            let args = match f.rest.len() {
                1 => CallArgs::Given(Json::Obj(Vec::new())),
                2 => match f.rest[1].strip_prefix('@') {
                    // (No JSON begins with '@'. The file is read when the command runs.)
                    Some("") => return Err("'@' needs a file's name: specula call TOOL @args.json".to_owned()),
                    Some(file) => CallArgs::File(PathBuf::from(file)),
                    None => CallArgs::Given(call_args(&f.rest[1])?),
                },
                _ => return Err("'specula call' takes a tool's name and at most one JSON object (quote it for your shell, or put it in a file: @args.json)".to_owned()),
            };
            Cli::Call { target: target(&f), tool: tool.clone(), args, as_name: f.as_name, role: f.role }
        }
        other => return Err(format!("'{other}' is not a command (the commands: {}; flags start the engine: specula --help)", WORDS.join(", "))),
    };
    Ok(Some(cli))
}

fn parse_token_cmd(rest: &[String]) -> Result<TokenCmd, String> {
    let Some(sub) = rest.first().map(String::as_str) else {
        return Err("'specula token' needs a subcommand: new, list, or revoke".to_owned());
    };
    let tail = &rest[1..];
    match sub {
        "new" => {
            let mut file: Option<PathBuf> = None;
            let mut spec = crate::tokens::NewTokenSpec::default();
            let mut i = 0;
            while i < tail.len() {
                let w = tail[i].as_str();
                let val = tail
                    .get(i + 1)
                    .filter(|v| !v.starts_with("--"))
                    .ok_or_else(|| format!("'{w}' needs a value"))?;
                match w {
                    "--tokens" => file = Some(PathBuf::from(val)),
                    "--name" => spec.name = val.clone(),
                    "--role" => spec.role = crate::tokens::normalize_role(val)?,
                    "--tools" => {
                        let list = spec.tools.get_or_insert_with(Vec::new);
                        for part in val.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                            crate::toolscope::validate_token_tool_entry(part)?;
                            list.push(part.to_owned());
                        }
                    }
                    "--cap" => {
                        for cap in val.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                            match cap {
                                "native" => spec.capabilities.native = true,
                                "window" => spec.capabilities.window = true,
                                "source" => spec.capabilities.source = true,
                                "disk" => spec.capabilities.disk = true,
                                other => return Err(format!("unknown capability '{other}' (expected native, window, source, or disk)")),
                            }
                        }
                    }
                    "--world-scope" => {
                        for scope in val.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                            spec.world_scopes.push(scope.to_owned());
                        }
                    }
                    "--expires-days" => {
                        let d = val.parse::<u32>().map_err(|_| format!("'--expires-days' must be a whole number 1..={} (got '{val}')", crate::tokens::MAX_EXPIRES_DAYS))?;
                        if d == 0 || d > crate::tokens::MAX_EXPIRES_DAYS {
                            return Err(format!("'--expires-days' must be 1..={} (got {d})", crate::tokens::MAX_EXPIRES_DAYS));
                        }
                        spec.expires_days = d;
                    }
                    "--rate-calls" => {
                        spec.rate.calls_per_sec = val.parse::<u32>().map_err(|_| format!("'--rate-calls' must be a whole number (got '{val}')"))?;
                    }
                    "--max-in-flight" => {
                        spec.rate.max_in_flight = val.parse::<u32>().map_err(|_| format!("'--max-in-flight' must be a whole number (got '{val}')"))?;
                    }
                    "--rate-bytes" => {
                        spec.rate.bytes_per_min = val.parse::<u64>().map_err(|_| format!("'--rate-bytes' must be a whole number (got '{val}')"))?;
                    }
                    "--rate-captures" => {
                        spec.rate.captures_per_min = val.parse::<u32>().map_err(|_| format!("'--rate-captures' must be a whole number (got '{val}')"))?;
                    }
                    "--rate-writes" => {
                        spec.rate.write_ops_per_min = val.parse::<u32>().map_err(|_| format!("'--rate-writes' must be a whole number (got '{val}')"))?;
                    }
                    "--disk-quota-mb" => {
                        spec.rate.disk_quota_mb = val.parse::<u64>().map_err(|_| format!("'--disk-quota-mb' must be a whole number (got '{val}')"))?;
                    }
                    "--max-sessions" => {
                        let n = val.parse::<usize>().map_err(|_| format!("'--max-sessions' must be a whole number >= 1 (got '{val}')"))?;
                        if n == 0 {
                            return Err("'--max-sessions' must be at least 1".to_owned());
                        }
                        spec.max_sessions = n;
                    }
                    other => {
                        return Err(format!(
                            "'{other}' is not a flag of 'specula token new' (takes: --tokens FILE, --name NAME, --role ROLE, --tools FAM,..., --cap native|window|source|disk, --world-scope PREFIX, --expires-days N, --rate-calls N, --max-in-flight N, --rate-bytes N, --rate-captures N, --rate-writes N, --disk-quota-mb N, --max-sessions N)"
                        ));
                    }
                }
                i += 2;
            }
            let file = file.ok_or_else(|| "'specula token new' requires --tokens FILE".to_owned())?;
            if spec.name.is_empty() {
                return Err("'specula token new' requires --name NAME".to_owned());
            }
            Ok(TokenCmd::New { file, spec })
        }
        "list" => {
            let mut file: Option<PathBuf> = None;
            let mut i = 0;
            while i < tail.len() {
                let w = tail[i].as_str();
                if w == "--tokens" {
                    let val = tail.get(i + 1).filter(|v| !v.starts_with("--")).ok_or("'--tokens' needs a file path")?;
                    file = Some(PathBuf::from(val));
                    i += 2;
                } else {
                    return Err(format!("'{w}' is not a flag of 'specula token list' (takes: --tokens FILE)"));
                }
            }
            let file = file.ok_or_else(|| "'specula token list' requires --tokens FILE".to_owned())?;
            Ok(TokenCmd::List { file })
        }
        "revoke" => {
            let mut file: Option<PathBuf> = None;
            let mut id: Option<String> = None;
            let mut i = 0;
            while i < tail.len() {
                let w = tail[i].as_str();
                let val = tail
                    .get(i + 1)
                    .filter(|v| !v.starts_with("--"))
                    .ok_or_else(|| format!("'{w}' needs a value"))?;
                match w {
                    "--tokens" => file = Some(PathBuf::from(val)),
                    "--id" => id = Some(val.clone()),
                    other => return Err(format!("'{other}' is not a flag of 'specula token revoke' (takes: --tokens FILE, --id ID)")),
                }
                i += 2;
            }
            let file = file.ok_or_else(|| "'specula token revoke' requires --tokens FILE".to_owned())?;
            let id = id.ok_or_else(|| "'specula token revoke' requires --id ID".to_owned())?;
            Ok(TokenCmd::Revoke { file, id })
        }
        other => Err(format!("unknown 'specula token' subcommand '{other}' (expected new, list, or revoke)")),
    }
}

fn parse_mod_cmd(rest: &[String]) -> Result<ModCmd, String> {
    let Some(sub) = rest.first().map(String::as_str) else {
        return Err("'specula mod' needs a subcommand: pack, check, or list".to_owned());
    };
    let tail = &rest[1..];
    match sub {
        "pack" => {
            let mut dir: Option<PathBuf> = None;
            let mut out: Option<PathBuf> = None;
            let mut i = 0;
            while i < tail.len() {
                let w = tail[i].as_str();
                if w == "--out" {
                    let val = tail.get(i + 1).filter(|v| !v.starts_with("--")).ok_or("'--out' needs a file path")?;
                    out = Some(PathBuf::from(val));
                    i += 2;
                } else if w.starts_with("--") {
                    return Err(format!("'{w}' is not a flag of 'specula mod pack' (takes: DIR --out FILE.spak)"));
                } else if dir.is_none() {
                    dir = Some(PathBuf::from(w));
                    i += 1;
                } else {
                    return Err("'specula mod pack' takes one mod folder and --out FILE.spak".to_owned());
                }
            }
            let dir = dir.ok_or_else(|| "'specula mod pack' requires a mod directory".to_owned())?;
            let out = out.ok_or_else(|| "'specula mod pack' requires --out FILE.spak".to_owned())?;
            Ok(ModCmd::Pack { dir, out })
        }
        "check" => {
            if tail.len() != 1 || tail[0].starts_with("--") {
                return Err("'specula mod check' takes exactly one .spak file path".to_owned());
            }
            Ok(ModCmd::Check { spak: PathBuf::from(&tail[0]) })
        }
        "list" => {
            let mut dir: Option<PathBuf> = None;
            let mut no_mods = false;
            let mut i = 0;
            while i < tail.len() {
                let w = tail[i].as_str();
                match w {
                    "--dir" => {
                        let val = tail.get(i + 1).filter(|v| !v.starts_with("--")).ok_or("'--dir' needs a folder path")?;
                        dir = Some(PathBuf::from(val));
                        i += 2;
                    }
                    "--no-mods" => {
                        no_mods = true;
                        i += 1;
                    }
                    other if other.starts_with("--") => {
                        return Err(format!("'{other}' is not a flag of 'specula mod list' (takes: [--dir DIR] [--no-mods])"));
                    }
                    other if dir.is_none() => {
                        dir = Some(PathBuf::from(other));
                        i += 1;
                    }
                    _ => return Err("'specula mod list' takes at most one folder path".to_owned()),
                }
            }
            Ok(ModCmd::List { dir, no_mods })
        }
        other => Err(format!("unknown 'specula mod' subcommand '{other}' (expected pack, check, or list)")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn p(line: &str) -> Result<Option<Cli>, String> {
        parse(&line.split_whitespace().map(str::to_owned).collect::<Vec<_>>())
    }

    #[test]
    fn check_takes_a_project_and_which_checks() {
        let p = |line: &str| parse(&line.split_whitespace().map(str::to_owned).collect::<Vec<_>>());
        assert_eq!(p("check"), Ok(Some(Cli::Check(CheckArgs { which: None, file: None, only: None }))));
        assert_eq!(p("check crypt --only won --file other.json"), Ok(Some(Cli::Check(CheckArgs { which: Some("crypt".into()), file: Some(PathBuf::from("other.json")), only: Some("won".into()) }))));
        assert!(p("check a b").unwrap_err().contains("one project"));
        assert!(p("check --ticks 5").unwrap_err().contains("not a flag"));
        assert!(p("check --only").unwrap_err().contains("needs a value"));
    }

    #[test]
    fn run_takes_ticks_a_script_and_a_frame() {
        let Ok(Some(Cli::Run(run))) = p("run crypt --ticks 600 --seed 3 --inputs 0:enter,5:up,90:none --frame out/f.png --size 800x480") else { panic!("not a run") };
        assert_eq!((run.which.as_deref(), run.ticks, run.seed), (Some("crypt"), Some(600), Some(3)));
        assert_eq!(run.inputs, vec![(0, "enter".to_owned()), (5, "up".to_owned()), (90, "none".to_owned())]);
        assert_eq!((run.frame, run.size), (Some(PathBuf::from("out/f.png")), Some((800, 480))));
        // No project: the folder the command is run in. No script: the game from its start.
        let Ok(Some(Cli::Run(bare))) = p("run --ticks 0") else { panic!("not a run") };
        assert_eq!((bare.which, bare.ticks, bare.inputs.len(), bare.frame), (None, Some(0), 0, None));
        let no = |line: &str| p(line).unwrap_err();
        // Ticks on the way: the run ends at the last of them unless told further, and the
        // report's lines may be chosen.
        let Ok(Some(Cli::Run(on_the_way))) = p("run crypt --at 90,180,270 --keys ball,score") else { panic!("not a run") };
        assert_eq!((on_the_way.at.clone(), on_the_way.ticks, on_the_way.keys.clone()), (vec![90, 180, 270], Some(270), vec!["ball".to_owned(), "score".to_owned()]));
        let Ok(Some(Cli::Run(further))) = p("run crypt --at 90 --ticks 100") else { panic!("not a run") };
        assert_eq!((further.at, further.ticks), (vec![90], Some(100)));
        assert!(no("run crypt --at 90,80").contains("later than the one before"));
        assert!(no("run crypt --at 90 --ticks 50").contains("after the run's last tick"));
        assert!(no("run crypt --at 90 --follow").contains("give one"));
        assert!(no("run crypt --at x").contains("ticks with commas"));
        // A number of the rules' for a run, and a run for each of several values of one.
        let Ok(Some(Cli::Run(set))) = p("run crypt --ticks 60 --set grip=0.3 --set push=2,4,8") else { panic!("not a run") };
        assert_eq!(set.set, vec![("grip".to_owned(), vec![0.3]), ("push".to_owned(), vec![2.0, 4.0, 8.0])]);
        assert!(no("run crypt --ticks 60 --set grip=1,2 --set push=2,4").contains("one parameter may have several"));
        assert!(no("run crypt --ticks 60 --set grip").contains("NAME=NUMBER"));
        assert!(no("run crypt --ticks 60 --set grip=a").contains("numbers with commas"));
        assert!(no("run crypt --ticks 60 --set grip=1 --set grip=2").contains("given twice"));
        assert!(no("run crypt --ticks 60 --set 9x=1").contains("a letter then"));
        assert!(no("run crypt --ticks 60 --set grip=1,2 --follow").contains("no --follow"));
        assert!(no("run crypt --ticks 60 --until won==true").contains("specula find"));
        // The value of a parameter at which a condition begins to hold.
        let Ok(Some(Cli::Tune(tune))) = p("tune crypt --ticks 60 --inputs 0:right --vary grip=0.1..1 --until ball.x>1 --tries 6") else { panic!("not a tuning") };
        assert_eq!((tune.vary.clone(), tune.until.as_ref().map(|u| u.text()), tune.tries, tune.ticks), (Some(("grip".to_owned(), 0.1, 1.0)), Some("ball.x>1".to_owned()), Some(6), Some(60)));
        assert!(no("tune crypt --ticks 60 --until ball.x>1").contains("--vary NAME=LOW..HIGH"));
        assert!(no("tune crypt --ticks 60 --vary grip=1..0.1 --until ball.x>1").contains("the low below the high"));
        assert!(no("tune crypt --vary grip=0..1 --until ball.x>1").contains("each run it tries"));
        assert!(no("tune crypt --ticks 60 --vary grip=0..1 --until ball.x>1 --at 30").contains("no --at"));
        assert!(no("tune crypt --ticks 60 --vary grip=0..1 --until ball.x>1 --words up").contains("specula find"));
        // A script of inputs that reaches a condition.
        let Ok(Some(Cli::Find(find))) = p("find crypt --ticks 1800 --inputs 0:enter --until screen==won --words left,right,none --rise score --cells score,ball --never lives<3 --step 20 --tries 500") else { panic!("not a search") };
        assert_eq!((find.words.clone(), find.rise.as_deref(), find.cells.clone(), find.step, find.tries), (vec!["left".to_owned(), "right".to_owned(), "none".to_owned()], Some("score"), vec!["score".to_owned(), "ball".to_owned()], Some(20), Some(500)));
        assert_eq!((find.until.as_ref().map(|u| u.text()), find.never.as_ref().map(|u| u.text())), (Some("screen==won".to_owned()), Some("lives<3".to_owned())));
        assert!(no("find crypt --ticks 600 --until screen==won").contains("--words W,W"));
        assert!(no("find crypt --until screen==won --words up").contains("the most ticks a script"));
        assert!(no("find crypt --ticks 600 --until screen --words up").contains("not a condition"));
        assert!(no("find crypt --ticks 600 --until screen==won --words up --vary grip=0..1").contains("specula tune"));
        assert!(no("find crypt --ticks 600 --until screen==won --words up --step 0").contains("1 to 3600"));
        let Ok(Some(Cli::Find(timed))) = p("find crypt --ticks 600 --until screen==won --words up --seconds 30") else { panic!("not a search") };
        assert_eq!(timed.seconds, Some(30));
        assert!(no("run crypt --ticks 5 --seconds 30").contains("specula find"));
        let Ok(Some(Cli::Run(heard))) = p("run crypt --ticks 0 --sounds out/sounds") else { panic!("not a run") };
        assert_eq!(heard.sounds, Some(PathBuf::from("out/sounds")));
        assert!(no("find crypt --ticks 600 --until screen==won --words up --sounds s").contains("specula run"));
        assert!(no("run crypt").contains("--ticks"), "how many ticks is always said");
        // A followed run's ticks are its steps': the script before them may be none, and
        // when there is one it runs to its last input.
        let Ok(Some(Cli::Run(followed))) = p("run crypt --follow") else { panic!("not a run") };
        assert_eq!((followed.follow, followed.ticks), (true, Some(0)));
        let Ok(Some(Cli::Run(followed))) = p("run --follow --inputs 0:enter,4:up crypt") else { panic!("not a run") };
        assert_eq!((followed.follow, followed.ticks, followed.which.as_deref()), (true, Some(4), Some("crypt")));
        assert!(!run.follow);
        assert!(no("run crypt --ticks 5 --size 800x480").contains("--frame"));
        assert!(no("run crypt --ticks 5 --frame f.png --size 10x480").contains("64 to 2048"));
        assert!(no("run crypt other --ticks 5").contains("one project"));
        assert!(no("run crypt --ticks 5 --port 7000").contains("not a flag"));
        assert!(no("run crypt --ticks 2000000").contains("whole number up to"));
        assert!(no("run crypt --ticks 5 --inputs 9:up,3:down").contains("order"));
        assert!(no("run crypt --ticks").contains("needs a value"));
    }

    #[test]
    fn no_arguments_and_flags_are_the_engines_own() {
        assert_eq!(p(""), Ok(None));
        assert_eq!(p("--port 7471 --headless"), Ok(None));
        assert_eq!(p("-h"), Ok(None));
        // A word that is no command is said, with the commands: never run as an engine.
        let e = p("opne crypt").unwrap_err();
        assert!(e.contains("'opne' is not a command") && e.contains("projects, open, play, run, check, new"), "{e}");
    }

    #[test]
    fn the_project_commands_read_their_words() {
        assert_eq!(p("projects"), Ok(Some(Cli::Projects)));
        assert_eq!(p("list"), Ok(Some(Cli::List)));
        assert_eq!(p("help"), Ok(Some(Cli::Help)));
        assert!(p("projects extra").unwrap_err().contains("no words"));
        // An agent's name: 1 to 64 safe characters (mutation testing, 2026-11-14: the bounds
        // could be changed and no test noticed).
        let named = |name: &str| parse(&["call".to_owned(), "world_list".to_owned(), "--as".to_owned(), name.to_owned()]);
        assert!(matches!(named(&"a".repeat(64)), Ok(Some(Cli::Call { as_name: Some(n), .. })) if n.len() == 64));
        assert!(named(&"a".repeat(65)).unwrap_err().contains("'--as' is an agent's name"));
        assert!(named("").unwrap_err().contains("'--as' is an agent's name"));
        assert!(named("a").is_ok() && named("a.b_c-9").is_ok());
        for bad in ["a b", "a/b", "..\\x", "a:b", "ann\u{e9}"] {
            assert!(named(bad).unwrap_err().contains("'--as' is an agent's name"), "{bad}");
        }
        assert_eq!(p("stop"), Ok(Some(Cli::Stop { target: Target::Any })));
        assert_eq!(p("stop --project crypt"), Ok(Some(Cli::Stop { target: Target::Project("crypt".into()) })));
        assert_eq!(p("stop --port 7500"), Ok(Some(Cli::Stop { target: Target::Port(7500) })));
        assert!(p("stop crypt").unwrap_err().contains("no words"));
        assert!(p("list --port 1").unwrap_err().contains("not a flag of this command"));
        assert_eq!(p("new crypt"), Ok(Some(Cli::New { name: "crypt".into(), parent: None, bare: false })));
        assert_eq!(p("new crypt --with-sdk"), Ok(Some(Cli::New { name: "crypt".into(), parent: None, bare: false })));
        assert_eq!(p("new crypt --in D:/games"), Ok(Some(Cli::New { name: "crypt".into(), parent: Some(PathBuf::from("D:/games")), bare: false })));
        assert_eq!(p("new crypt --bare"), Ok(Some(Cli::New { name: "crypt".into(), parent: None, bare: true })));
        assert!(p("new crypt --bare --with-sdk").unwrap_err().contains("not both"));
        // Play is open, in front, with the project's code run: said once, however it is written.
        let run = |words: &[&str]| words.iter().map(|w| (*w).to_owned()).collect::<Vec<_>>();
        assert_eq!(p("play crypt"), Ok(Some(Cli::Open { which: Which::Word("crypt".into()), front: true, engine_args: run(&["--run"]) })));
        assert_eq!(p("play --last -- --size 800x600"), Ok(Some(Cli::Open { which: Which::Last, front: true, engine_args: run(&["--size", "800x600", "--run"]) })));
        assert_eq!(p("play crypt -- --run"), Ok(Some(Cli::Open { which: Which::Word("crypt".into()), front: true, engine_args: run(&["--run"]) })));
        // As it is on disk, whoever built it last, only when said.
        assert_eq!(p("play crypt --as-is"), Ok(Some(Cli::Open { which: Which::Word("crypt".into()), front: true, engine_args: run(&["--run-as-is"]) })));
        assert_eq!(p("play crypt --as-is -- --run-as-is"), Ok(Some(Cli::Open { which: Which::Word("crypt".into()), front: true, engine_args: run(&["--run-as-is"]) })));
        assert!(p("open crypt --as-is").unwrap_err().contains("not a flag of this command"));
        assert!(p("play").unwrap_err().contains("needs a project"));
        assert!(p("play crypt --front").unwrap_err().contains("not a flag of this command"), "play is in front already");
        assert!(p("play crypt -- --project D:/other").unwrap_err().contains("set by 'specula play' itself"));
        assert!(p("open crypt --bare").unwrap_err().contains("not a flag of this command"));
        assert!(p("new").unwrap_err().contains("one word"));
        assert!(p("new a/b").unwrap_err().contains("not a project name"));
        assert!(p("new crypt --in").unwrap_err().contains("needs a value"));
        assert_eq!(p("forget crypt"), Ok(Some(Cli::Forget { which: "crypt".into() })));
        assert_eq!(p("sdk"), Ok(Some(Cli::Sdk { which: None })));
        assert_eq!(p("sdk crypt"), Ok(Some(Cli::Sdk { which: Some("crypt".into()) })));
        assert!(p("sdk a b").unwrap_err().contains("at most one word"));
        assert_eq!(p("open --last"), Ok(Some(Cli::Open { which: Which::Last, front: false, engine_args: vec![] })));
        assert_eq!(p("open crypt --front"), Ok(Some(Cli::Open { which: Which::Word("crypt".into()), front: true, engine_args: vec![] })));
        assert_eq!(
            p("open D:/games/crypt -- --headless --port 7500"),
            Ok(Some(Cli::Open { which: Which::Word("D:/games/crypt".into()), front: false, engine_args: vec!["--headless".into(), "--port".into(), "7500".into()] }))
        );
        assert!(p("open").unwrap_err().contains("needs a project"));
        assert!(p("open a b").unwrap_err().contains("one project"));
        assert!(p("open --last crypt").unwrap_err().contains("one project"));
        assert!(p("open crypt -- --project D:/other").unwrap_err().contains("set by 'specula open' itself"));
        assert!(p("open crypt -- --settings off").unwrap_err().contains("set by 'specula open' itself"));
    }

    #[test]
    fn tools_and_call_say_which_engine_and_carry_one_json_object() {
        assert_eq!(p("tools"), Ok(Some(Cli::Tools { target: Target::Any, filter: None })));
        assert_eq!(p("tools terrain --port 7471"), Ok(Some(Cli::Tools { target: Target::Port(7471), filter: Some("terrain".into()) })));
        assert_eq!(p("tools --project crypt"), Ok(Some(Cli::Tools { target: Target::Project("crypt".into()), filter: None })));
        assert!(p("tools a b").unwrap_err().contains("at most one word"));
        assert!(p("tools --port 0").unwrap_err().contains("1..65535"));
        assert!(p("tools --port 7471 --project crypt").unwrap_err().contains("not both"));
        assert_eq!(p("call world_list"), Ok(Some(Cli::Call { target: Target::Any, tool: "world_list".into(), args: CallArgs::Given(Json::Obj(Vec::new())), as_name: None, role: None })));
        // A named agent says its role (a lead the operator granted takes the role by saying it).
        assert!(matches!(p("call logic_build --as mason --role lead"), Ok(Some(Cli::Call { as_name: Some(n), role: Some(r), .. })) if n == "mason" && r == "lead"));
        assert!(p("call logic_build --role lead").unwrap_err().contains("--as NAME --role lead"));
        assert!(p("call logic_build --as mason --role").unwrap_err().contains("needs a value"));
        assert!(p("call logic_build --as mason --role a.b").unwrap_err().contains("a role's word"));
        assert!(p(&format!("call logic_build --as mason --role {}", "r".repeat(MAX_ROLE_CHARS + 1))).unwrap_err().contains("a role's word"));
        assert!(p("tools --role lead").unwrap_err().contains("not a flag of this command"));
        assert!(p("call agent_hello --as mason --role lead").unwrap_err().contains("says agent_hello for you"));
        assert!(matches!(p("call agent_hello"), Ok(Some(Cli::Call { as_name: None, .. }))));
        // The arguments from a file: named here, read when the command runs.
        assert_eq!(p("call world_spawn @args.json"), Ok(Some(Cli::Call { target: Target::Any, tool: "world_spawn".into(), args: CallArgs::File(PathBuf::from("args.json")), as_name: None, role: None })));
        assert!(p("call world_spawn @").unwrap_err().contains("needs a file's name"));
        assert!(p("call world_spawn @a.json @b.json").unwrap_err().contains("at most one JSON object"));
        assert!(call_args(&format!("{{\"t\": \"{}\"}}", "x".repeat(MAX_ARGS_BYTES))).unwrap_err().contains("at most"));
        assert!(call_args("{not json").unwrap_err().contains("@args.json"));
        let call = |args: &[&str]| parse(&args.iter().map(|a| (*a).to_owned()).collect::<Vec<_>>());
        assert_eq!(
            call(&["call", "world_query", r#"{"limit": 5, "path_prefix": "/a b"}"#, "--as", "ann", "--port", "7500"]),
            Ok(Some(Cli::Call { target: Target::Port(7500), tool: "world_query".into(), args: CallArgs::Given(Json::parse(r#"{"limit": 5, "path_prefix": "/a b"}"#).unwrap()), as_name: Some("ann".into()), role: None }))
        );
        assert!(call(&["call"]).unwrap_err().contains("needs a tool's name"));
        assert!(call(&["call", "world.list"]).unwrap_err().contains("not a tool's name"));
        assert!(call(&["call", "world_list", "{not json"]).unwrap_err().contains("not JSON"));
        assert!(call(&["call", "world_list", "[1]"]).unwrap_err().contains("one JSON object"));
        assert!(call(&["call", "world_list", "{}", "{}"]).unwrap_err().contains("at most one JSON object"));
        assert!(call(&["call", "world_list", "--as", "a b"]).unwrap_err().contains("agent's name"));
        assert!(call(&["call", "world_list", "--last"]).unwrap_err().contains("not a flag of this command"));
    }

    #[test]
    fn a_commands_settings_folder_is_taken_out_of_its_words() {
        let words = |line: &str| line.split_whitespace().map(str::to_owned).collect::<Vec<_>>();
        assert_eq!(take_settings(&words("projects")), Ok((words("projects"), None)));
        assert_eq!(take_settings(&words("call world_list --settings D:/u --port 7471")), Ok((words("call world_list --port 7471"), Some(PathBuf::from("D:/u")))));
        // After `--` it is the engine's own flag: left where it is (and `open` refuses it there).
        assert_eq!(take_settings(&words("open crypt -- --settings X")), Ok((words("open crypt -- --settings X"), None)));
        assert!(take_settings(&words("projects --settings")).unwrap_err().contains("needs a folder"));
        assert!(take_settings(&words("projects --settings --port")).unwrap_err().contains("needs a folder"));
        assert!(take_settings(&words("projects --settings off")).unwrap_err().contains("nothing to read"));
    }

    #[test]
    fn export_parses_flags_and_has_no_license_bypass() {
        let Ok(Some(Cli::Export(e))) = p("export games/sepulcra --out dist/sep --steam libs/steam_api64.dll --hosted-bin target/release/sepulcra.exe --skip-build") else {
            panic!("not export");
        };
        assert_eq!(e.which.as_deref(), Some("games/sepulcra"));
        assert_eq!(e.out.as_deref(), Some(Path::new("dist/sep")));
        assert!(e.steam);
        assert_eq!(e.steam_dll.as_deref(), Some(Path::new("libs/steam_api64.dll")));
        assert_eq!(e.hosted_bin.as_deref(), Some(Path::new("target/release/sepulcra.exe")));
        assert!(e.skip_build);
        assert!(!e.check);

        let Ok(Some(Cli::Export(dry))) = p("export games/sepulcra --dry-run --patch-against old/base.spak") else {
            panic!("not dry-run export");
        };
        assert!(dry.check);
        assert_eq!(dry.patch_against.as_deref(), Some(Path::new("old/base.spak")));

        let Ok(Some(Cli::Export(steam_only))) = p("export --steam --check games/sepulcra") else {
            panic!("not steam-only export");
        };
        assert!(steam_only.steam && steam_only.steam_dll.is_none() && steam_only.which.as_deref() == Some("games/sepulcra"));

        assert!(p("export games/sepulcra").unwrap_err().contains("--out DIR"));
        assert!(p("export games/sepulcra --out dist --skip-licenses").unwrap_err().contains("not a flag"));
        assert!(p("export games/sepulcra --out dist --no-licenses").unwrap_err().contains("not a flag"));
    }

    #[test]
    fn token_subcommands_parse_new_list_and_revoke() {
        let Ok(Some(Cli::Token(TokenCmd::New { file, spec }))) = p(
            "token new --tokens tokens.json --name scout --role reviewer --tools world,sight --cap disk --cap window --world-scope /courtyard --expires-days 14 --rate-calls 20 --max-sessions 3",
        ) else {
            panic!("not token new");
        };
        assert_eq!(file, PathBuf::from("tokens.json"));
        assert_eq!(spec.name, "scout");
        assert_eq!(spec.role, crate::authority::ROLE_REVIEWER);
        assert_eq!(spec.tools, Some(vec!["world".into(), "sight".into()]));
        assert!(spec.capabilities.disk && spec.capabilities.window && !spec.capabilities.native && !spec.capabilities.source);
        assert_eq!(spec.world_scopes, ["/courtyard"]);
        assert_eq!(spec.expires_days, 14);
        assert_eq!(spec.rate.calls_per_sec, 20);
        assert_eq!(spec.max_sessions, 3);

        assert!(p("token new --tokens t.json --name a --expires-days 31").is_err());
        assert!(p("token new --tokens t.json --name a --expires-days 0").is_err());
        // Unknown tool/family names in --tools are rejected.
        assert!(p("token new --tokens t.json --name a --tools world,not_a_real_tool_or_family").is_err());
        assert!(p("token new --tokens t.json --name a --tools kit:nonexistent_kit").is_err());
        assert!(p("token new --tokens t.json --name a --tools world,sight_frame,core").is_ok());
        // Unknown-flag usage error documents all rate/quota flags.
        let bad_flag = p("token new --tokens t.json --name a --bogus 1").unwrap_err();
        for flag in ["--max-in-flight", "--rate-bytes", "--rate-captures", "--rate-writes", "--disk-quota-mb"] {
            assert!(bad_flag.contains(flag), "missing {flag} in error: {bad_flag}");
        }
        assert_eq!(
            p("token list --tokens tokens.json"),
            Ok(Some(Cli::Token(TokenCmd::List { file: PathBuf::from("tokens.json") })))
        );
        assert_eq!(
            p("token revoke --tokens tokens.json --id aabbccddeeff"),
            Ok(Some(Cli::Token(TokenCmd::Revoke {
                file: PathBuf::from("tokens.json"),
                id: "aabbccddeeff".into(),
            })))
        );
    }

    #[test]
    fn the_help_names_every_command() {
        for w in WORDS.iter().filter(|w| **w != "help") {
            assert!(HELP.contains(&format!("specula {w}")), "{w}");
        }
        assert!(HELP.contains("--style FILE"), "HELP must clarify --style FILE");
        assert!(HELP.contains("style.json") && HELP.contains("style.toml"), "HELP must distinguish style.json vs style.toml");
    }

    #[test]
    fn style_flag_rejects_toml_files_with_actionable_error() {
        for bad in ["style.toml", "assets/style.toml", "C:/proj/STYLE.TOML"] {
            let err = validate_style_flag(Path::new(bad)).unwrap_err();
            assert!(err.contains("style.json"), "error must mention style.json: {err}");
            assert!(err.contains("style.toml"), "error must mention style.toml: {err}");
        }
        assert!(validate_style_flag(Path::new("assets/style.json")).is_ok());
        assert!(validate_style_flag(Path::new("palette.json")).is_ok());

        let open_err = p("open myproj -- --style assets/style.toml").unwrap_err();
        assert!(open_err.contains("style.json") && open_err.contains("style.toml"), "{open_err}");
        assert!(p("open myproj -- --style assets/style.json").is_ok());
    }
}
