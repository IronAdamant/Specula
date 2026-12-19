//! Both loops pass the start's hold to the clock and the window in one order
//! (docs/design/WORKERS.md, "The start mount lands before tick 1", sections 2, 3 and 7; review 3,
//! finding 12; review 2, finding 6).
//!
//! `Engine::start_pass` runs the start's release and says whether the hold was there as the pass
//! began; a unit test can hold what it does, but the loops' bodies are inline, and only a reading
//! of the source shows that they call it, where, and that the window's input is cleared in the
//! pass it says so. This test reads `crates/specula/src/lib.rs` and fails unless:
//! - in `fn run_windowed` and in `fn run_headless`, `self.start_pass()` occurs once, and every
//!   `self.advance_clock*(` call of the same body comes after it (there is at least one);
//! - in `fn run_windowed`, it is bound by `let NAME = self.start_pass();` and the call
//!   `self.game_frame(...)` (once) gives `NAME` as its last argument;
//! - `fn game_frame` takes `held: bool` (not `_held`), and its body calls
//!   `self.hold_window_input(held)` once, after `self.launch_frame(` and before
//!   `self.review_frame(` (the start screen reads the input first; nothing under it does before
//!   the clearing).
//!
//! **The forms it reads.** A function's body is the lines from its `fn NAME(` line (indented four
//! spaces, a method of `impl Engine`) to the first line after it that is `    }` alone. Lines
//! whose first non-blank characters are `//` are left out; a call is found by its text, so a
//! call written over two lines or through another name (`Self::start_pass(self)`, a helper that
//! calls it) is not seen, and an `if false { .. }` around a call is not seen either: reviews look
//! for those. What `start_pass` and `hold_window_input` do is held by the unit tests
//! (`lib.rs` `tests`), not here.

use std::path::Path;

/// The body of `fn NAME(` as its lines, comment lines left out, joined by `\n`.
fn body(src: &str, name: &str) -> Option<String> {
    let head = format!("    fn {name}(");
    let mut lines = src.lines().map(|l| l.trim_end_matches('\r'));
    lines.by_ref().find(|l| l.starts_with(&head))?;
    let mut out = Vec::new();
    for l in lines {
        if l == "    }" {
            return Some(out.join("\n"));
        }
        if !l.trim_start().starts_with("//") {
            out.push(l);
        }
    }
    None
}

/// The signature line of `fn NAME(`.
fn signature<'a>(src: &'a str, name: &str) -> Option<&'a str> {
    let head = format!("    fn {name}(");
    src.lines().map(|l| l.trim_end_matches('\r')).find(|l| l.starts_with(&head))
}

/// Every place of `pat` in `text`.
fn places(text: &str, pat: &str) -> Vec<usize> {
    text.match_indices(pat).map(|(i, _)| i).collect()
}

/// Every `self.advance_clock*(` call site in `text` (covers `advance_clock()`,
/// `advance_clock_for_frame()`, `advance_clock_budgeted(`, etc.).
fn clock_places(text: &str) -> Vec<usize> {
    let mut out = Vec::new();
    for (i, _) in text.match_indices("self.advance_clock") {
        let rest = &text[i + "self.advance_clock".len()..];
        let name_end = rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).unwrap_or(rest.len());
        if rest[name_end..].starts_with('(') {
            out.push(i);
        }
    }
    out
}

/// What breaks the order in `src` (a `lib.rs`), one line each.
fn check(src: &str) -> Vec<String> {
    let mut bad = Vec::new();
    for lp in ["run_windowed", "run_headless"] {
        let Some(b) = body(src, lp) else {
            bad.push(format!("fn {lp} was not found (did the loop move or get another name?)"));
            continue;
        };
        let pass = places(&b, "self.start_pass()");
        let clock = clock_places(&b);
        if pass.len() != 1 {
            bad.push(format!("fn {lp}: self.start_pass() occurs {} times, not once", pass.len()));
            continue;
        }
        if clock.is_empty() {
            bad.push(format!("fn {lp}: no self.advance_clock*() call (did the clock's call move?)"));
        }
        if let Some(c) = clock.iter().find(|c| **c < pass[0]) {
            bad.push(format!("fn {lp}: self.advance_clock*() at byte {c} of its body comes before self.start_pass() (byte {})", pass[0]));
        }
        if lp == "run_windowed" {
            let line = b[..pass[0]].rsplit('\n').next().unwrap_or("").trim();
            let name = line.strip_prefix("let ").and_then(|l| l.strip_suffix(" =")).map(str::trim);
            let Some(name) = name.filter(|n| !n.is_empty() && !n.starts_with('_')) else {
                bad.push(format!("fn {lp}: self.start_pass()'s answer is not bound as `let NAME = self.start_pass();` (found `{line}`)"));
                continue;
            };
            let frames = places(&b, "self.game_frame(");
            if frames.len() != 1 {
                bad.push(format!("fn {lp}: self.game_frame( occurs {} times, not once", frames.len()));
                continue;
            }
            let args = &b[frames[0] + "self.game_frame(".len()..];
            let args = &args[..args.find(')').unwrap_or(args.len())];
            if args.rsplit(',').next().map(str::trim) != Some(name) {
                bad.push(format!("fn {lp}: self.game_frame({args}) is not given `{name}`, start_pass's answer, as its last argument"));
            }
        }
    }
    match (signature(src, "game_frame"), body(src, "game_frame")) {
        (Some(sig), Some(b)) => {
            if !sig.contains(" held: bool") {
                bad.push(format!("fn game_frame does not take `held: bool` (its signature: `{}`)", sig.trim()));
            }
            let hold = places(&b, "self.hold_window_input(held)");
            let launch = places(&b, "self.launch_frame(");
            let review = places(&b, "self.review_frame(");
            if hold.len() != 1 {
                bad.push(format!("fn game_frame: self.hold_window_input(held) occurs {} times, not once", hold.len()));
            } else {
                if launch.len() != 1 || launch[0] > hold[0] {
                    bad.push("fn game_frame: self.hold_window_input(held) does not come after the one self.launch_frame( (the start screen reads the input first)".into());
                }
                if review.is_empty() || review.iter().any(|r| *r < hold[0]) {
                    bad.push("fn game_frame: self.hold_window_input(held) does not come before every self.review_frame( (nothing under the start screen reads the input before it is cleared)".into());
                }
            }
        }
        _ => bad.push("fn game_frame was not found".into()),
    }
    bad
}

#[test]
fn both_loops_pass_the_start_hold_before_the_clock_and_to_the_window() {
    let lib = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/lib.rs");
    let src = std::fs::read_to_string(&lib).unwrap();
    let bad = check(&src);
    assert!(bad.is_empty(), "the start's pass is out of order in {}:\n{}", lib.display(), bad.join("\n"));
}

/// The guard's own reading, on small sources: the order it holds passes, and each break the
/// design names (review 3, finding 12) is seen.
#[test]
fn the_guard_sees_each_break() {
    // (No `\` after the opening quote: it would strip the indentation the reading needs.)
    let good = "
    fn game_frame(&mut self, size: (u32, u32), held: bool) {
        let start = self.launch_frame(size);
        self.hold_window_input(held);
        let modal = self.review_frame(size) || start;
    }
    fn run_windowed(&mut self) {
        loop {
            // self.advance_clock_for_frame() in a comment is not a call
            let held = self.start_pass();
            self.advance_clock_for_frame();
            self.game_frame(size, held);
        }
    }
    fn run_headless(&mut self) {
        loop {
            self.start_pass();
            self.advance_clock_for_frame();
        }
    }
";
    assert!(check(good).is_empty(), "{:?}", check(good));
    let broken = [
        ("the call removed from run_headless", good.replacen("            self.start_pass();\n", "", 1)),
        ("moved after advance_clock_for_frame in run_windowed", good.replacen("            let held = self.start_pass();\n            self.advance_clock_for_frame();\n", "            self.advance_clock_for_frame();\n            let held = self.start_pass();\n", 1)),
        ("advance_clock before start_pass in run_headless", good.replacen("            self.start_pass();\n            self.advance_clock_for_frame();\n", "            self.advance_clock();\n            self.start_pass();\n", 1)),
        ("the clearing moved before launch_frame", good.replacen("        let start = self.launch_frame(size);\n        self.hold_window_input(held);\n", "        self.hold_window_input(held);\n        let start = self.launch_frame(size);\n", 1)),
        ("the clearing after review_frame", good.replacen("        self.hold_window_input(held);\n        let modal = self.review_frame(size) || start;\n", "        let modal = self.review_frame(size) || start;\n        self.hold_window_input(held);\n", 1)),
        ("game_frame not given the hold", good.replacen("self.game_frame(size, held)", "self.game_frame(size, false)", 1)),
        ("game_frame ignoring the hold", good.replacen("held: bool) {", "_held: bool) {", 1).replacen("self.hold_window_input(held)", "self.hold_window_input(false)", 1)),
        ("a second start_pass in run_windowed", good.replacen("            self.game_frame(size, held);\n", "            self.game_frame(size, held);\n            self.start_pass();\n", 1)),
    ];
    for (what, src) in broken {
        assert_ne!(src, good, "{what}: the break was made");
        assert!(!check(&src).is_empty(), "{what}: not seen");
    }
}
