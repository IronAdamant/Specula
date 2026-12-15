//! The nerve's calibration, held for the whole workspace (docs/design/NERVUS.md, "The calibration
//! set").
//!
//! 1. Every crate's `nervus::calibrated()` is run: every case holds its bound (decided exactly),
//!    and every instrument has a case that stresses its bound (an allowance of at most a tenth of
//!    the bound and an error of at least a thousandth of it), or is declared exact on every input
//!    with a case where a naive computation is wrong.
//! 2. A token-aware scan of `crates/`, `games/` and `tools/` holds who may make an instrument: the
//!    one form allowed is the initialiser of a private `static` in a `nervus` module (`nervus.rs`
//!    or a file under `nervus/`), named by a string literal; names are unique, and every declared
//!    name is listed by some crate's `calibrated()` and every listed one declared. The number
//!    record's own module (`numerus.rs` and its folder) is the one exemption: its tests declare
//!    instruments of their own. Comments and every literal form (strings with any prefix, raw
//!    or not; characters and bytes with their escapes, `\u{…}` to its brace however long) are
//!    skipped, so neither a comment nor a fixture can pass for code. In the plain forms, no file
//!    that may hold instruments compiles code from another file (`include!`), no nervus module
//!    names a `#[path]`, and anywhere else both may name only a `.rs` file the walk reads, by one
//!    literal, and a `#[path]` never from inside an inline `mod NAME { … }`. In every file read, a
//!    macro invoked through a fragment (`$x!`) and an attribute with a fragment in it are refused
//!    (either can expand to `include!` or `#[path]`), but for `#[$meta]` in
//!    `crates/specula-gpu/src/vk.rs`, allowed by file and form.
//! 3. The determinism guard: the number record and every `nervus` module call, or name after `.`
//!    or `::`, no platform maths (`mul_add`, `powi`, `powf`, logarithms, exponentials,
//!    trigonometry, rounding) except through `dmath::`, and name no `HashMap`, `HashSet` or
//!    `RandomState`.
//!
//! The bar (the lead's decision, 2026-12-05): the scan guards against careless and ordinary
//! forms; it is not a proof against an author who sets out to deceive it (three review rounds
//! each found new evasions of a textual scan). The proof is owed at the boundary, by the tool that
//! exposes readings to agents: a reading only from an instrument in the calibrated set the gate
//! ran (else `not measured: uncalibrated instrument`), and one made by arithmetic only when every
//! reading it came from was (docs/design/NERVUS.md, "What is built first").
//!
//! Which files are held: every file of a nervus path (`nervus.rs`, or under `nervus/`), whether
//! or not it names the number record, and every other file that names `numerus` (so the musical
//! instrument of `specula-audio` is not read as this one). Outside a nervus path the type is
//! reached by that name: an alias (`as`) and a glob import of the record are refused, and a
//! nervus module may neither import the type publicly nor name it other than as a private
//! static's type, so no glob of a module elsewhere carries it.
//!
//! What the scan cannot see: what a macro expands to when the macro is defined outside the
//! scanned folders or is a procedural macro (a derive; `include_str!` handed to one); code
//! outside `crates/`, `games/` and `tools/`; a `mod target;` in a file beside a `Cargo.toml` (a
//! build script, or a crate root placed there), which reaches the cargo target folder the walk
//! skips (it skips only those: a `target` folder directly under the root or beside a
//! `Cargo.toml`, and a name that begins with `.`); an instrument copied by `unsafe`
//! (`ptr::read`, `transmute`); and a function of a `nervus`
//! module that mints readings for any number it is given and is made public (the statics are
//! private; what a crate does with them inside is its review's to read).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use specula_core::numerus::Calibrated;

/// Every crate's list. A crate that declares an instrument adds its list here (the scan fails
/// until it does: its names are declared and not listed).
fn lists() -> Vec<(&'static str, &'static [Calibrated])> {
    vec![
        ("specula-corpus", specula_corpus::nervus::calibrated()),
        ("specula-model", specula_model::nervus::calibrated()),
        ("specula-model sectio", specula_model::nervus::sectio::calibrated()),
        ("specula-model ambitus", specula_model::nervus::ambitus::calibrated()),
        ("specula-model vinculum", specula_model::nervus::vinculum::calibrated()),
        ("specula-model caput", specula_model::nervus::caput::calibrated()),
    ]
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

// ── 1. the calibration ──────────────────────────────────────────────────────────────────────

fn table() -> (String, Vec<String>) {
    let mut table = String::from("instrument | cases | stressing case | error/bound | allowance/bound | most used | failed\n");
    let mut failures = Vec::new();
    for (krate, list) in lists() {
        if list.is_empty() {
            failures.push(format!("{krate}: calibrated() lists nothing"));
        }
        for entry in list {
            let run = entry.run();
            table += &run.summary();
            table.push('\n');
            failures.extend(run.failures.into_iter().map(|f| format!("{krate}: {f}")));
        }
    }
    (table, failures)
}

#[test]
fn every_instrument_holds_its_calibration_and_is_stressed() {
    let (first, failures) = table();
    if let Ok(path) = std::env::var("SPECULA_CALIBRATION_TABLE") {
        let _ = std::fs::write(&path, &first);
    }
    assert!(failures.is_empty(), "{}\n\n{first}", failures.join("\n"));
    // The cases are built from fixed inputs: a second run is the same to the byte.
    let (second, _) = table();
    assert_eq!(first, second, "two runs of the calibration differ");
}

// ── the tokens ──────────────────────────────────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Ident(String),
    Punct(char),
    /// A string literal's contents as written (escapes left as they are).
    Str(String),
    /// A number, a character or a lifetime: never part of a rule here.
    Other,
}

/// Rust source as tokens with their lines: comments (nested), whitespace, every literal form
/// (strings plain, byte, C and raw with any number of `#`; characters and bytes with their
/// escapes), lifetimes and labels told apart from characters.
fn tokens(src: &str) -> Vec<(Tok, usize)> {
    let c: Vec<char> = src.chars().collect();
    let n = c.len();
    let at = |i: usize| if i < n { c[i] } else { '\0' };
    let ident_start = |ch: char| ch == '_' || ch.is_alphabetic();
    let ident_char = |ch: char| ch == '_' || ch.is_alphanumeric();
    let mut out = Vec::new();
    let mut line = 1;
    let mut i = 0;
    // Reads a quoted string from the opening quote at `i`; returns its contents and the index
    // after the closing quote.
    let quoted = |mut i: usize, line: &mut usize| -> (String, usize) {
        let start = i + 1;
        i += 1;
        while i < n && c[i] != '"' {
            if c[i] == '\\' {
                i += 1;
            }
            if i < n && c[i] == '\n' {
                *line += 1;
            }
            i += 1;
        }
        (c[start.min(n)..i.min(n)].iter().collect(), i + 1)
    };
    // A raw string whose `#`s or opening quote are at `j` (just after its `r`); None if it is
    // not one.
    let raw = |j: usize, line: &mut usize| -> Option<(String, usize)> {
        let mut j = j;
        let mut hashes = 0;
        while at(j) == '#' {
            hashes += 1;
            j += 1;
        }
        if at(j) != '"' {
            return None;
        }
        let start = j + 1;
        let mut k = start;
        while k < n {
            if c[k] == '"' && (1..=hashes).all(|h| at(k + h) == '#') {
                let s: String = c[start..k].iter().collect();
                *line += s.matches('\n').count();
                return Some((s, k + 1 + hashes));
            }
            k += 1;
        }
        let s: String = c[start..n].iter().collect();
        *line += s.matches('\n').count();
        Some((s, n))
    };
    // A character literal from its opening quote at `i`: the index after its closing quote, or
    // None when the quote begins a lifetime or a label. After `\` comes one escape: `x` and two
    // digits, `u{…}`, or one character; then the closing quote is required.
    let character = |i: usize| -> Option<usize> {
        let mut j = i + 1;
        match at(j) {
            '\\' => {
                j += 1;
                match at(j) {
                    'x' => j += 3,
                    'u' if at(j + 1) == '{' => {
                        // Up to the closing brace, however long: underscores are legal
                        // (`'\u{1_F_6_0_0}'`, review 3 of the lane, defect 1a).
                        j += 2;
                        while j < n && c[j] != '}' {
                            j += 1;
                        }
                        j += 1;
                    }
                    _ => j += 1,
                }
            }
            '\'' | '\n' | '\0' => return None,
            _ => j += 1,
        }
        (at(j) == '\'').then_some(j + 1)
    };
    while i < n {
        let ch = c[i];
        if ch == '\n' {
            line += 1;
            i += 1;
        } else if ch.is_whitespace() {
            i += 1;
        } else if ch == '/' && at(i + 1) == '/' {
            while i < n && c[i] != '\n' {
                i += 1;
            }
        } else if ch == '/' && at(i + 1) == '*' {
            let mut depth = 0;
            while i < n {
                if c[i] == '/' && at(i + 1) == '*' {
                    depth += 1;
                    i += 2;
                } else if c[i] == '*' && at(i + 1) == '/' {
                    depth -= 1;
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    if c[i] == '\n' {
                        line += 1;
                    }
                    i += 1;
                }
            }
        } else if ch == '"' {
            let l = line;
            let (s, j) = quoted(i, &mut line);
            out.push((Tok::Str(s), l));
            i = j;
        } else if ch == '\'' {
            if let Some(j) = character(i) {
                out.push((Tok::Other, line));
                i = j;
            } else if ident_start(at(i + 1)) {
                // A lifetime or a label.
                i += 1;
                while i < n && ident_char(c[i]) {
                    i += 1;
                }
                out.push((Tok::Other, line));
            } else {
                out.push((Tok::Punct(ch), line));
                i += 1;
            }
        } else if ident_start(ch) {
            let s = i;
            while i < n && ident_char(c[i]) {
                i += 1;
            }
            let word: String = c[s..i].iter().collect();
            let l = line;
            // A literal's prefix: b"…", c"…", b'…', r"…", br"…", cr"…" (raw with any `#`s).
            if matches!(word.as_str(), "b" | "c") && at(i) == '"' {
                let (s, j) = quoted(i, &mut line);
                out.push((Tok::Str(s), l));
                i = j;
            } else if word == "b" && at(i) == '\'' {
                out.push((Tok::Other, l));
                i = character(i).unwrap_or(i + 1);
            } else if let Some((s, j)) = matches!(word.as_str(), "r" | "br" | "cr").then(|| raw(i, &mut line)).flatten() {
                out.push((Tok::Str(s), l));
                i = j;
            } else if word == "r" && at(i) == '#' && ident_start(at(i + 1)) {
                // A raw identifier names the same item as the plain one.
                let s = i + 1;
                i = s;
                while i < n && ident_char(c[i]) {
                    i += 1;
                }
                out.push((Tok::Ident(c[s..i].iter().collect()), l));
            } else {
                out.push((Tok::Ident(word), l));
            }
        } else if ch.is_ascii_digit() {
            while i < n && (ident_char(c[i]) || (c[i] == '.' && at(i + 1).is_ascii_digit()) || ((c[i] == '+' || c[i] == '-') && matches!(c[i - 1], 'e' | 'E') && !c[..i].iter().rev().take_while(|x| ident_char(**x)).any(|x| *x == 'x'))) {
                i += 1;
            }
            out.push((Tok::Other, line));
        } else {
            out.push((Tok::Punct(ch), line));
            i += 1;
        }
    }
    out
}

/// Every literal form Rust has is one token, and what follows it is read as code.
#[test]
fn every_literal_form_is_one_token() {
    let literals = [
        "'a'", "'\\''", "'\"'", "'\\\\'", "'\\n'", "'\\0'", "'\\x7f'", "'\\u{1F600}'", "'\\u{1_F_6_0_0}'", "'\\u{0000_0000_0041}'", "'é'", "b'a'", "b'\\''", "b'\"'", "b'\\x7f'", "\"a\\\"b\"", "\"a\\\\\"", "b\"a\\\"b\"", "c\"a\\\"b\"", "r\"a\\\"",
        "r#\"a\"b\"#", "r##\"a\"#b\"##", "br\"a\"", "br#\"a\"b\"#", "cr\"a\\\"", "cr#\"a\"b\"#", "'a", "'static", "1.0e-5", "0x1e", "1_000u64",
    ];
    for lit in literals {
        let toks = tokens(&format!("{lit} x"));
        assert!(toks.len() == 2 && toks[1].0 == Tok::Ident("x".into()) && !matches!(toks[0].0, Tok::Ident(_) | Tok::Punct(_)), "{lit}: {toks:?}");
    }
    assert_eq!(tokens("r#type x")[0].0, Tok::Ident("type".into()));
    assert_eq!(tokens("cr x").len(), 2, "a name that is a prefix is a name");
}

fn is_ident(t: Option<&(Tok, usize)>, s: &str) -> bool {
    matches!(t, Some((Tok::Ident(x), _)) if x == s)
}

fn is_punct(t: Option<&(Tok, usize)>, p: char) -> bool {
    matches!(t, Some((Tok::Punct(x), _)) if *x == p)
}

/// Whether `toks[i]` and `toks[i + 1]` are `::`.
fn path_sep(toks: &[(Tok, usize)], i: usize) -> bool {
    is_punct(toks.get(i), ':') && is_punct(toks.get(i + 1), ':')
}

// ── 2. who may make an instrument ───────────────────────────────────────────────────────────

/// The number record's own module: the one named exemption (its tests make instruments).
fn exempt(path: &str) -> bool {
    path == "crates/specula-core/src/numerus.rs" || path.starts_with("crates/specula-core/src/numerus/")
}

fn in_nervus(path: &str) -> bool {
    path.ends_with("/nervus.rs") || path.contains("/nervus/")
}

/// The type the rule is about; written so this file names it only in strings.
const TYPE: &str = "Instrument";

#[derive(Default, Debug)]
struct Scan {
    /// Each declared name with where.
    declared: Vec<(String, String)>,
    /// Each refusal, naming the file and line.
    refused: Vec<String>,
}

/// Whether the `static` at `s` is public (`pub` or `pub(…)` before it).
fn public_before(toks: &[(Tok, usize)], s: usize) -> bool {
    if s == 0 {
        return false;
    }
    let mut k = s - 1;
    if is_punct(toks.get(k), ')') {
        let mut depth = 0;
        loop {
            if is_punct(toks.get(k), ')') {
                depth += 1;
            } else if is_punct(toks.get(k), '(') {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            if k == 0 {
                return false;
            }
            k -= 1;
        }
        if k == 0 {
            return false;
        }
        k -= 1;
    }
    is_ident(toks.get(k), "pub")
}

/// `p` with `.` and `..` taken out; empty when it climbs above the root.
fn normalise(p: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for s in p.split('/') {
        match s {
            "" | "." => {}
            ".." => {
                if parts.pop().is_none() {
                    return String::new();
                }
            }
            s => parts.push(s),
        }
    }
    parts.join("/")
}

/// Code compiled from another file: `include!(…)` and `#[path = …]` (also inside `cfg_attr`).
/// A file that may hold instruments (`scanned`) includes nothing, and a nervus module names no
/// `#[path]` (its child would lie outside the nervus path, review 2 of the lane, defect 2d).
/// Anywhere else the argument must be one string literal naming a `.rs` file the walk reads,
/// from the file's own folder, so that the file is scanned under its own path.
fn compiled_elsewhere(path: &str, toks: &[(Tok, usize)], scanned: bool, nervus: bool, known: &BTreeSet<String>) -> Vec<String> {
    let mut out = Vec::new();
    let dir = path.rsplit_once('/').map_or("", |(d, _)| d);
    let read = |lit: &str| lit.ends_with(".rs") && !lit.starts_with('/') && !lit.contains(':') && !lit.contains('\\') && known.contains(&normalise(&format!("{dir}/{lit}")));
    // Whether each token lies inside an inline `mod NAME { … }`: a `#[path]` there is read by
    // rustc from a folder named after the module, which the check of the literal does not follow.
    let mut braces: Vec<bool> = Vec::new();
    let inline_mod: Vec<bool> = (0..toks.len())
        .map(|k| {
            if is_punct(toks.get(k), '{') {
                let opens_mod = k >= 2 && is_ident(toks.get(k - 2), "mod") && matches!(toks.get(k - 1), Some((Tok::Ident(_), _)));
                braces.push(opens_mod);
            } else if is_punct(toks.get(k), '}') {
                braces.pop();
            }
            braces.iter().any(|m| *m)
        })
        .collect();
    for k in 0..toks.len() {
        let line = toks[k].1;
        // A macro invoked through a fragment (`$m!(…)`) or an attribute built from one
        // (`#[$a …]`): either can be `include!` or `#[path]` once the macro is expanded, which a
        // scan of the text cannot follow (review 3 of the lane, defect 1b). The one use in the
        // workspace is allowed by its file and form.
        if is_punct(toks.get(k), '$') && matches!(toks.get(k + 1), Some((Tok::Ident(_), _))) && is_punct(toks.get(k + 2), '!') {
            out.push(format!("{path}:{line}: a macro invoked through a fragment (`$x!`: it may be include!, which the scan cannot see)"));
        }
        if is_ident(toks.get(k), "include") && is_punct(toks.get(k + 1), '!') {
            let lit = match (toks.get(k + 2), toks.get(k + 3), toks.get(k + 4)) {
                (Some((Tok::Punct('(' | '[' | '{'), _)), Some((Tok::Str(s), _)), Some((Tok::Punct(')' | ']' | '}'), _))) => Some(s.as_str()),
                _ => None,
            };
            if scanned {
                out.push(format!("{path}:{line}: include! in a file that may hold instruments (what it includes is not scanned as this file)"));
            } else if !lit.is_some_and(read) {
                out.push(format!("{path}:{line}: include! of a file the scan does not read (only one literal naming a .rs file it reads)"));
            }
        }
        if !is_punct(toks.get(k), '#') {
            continue;
        }
        let open = if is_punct(toks.get(k + 1), '!') { k + 2 } else { k + 1 };
        if !is_punct(toks.get(open), '[') {
            continue;
        }
        let mut depth = 0;
        let mut end = open;
        while end < toks.len() {
            if is_punct(toks.get(end), '[') {
                depth += 1;
            } else if is_punct(toks.get(end), ']') {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            end += 1;
        }
        // Any fragment inside the attribute (`#[$a]`, `#[$k = …]`, `#[cfg_attr(x, $k = …)]`).
        // Allowed: `#[$meta]` in vk.rs, whose every invocation is in the same file and scanned.
        if (open..end).any(|m| is_punct(toks.get(m), '$')) {
            // Exactly `#[$meta]` or `#[$meta:meta]`.
            let e = open + 3;
            let meta_only = e == end || (is_punct(toks.get(e), ':') && is_ident(toks.get(e + 1), "meta") && e + 2 == end);
            let allowed = path == "crates/specula-gpu/src/backend/vulkan/vk.rs" && is_punct(toks.get(open + 1), '$') && is_ident(toks.get(open + 2), "meta") && meta_only;
            if !allowed {
                out.push(format!("{path}:{line}: an attribute built from a macro fragment (`#[$x`: it may be #[path], which the scan cannot see)"));
            }
        }
        for m in open..end {
            if is_ident(toks.get(m), "path") && is_punct(toks.get(m + 1), '=') {
                let lit = match toks.get(m + 2) {
                    Some((Tok::Str(s), _)) => Some(s.as_str()),
                    _ => None,
                };
                if nervus {
                    out.push(format!("{path}:{line}: #[path] in a nervus module (the file it names would lie outside the nervus path)"));
                } else if inline_mod[k] {
                    out.push(format!("{path}:{line}: #[path] inside an inline module (rustc reads it from the module's folder, not the file's)"));
                } else if !lit.is_some_and(read) {
                    out.push(format!("{path}:{line}: #[path] to a file the scan does not read (only one literal naming a .rs file it reads)"));
                }
            }
        }
    }
    out
}

fn scan_file(path: &str, src: &str, known: &BTreeSet<String>, out: &mut Scan) {
    let toks = tokens(src);
    let nervus = in_nervus(path);
    // A nervus module is read whether or not it names the number record: a child file reaches
    // the type through its parent (`use super::*`) without naming it (review 2, defect 2a).
    let scanned = exempt(path) || nervus || toks.iter().any(|(t, _)| matches!(t, Tok::Ident(x) if x == "numerus"));
    out.refused.extend(compiled_elsewhere(path, &toks, scanned, nervus, known));
    if exempt(path) || !scanned {
        return;
    }
    let mut consumed = vec![false; toks.len()];
    let mut i = 0;
    while i < toks.len() {
        let line = toks[i].1;
        // A use item: from `use` to its `;`.
        if is_ident(toks.get(i), "use") {
            let public = public_before(&toks, i);
            let end = (i..toks.len()).find(|&k| is_punct(toks.get(k), ';')).unwrap_or(toks.len());
            let item = &toks[i..end];
            let names = |s: &str| item.iter().any(|(t, _)| matches!(t, Tok::Ident(x) if x == s));
            if names("numerus") || names(TYPE) {
                if names("as") {
                    out.refused.push(format!("{path}:{line}: an alias (`as`) in a use of the number record"));
                }
                if (0..item.len()).any(|k| is_ident(item.get(k), "numerus") && path_sep(item, k + 1) && is_punct(item.get(k + 3), '*')) {
                    out.refused.push(format!("{path}:{line}: a glob import of the number record"));
                }
                if names(TYPE) && (!nervus || public) {
                    out.refused.push(format!("{path}:{line}: the instrument type imported {}", if public { "publicly (a re-export)" } else { "outside a nervus module" }));
                }
            }
            i = end + 1;
            continue;
        }
        if is_ident(toks.get(i), TYPE) && !consumed[i] {
            match declaration(&toks, i) {
                Ok((name, ctor)) if nervus => {
                    consumed[ctor] = true;
                    out.declared.push((name, format!("{path}:{line}")));
                }
                Ok(_) => out.refused.push(format!("{path}:{line}: an instrument declared outside a nervus module")),
                Err(why) => out.refused.push(format!("{path}:{line}: {why}")),
            }
        }
        i += 1;
    }
}

/// `static NAME : <TYPE> = <path ::> <TYPE> :: new ( "literal" ,` with no `pub` or `mut`, where
/// `i` is the first `<TYPE>`: the name, and the index of the second.
fn declaration(toks: &[(Tok, usize)], i: usize) -> Result<(String, usize), String> {
    let typed = i >= 3 && is_punct(toks.get(i - 1), ':') && !is_punct(toks.get(i - 2), ':') && matches!(toks.get(i - 2), Some((Tok::Ident(x), _)) if x != "mut") && is_ident(toks.get(i - 3), "static");
    if !typed {
        return Err("the instrument type used other than as a private static's type (a const, a let, a call, a function's type or an alias are refused)".into());
    }
    if public_before(toks, i - 3) {
        return Err("a public static instrument".into());
    }
    if !is_punct(toks.get(i + 1), '=') {
        return Err("a static instrument with no initialiser".into());
    }
    let mut j = i + 2;
    if path_sep(toks, j) {
        j += 2;
    }
    loop {
        match toks.get(j) {
            Some((Tok::Ident(x), _)) if x == TYPE && path_sep(toks, j + 1) && is_ident(toks.get(j + 3), "new") => break,
            Some((Tok::Ident(_), _)) if path_sep(toks, j + 1) => j += 3,
            _ => return Err("a static instrument not initialised by the constructor".into()),
        }
    }
    if !is_punct(toks.get(j + 4), '(') {
        return Err("a static instrument not initialised by the constructor".into());
    }
    match (toks.get(j + 5), toks.get(j + 6)) {
        (Some((Tok::Str(name), _)), Some((Tok::Punct(','), _))) => Ok((name.clone(), j)),
        _ => Err("an instrument whose name is not a string literal".into()),
    }
}

/// Every file scanned, each knowing which files the walk read.
fn scan_all(files: &[(String, String)]) -> Scan {
    let known: BTreeSet<String> = files.iter().map(|(p, _)| p.clone()).collect();
    let mut scan = Scan::default();
    for (path, src) in files {
        scan_file(path, src, &known, &mut scan);
    }
    scan
}

/// The scan's judgement over a set of files: refusals, duplicate names, and names declared and
/// listed held together.
fn judge(files: &[(String, String)], listed: &[&str]) -> Vec<String> {
    let scan = scan_all(files);
    let mut problems = scan.refused;
    let mut seen: BTreeMap<&str, &str> = BTreeMap::new();
    for (name, at) in &scan.declared {
        if let Some(first) = seen.insert(name, at) {
            problems.push(format!("{at}: the name {name} is declared twice (first at {first})"));
        }
        if !listed.contains(&name.as_str()) {
            problems.push(format!("{at}: {name} is declared and listed by no crate's calibrated() (add it there, and the list to calibratio.rs)"));
        }
    }
    for name in listed {
        if !seen.contains_key(name) {
            problems.push(format!("{name} is listed and not declared by the form the scan allows"));
        }
    }
    problems
}

fn walk(dir: &Path, root: &Path, out: &mut Vec<(String, String)>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<_> = entries.flatten().map(|e| e.path()).collect();
    entries.sort();
    for p in entries {
        let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
        if p.is_dir() {
            // Only cargo's own target folders are skipped (the workspace root's, or one beside a
            // `Cargo.toml`): a module may be named `target` (`src/target/mod.rs`), review 3 of the
            // lane, defect 1c.
            let cargo_target = name == "target" && (dir == root || dir.join("Cargo.toml").is_file());
            if !cargo_target && !name.starts_with('.') {
                walk(&p, root, out);
            }
        } else if name.ends_with(".rs") {
            if let Ok(src) = std::fs::read_to_string(&p) {
                let rel = p.strip_prefix(root).unwrap_or(&p).to_string_lossy().replace('\\', "/");
                out.push((rel, src));
            }
        }
    }
}

fn workspace_files() -> Vec<(String, String)> {
    let root = root();
    let mut files = Vec::new();
    for dir in ["crates", "games", "tools"] {
        walk(&root.join(dir), &root, &mut files);
    }
    assert!(files.len() > 100, "the scan found {} files under {}", files.len(), root.display());
    files
}

fn listed_names() -> Vec<&'static str> {
    lists().into_iter().flat_map(|(_, l)| l.iter().map(|c| c.name())).collect()
}

#[test]
fn instruments_are_made_only_as_private_statics_of_nervus_modules_and_all_listed() {
    let files = workspace_files();
    let listed = listed_names();
    let problems = judge(&files, &listed);
    assert!(problems.is_empty(), "{}", problems.join("\n"));
    // The scan reads the real declarations: every listed name was found where it is made.
    let scan = scan_all(&files);
    assert_eq!(scan.declared.len(), listed.len(), "{:?}", scan.declared);
}

/// The review's five evasions (review 1 of the lane, defect 2) are each refused, as is every
/// other form; a comment and a string that look like a declaration are not read as one.
#[test]
fn the_scan_refuses_each_evasion_and_ignores_comments() {
    let files = workspace_files();
    let listed = listed_names();
    let nervus = "crates/specula-model/src/nervus.rs";
    let probe = "crates/specula-model/tests/review_probe.rs";
    let with = |path: &str, src: &str| {
        let mut f: Vec<(String, String)> = files.iter().filter(|(p, _)| p != path).cloned().collect();
        let real = files.iter().find(|(p, _)| p == path).map(|(_, s)| s.clone()).unwrap_or_default();
        f.push((path.to_owned(), format!("{real}\n{src}")));
        judge(&f, &listed)
    };
    let child = "crates/specula-model/src/nervus/zzchild.rs";
    let other = "crates/specula-model/src/zz_other.rs";
    const OPENLY: &str = "pub static OPENLY: Instrument = Instrument::new(\"rogue.public\", Unit::M, \"\", \"\");";
    let refused: &[(&str, &str, &str, &str)] = &[
        // 1. A public static: another crate mints its readings (`VOLUME.exact(42.0, ..)`).
        ("a public static", nervus, "pub static OPEN: Instrument = Instrument::new(\"mesh.open\", Unit::M3, \"\", \"\");", "public static"),
        ("a pub(crate) static", nervus, "pub(crate) static OPEN: Instrument = Instrument::new(\"mesh.open\", Unit::M3, \"\", \"\");", "public static"),
        // 2. A second instrument under a listed name.
        ("a duplicate name", nervus, "static FAKE: Instrument = Instrument::new(\"mesh.volume\", Unit::M3, \"nothing\", \"trust me\");", "declared twice"),
        // 3. An alias of the type.
        (
            "an alias",
            probe,
            "use specula_core::numerus::Instrument as Gauge;\nstatic ALIASED: Gauge = Gauge::new(\"rogue.alias\", Unit::M, \"nothing\", \"trust me\");",
            "alias",
        ),
        ("an alias in a nervus module", nervus, "use specula_core::numerus::{Instrument as Gauge};", "alias"),
        ("an alias of the module", nervus, "use specula_core::numerus as n;\nstatic X: n::Gauge = n::Gauge::new(\"rogue.module\", Unit::M, \"\", \"\");", "alias"),
        // 4. Spacing before the parenthesis (and across lines): the scan reads tokens, so the
        //    name is seen, and it is listed nowhere.
        ("a spaced declaration", nervus, "static SPACED: Instrument = Instrument::new (\"rogue.spaced\", Unit::M, \"nothing\", \"trust me\");", "listed by no crate"),
        ("a spaced declaration over lines", nervus, "static SPACED\n  : Instrument =\n  specula_core :: numerus\n :: Instrument\n :: new\n (\n \"rogue.lines\", Unit::M, \"\", \"\");", "listed by no crate"),
        ("a spaced declaration outside nervus", probe, "use specula_core::numerus::Unit;\nstatic SPACED: Instrument = Instrument::new (\"rogue.spaced\", Unit::M, \"\", \"\");", "outside a nervus module"),
        // 5. An instrument made at run time.
        (
            "a leaked instrument",
            probe,
            "use specula_core::numerus;\nfn f(name: &'static str) { let rt = Box::leak(Box::new(numerus::Instrument :: new (name, numerus::Unit::M2, \"\", \"\"))); }",
            "used other than",
        ),
        ("a let in nervus", nervus, "fn f() { let x = Instrument::new(\"rogue.let\", Unit::M, \"\", \"\"); }", "used other than"),
        ("a const", nervus, "const C: Instrument = Instrument::new(\"rogue.const\", Unit::M, \"\", \"\");", "used other than"),
        ("a static mut", nervus, "static mut M: Instrument = Instrument::new(\"rogue.mut\", Unit::M, \"\", \"\");", "used other than"),
        ("a name not a literal", nervus, "static N: Instrument = Instrument::new(NAME, Unit::M, \"\", \"\");", "not a string literal"),
        ("a type alias", nervus, "type Gauge = Instrument;", "used other than"),
        ("a function handing one out", nervus, "pub fn volume() -> &'static Instrument { &VOLUME }", "used other than"),
        ("a re-export", nervus, "pub use specula_core::numerus::Instrument;", "re-export"),
        ("a glob import", probe, "use specula_core::numerus::*;", "glob"),
        ("a raw identifier", nervus, "fn f() { let x = r#Instrument::new(\"rogue.raw\", Unit::M, \"\", \"\"); }", "used other than"),
        // Review 2 of the lane, defect 2. (a) A child file of a nervus module reaches the type
        // through its parent and never names the number record.
        ("a child of a nervus module", child, "use super::*;\npub static ROGUE: Instrument = Instrument::new(\"rogue.child\", Unit::M, \"\", \"\");\npub fn mint(v: f64) -> Measured { ROGUE.exact(v, \"\") }", "public static"),
        ("a private static in a child", child, "use super::*;\nstatic QUIET: Instrument = Instrument::new(\"rogue.quiet\", Unit::M, \"\", \"\");", "listed by no crate"),
        // (b) Characters whose escapes threw the tokens off, hiding what followed in a string.
        ("an escaped quote in a character", nervus, &format!("fn quote(c: char) -> bool {{ matches!(c, '\\''|'\"') }}\n{OPENLY}"), "public static"),
        ("an escaped quote in a byte", nervus, &format!("const Q: u8 = b'\\''; const D: u8 = b'\"';\n{OPENLY}"), "public static"),
        ("a unicode escape", nervus, &format!("const Q: char = '\\u{{27}}'; const D: char = '\"';\n{OPENLY}"), "public static"),
        ("a byte escape", nervus, &format!("const Q: char = '\\x27'; const D: char = '\"';\n{OPENLY}"), "public static"),
        ("an escaped backslash", nervus, &format!("const B: char = '\\\\'; const D: char = '\"';\n{OPENLY}"), "public static"),
        // (c) Every prefix of a string.
        ("a raw C string", nervus, &format!("const S: &core::ffi::CStr = cr#\"a\"b\"#;\n{OPENLY}"), "public static"),
        ("a raw C string outside nervus", probe, &format!("use specula_core::numerus::Unit;\nconst S: &core::ffi::CStr = cr#\"a\"b\"#;\n{OPENLY}"), "public static"),
        ("a C string", nervus, &format!("const S: &core::ffi::CStr = c\"a\\\"b\";\n{OPENLY}"), "public static"),
        ("a raw C string without hashes", nervus, &format!("const S: &core::ffi::CStr = cr\"a\";\nconst T: &str = \"\\\"\";\n{OPENLY}"), "public static"),
        ("a raw byte string", nervus, &format!("const S: &[u8] = br#\"a\"b\"#;\n{OPENLY}"), "public static"),
        ("a raw string of two hashes", nervus, &format!("const S: &str = r##\"a\"#b\"##;\n{OPENLY}"), "public static"),
        // (d) Code compiled from a file the walk does not read, or from outside the nervus path.
        ("include! in a nervus module", nervus, "include!(\"zz_e4.inc\");", "include! in a file"),
        ("include! of a .rs file in a nervus module", nervus, "include!(\"lib.rs\");", "include! in a file"),
        ("include! in a file naming the record", probe, "use specula_core::numerus::Unit;\ninclude!(\"lib.rs\");", "include! in a file"),
        ("include! of a file not read", other, "include!(\"zz_e4.inc\");", "include! of a file the scan does not read"),
        ("include! by a built name", other, "include!(concat!(\"zz\", \".rs\"));", "include! of a file the scan does not read"),
        ("include! through a macro", other, "macro_rules! inc { ($f:literal) => { std::include!($f) }; }", "include! of a file the scan does not read"),
        ("#[path] to a file not read", other, "#[path = \"imp.txt\"] mod imp;", "#[path] to a file"),
        ("#[path] in cfg_attr", other, "#[cfg_attr(test, path = \"imp.txt\")] mod imp;", "#[path] to a file"),
        ("#[path] out of the tree", other, "#[path = \"../../../../elsewhere/x.rs\"] mod x;", "#[path] to a file"),
        ("#[path] by an absolute name", other, "#[path = \"/elsewhere/x.rs\"] mod x;", "#[path] to a file"),
        ("#[path] in a nervus module", nervus, "#[path = \"lib.rs\"] mod again;", "#[path] in a nervus"),
        // Review 3 of the lane, defect 1. (a) A unicode escape longer than eight characters
        // (underscores are legal) threw the tokens off and hid what followed.
        ("a unicode escape with underscores", nervus, &format!("macro_rules! two {{ ($a:literal $b:literal) => {{}}; }} two!('\\u{{1_F_6_0_0}}'\"'\");\n{OPENLY}\n// \""), "public static"),
        // (b) `include!` and `#[path]` made from a macro's fragment, in any file.
        ("include! through a fragment", other, "macro_rules! inc { ($m:ident) => { $m!(\"zz_r3.inc\"); }; } inc!(include);", "macro invoked through a fragment"),
        ("include! through a fragment in a nervus module", nervus, "macro_rules! inc { ($m:ident) => { $m!(\"zz_r3.inc\"); }; } inc!(include);", "macro invoked through a fragment"),
        ("#[path] through a fragment", other, "macro_rules! pth { ($k:ident) => { #[$k = \"zz_r3p.inc\"] pub mod viapath; }; } pth!(path);", "attribute built from a macro fragment"),
        ("#[path] through a fragment in cfg_attr", other, "macro_rules! pth { ($k:ident) => { #[cfg_attr(all(), $k = \"zz_r3p.inc\")] pub mod viapath; }; } pth!(path);", "attribute built from a macro fragment"),
        ("#[$meta] outside its one allowed file", other, "macro_rules! m { ($(#[$meta:meta])* $i:item) => { $(#[$meta])* $i }; }", "attribute built from a macro fragment"),
        // (c) `#[path]` inside an inline module is read by rustc from the module's folder.
        ("#[path] in an inline module", other, "pub mod target { #[path = \"lib.rs\"] pub mod rogue; }", "inside an inline module"),
    ];
    let mut wrong = Vec::new();
    for (what, path, src, says) in refused {
        let problems = with(path, src);
        if !problems.iter().any(|p| p.contains(says)) {
            wrong.push(format!("{what}: not refused as `{says}`: {problems:?}"));
        }
    }
    // A comment, a doc comment, a block comment (nested) and strings that look like declarations.
    let ignored = [
        "// static FAKE: Instrument = Instrument::new(\"mesh.volume\", ..)  Instrument::new(",
        "/// `Instrument::new(` in a doc comment, and Instrument as Gauge",
        "/* static A: Instrument = Instrument::new(\"c.a\", Unit::M, \"\", \"\"); /* nested Instrument::new( */ pub static B: Instrument = Instrument::new(\"c.b\"); */",
        "const S: &str = \"static X: Instrument = Instrument::new(\\\"c.s\\\", ..)\";",
        "const R: &str = r#\"pub static Y: Instrument = Instrument::new(\"c.r\", ..)\"#;",
        "fn l<'a>(x: &'a str) -> char { let _ = b'\"'; '\"' }\nconst T: &str = \"Instrument::new(\";",
        "const Q: char = '\\''; const S: &str = \"pub static Z: Instrument = Instrument::new(\\\"c.z\\\", ..)\";",
        "fn f<'a>(x: &'a str) -> &'a str { 'outer: loop { break 'outer x; } }\nconst C: &core::ffi::CStr = cr#\"pub static Y: Instrument = Instrument::new(\"c.y\", ..)\"#;",
    ];
    for src in ignored {
        let problems = with(nervus, src);
        if !problems.is_empty() {
            wrong.push(format!("a comment or string read as code ({src}): {problems:?}"));
        }
    }
    // Outside a file that may hold instruments, a `.rs` file the walk reads may be compiled in
    // (it is scanned under its own path), and `include_str!` gives data, not code.
    for src in ["#[path = \"lib.rs\"] mod again;", "include!(\"mesh.rs\");", "#[cfg_attr(test, path = \"./nervus.rs\")] mod n;", "const D: &str = include_str!(\"zz.txt\");"] {
        let problems = with(other, src);
        if !problems.is_empty() {
            wrong.push(format!("an allowed form refused ({src}): {problems:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The walk skips only cargo's own target folders: a module named `target` is read (review 3 of
/// the lane, defect 1c).
#[test]
fn the_walk_reads_a_module_named_target() {
    let ws = Path::new(env!("CARGO_TARGET_TMPDIR")).join("calibratio-walk");
    let _ = std::fs::remove_dir_all(&ws);
    let write = |rel: &str| {
        let p = ws.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, "").unwrap();
    };
    for rel in ["Cargo.toml", "target/root.rs", "crates/a/Cargo.toml", "crates/a/target/built.rs", "crates/a/src/lib.rs", "crates/a/src/target/mod.rs", "crates/a/src/target/deeper/target/x.rs"] {
        write(rel);
    }
    let mut files = Vec::new();
    walk(&ws, &ws, &mut files);
    let read: Vec<&str> = files.iter().map(|(p, _)| p.as_str()).collect();
    let _ = std::fs::remove_dir_all(&ws);
    assert_eq!(read, ["crates/a/src/lib.rs", "crates/a/src/target/deeper/target/x.rs", "crates/a/src/target/mod.rs"]);
}

// ── 3. determinism ──────────────────────────────────────────────────────────────────────────

/// Platform maths: each differs between targets (libm, compiler-rt, or fused on one target and a
/// libm call on another: `mul_add` on this toolchain left a residual of 2^32 units where an
/// exact product's is 0, review 1, defect 7). `sqrt` is not here: IEEE 754 rounds it correctly
/// on every target, as `dmath` relies on.
const PLATFORM_MATHS: &[&str] = &[
    "mul_add", "powi", "powf", "ln", "log", "log2", "log10", "ln_1p", "exp", "exp2", "exp_m1", "sin", "cos", "tan", "sin_cos", "asin", "acos", "atan", "atan2", "hypot", "cbrt", "sinh",
    "cosh", "tanh", "asinh", "acosh", "atanh", "floor", "ceil", "round", "round_ties_even", "trunc", "fract",
];
const UNORDERED: &[&str] = &["HashMap", "HashSet", "RandomState"];

fn held_for_determinism(path: &str) -> bool {
    exempt(path) || in_nervus(path)
}

fn determinism(path: &str, src: &str) -> Vec<String> {
    let toks = tokens(src);
    let mut out = Vec::new();
    for (k, (t, line)) in toks.iter().enumerate() {
        let Tok::Ident(x) = t else { continue };
        if UNORDERED.contains(&x.as_str()) {
            out.push(format!("{path}:{line}: {x} (iteration order differs between runs)"));
        }
        // Called or not: `let g = f64::mul_add;` is the same maths (review 3 of the lane, 1d).
        if PLATFORM_MATHS.contains(&x.as_str()) && k >= 1 {
            let method = is_punct(toks.get(k - 1), '.');
            let pathed = k >= 2 && path_sep(&toks, k - 2);
            let through_dmath = pathed && k >= 3 && is_ident(toks.get(k - 3), "dmath");
            if (method || pathed) && !through_dmath {
                out.push(format!("{path}:{line}: {x}() is platform maths; use specula_core::dmath"));
            }
        }
    }
    out
}

#[test]
fn the_number_record_and_every_nervus_module_use_no_platform_maths() {
    let files = workspace_files();
    let held: Vec<_> = files.iter().filter(|(p, _)| held_for_determinism(p)).collect();
    assert!(held.iter().any(|(p, _)| p == "crates/specula-core/src/numerus.rs"), "the number record was not found");
    assert!(held.len() >= 3, "{:?}", held.iter().map(|(p, _)| p).collect::<Vec<_>>());
    let problems: Vec<String> = held.iter().flat_map(|(p, s)| determinism(p, s)).collect();
    assert!(problems.is_empty(), "{}", problems.join("\n"));
    // Seeded: the guard can fail, and reads tokens (a comment or string is not a call).
    let seeded = [
        ("fn f(a: f64, b: f64, c: f64) -> f64 { a.mul_add(b, c) }", true),
        ("fn f(a: f64) -> f64 { f64::powi(a, 2) }", true),
        ("fn f(a: f64) -> f64 { a.ln() }", true),
        ("fn f(a: f64) -> f64 { a.sin() + a.floor() }", true),
        ("use std::collections::HashMap;", true),
        ("fn f(a: f64) -> f64 { specula_core::dmath::sin_f64(a) + dmath::floor(a as f32) as f64 }", false),
        ("fn f(a: f64) -> f64 { a.sqrt() } // a.mul_add(b, c)\nconst S: &str = \"a.powi(2)\";", false),
        // Review 2 of the lane, defect 2b and 2c: a character's escape or a raw C string hid
        // what followed it from this guard as well.
        ("fn q(c: char) -> bool { matches!(c, '\\''|'\"') }\nfn f(a: f64) -> f64 { a.mul_add(2.0, 1.0) }", true),
        ("const S: &core::ffi::CStr = cr#\"a\"b\"#;\nfn f(a: f64) -> f64 { a.mul_add(2.0, 1.0) }", true),
        // Review 3 of the lane, defect 1d: the function taken as a value, not called.
        ("pub fn fused2(a: f64) -> f64 { let g = f64::mul_add; g(a, 2.0, 1.0) }", true),
    ];
    for (src, fails) in seeded {
        assert_eq!(!determinism("crates/x/src/nervus.rs", src).is_empty(), fails, "{src}");
    }
}
