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

/// Spans exempt from the guard, by the needle that opens them: in `fire.rs` the entry's own
/// `Entry`/`Arg` table and its narrowed range (their numbers are the arguments', which carry
/// `Arg.source` and `range_from`: 1(a)). The choice to read the narrowing's two items (added by
/// F1, after the text) as part of the argument table is the builder's. An initialiser of a
/// `Constant` (its literals are the constant's values) is exempt too, but only inside a `const` or
/// `static` item of the file's top level: [`CONSTANT_OPENER`].
const EXEMPT_OPENERS: &[&str] = &["pub(crate) const ENTRIES: &[Entry] = &[", "const UNLIT_SIZE: Narrowed = Narrowed {"];
/// The opener of a `Constant`'s initialiser, exempt only at item level (rev-fxb/1, finding 3): an
/// inline `Constant { .. }` inside a function's body is read as any other code.
const CONSTANT_OPENER: &str = "Constant {";
/// Statements exempt to their `;` (the narrowed range's bound, read by `UNLIT_SIZE`).
const EXEMPT_STATEMENTS: &[&str] = &["pub(crate) const UNLIT_SIZE_MAX: f64 ="];
/// What the guard lets `fire.rs` and `heat.rs` read of another file's numbers (item 5(a) of
/// rev-fxb/1's fixes): a limit of Scintilla's or the core's, by the path the file writes, with why.
/// A numeric `const` or `static` declared in any other file of this crate, or an all-capitals
/// item of Scintilla's or the core's (a path whose first segment is one of [`OTHER_HEADS`]), that
/// the two files read and that is not listed here fails the guard. (A `Constant` is not numeric:
/// it is read by its name, as the model's.)
const LIMITS_READ: &[(&str, &str)] = &[
    ("fx::MAX_LIFETIME", "Scintilla's longest particle life: hold() holds each emitter to it, and says so"),
    ("fx::MAX_SPEED", "Scintilla's fastest particle: hold() holds each emitter to it, and says so"),
    ("fx::MAX_SIZE", "Scintilla's largest particle: hold() holds each emitter to it, and says so"),
    ("fx::MAX_DRAG", "Scintilla's most drag: hold() holds each emitter to it, and says so"),
    ("fx::MAX_RATE", "Scintilla's most particles a second: hold() holds each emitter to it, and says so"),
    ("fx::MAX_EXTENT", "Scintilla's widest spawn shape: hold() holds each emitter to it, and says so"),
];
/// The first segments of a path into Scintilla or the core, as the two files write them.
const OTHER_HEADS: &[&str] = &["fx", "specula_scintilla", "specula_core", "dmath"];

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

/// The `const` and `static` items of a file, each with whether it is at the file's top level
/// (outside every brace): the keyword first on its line but for a `pub` or `pub(..)`; a `const fn`
/// is no such item. An initialiser of a `Constant` is exempt only inside a top-level one
/// (rev-fxb/1, finding 3: inside a function's body it hid a number).
fn const_items(code: &str) -> Vec<(usize, usize, bool)> {
    let b = code.as_bytes();
    let mut out = Vec::new();
    let (mut depth, mut k) = (0i32, 0);
    while k < b.len() {
        let rest = &code[k..];
        let line = code[..k].rsplit('\n').next().unwrap_or("").trim();
        let first = line.is_empty() || line == "pub" || (line.starts_with("pub(") && line.ends_with(')'));
        if let Some(kw) = ["const ", "static "].into_iter().find(|kw| rest.starts_with(kw)) {
            if first && !rest[kw.len()..].trim_start().starts_with("fn ") {
                let end = item_end(code, k);
                out.push((k, end, depth == 0));
                k = end;
                continue;
            }
        }
        match b[k] {
            b'{' => depth += 1,
            b'}' => depth -= 1,
            _ => {}
        }
        k += 1;
    }
    out
}

/// The spans the guard does not read: [`EXEMPT_OPENERS`]' and [`EXEMPT_STATEMENTS`]' spans, each
/// `#[cfg(test)]` item, and each `Constant`'s initialiser inside a top-level `const` or `static`.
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
    let items: Vec<(usize, usize)> = const_items(&lx.code).into_iter().filter(|(_, _, top)| *top).map(|(a, b, _)| (a, b)).collect();
    let mut from = 0;
    while let Some(at) = lx.code[from..].find(CONSTANT_OPENER).map(|n| from + n) {
        if items.iter().any(|(a, b)| (*a..*b).contains(&at)) {
            out.push((at, closing(&lx.code, at + CONSTANT_OPENER.len() - 1) + 1));
        }
        from = at + CONSTANT_OPENER.len();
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

/// Each use of the standard library's mathematical constants in `code`, by its byte and its text
/// from `f64::consts` or `f32::consts` to the constant's name (`f64::consts::PI`; a bare
/// `f64::consts`, as in a `use`, alone): written with `std::`, `core::` or neither, imported or
/// not, each is one.
fn std_consts(code: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    for head in ["f64::consts", "f32::consts"] {
        let mut from = 0;
        while let Some(at) = code[from..].find(head).map(|n| from + n) {
            let mut end = at + head.len();
            if code[end..].starts_with("::") {
                end += 2 + code[end + 2..].find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).unwrap_or(code.len() - end - 2);
            }
            out.push((at, code[at..end].to_string()));
            from = at + head.len();
        }
    }
    out
}

/// The paths a file reads that name a number another file declares (item 5(a) of rev-fxb/1's
/// fixes): each identifier of `others`' numeric `const`s and `static`s (a name the file declares
/// itself is its own), and each all-capitals item reached by a path whose first segment is one of
/// [`OTHER_HEADS`] (`fx::MAX_SIZE`). Any not in [`LIMITS_READ`] (by the path as written, or by
/// the bare name for one of this crate's) is a fault.
fn foreign_faults(file: &str, src: &str, others: &[(String, String)], allowed: &[(&str, &str)]) -> Vec<String> {
    let lx = lex(src);
    let tests = test_spans(&lx.code);
    let code = lx.code.as_str();
    let b = code.as_bytes();
    let ident = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    let line = |at: usize| src[..at].matches('\n').count() + 1;
    let own = item_names(src);
    let declared: Vec<(&str, String)> = others.iter().flat_map(|(p, s)| numeric_consts_any(s).into_iter().map(move |n| (p.as_str(), n))).filter(|(_, n)| !own.contains(n)).collect();
    let mut faults = Vec::new();
    let mut k = 0;
    while k < b.len() {
        if !ident(b[k]) || (k > 0 && ident(b[k - 1])) {
            k += 1;
            continue;
        }
        let end = k + code[k..].find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).unwrap_or(code.len() - k);
        let word = &code[k..end];
        // The path before the word, segment by segment (`fx::`, `specula_scintilla::effect::`).
        let mut start = k;
        while start >= 2 && &code[start - 2..start] == "::" {
            let s = code[..start - 2].rfind(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).map_or(0, |n| n + 1);
            start = s;
        }
        let path = &code[start..end];
        let head = path.split("::").next().unwrap_or("");
        let caps = word.len() > 1 && word.bytes().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'_') && word.bytes().next().is_some_and(|c| c.is_ascii_uppercase());
        let in_test = tests.iter().any(|(a, z)| (*a..*z).contains(&k));
        if !in_test && caps {
            if path.contains("::") && OTHER_HEADS.contains(&head) {
                if !allowed.iter().any(|(p, _)| *p == path) {
                    faults.push(format!("{file}:{}: reads `{path}`, a number of Scintilla's or the core's no row of LIMITS_READ lists", line(k)));
                }
            } else if let Some((other, _)) = declared.iter().find(|(_, n)| n == word) {
                if !allowed.iter().any(|(p, _)| *p == word) {
                    faults.push(format!("{file}:{}: reads `{word}`, a number {other} declares as a `const`, not a `Constant`", line(k)));
                }
            }
        }
        k = end;
    }
    faults
}

/// The numeric types a `const` may hold (item 5(a)): a number, or an array, slice or tuple of them.
const NUMERIC: &[&str] = &["f32", "f64", "u8", "u16", "u32", "u64", "u128", "usize", "i8", "i16", "i32", "i64", "i128", "isize"];

/// The names of a file's own `const` and `static` items, of any type: a name the file declares is
/// its own, whatever another file declares under it.
fn item_names(src: &str) -> Vec<String> {
    let lx = lex(src);
    const_items(&lx.code).into_iter().filter_map(|(a, z, _)| lx.code[a..z].split(':').next().and_then(|h| h.split_whitespace().last()).map(str::to_string)).collect()
}

/// The names of a file's numeric `const`s and `static`s, at any depth (an associated one too),
/// outside its `#[cfg(test)]` items.
fn numeric_consts_any(src: &str) -> Vec<String> {
    let lx = lex(src);
    let tests = test_spans(&lx.code);
    let mut out = Vec::new();
    for (a, z, _) in const_items(&lx.code) {
        if tests.iter().any(|(x, y)| (*x..*y).contains(&a)) {
            continue;
        }
        let item = &lx.code[a..z];
        let (Some(colon), Some(eq)) = (item.find(':'), item.find('=')) else {
            continue;
        };
        if eq < colon {
            continue;
        }
        let name = item[..colon].split_whitespace().last().unwrap_or("").to_string();
        let ty: String = item[colon + 1..eq].chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { ' ' }).collect();
        let words: Vec<&str> = ty.split_whitespace().filter(|w| !w.bytes().all(|c| c.is_ascii_digit()) && *w != "static" && *w != "mut").collect();
        if !words.is_empty() && words.iter().all(|w| NUMERIC.contains(w)) {
            out.push(name);
        }
    }
    out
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
    let mut lits: Vec<(usize, String, bool)> = literals(&lx.code).into_iter().filter(|(at, t, int)| !inside(*at) && !(*int && exempt_by_rule(&lx.code, *at, t.len()))).collect();
    // The standard library's constants (`std::f64::consts::PI`), each read as a literal a guard
    // row must cover (item 5(b) of rev-fxb/1's fixes).
    lits.extend(std_consts(&lx.code).into_iter().filter(|(at, _)| !inside(*at)).map(|(at, t)| (at, t, false)));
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
    let (fire, heat) = (as_read("fire.rs", FIRE_RS), as_read("heat.rs", HEAT_RS));
    let mut faults = literal_faults("fire.rs", &fire, FIRE_GUARDS);
    faults.extend(literal_faults("heat.rs", &heat, HEAT_GUARDS));
    let files = crate_files();
    let others = |me: &str| -> Vec<(String, String)> { files.iter().filter(|(p, _)| p != me).cloned().collect() };
    faults.extend(foreign_faults("fire.rs", &fire, &others("entries/fire.rs"), LIMITS_READ));
    faults.extend(foreign_faults("heat.rs", &heat, &others("heat.rs"), LIMITS_READ));
    for (path, why) in LIMITS_READ {
        if !lex(&fire).code.contains(path) && !lex(&heat).code.contains(path) {
            faults.push(format!("the row `{path}` of LIMITS_READ ({why}) is read by neither file"));
        }
    }
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}

/// Item 5 of rev-fxb/1's fixes, by its own cases: a numeric `const` of another file of the crate
/// read where a `Constant` belongs is found (bare, or by a path into the crate), a listed limit and
/// a `Constant` are not, a name the file declares itself is its own; an item of Scintilla's or the
/// core's read and not listed is found; the standard library's constants need a guard row.
#[test]
fn a_number_from_another_file_or_the_standard_library_is_found() {
    let others = vec![("catalogue.rs".to_string(), "pub const MAX_ROWS: usize = 64;\npub const ROWS: Source = Source::Own(\"x\");\nimpl X {\n    pub const CELLS: [f32; 2] = [1.0, 2.0];\n}\n".to_string())];
    let reads = |src: &str| foreign_faults("t", src, &others, &[("fx::MAX_SIZE", "a limit")]);
    assert!(reads("fn f() { let n = MAX_ROWS; }").iter().any(|f| f.contains("`MAX_ROWS`, a number catalogue.rs declares")));
    assert!(reads("fn f() { let n = crate::catalogue::MAX_ROWS; }").iter().any(|f| f.contains("`MAX_ROWS`")));
    assert!(reads("fn f() { let n = X::CELLS[0]; }").iter().any(|f| f.contains("`CELLS`")), "an associated const");
    assert!(reads("fn f() { let s = ROWS; let m = fx::MAX_SIZE; }").is_empty(), "a `Source` is no number; a listed limit is allowed");
    assert!(reads("const MAX_ROWS: f64 = 1.0;\nfn f() { let n = MAX_ROWS; }").is_empty(), "the file's own name");
    assert!(reads("#[cfg(test)]\nmod t { fn f() { let n = MAX_ROWS; } }").is_empty(), "a test's read");
    assert!(reads("fn f() { let m = fx::MAX_SPEED; }").iter().any(|f| f.contains("`fx::MAX_SPEED`")));
    assert!(reads("use specula_scintilla::effect::MAX_RATE;").iter().any(|f| f.contains("MAX_RATE")));
    assert!(foreign_faults("t", "fn f() { let n = MAX_ROWS; }", &others, &[("MAX_ROWS", "a limit")]).is_empty(), "a crate const listed by its name");
    // The standard library's constants: each needs a guard row, `use` included.
    let pi = "fn f() { let a = std::f64::consts::PI / 2.0; }";
    assert!(literal_faults("t", pi, &[("2.0", "PI / 2.0", 1, "half")]).iter().any(|f| f.contains("f64::consts::PI")));
    assert!(literal_faults("t", pi, &[("2.0", "PI / 2.0", 1, "half"), ("f64::consts::PI", "std::f64::consts::PI / 2.0", 1, "a right angle")]).is_empty());
    assert!(literal_faults("t", "use core::f32::consts::TAU;\nfn f() { let a = TAU; }", &[]).iter().any(|f| f.contains("f32::consts::TAU")));
    assert!(literal_faults("t", "use std::f64::consts;\nfn f() { let a = consts::E; }", &[]).iter().any(|f| f.contains("f64::consts")));
}

/// The 24 forms of rev-fxb/1's table, each written into `fire.rs` (or `heat.rs`) in place of a
/// constant's read: the guard finds each it was fixed to find, and the forms it does not see by
/// design (1(b): it is a net for a number written back by habit, not a proof against one hidden on
/// purpose) still pass, so that a change that starts seeing one is noticed.
#[test]
fn the_reviews_forms_are_caught_or_not_seen_by_design() {
    let anchor = "bed_rate = r(BED_RATE.one() * n),";
    let embers = "let k = a.num(\"embers\");";
    let files = crate_files();
    let others: Vec<(String, String)> = files.iter().filter(|(p, _)| p != "entries/fire.rs").cloned().collect();
    let guard = |fire: &str, heat: &str| {
        let mut f = literal_faults("fire.rs", fire, FIRE_GUARDS);
        f.extend(literal_faults("heat.rs", heat, HEAT_GUARDS));
        f.extend(foreign_faults("fire.rs", fire, &others, LIMITS_READ));
        f
    };
    let edit = |from: &str, to: &str| {
        assert_eq!(FIRE_RS.matches(from).count(), 1, "{from}");
        FIRE_RS.replacen(from, to, 1)
    };
    assert!(guard(FIRE_RS, HEAT_RS).is_empty(), "the files as they are");
    let caught: &[(&str, String, &str)] = &[
        ("F1 30.0 written back", edit(anchor, "bed_rate = r(30.0 * n),"), HEAT_RS),
        ("F2 a hex literal", edit(anchor, "bed_rate = r(f64::from(0x1E_u8) * n),"), HEAT_RS),
        ("F3 an exponent", edit(anchor, "bed_rate = r(3e1 * n),"), HEAT_RS),
        ("F4 an integer cast", edit(anchor, "bed_rate = r(30 as f64 * n),"), HEAT_RS),
        ("F5 a negated literal", edit(anchor, "bed_rate = r(-(-30.0) * n),"), HEAT_RS),
        ("F6 an f32 suffix", edit(anchor, "bed_rate = r(f64::from(30f32) * n),"), HEAT_RS),
        ("F12 the standard library's constants", edit(anchor, "bed_rate = r(std::f64::consts::E.powf(std::f64::consts::LN_10 + std::f64::consts::LN_2 + std::f64::consts::LN_2.sqrt()) * n),"), HEAT_RS),
        ("F13 a number in a format argument", edit(anchor, "bed_rate = format!(\"{:.1}\", 30.0),"), HEAT_RS),
        ("F14 an index's ± 1 beside a count", edit(anchor, "bed_rate = r((BED_RATE.values.len() + 30 - 1) as f64 * n),"), HEAT_RS),
        ("F15 an inline Constant with a listed name", edit(anchor, "bed_rate = r(Constant { name: \"fire.bed.rate\", values: &[31.0], unit: Unit::PerSecond, times: \"n\", source: E3 }.one() * n),"), HEAT_RS),
        ("F16 a number parsed from a string that begins with a digit", edit(anchor, "bed_rate = r(\"30\".parse::<f64>().unwrap() * n),"), HEAT_RS),
        ("F17 a guard row's expression met again", edit("l_r = r(LICKS_DISC.one() * radius),", "l_r = r(radius * radius / (2.0 * radius)),"), HEAT_RS),
        ("F18 #[cfg(test)] const before make, 30.0 in make", edit("fn make(ctx: &Ctx) -> Made {", "#[cfg(test)]\nconst _HELD: () = ();\nfn make(ctx: &Ctx) -> Made {").replacen(anchor, "bed_rate = r(30.0 * n),", 1), HEAT_RS),
        ("F19 a template that begins with a placeholder", edit(embers, "let k = a.num(\"embers\"); let _tail = format!(r#\"{space}, \"emissive\": 3.4, \"priority\": 2\"#);"), HEAT_RS),
        ("F20 a second object in one template", edit(embers, "let k = a.num(\"embers\"); let _two = format!(r##\"{{\"name\": \"x\"}}, {{\"name\": \"y\", \"emissive\": 3.4}}\"##);"), HEAT_RS),
        ("F21 \"emissive\": 3.4 written into the flames' template", edit("\"emissive\": {f_em}", "\"emissive\": 3.4"), HEAT_RS),
        ("F22 a floor hs.max(1e-3) beside the row s.max(1e-3)", edit("let hs = pw(h, PUFF_EXP.one());", "let hs = pw(h, PUFF_EXP.one()).max(1e-3);"), HEAT_RS),
        ("F25 a numeric const of another file", edit(anchor, "bed_rate = r(crate::catalogue::MAX_ROWS as f64 * n),"), HEAT_RS),
    ];
    for (name, fire, heat) in caught {
        assert!(!guard(fire, heat).is_empty(), "{name}: the guard finds it");
    }
    for (name, from, to) in [("F23 heat.rs's 0.2126 written back", "w[0] as f32 * l[0]", "0.2126 * l[0]"), ("F24 heat.rs's .min(16)", "let n = n.clamp(2, max_keys());", "let n = n.clamp(2, max_keys()).min(16);")] {
        assert!(HEAT_RS.contains(from), "{from}");
        assert!(!guard(FIRE_RS, &HEAT_RS.replacen(from, to, 1)).is_empty(), "{name}: the guard finds it (in the first of its places)");
    }
    // Not seen, by design (1(b) names each): an array's length, a range's end, a byte and a char
    // literal, a string's length, a number parsed from prose (a string that begins with a word),
    // and a constant of the standard library's types (`f32::INFINITY`, `f64::EPSILON`).
    let not_seen = [
        ("F7 an array's length", edit(anchor, "bed_rate = r([(); 30].len() as f64 * n),")),
        ("F8 a range's end", edit(anchor, "bed_rate = r(f64::from((..30).end) * n),")),
        ("F9 a byte literal", edit(anchor, "bed_rate = r(f64::from(b'\\x1e') * n),")),
        ("F10 a char literal", edit(anchor, "bed_rate = r(f64::from(u32::from('\\u{1e}')) * n),")),
        ("F11 a string's length", edit(anchor, "bed_rate = r(\"abcdefghijklmnopqrstuvwxyzabcd\".len() as f64 * n),")),
        ("F16 a number parsed from prose", edit(anchor, "bed_rate = r(\"x30\"[1..].parse::<f64>().unwrap() * n),")),
        ("a standard type's constant", edit(anchor, "bed_rate = r(f64::EPSILON.recip().log2() * n),")),
    ];
    for (name, fire) in &not_seen {
        assert!(guard(fire, HEAT_RS).is_empty(), "{name}: not seen, by design; if the guard now sees it, move it to the caught forms and say so in 1(b)");
    }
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

/// The `name`s of the `Constant` initialisers a file defines, anywhere outside its `#[cfg(test)]`
/// items (inside a function's body too). A `Constant {` with no `name:` field (the struct's own
/// declaration, its `impl`, a pattern) defines none.
fn defined_constants(src: &str) -> Vec<String> {
    let lx = lex(src);
    let tests = test_spans(&lx.code);
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(at) = lx.code[from..].find(CONSTANT_OPENER).map(|n| from + n) {
        let open = at + CONSTANT_OPENER.len() - 1;
        let end = closing(&lx.code, open);
        from = at + CONSTANT_OPENER.len();
        if tests.iter().any(|(a, b)| (*a..*b).contains(&at)) {
            continue;
        }
        let body = &lx.text[open..end];
        if let Some(name) = body.split("name:").nth(1).and_then(|r| r.split('"').nth(1)) {
            out.push(name.to_string());
        }
    }
    out
}

/// The crate's own source files, by their path under `src/` (with `/`), and their text: the files
/// the crate builds outside its tests (`tests.rs` and `tests/` are `#[cfg(test)]` modules).
fn crate_files() -> Vec<(String, String)> {
    fn walk(dir: &std::path::Path, rel: &str, out: &mut Vec<(String, String)>) {
        let mut names: Vec<std::path::PathBuf> = std::fs::read_dir(dir).expect("the crate's src").map(|d| d.expect("an entry").path()).collect();
        names.sort();
        for p in names {
            let name = p.file_name().and_then(|n| n.to_str()).expect("a file name").to_string();
            let path = if rel.is_empty() { name.clone() } else { format!("{rel}/{name}") };
            if p.is_dir() {
                if path != "tests" {
                    walk(&p, &path, out);
                }
            } else if name.ends_with(".rs") && path != "tests.rs" {
                out.push((path, std::fs::read_to_string(&p).expect("a source file")));
            }
        }
    }
    let mut out = Vec::new();
    walk(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), "", &mut out);
    out
}

/// The constants' names defined more than once across `files` (test 3, rev-fxb/1 finding 3: an
/// inline `Constant` that takes a listed name hides a second value under it).
fn defined_twice(files: &[(String, String)]) -> Vec<String> {
    let mut seen: Vec<(String, String)> = Vec::new();
    let mut out = Vec::new();
    for (path, src) in files {
        for name in defined_constants(src) {
            if let Some((first, _)) = seen.iter().find(|(_, n)| *n == name) {
                out.push(format!("{name}: defined twice (in {first} and in {path})"));
            }
            seen.push((path.clone(), name));
        }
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
    assert_eq!(defined_twice(&crate_files()), Vec::<String>::new(), "a constant's name is defined once in the crate");
}

/// `constant_faults`' rules, each by a failing case of its own (rev-fxb/1, finding 6): a table of
/// bad constants, each with the one message it must give; and the cases each rule lets through.
#[test]
fn each_rule_of_constant_faults_finds_its_case() {
    use crate::table::{Constant, Unit};
    let fire = entry("fire").unwrap();
    let c = |name: &'static str, values: &'static [f64], source: Source| Constant { name, values, unit: Unit::Ratio, times: "", source };
    let own = Source::Own("x");
    let bad: [(Vec<Constant>, &str); 8] = [
        (vec![c("fire.law.x", &[1.0], Source::Unsourced)], "fire.law.x: unsourced"),
        (vec![c("fire.law.x", &[], own)], "fire.law.x: a constant has values, each finite: []"),
        (vec![c("fire.law.x", &[1.0, f64::NAN], own)], "fire.law.x: a constant has values, each finite: [1.0, NaN]"),
        (vec![c("fire.law.x", &[f64::INFINITY], own)], "fire.law.x: a constant has values, each finite: [inf]"),
        (vec![c("smoke.law.x", &[1.0], own)], "smoke.law.x: not a mechanical name of fire"),
        (vec![c("fire.x", &[1.0], own)], "fire.x: not a mechanical name of fire"),
        (vec![c("firelaw.x.y", &[1.0], own)], "firelaw.x.y: not a mechanical name of fire"),
        (vec![c("fire.law.x", &[1.0], own), c("fire.law.x", &[2.0], own)], "fire.law.x: named twice"),
    ];
    for (constants, want) in bad {
        let constants: &'static [Constant] = Box::leak(constants.into_boxed_slice());
        assert_eq!(constant_faults(&Entry { constants, ..*fire }), vec![want.to_string()], "{want}");
    }
    let good: &'static [Constant] = Box::leak(Box::new([c("fire.law.x", &[1.0], own), c("heat.y", &[2.0], own), c("heat.z.w", &[0.0, -1.0], own)]));
    assert!(constant_faults(&Entry { constants: good, ..*fire }).is_empty());
}

/// Test 3's own cases (rev-fxb/1, finding 3): a name defined twice is found, across files and
/// inside one (an inline `Constant` in a function's body included); the guard reads an inline
/// `Constant`'s numbers, and leaves a top-level one's.
#[test]
fn a_constant_defined_twice_or_inline_is_found() {
    let item = "const K: Constant = Constant { name: \"fire.k\", values: &[2.0] };\n";
    let inline = "fn make() { let r = Constant { name: \"fire.k\", values: &[31.0] }.one(); }\n";
    let files = |a: &str, b: &str| vec![("a.rs".to_string(), a.to_string()), ("b.rs".to_string(), b.to_string())];
    assert!(defined_twice(&files(item, "")).is_empty());
    assert_eq!(defined_twice(&files(item, item)), vec!["fire.k: defined twice (in a.rs and in b.rs)".to_string()]);
    assert_eq!(defined_twice(&files(&format!("{item}{inline}"), "")), vec!["fire.k: defined twice (in a.rs and in a.rs)".to_string()]);
    assert!(defined_twice(&files(&format!("{item}#[cfg(test)]\nmod t {{ {inline} }}"), "")).is_empty(), "a test's constant is not the crate's");
    assert_eq!(defined_constants("pub struct Constant {\n    pub name: &'static str,\n}\nimpl Constant {\n    fn one(&self) {}\n}\n"), Vec::<String>::new());
    assert!(literal_faults("t", item, &[]).is_empty());
    assert!(literal_faults("t", inline, &[]).iter().any(|f| f.contains("the literal 31.0")));
    assert!(literal_faults("t", "const fn k() -> f64 { Constant { name: \"fire.k\", values: &[31.0] }.one() }\n", &[]).iter().any(|f| f.contains("31.0")), "a const fn's body is a function's");
    // The review's case in fire.rs: `fire.bed.rate` written inline in `make` with 31.0.
    let fire = FIRE_RS.replacen("bed_rate = r(BED_RATE.one() * n),", "bed_rate = r(Constant { name: \"fire.bed.rate\", values: &[31.0], unit: Unit::PerSecond, times: \"n\", source: E3 }.one() * n),", 1);
    assert!(literal_faults("fire.rs", &fire, FIRE_GUARDS).iter().any(|f| f.contains("the literal 31.0")));
    let mut all = crate_files();
    all.iter_mut().find(|(p, _)| p == "entries/fire.rs").expect("fire.rs is read").1 = fire;
    assert!(defined_twice(&all).iter().any(|f| f.starts_with("fire.bed.rate: defined twice")));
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
        let page = catalogue::constants(e, cursor).expect("a cursor the pages gave");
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

/// B's test 4 (updated after item L filled `fire.law.flame_length_ref = 0.280 m`): fire's pages,
/// followed by their cursors, list every constant once, in order (including `fire.law.flame_length_ref`),
/// each page is at most [`MAX_ROWS_BYTES`], owed rows (tested on a synthetic entry) appear after
/// every constant, no owed row shares a name with a constant, and a `replaces` names a constant.
#[test]
fn the_constants_pages_list_every_constant_and_then_the_owed_rows() {
    let fire = entry("fire").unwrap();
    let fire_pages = pages(fire);
    let (mut consts, mut owed) = (Vec::new(), Vec::new());
    for p in &fire_pages {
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
    assert!(owed.is_empty() && fire.owed.is_empty(), "fire.law.flame_length_ref is filled: {owed:?}");
    let l0 = fire.constants.iter().find(|c| c.name == "fire.law.flame_length_ref").expect("fire.law.flame_length_ref filled");
    assert_eq!(l0.values, &[0.280]);
    assert!(fire_pages.len() >= 2, "fire's constants are more than a page: {} pages", fire_pages.len());
    // Owed rows appear after every constant on the last page (tested via a synthetic entry).
    let syn_owed: &'static [crate::table::Owed] = Box::leak(Box::new([crate::table::Owed { name: "fire.law.example_owed", unit: crate::table::Unit::Metres, what: "example", by: "item X", replaces: None }]));
    let with_owed = Entry { owed: syn_owed, ..*fire };
    let last_syn = pages(&with_owed).pop().unwrap();
    let syn_lines = last_syn.get("owed").and_then(Json::as_array).expect("owed on last page");
    assert_eq!(syn_lines.len(), 1);
    assert!(syn_lines[0].as_str().unwrap().starts_with("fire.law.example_owed owed m: example (by item X; replaces none)"));
    // The page's line, exactly, for one constant (1(e)'s form).
    let rate = fire.constants.iter().find(|c| c.name == "fire.flames.rate").unwrap();
    assert_eq!(catalogue::constant_line(rate), "fire.flames.rate 26 /s × nf / √max(√L, 1) × (1 − b) own");
    // `full` lists owed rows only when an entry has them; the short answer never does.
    let f = crate::table::find("fire").unwrap();
    assert!(catalogue::describe(&f, &crate::Args::defaults(&f), None, true).unwrap().get("owed").is_none());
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


// ---------------------------------------------------------------------------------------------
// `pow_of`'s square root (rev-fxb/1, finding 7).

/// For the exponent one half `pow_of` is the square root, bit for bit (`f64::sqrt`, correctly
/// rounded: `dmath` has no square root of its own), not the general power `pw`, which differs from
/// it in the last bit at 649,361 of the million values k / 1000, k = 1 to 1,000,000 (searched
/// once, 2026-12-11; the first eight are below). So the branch's removal fails here.
#[test]
fn pow_of_takes_the_square_root_for_one_half() {
    use crate::entries::fire::{pow_of, pw};
    let differ = [0.001, 0.002, 0.003, 0.004, 0.005, 0.006, 0.007, 0.008];
    for x in differ {
        assert_ne!(pw(x, 0.5).to_bits(), x.sqrt().to_bits(), "{x}: the general power differs from the square root here");
    }
    for x in differ.into_iter().chain([0.25, 1.0, 2.0, 6.25, 400.0, 1e-3 * 7.0]) {
        assert_eq!(pow_of(x, 0.5).to_bits(), x.sqrt().to_bits(), "{x}");
    }
    // Any other exponent is the general power.
    for (x, e) in [(2.0, 0.8), (0.3, 0.48), (5.0, 0.12)] {
        assert_eq!(pow_of(x, e).to_bits(), pw(x, e).to_bits(), "{x}^{e}");
    }
}

// ---------------------------------------------------------------------------------------------
// The constants page's cursor (1(e); rev-fxb/1, finding 8).

/// A cursor the pages never gave is refused, with the count as data: past the end, `usize::MAX`
/// and exactly the count; the last valid cursor answers the last row; 0 on an entry with no
/// constants is an empty page.
#[test]
fn a_constants_cursor_past_the_end_is_refused_with_the_count() {
    let fire = entry("fire").unwrap();
    let total = fire.constants.len() + fire.owed.len();
    for cursor in [total, total + 1, 10_000, usize::MAX] {
        let err = catalogue::constants(fire, cursor).unwrap_err();
        assert_eq!(err, catalogue::CursorError { code: "cursor_past_end", cursor, total }, "{cursor}");
        assert!(err.to_string().contains(&format!("{cursor} is past the end of the {total} rows")), "{err}");
    }
    let last = catalogue::constants(fire, total - 1).unwrap();
    assert_eq!(last.get("total").and_then(Json::as_u64), Some(total as u64));
    assert_eq!(last.get("constants").and_then(Json::as_array).map(<[Json]>::len), Some(1), "the last row is the last constant");
    assert_eq!(last.get("next_cursor"), Some(&Json::Null));
    let none = entries().iter().find(|e| e.constants.is_empty() && e.owed.is_empty()).expect("an entry with no constants");
    let page = catalogue::constants(none, 0).unwrap();
    assert_eq!(page.get("total").and_then(Json::as_u64), Some(0));
    assert_eq!(page.get("constants").and_then(Json::as_array).map(<[Json]>::len), Some(0));
    assert_eq!(page.get("next_cursor"), Some(&Json::Null));
    assert_eq!(catalogue::constants(none, 1).unwrap_err(), catalogue::CursorError { code: "cursor_past_end", cursor: 1, total: 0 });
}

// ---------------------------------------------------------------------------------------------
// The words of a number whose reason was never written (rev-fxb/1, finding 11).

/// An argument's source words never name the constants' section 2.4: the arguments' `own` with no
/// reason keeps its words of 138e643c, before build item B, and a constant's has its own.
#[test]
fn an_arguments_source_words_never_name_the_constants_section() {
    use crate::table::{args_of, OWN_UNWRITTEN, OWN_UNWRITTEN_CONSTANT};
    assert_eq!(OWN_UNWRITTEN, Source::Own("the engine's own; no reason is written in the code or the design (EFFECTUS.md 2.1)"), "the words of 138e643c");
    assert_eq!(OWN_UNWRITTEN_CONSTANT, Source::Own("the engine's own; no reason is written in the code or the design (EFFECTUS.md 2.4)"));
    let mut read = 0;
    for e in entries() {
        for a in args_of(e) {
            for s in [a.means, Some(a.source), Some(a.range_from), a.narrowed.map(|n| n.source)].into_iter().flatten() {
                read += 1;
                assert!(!s.words().contains("2.4"), "{}.{}: {}", e.name, a.name, s.words());
            }
        }
    }
    assert!(read > 100, "the arguments' sources are read: {read}");
    let fire = entry("fire").unwrap();
    assert_eq!(fire.constants.iter().find(|c| c.name == "fire.light.min_range").map(|c| c.source), Some(OWN_UNWRITTEN_CONSTANT));
}
