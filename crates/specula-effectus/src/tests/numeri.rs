//! Build item B's tests (docs/design/EFFECTUS.md, "Each number's source", 1(b) and 1(e); the
//! build list, item B): the literal guard over `fire.rs` and `heat.rs`, every constant sourced and
//! listed, and the constants pages with the owed rows after them. (B's test 1, the three golden
//! hashes, is in `tests.rs` beside the hashes it split.)

use crate::catalogue::{self, MAX_ROWS_BYTES};
use crate::table::{entries, entry, Entry, Source};
use specula_core::Json;

/// The files the guard reads (1(b): `fire.rs` and `heat.rs`; each entry's file once it is sourced).
const FIRE_RS: &str = include_str!("../entries/fire.rs");
const HEAT_RS: &str = include_str!("../heat.rs");

// ---------------------------------------------------------------------------------------------
// The literal guard (1(b); B's test 2).

/// A guard row: a number that is no number of the model, by its literal, the expression it sits
/// in, how many times the file holds that expression (outside the exempt spans, and only where it
/// stands whole: not inside a longer name or number), and why (EFFECTUS.md 2.4, "The guards, looked
/// at and not named", and 1(b)'s 0s and 1s). Every occurrence of the literal inside every
/// occurrence of the expression is covered; a row whose expression the file holds any other number
/// of times fails, naming the row (so a model's number written into the same expression elsewhere
/// is seen: rev-fxb/1, finding 4).
type Guard = (&'static str, &'static str, usize, &'static str);

/// `fire.rs`'s guard rows.
const FIRE_GUARDS: &[Guard] = &[
    ("1000.0", "round_f64(x * 1000.0) / 1000.0", 2, "the rounding to 1/1000"),
    ("1.0", "pw(s.max(1.0)", 1, "a floor at the default fire, whose scale is 1 by definition"),
    ("1.0", "n.max(1.0)", 2, "a floor at the default fire, whose scale is 1 by definition"),
    ("1.0", "tm.max(1.0)", 1, "a floor at the default fire, whose scale is 1 by definition"),
    ("1.0", "hs.max(1.0)", 2, "a floor at the default fire, whose scale is 1 by definition"),
    ("1.0", "if s <= 1.0", 1, "the default fire's scale, 1 by definition (a brazier)"),
    ("1.0", "} else { (1.0, 1.0) }", 1, "the uncarried sway: an identity factor"),
    ("1.0", "(1.0 - b)", 2, "a complement"),
    ("1.0", "(1.0 - bc[2]", 1, "a complement"),
    ("1.0", "1.0 - EDDIES_SLOW", 1, "a complement"),
    ("1.0", "(1.0 + SMOKE_RATE_SHEETS", 1, "the divisor with no sheets: an identity"),
    ("1.0", "as f32).min(1.0)", 1, "a channel held at its top"),
    ("1.0", ".one()).min(1.0)", 1, "the ramp held at full"),
    ("0.0", "if b > 0.0", 1, "a comparison with nothing"),
    ("0.0", "if k > 0.0", 1, "a comparison with nothing"),
    ("0.0", "if sm > 0.0", 1, "a comparison with nothing"),
    ("0.0", "|x| x > 0.0", 1, "a comparison with nothing"),
    ("1e-3", "fl.max(1e-3)", 2, "a floor against nothing"),
    ("1e-3", "fl.clamp(1e-3,", 1, "a floor against nothing"),
    ("1e-3", "s.max(1e-3)", 1, "a floor against nothing"),
    ("1e-3", "radius.max(1e-3)", 1, "a floor against nothing (found by the row `s.max(1e-3)` until rows were read whole)"),
    ("400.0", "s.min(400.0)", 1, "the scale's clamp"),
    ("2.0", "(2.0 * radius", 1, "a diameter of a radius"),
    ("1.0", "\"lifetime\", 1.0,", 1, "the hold's scale of 1: it only clamps"),
    ("1.0", "\"speed\", 1.0, 0.0,", 2, "the hold's scale of 1: it only clamps"),
    ("0.0", "\"speed\", 1.0, 0.0,", 2, "a floor at nothing"),
    ("1.0", "\"size\", 1.0, 0.0,", 1, "the hold's scale of 1: it only clamps"),
    ("0.0", "\"size\", 1.0, 0.0,", 1, "a floor at nothing"),
    ("1.0", "\"drag\", 1.0, 0.0,", 1, "the hold's scale of 1: it only clamps"),
    ("0.0", "\"drag\", 1.0, 0.0,", 1, "a floor at nothing"),
    ("1.0", "\"rate\", 1.0, 0.0,", 1, "the hold's scale of 1: it only clamps"),
    ("0.0", "\"rate\", 1.0, 0.0,", 1, "a floor at nothing"),
    ("1.0", "\"strength\", 1.0, 0.0,", 1, "the hold's scale of 1: it only clamps"),
    ("0.0", "\"strength\", 1.0, 0.0,", 1, "a floor at nothing"),
    ("1.0", "\"frequency\", 1.0,", 1, "the hold's scale of 1: it only clamps"),
    ("1.0", "\"soft\", 1.0, 0.0,", 1, "the hold's scale of 1: it only clamps"),
    ("0.0", "\"soft\", 1.0, 0.0,", 1, "a floor at nothing"),
    ("1.0", "\"radius\", 1.0, 0.0,", 1, "the hold's scale of 1: it only clamps"),
    ("0.0", "\"radius\", 1.0, 0.0,", 1, "a floor at nothing"),
    ("1.0", "unwrap_or([1.0; 3])", 1, "the white a colour that does not read falls back to"),
    ("0.0", ".clamp(0.0, 1.0)", 1, "a value held to its unit range"),
    ("1.0", ".clamp(0.0, 1.0)", 1, "a value held to its unit range"),
    ("3.0", "t * t * (3.0 - 2.0 * t)", 1, "the smoothstep's polynomial 3t² − 2t³"),
    ("2.0", "t * t * (3.0 - 2.0 * t)", 1, "the smoothstep's polynomial 3t² − 2t³"),
    ("0.5", "if e == 0.5 {", 1, "the exponent a square root is: arithmetic, not the model's"),
    ("2", "as_chunks::<2>()", 2, "a curve's key is a (place, value) pair"),
];

/// `heat.rs`'s guard rows.
const HEAT_GUARDS: &[Guard] = &[
    ("2", "n.clamp(2, max_keys())", 2, "a curve has at least its two ends"),
    ("1.0", "c.ambient + (1.0 - c.ambient)", 1, "a complement"),
    ("1.0", "unwrap_or([1.0; 3])", 2, "the white a colour that does not read falls back to"),
    ("1.0f32", "[1.0f32; 3]", 1, "the white a black key takes its hue from before any key"),
    ("0.0", "(f > 0.0 && given[i])", 1, "a comparison with nothing"),
    ("0.0f32", "let mut first = 0.0f32", 1, "nothing yet: the first key's luminance is read at key 0"),
    ("0", "if i == 0 {", 1, "a comparison with nothing (the first key)"),
    ("1e-4", "t.max(1e-4)", 2, "a floor against nothing"),
    ("1e-4", "luminance(w[0].1) + 1e-4", 1, "a tolerance in comparing two luminances"),
    ("1e-5", "y > 1e-5", 2, "a floor against nothing"),
    ("1e-6", ".max(1e-6)", 3, "a floor against nothing"),
    ("1000.0", "round_f64(f64::from(u) * 1000.0) / 1000.0", 2, "the rounding of a key's place to 1/1000"),
    ("1000.0", "dmath::round(1000.0 * (u0 + (u1 - u0) * t)) / 1000.0", 1, "the rounding of a key's place to 1/1000"),
    ("1.0", ".min(1.0)", 9, "a channel held to its range"),
    ("0.0", ".clamp(0.0, 1.0)", 2, "a value held to its unit range"),
    ("1.0", ".clamp(0.0, 1.0)", 2, "a value held to its unit range"),
    ("0.0", "floor > 0.0", 1, "a comparison with nothing"),
    ("0.0", "sum > 0.0", 2, "a comparison with nothing"),
    ("0.0", "glow <= 0.0", 2, "a comparison with nothing"),
    ("0.0", "glow > 0.0", 1, "a comparison with nothing"),
    ("0.0", "y > 0.0", 1, "a comparison with nothing"),
    ("0.0", "- l[2] > 0.0", 1, "a comparison with nothing"),
    ("1.0", "1.0 / 255.0", 2, "the byte step 1/255"),
    ("255.0", "1.0 / 255.0", 2, "the byte step 1/255"),
    ("8", "for _ in 0..8 {", 2, "the byte step's tries"),
    ("0", "for _ in 0..8 {", 2, "the byte step's tries"),
    ("1", "for s in 1..32 {", 1, "the blend's search, from its first step"),
    ("32", "for s in 1..32 {", 1, "the blend's search, 32 steps"),
    ("32.0", "s as f32 / 32.0", 1, "the blend's search, 32 steps"),
    ("2", ".windows(2)", 3, "a key and the next"),
    ("1", "keys.len() > 1", 1, "a curve of more than one key"),
    ("1", "saturating_sub(1)", 1, "the last pair's first key"),
];

/// Spans exempt from the guard, by the needle that opens them: an initialiser of a `Constant`
/// (its literals are the constant's values), and in `fire.rs` the entry's own `Entry`/`Arg` table
/// and its narrowed range (their numbers are the arguments', which carry `Arg.source` and
/// `range_from`: 1(a)). The choice to read the narrowing's two items (added by F1, after the text)
/// as part of the argument table is the builder's.
const EXEMPT_OPENERS: &[&str] = &["Constant {", "pub(crate) const ENTRIES: &[Entry] = &[", "const UNLIT_SIZE: Narrowed = Narrowed {"];
/// Statements exempt to their `;` (the narrowed range's bound, read by `UNLIT_SIZE`).
const EXEMPT_STATEMENTS: &[&str] = &["pub(crate) const UNLIT_SIZE_MAX: f64 ="];

/// A file read for the guard: comments blanked (byte for byte, lines kept), then strings blanked
/// as well, and each string literal's span (its contents) and whether it is raw.
struct Lexed {
    /// Comments blanked; strings kept.
    text: String,
    /// Comments and strings blanked.
    code: String,
    strings: Vec<(usize, usize, bool)>,
}

fn lex(src: &str) -> Lexed {
    let b = src.as_bytes();
    let mut text = b.to_vec();
    let mut code = b.to_vec();
    let mut strings = Vec::new();
    let blank = |v: &mut Vec<u8>, from: usize, to: usize| {
        for c in &mut v[from..to] {
            if *c != b'\n' {
                *c = b' ';
            }
        }
    };
    let ident = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    let mut i = 0;
    while i < b.len() {
        let prev_ident = i > 0 && ident(b[i - 1]);
        if b[i..].starts_with(b"//") {
            let end = src[i..].find('\n').map_or(b.len(), |n| i + n);
            blank(&mut text, i, end);
            blank(&mut code, i, end);
            i = end;
        } else if b[i..].starts_with(b"/*") {
            let mut depth = 0;
            let mut j = i;
            while j < b.len() {
                if b[j..].starts_with(b"/*") {
                    depth += 1;
                    j += 2;
                } else if b[j..].starts_with(b"*/") {
                    depth -= 1;
                    j += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    j += 1;
                }
            }
            blank(&mut text, i, j);
            blank(&mut code, i, j);
            i = j;
        } else if !prev_ident && (b[i] == b'r' || (b[i] == b'b' && b.get(i + 1) == Some(&b'r'))) && {
            let k = if b[i] == b'b' { i + 2 } else { i + 1 };
            let mut k2 = k;
            while k2 < b.len() && b[k2] == b'#' {
                k2 += 1;
            }
            k2 < b.len() && b[k2] == b'"'
        } {
            let k = if b[i] == b'b' { i + 2 } else { i + 1 };
            let mut q = k;
            while b[q] == b'#' {
                q += 1;
            }
            let hashes = q - k;
            let close: Vec<u8> = std::iter::once(b'"').chain(std::iter::repeat_n(b'#', hashes)).collect();
            let start = q + 1;
            let end = start + src[start..].find(std::str::from_utf8(&close).unwrap()).expect("a raw string closes");
            strings.push((start, end, true));
            blank(&mut code, i, end + close.len());
            i = end + close.len();
        } else if b[i] == b'"' {
            let start = i + 1;
            let mut j = start;
            while j < b.len() && b[j] != b'"' {
                j += if b[j] == b'\\' { 2 } else { 1 };
            }
            strings.push((start, j, false));
            blank(&mut code, i, j + 1);
            i = j + 1;
        } else if b[i] == b'\'' {
            // A character literal (`'x'`, `'\n'`), or a lifetime (`'static`), left as it is.
            let j = if b.get(i + 1) == Some(&b'\\') {
                src[i + 2..].find('\'').map(|n| i + 2 + n)
            } else {
                let ch = src[i + 1..].chars().next().map_or(1, char::len_utf8);
                (b.get(i + 1 + ch) == Some(&b'\'')).then_some(i + 1 + ch)
            };
            match j {
                Some(j) => {
                    blank(&mut code, i, j + 1);
                    i = j + 1;
                }
                None => i += 1,
            }
        } else {
            i += 1;
        }
    }
    Lexed { text: String::from_utf8(text).unwrap(), code: String::from_utf8(code).unwrap(), strings }
}

/// The byte where the bracket opened at `open` closes (`{`/`}`, `[`/`]`), in `code`.
fn closing(code: &str, open: usize) -> usize {
    let b = code.as_bytes();
    let (o, c) = (b[open], if b[open] == b'{' { b'}' } else { b']' });
    let mut depth = 0;
    for (k, &x) in b.iter().enumerate().skip(open) {
        if x == o {
            depth += 1;
        } else if x == c {
            depth -= 1;
            if depth == 0 {
                return k;
            }
        }
    }
    panic!("an unclosed bracket at byte {open}")
}

/// The end (one past it) of the item that begins at `from` in `code`: past its body's closing brace
/// when a `{` comes before any `;` outside parentheses and brackets (a `mod`, a `fn`, an `impl`, a
/// struct's initialiser), else past its `;` (`const _X: () = ();`, `use ..;`). Nothing after it
/// belongs to it.
fn item_end(code: &str, from: usize) -> usize {
    let b = code.as_bytes();
    let mut depth = 0i32;
    for (k, &c) in b.iter().enumerate().skip(from) {
        match c {
            b'(' | b'[' => depth += 1,
            b')' | b']' => depth -= 1,
            b'{' if depth == 0 => return closing(code, k) + 1,
            b';' if depth == 0 => return k + 1,
            _ => {}
        }
    }
    panic!("an item at byte {from} that never ends")
}

/// The spans of each `#[cfg(test)]` item: from the attribute to the end of the one item it marks
/// (rev-fxb/1, finding 2: a test item with no brace exempted the next item's body).
fn test_spans(code: &str) -> Vec<(usize, usize)> {
    const CFG_TEST: &str = "#[cfg(test)]";
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(at) = code[from..].find(CFG_TEST).map(|n| from + n) {
        out.push((at, item_end(code, at + CFG_TEST.len())));
        from = at + CFG_TEST.len();
    }
    out
}

/// The spans the guard does not read: [`EXEMPT_OPENERS`]' and [`EXEMPT_STATEMENTS`]' spans, and
/// each `#[cfg(test)]` item.
fn exempt_spans(lx: &Lexed) -> Vec<(usize, usize)> {
    let mut out = test_spans(&lx.code);
    for needle in EXEMPT_OPENERS {
        let mut from = 0;
        while let Some(at) = lx.text[from..].find(needle).map(|n| from + n) {
            // An opener ends in its own bracket.
            out.push((at, closing(&lx.code, at + needle.len() - 1) + 1));
            from = at + needle.len();
        }
    }
    for needle in EXEMPT_STATEMENTS {
        if let Some(at) = lx.text.find(needle) {
            out.push((at, at + lx.code[at..].find(';').expect("a statement's end")));
        }
    }
    out
}

/// A numeric literal of the code: its byte, its text, and whether it is an integer.
fn literals(code: &str) -> Vec<(usize, String, bool)> {
    let b = code.as_bytes();
    let ident = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i].is_ascii_digit() && (i == 0 || !ident(b[i - 1])) {
            let start = i;
            let mut int = true;
            if b[i] == b'0' && matches!(b.get(i + 1), Some(b'x' | b'b' | b'o')) {
                i += 2;
                while i < b.len() && ident(b[i]) {
                    i += 1;
                }
            } else {
                while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'_') {
                    i += 1;
                }
                if i + 1 < b.len() && b[i] == b'.' && b[i + 1].is_ascii_digit() {
                    int = false;
                    i += 1;
                    while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'_') {
                        i += 1;
                    }
                } else if i < b.len() && b[i] == b'.' && !matches!(b.get(i + 1), Some(b'.')) && !b.get(i + 1).is_some_and(|c| c.is_ascii_alphabetic() || *c == b'_') {
                    int = false;
                    i += 1;
                }
                if i < b.len() && (b[i] == b'e' || b[i] == b'E') && (b.get(i + 1).is_some_and(u8::is_ascii_digit) || (matches!(b.get(i + 1), Some(b'-' | b'+')) && b.get(i + 2).is_some_and(u8::is_ascii_digit))) {
                    int = false;
                    i += 2;
                    while i < b.len() && b[i].is_ascii_digit() {
                        i += 1;
                    }
                }
                let suffix = i;
                while i < b.len() && ident(b[i]) {
                    i += 1;
                }
                if code[suffix..i].starts_with('f') {
                    int = false;
                }
            }
            out.push((start, code[start..i].to_string(), int));
        } else {
            i += 1;
        }
    }
    out
}

/// Whether an integer literal is exempt by rule (1(b)): an index (`a[0]`, `w[0].1`), an index's
/// ± 1 (`(n - 1)`, `[i + 1]`, `insert(i + 1, ..)`), an array's length (`[f32; 3]`) or a range's
/// end (`0..n`).
fn exempt_by_rule(code: &str, at: usize, len: usize) -> bool {
    let b = code.as_bytes();
    let before: Vec<u8> = b[..at].iter().rev().copied().filter(|c| *c != b' ').take(3).collect();
    let after: Vec<u8> = b[at + len..].iter().copied().filter(|c| *c != b' ').take(3).collect();
    let operand = |c: Option<&u8>| c.is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b')' | b']'));
    // A tuple's field: `.1` after a value.
    if at > 0 && b[at - 1] == b'.' && operand(at.checked_sub(2).map(|k| &b[k])) {
        return true;
    }
    // An index: `[0]` after a value.
    if before.first() == Some(&b'[') && after.first() == Some(&b']') && operand(before.get(1)) {
        return true;
    }
    // An array's length: `; 3]`.
    if before.first() == Some(&b';') && after.first() == Some(&b']') {
        return true;
    }
    // A range's end whose other end is no number: `0..n`, `n..2`.
    if b[at + len..].starts_with(b"..") && !b.get(at + len + 2).is_some_and(u8::is_ascii_digit) {
        return true;
    }
    if at >= 2 && &b[at - 2..at] == b".." && !(at >= 3 && b[at - 3].is_ascii_digit()) {
        return true;
    }
    // An index's ± 1.
    &code[at..at + len] == "1" && matches!(before.first(), Some(b'+' | b'-')) && operand(before.get(1)) && matches!(after.first(), Some(b')' | b']' | b','))
}

/// Where `expr` stands whole in `text`: not inside a longer name or number (an expression that
/// begins or ends with a letter, a digit or `_` must not have one beside it there), so the row
/// `s.max(1e-3)` is not found inside `hs.max(1e-3)` (rev-fxb/1, finding 4).
fn occurrences(text: &str, expr: &str) -> Vec<usize> {
    let (b, e) = (text.as_bytes(), expr.as_bytes());
    let ident = |c: &u8| c.is_ascii_alphanumeric() || *c == b'_';
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(at) = text[from..].find(expr).map(|n| from + n) {
        let starts = !e.first().is_some_and(ident) || at == 0 || !ident(&b[at - 1]);
        let ends = !e.last().is_some_and(ident) || !b.get(at + e.len()).is_some_and(ident);
        if starts && ends {
            out.push(at);
        }
        from = at + 1;
    }
    out
}

/// What is wrong with a file's numbers (1(b)): a literal no guard row covers, a guard row whose
/// expression the file does not hold as many times as the row says, and a number in a template
/// that is not one of the structural forms. Empty when it holds.
fn literal_faults(file: &str, src: &str, guards: &[Guard]) -> Vec<String> {
    let lx = lex(src);
    let spans = exempt_spans(&lx);
    let inside = |at: usize| spans.iter().any(|(a, b)| (*a..*b).contains(&at));
    let line = |at: usize| src[..at].matches('\n').count() + 1;
    let lits: Vec<(usize, String, bool)> = literals(&lx.code).into_iter().filter(|(at, t, int)| !inside(*at) && !(*int && exempt_by_rule(&lx.code, *at, t.len()))).collect();
    let mut covered = vec![false; lits.len()];
    let mut faults = Vec::new();
    for (lit, expr, times, why) in guards {
        let at_all: Vec<usize> = occurrences(&lx.text, expr).into_iter().filter(|at| !inside(*at)).collect();
        if at_all.is_empty() {
            faults.push(format!("{file}: the guard row `{lit}` in `{expr}` ({why}) is no longer in the file"));
        } else if at_all.len() != *times {
            faults.push(format!("{file}: the guard row `{lit}` in `{expr}` ({why}) is in the file {} times, and the row says {times}", at_all.len()));
        }
        for at in at_all {
            for (k, (p, t, _)) in lits.iter().enumerate() {
                if (at..at + expr.len()).contains(p) && t == lit {
                    covered[k] = true;
                }
            }
        }
    }
    for (k, (at, t, _)) in lits.iter().enumerate() {
        if !covered[k] {
            let l = line(*at);
            faults.push(format!("{file}:{l}: the literal {t} is no guard row and no constant: `{}`", src.lines().nth(l - 1).unwrap_or("").trim()));
        }
    }
    for &(a, b, raw) in &lx.strings {
        if inside(a) {
            continue;
        }
        for f in template_faults(&src[a..b], raw) {
            faults.push(format!("{file}:{}: {f}", line(a)));
        }
    }
    faults
}

/// A template's text as JSON tokens: placeholders (`{name}`, `{}`) taken out as `P`, `{{` and
/// `}}` read as braces.
#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Open(u8),
    Close(u8),
    Comma,
    Colon,
    Str(String),
    Num(String),
    Word,
    P,
}

/// Whether the inside of a single `{..}` is a format placeholder: empty, a name or a position, each
/// with an optional `:spec`. Anything else (`{"emissive": 3.4}` in a string no `format!` fills) is
/// not taken out as a placeholder: the string is one the guard cannot read, and says so.
fn placeholder(inner: &str) -> bool {
    let arg = inner.split(':').next().unwrap_or("");
    let spec_ok = !inner.contains(['"', '{']);
    let name = arg.bytes().next().is_some_and(|c| c.is_ascii_alphabetic() || c == b'_') && arg.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_');
    spec_ok && (arg.is_empty() || arg.bytes().all(|c| c.is_ascii_digit()) || name)
}

fn tokens(s: &str, raw: bool) -> Option<Vec<Tok>> {
    let s = if raw { s.to_string() } else { s.replace("\\\"", "\"").replace("\\\\", "\\") };
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if s[i..].starts_with("{{") || s[i..].starts_with("}}") {
            out.push(if c == b'{' { Tok::Open(b'{') } else { Tok::Close(b'}') });
            i += 2;
        } else if c == b'{' {
            let end = s[i..].find('}')? + i;
            placeholder(&s[i + 1..end]).then_some(())?;
            out.push(Tok::P);
            i = end + 1;
        } else if c == b'[' || c == b'}' || c == b']' {
            out.push(if c == b'[' { Tok::Open(c) } else { Tok::Close(c) });
            i += 1;
        } else if c == b',' {
            out.push(Tok::Comma);
            i += 1;
        } else if c == b':' {
            out.push(Tok::Colon);
            i += 1;
        } else if c == b'"' {
            let mut j = i + 1;
            let mut t = String::new();
            while j < b.len() && b[j] != b'"' {
                if s[j..].starts_with("{{") || s[j..].starts_with("}}") {
                    t.push(b[j] as char);
                    j += 2;
                } else if b[j] == b'{' {
                    let end = s[j..].find('}')? + j;
                    placeholder(&s[j + 1..end]).then_some(())?;
                    j = end + 1;
                    t.push('P');
                } else {
                    let ch = s[j..].chars().next()?;
                    t.push(ch);
                    j += ch.len_utf8();
                }
            }
            out.push(Tok::Str(t));
            i = j + 1;
        } else if c == b'-' || c.is_ascii_digit() {
            let mut j = i + 1;
            while j < b.len() && (b[j].is_ascii_digit() || matches!(b[j], b'.' | b'e' | b'E' | b'+' | b'-')) {
                j += 1;
            }
            out.push(Tok::Num(s[i..j].to_string()));
            i = j;
        } else if c.is_ascii_alphabetic() {
            while i < b.len() && b[i].is_ascii_alphabetic() {
                i += 1;
            }
            out.push(Tok::Word);
        } else {
            i += 1;
        }
    }
    Some(out)
}

/// A template parsed leniently: a placeholder may stand for a value or for nothing (`{space}`).
#[derive(Debug)]
enum Node {
    Obj(Vec<(String, Node)>),
    Arr(Vec<Node>),
    Num(String),
    Other,
}

fn parse(t: &[Tok], i: &mut usize) -> Option<Node> {
    let skip_p = |i: &mut usize| {
        while t.get(*i) == Some(&Tok::P) {
            *i += 1;
        }
    };
    match t.get(*i)? {
        Tok::P | Tok::Str(_) | Tok::Word => {
            *i += 1;
            Some(Node::Other)
        }
        Tok::Num(n) => {
            *i += 1;
            Some(Node::Num(n.clone()))
        }
        Tok::Open(b'{') => {
            *i += 1;
            let mut f = Vec::new();
            loop {
                skip_p(i);
                match t.get(*i)? {
                    Tok::Close(b'}') => {
                        *i += 1;
                        return Some(Node::Obj(f));
                    }
                    Tok::Str(k) => {
                        let k = k.clone();
                        *i += 1;
                        (t.get(*i)? == &Tok::Colon).then_some(())?;
                        *i += 1;
                        f.push((k, parse(t, i)?));
                        skip_p(i);
                        if t.get(*i)? == &Tok::Comma {
                            *i += 1;
                        }
                    }
                    _ => return None,
                }
            }
        }
        Tok::Open(_) => {
            *i += 1;
            let mut a = Vec::new();
            loop {
                if t.get(*i)? == &Tok::Close(b']') {
                    *i += 1;
                    return Some(Node::Arr(a));
                }
                a.push(parse(t, i)?);
                if t.get(*i)? == &Tok::Comma {
                    *i += 1;
                }
            }
        }
        _ => None,
    }
}

/// A whole template string, value after value (rev-fxb/1, finding 1: a string may begin with a
/// placeholder, hold a fragment of members, `{space}, "emissive": 3.4`, or several objects): at its
/// top level, placeholders and commas between items, each item a value or a `"key": value`
/// member. `None` when any token is left that is none of these, so no number goes unread.
fn parse_all(t: &[Tok]) -> Option<Vec<(Option<String>, Node)>> {
    let mut out = Vec::new();
    let mut i = 0;
    loop {
        while matches!(t.get(i), Some(Tok::P | Tok::Comma)) {
            i += 1;
        }
        let Some(x) = t.get(i) else {
            return Some(out);
        };
        if let (Tok::Str(k), Some(Tok::Colon)) = (x, t.get(i + 1)) {
            let k = k.clone();
            i += 2;
            out.push((Some(k), parse(t, &mut i)?));
        } else {
            out.push((None, parse(t, &mut i)?));
        }
    }
}

/// The numbers of a template that are not one of 1(b)'s structural forms: every number of the
/// string, each in its context; a string with a number the guard cannot read is a fault by name.
fn template_faults(s: &str, raw: bool) -> Vec<String> {
    // A string that begins with a word other than JSON's own (`true`, `false`, `null`) is prose (a
    // source's words, a description), not a template, and is not read: so the guard has always
    // drawn the line, and 1(b) names it among the forms out of its sight.
    let word: String = s.trim_start().chars().take_while(char::is_ascii_alphabetic).collect();
    if !word.is_empty() && !matches!(word.as_str(), "true" | "false" | "null") {
        return Vec::new();
    }
    let Some(t) = tokens(s, raw) else {
        return if s.bytes().any(|c| c.is_ascii_digit()) { vec![format!("a string with a number the guard cannot read: {s:?}")] } else { Vec::new() };
    };
    if !t.iter().any(|x| matches!(x, Tok::Num(_))) {
        return Vec::new();
    }
    let Some(items) = parse_all(&t) else {
        return vec![format!("a string with a number the guard cannot read: {s:?}")];
    };
    let mut out = Vec::new();
    for (key, node) in &items {
        walk(node, key.as_deref(), &mut out);
    }
    out
}

fn walk(n: &Node, key: Option<&str>, out: &mut Vec<String>) {
    let is = |n: &Node, v: &str| matches!(n, Node::Num(x) if x == v);
    match n {
        Node::Obj(f) => {
            for (k, v) in f {
                walk(v, Some(k), out);
            }
        }
        Node::Num(x) => {
            if !(key == Some("fps") && x == "0") {
                out.push(format!("the number {x} in a template (at {}) is no structural form: write a placeholder bound to a constant", key.unwrap_or("a list")));
            }
        }
        Node::Arr(a) => {
            if key == Some("direction") && a.len() == 3 && is(&a[0], "0") && is(&a[1], "1") && is(&a[2], "0") {
                return;
            }
            if key == Some("rotation_deg") && a.len() == 2 && is(&a[0], "0") && is(&a[1], "360") {
                return;
            }
            if matches!(key, Some("gravity" | "offset")) && a.len() == 3 {
                for (k, x) in a.iter().enumerate() {
                    if !(k != 1 && is(x, "0")) {
                        walk(x, key, out);
                    }
                }
                return;
            }
            let curve = !a.is_empty() && a.iter().all(|x| matches!(x, Node::Arr(p) if p.len() == 2));
            if curve {
                let last = a.len() - 1;
                for (k, x) in a.iter().enumerate() {
                    if let Node::Arr(p) = x {
                        let end = k == 0 || k == last;
                        if !((k == 0 && is(&p[0], "0")) || (k == last && is(&p[0], "1"))) {
                            walk(&p[0], key, out);
                        }
                        if !(key == Some("alpha") && end && is(&p[1], "0")) {
                            walk(&p[1], key, out);
                        }
                    }
                }
                return;
            }
            for x in a {
                walk(x, key, out);
            }
        }
        Node::Other => {}
    }
}

/// The text the guard reads, with a seed applied when the seeded build asks for one (the seeded
/// run of B's test 2 changes the file's text as a builder's edit would).
fn as_read(file: &str, src: &str) -> String {
    let mut s = src.to_string();
    if let Ok(seed) = std::env::var("SPECULA_FX_SEED") {
        let (from, to) = match (file, seed.as_str()) {
            // 26.0 written back in Rust in place of `fire.flames.rate`.
            ("fire.rs", "b2a") => ("r(FLAMES_RATE.one() * nf", "r(26.0 * nf"),
            // `"emissive": 3.4` written back in a template, the constant's own value.
            ("fire.rs", "b2b") => ("\"emissive\": {f_em}", "\"emissive\": 3.4"),
            // A guard row whose expression the file no longer has (the smoothstep's polynomial
            // written another way).
            ("fire.rs", "b2c") => ("t * t * (3.0 - 2.0 * t)", "t * t * (3.0 - t * 2.0)"),
            _ => return s,
        };
        assert!(s.contains(from), "the seed {seed} finds its line");
        s = s.replacen(from, to, 1);
    }
    s
}

/// B's test 2: `fire.rs` and `heat.rs` write no number of the model as a literal, in Rust or in a
/// template (1(b)).
#[test]
fn the_composers_write_no_number_of_the_model() {
    let mut faults = literal_faults("fire.rs", &as_read("fire.rs", FIRE_RS), FIRE_GUARDS);
    faults.extend(literal_faults("heat.rs", &as_read("heat.rs", HEAT_RS), HEAT_GUARDS));
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}

/// The guard's own cases: each fault 1(b) names is found in a small text, and what it allows is
/// allowed.
#[test]
fn the_literal_guard_finds_what_1b_names() {
    let ok = "fn f() { let r = |x: f64| dmath::round_f64(x * 1000.0) / 1000.0; let a = v[0]; let w = [1.0f32; 3]; for i in 0..n {} }\nconst K: Constant = Constant { name: \"k\", values: &[26.0] };\n";
    let rows: &[Guard] = &[("1000.0", "round_f64(x * 1000.0) / 1000.0", 1, "r"), ("1.0f32", "[1.0f32; 3]", 1, "w")];
    assert_eq!(literal_faults("t", ok, rows), Vec::<String>::new());
    // A number of the model in Rust.
    assert!(literal_faults("t", &ok.replace("v[0]", "v[0] * 26.0"), rows).iter().any(|f| f.contains("the literal 26.0")));
    // A guard row the file no longer has.
    assert!(literal_faults("t", ok, &[rows[0], rows[1], ("2.0", "x * 2.0", 1, "gone")]).iter().any(|f| f.contains("no longer in the file")));
    // A guard row's expression held more or fewer times than the row says (rev-fxb/1, finding 4),
    // and an expression found only where it stands whole.
    let twice = ok.replace("let a = v[0];", "let a = v[0]; let q = dmath::round_f64(x * 1000.0) / 1000.0;");
    assert!(literal_faults("t", &twice, rows).iter().any(|f| f.contains("is in the file 2 times, and the row says 1")));
    assert!(literal_faults("t", ok, &[("1000.0", "round_f64(x * 1000.0) / 1000.0", 2, "r"), rows[1]]).iter().any(|f| f.contains("is in the file 1 times, and the row says 2")));
    let longer = "fn f() { let a = s.max(1e-3); let b = hs.max(1e-3); }";
    assert!(literal_faults("t", longer, &[("1e-3", "s.max(1e-3)", 1, "floor")]).iter().any(|f| f.contains("the literal 1e-3")), "`s.max(1e-3)` is not found inside `hs.max(1e-3)`");
    // The review's case: the row `(2.0 * radius` also met inside a model's 0.5 × radius.
    let f = fire_with("l_r = r(LICKS_DISC.one() * radius),", "l_r = r(radius * radius / (2.0 * radius)),");
    assert!(f.iter().any(|f| f.contains("`(2.0 * radius`") && f.contains("2 times, and the row says 1")), "{f:?}");
    // A `#[cfg(test)]` item ends where the item does (rev-fxb/1, finding 2): a test item with no
    // brace exempts nothing after it; a test `fn` and a test `mod` end at their closing braces.
    let after_test = |item: &str| literal_faults("t", &format!("#[cfg(test)]\n{item}\nfn make() {{ let r = 30.0; }}\n"), &[]);
    for item in ["const _X: () = ();", "use std::fmt;", "#[allow(dead_code)]\nconst _Y: [u8; 2] = [1, 2];", "fn t() { let x = 5.0; }", "mod tests { fn a() { let y = 7.0; } }"] {
        let faults = after_test(item);
        assert!(faults.iter().any(|f| f.contains("the literal 30.0")), "{item}: {faults:?}");
        assert_eq!(faults.len(), 1, "{item}: only make's number: {faults:?}");
    }
    // The review's case, in fire.rs itself: `#[cfg(test)] const _X: () = ();` before `fn make`,
    // and 30.0 written back into `make`.
    let fire = FIRE_RS.replacen("fn make(ctx: &Ctx) -> Made {", "#[cfg(test)]\nconst _X: () = ();\nfn make(ctx: &Ctx) -> Made {", 1).replacen("bed_rate = r(BED_RATE.one() * n),", "bed_rate = r(30.0 * n),", 1);
    assert!(fire.contains("#[cfg(test)]\nconst _X") && fire.contains("r(30.0 * n)"));
    assert!(literal_faults("fire.rs", &fire, FIRE_GUARDS).iter().any(|f| f.contains("the literal 30.0")));
    // A template's number, and its structural forms.
    let t = |s: &str| template_faults(s, true);
    assert!(t(r#"{{"emissive": 3.4}}"#)[0].contains("3.4"));
    assert!(t(r#"{{"direction": [0, 1, 0], "gravity": [0, {g}, 0], "rotation_deg": [0, 360], "fps": 0, "alpha": [[0, 0], [{a}, {b}], [1, 0]], "color": [[0, "{c}"], [1, "{d}"]]}}"#).is_empty());
    assert!(!t(r#"{{"alpha": [[0, 0], [0.5, {b}], [1, 0]]}}"#).is_empty(), "a key's place inside a curve is a placeholder");
    assert!(!t(r#"{{"size": [[0, 0], [1, {b}]]}}"#).is_empty(), "a size's end value 0 is no structural form (alpha's alone)");
    assert!(!t(r#"{{"flipbook": {{"cols": 4, "rows": {r}}}}}"#).is_empty());
    assert!(t(r#"{{"priority": {pri}{space}}}"#).is_empty(), "a placeholder that stands for nothing is read");
    // Every value of a string is read, not only its first (rev-fxb/1, finding 1): the review's two
    // strings, a fragment that begins with a placeholder and two objects in one string.
    let tail = t(r#"{space}, "emissive": 3.4, "priority": 2"#);
    assert!(tail.iter().any(|f| f.contains("3.4")) && tail.iter().any(|f| f.contains("number 2 ")), "{tail:?}");
    assert!(t(r##"{{"name": "x"}}, {{"name": "y", "emissive": 3.4}}"##).iter().any(|f| f.contains("3.4")));
    assert!(t(r#", "space": "world""#).is_empty(), "fire's own fragment, with no number");
    assert!(t(r#"true, "emissive": 3.4"#).iter().any(|f| f.contains("3.4")), "JSON's own words begin a template");
    assert!(t("E3: a count held under one instance's fill at 8 m").is_empty(), "prose, which begins with a word, is not read");
    assert!(t(r#"{{"a": {x}}} {{"b": {y}}}"#).is_empty(), "two objects of placeholders");
    // What the guard cannot read fails by name, never passes: a token left over, and a brace
    // that is no placeholder in a string no `format!` fills.
    assert!(t(r#"{{"a": 1}} ]"#)[0].contains("cannot read"));
    assert!(t(r#"{"emissive": 3.4}"#)[0].contains("cannot read"));
    assert!(t(r#"{{"x": "{"} 3"}}"#).iter().any(|f| f.contains("cannot read")));
    // The two strings, written into fire.rs as the review wrote them.
    for s in [r##"let _tail = format!(r#"{space}, "emissive": 3.4, "priority": 2"#);"##, r###"let _two = format!(r##"{{"name": "x"}}, {{"name": "y", "emissive": 3.4}}"##);"###] {
        let f = fire_with("let k = a.num(\"embers\");", &format!("let k = a.num(\"embers\"); {s}"));
        assert!(f.iter().any(|f| f.contains("3.4")), "{s}: {f:?}");
    }
}

/// The guard's faults on `fire.rs` with one edit (the edit's text must be in the file once), and
/// `heat.rs` as it is.
fn fire_with(from: &str, to: &str) -> Vec<String> {
    assert_eq!(FIRE_RS.matches(from).count(), 1, "the edit finds its line: {from}");
    let mut f = literal_faults("fire.rs", &FIRE_RS.replacen(from, to, 1), FIRE_GUARDS);
    f.extend(literal_faults("heat.rs", HEAT_RS, HEAT_GUARDS));
    f
}

// ---------------------------------------------------------------------------------------------
// Every constant sourced and listed (B's test 3).

/// The `name`s of the `Constant` initialisers a file defines.
fn defined_constants(src: &str) -> Vec<String> {
    let lx = lex(src);
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(at) = lx.text[from..].find("Constant {").map(|n| from + n) {
        let open = at + "Constant ".len();
        let end = closing(&lx.code, open);
        let body = &lx.text[open..end];
        let name = body.split("name:").nth(1).and_then(|r| r.split('"').nth(1)).unwrap_or_else(|| panic!("a Constant without a name at byte {at}"));
        out.push(name.to_string());
        from = end;
    }
    out
}

/// What is wrong with an entry's constants: an `Unsourced` one, one without values or with a
/// number that is not finite, a name not of the entry's (or the cooling model's) or named twice.
fn constant_faults(e: &Entry) -> Vec<String> {
    let mut out = Vec::new();
    for (k, c) in e.constants.iter().enumerate() {
        if c.source == Source::Unsourced {
            out.push(format!("{}: unsourced", c.name));
        }
        if c.values.is_empty() || c.values.iter().any(|v| !v.is_finite()) {
            out.push(format!("{}: a constant has values, each finite: {:?}", c.name, c.values));
        }
        let ok_name = c.name.starts_with(&format!("{}.", e.name)) || c.name.starts_with("heat.");
        if !ok_name || c.name.split('.').count() < 3 && !c.name.starts_with("heat.") {
            out.push(format!("{}: not a mechanical name of {}", c.name, e.name));
        }
        if e.constants[..k].iter().any(|d| d.name == c.name) {
            out.push(format!("{}: named twice", c.name));
        }
    }
    out
}

/// B's test 3: every constant has a source other than `Unsourced`, values and a unit, and every
/// `Constant` `fire.rs` and `heat.rs` define is in fire's `constants` (A's unsourced list, test 4,
/// covers constants too: `tests.rs`, `unsourced_of`).
#[test]
fn every_constant_is_sourced_and_listed() {
    let fire = entry("fire").unwrap();
    assert!(!fire.constants.is_empty());
    assert_eq!(constant_faults(fire), Vec::<String>::new());
    let listed: Vec<&str> = fire.constants.iter().map(|c| c.name).collect();
    for (file, src) in [("fire.rs", FIRE_RS), ("heat.rs", HEAT_RS)] {
        let defined = defined_constants(src);
        assert!(!defined.is_empty(), "{file} defines constants");
        for d in &defined {
            assert!(listed.contains(&d.as_str()), "{file} defines {d}, which is not in fire's constants");
        }
    }
    for e in entries() {
        assert_eq!(constant_faults(e), Vec::<String>::new(), "{}", e.name);
    }
}

// ---------------------------------------------------------------------------------------------
// The constants pages and the owed rows (1(e); B's test 4).

/// What is wrong with an entry's owed rows: one that shares a name with a constant of its entry,
/// or whose `replaces` names no constant of its entry (or names the row itself).
fn owed_faults(e: &Entry) -> Vec<String> {
    let mut out = Vec::new();
    for o in e.owed {
        if e.constants.iter().any(|c| c.name == o.name) {
            out.push(format!("{}: an owed row shares its name with a constant", o.name));
        }
        if let Some(r) = o.replaces {
            if r == o.name || !e.constants.iter().any(|c| c.name == r) {
                out.push(format!("{}: replaces {r}, which is no constant of {}", o.name, e.name));
            }
        }
    }
    out
}

/// Every page of an entry's constants, by following `next_cursor` from 0.
fn pages(e: &Entry) -> Vec<Json> {
    let mut out = Vec::new();
    let mut cursor = 0;
    loop {
        let page = catalogue::constants(e, cursor);
        let next = page.get("next_cursor").and_then(Json::as_u64);
        out.push(page);
        match next {
            Some(n) => {
                assert!(n as usize > cursor, "the cursor moves on");
                cursor = n as usize;
            }
            None => return out,
        }
        assert!(out.len() < 64, "the pages end");
    }
}

/// B's test 4: fire's pages, followed by their cursors, list every constant once, in order, and
/// then `fire.law.flame_length_ref` as owed with its `what` and `by`; each page is at most
/// [`MAX_ROWS_BYTES`]; no owed row shares a name with a constant of its entry, and a `replaces`
/// names a constant of its entry.
#[test]
fn the_constants_pages_list_every_constant_and_then_the_owed_rows() {
    let fire = entry("fire").unwrap();
    let pages = pages(fire);
    let (mut consts, mut owed) = (Vec::new(), Vec::new());
    for p in &pages {
        let s = p.to_string();
        assert!(s.len() <= MAX_ROWS_BYTES, "a page is {} bytes", s.len());
        assert_eq!(p.get("total").and_then(Json::as_u64), Some((fire.constants.len() + fire.owed.len()) as u64));
        consts.extend(p.get("constants").and_then(Json::as_array).unwrap().iter().map(|l| l.as_str().unwrap().to_string()));
        if let Some(o) = p.get("owed").and_then(Json::as_array) {
            owed.extend(o.iter().map(|l| l.as_str().unwrap().to_string()));
        }
    }
    let want: Vec<String> = fire.constants.iter().map(catalogue::constant_line).collect();
    assert_eq!(consts, want, "every constant once, in order");
    assert_eq!(owed.len(), 1, "fire's one owed row, after its constants: {owed:?}");
    let o = fire.owed.iter().find(|o| o.name == "fire.law.flame_length_ref").expect("fire owes fire.law.flame_length_ref");
    assert!(owed[0].starts_with("fire.law.flame_length_ref owed m: ") && owed[0].contains(o.what) && owed[0].contains("(by item L; replaces none)"), "{}", owed[0]);
    assert!(pages.len() >= 2, "fire's constants are more than a page: {} pages", pages.len());
    // The page's line, exactly, for one constant (1(e)'s form).
    let rate = fire.constants.iter().find(|c| c.name == "fire.flames.rate").unwrap();
    assert_eq!(catalogue::constant_line(rate), "fire.flames.rate 26 /s × nf / √max(√L, 1) × (1 − b) own");
    // `full` lists the owed rows; the short answer does not.
    let f = crate::table::find("fire").unwrap();
    let full = catalogue::describe(&f, &crate::Args::defaults(&f), None, true).unwrap();
    assert_eq!(full.get("owed").and_then(Json::as_array).map(<[Json]>::len), Some(1));
    assert!(catalogue::describe(&f, &crate::Args::defaults(&f), None, false).unwrap().get("owed").is_none());
    for e in entries() {
        assert_eq!(owed_faults(e), Vec::<String>::new(), "{}", e.name);
    }
}

/// The owed rows' rule holds by its own cases: a row named as a constant, and a `replaces` that
/// names no constant of the entry, are each found.
#[test]
fn an_owed_row_never_shares_a_constants_name_and_replaces_one_of_its_own() {
    use crate::table::{Owed, Unit};
    let fire = entry("fire").unwrap();
    let named: &'static [Owed] = Box::leak(Box::new([Owed { name: "fire.flames.rate", unit: Unit::PerSecond, what: "x", by: "item L", replaces: None }]));
    let bad = Entry { owed: named, ..*fire };
    assert!(owed_faults(&bad)[0].contains("shares its name"));
    let replaces: &'static [Owed] = Box::leak(Box::new([Owed { name: "fire.law.x", unit: Unit::Metres, what: "x", by: "item L", replaces: Some("fire.law.x_provisional") }]));
    let bad = Entry { owed: replaces, ..*fire };
    assert!(owed_faults(&bad)[0].contains("no constant of fire"));
    let good: &'static [Owed] = Box::leak(Box::new([Owed { name: "fire.law.y", unit: Unit::Metres, what: "x", by: "item L", replaces: Some("fire.flames.rate") }]));
    assert!(owed_faults(&Entry { owed: good, ..*fire }).is_empty());
}
