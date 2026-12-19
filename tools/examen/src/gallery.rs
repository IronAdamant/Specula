//! The visual history gallery (`examen gallery`, ported from `scripts/gallery.py`).
//!
//! Each entry is a folder `docs/gallery/<YYYY-MM-DD>-<slug>/` holding small JPEG/PNG thumbnails
//! (about 640 px wide) and an `entry.json`. Full-size originals are stored in `gallery-full/` in
//! the main git working tree (override with `SPECULA_GALLERY_FULL`).
//!
//! Subcommands:
//! - `add` — stage thumbnails (via `specula-core`'s `thumb` example), store originals, update README
//! - `drop ENTRY FILE... [--note TEXT]` — remove thumbnails from an entry (originals untouched)
//! - `dupes [--thumb PATH]` — list thumbnails repeating an earlier entry of the same subject
//! - `index` — regenerate `docs/gallery/README.md`
//! - `check` — verify budgets, entry schema, listed vs on-disk files, orphans, and README sync
//! - `subjects` — list subjects, topics, adapters, and the originals directory
//! - `list [--subject KEY]` — list gallery entries with date, subject, image count, and size

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use specula_core::Json;

use crate::cli::Args;
use crate::run::{root, target_dir};

pub const IMAGE_BUDGET: u64 = 200 * 1024;
pub const ENTRY_BUDGET: u64 = 900 * 1024;
pub const TOTAL_BUDGET: u64 = 24 * 1024 * 1024;
pub const WIDTH: u64 = 640;
pub const MAX_THUMB_HEIGHT: u64 = 1600;
const MAX_SLUG: usize = 60;
const DUPLICATE_CELL_DIFF: i32 = 1;

pub const SUBJECTS: &[(&str, &str, &str)] = &[
    ("sepulcra", "Sepulcra over time", "The first game, a tower defence, from its first slice to now."),
    ("ui", "Interface and text over time", "Text, specula-ui and Sepulcra's HUD, menus and screens."),
    ("creatures", "Creatures and animation over time", "Sepulcra's creatures: clips, graphs, contact sheets."),
    ("assets", "Procedural 3D assets over time", "Recipes built by specula-model, from first shapes to tiers."),
    ("lava-lamps", "Lava lamps over time", "The fidelity benchmark: three lamps from basic to as real as possible."),
    ("engine-tests", "Engine test scenes over time", "Window checks, GPU test renders, sight checks and exit proofs."),
    ("two-d", "2D over time", "Sprites, tilemaps and vector shapes."),
    ("physics", "Physics over time", "specula-physics scenes with their collider and contact overlays."),
    ("navigation", "Navigation over time", "Navmeshes, paths and agents."),
    ("terrain", "Terrain and water over time", "The terrain renderer (CDLOD heightfields, splat layers) and stylised water."),
    ("bevy-era", "Before Specula: the Bevy era", "Grok-Bevy, the tooling Specula grew out of."),
];

pub const TOPICS: &[&str] = &[
    "game", "engine test", "3D asset", "animation", "physics", "navigation", "UI", "effects", "2D",
    "sight", "performance", "audio", "tooling",
];

pub const ADAPTERS: &[&str] = &["integrated", "discrete", "both", "software", "n/a"];

pub const ENTRY_KEYS: &[&str] = &[
    "date", "time", "date_source", "approximate", "milestone", "commit", "subject", "topic",
    "title", "note", "source", "adapter", "images",
];

const HELP: &str = "\
usage: examen gallery <command> [args]

commands:
  add --date YYYY-MM-DD --subject KEY --topic KEY --title TEXT --note TEXT
      [--time HH:MM] [--date-source TEXT] [--approximate] [--milestone TEXT]
      [--commit TEXT] [--adapter KEY] [--source TEXT] [--slug SLUG]
      [--force-replace] [--width 640] [--quality 82] [--png] [--thumb PATH]
      [--no-index] FILE[::caption] ...
  drop ENTRY FILE... [--note TEXT]
  dupes [--thumb PATH]
  index
  check
  subjects
  list [--subject KEY]
";

fn gallery_dir(repo: &Path) -> PathBuf {
    repo.join("docs").join("gallery")
}

fn known_subject(key: &str) -> bool {
    SUBJECTS.iter().any(|(k, _, _)| *k == key)
}

fn subject_keys() -> String {
    SUBJECTS
        .iter()
        .map(|(k, _, _)| *k)
        .collect::<Vec<_>>()
        .join(", ")
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

fn stamp_now() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let (y, m, d) = civil_from_days((secs / 86_400) as i64);
    let rem = secs % 86_400;
    format!(
        "{y:04}{m:02}{d:02}-{:02}{:02}{:02}",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

fn is_leap_year(y: i32) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

/// Exactly `YYYY-MM-DD` and a real proleptic Gregorian calendar date.
pub fn valid_date(text: &str) -> bool {
    let b = text.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return false;
    }
    if !(b[0..4].iter().all(u8::is_ascii_digit)
        && b[5..7].iter().all(u8::is_ascii_digit)
        && b[8..10].iter().all(u8::is_ascii_digit))
    {
        return false;
    }
    let (Ok(y), Ok(m), Ok(d)) = (
        text[0..4].parse::<i32>(),
        text[5..7].parse::<u32>(),
        text[8..10].parse::<u32>(),
    ) else {
        return false;
    };
    if y < 1 || !(1..=12).contains(&m) || d < 1 {
        return false;
    }
    let max_day = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(y) => 29,
        2 => 28,
        _ => return false,
    };
    d <= max_day
}

/// Exactly `HH:MM` (00..=23 : 00..=59).
pub fn valid_time(text: &str) -> bool {
    let b = text.as_bytes();
    if b.len() != 5 || b[2] != b':' {
        return false;
    }
    if !(b[0..2].iter().all(u8::is_ascii_digit) && b[3..5].iter().all(u8::is_ascii_digit)) {
        return false;
    }
    let (Ok(h), Ok(m)) = (text[0..2].parse::<u32>(), text[3..5].parse::<u32>()) else {
        return false;
    };
    h <= 23 && m <= 59
}

/// Lowercase ASCII letters, digits, and single dashes, non-empty and at most `MAX_SLUG` bytes.
pub fn valid_slug(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= MAX_SLUG
        && text
            .split('-')
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()))
}

/// `<YYYY-MM-DD>-<slug>` with a valid date and valid slug (no `MAX_SLUG` cap beyond slug parts).
pub fn valid_entry_name(text: &str) -> bool {
    if text.len() <= 11 || text.as_bytes()[10] != b'-' {
        return false;
    }
    let date = &text[..10];
    let slug = &text[11..];
    valid_date(date)
        && !slug.is_empty()
        && slug
            .split('-')
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()))
}

fn slugify(text: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = true;
    for ch in text.chars() {
        let lower = ch.to_ascii_lowercase();
        if lower.is_ascii_alphanumeric() {
            out.push(lower);
            prev_dash = false;
        } else if !prev_dash {
            out.push('-');
            prev_dash = true;
        }
    }
    let trimmed = out.trim_matches('-');
    let capped: String = trimmed.chars().take(48).collect();
    let final_s = capped.trim_end_matches('-');
    if final_s.is_empty() {
        "entry".to_owned()
    } else {
        final_s.to_owned()
    }
}

fn strip_two_digit_prefix(name: &str) -> &str {
    let b = name.as_bytes();
    if b.len() >= 3 && b[0].is_ascii_digit() && b[1].is_ascii_digit() && b[2] == b'-' {
        &name[3..]
    } else {
        name
    }
}

fn full_root(repo: &Path) -> Result<PathBuf, String> {
    if let Ok(env) = std::env::var("SPECULA_GALLERY_FULL") {
        if !env.is_empty() {
            return Ok(PathBuf::from(env));
        }
    }
    if let Ok(out) = Command::new("git")
        .args(["rev-parse", "--path-format=absolute", "--git-common-dir"])
        .current_dir(repo)
        .output()
    {
        if out.status.success() {
            let raw = String::from_utf8_lossy(&out.stdout).trim().to_owned();
            let common = PathBuf::from(&raw);
            if common.file_name().and_then(|n| n.to_str()) == Some(".git") && common.is_dir() {
                if let Some(parent) = common.parent() {
                    return Ok(parent.join("gallery-full"));
                }
            }
        }
    }
    if repo.join(".git").is_file() {
        return Err(
            "can't find the main working tree for gallery-full/ from this linked worktree: set SPECULA_GALLERY_FULL to the gallery-full folder of the main checkout"
                .to_owned(),
        );
    }
    Ok(repo.join("gallery-full"))
}

fn inside(path: &Path, base: &Path) -> bool {
    let Some(parent) = path.parent() else {
        return false;
    };
    match (parent.canonicalize(), base.canonicalize()) {
        (Ok(p), Ok(b)) => p == b,
        _ => parent == base,
    }
}

fn copy_dir_recursive(from: &Path, to: &Path) -> Result<(), String> {
    std::fs::create_dir_all(to).map_err(|e| format!("{}: {e}", to.display()))?;
    for entry in std::fs::read_dir(from).map_err(|e| format!("{}: {e}", from.display()))? {
        let entry = entry.map_err(|e| e.to_string())?;
        let src = entry.path();
        let dst = to.join(entry.file_name());
        if src.is_dir() {
            copy_dir_recursive(&src, &dst)?;
        } else {
            std::fs::copy(&src, &dst)
                .map_err(|e| format!("{} -> {}: {e}", src.display(), dst.display()))?;
        }
    }
    Ok(())
}

fn tree_bytes(path: &Path) -> u64 {
    if !path.exists() {
        return 0;
    }
    let Ok(rd) = std::fs::read_dir(path) else {
        return 0;
    };
    let mut total = 0u64;
    for entry in rd.flatten() {
        let p = entry.path();
        if p.is_dir() {
            total += tree_bytes(&p);
        } else if let Ok(meta) = p.metadata() {
            total += meta.len();
        }
    }
    total
}

fn thumb_exe(repo: &Path, given: &str) -> Result<PathBuf, String> {
    if !given.is_empty() {
        return Ok(PathBuf::from(given));
    }
    let name = if cfg!(windows) { "thumb.exe" } else { "thumb" };
    let exe = target_dir().join("release").join("examples").join(name);
    if !exe.is_file() {
        println!("building the thumb example (specula-core, release)...");
        let status = Command::new("cargo")
            .args(["build", "--release", "-p", "specula-core", "--example", "thumb"])
            .current_dir(repo)
            .status()
            .map_err(|e| format!("failed to run cargo build for thumb: {e}"))?;
        if !status.success() {
            return Err(format!("cargo build for thumb failed with {status}"));
        }
    }
    Ok(exe)
}

fn run_thumb(exe: &Path, args: &[String], allow_errors: bool) -> Result<Vec<Json>, String> {
    let out = Command::new(exe)
        .args(args)
        .output()
        .map_err(|e| format!("failed to run {}: {e}", exe.display()))?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    let mut lines = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let parsed = Json::parse(trimmed).map_err(|_| {
            let preview: String = trimmed.chars().take(200).collect();
            format!("thumb printed something that isn't JSON: {preview:?}")
        })?;
        lines.push(parsed);
    }
    let last_has_error = lines.last().is_some_and(|l| l.get("error").is_some());
    if !allow_errors && (!out.status.success() || lines.is_empty() || last_has_error) {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let msg = if stdout.trim().is_empty() {
            stderr.trim()
        } else {
            stdout.trim()
        };
        let preview: String = msg.chars().take(500).collect();
        return Err(format!("thumb failed: {preview}"));
    }
    Ok(lines)
}

fn parse_sig(hex: &str) -> Option<Vec<u8>> {
    if hex.len() < 128 {
        return None;
    }
    let mut out = Vec::with_capacity(64);
    for i in 0..64 {
        let byte = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()?;
        out.push(byte);
    }
    Some(out)
}

fn signatures(exe: &Path, paths: &[PathBuf]) -> Result<BTreeMap<String, Vec<u8>>, String> {
    let mut out = BTreeMap::new();
    for chunk in paths.chunks(64) {
        let mut args = Vec::with_capacity(chunk.len() + 1);
        args.push("stats".to_owned());
        for p in chunk {
            args.push(p.to_string_lossy().into_owned());
        }
        for row in run_thumb(exe, &args, true)? {
            if let (Some(path), Some(sig_hex)) = (
                row.get("path").and_then(Json::as_str),
                row.get("sig").and_then(Json::as_str),
            ) {
                if let Some(sig) = parse_sig(sig_hex) {
                    out.insert(path.to_owned(), sig);
                }
            }
        }
    }
    Ok(out)
}

fn repeats(a: &[u8], b: &[u8]) -> bool {
    a.iter()
        .zip(b.iter())
        .map(|(&x, &y)| (i32::from(x) - i32::from(y)).abs())
        .max()
        .is_some_and(|m| m <= DUPLICATE_CELL_DIFF)
}

/// Serializes JSON matching Python's `json.dumps(v, indent=2, ensure_ascii=True) + "\n"`.
fn write_json_ascii_str(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\x08' => out.push_str("\\b"),
            '\x0c' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c if c.is_ascii() => out.push(c),
            c if (c as u32) <= 0xFFFF => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => {
                let mut buf = [0u16; 2];
                for u in c.encode_utf16(&mut buf) {
                    out.push_str(&format!("\\u{u:04x}"));
                }
            }
        }
    }
    out.push('"');
}

fn write_json_ascii(out: &mut String, v: &Json, level: usize) {
    match v {
        Json::Null => out.push_str("null"),
        Json::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Json::Num(_) => out.push_str(&v.to_string()),
        Json::Str(s) => write_json_ascii_str(out, s),
        Json::Arr(items) => {
            if items.is_empty() {
                out.push_str("[]");
                return;
            }
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push('\n');
                for _ in 0..(level + 1) * 2 {
                    out.push(' ');
                }
                write_json_ascii(out, item, level + 1);
            }
            out.push('\n');
            for _ in 0..level * 2 {
                out.push(' ');
            }
            out.push(']');
        }
        Json::Obj(pairs) => {
            if pairs.is_empty() {
                out.push_str("{}");
                return;
            }
            out.push('{');
            for (i, (k, val)) in pairs.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push('\n');
                for _ in 0..(level + 1) * 2 {
                    out.push(' ');
                }
                write_json_ascii_str(out, k);
                out.push_str(": ");
                write_json_ascii(out, val, level + 1);
            }
            out.push('\n');
            for _ in 0..level * 2 {
                out.push(' ');
            }
            out.push('}');
        }
    }
}

pub fn json_ascii_pretty(v: &Json) -> String {
    let mut out = String::new();
    write_json_ascii(&mut out, v, 0);
    out.push('\n');
    out
}

#[derive(Clone, Debug)]
struct Entry {
    dir: String,
    json: Json,
}

impl Entry {
    fn str_field(&self, key: &str) -> &str {
        self.json.get(key).and_then(Json::as_str).unwrap_or("")
    }

    fn approx(&self) -> bool {
        self.json.get("approximate").and_then(Json::as_bool) == Some(true)
    }

    fn images(&self) -> &[Json] {
        self.json
            .get("images")
            .and_then(Json::as_array)
            .unwrap_or(&[])
    }

    fn sort_key(&self) -> (&str, &str, &str) {
        (self.str_field("date"), self.str_field("time"), self.dir.as_str())
    }
}

fn load_entries(gallery: &Path) -> Result<Vec<Entry>, String> {
    let mut entries = Vec::new();
    if !gallery.is_dir() {
        return Ok(entries);
    }
    let mut dirs = Vec::new();
    for item in std::fs::read_dir(gallery).map_err(|e| format!("{}: {e}", gallery.display()))? {
        let item = item.map_err(|e| e.to_string())?;
        dirs.push(item.path());
    }
    dirs.sort();
    for d in dirs {
        let Some(name) = d.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let f = d.join("entry.json");
        if d.is_dir() && !name.starts_with('.') && f.is_file() {
            let raw = std::fs::read_to_string(&f).map_err(|e| format!("{}: {e}", f.display()))?;
            let json = Json::parse(&raw).map_err(|e| format!("{}: {e}", f.display()))?;
            entries.push(Entry {
                dir: name.to_owned(),
                json,
            });
        }
    }
    Ok(entries)
}

fn earlier_duplicates(
    gallery: &Path,
    exe: &Path,
    entry: &Entry,
    folder: &Path,
    entries: &[Entry],
) -> Result<Vec<(String, String, String)>, String> {
    let key = (entry.str_field("date"), entry.str_field("time"));
    let subject = entry.str_field("subject");
    let mut theirs = Vec::new();
    for e in entries {
        if e.str_field("subject") == subject
            && (e.str_field("date"), e.str_field("time")) < key
        {
            for im in e.images() {
                if let Some(f) = im.get("file").and_then(Json::as_str) {
                    theirs.push((e.dir.clone(), f.to_owned(), gallery.join(&e.dir).join(f)));
                }
            }
        }
    }
    let mut ours = Vec::new();
    for im in entry.images() {
        if let Some(f) = im.get("file").and_then(Json::as_str) {
            ours.push((f.to_owned(), folder.join(f)));
        }
    }
    let mut all_paths: Vec<PathBuf> = theirs.iter().map(|(_, _, p)| p.clone()).collect();
    all_paths.extend(ours.iter().map(|(_, p)| p.clone()));
    let sigs = signatures(exe, &all_paths)?;
    let mut found = Vec::new();
    for (f, p) in ours {
        let p_key = p.to_string_lossy().into_owned();
        let Some(mine) = sigs.get(&p_key) else {
            continue;
        };
        for (d, g, q) in &theirs {
            let q_key = q.to_string_lossy().into_owned();
            if let Some(other) = sigs.get(&q_key) {
                if repeats(mine, other) {
                    found.push((f, d.clone(), g.clone()));
                    break;
                }
            }
        }
    }
    Ok(found)
}

fn esc(text: &str) -> String {
    text.replace('|', "\\|")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn meta_line(e: &Entry) -> String {
    let mut bits = Vec::new();
    let milestone = e.str_field("milestone");
    if !milestone.is_empty() {
        bits.push(milestone.to_owned());
    }
    bits.push(e.str_field("topic").to_owned());
    let adapter = e.str_field("adapter");
    if !adapter.is_empty() && adapter != "n/a" {
        if adapter == "integrated" || adapter == "discrete" {
            bits.push(format!("{adapter} GPU"));
        } else {
            bits.push(adapter.to_owned());
        }
    }
    let commit = e.str_field("commit");
    if !commit.is_empty() {
        bits.push(format!("commit `{commit}`"));
    }
    let source = e.str_field("source");
    if !source.is_empty() {
        bits.push(format!("from `{source}`"));
    }
    let mut when = e.str_field("date").to_owned();
    let time = e.str_field("time");
    if !time.is_empty() {
        when.push(' ');
        when.push_str(time);
    }
    if e.approx() {
        when = format!("about {when}");
    }
    let date_source = e.str_field("date_source");
    if !date_source.is_empty() {
        when = format!("{when} ({date_source})");
    }
    format!("*{when}* \u{00b7} {}", bits.join(" \u{00b7} "))
}

fn img_tag(e: &Entry, im: &Json, width: u32) -> String {
    let file = im.get("file").and_then(Json::as_str).unwrap_or("");
    let caption = im
        .get("caption")
        .and_then(Json::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| e.str_field("title"));
    let alt = esc(caption);
    format!(
        "<a href=\"{}/{file}\"><img src=\"{}/{file}\" width=\"{width}\" alt=\"{alt}\"></a>",
        e.dir, e.dir
    )
}

fn render_index(gallery: &Path, entries: &[Entry]) -> String {
    let mut sorted = entries.to_vec();
    sorted.sort_by(|a, b| a.sort_key().cmp(&b.sort_key()));
    let total = tree_bytes(gallery);
    let total_images: usize = sorted.iter().map(|e| e.images().len()).sum();
    let mut out: Vec<String> = vec![
        "# Visual history".to_owned(),
        String::new(),
        "Screenshots of Specula's tests, assets and games, dated, so the project's progress can be reviewed".to_owned(),
        "over time: from the first grey test shapes to the refined scenes. Each entry is a folder with small".to_owned(),
        "thumbnails and an `entry.json` (date, milestone, commit, what is shown and what changed, the script that".to_owned(),
        "made it). Full-size originals stay on the machine that took them, in `gallery-full/` of the main".to_owned(),
        "working tree (gitignored).".to_owned(),
        String::new(),
        "This page is generated by `cargo run -p specula-examen -- gallery index`; don't edit it by hand.".to_owned(),
        String::new(),
    ];
    if !sorted.is_empty() {
        out.push(format!(
            "**{} entries**, {total_images} images, {} to {}, {:.1} MiB in this folder (budget {} MiB).",
            sorted.len(),
            sorted[0].str_field("date"),
            sorted[sorted.len() - 1].str_field("date"),
            total as f64 / 1024.0 / 1024.0,
            TOTAL_BUDGET / 1024 / 1024
        ));
        out.push(String::new());
    }
    out.push("- [By subject](#by-subject)".to_owned());
    out.push("- [Newest first](#newest-first)".to_owned());
    out.push("- [Gallery: adding entries](#gallery-adding-entries)".to_owned());
    out.push(String::new());
    out.push("## By subject".to_owned());
    out.push(String::new());
    out.push("Each subject from its first capture to its latest, oldest first.".to_owned());
    out.push(String::new());
    for &(key, heading, desc) in SUBJECTS {
        let group: Vec<&Entry> = sorted.iter().filter(|e| e.str_field("subject") == key).collect();
        if group.is_empty() {
            continue;
        }
        out.push(format!("### {heading}"));
        out.push(String::new());
        out.push(desc.to_owned());
        out.push(String::new());
        out.push("| When | Shown | What changed |".to_owned());
        out.push("|---|---|---|".to_owned());
        for e in group {
            let when = format!(
                "{}{}",
                if e.approx() { "about " } else { "" },
                e.str_field("date")
            );
            let lead = &e.images()[0];
            let more = if e.images().len() > 1 {
                format!(" (+{})", e.images().len() - 1)
            } else {
                String::new()
            };
            out.push(format!(
                "| {when}<br>{} | {} | **[{}]({}/entry.json)**{more}: {} |",
                esc(e.str_field("milestone")),
                img_tag(e, lead, 240),
                esc(e.str_field("title")),
                e.dir,
                esc(e.str_field("note"))
            ));
        }
        out.push(String::new());
    }
    out.push("## Newest first".to_owned());
    out.push(String::new());
    for e in sorted.iter().rev() {
        out.push(format!("### {}", esc(e.str_field("title"))));
        out.push(String::new());
        out.push(format!("{} \u{00b7} [entry]({}/entry.json)", meta_line(e), e.dir));
        out.push(String::new());
        out.push(esc(e.str_field("note")));
        out.push(String::new());
        out.push("<p>".to_owned());
        let w = if e.images().len() > 2 { 200 } else { 320 };
        for im in e.images() {
            out.push(img_tag(e, im, w));
        }
        out.push("</p>".to_owned());
        let captions: Vec<String> = e
            .images()
            .iter()
            .enumerate()
            .filter_map(|(i, im)| {
                im.get("caption")
                    .and_then(Json::as_str)
                    .filter(|c| !c.is_empty())
                    .map(|c| format!("{}. {}", i + 1, esc(c)))
            })
            .collect();
        if !captions.is_empty() {
            out.push(String::new());
            out.push(format!("<sub>{}</sub>", captions.join(" ")));
        }
        out.push(String::new());
    }
    out.push("## Gallery: adding entries".to_owned());
    out.push(String::new());
    out.push("After any live run (window check, playtest, asset or animation check, a new scene), add a few".to_owned());
    out.push("representative captures, so the history keeps growing as the engine and games improve:".to_owned());
    out.push(String::new());
    out.push("```".to_owned());
    out.push("cargo run -p specula-examen -- gallery add --date 2026-10-18 --subject sepulcra --topic game \\".to_owned());
    out.push("    --title \"Sepulcra: boss wave\" --note \"What is shown; what changed since the last entry.\" \\".to_owned());
    out.push("    --milestone M3 --commit <sha> --adapter integrated --source \"examen live --only sepulcra_play_check\" \\".to_owned());
    out.push("    path/to/05-boss.png::\"Boss wave\" path/to/06-end.png::\"The end\"".to_owned());
    out.push("```".to_owned());
    out.push(String::new());
    out.push("- **Pick, don't dump.** Two to six frames per entry: the ones that show what changed. For repeated runs".to_owned());
    out.push("  of one script keep the first, the latest and the visibly different ones.".to_owned());
    out.push("- **Look first.** Open every image before adding it; leave out black or broken frames, or say in the".to_owned());
    out.push("  note that the entry shows a failure.".to_owned());
    out.push("- **Honest dates.** Use the date the capture was made (commit date, file time or the run id in the".to_owned());
    out.push("  capture folder, which is a Unix time). Pass `--approximate` and a `--date-source` when unsure.".to_owned());
    out.push("- **Notes say what changed** since the subject's previous entry, in a sentence or two. `add` warns".to_owned());
    out.push("  when a thumbnail repeats an earlier entry of the same subject: leave it out and write".to_owned());
    out.push("  \"unchanged since <entry>\" instead (`cargo run -p specula-examen -- gallery dupes` lists repeats).".to_owned());
    out.push("- **Committed entries are history.** Don't rebuild them: `drop ENTRY FILE...` removes thumbnails, and".to_owned());
    out.push("  `add --force-replace` (which keeps the old originals) is for mistakes caught before a commit, since".to_owned());
    out.push("  replaced thumbnails stay in git history.".to_owned());
    out.push(format!(
        "- **Budgets:** {} KiB per image, {} KiB per entry, {} MiB for the gallery. `cargo run -p specula-examen -- gallery check` and",
        IMAGE_BUDGET / 1024,
        ENTRY_BUDGET / 1024,
        TOTAL_BUDGET / 1024 / 1024
    ));
    out.push("  `crates/specula/tests/gallery.rs` enforce them. Thumbnails are JPEG (`--png` for pixel art).".to_owned());
    out.push("- Subjects and topics are listed by `cargo run -p specula-examen -- gallery subjects`; add a subject to".to_owned());
    out.push("  `SUBJECTS` in `tools/examen/src/gallery.rs` when a new kind of work starts.".to_owned());
    out.push(String::new());
    out.join("\n")
}

fn write_index(gallery: &Path) -> Result<(), String> {
    let entries = load_entries(gallery)?;
    let readme = gallery.join("README.md");
    std::fs::write(&readme, render_index(gallery, &entries))
        .map_err(|e| format!("{}: {e}", readme.display()))?;
    println!("wrote docs/gallery/README.md ({} entries)", entries.len());
    Ok(())
}

struct CleanupDirs(Vec<PathBuf>);

impl Drop for CleanupDirs {
    fn drop(&mut self) {
        for d in &self.0 {
            let _ = std::fs::remove_dir_all(d);
        }
    }
}

fn cmd_add(repo: &Path, mut args: Args) -> Result<(), String> {
    let date = args.value("--date")?.ok_or_else(|| "--date is required".to_owned())?;
    let time = args.value("--time")?.unwrap_or_default();
    let date_source = args.value("--date-source")?.unwrap_or_default();
    let approximate = args.flag("--approximate");
    let subject = args.value("--subject")?.ok_or_else(|| "--subject is required".to_owned())?;
    let topic = args.value("--topic")?.ok_or_else(|| "--topic is required".to_owned())?;
    let title = args.value("--title")?.ok_or_else(|| "--title is required".to_owned())?;
    let note = args.value("--note")?.ok_or_else(|| "--note is required".to_owned())?;
    let milestone = args.value("--milestone")?.unwrap_or_default();
    let commit = args.value("--commit")?.unwrap_or_default();
    let adapter = args.value("--adapter")?.unwrap_or_default();
    let source = args.value("--source")?.unwrap_or_default();
    let slug_arg = args.value("--slug")?.unwrap_or_default();
    let force_replace = args.flag("--force-replace");
    let width = args.number("--width", WIDTH)?;
    let quality = args.number("--quality", 82)?;
    let png = args.flag("--png");
    let thumb_arg = args.value("--thumb")?.unwrap_or_default();
    let no_index = args.flag("--no-index");
    let file_specs = args.rest();

    if !valid_date(&date) {
        return Err(format!("--date {date:?} is not YYYY-MM-DD"));
    }
    if !time.is_empty() && !valid_time(&time) {
        return Err(format!("--time {time:?} is not HH:MM"));
    }
    if !known_subject(&subject) {
        return Err(format!(
            "--subject {subject:?} is not one of {} (add new ones to SUBJECTS in gallery.rs)",
            subject_keys()
        ));
    }
    if !TOPICS.contains(&topic.as_str()) {
        return Err(format!("--topic {topic:?} is not one of {}", TOPICS.join(", ")));
    }
    if !adapter.is_empty() && !ADAPTERS.contains(&adapter.as_str()) {
        return Err(format!("--adapter {adapter:?} is not one of {}", ADAPTERS.join(", ")));
    }
    if !(16..=1024).contains(&width) {
        return Err("--width must be 16..1024".to_owned());
    }
    let slug = if slug_arg.is_empty() {
        slugify(&title)
    } else {
        slug_arg
    };
    if !valid_slug(&slug) {
        return Err(format!(
            "--slug {slug:?} must be lowercase letters, digits and single dashes, at most {MAX_SLUG} characters"
        ));
    }
    let name = format!("{date}-{slug}");
    let gallery = gallery_dir(repo);
    let full_base = full_root(repo)?;
    let folder = gallery.join(&name);
    let full = full_base.join(&name);
    if !inside(&folder, &gallery) || !inside(&full, &full_base) {
        return Err(format!("entry name {name:?} escapes the gallery"));
    }
    if folder.exists() && !force_replace {
        let rel = folder.strip_prefix(repo).unwrap_or(&folder);
        return Err(format!(
            "{} exists. Pick another --slug, or pass --force-replace to rebuild it (its old thumbnails stay in git history, so the repo grows; prefer `drop` to remove images)",
            rel.display()
        ));
    }
    let mut files = Vec::new();
    for spec in file_specs {
        let (path_s, caption) = match spec.split_once("::") {
            Some((p, c)) => (p, c.trim().to_owned()),
            None => (spec.as_str(), String::new()),
        };
        let p = PathBuf::from(path_s);
        if !p.is_file() {
            return Err(format!("no such file: {path_s}"));
        }
        files.push((p, caption));
    }
    if files.is_empty() {
        return Err("no files to add".to_owned());
    }

    let exe = thumb_exe(repo, &thumb_arg)?;
    let old_bytes = tree_bytes(&folder);
    let tmp = std::env::temp_dir().join(format!("gallery-{}-{}", std::process::id(), stamp_now()));
    let staged_full = full_base.join(format!(".{name}.new"));
    let staged_thumbs = gallery.join(format!(".{name}.new"));
    let _cleanup = CleanupDirs(vec![tmp.clone(), staged_full.clone(), staged_thumbs.clone()]);

    let src_dir = tmp.join("src");
    std::fs::create_dir_all(&src_dir).map_err(|e| format!("{}: {e}", src_dir.display()))?;
    let mut copies = Vec::new();
    for (i, (p, caption)) in files.iter().enumerate() {
        let raw_name = p
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| format!("non-UTF-8 filename: {}", p.display()))?;
        let original = strip_two_digit_prefix(raw_name).to_owned();
        let copy_path = src_dir.join(format!("{:02}-{original}", i + 1));
        std::fs::copy(p, &copy_path)
            .map_err(|e| format!("{} -> {}: {e}", p.display(), copy_path.display()))?;
        copies.push((copy_path, original, caption.clone()));
    }

    let thumbs_dir = tmp.join("thumbs");
    std::fs::create_dir_all(&thumbs_dir).map_err(|e| format!("{}: {e}", thumbs_dir.display()))?;
    let mut images = Vec::new();
    for (i, (c, original, caption)) in copies.iter().enumerate() {
        let stem = Path::new(original)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("img");
        let ext = if png { ".png" } else { ".jpg" };
        let out_path = thumbs_dir.join(format!("{:02}-{}{ext}", i + 1, slugify(stem)));
        let rows = run_thumb(
            &exe,
            &[
                c.to_string_lossy().into_owned(),
                out_path.to_string_lossy().into_owned(),
                width.to_string(),
                "--quality".to_owned(),
                quality.to_string(),
                "--max-bytes".to_owned(),
                IMAGE_BUDGET.to_string(),
            ],
            false,
        )?;
        let info = rows.last().ok_or_else(|| "thumb returned no output".to_owned())?;
        let written = PathBuf::from(
            info.get("out")
                .and_then(Json::as_str)
                .ok_or_else(|| format!("thumb output missing out: {info}"))?,
        );
        let bytes = info.get("bytes").and_then(Json::as_u64).unwrap_or(0);
        let w = info.get("width").and_then(Json::as_u64).unwrap_or(0);
        let h = info.get("height").and_then(Json::as_u64).unwrap_or(0);
        let written_name = written
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_owned();
        if bytes > IMAGE_BUDGET {
            return Err(format!(
                "{written_name} is {bytes} bytes, over the {IMAGE_BUDGET}-byte image budget (smaller --width)"
            ));
        }
        if h > MAX_THUMB_HEIGHT {
            return Err(format!(
                "{original} makes a {h} px tall thumbnail (limit {MAX_THUMB_HEIGHT}): crop it or use a smaller --width"
            ));
        }
        if info.get("format").and_then(Json::as_str) == Some("png") && !png {
            println!("note: {original} kept as PNG (JPEG couldn't keep its detail)");
        }
        images.push(Json::obj([
            ("file", Json::from(written_name)),
            ("caption", Json::from(caption.as_str())),
            ("original", Json::from(original.as_str())),
            ("width", Json::Num(w as f64)),
            ("height", Json::Num(h as f64)),
            ("bytes", Json::Num(bytes as f64)),
        ]));
    }

    let entry_json = Json::obj([
        ("date", Json::from(date.as_str())),
        ("time", Json::from(time.as_str())),
        ("date_source", Json::from(date_source.as_str())),
        ("approximate", Json::Bool(approximate)),
        ("milestone", Json::from(milestone.as_str())),
        ("commit", Json::from(commit.as_str())),
        ("subject", Json::from(subject.as_str())),
        ("topic", Json::from(topic.as_str())),
        ("title", Json::from(title.as_str())),
        ("note", Json::from(note.as_str())),
        ("source", Json::from(source.as_str())),
        ("adapter", Json::from(adapter.as_str())),
        ("images", Json::Arr(images.clone())),
    ]);
    let entry_path = thumbs_dir.join("entry.json");
    std::fs::write(&entry_path, json_ascii_pretty(&entry_json))
        .map_err(|e| format!("{}: {e}", entry_path.display()))?;
    let new_bytes = tree_bytes(&thumbs_dir);
    if new_bytes > ENTRY_BUDGET {
        return Err(format!(
            "{name} is {new_bytes} bytes, over the {ENTRY_BUDGET}-byte entry budget: pick fewer images"
        ));
    }
    let others: Vec<Entry> = load_entries(&gallery)?
        .into_iter()
        .filter(|e| e.dir != name)
        .collect();
    let total: u64 = others.iter().map(|e| tree_bytes(&gallery.join(&e.dir))).sum::<u64>() + new_bytes;
    if total > TOTAL_BUDGET {
        return Err(format!(
            "the gallery would be {total} bytes, over its {TOTAL_BUDGET}-byte budget"
        ));
    }
    let entry_obj = Entry {
        dir: name.clone(),
        json: entry_json,
    };
    for (f, d, g) in earlier_duplicates(&gallery, &exe, &entry_obj, &thumbs_dir, &others)? {
        println!("warning: {f} repeats {d}/{g}: leave it out and say 'unchanged since {d}' in the note");
    }

    let _ = std::fs::remove_dir_all(&staged_full);
    copy_dir_recursive(&src_dir, &staged_full)?;
    if full.exists() {
        let stamp = stamp_now();
        let backup = full_base.join(format!("{name}.replaced-{stamp}"));
        std::fs::rename(&full, &backup)
            .map_err(|e| format!("{} -> {}: {e}", full.display(), backup.display()))?;
        println!("kept the previous originals as {name}.replaced-{stamp}");
    }
    std::fs::rename(&staged_full, &full)
        .map_err(|e| format!("{} -> {}: {e}", staged_full.display(), full.display()))?;

    let _ = std::fs::remove_dir_all(&staged_thumbs);
    copy_dir_recursive(&thumbs_dir, &staged_thumbs)?;
    if folder.exists() {
        std::fs::remove_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    }
    std::fs::rename(&staged_thumbs, &folder)
        .map_err(|e| format!("{} -> {}: {e}", staged_thumbs.display(), folder.display()))?;

    let delta = new_bytes as i64 - old_bytes as i64;
    let extra = if old_bytes > 0 {
        " (whose thumbnails stay in git history)"
    } else {
        ""
    };
    println!(
        "added {name}: {} image(s), {new_bytes} bytes in the tree, {delta:+} bytes against the previous version{extra}; originals in {}",
        images.len(),
        full.display()
    );
    if !no_index {
        write_index(&gallery)?;
    }
    Ok(())
}

fn cmd_drop(repo: &Path, mut args: Args) -> Result<(), String> {
    let note = args.value("--note")?.unwrap_or_default();
    let mut rest = args.rest();
    if rest.len() < 2 {
        return Err("usage: examen gallery drop ENTRY FILE... [--note TEXT]".to_owned());
    }
    let entry_name = rest.remove(0);
    let drop_files: BTreeSet<String> = rest.into_iter().collect();
    let gallery = gallery_dir(repo);
    let folder = gallery.join(&entry_name);
    let entry_file = folder.join("entry.json");
    if !valid_entry_name(&entry_name) || !inside(&folder, &gallery) || !entry_file.is_file() {
        return Err(format!("no entry {entry_name:?} in docs/gallery"));
    }
    let raw = std::fs::read_to_string(&entry_file)
        .map_err(|e| format!("{}: {e}", entry_file.display()))?;
    let mut entry = Json::parse(&raw).map_err(|e| format!("{}: {e}", entry_file.display()))?;
    let imgs: Vec<Json> = entry
        .get("images")
        .and_then(Json::as_array)
        .map(<[Json]>::to_vec)
        .unwrap_or_default();
    let names: BTreeSet<String> = imgs
        .iter()
        .filter_map(|im| im.get("file").and_then(Json::as_str).map(str::to_owned))
        .collect();
    let unknown: Vec<&String> = drop_files.iter().filter(|f| !names.contains(*f)).collect();
    if !unknown.is_empty() {
        return Err(format!("{entry_name} has no images {unknown:?}; it has {names:?}"));
    }
    let keep: Vec<Json> = imgs
        .into_iter()
        .filter(|im| {
            im.get("file")
                .and_then(Json::as_str)
                .is_some_and(|f| !drop_files.contains(f))
        })
        .collect();
    if keep.is_empty() {
        return Err("an entry keeps at least one image".to_owned());
    }
    let before = tree_bytes(&folder);
    entry.set("images", Json::Arr(keep));
    if !note.is_empty() {
        entry.set("note", Json::from(note.as_str()));
    }
    std::fs::write(&entry_file, json_ascii_pretty(&entry))
        .map_err(|e| format!("{}: {e}", entry_file.display()))?;
    for f in &drop_files {
        let p = folder.join(f);
        std::fs::remove_file(&p).map_err(|e| format!("{}: {e}", p.display()))?;
    }
    let delta = tree_bytes(&folder) as i64 - before as i64;
    println!(
        "dropped {} image(s) from {entry_name}: {delta:+} bytes in the tree (originals untouched)",
        drop_files.len()
    );
    write_index(&gallery)
}

fn cmd_dupes(repo: &Path, mut args: Args) -> Result<(), String> {
    let thumb_arg = args.value("--thumb")?.unwrap_or_default();
    args.done()?;
    let exe = thumb_exe(repo, &thumb_arg)?;
    let gallery = gallery_dir(repo);
    let mut entries = load_entries(&gallery)?;
    entries.sort_by(|a, b| a.sort_key().cmp(&b.sort_key()));
    let mut n = 0usize;
    for e in &entries {
        for (f, d, g) in earlier_duplicates(&gallery, &exe, e, &gallery.join(&e.dir), &entries)? {
            println!("{}/{f} repeats {d}/{g}", e.dir);
            n += 1;
        }
    }
    println!("{n} repeated thumbnail(s)");
    Ok(())
}

fn check_gallery_dir(gallery: &Path) -> Result<(Vec<String>, String), String> {
    let mut problems = Vec::new();
    let entries = load_entries(gallery)?;
    if gallery.is_dir() {
        let mut items: Vec<PathBuf> = std::fs::read_dir(gallery)
            .map_err(|e| format!("{}: {e}", gallery.display()))?
            .flatten()
            .map(|e| e.path())
            .collect();
        items.sort();
        for p in items {
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            if name.starts_with('.') {
                problems.push(format!(
                    "{name}: a hidden file or folder (a staging leftover from an interrupted add? remove it)"
                ));
            } else if p.is_file() && name != "README.md" {
                problems.push(format!(
                    "{name}: only README.md and entry folders belong at the top of docs/gallery"
                ));
            } else if p.is_dir() && !p.join("entry.json").is_file() {
                problems.push(format!(
                    "{name}/: a folder without entry.json (an interrupted add? remove it)"
                ));
            }
        }
    }
    for e in &entries {
        let d = gallery.join(&e.dir);
        let missing: Vec<&str> = ENTRY_KEYS
            .iter()
            .copied()
            .filter(|k| e.json.get(k).is_none())
            .collect();
        if !missing.is_empty() {
            problems.push(format!("{}: entry.json lacks {missing:?}", e.dir));
        }
        let date = e.str_field("date");
        if !valid_date(date) {
            problems.push(format!("{}: date {date:?} is not YYYY-MM-DD", e.dir));
        }
        if !valid_entry_name(&e.dir) || !e.dir.starts_with(&format!("{date}-")) {
            problems.push(format!(
                "{}: folder must be <date>-<slug> with its own date {date}",
                e.dir
            ));
        }
        let subject = e.str_field("subject");
        if !known_subject(subject) {
            problems.push(format!("{}: unknown subject {subject:?}", e.dir));
        }
        if e.images().is_empty() {
            problems.push(format!("{}: no images", e.dir));
        }
        let listed: BTreeSet<String> = e
            .images()
            .iter()
            .filter_map(|im| im.get("file").and_then(Json::as_str).map(str::to_owned))
            .collect();
        let mut on_disk = BTreeSet::new();
        for item in std::fs::read_dir(&d)
            .map_err(|err| format!("{}: {err}", d.display()))?
            .flatten()
        {
            let p = item.path();
            let name = item.file_name().to_string_lossy().into_owned();
            if p.is_dir() {
                problems.push(format!("{}/{name}/: entries hold no folders", e.dir));
            } else if name != "entry.json" {
                if let Ok(meta) = p.metadata() {
                    if meta.len() > IMAGE_BUDGET {
                        problems.push(format!(
                            "{}/{name}: {} bytes > {IMAGE_BUDGET}",
                            e.dir,
                            meta.len()
                        ));
                    }
                }
                on_disk.insert(name);
            }
        }
        if listed != on_disk {
            let extra: Vec<&String> = on_disk.difference(&listed).collect();
            let absent: Vec<&String> = listed.difference(&on_disk).collect();
            problems.push(format!(
                "{}: files on disk {extra:?} not listed, listed {absent:?} missing",
                e.dir
            ));
        }
        let size = tree_bytes(&d);
        if size > ENTRY_BUDGET {
            problems.push(format!("{}: {size} bytes > {ENTRY_BUDGET}", e.dir));
        }
    }
    let grand = tree_bytes(gallery);
    if grand > TOTAL_BUDGET {
        problems.push(format!("gallery: {grand} bytes > {TOTAL_BUDGET}"));
    }
    let readme = gallery.join("README.md");
    let expected = render_index(gallery, &entries);
    let ok_readme = std::fs::read_to_string(&readme)
        .map(|s| s.replace("\r\n", "\n") == expected)
        .unwrap_or(false);
    if !ok_readme {
        problems.push(
            "docs/gallery/README.md is out of date: run cargo run -p specula-examen -- gallery index".to_owned(),
        );
    }
    let total_images: usize = entries.iter().map(|e| e.images().len()).sum();
    let mut dates: Vec<&str> = entries.iter().map(|e| e.str_field("date")).collect();
    dates.sort_unstable();
    let summary = if dates.is_empty() {
        format!("{} entries, {total_images} images, {grand} bytes in docs/gallery", entries.len())
    } else {
        format!(
            "{} entries, {total_images} images, {grand} bytes in docs/gallery, {} to {}",
            entries.len(),
            dates[0],
            dates[dates.len() - 1]
        )
    };
    Ok((problems, summary))
}

fn cmd_check(repo: &Path, args: Args) -> Result<i32, String> {
    args.done()?;
    let (problems, summary) = check_gallery_dir(&gallery_dir(repo))?;
    for p in &problems {
        println!("problem: {p}");
    }
    println!("{summary}");
    Ok(if problems.is_empty() { 0 } else { 1 })
}

fn cmd_subjects(repo: &Path, args: Args) -> Result<(), String> {
    args.done()?;
    for &(k, h, d) in SUBJECTS {
        println!("{k:14} {h}: {d}");
    }
    println!("topics: {}", TOPICS.join(", "));
    println!("adapters: {}", ADAPTERS.join(", "));
    println!("originals go to: {}", full_root(repo)?.display());
    Ok(())
}

fn cmd_list(repo: &Path, mut args: Args) -> Result<(), String> {
    let subject = args.value("--subject")?;
    args.done()?;
    let gallery = gallery_dir(repo);
    let mut entries = load_entries(&gallery)?;
    entries.sort_by(|a, b| a.sort_key().cmp(&b.sort_key()));
    let mut shown = 0usize;
    for e in &entries {
        if let Some(ref s) = subject {
            if e.str_field("subject") != s.as_str() {
                continue;
            }
        }
        let bytes = tree_bytes(&gallery.join(&e.dir));
        println!(
            "{}  {:12}  {} img  {:>7} B  {}",
            e.dir,
            e.str_field("subject"),
            e.images().len(),
            bytes,
            e.str_field("title")
        );
        shown += 1;
    }
    println!("{shown} entries");
    Ok(())
}

pub fn main(args: Args) -> i32 {
    let mut words = args.rest();
    if words.is_empty() || matches!(words[0].as_str(), "--help" | "-h" | "help") {
        print!("{HELP}");
        return if words.is_empty() { 1 } else { 0 };
    }
    let sub = words.remove(0);
    let sub_args = Args::new(words);
    let repo = root();
    let result: Result<i32, String> = match sub.as_str() {
        "add" => cmd_add(&repo, sub_args).map(|()| 0),
        "drop" => cmd_drop(&repo, sub_args).map(|()| 0),
        "dupes" => cmd_dupes(&repo, sub_args).map(|()| 0),
        "index" => sub_args.done().and_then(|()| write_index(&gallery_dir(&repo))).map(|()| 0),
        "check" => cmd_check(&repo, sub_args),
        "subjects" => cmd_subjects(&repo, sub_args).map(|()| 0),
        "list" => cmd_list(&repo, sub_args).map(|()| 0),
        other => Err(format!("unknown gallery command {other:?}\n{HELP}")),
    };
    match result {
        Ok(code) => code,
        Err(e) => {
            println!("gallery: {e}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_dates_times_slugs_and_entry_names() {
        assert!(valid_date("2026-10-18"));
        assert!(valid_date("2024-02-29"));
        assert!(!valid_date("2026-02-29"));
        assert!(!valid_date("20261018"));
        assert!(!valid_date("2026-13-01"));
        assert!(!valid_date("2026-00-10"));

        assert!(valid_time("00:00"));
        assert!(valid_time("23:59"));
        assert!(!valid_time("24:00"));
        assert!(!valid_time("12:60"));
        assert!(!valid_time("9:30"));

        assert!(valid_slug("sepulcra-now"));
        assert!(!valid_slug("Sepulcra"));
        assert!(!valid_slug("a--b"));
        assert!(!valid_slug("-a"));
        assert!(!valid_slug(&"a".repeat(MAX_SLUG + 1)));

        assert!(valid_entry_name("2026-10-18-sepulcra-now"));
        assert!(!valid_entry_name("2026-10-18-"));
        assert!(!valid_entry_name("20261018-abc"));
    }

    #[test]
    fn slugify_and_prefix_strip_match_script() {
        assert_eq!(slugify("Sepulcra's HUD: Wave 3!"), "sepulcra-s-hud-wave-3");
        assert_eq!(slugify("!!!"), "entry");
        assert_eq!(strip_two_digit_prefix("01-frame_00001.png"), "frame_00001.png");
        assert_eq!(strip_two_digit_prefix("frame_00001.png"), "frame_00001.png");
        assert_eq!(strip_two_digit_prefix("1-frame.png"), "1-frame.png");
    }

    #[test]
    fn json_ascii_pretty_escapes_non_ascii_and_uses_two_spaces() {
        let j = Json::obj([
            ("a", Json::from("caf\u{00e9}")),
            ("b", Json::arr([Json::Num(1.0), Json::Bool(true)])),
        ]);
        let s = json_ascii_pretty(&j);
        assert!(s.contains("\"a\": \"caf\\u00e9\""));
        assert!(s.ends_with('\n'));
        assert!(s.is_ascii());
    }

    #[test]
    fn signatures_and_repeats_match_threshold() {
        let hex = "10".repeat(64);
        let a = parse_sig(&hex).unwrap();
        let mut b = a.clone();
        b[10] = 0x11;
        assert!(repeats(&a, &b));
        b[10] = 0x12;
        assert!(!repeats(&a, &b));
        assert!(parse_sig("short").is_none());
    }

    #[test]
    fn meta_line_and_escape_match_readme_format() {
        assert_eq!(esc("a|b<c>d"), "a\\|b&lt;c&gt;d");
        let e = Entry {
            dir: "2026-10-18-test".to_owned(),
            json: Json::obj([
                ("date", Json::from("2026-10-18")),
                ("time", Json::from("09:58")),
                ("date_source", Json::from("run id")),
                ("approximate", Json::Bool(false)),
                ("milestone", Json::from("M3")),
                ("commit", Json::from("ee02487")),
                ("subject", Json::from("sepulcra")),
                ("topic", Json::from("game")),
                ("title", Json::from("Test title")),
                ("note", Json::from("Note text.")),
                ("source", Json::from("scripts/sepulcra_play.py")),
                ("adapter", Json::from("integrated")),
                ("images", Json::arr([] as [Json; 0])),
            ]),
        };
        assert_eq!(
            meta_line(&e),
            "*2026-10-18 09:58 (run id)* \u{00b7} M3 \u{00b7} game \u{00b7} integrated GPU \u{00b7} commit `ee02487` \u{00b7} from `scripts/sepulcra_play.py`"
        );
    }

    #[test]
    fn check_gallery_dir_accepts_valid_entry_and_flags_stale_readme() {
        let dir = std::env::temp_dir().join(format!("examen-gallery-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let entry_dir = dir.join("2026-10-18-demo");
        std::fs::create_dir_all(&entry_dir).unwrap();
        std::fs::write(entry_dir.join("01-shot.jpg"), b"fake").unwrap();
        let entry_json = Json::obj([
            ("date", Json::from("2026-10-18")),
            ("time", Json::from("")),
            ("date_source", Json::from("test")),
            ("approximate", Json::Bool(false)),
            ("milestone", Json::from("M6")),
            ("commit", Json::from("abc1234")),
            ("subject", Json::from("sepulcra")),
            ("topic", Json::from("game")),
            ("title", Json::from("Demo")),
            ("note", Json::from("Initial demo.")),
            ("source", Json::from("test")),
            ("adapter", Json::from("n/a")),
            (
                "images",
                Json::arr([Json::obj([
                    ("file", Json::from("01-shot.jpg")),
                    ("caption", Json::from("Shot")),
                    ("original", Json::from("shot.png")),
                    ("width", Json::Num(640.0)),
                    ("height", Json::Num(360.0)),
                    ("bytes", Json::Num(4.0)),
                ])]),
            ),
        ]);
        std::fs::write(entry_dir.join("entry.json"), json_ascii_pretty(&entry_json)).unwrap();
        let entries = load_entries(&dir).unwrap();
        std::fs::write(dir.join("README.md"), render_index(&dir, &entries)).unwrap();

        let (problems, _) = check_gallery_dir(&dir).unwrap();
        assert!(problems.is_empty(), "unexpected problems: {problems:?}");

        std::fs::write(dir.join("README.md"), "stale\n").unwrap();
        let (problems, _) = check_gallery_dir(&dir).unwrap();
        assert!(problems.iter().any(|p| p.contains("README.md is out of date")));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
