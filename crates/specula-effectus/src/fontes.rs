//! Filed ids (*fontes*, "springs, sources"): the grammar by which a number cites a row of a filed
//! research file, and the one resolver that checks a citation against the files
//! (docs/design/EFFECTUS.md, "Each number's source", 1(a); its build items A and D).
//!
//! - **A file id** has the form `[A-Z][0-9]+(-[0-9A-Z]+)*`. A file
//!   `docs/research/library/<name>.md` (not a `.verify.md`) has as its id the longest id of that
//!   form, read from the start of its name, that is followed by `-` and a lower-case letter
//!   ([`file_id`]). A cited id must be the id of exactly one file, with its checker's verify file
//!   (`<name>.md.verify.md` or `<name>.verify.md`) beside it; an id of two files is refused naming
//!   both.
//! - **A section id** is the id that follows a heading's `#`s and an optional `Table`
//!   (`## J11-4.` gives `J11-4`). It has the id form, its last part perhaps ending in one
//!   lower-case letter (`J11-4a`, [`is_section_id`]); a heading whose first word is not of that form
//!   (`## Sources`) is no section, and nor is the file's level-1 title. A section's text runs from
//!   its heading to the next heading of the same or a higher level. A section id with two headings
//!   in one file is refused, naming the lines of both.
//! - **Except a numbered level-2 heading** (W0): `## <n>. `, `<n>` digits alone followed by a full
//!   stop and a space, is the section `<file id>-<n>` of its own file (G1's `## 6.` is `G1-6`), where
//!   the file has no heading of the id form for that id ([`numbered_at`]). Two such headings of one
//!   number are refused, naming both lines. `## 6.1` and `## 5b.` stay no sections.
//! - **A row** is the opening words, at least two words and six characters, of a table row's first
//!   cell, of a list item or of a bold phrase in the section's text, as written. A row that opens
//!   two of them is refused, naming both.
//! - **A tag** is how a citation prints: the section id where it begins with the file id and a dash
//!   (`J11-4`), `<file id>/<section id>` otherwise (`R8-C3/C3-1`). A calculation names what it was
//!   calculated from by tags ([`tags_in`]).
//!
//! Pure: the caller lists the library's file names and reads its files ([`Library`]); nothing here
//! touches a disk.

/// The library a citation is resolved against: every file name in it, and a way to read one.
pub struct Library<'a> {
    /// The names of the files in `docs/research/library/` (names only, no folder).
    pub names: &'a [String],
    /// Reads a file of the library by its name.
    pub read: &'a dyn Fn(&str) -> Option<String>,
}

/// A citation that resolved: the one file, its title (its first heading), its verify file, the
/// line of its section's heading and whether that heading was found by its number.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resolved {
    pub file_name: String,
    pub title: String,
    pub verify_name: String,
    /// The line (from 1) of the section's heading.
    pub line: usize,
    /// Whether the section was found by its number: a numbered level-2 heading (`## 6. `), read
    /// because the file has no heading of the id form for that id ([`numbered_at`]).
    pub numbered: bool,
}

/// A citation refused, as data: the citation's three parts, which of them failed (`file`,
/// `verify`, `section` or `row`), the files it named when there were two or more, the lines of a
/// section's headings when there were two or more, the heads a row opens when it opens two or more,
/// and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub file: String,
    pub section: String,
    pub row: String,
    /// `file`, `verify`, `section` or `row`.
    pub part: &'static str,
    /// The files an id of more than one file names (empty otherwise).
    pub files: Vec<String>,
    /// The lines (from 1) of a section's headings, when the section id has more than one (empty
    /// otherwise).
    pub lines: Vec<usize>,
    /// The heads (first cells, list items, bold phrases) a row opens, when it opens more than one
    /// (empty otherwise).
    pub heads: Vec<String>,
    pub message: String,
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} / {} / '{}': the {} fails: {}", self.file, self.section, self.row, self.part, self.message)
    }
}

/// The least number of words and of characters a cited row has.
pub const ROW_MIN_WORDS: usize = 2;
pub const ROW_MIN_CHARS: usize = 6;

/// A file id's first part: `[A-Z][0-9]+`.
fn first_part(p: &str) -> bool {
    let b = p.as_bytes();
    b.len() >= 2 && b[0].is_ascii_uppercase() && b[1..].iter().all(u8::is_ascii_digit)
}

/// A file id's further part: `[0-9A-Z]+`.
fn more_part(p: &str) -> bool {
    !p.is_empty() && p.bytes().all(|c| c.is_ascii_digit() || c.is_ascii_uppercase())
}

/// Whether `s` is a file id by its form, `[A-Z][0-9]+(-[0-9A-Z]+)*`.
pub fn is_file_id(s: &str) -> bool {
    let mut parts = s.split('-');
    parts.next().is_some_and(first_part) && parts.all(more_part)
}

/// The id of a library file by its name: the longest id of the form, read from the start of the
/// name, that is followed by `-` and a lower-case letter. `None` for a verify file, a file that is
/// not `.md`, and a name with no such id (`R7-3b-primary-sources.md`).
pub fn file_id(name: &str) -> Option<&str> {
    let stem = name.strip_suffix(".md")?;
    if stem.ends_with(".verify") || stem.ends_with(".md.verify") {
        return None;
    }
    let parts: Vec<&str> = stem.split('-').collect();
    if !parts.first().is_some_and(|p| first_part(p)) {
        return None;
    }
    // The leading parts that can belong to an id.
    let mut k = 0;
    while k + 1 < parts.len() && more_part(parts[k + 1]) {
        k += 1;
    }
    // The longest of those ids that is followed by `-` and a lower-case letter.
    let j = (0..=k).rev().find(|&j| parts.get(j + 1).is_some_and(|p| p.as_bytes().first().is_some_and(u8::is_ascii_lowercase)))?;
    let len: usize = parts[..=j].iter().map(|p| p.len()).sum::<usize>() + j;
    Some(&stem[..len])
}

/// The files of the library whose id is `id`, in the order listed.
pub fn files_of<'n>(names: &'n [String], id: &str) -> Vec<&'n str> {
    names.iter().map(String::as_str).filter(|n| file_id(n) == Some(id)).collect()
}

/// A file's verify file, if the library has it: `<name>.md.verify.md` or `<name>.verify.md`.
pub fn verify_of(names: &[String], file_name: &str) -> Option<String> {
    let stem = file_name.strip_suffix(".md")?;
    [format!("{stem}.md.verify.md"), format!("{stem}.verify.md")].into_iter().find(|v| names.iter().any(|n| n == v))
}

/// Whether `s` is a section id by its form: a file id's form, its last part perhaps ending in one
/// lower-case letter (`J11-4`, `J11-4a`, `C3-1`).
pub fn is_section_id(s: &str) -> bool {
    let stem = match s.as_bytes().last() {
        Some(c) if c.is_ascii_lowercase() => &s[..s.len() - 1],
        _ => s,
    };
    is_file_id(stem)
}

/// A heading's level and the id after its `#`s and an optional `Table` (a trailing `.` dropped).
fn heading(line: &str) -> Option<(usize, &str)> {
    let level = line.bytes().take_while(|&c| c == b'#').count();
    if level == 0 {
        return None;
    }
    let rest = line[level..].trim_start();
    let rest = rest.strip_prefix("Table ").unwrap_or(rest);
    let id = rest.split_whitespace().next().unwrap_or("");
    Some((level, id.strip_suffix('.').unwrap_or(id)))
}

/// The text of section `id` in `text` (its heading's line included): from its heading to the next
/// heading of the same or a higher level. Every section of that id, in order. Only a heading of
/// level 2 or more whose id has the section id's form ([`is_section_id`]) opens a section; any
/// heading closes one.
pub fn sections<'t>(text: &'t str, id: &str) -> Vec<&'t str> {
    sections_at(text, id).into_iter().map(|(_, s)| s).collect()
}

/// [`sections`], each with the line (from 1) of its heading.
pub fn sections_at<'t>(text: &'t str, id: &str) -> Vec<(usize, &'t str)> {
    let mut out = Vec::new();
    let mut open: Option<(usize, usize, usize)> = None; // (level, start byte, line)
    let mut at = 0;
    for (n, line) in text.split_inclusive('\n').enumerate() {
        if let Some((level, hid)) = heading(line.trim_end()) {
            if let Some((l, start, ln)) = open {
                if level <= l {
                    out.push((ln, &text[start..at]));
                    open = None;
                }
            }
            if open.is_none() && level >= 2 && is_section_id(hid) && hid == id {
                open = Some((level, at, n + 1));
            }
        }
        at += line.len();
    }
    if let Some((_, start, ln)) = open {
        out.push((ln, &text[start..]));
    }
    out
}

/// The number of a numbered level-2 heading (EFFECTUS.md, "Each number's source", 1(a)): a line
/// `## <n>. ` whose `<n>` is digits alone (`[0-9]+`) followed by a full stop and a space. `## 6.1`,
/// `## 5b.` and `### 6. ` are not of this kind.
fn heading_number(line: &str) -> Option<&str> {
    let rest = line.strip_prefix("##")?;
    if rest.starts_with('#') {
        return None;
    }
    let rest = rest.strip_prefix(' ')?.trim_start_matches(' ');
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    (digits > 0 && rest[digits..].starts_with(". ")).then(|| &rest[..digits])
}

/// The sections the numbered level-2 headings of number `n` open in `text` (`## 6. ` for `n` "6"),
/// each with the line (from 1) of its heading: from the heading to the next heading of level 1 or
/// level 2. Every one of that number, in order. [`resolve`] reads them as the section
/// `<file id>-<n>` of the file's own id where [`sections_at`] finds no heading of the id form.
pub fn numbered_at<'t>(text: &'t str, n: &str) -> Vec<(usize, &'t str)> {
    let mut out = Vec::new();
    let mut open: Option<(usize, usize)> = None; // (start byte, line)
    let mut at = 0;
    for (k, line) in text.split_inclusive('\n').enumerate() {
        if let Some((level, _)) = heading(line.trim_end()) {
            if let Some((start, ln)) = open {
                if level <= 2 {
                    out.push((ln, &text[start..at]));
                    open = None;
                }
            }
            if open.is_none() && heading_number(line.trim_end_matches(['\n', '\r'])) == Some(n) {
                open = Some((at, k + 1));
            }
        }
        at += line.len();
    }
    if let Some((start, ln)) = open {
        out.push((ln, &text[start..]));
    }
    out
}

/// The number `<n>` of a section id `<file>-<n>` whose `<n>` is digits alone, `file` being the
/// cited file's own id: the one form a numbered heading can be the section of.
fn section_number<'s>(file: &str, section: &'s str) -> Option<&'s str> {
    section.strip_prefix(file)?.strip_prefix('-').filter(|n| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()))
}

/// What a row may be the opening words of, in a section's text: every table row's first cell,
/// every list item and every bold phrase, as written.
pub fn row_heads(section: &str) -> Vec<&str> {
    let mut out = Vec::new();
    for line in section.lines() {
        let t = line.trim_start();
        if let Some(rest) = t.strip_prefix('|') {
            out.push(rest.split('|').next().unwrap_or("").trim());
        } else if let Some(item) = list_item(t) {
            out.push(item);
        }
        let mut s = line;
        while let Some(a) = s.find("**") {
            let after = &s[a + 2..];
            let Some(b) = after.find("**") else { break };
            out.push(after[..b].trim());
            s = &after[b + 2..];
        }
    }
    out
}

/// The text of a list item after its marker (`- `, `* `, `+ `, `1. `, `1) `).
fn list_item(t: &str) -> Option<&str> {
    for m in ["- ", "* ", "+ "] {
        if let Some(r) = t.strip_prefix(m) {
            return Some(r.trim());
        }
    }
    let digits = t.bytes().take_while(u8::is_ascii_digit).count();
    if digits > 0 {
        let r = &t[digits..];
        if let Some(r) = r.strip_prefix(". ").or_else(|| r.strip_prefix(") ")) {
            return Some(r.trim());
        }
    }
    None
}

/// Whether `row` is the opening words of `head`: `head` starts with it, and ends there or goes on
/// with a character that is not a letter or a digit.
pub fn opens(head: &str, row: &str) -> bool {
    head.strip_prefix(row).is_some_and(|rest| rest.chars().next().is_none_or(|c| !c.is_alphanumeric()))
}

/// Whether a row is long enough to cite: at least [`ROW_MIN_WORDS`] words and [`ROW_MIN_CHARS`]
/// characters.
pub fn row_long_enough(row: &str) -> bool {
    row.split_whitespace().count() >= ROW_MIN_WORDS && row.chars().count() >= ROW_MIN_CHARS
}

fn refuse(file: &str, section: &str, row: &str, part: &'static str, files: Vec<String>, message: String) -> Box<Refusal> {
    Box::new(Refusal { file: file.into(), section: section.into(), row: row.into(), part, files, lines: Vec::new(), heads: Vec::new(), message })
}

/// Resolves a citation: `file`'s id names exactly one file of the library, which has its verify
/// file beside it and a section `section`, in whose text `row` (when given) is the opening words of
/// a table row's first cell, a list item or a bold phrase, and of only one of them. The section is
/// its heading of the id form ([`sections_at`]); where the file has none and `section` is
/// `<file>-<n>`, `<n>` digits alone, it is the file's numbered level-2 heading `## <n>. `
/// ([`numbered_at`], [`Resolved::numbered`]). Two headings of the section, of either kind, are
/// refused naming their lines.
pub fn resolve(lib: &Library, file: &str, section: &str, row: Option<&str>) -> Result<Resolved, Box<Refusal>> {
    let r = row.unwrap_or("");
    if !is_file_id(file) {
        return Err(refuse(file, section, r, "file", Vec::new(), format!("'{file}' is not a file id ([A-Z][0-9]+(-[0-9A-Z]+)*)")));
    }
    let files = files_of(lib.names, file);
    let name = match files.as_slice() {
        [] => return Err(refuse(file, section, r, "file", Vec::new(), format!("no file of docs/research/library has the id {file}"))),
        [one] => *one,
        many => {
            let listed: Vec<String> = many.iter().map(|s| s.to_string()).collect();
            let message = format!("the id {file} names {} files: {}", listed.len(), listed.join(", "));
            return Err(refuse(file, section, r, "file", listed, message));
        }
    };
    let Some(verify_name) = verify_of(lib.names, name) else {
        return Err(refuse(file, section, r, "verify", Vec::new(), format!("{name} has no verify file beside it")));
    };
    let Some(text) = (lib.read)(name) else {
        return Err(refuse(file, section, r, "file", Vec::new(), format!("{name} could not be read")));
    };
    let text = text.replace("\r\n", "\n");
    if !is_section_id(section) {
        return Err(refuse(file, section, r, "section", Vec::new(), format!("'{section}' is not a section id (a file id's form, its last part perhaps ending in one lower-case letter)")));
    }
    // A heading of the id form is the section; where the file has none, a numbered level-2
    // heading of the file's own id is (`## 6.` is `<file>-6`).
    let mut found = sections_at(&text, section);
    let mut numbered = false;
    if found.is_empty() {
        if let Some(n) = section_number(file, section) {
            found = numbered_at(&text, n);
            numbered = !found.is_empty();
        }
    }
    let (line, body) = match found.as_slice() {
        [] if text.lines().any(|l| heading(l.trim_end()).is_some_and(|(level, hid)| level == 1 && hid == section)) => {
            return Err(refuse(file, section, r, "section", Vec::new(), format!("{section} is the title of {name}, not a section")));
        }
        [] => return Err(refuse(file, section, r, "section", Vec::new(), format!("{name} has no heading of the section {section}"))),
        [one] => *one,
        many => {
            let lines: Vec<usize> = many.iter().map(|(l, _)| *l).collect();
            let listed: Vec<String> = lines.iter().map(usize::to_string).collect();
            let message = format!("{name} has {} headings of the section {section}, at lines {}", many.len(), listed.join(", "));
            return Err(Box::new(Refusal { lines, ..*refuse(file, section, r, "section", Vec::new(), message) }));
        }
    };
    if let Some(row) = row {
        if !row_long_enough(row) {
            return Err(refuse(file, section, row, "row", Vec::new(), format!("a row is at least {ROW_MIN_WORDS} words and {ROW_MIN_CHARS} characters")));
        }
        let opened: Vec<String> = row_heads(body).into_iter().filter(|h| opens(h, row)).map(str::to_string).collect();
        match opened.len() {
            0 => return Err(refuse(file, section, row, "row", Vec::new(), format!("no table row's first cell, list item or bold phrase of {section} in {name} opens with it"))),
            1 => {}
            n => {
                let message = format!("it opens {n} rows of {section} in {name}, so it cannot say which: '{}'", opened.join("', '"));
                return Err(Box::new(Refusal { heads: opened, ..*refuse(file, section, row, "row", Vec::new(), message) }));
            }
        }
    }
    let title = text.lines().find(|l| l.starts_with("# ")).map_or(String::new(), |l| l[2..].trim().to_string());
    Ok(Resolved { file_name: name.to_string(), title, verify_name, line, numbered })
}

/// The tag a citation prints as: the section id where it begins with the file id and a dash,
/// `<file id>/<section id>` otherwise.
pub fn tag(file: &str, section: &str) -> String {
    if section.strip_prefix(file).is_some_and(|r| r.starts_with('-')) {
        section.to_string()
    } else {
        format!("{file}/{section}")
    }
}

/// The tags in a calculation's words: every run of letters, digits, `-` and `/` that begins with a
/// capital and a digit and holds a `-` or a `/` (`J11-4`, `R8-C5/C5-3`), as written.
pub fn tags_in(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let b = text.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let word = |c: u8| c.is_ascii_alphanumeric() || c == b'-' || c == b'/';
        if word(b[i]) && (i == 0 || !word(b[i - 1])) {
            let mut j = i;
            while j < b.len() && word(b[j]) {
                j += 1;
            }
            let t = text[i..j].trim_end_matches(['-', '/']);
            let tb = t.as_bytes();
            if tb.len() >= 2 && tb[0].is_ascii_uppercase() && tb[1].is_ascii_digit() && (t.contains('-') || t.contains('/')) {
                out.push(t);
            }
            i = j;
        } else {
            i += 1;
        }
    }
    out
}

/// A tag's file id and section id: `<file>/<section>` as written, or for a tag with no `/` the
/// longest leading id that is some file's id in the library and is followed by `-` (the section is
/// then the whole tag). A tag whose file is in no file's id splits at its first `-`.
pub fn split_tag<'t>(names: &[String], tag: &'t str) -> (&'t str, &'t str) {
    if let Some((f, s)) = tag.split_once('/') {
        return (f, s);
    }
    let cuts: Vec<usize> = tag.match_indices('-').map(|(i, _)| i).collect();
    let file = cuts.iter().rev().map(|&c| &tag[..c]).find(|f| !files_of(names, f).is_empty()).unwrap_or_else(|| cuts.first().map_or(tag, |&c| &tag[..c]));
    (file, tag)
}

/// Resolves a tag (no row): its file and its section, by [`split_tag`] and [`resolve`].
pub fn resolve_tag(lib: &Library, tag: &str) -> Result<Resolved, Box<Refusal>> {
    let (f, s) = split_tag(lib.names, tag);
    resolve(lib, f, s, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Real file names of the research library on the working line (`m6-una`), those 1(a) of
    /// EFFECTUS.md's "Each number's source" prints and their neighbours (R10's and most of R8's are
    /// not on this branch, so the list is the test's own). The test reads none of these files: each
    /// is listed in tools/examen's `changed.rs` as `NOT_READ`.
    const NAMES: &[&str] = &[
        "J11-fireballs-and-flames.md",
        "J11-fireballs-and-flames.md.verify.md",
        "R10-A-angles-at-rest.md",
        "R10-A-angles-at-rest.verify.md",
        "R10-MATH-procedural-generation.md",
        "R10-MATH-procedural-generation.verify.md",
        "R10-README-as-delivered.md",
        "R10-blocked-downloads-ALTERNATIVES.md",
        "R7-00-dryad-DS1-DS3.md",
        "R7-00-dryad-DS1-DS3.md.verify.md",
        "R7-2A-Q8-footfalls.md",
        "R7-2A-Q8-footfalls.md.verify.md",
        "R7-2A-quadruped-body-bulk-Q1-Q8.md",
        "R7-2A-quadruped-body-bulk-Q1-Q8.md.verify.md",
        "R7-3b-primary-sources.md",
        "R7-3b-primary-sources.md.verify.md",
        "R7-4b-unverified-rows.md",
        "R7-4b-unverified-rows.md.verify.md",
        "R7-5b-README-as-delivered.md",
        "R7-5b-browser-downloads.md",
        "R7-5b-browser-downloads.md.verify.md",
        "R7-CHECK-animals.md",
        "R7-CHECK-rest.md",
        "R7-blocked-downloads-ALL.md",
        "R7-blocked-downloads-ALTERNATIVES.md",
        "R8-C3-flame-puffing-and-height-addendum.md",
        "R8-C3-flame-puffing-and-height-addendum.md.verify.md",
        "R8-D3-drinking-vessel-proportions.md",
        "R8-D3-drinking-vessel-proportions.md.verify.md",
        "R8-D3-met-drinking-vessels-data.csv",
        "R8-D3-vessel-forms-MPRG-1998.md",
        "R8-README-as-delivered.md",
        "R8-blocked-downloads-ALTERNATIVES.md",
    ];

    fn names() -> Vec<String> {
        NAMES.iter().map(|n| n.to_string()).collect()
    }

    #[test]
    fn the_grammar_finds_each_files_id_over_the_real_names() {
        let names = names();
        let read = |_: &str| -> Option<String> { None };
        let lib = Library { names: &names, read: &read };
        // Ids of two files are refused by name, listing both.
        for (id, both) in [
            ("R8-D3", ["R8-D3-drinking-vessel-proportions.md", "R8-D3-vessel-forms-MPRG-1998.md"]),
            ("R7", ["R7-blocked-downloads-ALL.md", "R7-blocked-downloads-ALTERNATIVES.md"]),
            ("R7-CHECK", ["R7-CHECK-animals.md", "R7-CHECK-rest.md"]),
        ] {
            let r = resolve(&lib, id, "X1", None).unwrap_err();
            assert_eq!((r.part, r.files.clone()), ("file", both.iter().map(|f| f.to_string()).collect::<Vec<_>>()), "{id}: {r}");
            assert!(both.iter().all(|f| r.message.contains(f)), "{r}");
        }
        // Each the id of one file, with its verify file beside it.
        for (id, file) in [
            ("R10-A", "R10-A-angles-at-rest.md"),
            ("R10-MATH", "R10-MATH-procedural-generation.md"),
            ("R7-2A", "R7-2A-quadruped-body-bulk-Q1-Q8.md"),
            ("R7-00", "R7-00-dryad-DS1-DS3.md"),
            ("R7-2A-Q8", "R7-2A-Q8-footfalls.md"),
            ("J11", "J11-fireballs-and-flames.md"),
        ] {
            assert_eq!(files_of(&names, id), vec![file], "{id}");
            assert!(verify_of(&names, file).is_some(), "{file}'s verify file");
        }
        // Names whose id would end in a lower-case letter have none; verify files and other
        // formats have none.
        for n in ["R7-3b-primary-sources.md", "R7-4b-unverified-rows.md", "R7-5b-README-as-delivered.md", "R7-5b-browser-downloads.md", "J11-fireballs-and-flames.md.verify.md", "R10-A-angles-at-rest.verify.md", "R8-D3-met-drinking-vessels-data.csv"] {
            assert_eq!(file_id(n), None, "{n}");
        }
        assert_eq!(file_id("R8-blocked-downloads-ALTERNATIVES.md"), Some("R8"));
        assert_eq!(file_id("R10-README-as-delivered.md"), Some("R10-README"));
        // No file: an id nobody has; a verify file missing.
        assert_eq!(resolve(&lib, "J11", "J11-4", None).unwrap_err().part, "file", "J11 resolves to a file the test cannot read");
        assert_eq!(resolve(&lib, "R8-D3-x", "X1", None).unwrap_err().part, "file");
        assert_eq!(resolve(&lib, "R10-README", "X1", None).unwrap_err().part, "verify");
    }

    #[test]
    fn a_tag_prints_and_splits_as_the_grammar_says() {
        assert_eq!(tag("J11", "J11-4"), "J11-4");
        assert_eq!(tag("R8-C3", "C3-1"), "R8-C3/C3-1");
        assert_eq!(tag("J1", "J11-4"), "J1/J11-4");
        assert_eq!(tags_in("Q* = Q / (ρ c_p T √g D^(5/2)), R8-C3/C3-2, scaled as J11-4's L; Q^(2/5)."), vec!["R8-C3/C3-2", "J11-4"]);
        let names = names();
        assert_eq!(split_tag(&names, "J11-4a"), ("J11", "J11-4a"));
        assert_eq!(split_tag(&names, "R7-2A-Q8-3"), ("R7-2A-Q8", "R7-2A-Q8-3"));
        assert_eq!(split_tag(&names, "R8-C5/C5-3"), ("R8-C5", "C5-3"));
    }

    #[test]
    fn a_row_is_the_opening_words_of_a_first_cell_a_list_item_or_a_bold_phrase() {
        let text = "# T\n\n## X1-1. A\n\n| Head cell | b |\n|---|---|\n| Same, simplified | thin fuels ignite from about 10 kW/m² |\n\n- L = 0.2126 R + 0.7152 G\n- **Note 3 (new):** words\n**Table X1-1a (mine)**\n\n### Table X1-1b. Sub\n\n1. Per frame, a map\n\n## X1-2. B\n\n| Other row | c |\n";
        let s = sections(text, "X1-1");
        assert_eq!(s.len(), 1);
        assert!(s[0].contains("Per frame") && !s[0].contains("Other row"), "a section runs to the next heading of its level, its subsections in it");
        assert_eq!(sections(text, "X1-1b").len(), 1);
        let heads = row_heads(s[0]);
        for row in ["Same, simplified", "Head cell", "L = 0.2126 R", "Note 3", "Table X1-1a", "Per frame, a"] {
            assert!(heads.iter().any(|h| opens(h, row)), "{row} in {heads:?}");
        }
        for row in ["ignite from about 10 kW/m²", "Same, simpl", "Other row", "words"] {
            assert!(!heads.iter().any(|h| opens(h, row)), "{row} is no row");
        }
        assert!(!row_long_enough("0.2") && !row_long_enough("Same,") && !row_long_enough("ab cd") && row_long_enough("Note 3"));
    }

    /// A made-up library of the given files, `(id, text)`: each `<id>-grammar-test.md` with its
    /// verify file beside it (the test reads no file: their texts are here).
    fn with_files<T>(files: &[(&str, &str)], f: impl FnOnce(&Library) -> T) -> T {
        let names: Vec<String> = files.iter().flat_map(|(id, _)| [format!("{id}-grammar-test.md"), format!("{id}-grammar-test.md.verify.md")]).collect();
        let texts: Vec<(String, String)> = files.iter().map(|(id, t)| (format!("{id}-grammar-test.md"), t.to_string())).collect();
        let read = |n: &str| -> Option<String> { texts.iter().find(|(m, _)| m == n).map(|(_, t)| t.clone()) };
        f(&Library { names: &names, read: &read })
    }

    /// W0's test 4: where a file has both a heading of the id form and a numbered heading of one
    /// id, the id-form heading is the section.
    #[test]
    fn an_id_form_heading_is_the_section_before_a_numbered_one() {
        let text = "# X1. Title\n\n## 6. Numbered\n\n- Numbered row here\n\n## X1-6. Id form\n\n- Id row here\n";
        with_files(&[("X1", text)], |lib| {
            let r = resolve(lib, "X1", "X1-6", None).unwrap_or_else(|r| panic!("{r}"));
            assert_eq!((r.line, r.numbered), (7, false), "the id-form heading's line, not the numbered one's (3)");
            assert!(resolve(lib, "X1", "X1-6", Some("Id row here")).is_ok(), "its rows are the id-form section's");
        });
    }

    /// W0's test 5: two numbered headings of one number are refused, naming both lines.
    #[test]
    fn two_numbered_headings_of_one_number_are_refused_naming_both_lines() {
        let text = "# X1. Title\n\n## 6. First\n\n- A row here\n\n## 6. Second\n\n- Another row\n";
        with_files(&[("X1", text)], |lib| {
            let r = resolve(lib, "X1", "X1-6", None).map(|r| r.line).expect_err("two headings of X1-6: refused");
            assert_eq!((r.part, r.lines.clone()), ("section", vec![3, 7]), "{r}");
            assert!(r.message.contains("at lines 3, 7"), "{r}");
        });
    }

    /// W0's test 6: a numbered heading is a section of its own file's id and of no other: X2 has
    /// no `## 6.`, and X1's is not X2-6, by tag or by a citation of X1.
    #[test]
    fn a_numbered_heading_is_a_section_of_its_own_files_id_only() {
        let x1 = "# X1. Title\n\n## 6. Numbered\n\n- A row here\n";
        let x2 = "# X2. Title\n\n## 5. Another\n\n- A row here\n";
        with_files(&[("X1", x1), ("X2", x2)], |lib| {
            let ok = resolve(lib, "X1", "X1-6", None).unwrap_or_else(|r| panic!("{r}"));
            assert_eq!((ok.line, ok.numbered), (3, true));
            for r in [resolve_tag(lib, "X2-6"), resolve(lib, "X1", "X2-6", None)] {
                let r = r.map(|r| (r.file_name, r.line)).expect_err("X2-6 is no section");
                assert_eq!(r.part, "section", "{r}");
                assert!(r.message.contains("has no heading of the section X2-6"), "{r}");
            }
        });
    }

    /// A numbered section ends at the next level-2 heading, not only at a level-1 one: a row of
    /// `## 7.` is no row of X1-6 (rev-fxnum/4, finding 4, w0a).
    #[test]
    fn a_numbered_section_ends_at_the_next_level_2_heading() {
        let text = "# X1. Title\n\n## 6. First\n\n- First row here\n\n### Sub\n\n- Sub row here\n\n## 7. Second\n\n- Second row here\n";
        with_files(&[("X1", text)], |lib| {
            assert!(resolve(lib, "X1", "X1-6", Some("First row here")).is_ok());
            assert!(resolve(lib, "X1", "X1-6", Some("Sub row here")).is_ok(), "a level-3 heading is inside it");
            let r = resolve(lib, "X1", "X1-6", Some("Second row here")).map(|r| r.line).expect_err("a row of ## 7. cited under X1-6");
            assert_eq!(r.part, "row", "{r}");
            let ok = resolve(lib, "X1", "X1-7", Some("Second row here")).unwrap_or_else(|r| panic!("{r}"));
            assert_eq!((ok.line, ok.numbered), (11, true));
        });
    }

    /// A level-3 heading `### 6. ` is no numbered heading: under a `## ` section of no number, X1-6
    /// stays refused (rev-fxnum/4, finding 4, w0b).
    #[test]
    fn a_level_3_heading_of_a_number_is_no_numbered_section() {
        let text = "# X1. Title\n\n## Detailed rows\n\n### 6. A subsection\n\n- A row here\n";
        assert_eq!(heading_number("### 6. A subsection"), None);
        assert_eq!(heading_number("## 6. A section"), Some("6"));
        with_files(&[("X1", text)], |lib| {
            let r = resolve(lib, "X1", "X1-6", None).map(|r| (r.line, r.numbered)).expect_err("### 6. is no section X1-6");
            assert_eq!(r.part, "section", "{r}");
            assert!(r.message.contains("has no heading of the section X1-6"), "{r}");
        });
    }

    /// A made-up file of the library for the grammar's own rules (the test reads no file: its text
    /// is here), with its verify file beside it.
    const GRAMMAR_FILE: &str = "X1-grammar-test.md";
    const GRAMMAR_VERIFY: &str = "X1-grammar-test.md.verify.md";
    const GRAMMAR_TEXT: &str = "# X1-9. The file's title\n\n## X1-1. A\n\n- **General flash:** a\n- **General flash and red:** b\n- Only one row here\n\n## Sources\n\n- Source row text\n\n## X1-2. B\n\n| Cell one | x |\n\n## X1-2. Again\n\n| Cell two | y |\n";

    fn with_grammar_file<T>(f: impl FnOnce(&Library) -> T) -> T {
        let names = vec![GRAMMAR_FILE.to_string(), GRAMMAR_VERIFY.to_string()];
        let read = |n: &str| -> Option<String> { (n == GRAMMAR_FILE).then(|| GRAMMAR_TEXT.to_string()) };
        f(&Library { names: &names, read: &read })
    }

    #[test]
    fn a_files_level_1_title_is_no_section() {
        with_grammar_file(|lib| {
            let r = resolve(lib, "X1", "X1-9", None).unwrap_err();
            assert_eq!(r.part, "section", "{r}");
            assert!(r.message.contains("title"), "the refusal says it is the title: {r}");
            assert!(sections(GRAMMAR_TEXT, "X1-9").is_empty());
            // The id of a section and of the title at once: the section alone is it (one heading).
            assert!(resolve(lib, "X1", "X1-1", Some("Only one row")).is_ok());
        });
    }

    #[test]
    fn a_heading_that_is_no_id_is_no_section() {
        with_grammar_file(|lib| {
            let r = resolve(lib, "X1", "Sources", None).unwrap_err();
            assert_eq!(r.part, "section", "{r}");
            assert!(r.message.contains("not a section id"), "{r}");
            assert!(sections(GRAMMAR_TEXT, "Sources").is_empty());
            // It still ends the section before it: its rows are no rows of X1-1.
            assert_eq!(resolve(lib, "X1", "X1-1", Some("Source row text")).unwrap_err().part, "row");
            for (id, is) in [("J11-4", true), ("J11-4a", true), ("C3-1", true), ("X1-1b", true), ("Sources", false), ("J11-", false), ("1", false), ("J11-4ab", false), ("", false)] {
                assert_eq!(is_section_id(id), is, "{id}");
            }
        });
    }

    #[test]
    fn a_row_that_opens_two_heads_is_refused_naming_both() {
        with_grammar_file(|lib| {
            let r = resolve(lib, "X1", "X1-1", Some("General flash")).unwrap_err();
            assert_eq!(r.part, "row", "{r}");
            assert_eq!(r.heads, ["General flash:", "General flash and red:"], "{r}");
            assert!(r.message.contains("General flash:") && r.message.contains("General flash and red:"), "{r}");
            assert!(resolve(lib, "X1", "X1-1", Some("General flash and")).is_ok(), "a longer row opens one");
        });
    }

    #[test]
    fn a_section_with_two_headings_is_refused_naming_both_lines() {
        with_grammar_file(|lib| {
            let r = resolve(lib, "X1", "X1-2", None).unwrap_err();
            assert_eq!(r.part, "section", "{r}");
            let at: Vec<usize> = GRAMMAR_TEXT.lines().enumerate().filter(|(_, l)| l.starts_with("## X1-2.")).map(|(i, _)| i + 1).collect();
            assert_eq!(at.len(), 2);
            assert_eq!(r.lines, at, "{r}");
            assert!(r.message.contains(&format!("at lines {}, {}", at[0], at[1])), "{r}");
        });
    }
}
