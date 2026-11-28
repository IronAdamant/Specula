//! The table of built entries in docs/design/EFFECTUS.md is the crate's own: this test makes it
//! from the crate and holds the document's against it, so the document cannot go stale. When an
//! entry is added or changed, `cargo test -p specula-effectus --test doc_table -- --ignored`
//! writes it into the document again (between its two markers; nothing else is touched).

use specula_effectus::catalogue::arg_line;
use specula_effectus::table::DERIVED_BY_A_GAIN;
use specula_effectus::{aliases, entries, Entry, Unit};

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
    let mut out = String::from("| Family | Entry (aliases) | Kind | Its own args (unit default (range)) | Colour roles | Parts | Behaviour |\n|---|---|---|---|---|---|---|\n");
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
