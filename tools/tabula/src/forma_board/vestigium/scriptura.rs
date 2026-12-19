//! The trace written as Rust data for `specula-model` (`homo/vestigium/truncus_data.rs`):
//! `tabula form-board --trace ... --emit-rust FILE` writes a sex's block of the file from the
//! run's own numbers, keeping the other sex's block as it stands; `--check-rust FILE` makes the
//! same file again and refuses any difference.
//!
//! What goes in is the references' alone (never ours, which changes with the generator): the
//! dense table of the trunk ([`super::densa`]), 96 stations by 144 angles, computed here and
//! printed to a fixed number of decimals, so that a second run writes the same bytes.

use super::densa::{Table, ANGLES, STATIONS};

/// How many decimals the fractions, `b`, `d` and `beta` are printed to, and `rho`.
pub const DECIMALS: usize = 6;
pub const RHO_DECIMALS: usize = 5;

/// The two sexes' blocks, in the file's order: the word of `--ours` and the static's name.
pub const SEXES: [(&str, &str); 2] = [("male", "MEN"), ("female", "WOMEN")];

/// The file a run writes into, by what it holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Kind {
    /// What the file holds, in words ("the trunk").
    pub what: &'static str,
}

fn n(v: f64) -> String {
    format!("{v:.DECIMALS$}")
}

/// The header every such file begins with (the same for both sexes).
pub fn header(kind: Kind, rules: &[&str]) -> String {
    let mut h = String::new();
    let mut line = |s: &str| {
        h.push_str(if s.is_empty() { "//!" } else { "//! " });
        h.push_str(s);
        h.push('\n');
    };
    line(&format!("{} as traced from reference bodies (FORM_MEND T.1, 2.2 the fit step 0): GENERATED, do not edit by hand.", capital(kind.what)));
    line("");
    line("Written by `tabula form-board --trace ... --emit-rust FILE` (tools/tabula, `forma_board/vestigium/scriptura.rs`),");
    line("one sex's block a run, from the run's own numbers: the command of each block is above it, with each");
    line("reference by its file's name and its credit. `tabula form-board --trace ... --check-rust FILE` traces again");
    line("and exits non-zero on any difference. The gate cannot run that check: the references are not in the");
    line("repository.");
    line("");
    line("Source: MakeHuman (MPFB) body, CC0 1.0 (Creative Commons CC0 1.0 Universal; the licence file");
    line("`LICENSE-MPFB-ASSETS-CC0.md` lies beside the rest-pose bodies in the reference library, and");
    line("`LICENCES/CC0-1.0-MPFB-LICENSE.ASSETS.md` beside the posed ones, the arms 35 degrees out, which are read here).");
    line("The bodies were made with MPFB from the MakeHuman system assets, whose author is the MakeHuman Team, and posed");
    line("by their own rig.");
    line("");
    line(&format!("Each table: {STATIONS} stations, evenly from the crotch (f = 0) to the armpit (f = 1), by {ANGLES} angles (every"));
    line(&format!("{} degrees from the front, turning toward the body's left). rho: the loop of the trunk normalised by its own", 360.0 / ANGLES as f64));
    line("box, the distance from the box's middle along the ray (1 on an ellipse), its two halves averaged; b, d: the");
    line("box's half-breadth and half-depth, shares of stature; beta: the share of the depth behind the body's axis");
    line("(ankles to head). seat_f, waist_f: the table's landmarks, fractions of crotch to armpit. The men's table is the");
    line("mean of the reference men, each cut at the table's stations by plain fractions of his own way from crotch to");
    line("armpit, the mean loop normalised by its own box again, its seat and waist found on the mean table itself by");
    line("the rules below; the women's is the first reference's own. An end station with no clean loop within half a");
    line("station's spacing inward takes the next station's numbers and is flagged (each block says which).");
    line(&format!("Printed to {DECIMALS} decimals, rho to {RHO_DECIMALS}."));
    line("");
    for r in rules {
        line(&format!("Anchor rule: {r}"));
    }
    h.push_str("#![allow(clippy::approx_constant, clippy::excessive_precision, reason = \"traced numbers, which may by chance read like a constant\")]\n\n");
    h.push_str("use super::{Station, Table};\n");
    h
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or_else(String::new, |f| f.to_uppercase().collect::<String>() + c.as_str())
}

fn begin(sex: &str) -> String {
    format!("// BEGIN {sex}\n")
}

fn end(sex: &str) -> String {
    format!("// END {sex}\n")
}

/// The block of a sex not traced yet.
fn untraced(sex: &str, name: &str) -> String {
    format!("{}// not traced yet: `tabula form-board --trace --ours {sex} ... --emit-rust FILE` writes it\npub static {name}: Table = Table::UNTRACED;\n{}", begin(sex), end(sex))
}

/// A sex's block: `lines` (the command, the references with their credits, their anchors, how
/// the table was made) as comments, then the static.
pub fn block(sex: &str, lines: &[String], t: &Table) -> Result<String, String> {
    let name = SEXES.iter().find(|s| s.0 == sex).ok_or_else(|| format!("--emit-rust writes a block for male or female, not {sex:?}"))?.1;
    if t.stations.len() != STATIONS || t.stations.iter().any(|s| s.rho.len() != ANGLES) {
        return Err(format!("the table is not {STATIONS} stations of {ANGLES} angles"));
    }
    let mut all = [t.seat_f, t.waist_f].into_iter().chain(t.stations.iter().flat_map(|s| [s.b, s.d, s.beta].into_iter().chain(s.rho.iter().copied())));
    if all.any(|v| !v.is_finite()) {
        return Err("the table holds a number that is not finite".to_owned());
    }
    let mut out = begin(sex);
    for l in lines {
        out.push_str(&format!("// {l}\n"));
    }
    out.push_str(&format!("pub static {name}: Table = Table {{\n    seat_f: {},\n    waist_f: {},\n    stations: [\n", n(t.seat_f), n(t.waist_f)));
    for s in &t.stations {
        let rho = s.rho.iter().map(|r| format!("{r:.RHO_DECIMALS$}")).collect::<Vec<_>>().join(", ");
        out.push_str(&format!("        Station {{ b: {}, d: {}, beta: {}, rho: [{rho}] }},\n", n(s.b), n(s.d), n(s.beta)));
    }
    out.push_str("    ],\n};\n");
    out.push_str(&end(sex));
    Ok(out)
}

/// The block of `sex` in a file's text, if it has one.
fn block_in<'a>(text: &'a str, sex: &str) -> Option<&'a str> {
    let (b, e) = (begin(sex), end(sex));
    let from = text.find(&b)?;
    let to = text[from..].find(&e)? + from + e.len();
    Some(&text[from..to])
}

/// The whole file with `sex`'s block new and the other's as `existing` has it (or not traced yet).
pub fn file(kind: Kind, rules: &[&str], sex: &str, new_block: &str, existing: Option<&str>) -> String {
    let mut out = header(kind, rules);
    for (s, name) in SEXES {
        out.push('\n');
        if s == sex {
            out.push_str(new_block);
        } else {
            match existing.and_then(|t| block_in(t, s)) {
                Some(b) => out.push_str(b),
                None => out.push_str(&untraced(s, name)),
            }
        }
    }
    out
}

/// The first line where two texts differ (1-based), with both lines, or `None` when equal.
pub fn first_difference(a: &str, b: &str) -> Option<(usize, String, String)> {
    if a == b {
        return None;
    }
    let (mut la, mut lb) = (a.lines(), b.lines());
    let mut i = 0;
    loop {
        i += 1;
        match (la.next(), lb.next()) {
            (Some(x), Some(y)) if x == y => continue,
            (None, None) => return Some((i, "(the same lines; the ends of lines differ)".to_owned(), String::new())),
            (x, y) => return Some((i, x.unwrap_or("(end of file)").to_owned(), y.unwrap_or("(end of file)").to_owned())),
        }
    }
}
