//! The trace written as Rust data for `specula-model` (`homo/vestigium/*_data.rs`):
//! `tabula form-board --trace ... --emit-rust FILE` writes a sex's block of the file from the
//! run's own numbers, keeping the other sex's block as it stands; `--check-rust FILE` makes the
//! same file again and refuses any difference.
//!
//! What goes in is the references' alone (never ours, which changes with the generator): each
//! reference's stations and their mean, member by member, computed here and printed to six
//! decimals, so that a second run writes the same bytes.

use super::{Compared, Member, Trace, ORDER};

/// How many decimals every number is printed to.
pub const DECIMALS: usize = 6;

/// The two sexes' blocks, in the file's order: the word of `--ours` and the constant's name.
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

fn list(v: &[f64]) -> String {
    format!("[{}]", v.iter().map(|x| n(*x)).collect::<Vec<_>>().join(", "))
}

/// The header every such file begins with (the same for both sexes).
pub fn header(kind: Kind, rules: &[&str]) -> String {
    let mut h = String::new();
    let mut line = |s: &str| {
        h.push_str(if s.is_empty() { "//!" } else { "//! " });
        h.push_str(s);
        h.push('\n');
    };
    line(&format!("{} as traced from reference bodies (FORM_MEND T.1): GENERATED, do not edit by hand.", capital(kind.what)));
    line("");
    line("Written by `tabula form-board --trace ... --emit-rust FILE` (tools/tabula, `forma_board/vestigium/scriptura.rs`),");
    line("one sex's block a run, from the run's own numbers: the command of each block is above it, with each");
    line("reference by its file's name and its credit. `tabula form-board --trace ... --check-rust FILE` traces again");
    line("and exits non-zero on any difference. The gate cannot run that check: the references are not in the");
    line("repository.");
    line("");
    line("Source: MakeHuman (MPFB) body, CC0 1.0 (Creative Commons CC0 1.0 Universal; the licence file");
    line("`LICENSE-MPFB-ASSETS-CC0.md` lies beside the bodies in the reference library). The bodies were made with");
    line("MPFB from the MakeHuman system assets, whose author is the MakeHuman Team.");
    line("");
    line("Each reference's stations, and their mean member by member (computed by the tool, never typed), printed to");
    line(&format!("{DECIMALS} decimals. Harmonics: rho(theta) = a_0 + sum_k (a_k cos k theta + b_k sin k theta) to order {ORDER},"));
    line("theta from the front turning toward the body's left, of the loop normalised by its own box (a box's corners");
    line("give a negative a_4). centre: the box's middle front to back less the body's axis, a share of stature.");
    line("spread: the mean over 72 angles of the references' greatest less least rho (0 in one reference's table).");
    line("height, half_breadth, half_depth: the station's height and its loop's box's half-sizes, shares of stature.");
    line("anchors: the heights of the anchors that bound the regions (anchor_names), shares of stature.");
    line("");
    for r in rules {
        line(&format!("Anchor rule: {r}"));
    }
    h.push_str("#![allow(clippy::approx_constant, reason = \"traced numbers, which may by chance read like a constant\")]\n\n");
    h.push_str("use super::{Reference, Station, Table, Traced};\n");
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
    format!("{}// not traced yet: `tabula form-board --trace --ours {sex} ... --emit-rust FILE` writes it\npub const {name}: Traced = Traced {{ references: &[], mean: &[] }};\n{}", begin(sex), end(sex))
}

/// A station's numbers, in the order of the reader's `Station`: region, eighth, fraction in the
/// region, fraction along the member, `a`, `b`, then centre, spread, height, half-breadth and
/// half-depth.
type Numbers<'a> = (&'a str, usize, f64, f64, &'a [f64], &'a [f64], [f64; 5]);

fn station(pad: usize, (region, k, frac, at, a, b, [centre, spread, height, hb, hd]): Numbers) -> Result<String, String> {
    if a.iter().chain(b).chain([&frac, &at, &centre, &spread, &height, &hb, &hd]).any(|v| !v.is_finite()) {
        return Err(format!("{region}.{k}: a number that is not finite"));
    }
    Ok(format!(
        "{:pad$}Station {{ region: {region:?}, k: {k}, frac: {}, at: {}, a: {}, b: {}, centre: {}, spread: {}, height: {}, half_breadth: {}, half_depth: {} }},\n",
        "",
        n(frac),
        n(at),
        list(a),
        list(b),
        n(centre),
        n(spread),
        n(height),
        n(hb),
        n(hd)
    ))
}

fn table(pad: usize, member: Member, anchors: &[f64], stations: &str) -> Result<String, String> {
    let words = |v: &[&str]| v.iter().map(|r| format!("{r:?}")).collect::<Vec<_>>().join(", ");
    let (regions, names) = (words(member.regions()), words(member.anchor_names()));
    if anchors.len() != member.anchor_names().len() || anchors.iter().any(|v| !v.is_finite()) {
        return Err(format!("{}: its anchors are not {} finite numbers", member.name(), member.anchor_names().len()));
    }
    let anchors = anchors.iter().map(|v| n(*v)).collect::<Vec<_>>().join(", ");
    Ok(format!(
        "{:pad$}Table {{ member: {:?}, regions: &[{regions}], anchor_names: &[{names}], anchors: &[{anchors}], stations: &[\n{stations}{:pad$}] }},\n",
        "",
        member.name(),
        ""
    ))
}

/// The fraction along the member of a station.
fn at_of(member: Member, region: &str, frac: f64) -> f64 {
    let rs = member.regions();
    let i = rs.iter().position(|r| *r == region).unwrap_or(0);
    (i as f64 + frac) / rs.len() as f64
}

/// A sex's block: `lines` (the command, the references with their credits, their anchors) as
/// comments, then the constant. `files[i]` is the file's name of `refs[i]`; `cs` is the
/// comparison of the run (its means and spreads).
pub fn block(sex: &str, lines: &[String], files: &[String], refs: &[&Trace], cs: &[Compared]) -> Result<String, String> {
    let name = SEXES.iter().find(|s| s.0 == sex).ok_or_else(|| format!("--emit-rust writes a block for male or female, not {sex:?}"))?.1;
    let mut members: Vec<Member> = cs.iter().map(|c| c.station.member).collect();
    members.dedup();
    let mut out = begin(sex);
    for l in lines {
        out.push_str(&format!("// {l}\n"));
    }
    out.push_str(&format!("pub const {name}: Traced = Traced {{\n    references: &[\n"));
    for (file, t) in files.iter().zip(refs) {
        out.push_str(&format!("        Reference {{ file: {file:?}, tables: &[\n"));
        for &m in &members {
            let mut s = String::new();
            for r in t.rows.iter().filter(|r| r.station.member == m) {
                let Some(c) = &r.section else { continue };
                let st = &r.station;
                let sh = t.stature;
                s.push_str(&station(16, (st.region, st.k, st.frac, at_of(m, st.region, st.frac), &c.h.a, &c.h.b, [(c.zc - r.axis_z) / sh, 0.0, st.y / sh, c.b / sh, c.d / sh]))?);
            }
            out.push_str(&table(12, m, &m.anchors_of(t), &s)?);
        }
        out.push_str("        ] },\n");
    }
    out.push_str("    ],\n    mean: &[\n");
    for &m in &members {
        let mut s = String::new();
        for (i, c) in cs.iter().enumerate().filter(|(_, c)| c.station.member == m && c.n > 0) {
            // The references' mean of each number, over those with a section here.
            let of: Vec<[f64; 4]> = refs
                .iter()
                .filter_map(|t| t.rows.get(i).and_then(|r| r.section.as_ref().map(|c| [(c.zc - r.axis_z) / t.stature, r.station.y / t.stature, c.b / t.stature, c.d / t.stature])))
                .collect();
            let mean = |j: usize| of.iter().map(|v| v[j]).sum::<f64>() / of.len() as f64;
            let st = &c.station;
            s.push_str(&station(12, (st.region, st.k, st.frac, at_of(m, st.region, st.frac), &c.mean.a, &c.mean.b, [mean(0), c.spread, mean(1), mean(2), mean(3)]))?);
        }
        let each: Vec<Vec<f64>> = refs.iter().map(|t| m.anchors_of(t)).collect();
        let anchors: Vec<f64> = (0..m.anchor_names().len()).map(|j| each.iter().map(|v| v[j]).sum::<f64>() / each.len().max(1) as f64).collect();
        out.push_str(&table(8, m, &anchors, &s)?);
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
