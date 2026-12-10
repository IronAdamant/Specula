//! A full store through the engine's own tool path (review 3 of the catalogue, finding 1): a
//! project made by `specula new`, with more recipes than the store holds under `assets/models/`
//! (which sorts before `strings/`, `style.json` and `ui/`), opened by the real executable. Every
//! file of the project's own kinds (the game file, the notes, the style, the theme, the strings,
//! the screens) is read by `project_read`; the orientation's counts of recipes, in the store and
//! not, add up to what is on disk, and it never says "none" of the notes or the game file; the
//! same after a restart. Each call is the executable's own `specula call`, through a settings
//! folder of this test's. Skips (passing) where the engine cannot start (no Vulkan or no GPU).

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use specula_core::Json;

/// Far more than a start takes (the GPU stage with the validation layer is the longest part).
const START: Duration = Duration::from_secs(300);

struct Engine {
    child: Child,
    settings: String,
    dir: PathBuf,
}

impl Engine {
    fn call(&self, tool: &str, args: &str) -> (bool, Json) {
        let out = Command::new(env!("CARGO_BIN_EXE_specula"))
            .args(["call", tool, args, "--settings", &self.settings])
            .current_dir(&self.dir)
            .stdin(Stdio::null())
            .output()
            .expect("the command runs");
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        let j = Json::parse(text.trim()).unwrap_or_else(|e| panic!("{tool} {args}: not JSON ({e:?}): {text} {}", String::from_utf8_lossy(&out.stderr)));
        (out.status.success(), j)
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        let _ = Command::new(env!("CARGO_BIN_EXE_specula")).args(["stop", "--settings", &self.settings]).current_dir(&self.dir).stdin(Stdio::null()).output();
        let asked = Instant::now();
        while asked.elapsed() < Duration::from_secs(30) {
            if let Ok(Some(_)) = self.child.try_wait() {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn start(dir: &Path, project: &Path) -> Option<Engine> {
    let at = |name: &str| dir.join(name).display().to_string();
    let settings = at("settings");
    let mut child = Command::new(env!("CARGO_BIN_EXE_specula"))
        .args(["--headless", "--port", "0", "--settings", &settings, "--captures", &at("captures"), "--worlds", &at("worlds"), "--cache", &at("cache"), "--trace", &at("trace"), "--project"])
        .arg(project)
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the engine's own executable starts");
    let (tx, lines) = mpsc::channel::<String>();
    let stderr = child.stderr.take().unwrap();
    std::thread::spawn(move || {
        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let mut seen = Vec::new();
    loop {
        match lines.recv_timeout(START) {
            Ok(line) => {
                let found = line.contains("MCP at http://127.0.0.1:");
                seen.push(line);
                if found {
                    std::thread::spawn(move || for _ in lines {});
                    return Some(Engine { child, settings, dir: dir.to_path_buf() });
                }
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                eprintln!("skipped: the engine did not get as far as listening (no Vulkan or no GPU here?): {}", seen.join(" | "));
                return None;
            }
        }
    }
}

/// The project's own files of a new project, by path from its folder (`/`-separated): its game
/// file, notes, style files, theme, strings and screens.
fn own_files(project: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut add = |rel: String| out.push(rel);
    if project.join("game.json").is_file() {
        add("game.json".into());
    }
    for (folder, ext) in [("notes", ".md"), ("assets/ui", ".json"), ("assets/strings", ".json")] {
        if let Ok(d) = std::fs::read_dir(project.join(folder)) {
            for e in d.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                if name.ends_with(ext) && e.path().is_file() {
                    add(format!("{folder}/{name}"));
                }
            }
        }
    }
    for f in ["assets/style.json", "assets/style.toml"] {
        if project.join(f).is_file() {
            add(f.into());
        }
    }
    out.sort();
    out
}

/// `N label` of each part of the orientation's line that starts with `head` (up to its first
/// `(` or `;`).
fn counts(orientation: &str, head: &str) -> Vec<(String, usize)> {
    let Some(line) = orientation.lines().find(|l| l.starts_with(head)) else { return Vec::new() };
    let body = line[head.len()..].split(['(', ';']).next().unwrap_or("");
    body.split(", ").filter_map(|part| part.trim().split_once(' ').and_then(|(n, l)| Some((l.trim().to_owned(), n.parse().ok()?)))).collect()
}

fn count_of(c: &[(String, usize)], label: &str) -> usize {
    c.iter().find(|(l, _)| l == label).map_or(0, |(_, n)| *n)
}

/// What one engine on the project says and reads: every own file read, the counts of recipes
/// adding up to the disk, nothing said "none" that is on disk.
fn holds(e: &Engine, project: &Path, own: &[String], recipes_on_disk: usize, when: &str) {
    for rel in own {
        let path = rel.as_str();
        let (ok, j) = e.call("project_read", &format!(r#"{{"path": {}}}"#, Json::from(path)));
        assert!(ok && j.get("text").is_some(), "{when}: project_read {path}: {j}");
    }
    let (ok, hello) = e.call("agent_hello", r#"{"name": "mason"}"#);
    assert!(ok, "{hello}");
    let orientation = hello.get("orientation").and_then(Json::as_str).unwrap_or_default().to_owned();
    let (held, out) = (counts(&orientation, "Its assets: "), counts(&orientation, "Not in the store: "));
    assert_eq!(count_of(&held, "recipes") + count_of(&out, "recipes"), recipes_on_disk, "{when}: {orientation}");
    assert!(count_of(&out, "recipes") > 0, "{when}: the store is full: {orientation}");
    for (label, _) in &out {
        assert_eq!(label, "recipes", "{when}: only recipes are left out: {orientation}");
    }
    assert!(!orientation.contains("Notes: none yet") && !orientation.contains("Game file: none"), "{when}: {orientation}");
    assert!(orientation.contains("Game file: game.json;"), "{when}: the game file is the store's: {orientation}");
    let _ = project;
}

fn new_project(dir: &Path, name: &str, recipes: usize) -> PathBuf {
    let settings = dir.join("settings").display().to_string();
    let made = Command::new(env!("CARGO_BIN_EXE_specula")).args(["new", name, "--in"]).arg(dir).args(["--settings", &settings]).current_dir(dir).stdin(Stdio::null()).output().expect("specula new runs");
    assert!(made.status.success(), "specula new: {}", String::from_utf8_lossy(&made.stdout));
    let project = dir.join(name);
    let models = project.join("assets").join("models");
    std::fs::create_dir_all(&models).unwrap();
    for i in 0..recipes {
        std::fs::write(models.join(format!("r{i:05}.json")), r#"{"name": "crate", "parts": [{"name": "body", "material": "matte", "shape": {"op": "box", "size": [1, 1, 1]}}]}"#).unwrap();
    }
    project
}

/// **No number of other files hides a project's own** (review 4, finding 1, its live case): a
/// project made by `specula new` with 20,001 other files at its root and 20,001 in
/// `assets/audio/` (which sorts before `strings/`, `style/` and `ui/`). Before any call reads a
/// file (a `project_read` takes a left-out file in), the orientation names the game file as the
/// store's, every note, every screen and the strings, and never says "none" of them.
#[test]
fn a_project_cluttered_with_other_files_keeps_its_own() {
    let dir = std::env::temp_dir().join(format!("specula-store-clutter-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let project = new_project(&dir, "cluttered", 0);
    let count = |folder: &str, ext: &str| std::fs::read_dir(project.join(folder)).map(|d| d.flatten().filter(|e| e.file_name().to_string_lossy().ends_with(ext)).count()).unwrap_or(0);
    let (notes, screens, strings) = (count("notes", ".md"), count("assets/ui", ".json"), count("assets/strings", ".json"));
    // (A new project has `assets/style.json`; `style.toml` is the studio's, made when asked for.)
    let styles = ["style.json", "style.toml"].iter().filter(|n| project.join("assets").join(n).is_file()).count();
    assert!(notes >= 2 && screens >= 2 && strings >= 1, "{notes} {screens} {strings}");
    for folder in [project.clone(), project.join("assets").join("audio")] {
        std::fs::create_dir_all(&folder).unwrap();
        for i in 0..20_001 {
            std::fs::write(folder.join(format!("a{i:05}.txt")), "").unwrap();
        }
    }
    let Some(e) = start(&dir, &project) else {
        let _ = std::fs::remove_dir_all(&dir);
        return;
    };
    let (ok, hello) = e.call("agent_hello", r#"{"name": "mason"}"#);
    assert!(ok, "{hello}");
    let orientation = hello.get("orientation").and_then(Json::as_str).unwrap_or_default().to_owned();
    assert!(orientation.contains("Game file: game.json;"), "the game file is the store's: {orientation}");
    assert!(!orientation.contains("Notes: none") && !orientation.contains("Game file: none"), "{orientation}");
    let notes_line = orientation.lines().find(|l| l.starts_with("Notes: ")).unwrap_or_default();
    let more = if notes > 2 { format!(" and {} more", notes - 2) } else { String::new() };
    assert!(notes_line.starts_with(&format!("Notes: notes/brief.md and notes/how.md{more} in notes/ (")), "every note: {orientation}");
    let held = counts(&orientation, "Its assets: ");
    assert_eq!((count_of(&held, "interface"), count_of(&held, "strings"), count_of(&held, "styles")), (screens, strings, styles), "{orientation}");
    drop(e);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_new_project_past_the_store_limit_keeps_its_own_files() {
    let dir = std::env::temp_dir().join(format!("specula-store-limits-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for (name, recipes) in [("full", 4_097), ("fuller", 4_200)] {
        let project = new_project(&dir, name, recipes);
        let own = own_files(&project);
        assert!(own.len() >= 8 && own.iter().any(|p| p == "game.json") && own.iter().any(|p| p == "assets/ui/theme.json"), "{own:?}");
        let on_disk = std::fs::read_dir(project.join("assets").join("models")).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".json")).count();
        let Some(e) = start(&dir, &project) else {
            let _ = std::fs::remove_dir_all(&dir);
            return;
        };
        holds(&e, &project, &own, on_disk, &format!("{recipes} recipes"));
        drop(e);
        // A restart fills the store in the same order.
        if recipes == 4_097 {
            let Some(e) = start(&dir, &project) else { break };
            holds(&e, &project, &own, on_disk, &format!("{recipes} recipes, after a restart"));
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}
