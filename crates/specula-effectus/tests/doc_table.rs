//! The table of built entries in docs/design/EFFECTUS.md is the crate's own: this test makes it
//! from the crate and holds the document's against it, so the document cannot go stale. When an
//! entry is added or changed, `cargo test -p specula-effectus --test doc_table -- --ignored`
//! writes it into the document again (between its two markers; nothing else is touched).

use specula_effectus::catalogue::arg_line;
use specula_effectus::fontes::{self, Library};
use specula_effectus::table::DERIVED_BY_A_GAIN;
use specula_effectus::{aliases, args_of, entries, Entry, Source, Unit};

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
    let own: Vec<String> = e.args.iter().filter(|a| a.unit != Unit::Colour).map(|a| format!("`{}`", arg_line(a))).collect();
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

fn split(doc: &str) -> (&str, &str, &str) {
    let b = doc.find(BEGIN).expect("EFFECTUS.md has the table's first marker");
    let e = doc.find(END).expect("EFFECTUS.md has the table's last marker");
    (&doc[..b + BEGIN.len()], &doc[b + BEGIN.len()..e], &doc[e..])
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

/// Every citation of the table that does not resolve: each `Filed` source (an argument's means,
/// its default's and its range's), and each filed tag inside a `Calculated` one.
fn unresolved(lib: &Library) -> Vec<String> {
    let mut out = Vec::new();
    for e in entries() {
        for a in args_of(e) {
            for (what, s) in [("means", a.means), ("source", Some(a.source)), ("range_from", Some(a.range_from))] {
                match s {
                    Some(Source::Filed { file, section, row }) => {
                        if let Err(r) = fontes::resolve(lib, file, section, Some(row)) {
                            out.push(format!("{}.{} {what}: {r}", e.name, a.name));
                        }
                    }
                    Some(Source::Calculated(c)) => {
                        for t in fontes::tags_in(c) {
                            if let Err(r) = fontes::resolve_tag(lib, t) {
                                out.push(format!("{}.{} {what}: {r}", e.name, a.name));
                            }
                        }
                    }
                    _ => {}
                }
            }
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
    // At least one citation is checked (fire's radius means J11-4's Heskestad row).
    let filed = entries().iter().flat_map(|e| args_of(e)).filter(|a| matches!(a.means, Some(Source::Filed { .. }))).count();
    assert!(filed >= 1, "no argument cites a filed row");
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
    for (file, section, row, part) in [
        ("J11", "J11-4", Some("ignite from about 10 kW/m²"), "row"),
        ("J11", "J11-9", None, "section"),
        ("R8", "C3-1", None, "file"),
        ("J11", "J11-3", Some("Same, simplified"), "row"),
        ("J11", "J11-4", Some("0.2"), "row"),
    ] {
        let r = fontes::resolve(&lib, file, section, row).expect_err("refused");
        assert_eq!((r.file.as_str(), r.section.as_str(), r.part), (file, section, part), "{r}");
        assert_eq!(r.row, row.unwrap_or(""));
    }
    for t in ["J11-4", "R8-C5/C5-3", "R8-C3/C3-2"] {
        assert!(fontes::resolve_tag(&lib, t).is_ok(), "{t}");
    }
    assert!(fontes::resolve_tag(&lib, "J11-9").is_err());
}
