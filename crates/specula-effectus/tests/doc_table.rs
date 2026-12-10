//! The table of built entries in docs/design/EFFECTUS.md is the crate's own: this test makes it
//! from the crate and holds the document's against it, so the document cannot go stale. When an
//! entry is added or changed, `cargo test -p specula-effectus --test doc_table -- --ignored
//! --exact <writer>` writes it into the document again (between its two markers; nothing else is
//! touched). Run the writers one at a time: run in one call, they read and write the one file at
//! once, and one's table is lost.

use specula_effectus::catalogue::arg_line;
use specula_effectus::fontes::{self, Library};
use specula_effectus::table::{own_args, Default as ArgDefault, DERIVED_BY_A_GAIN};
use specula_effectus::{aliases, args_of, entries, Arg, Constant, Entry, Source, Unit};

const BEGIN: &str = "<!-- effectus-table: begin -->";
const END: &str = "<!-- effectus-table: end -->";

fn document() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/design/EFFECTUS.md")
}

fn row(e: &Entry) -> String {
    let al: Vec<String> = aliases()
        .iter()
        .filter(|a| a.of == e.name)
        .map(|a| if a.sets.is_empty() { format!("`{}`", a.name) } else { format!("`{}` ({})", a.name, a.sets.iter().map(|(k, v)| format!("{k} {v}")).collect::<Vec<_>>().join(", ")) })
        .collect();
    let own: Vec<String> = own_args(e).filter(|a| a.unit != Unit::Colour).map(|a| format!("`{}`", arg_line(a))).collect();
    let roles: Vec<String> = e
        .roles
        .iter()
        .map(|r| match DERIVED_BY_A_GAIN.iter().find(|d| (d.0, d.1) == (e.name, r.name)) {
            Some(d) => format!("`{}` {} (also {} × {})", r.name, r.default, d.2, d.3),
            None => format!("`{}` {}", r.name, r.default),
        })
        .collect();
    format!(
        "| {} | `{}`{} | {} | {} | {} | {} | {} |\n",
        e.family,
        e.name,
        if al.is_empty() { String::new() } else { format!(" ({})", al.join(", ")) },
        e.kind.name(),
        if own.is_empty() { "none".into() } else { own.join(", ") },
        roles.join(", "),
        e.parts.letters(),
        e.behaviour.map_or("none".to_string(), |b| format!("{} (`{}`)", b.name, b.arg)),
    )
}

fn table() -> String {
    let mut out = String::from("| Family | Entry (aliases) | Kind | Its own args (unit default (range) nature source) | Colour roles | Parts | Behaviour |\n|---|---|---|---|---|---|---|\n");
    for e in entries() {
        out.push_str(&row(e));
    }
    out
}

/// Where `marker` is in the document: a line that is the marker alone, exactly once (a second
/// marked table would be read by nobody and could say anything; the marker quoted inside a line of
/// prose is no marker).
fn once(doc: &str, marker: &str) -> usize {
    let mut at = Vec::new();
    let mut offset = 0;
    for (n, line) in doc.split_inclusive('\n').enumerate() {
        if line.trim() == marker {
            at.push((n + 1, offset + line.find(marker).unwrap_or(0)));
        }
        offset += line.len();
    }
    match at.as_slice() {
        [] => panic!("EFFECTUS.md has no marker {marker} on a line of its own: it must have it once"),
        [(_, one)] => *one,
        many => {
            let lines: Vec<String> = many.iter().map(|(n, _)| n.to_string()).collect();
            panic!("EFFECTUS.md has the marker {marker} {} times, at lines {}: it must have it once", many.len(), lines.join(", "))
        }
    }
}

fn split(doc: &str) -> (&str, &str, &str) {
    split_at(doc, BEGIN, END)
}

#[test]
fn the_documents_table_of_built_entries_is_the_crates() {
    let doc = std::fs::read_to_string(document()).expect("docs/design/EFFECTUS.md").replace("\r\n", "\n");
    let (_, between, _) = split(&doc);
    let want = table();
    if between.trim() != want.trim() {
        let first = between.trim().lines().zip(want.trim().lines()).find(|(a, b)| a != b);
        panic!("docs/design/EFFECTUS.md's table of built entries is not the crate's (first difference: {first:?}): write it again with `cargo test -p specula-effectus --test doc_table -- --ignored`");
    }
}

#[test]
#[ignore = "writes the table into docs/design/EFFECTUS.md (run when an entry is added or changed)"]
fn write_the_table() {
    let path = document();
    let doc = std::fs::read_to_string(&path).expect("docs/design/EFFECTUS.md").replace("\r\n", "\n");
    let (head, _, tail) = split(&doc);
    std::fs::write(&path, format!("{head}\n{}\n{tail}", table().trim())).expect("written");
}

// ---------------------------------------------------------------------------------------------
// Fire's numbers (EFFECTUS.md 2.1; build item D's tests 1 and 3): every argument `args_of` gives
// fire, with its unit, default, range, nature, what it means and where its default and range come
// from, made from the crate and held against the document between its own two markers.

const FIRE_BEGIN: &str = "<!-- effectus-numbers: fire begin -->";
const FIRE_END: &str = "<!-- effectus-numbers: fire end -->";

/// A table cell's text: a `|` would end the cell, so it is escaped.
fn cell(s: &str) -> String {
    s.replace('|', "\\|")
}

fn numbers_row(a: &Arg) -> String {
    let default = match a.default {
        ArgDefault::Num(d) => format!("{d}"),
        ArgDefault::Bool(b) => b.to_string(),
        ArgDefault::Colour(c) => c.to_string(),
        ArgDefault::None => "none".to_string(),
    };
    // As `arg_line` prints them: a boolean and a colour have no numeric range (their range is the
    // format's, said in the last column). A narrowed range follows the static one, and its source
    // follows the range's (EFFECTUS.md 1(e), 1(g)).
    let when = |n: &specula_effectus::Narrowed| if n.when { n.by.to_string() } else { format!("{} is false", n.by) };
    let range = match (a.unit, a.narrowed) {
        (Unit::Bool | Unit::Colour, _) => String::new(),
        (_, None) => format!("{}..{}", a.min, a.max),
        (_, Some(n)) => format!("{}..{}; {}..{} when {}", a.min, a.max, n.min, n.max, when(&n)),
    };
    let range_from = match a.narrowed {
        None => cell(&a.range_from.words()),
        Some(n) => format!("{}; when {}: {}", cell(&a.range_from.words()), when(&n), cell(&n.source.words())),
    };
    format!(
        "| `{}` | {} | {} | {} | {} | {} | {} | {} |\n",
        a.name,
        a.unit.name(),
        default,
        range,
        a.nature.name(),
        a.means.map_or(String::new(), |m| cell(&m.words())),
        cell(&a.source.words()),
        range_from,
    )
}

fn fire_numbers() -> String {
    let fire = entries().iter().find(|e| e.name == "fire").expect("the table has fire");
    let mut out = String::from("| Argument | Unit | Default | Range | Nature | Means (physical only) | Source of the default | Source of the range |\n|---|---|---|---|---|---|---|---|\n");
    for a in args_of(fire) {
        out.push_str(&numbers_row(&a));
    }
    out
}

fn split_at<'a>(doc: &'a str, begin: &str, end: &str) -> (&'a str, &'a str, &'a str) {
    let b = once(doc, begin);
    let e = once(doc, end);
    assert!(b < e, "EFFECTUS.md's marker {begin} comes before {end}");
    (&doc[..b + begin.len()], &doc[b + begin.len()..e], &doc[e..])
}

/// The first line where the document's table and the crate's differ, by its number in the table
/// (1 is the header), or `None` when they are the same.
fn first_difference(doc: &str, crate_: &str) -> Option<String> {
    let d: Vec<&str> = doc.trim().lines().collect();
    let c: Vec<&str> = crate_.trim().lines().collect();
    for i in 0..d.len().max(c.len()) {
        match (d.get(i), c.get(i)) {
            (Some(x), Some(y)) if x == y => {}
            (x, y) => return Some(format!("line {} of the table: the document has {:?}, the crate {:?}", i + 1, x, y)),
        }
    }
    None
}

/// D's tests 1 and 3: the document's table of fire's numbers is the crate's, row for row and
/// whole (an argument's default changed in code only fails it, and so does a row deleted from
/// the document).
#[test]
fn the_documents_table_of_fires_numbers_is_the_crates() {
    let doc = std::fs::read_to_string(document()).expect("docs/design/EFFECTUS.md").replace("\r\n", "\n");
    let (_, between, _) = split_at(&doc, FIRE_BEGIN, FIRE_END);
    if let Some(diff) = first_difference(between, &fire_numbers()) {
        panic!("docs/design/EFFECTUS.md's table of fire's numbers (2.1) is not the crate's ({diff}): write it again with `cargo test -p specula-effectus --test doc_table -- --ignored`");
    }
}

/// Each marker is held to one: none and two are refused, each with its message (review
/// rev-fxnum/3's seed R7 appended a second marked table that nothing read).
#[test]
fn each_marker_is_in_the_document_once() {
    let doc = std::fs::read_to_string(document()).expect("docs/design/EFFECTUS.md").replace("\r\n", "\n");
    for m in [BEGIN, END, FIRE_BEGIN, FIRE_END, CONSTANTS_BEGIN, CONSTANTS_END] {
        once(&doc, m);
    }
    let twice = format!("{doc}\n{FIRE_BEGIN}\n| `radius` | m | 9 |\n{FIRE_END}\n");
    let said = std::panic::catch_unwind(|| once(&twice, FIRE_BEGIN)).expect_err("a second marker is refused");
    let said = said.downcast_ref::<String>().cloned().unwrap_or_default();
    assert!(said.contains("2 times") && said.contains("must have it once"), "{said}");
    let none = std::panic::catch_unwind(|| once("no markers", FIRE_END)).expect_err("a missing marker is refused");
    let none = none.downcast_ref::<String>().cloned().unwrap_or_default();
    assert!(none.contains("has no marker"), "{none}");
}

#[test]
#[ignore = "writes fire's numbers into docs/design/EFFECTUS.md 2.1 (run when an argument of fire changes)"]
fn write_fires_numbers() {
    let path = document();
    let doc = std::fs::read_to_string(&path).expect("docs/design/EFFECTUS.md").replace("\r\n", "\n");
    let (head, _, tail) = split_at(&doc, FIRE_BEGIN, FIRE_END);
    std::fs::write(&path, format!("{head}\n{}\n{tail}", fire_numbers().trim())).expect("written");
}

// ---------------------------------------------------------------------------------------------
// Fire's named constants and its owed rows (EFFECTUS.md 2.4; build item B's part of D's generated
// table): every constant with its values, unit, law and source, then every owed row, made from
// the crate and held against the document between their own two markers.

const CONSTANTS_BEGIN: &str = "<!-- effectus-numbers: fire constants begin -->";
const CONSTANTS_END: &str = "<!-- effectus-numbers: fire constants end -->";

fn constant_row(c: &Constant) -> String {
    let values: Vec<String> = c.values.iter().map(|v| format!("{v}")).collect();
    format!("| `{}` | {} | {} | {} | {} |\n", c.name, values.join(", "), c.unit.name(), cell(c.times), cell(&c.source.words()))
}

fn fire_constants() -> String {
    let fire = entries().iter().find(|e| e.name == "fire").expect("the table has fire");
    const HEAD: &str = "| Name | Values | Unit | Times | Source |\n|---|---|---|---|---|\n";
    let mut out = String::from(HEAD);
    let mut heat = false;
    for c in fire.constants {
        if !heat && c.name.starts_with("heat.") {
            heat = true;
            out.push_str("\nThe cooling model's own (`heat.rs`), listed under fire, the entry it was first named for; `explosion`, `sparks`, the old built-ins and the flash rule's hold of every entry read them too:\n\n");
            out.push_str(HEAD);
        }
        out.push_str(&constant_row(c));
    }
    out.push_str("\nOwed (1(b): a number nobody has worked out; no composer reads it):\n\n| Name | Unit | What | By | Replaces |\n|---|---|---|---|---|\n");
    for o in fire.owed {
        out.push_str(&format!("| `{}` | {} | {} | {} | {} |\n", o.name, o.unit.name(), cell(o.what), o.by, o.replaces.map_or("none".to_string(), |r| format!("`{r}`"))));
    }
    out
}

/// B's part of D's tests 1 and 3: the document's table of fire's constants and owed rows (2.4) is
/// the crate's, row for row and whole (a constant's value changed in code only fails it, and so
/// does a row deleted from the document).
#[test]
fn the_documents_table_of_fires_constants_is_the_crates() {
    let doc = std::fs::read_to_string(document()).expect("docs/design/EFFECTUS.md").replace("\r\n", "\n");
    let (_, between, _) = split_at(&doc, CONSTANTS_BEGIN, CONSTANTS_END);
    if let Some(diff) = first_difference(between, &fire_constants()) {
        panic!("docs/design/EFFECTUS.md's table of fire's constants (2.4) is not the crate's ({diff}): write it again with `cargo test -p specula-effectus --test doc_table -- --ignored --exact write_fires_constants`");
    }
}

#[test]
#[ignore = "writes fire's constants and owed rows into docs/design/EFFECTUS.md 2.4 (run when a constant of fire changes; one writer at a time, with --exact)"]
fn write_fires_constants() {
    let path = document();
    let doc = std::fs::read_to_string(&path).expect("docs/design/EFFECTUS.md").replace("\r\n", "\n");
    let (head, _, tail) = split_at(&doc, CONSTANTS_BEGIN, CONSTANTS_END);
    std::fs::write(&path, format!("{head}\n{}\n{tail}", fire_constants().trim())).expect("written");
}

// ---------------------------------------------------------------------------------------------
// Filed ids checked (EFFECTUS.md, "Each number's source", build item D's test 2).

fn library_dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/research/library")
}

/// The research library's file names, sorted.
fn library_names() -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(library_dir()).expect("docs/research/library").filter_map(|d| d.ok()?.file_name().into_string().ok()).collect();
    out.sort();
    out
}

fn read_library(name: &str) -> Option<String> {
    std::fs::read_to_string(library_dir().join(name)).ok()
}

/// Every source the table cites, by what cites it: each argument's means, default's, range's and
/// narrowed range's source, and each constant's (build item B).
fn cited_sources() -> Vec<(String, Source)> {
    let mut out = Vec::new();
    for e in entries() {
        for a in args_of(e) {
            for (what, s) in [("means", a.means), ("source", Some(a.source)), ("range_from", Some(a.range_from)), ("narrowed", a.narrowed.map(|n| n.source))] {
                if let Some(s) = s {
                    out.push((format!("{}.{} {what}", e.name, a.name), s));
                }
            }
        }
        for c in e.constants {
            out.push((format!("{} (a constant of {}) source", c.name, e.name), c.source));
        }
    }
    out
}

/// Every citation of the table that does not resolve: each `Filed` source (an argument's means,
/// its default's and its range's, and a constant's), and each filed tag inside a `Calculated` one;
/// a constant's `Calculated` with no filed tag is named too (1(a): a calculation holds at least one).
fn unresolved(lib: &Library) -> Vec<String> {
    let mut out = Vec::new();
    for (who, s) in cited_sources() {
        match s {
            Source::Filed { file, section, row } => {
                if let Err(r) = fontes::resolve(lib, file, section, Some(row)) {
                    out.push(format!("{who}: {r}"));
                }
            }
            Source::Calculated(c) => {
                let tags = fontes::tags_in(c);
                if tags.is_empty() && who.contains("(a constant of") {
                    out.push(format!("{who}: a calculation with no filed tag: {c}"));
                }
                for t in tags {
                    if let Err(r) = fontes::resolve_tag(lib, t) {
                        out.push(format!("{who}: {r}"));
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// D's test 2: every filed citation of the table holds the grammar of 1(a) against the files.
#[test]
fn every_filed_source_resolves_to_one_files_section_and_row() {
    let names = library_names();
    let read = |n: &str| read_library(n);
    let lib = Library { names: &names, read: &read };
    let bad = unresolved(&lib);
    assert!(bad.is_empty(), "{}", bad.join("\n"));
    // At least one citation is checked (fire's radius means D / 2, calculated from J11-4's
    // Heskestad row: a `Calculated` whose filed tag is resolved above).
    let cited = entries()
        .iter()
        .flat_map(args_of)
        .flat_map(|a| [a.means, Some(a.source), Some(a.range_from)])
        .filter(|s| match s {
            Some(Source::Filed { .. }) => true,
            Some(Source::Calculated(c)) => !fontes::tags_in(c).is_empty(),
            _ => false,
        })
        .count();
    assert!(cited >= 1, "no argument cites a filed row or calculates from a filed tag");
    // And fire's constants' citations are among those read (R8-C3/C3-1's puffing, R8-C5's two
    // rows, and the tags J11-4 and J12-2 in two calculations).
    let constants = cited_sources().into_iter().filter(|(who, s)| who.contains("(a constant of") && matches!(s, Source::Filed { .. } | Source::Calculated(_))).count();
    assert!(constants >= 5, "fire's constants cite {constants} filed rows or calculations, not the five 2.4 gives");
}

/// The rows 1(a) cites resolve against the files, and the citations D(2) names are refused at the
/// part that fails.
#[test]
fn the_grammars_rows_resolve_and_its_refusals_name_the_part() {
    let names = library_names();
    let read = |n: &str| read_library(n);
    let lib = Library { names: &names, read: &read };
    for (file, section, row) in [
        ("J11", "J11-4", "Heskestad mean flame height"),
        ("J11", "J11-4", "Same, simplified"),
        ("R8-C3", "C3-1", "Table C3-1a"),
        ("R8-C5", "C5-3", "L = 0.2126 R + 0.7152 G + 0.0722 B"),
        ("R8-C5", "C5-2", "Note 3"),
    ] {
        let r = fontes::resolve(&lib, file, section, Some(row));
        assert!(r.is_ok(), "{file} {section} '{row}': {:?}", r.err());
    }
    let ok = fontes::resolve(&lib, "J11", "J11-4", Some("Same, simplified")).unwrap();
    assert_eq!((ok.file_name.as_str(), ok.verify_name.as_str()), ("J11-fireballs-and-flames.md", "J11-fireballs-and-flames.md.verify.md"));
    assert!(ok.title.starts_with("J11: Fireballs, flames"), "{}", ok.title);
    // `R8` is refused at `file` on this branch, where no file of the library has that id, and at
    // `verify` on the working line, whose `R8-blocked-downloads-ALTERNATIVES.md` has the id `R8`
    // and no verify file beside it (EFFECTUS.md D(2)): either part is the refusal the seed wants.
    let r8: &[&str] = &["file", "verify"];
    for (file, section, row, parts) in [
        ("J11", "J11-4", Some("ignite from about 10 kW/m²"), &["row"][..]),
        ("J11", "J11-9", None, &["section"][..]),
        ("R8", "C3-1", None, r8),
        ("J11", "J11-3", Some("Same, simplified"), &["row"][..]),
        ("J11", "J11-4", Some("0.2"), &["row"][..]),
    ] {
        let r = fontes::resolve(&lib, file, section, row).expect_err("refused");
        assert_eq!((r.file.as_str(), r.section.as_str()), (file, section), "{r}");
        assert!(parts.contains(&r.part), "{file} / {section}: refused at {}, not one of {parts:?}: {r}", r.part);
        assert_eq!(r.row, row.unwrap_or(""));
    }
    // A row too short to cite is refused by its length, through `resolve`, even where it opens a
    // head: `Note` opens C5-2's `Note 3 (new in WCAG 2.2, ...)`.
    let short = fontes::resolve(&lib, "R8-C5", "C5-2", Some("Note")).expect_err("a one-word row is refused");
    assert_eq!(short.part, "row", "{short}");
    assert!(short.message.contains(&format!("at least {} words and {} characters", fontes::ROW_MIN_WORDS, fontes::ROW_MIN_CHARS)), "the refusal names the length: {short}");
    for t in ["J11-4", "R8-C5/C5-3", "R8-C3/C3-2"] {
        assert!(fontes::resolve_tag(&lib, t).is_ok(), "{t}");
    }
    assert!(fontes::resolve_tag(&lib, "J11-9").is_err());
}

/// The citations of review rev-fxnum/3's probe, each accepted or refused as the grammar of 1(a)
/// now says: a file's title and a heading that is no id are no sections, and a row that opens two
/// heads is refused naming both. A refusal whose part depends on which files the library holds
/// (this branch's or the working line's) accepts any part.
#[test]
fn the_reviews_probe_is_answered_as_the_grammar_says() {
    let names = library_names();
    let read = |n: &str| read_library(n);
    let lib = Library { names: &names, read: &read };
    const ANY: &[&str] = &["file", "verify", "section", "row"];
    // (file, section, row, the parts it may be refused at: None when it is accepted).
    type Case<'a> = (&'a str, &'a str, Option<&'a str>, Option<&'a [&'a str]>);
    let cases: &[Case] = &[
        ("J11", "C3-1", Some("Table C3-1a"), Some(&["section"])),
        ("R8-C", "C3-1", None, Some(&["file"])),
        ("R7-2", "Q1", None, Some(&["file"])),
        ("J1", "J11-4", Some("Same, simplified"), Some(ANY)),
        ("R8-C3", "R8-C3", Some("Cetegen-Ahmed 1.5/√D"), Some(&["section"])),
        ("J11", "J11", None, Some(&["section"])),
        ("R8-C3", "Sources", None, Some(&["section"])),
        ("R8-C5", "Sources", None, Some(&["section"])),
        ("R8-C5", "C5-2", Some("General flash"), Some(&["row"])),
        ("J11", "J11-4", Some("1 MW pool"), None),
        ("R8-C5", "C5-3", Some("L = 0.2126"), None),
        ("R8-C5", "C5-3", Some("**(mine)** The Y row"), None),
        ("R8-C5", "C5-3", Some("(mine) The Y row"), Some(&["row"])),
        ("J11", "J11-4", Some("Correlation"), Some(&["row"])),
        ("R8-C3", "C3-1", Some("D (m)"), Some(&["row"])),
        ("R8-C3", "C3-1", Some("The coefficient 1.5"), None),
        ("J11", "", None, Some(&["section"])),
        ("j11", "J11-4", None, Some(&["file"])),
        ("J11", "J11-4", Some("Heskestad mean flame"), None),
        ("J11", "J11-4", Some("Heskestad mean flame height | L"), Some(&["row"])),
        ("R7-3", "R7-3-1", None, Some(ANY)),
        ("R7", "x", None, Some(ANY)),
        ("R7-CHECK", "x", None, Some(ANY)),
        ("R10-A", "x", None, Some(ANY)),
    ];
    for &(file, section, row, refused) in cases {
        let r = fontes::resolve(&lib, file, section, row);
        match (refused, r) {
            (None, Ok(_)) => {}
            (None, Err(e)) => panic!("{file} / {section} / {row:?} should be accepted: {e}"),
            (Some(parts), Err(e)) => assert!(parts.contains(&e.part), "{file} / {section} / {row:?}: refused at {}, not one of {parts:?}: {e}", e.part),
            (Some(_), Ok(ok)) => panic!("{file} / {section} / {row:?} should be refused, and resolved to {}", ok.file_name),
        }
    }
    // The row that opens two heads names both.
    let two = fontes::resolve(&lib, "R8-C5", "C5-2", Some("General flash")).unwrap_err();
    assert_eq!(two.heads, ["General flash and red flash thresholds:", "General flash:"], "{two}");
}
