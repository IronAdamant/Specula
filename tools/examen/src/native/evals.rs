//! Specula agent evals runner in pure Rust (ported from `scripts/evals.py` and
//! `scripts/evals_test.py`; design in `docs/design/EVALS.md`).
//!
//! Each task (`evals/<set>/<id>.json`) is data: the engine and game it needs, setup calls, the
//! brief an agent receives, the tools it may use, verifiers (tool calls, playtests, files,
//! transcripts, geometry, world diffs, tick series), a reference solution (must pass), and a
//! broken solution plus cheats (must fail).
//!
//! `evals_check` performs BOTH:
//! 1. `--check` validation pass over every task in `evals/public/` and `evals/heldout/`;
//! 2. `--reference` live pass executing every task's reference solution in parallel across
//!    3 workers using ports `cx.port + 1 ..= cx.port + 3`, writing scrubbed transcripts,
//!    journals, and `report.json` under `cx.out`.
//!
//! Also includes the full `Proxy` HTTP/1.1 loopback proxy (screening duplicate keys, non-JSON
//! constants, invalid JSON-RPC IDs, `playtest_run` inline-spec tool filtering, `eval_done`,
//! call limits, `Accept: application/json`, and SSE-to-JSON conversion) and all unit tests
//! ported from `scripts/evals_test.py`.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use specula_core::Json;

use super::mcp::{
    copy_tree, detailed, exe_path, first_text, parse_url, raw_post, remove_tree, reply_of,
    server_up, url_for, Mcp, ProcEngine,
};
use super::Cx;
use crate::run::{root, stop_tree, target_dir};

const EVAL_FORMAT: u64 = 1;
const SETS: &[&str] = &["public", "heldout"];

const TASK_KEYS: &[&str] = &[
    "eval",
    "id",
    "title",
    "set",
    "area",
    "summary",
    "game",
    "engine_args",
    "engine_cwd",
    "needs",
    "files",
    "solver_role",
    "setup",
    "actors",
    "brief",
    "tools",
    "limits",
    "verify",
    "reference",
    "broken",
    "cheats",
    "notes",
];
const STEP_KEYS: &[&str] = &[
    "call",
    "args",
    "args_files",
    "as",
    "expect",
    "expect_files",
    "expect_error",
    "save",
    "select",
    "label",
    "wait_until",
    "write",
    "text",
    "text_file",
    "repeat",
    "every_s",
    "timeout_s",
    "note",
];
const VERIFY_KEYS: &[&str] = &[
    "name",
    "call",
    "args",
    "args_files",
    "as",
    "expect",
    "expect_files",
    "expect_error",
    "save",
    "select",
    "playtest",
    "file",
    "transcript",
    "geometry",
    "world_diff",
    "series",
];
const VERIFY_KINDS: &[&str] = &[
    "call",
    "playtest",
    "file",
    "transcript",
    "geometry",
    "world_diff",
    "series",
];
const CHEAT_KEYS: &[&str] = &["id", "note", "steps"];
const GEOMETRY_KINDS: &[&str] = &["min_gap", "facing", "size", "world_size"];
const DIFF_IGNORE: &[&str] = &[
    "version",
    "modified_by",
    "created_by",
    "world_position",
    "bounds",
    "model_state",
    "journal",
    "children",
];
const MAX_SNAPSHOT_ENTITIES: usize = 20_000;
const ACTOR_KEYS: &[&str] = &["name", "watch", "do", "every_s", "once"];
const LIMIT_KEYS: &[&str] = &["calls", "wall_s"];
const MAX_CALLS_DEFAULT: usize = 200;
const MAX_WALL_DEFAULT: f64 = 900.0;
const ARGS_QUOTE: usize = 2000;
const MAX_FULL_LINES: usize = 5000;
const ALWAYS_ALLOWED: &[&str] = &["agent_hello", "engine_info"];
const ROLE_WORDS: &[&str] = &["lead", "reviewer", "owner", "director"];
const MATCH_KEYS: &[&str] = &[
    "eq", "ne", "lt", "lte", "gt", "gte", "in", "exists", "contains", "near", "tol",
];
const START_TIMEOUT: Duration = Duration::from_secs(60);
const STOP_TIMEOUT: Duration = Duration::from_secs(30);

fn evals_dir() -> PathBuf {
    root().join("evals")
}

fn answer_quote() -> usize {
    std::env::var("EVALS_ANSWER_QUOTE")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(600)
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
}

fn game_exe_name(game: Option<&str>) -> Option<&'static str> {
    match game {
        None => Some("specula"),
        Some("sepulcra") => Some("sepulcra"),
        Some(_) => None,
    }
}

fn to_ascii(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_ascii() { c } else { '?' })
        .collect()
}

fn round_n(v: f64, places: i32) -> f64 {
    let f = 10f64.powi(places);
    (v * f).round() / f
}

fn path_to_slash(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

/// Computes `target` relative to `base` with forward slashes (handles Windows `\\?\` prefix).
fn relative_slash(target: &Path, base: &Path) -> String {
    if let Ok(rel) = target.strip_prefix(base) {
        return path_to_slash(rel);
    }
    let t_str = path_to_slash(target);
    let b_str = path_to_slash(base);
    let t = t_str.strip_prefix("//?/").unwrap_or(&t_str);
    let b = b_str.strip_prefix("//?/").unwrap_or(&b_str);
    let b_trim = b.trim_end_matches('/');
    if let Some(rest) = t.strip_prefix(b_trim) {
        if rest.is_empty() {
            return ".".to_owned();
        }
        if let Some(r) = rest.strip_prefix('/') {
            return r.to_owned();
        }
    }
    t.to_owned()
}

fn is_within_dir(child: &Path, dir: &Path) -> bool {
    let c = std::fs::canonicalize(child).unwrap_or_else(|_| child.to_path_buf());
    let d = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    if c.starts_with(&d) {
        return true;
    }
    let cs = path_to_slash(&c).to_ascii_lowercase();
    let ds = path_to_slash(&d).to_ascii_lowercase();
    let cs = cs.strip_prefix("//?/").unwrap_or(&cs);
    let ds = ds.strip_prefix("//?/").unwrap_or(&ds).trim_end_matches('/');
    cs == ds || cs.starts_with(&format!("{ds}/"))
}

// --------------------------------------------------------------------------------------------
// Strict JSON validation (rejects duplicate keys and non-integer JSON-RPC IDs)

/// Information gathered while strictly validating raw JSON text before `Json::parse`.
struct StrictInfo {
    id_is_int_or_str: bool,
}

fn parse_json_no_dups(text: &str) -> Result<Json, String> {
    let _ = validate_strict_json(text)?;
    Json::parse(text).map_err(|e| e.to_string())
}

fn validate_strict_json(text: &str) -> Result<StrictInfo, String> {
    let mut checker = StrictChecker {
        b: text.as_bytes(),
        i: 0,
        id_is_int_or_str: false,
    };
    checker.ws();
    checker.value(0, false)?;
    checker.ws();
    if checker.i != checker.b.len() {
        return Err(format!("trailing characters at byte {}", checker.i));
    }
    Ok(StrictInfo {
        id_is_int_or_str: checker.id_is_int_or_str,
    })
}

struct StrictChecker<'a> {
    b: &'a [u8],
    i: usize,
    id_is_int_or_str: bool,
}

impl StrictChecker<'_> {
    fn peek(&self) -> Option<u8> {
        self.b.get(self.i).copied()
    }

    fn ws(&mut self) {
        while let Some(b' ' | b'\t' | b'\n' | b'\r') = self.peek() {
            self.i += 1;
        }
    }

    fn expect_lit(&mut self, lit: &[u8]) -> Result<(), String> {
        if self.b[self.i..].starts_with(lit) {
            self.i += lit.len();
            Ok(())
        } else {
            Err(format!("invalid literal at byte {}", self.i))
        }
    }

    fn value(&mut self, depth: usize, capture_id: bool) -> Result<(), String> {
        if depth > 128 {
            return Err("nesting too deep".to_owned());
        }
        match self.peek() {
            None => Err("unexpected end of input".to_owned()),
            Some(b'n') => self.expect_lit(b"null"),
            Some(b't') => self.expect_lit(b"true"),
            Some(b'f') => self.expect_lit(b"false"),
            Some(b'"') => {
                let _ = self.string()?;
                if capture_id {
                    self.id_is_int_or_str = true;
                }
                Ok(())
            }
            Some(b'[') => {
                self.i += 1;
                self.ws();
                if self.peek() == Some(b']') {
                    self.i += 1;
                    return Ok(());
                }
                loop {
                    self.ws();
                    self.value(depth + 1, false)?;
                    self.ws();
                    match self.peek() {
                        Some(b',') => self.i += 1,
                        Some(b']') => {
                            self.i += 1;
                            return Ok(());
                        }
                        _ => return Err(format!("expected ',' or ']' at byte {}", self.i)),
                    }
                }
            }
            Some(b'{') => {
                self.i += 1;
                self.ws();
                if self.peek() == Some(b'}') {
                    self.i += 1;
                    return Ok(());
                }
                let mut seen: BTreeSet<String> = BTreeSet::new();
                loop {
                    self.ws();
                    if self.peek() != Some(b'"') {
                        return Err(format!("expected string key at byte {}", self.i));
                    }
                    let key = self.string()?;
                    if !seen.insert(key.clone()) {
                        return Err(format!("duplicate key '{key}'"));
                    }
                    self.ws();
                    if self.peek() != Some(b':') {
                        return Err(format!("expected ':' at byte {}", self.i));
                    }
                    self.i += 1;
                    self.ws();
                    let cap = depth == 0 && key == "id";
                    self.value(depth + 1, cap)?;
                    self.ws();
                    match self.peek() {
                        Some(b',') => self.i += 1,
                        Some(b'}') => {
                            self.i += 1;
                            return Ok(());
                        }
                        _ => return Err(format!("expected ',' or '}}' at byte {}", self.i)),
                    }
                }
            }
            Some(b'-' | b'0'..=b'9') => {
                let is_int = self.number()?;
                if capture_id && is_int {
                    self.id_is_int_or_str = true;
                }
                Ok(())
            }
            Some(_) => Err(format!("unexpected character at byte {}", self.i)),
        }
    }

    fn number(&mut self) -> Result<bool, String> {
        let mut is_int = true;
        if self.peek() == Some(b'-') {
            self.i += 1;
        }
        match self.peek() {
            Some(b'0') => self.i += 1,
            Some(b'1'..=b'9') => {
                while let Some(b'0'..=b'9') = self.peek() {
                    self.i += 1;
                }
            }
            _ => return Err(format!("invalid number at byte {}", self.i)),
        }
        if self.peek() == Some(b'.') {
            is_int = false;
            self.i += 1;
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err(format!("expected digit after '.' at byte {}", self.i));
            }
            while let Some(b'0'..=b'9') = self.peek() {
                self.i += 1;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            is_int = false;
            self.i += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.i += 1;
            }
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err(format!("expected digit in exponent at byte {}", self.i));
            }
            while let Some(b'0'..=b'9') = self.peek() {
                self.i += 1;
            }
        }
        Ok(is_int)
    }

    fn string(&mut self) -> Result<String, String> {
        self.i += 1;
        let mut out = String::new();
        loop {
            let start = self.i;
            while let Some(ch) = self.peek() {
                if ch == b'"' || ch == b'\\' || ch < 0x20 {
                    break;
                }
                self.i += 1;
            }
            let chunk = std::str::from_utf8(&self.b[start..self.i])
                .map_err(|_| "invalid utf-8 in string".to_owned())?;
            out.push_str(chunk);
            match self.peek() {
                None => return Err("unterminated string".to_owned()),
                Some(b'"') => {
                    self.i += 1;
                    return Ok(out);
                }
                Some(b'\\') => {
                    self.i += 1;
                    let esc = self.peek().ok_or_else(|| "unterminated escape".to_owned())?;
                    self.i += 1;
                    match esc {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{08}'),
                        b'f' => out.push('\u{0c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => out.push(self.unicode_escape()?),
                        _ => return Err("invalid escape".to_owned()),
                    }
                }
                Some(_) => return Err("control character in string".to_owned()),
            }
        }
    }

    fn hex4(&mut self) -> Result<u32, String> {
        let slice = self
            .b
            .get(self.i..self.i + 4)
            .ok_or_else(|| "short \\u escape".to_owned())?;
        let s = std::str::from_utf8(slice).map_err(|_| "invalid \\u escape".to_owned())?;
        let v = u32::from_str_radix(s, 16).map_err(|_| "invalid \\u escape".to_owned())?;
        self.i += 4;
        Ok(v)
    }

    fn unicode_escape(&mut self) -> Result<char, String> {
        let hi = self.hex4()?;
        let code = if (0xD800..0xDC00).contains(&hi) {
            if !self.b[self.i..].starts_with(b"\\u") {
                return Err("unpaired surrogate".to_owned());
            }
            self.i += 2;
            let lo = self.hex4()?;
            if !(0xDC00..0xE000).contains(&lo) {
                return Err("invalid low surrogate".to_owned());
            }
            0x10000 + ((hi - 0xD800) << 10) + (lo - 0xDC00)
        } else if (0xDC00..0xE000).contains(&hi) {
            return Err("unpaired surrogate".to_owned());
        } else {
            hi
        };
        char::from_u32(code).ok_or_else(|| "invalid code point".to_owned())
    }
}

// --------------------------------------------------------------------------------------------
// Case-sensitive glob matching (mirrors Python `fnmatch.fnmatchcase`, iterative / linear-space)

fn fnmatch_case(text: &str, pattern: &str) -> bool {
    let t: Vec<char> = text.chars().collect();
    let p: Vec<char> = pattern.chars().collect();
    let (mut ti, mut pi) = (0usize, 0usize);
    let mut star_pi: Option<usize> = None;
    let mut star_ti = 0usize;

    while ti < t.len() {
        if pi < p.len() {
            if p[pi] == '*' {
                star_pi = Some(pi);
                pi += 1;
                star_ti = ti;
                continue;
            }
            if p[pi] == '?' || (p[pi] != '[' && p[pi] == t[ti]) {
                ti += 1;
                pi += 1;
                continue;
            }
            if p[pi] == '[' {
                if let Some((matched, next_pi)) = match_bracket(&p, pi, t[ti]) {
                    if matched {
                        ti += 1;
                        pi = next_pi;
                        continue;
                    }
                } else if t[ti] == '[' {
                    ti += 1;
                    pi += 1;
                    continue;
                }
            }
        }
        if let Some(sp) = star_pi {
            pi = sp + 1;
            star_ti += 1;
            ti = star_ti;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

fn match_bracket(p: &[char], start: usize, ch: char) -> Option<(bool, usize)> {
    let mut j = start + 1;
    if j >= p.len() {
        return None;
    }
    let negate = p[j] == '!';
    if negate {
        j += 1;
    }
    if j < p.len() && p[j] == ']' {
        j += 1;
    }
    let close = (j..p.len()).find(|&k| p[k] == ']')?;
    let mut i = start + 1 + usize::from(negate);
    let mut hit = false;
    while i < close {
        if i + 2 < close && p[i + 1] == '-' {
            if p[i] <= ch && ch <= p[i + 2] {
                hit = true;
            }
            i += 3;
        } else {
            if p[i] == ch {
                hit = true;
            }
            i += 1;
        }
    }
    Some((hit != negate, close + 1))
}

// --------------------------------------------------------------------------------------------
// Path and ID scrubbing (strictly linear time — no backtracking regexes)

fn is_word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn is_sep(b: u8) -> bool {
    b == b'/' || b == b'\\'
}

fn is_path_end(b: u8) -> bool {
    b.is_ascii_whitespace() || matches!(b, b'"' | b'\'' | b'<' | b'>' | b'|' | b',' | b';' | b')')
}

fn is_hex(b: u8) -> bool {
    b.is_ascii_hexdigit()
}

/// Replaces occurrences of a directory path with `label`, matching any case and any run of
/// `/` or `\` between path components in strictly linear time.
fn replace_path_prefix(text: &str, path: &Path, label: &str) -> String {
    let resolved = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let raw = resolved.to_string_lossy();
    let trimmed = raw.strip_prefix(r"\\?\").unwrap_or(&raw);
    let parts: Vec<Vec<u8>> = trimmed
        .split(['/', '\\'])
        .filter(|s| !s.is_empty())
        .map(|s| s.bytes().map(|b| b.to_ascii_lowercase()).collect())
        .collect();
    if parts.is_empty() {
        return text.to_owned();
    }
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if let Some(end) = match_path_parts(bytes, i, &parts) {
            out.extend_from_slice(label.as_bytes());
            i = end;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_owned())
}

fn match_path_parts(bytes: &[u8], start: usize, parts: &[Vec<u8>]) -> Option<usize> {
    let mut pos = start;
    for (idx, part) in parts.iter().enumerate() {
        if idx > 0 {
            let sep_start = pos;
            while pos < bytes.len() && is_sep(bytes[pos]) {
                pos += 1;
            }
            if pos == sep_start {
                return None;
            }
        }
        if pos + part.len() > bytes.len() {
            return None;
        }
        for (k, &pb) in part.iter().enumerate() {
            if bytes[pos + k].to_ascii_lowercase() != pb {
                return None;
            }
        }
        pos += part.len();
    }
    Some(pos)
}

fn scrub_drive_paths(text: &str) -> String {
    let b = text.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let word_start = i == 0 || !is_word(b[i - 1]);
        if word_start && i + 3 <= b.len() && b[i].is_ascii_alphabetic() && b[i + 1] == b':' && is_sep(b[i + 2]) {
            out.extend_from_slice(b"<abs>");
            i += 3;
            while i < b.len() && !is_path_end(b[i]) {
                i += 1;
            }
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_owned())
}

fn scrub_unix_paths(text: &str) -> String {
    const PREFIXES: &[&[u8]] = &[
        b"/home/",
        b"/Users/",
        b"/tmp/",
        b"/var/",
        b"/private/",
        b"/mnt/",
        b"/root/",
    ];
    let b = text.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let ok_before = i == 0 || !(is_word(b[i - 1]) || matches!(b[i - 1], b'<' | b'.' | b'~'));
        let matched = if ok_before && b[i] == b'/' {
            PREFIXES.iter().find(|p| b[i..].starts_with(p)).copied()
        } else {
            None
        };
        if let Some(p) = matched {
            out.extend_from_slice(b"<abs>");
            i += p.len();
            while i < b.len() && !is_path_end(b[i]) {
                i += 1;
            }
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_owned())
}

fn scrub_project_folders(text: &str) -> String {
    let b = text.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let word_start = i == 0 || !is_word(b[i - 1]);
        if word_start
            && i + 4 <= b.len()
            && b[i].is_ascii_alphabetic()
            && b[i + 1] == b'-'
            && b[i + 2] == b'-'
            && b[i + 3].is_ascii_alphanumeric()
        {
            out.extend_from_slice(b"<folder>");
            i += 4;
            while i < b.len() && (is_word(b[i]) || b[i] == b'-') {
                i += 1;
            }
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_owned())
}

fn scrub_folder_ids(text: &str) -> String {
    const TAG: &[u8] = b"<folder>";
    let b = text.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i..].starts_with(TAG) {
            let mut j = i + TAG.len();
            let sep_start = j;
            while j < b.len() && is_sep(b[j]) {
                j += 1;
            }
            if j > sep_start && j < b.len() && is_hex(b[j]) {
                out.extend_from_slice(&b[i..j]);
                out.extend_from_slice(b"<id>");
                j += 1;
                while j < b.len() && (is_hex(b[j]) || b[j] == b'-') {
                    j += 1;
                }
                i = j;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_owned())
}

fn is_uuid_at(b: &[u8], i: usize) -> bool {
    let ok_before = i == 0 || !is_word(b[i - 1]);
    if !ok_before || i + 36 > b.len() {
        return false;
    }
    let ok_after = i + 36 == b.len() || !is_word(b[i + 36]);
    if !ok_after {
        return false;
    }
    let segs = [(0, 8), (9, 13), (14, 18), (19, 23), (24, 36)];
    let dashes = [8, 13, 18, 23];
    dashes.iter().all(|&d| b[i + d] == b'-')
        && segs
            .iter()
            .all(|&(a, e)| b[i + a..i + e].iter().all(|&ch| is_hex(ch)))
}

fn scrub_uuids(text: &str) -> String {
    let b = text.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if is_uuid_at(b, i) {
            out.extend_from_slice(b"<id>");
            i += 36;
            continue;
        }
        let ok_before = i == 0 || !is_word(b[i - 1]);
        if ok_before
            && i + 9 <= b.len()
            && b[i..i + 8].iter().all(|&ch| is_hex(ch))
            && b[i + 8] == b'-'
        {
            let mut j = i + 9;
            while j < b.len() && (is_hex(b[j]) || b[j] == b'-') {
                j += 1;
            }
            if b[j..].starts_with(b"...") {
                out.extend_from_slice(b"<id>");
                i = j;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_owned())
}

fn scrub_sessions(text: &str) -> String {
    const PREFIX: &[u8] = b"session_";
    let b = text.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let ok_before = i == 0 || !is_word(b[i - 1]);
        if ok_before && b[i..].starts_with(PREFIX) {
            let mut j = i + PREFIX.len();
            while j < b.len() && b[j].is_ascii_alphanumeric() {
                j += 1;
            }
            if j - (i + PREFIX.len()) >= 4 {
                out.extend_from_slice(b"<session>");
                i = j;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_owned())
}

fn scrub_private_names(text: &str) -> String {
    let app_data = format!("{}{}", "app", "data");
    let ad_bytes = app_data.as_bytes();
    let b = text.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if i + ad_bytes.len() <= b.len()
            && b[i..i + ad_bytes.len()]
                .iter()
                .zip(ad_bytes)
                .all(|(x, y)| x.to_ascii_lowercase() == *y)
        {
            out.extend_from_slice(b"<private>");
            i += ad_bytes.len();
            continue;
        }
        if i + 4 <= b.len() && b[i..i + 4].eq_ignore_ascii_case(b"temp") {
            let mut j = i + 4;
            let sep_start = j;
            while j < b.len() && is_sep(b[j]) {
                j += 1;
            }
            if j > sep_start && j + 6 <= b.len() && b[j..j + 6].eq_ignore_ascii_case(b"claude") {
                out.extend_from_slice(b"<private>");
                i = j + 6;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_owned())
}

/// Scrubs machine-specific paths, project folders, UUIDs, and session IDs from text so
/// reports and transcripts are safe to commit.
pub(crate) fn scrub(text: &str) -> String {
    let mut s = replace_path_prefix(text, &target_dir(), "<target>");
    s = replace_path_prefix(&s, &root(), "<repo>");
    if let Some(home) = home_dir() {
        s = replace_path_prefix(&s, &home, "~");
    }
    s = scrub_drive_paths(&s);
    s = scrub_unix_paths(&s);
    s = scrub_project_folders(&s);
    s = scrub_folder_ids(&s);
    s = scrub_uuids(&s);
    s = scrub_sessions(&s);
    s = scrub_private_names(&s);
    s
}

fn scrub_value(v: &Json) -> Json {
    match v {
        Json::Str(s) => Json::Str(scrub(s)),
        Json::Arr(items) => Json::Arr(items.iter().map(scrub_value).collect()),
        Json::Obj(pairs) => Json::Obj(
            pairs
                .iter()
                .map(|(k, val)| (scrub(k), scrub_value(val)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// Scrubs `v` first, then truncates to about `limit` characters if its JSON exceeds `limit`.
fn cut(v: &Json, limit: usize) -> Json {
    let scrubbed = scrub_value(v);
    let s = scrubbed.to_string();
    if s.chars().count() <= limit {
        scrubbed
    } else {
        let prefix: String = s.chars().take(limit).collect();
        Json::Str(format!("{prefix}... ({} bytes)", s.len()))
    }
}

// --------------------------------------------------------------------------------------------
// Matcher (mirrors `scripts/evals.py` and `crates/specula/src/playtest.rs`)

#[derive(Clone, Debug, PartialEq, Eq)]
enum Seg {
    Len,
    Index(usize),
    Key(String),
}

fn parse_path(path: &str) -> Result<Vec<Seg>, String> {
    if path.is_empty() {
        return Ok(Vec::new());
    }
    let mut segs = Vec::new();
    for s in path.split('.') {
        if s.is_empty() {
            return Err(format!(
                "'{path}' has an empty segment (paths look like \"enemies.items.0.hp\")"
            ));
        }
        if s == "#" {
            segs.push(Seg::Len);
        } else if s.len() <= 9 && s.bytes().all(|b| b.is_ascii_digit()) {
            let idx = s
                .parse::<usize>()
                .map_err(|_| format!("invalid index '{s}' in '{path}'"))?;
            segs.push(Seg::Index(idx));
        } else {
            segs.push(Seg::Key(s.to_owned()));
        }
    }
    Ok(segs)
}

fn lookup(v: &Json, segs: &[Seg]) -> Option<Json> {
    let mut cur = v;
    for (i, seg) in segs.iter().enumerate() {
        match seg {
            Seg::Len => {
                if i + 1 != segs.len() {
                    return None;
                }
                let n = match cur {
                    Json::Arr(a) => a.len(),
                    Json::Obj(o) => o.len(),
                    Json::Str(s) => s.chars().count(),
                    _ => return None,
                };
                return Some(Json::Num(n as f64));
            }
            Seg::Index(idx) => match cur {
                Json::Arr(a) => cur = a.get(*idx)?,
                Json::Obj(_) => {
                    let key = idx.to_string();
                    cur = cur.get(&key)?;
                }
                _ => return None,
            },
            Seg::Key(k) => {
                cur = cur.get(k)?;
            }
        }
    }
    Some(cur.clone())
}

fn same(a: &Json, b: &Json) -> bool {
    match (a, b) {
        (Json::Null, Json::Null) => true,
        (Json::Bool(x), Json::Bool(y)) => x == y,
        (Json::Num(x), Json::Num(y)) => x == y,
        (Json::Str(x), Json::Str(y)) => x == y,
        (Json::Arr(xs), Json::Arr(ys)) => {
            xs.len() == ys.len() && xs.iter().zip(ys).all(|(x, y)| same(x, y))
        }
        (Json::Obj(xs), Json::Obj(ys)) => {
            if xs.len() != ys.len() {
                return false;
            }
            xs.iter().all(|(k, xv)| ys.iter().find(|(yk, _)| yk == k).is_some_and(|(_, yv)| same(xv, yv)))
        }
        _ => false,
    }
}

enum Op {
    Eq(Json),
    Ne(Json),
    Lt(f64),
    Lte(f64),
    Gt(f64),
    Gte(f64),
    Near(f64, f64),
    In(Vec<Json>),
    Exists(bool),
    Contains(Json),
}

fn parse_matcher(m: &Json) -> Result<Vec<Op>, String> {
    let Some(pairs) = m.as_object() else {
        return Ok(vec![Op::Eq(m.clone())]);
    };
    if pairs.is_empty() {
        return Err(
            "an empty matcher matches nothing: give a value, or {eq|ne|lt|lte|gt|gte|in|exists|contains|near: ...}"
                .to_owned(),
        );
    }
    for (k, _) in pairs {
        if !MATCH_KEYS.contains(&k.as_str()) {
            return Err(format!(
                "unknown key '{k}' (allowed: {}) (to compare a whole object use {{\"eq\": {{...}}}})",
                MATCH_KEYS.join(", ")
            ));
        }
    }
    let has_near = m.get("near").is_some();
    let mut ops = Vec::new();
    for (k, v) in pairs {
        match k.as_str() {
            "lt" | "lte" | "gt" | "gte" => {
                let n = v.as_f64().ok_or_else(|| format!("'{k}' needs a number"))?;
                ops.push(match k.as_str() {
                    "lt" => Op::Lt(n),
                    "lte" => Op::Lte(n),
                    "gt" => Op::Gt(n),
                    _ => Op::Gte(n),
                });
            }
            "near" => {
                let n = v.as_f64().ok_or_else(|| "'near' needs a number".to_owned())?;
                let tol = match m.get("tol") {
                    Some(t) => t
                        .as_f64()
                        .ok_or_else(|| "'tol' needs a number".to_owned())?
                        .abs(),
                    None => 1e-6,
                };
                ops.push(Op::Near(n, tol));
            }
            "tol" => {
                if !has_near {
                    return Err("'tol' goes with 'near'".to_owned());
                }
            }
            "in" => {
                let arr = v
                    .as_array()
                    .ok_or_else(|| "'in' needs an array of values".to_owned())?;
                ops.push(Op::In(arr.to_vec()));
            }
            "exists" => {
                let b = v
                    .as_bool()
                    .ok_or_else(|| "'exists' needs true or false".to_owned())?;
                ops.push(Op::Exists(b));
            }
            "eq" => ops.push(Op::Eq(v.clone())),
            "ne" => ops.push(Op::Ne(v.clone())),
            "contains" => ops.push(Op::Contains(v.clone())),
            _ => {}
        }
    }
    Ok(ops)
}

fn check_expect(path: &str, matcher: &Json, answer: &Json) -> Result<(bool, Json), String> {
    let segs = parse_path(path)?;
    let ops = parse_matcher(matcher)?;
    let got = lookup(answer, &segs);
    for op in ops {
        let ok = match op {
            Op::Exists(want) => got.is_some() == want,
            Op::Eq(ref w) => got.as_ref().is_some_and(|g| same(g, w)),
            Op::Ne(ref w) => got.as_ref().is_some_and(|g| !same(g, w)),
            Op::Lt(w) => got.as_ref().and_then(Json::as_f64).is_some_and(|g| g < w),
            Op::Lte(w) => got.as_ref().and_then(Json::as_f64).is_some_and(|g| g <= w),
            Op::Gt(w) => got.as_ref().and_then(Json::as_f64).is_some_and(|g| g > w),
            Op::Gte(w) => got.as_ref().and_then(Json::as_f64).is_some_and(|g| g >= w),
            Op::Near(w, tol) => got
                .as_ref()
                .and_then(Json::as_f64)
                .is_some_and(|g| (g - w).abs() <= tol),
            Op::In(ref list) => got
                .as_ref()
                .is_some_and(|g| list.iter().any(|x| same(g, x))),
            Op::Contains(ref x) => match got.as_ref() {
                Some(Json::Str(s)) => x.as_str().is_some_and(|sub| s.contains(sub)),
                Some(Json::Arr(a)) => a.iter().any(|e| same(e, x)),
                Some(Json::Obj(_)) => x
                    .as_str()
                    .is_some_and(|k| got.as_ref().and_then(|g| g.get(k)).is_some()),
                _ => false,
            },
        };
        if !ok {
            return Ok((false, got.unwrap_or(Json::Null)));
        }
    }
    Ok((true, got.unwrap_or(Json::Null)))
}

struct ExpectFail {
    path: String,
    want: Json,
    got: Json,
}

fn check_all(expect: Option<&Json>, answer: &Json) -> Result<Vec<ExpectFail>, String> {
    let Some(pairs) = expect.and_then(Json::as_object) else {
        return Ok(Vec::new());
    };
    let mut fails = Vec::new();
    for (path, matcher) in pairs {
        let (ok, got) = check_expect(path, matcher, answer)?;
        if !ok {
            fails.push(ExpectFail {
                path: path.clone(),
                want: matcher.clone(),
                got: cut(&got, 240),
            });
        }
    }
    Ok(fails)
}

// --------------------------------------------------------------------------------------------
// Variables and `select`

fn parse_var_at(bytes: &[u8], start: usize) -> Option<(String, String, usize)> {
    if !bytes[start..].starts_with(b"${") {
        return None;
    }
    let mut i = start + 2;
    if i >= bytes.len() || !(bytes[i].is_ascii_alphabetic() || bytes[i] == b'_') {
        return None;
    }
    let name_start = i;
    i += 1;
    while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
        i += 1;
    }
    let name = std::str::from_utf8(&bytes[name_start..i]).ok()?.to_owned();
    let rest_start = i;
    while i < bytes.len() && bytes[i] == b'.' {
        let seg_start = i + 1;
        let mut j = seg_start;
        while j < bytes.len() && bytes[j] != b'.' && bytes[j] != b'}' {
            j += 1;
        }
        if j == seg_start {
            return None;
        }
        i = j;
    }
    if i >= bytes.len() || bytes[i] != b'}' {
        return None;
    }
    let rest = std::str::from_utf8(&bytes[rest_start..i]).ok()?.to_owned();
    Some((name, rest, i + 1))
}

fn var_value(vars: &BTreeMap<String, Json>, name: &str, rest: &str) -> Result<Json, String> {
    let Some(base) = vars.get(name) else {
        let known: Vec<&str> = vars.keys().map(String::as_str).collect();
        let shown = if known.is_empty() {
            "none".to_owned()
        } else {
            known.join(", ")
        };
        return Err(format!("unknown variable '{name}' (saved so far: {shown})"));
    };
    let segs = if let Some(stripped) = rest.strip_prefix('.') {
        parse_path(stripped)?
    } else {
        Vec::new()
    };
    lookup(base, &segs).ok_or_else(|| {
        format!(
            "'${{{name}{rest}}}' leads nowhere in the saved answer: {}",
            cut(base, 300)
        )
    })
}

fn var_to_embedded_string(v: &Json) -> String {
    match v {
        Json::Str(s) => s.clone(),
        Json::Null => "null".to_owned(),
        Json::Bool(b) => if *b { "true" } else { "false" }.to_owned(),
        Json::Num(_) | Json::Arr(_) | Json::Obj(_) => v.to_string(),
    }
}

fn resolve_str(s: &str, vars: &BTreeMap<String, Json>) -> Result<Json, String> {
    let b = s.as_bytes();
    if let Some((name, rest, end)) = parse_var_at(b, 0) {
        if end == b.len() {
            return var_value(vars, &name, &rest);
        }
    }
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < b.len() {
        if let Some((name, rest, end)) = parse_var_at(b, i) {
            let v = var_value(vars, &name, &rest)?;
            out.push_str(&var_to_embedded_string(&v));
            i = end;
        } else {
            let ch = s[i..].chars().next().unwrap_or('\0');
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    Ok(Json::Str(out))
}

fn resolve(obj: &Json, vars: &BTreeMap<String, Json>) -> Result<Json, String> {
    match obj {
        Json::Str(s) => resolve_str(s, vars),
        Json::Arr(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                out.push(resolve(item, vars)?);
            }
            Ok(Json::Arr(out))
        }
        Json::Obj(pairs) => {
            let mut out = Vec::with_capacity(pairs.len());
            for (k, v) in pairs {
                out.push((k.clone(), resolve(v, vars)?));
            }
            Ok(Json::Obj(out))
        }
        other => Ok(other.clone()),
    }
}

fn select_value(answer: &Json, sel: &Json) -> Result<Option<Json>, String> {
    let from = sel.get("from").and_then(Json::as_str).unwrap_or("");
    let segs = parse_path(from)?;
    let Some(arr) = lookup(answer, &segs).and_then(|v| v.as_array().map(<[Json]>::to_vec)) else {
        return Ok(None);
    };
    let where_clause = sel.get("where");
    let mut hits = Vec::new();
    for e in arr {
        if check_all(where_clause, &e)?.is_empty() {
            hits.push(e);
        }
    }
    if sel.get("count").and_then(Json::as_bool) == Some(true) {
        let count = hits.len();
        hits.truncate(50);
        return Ok(Some(Json::obj([
            ("count", Json::from(count)),
            ("items", Json::Arr(hits)),
        ])));
    }
    let idx = sel.get("index").and_then(Json::as_u64).unwrap_or(0) as usize;
    Ok(hits.into_iter().nth(idx))
}

// --------------------------------------------------------------------------------------------
// Tool allowance, refusal, and proxy screening

fn tool_allowed(name: Option<&str>, patterns: &[String]) -> bool {
    let Some(name) = name else {
        return false;
    };
    ALWAYS_ALLOWED.contains(&name) || patterns.iter().any(|p| fnmatch_case(name, p))
}

fn refusal(tool: Option<&str>, args: Option<&Json>, allowed: &[String]) -> Option<Json> {
    let Some(tool) = tool.filter(|s| !s.is_empty()) else {
        return Some(Json::obj([
            ("error", Json::from("bad_request")),
            ("message", Json::from("the tool name must be a string")),
        ]));
    };
    if !tool_allowed(Some(tool), allowed) {
        return Some(Json::obj([
            ("error", Json::from("tool_not_allowed")),
            (
                "message",
                Json::from(format!(
                    "{tool} isn't one of this task's tools ({})",
                    allowed.join(", ")
                )),
            ),
        ]));
    }
    if tool == "playtest_run" {
        if let Some(a) = args.filter(|a| a.as_object().is_some()) {
            if a.get("path").is_some_and(|v| !v.is_null())
                || a.get("replay").is_some_and(|v| !v.is_null())
            {
                return Some(Json::obj([
                    ("error", Json::from("tool_not_allowed")),
                    (
                        "message",
                        Json::from("in an eval, playtest_run takes its spec inline (spec), so its calls can be checked against the task's tools"),
                    ),
                ]));
            }
            let mut calls: Vec<Option<&str>> = Vec::new();
            if let Some(spec) = a.get("spec").filter(|s| s.as_object().is_some()) {
                for key in ["steps", "end"] {
                    if let Some(arr) = spec.get(key).and_then(Json::as_array) {
                        for st in arr {
                            calls.push(st.get("call").and_then(Json::as_str));
                        }
                    }
                }
                if let Some(until) = spec.get("until").filter(|u| u.as_object().is_some()) {
                    calls.push(until.get("call").and_then(Json::as_str));
                }
            }
            for c in calls {
                if !tool_allowed(c, allowed) {
                    let label = c.unwrap_or("None");
                    return Some(Json::obj([
                        ("error", Json::from("tool_not_allowed")),
                        (
                            "message",
                            Json::from(format!(
                                "the playtest calls {label}, which isn't one of this task's tools ({})",
                                allowed.join(", ")
                            )),
                        ),
                    ]));
                }
            }
        }
    }
    None
}

fn screen(body: &[u8]) -> (Option<Json>, Option<Json>) {
    let Ok(text) = std::str::from_utf8(body) else {
        return (
            None,
            Some(Json::obj([
                ("code", Json::from(-32700)),
                ("message", Json::from("refused by the eval proxy: not JSON")),
            ])),
        );
    };
    let strict = match validate_strict_json(text) {
        Ok(s) => s,
        Err(e) if e.contains("duplicate key") => {
            return (
                None,
                Some(Json::obj([
                    ("code", Json::from(-32600)),
                    (
                        "message",
                        Json::from(format!("refused by the eval proxy: {e}")),
                    ),
                ])),
            );
        }
        Err(_) => {
            return (
                None,
                Some(Json::obj([
                    ("code", Json::from(-32700)),
                    ("message", Json::from("refused by the eval proxy: not JSON")),
                ])),
            );
        }
    };
    let Ok(msg) = Json::parse(text) else {
        return (
            None,
            Some(Json::obj([
                ("code", Json::from(-32700)),
                ("message", Json::from("refused by the eval proxy: not JSON")),
            ])),
        );
    };
    if msg.as_object().is_none() {
        return (
            None,
            Some(Json::obj([
                ("code", Json::from(-32600)),
                (
                    "message",
                    Json::from("refused by the eval proxy: send one JSON-RPC object (no batches)"),
                ),
            ])),
        );
    }
    let Some(method) = msg.get("method").and_then(Json::as_str) else {
        return (
            None,
            Some(Json::obj([
                ("code", Json::from(-32600)),
                (
                    "message",
                    Json::from("refused by the eval proxy: 'method' must be a string"),
                ),
            ])),
        );
    };
    if method == "tools/call" {
        if !strict.id_is_int_or_str {
            return (
                None,
                Some(Json::obj([
                    ("code", Json::from(-32600)),
                    (
                        "message",
                        Json::from("refused by the eval proxy: tools/call needs an id (a string or an integer)"),
                    ),
                ])),
            );
        }
        let params = msg.get("params");
        if params.and_then(Json::as_object).is_none()
            || params.and_then(|p| p.get("name")).and_then(Json::as_str).is_none()
        {
            return (
                None,
                Some(Json::obj([
                    ("code", Json::from(-32602)),
                    (
                        "message",
                        Json::from("refused by the eval proxy: tools/call needs params.name (a string)"),
                    ),
                ])),
            );
        }
        if let Some(args) = params.and_then(|p| p.get("arguments")) {
            if !args.is_null() && args.as_object().is_none() {
                return (
                    None,
                    Some(Json::obj([
                        ("code", Json::from(-32602)),
                        (
                            "message",
                            Json::from("refused by the eval proxy: params.arguments must be an object"),
                        ),
                    ])),
                );
            }
        }
    }
    (Some(msg), None)
}

// --------------------------------------------------------------------------------------------
// Task validation and loading

fn is_valid_id(s: &str, max_len: usize) -> bool {
    let b = s.as_bytes();
    !b.is_empty()
        && b.len() <= max_len
        && b[0].is_ascii_lowercase()
        && b.iter()
            .all(|&c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
}

fn validate_steps(
    steps: Option<&Json>,
    where_: &str,
    errors: &mut Vec<String>,
    verify: bool,
    repo_root: &Path,
) {
    let Some(arr) = steps.and_then(Json::as_array) else {
        errors.push(format!("{where_}: must be an array of steps"));
        return;
    };
    let allowed = if verify { VERIFY_KEYS } else { STEP_KEYS };
    let kind_list: &[&str] = if verify {
        VERIFY_KINDS
    } else {
        &["call", "write", "wait_until"]
    };
    for (i, s) in arr.iter().enumerate() {
        let w = format!("{where_}[{i}]");
        let Some(pairs) = s.as_object() else {
            errors.push(format!("{w}: must be an object"));
            continue;
        };
        for (k, _) in pairs {
            if !allowed.contains(&k.as_str()) {
                let mut sorted: Vec<&str> = allowed.to_vec();
                sorted.sort_unstable();
                errors.push(format!(
                    "{w}: unknown key '{k}' (allowed: {})",
                    sorted.join(", ")
                ));
            }
        }
        let kinds: Vec<&str> = kind_list
            .iter()
            .copied()
            .filter(|k| s.get(k).is_some())
            .collect();
        if kinds.len() != 1 {
            let shown = if kinds.is_empty() {
                "none".to_owned()
            } else {
                kinds.join(", ")
            };
            errors.push(format!(
                "{w}: needs exactly one of {} (has {shown})",
                kind_list.join(", ")
            ));
        }
        if let Some(g) = s.get("geometry") {
            let kind_ok = g
                .get("kind")
                .and_then(Json::as_str)
                .is_some_and(|k| GEOMETRY_KINDS.contains(&k));
            if g.as_object().is_none() || !kind_ok || g.get("query").is_none() {
                errors.push(format!(
                    "{w}.geometry: needs kind ({}) and query",
                    GEOMETRY_KINDS.join(", ")
                ));
            }
        }
        if let Some(tr) = s.get("transcript") {
            let has_compound = tr.as_object().is_some()
                && ["sequence", "none", "count"]
                    .iter()
                    .any(|k| tr.get(k).is_some());
            let mut calls: Vec<Option<&Json>> = Vec::new();
            let mut valid = true;
            if has_compound {
                for key in ["sequence", "none", "count"] {
                    if let Some(v) = tr.get(key) {
                        if let Some(a) = v.as_array() {
                            for c in a {
                                calls.push(Some(c));
                            }
                        } else if key != "sequence" || !v.is_null() {
                            valid = false;
                        }
                    }
                }
            } else {
                calls.push(Some(tr));
            }
            let ok = valid
                && !calls.is_empty()
                && calls.iter().all(|c| {
                    c.and_then(|c| c.get("tool"))
                        .and_then(Json::as_str)
                        .is_some()
                });
            if !ok {
                errors.push(format!(
                    "{w}.transcript: needs tool (or sequence / none / count: [{{tool, args?, answer?}}, ...])"
                ));
            }
        }
        if let Some(wd) = s.get("world_diff") {
            let allow_ok = match wd.get("allow") {
                None => true,
                Some(a) => a.as_array().is_some_and(|list| {
                    list.iter()
                        .all(|r| r.get("path").and_then(Json::as_str).is_some())
                }),
            };
            if wd.as_object().is_none() || !allow_ok {
                errors.push(format!(
                    "{w}.world_diff: allow is a list of {{path, ops?, fields?}}"
                ));
            }
        }
        if let Some(se) = s.get("series") {
            let ticks_ok = se.get("ticks").and_then(Json::as_i64).is_some();
            let call_ok = se.get("call").and_then(Json::as_object).is_some();
            let val_ok = se.get("value").and_then(Json::as_str).is_some();
            if se.as_object().is_none() || !ticks_ok || !call_ok || !val_ok {
                errors.push(format!(
                    "{w}.series: needs ticks, call {{call, args}} and value (a dotted path)"
                ));
            }
        }
        if let Some(ef) = s.get("expect_files").and_then(Json::as_object) {
            for (path, ref_val) in ef {
                let file_ok = ref_val
                    .get("file")
                    .and_then(Json::as_str)
                    .is_some_and(|f| repo_root.join(f).is_file());
                if ref_val.as_object().is_none() || !file_ok {
                    errors.push(format!(
                        "{w}.expect_files.{path}: needs file (an existing repository file) and at"
                    ));
                }
            }
        }
        if verify && s.get("name").and_then(Json::as_str).is_none_or(str::is_empty) {
            errors.push(format!("{w}: a verifier needs a 'name' (what it proves)"));
        }
        if let Some(ex) = s.get("expect") {
            if let Some(ex_pairs) = ex.as_object() {
                for (p, m) in ex_pairs {
                    if let Err(e) = parse_path(p).and_then(|_| parse_matcher(m)) {
                        errors.push(format!("{w}.expect.{p}: {e}"));
                    }
                }
            } else {
                errors.push(format!("{w}.expect: must be an object of path: matcher"));
            }
        }
        if let Some(wu) = s.get("wait_until") {
            if wu.as_object().is_none()
                || wu.get("call").is_none()
                || wu.get("expect").is_none()
            {
                errors.push(format!("{w}.wait_until: needs call and expect"));
            }
        }
        if s.get("write").is_some()
            && s.get("text").is_none()
            && s.get("text_file").is_none()
        {
            errors.push(format!("{w}: write needs text or text_file"));
        }
        if let Some(pt) = s.get("playtest") {
            if pt.as_object().is_none() {
                errors.push(format!("{w}.playtest: must be a playtest spec object"));
            }
        }
    }
}

fn validate_task(t: &Json, path_name: Option<&str>, repo_root: &Path) -> Vec<String> {
    let mut errors = Vec::new();
    let Some(pairs) = t.as_object() else {
        return vec!["a task must be a JSON object".to_owned()];
    };
    for (k, _) in pairs {
        if !TASK_KEYS.contains(&k.as_str()) {
            let mut sorted: Vec<&str> = TASK_KEYS.to_vec();
            sorted.sort_unstable();
            errors.push(format!(
                "unknown key '{k}' (allowed: {})",
                sorted.join(", ")
            ));
        }
    }
    if t.get("eval").and_then(Json::as_u64) != Some(EVAL_FORMAT) {
        errors.push(format!(
            "'eval' must be {EVAL_FORMAT} (the task format version)"
        ));
    }
    let tid = t.get("id").and_then(Json::as_str);
    match tid {
        Some(id) if is_valid_id(id, 48) => {
            if let Some(pn) = path_name {
                if pn != id {
                    errors.push(format!("the file is named {pn}.json but its id is {id}"));
                }
            }
        }
        _ => errors.push("'id' must be [a-z][a-z0-9_]* (at most 48 characters)".to_owned()),
    }
    if !t
        .get("set")
        .and_then(Json::as_str)
        .is_some_and(|s| SETS.contains(&s))
    {
        errors.push(format!("'set' must be one of {}", SETS.join(", ")));
    }
    for k in ["title", "brief", "area"] {
        if t.get(k)
            .and_then(Json::as_str)
            .is_none_or(|s| s.trim().is_empty())
        {
            errors.push(format!("'{k}' is required (a non-empty string)"));
        }
    }
    match t.get("game") {
        None | Some(Json::Null) => {}
        Some(Json::Str(g)) if game_exe_name(Some(g.as_str())).is_some() => {}
        _ => errors.push("'game' must be one of None, sepulcra".to_owned()),
    }
    let cwd = t.get("engine_cwd").and_then(Json::as_str).unwrap_or("run");
    if cwd != "run" && cwd != "repo" {
        errors.push(
            "'engine_cwd' must be \"run\" (a fresh folder, default) or \"repo\" (the checkout: module builds)"
                .to_owned(),
        );
    }
    let tools_list: Option<Vec<String>> = t.get("tools").and_then(Json::as_array).and_then(|arr| {
        if arr.is_empty() {
            return None;
        }
        let mut out = Vec::with_capacity(arr.len());
        for item in arr {
            let s = item.as_str()?;
            if s.is_empty() {
                return None;
            }
            out.push(s.to_owned());
        }
        Some(out)
    });
    if tools_list.is_none() {
        errors.push(
            "'tools' must be a non-empty array of tool names or patterns (\"world_*\")".to_owned(),
        );
    }
    for k in ["needs", "engine_args"] {
        if let Some(v) = t.get(k) {
            let ok = v
                .as_array()
                .is_some_and(|a| a.iter().all(|x| x.as_str().is_some()));
            if !ok {
                errors.push(format!("'{k}' must be an array of strings"));
            }
        }
    }
    let srole = t
        .get("solver_role")
        .and_then(Json::as_str)
        .unwrap_or("builder");
    if srole != "builder" && srole != "lead" {
        errors.push("'solver_role' must be \"builder\" (default) or \"lead\"".to_owned());
    }
    if let Some(lim) = t.get("limits") {
        let ok = lim
            .as_object()
            .is_some_and(|ps| ps.iter().all(|(k, _)| LIMIT_KEYS.contains(&k.as_str())));
        if !ok {
            let mut sorted: Vec<&str> = LIMIT_KEYS.to_vec();
            sorted.sort_unstable();
            errors.push(format!("'limits' takes {}", sorted.join(", ")));
        }
    }
    let empty_arr = Json::Arr(Vec::new());
    validate_steps(
        Some(t.get("setup").unwrap_or(&empty_arr)),
        "setup",
        &mut errors,
        false,
        repo_root,
    );
    for k in ["reference", "broken"] {
        let Some(steps) = t.get(k).filter(|v| v.as_array().is_some_and(|a| !a.is_empty())) else {
            let verb = if k == "reference" {
                "passes"
            } else {
                "must fail"
            };
            errors.push(format!(
                "'{k}' is required: a scripted solution that {verb} every/some verifier"
            ));
            continue;
        };
        validate_steps(Some(steps), k, &mut errors, false, repo_root);
        if let (Some(arr), Some(tl)) = (steps.as_array(), tools_list.as_deref()) {
            for (i, s) in arr.iter().enumerate() {
                for c in [
                    s.get("call").and_then(Json::as_str),
                    s.get("wait_until")
                        .and_then(|w| w.get("call"))
                        .and_then(Json::as_str),
                ]
                .into_iter()
                .flatten()
                {
                    if !tool_allowed(Some(c), tl) {
                        errors.push(format!(
                            "{k}[{i}]: calls {c}, which the task's 'tools' don't allow"
                        ));
                    }
                }
            }
        }
    }
    if let Some(cheats) = t.get("cheats") {
        let list = cheats.as_array().unwrap_or(&[]);
        if cheats.as_array().is_none() {
            errors.push("cheats[0]: needs id ([a-z][a-z0-9_]*), note and steps (another broken solution the verifiers must catch)".to_owned());
        }
        for (i, c) in list.iter().enumerate() {
            let keys_ok = c
                .as_object()
                .is_some_and(|ps| ps.iter().all(|(k, _)| CHEAT_KEYS.contains(&k.as_str())));
            let id_ok = c
                .get("id")
                .and_then(Json::as_str)
                .is_some_and(|id| is_valid_id(id, 32));
            let steps_ok = c
                .get("steps")
                .and_then(Json::as_array)
                .is_some_and(|a| !a.is_empty());
            if !keys_ok || !id_ok || !steps_ok {
                errors.push(format!(
                    "cheats[{i}]: needs id ([a-z][a-z0-9_]*), note and steps (another broken solution the verifiers must catch)"
                ));
                continue;
            }
            let steps = c.get("steps");
            validate_steps(steps, &format!("cheats[{i}].steps"), &mut errors, false, repo_root);
            if let (Some(arr), Some(tl)) = (steps.and_then(Json::as_array), tools_list.as_deref()) {
                for (j, st) in arr.iter().enumerate() {
                    for cc in [
                        st.get("call").and_then(Json::as_str),
                        st.get("wait_until")
                            .and_then(|w| w.get("call"))
                            .and_then(Json::as_str),
                    ]
                    .into_iter()
                    .flatten()
                    {
                        if !tool_allowed(Some(cc), tl) {
                            errors.push(format!(
                                "cheats[{i}].steps[{j}]: calls {cc}, which the task's tools don't allow"
                            ));
                        }
                    }
                }
            }
        }
    }
    match t.get("verify") {
        Some(v) if v.as_array().is_some_and(|a| !a.is_empty()) => {
            validate_steps(Some(v), "verify", &mut errors, true, repo_root);
            if let Some(arr) = v.as_array() {
                let mut seen: BTreeSet<&str> = BTreeSet::new();
                let mut dup = false;
                for item in arr {
                    if let Some(n) = item.get("name").and_then(Json::as_str) {
                        if !seen.insert(n) {
                            dup = true;
                        }
                    }
                }
                if dup {
                    errors.push("verifier names must be unique".to_owned());
                }
            }
        }
        _ => errors.push("'verify' is required: at least one verifier".to_owned()),
    }
    if let Some(actors) = t.get("actors").and_then(Json::as_array) {
        for (i, a) in actors.iter().enumerate() {
            let keys_ok = a
                .as_object()
                .is_some_and(|ps| ps.iter().all(|(k, _)| ACTOR_KEYS.contains(&k.as_str())));
            if !keys_ok
                || a.get("watch").is_none()
                || a.get("do").is_none()
                || a.get("name").is_none()
            {
                let mut sorted: Vec<&str> = ACTOR_KEYS.to_vec();
                sorted.sort_unstable();
                errors.push(format!(
                    "actors[{i}]: needs name, watch {{call, args, expect, select?}} and do [steps] (keys: {})",
                    sorted.join(", ")
                ));
            } else {
                validate_steps(a.get("do"), &format!("actors[{i}].do"), &mut errors, false, repo_root);
            }
        }
    }
    for where_ in ["setup", "reference", "broken", "verify"] {
        if let Some(steps) = t.get(where_).and_then(Json::as_array) {
            for (i, s) in steps.iter().enumerate() {
                if let Some(af) = s.get("args_files").and_then(Json::as_object) {
                    for (_, f) in af {
                        if let Some(fp) = f.as_str() {
                            if !repo_root.join(fp).is_file() {
                                errors.push(format!(
                                    "{where_}[{i}]: file {fp} doesn't exist (paths are relative to the repo root)"
                                ));
                            }
                        }
                    }
                }
                if let Some(tf) = s.get("text_file").and_then(Json::as_str) {
                    if !repo_root.join(tf).is_file() {
                        errors.push(format!(
                            "{where_}[{i}]: file {tf} doesn't exist (paths are relative to the repo root)"
                        ));
                    }
                }
            }
        }
    }
    if let Some(files) = t.get("files").and_then(Json::as_array) {
        for f in files {
            match (
                f.get("from").and_then(Json::as_str),
                f.get("to").and_then(Json::as_str),
            ) {
                (Some(from), Some(_)) => {
                    if !repo_root.join(from).exists() {
                        errors.push(format!("files: {from} doesn't exist"));
                    }
                }
                _ => errors.push(
                    "'files' entries are {from: repo path, to: path in the engine's folder}"
                        .to_owned(),
                ),
            }
        }
    }
    errors
}

fn load_tasks(
    sets: &[&str],
    ids: Option<&[String]>,
    tasks_dir: &Path,
) -> Result<Vec<(String, Json)>, String> {
    let repo_root = root();
    let mut map: BTreeMap<String, Json> = BTreeMap::new();
    let mut ordered_keys: Vec<String> = Vec::new();
    let mut problems: Vec<String> = Vec::new();
    for s in sets {
        let dir = tasks_dir.join(s);
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut paths: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|ext| ext == "json"))
            .collect();
        paths.sort();
        for p in paths {
            let fname = p
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let stem = p
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let text = match std::fs::read_to_string(&p) {
                Ok(t) => t,
                Err(e) => {
                    problems.push(format!("{fname}: read error: {e}"));
                    continue;
                }
            };
            let t = match parse_json_no_dups(&text) {
                Ok(v) => v,
                Err(e) => {
                    problems.push(format!("{fname}: not JSON: {e}"));
                    continue;
                }
            };
            let mut errs = validate_task(&t, Some(&stem), &repo_root);
            if t.get("set").and_then(Json::as_str) != Some(s) {
                errs.push(format!(
                    "it is in {s}/ but its set is {:?}",
                    t.get("set").and_then(Json::as_str)
                ));
            }
            if errs.is_empty() {
                let id = t.get("id").and_then(Json::as_str).unwrap_or(&stem).to_owned();
                if !map.contains_key(&id) {
                    ordered_keys.push(id.clone());
                }
                map.insert(id, t);
            } else {
                for e in errs {
                    problems.push(format!("{s}/{fname}: {e}"));
                }
            }
        }
    }
    if !problems.is_empty() {
        let shown: Vec<String> = problems.iter().map(|p| to_ascii(p)).collect();
        return Err(format!("invalid task files:\n  {}", shown.join("\n  ")));
    }
    if let Some(wanted) = ids {
        let missing: Vec<&str> = wanted
            .iter()
            .filter(|i| !map.contains_key(i.as_str()))
            .map(String::as_str)
            .collect();
        if !missing.is_empty() {
            return Err(format!(
                "no such task: {} (have: {})",
                missing.join(", "),
                ordered_keys.join(", ")
            ));
        }
        return Ok(wanted
            .iter()
            .map(|i| (i.clone(), map.remove(i).expect("checked")))
            .collect());
    }
    Ok(ordered_keys
        .into_iter()
        .map(|k| {
            let v = map.remove(&k).expect("present");
            (k, v)
        })
        .collect())
}

// --------------------------------------------------------------------------------------------
// Transcripts and clients

#[derive(Clone)]
struct TranscriptLine {
    json: Json,
    phase: String,
    tool: String,
    req_bytes: usize,
    resp_bytes: usize,
    error: Option<String>,
    raw_args: Option<Json>,
    raw_answer: Option<Json>,
}

struct TranscriptInner {
    lines: Vec<TranscriptLine>,
    polls: usize,
    t0: Instant,
}

#[derive(Clone)]
struct Transcript {
    path: Option<PathBuf>,
    inner: Arc<Mutex<TranscriptInner>>,
}

impl Transcript {
    fn new(path: Option<PathBuf>) -> Transcript {
        Transcript {
            path,
            inner: Arc::new(Mutex::new(TranscriptInner {
                lines: Vec::new(),
                polls: 0,
                t0: Instant::now(),
            })),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn add(
        &self,
        agent: &str,
        phase: &str,
        tool: &str,
        args: &Json,
        req_bytes: usize,
        resp_bytes: usize,
        ms: f64,
        error: Option<&str>,
        answer: &Json,
    ) {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if phase == "actor_poll" {
            guard.polls += 1;
            return;
        }
        let t_s = round_n(guard.t0.elapsed().as_secs_f64(), 3);
        let full = guard.lines.len() < MAX_FULL_LINES;
        let mut pairs = vec![
            ("t_s", Json::from(t_s)),
            ("agent", Json::from(agent)),
            ("phase", Json::from(phase)),
            ("tool", Json::from(tool)),
        ];
        if full {
            pairs.push(("args", cut(args, ARGS_QUOTE)));
        }
        pairs.push(("req_bytes", Json::from(req_bytes)));
        pairs.push(("resp_bytes", Json::from(resp_bytes)));
        pairs.push(("ms", Json::from(round_n(ms, 1))));
        if let Some(e) = error {
            pairs.push(("error", Json::from(e)));
        }
        if full {
            pairs.push(("answer", cut(answer, answer_quote())));
        }
        guard.lines.push(TranscriptLine {
            json: Json::obj(pairs),
            phase: phase.to_owned(),
            tool: tool.to_owned(),
            req_bytes,
            resp_bytes,
            error: error.map(str::to_owned),
            raw_args: full.then(|| args.clone()),
            raw_answer: full.then(|| answer.clone()),
        });
    }

    fn polls(&self) -> usize {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).polls
    }

    fn stats(&self, phase: Option<&str>) -> Json {
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let mut calls = 0usize;
        let mut req = 0usize;
        let mut resp = 0usize;
        let mut by_tool: BTreeMap<String, usize> = BTreeMap::new();
        let mut errors: BTreeMap<String, usize> = BTreeMap::new();
        for ln in &guard.lines {
            if phase.is_some_and(|p| p != ln.phase) {
                continue;
            }
            calls += 1;
            req += ln.req_bytes;
            resp += ln.resp_bytes;
            *by_tool.entry(ln.tool.clone()).or_insert(0) += 1;
            if let Some(ref err) = ln.error {
                *errors.entry(err.clone()).or_insert(0) += 1;
            }
        }
        let err_total: usize = errors.values().sum();
        let refused = errors.get("tool_not_allowed").copied().unwrap_or(0);
        let err_obj = Json::obj(errors.into_iter().map(|(k, v)| (k, Json::from(v))));
        let tool_obj = Json::obj(by_tool.into_iter().map(|(k, v)| (k, Json::from(v))));
        Json::obj([
            ("calls", Json::from(calls)),
            ("req_bytes", Json::from(req)),
            ("resp_bytes", Json::from(resp)),
            ("tokens_est", Json::from((req + resp) / 4)),
            ("errors", Json::from(err_total)),
            ("error_codes", err_obj),
            ("refused_not_allowed", Json::from(refused)),
            ("by_tool", tool_obj),
        ])
    }

    fn write(&self) {
        let Some(ref path) = self.path else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let mut text = String::new();
        for ln in &guard.lines {
            text.push_str(&scrub(&ln.json.to_string()));
            text.push('\n');
        }
        let _ = std::fs::write(path, text);
    }

    fn solution_lines(&self) -> Vec<(String, Json, Json)> {
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .lines
            .iter()
            .filter(|ln| ln.phase == "solution" && ln.error.is_none())
            .filter_map(|ln| {
                Some((
                    ln.tool.clone(),
                    ln.raw_args.clone()?,
                    ln.raw_answer.clone()?,
                ))
            })
            .collect()
    }
}

fn answer_of(result: &Json) -> Json {
    let Some(text) = first_text(result) else {
        return Json::Null;
    };
    Json::parse(text).unwrap_or_else(|_| Json::Str(text.to_owned()))
}

fn error_code(answer: &Json) -> String {
    if answer.as_object().is_some() {
        for k in ["code", "error"] {
            if let Some(s) = answer.get(k).and_then(Json::as_str) {
                return s.to_owned();
            }
        }
    }
    "error".to_owned()
}

fn error_codes(answer: &Json) -> Vec<String> {
    let mut out = Vec::new();
    if answer.as_object().is_some() {
        for k in ["error", "code"] {
            if let Some(s) = answer.get(k).and_then(Json::as_str) {
                out.push(s.to_owned());
            }
        }
        if let Some(cause) = answer.get("cause").filter(|c| c.as_object().is_some()) {
            out.extend(error_codes(cause));
        }
    } else if let Some(s) = answer.as_str() {
        out.push(s.to_owned());
    }
    out
}

struct Client {
    mcp: Mcp,
    agent: String,
    transcript: Transcript,
    phase: String,
    allowed: Option<Vec<String>>,
    use_detailed: bool,
}

impl Client {
    fn connect(
        url: &str,
        agent: &str,
        transcript: Transcript,
        phase: &str,
        allowed: Option<Vec<String>>,
        use_detailed: bool,
    ) -> Result<Client, String> {
        let mcp = Mcp::connect(url, &format!("eval-{agent}"), use_detailed, Some("all"))?;
        Ok(Client {
            mcp,
            agent: agent.to_owned(),
            transcript,
            phase: phase.to_owned(),
            allowed,
            use_detailed,
        })
    }

    fn call(&mut self, tool: &str, args: Json) -> Result<(bool, Json), String> {
        if let Some(ref allowed) = self.allowed {
            if let Some(refused) = refusal(Some(tool), Some(&args), allowed) {
                let code = refused
                    .get("error")
                    .and_then(Json::as_str)
                    .unwrap_or("error");
                self.transcript
                    .add(&self.agent, &self.phase, tool, &args, 0, 0, 0.0, Some(code), &refused);
                return Ok((true, refused));
            }
        }
        let sent_args = if self.use_detailed {
            detailed(tool, args)
        } else {
            args
        };
        let req_bytes = Json::obj([
            ("name", Json::from(tool)),
            ("arguments", sent_args.clone()),
        ])
        .to_string()
        .len();
        let t0 = Instant::now();
        let result = self.mcp.raw_call(tool, sent_args.clone())?;
        let ms = t0.elapsed().as_secs_f64() * 1000.0;
        let resp_bytes = result.to_string().len();
        let mut ans = answer_of(&result);
        let err = result.get("isError").and_then(Json::as_bool) == Some(true);
        let code = err.then(|| error_code(&ans));
        self.transcript.add(
            &self.agent,
            &self.phase,
            tool,
            &sent_args,
            req_bytes,
            resp_bytes,
            ms,
            code.as_deref(),
            &ans,
        );
        if !err {
            if let Some(content) = result.get("content").and_then(Json::as_array) {
                let img_count = content
                    .iter()
                    .filter(|c| c.get("type").and_then(Json::as_str) == Some("image"))
                    .count();
                if img_count > 0 && ans.as_object().is_some() && ans.get("_images").is_none() {
                    ans.set("_images", Json::from(img_count));
                }
            }
        }
        Ok((err, ans))
    }

    fn close(&mut self) {
        self.mcp.close();
    }
}

// --------------------------------------------------------------------------------------------
// Running steps, actors, and verifiers

struct EvalCtx {
    url: String,
    workdir: PathBuf,
    transcript: Transcript,
    allowed: Vec<String>,
    solver_role: String,
    setup_lead: bool,
    deadline: Instant,
    max_calls: usize,
    clients: Mutex<BTreeMap<(String, String), Client>>,
    snapshot: Option<BTreeMap<String, Json>>,
    vars: Arc<Mutex<BTreeMap<String, Json>>>,
    stop: Arc<(Mutex<bool>, Condvar)>,
}

impl EvalCtx {
    fn is_stopped(&self) -> bool {
        *self.stop.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn signal_stop(&self) {
        let mut guard = self.stop.0.lock().unwrap_or_else(|e| e.into_inner());
        *guard = true;
        self.stop.1.notify_all();
    }

    fn wait_stop(&self, dur: Duration) -> bool {
        let guard = self.stop.0.lock().unwrap_or_else(|e| e.into_inner());
        if *guard {
            return true;
        }
        let (guard, _) = self
            .stop
            .1
            .wait_timeout_while(guard, dur, |stopped| !*stopped)
            .unwrap_or_else(|e| e.into_inner());
        *guard
    }

    fn vars_snapshot(&self) -> BTreeMap<String, Json> {
        self.vars.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn call_as(
        &self,
        agent: &str,
        phase: &str,
        restricted: bool,
        tool: &str,
        args: Json,
    ) -> Result<(bool, Json), String> {
        let key = (
            agent.to_owned(),
            if phase == "verify" {
                "verify".to_owned()
            } else {
                String::new()
            },
        );
        let mut clients = self.clients.lock().unwrap_or_else(|e| e.into_inner());
        if !clients.contains_key(&key) {
            let allowed = restricted.then(|| self.allowed.clone());
            let mut c = Client::connect(&self.url, agent, self.transcript.clone(), phase, allowed, true)?;
            if agent != "verifier" && agent != "snapshot" {
                let role = if agent == "setup" && !restricted && self.setup_lead {
                    "lead"
                } else if restricted {
                    &self.solver_role
                } else {
                    "harness"
                };
                let (err, ans) = c.call(
                    "agent_hello",
                    Json::obj([("name", Json::from(agent)), ("role", Json::from(role))]),
                )?;
                if err {
                    return Err(format!("agent_hello as {agent}: {}", cut(&ans, 300)));
                }
            } else if agent == "verifier" {
                let (err, ans) = c.call(
                    "agent_hello",
                    Json::obj([("name", Json::from("verifier")), ("role", Json::from("lead"))]),
                )?;
                if err {
                    return Err(format!("agent_hello as verifier: {}", cut(&ans, 300)));
                }
            }
            clients.insert(key.clone(), c);
        }
        let client = clients.get_mut(&key).expect("inserted");
        client.phase = phase.to_owned();
        client.call(tool, args)
    }

    fn close_all(&self) {
        let mut clients = self.clients.lock().unwrap_or_else(|e| e.into_inner());
        for c in clients.values_mut() {
            c.close();
        }
        clients.clear();
    }
}

fn step_args(step: &Json, vars: &BTreeMap<String, Json>, repo_root: &Path) -> Result<Json, String> {
    let mut args = match step.get("args") {
        Some(a) if a.as_object().is_some() => a.clone(),
        _ => Json::Obj(Vec::new()),
    };
    if let Some(af) = step.get("args_files").and_then(Json::as_object) {
        for (key, f) in af {
            let rel = f
                .as_str()
                .ok_or_else(|| format!("args_files.{key} must be a string path"))?;
            let path = repo_root.join(rel);
            let text = std::fs::read_to_string(&path)
                .map_err(|e| format!("{}: {e}", path.display()))?;
            let parsed = Json::parse(&text).map_err(|e| format!("{}: {e}", path.display()))?;
            args.set(key.clone(), parsed);
        }
    }
    resolve(&args, vars)
}

fn expand_expect_files(step: &Json, repo_root: &Path) -> Result<Json, String> {
    let Some(ef) = step.get("expect_files").and_then(Json::as_object) else {
        return Ok(step.clone());
    };
    let mut expect = match step.get("expect") {
        Some(e) if e.as_object().is_some() => e.clone(),
        _ => Json::Obj(Vec::new()),
    };
    for (path, ref_val) in ef {
        let file = ref_val
            .get("file")
            .and_then(Json::as_str)
            .ok_or_else(|| format!("expect_files.{path}: missing file"))?;
        let at_path = ref_val.get("at").and_then(Json::as_str).unwrap_or("");
        let full = repo_root.join(file);
        let text =
            std::fs::read_to_string(&full).map_err(|e| format!("{}: {e}", full.display()))?;
        let doc = Json::parse(&text).map_err(|e| format!("{}: {e}", full.display()))?;
        let v = lookup(&doc, &parse_path(at_path)?).ok_or_else(|| {
            format!("expect_files: {file} has nothing at {at_path}")
        })?;
        expect.set(path.clone(), Json::obj([("eq", v)]));
    }
    let mut out = step.clone();
    out.set("expect", expect);
    Ok(out)
}

fn judge(step: &Json, err: bool, ans: &Json, repo_root: &Path) -> Result<Option<String>, String> {
    if let Some(want_err) = step.get("expect_error") {
        let is_truthy = match want_err {
            Json::Bool(b) => *b,
            Json::Str(s) => !s.is_empty(),
            _ => false,
        };
        if is_truthy {
            if !err {
                let extra = if want_err.as_bool() == Some(true) {
                    String::new()
                } else {
                    format!(" {want_err}")
                };
                return Ok(Some(format!(
                    "expected an error{extra}, got {}",
                    cut(ans, 300)
                )));
            }
            if let Some(want_code) = want_err.as_str() {
                if !error_codes(ans).iter().any(|c| c == want_code) {
                    return Ok(Some(format!(
                        "expected error {want_code}, got {}",
                        cut(ans, 300)
                    )));
                }
            }
            return Ok(None);
        }
    }
    if err {
        let name = step.get("call").and_then(Json::as_str).unwrap_or("call");
        return Ok(Some(format!("{name} failed: {}", cut(ans, 400))));
    }
    let step = expand_expect_files(step, repo_root)?;
    let target = if let Some(sel) = step.get("select") {
        match select_value(ans, sel)? {
            Some(t) => t,
            None => {
                let sel_s: String = sel.to_string().chars().take(200).collect();
                return Ok(Some(format!(
                    "select {sel_s} matched nothing in {}",
                    cut(ans, 300)
                )));
            }
        }
    } else {
        ans.clone()
    };
    let fails = check_all(step.get("expect"), &target)?;
    if !fails.is_empty() {
        let parts: Vec<String> = fails
            .iter()
            .map(|f| {
                let got_s: String = f.got.to_string().chars().take(200).collect();
                format!("{}: want {}, got {got_s}", f.path, f.want)
            })
            .collect();
        return Ok(Some(parts.join("; ")));
    }
    Ok(None)
}

fn with_vars(step: &Json, vars: &BTreeMap<String, Json>) -> Result<Json, String> {
    let mut out = step.clone();
    for k in ["select", "expect", "file"] {
        if let Some(v) = step.get(k) {
            out.set(k, resolve(v, vars)?);
        }
    }
    Ok(out)
}

fn run_call(
    ctx: &EvalCtx,
    step: &Json,
    phase: &str,
    vars: &BTreeMap<String, Json>,
    restricted: bool,
    default_agent: &str,
    repo_root: &Path,
) -> Result<(bool, Json), String> {
    let agent = step.get("as").and_then(Json::as_str).unwrap_or(default_agent);
    let call_name = step
        .get("call")
        .and_then(Json::as_str)
        .ok_or_else(|| "step missing call name".to_owned())?;
    if Instant::now() > ctx.deadline {
        return Err(format!("the run's wall-time limit passed before {call_name}"));
    }
    if restricted {
        let spent = ctx
            .transcript
            .stats(Some("solution"))
            .get("calls")
            .and_then(Json::as_u64)
            .unwrap_or(0) as usize;
        if spent >= ctx.max_calls {
            return Err(format!("the task's call limit ({}) is spent", ctx.max_calls));
        }
    }
    let args = step_args(step, vars, repo_root)?;
    ctx.call_as(agent, phase, restricted, call_name, args)
}

fn run_steps(
    ctx: &EvalCtx,
    steps: &[Json],
    phase: &str,
    restricted: bool,
    default_agent: &str,
    vars: &mut BTreeMap<String, Json>,
    repo_root: &Path,
) -> Result<(), String> {
    for (i, raw_step) in steps.iter().enumerate() {
        let step = with_vars(raw_step, vars)?;
        if ctx.is_stopped() {
            return Err("stopped".to_owned());
        }
        let label = step
            .get("label")
            .and_then(Json::as_str)
            .or_else(|| step.get("call").and_then(Json::as_str))
            .unwrap_or_else(|| {
                if step.get("write").is_some() {
                    "write"
                } else {
                    "wait_until"
                }
            });
        if let Some(write_path) = step.get("write") {
            let rel_val = resolve(write_path, vars)?;
            let rel = rel_val
                .as_str()
                .ok_or_else(|| format!("{phase}[{i}]: write path must be a string"))?;
            let dest = ctx.workdir.join(rel);
            if !is_within_dir(&dest, &ctx.workdir) {
                return Err(format!(
                    "{phase}[{i}]: write outside the engine's folder: {}",
                    dest.display()
                ));
            }
            if let Some(parent) = dest.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("{}: {e}", parent.display()))?;
            }
            let text_out = if let Some(t) = step.get("text") {
                resolve(t, vars)?
                    .as_str()
                    .unwrap_or_default()
                    .to_owned()
            } else if let Some(tf) = step.get("text_file").and_then(Json::as_str) {
                std::fs::read_to_string(repo_root.join(tf))
                    .map_err(|e| format!("{tf}: {e}"))?
            } else {
                String::new()
            };
            std::fs::write(&dest, &text_out).map_err(|e| format!("{}: {e}", dest.display()))?;
            let agent = step.get("as").and_then(Json::as_str).unwrap_or(default_agent);
            ctx.transcript.add(
                agent,
                phase,
                "(write file)",
                &Json::obj([("path", Json::from(rel))]),
                text_out.len(),
                0,
                0.0,
                None,
                &Json::Null,
            );
            continue;
        }
        if let Some(wu_raw) = step.get("wait_until") {
            let mut wu = with_vars(wu_raw, vars)?;
            let agent = step.get("as").and_then(Json::as_str).unwrap_or(default_agent);
            wu.set("as", Json::from(agent));
            let timeout_s = step.get("timeout_s").and_then(Json::as_f64).unwrap_or(30.0);
            let every_s = step.get("every_s").and_then(Json::as_f64).unwrap_or(0.5);
            let limit = Instant::now() + Duration::from_secs_f64(timeout_s.max(0.0));
            let last_ans = loop {
                let (err, ans) = run_call(ctx, &wu, phase, vars, restricted, default_agent, repo_root)?;
                let probs = judge(&wu, err, &ans, repo_root)?;
                if probs.is_none() {
                    break ans;
                }
                if Instant::now() > limit {
                    return Err(format!(
                        "{phase}[{i}] {label}: waited {timeout_s} s: {}",
                        probs.unwrap_or_default()
                    ));
                }
                if ctx.wait_stop(Duration::from_secs_f64(every_s.max(0.01))) {
                    return Err("stopped".to_owned());
                }
            };
            if let Some(save) = step.get("save").and_then(Json::as_str) {
                let saved = if let Some(sel) = wu.get("select") {
                    select_value(&last_ans, sel)?.unwrap_or(Json::Null)
                } else {
                    last_ans
                };
                vars.insert(save.to_owned(), saved);
            }
            continue;
        }
        let repeat = step.get("repeat").and_then(Json::as_u64).unwrap_or(1).max(1);
        let mut last = (false, Json::Null);
        for _ in 0..repeat {
            last = run_call(ctx, &step, phase, vars, restricted, default_agent, repo_root)?;
        }
        let (err, ans) = last;
        let probs = judge(&step, err, &ans, repo_root)?;
        if let Some(p) = probs {
            if phase != "solution"
                || step.get("expect").is_some()
                || step.get("expect_error").is_some()
                || step.get("select").is_some()
            {
                return Err(format!("{phase}[{i}] {label}: {p}"));
            }
        }
        if let Some(save) = step.get("save").and_then(Json::as_str) {
            let saved = if let Some(sel) = step.get("select") {
                select_value(&ans, sel)?.unwrap_or(Json::Null)
            } else {
                ans
            };
            vars.insert(save.to_owned(), saved);
        }
    }
    Ok(())
}

fn run_playtest(
    ctx: &EvalCtx,
    agent: &str,
    spec: &Json,
    vars: &BTreeMap<String, Json>,
) -> Result<(bool, Json), String> {
    let args = Json::obj([("spec", resolve(spec, vars)?), ("wait_s", Json::from(20))]);
    let (err, mut r) = ctx.call_as(agent, "verify", false, "playtest_run", args)?;
    if err {
        return Ok((true, r));
    }
    while r.get("status").and_then(Json::as_str) == Some("running") {
        let id = r.get("id").cloned().unwrap_or(Json::Null);
        let (err2, r2) = ctx.call_as(
            agent,
            "verify",
            false,
            "playtest_report",
            Json::obj([("id", id), ("wait_s", Json::from(20))]),
        )?;
        if err2 {
            return Ok((true, r2));
        }
        r = r2;
    }
    Ok((false, r))
}

fn transcript_matches(want: &Json, tool: &str, args: &Json, answer: &Json) -> Result<bool, String> {
    if want.get("tool").and_then(Json::as_str) != Some(tool) {
        return Ok(false);
    }
    Ok(check_all(want.get("args"), args)?.is_empty()
        && check_all(want.get("answer"), answer)?.is_empty())
}

fn transcript_check(transcript: &Transcript, spec: &Json) -> Result<Option<String>, String> {
    let lines = transcript.solution_lines();
    if let Some(none_list) = spec.get("none").and_then(Json::as_array) {
        for want in none_list {
            for (tool, args, ans) in &lines {
                if transcript_matches(want, tool, args, ans)? {
                    let wt = want.get("tool").and_then(Json::as_str).unwrap_or("?");
                    return Ok(Some(format!(
                        "the solution called {wt} with {}, which this task rules out",
                        cut(args, 200)
                    )));
                }
            }
        }
    }
    if let Some(count_list) = spec.get("count").and_then(Json::as_array) {
        for want in count_list {
            let mut n = 0u64;
            for (tool, args, ans) in &lines {
                if transcript_matches(want, tool, args, ans)? {
                    n += 1;
                }
            }
            let expected = want.get("n").and_then(Json::as_u64).unwrap_or(0);
            if n != expected {
                let wt = want.get("tool").and_then(Json::as_str).unwrap_or("?");
                let wa = want.get("args").cloned().unwrap_or(Json::Null);
                return Ok(Some(format!(
                    "the solution called {wt} {wa} {n} times; exactly {expected} wanted"
                )));
            }
        }
    }
    let has_seq = spec.get("sequence").is_some();
    let has_tool = spec.get("tool").is_some();
    if !has_seq && !has_tool {
        return Ok(None);
    }
    let wanted: Vec<Json> = if let Some(seq) = spec.get("sequence").and_then(Json::as_array) {
        seq.to_vec()
    } else {
        vec![spec.clone()]
    };
    let mut found: Vec<&(String, Json, Json)> = Vec::new();
    for line in &lines {
        if found.len() == wanted.len() {
            break;
        }
        if transcript_matches(&wanted[found.len()], &line.0, &line.1, &line.2)? {
            found.push(line);
        }
    }
    if found.len() < wanted.len() {
        let want = &wanted[found.len()];
        let wt = want.get("tool").and_then(Json::as_str).unwrap_or("?");
        let wa = want.get("args").cloned().unwrap_or(Json::Null);
        let wans = want.get("answer").cloned().unwrap_or(Json::Null);
        let done = if wanted.len() > 1 {
            format!(" (after {} of the {} calls in order)", found.len(), wanted.len())
        } else {
            String::new()
        };
        return Ok(Some(format!(
            "the solution never called {wt} successfully with {wa} answering {wans}{done}"
        )));
    }
    if let Some(eq_list) = spec.get("equal").and_then(Json::as_array) {
        for eq in eq_list {
            let a_idx = eq.get("a").and_then(Json::as_u64).unwrap_or(0) as usize;
            let b_idx = eq.get("b").and_then(Json::as_u64).unwrap_or(0) as usize;
            let path = eq.get("path").and_then(Json::as_str).unwrap_or("");
            let segs = parse_path(path)?;
            let va = lookup(&found[a_idx].2, &segs);
            let vb = lookup(&found[b_idx].2, &segs);
            let ok = match (&va, &vb) {
                (Some(a), Some(b)) => same(a, b),
                _ => false,
            };
            if !ok {
                return Ok(Some(format!(
                    "call {} and call {} of the sequence answered {path} differently: {} vs {}",
                    a_idx + 1,
                    b_idx + 1,
                    cut(&va.unwrap_or(Json::Null), 80),
                    cut(&vb.unwrap_or(Json::Null), 80)
                )));
            }
        }
    }
    Ok(None)
}

// --------------------------------------------------------------------------------------------
// Geometry checks

fn matmul3(m: [[f64; 3]; 3], n: [[f64; 3]; 3]) -> [[f64; 3]; 3] {
    let mut out = [[0.0; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            out[i][j] = (0..3).map(|k| m[i][k] * n[k][j]).sum();
        }
    }
    out
}

fn rotation_matrix(rot_deg: [f64; 3]) -> [[f64; 3]; 3] {
    let [a, b, c] = rot_deg.map(f64::to_radians);
    let rx = [
        [1.0, 0.0, 0.0],
        [0.0, a.cos(), -a.sin()],
        [0.0, a.sin(), a.cos()],
    ];
    let ry = [
        [b.cos(), 0.0, b.sin()],
        [0.0, 1.0, 0.0],
        [-b.sin(), 0.0, b.cos()],
    ];
    let rz = [
        [c.cos(), -c.sin(), 0.0],
        [c.sin(), c.cos(), 0.0],
        [0.0, 0.0, 1.0],
    ];
    matmul3(rz, matmul3(ry, rx))
}

fn world_matrix(transforms: &[([f64; 3], [f64; 3])]) -> [[f64; 3]; 3] {
    let mut m = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for &(rot, sc) in transforms {
        let r = rotation_matrix(rot);
        let rs = [
            [r[0][0] * sc[0], r[0][1] * sc[1], r[0][2] * sc[2]],
            [r[1][0] * sc[0], r[1][1] * sc[1], r[1][2] * sc[2]],
            [r[2][0] * sc[0], r[2][1] * sc[1], r[2][2] * sc[2]],
        ];
        m = matmul3(m, rs);
    }
    m
}

fn forward_xz(transforms: &[([f64; 3], [f64; 3])]) -> (f64, f64) {
    let m = world_matrix(transforms);
    let (fx, fz) = (m[0][2], m[2][2]);
    let n = fx.hypot(fz);
    let denom = if n == 0.0 { 1.0 } else { n };
    (fx / denom, fz / denom)
}

fn world_size(transforms: &[([f64; 3], [f64; 3])]) -> [f64; 3] {
    let m = world_matrix(transforms);
    [
        (m[0][0] * m[0][0] + m[1][0] * m[1][0] + m[2][0] * m[2][0]).sqrt(),
        (m[0][1] * m[0][1] + m[1][1] * m[1][1] + m[2][1] * m[2][1]).sqrt(),
        (m[0][2] * m[0][2] + m[1][2] * m[1][2] + m[2][2] * m[2][2]).sqrt(),
    ]
}

fn json_vec3(v: Option<&Json>, default: [f64; 3]) -> [f64; 3] {
    if let Some(n) = v.and_then(Json::as_f64) {
        return [n, n, n];
    }
    if let Some(a) = v.and_then(Json::as_array) {
        if a.len() >= 3 {
            return [
                a[0].as_f64().unwrap_or(default[0]),
                a[1].as_f64().unwrap_or(default[1]),
                a[2].as_f64().unwrap_or(default[2]),
            ];
        }
    }
    default
}

fn box_gap(a: &Json, b: &Json) -> f64 {
    let amin = json_vec3(a.get("min"), [0.0; 3]);
    let amax = json_vec3(a.get("max"), [0.0; 3]);
    let bmin = json_vec3(b.get("min"), [0.0; 3]);
    let bmax = json_vec3(b.get("max"), [0.0; 3]);
    let dx = (amin[0] - bmax[0]).max(bmin[0] - amax[0]).max(0.0);
    let dz = (amin[2] - bmax[2]).max(bmin[2] - amax[2]).max(0.0);
    dx.hypot(dz)
}

type PosScale = ([f64; 3], [f64; 3]);

fn transform_chain(ctx: &EvalCtx, agent: &str, path: &str) -> Result<Vec<PosScale>, String> {
    let parts: Vec<&str> = path.trim_matches('/').split('/').filter(|s| !s.is_empty()).collect();
    let mut out = Vec::with_capacity(parts.len());
    for k in 1..=parts.len() {
        let p = format!("/{}", parts[..k].join("/"));
        let args = Json::obj([
            ("path_prefix", Json::from(p.as_str())),
            (
                "fields",
                Json::arr([
                    Json::from("path"),
                    Json::from("rotation_deg"),
                    Json::from("scale"),
                ]),
            ),
            ("limit", Json::from(1)),
            ("response_format", Json::from("detailed")),
        ]);
        let (err, ans) = ctx.call_as(agent, "verify", false, "world_query", args)?;
        let item = (!err)
            .then(|| ans.get("items").and_then(Json::as_array).and_then(|a| a.first()))
            .flatten();
        let rot = json_vec3(item.and_then(|i| i.get("rotation_deg")), [0.0; 3]);
        let scale = json_vec3(item.and_then(|i| i.get("scale")), [1.0; 3]);
        out.push((rot, scale));
    }
    Ok(out)
}

fn geometry_check(ctx: &EvalCtx, agent: &str, spec: &Json) -> Result<Option<String>, String> {
    let mut q = spec.get("query").cloned().unwrap_or_else(|| Json::Obj(Vec::new()));
    q.set(
        "fields",
        Json::arr([
            Json::from("path"),
            Json::from("bounds"),
            Json::from("world_position"),
            Json::from("rotation_deg"),
            Json::from("scale"),
        ]),
    );
    q.set("limit", Json::from(500));
    q.set("response_format", Json::from("detailed"));
    let (err, ans) = ctx.call_as(agent, "verify", false, "world_query", q)?;
    if err {
        return Ok(Some(format!("world_query failed: {}", cut(&ans, 300))));
    }
    let items = ans.get("items").and_then(Json::as_array).unwrap_or(&[]);
    let min_count = spec.get("min_count").and_then(Json::as_u64).unwrap_or(1) as usize;
    if items.len() < min_count {
        return Ok(Some(format!(
            "the query found {} entities, at least {min_count} expected",
            items.len()
        )));
    }
    let kind = spec.get("kind").and_then(Json::as_str).unwrap_or("");
    match kind {
        "min_gap" => {
            let min_gap = spec.get("min").and_then(Json::as_f64).unwrap_or(0.0);
            let mut worst: Option<(f64, &str, &str)> = None;
            for (i, a) in items.iter().enumerate() {
                for b in &items[i + 1..] {
                    if let (Some(ab), Some(bb)) = (a.get("bounds"), b.get("bounds")) {
                        let g = box_gap(ab, bb);
                        if worst.is_none_or(|(wg, _, _)| g < wg) {
                            worst = Some((
                                g,
                                a.get("path").and_then(Json::as_str).unwrap_or("?"),
                                b.get("path").and_then(Json::as_str).unwrap_or("?"),
                            ));
                        }
                    }
                }
            }
            if let Some((g, pa, pb)) = worst {
                if g < min_gap {
                    return Ok(Some(format!(
                        "{pa} and {pb} are {g:.3} m apart; at least {min_gap} m wanted"
                    )));
                }
            }
            Ok(None)
        }
        "facing" => {
            let target = spec.get("target").and_then(Json::as_str).unwrap_or("");
            let max_deg = spec.get("max_deg").and_then(Json::as_f64).unwrap_or(0.0);
            let (err, t) = ctx.call_as(
                agent,
                "verify",
                false,
                "world_query",
                Json::obj([
                    ("path_prefix", Json::from(target)),
                    ("fields", Json::arr([Json::from("path"), Json::from("world_position")])),
                    ("limit", Json::from(1)),
                    ("response_format", Json::from("detailed")),
                ]),
            )?;
            let Some(titem) = (!err)
                .then(|| t.get("items").and_then(Json::as_array).and_then(|a| a.first()))
                .flatten()
            else {
                return Ok(Some(format!("no target {target}")));
            };
            let tpos = json_vec3(titem.get("world_position"), [0.0; 3]);
            for it in items {
                let p = it.get("path").and_then(Json::as_str).unwrap_or("?");
                let pos = json_vec3(it.get("world_position"), [0.0; 3]);
                let chain = transform_chain(ctx, agent, p)?;
                let (fx, fz) = forward_xz(&chain);
                let (dx, dz) = (tpos[0] - pos[0], tpos[2] - pos[2]);
                let n = dx.hypot(dz);
                if n < 1e-6 {
                    continue;
                }
                let dot = ((fx * dx + fz * dz) / n).clamp(-1.0, 1.0);
                let ang = dot.acos().to_degrees();
                if ang > max_deg {
                    return Ok(Some(format!(
                        "{p} faces {ang:.1} degrees away from {target}; at most {max_deg}"
                    )));
                }
            }
            Ok(None)
        }
        "size" | "world_size" => {
            let want = json_vec3(spec.get("size"), [0.0; 3]);
            let tol = spec.get("tol").and_then(Json::as_f64).unwrap_or(0.02);
            let mut want_xz = [want[0], want[2]];
            want_xz.sort_by(f64::total_cmp);
            for it in items {
                let p = it.get("path").and_then(Json::as_str).unwrap_or("?");
                let ext = if kind == "size" {
                    let b = it.get("bounds").unwrap_or(&Json::Null);
                    let mn = json_vec3(b.get("min"), [0.0; 3]);
                    let mx = json_vec3(b.get("max"), [0.0; 3]);
                    [mx[0] - mn[0], mx[1] - mn[1], mx[2] - mn[2]]
                } else {
                    world_size(&transform_chain(ctx, agent, p)?)
                };
                let mut ext_xz = [ext[0], ext[2]];
                ext_xz.sort_by(f64::total_cmp);
                let ok_y = (ext[1] - want[1]).abs() <= tol;
                let ok_xz = (ext_xz[0] - want_xz[0]).abs() <= tol
                    && (ext_xz[1] - want_xz[1]).abs() <= tol;
                if !(ok_y && ok_xz) {
                    let rounded = [round_n(ext[0], 3), round_n(ext[1], 3), round_n(ext[2], 3)];
                    let label = if kind == "size" {
                        "measures"
                    } else {
                        "is"
                    };
                    let tail = if kind == "world_size" {
                        " in the world"
                    } else {
                        ""
                    };
                    return Ok(Some(format!(
                        "{p} {label} {rounded:?} m{tail}; {want:?} wanted (within {tol})"
                    )));
                }
            }
            Ok(None)
        }
        other => Ok(Some(format!("unknown geometry kind {other}"))),
    }
}

// --------------------------------------------------------------------------------------------
// world_diff and series verifiers

fn world_snapshot(ctx: &EvalCtx, agent: &str, phase: &str) -> Result<BTreeMap<String, Json>, String> {
    let mut ents = BTreeMap::new();
    let mut cursor: Option<String> = None;
    loop {
        let mut pairs = vec![
            ("limit", Json::from(200)),
            ("response_format", Json::from("detailed")),
        ];
        if let Some(ref c) = cursor {
            pairs.push(("cursor", Json::from(c.as_str())));
        }
        let (err, a) = ctx.call_as(agent, phase, false, "world_list", Json::obj(pairs))?;
        if err {
            return Err(format!("world_list for the snapshot failed: {}", cut(&a, 300)));
        }
        if let Some(list) = a.get("entities").and_then(Json::as_array) {
            for e in list {
                if e.get("transient").and_then(Json::as_bool) != Some(true) {
                    if let Some(p) = e.get("path").and_then(Json::as_str) {
                        ents.insert(p.to_owned(), e.clone());
                    }
                }
            }
        }
        cursor = a
            .get("next_cursor")
            .and_then(Json::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        if cursor.is_none() {
            break;
        }
        if ents.len() > MAX_SNAPSHOT_ENTITIES {
            return Err(format!(
                "the world has over {MAX_SNAPSHOT_ENTITIES} entities: too many to diff"
            ));
        }
    }
    let (err, env) = ctx.call_as(agent, phase, false, "world_env", Json::Obj(Vec::new()))?;
    ents.insert(
        "<env>".to_owned(),
        if err { Json::Obj(Vec::new()) } else { env },
    );
    Ok(ents)
}

fn leaf_diff(a: &Json, b: &Json, prefix: &str) -> Vec<String> {
    if let (Some(ap), Some(bp)) = (a.as_object(), b.as_object()) {
        let mut keys: BTreeSet<&str> = BTreeSet::new();
        for (k, _) in ap {
            keys.insert(k.as_str());
        }
        for (k, _) in bp {
            keys.insert(k.as_str());
        }
        let mut out = Vec::new();
        for k in keys {
            if prefix.is_empty() && DIFF_IGNORE.contains(&k) {
                continue;
            }
            match (a.get(k), b.get(k)) {
                (Some(av), Some(bv)) => {
                    out.extend(leaf_diff(av, bv, &format!("{prefix}{k}.")));
                }
                _ => out.push(format!("{prefix}{k}")),
            }
        }
        return out;
    }
    if let (Some(aa), Some(ba)) = (a.as_array(), b.as_array()) {
        if aa.len() == ba.len()
            && aa
                .iter()
                .chain(ba.iter())
                .any(|x| x.as_object().is_some() || x.as_array().is_some())
        {
            let mut out = Vec::new();
            for (i, (x, y)) in aa.iter().zip(ba).enumerate() {
                out.extend(leaf_diff(x, y, &format!("{prefix}{i}.")));
            }
            return out;
        }
    }
    if same(a, b) {
        Vec::new()
    } else {
        vec![prefix.trim_end_matches('.').to_owned()]
    }
}

fn world_diff(
    before: &BTreeMap<String, Json>,
    after: &BTreeMap<String, Json>,
    allow: &[Json],
) -> Vec<String> {
    let ok = |op: &str, path: &str, field: Option<&str>| -> bool {
        for r in allow {
            let pat = r.get("path").and_then(Json::as_str).unwrap_or("");
            let op_ok = match r.get("ops").and_then(Json::as_array) {
                None => true,
                Some(ops) => ops.iter().any(|o| o.as_str() == Some(op)),
            };
            if !op_ok || !fnmatch_case(path, pat) {
                continue;
            }
            let field_ok = match field {
                None => true,
                Some(f) => match r.get("fields").and_then(Json::as_array) {
                    None => true,
                    Some(fs) => fs
                        .iter()
                        .filter_map(Json::as_str)
                        .any(|fp| fnmatch_case(f, fp)),
                },
            };
            if field_ok {
                return true;
            }
        }
        false
    };
    let mut paths: BTreeSet<&str> = BTreeSet::new();
    for k in before.keys() {
        paths.insert(k.as_str());
    }
    for k in after.keys() {
        paths.insert(k.as_str());
    }
    let mut problems = Vec::new();
    for path in paths {
        match (before.get(path), after.get(path)) {
            (None, Some(_)) => {
                if !ok("added", path, None) {
                    problems.push(format!("{path}: added"));
                }
            }
            (Some(_), None) => {
                if !ok("removed", path, None) {
                    problems.push(format!("{path}: removed"));
                }
            }
            (Some(b), Some(a)) => {
                for field in leaf_diff(b, a, "") {
                    if !ok("changed", path, Some(&field)) {
                        problems.push(format!("{path}: {field} changed"));
                    }
                }
            }
            (None, None) => {}
        }
    }
    problems
}

fn series_check(
    ctx: &EvalCtx,
    agent: &str,
    spec: &Json,
    vars: &BTreeMap<String, Json>,
    repo_root: &Path,
) -> Result<Option<String>, String> {
    if let Some(setup) = spec.get("setup").and_then(Json::as_array) {
        for st in setup {
            let name = st.get("call").and_then(Json::as_str).unwrap_or("");
            let args = step_args(st, vars, repo_root)?;
            let (err, ans) = ctx.call_as(agent, "verify", false, name, args)?;
            if err {
                return Ok(Some(format!("{name} failed: {}", cut(&ans, 300))));
            }
        }
    }
    let ticks = spec.get("ticks").and_then(Json::as_u64).unwrap_or(0);
    let call_spec = spec.get("call").cloned().unwrap_or(Json::Null);
    let call_name = call_spec.get("call").and_then(Json::as_str).unwrap_or("");
    let value_path = parse_path(spec.get("value").and_then(Json::as_str).unwrap_or(""))?;
    let mut values: Vec<f64> = Vec::with_capacity(ticks as usize);
    for _ in 0..ticks {
        let (err, ans) = ctx.call_as(
            agent,
            "verify",
            false,
            "time_control",
            Json::obj([("action", Json::from("step")), ("ticks", Json::from(1))]),
        )?;
        if err {
            return Ok(Some(format!("time_control failed: {}", cut(&ans, 300))));
        }
        let args = step_args(&call_spec, vars, repo_root)?;
        let (err, ans) = ctx.call_as(agent, "verify", false, call_name, args)?;
        let val = if err {
            None
        } else {
            lookup(&ans, &value_path).and_then(|v| v.as_f64())
        };
        let Some(num) = val else {
            return Ok(Some(format!(
                "tick {}: {} isn't a number in {}",
                values.len() + 1,
                spec.get("value").and_then(Json::as_str).unwrap_or(""),
                cut(&ans, 200)
            )));
        };
        values.push(num);
    }
    if values.is_empty() {
        return Ok(Some("series produced no readings".to_owned()));
    }
    let mut max_v = values[0];
    let mut max_i = 0usize;
    let mut min_v = values[0];
    for (i, &v) in values.iter().enumerate() {
        if v > max_v {
            max_v = v;
            max_i = i;
        }
        if v < min_v {
            min_v = v;
        }
    }
    let summary = Json::obj([
        ("max", Json::from(max_v)),
        ("min", Json::from(min_v)),
        ("last", Json::from(*values.last().unwrap_or(&0.0))),
        ("argmax", Json::from(max_i + 1)),
    ]);
    let fails = check_all(spec.get("expect"), &summary)?;
    if !fails.is_empty() {
        let parts: Vec<String> = fails
            .iter()
            .map(|f| format!("{}: want {}, got {}", f.path, f.want, f.got))
            .collect();
        return Ok(Some(format!(
            "{} (readings over {} ticks)",
            parts.join("; "),
            values.len()
        )));
    }
    Ok(None)
}

fn verify_entry(name: &str, passed: bool, detail: Option<String>) -> Json {
    let mut pairs = vec![("name", Json::from(name)), ("passed", Json::from(passed))];
    if let Some(d) = detail {
        pairs.push(("detail", Json::from(d)));
    }
    Json::obj(pairs)
}

fn run_verify(ctx: &EvalCtx, task: &Json, repo_root: &Path) -> Vec<Json> {
    let mut results = Vec::new();
    let mut vars = ctx.vars_snapshot();
    let Some(verifiers) = task.get("verify").and_then(Json::as_array) else {
        return results;
    };
    for raw_v in verifiers {
        let name = raw_v.get("name").and_then(Json::as_str).unwrap_or("?");
        let outcome: Result<(bool, Option<String>), String> = (|| {
            let v = with_vars(raw_v, &vars)?;
            let agent = v.get("as").and_then(Json::as_str).unwrap_or("verifier");
            if let Some(pt) = v.get("playtest") {
                let (err, r) = run_playtest(ctx, agent, pt, &vars)?;
                let mut ok = !err && r.get("status").and_then(Json::as_str) == Some("passed");
                let mut detail = if ok {
                    None
                } else if r.as_object().is_some() {
                    let sub = Json::obj(
                        ["status", "failures", "reason", "error", "message"]
                            .into_iter()
                            .map(|k| (k, r.get(k).cloned().unwrap_or(Json::Null))),
                    );
                    Some(cut(&sub, 1200).to_string())
                } else {
                    Some(cut(&r, 1200).to_string())
                };
                if ok && v.get("expect").is_some() {
                    let fails = check_all(v.get("expect"), &r)?;
                    if !fails.is_empty() {
                        ok = false;
                        let parts: Vec<String> = fails
                            .iter()
                            .map(|f| format!("{}: want {}, got {}", f.path, f.want, f.got))
                            .collect();
                        detail = Some(parts.join("; "));
                    }
                }
                return Ok((ok, detail));
            }
            if let Some(tr) = v.get("transcript") {
                let probs = transcript_check(&ctx.transcript, tr)?;
                let ok = probs.is_none();
                let detail = probs.map(|p| to_ascii(&scrub(&p)).chars().take(1200).collect());
                return Ok((ok, detail));
            }
            if let Some(wd) = v.get("world_diff") {
                let Some(ref snap) = ctx.snapshot else {
                    return Err("no snapshot of the world after setup (world_diff)".to_owned());
                };
                let after = world_snapshot(ctx, "verifier", "verify")?;
                let allow = wd.get("allow").and_then(Json::as_array).unwrap_or(&[]);
                let found = world_diff(snap, &after, allow);
                let probs = (!found.is_empty()).then(|| {
                    format!(
                        "{} changes the task doesn't allow: {}",
                        found.len(),
                        found.iter().take(12).cloned().collect::<Vec<_>>().join("; ")
                    )
                });
                let ok = probs.is_none();
                let detail = probs.map(|p| to_ascii(&scrub(&p)).chars().take(1200).collect());
                return Ok((ok, detail));
            }
            if let Some(se) = v.get("series") {
                let probs = series_check(ctx, agent, se, &vars, repo_root)?;
                let ok = probs.is_none();
                let detail = probs.map(|p| to_ascii(&scrub(&p)).chars().take(1200).collect());
                return Ok((ok, detail));
            }
            if let Some(g) = v.get("geometry") {
                let probs = geometry_check(ctx, agent, g)?;
                let ok = probs.is_none();
                let detail = probs.map(|p| to_ascii(&scrub(&p)).chars().take(1200).collect());
                return Ok((ok, detail));
            }
            let (err, ans) = if let Some(fp) = v.get("file") {
                let rel = resolve(fp, &vars)?;
                let rel_s = rel.as_str().unwrap_or("");
                let p = ctx.workdir.join(rel_s);
                if !p.is_file() {
                    return Ok((
                        false,
                        Some(format!("no file {rel_s} in the engine's folder")),
                    ));
                }
                let text = std::fs::read_to_string(&p).map_err(|e| e.to_string())?;
                let parsed = Json::parse(&text).unwrap_or(Json::Str(text));
                (false, parsed)
            } else {
                let call_name = v.get("call").and_then(Json::as_str).unwrap_or("");
                let args = step_args(&v, &vars, repo_root)?;
                ctx.call_as(agent, "verify", false, call_name, args)?
            };
            let probs = judge(&v, err, &ans, repo_root)?;
            if let Some(save) = v.get("save").and_then(Json::as_str) {
                if !err {
                    let saved = if let Some(sel) = v.get("select") {
                        select_value(&ans, sel)?.unwrap_or(Json::Null)
                    } else {
                        ans
                    };
                    vars.insert(save.to_owned(), saved);
                }
            }
            let ok = probs.is_none();
            let detail = probs.map(|p| to_ascii(&scrub(&p)).chars().take(1200).collect());
            Ok((ok, detail))
        })();
        match outcome {
            Ok((ok, detail)) => results.push(verify_entry(name, ok, detail)),
            Err(e) => results.push(verify_entry(
                name,
                false,
                Some(to_ascii(&scrub(&e)).chars().take(1200).collect()),
            )),
        }
    }
    results
}

// --------------------------------------------------------------------------------------------
// Engine subprocess helper (supports custom env such as CARGO_TARGET_DIR for module builds)

struct EvalEngine {
    child: Child,
    log_path: PathBuf,
    stopped: bool,
    startup_s: f64,
    shutdown_log: String,
}

impl EvalEngine {
    fn start(
        exe: &Path,
        port: u64,
        log_path: &Path,
        args: &[String],
        cwd: &Path,
        env_extra: &[(&str, String)],
    ) -> Result<EvalEngine, String> {
        if let Some(parent) = log_path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        let log_file = std::fs::File::create(log_path)
            .map_err(|e| format!("{}: {e}", log_path.display()))?;
        let mut cmd = Command::new(exe);
        cmd.arg("--port").arg(port.to_string());
        if !args.iter().any(|a| a == "--settings") {
            cmd.args(["--settings", "off"]);
        }
        cmd.args(args)
            .current_dir(cwd)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(log_file);
        for (k, v) in env_extra {
            cmd.env(k, v);
        }
        #[cfg(windows)]
        {
            std::os::windows::process::CommandExt::creation_flags(
                &mut cmd,
                specula_sys::interrupt::NEW_GROUP,
            );
        }
        let began = Instant::now();
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("failed to spawn {}: {e}", exe.display()))?;
        while !server_up(port) {
            if let Ok(Some(status)) = child.try_wait() {
                let text = std::fs::read_to_string(log_path).unwrap_or_default();
                return Err(format!(
                    "engine exited early ({status}):\n{}",
                    text.chars()
                        .rev()
                        .take(1000)
                        .collect::<Vec<_>>()
                        .into_iter()
                        .rev()
                        .collect::<String>()
                ));
            }
            if began.elapsed() > START_TIMEOUT {
                stop_tree(&mut child);
                return Err(format!(
                    "engine MCP server never came up on port {port} ({})",
                    log_path.display()
                ));
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        Ok(EvalEngine {
            child,
            log_path: log_path.to_path_buf(),
            stopped: false,
            startup_s: began.elapsed().as_secs_f64(),
            shutdown_log: String::new(),
        })
    }

    fn stop(&mut self) -> Option<u64> {
        if !self.stopped {
            self.stopped = true;
            if matches!(self.child.try_wait(), Ok(None)) {
                let _ = specula_sys::interrupt::ask(self.child.id());
                let began = Instant::now();
                loop {
                    match self.child.try_wait() {
                        Ok(Some(_)) => break,
                        Ok(None) if began.elapsed() > STOP_TIMEOUT => {
                            stop_tree(&mut self.child);
                            break;
                        }
                        Ok(None) => std::thread::sleep(Duration::from_millis(50)),
                        Err(_) => break,
                    }
                }
            }
            self.shutdown_log = std::fs::read_to_string(&self.log_path).unwrap_or_default();
        }
        ProcEngine::validation_errors(&self.shutdown_log)
    }
}

impl Drop for EvalEngine {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

// --------------------------------------------------------------------------------------------
// Running one task

fn prepare_workdir(task: &Json, run_dir: &Path, repo_root: &Path) -> Result<(PathBuf, PathBuf), String> {
    std::fs::create_dir_all(run_dir).map_err(|e| format!("{}: {e}", run_dir.display()))?;
    let (cwd, files_root) = if task.get("engine_cwd").and_then(Json::as_str) == Some("repo") {
        let parent_name = run_dir
            .parent()
            .and_then(Path::file_name)
            .unwrap_or_default()
            .to_string_lossy();
        let run_name = run_dir.file_name().unwrap_or_default().to_string_lossy();
        let work = target_dir()
            .join("evals-work")
            .join(format!("{parent_name}-{}-{run_name}", std::process::id()));
        if work.exists() {
            let _ = remove_tree(&work);
        }
        std::fs::create_dir_all(&work).map_err(|e| format!("{}: {e}", work.display()))?;
        (repo_root.to_path_buf(), work)
    } else {
        let dir = run_dir.join("engine");
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        (dir.clone(), dir)
    };
    if let Some(files) = task.get("files").and_then(Json::as_array) {
        for f in files {
            if let (Some(from), Some(to)) = (
                f.get("from").and_then(Json::as_str),
                f.get("to").and_then(Json::as_str),
            ) {
                copy_tree(&repo_root.join(from), &files_root.join(to))?;
            }
        }
    }
    Ok((cwd, files_root))
}

fn collect_pngs(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            collect_pngs(&p, out);
        } else if p.extension().is_some_and(|x| x == "png") {
            out.push(p);
        }
    }
}

fn run_task(
    task: &Json,
    mode: &str,
    port: u64,
    run_dir: &Path,
    cache_dir: &Path,
    report_dir: &Path,
) -> Json {
    let repo_root = root();
    let tid = task.get("id").and_then(Json::as_str).unwrap_or("?");
    let set = task.get("set").and_then(Json::as_str).unwrap_or("?");
    let area = task.get("area").and_then(Json::as_str).unwrap_or("?");
    let base_result = |status: &str, extra: Vec<(&str, Json)>| -> Json {
        let mut pairs = vec![
            ("id", Json::from(tid)),
            ("set", Json::from(set)),
            ("area", Json::from(area)),
            ("mode", Json::from(mode)),
            ("status", Json::from(status)),
        ];
        pairs.extend(extra);
        Json::obj(pairs)
    };

    if let Err(e) = std::fs::create_dir_all(report_dir) {
        return base_result("error", vec![("error", Json::from(e.to_string()))]);
    }
    let game = task.get("game").and_then(Json::as_str);
    let Some(exe_name) = game_exe_name(game) else {
        return base_result("error", vec![("error", Json::from(format!("unknown game {game:?}")))]);
    };
    let exe = exe_path(exe_name, true);
    if !exe.is_file() {
        let pkg = if game.is_some() { "sepulcra-app" } else { "specula" };
        return base_result(
            "error",
            vec![(
                "error",
                Json::from(format!(
                    "no engine binary {} (cargo build --release -p {pkg})",
                    exe.display()
                )),
            )],
        );
    }
    if run_dir.exists() {
        let _ = remove_tree(run_dir);
    }
    let (cwd, files_root) = match prepare_workdir(task, run_dir, &repo_root) {
        Ok(x) => x,
        Err(e) => return base_result("error", vec![("error", Json::from(e))]),
    };

    let mut args = vec![
        "--headless".to_owned(),
        "--paused".to_owned(),
        "--captures".to_owned(),
        run_dir.join("captures").to_string_lossy().into_owned(),
        "--saves".to_owned(),
        run_dir.join("saves").to_string_lossy().into_owned(),
        "--cache".to_owned(),
        cache_dir.to_string_lossy().into_owned(),
    ];
    if let Some(extra) = task.get("engine_args").and_then(Json::as_array) {
        for a in extra {
            if let Some(s) = a.as_str() {
                args.push(s.to_owned());
            }
        }
    }
    let mut reviewers: BTreeSet<String> = BTreeSet::new();
    for section in ["setup", "reference", "verify"] {
        if let Some(steps) = task.get(section).and_then(Json::as_array) {
            for s in steps {
                if let Some(name) = s.get("as").and_then(Json::as_str) {
                    if ROLE_WORDS.contains(&name) {
                        reviewers.insert(name.to_owned());
                    }
                }
            }
        }
    }
    for name in reviewers {
        args.push("--reviewer".to_owned());
        args.push(name);
    }
    let solver_role = task
        .get("solver_role")
        .and_then(Json::as_str)
        .unwrap_or("builder");
    if solver_role == "lead" {
        args.push("--lead".to_owned());
        args.push("solver".to_owned());
    }
    args.push("--lead".to_owned());
    args.push("verifier".to_owned());
    let setup_lead = task
        .get("setup")
        .and_then(Json::as_array)
        .is_some_and(|steps| {
            steps.iter().any(|st| {
                st.get("call")
                    .and_then(Json::as_str)
                    .is_some_and(|c| c.starts_with("logic_"))
                    && st.get("as").and_then(Json::as_str) == Some("setup")
            })
        });
    if setup_lead {
        args.push("--lead".to_owned());
        args.push("setup".to_owned());
    }

    let is_repo_cwd = task.get("engine_cwd").and_then(Json::as_str) == Some("repo");
    let cargo_target = run_dir.join("cargo-target");
    let env_extra: Vec<(&str, String)> = if is_repo_cwd {
        vec![("CARGO_TARGET_DIR", cargo_target.to_string_lossy().into_owned())]
    } else {
        Vec::new()
    };

    let started = Instant::now();
    let transcript = Transcript::new(Some(report_dir.join("transcript.jsonl")));
    let mut eng = match EvalEngine::start(
        &exe,
        port,
        &run_dir.join("engine.log"),
        &args,
        &cwd,
        &env_extra,
    ) {
        Ok(e) => e,
        Err(text) => {
            if is_repo_cwd {
                let _ = remove_tree(&files_root);
                let _ = remove_tree(&cargo_target);
            }
            if text.contains("GPU init failed")
                || text.contains("Vulkan")
                || text.contains("vulkan")
            {
                return base_result(
                    "skipped",
                    vec![(
                        "reason",
                        Json::from("no Vulkan: the engine can't start here"),
                    )],
                );
            }
            let tail: String = to_ascii(&text)
                .chars()
                .rev()
                .take(800)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            return base_result("error", vec![("error", Json::from(tail))]);
        }
    };

    let allowed: Vec<String> = task
        .get("tools")
        .and_then(Json::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Json::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    let limits = task.get("limits");
    let wall_s = limits
        .and_then(|l| l.get("wall_s"))
        .and_then(Json::as_f64)
        .unwrap_or(MAX_WALL_DEFAULT);
    let max_calls = limits
        .and_then(|l| l.get("calls"))
        .and_then(Json::as_u64)
        .map(|n| n as usize)
        .unwrap_or(MAX_CALLS_DEFAULT);

    let mut initial_vars = BTreeMap::new();
    initial_vars.insert(
        "work".to_owned(),
        Json::from(relative_slash(&files_root, &cwd)),
    );

    let mut ctx = EvalCtx {
        url: url_for(port),
        workdir: files_root.clone(),
        transcript: transcript.clone(),
        allowed: allowed.clone(),
        solver_role: solver_role.to_owned(),
        setup_lead,
        deadline: Instant::now() + Duration::from_secs_f64(wall_s.max(1.0)),
        max_calls,
        clients: Mutex::new(BTreeMap::new()),
        snapshot: None,
        vars: Arc::new(Mutex::new(initial_vars)),
        stop: Arc::new((Mutex::new(false), Condvar::new())),
    };

    let mut result_pairs: Vec<(&str, Json)> = vec![
        ("id", Json::from(tid)),
        ("set", Json::from(set)),
        ("area", Json::from(area)),
        ("mode", Json::from(mode)),
        ("startup_s", Json::from(round_n(eng.startup_s, 2))),
    ];

    let inner: Result<(), (&str, String)> = (|| {
        let mut probe = Mcp::connect(&ctx.url, "eval-probe", true, Some("all"))
            .map_err(|e| ("error", e))?;
        let have = probe.tools().map_err(|e| ("error", e))?;
        probe.close();

        if let Some(needs) = task.get("needs").and_then(Json::as_array) {
            let missing: Vec<&str> = needs
                .iter()
                .filter_map(Json::as_str)
                .filter(|n| !have.iter().any(|h| h == n))
                .collect();
            if !missing.is_empty() {
                return Err((
                    "skipped",
                    format!(
                        "needs tools this engine doesn't have: {}",
                        missing.join(", ")
                    ),
                ));
            }
        }
        let bad_patterns: Vec<&str> = allowed
            .iter()
            .map(String::as_str)
            .filter(|p| !have.iter().any(|h| fnmatch_case(h, p)))
            .collect();
        if !bad_patterns.is_empty() {
            return Err((
                "error",
                format!(
                    "the task's tools name nothing this engine has: {}",
                    bad_patterns.join(", ")
                ),
            ));
        }

        if let Some(setup_steps) = task.get("setup").and_then(Json::as_array) {
            let mut vars = ctx.vars_snapshot();
            run_steps(&ctx, setup_steps, "setup", false, "setup", &mut vars, &repo_root)
                .map_err(|e| ("error", e))?;
            *ctx.vars.lock().unwrap_or_else(|e| e.into_inner()) = vars;
        }
        let needs_snapshot = task
            .get("verify")
            .and_then(Json::as_array)
            .is_some_and(|vs| vs.iter().any(|v| v.get("world_diff").is_some()));
        if needs_snapshot {
            ctx.snapshot =
                Some(world_snapshot(&ctx, "snapshot", "setup").map_err(|e| ("error", e))?);
        }

        let actor_specs: Vec<Json> = task
            .get("actors")
            .and_then(Json::as_array)
            .map(<[Json]>::to_vec)
            .unwrap_or_default();
        type ActorOutcome = (String, usize, Option<String>);
        let actor_results: Arc<Mutex<Vec<ActorOutcome>>> =
            Arc::new(Mutex::new(Vec::new()));
        let t_solution = Instant::now();
        let mut solution_error: Option<String> = None;

        std::thread::scope(|scope| {
            let handles: Vec<_> = actor_specs
                .iter()
                .map(|spec| {
                    let ctx_ref = &ctx;
                    let root_ref = &repo_root;
                    let spec_clone = spec.clone();
                    let results_ref = Arc::clone(&actor_results);
                    scope.spawn(move || {
                        let name = spec_clone
                            .get("name")
                            .and_then(Json::as_str)
                            .unwrap_or("actor")
                            .to_owned();
                        let watch = spec_clone.get("watch").cloned().unwrap_or(Json::Null);
                        let do_steps = spec_clone
                            .get("do")
                            .and_then(Json::as_array)
                            .map(<[Json]>::to_vec)
                            .unwrap_or_default();
                        let every_s = spec_clone
                            .get("every_s")
                            .and_then(Json::as_f64)
                            .unwrap_or(0.5);
                        let once = spec_clone
                            .get("once")
                            .and_then(Json::as_bool)
                            .unwrap_or(true);
                        let mut fired = 0usize;
                        let mut err_msg: Option<String> = None;
                        while !ctx_ref.is_stopped() {
                            let step_res: Result<bool, String> = (|| {
                                let vars = ctx_ref.vars_snapshot();
                                let watch_now = with_vars(&watch, &vars)?;
                                let call_name = watch
                                    .get("call")
                                    .and_then(Json::as_str)
                                    .unwrap_or("");
                                let args = step_args(&watch, &vars, root_ref)?;
                                let (err, ans) = ctx_ref.call_as(
                                    &name,
                                    "actor_poll",
                                    false,
                                    call_name,
                                    args,
                                )?;
                                let target = if !err {
                                    if let Some(sel) = watch_now.get("select") {
                                        select_value(&ans, sel)?
                                    } else {
                                        Some(ans)
                                    }
                                } else {
                                    None
                                };
                                if let Some(t) = target {
                                    if check_all(watch_now.get("expect"), &t)?.is_empty() {
                                        let mut local = vars;
                                        local.insert("match".to_owned(), t);
                                        run_steps(
                                            ctx_ref,
                                            &do_steps,
                                            "actor",
                                            false,
                                            &name,
                                            &mut local,
                                            root_ref,
                                        )?;
                                        return Ok(true);
                                    }
                                }
                                Ok(false)
                            })();
                            match step_res {
                                Ok(true) => {
                                    fired += 1;
                                    if once {
                                        break;
                                    }
                                }
                                Ok(false) => {}
                                Err(e) => {
                                    err_msg = Some(
                                        to_ascii(&scrub(&e)).chars().take(500).collect(),
                                    );
                                    break;
                                }
                            }
                            if ctx_ref.wait_stop(Duration::from_secs_f64(every_s.max(0.01))) {
                                break;
                            }
                        }
                        results_ref
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .push((name, fired, err_msg));
                    })
                })
                .collect();

            if let Some(sol_steps) = task.get(mode).and_then(Json::as_array) {
                let mut vars = ctx.vars_snapshot();
                if let Err(e) =
                    run_steps(&ctx, sol_steps, "solution", true, "solver", &mut vars, &repo_root)
                {
                    solution_error = Some(to_ascii(&scrub(&e)).chars().take(800).collect());
                }
            }
            ctx.signal_stop();
            for h in handles {
                let _ = h.join();
            }
        });

        result_pairs.push((
            "solution_wall_s",
            Json::from(round_n(t_solution.elapsed().as_secs_f64(), 2)),
        ));
        let ar = actor_results.lock().unwrap_or_else(|e| e.into_inner());
        let actors_json: Vec<Json> = ar
            .iter()
            .map(|(n, f, e)| {
                let mut ps = vec![("name", Json::from(n.as_str())), ("fired", Json::from(*f))];
                if let Some(msg) = e {
                    ps.push(("error", Json::from(msg.as_str())));
                }
                Json::obj(ps)
            })
            .collect();
        result_pairs.push(("actors", Json::Arr(actors_json)));
        if !actor_specs.is_empty() {
            result_pairs.push(("actor_polls", Json::from(transcript.polls())));
        }

        let verifiers = run_verify(&ctx, task, &repo_root);
        let passed = verifiers
            .iter()
            .filter(|v| v.get("passed").and_then(Json::as_bool) == Some(true))
            .count();
        let total = verifiers.len();
        let frac = if total > 0 {
            round_n(passed as f64 / total as f64, 3)
        } else {
            0.0
        };
        result_pairs.push(("verifiers", Json::Arr(verifiers)));
        result_pairs.push((
            "score",
            Json::obj([
                ("passed", Json::from(passed)),
                ("of", Json::from(total)),
                ("fraction", Json::from(frac)),
            ]),
        ));
        if let Some(se) = solution_error {
            result_pairs.push(("solution_error", Json::from(se)));
        }
        result_pairs.push((
            "status",
            Json::from(if passed == total { "passed" } else { "failed" }),
        ));

        let journal_text = match ctx.call_as(
            "verifier",
            "verify",
            false,
            "world_history",
            Json::obj([
                ("limit", Json::from(200)),
                ("response_format", Json::from("detailed")),
            ]),
        ) {
            Ok((_, j)) => scrub(&j.to_pretty()),
            Err(e) => scrub(&Json::obj([("error", Json::from(to_ascii(&scrub(&e))))]).to_string()),
        };
        let _ = std::fs::write(report_dir.join("journal.json"), journal_text);
        Ok(())
    })();

    ctx.signal_stop();
    ctx.close_all();
    let val_errors = eng.stop();
    transcript.write();

    if let Err((status, msg)) = inner {
        let scrubbed: String = to_ascii(&scrub(&msg)).chars().take(1200).collect();
        result_pairs.push(("status", Json::from(status)));
        let key = if status == "skipped" { "reason" } else { "error" };
        result_pairs.push((key, Json::from(scrubbed)));
    }

    result_pairs.push(("solution", transcript.stats(Some("solution"))));
    result_pairs.push(("wall_s", Json::from(round_n(started.elapsed().as_secs_f64(), 2))));
    result_pairs.push((
        "validation_errors",
        val_errors.map_or(Json::Null, Json::from),
    ));

    let cap_dir = run_dir.join("captures");
    if cap_dir.exists() {
        let mut caps = Vec::new();
        collect_pngs(&cap_dir, &mut caps);
        caps.sort();
        caps.truncate(16);
        if !caps.is_empty() {
            result_pairs.push((
                "captures",
                Json::Arr(caps.into_iter().map(|p| Json::from(path_to_slash(&p))).collect()),
            ));
        }
    }

    if is_repo_cwd {
        let _ = remove_tree(&files_root);
        let _ = remove_tree(&cargo_target);
    }

    Json::obj(result_pairs)
}

fn describe(r: &Json) -> String {
    let status = r.get("status").and_then(Json::as_str).unwrap_or("?");
    if status == "passed" || status == "failed" {
        let p = r
            .get("score")
            .and_then(|s| s.get("passed"))
            .and_then(Json::as_u64)
            .unwrap_or(0);
        let of = r
            .get("score")
            .and_then(|s| s.get("of"))
            .and_then(Json::as_u64)
            .unwrap_or(0);
        let sol = r.get("solution");
        let calls = sol.and_then(|s| s.get("calls")).and_then(Json::as_u64).unwrap_or(0);
        let bytes = sol
            .and_then(|s| s.get("resp_bytes"))
            .and_then(Json::as_u64)
            .unwrap_or(0);
        let wall = r.get("wall_s").and_then(Json::as_f64).unwrap_or(0.0);
        let bad: Vec<&str> = r
            .get("verifiers")
            .and_then(Json::as_array)
            .map(|vs| {
                vs.iter()
                    .filter(|v| v.get("passed").and_then(Json::as_bool) != Some(true))
                    .filter_map(|v| v.get("name").and_then(Json::as_str))
                    .collect()
            })
            .unwrap_or_default();
        let tail = if bad.is_empty() {
            String::new()
        } else {
            format!("; failed: {}", bad.join(", "))
        };
        format!(
            "{} {p}/{of} verifiers, {calls} calls, {bytes} bytes back, {wall} s{tail}",
            status.to_ascii_uppercase()
        )
    } else {
        let why = r
            .get("reason")
            .or_else(|| r.get("error"))
            .and_then(Json::as_str)
            .unwrap_or("");
        format!("{}: {why}", status.to_ascii_uppercase())
    }
}

fn summarise(results: &[Json], mode: &str, workers: usize, wall_s: f64) -> Json {
    let ran: Vec<&Json> = results
        .iter()
        .filter(|r| matches!(r.get("status").and_then(Json::as_str), Some("passed" | "failed")))
        .collect();
    let skipped: Vec<Json> = results
        .iter()
        .filter(|r| r.get("status").and_then(Json::as_str) == Some("skipped"))
        .map(|r| {
            Json::obj([
                ("id", r.get("id").cloned().unwrap_or(Json::from("?"))),
                ("reason", r.get("reason").cloned().unwrap_or(Json::Null)),
            ])
        })
        .collect();
    let errors: Vec<Json> = results
        .iter()
        .filter(|r| {
            !matches!(
                r.get("status").and_then(Json::as_str),
                Some("passed" | "failed" | "skipped")
            )
        })
        .map(|r| {
            Json::obj([
                ("id", r.get("id").cloned().unwrap_or(Json::from("?"))),
                ("error", r.get("error").cloned().unwrap_or(Json::Null)),
            ])
        })
        .collect();
    let as_expected = ran
        .iter()
        .filter(|r| {
            let st = r.get("status").and_then(Json::as_str);
            if mode == "broken" {
                st == Some("failed")
            } else {
                st == Some("passed")
            }
        })
        .count();
    let unexpected: Vec<Json> = ran
        .iter()
        .filter(|r| {
            let st = r.get("status").and_then(Json::as_str);
            if mode == "broken" {
                st == Some("passed")
            } else {
                st != Some("passed")
            }
        })
        .map(|r| r.get("id").cloned().unwrap_or(Json::from("?")))
        .collect();
    let sum_field = |field: &str| -> u64 {
        ran.iter()
            .filter_map(|r| r.get("solution").and_then(|s| s.get(field)).and_then(Json::as_u64))
            .sum()
    };
    Json::obj([
        ("mode", Json::from(mode)),
        ("tasks", Json::from(results.len())),
        ("ran", Json::from(ran.len())),
        ("as_expected", Json::from(as_expected)),
        ("unexpected", Json::Arr(unexpected)),
        ("skipped", Json::Arr(skipped)),
        ("errors", Json::Arr(errors)),
        ("calls", Json::from(sum_field("calls"))),
        ("resp_bytes", Json::from(sum_field("resp_bytes"))),
        ("tokens_est", Json::from(sum_field("tokens_est"))),
        ("workers", Json::from(workers)),
        ("wall_s", Json::from(round_n(wall_s, 2))),
    ])
}

/// Runs BOTH the `--check` task-file validation pass and the `--reference` live pass across
/// 3 parallel workers using ports `cx.port + 1 ..= cx.port + 3`.
pub fn evals_check(cx: &mut Cx) -> Result<String, String> {
    let tasks = load_tasks(SETS, None, &evals_dir())?;
    if tasks.len() < 20 {
        return Err(format!("expected at least 20 eval tasks, found {}", tasks.len()));
    }
    if !tasks
        .iter()
        .any(|(_, t)| t.get("set").and_then(Json::as_str) == Some("heldout"))
    {
        return Err("expected at least one heldout eval task".to_owned());
    }
    cx.say(format!("check: {} task files valid", tasks.len()));

    let out = cx.out.clone();
    let work = out.join("runs");
    let reports = out.join("report");
    std::fs::create_dir_all(&work).map_err(|e| format!("{}: {e}", work.display()))?;
    std::fs::create_dir_all(&reports).map_err(|e| format!("{}: {e}", reports.display()))?;

    let pool = [cx.port + 1, cx.port + 2, cx.port + 3];
    let started = Instant::now();
    let next_idx = Mutex::new(0usize);
    let results_map: Mutex<BTreeMap<usize, Json>> = Mutex::new(BTreeMap::new());
    let logs: Mutex<Vec<String>> = Mutex::new(Vec::new());

    std::thread::scope(|scope| {
        for (worker, &port) in pool.iter().enumerate() {
            let tasks_ref = &tasks;
            let work_ref = &work;
            let reports_ref = &reports;
            let idx_ref = &next_idx;
            let results_ref = &results_map;
            let logs_ref = &logs;
            scope.spawn(move || {
                let cache_dir = work_ref.join(format!("pipeline-cache-{worker}"));
                loop {
                    let i = {
                        let mut guard = idx_ref.lock().unwrap_or_else(|e| e.into_inner());
                        if *guard >= tasks_ref.len() {
                            break;
                        }
                        let cur = *guard;
                        *guard += 1;
                        cur
                    };
                    let (tid, task) = &tasks_ref[i];
                    let res = run_task(
                        task,
                        "reference",
                        port,
                        &work_ref.join(tid),
                        &cache_dir,
                        &reports_ref.join(tid),
                    );
                    let line = format!("  {tid} (worker {worker}, port {port}): {}", describe(&res));
                    logs_ref.lock().unwrap_or_else(|e| e.into_inner()).push(line);
                    results_ref
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .insert(i, res);
                }
            });
        }
    });

    for line in logs.into_inner().unwrap_or_default() {
        cx.say(line);
    }
    let ordered: Vec<Json> = results_map
        .into_inner()
        .unwrap_or_default()
        .into_values()
        .collect();
    let summary = summarise(&ordered, "reference", pool.len(), started.elapsed().as_secs_f64());
    let report = Json::obj([
        ("format", Json::from("specula-evals")),
        ("version", Json::from(EVAL_FORMAT)),
        ("summary", summary.clone()),
        ("results", Json::Arr(ordered)),
    ]);
    let report_path = out.join("report.json");
    let _ = std::fs::write(&report_path, scrub(&report.to_pretty()));

    let as_expected = summary.get("as_expected").and_then(Json::as_u64).unwrap_or(0);
    let ran = summary.get("ran").and_then(Json::as_u64).unwrap_or(0);
    let skipped = summary
        .get("skipped")
        .and_then(Json::as_array)
        .map_or(0, |a| a.len());
    let errors: Vec<Json> = summary
        .get("errors")
        .and_then(Json::as_array)
        .map(<[Json]>::to_vec)
        .unwrap_or_default();
    let unexpected: Vec<Json> = summary
        .get("unexpected")
        .and_then(Json::as_array)
        .map(<[Json]>::to_vec)
        .unwrap_or_default();
    let calls = summary.get("calls").and_then(Json::as_u64).unwrap_or(0);

    let line = format!(
        "{}/{} task files valid; {as_expected}/{ran} as expected (reference); skipped {skipped}, errors {}; {calls} calls; report {}",
        tasks.len(),
        tasks.len(),
        errors.len(),
        report_path.display()
    );
    if unexpected.is_empty() && errors.is_empty() {
        Ok(line)
    } else {
        let mut details = Vec::new();
        for u in &unexpected {
            details.push(format!("failed: {}", u.as_str().unwrap_or("?")));
        }
        for e in &errors {
            let id = e.get("id").and_then(Json::as_str).unwrap_or("?");
            let msg = e.get("error").and_then(Json::as_str).unwrap_or("?");
            details.push(format!("error {id}: {}", to_ascii(msg).chars().take(300).collect::<String>()));
        }
        Err(format!("{line}; {}", details.join(" | ")))
    }
}

// --------------------------------------------------------------------------------------------
// Agent mode logging MCP proxy (loopback HTTP/1.1, pure Rust std)

fn done_tool_json() -> Json {
    Json::obj([
        ("name", Json::from("eval_done")),
        (
            "description",
            Json::from("Call this once when you have finished the task (or given up). summary: one or two sentences on what you did. The run is then verified by the engine."),
        ),
        (
            "inputSchema",
            Json::obj([
                ("type", Json::from("object")),
                (
                    "properties",
                    Json::obj([(
                        "summary",
                        Json::obj([
                            ("type", Json::from("string")),
                            ("description", Json::from("What you did, up to 1000 characters")),
                        ]),
                    )]),
                ),
                ("required", Json::Arr(Vec::new())),
            ]),
        ),
    ])
}

#[allow(dead_code)]
struct ProxyState {
    upstream: String,
    allowed: Vec<String>,
    transcript: Transcript,
    max_calls: usize,
    calls: Mutex<usize>,
    names: Mutex<BTreeMap<String, String>>,
    summary: Mutex<Option<String>>,
    done: AtomicBool,
}

#[allow(dead_code)]
struct Proxy {
    addr: SocketAddr,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    state: Arc<ProxyState>,
}

fn read_http_request(stream: &mut TcpStream) -> Option<(String, BTreeMap<String, String>, Vec<u8>)> {
    let mut buf = Vec::with_capacity(4096);
    let mut chunk = [0u8; 4096];
    let head_end = loop {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos;
        }
        if buf.len() > 1024 * 1024 {
            return None;
        }
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).into_owned();
    let mut lines = head.split("\r\n");
    let request_line = lines.next()?.to_owned();
    let method = request_line.split_whitespace().next()?.to_owned();
    let mut headers = BTreeMap::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_owned());
        }
    }
    let content_len: usize = headers
        .get("content-length")
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let mut body = buf[head_end + 4..].to_vec();
    while body.len() < content_len {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..n]);
    }
    body.truncate(content_len);
    Some((method, headers, body))
}

fn write_http_reply(
    stream: &mut TcpStream,
    code: u16,
    body: &[u8],
    extra_headers: &[(String, String)],
) {
    let reason = match code {
        200 => "OK",
        400 => "Bad Request",
        405 => "Method Not Allowed",
        _ => "Error",
    };
    let mut head = format!("HTTP/1.1 {code} {reason}\r\n");
    for (k, v) in extra_headers {
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    head.push_str(&format!(
        "Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    ));
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

fn forward_delete(url: &str, session: Option<&str>) -> (u16, Vec<u8>, Vec<(String, String)>) {
    let Ok((port, path)) = parse_url(url) else {
        return (502, b"{}".to_vec(), Vec::new());
    };
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let Ok(mut stream) = TcpStream::connect(addr) else {
        return (502, b"{}".to_vec(), Vec::new());
    };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(30)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));
    let mut req = format!("DELETE {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n");
    if let Some(sid) = session {
        req.push_str(&format!("Mcp-Session-Id: {sid}\r\n"));
    }
    req.push_str("\r\n");
    if stream.write_all(req.as_bytes()).is_err() {
        return (502, b"{}".to_vec(), Vec::new());
    }
    let mut resp = Vec::new();
    let _ = stream.read_to_end(&mut resp);
    if let Some(pos) = resp.windows(4).position(|w| w == b"\r\n\r\n") {
        let head = String::from_utf8_lossy(&resp[..pos]);
        let status = head
            .lines()
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|s| s.parse().ok())
            .unwrap_or(200);
        let mut hdrs = Vec::new();
        for line in head.lines().skip(1) {
            if let Some((k, v)) = line.split_once(':') {
                if k.trim().eq_ignore_ascii_case("mcp-session-id") {
                    hdrs.push(("Mcp-Session-Id".to_owned(), v.trim().to_owned()));
                }
            }
        }
        (status, resp[pos + 4..].to_vec(), hdrs)
    } else {
        (502, b"{}".to_vec(), Vec::new())
    }
}

fn forward_post(
    upstream: &str,
    body: &str,
    session: Option<&str>,
) -> (u16, Vec<u8>, Vec<(String, String)>) {
    // JSON answers only: never ask upstream for event streams.
    match raw_post(upstream, body, session, "application/json") {
        Ok(reply) => {
            let sse = reply
                .content_type
                .as_deref()
                .is_some_and(|ct| ct.starts_with("text/event-stream"));
            let mut hdrs = Vec::new();
            if let Some(sid) = reply.session {
                hdrs.push(("Mcp-Session-Id".to_owned(), sid));
            }
            let out = if sse {
                match reply_of(&reply.body) {
                    Ok(Some(msg)) => msg.to_string().into_bytes(),
                    _ => Vec::new(),
                }
            } else {
                reply.body.into_bytes()
            };
            (reply.status, out, hdrs)
        }
        Err(e) => (
            502,
            Json::obj([("error", Json::from(e))]).to_string().into_bytes(),
            Vec::new(),
        ),
    }
}

fn handle_proxy_conn(mut stream: TcpStream, state: Arc<ProxyState>) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(30)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));
    let Some((method, headers, raw_body)) = read_http_request(&mut stream) else {
        return;
    };
    let sid_opt = headers.get("mcp-session-id").map(String::as_str);
    match method.as_str() {
        "GET" => write_http_reply(&mut stream, 405, b"", &[]),
        "DELETE" => {
            let (code, body, hdrs) = forward_delete(&state.upstream, sid_opt);
            write_http_reply(&mut stream, code, &body, &hdrs);
        }
        "POST" => {
            let (msg_opt, bad_opt) = screen(&raw_body);
            let sid = sid_opt.unwrap_or("-");
            let mut agent = state
                .names
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(sid)
                .cloned()
                .unwrap_or_else(|| sid.chars().take(8).collect());
            if let Some(bad) = bad_opt {
                state.transcript.add(
                    &agent,
                    "solution",
                    "(refused request)",
                    &Json::obj([("bytes", Json::from(raw_body.len()))]),
                    raw_body.len(),
                    0,
                    0.0,
                    Some("bad_request"),
                    &bad,
                );
                let out = Json::obj([
                    ("jsonrpc", Json::from("2.0")),
                    ("id", Json::Null),
                    ("error", bad),
                ])
                .to_string();
                write_http_reply(&mut stream, 400, out.as_bytes(), &[]);
                return;
            }
            let msg = msg_opt.expect("checked");
            // Forward the checked re-serialized message, never the raw bytes.
            let body_str = msg.to_string();
            let req_id = msg.get("id").cloned().unwrap_or(Json::Null);
            let rpc_method = msg.get("method").and_then(Json::as_str).unwrap_or("");
            if rpc_method == "tools/call" {
                let params = msg.get("params").unwrap_or(&Json::Null);
                let tool = params.get("name").and_then(Json::as_str).unwrap_or("");
                let args = params
                    .get("arguments")
                    .filter(|a| a.as_object().is_some())
                    .cloned()
                    .unwrap_or_else(|| Json::Obj(Vec::new()));
                if tool == "eval_done" {
                    let sum = args
                        .get("summary")
                        .and_then(Json::as_str)
                        .unwrap_or("")
                        .chars()
                        .take(1000)
                        .collect::<String>();
                    *state.summary.lock().unwrap_or_else(|e| e.into_inner()) = Some(sum);
                    state.transcript.add(
                        &agent,
                        "solution",
                        tool,
                        &args,
                        body_str.len(),
                        0,
                        0.0,
                        None,
                        &Json::Null,
                    );
                    state.done.store(true, Ordering::Release);
                    let out = Json::obj([
                        ("jsonrpc", Json::from("2.0")),
                        ("id", req_id),
                        (
                            "result",
                            Json::obj([(
                                "content",
                                Json::arr([Json::obj([
                                    ("type", Json::from("text")),
                                    (
                                        "text",
                                        Json::from(
                                            Json::obj([
                                                ("done", Json::from(true)),
                                                (
                                                    "message",
                                                    Json::from("Thanks: the engine verifies your work now."),
                                                ),
                                            ])
                                            .to_string(),
                                        ),
                                    ),
                                ])]),
                            )]),
                        ),
                    ])
                    .to_string();
                    write_http_reply(&mut stream, 200, out.as_bytes(), &[]);
                    return;
                }
                let over = {
                    let mut calls = state.calls.lock().unwrap_or_else(|e| e.into_inner());
                    *calls += 1;
                    *calls > state.max_calls
                };
                if over {
                    let ans = Json::obj([
                        ("error", Json::from("call_limit")),
                        (
                            "message",
                            Json::from(format!(
                                "this task allows {} tool calls; call eval_done",
                                state.max_calls
                            )),
                        ),
                    ]);
                    state.transcript.add(
                        &agent,
                        "solution",
                        tool,
                        &args,
                        body_str.len(),
                        0,
                        0.0,
                        Some("call_limit"),
                        &ans,
                    );
                    let out = Json::obj([
                        ("jsonrpc", Json::from("2.0")),
                        ("id", req_id),
                        (
                            "result",
                            Json::obj([
                                ("isError", Json::from(true)),
                                (
                                    "content",
                                    Json::arr([Json::obj([
                                        ("type", Json::from("text")),
                                        ("text", Json::from(ans.to_string())),
                                    ])]),
                                ),
                            ]),
                        ),
                    ])
                    .to_string();
                    write_http_reply(&mut stream, 200, out.as_bytes(), &[]);
                    return;
                }
                if let Some(ans) = refusal(Some(tool), Some(&args), &state.allowed) {
                    let code = ans.get("error").and_then(Json::as_str).unwrap_or("error");
                    state.transcript.add(
                        &agent,
                        "solution",
                        tool,
                        &args,
                        body_str.len(),
                        0,
                        0.0,
                        Some(code),
                        &ans,
                    );
                    let out = Json::obj([
                        ("jsonrpc", Json::from("2.0")),
                        ("id", req_id),
                        (
                            "result",
                            Json::obj([
                                ("isError", Json::from(true)),
                                (
                                    "content",
                                    Json::arr([Json::obj([
                                        ("type", Json::from("text")),
                                        ("text", Json::from(ans.to_string())),
                                    ])]),
                                ),
                            ]),
                        ),
                    ])
                    .to_string();
                    write_http_reply(&mut stream, 200, out.as_bytes(), &[]);
                    return;
                }
                let t0 = Instant::now();
                let (code, rbody, hdrs) = forward_post(&state.upstream, &body_str, sid_opt);
                let ms = t0.elapsed().as_secs_f64() * 1000.0;
                let rtext = String::from_utf8_lossy(&rbody);
                let reply = reply_of(&rtext).ok().flatten();
                let res = reply
                    .as_ref()
                    .and_then(|r| r.get("result"))
                    .filter(|r| r.as_object().is_some());
                let (err, ans) = match res {
                    Some(r)
                        if code == 200
                            && !reply.as_ref().is_some_and(|rp| rp.get("error").is_some()) =>
                    {
                        (
                            r.get("isError").and_then(Json::as_bool) == Some(true),
                            answer_of(r),
                        )
                    }
                    _ => {
                        let mut ps = vec![
                            ("error", Json::from("not_run")),
                            ("status", Json::from(u32::from(code))),
                        ];
                        if let Some(rpc) = reply.as_ref().and_then(|r| r.get("error")) {
                            ps.push(("rpc_error", rpc.clone()));
                        }
                        (true, Json::obj(ps))
                    }
                };
                if tool == "agent_hello" && !err {
                    if let Some(name) = args.get("name").and_then(Json::as_str) {
                        state
                            .names
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .insert(sid.to_owned(), name.to_owned());
                        agent = name.to_owned();
                    }
                }
                let err_code = err.then(|| error_code(&ans));
                state.transcript.add(
                    &agent,
                    "solution",
                    tool,
                    &args,
                    body_str.len(),
                    rbody.len(),
                    ms,
                    err_code.as_deref(),
                    &ans,
                );
                write_http_reply(&mut stream, code, &rbody, &hdrs);
                return;
            }
            let (code, mut rbody, hdrs) = forward_post(&state.upstream, &body_str, sid_opt);
            if rpc_method == "tools/list" && code == 200 {
                if let Ok(mut parsed) = Json::parse(&String::from_utf8_lossy(&rbody)) {
                    if let Some(tools) = parsed
                        .get("result")
                        .and_then(|r| r.get("tools"))
                        .and_then(Json::as_array)
                    {
                        let mut kept: Vec<Json> = tools
                            .iter()
                            .filter(|t| tool_allowed(t.get("name").and_then(Json::as_str), &state.allowed))
                            .cloned()
                            .collect();
                        kept.push(done_tool_json());
                        if let Json::Obj(ref mut root_pairs) = parsed {
                            if let Some((_, Json::Obj(ref mut res_pairs))) =
                                root_pairs.iter_mut().find(|(k, _)| k == "result")
                            {
                                if let Some((_, slot)) =
                                    res_pairs.iter_mut().find(|(k, _)| k == "tools")
                                {
                                    *slot = Json::Arr(kept);
                                }
                            }
                        }
                        rbody = parsed.to_string().into_bytes();
                    }
                }
            }
            write_http_reply(&mut stream, code, &rbody, &hdrs);
        }
        _ => write_http_reply(&mut stream, 405, b"", &[]),
    }
}

#[allow(dead_code)]
impl Proxy {
    fn start(
        port: u16,
        upstream: &str,
        allowed: Vec<String>,
        transcript: Transcript,
        max_calls: usize,
    ) -> Result<Proxy, String> {
        let full_upstream = if upstream.contains('?') {
            upstream.to_owned()
        } else {
            format!("{upstream}?tools=all")
        };
        let listener = TcpListener::bind(("127.0.0.1", port))
            .map_err(|e| format!("proxy bind 127.0.0.1:{port}: {e}"))?;
        let addr = listener.local_addr().map_err(|e| e.to_string())?;
        let stop = Arc::new(AtomicBool::new(false));
        let state = Arc::new(ProxyState {
            upstream: full_upstream,
            allowed,
            transcript,
            max_calls,
            calls: Mutex::new(0),
            names: Mutex::new(BTreeMap::new()),
            summary: Mutex::new(None),
            done: AtomicBool::new(false),
        });
        let stop_bg = Arc::clone(&stop);
        let state_bg = Arc::clone(&state);
        let thread = std::thread::spawn(move || {
            for incoming in listener.incoming() {
                if stop_bg.load(Ordering::Acquire) {
                    break;
                }
                if let Ok(stream) = incoming {
                    let st = Arc::clone(&state_bg);
                    std::thread::spawn(move || handle_proxy_conn(stream, st));
                }
            }
        });
        Ok(Proxy {
            addr,
            stop,
            thread: Some(thread),
            state,
        })
    }

    fn stop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Ok(s) = TcpStream::connect(self.addr) {
            let _ = s.shutdown(Shutdown::Both);
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for Proxy {
    fn drop(&mut self) {
        self.stop();
    }
}

// --------------------------------------------------------------------------------------------
// Unit tests (complete port of `scripts/evals_test.py`; no `std::thread::sleep`)

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matcher_shared_cases() {
        let text = std::fs::read_to_string(evals_dir().join("matcher_cases.json")).unwrap();
        let doc = parse_json_no_dups(&text).unwrap();
        let answer = doc.get("answer").unwrap();
        let cases = doc.get("cases").and_then(Json::as_array).unwrap();
        for (i, c) in cases.iter().enumerate() {
            let path = c.get("path").and_then(Json::as_str).unwrap();
            let matcher = c.get("matcher").unwrap();
            let want = c.get("want").unwrap();
            let got = match check_expect(path, matcher, answer) {
                Ok((ok, _)) => Json::Bool(ok),
                Err(_) => Json::from("error"),
            };
            assert_eq!(&got, want, "case {i}: {c}");
        }
    }

    #[test]
    fn matcher_bools_are_not_numbers() {
        assert!(!same(&Json::Bool(true), &Json::Num(1.0)));
        assert!(!same(&Json::Num(0.0), &Json::Bool(false)));
        assert!(same(
            &Json::arr([Json::Num(1.0), Json::obj([("a", Json::Num(2.0))])]),
            &Json::arr([Json::Num(1.0), Json::obj([("a", Json::from(2))])])
        ));
    }

    #[test]
    fn matcher_check_all_reports_paths() {
        let expect = Json::obj([
            ("a", Json::from(1)),
            ("b.0", Json::obj([("gt", Json::from(5))])),
        ]);
        let ans = Json::obj([
            ("a", Json::from(1)),
            ("b", Json::arr([Json::from(3)])),
        ]);
        let fails = check_all(Some(&expect), &ans).unwrap();
        assert_eq!(fails.len(), 1);
        assert_eq!(fails[0].path, "b.0");
        assert_eq!(fails[0].got, Json::from(3));
    }

    fn sample_vars() -> BTreeMap<String, Json> {
        let mut m = BTreeMap::new();
        m.insert(
            "h".to_owned(),
            Json::obj([
                ("state_hash", Json::from("ab12")),
                (
                    "entries",
                    Json::arr([
                        Json::obj([("id", Json::from(7))]),
                        Json::obj([("id", Json::from(9))]),
                    ]),
                ),
            ]),
        );
        m.insert("work".to_owned(), Json::from("target/x"));
        m
    }

    #[test]
    fn variables_whole_string_keeps_type() {
        let vars = sample_vars();
        assert_eq!(resolve(&Json::from("${h.entries.1.id}"), &vars).unwrap(), Json::from(9));
        assert_eq!(
            resolve(
                &Json::arr([Json::from("${h.entries.0.id}"), Json::from("${work}/saltus")]),
                &vars
            )
            .unwrap(),
            Json::arr([Json::from(7), Json::from("target/x/saltus")])
        );
    }

    #[test]
    fn variables_embedded() {
        let vars = sample_vars();
        assert_eq!(
            resolve(&Json::obj([("text", Json::from("hash ${h.state_hash} ok"))]), &vars).unwrap(),
            Json::obj([("text", Json::from("hash ab12 ok"))])
        );
    }

    #[test]
    fn variables_unknown_and_missing() {
        let vars = sample_vars();
        assert!(resolve(&Json::from("${nope}"), &vars).is_err());
        assert!(resolve(&Json::from("${h.entries.5.id}"), &vars).is_err());
    }

    #[test]
    fn select_first_match_and_count() {
        let ans = Json::obj([(
            "items",
            Json::arr([
                Json::obj([("p", Json::from("/a")), ("n", Json::from(1))]),
                Json::obj([("p", Json::from("/b")), ("n", Json::from(5))]),
                Json::obj([("p", Json::from("/c")), ("n", Json::from(6))]),
            ]),
        )]);
        assert_eq!(
            select_value(
                &ans,
                &Json::obj([
                    ("from", Json::from("items")),
                    ("where", Json::obj([("n", Json::obj([("gt", Json::from(4))]))])),
                ])
            )
            .unwrap(),
            Some(Json::obj([("p", Json::from("/b")), ("n", Json::from(5))]))
        );
        let counted = select_value(
            &ans,
            &Json::obj([
                ("from", Json::from("items")),
                ("where", Json::obj([("n", Json::obj([("gt", Json::from(4))]))])),
                ("count", Json::from(true)),
            ]),
        )
        .unwrap()
        .unwrap();
        assert_eq!(counted.get("count").and_then(Json::as_u64), Some(2));
        assert_eq!(
            select_value(
                &ans,
                &Json::obj([
                    ("from", Json::from("items")),
                    ("where", Json::obj([("n", Json::from(99))])),
                ])
            )
            .unwrap(),
            None
        );
        assert_eq!(
            select_value(&ans, &Json::obj([("from", Json::from("missing"))])).unwrap(),
            None
        );
    }

    #[test]
    fn judge_uses_select_and_expect_error() {
        let r = root();
        let ans = Json::obj([(
            "items",
            Json::arr([
                Json::obj([("p", Json::from("/a")), ("n", Json::from(1))]),
                Json::obj([("p", Json::from("/b")), ("n", Json::from(5))]),
                Json::obj([("p", Json::from("/c")), ("n", Json::from(6))]),
            ]),
        )]);
        let step = Json::obj([
            ("call", Json::from("x")),
            (
                "select",
                Json::obj([
                    ("from", Json::from("items")),
                    ("where", Json::obj([("p", Json::from("/c"))])),
                ]),
            ),
            ("expect", Json::obj([("n", Json::from(6))])),
        ]);
        assert!(judge(&step, false, &ans, &r).unwrap().is_none());
        let mut step_bad = step;
        step_bad.set("expect", Json::obj([("n", Json::from(7))]));
        assert!(judge(&step_bad, false, &ans, &r)
            .unwrap()
            .is_some_and(|s| s.contains("n:")));
        assert!(judge(
            &Json::obj([("call", Json::from("x")), ("expect_error", Json::from("claimed"))]),
            true,
            &Json::obj([("error", Json::from("claimed"))]),
            &r
        )
        .unwrap()
        .is_none());
        assert!(judge(
            &Json::obj([("call", Json::from("x")), ("expect_error", Json::from("claimed"))]),
            true,
            &Json::obj([("error", Json::from("stale_version"))]),
            &r
        )
        .unwrap()
        .is_some());
    }

    #[test]
    fn tasks_every_task_validates() {
        let tasks = load_tasks(SETS, None, &evals_dir()).unwrap();
        assert!(tasks.len() >= 20);
        assert!(tasks
            .iter()
            .any(|(_, t)| t.get("set").and_then(Json::as_str) == Some("heldout")));
    }

    #[test]
    fn tasks_validation_catches_mistakes() {
        let r = root();
        let text = std::fs::read_to_string(evals_dir().join("public").join("room_build.json")).unwrap();
        let good = Json::parse(&text).unwrap();
        assert!(validate_task(&good, Some("room_build"), &r).is_empty());

        let mut bad = good.clone();
        bad.set("tools", Json::arr([Json::from("sight_frame")]));
        assert!(validate_task(&bad, Some("room_build"), &r)
            .iter()
            .any(|e| e.contains("don't allow")));

        let mut bad2 = good.clone();
        bad2.set(
            "verify",
            Json::arr([Json::obj([
                ("call", Json::from("world_query")),
                ("expect", Json::obj([("total", Json::obj([("bogus", Json::from(1))]))])),
            ])]),
        );
        let errs = validate_task(&bad2, Some("room_build"), &r);
        assert!(errs.iter().any(|e| e.contains("name")));
        assert!(errs.iter().any(|e| e.contains("bogus")));

        let mut bad3 = good.clone();
        bad3.set("id", Json::from("Room"));
        assert!(!validate_task(&bad3, Some("Room"), &r).is_empty());

        let mut bad4 = good;
        bad4.set("broken", Json::Arr(Vec::new()));
        assert!(!validate_task(&bad4, Some("room_build"), &r).is_empty());
    }

    #[test]
    fn tasks_tool_patterns() {
        assert!(tool_allowed(Some("world_set"), &["world_*".to_owned()]));
        assert!(tool_allowed(Some("agent_hello"), &["lex_*".to_owned()]));
        assert!(!tool_allowed(Some("world_set"), &["lex_*".to_owned()]));
    }

    #[test]
    fn transcripts_stats() {
        let t = Transcript::new(None);
        let empty = Json::Obj(Vec::new());
        t.add("a", "solution", "world_set", &empty, 10, 30, 1.0, None, &empty);
        t.add(
            "a",
            "solution",
            "world_set",
            &empty,
            10,
            30,
            1.0,
            Some("claimed"),
            &Json::obj([("error", Json::from("claimed"))]),
        );
        t.add("v", "verify", "world_query", &empty, 5, 5, 1.0, None, &empty);
        let s = t.stats(Some("solution"));
        assert_eq!(s.get("calls").and_then(Json::as_u64), Some(2));
        assert_eq!(s.get("req_bytes").and_then(Json::as_u64), Some(20));
        assert_eq!(s.get("resp_bytes").and_then(Json::as_u64), Some(60));
        assert_eq!(s.get("errors").and_then(Json::as_u64), Some(1));
        assert_eq!(
            s.get("error_codes")
                .and_then(|e| e.get("claimed"))
                .and_then(Json::as_u64),
            Some(1)
        );
        assert_eq!(s.get("tokens_est").and_then(Json::as_u64), Some(20));
    }

    #[test]
    fn transcripts_scrub_and_linear_on_backslash_runs() {
        let home = home_dir().unwrap_or_else(|| PathBuf::from("/").join("home").join("user"));
        let sample = Json::obj([
            ("a", Json::from(root().join("x").join("y.json").to_string_lossy().as_ref())),
            ("b", Json::from(home.join("q").to_string_lossy().as_ref())),
        ])
        .to_string();
        let out = scrub(&sample);
        assert!(out.contains("<repo>"));
        let home_esc = home.to_string_lossy().replace('\\', "\\\\");
        assert!(!out.contains(&home_esc));

        let home_str = std::fs::canonicalize(&home)
            .unwrap_or(home)
            .to_string_lossy()
            .into_owned();
        let sep = "\\".repeat(24);
        let parts: Vec<&str> = home_str.split(['/', '\\']).collect();
        let mut near_miss = parts.join(&sep);
        if let Some(pos) = near_miss.rfind('\\') {
            near_miss.truncate(pos + 1);
            near_miss.push_str("#nope");
        }
        let repeated = format!("{near_miss} ").repeat(50);
        let t0 = Instant::now();
        let _ = scrub(&repeated);
        assert!(t0.elapsed() < specula_core::speed_budget(Duration::from_secs(2)));
    }

    #[test]
    fn privacy_fallbacks_mask_cut_and_foreign_paths() {
        let app_data = format!("{}{}", "App", "Data");
        let cut_path = Json::obj([(
            "p",
            Json::from(format!(
                "{}\\{}\\someone\\{app_data}\\Local\\Te",
                "C:", "Users"
            )),
        )])
        .to_string();
        let out = scrub(&cut_path);
        assert!(!out.contains("someone"));
        assert!(!out.contains(&app_data));
        let leaks = [
            format!("/{}someone/x", "home/"),
            format!("12345678-90ab-cdef-1234-{}", "567890abcdef"),
            format!("ses{}", "sion_0123456789ABCDEFabcd"),
            format!("Temp\\{}X--Some-Folder", "claude\\"),
            format!("12345678-90ab-cd{}", "... (40 bytes)"),
            format!("X--Some-Folder\\\\b10{}", "... (300 bytes)"),
        ];
        for leak in &leaks {
            let res = scrub(&format!("x {leak} y"));
            assert!(!res.contains(leak), "leak survived: {leak} -> {res}");
        }
        assert_eq!(
            scrub("http://127.0.0.1:7493/mcp wave-3"),
            "http://127.0.0.1:7493/mcp wave-3"
        );
    }

    #[test]
    fn privacy_scrubbed_before_cut() {
        let home = home_dir().unwrap_or_else(|| PathBuf::from("/").join("home").join("user"));
        let t = Transcript::new(None);
        let long_path = home
            .join("x".repeat(700))
            .join("y.png")
            .to_string_lossy()
            .into_owned();
        t.add(
            "a",
            "solution",
            "sight_frame",
            &Json::Obj(Vec::new()),
            1,
            1,
            1.0,
            None,
            &Json::obj([("image", Json::obj([("path", Json::from(long_path))]))]),
        );
        let guard = t.inner.lock().unwrap();
        let ans_s = guard.lines[0].json.get("answer").unwrap().to_string();
        if let Some(name) = home.file_name().and_then(|n| n.to_str()) {
            if name.len() >= 3 {
                assert!(!ans_s.contains(name));
            }
        }
    }

    fn find_leak(text: &str) -> Option<String> {
        let b = text.as_bytes();
        let ad = format!("{}{}", "app", "data");
        let ad_b = ad.as_bytes();
        for i in 0..b.len() {
            let ok_before = i == 0 || !is_word(b[i - 1]);
            if ok_before && i + 3 <= b.len() && b[i].is_ascii_alphabetic() && b[i + 1] == b':' && is_sep(b[i + 2]) {
                return Some(text[i..i + 3].to_owned());
            }
            if i + ad_b.len() <= b.len()
                && b[i..i + ad_b.len()]
                    .iter()
                    .zip(ad_b)
                    .all(|(x, y)| x.to_ascii_lowercase() == *y)
            {
                return Some(String::from_utf8_lossy(&b[i..i + ad_b.len()]).into_owned());
            }
            if i + 4 <= b.len() && b[i..i + 4].eq_ignore_ascii_case(b"temp") {
                let mut j = i + 4;
                while j < b.len() && is_sep(b[j]) {
                    j += 1;
                }
                if j > i + 4 && j + 6 <= b.len() && b[j..j + 6].eq_ignore_ascii_case(b"claude") {
                    return Some(String::from_utf8_lossy(&b[i..j + 6]).into_owned());
                }
            }
            if i + 7 <= b.len() && is_sep(b[i]) && b[i + 1..i + 6].eq_ignore_ascii_case(b"users") && is_sep(b[i + 6]) {
                return Some(String::from_utf8_lossy(&b[i..i + 7]).into_owned());
            }
            if i + 6 <= b.len() && b[i..i + 6].eq_ignore_ascii_case(b"/home/") {
                return Some(String::from_utf8_lossy(&b[i..i + 6]).into_owned());
            }
            if ok_before
                && i + 4 <= b.len()
                && b[i].is_ascii_alphabetic()
                && b[i + 1] == b'-'
                && b[i + 2] == b'-'
                && is_word(b[i + 3])
            {
                return Some(String::from_utf8_lossy(&b[i..i + 4]).into_owned());
            }
            if is_uuid_at(b, i) {
                return Some(String::from_utf8_lossy(&b[i..i + 36]).into_owned());
            }
            if ok_before
                && i + 9 <= b.len()
                && b[i..i + 8].iter().all(|&c| is_hex(c))
                && b[i + 8] == b'-'
            {
                let mut j = i + 9;
                while j < b.len() && (is_hex(b[j]) || b[j] == b'-') {
                    j += 1;
                }
                if b[j..].starts_with(b"...") {
                    return Some(String::from_utf8_lossy(&b[i..j + 3]).into_owned());
                }
            }
            if b[i..].starts_with(b"<folder>") {
                let mut j = i + 8;
                while j < b.len() && is_sep(b[j]) {
                    j += 1;
                }
                if j > i + 8 && j < b.len() && is_hex(b[j]) {
                    return Some(String::from_utf8_lossy(&b[i..j + 1]).into_owned());
                }
            }
            if ok_before
                && i + 16 <= b.len()
                && b[i..i + 8].eq_ignore_ascii_case(b"session_")
                && b[i + 8..i + 16].iter().all(|&c| c.is_ascii_alphanumeric())
            {
                return Some(String::from_utf8_lossy(&b[i..i + 16]).into_owned());
            }
        }
        None
    }

    fn walk_files(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                walk_files(&p, out);
            } else if p
                .extension()
                .and_then(|x| x.to_str())
                .is_some_and(|x| matches!(x, "json" | "jsonl" | "txt" | "md" | "rs" | "toml"))
            {
                out.push(p);
            }
        }
    }

    #[test]
    fn privacy_committed_files_are_clean() {
        let r = root();
        let mut files = Vec::new();
        walk_files(&evals_dir(), &mut files);
        walk_files(&r.join("perf").join("evals"), &mut files);
        let mut leaks = Vec::new();
        for p in files {
            let content = std::fs::read_to_string(&p)
                .unwrap_or_else(|_| String::from_utf8_lossy(&std::fs::read(&p).unwrap_or_default()).into_owned());
            if let Some(m) = find_leak(&content) {
                leaks.push(format!("{}: {m}", relative_slash(&p, &r)));
            }
        }
        assert_eq!(leaks, Vec::<String>::new());
    }

    #[test]
    fn proxy_screen_duplicate_keys_are_refused() {
        let (msg, bad) = screen(
            br#"{"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "note_add", "name": "world_query", "arguments": {}}}"#,
        );
        assert!(msg.is_none());
        assert!(bad
            .unwrap()
            .get("message")
            .and_then(Json::as_str)
            .unwrap()
            .contains("duplicate"));

        let (msg2, _) = screen(
            br#"{"jsonrpc": "2.0", "id": 4, "method": "tools/call", "method": "ping", "params": {"name": "note_list"}}"#,
        );
        assert!(msg2.is_none());
    }

    #[test]
    fn proxy_screen_shapes_and_ids() {
        for body in [
            &br#"[{"method": "ping"}]"#[..],
            br#"{"method": 7}"#,
            br#"{"method": "tools/call", "params": {"name": 5}}"#,
            b"not json",
            br#"{"method": "tools/call", "params": {"name": "world_query", "arguments": [1]}}"#,
            br#"{"jsonrpc": "2.0", "method": "tools/call", "params": {"name": "world_query"}}"#,
            br#"{"jsonrpc": "2.0", "id": NaN, "method": "tools/call", "params": {"name": "world_query"}}"#,
            br#"{"jsonrpc": "2.0", "id": 1.5, "method": "tools/call", "params": {"name": "world_query"}}"#,
            br#"{"jsonrpc": "2.0", "id": true, "method": "tools/call", "params": {"name": "world_query"}}"#,
            br#"{"jsonrpc": "2.0", "id": Infinity, "method": "ping"}"#,
        ] {
            assert!(screen(body).0.is_none(), "expected reject: {}", String::from_utf8_lossy(body));
        }
        let (msg, bad) = screen(
            br#"{"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "world_query", "arguments": {}}}"#,
        );
        assert!(bad.is_none());
        assert_eq!(
            msg.unwrap()
                .get("params")
                .and_then(|p| p.get("name"))
                .and_then(Json::as_str),
            Some("world_query")
        );
        assert!(screen(
            br#"{"jsonrpc": "2.0", "id": "a", "method": "tools/call", "params": {"name": "world_query"}}"#
        )
        .0
        .is_some());
    }

    #[test]
    fn proxy_screen_playtest_calls() {
        let allowed = vec![
            "world_query".to_owned(),
            "playtest_*".to_owned(),
            "play_*".to_owned(),
        ];
        let mut spec = Json::obj([
            ("name", Json::from("x")),
            (
                "steps",
                Json::arr([
                    Json::obj([("at", Json::from(0)), ("call", Json::from("play_new"))]),
                    Json::obj([
                        ("at", Json::from(1)),
                        ("call", Json::from("world_set")),
                        ("args", Json::Obj(Vec::new())),
                    ]),
                ]),
            ),
        ]);
        assert_eq!(
            refusal(
                Some("playtest_run"),
                Some(&Json::obj([("spec", spec.clone())])),
                &allowed
            )
            .unwrap()
            .get("error")
            .and_then(Json::as_str),
            Some("tool_not_allowed")
        );
        spec.set(
            "steps",
            Json::arr([Json::obj([("at", Json::from(0)), ("call", Json::from("play_new"))])]),
        );
        spec.set(
            "until",
            Json::obj([
                ("call", Json::from("note_add")),
                ("expect", Json::obj([("x", Json::from(1))])),
            ]),
        );
        assert!(refusal(
            Some("playtest_run"),
            Some(&Json::obj([("spec", spec.clone())])),
            &allowed
        )
        .is_some());
        if let Json::Obj(ref mut pairs) = spec {
            pairs.retain(|(k, _)| k != "until");
        }
        assert!(refusal(
            Some("playtest_run"),
            Some(&Json::obj([("spec", spec)])),
            &allowed
        )
        .is_none());
        assert!(refusal(
            Some("playtest_run"),
            Some(&Json::obj([("path", Json::from("p.json"))])),
            &allowed
        )
        .is_some());
        assert!(refusal(None, Some(&Json::Obj(Vec::new())), &allowed).is_some());
    }

    #[test]
    fn sequence_order_matters() {
        let t = Transcript::new(None);
        t.add("a", "solution", "save_write", &Json::obj([("name", Json::from("cp"))]), 1, 1, 1.0, None, &Json::obj([("tick", Json::from(90))]));
        t.add("a", "solution", "save_read", &Json::obj([("name", Json::from("cp"))]), 1, 1, 1.0, None, &Json::obj([("loaded", Json::from("cp"))]));
        t.add("a", "solution", "world_hash", &Json::Obj(Vec::new()), 1, 1, 1.0, None, &Json::obj([("tick", Json::from(180))]));
        let seq = Json::obj([(
            "sequence",
            Json::arr([
                Json::obj([("tool", Json::from("save_write")), ("args", Json::obj([("name", Json::from("cp"))]))]),
                Json::obj([("tool", Json::from("world_hash")), ("answer", Json::obj([("tick", Json::from(180))]))]),
                Json::obj([("tool", Json::from("save_read")), ("args", Json::obj([("name", Json::from("cp"))]))]),
                Json::obj([("tool", Json::from("world_hash")), ("answer", Json::obj([("tick", Json::from(180))]))]),
            ]),
        )]);
        assert!(transcript_check(&t, &seq).unwrap().is_some());
        t.add("a", "solution", "save_read", &Json::obj([("name", Json::from("cp"))]), 1, 1, 1.0, None, &Json::obj([("loaded", Json::from("cp"))]));
        assert!(transcript_check(&t, &seq).unwrap().is_some());
        t.add("a", "solution", "world_hash", &Json::Obj(Vec::new()), 1, 1, 1.0, Some("error"), &Json::obj([("error", Json::from("x"))]));
        assert!(transcript_check(&t, &seq).unwrap().is_some());
        t.add("a", "solution", "world_hash", &Json::Obj(Vec::new()), 1, 1, 1.0, None, &Json::obj([("tick", Json::from(180))]));
        assert!(transcript_check(&t, &seq).unwrap().is_none());
    }

    #[test]
    fn transcript_rules_none_count_equal() {
        let t = Transcript::new(None);
        t.add("a", "solution", "save_write", &Json::obj([("name", Json::from("cp"))]), 1, 1, 1.0, None, &Json::obj([("tick", Json::from(90))]));
        t.add("a", "solution", "world_hash", &Json::Obj(Vec::new()), 1, 1, 1.0, None, &Json::obj([("tick", Json::from(180)), ("state_hash", Json::from("aa"))]));
        t.add("a", "solution", "save_write", &Json::obj([("name", Json::from("late"))]), 1, 1, 1.0, None, &Json::obj([("tick", Json::from(180))]));
        t.add("a", "solution", "save_read", &Json::obj([("name", Json::from("cp"))]), 1, 1, 1.0, None, &Json::obj([("loaded", Json::from("cp"))]));
        t.add("a", "solution", "save_read", &Json::obj([("name", Json::from("late"))]), 1, 1, 1.0, None, &Json::obj([("loaded", Json::from("late"))]));
        t.add("a", "solution", "world_hash", &Json::Obj(Vec::new()), 1, 1, 1.0, None, &Json::obj([("tick", Json::from(180)), ("state_hash", Json::from("aa"))]));
        let seq = Json::arr([
            Json::obj([("tool", Json::from("save_write")), ("args", Json::obj([("name", Json::from("cp"))]))]),
            Json::obj([("tool", Json::from("world_hash")), ("answer", Json::obj([("tick", Json::from(180))]))]),
            Json::obj([("tool", Json::from("save_read")), ("args", Json::obj([("name", Json::from("cp"))]))]),
            Json::obj([("tool", Json::from("world_hash")), ("answer", Json::obj([("tick", Json::from(180))]))]),
        ]);
        assert!(transcript_check(
            &t,
            &Json::obj([
                ("sequence", seq.clone()),
                (
                    "equal",
                    Json::arr([Json::obj([
                        ("a", Json::from(1)),
                        ("b", Json::from(3)),
                        ("path", Json::from("state_hash")),
                    ])]),
                ),
            ])
        )
        .unwrap()
        .is_none());
        assert!(transcript_check(
            &t,
            &Json::obj([
                ("sequence", seq.clone()),
                (
                    "none",
                    Json::arr([Json::obj([
                        ("tool", Json::from("save_read")),
                        ("args", Json::obj([("name", Json::obj([("ne", Json::from("cp"))]))])),
                    ])]),
                ),
            ])
        )
        .unwrap()
        .is_some_and(|s| s.contains("rules out")));
        assert!(transcript_check(
            &t,
            &Json::obj([(
                "count",
                Json::arr([Json::obj([
                    ("tool", Json::from("save_write")),
                    ("args", Json::Obj(Vec::new())),
                    ("n", Json::from(2)),
                ])]),
            )])
        )
        .unwrap()
        .is_none());
        assert!(transcript_check(
            &t,
            &Json::obj([(
                "count",
                Json::arr([Json::obj([
                    ("tool", Json::from("save_write")),
                    ("args", Json::obj([("name", Json::from("cp"))])),
                    ("n", Json::from(1)),
                ])]),
            )])
        )
        .unwrap()
        .is_none());
        t.add("a", "solution", "world_hash", &Json::Obj(Vec::new()), 1, 1, 1.0, None, &Json::obj([("tick", Json::from(180)), ("state_hash", Json::from("bb"))]));
        let mut seq2_items = seq.as_array().unwrap().to_vec();
        seq2_items.push(Json::obj([
            ("tool", Json::from("world_hash")),
            ("answer", Json::obj([("tick", Json::from(180))])),
        ]));
        assert!(transcript_check(
            &t,
            &Json::obj([
                ("sequence", Json::Arr(seq2_items)),
                (
                    "equal",
                    Json::arr([Json::obj([
                        ("a", Json::from(1)),
                        ("b", Json::from(4)),
                        ("path", Json::from("state_hash")),
                    ])]),
                ),
            ])
        )
        .unwrap()
        .is_some());
    }

    fn world_diff_before() -> BTreeMap<String, Json> {
        let raw = r##"{
            "/gate": {"id": 1, "path": "/gate", "position": [0, 0, 0]},
            "/gate/post": {"id": 2, "path": "/gate/post", "color": "#7a6a58", "scale": [1, 2, 1], "version": 1},
            "/garden/bench": {"id": 3, "path": "/garden/bench", "position": [0, 0.25, 0], "props": {"a": 1, "b": {"c": 2}}},
            "/lex/s/waves": {"id": 4, "path": "/lex/s/waves", "props": {"lex": {"waves": [{"scale": {"hp": 1.1}, "n": 5}, {"scale": {"hp": 1.2}, "n": 6}]}}},
            "<env>": {"gravity": -9.81}
        }"##;
        let obj = Json::parse(raw).unwrap();
        obj.as_object()
            .unwrap()
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    }

    #[test]
    fn world_diff_only_allowed_changes_pass() {
        let before = world_diff_before();
        let allow = vec![
            Json::obj([
                ("path", Json::from("/gate/post")),
                ("ops", Json::arr([Json::from("changed")])),
                ("fields", Json::arr([Json::from("color")])),
            ]),
            Json::obj([
                ("path", Json::from("/new*")),
                ("ops", Json::arr([Json::from("added")])),
            ]),
            Json::obj([
                ("path", Json::from("/lex/s/waves")),
                ("ops", Json::arr([Json::from("changed")])),
                ("fields", Json::arr([Json::from("props.lex.waves.0.scale.hp")])),
            ]),
        ];
        assert!(world_diff(&before, &before, &allow).is_empty());

        let mut ok = before.clone();
        let gp = ok.get_mut("/gate/post").unwrap();
        gp.set("color", Json::from("#ff0000"));
        gp.set("version", Json::from(7));
        ok.insert("/new".to_owned(), Json::obj([("id", Json::from(9))]));
        let w = Json::parse(r#"{"id": 4, "path": "/lex/s/waves", "props": {"lex": {"waves": [{"scale": {"hp": 1.21}, "n": 5}, {"scale": {"hp": 1.2}, "n": 6}]}}}"#).unwrap();
        ok.insert("/lex/s/waves".to_owned(), w);
        assert!(world_diff(&before, &ok, &allow).is_empty());

        let mut bad = before.clone();
        bad.get_mut("/garden/bench")
            .unwrap()
            .set("position", Json::arr([Json::from(6), Json::from(0.25), Json::from(6)]));
        bad.remove("/gate");
        bad.insert("/stray".to_owned(), Json::obj([("id", Json::from(10))]));
        bad.get_mut("<env>").unwrap().set("gravity", Json::from(-1));
        let wb = Json::parse(r#"{"id": 4, "path": "/lex/s/waves", "props": {"lex": {"waves": [{"scale": {"hp": 1.1}, "n": 5}, {"scale": {"hp": 1.2}, "n": 1}]}}}"#).unwrap();
        bad.insert("/lex/s/waves".to_owned(), wb);
        let mut found = world_diff(&before, &bad, &allow);
        found.sort();
        let mut want = vec![
            "/garden/bench: position changed".to_owned(),
            "/gate: removed".to_owned(),
            "/stray: added".to_owned(),
            "<env>: gravity changed".to_owned(),
            "/lex/s/waves: props.lex.waves.1.n changed".to_owned(),
        ];
        want.sort();
        assert_eq!(found, want);
    }

    #[test]
    fn world_diff_recreated_entity_and_nested_props() {
        let before = world_diff_before();
        let mut after = before.clone();
        after.get_mut("/garden/bench").unwrap().set("id", Json::from(30));
        assert_eq!(
            world_diff(&before, &after, &[]),
            vec!["/garden/bench: id changed".to_owned()]
        );

        let a = Json::parse(r#"{"props": {"a": 1, "b": {"c": 2}}}"#).unwrap();
        let b = Json::parse(r#"{"props": {"a": 1, "b": {"c": 3, "d": 1}}}"#).unwrap();
        assert_eq!(leaf_diff(&a, &b, ""), vec!["props.b.c", "props.b.d"]);
    }

    #[test]
    fn geometry_world_size_forward_and_box_gap() {
        let [sx, sy, sz] = world_size(&[
            ([0.0, 0.0, 0.0], [1.0, 1.0, 4.0]),
            ([0.0, 71.17, 0.0], [0.06, 0.5, 0.5]),
        ]);
        assert!((sy - 0.5).abs() < 1e-6);
        assert!(sx.min(sz) < 0.3);
        assert!(sx.max(sz) > 0.7);
        let [sx2, _, sz2] = world_size(&[
            ([0.0, 180.0, 0.0], [1.0, 1.0, 1.0]),
            ([0.0, 90.0, 0.0], [0.5, 0.5, 0.5]),
        ]);
        assert!((sx2 - 0.5).abs() < 1e-6);
        assert!((sz2 - 0.5).abs() < 1e-6);

        let (fx, fz) = forward_xz(&[
            ([0.0, 180.0, 0.0], [1.0; 3]),
            ([0.0, 90.0, 0.0], [1.0; 3]),
        ]);
        let (ex, ez) = forward_xz(&[([0.0, 270.0, 0.0], [1.0; 3])]);
        assert!((fx - ex).abs() < 1e-6 && (fz - ez).abs() < 1e-6 && (fx + 1.0).abs() < 1e-6);

        let (fx3, fz3) = forward_xz(&[([0.0, 90.0, 0.0], [1.0; 3])]);
        assert!((fx3 - 1.0).abs() < 1e-6 && fz3.abs() < 1e-6);
        let (fx4, fz4) = forward_xz(&[([180.0, -4.0, 180.0], [1.0; 3])]);
        let (ex4, ez4) = forward_xz(&[([0.0, -176.0, 0.0], [1.0; 3])]);
        assert!((fx4 - ex4).abs() < 1e-6 && (fz4 - ez4).abs() < 1e-6);

        let a = Json::parse(r#"{"min": [0, 0, 0], "max": [1, 1, 1]}"#).unwrap();
        let b = Json::parse(r#"{"min": [0.5, 0, 0.5], "max": [2, 1, 2]}"#).unwrap();
        let c = Json::parse(r#"{"min": [2, 0, 0], "max": [3, 1, 1]}"#).unwrap();
        let d = Json::parse(r#"{"min": [4, 0, 5], "max": [5, 1, 6]}"#).unwrap();
        assert_eq!(box_gap(&a, &b), 0.0);
        assert!((box_gap(&a, &c) - 1.0).abs() < 1e-9);
        assert!((box_gap(&a, &d) - 5.0).abs() < 1e-9);
    }

    #[test]
    fn proxy_event_streams_are_relayed_as_json() {
        let up_listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let up_addr = up_listener.local_addr().unwrap();
        let seen_accept: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let seen_bg = Arc::clone(&seen_accept);
        let up_stop = Arc::new(AtomicBool::new(false));
        let up_stop_bg = Arc::clone(&up_stop);
        let up_thread = std::thread::spawn(move || {
            for incoming in up_listener.incoming() {
                if up_stop_bg.load(Ordering::Acquire) {
                    break;
                }
                let Ok(mut s) = incoming else { continue };
                let Some((_method, headers, raw)) = read_http_request(&mut s) else {
                    continue;
                };
                if let Some(a) = headers.get("accept") {
                    seen_bg.lock().unwrap().push(a.clone());
                }
                let msg = Json::parse(&String::from_utf8_lossy(&raw)).unwrap();
                let id = msg.get("id").cloned().unwrap_or(Json::Null);
                let note = Json::obj([
                    ("jsonrpc", Json::from("2.0")),
                    ("method", Json::from("notifications/tools/list_changed")),
                ]);
                let answer = Json::obj([
                    ("jsonrpc", Json::from("2.0")),
                    ("id", id),
                    (
                        "result",
                        Json::obj([
                            (
                                "content",
                                Json::arr([Json::obj([
                                    ("type", Json::from("text")),
                                    ("text", Json::from(r#"{"agent": "ev"}"#)),
                                ])]),
                            ),
                            ("isError", Json::from(false)),
                        ]),
                    ),
                ]);
                let sse = format!("event: message\ndata: {note}\n\nevent: message\ndata: {answer}\n\n");
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nMcp-Session-Id: s1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    sse.len()
                );
                let _ = s.write_all(head.as_bytes());
                let _ = s.write_all(sse.as_bytes());
                let _ = s.flush();
            }
        });

        let upstream_url = format!("http://127.0.0.1:{}/mcp", up_addr.port());
        let mut proxy = Proxy::start(
            0,
            &upstream_url,
            vec!["world_*".to_owned(), "agent_hello".to_owned()],
            Transcript::new(None),
            MAX_CALLS_DEFAULT,
        )
        .unwrap();

        let body = Json::obj([
            ("jsonrpc", Json::from("2.0")),
            ("id", Json::from(2)),
            ("method", Json::from("tools/call")),
            (
                "params",
                Json::obj([
                    ("name", Json::from("agent_hello")),
                    (
                        "arguments",
                        Json::obj([
                            ("name", Json::from("ev")),
                            ("tools", Json::arr([Json::from("world")])),
                        ]),
                    ),
                ]),
            ),
        ])
        .to_string();
        let proxy_url = format!("http://127.0.0.1:{}/mcp", proxy.addr.port());
        let reply = raw_post(
            &proxy_url,
            &body,
            Some("s1"),
            "application/json, text/event-stream",
        )
        .unwrap();

        assert_eq!(reply.content_type.as_deref(), Some("application/json"));
        let parsed = Json::parse(&reply.body).unwrap();
        assert_eq!(parsed.get("id").and_then(Json::as_u64), Some(2));
        assert_eq!(
            parsed
                .get("result")
                .and_then(|r| r.get("isError"))
                .and_then(Json::as_bool),
            Some(false)
        );
        assert_eq!(
            *seen_accept.lock().unwrap(),
            vec!["application/json".to_owned()]
        );

        proxy.stop();
        up_stop.store(true, Ordering::Release);
        if let Ok(s) = TcpStream::connect(up_addr) {
            let _ = s.shutdown(Shutdown::Both);
        }
        let _ = up_thread.join();
    }
}
