//! No repository tool or live check runs a hosted game on the real per-user settings, touches the
//! human operator's pointer/keyboard/focus, or leaves the checkout modified.
//!
//! All Python/shell/PowerShell scripts have been retired to Rust in `tools/examen` (AGENTS.md
//! rule 16; `tools/examen/tests/no_non_rust_scripts.rs`). This guard now enforces the same
//! hands-off, `--settings off`, `--no-activate`, and clean-checkout rules directly on `tools/`
//! and `crates/specula-platform/src/probe.rs`.

use std::path::Path;

/// What tooling may never do to the machine of whoever runs it: move their mouse pointer, press
/// their mouse or keyboard for them, or take the keyboard from the window they are in.
const HANDS_OFF: &[(&str, &str)] = &[
    ("SetCursorPos", "moves the human's mouse pointer"),
    ("mouse_event", "presses the human's mouse"),
    ("SendInput", "types and clicks as the human, into whatever window they are in"),
    ("keybd_event", "types on the human's keyboard"),
    ("SetForegroundWindow", "takes the keyboard from the window the human is in"),
    ("BringWindowToTop", "raises a window over what the human is looking at"),
    ("SetActiveWindow", "takes the keyboard from the window the human is in"),
    ("SwitchToThisWindow", "takes the keyboard from the window the human is in"),
    ("BlockInput", "locks the human's mouse and keyboard"),
    ("ClipCursor", "traps the human's mouse pointer"),
];

/// Every `.rs` file under `dir`.
fn rust_files(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = e.path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|x| x == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn the_tooling_and_the_window_probe_keep_their_hands_off_too() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    rust_files(&root.join("tools"), &mut files);
    files.retain(|f| !f.components().any(|c| c.as_os_str() == "target"));
    let probe = root.join("crates/specula-platform/src/probe.rs");
    assert!(probe.is_file(), "crates/specula-platform/src/probe.rs is gone: where does a check reach a window now?");
    files.push(probe);
    let mut bad = Vec::new();
    for path in &files {
        let name = path.strip_prefix(&root).unwrap_or(path).to_string_lossy().replace('\\', "/");
        let text = std::fs::read_to_string(path).unwrap();
        for (i, line) in text.lines().enumerate() {
            if line.contains("hands-off: prose") {
                continue;
            }
            for (word, what) in HANDS_OFF {
                if line.contains(word) {
                    bad.push(format!("{name}:{}: {word} {what}", i + 1));
                }
            }
        }
    }
    assert!(files.len() >= 10, "the guard read {} Rust files: has tools/ moved?", files.len());
    assert!(
        bad.is_empty(),
        "a check never touches the human's pointer, keyboard or focus (post messages to the engine's own window; a line that only mentions one of these says `hands-off: prose`):\n{}",
        bad.join("\n")
    );
    // What the probe may call is a list, so that a new import is a decision: every function
    // it declares from user32 and gdi32 is one of these.
    let allowed = [
        "EnumWindows", "GetWindowThreadProcessId", "IsWindowVisible", "GetForegroundWindow", "PostMessageW", "GetWindowTextW", "GetClientRect", "GetDC", "ReleaseDC", "PrintWindow", "SetProcessDpiAwarenessContext",
        "CreateCompatibleDC", "CreateCompatibleBitmap", "SelectObject", "GetDIBits", "DeleteObject", "DeleteDC",
    ];
    let text = std::fs::read_to_string(root.join("crates/specula-platform/src/probe.rs")).unwrap();
    let (mut declared, mut blocks, mut inside) = (0, 0, false);
    for line in text.lines().map(str::trim) {
        if line.starts_with("extern ") && line.ends_with('{') {
            (inside, blocks) = (true, blocks + 1);
        } else if inside && line == "}" {
            inside = false;
        } else if inside && !line.is_empty() && !line.starts_with("//") {
            assert!(line.starts_with("fn ") && line.ends_with(';'), "probe.rs: a system call is declared on one line, `fn NAME(..);` (so that this guard reads every one): {line}");
            let name = line["fn ".len()..].split('(').next().unwrap_or("");
            assert!(allowed.contains(&name), "probe.rs declares {name}: is it one a check may call on a machine someone is using? (add it here with the answer)");
            declared += 1;
        }
    }
    assert!(!inside && blocks == 2, "probe.rs has {blocks} extern blocks (user32 and gdi32 were the two), and the last one closed: {}", !inside);
    assert_eq!(declared, allowed.len(), "probe.rs declares {declared} system calls and the guard lists {}", allowed.len());
}

#[test]
fn native_runner_uses_isolated_settings_no_activate_and_clean_checkout_guard() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mcp = std::fs::read_to_string(root.join("tools/examen/src/native/mcp.rs")).expect("tools/examen/src/native/mcp.rs");
    assert!(
        mcp.contains(r#"if !engine_args.contains(&"--settings")"#) && mcp.contains(r#"cmd.args(["--settings", "off"]);"#),
        "native/mcp.rs: ProcEngine must pass --settings off unless the caller passes --settings"
    );
    assert!(
        mcp.contains(r#"if !engine_args.contains(&"--no-activate") && !engine_args.contains(&"--headless")"#)
            && mcp.contains(r#"cmd.arg("--no-activate");"#),
        "native/mcp.rs: ProcEngine must pass --no-activate to windowed engines"
    );
    let runner = std::fs::read_to_string(root.join("tools/examen/src/live.rs")).expect("tools/examen/src/live.rs");
    let lines: Vec<&str> = runner.lines().map(str::trim).collect();
    assert!(
        runner.contains(r#"&["git", "status", "--porcelain", "-uall"]"#)
            && runner.contains(r#"&["git", "diff", "HEAD"]"#)
            && lines.contains(&"let left = left_behind(tree.as_ref(), now.as_ref());")
            && lines.contains(&"let passed = ran.exit.ok() && left.is_empty();"),
        "tools/examen/src/live.rs fails a check that leaves the checkout changed"
    );
}
