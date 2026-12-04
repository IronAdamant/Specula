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
//!    instruments of their own. Comments and string literals are skipped, so neither a comment nor
//!    a fixture can pass for code.
//! 3. The determinism guard: the number record and every `nervus` module call no platform maths
//!    (`mul_add`, `powi`, `powf`, logarithms, exponentials, trigonometry, rounding) except through
//!    `dmath::`, and name no `HashMap`, `HashSet` or `RandomState`.
//!
//! What the scan cannot see: what a macro expands to when the macro is defined outside the
//! scanned folders or is a procedural macro (`include!` of a file elsewhere, a derive), code
//! outside `crates/`, `games/` and `tools/`, an instrument copied by `unsafe` (`ptr::read`,
//! `transmute`), and a private function of a `nervus` module that mints readings for any number
//! it is given and is made public (the statics are private; what a crate does with them inside
//! is its review's to read). A file is held only if it names `numerus` (so the musical
//! instrument of `specula-audio` is not read as this one); every route to the number record's
//! type goes through that name, since an alias of it (`as`) and a glob import of it are refused.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use specula_core::numerus::Calibrated;

/// Every crate's list. A crate that declares an instrument adds its list here (the scan fails
/// until it does: its names are declared and not listed).
fn lists() -> Vec<(&'static str, &'static [Calibrated])> {
    vec![("specula-corpus", specula_corpus::nervus::calibrated()), ("specula-model", specula_model::nervus::calibrated())]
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

/// Rust source as tokens with their lines: comments (nested), whitespace, strings (plain, byte,
/// C and raw, any number of `#`), characters and lifetimes told apart.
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
    // A raw string from the `r` at `i` (`r#*"…"#*`); None if it is not one.
    let raw = |i: usize, line: &mut usize| -> Option<(String, usize)> {
        let mut j = i + 1;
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
        } else if (ch == 'b' || ch == 'c') && at(i + 1) == '"' {
            let l = line;
            let (s, j) = quoted(i + 1, &mut line);
            out.push((Tok::Str(s), l));
            i = j;
        } else if ch == 'b' && at(i + 1) == 'r' && (at(i + 2) == '"' || at(i + 2) == '#') && raw(i + 1, &mut 0).is_some() {
            let l = line;
            let (s, j) = raw(i + 1, &mut line).unwrap_or_default();
            out.push((Tok::Str(s), l));
            i = j;
        } else if ch == 'r' && (at(i + 1) == '"' || (at(i + 1) == '#' && !ident_start(at(i + 2)))) && raw(i, &mut 0).is_some() {
            let l = line;
            let (s, j) = raw(i, &mut line).unwrap_or_default();
            out.push((Tok::Str(s), l));
            i = j;
        } else if ch == 'b' && at(i + 1) == '\'' {
            // A byte: b'x' or b'\n'.
            i += 2;
            if at(i) == '\\' {
                i += 1;
            }
            i += 1;
            while i < n && c[i] != '\'' {
                i += 1;
            }
            out.push((Tok::Other, line));
            i += 1;
        } else if ch == '\'' {
            if at(i + 1) == '\\' {
                // A character with an escape: up to the closing quote.
                i += 2;
                while i < n && c[i] != '\'' {
                    i += 1;
                }
                i += 1;
            } else if at(i + 2) == '\'' {
                i += 3;
            } else {
                // A lifetime or a label.
                i += 1;
                while i < n && ident_char(c[i]) {
                    i += 1;
                }
            }
            out.push((Tok::Other, line));
        } else if ch == 'r' && at(i + 1) == '#' && ident_start(at(i + 2)) {
            // A raw identifier names the same item as the plain one.
            let s = i + 2;
            i = s;
            while i < n && ident_char(c[i]) {
                i += 1;
            }
            out.push((Tok::Ident(c[s..i].iter().collect()), line));
        } else if ident_start(ch) {
            let s = i;
            while i < n && ident_char(c[i]) {
                i += 1;
            }
            out.push((Tok::Ident(c[s..i].iter().collect()), line));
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

fn scan_file(path: &str, src: &str, out: &mut Scan) {
    let toks = tokens(src);
    if exempt(path) || !toks.iter().any(|(t, _)| matches!(t, Tok::Ident(x) if x == "numerus")) {
        return;
    }
    let nervus = in_nervus(path);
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

/// The scan's judgement over a set of files: refusals, duplicate names, and names declared and
/// listed held together.
fn judge(files: &[(String, String)], listed: &[&str]) -> Vec<String> {
    let mut scan = Scan::default();
    for (path, src) in files {
        scan_file(path, src, &mut scan);
    }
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
            if name != "target" && !name.starts_with('.') {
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
    let mut scan = Scan::default();
    for (path, src) in &files {
        scan_file(path, src, &mut scan);
    }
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
    ];
    for src in ignored {
        let problems = with(nervus, src);
        if !problems.is_empty() {
            wrong.push(format!("a comment or string read as code ({src}): {problems:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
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
        if PLATFORM_MATHS.contains(&x.as_str()) && is_punct(toks.get(k + 1), '(') && k >= 1 {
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
    ];
    for (src, fails) in seeded {
        assert_eq!(!determinism("crates/x/src/nervus.rs", src).is_empty(), fails, "{src}");
    }
}
